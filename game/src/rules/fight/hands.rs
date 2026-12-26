//! Hands that open and close, and the paws of some monsters (0x80034798).
use super::{Fighter, Motion};
use ok_tobal2_converter::geometry::OPEN;

/// How many ticks a part takes that a clip says nothing about.
const EASE: i32 = 6;
/// Flags of a clip: its fighter falls, or keeps its fists all the same.
const FALLS: u32 = 0x4000;
const FISTS: u32 = 0x8300;

/// On a frame both parts from one on go somewhere, in so many ticks. (None: that one stays as it is.)
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Grip {
    at: u8,
    from: usize,
    to: [(u8, u8); 2],
}
impl Grip {
    pub fn read(line: &[u8]) -> Option<Self> {
        let [op @ (0x90 | 0xad), _, at, _, a, b, c, d, ..] = *line else { return None };
        Some(Self { at, from: if op == 0x90 { 0 } else { 2 }, to: [(a, b.min(OPEN)), (c, d.min(OPEN))] })
    }
}

/// How far each part is open, in 256ths, where it goes, and how fast. Hands are closed at first.
#[derive(Clone, Copy, Default)]
pub struct Hands {
    parts: [(i32, i32, i32); 4],
    /// The clip has begun to move them.
    set: bool,
    /// The frame whose commands were done.
    done: usize,
}
impl Hands {
    /// How far each is open, up to [`OPEN`].
    pub fn open(&self) -> [u8; 4] {
        self.parts.map(|(now, ..)| (now >> 8) as u8)
    }
    /// Another clip begins.
    pub(super) fn begin(&mut self) {
        (self.set, self.done) = (false, 0);
    }
    fn go(&mut self, part: usize, to: u8, ticks: i32) {
        let (now, goal, speed) = &mut self.parts[part];
        *goal = i32::from(to) << 8;
        *speed = (*goal - *now) / ticks;
    }
    /// One tick, on a frame of a clip.
    pub(super) fn step(&mut self, clip: &Motion, frame: usize) {
        if !self.set {
            self.set = true;
            let hands = if clip.flags & FISTS == 0 && clip.flags & FALLS != 0 { OPEN } else { 0 };
            [hands, hands, OPEN, OPEN].into_iter().enumerate().for_each(|(i, to)| self.go(i, to, EASE));
        }
        if self.done != frame {
            self.done = frame;
            for g in clip.grips.iter().filter(|g| usize::from(g.at) == frame) {
                for (i, (ticks, to)) in g.to.into_iter().enumerate().filter(|(_, (ticks, _))| *ticks > 0) {
                    self.go(g.from + i, to, ticks.into());
                }
            }
        }
        for (now, goal, speed) in &mut self.parts {
            // (what is left after the division is made up for at the end)
            *now = if (*goal - *now).abs() <= speed.abs() || *speed == 0 { *goal } else { *now + *speed };
        }
    }
}
impl Fighter {
    pub(super) fn grip(&mut self) {
        self.hands.step(&self.library.clips[&self.id], self.frame);
    }
}

#[cfg(test)]
mod tests {
    use super::super::*;
    use super::*;

    #[test]
    #[ignore = "requires OK_TOBAL2_EXPORT"]
    fn hands_open_for_a_grab_and_in_a_fall() -> Result<()> {
        let root = std::path::PathBuf::from(std::env::var_os("OK_TOBAL2_EXPORT").context("disc")?);
        let mut f = Fight::matchup(&root, [Pick::first(0), Pick::first(1)])?;
        let p = &mut f.players[0];
        let run = |p: &mut Fighter, id, state, ticks: usize| -> Vec<[u8; 2]> {
            p.begin(id, state);
            (0..ticks)
                .map(|i| {
                    p.frame = i + 1;
                    p.grip();
                    [p.hands.open()[0], p.hands.open()[1]]
                })
                .collect()
        };
        // (clip 205 of Chuji: open in seven ticks and one for the rest, and closed in three ticks from frame 16 on)
        let grab = run(p, 205, State::Strike, 30);
        assert_eq!(grab[7], [OPEN; 2]);
        assert_eq!(grab[14], [OPEN; 2]);
        assert!(grab[15][0] < OPEN && grab[15][0] > 0);
        assert_eq!(grab[18], [0; 2]);
        assert_eq!(run(p, 195, State::Hit, 8)[7], [0; 2]);
        assert_eq!(run(p, 128, State::Hit, 8)[7], [OPEN; 2]);
        let idle = p.library.idle;
        // (the stance itself closes them at once)
        assert_eq!(run(p, idle, State::Idle, 1), [[0; 2]]);
        Ok(())
    }
}
