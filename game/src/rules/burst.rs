//! Sparks of a contact and dust of a fall, as 0x80084928, 0x8008450c and 0x80085080 of SLPM-86033 start them.
//! No result depends on them.
use super::rig::PART;
use glam::Vec3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Hit,
    /// Of a strike that meets the head and nothing in front of it (0x80097c4c).
    Clean,
    Guard,
    Dust,
    /// Of dynamite (0x80098e68).
    Blast,
    /// One tick of what a strike called just in time leaves behind (0x80084b10).
    Trail,
    /// One tick of the light that leaves a bone, by its sprite (0x80085580).
    Flame(u8),
    /// One tick of the sparks that fly to a bone (0x80085fac).
    Gathers(u8),
}
#[derive(Clone, Copy, Debug)]
pub struct Burst {
    pub kind: Kind,
    at: Vec3,
    /// Where all of it moves, per tick.
    drift: Vec3,
    age: u8,
    seed: u32,
}
/// How wide a spark is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Width {
    Pixels(i32),
    /// In units of the world.
    World(f32),
}
#[derive(Clone, Copy, Debug)]
pub struct Spark {
    pub at: Vec3,
    pub width: Width,
    /// Of 128.
    pub light: u8,
}
/// Dust begins this high.
const RISE: f32 = 204.;

impl Kind {
    /// How many sparks, how far each flies per tick, and for how many ticks.
    const fn flight(self) -> (u8, f32, u8) {
        match self {
            Self::Hit | Self::Clean | Self::Blast => (32, 57., 16),
            Self::Guard => (1, 0., 15),
            Self::Dust => (8, 64., 16),
            Self::Trail => (1, 12., 32),
            Self::Flame(_) => (1, 4., 16),
            Self::Gathers(_) => (1, 64., 16),
        }
    }
}
impl Burst {
    pub fn new(kind: Kind, at: Vec3, seed: u32) -> Self {
        let at = if kind == Kind::Dust { at.with_y(RISE) } else { at };
        Self { kind, at, drift: Vec3::ZERO, age: 0, seed: seed.wrapping_mul(0x9e37_79b9) | 1 }
    }
    pub fn drifts(self, drift: Vec3) -> Self {
        Self { drift, ..self }
    }
    /// One tick of all of them.
    pub fn go_on(all: &mut Vec<Self>) {
        all.retain_mut(|b| {
            b.age += 1;
            b.age < b.kind.flight().2
        });
    }
    /// They fly to all sides, the same ones at each call.
    pub fn sparks(&self) -> impl Iterator<Item = Spark> + '_ {
        let (count, speed, ticks) = self.kind.flight();
        let mut state = self.seed;
        let mut random = move || {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            state >> 8
        };
        let left = f32::from(ticks - self.age) / f32::from(ticks);
        (0..count).map(move |i| {
            let pitch = ((random() % 2048) as f32 - 1024.) * PART;
            let yaw = (random() % 4096) as f32 * PART;
            let way = Vec3::new(yaw.sin() * pitch.cos(), pitch.sin(), yaw.cos() * pitch.cos());
            let far = if matches!(self.kind, Kind::Gathers(_)) { ticks - self.age } else { self.age };
            let at = self.at + way * speed * f32::from(far) + self.drift * f32::from(self.age);
            let (width, light) = match self.kind {
                Kind::Hit | Kind::Clean => (Width::Pixels(if i % 4 == 0 { 16 } else { 8 }), 128),
                Kind::Guard => (Width::World(409. * left), (128. * left) as u8),
                Kind::Dust => (Width::World(614. * left), 128),
                Kind::Blast => (Width::World(921. * left), 128),
                Kind::Trail => (Width::World(204. * left), (128. * left) as u8),
                Kind::Flame(_) => (Width::World(512. * left), (128. * left) as u8),
                Kind::Gathers(_) => (Width::World(204. * left), 128),
            };
            Spark { at: at.with_y(at.y.max(0.)), width, light }
        })
    }
}

#[test]
fn light_leaves_a_bone_and_sparks_gather_at_it() {
    let at = Vec3::Y * 1200.;
    let mut all = vec![Burst::new(Kind::Flame(54), at, 7).drifts(Vec3::X * 48.), Burst::new(Kind::Gathers(65), at, 7)];
    for age in 1..16 {
        Burst::go_on(&mut all);
        let [flame, gathers] = [0, 1].map(|i| all[i].sparks().next().unwrap());
        let age = age as f32;
        assert!((flame.at.x - 48. * age).abs() <= 4. * age + 0.1);
        assert!((gathers.at.distance(at) - 64. * (16. - age)).abs() < 1.);
        assert_eq!(flame.width, Width::World(512. * (16. - age) / 16.));
    }
    Burst::go_on(&mut all);
    assert!(all.is_empty());
}

#[test]
fn sparks_fly_apart_and_go_out() {
    let mut all = vec![Burst::new(Kind::Hit, Vec3::Y * 1200., 7), Burst::new(Kind::Guard, Vec3::Y * 1200., 7), Burst::new(Kind::Dust, Vec3::Y * 900., 7)];
    for age in 1..15 {
        Burst::go_on(&mut all);
        let [hit, guard, dust] = [0, 1, 2].map(|i| all[i].sparks().collect::<Vec<_>>());
        assert_eq!([hit.len(), guard.len(), dust.len()], [32, 1, 8]);
        assert!(hit.iter().all(|s| (s.at.distance(Vec3::Y * 1200.) - 57. * age as f32).abs() < 1.));
        assert_eq!(hit.iter().filter(|s| s.width == Width::Pixels(16)).count(), 8);
        assert_eq!(guard[0].at, Vec3::Y * 1200.);
        assert!(dust.iter().all(|s| s.at.y >= 0. && s.width == dust[0].width));
    }
    Burst::go_on(&mut all);
    assert!(all.iter().all(|b| b.kind != Kind::Guard));
    Burst::go_on(&mut all);
    assert!(all.is_empty());
}
