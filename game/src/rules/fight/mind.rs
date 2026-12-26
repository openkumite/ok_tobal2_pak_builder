//! How the computer fights, after the original (0x8003f574): it looks at both fighters, takes up a plan by the odds of
//! its opponent's level, and plays the disc's own lists of pads for it. The numbers of the plans, scripts and ranges
//! are the original's.
use super::{super::quest::eye, hop::JUMP, Fight, Fighter, Phase, State, EDGE};
use anyhow::{Context, Result};
use glam::Vec2;
use ok_pak_common::input::Pad;
use ok_tobal2_converter::cpu::{Mood, Press, Rules, Tables, ODDS, RANGE_COUNT, RUNGS};

/// Flags of a move, as the disc has them.
const BUSY: u32 = 1;
const STANDS: u32 = 4;
const LOW: u32 = 8;
const STRIKES: u32 = 0x200;
const AIR: u32 = 0x4000;
const LIES: u32 = 0x8000;
const HIT: u32 = 0x1_0000;
const GUARDS: u32 = 0x2_0000;
const GRABS: u32 = 0x4_0000;
const HOLDS: u32 = 0x8_0000;
const HELD: u32 = 0x10_0000;
const DOWN: u32 = 0x1000_0000;
/// It is thrown through the air.
const THROWN: u32 = AIR | super::timing::THROWN;
/// So near an edge of the ring it turns back (0x80037330).
const BRINK: f32 = 1331.;
/// What the disc says about how one fighter plays.
#[derive(Clone)]
pub(super) struct Brain {
    scripts: Vec<Vec<Press>>,
    ranges: [[u8; 2]; RANGE_COUNT],
    odds: [[[u8; ODDS]; RUNGS]; 3],
    training: [[u8; ODDS]; 3],
    quest: [[u8; ODDS]; 10],
    moods: [[i8; ODDS]; 3],
    rules: [Rules; 3],
    away: Rules,
    reach: i32,
}
impl Brain {
    pub fn read(tables: &Tables, slot: usize) -> Result<Self> {
        let family = tables.family(slot);
        let mut ranges = [[0; 2]; RANGE_COUNT];
        for (i, r) in ranges.iter_mut().enumerate() {
            *r = tables.range(family, i).context("CPU range")?;
        }
        // (a few plans name their script)
        let last = ranges.iter().map(|r| r[1]).max().unwrap_or(0).max(0x6f);
        let mut odds = [[[0; ODDS]; RUNGS]; 3];
        for (level, rows) in odds.iter_mut().enumerate() {
            for (rung, row) in rows.iter_mut().enumerate() {
                *row = tables.odds(level, rung).context("CPU odds")?;
            }
        }
        let mut training = [[0; ODDS]; 3];
        for (level, row) in training.iter_mut().enumerate() {
            *row = tables.training_odds(level).context("CPU odds")?;
        }
        let mut quest = [[0; ODDS]; 10];
        for (i, row) in quest.iter_mut().enumerate() {
            *row = tables.quest_odds(i).context("CPU odds")?;
        }
        let mood = |m| tables.mood(m).context("CPU mood");
        let rules = |n| tables.rules(n).context("CPU rules");
        Ok(Self {
            scripts: (0..=last).map(|id| tables.script(family, id).unwrap_or_default()).collect(),
            ranges,
            odds,
            training,
            quest,
            moods: [mood(Mood::Even)?, mood(Mood::Behind)?, mood(Mood::Hurt)?],
            rules: [rules(Some(0))?, rules(Some(1))?, rules(Some(2))?],
            away: rules(None)?,
            reach: tables.reach(slot),
        })
    }
}

/// Where one meets it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bout {
    /// A tournament, against one of 13.
    Round(usize),
    Training,
    /// A creature of the quest.
    Quest,
}
/// Whom it plays as.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Foe {
    /// Of 3.
    pub level: usize,
    pub bout: Bout,
}
#[cfg(test)]
impl Foe {
    /// The sixth opponent of a tournament.
    pub fn usual(level: usize) -> Self {
        Self { level, bout: Bout::Round(5) }
    }
}

/// What it is about to do.
#[derive(Clone, Default)]
pub(super) struct Mind {
    plan: u8,
    step: u8,
    timer: i16,
    /// The presses left, the first one with the ticks left.
    script: std::collections::VecDeque<Press>,
    /// Ticks until it may grab again, until it reacts, and until it gives a plan up.
    patience: u16,
    react: u16,
    limit: u16,
    /// Strikes of the other one, and how often it saw each.
    seen: Vec<(u16, u16)>,
    last: (u16, usize),
    health: [i32; 2],
    hurt: bool,
    ticks: u32,
    dice: u32,
}

