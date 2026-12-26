//! What a move goes on with: each clip links to others by the number of an input (0x8003b64c of SLPM-86033).
use super::hop::JUMP;
use crate::rules::links::{FollowUp, Links};

/// High, middle and low.
pub const ATTACKS: [u8; 3] = [2, 1, 4];
pub const GUARD: u8 = 8;
/// The ways of the pad, for a fighter: ahead, back, up and down.
pub const AHEAD: u8 = 1;
pub const BACK: u8 = 2;
const UP: u8 = 4;
const DOWN: u8 = 8;
/// For so many ticks a way still changes the move that a button has called (0x8003bcec).
pub const LATE: u8 = 2;
/// A long run is one of so many ticks.
const RUNS: [(u8, u16); 3] = [(79, 51), (78, 31), (77, 16)];

/// Whether [`Input::next`] looks at this link.
pub const fn follows(slot: u8) -> bool {
    matches!(slot, 0..=2 | 26..=72 | 77..=91 | 97..=99 | 108..=110)
}
/// Whether a move can go on with this link in a [`Chain`], or from beside the opponent.
pub const fn chains(slot: u8) -> bool {
    matches!(slot, 100..=103 | 112..=114)
}
/// The reaction of one who is dazed by a [`Chain`].
pub const SHOCK: u8 = 96;
/// Where a strike of each kind trails sparks if it was called just in time (0x800c9a3c), and for how many ticks.
pub const TRAILS: [u8; 26] = [0, 14, 17, 13, 16, 3, 7, 3, 7, 11, 10, 14, 14, 1, 4, 4, 8, 4, 14, 17, 14, 3, 16, 14, 17, 17];
pub const TRAIL: u8 = 40;

/// What a blow that is blocked and one that hits lead to (0x8004ddec, 0x8004df10): the first of three slots that follow at
/// once, the first of three that take the place of those of the plain buttons, and the slot for when there are neither.
const RESULTS: [[u8; 3]; 2] = [[16, 23, 4], [13, 20, 3]];
/// The move that a blow with this result leads to, and what it changes: this one becomes that one. What waits already has
/// this target.
pub fn after(links: &Links, guarded: bool, waits: Option<u16>) -> (Option<u16>, [Option<(u16, u16)>; 3]) {
    let [at_once, swap, plain] = RESULTS[usize::from(guarded)];
    let swaps = [0, 1, 2].map(|i| links.target(i).zip(links.target(swap + i)));
    // (the last one counts)
    let follows = (at_once..at_once + 3).rev().find_map(|slot| links.target(slot));
    let swapped = swaps.iter().flatten().find(|(from, _)| waits == Some(*from)).map(|(_, to)| *to);
    (follows.or_else(|| links.target(plain).filter(|_| swapped.is_none())), swaps)
}
/// Whether a slot is for the result of a blow.
pub fn results(slot: u8) -> bool {
    matches!(slot, 3 | 4 | 13..=18 | 20..=25)
}

