//! The maps between the dungeons: who lives there, what they say as the story goes on, and which doors it shuts.
use super::field::{distance, Event, Place, Point, Villager};
use super::items::{self, Item, SHELF};
use super::{board, ground, Quest, DUNGEONS};
use crate::movie;
use ok_tobal2_converter::{
    quest::{self, TILE},
    rules::Door,
};
use serde::{Deserialize, Serialize};

/// Where a door leads to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Way {
    pub place: Place,
    pub dungeon: usize,
    pub floor: u8,
    pub at: Point,
    pub height: i32,
}
/// Of the story. The bits are ours, their meaning is the original's (0x80123ab4, 0x80123abc).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Story {
    begun: bool,
    done: u8,
    /// Took what lies behind the houses of Tagaro.
    pub(super) gifted: bool,
    /// How far they have talked, in the order of `LANDS`.
    talks: [u8; 7],
}
/// The archaeologist lets the hero go to the ruins.
const RUINS: u8 = 1;
/// The seal and the key are given.
const SEAL: u8 = 2;
const KEY: u8 = 4;
/// The watchman saw the seal.
const PASS: u8 = 8;
const MINE: u8 = 16;
const MINE_2: u8 = 32;
/// The five rocks opened the way to the castle.
const MELTED: u8 = 64;

/// The things of the story, by their bit in `Pack::relics`: items 110 to 117.
const FIRST: u8 = 110;
pub const RELICS: std::ops::RangeInclusive<u8> = FIRST..=117;
const ROYAL: u8 = 111;
/// Behind the houses of Tagaro: more life.
pub(super) const GIFT: u8 = 31;
pub(super) const GIFT_AT: Point = [34100, 15360];
/// No more things lie on one map.
const LITTER: usize = 32;
/// Where the first thing of a shop lies, by its map, and how far the others are from it: three rows of two (0x80094a68).
const SHELVES: [(u8, Point, i32); 3] = [(11, [8704, 5632], 1536), (12, [922, 1536], 1638), (18, [16384, 13824], 1536)];
const MINE_KEY: u8 = 112;
const MINE_KEY_2: u8 = 113;
/// The rock of each dungeon that has one, and where its last opponent leaves it (0x80095dcc, 0x800962c4, 0x800964fc,
/// 0x80096b60, 0x80096cb0).
pub(super) fn rock(dungeon: usize) -> Option<(u8, Point)> {
    Some(match dungeon {
        0 => (110, [4096, 6656]),
        1 => (114, [4096, 6656]),
        2 => (115, [53248, 6656]),
        3 => (116, [20480, 12288]),
        5 => (117, [20480, 6656]),
        _ => return None,
    })
}
/// As the original's questions at the doors call them.
const NAMES: [&str; 8] = ["Practice Dungeon", "Ruins Dungeon", "Shrine Dungeon", "Mine Dungeon", "", "Mine Dungeon 2", "Sealed Maze", "Evil Shrine"];
/// The map of the first floor of each dungeon. The small mine has another for its second.
const ENTRANCES: [u8; 8] = [33, 30, 38, 23, 35, 19, 28, 10];
const SMALL_MINE: u8 = 15;
/// The room behind the king of the castle, and the barrier in it that leads to Tagaro (0x8009fa7c, 0x8009ddf8).
pub const BARRIER: u8 = 37;
/// The relic that opens it (0x800d0668): ticks, and how high and how far before the middle it is behind them. Where that
/// is the same it turns around twice.
const FLIGHT: [(u16, [i32; 2]); 10] = [
    (0, [2048, 0]),
    (64, [4096, 1024]),
    (64, [4096, 1024]),
    (10, [3993, 1740]),
    (10, [3788, 2457]),
    (10, [3379, 2969]),
    (10, [2867, 3584]),
    (10, [2150, 4096]),
    (64, [2150, 4096]),
    (32, [1536, 4096]),
];
/// Its model.
pub const RELIC: usize = 45;
/// Where the relic is after so many ticks, how high, and how far it has turned, in 4096ths. None: it is done.
pub fn relic(tick: u16) -> Option<(Point, i32, i32)> {
    let mut left = tick;
    let i = FLIGHT.windows(2).position(|w| {
        let here = left < w[1].0;
        left -= if here { 0 } else { w[1].0 };
        here
    })?;
    let ([from, to], ticks, left) = ([FLIGHT[i].1, FLIGHT[i + 1].1], i32::from(FLIGHT[i + 1].0), i32::from(left));
    let [high, before] = [0, 1].map(|k| from[k] + (to[k] - from[k]) * left / ticks);
    let turn = if from == to { 2 * 4096 * left / ticks } else { 0 };
    Some(([HOME.0[0], HOME.0[1] - before], high, turn))
}
const HOME: (Point, Way) = ([2 * TILE, 3 * TILE], Way { place: Place::Town, dungeon: 0, floor: 0, at: [14 * TILE, 11 * TILE], height: 0 });

