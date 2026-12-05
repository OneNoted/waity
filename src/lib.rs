//! Shared code for the waity binaries: the Minecraft protocol pieces, the lobby,
//! RCON, and the small files waity and waity-bot keep on disk.

pub mod files;
pub mod flags;
pub mod lobby;
pub mod mc;
pub mod players;
pub mod props;
pub mod rcon;
pub mod tips;
pub mod whitelist;

use std::io;
use std::net::{TcpStream, ToSocketAddrs};
use std::time::Duration;

/// Prints the message to stderr and exits with status 1, like Go's `log.Fatal`.
#[macro_export]
macro_rules! fatal {
    ($($arg:tt)*) => {{
        eprintln!($($arg)*);
        std::process::exit(1)
    }};
}

/// Connects to `addr` ("host:port"), trying each resolved address in turn.
pub fn dial(addr: &str, timeout: Duration) -> io::Result<TcpStream> {
    let mut last = None;
    for target in addr.to_socket_addrs()? {
        match TcpStream::connect_timeout(&target, timeout) {
            Ok(stream) => return Ok(stream),
            Err(err) => last = Some(err),
        }
    }
    Err(last.unwrap_or_else(|| io::Error::new(io::ErrorKind::NotFound, format!("no address for {addr}"))))
}
