//! Tobal's packets address individual texels and CLUTs. Interpolate UV and
//! color in screen space at the original resolution before host scaling.
use glam::{Vec2, Vec3};
use ok_tobal2_converter::vram::Vram;

/// The game's own screen. A wider picture has as much on the left of it as on the right.
pub const W: usize = 512;
pub const H: usize = 480;
pub type Pixel = [u8; 4];
#[derive(Clone, Copy)]
pub struct Page {
    pub page: u16,
    pub clut: u16,
}

#[derive(Clone, Copy, Default)]
pub struct Vertex {
    pub pos: Vec3,
    pub uv: Vec2,
    pub color: Vec3,
}
pub struct Frame {
    pub pixels: Vec<Pixel>,
    margin: usize,
    z: Vec<f32>,
}
fn expand(c: u32) -> u8 {
    let c = c.min(31) as u8;
    c << 3 | c >> 2
}
// Ordered dither is applied to polygon channels before truncating
// to five bits. Sprites use the palette directly.
const DITHER: [[i32; 4]; 4] = [[-4, 0, -3, 1], [2, -2, 3, -1], [-3, 1, -4, 0], [3, -1, 2, -2]];
fn quantize(channel: i32, offset: i32) -> u8 {
    expand((channel + offset).clamp(0, 255) as u32 >> 3)
}
pub fn shade(word: u16, tint: [u8; 3], offset: i32) -> Pixel {
    let channel = |shift: u32, light: u8| quantize((((i32::from(word) >> shift) & 31) * i32::from(light)) >> 4, offset);
    [channel(0, tint[0]), channel(5, tint[1]), channel(10, tint[2]), 255]
}
impl Frame {
    #[allow(clippy::new_without_default)] // (a megabyte: never by accident)
    pub fn new() -> Self {
        Self { pixels: vec![[0, 0, 0, 255]; W * H], z: vec![f32::INFINITY; W * H], margin: 0 }
    }
    /// Pixels beside the game's own screen, on each side.
    pub fn margin(&self) -> i32 {
        self.margin as i32
    }
    pub fn width(&self) -> usize {
        W + 2 * self.margin
    }
    pub fn resize(&mut self, width: usize) {
        let margin = width.saturating_sub(W) / 2;
        if margin != self.margin {
            self.margin = margin;
            self.pixels = vec![[0, 0, 0, 255]; self.width() * H];
            self.z = vec![f32::INFINITY; self.width() * H];
        }
    }
    /// The pixels of a row from `x` on.
    pub fn row(&mut self, x: usize, y: usize) -> &mut [Pixel] {
        let (width, from) = (self.width(), x + self.margin);
        &mut self.pixels[y * width + from..(y + 1) * width]
    }
    /// Rows over the whole width.
    pub fn fill(&mut self, y: usize, h: usize, [r, g, b]: [u8; 3]) {
        let width = self.width();
        self.pixels[y.min(H) * width..(y + h).min(H) * width].fill([r, g, b, 255]);
    }
    /// The columns and rows of a rectangle that are on the screen, and where it begins among all pixels.
    fn clip(&self, [x, y]: [i32; 2], [w, h]: [i32; 2]) -> Option<([std::ops::Range<i32>; 2], usize)> {
        let margin = self.margin();
        let columns = (-margin - x).max(0)..(W as i32 + margin - x).min(w);
        let rows = (-y).max(0)..(H as i32 - y).min(h);
        (!columns.is_empty() && !rows.is_empty()).then(|| {
            let at = (y + rows.start) as usize * self.width() + (x + columns.start + margin) as usize;
            ([columns, rows], at)
        })
    }
    pub fn image(&mut self, image: &[Pixel], w: i32, at: [i32; 2]) {
        let Some(([columns, rows], mut to)) = self.clip(at, [w, image.len() as i32 / w]) else { return };
        let width = self.width();
        for v in rows {
            let from = &image[(v * w + columns.start) as usize..(v * w + columns.end) as usize];
            for (dst, src) in self.pixels[to..].iter_mut().zip(from) {
                if src[3] != 0 {
                    *dst = *src;
                }
            }
            to += width;
        }
    }
    /// [`Self::rect`], also where it is partly or wholly beside the screen.
    pub fn block(&mut self, at: [i32; 2], size: [i32; 2], [r, g, b]: [u8; 3]) {
        let Some(([columns, rows], mut to)) = self.clip(at, size) else { return };
        for _ in rows {
            self.pixels[to..to + columns.len()].fill([r, g, b, 255]);
            to += self.width();
        }
    }
    pub fn clear_depth(&mut self) {
        self.z.fill(f32::INFINITY)
    }
    pub fn rect(&mut self, [x, y, w, h]: [usize; 4], rgb: [u8; 3]) {
        self.block([x as i32, y as i32], [w as i32, h as i32], rgb);
    }
    pub fn sprite(&mut self, mem: &Vram, page: Page, [dx, dy]: [i32; 2], [u, v]: [u8; 2], [w, h]: [i32; 2], tint: [u8; 3]) {
        let Some(([columns, rows], mut to)) = self.clip([dx, dy], [w, h]) else { return };
        let width = self.width();
        for y in rows {
            for (dst, x) in self.pixels[to..].iter_mut().zip(columns.clone()) {
                let word = mem.texel(page.page, page.clut, u.wrapping_add(x as u8), v.wrapping_add(y as u8));
                if word != 0 {
                    *dst = shade(word, tint, 0)
                }
            }
            to += width;
        }
    }
    pub fn triangle(&mut self, mem: &Vram, page: Option<Page>, corners: [Vertex; 3]) {
        let (width, margin) = (self.width(), Vec3::X * self.margin as f32);
        let [a, b, c] = corners.map(|v| Vertex { pos: v.pos + margin, ..v });
        let lo = a.pos.min(b.pos).min(c.pos).max(Vec3::ZERO);
        let hi = a.pos.max(b.pos).max(c.pos).min(Vec3::new(width as f32, H as f32, f32::MAX));
        let ab = (b.pos - a.pos).truncate();
        let ac = (c.pos - a.pos).truncate();
        let area = ab.perp_dot(ac);
        if area.abs() < 0.5 || lo.x >= hi.x || lo.y >= hi.y {
            return;
        }
        let dx = Vec2::new(ac.y, -ab.y) / area;
        let dy = Vec2::new(-ac.x, ab.x) / area;
        let offset = lo.truncate() - a.pos.truncate();
        let mut row = dx * offset.x + dy * offset.y;
        let bz = b.pos.z - a.pos.z;
        let cz = c.pos.z - a.pos.z;
        for y in lo.y as usize..hi.y as usize {
            let mut uv = row;
            row += dy;
            for x in lo.x as usize..hi.x as usize {
                let Vec2 { x: s, y: t } = uv;
                uv += dx;
                if s < -0.0001 || t < -0.0001 || s + t > 1.0001 {
                    continue;
                }
                let i = width * y + x;
                let z = a.pos.z + bz * s + cz * t;
                if z >= self.z[i] {
                    continue;
                }
                let w = 1. - s - t;
                let color = a.color * w + b.color * s + c.color * t;
                let tint = color.round().to_array().map(|c| c as u8);
                let offset = DITHER[y & 3][(x + 4 * W - self.margin) & 3];
                let rgb = if let Some(page) = page {
                    let uv = (a.uv * w + b.uv * s + c.uv * t).round();
                    let word = mem.texel(page.page, page.clut, uv.x as u8, uv.y as u8);
                    if word == 0 {
                        continue;
                    }
                    shade(word, tint, offset)
                } else {
                    let [r, g, b] = tint.map(|c| quantize(i32::from(c), offset));
                    [r, g, b, 255]
                };
                self.z[i] = z;
                self.pixels[i] = rgb;
            }
        }
    }
}

