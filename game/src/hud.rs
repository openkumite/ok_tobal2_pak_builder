use super::paint::{Painter, Rect, BLACK, WHITE};
use super::{
    menu::{Menu, Mode, DUMMIES},
    raster::{self, Frame, Page},
    session::Round,
};
use crate::ending::{Asks, View};
use crate::opening::{Cue, Word};
use crate::rules::fight::missile::Projectile;
use crate::rules::{
    burst::{Burst, Kind, Spark, Width},
    fight::{Fight, HEALTH, SECOND},
    quest::{light::Light, walker::Walker},
};
use glam::Vec3;
use kumite_sdk::Align;
use ok_tobal2_converter::{
    font::{Fonts, Size},
    vram::Vram,
};

/// The keys of a stopped training.
pub fn controls(p: &mut Painter, r: Rect) {
    let s = (r.w / 1280.).min(r.h / 720.);
    let [cx, cy] = r.center();
    p.rect(Rect::centered([cx, cy], r.w, 126. * s), 0., [0, 0, 0, 196]);
    p.text([cx, cy - 17. * s], Align::Center, "PAUSED", 40. * s, WHITE);
    p.text([cx, cy + 30. * s], Align::Center, "Left / Right   Opponent     Attack 1   Reset     START   Resume", 19. * s, WHITE);
}

/// Where a text begins.
#[derive(Clone, Copy)]
pub enum At {
    Left,
    Center,
    Right,
}
const SUDDEN: &str = "SUDDEN DEATH";
const PLAIN: [u8; 3] = [128; 3];
const CAPTION: [u8; 3] = [55, 137, 255];
/// A text in one of the disc's fonts.
pub fn write(out: &mut Frame, mem: &Vram, fonts: &Fonts, size: Size, at: (At, i32, i32), text: &str, tint: [u8; 3]) {
    let width = fonts.width(size, text);
    let mut x = match at.0 {
        At::Left => at.1,
        At::Center => at.1 - width / 2,
        At::Right => at.1 - width,
    };
    for c in text.chars() {
        let (glyph, step) = fonts.glyph(size, c);
        if let Some(g) = glyph {
            out.sprite(mem, Page { page: g.page, clut: g.clut }, [x, at.2], g.uv, g.size, tint);
        }
        x += step;
    }
}

