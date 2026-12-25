//! What a fight lets hear. The rules only say what happened; no result depends on it.
use ok_tobal2_converter::sound::{Cue, Tables};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Noise {
    Effect(u16),
    /// A named event, by the body it happens to.
    Event(u8),
    /// One of the fighter's own cries.
    Voice(u8),
    Step,
    /// Nothing to hear: dust rises.
    Dust,
    Contact {
        kind: u8,
        damage: i32,
        guarded: bool,
    },
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Heard {
    pub noise: Noise,
    /// Whose.
    pub slot: usize,
    pub build: u8,
}

/// The event of a footstep, whose effect depends on the ground.
const STEP: u8 = 21;
/// The command that lets dust rise.
const DUST: u8 = 0x9c;

/// The noises of a move, each with its frame.
pub fn script(tables: Option<&Tables>, script: &[u8]) -> Vec<(u8, Noise)> {
    let cues = tables.map(|t| t.cues(script)).unwrap_or_default();
    let dust = tables.into_iter().flat_map(|t| t.lines(script)).filter(|line| line[0] == DUST).map(|line| (line[2].max(1), Noise::Dust));
    cues.into_iter()
        .map(|(frame, cue)| {
            let noise = match cue {
                Cue::Effect(id) => Noise::Effect(id),
                Cue::Event(STEP) => Noise::Step,
                Cue::Event(id) => Noise::Event(id),
                Cue::Voice(cry) => Noise::Voice(cry),
            };
            (frame.max(1), noise)
        })
        .chain(dust)
        .collect()
}
