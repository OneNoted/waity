//! The gate between the lobby and the real server: starts it, watches it and stops it.

use std::fs;
use std::io;
use std::process::{Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

use waity::flags::format_duration;
use waity::lobby::{Home, Lobby, Options};
use waity::players::{self, Count};
use waity::{mc, whitelist};

use crate::Config;

const POLL: Duration = Duration::from_secs(5);
const GRACE: Duration = Duration::from_secs(120);
/// How often a waiting loop looks at the shutdown flag.
const STEP: Duration = Duration::from_millis(200);

/// The embedded `/lobby` data pack, as (path inside the pack, contents).
const PACK: &[(&str, &str)] = &{
    macro_rules! pack {
        ($($path:literal),*) => { [$(($path, include_str!(concat!("../../pack/", $path)))),*] };
    }
    pack!(
        "pack.mcmeta",
        "data/minecraft/tags/function/load.json",
        "data/minecraft/tags/function/tick.json",
        "data/waity/function/load.mcfunction",
        "data/waity/function/lobby.mcfunction",
        "data/waity/function/tick.mcfunction"
    )
};

pub struct Gate {
    pub cfg: Config,
    pub up: AtomicBool,
    /// Set by SIGTERM and SIGINT.
    pub quit: Arc<AtomicBool>,
    wake: SyncSender<String>,
    /// Set right after construction: the lobby needs the gate as its `Home`.
    lobby: OnceLock<Arc<Lobby>>,
    shown: Mutex<Option<Count>>,
}

impl Gate {
    /// The gate and its lobby. `wake` gets the name of the player whose join should start the server.
    pub fn new(cfg: Config, ping: i32, wake: SyncSender<String>) -> io::Result<Arc<Gate>> {
        let gate = Arc::new(Gate {
            cfg,
            up: AtomicBool::new(false),
            quit: Arc::default(),
            wake,
            lobby: OnceLock::new(),
            shown: Mutex::new(None),
        });
        let lobby = Lobby::new(Options {
            name: gate.cfg.name.clone(),
            host: gate.cfg.public.clone(),
            port: gate.cfg.port,
            ping,
            denied: gate.cfg.denied.clone(),
            home: gate.clone(),
        })?;
        let _ = gate.lobby.set(lobby);
        Ok(gate)
    }

    pub fn lobby(&self) -> &Arc<Lobby> {
        self.lobby.get().expect("the lobby is set by Gate::new")
    }

    /// Starts the server whenever somebody asks for it, until shutdown.
    pub fn supervise(self: &Arc<Self>, woken: &Receiver<String>) {
        let mut next = Instant::now() + POLL;
        loop {
            match wait(woken, next, &self.quit) {
                Wait::Quit => break,
                Wait::Msg(name) => {
                    if let Some(hold) = self.cfg.hold.as_ref().filter(|hold| hold.exists()) {
                        eprintln!("waity: {name} joined, staying lobby-only while {} exists", hold.display());
                        continue;
                    }
                    eprintln!("waity: {name} joined, starting the server");
                }
                Wait::Due => {
                    next = Instant::now() + POLL;
                    self.report(0);
                    if self.lobby().count() == 0 || self.held() {
                        continue;
                    }
                    eprintln!("waity: players are waiting in the lobby, starting the server");
                }
            }
            self.serve(woken);
            if self.quit.load(Relaxed) {
                break;
            }
        }
        if let Some(path) = &self.cfg.players {
            let _ = fs::remove_file(path);
        }
    }

    /// Runs the server until it exits, idles out or fails to boot, then moves the lobby's players over.
    fn serve(self: &Arc<Self>, woken: &Receiver<String>) {
        if let Err(err) = self.cfg.install_pack() {
            eprintln!("waity: cannot install the /lobby data pack: {err}");
        }
        let start = Command::new(self.cfg.dir.join("start.sh")).current_dir(&self.cfg.dir).stdin(Stdio::null()).spawn();
        let mut child = match start {
            Ok(child) => child,
            Err(err) => {
                eprintln!("waity: cannot start the server: {err}");
                thread::sleep(POLL);
                return;
            }
        };
        let pid = child.id() as i32;
        let (done, exited) = mpsc::channel();
        thread::spawn(move || done.send(child.wait()));

        self.watch(pid, &exited, woken);
        self.up.store(false, Relaxed);
        self.lobby().follow();
    }

    fn watch(self: &Arc<Self>, pid: i32, exited: &Receiver<io::Result<ExitStatus>>, woken: &Receiver<String>) {
        let started = Instant::now();
        let mut last_busy = started;
        let mut next = started + POLL;
        // The tip thread runs until this is dropped.
        let mut _quiet = None;
        loop {
            match wait(exited, next, &self.quit) {
                Wait::Msg(status) => return eprintln!("waity: server exited on its own: {}", describe(status)),
                Wait::Quit => {
                    eprintln!("waity: shutting down, stopping the server");
                    return stop(pid, exited);
                }
                Wait::Due => next += POLL,
            }
            let online = mc::online(&self.cfg.backend, Duration::from_secs(5)).ok();
            if !self.up() {
                if online.is_some() {
                    last_busy = Instant::now();
                    self.up.store(true, Relaxed);
                    let _ = woken.try_recv();
                    let (quiet, tipping) = mpsc::channel();
                    _quiet = Some(quiet);
                    let gate = Arc::clone(self);
                    thread::spawn(move || gate.tip(tipping));
                    let took = Duration::from_secs(started.elapsed().as_secs_f64().round() as u64);
                    eprintln!("waity: server is up after {}", format_duration(took));
                } else if started.elapsed() >= self.cfg.boot {
                    eprintln!("waity: server did not come up within {}, stopping it", format_duration(self.cfg.boot));
                    return stop(pid, exited);
                } else {
                    self.report(0);
                    continue;
                }
            }
            if let Some(online) = online {
                self.report(online);
            }
            let waiting = self.lobby().count();
            let moved = self.lobby().follow();
            if moved > 0 {
                eprintln!("waity: moved {moved} player(s) from the lobby to the server");
            }
            if online.is_some_and(|n| n > 0) || waiting > 0 {
                last_busy = Instant::now();
            } else if last_busy.elapsed() >= self.cfg.idle {
                eprintln!("waity: nobody online for {}, stopping the server", format_duration(self.cfg.idle));
                self.up.store(false, Relaxed);
                return stop(pid, exited);
            }
        }
    }

    /// Writes the players file, but only when the count changed.
    fn report(&self, server: i64) {
        let Some(path) = &self.cfg.players else { return };
        let now = Count { up: self.up(), server, lobby: self.lobby().count() as i64 };
        let mut shown = self.shown.lock().unwrap();
        if *shown == Some(now) {
            return;
        }
        match players::save(path, now) {
            Ok(()) => *shown = Some(now),
            Err(err) => eprintln!("waity: cannot write the player count: {err}"),
        }
    }
}

impl Home for Gate {
    fn up(&self) -> bool {
        self.up.load(Relaxed)
    }

    fn held(&self) -> bool {
        self.cfg.hold.as_ref().is_some_and(|hold| hold.exists())
    }

    fn allowed(&self, name: &str) -> bool {
        match whitelist::load(self.cfg.dir.join("whitelist.json")) {
            Ok(entries) => whitelist::has_name(&entries, name),
            Err(err) => {
                eprintln!("waity: whitelist: {err}");
                false
            }
        }
    }

    fn wake(&self, name: &str) {
        let _ = self.wake.try_send(name.to_string());
    }
}

impl Config {
    /// Writes the `/lobby` data pack into the world, pointing it at the public address.
    pub fn install_pack(&self) -> io::Result<()> {
        let level = if self.level.is_empty() { "world" } else { &self.level };
        let target = self.dir.join(level).join("datapacks/waity");
        let port = self.port.to_string();
        for (path, raw) in PACK {
            let to = target.join(path);
            fs::create_dir_all(to.parent().unwrap_or(&target))?;
            fs::write(to, raw.replace("{host}", &self.public).replace("{port}", &port))?;
        }
        Ok(())
    }
}

enum Wait<T> {
    Msg(T),
    /// The deadline passed.
    Due,
    Quit,
}

/// Waits for a message until `due`, in short steps so a shutdown request is noticed promptly.
fn wait<T>(rx: &Receiver<T>, due: Instant, quit: &AtomicBool) -> Wait<T> {
    loop {
        if quit.load(Relaxed) {
            return Wait::Quit;
        }
        let left = due.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Wait::Due;
        }
        match rx.recv_timeout(left.min(STEP)) {
            Ok(msg) => return Wait::Msg(msg),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return Wait::Quit,
        }
    }
}

/// Asks the server to stop, and kills it if it has not exited after the grace period.
fn stop(pid: i32, exited: &Receiver<io::Result<ExitStatus>>) {
    // SAFETY: plain syscalls on a child we spawned and have not reaped yet.
    unsafe { libc::kill(pid, libc::SIGTERM) };
    if exited.recv_timeout(GRACE).is_err() {
        eprintln!("waity: server ignored SIGTERM for {}, killing it", format_duration(GRACE));
        unsafe { libc::kill(pid, libc::SIGKILL) };
        let _ = exited.recv();
    }
}

/// How Go prints the result of `cmd.Wait()`.
fn describe(status: io::Result<ExitStatus>) -> String {
    match status {
        Ok(status) if status.success() => "<nil>".to_string(),
        Ok(status) => status.code().map_or_else(|| status.to_string(), |code| format!("exit status {code}")),
        Err(err) => err.to_string(),
    }
}
