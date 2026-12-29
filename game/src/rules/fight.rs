//! Local two-player battle. Positions are in the original motion units.
//! Animation clocks, strikes, volumes and movement come from the disc. Round
//! rules are provisional.
use super::quest::{
    eye, field,
    items::{self, Pack, Rival},
    Progress,
};
use super::rig::{self, Bearing, Extra, PART, SLOTS};
use super::{
    action::{Moves, Phase},
    body::{self, Shape, Volumes},
    burst::{self, Burst},
    commands::{Directional, History, EIGHTHS},
    links::{FollowUp, Links},
    noise::{self, Heard, Noise},
};
use anyhow::{ensure, Context, Result};
use glam::{Vec2, Vec3};
use mind::{Brain, Mind};
use missile::{Cast, Deed, Missiles, Projectile, Thing};
use ok_pak_common::input::Pad;
use ok_tobal2_converter::{
    attacks::Attacks,
    bodies::{self, Bodies},
    cpu,
    reaction::{self, Reactions},
    roster::{self, Stats},
    sound::{self, Tables},
};
use pair::{Grip, Pair};
use std::{collections::BTreeMap, path::Path};

/// All 106 original recordings store 0x100 in both health fields.
/// Move scripts express damage in these units.
/// The clock of a fight counts so many ticks for one.
pub const SECOND: u32 = 64;
pub const HEALTH: i32 = 256;
/// Half of the ring, on every stage: 0x1800 of its units, 4 / 3 as large in the fight's.
pub const EDGE: f32 = 8192.;
/// Walking so far starts a fall while health is still intact.
pub const OUT: f32 = EDGE + 204.;
pub use ok_tobal2_converter::roster::{Character, CATALOG_FILE, PLAYABLE, QUEST_START, STARTERS};
use ok_tobal2_converter::{
    bodies::{Frame, Neck},
    geometry::Dimensions,
};
pub mod after;
pub mod camera;
mod combo;
mod counter;
mod daze;
mod force;
pub mod group;
pub mod guest;
pub mod hands;
mod heed;
pub mod hop;
mod join;
mod light;
mod lying;
pub mod mind;
pub mod missile;
mod pair;
mod pounce;
mod quit;
mod timing;
mod tumble;
mod ward;

pub fn catalog(root: &Path) -> Result<Vec<Character>> {
    let path = root.join(CATALOG_FILE);
    if !kumite_fs::exists(&path) {
        return Ok(STARTERS.iter().map(|s| Character { name: s.name.to_owned(), models: s.models, bank: s.bank }).collect());
    }
    ok_tobal2_converter::roster::parse(&kumite_fs::read(&path)?)
}
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Pick {
    pub slot: usize,
    pub alternate: bool,
}
impl Pick {
    pub const fn first(slot: usize) -> Self {
        Self { slot, alternate: false }
    }
}
pub const DEFAULT_MATCH: [Pick; 2] = [Pick::first(0), Pick::first(1)];
const START: [Vec2; 2] = [Vec2::new(-1024., 0.), Vec2::new(1024., 0.)];
/// The sound of dynamite.
const BLAST: u16 = 70;
/// After so many hits in a row a landing can take the last of the health (0x8002ec60).
const BEATEN: u8 = 16;
/// Percent of the damage after so many hits in a row (0x800c9b5c).
const IN_A_ROW: [i32; 9] = [100, 85, 70, 50, 50, 50, 50, 50, 50];
/// What the ground takes of a push per tick: from one who stands, one who lies, and one who lies near the edge
/// (0x80034208: 677 / 64 times 0.75, 0.191 and 0.32).
const STANDING: f32 = 7.93;
const LYING: f32 = 2.02;
const EDGED: f32 = 3.38;
const BRINK: f32 = 1536.;
/// What a body in the air falls faster by, per tick (0x800f8414).
const GRAVITY: f32 = 677. / 64.;
/// The angle at which a fall begins (0x8004eec8).
const THROWN: f32 = 853. / 4096. * std::f32::consts::TAU;
/// How deep two bodies are in each other for a strike to go after the opponent, and how far off its aim it may be.
const CLOSE: f32 = 52.;
const STEERS: f32 = 284. / 4096. * std::f32::consts::TAU;
/// An angle of the disc, which counts the other way round.
fn angle(units: u16) -> f32 {
    -f32::from(units as i16) * std::f32::consts::TAU / 4096.
}
/// The falls of one who is beaten (0x8005062c), by where the blow goes: on, to one side and to the other. In each:
/// hit on the trunk, on a leg, on the head or an arm. Entries of the fighter's command block.
const FALLS: [[usize; 3]; 3] = [[152, 150, 149], [142, 147, 148], [141, 145, 146]];
/// Ticks in which one who stands up still strikes out of the crouch.
const RISES_IN: u8 = 6;
/// How it gets up from its back and from its face.
const RISES: [usize; 2] = [72, 86];
/// The deepest one falls beside the ring, and how much larger the fight's units are than a stage's.
const BELOW: f32 = 5120. * STAGE;
const STAGE: f32 = 4. / 3.;
/// Of two strikes in one tick, one that does so much more damage wins (0x8004c644).
const STRONGER: i32 = 5;
/// How one walks, dashes and runs, by eighths of a circle: forward, then around by way of the up key.
#[derive(Clone, Copy)]
struct Steps {
    /// The first step, and all others.
    walk: [u16; 8],
    stride: [u16; 8],
    /// After two taps, and the run that follows if the second one is held (0x8002f0c0).
    dash: [u16; 8],
    start: [u16; 8],
    run: [u16; 8],
    /// The other foot of a run forward.
    foot: u16,
    /// The slower runs of a Quest, on either foot.
    jogs: [[u16; 2]; 2],
}
/// The shared ones. Many creatures have their own.
const STEPS: Steps = Steps {
    walk: [8, 43, 12, 41, 9, 45, 11, 47],
    stride: [14, 44, 16, 42, 13, 46, 15, 48],
    dash: [83, 89, 86, 91, 84, 92, 85, 90],
    start: [174, 466, 466, 466, 468, 464, 464, 464],
    run: [175, 643, 467, 617, 469, 618, 465, 644],
    foot: 176,
    jogs: [[278, 279], [280, 281]],
};
impl Steps {
    /// Of a fighter's table. `has` says whether there is such a move.
    fn read(entry: impl Fn(usize) -> u16, has: impl Fn(u16) -> bool) -> Self {
        let or = |i: usize, shared: u16| Some(entry(i)).filter(|&id| id != 0 && has(id)).unwrap_or(shared);
        let all = |at: fn(usize) -> usize, shared: [u16; 8]| std::array::from_fn(|i| or(at(i), shared[i]));
        Self {
            walk: all(|i| 8 + 2 * i, STEPS.walk),
            stride: all(|i| 9 + 2 * i, STEPS.stride),
            dash: all(|i| 24 + i, STEPS.dash),
            start: all(|i| [40, 117, 117, 117, 118, 116, 116, 116][i], STEPS.start),
            run: all(|i| if i == 0 { 41 } else { 118 + i }, STEPS.run),
            foot: or(42, STEPS.foot),
            jogs: [0, 1].map(|slow| [0, 1].map(|foot| or(43 + 2 * slow + foot, STEPS.jogs[slow][foot]))),
        }
    }
    fn ids(&self) -> impl Iterator<Item = u16> {
        [self.walk, self.stride, self.dash, self.start, self.run].into_iter().flatten().chain([self.foot]).chain(self.jogs.into_iter().flatten())
    }
    /// Both feet of a run forward, the fastest first.
    fn paces(&self) -> [[u16; 2]; 3] {
        [[self.run[0], self.foot], self.jogs[0], self.jogs[1]]
    }
}
/// How fast a run of a Quest begins, and from where on it is the fastest and the next one (0x8002f0c0).
const RUNS: i32 = 250;
const PACES: [i32; 2] = [360, 240];
/// How a run forward stops after either foot.
const STOP: [u16; 2] = [177, 178];
/// So long a dash lasts before a run.
const DASHES: usize = 16;
/// The move of its own that a fighter has.
const SPECIAL: usize = 0x11a;
/// How late the second of its two buttons may come.
const CHORD: usize = 4;
/// With guard, and the pad held ahead or back: high, middle and low (0x8003a538, 0x8003a980, 0x8003ab0c).
const WAYS: [(u8, usize); 2] = [(combo::BACK, 273), (combo::AHEAD, 276)];
/// The first of three strikes out of a run.
const CHARGE: usize = 254;
/// The eighth that keys go in.
fn eighth(way: u8) -> Option<usize> {
    EIGHTHS.iter().position(|&w| w == way)
}
/// A main way of the pad stays one for so much longer when the camera sees a fighter at a slant (0x80039864).
const SLANTS: [(i32, i32); 4] = [(524, -250), (1275, 250), (2572, -250), (3323, 250)];
/// By how many eighths the ways of a fighter with this heading are turned from those of a pad, as a camera sees it. None
/// is for one who looks to the right.
fn turned(camera: i32, own: i32) -> usize {
    let at = (camera - own).rem_euclid(eye::ROUND);
    let slant = SLANTS.iter().find(|(from, _)| (0..249).contains(&(at - from))).map_or(0, |s| s.1);
    ((at - slant + 3072 + 256) >> 9 & 7) as usize
}

/// How much a Quest's hero turns in a tick, of 4096.
const VEERS: i32 = 16;
/// Which way a pad is held in from a body with a heading, by eighths to its left, as seen from a camera.
fn toward(pad: Pad, camera: i32, own: i32) -> Option<usize> {
    let x = i32::from(pad.left) - i32::from(pad.right);
    let z = i32::from(pad.up) - i32::from(pad.down);
    let way = [[2560, 2048, 1536], [3072, -1, 1024], [3584, 0, 512]][(z + 1) as usize][(x + 1) as usize];
    (way >= 0).then(|| ((camera + way - own + 256) >> 9 & 7) as usize)
}
#[derive(Clone, Copy, Debug)]
pub struct Pose {
    pub points: [Vec3; 6],
    /// Those of the head and of paws, from 14 on, are not in every clip.
    pub angles: [Vec3; SLOTS],
    pub extra: Extra,
    /// How far the whole body is tipped, back to the ground at a quarter circle. Only paired clips say so.
    pub lean: f32,
    phase: Phase,
}
impl Pose {
    fn center(&mut self) {
        let root = self.points[0];
        for v in &mut self.points {
            *v -= Vec3::new(root.x, 0., root.z)
        }
    }
    fn mix(mut self, to: &Self, weight: f32) -> Self {
        if self.extra.beast != to.extra.beast {
            // (their angles do not mean the same)
            return *to;
        }
        for (v, t) in self.points.iter_mut().zip(to.points) {
            *v = v.lerp(t, weight)
        }
        for (v, t) in self.angles.iter_mut().zip(to.angles) {
            let tau = std::f32::consts::TAU;
            let d = t - *v;
            *v += (d - (d / tau).round() * tau) * weight;
        }
        for (v, t) in self.extra.bends.iter_mut().zip(to.extra.bends) {
            *v += (t - *v) * weight;
        }
        self.extra = Extra { bends: self.extra.bends, ..to.extra };
        self.lean += (to.lean - self.lean) * weight;
        self.phase = to.phase;
        self
    }
}
#[derive(Clone, Copy, Default)]
struct Impact {
    rows: [u8; 2],
    /// Whether it throws one off its feet who is still alive, too (0x8004eb58).
    drops: [bool; 2],
    angle: u16,
    /// How far it throws, of 30, and how far one who is knocked out.
    push: [u8; 2],
    last: u8,
    /// How high it throws, in percent.
    up: [u8; 2],
    juggle: Juggle,
    /// The row and the push of one that is hit with a foot in the air during its startup.
    trips: (u8, u8),
}
/// What a blow does to one who is in the air: the row of the reaction, how far and how high it throws (0x8004eb30).
#[derive(Debug, Clone, Copy, Default)]
struct Juggle {
    row: u8,
    push: u8,
    up: u8,
}
/// A fall: when it leaves the ground, the frame that waits for the ground, the one on it, and how high the middle of
/// the body is then.
#[derive(Debug, Clone, Copy)]
struct Arc {
    leaves: usize,
    waits: usize,
    lands: usize,
    height: f32,
}
impl Arc {
    fn read(script: &[u8]) -> Option<Self> {
        // (some turn the body first)
        let script = if let [3 | 10, _, _, _, rest @ ..] = script { rest } else { script };
        let [0x0b, leaves, waits, lands, a, b, c, d, ..] = *script else { return None };
        let height = i32::from_le_bytes([a, b, c, d]) as f32;
        (lands > 1).then_some(Self { leaves: leaves.into(), waits: usize::from(waits).max(1), lands: lands.into(), height })
    }
}
/// That of a spell (0x800c9ab0).
const SPELL: Impact = Impact { rows: [14; 2], drops: [true; 2], angle: 0, push: [30; 2], last: 30, up: [100; 2], juggle: Juggle { row: 54, push: 30, up: 66 }, trips: (14, 30) };
/// What is thrown by hand does not throw one down (0x80010d5c).
const HURLED: Impact = Impact { rows: [10, 11], drops: [false; 2], ..SPELL };
impl Impact {
    fn read(script: &[u8]) -> Self {
        if let [4, _, _, _, lo, hi, _, _, 0x20, high, higher, juggle, ordinary, falls, counter, trips, far, further, on, _, up, _, _, _, _, push, ..] = script {
            // (without a reaction it is the next byte's, with the force of a last blow)
            let row = |id: u8, fall: u8, far: u8| if id == 0 { (fall, far) } else { (id, *push) };
            let [a, b] = [row(*ordinary, *falls, *far), row(*counter, *trips, *further)];
            let juggle = Juggle { row: *juggle, push: *on, up: *up };
            Self {
                rows: [a.0, b.0],
                drops: [*ordinary == 0, *counter == 0],
                angle: u16::from_le_bytes([*lo, *hi]),
                push: [a.1, b.1],
                last: *far,
                up: [*high, *higher],
                juggle,
                trips: (*trips, *further),
            }
        } else {
            Self { push: [30; 2], last: 30, up: [100; 2], ..Self::default() }
        }
    }
    fn quadrant(self, from: Vec2, to: Vec2) -> u8 {
        let offset = ((-to).angle_to(from) * 4096. / std::f32::consts::TAU).round() as i32;
        (((i32::from(self.angle) + offset + 512) >> 10) & 3) as u8
    }
    /// Where it throws one who is hit by a fighter that looks along `face`.
    fn way(self, face: Vec2) -> Vec2 {
        Vec2::from_angle(f32::from(self.angle) * std::f32::consts::TAU / 4096.).rotate(face)
    }
    /// The row of [`FALLS`].
    fn side(self) -> usize {
        match self.angle & 4095 {
            342..2048 => 1,
            2048..3754 => 2,
            _ => 0,
        }
    }
}

/// Where a strike or a missile meets a body.
#[derive(Clone, Copy)]
struct Touch {
    damage: i32,
    point: Vec3,
    guarded: bool,
    /// The column of [`FALLS`].
    part: usize,
    /// Something thrown, neither a strike nor a spell.
    thrown: bool,
    /// All spheres a strike touches, a bit for each.
    spheres: u32,
}
/// The joints the disc's spheres are at (0x800c9c50): the trunk, the legs, the chest, the head and the arms.
const JOINTS: [usize; 23] = [11, 11, 10, 1, 2, 3, 3, 4, 6, 7, 7, 8, 12, 13, 13, 14, 15, 16, 16, 17, 1, 1, 1];
/// Of all spheres that a blow touches, the last one of these counts (0x8005253c).
fn joint(spheres: u32) -> usize {
    JOINTS.iter().enumerate().filter(|(i, _)| spheres >> i & 1 != 0).map(|(_, &j)| j).max().unwrap_or(0)
}
/// The column of [`FALLS`] (0x800c9b7c).
fn part(joint: usize) -> usize {
    match joint {
        ..2 | 10 => 0,
        2..10 => 1,
        _ => 2,
    }
}

/// A contact, on its way to the one it hits.
struct Blow {
    damage: i32,
    /// Where it meets the body.
    joint: usize,
    guarded: bool,
    kind: u8,
    counter: bool,
    /// It throws one off its feet who is still alive, too.
    drops: bool,
    /// It flew.
    spell: bool,
    reaction: Option<u16>,
    /// Ticks until the attacker's move is over.
    left: i32,
    way: Vec2,
    push: [f32; 2],
    /// How high it throws.
    up: f32,
    /// Whether it hits one who is in the air.
    juggled: bool,
    /// The fall, if it is the last one.
    fall: [usize; 2],
    knock: daze::Knock,
    /// One of the strikes out of a hold, and how one falls who is dazed by them.
    chained: bool,
    shock: Option<u16>,
    /// Late in the startup of the one it hits.
    late: bool,
    /// From behind.
    behind: bool,
    /// Ticks more or less, and the stun of one struck out of a hold.
    extra: force::Extra,
    stun: Option<u8>,
    /// The reaction is the strike's own, whatever becomes of the other one.
    own: bool,
    /// Who falls by it stays where it lands.
    stops: bool,
}

