//! Menus, round transitions and native progress. The catalog describes
//! installed data. Only the save determines which entries players can pick.
use crate::movie;
use crate::rules::{
    fight::{Character, Pick, HEALTH, PLAYABLE, QUEST_START, STARTERS},
    quest::{Progress, Quest, CLOCK, STAGES},
};
use crate::setup::{self, Card, BUTTONS};
use kumite_sdk::Key;
use std::cmp::Ordering;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    Title,
    Select,
    Battle,
    Champion,
    Options,
    Setup,
    Quest,
    Replace,
    Explore,
    Collection,
    Movies,
    /// The buttons of a player, where the picture is, and the memory card.
    Controls,
    Adjust,
    Card,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    None,
    Exit,
    Preview,
    Load,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Tournament,
    Vs,
    Quest,
    Training,
    Replay,
    Demo,
}
pub const TITLES: [&str; 6] = ["TOURNAMENT", "VS", "QUEST", "TRAINING", "OPTIONS", "MULTIPLAYER"];
pub const DUMMIES: [&str; 10] = ["STAND", "GUARD", "CPU", "PLAYER 2", "CROUCH", "1 HIT", "JUMP", "HIGH", "MIDDLE", "LOW"];
/// Entries of Options.
pub const OPTIONS: usize = 9;
// The SLPM-86033 tournament table uses disc IDs. HOM and OLIEMS
// trade places in selection order, and NORK precedes UDAN.
const LADDER: [usize; 13] = [1, 0, 2, 3, 4, 5, 6, 8, 9, 7, 10, 12, 11];
#[path = "adventure.rs"]
pub mod adventure;
pub struct Menu {
    pub unlock_all: bool,
    pub adventure: adventure::Adventure,
    pub arena: usize,
    pub demo: Vec<[u16; 2]>,
    /// The heading of its camera in each tick.
    pub seen: Vec<u16>,
    recent: std::collections::VecDeque<usize>,
    pub screen: Screen,
    pub mode: Mode,
    pub title: usize,
    pub cursor: usize,
    pub picks: [Pick; 2],
    pub first: [usize; 2],
    pub locked: [bool; 2],
    pub round: usize,
    pub wins: [u8; 2],
    /// Matches each side won: in versus all, else in a row.
    pub victories: [u16; 2],
    pub starting_hp: [i32; 2],
    /// The number of the set, from 1 on.
    pub set: u8,
    /// Both would have won the match with the last set.
    pub sudden: bool,
    /// Matches each side won in a row.
    streak: [u16; 2],
    /// Ticks of the fights of a tournament, and how many it had when this one began.
    pub time: [u32; 2],
    pub continued: bool,
    pub progress: Progress,
    pub roster: Vec<Character>,
    pub dummy: usize,
    pub seed: u32,
    pub dirty: bool,
    pub idle: u32,
    /// Whose buttons are on the page, and what the memory card says.
    pub side: usize,
    pub card: Card,
    /// The movie the list is at, and one that is wanted.
    pub film: usize,
    pub movie: Option<usize>,
    /// The pak has movies.
    pub movies: bool,
}
fn shift(index: usize, back: bool, len: usize) -> usize {
    (index + if back { len - 1 } else { 1 }) % len
}
/// Whoever has not confirmed gets the other costume of a fighter if a confirmed one wears this. A fighter with a single
/// costume, or with both of them taken, stays as it is.
pub fn other_costume(picks: &mut [Pick], locked: &[bool], roster: &[Character]) {
    for i in (0..picks.len()).filter(|&i| !locked[i]) {
        let pick = picks[i];
        let other = Pick { alternate: !pick.alternate, ..pick };
        let taken = |p: Pick| picks.iter().zip(locked).any(|(&q, &locked)| locked && p == q);
        if taken(pick) && !taken(other) && roster.get(pick.slot).is_none_or(|c| c.models[0] != c.models[1]) {
            picks[i] = other;
        }
    }
}

