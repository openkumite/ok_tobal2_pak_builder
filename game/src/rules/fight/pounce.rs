//! Throws that need no grab: two taps ahead, then guard and the middle attack. Which one it is goes by how the other one
//! stands or lies (0x8003a670 and 0x80037d2c of SLPM-86033). Few fighters have any.
use super::{Fighter, State};
use std::ops::RangeInclusive;

/// Their entries: for one in the air, and two times (the second for one who is dazed) four for one who stands and eight
/// for one who lies.
pub(super) const ENTRIES: RangeInclusive<usize> = 344..=368;
const AIR: usize = 344;
const STANDING: usize = 345;
const LYING: usize = 349;
const DAZED: usize = 12;
/// Flags of a clip.
const DOWN: u32 = 0x1000_0000;
const JUMPS: u32 = 0x4010;
const BUSY: u32 = 0x18_b810;
const HIT: u32 = 0x1_0001;
/// One who was struck can be thrown so many ticks after that.
const CALM: u16 = 8;
/// How far away each may be, and how far their fronts may be off, of 4096.
const FAR: [f32; 3] = [716., 1433., 1945.];
const HEIGHT: f32 = 1536.;
const OFF: i32 = 455;

/// Where the front of one is, seen from the other one's: the same way, on two sides, or against it.
fn quarter(units: i32) -> Option<usize> {
    [0, -1024, 1024, 2048].iter().position(|at| (units - at + OFF) & 4095 < 2 * OFF)
}
impl Fighter {
    /// Count the ticks since it was struck.
    pub(super) fn calms(&mut self) {
        let struck = self.state == State::Hit && self.library.clips[&self.id].flags & HIT == HIT;
        self.calm = if struck { 0 } else { self.calm.saturating_add(1) };
    }
    /// The entry for the other one, as it is now.
    fn pounce(&self, other: &Self) -> Option<usize> {
        let gap = other.pos - self.pos;
        let clip = &other.library.clips[&other.id];
        if other.hp <= 0 || other.calm < CALM || other.state == State::Paired {
            return None;
        }
        let lies = other.fallen() == Some(true) || clip.flags & DOWN != 0;
        if clip.flags & BUSY != 0 && !lies {
            let up = other.pose.points[0].y - self.pose.points[0].y;
            return (clip.flags & JUMPS == JUMPS && up > 0. && up < HEIGHT && gap.length() < FAR[0]).then_some(AIR);
        }
        if self.sector(gap.normalize_or(self.face)) != 0 || (clip.lands.is_some() && !lies) || clip.flags & BUSY != 0 {
            return None;
        }
        let way = quarter((-other.front().angle_to(self.front()) * 4096. / std::f32::consts::TAU).round() as i32)?;
        let dazed = if other.dazed() { DAZED } else { 0 };
        if !lies {
            let behind = match way {
                3 => 0,
                0 => 1,
                _ => return None,
            };
            let low = 2 * usize::from(other.stoops());
            return (gap.length() < FAR[1]).then_some(STANDING + dazed + low + behind);
        }
        // (on its back, or on its face)
        let down = clip.lands.map_or(clip.flags >> 31 != 0, |(_, face)| face);
        let at = match (way, down) {
            (3, false) => 0,
            (0, false) => 1,
            (0, true) => 2,
            (3, true) => 3,
            (side, down) => 3 + side + 2 * usize::from(down),
        };
        (gap.length() < FAR[2]).then_some(LYING + dazed + at)
    }
    /// The throw for the other one now, if there is one and it can be played.
    pub(super) fn prey(&self, other: &Self) -> Option<u16> {
        let id = *self.library.wrestling.get(&self.pounce(other)?)?;
        let mate = self.library.clips.get(&id)?.pair?.mate;
        other.library.clips.contains_key(&mate).then_some(id)
    }
}

#[cfg(test)]
mod tests {
    use super::super::*;
    use super::*;
    use anyhow::{Context, Result};

    #[test]
    fn a_front_is_in_one_of_four_ways() {
        assert_eq!([0, 454, -455, -1024, 1024, 2048, -2048, 500].map(quarter), [Some(0), Some(0), Some(0), Some(1), Some(2), Some(3), Some(3), None]);
    }
    fn fight(slots: [usize; 2], gap: f32) -> Result<Fight> {
        kumite_sdk::set_handler(|_| Some(vec![]));
        let root = std::path::PathBuf::from(std::env::var_os("OK_TOBAL2_EXPORT").context("disc")?);
        let mut f = Fight::matchup(&root, slots.map(Pick::first))?;
        (f.players[0].pos, f.players[1].pos) = (Vec2::new(-gap / 2., 0.), Vec2::new(gap / 2., 0.));
        for _ in 0..30 {
            f.step([Pad::default(); 2]);
        }
        Ok(f)
    }
    /// Two taps ahead, then both buttons. The first clip after that, and whether they hold each other.
    fn call(f: &mut Fight) -> (u16, bool) {
        let ahead = Pad { right: true, ..Pad::default() };
        for pad in [ahead, Pad::default(), ahead, Pad { buttons: 9, ..ahead }] {
            f.step([pad, Pad::default()]);
        }
        (f.players[0].id, f.held())
    }
    #[test]
    #[ignore = "requires OK_TOBAL2_EXPORT"]
    fn mary_throws_one_who_lies() -> Result<()> {
        // On its back with the feet to her, on its face with the head to her, and the two others with a turned body.
        for (fall, turned, entry) in [(4, false, 349), (135, false, 352), (4, true, 350), (135, true, 351)] {
            let mut f = fight([5, 0], 900.)?;
            f.players[1].begin(fall, State::Hit);
            f.players[1].stun = 90;
            for _ in 0..45 {
                f.step([Pad::default(); 2]);
            }
            f.players[1].pos = f.players[0].pos + Vec2::new(900., 0.);
            f.players[1].face = Vec2::new(if turned { 1. } else { -1. }, 0.);
            let want = f.players[0].library.wrestling[&entry];
            assert_eq!(call(&mut f), (want, true), "{fall} {turned}");
        }
        Ok(())
    }
    #[test]
    #[ignore = "requires OK_TOBAL2_EXPORT"]
    fn some_throw_one_who_stands_wrong() -> Result<()> {
        // Epon throws one who crouches (347), and Mary one who looks away (346). Chuji has none of these.
        let mut f = fight([1, 0], 900.)?;
        let low = Pad { down: true, buttons: 8, ..Pad::default() };
        for _ in 0..20 {
            f.step([Pad::default(), low]);
        }
        assert_eq!(f.players[0].prey(&f.players[1]), Some(2159));
        let mut f = fight([5, 0], 900.)?;
        assert_eq!(f.players[0].prey(&f.players[1]), None);
        f.players[1].face = Vec2::X;
        assert_eq!(f.players[0].prey(&f.players[1]), Some(4301));
        let mut f = fight([0, 5], 900.)?;
        assert!(!call(&mut f).1);
        Ok(())
    }
}
