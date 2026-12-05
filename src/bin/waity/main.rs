//! waity: a waiting lobby in front of a Paper server that starts it on join and stops it when idle.

mod route;
mod server;
mod status;
mod tips;

use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use server::Gate;
use signal_hook::consts::{SIGINT, SIGTERM};
use waity::fatal;
use waity::flags::FlagSet;
use waity::mc::Text;
use waity::{lobby, props};

#[derive(Default)]
struct Config {
    dir: PathBuf,
    backend: String,
    level: String,
    public: String,
    port: i32,
    hold: Option<PathBuf>,
    idle: Duration,
    boot: Duration,
    tips: Option<PathBuf>,
    tip_every: Duration,
    players: Option<PathBuf>,
    name: String,
    description: String,
    version: String,
    max_players: i64,
    denied: Text,
}

/// `None` for an empty path flag.
fn path(flag: String) -> Option<PathBuf> {
    (!flag.is_empty()).then(|| flag.into())
}

/// Like Go's `net.Listen("tcp", ":port")`, an empty host listens on every interface.
fn listen(addr: &str) -> std::io::Result<TcpListener> {
    match addr.strip_prefix(':') {
        Some(port) => {
            TcpListener::bind(format!("[::]:{port}")).or_else(|_| TcpListener::bind(format!("0.0.0.0:{port}")))
        }
        None => TcpListener::bind(addr),
    }
}

fn main() {
    let mut flags = FlagSet::from_env();
    flags
        .string("dir", ".", "Paper server directory holding start.sh, server.properties and whitelist.json")
        .string("listen", ":25565", "public address players connect to")
        .string(
            "public",
            "",
            "hostname or IP players use to reach this machine, needed to move them between the lobby and the server",
        )
        .duration("idle", Duration::from_secs(10 * 60), "stop the server after this long with nobody online")
        .string("hold", "", "while this file exists the server is not started and players stay in the lobby")
        .duration("boot", Duration::from_secs(5 * 60), "give up on a server that has not come up after this long")
        .string("name", "Minecraft", "server name shown in the server list and in lobby messages")
        .string("description", "", "second line shown in the server list while asleep")
        .string("version", &format!("Paper {}", lobby::VERSION), "version name shown in the server list while asleep")
        .int("max-players", 20, "player slots shown in the server list while asleep")
        .string("denied-hint", "", "second line of the kick message for players who are not whitelisted")
        .int("lobby-ping", 0, "ping in milliseconds shown for every player in the lobby")
        .string("tips", "", "file with one tip per line, broadcast on the server while players are moving")
        .duration("tip-every", Duration::from_secs(5 * 60), "time between tips")
        .string(
            "players",
            "",
            "file kept up to date with how many players are on the server and in the lobby, read by waity-bot",
        );
    flags.parse_env();

    let public = flags.get_string("public");
    if public.is_empty() {
        fatal!("waity: -public is required");
    }
    let listen_addr = flags.get_string("listen");
    let Some((_, port)) = listen_addr.rsplit_once(':') else {
        fatal!("address {listen_addr}: missing port in address");
    };
    let port: i32 = port.parse().unwrap_or_else(|err| fatal!("waity: -listen {listen_addr:?}: {err}"));
    let dir = PathBuf::from(flags.get_string("dir"));
    let server = props::load(dir.join("server.properties")).unwrap_or_else(|err| fatal!("{err}"));
    let Some(server_port) = server.get("server-port").filter(|p| !p.is_empty()) else {
        fatal!("waity: no server-port in server.properties");
    };
    if server.get("function-permission-level").and_then(|l| l.parse::<i64>().ok()).unwrap_or(0) < 3 {
        eprintln!("waity: /lobby needs function-permission-level=3 in server.properties");
    }
    let mut denied = Text::colored("You are not whitelisted.", "red");
    let hint = flags.get_string("denied-hint");
    if !hint.is_empty() {
        denied.text.push('\n');
        denied.extra = vec![Text::colored(hint, "gray")];
    }

    let config = Config {
        backend: format!("127.0.0.1:{server_port}"),
        level: server.get("level-name").cloned().unwrap_or_default(),
        public,
        port,
        hold: path(flags.get_string("hold")),
        idle: flags.get_duration("idle"),
        boot: flags.get_duration("boot"),
        tips: path(flags.get_string("tips")),
        tip_every: flags.get_duration("tip-every"),
        players: path(flags.get_string("players")),
        name: flags.get_string("name"),
        description: flags.get_string("description"),
        version: flags.get_string("version"),
        max_players: flags.get_int("max-players"),
        denied,
        dir,
    };
    let backend = config.backend.clone();
    let (wake, woken) = mpsc::sync_channel(1);
    let gate = Gate::new(config, flags.get_int("lobby-ping") as i32, wake).unwrap_or_else(|err| fatal!("{err}"));
    for signal in [SIGTERM, SIGINT] {
        signal_hook::flag::register(signal, Arc::clone(&gate.quit)).unwrap_or_else(|err| fatal!("{err}"));
    }

    let listener = listen(&listen_addr).unwrap_or_else(|err| fatal!("{err}"));
    eprintln!("waity: listening on {listen_addr}, server at {backend}");
    let acceptor = Arc::clone(&gate);
    thread::spawn(move || acceptor.accept(listener));
    gate.supervise(&woken);
}
