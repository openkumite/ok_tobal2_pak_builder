//! Title and selection screens drawn in the game's 512×480 coordinate space.
use super::{
    frame::MenuStage,
    hud,
    menu::{Menu, Screen, DUMMIES, TITLES},
    raster::{Frame, Page, W},
};
use crate::movie;
use crate::rules::{
    fight::{QUEST_START, STARTERS},
    quest::{CLOCK, LEVELS},
};
use crate::setup::{BUTTONS, DEEDS};
use anyhow::Result;
use ok_tobal2_converter::vram::Vram;
use std::path::Path;

pub struct Art {
    logo: Vram,
    title: MenuStage,
    select: MenuStage,
}
const WHITE: [u8; 3] = [128; 3];
const SILVER: [u8; 3] = [217, 216, 224];
impl Art {
    pub fn load(root: &Path) -> Result<Self> {
        let mut logo = Vram::default();
        for id in [1089, 1093, 1097] {
            logo.hud(id, &kumite_fs::read(&root.join(format!("raw/{id}.bin")))?)?;
        }
        Ok(Self { logo, title: MenuStage::load(root, 635)?, select: MenuStage::load(root, 636)? })
    }
    pub fn title_stage(&mut self, out: &mut Frame) {
        self.title.draw(out);
    }
    pub fn selection_stage(&mut self, out: &mut Frame) {
        self.select.draw(out);
    }
    pub fn draw(&mut self, out: &mut Frame, mem: &Vram, m: &Menu, tick: u32) {
        if m.screen == Screen::Select {
            if m.training() { &mut self.title } else { &mut self.select }.draw(out);
            selection(out, mem, m, tick);
        } else {
            self.title.draw(out);
            if matches!(m.screen, Screen::Title | Screen::Champion) {
                title(out, &self.logo, m, tick);
            } else {
                panel(out, mem, m);
            }
        }
    }
}
fn dark(out: &mut Frame, x: usize, y: usize, w: usize, h: usize) {
    for y in y..y + h {
        for px in &mut out.row(x, y)[..w] {
            for c in &mut px[..3] {
                *c = (*c / 2) + 8
            }
        }
    }
}
fn title(out: &mut Frame, mem: &Vram, m: &Menu, tick: u32) {
    // The two halves of the logo have different bit depths.
    let drift = (tick as f32 * 0.035).sin() * 1.8;
    for (x, page, clut) in [(79, 14, 16574), (256, 158, 32736)] {
        for y in 0..241 {
            for col in 0..177 {
                let pixel = mem.texel(page, clut, (col * 188 / 177) as u8, (y * 256 / 241) as u8);
                if pixel != 0 {
                    out.row(x + col, y + 49 + (drift + 2.) as usize - 2)[0] = super::raster::shade(pixel, [121; 3], 0);
                }
            }
        }
    }
    dark(out, 132, 296, 248, 114);
    if m.screen == Screen::Champion {
        text(out, 181, 313, "CHAMPION", [181, 255, 126]);
        hud::name(out, mem, m.name(m.picks[0].slot), 185, 348, false, [255, 179, 60]);
        text(out, 210, 382, "START", SILVER);
    } else {
        let active = m.title;
        dark(out, 146, 297 + 18 * active, 220, 18);
        for (i, label) in TITLES.iter().enumerate() {
            let y = 299 + 18 * i;
            let color = if active == i { [175, 255, 132] } else { SILVER };
            text(out, 182, y, label, color);
        }
        let y = 299 + 18 * active;
        for h in 0..7 {
            out.rect([150, y + h, 2 + h * 2, 1], [245; 3]);
            out.rect([150, y + 13 - h, 2 + h * 2, 1], [245; 3]);
        }
    }
    for (x, w, h, u, v, clut) in [(179, 220, 25, 0, 0, 17214), (288, 24, 24, 0, 28, 16702), (104, 24, 25, 32, 28, 16958)] {
        out.sprite(mem, Page { page: 13, clut }, [x, 420], [u, v], [w, h], WHITE);
    }
    for (x, u) in [(128, 60), (139, 188), (150, 188), (161, 156)] {
        out.sprite(mem, Page { page: 28, clut: 22387 }, [x, 424], [u, 40], [16, 16], WHITE);
    }
}
fn selection(out: &mut Frame, mem: &Vram, m: &Menu, tick: u32) {
    for (x, u, v) in [
        (43, 184, 88),
        (69, 96, 128),
        (97, 56, 88),
        (125, 56, 212),
        (153, 56, 88),
        (181, 184, 88),
        (207, 136, 212),
        (235, 0, 128),
        (261, 56, 212),
        (309, 84, 212),
        (337, 0, 128),
        (363, 60, 168),
        (389, 0, 128),
        (415, 184, 88),
        (441, 136, 212),
    ] {
        out.sprite(mem, Page { page: 29, clut: 22385 }, [x, 44], [u, v], [28, 40], [55, 137, 255]);
    }
    let choices = m.choices();
    for i in 0..if m.versus() || (m.training() && m.locked[0]) { 2 } else { 1 } {
        if m.locked[i] {
            continue;
        }
        let pick = m.picks[i];
        let start = m.first[i];
        let left = i * 256;
        for j in 0..4 {
            let slot = choices[(start + j) % choices.len()];
            let x = left + 8 + 60 * j;
            if let Some(fighter) = STARTERS.get(slot) {
                out.sprite(mem, Page { page: 141, clut: fighter.palette_row * 64 }, [x as i32, 100], fighter.portrait, [56, 70], WHITE);
            } else {
                out.rect([x, 100, 56, 70], [9, 10, 89]);
                let id = if slot >= QUEST_START { slot - QUEST_START + 1 } else { slot };
                text(out, x + 3, 126, &format!("{id:03}"), [255, 213, 55]);
                hud::name(out, mem, &m.name(slot).chars().take(4).collect::<String>(), x as i32 + 4, 148, false, SILVER);
            }
            if pick.slot == slot {
                let color = if tick % 30 < 8 { [255, 213, 20] } else { [255, 30, 12] };
                for rect in [[x, 100, 56, 2], [x, 168, 56, 2], [x, 100, 2, 70], [x + 54, 100, 2, 70]] {
                    out.rect(rect, color)
                }
            }
        }
        for (x, u, v, clut) in [(6, 224, 0, 19253), (228, 176, 20, 19254)] {
            out.sprite(mem, Page { page: 61, clut }, [left as i32 + x, 85], [u, v], [16, 13], WHITE);
        }
        let x = left + 6;
        out.rect([x, 184, 242, 70], [179, 180, 191]);
        out.rect([x + 1, 185, 240, 68], [245; 3]);
        for line in 0..66 {
            out.rect([x + 2, 186 + line, 238, 1], [0, 0, 187 - line as u8 * 2]);
        }
        text(out, x + 8, 191, if m.training() && i == 1 { "OPPONENT" } else { "Pick Fighter" }, SILVER);
        text(
            out,
            x + 8,
            211,
            if m.roster.get(pick.slot).is_some_and(|c| c.models[0] == c.models[1]) {
                "QUEST"
            } else if pick.alternate {
                "COSTUME 2"
            } else {
                "Up-Costume 2"
            },
            SILVER,
        );
        hud::name(out, mem, m.name(pick.slot), left as i32 + 10, 232, false, [182, 240, 28]);
        if !m.versus() {
            continue;
        }
        let x = if i == 0 { 48 } else { 334 };
        out.rect([x - 4, 386, 140, 20], [116; 3]);
        for step in (0..132).step_by(16) {
            out.sprite(mem, Page { page: 29, clut: 276 * 64 + 55 }, [(x + step) as i32, 390], [144, 32], [(132 - step).min(16) as i32, 12], WHITE);
        }
        for (j, u) in [76, 124, 140].into_iter().enumerate() {
            out.sprite(mem, Page { page: 28, clut: 22387 }, [if i == 0 { 191 } else { 288 } + 11 * j as i32, 390], [u, 40], [16, 16], if i == 0 { [255, 55, 55] } else { [0, 100, 255] });
        }
    }
}
// Small monospaced labels keep the same advance on every host. The
// English patch uses a different alphabet from the fighter-name atlas.
/// The color of a text at its top and at its bottom.
#[derive(Clone, Copy)]
pub(super) struct Ink([[u8; 3]; 2]);
impl Ink {
    /// The line of a menu that is chosen (0x800c5000).
    pub const CHOSEN: Self = Self([[255; 3], [255, 0, 0]]);
}
impl From<[u8; 3]> for Ink {
    /// (0x800c4f50: one and a half times as bright at the top, half as bright at the bottom)
    fn from(color: [u8; 3]) -> Self {
        Self([color.map(|c| (u16::from(c) * 3 / 2).min(255) as u8), color.map(|c| c / 2)])
    }
}
pub(super) fn text(out: &mut Frame, x: usize, y: usize, s: &str, color: impl Into<Ink>) {
    label(out, x, y, s, color.into(), 17);
}

