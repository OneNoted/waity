use std::path::PathBuf;
use std::time::Duration;

use serenity::all::{ActivityData, Context};
use waity::players::{self, Count};

pub fn status(count: Count) -> String {
    match count {
        Count { up: true, server: 0, lobby: 0 } => "Nobody playing".into(),
        Count { up: true, server, lobby: 0 } => format!("{server} playing"),
        Count { up: true, server: 0, lobby } => format!("Nobody playing, {lobby} in the lobby"),
        Count { up: true, server, lobby } => format!("{server} playing, {lobby} in the lobby"),
        Count { lobby: 0, .. } => "Asleep, join to wake it up".into(),
        Count { lobby, .. } => format!("{lobby} waiting in the lobby"),
    }
}

/// Shows the player counts from `path` as the bot's custom status, clearing it while the file is unreadable.
pub async fn show(ctx: Context, path: PathBuf) {
    let mut ticker = tokio::time::interval(Duration::from_secs(15));
    loop {
        ticker.tick().await;
        ctx.set_activity(players::load(&path).ok().map(|count| ActivityData::custom(status(count))));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_names_both_the_server_and_the_lobby() {
        for (want, count) in [
            ("3 playing, 1 in the lobby", Count { up: true, server: 3, lobby: 1 }),
            ("3 playing", Count { up: true, server: 3, lobby: 0 }),
            ("Nobody playing, 2 in the lobby", Count { up: true, server: 0, lobby: 2 }),
            ("Nobody playing", Count { up: true, server: 0, lobby: 0 }),
            ("2 waiting in the lobby", Count { up: false, server: 0, lobby: 2 }),
            ("Asleep, join to wake it up", Count::default()),
        ] {
            assert_eq!(status(count), want, "{count:?}");
        }
    }
}
