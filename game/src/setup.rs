//! What the pages of Options change about the picture and the pads, and the memory card.
use crate::rules::{fight::hop::JUMP, quest::Progress};
use kumite_sdk::{Draw, Key};
use ok_pak_common::input::Pad;

/// The buttons of the pad, and what they do unless told otherwise. Both are bits of [`Pad::buttons`].
pub const BUTTONS: [&str; 5] = ["SQUARE", "TRIANGLE", "CROSS", "CIRCLE", "R1"];
pub const DEEDS: [&str; 5] = ["MIDDLE", "HIGH", "LOW", "GUARD", "JUMP"];
/// What each button of a player does, by [`DEEDS`]. Each of those is on one button.
pub type Buttons = [u8; 5];
pub const PLAIN: Buttons = [0, 1, 2, 3, 4];
pub fn valid(buttons: &Buttons) -> bool {
    (0..5).all(|deed| buttons.contains(&deed))
}
/// Another deed for a button. The one that had it gets the old one.
pub fn change(buttons: &mut Buttons, i: usize, back: bool) {
    let old = buttons[i];
    let new = (old + if back { 4 } else { 1 }) % 5;
    if let Some(other) = buttons.iter().position(|&deed| deed == new) {
        buttons[other] = old;
    }
    buttons[i] = new;
}
/// The pad of a player whose buttons do that.
pub fn pad(pad: Pad, buttons: &Buttons) -> Pad {
    let bits = (0..5).filter(|i| pad.buttons >> i & 1 != 0).fold(0, |bits, i| bits | 1 << buttons[i]);
    Pad { buttons: pad.buttons & !31 | bits, ..pad }
}
/// The keys of both players in this tick. A button that jumps is no key, so one that got another deed is found by the
/// pads now and before.
pub fn keys(keys: &[(u8, Key)], [now, before]: [[Pad; 2]; 2], buttons: &[Buttons; 2]) -> Vec<(u8, Key)> {
    let deed = |(side, key): &(u8, Key)| match (key, buttons.get(usize::from(*side))) {
        (Key::Button(n), Some(of)) => of.get(usize::from(*n)).filter(|&&deed| deed < 4).map(|&deed| (*side, Key::Button(deed))),
        _ => Some((*side, *key)),
    };
    let pressed = (0..2).filter(|&i| buttons[i][4] < 4 && now[i].buttons & !before[i].buttons & JUMP != 0);
    keys.iter().filter_map(deed).chain(pressed.map(|i| (i as u8, Key::Button(buttons[i][4])))).collect()
}

/// How far the picture can go to the right and down, of 256 and 240 (0x80015d50).
const SHIFTS: [std::ops::RangeInclusive<i32>; 2] = [-11..=63, -8..=18];
pub fn shifted(at: [i32; 2], key: Key) -> [i32; 2] {
    let by = match key {
        Key::Left => [-1, 0],
        Key::Right => [1, 0],
        Key::Up => [0, -1],
        Key::Down => [0, 1],
        _ => [0; 2],
    };
    std::array::from_fn(|i| (at[i] + by[i]).clamp(*SHIFTS[i].start(), *SHIFTS[i].end()))
}
/// Move all that is drawn but the ground behind it.
pub fn shift(shapes: &mut [Draw], view: [f32; 2], by: [i32; 2]) {
    let by = [by[0] as f32 * view[1] * 4. / 3. / 256., by[1] as f32 * view[1] / 240.];
    for shape in shapes {
        match shape {
            Draw::Rect { at, .. } if at[2] >= view[0] && at[3] >= view[1] => {}
            Draw::Rect { at, .. } | Draw::Image { at, .. } => (at[0], at[1]) = (at[0] + by[0], at[1] + by[1]),
            Draw::Text { at, .. } => *at = [at[0] + by[0], at[1] + by[1]],
            _ => {}
        }
    }
}