pub(super) fn small(out: &mut Frame, x: usize, y: usize, s: &str, color: [u8; 3]) {
    label(out, x, y, s, Ink([color; 2]), 9);
}

fn label(out: &mut Frame, x: usize, y: usize, s: &str, Ink([top, bottom]): Ink, step: usize) {
    let width = step / 8;
    for (i, c) in s.chars().enumerate() {
        if x + step * i + width * 7 > W {
            break;
        }
        let rows = match c {
            'A' => [28, 34, 65, 65, 127, 65, 65],
            'B' => [126, 65, 65, 126, 65, 65, 126],
            'C' => [62, 65, 64, 64, 64, 65, 62],
            'D' => [124, 66, 65, 65, 65, 66, 124],
            'E' => [127, 64, 64, 124, 64, 64, 127],
            'F' => [127, 64, 64, 124, 64, 64, 64],
            'G' => [62, 65, 64, 71, 65, 65, 62],
            'H' => [65, 65, 65, 127, 65, 65, 65],
            'I' => [8; 7],
            'J' => [31, 4, 4, 4, 4, 68, 56],
            'L' => [64, 64, 64, 64, 64, 64, 127],
            'W' => [65, 65, 65, 73, 73, 85, 34],
            'X' => [65, 34, 20, 8, 20, 34, 65],
            'Z' => [127, 2, 4, 8, 16, 32, 127],
            '%' => [99, 100, 8, 16, 38, 70, 0],
            '/' => [1, 2, 4, 8, 16, 32, 64],
            '0' => [62, 65, 67, 73, 97, 65, 62],
            '1' => [8, 24, 8, 8, 8, 8, 28],
            '3' => [126, 1, 1, 62, 1, 1, 126],
            '4' => [6, 10, 18, 34, 127, 2, 2],
            '5' => [127, 64, 64, 126, 1, 1, 126],
            '6' => [62, 64, 64, 126, 65, 65, 62],
            '7' => [127, 1, 2, 4, 8, 16, 32],
            '8' => [62, 65, 65, 62, 65, 65, 62],
            '9' => [62, 65, 65, 63, 1, 1, 62],
            'K' => [65, 66, 76, 112, 76, 66, 65],
            'M' => [65, 99, 85, 73, 65, 65, 65],
            'N' => [65, 97, 81, 73, 69, 67, 65],
            'O' => [62, 65, 65, 65, 65, 65, 62],
            'P' => [126, 65, 65, 126, 64, 64, 64],
            'Q' => [62, 65, 65, 65, 69, 66, 61],
            'R' => [126, 65, 65, 126, 68, 66, 65],
            'S' => [62, 65, 64, 62, 1, 65, 62],
            'T' => [127, 8, 8, 8, 8, 8, 8],
            'U' => [65, 65, 65, 65, 65, 65, 62],
            'V' => [65, 65, 65, 34, 34, 20, 8],
            'Y' => [65, 65, 34, 20, 8, 8, 8],
            'i' => [8, 0, 24, 8, 8, 8, 28],
            'c' => [0, 0, 30, 33, 32, 33, 30],
            'k' => [32, 32, 34, 36, 56, 36, 34],
            'g' => [0, 0, 30, 34, 30, 2, 28],
            'h' => [32, 32, 46, 49, 33, 33, 33],
            't' => [0, 16, 60, 16, 16, 17, 14],
            'e' => [0, 0, 30, 33, 63, 32, 30],
            'r' => [0, 0, 46, 49, 32, 32, 32],
            'p' => [0, 0, 62, 33, 62, 32, 32],
            'o' => [0, 0, 30, 33, 33, 33, 30],
            's' => [0, 0, 31, 32, 30, 1, 62],
            'u' => [0, 0, 33, 33, 33, 35, 29],
            'm' => [0, 0, 118, 73, 73, 73, 73],
            '2' => [62, 65, 1, 6, 24, 32, 127],
            '-' => [0, 0, 0, 62, 0, 0, 0],
            '!' => [8, 8, 8, 8, 8, 0, 8],
            '?' => [62, 65, 2, 4, 8, 0, 8],
            '.' => [0, 0, 0, 0, 0, 12, 12],
            ':' => [0, 8, 8, 0, 8, 8, 0],
            ',' => [0, 0, 0, 0, 0, 8, 16],
            '>' => [64, 32, 16, 8, 16, 32, 64],
            '+' => [0, 8, 8, 62, 8, 8, 0],
            '\'' => [8, 8, 16, 0, 0, 0, 0],
            'a' => [0, 0, 30, 1, 31, 33, 31],
            'b' => [32, 32, 46, 49, 33, 49, 46],
            'd' => [1, 1, 29, 35, 33, 35, 29],
            'f' => [7, 8, 8, 30, 8, 8, 8],
            'j' => [2, 0, 6, 2, 2, 18, 12],
            'l' => [24, 8, 8, 8, 8, 8, 28],
            'n' => [0, 0, 46, 49, 33, 33, 33],
            'q' => [0, 0, 29, 35, 29, 1, 1],
            'v' => [0, 0, 65, 65, 34, 20, 8],
            'w' => [0, 0, 65, 73, 73, 85, 34],
            'x' => [0, 0, 34, 20, 8, 20, 34],
            'y' => [0, 0, 33, 33, 31, 1, 30],
            'z' => [0, 0, 63, 2, 12, 16, 63],
            _ => [0; 7],
        };
        for (j, row) in rows.into_iter().enumerate() {
            let color = std::array::from_fn(|c| ((usize::from(top[c]) * (6 - j) + usize::from(bottom[c]) * j) / 6) as u8);
            for k in 0..7 {
                if row & (64 >> k) != 0 {
                    let x = x + step * i + width * k;
                    let y = y + 2 * j;

                    out.rect([x, y, width, 2], color);
                }
            }
        }
    }
}

