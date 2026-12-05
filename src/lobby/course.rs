//! The parkour course: where players spawn, the checkpoints and the finish.

use std::io;

use serde::Deserialize;

use super::nbt::Component;
use super::packets::*;
use super::{KEEP_LOOK, Lobby, Position, State};

const COURSE: &str = include_str!("world/course.json");

#[derive(Deserialize, Default)]
#[serde(default)]
pub(super) struct Course {
    pub spawn: [f64; 3],
    pub floor: f64,
    pub checkpoints: Vec<Zone>,
    pub finish: Zone,
    pub chunks: [i32; 4],
    pub team: String,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub(super) struct Zone {
    pub min: [f64; 3],
    pub max: [f64; 3],
    pub respawn: [f64; 3],
}

impl Zone {
    fn holds(&self, at: &Position) -> bool {
        (self.min[0]..self.max[0]).contains(&at.x)
            && (self.min[1]..self.max[1]).contains(&at.y)
            && (self.min[2]..self.max[2]).contains(&at.z)
    }
}

impl Course {
    pub fn embedded() -> io::Result<Course> {
        Ok(serde_json::from_str(COURSE)?)
    }

    pub fn keeps_chunk(&self, x: i32, z: i32) -> bool {
        let [min_x, max_x, min_z, max_z] = self.chunks;
        (min_x..=max_x).contains(&x) && (min_z..=max_z).contains(&z)
    }
}

impl Lobby {
    /// Rescues players who fell, counts checkpoints and celebrates the finish.
    pub(super) fn referee(&self, st: &mut State, me: i32) {
        let course = &self.course;
        let Some(p) = st.players.get_mut(&me) else { return };
        if p.at.y < course.floor {
            let target = match p.checkpoint {
                0 => course.spawn,
                n => course.checkpoints[n - 1].respawn,
            };
            return self.warp(st, me, target);
        }
        let reached = course.checkpoints.iter().enumerate().skip(p.checkpoint).find(|(_, zone)| zone.holds(&p.at));
        if let Some((index, _)) = reached {
            p.checkpoint = index + 1;
            let text = format!("Checkpoint {} of {}", p.checkpoint, course.checkpoints.len());
            p.send([action_bar_packet(Component { text: &text, color: "gold", ..Default::default() })]);
        } else if course.finish.holds(&p.at) {
            p.checkpoint = 0;
            let text = format!("{} finished the parkour.", p.profile.name);
            st.everyone(&[chat_packet(Component { text: &text, color: "green", ..Default::default() })]);
            self.warp(st, me, course.spawn);
        }
    }

    fn warp(&self, st: &mut State, me: i32, to: [f64; 3]) {
        let Some(p) = st.players.get_mut(&me) else { return };
        p.teleport += 1;
        p.pending = p.teleport;
        let [x, y, z] = to;
        (p.at.x, p.at.y, p.at.z, p.at.on_ground) = (x, y, z, true);
        let target = Position { x, y, z, ..Position::default() };
        p.send([teleport_packet(p.teleport, &target, KEEP_LOOK)]);
        let sync = position_sync_packet(me, &p.at);
        st.others(Some(me), &[sync]);
    }
}
