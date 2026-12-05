//! Records the clientbound packets of a real server into the lobby's `lobby.rec`.

use std::io::{self, BufReader, Cursor, Read};
use std::net::TcpStream;
use std::time::{Duration, Instant};

use waity::flags::FlagSet;
use waity::lobby::{self, PHASE_CONFIGURATION, PHASE_PLAY, PROTOCOL, Packet};
use waity::{dial, fatal, mc};

const PACKET_LIMIT: usize = 1 << 24;

struct Client {
    conn: TcpStream,
    r: BufReader<TcpStream>,
    packets: Vec<Packet>,
}

fn main() {
    let mut flags = FlagSet::from_env();
    flags
        .string("addr", "127.0.0.1:25572", "offline-mode server to record")
        .string("name", "Recorder", "player name to join as")
        .string("out", "src/lobby/world/lobby.rec", "file to write the clientbound packets to")
        .int("seconds", 30, "how long to stay connected, long enough for every chunk to arrive");
    flags.parse_env();
    let (addr, name, out) = (flags.get_string("addr"), flags.get_string("name"), flags.get_string("out"));
    let seconds = flags.get_int("seconds");

    let conn = dial(&addr, Duration::from_secs(5)).unwrap_or_else(|err| fatal!("{err}"));
    let r = BufReader::new(conn.try_clone().unwrap_or_else(|err| fatal!("{err}")));
    let mut c = Client { conn, r, packets: Vec::new() };
    let host = addr.rsplit_once(':').map_or("", |(host, _)| host).trim_matches(['[', ']']);

    c.send(0, &mc::handshake(PROTOCOL, host, 25565, mc::NEXT_LOGIN));
    c.send(0, &[mc::string(&name), vec![0; 16]].concat());
    c.login();
    c.configure();
    c.play(Duration::from_secs(seconds.max(0) as u64));

    let recorded = c.packets.len();
    let kept = lobby::trim(c.packets).unwrap_or_else(|err| fatal!("{err}"));
    lobby::save_recording(&out, &kept).unwrap_or_else(|err| fatal!("{err}"));
    eprintln!("recorded {recorded} packets, kept the {} the lobby replays in {out}", kept.len());
}

impl Client {
    fn send(&self, id: i32, body: &[u8]) {
        mc::write_packet(&mut &self.conn, id, body).unwrap_or_else(|err| fatal!("{err}"));
    }

    fn read(&mut self) -> (i32, Vec<u8>) {
        let (id, mut body) = mc::read_packet(&mut self.r, PACKET_LIMIT).unwrap_or_else(|err| fatal!("{err}"));
        (id, mc::read_rest(&mut body))
    }

    fn login(&mut self) {
        loop {
            let (id, body) = self.read();
            match id {
                0 => fatal!("kicked during login: {}", String::from_utf8_lossy(&body)),
                2 => return self.send(3, &[]),
                3 => fatal!("server enabled compression; set network-compression-threshold=-1"),
                _ => {}
            }
        }
    }

    fn configure(&mut self) {
        let mut info = mc::string("en_us");
        info.push(16);
        mc::append_varint(&mut info, 0);
        info.extend([1, 0x7f]);
        mc::append_varint(&mut info, 1);
        info.extend([0, 1]);
        mc::append_varint(&mut info, 0);
        self.send(0, &info);

        loop {
            let (id, body) = self.read();
            self.packets.push(Packet { phase: PHASE_CONFIGURATION, id, body: body.clone() });
            match id {
                2 => fatal!("kicked during configuration: {}", String::from_utf8_lossy(&body)),
                3 => return self.send(3, &[]),
                4 => self.send(4, &body),
                5 => self.send(5, &body),
                15 => self.send(7, &body),
                _ => {}
            }
        }
    }

    fn play(&mut self, stay: Duration) {
        let end = Instant::now() + stay;
        while let Some(left) = end.checked_duration_since(Instant::now()).filter(|left| !left.is_zero()) {
            let _ = self.conn.set_read_timeout(Some(left));
            let (id, mut body) = match mc::read_packet(&mut self.r, PACKET_LIMIT) {
                Ok(packet) => packet,
                Err(err) if matches!(err.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut) => continue,
                Err(err) => fatal!("{err}"),
            };
            let raw = mc::read_rest(&mut body);
            self.packets.push(Packet { phase: PHASE_PLAY, id, body: raw.clone() });
            match id {
                32 => fatal!("kicked: {}", String::from_utf8_lossy(&raw)),
                45 => self.send(28, &raw),
                62 => self.send(45, &raw),
                11 => self.send(11, &64f32.to_be_bytes()),
                73 => {
                    let mut r = Cursor::new(raw);
                    let teleport = mc::read_varint(&mut r).unwrap_or(0);
                    let mut change = [0; 56];
                    if r.read_exact(&mut change).is_err() {
                        change = [0; 56];
                    }
                    let mut confirm = mc::varint(teleport);
                    confirm.extend(&change[..24]);
                    confirm.extend(&change[48..]);
                    self.send(0, &confirm);
                    self.send(44, &[]);
                }
                _ => {}
            }
        }
    }
}