/// What a door says to who walks into it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Gate {
    /// It opens, and there may be something to say about it.
    Open(&'static str),
    /// A question first.
    Ask(String),
    Shut(Words),
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Words {
    None,
    Text(String),
    /// By group and number on the disc.
    Message(usize, usize),
}

/// The place on a floor of a map. The inn has its rooms and its lobby on one.
fn place(room: u8, floor: u8, at: Point) -> Option<(Place, usize, u8)> {
    let dungeon = ENTRANCES.iter().position(|&r| r == room);
    Some(match room {
        26 => (Place::Town, 0, 0),
        11 => (Place::Store, 0, 0),
        16 => (Place::Temple, 0, 0),
        42 => (Place::Elder, 0, 0),
        13 if at[1] > 6 * TILE => (Place::Inn, 0, 0),
        13 => (Place::Lobby, 0, 0),
        SMALL_MINE => (Place::Dungeon, 4, 1),
        _ => match dungeon {
            Some(d) => (Place::Dungeon, d, 0),
            None if floor == 0 && Place::Land(room).room().is_some() => (Place::Land(room), 0, 0),
            None => return None,
        },
    })
}
/// The doors and passages of a map, with their heights and whether they are its open edge.
pub fn doors(room: usize, floor: usize, events: &[quest::Event]) -> Vec<(Point, i32, bool, Way)> {
    let way = |to, floor, at, height| place(to, floor, at).map(|(place, dungeon, floor)| Way { place, dungeon, floor, at, height });
    let table = items::rules().doors.iter().filter(|d| (usize::from(d.room), usize::from(d.floor)) == (room, floor));
    let table = table.filter_map(|d: &Door| Some((d.at, d.height, d.wide, way(d.to, d.to_floor, d.out, d.rise)?)));
    let passages = events.iter().filter_map(|event| match *event {
        quest::Event::Door { at, height, to, out, rise, .. } => Some((at, height, false, way(if to == 0 { room as u8 } else { to }, 0, out, rise)?)),
        _ => None,
    });
    let barrier = (room == usize::from(BARRIER)).then_some((HOME.0, 0, false, HOME.1));
    table.chain(passages).chain(barrier).collect()
}
/// Where one comes to a map first.
pub fn arrival(room: usize) -> Option<Way> {
    let door = items::rules().doors.iter().find(|d| usize::from(d.to) == room && d.to_floor == 0)?;
    place(door.to, 0, door.out).map(|(place, dungeon, floor)| Way { place, dungeon, floor, at: door.out, height: door.rise })
}

impl Way {
    pub fn name(&self) -> &'static str {
        match self.place {
            Place::Dungeon => DUNGEONS[self.dungeon],
            place => place.name(),
        }
    }
    /// Away from the nearest door, for who comes out of it.
    fn face(&self) -> Option<Point> {
        let room = self.place.room()?;
        let doors = items::rules().doors.iter().filter(|d| usize::from(d.room) == room && d.floor == 0);
        let door = doors.min_by_key(|d| distance(d.at, self.at))?;
        let [x, z] = [0, 1].map(|i| self.at[i] - door.at[i]);
        (distance(door.at, self.at) < i64::from(2 * TILE).pow(2)).then(|| if x.abs() > z.abs() { [x.signum(), 0] } else { [0, z.signum()] })
    }
}
/// The maps with a name and who lives there: the fighter, where and which way they look (0x8009cde4, 0x8008e4ac).
/// The names are ours.
type Land = (u8, &'static str, Option<(usize, Point, Point)>);
const LANDS: [Land; 21] = [
    (45, "ARCHAEOLOGIST", Some((163, [200, 250], [1, 0]))),
    (31, "WATCHMAN", Some((161, [200, 250], [1, 0]))),
    (32, "SHRINE", Some((157, [350, 288], [0, 1]))),
    (6, "FOREMAN", Some((158, [438, 395], [0, 1]))),
    (12, "MINE SHOP", Some((159, [63, -5], [0, 1]))),
    (50, "OLD HOUSE", Some((156, [138, 70], [0, 1]))),
    (21, "SCHOLAR", Some((156, [263, 175], [0, 1]))),
    (17, "MINE CHAPEL", Some((84, [125, 113], [0, 1]))),
    (18, "VILLAGE SHOP", Some((20, [450, 313], [0, 1]))),
    (22, "HOUSE", Some((156, [13, 50], [0, 1]))),
    (14, "STABLE", Some((24, [495, 175], [-1, 0]))),
    (27, "WAREHOUSE", None),
    (7, "WEST ROAD", None),
    (29, "EAST ROAD", None),
    (1, "MOUNTAIN ROAD", None),
    (47, "CROSSROADS", None),
    (9, "CASTLE", None),
    (25, "PASS", None),
    (3, "HIDDEN VILLAGE", None),
    (24, "MINE", None),
    (34, "SHRINE ROAD", None),
];
/// Those that only lead on.
const MORE: [Land; 3] = [(BARRIER, "BARRIER", None), (39, "RUINED SHIP", None), (20, "OLD MINE", None)];
pub fn land(room: u8) -> Option<&'static Land> {
    LANDS.iter().chain(&MORE).find(|l| l.0 == room)
}
pub fn villager(room: u8) -> Option<Villager> {
    let (slot, at, face) = land(room)?.2?;
    Some(Villager { slot, at: at.map(|v| v * TILE / 100), face })
}
/// Whether who lives there trades.
pub fn trades(place: Place) -> bool {
    matches!(place, Place::Store | Place::Land(12 | 18))
}
/// Whether who lives there remembers the quest.
pub fn remembers(place: Place) -> bool {
    matches!(place, Place::Temple | Place::Land(17))
}

