//! How a clip has its fighter turn to the opponent, where that is not as usual (0x80036154 of SLPM-86033).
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
/// A clip with both of these flags does not turn.
const STAYS: u32 = 0x4200;

/// From which frame on both words are like this.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Heeds(Vec<(u8, [u32; 2])>);
impl Heeds {
    /// Commands 0x27 and 0x28 set a bit for the whole clip, and 0xa3 to 0xa6 set and clear one on a frame.
    pub fn read<'a>(lines: impl Iterator<Item = &'a [u8]>, flags: u32) -> Self {
        let mut all = vec![(0, [if flags & STAYS == STAYS { STILL } else { 0 }, 0])];
        for line in lines {
            let [op, bit @ 0..32, frame, ..] = *line else { continue };
            let bit = 1 << bit;
            if matches!(op, 0x27 | 0x28) {
                all[0].1[usize::from(op - 0x27)] |= bit;
            } else if matches!(op, 0xa3..=0xa6) {
                let mut words = all[all.len() - 1].1;
                let word = &mut words[usize::from(op - 0xa3) / 2];
                *word = if op & 1 != 0 { *word | bit } else { *word & !bit };
                all.push((frame, words));
            }
        }
        Self(all)
    }
    fn at(&self, frame: usize) -> [u32; 2] {
        self.0.iter().rev().find(|(from, _)| usize::from(*from) <= frame).map_or([0; 2], |(_, words)| *words)
    }
    pub fn heed(&self, frame: usize) -> Option<Heed> {
        let [stays, goes] = self.at(frame);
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
