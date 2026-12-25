//! The floors of a dungeon that are made anew for every visit (0x800aa414). A map brings 25 rooms of 3 by 3 tiles; a
//! floor has 16 of them, joined by one tile between each two that have a way.
use super::field::Point;
use anyhow::{ensure, Result};
use ok_tobal2_converter::{
    quest::{Floor, TILE},
    rules::{Level, Thing, Wave},
};

/// Tiles of a side of a floor, and bytes of a tile.
const SIDE: usize = 16;
const TILE_BYTES: usize = 17;
/// Rooms in a row, on a floor and in the list of the map.
const ROOMS: usize = 4;
const LIST: usize = 5;
/// The tile with the hole that leads down.
pub const SHAFT: u8 = 1;
/// Ways that are added to those that join all rooms.
const LOOPS: usize = 7;
/// Towards -z, -x, +z and +x, as the walls of a tile.
const WAYS: [[i32; 2]; 4] = [[0, -1], [-1, 0], [0, 1], [1, 0]];

/// Which rooms can stand for each other, by the bits of their ways (0x800df9a0).
fn shape(ways: u8) -> Option<u8> {
    Some(match ways & 15 {
        0 => return None,
        1 | 2 | 4 | 8 => 0,
        5 | 10 => 1,
        3 | 6 | 9 | 12 => 2,
        15 => 4,
        _ => 3,
    })
}
/// The quarter turns from a room with these ways to another of its shape.
fn turns(from: u8, to: u8) -> usize {
    // (bit i goes to bit i + 1)
    let turned = |n: usize| (from << n | from >> (4 - n)) & 15;
    (0..4).find(|&n| turned(n) == to).unwrap_or(0)
}

struct Dice(u32);
impl Dice {
    /// A number below `n`.
    fn roll(&mut self, n: usize) -> usize {
        self.0 = self.0.wrapping_mul(1664525).wrapping_add(1013904223);
        ((self.0 >> 20) as usize * n) >> 12
    }
    fn take<T>(&mut self, list: &mut Vec<T>) -> Option<T> {
        (!list.is_empty()).then(|| list.remove(self.roll(list.len())))
    }
}
/// The room on the other side of a way.
fn beyond(room: usize, way: usize) -> Option<usize> {
    let [x, y] = [room % ROOMS, room / ROOMS].map(|v| v as i32);
    let [x, y] = [x + WAYS[way][0], y + WAYS[way][1]];
    let inside = 0..ROOMS as i32;
    (inside.contains(&x) && inside.contains(&y)).then_some((y * ROOMS as i32 + x) as usize)
}
/// The ways of each room (0x800a7cf0).
fn ways(dice: &mut Dice) -> [u8; ROOMS * ROOMS] {
    let mut all = [0u8; ROOMS * ROOMS];
    let join = |all: &mut [u8; 16], room: usize, way: usize, next: usize| {
        all[room] |= 1 << way;
        all[next] |= 1 << ((way + 2) % 4);
    };
    let mut path = vec![dice.roll(all.len())];
    while let Some(&room) = path.last() {
        let mut open: Vec<_> = (0..4).filter_map(|way| beyond(room, way).map(|next| (way, next))).filter(|&(_, next)| all[next] == 0).collect();
        match dice.take(&mut open) {
            Some((way, next)) => {
                join(&mut all, room, way, next);
                path.push(next);
            }
            None => {
                path.pop();
            }
        }
    }
    let mut more = LOOPS;
    while more > 0 {
        let (room, way) = (dice.roll(all.len()), dice.roll(3));
        if let Some(next) = beyond(room, way) {
            join(&mut all, room, way, next);
            more -= 1;
        }
    }
    all
}

