//! What a clip says about its fighter for some frames: how that one turns to the opponent (0x80036154 of SLPM-86033),
//! and which blows reach it (0x8004ce98, 0x8004daf0).
use std::f32::consts::TAU;

/// How far it turns per tick, at most.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Heed {
    /// It goes after the opponent, wherever that one is by now.
    Follows(f32),
    Still,
}
/// Bits 4 and 19 of the word at 40, and 19 and 23 of the one at 36.
const FOLLOWS: u32 = 1 << 4;
const HUNTS: u32 = 1 << 19;
const STILL: u32 = 1 << 19;
const AWAY: u32 = 1 << 23;
/// Bit 17 of the one at 36: what counts as ahead turns with the body.
const TWISTS: u32 = 1 << 17;
/// Bits 20 and 22 of the word at 40: no guard stops its blow, and only low ones reach it.
const BREAKS: u32 = 1 << 20;
const FLAT: u32 = 1 << 22;
/// Bit 28: it counts as one who crouches (0x80036890).
const STOOPS: u32 = 1 << 28;
/// Bits 24 and 27 of the one at 44: high ones pass over it, and low ones below.
const DUCKS: u32 = 1 << 24;
const HOPS: u32 = 1 << 27;
/// A clip with both of these flags does not turn.
const STAYS: u32 = 0x4200;

/// From which frame on the words at 36, 40 and 44 are like this.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Heeds(Vec<(u8, [u32; 3])>);
impl Heeds {
    /// Commands 0x27, 0x28 and 0x14 set a bit for the whole clip, and 0xa3 to 0xa6, 0xa9 and 0xaa set and clear one on a frame.
    pub fn read<'a>(lines: impl Iterator<Item = &'a [u8]>, flags: u32) -> Self {
        let mut all = vec![(0, [if flags & STAYS == STAYS { STILL } else { 0 }, 0, 0])];
        for line in lines {
            let [op, bit @ 0..32, frame, ..] = *line else { continue };
            let bit = 1 << bit;
            let (word, whole) = match op {
                0x27 | 0xa3 | 0xa4 => (0, op == 0x27),
                0x28 | 0xa5 | 0xa6 => (1, op == 0x28),
                0x14 | 0xa9 | 0xaa => (2, op == 0x14),
                _ => continue,
            };
            if whole {
                all[0].1[word] |= bit;
                continue;
            }
            let mut words = all[all.len() - 1].1;
            words[word] = if op & 1 != 0 { words[word] | bit } else { words[word] & !bit };
            all.push((frame, words));
        }
        Self(all)
    }
    fn at(&self, frame: usize) -> [u32; 3] {
        self.0.iter().rev().find(|(from, _)| usize::from(*from) <= frame).map_or([0; 3], |(_, words)| *words)
    }
    pub fn heed(&self, frame: usize) -> Option<Heed> {
        let [stays, goes, _] = self.at(frame);
        if stays & STILL != 0 {
            Some(Heed::Still)
        } else if goes & HUNTS != 0 {
            Some(Heed::Follows(128. / 4096. * TAU))
        } else if goes & FOLLOWS != 0 {
            Some(Heed::Follows(32. / 4096. * TAU))
        } else {
            None
        }
    }
    /// Its back is to the opponent.
    pub fn away(&self, frame: usize) -> bool {
        self.at(frame)[0] & AWAY != 0
    }
    /// Its body is on its way around, and its front with it (0x800367d4).
    pub fn twists(&self, frame: usize) -> bool {
        self.at(frame)[0] & TWISTS != 0
    }
    /// No guard stops its blow.
    pub fn breaks(&self, frame: usize) -> bool {
        self.at(frame)[1] & BREAKS != 0
    }
    /// It is as low as one who crouches.
    pub fn stoops(&self, frame: usize) -> bool {
        self.at(frame)[1] & STOOPS != 0
    }
    /// A blow of this height (0 is high and 2 low) does not reach its fighter.
    pub fn evades(&self, frame: usize, height: u8) -> bool {
        let [_, flat, air] = self.at(frame);
        height != 2 && flat & FLAT != 0 || height == 0 && air & DUCKS != 0 || height == 2 && air & HOPS != 0
    }
}

#[test]
fn a_clip_says_when_to_follow() {
    let read = |lines: &[&[u8]], flags| Heeds::read(lines.iter().copied(), flags);
    let hunts = Some(Heed::Follows(TAU / 32.));
    // (clip 1144)
    let clip = read(&[&[0x28, 19, 0, 0], &[0xa6, 19, 24, 128], &[0xa3, 19, 24, 128], &[0xa5, 19, 56, 128], &[0xa4, 19, 56, 128]], 0x61);
    assert_eq!([1, 23, 24, 55, 56].map(|i| clip.heed(i)), [hunts, hunts, Some(Heed::Still), Some(Heed::Still), hunts]);
    let clip = read(&[&[0xa5, 4, 1, 128], &[0xa6, 4, 9, 128]], 0x261);
    assert_eq!([0, 1, 8, 9].map(|i| clip.heed(i)), [None, Some(Heed::Follows(TAU / 128.)), Some(Heed::Follows(TAU / 128.)), None]);
    assert_eq!([0x4261, 0x261].map(|flags| read(&[], flags).heed(3)), [Some(Heed::Still), None]);
    assert!(read(&[&[0x27, 23, 0, 0]], 0).away(5) && !read(&[], 0).away(5));
}
#[test]
fn a_clip_says_which_blows_reach_it() {
    let read = |lines: &[&[u8]]| Heeds::read(lines.iter().copied(), 0x261);
    let evades = |clip: &Heeds, frame| [0, 1, 2].map(|height| clip.evades(frame, height));
    let clip = read(&[&[0xa9, 27, 10, 128], &[0xaa, 27, 33, 128]]);
    assert_eq!([9, 10, 32, 33].map(|i| evades(&clip, i)), [[false; 3], [false, false, true], [false, false, true], [false; 3]]);
    assert_eq!(evades(&read(&[&[0xa9, 24, 6, 128]]), 7), [true, false, false]);
    assert_eq!(evades(&read(&[&[0x28, 22, 0, 0]]), 1), [true, true, false]);
    assert!(read(&[&[0x28, 20, 0, 0]]).breaks(1) && !clip.breaks(12));
}