/// One fighter, as the other one sees it.
#[derive(Clone, Copy)]
struct Look {
    flags: u32,
    hp: i32,
    frame: usize,
    /// Of its strike: 0 high, 1 middle, 2 low, and the ticks until it hits.
    height: u8,
    lands: i32,
    /// It sways on its feet.
    dazed: bool,
    /// In a hold: it is pulled along, and it strikes.
    pulled: bool,
    hold_strike: bool,
    /// It can get out of a throw now.
    slips: bool,
    /// It may guard again before its stun is over.
    regains: bool,
}
impl Look {
    fn at(p: &Fighter) -> Self {
        let clip = &p.library.clips[&p.id];
        let last = p.frame >= clip.frames.len();
        let flies = p.fallen() == Some(false);
        let busy = match p.state {
            State::Jump => !last,
            State::Strike => p.pose.phase != Phase::Complete && !last,
            State::Hit => p.stun > 0 || !last || p.down.is_some(),
            State::Guard => p.stun > 0,
            State::Paired => !p.loose(),
            State::Rise | State::Falling | State::Down => true,
            State::Idle | State::Walk => false,
        };
        let mut flags = clip.flags & !BUSY | u32::from(busy);
        if p.state == State::Strike && !busy {
            flags &= !(STRIKES | GRABS);
        }
        match p.state {
            State::Hit if flies => flags |= AIR,
            State::Hit | State::Down if p.fallen() == Some(true) => flags = flags & !AIR | LIES,
            State::Hit => flags |= HIT,
            _ => {}
        }
        let (pulled, hold_strike) = p.plight();
        let lands = clip.frames.iter().position(|f| f.phase == Phase::Active).unwrap_or(0) as i32 - p.frame as i32;
        Self { flags, hp: p.hp, frame: p.frame, height: clip.height, lands, dazed: p.dazed(), pulled, hold_strike, slips: p.chance().is_some(), regains: p.recovers() }
    }
    fn thrown(&self) -> bool {
        self.flags & THROWN == THROWN
    }
    fn is(&self, flags: u32) -> bool {
        self.flags & flags != 0
    }
}

struct View<'a> {
    brain: &'a Brain,
    me: Look,
    him: Look,
    far: i32,
    /// It looks at the other one, who looks at it, who has turned his back.
    faces: bool,
    faced: bool,
    back: bool,
    behind: bool,
    /// The ring ends in front, on the side of the up key, behind, and on the other side.
    edges: [bool; 4],
    odds: [i32; ODDS],
    rules: Rules,
    level: usize,
}

impl Mind {
    /// A byte of chance. It goes by the fight, so that the same fight goes the same way again.
    fn roll(&mut self) -> i32 {
        self.dice = self.dice.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        ((self.dice >> 16) & 255) as i32
    }
    /// One of 2048.
    fn wide(&mut self) -> u16 {
        self.roll();
        (self.dice >> 16) as u16 & 2047
    }
    fn chance(&mut self, v: &View, odds: usize) -> bool {
        self.roll() <= v.odds[odds]
    }
    fn stop(&mut self) {
        self.script.clear();
    }
    /// Give up the plan. The script goes on.
    fn clear(&mut self) {
        (self.plan, self.limit) = (0, 0);
    }
    fn reset(&mut self) {
        self.clear();
        self.stop();
    }
    /// Start a script, unless one goes on.
    fn play(&mut self, v: &View, id: u8) {
        if !self.script.is_empty() {
            return;
        }
        if let Some(s) = v.brain.scripts.get(usize::from(id)) {
            self.script.extend(s);
        }
    }
    /// One of a range of scripts.
    fn pick(&mut self, v: &View, range: usize) {
        let [a, b] = v.brain.ranges[range];
        let id = i32::from(a) + self.roll() % (i32::from(b) - i32::from(a) + 1);
        self.play(v, id as u8);
    }
    /// Start one of a range at once, and see it through.
    fn go(&mut self, v: &View, range: usize) {
        self.plan = 0x10;
        self.pick(v, range);
    }
    fn go_with(&mut self, v: &View, id: u8) {
        self.plan = 0x10;
        self.play(v, id);
    }
    fn grab(&mut self, v: &View) {
        self.play(v, if v.him.is(LOW) { 5 } else { 4 });
        self.patience = v.rules.patience;
    }
    fn duck_or_guard(&mut self, v: &View) {
        self.play(v, u8::from(v.him.height == 2));
    }
    /// It has seen this strike too often.
    fn knows(&self, v: &View) -> bool {
        self.seen.iter().any(|&(id, n)| id == self.last.0 && i32::from(n) >= 8 - 2 * v.level as i32)
    }

