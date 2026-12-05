//! The recorded world a real server sent, stored as `phase, id, length, body` records.

use std::io;
use std::path::Path;

use super::course::Course;
use super::packets::*;
use super::{PHASE_CONFIGURATION, PHASE_PLAY};
use crate::mc;

pub(super) static RECORDING: &[u8] = include_bytes!("world/lobby.rec");

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Packet {
    pub phase: u8,
    pub id: i32,
    pub body: Vec<u8>,
}

pub fn save_recording(path: impl AsRef<Path>, packets: &[Packet]) -> io::Result<()> {
    let mut out = Vec::new();
    for p in packets {
        out.push(p.phase);
        mc::append_varint(&mut out, p.id);
        mc::append_varint(&mut out, p.body.len() as i32);
        out.extend_from_slice(&p.body);
    }
    std::fs::write(path, out)
}

pub fn parse_recording(raw: &[u8]) -> io::Result<Vec<Packet>> {
    let mut packets = Vec::new();
    let mut r = raw;
    while let Some((&phase, rest)) = r.split_first() {
        r = rest;
        let id = mc::read_varint(&mut r)?;
        let size = mc::read_varint(&mut r)?;
        if size < 0 || size as usize > r.len() {
            return Err(mc::err_too_long());
        }
        let (body, rest) = r.split_at(size as usize);
        packets.push(Packet { phase, id, body: body.to_vec() });
        r = rest;
    }
    Ok(packets)
}

/// Drops the packets the lobby must not replay, and chunks outside the course.
pub fn trim(packets: Vec<Packet>) -> io::Result<Vec<Packet>> {
    let course = Course::embedded()?;
    let coordinate = |raw: &[u8]| i32::from_be_bytes(raw.try_into().expect("four bytes"));
    let mut seen_time = false;
    Ok(packets
        .into_iter()
        .filter(|p| match (p.phase, p.id) {
            (PHASE_CONFIGURATION, CONFIG_FINISH | CONFIG_KEEP_ALIVE | CONFIG_PING) => false,
            (
                PHASE_PLAY,
                OUT_KEEP_ALIVE
                | OUT_PING
                | OUT_SYSTEM_CHAT
                | OUT_PLAYER_INFO_UPDATE
                | OUT_COMMANDS
                | OUT_MOVE_ENTITY_POS
                | OUT_POSITION_SYNC
                | OUT_PLAYER_POSITION
                | OUT_WAYPOINT
                | OUT_DISCONNECT
                | OUT_SERVER_DATA,
            ) => false,
            (PHASE_PLAY, OUT_SET_TIME) => !std::mem::replace(&mut seen_time, true),
            (PHASE_PLAY, OUT_CHUNK) => {
                p.body.len() >= 8 && course.keeps_chunk(coordinate(&p.body[..4]), coordinate(&p.body[4..8]))
            }
            _ => true,
        })
        .collect())
}
