use std::fmt;
use std::io;
use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};

use serenity::all::{
    ButtonStyle, CommandInteraction, CommandOptionType, ComponentInteraction, Context, CreateActionRow, CreateButton,
    CreateCommand, CreateCommandOption, CreateEmbed, CreateEmbedFooter, CreateInteractionResponse,
    CreateInteractionResponseMessage, InteractionContext, Member, Permissions, ResolvedOption, ResolvedValue, UserId,
};

const PER_PAGE: usize = 10;
const MAX_LENGTH: u16 = 200;
const PAGE_PREFIX: &str = "protip:";

#[derive(Debug)]
pub enum Error {
    Duplicate,
    NoSuchTip,
    Io(io::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Error::Duplicate => f.write_str("tip already exists"),
            Error::NoSuchTip => f.write_str("no tip with that number"),
            Error::Io(err) => err.fmt(f),
        }
    }
}

impl From<io::Error> for Error {
    fn from(err: io::Error) -> Error {
        Error::Io(err)
    }
}

#[derive(Debug)]
pub struct Page {
    pub lines: Vec<String>,
    pub page: usize,
    pub pages: usize,
    pub total: usize,
}

/// The tips file, edited from Discord.
pub struct TipBook {
    path: PathBuf,
    lock: Mutex<()>,
}

impl TipBook {
    pub fn new(path: impl Into<PathBuf>) -> TipBook {
        TipBook { path: path.into(), lock: Mutex::new(()) }
    }

    /// Appends a tip, returning its number and the whitespace-collapsed text.
    pub fn add(&self, text: &str) -> Result<(usize, String), Error> {
        let _held = self.lock.lock().unwrap_or_else(PoisonError::into_inner);
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        let mut all = waity::tips::load(&self.path)?;
        if all.iter().any(|existing| existing.to_lowercase() == text.to_lowercase()) {
            return Err(Error::Duplicate);
        }
        all.push(text.clone());
        waity::tips::save(&self.path, &all)?;
        Ok((all.len(), text))
    }

    /// Removes the tip with this 1-based number and returns it.
    pub fn remove(&self, number: i64) -> Result<String, Error> {
        let _held = self.lock.lock().unwrap_or_else(PoisonError::into_inner);
        let mut all = waity::tips::load(&self.path)?;
        let index = usize::try_from(number).ok().and_then(|n| n.checked_sub(1)).filter(|&i| i < all.len());
        let removed = all.remove(index.ok_or(Error::NoSuchTip)?);
        waity::tips::save(&self.path, &all)?;
        Ok(removed)
    }

    /// One page of numbered tips; out of range pages are clamped.
    pub fn page(&self, page: i64) -> Result<Page, Error> {
        let _held = self.lock.lock().unwrap_or_else(PoisonError::into_inner);
        let all = waity::tips::load(&self.path)?;
        let pages = all.len().div_ceil(PER_PAGE).max(1);
        let page = usize::try_from(page.clamp(1, pages as i64)).unwrap_or(1);
        let first = (page - 1) * PER_PAGE;
        let lines = all.iter().enumerate().skip(first).take(PER_PAGE).map(|(i, tip)| format!("`{}.` {tip}", i + 1));
        Ok(Page { lines: lines.collect(), page, pages, total: all.len() })
    }
}

pub fn command() -> CreateCommand {
    let number =
        |name, description| CreateCommandOption::new(CommandOptionType::Integer, name, description).min_int_value(1);
    CreateCommand::new("protip")
        .description("Manage the pro tips shown in the Minecraft chat")
        .contexts(vec![InteractionContext::Guild])
        .default_member_permissions(Permissions::ADMINISTRATOR)
        .add_option(
            CreateCommandOption::new(CommandOptionType::SubCommand, "add", "Add a pro tip").add_sub_option(
                CreateCommandOption::new(
                    CommandOptionType::String,
                    "text",
                    "The tip, without the \"pro tip:\" in front",
                )
                .required(true)
                .max_length(MAX_LENGTH),
            ),
        )
        .add_option(
            CreateCommandOption::new(CommandOptionType::SubCommand, "list", "List the pro tips")
                .add_sub_option(number("page", "Page to open")),
        )
        .add_option(
            CreateCommandOption::new(CommandOptionType::SubCommand, "remove", "Remove a pro tip")
                .add_sub_option(number("number", "The tip's number in /protip list").required(true)),
        )
}

fn is_admin(member: Option<&Member>) -> bool {
    member.and_then(|m| m.permissions).is_some_and(Permissions::administrator)
}

fn say(text: impl Into<String>) -> CreateInteractionResponseMessage {
    CreateInteractionResponseMessage::new().content(text)
}

