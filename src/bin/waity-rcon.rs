//! Runs one command on the Paper server over RCON, using the settings in its `server.properties`.

use std::path::Path;
use std::time::Duration;

use waity::fatal;
use waity::flags::FlagSet;
use waity::rcon::Target;

fn main() {
    let mut flags = FlagSet::from_env();
    flags.string("dir", ".", "Paper server directory holding server.properties");
    flags.parse_env();
    if flags.args().is_empty() {
        eprintln!("usage: waity-rcon [-dir server] <command...>");
        std::process::exit(2);
    }
    let target = Target::from_properties(Path::new(&flags.get_string("dir")).join("server.properties"));
    match target.and_then(|target| target.exec(&flags.args().join(" "), Duration::from_secs(10))) {
        Ok(out) => println!("{out}"),
        Err(err) => fatal!("{err}"),
    }
}
