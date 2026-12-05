use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::Path;

/// Reads a Java `.properties` file such as `server.properties` the simple way:
/// `key=value` lines, with lines whose key starts with `#` skipped.
pub fn load(path: impl AsRef<Path>) -> io::Result<HashMap<String, String>> {
    let raw = fs::read(path)?;
    Ok(parse(&String::from_utf8_lossy(&raw)))
}

pub fn parse(text: &str) -> HashMap<String, String> {
    let mut values = HashMap::new();
    for line in text.lines() {
        if let Some((key, value)) = line.split_once('=')
            && !key.starts_with('#')
        {
            values.insert(key.trim().to_string(), value.trim().to_string());
        }
    }
    values
}

#[cfg(test)]
mod tests {
    #[test]
    fn parses_server_properties() {
        let values = super::parse(
            "#Minecraft server properties\r\nserver-port=25570\r\n level-name = realm \n#rcon.port=1\nmotd=a=b\n",
        );
        assert_eq!(values["server-port"], "25570");
        assert_eq!(values["level-name"], "realm");
        assert_eq!(values["motd"], "a=b");
        assert!(!values.contains_key("rcon.port") && !values.contains_key("#rcon.port"));
    }
}