    /// 0x8003f574
    pub fn think(&mut self, a: &Fighter, b: &Fighter, foe: Foe, brain: &Brain) -> Pad {
        let (me, him) = (Look::at(a), Look::at(b));
        let gap = b.pos - a.pos;
        if self.ticks == 0 {
            self.health = [me.hp, him.hp];
            self.dice = a.pick.slot as u32 * 31 + b.pick.slot as u32 * 977 + 1;
        }
        self.ticks += 1;
        self.dice ^= gap.x.to_bits().rotate_left(9) ^ gap.y.to_bits() ^ self.ticks;
        self.patience = self.patience.saturating_sub(1);
        self.react = self.react.saturating_sub(1);
        if self.limit > 0 {
            self.limit -= 1;
            if self.limit == 0 {
                self.clear();
            }
        }
        if self.ticks.is_multiple_of(128) {
            self.hurt = self.health[0] - me.hp >= 50;
            self.health = [me.hp, him.hp];
        }
        if him.is(STRIKES) && (self.last.0 != b.id || self.last.1 > b.frame) {
            if let Some(s) = self.seen.iter_mut().find(|s| s.0 == b.id) {
                s.1 = s.1.saturating_add(1);
            } else if self.seen.len() < 10 {
                self.seen.push((b.id, 1));
            }
        }
        self.last = (b.id, b.frame);
        let level = foe.level.min(2);
        let mood = if self.hurt { 2 } else { usize::from(him.hp - me.hp > 50) };
        let (row, rules, mood) = match foe.bout {
            Bout::Round(n) => (brain.odds[level][n.min(RUNGS - 1)], brain.rules[level], mood),
            Bout::Training => (brain.training[level], brain.rules[level], mood),
            Bout::Quest => (brain.quest[(a.pick.slot + b.pick.slot) % 10], brain.away, 0),
        };
        let toward = gap.normalize_or(a.front());
        let ends = |way: Vec2| !a.indoors && (a.pos + way * BRINK).abs().max_element() > EDGE;
        // (where the up key goes: the pad turns with the one who stands on the right)
        let up = -a.front().perp();
        let v = View {
            brain,
            me,
            him,
            far: gap.length() as i32,
            faces: a.front().dot(toward) > 0.707,
            faced: b.front().dot(-toward) > 0.707,
            back: b.front().dot(-toward) < 0.,
            behind: a.front().dot(toward) < -0.707,
            edges: [ends(a.front()), ends(up), ends(-a.front()), ends(-up)],
            odds: std::array::from_fn(|i| (i32::from(row[i]) + i32::from(brain.moods[mood][i])).clamp(0, 255)),
            rules,
            level,
        };
        // (0x800405f0: only a good one breaks a fall)
        if a.due() == Some(5) && (0..9).all(|_| self.chance(&v, 8)) {
            self.stop();
            self.play(&v, 13);
            return self.press(a, &v);
        }
        if self.plan == 0 {
            self.choose(&v);
        }
        self.act(&v);
        self.press(a, &v)
    }

    /// 0x8003fa54: a plan for one who has none.
    fn choose(&mut self, v: &View) {
        let (me, him) = (v.me, v.him);
        let busy = me.is(BUSY);
        self.step = 0;
        self.plan = 0;
        let edge = v.edges.contains(&true);
        if !v.faces && !me.is(0x41d_f010) {
            self.stop();
            self.plan = 3;
        } else if him.dazed {
            self.stop();
            self.plan = 0x19;
        } else if me.dazed {
            self.stop();
            self.plan = 0x1a;
        } else if edge && !me.is(0x41c_f000) {
            self.stop();
            self.plan = 0x1c;
        } else if me.is(HIT) && busy {
            self.plan = 9;
        } else if me.thrown() {
            self.plan = 0x16;
        } else if me.is(DOWN | LIES) {
            self.stop();
            self.plan = 7;
        } else if (2049..2560).contains(&v.far) && self.roll() < 64 {
            self.stop();
            self.timer = 0;
            self.plan = 0x1d;
        } else if (2561..3072).contains(&v.far) && self.roll() < 64 && !him.is(STRIKES) {
            self.stop();
            self.timer = 0;
            self.plan = 0x1e;
        }
        if self.plan != 0 {
            return;
        }
        // (one who guards, or does the same over and over, is grabbed)
        let open = self.roll() <= v.odds[2] && self.patience == 0;
        if open || (self.knows(v) && !him.is(STRIKES)) {
            if him.is(STANDS) && !busy && v.far < 2457 {
                self.stop();
                if v.far < 1433 {
                    self.plan = 4;
                } else {
                    (self.plan, self.limit) = (15, 15);
                    self.play(v, 25);
                }
                return;
            }
            if him.is(STRIKES) && him.lands >= 11 && v.far < 1740 {
                self.stop();
                self.plan = 2;
                return;
            }
            if him.is(GUARDS) && v.far < 1536 {
                self.plan = 4;
                return;
            }
        }
        let reach = v.brain.reach;
        self.plan = if v.far >= 3073 && !busy {
            11
        } else if me.is(HOLDS) {
            self.stop();
            5
        } else if me.is(HELD) {
            self.stop();
            self.timer = 0;
            6
        } else if self.chance(v, 0) && him.is(GRABS) && !him.is(STANDS) && !busy && v.far < 1740 {
            self.react = v.odds[10] as u16 + 1;
            8
        } else if self.chance(v, 4) && him.is(STRIKES) && him.height == 0 && v.far < reach + 1740 {
            self.react = v.odds[10] as u16 + 1;
            10
        } else if (self.chance(v, 1) || self.knows(v)) && him.is(STRIKES) && !busy && v.far < reach + 3072 {
            self.stop();
            0x17
        } else if self.chance(v, 5) && !busy && v.faces && him.is(AIR) {
            0x1f
        } else if (him.dazed || self.chance(v, 5)) && v.far < reach + 3584 && !him.is(AIR) && !busy {
            1
        } else if self.chance(v, 6) && v.far < reach + 1536 {
            13
        } else if self.script.is_empty() && !busy {
            self.stop();
            12
        } else {
            0
        };
    }

