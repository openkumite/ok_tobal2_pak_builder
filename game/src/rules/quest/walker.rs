//! How the opponents of a dungeon move about until a fight begins (0x8008dfe0, 0x8008c7f4), and the flame that is all
//! one sees of them (0x80085690).
use super::field::Point;
use crate::rules::{
    burst::{Spark, Width},
    rig::PART,
};
use glam::Vec3;
use ok_tobal2_converter::{quest::TILE, rules::Gait};

/// Towards -z, -x, +z and +x, as the walls of a tile.
pub const WAYS: [Point; 4] = [[0, -1], [-1, 0], [0, 1], [1, 0]];
/// How long a spark of the flame lasts.
const TICKS: usize = 32;
/// How good each way is for a hero to the -x -z, +x -z, -x +z and +x +z (0x800d4b44).
const CHASE: [[u8; 4]; 4] = [[3, 4, 2, 1], [3, 1, 2, 4], [2, 4, 3, 1], [2, 1, 3, 4]];
const HUNT: [[u8; 4]; 4] = [[4, 3, 1, 2], [4, 2, 1, 3], [1, 3, 4, 2], [1, 2, 4, 3]];
const FLEE: [[u8; 4]; 4] = [[2, 1, 3, 4], [2, 4, 3, 1], [3, 1, 2, 4], [3, 4, 2, 1]];

pub fn tile(p: Point) -> Point {
    p.map(|v| (v + TILE / 2).div_euclid(TILE))
}
pub(super) fn random(state: &mut u32) -> u32 {
    *state ^= *state << 13;
    *state ^= *state >> 17;
    *state ^= *state << 5;
    *state >> 8
}