/// Strikes out of a hold: as long as one follows another, nothing else does (0x8003b728).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Chain {
    /// The opponent can still get away, and then it is over by itself.
    Open,
    /// It is dazed or beaten.
    Sure,
}
/// All that a pad says in one tick.
#[derive(Clone, Copy, Debug, Default)]
pub struct Input {
    pub held: u8,
    pub press: u8,
    /// Pressed now, and not held for twelve ticks before.
    pub clean: u8,
    /// The ways it is held in, tapped in, and tapped in twice.
    pub way: u8,
    pub taps: u8,
    pub twice: u8,
    /// How far away the opponent is, and for how long the fighter has run.
    pub gap: f32,
    pub ran: u16,
    pub chain: Option<Chain>,
    /// The opponent looks elsewhere.
    pub beside: bool,
    /// It pressed guard, and only some moves can follow.
    pub dropped: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Next {
    pub follow: FollowUp,
    /// It was pressed just in time, and that shows.
    pub timed: bool,
    /// The attack button that has called it alone.
    pub plain: Option<usize>,
}

impl Input {
    /// Which move follows in this frame. The first that fits is the one, in the order of the original.
    pub fn next(&self, links: &Links, frame: u8) -> Option<Next> {
        let next = |follow| Next { follow, timed: false, plain: None };
        let open = |slot: u8| !self.dropped || super::timing::stays(slot);
        let now = |slot: u8, on: bool| links.follow_up(slot, frame).filter(|_| on && open(slot)).map(next);
        let held = |slot: u8, on: bool| links.open(slot, frame).filter(|_| on && open(slot)).map(|id| next(FollowUp::Start(id)));
        let clean = |slot: u8, on: bool| links.timed(slot, frame).filter(|_| on && open(slot)).map(|follow| Next { timed: links.shows(slot), ..next(follow) });
        let attack = |row: u8| ATTACKS.into_iter().zip(row..).find_map(|(button, slot)| now(slot, self.press & button != 0));
        let prompt = |row: u8| ATTACKS.into_iter().zip(row..).find_map(|(button, slot)| clean(slot, self.clean & button != 0));
        // Only one way counts of several, and two taps before one.
        let way = |ways: u8, row: u8| (ways != 0).then(|| attack(row + 3 * ways.ilog2() as u8)).flatten();
        if let Some(chain) = self.chain {
            return held(100, chain == Chain::Open).or_else(|| attack(101));
        }
        links
            .after(26, frame)
            .map(|id| next(FollowUp::Start(id)))
            .or_else(|| (112..=114).find_map(|slot| held(slot, self.beside)))
            .or_else(|| held(60, true))
            .or_else(|| held(59, self.gap < links.near as f32))
            .or_else(|| RUNS.into_iter().find_map(|(slot, ticks)| held(slot, self.ran >= ticks)))
            .or_else(|| held(108, self.held & (GUARD | JUMP) != GUARD | JUMP))
            .or_else(|| held(84, self.held & GUARD == 0))
            .or_else(|| {
                if self.way & AHEAD != 0 {
                    prompt(64)
                } else if self.way & BACK != 0 {
                    prompt(67)
                } else {
                    None
                }
            })
            .or_else(|| prompt(61))
            .or_else(|| clean(109, self.clean & GUARD != 0))
            .or_else(|| if self.twice != 0 { way(self.twice, 43) } else { way(self.taps, 31) })
            .or_else(|| (0..3).find_map(|i| now(i as u8, self.press & ATTACKS[i] != 0).map(|n| Next { plain: Some(i), ..n })))
            .or_else(|| now(55, self.press & GUARD != 0))
            .or_else(|| now(98, self.press & JUMP != 0))
            .or_else(|| if self.held & GUARD != 0 { attack(56) } else { None })
            .or_else(|| ATTACKS.into_iter().zip(70..).find_map(|(button, slot)| held(slot, self.held & button != 0)))
            .or_else(|| held(99, self.held & JUMP != 0))
            .or_else(|| held(110, self.held & GUARD != 0))
            .or_else(|| [(97, BACK), (27, AHEAD), (28, DOWN), (29, BACK), (30, UP)].into_iter().find_map(|(slot, way)| now(slot, self.taps & way != 0)))
            .or_else(|| [(80, AHEAD), (81, DOWN), (82, BACK), (83, UP)].into_iter().find_map(|(slot, way)| held(slot, self.way & way != 0)))
            .or_else(|| [(88, AHEAD), (90, BACK), (91, UP), (89, DOWN)].into_iter().find_map(|(slot, way)| held(slot, self.way & way == 0)))
            .or_else(|| ATTACKS.into_iter().zip(85..).find_map(|(button, slot)| held(slot, self.held & button == 0)))
    }
    /// A way held right after the attack button calls another move instead, at the end of its time.
    pub fn late(&self, links: &Links, frame: u8, button: usize) -> Option<FollowUp> {
        [(AHEAD, 31), (BACK, 34)].into_iter().filter(|(way, _)| self.way & way != 0).find_map(|(_, row)| links.late(row + button as u8, frame))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Links from (number, target, first frame, last frame).
    fn links(all: &[(u8, u16, u8, u8)]) -> Links {
        let script = all.iter().flat_map(|&(slot, id, from, to)| {
            let [a, b] = id.to_le_bytes();
            [9, slot, a, b, from, to, 0, 0]
        });
        Links::read(&script.collect::<Vec<_>>(), 60).unwrap()
    }
    #[test]
    fn ways_come_before_plain_buttons() {
        let l = links(&[(0, 100, 5, 20), (31, 101, 5, 20), (34, 102, 5, 20), (43, 103, 5, 20), (40, 104, 5, 20)]);
        let id = |i: Input| match i.next(&l, 10).map(|n| n.follow) {
            Some(FollowUp::Start(id)) => id,
            other => panic!("{other:?}"),
        };
        let high = Input { press: 2, held: 2, ..Input::default() };
        assert_eq!(id(high), 100);
        assert_eq!(id(Input { taps: AHEAD, ..high }), 101);
        assert_eq!(id(Input { taps: BACK, ..high }), 102);
        assert_eq!(id(Input { taps: AHEAD, twice: AHEAD, ..high }), 103);
        // (down counts of down and ahead)
        assert_eq!(id(Input { taps: AHEAD | DOWN, ..high }), 104);
        // (up has none, and the button alone is left)
        assert_eq!(id(Input { taps: UP, ..high }), 100);
        assert_eq!(high.next(&l, 10).unwrap().plain, Some(0));
        assert_eq!(high.next(&l, 20), None);
    }
    #[test]
    fn a_timed_one_waits_for_no_early_press() {
        let l = links(&[(62, 100, 30, 35)]);
        let mid = Input { press: 1, held: 1, clean: 1, ..Input::default() };
        assert_eq!(mid.next(&l, 20), None);
        assert_eq!(mid.next(&l, 29).map(|n| (n.follow, n.timed)), Some((FollowUp::Start(100), true)));
        assert_eq!(mid.next(&l, 35), None);
        assert_eq!(Input { clean: 0, ..mid }.next(&l, 30), None);
    }
    #[test]
    fn a_way_may_come_a_little_late() {
        let l = links(&[(1, 100, 20, 25), (32, 101, 20, 25)]);
        let mid = Input { press: 1, held: 1, ..Input::default() };
        assert_eq!(mid.next(&l, 10).map(|n| (n.follow, n.plain)), Some((FollowUp::Buffer { action: 100, delay: 9 }, Some(1))));
        assert_eq!(mid.late(&l, 11, 1), None);
        assert_eq!(Input { way: AHEAD, ..mid }.late(&l, 11, 1), Some(FollowUp::Buffer { action: 101, delay: 13 }));
    }
    #[test]
    fn a_result_leads_on_or_changes_a_button() {
        let l = links(&[(1, 100, 20, 25), (3, 101, 0, 0), (4, 102, 0, 0), (21, 103, 0, 0)]);
        assert_eq!(after(&l, false, None), (Some(102), [None; 3]));
        // Blocked, the button leads to another move, and so does the press that waits.
        let swaps = [None, Some((100, 103)), None];
        assert_eq!(after(&l, true, None), (Some(101), swaps));
        assert_eq!(after(&l, true, Some(100)), (None, swaps));
        // Those that follow at once come first.
        let l = links(&[(3, 101, 0, 0), (4, 102, 0, 0), (15, 104, 0, 0), (18, 105, 0, 0)]);
        assert_eq!([after(&l, true, None).0, after(&l, false, None).0], [Some(104), Some(105)]);
    }
    #[test]
    fn a_chain_lets_nothing_else_follow() {
        let l = links(&[(0, 100, 5, 20), (100, 101, 30, 30), (101, 102, 5, 20)]);
        let high = Input { press: 2, held: 2, ..Input::default() };
        let id = |i: Input, frame| i.next(&l, frame).map(|n| n.follow);
        assert_eq!(id(high, 10), Some(FollowUp::Start(100)));
        let chain = |chain| Input { chain: Some(chain), ..high };
        assert_eq!(id(chain(Chain::Open), 10), Some(FollowUp::Start(102)));
        assert_eq!([Chain::Open, Chain::Sure].map(|c| id(chain(c), 29)), [Some(FollowUp::Start(101)), None]);
        let l = links(&[(113, 103, 2, 2)]);
        assert_eq!([true, false].map(|beside| Input { beside, ..high }.next(&l, 1).is_some()), [true, false]);
    }
    #[test]
    fn some_follow_without_a_press() {
        let none = Input::default();
        assert_eq!(none.next(&links(&[(26, 7, 40, 40)]), 40).map(|n| n.follow), Some(FollowUp::Start(7)));
        assert_eq!(none.next(&links(&[(26, 7, 40, 40)]), 39), None);
        let l = links(&[(77, 8, 1, 2)]);
        assert_eq!(Input { ran: 15, ..none }.next(&l, 1), None);
        assert_eq!(Input { ran: 16, ..none }.next(&l, 1).map(|n| n.follow), Some(FollowUp::Start(8)));
        let l = links(&[(82, 9, 41, 43)]);
        assert_eq!(Input { way: BACK, ..none }.next(&l, 41).map(|n| n.follow), Some(FollowUp::Start(9)));
        assert_eq!(none.next(&l, 41), None);
    }
}
