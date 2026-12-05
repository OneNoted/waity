//! Minecraft protocol basics: varints, strings, packet framing, the handshake,
//! the server list ping, chat text and the PROXY protocol header.

use std::io::{self, BufReader, Cursor, Read, Write};
use std::net::SocketAddr;
use std::time::Duration;

use serde::Serialize;

pub const NEXT_STATUS: i32 = 1;
pub const NEXT_LOGIN: i32 = 2;
pub const NEXT_TRANSFER: i32 = 3;

const STATUS_LIMIT: usize = 1 << 22;

/// The body of a packet after its id, read with the `read_*` helpers.
pub type Body = Cursor<Vec<u8>>;

pub fn err_varint() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "mc: varint too long")
}

pub fn err_too_long() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "mc: length out of range")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Handshake {
    pub protocol: i32,
    pub next: i32,
}

pub fn read_byte(r: &mut impl Read) -> io::Result<u8> {
    let mut b = [0u8; 1];
    r.read_exact(&mut b)?;
    Ok(b[0])
}

pub fn read_varint(r: &mut impl Read) -> io::Result<i32> {
    let mut v: u32 = 0;
    let mut shift = 0;
    while shift < 35 {
        let b = read_byte(r)?;
        v |= u32::from(b & 0x7f).wrapping_shl(shift);
        if b & 0x80 == 0 {
            return Ok(v as i32);
        }
        shift += 7;
    }
    Err(err_varint())
}

pub fn append_varint(b: &mut Vec<u8>, v: i32) {
    let mut u = v as u32;
    while u >= 0x80 {
        b.push(u as u8 | 0x80);
        u >>= 7;
    }
    b.push(u as u8);
}

pub fn varint(v: i32) -> Vec<u8> {
    let mut b = Vec::with_capacity(5);
    append_varint(&mut b, v);
    b
}

pub fn append_string(b: &mut Vec<u8>, s: &str) {
    append_varint(b, s.len() as i32);
    b.extend_from_slice(s.as_bytes());
}

pub fn string(s: &str) -> Vec<u8> {
    let mut b = Vec::with_capacity(s.len() + 5);
    append_string(&mut b, s);
    b
}

/// Bytes left to read in a packet body.
pub fn remaining(r: &Body) -> usize {
    (r.get_ref().len() as u64).saturating_sub(r.position()) as usize
}

pub fn read_string(r: &mut Body, limit: usize) -> io::Result<String> {
    let n = read_varint(r)?;
    if n < 0 || n as usize > limit || n as usize > remaining(r) {
        return Err(err_too_long());
    }
    let mut buf = vec![0u8; n as usize];
    r.read_exact(&mut buf)?;
    Ok(String::from_utf8_lossy(&buf).into_owned())
}

/// Reads the rest of a packet body.
pub fn read_rest(r: &mut Body) -> Vec<u8> {
    let mut out = Vec::with_capacity(remaining(r));
    let _ = r.read_to_end(&mut out);
    out
}

/// Reads one uncompressed packet. `r` should be buffered: varints are read a byte at a time.
pub fn read_packet(r: &mut impl Read, limit: usize) -> io::Result<(i32, Body)> {
    let n = read_varint(r)?;
    if n <= 0 || n as usize > limit {
        return Err(err_too_long());
    }
    let mut buf = vec![0u8; n as usize];
    r.read_exact(&mut buf)?;
    let mut body = Cursor::new(buf);
    let id = read_varint(&mut body)?;
    Ok((id, body))
}

pub fn frame(id: i32, body: &[u8]) -> Vec<u8> {
    let mut payload = varint(id);
    payload.extend_from_slice(body);
    let mut out = varint(payload.len() as i32);
    out.extend_from_slice(&payload);
    out
}

pub fn write_packet(w: &mut impl Write, id: i32, body: &[u8]) -> io::Result<()> {
    w.write_all(&frame(id, body))
}

pub fn parse_handshake(body: &mut Body) -> io::Result<Handshake> {
    let protocol = read_varint(body)?;
    read_string(body, 1024)?;
    let mut port = [0u8; 2];
    body.read_exact(&mut port)?;
    let next = read_varint(body)?;
    Ok(Handshake { protocol, next })
}

pub fn append_handshake(b: &mut Vec<u8>, protocol: i32, host: &str, port: u16, next: i32) {
    append_varint(b, protocol);
    append_string(b, host);
    b.extend_from_slice(&port.to_be_bytes());
    append_varint(b, next);
}

pub fn handshake(protocol: i32, host: &str, port: u16, next: i32) -> Vec<u8> {
    let mut b = Vec::new();
    append_handshake(&mut b, protocol, host, port, next);
    b
}

