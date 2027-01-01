//! What flies: the spells of some fighters, and what a hero of Quest throws (0x8002e230, 0x80093ce0, 0x8008f89c).
use super::*;
use crate::rules::burst::{Spark, Width};
use crate::rules::quest::items::{Item, Pack};
use glam::Mat3;

/// What the hands do with a thing, each in a clip of its own (0x8002e230).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Deed {
    Take,
    Throw,
    Drink,
    Drop,
    Eat,
    /// Dynamite goes off in the hand at once.
    Light,
}
impl Deed {
    pub(super) const ALL: [Self; 5] = [Self::Take, Self::Throw, Self::Drink, Self::Drop, Self::Eat];
    pub(super) fn clip(self) -> u16 {
        match self {
            Self::Take => 402,
            Self::Throw => 404,
            Self::Drink => 405,
            Self::Drop => 406,
            Self::Eat => 407,
            Self::Light => 0,
        }
    }
    fn lets_go(self) -> bool {
        matches!(self, Self::Throw | Self::Drop)
    }
}
/// How fast a thrown thing is ahead and up, and what it loses in a tick. The original counts in 64ths.
const AHEAD: f32 = 9830. / 64.;
const UP: f32 = 3276. / 64.;
const FALL: f32 = 677. / 64.;
/// How much of its weight holds a thing back on the ground.
const RUB: f32 = 0.75;
/// A thing lies this high.
pub const REST: f32 = 100.;
const LIFE: u8 = 92;
/// Two things touch if their middles are not farther apart (0x800d5864).
const MEETS: Vec3 = Vec3::new(512., 400., 512.);
/// What each point of health in a spell does (0x8004e2dc), and the health that every one costs. It never takes the last point.
const POWER: i32 = 3;
const COST: i32 = 20;
/// How thick most of them are, and how fast.
const THICK: f32 = 307.;
const SPEED: f32 = 160.;
/// The lob of a spell: ahead, up, how it falls, and how far its caster moves it each tick.
const LOB: [f32; 4] = [113., 224., 20., 96.];
/// The ticks before a beam leaves the hand, and what it grows by.
const WAITS: u8 = 5;
const GROWS: f32 = 240.;
/// A beam gets this much wider in a tick, up to about so much, and narrower at its end (0x80086188).
const WIDENS: f32 = 20.;
const WIDEST: f32 = 102.;
/// A ball gets this much wider in a tick, up to about so much, and narrower at its end (0x80081ad0).
const SWELLS: f32 = 51.;
const BALL: f32 = 512.;
/// A wave has another spike after so many ticks (0x80083db4).
const SPIKES: usize = 4;
/// A bolt is there for so long after its hit, or its caster (0x80081f64).
const LINGERS: u8 = 32;

/// Something else each time, below what is asked for.
fn random(seed: u32) -> impl FnMut(u32) -> u32 {
    let mut state = seed.wrapping_mul(0x9e37_79b9) | 1;
    move |n| {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        (state >> 8) % n
    }
}

/// What a spell sends out, by the fifth byte of its command (0x80099cf4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Spell {
    /// Straight ahead (0x80085a38).
    Orb,
    /// The same, but not there before it flies (0x8009a580).
    Disc,
    /// In an arc that its caster can move, until it bursts on the ground (0x80085458, 0x80085250).
    Lob,
    Burst,
    /// Out of the hand and longer and longer, as long as its caster stays in the move (0x80082a08).
    Beam,
    /// Grows where it is made, comes down, and leaps from the ground (0x800812c0).
    Ball,
    /// Along the ground (0x800836f0).
    Wave,
    /// From the hand to where the opponent is and half as far again (0x80081b9c).
    Bolt,
    /// A cloud before a mouth (0x80084f08). It costs nothing.
    Breath,
}
impl Spell {
    fn read(kind: u8) -> Option<Self> {
        match kind {
            1 | 9 => Some(Self::Orb),
            3 => Some(Self::Disc),
            4 => Some(Self::Lob),
            5 => Some(Self::Beam),
            7 => Some(Self::Ball),
            8 => Some(Self::Bolt),
            11 => Some(Self::Wave),
            14 => Some(Self::Breath),
            _ => None,
        }
    }
    /// How many ticks it flies.
    fn life(self) -> u8 {
        match self {
            Self::Orb => 42,
            Self::Disc | Self::Ball => 64,
            Self::Lob => 180,
            Self::Burst => 16,
            Self::Beam => 64 + WAITS,
            Self::Wave | Self::Breath => 96,
            // (as long as its caster stays in the move, and then 32)
            Self::Bolt => u8::MAX,
        }
    }
    /// It also hits in the hand, and is there with it.
    fn handy(self) -> bool {
        matches!(self, Self::Orb | Self::Lob | Self::Breath | Self::Bolt)
    }
    /// It is gone when its caster leaves the move.
    fn bound(self) -> bool {
        matches!(self, Self::Beam | Self::Breath)
    }
}
/// A spell of a clip (0x800308c0): between two frames it is in one hand, which then lets it go. While a button is held the
/// clip goes round between two others; those of the creatures do not.
#[derive(Clone, Copy, Debug)]
pub(super) struct Cast {
    spell: Spell,
    shows: usize,
    flies: usize,
    joint: usize,
    round: [usize; 2],
    /// Which way a breath goes from its joint, and how fast.
    blows: Vec3,
}
impl Cast {
    pub fn read(script: &[u8]) -> Option<Self> {
        match *script {
            [0x1c, shows, flies, joint, kind, from, to, _, way, ..] if from <= to && joint < 30 => {
                // (0x80098130)
                let far = f32::from(way >> 3) * 8.;
                let blows = [Vec3::X, Vec3::Y, Vec3::Z, -Vec3::X, -Vec3::Y, -Vec3::Z, Vec3::X + Vec3::Y, Vec3::X + Vec3::Z][usize::from(way & 7)] * far;
                Some(Self { spell: Spell::read(kind)?, shows: shows.into(), flies: flies.into(), joint: joint.into(), round: [from.into(), to.into()], blows })
            }
            _ => None,
        }
    }
}

