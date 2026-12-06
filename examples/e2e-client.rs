//! Scripted Minecraft 26.3 client that walks one player through waity: join while the server sleeps,
//! get transferred once it is up, visit the lobby with `/lobby`, come back with `/back`, then leave.
//!
//! `cargo run --example e2e-client -- [waity address] [player name]`
//!
//! The client speaks neither Mojang authentication nor compression, so the server behind waity must run
//! with `online-mode=false` and `network-compression-threshold=-1`, and waity must be built with
//! `--features insecure-offline-auth`. Exits non-zero on the first thing that goes wrong.

use std::error::Error;
use std::io::{self, BufReader, Read, Write};
use std::net::TcpStream;
use std::process::ExitCode;
use std::sync::LazyLock;
use std::thread::sleep;
use std::time::{Duration, Instant};

use aes::Aes128;
use cfb8::cipher::generic_array::GenericArray;
use cfb8::cipher::{BlockDecryptMut, BlockEncryptMut, KeyIvInit};
use rsa::pkcs8::DecodePublicKey;
use rsa::{Pkcs1v15Encrypt, RsaPublicKey};
use waity::lobby::PROTOCOL;
use waity::mc::{self, Body};

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

macro_rules! bail {
    ($($arg:tt)*) => { return Err(format!($($arg)*).into()) };
}

/// Clientbound packet ids of the login, configuration and play phases.
mod pkt {
    pub const LOGIN_DISCONNECT: i32 = 0;
    pub const LOGIN_HELLO: i32 = 1;
    pub const LOGIN_FINISHED: i32 = 2;
    pub const LOGIN_COMPRESSION: i32 = 3;
    pub const CONFIG_DISCONNECT: i32 = 2;
    pub const CONFIG_FINISH: i32 = 3;
    pub const CONFIG_KEEP_ALIVE: i32 = 4;
    pub const CONFIG_PING: i32 = 5;
    pub const CONFIG_KNOWN_PACKS: i32 = 15;
    pub const CHUNK_BATCH_FINISHED: i32 = 11;
    pub const PLAY_DISCONNECT: i32 = 32;
    pub const PLAY_KEEP_ALIVE: i32 = 45;
    pub const PLAY_LOGIN: i32 = 50;
    pub const PLAY_PING: i32 = 62;
    pub const PLAY_POSITION: i32 = 73;
    pub const PLAY_CHAT: i32 = 124;
    pub const PLAY_TRANSFER: i32 = 132;
}

static START: LazyLock<Instant> = LazyLock::new(Instant::now);

fn log(msg: impl AsRef<str>) {
    println!("[client {:>8.3}] {}", START.elapsed().as_secs_f64(), msg.as_ref());
}

fn contains(haystack: &[u8], needle: &str) -> bool {
    haystack.windows(needle.len()).any(|w| w == needle.as_bytes())
}

fn bytes(r: &mut Body) -> io::Result<Vec<u8>> {
    let mut data = vec![0; mc::read_varint(r)? as usize];
    r.read_exact(&mut data)?;
    Ok(data)
}

struct Encrypt<W>(W, cfb8::Encryptor<Aes128>);

impl<W: Write> Write for Encrypt<W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let mut data = buf.to_vec();
        for byte in &mut data {
            self.1.encrypt_block_mut(GenericArray::from_mut_slice(std::slice::from_mut(byte)));
        }
        self.0.write_all(&data)?;
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.0.flush()
    }
}

struct Decrypt<R>(R, cfb8::Decryptor<Aes128>);

impl<R: Read> Read for Decrypt<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.0.read(buf)?;
        for byte in &mut buf[..n] {
            self.1.decrypt_block_mut(GenericArray::from_mut_slice(std::slice::from_mut(byte)));
        }
        Ok(n)
    }
}

struct Conn {
    r: Box<dyn Read>,
    w: Box<dyn Write>,
}

impl Conn {
    fn send(&mut self, id: i32, body: &[u8]) -> Result {
        Ok(self.w.write_all(&mc::frame(id, body))?)
    }