/// The memory card, apart from what is saved by itself.
const CARD: &str = "card";
/// What the page of the card says, and what it wants to know first.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Card {
    #[default]
    Quiet,
    Says(&'static str),
    Overwrite,
    Load,
}
impl Card {
    pub fn line(self) -> &'static str {
        match self {
            Self::Quiet => "",
            Self::Says(line) => line,
            Self::Overwrite => "OVERWRITE IT?",
            Self::Load => "LOSE THIS GAME?",
        }
    }
    /// SAVE was chosen.
    pub fn save(self, progress: &Progress) -> Self {
        if self != Self::Overwrite && kumite_sdk::saved(CARD).is_some() {
            return Self::Overwrite;
        }
        let there = serde_json::to_vec(progress).is_ok_and(|data| kumite_sdk::save(CARD, &data));
        Self::Says(if there { "SAVED" } else { "NOT SAVED" })
    }
    /// LOAD was chosen.
    pub fn load(self, progress: &mut Progress) -> Self {
        let Some(mut saved) = kumite_sdk::saved(CARD).and_then(|data| serde_json::from_slice::<Progress>(&data).ok()) else {
            return Self::Says("NO TOBAL 2 FILE");
        };
        if self != Self::Load {
            return Self::Load;
        }
        saved.sanitize();
        *progress = saved;
        Self::Says("LOAD OK")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn each_deed_stays_on_one_button() {
        let mut buttons = PLAIN;
        for step in 0..200 {
            change(&mut buttons, step * 7 % 5, step % 3 == 0);
            assert!(valid(&buttons), "{buttons:?}");
        }
        let mut buttons = PLAIN;
        change(&mut buttons, 0, true);
        assert_eq!(buttons, [4, 1, 2, 3, 0]);
        // Square jumps then, and R1 strikes.
        let held = |b: u8| Pad { buttons: b, left: true, ..Pad::default() };
        assert_eq!([1, JUMP, 2 | 8].map(|b| pad(held(b), &buttons)), [JUMP, 1, 2 | 8].map(held));
        let both = [buttons, PLAIN];
        let pads = [[held(1 | JUMP), held(0)], [held(0), held(0)]];
        let pressed = [(0, Key::Button(0)), (1, Key::Button(0)), (0, Key::Start), (0, Key::Button(3))];
        assert_eq!(keys(&pressed, pads, &both), [(1, Key::Button(0)), (0, Key::Start), (0, Key::Button(3)), (0, Key::Button(0))]);
        assert_eq!(keys(&[], [pads[0]; 2], &both), []);
    }
    #[test]
    fn the_picture_goes_as_far_as_the_original_lets_it() {
        let far = |key| (0..100).fold([0; 2], |at, _| shifted(at, key));
        assert_eq!([Key::Left, Key::Right, Key::Up, Key::Down].map(far), [[-11, 0], [63, 0], [0, -8], [0, 18]]);
        let rect = |x, y, w, h| Draw::Rect { at: [x, y, w, h], round: 0., color: [0; 4] };
        let mut shapes = [rect(0., 0., 960., 480.), rect(10., 20., 30., 40.)];
        shift(&mut shapes, [960., 480.], [2, -4]);
        assert_eq!(shapes, [rect(0., 0., 960., 480.), rect(15., 12., 30., 40.)]);
    }
    #[test]
    fn a_card_asks_before_it_loses_anything() {
        use kumite_sdk::Call;
        let saves = std::rc::Rc::new(std::cell::RefCell::new(std::collections::HashMap::new()));
        kumite_sdk::set_handler(move |call| match call {
            Call::SaveWrite { name, data } => {
                saves.borrow_mut().insert(name.to_owned(), data.to_vec());
                Some(vec![])
            }
            Call::SaveRead(name) => saves.borrow().get(name).cloned(),
            _ => None,
        });
        let mut now = Progress { rounds: 4, ..Default::default() };
        assert_eq!(Card::Quiet.load(&mut now), Card::Says("NO TOBAL 2 FILE"));
        assert_eq!(Card::Quiet.save(&now), Card::Says("SAVED"));
        now.rounds = 1;
        assert_eq!(Card::Quiet.load(&mut now), Card::Load);
        assert_eq!(now.rounds, 1);
        assert_eq!((Card::Load.load(&mut now), now.rounds), (Card::Says("LOAD OK"), 4));
        assert_eq!(Card::Quiet.save(&now), Card::Overwrite);
        assert_eq!(Card::Overwrite.save(&now), Card::Says("SAVED"));
    }
}
