//! Moves that catch the strike of the opponent, and strikes that seize whom they hit (0x8004d460 to 0x8004dae0 of
//! SLPM-86033).
use super::{pair::Couple, Fighter, Library, Phase, State};
use std::ops::RangeInclusive;

/// Flags of a clip: it catches a strike before that does anything, or takes a blow and then the one who struck. With the
/// last one that is a low blow, and otherwise any other.
const PARRIES: u32 = 0x400_0000;
const COUNTERS: u32 = 0x40_0000;
const LOW: (u8, u8) = (0xa1, 31);
/// Entries of the command table with the throws for that, by the kind of the strike (0x8004fd80, 0x8004d924).
pub(super) const THROWS: [RangeInclusive<usize>; 3] = [486..=490, 507..=508, 515..=519];
const PARRIED: [(u8, usize); 5] = [(2, 486), (1, 487), (6, 488), (5, 489), (13, 490)];
const COUNTERED: [(u8, usize); 5] = [(6, 507), (5, 508), (13, 519), (2, 515), (1, 516)];
/// A low one, by the side it comes from.
const TRIPPED: [usize; 2] = [518, 517];
/// Fei pushes a strike of these kinds aside: how the one who struck stumbles, and what follows for Fei from a frame on.
const ASIDE: [([u8; 2], u16, u16); 2] = [([19, 2], 3692, 3689), ([18, 1], 3691, 3690)];
const FOLLOWS: usize = 20;
/// Oliems leans out of a high one.
const LEANS: [([u8; 2], u16); 2] = [([19, 2], 1696), ([6, 16], 1695)];

