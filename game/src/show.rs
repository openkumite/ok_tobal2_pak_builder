//! What there is to see before a new Quest and after a tournament: a picture, and who made the game (0x8001b978 and
//! 0x8007cca4 of SLPM-86033).
use crate::{
    raster::{Frame, Page, H},
    sound::Song,
};
use anyhow::Result;
use ok_tobal2_converter::{
    staff::{self, Piece, Roll},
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
    pub fn song(&self) -> Song {
        match self.scene {
            Scene::Prologue(_) => Song::Disc(staff::PROLOGUE_SONG),
            Scene::Staff(_) => Song::Once(staff::SONG),
        }
    }
    /// Only the staff can be left.
    pub fn ends(&self) -> bool {
        matches!(self.scene, Scene::Staff(_))
    }
    /// One tick. False if it is over.
    pub fn step(&mut self) -> bool {
        self.tick += 1;
        self.tick
            < match &self.scene {
                Scene::Prologue(_) => PROLOGUE,
                Scene::Staff(roll) => roll.len(),
            }
    }
    pub fn draw(&self, out: &mut Frame) {
        out.fill(0, H, [0; 3]);
        let mut put = |p: Piece, light: usize| {
            out.sprite(&self.mem, Page { page: p.page, clut: p.clut }, p.at, p.uv, p.size, [light as u8; 3]);
        };
        match &self.scene {
            Scene::Prologue(parts) => {
                let light = (4 * self.tick).min(FULL).saturating_sub(4 * self.tick.saturating_sub(GOES));
                parts.iter().filter(|_| light > 0).for_each(|p| put(*p, light));
            }
            Scene::Staff(roll) => roll.pieces(self.tick).for_each(|p| put(p, FULL)),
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
            show.draw(&mut out);
            seen.push(light(&out));
            if !show.step() {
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
        show.draw(&mut out);
        let before = row(&out).context("nothing to read")?;
        show.tick += 20;
        show.draw(&mut out);
        assert_eq!(row(&out), Some(before - 10));
        let mut ticks = show.tick;
        while show.step() {
            ticks += 1;
        }
        assert!((10_000..12_000).contains(&ticks), "{ticks}");
        Ok(())
    }
}
