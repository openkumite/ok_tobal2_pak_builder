//! The camera of a Quest. It stays behind the hero, and what the pad says is seen from there (0x8005d37c).
use glam::{Vec2, Vec3};
use ok_tobal2_converter::quest::Scene;

/// A whole turn.
pub const ROUND: i32 = 4096;
/// It jumps to its place for so long after it was set up (0x8005dac4).
const JUMPS: u8 = 4;
/// What moves it less than this it does not follow, so that the breath of the hero does not shake it.
const STILL: i32 = 41615;
/// Further than this it does not follow, but begins anew.
const FAR: f32 = 12288.;

/// An angle to where a body looks: 0 is -z, and a quarter is -x.
pub fn heading(face: Vec2) -> i32 {
    if face == Vec2::ZERO {
        return 0;
    }
    ((-face.x).atan2(-face.y) * ROUND as f32 / std::f32::consts::TAU).round() as i32 & (ROUND - 1)
}
pub fn facing(heading: i32) -> Vec2 {
    let (sin, cos) = (heading as f32 * std::f32::consts::TAU / ROUND as f32).sin_cos();
    Vec2::new(-sin, -cos)
}
/// The shorter way around from one angle to another.
pub fn between(from: i32, to: i32) -> i32 {
    (to - from + ROUND / 2).rem_euclid(ROUND) - ROUND / 2
}

/// Where it stands: how far behind and above the hero, and how far down it looks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stand {
    pub behind: i32,
    pub above: i32,
    pub down: i32,
}
/// Over the heads of all, in the open and in houses (0x8005d818, 0x8005d900).
pub const HIGH: Stand = Stand { behind: 4915, above: 7800, down: 551 };
/// In a dungeon, whose walls are too high for that (0x8005d9e4).
pub const LOW: Stand = Stand { behind: 6041, above: 1228, down: 0 };
impl Stand {
    pub fn of(scene: &Scene) -> Self {
        if scene.header.get(4) == Some(&2) {
            LOW
        } else {
            HIGH
        }
    }
}
impl Default for Stand {
    fn default() -> Self {
        HIGH
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Eye {
    pub at: Vec3,
    /// Its own heading.
    pub yaw: i32,
    pub stand: Stand,
    goal: [i32; 3],
    followed: u8,
    of: usize,
}
impl Eye {
    /// Begin anew in the next tick.
    pub fn reset(&mut self) {
        self.followed = 0;
    }
    /// One tick. `of` is the map, and `hero` the ground below the hero.
    pub fn follow(&mut self, of: usize, stand: Stand, hero: [i32; 3], heading: i32) {
        let back = -facing(heading) * stand.behind as f32;
        let goal = [hero[0] + back.x as i32, hero[1] + stand.above, hero[2] + back.y as i32];
        let moved: i64 = goal.iter().zip(self.goal).map(|(a, b)| i64::from(a - b).pow(2)).sum();
        let vector = |p: [i32; 3]| Vec3::from_array(p.map(|v| v as f32));
        if self.of != of || self.stand != stand || self.at.distance(vector(goal)) > FAR {
            (self.of, self.stand, self.followed) = (of, stand, 0);
        }
        if self.followed == 0 || moved > i64::from(STILL) {
            self.goal = goal;
        }
        if self.followed < JUMPS {
            self.followed += 1;
            (self.at, self.yaw) = (vector(self.goal), heading & (ROUND - 1));
            return;
        }
        self.at += (vector(self.goal) - self.at) / 8.;
        // (rounded down, but never stuck a little to the one side)
        let turn = between(self.yaw, heading);
        self.yaw = (self.yaw + if turn.abs() < 8 { turn.signum() } else { turn / 8 }).rem_euclid(ROUND);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_heading_is_where_the_body_looks() {
        for (face, angle) in [(Vec2::NEG_Y, 0), (Vec2::NEG_X, 1024), (Vec2::Y, 2048), (Vec2::X, 3072)] {
            assert_eq!(heading(face), angle);
            assert!(facing(angle).distance(face) < 1e-3);
        }
        for angle in 0..ROUND {
            assert_eq!(heading((facing(angle) * 4096.).round()), angle);
        }
        assert_eq!((between(4000, 100), between(100, 4000), between(5, 5)), (196, -196, 0));
    }
    #[test]
    fn it_comes_behind_the_hero_and_stays_there() {
        let mut eye = Eye::default();
        let hero = [5000, 0, 9000];
        eye.follow(3, LOW, hero, 0);
        assert_eq!((eye.at, eye.yaw), (Vec3::new(5000., 1228., 9000. + 6041.), 0));
        for _ in 0..JUMPS {
            eye.follow(3, LOW, hero, 0);
        }
        // An eighth of the way in the first tick of a turn, and nearly all in 60.
        eye.follow(3, LOW, hero, 1024);
        assert_eq!(eye.yaw, 128);
        for _ in 0..60 {
            eye.follow(3, LOW, hero, 1024);
        }
        assert_eq!(eye.yaw, 1024);
        assert!(eye.at.distance(Vec3::new(5000. + 6041., 1228., 9000.)) < 10.);
        // On another map it is there at once.
        eye.follow(4, HIGH, [0; 3], 2048);
        assert_eq!((eye.at, eye.yaw), (Vec3::new(0., 7800., -4915.), 2048));
    }
}
