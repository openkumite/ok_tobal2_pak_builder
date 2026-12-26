//! The five best times of a whole tournament (0x8007b16c, 0x8007b364 and 0x8007b934 of SLPM-86033).
use crate::raster::{Frame, Page};
use kumite_sdk::Key;
use ok_tobal2_converter::staff::Big;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Time {
    pub ticks: u32,
    pub slot: usize,
    pub name: [u8; 3],
}
const ROWS: usize = 5;
const LETTERS: &[u8] = b" ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789.";
/// What the game knows before anybody has played: fifty minutes and more.
pub fn first() -> Vec<Time> {
    let row = |(i, slot)| Time { ticks: 192_000 + 3840 * i as u32, slot, name: [b'A' + i as u8; 3] };
    [1, 0, 2, 3, 4].into_iter().enumerate().map(row).collect()
}
pub fn valid(times: &[Time]) -> bool {
    times.len() == ROWS && times.iter().all(|t| t.name.iter().all(|c| LETTERS.contains(c)))
}
/// The row of a new time, if it is one of the best.
pub fn enter(times: &mut Vec<Time>, ticks: u32, slot: usize) -> Option<usize> {
    let row = times.iter().position(|t| ticks < t.ticks)?;
    times.insert(row, Time { ticks, slot, name: *b"A  " });
    times.truncate(ROWS);
    Some(row)
}

/// Ticks they are seen between two demonstrations, and after the last letter, when Start ends it after some of them.
const SEEN: usize = 384;
const REST: usize = 320;
const AT_LEAST: usize = 64;
/// Ticks until a direction that is held counts again, at first and then. (These are ours.)
const AGAIN: [u8; 2] = [20, 5];