    /// 0x80040374: go on with the plan.
    fn act(&mut self, v: &View) {
        let (me, him) = (v.me, v.him);
        let busy = me.is(BUSY);
        let done = self.script.is_empty();
        let edge = v.edges.contains(&true);
        let reach = v.brain.reach;
        // (one who lies, or crouches)
        let below = him.is(DOWN | LOW);
        match self.plan {
            1 => self.attack(v),
            2 => match self.step {
                0 if him.is(STRIKES) || self.react > 0 => self.duck_or_guard(v),
                0 if busy && me.is(GUARDS) => self.step = 1,
                0 => self.reset(),
                1 if done && !busy => {
                    self.pick(v, 0x15);
                    self.step = 2;
                }
                2 if done => self.reset(),
                _ => {}
            },
            3 if v.faces => self.reset(),
            3 if done && !busy => self.pick(v, 0x12),
            4 => {
                if self.patience == 0 {
                    self.grab(v);
                }
                self.clear();
            }
            5 if !me.is(HOLDS) => self.reset(),
            5 => {
                if self.roll() < 193 {
                    if v.faces {
                        self.pick(v, 1);
                    } else {
                        let id = if self.roll() < 129 { 0x14 } else { 0x16 };
                        self.play(v, id);
                    }
                } else if self.roll() < 129 {
                    self.play(v, 13);
                } else {
                    let id = if self.roll() < 129 { 0x14 } else { 0x16 };
                    self.play(v, id);
                }
            }
            6 if !me.is(HELD) => self.reset(),
            6 if me.pulled => self.pick(v, 1),
            // (it guesses how to guard)
            6 if him.hold_strike => {
                self.stop();
                let low = self.roll() >= 129;
                self.play(v, u8::from(low));
            }
            6 if busy => self.timer = 0,
            6 if self.timer < 4 => self.timer += 1,
            // (0x80041a18: one who knows better strikes or turns the throw around, or tries to get away)
            6 => {
                let knows = self.chance(v, 8);
                let first = self.roll() < 129;
                if knows {
                    if first {
                        self.pick(v, 4);
                    }
                    if self.roll() < 129 {
                        self.pick(v, 1);
                    }
                } else {
                    self.pick(v, if first { 1 } else { 3 });
                }
            }
            7 if !me.is(DOWN | LIES) => self.reset(),
            7 => self.rise(v),
            8 if self.react > 0 => {}
            8 if him.is(GRABS) && !him.is(STANDS) => {
                self.stop();
                self.play(v, 1);
            }
            8 => self.reset(),
            9 if !me.is(HIT) => self.reset(),
            // (0x80041f68)
            9 if him.is(STRIKES) && me.regains => self.duck_or_guard(v),
            10 if him.is(STANDS) => {
                if self.chance(v, 8) && v.faced {
                    self.reset();
                    (self.plan, self.limit) = (14, 0x80);
                    self.pick(v, 6);
                } else if self.react == 0 {
                    self.reset();
                } else {
                    self.stop();
                    self.play(v, 1);
                }
            }
            10 => {
                self.stop();
                self.play(v, 1);
                if !him.is(STRIKES) && self.react == 0 {
                    self.clear();
                }
            }
            11 if !v.faces => {
                self.reset();
                self.plan = 3;
            }
            11 => {
                if v.far < reach + 2867 {
                    self.reset();
                }
                self.play(v, 25);
            }
            12 | 13 => self.wait(v, below),
            15 if v.far < 1433 => {
                self.reset();
                self.grab(v);
            }
            15 if him.is(STRIKES) && him.lands < 3 => self.reset(),
            15 if self.limit == 0 => self.clear(),
            16 if me.is(HIT | AIR) => self.reset(),
            16 if busy => {}
            16 if edge || done => self.reset(),
            0x17 if me.is(HIT | AIR | LIES) => self.reset(),
            0x17 if busy => {}
            0x17 if !him.is(STRIKES) => self.reset(),
            0x17 => match (him.height, him.lands) {
                (2, 12..21) if v.rules.hops => self.play(v, 0x47),
                (0, 12..) => self.counter(v, 0x48),
                (0, 7..) => self.counter(v, 0x49),
                (0, 3..) => self.counter(v, 0x4a),
                (1, 12..26) if v.far >= 1639 => {
                    self.pick(v, 16);
                    self.plan = 0x18;
                }
                _ => self.duck_or_guard(v),
            },
            0x18 if done || me.is(HIT | AIR) || edge => self.reset(),
            0x19 if !v.faces || !him.dazed => self.reset(),
            0x19 if busy => {}
            0x19 if v.far < 1331 => self.go(v, if him.is(DOWN) { 8 } else { 0x11 }),
            0x19 => self.play(v, 2),
            0x1a if !me.dazed => self.reset(),
            // (it hammers whatever keys there are)
            0x1a if self.script.is_empty() => {
                let keys = self.roll() as u8 & 0x7f;
                if self.chance(v, 8) && self.chance(v, 8) {
                    self.script.push_back(Press { keys, plain: true, ticks: 1 });
                }
            }
            0x1c if !edge || me.is(0x41c_f000) => self.reset(),
            0x1c if !busy && done => {
                // (the way that leads farthest from the edge. Its own: the original takes the first)
                let id = [(0, 27), (2, 25), (1, 29), (3, 31)].into_iter().find(|e| v.edges[e.0] && !v.edges[(e.0 + 2) % 4]);
                self.play(v, id.map_or(25, |e| e.1));
            }
            0x16 if !me.thrown() => self.reset(),
            // (0x80041214: the better it is and the worse it stands, the more often it gets out)
            0x16 => {
                let mut knows = || i32::from(self.wide()) <= v.odds[8];
                if me.slips && (knows() || (knows() && me.hp < him.hp)) {
                    self.play(v, 13);
                }
            }
            0x1d => self.parry(v),
            0x1e => self.approach(v),
            0x1f if !v.faces || !him.is(DOWN | LIES | AIR) || him.is(STRIKES) => self.reset(),
            0x1f => {
                let range = if him.is(DOWN) { 0x14 } else { 0x15 };
                match self.step {
                    0 if v.far < 1740 => {
                        self.stop();
                        self.pick(v, range);
                        self.step = 1;
                    }
                    0 if !busy => self.play(v, 25),
                    1 if v.far >= 1537 => {
                        self.stop();
                        self.step = 0;
                    }
                    1 => self.pick(v, range),
                    _ => {}
                }
            }
            _ => {}
        }
    }
    /// 0x80041d70: get up, guarding if it is behind.
    fn rise(&mut self, v: &View) {
        if self.step == 0 {
            self.step = if self.hurt || v.me.hp < v.him.hp { 2 } else { 1 };
        } else if self.step == 2 {
            if v.me.is(DOWN) {
                self.reset();
            } else {
                self.play(v, 0);
            }
        } else if self.roll() < 254 {
            // (it rolls away from an edge)
            let id = [(2, 0x18), (0, 0x1a), (3, 0x1c), (1, 0x1e)].into_iter().find(|e| v.edges[e.0]).map(|e| e.1);
            if let Some(id) = id {
                self.play(v, id);
            } else if v.far < 1433 && self.roll() < 10 {
                self.play(v, 0x6f);
            }
        }
    }
    fn counter(&mut self, v: &View, id: u8) {
        self.play(v, id);
        self.plan = 0x18;
    }

