//! Action links initialized by the static part of a fighter script.
//! Timed commands and conditional state changes are a separate pass.
use super::action::Playback;
use anyhow::{bail, Context, Result};

#[derive(Default, Copy, Clone)]
struct Link {
    target: u16,
    start: u8,
    end: u8,
    deferred: u8,
}

const SLOTS: usize = 115;
#[derive(Clone)]
pub struct Links {
    slots: [Link; SLOTS],
    frames: u8,
    /// How far one turns at once as the action starts, and how far its front is then from where the action goes
    /// (0x0a and 0x03, added up as 0x80032fb0 does). 4096 is a full turn.
    pub spin: u16,
    pub front: u16,
    /// The opponent is this near for slot 59.
    pub near: i32,
    /// Slots that are others from a frame on, in the order of the script.
    later: Vec<(u8, u8, Link)>,
    /// A press just in time does not show with these.
    quiet: Vec<u8>,
}

/// Result after the caller has matched a command to a slot. The decision
/// uses the current action frame, before the next simulation tick.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FollowUp {
    Start(u16),
    Buffer { action: u16, delay: i16 },
}

impl Playback<'_> {
    /// Read once on action entry. Slots with a target but no input
    /// window can still be referenced by the move script.
    pub fn links(&self) -> Result<Links> {
        Links::read(self.action().script, self.frames())
    }
}

impl Links {
    pub fn read(mut script: &[u8], frames: u8) -> Result<Self> {
        let mut slots = [Link::default(); SLOTS];
        let (mut spin, mut front, mut near) = (0, 0, 0);
        while let Some(&op) = script.first() {
            // Initializers end at a terminator or the first timed event.
            let size = match op {
                0 | 0x80.. => break,
                2 | 3 | 5..=8 | 10 | 12 | 14 | 0x11 | 0x12 | 0x14..=0x16 | 0x1d | 0x1f | 0x21 | 0x23 | 0x26..=0x28 | 0x2a | 0x2c | 0x2e | 0x2f => 4,
                1 | 4 | 9 | 11 | 13 | 0x10 | 0x13 | 0x17..=0x1a | 0x1e | 0x24 | 0x25 | 0x2b => 8,
                15 | 0x1c | 0x22 | 0x2d => 12,
                0x1b | 0x20 => 20,
                _ => bail!("unknown Tobal 2 action initializer {op:#x}"),
            };
            let (cmd, rest) = script.split_at_checked(size).context("short Tobal 2 action initializer")?;
            script = rest;
            match op {
                3 => front = u16::from_le_bytes([cmd[2], cmd[3]]),
                10 => spin = u16::from_le_bytes([cmd[2], cmd[3]]),
                _ => {}
            }
            if matches!(op, 7 | 9 | 0x22) {
                let slot = slots.get_mut(usize::from(cmd[1])).context("bad Tobal 2 input slot")?;
                slot.target = u16::from_le_bytes([cmd[2], cmd[3]]);
                if op == 9 {
                    slot.start = cmd[4];
                    slot.end = cmd[5];
                    slot.deferred = cmd[6];
                } else if op == 0x22 {
                    slot.start = cmd[4];
                    slot.end = cmd[6];
                    near = i32::from_le_bytes([cmd[8], cmd[9], cmd[10], cmd[11]]);
                }
            }
        }
        Ok(Self { slots, frames, spin, front: front.wrapping_add(spin) & 4095, near, later: Vec::new(), quiet: Vec::new() })
    }

