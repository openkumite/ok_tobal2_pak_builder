//! What flies: the spells of some fighters, and what a hero of Quest throws (0x8002e230, 0x80093ce0, 0x8008f89c).
use super::*;
use crate::rules::quest::items::Item;

/// The clip in which both hands throw something.
pub(super) const THROW: u16 = 404;
/// How fast a thrown thing is ahead and up, and what it loses in a tick. The original counts in 64ths.
const AHEAD: f32 = 9830. / 64.;
const UP: f32 = 3276. / 64.;
const FALL: f32 = 677. / 64.;
/// How much of its weight holds a thing back on the ground.
const RUB: f32 = 0.75;
/// A thing lies this high.
pub const REST: f32 = 100.;
const LIFE: u8 = 92;

/// Something a hero can throw. A stone does no damage.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Thing {
    /// The number of the item.
    pub id: u8,
    /// Its model.
    pub kind: u8,
    pub damage: i32,
    /// It goes off in flames.
    pub blast: bool,
}
impl Thing {
    /// As it lies on the floor.
    pub fn item(&self) -> Item {
        Item::with(self.id, i8::from(self.stone()))
    }
    fn stone(&self) -> bool {
        self.damage == 0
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
}
/// What a missile did.
#[derive(Clone, Copy)]
pub(super) struct Strike {
    pub touch: Touch,
    pub thing: Option<Thing>,
}
impl Strike {
    pub fn catches(&self) -> bool {
        self.thing.is_some_and(|t| t.stone())
    }
}
impl Projectile {
    pub(super) fn cast(caster: &Fighter, damage: i32) -> Self {
        let dir = Vec3::new(caster.face.x, 0., caster.face.y);
        let pos = caster.target(0) + dir * 300.;
        Self { pos, velocity: dir * 128., damage, life: LIFE, thing: None }
    }
    pub(super) fn step(&mut self, opponent: &Fighter) -> Option<Touch> {
        self.pos += self.velocity;
        if self.thing.is_some() {
            self.velocity.y -= FALL;
        }
        self.life = self.life.saturating_sub(1);
        let center = opponent.target(0);
        let gap = self.pos - center;
        if !opponent.safe() && gap.y.abs() < 720. && gap.x * gap.x + gap.z * gap.z < 390. * 390. {
            return Some(Touch { damage: self.damage, point: self.pos, guarded: opponent.state == State::Guard, part: 0 });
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
    /// Back from a wall on the way along x or z.
    pub fn bounce(&mut self, old: Vec3, blocked: [bool; 2]) {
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
}
impl Missiles {
    pub fn new(n: usize) -> Self {
        Self { flying: vec![None; n], fallen: Vec::new() }
    }
    pub fn all(&self) -> impl Iterator<Item = &Projectile> {
        self.flying.iter().flatten().chain(&self.fallen)
    }
    pub fn all_mut(&mut self) -> impl Iterator<Item = &mut Projectile> {
        self.flying.iter_mut().flatten().chain(&mut self.fallen)
    }
    pub fn free(&self, i: usize) -> bool {
        self.flying[i].is_none()
    }
    /// The fallen ones, once in a tick.
    pub(super) fn settle(&mut self) {
        self.fallen.iter_mut().for_each(Projectile::drop);
    }
    /// What the hands or a spell let go.
    pub(super) fn release(&mut self, i: usize, actor: &mut Fighter) {
        match actor.toss() {
            Some((thing, true)) => self.flying[i] = Some(thing),
            Some((thing, false)) => self.fallen.push(thing),
            None => {}
        }
        if actor.state == State::Strike
            && !actor.connected
            && self.free(i)
            && let Some((at, damage)) = actor.library.clips[&actor.id].cast
            && actor.frame == at
        {
            self.flying[i] = Some(Projectile::cast(actor, damage));
        }
    }
    /// One tick of the missile of a fighter. A stone catches one who is weak. It does nothing to others, and no guard helps
    /// against it.
    pub(super) fn fly(&mut self, i: usize, foe: &Fighter, rival: Option<&Enemy>) -> Option<Strike> {
        let p = self.flying[i].as_mut()?;
        let touch = p.step(foe);
        let thing = p.thing;
        let stone = thing.is_some_and(|t| t.stone());
        let hit = touch.filter(|_| !stone || foe.hp <= Progress::weak(rival));
        if hit.is_some() {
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
        }
        None
    }
}
impl Fighter {
    /// The thing it is about to throw, and where it is: between the hands (0x80093dd4).
    pub fn carried(&self) -> Option<(Vec3, Thing)> {
        self.holds.map(|thing| ((self.target(4) + self.target(5)) / 2., thing))
    }
    /// Take something to throw it, if it is free to.
    pub(super) fn hurl(&mut self, thing: Thing) -> bool {
        let free = self.state == State::Idle && self.library.clips.contains_key(&THROW);
        if free {
            self.begin(THROW, State::Strike);
            self.holds = Some(thing);
        }
        free
    }
    /// What the hands let go, and whether it was thrown. One who is struck drops it.
    fn toss(&mut self) -> Option<(Projectile, bool)> {
        let (pos, thing) = self.carried()?;
        let throws = self.state == State::Strike && self.id == THROW;
        if throws && self.frame <= self.library.clips[&THROW].startup {
            return None;
        }
        self.holds = None;
        let velocity = if throws { Vec3::new(self.face.x * AHEAD, UP, self.face.y * AHEAD) } else { Vec3::ZERO };
        Some((Projectile { pos, velocity, damage: thing.damage, life: LIFE, thing: Some(thing) }, throws))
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
    fn thrown(damage: i32) -> Projectile {
        let thing = Thing { id: 59, kind: 42, damage, blast: false };
        Projectile { pos: Vec3::Y * 1400., velocity: Vec3::new(0., UP, AHEAD), damage, life: LIFE, thing: Some(thing) }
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
        let bone = Thing { id: 59, kind: 42, damage: 30, blast: false };
        let mut f = Fight::load(&root)?;
        f.players[1].hp = HEALTH;
        assert!(f.hurl(bone));
        assert!(!f.hurl(bone));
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
        // One who is struck before that lets it fall.
        let mut f = Fight::load(&root)?;
        assert!(f.hurl(bone));
        f.step([Pad::default(); 2]);
        let hit = f.players[0].library.falls[0][0];
        f.players[0].begin(hit, State::Hit);
        f.step([Pad::default(); 2]);
        assert!(f.missiles.free(0) && f.players[0].carried().is_none());
        assert_eq!(f.missiles.fallen.len(), 1);
        Ok(())
    }
}
