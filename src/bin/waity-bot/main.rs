//! A Discord bot that whitelists Minecraft accounts and manages the pro tips.

mod mojang;
mod players;
mod store;
mod tips;

use std::env;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serenity::all::{
    Command, CommandInteraction, CommandOptionType, Context, CreateCommand, CreateCommandOption, CreateEmbed,
    EditInteractionResponse, EditMember, EventHandler, GatewayIntents, GuildId, Interaction, InteractionContext, Ready,
    ResolvedValue,
};
use serenity::{Client, async_trait};
use tokio::signal::unix::{SignalKind, signal};
use waity::fatal;
use waity::flags::FlagSet;
use waity::rcon::Target;
use waity::whitelist::Entry;

use store::{Claim, Store};
use tips::TipBook;

struct Bot {
    store: Store,
    properties: PathBuf,
    address: String,
    skins: String,
    tips: Option<TipBook>,
    players: Option<PathBuf>,
    started: AtomicBool,
}

fn plain(reply: &str) -> (String, String, String) {
    (reply.to_string(), String::new(), String::new())
}

/// Logs a failed reply to Discord.
fn report<T>(sent: serenity::Result<T>) {
    if let Err(err) = sent {
        eprintln!("bot: cannot reply: {err}");
    }
}

impl Bot {
    /// Whitelists the account for a Discord user and returns the reply, the skin image and the account name.
    fn whitelist(&self, discord_id: &str, username: &str) -> (String, String, String) {
        let account = match mojang::lookup(username) {
            Ok(Some(account)) => account,
            Ok(None) => return plain(&format!("There is no Minecraft account named `{username}`.")),
            Err(err) => {
                eprintln!("bot: lookup of {username:?} failed: {err}");
                return plain("Mojang's account lookup is not answering right now. Try again in a minute.");
            }
        };

        let claim = match self.store.claim(discord_id, &account) {
            Ok(claim) => claim,
            Err(store::Error::Taken) => {
                return plain(&format!("`{}` was already whitelisted by someone else.", account.name));
            }
            Err(err) => {
                eprintln!("bot: whitelisting {} for {discord_id} failed: {err}", account.name);
                return plain("Something went wrong while saving the whitelist.");
            }
        };
        eprintln!("bot: {discord_id} whitelisted {} ({})", account.name, account.uuid);
        self.reload();
        granted(&self.address, &self.skins, &account, &claim)
    }

    fn reload(&self) {
        match Target::from_properties(&self.properties) {
            Err(err) => eprintln!("bot: {err}"),
            Ok(target) => {
                if target.exec("whitelist reload", Duration::from_secs(5)).is_ok() {
                    eprintln!("bot: the server reloaded its whitelist");
                }
            }
        }
    }
}

fn granted(address: &str, skins: &str, account: &Entry, claim: &Claim) -> (String, String, String) {
    let Entry { uuid, name } = account;
    let join = if address.is_empty() { "Join the server".to_string() } else { format!("Join `{address}`") };
    let hint = format!("{join}. If it is asleep you land in the parkour lobby and get moved over as soon as it is up.");
    let reply = match claim {
        Claim { replaced: Some(old), .. } => {
            format!(
                "`{name}` is now whitelisted and `{}` was removed, because each Discord account gets one. {hint}",
                old.name
            )
        }
        Claim { changed: false, .. } => format!("`{name}` is already whitelisted for you. {hint}"),
        _ => format!("`{name}` is now whitelisted. {hint}"),
    };
    (reply, format!("{skins}/fullbody/{uuid}"), name.clone())
}

struct Handler(Arc<Bot>);

impl Handler {
    async fn whitelist(&self, ctx: &Context, cmd: &CommandInteraction) {
        let Some(ResolvedValue::String(username)) = cmd.data.options().into_iter().next().map(|option| option.value)
        else {
            return;
        };
        if let Err(err) = cmd.defer_ephemeral(&ctx.http).await {
            eprintln!("bot: cannot acknowledge: {err}");
            return;
        }

        let (bot, discord_id, username) = (self.0.clone(), cmd.user.id.to_string(), username.to_string());
        let (mut reply, skin, name) = tokio::task::spawn_blocking(move || bot.whitelist(&discord_id, &username))
            .await
            .expect("whitelisting panicked");
        if let (false, Some(member), Some(guild)) = (name.is_empty(), &cmd.member, cmd.guild_id)
            && member.nick.as_deref() != Some(&name)
            && let Err(err) = guild.edit_member(&ctx.http, cmd.user.id, EditMember::new().nickname(&name)).await
        {
            eprintln!("bot: cannot rename {} to {name}: {err}", cmd.user.id);
            reply += " I could not change your nickname here to match, so set it yourself.";
        }
        let mut edit = EditInteractionResponse::new().content(reply);
        if !skin.is_empty() {
            edit = edit.embed(CreateEmbed::new().image(skin));
        }
        report(cmd.edit_response(&ctx.http, edit).await);
    }

