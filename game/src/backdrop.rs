//! An arena's panorama, as `ok_tobal2_converter::backdrop` reads it, across a screen of any width.
use super::raster::{Frame, Pixel, H, W};
use anyhow::{Context, Result};
use ok_tobal2_converter::{
    backdrop::{self as disc, TURN},
    texture::Texture,
};

/// It moves so many pixels up and down for a whole turn.
const RISE: f32 = 4096. * 480. / 568.;
struct Tile {
    x: i32,
    y: i32,
    period: i32,
    image: usize,
}
pub struct Backdrop {
    base: [u8; 3],
    bands: Vec<disc::Band>,
    /// The first is the nearest.
    tiles: Vec<Tile>,
    images: Vec<(i32, Vec<Pixel>)>,
}
impl Backdrop {
    pub fn new(header: &[u8], textures: &[u8], maps: &[Texture<'_>]) -> Result<Self> {
        let sky = disc::Backdrop::read(header, textures)?;
        let mut used = Vec::new();
        let mut tiles = Vec::new();
        for ring in &sky.rings {
            for t in &ring.tiles {
                let image = used.iter().position(|&n| n == t.texture).unwrap_or_else(|| {
                    used.push(t.texture);
                    used.len() - 1
                });
                tiles.push(Tile { x: t.x, y: t.y, period: ring.period, image });
            }
        }
        let image = |n: usize| {
            let map = maps.get(n).context("Missing Tobal 2 panorama")?;
            let data = map.rgba(0).context("Invalid Tobal 2 sky palette")?;
            Ok((map.width as i32, data.as_chunks::<4>().0.to_vec()))
        };
        Ok(Self { base: sky.base, bands: sky.bands, tiles, images: used.into_iter().map(image).collect::<Result<_>>()? })
    }
    /// `angle`: of the camera's right side on the ground. `pitch`: how far up it looks.
    pub fn draw(&self, out: &mut Frame, angle: f32, pitch: f32) {
        // (0x800641b4)
        let down = (pitch * RISE / std::f32::consts::TAU).round() as i32;
        out.fill(0, H, self.base);
        for b in self.bands.iter().rev() {
            for row in 0..b.height {
                let mix = |i: usize| ((usize::from(b.colors[0][i]) * (b.height - row) + usize::from(b.colors[1][i]) * row) / b.height) as u8;
                if let Ok(y) = usize::try_from((b.y + row) as i32 + down) {
                    out.fill(y, 1, [mix(0), mix(1), mix(2)]);
                }
            }
        }
        // (the lowest band goes on below, 0x80063c0c)
        if let Some(b) = self.bands.iter().max_by_key(|b| b.y + b.height) {
            out.fill(((b.y + b.height) as i32 + down).max(0) as usize, H, b.colors[1]);
        }
        // What stands still goes left while the camera turns right, like the arena around the ring.
        let shift = -(angle * TURN as f32 / std::f32::consts::TAU).round() as i32;
        let (left, right) = (-out.margin(), W as i32 + out.margin());
        for t in self.tiles.iter().rev() {
            let (width, image) = &self.images[t.image];
            let mut x = (t.x + shift - left + width).rem_euclid(t.period) + left - width;
            while x < right {
                out.image(image, *width, [x, t.y + down]);
                x += t.period;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_panorama_turns_with_the_arena_and_fills_a_wide_screen() {
        let sky = Backdrop {
            base: [9; 3],
            bands: vec![disc::Band { y: 2, height: 2, colors: [[10; 3], [20; 3]] }],
            tiles: vec![Tile { x: 100, y: 4, period: 1024, image: 0 }],
            images: vec![(1, vec![[255; 4]])],
        };
        let at = |out: &Frame, x: i32| out.pixels[(x + out.margin()) as usize + 4 * out.width()][0];
        let mut out = Frame::new();
        sky.draw(&mut out, 0., 0.);
        assert_eq!((at(&out, 100), at(&out, 99)), (255, 20));
        assert_eq!([0, 2, 3].map(|y| out.pixels[y * out.width()][0]), [9, 10, 15]);
        // A point far away at the angle a, seen by a camera whose right side is at b, is at sin(a - b).
        sky.draw(&mut out, std::f32::consts::TAU * 40. / 2048., 0.);
        assert_eq!((at(&out, 60), at(&out, 100)), (255, 20));
        // (it goes up when the camera looks down)
        sky.draw(&mut out, 0., -std::f32::consts::TAU * 2. / RISE);
        assert_eq!([0, 1, 2, H - 1].map(|y| out.pixels[y * out.width()][0]), [10, 15, 20, 20]);
        out.resize(1024);
        sky.draw(&mut out, 0., 0.);
        assert_eq!((at(&out, 100), at(&out, 100 - 256)), (255, 20));
        sky.draw(&mut out, std::f32::consts::TAU * 300. / 2048., 0.);
        assert_eq!(at(&out, -200), 255);
    }
}
