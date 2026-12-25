//! The flames and rings of sparks that stand on the maps (0x8008f4b8, 0x8008f618, 0x80085764, 0x8008584c).
use super::{field::Point, walker::random};
use crate::rules::{
    burst::{Spark, Width},
    rig::PART,
};
use glam::Vec3;

/// How long a spark lasts. A new one comes with every tick.
const TICKS: u32 = 32;
/// A ring: how far from its middle the sparks are, how wide each is, how fast they go up and around.
const RING: [f32; 4] = [614., 409., 80., 32.];

#[derive(Clone, Copy, Debug)]
pub struct Light {
    pub at: Point,
    pub height: i32,
    /// How wide a flame is. A ring has none.
    pub size: Option<i32>,
    /// On the sheet of the effects.
    pub sprite: u8,
}
impl Light {
    /// Its sparks, from its own point.
    pub fn sparks(&self, tick: u32, seed: u32) -> impl Iterator<Item = Spark> + '_ {
        (0..TICKS).map(move |age| {
            let mut state = (tick.wrapping_sub(age) ^ seed << 20).wrapping_mul(0x9e37_79b9) | 1;
            let t = age as f32;
            let (at, width) = if let Some(size) = self.size {
                let size = size as f32;
                let pitch = ((random(&mut state) % 2048) as f32 - 1024.) * PART;
                let yaw = (random(&mut state) % 4096) as f32 * PART;
                let way = Vec3::new(yaw.sin() * pitch.cos(), pitch.sin(), yaw.cos() * pitch.cos());
                ((way * size / 96. + Vec3::Y * size * 3. / 64.) * t, size * (TICKS as f32 - t) / TICKS as f32)
            } else {
                let [far, width, up, turn] = RING;
                let angle = ((random(&mut state) % 4096) as f32 + turn * t) * PART;
                (Vec3::new(angle.sin() * far, up * t, angle.cos() * far), width)
            };
            Spark { at, width: Width::World(width), light: 128 }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_flame_goes_up_and_gets_thin_and_a_ring_stays_wide() {
        let light = |size| Light { at: [0; 2], height: 0, size, sprite: 58 };
        let width = |s: &Spark| if let Width::World(w) = s.width { w } else { 0. };
        let flame: Vec<_> = light(Some(409)).sparks(100, 1).collect();
        assert_eq!((flame[0].at, width(&flame[0])), (Vec3::ZERO, 409.));
        assert!(flame[31].at.y > 400. && width(&flame[31]) < 13.);
        let ring: Vec<_> = light(None).sparks(100, 1).collect();
        assert!(ring.iter().all(|s| (s.at.with_y(0.).length() - 614.).abs() < 0.1 && width(s) == 409.));
        assert_eq!(ring[31].at.y, 2480.);
        // A spark goes on from tick to tick.
        assert!(ring[3].at.distance(light(None).sparks(101, 1).nth(4).unwrap().at) < 90.);
    }
}
