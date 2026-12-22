//! Tobal 2's pak builder: the game's logic (`game/`, built into `logic/tobal2.wasm`) and the player's own disc, as
//! `ok_tobal2_converter` reads it, become one pak.

use anyhow::{ensure, Result};
use ok_pak_common::builder::{Game, Input, Job, Kind, Out, Pak, PakBuilder, Sources, Vfs};
use ok_tobal2_converter::play;

const LOGIC: &[u8] = include_bytes!("../logic/tobal2.wasm");

pub const GAME: Game = Game {
    id: "tobal2",
    name: "Tobal 2",
    version: "1.0",
    stage: Some("ALPHA"),
    inputs: &[Input {
        id: "tobal2",
        name: "Tobal 2",
        about: "PlayStation, Japan (SLPM-86033). Tournament, VS, Quest and multiplayer. Choose the disc CUE with its BIN beside it.",
        choose: "Choose its disc image: the .cue (its .bin file beside it), .iso, .chd, or a .zip of it.",
        required: true,
        kind: Kind::Image,
        bytes: 20_000_000,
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
        let pak = Pak::new(&GAME, LOGIC, job, out)?;
        (job.log)("[1/1] Reading Tobal 2 fighters and arena");
        play::from_disc(&disc, |name, data| pak.write(name, data))?;
        pak.finish()
    }
}