const ACTIVE: [u8; 3] = [181, 255, 126];
const GOLD: [u8; 3] = [255, 199, 64];
/// Where the picture is, and colors to see it by (0x80054ac0).
fn adjust(out: &mut Frame, at: [i32; 2]) {
    for (i, (name, v)) in ["X", "Y"].into_iter().zip(at).enumerate() {
        text(out, 150, 140 + 30 * i, name, SILVER);
        text(out, 250, 140 + 30 * i, &format!("{v:>3}"), ACTIVE);
    }
    for i in 0..8 {
        let on = |bit: usize| if i & bit == 0 { 255 } else { 0 };
        out.rect([64 + 48 * i, 222, 48, 70], [on(2), on(4), on(1)]);
    }
    for i in 0..32 {
        out.rect([64 + 12 * i, 300, 12, 50], [i as u8 * 8; 3]);
    }
    text(out, 98, 380, "START", GOLD);
    text(out, 210, 380, "DONE", SILVER);
}
fn panel(out: &mut Frame, mem: &Vram, m: &Menu) {
    let p = &m.progress;
    let heading = match m.screen {
        Screen::Quest | Screen::Replace => "QUEST",
        Screen::Explore => return,
        Screen::Setup => "SETTING",
        Screen::Collection => "MONSTER LIST",
        Screen::Movies => "MOVIE",
        Screen::Controls => "CONTROLLER",
        Screen::Adjust => "SCREEN ADJUST",
        Screen::Card => "MEMORY CARD",
        _ => "OPTION MODE",
    };
    let x = (W - heading.len() * 17) / 2;
    text(out, x + 2, 71, heading, [8, 26, 69]);
    text(out, x, 69, heading, [167, 235, 255]);
    dark(out, 54, 111, 404, 310);
    if m.screen == Screen::Collection {
        for j in 0..10 {
            let k = (m.cursor / 10) * 10 + j;
            let slot = QUEST_START + k;
            if slot >= m.roster.len() {
                break;
            }
            let y = 130 + 26 * j;
            let color = if k == m.cursor {
                dark(out, 65, y - 4, 382, 23);
                ACTIVE
            } else {
                SILVER
            };
            let seen = p.seen.contains(&slot);
            let got = p.available(slot);
            text(out, 84, y, &format!("{:03}", k + 1), color);
            if got || seen {
                hud::name(out, mem, m.name(slot), 155, y as i32, false, color);
            } else {
                text(out, 156, y, "---", color);
            }
            if got || seen {
                text(out, 408, y, if got { "C" } else { "F" }, GOLD);
            }
        }
        text(out, 75, 392, "F FOUGHT   C CAPTURED", SILVER);
        return;
    }
    if m.screen == Screen::Adjust {
        return adjust(out, p.shift);
    }
    let none = "NONE".to_owned();
    let items = match m.screen {
        Screen::Setup => vec![
            ("DIFFICULTY", LEVELS[p.difficulty].to_owned()),
            ("ROUND", format!("{} SET", p.rounds)),
            ("TIME", if CLOCK[p.clock] == 0 { none.clone() } else { CLOCK[p.clock].to_string() }),
            ("RECOVERY", if p.recovery == 0 { none } else { format!("{}%", p.recovery * 10) }),
            ("SOUND", if p.mono { "MONO" } else { "STEREO" }.into()),
            ("EXIT", String::new()),
        ],
        Screen::Quest => vec![("NEW GAME", String::new()), ("CONTINUE", String::new()), ("EXIT", String::new())],
        Screen::Movies => vec![(movie::hero(m.film).map_or_else(|| movie::NAMES[m.film], |slot| m.name(slot)), String::new()), ("EXIT", String::new())],
        Screen::Controls => {
            let deeds = p.buttons[m.side].map(|deed| DEEDS[usize::from(deed)].to_owned());
            let buttons = BUTTONS.into_iter().zip(deeds);
            [("PLAYER", format!("{}", m.side + 1))].into_iter().chain(buttons).chain([("RESET", String::new()), ("EXIT", String::new())]).collect()
        }
        Screen::Card => vec![("SAVE", String::new()), ("LOAD", String::new()), ("EXIT", String::new())],
        Screen::Replace => vec![("REPLACE QUEST", String::new()), ("CANCEL", String::new())],
        _ => vec![
            ("GAME SETUP", String::new()),
            ("REPLAY", if p.replay.is_none() { none.clone() } else { "VS".into() }),
            ("MONSTER LIST", String::new()),
            ("TRAINING", DUMMIES[m.dummy].to_owned()),
            ("MOVIE", if m.movies { String::new() } else { none }),
            ("CONTROLLER", String::new()),
            ("SCREEN ADJUST", String::new()),
            ("MEMORY CARD", String::new()),
            ("TITLE SCREEN", String::new()),
        ],
    };
    let step = if items.len() > 8 { 31 } else { 34 };
    for (i, (label, value)) in items.into_iter().enumerate() {
        let y = 134 + i * step;
        let disabled = match m.screen {
            Screen::Quest => i < 2 && (!m.adventure.available || !m.full() || (i == 1 && p.quest.is_none())),
            Screen::Options => (i == 1 && p.replay.is_none()) || (i == 4 && !m.movies),
            _ => false,
        };
        if m.cursor == i {
            dark(out, 62, y - 5, 386, 25);
            for j in 0..7 {
                out.rect([72, y + j, 2 + 2 * j, 1], GOLD);
                out.rect([72, y + 13 - j, 2 + 2 * j, 1], GOLD);
            }
        }
        let color = if disabled {
            [142; 3]
        } else if i == m.cursor {
            ACTIVE
        } else {
            SILVER
        };
        text(out, 98, y, label, color);
        text(out, 435 - value.len() * 17, y, &value, color);
    }
    if m.screen == Screen::Card {
        text(out, 83, 346, m.card.line(), GOLD);
    }
    if m.screen == Screen::Quest {
        if !m.full() || !m.adventure.available {
            text(out, 83, 346, "CONVERT DISC AGAIN", GOLD);
            text(out, 83, 374, "FOR QUEST DATA", SILVER);
        } else if let Some(q) = &p.quest {
            hud::name(out, mem, m.name(q.hero), 96, 338, false, GOLD);
            text(out, 97, 367, q.whereabouts(), ACTIVE);
        }
    }
}
