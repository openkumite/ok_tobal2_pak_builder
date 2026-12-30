//! Tobal's packets address individual texels and CLUTs. Interpolate UV and
//! color in screen space at the original resolution before host scaling.
use glam::{Vec2, Vec3};
pub use ok_tobal2_converter::vram::Vram;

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
    z: Vec<i32>,
    behind: bool,
    shades: Shades,
}
/// Nothing is drawn there yet. (Four times the same byte is the fastest to fill in.)
/// The palette and place of a spark, and those of the glow of a guard and of dust.
pub const SPARK: [usize; 3] = [302, 0, 16];
/// The one of an opponent who walks about a dungeon (sprite 54 of file 1089).
pub const EMBER: [usize; 3] = [301, 16, 0];
pub const GLOW: [usize; 3] = [294, 80, 0];
const FAR: i32 = 0x7f7f_7f7f;
const ONE: i32 = 1 << 16;
/// Added to the depth of what is behind all else. Half of the numbers are for each.
const BEHIND: i32 = 1 << 30;
/// A quarter of [`ONE`] for a unit of depth, which goes to 65535 then.
const DEEP: f32 = 0.25;
/// How far beside a side a pixel still belongs to the triangle, in shares of a corner.
const EDGE: f32 = 0.0001;
/// Twice the pixels from which on [`Shades`] are worth it.
const LARGE: f32 = 4000.;
/// Steps of a corner's place between two pixels.
const GRID: i64 = 128;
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
/// What [`shade`] makes of all colors with one tint, for each step of the dither. A pixel is the sum of three.
#[derive(Default)]
struct Shades {
    tint: Option<[u8; 3]>,
    rows: Vec<[[u32; 32]; 3]>,
}
impl Shades {
    fn tint(&mut self, tint: [u8; 3]) {
        if self.tint == Some(tint) {
            return;
        }
        self.tint = Some(tint);
        let row = |i: usize| {
            let of = |channel: usize, value: usize| {
                let mut only = shade((value << (5 * channel)) as u16, tint, DITHER[i / 4][i % 4]);
                (0..3).filter(|c| *c != channel).for_each(|c| only[c] = 0);
                only[3] = if channel == 0 { 255 } else { 0 };
                u32::from_le_bytes(only)
            };
            std::array::from_fn(|channel| std::array::from_fn(|value| of(channel, value)))
        };
        self.rows = (0..16).map(row).collect();
    }
    #[inline(always)]
    fn of(&self, word: u16, [x, y]: [usize; 2]) -> Pixel {
        let row = &self.rows[(y & 3) * 4 + (x & 3)];
        let [r, g, b] = [0, 5, 10].map(|shift| usize::from(word >> shift) & 31);
        (row[0][r] | row[1][g] | row[2][b]).to_le_bytes()
    }
}
impl Frame {
    #[allow(clippy::new_without_default)] // (a megabyte: never by accident)
    pub fn new() -> Self {
        Self { pixels: vec![[0, 0, 0, 255]; W * H], z: vec![FAR; W * H], margin: 0, behind: false, shades: Shades::default() }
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
            self.z = vec![FAR; self.width() * H];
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
    /// Half as bright as before.
    pub fn dim(&mut self, [x, y, w, h]: [usize; 4]) {
        for y in y..(y + h).min(H) {
            for px in self.row(x, y).iter_mut().take(w) {
                px[..3].iter_mut().for_each(|c| *c /= 2);
            }
        }
    }
    pub fn clear_depth(&mut self) {
        self.behind = false;
        self.z.fill(FAR)
    }
    /// All triangles until the depth is cleared are behind all from before. What is covered costs no color.
    pub fn behind(&mut self) {
        self.behind = true;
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
        // (one color is common: an arena has no light of its own)
        let flat = corners.iter().all(|c| c.color == corners[0].color);
        let tint = corners[0].color.to_array().map(|c| (c + 0.5) as u8);
        let Some(Page { page, clut }) = page else {
            let plain = |[r, g, b]: [u8; 3], offset| {
                let [r, g, b] = [r, g, b].map(|c| quantize(i32::from(c), offset));
                Some([r, g, b, 255])
            };
            return if flat {
                let colors = DITHER.map(|row| row.map(|offset| plain(tint, offset)));
                self.fill_triangle::<true>(corners, |_, _, _, [x, y]| colors[y & 3][x & 3])
            } else {
                self.fill_triangle::<false>(corners, |_, _, tint, [x, y]| plain(tint, DITHER[y & 3][x & 3]))
            };
        };
        let texels = mem.sampler(page, clut);
        let [ab, ac] = [1, 2].map(|i| (corners[i].pos - corners[0].pos).truncate());
        if flat && ab.perp_dot(ac).abs() > LARGE {
            let mut shades = std::mem::take(&mut self.shades);
            shades.tint(tint);
            self.fill_triangle::<true>(corners, |u, v, _, at| {
                let word = texels.texel(u, v);
                (word != 0).then(|| shades.of(word, at))
            });
            self.shades = shades;
        } else if flat {
            self.fill_triangle::<true>(corners, |u, v, _, [x, y]| {
                let word = texels.texel(u, v);
                (word != 0).then(|| shade(word, tint, DITHER[y & 3][x & 3]))
            });
        } else {
            self.fill_triangle::<false>(corners, |u, v, tint, [x, y]| {
                let word = texels.texel(u, v);
                (word != 0).then(|| shade(word, tint, DITHER[y & 3][x & 3]))
            });
        }
    }
    /// Whole numbers do most of the work: the engine makes sure that every sum of floats is the same on all
    /// processors, which costs more than the sum.
    /// `color`: of a texel, with a tint unless it is `FLAT`, at a place on the screen; none where it is transparent.
    #[inline(always)]
    fn fill_triangle<const FLAT: bool>(&mut self, corners: [Vertex; 3], color: impl Fn(u8, u8, [u8; 3], [usize; 2]) -> Option<Pixel>) {
        let (width, margin) = (self.width(), self.margin as f32);
        // (those in rooms of a Quest are between pixels, nearly all others on whole ones)
        let grid = |v: f32| (v.clamp(-1e6, 1e6) * GRID as f32) as i64;
        let [a, b, c] = corners.map(|v| [grid(v.pos.x + margin), grid(v.pos.y)]);
        // (the last whole row and column are those of the next triangle, a part of one is its own)
        let ends = |i: usize, size: usize| (a[i].min(b[i]).min(c[i]).max(0) / GRID, ((a[i].max(b[i]).max(c[i]) + GRID - 1) / GRID).min(size as i64));
        let ((left, right), (top, bottom)) = (ends(0, width), ends(1, H));
        // How much the shares of b and c change along a row and from row to row; `area` is a whole one.
        let mut area = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
        if 2 * area.abs() < GRID * GRID || left >= right || top >= bottom {
            return;
        }
        let sign = area.signum();
        area *= sign;
        let [dx, dy] = [[c[1] - a[1], a[1] - b[1]], [a[0] - c[0], b[0] - a[0]]].map(|d| d.map(|v| v * sign * GRID));
        let near = (area as f32 * EDGE) as i64;
        let start = [0, 1].map(|i| (dx[i] * (left * GRID - a[0]) + dy[i] * (top * GRID - a[1])) / GRID);
        // (above none of these its pixel is in the triangle)
        let along = [dx[0], dx[1], -dx[0] - dx[1]];
        let down = [dy[0], dy[1], -dy[0] - dy[1]];
        let mut sides = [start[0] + near, start[1] + near, area - start[0] - start[1] + near];
        // All that changes over the triangle: texel, color, depth. (Too large a step for a few pixels is right again
        // after all of them, as whole numbers go round.)
        let values = |v: &Vertex| [v.uv.x, v.uv.y, v.color.x, v.color.y, v.color.z, v.pos.z * DEEP];
        let [from, to_b, to_c] = [&corners[0], &corners[1], &corners[2]].map(values);
        let unit = ONE as f32 / area as f32;
        let change = |by: [i64; 2]| -> [i32; 6] {
            let [s, t] = by.map(|v| v as f32 * unit);
            std::array::from_fn(|i| ((to_b[i] - from[i]) * s + (to_c[i] - from[i]) * t) as i64 as i32)
        };
        let (step, fall, begin) = (change(dx), change(dy), change(start));
        // (half more, to round)
        let mut line: [i32; 6] = std::array::from_fn(|i| begin[i].wrapping_add((from[i] * ONE as f32) as i32 + if i < 5 { ONE / 2 } else { 0 }));
        if self.behind {
            line[5] = line[5].wrapping_add(BEHIND);
        }
        for y in top as usize..bottom as usize {
            let (mut first, mut end) = (0, right - left);
            for (side, slope) in sides.into_iter().zip(along) {
                if slope > 0 {
                    if side < 0 {
                        first = first.max((slope - 1 - side) / slope);
                    }
                } else if side < 0 {
                    end = 0;
                } else if slope < 0 {
                    end = end.min(side / -slope + 1);
                }
            }
            let mut now: [i32; 6] = std::array::from_fn(|i| line[i].wrapping_add(step[i].wrapping_mul(first as i32)));
            line = std::array::from_fn(|i| line[i].wrapping_add(fall[i]));
            sides = std::array::from_fn(|i| sides[i] + down[i]);
            if first >= end {
                continue;
            }
            let row = y * width;
            let (x0, x1) = ((left + first) as usize, (left + end) as usize);
            let shift = 4 * W - self.margin;
            let whole = |v: i32| (v >> 16).clamp(0, 255) as u8;
            for (i, (pixel, z)) in self.pixels[row + x0..row + x1].iter_mut().zip(&mut self.z[row + x0..row + x1]).enumerate() {
                let [u, v, r, g, b, depth] = now;
                now[0] = u.wrapping_add(step[0]);
                now[1] = v.wrapping_add(step[1]);
                if !FLAT {
                    now[2] = r.wrapping_add(step[2]);
                    now[3] = g.wrapping_add(step[3]);
                    now[4] = b.wrapping_add(step[4]);
                }
                now[5] = depth.wrapping_add(step[5]);
                if depth >= *z {
                    continue;
                }
                let tint = if FLAT { [0; 3] } else { [whole(r), whole(g), whole(b)] };
                let Some(color) = color(whole(u), whole(v), tint, [x0 + i + shift, y]) else { continue };
                *z = depth;
                *pixel = color;
            }
        }
    }
}

impl Frame {
    /// A triangle that is half transparent, all of it as far away as `depth`.
    pub fn glass(&mut self, corners: [Vec2; 3], color: [u8; 3], depth: f32) {
        let depth = (depth * DEEP * ONE as f32) as i32;
        let [a, b, c] = corners.map(|p| p.clamp(Vec2::splat(-4096.), Vec2::splat(4096.)).round().as_ivec2());
        let (margin, width) = (self.margin(), self.width());
        let color = color.map(|c| quantize(c.into(), 0));
        for y in a.y.min(b.y).min(c.y).max(0)..a.y.max(b.y).max(c.y).min(H as i32) {
            // (where the row crosses the sides; each has its upper end, not its lower one)
            let mut ends = [i32::MAX, i32::MIN];
            for (p, q) in [(a, b), (b, c), (c, a)] {
                let (p, q) = if p.y <= q.y { (p, q) } else { (q, p) };
                if (p.y..q.y).contains(&y) {
                    let x = p.x + (q.x - p.x) * (y - p.y) / (q.y - p.y);
                    ends = [ends[0].min(x), ends[1].max(x)];
                }
            }
            for x in ends[0].max(-margin)..ends[1].min(W as i32 + margin) {
                let at = y as usize * width + (x + margin) as usize;
                if depth <= self.z[at] {
                    for (dst, src) in self.pixels[at].iter_mut().zip(color) {
                        *dst = dst.midpoint(src);
                    }
                }
            }
        }
    }
    /// Paints from one point to another, `half` above and below: with how far that is on the way, how near the middle, and
    /// the dither.
    fn strip(&mut self, [from, to]: [Vec2; 2], half: i32, depth: f32, paint: impl Fn(&mut Pixel, f32, f32, i32)) {
        let depth = (depth * DEEP * ONE as f32) as i32;
        let (left, right) = if from.x <= to.x { (from, to) } else { (to, from) };
        let (margin, width) = (self.margin(), self.width());
        for x in (left.x as i32).max(-margin)..(right.x as i32).min(W as i32 + margin) {
            let part = ((x as f32 - left.x) / (right.x - left.x).max(1.)).clamp(0., 1.);
            let y = left.lerp(right, part).y as i32;
            let part = if from.x <= to.x { part } else { 1. - part };
            let Some(([_, rows], to)) = self.clip([x, y - half], [1, 2 * half]) else { continue };
            for (i, row) in rows.enumerate() {
                let at = to + i * width;
                if depth <= self.z[at] {
                    let near = 1. - (row - half).abs() as f32 / half as f32;
                    paint(&mut self.pixels[at], part, near, DITHER[(y - half + row) as usize & 3][x as usize & 3]);
                }
            }
        }
    }
    /// Light from one point to another, added to the picture: yellow along the middle, and none `half` above and below it.
    pub fn band(&mut self, from: Vec2, to: Vec2, half: i32, depth: f32) {
        self.strip([from, to], half, depth, |dst, _, near, dither| {
            let light = quantize((255. * near) as i32, dither);
            for dst in &mut dst[..2] {
                *dst = dst.saturating_add(light);
            }
        });
    }
    /// A line of lightning: blue, and so white along the middle at its two ends.
    pub fn bolt(&mut self, ends: [Vec2; 2], light: [u8; 2], depth: f32) {
        self.strip(ends, 3, depth, |dst, part, near, dither| {
            let [a, b] = light.map(f32::from);
            let light = (a + (b - a) * part) * near;
            let light = quantize(light as i32, dither);
            *dst = [light, light, 255, 255];
        });
    }
    /// A square of 16 texels, stretched and added to the picture where nothing is nearer than `depth`.
    pub fn spark(&mut self, mem: &Vram, look: [usize; 3], at: [i32; 2], size: i32, tint: [u8; 3], depth: f32) {
        self.stamp(mem, look, at, size, tint, depth, u8::saturating_add);
    }
    /// The same, taken away from the picture.
    pub fn shadow(&mut self, mem: &Vram, look: [usize; 3], at: [i32; 2], size: i32, depth: f32) {
        self.stamp(mem, look, at, size, [128; 3], depth, u8::saturating_sub);
    }
    /// A line, one pixel wide.
    pub fn line(&mut self, from: Vec2, to: Vec2, color: Pixel, depth: f32) {
        let depth = (depth * DEEP * ONE as f32) as i32;
        let steps = (to - from).abs().max_element().min(1024.) as i32;
        for i in 0..=steps {
            let at = from.lerp(to, i as f32 / steps.max(1) as f32);
            if let Some((_, at)) = self.clip([at.x as i32, at.y as i32], [1, 1]).filter(|(_, at)| depth <= self.z[*at]) {
                self.pixels[at] = color;
            }
        }
    }
    fn stamp(&mut self, mem: &Vram, [clut, u, v]: [usize; 3], at: [i32; 2], size: i32, tint: [u8; 3], depth: f32, mix: impl Fn(u8, u8) -> u8) {
        let Some(([columns, rows], mut to)) = self.clip(at, [size; 2]) else { return };
        let (width, depth) = (self.width(), (depth * DEEP * ONE as f32) as i32);
        for y in rows {
            for ((dst, &z), x) in self.pixels[to..].iter_mut().zip(&self.z[to..]).zip(columns.clone()) {
                if depth > z {
                    continue;
                }
                let word = mem.texel(29, (clut * 64 + 55) as u16, u as u8 + (x * 16 / size) as u8, v as u8 + (y * 16 / size) as u8);
                if word != 0 {
                    let light = shade(word, tint, 0);
                    for j in 0..3 {
                        dst[j] = mix(dst[j], light[j])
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
    fn prepared_shades_are_those_of_each_pixel() {
        let mut shades = Shades::default();
        for tint in [[128; 3], [255, 90, 3]] {
            shades.tint(tint);
            for (i, word) in [1, 0x7fff, 0x1234, 0xfc1f].into_iter().enumerate() {
                for (x, offset) in DITHER[i].into_iter().enumerate() {
                    assert_eq!(shades.of(word, [x + 4, i + 8]), shade(word, tint, offset));
                }
            }
        }
    }

    #[test]
    fn triangles_that_meet_between_pixels_leave_no_gap() {
        let mut frame = Frame::new();
        let corner = |[x, y]: [f32; 2]| Vertex { pos: Vec3::new(x, y, 1.), color: Vec3::splat(255.), uv: Vec2::ZERO };
        // Two large ones on the left of a side, and four small ones on its right.
        let side = |t: f32| [20.3 + 9.9 * t, 4.6 + 31.7 * t];
        let mut draw = |all: [[f32; 2]; 3]| frame.triangle(&Vram::default(), None, all.map(corner));
        draw([[2.7, 4.6], side(0.), side(1.)]);
        draw([[2.7, 4.6], side(1.), [2.7, 36.3]]);
        for i in 0..4 {
            let [from, to] = [i, i + 1].map(|v| v as f32 / 4.);
            draw([side(from), [45.2, side(from)[1]], side(to)]);
            draw([[45.2, side(from)[1]], side(to), [45.2, side(to)[1]]]);
        }
        let empty: Vec<_> = (5..=36).flat_map(|y| (3..=45).map(move |x| [x, y])).filter(|[x, y]| frame.pixels[y * W + x][0] == 0).collect();
        assert!(empty.is_empty(), "{empty:?}");
        assert!([[2, 10], [46, 10], [10, 4], [10, 37]].iter().all(|[x, y]| frame.pixels[y * W + x][0] == 0));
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
        frame.behind();
        frame.triangle(&mem, None, triangle(1., Vec3::X * 255.));
        assert_eq!(frame.pixels[W + 1], [0, 255, 0, 255]);
    }
}
