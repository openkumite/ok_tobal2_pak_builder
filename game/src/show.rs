//! What there is to see before a new Quest and after a tournament: a picture, who made the game, and the best times
//! (0x8001b978, 0x8007cca4 and 0x80014954 of SLPM-86033).
use crate::{
    movie::Movie,
    raster::{Frame, Page, H},
    sound::{self, Song},
    times::{Noise, Table},
};
use anyhow::Result;
use kumite_sdk::Key;
use ok_tobal2_converter::{
    staff::{self, Big, Piece, Roll},
    vram::Vram,
};
use std::path::Path;

/// Ticks of the picture. In the last ones it is dark.
const PROLOGUE: usize = 320;
/// When it begins to go.
const GOES: usize = 129;
/// How bright a texture is as it is.
const FULL: usize = 128;

enum Scene {
    Prologue([Piece; 4]),
    Staff(Roll),
    Times(Table, Box<Big>),
    Movie(Movie),
}
/// Which one it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Prologue,
    Staff,
    Times,
    /// Its number.
    Movie(usize),
}
pub struct Show {
    scene: Scene,
    mem: Vram,
    tick: usize,
}
impl Show {
    fn new(scene: Scene, mem: Vram) -> Self {
        Self { scene, mem, tick: 0 }
    }
    /// None: the pak is older than this.
    pub fn prologue(root: &Path) -> Result<Option<Self>> {
        let Some([picture]) = files(root, [raw(staff::PROLOGUE)])? else { return Ok(None) };
        let (parts, mem) = staff::prologue(&picture)?;
        Ok(Some(Self::new(Scene::Prologue(parts), mem)))
    }
    /// None: the pak is older than this.
    pub fn staff(root: &Path) -> Result<Option<Self>> {
        let Some([places, letters, text]) = files(root, [staff::FILE.into(), raw(staff::LETTERS), raw(staff::RECORD)])? else { return Ok(None) };
        Ok(Some(Self::new(Scene::Staff(Roll::read(&places, &text)?), staff::letters(&letters)?)))
    }
    /// None: the pak is older than this.
    pub fn times(root: &Path, table: Table) -> Result<Option<Self>> {
        let Some([steps, letters]) = files(root, [staff::TIMES_FILE.into(), raw(staff::TIMES)])? else { return Ok(None) };
        Ok(Some(Self::new(Scene::Times(table, Box::new(Big::read(&steps, &letters)?)), Vram::default())))
    }
    /// None: the pak has no movies.
    pub fn movie(root: &Path, number: usize) -> Option<Self> {
        Some(Self::new(Scene::Movie(Movie::open(root, number)?), Vram::default()))
    }
    /// Whether a movie did not play to its end.
    pub fn stopped(&self) -> bool {
        matches!(&self.scene, Scene::Movie(m) if m.stopped)
    }
    pub fn kind(&self) -> Kind {
        match &self.scene {
            Scene::Prologue(_) => Kind::Prologue,
            Scene::Staff(_) => Kind::Staff,
            Scene::Times(..) => Kind::Times,
            Scene::Movie(m) => Kind::Movie(m.number),
        }
    }
    /// The row and the letters of the one who signs.
    pub fn signed(&self) -> Option<(usize, [u8; 3])> {
        match &self.scene {
            Scene::Times(table, _) => table.signed(),
            _ => None,
        }
    }
    pub fn song(&self) -> Song {
        match &self.scene {
            Scene::Times(table, _) if table.signed().is_some() => sound::ENDING_SONG,
            Scene::Times(..) => sound::TITLE_SONG,
            Scene::Prologue(_) => Song::Disc(staff::PROLOGUE_SONG),
            Scene::Staff(_) => Song::Once(staff::SONG),
            Scene::Movie(m) => Song::Movie(m.number),
        }
    }
    /// One tick, with the keys pressed in it and the direction that is held, and whether its song plays. False if it is
    /// over.
    pub fn step(&mut self, keys: &[Key], way: Option<Key>, heard: bool, mut play: impl FnMut(u16)) -> bool {
        self.tick += 1;
        let start = keys.contains(&Key::Start);
        match &mut self.scene {
            Scene::Prologue(_) => self.tick < PROLOGUE,
            Scene::Staff(roll) => self.tick < roll.len() && !start,
            Scene::Movie(m) => m.step(heard, start || keys.contains(&Key::Back)),
            Scene::Times(table, _) => {
                let mut said = |noise: Option<Noise>| match noise {
                    Some(Noise::Turn) => play(sound::CURSOR),
                    Some(Noise::Set) => play(sound::LETTER),
                    None => {}
                };
                keys.iter().for_each(|key| said(table.key(*key)));
                // (after a demonstration any key ends it)
                let start = start || (table.signed().is_none() && !keys.is_empty());
                table.step(way, start).map(said).is_some()
            }
        }
    }
    /// The times are before the room of the title.
    pub fn draw(&self, out: &mut Frame, room: impl FnOnce(&mut Frame)) {
        if let Scene::Movie(m) = &self.scene {
            return m.draw(out);
        }
        if self.kind() == Kind::Times {
            room(out);
        } else {
            out.fill(0, H, [0; 3]);
        }
        if let Scene::Times(table, big) = &self.scene {
            return table.draw(out, big);
        }
        let mut put = |p: Piece, light: usize| {
            out.sprite(&self.mem, Page { page: p.page, clut: p.clut }, p.at, p.uv, p.size, [light as u8; 3]);
        };
        match &self.scene {
            Scene::Prologue(parts) => {
                let light = (4 * self.tick).min(FULL).saturating_sub(4 * self.tick.saturating_sub(GOES));
                parts.iter().filter(|_| light > 0).for_each(|p| put(*p, light));
            }
            Scene::Staff(roll) => roll.pieces(self.tick).for_each(|p| put(p, FULL)),
            Scene::Times(..) | Scene::Movie(_) => {}
        }
    }
}
fn raw(id: usize) -> String {
    format!("raw/{id:04}.bin")
}
fn files<const N: usize>(root: &Path, names: [String; N]) -> Result<Option<[Vec<u8>; N]>> {
    let paths = names.map(|n| root.join(n));
    if !paths.iter().all(|p| kumite_fs::exists(p)) {
        return Ok(None);
    }
    let files = paths.iter().map(|p| kumite_fs::read(p)).collect::<Result<Vec<_>, _>>()?;
    Ok(files.try_into().ok())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::raster::W;
    use anyhow::Context;

    #[test]
    #[ignore = "requires OK_TOBAL2_EXPORT with the letters of a pak"]
    fn the_picture_comes_and_goes_and_the_staff_goes_up() -> Result<()> {
        let root = std::path::PathBuf::from(std::env::var_os("OK_TOBAL2_EXPORT").context("disc")?);
        let light = |f: &Frame| f.pixels.iter().map(|p| p[..3].iter().map(|c| u64::from(*c)).sum::<u64>()).sum::<u64>();
        let mut out = Frame::new();
        let mut show = Show::prologue(&root)?.context("no picture")?;
        let mut seen = vec![];
        loop {
            show.draw(&mut out, |_| {});
            seen.push(light(&out));
            if !show.step(&[], None, true, |_| {}) {
                break;
            }
        }
        assert_eq!(seen.len(), PROLOGUE);
        assert!(seen[0] == 0 && seen[1] < seen[31] && seen[31] < seen[32]);
        assert!(seen[32..=GOES].iter().all(|l| *l == seen[32]) && seen[GOES + 1] < seen[GOES]);
        assert!(seen[GOES + 32..].iter().all(|l| *l == 0));

        let mut show = Show::staff(&root)?.context("no staff")?;
        let row = |f: &Frame| f.pixels.chunks(W).position(|r| r.iter().any(|p| p[0] > 0));
        show.tick = 128 + 400;
        show.draw(&mut out, |_| {});
        let before = row(&out).context("nothing to read")?;
        show.tick += 20;
        show.draw(&mut out, |_| {});
        assert_eq!(row(&out), Some(before - 10));
        let mut ticks = show.tick;
        while show.step(&[], None, true, |_| {}) {
            ticks += 1;
        }
        assert!((10_000..12_000).contains(&ticks), "{ticks}");
        Ok(())
    }
}
