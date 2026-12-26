//! What comes before each set: a flight of the camera around the ring under the number of the set, READY, and FIGHT
//! (0x80017d30 of SLPM-86033).
use crate::ending::{Asks, View};
use anyhow::Result;
use ok_tobal2_converter::shots::{self, Shot, Shots, Stand};
use std::path::Path;

/// Ticks the number of the set has; those of a versus match are shorter.
const SET: [u16; 2] = [85, 53];
const READY: u16 = 74;
const FIGHT: u16 = 4;
/// The last ticks of the first two are without their words.
const SILENT: u16 = 10;
/// The shot of a versus match begins here, and is twice as fast for three quarters of it (0x8005b430).
const LATE: usize = 30;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Word {
    #[default]
    None,
    Set(u8),
    Sudden,
    Ready,
    Fight,
}
/// What is seen of it in a tick.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Cue {
    pub word: Word,
    /// Where the camera is, unless it is that of the fight.
    pub stand: Option<Stand>,
    pub view: View,
    /// For how long one has been alone.
    pub tick: usize,
    pub asks: Option<Asks>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Call {
    Ready,
    Fight,
}

#[derive(Default)]
pub struct Opening {
    /// Empty in a pak that is older than these.
    shots: Vec<Shot>,
    shot: usize,
    set: Word,
    versus: bool,
    tick: Option<u16>,
}
impl Opening {
    pub fn load(root: &Path) -> Result<Self> {
        let path = root.join(shots::FILE);
        let shots = if kumite_fs::exists(&path) { Shots::read(&kumite_fs::read(&path)?)?.opening } else { Vec::new() };
        Ok(Self { shots, ..Self::default() })
    }
    /// Each set takes the next shot, the first one the second.
    pub fn begin(&mut self, set: Word, versus: bool) {
        self.shot = (self.shot + 1) % self.shots.len().max(1);
        (self.set, self.versus, self.tick) = (set, versus, Some(0));
    }
    pub fn end(&mut self) {
        self.tick = None;
    }
    pub fn on(&self) -> bool {
        self.tick.is_some()
    }
    /// One tick, and what is called in it.
    pub fn step(&mut self) -> Option<Call> {
        let tick = self.tick? + 1;
        let set = SET[usize::from(self.versus)];
        self.tick = (tick < set + READY + FIGHT).then_some(tick);
        match tick {
            _ if self.tick.is_none() => Some(Call::Fight),
            _ if tick == set => Some(Call::Ready),
            _ => None,
        }
    }
    /// For how long both have stood there: they begin anew with READY.
    pub fn stood(&self) -> u32 {
        let (tick, set) = (self.tick.unwrap_or(0), SET[usize::from(self.versus)]);
        (if tick < set { tick } else { tick - set }).into()
    }
    pub fn cue(&self) -> Cue {
        let Some(tick) = self.tick else { return Cue::default() };
        let set = SET[usize::from(self.versus)];
        let word = match tick {
            _ if tick < set - SILENT => self.set,
            _ if tick < set => Word::None,
            _ if tick < set + READY - SILENT => Word::Ready,
            _ if tick < set + READY => Word::None,
            _ => Word::Fight,
        };
        let shot = self.shots.get(self.shot).filter(|s| tick < set + READY && !s.is_empty());
        let stand = shot.map(|shot| {
            let (tick, last) = (usize::from(tick), shot.len() - 1);
            let turn = shot.len() - shot.len() / 4;
            let at = match LATE + 2 * tick {
                _ if !self.versus => tick,
                at if at < turn => at,
                at => turn + (at - turn) / 2,
            };
            shot[at.min(last)]
        });
        Cue { word, stand, view: View::Fight, tick: 0, asks: None }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn opening() -> Opening {
        let shot = |k: i16| (0..120).map(|i| Stand { eye: [i, k, 0], target: [0; 3] }).collect();
        Opening { shots: vec![shot(0), shot(1)], ..Opening::default() }
    }
    #[test]
    fn a_set_is_announced_before_it_begins() {
        let mut o = opening();
        assert_eq!((o.on(), o.cue()), (false, Cue::default()));
        o.begin(Word::Set(2), false);
        let (mut words, mut calls) = (vec![], vec![]);
        for tick in 0.. {
            let cue = o.cue();
            assert_eq!(cue.stand.map(|s| s.eye), (tick < 159).then_some([tick.min(119), 1, 0]));
            words.push(cue.word);
            if let Some(call) = o.step() {
                calls.push((words.len(), call));
            }
            if !o.on() {
                break;
            }
        }
        assert_eq!(calls, [(85, Call::Ready), (163, Call::Fight)]);
        let count = |w| words.iter().filter(|&&v| v == w).count();
        assert_eq!([Word::Set(2), Word::Ready, Word::Fight, Word::None].map(count), [75, 64, 4, 20]);
    }
    #[test]
    fn a_versus_match_opens_faster_and_each_set_has_its_shot() {
        let mut o = opening();
        o.begin(Word::Set(1), true);
        let mut seen = vec![];
        while o.on() {
            seen.extend(o.cue().stand.map(|s| s.eye[0]));
            o.step();
        }
        assert_eq!((seen.len(), &seen[..2], &seen[29..33]), (127, &[30, 32][..], &[88, 90, 91, 92][..]));
        o.begin(Word::Sudden, true);
        assert_eq!(o.cue().stand.map(|s| s.eye[1]), Some(0));
        o.end();
        assert!(!o.on());
    }
    #[test]
    fn an_older_pak_opens_without_a_flight() {
        let mut o = Opening::default();
        o.begin(Word::Set(1), false);
        assert_eq!(o.cue(), Cue { word: Word::Set(1), ..Cue::default() });
    }
}