#[derive(Clone)]
struct Motion {
    arc: Option<Arc>,
    /// In a jump it may begin from this frame on, and up to that one the pad still counts (0x8002d50c).
    leap: Option<(u8, u8)>,
    impact: Impact,
    /// What only it does to one it hits.
    force: force::Force,
    tumbles: tumble::Tumbles,
    /// When its fighter lies down, and how long one lies who is thrown.
    rest: lying::Rest,
    cast: Option<Cast>,
    frames: Vec<Pose>,
    links: Links,
    /// Frames before it strikes.
    startup: usize,
    /// From this frame on, counted from 1, one who struck turns again: halfway from the end of the blow to that of the clip.
    settles: usize,
    damage: i32,
    height: u8,
    /// How strong a blow to the head it is.
    strength: u8,
    /// Which sound a contact makes.
    kind: u8,
    /// The spheres it hits with.
    strikes: u32,
    /// Spheres that do not push, from a frame to a frame.
    thin: Option<(u16, u16, u32)>,
    /// The frame on which one who falls is on the ground, and whether on its face.
    lands: Option<(usize, bool)>,
    noises: Vec<(u8, Noise)>,
    /// How it turns to the opponent, and which blows reach it.
    heeds: heed::Heeds,
    counter: counter::Counter,
    moments: timing::Moments,
    /// What its fighter does with the hands.
    grips: Vec<hands::Grip>,
    /// How it goes over from one clip and into another.
    seam: join::Seam,
    /// On this frame it dazes its fighter, for so many ticks (0x8003395c).
    dazes: Option<(usize, i32)>,
    /// On these frames one who is thrown loses so much health (0x8003811c).
    tolls: Vec<(usize, i32)>,
    /// On this frame its fighter is done for.
    quits: Option<usize>,
    /// It catches instead of hitting.
    grab: bool,
    /// Its limb goes to where a taller or a smaller opponent is hit.
    bends: bool,
    /// All flags of the disc, and those of its script.
    flags: u32,
    more: u32,
    pair: Option<Pair>,
    /// It is the one's who is held.
    held: bool,
}
/// The spheres of a body that a clip can name by a number instead (0x800c9a70): of hands, feet, arms, legs and so on.
const PARTS: [u32; 12] = [0, 0x3, 0xc_c000, 0xff0, 0xc_c003, 0xc_cff0, 0xc_0000, 0xc000, 0xf00, 0xf0, 0x70_0000, 0xf_f007];
/// What a command of a script says about spheres that do not push: from which frame, to which, and which ones.
fn thin(line: &[u8]) -> Option<(u16, u16, u32)> {
    let (&[op, part, _, _, a, b, c, d], more) = line.split_first_chunk()?;
    let mask = match op {
        0x89 => *PARTS.get(usize::from(part))?,
        0xa0 => u32::from_le_bytes(*more.first_chunk()?),
        _ => return None,
    };
    Some((u16::from_le_bytes([a, b]), u16::from_le_bytes([c, d]), mask))
}
impl Motion {
    /// Of one who crouches. A grab then catches those who crouch.
    fn low(&self) -> bool {
        self.flags & 8 != 0
    }
}
/// The tables all moves are read with.
#[derive(Clone, Copy)]
struct Disc<'a> {
    sounds: Option<&'a Tables<'a>>,
    bodies: &'a Bodies,
}
impl Motion {
    fn read(bank: &Moves<'_>, id: u16, skeleton: &Dimensions, disc: Disc) -> Result<Self> {
        let play = bank.select(id)?;
        ensure!(play.frames() > 0, "Empty Tobal 2 motion");
        let mut frames = Vec::with_capacity(play.frames() as usize);
        play.each(|frame| {
            ensure!(matches!(frame.pose.positions.len(), 1 | 6) && frame.pose.angles.len() >= 14, "Unsupported pose {id:#x}");
            let v = |p: [i16; 3]| Vec3::from_array(p.map(f32::from));
            let points =
                if frame.pose.positions.len() == 1 { rig::chain_targets(v(frame.pose.positions[0]), frame.pose.angles, skeleton) } else { std::array::from_fn(|i| v(frame.pose.positions[i])) };
            let beast = frame.pose.positions.len() == 1;
            let turns = |from: usize| frame.pose.auxiliary.get(from..).unwrap_or_default().iter().map(|&a| f32::from(a) * PART);
            let mut bends = [0.; 5];
            bends.iter_mut().zip(turns(0).take(if beast { 5 } else { 2 })).for_each(|(b, a)| *b = a);
            let mut tail = turns(if beast { 6 } else { 3 });
            let tail = tail.next().zip(tail.next()).zip(tail.next().zip(tail.next())).map(|((a, b), (c, d))| [a, b, c, d]);
            let extra = Extra { beast, head: frame.pose.angles.len() > 14, bends, tail };
            let angles = std::array::from_fn(|i| frame.pose.angles.get(i).map_or(Vec3::ZERO, |a| v(*a) * PART));
            frames.push(Pose { points, angles, extra, lean: 0., phase: frame.phase });
            Ok(())
        })?;
        let (level, damage, kind) = match play.action().script {
            [4, h, d, k, ..] => (*h, i32::from(*d), *k),
            _ => (1, 0, 1),
        };
        let script = play.action().script;
        let bends = play.action().flags & 0x200 != 0 && matches!(script, [4, ..2, _, _, _, _, ..2, 0, ..]);
        let mut links = play.links()?;
        disc.sounds.into_iter().flat_map(|t| t.lines(script)).for_each(|line| links.change(line));
        let noises = noise::script(disc.sounds, script);
        let thin = disc.sounds.and_then(|t| t.lines(script).find_map(thin));
        let strength = disc.sounds.and_then(|t| t.lines(script).find_map(|line| if let [0x2c, n, ..] = *line { Some(n) } else { None })).unwrap_or(0);
        let grips = disc.sounds.map(|t| t.lines(script).filter_map(hands::Grip::read).collect()).unwrap_or_default();
        let arc = Arc::read(script);
        let leap = disc.sounds.and_then(|t| t.lines(script).find_map(|line| if let [0x0c, from, to, ..] = *line { Some((from, to)) } else { None }));
        let tumbles = disc.sounds.map(|t| tumble::Tumbles::read(t.lines(script))).unwrap_or_default();
        // (one that the pad moves in the air flies, too)
        let arc = arc.or_else(|| disc.sounds.filter(|_| leap.is_some() || tumbles.moves())?.lines(script).find_map(Arc::read));
        let height = |p: &Pose| p.points[0].y;
        let ground = height(&frames[0]) * 0.35;
        let lands = (arc.is_some() || height(&frames[frames.len() - 1]) < ground).then(|| {
            let at = match &arc {
                Some(arc) => arc.lands,
                None => frames.iter().position(|p| height(p) < ground).unwrap_or(0) + 1,
            };
            (at.min(frames.len()), play.action().flags >> 31 != 0)
        });
        Ok(Self {
            impact: Impact::read(play.action().script),
            tumbles,
            rest: disc.sounds.map(|t| lying::Rest::read(t.lines(script))).unwrap_or_default(),
            force: disc.sounds.map(|t| force::Force::read(t.lines(script))).unwrap_or_default(),
            arc,
            leap,
            cast: Cast::read(play.action().script),
            startup: frames.iter().position(|p| p.phase == Phase::Active).unwrap_or(0),
            settles: (usize::from(play.action().markers[1]) + usize::from(play.action().markers[2])) / 2,
            frames,
            links,
            height: level,
            strength,
            damage,
            bends,
            kind,
            strikes: disc.bodies.strike(kind),
            thin,
            lands,
            noises,
            heeds: heed::Heeds::read(disc.sounds.into_iter().flat_map(|t| t.lines(script)), play.action().flags),
            grips,
            seam: join::Seam::read(&play, disc.sounds.into_iter().flat_map(|t| t.lines(script))),
            counter: disc.sounds.map(|t| counter::Counter::read(t.lines(script))).unwrap_or_default(),
            moments: disc.sounds.map(|t| timing::Moments::read(t.lines(script))).unwrap_or_default(),
            quits: disc.sounds.and_then(|t| t.lines(script).find_map(quit::command)),
            tolls: disc.sounds.map(|t| t.lines(script).filter_map(pair::toll).collect()).unwrap_or_default(),
            dazes: disc.sounds.and_then(|t| t.lines(script).find_map(daze::command)),
            grab: play.action().flags & 0x40000 != 0,
            flags: play.action().flags,
            more: join::more(disc.sounds.into_iter().flat_map(|t| t.lines(script))),
            held: play.action().pair.contains(&5),
            pair: disc.sounds.and_then(|t| Pair::read(t.lines(script))),
        })
    }
}

/// Give clips that do not turn the head or the paws the angles they have in the stance.
fn settle<'a>(neck: Neck, rest: &[Vec3; SLOTS], poses: impl Iterator<Item = &'a mut Pose>) {
    let slots: &[usize] = match neck {
        Neck::Short => &[],
        Neck::Beast => &[14, 17, 18],
        Neck::Long => &[7, 14],
    };
    for pose in poses.filter(|p| !p.extra.head) {
        slots.iter().for_each(|&i| pose.angles[i] = rest[i]);
    }
}

