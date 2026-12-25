//! Runtime Quest positions are saved in PS1 motion units. Rebuild the
//! terrain from the pack when entering a room or loading a save.
use super::{
    ground::{self, Ground},
    items::{Item, Pack},
    Quest,
};
use anyhow::{ensure, Context, Result};
use ok_tobal2_converter::quest::{records, Floor, Scene, Tile, TILE};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeSet, VecDeque},
    path::Path,
};
pub type Point = [i32; 2];
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Place {
    Palace,
    Inn,
    Town,
    Store,
    Temple,
    #[default]
    Dungeon,
}
impl Place {
    pub fn name(self) -> &'static str {
        match self {
            Self::Palace => "PALACE",
            Self::Inn => "INN",
            Self::Town => "TAGARO",
            Self::Store => "SHOP",
            Self::Temple => "TEMPLE",
            Self::Dungeon => "DUNGEON",
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    Travel(Place),
    Talk,
    Shop,
    Rest,
    Purify,
    Stairs,
    Encounter(usize),
    Pickup(Item),
}
impl Event {
    pub fn label(self, pack: &Pack) -> String {
        let label = match self {
            Self::Travel(p) => p.name(),
            Self::Talk => "TALK",
            Self::Shop => "TRADE",
            Self::Rest => "REST",
            Self::Purify => "LIFT CURSE",
            Self::Stairs => "DESCEND",
            Self::Encounter(_) => "FIGHT",
            Self::Pickup(i) => return pack.name(i),
        };
        label.into()
    }
}
#[derive(Clone, Copy, Debug)]
pub struct Site {
    pub at: Point,
    pub event: Event,
}
#[derive(Debug)]
pub struct Field {
    pub room: usize,
    pub layer: usize,
    pub spawn: Point,
    pub sites: Vec<Site>,
    walkable: BTreeSet<Point>,
    walls: BTreeSet<Edge>,
    ground: Ground,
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
impl Field {
    pub fn load(root: &Path, q: &Quest) -> Result<Self> {
        let room = q.room();
        let [_, geometry, file] = records(room).context("Invalid Quest room")?;
        let read = |file| kumite_fs::read(&root.join(format!("raw/{file:04}.bin"))).context("Convert your disc again for Quest maps");
        let raw = read(file)?;
        let scene = Scene::read(&raw)?;
        let mut floors = Vec::new();
        for (index, floor) in scene.floors.iter().enumerate() {
            let mut tiles = floor.tiles().map(|t| [t.x as i32, t.y as i32]).collect::<BTreeSet<_>>();
            if q.place == Place::Inn {
                tiles.retain(|p| p[1] >= 10);
            }
            let walls = walls(floor);
            let mut best = vec![];
            while let Some(&start) = tiles.first() {
                let group = component(&tiles, &walls, start);
                for p in &group {
                    tiles.remove(p);
                }
                if group.len() > best.len() {
                    best = group;
                }
            }
            if best.len() >= 4 {
                floors.push((index, best, walls));
            }
        }
        ensure!(!floors.is_empty(), "No connected area in Quest room {room}");
        let (layer, tiles, walls) = floors.swap_remove(usize::from(q.floor) % floors.len());
        let walkable = tiles.iter().copied().collect();
        let mut order = component(&walkable, &walls, *tiles.last().context("Empty room")?);
        if q.place == Place::Dungeon {
            // Entry 1 is a stair opening on the template maps. Do not start
            // inside its shaft, even on floors with the opposite orientation.
            let floor = &scene.floors[layer];
            let shaft = |[x, y]: Point| floor.cells[(y as usize * floor.width + x as usize) * 17] == 1;
            if shaft(order[0]) || (!shaft(order[order.len() - 1]) && q.seed & 1 != 0) {
                order.reverse();
            }
            if order.len() > 5 && shaft(order[0]) {
                order.remove(0);
            }
        }
        let ground = Ground::new(&read(geometry)?, &scene, &scene.floors[layer])?;
        let mut field = Self { room, layer, spawn: [0; 2], sites: Vec::new(), walkable, walls, ground };
        let beside = |tile| field.beside(tile).with_context(|| format!("No room on {tile:?} of Quest room {room}"));
        let mut sites = Vec::new();
        let mut spawn = beside(order[0])?;
        let mut add = |at, event| sites.push(Site { at, event });
        match q.place {
            Place::Palace => {
                spawn = center([4, 5]);
                add(spawn, Event::Talk);
            }
            Place::Inn => {
                spawn = [8 * TILE - 680, 10 * TILE - 220];
                add([8 * TILE - 700, 11 * TILE + 570], Event::Travel(Place::Town));
                add([7 * TILE + 460, 10 * TILE], Event::Rest);
                add([7 * TILE + 460, 11 * TILE], Event::Talk);
            }
            Place::Town => {
                spawn = center([14, 10]);
                for (at, location) in [([14, 9], Place::Dungeon), ([15, 10], Place::Store), ([13, 10], Place::Inn), ([14, 11], Place::Temple)] {
                    add(center(at), Event::Travel(location));
                }
                add(center([14, 7]), Event::Talk);
            }
            // (the way out is the narrow end of either room)
            Place::Temple => {
                spawn = [6 * TILE + 1600, 6 * TILE + 1400];
                add([6 * TILE + 1600, 5 * TILE], Event::Purify);
                add([6 * TILE + 1600, 7 * TILE + 800], Event::Travel(Place::Town));
                add([7 * TILE + 800, 6 * TILE], Event::Talk);
            }
            Place::Store => {
                spawn = [4 * TILE, TILE + 1500];
                add([4 * TILE, TILE], Event::Shop);
                add([4 * TILE + 500, 2 * TILE + 1200], Event::Travel(Place::Town));
                add([4 * TILE + 1500, TILE + 2700], Event::Talk);
            }
            Place::Dungeon => {
                let n = order.len();
                let pool = q.pool();
                let seed = q.seed as usize;
                // (the disc's list of the floor, from a place of its own in every visit)
                let slot = |i| pool[(seed / 7 + i * 5) % pool.len()];
                add(beside(order[n / 2])?, Event::Encounter(slot(0)));
                add(beside(order[1])?, Event::Pickup(Item::with(Item::STONE, 1)));
                let last = center(order[n - 1]);
                add(if field.ground.shaft(last) { last } else { beside(order[n - 1])? }, Event::Stairs);
                add(spawn, Event::Travel(Place::Town));
                // One more for every five tiles, between the way in and the stairs.
                let more = (n / 5).saturating_sub(1).min(5);
                let tiles = (1..=more).map(|i| n / 4 + i * (n - 2 - n / 4) / more).filter(|&t| t != n / 2 && t > 1);
                for (i, tile) in tiles.enumerate() {
                    add(beside(order[tile])?, Event::Encounter(slot(i + 1)));
                }
            }
        }
        field.sites = sites;
        field.spawn = field.settle(spawn, 0).with_context(|| format!("No room for the hero in {room} at {spawn:?}"))?.0;
        ensure!(field.sites.iter().all(|s| field.valid(s.at)), "Invalid Quest placement {room}");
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
        if !(0..=64 * TILE).contains(&x) || !(0..=64 * TILE).contains(&z) {
            return false;
        }
        let tile = |dx, dz| [(x + dx + TILE / 2) / TILE, (z + dz + TILE / 2) / TILE];
        let corners = [tile(-420, -420), tile(420, -420), tile(420, 420), tile(-420, 420)];
        // (of two tiles that the corners are in, a wall may be between)
        corners.iter().all(|p| self.walkable.contains(p)) && (0..4).all(|i| !self.walls.contains(&edge(corners[i], corners[(i + 1) % 4])))
    }
    /// Where a hero who wants to be at a point is, and how high. None where there is no place.
    pub fn settle(&self, p: Point, y: i32) -> Option<(Point, i32)> {
        let free = self.ground.free(p, y);
        // (between two walls that push to each other)
        let again = self.ground.free(free, y);
        if !self.valid(free) || distance(free, again) > 16 {
            return None;
        }
        // (the original drops the hero into a shaft to change the floor, 0x8009f234; ours asks for the key at its rim)
        let height = self.ground.height(free, y)?;
        (height >= y - ground::RADIUS).then_some((free, height))
    }
    /// How high the ground is at a point, for one who comes from below. Over a shaft it is its rim.
    pub fn height(&self, p: Point) -> i32 {
        if self.ground.shaft(p) {
            0
        } else {
            self.ground.height(p, 0).unwrap_or(0)
        }
    }
    pub fn near(&self, q: &Quest) -> Option<(usize, Event)> {
        self.sites
            .iter()
            .enumerate()
            .filter(|(i, _)| q.place != Place::Dungeon || q.defeated & (1 << i) == 0)
            .map(|(i, s)| (distance(q.pos, s.at), i, s.event))
            .filter(|(d, _, _)| *d <= 2250 * 2250)
            .min_by_key(|a| a.0)
            .map(|(_, i, e)| (i, e))
    }
}
impl Quest {
    pub fn room(&self) -> usize {
        match self.place {
            Place::Palace => 9,
            Place::Inn => 13,
            Place::Town => 26,
            Place::Store => 14,
            Place::Temple => 16,
            Place::Dungeon => match self.dungeon {
                0 => 10,
                1 => 28,
                2 => 23,
                3 => 15,
                4 => 35,
                5 => 19,
                6 => 30,
                _ => [38, 33, 28, 15, 23, 19, 30, 44][usize::from(self.floor / 5).min(7)],
            },
        }
    }
    pub fn walk(&mut self, field: &Field, dx: i32, dz: i32) {
        self.moving = false;
        if dx == 0 && dz == 0 {
            return;
        }
        self.face = [dx.signum(), dz.signum()];
        let amount = if dx != 0 && dz != 0 { 114 } else { 162 };
        for (i, d) in self.face.into_iter().enumerate() {
            if d == 0 {
                continue;
            }
            let mut next = self.pos;
            next[i] += d * amount;
            if let Some((to, height)) = field.settle(next, self.height)
                && to != self.pos
            {
                self.pos = to;
                self.height = height;
                self.moving = true;
            }
        }
    }
    pub fn visit(&mut self, p: Place) {
        self.place = p;
        if p == Place::Store {
            self.pack.restock();
        }
        self.pos = [0; 2];
        self.height = 0;
        self.face = [0, -1];
        self.moving = false;
        self.pending = None;
    }
    pub fn descend(&mut self) {
        if self.place != Place::Dungeon || !self.key || self.finished() || self.boss() || self.pending.is_some() {
            return;
        }
        self.floor += 1;
        if self.dungeon == 4 && self.boss() {
            self.pack.keys |= 1 << self.dungeon;
            self.dungeon += 1;
            self.floor = 0;
            self.visit(Place::Town);
        }
        self.reset();
    }
    pub fn collect(&mut self, index: usize, item: Item) -> bool {
        if index >= 64 || self.defeated & (1 << index) != 0 || !self.pack.insert(item) {
            return false;
        }
        self.defeated |= 1 << index;
        true
    }
    pub fn stones(&self) -> usize {
        usize::from(self.stones) + self.pack.stones()
    }
    /// The damage of what the hero can throw now. A stone has none.
    pub fn missile(&self) -> Option<i32> {
        self.pack.ready().map(|r| r.2).or_else(|| (self.stones() > 0).then_some(0))
    }
    pub fn throw(&mut self) {
        if self.pack.ready().is_some() {
            self.pack.hurl();
        } else if self.stones > 0 {
            self.stones -= 1;
        } else {
            self.pack.throw();
        }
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
    fn held_input_stops_at_an_edge_and_slides_along_it() {
        let field = Field { room: 10, layer: 0, spawn: center([2, 2]), sites: Vec::new(), walkable: BTreeSet::from([[2, 2], [2, 3]]), walls: BTreeSet::new(), ground: flat() };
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
    fn a_wall_between_two_tiles_stops_the_hero() {
        let mut field = Field { room: 10, layer: 0, spawn: center([2, 2]), sites: Vec::new(), walkable: BTreeSet::from([[2, 2], [3, 2]]), walls: BTreeSet::new(), ground: flat() };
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
        assert!(q.key);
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
        for place in [Place::Inn, Place::Town, Place::Temple, Place::Store, Place::Palace] {
            q.visit(place);
            let field = Field::load(&path, &q)?;
            assert!(!field.sites.is_empty());
            walk_to_all_sites(&field, &q);
        }
        q.visit(Place::Dungeon);
        for seed in [12, 111] {
            q.seed = seed;
            for (index, depth) in DEPTH.iter().copied().enumerate() {
                q.dungeon = index;
                for floor in 0..depth {
                    q.floor = floor;
                    let field = Field::load(&path, &q)?;
                    let reachable = component(&field.walkable, &field.walls, field.spawn.map(|n| (n + TILE / 2) / TILE));
                    walk_to_all_sites(&field, &q);
                    let unique: BTreeSet<_> = field.sites.iter().map(|site| site.at).collect();
                    assert_eq!(unique.len(), field.sites.len(), "dungeon {index} floor {floor}");
                    for site in &field.sites {
                        assert!(reachable.contains(&site.at.map(|n| (n + TILE / 2) / TILE)));
                        if let Event::Encounter(id) = site.event {
                            assert!(q.pool().contains(&id));
                        }
                    }
                    assert!(field.sites.iter().any(|s| s.event == Event::Stairs));
                    q.key = false;
                    q.descend();
                    assert_eq!(q.floor, floor);
                }
            }
        }
        Ok(())
    }
}