    /// All it leads to by an input or a condition.
    pub fn targets(&self) -> impl Iterator<Item = (u8, u16)> + '_ {
        (0..).zip(&self.slots).chain(self.later.iter().map(|(_, slot, link)| (*slot, link))).filter(|(_, link)| link.target != 0).map(|(i, link)| (i, link.target))
    }
    /// A command of the script that belongs to a frame: 0xb4 changes a slot, 0xb5 to 0xb7 name a quiet one.
    pub fn change(&mut self, line: &[u8]) {
        match *line {
            [0xb4, slot, frame, _, a, b, start, end, ..] => {
                let deferred = self.slot(slot, frame).map_or(0, |link| link.deferred);
                self.later.push((frame, slot, Link { target: u16::from_le_bytes([a, b]), start, end, deferred }));
            }
            [0xb5..=0xb7, slot, ..] => self.quiet.push(slot),
            _ => {}
        }
    }
    pub fn shows(&self, slot: u8) -> bool {
        !self.quiet.contains(&slot)
    }
    fn slot(&self, slot: u8, frame: u8) -> Option<&Link> {
        let later = self.later.iter().rev().find(|(from, n, _)| *n == slot && *from <= frame);
        later.map(|(_, _, link)| link).or_else(|| self.slots.get(usize::from(slot)))
    }
    fn at(&self, slot: u8, frame: u8) -> Option<&Link> {
        self.slot(slot, frame).filter(|link| link.target != 0 && frame != 0 && frame < link.end)
    }
    /// One that nothing but the time leads to (0x8003b7d4).
    pub fn after(&self, slot: u8, frame: u8) -> Option<u16> {
        self.slot(slot, frame).filter(|link| link.target != 0 && frame >= link.start).map(|link| link.target)
    }
    /// One that a condition leads to, for as long as its time lasts (0x8003c6ec).
    pub fn open(&self, slot: u8, frame: u8) -> Option<u16> {
        self.at(slot, frame).filter(|link| frame + 1 >= link.start).map(|link| link.target)
    }
    /// One that a press leads to in its time only (0x8003c4e4).
    pub fn timed(&self, slot: u8, frame: u8) -> Option<FollowUp> {
        self.at(slot, frame).filter(|link| frame + 1 >= link.start)?;
        self.follow_up(slot, frame)
    }
    /// One that takes the place of a move that waits, at the end of its time (0x8003c790).
    pub fn late(&self, slot: u8, frame: u8) -> Option<FollowUp> {
        let link = self.at(slot, frame)?;
        let delay = i16::from(link.end) - i16::from(frame) - 1;
        Some(if frame + 1 >= link.start { FollowUp::Start(link.target) } else { FollowUp::Buffer { action: link.target, delay } })
    }
    pub fn target(&self, slot: u8) -> Option<u16> {
        let id = self.slots.get(usize::from(slot))?.target;
        (id != 0).then_some(id)
    }

    /// Evaluate an unconditional input link. Early inputs are buffered
    /// until the opening frame. The closing frame itself is too late.
    pub fn follow_up(&self, slot: u8, frame: u8) -> Option<FollowUp> {
        let link = self.slot(slot, frame)?;
        if frame == 0 || frame > self.frames || frame >= link.end || link.target == 0 {
            return None;
        }
        let next = i16::from(frame) + 1;
        let delay = if link.deferred != 0 {
            if next < i16::from(link.start) {
                return None;
            }
            i16::from(link.deferred) - next
        } else if next < i16::from(link.start) {
            i16::from(link.start) - next
        } else {
            return Some(FollowUp::Start(link.target));
        };
        Some(FollowUp::Buffer { action: link.target, delay })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};

    #[test]
    fn reaction_initializer_covers_two_words() -> Result<()> {
        // Entry 0x1e in the size table at 0x800c595f.
        let record = [0x1e, 0, 1, 2, 3, 4, 5, 6, 7, 3, 42, 0];
        assert_eq!(Links::read(&record, 20)?.target(3), Some(42));
        assert!(Links::read(&record[..7], 20).is_err());
        Ok(())
    }
    #[test]
    fn buffer_before_window_and_expire_at_end() -> Result<()> {
        let links = Links::read(&[9, 1, 46, 1, 5, 8, 0, 0, 0x80, 0, 0, 0, 7, 1, 0, 0], 10)?;
        assert_eq!(links.follow_up(1, 0), None);
        assert_eq!(links.follow_up(1, 1), Some(FollowUp::Buffer { action: 302, delay: 3 }));
        assert_eq!(links.follow_up(1, 4), Some(FollowUp::Start(302)));
        assert_eq!(links.follow_up(1, 7), Some(FollowUp::Start(302)));
        assert_eq!(links.follow_up(1, 8), None);
        assert_eq!(links.follow_up(115, 7), None);
        Ok(())
    }

    #[test]
    fn a_link_changes_in_the_middle_of_a_move() -> Result<()> {
        let mut links = Links::read(&[9, 61, 10, 0, 1, 9, 0, 0], 30)?;
        links.change(&[0xb4, 61, 10, 0xc0, 107, 20, 10, 21, 0, 0, 0, 0]);
        links.change(&[0xb5, 61, 1, 0x40]);
        assert_eq!([8, 9, 10, 20, 21].map(|i| links.timed(61, i)), [Some(FollowUp::Start(10)), None, Some(FollowUp::Start(5227)), Some(FollowUp::Start(5227)), None]);
        assert_eq!(links.targets().collect::<Vec<_>>(), [(61, 10), (61, 5227)]);
        assert!(!links.shows(61) && links.shows(62));
        Ok(())
    }
    #[test]
    fn deferred_commands_and_target_overrides() -> Result<()> {
        let links = Links::read(&[9, 1, 10, 0, 4, 8, 6, 0, 7, 1, 11, 0], 9)?;
        assert_eq!(links.follow_up(1, 2), None);
        assert_eq!(links.follow_up(1, 3), Some(FollowUp::Buffer { action: 11, delay: 2 }));
        assert!(Links::read(&[7, 115, 1, 0], 1).is_err());
        assert!(Links::read(&[9, 0, 0, 0], 1).is_err());
        assert!(Links::read(&[0x7f], 1).is_err());
        Ok(())
    }

    #[test]
    #[ignore = "needs a converted SLPM-86033 archive with action tables"]
    fn disc_follow_ups() -> Result<()> {
        use super::super::action::Moves;
        use std::fs::read;
        let root = std::path::PathBuf::from(std::env::var_os("OK_TOBAL2_EXPORT").context("OK_TOBAL2_EXPORT")?).join("parts");
        let tables = read(root.join("actions.bin"))?;
        let mut decisions = Sha256::new();
        let mut counts = [0usize; 3];
        for id in [616, 618] {
            let directory = read(root.join(format!("{id:04}_001.bin")))?;
            let motions = read(root.join(format!("{id:04}_002.bin")))?;
            let bank = Moves::read(&directory, &motions, &tables)?;
            for key in bank.ids() {
                let play = bank.select(key)?;
                let links = play.links()?;
                for (slot, link) in links.slots.iter().enumerate() {
                    decisions.update(link.target.to_le_bytes());
                    if link.target == 0 || link.end == 0 {
                        continue;
                    }
                    for frame in 1..=play.frames() {
                        let (kind, action, delay) = match links.follow_up(slot as u8, frame) {
                            None => (0, 0, 0),
                            Some(FollowUp::Start(action)) => (1, action, 0),
                            Some(FollowUp::Buffer { action, delay }) => (2, action, delay),
                        };
                        counts[kind as usize] += 1;
                        decisions.update([slot as u8, frame, kind]);
                        decisions.update(action.to_le_bytes());
                        decisions.update(delay.to_le_bytes());
                    }
                }
            }
        }
        assert_eq!(counts, [6425, 1474, 3222]);
        assert_eq!(crate::rules::sha256_hex(decisions), "932f5801def996358a8638bdd775a004c769efa3e863f6bab7455ffc7d43e422");
        Ok(())
    }
}
