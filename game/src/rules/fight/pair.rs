//! Holds and throws. Two clips play at once, both from one common place: the one who is held looks back along the
//! pair's front (a root turned by half a circle in every one of its clips), and the other stands where its own says.
use super::timing::THROWS as THROWS_ONE;
use super::{items, Duel, Fight, Fighter, Noise, Phase, Pose, State};
use crate::rules::body;
use glam::{EulerRot, Mat3, Vec2, Vec3};
use ok_pak_common::input::Pad;
use ok_tobal2_converter::bodies::SPHERES;

/// Entries of a fighter's command block: the grab with guard and the middle attack (0x8003a954), and what it becomes by
/// where the other one is caught (0x800504c8: in front, on two sides, from behind).
/// (0x80050578: the last one is for one who crouches in front).
/// The grabs: standing, for one who crouches, and both out of a dash (0x8003a92c).
pub(super) const GRABS: [usize; 3] = [327, 332, 337];
/// The row of [`GRABS`] that has those out of a run, for one who stands and one who crouches.
pub(super) const RUNNING: usize = 2;
pub(super) const HOLDS: [usize; 5] = [339, 340, 341, 342, 343];
/// What one who holds can do in each [`Place`]: a throw, and a high and a low strike (0x800c5a78).
/// The last three are for the two holds that only Mary has: her lock, and what she catches a strike with, in two forms.
const THROWS: [[usize; 3]; 8] = [[393, 394, 395], [382, 422, 423], [383, 424, 425], [384, 426, 427], [491, 492, 493], [430, 0, 0], [509; 3], [510; 3]];
/// Out of the lock with the pad forward, back, up and down, and how it moves the other one (0x8003cec4).
const LOCK: usize = 5;
const LOCKED: [usize; 4] = [431, 432, 434, 433];
const DRAGS: [usize; 4] = [441, 442, 443, 444];
/// To let go of the other one (0x8003e0b4). One who is pulled along is let go from this frame on.
const RELEASES: [usize; 8] = [463, 466, 464, 465, 467, 469, 511, 512];
const LOOSENS: usize = 26;
/// Out of a hold from the front, with the pad forward and back.
const FORWARD: usize = 391;
const BACK: usize = 392;
/// Those from the front.
pub(super) const FRONT: [usize; 3] = [FORWARD, BACK, THROWS[0][0]];
/// Out of a pull forward, back, up and down that went on for two steps. The first has another one with the pad back.
const PULLED: [usize; 4] = [388, 386, 390, 389];
const PULLED_BACK: usize = 387;
/// To pull the other one along (0x8003d230).
const PULLS: [usize; 4] = [437, 438, 439, 440];
/// Away with two taps back.
const PUSH: usize = 429;
/// Two taps forward while the other one gets away: it is held again (0x8003d180).
const AGAIN: usize = 428;
/// What one who is held can do: turn the throw around, a high and a low strike, and get away (0x800c5af8).
const ESCAPES: [[usize; 4]; 8] = [[451, 453, 454, 452], [445, 455, 456, 446], [447, 457, 458, 448], [449, 459, 460, 450], [499, 500, 501, 498], [461, 461, 461, 462], [513; 4], [514; 4]];
/// Those out of a hold that not everyone has. The clips are the one's who holds.
pub(super) const FOREIGN: [usize; 4] = [461, 462, 513, 514];
/// After so many ticks in which it is not moved (0x80037cf4).
const PATIENCE: [u16; 4] = [11, 5, 5, 6];
/// The spheres of a body that can be caught, standing (0x8004d428) and crouching (0x8004d3dc).
const CAUGHT: [u32; 2] = [0x1bc47, 0x1bccf];
/// Who is struck out of a hold staggers so long (0x8003d120).
pub(super) const STAGGER: (u16, u8) = (686, 30);
/// The flags of a clip: it goes on until its end, it holds, and it is held.
const BUSY: u32 = 1;
const HOLDER: u32 = 0x8_0000;
const HELD: u32 = 0x10_0000;
/// It throws, or is thrown. The camera goes around the two if that takes so many frames or more, and stays until none
/// of these flags and marks is left (0x8005e40c).
const THROW: u32 = 0x3000;
const LONG: usize = 128;
const STAYS: [u32; 2] = [0x1000_00f0, 0x440];

/// All entries a clip of a hold may begin with.
pub(super) fn entries() -> impl Iterator<Item = usize> {
    let singles = [FORWARD, BACK, PULLED_BACK, PUSH, AGAIN];
    HOLDS
        .into_iter()
        .chain(singles)
        .chain(PULLED)
        .chain(PULLS)
        .chain(THROWS.into_iter().flatten())
        .chain(ESCAPES.into_iter().flatten())
        .chain(LOCKED.into_iter().chain(DRAGS).chain(RELEASES))
        .chain(super::counter::THROWS.into_iter().flatten())
        .chain(super::pounce::ENTRIES)
}

/// What the script of a paired clip says.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Pair {
    /// The clip of the one who is held.
    pub mate: u16,
    /// The clip after it. Itself, if it goes on.
    pub next: Option<u16>,
    pub damage: i32,
    /// The frame on which a throw hurts.
    pub lands: usize,
    /// Three words of marks its script sets.
    pub marks: [u32; 3],
    /// What one who guards or resists in time does instead (0x8002cfb0), and how one falls who is beaten by it.
    pub instead: Option<u16>,
    pub beaten: Option<u16>,
    /// Where one who is pulled goes, in quarters of a circle.
    pub heading: Option<u8>,
    /// A strike: 0 high, 1 middle, 2 low.
    pub height: Option<u8>,
}
impl Pair {
    pub fn read<'a>(lines: impl Iterator<Item = &'a [u8]>) -> Option<Self> {
        let (mut pair, mut paired) = (Self::default(), false);
        for line in lines {
            let &[op, value, lo, hi, ..] = line else { continue };
            let word = u16::from_le_bytes([lo, hi]);
            // (the others alone do not make a pair)
            paired |= matches!(op, 2 | 5 | 6);
            match op {
                2 => pair.next = (word != u16::MAX).then_some(word),
                4 => pair.height = Some(value),
                5 => (pair.mate, pair.damage) = (word, value.into()),
                6 => pair.lands = word.into(),
                7 if value == 3 => pair.instead = Some(word),
                7 if value == 5 => pair.beaten = Some(word),
                8 => pair.heading = Some((word >> 10 & 3) as u8),
                0x27 | 0x28 if value < 32 => pair.marks[usize::from(op - 0x27)] |= 1 << value,
                0x14 if value < 32 => pair.marks[2] |= 1 << value,
                _ => {}
            }
        }
        paired.then_some(pair)
    }
    /// All clips it can go on with, for one of the two.
    pub fn others(&self) -> impl Iterator<Item = u16> {
        [Some(self.mate), self.next, self.instead, self.beaten].into_iter().flatten()
    }
    /// The row of [`THROWS`] and [`ESCAPES`].
    fn place(&self) -> usize {
        let [first, second, third] = self.marks;
        match () {
            () if first & 0x100 != 0 => 1,
            () if first & 0x400 != 0 => 2,
            () if first & 0x200 != 0 => 3,
            () if third & 0x80 != 0 => 6 + (first >> 30 & 1) as usize,
            () if second & 0x400 != 0 => 4,
            () if second & 0x20_0000 != 0 => LOCK,
            () => 0,
        }
    }
    /// The other one gets away from it (0x80037c1c).
    fn loses(&self) -> bool {
        self.marks[0] & 0x20 != 0
    }
    fn pulls(&self) -> bool {
        self.marks[0] & 4 != 0
    }
}

