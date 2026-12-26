//! What single strikes do in their own way: how long they stun, how hard they are from near and far, and the
//! reactions they have by the side they come from.
use super::*;

/// The strikes that change by how far away the other one is, or from a frame on (0x8004e2f4, commands 0x0f and 0x8f).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Change {
    Near { within: i32, damage: i32 },
    Far { beyond: i32, damage: i32 },
    Late { from: usize, damage: i32 },
}
/// Ticks a strike adds to a stun and to the end of it, in which one may guard again (0x8004e1a0, command 0x25).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Extra {
    pub guard: i32,
    pub hit: i32,
    /// To the end of a hit's stun.
    pub regain: i32,
    pub fall: i32,
    /// To what a counter adds, and to that of one late in the other's startup.
    pub counter: [i32; 2],
    /// The end of a counter's stun, not added.
    pub counters: i32,
}
/// A reaction to a strike from one side (0x8004e980, command 0x2b).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Answer {
    side: usize,
    pub up: u8,
    pub push: u8,
    pub id: u16,
    /// Only to a counter.
    counter: bool,
    /// In the air and after the last blow too, and always off the feet.
    pub throws: bool,
}
#[derive(Clone, Debug, Default)]
pub struct Force {
    changes: Vec<Change>,
    pub extra: Extra,
    pub answers: Vec<Answer>,
    /// The stun of one that is struck out of a hold (0x8004f210, command 0x2f).
    pub chained: Option<u8>,
    /// Nobody can catch it (0x8004d738), one with a foot in the air does not fall by it (0x8004eb98), and who falls by
    /// it slides no further than one who stands (0x8004ee74): bits 19, 23 and 18 of the word at 44.
    pub sure: bool,
    pub firm: bool,
    pub stops: bool,
}
impl Force {
    pub fn read<'a>(lines: impl Iterator<Item = &'a [u8]>) -> Self {
        let mut force = Self::default();
        for line in lines {
            match *line {
                [0x0f, _, near, far, a, b, c, d, e, f, g, h, ..] => {
                    let [within, beyond] = [[a, b, c, d], [e, f, g, h]].map(i32::from_le_bytes);
                    if within != 0 {
                        force.changes.push(Change::Near { within, damage: near.into() });
                    }
                    if beyond != 0 {
                        force.changes.push(Change::Far { beyond, damage: far.into() });
                    }
                }
                [0x14, 19, ..] => force.sure = true,
                [0x14, 23, ..] => force.firm = true,
                [0x14, 18, ..] => force.stops = true,
                [0x8f, damage, from, ..] => force.changes.push(Change::Late { from: from.into(), damage: damage.into() }),
                [0x25, guard, hit, regain, fall, counter, late, counters, ..] => {
                    let [guard, hit, regain, fall, counter, late, counters] = [guard, hit, regain, fall, counter, late, counters].map(|v| i32::from(v.cast_signed()));
                    force.extra = Extra { guard, hit, regain, fall, counter: [counter, late], counters };
                }
                // (0x20: not for a strike. A throw has it)
                [0x2b, side, up, push, lo, hi, flags, ..] if flags & 0x20 == 0 => {
                    force.answers.push(Answer { side: side.into(), up, push, id: u16::from_le_bytes([lo, hi]), counter: flags & 15 == 5, throws: flags & 0x10 != 0 });
                }
                [0x2f, stun, ..] => force.chained = Some(stun),
                _ => {}
            }
        }
        force
    }
    /// How hard it is on this frame, from so far away.
    pub fn damage(&self, usual: i32, frame: usize, distance: f32) -> i32 {
        self.changes.iter().fold(usual, |now, change| match *change {
            Change::Near { within, damage } if distance <= within as f32 => damage,
            Change::Far { beyond, damage } if distance >= beyond as f32 => damage,
            Change::Late { from, damage } if frame >= from => damage,
            _ => now,
        })
    }
}

/// So far above the ground a foot stands on it (0x80038768).
const SOLE: f32 = 286.;

