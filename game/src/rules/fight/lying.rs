//! One who lies on the ground (0x8002dafc and 0x8003c938 of SLPM-86033): how long, and what it does then. It rolls the way
//! the pad is held, gets up with a strike, springs up, or stays down behind its guard for a while.
use super::*;

/// Entries of a fighter's command block: how it lies on its back and on its face, and after them how it gets up.
const LIES: [usize; 2] = [62, 63];
const UPS: [usize; 2] = [72, 86];
/// Of those: up, up with the other one behind, four rolls, and strikes at the middle and low.
const SIDES: usize = 14;
const BEHIND: usize = 1;
const ROLLS: usize = 2;
const STRIKES: usize = 6;
/// Up at once, from the back and from the face.
const JUMPS: [u16; 2] = [675, 676];
/// Most rolls, and how long it stays down of its own will.
const MOST: u8 = 2;
const STAYS: u16 = 320;
/// The longest one lies after a blow.
const LONGEST: u8 = 192;

#[derive(Clone, Debug, Default)]
pub(super) struct Lying {
    lies: [u16; 2],
    ups: [[u16; SIDES]; 2],
}
impl Lying {
    pub fn read(entry: impl Fn(usize) -> u16, known: impl Fn(&u16) -> bool) -> Self {
        let clip = |i| Some(entry(i)).filter(&known).unwrap_or(0);
        Self { lies: LIES.map(clip), ups: UPS.map(|at| std::array::from_fn(|i| clip(at + i))) }
    }
    /// One who falls has somewhere to lie.
    pub fn falls(&self) -> bool {
        self.lies.iter().all(|&id| id != 0)
    }
    pub fn ids(&self) -> impl Iterator<Item = u16> {
        self.lies.iter().chain(self.ups.iter().flatten()).chain(&JUMPS).copied().filter(|&id| id != 0)
    }
}
/// What a clip says about lying (commands 0x8a, 0x23 and bit 2 of the word at 44).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Rest {
    /// From this frame on its own fighter lies there, for so many ticks.
    pub drops: Option<(usize, u8)>,
    /// How much shorter one lies after this throw, in percent.
    percent: Option<i32>,
}
impl Rest {
    pub fn read<'a>(lines: impl Iterator<Item = &'a [u8]>) -> Self {
        let mut rest = Self::default();
        for line in lines {
            match *line {
                [0x8a, ticks, at, ..] => rest.drops = Some((at.into(), ticks)),
                [0x23, percent, ..] if percent != 0 => rest.percent = rest.percent.or(Some(percent.into())),
                [0x14, 2, ..] => rest.percent = Some(0),
                _ => {}
            }
        }
        rest
    }
    /// How long one lies after a throw that did so much damage (0x80030230).
    pub fn thrown(&self, damage: i32) -> u8 {
        (damage * 17 / 15 * self.percent.unwrap_or(100) / 100).clamp(0, LONGEST.into()) as u8
    }
}
/// How it lies there.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Down {
    face: usize,
    rolls: u8,
    /// It is on the way in a roll.
    moves: bool,
    waited: u16,
}

