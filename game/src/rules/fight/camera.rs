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
/// How far ahead of another camera it finds what to look at.
const TAKEN: f32 = 2560.;
/// Room between a fighter and the edge of the picture.
const ROOM: f32 = 1024.;

/// How far it looks down and aside in each tick once one is thrown to the ground and out (0x800cae38).
const JOLT: [[i32; 2]; 28] = [
    [50, 0],
    [-50, 0],
    [23, -10],
    [15, 10],
    [1, 0],
    [-15, 8],
    [-23, 0],
    [-15, 0],
    [-1, -6],
    [15, 0],
    [20, 0],
    [12, 0],
    [1, 0],
    [-12, 0],
    [-20, 4],
    [-12, 0],
    [-1, 0],
    [12, 0],
    [13, 0],
    [8, 0],
    [1, 0],
    [-8, 0],
    [-13, 0],
    [-8, 0],
    [-1, 0],
    [8, 0],
    [10, 0],
    [7, 0],
];
/// The ticks since it began to shake.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Jolt(Option<usize>);
impl Jolt {
    pub(super) fn go_on(&mut self, again: bool) {
        self.0 = if again { Some(0) } else { self.0.map(|t| t + 1).filter(|&t| t < JOLT.len()) };
    }
    /// How far down and aside it makes a camera look.
    pub fn turn(self) -> [f32; 2] {
        self.0.map_or([0.; 2], |t| JOLT[t].map(|v| v as f32 * std::f32::consts::TAU / ROUND as f32))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Eye {
    /// What it looks at, on the ground.
    target: [i32; 2],
    yaw: i32,
    away: i32,
    turns: u8,
    /// How high above the ring what it looks at is, and how far down it looks. Only after a throw it takes these back
    /// to [`HEIGHT`] and nothing.
    up: i32,
    dip: i32,
}
impl Default for Eye {
    fn default() -> Self {
        Self { target: [0; 2], yaw: 0, away: AWAY, turns: 0, up: HEIGHT as i32, dip: 0 }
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
    pub fn yaw(&self) -> i32 {
        self.yaw
    }
    /// Its right side on the ground.
    pub fn right(&self) -> Vec2 {
        facing(self.yaw).perp()
    }
    pub fn at(&self) -> Vec3 {
        let [x, z] = self.target.map(|v| v as f32);
        let (sin, cos) = self.down().sin_cos();
        let back = facing(self.yaw) * -self.away as f32 * cos;
        Vec3::new(x + back.x, self.up as f32 + self.away as f32 * sin, z + back.y)
    }
    fn down(&self) -> f32 {
        self.dip as f32 * std::f32::consts::TAU / ROUND as f32
    }
    /// How far up it looks.
    pub fn pitch(&self) -> f32 {
        -self.down()
    }
    /// Go on from where another camera was, which looked from one point to another (0x8005e5ec).
    pub fn take(&mut self, from: Vec3, to: Vec3) {
        let way = (to - from).normalize_or(Vec3::NEG_Z);
        let target = from + way * TAKEN;
        let ground = Vec2::new(way.x, way.z);
        *self = Self {
            target: [target.x as i32, target.z as i32],
            yaw: if ground == Vec2::ZERO { self.yaw } else { heading(ground) },
            away: TAKEN as i32,
            turns: 0,
            up: target.y as i32,
            dip: ((-way.y).atan2(ground.length()) * ROUND as f32 / std::f32::consts::TAU) as i32,
        };
    }
    /// A point as it sees it: to the right, up, and ahead.
    fn sees(&self, p: Vec3) -> Vec3 {
        let d = p - self.at();
        let (ahead, (sin, cos)) = (Vec2::new(d.x, d.z).dot(facing(self.yaw)), self.down().sin_cos());
        Vec3::new(Vec2::new(d.x, d.z).dot(self.right()), (d.y * cos + ahead * sin) * 1.25, ahead * cos - d.y * sin)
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
        self.up += part(HEIGHT as i32 - self.up, PACE);
        self.dip = (self.dip * (ROUND - PACE)) >> 12;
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
    fn it_goes_on_from_another_camera() {
        let mut eye = Eye::default();
        let (from, to) = (Vec3::new(3000., 4000., 100.), Vec3::new(0., 1000., 0.));
        eye.take(from, to);
        assert!(eye.at().distance(from) < 12., "{}", eye.at());
        let seen = eye.sees(to);
        assert!(seen.x.abs() < 20. && seen.y.abs() < 20. && (seen.z - from.distance(to)).abs() < 20., "{seen}");
        follow(&mut eye, [Vec2::new(-1024., 0.), Vec2::new(1024., 0.)], 400);
        // (what is rounded down does not get to the end when it goes up)
        assert!((HEIGHT - eye.at().y).abs() < 20. && eye.pitch() == 0., "{eye:?}");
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
