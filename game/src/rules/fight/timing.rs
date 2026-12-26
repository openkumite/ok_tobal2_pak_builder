//! What a press at the right moment does: out of a throw, on into another one, and back from a throw or a strike that
//! has only begun (0x8003db54, 0x8003dd7c, 0x800392c8 and 0x8002f614 of SLPM-86033).
use super::{pair, Fighter, Noise, Phase, State};
use ok_pak_common::input::Pad;
use ok_tobal2_converter::roster::disc_id;

/// Flags of a clip: it throws, or is thrown.
pub(super) const THROWS: u32 = 0x1000;
pub(super) const THROWN: u32 = 0x2000;
/// A clip with this one has no way out.
const SHUT: u32 = 0x10;
/// Ticks between two tries.
const PAUSE: u16 = 26;
/// So many frames of a throw ask for so many changes of the pad.
const MASH: [usize; 2] = [95, 20];
/// Most changes that count in one tick (0x8003e81c).
const CHANGES: u32 = 4;
/// What one shouts as its chance begins, by the number of a fighter on the disc (0x800cc118).
const SHOUTS: [u16; 13] = [175, 186, 230, 197, 241, 219, 208, 252, 265, 274, 297, 286, 307];
/// Links that a press of guard leaves (0x80039258).
pub(super) fn stays(slot: u8) -> bool {
    matches!(slot, 3..=26 | 55..=58 | 73..=76 | 96 | 108..=110)
}

/// The moments of a clip.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Moments {
    /// From a frame to another one, guard and the middle attack lead to a clip.
    leads: Vec<(u8, u8, u16)>,
    /// From a frame on and before another one, guard takes it back.
    back: Option<(u8, u8)>,
}
impl Moments {
    pub fn read<'a>(lines: impl Iterator<Item = &'a [u8]>) -> Self {
        let mut all = Self::default();
        for line in lines {
            match *line {
                // (the disc has them for one fighter only, too, but none of these)
                [0x0d, 0xff, from, to, lo, hi, ..] => all.leads.push((from, to, u16::from_le_bytes([lo, hi]))),
                [0x0e, _, from, to, ..] => all.back = Some((from, to)),
                _ => {}
            }
        }
        all
    }
    pub fn clips(&self) -> impl Iterator<Item = u16> {
        self.leads.iter().map(|l| l.2)
    }
    fn lead(&self, frame: usize) -> Option<(u8, u16)> {
        self.leads.iter().find(|(from, to, _)| (usize::from(*from)..=usize::from(*to)).contains(&frame)).map(|l| (l.0, l.2))
    }
    /// The frame at whose end it goes back, if a press counts now.
    pub fn back(&self, frame: usize) -> Option<usize> {
        self.back.filter(|(from, to)| (usize::from(*from)..usize::from(*to)).contains(&frame)).map(|b| b.1.into())
    }
}
/// What a pad did in a clip.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Presses {
    last: u16,
    /// Changes since the clip began, and ticks since guard and the middle attack.
    changes: u32,
    since: u16,
    /// They were pressed now, and not too soon after the last time.
    prompt: bool,
    /// Pressed now, so many ticks after the last time.
    gap: Option<u16>,
}
impl Presses {
    pub fn note(&mut self, pad: Pad, ways: u8, press: u8) {
        let all = u16::from(pad.buttons & 31) | u16::from(ways) << 8;
        self.changes += (all ^ self.last).count_ones().min(CHANGES);
        self.last = all;
        let both = pad.buttons & 8 != 0 && press & 1 != 0;
        self.prompt = both && self.since >= PAUSE;
        self.gap = both.then_some(self.since);
        self.since = if both { 0 } else { self.since.saturating_add(1) };
    }
    pub fn begin(&mut self) {
        self.changes = 0;
    }
    /// The pad changed so often since this last was so.
    pub fn shaken(&mut self, times: u32) -> bool {
        let shaken = self.changes >= times;
        if shaken {
            self.changes = 0;
        }
        shaken
    }
    /// Guard and the middle attack were pressed now, and not sooner than so many ticks after the last time.
    pub fn both(&self, pause: u16) -> bool {
        self.gap.is_some_and(|gap| gap >= pause)
    }
}
impl Fighter {
    /// One who is thrown can get out now.
    pub(super) fn chance(&self) -> Option<(u8, u16)> {
        let clip = &self.library.clips[&self.id];
        (self.state == State::Paired && clip.flags & THROWN != 0 && clip.flags & SHUT == 0).then(|| clip.moments.lead(self.frame))?
    }
    /// It gets out of the other one's throw. Out of the three from the front, it does by many presses as well.
    pub(super) fn slips(&self, other: &Self) -> Option<u16> {
        let (from, id) = self.chance()?;
        let front = pair::FRONT.iter().any(|i| other.library.wrestling.get(i) == Some(&other.id));
        let mashed = front && usize::from(from) * MASH[1] / MASH[0] < self.presses.changes as usize;
        ((self.presses.prompt || mashed) && self.library.clips.contains_key(&id)).then_some(id)
    }
    /// It throws the other one once more.
    pub(super) fn throws_on(&self, other: &Self) -> Option<u16> {
        let clip = &self.library.clips[&self.id];
        let ready = clip.flags & THROWS != 0 && other.hp > 0 && self.presses.prompt;
        ready.then(|| clip.moments.lead(self.frame))?.map(|l| l.1).filter(|id| self.library.clips.contains_key(id))
    }
    /// The shout of one who could get out from now on.
    pub(super) fn shout(&mut self) {
        if self.chance().is_some_and(|(from, _)| usize::from(from) == self.frame)
            && let Some(&id) = SHOUTS.get(disc_id(self.pick.slot))
        {
            self.say(Noise::Effect(id));
        }
    }
    /// Guard alone: what was to follow a strike does not, and one that has only begun goes back.
    pub(super) fn feints(&mut self, press: u8) {
        if press & 15 != 8 {
            return;
        }
        self.dropped = true;
        (self.queued, self.plain) = (None, None);
        self.returns |= self.library.clips[&self.id].moments.back(self.frame).is_some();
    }
    /// A frame back, and where that takes it. Whether it stands again.
    pub(super) fn rewind(&mut self) -> bool {
        let library = self.library.clone();
        let frames = &library.clips[&self.id].frames;
        let now = self.frame.saturating_sub(1).min(frames.len() - 1);
        if now < 2 {
            return true;
        }
        let delta = frames[now].points[0] - frames[now - 1].points[0];
        self.pos -= self.face.perp() * delta.x - self.face * delta.z;
        self.pose = frames[now - 1];
        self.pose.center();
        // (it does not hit on its way back)
        self.pose.phase = Phase::Startup;
        self.frame = now;
        false
    }
}