impl Fighter {
    /// It lies there from now on, for so many ticks. Whether it can.
    pub(super) fn lie(&mut self, face: bool, ticks: u8) -> bool {
        let face = usize::from(face);
        let id = self.library.lying.lies[face];
        if !self.library.clips.contains_key(&id) {
            return false;
        }
        self.begin(id, State::Hit);
        (self.stun, self.taken) = (ticks.clamp(1, LONGEST), 0);
        self.down = Some(Down { face, ..Down::default() });
        true
    }
    /// One tick on the ground.
    pub(super) fn lies(&mut self, p: Pad, sector: usize) {
        let Some(mut down) = self.down else { return };
        if self.stun > 0 {
            // (who hits the pad is up sooner)
            self.stun = self.stun.saturating_sub(if self.presses.shaken(2) { 2 } else { 1 });
            return;
        }
        if down.moves {
            let clip = &self.library.clips[&self.id];
            if self.pose.phase != Phase::Complete && self.frame < clip.frames.len() {
                return;
            }
            down.moves = false;
            down.face = (clip.flags >> 31) as usize;
        }
        // (it gets up at once after the last roll)
        let keys = if down.rolls < MOST { p.buttons } else { 0 };
        let [middle, low, jumps] = [3, 4, hop::JUMP].map(|key| keys & key != 0);
        if keys & 8 != 0 && !jumps && down.waited < STAYS {
            down.waited += 1;
            if !self.library.lying.lies.contains(&self.id) {
                self.begin(self.library.lying.lies[down.face], State::Hit);
            }
            self.down = Some(down);
            return;
        }
        let library = self.library.clone();
        let ups = &library.lying.ups[down.face];
        let known = |id: u16| library.clips.contains_key(&id).then_some(id);
        // (the disc counts the sides ahead, behind, and the two others)
        let side = match sector {
            0 => 0,
            1 => 2,
            2 => 3,
            _ => 1,
        };
        if (middle || low)
            && let Some(id) = known(ups[STRIKES + side + if low { 4 } else { 0 }])
        {
            self.begin(id, State::Strike);
            return;
        }
        // (a roll can leave it looking away from the other one, but the pad's ways do not turn with it)
        let turned = self.face.angle_to(self.aim) * 4. / std::f32::consts::PI;
        let way = eighth(self.history.held()).filter(|_| down.rolls < MOST).map(|way| ((way as f32 - turned + 1.) / 2.).floor().rem_euclid(4.) as usize);
        // (ahead, to one side, back and to the other one)
        if let Some(id) = way.and_then(|way| known(ups[ROLLS + [[0, 2, 1, 3], [0, 3, 1, 2]][down.face][way]])) {
            self.begin(id, State::Hit);
            self.down = Some(Down { rolls: down.rolls + 1, moves: true, waited: 0, ..down });
            return;
        }
        let id = jumps.then(|| known(JUMPS[down.face])).flatten();
        match id.or_else(|| known(ups[if side == 1 { BEHIND } else { 0 }])).or_else(|| known(ups[0])) {
            Some(id) => self.begin(id, State::Rise),
            None => {
                self.down = None;
                self.state = State::Idle;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fight(slots: [usize; 2]) -> Result<Fight> {
        kumite_sdk::set_handler(|_| Some(vec![]));
        let root = std::path::PathBuf::from(std::env::var_os("OK_TOBAL2_EXPORT").context("OK_TOBAL2_EXPORT")?);
        let mut f = Fight::matchup(&root, slots.map(Pick::first))?;
        let b = &mut f.players[0];
        (b.pos, b.face, b.aim) = (Vec2::ZERO, Vec2::X, Vec2::X);
        Ok(f)
    }
    /// It lies for ten ticks and then has the pad held like this. The clips it takes, and it at the end.
    fn after(face: bool, pad: Pad, ticks: usize) -> Result<(Vec<u16>, Fighter)> {
        let mut f = fight([0, 1])?;
        let b = &mut f.players[0];
        assert!(b.lie(face, 10));
        let mut clips = vec![b.id];
        for _ in 0..ticks {
            b.advance(pad, Vec2::X * 9000.);
            if b.state == State::Rise {
                break;
            }
            if clips.last() != Some(&b.id) {
                clips.push(b.id);
            }
        }
        Ok((clips, b.clone()))
    }
    #[test]
    fn a_script_says_who_lies_and_how_long() {
        let read = |lines: &[&[u8]]| Rest::read(lines.iter().copied());
        assert_eq!(read(&[&[0x8a, 20, 0x50, 0]]).drops, Some((80, 20)));
        assert_eq!([read(&[]), read(&[&[0x23, 50, 0, 0]]), read(&[&[0x14, 2, 0, 0]])].map(|r| r.thrown(30)), [34, 17, 0]);
    }
    #[test]
    #[ignore = "requires OK_TOBAL2_EXPORT"]
    fn one_who_lies_gets_up_as_the_pad_says() -> Result<()> {
        let none = Pad::default();
        assert_eq!([false, true].map(|face| after(face, none, 40).map(|a| a.1.id).unwrap_or(0)), [34, 35]);
        for (button, faces) in [(hop::JUMP, [675, 676]), (1, [79, 81]), (4, [611, 613])] {
            for (face, id) in [false, true].into_iter().zip(faces) {
                assert_eq!(after(face, Pad { buttons: button, ..none }, 13)?.1.id, id);
            }
        }
        // (guard keeps it there, but not for ever)
        assert_eq!(after(false, Pad { buttons: 8, ..none }, 320)?.0, [2]);
        assert_eq!(after(false, Pad { buttons: 8, ..none }, 345)?.1.id, 34);
        Ok(())
    }
    #[test]
    #[ignore = "requires OK_TOBAL2_EXPORT"]
    fn it_rolls_twice_the_way_the_pad_is_held() -> Result<()> {
        for face in [false, true] {
            // (the pad's right is ahead for one on the left)
            for (pad, way) in [
                (Pad { right: true, ..Pad::default() }, Vec2::X),
                (Pad { left: true, ..Pad::default() }, Vec2::NEG_X),
                (Pad { up: true, ..Pad::default() }, Vec2::NEG_Y),
                (Pad { down: true, ..Pad::default() }, Vec2::Y),
            ] {
                let (clips, b) = after(face, pad, 250)?;
                assert!(b.pos.dot(way) > 700. && b.pos.dot(way) > 2. * b.pos.dot(way.perp()).abs(), "{face} {way} {} {clips:?}", b.pos);
                assert!(b.pos.length() > 1400., "{} {clips:?}", b.pos);
            }
        }
        Ok(())
    }
    #[test]
    #[ignore = "requires OK_TOBAL2_EXPORT"]
    fn a_slam_ends_on_the_ground() -> Result<()> {
        let mut f = fight([5, 1])?;
        let b = &mut f.players[0];
        assert!(b.library.clips.contains_key(&4098), "{:?}", b.library.clips.iter().filter(|c| c.1.rest.drops.is_some()).map(|c| c.0).collect::<Vec<_>>());
        b.begin(4098, State::Strike);
        let mut clips = vec![];
        for _ in 0..200 {
            b.advance(Pad::default(), Vec2::X * 3000.);
            if clips.last() != Some(&b.id) {
                clips.push(b.id);
            }
        }
        assert_eq!(clips[..2], [4098, 1]);
        assert!([35, 76].contains(&clips[2]), "{clips:?}");
        Ok(())
    }
}