    fn read(&mut self) -> Result<(i32, Vec<u8>)> {
        let (id, mut body) = mc::read_packet(&mut self.r, 1 << 24)?;
        Ok((id, mc::read_rest(&mut body)))
    }

    /// Answers the key request: everything after this is encrypted.
    fn encrypt(&mut self, mut hello: Body) -> Result {
        mc::read_string(&mut hello, 20)?;
        let key = RsaPublicKey::from_public_key_der(&bytes(&mut hello)?)?;
        let challenge = bytes(&mut hello)?;
        let secret: [u8; 16] = rand::random();
        let mut reply = Vec::new();
        for plain in [&secret[..], &challenge] {
            let sealed = key.encrypt(&mut rand::thread_rng(), Pkcs1v15Encrypt, plain)?;
            mc::append_varint(&mut reply, sealed.len() as i32);
            reply.extend(sealed);
        }
        self.send(1, &reply)?;
        let w = std::mem::replace(&mut self.w, Box::new(io::sink()));
        let r = std::mem::replace(&mut self.r, Box::new(io::empty()));
        self.w = Box::new(Encrypt(w, cfb8::Encryptor::new(&secret.into(), &secret.into())));
        self.r = Box::new(BufReader::new(Decrypt(r, cfb8::Decryptor::new(&secret.into(), &secret.into()))));
        Ok(())
    }

    /// Plays until a transfer arrives, which is returned, or until `until(id, body)` holds.
    fn play(&mut self, what: &str, mut until: impl FnMut(i32, &[u8]) -> bool) -> Result<Option<(String, i32)>> {
        loop {
            let (id, body) = self.read().map_err(|err| format!("connection ended while waiting for {what}: {err}"))?;
            match id {
                pkt::PLAY_DISCONNECT => bail!("kicked while waiting for {what}: {}", String::from_utf8_lossy(&body)),
                pkt::PLAY_KEEP_ALIVE => self.send(28, &body)?,
                pkt::PLAY_PING => self.send(45, &body)?,
                pkt::CHUNK_BATCH_FINISHED => self.send(11, &64f32.to_be_bytes())?,
                pkt::PLAY_POSITION => {
                    let mut b = io::Cursor::new(&body);
                    let teleport = mc::read_varint(&mut b)?;
                    let at = b.position() as usize;
                    let mut confirm = mc::varint(teleport);
                    confirm.extend(&body[at..at + 24]); // x, y, z
                    confirm.extend(&body[at + 48..at + 56]); // yaw, pitch
                    self.send(0, &confirm)?;
                    self.send(44, &[])?;
                }
                pkt::PLAY_TRANSFER => {
                    let mut b: Body = io::Cursor::new(body);
                    return Ok(Some((mc::read_string(&mut b, 255)?, mc::read_varint(&mut b)?)));
                }
                _ if until(id, &body) => return Ok(None),
                _ => {}
            }
        }
    }

    /// Plays until `until(id, body)` holds, and fails if the player is transferred first.
    fn reach(&mut self, what: &str, until: impl FnMut(i32, &[u8]) -> bool) -> Result {
        match self.play(what, until)? {
            None => Ok(()),
            Some((host, port)) => bail!("transferred to {host}:{port} while waiting for {what}"),
        }
    }

    /// Plays until the player is transferred.
    fn transfer(&mut self, step: &str) -> Result {
        let Some((host, port)) = self.play(step, |_, _| false)? else { bail!("{step}: expected a transfer") };
        log(format!("{step}: transfer to {host}:{port}"));
        Ok(())
    }
}

struct Client<'a> {
    addr: &'a str,
    name: &'a str,
}

