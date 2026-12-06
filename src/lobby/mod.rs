//! The waiting lobby: an online-mode server that replays a recorded world, lets players
//! run a small parkour course and transfers them to the real server once it is up.

mod course;
mod crypto;
mod login;
mod music;
mod nbt;
mod packets;
mod recording;
#[cfg(test)]
mod tests;

use std::cell::Cell;
use std::collections::{BTreeMap, HashMap};
use std::io::{self, BufReader, Read, Write};
use std::net::{Shutdown, TcpStream};
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError, Weak};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use rsa::RsaPrivateKey;
use rsa::pkcs8::EncodePublicKey;

use self::course::Course;
use self::crypto::Encrypt;
use self::login::Profile;
use self::nbt::Component;
use self::packets::*;
pub use self::recording::{Packet, parse_recording, save_recording, trim};
use crate::mc::{self, Body, Text};

pub const PROTOCOL: i32 = 777;
pub const VERSION: &str = "26.3";
pub const PHASE_CONFIGURATION: u8 = 1;
pub const PHASE_PLAY: u8 = 2;

const FIRST_ENTITY: i32 = 1_000_000;
const PACKET_LIMIT: usize = 1 << 21;
const QUEUE: usize = 512;
const LOGIN_TIMEOUT: Duration = Duration::from_secs(30);
const IDLE_TIMEOUT: Duration = Duration::from_secs(30);
const WRITE_TIMEOUT: Duration = Duration::from_secs(10);
const SENT_WINDOW: Duration = Duration::from_secs(30);
const DEPART_GRACE: Duration = Duration::from_secs(5);
const KEEP_ALIVE_EVERY: Duration = Duration::from_secs(10);

/// What the lobby needs to know about the real server.
pub trait Home: Send + Sync + 'static {
    fn up(&self) -> bool;
    fn held(&self) -> bool;
    fn allowed(&self, name: &str) -> bool;
    fn wake(&self, name: &str);
}

pub struct Options {
    pub name: String,
    pub host: String,
    pub port: i32,
    pub ping: i32,
    pub denied: mc::Text,
    pub home: Arc<dyn Home>,
}

type Auth = Box<dyn Fn(&str, &str) -> io::Result<Profile> + Send + Sync>;

/// The profile vanilla servers give `name` in offline mode.
#[cfg(feature = "insecure-offline-auth")]
fn offline(name: &str) -> Profile {
    use sha1::{Digest, Sha1};
    let hash = Sha1::digest(format!("OfflinePlayer:{name}"));
    Profile {
        id: hash[..16].try_into().expect("a SHA-1 digest is 20 bytes"),
        name: name.to_string(),
        properties: vec![],
    }
}

pub struct Lobby {
    opts: Options,
    auth: Auth,
    course: Course,
    key: RsaPrivateKey,
    public: Vec<u8>,
    config: Vec<u8>,
    world: Vec<u8>,
    state: Mutex<State>,
}

/// Everything the lobby lock guards. Players are keyed by their entity id.
struct State {
    players: BTreeMap<i32, Player>,
    sent: HashMap<String, Instant>,
    next: i32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Stage {
    Waiting,
    Visiting,
    Leaving,
}

#[derive(Clone, Copy, Default)]
struct Position {
    x: f64,
    y: f64,
    z: f64,
    yaw: f32,
    pitch: f32,
    on_ground: bool,
}

struct Player {
    profile: Profile,
    conn: Arc<TcpStream>,
    out: SyncSender<Vec<u8>>,
    at: Position,
    checkpoint: usize,
    teleport: i32,
    pending: i32,
    stage: Stage,
}

impl Player {
    /// Queues frames for the writer thread; a player who cannot keep up is disconnected.
    fn send(&self, frames: impl IntoIterator<Item = Vec<u8>>) {
        for data in frames {
            if self.out.try_send(data).is_err() {
                self.close();
                return;
            }
        }
    }

    fn close(&self) {
        let _ = self.conn.shutdown(Shutdown::Both);
    }
}

impl State {
    fn others(&self, except: Option<i32>, frames: &[Vec<u8>]) {
        for (&entity, p) in &self.players {
            if Some(entity) != except {
                p.send(frames.iter().cloned());
            }
        }
    }

