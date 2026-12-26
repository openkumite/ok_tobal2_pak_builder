//! Tobal 2's pak builder: the game's logic (`game/`, built into `logic/tobal2.wasm`) and the player's own disc, as
//! `ok_tobal2_converter` reads it, become one pak.

use anyhow::{ensure, Result};
use ok_pak_common::builder::{Game, Input, InputKind, Job, OldSave, Out, Pak, PakBuilder, Part, Saves, Sources, Vfs};
use ok_tobal2_converter::play;

const LOGIC: &[u8] = include_bytes!("../logic/tobal2.wasm");

const MUSIC: &str = "music";
const MOVIES: &str = "movies";

pub const GAME: Game = Game {
    id: "tobal2",
    name: "Tobal 2",
    // (the builder's: OpenKumite offers a pak its new logic only when they differ)
    version: env!("CARGO_PKG_VERSION"),
    data: 3,
    stage: Some("ALPHA"),
    inputs: &[Input {
        id: "tobal2",
        name: "Tobal 2",
        about: "PlayStation, Japan (SLPM-86033). Tournament, VS, Quest and multiplayer. Choose the disc CUE with its BIN beside it.",
        choose: "Choose its disc image: the .cue (its .bin file beside it), .iso, .chd, or a .zip of it.",
        required: true,
        kind: InputKind::Image,
        types: &[],
        bytes: 432_000_000,
        optional: &[Part { id: MUSIC, name: "Music", bytes: 146_000_000 }, Part { id: MOVIES, name: "Movies", bytes: 256_000_000 }],
    }],
};

pub struct Tobal2;

impl PakBuilder for Tobal2 {
    fn games(&self) -> &'static [Game] {
        &[GAME]
    }
    fn logic(&self) -> &'static [u8] {
        LOGIC
    }
    fn build(&self, game: &str, from: &Sources, job: &Job, out: &mut dyn Out) -> Result<()> {
        ensure!(game == GAME.id, "no game {game}");
        let disc = job.disc(from, "tobal2")?;
        let pak = Pak::new(&GAME, LOGIC, job, out)?;
        (job.log)("[1/3] Reading Tobal 2 fighters, arenas and sounds");
        play::from_disc(&disc, |name, data| pak.write(name, data))?;
        let wanted = |part: &str| !from.get("tobal2").is_some_and(|s| s.skip.iter().any(|p| p == part));
        if wanted(MUSIC) {
            (job.log)("[2/3] Reading the music");
            if !play::songs_from_disc(&disc, |name, data| pak.write(name, data))? {
                (job.log)("This disc image has no music");
            }
        }
        if wanted(MOVIES) {
            (job.log)("[3/3] Reading the movies");
            play::movies_from_disc(&disc, |name, data| pak.write(name, data))?;
        }
        pak.finish()
    }
    fn old_saves(&self, _: &str, kept: &dyn Saves) -> Vec<OldSave> {
        const PARTY: &str = "openkumite_tobal2_";
        // (the game's part of a file that also had the engine's settings)
        let progress = OldSave {
            read: |kept, file| {
                let all: serde_json::Value = serde_json::from_slice(&(OldSave::json("", file).read)(kept, file)?).ok()?;
                serde_json::to_vec(all.get("tobal2")?).ok()
            },
            ..OldSave::new("progress", "openkumite_save_tobal2.json")
        };
        let party = kept.list(PARTY).into_iter().filter_map(|f| Some(OldSave::new(&format!("party_{}", f.strip_prefix(PARTY)?.strip_suffix(".json")?), &f)));
        std::iter::once(progress).chain(party).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Kept;
    impl Saves for Kept {
        fn read(&self, file: &str) -> Option<Vec<u8>> {
            Some(match file {
                "openkumite_save_tobal2.json.bak" => br#"{"difficulty":2,"tobal2":{"mono":true}}"#.to_vec(),
                "openkumite_tobal2_local_3.json" => b"[1]".to_vec(),
                _ => return None,
            })
        }
        fn list(&self, _: &str) -> Vec<String> {
            vec!["openkumite_tobal2_local_3.json".into(), "openkumite_tobal2_local_3.json.bak".into()]
        }
    }

    #[test]
    fn the_progress_and_the_parties_from_before_the_pak_are_found() {
        let old = Tobal2.old_saves("tobal2", &Kept);
        let read: Vec<_> = old.iter().map(|s| (s.name.as_str(), (s.read)(&Kept, &s.file).unwrap())).collect();
        assert_eq!(read, [("progress", br#"{"mono":true}"#.to_vec()), ("party_local_3", b"[1]".to_vec())]);
    }
}
