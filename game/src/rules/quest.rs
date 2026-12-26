//! Native Tobal 2 progression. Catalog slots 0..9 are starters, 10..14
//! bosses and 15..199 correspond to Quest numbers 1..185. Acquiring data,
//! seeing an opponent and earning control are separate operations.
use super::fight::{HEALTH, PLAYABLE, QUEST_START, SECOND, STARTERS};
use crate::movie;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

pub mod board;
pub mod eye;
pub mod field;
pub mod ground;
pub mod items;
pub mod light;
mod maze;
pub mod walker;
pub mod world;
use field::{Place, Point};
use items::Rival;
use items::{Item, Pack};
pub use ok_tobal2_converter::replay::BATTLE_ARENAS as STAGES;
use ok_tobal2_converter::rules::Enemy;
use world::Story;

pub const fn monster(number: usize) -> usize {
    QUEST_START - 1 + number
}
pub const DUNGEONS: [&str; 8] = ["PRACTICE", "PYRAMID", "DESERT SHIP", "MINE 1", "MINI MINE", "MINE 2", "CASTLE", "FINAL CAVE"];
const DEPTH: [u8; 8] = [5, 8, 5, 5, 2, 7, 13, 38];
const PSYCHO: [usize; 10] = [170, 171, 172, 176, 175, 174, 173, 177, 178, 179];
pub const LEVELS: [&str; 3] = ["EASY", "NORMAL", "HARD"];
pub const CLOCK: [u8; 6] = [15, 30, 40, 60, 99, 0];

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Progress {
    pub controlled: BTreeSet<usize>,
    pub seen: BTreeSet<usize>,
    pub endings: [u16; 3],
    pub difficulty: usize,
    pub rounds: u8,
    pub clock: usize,
    pub mono: bool,
    pub recovery: u8,
    pub quest: Option<Quest>,
    pub replays: u32,
    pub watched: u32,
    pub demos: u32,
    pub monster_vs: bool,
    pub replay: Option<Replay>,
    /// The best times of a tournament.
    pub times: Vec<crate::times::Time>,
    /// The movies seen, a bit for each.
    pub movies: u32,
    /// What the buttons of both players do.
    pub buttons: [crate::setup::Buttons; 2],
    /// How far the picture is moved to the right and down.
    pub shift: [i32; 2],
}
impl Default for Progress {
    fn default() -> Self {
        Self {
            controlled: BTreeSet::new(),
            seen: BTreeSet::new(),
            endings: [0; 3],
            difficulty: 1,
            rounds: 2,
            clock: 3,
            mono: false,
            recovery: 0,
            quest: None,
            replays: 0,
            watched: 0,
            demos: 0,
            monster_vs: false,
            replay: None,
            times: crate::times::first(),
            movies: 0,
            buttons: [crate::setup::PLAIN; 2],
            shift: [0; 2],
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Replay {
    #[serde(default = "first_arena")]
    pub arena: usize,
    pub slots: [usize; 2],
    pub costumes: [bool; 2],
    pub frames: Vec<u16>,
    /// From which frame on which of the two hold the jump button, a bit each.
    #[serde(default)]
    pub jumps: Vec<(u32, u8)>,
    pub limit: u32,
    pub health: [i32; 2],
    #[serde(default)]
    pub sudden: bool,
}
fn first_arena() -> usize {
    632
}
impl Progress {
    pub fn sanitize(&mut self) {
        self.difficulty = self.difficulty.min(2);
        self.clock = self.clock.min(CLOCK.len() - 1);
        self.rounds = self.rounds.clamp(1, 5);
        self.recovery = self.recovery.min(5);
        for buttons in self.buttons.iter_mut().filter(|b| !crate::setup::valid(b)) {
            *buttons = crate::setup::PLAIN;
        }
        self.shift = crate::setup::shifted(self.shift, kumite_sdk::Key::Start);
        if !crate::times::valid(&self.times) {
            self.times = crate::times::first();
        }
        self.controlled.retain(|id| (10..PLAYABLE).contains(id));
        self.seen.retain(|id| (QUEST_START..PLAYABLE).contains(id));
        if let Some(q) = &mut self.quest
            && !q.native_health
            && q.hp <= 100
        {
            q.hp = (i32::from(q.hp) * HEALTH / 100) as u16;
            q.native_health = true;
        }
        // Preserve health recorded by older VS tapes. Adapting it would
        // change their ending tick. Only new rounds use the larger gauge.
        if let Some(r) = &mut self.replay
            && !STAGES.contains(&r.arena)
        {
            r.arena = 632;
        }
        if let Some(q) = &mut self.quest {
            q.pack.sanitize();
            q.begin();
            if !q.terrain {
                q.defeated = 0;
                q.cell = 0;
                q.pos = [0; 2];
                q.terrain = true;
                q.pack = Pack::new(q.seed);
            }
            // (the stones of old saves had a place of their own)
            let stones = std::mem::take(&mut q.stones);
            if stones > 0 {
                q.pack.keep(items::Item::with(items::Item::STONE, stones.min(99) as i8));
            }
            q.face = q.face.map(|v| v.clamp(-eye::ROUND, eye::ROUND));
            if q.face == [0, 0] {
                q.face = [0, -1];
            }
            if q.pending.is_some_and(|id| !(QUEST_START..PLAYABLE).contains(&id) && !q.boss()) {
                q.pending = None;
            }
        }
        if let Some(q) = &mut self.quest {
            if !q.valid() {
                q.fail();
            }
            if let Some(saved) = &mut q.saved {
                saved.pack.sanitize();
                saved.begin();
                saved.saved = None;
            } else {
                // (saved before the priest did it)
                q.save();
            }
        }
        if self.quest.as_ref().is_some_and(|q| !q.valid() || !q.saved.as_ref().is_some_and(|s| s.valid())) {
            self.quest = None;
        }
        if self
            .replay
            .as_ref()
            .is_some_and(|r| r.health.iter().any(|hp| !(1..=HEALTH).contains(hp)) || r.limit > 99 * SECOND || r.frames.is_empty() || r.frames.len() > 36000 || r.slots.iter().any(|&id| id >= PLAYABLE))
        {
            self.replay = None;
        }
    }
    pub fn available(&self, slot: usize) -> bool {
        slot < STARTERS.len() || (slot < PLAYABLE && self.controlled.contains(&slot))
    }
    // SLPM-86033 increments the save and playback bytes before comparing
    // against 0x65 at 0x8006f134 and 0x80070aa8. Both start at zero.
    pub fn save_replay(&mut self, replay: Replay) {
        self.monster_vs |= replay.slots.iter().any(|&id| id >= QUEST_START);
        self.replay = Some(replay);
        self.replays = self.replays.saturating_add(1);
        if self.replays >= 101 {
            self.controlled.insert(monster(157));
        }
    }
    pub fn play_replay(&mut self) {
        if self.replay.is_none() {
            return;
        }
        self.watched = self.watched.saturating_add(1);
        if self.watched >= 101 {
            self.controlled.insert(monster(158));
        }
    }
    pub fn finish_demo(&mut self) {
        // ALLBIN 1108 has 14 groups of length-prefixed replays.
        const TOTAL: u32 = 8 + 9 + 6 + 8 + 9 + 9 + 8 + 8 + 8 + 6 + 7 + 6 + 7 + 7;
        self.demos = self.demos.saturating_add(1);
        if self.demos >= TOTAL {
            self.controlled.insert(monster(136));
        }
    }
    pub fn clear_tournament(&mut self, slot: usize, continued: bool) {
        if !self.available(slot) {
            return;
        }
        let difficulty = self.difficulty.min(2);
        self.controlled.insert([10, 12, 11][difficulty]);
        if !continued {
            self.controlled.insert(monster([180, 14, 64][difficulty]));
        }
        if slot >= QUEST_START {
            self.controlled.insert(monster([140, 127, 21][difficulty]));
        }
        if slot < 10 {
            self.endings[difficulty] |= 1 << slot;
            if self.endings[difficulty] & 1023 == 1023 {
                self.controlled.insert(monster(28 + difficulty));
            }
        }
    }
    pub fn encounter(&mut self, slot: usize) {
        if (QUEST_START..PLAYABLE).contains(&slot) {
            self.seen.insert(slot);
        }
    }
    /// The life at which a stone catches an opponent: a quarter of what it had (0x800943c4).
    pub fn weak(rival: Option<&Enemy>) -> i32 {
        rival.map_or(HEALTH, |e| e.life.into()) / 4
    }
    /// A stone caught an opponent that had this life left.
    pub fn capture(&mut self, slot: usize, hp: i32, remaining: i32, at: Option<Point>) -> bool {
        let Some(q) = &self.quest else { return false };
        if remaining <= 0 || !(1..=Self::weak(q.opponent().as_ref().map(|r| &r.enemy))).contains(&hp) {
            return false;
        }
        if q.enemy() != Some(slot) || slot < QUEST_START {
            return false;
        }

        self.seen.insert(slot);
        self.controlled.insert(slot);
        self.victory(slot, remaining, at);
        true
    }
    /// Advance a cleared encounter once. Boss rewards require the last
    /// opponent of the encounter, including both phases in the Castle.
    /// What the opponent leaves lies at `at`, or is the hero's at once.
    pub fn victory(&mut self, slot: usize, remaining: i32, at: Option<Point>) {
        let Some(q) = &mut self.quest else { return };
        if remaining <= 0 || q.enemy() != Some(slot) {
            return;
        }
        q.hp = remaining.clamp(1, i32::from(q.pack.max_hp)) as u16;
        q.pending = None;
        if q.levels() {
            q.experience = q.experience.saturating_add(1);
            q.found = q.pack.loot(slot, q.dungeon);
            let mut worn = q.pack.strip(std::mem::take(&mut q.worn));
            if let Some(at) = at {
                q.litter.extend(q.found.take().into_iter().chain(worn).map(|item| (item, at)));
            } else {
                q.found = q.found.filter(|&item| q.pack.insert(item));
                worn.retain(|&item| q.pack.insert(item));
                q.found = q.found.or(worn.pop());
            }
        }
        if !q.boss() {
            q.defeated |= 1 << q.cell;
            return;
        }
        if q.phase + 1 < q.boss_count() {
            q.phase += 1;
            // (0x8008dae0: it is the same one, who turns into something else)
            if matches!((q.dungeon, q.phase), (6, 2) | (7, 1)) {
                q.movie = Some(movie::CHANGE);
            }
            return;
        }
        match q.dungeon {
            0 => {
                self.controlled.insert(monster(10));
            }
            1 => {
                self.controlled.insert(13);
            }
            2 => {
                self.controlled.insert(monster(1));
            }
            6 => {
                self.controlled.insert(14);
            }
            _ => {}
        }
        match q.dungeon {
            7 => {
                q.pack.keys |= 1 << 7;
                q.reset();
                q.dungeon = DUNGEONS.len();
                q.movie = Some(movie::QUEST);
            }
            _ => {
                q.defeated |= 1 << q.cell;
                q.leave_rock();
            }
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Quest {
    pub hero: usize,
    pub dungeon: usize,
    pub floor: u8,
    pub phase: u8,
    pub cell: u8,
    pub stones: u8,
    pub hp: u16,
    #[serde(default)]
    native_health: bool,
    pub experience: u16,
    pub seed: u32,
    pub defeated: u64,
    #[serde(default)]
    terrain: bool,
    #[serde(default)]
    pub place: Place,
    #[serde(default)]
    pub pack: Pack,
    #[serde(default)]
    pub pos: Point,
    /// Of the ground that the hero is on.
    #[serde(default)]
    pub height: i32,
    #[serde(default)]
    pub face: Point,
    /// The room of a generated floor that the hero fell into.
    #[serde(default)]
    pub entry: usize,
    #[serde(default)]
    pub alternate: bool,
    #[serde(default)]
    pub pending: Option<usize>,
    #[serde(skip)]
    pub moving: bool,
    /// Which ways something does not let the hero walk.
    #[serde(skip)]
    pub pushes: Point,
    /// Came through a door and still walks on: does not turn back at once.
    #[serde(skip)]
    pub passed: bool,
    /// In the hole that leads down.
    #[serde(skip)]
    pub fell: bool,
    /// How the hero goes over the ground now.
    #[serde(skip)]
    pub over: field::Over,
    /// Where he began to climb.
    #[serde(skip)]
    pub foot: Option<field::Point>,
    /// A movie to show now.
    #[serde(skip)]
    pub movie: Option<usize>,
    /// How high above the floor, while falling to it.
    #[serde(skip)]
    pub drop: i32,
    /// What the last opponent left, if the hero has it already.
    #[serde(skip)]
    pub found: Option<Item>,
    /// The gems of the opponent of this encounter.
    #[serde(default)]
    pub worn: [Option<Item>; 5],
    /// What lies on the floor, and where.
    #[serde(default)]
    pub litter: Vec<(Item, Point)>,
    /// What the hero put down in Tagaro and in its warehouse.
    #[serde(default)]
    kept: [Vec<(Item, Point)>; 2],
    /// What the priest remembers.
    #[serde(default)]
    saved: Option<Box<Quest>>,
    /// How far the innkeeper, the shopkeeper, the priest and the elder have talked.
    #[serde(default)]
    met: [u8; 4],
    #[serde(default)]
    pub story: Story,
    /// The priest was asked right now.
    #[serde(skip)]
    pub told: bool,
}
impl Quest {
    pub fn new(hero: usize, seed: u32) -> Self {
        let mut new = Self {
            hero,
            dungeon: 0,
            floor: 0,
            phase: 0,
            cell: 0,
            stones: 0,
            hp: HEALTH as u16,
            native_health: true,
            experience: 0,
            seed,
            defeated: 0,
            terrain: true,
            place: Place::Palace,
            pack: Pack::new(seed),
            pos: [0; 2],
            height: 0,
            face: [0, -1],
            entry: 0,
            alternate: false,
            pending: None,
            moving: false,
            pushes: [0; 2],
            passed: false,
            fell: false,
            over: field::Over::default(),
            foot: None,
            movie: None,
            drop: 0,
            found: None,
            worn: [None; 5],
            litter: Vec::new(),
            kept: Default::default(),
            saved: None,
            met: [0; 4],
            story: Story::default(),
            told: false,
        };
        new.begin();
        new.save();
        new
    }
    /// What the villager of this place says now, by group and numbers on the disc
    /// (0x8009594c, 0x80095adc, 0x80095c14, 0x800959ec).
    pub fn say(&mut self) -> (usize, Vec<usize>) {
        // (the Practice dungeon and the demon in the Castle)
        let (proven, peace) = (self.won(0), self.won(6));
        let (who, group) = match self.place {
            Place::Lobby => (0, 16),
            Place::Store => (1, 14),
            Place::Temple => (2, 19),
            Place::Elder => (3, 45),
            Place::Land(room) => return self.say_abroad(room),
            _ => return (53, Vec::new()),
        };
        let met = &mut self.met[who];
        let (next, said) = match (who, *met) {
            (0, n) if peace => (n, (5..7).collect()),
            (0, 0) => (1, (usize::from(proven)..4).collect()),
            (0, n) => (n, vec![4]),
            (1, _) if peace => (10, vec![6]),
            (1, 0) => (2, (0..5).collect()),
            (1, 1) => (2, (3..5).collect()),
            (1, 2) => (3, (15..20).collect()),
            (1, _) => (1, (20..22).collect()),
            (2, n) if peace => (n, vec![8]),
            (2, 0) => (1, (0..7).collect()),
            (2, n) => (n, vec![7]),
            (_, n) => {
                let hello = 0..usize::from(n == 0);
                match n {
                    _ if peace => (3, hello.chain(17..23).collect()),
                    0 | 1 if proven => (2, hello.chain(14..17).collect()),
                    _ if proven => (n, vec![16]),
                    0 => (1, (0..14).chain([6]).collect()),
                    _ => (1, (7..14).chain([6]).collect()),
                }
            }
        };
        *met = next;
        (group, said)
    }
    /// The priest keeps all but what works on the hero for a time.
    pub fn save(&mut self) {
        self.saved = None;
        let mut kept = self.clone();
        kept.pack.calm();
        // (0x8001c630: of what lies about only the warehouse is remembered)
        kept.kept[0].clear();
        kept.pack.stocked = 0;
        self.saved = Some(Box::new(kept));
    }
    /// The hero lost, and the quest goes on from where it was saved (0x80014b4c).
    pub fn fail(&mut self) {
        let Some(saved) = self.saved.take() else { return };
        let alternate = self.alternate;
        *self = Self { saved: Some(saved.clone()), alternate, told: false, ..*saved };
    }
    fn valid(&self) -> bool {
        self.hero < 10
            && self.dungeon <= DEPTH.len()
            && (self.finished() || (self.floor <= DEPTH[self.dungeon] && self.phase < self.boss_count()))
            && self.cell < 64
            && (self.place == Place::Dungeon || self.place.room().is_some())
            && (1..=self.pack.max_hp).contains(&self.hp)
    }
    pub fn finished(&self) -> bool {
        self.dungeon == DUNGEONS.len()
    }
    pub fn boss(&self) -> bool {
        !self.finished() && self.floor == DEPTH[self.dungeon]
    }
    fn boss_count(&self) -> u8 {
        match self.dungeon {
            5 | 7 => 2,
            6 => 3,
            _ => 1,
        }
    }
    fn boss_slot(&self) -> usize {
        match self.dungeon {
            0 => monster(7),
            1 => 13,
            2 => monster(79),
            3 => monster(PSYCHO[self.hero]),
            5 => monster([56, 24][self.phase as usize]),
            6 => [monster(3), 13, 14][self.phase as usize],
            7 => monster(138 + self.phase as usize),
            _ => monster(46),
        }
    }
    fn reset(&mut self) {
        self.pos = [0; 2];
        self.pending = None;
        self.moving = false;
        self.cell = 0;
        self.defeated = 0;
        self.litter.clear();
        self.entry = 0;
        self.fell = false;
        self.drop = 0;
        self.seed = self.seed.wrapping_mul(1664525).wrapping_add(1013904223);
    }
    pub fn enemy(&self) -> Option<usize> {
        if self.finished() || self.place != Place::Dungeon {
            return None;
        }
        // (each hero of a party meets a mirror of their own)
        self.pending.map(|slot| if self.boss() { self.boss_slot() } else { slot })
    }
    /// Where the quest is, for the menu.
    pub fn whereabouts(&self) -> &'static str {
        match self.place {
            _ if self.finished() => "CLEARED",
            Place::Dungeon => DUNGEONS[self.dungeon],
            place => place.name(),
        }
    }
    /// Levels, items and gems count, except in the short dungeon between the mines.
    pub fn levels(&self) -> bool {
        self.dungeon != 4
    }
    /// Roll what the opponent of this encounter wears.
    pub fn dress(&mut self) {
        self.worn = self.enemy().filter(|_| self.levels()).map_or([None; 5], |slot| self.pack.dress(slot, self.dungeon));
    }
    /// The opponent of this encounter with its gems.
    pub fn opponent(&self) -> Option<Rival> {
        self.rival().map(|enemy| Rival::dressed(enemy, self.worn))
    }
    /// What the disc says about the opponent of this encounter.
    pub fn rival(&self) -> Option<&'static Enemy> {
        self.enemy().filter(|_| self.levels()).and_then(items::enemy)
    }
}
#[cfg(test)]
mod tests {
    use super::{
        world::{Gate, Way},
        *,
    };
    use anyhow::{Context, Result};
    #[test]
    fn the_relic_rises_turns_and_flies_on() {
        let [x, z] = [2, 3].map(|n| n * 4096);
        let relic = |tick| world::relic(tick);
        assert_eq!([0, 32, 64].map(relic), [([x, z], 2048, 0), ([x, z - 512], 3072, 0), ([x, z - 1024], 4096, 0)].map(Some));
        assert_eq!([80, 183].map(relic), [([x, z - 1024], 4096, 2048), ([x, z - 4096], 2150, 640)].map(Some));
        assert_eq!((relic(273).map(|r| r.0), relic(274)), (Some([x, z - 4096]), None));
        let mut q = Quest { pos: [x + 700, z - 300], ..Quest::new(0, 1) };
        (0..40).for_each(|_| q.sink_in());
        assert!((0..2).all(|i| (q.pos[i] - [x, z][i]).abs() < 4));
    }
    #[test]
    fn tournament_does_not_unlock_quest_bosses() {
        let mut p = Progress::default();
        for rank in 0..3 {
            p.difficulty = rank;
            for slot in 0..10 {
                p.clear_tournament(slot, true)
            }
            assert!(p.available(monster(28 + rank)));
            assert!(!p.available(monster([180, 14, 64][rank])));
            p.clear_tournament(1, false);
            assert!(p.available(monster([180, 14, 64][rank])));
        }
        assert!(p.available(10) && p.available(11) && p.available(12));
        assert!(!p.available(13) && !p.available(14));
    }
    #[test]
    fn capture_requires_an_encounter_and_a_lethal_stone() -> Result<()> {
        let mut p = Progress { quest: Some(Quest::new(0, 12)), ..Progress::default() };
        let q = p.quest.as_mut().context("Quest")?;
        q.visit(Place::Dungeon);
        q.pending = Some(monster(36));
        let enemy = q.enemy().context("enemy")?;
        p.encounter(enemy);
        assert!(!p.available(enemy));
        for hp in [0, 65, 100] {
            assert!(!p.capture(enemy, hp, 50, None));
        }
        assert!(!p.capture(enemy + 1, 1, 50, None));
        assert!(p.capture(enemy, 12, 50, None));
        assert!(!p.capture(enemy, 12, 50, None));
        assert!(p.available(enemy));
        Ok(())
    }
    #[test]
    fn the_story_opens_one_dungeon_after_the_other() -> Result<()> {
        let mut p = Progress { quest: Some(Quest::new(3, 2026)), ..Progress::default() };
        let way = |place, dungeon| Way { place, dungeon, floor: 0, at: [0; 2], height: 0 };
        let land = |room| way(Place::Land(room), 0);
        let shut = |q: &mut Quest, from, to| {
            q.place = from;
            assert!(matches!(q.gate(&to), Gate::Shut(_)), "{from:?} to {to:?}");
        };
        let open = |q: &mut Quest, from, to: Way| {
            q.place = from;
            assert!(!matches!(q.gate(&to), Gate::Shut(_)), "{from:?} to {to:?}");
            q.travel(to);
        };
        let take = |q: &mut Quest| {
            for (item, _) in std::mem::take(&mut q.litter) {
                assert!(q.pack.insert(item));
            }
        };
        // Down to the last opponent of a dungeon, beaten, and out with what it leaves.
        let beat = |p: &mut Progress, out: Way| -> Result<()> {
            for _ in 0..4000 {
                let q = p.quest.as_mut().context("Quest")?;
                if let Some(enemy) = q.enemy() {
                    let (last, phase) = (q.boss(), q.phase);
                    p.victory(enemy, 100, None);
                    // (some change their shape)
                    let q = p.quest.as_ref().context("Quest")?;
                    let turns = last && matches!((q.dungeon, phase), (6, 1) | (7, 0));
                    assert_eq!(q.movie == Some(movie::CHANGE), turns);
                    if last && q.phase == phase || q.finished() {
                        break;
                    }
                } else if q.boss() || q.beaten() == 0 {
                    q.pending = Some(monster(36));
                } else {
                    q.descend([0; 2]);
                }
                let bytes = serde_json::to_vec(&p)?;
                *p = serde_json::from_slice(&bytes)?;
                p.sanitize();
            }
            let q = p.quest.as_mut().context("Quest")?;
            if let (Place::Dungeon, Some(_)) = (q.place, world::rock(q.dungeon)) {
                assert_eq!(q.gate(&out), Gate::Shut(world::Words::None));
                take(q);
                let gate = q.gate(&out);
                assert!(matches!(gate, Gate::Ask(_)), "{gate:?} {} {}", q.dungeon, q.pack.relics);
                q.travel(out);
            }
            Ok(())
        };
        let (town, dungeon) = (way(Place::Town, 0), |d| way(Place::Dungeon, d));
        let [house, watch, shrine, pass, cross, mines, decks, west, east] = [45, 31, 32, 25, 47, 24, 20, 7, 29].map(Place::Land);
        let q = p.quest.as_mut().context("Quest")?;
        shut(q, west, dungeon(1));
        shut(q, east, land(1));
        shut(q, Place::Town, dungeon(7));
        open(q, Place::Town, dungeon(0));
        beat(&mut p, town)?;
        let q = p.quest.as_mut().context("Quest")?;
        shut(q, Place::Town, dungeon(0));
        shut(q, west, dungeon(1));
        q.place = house;
        q.say();
        open(q, west, dungeon(1));
        beat(&mut p, land(7))?;
        let q = p.quest.as_mut().context("Quest")?;
        shut(q, west, dungeon(1));
        shut(q, east, land(1));
        q.place = house;
        q.say();
        // (nobody goes without the seal)
        shut(q, house, land(7));
        take(q);
        open(q, house, land(7));
        shut(q, east, land(1));
        q.place = watch;
        q.say();
        open(q, east, land(1));
        shut(q, pass, land(24));
        open(q, Place::Land(39), dungeon(2));
        beat(&mut p, land(39))?;
        let q = p.quest.as_mut().context("Quest")?;
        q.place = shrine;
        q.say();
        shut(q, shrine, land(34));
        take(q);
        open(q, shrine, land(34));
        shut(q, cross, land(9));
        open(q, pass, land(24));
        open(q, mines, dungeon(3));
        beat(&mut p, land(20))?;
        let q = p.quest.as_mut().context("Quest")?;
        shut(q, decks, dungeon(5));
        open(q, decks, Way { floor: 1, ..dungeon(4) });
        take(q);
        open(q, decks, dungeon(5));
        beat(&mut p, land(24))?;
        let q = p.quest.as_mut().context("Quest")?;
        shut(q, mines, dungeon(3));
        open(q, cross, land(9));
        open(q, Place::Land(9), dungeon(6));
        beat(&mut p, town)?;
        let q = p.quest.as_mut().context("Quest")?;
        // (behind the king is a room with a barrier)
        assert_eq!((q.place, q.beaten()), (Place::Dungeon, 1));
        assert_eq!(q.gate(&land(37)), Gate::Open(""));
        q.travel(land(37));
        let (_, _, _, home) = world::doors(37, 0, &[])[0];
        assert_eq!((home.place, q.gate(&home)), (Place::Town, Gate::Ask("Use\nBarrier?".into())));
        q.travel(home);
        assert_eq!(q.movie.take(), Some(movie::SEAL));
        shut(q, Place::Land(9), dungeon(6));
        q.pack.levels = [9; 8];
        open(q, Place::Town, dungeon(7));
        assert_eq!(q.pack.levels, [1; 8]);
        beat(&mut p, town)?;
        let q = p.quest.context("Quest")?;
        assert!(q.finished() && q.movie == Some(movie::QUEST));
        assert!(p.controlled.is_superset(&[13, 14, monster(1), monster(10)].into_iter().collect()));
        Ok(())
    }
    #[test]
    fn things_stay_in_the_warehouse_and_shops_keep_theirs() {
        let mut q = Quest::new(0, 1);
        let (meat, bone, gem) = (Item::new(1), Item::new(2), Item::new(33));
        let warehouse = Place::Land(27);
        q.pack.bag = vec![meat, bone, gem];
        q.visit(Place::Temple);
        assert!(q.put_down(1));
        q.visit(Place::Town);
        assert!(q.put_down(0));
        q.visit(warehouse);
        assert!(q.put_down(0) && q.pack.bag.is_empty());
        q.visit(Place::Temple);
        // (the priest threw it away)
        assert!(q.litter.is_empty());
        q.save();
        let has = |q: &mut Quest, place, item| {
            q.visit(place);
            q.litter.iter().filter(|l| l.0 == item).count()
        };
        assert_eq!([(Place::Town, meat), (warehouse, gem), (Place::Town, meat)].map(|(p, i)| has(&mut q, p, i)), [1; 3]);
        // The present of the village lies there once.
        assert_eq!(has(&mut q, Place::Town, Item::new(world::GIFT)), 1);
        q.fail();
        assert_eq!([(Place::Town, meat), (warehouse, gem)].map(|(p, i)| has(&mut q, p, i)), [0, 1]);
        q.pos = q.litter[0].1;
        assert!(q.pick_up());
        assert_eq!((has(&mut q, warehouse, gem), q.pack.held), (0, Some(gem)));
        q.visit(Place::Dungeon);
        // A shop has the same things until the hero was in another one or in a dungeon.
        let stock = |q: &mut Quest, place| {
            q.visit(place);
            q.litter.iter().map(|l| l.0.owned(false)).collect::<Vec<_>>()
        };
        q.visit(Place::Store);
        q.litter = vec![(gem.owned(true), [0; 2]), (meat, [0; 2])];
        q.visit(Place::Town);
        assert_eq!(stock(&mut q, Place::Store), [gem]);
        assert_ne!(stock(&mut q, Place::Land(18)), [gem]);
        q.litter = vec![(gem.owned(true), [0; 2]), (meat, [0; 2])];
        q.visit(Place::Town);
        q.travel(Way { place: Place::Dungeon, dungeon: 0, floor: 0, at: [0; 2], height: 0 });
        assert_ne!(stock(&mut q, Place::Land(18)), [gem]);
        // What is not paid stays there, wherever the hero wakes up.
        q.pack.bag = vec![gem.owned(true), meat];
        q.pack.gems[0] = Some(gem.owned(true));
        q.visit(Place::Town);
        assert_eq!((q.pack.bag, q.pack.gems[0]), (vec![meat], None));
    }
    #[test]
    fn an_older_quest_finds_its_doors_open() -> Result<()> {
        for next in 0..=8 {
            let mut q = Quest::new(0, 1);
            (q.dungeon, q.story, q.pack.keys, q.pack.relics) = (next, Story::default(), 0, 0);
            let mut p = Progress { quest: Some(q), ..Progress::default() };
            p.sanitize();
            let q = p.quest.as_mut().context("Quest")?;
            assert!((0..8).all(|d| q.won(d) == (d < next)));
            let from = [Place::Town, Place::Land(7), Place::Land(39), Place::Land(24), Place::Land(20), Place::Land(20), Place::Land(9), Place::Town];
            if let Some(&place) = from.get(next) {
                // (the archaeologist wants to see the first rock)
                q.place = Place::Land(45);
                q.say();
                q.place = place;
                let way = Way { place: Place::Dungeon, dungeon: next, floor: 0, at: [0; 2], height: 0 };
                let gate = q.gate(&way);
                assert!(!matches!(gate, Gate::Shut(_)), "{next} {gate:?}");
            }
        }
        Ok(())
    }
}

#[test]
fn replay_unlocks_use_separate_post_increment_counters() {
    let mut p = Progress::default();
    let replay = Replay { arena: 632, slots: [0, 1], costumes: [false; 2], frames: vec![1], jumps: vec![(0, 2)], limit: 3840, health: [100; 2], sudden: false };
    p.play_replay();
    assert_eq!(p.watched, 0);
    for _ in 0..100 {
        p.save_replay(replay.clone());
        p.play_replay();
    }
    for _ in 0..105 {
        p.finish_demo();
    }
    assert!(p.controlled.is_empty());
    p.save_replay(replay);
    assert!(p.available(monster(157)));
    assert!(!p.available(monster(158)));
    p.play_replay();
    assert!(p.available(monster(158)));
    p.finish_demo();
    assert!(p.available(monster(136)));
}

#[test]
fn old_quest_health_is_converted_once() {
    let mut q = Quest::new(0, 1);
    q.hp = 50;
    q.native_health = false;
    let mut p = Progress { quest: Some(q), ..Default::default() };
    for _ in 0..2 {
        p.sanitize();
        assert_eq!(p.quest.as_ref().map(|q| q.hp), Some(128));
    }
}
#[test]
fn a_lost_quest_goes_on_from_the_last_save() -> serde_json::Result<()> {
    let mut q = Quest::new(2, 9);
    q.visit(Place::Temple);
    q.pack.gold = 50;
    q.save();
    q.visit(Place::Dungeon);
    q.pack.gold = 900;
    q.hp = 0;
    // The game was left before it said so.
    let mut p: Progress = serde_json::from_slice(&serde_json::to_vec(&Progress { quest: Some(q), ..Default::default() })?)?;
    p.sanitize();
    for _ in 0..2 {
        let q = p.quest.as_mut().expect("quest");
        assert_eq!((q.place, q.pack.gold, q.hp), (Place::Temple, 50, HEALTH as u16));
        q.pack.gold = 1;
        q.fail();
    }
    // A save from before the priest did it.
    let q = p.quest.as_mut().expect("quest");
    q.saved = None;
    q.pack.gold = 77;
    p.sanitize();
    let q = p.quest.as_mut().expect("quest");
    q.fail();
    assert_eq!(q.pack.gold, 77);
    Ok(())
}
#[test]
fn villagers_know_what_the_hero_has_done() {
    let mut q = Quest::new(0, 1);
    let mut say = |place, dungeon: u8| {
        (q.place, q.pack.keys) = (place, ((1u16 << dungeon) - 1) as u8);
        q.say()
    };
    assert_eq!(say(Place::Lobby, 0), (16, vec![0, 1, 2, 3]));
    assert_eq!(say(Place::Lobby, 0), (16, vec![4]));
    assert_eq!(say(Place::Lobby, 7), (16, vec![5, 6]));
    assert_eq!(say(Place::Elder, 0).1.len(), 15);
    assert_eq!(say(Place::Elder, 0), (45, vec![7, 8, 9, 10, 11, 12, 13, 6]));
    assert_eq!(say(Place::Elder, 1), (45, vec![14, 15, 16]));
    assert_eq!(say(Place::Elder, 6), (45, vec![16]));
    assert_eq!(say(Place::Elder, 7), (45, (17..23).collect()));
    let shop = [0..5, 15..20, 20..22, 3..5, 15..20].map(|r| r.collect::<Vec<_>>());
    assert_eq!([0; 5].map(|d| say(Place::Store, d).1), shop);
    assert_eq!(say(Place::Store, 7), (14, vec![6]));
    assert_eq!(say(Place::Temple, 7), (19, vec![8]));
    // The quest keeps what was said.
    let save = serde_json::to_vec(&q).unwrap();
    let kept: Quest = serde_json::from_slice(&save).unwrap();
    assert_eq!(kept.met, q.met);
}
