//! What is heard: the disc's sound banks and its songs, as `ok_tobal2_converter::sound` reads them, and the music it
//! has as notes. The fight says what happens ([`Noise`]); here it becomes an effect of the bank it is in.
use crate::rules::noise::{Heard, Noise};
use ok_tobal2_converter::{
    movie,
    replay::ARENAS,
    score::{self, Player},
    sound::{self, Bank, Echoing, Effect, Source, Tables},
    xa,
};
use std::{
    collections::{btree_map::Entry, BTreeMap, VecDeque},
    path::Path,
};

/// For how many seconds a cry goes on that nothing ends. It gets quieter all the time.
const CRY: u32 = 6;
/// Effects the program itself plays.
pub const CURSOR: u16 = 156;
pub const CONFIRM: u16 = 157;
pub const CANCEL: u16 = 154;
/// One of the letters after a tournament is chosen.
pub const LETTER: u16 = 155;
pub const REFUSED: u16 = 159;
pub const TITLE: u16 = 162;
/// Time runs out for the question whether to go on.
pub const TICK: u16 = 158;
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Song {
    /// One of the long ones, from the disc.
    Disc(usize),
    /// One of them that does not begin anew.
    Once(usize),
    /// The sound of a movie.
    Movie(usize),
    /// A piece of `ok_tobal2_converter::score`.
    Notes(usize),
}
pub const QUEST_SONG: Song = Song::Disc(14);
pub const TITLE_SONG: Song = Song::Notes(score::TITLE);
pub const ENDING_SONG: Song = Song::Disc(18);
/// Whoever fights Chocobo hears its own song.
const CHOCOBO: usize = 24;

const RATE: u32 = 48_000;
/// Of a song, read and decoded in one tick: a song of three minutes in under a second.
const SECTORS: usize = 80;
/// Ticks the song before takes to fade.
const FADE: u8 = 30;

/// Of the echo of an effect, worked out in one tick.
const ECHOED: usize = 8_000;
/// Of music that is notes, played into memory in one tick, in samples: when it is awaited, and before that.
const PLAYED: [usize; 2] = [score::RATE as usize / 2, score::RATE as usize / 30];

/// A song on its way to the mixer, which takes only whole ones.
/// How loud the drive plays a song of the disc: the game's number for it is at most 1000, and 255 of 128 of the drive
/// (0x800ab734 of SLPM-86033). The sound chip takes that as it is, next to the effects.
fn loudness(song: usize) -> f32 {
    let number = match song {
        // (what the game starts with; a Quest leaves it)
        0 | 14 | 16 => 750.,
        18 | 19 => 800.,
        20..=22 => 900.,
        _ => 580.,
    };
    number * 255. / 128_000.
}
fn amplify(pcm: &mut [i16], by: f32) {
    // (the drive cuts what is too loud)
    pcm.iter_mut().for_each(|v| *v = (f32::from(*v) * by) as i16);
}
enum Loading {
    Disc { loudness: f32, path: String, left: std::ops::Range<u64>, decoder: xa::Decoder, pcm: Vec<i16> },
    Notes(usize),
}
impl Loading {
    fn disc(root: &Path, file: String, loudness: f32) -> Self {
        let path = root.join(file).to_string_lossy().into_owned();
        // (a pak made without the music has none)
        let size = kumite_sdk::file_size(&path).unwrap_or(0) / xa::SECTOR as u64;
        Self::Disc { loudness, path, left: 0..size, decoder: xa::Decoder::default(), pcm: Vec::with_capacity(size as usize * xa::FRAMES * 2) }
    }
}
/// The pieces that are notes. The two of the menus are kept once they are played.
#[derive(Default)]
struct Scores {
    pieces: BTreeMap<usize, (Player, bool)>,
}
impl Scores {
    /// Go on with a piece. True: all of it is there.
    fn play(&mut self, root: &Path, piece: usize, samples: usize, echo: f32) -> bool {
        let (player, whole) = match self.pieces.entry(piece) {
            Entry::Occupied(e) => e.into_mut(),
            Entry::Vacant(e) => {
                let raw = |id: usize| kumite_fs::read(&root.join(format!("raw/{id:04}.bin")));
                let load = || {
                    let [header, body] = Source::Common.records();
                    Player::new(&raw(score::RECORD)?, piece, &Bank::read(&raw(header)?, &raw(body)?)?, echo)
                };
                // (without its notes it is silent)
                let Ok(player) = load() else { return true };
                e.insert((player, false))
            }
        };
        *whole = *whole || player.play(samples);
        *whole
    }
}