impl Frame {
    pub fn spark(&mut self, mem: &Vram, [dx, dy]: [i32; 2], size: i32, tint: [u8; 3]) {
        let Some(([columns, rows], mut to)) = self.clip([dx, dy], [size; 2]) else { return };
        let width = self.width();
        for y in rows {
            for (dst, x) in self.pixels[to..].iter_mut().zip(columns.clone()) {
                let word = mem.texel(29, 302 * 64 + 55, (x * 16 / size) as u8, (y * 16 / size + 16) as u8);
                if word != 0 {
                    let light = shade(word, tint, 0);
                    for j in 0..3 {
                        dst[j] = dst[j].saturating_add(light[j])
                    }
                }
            }
            to += width;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texture_zero_is_transparent_and_sprite_clipping_advances_uv() -> anyhow::Result<()> {
        let mut frame = Frame::new();
        let mut mem = Vram::default();
        // A direct-color row with a transparent pixel, red and opaque black.
        mem.upload(&[1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 3, 0, 1, 0, 0, 0, 31, 0, 0, 128])?;
        frame.rect([0, 0, 3, 2], [30; 3]);
        let page = Page { page: 256, clut: 0 };
        frame.sprite(&mem, page, [0, 0], [0, 0], [3, 1], [128; 3]);
        frame.sprite(&mem, page, [-1, 1], [0, 0], [3, 1], [64; 3]);
        assert_eq!(&frame.pixels[..3], &[[30, 30, 30, 255], [255, 0, 0, 255], [0, 0, 0, 255]]);
        assert_eq!(frame.pixels[W], [123, 0, 0, 255]);
        Ok(())
    }

    #[test]
    fn a_wider_picture_keeps_the_game_in_its_middle() {
        let mut frame = Frame::new();
        frame.resize(520);
        assert_eq!((frame.width(), frame.margin(), frame.pixels.len()), (520, 4, 520 * H));
        frame.rect([0, 0, 1, 1], [50; 3]);
        frame.block([-9, 0], [7, 1], [60; 3]);
        frame.fill(1, 1, [70; 3]);
        assert_eq!([0, 1, 2, 3, 4, 5].map(|x| frame.pixels[x][0]), [60, 60, 0, 0, 50, 0]);
        assert!(frame.pixels[520..1040].iter().all(|p| p[0] == 70));
        let corner = |x, y| Vertex { pos: Vec3::new(x, y, 1.), color: Vec3::splat(255.), uv: Vec2::ZERO };
        frame.triangle(&Vram::default(), None, [corner(-4., 4.), corner(8., 4.), corner(-4., 16.)]);
        assert_eq!(frame.pixels[4 * 520 + 1][0], 255);
        frame.image(&[[80; 4]; 4], 2, [515, 2]);
        assert_eq!((frame.pixels[3 * 520 - 1][0], frame.pixels[3 * 520][0]), (80, 0));
        frame.resize(100);
        assert_eq!(frame.width(), W);
    }

    #[test]
    fn clipped_triangles_keep_the_closest_visible_texel() {
        let mut frame = Frame::new();
        let mem = Vram::default();
        let triangle = |z: f32, color: Vec3| [[-5., -5.], [12., 0.], [0., 12.]].map(|[x, y]| Vertex { pos: Vec3::new(x, y, z), color, uv: Vec2::ZERO });
        frame.triangle(&mem, Some(Page { page: 256, clut: 0 }), triangle(1., Vec3::ONE));
        frame.triangle(&mem, None, triangle(4., Vec3::X * 255.));
        frame.triangle(&mem, None, triangle(6., Vec3::Y * 255.));
        assert_eq!(frame.pixels[W + 1], [255, 0, 0, 255]);
        assert_eq!(frame.pixels[12 * W + 12], [0, 0, 0, 255]);
        frame.clear_depth();
        frame.triangle(&mem, None, triangle(6., Vec3::Y * 255.));
        assert_eq!(frame.pixels[W + 1], [0, 255, 0, 255]);
    }
}