    /// 0x80041408: strike now.
    fn attack(&mut self, v: &View) {
        let (me, him) = (v.me, v.him);
        if v.far > v.brain.reach + 2048 || me.is(LIES | AIR) {
            return self.clear();
        }
        self.stop();
        let below = him.is(DOWN | LOW);
        let sure = self.chance(v, 8);
        if sure && self.patience == 0 && v.far < 1331 && self.chance(v, 2) && !him.is(AIR | LIES) {
            self.plan = 0x10;
            return self.grab(v);
        }
        if v.edges[2] {
            let id = if self.roll() < 128 { 0x47 } else { 0x3f };
            return self.go_with(v, id);
        }
        if sure {
            if v.far >= 1639 && him.is(STRIKES) && v.rules.hops && him.height == 2 {
                return self.go_with(v, 0x47);
            }
            let range = match () {
                _ if below => 7,
                _ if him.is(0x10) => 6,
                _ => 8,
            };
            return self.go(v, range);
        }
        let range = if me.hp >= him.hp {
            5
        } else if below {
            if self.roll() < 160 {
                7
            } else {
                8
            }
        } else if self.roll() < 32 {
            6
        } else if self.roll() < 64 {
            7
        } else {
            8
        };
        self.go(v, range);
    }

    /// 0x800423c8 and 0x80042104: move about, and strike from near.
    fn wait(&mut self, v: &View, below: bool) {
        let (me, him) = (v.me, v.him);
        let near = self.plan == 13;
        let reach = v.brain.reach;
        let limit = reach + if near { 3072 } else { 3276 };
        if v.edges.contains(&true) || me.is(HOLDS | AIR) || v.behind || (v.far > limit && (near || self.script.is_empty())) {
            return self.reset();
        }
        if v.far < 1228 && v.back {
            self.reset();
            return self.go(v, 0x11);
        }
        if v.far < 1228 + if near { 0 } else { reach } && self.chance(v, 5) {
            self.reset();
            let range = if below { 8 } else { 7 };
            return if near { self.pick(v, range) } else { self.go(v, range) };
        }
        if !near && (reach + 1741..reach + 2457).contains(&v.far) && !me.is(BUSY) && him.is(STANDS) || him.is(HOLDS | HELD | GRABS | STRIKES) {
            return self.reset();
        }
        if self.patience == 0 && v.far < 1536 + if near { 102 } else { 0 } && !him.is(AIR | LIES) && self.roll() < 4 {
            self.reset();
            return self.grab(v);
        }
        let lies = him.is(DOWN | AIR) || (him.is(LIES) && him.frame < 17);
        if !me.is(BUSY | 0x800) && v.far < 3379 && lies && self.chance(v, 9) {
            self.stop();
            return if v.far < 2252 { self.go(v, 13) } else { self.go_with(v, 0x3f) };
        }
        self.pick(v, if near { 11 } else { 10 });
    }

