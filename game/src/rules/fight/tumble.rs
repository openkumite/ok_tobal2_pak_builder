//! One who falls and presses guard and the middle attack before it meets the ground does not lie there: it springs up
//! at once, the sooner the later it pressed (commands 0x9d and 0x2d, 0x8002ea78, 0x80030b30 of SLPM-86033).
use super::*;

/// Ticks between two tries.
const PAUSE: u16 = 16;
/// So many ticks before the ground, one who falls on its head rolls on instead.
const CLOSE: usize = 10;
const ROLLS: [u16; 2] = [556, 685];
/// Later than this it does not wait at all.
const PROMPT: usize = 7;
/// So many frames before the ground a clip lets one press that has no flight of its own.
const NEAR: usize = 20;

/// Out of a fall, from this frame on, once the body is so low.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tumble {
    from: usize,
    id: u16,
    height: i32,
}
/// In the air the pad moves it: how fast at most, and how much faster in a tick.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Drive {
    top: i32,
    gain: i32,
}
#[derive(Clone, Debug, Default)]
pub struct Tumbles {
    all: Vec<Tumble>,
    drive: Option<Drive>,
}
impl Tumbles {
    pub fn read<'a>(lines: impl Iterator<Item = &'a [u8]>) -> Self {
        let mut found = Self::default();
        for line in lines {
            match *line {
                [0x9d, _, from, _, lo, hi, _, _, a, b, c, d, ..] => found.all.push(Tumble { from: from.into(), id: u16::from_le_bytes([lo, hi]), height: i32::from_le_bytes([a, b, c, d]) }),
                [0x2d, _, _, _, a, b, c, d, e, f, g, h, ..] => found.drive = Some(Drive { top: i32::from_le_bytes([a, b, c, d]), gain: i32::from_le_bytes([e, f, g, h]) }),
                _ => {}
            }
        }
        found
    }
    /// The pad moves its fighter in the air.
    pub fn moves(&self) -> bool {
        self.drive.is_some()
    }
    /// The clips it can lead to.
    pub fn clips(&self) -> impl Iterator<Item = u16> {
        self.all.iter().flat_map(|t| [Some(t.id), (t.id == ROLLS[0]).then_some(ROLLS[1])]).flatten()
    }
}
/// What was pressed in time: the clip that follows, the ticks it has to wait after it, and how low the body gets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tuck {
    id: u16,
    waits: usize,
    height: i32,
}