/// What the menu knows about a match: its words, at the original's places (0x80057618 and 0x80018c40).
#[derive(Clone, Default)]
pub struct Captions {
    stage: Option<usize>,
    time: Option<u32>,
    /// Matches won in a row; in versus all of this meeting, zero too.
    wins: [Option<u16>; 2],
    versus: bool,
    /// Who has the match with this set.
    decided: Option<usize>,
    quest: bool,
    bottom: &'static str,
    paused: bool,
    lit: bool,
    blinks: bool,
}
impl Captions {
    pub fn of(m: &Menu, winner: Option<usize>, paused: bool, tick: u32) -> Self {
        let versus = m.mode == Mode::Vs;
        Self {
            stage: (m.mode == Mode::Tournament).then_some(m.round + 1),
            time: (m.mode == Mode::Tournament).then_some(m.time[0]),
            wins: m.victories.map(|n| (versus || n > 0).then_some(n)),
            versus,
            decided: winner.or(m.decided(None)),
            quest: m.mode == Mode::Quest,
            bottom: match m.mode {
                Mode::Replay => "REPLAY",
                Mode::Demo => "PUSH START BUTTON",
                _ => "",
            },
            paused,
            lit: tick & 0x20 != 0,
            blinks: tick & 0x10 != 0,
        }
    }
    /// The word over a Quest that waits, and how to leave it.
    pub(crate) fn rest(&self, out: &mut Frame, mem: &Vram, fonts: &Fonts) {
        if self.paused {
            if self.lit {
                write(out, mem, fonts, Size::Small, (At::Center, 256, 200), "PAUSE", PLAIN);
            }
            write(out, mem, fonts, Size::Small, (At::Center, 256, 232), "SELECT  EXIT", PLAIN);
        }
    }
    fn draw(&self, out: &mut Frame, mem: &Vram, fonts: &Fonts, f: &Fight, word: Word) {
        let mut text = |size, at, text: &str, tint| write(out, mem, fonts, size, at, text, tint);
        for (i, at) in [(At::Right, 212, 34), (At::Left, 300, 34)].into_iter().enumerate() {
            if let Some(n) = self.wins[i] {
                text(Size::Small, at, &format!("{n} WIN"), PLAIN);
            }
            if f.players[i].warned() {
                text(Size::Small, (at.0, at.1, 96), "BACK", PLAIN);
            }
            // (counted at the one who took them)
            let hits = f.players[1 - i].taken;
            if hits >= 2 {
                let x = [70, 392][i];
                text(Size::Big, (At::Right, x, 116), &hits.to_string(), CAPTION);
                text(Size::Big, (At::Left, x + 20, 116), "HIT", CAPTION);
            }
        }
        if f.sudden && matches!(word, Word::None | Word::Ready | Word::Fight) {
            text(Size::Small, (At::Center, 256, 100), SUDDEN, [112, 40, 40]);
        }
        if let Some(ticks) = self.time {
            // (0x800577c8: each of its parts is set a little nearer than the one before)
            let mut x = 408;
            let seconds = ticks / SECOND;
            for (back, part, mark) in [(0, seconds / 60, "#'"), (4, seconds % 60, "#\""), (2, ticks % SECOND * 100 / SECOND, "")] {
                let part = format!("{part:02}{mark}");
                text(Size::Small, (At::Left, x - back, 36), &part, [255, 247, 38]);
                x += fonts.width(Size::Small, &part) - back;
            }
        }
        if let Some(n) = self.stage {
            text(Size::Small, (At::Left, 32, 416), &format!("STAGE {n}"), PLAIN);
        }
        if self.lit {
            text(Size::Small, (At::Center, 256, 416), self.bottom, PLAIN);
        }
        match word {
            Word::None => {}
            Word::Set(n) => text(Size::Big, (At::Center, 256, 130), &format!("SET {n}"), CAPTION),
            Word::Sudden => text(Size::Big, (At::Center, 256, 130), SUDDEN, CAPTION),
            Word::Ready => text(Size::Big, (At::Center, 256, 216), "READY", CAPTION),
            Word::Fight => text(Size::Big, (At::Center, 256, 216), "FIGHT", CAPTION),
        }
        if self.paused {
            if self.lit {
                text(Size::Small, (At::Center, 256, 200), "PAUSE", PLAIN);
            }
        } else if self.quest && f.winner == Some(0) {
            // (the hero just goes on)
        } else if (1..=VERDICT).contains(&f.ended) {
            text(Size::Big, (At::Center, 256, 216), f.verdict(), CAPTION);
        } else if f.ended > VERDICT && self.quest && f.winner != Some(0) {
            text(Size::Big, (At::Center, 256, 220), "GAME OVER", CAPTION);
        } else if f.ended > VERDICT {
            self.belongs(out, mem, fonts, f);
        }
    }
    /// Whom the match belongs to.
    fn belongs(&self, out: &mut Frame, mem: &Vram, fonts: &Fonts, f: &Fight) {
        let who = match self.decided {
            None => "DRAW".to_string(),
            Some(i) if self.versus => format!("{} WINS", f.players[i].name),
            Some(0) => "YOU WIN".to_string(),
            Some(_) => "YOU LOSE".to_string(),
        };
        write(out, mem, fonts, Size::Big, (At::Center, 256, 360), &who, CAPTION);
    }
    /// The only words over what comes after a set.
    pub fn after(&self, out: &mut Frame, mem: &Vram, fonts: &Fonts, f: &Fight, cue: Cue) {
        match cue.view {
            _ if let Some(asks) = cue.asks => match asks {
                Asks::Continue(left) => {
                    write(out, mem, fonts, Size::Big, (At::Center, 256, 330), "CONTINUE ?", CAPTION);
                    write(out, mem, fonts, Size::Big, (At::Center, 256, 385), &Asks::count(left).to_string(), CAPTION);
                }
                Asks::Over(_) => write(out, mem, fonts, Size::Big, (At::Center, 256, 216), "GAME OVER", CAPTION),
            },
            View::Fight => {}
            View::Replay if self.blinks => write(out, mem, fonts, Size::Big, (At::Center, 256, 380), "REPLAY", CAPTION),
            View::Replay => {}
            View::Alone(_) => self.belongs(out, mem, fonts, f),
        }
    }
}
/// The hero lost, not in a fight.
pub fn game_over(out: &mut Frame, mem: &Vram, fonts: &Fonts) {
    write(out, mem, fonts, Size::Big, (At::Center, 256, 220), "GAME OVER", CAPTION);
}
/// So long is it said how a round ended, before who won it.
pub const VERDICT: u16 = 64;

