use std::error::Error;
use std::sync::LazyLock;
use std::time::Duration;

use regex::Regex;
use serde::Deserialize;
use waity::whitelist::Entry;

static VALID_NAME: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[A-Za-z0-9_]{3,16}$").unwrap());

#[derive(Deserialize)]
struct Profile {
    #[serde(default)]
    id: String,
    #[serde(default)]
    name: String,
}

/// Looks the account up at Mojang. `Ok(None)` means there is no such account.
pub fn lookup(name: &str) -> Result<Option<Entry>, Box<dyn Error>> {
    if !VALID_NAME.is_match(name) {
        return Ok(None);
    }
    let agent = ureq::AgentBuilder::new().try_proxy_from_env(true).timeout(Duration::from_secs(10)).build();
    let res = match agent.get(&format!("https://api.mojang.com/users/profiles/minecraft/{name}")).call() {
        Ok(res) => res,
        Err(ureq::Error::Status(404, _)) => return Ok(None),
        Err(err) => return Err(err.into()),
    };
    match res.status() {
        200 => {}
        204 => return Ok(None),
        status => return Err(format!("mojang answered {status} {}", res.status_text()).into()),
    }

    let Profile { id, name } = res.into_json()?;
    if id.len() != 32 || !id.is_ascii() {
        return Err(format!("mojang returned an odd id {id:?}").into());
    }
    let uuid = format!("{}-{}-{}-{}-{}", &id[..8], &id[8..12], &id[12..16], &id[16..20], &id[20..]);
    Ok(Some(Entry { uuid, name }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_names_never_reach_mojang() {
        for name in ["ab", "seventeen_chars_xx", "with space", "ümlaut", "trailing\n", ""] {
            assert!(lookup(name).unwrap().is_none(), "{name:?}");
        }
    }
}
