//! Decides for every incoming connection whether the lobby, the status reply or the real server gets it.

use std::io::{self, BufReader, Read};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use waity::lobby::Home;
use waity::mc::{self, NEXT_LOGIN, NEXT_STATUS, NEXT_TRANSFER};

use crate::server::Gate;

struct Arrival {
    next: i32,
    protocol: i32,
    name: String,
}

/// Records the raw bytes read through it, to replay them to the real server.
struct Tap {
    inner: TcpStream,
    read: Vec<u8>,
    done: bool,
}

impl Read for Tap {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.inner.read(buf)?;
        if !self.done {
            self.read.extend_from_slice(&buf[..n]);
        }
        Ok(n)
    }
}

fn not_joining() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "neither a status ping nor a login")
}

/// Reads the handshake and, unless it asks for the status, the login start.
fn read_arrival(r: &mut impl Read) -> io::Result<Arrival> {
    let (id, mut body) = mc::read_packet(r, 2048)?;
    if id != 0 {
        return Err(not_joining());
    }
    let handshake = mc::parse_handshake(&mut body)?;
    let mut arrival = Arrival { next: handshake.next, protocol: handshake.protocol, name: String::new() };
    match arrival.next {
        NEXT_STATUS => return Ok(arrival),
        NEXT_LOGIN | NEXT_TRANSFER => {}
        _ => return Err(not_joining()),
    }
    let (id, mut body) = mc::read_packet(r, 2048)?;
    if id != 0 {
        return Err(not_joining());
    }
    arrival.name = mc::read_string(&mut body, 64)?;
    Ok(arrival)
}

impl Gate {
    pub fn accept(self: &Arc<Self>, listener: TcpListener) {
        for conn in listener.incoming() {
            match conn {
                Ok(conn) => {
                    let gate = Arc::clone(self);
                    thread::spawn(move || gate.handle(conn));
                }
                Err(_) => thread::sleep(Duration::from_millis(100)),
            }
        }
    }

    fn handle(&self, mut client: TcpStream) {
        let timeout = Some(Duration::from_secs(5));
        let _ = client.set_read_timeout(timeout);
        let _ = client.set_write_timeout(timeout);
        let up = self.up();
        let Ok(inner) = client.try_clone() else { return };
        let mut reader = BufReader::new(Tap { inner, read: Vec::new(), done: false });
        let arrival = read_arrival(&mut reader);
        reader.get_mut().done = true;

        match arrival {
            Ok(a) if up && a.next == NEXT_TRANSFER && !self.lobby().sent(&a.name) && self.allowed(&a.name) => {
                eprintln!("waity: {} is visiting the lobby", a.name);
                self.lobby().serve(client, Box::new(reader), &a.name, a.protocol, true);
            }
            _ if up => {
                let _ = client.set_read_timeout(None);
                let _ = client.set_write_timeout(None);
                forward(client, &self.cfg.backend, &reader.into_inner().read);
            }
            Err(_) => {}
            Ok(a) if a.next == NEXT_STATUS => self.status(&mut client, &mut reader, a.protocol),
            Ok(a) if !self.allowed(&a.name) => {
                let _ = mc::kick(&mut client, &self.cfg.denied);
            }
            Ok(a) => self.lobby().serve(client, Box::new(reader), &a.name, a.protocol, false),
        }
    }
}

/// Proxies the connection to the real server, which gets `replay` first, until either side hangs up.
fn forward(client: TcpStream, backend: &str, replay: &[u8]) {
    let Ok(server) = waity::dial(backend, Duration::from_secs(3)) else { return };
    let mut head = mc::proxy_header(client.peer_addr().ok(), client.local_addr().ok());
    head.extend_from_slice(replay);
    if io::Write::write_all(&mut &server, &head).is_err() {
        return;
    }
    let pipe = |from: &TcpStream, to: &TcpStream| {
        let _ = io::copy(&mut &*from, &mut &*to);
        let _ = from.shutdown(Shutdown::Both);
        let _ = to.shutdown(Shutdown::Both);
    };
    thread::scope(|scope| {
        scope.spawn(|| pipe(&client, &server));
        pipe(&server, &client);
    });
}

#[cfg(test)]
mod tests {
    use std::io::Read as _;
    use std::net::SocketAddr;
    use std::sync::mpsc::{self, Receiver};

    use tempfile::TempDir;
    use waity::lobby::PROTOCOL;
    use waity::whitelist::{self, Entry};

    use super::*;
    use crate::Config;

    struct Rig {
        woken: Receiver<String>,
        front: SocketAddr,
        _dir: TempDir,
    }

