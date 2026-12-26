//! Fighter-relative directions in the opening attack table. SLPM-86033
//! scans backwards for a non-neutral run (0x8003e894) and separately
//! checks for two runs separated by neutral (0x8003eb80).
use ok_pak_common::input::Pad;

/// The ways of a pad, by eighths to the left of the right one.
pub(super) const EIGHTHS: [u8; 8] = [1, 5, 4, 6, 2, 10, 8, 9];

#[derive(Clone)]
pub(super) struct History {
    /// The pads as they were held: 1 right, 2 left, 4 up, 8 down.
    pads: [u8; 40],
    /// How many eighths the fighter's own ways are from those of the pad now. What was held before is read by that too.
    turn: usize,
    /// The buttons that were held.
    buttons: [u8; 13],
    /// How many ticks ago the last command was given. What was tapped before that is over (0x800397b0).
    since: usize,
}
impl Default for History {
    fn default() -> Self {
        Self { pads: [0; 40], turn: 0, buttons: [0; 13], since: usize::MAX }
    }
}
impl History {
    /// The pad of a tick, for a fighter whose front is so many eighths from the right of the pad.
    pub fn record(&mut self, pad: Pad, turn: usize) {
        self.turn = turn;
        self.since = self.since.saturating_add(1);
        // (guard alone ends it too, 0x80039218)
        if self.buttons[0] & !self.buttons[1] & 15 == 8 {
            self.since = self.since.min(2);
        }
        self.buttons.rotate_right(1);
        self.buttons[0] = pad.buttons;
        self.pads.rotate_right(1);
        self.pads[0] = u8::from(pad.right && !pad.left) | u8::from(pad.left && !pad.right) << 1 | u8::from(pad.up && !pad.down) << 2 | u8::from(pad.down && !pad.up) << 3;
    }
    /// This tick's pad has given a command.
    pub fn spend(&mut self) {
        self.since = 0;
    }
    /// A way of the pad as the fighter has it: 1 forward, 2 back, 4 up, 8 down.
    fn own(&self, pad: u8) -> u8 {
        EIGHTHS.iter().position(|&w| w == pad).map_or(0, |at| EIGHTHS[(at + self.turn) % 8])
    }
    /// The buttons that are pressed now and were not held for twelve ticks (0x8003e7b0).
    pub fn clean(&self) -> u8 {
        self.buttons[0] & !self.buttons[1..].iter().fold(0, |all, b| all | b)
    }
    /// The ways, with diagonals, it was tapped in within ten ticks (0x8003e894), and those it was tapped in twice
    /// (0x8003eb80).
    pub fn taps(&self) -> [u8; 2] {
        let from = |at: usize, on: bool| self.pads[at..].iter().position(|&p| (p != 0) == on).map(|n| at + n);
        let Some((latest, before)) = from(0, true).and_then(|at| Some((at, from(at, false)?))) else { return [0; 2] };
        let way = self.pads[latest];
        let first = self.pads[before..].iter().position(|&p| p == way).map(|n| before + n);
        let twice = first.and_then(|at| from(at, false)).is_some_and(|end| end <= 19);
        [if before <= self.since.min(10) { self.own(way) } else { 0 }, if twice { self.own(way) } else { 0 }]
    }
    /// The way the pad is held in.
    pub fn held(&self) -> u8 {
        self.own(self.pads[0])
    }
    /// Whether that way was tapped twice (0x8003e36c): held for up to 8 ticks, nothing for up to 16, held for up to
    /// 12, and nothing before. A diagonal may begin with one of its two ways.
    pub fn twice(&self) -> bool {
        let way = self.pads[0];
        let run = |from: usize, limit: usize| {
            let mut left = way;
            let n = self.pads[from..]
                .iter()
                .take_while(|&&p| {
                    p != 0 && p & !left == 0 && {
                        left = p;
                        true
                    }
                })
                .count();
            (n <= limit && self.pads.get(from + n) == Some(&0)).then_some(from + n)
        };
        let Some(gap) = (way != 0).then(|| run(0, 8)).flatten() else { return false };
        let first = gap + self.pads[gap..].iter().take_while(|&&p| p == 0).count();
        first - gap <= 16 && self.pads.get(first) == Some(&way) && run(first, 12).is_some_and(|end| end <= 31 && end < self.since)
    }
    /// The row of [`Directional`] for what was tapped. A diagonal counts as ahead or back.
    pub fn row(&self) -> Option<usize> {
        let main = |way: u8| [1, 2, 4, 8].iter().position(|&w| way & w != 0);
        let [once, twice] = self.taps();
        main(twice).map(|row| 2 * row + 1).or(main(once).map(|row| 2 * row))
    }
}

/// Eight groups of high, middle, low commands follow the five ordinary
/// attack rows. Repeated action IDs are intentional.
#[derive(Clone, Default)]
pub(super) struct Directional(pub [[u16; 3]; 8]);
impl Directional {
    // Attacks::read checks command block length before this is called.
    pub fn read(data: &[u8]) -> Self {
        Self(std::array::from_fn(|row| {
            std::array::from_fn(|button| {
                let offset = 2 * (0xb2 + row * 3 + button);
                u16::from_le_bytes([data[offset], data[offset + 1]])
            })
        }))
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tap_expires_even_if_held() {
        let forward = Pad { right: true, ..Default::default() };
        for tail in [forward, Pad::default()] {
            let mut h = History::default();
            h.record(forward, 0);
            for _ in 1..10 {
                h.record(tail, 0);
                assert_eq!(h.row(), Some(0));
            }
            h.record(tail, 0);
            assert_eq!(h.row(), None);
        }
    }
    #[test]
    fn two_taps_of_one_way_dash() {
        let forward = Pad { right: true, ..Default::default() };
        let up = Pad { up: true, ..Default::default() };
        let both = Pad { right: true, up: true, ..Default::default() };
        let none = Pad::default();
        let twice = |pads: &[(Pad, usize)]| {
            let mut h = History::default();
            for &(pad, n) in pads {
                (0..n).for_each(|_| h.record(pad, 0));
            }
            h.twice()
        };
        assert!(twice(&[(forward, 4), (none, 4), (forward, 1)]));
        assert!(twice(&[(both, 4), (none, 4), (forward, 1), (both, 1)]));
        for wrong in [
            &[(forward, 40)][..],
            &[(none, 4), (forward, 1)],
            &[(forward, 4), (none, 17), (forward, 1)],
            &[(forward, 13), (none, 4), (forward, 1)],
            &[(forward, 4), (none, 4), (forward, 9)],
            &[(up, 4), (none, 4), (forward, 1)],
        ] {
            assert!(!twice(wrong));
        }
    }
    #[test]
    fn double_tap_requires_release_and_expires() {
        for delay in [3, 18, 19] {
            let mut h = History::default();
            for i in 0..=delay {
                h.record(Pad { left: i < 2 || i == delay, ..Default::default() }, 4);
            }
            assert_eq!(h.row(), Some(usize::from(delay <= 18)));
        }
        let mut h = History::default();
        for _ in 0..100 {
            h.record(Pad { up: true, ..Default::default() }, 0);
        }
        assert_eq!(h.row(), None);
    }
}