#[derive(Clone, Copy, Debug)]
pub struct Walker {
    pub gait: Gait,
    speed: i32,
    way: usize,
    /// Where it came from into the tile that it turned in last.
    back: usize,
    turned: Point,
    /// Where it was, the latest place first.
    trail: [Point; TICKS],
}
/// What is around the tile of a walker.
pub struct Around {
    /// The ways with a wall.
    pub walls: [bool; 4],
    /// The ways that others are too near to.
    pub taken: [bool; 4],
}
impl Walker {
    pub fn new(gait: Gait, speed: u8, at: Point) -> Self {
        Self { gait, speed: speed.into(), way: 0, back: 0, turned: [-1; 2], trail: [at; TICKS] }
    }
    pub fn speed(&self) -> u8 {
        self.speed as u8
    }
    pub fn walks(&self) -> bool {
        self.gait != Gait::Stands
    }
    /// One tick. It turns only when it is past the middle of a tile.
    pub fn step(&mut self, at: &mut Point, hero: Point, around: &Around, dice: &mut u32) {
        if self.walks() {
            let here = tile(*at);
            let off = [at[0] - here[0] * TILE, at[1] - here[1] * TILE];
            let past = off[0] * WAYS[self.way][0] + off[1] * WAYS[self.way][1] > 0;
            let way = self.choose(here, tile(hero), past, around, dice);
            if past && way != self.way {
                self.back = (self.way + 2) % 4;
                self.turned = here;
                self.way = way;
            }
            for (i, d) in WAYS[self.way].into_iter().enumerate() {
                // (and to the middle of the way it goes on)
                at[i] += if d == 0 { -(off[i] >> 4) } else { d * self.speed };
            }
        }
        self.trail.rotate_right(1);
        self.trail[0] = *at;
    }
    fn choose(&self, here: Point, hero: Point, past: bool, around: &Around, dice: &mut u32) -> usize {
        let back = (self.way + 2) % 4;
        let mut open: Vec<_> = (0..4).filter(|&way| !around.walls[way] && !around.taken[way]).collect();
        if open.is_empty() {
            open.push(back);
        }
        let table = match self.gait {
            Gait::Chases => CHASE,
            Gait::Hunts => HUNT,
            Gait::Flees => FLEE,
            Gait::Wanders | Gait::Stands if past && around.walls[self.way] => return open[random(dice) as usize % open.len()],
            Gait::Wanders | Gait::Stands => return self.way,
        };
        let mut worth = table[usize::from(hero[0] >= here[0]) | usize::from(hero[1] >= here[1]) << 1];
        worth[back] = 0;
        if self.turned == here {
            worth[self.back] = 0;
        }
        // (the first of two that are as good)
        open.into_iter().rev().max_by_key(|&way| worth[way]).unwrap_or(back)
    }
    /// The sparks of the flame, with the point of the map that each hangs over.
    pub fn flame(&self, tick: u32, seed: u32) -> impl Iterator<Item = (Point, Spark)> + '_ {
        self.trail.iter().zip(0u32..).map(move |(&at, age)| {
            let born = tick.wrapping_sub(age);
            let mut state = (born ^ seed << 20).wrapping_mul(0x9e37_79b9) | 1;
            let pitch = ((random(&mut state) % 2048) as f32 - 1024.) * PART;
            let yaw = (random(&mut state) % 4096) as f32 * PART;
            let way = Vec3::new(yaw.sin() * pitch.cos(), pitch.sin(), yaw.cos() * pitch.cos());
            // It goes up and down once in 128 ticks.
            let height = 1228. + 716. * ((born % 128 * 32) as f32 * PART).sin();
            let width = Width::World(819. * (TICKS as f32 - age as f32) / TICKS as f32);
            (at, Spark { at: Vec3::Y * height + way * 8. * age as f32, width, light: 128 })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const OPEN: Around = Around { walls: [false; 4], taken: [false; 4] };
    fn walk(gait: Gait, hero: Point, around: &Around, ticks: usize) -> Point {
        let mut at = [8 * TILE; 2];
        let mut walker = Walker::new(gait, 128, at);
        for _ in 0..ticks {
            walker.step(&mut at, hero.map(|v| v * TILE), around, &mut 1);
        }
        at
    }
    #[test]
    fn a_chaser_comes_and_a_fleeing_one_goes() {
        let start = 8 * TILE;
        for hero in [[2, 14], [14, 14], [2, 2], [14, 2]] {
            let far = |p: Point| (0..2).map(|i| (p[i] - hero[i] * TILE).abs()).sum::<i32>();
            for gait in [Gait::Chases, Gait::Hunts] {
                assert!(far(walk(gait, hero, &OPEN, 100)) < far([start; 2]), "{gait:?} {hero:?}");
            }
            assert!(far(walk(Gait::Flees, hero, &OPEN, 100)) > far([start; 2]), "{hero:?}");
        }
        assert_eq!(walk(Gait::Stands, [2, 14], &OPEN, 100), [start; 2]);
    }
    #[test]
    fn a_wanderer_goes_straight_on_to_a_wall() {
        assert_eq!(walk(Gait::Wanders, [2, 14], &OPEN, 64), [8 * TILE, 6 * TILE]);
        // Only the way back is open: it goes to and fro in its tile.
        let end = Around { walls: [true, true, false, true], taken: [false; 4] };
        let at = walk(Gait::Wanders, [2, 14], &end, 2);
        assert_eq!(at[0], 8 * TILE);
        assert!((at[1] - 8 * TILE).abs() <= 128);
    }
    #[test]
    fn a_flame_shrinks_and_stays_near() {
        let walker = Walker::new(Gait::Stands, 128, [0; 2]);
        let sparks: Vec<_> = walker.flame(500, 3).collect();
        assert_eq!(sparks.len(), 32);
        assert_eq!(sparks[0].1.width, Width::World(819.));
        assert!(sparks.iter().all(|(_, s)| (250. ..2200.).contains(&s.at.y) && s.at.with_y(0.).length() < 256.));
        // A spark goes on where it was, one tick older.
        let next: Vec<_> = walker.flame(501, 3).collect();
        assert!(next[5].1.at.distance(sparks[4].1.at) < 8.1);
    }
}
