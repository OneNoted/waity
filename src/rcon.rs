//! A minimal Source RCON client for Paper.

use std::io::{self, Read, Write};
use std::net::TcpStream;
use std::path::Path;
use std::time::Duration;

const TYPE_LOGIN: i32 = 3;
const TYPE_COMMAND: i32 = 2;

pub fn err_auth() -> io::Error {
    io::Error::new(io::ErrorKind::PermissionDenied, "rcon: wrong password")
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub addr: String,
    pub password: String,
}

impl Target {
    /// Reads the RCON settings from `server.properties`. The port defaults to 25575.
    pub fn from_properties(path: impl AsRef<Path>) -> io::Result<Target> {
        let values = crate::props::load(path)?;
        let password = values.get("rcon.password").map(String::as_str).unwrap_or("");
        if values.get("enable-rcon").map(String::as_str) != Some("true") || password.is_empty() {
            return Err(io::Error::other("rcon: server.properties needs enable-rcon=true and an rcon.password"));
        }
        let port = values.get("rcon.port").filter(|p| !p.is_empty()).map(String::as_str).unwrap_or("25575");
        Ok(Target { addr: format!("127.0.0.1:{port}"), password: password.to_string() })
    }

    pub fn open(&self, timeout: Duration) -> io::Result<Session> {
        let mut conn = crate::dial(&self.addr, timeout)?;
        conn.set_read_timeout(Some(timeout))?;
        conn.set_write_timeout(Some(timeout))?;
        send(&mut conn, 1, TYPE_LOGIN, &self.password)?;
        let (id, _) = receive(&mut conn)?;
        if id == -1 {
            return Err(err_auth());
        }
        Ok(Session { conn, next: 2 })
    }

    /// Opens a session, runs one command and returns its output.
    pub fn exec(&self, command: &str, timeout: Duration) -> io::Result<String> {
        self.open(timeout)?.run(command)
    }
}

pub struct Session {
    conn: TcpStream,
    next: i32,
}

impl Session {
    pub fn run(&mut self, command: &str) -> io::Result<String> {
        send(&mut self.conn, self.next, TYPE_COMMAND, command)?;
        self.next += 1;
        Ok(receive(&mut self.conn)?.1)
    }
}

impl crate::tips::Console for Session {
    fn run(&mut self, command: &str) -> io::Result<String> {
        Session::run(self, command)
    }
}

fn send(w: &mut impl Write, id: i32, kind: i32, body: &str) -> io::Result<()> {
    let mut frame = Vec::with_capacity(14 + body.len());
    frame.extend_from_slice(&((10 + body.len()) as u32).to_le_bytes());
    frame.extend_from_slice(&id.to_le_bytes());
    frame.extend_from_slice(&kind.to_le_bytes());
    frame.extend_from_slice(body.as_bytes());
    frame.extend_from_slice(&[0, 0]);
    w.write_all(&frame)
}

fn receive(r: &mut impl Read) -> io::Result<(i32, String)> {
    let mut head = [0u8; 12];
    r.read_exact(&mut head)?;
    let length = u32::from_le_bytes(head[0..4].try_into().unwrap()) as usize;
    if !(10..=1 << 16).contains(&length) {
        return Err(io::Error::new(io::ErrorKind::InvalidData, format!("rcon: bad frame length {length}")));
    }
    let mut rest = vec![0u8; length - 8];
    r.read_exact(&mut rest)?;
    let id = i32::from_le_bytes(head[4..8].try_into().unwrap());
    rest.truncate(rest.len() - 2);
    Ok((id, String::from_utf8_lossy(&rest).into_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::thread;

    fn props(dir: &Path, text: &str) -> std::path::PathBuf {
        let path = dir.join("server.properties");
        std::fs::write(&path, text).unwrap();
        path
    }

    #[test]
    fn reads_the_target_from_server_properties() {
        let dir = tempfile::tempdir().unwrap();
        let target = Target::from_properties(props(dir.path(), "enable-rcon=true\nrcon.password=hunter2\n")).unwrap();
        assert_eq!(target, Target { addr: "127.0.0.1:25575".into(), password: "hunter2".into() });
        let target =
            Target::from_properties(props(dir.path(), "enable-rcon=true\nrcon.password=x\nrcon.port=1234\n")).unwrap();
        assert_eq!(target.addr, "127.0.0.1:1234");
        assert!(Target::from_properties(props(dir.path(), "enable-rcon=false\nrcon.password=x\n")).is_err());
    }

    #[test]
    fn logs_in_and_runs_commands() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap().to_string();
        let server = thread::spawn(move || {
            for password_ok in [false, true] {
                let (mut conn, _) = listener.accept().unwrap();
                let mut head = [0u8; 12];
                conn.read_exact(&mut head).unwrap();
                let length = u32::from_le_bytes(head[0..4].try_into().unwrap()) as usize;
                let mut rest = vec![0u8; length - 8];
                conn.read_exact(&mut rest).unwrap();
                assert_eq!(i32::from_le_bytes(head[8..12].try_into().unwrap()), TYPE_LOGIN);
                send(&mut conn, if password_ok { 1 } else { -1 }, 2, "").unwrap();
                if !password_ok {
                    continue;
                }
                conn.read_exact(&mut head).unwrap();
                let length = u32::from_le_bytes(head[0..4].try_into().unwrap()) as usize;
                let mut rest = vec![0u8; length - 8];
                conn.read_exact(&mut rest).unwrap();
                assert_eq!(&rest[..rest.len() - 2], b"list");
                send(&mut conn, i32::from_le_bytes(head[4..8].try_into().unwrap()), 0, "There are 0 players").unwrap();
            }
        });
        let target = Target { addr, password: "pw".into() };
        let err = target.exec("list", Duration::from_secs(3)).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::PermissionDenied);
        assert_eq!(target.exec("list", Duration::from_secs(3)).unwrap(), "There are 0 players");
        server.join().unwrap();
    }
}
