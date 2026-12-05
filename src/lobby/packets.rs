//! Packet ids and the clientbound packets the lobby builds itself.

use super::Position;
use super::login::{Profile, Property};
use super::music::{EYE_HEIGHT, Hit};
use super::nbt::Component;
use crate::mc::{append_string, append_varint, frame};

pub const LOGIN_HELLO: i32 = 1;
pub const LOGIN_FINISHED: i32 = 2;
pub const LOGIN_KEY: i32 = 1;
pub const LOGIN_ACKNOWLEDGED: i32 = 3;

pub const CONFIG_FINISH: i32 = 3;
pub const CONFIG_KEEP_ALIVE: i32 = 4;
pub const CONFIG_PING: i32 = 5;

pub const OUT_ADD_ENTITY: i32 = 1;
pub const OUT_COMMANDS: i32 = 16;
pub const OUT_DISCONNECT: i32 = 32;
pub const OUT_POSITION_SYNC: i32 = 35;
pub const OUT_KEEP_ALIVE: i32 = 45;
pub const OUT_CHUNK: i32 = 46;
#[cfg(test)]
pub const OUT_LOGIN: i32 = 50;
pub const OUT_MOVE_ENTITY_POS: i32 = 54;
pub const OUT_PING: i32 = 62;
pub const OUT_PLAYER_INFO_REMOVE: i32 = 70;
pub const OUT_PLAYER_INFO_UPDATE: i32 = 71;
pub const OUT_PLAYER_POSITION: i32 = 73;
pub const OUT_REMOVE_ENTITIES: i32 = 78;
pub const OUT_ROTATE_HEAD: i32 = 85;
pub const OUT_SERVER_DATA: i32 = 88;
pub const OUT_ACTION_BAR: i32 = 89;
pub const OUT_SET_ENTITY_DATA: i32 = 101;
pub const OUT_SET_PLAYER_TEAM: i32 = 111;
pub const OUT_SET_TIME: i32 = 115;
pub const OUT_SOUND: i32 = 119;
pub const OUT_SYSTEM_CHAT: i32 = 124;
pub const OUT_TRANSFER: i32 = 132;
pub const OUT_WAYPOINT: i32 = 141;

pub const IN_ACCEPT_TELEPORT: i32 = 0;
pub const IN_CHAT_COMMAND: i32 = 7;
pub const IN_CHAT: i32 = 9;
pub const IN_MOVE_POS: i32 = 30;
pub const IN_MOVE_POS_ROT: i32 = 31;
pub const IN_MOVE_ROT: i32 = 32;

const PLAYER_ENTITY_TYPE: i32 = 159;
const SKIN_PARTS_INDEX: u8 = 16;
const ALL_SKIN_PARTS: u8 = 0x7f;
const SOURCE_RECORDS: i32 = 2;

pub const KEEP_LOOK: i32 = 1 << 3 | 1 << 4;

pub fn doubles<const N: usize>(values: [f64; N]) -> impl Iterator<Item = u8> {
    values.into_iter().flat_map(f64::to_be_bytes)
}

fn floats<const N: usize>(values: [f32; N]) -> impl Iterator<Item = u8> {
    values.into_iter().flat_map(f32::to_be_bytes)
}

fn angle(degrees: f32) -> u8 {
    (f64::from(degrees) * 256.0 / 360.0).floor() as i32 as u8
}

fn properties(out: &mut Vec<u8>, props: &[Property]) {
    append_varint(out, props.len() as i32);
    for prop in props {
        append_string(out, &prop.name);
        append_string(out, &prop.value);
        out.push(u8::from(!prop.signature.is_empty()));
        if !prop.signature.is_empty() {
            append_string(out, &prop.signature);
        }
    }
}

pub fn login_finished_packet(profile: &Profile, session: &[u8; 16]) -> Vec<u8> {
    let mut out = profile.id.to_vec();
    append_string(&mut out, &profile.name);
    properties(&mut out, &profile.properties);
    out.extend(session);
    frame(LOGIN_FINISHED, &out)
}

pub fn player_info_packet(profile: &Profile, ping: i32) -> Vec<u8> {
    let mut out = vec![0xff, 1];
    out.extend(profile.id);
    append_string(&mut out, &profile.name);
    properties(&mut out, &profile.properties);
    out.extend([0, 2, 1]);
    append_varint(&mut out, ping);
    out.extend([0, 0, 1]);
    frame(OUT_PLAYER_INFO_UPDATE, &out)
}