    /// 0x80040b10: guard until the other one has struck, then answer.
    fn parry(&mut self, v: &View) {
        let (me, him) = (v.me, v.him);
        let busy = me.is(BUSY);
        let strikes = him.is(STRIKES);
        if me.is(HIT | AIR | LIES) || him.dazed || (!busy && self.step != 4 && (!v.faces || v.far >= 2663 || self.roll() < 3 || (v.far < 1228 && !strikes))) {
            return self.reset();
        }
        if self.timer > 0 {
            self.timer -= 1;
            if self.timer == 0 {
                self.step = 0;
            }
        }
        let sees = strikes && v.far < 2662 && him.lands > v.rules.notice;
        match self.step {
            0 => {
                self.stop();
                if busy {
                    return;
                }
                if !strikes && self.roll() >= 128 {
                    self.pick(v, if him.is(DOWN) { 0x14 } else { 0x15 });
                    self.step = 5;
                    return;
                }
                self.timer = 32;
                let low = if sees { him.height == 2 } else { self.roll() < 128 };
                self.step = 6 + u8::from(low);
                self.play(v, u8::from(low));
            }
            4 if self.script.is_empty() && !busy => {
                self.pick(v, 0x15);
                self.step = 5;
            }
            5 if self.script.is_empty() && !busy => self.step = 0,
            6 | 7 => {
                self.play(v, self.step - 6);
                if busy && me.is(GUARDS) {
                    // (it stopped a strike)
                    self.stop();
                    (self.step, self.timer) = (4, 0);
                } else if sees {
                    self.step = 6 + u8::from(him.height == 2);
                }
            }
            _ => {}
        }
    }

    /// 0x80040870: come nearer, strike, and go back or on.
    fn approach(&mut self, v: &View) {
        let (me, him) = (v.me, v.him);
        let busy = me.is(BUSY);
        let strikes = him.is(STRIKES);
        if him.dazed || me.is(HELD | 0x2000) || v.edges.contains(&true) || (!busy && (!v.faces || (self.step != 4 && v.far >= 3585) || (v.far < 2048 && strikes))) {
            return self.reset();
        }
        let done = self.script.is_empty() && !busy;
        let step = self.step;
        match step {
            0 if !busy && (him.is(GUARDS) || self.roll() < 8) => {
                self.step = 1;
                self.play(v, 25);
            }
            1 if strikes => self.reset(),
            1 if v.far < v.brain.reach + 1536 => {
                self.stop();
                self.pick(v, if him.is(DOWN) { 0x14 } else { 0x15 });
                (self.step, self.timer) = (2, 0);
            }
            1 if done => self.play(v, 25),
            2 => {
                self.timer += 1;
                if self.timer < 21 {
                } else if me.is(STRIKES) {
                    if !busy {
                        self.step = 1;
                    }
                } else if him.is(HIT | AIR) || (him.is(GUARDS) && him.is(BUSY)) {
                    self.step = if self.roll() < 48 { 4 } else { 3 };
                    self.stop();
                } else {
                    self.step = 1;
                }
            }
            3 if v.far >= 3379 => self.reset(),
            4 if v.far >= 3584 && done => self.go(v, 0x18),
            3 | 4 if done => self.play(v, 27),
            _ => {}
        }
    }

