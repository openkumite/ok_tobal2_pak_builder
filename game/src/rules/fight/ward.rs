//! How a fighter raises, holds and lowers its guard, and how it comes to rest (0x80030f20, 0x80031174, 0x8002d294).
use super::*;

/// A clip that takes back another one begins where that one was.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Turn {
    pub id: u16,
    pub back: bool,
}
/// The clips of that, by the places of a fighter's table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Wards {
    /// Up from crouching, without a guard.
    rises: u16,
    lowers: u16,
    /// To hold it low, and from low to high.
    drops: u16,
    raises: u16,
    holds: u16,
    stands: u16,
    /// Crouching.
    stays: u16,
    crouches: u16,
}
/// The shared ones.
pub(super) const WARDS: Wards = Wards { rises: 33, lowers: 58, drops: 61, raises: 55, holds: 56, stands: 71, stays: 62, crouches: 72 };
/// From this frame on a reaction goes on to its end once its fighter is free.
const SETTLES: usize = 9;

impl Wards {
    pub fn read(entry: impl Fn(usize) -> u16, has: impl Fn(&u16) -> bool) -> Self {
        let or = |i: usize, shared: u16| Some(entry(i)).filter(|id| *id != 0 && has(id)).unwrap_or(shared);
        Self {
            rises: or(2, WARDS.rises),
            lowers: or(3, WARDS.lowers),
            drops: or(7, WARDS.drops),
            raises: or(51, WARDS.raises),
            holds: or(52, WARDS.holds),
            stands: or(59, WARDS.stands),
            stays: or(60, WARDS.stays),
            crouches: or(61, WARDS.crouches),
        }
    }
    pub fn ids(&self) -> [u16; 8] {
        [self.rises, self.lowers, self.drops, self.raises, self.holds, self.stands, self.stays, self.crouches]
    }
    /// What follows a clip with these flags when one guards. Without anything it goes on.
    fn guard(&self, flags: u32, more: u32, low: bool, last: bool) -> Option<Turn> {
        let to = |id, back| Some(Turn { id, back });
        match (flags & 8 != 0, flags & 0x2_0000 != 0) {
            (true, _) if !low => to(self.stands, more & 1 != 0),
            (false, _) if low => to(self.crouches, more & 2 != 0),
            (_, true) => {
                if last {
                    to(if low { self.stays } else { self.holds }, false)
                } else {
                    None
                }
            }
            _ if more & 2 != 0 && !last => None,
            (true, _) => to(self.drops, false),
            _ => to(self.raises, flags & 0x2_0004 == 0x2_0004),
        }
    }
    /// What follows it when one does nothing. `settles`: it goes on to its end.
    fn rest(&self, flags: u32, more: u32, settles: bool, last: bool) -> Option<Turn> {
        let to = |id, back| Some(Turn { id, back });
        if flags & 8 != 0 {
            to(self.rises, more & 1 != 0)
        } else if (flags & 4 != 0 || settles) && !last {
            None
        } else if flags & 0x2_0000 != 0 && flags & 4 == 0 {
            to(self.lowers, flags & 2 != 0)
        } else {
            to(0, false)
        }
    }
}
impl Fighter {
    pub(super) fn guards(&self, last: bool) -> Option<Turn> {
        let clip = &self.library.clips[&self.id];
        self.library.wards.guard(clip.flags, clip.more, self.low, last).filter(|t| self.library.clips.contains_key(&t.id))
    }
    /// The way back to its stance. It may still have to end what it did.
    pub(super) fn rests(&self, last: bool) -> Option<Turn> {
        let idle = self.library.idle;
        let clip = &self.library.clips[&self.id];
        if self.id == idle {
            return last.then_some(Turn { id: idle, back: false });
        }
        let settles = clip.damage == 0 && clip.flags & 1 != 0 && self.frame >= SETTLES;
        self.library.wards.rest(clip.flags, clip.more, settles, last).map(|t| if self.library.clips.contains_key(&t.id) { t } else { Turn { id: idle, back: false } })
    }
    /// Begin it, further on if it takes back what was shown.
    pub(super) fn turn_to(&mut self, turn: Turn, state: State) {
        let (now, len) = (self.frame, self.library.clips[&self.id].frames.len());
        self.begin(turn.id, state);
        if turn.back {
            let all = self.library.clips[&turn.id].frames.len();
            self.frame = (all - (now * all / len).min(all)).min(all - 1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_guard_goes_up_and_down() {
        let w = WARDS;
        let to = |id, back| Some(Turn { id, back });
        let [up, hold, down, low, high]: [(u32, u32); 5] = [(0x2_0002, 0), (0x2_0000, 0), (0x2_0004, 0), (0x2_0008, 1), (0x2_0000, 2)];
        let guard = |(flags, more), low, last| w.guard(flags, more, low, last);
        assert_eq!(guard((0x100, 0), false, false), to(55, false));
        assert_eq!([false, true].map(|last| guard(up, false, last)), [None, to(56, false)]);
        assert_eq!(guard(hold, true, false), to(72, false));
        assert_eq!([guard(low, true, false), guard(low, true, true), guard(low, false, false)], [None, to(62, false), to(71, true)]);
        assert_eq!([guard(high, true, false), guard(high, false, true)], [to(72, true), to(56, false)]);
        assert_eq!([false, true].map(|last| guard(down, false, last)), [None, to(56, false)]);
        let rest = |(flags, more), last| w.rest(flags, more, false, last);
        assert_eq!([rest(up, false), rest(hold, false), rest(low, false)], [to(58, true), to(58, false), to(33, true)]);
        assert_eq!([rest(down, false), rest(down, true)], [None, to(0, false)]);
    }
}
