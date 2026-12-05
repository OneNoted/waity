//! Pro tips broadcast in the server chat while players are moving.

use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::SystemTime;

use rand::seq::SliceRandom;
use regex::Regex;

/// Somewhere to run server commands, normally an RCON session.
pub trait Console {
    fn run(&mut self, command: &str) -> io::Result<String>;
}

static READING: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(\S+) has the following entity data: (\[[^\]]*\])").unwrap());

#[derive(Debug, Default)]
pub struct Tipper {
    pub path: PathBuf,
    seen: HashMap<String, String>,
    deck: Vec<String>,
    read: Option<SystemTime>,
    last: String,
}

impl Tipper {
    pub fn new(path: impl Into<PathBuf>) -> Tipper {
        Tipper { path: path.into(), ..Tipper::default() }
    }

    /// Checks whether anybody moved since the last tick and, if so, posts the
    /// next tip. Returns the tip that was posted, or an empty string.
    pub fn tick(&mut self, console: &mut dyn Console) -> io::Result<String> {
        let mut now: HashMap<String, String> = HashMap::new();
        for field in ["Pos", "Rotation"] {
            let out = console.run(&format!("execute as @a run data get entity @s {field}"))?;
            for found in READING.captures_iter(&out) {
                now.entry(found[1].to_string()).or_default().push_str(&found[2]);
            }
        }
        let moved = now.iter().any(|(name, at)| self.seen.get(name) != Some(at));
        self.seen = now;
        if !moved {
            return Ok(String::new());
        }
        let tip = self.draw()?;
        if tip.is_empty() {
            return Ok(tip);
        }
        console.run(&format!("tellraw @a {}", message(&tip)))?;
        Ok(tip)
    }

    fn draw(&mut self) -> io::Result<String> {
        if let Ok(modified) = fs::metadata(&self.path).and_then(|m| m.modified())
            && self.read != Some(modified)
        {
            self.deck.clear();
            self.read = Some(modified);
        }
        if self.deck.is_empty() {
            self.deck = load(&self.path)?;
            if self.deck.is_empty() {
                return Ok(String::new());
            }
            self.deck.shuffle(&mut rand::thread_rng());
            let end = self.deck.len() - 1;
            if end > 0 && self.deck[end] == self.last {
                self.deck.swap(0, end);
            }
        }
        self.last = self.deck.pop().unwrap_or_default();
        Ok(self.last.clone())
    }
}

/// The `tellraw` component for a tip.
pub fn message(tip: &str) -> String {
    serde_json::json!({
        "text": "pro tip: ",
        "color": "gold",
        "extra": [{"text": tip, "color": "white"}],
    })
    .to_string()
}

/// Reads the tips, one per non-blank line. A missing file has no tips.
pub fn load(path: impl AsRef<Path>) -> io::Result<Vec<String>> {
    let raw = match fs::read(path) {
        Ok(raw) => raw,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(err) => return Err(err),
    };
    Ok(String::from_utf8_lossy(&raw)
        .split('\n')
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_string)
        .collect())
}

pub fn save(path: impl AsRef<Path>, all: &[String]) -> io::Result<()> {
    crate::files::replace(path, format!("{}\n", all.join("\n")).as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct FakeConsole {
        at: String,
        said: Vec<String>,
    }

    impl Console for FakeConsole {
        fn run(&mut self, command: &str) -> io::Result<String> {
            if command.starts_with("tellraw ") {
                self.said.push(command.to_string());
                return Ok(String::new());
            }
            if self.at.is_empty() {
                return Ok(String::new());
            }
            Ok(format!(
                "Alex has the following entity data: [{}]Steve has the following entity data: [0.5d, 64.0d, 0.5d]",
                self.at
            ))
        }
    }

    #[test]
    fn tips_only_go_out_while_someone_moves() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("tips.txt");
        fs::write(&path, "say \"hi\"\n\ndon't dig down\n").unwrap();
        let mut tipper = Tipper::new(&path);
        let mut console = FakeConsole::default();

        for (step, (at, tips)) in [
            ("", 0),
            ("1.0d, 64.0d, 1.0d", 1),
            ("1.0d, 64.0d, 1.0d", 1),
            ("1.0d, 64.0d, 1.0d", 1),
            ("9.0d, 64.0d, 1.0d", 2),
            ("3.0d, 64.0d, 1.0d", 3),
            ("", 3),
        ]
        .into_iter()
        .enumerate()
        {
            console.at = at.to_string();
            tipper.tick(&mut console).unwrap();
            assert_eq!(console.said.len(), tips, "step {step}");
        }
        let all = console.said.join("\n");
        assert!(all.contains(r#"say \"hi\""#) && all.contains("don't dig down"), "tips sent: {all}");
    }

    #[test]
    fn message_matches_go() {
        assert_eq!(
            message("use <b> & \"quotes\""),
            r#"{"color":"gold","extra":[{"color":"white","text":"use <b> & \"quotes\""}],"text":"pro tip: "}"#
        );
    }

    #[test]
    fn load_and_save_trim_blank_lines() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("tips.txt");
        assert!(load(&path).unwrap().is_empty());
        fs::write(&path, " a \r\n\n b\n").unwrap();
        assert_eq!(load(&path).unwrap(), vec!["a", "b"]);
        save(&path, &["x".to_string(), "y".to_string()]).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "x\ny\n");
    }
}