/// Something of the script and where it stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Placed {
    pub tile: Point,
    pub thing: Thing,
    /// How many opponents have to be beaten before it is there.
    pub after: usize,
}
#[derive(Debug)]
pub struct Maze {
    pub cells: Vec<u8>,
    pub things: Vec<Placed>,
}
fn at(x: usize, y: usize) -> usize {
    (y * SIDE + x) * TILE_BYTES
}
/// The middle tile of a room.
fn middle(room: usize) -> Point {
    [room % ROOMS, room / ROOMS].map(|v| (v * 4 + 1) as i32)
}
/// The room of a floor that a point is in, or beside.
pub fn room_of([x, z]: Point) -> usize {
    let [x, y] = [x, z].map(|v| ((v + TILE / 2).div_euclid(TILE) / 4).clamp(0, ROOMS as i32 - 1) as usize);
    y * ROOMS + x
}
pub fn entry(room: usize) -> Point {
    middle(room % (ROOMS * ROOMS))
}
impl Maze {
    /// `entry` is the room below the hole that the hero fell through, which stays empty, and `beaten` the number of
    /// opponents that are beaten already.
    pub fn new(rooms: &Floor<'_>, level: &Level, entry: usize, beaten: usize, seed: u32) -> Result<Self> {
        ensure!([rooms.width, rooms.height] == [SIDE; 2], "Unknown list of Quest rooms");
        let mut dice = Dice(seed);
        let ways = ways(&mut dice);
        let mut maze = Self { cells: tiles(rooms.cells, &ways, &mut dice)?, things: Vec::new() };
        maze.furnish(level, entry, &mut dice);
        for placed in maze.things.iter().filter(|t| !matches!(t.thing, Thing::Opponent(_)) && t.after <= beaten) {
            let [x, y] = placed.tile.map(|v| v as usize);
            maze.cells[at(x, y)] = SHAFT;
        }
        Ok(maze)
    }
    /// Everybody has a room of their own. Who comes later stands anywhere else.
    fn furnish(&mut self, level: &Level, entry: usize, dice: &mut Dice) {
        let mut free: Vec<_> = (0..ROOMS * ROOMS).filter(|&room| room != entry).collect();
        let mut area = 2;
        let mut count = 0;
        let most = usize::from(level.most);
        for &thing in &level.things {
            let opponent = matches!(thing, Thing::Opponent(_));
            if opponent && count >= most {
                continue;
            }
            let Some(room) = dice.take(&mut free) else { break };
            let tile = middle(room);
            if opponent {
                count += 1;
                for y in tile[1] - 1..=tile[1] + 1 {
                    for x in tile[0] - 1..=tile[0] + 1 {
                        let area_of = &mut self.cells[at(x as usize, y as usize) + 15];
                        *area_of = *area_of & 0xc0 | area;
                    }
                }
                area += 1;
            }
            self.things.push(Placed { tile, thing, after: 0 });
        }
        let taken: Vec<_> = self.things.iter().map(|t| t.tile).chain([middle(entry)]).collect();
        let mut tiles: Vec<Point> = (0..SIDE * SIDE)
            .map(|i| [(i % SIDE) as i32, (i / SIDE) as i32])
            .filter(|&[x, y]| {
                let cell = at(x as usize, y as usize);
                self.cells[cell] != 0 && self.cells[cell + 15] & 63 == 1 && taken.iter().all(|t| (t[0] - x).abs() > 1 || (t[1] - y).abs() > 1)
            })
            .collect();
        // (none stands where a hole may come)
        tiles.retain(|t| free.iter().all(|&room| middle(room) != *t));
        let mut after = match level.wave {
            Wave::Never => return,
            Wave::Cleared => count,
            Wave::Every(n) => usize::from(n.max(1)),
        };
        // (one who is not there yet cannot be beaten)
        while after <= count {
            let mut later = level.later.clone();
            for _ in 0..level.more {
                let Some(thing) = dice.take(&mut later) else { break };
                let tile = match thing {
                    Thing::Opponent(_) if count >= most => continue,
                    Thing::Opponent(_) => dice.take(&mut tiles),
                    _ => dice.take(&mut free).map(middle),
                };
                let Some(tile) = tile else { continue };
                count += usize::from(matches!(thing, Thing::Opponent(_)));
                self.things.push(Placed { tile, thing, after });
            }
            match level.wave {
                Wave::Every(n) if count < most => after += usize::from(n.max(1)),
                _ => break,
            }
        }
    }
}
/// Puts a room of the list for each room of the floor, and the tiles between them (0x800a8a14).
fn tiles(list: &[u8], ways: &[u8; ROOMS * ROOMS], dice: &mut Dice) -> Result<Vec<u8>> {
    let tile = |x: usize, y: usize| &list[at(x, y)..][..TILE_BYTES];
    // (a room has a way where its tile in the middle of a side has no wall)
    let sides = [(1, 0), (0, 1), (1, 2), (2, 1)];
    let exits = |room: usize| {
        let [x, y] = [room % LIST * 3, room / LIST * 3];
        let open = |(way, &(dx, dy)): (usize, &(usize, usize))| {
            let tile = tile(x + dx, y + dy);
            u8::from(tile[0] != 0 && tile[1 + way] == 0) << way
        };
        sides.iter().enumerate().map(open).sum::<u8>()
    };
    let exits: Vec<u8> = (0..LIST * LIST).map(exits).collect();
    let mut cells = vec![0; SIDE * SIDE * TILE_BYTES];
    let between = tile(0, 0);
    for (room, &ways) in ways.iter().enumerate() {
        let [left, top] = [room % ROOMS * 4, room / ROOMS * 4];
        let fits: Vec<_> = (0..exits.len()).filter(|&i| shape(exits[i]) == shape(ways) && exits[i] != 0).collect();
        ensure!(!fits.is_empty(), "No Quest room with the ways {ways:#06b}");
        let from = fits[dice.roll(fits.len())];
        let turn = turns(exits[from], ways);
        for y in 0..3 {
            for x in 0..3 {
                let source = tile(from % LIST * 3 + x, from / LIST * 3 + y);
                if source[0] == 0 {
                    continue;
                }
                let [to_x, to_y] = match turn {
                    0 => [x, y],
                    1 => [y, 2 - x],
                    2 => [2 - x, 2 - y],
                    _ => [2 - y, x],
                };
                let target = &mut cells[at(left + to_x, top + to_y)..][..TILE_BYTES];
                target[0] = source[0];
                for wall in 0..4 {
                    target[1 + (wall + turn) % 4] = source[1 + wall];
                }
                target[15] = ((usize::from(source[15] >> 6) + turn) as u8 & 3) << 6 | 1;
            }
        }
        for way in [2, 3] {
            if ways >> way & 1 == 0 {
                continue;
            }
            let [x, y] = if way == 2 { [left + 1, top + 3] } else { [left + 3, top + 1] };
            let target = &mut cells[at(x, y)..][..TILE_BYTES];
            target[0] = between[0];
            for wall in [(way + 1) % 2, (way + 1) % 2 + 2] {
                target[1 + wall] = between[1 + wall];
            }
            target[15] = ((usize::from(between[15] >> 6) + way % 2) as u8 & 3) << 6 | 1;
        }
    }
    // Some walls look different on some sides (0x800a8cc8).
    let mut looks = Vec::new();
    for y in 0..3 {
        for side in 0..4 {
            looks.push((side, tile(1, y)[1 + side], tile(2, y)[1 + side]));
        }
    }
    for cell in cells.as_chunks_mut::<TILE_BYTES>().0 {
        for side in 0..4 {
            let wall = &mut cell[1 + side];
            if let Some(look) = looks.iter().find(|look| look.0 == side && look.1 == *wall && *wall != 0) {
                *wall = look.2;
            }
        }
    }
    Ok(cells)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;
    #[test]
    fn a_way_goes_both_ways_and_joins_all_rooms() {
        for seed in 0..500 {
            let all = ways(&mut Dice(seed));
            let mut seen = BTreeSet::from([0]);
            let mut todo = vec![0];
            while let Some(room) = todo.pop() {
                for way in 0..4 {
                    if all[room] >> way & 1 != 0 {
                        let next = beyond(room, way).unwrap();
                        assert_ne!(all[next] >> ((way + 2) % 4) & 1, 0);
                        if seen.insert(next) {
                            todo.push(next);
                        }
                    }
                }
            }
            assert_eq!(seen.len(), 16);
        }
    }
    #[test]
    fn rooms_turn_to_the_ways_they_need() {
        // (as the table 0x800df9b0 says)
        let turn = [0, 0, 1, 0, 2, 0, 1, 0, 3, 3, 1, 3, 2, 2, 1, 0];
        for from in 1..16u8 {
            for to in 1..16u8 {
                if shape(from) == shape(to) {
                    let n = turns(from, to);
                    assert_eq!((from << n | from >> (4 - n)) & 15, to);
                    if ![5, 10, 15].contains(&from) {
                        assert_eq!(n, (turn[usize::from(to)] + 4 - turn[usize::from(from)]) % 4, "{from} {to}");
                    }
                }
            }
        }
    }
}
