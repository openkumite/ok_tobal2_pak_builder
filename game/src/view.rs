//! Present a single nearest-filtered console frame on the whole screen of any host. The game's 4:3 picture keeps its
//! size in the middle, and a wider screen shows more of the arena on both sides.
use super::{
    art::Art,
    frame::MatchScene,
    hud,
    menu::{Menu, Screen},
    paint::{Painter, Rect, BLACK},
    raster::{Pixel, H},
};
use crate::opening::Cue;
use crate::rules::fight::Fight;
use anyhow::Result;
use kumite_sdk::Draw;
use std::path::Path;

/// Ticks the picture takes to go dark before another one is loaded (0x800208c4): a black tile is drawn over what is
/// held on two of every four, and each takes 8 of 255 away.
pub const FADE: u8 = 64;
/// How much of a color is gone after so many ticks of [`FADE`].
fn taken(ticks: u8) -> u8 {
    (ticks / 4 * 2 + (ticks % 4).min(2)).saturating_mul(8)
}

/// What was drawn last, for the way out of it.
#[derive(Default)]
struct Shown {
    pixels: Vec<Pixel>,
    shapes: Vec<Draw>,
}

pub struct Scene {
    game: MatchScene,
    art: Art,
    shown: Shown,
}
impl Scene {
    pub fn new(root: &Path, f: &Fight) -> Result<Self> {
        let mut scene = Self { game: MatchScene::load(root)?, art: Art::load(root)?, shown: Shown::default() };
        scene.select(root, f, 632)?;
        Ok(scene)
    }
    pub fn select(&mut self, root: &Path, f: &Fight, id: usize) -> Result<()> {
        self.game.environment(root, id)?;
        self.game.select(root, f)
    }
    /// How far below the ring the ground of the stage is.
    pub fn depth(&self) -> Option<i32> {
        self.game.stage.depth
    }
    pub fn star(&mut self, root: &Path, p: &crate::rules::fight::Fighter, pose: Option<usize>) -> Result<()> {
        self.game.star(root, p, pose)
    }
    pub fn field(&mut self, root: &Path, menu: &Menu) -> Result<()> {
        self.game.field(root, menu)
    }
    pub fn paint(&mut self, p: &mut Painter, view: [f32; 2], f: &Fight, menu: &Menu, paused: bool, cue: Cue, tick: u32) {
        self.game.resize(width(view));
        self.game.say(hud::Captions::of(menu, f.winner, paused, tick));
        let pixels = if menu.screen == Screen::Battle { self.game.battle(f, menu, cue) } else { self.game.menu(&mut self.art, menu, f, tick) };
        let screen = present(p, view, pixels);
        if menu.screen == Screen::Battle && menu.training() && paused {
            hud::controls(p, screen);
        }
    }
    pub fn show(&mut self, p: &mut Painter, view: [f32; 2], show: &crate::show::Show) {
        self.game.resize(width(view));
        present(p, view, self.game.show(&mut self.art, show));
    }
    /// Keep what [`Self::paint`] and all after it drew.
    pub fn keep(&mut self, p: &Painter) {
        self.shown.shapes.clone_from(&p.0);
        self.shown.pixels.clear();
    }
    /// The picture before, on its way to black.
    pub fn fade(&mut self, p: &mut Painter, ticks: u8) {
        let less = taken(ticks);
        if self.shown.pixels.is_empty() {
            self.shown.pixels = self.game.picture().to_vec();
        }
        let dark: Vec<_> = self.shown.pixels.iter().map(|&[r, g, b, a]| [r.saturating_sub(less), g.saturating_sub(less), b.saturating_sub(less), a]).collect();
        kumite_sdk::texture(0, [(dark.len() / H) as u32, H as u32], false, dark.as_flattened());
        p.0.clone_from(&self.shown.shapes);
        for shape in &mut p.0 {
            if let Draw::Rect { color, .. } | Draw::Text { color, .. } = shape {
                color[..3].iter_mut().for_each(|c| *c = c.saturating_sub(less));
            }
        }
    }
    pub fn party(&mut self, p: &mut Painter, view: [f32; 2], root: &Path, party: &super::party::Party, m: &Menu) -> Result<()> {
        self.game.resize(width(view));
        let pixels = self.game.party_frame(root, party, &mut self.art)?;
        let screen = present(p, view, pixels);
        party.overlay(p, m, screen);
        Ok(())
    }
}
/// The console's pixels on a line: 512 are as wide as 4:3 of the height.
fn width(view: [f32; 2]) -> usize {
    let wide = 0.8 * H as f32 * view[0] / view[1].max(1.);
    // (three times as wide as high is the most that is worth drawing)
    2 * (wide.clamp(512., 1152.) / 2.).round() as usize
}
/// The game's own 4:3 screen, which the menus are laid out in.
fn present(p: &mut Painter, view: [f32; 2], pixels: &[Pixel]) -> Rect {
    let columns = pixels.len() / H;
    kumite_sdk::texture(0, [columns as u32, H as u32], false, pixels.as_flattened());
    let aspect = columns as f32 / (0.8 * H as f32);
    let h = view[1].min(view[0] / aspect);
    let center = view.map(|v| v / 2.);
    p.rect(Rect { x: 0., y: 0., w: view[0], h: view[1] }, 0., BLACK);
    p.image(0, Rect::centered(center, h * aspect, h));
    Rect::centered(center, h * 4. / 3., h)
}

#[cfg(test)]
#[test]
fn the_picture_is_black_when_the_next_one_comes() {
    assert_eq!([0, 1, 2, 3, 4, 5].map(taken), [0, 8, 16, 16, 16, 24]);
    assert_eq!((taken(FADE - 4), taken(FADE)), (240, 255));
}
#[cfg(test)]
#[test]
fn a_phone_is_filled_and_a_tall_window_keeps_the_games_shape() {
    assert_eq!([[640., 480.], [2400., 1080.], [1920., 1080.], [500., 900.], [5000., 500.]].map(width), [512, 854, 682, 512, 1152]);
}