impl Client<'_> {
    /// Connects with the given handshake intent, logs in and finishes the configuration phase.
    fn connect(&self, next: i32) -> Result<Conn> {
        let (host, port) = self.addr.rsplit_once(':').ok_or("the address needs a port")?;
        let stream = TcpStream::connect(self.addr)?;
        stream.set_read_timeout(Some(Duration::from_secs(120)))?;
        let mut c = Conn { r: Box::new(BufReader::new(stream.try_clone()?)), w: Box::new(stream) };
        c.send(0, &mc::handshake(PROTOCOL, host, port.parse()?, next))?;
        let mut hello = mc::string(self.name);
        hello.extend([0u8; 16]);
        c.send(0, &hello)?;
        loop {
            let (id, body) = c.read()?;
            match id {
                pkt::LOGIN_DISCONNECT => bail!("kicked during login: {}", String::from_utf8_lossy(&body)),
                pkt::LOGIN_HELLO => {
                    c.encrypt(io::Cursor::new(body))?;
                    log("encryption enabled");
                }
                pkt::LOGIN_FINISHED => break c.send(3, &[])?,
                pkt::LOGIN_COMPRESSION => bail!("the server enabled compression, set network-compression-threshold=-1"),
                other => log(format!("login packet {other}")),
            }
        }
        let mut info = mc::string("en_us");
        info.push(16); // view distance
        mc::append_varint(&mut info, 0); // chat mode
        info.extend([1, 0x7f]); // chat colors, skin parts
        mc::append_varint(&mut info, 1); // main hand
        info.extend([0, 1]); // text filtering, server listing
        mc::append_varint(&mut info, 0); // particles
        c.send(0, &info)?;
        loop {
            let (id, body) = c.read()?;
            match id {
                pkt::CONFIG_DISCONNECT => bail!("kicked during configuration: {}", String::from_utf8_lossy(&body)),
                pkt::CONFIG_FINISH => break c.send(3, &[])?,
                pkt::CONFIG_KEEP_ALIVE => c.send(4, &body)?,
                pkt::CONFIG_PING => c.send(5, &body)?,
                pkt::CONFIG_KNOWN_PACKS => c.send(7, &body)?,
                _ => {}
            }
        }
        Ok(c)
    }

    fn run(&self) -> Result {
        log("1. joining while the server is asleep");
        let mut c = self.connect(mc::NEXT_LOGIN)?;
        c.reach("the lobby notice", |id, b| id == pkt::PLAY_CHAT && contains(b, "about to start"))?;
        log("in the lobby, got the 'about to start' notice; waiting for Paper to boot");
        c.transfer("2. server came up")?;
        drop(c);

        log("3. reconnecting with transfer intent, should be forwarded to Paper");
        let mut c = self.connect(mc::NEXT_TRANSFER)?;
        c.reach("Paper's play login", |id, _| id == pkt::PLAY_LOGIN)?;
        log("on Paper: received play login");
        sleep(Duration::from_secs(3));
        log("4. running /trigger lobby on Paper");
        c.send(7, &mc::string("trigger lobby"))?;
        c.transfer("4. data pack /lobby")?;
        drop(c);

        log("5. reconnecting as a lobby visitor");
        let mut c = self.connect(mc::NEXT_TRANSFER)?;
        c.reach("the visitor notice", |id, b| id == pkt::PLAY_CHAT && contains(b, "/back"))?;
        log("visiting the lobby, got the /back notice");
        log("6. typing /back");
        c.send(7, &mc::string("back"))?;
        c.transfer("6. /back")?;
        drop(c);

        let mut c = self.connect(mc::NEXT_TRANSFER)?;
        c.reach("Paper's play login", |id, _| id == pkt::PLAY_LOGIN)?;
        log("7. back on Paper; disconnecting so waity can idle the server out");
        sleep(Duration::from_secs(2));
        drop(c);
        log("client done");
        Ok(())
    }
}

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    let addr = args.next().unwrap_or_else(|| "127.0.0.1:25565".into());
    let name = args.next().unwrap_or_else(|| "Alex".into());
    LazyLock::force(&START);
    match (Client { addr: &addr, name: &name }).run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("e2e-client: {err}");
            ExitCode::FAILURE
        }
    }
}