impl Fighter {
    /// At which side of the other one it stands: ahead, on either side, or behind (3).
    pub(super) fn flank(&self, enemy: &Self) -> usize {
        let front = enemy.front();
        let way = (self.pos - enemy.pos).normalize_or(front);
        let (ahead, aside) = (way.dot(front), way.dot(front.perp()));
        match (aside.abs() > ahead.abs(), aside < 0., ahead > 0.) {
            (true, true, _) => 1,
            (true, false, _) => 2,
            (_, _, true) => 0,
            _ => 3,
        }
    }
    /// Both feet are on the ground.
    pub(super) fn stands(&self) -> bool {
        [1, 2].into_iter().all(|foot| self.target(foot).y <= SOLE)
    }
    /// The reaction the disc has for this very strike, by the side it comes from.
    pub(super) fn answer(&self, enemy: &Self, counter: bool, damage: i32) -> Option<Answer> {
        // (the disc counts them around the body)
        let side = [0, 1, 3, 2][self.flank(enemy)];
        let flies = enemy.air.is_some() || enemy.fallen().is_some();
        let plain = damage < enemy.hp && !flies && (!counter || enemy.stands());
        let clip = &self.library.clips[&self.id];
        clip.force.answers.iter().copied().find(|a| a.side == side && (counter || !a.counter) && (plain || a.throws) && !(flies && enemy.id == a.id))
    }
    /// It holds its guard again in the last ticks of a stun, or against one who strikes on out of a hold. Whether it
    /// crouches (0x8004daf0).
    pub(super) fn shields(&self, enemy: &Self) -> Option<bool> {
        let stunned = self.state == State::Hit && self.fallen().is_none() && !self.dazed() && (self.recovers() || enemy.chain);
        self.shield.filter(|_| stunned || self.covers())
    }
    pub(super) fn recovers(&self) -> bool {
        self.stun < self.regain
    }
    /// How long a blow stuns that leaves one on its feet, and the end of it in which it may guard again (0x8004efb0).
    pub(super) fn stunned(&mut self, b: &Blow, raw: i32, least: usize) -> (u8, u8) {
        // (after a counter, or one from behind, the next ones in the row stun a little longer too)
        self.bonus = if b.counter {
            (if b.late { 6 } else { 4 } + raw / 10 + b.extra.counter[usize::from(b.late)]).clamp(0, 15)
        } else if self.opened {
            (self.bonus - 1).max(0)
        } else {
            0
        };
        let stun = (raw * 3 / 8 + b.left / 4 + 8 + self.bonus).max(least as i32);
        let end = stun / 10 + i32::from(stun / 10 >= 2);
        let end = if b.counter { b.extra.counters } else { end + b.extra.regain };
        let stun = b.stun.map_or(stun + b.extra.hit, i32::from);
        (stun.clamp(0, 192) as u8, end.clamp(0, 192) as u8)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_strike_is_as_hard_as_the_distance_and_the_frame_say() {
        let lines: [&[u8]; 2] = [&[0x0f, 0, 0x32, 0x1e, 0x33, 1, 0, 0, 0x66, 2, 0, 0], &[0x8f, 0x28, 0x1e, 0x40]];
        let force = Force::read(lines[..1].iter().copied());
        assert_eq!([0., 307., 308., 613., 614.].map(|d| force.damage(40, 0, d)), [50, 50, 40, 40, 30]);
        let force = Force::read(lines[1..].iter().copied());
        assert_eq!([0, 29, 30].map(|frame| force.damage(60, frame, 0.)), [60, 60, 40]);
    }
    #[test]
    fn a_stun_reads_signed_ticks_and_answers_know_their_side() {
        let lines: [&[u8]; 4] = [&[0x25, 4, 0xf6, 0, 0, 0xfa, 0xf9, 3], &[0x2b, 3, 100, 30, 0x27, 2, 4, 0], &[0x2b, 0, 0x5c, 0, 0xc2, 1, 0x24, 0], &[0x2f, 0x23, 0, 0]];
        let force = Force::read(lines.into_iter());
        assert_eq!(force.extra, Extra { guard: 4, hit: -10, regain: 0, fall: 0, counter: [-6, -7], counters: 3 });
        assert_eq!(force.answers, [Answer { side: 3, up: 100, push: 30, id: 551, counter: false, throws: false }]);
        assert_eq!(force.chained, Some(0x23));
    }
    #[test]
    #[ignore = "requires OK_TOBAL2_EXPORT"]
    fn who_falls_by_some_strikes_slides_no_further() -> Result<()> {
        let far = |stops: bool| -> Result<f32> {
            let mut f = fight([0, 1])?;
            let b = &mut f.players[1];
            (b.pos, b.slide) = (Vec2::ZERO, Vec2::X * 60.);
            b.begin(4, State::Hit);
            (b.stun, b.stops) = (60, stops);
            (0..120).for_each(|_| b.advance(Pad::default(), Vec2::X * -3000.));
            Ok(b.pos.x)
        };
        let [slides, stops] = [far(false)?, far(true)?];
        assert!(stops > 0. && slides > stops + 300., "{slides} {stops}");
        let f = Fight::matchup(&std::path::PathBuf::from(std::env::var_os("OK_TOBAL2_EXPORT").context("OK_TOBAL2_EXPORT")?), [5, 4].map(Pick::first))?;
        let force = |slot: usize, id: u16| &f.players[slot].library.clips[&id].force;
        assert!(force(0, 4115).stops && force(1, 3640).firm && !force(1, 3640).sure);
        Ok(())
    }
    fn fight(slots: [usize; 2]) -> Result<Fight> {
        kumite_sdk::set_handler(|_| Some(vec![]));
        let root = std::path::PathBuf::from(std::env::var_os("OK_TOBAL2_EXPORT").context("OK_TOBAL2_EXPORT")?);
        let mut f = Fight::matchup(&root, slots.map(Pick::first))?;
        f.players[1].pos = f.players[0].pos + f.players[0].face * 700.;
        f.players[1].face = -f.players[0].face;
        Ok(f)
    }
    fn touch(damage: i32, guarded: bool) -> Touch {
        Touch { damage, point: Vec3::ZERO, guarded, part: 0, thrown: false, spheres: 0 }
    }
    #[test]
    #[ignore = "requires OK_TOBAL2_EXPORT"]
    fn the_disc_gives_strikes_a_stun_of_their_own() -> Result<()> {
        let f = fight([0, 1])?;
        // (Chuji's 1112: 8 ticks more on a hit, 6 or 5 less to what a counter adds)
        let library = &f.players[0].library;
        assert_eq!(library.clips[&1112].force.extra, Extra { hit: 8, counter: [-6, -5], ..Extra::default() });
        assert_eq!(library.clips[&1158].force.extra.guard, 8);
        let stun = |id: u16, extra: bool, guarded: bool| {
            let [mut a, mut b] = f.players.clone();
            a.begin(id, State::Strike);
            let mut blow = a.blow(&b, touch(20, guarded), true, false, None);
            if !extra {
                blow.extra = Extra::default();
            }
            b.take(&blow);
            b.stun
        };
        assert_eq!(stun(1112, true, false), stun(1112, false, false) + 8);
        assert_eq!(stun(1158, true, true), stun(1158, false, true) + 8);
        Ok(())
    }
    #[test]
    #[ignore = "requires OK_TOBAL2_EXPORT"]
    fn some_strikes_have_a_reaction_by_the_side() -> Result<()> {
        for (slot, id, sides) in [(5, 4305, 3), (5, 4325, 3), (6, 4631, 3), (0, 704, 1), (8, 5280, 1), (9, 5765, 3)] {
            let mut f = fight([slot, 0])?;
            let answers = f.players[0].library.clips[&id].force.answers.clone();
            assert_eq!(answers.len(), sides);
            assert!(answers.iter().all(|a| f.players[1].library.clips.contains_key(&a.id)), "{answers:?}");
            let [a, b] = &mut f.players;
            a.begin(id, State::Strike);
            assert_eq!(a.answer(b, false, 10).map(|a| a.id), Some(answers[0].id));
            // (not the last one, and not from behind)
            assert_eq!(a.answer(b, false, b.hp), None);
            b.face = a.face;
            assert_eq!(a.answer(b, false, 10), None);
            b.face = -a.face;
            let blow = a.blow(b, touch(10, false), true, false, None);
            b.take(&blow);
            assert_eq!((b.id, b.state), (answers[0].id, State::Hit));
        }
        Ok(())
    }
    #[test]
    #[ignore = "requires OK_TOBAL2_EXPORT"]
    fn one_foot_in_the_air_makes_a_counter_throw_down() -> Result<()> {
        let f = fight([0, 1])?;
        let [mut a, mut b] = f.players.clone();
        let id = *a.library.clips.iter().find(|(_, m)| m.damage > 0 && !m.grab && !m.impact.drops[1]).context("strike")?.0;
        a.begin(id, State::Strike);
        assert!(b.stands() && !a.blow(&b, touch(10, false), true, true, None).drops);
        b.pose.points[1].y = 600.;
        assert!(a.blow(&b, touch(10, false), true, true, None).drops);
        assert!(!a.blow(&b, touch(10, false), true, false, None).drops);
        Ok(())
    }
    #[test]
    #[ignore = "requires OK_TOBAL2_EXPORT"]
    fn a_guard_holds_again_at_the_end_of_a_stun() -> Result<()> {
        let mut f = fight([0, 1])?;
        let [a, b] = &mut f.players;
        a.begin(1112, State::Strike);
        let table = f.reactions.as_ref();
        let blow = a.blow(b, touch(40, false), true, false, table);
        b.take(&blow);
        // (the stun before the 8 ticks of its own, by 10, and one)
        let stun = i32::from(b.stun) - 8;
        assert_eq!(i32::from(b.regain), stun / 10 + 1);
        let mut guards = vec![];
        while b.state == State::Hit && b.stun > 0 {
            guards.push(b.shields(a).is_some());
            b.advance(Pad { buttons: 8, ..Pad::default() }, a.pos);
        }
        assert_eq!(guards.iter().filter(|g| **g).count(), usize::from(b.regain) - 1);
        assert!(!guards[0] && guards.last() == Some(&true));
        Ok(())
    }
}