// The match atlas uses 4-bit pages at (768,256) and (832,256).
pub fn draw(out: &mut Frame, mem: &Vram, fonts: &Fonts, said: &Captions, f: &Fight, word: Word) {
    let white = [128; 3];
    let atlas = |x: u16, y: u16| Page { page: 29, clut: y * 64 + x / 16 };
    for (i, player) in f.players.iter().enumerate() {
        let x = 22 + 270 * i;
        for j in 0..4 {
            out.rect([x + j, 50 + j, 198 - 2 * j, 1], [49; 3]);
            out.rect([x + j, 51 + j, 1, 18 - 2 * j], [99; 3]);
            out.rect([x + 197 - j, 51 + j, 1, 18 - 2 * j], [123; 3]);
            out.rect([x + j, 69 - j, 198 - 2 * j, 1], [206; 3]);
        }
        let x = x as i32 + 4;
        let max = match i {
            0 => f.quest.as_ref().map_or(HEALTH, |stats| stats.max_hp.into()),
            _ => f.rival.as_ref().map_or(HEALTH, |e| e.enemy.life.into()),
        };
        let [health, trail] = [player.hp, player.trail].map(|hp| hp.clamp(0, max) * 190 / max);
        // The PS1 repeats a 16-pixel texture window across each strip.
        for (width, u, clut) in [(trail, 96, 279), (health, 144, 276)] {
            let gap = if i == 1 { 0 } else { 190 - width };
            for dx in (0..width).step_by(16) {
                out.sprite(mem, atlas(880, clut), [x + gap + dx, 54], [u, 32], [16.min(width - dx), 12], white);
            }
        }
    }
    for (i, p) in f.players.iter().enumerate() {
        name(out, mem, &p.name, if i == 0 { 26 } else { 486 }, 72, i == 1, [255, 93, 13]);
    }
    for i in 0..2 {
        for j in 0..i32::from(f.sets) {
            let x = if i == 0 { 200 - 18 * j } else { 296 + 18 * j };
            let won = j < i32::from(f.wins[i]) || (j == i32::from(f.wins[i]) && f.winner == Some(i));
            out.sprite(mem, atlas(880, 288), [x, if f.sets > 2 { 91 } else { 72 }], [176, 0], [16, 16], if won { [255, 201, 18] } else { white });
        }
    }
    // (it is not said how long a fight in Quest may take: there is no end)
    let left = f.limit.saturating_sub(f.ticks);
    let tints = clock(if f.limit == 0 { u32::MAX } else { left });
    let digits = [[16, 48], [44, 48], [64, 48], [92, 48], [120, 48], [148, 48], [176, 48], [204, 48], [0, 88], [28, 88]];
    let mut show = |x: i32, uv, w| {
        for ([dx, dy], tint) in [[1, 2], [0, 0]].into_iter().zip(tints) {
            out.sprite(mem, atlas(784, 349), [x + dx, 38 + dy], uv, [w, 40], tint);
        }
    };
    if f.limit != 0 {
        let time = (left / SECOND).min(99) as usize;
        for (x, n) in [(226, time / 10), (258, time % 10)] {
            show(x + if n == 1 { 4 } else { 0 }, digits[n], if n == 1 { 20 } else { 28 });
        }
    } else if f.sets > 0 {
        show(229, [184, 128], 56);
    }
    said.draw(out, mem, fonts, f, word);
}

