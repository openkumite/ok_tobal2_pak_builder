//! What a fighter touches with: the disc's spheres along its joints. A strike hits with some of them, swept from
//! where they were a tick ago, and two bodies push each other apart with all of them.
use super::{fight::Fighter, rig};
use anyhow::{ensure, Context, Result};
use glam::{Vec2, Vec3};
use ok_tobal2_converter::{
    bodies::{Bodies, Place, Sphere, SPHERES},
    geometry::{Dimensions, Geometry},
};
use std::path::Path;

/// The transforms of `rig::solve` the joints of the disc's table are at.
const JOINTS: [usize; 18] = [4, 4, 5, 8, 10, 12, 13, 16, 18, 20, 4, 45, 33, 36, 38, 39, 42, 44];
const HEAD: usize = 46;
/// How deep two bodies may be in each other, and how near their middles may come.
const DEPTH: f32 = 40.;
const NEAR: f32 = 512.;
/// The same for a body without spheres.
const BARE: f32 = 818.;
/// The heaviest that still counts, and what counts as the weight of one that has none.
const HEAVY: u16 = 200;
const LIGHT: u16 = 80;

/// No limb is so long.
const LOST: f32 = 4000.;

/// Where the spheres are, with their radii.
pub type Volumes = [Option<(Vec3, f32)>; SPHERES];

pub struct Shape {
    pub dimensions: Dimensions,
    spheres: [Option<Sphere>; SPHERES],
    /// A creature may strike with a snout or a wing, which has no sphere: its whole surface.
    pub surface: Vec<(usize, Vec3)>,
}
impl Shape {
    pub fn read(root: &Path, model: usize, bodies: &Bodies, build: u8, creature: bool) -> Result<Self> {
        let data = kumite_fs::read(&root.join(format!("parts/{model:04}_000.bin")))?;
        let (dimensions, mesh) = Geometry::fighter(&data).context("Invalid battle model")?;
        ensure!(mesh.vertices.iter().all(|v| v.bone < 65), "Invalid joint");
        let surface = if creature { mesh.vertices.into_iter().map(|v| (v.bone, Vec3::from_array(v.position.map(|n| n as f32)))).collect() } else { Vec::new() };
        Ok(Self { dimensions, spheres: bodies.spheres(build.into()).context("Invalid body")?, surface })
    }
    pub fn volumes(&self, p: &Fighter) -> Volumes {
        let joints = rig::solve(p, &self.dimensions);
        let at = |i: usize| Vec3::from(joints[JOINTS[i]].translation);
        let root = p.target(0);
        std::array::from_fn(|n| {
            let s = self.spheres[n]?;
            let center = match s.place {
                Place::Beside(i, [0., 0., 0.]) => at(i),
                Place::Beside(i, [front, side, up]) => {
                    let turn = joints[HEAD].matrix3;
                    at(i) + Vec3::from(turn.y_axis * front + turn.z_axis * side - turn.x_axis * up)
                }
                Place::Between([(a, x), (b, y)]) => at(a) * x + at(b) * y,
            };
            // (a totem's limbs are put far away, out of sight, while its moves still say where they strike)
            let limb = match n {
                4..8 => 1,
                8..12 => 2,
                12..16 => 4,
                16..20 => 5,
                _ => 0,
            };
            Some((if center.distance(root) > LOST { p.target(limb) } else { center }, s.radius))
        })
    }
    #[cfg(test)]
    pub fn plain() -> Self {
        let sphere = |place, radius| Some(Sphere { place, radius });
        let mut spheres = [None; SPHERES];
        spheres[0] = sphere(Place::Beside(11, [51., 0., 184.]), 133.);
        spheres[2] = sphere(Place::Between([(1, 0.4), (11, 0.6)]), 184.);
        spheres[3] = sphere(Place::Beside(1, [0.; 3]), 153.);
        spheres[15] = sphere(Place::Between([(13, -0.25), (14, 1.25)]), 92.);
        spheres[19] = sphere(Place::Between([(16, -0.25), (17, 1.25)]), 92.);
        Self { dimensions: [[400, 0, 0]; 20], spheres, surface: Vec::new() }
    }
}