/// Asks the server at `addr` how many players are online, announcing ourselves
/// through the PROXY protocol the way Paper expects behind waity.
pub fn online(addr: &str, timeout: Duration) -> io::Result<i64> {
    let mut conn = crate::dial(addr, timeout)?;
    conn.set_read_timeout(Some(timeout))?;
    conn.set_write_timeout(Some(timeout))?;
    let header = proxy_header(conn.local_addr().ok(), conn.peer_addr().ok());
    conn.write_all(&header)?;
    write_packet(&mut conn, 0, &handshake(0, "localhost", 25565, NEXT_STATUS))?;
    write_packet(&mut conn, 0, &[])?;
    let (id, mut body) = read_packet(&mut BufReader::new(&conn), STATUS_LIMIT)?;
    if id != 0 {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "mc: unexpected status reply"));
    }
    let raw = read_string(&mut body, STATUS_LIMIT)?;
    let status: serde_json::Value = serde_json::from_str(&raw)?;
    Ok(status["players"]["online"].as_i64().unwrap_or(0))
}

/// A PROXY protocol v1 header announcing a connection from `source` to `destination`.
pub fn proxy_header(source: Option<SocketAddr>, destination: Option<SocketAddr>) -> Vec<u8> {
    let (Some(src), Some(dst)) = (source, destination) else {
        return b"PROXY UNKNOWN\r\n".to_vec();
    };
    let v4 = |addr: &SocketAddr| match addr {
        SocketAddr::V4(a) => Some(*a.ip()),
        SocketAddr::V6(a) => a.ip().to_ipv4_mapped(),
    };
    if let (Some(s), Some(d)) = (v4(&src), v4(&dst)) {
        return format!("PROXY TCP4 {s} {d} {} {}\r\n", src.port(), dst.port()).into_bytes();
    }
    let sixteen = |addr: &SocketAddr| match addr {
        SocketAddr::V4(a) => format!("::ffff:{}", a.ip()),
        SocketAddr::V6(a) => match a.ip().to_ipv4_mapped() {
            Some(ip) => format!("::ffff:{ip}"),
            None => a.ip().to_string(),
        },
    };
    format!("PROXY TCP6 {} {} {} {}\r\n", sixteen(&src), sixteen(&dst), src.port(), dst.port()).into_bytes()
}

/// A JSON chat component, used for kick messages and the server list.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Text {
    pub text: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub color: String,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub bold: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub extra: Vec<Text>,
}

impl Text {
    pub fn new(text: impl Into<String>) -> Text {
        Text { text: text.into(), ..Text::default() }
    }

    pub fn colored(text: impl Into<String>, color: &str) -> Text {
        Text { text: text.into(), color: color.to_string(), ..Text::default() }
    }
}

/// Sends a login disconnect with `reason`.
pub fn kick(w: &mut impl Write, reason: &Text) -> io::Result<()> {
    let raw = serde_json::to_string(reason).unwrap_or_default();
    write_packet(w, 0, &string(&raw))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn varints_round_trip() {
        for v in [0, 1, 127, 128, 255, 25565, 2_097_151, i32::MAX, -1, i32::MIN] {
            let raw = varint(v);
            assert!(raw.len() <= 5);
            assert_eq!(read_varint(&mut Cursor::new(raw)).unwrap(), v);
        }
        assert_eq!(varint(-1), vec![0xff, 0xff, 0xff, 0xff, 0x0f]);
        assert!(read_varint(&mut Cursor::new(vec![0xff; 6])).is_err());
    }

    #[test]
    fn packets_round_trip() {
        let framed = frame(5, b"hello");
        let (id, mut body) = read_packet(&mut Cursor::new(framed), 64).unwrap();
        assert_eq!(id, 5);
        assert_eq!(read_rest(&mut body), b"hello");
        assert!(read_packet(&mut Cursor::new(frame(5, &[0; 100])), 64).is_err());

        let mut body = Cursor::new(handshake(777, "play.example", 25565, NEXT_LOGIN));
        assert_eq!(parse_handshake(&mut body).unwrap(), Handshake { protocol: 777, next: NEXT_LOGIN });
    }

    #[test]
    fn proxy_headers_match_go() {
        let a: SocketAddr = "1.2.3.4:5".parse().unwrap();
        let b: SocketAddr = "[::ffff:10.0.0.1]:25565".parse().unwrap();
        let c: SocketAddr = "[2001:db8::1]:7".parse().unwrap();
        assert_eq!(proxy_header(Some(a), Some(b)), b"PROXY TCP4 1.2.3.4 10.0.0.1 5 25565\r\n");
        assert_eq!(proxy_header(Some(a), Some(c)), b"PROXY TCP6 ::ffff:1.2.3.4 2001:db8::1 5 7\r\n");
        assert_eq!(proxy_header(None, Some(c)), b"PROXY UNKNOWN\r\n");
    }

    #[test]
    fn text_skips_empty_fields() {
        let mut denied = Text::colored("You are not whitelisted.\n", "red");
        denied.extra = vec![Text::colored("ask", "gray")];
        assert_eq!(
            serde_json::to_string(&denied).unwrap(),
            r#"{"text":"You are not whitelisted.\n","color":"red","extra":[{"text":"ask","color":"gray"}]}"#
        );
    }
}
