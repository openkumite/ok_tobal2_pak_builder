//! What stops and what carries the hero in a room: the solids of its floors and walls (0x80088c24, 0x80087890).
use super::field::Point;
use anyhow::Result;
use ok_tobal2_converter::quest::{self, turned, Floor, Scene, Solid, TILE};
use std::collections::{BTreeMap, BTreeSet};

/// How far a body stays from a wall, and how high it can step.
pub const RADIUS: i32 = 512;

/// One gate, on a side of a tile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Gate {
    pub tile: Point,
    pub side: u8,
    /// How high it hangs.
    pub height: i32,
    shut: bool,
}
impl Gate {
    /// No gate is seen from this height on.
    pub const UP: i32 = 3072;
    /// A falling gate stops a body at once.
    fn sill(&self) -> i32 {
        if self.shut {
            0
        } else {
            self.height
        }
    }
}
/// The gates that are not open: some shut a room while an opponent fights in it (0x8008c19c), and some the way on until
/// it is beaten.
#[derive(Clone, Debug, Default)]
pub struct Gates {
    pub all: Vec<Gate>,
    /// The tiles of the room behind them, if one is closed.
    room: BTreeSet<Point>,
}
impl Gates {
    /// A gate falls from above, or rises.
    pub fn set(&mut self, (tile, side): (Point, u8), shut: bool) {
        match self.all.iter_mut().find(|g| (g.tile, g.side) == (tile, side)) {
            Some(gate) => gate.shut = shut,
            None if shut => self.all.push(Gate { tile, side, height: Gate::UP, shut }),
            None => {}
        }
    }
    /// All that fall are down.
    pub fn settle(&mut self) {
        self.all.iter_mut().filter(|g| g.shut).for_each(|g| g.height = 0);
    }
    /// Only these tiles are drawn.
    pub fn close(&mut self, room: BTreeSet<Point>) {
        self.room = room;
    }
    /// Whether a tile is drawn: while a room is closed, only those of the room are (0x8008bfb4, 0x8008af40).
    pub fn shows(&self, tile: Point) -> bool {
        self.room.is_empty() || self.room.contains(&tile)
    }
    pub fn open(&mut self) {
        self.room.clear();
        self.all.iter_mut().for_each(|g| g.shut = false);
    }
    pub fn has(&self, tile: Point, side: u8) -> bool {
        self.all.iter().any(|g| (g.tile, g.side) == (tile, side))
    }
    /// One tick (0x80090614).
    pub fn step(&mut self) {
        self.all.iter_mut().for_each(|g| g.height = if g.shut { (g.height - 102).max(0) } else { g.height + 20 });
        self.all.retain(|g| g.height <= Gate::UP);
    }
}

