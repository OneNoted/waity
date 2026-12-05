use std::fs;
use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};

/// How many players are on the server and in the lobby, as written by waity
/// `-players` and read by waity-bot.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Count {
    #[serde(default)]
    pub up: bool,
    #[serde(default)]
    pub server: i64,
    #[serde(default)]
    pub lobby: i64,
}

pub fn load(path: impl AsRef<Path>) -> io::Result<Count> {
    let raw = fs::read(path)?;
    Ok(serde_json::from_slice(&raw)?)
}

pub fn save(path: impl AsRef<Path>, count: Count) -> io::Result<()> {
    let mut raw = serde_json::to_vec(&count)?;
    raw.push(b'\n');
    crate::files::replace(path, &raw)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_the_same_json_as_go() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("players.json");
        let count = Count { up: true, server: 3, lobby: 1 };
        save(&path, count).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "{\"up\":true,\"server\":3,\"lobby\":1}\n");
        assert_eq!(load(&path).unwrap(), count);
    }
}