/// The colors of the clock, the one below first, which blink faster and faster at its end (0x800595c4).
fn clock(left: u32) -> [[u8; 3]; 2] {
    let every = match left / SECOND {
        0 | 1 => 3,
        2 | 3 => 4,
        4 | 5 => 5,
        _ => return [[157, 45, 49], [255, 167, 0]],
    };
    if left >> every & 1 == 1 {
        [[157, 45, 49], [255, 167, 0]]
    } else {
        [[81, 10, 56], [212, 103, 20]]
    }
}

/// What the sparks of a burst look like.
pub fn picture(kind: Kind) -> [usize; 3] {
    match kind {
        Kind::Hit => raster::SPARK,
        Kind::Clean => look(65),
        Kind::Blast => raster::EMBER,
        Kind::Trail => look(68),
        Kind::Flame(sprite) | Kind::Gathers(sprite) => look(sprite.into()),
        Kind::Guard | Kind::Dust => raster::GLOW,
    }
}
/// Sparks and dust, added to the picture. `unit` is how many units before the camera one of the world is.
pub fn bursts(out: &mut Frame, mem: &Vram, bursts: &[Burst], unit: f32, project: impl Fn(Vec3) -> Vec3) {
    for burst in bursts {
        let look = picture(burst.kind);
        for spark in burst.sparks() {
            flash(out, mem, look, &spark, unit, project(spark.at));
        }
    }
}
fn flash(out: &mut Frame, mem: &Vram, look: [usize; 3], spark: &Spark, unit: f32, at: Vec3) {
    if at.z <= 1. {
        return;
    }
    let size = match spark.width {
        Width::Pixels(size) => size,
        Width::World(width) => (width * unit * 512. / at.z) as i32,
    };
    out.spark(mem, look, [at.x as i32 - size / 2, at.y as i32 - size / 2], size, [spark.light; 3], at.z);
}
/// A sprite of the effects in file 1089: its colours and where it is.
pub fn look(sprite: usize) -> [usize; 3] {
    match sprite {
        54 => raster::EMBER,
        55 => [297, 48, 0],
        56 => raster::GLOW,
        57 => [300, 96, 0],
        58 => raster::SPARK,
        60 => [285, 192, 0],
        65 => [292, 32, 0],
        67 => [290, 48, 16],
        68 => [289, 16, 16],
        _ => [295, 64, 0],
    }
}
/// The flames of a map of Quest.
pub fn lights(out: &mut Frame, mem: &Vram, lights: &[Light], tick: u32, project: impl Fn([i32; 2], Vec3) -> Vec3) {
    for (light, seed) in lights.iter().zip(1..) {
        for spark in light.sparks(tick, seed) {
            flash(out, mem, look(light.sprite.into()), &spark, 1., project(light.at, spark.at + Vec3::Y * light.height as f32));
        }
    }
}
/// How far the feet of a spike are from its middle, of its height.
const SPIKE: f32 = 409. / 1536.;
/// What a spell looks like.
pub fn spell(out: &mut Frame, mem: &Vram, unit: f32, p: &Projectile, project: impl Fn(Vec3) -> Vec3) {
    let look = look(p.look);
    for (at, width) in p.puffs() {
        flash(out, mem, look, &Spark { at, width: Width::World(width), light: 128 }, unit, project(at));
    }
    for spike in p.spikes() {
        // (four sides without a floor, 0x800839e8)
        let top = project(spike.at + Vec3::Y * spike.height);
        let feet = [-Vec3::Z, -Vec3::X, Vec3::Z, Vec3::X].map(|way| project(spike.at + way * spike.height * SPIKE));
        let near = project(spike.at).z;
        if [top].iter().chain(&feet).all(|p| p.z > 1.) && spike.height > 0. {
            for i in 0..4 {
                let side = [top, feet[i], feet[(i + 1) % 4]].map(Vec3::truncate);
                let light = if (side[1] - side[0]).perp_dot(side[2] - side[0]) < 0. { 255 } else { 128 };
                out.glass(side, [0, light, light], near);
            }
        }
        for spark in spike.sparks() {
            flash(out, mem, raster::GLOW, &spark, unit, project(spark.at));
        }
    }
    if let Some((wide, seed)) = p.ball() {
        // (0x80081664: it flickers, and is dark around its light)
        let at = project(p.pos);
        if at.z > 1. {
            let size = (wide * (0.75 + seed as f32 / 512.) * unit * 512. / at.z) as i32;
            out.shadow(mem, self::look(57), [at.x as i32 - size / 2, at.y as i32 - size / 2], size, at.z);
            out.spark(mem, raster::EMBER, [at.x as i32 - size / 4, at.y as i32 - size / 4], size / 2, [64, 64, 128], at.z);
        }
        for [a, b] in p.arcs() {
            let [a, b] = [a, b].map(&project);
            if a.z > 1. && b.z > 1. {
                out.line(a.truncate(), b.truncate(), [255; 4], a.z.min(b.z));
            }
        }
    }
    if let Some(beam) = p.beam() {
        let from = project(beam.from);
        flash(out, mem, look, &Spark { at: beam.from, width: Width::World(beam.glow), light: 128 }, unit, from);
        // (as far as it can be on the screen)
        let mut ends = (1..=16).rev().map(|i| project(beam.from.lerp(beam.to, i as f32 / 16.)));
        let end = ends.find(|p| p.z > 1. && p.x.abs() < 1024.).filter(|_| beam.half > 0. && from.z > 1.);
        if let Some(to) = end {
            let near = from.z.min(to.z);
            out.band(from.truncate(), to.truncate(), ((beam.half * unit * 512. / near) as i32).max(1), near);
        }
    }
    let bolt = p.bolt();
    let ends = || bolt.iter().map(|b| b.ends.map(&project));
    if !bolt.is_empty() && ends().flatten().all(|p| p.z > 1.) {
        // (all of it as far as its middle, 0x8008204c)
        let near = ends().map(|e| e[1].z).sum::<f32>() / bolt.len() as f32;
        for (branch, [from, to]) in bolt.iter().zip(ends()) {
            out.bolt([from.truncate(), to.truncate()], branch.light, near);
        }
    }
}
/// An opponent on the map of a dungeon.
pub fn flame(out: &mut Frame, mem: &Vram, walker: &Walker, tick: u32, seed: usize, project: impl Fn([i32; 2], Vec3) -> Vec3) {
    let look = if walker.walks() { raster::EMBER } else { raster::SPARK };
    for (at, spark) in walker.flame(tick, seed as u32) {
        flash(out, mem, look, &spark, 1., project(at, spark.at));
    }
}

