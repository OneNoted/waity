use std::fs;
use std::io::Read;
use std::net::TcpStream;

use serde::Serialize;
use serde_json::{Value, json};
use waity::mc::{self, Text};

use crate::server::Gate;

/// The server list reply, with the keys in the order Go's map encoding gave them.
#[derive(Serialize)]
struct Status {
    description: Text,
    #[serde(skip_serializing_if = "Option::is_none")]
    favicon: Option<String>,
    players: Value,
    version: Value,
}

impl Gate {
    /// Answers the server list ping of a sleeping server.
    pub fn status(&self, conn: &mut TcpStream, r: &mut impl Read, protocol: i32) {
        loop {
            let Ok((id, mut body)) = mc::read_packet(r, 64) else { return };
            match id {
                0 => {
                    let cfg = &self.cfg;
                    let status = Status {
                        description: Text {
                            extra: vec![
                                Text { bold: true, ..Text::colored(&cfg.name, "white") },
                                Text::colored(" is asleep. Join to wake it up.\n", "green"),
                                Text::colored(&cfg.description, "gray"),
                            ],
                            ..Text::default()
                        },
                        favicon: fs::read(cfg.dir.join("server-icon.png"))
                            .ok()
                            .map(|icon| format!("data:image/png;base64,{}", base64(&icon))),
                        players: json!({ "max": cfg.max_players, "online": 0 }),
                        version: json!({ "name": cfg.version, "protocol": protocol }),
                    };
                    let reply = serde_json::to_string(&status).unwrap_or_default();
                    if mc::write_packet(conn, 0, &mc::string(&reply)).is_err() {
                        return;
                    }
                }
                1 => {
                    let _ = mc::write_packet(conn, 1, &mc::read_rest(&mut body));
                    return;
                }
                _ => return,
            }
        }
    }
}

/// Standard base64 with padding.
fn base64(data: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    data.chunks(3)
        .flat_map(|chunk| {
            let n = chunk.iter().enumerate().fold(0u32, |n, (i, byte)| n | u32::from(*byte) << (16 - 8 * i));
            (0..4)
                .map(move |i| if i <= chunk.len() { ALPHABET[(n >> (18 - 6 * i)) as usize & 63] as char } else { '=' })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn base64_matches_the_standard_encoding() {
        for (raw, encoded) in
            [("", ""), ("f", "Zg=="), ("fo", "Zm8="), ("foo", "Zm9v"), ("foob", "Zm9vYg=="), ("fooba", "Zm9vYmE=")]
        {
            assert_eq!(super::base64(raw.as_bytes()), encoded);
        }
        assert_eq!(super::base64(&[0xff, 0xfe, 0xfd, 0x00]), "//79AA==");
    }
}