    fn everyone(&self, frames: &[Vec<u8>]) {
        self.others(None, frames);
    }
}

/// Reads through to the socket with its read timeout set to what is left until `end`,
/// so a deadline covers a whole packet however slowly the bytes arrive.
struct Until<R> {
    inner: R,
    conn: TcpStream,
    end: Rc<Cell<Instant>>,
}

impl<R: Read> Read for Until<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let left = self.end.get().saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(io::ErrorKind::TimedOut.into());
        }
        self.conn.set_read_timeout(Some(left))?;
        self.inner.read(buf)
    }
}

impl Lobby {
    /// Loads the embedded recording and course, generates the RSA key and
    /// starts the keep-alive and music threads.
    pub fn new(opts: Options) -> io::Result<Arc<Lobby>> {
        #[cfg(feature = "insecure-offline-auth")]
        let auth: Auth = {
            eprintln!("lobby: WARNING: built with insecure-offline-auth, accounts are not verified");
            Box::new(|name, _| Ok(offline(name)))
        };
        #[cfg(not(feature = "insecure-offline-auth"))]
        let auth: Auth = Box::new(login::mojang);
        Lobby::start(opts, auth)
    }

    fn start(opts: Options, auth: Auth) -> io::Result<Arc<Lobby>> {
        let packets = parse_recording(recording::RECORDING)?;
        let course = Course::embedded()?;
        let key = RsaPrivateKey::new(&mut rand::thread_rng(), 1024).map_err(io::Error::other)?;
        let public = key.to_public_key().to_public_key_der().map_err(io::Error::other)?.as_bytes().to_vec();

        let (mut config, mut world) = (Vec::new(), Vec::new());
        for p in &packets {
            let frames = if p.phase == PHASE_CONFIGURATION { &mut config } else { &mut world };
            frames.extend(mc::frame(p.id, &p.body));
        }
        if config.is_empty() || world.is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "lobby: recording holds no configuration or world packets",
            ));
        }
        config.extend(mc::frame(CONFIG_FINISH, &[]));

        LazyLock::force(&music::PLAYLIST);
        let state = State { players: BTreeMap::new(), sent: HashMap::new(), next: FIRST_ENTITY };
        let lobby = Arc::new(Lobby { opts, auth, course, key, public, config, world, state: Mutex::new(state) });
        let weak = Arc::downgrade(&lobby);
        thread::spawn(move || keep_alive(weak));
        let weak = Arc::downgrade(&lobby);
        thread::spawn(move || music::run(weak));
        Ok(lobby)
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Players currently in the lobby.
    pub fn count(&self) -> usize {
        self.state().players.len()
    }

    /// Transfers waiting players once the server is up; returns how many were sent.
    pub fn follow(&self) -> usize {
        let mut guard = self.state();
        let State { players, sent, .. } = &mut *guard;
        let up = self.opts.home.up();
        let mut moved = 0;
        for p in players.values_mut() {
            match p.stage {
                Stage::Waiting if up => {
                    moved += 1;
                    self.depart(sent, p, &format!("{} is up. Teleporting you now!", self.opts.name));
                }
                Stage::Visiting if !up => p.stage = Stage::Waiting,
                _ => {}
            }
        }
        moved
    }

    /// Whether `name` was transferred to the server in the last 30 s (case-insensitive); forgets it.
    pub fn sent(&self, name: &str) -> bool {
        let at = self.state().sent.remove(&name.to_lowercase());
        at.is_some_and(|at| at.elapsed() < SENT_WINDOW)
    }

    /// Runs a player's whole lobby session. `reader` reads from `conn` and may hold
    /// bytes already buffered after the login start packet. Blocks until they leave.
    pub fn serve(
        self: &Arc<Self>,
        conn: TcpStream,
        reader: Box<dyn Read + Send>,
        name: &str,
        protocol: i32,
        visit: bool,
    ) {
        let _ = conn.set_write_timeout(Some(LOGIN_TIMEOUT));
        if protocol != PROTOCOL {
            let reason = format!("{} runs Minecraft {VERSION}. Switch your game to that version.", self.opts.name);
            let _ = mc::kick(&mut &conn, &Text::new(reason));
            return;
        }
        let (Ok(timer), Ok(handle)) = (conn.try_clone(), conn.try_clone()) else { return };
        let deadline = Rc::new(Cell::new(Instant::now() + LOGIN_TIMEOUT));
        let input = BufReader::new(Until { inner: reader, conn: timer, end: deadline.clone() });
        let (profile, mut output, mut input) = match self.login(conn, input, name) {
            Ok(session) => session,
            Err(err) => {
                eprintln!("lobby: {name} could not log in: {err}");
                return;
            }
        };
        if let Err(err) = self.configure(&mut output, &mut input) {
            eprintln!("lobby: {} dropped during configuration: {err}", profile.name);
            return;
        }

        let _ = handle.set_write_timeout(Some(WRITE_TIMEOUT));
        let (out, queue) = mpsc::sync_channel(QUEUE);
        thread::spawn(move || write(output, queue));
        let handle = Arc::new(handle);
        let stage = if visit { Stage::Visiting } else { Stage::Waiting };
        let me = self.join(Player {
            profile,
            conn: handle.clone(),
            out,
            at: Position::default(),
            checkpoint: 0,
            teleport: 0,
            pending: 0,
            stage,
        });
        loop {
            deadline.set(Instant::now() + IDLE_TIMEOUT);
            let Ok((id, body)) = mc::read_packet(&mut input, PACKET_LIMIT) else { break };
            self.handle(me, id, body);
        }
        let _ = handle.shutdown(Shutdown::Both);
        self.leave(me);
    }

    /// Adds `p` to the lobby, introduces it to everyone and returns its entity id.
    fn join(&self, mut p: Player) -> i32 {
        let mut guard = self.state();
        let st = &mut *guard;
        let home = &self.opts.home;
        let ping = self.opts.ping;
        let duplicates: Vec<i32> = st
            .players
            .iter()
            .filter(|(_, other)| other.profile.id == p.profile.id)
            .map(|(&entity, _)| entity)
            .collect();
        for entity in duplicates {
            st.players[&entity].close();
            self.remove(st, entity);
        }
        if p.stage == Stage::Visiting && !home.up() {
            p.stage = Stage::Waiting;
        }
        if p.stage == Stage::Waiting {
            home.wake(&p.profile.name);
        }
        st.next += 1;
        let me = st.next;
        p.at = self.spawn();
        (p.teleport, p.pending) = (1, 1);

        let mut names = vec![p.profile.name.clone()];
        p.send([
            self.world.clone(),
            commands_packet(&["back"]),
            teleport_packet(1, &p.at, 0),
            player_info_packet(&p.profile, ping),
        ]);
        for (&entity, other) in &st.players {
            names.push(other.profile.name.clone());
            p.send([
                player_info_packet(&other.profile, ping),
                add_player_packet(entity, &other.profile.id, &other.at),
                skin_parts_packet(entity),
                rotate_head_packet(entity, other.at.yaw),
            ]);
        }
        if !self.course.team.is_empty() {
            p.send([team_join_packet(&self.course.team, &names)]);
            st.everyone(&[team_join_packet(&self.course.team, &names[..1])]);
        }
        st.everyone(&[
            player_info_packet(&p.profile, ping),
            add_player_packet(me, &p.profile.id, &p.at),
            skin_parts_packet(me),
        ]);
        let notice = self.notice(&p);
        let name = p.profile.name.clone();
        st.players.insert(me, p);
        let joined =
            Component { translate: "multiplayer.player.joined", color: "yellow", with: &[&name], ..Default::default() };
        st.everyone(&[chat_packet(joined)]);
        st.players[&me].send([chat_packet(Component { text: &notice, color: "green", ..Default::default() })]);
        eprintln!("lobby: {name} joined ({} waiting)", st.players.len());
        me
    }

    fn leave(&self, me: i32) {
        let mut guard = self.state();
        let st = &mut *guard;
        if let Some(p) = st.players.get(&me) {
            p.close();
        }
        self.remove(st, me);
    }

    fn remove(&self, st: &mut State, me: i32) {
        let Some(p) = st.players.remove(&me) else { return };
        let name = p.profile.name.as_str();
        let left =
            Component { translate: "multiplayer.player.left", color: "yellow", with: &[name], ..Default::default() };
        st.everyone(&[remove_entity_packet(me), player_info_remove_packet(&p.profile.id), chat_packet(left)]);
        eprintln!("lobby: {name} left ({} waiting)", st.players.len());
    }

    fn notice(&self, p: &Player) -> String {
        let name = &self.opts.name;
        if p.stage == Stage::Visiting {
            format!("You are visiting the lobby. Type /back to return to {name}.")
        } else if self.opts.home.held() {
            format!("{name} is in lobby-only mode. The server is not being started right now.")
        } else {
            format!("{name} is about to start. You will be teleported there soon!")
        }
    }

    /// Sends the player to the real server and closes their connection shortly after.
    fn depart(&self, sent: &mut HashMap<String, Instant>, p: &mut Player, note: &str) {
        p.stage = Stage::Leaving;
        sent.insert(p.profile.name.to_lowercase(), Instant::now());
        p.send([
            chat_packet(Component { text: note, color: "green", ..Default::default() }),
            transfer_packet(&self.opts.host, self.opts.port),
        ]);
        let conn = p.conn.clone();
        thread::spawn(move || {
            thread::sleep(DEPART_GRACE);
            let _ = conn.shutdown(Shutdown::Both);
        });
    }

    fn back(&self, State { players, sent, .. }: &mut State, me: i32) {
        let Some(p) = players.get_mut(&me) else { return };
        if p.stage == Stage::Leaving {
            return;
        }
        if self.opts.home.up() {
            return self.depart(sent, p, &format!("Taking you back to {}.", self.opts.name));
        }
        p.stage = Stage::Waiting;
        p.send([chat_packet(Component { text: &self.notice(p), color: "green", ..Default::default() })]);
    }

    fn handle(&self, me: i32, id: i32, mut body: Body) {
        let mut guard = self.state();
        let st = &mut *guard;
        let Some(p) = st.players.get_mut(&me) else { return };
        let mut next = p.at;
        match id {
            IN_ACCEPT_TELEPORT => {
                if mc::read_varint(&mut body).is_ok_and(|confirmed| confirmed == p.pending) {
                    p.pending = 0;
                }
                return;
            }
            IN_CHAT_COMMAND => {
                if mc::read_string(&mut body, 256).is_ok_and(|command| command == "back") {
                    self.back(st, me);
                }
                return;
            }
            IN_CHAT => {
                if let Some(message) = mc::read_string(&mut body, 1024).ok().filter(|message| !message.is_empty()) {
                    eprintln!("lobby: <{}> {message}", p.profile.name);
                    let with = [p.profile.name.as_str(), message.as_str()];
                    let chat =
                        chat_packet(Component { translate: "chat.type.text", with: &with, ..Default::default() });
                    st.everyone(&[chat]);
                }
                return;
            }
            IN_MOVE_POS => {
                let Ok([x, y, z]) = read_doubles(&mut body) else { return };
                (next.x, next.y, next.z) = (x, y, z);
            }
            IN_MOVE_POS_ROT => {
                let (Ok([x, y, z]), Ok([yaw, pitch])) = (read_doubles(&mut body), read_floats(&mut body)) else {
                    return;
                };
                (next.x, next.y, next.z, next.yaw, next.pitch) = (x, y, z, yaw, pitch);
            }
            IN_MOVE_ROT => {
                let Ok([yaw, pitch]) = read_floats(&mut body) else { return };
                (next.yaw, next.pitch) = (yaw, pitch);
            }
            _ => return,
        }
        if let Ok(flags) = mc::read_byte(&mut body) {
            next.on_ground = flags & 1 != 0;
        }
        if p.pending != 0 {
            return;
        }
        p.at = next;
        st.others(Some(me), &[position_sync_packet(me, &next), rotate_head_packet(me, next.yaw)]);
        self.referee(st, me);
    }

    fn spawn(&self) -> Position {
        let [x, y, z] = self.course.spawn;
        Position { x, y, z, on_ground: true, ..Position::default() }
    }
}

fn read_doubles<const N: usize>(body: &mut Body) -> io::Result<[f64; N]> {
    let mut out = [0.0; N];
    for v in &mut out {
        let mut raw = [0; 8];
        body.read_exact(&mut raw)?;
        *v = f64::from_be_bytes(raw);
    }
    Ok(out)
}

fn read_floats<const N: usize>(body: &mut Body) -> io::Result<[f32; N]> {
    let mut out = [0.0; N];
    for v in &mut out {
        let mut raw = [0; 4];
        body.read_exact(&mut raw)?;
        *v = f32::from_be_bytes(raw);
    }
    Ok(out)
}

/// Writes queued frames to the player until the lobby lets go of them or the connection fails.
fn write(mut output: Encrypt<TcpStream>, queue: Receiver<Vec<u8>>) {
    for data in queue {
        if output.write_all(&data).is_err() {
            let _ = output.get_ref().shutdown(Shutdown::Both);
            return;
        }
    }
}

fn keep_alive(lobby: Weak<Lobby>) {
    loop {
        thread::sleep(KEEP_ALIVE_EVERY);
        let Some(lobby) = lobby.upgrade() else { return };
        let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| since.as_millis() as i64);
        lobby.state().everyone(&[keep_alive_packet(now)]);
    }
}