/// Where a letter of the names is on the sheet, how wide it is, and how far the next one is from it.
fn glyph(c: char) -> (u8, u8, i32, i32) {
    match c {
        'A' => (204, 40, 12, 12),
        'B' => (232, 40, 16, 11),
        'C' => (0, 56, 16, 10),
        'D' => (16, 56, 16, 11),
        'E' => (32, 56, 16, 11),
        'F' => (56, 56, 16, 10),
        'G' => (72, 56, 16, 10),
        'H' => (88, 56, 16, 11),
        'I' => (132, 56, 8, 6),
        'J' => (140, 56, 16, 10),
        'K' => (156, 56, 16, 11),
        'L' => (172, 56, 16, 10),
        'M' => (204, 56, 20, 15),
        'N' => (232, 56, 16, 11),
        'O' => (0, 75, 16, 11),
        'P' => (16, 75, 16, 11),
        'Q' => (32, 75, 16, 11),
        'R' => (60, 75, 16, 12),
        'S' => (76, 75, 16, 11),
        'T' => (104, 75, 12, 9),
        'U' => (116, 75, 16, 11),
        'V' => (132, 75, 12, 10),
        'W' => (144, 75, 20, 15),
        'X' => (164, 75, 16, 12),
        'Y' => (180, 75, 12, 10),
        'Z' => (192, 75, 16, 10),
        '0'..='9' => (48 + 16 * (c as i32 - '0' as i32) as u8, 40, 16, 11),
        '&' => (216, 40, 16, 11),
        '!' => (48, 56, 8, 6),
        '\'' => (104, 56, 8, 5),
        ':' => (124, 56, 8, 6),
        ',' => (187, 56, 8, 6),
        '.' => (196, 56, 8, 6),
        '-' => (224, 56, 8, 8),
        '?' => (48, 75, 12, 10),
        '/' => (92, 75, 12, 9),
        _ => (0, 0, 0, 6), // (a space)
    }
}
pub fn name(out: &mut Frame, mem: &Vram, name: &str, x: i32, y: i32, right: bool, tint: [u8; 3]) {
    let mut x = if right { x - name.chars().map(|c| glyph(c).3).sum::<i32>() - 1 } else { x };
    for c in name.chars() {
        let (u, v, w, step) = glyph(c);
        out.sprite(mem, Page { page: 28, clut: 349 * 64 + 51 }, [x, y], [u, v], [w, 16], tint);
        x += step;
    }
}

