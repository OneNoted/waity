use std::collections::BTreeMap;
use std::fmt;
use std::io;
use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};

use waity::whitelist::{self, Entry};

#[derive(Debug)]
pub enum Error {
    Taken,
    Io(io::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Error::Taken => f.write_str("account already claimed by another Discord user"),
            Error::Io(err) => err.fmt(f),
        }
    }
}

impl From<io::Error> for Error {
    fn from(err: io::Error) -> Error {
        Error::Io(err)
    }
}

/// What claiming an account did: the account it replaced, and whether anything changed.
#[derive(Debug)]
pub struct Claim {
    pub replaced: Option<Entry>,
    pub changed: bool,
}

/// Keeps the whitelist and the record of which Discord user owns which account in step.
pub struct Store {
    links: PathBuf,
    whitelist: PathBuf,
    lock: Mutex<()>,
}

impl Store {
    pub fn new(links: impl Into<PathBuf>, whitelist: impl Into<PathBuf>) -> Store {
        Store { links: links.into(), whitelist: whitelist.into(), lock: Mutex::new(()) }
    }

    /// Whitelists `account` for a Discord user, dropping the account they held before.
    pub fn claim(&self, discord_id: &str, account: &Entry) -> Result<Claim, Error> {
        let _held = self.lock.lock().unwrap_or_else(PoisonError::into_inner);

        let mut links: BTreeMap<String, Entry> = whitelist::read_json(&self.links)?.flatten().unwrap_or_default();
        if links.iter().any(|(owner, linked)| linked.uuid == account.uuid && owner != discord_id) {
            return Err(Error::Taken);
        }

        let mut entries = whitelist::load(&self.whitelist)?;
        let mut claim = Claim { replaced: None, changed: true };
        match links.get(discord_id) {
            Some(previous) if previous.uuid == account.uuid => claim.changed = false,
            Some(previous) => {
                entries = whitelist::without(&entries, &previous.uuid);
                claim.replaced = Some(previous.clone());
            }
            None => {}
        }
        entries = whitelist::with(&entries, account.clone());
        links.insert(discord_id.to_string(), account.clone());

        whitelist::save(&self.whitelist, &entries)?;
        whitelist::write_json(&self.links, &links)?;
        Ok(claim)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(uuid: &str, name: &str) -> Entry {
        Entry { uuid: uuid.into(), name: name.into() }
    }

    #[test]
    fn each_discord_user_holds_one_account() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("links.json"), dir.path().join("whitelist.json"));
        whitelist::save(&store.whitelist, &[entry("admin", "AddedByHand")]).unwrap();

        let (alex, steve) = (entry("a", "Alex"), entry("s", "Steve"));
        store.claim("discord-1", &alex).unwrap();
        assert!(matches!(store.claim("discord-2", &alex), Err(Error::Taken)));
        let claim = store.claim("discord-1", &steve).unwrap();
        assert_eq!(claim.replaced.map(|e| e.name).as_deref(), Some("Alex"));

        let entries = whitelist::load(&store.whitelist).unwrap();
        assert!(
            entries.len() == 2
                && whitelist::has_name(&entries, "Steve")
                && whitelist::has_name(&entries, "AddedByHand")
        );
        assert!(!whitelist::has_name(&entries, "Alex"), "whitelist after switch: {entries:?}");
        store.claim("discord-2", &alex).expect("freed account should be claimable");
    }

    #[test]
    fn claiming_the_same_account_again_changes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("links.json"), dir.path().join("whitelist.json"));
        let alex = entry("a", "Alex");
        assert!(store.claim("discord-1", &alex).unwrap().changed);
        let again = store.claim("discord-1", &alex).unwrap();
        assert!(!again.changed && again.replaced.is_none());
        assert_eq!(whitelist::load(&store.whitelist).unwrap(), [alex]);
    }
}