pub fn player_info_remove_packet(id: &[u8; 16]) -> Vec<u8> {
    let mut out = vec![1];
    out.extend(id);
    frame(OUT_PLAYER_INFO_REMOVE, &out)
}

pub fn add_player_packet(entity: i32, id: &[u8; 16], at: &Position) -> Vec<u8> {
    let mut out = Vec::new();
    append_varint(&mut out, entity);
    out.extend(id);
    append_varint(&mut out, PLAYER_ENTITY_TYPE);
    out.extend(doubles([at.x, at.y, at.z]));
    out.extend([0, angle(at.pitch), angle(at.yaw), angle(at.yaw), 0]);
    frame(OUT_ADD_ENTITY, &out)
}

pub fn skin_parts_packet(entity: i32) -> Vec<u8> {
    let mut out = Vec::new();
    append_varint(&mut out, entity);
    out.extend([SKIN_PARTS_INDEX, 0, ALL_SKIN_PARTS, 0xff]);
    frame(OUT_SET_ENTITY_DATA, &out)
}

pub fn position_sync_packet(entity: i32, at: &Position) -> Vec<u8> {
    let mut out = Vec::new();
    append_varint(&mut out, entity);
    out.push(0);
    out.extend(doubles([at.x, at.y, at.z]));
    out.extend(floats([at.yaw, at.pitch]));
    out.push(u8::from(at.on_ground));
    frame(OUT_POSITION_SYNC, &out)
}

pub fn rotate_head_packet(entity: i32, yaw: f32) -> Vec<u8> {
    let mut out = Vec::new();
    append_varint(&mut out, entity);
    out.push(angle(yaw));
    frame(OUT_ROTATE_HEAD, &out)
}

pub fn remove_entity_packet(entity: i32) -> Vec<u8> {
    let mut out = vec![1];
    append_varint(&mut out, entity);
    frame(OUT_REMOVE_ENTITIES, &out)
}

pub fn teleport_packet(sequence: i32, at: &Position, relative: i32) -> Vec<u8> {
    let mut out = Vec::new();
    append_varint(&mut out, sequence);
    out.extend(doubles([at.x, at.y, at.z, 0.0, 0.0, 0.0]));
    out.extend(floats([at.yaw, at.pitch]));
    out.extend(relative.to_be_bytes());
    frame(OUT_PLAYER_POSITION, &out)
}

pub fn chat_packet(message: Component) -> Vec<u8> {
    let mut out = message.nbt();
    out.push(0);
    frame(OUT_SYSTEM_CHAT, &out)
}

pub fn action_bar_packet(message: Component) -> Vec<u8> {
    frame(OUT_ACTION_BAR, &message.nbt())
}

pub fn transfer_packet(host: &str, port: i32) -> Vec<u8> {
    let mut out = Vec::new();
    append_string(&mut out, host);
    append_varint(&mut out, port);
    frame(OUT_TRANSFER, &out)
}

pub fn keep_alive_packet(id: i64) -> Vec<u8> {
    frame(OUT_KEEP_ALIVE, &id.to_be_bytes())
}

pub fn team_join_packet(team: &str, names: &[String]) -> Vec<u8> {
    let mut out = Vec::new();
    append_string(&mut out, team);
    out.push(3);
    append_varint(&mut out, names.len() as i32);
    for name in names {
        append_string(&mut out, name);
    }
    frame(OUT_SET_PLAYER_TEAM, &out)
}

pub fn sound_packet(hit: &Hit, at: &Position) -> Vec<u8> {
    let mut out = vec![0];
    append_string(&mut out, hit.sound);
    out.push(0);
    append_varint(&mut out, SOURCE_RECORDS);
    for v in [at.x, at.y + EYE_HEIGHT, at.z] {
        out.extend(((v * 8.0) as i32).to_be_bytes());
    }
    out.extend(floats([hit.volume, hit.pitch]));
    out.extend(0u64.to_be_bytes());
    frame(OUT_SOUND, &out)
}

/// The command tree offering `names` as argument-less commands.
pub fn commands_packet(names: &[&str]) -> Vec<u8> {
    let mut out = Vec::new();
    append_varint(&mut out, names.len() as i32 + 1);
    out.push(0);
    append_varint(&mut out, names.len() as i32);
    for index in 1..=names.len() {
        append_varint(&mut out, index as i32);
    }
    for name in names {
        out.extend([0x05, 0]);
        append_string(&mut out, name);
    }
    out.push(0);
    frame(OUT_COMMANDS, &out)
}