impl Quest {
    pub fn won(&self, dungeon: usize) -> bool {
        self.pack.keys & 1 << dungeon != 0
    }
    pub fn holds(&self, relic: u8) -> bool {
        self.pack.relics & 1 << (relic - FIRST) != 0
    }
    fn did(&self, what: u8) -> bool {
        self.story.done & what != 0
    }
    /// A quest of before the world had its roads: what the hero must have done to come so far.
    pub(super) fn begin(&mut self) {
        if std::mem::replace(&mut self.story.begun, true) {
            return;
        }
        let next = self.dungeon.min(DUNGEONS.len());
        self.pack.keys |= ((1u16 << next) - 1) as u8;
        let mut held: Vec<u8> = (0..next).filter_map(rock).map(|r| r.0).collect();
        if next > 1 {
            held.push(ROYAL);
            self.story.done |= RUINS | SEAL;
        }
        if next > 2 {
            self.story.done |= PASS;
        }
        if next > 3 {
            held.push(MINE_KEY);
            self.story.done |= KEY | MINE;
        }
        if next > 4 {
            held.push(MINE_KEY_2);
            self.story.done |= MINE_2;
        }
        if next > 6 || self.dungeon == 6 && self.place == Place::Dungeon {
            self.story.done |= MELTED;
        }
        self.pack.relics |= held.iter().map(|r| 1 << (r - FIRST)).sum::<u8>();
    }
    /// Through a door.
    pub fn travel(&mut self, way: Way) {
        if self.place == Place::Dungeon && self.boss() {
            self.pack.keys |= 1 << self.dungeon;
        }
        let keep = self.face;
        if (self.place, way.place) == (Place::Land(BARRIER), Place::Town) {
            self.movie = Some(movie::SEAL);
        }
        self.visit(way.place);
        if way.place == Place::Dungeon {
            // (the shops have other things after it, 0x800958dc)
            self.pack.stocked = 0;
            (self.dungeon, self.floor, self.phase) = (way.dungeon, way.floor, 0);
            self.reset();
            if way.dungeon == 7 {
                // (0x800970a0)
                self.experience = 0;
                (self.pack.levels, self.pack.xp) = ([1; 8], [0; 8]);
            }
            self.place_relics();
        }
        (self.pos, self.height) = (way.at, way.height + ground::RADIUS);
        self.face = way.face().unwrap_or(keep);
    }
    /// Another hero of the party went on, and this one goes along.
    pub fn follow(&mut self, other: &Self) {
        self.visit(other.place);
        (self.dungeon, self.floor, self.phase, self.seed) = (other.dungeon, other.floor, other.phase, other.seed);
        (self.entry, self.drop, self.cell, self.pending) = (other.entry, other.drop, other.cell, other.pending);
        (self.pos, self.height, self.face) = (other.pos, other.height, other.face);
        // (elsewhere each finds what they put down themselves)
        if self.place == Place::Dungeon {
            self.litter.clone_from(&other.litter);
        }
        self.share(other);
    }
    /// What a party has in common.
    pub fn share(&mut self, other: &Self) {
        self.defeated = other.defeated;
        self.story = other.story;
        self.pack.keys |= other.pack.keys;
        self.pack.relics |= other.pack.relics;
        self.litter.retain(|(item, _)| !RELICS.contains(&item.id()) || other.litter.iter().any(|(o, _)| o == item));
        for thing in &other.litter {
            if RELICS.contains(&thing.0.id()) && !self.litter.contains(thing) {
                self.litter.push(*thing);
            }
        }
    }
    /// Where the things of this map are kept while the hero is away (0x8001b5e8).
    fn keeps(&self) -> Option<usize> {
        match self.place {
            Place::Town => Some(0),
            Place::Land(27) => Some(1),
            _ => None,
        }
    }
    /// To another map. On most of them nothing stays where it was put.
    pub(super) fn leave(&mut self, to: Place) {
        let mut left = std::mem::take(&mut self.litter);
        if trades(self.place) {
            self.pack.shop = left.iter().map(|l| l.0).filter(|i| i.unpaid()).take(SHELF).collect();
            self.pack.give_back();
        }
        if let Some(i) = self.keeps() {
            left.retain(|(item, at)| self.story.gifted || (item.id(), *at) != (GIFT, GIFT_AT));
            self.kept[i] = left;
        }
        self.place = to;
        if let Some(i) = self.keeps() {
            self.litter = std::mem::take(&mut self.kept[i]);
        }
        if let Some(room) = to.room().filter(|_| trades(to)).map(|r| r as u8)
            && self.pack.stocked != room
        {
            self.pack.restock();
            self.pack.stocked = room;
        }
        self.lay_out();
    }
    /// The things of a shop lie on its floor.
    pub fn lay_out(&mut self) {
        let shelf = self.place.room().filter(|_| trades(self.place)).and_then(|room| SHELVES.iter().find(|s| usize::from(s.0) == room));
        let Some(&(_, [x, z], step)) = shelf else { return };
        for (i, item) in (0..).zip(std::mem::take(&mut self.pack.shop)) {
            self.litter.push((item.owned(true), [x + i / 2 * step, z + i % 2 * step]));
        }
    }
    /// What the shop would pay for the things that the hero laid on its floor (0x80094db4).
    pub fn offer(&self) -> u32 {
        self.litter.iter().filter(|l| trades(self.place) && !l.0.unpaid()).map(|l| l.0.worth()).sum()
    }
    /// They are the shop's then.
    pub fn sell(&mut self) {
        self.pack.earn(self.offer());
        for (item, _) in self.litter.iter_mut().filter(|l| l.0.worth() > 0) {
            *item = item.owned(true);
        }
        self.pack.said.hear(board::DONE);
    }
    /// Whether the floor has room for one more thing.
    pub fn roomy(&self) -> bool {
        self.litter.len() < LITTER
    }
    /// Put something of the bag on the floor.
    pub fn put_down(&mut self, i: usize) -> bool {
        if i >= self.pack.bag.len() || !self.roomy() {
            self.pack.said.hear(board::REFUSED);
            return false;
        }
        let item = self.pack.bag.remove(i);
        self.litter.push((item, self.pos));
        self.pack.said.hear(board::HAND);
        true
    }
    /// The hero is drawn to the middle of the barrier.
    pub fn sink_in(&mut self) {
        (0..2).for_each(|i| self.pos[i] -= (self.pos[i] - HOME.0[i]) / 4);
    }
    /// Whether the hero is so near the middle of the barrier.
    pub(super) fn on_barrier(&self, near: i32) -> bool {
        self.place == Place::Land(BARRIER) && (0..2).all(|i| (self.pos[i] - HOME.0[i]).abs() < near)
    }
    /// What lies about from the start (0x8009ce18, 0x8009cfbc).
    pub(super) fn place_relics(&mut self) {
        let mut lay = |item, at| self.litter.push((Item::new(item), at));
        if self.place == Place::Town && !self.story.gifted {
            lay(GIFT, GIFT_AT);
        }
        if self.place == Place::Dungeon && (self.dungeon, self.floor) == (4, 1) && self.pack.relics & 1 << (MINE_KEY_2 - FIRST) == 0 {
            lay(MINE_KEY_2, [13 * TILE, 6 * TILE]);
        }
    }
    /// The last opponent of a dungeon leaves a rock.
    pub(super) fn leave_rock(&mut self) {
        if let Some((relic, at)) = rock(self.dungeon)
            && !self.holds(relic)
        {
            // (0x80096b60 shows none)
            self.movie = (relic != 116).then_some(movie::ROCK);
            self.litter.push((Item::new(relic), at));
        }
    }
    /// Whether a door lets the hero through now (0x8008f174).
    pub fn gate(&mut self, way: &Way) -> Gate {
        let blocked = |name: &str| Gate::Shut(Words::Text(format!("{name}\nis blocked by a\ngreat power.")));
        let enter = |d: usize| Gate::Ask(format!("Enter the\n{}?", NAMES[d]));
        // Each shows what it needs once, and stays open.
        let open = |quest: &mut Self, done: u8, needs: &[u8], says: [&'static str; 2]| {
            if quest.did(done) {
                return Gate::Open("");
            }
            if !needs.iter().all(|&r| quest.holds(r)) {
                return Gate::Shut(Words::Text(says[0].into()));
            }
            quest.story.done |= done;
            Gate::Open(says[1])
        };
        let to = way.place;
        if self.pack.owes() > 0 {
            // (0x8009fc7c: the door stays shut)
            return Gate::Shut(Words::None);
        }
        match (self.place, to) {
            // (the king does not ask, 0x80096fb8)
            (Place::Dungeon, _) if self.boss() && self.dungeon == 6 => Gate::Open(""),
            (Place::Land(BARRIER), _) => Gate::Ask("Use\nBarrier?".into()),
            (Place::Dungeon, _) if self.boss() => match rock(self.dungeon) {
                Some((relic, _)) if !self.holds(relic) => Gate::Shut(Words::None),
                _ => Gate::Ask(format!("Leave the\n{}?", NAMES[self.dungeon])),
            },
            (Place::Land(20), Place::Dungeon) if way.dungeon == 5 => open(self, MINE_2, &[MINE_KEY_2], ["Locked", "Unlocked"]),
            (_, Place::Dungeon) => match way.dungeon {
                // (from the second mine on the first is shut)
                d @ (0 | 6) if self.won(d) => blocked(NAMES[d]),
                1 if self.won(1) || !self.did(RUINS) => blocked(NAMES[1]),
                3 if self.won(5) => blocked(NAMES[3]),
                7 if !self.won(6) => Gate::Shut(Words::None),
                d @ (0 | 1 | 3 | 6 | 7) => enter(d),
                _ => Gate::Open(""),
            },
            (Place::Land(45), _) if self.did(SEAL) && !self.holds(ROYAL) => Gate::Shut(Words::Message(48, 16)),
            (Place::Land(32), _) if self.did(KEY) && !self.holds(MINE_KEY) => Gate::Shut(Words::Message(35, 16)),
            (Place::Land(29), Place::Land(1)) if !self.did(PASS) => Gate::Shut(Words::None),
            (Place::Land(25), Place::Land(24)) => open(self, MINE, &[MINE_KEY], ["Locked", "Unlocked"]),
            (Place::Land(47), Place::Land(9)) => open(self, MELTED, &[110, 114, 115, 116, 117], ["Sealed", "The seal has melted!"]),
            _ => Gate::Open(""),
        }
    }
    /// What those say who live outside of Tagaro, by group and numbers on the disc (0x80095e24, 0x80096d10, 0x80096330,
    /// 0x800968dc, 0x80096948, 0x800965fc, 0x80096748).
    pub(super) fn say_abroad(&mut self, room: u8) -> (usize, Vec<usize>) {
        let group = usize::from(room) + 3;
        let Some(who) = LANDS.iter().position(|l| l.0 == room) else { return (group, Vec::new()) };
        let (ruins, ship, mines, castle) = (self.won(1), self.won(2), self.won(5), self.won(6));
        let met = self.story.talks.get(who).copied().unwrap_or(0);
        let mut said: Vec<usize> = Vec::new();
        let mut add = |lines: std::ops::Range<usize>| said.extend(lines);
        let mut next = met;
        match room {
            45 => {
                if met == 0 {
                    add(0..2);
                    next = 1;
                }
                if !ruins {
                    if next == 1 {
                        add(2..3);
                    }
                    if !self.won(0) {
                        add(if next == 1 { 3..4 } else { 4..5 });
                        next = 2;
                    } else {
                        if next == 1 {
                            add(5..6);
                        }
                        if next >= 3 {
                            add(8..9);
                        } else if self.holds(110) {
                            add(6..8);
                            self.story.done |= RUINS;
                            next = 3;
                        }
                    }
                } else if !ship {
                    if self.did(SEAL) {
                        add(14..16);
                    } else {
                        add(9..14);
                        self.story.done |= SEAL;
                        self.litter.push((Item::new(ROYAL), [10036, 11264]));
                    }
                } else if castle {
                    add(29..36);
                } else if mines {
                    add(if next < 5 { 20..28 } else { 28..29 });
                    next = 5;
                } else {
                    if next < 4 {
                        add(17..19);
                        next = 4;
                    }
                    add(19..20);
                }
            }
            31 => {
                if self.did(PASS) {
                    add(7..8);
                } else if self.holds(ROYAL) {
                    let hello = usize::from(met != 0);
                    add(hello..hello + 1);
                    add(2..7);
                    self.story.done |= PASS;
                } else {
                    add(0..1);
                    next = 1;
                }
            }
            32 => {
                if met == 0 {
                    add(0..9);
                    next = 1;
                }
                if !ship {
                    add(9..10);
                } else if !self.did(KEY) {
                    if met != 0 {
                        add(10..11);
                    }
                    add(11..12);
                    self.story.done |= KEY;
                    self.litter.push((Item::new(MINE_KEY), [15872, 12800]));
                    next = 3;
                } else {
                    if next < 4 {
                        add(12..15);
                        next = 4;
                    }
                    add(15..16);
                }
            }
            6 if mines => add(7..8),
            6 => {
                if met == 0 {
                    add(0..6);
                }
                add(6..7);
                next = 1;
            }
            12 => {
                let found = self.holds(MINE_KEY_2);
                match met {
                    0 => {
                        add(0..4);
                        add(if found { 9..10 } else { 4..5 });
                        next = if found { 2 } else { 1 };
                    }
                    1 if found => {
                        add(6..8);
                        next = 2;
                    }
                    _ => add(if found { 8..9 } else { 5..6 }),
                }
            }
            50 => {
                let news = [(ship, 3), (mines, 4), (castle, 5)].into_iter().filter(|n| n.0).map(|n| n.1).max().unwrap_or(2);
                if met >= news {
                    add(if met == 5 { 29..30 } else { 9..11 });
                } else {
                    add(if met == 0 { 0..2 } else { 11..12 });
                    for (n, lines) in [(2, 2..9), (3, 12..17), (4, 17..22), (5, 22..29)] {
                        if (met + 1..=news).contains(&n) {
                            add(lines);
                        }
                    }
                    if news == 5 {
                        add(29..30);
                    }
                    next = news;
                }
            }
            21 => {
                let news = [(ship, 3), (mines, 4), (castle, 5)].into_iter().filter(|n| n.0).map(|n| n.1).max().unwrap_or(1);
                next = match (news, met) {
                    (1, _) | (_, 0) => {
                        add(0..3);
                        1
                    }
                    (_, 1) => {
                        add(3..6);
                        2
                    }
                    _ => {
                        if met < 3 || news == 3 {
                            add(6..7);
                        }
                        match news {
                            3 => {
                                add(7..8);
                                3
                            }
                            _ => {
                                if met < 4 {
                                    add(8..11);
                                }
                                if met < 4 || news == 4 {
                                    add(11..13);
                                }
                                if news == 5 {
                                    add(13..16);
                                }
                                news
                            }
                        }
                    }
                };
            }
            18 | 22 => add(0..2),
            _ => {}
        }
        if let Some(talk) = self.story.talks.get_mut(who) {
            *talk = next;
        }
        (group, said)
    }
}
impl Event {
    pub fn travels(self) -> Option<Way> {
        if let Self::Travel(way) = self {
            Some(way)
        } else {
            None
        }
    }
}
