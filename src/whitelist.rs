use std::fs;
use std::io;
use std::path::Path;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

/// One entry of Paper's `whitelist.json`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    #[serde(default)]
    pub uuid: String,
    #[serde(default)]
    pub name: String,
}

pub fn load(path: impl AsRef<Path>) -> io::Result<Vec<Entry>> {
    Ok(read_json(path)?.unwrap_or_default())
}

pub fn save(path: impl AsRef<Path>, entries: &[Entry]) -> io::Result<()> {
    write_json(path, &entries)
}

/// Reports whether a player with this name is listed, ignoring case.
pub fn has_name(entries: &[Entry], name: &str) -> bool {
    entries.iter().any(|e| e.name.to_lowercase() == name.to_lowercase())
}

pub fn without(entries: &[Entry], uuid: &str) -> Vec<Entry> {
    entries.iter().filter(|e| e.uuid != uuid).cloned().collect()
}

pub fn with(entries: &[Entry], entry: Entry) -> Vec<Entry> {
    let mut kept = without(entries, &entry.uuid);
    kept.push(entry);
    kept
}

/// Reads JSON from `path`. A missing or blank file reads as `None`.
pub fn read_json<T: DeserializeOwned>(path: impl AsRef<Path>) -> io::Result<Option<T>> {
    let raw = match fs::read(path) {
        Ok(raw) => raw,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(err),
    };
    if raw.iter().all(u8::is_ascii_whitespace) {
        return Ok(None);
    }
    Ok(Some(serde_json::from_slice(&raw)?))
}

/// Writes `value` as indented JSON with a trailing newline, replacing the file atomically.
pub fn write_json<T: Serialize + ?Sized>(path: impl AsRef<Path>, value: &T) -> io::Result<()> {
    let mut raw = serde_json::to_vec_pretty(value)?;
    raw.push(b'\n');
    crate::files::replace(path, &raw)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_paper_whitelist() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("whitelist.json");
        assert!(load(&path).unwrap().is_empty());
        fs::write(&path, "  \n").unwrap();
        assert!(load(&path).unwrap().is_empty());

        let entries =
            with(&[Entry { uuid: "1".into(), name: "Alex".into() }], Entry { uuid: "2".into(), name: "Steve".into() });
        save(&path, &entries).unwrap();
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            "[\n  {\n    \"uuid\": \"1\",\n    \"name\": \"Alex\"\n  },\n  {\n    \"uuid\": \"2\",\n    \"name\": \"Steve\"\n  }\n]\n"
        );
        let loaded = load(&path).unwrap();
        assert!(has_name(&loaded, "steve") && !has_name(&loaded, "Herobrine"));
        assert_eq!(without(&loaded, "1").len(), 1);
    }
}