/// Something a hero can throw. A stone does no damage.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Thing {
    pub item: Item,
    /// Its model.
    pub kind: u8,
    pub damage: i32,
    /// It goes off in flames.
    pub blast: bool,
}
impl Thing {
    fn potion(&self) -> bool {
        self.item.potion()
    }
    /// Food hardly hurts, and falls down after it (0x80094248).
    fn food(&self) -> bool {
        self.damage == 1
    }
    fn stone(&self) -> bool {
        self.item.id() == Item::STONE
    }
}
/// The lights of a breath (0x80084f08, 0x8007d4c4): one more comes out of the mouth in each tick, and all slow down. Those
/// of a ball stay where it was, and are its tail (0x80085a38, 0x80085458).
#[derive(Clone, Copy, Debug, PartialEq)]
struct Cloud {
    /// Where each is and how it goes, the youngest first.
    lights: [(Vec3, Vec3); PUFFS],
    /// How many there have been, and for how many ticks there have been no more.
    born: usize,
    late: usize,
}
/// How many ticks each of them lasts.
const PUFFS: usize = 32;
impl Cloud {
    const NONE: Self = Self { lights: [(Vec3::ZERO, Vec3::ZERO); PUFFS], born: 0, late: 0 };
    fn step(&mut self, new: Option<(Vec3, Vec3)>) {
        self.lights.rotate_right(1);
        match new {
            Some(light) => (self.lights[0], self.born) = (light, self.born + 1),
            None => self.late += 1,
        }
        for (at, by) in &mut self.lights {
            *by *= 250. / 256.;
            *at = (*at + *by).with_y((at.y + by.y).max(0.));
        }
    }
    fn shift(&mut self, by: Vec3) {
        self.lights.iter_mut().for_each(|l| l.0 += by);
    }
    /// Those that are there, with their age.
    fn there(&self) -> impl DoubleEndedIterator<Item = (usize, Vec3)> + '_ {
        (self.late..PUFFS.min(self.late + self.born)).map(|age| (age, self.lights[age].0))
    }
}
#[derive(Clone, Copy)]
pub struct Projectile {
    pub pos: Vec3,
    pub(super) velocity: Vec3,
    pub(super) damage: i32,
    pub(super) life: u8,
    /// Thrown by a hero of Quest: levels do not count.
    pub thing: Option<Thing>,
    /// What a caster sent out, by which clip and from where.
    magic: Option<(Spell, u16, Vec3)>,
    /// Still with the one who casts it.
    held: bool,
    /// Which sprite of file 1089 a spell shows.
    pub look: usize,
    cloud: Option<Cloud>,
    /// How wide a beam is, or the glow in the hand before it.
    wide: f32,
    /// It has hit, and is only light now.
    spent: bool,
    /// For how long it has flown, or what is left of it has been there.
    age: u8,
    /// How a blade lies in the hand, and spins from then on.
    turn: Mat3,
    /// Where a bolt goes.
    aim: Vec3,
    /// How long ago a ball leapt from the ground.
    leapt: Option<u8>,
}
/// One of the lines of a bolt, and how white its ends are.
pub struct Branch {
    pub ends: [Vec3; 2],
    pub light: [u8; 2],
}
/// One of the spikes of a wave (0x80083534).
pub struct Spike {
    pub at: Vec3,
    pub height: f32,
    age: u8,
}
impl Spike {
    /// Four lights that fly off along the ground.
    pub fn sparks(&self) -> impl Iterator<Item = Spark> + '_ {
        let (age, left) = (f32::from(self.age), f32::from(8_u8.saturating_sub(self.age)));
        [Vec3::X, Vec3::Z, -Vec3::X, -Vec3::Z].into_iter().filter(move |_| left > 0.).map(move |way| Spark {
            at: self.at + Vec3::Y * 102. + way * 80. * age,
            width: Width::World(819. * left / 8.),
            light: 128,
        })
    }
}
/// How a beam looks (0x80082d20).
pub struct Beam {
    pub from: Vec3,
    pub to: Vec3,
    /// How far its light goes up and down. None in the hand.
    pub half: f32,
    /// How wide the light is where it comes from.
    pub glow: f32,
}
/// What a missile did.
#[derive(Clone, Copy)]
pub(super) struct Strike {
    pub touch: Touch,
    pub thing: Option<Thing>,
}
impl Strike {
    /// The potion that broke on somebody.
    pub fn potion(&self) -> Option<u8> {
        self.thing.filter(Thing::potion).map(|t| t.item.id())
    }
    /// The gem that somebody wears from now on.
    pub fn gem(&self) -> Option<Item> {
        self.thing.map(|t| t.item).filter(|item| item.gem())
    }
    pub fn catches(&self) -> bool {
        self.thing.is_some_and(|t| t.stone())
    }
}
impl Projectile {
    fn thrown(thing: Thing, pos: Vec3, velocity: Vec3) -> Self {
        Self {
            pos,
            velocity,
            damage: thing.damage,
            life: LIFE,
            thing: Some(thing),
            magic: None,
            held: false,
            look: 0,
            cloud: None,
            wide: 0.,
            spent: false,
            age: 0,
            turn: Mat3::IDENTITY,
            aim: Vec3::ZERO,
            leapt: None,
        }
    }
    /// A spell that is still with its caster.
    fn conjure(spell: Spell, by: &Fighter, pos: Vec3) -> Self {
        // (0x80085310)
        let look = [55, 54, 57, 58, 58, 58, 53].get(roster::disc_id(by.pick.slot)).copied().unwrap_or(58);
        Self {
            pos,
            velocity: Vec3::ZERO,
            damage: by.charge * POWER,
            life: spell.life(),
            thing: None,
            magic: Some((spell, by.id, pos)),
            held: true,
            look,
            cloud: None,
            wide: 0.,
            spent: false,
            age: 0,
            turn: Mat3::IDENTITY,
            aim: Vec3::ZERO,
            leapt: None,
        }
    }
    /// How thick a spell is now.
    pub(super) fn thick(&self) -> f32 {
        match self.magic {
            Some((Spell::Ball | Spell::Bolt, ..)) => 204.,
            Some((Spell::Breath, ..)) => 614.,
            Some((spell @ Spell::Burst, ..)) => 358. + 80. * f32::from(spell.life() - self.life),
            _ => THICK,
        }
    }
    /// Those that shrink, and how wide they are.
    pub fn puffs(&self) -> impl Iterator<Item = (Vec3, f32)> + '_ {
        let wide = if matches!(self.magic, Some((Spell::Breath, ..))) { 1228. } else { 512. };
        let tail = self.cloud.iter().flat_map(Cloud::there).map(move |(age, at)| (at, wide * (PUFFS - age) as f32 / PUFFS as f32));
        // (a burst is a ring of 16 along the ground)
        let burst = self.magic.filter(|m| m.0 == Spell::Burst && self.life > 0).map(|_| f32::from(Spell::Burst.life() - self.life));
        let ring = burst.into_iter().flat_map(move |age| {
            (0..16).map(move |i| {
                let (sin, cos) = (i as f32 * std::f32::consts::TAU / 16.).sin_cos();
                (self.pos + Vec3::new(cos, 0., sin) * 80. * age, 716. * (16. - age) / 16.)
            })
        });
        // (and what a ball throws up where it leaps: 8 of them, 0x80081538)
        let leapt = self.leapt.filter(|t| *t < 8).and_then(|t| Some((f32::from(t), self.magic?.2)));
        let dust = leapt.into_iter().flat_map(|(age, at)| {
            (0..8).map(move |i| {
                let (sin, cos) = (i as f32 * std::f32::consts::TAU / 8.).sin_cos();
                (at + Vec3::new(cos, 0., sin) * 48. * age, 409. * (8. - age) / 8.)
            })
        });
        tail.chain(ring).chain(dust)
    }
    /// What is left of it to see when it is over.
    pub(super) fn fades(&self) -> Option<Self> {
        if matches!(self.magic, Some((Spell::Ball, ..))) {
            return Some(Self { life: 0, damage: 0, ..*self });
        }
        if matches!(self.magic, Some((Spell::Wave, ..))) {
            // (no spike comes any more after so much of its life)
            return (!self.held).then_some(*self);
        }
        (self.cloud.is_some() || self.shines()).then_some(Self { life: 0, damage: 0, ..*self })
    }
    /// One tick of that. False when nothing is left.
    pub(super) fn fade(&mut self) -> bool {
        if matches!(self.magic, Some((Spell::Ball, ..))) {
            // (it goes on as it was)
            self.pos += self.velocity;
            self.wide = (self.wide - SWELLS).max(0.);
            self.pass();
            return self.wide > 0. || self.leapt.is_some_and(|t| t < 8);
        }
        if matches!(self.magic, Some((Spell::Wave, ..))) {
            self.age += 1;
            return self.spikes().next().is_some();
        }
        if self.shines() {
            self.wide -= WIDENS;
            return self.wide > 0.;
        }
        self.cloud.as_mut().is_some_and(|c| (c.step(None), c.there().next().is_some()).1)
    }
    /// Those of a wave that are there now, the oldest first: up in 4 ticks, and down in 16.
    pub fn spikes(&self) -> impl Iterator<Item = Spike> + '_ {
        let from = self.magic.filter(|m| m.0 == Spell::Wave && !self.held).map(|m| m.2.with_y(0.));
        let comes = Spell::Wave.life() - self.life.min(Spell::Wave.life());
        from.into_iter().flat_map(move |from| {
            (1..=comes.min(self.age)).step_by(SPIKES).map(move |t| (t, self.age - t)).filter(|(_, age)| *age < 20).map(move |(t, age)| Spike {
                at: from + self.velocity * f32::from(t),
                height: 1536. * if age <= 4 { f32::from(age) / 4. } else { f32::from(20 - age) / 16. },
                age,
            })
        })
    }
    /// Where the blade of Oliems is and how it lies, and the same for the two ticks before (0x8009a6e8).
    pub fn blades(&self) -> impl Iterator<Item = (Vec3, Mat3)> + '_ {
        let flies = !self.held && matches!(self.magic, Some((Spell::Disc, ..)));
        (0..3).filter(move |ago| flies && *ago < self.age).map(|ago| {
            let spun = f32::from(self.age - ago) * -256. * PART;
            (self.pos - self.velocity * f32::from(ago), self.turn * Mat3::from_rotation_x(spun))
        })
    }
    fn pass(&mut self) {
        self.age = self.age.wrapping_add(1);
        self.leapt = self.leapt.map(|t| t.saturating_add(1));
    }
    /// How wide a ball that leaps is, and something else in each tick, below 256.
    pub fn ball(&self) -> Option<(f32, u32)> {
        let there = self.wide > 0. && matches!(self.magic, Some((Spell::Ball, ..)));
        there.then(|| (self.wide, u32::from(self.age).wrapping_mul(0x9e37_79b9) >> 24))
    }
    /// The lightning around it: six trees that grow from one side to the other (0x80080cb4).
    pub fn arcs(&self) -> Vec<[Vec3; 2]> {
        let mut arcs = Vec::new();
        let Some((wide, _)) = self.ball() else { return arcs };
        for tree in 0..6 {
            // (12 ticks to grow, and about 8 until there is another one)
            let time = u32::from(self.age) + tree * 7;
            let mut random = random(time / 20 * 6 + tree + 1);
            let place = |[along, around]: [f32; 2]| self.pos + Vec3::new(along.sin() * around.sin(), along.sin() * around.cos(), along.cos()) * wide / 2.;
            let mut tips = vec![[random(128) as f32 * PART, random(128) as f32 * PART]];
            let (mut points, mut grown) = (1, Vec::new());
            for _ in 0..time % 20 {
                if random(256) < 40 && tips.len() < 4 {
                    tips.push(tips[random(tips.len() as u32) as usize]);
                }
                points += tips.len();
                if points > 12 {
                    tips.clear();
                    break;
                }
                for tip in &mut tips {
                    let old = *tip;
                    let side = random(128) as f32 + 127.;
                    *tip = [old[0] + (240 + random(128)) as f32 * PART, old[1] + if random(2) == 0 { side } else { -side } * PART];
                    grown.push([place(old), place(*tip)]);
                }
            }
            // (one that is as large as it can be is gone)
            if !tips.is_empty() {
                arcs.extend(grown);
            }
        }
        arcs
    }
    /// The lightning of a bolt: a tree of 8 steps to its end, another one in each tick (0x80080958, 0x80081b9c).
    pub fn bolt(&self) -> Vec<Branch> {
        let mut branches = Vec::new();
        let Some((_, _, from)) = self.magic.filter(|m| m.0 == Spell::Bolt && !self.held) else { return branches };
        let mut random = random(u32::from(self.life) + 1);
        let mut tips = vec![from];
        for step in 0..8_u8 {
            let more = random(256) as usize;
            if step > 0 && more < 40 && tips.len() < 4 {
                tips.push(tips[more % tips.len()]);
            }
            for (i, tip) in tips.iter_mut().enumerate() {
                let old = *tip;
                // (only the first one goes on, the others stay about where they began)
                if i == 0 {
                    *tip = from.lerp(self.pos, f32::from(step) / 8.);
                }
                if step > 0 {
                    *tip += Vec3::new(random(512) as f32 - 256., random(256) as f32 - 128., random(512) as f32 - 256.);
                    branches.push(Branch { ends: [old, *tip], light: [step - 1, step].map(|s| 255 - 20 * s) });
                }
            }
        }
        branches
    }
    /// It stays where it hit something.
    pub(super) fn stays(&self) -> bool {
        self.shines() || matches!(self.magic, Some((Spell::Bolt, ..)))
    }
    /// It has hit: the light stays as long as its caster, or 32 ticks.
    pub(super) fn spend(&mut self) {
        self.spent = true;
        self.life = if self.shines() { self.life } else { self.life.min(LINGERS) };
    }
    /// One tick of a spell, and where it can hit in that.
    pub(super) fn goes(&mut self) -> Option<(Vec3, Vec3)> {
        let (spell, ..) = self.magic?;
        self.glide(spell).filter(|_| !self.spent)
    }
    /// A beam that has left the hand.
    fn shines(&self) -> bool {
        !self.held && self.life < Spell::Beam.life() - WAITS && matches!(self.magic, Some((Spell::Beam, ..)))
    }
    pub fn beam(&self) -> Option<Beam> {
        let (_, _, from) = self.magic.filter(|m| m.0 == Spell::Beam)?;
        if !self.shines() {
            return Some(Beam { from: self.pos, to: self.pos, half: 0., glow: 4. * self.wide });
        }
        // (it flickers: another width in each tick, 0x80082f48)
        let seed = (u32::from(self.life) * 64 + self.wide as u32).wrapping_mul(0x9e37_79b9) >> 20;
        Some(Beam { from, to: self.pos, half: self.wide, glow: 8. * self.wide * (seed as f32 / 4096. + 0.5) })
    }
    /// One tick of a spell.
    fn conjured(&mut self, spell: Spell, opponent: &Fighter) -> Option<Touch> {
        let (from, to) = self.glide(spell)?;
        self.touch(from, to, opponent).filter(|_| !self.spent)
    }
    /// The way of a spell in this tick, if it can hit something there.
    fn glide(&mut self, spell: Spell) -> Option<(Vec3, Vec3)> {
        let old = self.pos;
        if spell == Spell::Breath {
            // (only the oldest light hits, 0x8007e374)
            let (_, at) = self.cloud.as_ref()?.there().next_back()?;
            return Some((at, at));
        }
        self.life = self.life.saturating_sub(u8::from(!self.held));
        if let Some((Spell::Bolt, _, from)) = self.magic {
            // (half as far again as what it is for, in 27 ticks)
            self.age = if self.held { 0 } else { (self.age + 1).min(27) };
            self.pos = from.lerp(self.aim, f32::from(self.age) / 18.);
            return Some((self.pos, self.pos));
        }
        let ball = matches!(spell, Spell::Orb | Spell::Lob);
        if ball || spell == Spell::Burst {
            self.cloud.get_or_insert(Cloud::NONE).step(ball.then_some((old, Vec3::ZERO)));
        }
        if spell == Spell::Beam && self.shines() {
            let begins = self.life + 1 == Spell::Beam.life() - WAITS;
            let wide = if begins { 0. } else { self.wide };
            self.wide = if wide < WIDEST { wide + WIDENS } else { wide };
        }
        if spell != Spell::Beam || self.shines() {
            self.pos += self.velocity;
        }
        match spell {
            Spell::Lob if !self.held => {
                self.velocity.y -= LOB[2];
                if self.pos.y < 0. {
                    self.pos.y = 0.;
                    self.velocity = Vec3::ZERO;
                    self.life = Spell::Burst.life();
                    self.magic = self.magic.map(|(_, id, from)| (Spell::Burst, id, from));
                }
            }
            Spell::Disc if !self.held => self.pass(),
            Spell::Ball if !self.held => {
                self.pass();
                if self.pos.y < BALL / 2. && self.velocity.y < 0. {
                    self.pos.y = BALL / 2.;
                    self.velocity.y = -self.velocity.y;
                    self.leapt = Some(0);
                    self.magic = self.magic.map(|(spell, id, _)| (spell, id, self.pos.with_y(0.)));
                }
            }
            _ => {}
        }
        if self.held && !spell.handy() {
            return None;
        }
        if spell == Spell::Wave {
            // (the last spike that was there before this tick, 0x80083784)
            let at = self.spikes().last().map(|s| s.at.with_y(512.));
            self.age += 1;
            return at.map(|at| (at, at));
        }
        if spell == Spell::Beam {
            // (in one tick where it begins, in the next where it ended, 0x80082c10)
            let age = Spell::Beam.life() - WAITS - self.life.min(Spell::Beam.life() - WAITS);
            let at = if age % 2 == 1 { self.magic?.2 } else { old };
            return (age > 0).then_some((at, at));
        }
        Some((old, self.pos))
    }
    fn touch(&self, from: Vec3, to: Vec3, opponent: &Fighter) -> Option<Touch> {
        let (_, point) = body::meet(from, to, self.thick(), &opponent.volumes).filter(|_| !opponent.safe())?;
        let damage = if roster::disc_id(opponent.pick.slot) == 12 { self.damage / POWER } else { self.damage };
        Some(Touch { damage, point, guarded: opponent.state == State::Guard, part: 0, thrown: false, spheres: 0 })
    }
    pub(super) fn step(&mut self, opponent: &Fighter) -> Option<Touch> {
        if let Some((spell, ..)) = self.magic {
            return self.conjured(spell, opponent);
        }
        self.pos += self.velocity;
        self.velocity.y -= FALL;
        self.life = self.life.saturating_sub(1);
        let center = opponent.target(0);
        let gap = self.pos - center;
        if !opponent.safe() && gap.y.abs() < 720. && gap.x * gap.x + gap.z * gap.z < 390. * 390. {
            return Some(Touch { damage: self.damage, point: self.pos, guarded: opponent.state == State::Guard, part: 0, thrown: true, spheres: 0 });
        }
        None
    }
    /// A thing that hit nothing falls, and is too slow to hurt then.
    fn drop(&mut self) {
        self.pos += self.velocity;
        self.velocity.y -= FALL;
        self.land();
    }
    fn land(&mut self) {
        if self.pos.y <= REST {
            self.pos.y = REST;
            // (it keeps half of its speed away from the ground, 0x800a1518, and slides to a stop at last, 0x800a11c0)
            if self.velocity.y < -5. * FALL {
                self.velocity.y /= -2.;
                return;
            }
            let along = self.velocity.with_y(0.);
            self.velocity = along.clamp_length_max((along.length() - RUB * FALL).max(0.));
        }
    }
    /// Back from where the room ends.
    pub fn collide(&mut self, old: Vec3, open: impl Fn(f32, f32) -> bool) {
        if !open(self.pos.x, self.pos.z) && open(old.x, old.z) {
            let blocked = [!open(self.pos.x, old.z), !open(old.x, self.pos.z)];
            self.bounce(old, if blocked == [false; 2] { [true; 2] } else { blocked });
        }
    }
    /// One tick of what the hero lets go where nobody fights. True when it lies still.
    pub fn drift(&mut self, open: impl Fn(f32, f32) -> bool) -> bool {
        let old = self.pos;
        self.life = self.life.saturating_sub(1);
        self.drop();
        if self.pos.y <= REST {
            self.life = 0;
        }
        self.collide(old, open);
        self.pos.y <= REST && self.velocity == Vec3::ZERO
    }
    /// What it is on the floor, and where.
    pub fn lies(&self) -> Option<(Item, [i32; 2])> {
        Some((self.thing?.item, [self.pos.x, self.pos.z].map(|v| v.round() as i32)))
    }
    /// What becomes of something that lies there when this one is thrown onto it, if the two mix.
    pub fn meets(&self, at: Vec3, lies: Item, pack: &Pack) -> Option<Item> {
        // (what has bounced is too slow for it)
        let near = self.life > 0 && (self.pos - at).abs().cmplt(MEETS).all();
        pack.blend(lies, self.thing.filter(|_| near)?.item)
    }
    /// Back from a wall on the way along x or z.
    fn bounce(&mut self, old: Vec3, blocked: [bool; 2]) {
        if blocked[0] {
            (self.pos.x, self.velocity.x) = (old.x, -self.velocity.x / 2.);
        }
        if blocked[1] {
            (self.pos.z, self.velocity.z) = (old.z, -self.velocity.z / 2.);
        }
        if blocked != [false; 2] {
            self.life = 0;
        }
    }
}
/// All missiles of a fight: one of each fighter in the air, and the things that missed.
#[derive(Clone, Default)]
pub struct Missiles {
    pub flying: Vec<Option<Projectile>>,
    pub fallen: Vec<Projectile>,
    /// The tails of the spells that are over.
    fading: Vec<Projectile>,
}
impl Missiles {
    pub fn new(n: usize) -> Self {
        Self { flying: vec![None; n], ..Self::default() }
    }
    pub fn all(&self) -> impl Iterator<Item = &Projectile> {
        self.flying.iter().flatten().chain(&self.fallen)
    }
    /// Those that one sees.
    pub fn seen(&self) -> impl Iterator<Item = &Projectile> {
        self.all().chain(&self.fading)
    }
    fn fade(&mut self) {
        self.fading.retain_mut(Projectile::fade);
    }
    pub fn all_mut(&mut self) -> impl Iterator<Item = &mut Projectile> {
        self.flying.iter_mut().flatten().chain(&mut self.fallen)
    }
    /// Everything, to go on elsewhere.
    pub fn take(&mut self) -> Vec<Projectile> {
        self.flying.iter_mut().filter_map(|p| p.take_if(|p| p.thing.is_some())).chain(self.fallen.drain(..)).collect()
    }
    /// One tick of the spells where nobody fights. Points are about the hero, who has gone so far.
    pub fn roam(&mut self, by: Vec3, open: impl Fn(f32, f32) -> bool) {
        self.fade();
        for p in &mut self.fading {
            p.pos -= by;
            p.magic.iter_mut().for_each(|m| m.2 -= by);
            p.cloud.iter_mut().for_each(|c| c.shift(-by));
        }
        for flying in &mut self.flying {
            let Some(p) = flying else { continue };
            if let Some(cloud) = &mut p.cloud {
                cloud.shift(-by);
            }
            let Some((spell, _, from)) = &mut p.magic else { continue };
            if !p.held {
                *from -= by;
                p.pos -= by;
            }
            let spell = *spell;
            p.glide(spell);
            if p.life == 0 || !p.held && !open(p.pos.x, p.pos.z) {
                self.fading.extend(p.fades());
                *flying = None;
            }
        }
    }
    /// What a fighter has thrown goes into something that lies in its way, if the two mix. False where nothing does.
    pub fn mix(&mut self, i: usize, at: Vec3, lies: &mut Item, pack: &Pack) -> bool {
        let Some(mixed) = self.flying[i].as_ref().and_then(|p| p.meets(at, *lies, pack)) else { return false };
        *lies = mixed;
        self.flying[i] = None;
        true
    }
    /// The same with what fell down in this fight.
    pub(super) fn blend(&mut self, i: usize, pack: &Pack) {
        for k in 0..self.fallen.len() {
            let p = self.fallen[k];
            let Some(mut item) = p.thing.map(|t| t.item) else { continue };
            if self.mix(i, p.pos, &mut item, pack) {
                self.fallen[k].thing = pack.thing(item);
                return;
            }
        }
    }
    pub fn free(&self, i: usize) -> bool {
        self.flying[i].is_none()
    }
    /// The fallen ones, once in a tick.
    pub(super) fn settle(&mut self) {
        self.fallen.iter_mut().for_each(Projectile::drop);
        self.fade();
    }
    /// What the hands or a spell let go.
    pub fn release(&mut self, i: usize, actor: &mut Fighter) {
        actor.work();
        match actor.toss() {
            Some((thing, true)) => self.flying[i] = Some(thing),
            Some((thing, false)) => self.fallen.push(thing),
            None => {}
        }
        let before = self.flying[i];
        actor.hold(&mut self.flying[i]);
        if self.flying[i].is_none() {
            self.fading.extend(before.and_then(|p| p.fades()));
        }
    }
    /// One tick of the missile of a fighter. A stone catches one who is weak. It does nothing to others, and no guard helps
    /// against it.
    pub(super) fn fly(&mut self, i: usize, foe: &Fighter, rival: Option<&Rival>) -> Option<Strike> {
        let p = self.flying[i].as_mut()?;
        let touch = p.step(foe);
        let thing = p.thing;
        let stone = thing.is_some_and(|t| t.stone());
        let hit = touch.filter(|_| match thing.map(|t| t.item) {
            Some(item) if item.gem() => rival.is_some_and(|r| r.accepts(item, foe.hp)),
            _ => !stone || foe.hp <= Progress::weak(rival.map(|r| &r.enemy)),
        });
        if hit.is_some() && p.stays() {
            p.spend();
            return hit.map(|touch| Strike { touch, thing });
        }
        if hit.is_some() {
            if thing.is_some_and(|t| t.food()) {
                let back = p.velocity * Vec3::new(-0.5, 0.5, -0.5);
                self.fallen.push(Projectile { velocity: back, life: 0, ..*p });
            }
            self.fading.extend(p.fades());
            self.flying[i] = None;
            return hit.map(|touch| Strike { touch: if stone { Touch { damage: foe.hp, guarded: false, ..touch } } else { touch }, thing });
        }
        if touch.is_some() {
            // (it falls back from the body)
            p.velocity *= Vec3::new(-0.5, 0.5, -0.5);
            p.life = 0;
        }
        if thing.is_some() && p.pos.y < REST {
            p.land();
            p.life = 0;
        }
        if p.life == 0 {
            let p = *p;
            self.flying[i] = None;
            self.fallen.extend(thing.map(|_| p));
            self.fading.extend(p.fades());
        }
        None
    }
}
impl Fighter {
    /// The thing in its hands, and where that is: between them (0x80093dd4).
    pub fn carried(&self) -> Option<(Vec3, Thing)> {
        self.holds.map(|thing| ((self.target(4) + self.target(5)) / 2., thing))
    }
    /// Begin with something, if it is free to.
    pub fn begins(&mut self, deed: Deed) -> bool {
        if !matches!(self.state, State::Idle | State::Walk | State::Guard) {
            return false;
        }
        (self.deed, self.done) = (None, None);
        if self.library.clips.contains_key(&deed.clip()) {
            self.begin(deed.clip(), State::Strike);
            self.deed = Some(deed);
        } else {
            self.done = Some(deed);
        }
        true
    }
    pub(super) fn busy(&self) -> bool {
        self.state == State::Strike && Deed::ALL.iter().any(|d| d.clip() == self.id)
    }
    /// With the guard up the buttons are for the thing in the hand (0x8003a1b0). In a hold they strike.
    pub fn handle(&mut self, pack: &Pack, pad: &mut Pad, free: bool) {
        self.holds = pack.ready().map(|r| r.2);
        self.pressed &= pad.buttons & 8 != 0 && pad.buttons & 7 != 0;
        let deed = pack.deed(pad.buttons).filter(|_| self.state != State::Paired && pack.status.out == 0);
        if self.pressed || deed.is_some() {
            pad.buttons = 0;
        }
        if let Some(deed) = deed.filter(|&d| !self.pressed && (free || !d.lets_go())) {
            self.pressed = self.begins(deed);
        }
    }
    /// What they have done changes the pack.
    pub fn finish(&mut self, pack: &mut Pack, hp: &mut u16) -> Option<Deed> {
        let deed = self.done.take()?;
        if deed == Deed::Light {
            self.say(Noise::Effect(BLAST));
        }
        pack.did(deed, hp);
        self.holds = pack.ready().map(|r| r.2);
        Some(deed)
    }
    /// In the middle of the clip it is done. One who is struck before that keeps the thing.
    fn work(&mut self) {
        let Some(deed) = self.deed else { return };
        if self.state != State::Strike || self.id != deed.clip() {
            self.deed = None;
        } else if self.frame > self.library.clips[&self.id].startup {
            (self.deed, self.done) = (None, Some(deed));
        }
    }
    /// What the hands let go, and whether it was thrown. Of some stones that is one.
    fn toss(&mut self) -> Option<(Projectile, bool)> {
        let deed = self.done.filter(|d| d.lets_go())?;
        let (pos, mut thing) = self.carried()?;
        let throws = deed == Deed::Throw;
        self.holds = None;
        if throws && thing.stone() {
            thing.item = Item::with(Item::STONE, 1).owned(thing.item.unpaid());
        }
        let velocity = if throws { Vec3::new(self.face.x * AHEAD, UP, self.face.y * AHEAD) } else { Vec3::ZERO };
        Some((Projectile::thrown(thing, pos, velocity), throws))
    }
    /// Health goes into the orb. The bar shows it at once.
    fn pay(&mut self, n: i32) {
        self.hp -= n;
        self.trail = self.hp;
        self.charge += n;
    }
    /// One tick of a spell. True when its clip goes round once more.
    pub(super) fn conjure(&mut self, held: bool) -> bool {
        let Some(cast) = self.library.clips[&self.id].cast.filter(|_| self.state == State::Strike && !self.charged) else { return false };
        let [from, to] = cast.round;
        if self.hp < 2 {
            self.charged = true;
        } else if self.charge == 0 {
            let cost = (self.hp - 1).min(COST);
            if cast.spell == Spell::Breath {
                self.charge = cost;
            } else {
                self.pay(cost);
            }
            self.charged = from == 0;
        } else if self.frame >= from {
            self.pay(1);
            if !held {
                (self.frame, self.charged) = (to, true);
            } else if self.frame >= to {
                self.frame = from - 1;
                return true;
            }
        }
        false
    }
    /// Where a bolt leaves this joint (0x800f8e4c).
    fn sparks(&self, joint: usize) -> Vec3 {
        rig::skeleton(self, &self.shape.dimensions)[joint].transform_point3(Vec3::new(79., 670., -113.))
    }
    /// A spell is where the hand is until that lets it go, or gone with its clip.
    pub(super) fn hold(&mut self, orb: &mut Option<Projectile>) {
        let ahead = Vec3::new(self.face.x, 0., self.face.y);
        if let Some(p) = orb.as_mut().filter(|p| !p.held) {
            match p.magic {
                Some((Spell::Lob, ..)) => {
                    let way = self.history.held();
                    p.pos += ahead * LOB[3] * (f32::from(way & 1) - f32::from(way >> 1 & 1));
                }
                Some((Spell::Bolt, id, _)) => {
                    let from = self.library.clips[&id].cast.map_or(p.pos, |c| self.sparks(c.joint));
                    p.magic = Some((Spell::Bolt, id, from));
                    if self.id != id || self.state != State::Strike {
                        p.life = p.life.min(LINGERS);
                    }
                }
                Some((spell, id, _)) if spell.bound() && (self.id != id || self.state != State::Strike) => *orb = None,
                _ => {}
            }
            return;
        }
        let there = self.state == State::Strike && self.charge > 0 && (orb.is_some() || !self.cast);
        let cast = self.library.clips[&self.id].cast.filter(|c| there && self.frame >= c.shows);
        let before = orb.take();
        let Some(cast) = cast else { return };
        self.cast = true;
        let joint = rig::skeleton(self, &self.shape.dimensions)[cast.joint];
        let hand = Vec3::from(joint.translation);
        if cast.spell == Spell::Breath {
            let mut cloud = before.and_then(|p| p.cloud).unwrap_or(Cloud::NONE);
            let blows = self.frame < cast.shows + usize::from(cast.spell.life());
            cloud.step(blows.then(|| (hand, joint.transform_vector3(cast.blows))));
            let p = Projectile { cloud: Some(cloud), look: 58, ..Projectile::conjure(cast.spell, self, hand) };
            *orb = cloud.there().next().map(|_| p);
            return;
        }
        let held = self.frame < cast.flies;
        let pos = match cast.spell {
            Spell::Ball => before.map_or(hand + Vec3::Y * 512., |p| p.pos),
            Spell::Wave => hand.with_y(512.),
            Spell::Bolt => self.sparks(cast.joint),
            _ => hand,
        };
        let velocity = match cast.spell {
            _ if held => Vec3::ZERO,
            Spell::Lob => ahead * LOB[0] + Vec3::Y * LOB[1],
            Spell::Beam => ahead * GROWS,
            Spell::Bolt => Vec3::ZERO,
            Spell::Ball => ahead * 288. - Vec3::Y * 128.,
            _ => ahead * SPEED,
        };
        // (the glow of a beam grows in the hand, a quarter as fast)
        let wide = before.map_or(0., |p| p.wide);
        // (as the arm is when the clip gets it, and flat, 0x8009a640)
        let quarter = std::f32::consts::FRAC_PI_2;
        let turn = before.map_or_else(|| Mat3::from(joint.matrix3) * self.grown.recip() * Mat3::from_rotation_x(quarter) * Mat3::from_rotation_y(-quarter), |p| p.turn);
        let (aim, spent) = before.map_or((self.middle, false), |p| (p.aim, p.spent));
        let ball = cast.spell == Spell::Ball;
        let (most, more) = if ball { (BALL, SWELLS) } else { (WIDEST, WIDENS / 4.) };
        let wide = if wide < most { wide + more } else { wide };
        let age = before.filter(|_| ball).map_or(0, |p| p.age.wrapping_add(1));
        *orb = Some(Projectile { velocity, held, wide, age, turn, aim, spent, cloud: before.and_then(|p| p.cloud), ..Projectile::conjure(cast.spell, self, pos) });
    }
}
impl Motion {
    /// The hands do not strike while they throw.
    pub(super) fn harmless(mut self) -> Self {
        let active = self.frames.iter_mut().filter(|p| p.phase == Phase::Active);
        active.for_each(|p| p.phase = Phase::Recovery);
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    impl Fighter {
        fn hurl(&mut self, thing: Thing) -> bool {
            let does = self.begins(Deed::Throw);
            if does {
                self.holds = Some(thing);
            }
            does
        }
    }
    fn thrown(damage: i32) -> Projectile {
        let thing = Thing { item: Item::new(59), kind: 42, damage, blast: false };
        Projectile::thrown(thing, Vec3::Y * 1400., Vec3::new(0., UP, AHEAD))
    }
    #[test]
    fn a_thing_that_misses_flies_in_an_arc_and_comes_to_rest() {
        let mut all = Missiles::new(1);
        all.fallen.push(thrown(30));
        let mut top: f32 = 0.;
        for _ in 0..400 {
            all.settle();
            top = top.max(all.fallen[0].pos.y);
        }
        let last = all.fallen[0];
        all.settle();
        assert!((1450.0..1600.).contains(&top), "{top}");
        assert_eq!(last.pos.y, REST);
        assert!((7000.0..11000.).contains(&last.pos.z), "{}", last.pos.z);
        assert!(all.fallen[0].pos.distance(last.pos) < 1.);
    }
    #[test]
    #[ignore = "requires OK_TOBAL2_EXPORT"]
    fn health_goes_into_the_orb_as_long_as_a_button_is_held() -> Result<()> {
        let root = std::path::PathBuf::from(std::env::var_os("OK_TOBAL2_EXPORT").context("disc")?);
        for (slot, id, hold) in [(0, 1144, 1), (0, 1144, 150), (1, 2096, 1), (1, 2096, 150)] {
            let mut f = Fight::matchup(&root, [Pick::first(slot), Pick::first(3)])?;
            f.players[1].pos = Vec2::new(3000., 0.);
            let (mut near, mut far, mut ticks) = (0, 0, 0);
            while f.players[1].hp == HEALTH && ticks < 400 {
                // (High comes a little late)
                let buttons = [1, 1, 3][ticks.min(2)] * u8::from(ticks <= hold + 2);
                f.step([Pad { buttons, ..Pad::default() }, Pad::default()]);
                ticks += 1;
                if ticks == 4 {
                    assert_eq!(f.players[0].id, id);
                }
                match f.missiles.flying[0] {
                    Some(p) if p.held => near += 1,
                    Some(_) => far += 1,
                    None => {}
                }
            }
            let paid = HEALTH - f.players[0].hp;
            println!("{slot} {id} hold {hold}: {ticks} ticks, held {near}, flew {far}, paid {paid}, did {}", HEALTH - f.players[1].hp);
            assert!(near > 0 && far > 0, "{id}");
            assert!(if hold == 1 { paid == COST + 1 } else { paid > COST + 40 }, "{id} {paid}");
            assert_eq!(HEALTH - f.players[1].hp, (POWER * paid).min(HEALTH));
        }
        // Each has a spell of its own, and each one reaches: how far off the other one stands, and after how many ticks.
        for (slot, spell) in [Spell::Orb, Spell::Orb, Spell::Disc, Spell::Beam, Spell::Ball, Spell::Lob, Spell::Wave, Spell::Orb, Spell::Orb, Spell::Orb].into_iter().enumerate() {
            let mut f = Fight::matchup(&root, [Pick::first(slot), Pick::first(3)])?;
            f.players[1].pos = Vec2::new(3000., 0.);
            f.step([Pad::default(); 2]);
            f.step([Pad { buttons: 3, ..Pad::default() }, Pad::default()]);
            let id = f.players[0].id;
            assert_eq!(f.players[0].library.special, Some(id), "{slot}");
            assert_eq!(f.players[0].library.clips[&id].cast.map(|c| c.spell), Some(spell), "{slot}");
            let hit = (0..400).find(|_| {
                f.step([Pad::default(); 2]);
                f.players[1].hp < HEALTH
            });
            println!("{slot} {spell:?} {id} hits after {hit:?}: {}", HEALTH - f.players[1].hp);
            assert!(hit.is_some(), "{slot} {spell:?}");
            assert_eq!(HEALTH - f.players[1].hp, POWER * (COST + 1), "{slot} {spell:?}");
        }
        // Those of the creatures: what it costs, and does.
        for (slot, id, cost) in [(17, 11308, 0), (23, 11526, COST), (23, 11530, COST), (92, 15361, COST), (115, 18561, COST)] {
            let mut f = Fight::matchup(&root, [Pick::first(slot), Pick::first(3)])?;
            f.players[1].pos = Vec2::new(1800., 0.);
            f.step([Pad::default(); 2]);
            f.players[0].begin(id, State::Strike);
            let hit = (0..200).find(|_| {
                f.step([Pad::default(); 2]);
                f.players[1].hp < HEALTH
            });
            println!("{:?}", f.players[0].library.clips[&id].cast);
            println!("{slot} {id} hits after {hit:?}: {}", HEALTH - f.players[1].hp);
            assert!(hit.is_some(), "{slot} {id}");
            assert_eq!((f.players[0].charge, HEALTH - f.players[0].hp), (COST, cost), "{slot} {id}");
        }
        Ok(())
    }
    #[test]
    #[ignore = "requires OK_TOBAL2_EXPORT"]
    fn a_beam_widens_stays_after_its_hit_and_narrows() -> Result<()> {
        let root = std::path::PathBuf::from(std::env::var_os("OK_TOBAL2_EXPORT").context("disc")?);
        let mut f = Fight::matchup(&root, [Pick::first(3), Pick::first(3)])?;
        f.players[1].pos = Vec2::new(3000., 0.);
        f.step([Pad::default(); 2]);
        f.step([Pad { buttons: 3, ..Pad::default() }, Pad::default()]);
        let (mut halves, mut glows, mut hits) = (Vec::new(), Vec::new(), 0);
        for _ in 0..400 {
            let life = f.players[1].hp;
            f.step([Pad::default(); 2]);
            // (what the landing costs is not of the beam)
            hits += u32::from(life - f.players[1].hp == POWER * (COST + 1));
            if let Some(beam) = f.missiles.seen().find_map(Projectile::beam) {
                if beam.half > 0. {
                    halves.push(beam.half)
                } else {
                    glows.push(beam.glow)
                }
            }
        }
        assert_eq!((halves[..7].to_vec(), hits), (vec![20., 40., 60., 80., 100., 120., 120.], 1));
        assert_eq!(halves[halves.len() - 6..], [120., 100., 80., 60., 40., 20.]);
        // Not out of the hand, but right before it as soon as it flies.
        f = Fight::matchup(&root, [Pick::first(3), Pick::first(3)])?;
        f.players[1].pos = Vec2::new(f.players[0].pos.x + 900., 0.);
        f.step([Pad::default(); 2]);
        f.step([Pad { buttons: 3, ..Pad::default() }, Pad::default()]);
        while f.players[1].hp == HEALTH {
            f.step([Pad::default(); 2]);
        }
        assert!(f.missiles.flying[0].is_some_and(|p| p.spent && p.shines()));
        assert!(halves.len() > 20 && glows.windows(2).all(|w| w[0] <= w[1]));
        Ok(())
    }
    #[test]
    #[ignore = "requires OK_TOBAL2_EXPORT"]
    fn a_wave_is_spikes_that_rise_and_sink() -> Result<()> {
        let root = std::path::PathBuf::from(std::env::var_os("OK_TOBAL2_EXPORT").context("disc")?);
        let mut f = Fight::matchup(&root, [Pick::first(6), Pick::first(3)])?;
        f.players[1].pos = Vec2::new(4000., 0.);
        f.step([Pad::default(); 2]);
        f.step([Pad { buttons: 3, ..Pad::default() }, Pad::default()]);
        let mut row = Vec::new();
        while f.players[1].hp == HEALTH {
            f.step([Pad::default(); 2]);
            row = f.missiles.seen().flat_map(Projectile::spikes).map(|s| (s.at, s.height)).collect();
        }
        // Up in 4 ticks, and down in 16: so there are 5 at a time, 640 apart.
        assert_eq!(row.len(), 5, "{row:?}");
        assert!(row.windows(2).all(|w| (w[0].0.distance(w[1].0) - 640.).abs() < 1.), "{row:?}");
        assert!(row[..4].windows(2).all(|w| w[0].1 < w[1].1) && row.iter().all(|s| s.0.y == 0.));
        // None comes after the hit, and those that are there sink.
        let mut left = Vec::new();
        while left.last() != Some(&0) {
            assert!(left.len() < 30);
            f.step([Pad::default(); 2]);
            left.push(f.missiles.seen().flat_map(Projectile::spikes).count());
        }
        assert!(left.is_sorted_by(|a, b| a >= b) && left.len() > 14, "{left:?}");
        Ok(())
    }
    #[test]
    #[ignore = "requires OK_TOBAL2_EXPORT"]
    fn a_ball_swells_leaps_once_and_shrinks() -> Result<()> {
        let root = std::path::PathBuf::from(std::env::var_os("OK_TOBAL2_EXPORT").context("disc")?);
        let mut f = Fight::matchup(&root, [Pick::first(4), Pick::first(3)])?;
        f.players[1].pos = Vec2::new(4000., 3000.);
        f.step([Pad::default(); 2]);
        f.step([Pad { buttons: 3, ..Pad::default() }, Pad::default()]);
        let (mut wide, mut dust, mut arcs) = (Vec::new(), Vec::new(), 0);
        for _ in 0..300 {
            f.step([Pad::default(); 2]);
            for p in f.missiles.seen() {
                wide.extend(p.ball().map(|b| b.0));
                dust.push(p.puffs().count());
                for [a, b] in p.arcs() {
                    // On the ball, and each as long as a step.
                    assert!([a, b].iter().all(|v| (v.distance(p.pos) - p.wide / 2.).abs() < 1.) && a.distance(b) < p.wide / 2.);
                    arcs += 1;
                }
            }
        }
        assert_eq!((wide[0], wide.iter().copied().fold(0., f32::max), wide.last()), (51., 561., Some(&51.)));
        // (it hits, and shrinks after that)
        assert!(f.players[1].hp < HEALTH && arcs > 300, "{arcs}");
        // Eight lights for eight ticks, once.
        dust.retain(|n| *n > 0);
        assert_eq!(dust, [8; 8]);
        assert!(f.missiles.fading.is_empty());
        Ok(())
    }
    #[test]
    #[ignore = "requires OK_TOBAL2_EXPORT"]
    fn a_blade_spins_with_two_behind_it() -> Result<()> {
        let root = std::path::PathBuf::from(std::env::var_os("OK_TOBAL2_EXPORT").context("disc")?);
        let mut f = Fight::matchup(&root, [Pick::first(2), Pick::first(3)])?;
        f.players[1].pos = Vec2::new(4000., 0.);
        f.step([Pad::default(); 2]);
        f.step([Pad { buttons: 3, ..Pad::default() }, Pad::default()]);
        let mut flown = 0;
        while f.players[1].hp == HEALTH {
            f.step([Pad::default(); 2]);
            let Some(p) = f.missiles.flying[0] else { continue };
            let blades: Vec<_> = p.blades().collect();
            // Not in the hand.
            flown += usize::from(!p.held);
            assert_eq!(blades.len(), flown.min(3));
            for pair in blades.windows(2) {
                assert!((pair[0].0.distance(pair[1].0) - SPEED).abs() < 0.1);
                let by = pair[1].1.transpose() * pair[0].1;
                assert!(by.abs_diff_eq(Mat3::from_rotation_x(-256. * PART), 0.01), "{by}");
            }
        }
        assert!(flown > 10);
        Ok(())
    }
    #[test]
    #[ignore = "requires OK_TOBAL2_EXPORT"]
    fn a_bolt_reaches_past_its_target_and_stays() -> Result<()> {
        let root = std::path::PathBuf::from(std::env::var_os("OK_TOBAL2_EXPORT").context("disc")?);
        let casts = |f: &Fight| f.players[0].library.clips.iter().find(|(_, c)| c.cast.is_some_and(|c| c.spell == Spell::Bolt)).map(|(id, _)| *id);
        let mut f = Fight::matchup(&root, [Pick::first(23), Pick::first(3)])?;
        let id = casts(&f).context("bolt")?;
        f.players[1].pos = Vec2::new(4000., 0.);
        f.step([Pad::default(); 2]);
        f.players[0].begin(id, State::Strike);
        (f.players[0].charge, f.players[0].charged) = (1, true);
        let middle = Vec3::from(rig::skeleton(&f.players[1], &f.players[1].shape.dimensions)[1].translation);
        let (mut far, mut hits, mut ticks) = (0_f32, 0, 0);
        for _ in 0..400 {
            let life = f.players[1].hp;
            f.step([Pad::default(); 2]);
            hits += u32::from(life - f.players[1].hp > POWER);
            let Some(p) = f.missiles.flying[0].filter(|p| !p.held) else { continue };
            ticks += 1;
            let tree = p.bolt();
            // From the hand, in 7 steps, and never more than 4 at a time.
            assert!((7..=22).contains(&tree.len()), "{}", tree.len());
            assert_eq!(tree[0].ends[0], p.magic.context("bolt")?.2);
            assert!(p.aim.distance(middle) < 150., "{} {middle}", p.aim);
            far = far.max(p.pos.distance(p.magic.context("bolt")?.2) / p.aim.distance(p.magic.context("bolt")?.2));
        }
        assert_eq!(hits, 1);
        assert!(far > 1. && ticks > 32, "{far} {ticks}");
        Ok(())
    }
    #[test]
    fn a_breath_goes_on_until_it_is_slow() {
        let mut cloud = Cloud::NONE;
        let oldest = |cloud: &Cloud| cloud.there().next_back().map(|(age, at)| (age, at.x.round()));
        assert_eq!(oldest(&cloud), None);
        let mut way = Vec::new();
        for _ in 0..40 {
            cloud.step(Some((Vec3::new(100., 50., 0.), Vec3::new(128., -40., 0.))));
            way.extend(oldest(&cloud));
        }
        // The one that hits goes from the mouth to the end in 32 ticks, and then there is always another one.
        assert_eq!((way[0], way[1], way[31], way[39]), ((0, 225.), (1, 347.), (31, 2936.), (31, 2936.)));
        assert!(cloud.there().all(|(_, at)| at.y >= 0.));
        for n in 1..32 {
            cloud.step(None);
            assert_eq!((cloud.there().count(), oldest(&cloud).map(|o| o.0)), (32 - n, Some(31)));
        }
        cloud.step(None);
        assert_eq!(oldest(&cloud), None);
    }
    #[test]
    #[ignore = "requires OK_TOBAL2_EXPORT"]
    fn a_ball_drags_a_tail_that_fades() -> Result<()> {
        let root = std::path::PathBuf::from(std::env::var_os("OK_TOBAL2_EXPORT").context("disc")?);
        let mut f = Fight::load(&root)?;
        f.players[1].pos = Vec2::new(4000., 0.);
        f.step([Pad::default(); 2]);
        f.step([Pad { buttons: 3, ..Pad::default() }, Pad::default()]);
        let (mut most, mut long) = (0, 0.);
        while f.players[1].hp == HEALTH {
            f.step([Pad::default(); 2]);
            if let Some(p) = &f.missiles.flying[0] {
                let tail: Vec<_> = p.puffs().collect();
                assert!(tail.windows(2).all(|w| w[0].1 > w[1].1), "{tail:?}");
                most = most.max(tail.len());
                long = tail.iter().map(|l| l.0.distance(p.pos)).fold(long, f32::max);
            }
        }
        assert!(most > 20 && long > 2000., "{most} {long}");
        // After the hit the tail goes out.
        let left = (0..60).take_while(|_| {
            f.step([Pad::default(); 2]);
            f.missiles.seen().any(|p| p.puffs().next().is_some())
        });
        assert!((20..32).contains(&left.count()));
        Ok(())
    }
    #[test]
    fn a_wall_sends_it_back() {
        let mut p = thrown(30);
        let old = p.pos;
        p.pos += p.velocity;
        p.bounce(old, [false, true]);
        assert_eq!((p.pos.z, p.velocity.z, p.life), (old.z, -AHEAD / 2., 0));
    }
    #[test]
    #[ignore = "requires OK_TOBAL2_EXPORT"]
    fn the_hands_let_go_in_the_middle_of_the_clip() -> Result<()> {
        let root = std::path::PathBuf::from(std::env::var_os("OK_TOBAL2_EXPORT").context("disc")?);
        let bone = Thing { item: Item::new(59), kind: 42, damage: 30, blast: false };
        let mut f = Fight::load(&root)?;
        f.players[1].hp = HEALTH;
        assert!(f.players[0].hurl(bone));
        assert!(!f.players[0].hurl(bone));
        let mut waited = 0;
        while f.missiles.free(0) {
            assert!(f.players[0].carried().is_some());
            f.step([Pad::default(); 2]);
            waited += 1;
            assert!(waited < 60);
        }
        assert!(waited > 5, "{waited}");
        assert!(f.players[0].carried().is_none());
        // The throw itself strikes no one. The bone does, and is gone.
        assert_eq!(f.players[1].hp, HEALTH);
        for _ in 0..60 {
            f.step([Pad::default(); 2]);
        }
        assert!(f.players[1].hp < HEALTH);
        assert_eq!(f.missiles.all().count(), 0);
        // One who is struck before that keeps it.
        let mut f = Fight::load(&root)?;
        assert!(f.players[0].hurl(bone));
        f.step([Pad::default(); 2]);
        let hit = f.players[0].library.falls[0][0];
        f.players[0].begin(hit, State::Hit);
        f.step([Pad::default(); 2]);
        assert!(f.missiles.free(0) && f.missiles.fallen.is_empty() && f.players[0].carried().is_some());
        Ok(())
    }
    #[test]
    #[ignore = "requires OK_TOBAL2_EXPORT"]
    fn a_potion_works_on_whom_it_hits_and_food_falls_down() -> Result<()> {
        use crate::rules::quest::items;
        let root = std::path::PathBuf::from(std::env::var_os("OK_TOBAL2_EXPORT").context("disc")?);
        items::load(&root);
        let slot = (0..200).find(|&s| items::enemy(s).is_some_and(|e| e.life > 150)).context("opponent")?;
        // Throws one at it, and what the fight is like after that.
        let throw = |id: u8, away: f32| -> Result<Fight> {
            let mut pack = Pack::new(1);
            pack.insert(Item::new(id));
            pack.arm(0);
            let mut f = Fight::matchup(&root, [Pick::first(0), Pick::first(slot)])?;
            f.rival = items::enemy(slot).map(Rival::new);
            f.quest = Some(Pack::new(1));
            f.players[1].hp = f.rival.as_ref().context("rival")?.enemy.life.into();
            f.players[1].pos.x += away;
            assert!(f.players[0].hurl(pack.ready().context("in hand")?.2));
            for _ in 0..75 {
                f.step([Pad::default(); 2]);
            }
            Ok(f)
        };
        let life = i32::from(items::enemy(slot).context("opponent")?.life);
        let harm = throw(12, 0.)?;
        assert_eq!((harm.players[1].hp, harm.missiles.all().count(), harm.hits[0]), (life - 100, 0, 0));
        assert!(harm.quest.context("hero")?.knows(Item::new(12)));
        assert!(throw(17, 0.)?.rival.context("rival")?.status().out > 0);
        assert!(throw(22, 0.)?.players[1].grown > 1.);
        let weaker = throw(9, 0.)?.rival.context("rival")?.enemy;
        assert!(weaker.levels[12] < items::enemy(slot).context("opponent")?.levels[12] || weaker.levels[12] == 1);
        let mut sick = throw(27, 0.)?;
        let before = sick.players[1].hp;
        for _ in 0..100 {
            sick.step([Pad::default(); 2]);
        }
        assert!(sick.players[1].hp < before);
        // What missed is still a potion, and nobody knows which.
        let missed = throw(12, 6000.)?;
        assert_eq!((missed.players[1].hp, missed.missiles.fallen.len()), (life, 1));
        assert!(!missed.quest.context("hero")?.knows(Item::new(12)));
        let food = throw(75, 0.)?;
        assert_eq!((food.hits[0], food.missiles.fallen.len()), (1, 1));
        assert_eq!(food.players[1].hp, life - 1);
        Ok(())
    }
    #[test]
    #[ignore = "requires OK_TOBAL2_EXPORT"]
    fn an_opponent_wears_the_gem_that_hits_it() -> Result<()> {
        use crate::rules::quest::items;
        let root = std::path::PathBuf::from(std::env::var_os("OK_TOBAL2_EXPORT").context("disc")?);
        items::load(&root);
        let slot = (0..200).find(|&s| items::enemy(s).is_some_and(|e| e.life == 100)).context("opponent")?;
        let throw = |gem: Item, worn: [Option<Item>; 5], hp: i32| -> Result<Fight> {
            let mut pack = Pack::new(1);
            pack.insert(gem);
            pack.arm(0);
            let mut f = Fight::matchup(&root, [Pick::first(0), Pick::first(slot)])?;
            f.rival = Some(Rival::dressed(items::enemy(slot).context("opponent")?, worn));
            f.quest = Some(Pack::new(1));
            f.players[1].hp = hp;
            assert!(f.players[0].hurl(pack.ready().context("in hand")?.2));
            for _ in 0..75 {
                f.step([Pad::default(); 2]);
            }
            Ok(f)
        };
        let gems = |f: &Fight| f.rival.as_ref().map(|r| r.gems().into_iter().flatten().collect::<Vec<_>>()).unwrap_or_default();
        // A bad gem of life: 5 percent less for each, and no other damage.
        let bad = Item::with(31, -4);
        let f = throw(bad, [None; 5], 100)?;
        assert_eq!((f.players[1].hp, gems(&f), f.missiles.all().count()), (80, vec![bad], 0));
        // It takes no sixth one.
        let full = [Some(Item::with(33, 2)); 5];
        let f = throw(bad, full, 100)?;
        assert_eq!((f.players[1].hp, gems(&f).len(), f.missiles.all().count()), (100, 5, 1));
        // The empty gem takes a full life only, and gives it back once.
        let f = throw(Item::new(39), [None; 5], 99)?;
        assert_eq!((f.players[1].hp, gems(&f).len()), (99, 0));
        let mut f = throw(Item::new(39), [None; 5], 100)?;
        assert_eq!((f.players[1].hp, gems(&f)), (1, vec![Item::new(40)]));
        for life in [100, 0] {
            f.players[1].hp = 0;
            f.step([Pad::default(); 2]);
            assert_eq!((f.players[1].hp, gems(&f).len()), (life, 0));
        }
        Ok(())
    }
    #[test]
    #[ignore = "requires OK_TOBAL2_EXPORT"]
    fn thrown_things_mix_with_those_on_the_floor() -> Result<()> {
        use crate::rules::quest::items;
        let root = std::path::PathBuf::from(std::env::var_os("OK_TOBAL2_EXPORT").context("disc")?);
        items::load(&root);
        let throw = |lies: Item, thrown: Item, ahead: f32| -> Result<Vec<Item>> {
            let mut f = Fight::matchup(&root, [Pick::first(0), Pick::first(1)])?;
            let mut pack = Pack::new(1);
            pack.insert(thrown);
            pack.arm(0);
            let (at, face) = (f.players[0].pos + f.players[0].face * ahead, f.players[0].face);
            // (nobody is in the way)
            f.players[1].pos = f.players[0].pos - face * 3000.;
            f.missiles.fallen.push(Projectile { life: 0, ..Projectile::thrown(pack.thing(lies).context("thing")?, Vec3::new(at.x, REST, at.y), Vec3::ZERO) });
            f.players[0].face = face;
            assert!(f.players[0].hurl(pack.ready().context("in hand")?.2));
            f.quest = Some(pack);
            for _ in 0..90 {
                f.missiles.settle();
                f.players[0].frame += 1;
                f.missiles.release(0, &mut f.players[0]);
                f.missiles.blend(0, f.quest.as_ref().context("bag")?);
                f.missiles.fly(0, &f.players[1], None);
            }
            Ok(f.missiles.all().filter_map(|p| Some(p.thing?.item)).collect())
        };
        let gem = |plus| Item::with(33, plus);
        assert_eq!(throw(gem(2), gem(3), 3000.)?, [gem(5)]);
        assert_eq!(throw(gem(2), gem(3), 8000.)?.len(), 2);
        assert_eq!(throw(gem(2), Item::new(11), 3000.)?.len(), 2);
        let potion = throw(Item::new(11), Item::new(12), 3000.)?;
        assert!(potion.len() == 1 && potion[0].potion());
        Ok(())
    }
}