pub fn status(p: &mut Painter, view: [f32; 2], m: &Menu, round: &Round, f: &Fight, paused: bool) {
    let scale = (view[1] / 480.).min(view[0] / 640.);
    let r = Rect::centered(view.map(|v| v / 2.), scale * 640., scale * 480.);
    let mut label = |x: f32, y: f32, t: &str| {
        for (d, c) in [(1.3, BLACK), (0., WHITE)] {
            p.mono([r.x + (x + d) * scale, r.y + (y + d) * scale], t, 15. * scale, c);
        }
    };
    match m.mode {
        Mode::Training => {
            label(33., 30., &format!("Motion  {:03}   Frame {:02}", f.players[0].id, f.players[0].frame));
            label(33., 53., &format!("Damage  {}   Total {}", round.damage, round.total));
            label(33., 76., &format!("Combo   {}   Buttons {:04b}", round.combo, round.input.buttons & 15));
            label(446., 32., DUMMIES[m.dummy]);
            if !paused {
                label(33., 432., "START   Training controls");
            }
        }
        Mode::Quest | Mode::Tournament | Mode::Replay | Mode::Demo | Mode::Vs => {}
    }
}

#[cfg(test)]
#[test]
#[ignore = "needs OK_TOBAL2_EXPORT"]
fn all_names_can_be_written() -> anyhow::Result<()> {
    let path = std::env::var_os("OK_TOBAL2_EXPORT").ok_or_else(|| anyhow::anyhow!("set OK_TOBAL2_EXPORT"))?;
    for fighter in crate::rules::fight::catalog(std::path::Path::new(&path))? {
        let missing: String = fighter.name.chars().filter(|&c| c != ' ' && glyph(c).2 == 0).collect();
        assert!(missing.is_empty(), "{}: {missing}", fighter.name);
    }
    Ok(())
}
