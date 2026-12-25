//! The camera of a fight. It stays beside both fighters, and turns with them only when they went around far enough
//! (0x8005de68 of SLPM-86033).
use super::super::quest::eye::{between, facing, heading, ROUND};
use glam::{Vec2, Vec3};

/// How high above the ring it is.
pub const HEIGHT: f32 = 1331.;
/// How far from the fighters a round begins, and how near it comes.
pub const AWAY: i32 = 4096;
const NEAREST: i32 = 3072;
/// It goes so much of its way in a tick, of 4096: straight, and in a large and a small turn.
const PACE: i32 = 256;
const TURNS: [i32; 2] = [PACE / 2, PACE / 4];
/// Smaller turns of the fighters it does not follow, and from the second on it is a large one.
const TURNED: [i32; 2] = [205, 410];
/// A turn goes on for so long, however small it became.
const LASTS: u8 = 128;
/// It does not follow a smaller change of the distance.
const LOOSE: i32 = 512;
/// Room between a fighter and the edge of the picture.
const ROOM: f32 = 1024.;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Eye {
    /// What it looks at, on the ground.
    target: [i32; 2],
    yaw: i32,
    away: i32,
    turns: u8,
}
impl Default for Eye {
    fn default() -> Self {
        Self { target: [0; 2], yaw: 0, away: AWAY, turns: 0 }
    }
}
/// So much of the way to somewhere else, rounded down.
fn part(way: i32, pace: i32) -> i32 {
    (way * pace) >> 12
}
/// How far away both would be in the picture with some room around (0x8005dc0c), from where they are seen.
fn wanted(middles: [Vec3; 2]) -> i32 {
    // Half of the picture is 256 wide and 240 high, 512 ahead. The original takes these for the angle to its edge.
    let sides = [(256., 256_f32), (240., 238.)].map(|(half, angle)| (Vec2::new(512., -half).normalize(), (angle * std::f32::consts::TAU / ROUND as f32).sin()));
    let mut most = (f32::NEG_INFINITY, 0.);
    for p in middles {
        for (across, (side, sine)) in [p.x, p.y].into_iter().zip(sides) {
            let out = side.dot(Vec2::new(across.abs(), p.z));
            if out > most.0 {
                most = (out, p.z + (out + ROOM) / sine);
            }
        }
    }
    (most.1 as i32).max(NEAREST)
}
/// Go back from what is looked at until both fighters are in the picture (0x8005bad4). They are measured as the camera
/// saw them a tick ago, from one point to another.
pub fn back_off([eye, target]: [Vec3; 2], [from, to]: [Vec3; 2], middles: [Vec3; 2]) -> Vec3 {
    let (Some(way), Some(ahead)) = ((target - eye).try_normalize(), (to - from).try_normalize()) else { return eye };
    let right = ahead.cross(Vec3::Y).normalize_or(Vec3::X);
    let up = right.cross(ahead);
    let seen = middles.map(|p| p - from).map(|d| Vec3::new(d.dot(right), d.dot(up) * 1.25, d.dot(ahead)));
    target - way * eye.distance(target).max(wanted(seen) as f32)
}
impl Eye {
    /// Its right side on the ground.
    pub fn right(&self) -> Vec2 {
        facing(self.yaw).perp()
    }
    pub fn at(&self) -> Vec3 {
        let [x, z] = self.target.map(|v| v as f32);
        let back = facing(self.yaw) * -self.away as f32;
        Vec3::new(x + back.x, HEIGHT, z + back.y)
    }
    /// A point as it sees it: to the right, up, and ahead.
    fn sees(&self, p: Vec3) -> Vec3 {
        let d = p - self.at();
        let ground = Vec2::new(d.x, d.z);
        Vec3::new(ground.dot(self.right()), d.y * 1.25, ground.dot(facing(self.yaw)))
    }
    /// One tick. Where the fighters stand, and where the middles of their bodies are.
    pub fn follow(&mut self, stands: [Vec2; 2], middles: [Vec3; 2]) {
        let seen = middles.map(|p| self.sees(p.with_y(p.y.max(0.))));
        let left = usize::from(seen[1].x < seen[0].x);
        let across = stands[1 - left] - stands[left];
        let turn = if across == Vec2::ZERO { 0 } else { between(self.yaw, heading(-across.perp())) };
        let wanted = wanted(seen);
        let to = ((stands[0] + stands[1]) / 2.).to_array();
        for (at, to) in self.target.iter_mut().zip(to) {
            *at += part(to as i32 - *at, PACE);
        }
        self.turns = self.turns.saturating_sub(1);
        if turn.abs() >= TURNED[0] || self.turns > 0 {
            let pace = TURNS[usize::from(turn.abs() < TURNED[1])];
            self.yaw = (self.yaw + part(turn, pace)).rem_euclid(ROUND);
            if self.turns == 0 {
                self.turns = LASTS;
            }
        }
        if (wanted - self.away).abs() > LOOSE {
            self.away += part(wanted - self.away, PACE);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn follow(eye: &mut Eye, stands: [Vec2; 2], ticks: usize) {
        let middles = stands.map(|p| Vec3::new(p.x, 1000., p.y));
        (0..ticks).for_each(|_| eye.follow(stands, middles));
    }
    #[test]
    fn a_shot_goes_back_for_both() {
        let target = Vec3::new(0., 1000., 0.);
        let eye = Vec3::new(0., 1000., 5000.);
        let pair = |half: f32| [Vec3::new(-half, 1000., 0.), Vec3::new(half, 1000., 0.)];
        assert_eq!(back_off([eye, target], [eye, target], pair(300.)), eye);
        // Wherever it begins, it comes to rest at one distance.
        let rest = [5000., 12000.].map(|z| {
            let shot = [eye, target];
            (0..60).fold(Vec3::new(0., 1000., z), |last, _| back_off(shot, [last, target], pair(4000.)))
        });
        assert!(rest[0].z > 8000. && rest[0].distance(rest[1]) < 4., "{rest:?}");
        assert_eq!(back_off([target; 2], [eye, target], pair(1.)), target);
    }
    #[test]
    fn it_does_not_move_for_small_steps() {
        let mut eye = Eye::default();
        assert_eq!((eye.at(), eye.right()), (Vec3::new(0., HEIGHT, 4096.), Vec2::X));
        follow(&mut eye, [Vec2::new(-1024., 0.), Vec2::new(1024., 0.)], 100);
        assert_eq!(eye, Eye::default());
        // 17 degrees around each other are not enough for a turn, and 19 are.
        let around = |degrees: f32| [-1., 1.].map(|side| Vec2::from_angle(degrees.to_radians()) * 1024. * side);
        follow(&mut eye, around(17.), 200);
        assert_eq!(eye.yaw, 0);
        follow(&mut eye, around(19.), 1);
        assert_eq!((eye.yaw, eye.turns), (ROUND - 4, LASTS));
        follow(&mut eye, around(19.), 400);
        assert!(between(eye.yaw, ROUND - 216).abs() < TURNED[0]);
    }
    #[test]
    fn it_follows_who_goes_away_and_keeps_both_in_the_picture() {
        let mut eye = Eye::default();
        let stands = [Vec2::new(-5000., 700.), Vec2::new(6000., 700.)];
        follow(&mut eye, stands, 300);
        assert!((eye.target[0] - 500).abs() <= 16 && (eye.target[1] - 700).abs() <= 16, "{:?}", eye.target);
        for p in stands {
            let p = eye.sees(Vec3::new(p.x, 1000., p.y));
            assert!(p.x.abs() / p.z < 0.5, "{p}");
        }
        follow(&mut eye, [Vec2::new(-100., 0.), Vec2::new(100., 0.)], 300);
        assert!((NEAREST..AWAY).contains(&eye.away), "{}", eye.away);
        // Whoever jumps over the other does not turn the picture.
        let yaw = eye.yaw;
        follow(&mut eye, [Vec2::new(1000., 0.), Vec2::new(-1000., 0.)], 300);
        assert_eq!(eye.yaw, yaw);
    }
}
