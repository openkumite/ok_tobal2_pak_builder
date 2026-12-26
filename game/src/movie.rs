//! The disc's movies, from the pak as the disc has them (0x8007bf24 of SLPM-86033).
use crate::raster::{Frame, H, W};
use ok_tobal2_converter::movie::{self, Index, HEAD, HEIGHT, SECTORS, WIDTH};
use std::path::Path;

/// Their numbers. The first four are in the list from the start.
pub const LOGO: usize = 1;
pub const OPENING: usize = 2;
pub const TAGARO: usize = 3;
pub const ROCK: usize = 4;
pub const SEAL: usize = 5;
pub const CHANGE: usize = 6;
pub const QUEST: usize = 7;
/// The first of those of the ten fighters, in the order of their selection (0x8007bbfc).
pub const ENDINGS: usize = 8;
pub const COUNT: usize = movie::NAMES.len();
/// The picture with which the program stops each one (0x800d4808). The disc has some more.
const PICTURES: [usize; COUNT] = [4260, 340, 1843, 270, 262, 263, 287, 1118, 995, 680, 461, 502, 571, 506, 667, 583, 699, 683];
const TICKS: usize = 60;

/// What the list calls the first of them. The endings have the names of their fighters.
pub const NAMES: [&str; ENDINGS] = ["TUTORIAL", "DREAM FACTORY LOGO", "OPENING", "QUEST START", "WISE ROCK", "SEAL ROCK", "TRANSFORM", "QUEST ENDING"];
/// Which one a fighter who won the tournament gets.
pub fn ending(slot: usize) -> Option<usize> {
    Some(ENDINGS + disc(slot)).filter(|&n| n < COUNT)
}
/// Whose ending a movie is.
pub fn hero(movie: usize) -> Option<usize> {
    movie.checked_sub(ENDINGS).map(disc)
}
/// The numbers of the disc have Hom before Oliems, the selection has them the other way round.
fn disc(slot: usize) -> usize {
    match slot {
        2 => 3,
        3 => 2,
        n => n,
    }
}
/// Whether the pak has them.
pub fn there(root: &Path) -> bool {
    kumite_fs::exists(&root.join(movie::pictures_file(0)))
}

pub struct Movie {
    pub number: usize,
    path: String,
    index: Index,
    pixels: Vec<[u8; 4]>,
    /// Pictures that were due so far.
    due: usize,
    tick: usize,
    /// Somebody ended it.
    pub stopped: bool,
}
impl Movie {
    /// None: the pak has none.
    pub fn open(root: &Path, number: usize) -> Option<Self> {
        PICTURES.get(number)?;
        let path = root.join(movie::pictures_file(number)).to_string_lossy().into_owned();
        let size = Index::size(&kumite_sdk::file_part(&path, 0, HEAD as u32)?)?;
        let index = Index::read(&kumite_sdk::file_part(&path, 0, size as u32)?)?;
        Some(Self { number, path, index, pixels: vec![[0, 0, 0, 255]; WIDTH * HEIGHT], due: 0, tick: 0, stopped: false })
    }
    /// One tick. It waits for its sound. False if it is over.
    pub fn step(&mut self, heard: bool, stop: bool) -> bool {
        self.stopped = stop;
        if stop {
            return false;
        }
        if !heard {
            return true;
        }
        self.tick += 1;
        let due = self.index.due(self.tick * SECTORS / TICKS);
        if due > self.due {
            self.due = due;
            // (one that is late is left out)
            let picture = self.index.place(due - 1).and_then(|p| kumite_sdk::file_part(&self.path, p.start as u64, p.len() as u32));
            if let Some(picture) = picture {
                movie::decode(&picture, &mut self.pixels);
            }
        }
        self.due < PICTURES[self.number].min(self.index.len())
    }
    /// Over the console's screen, which is as wide with 320 pixels on a line as with 512.
    pub fn draw(&self, out: &mut Frame) {
        out.fill(0, H, [0; 3]);
        // (where a pixel of the screen is on a line of the movie, in 1/256)
        let places: [(usize, u32); W] = std::array::from_fn(|x| {
            let at = ((2 * x + 1) * WIDTH * 128 / W).saturating_sub(128).min((WIDTH - 1) * 256);
            (at / 256, at as u32 % 256)
        });
        for (y, line) in self.pixels.as_chunks::<WIDTH>().0.iter().enumerate() {
            let row = &mut out.row(0, 2 * y)[..W];
            for (px, (x, part)) in row.iter_mut().zip(places) {
                let (a, b) = (line[x], line[(x + 1).min(WIDTH - 1)]);
                *px = std::array::from_fn(|c| ((u32::from(a[c]) * (256 - part) + u32::from(b[c]) * part) / 256) as u8);
            }
            let row: [[u8; 4]; W] = std::array::from_fn(|x| row[x]);
            out.row(0, 2 * y + 1)[..W].copy_from_slice(&row);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::fight::STARTERS;
    use anyhow::{Context, Result};
    use kumite_sdk::Call;

    #[test]
    fn each_of_the_ten_has_an_ending() {
        let first = |name: &str| name.chars().filter(|c| c.is_alphabetic()).take(2).collect::<String>();
        for (slot, fighter) in STARTERS.iter().enumerate().take(10) {
            let file = movie::NAMES[ending(slot).unwrap()].strip_prefix("END_").unwrap();
            let name = fighter.name.strip_prefix("DOCTOR ").map_or_else(|| first(fighter.name), |v| format!("D{v}"));
            assert_eq!(first(file), name[..2], "{} has {file}", fighter.name);
        }
        assert!((0..10).all(|slot| ending(slot).and_then(hero) == Some(slot)) && hero(QUEST).is_none());
        assert!(ending(10).is_none());
    }

    #[test]
    #[ignore = "requires OK_TOBAL2_EXPORT with the movies of a pak"]
    fn a_movie_ends_with_its_sound() -> Result<()> {
        use std::os::unix::fs::FileExt;
        kumite_sdk::set_handler(|call| match call {
            Call::FileRead { path, from, len } => {
                let mut part = vec![0; len as usize];
                std::fs::File::open(path).ok()?.read_exact_at(&mut part, from).ok()?;
                Some(part)
            }
            _ => Some(vec![]),
        });
        let root = std::path::PathBuf::from(std::env::var_os("OK_TOBAL2_EXPORT").context("disc")?);
        for (number, seconds) in [(LOGO, 11), (CHANGE, 9)] {
            let mut m = Movie::open(&root, number).context("movie")?;
            assert!((0..100).all(|_| m.step(false, false)) && m.tick == 0);
            let mut out = Frame::new();
            let mut bright = 0;
            while m.step(true, false) {
                m.draw(&mut out);
                bright = bright.max(out.pixels.iter().map(|p| u32::from(p[1])).sum::<u32>());
            }
            assert_eq!((m.due, m.tick / TICKS), (PICTURES[number], seconds));
            assert!((5..30).contains(&(m.index.len() - m.due)));
            assert!(bright > 1_000_000 && !m.stopped);
            // (the lines of the movie are doubled)
            assert_eq!(out.pixels[..out.pixels.len() / H], out.pixels[out.pixels.len() / H..][..out.pixels.len() / H]);
            let sound = std::fs::metadata(root.join(movie::sound_file(number)))?.len() as usize / ok_tobal2_converter::xa::SECTOR;
            assert!((0..3).contains(&(sound * 8 / SECTORS - seconds)));
        }
        let mut m = Movie::open(&root, OPENING).context("movie")?;
        assert!(m.step(true, false) && !m.step(true, true) && m.stopped);
        Ok(())
    }
}
