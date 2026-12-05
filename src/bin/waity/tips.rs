use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::Duration;

use waity::rcon::Target;
use waity::tips::Tipper;

use crate::server::Gate;

impl Gate {
    /// Posts a tip every `tip-every` while players are moving, until `stop` is disconnected.
    pub fn tip(&self, stop: Receiver<()>) {
        let Some(path) = &self.cfg.tips else { return };
        let mut tipper = Tipper::new(path);
        while let Err(RecvTimeoutError::Timeout) = stop.recv_timeout(self.cfg.tip_every) {
            let target = match Target::from_properties(self.cfg.dir.join("server.properties")) {
                Ok(target) => target,
                Err(err) => return eprintln!("waity: tips: {err}"),
            };
            let Ok(mut session) = target.open(Duration::from_secs(5)) else { continue };
            match tipper.tick(&mut session) {
                Ok(tip) if tip.is_empty() => {}
                Ok(tip) => eprintln!("waity: tip: {tip}"),
                Err(err) => eprintln!("waity: tips: {err}"),
            }
        }
    }
}