    /// 0x8004278c: the pad of this tick.
    fn press(&mut self, a: &Fighter, v: &View) -> Pad {
        let mut pad = Pad::default();
        if let Some(p) = self.script.front_mut() {
            let Press { keys, plain, .. } = *p;
            p.ticks = p.ticks.saturating_sub(1);
            if p.ticks == 0 {
                self.script.pop_front();
            }
            let has = |key: u8| keys & key != 0;
            // The keys are for one who looks to the right. Others have them turned by quarters (0x8003f238).
            let quarters = ((eye::heading(a.face) - a.camera + 1536).rem_euclid(eye::ROUND) >> 10) as usize;
            let turns = |way: usize| has(1 << ((way + quarters) % 4));
            [pad.up, pad.right, pad.down, pad.left] = std::array::from_fn(turns);
            // (a jump, and a guard for one who crouches, are the same from both sides)
            if plain && (has(1) || has(4)) || has(128) && has(4) {
                [pad.up, pad.right, pad.down, pad.left] = [!has(4), false, has(4), false];
            }
            // (the two together are no spell there)
            pad.buttons = u8::from(has(32) && !has(16)) | u8::from(has(16)) << 1 | u8::from(has(64)) << 2 | u8::from(has(128)) << 3 | if plain { JUMP } else { 0 };
        }
        if v.me.is(HOLDS) {
            pad.buttons |= 8;
        }
        pad
    }
}