#[derive(Clone)]
struct Library {
    clips: BTreeMap<u16, std::sync::Arc<Motion>>,
    /// Those of its clips that only this opponent calls.
    guests: Vec<u16>,
    /// Standing and crouching: the rows, each for the sides the opponent can be on.
    attacks: [[[u16; 5]; 5]; 2],
    directional: Directional,
    idle: u16,
    falls: [[u16; 3]; 3],
    rises: [u16; 2],
    lying: lying::Lying,
    grabs: [[u16; 5]; 3],
    holds: [u16; 5],
    /// The clips of [`pair::entries`].
    wrestling: BTreeMap<usize, u16>,
    charges: [u16; 3],
    /// By the rows of [`WAYS`].
    ways: [[u16; 3]; 2],
    /// The move of its own that a fighter has beside these (0x8003a240).
    special: Option<u16>,
    /// How it stands when it is dazed.
    sway: u16,
    steps: Steps,
    wards: ward::Wards,
    jumps: hop::Jumps,
    quits: Option<u16>,
    brain: Option<Brain>,
    frame: Frame,
}
impl Library {
    /// Clips that an opponent calls.
    fn invite(&mut self, clips: impl IntoIterator<Item = (u16, Motion)>) {
        for (id, clip) in clips {
            self.guests.push(id);
            self.clips.insert(id, clip.into());
        }
    }
    /// The same without them.
    fn alone(&self) -> Self {
        let mut library = self.clone();
        for id in std::mem::take(&mut library.guests) {
            library.clips.remove(&id);
        }
        library
    }
    fn settle(&mut self) {
        let rest = self.clips[&self.idle].frames[0].angles;
        // (those of a fight before are settled)
        settle(self.frame.neck, &rest, self.clips.values_mut().filter_map(|c| std::sync::Arc::get_mut(c)).flat_map(|c| &mut c.frames));
    }
    /// Some clips of a bank for the body of another fighter.
    fn some(root: &Path, id: u16, tables: &[u8], shared: &Moves<'_>, skeleton: &Dimensions, disc: Disc, ids: &std::collections::BTreeSet<u16>) -> Result<Vec<(u16, Motion)>> {
        let part = |i, j| kumite_fs::read(&root.join(format!("parts/{i:04}_{j:03}.bin")));
        let (dir, tracks) = (part(id, 1)?, part(id, 2)?);
        let bank = Moves::read(&dir, &tracks, tables)?;
        let extra = if id >= 677 { Some((part(908, 1)?, part(908, 2)?)) } else { None };
        let monsters = extra.as_ref().map(|(d, t)| Moves::read(d, t, tables)).transpose()?;
        let source = |key| [Some(&bank), monsters.as_ref()].into_iter().flatten().find(|b| b.ids().contains(key)).unwrap_or(shared);
        ids.iter().map(|key| Ok((*key, Motion::read(source(key), *key, skeleton, disc)?))).collect()
    }
    fn load(root: &Path, id: u16, tables: &[u8], shared: &Moves<'_>, skeleton: &Dimensions, disc: Disc) -> Result<Self> {
        let part = |i, j| kumite_fs::read(&root.join(format!("parts/{i:04}_{j:03}.bin")));
        let (commands, dir, tracks) = (part(id, 0)?, part(id, 1)?, part(id, 2)?);
        let attacks = Attacks::read(&commands)?;
        let bank = Moves::read(&dir, &tracks, tables)?;
        ensure!(commands.len() >= 2, "Missing Tobal 2 stance");
        let idle = u16::from_le_bytes([commands[0], commands[1]]);
        let extra = if id >= 677 { Some((part(908, 1)?, part(908, 2)?)) } else { None };
        let monsters = extra.as_ref().map(|(d, t)| Moves::read(d, t, tables)).transpose()?;
        let known = |id: &u16| bank.ids().contains(id) || shared.ids().contains(id) || monsters.as_ref().is_some_and(|m| m.ids().contains(id));
        let mut rows = [[[0; 5]; 5]; 2];
        let mut pending = vec![idle];
        for (set, row) in rows.iter_mut().enumerate() {
            for (n, item) in row.iter_mut().enumerate() {
                item[0] = attacks.action(set, n, 0).context("Missing opening attack")?;
                pending.push(item[0]);
                for side in 1..5 {
                    item[side] = attacks.action(set, n, side).filter(|id| known(id)).unwrap_or(item[0]);
                    pending.push(item[side]);
                }
            }
        }
        // What a hold goes on with, for both.
        let mut held = std::collections::BTreeSet::<u16>::new();
        let mut clips = BTreeMap::new();
        let directional = Directional::read(&commands);
        for &key in directional.0.iter().flatten() {
            if bank.ids().contains(&key) || shared.ids().contains(&key) || monsters.as_ref().is_some_and(|m| m.ids().contains(&key)) {
                pending.push(key);
            }
        }
        let entry = |i: usize| commands.get(i * 2..i * 2 + 2).map_or(0, |b| u16::from_le_bytes([b[0], b[1]]));
        let (falls, rises) = (FALLS.map(|row| row.map(entry)), RISES.map(entry));
        pending.extend(falls.iter().flatten().chain(&rises).filter(|id| bank.ids().contains(id) || shared.ids().contains(id)));
        // (a creature that has no hold is none to hold either)
        let grabs = pair::GRABS.map(|at| {
            std::array::from_fn(|side| match (at, side) {
                (337, 0 | 1) => entry(at + side),
                (337, _) => 0,
                _ => Some(entry(at + side)).filter(known).unwrap_or(entry(at)),
            })
        });
        let holds = pair::HOLDS.map(entry);
        let wrestling: BTreeMap<_, _> = pair::entries().map(|i| (i, entry(i))).filter(|(i, id)| known(id) || pair::FOREIGN.contains(i)).collect();
        pending.extend(grabs.iter().flatten().chain(&holds).chain(wrestling.values()).filter(|id| known(id)));
        let lying = lying::Lying::read(entry, known);
        pending.extend(lying.ids().filter(known));
        let steps = Steps::read(entry, |id| bank.ids().contains(&id) || shared.ids().contains(&id) || monsters.as_ref().is_some_and(|m| m.ids().contains(&id)));
        pending.extend(steps.ids());
        let wards = ward::Wards::read(entry, known);
        pending.extend(wards.ids().into_iter().filter(known));
        let jumps = hop::Jumps::read(entry, known);
        pending.extend(jumps.ids());
        let charges = if id >= 677 { [0; 3] } else { std::array::from_fn(|i| entry(CHARGE + i)) };
        pending.extend(charges.iter().filter(|id| bank.ids().contains(id) || shared.ids().contains(id)));
        let ways = if id >= 677 { [[0; 3]; 2] } else { WAYS.map(|(_, at)| std::array::from_fn(|i| entry(at + i))) };
        pending.extend(ways.iter().flatten().filter(|id| known(id)));
        let special = Some(entry(SPECIAL)).filter(|id| *id != 0 && known(id));
        pending.extend(special);
        let quits = entry(quit::QUIT);
        pending.extend(Some(quits).filter(known));
        let sway = entry(daze::SWAY);
        pending.extend(Self::swaying(sway).filter(known));
        while let Some(key) = pending.pop() {
            if clips.contains_key(&key) {
                continue;
            }
            let source = if bank.ids().contains(&key) { &bank } else { monsters.as_ref().filter(|bank| bank.ids().contains(&key)).unwrap_or(shared) };
            let clip = Motion::read(source, key, skeleton, disc).with_context(|| format!("bank {id} action {key:#x}"))?;
            pending.extend(clip.links.targets().filter(|(slot, id)| (combo::results(*slot) || combo::follows(*slot) || combo::chains(*slot)) && known(id)).map(|(_, id)| id));
            pending.extend(clip.counter.own().filter(known));
            if (holds.contains(&key) || wrestling.values().any(|&id| id == key) || held.contains(&key) || clip.counter.seizes())
                && let Some(p) = clip.pair
            {
                let more = p.others().chain(clip.moments.clips()).filter(known);
                let more: Vec<_> = more.collect();
                held.extend(&more);
                pending.extend(more);
            }
            clips.insert(key, clip.into());
        }
        for key in [4, 6, 7, 33, 55, 56, 58, 61, 62, 71, 72, 264, 265, pair::STAGGER.0].into_iter().chain(STEPS.ids()).chain(STOP).chain(Some(hop::TUCKED).filter(|id| shared.ids().contains(id))) {
            clips.insert(key, Motion::read(shared, key, skeleton, disc)?.into());
        }
        for id in Deed::ALL.map(Deed::clip).into_iter().chain([field::PULL, field::PUSH, field::CLIMB]).filter(|id| shared.ids().contains(id)) {
            clips.insert(id, Motion::read(shared, id, skeleton, disc)?.harmless().into());
        }
        let quits = Some(quits).filter(|id| clips.get(id).is_some_and(|c: &std::sync::Arc<Motion>| c.quits.is_some()));
        if let Some(next) = quits.and_then(|id| clips[&id].pair?.next).filter(|id| bank.ids().contains(id)) {
            clips.insert(next, Motion::read(&bank, next, skeleton, disc)?.into());
        }
        Ok(Self {
            quits,
            idle,
            attacks: rows,
            directional,
            clips,
            guests: Vec::new(),
            falls,
            rises,
            lying,
            grabs,
            holds,
            wrestling,
            charges,
            ways,
            special,
            sway,
            steps,
            wards,
            jumps,
            brain: None,
            frame: Frame::default(),
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Idle,
    Walk,
    Guard,
    Strike,
    /// Jumps, or has just come down.
    Jump,
    Hit,
    /// On its way up from the ground.
    Rise,
    Down,
    Falling,
    /// Holds the other one, or is held.
    Paired,
}
#[derive(Clone)]
pub struct Fighter {
    pub pos: Vec2,
    pub pick: Pick,
    pub model: usize,
    pub name: String,
    shape: std::sync::Arc<Shape>,
    /// Its spheres, now and a tick ago.
    volumes: Volumes,
    before: Volumes,
    /// Where it turns to.
    aim: Vec2,
    /// Where its motion turns to (.5462 of the original), and whether the opponent is one it goes after (0x800363d0).
    mark: Vec2,
    reels: bool,
    pub face: Vec2,
    /// How far where it goes is from there, while a move turns the body itself.
    offset: f32,
    /// What is left of an extra turn to one who is not ahead, over the startup of an attack.
    wheel: f32,
    /// Whether its body is in that of the opponent.
    close: bool,
    pub pose: Pose,
    pub bearing: Bearing,
    pub hp: i32,
    /// The end of the red part of the life bar, which follows the life one point every second tick (0x8002bab0).
    pub trail: i32,
    drains: bool,
    pub state: State,
    pub id: u16,
    pub frame: usize,
    pub stun: u8,
    /// Within so many of the last ticks of a stun it may guard again.
    regain: u8,
    /// Ticks that a counter adds, and whether the row of hits began with one or from behind.
    bonus: i32,
    opened: bool,
    /// It slides no further, once it is on the ground.
    stops: bool,
    /// It holds its guard: whether low.
    shield: Option<bool>,
    /// It pressed in time to break its fall, and it springs up: the ticks it waits after that.
    tuck: Option<tumble::Tuck>,
    /// A low strike comes from near.
    swept: bool,
    /// How it lies on the ground.
    down: Option<lying::Down>,
    springs: Option<usize>,
    /// Hits it took in a row.
    pub taken: u8,
    /// How high its middle is in the air, and how fast it goes up.
    air: Option<(f32, f32)>,
    /// How far its height lags behind that per frame that is left of a change of clips.
    lags: f32,
    /// How much taller its opponent is, of 256.
    taller: i32,
    span: usize,
    /// The joint at which a blow has met it in this tick (0x800c9c50).
    joint: usize,
    hop: Option<hop::Hop>,
    /// How high the last blow throws it.
    up: f32,
    /// The health it loses when it meets the ground (0x8002e97c).
    thud: i32,
    /// How far a contact still pushes it per tick.
    slide: Vec2,
    /// How far it slid in this tick.
    slid: Vec2,
    fall_ticks: u16,
    /// How deep the ground beside the ring is.
    below: f32,
    /// In a room of Quest: there is no ring to fall from.
    pub indoors: bool,
    /// Its strikes have no recovery (0x80031fe4).
    pub hyper: bool,
    /// How much bigger than usual it is: potions of Quest change that.
    pub grown: f32,
    pub low: bool,
    /// So many ticks ago it crouched.
    rose: u8,
    /// The heading of the camera that the player sees it with, of 4096.
    pub camera: i32,
    prev: u8,
    /// The buttons it pressed in this tick.
    tap: u8,
    /// Guard and the middle attack make a grab.
    grabs: bool,
    history: History,
    connected: bool,
    blend: u8,
    source: Pose,
    join: join::Join,
    queued: Option<(u16, usize)>,
    /// The attack button that called the move that waits, and for how many ticks a way still changes it.
    plain: Option<(usize, u8)>,
    /// The move that waits was called just in time, and then a bone trails sparks for some ticks.
    timed: bool,
    glow: Option<(u8, u8)>,
    lights: Vec<light::Light>,
    /// Its cry goes on.
    cries: bool,
    /// Moves that are others by now, after a blow with some result.
    swaps: [Option<(u16, u16)>; 3],
    /// It struck out of a hold, and goes on striking.
    chain: bool,
    /// Nothing follows this move.
    barred: bool,
    /// Guard was pressed in it, and it goes back to where it began.
    dropped: bool,
    returns: bool,
    presses: timing::Presses,
    /// Ticks since it was struck.
    calm: u16,
    /// A throw it can begin at once, and that it does.
    prey: Option<u16>,
    pounces: bool,
    /// Whether the opponent stands there with its wits, and whether it looks elsewhere.
    foe: (bool, bool),
    /// For how many ticks it has run (0x80036b2c).
    ran: u16,
    stats: Stats,
    /// How fast it runs in a Quest, and how sharp its bend is.
    speed: i32,
    bend: i32,
    /// In a Quest it goes where it wants, seen from a camera with this heading, until an opponent is near.
    pub free: Option<i32>,
    /// There is a ledge before it that it can climb.
    pub ledge: bool,
    /// The thing in its hands, what it is about to do with it, and what it has just done.
    holds: Option<Thing>,
    deed: Option<Deed>,
    pub done: Option<Deed>,
    /// The buttons for that are still held.
    pressed: bool,
    /// The health it paid for the orb between its hands, and whether it is done with that.
    charge: i32,
    charged: bool,
    /// Its clip has made its orb.
    cast: bool,
    /// Where the opponent is.
    /// Where the middle of the opponent is, for a clip with a spell.
    middle: Vec3,
    pub heard: Vec<Heard>,
    library: std::sync::Arc<Library>,
    daze: daze::Daze,
    pub hands: hands::Hands,
    mind: Mind,
}
/// The hero of a Quest faces an opponent who is as near as this (0x80037a7c).
const NEAR: f32 = 3072.;
impl Blow {
    fn burst(&self, at: Vec3, seed: u32) -> Burst {
        let kind = match self.guarded {
            true => burst::Kind::Guard,
            false if self.knock.clean() => burst::Kind::Clean,
            false => burst::Kind::Hit,
        };
        Burst::new(kind, at, seed)
    }
}
impl Fighter {
    /// The dust it raised in this tick, and the sparks.
    fn dust(&mut self, seed: u32) -> Vec<Burst> {
        self.shine();
        if self.glow.is_none() && self.heard.is_empty() && self.lights.is_empty() {
            return vec![];
        }
        let bones = rig::skeleton(self, &self.shape.dimensions);
        let place = |bone: u8| bones.get(usize::from(bone)).map(|m| Vec3::from(m.translation));
        let lights = self.lights.iter().zip(1..).filter_map(|(l, n)| {
            let bone = bones.get(usize::from(l.bone))?;
            let (kind, drift) = if l.inward { (burst::Kind::Gathers(l.sprite), 0.) } else { (burst::Kind::Flame(l.sprite), light::DRIFT) };
            let way = Vec3::from(bone.matrix3.y_axis).normalize_or_zero();
            Some(Burst::new(kind, bone.translation.into(), seed.wrapping_add(n << 20)).drifts(way * drift))
        });
        let trail = self.glow.and_then(|(n, _)| place(n)).map(|at| Burst::new(burst::Kind::Trail, at, seed));
        let raised = self.heard.iter().filter_map(|h| match h.noise {
            Noise::Dust => Some(Burst::new(burst::Kind::Dust, self.target(0), seed)),
            Noise::Sparks { bone, glow } => {
                let kind = if glow { burst::Kind::Guard } else { burst::Kind::Hit };
                place(bone).map(|at| Burst::new(kind, at, seed))
            }
            _ => None,
        });
        raised.chain(trail).chain(lights).collect()
    }
    fn new(library: std::sync::Arc<Library>, shape: std::sync::Arc<Shape>, i: usize, pick: Pick) -> Self {
        let mut pose = library.clips[&library.idle].frames[0];
        pose.center();
        Self {
            pos: START[i],
            model: 0,
            name: String::new(),
            shape,
            volumes: [None; bodies::SPHERES],
            before: [None; bodies::SPHERES],
            aim: -START[i].normalize(),
            mark: -START[i].normalize(),
            reels: false,
            pick,
            face: -START[i].normalize(),
            offset: 0.,
            wheel: 0.,
            close: false,
            pose,
            bearing: Bearing::default(),
            hp: HEALTH,
            trail: HEALTH,
            drains: false,
            state: State::Idle,
            id: library.idle,
            frame: 0,
            camera: 0,
            prev: 0,
            tap: 0,
            grabs: false,
            history: History::default(),
            connected: false,
            low: false,
            rose: u8::MAX,
            stun: 0,
            regain: 0,
            bonus: 0,
            opened: false,
            stops: false,
            shield: None,
            tuck: None,
            down: None,
            swept: false,
            springs: None,
            taken: 0,
            air: None,
            lags: 0.,
            taller: 0,
            span: 0,
            joint: 0,
            hop: None,
            up: 1.,
            thud: 0,
            slide: Vec2::ZERO,
            slid: Vec2::ZERO,
            fall_ticks: 0,
            below: BELOW,
            indoors: false,
            hyper: false,
            grown: 1.,
            blend: 0,
            source: pose,
            join: join::Join::default(),
            queued: None,
            plain: None,
            timed: false,
            swaps: [None; 3],
            chain: false,
            barred: false,
            dropped: false,
            returns: false,
            presses: Default::default(),
            calm: u16::MAX,
            prey: None,
            pounces: false,
            foe: (true, false),
            glow: None,
            lights: vec![],
            cries: false,
            ran: 0,
            stats: Stats { scale: 1., build: 0, weight: 0, body: 0 },
            heard: Vec::new(),
            speed: 0,
            bend: 0,
            free: None,
            ledge: false,
            holds: None,
            deed: None,
            done: None,
            pressed: false,
            charge: 0,
            charged: false,
            cast: false,
            middle: Vec3::ZERO,
            library,
            daze: daze::Daze::default(),
            hands: hands::Hands::default(),
            mind: Mind::default(),
        }
    }
    /// The same fighter at the start of another fight.
    fn again(&self, i: usize, library: std::sync::Arc<Library>) -> Self {
        Self { name: self.name.clone(), model: self.model, stats: self.stats, ..Self::new(library, self.shape.clone(), i % 2, self.pick) }
    }
    /// Loop the selected fighter's stance without running a round clock.
    pub fn preview(&mut self, tick: u32) {
        let idle = &self.library.clips[&self.library.idle].frames;
        self.pose = idle[tick as usize % idle.len()];
        self.pose.center();
    }
    /// It stands there before the fight, which goes on from here.
    pub fn wait(&mut self, tick: u32) {
        self.preview(tick);
        self.frame = tick as usize % self.library.clips[&self.library.idle].frames.len();
    }
    /// Use the current actor's stride while the floor supplies translation.
    pub fn explore(&mut self, face: Vec2, walking: bool, tick: u32) {
        self.pos = Vec2::ZERO;
        self.face = face.try_normalize().unwrap_or(Vec2::NEG_Y);
        if walking && let Some(stride) = self.library.clips.get(&self.library.steps.stride[0]) {
            self.pose = stride.frames[tick as usize % stride.frames.len()];
            self.pose.center();
        } else {
            self.preview(tick);
        }
    }
    /// One tick of a Quest's hero without an opponent: the pad is seen from a camera with this heading, and the hero
    /// turns with it (0x8003ad14, 0x80036154). How far the hero goes.
    pub fn stroll(&mut self, pad: Pad, camera: i32) -> Vec2 {
        // (the original has the same rules for it, 0x80038c44: it strikes and guards as in a fight)
        (self.pos, self.free) = (Vec2::ZERO, Some(camera));
        self.advance(pad, self.face * NEAR);
        let by = std::mem::take(&mut self.pos);
        // (one who only stands sways, and does not go anywhere)
        if self.state == State::Idle {
            Vec2::ZERO
        } else {
            by
        }
    }
    /// Whether it strikes.
    #[cfg(test)]
    pub fn hits_out(&self) -> bool {
        self.state == State::Strike && self.hop.is_none()
    }
    /// It opens a door and goes through. False if it has no clip for that.
    pub fn open_door(&mut self, clip: u16) -> bool {
        let can = self.library.clips.contains_key(&clip);
        if can {
            self.begin(clip, State::Strike);
        }
        can
    }
    /// It stands again.
    pub fn stand(&mut self) {
        self.begin(self.library.idle, State::Idle);
    }
    fn roam(&mut self, pad: Pad, camera: i32) {
        let own = eye::heading(self.face);
        let way = toward(pad, camera, own);
        let last = self.frame >= self.library.clips[&self.id].frames.len();
        if self.busy() && !last {
            return self.pace(false, false);
        }
        if !matches!(self.state, State::Idle | State::Walk) {
            self.state = State::Idle;
        }
        let paces = self.library.steps.paces();
        let start = self.library.steps.start;
        let now = (self.state == State::Walk).then_some(self.id);
        let foot = paces.iter().find_map(|p| p.iter().position(|&id| Some(id) == now)).or((now == Some(start[0])).then_some(1));
        let left = way.is_some_and(|w| (1..4).contains(&w));
        let right = way.is_some_and(|w| w > 4);
        let mut turn = 0;
        let next = if let Some(foot) = foot {
            self.speed = match way {
                Some(0 | 1 | 7) => (self.speed + 10).min(512),
                Some(4) => self.speed - 10,
                Some(_) => self.speed - if self.speed > PACES[1] { 2 } else { 0 },
                None => self.speed - 4,
            };
            self.bend = match (left, right) {
                (true, _) => (self.bend + 1).clamp(1, 128),
                (_, true) => (self.bend - 1).clamp(-128, -1),
                _ => 0,
            };
            turn = self.bend;
            if self.speed <= 0 {
                way.map(|w| self.library.steps.walk[w]).or(Some(STOP[foot ^ 1]))
            } else if last {
                let pace = PACES.iter().position(|&p| self.speed >= p).unwrap_or(2);
                Some(paces[pace][foot ^ 1])
            } else {
                now
            }
        } else {
            let next = self.gait(last);
            // (a run is always ahead)
            let next = next.map(|id| start.iter().position(|&s| s == id && s != start[0]).map_or(id, |_| self.library.steps.walk[way.unwrap_or(0)]));
            (self.speed, self.bend) = (if next == Some(start[0]) { RUNS } else { 0 }, 0);
            if next.is_some_and(|id| [self.library.steps.walk, self.library.steps.stride].iter().flatten().any(|&s| s == id)) {
                // To the side it goes around, and ahead or back it turns to where the camera looks.
                turn = match (left, right) {
                    (true, _) => VEERS,
                    (_, true) => -VEERS,
                    _ => eye::between(own, camera),
                };
            }
            next
        };
        let (id, state) = next.map_or((self.library.idle, State::Idle), |id| (id, State::Walk));
        if id != self.id || state != self.state || last {
            self.begin(id, state);
        }
        self.face = eye::facing(own + turn.clamp(-VEERS, VEERS));
        self.pace(last, false);
    }
    /// The same hero as in the fight or on the floor before, in the middle of a step.
    pub fn go_on(&mut self, old: &Self) {
        if self.pick != old.pick || !self.library.clips.contains_key(&old.id) {
            return;
        }
        (self.pose, self.source, self.face, self.aim, self.prev) = (old.pose, old.source, old.face, old.face, old.prev);
        self.join = old.join;
        self.history = old.history.clone();
        (self.id, self.frame, self.offset) = (old.id, old.frame, old.offset);
        if matches!(old.state, State::Idle | State::Walk) {
            (self.state, self.blend, self.speed, self.bend) = (old.state, old.blend, old.speed, old.bend);
        } else {
            self.begin(self.library.idle, State::Idle);
        }
    }
    fn begin(&mut self, id: u16, state: State) {
        if matches!(state, State::Hit | State::Paired) {
            self.darken();
        }
        self.hands.begin();
        self.source = self.pose;
        self.arrive(self.leave(id));
        // The turn of the last clip becomes the fighter's own, and some clips begin with one (0x80031ec4).
        let (spin, front) = match self.library.clips.get(&id) {
            Some(m) if state != State::Paired => (angle(m.links.spin), angle(m.links.front)),
            _ => (0., 0.),
        };
        let turn = self.offset + spin;
        if turn != 0. {
            self.face = Vec2::from_angle(turn).rotate(self.face);
            self.source.swing(turn);
            self.pose.swing(turn);
        }
        (self.offset, self.wheel) = (front, 0.);
        (self.tuck, self.springs, self.down, self.stops) = (None, None, None, false);
        self.blend = if state == State::Hit { 2 } else { 4 };
        self.state = state;
        self.id = id;
        self.frame = 0;
        self.air = None;
        self.lags = 0.;
        self.hop = None;
        self.connected = false;
        self.swaps = [None; 3];
        self.barred = false;
        (self.dropped, self.returns) = (false, false);
        self.presses.begin();
        self.chain &= state == State::Strike;
        (self.queued, self.plain) = (None, None);
        (self.charge, self.charged, self.cast) = (0, false, false);
    }
    /// Where it goes and what counts as ahead of it.
    pub fn front(&self) -> Vec2 {
        Vec2::from_angle(self.offset).rotate(self.face)
    }
    /// Where its body looks, for a blow that reaches it. Some moves turn on the spot, and their first frames look the old way.
    fn chest(&self) -> Vec2 {
        let twist = self.library.clips.get(&self.id).filter(|c| c.heeds.twists(self.frame)).and_then(|c| c.frames.get(self.frame.max(1) - 1));
        twist.map_or_else(|| self.front(), |pose| Vec2::from_angle(pose.angles[0].y).rotate(self.face))
    }
    /// Where one in this direction is (0x80039318): ahead, to either side, or behind on either side.
    fn sector(&self, to: Vec2) -> usize {
        let units = (-self.front().angle_to(to) * 4096. / std::f32::consts::TAU).round() as i32;
        match (units + 512) & 4095 {
            0..1024 => 0,
            1024..2048 => 1,
            3072.. => 2,
            _ if units & 2048 != 0 => 4,
            _ => 3,
        }
    }
    fn radius(&self) -> f32 {
        if !self.creature() {
            return 395.;
        }
        // Base spacing on the neutral root so attacks and crouches never
        // change separation mid-move. Low creatures can get closer.
        (self.library.clips[&self.library.idle].frames[0].points[0].y * 0.39).clamp(240., 395.)
    }
    pub fn frame(&self) -> Frame {
        self.library.frame
    }
    fn creature(&self) -> bool {
        !self.shape.surface.is_empty()
    }
    /// Where its spheres are at the end of a tick.
    fn measure(&mut self) {
        self.bearing.swing(self.pose.extra.tail, self.frame);
        self.before = self.volumes;
        self.volumes = self.shape.clone().volumes(self);
    }
    /// Look at the opponent, while on its feet and free.
    fn watch(&mut self, other: &Self) {
        self.look_at(rig::skeleton(other, &other.shape.dimensions)[11].translation.into());
        if self.library.clips[&self.id].cast.is_some() {
            self.middle = rig::skeleton(other, &other.shape.dimensions)[1].translation.into();
        }
    }
    fn look_at(&mut self, point: Vec3) {
        let free = matches!(self.state, State::Idle | State::Walk | State::Guard | State::Strike | State::Jump) && !self.frame().stares;
        let seen = free.then(|| rig::gaze(self, &self.shape.dimensions, point));
        self.bearing.watch(seen);
    }
    /// The spheres that push another body.
    fn solid(&self) -> u32 {
        match self.library.clips[&self.id].thin {
            Some((from, to, mask)) if (usize::from(from)..=usize::from(to)).contains(&self.frame) => !mask,
            _ => u32::MAX,
        }
    }
    /// Two bodies do not go through each other: they give way in the next tick (0x8004cb70).
    fn part(a: &mut Self, b: &mut Self) {
        if a.state != State::Falling && b.state != State::Falling {
            let deep = body::depth((&a.volumes, a.solid()), (&b.volumes, b.solid()));
            let [x, y] = body::push((a.pos, a.stats.weight), (b.pos, b.stats.weight), deep);
            // (nothing goes after one who is thrown off its feet)
            let close = deep.is_some_and(|v| v >= CLOSE);
            (a.close, b.close) = (a.close || close && b.fallen().is_none(), b.close || close && a.fallen().is_none());
            (a.reels, b.reels) = (b.reeling(), a.reeling());
            a.shove(x);
            b.shove(y);
        }
    }
    /// Its motion is one that strikes go after (the flags 0x2034000, 0x800363d0).
    fn reeling(&self) -> bool {
        self.library.clips.get(&self.id).is_some_and(|c| c.flags & 0x0203_4000 != 0)
    }
    /// Thrown off its feet: not on the ground yet, or lying there.
    fn fallen(&self) -> Option<bool> {
        if self.down.is_some() {
            return Some(true);
        }
        let (at, _) = self.library.clips[&self.id].lands.filter(|_| matches!(self.state, State::Hit | State::Down))?;
        Some(self.frame >= at)
    }
    /// Nothing hits one who lies or gets up.
    fn safe(&self) -> bool {
        matches!(self.state, State::Down | State::Falling | State::Paired) || self.state == State::Rise && self.springs.is_none() || self.fallen() == Some(true)
    }
    /// Turn as its motion does (0x80036154). The opponent is that way.
    fn turn(&mut self, dir: Vec2, close: bool) {
        let motion = &self.library.clips[&self.id];
        let flags = motion.flags;
        // (the frame it comes to in this tick)
        let (frame, begins) = (self.frame + 1, self.frame == 0);
        let [stays, goes, _] = motion.heeds.at(frame);
        if stays & heed::STILL != 0 {
            return;
        }
        let starts = flags & 0x200 != 0 && (begins || self.pose.phase == Phase::Startup);
        if self.free.is_some() && !starts {
            return;
        }
        let there = if dir.length_squared() > 0.5 && self.free.is_none() { dir } else { self.front() };
        let turned = self.front().angle_to(there).abs() * 4096. / std::f32::consts::TAU;
        let (ahead, behind) = (turned <= 512., turned > 1536.);
        if flags & 0x200 != 0 && begins {
            self.mark = there;
        } else if flags & 0x0100_0400 != 0 {
            // (one who walks looks at an opponent before it, or where it walks to)
            let way = eighth(self.history.held()).map_or(0., |w| w as f32 * std::f32::consts::FRAC_PI_4);
            let goes = Vec2::from_angle(-way).rotate(self.front()).angle_to(there).abs() <= std::f32::consts::FRAC_PI_4;
            self.mark = match (flags & 0x0100_0000 != 0, behind) {
                (true, true) if self.history.held() & 2 == 0 => -there,
                (true, _) => there,
                _ if ahead || goes => there,
                _ => self.front(),
            };
        }
        let struck = self.reels;
        let mut wheel = |left: usize| {
            let more = if left > 0 { self.wheel / left as f32 } else { 0. };
            self.wheel -= more;
            more
        };
        let low = flags & 0x8000 != 0;
        let (to, most) = match () {
            _ if self.pose.extra.beast && low && goes & 0x1000 == 0 => (there, [32., 64., 128.][usize::from(self.frame >= 4) + usize::from(self.frame >= 9)]),
            _ if self.pose.extra.beast && starts => (there, [128., 64., 32.][usize::from(self.frame >= 9) + usize::from(self.frame >= 14)]),
            _ if flags & 0x0100_0400 != 0 => (self.mark, if goes & 0x0200_0000 != 0 { 64. } else { 32. }),
            _ if ahead && flags & 0x0020_0000 != 0 => (there, 32.),
            _ if goes & heed::HUNTS != 0 => (there, 128.),
            _ if goes & heed::FOLLOWS != 0 => (there, 32.),
            _ if starts => {
                let most = if low { 128. } else { 32. } + wheel(motion.startup.saturating_sub(self.frame)) * 4096. / std::f32::consts::TAU;
                // (a strike goes where the opponent was when it began, but after one who reels or whom it touches)
                if struck {
                    (there, most)
                } else if goes & 0x2000_0000 == 0 && close && self.front().angle_to(self.mark).abs() < STEERS {
                    self.mark = there;
                    (there, 128.)
                } else {
                    (self.mark, most)
                }
            }
            _ if flags & 0x800 != 0 && self.hop.is_some_and(|h| h.aloft) => (self.aim, 32.),
            _ if flags & 0x4_0000 != 0 => (there, 32.),
            _ if flags & 0x8_1000 != 0 => (self.mark, 64.),
            _ if flags & 0x80_0000 != 0 => (there, 32.),
            _ => {
                let more = if flags & 0x4000 != 0 { wheel(4usize.saturating_sub(self.frame)) * 4096. / std::f32::consts::TAU } else { 0. };
                if more > 0. {
                    (there, more)
                } else {
                    // (and at last whoever comes to rest)
                    let strikes = flags & 0x200 != 0;
                    let rests = matches!(self.pose.phase, Phase::Recovery | Phase::Complete) && !begins;
                    if behind || !rests || strikes && !struck && self.frame + 1 < motion.settles {
                        return;
                    }
                    (there, if low || flags & 0x2_0000 != 0 || strikes && struck { 32. } else { 8. })
                }
            }
        };
        let away = if stays & heed::AWAY != 0 { Vec2::NEG_X } else { Vec2::X };
        self.swivel(away.rotate(to), most * std::f32::consts::TAU / 4096.);
    }
    fn swivel(&mut self, to: Vec2, most: f32) {
        let angle = self.front().angle_to(to);
        if angle.is_finite() {
            self.face = Vec2::from_angle(angle.clamp(-most, most)).rotate(self.face).normalize_or(self.face);
        }
    }
    /// Whether it comes down on its face.
    fn falls_forward(&self) -> bool {
        self.library.clips[&self.id].lands.is_some_and(|(_, face)| face)
    }
    /// The ticks until a body so far above the point where it lands is there (0x80037ee0).
    fn airtime(over: f32, v: f32) -> f32 {
        let v = v - GRAVITY / 2.;
        (v + (v * v + 2. * GRAVITY * over).max(0.).sqrt()) / GRAVITY
    }
    /// One tick of a fall: the body goes its own way in the air, and the clip waits for the ground (0x8002e6d8,
    /// 0x8003418c). Which frame comes next.
    fn fly(&mut self) -> usize {
        let library = self.library.clone();
        let (now, clip) = (self.frame, &library.clips[&self.id]);
        let hops = self.hop.is_some_and(|h| h.aloft);
        let Some(arc) = clip.arc.filter(|a| now < a.lands && (hops || self.springs.is_some() || matches!(self.state, State::Hit | State::Down) && now + 1 >= a.leaves)) else {
            self.air = None;
            return now;
        };
        let (y, v) = self.air.unwrap_or_else(|| {
            let y = self.pose.points[0].y * self.tall();
            let mut v = (arc.lands + 1).saturating_sub(arc.leaves) as f32 * GRAVITY * self.up / 2.;
            if v > 0. {
                v -= (y - arc.height) * GRAVITY / v / 2.;
            }
            let weight = f32::from(if self.stats.weight == 0 { 80 } else { self.stats.weight });
            v *= 80. / ((weight / 13.).floor() + 73.);
            // (one who is hit again and again flies lower)
            if self.taken > 3 {
                v *= 3. / f32::from(self.taken);
            }
            self.thud = (Self::airtime(y - arc.height, v) as i32).min(50) * 15 / 50;
            // (its weight counts from the next tick on)
            let up = y + v / 2.;
            // Over the change of clips it comes to that height bit by bit (0x8004a3a0).
            let lasts = self.spans()[0];
            if now == 0 && lasts > 0 {
                let own = clip.frames[0].points[0].y;
                self.lags = (up + v + own * (self.tall() - 1.) - y) / lasts as f32;
                self.span = lasts;
            }
            (up, v + GRAVITY)
        });
        let v = v - GRAVITY;
        let (y, over) = (y + v, y + v - arc.height);
        if v <= 0. && over < 0. && (!hops || now >= arc.leaves) {
            self.air = None;
            // (it knocks out only after many hits in a row, and there is nothing to hit beside the ring)
            if !hops && self.springs.is_none() && self.hp > 0 && !self.beyond(OUT) {
                self.hp = (self.hp - self.thud).max(i32::from(self.taken < BEATEN));
                if self.hp == 0 {
                    self.state = State::Down;
                }
            }
            return arc.lands - 1;
        }
        self.air = Some((y, v));
        let late = (now as f32 + Self::airtime(over, v)).round() > arc.lands as f32;
        if late && now >= arc.waits {
            now - 1
        } else {
            now.min(arc.lands - 2)
        }
    }
    /// Go on with a push. Nothing slows it down in the air.
    fn glide(&mut self) {
        // (0x8002e6d8: not before it has left the ground)
        if matches!(self.state, State::Hit | State::Down) && self.library.clips[&self.id].arc.is_some_and(|a| self.frame + 1 < a.leaves) {
            return;
        }
        let drives = self.drives();
        self.pos += self.slide;
        self.slid = self.slide;
        if drives || self.hop.is_some_and(|h| h.aloft) {
            return;
        }
        let taken = match self.fallen() {
            Some(false) => return,
            Some(true) if self.stops => STANDING,
            Some(true) if self.beyond(EDGE - BRINK) => EDGED,
            Some(true) => LYING,
            None => STANDING,
        };
        self.slide = self.slide.normalize_or_zero() * (self.slide.length() - taken).max(0.);
    }
    /// Its clip is one of a croucher.
    pub fn ducks(&self) -> bool {
        self.library.clips.get(&self.id).is_some_and(|c| c.low())
    }
    /// It is low in this moment, whatever it did when its move began (0x80036890).
    fn stoops(&self) -> bool {
        self.ducks() || self.library.clips.get(&self.id).is_some_and(|c| c.heeds.stoops(self.frame))
    }
    /// How large its body is in the ring.
    fn tall(&self) -> f32 {
        self.scale() * self.grown
    }
    pub fn scale(&self) -> f32 {
        self.stats.scale
    }
    /// Come nearer to a size, a twentieth of the usual one per tick (0x800378e8).
    pub fn grow(&mut self, to: f32) {
        let step = 204. / 4096.;
        self.grown += (to - self.grown).clamp(-step, step);
    }
    fn say(&mut self, noise: Noise) {
        self.heard.push(Heard { noise, slot: self.pick.slot, build: self.stats.build });
    }
    pub fn target(&self, n: usize) -> Vec3 {
        let p = self.pose.points[n] * self.scale() * self.grown;
        let v = self.pos + self.face.perp() * p.x - self.face * p.z;
        Vec3::new(v.x, p.y, v.y)
    }
    /// It runs straight ahead.
    fn runs_ahead(&self) -> bool {
        self.state == State::Walk && {
            let s = &self.library.steps;
            [s.start[0], s.run[0], s.foot].iter().chain(&STOP).any(|&id| id == self.id)
        }
    }
    /// The step to go on with, if any (0x8003ad14, 0x8002f0c0).
    fn gait(&self, last: bool) -> Option<u16> {
        let Steps { walk, stride, dash: dashes, start, run: runs, foot, .. } = self.library.steps;
        let way = eighth(self.history.held());
        let now = (self.state == State::Walk).then_some(self.id);
        let (dash, run) = (dashes.iter().position(|&id| Some(id) == now), start.iter().chain(&runs).chain([&foot]).any(|&id| Some(id) == now));
        if let Some(way) = way.filter(|&w| dash != Some(w) && self.history.twice()) {
            return Some(dashes[way]);
        }
        if let Some(to) = dash {
            return match way {
                // (one who dashed back walks on)
                Some(w) if w == to && self.frame >= DASHES && to != 4 => Some(start[w]),
                Some(w) if w != to => Some(walk[w]),
                _ => now.filter(|_| !last).or(way.map(|w| walk[w])),
            };
        }
        if run {
            let ahead = now.filter(|&id| [start[0], runs[0], foot].contains(&id));
            return match way {
                Some(0) if ahead.is_some() => ahead.map(|id| match (last, id == runs[0]) {
                    (false, _) => id,
                    (true, true) => foot,
                    (true, false) => runs[0],
                }),
                Some(w) => now.filter(|&id| !last && (id == runs[w] || id == start[w])).or(Some(runs[w])),
                // (it stops with the next step)
                None => ahead.map(|id| if last { STOP[usize::from(id == runs[0])] } else { id }),
            };
        }
        if now.is_some_and(|id| STOP.contains(&id)) && way.is_none() {
            return now.filter(|_| !last);
        }
        let way = way?;
        // (one who walks another way takes the next step there at once, 0x8002ce5c)
        let walks = now.is_some_and(|id| id != walk[way] && walk.iter().chain(&stride).any(|&w| w == id));
        Some(if walks || (now == Some(walk[way]) && last) { stride[way] } else { walk[way] })
    }
    fn advance(&mut self, pad: Pad, other: Vec2) {
        self.heard.clear();
        let p = pad;
        self.camera = self.free.unwrap_or(self.camera);
        self.history.record(p, turned(self.camera, eye::heading(self.face)));
        self.shield = (p.buttons & 8 != 0).then_some(p.down);
        let press = p.buttons & !self.prev;
        self.prev = p.buttons;
        self.tap = press;
        self.presses.note(p, self.history.held(), press);
        self.rose = if self.low { 0 } else { self.rose.saturating_add(1) };
        self.calms();
        self.suffer(p);
        self.grip();
        if self.state == State::Paired {
            return;
        }
        self.glow = self.glow.and_then(|(bone, left)| (left > 1).then_some((bone, left - 1)));
        let flags = self.library.clips[&self.id].flags;
        if flags & 0x0100_0000 != 0 {
            self.ran = self.ran.saturating_add(1);
        } else if flags & 1 == 0 {
            self.ran = 0;
        }
        let close = std::mem::take(&mut self.close);
        let again = self.conjure(p.buttons & 7 != 0);
        let dir = (other - self.pos).normalize_or_zero();
        let attack = if press & 2 != 0 {
            Some((0, 0))
        } else if press & 1 != 0 {
            Some((1, 2))
        } else if press & 4 != 0 {
            Some((2, 3))
        } else {
            None
        };
        // (Mid and High together. The PS1 has it on Mid with the analog stick pressed in.)
        let special = self.library.special.filter(|_| press & 3 != 0 && p.buttons & 15 == 3 && !self.low);
        if special.is_some() && self.state == State::Strike && self.frame <= CHORD && self.library.attacks[0].iter().flatten().any(|id| *id == self.id) {
            self.state = State::Idle;
        }
        if let Some(id) = self.quits(p, press) {
            self.history.spend();
            self.begin(id, State::Strike);
        }
        if self.powers_down() {
            self.pace(false, again);
            return;
        }
        if self.soar(p, press, other) {
            self.glide();
            self.turn(dir, false);
            self.pace(self.frame >= self.library.clips[&self.id].frames.len(), again);
            return;
        }
        if self.state == State::Strike {
            self.feints(press);
            if self.returns {
                if self.rewind() {
                    self.begin(self.library.idle, State::Idle);
                }
                return;
            }
        }
        self.tumbles();
        let clip = &self.library.clips[&self.id];
        if let Some((_, ticks)) = clip.rest.drops.filter(|&(at, _)| self.state == State::Strike && self.frame >= at) {
            self.lie(clip.flags >> 31 != 0, ticks);
        }
        let motion = &self.library.clips[&self.id];
        let last = self.frame >= motion.frames.len();
        if self.state == State::Strike {
            // A move that waits is only changed by a way that comes a little late (0x800393cc).
            let frame = self.frame as u8;
            let input = self.input(p, press, (other - self.pos).length(), dir);
            let contact = self.queued.is_some_and(|(_, at)| at <= self.frame) && self.connected;
            let follow = match (contact, self.queued, self.plain) {
                (false, None, _) if !self.barred => {
                    let next = input.next(&motion.links, frame);
                    self.plain = next.filter(|n| matches!(n.follow, FollowUp::Buffer { .. })).and_then(|n| n.plain).map(|button| (button, combo::LATE));
                    self.timed = next.is_some_and(|n| n.timed);
                    next.map(|n| n.follow)
                }
                (false, Some(_), Some((button, left))) => {
                    let late = input.late(&motion.links, frame, button);
                    self.plain = (left > 1 && late.is_none()).then_some((button, left - 1));
                    late
                }
                _ => None,
            };
            let unread = follow.is_none();
            if let Some(follow) = follow {
                self.history.spend();
                self.queued = Some(match follow {
                    FollowUp::Start(id) => (self.swapped(id), self.frame),
                    FollowUp::Buffer { action, delay } => (self.swapped(action), self.frame + delay.max(0) as usize),
                })
                .filter(|(id, _)| self.library.clips.contains_key(id));
            }
            if let Some((id, _)) = self.queued.filter(|(_, n)| *n <= self.frame) {
                let next = &self.library.clips[&id];
                if std::mem::take(&mut self.timed) && next.damage > 0 {
                    self.glow = combo::TRAILS.get(usize::from(next.kind)).map(|&bone| (bone, combo::TRAIL));
                }
                self.begin(id, State::Strike);
                // A press on the tick that a move starts by itself is already one of that move's.
                if let Some(next) = input.next(&self.library.clips[&id].links, 1).filter(|_| unread) {
                    self.history.spend();
                    self.timed = next.timed;
                    self.queued = Some(match next.follow {
                        FollowUp::Start(id) => (id, 1),
                        FollowUp::Buffer { action, delay } => (action, 1 + delay.max(0) as usize),
                    })
                    .filter(|(id, _)| self.library.clips.contains_key(id));
                }
            } else if last || self.spent() {
                self.state = State::Idle
            }
        }
        let lands = self.library.clips[&self.id].lands;
        // (what is left of a fall's stun begins on the ground)
        let falls = self.state == State::Hit && lands.is_some() && self.library.lying.falls();
        if self.stun > 0 && !falls && self.down.is_none() {
            self.stun -= 1;
        }
        let sways = self.state == State::Hit && self.dazed() && self.sway(last || self.pose.phase == Phase::Complete);
        if self.down.is_some() {
            self.lies(p, self.sector((other - self.pos).normalize_or(self.face)));
        } else if falls && !sways && last {
            self.lie(lands.is_some_and(|l| l.1), self.stun);
        } else if self.state == State::Hit && !sways && self.stun == 0 && (last || lands.is_none()) {
            self.taken = 0;
            match lands.map(|(_, face)| self.library.rises[usize::from(face)]).filter(|id| self.library.clips.contains_key(id)) {
                Some(id) => self.begin(id, State::Rise),
                None => self.state = State::Idle,
            }
        } else if self.state == State::Rise && if self.springs.is_some() { self.sprung() } else { last || self.pose.phase == Phase::Complete } {
            self.state = State::Idle;
        }
        self.glide();
        let held = self.state == State::Guard && self.stun > 0;
        if matches!(self.state, State::Idle | State::Walk | State::Guard) && !held {
            if let Some(camera) = self.free {
                self.aim = self.face;
                let leaps = press & hop::JUMP != 0 && self.springs().is_some();
                if attack.is_none() && p.buttons & 8 == 0 && !leaps {
                    self.low = false;
                    self.roam(pad, camera);
                    return;
                }
            } else if dir.length_squared() > 0.5 {
                self.aim = dir;
            }
            self.low = p.down && p.buttons & 8 != 0;
            // (right after it stood up it strikes as if it still crouched, 0x8003a3c4)
            let stoops = self.low || self.rose <= RISES_IN;
            let mut wheel = 0.;
            let (mut turn, mut stays) = (None, false);
            let mut hop = if attack.is_none() && press & hop::JUMP != 0 && p.buttons & 8 == 0 { self.springs() } else { None };
            let (id, state) = if let Some((button, row)) = attack {
                let side = self.sector(self.aim);
                let guarded = p.buttons & 8 != 0;
                self.pounces = button == 1 && guarded && self.history.taps()[1] & combo::AHEAD != 0 && self.prey.is_some();
                let row = self.library.attacks[usize::from(stoops)][row + usize::from(guarded && row != 2)];
                let ordinary = row[side];
                let low = usize::from(self.low);
                let running = self.runs_ahead() && side == 0;
                let grab =
                    (guarded && button == 1 && self.grabs).then(|| if running { [self.library.grabs[pair::RUNNING][low]; 2] } else { [self.library.grabs[low][side], self.library.grabs[low][0]] });
                let grab = grab.filter(|[id, _]| self.library.clips.contains_key(id));
                let front = grab.map_or(row[0], |[_, front]| front);
                let grab = grab.map(|[id, _]| id);
                // (one who crouches grabs all the same)
                let held = (guarded && side == 0 && !(button == 1 && (p.down || running))).then(|| self.history.held());
                let held = held.and_then(|held| WAYS.iter().position(|(way, _)| held & way != 0)).map(|i| self.library.ways[i][button]);
                let action = if let Some(id) = held.filter(|id| self.library.clips.contains_key(id)) {
                    id
                } else if let Some(id) = grab.or(special) {
                    id
                } else if guarded {
                    ordinary
                } else if let Some(&id) = self.library.charges.get(button).filter(|id| running && self.library.clips.contains_key(id)) {
                    id
                } else {
                    self.history.row().filter(|_| side == 0).map(|i| self.library.directional.0[i][button]).filter(|id| self.library.clips.contains_key(id)).unwrap_or(ordinary)
                };
                if action == front {
                    wheel = [0., 0.25, 0.25, 0.5, 0.5][side] * std::f32::consts::TAU;
                }
                (action, State::Strike)
            } else if p.buttons & 8 != 0 {
                turn = self.guards(last);
                stays = turn.is_none();
                (turn.map_or(self.id, |t| t.id), State::Guard)
            } else if hop.is_some_and(|(_, hop)| hop.ahead()) && self.climbs() {
                hop = None;
                (field::CLIMB, State::Strike)
            } else if let Some((id, _)) = hop {
                (id, State::Jump)
            } else if let Some(id) = self.gait(last) {
                (id, State::Walk)
            } else {
                turn = self.rests(last);
                stays = turn.is_none();
                (turn.map_or(self.id, |t| t.id), State::Idle)
            };
            if attack.is_some() || state == State::Jump || state == State::Walk && self.library.steps.start.contains(&id) && id != self.id {
                self.history.spend();
            }
            if stays {
                self.state = state;
            } else if id != self.id || state != self.state || last {
                self.turn_to(turn.unwrap_or(ward::Turn { id, back: false }), state);
                self.wheel = wheel;
                self.hop = hop.map(|(_, hop)| hop);
            }
        }
        self.turn(dir, close);
        self.pace(last, again);
    }
    /// The next frame of its clip, and where that takes it.
    fn pace(&mut self, last: bool, again: bool) {
        let next = self.fly();
        let motion = &self.library.clips[&self.id];
        let now = next.min(motion.frames.len() - 1);
        self.show(now + 1);
        if self.state == State::Falling && last {
            // After the authored drop the PS1 holds the final pose while
            // gravity moves the entire body down to the lower plane.
            self.fall_ticks = self.fall_ticks.saturating_add(1);
            let t = f32::from(self.fall_ticks);
            let drop = (t * (218. + 5.25 * t)).min(self.below);
            for v in &mut self.pose.points {
                v.y -= drop;
            }
        }
        if let Some((y, _)) = self.air {
            let left = self.span.saturating_sub(now + 1);
            let up = (y - self.lags * left as f32) / self.tall() - self.pose.points[0].y;
            self.pose.points.iter_mut().for_each(|p| p.y += up);
        }
        // (a pose held at the end of its move is heard once)
        if self.frame != now + 1 {
            self.frame = now + 1;
            let (library, now) = (self.library.clone(), self.frame);
            for &(_, noise) in library.clips[&self.id].noises.iter().filter(|(at, _)| usize::from(*at) == now && !again) {
                self.say(noise);
            }
        }
    }
    /// What the pad says, for the links of a move.
    fn input(&self, pad: Pad, press: u8, gap: f32, dir: Vec2) -> combo::Input {
        let [taps, mut twice] = self.history.taps();
        // (not ahead or back with the opponent behind: 0x8003ecb8)
        if self.sector(dir) > 2 {
            twice &= !(combo::AHEAD | combo::BACK);
        }
        let chain = self.chain.then_some(if self.foe.0 { combo::Chain::Open } else { combo::Chain::Sure });
        combo::Input { held: pad.buttons, press, clean: self.history.clean(), way: self.history.held(), taps, twice, gap, ran: self.ran, chain, beside: self.foe.1, dropped: self.dropped }
    }
    fn connect(&mut self, guarded: bool) {
        let motion = &self.library.clips[&self.id];
        self.connected = true;
        let (follows, swaps) = combo::after(&motion.links, guarded, self.queued.map(|(id, _)| id));
        self.swaps = swaps;
        // (a move that is due on the next tick comes before what the blow leads to)
        let due = self.queued.is_some_and(|(_, at)| at <= self.frame);
        if let Some(id) = follows.filter(|k| !due && self.library.clips.contains_key(k)) {
            (self.queued, self.timed) = (Some((id, self.frame)), false);
        }
        self.queued = self.queued.map(|(id, at)| (self.swapped(id), at));
    }
    /// The move that this one is by now.
    fn swapped(&self, id: u16) -> u16 {
        self.swaps.iter().flatten().find(|(from, to)| *from == id && self.library.clips.contains_key(to)).map_or(id, |(_, to)| *to)
    }
    /// What a contact of this fighter's move does, before either side reacts.
    fn blow(&self, enemy: &Self, hit: Touch, melee: bool, counter: bool, reactions: Option<&Reactions>) -> Blow {
        let motion = &self.library.clips[&self.id];
        let impact = match melee {
            true => motion.impact,
            false if hit.thrown => HURLED,
            false => SPELL,
        };
        let juggled = enemy.air.is_some();
        // (one who is hit with a foot in the air during its startup falls, 0x8004eb84)
        let trips = melee && counter && !juggled && !hit.guarded && !self.chain && !impact.drops[1] && !motion.force.firm && !enemy.stands();
        let (row, back) = match (juggled, trips) {
            (true, _) => (impact.juggle.row, enemy.falls_forward()),
            (_, true) => (impact.trips.0, enemy.stoops()),
            _ => (impact.rows[usize::from(counter)], enemy.stoops()),
        };
        let quadrant = impact.quadrant(self.face, enemy.chest());
        let reaction = reactions.and_then(|t| if hit.guarded { t.guard(impact.rows[0], back, quadrant) } else { t.action(row, back, quadrant) });
        let push = match (juggled, trips) {
            (true, _) => [impact.juggle.push; 2],
            (_, true) => [impact.trips.1; 2],
            _ => [impact.push[usize::from(counter)], impact.last],
        };
        let up = if juggled { impact.juggle.up } else { impact.up[usize::from(counter)] };
        // (what its own reaction asks for comes first)
        let harm = if counter { hit.damage + hit.damage / 2 } else { hit.damage };
        let answer = if melee && !hit.guarded { self.answer(enemy, counter, harm) } else { None };
        let (reaction, push, up) = answer.map_or((reaction, push, up), |a| (Some(a.id), [a.push; 2], a.up));
        let left = motion.frames.len().saturating_sub(self.frame).min(24) as i32;
        Blow {
            joint: joint(hit.spheres),
            damage: hit.damage,
            guarded: hit.guarded,
            kind: if melee { motion.kind } else { 1 },
            counter: melee && counter,
            reaction,
            drops: answer.map_or(trips || impact.drops[usize::from(counter)], |a| a.throws),
            spell: !melee,
            left,
            way: impact.way(self.face),
            push: push.map(|v| f32::from(v) / 30.),
            up: f32::from(up) / 100.,
            juggled,
            fall: [impact.side(), hit.part],
            knock: if melee { daze::Knock::new(hit.spheres, motion.strength, counter, motion.height, self.face.dot(enemy.chest()) > 0.707) } else { daze::Knock::default() },
            chained: melee && self.chain,
            shock: motion.links.target(combo::SHOCK),
            late: melee && counter && enemy.frame * 2 > enemy.library.clips[&enemy.id].startup,
            behind: self.flank(enemy) == 3,
            extra: motion.force.extra,
            stun: motion.force.chained.filter(|_| melee && self.chain),
            own: answer.is_some(),
            stops: melee && motion.force.stops,
        }
    }
    /// Is its strike over?
    fn spent(&self) -> bool {
        self.pose.phase == Phase::Complete || self.hyper && self.pose.phase == Phase::Recovery
    }
    /// Is it further out than this, on a ring?
    fn beyond(&self, edge: f32) -> bool {
        !self.indoors && self.pos.abs().max_element() > edge
    }
    /// The damage of a blow, and how much health it takes.
    fn harm(&self, b: &Blow) -> (i32, i32) {
        let raw = if b.counter && !b.guarded { b.damage + b.damage / 2 } else { b.damage };
        // (blows in a row do less and less)
        let damage = if b.guarded { 0 } else { (raw * IN_A_ROW[usize::from(self.taken).min(IN_A_ROW.len() - 1)] / 100).max(raw.min(1)) };
        (raw, damage)
    }
    /// Take a blow, as 0x8004ea00 of the original has it. The health it took.
    fn take(&mut self, b: &Blow) -> i32 {
        let (raw, damage) = self.harm(b);
        self.joint = b.joint;
        self.say(Noise::Contact { kind: b.kind, damage: if b.guarded { raw } else { damage }, guarded: b.guarded });
        let weight = f32::from(if self.stats.weight == 0 { 80 } else { self.stats.weight });
        // (one who is in the air already is thrown on)
        let up = self.fallen().is_some() || self.air.is_some();
        // (0x8004ebf0: by the damage before it is made less for hits in a row)
        let last = !b.guarded && (raw >= self.hp || up);
        let force = match (b.guarded, last) {
            (true, _) => 786,
            (_, true) => 1638,
            _ if b.drops => 1638,
            _ => 983,
        };
        let part = if b.guarded { 1. } else { b.push[usize::from(last)] } * if self.low { 0.5 } else { 1. };
        // (most of what throws one off its feet goes up)
        let falls = !b.guarded && (last || b.drops);
        let (power, ahead) = if falls { (damage, THROWN.cos()) } else { (raw, 1.) };
        self.slide = b.way * part * ahead * 4. * ((2 * power * force) as f32 / weight).sqrt();
        if b.guarded {
            // (one who guards again after some hits stays there a little longer)
            let again = if self.taken > 0 && self.opened { 5 } else { 0 };
            (self.taken, self.opened) = (0, false);
            self.stun = (raw * 3 / 8 + b.left / 8 + 5 + again + b.extra.guard).clamp(0, 192) as u8;
            if self.state == State::Hit {
                self.low = self.shield == Some(true);
            }
            let id = b.reaction.filter(|id| self.library.clips.contains_key(id));
            self.begin(id.unwrap_or(if self.low { 61 } else { 58 }), State::Guard);
            self.slide = Vec2::ZERO;
            return 0;
        }
        self.hp = (self.hp - damage).max(0);
        let dazed = self.dazed();
        self.daze.take(b.knock, if falls { damage } else { raw }, falls, b.juggled || up, b.chained);
        let shock = b.shock.filter(|_| b.chained && self.dazed() && !dazed);
        if self.taken == 0 {
            (self.opened, self.bonus) = (false, 0);
        }
        let first = self.taken == 0;
        self.taken = self.taken.saturating_add(1);
        self.up = b.up;
        let fall = (last && !b.juggled && !b.own).then_some(self.library.falls[b.fall[0]][b.fall[1]]);
        let known = |id: &u16| self.library.clips.contains_key(id);
        let id = fall.or(shock).filter(known).or(b.reaction.filter(known)).unwrap_or(if last { 4 } else { 58 });
        self.begin(id, if self.hp == 0 { State::Down } else { State::Hit });
        self.stops = b.stops;
        let clip = &self.library.clips[&id];
        // (only a motion that leaves the ground is thrown, 0x80031424)
        if clip.arc.is_none() {
            self.slide = Vec2::ZERO;
        }
        let height = |p: &Pose| p.points[0].y;
        let floors = if falls { self.daze.floors(raw) } else { 0 };
        let (least, extra) = (clip.arc.map_or(0, |a| a.lands), b.extra.fall);
        let sinks = clip.lands.is_none() && clip.frames.iter().any(|p| height(p) < 0.5 * height(&clip.frames[0]));
        let length = clip.frames.len().min(255) as u8;
        (self.stun, self.regain) = if sinks {
            // (one who sinks to its knees gets up first)
            (length, 0)
        } else if falls {
            ((if b.spell { raw } else { floors } + extra).clamp(1, 192) as u8, 0)
        } else {
            self.stunned(b, raw, least)
        };
        if first {
            self.opened = b.counter || b.behind;
        }
        damage
    }
    fn drain(&mut self) {
        if self.drains && self.trail > self.hp {
            self.trail -= 1;
        }
        self.drains = !self.drains;
    }
    /// What it knows of its opponent before a tick.
    fn eyes(&mut self, foe: &Self) {
        let away = (self.pos - foe.pos).normalize_or(foe.chest()).dot(foe.chest()) < std::f32::consts::FRAC_1_SQRT_2;
        self.foe = (foe.hp > 0 && !foe.dazed(), away);
        self.prey = self.prey(foe);
        self.swept = foe.sweeps(self);
        let size = |f: &Self| (f.tall() * 256.).round() as i32;
        self.taller = if self.pose.extra.beast || foe.pose.extra.beast { 0 } else { size(foe) - size(self) };
    }
    /// What it strikes with now: where from, where to and how thick.
    fn strikes(&self) -> Vec<(Vec3, Vec3, f32)> {
        let mask = self.library.clips[&self.id].strikes;
        body::of(&self.volumes, mask).map(|(i, to, r)| (self.before[i].map_or(to, |v| v.0), to, r)).collect()
    }
    fn hit(&self, enemy: &Self) -> Option<Touch> {
        if self.state != State::Strike || self.connected || self.pose.phase != Phase::Active || enemy.safe() {
            return None;
        }
        let clip = &self.library.clips[&self.id];
        let shields = enemy.shields(self);
        let guards = enemy.state == State::Guard || shields.is_some();
        let low = shields.unwrap_or(enemy.low);
        // (a high one goes over one who crouches)
        if clip.damage == 0 || clip.grab || (clip.height == 0 && enemy.state == State::Guard && enemy.low) || enemy.library.clips[&enemy.id].heeds.evades(enemy.frame, clip.height) {
            return None;
        }
        let guarded = guards && low == (clip.height == 2) && !clip.heeds.breaks(self.frame);
        let strikes = self.strikes();
        let (_, point) = strikes.iter().find_map(|&(from, to, r)| body::meet(from, to, r, &enemy.volumes))?;
        let spheres = strikes.iter().fold(0, |all, &(from, to, r)| all | body::touched(from, to, r, &enemy.volumes));
        let damage = clip.force.damage(clip.damage, self.frame, self.pos.distance(enemy.pos));
        Some(Touch { damage, point, guarded, part: part(joint(spheres)), thrown: false, spheres })
    }
}

/// Which of two strikes that meet in one tick counts: the stronger one, then the one that began to hit earlier.
fn first(players: [&Fighter; 2]) -> Option<usize> {
    let clips = players.map(|p| &p.library.clips[&p.id]);
    let [a, b] = clips.map(|c| c.damage);
    let [x, y] = clips.map(|c| c.frames.iter().position(|p| p.phase == Phase::Active));
    match () {
        _ if a > b + STRONGER => Some(0),
        _ if b > a + STRONGER => Some(1),
        _ if x == y => None,
        _ => Some(usize::from(y < x)),
    }
}
/// The part of the body a strike is made with, as the levels of Quest count them.
fn limb(actor: &Fighter, point: Vec3) -> usize {
    [(4, 2), (5, 3), (1, 4), (2, 5)].into_iter().min_by(|a, b| actor.target(a.0).distance_squared(point).total_cmp(&actor.target(b.0).distance_squared(point))).map_or(2, |a| a.1)
}
/// A blow between a hero of Quest and an opponent of the disc.
struct Duel<'a> {
    foe: Option<&'a Rival>,
    /// The hero strikes.
    offensive: bool,
    guard: bool,
    /// Of the one who is struck.
    life: i32,
}
impl Rival {
    /// One tick of what thrown potions do to it.
    fn affect(&mut self, a: &mut Fighter) {
        if a.hp > 0 {
            self.tick(&mut a.hp);
        }
        a.hyper = self.status().hyper > 0;
        a.grow(self.status().bulk());
    }
}
impl Duel<'_> {
    /// A hit teaches the hero something, and the last one more.
    fn learn(&self, hero: &mut Pack, part: usize, damage: i32) {
        if self.offensive && !self.guard {
            hero.learn(part, self.foe.map(|f| &f.enemy), damage >= self.life);
        }
    }
    fn damage(&self, hero: &mut Pack, part: usize, damage: i32) -> i32 {
        let foe = self.foe.map(|f| &f.enemy);
        let status = self.foe.map(Rival::status);
        let [attack, defence] = self.foe.map_or([0; 2], |f| f.plus(part));
        match (self.offensive, self.guard) {
            (true, false) => {
                let damage = hero.strike(part, foe, defence, damage);
                status.map_or(damage, |s| s.bears(damage))
            }
            (false, false) => hero.suffer(part, foe, attack, status.map_or(damage, |s| s.swings(damage))),
            (false, true) => {
                hero.guard(part, foe, self.life);
                damage
            }
            (true, true) => damage,
        }
    }
}

pub struct Fight {
    /// The camera.
    pub eye: camera::Eye,
    pub missiles: Missiles,
    pub players: [Fighter; 2],
    pub ticks: u32,
    /// Zero disables timeout.
    pub limit: u32,
    /// Both begin it with Hyper.
    pub sudden: bool,
    pub training: bool,
    pub wins: [u8; 2],
    pub sets: u8,
    pub capture_hp: Option<i32>,
    reactions: Option<Reactions>,
    pair: Option<Grip>,

