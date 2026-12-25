//! What is heard: the disc's sound banks and its songs, as `ok_tobal2_converter::sound` reads them. The fight says
//! what happens ([`Noise`]); here it becomes an effect of the bank it is in.
use crate::rules::noise::{Heard, Noise};
use ok_tobal2_converter::{
    sound::{self, Bank, Source, Tables},
    xa,
};
use std::{collections::BTreeMap, path::Path};

/// Effects the program itself plays.
pub const CURSOR: u16 = 156;
pub const CONFIRM: u16 = 157;
pub const CANCEL: u16 = 154;
pub const REFUSED: u16 = 159;
pub const TITLE: u16 = 162;
/// The quest is lost.
pub const OVER: u16 = 162;
pub const SELECT: u16 = 160;
pub const READY: u16 = 164;
pub const FIGHT: u16 = 165;
/// How a round ended.
pub const KNOCK_OUT: u16 = 163;
pub const RING_OUT: u16 = 166;
pub const PERFECT: u16 = 167;
pub const DOUBLE: u16 = 161;

pub const MENU_SONG: usize = 0;
pub const QUEST_SONG: usize = 14;
pub const ENDING_SONG: usize = 18;
/// Whoever fights Chocobo hears its own song.
const CHOCOBO: usize = 24;

const RATE: u32 = 48_000;
/// Of a song, read and decoded in one tick: a song of three minutes in under a second.
const SECTORS: usize = 80;
/// Ticks the song before takes to fade.
const FADE: u8 = 30;

/// A song on its way to the mixer, which takes only whole ones.
struct Loading {
    path: String,
    left: std::ops::Range<u64>,
    decoder: xa::Decoder,
    pcm: Vec<i16>,
}

pub struct Sound {
    tables: Vec<u8>,
    banks: BTreeMap<Source, Option<[Vec<u8>; 2]>>,
    effects: BTreeMap<u16, Vec<f32>>,
    song: Option<usize>,
    loading: Option<Loading>,
    fade: u8,
    levels: Option<(u8, bool)>,
    left_foot: bool,
}
impl Sound {
    pub fn load(root: &Path) -> anyhow::Result<Self> {
        let tables = kumite_fs::read(&root.join(sound::FILE))?;
        Tables::read(&tables)?;
        Ok(Self { tables, banks: BTreeMap::new(), effects: BTreeMap::new(), song: None, loading: None, fade: 0, levels: None, left_foot: false })
    }
    pub fn arena_song(&self, arena: usize, slots: impl IntoIterator<Item = usize>) -> usize {
        if slots.into_iter().any(|s| s == CHOCOBO) {
            return sound::CHOCOBO;
        }
        Tables::read(&self.tables).ok().and_then(|t| t.arena_song(arena)).unwrap_or(MENU_SONG)
    }
    /// Once a tick: go on with `song`, or fade what plays and begin it.
    pub fn music(&mut self, root: &Path, song: usize, mono: bool) {
        if self.song != Some(song) {
            self.fade = if self.song.is_some() && self.loading.is_none() { FADE } else { self.fade };
            self.song = Some(song);
            let path = root.join(sound::song_file(song)).to_string_lossy().into_owned();
            // (a pak made without the music has none)
            let size = kumite_sdk::file_size(&path).unwrap_or(0) / xa::SECTOR as u64;
            self.loading = Some(Loading { path, left: 0..size, decoder: xa::Decoder::default(), pcm: Vec::with_capacity(size as usize * xa::FRAMES * 2) });
        }
        self.fade = self.fade.saturating_sub(1);
        if let Some(l) = &mut self.loading {
            let n = (l.left.end - l.left.start).min(SECTORS as u64);
            if n > 0
                && let Some(part) = kumite_sdk::file_part(&l.path, l.left.start * xa::SECTOR as u64, (n as usize * xa::SECTOR) as u32)
            {
                l.decoder.read(&part, &mut l.pcm);
            }
            l.left.start += n;
            if l.left.is_empty() && self.fade == 0 {
                kumite_sdk::music(xa::RATE, Some(0), 1., &l.pcm);
                self.loading = None;
            }
        }
        // (while a new song is awaited the old one stays silent)
        let level = if self.loading.is_some() { self.fade } else { FADE };
        if self.levels != Some((level, mono)) {
            self.levels = Some((level, mono));
            kumite_sdk::levels(f32::from(level) / f32::from(FADE), 1., mono, (0.4, 10));
        }
    }
    /// A fighter's noises, on the ground of an arena.
    pub fn heard(&mut self, root: &Path, arena: usize, heard: &[Heard]) {
        for h in heard {
            let build = usize::from(h.build);
            let foot = usize::from(self.left_foot);
            let Ok(t) = Tables::read(&self.tables) else { return };
            let id = match h.noise {
                Noise::Effect(id) => Some(id),
                Noise::Dust => None,
                Noise::Step => {
                    self.left_foot ^= true;
                    Some(t.step(arena, build)[foot])
                }
                Noise::Event(e) => t.event(e, build),
                Noise::Voice(cry) => t.voice_of(h.slot).and_then(|v| t.voice(cry, v)),
                Noise::Contact { kind, damage, guarded } => t.contact(kind, damage, guarded).and_then(|e| t.event(e, build)),
            };
            if let Some(id) = id {
                self.play(root, id);
            }
        }
    }
    pub fn play(&mut self, root: &Path, id: u16) {
        if !self.effects.contains_key(&id) {
            let samples = self.render(root, id).unwrap_or_default();
            self.effects.insert(id, samples);
        }
        if let Some(samples) = self.effects.get(&id).filter(|s| !s.is_empty()) {
            kumite_sdk::sound(samples);
        }
    }
    /// What a winner says in one of the four poses.
    pub fn boast(&mut self, root: &Path, slot: usize, which: usize) {
        let samples = sound::boasts(slot).and_then(|ids| kumite_fs::read(&root.join(format!("raw/{:04}.bin", ids[which & 3]))).ok()).and_then(|data| sound::boast(&data, RATE).ok());
        if let Some(samples) = samples {
            kumite_sdk::sound(&samples);
        }
    }
    fn render(&mut self, root: &Path, id: u16) -> Option<Vec<f32>> {
        let effect = Tables::read(&self.tables).ok()?.effect(id)?;
        let files = self.banks.entry(effect.source).or_insert_with(|| {
            let [header, body] = effect.source.records().map(|id| kumite_fs::read(&root.join(format!("raw/{id:04}.bin"))).ok());
            Some([header?, body?])
        });
        let [header, body] = files.as_ref()?;
        Some(Bank::read(header, body).ok()?.play(effect.program, effect.note, RATE))
    }
}