/// The three letters of the one who has just won.
struct Sign {
    row: usize,
    letter: usize,
    again: u8,
}
pub struct Table {
    rows: Vec<(Time, String)>,
    sign: Option<Sign>,
    /// Ticks since the last letter.
    rest: usize,
    tick: usize,
}
/// What a letter does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Noise {
    Turn,
    Set,
}
impl Table {
    /// `row`: who has to sign.
    pub fn new(rows: Vec<(Time, String)>, row: Option<usize>) -> Self {
        Self { rows, sign: row.map(|row| Sign { row, letter: 0, again: 0 }), rest: 0, tick: 0 }
    }
    /// The row and the letters it has now.
    pub fn signed(&self) -> Option<(usize, [u8; 3])> {
        let row = self.sign.as_ref()?.row;
        Some((row, self.rows[row].0.name))
    }
    fn turn(&mut self, by: usize) -> Option<Noise> {
        let sign = self.sign.as_ref().filter(|s| s.letter < 3)?;
        let c = &mut self.rows[sign.row].0.name[sign.letter];
        let i = LETTERS.iter().position(|l| l == c).unwrap_or(0);
        *c = LETTERS[(i + by) % LETTERS.len()];
        Some(Noise::Turn)
    }
    pub fn key(&mut self, key: Key) -> Option<Noise> {
        if let Key::Left | Key::Right = key {
            self.sign.as_mut()?.again = AGAIN[0];
            return self.turn(if key == Key::Right { 1 } else { LETTERS.len() - 1 });
        }
        let sign = self.sign.as_mut().filter(|s| s.letter < 3)?;
        let name = &mut self.rows[sign.row].0.name;
        match key {
            Key::Button(0..=2) => {
                sign.letter += 1;
                // (the next one begins with the same)
                if sign.letter < 3 {
                    name[sign.letter] = name[sign.letter - 1];
                }
            }
            Key::Button(_) | Key::Back => {
                name[sign.letter] = b' ';
                sign.letter = sign.letter.saturating_sub(1);
            }
            _ => return None,
        }
        Some(Noise::Set)
    }
    /// One tick, with the direction that is held. None: it is over.
    pub fn step(&mut self, way: Option<Key>, start: bool) -> Option<Option<Noise>> {
        self.tick += 1;
        let Some(sign) = &mut self.sign else {
            return (self.tick < SEEN && !start).then_some(None);
        };
        if sign.letter == 3 {
            self.rest += 1;
            return (self.rest < REST && !(start && self.rest > AT_LEAST)).then_some(None);
        }
        let Some(way) = way else {
            sign.again = AGAIN[0];
            return Some(None);
        };
        sign.again = sign.again.saturating_sub(1);
        if sign.again > 0 {
            return Some(None);
        }
        let noise = self.key(way);
        if let Some(sign) = &mut self.sign {
            sign.again = AGAIN[1];
        }
        Some(noise)
    }
    pub fn draw(&self, out: &mut Frame, big: &Big) {
        let mut put = |mut x: i32, y: i32, text: &str| {
            for c in text.bytes() {
                let (letter, step) = big.letter(c);
                if let Some(l) = letter {
                    out.sprite(&big.mem, Page { page: l.page, clut: l.clut }, [x, y], l.uv, l.size, [128; 3]);
                }
                x += step;
            }
        };
        let middle = |x: i32, text: &str| x - text.bytes().map(|c| big.letter(c).1).sum::<i32>() / 2;
        // Everything comes from the right, one row after the other.
        let gone = 16 * self.tick as i32;
        let x = 256 + (256 - gone).max(0);
        for (y, text) in [(75, "TOURNAMENT"), (115, "TIME RANKING")] {
            put(middle(x, text), y, text);
        }
        for (i, (time, who)) in self.rows.iter().enumerate() {
            let (x, y) = ((512 + 256 * i as i32 - gone).clamp(0, 512), 185 + 50 * i as i32);
            let own = self.sign.as_ref().is_some_and(|s| s.row == i);
            // (the new one blinks)
            if x > 0 || !own || self.tick & 32 != 0 {
                let place = ["1ST", "2ND", "3RD", "4TH", "5TH"][i.min(4)];
                put(middle(x + 70, place), y, place);
                let time = clock(time.ticks);
                put(middle(x + 185, &time), y, &time);
                put(x + 265, y, &who.chars().take(7).collect::<String>());
            }
            for (k, c) in time.name.iter().enumerate() {
                put(x + [410, 430, 450][k], y, &char::from(*c).to_string());
            }
        }
        if let Some(sign) = self.sign.as_ref().filter(|s| s.letter < 3) {
            let (x, y) = (410 + 20 * sign.letter as i32, 212 + 50 * sign.row as i32);
            out.block([x - 2, y - 2], [24, 6], [224; 3]);
            out.block([x, y], [20, 2], [64; 3]);
        }
    }
}
/// Minutes, seconds and hundredths (0x80021be0).
fn clock(ticks: u32) -> String {
    let seconds = ticks / 64;
    format!("{:02}'{:02}\"{:02}", seconds / 60, seconds % 60, (ticks % 64) * 25 / 16)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_best_five_stay() {
        let mut times = first();
        assert!(valid(&times));
        assert_eq!(clock(times[0].ticks), "50'00\"00");
        assert_eq!(enter(&mut times, 999_999, 7), None);
        // Who was first with a time stays before others with the same.
        assert_eq!(enter(&mut times, 192_000, 7), Some(1));
        assert_eq!(enter(&mut times, 64 * 61 + 32, 8), Some(0));
        assert_eq!(times.iter().map(|t| t.slot).collect::<Vec<_>>(), [8, 1, 7, 0, 2]);
        assert_eq!(clock(times[0].ticks), "01'01\"50");
        assert!(valid(&times) && !valid(&times[1..]));
    }
    #[test]
    fn a_winner_signs_with_three_letters() {
        let mut times = first();
        let row = enter(&mut times, 100, 0);
        let mut t = Table::new(times.into_iter().map(|t| (t, "CHUJI".into())).collect(), row);
        assert_eq!(t.signed(), Some((0, *b"A  ")));
        assert_eq!(t.key(Key::Right), Some(Noise::Turn));
        t.key(Key::Button(0));
        assert_eq!(t.signed(), Some((0, *b"BB ")));
        (0..3).for_each(|_| _ = t.key(Key::Left));
        assert_eq!(t.signed(), Some((0, *b"B. ")));
        t.key(Key::Button(3));
        assert_eq!(t.signed(), Some((0, *b"B  ")));
        // Held, it goes on by itself.
        let turns = (0..30).filter(|_| t.step(Some(Key::Right), false) == Some(Some(Noise::Turn))).count();
        assert_eq!((turns, t.signed()), (3, Some((0, *b"E  "))));
        assert_eq!(t.step(None, true), Some(None));
        (0..3).for_each(|_| _ = t.key(Key::Button(1)));
        assert_eq!((t.signed(), t.key(Key::Right), t.key(Key::Button(0))), (Some((0, *b"EEE")), None, None));
        let left = (0..1000).take_while(|_| t.step(None, true).is_some()).count();
        assert_eq!(left, AT_LEAST);
    }
}