#[cfg(test)]
mod tests {
    use super::super::*;
    use super::*;
    use anyhow::{Context, Result};

    #[test]
    fn a_script_says_when_a_press_counts() {
        let read = |lines: &[&[u8]]| Moments::read(lines.iter().copied());
        let m = read(&[&[0x0d, 0xff, 44, 47, 0xa1, 4, 0, 0], &[0x0e, 0, 5, 26]]);
        assert_eq!([43, 44, 47, 48].map(|n| m.lead(n)), [None, Some((44, 1185)), Some((44, 1185)), None]);
        assert_eq!([4, 5, 25, 26].map(|n| m.back(n)), [None, Some(26), Some(26), None]);
        assert_eq!(m.clips().collect::<Vec<_>>(), [1185]);
    }
    #[test]
    fn a_press_counts_only_after_a_pause() {
        let mut p = Presses::default();
        let both = Pad { buttons: 9, ..Pad::default() };
        let mut press = |ticks: usize| {
            for _ in 0..ticks {
                p.note(Pad::default(), 0, 0);
            }
            p.note(both, 0, 9);
            p.prompt
        };
        assert_eq!([25, 25, 26].map(&mut press), [false, false, true]);
    }

    fn fight(slots: [usize; 2]) -> Result<Fight> {
        kumite_sdk::set_handler(|_| Some(vec![]));
        let root = std::path::PathBuf::from(std::env::var_os("OK_TOBAL2_EXPORT").context("disc")?);
        let mut f = Fight::matchup(&root, slots.map(Pick::first))?;
        (f.players[0].pos, f.players[1].pos) = (Vec2::new(-450., 0.), Vec2::new(450., 0.));
        for _ in 0..30 {
            f.step([Pad::default(); 2]);
        }
        Ok(f)
    }
    const BOTH: Pad = Pad { buttons: 9, ..NONE };
    const GUARD: Pad = Pad { buttons: 8, ..NONE };
    const NONE: Pad = Pad { up: false, down: false, left: false, right: false, buttons: 0, start: false };
    /// A throw of this one, with a pad for both at each frame of it, until it is over. The clips that played, and the
    /// health at the end.
    fn throw(slots: [usize; 2], id: u16, pads: impl Fn(usize, u16) -> [Pad; 2]) -> Result<([Vec<u16>; 2], [i32; 2])> {
        let mut f = fight(slots)?;
        assert!(f.seize(0, f.players[0].library.holds[0]));
        for _ in 0..30 {
            f.step([GUARD, NONE]);
        }
        let mut g = f.pair.context("no hold")?;
        let [a, b] = &mut f.players;
        g.rest = a.paired().next.or(Some(a.id));
        let mut couple = pair::Couple { players: [a, b], grip: None, done: None };
        assert!(couple.go_on(&mut g, 0, id));
        f.pair = Some(g);
        let mut seen = [vec![], vec![]];
        for _ in 0..600 {
            let p = &f.players[0];
            f.step(pads(p.frame, p.id));
            for (seen, p) in seen.iter_mut().zip(&f.players) {
                if p.state == State::Paired && seen.last() != Some(&p.id) {
                    seen.push(p.id);
                }
            }
            if !f.held() {
                break;
            }
        }
        Ok((seen, f.players.each_ref().map(|p| p.hp)))
    }
    #[test]
    #[ignore = "requires OK_TOBAL2_EXPORT"]
    fn one_can_get_out_of_a_throw() -> Result<()> {
        // Chuji's throw 1121 leaves four frames for it, and 1125 lets the other one take over.
        let at = |when: usize| move |frame: usize, id: u16| [NONE, if frame == when && matches!(id, 1121 | 1125) { BOTH } else { NONE }];
        let (seen, hp) = throw([0, 4], 1121, at(45))?;
        assert!(seen[1].contains(&1185) && hp == [HEALTH; 2], "{seen:?} {hp:?}");
        for when in [30, 49] {
            let (seen, hp) = throw([0, 4], 1121, at(when))?;
            assert!(!seen[1].contains(&1185) && hp[1] < HEALTH, "{when}: {seen:?} {hp:?}");
        }
        let (seen, hp) = throw([0, 4], 1125, at(35))?;
        assert!(seen[1].contains(&1145) && hp[1] == HEALTH, "{seen:?} {hp:?}");
        // By many presses, out of one of the three from the front.
        let mash = |frame: usize, _| [NONE, if frame.is_multiple_of(2) { Pad { buttons: 4, ..NONE } } else { NONE }];
        assert_eq!(throw([0, 4], 1135, mash)?.1, [HEALTH; 2]);
        Ok(())
    }
    #[test]
    #[ignore = "requires OK_TOBAL2_EXPORT"]
    fn some_throws_go_on_into_another_one() -> Result<()> {
        // Mary's 4218 leads to 4216 in its frames 110 to 113.
        let run = |when: usize| throw([5, 0], 4218, move |frame, id| [if id == 4218 && frame == when { BOTH } else { NONE }, NONE]);
        let (once, twice) = (run(100)?, run(112)?);
        assert!(!once.0[0].contains(&4216) && twice.0[0].contains(&4216), "{once:?} {twice:?}");
        assert!(twice.1[1] < once.1[1], "{once:?} {twice:?}");
        Ok(())
    }
    #[test]
    #[ignore = "requires OK_TOBAL2_EXPORT"]
    fn a_throw_can_be_taken_back_once() -> Result<()> {
        let mut f = fight([0, 4])?;
        assert!(f.seize(0, f.players[0].library.holds[0]));
        let mut ids = vec![];
        let mut most = 0;
        for tick in 0..260 {
            // (hold, throw, and let guard go for a moment as it begins)
            let p = &f.players[0];
            let begins = p.paired().mate != 0 && p.library.clips[&p.id].flags & THROWS != 0;
            let pad = match (tick, begins, p.frame) {
                (40, ..) => BOTH,
                (_, true, 8) => NONE,
                _ => GUARD,
            };
            if begins {
                most = most.max(p.frame);
            }
            f.step([pad, NONE]);
            if ids.last() != Some(&f.players[0].id) {
                ids.push(f.players[0].id);
            }
        }
        let thrown = ids.iter().position(|&id| f.players[0].library.clips[&id].flags & THROWS != 0).context("no throw")?;
        assert!(ids.len() > thrown + 1 && f.held(), "{ids:?}");
        assert_eq!((f.players[1].hp, most < 40), (HEALTH, true), "{ids:?} {most}");
        Ok(())
    }
    #[test]
    #[ignore = "requires OK_TOBAL2_EXPORT"]
    fn guard_breaks_a_strike_off() -> Result<()> {
        // Chuji's low strike 1033 goes back if guard is pressed in its frames 5 to 8.
        let run = |when: usize| -> Result<(usize, i32, State)> {
            let mut f = fight([0, 4])?;
            f.players[0].begin(1033, State::Strike);
            let mut most = 0;
            for _ in 0..24 {
                let p = &f.players[0];
                let pad = if p.id == 1033 && p.frame == when { GUARD } else { NONE };
                f.step([pad, NONE]);
                let p = &f.players[0];
                if p.id == 1033 {
                    most = most.max(p.frame);
                }
            }
            Ok((most, f.players[1].hp, f.players[0].state))
        };
        assert_eq!(run(6)?, (6, HEALTH, State::Idle));
        for when in [3, 9] {
            assert!(run(when)?.1 < HEALTH, "{when}");
        }
        Ok(())
    }
    #[test]
    fn guard_drops_what_was_to_follow() {
        assert!([0, 1, 2, 27, 31, 61, 99, 100].into_iter().all(|slot| !stays(slot)));
        assert!([4, 26, 55, 58, 96, 110].into_iter().all(stays));
    }
}