    async fn register(&self, ctx: &Context) {
        let mut commands = vec![
            CreateCommand::new("whitelist")
                .description("Whitelist your Minecraft account on the server")
                .contexts(vec![InteractionContext::Guild])
                .add_option(
                    CreateCommandOption::new(CommandOptionType::String, "username", "Your Minecraft username")
                        .required(true)
                        .min_length(3)
                        .max_length(16),
                ),
        ];
        if self.0.tips.is_some() {
            commands.push(tips::command());
        }
        let registered = match env::var("DISCORD_GUILD_ID").ok().filter(|id| !id.is_empty()) {
            None => Command::set_global_commands(&ctx.http, commands).await.map(drop),
            Some(id) => match id.parse::<GuildId>() {
                Ok(guild) => guild.set_commands(&ctx.http, commands).await.map(drop),
                Err(_) => fatal!("bot: cannot register the commands: invalid DISCORD_GUILD_ID {id:?}"),
            },
        };
        if let Err(err) = registered {
            fatal!("bot: cannot register the commands: {err}");
        }
    }
}

#[async_trait]
impl EventHandler for Handler {
    async fn ready(&self, ctx: Context, ready: Ready) {
        if self.0.started.swap(true, Ordering::SeqCst) {
            return;
        }
        self.register(&ctx).await;
        eprintln!("bot: online as {}", ready.user.name);
        if let Some(path) = self.0.players.clone() {
            tokio::spawn(players::show(ctx, path));
        }
    }

    async fn interaction_create(&self, ctx: Context, interaction: Interaction) {
        match interaction {
            Interaction::Command(cmd) => match (cmd.data.name.as_str(), &self.0.tips) {
                ("whitelist", _) => self.whitelist(&ctx, &cmd).await,
                ("protip", Some(book)) => tips::handle_command(book, &ctx, &cmd).await,
                _ => {}
            },
            Interaction::Component(press) => {
                if let Some(book) = &self.0.tips {
                    tips::handle_button(book, &ctx, &press).await;
                }
            }
            _ => {}
        }
    }
}

#[tokio::main]
async fn main() {
    let mut flags = FlagSet::from_env();
    flags
        .string("dir", ".", "server directory holding whitelist.json and server.properties")
        .string("links", "links.json", "file recording which Discord user whitelisted which account")
        .string("address", "", "server address shown to players")
        .string("skins", "https://nmsr.nickac.dev", "NMSR instance that renders the skin preview")
        .string("tips", "", "file with one pro tip per line that admins manage with /protip")
        .string("players", "", "file written by waity -players, shown as the bot's status");
    flags.parse_env();

    let Some(token) = env::var("DISCORD_TOKEN").ok().filter(|token| !token.is_empty()) else {
        fatal!("bot: DISCORD_TOKEN is not set");
    };
    let dir = PathBuf::from(flags.get_string("dir"));
    let path = |name| Some(flags.get_string(name)).filter(|path| !path.is_empty());
    let bot = Arc::new(Bot {
        store: Store::new(flags.get_string("links"), dir.join("whitelist.json")),
        properties: dir.join("server.properties"),
        address: flags.get_string("address"),
        skins: flags.get_string("skins").trim_end_matches('/').to_string(),
        tips: path("tips").map(TipBook::new),
        players: path("players").map(PathBuf::from),
        started: AtomicBool::new(false),
    });

    let mut client = Client::builder(&token, GatewayIntents::empty())
        .event_handler(Handler(bot))
        .await
        .unwrap_or_else(|err| fatal!("bot: cannot connect to Discord: {err}"));
    let shards = client.shard_manager.clone();
    let mut terminate = signal(SignalKind::terminate()).expect("cannot listen for SIGTERM");
    tokio::select! {
        result = client.start() => if let Err(err) = result {
            fatal!("bot: cannot connect to Discord: {err}");
        },
        _ = terminate.recv() => {}
        _ = tokio::signal::ctrl_c() => {}
    }
    shards.shutdown_all().await;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn account() -> Entry {
        Entry { uuid: "069a79f4-44e9-4726-a5be-fca90e38aaf5".into(), name: "Notch".into() }
    }

    #[test]
    fn replies_say_what_changed_and_how_to_join() {
        let hint = "If it is asleep you land in the parkour lobby and get moved over as soon as it is up.";
        let skin = "https://skins/fullbody/069a79f4-44e9-4726-a5be-fca90e38aaf5";

        let fresh = Claim { replaced: None, changed: true };
        let (reply, image, name) = granted("", "https://skins", &account(), &fresh);
        assert_eq!(reply, format!("`Notch` is now whitelisted. Join the server. {hint}"));
        assert_eq!((image.as_str(), name.as_str()), (skin, "Notch"));

        let same = Claim { replaced: None, changed: false };
        let reply = granted("play.example.org", "https://skins", &account(), &same).0;
        assert_eq!(reply, format!("`Notch` is already whitelisted for you. Join `play.example.org`. {hint}"));

        let swapped = Claim { replaced: Some(Entry { uuid: "x".into(), name: "Jeb".into() }), changed: true };
        let reply = granted("", "https://skins", &account(), &swapped).0;
        assert_eq!(
            reply,
            format!(
                "`Notch` is now whitelisted and `Jeb` was removed, because each Discord account gets one. Join the server. {hint}"
            )
        );
    }
}