#[derive(Debug, Default)]
pub struct Ground {
    /// By tile, about its middle.
    tiles: BTreeMap<Point, Vec<Solid>>,
    /// The tiles that are higher or lower with all they have.
    rises: BTreeMap<Point, i32>,
    /// The solids of a gate, on the side of -z. Empty where the map has none.
    gate: Vec<Solid>,
    pub gates: Gates,
}
/// The mesh of the gates of a map, in the list of the walls (0x80069c94).
pub fn gate(scene: &Scene<'_>) -> Option<usize> {
    scene.header.get(92).copied().filter(|&n| n != 0).map(usize::from)
}
/// Half a tile towards -z. The mesh of a gate lies about its own middle.
fn aside(solid: &Solid) -> Solid {
    let mut solid = solid.clone();
    let by = TILE / 2;
    match &mut solid {
        Solid::Level(_) => {}
        // (to keep the distance to a plane, its offset takes the way back)
        Solid::Face { corners, normal, offset, .. } => {
            corners.iter_mut().for_each(|c| c[2] -= by);
            *offset += (by * normal[2]) >> 12;
        }
        Solid::Slab { corner, normal, offset, .. } => {
            corner[2] -= by;
            *offset += (by * normal[2]) >> 12;
        }
        Solid::Side { middle, .. } => middle[2] -= by,
    }
    solid
}
fn dot(a: [i32; 3], b: [i32; 3]) -> i64 {
    (0..3).map(|i| i64::from(a[i]) * i64::from(b[i])).sum()
}
fn turn(solid: &Solid, turns: u8) -> Solid {
    let around = |p| turned(p, turns);
    match solid.clone() {
        Solid::Level(y) => Solid::Level(y),
        Solid::Face { corners, normal, offset, rise } => Solid::Face { corners: corners.into_iter().map(around).collect(), normal: around(normal), offset, rise },
        Solid::Slab { corner, size, normal, offset } => {
            let [a, b] = [corner, [corner[0] + size[0], corner[1], corner[2] + size[1]]].map(around);
            let size = [(a[0] - b[0]).abs(), (a[2] - b[2]).abs()];
            Solid::Slab { corner: [a[0].min(b[0]), corner[1], a[2].min(b[2])], size, normal: around(normal), offset }
        }
        Solid::Side { axis, middle, up, half } => {
            let mut front = [0; 3];
            front[axis] = if up { 1 } else { -1 };
            let front = around(front);
            let axis = if front[0] != 0 { 0 } else { 2 };
            Solid::Side { axis, middle: around(middle), up: front[axis] > 0, half }
        }
    }
}
/// Whether a point of the plane of a polygon is in it.
fn within(corners: &[[i32; 3]], normal: [i32; 3], p: [i32; 3]) -> bool {
    let sides = (0..corners.len()).map(|i| {
        let (a, b) = (corners[i], corners[(i + 1) % corners.len()]);
        let [u, v] = [[b[0] - a[0], b[1] - a[1], b[2] - a[2]], [p[0] - a[0], p[1] - a[1], p[2] - a[2]]].map(|v| v.map(i64::from));
        let cross = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
        (0..3).map(|i| cross[i] * i64::from(normal[i])).sum::<i64>().signum()
    });
    let (mut plus, mut minus) = (false, false);
    for side in sides {
        plus |= side > 0;
        minus |= side < 0;
    }
    !(plus && minus)
}
/// Where a solid pushes a body whose middle is at a point.
fn push(solid: &Solid, p: [i32; 3]) -> Option<[i32; 3]> {
    match *solid {
        Solid::Face { ref corners, normal, offset, rise } => {
            // (steps and slopes are no walls)
            if !(-2908..=2048).contains(&normal[1]) || rise <= RADIUS {
                return None;
            }
            let distance = (dot(p, normal) >> 12) as i32 + offset;
            let moved = |by: i32| [0, 1, 2].map(|i| p[i] - ((i64::from(by) * i64::from(normal[i])) >> 12) as i32);
            (distance.abs() < RADIUS && within(corners, normal, moved(distance))).then(|| moved(distance - RADIUS))
        }
        Solid::Side { axis, middle, up, half: [height, width] } => {
            let [ahead, above, beside] = [axis, 1, 2 - axis].map(|i| p[i] - middle[i]);
            if height <= RADIUS / 2 || ahead.abs() >= RADIUS || beside.abs() > width || above > height + 307 || above < -height - 204 {
                return None;
            }
            let mut to = p;
            to[axis] = middle[axis] + if up { RADIUS } else { -RADIUS };
            Some(to)
        }
        _ => None,
    }
}
/// The height of a solid to stand on, over or under a point.
fn top(solid: &Solid, [x, _, z]: [i32; 3]) -> Option<i32> {
    let (normal, offset) = match *solid {
        Solid::Level(y) => return Some(y),
        Solid::Slab { corner, size, normal, offset } if (0..=size[0]).contains(&(x - corner[0])) && (0..=size[1]).contains(&(z - corner[2])) => (normal, offset),
        Solid::Face { ref corners, normal, offset, .. } => {
            let flat = |p: [i32; 3]| [p[0], 0, p[2]];
            let corners: Vec<_> = corners.iter().copied().map(flat).collect();
            if !within(&corners, [0, 1, 0], [x, 0, z]) {
                return None;
            }
            (normal, offset)
        }
        _ => return None,
    };
    (normal[1] > 0).then(|| (-(dot([x, 0, z], normal) + (i64::from(offset) << 12)) / i64::from(normal[1])) as i32)
}
impl Ground {
    /// The game takes the solids of the coarsest meshes too.
    pub fn new(geometry: &[u8], scene: &Scene<'_>, floor: &Floor<'_>) -> Result<Self> {
        let lists = [quest::solids(geometry, 0)?, quest::solids(geometry, 1)?];
        let (mut tiles, mut rises) = (BTreeMap::new(), BTreeMap::new());
        for tile in floor.tiles() {
            let walls = (0..4).map(|i| (1, tile.walls[usize::from(i)], i)).filter(|w| w.1 != 0);
            let mut solids = Vec::new();
            for (layer, id, turns) in [(0, tile.floor, tile.turn)].into_iter().chain(walls) {
                let mesh = scene.resolve(layer, id, 0).and_then(|i| lists[layer].get(i));
                solids.extend(mesh.into_iter().flatten().map(|s| turn(s, turns)));
            }
            let at = [tile.x as i32, tile.y as i32];
            tiles.insert(at, solids);
            if tile.rise != 0 {
                rises.insert(at, tile.rise);
            }
        }
        let gate = gate(scene).and_then(|i| lists[1].get(i)).into_iter().flatten().map(aside).collect();
        Ok(Self { tiles, rises, gate, gates: Gates::default() })
    }
    pub fn has_gates(&self) -> bool {
        !self.gate.is_empty()
    }
    #[cfg(test)]
    pub fn level<const N: usize>(tiles: [Point; N]) -> Self {
        Self { tiles: tiles.map(|t| (t, vec![Solid::Level(0)])).into(), ..Self::default() }
    }
    /// The tile of a point and the point about its middle.
    fn local([x, z]: Point) -> (Point, Point) {
        let tile = [x, z].map(|v| (v + TILE / 2).div_euclid(TILE));
        (tile, [x - tile[0] * TILE, z - tile[1] * TILE])
    }
    /// How much higher all of a tile is.
    fn rise(&self, tile: &Point) -> i32 {
        self.rises.get(tile).copied().unwrap_or(0)
    }
    /// Out of the walls of the tile and of those next to it.
    pub fn free(&self, mut p: Point, y: i32) -> Point {
        let half = TILE / 2;
        let near = [[0, 0], [0, -half], [0, half], [-half, 0], [half, 0]].map(|[x, z]| Self::local([p[0] + x, p[1] + z]).0);
        for (i, tile) in near.iter().enumerate() {
            if near[..i].contains(tile) {
                continue;
            }
            let base = tile.map(|v| v * TILE);
            // (the game tests a point a radius over the feet, 0x8009ded0: so the rim of a platform is no wall for who stands on it)
            for solid in self.tiles.get(tile).into_iter().flatten() {
                if let Some(to) = push(solid, [p[0] - base[0], y + RADIUS - self.rise(tile), p[1] - base[1]]) {
                    p = [to[0] + base[0], to[2] + base[1]];
                }
            }
            for gate in self.gates.all.iter().filter(|g| g.tile == *tile) {
                for solid in &self.gate {
                    if let Some(to) = push(&turn(solid, gate.side), [p[0] - base[0], y + RADIUS - gate.sill(), p[1] - base[1]]) {
                        p = [to[0] + base[0], to[2] + base[1]];
                    }
                }
            }
        }
        p
    }
    /// Whether there is a hole at a point, as over stairs that lead down.
    pub fn shaft(&self, p: Point) -> bool {
        self.height(p, 0).is_some_and(|h| h < -RADIUS)
    }
    /// The highest ground that feet at a height can step on, or else the lowest above.
    pub fn height(&self, p: Point, y: i32) -> Option<i32> {
        let (tile, [x, z]) = Self::local(p);
        let rise = self.rise(&tile);
        let tops = || self.tiles.get(&tile).into_iter().flatten().filter_map(move |s| Some(top(s, [x, y - rise, z])? + rise));
        tops().filter(|&h| h <= y + RADIUS).max().or_else(|| tops().min())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn wall(axis: usize, at: i32, up: bool) -> Solid {
        let mut middle = [0, 1638, 0];
        middle[axis] = at;
        Solid::Side { axis, middle, up, half: [1638, 2048] }
    }
    fn ground(solids: Vec<Solid>) -> Ground {
        Ground { tiles: BTreeMap::from([([0, 0], solids)]), ..Ground::default() }
    }
    #[test]
    fn a_wall_pushes_to_its_front_and_lets_slide_along_it() {
        let g = ground(vec![wall(2, -2048, true)]);
        assert_eq!(g.free([300, -1900], 0), [300, -1536]);
        assert_eq!(g.free([300, -1000], 0), [300, -1000]);
        // (from the tile behind it too)
        assert_eq!(g.free([300, -2200], 0), [300, -1536]);
        for turns in 0..4 {
            let turned_wall = turn(&wall(2, -2048, true), turns);
            let expected = [wall(2, -2048, true), wall(0, -2048, true), wall(2, 2048, false), wall(0, 2048, false)];
            assert_eq!(turned_wall, expected[usize::from(turns)]);
        }
    }
    #[test]
    fn a_step_is_climbed_and_a_bed_is_not() {
        let slab = |y| Solid::Slab { corner: [0, y, -2048], size: [2048, 4096], normal: [0, 4096, 0], offset: -y };
        let g = ground(vec![Solid::Level(0), slab(400)]);
        assert_eq!(g.height([1000, 0], 0), Some(400));
        assert_eq!(g.height([-1000, 0], 400), Some(0));
        let low = ground(vec![Solid::Level(0), slab(900)]);
        assert_eq!(low.height([1000, 0], 0), Some(0));
        assert_eq!(low.height([5000, 0], 0), None);
    }
    #[test]
    fn the_rim_of_a_platform_is_a_wall_only_from_below() {
        let g = ground(vec![Solid::Side { axis: 2, middle: [0, -512, 0], up: true, half: [512, 2048] }]);
        assert_eq!(g.free([0, 100], 0), [0, 100]);
        assert_eq!(g.free([0, 100], -1024), [0, 512]);
    }
    #[test]
    fn a_gate_stops_at_once_when_it_falls_and_until_it_is_high_enough() {
        let mut g = ground(vec![Solid::Level(0)]);
        g.gate = vec![aside(&wall(2, 0, true))];
        assert_eq!(g.free([300, -1900], 0), [300, -1900]);
        g.gates.set(([0, 0], 0), true);
        for _ in 0..32 {
            assert_eq!(g.free([300, -1900], 0), [300, -1536]);
            g.gates.step();
        }
        assert_eq!(g.gates.all[0].height, 0);
        g.gates.open();
        let ticks = (0..400).take_while(|_| {
            g.gates.step();
            g.free([300, -1900], 0) != [300, -1900]
        });
        assert_eq!(ticks.count(), 35);
        for _ in 0..154 {
            g.gates.step();
        }
        assert!(g.gates.all.is_empty());
    }
    #[test]
    fn a_slanted_wall_keeps_its_distance() {
        let n = 2896;
        let corners = vec![[-2048, 0, 2048], [2048, 0, -2048], [2048, 3000, -2048], [-2048, 3000, 2048]];
        let g = ground(vec![Solid::Face { corners, normal: [n, 0, n], offset: 0, rise: 3000 }]);
        let [x, z] = g.free([100, 100], 10);
        assert!((x - 362).abs() < 3 && (z - 362).abs() < 3, "{x} {z}");
        assert_eq!(g.free([600, 600], 10), [600, 600]);
    }
}