/// What a command of a script takes from one who is thrown: when, and how much.
pub(super) fn toll(line: &[u8]) -> Option<(usize, i32)> {
    match *line {
        [0xac, n, at, ..] => Some((at.into(), n.into())),
        _ => None,
    }
}

impl Pose {
    /// Take the turn of the root out of the pose. The angle it had.
    pub(super) fn level(&mut self) -> f32 {
        let turn = self.angles[0].y;
        self.lean = self.angles[0].x;
        self.swing(-turn);
        turn
    }
    /// Turn the whole pose about the vertical. It looks the same if the front turns back by as much.
    pub(super) fn swing(&mut self, angle: f32) {
        let back = Mat3::from_rotation_y(angle);
        for v in &mut self.points {
            *v = back * *v;
        }
        // Feet and paws have angles of their own, seen from the same front.
        for i in if self.extra.beast { [0, 15, 16, 17, 18] } else { [0, 3, 5, 17, 18] } {
            let a = self.angles[i];
            let (z, y, x) = (back * Mat3::from_euler(EulerRot::ZYX, a.z, a.y, a.x)).to_euler(EulerRot::ZYX);
            self.angles[i] = Vec3::new(x, y, z);
        }
    }
}

/// Two fighters who hold each other.
#[derive(Clone, Copy)]
pub(super) struct Grip {
    /// Who holds, and who began the clips that play.
    by: usize,
    from: usize,
    /// The place both clips start from, and the front they are seen along.
    origin: Vec2,
    front: Vec2,
    /// What is left of the way to where the clips have them.
    slip: [Vec2; 2],
    /// Ticks in which each of them could do something.
    free: [u16; 2],
    /// Steps of a pull in a row, and which way it goes.
    pulls: u16,
    way: usize,
    hurt: bool,
    /// The hold before a throw, what becomes of the throw, and that both can be done only once.
    pub(super) rest: Option<u16>,
    fake: Fake,
    once: [bool; 2],
}
/// A throw that is taken back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Fake {
    No,
    /// From this frame on.
    Soon(usize),
    Now,
}

#[cfg(test)]
impl Grip {
    /// Who began the clips, who holds, the steps of a pull, and whether it has hurt.
    pub(super) fn now(&self) -> (usize, usize, u16, bool) {
        (self.from, self.by, self.pulls, self.hurt)
    }
}

fn across(front: Vec2, p: Vec3) -> Vec2 {
    front.perp() * p.x - front * p.z
}

impl Fighter {
    pub(super) fn paired(&self) -> Pair {
        self.library.clips[&self.id].pair.unwrap_or_default()
    }
    /// Where its clip starts, from the common place.
    fn root(&self) -> Vec3 {
        self.library.clips[&self.id].frames[0].points[0]
    }
    fn done(&self) -> bool {
        self.frame >= self.library.clips[&self.id].frames.len()
    }
    /// Its clip lets it do something else.
    pub(super) fn loose(&self) -> bool {
        self.library.clips[&self.id].flags & BUSY == 0 || self.spent()
    }
    /// One who is beaten falls.
    fn drop(&mut self) {
        let known = |id: &u16| self.library.clips.get(id).is_some_and(|c| c.flags & BUSY != 0);
        let id = [self.paired().beaten, Some(self.library.falls[0][0])].into_iter().flatten().find(known).unwrap_or(4);
        self.begin(id, State::Down);
    }
    fn can(&self, entry: usize) -> Option<u16> {
        let id = *self.library.wrestling.get(&entry)?;
        self.library.clips.contains_key(&id).then_some(id)
    }
    /// It guards against the strike of the other one just before it lands (0x8002cfb0), or pushes against the way it is
    /// pulled along (0x8002d1a8).
    fn resists(&self, other: &Self, pad: Pad) -> Option<u16> {
        let clip = self.paired();
        let id = clip.instead.filter(|id| self.library.clips.contains_key(id))?;
        let resists = if let Some(heading) = clip.heading {
            (9..=10).contains(&self.frame) && self.history.held() & [2, 8, 1, 4][usize::from(heading)] != 0
        } else {
            let height = other.paired().height?;
            pad.buttons & 8 != 0 && pad.down == (height == 2) && self.frame + 1 == clip.lands
        };
        resists.then_some(id)
    }
    /// In a hold: it is pulled along, and it strikes.
    pub(super) fn plight(&self) -> (bool, bool) {
        let clip = self.paired();
        let held = self.state == State::Paired;
        (held && clip.heading.is_some(), held && clip.height.is_some() && clip.mate != 0)
    }
    /// What one who holds does with its pad now (0x8003cc18).
    fn throws(&self, g: &Grip, pad: Pad) -> Option<u16> {
        let clip = self.paired();
        let (place, way) = (clip.place(), self.history.held());
        let early = clip.pulls() && self.frame < 5;
        if pad.buttons & 8 == 0 || (g.free[g.by] == 0 && !early) {
            return None;
        }
        if self.tap & 1 != 0 {
            let entry = match way {
                1.. if place == LOCK => LOCKED[way.trailing_zeros() as usize],
                _ if place != 0 => THROWS[place][0],
                2 if clip.pulls() && g.pulls >= 2 && g.way == 0 => PULLED_BACK,
                _ if clip.pulls() && g.pulls >= 2 => PULLED[g.way],
                2 => BACK,
                1 => FORWARD,
                _ => THROWS[0][0],
            };
            return self.can(entry);
        }
        for (button, column) in [(2, 1), (4, 2)] {
            if self.tap & button != 0 {
                return self.can(THROWS[place][column]);
            }
        }
        if !matches!(place, 0 | LOCK) || clip.pulls() || way == 0 {
            return None;
        }
        if place == LOCK {
            return self.can(DRAGS[way.trailing_zeros() as usize]);
        }
        if way == 2 && self.history.twice() {
            return self.can(PUSH);
        }
        self.can(PULLS[way.trailing_zeros() as usize])
    }
    /// It catches the other one again, who has just begun to get away.
    fn regains(&self) -> Option<u16> {
        let quick = self.paired().loses() && self.frame < 9 && self.history.held() == 1 && self.history.twice();
        quick.then(|| self.can(AGAIN))?
    }
    /// What one who is held does (0x8003d4b0), as the clip of the other one allows.
    fn escapes(&self, g: &Grip, pad: Pad, holder: &Self) -> Option<u16> {
        let what = if self.tap & 1 != 0 && pad.buttons & 8 != 0 {
            0
        } else if self.tap & 2 != 0 {
            1
        } else if self.tap & 4 != 0 {
            2
        } else if self.history.held() == 2 && self.history.twice() {
            3
        } else {
            return None;
        };
        (g.free[1 - g.by] >= PATIENCE[what]).then(|| self.can(ESCAPES[holder.paired().place()][what]))?
    }
    /// The next frame of a paired clip.
    fn follow(&mut self, origin: Vec2, front: Vec2) {
        let library = self.library.clone();
        let motion = &library.clips[&self.id];
        let now = self.frame.min(motion.frames.len() - 1);
        let mut pose = motion.frames[now];
        self.pos = origin + across(front, pose.points[0]);
        pose.center();
        self.face = Vec2::from_angle(-pose.level()).rotate(front);
        self.aim = self.face;
        self.pose = if self.blend > 0 {
            self.blend -= 1;
            self.source.mix(&pose, 1. - f32::from(self.blend) * 0.25)
        } else {
            pose
        };
        if self.frame != now + 1 {
            self.frame = now + 1;
            for &(_, noise) in motion.noises.iter().filter(|(at, _)| usize::from(*at) == now + 1) {
                self.say(noise);
            }
            let toll: i32 = motion.tolls.iter().filter(|(at, _)| *at == now + 1).map(|t| t.1).sum();
            self.hp = (self.hp - toll).max(0);
        }
    }
    /// From which side a grab catches the other one: the row of [`HOLDS`].
    fn catches(&self, enemy: &Self) -> Option<usize> {
        let clip = &self.library.clips[&self.id];
        // (one for those who crouch catches nobody else, 0x8004d33c)
        let stands = matches!(enemy.state, State::Idle | State::Walk | State::Guard | State::Strike) && enemy.hop.is_none() && enemy.stoops() == clip.low();
        if !clip.grab || self.state != State::Strike || self.connected || self.pose.phase != Phase::Active || !stands {
            return None;
        }
        let body: body::Volumes = std::array::from_fn(|i| enemy.volumes[i].filter(|_| i < SPHERES && CAUGHT[usize::from(enemy.stoops())] >> i & 1 != 0));
        self.strikes().into_iter().find_map(|(from, to, r)| body::meet(from, to, r, &body))?;
        Some(match self.flank(enemy) {
            0 if clip.low() => 4,
            side => side,
        })
    }
}

