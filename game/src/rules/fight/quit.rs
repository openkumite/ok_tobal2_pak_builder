//! Hom can switch himself off (0x80039d90), and loses by it.
use super::*;
/// The entry of the command block that has it.
pub(super) const QUIT: usize = 272;

/// On which frame a command of a script takes all life of its own fighter (0x800336c8).
pub(super) fn command(line: &[u8]) -> Option<usize> {
    match *line {
        [0x8c, 0, at, ..] => Some(at.into()),
        _ => None,
    }
}
impl Fighter {
    /// Down, with guard and jump at once: a few ticks between the two are all right.
    pub(super) fn quits(&self, p: Pad, press: u8) -> Option<u16> {
        const BOTH: u8 = 8 | hop::JUMP;
        let free = match self.state {
            State::Idle | State::Walk => true,
            State::Guard | State::Jump => self.frame <= CHORD,
            _ => false,
        };
        self.library.quits.filter(|_| free && p.down && press & BOTH != 0 && p.buttons & BOTH == BOTH)
    }
    /// One tick of that. False: it does something else.
    pub(super) fn powers_down(&mut self) -> bool {
        if self.library.quits != Some(self.id) || self.state != State::Strike {
            let off = self.state == State::Down && self.library.after_quit() == Some(self.id);
            if off && self.frame >= self.library.clips[&self.id].frames.len() {
                // (it stays as it is then, or has its health back from a training or a gem)
                match self.hp {
                    0 => self.frame = 0,
                    _ => self.begin(self.library.idle, State::Idle),
                }
            }
            return false;
        }
        let clip = &self.library.clips[&self.id];
        if self.frame + 1 < clip.quits.unwrap_or(clip.frames.len()) {
            return true;
        }
        // (at once, as whoever has no health left and stands is knocked over)
        self.hp = 0;
        self.begin(self.library.after_quit().unwrap_or(self.id), State::Down);
        true
    }
}
impl Library {
    fn after_quit(&self) -> Option<u16> {
        self.quits.and_then(|id| self.clips[&id].pair?.next)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires OK_TOBAL2_EXPORT"]
    fn he_comes_back_in_a_training() -> Result<()> {
        kumite_sdk::set_handler(|_| Some(vec![]));
        let root = std::path::PathBuf::from(std::env::var("OK_TOBAL2_EXPORT")?);
        let hom = catalog(&root)?.iter().position(|c| c.name == "HOM").context("no Hom")?;
        let mut f = Fight::matchup(&root, [hom, 0].map(Pick::first))?;
        f.training = true;
        f.step([Pad { down: true, buttons: 8 | hop::JUMP, ..Pad::default() }, Pad::default()]);
        (0..80).for_each(|_| f.step([Pad::default(); 2]));
        assert_eq!(f.players[0].state, State::Down);
        (0..80).for_each(|_| f.step([Pad::default(); 2]));
        assert_eq!((f.players[0].state, f.players[0].hp, f.winner), (State::Idle, HEALTH, None));
        Ok(())
    }
    #[test]
    #[ignore = "requires OK_TOBAL2_EXPORT"]
    fn hom_switches_himself_off() -> Result<()> {
        kumite_sdk::set_handler(|_| Some(vec![]));
        let root = std::path::PathBuf::from(std::env::var("OK_TOBAL2_EXPORT")?);
        for (slot, name) in catalog(&root)?.iter().map(|c| c.name.clone()).enumerate().take(10) {
            for (first, second) in [(8, hop::JUMP), (hop::JUMP, 8), (8 | hop::JUMP, 0)] {
                let mut f = Fight::matchup(&root, [slot, 0].map(Pick::first))?;
                f.training = false;
                let pad = |buttons| Pad { down: true, buttons, ..Pad::default() };
                f.step([pad(first), Pad::default()]);
                f.step([pad(first), Pad::default()]);
                f.step([pad(first | second), Pad::default()]);
                (0..56).for_each(|_| f.step([Pad::default(); 2]));
                assert_eq!(f.players[0].hp, HEALTH, "{name}");
                (0..200).for_each(|_| f.step([Pad::default(); 2]));
                let p = &f.players[0];
                if name == "HOM" {
                    assert_eq!((p.hp, f.winner, p.state), (0, Some(1), State::Down));
                    assert!(p.pose.points[0].y > 900., "he does not fall");
                } else {
                    assert_eq!((p.hp, f.winner, p.state), (HEALTH, None, State::Idle), "{name}");
                }
            }
        }
        Ok(())
    }
}