impl Fight {
    /// The pad of a fighter the computer plays.
    pub fn cpu(&mut self, i: usize, foe: Foe) -> Pad {
        let [a, b] = &mut self.players;
        let (a, b) = if i == 0 { (a, b) } else { (b, a) };
        a.decide(b, foe)
    }
}
impl Fighter {
    pub(super) fn decide(&mut self, other: &Fighter, foe: Foe) -> Pad {
        let library = self.library.clone();
        let Some(brain) = &library.brain else { return Pad::default() };
        let mut mind = std::mem::take(&mut self.mind);
        let pad = mind.think(self, other, foe, brain);
        self.mind = mind;
        pad
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::fight::Pick;
    use std::path::PathBuf;

    fn root() -> Result<PathBuf> {
        Ok(PathBuf::from(std::env::var_os("OK_TOBAL2_EXPORT").context("set OK_TOBAL2_EXPORT")?))
    }
    /// Ten rounds, one with every starter as the computer's fighter: how many it won, its hits, and how
    /// often it left the ring by itself.
    fn rounds(foe: Foe, other: Option<Foe>) -> Result<(usize, u32, usize)> {
        rounds_of(foe, other, 3)
    }
    fn rounds_of(foe: Foe, other: Option<Foe>, apart: usize) -> Result<(usize, u32, usize)> {
        let (mut won, mut hits, mut left) = (0, 0, 0);
        for slot in 0..10 {
            let mut f = Fight::matchup(&root()?, [Pick::first((slot + apart) % 10), Pick::first(slot)])?;
            let mut since = 0;
            while f.ended == 0 {
                let pads = [other.map_or_else(Pad::default, |o| f.cpu(0, o)), f.cpu(1, foe)];
                let before = f.hits;
                f.step(pads);
                since = if f.hits != before || f.pair.is_some() { 0 } else { since + 1 };
            }
            left += usize::from(f.ring_out && f.winner == Some(0) && since > 10);
            won += usize::from(f.winner == Some(1));
            hits += u32::from(f.hits[1]);
        }
        Ok((won, hits, left))
    }
    #[test]
    #[ignore = "needs OK_TOBAL2_EXPORT"]
    fn two_taps_dash_and_run_and_a_strike_out_of_it_differs() -> Result<()> {
        let mut f = Fight::load(&root()?)?;
        for (i, p) in f.players.iter_mut().enumerate() {
            p.pos = Vec2::X * if i == 0 { -7000. } else { 7000. };
        }
        let forward = Pad { right: true, ..Pad::default() };
        let mut ids = vec![];
        for (pad, ticks) in [(forward, 4), (Pad::default(), 4), (forward, 80), (Pad::default(), 40)] {
            for _ in 0..ticks {
                f.step([pad, Pad::default()]);
                if ids.last() != Some(&f.players[0].id) {
                    ids.push(f.players[0].id);
                }
            }
        }
        // (it stops after the left or the right foot)
        assert_eq!(ids[..7], [8, 1026, 83, 174, 175, 176, 175], "{ids:?}");
        assert!(ids[7..].iter().any(|id| [177, 178].contains(id)) && ids.last() == Some(&1026), "{ids:?}");
        for (ticks, buttons, strike) in [(30, 2, 1068), (30, 1, 1045), (30, 4, 1088)] {
            let mut f = Fight::load(&root()?)?;
            f.players[0].pos = Vec2::X * -7000.;
            for (pad, ticks) in [(forward, 4), (Pad::default(), 4), (forward, ticks), (Pad { buttons, ..forward }, 1)] {
                (0..ticks).for_each(|_| f.step([pad, Pad::default()]));
            }
            assert_eq!(f.players[0].id, strike);
        }
        Ok(())
    }
    #[test]
    #[ignore = "needs OK_TOBAL2_EXPORT"]
    fn it_beats_one_who_stands_still_and_stays_in_the_ring() -> Result<()> {
        let mut alone = 0;
        for (level, bout) in [(0, Bout::Round(0)), (1, Bout::Round(5)), (2, Bout::Round(12)), (1, Bout::Quest), (0, Bout::Training), (1, Bout::Training), (2, Bout::Training)] {
            let (won, hits, left) = rounds(Foe { level, bout }, None)?;
            assert!(won >= 9 && hits >= 40, "{level} {bout:?}: {won} rounds, {hits} hits");
            alone += left;
        }
        // (a strike near the edge can still carry it over)
        assert!(alone <= 1, "{alone} of 40");
        Ok(())
    }
    #[test]
    #[ignore = "needs OK_TOBAL2_EXPORT"]
    fn the_last_opponents_fight_better_than_the_first() -> Result<()> {
        let of = |level, rungs: [usize; 3]| -> Result<usize> {
            let rounds = |(rung, apart)| Ok(rounds_of(Foe { level, bout: Bout::Round(rung) }, Some(Foe::usual(1)), apart)?.0);
            rungs.into_iter().flat_map(|r| [2, 5, 8].map(|apart| (r, apart))).map(rounds).sum()
        };
        let (first, last) = (of(0, [0, 1, 2])?, of(2, [10, 11, 12])?);
        assert!(last > first, "{first} and {last} of 90");
        Ok(())
    }
    #[test]
    #[ignore = "needs OK_TOBAL2_EXPORT"]
    fn it_pulls_and_throws_out_of_a_hold() -> Result<()> {
        let (mut pulled, mut thrown) = (0, 0);
        // (a few fights can go by without any)
        for (slot, apart) in (0..10).flat_map(|slot| [1, 3, 6].map(|apart| (slot, apart))) {
            let foe = Foe { level: 2, bout: Bout::Round(12) };
            let mut f = Fight::matchup(&root()?, [Pick::first((slot + apart) % 10), Pick::first(slot)])?;
            let mut was = None;
            while f.ended == 0 {
                let pads = [f.cpu(0, foe), f.cpu(1, foe)];
                f.step(pads);
                let now = f.pair.map(|g| g.now());
                if let (Some((from, by, pulls, hurts)), true) = (now, now != was) {
                    pulled += usize::from(pulls > 0);
                    thrown += usize::from(from == by && hurts);
                }
                was = now;
            }
        }
        assert!(pulled > 0 && thrown > 0, "{pulled} pulls, {thrown} throws");
        Ok(())
    }
    #[test]
    #[ignore = "needs OK_TOBAL2_EXPORT"]
    fn up_goes_to_the_same_side_for_both() -> Result<()> {
        for i in 0..2 {
            let mut f = Fight::load(&root()?)?;
            let (was, up) = (f.players[i].pos, -f.players[i].face.perp());
            for _ in 0..30 {
                let mut pads = [Pad::default(); 2];
                // (the one on the right sees the pad turned around)
                (pads[i].up, pads[i].down) = (i == 0, i == 1);
                f.step(pads);
            }
            assert!((f.players[i].pos - was).dot(up) > 1000.);
        }
        Ok(())
    }
    #[test]
    #[ignore = "needs OK_TOBAL2_EXPORT"]
    fn the_same_fight_goes_the_same_way() -> Result<()> {
        let run = || -> Result<_> {
            let mut f = Fight::load(&root()?)?;
            for _ in 0..900 {
                let pads = [0, 1].map(|i| f.cpu(i, Foe::usual(2)));
                f.step(pads);
            }
            Ok((f.players.each_ref().map(|p| (p.pos, p.hp, p.id)), f.hits))
        };
        assert_eq!(run()?, run()?);
        Ok(())
    }
}