/// What a clip says about it, beside its flags.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Counter {
    aside: bool,
    leans: bool,
    /// It seizes one who faces it and does not guard.
    seizes: bool,
    low: bool,
}
impl Counter {
    pub fn read<'a>(lines: impl Iterator<Item = &'a [u8]>) -> Self {
        lines.fold(Self::default(), |mut c, line| {
            match *line {
                [0x28, 30, ..] => c.aside = true,
                [0x14, 21, ..] => c.leans = true,
                [0x14, 12, ..] => c.seizes = true,
                [op, bit, ..] if (op, bit) == LOW => c.low = true,
                _ => {}
            }
            c
        })
    }
    pub fn seizes(&self) -> bool {
        self.seizes
    }
    /// The clips that follow for the fighter itself.
    pub fn own(&self) -> impl Iterator<Item = u16> {
        ASIDE.into_iter().filter(|_| self.aside).map(|(_, _, own)| own)
    }
    /// Those of whom it catches.
    pub fn others(&self) -> impl Iterator<Item = u16> {
        ASIDE.into_iter().filter(|_| self.aside).map(|(_, id, _)| id).chain(LEANS.into_iter().filter(|_| self.leans).map(|(_, id)| id))
    }
}
impl Library {
    fn answer(&self, kinds: &[(u8, usize)], kind: u8) -> Option<u16> {
        kinds.iter().find(|(k, _)| *k == kind).and_then(|(_, i)| self.throw(*i))
    }
    fn throw(&self, entry: usize) -> Option<u16> {
        self.wrestling.get(&entry).copied()
    }
}
impl Fighter {
    /// It is in the part of a move that catches, and sees the other one ahead.
    fn alert(&self, other: &Self) -> bool {
        self.state == State::Strike && self.pose.phase == Phase::Active && self.sees(other) && self.air.is_none() && other.air.is_none()
    }
    fn sees(&self, other: &Self) -> bool {
        self.sector((other.pos - self.pos).normalize_or(self.face)) == 0
    }
}
impl Couple<'_> {
    /// The strike of this one is caught before it does anything.
    pub fn parry(&mut self, by: usize) -> bool {
        let [a, b] = [by, 1 - by].map(|i| &*self.players[i]);
        let (strike, clip) = (&a.library.clips[&a.id], &b.library.clips[&b.id]);
        if strike.force.sure || !b.alert(a) {
            return false;
        }
        let (kind, low) = (strike.kind, strike.height == 2);
        if clip.flags & PARRIES != 0
            && low == b.stoops()
            && a.holdable()
            && let Some(id) = b.library.answer(&PARRIED, kind)
        {
            return self.seize(1 - by, id);
        }
        let aside = ASIDE.into_iter().find(|(kinds, ..)| clip.counter.aside && !low && kinds.contains(&kind));
        let leans = LEANS.into_iter().find(|(kinds, _)| clip.counter.leans && strike.height == 0 && kinds.contains(&kind));
        let Some((id, own)) = aside.map(|(_, id, own)| (id, Some(own))).or(leans.map(|(_, id)| (id, None))) else { return false };
        let Some(ticks) = a.library.clips.get(&id).map(|c| c.frames.len().min(255) as u8) else { return false };
        if let Some(own) = own.filter(|id| b.library.clips.contains_key(id)) {
            self.players[1 - by].queued = Some((own, FOLLOWS));
        }
        let a = &mut *self.players[by];
        a.begin(id, State::Hit);
        a.stun = ticks;
        true
    }
    /// A blow that takes this much goes on into a throw, of either of the two.
    pub fn turn(&mut self, by: usize, damage: i32) -> bool {
        let [a, b] = [by, 1 - by].map(|i| &*self.players[i]);
        let strike = &a.library.clips[&a.id];
        if !a.holdable() || b.hp <= damage || !b.sees(a) || b.air.is_some() {
            return false;
        }
        let low = strike.height == 2;
        let clip = &b.library.clips[&b.id];
        let (from, id, takes) = if strike.counter.seizes && a.sees(b) {
            (by, strike.pair.and_then(|p| p.next), true)
        } else if clip.flags & COUNTERS != 0 && !strike.force.sure && b.alert(a) && low == clip.counter.low {
            let id = if low { b.library.throw(TRIPPED[usize::from(strike.impact.angle & 4095 >= 2048)]) } else { b.library.answer(&COUNTERED, strike.kind) };
            // (a low one does nothing, 0x8004da2c)
            (1 - by, id.filter(|_| low || strike.height == 1 || matches!(strike.kind, 1 | 2)), !low)
        } else {
            return false;
        };
        let Some(id) = id.filter(|id| self.players[from].library.clips.contains_key(id)) else { return false };
        if takes {
            if !self.seize(from, id) {
                return false;
            }
            self.players[1 - by].hp -= damage;
            return true;
        }
        // (that one is a strike, and the low one it answers leads to nothing more)
        self.players[from].begin(id, State::Strike);
        let a = &mut *self.players[by];
        (a.connected, a.queued, a.plain, a.barred) = (true, None, None, true);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::super::*;
    use super::*;
    use anyhow::{Context, Result};

    #[test]
    fn a_script_says_what_a_move_catches() {
        let read = |lines: &[&[u8]]| Counter::read(lines.iter().copied());
        assert_eq!(read(&[&[0x28, 30, 0, 0]]).others().collect::<Vec<_>>(), [3692, 3691]);
        assert_eq!(read(&[&[0x14, 21, 0, 0]]).others().collect::<Vec<_>>(), [1696, 1695]);
        assert!(read(&[&[0x14, 12, 0, 0]]).seizes() && read(&[&[0xa1, 31, 1, 0x80]]).low);
        assert_eq!(read(&[&[0x28, 12, 0, 0]]), Counter::default());
    }
    /// What comes of a strike of Chuji's that lands in the middle of a move of another one, whether they hold each other
    /// then, and their health.
    fn meet(slot: usize, move_: u16, strike: u16) -> Result<([u16; 2], bool, [i32; 2])> {
        kumite_sdk::set_handler(|_| Some(vec![]));
        let root = std::path::PathBuf::from(std::env::var_os("OK_TOBAL2_EXPORT").context("disc")?);
        let mut f = Fight::matchup(&root, [Pick::first(0), Pick::first(slot)])?;
        (f.players[0].pos, f.players[1].pos) = (Vec2::new(-450., 0.), Vec2::new(450., 0.));
        f.step([Pad::default(); 2]);
        let id = f.players[1].id;
        f.players[0].begin(strike, State::Strike);
        for _ in 0..60 {
            // (the other move is in its middle when the strike lands)
            let at = f.players[1].library.clips[&move_].startup + 2;
            if f.players[1].id == id || f.players[1].id == move_ {
                f.players[1].begin(move_, State::Strike);
                f.players[1].frame = at;
            }
            f.step([Pad::default(); 2]);
            if f.players[1].id != move_ || f.players[0].id != strike || f.players[1].hp < HEALTH {
                break;
            }
        }
        Ok((f.players.each_ref().map(|p| p.id), f.held(), f.players.each_ref().map(|p| p.hp)))
    }
    #[test]
    #[ignore = "requires OK_TOBAL2_EXPORT"]
    fn some_moves_catch_a_strike() -> Result<()> {
        // Chuji's opening high (kind 2), middle (1) and low (6) strike.
        let [high, mid, low] = [1027, 1112, 1033];
        let unhurt = |ids| (ids, true, [HEALTH; 2]);
        // Fei, Epon and Chaco throw at once, each in a way of their own.
        for (slot, id, throw) in [(4, 3685, 3681), (1, 424, 2113), (9, 424, 5733)] {
            assert_eq!(meet(slot, id, high)?, unhurt([throw + 1, throw]));
            // (one who stands does not catch a low one)
            assert_eq!(meet(slot, id, low)?.0[0], low);
        }
        // Mary takes the blow first. What catches a low one catches nothing else, and she strikes back.
        assert_eq!([high, mid].map(|s| meet(5, 4235, s).map(|m| (m.0, m.1, m.2[1] < HEALTH)).unwrap()), [([4257, 4256], true, true), ([4231, 4230], true, true)]);
        assert_eq!((meet(5, 4328, low)?.0, meet(5, 4328, mid)?.1), ([low, 4253], false));
        // Fei pushes a strike aside, and Oliems leans out of a high one.
        assert_eq!([meet(4, 3687, high)?.0, meet(2, 1664, high)?.0], [[3692, 3687], [1696, 1664]]);
        Ok(())
    }
    #[test]
    #[ignore = "requires OK_TOBAL2_EXPORT"]
    fn a_strike_of_mary_seizes_whom_it_hits() -> Result<()> {
        kumite_sdk::set_handler(|_| Some(vec![]));
        let root = std::path::PathBuf::from(std::env::var_os("OK_TOBAL2_EXPORT").context("disc")?);
        let run = |guard: bool| -> Result<(u16, bool, bool)> {
            let mut f = Fight::matchup(&root, [Pick::first(5), Pick::first(0)])?;
            (f.players[0].pos, f.players[1].pos) = (Vec2::new(-500., 0.), Vec2::new(500., 0.));
            let pads = [Pad::default(), Pad { buttons: if guard { 8 } else { 0 }, ..Pad::default() }];
            f.step(pads);
            f.players[0].begin(4252, State::Strike);
            let mut held = false;
            for _ in 0..40 {
                f.step(pads);
                held |= f.held();
                if held {
                    break;
                }
            }
            Ok((f.players[0].id, held, f.players[1].hp < HEALTH))
        };
        assert_eq!(run(false)?, (682, true, true));
        assert!(!run(true)?.1);
        Ok(())
    }
}