/// The two of a hold, out of all who fight. The first one is 0 in its [`Grip`].
pub(super) struct Couple<'a> {
    pub players: [&'a mut Fighter; 2],
    pub grip: Option<Grip>,
    /// Who was hurt by whom in this tick: the one who did it, and how much.
    pub done: Option<(usize, i32)>,
}
/// What a hit really does, by who does it.
pub(super) type Scale<'a> = &'a mut dyn FnMut(&[&mut Fighter; 2], usize, i32) -> i32;

impl Fighter {
    /// It has a body that can be held.
    pub(super) fn holdable(&self) -> bool {
        self.library.holds[0] != 0
    }
    /// It has a grab, and the other one a body that can be held.
    pub(super) fn wrestles(&self, other: &Self) -> bool {
        let library = &self.library;
        let mate = library.clips.get(&library.holds[0]).and_then(|m| m.pair).map(|p| p.mate);
        library.clips.contains_key(&library.grabs[0][0]) && other.library.holds[0] != 0 && mate.is_some_and(|id| other.library.clips.contains_key(&id))
    }
}
impl Fight {
    /// A throw is worth another camera.
    pub fn spectacular(&self) -> bool {
        let [a, b] = self.players.each_ref().map(|p| &p.library.clips[&p.id]);
        (a.flags | b.flags) & THROW != 0 && a.frames.len() >= LONG
    }
    /// It keeps that camera.
    pub fn engaged(&self) -> bool {
        self.players.iter().map(|p| &p.library.clips[&p.id]).any(|c| {
            let marks = c.pair.unwrap_or_default().marks;
            c.flags & (THROW | HOLDER) != 0 || marks.iter().zip(STAYS).any(|(m, stays)| m & stays != 0)
        })
    }
    /// The two hold each other.
    pub fn held(&self) -> bool {
        self.pair.is_some()
    }
    pub(super) fn wrestle(&mut self, pads: [Pad; 2]) {
        let Self { players: [a, b], pair, quest, rival, capture_hp, damage, hits, .. } = self;
        let mut couple = Couple { players: [a, b], grip: *pair, done: None };
        couple.wrestle(pads, &mut |players, by, damage| match quest {
            Some(stats) if capture_hp.is_none() => {
                let duel = Duel { foe: rival.as_ref(), offensive: by == 0, guard: false, life: players[1 - by].hp };
                let damage = duel.damage(stats, items::GRAB, damage);
                duel.learn(stats, items::GRAB, damage);
                damage
            }
            _ => damage,
        });
        *pair = couple.grip;
        if let Some((by, n)) = couple.done {
            damage[by] = n;
            hits[by] = hits[by].saturating_add(1);
        }
    }
    /// What the two do that can end in a hold.
    pub(super) fn meet(&mut self, act: impl FnOnce(&mut Couple) -> bool) -> bool {
        let [a, b] = &mut self.players;
        let mut couple = Couple { players: [a, b], grip: None, done: None };
        let done = act(&mut couple);
        if couple.grip.is_some() {
            self.pair = couple.grip;
            self.missiles.flying = vec![None; 2];
        }
        done
    }
    /// This one takes the other with a hold or throw at once.
    pub(super) fn seize(&mut self, by: usize, id: u16) -> bool {
        self.meet(|c| c.seize(by, id))
    }
    /// Does one of them catch the other in this tick?
    pub(super) fn catch(&mut self) {
        // (of two at once, one is first by turns, as 0x8004c8cc has it)
        let first = (self.ticks & 1) as usize;
        self.meet(|c| c.catch(first) || c.catch(1 - first));
    }
}
impl Couple<'_> {
    /// Start a clip of one of them and the one that belongs to it.
    fn play(&mut self, by: usize, id: u16) -> bool {
        let mate = self.players[by].library.clips.get(&id).and_then(|m| m.pair).map(|p| p.mate);
        let Some(mate) = mate.filter(|m| self.players[1 - by].library.clips.contains_key(m)) else { return false };
        for (i, id) in [(by, id), (1 - by, mate)] {
            let p = &mut self.players[i];
            p.begin(id, State::Paired);
            p.slide = Vec2::ZERO;
            p.stun = 0;
        }
        true
    }
    /// [`Self::play`] in the middle of a hold. The one who begins stays where it is, as clips may count from another
    /// place; if it was held and holds now, the front turns with it.
    pub(super) fn go_on(&mut self, g: &mut Grip, by: usize, id: u16) -> bool {
        let was = self.players.each_ref().map(|p| p.pos);
        if !self.play(by, id) {
            return false;
        }
        let p = &self.players[by];
        let clip = &p.library.clips[&id];
        let held = if clip.flags & (HOLDER | HELD) != 0 { clip.flags & HELD != 0 } else { clip.held };
        let holds = if held { 1 - by } else { by };
        if holds != g.by {
            g.front = Vec2::from_angle(p.library.clips[&id].frames[0].angles[0].y).rotate(p.face);
            (g.by, g.pulls) = (holds, 0);
        }
        g.origin = was[by] - across(g.front, p.root());
        g.slip = std::array::from_fn(|i| was[i] - g.origin - across(g.front, self.players[i].root()));
        (g.from, g.hurt, g.free, g.fake) = (by, false, [0; 2], Fake::No);
        true
    }
    /// Does this one catch the other in this tick?
    pub fn catch(&mut self, by: usize) -> bool {
        let Some(side) = self.players[by].catches(self.players[1 - by]) else { return false };
        self.seize(by, self.players[by].library.holds[side])
    }
    /// This one holds or throws the other one from now on.
    pub fn seize(&mut self, by: usize, id: u16) -> bool {
        let was = self.players.each_ref().map(|p| p.pos);
        if !self.play(by, id) {
            return false;
        }
        let front = -self.players[1 - by].face;
        let origin = was[1 - by] - across(front, self.players[1 - by].root());
        let slip = std::array::from_fn(|i| was[i] - origin - across(front, self.players[i].root()));
        self.grip = Some(Grip { by, from: by, origin, front, slip, free: [0; 2], pulls: 0, way: 0, hurt: false, rest: None, fake: Fake::No, once: [false; 2] });
        true
    }
    /// One tick of a hold or a throw.
    pub fn wrestle(&mut self, pads: [Pad; 2], scale: Scale) {
        let Some(mut g) = self.grip else { return };
        let (a, b) = (g.by, 1 - g.by);
        for (n, p) in g.free.iter_mut().zip(&self.players) {
            *n = if p.loose() { n.saturating_add(1) } else { 0 };
        }
        // (the end of a strike or of a guarded one is no hold any more)
        let flags = self.players[a].library.clips[&self.players[a].id].flags;
        let holds = flags & HOLDER != 0 && (flags & BUSY == 0 || self.players[a].paired().pulls());
        let wish = if holds {
            let held = self.players[b].escapes(&g, pads[b], self.players[a]).map(|id| (b, id));
            self.players[a].throws(&g, pads[a]).map(|id| (a, id)).or(held)
        } else {
            self.players[a].regains().map(|id| (a, id))
        };
        if flags & HOLDER != 0 {
            g.rest = self.players[a].paired().next.or(Some(self.players[a].id));
        }
        let lead = (0..2).find_map(|i| {
            let [p, other] = [i, 1 - i].map(|i| &*self.players[i]);
            p.slips(other).or_else(|| p.throws_on(other).filter(|_| !g.once[0])).map(|id| (i, id))
        });
        if let Some((by, _)) = lead {
            g.once[0] |= self.players[by].library.clips[&self.players[by].id].flags & THROWS_ONE != 0;
        }
        let wish = lead.or(wish);
        let thrower = &*self.players[a];
        if flags & THROWS_ONE != 0 && thrower.tap & 8 != 0 && g.fake == Fake::No && !g.once[1] && g.rest.is_some() {
            g.fake = thrower.library.clips[&thrower.id].moments.back(thrower.frame).map_or(Fake::No, Fake::Soon);
        }
        if matches!(g.fake, Fake::Soon(at) if thrower.frame >= at) {
            (g.fake, g.once[1]) = (Fake::Now, true);
        }
        let struck = 1 - g.from;
        if let Some(id) = self.players[struck].resists(self.players[g.from], pads[struck]) {
            if !self.go_on(&mut g, struck, id) {
                return self.part();
            }
        } else if let Some((by, id)) = wish {
            let clip = &self.players[by].library.clips[&id];
            let pulls = clip.pair.is_some_and(|p| p.pulls());
            if clip.pair.is_none_or(|p| p.mate == 0) {
                // (a strike lets the other one go, who does not stand firmly yet)
                return self.strike(by, id);
            }
            let (count, way) = (g.pulls, self.players[by].history.held().trailing_zeros().min(3) as usize);
            if !self.go_on(&mut g, by, id) {
                return self.part();
            }
            if pulls {
                (g.pulls, g.way) = (count + 1, way);
            }
        } else if let (Fake::Now, Some(rest)) = (g.fake, g.rest) {
            // (twice as fast as it went)
            for p in &mut self.players {
                p.frame = p.frame.saturating_sub(3);
            }
            if self.players[a].frame < 2 && !self.go_on(&mut g, a, rest) {
                return self.part();
            }
        } else {
            let p = &*self.players[g.from];
            let clip = p.paired();
            let holder = &*self.players[a];
            let pulls = holder.paired().pulls();
            let slack = if pulls { holder.frame >= LOOSENS } else { g.free[a] > 0 };
            if holds && slack && pads[a].buttons & 8 == 0 {
                let id = holder.can(RELEASES[holder.paired().place()]);
                if !id.is_some_and(|id| self.go_on(&mut g, a, id)) {
                    return self.part();
                }
                self.grip = Some(g);
                return;
            }
            if holds && g.free[a] > 3 && !clip.pulls() {
                g.pulls = 0;
            }
            if p.done() {
                let (id, busy) = (p.id, p.library.clips[&p.id].flags & BUSY != 0);
                if let Some(next) = clip.next.filter(|&n| n != id) {
                    let (mut from, mut next) = (g.from, next);
                    // (one of the two names the other one's clip)
                    let mate = |p: &Fighter, id| p.library.clips.get(&id).and_then(|m| m.pair).is_some_and(|p| p.mate != 0);
                    if !mate(p, next)
                        && let Some(id) = self.players[1 - from].paired().next
                    {
                        (from, next) = (1 - from, id);
                    }
                    if !self.go_on(&mut g, from, next) {
                        return self.part();
                    }
                } else if !busy {
                    for p in &mut self.players {
                        if p.done() {
                            p.frame = 0;
                        }
                    }
                }
            }
            // One who is thrown lies until its clip is over, but one who stands again can go on before.
            let over = |p: &Fighter| p.library.clips[&p.id].flags & BUSY != 0 && (p.done() || p.pose.phase == Phase::Complete);
            if self.players.iter().all(|p| over(p)) && self.players[g.from].paired().next.is_none() {
                self.hurt(&mut g, scale);
                return self.part();
            }
        }
        for (p, slip) in self.players.iter_mut().zip(&mut g.slip) {
            *slip *= 0.75;
            p.follow(g.origin + *slip, g.front);
            p.shout();
        }
        self.players[1 - g.from].tucks();
        let hit = &self.players[1 - g.from];
        if hit.frame >= hit.paired().lands.max(1) && !g.hurt {
            self.hurt(&mut g, scale);
            let (a, b) = (g.from, 1 - g.from);
            if self.players[b].hp == 0 && self.players[b].paired().beaten.is_some() {
                self.grip = None;
                self.players[b].drop();
                // (the other one ends its strike)
                self.players[a].state = State::Strike;
                self.players[a].connected = true;
                return;
            }
            if let Some(tuck) = self.players[b].tuck.filter(|_| self.players[b].hp > 0) {
                self.grip = None;
                self.players[b].springs_up(tuck);
                (self.players[a].state, self.players[a].connected) = (State::Strike, true);
                return;
            }
        }
        self.grip = Some(g);
    }
    fn strike(&mut self, by: usize, id: u16) {
        self.grip = None;
        self.players[by].begin(id, State::Strike);
        self.players[by].chain = true;
        let p = &mut self.players[1 - by];
        if p.library.clips.contains_key(&STAGGER.0) {
            p.begin(STAGGER.0, State::Hit);
            p.stun = STAGGER.1;
        } else {
            p.begin(p.library.idle, State::Idle);
        }
    }
    fn hurt(&mut self, g: &mut Grip, scale: Scale) {
        if std::mem::replace(&mut g.hurt, true) {
            return;
        }
        let (a, b) = (g.from, 1 - g.from);
        let damage = self.players[a].paired().damage;
        if damage == 0 {
            return;
        }
        let damage = scale(&self.players, a, damage);
        let p = &mut self.players[b];
        p.hp = (p.hp - damage).max(0);
        p.stun = p.library.clips[&p.id].rest.thrown(damage);
        p.say(Noise::Contact { kind: 1, damage, guarded: false });
        self.done = Some((a, damage));
    }
    /// Let go. One who was thrown lies on the ground and gets up.
    fn part(&mut self) {
        self.grip = None;
        for p in &mut self.players {
            let lies = p.pose.points[0].y < 500.;
            let face = p.pose.lean.sin() < 0.;
            let id = p.library.rises[usize::from(face)];
            let rest = std::mem::take(&mut p.stun);
            if p.hp == 0 && !lies {
                p.drop();
            } else if p.hp == 0 {
                // (it stays in the last pose of its clip)
                p.state = State::Down;
            } else if p.reel(lies) || lies && p.lie(face, rest) {
            } else if lies && p.library.clips.contains_key(&id) {
                p.begin(id, State::Rise);
            } else {
                p.begin(p.library.idle, State::Idle);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::battle;
    use super::*;
    use anyhow::{Context, Result};

    #[test]
    fn a_script_names_the_partner_and_the_clip_after_it() {
        let read = |lines: &[&[u8]]| Pair::read(lines.iter().copied());
        assert_eq!(read(&[&[5, 50, 0x6e, 4], &[14, 0, 5, 26]]), Some(Pair { mate: 1134, next: None, damage: 50, ..Pair::default() }));
        let struck = read(&[&[6, 0, 23, 0], &[7, 3, 0xa1, 0], &[7, 5, 0xde, 0]]);
        assert_eq!(struck.map(|p| (p.instead, p.beaten, p.lands)), Some((Some(161), Some(222), 23)));
        assert_eq!(read(&[&[6, 0, 0, 0], &[8, 0, 0, 8]]).and_then(|p| p.heading), Some(2));
        assert_eq!(read(&[&[2, 0, 0xff, 0xff], &[5, 0, 19, 0]]), Some(Pair { mate: 19, ..Pair::default() }));
        assert_eq!(read(&[&[6, 0, 55, 0]]), Some(Pair { lands: 55, ..Pair::default() }));
        assert_eq!(read(&[&[4, 0, 15, 11]]), None);
        assert_eq!(read(&[&[0x27, 13, 0, 0], &[4, 0, 15, 11]]), None);
        let side = read(&[&[0x27, 8, 0, 0], &[5, 0, 27, 0], &[0x28, 13, 0, 0]]);
        assert_eq!(side.map(|p| (p.marks, p.place())), Some(([0x100, 0x2000, 0], 1)));
    }
    #[test]
    fn a_pose_without_its_turn_looks_the_same_along_the_new_front() -> Result<()> {
        let mut f = battle()?.players.into_iter().next().context("no fighter")?;
        f.pose.angles[0].y = 2.1;
        f.pose.angles[3] = Vec3::new(0.3, 0.8, -0.2);
        let front = f.face;
        let foot = |f: &Fighter| {
            let look = Vec3::new(f.face.x, 0., f.face.y);
            let a = f.pose.angles[3];
            Mat3::from_cols(look.cross(Vec3::Y), Vec3::Y, -look) * Mat3::from_euler(EulerRot::ZYX, a.z, a.y, a.x) * Vec3::new(1., 2., 3.)
        };
        let before = (0..6).map(|i| f.target(i)).chain([foot(&f)]).collect::<Vec<_>>();
        let turn = f.pose.level();
        f.face = Vec2::from_angle(-turn).rotate(front);
        for (x, y) in before.into_iter().zip((0..6).map(|i| f.target(i)).chain([foot(&f)])) {
            assert!(x.distance(y) < 0.5, "{x} {y}");
        }
        Ok(())
    }
    fn wrestle() -> Result<Fight> {
        let mut f = super::super::tests::exported()?;
        f.training = false;
        f.players[0].pos = Vec2::new(-400., 0.);
        f.players[1].pos = Vec2::new(400., 0.);
        Ok(f)
    }
    const NONE: Pad = Pad { buttons: 0, up: false, down: false, left: false, right: false, start: false };
    fn hold(buttons: u8) -> Pad {
        Pad { buttons, ..NONE }
    }
    #[test]
    #[ignore = "needs OK_TOBAL2_EXPORT"]
    fn a_grab_beats_a_guard_and_throws_with_the_second_press() -> Result<()> {
        for direction in 0..4 {
            let mut f = wrestle()?;
            f.step([hold(8), hold(8)]);
            f.step([hold(9), hold(8)]);
            for _ in 0..40 {
                f.step([hold(8), hold(8)]);
            }
            assert!(f.pair.is_some_and(|g| g.by == 0), "no hold");
            assert_eq!(f.players[1].hp, super::super::HEALTH);
            let way = Pad { right: direction == 1, up: direction == 2, down: direction == 3, ..hold(9) };
            f.step([way, hold(8)]);
            let mut last = f.players.each_ref().map(|p| p.pos);
            for _ in 0..130 {
                f.step([hold(8), NONE]);
                for (p, was) in f.players.iter().zip(&mut last) {
                    assert!(p.pos.distance(*was) < 420., "a jump of {} in {}", p.pos.distance(*was), p.id);
                    *was = p.pos;
                }
            }
            assert!(f.pair.is_none(), "still held");
            assert!((190..=206).contains(&f.players[1].hp), "{}", f.players[1].hp);
            assert_eq!(f.players[0].hp, super::super::HEALTH);
        }
        Ok(())
    }
    #[test]
    #[ignore = "needs OK_TOBAL2_EXPORT"]
    fn a_hold_opens_without_guard_and_one_who_crouches_needs_a_low_grab() -> Result<()> {
        let mut f = wrestle()?;
        f.step([hold(8), NONE]);
        f.step([hold(9), NONE]);
        for _ in 0..45 {
            f.step([hold(8), NONE]);
        }
        assert!(f.pair.is_some());
        f.step([NONE; 2]);
        assert_eq!(Some(f.players[0].id), f.players[0].can(RELEASES[0]));
        (0..90).for_each(|_| f.step([NONE; 2]));
        assert!(f.pair.is_none() && f.players.iter().all(|p| p.state == State::Idle));
        // One who crouches is caught by one who crouches, and nobody else is.
        let low = Pad { down: true, ..hold(8) };
        for (pads, caught) in [([hold(8), low], false), ([low, low], true), ([low, hold(8)], false)] {
            let mut f = wrestle()?;
            f.step(pads);
            f.step([Pad { buttons: 9, ..pads[0] }, pads[1]]);
            let ever = (0..40).any(|_| {
                f.step(pads);
                f.pair.is_some()
            });
            assert_eq!(ever, caught, "{pads:?}");
        }
        Ok(())
    }
    #[test]
    #[ignore = "needs OK_TOBAL2_EXPORT"]
    fn a_dash_goes_on_into_a_grab() -> Result<()> {
        let mut f = wrestle()?;
        (f.players[0].pos.x, f.players[1].pos.x) = (-6000., 3000.);
        let forward = Pad { right: true, ..NONE };
        for (pad, ticks) in [(forward, 4), (NONE, 4), (forward, 60), (Pad { right: true, ..hold(9) }, 1)] {
            (0..ticks).for_each(|_| f.step([pad, NONE]));
        }
        assert_eq!(f.players[0].id, f.players[0].library.grabs[RUNNING][0]);
        f.players[1].pos = f.players[0].pos + Vec2::X * 1300.;
        assert!((0..40).any(|_| {
            f.step([hold(8), NONE]);
            f.pair.is_some()
        }));
        Ok(())
    }
    #[test]
    #[ignore = "needs OK_TOBAL2_EXPORT"]
    fn a_throw_can_end_the_round_once_it_is_over() -> Result<()> {
        let mut f = wrestle()?;
        f.players[1].hp = 20;
        f.step([hold(8), NONE]);
        f.step([hold(9), NONE]);
        for i in 0..200 {
            f.step([hold(if i == 45 { 9 } else { 8 }), NONE]);
            assert!(f.pair.is_none() || f.ended == 0);
        }
        assert!(f.ended > 0 && f.winner == Some(0) && f.verdict() == "PERFECT");
        assert_eq!(f.players[1].state, State::Down);
        Ok(())
    }
    /// A hold from the front that began a while ago.
    fn held() -> Result<Fight> {
        let mut f = wrestle()?;
        f.step([hold(8), NONE]);
        f.step([hold(9), NONE]);
        for _ in 0..55 {
            f.step([hold(8), NONE]);
        }
        assert!(f.pair.is_some_and(|g| g.by == 0 && g.free[1] > 11), "{:?}", f.pair.map(|g| (g.by, g.free)));
        Ok(f)
    }
    #[test]
    #[ignore = "needs OK_TOBAL2_EXPORT"]
    fn the_computer_does_something_about_a_hold() -> Result<()> {
        let foe = super::super::mind::Foe { level: 2, bout: super::super::mind::Bout::Round(12) };
        let mut f = held()?;
        let ticks = (1..600).find(|_| {
            let pad = f.cpu(1, foe);
            f.step([hold(8), pad]);
            f.pair.is_none_or(|g| g.from == 1)
        });
        assert!(ticks.is_some());
        // A hold goes on while nobody does anything.
        let mut f = held()?;
        (0..300).for_each(|_| f.step([hold(8), NONE]));
        assert!(f.pair.is_some_and(|g| g.by == 0));
        Ok(())
    }
    #[test]
    #[ignore = "needs OK_TOBAL2_EXPORT"]
    fn a_strike_in_a_hold_can_be_guarded_and_beats_one_who_falls() -> Result<()> {
        // (high, then low: the second one only by crouching)
        for (strike, low) in [(2, false), (4, true)] {
            for (guards, hp) in [(true, 208), (false, 208), (false, 10)] {
                let mut f = held()?;
                f.players[0].hp = hp;
                f.step([hold(8), hold(strike)]);
                assert_eq!(f.pair.map(|g| g.from), Some(1));
                let pad = if guards { Pad { down: low, ..hold(8) } } else { NONE };
                let mut last = f.players.each_ref().map(|p| p.pos);
                for _ in 0..150 {
                    f.step([pad, NONE]);
                    for (p, was) in f.players.iter().zip(&mut last) {
                        assert!(p.pos.distance(*was) < 420., "a jump of {} in {}", p.pos.distance(*was), p.id);
                        *was = p.pos;
                    }
                }
                assert!(f.pair.is_none(), "{strike} {guards} {hp}");
                assert_eq!(f.players[0].hp == hp, guards, "{strike} {hp}: {}", f.players[0].hp);
                if hp == 10 {
                    let p = &f.players[0];
                    assert!(p.state == State::Down && p.pose.points[0].y < 500., "{} {:?} {}", p.id, p.state, p.pose.points[0].y);
                }
            }
        }
        Ok(())
    }
    #[test]
    #[ignore = "needs OK_TOBAL2_EXPORT"]
    fn one_who_is_pulled_can_stand_against_it() -> Result<()> {
        // (it stands on the right, and is pushed away by the pull forward)
        for (way, against) in [(Pad { right: true, ..hold(8) }, Pad { left: true, ..NONE }), (Pad { left: true, ..hold(8) }, Pad { right: true, ..NONE })] {
            let mut f = held()?;
            f.step([way, against]);
            assert_eq!(f.pair.map(|g| (g.from, g.pulls)), Some((0, 1)));
            for _ in 0..14 {
                f.step([hold(8), against]);
            }
            assert_eq!(f.pair.map(|g| (g.from, g.by)), Some((1, 0)));
            (0..60).for_each(|_| f.step([hold(8), NONE]));
            assert!(f.pair.is_some_and(|g| g.by == 0 && g.free[0] > 0));
        }
        Ok(())
    }
    /// Until both are free, without a jump.
    fn on(f: &mut Fight, pad: Pad) {
        let mut last = f.players.each_ref().map(|p| p.pos);
        for _ in 0..240 {
            f.step([pad, NONE]);
            for (p, was) in f.players.iter().zip(&mut last) {
                assert!(p.pos.distance(*was) < 420., "a jump of {} in {}", p.pos.distance(*was), p.id);
                *was = p.pos;
            }
            if f.pair.is_none() {
                return;
            }
        }
        panic!("still held");
    }
    #[test]
    #[ignore = "needs OK_TOBAL2_EXPORT"]
    fn one_who_is_held_gets_away_with_two_taps_back() -> Result<()> {
        let mut f = held()?;
        // (it stands on the right)
        let away = Pad { right: true, ..NONE };
        for (pad, ticks) in [(away, 4), (NONE, 4), (away, 1)] {
            (0..ticks).for_each(|_| f.step([hold(8), pad]));
        }
        assert_eq!(f.players.each_ref().map(|p| p.id), [93, 94]);
        on(&mut f, NONE);
        assert_eq!(f.players.each_ref().map(|p| p.hp), [super::super::HEALTH; 2]);
        assert!(f.players[0].pos.distance(f.players[1].pos) > 600.);
        Ok(())
    }
    #[test]
    #[ignore = "needs OK_TOBAL2_EXPORT"]
    fn two_taps_forward_catch_one_who_gets_away() -> Result<()> {
        let toward = Pad { right: true, ..NONE };
        for (wait, again) in [(0, true), (6, false)] {
            let mut f = held()?;
            // (the other one stands on the right, and goes that way too)
            for (pad, ticks) in [(toward, 4), (NONE, 4), (toward, 1)] {
                (0..ticks).for_each(|_| f.step([hold(8), pad]));
            }
            assert_eq!(f.players.each_ref().map(|p| p.id), [93, 94]);
            for (pad, ticks) in [(NONE, wait), (toward, 3), (NONE, 2), (toward, 1)] {
                (0..ticks).for_each(|_| f.step([pad, NONE]));
            }
            assert_eq!(f.players.each_ref().map(|p| p.id), if again { [117, 116] } else { [93, 94] });
            (0..60).for_each(|_| f.step([hold(8), NONE]));
            assert_eq!(f.pair.map(|g| g.by), again.then_some(0));
        }
        Ok(())
    }
    #[test]
    #[ignore = "needs OK_TOBAL2_EXPORT"]
    fn one_who_is_held_can_strike_and_throw() -> Result<()> {
        for buttons in [2, 4, 9] {
            let mut f = held()?;
            f.step([hold(8), hold(buttons)]);
            assert_eq!(f.pair.map(|g| g.from), Some(1), "{buttons}");
            on(&mut f, NONE);
            assert!(f.players[0].hp < super::super::HEALTH && f.players[1].hp == super::super::HEALTH, "{buttons}: {} {}", f.players[0].hp, f.players[1].hp);
        }
        Ok(())
    }
    #[test]
    #[ignore = "needs OK_TOBAL2_EXPORT"]
    fn one_who_holds_pulls_the_other_one_along_and_throws_out_of_it() -> Result<()> {
        for (pad, entry) in
            [(Pad { right: true, ..hold(8) }, PULLED[0]), (Pad { left: true, ..hold(8) }, PULLED[1]), (Pad { up: true, ..hold(8) }, PULLED[2]), (Pad { down: true, ..hold(8) }, PULLED[3])]
        {
            let mut f = held()?;
            let from = f.players[1].pos;
            while !f.pair.is_some_and(|g| g.pulls == 3) {
                f.step([pad, NONE]);
                assert!(f.pair.is_some() && f.ticks < 300, "{:?}", f.pair.map(|g| (g.pulls, g.free)));
            }
            assert!(f.players[1].pos.distance(from) > 150., "{} {}", f.players[1].pos, from);
            assert!(f.players[0].pos.distance(f.players[1].pos) < 1200.);
            f.step([Pad { buttons: 9, ..pad }, NONE]);
            assert_eq!(Some(f.players[0].id), f.players[0].can(entry));
            on(&mut f, NONE);
            assert!(f.players[1].hp < super::super::HEALTH);
        }
        Ok(())
    }
    #[test]
    #[ignore = "needs OK_TOBAL2_EXPORT"]
    fn a_strike_out_of_a_hold_meets_one_who_staggers() -> Result<()> {
        for buttons in [10, 12] {
            let mut f = held()?;
            f.step([hold(buttons), NONE]);
            assert!(f.pair.is_none() && f.players[0].state == State::Strike && f.players[1].state == State::Hit);
            (0..40).for_each(|_| f.step([NONE, NONE]));
            assert!(f.players[1].hp < super::super::HEALTH, "{buttons}");
        }
        Ok(())
    }
    #[test]
    #[ignore = "needs OK_TOBAL2_EXPORT"]
    fn a_throw_of_mary_dazes() -> Result<()> {
        let root = std::path::PathBuf::from(std::env::var_os("OK_TOBAL2_EXPORT").context("set OK_TOBAL2_EXPORT")?);
        let mary = super::super::catalog(&root)?.iter().position(|f| f.name == "MARY").context("no Mary")?;
        let mut f = Fight::matchup(&root, [mary, 0].map(crate::rules::fight::Pick::first))?;
        f.training = false;
        (f.players[0].pos, f.players[1].pos) = (Vec2::new(-400., 0.), Vec2::new(400., 0.));
        f.step([hold(8), hold(8)]);
        f.step([hold(9), hold(8)]);
        (0..40).for_each(|_| f.step([hold(8), hold(8)]));
        // Two pulls forward, and the throw with the pad back.
        while f.pair.context("no hold")?.pulls < 2 {
            f.step([Pad { right: true, ..hold(8) }, NONE]);
            assert!(f.ticks < 300, "no pull");
        }
        f.step([Pad { left: true, ..hold(9) }, NONE]);
        assert_eq!(Some(f.players[0].id), f.players[0].can(PULLED_BACK));
        let (mut all, mut life) = (vec![], vec![]);
        for _ in 0..340 {
            f.step([NONE, NONE]);
            let p = &f.players[1];
            all.push((p.dazed(), p.state));
            life.push(super::super::HEALTH - p.hp);
        }
        // Ten times 6 on the way, and 50 at its end.
        life.dedup();
        assert_eq!(life, (0..=10).map(|n| n * 6).chain([110]).collect::<Vec<_>>());
        // From the frame that the script names on, and until it is over the other one stays on the ground.
        let ticks = |of: &dyn Fn(&(bool, State)) -> bool| all.iter().filter(|a| of(a)).count();
        assert_eq!((all.iter().position(|a| a.0), ticks(&|a| a.0)), (Some(73), 219));
        assert!(ticks(&|a| *a == (true, State::Hit)) > 30 && ticks(&|a| *a == (true, State::Rise)) == 0);
        assert_eq!(all.last(), Some(&(false, State::Idle)));
        Ok(())
    }
    #[test]
    #[ignore = "needs OK_TOBAL2_EXPORT"]
    fn mary_has_a_lock_of_her_own() -> Result<()> {
        let root = std::path::PathBuf::from(std::env::var_os("OK_TOBAL2_EXPORT").context("set OK_TOBAL2_EXPORT")?);
        let begin = |entry: usize, ticks: usize| -> Result<Fight> {
            let mut f = Fight::matchup(&root, [5, 0].map(crate::rules::fight::Pick::first))?;
            f.training = false;
            (f.players[0].pos, f.players[1].pos) = (Vec2::new(-400., 0.), Vec2::new(400., 0.));
            let id = f.players[0].can(entry).context("no lock")?;
            assert!(f.seize(0, id));
            (0..ticks).for_each(|_| f.step([hold(8), NONE]));
            Ok(f)
        };
        let after = |f: &mut Fight, pads: [Pad; 2]| {
            f.step(pads);
            f.players.each_ref().map(|p| p.id)
        };
        // (two pulls forward and the throw lead to it)
        let place = |f: &Fight| (f.pair.map(|g| g.by), f.players[0].paired().place());
        assert_eq!(place(&begin(PULLED[0], 140)?), (Some(0), LOCK));
        // (one way each, whichever that is for the camera by then)
        let ways = [Pad { right: true, ..NONE }, Pad { left: true, ..NONE }, Pad { up: true, ..NONE }, Pad { down: true, ..NONE }];
        let mut found = vec![];
        for way in ways {
            let [throw, drag] = [9, 8].map(|buttons| begin(PULLED[0], 140).map(|mut f| after(&mut f, [Pad { buttons, ..way }, NONE])[0]));
            found.push((throw?, drag?));
        }
        found.sort();
        assert_eq!(found, [(4183, 4170), (4286, 4173), (4288, 4174), (4290, 4181)]);
        assert_eq!(after(&mut begin(PULLED[0], 140)?, [hold(9), NONE])[0], 4292);
        // The other one gets out of it, and so it does out of the holds she catches a strike with.
        assert_eq!(after(&mut begin(PULLED[0], 140)?, [hold(8), hold(2)]), [4146, 4145]);
        for (entry, throw, out) in [(507, 4248, 4242), (508, 4246, 4238)] {
            assert_eq!(after(&mut begin(entry, 90)?, [hold(9), NONE])[0], throw);
            assert_eq!(after(&mut begin(entry, 90)?, [hold(8), hold(4)])[1], out);
        }
        // Without guard she throws the other one away.
        assert_eq!(after(&mut begin(PULLED[0], 140)?, [NONE; 2])[0], 4143);
        Ok(())
    }
    #[test]
    #[ignore = "needs OK_TOBAL2_EXPORT"]
    fn creatures_hold_and_can_be_held() -> Result<()> {
        // (all of them take 15 seconds)
        const STEP: usize = 5;
        let root = std::path::PathBuf::from(std::env::var_os("OK_TOBAL2_EXPORT").context("set OK_TOBAL2_EXPORT")?);
        let slots = super::super::catalog(&root)?.len();
        let (mut held, mut holds, mut none) = (vec![], vec![], vec![]);
        for slot in (ok_tobal2_converter::roster::QUEST_START..slots).step_by(STEP) {
            for by in 0..2 {
                let mut f = Fight::matchup(&root, [0, slot].map(crate::rules::fight::Pick::first))?;
                if !f.players[by].wrestles(&f.players[1 - by]) {
                    none.push((slot, by));
                    continue;
                }
                for (i, p) in f.players.iter_mut().enumerate() {
                    p.pos = Vec2::X * if i == 0 { -450. } else { 450. };
                }
                let pads = |buttons| {
                    let mut pads = [NONE; 2];
                    pads[by] = hold(buttons);
                    pads
                };
                f.step(pads(8));
                f.step(pads(9));
                let mut last = f.players.each_ref().map(|p| p.pos);
                let mut caught = false;
                for tick in 0..260 {
                    // (some have no throw, and let go)
                    f.step(pads(if tick == 60 {
                        9
                    } else if tick < 150 {
                        8
                    } else {
                        0
                    }));
                    caught |= f.pair.is_some();
                    for (p, was) in f.players.iter().zip(&mut last) {
                        assert!(p.pos.distance(*was) < 900., "{slot} {by}: a jump of {} in {}", p.pos.distance(*was), p.id);
                        *was = p.pos;
                    }
                }
                if caught {
                    assert!(f.pair.is_none(), "{slot} {by} {:?}", f.players.each_ref().map(|p| p.id));
                    if by == 0 {
                        held.push((slot, 208 - f.players[1].hp))
                    } else {
                        holds.push((slot, 208 - f.players[0].hp))
                    }
                }
            }
        }
        println!("held {held:?}\nholds {holds:?}\nnone {none:?}");
        assert!(held.len() > 20 && holds.len() > 15, "{} {}", held.len(), holds.len());
        Ok(())
    }
}