fn reply(book: &TipBook, admin: UserId, sub: &ResolvedOption) -> CreateInteractionResponseMessage {
    let failed = || say("Something went wrong while saving the pro tips.");
    let ResolvedValue::SubCommand(args) = &sub.value else { return failed() };
    match (sub.name, args.first().map(|arg| &arg.value)) {
        ("add", Some(&ResolvedValue::String(text))) => match book.add(text) {
            Err(Error::Duplicate) => say("That pro tip is already in the list."),
            Ok((number, text)) if !text.is_empty() => {
                eprintln!("bot: {admin} added tip {number}: {text}");
                say(format!("Added pro tip {number}: {text}"))
            }
            Ok(_) => {
                eprintln!("bot: adding a tip failed: <nil>");
                failed()
            }
            Err(err) => {
                eprintln!("bot: adding a tip failed: {err}");
                failed()
            }
        },
        ("remove", Some(&ResolvedValue::Integer(number))) => match book.remove(number) {
            Err(Error::NoSuchTip) => {
                say(format!("There is no pro tip {number}. Check the numbers with `/protip list`."))
            }
            Err(err) => {
                eprintln!("bot: removing tip {number} failed: {err}");
                failed()
            }
            Ok(text) => {
                eprintln!("bot: {admin} removed tip {number}: {text}");
                say(format!("Removed pro tip {number}: {text}"))
            }
        },
        (_, Some(&ResolvedValue::Integer(page))) => list(book, page),
        _ => list(book, 1),
    }
}

fn list(book: &TipBook, page: i64) -> CreateInteractionResponseMessage {
    let view = match book.page(page) {
        Ok(view) => view,
        Err(err) => {
            eprintln!("bot: reading the tips failed: {err}");
            return say("The pro tips cannot be read right now.");
        }
    };
    let description = match view.total {
        0 => "There are no pro tips yet. Add one with `/protip add`.".to_string(),
        _ => view.lines.join("\n"),
    };
    let footer = format!("Page {} of {}, {} tips in total", view.page, view.pages, view.total);
    let button = |label, target, disabled| {
        CreateButton::new(format!("{PAGE_PREFIX}{target}"))
            .label(label)
            .style(ButtonStyle::Secondary)
            .disabled(disabled)
    };
    CreateInteractionResponseMessage::new()
        .embed(CreateEmbed::new().title("Pro tips").description(description).footer(CreateEmbedFooter::new(footer)))
        .components(vec![CreateActionRow::Buttons(vec![
            button("Previous", view.page - 1, view.page <= 1),
            button("Next", view.page + 1, view.page >= view.pages),
        ])])
}

pub async fn handle_command(book: &TipBook, ctx: &Context, cmd: &CommandInteraction) {
    let options = cmd.data.options();
    let Some(sub) = options.first() else { return };
    let data = match is_admin(cmd.member.as_deref()) {
        true => reply(book, cmd.user.id, sub),
        false => say("Only server admins can manage the pro tips."),
    };
    let sent = cmd.create_response(&ctx.http, CreateInteractionResponse::Message(data.ephemeral(true))).await;
    crate::report(sent);
}

pub async fn handle_button(book: &TipBook, ctx: &Context, press: &ComponentInteraction) {
    let Some(page) = press.data.custom_id.strip_prefix(PAGE_PREFIX).and_then(|n| n.parse().ok()) else { return };
    if is_admin(press.member.as_ref()) {
        crate::report(
            press.create_response(&ctx.http, CreateInteractionResponse::UpdateMessage(list(book, page))).await,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn admins_add_list_and_remove_tips() {
        let dir = tempfile::tempdir().unwrap();
        let book = TipBook::new(dir.path().join("tips.txt"));
        for number in 1..=23 {
            book.add(&format!("tip  number {}", "x".repeat(number))).unwrap();
        }
        assert!(matches!(book.add("TIP number x"), Err(Error::Duplicate)));

        let last = book.page(99).unwrap();
        assert_eq!((last.page, last.pages, last.total, last.lines.len()), (3, 3, 23, 3));
        assert!(last.lines[0].starts_with("`21.` tip number x"), "first line of the last page: {}", last.lines[0]);

        assert_eq!(book.remove(2).unwrap(), "tip number xx");
        assert!(matches!(book.remove(23), Err(Error::NoSuchTip)));
        assert!(matches!(book.remove(0), Err(Error::NoSuchTip)));
        let first = book.page(1).unwrap();
        assert_eq!(first.total, 22);
        assert!(first.lines[1].ends_with("tip number xxx"), "after removal: {first:?}");
    }

    #[test]
    fn an_empty_book_still_has_one_page() {
        let dir = tempfile::tempdir().unwrap();
        let view = TipBook::new(dir.path().join("tips.txt")).page(-5).unwrap();
        assert_eq!((view.page, view.pages, view.total, view.lines.len()), (1, 1, 0, 0));
    }

    #[test]
    fn the_list_embeds_a_footer_and_page_buttons() {
        let dir = tempfile::tempdir().unwrap();
        let book = TipBook::new(dir.path().join("tips.txt"));
        for number in 1..=11 {
            book.add(&format!("tip {number}")).unwrap();
        }
        let shown = serde_json::to_value(list(&book, 1)).unwrap();
        assert_eq!(shown["embeds"][0]["title"], "Pro tips");
        assert_eq!(shown["embeds"][0]["footer"]["text"], "Page 1 of 2, 11 tips in total");
        let buttons = &shown["components"][0]["components"];
        assert_eq!((buttons[0]["custom_id"].clone(), buttons[0]["disabled"].clone()), (json!("protip:0"), json!(true)));
        assert_eq!(
            (buttons[1]["custom_id"].clone(), buttons[1]["disabled"].clone()),
            (json!("protip:2"), json!(false))
        );
    }
}