impl Menu {
    pub fn new(versus: bool) -> Self {
        Self {
            adventure: Default::default(),
            unlock_all: true,
            arena: 632,
            demo: Vec::new(),
            seen: Vec::new(),
            recent: Default::default(),
            screen: if versus { Screen::Select } else { Screen::Title },
            mode: if versus { Mode::Vs } else { Mode::Tournament },
            title: usize::from(versus),
            cursor: 0,
            picks: [Pick::default(); 2],
            first: [0; 2],
            locked: [false; 2],
            round: 0,
            wins: [0; 2],
            victories: [0; 2],
            starting_hp: [HEALTH; 2],
            set: 1,
            sudden: false,
            streak: [0; 2],
            time: [0; 2],
            continued: false,
            progress: Progress::default(),
            roster: Vec::new(),
            dummy: 0,
            seed: 1,
            dirty: false,
            idle: 0,
            side: 0,
            card: Card::Quiet,
            film: 0,
            movie: None,
            movies: false,
        }
    }
    pub fn versus(&self) -> bool {
        self.mode == Mode::Vs
    }
    pub fn training(&self) -> bool {
        self.mode == Mode::Training
    }
    pub fn name(&self, slot: usize) -> &str {
        self.roster.get(slot).map(|c| c.name.as_str()).or_else(|| STARTERS.get(slot).map(|c| c.name)).unwrap_or("?")
    }
    pub fn full(&self) -> bool {
        self.roster.len() == PLAYABLE
    }
    pub fn choices(&self) -> Vec<usize> {
        (0..if self.mode == Mode::Quest { STARTERS.len() } else { self.roster.len().max(STARTERS.len()) }).filter(|&i| self.unlock_all || self.progress.available(i)).collect()
    }
    pub fn home(&mut self) {
        self.screen = Screen::Title;
        self.mode = Mode::Tournament;
        self.cursor = 0;
        self.idle = 0;
        self.picks = [Pick::default(); 2];
        self.victories = [0; 2];
        self.streak = [0; 2];
    }
    fn page(&mut self, screen: Screen, cursor: usize) {
        self.screen = screen;
        self.cursor = cursor;
    }
    fn reset_score(&mut self) {
        self.wins = [0; 2];
        self.starting_hp = [HEALTH; 2];
        self.set = 1;
        self.sudden = false;
    }
    pub fn select(&mut self) {
        self.screen = Screen::Select;
        self.locked = [false; 2];
        self.reset_score();
        self.continued = false;
        self.round = 0;
        self.time = [0; 2];
        let choices = self.choices();
        for (i, p) in self.picks.iter_mut().enumerate() {
            if let Some(index) = choices.iter().position(|slot| *slot == p.slot) {
                self.first[i] = index.saturating_sub(3);
            } else {
                *p = Pick::default();
                self.first[i] = 0;
            }
        }
    }
    fn versus_arena(&mut self) {
        // Like the PS1, try three candidates to avoid recent arenas.
        let mut seed = self.seed;
        for _ in 0..3 {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            self.arena = STAGES[((seed >> 16) * 15 / 65536) as usize];
            if !self.recent.contains(&self.arena) {
                break;
            }
        }
        self.recent.push_back(self.arena);
        if self.recent.len() > 11 {
            self.recent.pop_front();
        }
    }
    fn battle(&mut self) -> Action {
        match self.mode {
            Mode::Tournament => self.arena = STAGES[(self.round + 1) % 13],
            Mode::Training => self.arena = 635,
            Mode::Quest => self.arena = 632,
            Mode::Replay => self.arena = self.progress.replay.as_ref().map_or(632, |r| r.arena),
            _ => {}
        }
        self.screen = Screen::Battle;
        Action::Load
    }
    fn tournament(&mut self) -> Action {
        let slot = LADDER[self.round];
        self.picks[1] = Pick { slot, alternate: self.picks[0].slot == slot && !self.picks[0].alternate };
        self.battle()
    }
    /// One tick of a fight (0x80018224): at most 59'59"99.
    pub fn tick(&mut self) {
        if self.mode == Mode::Tournament {
            self.time[0] = (self.time[0] + 1).min(0x383ff);
        }
    }
    pub fn leave(&mut self) {
        match self.mode {
            Mode::Quest => self.page(Screen::Quest, 1),
            Mode::Replay => self.page(Screen::Options, 1),
            Mode::Demo => self.home(),
            _ => self.select(),
        }
    }
    /// The sets both have after one more, and whether the next one is a sudden death: one that nobody won counts for
    /// both, but not if both would win the match with it (0x80018f14).
    fn counted(&self, winner: Option<usize>) -> ([u8; 2], bool) {
        let won = [0, 1].map(|i| self.wins[i] + u8::from(winner != Some(1 - i)));
        if won.iter().all(|&n| n >= self.progress.rounds) {
            (won.map(|n| n - 1), true)
        } else {
            (won, self.sudden)
        }
    }
    /// Who has won the match with this set. Nobody winning a sudden death is for the computer, or for who has won more
    /// matches in a row.
    pub fn decided(&self, winner: Option<usize>) -> Option<usize> {
        let (won, _) = self.counted(winner);
        if let Some(i) = won.iter().position(|&n| n >= self.progress.rounds) {
            return Some(i);
        }
        let tie = self.sudden && winner.is_none();
        tie.then(|| match self.streak[0].cmp(&self.streak[1]) {
            _ if !self.versus() => 1,
            Ordering::Greater => 0,
            Ordering::Less => 1,
            Ordering::Equal => (self.seed & 1) as usize,
        })
    }
    pub fn result(&mut self, winner: Option<usize>, hp: [i32; 2]) -> Action {
        match self.mode {
            Mode::Replay | Mode::Demo => {
                self.leave();
                return Action::None;
            }
            Mode::Training => return self.battle(),
            Mode::Quest if winner != Some(0) => {
                self.home();
                return Action::None;
            }
            Mode::Quest => return self.explore(),
            _ => {}
        }
        let (won, sudden) = self.counted(winner);
        let carry = |hp: i32, more: u8| if more == 0 { HEALTH } else { (hp.max(0) + i32::from(more) * HEALTH / 10).min(HEALTH) };
        let more = self.progress.recovery;
        let hp = hp.map(|hp| carry(hp, more));
        let Some(i) = self.decided(winner) else {
            (self.wins, self.sudden) = (won, sudden);
            self.starting_hp = hp;
            self.set = self.set.saturating_add(1);
            return self.battle();
        };
        self.reset_score();
        self.victories[i] = self.victories[i].saturating_add(1);
        self.streak = std::array::from_fn(|j| if j == i { self.streak[i].saturating_add(1) } else { 0 });
        if self.versus() {
            self.select();
        }
        // (the winner goes on with what was left)
        self.starting_hp[i] = hp[i];
        if self.versus() {
            return Action::None;
        }
        self.victories[1 - i] = 0;
        if i == 0 {
            self.time[1] = self.time[0];
            self.round += 1;
            if self.round == if self.full() { LADDER.len() } else { STARTERS.len() } {
                self.screen = Screen::Champion;
                if self.full() {
                    self.progress.clear_tournament(self.picks[0].slot, self.continued);
                    self.dirty = true;
                }
                return Action::None;
            }
        } else {
            self.time[0] = self.time[1];
            self.continued = true;
        }
        self.tournament()
    }
    /// The player who has lost goes on, with somebody else if they like.
    pub fn go_on(&mut self, other: bool) -> Action {
        let again = self.result(Some(1), [0, HEALTH]);
        if !other {
            return again;
        }
        let (round, time) = (self.round, self.time);
        self.select();
        (self.round, self.time, self.continued) = (round, time, true);
        Action::None
    }
    /// One side cannot take the costume the other one has.
    fn dress(&mut self) {
        if self.versus() || self.training() {
            other_costume(&mut self.picks, &self.locked, &self.roster);
        }
    }
    fn choose(&mut self, side: usize, key: Key, confirm: bool, back: bool) -> Action {
        if side == 1 && !self.versus() {
            if self.mode == Mode::Tournament && key == Key::Start {
                self.mode = Mode::Vs;
                self.title = 1;
            }
            return Action::None;
        }
        let side = if self.training() && self.locked[0] { 1 } else { side };
        if back {
            if self.locked[side] {
                self.locked[side] = false
            } else if self.training() && side == 1 {
                self.locked[0] = false;
            } else if self.mode == Mode::Quest {
                self.page(Screen::Quest, 0)
            } else {
                self.home()
            }
        } else if !self.locked[side] {
            let choices = self.choices();
            let pick = &mut self.picks[side];
            match key {
                Key::Left | Key::Right => {
                    let n = choices.len();
                    let at = choices.iter().position(|&s| s == pick.slot).unwrap_or(0);
                    let left = key == Key::Left;
                    let next = shift(at, left, n);
                    pick.slot = choices[next];
                    let first = &mut self.first[side];
                    if (next + n - *first) % n >= 4 {
                        *first = shift(*first, left, n);
                    }
                    if self.roster.get(pick.slot).is_some_and(|c| c.models[0] == c.models[1]) {
                        pick.alternate = false;
                    }
                }
                Key::Up | Key::Down => {
                    if self.roster.get(pick.slot).is_none_or(|c| c.models[0] != c.models[1]) {
                        pick.alternate = !pick.alternate;
                    }
                }
                _ if confirm => {
                    self.locked[side] = true;
                    self.dress();
                    match self.mode {
                        Mode::Tournament => return self.tournament(),
                        Mode::Quest => {
                            let mut quest = Quest::new(self.picks[0].slot, self.seed);
                            quest.alternate = self.picks[0].alternate;
                            self.progress.quest = Some(quest);
                            self.adventure.begun = true;
                            return self.explore();
                        }
                        _ if self.locked.iter().all(|v| *v) => {
                            if self.versus() {
                                self.versus_arena();
                            }
                            return self.battle();
                        }
                        _ => return Action::Preview,
                    }
                }
                _ => {}
            }
            self.dress();
        }
        Action::None
    }
    pub fn attract(&mut self, root: &std::path::Path) -> anyhow::Result<Action> {
        if self.screen != Screen::Title {
            return Ok(Action::None);
        }
        self.idle += 1;
        if self.idle < 600 {
            return Ok(Action::None);
        }
        self.idle = 0;
        let path = root.join(ok_tobal2_converter::replay::FILE);
        if !kumite_fs::exists(&path) {
            return Ok(Action::None);
        }
        let data = kumite_fs::read(&path)?;
        let demos = ok_tobal2_converter::replay::read(&data)?;
        let demo = demos[self.progress.demos as usize % demos.len()];
        self.demo = demo.pads()?;
        self.seen = demo.headings()?;
        self.mode = Mode::Demo;
        self.picks = std::array::from_fn(|i| Pick { slot: demo.slots[i], alternate: demo.alternate[i] });
        self.arena = demo.arena;
        self.reset_score();
        Ok(self.battle())
    }
    pub fn input(&mut self, side: usize, key: Key) -> Action {
        self.idle = 0;
        if side > 1 {
            return Action::None;
        }
        let confirm = matches!(key, Key::Start | Key::Button(0..=2));
        let back = matches!(key, Key::Back | Key::Button(3));
        let prev = matches!(key, Key::Up | Key::Left);
        let vertical = matches!(key, Key::Up | Key::Down);
        let horizontal = matches!(key, Key::Left | Key::Right);
        match self.screen {
            Screen::Title => {
                if back {
                    return Action::Exit;
                }
                if vertical || horizontal {
                    self.title = shift(self.title, prev, TITLES.len());
                }
                if confirm {
                    if side == 1 {
                        self.title = 1;
                    }
                    match self.title {
                        2 => {
                            self.mode = Mode::Quest;
                            self.page(Screen::Quest, usize::from(self.progress.quest.is_some()));
                        }
                        5 => return Action::None,
                        4 => self.page(Screen::Options, 0),
                        _ => {
                            self.mode = [Mode::Tournament, Mode::Vs, Mode::Quest, Mode::Training][self.title];
                            self.select();
                        }
                    }
                }
            }
            Screen::Select => return self.choose(side, key, confirm, back),
            Screen::Champion => {
                if confirm || back {
                    self.home()
                }
            }
            Screen::Quest => {
                if back {
                    self.home();
                } else if vertical {
                    self.cursor = shift(self.cursor, prev, 3);
                } else if confirm {
                    match self.cursor {
                        0 if !self.adventure.available => {}
                        0 if self.full() && self.progress.quest.is_some() => self.page(Screen::Replace, 1),
                        0 if self.full() => self.select(),
                        1 if self.adventure.available && self.full() && self.progress.quest.is_some() => return self.explore(),
                        2 => self.home(),
                        _ => {}
                    }
                }
            }
            Screen::Replace => {
                if back {
                    self.page(Screen::Quest, 1);
                } else if vertical || horizontal {
                    self.cursor ^= 1;
                } else if confirm {
                    if self.cursor == 0 {
                        self.select()
                    } else {
                        self.page(Screen::Quest, 1)
                    }
                }
            }
            Screen::Explore => return self.field_key(key),
            Screen::Options => {
                if back {
                    self.home();
                } else if vertical {
                    self.cursor = shift(self.cursor, prev, OPTIONS);
                } else if confirm {
                    match self.cursor {
                        0 => self.page(Screen::Setup, 0),
                        5 => self.page(Screen::Controls, 0),
                        6 => self.page(Screen::Adjust, 0),
                        7 => {
                            self.card = Card::Quiet;
                            self.page(Screen::Card, 0);
                        }
                        1 => {
                            if let Some(r) = &self.progress.replay
                                && r.slots.iter().all(|&id| id < self.roster.len())
                            {
                                self.picks = std::array::from_fn(|i| Pick { slot: r.slots[i], alternate: r.costumes[i] });
                                self.progress.play_replay();
                                self.dirty = true;
                                self.mode = Mode::Replay;
                                return self.battle();
                            }
                        }
                        2 => self.page(Screen::Collection, 0),
                        3 => self.dummy = shift(self.dummy, false, DUMMIES.len()),
                        4 if self.movies => self.page(Screen::Movies, 0),
                        4 => {}
                        _ => self.home(),
                    }
                } else if horizontal && self.cursor == 3 {
                    self.dummy = shift(self.dummy, prev, DUMMIES.len());
                }
            }
            Screen::Collection => {
                if back || confirm {
                    self.page(Screen::Options, 2);
                } else if vertical || horizontal {
                    let count = PLAYABLE - QUEST_START;
                    let offset = if horizontal { 10 } else { 1 };
                    self.cursor = (self.cursor + if prev { count - offset } else { offset }) % count;
                }
            }
            Screen::Controls => {
                let last = BUTTONS.len() + 2;
                if back || (confirm && self.cursor == last) {
                    self.page(Screen::Options, 5);
                } else if vertical {
                    self.cursor = shift(self.cursor, prev, last + 1);
                } else {
                    let buttons = &mut self.progress.buttons[self.side];
                    match self.cursor {
                        0 => self.side ^= 1,
                        i if i <= BUTTONS.len() => setup::change(buttons, i - 1, prev),
                        _ if confirm => *buttons = setup::PLAIN,
                        _ => {}
                    }
                    self.dirty = true;
                }
            }
            // (0x80015d50)
            Screen::Adjust => {
                if back || confirm {
                    self.page(Screen::Options, 6);
                } else {
                    self.progress.shift = setup::shifted(self.progress.shift, key);
                    self.dirty = true;
                }
            }
            Screen::Card => {
                if back || (confirm && self.cursor == 2) {
                    self.page(Screen::Options, 7);
                } else if vertical {
                    self.card = Card::Quiet;
                    self.cursor = shift(self.cursor, prev, 3);
                } else if confirm {
                    self.card = if self.cursor == 0 { self.card.save(&self.progress) } else { self.card.load(&mut self.progress) };
                    self.dirty = true;
                }
            }
            // (0x80015eac)
            Screen::Movies => {
                if back || (confirm && self.cursor == 1) {
                    self.page(Screen::Options, 4);
                } else if vertical {
                    self.cursor ^= 1;
                } else if confirm {
                    self.movie = Some(self.film);
                } else if horizontal && self.cursor == 0 {
                    // (over those not seen yet)
                    let open = |n: &usize| self.unlock_all || *n < movie::ROCK || self.progress.movies >> n & 1 == 1;
                    let ways = (1..=movie::COUNT).map(|by| (self.film + if prev { movie::COUNT - by } else { by }) % movie::COUNT);
                    self.film = { ways }.find(open).unwrap_or(0);
                }
            }
            Screen::Setup => {
                if back || (confirm && self.cursor == 5) {
                    self.page(Screen::Options, 0);
                } else if vertical {
                    self.cursor = shift(self.cursor, prev, 6);
                } else if horizontal || confirm {
                    let p = &mut self.progress;
                    match self.cursor {
                        0 => p.difficulty = shift(p.difficulty, prev, 3),
                        1 => p.rounds = 1 + shift(usize::from(p.rounds - 1), prev, 5) as u8,
                        2 => p.clock = shift(p.clock, prev, CLOCK.len()),
                        3 => p.recovery = shift(p.recovery as usize, prev, 6) as u8,
                        4 => p.mono = !p.mono,
                        _ => {}
                    }
                    self.dirty = true;
                }
            }
            Screen::Battle => {}
        }
        Action::None
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn portraits_scroll_in_both_directions_across_the_wrap() {
        let mut m = Menu::new(true);
        for key in [Key::Right, Key::Left] {
            for _ in 0..2 * STARTERS.len() {
                m.input(0, key);
                let col = (m.picks[0].slot + STARTERS.len() - m.first[0]) % STARTERS.len();
                assert!(col < 4);
                assert_eq!(m.first[1], 0);
            }
        }
        assert_eq!(m.picks[0].slot, 0);
        assert_eq!(m.first[0], 0);
    }
    #[test]
    fn two_sides_never_wear_the_same_costume() {
        for mode in [Mode::Vs, Mode::Training] {
            for alternate in [false, true] {
                let mut m = Menu::new(false);
                m.mode = mode;
                m.screen = Screen::Select;
                if alternate {
                    m.input(0, Key::Up);
                }
                m.input(0, Key::Start);
                let side = usize::from(mode == Mode::Vs);
                // The other one has the free costume at once, and keeps it on the way round the roster.
                for key in [None, Some(Key::Up), Some(Key::Down), Some(Key::Right), Some(Key::Up), Some(Key::Left)] {
                    if let Some(key) = key {
                        m.input(side, key);
                    }
                    assert_ne!(m.picks[0], m.picks[1]);
                }
                assert_eq!(m.picks[1], Pick { slot: 0, alternate: !alternate });
                assert_eq!(m.input(side, Key::Start), Action::Load);
                assert_eq!(m.picks[0], Pick { slot: 0, alternate });
            }
        }
    }
    #[test]
    fn a_costume_is_given_away_only_while_one_is_free() {
        let roster = Menu::new(false).roster;
        let mut picks = [Pick::first(0); 3];
        other_costume(&mut picks, &[true, false, false], &roster);
        assert_eq!(picks.map(|p| p.alternate), [false, true, true]);
        // (a third one of the same fighter has to share)
        other_costume(&mut picks, &[true, true, false], &roster);
        assert_eq!(picks.map(|p| p.alternate), [false, true, true]);
    }
    #[test]
    fn two_players_choose_and_confirm_independently() {
        let mut m = Menu::new(false);
        m.input(0, Key::Down);
        m.input(0, Key::Start);
        assert!(m.versus());
        m.input(1, Key::Left);
        m.input(1, Key::Up);
        m.input(0, Key::Right);
        assert_eq!(m.input(1, Key::Button(0)), Action::Preview);
        m.input(1, Key::Right);
        assert_eq!(m.picks[1].slot, 9);
        m.input(1, Key::Back);
        assert!(!m.locked[1]);
        m.input(1, Key::Start);
        assert_eq!(m.input(0, Key::Start), Action::Load);
        assert_eq!(m.picks.map(|p| STARTERS[p.slot].models[usize::from(p.alternate)]), [19, 82]);
        m.progress.rounds = 1;
        m.result(Some(0), [100, 0]);
        assert_eq!(m.screen, Screen::Select);
        assert_eq!(m.locked, [false; 2]);
    }
    #[test]
    fn tournament_retries_then_faces_the_bosses() {
        let mut m = Menu::new(false);
        m.roster = (0..PLAYABLE).map(|_| Character { name: String::new(), models: [0, 1], bank: 0 }).collect();
        assert_eq!(m.choices().len(), PLAYABLE);
        m.unlock_all = false;
        assert_eq!(m.choices().len(), 10);
        m.input(0, Key::Start);
        assert_eq!(m.input(0, Key::Button(0)), Action::Load);
        for _ in 0..2 {
            assert_eq!(m.result(Some(1), [0, 100]), Action::Load);
        }
        assert!(m.continued);
        // Whoever goes on can do so with somebody else, against the same one.
        m.round = 3;
        m.wins = [0, 1];
        assert_eq!((m.go_on(true), m.screen, m.round, m.continued), (Action::None, Screen::Select, 3, true));
        assert_eq!(m.input(0, Key::Button(0)), Action::Load);
        assert_eq!((m.picks[1].slot, m.wins), (LADDER[3], [0; 2]));
        m.wins = [0, 1];
        assert_eq!((m.go_on(false), m.screen, m.round), (Action::Load, Screen::Battle, 3));
        m.round = 0;
        m.tournament();
        for slot in LADDER {
            assert_eq!(m.picks[1].slot, slot);
            m.result(Some(0), [10, 0]);
            assert_eq!(m.wins, [1, 0]);
            m.result(Some(0), [10, 0]);
        }
        assert_eq!(m.screen, Screen::Champion);
        assert!(m.progress.available(12));
        assert!(!m.progress.available(28));
        m.input(0, Key::Start);
        m.input(0, Key::Start);
        m.input(0, Key::Left);
        assert_eq!(m.picks[0].slot, 12);
    }
    #[test]
    fn a_draw_counts_for_both_until_a_sudden_death() {
        let mut m = Menu::new(false);
        m.roster = (0..PLAYABLE).map(|_| Character { name: String::new(), models: [0, 1], bank: 0 }).collect();
        m.input(0, Key::Start);
        m.input(0, Key::Button(0));
        assert_eq!(m.result(None, [0; 2]), Action::Load);
        assert_eq!((m.wins, m.set, m.sudden), ([1; 2], 2, false));
        m.result(None, [0; 2]);
        assert_eq!((m.wins, m.set, m.sudden, m.starting_hp), ([1; 2], 3, true, [HEALTH; 2]));
        // (the computer wins that, unless the player does)
        assert_eq!([None, Some(0), Some(1)].map(|w| m.decided(w)), [Some(1), Some(0), Some(1)]);
        m.result(None, [0; 2]);
        assert_eq!((m.wins, m.set, m.sudden, m.round, m.continued), ([0; 2], 1, false, 0, true));
        m.mode = Mode::Vs;
        (m.sudden, m.wins) = (true, [1; 2]);
        (m.streak, m.seed) = ([0, 3], 0);
        assert_eq!(m.decided(None), Some(1));
        m.streak = [0; 2];
        assert_eq!(m.decided(None), Some(0));
    }
    #[test]
    fn with_recovery_both_go_on_with_what_they_have_left() {
        let mut m = Menu::new(false);
        m.roster = (0..PLAYABLE).map(|_| Character { name: String::new(), models: [0, 1], bank: 0 }).collect();
        m.input(0, Key::Start);
        m.input(0, Key::Button(0));
        m.progress.recovery = 2;
        let more = 2 * HEALTH / 10;
        m.result(Some(1), [-3, 100]);
        assert_eq!(m.starting_hp, [more, 100 + more]);
        m.result(Some(0), [HEALTH - 1, 0]);
        assert_eq!(m.starting_hp, [HEALTH, more]);
        m.result(Some(0), [10, 0]);
        assert_eq!((m.round, m.starting_hp), (1, [10 + more, HEALTH]));
    }
    #[test]
    fn training_uses_one_pad_for_both_picks() {
        let mut m = Menu::new(false);
        for k in [Key::Down, Key::Down, Key::Down, Key::Start, Key::Right, Key::Start, Key::Right, Key::Right] {
            m.input(0, k);
        }
        assert!(m.training());
        assert_eq!(m.input(0, Key::Start), Action::Load);
        assert_eq!(m.picks.map(|p| p.slot), [1, 2]);
    }
}
