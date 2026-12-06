//! Online-mode login: the encryption handshake, Mojang's session check and configuration.

use std::io::{self, BufReader, Read, Write};
use std::net::TcpStream;
use std::sync::LazyLock;
use std::time::Duration;

use rsa::Pkcs1v15Encrypt;
use serde::Deserialize;

use super::crypto::{Decrypt, Encrypt, server_hash};
use super::packets::*;
use super::{Lobby, PACKET_LIMIT, Until};
use crate::mc::{self, Body, Text};

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Property {
    pub name: String,
    pub value: String,
    #[serde(default)]
    pub signature: String,
}

#[derive(Debug, Clone, Default)]
pub struct Profile {
    pub id: [u8; 16],
    pub name: String,
    pub properties: Vec<Property>,
}

/// The connection before encryption starts, and after.
pub type Plain = BufReader<Until<Box<dyn Read + Send>>>;
pub type Input = BufReader<Decrypt<Plain>>;

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}

impl Lobby {
    /// Encrypts the connection, verifies the account with Mojang and checks the whitelist.
    pub(super) fn login(
        &self,
        mut conn: TcpStream,
        mut input: Plain,
        name: &str,
    ) -> io::Result<(Profile, Encrypt<TcpStream>, Input)> {
        let challenge: [u8; 4] = rand::random();
        let mut hello = mc::string("");
        mc::append_varint(&mut hello, self.public.len() as i32);
        hello.extend(&self.public);
        mc::append_varint(&mut hello, challenge.len() as i32);
        hello.extend(challenge);
        hello.push(1);
        conn.write_all(&mc::frame(LOGIN_HELLO, &hello))?;

        let (id, mut body) = mc::read_packet(&mut input, 4096)?;
        if id != LOGIN_KEY {
            return Err(invalid(format!("expected the encryption reply, got packet {id}")));
        }
        let secret = self.decrypt(&mut body)?;
        let echoed = self.decrypt(&mut body)?;
        let Ok(secret) = <[u8; 16]>::try_from(secret) else {
            return Err(invalid("encryption handshake does not match"));
        };
        if echoed != challenge {
            return Err(invalid("encryption handshake does not match"));
        }

        let mut output = Encrypt::new(conn, &secret);
        let mut input = BufReader::new(Decrypt::new(input, &secret));

        let profile = match (self.auth)(name, &server_hash(&[&secret, &self.public])) {
            Ok(profile) => profile,
            Err(err) => {
                let _ = mc::kick(
                    &mut output,
                    &Text::new("Could not verify your Minecraft account. Restart the game and try again."),
                );
                return Err(err);
            }
        };
        if !self.opts.home.allowed(&profile.name) {
            let _ = mc::kick(&mut output, &self.opts.denied);
            return Err(invalid("not whitelisted"));
        }

        output.write_all(&login_finished_packet(&profile, &rand::random()))?;
        let (id, _) = mc::read_packet(&mut input, 64)?;
        if id != LOGIN_ACKNOWLEDGED {
            return Err(invalid(format!("expected the login acknowledgement, got packet {id}")));
        }
        Ok((profile, output, input))
    }

    fn decrypt(&self, body: &mut Body) -> io::Result<Vec<u8>> {
        let size = mc::read_varint(body)?;
        if size < 0 || size as usize > mc::remaining(body) {
            return Err(mc::err_too_long());
        }
        let mut sealed = vec![0; size as usize];
        body.read_exact(&mut sealed)?;
        self.key.decrypt(Pkcs1v15Encrypt, &sealed).map_err(io::Error::other)
    }

    /// Sends the recorded configuration and waits for the client to finish its side.
    pub(super) fn configure(&self, output: &mut Encrypt<TcpStream>, input: &mut Input) -> io::Result<()> {
        output.write_all(&self.config)?;
        loop {
            if mc::read_packet(input, PACKET_LIMIT)?.0 == CONFIG_FINISH {
                return Ok(());
            }
        }
    }
}

#[cfg_attr(feature = "insecure-offline-auth", allow(dead_code))]
#[derive(Deserialize)]
struct Reply {
    id: String,
    name: String,
    #[serde(default)]
    properties: Vec<Property>,
}

/// Asks Mojang's session server whether `name` really joined with this server hash.
#[cfg_attr(feature = "insecure-offline-auth", allow(dead_code))]
pub fn mojang(name: &str, hash: &str) -> io::Result<Profile> {
    static AGENT: LazyLock<ureq::Agent> =
        LazyLock::new(|| ureq::AgentBuilder::new().timeout(Duration::from_secs(10)).build());
    let url = "https://sessionserver.mojang.com/session/minecraft/hasJoined";
    let res = match AGENT.get(url).query("username", name).query("serverId", hash).call() {
        Ok(res) if res.status() == 200 => res,
        Ok(res) | Err(ureq::Error::Status(_, res)) => {
            return Err(io::Error::other(format!("session server answered {} {}", res.status(), res.status_text())));
        }
        Err(err) => return Err(io::Error::other(err)),
    };
    let reply: Reply = res.into_json()?;
    if reply.id.len() != 32 || !reply.id.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(invalid(format!("session server returned an odd id {:?}", reply.id)));
    }
    let id = u128::from_str_radix(&reply.id, 16).map_err(io::Error::other)?.to_be_bytes();
    Ok(Profile { id, name: reply.name, properties: reply.properties })
}
