//! Tobal 2's pak builder: the game's logic (`game/`, built into `logic/tobal2.wasm`) and the player's own disc, as
//! `ok_tobal2_converter` reads it, become one pak.

use anyhow::{ensure, Result};
use ok_pak_common::builder::{Game, Input, Job, Kind, Out, Pak, PakBuilder, Sources, Vfs};
use ok_tobal2_converter::play;

const LOGIC: &[u8] = include_bytes!("../logic/tobal2.wasm");
const MANIFEST: &str = include_str!("../logic/manifest.json");

const GAME: Game = Game {
    id: "tobal2",
    name: "Tobal 2",
    stage: Some("ALPHA"),
    inputs: &[Input {
        id: "tobal2",
        name: "Tobal 2",
        about: "PlayStation, Japan (SLPM-86033). Tournament, VS, Quest and multiplayer. Choose the disc CUE with its BIN beside it.",
        choose: "Choose its disc image: the .cue (its .bin file beside it), .iso, .chd, or a .zip of it.",
        required: true,
        kind: Kind::Image,
        optional: &[],
    }],
};

pub struct Tobal2;

impl PakBuilder for Tobal2 {
    fn games(&self) -> &'static [Game] {
        &[GAME]
    }
    fn build(&self, game: &str, from: &Sources, job: &Job, out: &mut dyn Out) -> Result<()> {
        ensure!(game == GAME.id, "no game {game}");
        let disc = job.disc(from, "tobal2")?;
        let pak = Pak::new(MANIFEST, LOGIC, job, out)?;
        (job.log)("[1/1] Reading Tobal 2 fighters and arena");
        play::from_disc(&disc, |name, data| pak.write(name, data))?;
        pak.finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_logic_and_its_manifest_make_a_pak_of_the_game() {
        let file = std::env::temp_dir().join(format!("ok_tobal2_{}.pak", std::process::id()));
        let manifest: kumite_pak::Manifest = serde_json::from_str(MANIFEST).unwrap();
        let pak = kumite_pak::Writer::new(std::fs::File::create(&file).unwrap(), &manifest, LOGIC).unwrap();
        pak.finish().unwrap();
        let made = kumite_pak::Pak::open(std::fs::File::open(&file).unwrap()).unwrap();
        std::fs::remove_file(&file).unwrap();
        assert_eq!((made.manifest().id.as_str(), made.manifest().name.as_str()), (GAME.id, GAME.name));
    }
}
