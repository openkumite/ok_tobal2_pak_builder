//! Fighter-relative directions in the opening attack table. SLPM-86033
//! scans backwards for a non-neutral run (0x8003e894) and separately
//! checks for two runs separated by neutral (0x8003eb80).
use ok_pak_common::input::Pad;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Direction {
    Forward,
    Back,
    Up,
    Down,
}

#[derive(Clone)]
pub(super) struct History {
    // The paired scan allows seventeen additional ticks after its two
    // matching samples. The single scan needs one earlier neutral tick.
    samples: [Option<Direction>; 20],
    /// The same with diagonals: 1 forward, 2 back, 4 up, 8 down.
    pads: [u8; 40],
    /// The buttons that were held.
    buttons: [u8; 13],
}
impl Default for History {
    fn default() -> Self {
        Self { samples: [None; 20], pads: [0; 40], buttons: [0; 13] }
    }
}
impl History {
    pub fn record(&mut self, pad: Pad, reverse: bool) {
        use Direction::*;
        let direction = if pad.left != pad.right {
            Some(if pad.right != reverse { Forward } else { Back })
        } else if pad.up != pad.down {
            Some(if pad.up != reverse { Up } else { Down })
        } else {
            None
        };
        self.samples.rotate_right(1);
        self.samples[0] = direction;
        let (forward, back) = if reverse { (pad.left, pad.right) } else { (pad.right, pad.left) };
        let (up, down) = if reverse { (pad.down, pad.up) } else { (pad.up, pad.down) };
        self.buttons.rotate_right(1);
        self.buttons[0] = pad.buttons;
        self.pads.rotate_right(1);
        self.pads[0] = u8::from(forward && !back) | u8::from(back && !forward) << 1 | u8::from(up && !down) << 2 | u8::from(down && !up) << 3;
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
        [if before <= 10 { way } else { 0 }, if twice { way } else { 0 }]
    }
    /// The way the pad is held in.
    pub fn held(&self) -> u8 {
        self.pads[0]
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
        first - gap <= 16 && self.pads.get(first) == Some(&way) && run(first, 12).is_some_and(|end| end <= 31)
    }
    pub fn row(&self) -> Option<usize> {
        let latest = self.samples.iter().position(Option::is_some)?;
        let direction = self.samples[latest]?;
        let release = latest + self.samples[latest..].iter().position(Option::is_none)?;
        // A held direction doesn't count as repeated taps.
        let paired = self.samples[release + 1..].iter().position(|&v| v == Some(direction)).is_some_and(|offset| {
            let first = release + 1 + offset;
            self.samples[first..].contains(&None)
        });
        if !paired && release > 10 {
            return None;
        }
        Some(2 * (direction as usize) + usize::from(paired))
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
            h.record(forward, false);
            for _ in 1..10 {
                h.record(tail, false);
                assert_eq!(h.row(), Some(0));
            }
            h.record(tail, false);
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
                (0..n).for_each(|_| h.record(pad, false));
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
                h.record(Pad { left: i < 2 || i == delay, ..Default::default() }, true);
            }
            assert_eq!(h.row(), Some(usize::from(delay <= 18)));
        }
        let mut h = History::default();
        for _ in 0..100 {
            h.record(Pad { up: true, ..Default::default() }, false);
        }
        assert_eq!(h.row(), None);
    }
}