    pub ended: u16,
    pub winner: Option<usize>,
    pub bursts: Vec<Burst>,
    pub jolt: camera::Jolt,
    pub ring_out: bool,
    pub hits: [u16; 2],
    pub damage: [i32; 2],
    pub quest: Option<Pack>,
    /// The opponent in Quest.
    pub rival: Option<Rival>,
}
impl Fight {
    pub fn load(root: &Path) -> Result<Self> {
        Self::matchup(root, DEFAULT_MATCH)
    }
    pub fn matchup(root: &Path, picks: [Pick; 2]) -> Result<Self> {
        Self::cast(root, picks, &[])
    }
    fn cast(root: &Path, picks: [Pick; 2], old: &[Fighter]) -> Result<Self> {
        let (players, reactions) = Self::fighters(root, &picks, old)?;
        let players = <[Fighter; 2]>::try_from(players).ok().context("Two fighters")?;
        Ok(Self { reactions, ..Self::new(players) })
    }
    /// A new fight, with those of this one that go on: loading a fighter takes longer than a tick.
    pub fn after(&mut self, root: &Path, picks: [Pick; 2]) -> Result<Self> {
        if self.players.each_ref().map(|p| p.pick) != picks {
            return Self::cast(root, picks, &self.players);
        }
        let players = [0, 1].map(|i| self.players[i].again(i, self.players[i].library.clone()));
        Ok(Self { reactions: self.reactions.take(), ..Self::new(players) })
    }
    /// All who fight each other, each with the clips the others call. Who is among the `old` in the same place is not
    /// read again.
    pub fn fighters(root: &Path, picks: &[Pick], old: &[Fighter]) -> Result<(Vec<Fighter>, Option<Reactions>)> {
        let entries = catalog(root)?;
        let tables = kumite_fs::read(&root.join("parts/actions.bin"))?;
        let shared_dir = kumite_fs::read(&root.join("parts/0004_001.bin"))?;
        let shared_tracks = kumite_fs::read(&root.join("parts/0004_002.bin"))?;
        let shared = Moves::read(&shared_dir, &shared_tracks, &tables)?;
        let path = root.join(sound::FILE);
        let sounds = if kumite_fs::exists(&path) { kumite_fs::read(&path)? } else { Vec::new() };
        let sounds = Tables::read(&sounds).ok();
        let bodies = Bodies::read(&kumite_fs::read(&root.join(bodies::FILE))?)?;
        let disc = Disc { sounds: sounds.as_ref(), bodies: &bodies };
        let wits = kumite_fs::read(&root.join(cpu::FILE))?;
        let wits = cpu::Tables::read(&wits)?;
        let fighter = |i: usize| -> Result<Fighter> {
            let pick = picks[i];
            if let Some(old) = old.get(i).filter(|old| old.pick == pick) {
                return Ok(old.again(i, old.library.alone().into()));
            }
            let entry = entries.get(pick.slot).context("Invalid fighter slot")?;
            let model = entry.models[usize::from(pick.alternate)];
            let stats = Stats::read(&kumite_fs::read(&root.join(roster::stats_file(model)))?, &kumite_fs::read(&root.join(format!("parts/{model:04}_000.bin")))?)?;
            // Two of them have spheres that are not those of their build (0x800517f0).
            let body = match roster::disc_id(pick.slot) {
                188 => 5,
                127 => 0,
                _ => stats.body,
            };
            let shape = Shape::read(root, model, &bodies, body, pick.slot >= QUEST_START)?;
            let mut library = Library::load(root, entry.bank, &tables, &shared, &shape.dimensions, disc).with_context(|| entry.name.clone())?;
            library.brain = Some(Brain::read(&wits, pick.slot)?);
            library.frame = bodies.frame(roster::disc_id(pick.slot));
            let mut f = Fighter::new(library.into(), shape.into(), i % 2, pick);
            f.name = entry.name.clone();
            f.model = model;
            f.stats = stats;
            Ok(f)
        };
        let mut players = (0..picks.len()).map(fighter).collect::<Result<Vec<_>>>()?;
        let pairs = (0..picks.len()).flat_map(|i| (0..picks.len()).filter(move |&j| j != i).map(move |j| (i, j)));
        // Whoever is held plays a clip of the one who holds, with a body of its own.
        for (i, j) in pairs.clone() {
            let clips = &players[i].library.clips;
            let mates = clips.values().filter_map(|m| m.pair).map(|p| p.mate).filter(|id| clips.contains_key(id));
            let thrown = clips.values().filter(|m| m.flags & timing::THROWN != 0).flat_map(|m| m.moments.clips());
            let foreign = pair::FOREIGN.iter().filter_map(|entry| players[i].library.wrestling.get(entry).copied()).filter(|id| clips.contains_key(id));
            let mates = mates.chain(foreign).chain(thrown).chain(clips.values().flat_map(|m| m.counter.others())).filter(|id| !players[j].library.clips.contains_key(id));
            let mates = mates.collect::<std::collections::BTreeSet<_>>();
            let shape = players[j].shape.clone();
            let bank = entries[picks[i].slot].bank;
            let mates = Library::some(root, bank, &tables, &shared, &shape.dimensions, disc, &mates)?;
            std::sync::Arc::get_mut(&mut players[j].library).context("clips already shared")?.invite(mates);
        }
        let path = root.join(reaction::FILE);
        let table = (tables.len() == ok_tobal2_converter::action::TABLE_SIZE && kumite_fs::exists(&path)).then(|| Reactions::read(&kumite_fs::read(&path)?)).transpose()?;
        // Only decode the responses the other fighters can actually call.
        for (i, j) in pairs {
            let Some(table) = &table else { break };
            let rows = players[i]
                .library
                .clips
                .values()
                .filter(|m| m.damage > 0)
                .flat_map(|m| m.impact.rows.into_iter().chain([m.impact.juggle.row, m.impact.trips.0]))
                .chain(SPELL.rows)
                .chain(HURLED.rows)
                .chain([SPELL.juggle.row])
                .collect::<std::collections::BTreeSet<_>>();
            let own = players[i].library.clips.values().flat_map(|m| &m.force.answers).map(|a| a.id).collect::<Vec<_>>();
            let shape = players[j].shape.clone();
            let library = std::sync::Arc::get_mut(&mut players[j].library).context("reaction table already shared")?;
            for id in rows
                .into_iter()
                .flat_map(|row| [false, true].into_iter().flat_map(move |low| (0..4).flat_map(move |quadrant| [table.action(row, low, quadrant), table.guard(row, low, quadrant)]).flatten()))
                .chain(own)
            {
                if !library.clips.contains_key(&id) {
                    library.invite([(id, Motion::read(&shared, id, &shape.dimensions, disc)?)]);
                }
            }
        }
        for p in &mut players {
            let shape = p.shape.clone();
            let library = std::sync::Arc::get_mut(&mut p.library).context("clips already shared")?;
            let ways = library.clips.values().flat_map(|c| c.tumbles.clips()).filter(|id| !library.clips.contains_key(id) && shared.ids().contains(id));
            for id in ways.collect::<std::collections::BTreeSet<_>>() {
                library.invite([(id, Motion::read(&shared, id, &shape.dimensions, disc)?)]);
            }
        }
        for p in &mut players {
            std::sync::Arc::get_mut(&mut p.library).context("clips already shared")?.settle();
        }
        Ok((players, table))
    }
    fn new(players: [Fighter; 2]) -> Self {
        Self {
            players,
            eye: Default::default(),
            missiles: Missiles::new(2),
            ticks: 0,
            limit: 60 * SECOND,
            sudden: false,
            training: false,
            wins: [0; 2],
            sets: 2,
            capture_hp: None,
            reactions: None,
            pair: None,
            ended: 0,
            winner: None,
            bursts: vec![],
            jolt: Default::default(),
            ring_out: false,
            hits: [0, 0],
            damage: [0, 0],
            quest: None,
            rival: None,
        }
    }
    /// How far below the ring the ground of the stage is.
    pub fn stage(&mut self, depth: Option<i32>) {
        let below = depth.map_or(BELOW, |d| (d as f32 * STAGE).min(BELOW));
        self.players.iter_mut().for_each(|p| p.below = below);
    }
    pub fn timed_out(&self) -> bool {
        self.limit != 0 && self.ticks >= self.limit
    }
    /// How the round ended, in the original's words.
    pub fn verdict(&self) -> &'static str {
        match self.winner {
            _ if self.ring_out => "RING OUT",
            None => "DRAW",
            Some(_) if self.timed_out() => "TIME OVER",
            Some(i) if self.players[i].hp >= HEALTH => "PERFECT",
            Some(_) => "K.O.",
        }
    }
    /// What the hero of a Quest does with the thing in the hand, before a tick and after it.
    pub fn handle(&mut self, pack: &Pack, pad: &mut Pad) {
        let free = self.missiles.free(0);
        self.players[0].handle(self.quest.as_ref().unwrap_or(pack), pad, free);
    }
    pub fn finish(&mut self, pack: &mut Pack) -> bool {
        let hero = &mut self.players[0];
        let mut hp = hero.hp.max(0) as u16;
        let deed = hero.finish(self.quest.as_mut().unwrap_or(pack), &mut hp);
        hero.hp = hp.into();
        if deed == Some(Deed::Light) {
            let at = hero.target(0);
            self.bursts.push(Burst::new(burst::Kind::Blast, at, self.ticks));
        }
        if let Some(own) = &self.quest {
            pack.held = own.held;
        }
        deed.is_some()
    }
    /// Both are seen by a camera with this heading from now on.
    pub fn look(&mut self, heading: i32) {
        self.players.iter_mut().for_each(|p| p.camera = heading);
    }
    pub fn step(&mut self, pads: [Pad; 2]) {
        self.go_on(pads);
        if self.quest.is_none() {
            let middles = self.players.each_ref().map(|p| rig::skeleton(p, &p.shape.dimensions)[1].translation.into());
            self.eye.follow(self.players.each_ref().map(|p| p.pos), middles);
            self.look(self.eye.yaw());
        }
    }
    fn go_on(&mut self, mut pads: [Pad; 2]) {
        Burst::go_on(&mut self.bursts);
        self.players.iter_mut().for_each(Fighter::drain);
        self.jolt.go_on(self.players.iter().any(|p| p.hp <= 0 && p.heard.iter().any(|h| h.noise == Noise::Jolt)));
        self.bursts.extend(self.players.iter_mut().flat_map(|p| p.dust(self.ticks)));
        if self.ended > 0 {
            self.ended = self.ended.saturating_add(1);
            self.missiles.settle();
            let pos = self.players.each_ref().map(|p| p.pos);
            for (i, p) in self.players.iter_mut().enumerate() {
                // (the hero of a Quest has something else to do)
                p.advance(if self.quest.is_some() && self.winner == Some(i) { pads[i] } else { Pad::default() }, pos[1 - i]);
                p.measure();
            }
            let [a, b] = &mut self.players;
            Fighter::part(a, b);
            return;
        }
        if self.sudden {
            self.players.iter_mut().for_each(|p| p.hyper = self.ticks < SECOND);
        }
        self.ticks += 1;
        if self.players[0].pos.distance(self.players[1].pos) < NEAR {
            self.players[0].free = None;
        }
        if let Some(stats) = &mut self.quest {
            let hero = &mut self.players[0];
            let mut hp = hero.hp as u16;
            stats.clock(&mut hp, false, true);
            hero.hp = hp.into();
            hero.hyper = stats.status.hyper > 0;
            hero.grow(stats.status.bulk());
            if stats.status.out > 0 {
                pads[0] = Pad::default();
            }
        }
        if let Some(foe) = &mut self.rival {
            let b = &mut self.players[1];
            foe.affect(b);
            if foe.status().out > 0 {
                pads[1] = Pad::default();
            }
        }
        // Sample both sides before either player advances. A counter can
        // land on the very tick that would otherwise start active frames.
        let startup = self.players.each_ref().map(|p| p.state == State::Strike && p.pose.phase == Phase::Startup);
        let pos = self.players.each_ref().map(|p| p.pos);
        let grabs = [0, 1].map(|i| self.players[i].wrestles(&self.players[1 - i]));
        for i in 0..2 {
            self.players[i].grabs = grabs[i];
            let [a, b] = &mut self.players;
            if i == 0 {
                a.eyes(b)
            } else {
                b.eyes(a)
            }
            self.players[i].advance(pads[i], pos[1 - i]);
        }
        for i in 0..2 {
            if let Some(id) = self.players[i].prey.filter(|_| std::mem::take(&mut self.players[i].pounces) && self.pair.is_none()) {
                self.seize(i, id);
            }
        }
        self.wrestle(pads);
        let [a, b] = &mut self.players;
        a.watch(b);
        b.watch(a);
        self.players.iter_mut().for_each(Fighter::measure);
        if self.pair.is_none() {
            let [a, b] = &mut self.players;
            Fighter::part(a, b);
        }
        let mut contacts = [self.players[0].hit(&self.players[1]), self.players[1].hit(&self.players[0])];
        if contacts.iter().all(Option::is_some)
            && let Some(i) = first(self.players.each_ref())
        {
            contacts[1 - i] = None;
        }
        for i in 0..2 {
            if contacts[i].is_some() && self.meet(|c| c.parry(i)) {
                contacts = [None; 2];
            }
        }
        let mut melee = contacts.map(|h| h.is_some());
        let mut thrown = false;
        self.missiles.settle();
        for i in 0..2 {
            self.missiles.release(i, &mut self.players[i]);
            if let Some(pack) = self.quest.as_ref().filter(|_| i == 0) {
                self.missiles.blend(i, pack);
            }
            let foe = &self.players[1 - i];
            let Some(strike) = self.missiles.fly(i, foe, self.rival.as_ref()) else { continue };
            if let Some(id) = strike.potion() {
                self.bursts.push(Burst::new(burst::Kind::Guard, strike.touch.point, self.ticks));
                if let Some(rival) = &mut self.rival {
                    rival.drink(id, &mut self.players[1].hp);
                }
                self.quest.iter_mut().for_each(|q| q.learned(id));
                continue;
            }
            if let (Some(gem), Some(rival)) = (strike.gem(), &mut self.rival) {
                self.bursts.push(Burst::new(burst::Kind::Guard, strike.touch.point, self.ticks));
                rival.wear(gem, &mut self.players[1].hp);
                continue;
            }
            if strike.catches() {
                self.capture_hp = Some(foe.hp);
            }
            if strike.thing.is_some_and(|t| t.blast) {
                self.bursts.push(Burst::new(burst::Kind::Blast, strike.touch.point, self.ticks));
                self.players[i].say(Noise::Effect(BLAST));
            }
            thrown |= strike.thing.is_some();
            melee[i] = false;
            contacts[i] = Some(strike.touch);
        }
        if let (Some(stats), Some(touch)) = (&self.quest, &mut contacts[0]) {
            touch.guarded &= stats.status.unblocked == 0;
        }
        if let (Some(foe), Some(touch)) = (&self.rival, &mut contacts[1]) {
            touch.guarded &= foe.status().unblocked == 0;
        }
        let quiet = contacts.iter().all(Option::is_none);
        // Resolve outgoing links before applying reactions. This also
        // keeps a simultaneous counter from depending on player order.
        let blows: [_; 2] = std::array::from_fn(|i| {
            let touch = contacts[i]?;
            let (a, b) = (&self.players[i], &self.players[1 - i]);
            Some((touch.point, a.blow(b, touch, melee[i], startup[1 - i], self.reactions.as_ref())))
        });
        for (i, blow) in blows.iter().enumerate() {
            if let Some((_, b)) = blow
                && melee[i]
            {
                self.players[i].connect(b.guarded);
            }
        }
        for (i, blow) in blows.into_iter().enumerate() {
            let Some((point, mut b)) = blow else { continue };
            if let Some(stats) = self.quest.as_mut() {
                let duel = Duel { foe: self.rival.as_ref(), offensive: i == 0, guard: b.guarded, life: self.players[1 - i].hp };
                if !(thrown && i == 0) {
                    let part = limb(&self.players[i], point);
                    b.damage = duel.damage(stats, part, b.damage);
                    duel.learn(stats, part, self.players[1 - i].harm(&b).1);
                }
            }
            let harm = self.players[1 - i].harm(&b).1;
            if melee[i] && !b.guarded && self.meet(|c| c.turn(i, harm)) {
                self.damage[i] = harm;
                self.players[1 - i].say(Noise::Contact { kind: b.kind, damage: harm, guarded: false });
                break;
            }
            self.bursts.push(b.burst(point, self.ticks));
            let damage = self.players[1 - i].take(&b);
            if b.chained && self.players[1 - i].dazed() {
                // (that ends them, and what waits does not follow)
                (self.players[i].chain, self.players[i].queued) = (false, None);
            }
            if i == 0 && self.capture_hp.is_some() {
                self.players[1].hp = 0;
            }
            if !b.guarded {
                self.damage[i] = damage;
                self.hits[i] = self.hits[i].saturating_add(1);
            }
        }
        if self.pair.is_none() && quiet {
            self.catch();
        }
        for p in &mut self.players {
            if self.training {
                p.hp = HEALTH;
                p.pos = p.pos.clamp(Vec2::splat(-EDGE), Vec2::splat(EDGE));
            }
        }
        if self.players[0].hp == 0
            && let Some(stats) = &mut self.quest
            && stats.revive()
        {
            self.players[0].hp = stats.max_hp.into();
        }
        if let Some(rival) = self.rival.as_mut().filter(|_| self.capture_hp.is_none()) {
            rival.revive(&mut self.players[1].hp);
        }
        // (a throw is played to its end)
        if self.pair.is_some() {
            return;
        }
        let outside = self.players.each_ref().map(|p| p.beyond(OUT));
        self.ring_out = outside.contains(&true);
        if self.ring_out || self.players.iter().any(|p| p.hp == 0) || self.timed_out() {
            let hp = self.players.each_ref().map(|p| p.hp);
            self.ended = 1;
            self.winner = if self.ring_out { (outside[0] != outside[1]).then_some(usize::from(outside[0])) } else { (hp[0] != hp[1]).then_some(usize::from(hp[1] > hp[0])) };
            for (p, fell) in self.players.iter_mut().zip(outside) {
                if fell {
                    let outward = p.pos.dot(p.face) > 0.;
                    p.begin(if outward { 265 } else { 264 }, State::Falling);
                } else if p.hp == 0 {
                    // (a blow has thrown it down already)
                    if p.state != State::Down {
                        p.begin(4, State::Down)
                    }
                } else {
                    p.begin(p.library.idle, State::Idle)
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_script_names_what_does_not_push() {
        assert_eq!(thin(&[0x89, 3, 1, 0, 1, 0, 20, 0]), Some((1, 20, 0xff0)));
        assert_eq!(thin(&[0xa0, 0, 1, 0, 1, 0, 17, 0, 0xf0, 0xf0, 0x0f, 0]), Some((1, 17, 0xf_f0f0)));
        assert_eq!([&[0x89, 12, 1, 0, 1, 0, 20, 0][..], &[0xa0, 0, 1, 0, 1, 0, 17, 0], &[0x88, 3]].map(thin), [None; 3]);
    }
    #[test]
    #[ignore = "requires OK_TOBAL2_EXPORT"]
    fn sparks_fly_where_a_body_meets_the_floor() -> Result<()> {
        kumite_sdk::set_handler(|_| Some(vec![]));
        let root = std::path::PathBuf::from(std::env::var_os("OK_TOBAL2_EXPORT").context("disc")?);
        let hom = catalog(&root)?.iter().position(|c| c.name == "HOM").context("no Hom")?;
        let mut f = Fight::matchup(&root, [hom, 0].map(Pick::first))?;
        f.training = true;
        (f.players[0].pos, f.players[1].pos) = (Vec2::new(-3000., 0.), Vec2::new(3000., 0.));
        // (he throws himself down, and his chest is on the floor in frame 25)
        f.players[0].begin(2625, State::Strike);
        let mut at = vec![];
        for tick in 1..40 {
            f.step([Pad::default(); 2]);
            let b = f.bursts.iter().find(|b| b.kind == burst::Kind::Hit).and_then(|b| b.sparks().next());
            at.extend(b.map(|spark| (tick, spark.at)));
        }
        let (tick, first) = *at.first().context("no sparks")?;
        assert!((24..=26).contains(&tick) && first.y < 400., "{tick} {first}");
        assert!((first.x - f.players[0].pos.x).abs() < 900.);
        Ok(())
    }
    #[test]
    #[ignore = "requires OK_TOBAL2_EXPORT"]
    fn the_pad_reaches_the_moves_that_follow() -> Result<()> {
        kumite_sdk::set_handler(|_| Some(vec![]));
        let root = std::path::PathBuf::from(std::env::var_os("OK_TOBAL2_EXPORT").context("disc")?);
        // For each kind of link: how many there are, and how many follow.
        let mut found = BTreeMap::<&str, [usize; 2]>::new();
        for slot in 0..STARTERS.len() {
            let fight = Fight::matchup(&root, [Pick::first(slot), Pick::first(1)])?;
            let library = fight.players[0].library.clone();
            for (&id, m) in library.clips.iter().filter(|(_, m)| m.flags & 0x201 == 0x201 && !m.grab && m.pair.is_none()) {
                for (link, target) in m.links.targets() {
                    let Some(from) = (1..m.frames.len()).find(|&i| m.links.open(link, i as u8).is_some()) else { continue };
                    let way = |d: u8| Pad { right: d == 0, left: d == 1, up: d == 2, down: d == 3, ..Pad::default() };
                    let button = |i: u8| combo::ATTACKS[usize::from(i)];
                    // (what is held for how many ticks before, and then in the frame)
                    let (kind, before, pad) = match link {
                        0..=2 => ("button", vec![], Pad { buttons: button(link), ..Pad::default() }),
                        31..=42 => ("way", vec![], Pad { buttons: button((link - 31) % 3), ..way((link - 31) / 3) }),
                        43..=54 => ("twice", vec![way((link - 43) / 3), Pad::default()], Pad { buttons: button((link - 43) % 3), ..way((link - 43) / 3) }),
                        61..=63 => ("timed", vec![], Pad { buttons: button(link - 61), ..Pad::default() }),
                        64..=69 => ("timed way", vec![], Pad { buttons: button((link - 64) % 3), ..way((link - 64) / 3) }),
                        _ => continue,
                    };
                    if from <= before.len() || !library.clips.contains_key(&target) {
                        continue;
                    }
                    let mut f = Fight { training: true, ..Fight::new(fight.players.clone()) };
                    let [a, b] = &mut f.players;
                    (a.pos, b.pos) = (Vec2::new(-2500., 0.), Vec2::new(2500., 0.));
                    (a.face, a.aim) = (Vec2::X, Vec2::X);
                    a.begin(id, State::Strike);
                    a.frame = from - before.len();
                    a.pose = m.frames[a.frame - 1];
                    for pad in before.into_iter().chain([pad]) {
                        f.step([pad, Pad::default()]);
                    }
                    let count = found.entry(kind).or_default();
                    count[0] += 1;
                    count[1] += usize::from(f.players[0].id == target);
                }
            }
        }
        // (a few give way to a link that comes first)
        assert!(found.values().all(|[all, right]| right * 10 + 10 >= all * 9 + 5), "{found:?}");
        assert!(found["timed"][0] > 60 && found["way"][0] > 20, "{found:?}");
        Ok(())
    }
    #[test]
    #[ignore = "requires OK_TOBAL2_EXPORT"]
    fn a_press_just_in_time_trails_sparks() -> Result<()> {
        kumite_sdk::set_handler(|_| Some(vec![]));
        let root = std::path::PathBuf::from(std::env::var_os("OK_TOBAL2_EXPORT").context("disc")?);
        let fight = Fight::matchup(&root, [Pick::first(0), Pick::first(1)])?;
        let play = |held: usize| {
            let mut f = Fight { training: true, ..Fight::new(fight.players.clone()) };
            (f.players[0].pos, f.players[1].pos) = (Vec2::new(-2500., 0.), Vec2::new(2500., 0.));
            f.players[0].begin(1037, State::Strike);
            f.players[0].frame = 31 - held;
            for _ in 0..=held {
                f.step([Pad { buttons: 1, ..Pad::default() }, Pad::default()]);
            }
            let next = f.players[0].id;
            let trails = (0..100).filter(|_| {
                f.step([Pad::default(); 2]);
                f.bursts.iter().any(|b| b.kind == burst::Kind::Trail)
            });
            (next, trails.count())
        };
        let (next, trails) = play(0);
        assert_eq!(next, 1082);
        // (40 ticks, and what is left of the last one)
        assert!((60..=72).contains(&trails), "{trails}");
        // Too early a press leads to the plain move, and nothing shows.
        assert_eq!(play(20), (1160, 0));
        Ok(())
    }
    #[test]
    #[ignore = "requires OK_TOBAL2_EXPORT"]
    fn a_move_says_whether_its_fighter_is_low() -> Result<()> {
        kumite_sdk::set_handler(|_| Some(vec![]));
        let root = std::path::PathBuf::from(std::env::var_os("OK_TOBAL2_EXPORT").context("disc")?);
        // Chuji's moves from a crouch, and Fei's (slot 4) that ducks on its first frames only.
        let fight = Fight::matchup(&root, [Pick::first(0), Pick::first(4)])?;
        let table = fight.reactions.as_ref().context("no reactions")?;
        let [chuji, fei] = &fight.players;
        let struck = |who: &Fighter, id: u16, frame: usize, crouched: bool| {
            let [mut a, mut b] = [who.clone(), chuji.clone()];
            (a.pos, a.face, b.pos, b.face) = (Vec2::ZERO, Vec2::X, Vec2::new(500., 0.), Vec2::NEG_X);
            a.begin(id, State::Strike);
            (a.frame, a.low) = (frame, crouched);
            b.begin(1027, State::Strike);
            let touch = Touch { damage: 10, point: Vec3::ZERO, guarded: false, part: 0, thrown: false, spheres: 1 };
            (a.stoops(), b.blow(&a, touch, true, false, Some(table)).reaction)
        };
        let [stands, stoops] = [struck(chuji, 58, 1, false), struck(chuji, 61, 1, false)];
        assert!(!stands.0 && stoops.0 && stands.1 != stoops.1, "{stands:?} {stoops:?}");
        // How the move began does not matter.
        for crouched in [false, true] {
            assert_eq!(struck(chuji, 1027, 5, crouched), stands);
            assert_eq!(struck(chuji, 1037, 5, crouched), stoops);
            assert_eq!([1, 17, 18].map(|frame| struck(fei, 3654, frame, crouched).0), [true, true, false]);
        }
        Ok(())
    }
    #[test]
    #[ignore = "requires OK_TOBAL2_EXPORT"]
    fn a_body_that_turns_around_is_hit_where_it_looks() -> Result<()> {
        kumite_sdk::set_handler(|_| Some(vec![]));
        let root = std::path::PathBuf::from(std::env::var_os("OK_TOBAL2_EXPORT").context("disc")?);
        let fight = Fight::matchup(&root, [Pick::first(0); 2])?;
        for id in [1030, 1036] {
            let mut a = fight.players[0].clone();
            (a.pos, a.face, a.aim) = (Vec2::ZERO, Vec2::X, Vec2::X);
            a.begin(id, State::Strike);
            let looks = [1, 5, 9, 40].map(|frame| {
                a.frame = frame;
                a.chest().angle_to(a.face).to_degrees().abs().round() as i32
            });
            // It has turned its back at once, but its body comes around in nine frames.
            assert!(a.face.dot(Vec2::NEG_X) > 0.999);
            assert_eq!(looks, [175, 102, 6, 0]);
        }
        Ok(())
    }
    #[test]
    #[ignore = "requires OK_TOBAL2_EXPORT"]
    fn a_clean_blow_to_the_head_shows() -> Result<()> {
        let root = std::path::PathBuf::from(std::env::var_os("OK_TOBAL2_EXPORT").context("disc")?);
        let [mut a, b] = Fight::matchup(&root, [Pick::first(0); 2])?.players;
        a.begin(1027, State::Strike);
        let kind = |spheres: u32, guarded: bool| {
            let touch = Touch { damage: 10, point: Vec3::ZERO, guarded, part: 0, thrown: false, spheres };
            a.blow(&b, touch, true, false, None).burst(Vec3::ZERO, 1).kind
        };
        // The head alone, with an arm in front of it, the chest, and a guard.
        assert_eq!([kind(1, false), kind(1 | 1 << 19, false), kind(4, false), kind(1, true)], [burst::Kind::Clean, burst::Kind::Hit, burst::Kind::Hit, burst::Kind::Guard]);
        Ok(())
    }
    #[test]
    #[ignore = "requires OK_TOBAL2_EXPORT"]
    fn the_result_of_a_blow_leads_on() -> Result<()> {
        kumite_sdk::set_handler(|_| Some(vec![]));
        let root = std::path::PathBuf::from(std::env::var_os("OK_TOBAL2_EXPORT").context("disc")?);
        let next = |slot: usize, id: u16, guarded: bool| -> Result<u16> {
            let mut f = Fight { training: true, ..Fight::matchup(&root, [Pick::first(slot), Pick::first(0)])? };
            (f.players[0].pos, f.players[1].pos) = (Vec2::new(-2500., 0.), Vec2::new(2500., 0.));
            f.players[0].begin(id, State::Strike);
            f.step([Pad::default(); 2]);
            f.players[0].connect(guarded);
            f.step([Pad::default(); 2]);
            Ok(f.players[0].id)
        };
        // Chuji's 1088 goes on in two ways. Of Hom's 2598 and Epon's 2055 only the guard changes the course.
        assert_eq!([next(0, 1088, true)?, next(0, 1088, false)?], [1089, 1090]);
        assert_eq!([next(3, 2598, true)?, next(3, 2598, false)?], [2599, 2598]);
        assert_eq!([next(1, 2055, true)?, next(1, 2055, false)?], [2056, 2055]);
        Ok(())
    }
    #[test]
    #[ignore = "requires OK_TOBAL2_EXPORT"]
    fn guard_and_a_way_have_moves_of_their_own() -> Result<()> {
        kumite_sdk::set_handler(|_| Some(vec![]));
        let root = std::path::PathBuf::from(std::env::var_os("OK_TOBAL2_EXPORT").context("disc")?);
        let strike = |slot: usize, x: i8, button: u8| -> Result<u16> {
            let mut f = Fight { training: true, ..Fight::matchup(&root, [Pick::first(slot), Pick::first(0)])? };
            let pad = |buttons| Pad { right: x > 0, left: x < 0, buttons, ..Pad::default() };
            for buttons in [8, 8, 8, 8 | button] {
                f.step([pad(buttons), Pad::default()]);
            }
            Ok(f.players[0].id)
        };
        // Chuji: ahead with middle, and back with each of the three.
        assert_eq!([strike(0, 1, 1)?, strike(0, -1, 2)?, strike(0, -1, 1)?, strike(0, -1, 4)?], [1162, 1168, 1167, strike(0, 0, 4)?]);
        assert_eq!([strike(0, 1, 4)?, strike(5, 1, 1)?, strike(5, -1, 1)?], [1179, 4252, 4235]);
        // Gren has none, and grabs.
        assert_eq!(strike(7, 1, 1)?, strike(7, 0, 1)?);
        Ok(())
    }
    #[test]
    #[ignore = "requires OK_TOBAL2_EXPORT"]
    fn doctor_v_dazes_with_strikes_out_of_a_hold() -> Result<()> {
        kumite_sdk::set_handler(|_| Some(vec![]));
        let root = std::path::PathBuf::from(std::env::var_os("OK_TOBAL2_EXPORT").context("disc")?);
        let run = |first: u16, presses: usize| -> Result<(Vec<u16>, bool, u16)> {
            let mut f = Fight { training: true, ..Fight::matchup(&root, [Pick::first(8), Pick::first(0)])? };
            (f.players[0].pos, f.players[1].pos) = (Vec2::new(-400., 0.), Vec2::new(400., 0.));
            f.step([Pad::default(); 2]);
            f.players[0].begin(first, State::Strike);
            f.players[0].chain = true;
            f.players[1].begin(pair::STAGGER.0, State::Hit);
            f.players[1].stun = pair::STAGGER.1;
            let (mut seen, mut dazed, mut fell) = (vec![first], false, 0);
            for _ in 0..150 {
                let press = f.players[0].frame == 8 && seen.len() < presses;
                f.step([Pad { buttons: if press { 2 } else { 0 }, ..Pad::default() }, Pad::default()]);
                if seen.last() != Some(&f.players[0].id) {
                    seen.push(f.players[0].id);
                }
                if f.players[1].dazed() && !std::mem::replace(&mut dazed, true) {
                    fell = f.players[1].id;
                }
            }
            Ok((seen, dazed, fell))
        };
        let (seen, dazed, _) = run(5277, 1)?;
        assert_eq!((&seen[..2], dazed), (&[5277, 703][..], false));
        let (seen, dazed, fell) = run(5280, 3)?;
        assert_eq!((&seen[..3], dazed), (&[5280, 5277, 5278][..], true));
        assert_eq!(fell, 684);
        Ok(())
    }
    #[test]
    #[ignore = "requires OK_TOBAL2_EXPORT"]
    fn no_guard_stops_some_strikes() -> Result<()> {
        kumite_sdk::set_handler(|_| Some(vec![]));
        let root = std::path::PathBuf::from(std::env::var_os("OK_TOBAL2_EXPORT").context("disc")?);
        let mut found = [0; 2];
        for slot in 0..STARTERS.len() {
            let fight = Fight::matchup(&root, [Pick::first(slot), Pick::first(1)])?;
            let strikes = fight.players[0].library.clips.iter().filter(|(_, m)| m.damage > 0 && !m.grab && m.height == 1 && m.flags & 0x200 != 0);
            for (&id, m) in strikes {
                let breaks = m.heeds.breaks(m.startup);
                for gap in [700., 1000., 1300.] {
                    let mut f = Fight { training: true, ..Fight::new(fight.players.clone()) };
                    let [a, b] = &mut f.players;
                    (a.pos, b.pos) = (Vec2::ZERO, Vec2::new(gap, 0.));
                    (a.face, a.aim, b.face, b.aim) = (Vec2::X, Vec2::X, Vec2::NEG_X, Vec2::NEG_X);
                    a.begin(id, State::Strike);
                    for _ in 0..m.frames.len().min(60) {
                        f.step([Pad::default(), Pad { buttons: 8, ..Pad::default() }]);
                        if f.players[0].id != id {
                            break;
                        }
                        if f.hits[0] > 0 {
                            assert!(breaks, "{} {id}", f.players[0].name);
                            found[0] += 1;
                            break;
                        }
                        found[1] += usize::from(f.players[0].connected);
                    }
                }
            }
        }
        assert!(found[0] > 5 && found[1] > 100, "{found:?}");
        Ok(())
    }
    #[test]
    #[ignore = "requires OK_TOBAL2_EXPORT"]
    fn some_strikes_go_after_one_who_steps_aside() -> Result<()> {
        kumite_sdk::set_handler(|_| Some(vec![]));
        let root = std::path::PathBuf::from(std::env::var_os("OK_TOBAL2_EXPORT").context("disc")?);
        let fight = Fight::matchup(&root, [Pick::first(0), Pick::first(1)])?;
        let off = |slot: usize, id: u16| {
            let mut f = Fight { training: true, ..Fight::new([slot, 1 - slot].map(|i| fight.players[i].clone())) };
            let [a, b] = &mut f.players;
            (a.pos, b.pos) = (Vec2::new(-1500., 0.), Vec2::new(1500., 0.));
            (a.face, a.aim) = (Vec2::X, Vec2::X);
            a.begin(id, State::Strike);
            f.step([Pad::default(); 2]);
            f.players[1].pos = f.players[0].pos + Vec2::from_angle(0.7) * 3000.;
            (0..8).for_each(|_| f.step([Pad::default(); 2]));
            let [a, b] = &f.players;
            assert_eq!(a.id, id);
            a.front().angle_to(b.pos - a.pos).to_degrees().abs()
        };
        // (one goes after the opponent, one goes where that one was, and one does not turn at all)
        let all = [off(0, 1171), off(0, 1027), off(1, 2135)];
        assert!(all[0] < 5. && all[1] > 30. && all[2] > 30., "{all:?}");
        Ok(())
    }
    /// Its strike, to change.
    fn own(f: &mut Fighter) -> &mut Motion {
        std::sync::Arc::get_mut(&mut f.library).and_then(|l| l.clips.get_mut(&100)).and_then(std::sync::Arc::get_mut).unwrap()
    }

    #[test]
    fn a_quest_steers_from_behind_the_hero() -> Result<()> {
        let up = Pad { up: true, ..Pad::default() };
        let left = Pad { left: true, ..Pad::default() };
        // Up is ahead of one who looks where the camera does, and to the side of one who looks to the left.
        assert_eq!((toward(up, 0, 0), toward(up, 0, 1024), toward(left, 0, 0), toward(left, 1024, 0)), (Some(0), Some(6), Some(2), Some(4)));
        assert_eq!(toward(Pad::default(), 0, 0), None);
        // In a fight both are read as the camera has them. Who looks to the right goes ahead with the right key.
        assert_eq!([3072, 1024, 0, 2048].map(|own| turned(0, own)), [0, 4, 6, 2]);
        assert_eq!([499, 500, 1024].map(|by| turned(by, 3072)), [0, 1, 2]);
        Ok(())
    }
    #[test]
    #[ignore = "requires OK_TOBAL2_EXPORT"]
    fn a_quest_hero_walks_turns_and_runs() -> Result<()> {
        let root = std::path::PathBuf::from(std::env::var_os("OK_TOBAL2_EXPORT").context("disc")?);
        let mut f = Fight::load(&root)?;
        let hero = &mut f.players[0];
        let go = |hero: &mut Fighter, pad: Pad, ticks: usize, camera: Option<i32>| {
            (0..ticks).fold(Vec2::ZERO, |sum, _| {
                let camera = camera.unwrap_or(eye::heading(hero.face));
                sum + hero.stroll(pad, camera)
            })
        };
        let up = Pad { up: true, ..Pad::default() };
        let left = Pad { left: true, ..Pad::default() };
        hero.face = Vec2::NEG_Y;
        // 20 frames of a stride are 823 units.
        go(hero, up, 40, None);
        let way = go(hero, up, 40, None);
        assert!((-1800.0..-1500.).contains(&way.y) && way.x.abs() < 40., "{way}");
        // To the side the hero turns by 16 in each tick, and by as many back to where the camera looks.
        go(hero, left, 64, None);
        assert_eq!(eye::heading(hero.face), 1024);
        go(hero, up, 32, Some(0));
        assert_eq!(eye::heading(hero.face), 512);
        go(hero, up, 32, Some(0));
        go(hero, Pad::default(), 30, None);
        assert_eq!((hero.state, eye::heading(hero.face)), (State::Idle, 0));
        // Two taps make a dash, which goes on as a run, faster and faster.
        go(hero, up, 4, None);
        go(hero, Pad::default(), 4, None);
        go(hero, up, 60, None);
        let way = go(hero, up, 32, None);
        assert!((-4100.0..-3300.).contains(&way.y), "{way}");
        // In a bend the turn becomes sharper.
        go(hero, Pad { left: true, up: true, ..Pad::default() }, 8, None);
        assert_eq!(eye::heading(hero.face), 36);
        // It runs down without the pad.
        go(hero, Pad::default(), 20, None);
        assert_eq!(hero.state, State::Walk);
        go(hero, Pad::default(), 160, None);
        assert_eq!(hero.state, State::Idle);
        // It strikes there as in a fight, once for each press, and guards while the button is held.
        go(hero, Pad { buttons: 1, ..Pad::default() }, 1, None);
        assert_eq!((hero.state, hero.id), (State::Strike, 1112));
        go(hero, Pad { buttons: 1, ..Pad::default() }, 200, None);
        assert_eq!(hero.state, State::Idle);
        let way = go(hero, Pad { buttons: 8, up: true, ..Pad::default() }, 30, None);
        assert!(hero.state == State::Guard && way.length() < 100., "{way}");
        go(hero, up, 40, None);
        assert_eq!(hero.state, State::Walk);
        Ok(())
    }
    // No disc files are needed to exercise the round state machine in CI.
    pub(super) fn battle() -> Result<Fight> {
        let fighter = |side| -> Result<Fighter> {
            let mut clips = BTreeMap::new();
            let mut points = [Vec3::Y * 1100.; 6];
            points[3] = Vec3::Y * 1500.;
            points[4].z = -770.;
            (points[1].y, points[2].y) = (150., 150.);
            for id in [1, 4, 58, 61, 264, 265, 100].into_iter().chain(STEPS.ids()).chain(STOP) {
                let phase = if id == 100 { Phase::Active } else { Phase::Unphased };
                let pose = Pose { points, angles: [Vec3::ZERO; SLOTS], extra: Extra::default(), lean: 0., phase };
                clips.insert(
                    id,
                    Motion {
                        seam: join::Seam::default(),
                        arc: None,
                        leap: None,
                        impact: Impact { push: [30; 2], last: 30, ..Impact::default() },
                        force: Default::default(),
                        tumbles: Default::default(),
                        rest: Default::default(),
                        cast: None,
                        frames: vec![pose; 4],
                        links: Links::read(&[], 4)?,
                        startup: 0,
                        settles: 0,
                        damage: 12,
                        height: 0,
                        strength: 0,
                        kind: 1,
                        strikes: 0x88000,
                        thin: None,
                        lands: None,
                        noises: vec![(2, Noise::Voice(0))],
                        counter: counter::Counter::default(),
                        moments: Default::default(),
                        heeds: heed::Heeds::default(),
                        grips: vec![],
                        dazes: None,
                        tolls: vec![],
                        quits: None,
                        grab: false,
                        bends: false,
                        held: false,
                        flags: 0,
                        more: 0,
                        pair: None,
                    }
                    .into(),
                );
            }
            let mut f = Fighter::new(
                Library {
                    clips,
                    guests: Vec::new(),
                    idle: 1,
                    ways: [[0; 3]; 2],
                    directional: Directional::default(),
                    attacks: [[[100; 5]; 5]; 2],
                    falls: [[4; 3]; 3],
                    rises: [0; 2],
                    lying: Default::default(),
                    grabs: [[0; 5]; 3],
                    holds: [0; 5],
                    wrestling: BTreeMap::new(),
                    charges: [0; 3],
                    special: None,
                    sway: 0,
                    jumps: hop::Jumps::default(),
                    quits: None,
                    steps: STEPS,
                    wards: ward::WARDS,
                    brain: None,
                    frame: Frame::default(),
                }
                .into(),
                Shape::plain().into(),
                side,
                DEFAULT_MATCH[side],
            );
            f.pos *= 0.45;
            Ok(f)
        };
        Ok(Fight::new([fighter(0)?, fighter(1)?]))
    }

    #[test]
    fn a_single_press_hits_once_and_guard_stops_damage() -> Result<()> {
        let punch = Pad { buttons: 2, ..Default::default() };
        for blocked in [true, false] {
            let mut f = battle()?;
            let guard = Pad { buttons: if blocked { 8 } else { 0 }, ..Default::default() };
            for _ in 0..24 {
                f.step([punch, guard]);
            }
            assert_eq!(f.hits, [u16::from(!blocked), 0]);
            assert_eq!(f.players[1].hp, if blocked { HEALTH } else { HEALTH - 12 });
        }
        Ok(())
    }
    #[test]
    fn counter_damage_is_rounded_down_and_a_landed_hit_advances() -> Result<()> {
        let mut f = battle()?;
        own(&mut f.players[0]).damage = 15;
        f.players[1].begin(100, State::Strike);
        f.players[1].pose.phase = Phase::Startup;
        own(&mut f.players[1]).frames[0].phase = Phase::Startup;
        f.step([Pad { buttons: 2, ..Default::default() }, Pad::default()]);
        assert_eq!(f.players[1].hp, HEALTH - 22);
        f.step([Pad::default(); 2]);
        assert_eq!((f.players[0].frame, f.ticks), (2, 2));
        Ok(())
    }
    #[test]
    #[ignore = "requires OK_TOBAL2_EXPORT"]
    fn a_second_fight_of_the_same_two_is_like_a_new_one() -> Result<()> {
        let root = std::path::PathBuf::from(std::env::var_os("OK_TOBAL2_EXPORT").context("disc")?);
        let picks = [Pick::first(0), Pick::first(40)];
        let run = |mut f: Fight| {
            for tick in 0..400 {
                let pads = [Pad { right: true, buttons: [0, 1, 2, 4][tick / 9 % 4], ..Pad::default() }, f.cpu(1, mind::Foe::usual(3))];
                f.step(pads);
            }
            let state = f.players.each_ref().map(|p| (p.pos.to_array(), p.hp, p.id, p.frame, p.name.clone(), p.model));
            (f, state)
        };
        let (mut f, first) = run(Fight::matchup(&root, picks)?);
        assert!(first.iter().any(|p| p.1 < HEALTH));
        let library = f.players[1].library.clone();
        let again = f.after(&root, picks)?;
        assert!(std::sync::Arc::ptr_eq(&library, &again.players[1].library));
        let (mut f, second) = run(again);
        assert_eq!(first, second);
        // With another opponent only that one is read, and the clips of the last one are gone.
        for (slot, alternate) in [(41, false), (17, false), (2, true)] {
            let picks = [picks[0], Pick { slot, alternate }];
            let (other, new) = (f.after(&root, picks)?, Fight::matchup(&root, picks)?);
            for (a, b) in other.players.iter().zip(&new.players) {
                assert_eq!((a.pick, a.hp, a.model), (b.pick, HEALTH, b.model));
                assert!(a.library.clips.keys().eq(b.library.clips.keys()));
                for (id, clip) in &a.library.clips {
                    assert!(clip.frames.iter().zip(&b.library.clips[id].frames).all(|(a, b)| a.points == b.points && a.angles == b.angles), "{id}");
                }
            }
            let idle = other.players[0].library.idle;
            assert!(std::sync::Arc::ptr_eq(&f.players[0].library.clips[&idle], &other.players[0].library.clips[&idle]));
            let (last, state) = run(other);
            assert_eq!(state, run(new).1);
            f = last;
        }
        Ok(())
    }
    #[test]
    #[ignore = "needs OK_TOBAL2_EXPORT"]
    fn disc_reactions_depend_on_strike_and_angle() -> Result<()> {
        let f = exported()?;
        let table = f.reactions.as_ref().context("refresh your Tobal 2 export")?;
        for (id, reaction) in [(1027, 195), (1112, 126), (1033, 134), (1096, 419), (1031, 36), (1037, 418)] {
            let impact = f.players[0].library.clips[&id].impact;
            assert_eq!(table.action(impact.rows[0], false, impact.quadrant(Vec2::X, Vec2::NEG_X)), Some(reaction));
            assert!(f.players[1].library.clips.contains_key(&reaction));
        }
        Ok(())
    }
    fn touch(damage: i32, guarded: bool) -> Touch {
        Touch { damage, point: Vec3::ZERO, guarded, part: 0, thrown: false, spheres: 0 }
    }
    #[test]
    fn hits_in_a_row_do_less_and_a_blocked_one_holds_the_guard() -> Result<()> {
        let mut p = battle()?.players;
        let [a, b] = &mut p;
        a.begin(100, State::Strike);
        let mut taken = vec![];
        for _ in 0..4 {
            let blow = a.blow(b, touch(40, false), true, false, None);
            taken.push(b.take(&blow));
        }
        // 40 * 3 / 8 + 4 / 4 + 8 ticks.
        assert_eq!((taken, b.taken, b.stun), (vec![40, 34, 28, 20], 4, 24));
        let blow = a.blow(b, touch(40, false), true, true, None);
        assert_eq!((b.take(&blow), b.stun), (30, 22 + 1 + 8 + 10));
        for _ in 0..60 {
            b.advance(Pad::default(), a.pos);
        }
        assert_eq!((b.taken, b.state), (0, State::Idle));
        let guard = Pad { buttons: 8, ..Pad::default() };
        b.advance(guard, a.pos);
        let blow = a.blow(b, touch(40, true), true, false, None);
        assert_eq!((b.take(&blow), b.stun), (0, 20));
        for _ in 0..19 {
            b.advance(Pad { buttons: 2, ..Pad::default() }, a.pos);
            assert_eq!(b.state, State::Guard);
        }
        Ok(())
    }
    #[test]
    fn trades_timeout_and_ring_out_end_once() -> Result<()> {
        let mut f = battle()?;
        for p in &mut f.players {
            p.hp = 10;
        }
        f.step([Pad { buttons: 2, ..Default::default() }; 2]);
        assert_eq!(f.hits, [1, 1]);
        assert_eq!(f.winner, None);
        assert!(f.ended > 0);
        let mut f = battle()?;
        f.ticks = 60 * SECOND - 1;
        f.players[0].hp = 70;
        for _ in 0..3 {
            f.step([Pad::default(); 2]);
        }
        assert_eq!((f.winner, f.ticks, f.ended), (Some(1), 60 * SECOND, 3));
        // The red part of the bar goes on after the round, down to the life.
        assert_eq!(f.players[0].trail, HEALTH - 1);
        for _ in 0..2 * HEALTH {
            f.step([Pad::default(); 2]);
        }
        assert_eq!((f.players[0].trail, f.players[1].trail), (70, HEALTH));
        let mut f = battle()?;
        f.players[1].pos.y = OUT + 1.;
        f.step([Pad::default(); 2]);
        assert!(f.ring_out);
        assert_eq!(f.players[1].hp, HEALTH);
        assert_eq!(f.winner, Some(0));
        for _ in 0..32 {
            f.step([Pad::default(); 2]);
        }
        assert!(f.players[1].target(0).y < 0.);
        assert_eq!(f.players[1].hp, HEALTH);
        assert_eq!(f.winner, Some(0));
        Ok(())
    }
    #[test]
    fn of_two_strikes_the_stronger_or_the_earlier_one_counts() -> Result<()> {
        let both = [Pad { buttons: 2, ..Default::default() }; 2];
        for (damage, late, hits) in [(17, false, [1, 1]), (18, false, [0, 1]), (12, true, [1, 0]), (18, true, [0, 1])] {
            let mut f = battle()?;
            let clip = own(&mut f.players[1]);
            clip.damage = damage;
            if late {
                clip.frames[0].phase = Phase::Startup;
                // (it was on its way already)
                f.players[1].advance(both[1], Vec2::ZERO);
            }
            f.step(both);
            assert_eq!(f.hits, hits, "{damage} {late}");
        }
        Ok(())
    }
    #[test]
    fn one_falls_as_deep_as_the_stage_is() -> Result<()> {
        for (depth, below) in [(Some(1536), 2048.), (Some(10240), BELOW), (None, BELOW)] {
            let mut f = battle()?;
            f.stage(depth);
            f.players[1].pos.y = OUT + 1.;
            for _ in 0..90 {
                f.step([Pad::default(); 2]);
            }
            assert_eq!(f.players[1].target(0).y, 1100. - below);
        }
        Ok(())
    }
    #[test]
    fn controls_follow_a_rotated_camera() -> Result<()> {
        let mut f = battle()?;
        f.players[0].pos = Vec2::X * 1000.;
        f.players[1].pos = Vec2::NEG_X * 1000.;
        f.step([Pad { right: true, ..Pad::default() }, Pad { left: true, ..Pad::default() }]);
        assert_eq!(f.players.each_ref().map(|p| p.id), [8, 8]);
        Ok(())
    }

    pub(super) fn exported() -> Result<Fight> {
        Fight::load(Path::new(&std::env::var_os("OK_TOBAL2_EXPORT").context("set OK_TOBAL2_EXPORT")?))
    }

    #[test]
    #[ignore = "needs OK_TOBAL2_EXPORT"]
    fn local_controls_against_export() -> Result<()> {
        let mut fight = exported()?;
        let neutral = Pad::default();
        let close = [Pad { right: true, ..neutral }, Pad { left: true, ..neutral }];
        for _ in 0..24 {
            fight.step(close);
        }
        let [a, b] = fight.players.each_ref().map(|p| p.pos);
        assert!(a.x > START[0].x && b.x < START[1].x && a.distance(b) >= 512.);
        for side in 0..2 {
            for guard in [false, true] {
                let mut fight = exported()?;
                for _ in 0..22 {
                    fight.step(close);
                }
                let mut input = [neutral; 2];
                input[side].buttons = 2;
                if guard {
                    input[1 - side].buttons = 8;
                }
                fight.step(input);
                input[side] = neutral;
                assert_eq!(fight.players[side].id, [0x403, 0x812][side]);
                let active = [11, 10][side];
                for _ in 1..active - 1 {
                    fight.step(input);
                }
                assert_eq!(fight.hits, [0, 0]);
                fight.step(input);
                assert_eq!(fight.players[side].pose.phase, Phase::Active);
                for _ in 0..20 {
                    fight.step(input);
                }
                assert_eq!(fight.hits[side], u16::from(!guard), "side {side}, guard {guard}");
                assert_eq!(fight.players[1 - side].hp == HEALTH, guard);
            }
        }
        Ok(())
    }

    #[test]
    #[ignore = "needs OK_TOBAL2_EXPORT"]
    fn directional_openers_and_long_steps_match_both_ps1_pads() -> Result<()> {
        let mut f = exported()?;
        let neutral = Pad::default();
        let forward = [Pad { right: true, ..neutral }, Pad { left: true, ..neutral }];
        let back = [forward[1], forward[0]];
        for (dirs, buttons, ids) in [
            ([neutral; 2], 1, [1112, 2200]),
            (forward, 1, [1077, 2072]),
            (forward, 2, [1027, 2077]),
            (forward, 4, [1096, 2131]),
            (back, 1, [1091, 2053]),
            (back, 2, [1103, 2136]),
            (back, 4, [1109, 2057]),
            ([neutral; 2], 10, [1031, 2058]),
            ([neutral; 2], 12, [1037, 2155]),
        ] {
            let mut round = exported()?;
            round.step(dirs.map(|pad| Pad { buttons, ..pad }));
            assert_eq!(round.players.each_ref().map(|p| p.id), ids);
        }
        for _ in 0..20 {
            f.step([forward[0]; 2]);
        }
        assert_eq!(f.players.each_ref().map(|p| p.id), [8, 9]);
        f.step([forward[0]; 2]);
        assert_eq!(f.players.each_ref().map(|p| p.id), [14, 13]);
        Ok(())
    }

    #[test]
    #[ignore = "needs OK_TOBAL2_EXPORT"]
    fn a_grown_fighter_is_twice_as_big_and_grows_for_a_third_of_a_second() -> Result<()> {
        let mut f = exported()?;
        let a = &mut f.players[0];
        let sizes = |a: &Fighter| (a.target(3).y, a.shape.volumes(a).map(|v| v.map(|(p, r)| (p.y, r))));
        let (height, volumes) = sizes(a);
        let ticks = (0..60).take_while(|_| {
            a.grow(2.);
            a.grown < 2.
        });
        assert_eq!(ticks.count(), 20);
        let (tall, big) = sizes(a);
        assert!((tall - height * 2.).abs() < 1.);
        for (v, w) in volumes.iter().zip(&big).filter_map(|(v, w)| v.zip(*w)) {
            assert!((w.0 - v.0 * 2.).abs() < 1. && w.1 == v.1 * 2., "{v:?} {w:?}");
        }
        (0..60).for_each(|_| a.grow(0.5));
        assert_eq!(a.grown, 0.5);
        Ok(())
    }
    #[test]
    #[ignore = "needs OK_TOBAL2_EXPORT"]
    fn hyper_strikes_end_with_their_active_frames() -> Result<()> {
        let mut f = exported()?;
        let id = f.players[0].library.attacks[0][0][0];
        let frames = &f.players[0].library.clips[&id].frames;
        let first = |phase| frames.iter().position(|p| p.phase == phase).unwrap_or(frames.len());
        let (recovery, end) = (first(Phase::Recovery), first(Phase::Complete));
        assert!(recovery + 3 < end);
        let mut takes = |hyper| {
            f.players[1].pos = Vec2::splat(5000.);
            f.players[0].hyper = hyper;
            f.players[0].begin(id, State::Strike);
            (0..200)
                .take_while(|_| {
                    f.step([Pad::default(); 2]);
                    f.players[0].state == State::Strike
                })
                .count()
        };
        let (usual, fast) = (takes(false), takes(true));
        assert_eq!(usual - fast, end - recovery);
        Ok(())
    }
    #[test]
    #[ignore = "needs OK_TOBAL2_EXPORT"]
    fn cpu_can_end_round() -> Result<()> {
        let mut fight = exported()?;
        for _ in 0..3600 {
            let pad = fight.cpu(1, mind::Foe::usual(1));
            fight.step([Pad::default(), pad]);
            if fight.ended > 0 {
                break;
            }
        }
        assert!(fight.hits[1] > 0);
        assert!(fight.players[0].hp == 0 || fight.ring_out);
        assert!(fight.winner == Some(1) || fight.ring_out);
        Ok(())
    }
}

#[cfg(test)]
mod roster_tests {
    use super::*;
    #[test]
    #[ignore = "needs OK_TOBAL2_EXPORT"]
    fn the_first_fighters_stand_and_crouch_on_the_floor() -> Result<()> {
        let path = std::env::var_os("OK_TOBAL2_EXPORT").context("set OK_TOBAL2_EXPORT")?;
        let low = Pad { down: true, buttons: 8, ..Pad::default() };
        for slot in 0..STARTERS.len() {
            let mut f = Fight::matchup(Path::new(&path), [Pick::first(slot); 2])?;
            for _ in 0..20 {
                f.step([Pad::default(), low]);
            }
            assert!(f.players[1].low);
            for p in &f.players {
                let joints = rig::skeleton(p, &p.shape.dimensions);
                for toe in [5, 9] {
                    let height = joints[toe].translation.y;
                    assert!((-50. ..110.).contains(&height), "{} {:?} {height}", p.name, p.state);
                }
            }
        }
        Ok(())
    }
    #[test]
    #[ignore = "needs OK_TOBAL2_EXPORT"]
    fn attacks_go_to_one_beside_or_behind() -> Result<()> {
        let path = std::env::var_os("OK_TOBAL2_EXPORT").context("set OK_TOBAL2_EXPORT")?;
        let mut tried = [[0; 2]; 5];
        for slot in 0..STARTERS.len() {
            let start = Fight::matchup(Path::new(&path), [Pick::first(slot), Pick::first(1)])?;
            for (side, turn) in [0., 90., -90., 150., -150.].into_iter().enumerate() {
                for buttons in [2, 1, 4, 10, 9, 12] {
                    let mut f = Fight { training: false, ..Fight::new(start.players.clone()) };
                    let [a, b] = &mut f.players;
                    (a.pos, b.pos) = (Vec2::new(-400., 0.), Vec2::new(400., 0.));
                    a.face = Vec2::from_angle(f32::to_radians(turn)).rotate(Vec2::X);
                    a.aim = a.face;
                    a.grabs = false;
                    f.step([Pad { buttons, ..Pad::default() }, Pad::default()]);
                    let (id, library) = (f.players[0].id, f.players[0].library.clone());
                    for _ in 0..library.clips[&id].startup + 1 {
                        f.step([Pad::default(); 2]);
                    }
                    (0..12).for_each(|_| f.step([Pad::default(); 2]));
                    let hit = f.hits[0] > 0 || f.pair.is_some();
                    tried[side][usize::from(hit)] += 1;
                }
            }
        }
        // (from the side or behind a few kicks pass the other one by)
        assert!(tried[0][0] == 0 && tried[1..].iter().all(|[_, hits]| *hits >= 45), "{tried:?}");
        let mut f = Fight::matchup(Path::new(&path), DEFAULT_MATCH)?;
        let rows = f.players[0].library.attacks[0];
        assert_eq!((rows[0], f.players[0].library.grabs[0]), ([1027, 1028, 1029, 1030, 1030], [753, 206, 205, 207, 208]));
        let a = &mut f.players[0];
        // One turns to who is on its side at once, and looks there when the move is over.
        a.begin(1028, State::Strike);
        assert!(a.face.angle_to(a.aim).to_degrees().abs() > 89. && a.offset == 0.);
        // Here the clip alone turns.
        a.face = -a.aim;
        a.begin(1032, State::Strike);
        assert!(a.front().dot(a.aim) > 0.999 && a.face.dot(a.aim) < -0.999);
        a.begin(1, State::Idle);
        assert!(a.face.dot(a.aim) > 0.999);
        Ok(())
    }
    #[test]
    #[ignore = "needs OK_TOBAL2_EXPORT"]
    fn every_installed_fighter_can_land_hits_from_either_side() -> Result<()> {
        let path = std::env::var_os("OK_TOBAL2_EXPORT").context("set OK_TOBAL2_EXPORT")?;
        let root = Path::new(&path);
        let entries = catalog(root)?;
        let mut missed = vec![];
        for (slot, entry) in entries.iter().enumerate() {
            let mut hits = [false; 2];
            // (the biggest creatures can shove one who only stands there out of the ring before they hit: then it plays)
            for (side, level, foe) in (0..2).flat_map(|side| (1..=4).map(move |level| (side, level, 0)).chain([(side, 2, 1), (side, 2, 2)])) {
                if hits[side] {
                    continue;
                }
                let mut picks = [Pick::first(foe); 2];
                picks[side] = Pick::first(slot);
                let mut f = Fight::matchup(root, picks)?;
                assert_eq!(f.players[side].name, entry.name);
                for _ in 0..60 * SECOND {
                    let mut input = [Pad::default(); 2];
                    input[side] = f.cpu(side, mind::Foe::usual(level));
                    if level > 1 {
                        input[1 - side] = f.cpu(1 - side, mind::Foe::usual(1));
                    }
                    f.step(input);
                    if f.ended != 0 {
                        break;
                    }
                }
                assert!(f.ticks <= 60 * SECOND);
                if level == 1 && slot < STARTERS.len() {
                    // (a long strike at the edge can carry it out itself)
                    assert!(f.winner == Some(side) || f.ring_out, "{} side {side}", entry.name);
                }
                // (one that lies on the ground when the time is up may get up first)
                assert!(level > 1 || f.ended != 0 || f.ticks >= 60 * SECOND, "{} side {side}", entry.name);
                hits[side] = f.hits[side] > 0;
            }
            if hits != [true; 2] {
                missed.push((&entry.name, hits));
            }
        }
        assert!(missed.is_empty(), "{missed:?}");
        Ok(())
    }
    #[test]
    #[ignore = "requires OK_TOBAL2_EXPORT"]
    fn one_who_just_stood_up_strikes_out_of_the_crouch() -> Result<()> {
        let strike = |wait: usize| -> Result<u16> {
            let mut f = tests::exported()?;
            let a = &mut f.players[0];
            let far = Vec2::X * 5000.;
            (0..20).for_each(|_| a.advance(Pad { down: true, buttons: 8, ..Pad::default() }, far));
            assert!(a.low);
            (0..wait).for_each(|_| a.advance(Pad::default(), far));
            a.advance(Pad { buttons: 1, ..Pad::default() }, far);
            Ok(a.id)
        };
        assert_eq!([0, 5, 6, 7, 20].map(|n| strike(n).unwrap_or(0)), [1082, 1082, 1082, 1112, 1112]);
        Ok(())
    }
    #[test]
    #[ignore = "requires OK_TOBAL2_EXPORT"]
    fn a_blow_without_a_reaction_throws_one_off_its_feet() -> Result<()> {
        let root = std::path::PathBuf::from(std::env::var_os("OK_TOBAL2_EXPORT").context("disc")?);
        for a in 0..10 {
            let f = Fight::matchup(&root, [Pick::first(a), Pick::first(3)])?;
            let table = f.reactions.as_ref().context("reactions")?;
            let strikes = f.players[0].library.clips.values().filter(|m| m.damage > 0).map(|m| m.impact).chain([SPELL]);
            let falls = strikes.flat_map(|m| [0, 1].map(|i| (m.drops[i], m.rows[i]))).filter(|v| v.0).map(|v| v.1).collect::<Vec<_>>();
            assert!(falls.len() > 4, "{a}: {falls:?}");
            for id in falls.iter().flat_map(|&row| [false, true].into_iter().flat_map(move |low| (0..4).map(move |q| (row, low, q)))).filter_map(|(row, low, q)| table.action(row, low, q)) {
                assert!(f.players[1].library.clips[&id].lands.is_some(), "{a}: {id}");
            }
        }
        // Someone struck by a spell flies, lies and gets up.
        let mut f = Fight::matchup(&root, [Pick::first(0), Pick::first(3)])?;
        f.step([Pad::default(); 2]);
        f.step([Pad { buttons: 3, ..Pad::default() }, Pad::default()]);
        let mut seen = Vec::new();
        for _ in 0..300 {
            f.step([Pad::default(); 2]);
            let p = &f.players[1];
            let now = (p.state, p.fallen());
            if p.hp < HEALTH && seen.last() != Some(&now) {
                seen.push(now);
            }
        }
        assert!(seen.starts_with(&[(State::Hit, Some(false)), (State::Hit, Some(true))]), "{seen:?}");
        assert!(matches!(seen[2].0, State::Rise | State::Falling), "{seen:?}");
        Ok(())
    }
    #[test]
    #[ignore = "requires OK_TOBAL2_EXPORT"]
    fn a_body_in_the_air_falls_by_its_weight_until_it_meets_the_ground() -> Result<()> {
        let root = std::path::PathBuf::from(std::env::var_os("OK_TOBAL2_EXPORT").context("disc")?);
        let mut f = Fight::matchup(&root, [Pick::first(0), Pick::first(3)])?;
        let b = &mut f.players[1];
        let falls = b.library.falls.iter().flatten().copied().chain([162, 163, 477]).collect::<Vec<_>>();
        for id in falls {
            let arc = b.library.clips[&id].arc.with_context(|| format!("{id} has no arc"))?;
            let mut fly = |up: f32| {
                b.pose = b.library.clips[&b.library.idle].frames[0];
                b.begin(id, State::Hit);
                (b.up, b.taken, b.stun) = (up, 1, 0);
                let mut heights = vec![];
                while b.frame < arc.lands && heights.len() < 200 {
                    b.advance(Pad::default(), Vec2::ZERO);
                    heights.push(b.pose.points[0].y);
                }
                heights
            };
            let [high, low] = [fly(1.), fly(0.66)];
            // (at full height it lands as the clip does)
            assert!(high.len().abs_diff(arc.lands) < 5, "{id}: {} and {}", high.len(), arc.lands);
            assert!(low.len() < high.len(), "{id}");
            let top = |v: &[f32]| v.iter().copied().fold(0., f32::max);
            assert!(top(&high) > top(&low), "{id}");
            assert!(high.iter().chain(&low).all(|y| *y > -50.), "{id}: {high:?}");
            // The ground takes the last of the health only after many hits.
            for (taken, end) in [(1, (1, State::Hit)), (BEATEN - 1, (1, State::Hit)), (BEATEN, (0, State::Down))] {
                b.pose = b.library.clips[&b.library.idle].frames[0];
                b.begin(id, State::Hit);
                (b.up, b.taken, b.stun, b.hp) = (4., taken, 50, 1);
                for _ in 0..200 {
                    if b.frame < arc.lands && b.hp > 0 {
                        b.advance(Pad::default(), Vec2::ZERO);
                    }
                }
                assert_eq!((b.hp, b.state), end, "{id} after {taken}");
            }
        }
        Ok(())
    }
    #[test]
    #[ignore = "requires OK_TOBAL2_EXPORT"]
    fn a_spell_from_the_middle_leaves_one_in_the_ring() -> Result<()> {
        let root = std::path::PathBuf::from(std::env::var_os("OK_TOBAL2_EXPORT").context("disc")?);
        let mut f = Fight::matchup(&root, [Pick::first(0), Pick::first(3)])?;
        f.step([Pad::default(); 2]);
        f.step([Pad { buttons: 3, ..Pad::default() }, Pad::default()]);
        let from = f.players[1].pos;
        let mut far = 0_f32;
        for _ in 0..200 {
            f.step([Pad::default(); 2]);
            if f.players[1].hp < HEALTH && f.players[1].fallen().is_some() {
                far = far.max(f.players[1].pos.distance(from));
            }
        }
        assert!((800. ..3000.).contains(&far) && !f.ring_out, "{far}");
        Ok(())
    }
    #[test]
    #[ignore = "requires OK_TOBAL2_EXPORT"]
    fn a_strike_goes_after_an_opponent_it_touches() -> Result<()> {
        let root = std::path::PathBuf::from(std::env::var_os("OK_TOBAL2_EXPORT").context("disc")?);
        // How far off a strike is after a few ticks, when the opponent has moved by an angle since it began.
        let off = |degrees: f32, close: bool| -> Result<f32> {
            let mut f = Fight::matchup(&root, [Pick::first(0), Pick::first(3)])?;
            let a = &mut f.players[0];
            let ahead = |a: &Fighter, turn: f32| a.pos + Vec2::from_angle(turn.to_radians()).rotate(a.face) * 700.;
            let to = ahead(a, 0.);
            a.advance(Pad::default(), to);
            a.advance(Pad { buttons: 1, ..Pad::default() }, to);
            assert_eq!(a.state, State::Strike);
            let to = ahead(a, degrees);
            for _ in 0..4 {
                a.close = close;
                a.advance(Pad::default(), to);
            }
            Ok(a.front().angle_to(to - a.pos).to_degrees().abs())
        };
        assert!(off(20., true)? < 4. && off(20., false)? > 15.);
        Ok(())
    }
}
