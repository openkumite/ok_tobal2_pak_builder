//! What the game says about items, and for how long.
use std::collections::VecDeque;

/// Effects of the program that go with it.
pub const GOT: u16 = 62;
pub const GOOD: u16 = 63;
pub const BAD: u16 = 64;
pub const WORN: u16 = 65;
pub const STRANGE: u16 = 67;
/// From the hand into the bag.
pub const HAND: u16 = 68;
pub const MIXED: u16 = 71;
pub const CURSED: u16 = 72;
pub const DONE: u16 = 157;
pub const REFUSED: u16 = 159;
/// Something from the floor.
pub const PICK_UP: u16 = 32;

/// What there is to say and to hear.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Said {
    pub lines: Vec<String>,
    pub noises: Vec<u16>,
}
impl Said {
    pub fn say(&mut self, text: impl Into<String>) {
        self.lines.push(text.into());
    }
    pub fn hear(&mut self, noise: u16) {
        self.noises.push(noise);
    }
    pub fn both(&mut self, noise: u16, text: impl Into<String>) {
        self.hear(noise);
        self.say(text);
    }
}
impl<T: Into<String>> From<T> for Said {
    fn from(text: T) -> Self {
        Self { lines: vec![text.into()], noises: Vec::new() }
    }
}

/// How many messages can wait (0x800a443c).
const WAITING: usize = 4;
/// How long one is read, in ticks.
const READ: u8 = 128;
/// How high its window is, and how fast it opens (0x800a4580).
pub const TALL: u8 = 36;
const OPENS: u8 = 8;

/// The messages over the picture, one after the other.
#[derive(Clone, Debug, Default)]
pub struct Board {
    /// Each with whether it is about the opponent.
    waiting: VecDeque<(String, bool)>,
    shown: Option<(String, bool)>,
    left: u8,
    tall: u8,
    pub noises: Vec<u16>,
}
impl Board {
    pub fn take(&mut self, said: &mut Said, foe: bool) {
        self.noises.append(&mut said.noises);
        said.lines.drain(..).for_each(|line| self.push(line, foe));
    }
    fn push(&mut self, line: String, foe: bool) {
        self.waiting.push_back((line, foe));
        if self.waiting.len() > WAITING {
            self.waiting.pop_front();
        }
        // (a new one does not wait for one that was there already, but those of one moment are all read)
        if self.waiting.len() == 1 && self.left < READ {
            self.shown = None;
        }
    }
    /// One tick (0x800a46c0).
    pub fn tick(&mut self) {
        if self.shown.is_none() {
            self.shown = self.waiting.pop_front();
            (self.left, self.tall) = (READ, 0);
        }
        if self.tall < TALL {
            self.tall += OPENS;
        } else if self.left > 0 {
            self.left -= 1;
        } else {
            self.shown = None;
        }
    }
    /// The text, whether it is about the opponent, and how high the window is.
    pub fn shown(&self) -> Option<(&str, bool, u8)> {
        self.shown.as_ref().map(|(line, foe)| (line.as_str(), *foe, self.tall.min(TALL)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn text(b: &Board) -> &str {
        b.shown().map_or("", |s| s.0)
    }
    #[test]
    fn messages_of_one_moment_wait_and_later_ones_do_not() {
        let mut b = Board::default();
        let mut said = Said::from("one");
        said.both(BAD, "two");
        b.take(&mut said, false);
        assert_eq!((said, b.noises.as_slice()), (Said::default(), &[BAD][..]));
        b.tick();
        assert_eq!(b.shown(), Some(("one", false, 8)));
        let ticks = (1..).take_while(|_| {
            b.tick();
            text(&b) == "one"
        });
        assert_eq!(ticks.count(), 4 + 128);
        b.tick();
        assert_eq!(text(&b), "two");
        (0..20).for_each(|_| b.tick());
        b.take(&mut "three".into(), true);
        b.tick();
        assert_eq!(b.shown(), Some(("three", true, 8)));
        (0..200).for_each(|_| b.tick());
        assert_eq!(b.shown(), None);
    }
}
