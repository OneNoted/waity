use std::io::{BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::{Duration, Instant};

use rsa::pkcs8::DecodePublicKey;
use rsa::{Pkcs1v15Encrypt, RsaPublicKey};
use sha1::{Digest, Sha1};

use super::crypto::{Decrypt, Encrypt, server_hash};
use super::login::Profile;
use super::nbt::{Component, java_utf};
use super::*;

struct Bot {
    out: Encrypt<TcpStream>,
    inbox: Receiver<(i32, Vec<u8>)>,
    chunks: usize,
}

fn profile_for(name: &str) -> Profile {
    let sum = Sha1::digest(name);
    Profile { id: sum[..16].try_into().unwrap(), name: name.to_string(), properties: vec![] }
}

struct TestHome {
    up: bool,
    woken: Sender<String>,
}

impl Home for TestHome {
    fn up(&self) -> bool {
        self.up
    }
    fn held(&self) -> bool {
        false
    }
    fn allowed(&self, _: &str) -> bool {
        true
    }
    fn wake(&self, name: &str) {
        let _ = self.woken.send(name.to_string());
    }
}

fn new_lobby() -> (Arc<Lobby>, Receiver<String>) {
    let (woken, woke) = mpsc::channel();
    let opts = Options {
        name: "Example".into(),
        host: "play.example".into(),
        port: 25565,
        ping: 0,
        denied: Text::default(),
        home: Arc::new(TestHome { up: true, woken }),
    };
    (Lobby::start(opts, Box::new(|name, _| Ok(profile_for(name)))).unwrap(), woke)
}

fn join(l: &Arc<Lobby>, name: &str) -> Bot {
    enter(l, name, false)
}

fn enter(l: &Arc<Lobby>, name: &str, visiting: bool) -> Bot {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    client.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    let (server, _) = listener.accept().unwrap();
    let (l, name) = (l.clone(), name.to_string());
    thread::spawn(move || {
        let reader = BufReader::new(server.try_clone().unwrap());
        l.serve(server, Box::new(reader), &name, PROTOCOL, visiting);
    });

    let mut r = BufReader::new(client.try_clone().unwrap());
    let (id, mut body) = mc::read_packet(&mut r, PACKET_LIMIT).unwrap();
    assert_eq!(id, LOGIN_HELLO);
    mc::read_string(&mut body, 20).unwrap();
    let mut field = || {
        let size = mc::read_varint(&mut body).unwrap();
        let mut raw = vec![0; size as usize];
        body.read_exact(&mut raw).unwrap();
        raw
    };
    let public = RsaPublicKey::from_public_key_der(&field()).unwrap();
    let challenge = field();

    let secret: [u8; 16] = rand::random();
    let seal = |plain: &[u8]| {
        let sealed = public.encrypt(&mut rand::thread_rng(), Pkcs1v15Encrypt, plain).unwrap();
        let mut out = mc::varint(sealed.len() as i32);
        out.extend(sealed);
        out
    };
    let mut reply = seal(&secret);
    reply.extend(seal(&challenge));
    (&client).write_all(&mc::frame(LOGIN_KEY, &reply)).unwrap();

    let mut out = Encrypt::new(client, &secret);
    let mut r = BufReader::new(Decrypt::new(r, &secret));
    assert_eq!(mc::read_packet(&mut r, PACKET_LIMIT).unwrap().0, LOGIN_FINISHED);
    mc::write_packet(&mut out, LOGIN_ACKNOWLEDGED, &[]).unwrap();
    while mc::read_packet(&mut r, PACKET_LIMIT).unwrap().0 != CONFIG_FINISH {}
    mc::write_packet(&mut out, CONFIG_FINISH, &[]).unwrap();

    let (sender, inbox) = mpsc::channel();
    thread::spawn(move || {
        while let Ok((id, mut body)) = mc::read_packet(&mut r, PACKET_LIMIT) {
            if sender.send((id, mc::read_rest(&mut body))).is_err() {
                return;
            }
        }
    });
    Bot { out, inbox, chunks: 0 }
}

impl Bot {
    fn send(&mut self, id: i32, body: &[u8]) {
        self.out.write_all(&mc::frame(id, body)).unwrap();
    }

    fn wait_for(&mut self, what: &str, id: i32, contains: &[u8]) -> Vec<u8> {
        let end = Instant::now() + Duration::from_secs(5);
        loop {
            let left = end.saturating_duration_since(Instant::now());
            let (got, body) =
                self.inbox.recv_timeout(left).unwrap_or_else(|err| panic!("never received {what}: {err}"));
            self.chunks += usize::from(got == OUT_CHUNK);
            if got == id && (contains.is_empty() || body.windows(contains.len()).any(|window| window == contains)) {
                return body;
            }
        }
    }
}

fn bytes<const N: usize>(values: [f64; N]) -> Vec<u8> {
    doubles(values).collect()
}

fn with_flag(mut body: Vec<u8>, flag: u8) -> Vec<u8> {
    body.push(flag);
    body
}

#[test]
fn players_share_the_lobby() {
    let (l, woke) = new_lobby();
    let mut alex = join(&l, "Alex");
    alex.wait_for("the world login", OUT_LOGIN, &[]);
    assert_eq!(woke.recv().unwrap(), "Alex");
    alex.wait_for("the spawn teleport", OUT_PLAYER_POSITION, &bytes([0.5, 65.0, 0.5]));
    assert!((1..=400).contains(&alex.chunks), "alex received {} chunks", alex.chunks);

    let mut steve = join(&l, "Steve");
    let steve_id = profile_for("Steve").id;
    alex.wait_for("steve in the tab list", OUT_PLAYER_INFO_UPDATE, b"Steve");
    alex.wait_for("steve's body", OUT_ADD_ENTITY, &steve_id);
    steve.wait_for("alex's body", OUT_ADD_ENTITY, &[0x9f, 0x01]);

    steve.send(IN_ACCEPT_TELEPORT, &mc::varint(1));
    steve.send(IN_MOVE_POS, &with_flag(bytes([3.0, 65.0, 4.0]), 1));
    alex.wait_for("steve's movement", OUT_POSITION_SYNC, &bytes([3.0, 65.0, 4.0]));

    steve.send(IN_CHAT, &mc::string("hello there"));
    alex.wait_for("steve's chat line", OUT_SYSTEM_CHAT, b"hello there");
    alex.wait_for("the lobby music", OUT_SOUND, b"block.note_block.bass");

    steve.send(IN_MOVE_POS, &with_flag(bytes([3.0, 40.0, 4.0]), 0));
    steve.wait_for("the fall rescue", OUT_PLAYER_POSITION, &bytes([0.5, 65.0, 0.5]));

    assert_eq!(l.follow(), 2, "transferred players");
    alex.wait_for("the transfer", OUT_TRANSFER, b"play.example");
    steve.wait_for("the transfer", OUT_TRANSFER, b"play.example");
}

#[test]
fn visitors_stay_until_they_ask_to_go_back() {
    let (l, woke) = new_lobby();
    let mut alex = enter(&l, "Alex", true);
    alex.wait_for("the visitor notice", OUT_SYSTEM_CHAT, b"/back");
    assert!(woke.try_recv().is_err(), "a visitor woke the server");
    assert_eq!(l.follow(), 0, "a visitor was moved out");
    assert!(!l.sent("alex"));
    alex.send(IN_CHAT_COMMAND, &mc::string("back"));
    alex.wait_for("the way back", OUT_TRANSFER, b"play.example");
    assert!(l.sent("ALEX") && !l.sent("alex"), "alex is not reported exactly once as on the way to the server");
}

#[test]
fn checkpoint_changes_where_a_fall_lands() {
    let (l, _) = new_lobby();
    let mut alex = join(&l, "Alex");
    alex.send(IN_ACCEPT_TELEPORT, &mc::varint(1));

    let [x, y, z] = l.course.checkpoints[0].respawn;
    alex.send(IN_MOVE_POS, &with_flag(bytes([x, y, z]), 1));
    alex.wait_for("the checkpoint notice", OUT_ACTION_BAR, b"Checkpoint 1 of");
    alex.send(IN_MOVE_POS, &with_flag(bytes([x, 30.0, z]), 0));
    alex.wait_for("the rescue to the checkpoint", OUT_PLAYER_POSITION, &bytes([x, y, z]));
}

fn hex(raw: &[u8]) -> String {
    raw.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[test]
fn packets_match_a_real_server() {
    let id = u128::from_str_radix("53f8dbbade2a382f82f1a4560a3c07d5", 16).unwrap().to_be_bytes();
    let walker = Profile { id, name: "Walker".into(), properties: vec![] };
    let at = Position { x: 0.5, y: -63.0, z: 0.5, ..Position::default() };
    for (name, got, want) in [
        (
            "player info",
            player_info_packet(&walker, 0),
            "ff0153f8dbbade2a382f82f1a4560a3c07d50657616c6b65720000020100000001",
        ),
        (
            "add entity",
            add_player_packet(10, &walker.id, &at),
            "0a53f8dbbade2a382f82f1a4560a3c07d59f013fe0000000000000c04f8000000000003fe00000000000000000000000",
        ),
        (
            "position sync",
            position_sync_packet(10, &at),
            "0a003fe0000000000000c04f8000000000003fe0000000000000000000000000000000",
        ),
        ("remove entity", remove_entity_packet(10), "010a"),
        ("info remove", player_info_remove_packet(&walker.id), "0153f8dbbade2a382f82f1a4560a3c07d5"),
    ] {
        assert_eq!(hex(&got[2..]), want, "{name}");
    }
}

#[test]
fn server_hash_matches_known_digests() {
    for (name, want) in [
        ("Notch", "4ed1f46bbe04bc756bcb17c0c7ce3e4632f06a48"),
        ("jeb_", "-7c9d5b0044c130109a5d7b5fb5c317c02b4e28c1"),
        ("simon", "88e16a1019277b15d58faf0541e11910eb756f6"),
    ] {
        assert_eq!(server_hash(&[name.as_bytes()]), want, "{name}");
    }
}

#[test]
fn every_song_composes() {
    let playlist = &*music::PLAYLIST;
    assert!(playlist.iter().all(|tune| tune.steps.iter().any(|hits| !hits.is_empty())));
}

#[test]
fn components_use_javas_utf() {
    assert_eq!(java_utf("a\0\u{e9}\u{1f600}"), [b'a', 0xc0, 0x80, 0xc3, 0xa9, 0xed, 0xa0, 0xbd, 0xed, 0xb8, 0x80]);
    let hello = Component { text: "hi", color: "red", ..Default::default() }.nbt();
    assert_eq!(hex(&hello), "0a0800047465787400026869080005636f6c6f72000372656400");
}

#[test]
fn recordings_round_trip_and_trim() {
    let packets = parse_recording(recording::RECORDING).unwrap();
    assert!(packets.iter().any(|p| p.phase == PHASE_CONFIGURATION) && packets.iter().any(|p| p.phase == PHASE_PLAY));
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("lobby.rec");
    save_recording(&path, &packets).unwrap();
    assert_eq!(std::fs::read(path).unwrap(), recording::RECORDING);

    let extra = vec![
        Packet { phase: PHASE_PLAY, id: OUT_SET_TIME, body: vec![1] },
        Packet { phase: PHASE_PLAY, id: OUT_SET_TIME, body: vec![2] },
        Packet { phase: PHASE_PLAY, id: OUT_KEEP_ALIVE, body: vec![] },
        Packet { phase: PHASE_PLAY, id: OUT_CHUNK, body: [0, 0, 0, 100, 0, 0, 0, 0].to_vec() },
        Packet { phase: PHASE_PLAY, id: OUT_CHUNK, body: [0, 0, 0, 0, 0, 0, 0, 0].to_vec() },
        Packet { phase: PHASE_CONFIGURATION, id: CONFIG_FINISH, body: vec![] },
    ];
    let kept = trim(extra).unwrap();
    assert_eq!(kept.iter().map(|p| p.id).collect::<Vec<_>>(), [OUT_SET_TIME, OUT_CHUNK]);
    assert_eq!(kept[0].body, [1]);
}
