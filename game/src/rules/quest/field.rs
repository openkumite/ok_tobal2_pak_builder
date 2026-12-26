//! Runtime Quest positions are saved in PS1 motion units. Rebuild the
//! terrain from the pack when entering a room or loading a save.
use super::items::Item;
use super::{
    board,
    eye::Stand,
    ground::{self, Gates, Ground},
    items,
    light::Light,
    maze::{self, Maze, SHAFT},
    walker::{self, Around, Walker, WAYS},
    world::{self, Way},
    Quest,
};
use anyhow::{ensure, Context, Result};
use ok_tobal2_converter::{
    quest::{self, records, Floor, Rule, Scene, Tile, TILE},
    rules::{Gait, Level, Thing},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeSet, VecDeque},
    path::Path,
};
pub type Point = [i32; 2];
/// How high above a floor one who falls to it begins (0x8009f3a4).
const DROP: i32 = 4096;
/// How far the hero reaches for something on the floor.
const REACH: i64 = 1025;
/// The map of each dungeon and the tile where its door leads to (0x800d7758).
const MAPS: [(usize, Point); 8] = [
    (33, [5, 11]),
    (30, [5, 13]),
    (38, [1, 13]),
    (23, [9, 9]),
    // (between the mines)
    (35, [13, 13]),
    (19, [13, 13]),
    (28, [13, 13]),
    (10, [5, 13]),
];
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Place {
    Palace,
    Inn,
    Town,
    Store,
    Temple,
    #[default]
    Dungeon,
    /// Of the inn, whose rooms are `Inn`.
    Lobby,
    Elder,
    /// Another map between the dungeons, by its number on the disc.
    Land(u8),
}
/// Someone who lives in a village and stays where they are.
#[derive(Clone, Copy, Debug)]
pub struct Villager {
    pub slot: usize,
    pub at: Point,
    /// Where they look.
    pub face: Point,
}
/// How far to the side of the middle of a door one still walks into it.
const DOORWAY: i32 = 1000;
/// And how far before it a wall stops the hero, who is in it from here on.
const BEFORE: i32 = 2300;
const INSIDE: i32 = 1000;
/// How near the middle of the barrier one is asked, and how far one goes before it asks again (0x8009fa7c).
const BARRIER: [i32; 2] = [716, 921];
/// How far one falls between two looks at the walls.
const FALL: i32 = 128;
/// How near the hero gets to a villager.
const BODY: i64 = 900;
/// A point of the disc in hundredths of a tile.
fn spot(at: Point) -> Point {
    at.map(|v| v * TILE / 100)
}
impl Place {
    /// Who is there (0x8009cb54, 0x8009f180).
    pub fn villager(self) -> Option<Villager> {
        let (slot, at, face) = match self {
            Self::Lobby => (160, [712, 250], [1, 0]),
            Self::Store => (20, [188, 112], [1, 0]),
            Self::Temple => (84, [650, 475], [0, 1]),
            Self::Elder => (162, [200, 250], [1, 0]),
            Self::Land(room) => return world::villager(room),
            _ => return None,
        };
        Some(Villager { slot, at: spot(at), face })
    }
    /// The map of a place that has only one.
    pub fn room(self) -> Option<usize> {
        Some(match self {
            Self::Palace => 9,
            Self::Inn | Self::Lobby => 13,
            Self::Town => 26,
            Self::Store => 11,
            Self::Temple => 16,
            Self::Elder => 42,
            Self::Land(room) if world::land(room).is_some() => room.into(),
            _ => return None,
        })
    }
    /// Under the sky, or as wide.
    pub fn wide(self) -> bool {
        matches!(self, Self::Town | Self::Land(1 | 3 | 7 | 9 | 20 | 24 | 25 | 29 | 34 | 39 | 47))
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Palace => "PALACE",
            Self::Inn => "ROOM",
            Self::Lobby => "INN",
            Self::Elder => "ELDER",
            Self::Town => "TAGARO",
            Self::Store => "SHOP",
            Self::Temple => "TEMPLE",
            Self::Dungeon => "DUNGEON",
            Self::Land(room) => world::land(room).map_or("", |l| l.1),
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    Travel(Way),
    Talk,
    Shop,
    Stairs,
    Encounter(usize),
}
impl Event {
    pub fn label(self) -> &'static str {
        match self {
            Self::Travel(way) => way.name(),
            Self::Talk => "TALK",
            Self::Shop => "TALK",
            Self::Stairs => "DESCEND",
            Self::Encounter(_) => "FIGHT",
        }
    }
}
#[derive(Clone, Copy, Debug)]
pub struct Site {
    pub at: Point,
    pub event: Event,
    /// How many opponents of the floor have to be beaten before it is there.
    pub after: usize,
    /// Of an opponent.
    pub walker: Option<Walker>,
    /// Of the ground there.
    pub height: i32,
    /// A way over the open edge of the map.
    wide: bool,
    /// It was there already.
    came: bool,
    /// What the rules of the map call an opponent, and the area that it fights in.
    number: u8,
    area: Option<u8>,
}
impl Site {
    fn new(at: Point, event: Event) -> Self {
        Self { at, event, after: 0, walker: None, height: 0, wide: false, came: false, number: 0, area: None }
    }
}
#[derive(Debug, Default)]
pub struct Field {
    /// Which floor of which visit it is.
    of: (Place, usize, u8, u32),
    /// Where the camera stands.
    pub stand: Stand,
    /// Its rooms are made anew, and an opponent begins the fight as soon as the hero is in its room.
    made: bool,
    dice: u32,
    pub room: usize,
    pub width: usize,
    /// The tiles as the disc has them, 17 bytes each.
    pub cells: Vec<u8>,
    pub spawn: Point,
    pub sites: Vec<Site>,
    /// Whether there is a map of it in the corner of the picture.
    charted: bool,
    /// The tiles that are on this map, a bit each.
    seen: Vec<u64>,
    walkable: BTreeSet<Point>,
    walls: BTreeSet<Edge>,
    ground: Ground,
    pub villager: Option<Villager>,
    /// One can jump down from what is high.
    ledges: bool,
    pub swings: Vec<Swing>,
    /// The flames of the map.
    pub lights: Vec<Light>,
    /// What shuts the gates of a map that is not made anew.
    rules: Vec<((Point, u8), Rule)>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Open,
    Wall,
    Door,
}
/// A tile on the map in the corner.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Plot {
    pub at: Point,
    pub shaft: bool,
    /// At -z, -x, +z and +x.
    pub sides: [Side; 4],
}
/// Two neighbouring tiles, the lower one first.
type Edge = [Point; 2];
fn edge(a: Point, b: Point) -> Edge {
    [a.min(b), a.max(b)]
}
/// The walls of a floor. One tile may have a wall towards another that has none back.
fn walls(floor: &Floor<'_>) -> BTreeSet<Edge> {
    let of = |tile: Tile| {
        let [x, y] = [tile.x as i32, tile.y as i32];
        let next = [[x, y - 1], [x - 1, y], [x, y + 1], [x + 1, y]];
        tile.walls.into_iter().zip(next).filter(|(wall, _)| *wall != 0).map(move |(_, next)| edge([x, y], next))
    };
    floor.tiles().flat_map(of).collect()
}
fn center([x, y]: Point) -> Point {
    [x * TILE, y * TILE]
}
pub fn distance(a: Point, b: Point) -> i64 {
    let x = i64::from(a[0]) - i64::from(b[0]);
    let y = i64::from(a[1]) - i64::from(b[1]);
    x * x + y * y
}
fn component(tiles: &BTreeSet<Point>, walls: &BTreeSet<Edge>, start: Point) -> Vec<Point> {
    let mut seen = BTreeSet::from([start]);
    let mut todo = VecDeque::from([start]);
    let mut order = Vec::new();
    while let Some(p @ [x, z]) = todo.pop_front() {
        order.push(p);
        for next in [[x + 1, z], [x - 1, z], [x, z + 1], [x, z - 1]] {
            if tiles.contains(&next) && !walls.contains(&edge(p, next)) && seen.insert(next) {
                todo.push_back(next);
            }
        }
    }
    order
}
/// Where one can stand at a point of the map or near it. The point of a door is behind the edge of the tiles.
fn near(field: &Field, at: Point) -> Result<Point> {
    let step = TILE / 8;
    let around = (-8..=8).flat_map(|x| (-8..=8).map(move |z| [at[0] + x * step, at[1] + z * step]));
    let places = around.filter_map(|p| field.settle(p, 0)).map(|(p, _)| p);
    places.min_by_key(|&p| distance(p, at)).with_context(|| format!("No room at {at:?} of Quest room {}", field.room))
}
/// Which tiles of the disc a place has.
struct Plan {
    room: usize,
    layer: usize,
    /// Its floor is made of the rooms of the layer.
    level: Option<&'static Level>,
    /// Where the hero begins, if not where the map says.
    entry: Option<Point>,
}
impl Field {
    pub fn load(root: &Path, q: &Quest) -> Result<Self> {
        let plan = q.plan();
        let room = plan.room;
        let [_, geometry, file] = records(room).context("Invalid Quest room")?;
        let read = |file| kumite_fs::read(&root.join(format!("raw/{file:04}.bin"))).context("Convert your disc again for Quest maps");
        let raw = read(file)?;
        let scene = Scene::read(&raw)?;
        let source = scene.floors.get(plan.layer).with_context(|| format!("No floor {} in Quest room {room}", plan.layer))?;
        let maze = match plan.level {
            Some(level) => Some(Maze::new(source, level, q.entry, q.beaten(), q.seed)?),
            None => None,
        };
        let (cells, things) = maze.map_or_else(|| (source.cells.to_vec(), Vec::new()), |m| (m.cells, m.things));
        let floor = Floor { width: source.width, height: source.height, entry: source.entry, cells: &cells, events: source.events };
        let entry = match plan.entry {
            Some(tile) => tile,
            None => floor.entry.map(|v| v as i32),
        };
        let ground = Ground::new(&read(geometry)?, &scene, &floor)?;
        let tiles: BTreeSet<Point> = floor.tiles().map(|t| [t.x as i32, t.y as i32]).collect();
        let walls = walls(&floor);
        let events = floor.events();
        let order = match q.place {
            // (its parts are joined by slopes and passages)
            Place::Land(_) => tiles.iter().copied().collect(),
            Place::Dungeon if q.dungeon == 4 => tiles.iter().copied().collect(),
            _ => component(&tiles, &walls, entry),
        };
        let shaft = floor.tiles().find(|t| t.floor == SHAFT).map(|t| [t.x as i32, t.y as i32]).filter(|t| order.contains(t));
        let of = (q.place, q.dungeon, q.floor, q.seed);
        let made = plan.level.is_some();
        let (mut rules, mut areas) = (Vec::new(), Vec::new());
        for rule in floor.rules().into_iter().filter(|_| !made) {
            match rule {
                Rule::Fight { opponent, area } => areas.push((area, opponent)),
                Rule::WithArea { gate, .. } | Rule::WithOpponent { gate, .. } => rules.extend(floor.gate(gate).map(|(tile, side)| ((tile.map(|v| v as i32), side), rule))),
            }
        }
        let mut field = Self {
            of,
            stand: Stand::of(&scene),
            made,
            dice: q.seed | 1,
            room,
            width: floor.width,
            charted: scene.header.get(72).is_some_and(|&n| n == 1),
            seen: vec![0; floor.height],
            spawn: [0; 2],
            sites: Vec::new(),
            walkable: order.iter().copied().collect(),
            walls,
            ground,
            cells,
            villager: q.place.villager(),
            ledges: matches!(q.place, Place::Land(_)),
            swings: Vec::new(),
            lights: Vec::new(),
            rules,
        };
        if !made {
            let lights = events.iter().filter_map(|event| match *event {
                quest::Event::Light { at, height, size, sprite } => Some(Light { at, height, size, sprite }),
                _ => None,
            });
            field.lights = lights.collect();
            let swings = events.iter().filter_map(|event| match *event {
                quest::Event::Swing { at, height, turn } => Some(Swing::new(at, height, turn)),
                _ => None,
            });
            field.swings = swings.collect();
        }
        let beside = |tile| field.beside(tile).with_context(|| format!("No room on {tile:?} of Quest room {room}"));
        let mut sites = Vec::new();
        let mut spawn = match q.place {
            Place::Land(_) => world::arrival(room).with_context(|| format!("No way to Quest room {room}"))?.at,
            _ => beside(entry)?,
        };
        let mut add = |at, event, number| sites.push(Site { number, ..Site::new(at, event) });
        match q.place {
            Place::Palace => {
                spawn = center([4, 5]);
                add(spawn, Event::Talk, 0);
            }
            Place::Inn => {
                spawn = [8 * TILE - 680, 10 * TILE - 220];
            }
            Place::Lobby => spawn = spot([793, 188]),
            Place::Town => spawn = center([14, 10]),
            Place::Temple => {
                spawn = spot([650, 700]);
            }
            Place::Store => spawn = spot([210, 100]),
            Place::Elder => spawn = spot([275, 200]),
            Place::Land(_) => {}
            Place::Dungeon => {
                for event in &events {
                    if let quest::Event::Opponent { slot: Some(slot), at, number } = *event
                        && !q.boss()
                    {
                        add(near(&field, at)?, Event::Encounter(slot.into()), number);
                    }
                }
                if q.boss() {
                    // Two of the last opponents are not on the maps by their own number.
                    let who = q.boss_slot();
                    let place = |wanted: Option<usize>| {
                        events.iter().rev().find_map(|event| match *event {
                            quest::Event::Opponent { slot, at, number } if wanted.is_none() || slot.map(usize::from) == wanted => Some((at, number)),
                            _ => None,
                        })
                    };
                    let (at, number) = place(Some(who)).or_else(|| place(None)).with_context(|| format!("No place for the last opponent in {room}"))?;
                    add(near(&field, at)?, Event::Encounter(who), number);
                } else if plan.level.is_none() && q.dungeon != 4 {
                    // (the one that leads to the king of the castle is made of another piece)
                    let pit = shaft.map(center).or_else(|| order.iter().map(|&t| center(t)).find(|&p| field.ground.shaft(p)));
                    add(pit.with_context(|| format!("No way down in Quest room {room}"))?, Event::Stairs, 0);
                }
                for placed in things {
                    let site = match placed.thing {
                        Thing::Opponent(slot, gait) => {
                            let at = beside(placed.tile)?;
                            let speed = items::enemy(slot.into()).map_or(128, |e| e.speed);
                            Site { after: placed.after, walker: Some(Walker::new(gait, speed, at)), ..Site::new(at, Event::Encounter(slot.into())) }
                        }
                        _ => Site { after: placed.after, ..Site::new(center(placed.tile), Event::Stairs) },
                    };
                    sites.push(site);
                }
            }
        }
        if let Some(v) = field.villager {
            // (the animal in the stable has nothing to say)
            if q.place != Place::Land(14) {
                sites.push(Site::new(v.at, if world::trades(q.place) { Event::Shop } else { Event::Talk }));
            }
        }
        for site in &mut sites {
            site.height = field.height(site.at);
        }
        // Of a dungeon only the small mine and the rooms of the last opponents have doors.
        if q.place != Place::Palace && (q.place != Place::Dungeon || q.dungeon == 4 || q.boss()) {
            let part = |p: Point| q.place != Place::Lobby && q.place != Place::Inn || (p[1] > 6 * TILE) == (q.place == Place::Inn);
            for (at, height, wide, way) in world::doors(room, plan.layer, &events).into_iter().filter(|d| part(d.0)) {
                sites.push(Site { height, wide, after: usize::from(q.boss()), ..Site::new(at, Event::Travel(way)) });
            }
        }
        for site in sites.iter_mut().filter(|s| matches!(s.event, Event::Encounter(_)) && s.walker.is_none()) {
            site.walker = Some(Walker::new(Gait::Stands, 0, site.at));
        }
        for (area, number) in areas {
            sites.iter_mut().filter(|s| s.number == number).for_each(|s| s.area = Some(area));
        }
        field.sites = sites;
        for i in 0..field.sites.len() {
            field.sites[i].came = field.open(q, i);
        }
        field.rule(q, None);
        field.ground.gates.settle();
        field.spawn = field.settle(spawn, 0).with_context(|| format!("No room for the hero in {room} at {spawn:?}"))?.0;
        ensure!(field.sites.iter().all(|s| matches!(s.event, Event::Stairs | Event::Travel(_)) || field.valid(s.at)), "Invalid Quest placement {room}");
        Ok(field)
    }
    /// Where the hero can stand next to the middle of a tile: it may be a shaft or behind a cut corner.
    fn beside(&self, tile: Point) -> Option<Point> {
        let step = TILE / 8;
        let mut near: Vec<_> = (-8..=8).flat_map(|x| (-8..=8).map(move |z| [x * step, z * step])).collect();
        near.sort_by_key(|&p| distance(p, [0; 2]));
        let [x, z] = center(tile);
        near.into_iter().find_map(|d| {
            let (at, _) = self.settle([x + d[0], z + d[1]], 0)?;
            let there = at.map(|v| (v + TILE / 2) / TILE);
            let open = there == tile || (there[0] == tile[0] || there[1] == tile[1]) && !self.walls.contains(&edge(tile, there));
            open.then_some(at)
        })
    }
    pub fn valid(&self, [x, z]: Point) -> bool {
        let tile = |dx, dz| walker::tile([x.saturating_add(dx), z.saturating_add(dz)]);
        let corners = [tile(-420, -420), tile(420, -420), tile(420, 420), tile(-420, 420)];
        // (of two tiles that the corners are in, a wall may be between)
        corners.iter().all(|p| self.walkable.contains(p)) && (0..4).all(|i| !self.walls.contains(&edge(corners[i], corners[(i + 1) % 4])))
    }
    /// Away from all walls. The original pushes anew in every frame: off round rocks it takes a few,
    /// and between two walls that push to each other there is no place.
    fn apart(&self, mut p: Point, y: i32) -> Option<Point> {
        for _ in 0..12 {
            let next = self.ground.free(p, y);
            if distance(p, next) <= 16 {
                return Some(next).filter(|p| self.valid(*p));
            }
            p = next;
        }
        None
    }
    /// Where a hero who wants to be at a point is, and how high. None where there is no place.
    pub fn settle(&self, p: Point, y: i32) -> Option<(Point, i32)> {
        let mut free = self.apart(p, y)?;
        for swing in &self.swings {
            free = swing.stops(free, y);
        }
        // (the original drops the hero into a shaft to change the floor, 0x8009f234; ours asks for the key at its rim)
        let height = self.ground.height(free, y)?;
        if height >= y - ground::RADIUS {
            return Some((free, height));
        }
        self.ledges.then(|| self.fall(free, y)).flatten()
    }
    /// The same for one who is so high in the air: whatever is under him is all right, a hole of a dungeon too, where he
    /// keeps the height of its rim.
    fn passes(&self, p: Point, y: i32, up: i32) -> Option<(Point, i32)> {
        let mut free = self.apart(p, y + up)?;
        for swing in &self.swings {
            free = swing.stops(free, y);
        }
        let height = self.ground.height(free, y + up)?;
        let reaches = height <= y + up + ground::RADIUS;
        match height >= y - ground::RADIUS || self.ledges {
            true => reaches.then_some((free, height)),
            false => self.ground.shaft(free).then_some((free, y)),
        }
    }
    /// Whether one who looks there can climb up before him (0x8009ef74): there has to be room for him over the ledge.
    pub fn ledge(&self, p: Point, y: i32, face: [f32; 2]) -> bool {
        let to = [0, 1].map(|i| p[i] + (face[i] * LEDGE.0 as f32).round() as i32);
        let top = y + *LEDGE.1.end();
        let height = self.ground.height(to, top);
        height.is_some_and(|h| LEDGE.1.contains(&(h - y))) && self.ground.free(to, top) == to && self.valid(to)
    }
    /// Down from a ledge. What is steep pushes the hero away on the way.
    fn fall(&self, mut p: Point, mut y: i32) -> Option<(Point, i32)> {
        for _ in 0..200 {
            p = self.ground.free(p, y);
            let height = self.ground.height(p, y)?;
            if height >= y - FALL {
                let rest = self.apart(p, height)?;
                return Some((rest, self.ground.height(rest, height)?));
            }
            y -= FALL;
        }
        None
    }
    /// Where one who comes out of a door at a point stands. The disc says from how high they come down.
    pub fn land(&self, p: Point, y: i32) -> Option<(Point, i32)> {
        (0..24).find_map(|n| self.settle(p, y - n * ground::RADIUS))
    }
    /// How high the ground is at a point, for one who comes from below. Over a shaft it is its rim.
    pub fn height(&self, p: Point) -> i32 {
        if self.ground.shaft(p) {
            0
        } else {
            self.ground.height(p, 0).unwrap_or(0)
        }
    }
    /// Whether a villager stands in the way of a step. One who is too near may still go away.
    fn blocks(&self, from: Point, to: Point) -> bool {
        self.villager.is_some_and(|v| distance(v.at, to) < (BODY * BODY).min(distance(v.at, from)))
    }
    /// Whether one who steps to a point falls down the hole of the floor (0x8009f234).
    fn falls(&self, p: Point, y: i32) -> bool {
        let p = self.ground.free(p, y);
        self.walkable.contains(&p.map(|v| (v + TILE / 2) / TILE)) && self.ground.shaft(p)
    }
    /// The gates of the room that a tile is in, or of a tile between two rooms: where one could leave it
    /// (0x8008bf1c, 0x8008c19c).
    fn ways_out(&self, tile: Point) -> Vec<(Point, u8)> {
        if !self.ground.has_gates() {
            return Vec::new();
        }
        let sides = if tile.iter().all(|v| v % 4 < 3) {
            let [x, y] = tile.map(|v| v / 4 * 4 + 1);
            WAYS.map(|[dx, dy]| [x + dx, y + dy])
        } else {
            [tile; 4]
        };
        let open = |&([x, y], side): &(Point, u8)| {
            let cell = (y as usize * self.width + x as usize) * 17;
            self.walkable.contains(&[x, y]) && self.cells.get(cell + 1 + usize::from(side)) == Some(&0)
        };
        sides.into_iter().zip(0..).filter(open).collect()
    }
    /// The room about a tile closes, on a floor that is made anew.
    fn shut(&mut self, at: Point) {
        let tile = walker::tile(at);
        let room = if tile.iter().all(|v| v % 4 < 3) { [tile.map(|v| v / 4 * 4), tile.map(|v| v / 4 * 4 + 2)] } else { [tile; 2] };
        for way in self.ways_out(tile) {
            self.ground.gates.set(way, true);
        }
        self.ground.gates.close((room[0][0]..=room[1][0]).flat_map(|x| (room[0][1]..=room[1][1]).map(move |y| [x, y])).collect());
    }
    /// Any other map says itself which of its gates are shut while an area is closed, or an opponent lives (0x800911c0).
    fn rule(&mut self, q: &Quest, closed: Option<u8>) {
        for &(way, rule) in &self.rules {
            let shut = match rule {
                Rule::WithArea { area, .. } => closed == Some(area),
                Rule::WithOpponent { opponent, .. } => self.sites.iter().enumerate().any(|(i, s)| s.number == opponent && self.open(q, i)),
                Rule::Fight { .. } => false,
            };
            self.ground.gates.set(way, shut);
        }
        let room = closed.map(|area| self.walkable.iter().copied().filter(|&t| self.area(t) == area).collect());
        self.ground.gates.close(room.unwrap_or_default());
    }
    /// The gates fall for a fight with the opponent of a site, which is at a point.
    pub fn begin(&mut self, q: &Quest, site: usize, at: Point) {
        if self.made {
            self.shut(at);
        } else {
            self.rule(q, self.sites.get(site).and_then(|s| s.area));
        }
    }
    /// Nobody fights, so those of the fight rise.
    pub fn end(&mut self, q: &Quest) {
        self.ground.gates.open();
        self.rule(q, None);
    }
    /// The number of the area that a tile belongs to.
    fn area(&self, [x, y]: Point) -> u8 {
        self.cells.get((y as usize * self.width + x as usize) * 17 + 15).map_or(0, |n| n & 63)
    }
    pub fn gates(&self) -> &Gates {
        &self.ground.gates
    }
    /// Where a fight is: about the middle of a tile between two rooms, so that both fit between the gates.
    pub fn stage(&self, at: Point) -> Point {
        let tile = walker::tile(at);
        let narrow = self.made && tile.iter().any(|v| v % 4 == 3);
        let to = if narrow { center(tile) } else { at };
        self.settle(to, 0).map_or(at, |s| s.0)
    }
    /// One tick of what moves by itself, and of the map, which gets the tiles about the hero (0x8006ae78).
    pub fn step(&mut self, hero: Point) {
        self.ground.gates.step();
        self.swings.iter_mut().for_each(Swing::step);
        let [x, y] = walker::tile(hero);
        for (row, seen) in (0..).zip(&mut self.seen) {
            if (row - y).abs() <= 1 {
                *seen |= (x - 1..=x + 1).filter(|n| (0..64).contains(n)).map(|n| 1 << n).sum::<u64>();
            }
        }
    }
    /// What another hero of a party has seen of this floor.
    pub fn learn(&mut self, other: &Self) {
        self.seen.iter_mut().zip(&other.seen).for_each(|(a, b)| *a |= b);
    }
    /// The whole floor comes on the map.
    pub fn reveal(&mut self) {
        self.seen.fill(!0);
    }
    /// The tiles of the map, if there is one.
    pub fn chart(&self) -> Option<Vec<Plot>> {
        let floor = Floor { width: self.width, height: self.seen.len(), entry: [0; 2], cells: &self.cells, events: &[] };
        let plot = |tile: Tile| {
            let at = [tile.x as i32, tile.y as i32];
            let door = |side: u8| self.cells[(tile.y * self.width + tile.x) * 17 + 6 + usize::from(side)] != 0 || self.ground.gates.has(at, side);
            let sides = [0, 1, 2, 3].map(|side| match tile.walls[usize::from(side)] {
                _ if door(side) => Side::Door,
                0 => Side::Open,
                _ => Side::Wall,
            });
            Plot { at, shaft: tile.floor == SHAFT, sides }
        };
        let seen = |tile: &Tile| tile.area != 0 && self.seen[tile.y] >> tile.x & 1 != 0;
        self.charted.then(|| floor.tiles().filter(seen).map(plot).collect())
    }
    /// The same floor after a fight: those who walk about are where they were, and others may come.
    pub fn go_on(&mut self, old: &Self, q: &Quest) {
        if self.of == old.of && self.sites.len() == old.sites.len() {
            self.sites.clone_from(&old.sites);
            self.dice = old.dice;
            self.ground.gates.clone_from(&old.ground.gates);
            self.seen.clone_from(&old.seen);
            self.arrive(q);
        }
    }
    /// How many opponents are near a tile. Each keeps the others two tiles away, or one on the side of -x and -z
    /// (0x8008be7c).
    fn near_to(tiles: &[Point], p: Point) -> usize {
        tiles.iter().filter(|t| (0..2).all(|i| (-1..=2).contains(&(p[i] - t[i])))).count()
    }
    /// The tiles of the opponents that are there.
    fn prowlers(&self, q: &Quest) -> Vec<Point> {
        self.sites.iter().enumerate().filter(|(i, s)| s.walker.is_some() && s.came && self.open(q, *i)).map(|(_, s)| walker::tile(s.at)).collect()
    }
    /// The middles of the rooms where someone still stands: nobody else turns to go there (0x8008bfb4).
    fn guarded(&self, q: &Quest) -> Vec<Point> {
        let stands = |s: &Site| self.made && s.walker.is_some_and(|w| !w.walks());
        self.sites.iter().enumerate().filter(|(i, s)| stands(s) && self.open(q, *i)).map(|(_, s)| walker::tile(s.at).map(|v| v.div_euclid(4) * 4 + 1)).collect()
    }
    /// Opponents whose time has come get a tile anywhere but in a guarded room, and near to no more than one of the
    /// others (0x800a9cc4, 0x800a9d44).
    fn arrive(&mut self, q: &Quest) {
        let guarded = self.guarded(q);
        for i in 0..self.sites.len() {
            if self.sites[i].came || !self.open(q, i) {
                continue;
            }
            if self.made && self.sites[i].walker.is_some() {
                let there = self.prowlers(q);
                let hole = |t: Point| self.sites.iter().any(|s| s.event == Event::Stairs && walker::tile(s.at) == t);
                let free = |t: &Point| !within(&guarded, *t) && Self::near_to(&there, *t) < 2 && !hole(*t);
                let mut free: Vec<_> = self.walkable.iter().copied().filter(free).collect();
                while !free.is_empty() {
                    let tile = free.swap_remove(walker::random(&mut self.dice) as usize % free.len());
                    if let Some(at) = self.beside(tile).filter(|&at| self.valid(at)) {
                        let height = self.height(at);
                        let site = &mut self.sites[i];
                        (site.at, site.height) = (at, height);
                        if let Some(walker) = &mut site.walker {
                            *walker = Walker::new(walker.gait, walker.speed(), at);
                        }
                        break;
                    }
                }
            }
            self.sites[i].came = true;
        }
    }
    /// One tick of the opponents, who look for the nearest of the heroes.
    pub fn prowl(&mut self, q: &Quest, heroes: &[Point]) {
        let there: Vec<_> = (0..self.sites.len()).filter(|&i| self.sites[i].walker.is_some() && self.open(q, i)).collect();
        let tiles: Vec<_> = there.iter().map(|&i| walker::tile(self.sites[i].at)).collect();
        let guarded = self.guarded(q);
        for (&i, &[x, z]) in there.iter().zip(&tiles) {
            let next = WAYS.map(|[dx, dz]| [x + dx, z + dz]);
            let around =
                Around { walls: next.map(|to| !self.walkable.contains(&to) || self.walls.contains(&edge([x, z], to))), taken: next.map(|to| Self::near_to(&tiles, to) > 1 || within(&guarded, to)) };
            let site = &mut self.sites[i];
            let Some(hero) = heroes.iter().copied().min_by_key(|&h| distance(h, site.at)) else { return };
            if let Some(walker) = &mut site.walker {
                walker.step(&mut site.at, hero, &around, &mut self.dice);
            }
        }
    }
    /// The opponent whose fight begins now. One who stands waits for the hero in its room, one who walks has to be on
    /// the same tile (0x8008d520, 0x800aa090).
    pub fn meets(&self, q: &Quest) -> Option<(usize, usize)> {
        let hero = walker::tile(q.pos);
        let room = |t: Point| t.map(|v| v.div_euclid(4));
        self.sites.iter().enumerate().find_map(|(i, s)| {
            let (Event::Encounter(slot), Some(walker)) = (s.event, &s.walker) else { return None };
            let there = walker::tile(s.at);
            let met = if walker.walks() {
                there == hero
            } else if self.made {
                room(there) == room(hero) && hero.iter().all(|v| v % 4 < 3)
            } else {
                // (0x800911c0)
                s.area.map_or(distance(q.pos, s.at) < 1450 * 1450, |area| area == self.area(hero))
            };
            (met && self.open(q, i)).then_some((i, slot))
        })
    }
    /// Whether something is still, or already, there.
    pub fn open(&self, q: &Quest, index: usize) -> bool {
        q.place != Place::Dungeon || q.defeated & (1 << index) == 0 && self.sites[index].after <= q.beaten()
    }
    /// Open the door on the way to a point. None where nothing hangs in the way.
    pub fn swing(&mut self, way: Way) -> Option<usize> {
        let site = self.sites.iter().find(|s| s.event == Event::Travel(way))?;
        let near = |s: &Swing| (s.height - site.height).abs() < TILE / 2 && distance(s.middle(), site.at) < i64::from(TILE / 2).pow(2);
        let i = self.swings.iter().position(near)?;
        let swing = &mut self.swings[i];
        swing.ticks = swing.ticks.max(1);
        Some(i)
    }
    /// The door that the hero walks into, or the passage he is in.
    pub fn enters(&self, q: &Quest) -> Option<Way> {
        if q.passed {
            return None;
        }
        // (here it is enough to stand there)
        if q.on_barrier(BARRIER[0]) {
            return self.sites.iter().find_map(|s| s.event.travels().filter(|way| way.place == Place::Town));
        }
        if q.drop > 0 || !q.moving && q.pushes == [0; 2] || q.on_barrier(TILE) {
            return None;
        }
        let before = |s: &Site| {
            let [x, z] = [0, 1].map(|i| s.at[i] - q.pos[i]);
            let wide = 1 + i32::from(s.wide);
            let push = |ahead: i32, beside: i32, push: i32| push != 0 && (0..BEFORE).contains(&(ahead * push)) && beside.abs() < wide * DOORWAY;
            push(x, z, q.pushes[0]) || push(z, x, q.pushes[1]) || x.abs().max(z.abs()) < wide * INSIDE
        };
        let doors = self.sites.iter().enumerate().filter(|(i, s)| self.level(q, s) && before(s) && self.open(q, *i));
        let doors = doors.filter_map(|(_, s)| Some((distance(q.pos, s.at), s.event.travels()?)));
        doors.min_by_key(|d| d.0).map(|d| d.1)
    }
    /// Whether the hero is on the floor of a site: one map may have two at a point.
    fn level(&self, q: &Quest, s: &Site) -> bool {
        (q.height - s.height).abs() < 1600 || self.ground.height(q.pos, s.height).is_some_and(|h| (h - q.height).abs() < ground::RADIUS)
    }
    pub fn near(&self, q: &Quest) -> Option<(usize, Event)> {
        self.sites
            .iter()
            .enumerate()
            .filter(|(i, s)| self.open(q, *i) && self.level(q, s))
            .map(|(i, s)| (distance(q.pos, s.at), i, s.event))
            .filter(|(d, _, _)| *d <= 2250 * 2250)
            .min_by_key(|a| a.0)
            .map(|(_, i, e)| (i, e))
    }
}
/// Whether a tile is in one of the rooms with these middles.
fn within(rooms: &[Point], t: Point) -> bool {
    rooms.iter().any(|r| (0..2).all(|i| (t[i] - r[i]).abs() <= 1))
}
/// Half of a door, along it and across.
const WIDE: i32 = 614;
const THICK: i32 = 153;
/// How far before it the hero begins to open it, and how far behind it he is on the next map.
const REACHES: f32 = 716.;
const BEYOND: f32 = 600.;
/// What he does with it.
/// So far ahead a ledge has to be, and so much higher.
const LEDGE: (i32, std::ops::RangeInclusive<i32>) = (921, 1536..=2560);
/// Up a ledge (0x80039e4c).
pub const CLIMB: u16 = 472;
pub const PULL: u16 = 669;
pub const PUSH: u16 = 659;
/// A door that hangs on its left edge (0x8008e8c4).
/// How one goes over the ground.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Over {
    #[default]
    Ground,
    /// In a jump, with the feet so high.
    Air(i32),
    /// Up a ledge.
    Ledge,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Swing {
    pub at: Point,
    pub height: i32,
    /// How it hangs when it is shut: 4096 to a round, from +x to +z.
    turn: i32,
    /// Since the hero opened it, or 0.
    ticks: u16,
}
impl Swing {
    /// The disc turns it from +x to -z, and its mesh lies towards -x here.
    fn new(at: Point, height: i32, turn: i32) -> Self {
        Self { at, height, turn: 2048 - turn, ticks: 0 }
    }
    /// From the hinge to the handle, and out of the side that it opens to.
    fn ways(self) -> [[f32; 2]; 2] {
        let (sin, cos) = (self.turn as f32 * std::f32::consts::TAU / 4096.).sin_cos();
        [[-cos, -sin], [-sin, cos]]
    }
    /// How far a point is from the middle, towards the handle and out of the door.
    fn local(self, p: Point) -> [f32; 2] {
        let d = [0, 1].map(|i| (p[i] - self.middle()[i]) as f32);
        self.ways().map(|w| w[0] * d[0] + w[1] * d[1])
    }
    /// A shut door is a wall, a box of 1228 x 2048 x 306 (0x8008e8c4).
    fn stops(self, p: Point, y: i32) -> Point {
        let [along, out] = self.local(p);
        let near = (WIDE + ground::RADIUS / 2) as f32 > along.abs() && (THICK + ground::RADIUS) as f32 > out.abs();
        if self.ticks > 0 || !near || (y - self.height).abs() > TILE / 2 {
            return p;
        }
        let by = (THICK + ground::RADIUS) as f32 * if out < 0. { -1. } else { 1. } - out;
        [0, 1].map(|i| p[i] + (self.ways()[1][i] * by).round() as i32)
    }
    /// Where the hero stands who opens it, where he looks, and what he does (0x8008ec1c): he pulls it, or pushes it from
    /// behind.
    pub fn hand(self, hero: Point) -> (Point, [f32; 2], u16) {
        let out = self.ways()[1];
        let pulls = self.local(hero)[1] >= 0.;
        let side = if pulls { 1. } else { -1. };
        let at = [0, 1].map(|i| self.middle()[i] + (out[i] * side * REACHES).round() as i32);
        (at, out.map(|v| -v * side), if pulls { PULL } else { PUSH })
    }
    /// Whether the hero has gone through it, from the side that he looked away from.
    pub fn passed(self, hero: Point, face: [f32; 2]) -> bool {
        let out = self.ways()[1];
        self.local(hero)[1] * (out[0] * face[0] + out[1] * face[1]) > BEYOND
    }
    /// (0x8008e9fc: it waits for the hand, opens, stays, and falls shut)
    fn open(self) -> i32 {
        match i32::from(self.ticks) {
            t @ ..=81 => (24 * (t - 16)).clamp(0, 1024),
            t => (1024 - 64 * (t - 81)).max(0),
        }
    }
    fn step(&mut self) {
        if self.ticks > 0 {
            self.ticks += 1;
            if self.ticks > 81 && self.open() == 0 {
                self.ticks = 0;
            }
        }
    }
    pub fn angle(self) -> i32 {
        self.turn - self.open()
    }
    pub fn shut(&self) -> bool {
        self.ticks == 0
    }
    /// Whether one fits through.
    pub fn passes(self) -> bool {
        self.open() >= 700
    }
    fn middle(self) -> Point {
        let (sin, cos) = (self.turn as f32 * std::f32::consts::TAU / 4096.).sin_cos();
        [self.at[0] - (616. * cos) as i32, self.at[1] - (616. * sin) as i32]
    }
}
impl Quest {
    fn plan(&self) -> Plan {
        let map = |room, layer| Plan { room, layer, level: None, entry: None };
        match self.place {
            Place::Palace => map(9, 0),
            Place::Inn => Plan { entry: Some([8, 10]), ..map(13, 0) },
            Place::Town => Plan { entry: Some([14, 10]), ..map(26, 0) },
            Place::Lobby => Plan { entry: Some([8, 2]), ..map(13, 0) },
            Place::Store => Plan { entry: Some([2, 1]), ..map(11, 0) },
            Place::Elder => Plan { entry: Some([3, 2]), ..map(42, 0) },
            Place::Temple => map(16, 0),
            Place::Land(room) => map(room.into(), 0),
            Place::Dungeon if self.dungeon == 4 && self.floor > 0 => Plan { entry: Some([1, 1]), ..map(15, 0) },
            Place::Dungeon => {
                let (room, entry) = MAPS[self.dungeon];
                let dungeon = self.dungeon - usize::from(self.dungeon > 4);
                let levels = items::rules().dungeons.get(dungeon).map_or(&[][..], |d| &d.floors);
                let floor = usize::from(self.floor);
                match floor.checked_sub(1) {
                    None => Plan { entry: Some(entry), ..map(room, 0) },
                    Some(i) if i < levels.len() => Plan { level: Some(&levels[i]), entry: Some(maze::entry(self.entry)), ..map(room, 2) },
                    Some(i) if i == levels.len() => map(room, 3),
                    _ if self.dungeon == 6 => Plan { entry: Some([5, 18]), ..map(36, 0) },
                    _ => Plan { entry: Some([9, 5]), ..map(2, 0) },
                }
            }
        }
    }
    /// How many opponents of this floor are beaten.
    pub fn beaten(&self) -> usize {
        self.defeated.count_ones() as usize
    }
    pub fn walk(&mut self, field: &Field, dx: i32, dz: i32) {
        (self.moving, self.pushes) = (false, [0; 2]);
        if self.drop > 0 {
            self.drop = (self.drop - 48 - (DROP - self.drop) / 8).max(0);
            return;
        }
        if dx == 0 && dz == 0 {
            self.passed &= self.on_barrier(BARRIER[1]);
            return;
        }
        self.face = [dx.signum(), dz.signum()];
        let amount = if dx != 0 && dz != 0 { 114 } else { 162 };
        self.shift(field, self.face.map(|d| d * amount));
    }
    /// The end of a climb: onto the ledge, or back to its foot if there is no place after all.
    fn mount(&mut self, field: &Field) {
        let (Some(foot), low) = (self.foot.take(), self.height) else { return };
        let at = |n: i32| [0, 1].map(|i| self.pos[i] + (foot[i] - self.pos[i]) * n / 16);
        // (or where there was room before he began)
        let face = glam::Vec2::from_array(self.face.map(|v| v as f32)).normalize_or_zero();
        let ahead = [0, 1].map(|i| foot[i] + (face[i] * LEDGE.0 as f32).round() as i32);
        let tops: Vec<_> = (0..=8).map(at).chain([ahead]).filter_map(|p| field.passes(p, low, *LEDGE.1.end())).filter(|t| t.1 > low + ground::RADIUS).collect();
        // (best where no rock pushes him off again)
        let rests = |t: &&(Point, i32)| field.settle(t.0, t.1).is_some_and(|s| (s.1 - t.1).abs() < ground::RADIUS);
        let top = tops.iter().find(rests).or(tops.first()).copied();
        (self.pos, self.height) = top.unwrap_or((foot, low));
    }
    /// One tick of a hero who may be off the ground. How much higher the ground under him is now.
    pub fn go(&mut self, field: &Field, by: Point, over: Over, ends: bool) -> i32 {
        let was = self.height;
        self.over = over;
        if over == Over::Ledge {
            self.foot = self.foot.or(Some(self.pos));
        } else {
            self.foot = None;
        }
        self.stride(field, by);
        if over == Over::Ledge && ends {
            self.mount(field);
        }
        self.height - was
    }
    /// Go so far, as walls and edges let the hero.
    pub fn stride(&mut self, field: &Field, by: Point) {
        (self.moving, self.pushes) = (false, [0; 2]);
        if self.drop > 0 || by == [0; 2] {
            self.walk(field, 0, 0);
        } else if self.over == Over::Ledge {
            // (no wall is in the way of that clip)
            self.pos = [self.pos[0] + by[0], self.pos[1] + by[1]];
        } else {
            self.shift(field, by);
        }
        if self.drop == 0 && self.over == Over::Ground {
            // (a jump may end in the hole)
            self.fell |= self.place == Place::Dungeon && !self.boss() && field.falls(self.pos, self.height);
            self.touch();
        }
    }
    fn shift(&mut self, field: &Field, by: Point) {
        for (i, step) in by.into_iter().enumerate() {
            let (d, amount) = (step.signum(), step.abs());
            if d == 0 {
                continue;
            }
            let (mut next, from) = (self.pos, self.pos[i]);
            next[i] += step;
            let to = match self.over {
                Over::Air(up) => field.passes(next, self.height, up),
                _ => field.settle(next, self.height),
            };
            if let Some((to, height)) = to
                && to != self.pos
                && !field.blocks(self.pos, to)
            {
                self.pos = to;
                self.height = height;
                self.moving = true;
            } else if self.over == Over::Ground && self.place == Place::Dungeon && !self.boss() && field.falls(next, self.height) {
                self.fell = true;
            }
            // (one who goes along a wall does not mean the door in it)
            if (self.pos[i] - from) * d <= amount / 4 && amount * 2 >= by[1 - i].abs() {
                self.pushes[i] = d;
            }
        }
    }
    /// Walk a few steps to where nobody is, if the room has such a place.
    pub fn step_aside(&mut self, field: &Field, taken: &[Point]) {
        let (pos, height, face, drop) = (self.pos, self.height, self.face, std::mem::take(&mut self.drop));
        let away = |at: Point| taken.iter().map(|t| distance(at, *t)).min().unwrap_or(i64::MAX);
        let mut best = (away(pos), pos, height);
        for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (-1, 1), (1, -1), (-1, -1)] {
            (self.pos, self.height, self.fell) = (pos, height, false);
            for _ in 0..5 {
                self.walk(field, dx, dz);
            }
            if !self.fell && away(self.pos) > best.0 {
                best = (away(self.pos), self.pos, self.height);
            }
        }
        (self.pos, self.height) = (best.1, best.2);
        (self.face, self.drop, self.fell) = (face, drop, false);
        (self.moving, self.pushes) = (false, [0; 2]);
    }
    pub fn visit(&mut self, p: Place) {
        self.face = match p {
            Place::Lobby | Place::Elder => [-1, 0],
            Place::Store => [0, 1],
            _ => [0, -1],
        };
        self.leave(p);
        self.passed = true;
        self.place_relics();
        (self.pos, self.height) = ([0; 2], 0);
        self.moving = false;
        self.pending = None;
    }
    /// `from` is where the way down is: the hero lands under it.
    pub fn descend(&mut self, from: Point) {
        self.fell = false;
        if self.place != Place::Dungeon || self.finished() || self.boss() || self.pending.is_some() {
            return;
        }
        self.floor += 1;
        self.reset();
        self.entry = maze::room_of(from);
        if self.plan().level.is_some() {
            self.drop = DROP;
        }
    }
    pub fn stones(&self) -> usize {
        self.pack.stones()
    }
    /// Something on the floor that the hero can reach (0x80093590).
    pub fn at_feet(&self) -> Option<(usize, Item)> {
        let near = self.litter.iter().enumerate().map(|(i, &(item, at))| (distance(self.pos, at), i, item));
        near.filter(|n| n.0 < REACH * REACH).min_by_key(|n| n.0).map(|(_, i, item)| (i, item))
    }
    /// Pick it up, if there is something (0x80093c24).
    pub fn pick_up(&mut self) -> bool {
        let Some((i, _)) = self.at_feet() else { return false };
        self.take(i);
        true
    }
    /// Mol and what opens doors need only a touch: things are boxes of this size to each side (0x80094248).
    fn touch(&mut self) {
        const SIZE: i32 = 256;
        let touched = |&(item, at): &(Item, Point)| {
            let gap = [0, 1].map(|i| f64::from(((at[i] - self.pos[i]).abs() - SIZE).max(0)));
            (item.id() == Item::MONEY || world::RELICS.contains(&item.id())) && gap[0].hypot(gap[1]) < f64::from(ground::RADIUS)
        };
        if let Some(i) = self.litter.iter().position(touched) {
            self.take(i);
        }
    }
    fn take(&mut self, i: usize) {
        let item = self.litter[i].0;
        // (it is in the hand then, 0x80093b1c)
        if item.id() == Item::MONEY || world::RELICS.contains(&item.id()) {
            self.pack.insert(item);
        } else if self.pack.stow() {
            self.pack.held = Some(item);
        } else {
            return;
        }
        let (_, at) = self.litter.remove(i);
        self.story.gifted |= self.place == Place::Town && (item.id(), at) == (world::GIFT, world::GIFT_AT);
        self.got(item);
    }
    /// Money and what opens doors have a sound of their own.
    pub fn got(&mut self, item: Item) {
        let special = item.id() == Item::MONEY || world::RELICS.contains(&item.id());
        self.pack.said.both(if special { board::GOT } else { board::PICK_UP }, format!("Got {}", self.pack.title(item)));
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Progress, DEPTH};
    use super::*;
    /// Three tiles without walls.
    fn flat() -> Ground {
        Ground::level([[2, 2], [2, 3], [3, 2]])
    }
    #[test]
    fn what_an_opponent_leaves_is_picked_up_from_the_floor() {
        let mut q = Quest::new(0, 5);
        q.visit(Place::Dungeon);
        q.pos = [5000, 5000];
        let stone = Item::with(Item::STONE, 2);
        q.litter = vec![(stone, [5000, 6100]), (Item::new(1), [5600, 5000]), (stone, [5300, 5000])];
        assert_eq!(q.at_feet(), Some((2, stone)));
        assert!(q.pick_up());
        assert_eq!(std::mem::take(&mut q.pack.said).noises, [board::PICK_UP]);
        assert_eq!((q.stones(), q.litter.len()), (2, 2));
        // A full bag takes nothing but what it has already, and the thing stays.
        while q.pack.insert(Item::new(2)) {}
        assert!(q.pick_up());
        assert_eq!(q.pack.said.lines, ["Bag is full"]);
        assert_eq!(q.litter.len(), 2);
        // The rest is out of reach, and gone on another floor.
        q.pos = [5000, 1000];
        assert!(!q.pick_up());
        let kept: Quest = serde_json::from_str(&serde_json::to_string(&q).unwrap()).unwrap();
        assert_eq!(kept.litter, q.litter);
        q.descend([5000, 1000]);
        assert!(q.litter.is_empty());
    }
    #[test]
    fn held_input_stops_at_an_edge_and_slides_along_it() {
        let field = Field { room: 10, spawn: center([2, 2]), walkable: BTreeSet::from([[2, 2], [2, 3]]), ground: flat(), ..Field::default() };
        let mut q = Quest::new(0, 5);
        q.visit(Place::Dungeon);
        q.pos = field.spawn;
        for _ in 0..36 {
            q.walk(&field, 1, 1);
            assert!(field.valid(q.pos));
        }
        assert!(q.pos[0] < 2 * TILE + TILE / 2 - 400 && q.pos[1] >= 3 * TILE);
        q.walk(&field, 0, 0);
        assert!(!q.moving);
    }
    #[test]
    fn mol_and_rocks_are_taken_by_a_touch() {
        let field = Field { room: 10, spawn: center([2, 2]), walkable: BTreeSet::from([[2, 2], [3, 2]]), ground: flat(), ..Field::default() };
        let mut q = Quest::new(0, 5);
        q.visit(Place::Dungeon);
        q.pos = field.spawn;
        let [x, z] = q.pos;
        let bone = (Item::new(59), [x + 900, z]);
        q.litter = vec![bone, (Item::with(Item::MONEY, 7), [x + 1000, z]), (Item::new(110), [x + 1400, z + 300])];
        for (left, gold) in [(3, 0), (2, 7), (1, 7), (1, 7)] {
            q.stride(&field, [230, 0]);
            assert_eq!((q.litter.len(), q.pack.gold), (left, gold), "{:?}", q.pos);
        }
        assert!(q.holds(110) && q.litter == [bone]);
        assert_eq!((q.pack.said.noises, q.pack.said.lines[0].as_str()), (vec![board::GOT; 2], "Got 7 Mol"));
    }
    #[test]
    fn a_wall_between_two_tiles_stops_the_hero() {
        let mut field = Field { room: 10, spawn: center([2, 2]), walkable: BTreeSet::from([[2, 2], [3, 2]]), ground: flat(), ..Field::default() };
        let walk = |field: &Field| {
            let mut q = Quest::new(0, 5);
            q.visit(Place::Dungeon);
            q.pos = field.spawn;
            for _ in 0..36 {
                q.walk(field, 1, 0);
            }
            q.pos[0]
        };
        assert!(walk(&field) > 3 * TILE);
        field.walls.insert(edge([3, 2], [2, 2]));
        assert!(walk(&field) < 2 * TILE + TILE / 2);
    }
    #[test]
    fn old_grid_save_keeps_progress_and_resets_only_obsolete_positions() -> Result<()> {
        let mut p: Progress = serde_json::from_str(
            r#"{"controlled":[13],"quest":{"hero":1,"dungeon":2,"floor":3,"phase":0,"cell":48,"stones":4,"hp":97,"native_health":true,"experience":12,"key":true,"seed":163,"defeated":281474976710656}}"#,
        )?;
        p.sanitize();
        assert!(p.available(13));
        let q = p.quest.as_ref().context("quest")?;
        assert_eq!((q.dungeon, q.floor, q.stones(), q.hp, q.experience), (2, 3, 4, 97, 12));
        assert_eq!(q.place, Place::Dungeon);
        assert_eq!(q.defeated, 0);
        Ok(())
    }
    /// Steps over the whole room and comes near each site, and to each enemy.
    fn walk_to_all_sites(field: &Field, q: &Quest) {
        let mut left: Vec<_> = field.sites.iter().collect();
        let mut seen = BTreeSet::new();
        let mut todo = VecDeque::from([(field.spawn, field.settle(field.spawn, 0).unwrap().1)]);
        while let Some((pos, height)) = todo.pop_front() {
            if !seen.insert(pos.map(|v| v / 200)) {
                continue;
            }
            left.retain(|s| distance(pos, s.at) > if matches!(s.event, Event::Encounter(_)) { 1450 * 1450 } else { 2250 * 2250 });
            let mut hero = q.clone();
            for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                (hero.pos, hero.height) = (pos, height);
                hero.walk(field, dx, dz);
                hero.walk(field, dx, dz);
                todo.push_back((hero.pos, hero.height));
            }
        }
        assert!(left.is_empty(), "{:?} dungeon {} floor {}: from {:?} never at {left:?}", q.place, q.dungeon, q.floor, field.spawn.map(|v| v as f32 / TILE as f32));
    }
    #[test]
    #[ignore = "requires OK_TOBAL2_EXPORT"]
    fn every_floor_connects_hero_enemy_key_and_stairs() -> Result<()> {
        let path = std::path::PathBuf::from(std::env::var_os("OK_TOBAL2_EXPORT").context("disc")?);
        let mut q = Quest::new(0, 0);
        for place in [Place::Inn, Place::Lobby, Place::Town, Place::Temple, Place::Store, Place::Elder, Place::Palace] {
            q.visit(place);
            let field = Field::load(&path, &q)?;
            assert!(!field.sites.is_empty());
            walk_to_all_sites(&field, &q);
        }
        q.visit(Place::Dungeon);
        for seed in [12, 111] {
            for (index, depth) in DEPTH.iter().copied().enumerate() {
                q.dungeon = index;
                for floor in 0..=depth - u8::from(index == 4) {
                    (q.floor, q.phase, q.entry) = (floor, 0, usize::from(floor) * 7 % 16);
                    q.seed = seed + u32::from(floor);
                    let last = q.boss();
                    // The floor before anybody is beaten, and when all are.
                    q.defeated = 0;
                    let first = Field::load(&path, &q).with_context(|| format!("dungeon {index} floor {floor}"))?;
                    let enemies: Vec<_> = (0..first.sites.len()).filter(|&i| matches!(first.sites[i].event, Event::Encounter(_))).collect();
                    assert!(!enemies.is_empty() || last || floor == 0 || floor + 1 == depth, "dungeon {index} floor {floor}");
                    q.defeated = enemies.iter().map(|i| 1 << i).sum();
                    let field = Field::load(&path, &q)?;
                    walk_to_all_sites(&field, &q);
                    let same = |f: &Field| f.sites.iter().map(|s| (s.at, s.event, s.after)).collect::<Vec<_>>();
                    assert_eq!(same(&first), same(&field));
                    let unique: BTreeSet<_> = field.sites.iter().map(|site| site.at).collect();
                    assert_eq!(unique.len(), field.sites.len(), "dungeon {index} floor {floor}");
                    let ways: Vec<_> = field.sites.iter().filter(|s| s.event == Event::Stairs).collect();
                    // (the small mine has passages)
                    assert_eq!(ways.len(), usize::from(!last && index != 4), "dungeon {index} floor {floor}");
                    if let Some(way) = ways.first() {
                        assert!(field.ground.shaft(way.at), "dungeon {index} floor {floor}");
                        assert_eq!(first.ground.shaft(way.at), way.after == 0);
                    }
                    // Nobody has to be beaten who is not there.
                    assert!(field.sites.iter().all(|s| s.after <= enemies.iter().filter(|&&i| field.sites[i].after < s.after).count()));
                }
            }
        }
        Ok(())
    }
    #[test]
    #[ignore = "requires OK_TOBAL2_EXPORT"]
    fn villagers_stand_in_the_way() -> Result<()> {
        let path = std::path::PathBuf::from(std::env::var_os("OK_TOBAL2_EXPORT").context("disc")?);
        items::load(&path);
        let mut q = Quest::new(0, 0);
        let lands = [45, 31, 32, 6, 12, 50, 21, 17, 18, 22].map(Place::Land);
        for place in [Place::Lobby, Place::Store, Place::Temple, Place::Elder].into_iter().chain(lands) {
            q.visit(place);
            let field = Field::load(&path, &q)?;
            let v = field.villager.context("villager")?;
            (q.pos, q.height) = field.settle(field.spawn, ground::RADIUS).context("spawn")?;
            for _ in 0..200 {
                let [x, z] = [0, 1].map(|i| (v.at[i] - q.pos[i]) / 200);
                q.walk(&field, x, z);
                assert!(distance(q.pos, v.at) >= BODY * BODY, "{place:?}");
            }
            assert!(matches!(field.near(&q), Some((_, Event::Talk | Event::Shop))), "{place:?} {:?} {:?}", q.pos, field.near(&q));
        }
        Ok(())
    }
    #[test]
    #[ignore = "requires OK_TOBAL2_EXPORT"]
    fn the_hero_falls_down_a_hole_and_lands_under_it() -> Result<()> {
        let path = std::path::PathBuf::from(std::env::var_os("OK_TOBAL2_EXPORT").context("disc")?);
        let mut q = Quest::new(0, 7);
        q.visit(Place::Dungeon);
        for floor in 0..3 {
            let field = Field::load(&path, &q)?;
            let way = field.sites.iter().find(|s| s.event == Event::Stairs).context("way")?.at;
            q.drop = 0;
            (q.pos, q.height) = field.settle([way[0], way[1] + TILE], 0).or_else(|| field.settle([way[0], way[1] - TILE], 0)).unwrap_or((field.spawn, 0));
            let side = (way[1] - q.pos[1]).signum();
            for _ in 0..60 {
                q.walk(&field, 0, side);
            }
            if q.fell {
                q.descend(q.pos);
            } else {
                // (the way in is from another side)
                q.descend(way);
            }
            assert_eq!(q.floor, floor + 1);
            let next = Field::load(&path, &q)?;
            assert!(distance(next.spawn, center(maze::entry(maze::room_of(way)))) < i64::from(TILE).pow(2));
            assert!(next.meets(&Quest { pos: next.spawn, ..q.clone() }).is_none());
            assert!(q.drop > 0);
            for _ in 0..60 {
                q.walk(&next, 0, 0);
            }
            assert_eq!(q.drop, 0);
        }
        Ok(())
    }
    #[test]
    #[ignore = "requires OK_TOBAL2_EXPORT"]
    fn the_map_grows_with_every_step_and_is_kept_after_a_fight() -> Result<()> {
        let path = std::path::PathBuf::from(std::env::var_os("OK_TOBAL2_EXPORT").context("disc")?);
        let mut q = Quest::new(0, 11);
        for place in [Place::Town, Place::Inn, Place::Temple] {
            q.visit(place);
            assert_eq!(Field::load(&path, &q)?.chart(), None);
        }
        q.visit(Place::Dungeon);
        q.floor = 1;
        let mut field = Field::load(&path, &q)?;
        let count = |f: &Field| f.chart().map_or(0, |c| c.len());
        assert_eq!(count(&field), 0);
        field.step(field.spawn);
        let first = count(&field);
        assert!((3..=9).contains(&first), "{first}");
        field.step([field.spawn[0] + TILE, field.spawn[1]]);
        field.step([field.spawn[0], field.spawn[1] + TILE]);
        assert!(count(&field) > first);
        let mut next = Field::load(&path, &q)?;
        next.go_on(&field, &q);
        assert_eq!(next.chart(), field.chart());
        next.reveal();
        let all = next.chart().context("map")?;
        assert_eq!(all.len(), next.walkable.len());
        // (some holes come later)
        let holes = next.sites.iter().filter(|s| s.event == Event::Stairs && s.after == 0).count();
        assert_eq!(all.iter().filter(|p| p.shaft).count(), holes);
        assert!(all.iter().all(|p| !p.sides.contains(&Side::Door)));
        next.shut(next.spawn);
        assert!(next.chart().context("map")?.iter().any(|p| p.sides.contains(&Side::Door)));
        Ok(())
    }
    #[test]
    #[ignore = "requires OK_TOBAL2_EXPORT"]
    fn gates_keep_a_fight_in_its_room_and_open_after_it() -> Result<()> {
        let path = std::path::PathBuf::from(std::env::var_os("OK_TOBAL2_EXPORT").context("disc")?);
        for dungeon in 0..DEPTH.len() as u8 {
            let mut q = Quest::new(0, 40 + u32::from(dungeon));
            q.visit(Place::Dungeon);
            (q.dungeon, q.floor) = (usize::from(dungeon), 1);
            let mut field = Field::load(&path, &q)?;
            if !field.made {
                continue;
            }
            // Of each room, and of each tile between two rooms.
            for at in field.walkable.clone() {
                let Some((from, height)) = field.settle(field.stage(center(at)), 0) else { continue };
                let room = |p: Point| {
                    let t = walker::tile(p);
                    if at.iter().all(|v| v % 4 < 3) {
                        t.map(|v| if v % 4 < 3 { v / 4 } else { -1 })
                    } else {
                        t
                    }
                };
                // How many ways lead out, for one who tries every place.
                let left = |field: &Field| {
                    let mut seen = BTreeSet::new();
                    let mut out = BTreeSet::new();
                    let mut todo = vec![(from, height)];
                    while let Some((pos, height)) = todo.pop() {
                        if room(pos) != room(from) {
                            out.insert(walker::tile(pos));
                        } else if seen.insert(pos.map(|v| v / 200)) {
                            for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                                let mut hero = q.clone();
                                (hero.pos, hero.height, hero.drop) = (pos, height, 0);
                                hero.walk(field, dx, dz);
                                hero.walk(field, dx, dz);
                                todo.push((hero.pos, hero.height));
                            }
                        }
                    }
                    out.len()
                };
                field.shut(from);
                assert!(!field.gates().all.is_empty(), "{dungeon} {at:?}");
                // Only the tiles between the gates are drawn until they rise.
                let drawn = field.walkable.iter().filter(|&&t| field.gates().shows(t)).count();
                assert!(field.gates().shows(at) && drawn <= 9 && field.gates().all.iter().all(|g| field.gates().shows(g.tile)));
                assert_eq!(left(&field), 0, "{dungeon} {at:?}");
                field.end(&q);
                assert!(field.walkable.iter().all(|&t| field.gates().shows(t)));
                (0..200).for_each(|_| field.step(from));
                assert!(field.gates().all.is_empty());
                assert!(left(&field) > 0, "{dungeon} {at:?}");
            }
        }
        Ok(())
    }
    /// Where the hero can go from a point.
    fn within_reach(field: &Field, q: &Quest, from: (Point, i32)) -> Vec<(Point, i32)> {
        let mut seen = BTreeSet::new();
        let (mut all, mut todo) = (Vec::new(), vec![from]);
        while let Some((pos, height)) = todo.pop() {
            if seen.insert(pos.map(|v| v / 200)) {
                all.push((pos, height));
                for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                    let mut hero = q.clone();
                    (hero.pos, hero.height, hero.drop) = (pos, height, 0);
                    hero.walk(field, dx, dz);
                    hero.walk(field, dx, dz);
                    todo.push((hero.pos, hero.height));
                }
            }
        }
        all
    }
    #[test]
    #[ignore = "requires OK_TOBAL2_EXPORT"]
    fn the_gates_of_a_map_open_when_its_opponents_are_beaten() -> Result<()> {
        let path = std::path::PathBuf::from(std::env::var_os("OK_TOBAL2_EXPORT").context("disc")?);
        let (mut fights, mut held) = (0, 0);
        let mut q = Quest::new(0, 3);
        q.visit(Place::Dungeon);
        for (dungeon, floor) in (0..DEPTH.len()).flat_map(|d| (0..=DEPTH[d]).map(move |f| (d, f))) {
            (q.dungeon, q.floor, q.phase, q.defeated) = (dungeon, floor, 0, 0);
            if dungeon == 4 && floor == DEPTH[4] {
                continue;
            }
            let mut field = Field::load(&path, &q)?;
            if field.made {
                continue;
            }
            let name = format!("{dungeon} {floor}");
            let mut from = field.settle(field.spawn, 0).context("spawn")?;
            loop {
                let there = within_reach(&field, &q, from);
                let met = there.iter().find_map(|&at| {
                    (q.pos, q.height) = at;
                    field.meets(&q).map(|(i, _)| (at, i))
                });
                let near = |s: &Site| there.iter().any(|p| distance(p.0, s.at) < 2250 * 2250);
                let Some((at, i)) = met else {
                    // All of them are beaten, and nothing is behind a gate any more.
                    assert!(field.gates().all.is_empty() && field.sites.iter().all(near), "{name}");
                    break;
                };
                if field.gates().all.iter().any(|g| g.height == 0) && field.sites.iter().any(|s| s.event == Event::Stairs) {
                    held += usize::from(!field.sites.iter().filter(|s| s.event == Event::Stairs).all(near));
                }
                let area = field.area(walker::tile(at.0));
                assert_eq!(field.area(walker::tile(field.sites[i].at)), area, "{name}");
                field.begin(&q, i, field.sites[i].at);
                assert!(field.walkable.iter().all(|&t| field.gates().shows(t) == (field.area(t) == area)), "{name}");
                let shut = field.rules.iter().any(|(_, r)| matches!(r, Rule::WithArea { area: a, .. } if *a == area));
                if shut {
                    let out = within_reach(&field, &q, at).iter().filter(|p| field.area(walker::tile(p.0)) != area).count();
                    assert_eq!(out, 0, "{name}");
                }
                fights += 1;
                q.defeated |= 1 << i;
                let mut next = Field::load(&path, &q)?;
                next.go_on(&field, &q);
                next.end(&q);
                (0..200).for_each(|_| next.step(at.0));
                (field, from) = (next, at);
            }
        }
        assert!(fights > 20 && held > 4, "{fights} {held}");
        Ok(())
    }
    #[test]
    #[ignore = "requires OK_TOBAL2_EXPORT"]
    fn who_comes_later_walks_about_and_keeps_its_place() -> Result<()> {
        let path = std::path::PathBuf::from(std::env::var_os("OK_TOBAL2_EXPORT").context("disc")?);
        let mut walked = 0;
        for (dungeon, floor, seed) in (0..60).map(|n| ([1, 3, 5, 6, 7][n as usize % 5], 1 + n % 3, 900 + u32::from(n))) {
            let mut q = Quest::new(0, seed);
            q.visit(Place::Dungeon);
            (q.dungeon, q.floor, q.seed) = (dungeon, floor, seed);
            let mut field = Field::load(&path, &q)?;
            q.pos = field.spawn;
            assert!(field.meets(&q).is_none());
            // All who stand are beaten, and so the others come.
            let stands = |s: &Site| s.walker.is_some_and(|w| !w.walks());
            q.defeated = (0..field.sites.len()).filter(|&i| stands(&field.sites[i])).map(|i| 1 << i).sum();
            let mut next = Field::load(&path, &q)?;
            field.sites.iter_mut().for_each(|s| s.came = s.after == 0);
            next.go_on(&field, &q);
            field = next;
            let begun: Vec<_> = field.sites.iter().map(|s| s.at).collect();
            for _ in 0..600 {
                field.prowl(&q, &[q.pos]);
                for site in field.sites.iter().filter(|s| s.walker.is_some()) {
                    assert!(field.walkable.contains(&walker::tile(site.at)), "{dungeon} {floor} {seed}");
                }
            }
            for (i, site) in field.sites.iter().enumerate() {
                let moves = site.walker.is_some_and(|w| w.walks()) && field.open(&q, i);
                assert!(moves || site.at == begun[i]);
                walked += usize::from(moves && distance(site.at, begun[i]) > i64::from(TILE).pow(2));
                if moves {
                    q.pos = site.at;
                    assert!(field.meets(&q).is_some());
                }
            }
            let mut next = Field::load(&path, &q)?;
            next.go_on(&field, &q);
            assert!(next.sites.iter().zip(&field.sites).all(|(a, b)| a.at == b.at));
            q.seed += 1;
            let mut other = Field::load(&path, &q)?;
            let begun: Vec<_> = other.sites.iter().map(|s| s.at).collect();
            other.go_on(&field, &q);
            assert!(other.sites.iter().zip(begun).all(|(a, b)| a.at == b));
        }
        assert!(walked > 60, "{walked}");
        Ok(())
    }
    #[test]
    #[ignore = "requires OK_TOBAL2_EXPORT"]
    fn late_opponents_come_into_won_rooms_but_not_into_guarded_ones() -> Result<()> {
        let path = std::path::PathBuf::from(std::env::var_os("OK_TOBAL2_EXPORT").context("disc")?);
        let (mut late, mut won) = (0, 0);
        for (dungeon, floor, seed) in (0..60).map(|n| ([1, 3, 5, 6, 7][n as usize % 5], 1 + n % 3, 300 + u32::from(n))) {
            let mut q = Quest::new(0, seed);
            q.visit(Place::Dungeon);
            (q.dungeon, q.floor, q.seed) = (dungeon, floor, seed);
            let mut field = Field::load(&path, &q)?;
            let first: Vec<_> = (0..field.sites.len()).filter(|&i| field.sites[i].walker.is_some_and(|w| !w.walks())).collect();
            for i in first {
                q.defeated |= 1 << i;
                let mut next = Field::load(&path, &q)?;
                next.go_on(&field, &q);
                let guarded = next.guarded(&q);
                for (new, old) in next.sites.iter().zip(&field.sites).filter(|(new, old)| new.came && !old.came && new.walker.is_some()) {
                    let tile = walker::tile(new.at);
                    assert!(next.walkable.contains(&tile) && !within(&guarded, tile), "{:?} {:?}", old.at, new.at);
                    late += 1;
                    won += usize::from(next.cells[(tile[1] as usize * next.width + tile[0] as usize) * 17 + 15] & 63 > 1);
                }
                for _ in 0..200 {
                    next.prowl(&q, &[q.pos]);
                    let walks = next.sites.iter().enumerate().filter(|(i, s)| next.open(&q, *i) && s.walker.is_some_and(|w| w.walks() && w.gait != Gait::Wanders));
                    // (one who wanders turns only at walls)
                    assert!(walks.into_iter().all(|(_, s)| !within(&guarded, walker::tile(s.at))), "{dungeon} {floor} {seed}");
                }
                field = next;
            }
        }
        assert!(late > 60 && won > 10, "{late} {won}");
        Ok(())
    }
    /// Every place that a hero can walk to, by fifths of a tile, and from which to which.
    #[allow(clippy::type_complexity)]
    fn wander(field: &Field, q: &Quest) -> (Vec<(Point, i32)>, Vec<(usize, usize)>) {
        let key = |(pos, height): (Point, i32)| (pos.map(|v| v.div_euclid(820)), height.div_euclid(1600));
        let mut seen = std::collections::BTreeMap::from([(key((q.pos, q.height)), 0)]);
        let (mut all, mut steps, mut i) = (vec![(q.pos, q.height)], Vec::new(), 0);
        while let Some(&(pos, height)) = all.get(i) {
            for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                let mut hero = Quest { pos, height, ..Quest::new(0, 1) };
                for _ in 0..6 {
                    hero.walk(field, dx, dz);
                }
                let there = (hero.pos, hero.height);
                let n = *seen.entry(key(there)).or_insert_with(|| {
                    all.push(there);
                    all.len() - 1
                });
                steps.push((i, n));
            }
            i += 1;
        }
        (all, steps)
    }
    #[test]
    #[ignore = "requires OK_TOBAL2_EXPORT"]
    fn all_doors_of_the_world_open_and_lead_back() -> Result<()> {
        let root = std::path::PathBuf::from(std::env::var_os("OK_TOBAL2_EXPORT").context("disc")?);
        items::load(&root);
        let mut known = Vec::new();
        let mut todo = vec![Way { place: Place::Town, dungeon: 0, floor: 0, at: center([14, 10]), height: 0 }];
        let mut wrong = Vec::new();
        let mut reached = Vec::new();
        while let Some(way) = todo.pop() {
            if known.contains(&way) {
                continue;
            }
            known.push(way);
            let mut q = Quest::new(0, 1);
            q.travel(way);
            // (behind each dungeon is the room of its last opponent)
            if way.place == Place::Dungeon && way.dungeon != 4 {
                if way.dungeon == 7 {
                    continue;
                }
                q.floor = DEPTH[way.dungeon];
                q.reset();
            }
            // (once nobody keeps a gate shut)
            let fights = Field::load(&root, &q)?.sites;
            q.defeated = fights.iter().enumerate().filter(|(_, s)| matches!(s.event, Event::Encounter(_))).map(|(i, _)| 1 << i).sum();
            let field = Field::load(&root, &q)?;
            let start = if way.place == Place::Dungeon && way.dungeon != 4 { field.spawn } else { way.at };
            let Some((pos, height)) = field.land(start, way.height + ground::RADIUS) else {
                wrong.push(format!("no room at {way:?}"));
                continue;
            };
            (q.pos, q.height) = (pos, height);
            assert!(field.enters(&Quest { passed: true, pushes: [1, 0], ..q.clone() }).is_none());
            let (all, steps) = wander(&field, &q);
            let mut leaves = vec![false; all.len()];
            for site in &field.sites {
                let to = match site.event {
                    Event::Travel(to) => to,
                    _ => {
                        if !all.iter().any(|p| distance(p.0, site.at) < 2250 * 2250) {
                            wrong.push(format!("never at {:?} from {way:?}", site.event));
                        }
                        continue;
                    }
                };
                let mut enters = false;
                for (&(pos, height), leaves) in all.iter().zip(&mut leaves) {
                    let there = [[1, 0], [-1, 0], [0, 1], [0, -1]].iter().any(|w: &Point| {
                        let mut hero = Quest { pos, height, passed: false, ..q.clone() };
                        (0..8).any(|_| {
                            hero.walk(&field, w[0], w[1]);
                            field.enters(&hero) == Some(to)
                        })
                    });
                    enters |= there;
                    *leaves |= there;
                }
                // (the two decks over the mines are joined only through the small mine)
                let decks = way.place == Place::Land(20);
                if enters && decks {
                    reached.push(to);
                }
                if !enters && !decks {
                    let near = all.iter().min_by_key(|p| distance(p.0, site.at)).map(|p| (p.0.map(|v| v as f32 / 4096.), p.1));
                    wrong.push(format!("no way from {way:?} to {to:?}, door {:?} {}, at most {near:?}", site.at.map(|v| v as f32 / 4096.), site.height));
                }
                todo.push(to);
            }
            // Nobody jumps to where there is no way on.
            for _ in 0..steps.len() {
                let more: Vec<_> = steps.iter().filter(|s| leaves[s.1] && !leaves[s.0]).map(|s| s.0).collect();
                if more.is_empty() {
                    break;
                }
                more.into_iter().for_each(|i| leaves[i] = true);
            }
            // (small steps, slantwise too, lead out of the corners between the rocks)
            let free: BTreeSet<_> = all.iter().zip(&leaves).filter(|(_, leaves)| **leaves).map(|(p, _)| p.0.map(|v| v.div_euclid(400))).collect();
            let out = |start: &(Point, i32)| {
                let mut seen = BTreeSet::new();
                let mut todo = VecDeque::from([*start]);
                while let Some((pos, height)) = todo.pop_front().filter(|_| seen.len() < 3000) {
                    if free.contains(&pos.map(|v| v.div_euclid(400))) {
                        return true;
                    }
                    if seen.insert((pos.map(|v| v.div_euclid(60)), height.div_euclid(400))) {
                        for (dx, dz) in (0..9).map(|n| (n % 3 - 1, n / 3 - 1)) {
                            let mut hero = Quest { pos, height, ..Quest::new(0, 1) };
                            hero.walk(&field, dx, dz);
                            todo.push_back((hero.pos, hero.height));
                        }
                    }
                }
                false
            };
            let caught: Vec<_> = all.iter().zip(&leaves).filter(|(p, leaves)| !**leaves && !out(p)).map(|(p, _)| (p.0.map(|v| v as f32 / 4096.), p.1)).collect();
            if !caught.is_empty() {
                wrong.push(format!("never out from {way:?}: {} of {} as {:?}", caught.len(), all.len(), &caught[..caught.len().min(12)]));
            }
            for (item, at) in &q.litter {
                if !all.iter().any(|p| distance(p.0, *at) < REACH * REACH) {
                    wrong.push(format!("cannot reach {item:?} at {at:?}"));
                }
            }
            if let (true, Some((_, at))) = (q.boss(), world::rock(q.dungeon)) {
                assert!(all.iter().any(|p| distance(p.0, at) < REACH * REACH), "{way:?}");
            }
        }
        for way in world::doors(20, 0, &[]).iter().map(|d| d.3).chain(known.iter().copied().filter(|w| w.place == Place::Dungeon && w.dungeon == 4)) {
            if !reached.contains(&way) {
                wrong.push(format!("no way over the mines to {way:?}"));
            }
        }
        let places: BTreeSet<_> = known.iter().map(|w| format!("{:?} {}", w.place, w.dungeon)).collect();
        assert!(wrong.is_empty(), "{} places\n{}", places.len(), wrong.join("\n"));
        // Tagaro with its five houses and the rooms of the inn, 23 other maps and the dungeons.
        assert_eq!(places.len(), 7 + 23 + 8, "{places:?}");
        Ok(())
    }
    #[test]
    #[ignore = "requires OK_TOBAL2_EXPORT"]
    fn the_barrier_asks_again_only_after_one_went_away() {
        let root = std::path::PathBuf::from(std::env::var_os("OK_TOBAL2_EXPORT").unwrap());
        let mut q = Quest { place: Place::Land(37), ..Quest::new(0, 1) };
        let field = Field::load(&root, &q).unwrap();
        let asked = |q: &mut Quest, x: i32, stands: bool| {
            (q.pos, q.height) = ([2 * TILE + x, 3 * TILE], 430);
            q.walk(&field, i32::from(!stands), 0);
            q.pos[0] = 2 * TILE + x;
            field.enters(q).map(|w| w.place)
        };
        assert_eq!([1000, 720].map(|x| asked(&mut q, x, false)), [None; 2]);
        assert_eq!(asked(&mut q, 700, true), Some(Place::Town));
        // No.
        q.passed = true;
        assert_eq!([700, 0, -900, 100].map(|x| asked(&mut q, x, true)), [None; 4]);
        assert_eq!(asked(&mut q, 930, true), None);
        assert_eq!(asked(&mut q, 0, true), Some(Place::Town));
    }
    #[test]
    fn a_door_opens_and_falls_shut() {
        let mut door = Swing::new([0; 2], 0, 1024);
        door.step();
        assert_eq!((door.angle(), door.middle()), (1024, [0, -616]));
        door.ticks = 1;
        let angles: Vec<_> = std::iter::repeat_with(|| {
            door.step();
            door.angle()
        })
        .take(120)
        .collect();
        assert_eq!((angles[10], angles[15], angles[70], angles[82], angles[119]), (1024, 1000, 0, 192, 1024));
        let hand = |p| {
            let (at, face, does) = door.hand(p);
            (at, face.map(f32::round), does)
        };
        // It opens to -x: there the hero pulls it, and else he pushes. Shut it is a wall.
        assert_eq!(hand([-500, -616]), ([-716, -616], [1., 0.], PULL));
        assert_eq!(hand([500, -616]), ([716, -616], [-1., 0.], PUSH));
        assert_eq!([[-300, -500], [300, -500], [-300, -1600], [-700, -500]].map(|p| door.stops(p, 0)), [[-665, -500], [665, -500], [-300, -1600], [-700, -500]]);
        assert!(door.passed([700, -600], [1., 0.]) && !door.passed([500, -600], [1., 0.]) && door.passed([-700, -600], [-1., 0.]));
        door.ticks = 3;
        assert_eq!(door.stops([-300, -500], 0), [-300, -500]);
    }
    #[test]
    #[ignore = "requires OK_TOBAL2_EXPORT"]
    fn every_swinging_door_is_on_a_way() -> Result<()> {
        let root = std::path::PathBuf::from(std::env::var_os("OK_TOBAL2_EXPORT").context("disc")?);
        items::load(&root);
        let mut n = 0;
        let lands = (0..51).map(Place::Land).filter(|p| p.room().is_some());
        for place in [Place::Town, Place::Lobby, Place::Temple, Place::Elder].into_iter().chain(lands) {
            let mut q = Quest::new(0, 1);
            q.visit(place);
            let mut field = Field::load(&root, &q)?;
            let ways: Vec<_> = field.sites.iter().filter_map(|s| s.event.travels()).collect();
            let mut found: Vec<_> = ways.into_iter().filter_map(|w| field.swing(w)).collect();
            found.sort_unstable();
            assert!(found.into_iter().eq(0..field.swings.len()), "{place:?} {:?}", field.swings);
            for (swing, site) in field.swings.iter().filter_map(|s| Some((s, field.sites.iter().filter(|t| t.event.travels().is_some()).min_by_key(|t| distance(t.at, s.middle()))?))) {
                // The way is behind the middle of the door, and before it is room for the hero.
                let [along, out] = swing.local(site.at);
                assert!(along.abs() < 200. && (-1200.0..-200.).contains(&out), "{place:?} {along} {out}");
                let (at, _, does) = swing.hand([0, 1].map(|i| swing.middle()[i] + (swing.ways()[1][i] * 800.) as i32));
                assert!(does == PULL && field.settle(at, swing.height).is_some(), "{place:?} {at:?}");
            }
            n += field.swings.len();
        }
        assert_eq!(n, 15);
        Ok(())
    }
}
#[cfg(test)]
mod leaps {
    use super::*;
    use crate::rules::fight::{hop::JUMP, Fight, Fighter};
    use crate::rules::quest::eye;
    use ok_pak_common::input::Pad;
    const UP: Pad = Pad { up: true, down: false, left: false, right: false, buttons: 0, start: false };
    fn tick(q: &mut Quest, field: &Field, hero: &mut Fighter, pad: Pad) {
        hero.face = glam::Vec2::from_array(q.face.map(|v| v as f32)).normalize();
        hero.ledge = pad.buttons & JUMP != 0 && field.ledge(q.pos, q.height, hero.face.to_array());
        let by = hero.stroll(pad, eye::heading(hero.face)).round().to_array().map(|v| v as i32);
        q.face = (hero.face * 4096.).round().to_array().map(|v| v as i32);
        let rise = q.go(field, by, hero.over(), hero.ends());
        if q.over != Over::Ground {
            hero.stay(rise as f32);
        }
    }
    #[test]
    #[ignore = "requires OK_TOBAL2_EXPORT"]
    fn the_hero_climbs_up_every_ledge() -> Result<()> {
        kumite_sdk::set_handler(|_| Some(vec![]));
        let path = std::path::PathBuf::from(std::env::var_os("OK_TOBAL2_EXPORT").context("disc")?);
        items::load(&path);
        let mut hero = Fight::load(&path)?.players[0].clone();
        let mut q = Quest::new(0, 0);
        for (land, some) in [(1, true), (3, true), (7, true), (24, true), (29, true), (34, true), (45, false)] {
            q.visit(Place::Land(land));
            let field = Field::load(&path, &q)?;
            let (mut climbs, mut fails) = (0, vec![]);
            for tile in &field.walkable {
                for i in 0..64 {
                    let at = [tile[0] * TILE + (i % 4 - 2) * TILE / 4, tile[1] * TILE + (i / 4 - 2) * TILE / 4];
                    let face = [[0, -4096], [4096, 0], [0, 4096], [-4096, 0]][i as usize / 16];
                    let Some((p, y)) = [0, 2048, 4096].into_iter().find_map(|y| field.settle(at, y)) else { continue };
                    if !field.ledge(p, y, face.map(|v| v as f32 / 4096.)) || climbs + fails.len() > 200 {
                        continue;
                    }
                    (q.pos, q.height, q.face, q.drop) = (p, y, face, 0);
                    hero.stand();
                    for t in 0..110 {
                        tick(&mut q, &field, &mut hero, if t == 0 { Pad { buttons: JUMP, ..UP } } else { Pad::default() });
                    }
                    let up = q.height - y;
                    let there = field.settle(q.pos, q.height).is_some_and(|s| (s.1 - q.height).abs() < ground::RADIUS);
                    if (1024..=3072).contains(&up) && there && hero.over() == Over::Ground {
                        climbs += 1;
                    } else {
                        fails.push((p, y, face, q.pos, up, there));
                    }
                }
            }
            assert!((climbs > 0) == some && fails.len() * 10 <= climbs, "{land}: {climbs}, not {fails:?}");
        }
        Ok(())
    }
    #[test]
    #[ignore = "requires OK_TOBAL2_EXPORT"]
    fn the_hero_jumps_over_a_hole_or_into_it() -> Result<()> {
        kumite_sdk::set_handler(|_| Some(vec![]));
        let path = std::path::PathBuf::from(std::env::var_os("OK_TOBAL2_EXPORT").context("disc")?);
        items::load(&path);
        let mut hero = Fight::load(&path)?.players[0].clone();
        let mut q = Quest::new(0, 0);
        q.visit(Place::Dungeon);
        (q.floor, q.seed) = (1, 12);
        let field = Field::load(&path, &q)?;
        let hole = field.sites.iter().find(|s| s.event == Event::Stairs).context("no hole")?.at;
        // From standing it is too wide, and out of a run it is not.
        for (away, runs) in [(1240, false), (6000, true)] {
            (q.pos, q.height, q.face, q.drop, q.fell) = ([hole[0], hole[1] + away], 0, [0, -4096], 0, false);
            hero.stand();
            let (mut top, mut jumps) = (0, 0);
            for t in 0..260 {
                let near = !runs || q.pos[1] < hole[1] + 1400;
                jumps += i32::from(near);
                let pad = Pad { up: if runs { !(3..6).contains(&t) } else { near }, buttons: if (1..12).contains(&jumps) { JUMP } else { 0 }, ..UP };
                tick(&mut q, &field, &mut hero, if jumps > 12 { Pad::default() } else { pad });
                top = top.max(if let Over::Air(up) = q.over { up } else { 0 });
                if q.fell {
                    break;
                }
            }
            assert!(top > 500 && q.fell != runs && q.pos[1] < hole[1] - TILE / 8);
        }
        Ok(())
    }
}
