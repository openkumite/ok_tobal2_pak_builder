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
    /// Sparks fly from a bone as from a blow, or it glows as a guard does (0x80099bd4).
    Sparks {
        bone: u8,
        glow: bool,
    },
    /// For so many ticks, light leaves a bone, or sparks fly to it (0x80098408, 0x800988bc).
    Light {
        bone: u8,
        sprite: u8,
        ticks: u8,
        inward: bool,
    },
    /// The picture shakes if the one who lands there is out.
    Jolt,
    /// A cry that goes on until the hush.
    Cry(u16),
    Hush,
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
/// The command that lets dust rise, and the one for sparks at a bone.
const DUST: u8 = 0x9c;
const SPARKS: u8 = 0x99;
const JOLT: u8 = 0x9b;
const FLAME: u8 = 0xaf;
const GATHERS: u8 = 0xb3;

/// The noises of a move, each with its frame.
pub fn script(tables: Option<&Tables>, script: &[u8]) -> Vec<(u8, Noise)> {
    let cues = tables.map(|t| t.cues(script)).unwrap_or_default();
    let dust = tables.into_iter().flat_map(|t| t.lines(script)).filter_map(|line| {
        let effect = match *line {
            [DUST, ..] => Noise::Dust,
            [JOLT, ..] => Noise::Jolt,
            [SPARKS, kind @ (1 | 2), _, _, bone, ..] => Noise::Sparks { bone, glow: kind == 2 },
            [op @ (FLAME | GATHERS), _, _, _, ticks, bone, sprite, ..] => Noise::Light { bone: bone & 63, sprite, ticks, inward: op == GATHERS },
            _ => return None,
        };
        Some((line[2].max(1), effect))
    });
    cues.into_iter()
        .map(|(frame, cue)| {
            let noise = match cue {
                Cue::Effect(id) => Noise::Effect(id),
                Cue::Event(STEP) => Noise::Step,
                Cue::Event(id) => Noise::Event(id),
                Cue::Voice(cry) => Noise::Voice(cry),
                Cue::Cry(id) => Noise::Cry(id),
                Cue::Hush => Noise::Hush,
            };
            (frame.max(1), noise)
        })
        .chain(dust)
        .collect()
}
