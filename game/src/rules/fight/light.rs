//! The light on hands and feet in the greatest moves, and the cry that goes with some. Both end when the one who makes
//! them is struck or thrown (0x80097b38 of SLPM-86033).
use super::{Fighter, Noise};

/// How far the light of a flame moves in a tick, along its bone.
pub(super) const DRIFT: f32 = 48.;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Light {
    pub bone: u8,
    pub sprite: u8,
    left: u8,
    pub inward: bool,
}
impl Fighter {
    /// One tick of the lights it has, and those its clip calls for.
    pub(super) fn shine(&mut self) {
        for h in &self.heard {
            match h.noise {
                Noise::Light { bone, sprite, ticks, inward } => self.lights.push(Light { bone, sprite, left: ticks, inward }),
                Noise::Cry(_) => self.cries = true,
                Noise::Hush => self.cries = false,
                _ => {}
            }
        }
        self.lights.retain_mut(|l| {
            l.left = l.left.saturating_sub(1);
            l.left > 0
        });
    }
    pub(super) fn darken(&mut self) {
        self.lights.clear();
        if self.cries {
            self.say(Noise::Hush);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::*;
    use anyhow::{Context, Result};

    #[test]
    #[ignore = "requires OK_TOBAL2_EXPORT"]
    fn a_great_move_shines_until_its_fighter_is_struck() -> Result<()> {
        kumite_sdk::set_handler(|_| Some(vec![]));
        let root = std::path::PathBuf::from(std::env::var_os("OK_TOBAL2_EXPORT").context("disc")?);
        let fight = || Fight::matchup(&root, [0, 5].map(Pick::first));
        let mut f = fight()?;
        f.players[0].begin(1201, State::Strike);
        let mut seen = [0; 2];
        for _ in 0..60 {
            f.step([Pad::default(); 2]);
            for (n, kind) in seen.iter_mut().zip([burst::Kind::Flame(0x37), burst::Kind::Gathers(0x43)]) {
                *n = (*n).max(f.bursts.iter().filter(|b| b.kind == kind).count());
            }
        }
        assert_eq!(seen, [16, 16]);
        let mut f = fight()?;
        f.players[0].begin(1201, State::Strike);
        for _ in 0..10 {
            f.step([Pad::default(); 2]);
        }
        assert_eq!(f.players[0].lights.len(), 1);
        f.players[0].cries = true;
        f.players[0].begin(4, State::Hit);
        assert!(f.players[0].lights.is_empty() && f.players[0].heard.iter().any(|h| h.noise == Noise::Hush));
        Ok(())
    }
    #[test]
    #[ignore = "requires OK_TOBAL2_EXPORT"]
    fn a_cry_goes_on_until_the_script_ends_it() -> Result<()> {
        kumite_sdk::set_handler(|_| Some(vec![]));
        let root = std::path::PathBuf::from(std::env::var_os("OK_TOBAL2_EXPORT").context("disc")?);
        let mut f = Fight::matchup(&root, [0, 5].map(Pick::first))?;
        f.players[1].pos = Vec2::new(4000., 0.);
        f.players[0].begin(1144, State::Strike);
        let mut heard = vec![];
        for tick in 0..90 {
            f.step([Pad::default(); 2]);
            heard.extend(f.players[0].heard.iter().filter(|h| matches!(h.noise, Noise::Cry(_) | Noise::Hush)).map(|h| (tick, h.noise)));
        }
        let [(from, Noise::Cry(180)), (to, Noise::Hush)] = heard[..] else { panic!("{heard:?}") };
        // (from frame 16 to 81, without the 30 for which one who holds the button would charge the spell)
        assert_eq!(to - from, 65 - 30);
        Ok(())
    }
    #[test]
    #[ignore = "requires OK_TOBAL2_EXPORT"]
    fn the_picture_shakes_when_a_throw_ends_the_round() -> Result<()> {
        kumite_sdk::set_handler(|_| Some(vec![]));
        let root = std::path::PathBuf::from(std::env::var_os("OK_TOBAL2_EXPORT").context("disc")?);
        for (hp, shakes) in [(1, 28), (HEALTH, 0)] {
            let mut f = Fight::matchup(&root, [5, 0].map(Pick::first))?;
            f.players[1].hp = hp;
            assert!(f.seize(0, 4160));
            let mut turns = vec![];
            for _ in 0..240 {
                f.step([Pad::default(); 2]);
                turns.extend(Some(f.jolt.turn()).filter(|t| *t != [0.; 2]));
            }
            assert_eq!(turns.len(), shakes);
        }
        Ok(())
    }
}