    impl Rig {
        fn open(backend: &str, up: bool) -> Rig {
            let dir = tempfile::tempdir().unwrap();
            whitelist::save(dir.path().join("whitelist.json"), &[Entry { uuid: "0".into(), name: "Steve".into() }])
                .unwrap();
            let cfg = Config {
                dir: dir.path().into(),
                backend: backend.into(),
                name: "Example".into(),
                public: "play.example".into(),
                port: 25565,
                version: "Paper".into(),
                max_players: 20,
                denied: mc::Text::new("You are not whitelisted."),
                ..Config::default()
            };
            let (wake, woken) = mpsc::sync_channel(1);
            let gate = Gate::new(cfg, 0, wake).unwrap();
            gate.up.store(up, std::sync::atomic::Ordering::Relaxed);
            let front = TcpListener::bind("127.0.0.1:0").unwrap();
            let addr = front.local_addr().unwrap();
            let acceptor = Arc::clone(&gate);
            thread::spawn(move || acceptor.accept(front));
            Rig { woken, front: addr, _dir: dir }
        }

        fn arrive(&self, next: i32, name: &str) -> TcpStream {
            let mut conn = TcpStream::connect(self.front).unwrap();
            let timeout = Some(Duration::from_secs(3));
            conn.set_read_timeout(timeout).unwrap();
            conn.set_write_timeout(timeout).unwrap();
            mc::write_packet(&mut conn, 0, &mc::handshake(PROTOCOL, "play.example", 25565, next)).unwrap();
            let body = if next == NEXT_STATUS { Vec::new() } else { mc::string(name) };
            mc::write_packet(&mut conn, 0, &body).unwrap();
            conn
        }
    }

    fn reply(conn: TcpStream) -> (i32, String) {
        match mc::read_packet(&mut BufReader::new(conn), 1 << 16) {
            Ok((id, mut body)) => (id, mc::read_string(&mut body, 1 << 16).unwrap_or_default()),
            Err(err) => (-1, err.to_string()),
        }
    }

    #[test]
    fn sleeping_server_answers_for_itself() {
        let rig = Rig::open("127.0.0.1:1", false);

        let (id, status) = reply(rig.arrive(NEXT_STATUS, ""));
        assert!(
            id == 0 && status.contains(r#""protocol":777"#) && status.contains("asleep"),
            "server list reply {id}: {status}"
        );
        let (id, kick) = reply(rig.arrive(NEXT_LOGIN, "Herobrine"));
        assert!(id == 0 && kick.contains("not whitelisted"), "stranger got {id}: {kick}");
        let (id, _) = reply(rig.arrive(NEXT_LOGIN, "steve"));
        assert_eq!(id, 1, "the lobby did not start a login for a whitelisted player");
        if let Ok(name) = rig.woken.recv_timeout(Duration::from_millis(200)) {
            panic!("{name} woke the server without logging in");
        }
    }

    #[test]
    fn running_server_gets_everyone_except_lobby_visitors() {
        let backend = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = backend.local_addr().unwrap().to_string();
        let (tell, reached) = mpsc::channel();
        thread::spawn(move || {
            for mut conn in backend.incoming().flatten() {
                let mut raw = [0u8; 512];
                let mut n = 0;
                while !String::from_utf8_lossy(&raw[..n]).contains("Steve") {
                    match conn.read(&mut raw[n..]) {
                        Ok(more) if more > 0 => n += more,
                        _ => break,
                    }
                }
                let _ = tell.send(String::from_utf8_lossy(&raw[..n]).into_owned());
            }
        });
        let rig = Rig::open(&addr, true);

        rig.arrive(NEXT_LOGIN, "Steve");
        let got = reached.recv_timeout(Duration::from_secs(3)).expect("a normal join never reached the server");
        assert!(
            got.starts_with("PROXY TCP4 ") && got.contains("play.example") && got.contains("Steve"),
            "the server received {got:?}"
        );

        let (id, _) = reply(rig.arrive(NEXT_TRANSFER, "Steve"));
        assert_eq!(id, 1, "the lobby did not start a login for the visitor");
        if let Ok(got) = reached.try_recv() {
            panic!("the visitor reached the server: {got:?}");
        }
    }

    #[test]
    fn lobby_command_pack_points_at_the_public_address() {
        let dir = tempfile::tempdir().unwrap();
        let cfg = Config {
            dir: dir.path().into(),
            level: "realm".into(),
            public: "play.example".into(),
            port: 25577,
            ..Config::default()
        };
        for _ in 0..2 {
            cfg.install_pack().unwrap();
        }
        let function =
            std::fs::read_to_string(dir.path().join("realm/datapacks/waity/data/waity/function/lobby.mcfunction"))
                .unwrap();
        assert!(function.contains("transfer play.example 25577 @s"), "lobby function: {function:?}");
    }
}