impl Fighter {
    /// The way out of this fall, and the ticks until it meets the ground.
    fn way_out(&self) -> Option<(Tumble, usize)> {
        let clip = &self.library.clips[&self.id];
        // (a few throws let their victim do it too, 0x8002eec0)
        let lands = match self.state {
            State::Hit => clip.lands?.0,
            State::Paired => clip.pair?.lands,
            _ => return None,
        };
        if self.hp <= 0 || self.dazed() || self.tuck.is_some() {
            return None;
        }
        let out = *clip.tumbles.all.iter().rev().find(|t| t.from <= self.frame && self.library.clips.contains_key(&t.id))?;
        let left = lands.checked_sub(self.frame).filter(|&left| left > 0)?;
        match (self.air, clip.arc) {
            (Some((y, v)), Some(arc)) => Some((out, Self::airtime(y - arc.height, v).round() as usize)),
            _ => (left < NEAR).then_some((out, left)),
        }
    }
    /// The ticks left, for one who can press now.
    pub(super) fn due(&self) -> Option<usize> {
        self.way_out().map(|w| w.1)
    }
    /// It takes a press of now.
    pub(super) fn tucks(&mut self) {
        if self.presses.both(PAUSE)
            && let Some((out, left)) = self.way_out()
        {
            let id = if out.id == ROLLS[0] && left < CLOSE && self.library.clips.contains_key(&ROLLS[1]) { ROLLS[1] } else { out.id };
            self.tuck = Some(Tuck { id, waits: if left < PROMPT { 0 } else { left }, height: out.height });
        }
    }
    /// It springs up now.
    pub(super) fn springs_up(&mut self, tuck: Tuck) {
        self.begin(tuck.id, State::Rise);
        (self.springs, self.up, self.taken, self.stun) = (Some(tuck.waits), 1., 0, 0);
    }
    /// One tick of a fall. Whether it springs up now.
    pub(super) fn tumbles(&mut self) -> bool {
        self.tucks();
        let Some(tuck) = self.tuck.filter(|_| self.state == State::Hit) else {
            self.tuck = None;
            return false;
        };
        let clip = &self.library.clips[&self.id];
        let meets = match self.air {
            Some((y, v)) => v <= 0. && y < tuck.height as f32,
            None => clip.lands.is_some_and(|(at, _)| self.frame + 1 >= at),
        };
        if meets {
            self.springs_up(tuck);
        }
        meets
    }
    /// It gets up again out of a fall that it broke: whether it is done. The rest of its wait passes once the clip lets go.
    pub(super) fn sprung(&mut self) -> bool {
        let clip = &self.library.clips[&self.id];
        let free = clip.frames.iter().position(|p| p.phase == Phase::Complete).unwrap_or(clip.frames.len());
        match &mut self.springs {
            Some(waits) if self.frame >= free => {
                let done = *waits == 0;
                *waits = waits.saturating_sub(1);
                done
            }
            _ => false,
        }
    }
    /// It may guard while it springs up, but one who pressed early not to the end.
    pub(super) fn covers(&self) -> bool {
        let left = self.library.clips[&self.id].frames.len().saturating_sub(self.frame);
        self.state == State::Rise && self.springs.is_some_and(|waits| left >= 3 * waits)
    }
    /// The pad moves it in the air. Whether it is there.
    pub(super) fn drives(&mut self) -> bool {
        let clip = &self.library.clips[&self.id];
        let flies = matches!(self.state, State::Rise | State::Strike) && clip.arc.is_some_and(|a| (a.leaves..a.lands).contains(&self.frame));
        let Some(drive) = clip.tumbles.drive.filter(|_| flies) else { return false };
        if let Some(way) = eighth(self.history.held()) {
            let slide = self.slide + Vec2::from_angle(-(way as f32) * std::f32::consts::FRAC_PI_4).rotate(self.front()) * drive.gain as f32;
            if slide.length() <= drive.top as f32 {
                self.slide = slide;
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOTH: Pad = Pad { up: false, down: false, left: false, right: false, buttons: 9, start: false };
    fn falls(clip: u16) -> Result<Fight> {
        kumite_sdk::set_handler(|_| Some(vec![]));
        let root = std::path::PathBuf::from(std::env::var_os("OK_TOBAL2_EXPORT").context("OK_TOBAL2_EXPORT")?);
        let mut f = Fight::matchup(&root, [0, 1].map(Pick::first))?;
        let b = &mut f.players[1];
        (b.pos, b.up) = (Vec2::X * 2000., 1.);
        b.begin(clip, State::Hit);
        b.stun = 60;
        Ok(f)
    }
    /// Falls, presses so many ticks before the ground, and tells how long it takes until it stands.
    fn stands_after(clip: u16, press: Option<usize>, then: Pad) -> Result<(Vec<u16>, usize, Fighter)> {
        let mut f = falls(clip)?;
        let b = &mut f.players[1];
        let mut clips = vec![];
        for tick in 0..400 {
            let pad = if b.state == State::Rise {
                then
            } else if press.is_some() && b.due() == press {
                BOTH
            } else {
                Pad::default()
            };
            b.advance(pad, Vec2::ZERO);
            if clips.last() != Some(&b.id) {
                clips.push(b.id);
            }
            if b.state == State::Idle {
                return Ok((clips, tick, b.clone()));
            }
        }
        anyhow::bail!("it lies there: {clips:?}")
    }
    #[test]
    #[ignore = "requires OK_TOBAL2_EXPORT"]
    fn a_press_before_the_ground_breaks_a_fall() -> Result<()> {
        let (lies, long, _) = stands_after(4, None, Pad::default())?;
        assert!(!lies.contains(&555));
        let (late, soon, _) = stands_after(4, Some(5), Pad::default())?;
        assert_eq!(late[..2], [4, 555]);
        // (one who presses earlier waits longer)
        let (_, early, _) = stands_after(4, Some(12), Pad::default())?;
        assert!(soon < early && early < long, "{soon} {early} {long}");
        assert_eq!(early - soon, 12);
        Ok(())
    }
    #[test]
    #[ignore = "requires OK_TOBAL2_EXPORT"]
    fn one_can_spring_up_out_of_some_throws() -> Result<()> {
        // Two of Ill's, who hold for so long.
        let root = std::path::PathBuf::from(std::env::var_os("OK_TOBAL2_EXPORT").context("OK_TOBAL2_EXPORT")?);
        for (throw, press, end) in [(4730, true, 555), (4732, true, 557), (4730, false, 0)] {
            let mut f = Fight::matchup(&root, [6, 0].map(Pick::first))?;
            f.training = false;
            assert!(f.players[0].library.clips.contains_key(&throw), "no {throw}");
            assert!(f.seize(0, throw));
            let mut clips = vec![];
            for _ in 0..150 {
                let pad = if press && f.players[1].due() == Some(3) { BOTH } else { Pad::default() };
                f.step([Pad::default(), pad]);
                if clips.last() != Some(&f.players[1].id) {
                    clips.push(f.players[1].id);
                }
            }
            assert!(f.players[1].hp < HEALTH && f.pair.is_none(), "{clips:?}");
            assert_eq!(clips.contains(&end), press, "{clips:?}");
        }
        Ok(())
    }
    #[test]
    #[ignore = "requires OK_TOBAL2_EXPORT"]
    fn the_pad_moves_it_in_the_air_and_the_dazed_lie() -> Result<()> {
        let (_, _, still) = stands_after(4, Some(5), Pad::default())?;
        let (_, _, moved) = stands_after(4, Some(5), Pad { right: true, ..Pad::default() })?;
        assert!(still.pos.distance(moved.pos) > 200., "{} {}", still.pos, moved.pos);
        let mut f = falls(4)?;
        f.players[1].hp = 0;
        assert_eq!(f.players[1].due(), None);
        Ok(())
    }
    #[test]
    fn a_script_names_the_ways_out() {
        let lines: [&[u8]; 2] = [&[0x9d, 0, 15, 0x40, 0x2c, 2, 0, 0, 0xcc, 0, 0, 0], &[0x2d, 0, 0, 0, 0x70, 0, 0, 0, 0x14, 0, 0, 0]];
        let all = Tumbles::read(lines.into_iter());
        assert_eq!(all.all, [Tumble { from: 15, id: 556, height: 204 }]);
        assert_eq!(all.drive, Some(Drive { top: 112, gain: 20 }));
        assert_eq!(all.clips().collect::<Vec<_>>(), [556, 685]);
    }
}