/// The spheres of a mask, a bit for each.
pub fn of(volumes: &Volumes, mask: u32) -> impl Iterator<Item = (usize, Vec3, f32)> + '_ {
    volumes.iter().enumerate().filter(move |(i, _)| mask >> i & 1 != 0).filter_map(|(i, v)| v.map(|(p, r)| (i, p, r)))
}
/// Which sphere of `body` something round on its way meets first, and how deep.
pub fn meet(from: Vec3, to: Vec3, radius: f32, body: &Volumes) -> Option<(usize, Vec3)> {
    let way = to - from;
    of(body, u32::MAX)
        .filter_map(|(i, p, r)| {
            let t = ((p - from).dot(way) / way.length_squared().max(1.)).clamp(0., 1.);
            let near = from + way * t;
            let gap = near.distance(p) - radius - r;
            (gap < 0.).then(|| (gap, i, near.lerp(p, radius / (radius + r))))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, i, p)| (i, p))
}
/// How deep two bodies are in each other, or how far apart below zero.
pub fn depth(a: (&Volumes, u32), b: (&Volumes, u32)) -> Option<f32> {
    of(a.0, a.1).flat_map(|(_, p, r)| of(b.0, b.1).map(move |(_, q, s)| r + s - p.distance(q))).max_by(f32::total_cmp)
}
/// How far each of two bodies gives way, by weight: the first against `Vec2`, the second along it.
pub fn push(a: (Vec2, &Volumes, u32, u16), b: (Vec2, &Volumes, u32, u16)) -> [Vec2; 2] {
    let way = b.0 - a.0;
    let push = match depth((a.1, a.2), (b.1, b.2)) {
        Some(deep) => (deep - DEPTH).max(NEAR - way.length()),
        None => BARE - way.length(),
    };
    let [x, y] = [a.3, b.3].map(|w| f32::from(if w == 0 { LIGHT } else { w.min(HEAVY) }));
    let way = way.try_normalize().unwrap_or(Vec2::X) * push.max(0.) / (x + y);
    [-way * y, way * x]
}

#[cfg(test)]
mod tests {
    use super::*;
    fn ball(p: Vec3, r: f32) -> Volumes {
        std::array::from_fn(|i| (i == 2).then_some((p, r)))
    }
    #[test]
    fn a_fast_fist_does_not_pass_through() {
        let body = ball(Vec3::ZERO, 100.);
        let hit = |from: f32, to: f32, y: f32| meet(Vec3::new(from, y, 0.), Vec3::new(to, y, 0.), 50., &body).map(|h| h.0);
        assert_eq!(hit(-600., 600., 0.), Some(2));
        assert_eq!(hit(-600., 600., 149.), Some(2));
        assert_eq!(hit(-600., 600., 151.), None);
        assert_eq!(hit(-600., -151., 0.), None);
    }
    #[test]
    fn the_lighter_one_gives_way_and_a_masked_limb_does_not_push() {
        let a = ball(Vec3::ZERO, 400.);
        let push = |x: f32, mask, weights: [u16; 2]| push((Vec2::ZERO, &a, mask, weights[0]), (Vec2::X * x, &ball(Vec3::X * x, 400.), !0, weights[1])).map(|v| v.x);
        // 100 deep, of which 40 may stay.
        let [x, y] = push(700., !0, [150, 50]);
        assert!((x + 15.).abs() < 0.01 && (y - 45.).abs() < 0.01);
        assert_eq!(push(790., !0, [150, 50]), [0.; 2]);
        // (without a sphere the middles stay apart)
        let [x, y] = push(700., !4, [150, 50]);
        assert!((y - x - 118.).abs() < 0.01);
        let [x, y] = push(700., !0, [900, 200]);
        assert!((x + y).abs() < 0.01 && y > 0.);
    }
}