pub struct Sound {
    tables: Vec<u8>,
    banks: BTreeMap<Source, Option<[Vec<u8>; 2]>>,
    /// At first without their echo, which takes too long to work out at once.
    effects: BTreeMap<u16, Vec<f32>>,
    echo: f32,
    /// Those that wait for it, and the one it is worked out for.
    dry: VecDeque<u16>,
    /// Those that go on until they are ended.
    cries: BTreeMap<u16, Vec<f32>>,
    echoing: Option<(u16, Echoing)>,
    song: Option<Song>,
    scores: Scores,
    loading: Option<Loading>,
    fade: u8,
    levels: Option<(u8, bool)>,
    left_foot: bool,
}
impl Sound {
    pub fn load(root: &Path) -> anyhow::Result<Self> {
        let tables = kumite_fs::read(&root.join(sound::FILE))?;
        Tables::read(&tables)?;
        Ok(Self {
            tables,
            banks: BTreeMap::new(),
            effects: BTreeMap::new(),
            echo: 0.,
            dry: VecDeque::new(),
            cries: BTreeMap::new(),
            echoing: None,
            song: None,
            scores: Scores::default(),
            loading: None,
            fade: 0,
            levels: None,
            left_foot: false,
        })
    }
    /// Where one is: an arena, or a map of the Quest. Each has its echo.
    pub fn enter(&mut self, arena: usize, room: Option<usize>) {
        let place = room.map(|r| sound::ROOMS + r).or_else(|| ARENAS.iter().position(|&a| a == arena));
        let echo = place.and_then(|p| Some(Tables::read(&self.tables).ok()?.echo(p))).unwrap_or(0.);
        if self.echo != echo {
            self.echo = echo;
            self.effects.clear();
            self.echoing = None;
            // (what is heard soon and whoever hears it listens to)
            self.dry = [TITLE, CURSOR, CONFIRM, SELECT, READY, FIGHT, KNOCK_OUT, RING_OUT, PERFECT].into();
        }
    }
    /// Once a tick: go on with the echoes.
    pub fn work(&mut self, root: &Path) {
        if self.echo == 0. {
            return;
        }
        if let Some((id, echoing)) = &mut self.echoing {
            if echoing.go_on(ECHOED) {
                if let Some(samples) = self.effects.get_mut(id) {
                    echoing.add(samples, RATE, self.echo);
                }
                self.echoing = None;
            }
        } else if let Some(id) = self.dry.pop_front() {
            if !self.effects.contains_key(&id) {
                let samples = self.render(root, id).unwrap_or_default();
                self.effects.insert(id, samples);
            }
            self.echoing = self.bank(root, id, |bank, effect| bank.echo(effect.program, effect.note)).map(|e| (id, e));
        }
    }
    pub fn arena_song(&self, arena: usize, slots: impl IntoIterator<Item = usize>) -> Song {
        if slots.into_iter().any(|s| s == CHOCOBO) {
            return Song::Disc(sound::CHOCOBO);
        }
        Song::Disc(Tables::read(&self.tables).ok().and_then(|t| t.arena_song(arena)).unwrap_or(0))
    }
    /// Whether this song began.
    pub fn plays(&self, song: Song) -> bool {
        self.song == Some(song) && self.loading.is_none()
    }
    /// Once a tick: go on with `song`, or fade what plays and begin it.
    pub fn music(&mut self, root: &Path, song: Song, mono: bool) {
        if self.song != Some(song) {
            self.fade = match self.song {
                // (notes just stop)
                None | Some(Song::Notes(_)) => 0,
                Some(_) if self.loading.is_some() => self.fade,
                Some(_) => FADE,
            };
            self.loading = Some(match song {
                Song::Disc(song) | Song::Once(song) => Loading::disc(root, sound::song_file(song), loudness(song)),
                // (0x8007c060 sets what the drive starts with)
                Song::Movie(number) => Loading::disc(root, movie::sound_file(number), loudness(0)),
                Song::Notes(piece) => {
                    if self.song.is_none() {
                        // (the first one is played while the game still starts)
                        self.scores.play(root, piece, 600 * score::RATE as usize, self.echo);
                    }
                    Loading::Notes(piece)
                }
            });
            self.song = Some(song);
        }
        self.fade = self.fade.saturating_sub(1);
        let quiet = self.fade == 0;
        let done = match &mut self.loading {
            None => {
                if matches!(self.song, Some(Song::Notes(score::TITLE))) {
                    self.scores.play(root, score::SELECT, PLAYED[1], self.echo);
                }
                false
            }
            Some(Loading::Notes(piece)) => {
                let done = self.scores.play(root, *piece, PLAYED[0], self.echo) && quiet;
                if done && let Some((player, _)) = self.scores.pieces.get(piece) {
                    kumite_sdk::music(score::RATE, player.again().map(|at| at as u32), 1., &player.pcm);
                    if !matches!(*piece, score::TITLE | score::SELECT) {
                        self.scores.pieces.remove(piece);
                    }
                }
                done
            }
            Some(Loading::Disc { loudness, path, left, decoder, pcm }) => {
                let n = (left.end - left.start).min(SECTORS as u64);
                if n > 0
                    && let Some(part) = kumite_sdk::file_part(path, left.start * xa::SECTOR as u64, (n as usize * xa::SECTOR) as u32)
                {
                    let before = pcm.len();
                    decoder.read(&part, pcm);
                    amplify(&mut pcm[before..], *loudness);
                }
                left.start += n;
                let done = left.is_empty() && quiet;
                if done {
                    let again = (!matches!(self.song, Some(Song::Once(_) | Song::Movie(_)))).then_some(0);
                    kumite_sdk::music(xa::RATE, again, 1., pcm);
                }
                done
            }
        };
        if done {
            self.loading = None;
        }
        // (while a new song is awaited the old one stays silent)
        let level = if self.loading.is_some() { self.fade } else { FADE };
        if self.levels != Some((level, mono)) {
            self.levels = Some((level, mono));
            kumite_sdk::levels(f32::from(level) / f32::from(FADE), 1., mono, (0.4, 10));
        }
    }
    /// A fighter's noises, on the ground of an arena. `who`: which one of all.
    pub fn heard(&mut self, root: &Path, arena: usize, who: u8, heard: &[Heard]) {
        for h in heard {
            let build = usize::from(h.build);
            let foot = usize::from(self.left_foot);
            let Ok(t) = Tables::read(&self.tables) else { return };
            let id = match h.noise {
                Noise::Effect(id) => Some(id),
                Noise::Dust | Noise::Jolt | Noise::Sparks { .. } | Noise::Light { .. } => None,
                Noise::Cry(id) => {
                    if !self.cries.contains_key(&id) {
                        let samples = self.bank(root, id, |bank, effect| bank.hold(effect.program, effect.note, RATE, CRY)).unwrap_or_default();
                        self.cries.insert(id, samples);
                    }
                    kumite_sdk::voice(who, &self.cries[&id]);
                    None
                }
                Noise::Hush => {
                    kumite_sdk::voice(who, &[]);
                    None
                }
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
            if !self.dry.contains(&id) {
                self.dry.push_back(id);
            }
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
        self.bank(root, id, |bank, effect| bank.play(effect.program, effect.note, RATE))
    }
    /// Something of an effect and the bank it is in.
    fn bank<T>(&mut self, root: &Path, id: u16, of: impl FnOnce(&Bank, Effect) -> T) -> Option<T> {
        let effect = Tables::read(&self.tables).ok()?.effect(id)?;
        let files = self.banks.entry(effect.source).or_insert_with(|| {
            let [header, body] = effect.source.records().map(|id| kumite_fs::read(&root.join(format!("raw/{id:04}.bin"))).ok());
            Some([header?, body?])
        });
        let [header, body] = files.as_ref()?;
        Some(of(&Bank::read(header, body).ok()?, effect))
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires OK_TOBAL2_EXPORT"]
    fn an_effect_sounds_on_in_a_hall() {
        let root = std::path::PathBuf::from(std::env::var_os("OK_TOBAL2_EXPORT").unwrap());
        kumite_sdk::set_handler(|_| Some(vec![]));
        let mut sound = Sound::load(&root).unwrap();
        // (the first arena, the one with the most echo, and the hall of the king)
        let echoes = [(ARENAS[0], None), (ARENAS[7], None), (ARENAS[0], Some(36))].map(|(arena, room)| {
            sound.enter(arena, room);
            (sound.echo * 127.).round()
        });
        assert_eq!(echoes, [20., 100., 100.]);
        let dry = sound.render(&root, KNOCK_OUT).unwrap();
        sound.play(&root, KNOCK_OUT);
        assert_eq!(sound.dry.iter().filter(|&&id| id == KNOCK_OUT).count(), 1);
        // (one tick to begin with each, and the rest for what they are)
        for _ in 0..200 {
            sound.work(&root);
        }
        let hall = &sound.effects[&KNOCK_OUT];
        assert!(sound.dry.is_empty() && sound.echoing.is_none());
        assert!(hall.len() > dry.len() + 9_600 && dry.iter().zip(hall).any(|(a, b)| (a - b).abs() > 0.02), "{} {}", dry.len(), hall.len());
    }
    #[test]
    fn songs_are_as_loud_as_the_game_has_them() {
        let at = |song| (loudness(song) * 128.).round();
        assert_eq!([1, 14, 19, 21].map(at), [148., 191., 204., 230.]);
        let mut pcm = [1000, -1000, 30000, -30000];
        amplify(&mut pcm, loudness(21));
        assert_eq!(pcm, [1792, -1792, 32767, -32768]);
    }
}
