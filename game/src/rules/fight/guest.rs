//! One native Tobal controller for the shared match, in metre coordinates.
use super::*;
use glam::Mat4;
use ok_pak_common::versus::Phase as Round;
use ok_pak_common::versus::{Attack, Contact, Level, Sweep, View};
use std::sync::Arc;
pub const UNIT: f32 = 0.001;
fn flat(p: Vec3) -> Vec2 {
    Vec2::new(p.x, p.z)
}
fn world(p: Vec2) -> Vec3 {
    Vec3::new(p.x, 0., p.y)
}

#[derive(Clone)]
pub struct Guest {
    pub actor: Fighter,
    start: Arc<Fighter>,
    reactions: Arc<Option<Reactions>>,
    pub dimensions: Arc<Dimensions>,
    pub y: f32,
    health: i32,
    shot: Option<Projectile>,
    /// What is left of its spells that are over, and where this one can hit in this tick.
    fading: Vec<Projectile>,
    reach: Option<(Vec3, Vec3)>,
    /// The sparks and dust in the air, in the game's units over its floor.
    pub bursts: Vec<Burst>,
    pub tick: u32,
}
impl Guest {
    pub fn load(root: &Path, pick: Pick) -> Result<Self> {
        let Fight { players: [actor, _], reactions, .. } = Fight::matchup(root, [pick, Pick::first(0)])?;
        let mut g = Self {
            reactions: Arc::new(reactions),
            start: Arc::new(actor.clone()),
            dimensions: Arc::new(actor.shape.dimensions),
            actor,
            y: 0.,
            health: 10000,
            shot: None,
            fading: vec![],
            reach: None,
            bursts: vec![],
            tick: 0,
        };
        g.actor.measure();
        Ok(g)
    }
    pub fn position(&self) -> Vec3 {
        world(self.actor.pos) * UNIT + Vec3::Y * self.y
    }
    pub fn shift(&mut self, d: Vec3) {
        self.actor.pos += flat(d) / UNIT;
        self.y += d.y;
    }
    pub fn pose(&mut self, at: Vec3, forward: Vec3, _winner: bool) {
        self.actor.pos = flat(at) / UNIT;
        self.actor.face = flat(forward).try_normalize().unwrap_or(Vec2::X);
        self.actor.aim = self.actor.face;
        self.y = at.y;
        self.actor.measure();
        self.actor.measure();
    }
    pub fn reset(&mut self, at: Vec3, other: Vec3) {
        self.actor = self.start.as_ref().clone();
        self.health = 10000;
        self.tick = 0;
        (self.shot, self.reach) = (None, None);
        self.fading.clear();
        self.bursts.clear();
        self.pose(at, other - at, false);
    }
    fn point(&self, v: Vec3) -> Vec3 {
        v * UNIT + Vec3::Y * self.y
    }
    pub fn matrices(&self) -> Vec<Mat4> {
        let base = Mat4::from_scale_rotation_translation(Vec3::splat(UNIT), glam::Quat::IDENTITY, Vec3::Y * self.y);
        crate::rules::rig::solve(&self.actor, &self.dimensions).into_iter().map(|m| base * Mat4::from(m)).collect()
    }
    /// Several Quest rigs (including drones) have no head or ankles.
    /// Their deformed vertex extent is the reliable camera and scale reference.
    pub fn creature_extent(&self) -> Option<(Vec3, Vec3)> {
        if !self.actor.creature() {
            return None;
        }
        let bones = self.matrices();
        let mut low = Vec3::splat(f32::INFINITY);
        let mut high = -low;
        for &(i, local) in &self.actor.shape.surface {
            let v = bones[i].transform_point3(local);
            low = low.min(v);
            high = high.max(v);
        }
        Some((low, high))
    }
    pub fn step(&mut self, mut pad: Pad, other: &View, axis: Vec3, phase: Round) {
        self.tick = self.tick.wrapping_add(1);
        Burst::go_on(&mut self.bursts);
        self.fading.retain_mut(Projectile::fade);
        self.reach = None;
        if matches!(phase, Round::Intro | Round::Ready | Round::Result) {
            self.actor.preview(self.tick);
            return;
        }
        let a = &mut self.actor;
        a.camera = eye::heading(-flat(axis).perp());
        // Shared guard, punch, kick, fourth -> native guard, middle, low, high.
        pad.buttons = (pad.buttons & 1) << 3 | (pad.buttons & 2) >> 1 | pad.buttons & 4 | (pad.buttons & 8) >> 2;
        let life = self.health * HEALTH / 10000;
        a.hp = life;
        a.advance(pad, flat(other.position) / UNIT);
        // (a spell costs health)
        self.health -= (life - a.hp).max(0) * 10000 / HEALTH;
        let head = other.head.unwrap_or(other.position + Vec3::Y * 1.6);
        a.look_at((head - Vec3::Y * self.y) / UNIT);
        a.measure();
        a.middle = (other.position - Vec3::Y * self.y) / UNIT + Vec3::Y * 900.;
        let before = self.shot;
        a.hold(&mut self.shot);
        match &mut self.shot {
            Some(p) => {
                self.reach = p.goes();
                if p.life == 0 {
                    self.fading.extend(p.fades());
                    self.shot = None;
                }
            }
            None => self.fading.extend(before.and_then(|p| p.fades())),
        }
        self.bursts.extend(a.dust(self.tick));
    }
    /// Its spells that one sees.
    pub fn spells(&self) -> impl Iterator<Item = &Projectile> {
        self.shot.iter().chain(&self.fading)
    }
    pub fn body(&self) -> Vec<Sweep> {
        let p = self.position() + Vec3::Y * 0.78;
        vec![Sweep { from: p, to: p, radius: self.actor.radius() * UNIT }]
    }
    pub fn free(&self) -> bool {
        matches!(self.actor.state, State::Idle | State::Guard | State::Walk)
    }
    pub fn view(&self) -> View {
        let a = &self.actor;
        let sweep = |from, to, r: f32| Sweep { from: self.point(from), to: self.point(to), radius: r * UNIT };
        let hurt = a.volumes.iter().zip(&a.before).filter_map(|(now, before)| now.map(|(p, r)| sweep(before.map_or(p, |b| b.0), p, r))).collect();
        let head = self.point(a.target(3)) + Vec3::Y * 0.17;
        let attack = if let Some(s) = &self.shot {
            self.reach.map(|(from, to)| self.attack(s.damage, Level::Mid, vec![sweep(from, to, s.thick())]))
        } else if a.state == State::Strike && !a.connected && a.pose.phase == Phase::Active && a.library.clips[&a.id].damage > 0 {
            let m = &a.library.clips[&a.id];
            let volumes = a.strikes().into_iter().map(|(from, to, r)| sweep(from, to, r)).collect();
            Some(self.attack(
                m.damage,
                match m.height {
                    2 => Level::Low,
                    0 => Level::High,
                    _ => Level::Mid,
                },
                volumes,
            ))
        } else {
            None
        };
        View {
            position: self.position(),
            forward: world(a.face),
            health: self.health,
            guard: a.state == State::Guard,
            crouch: a.low,
            down: a.fallen() == Some(true) || self.health == 0 && a.fallen().is_none(),
            air: a.fallen() == Some(false),
            attacking: a.state == State::Strike,
            hurt,
            attack,
            head: Some(head),
            ..Default::default()
        }
    }
    fn attack(&self, n: i32, level: Level, volumes: Vec<Sweep>) -> Attack {
        let damage = (n * 10000 / HEALTH).max(1);
        let [falls, falls_countered] = if self.shot.is_some() { [false; 2] } else { self.actor.library.clips[&self.actor.id].impact.drops };
        Attack {
            name: self.motion(),
            level,
            damage,
            native_damage: n,
            impulses: None,
            turn: None,
            limb: 0,
            kick: None,
            stun: 14,
            knockdown: falls,
            counter_knockdown: falls_countered,
            rise: None,
            counter_stun: 18,
            guard_stun: 5,
            counter_damage: damage * 3 / 2,
            unblockable: false,
            volumes,
        }
    }
    pub fn motion(&self) -> String {
        format!("tobal2_{}_{}", self.actor.pick.slot, self.actor.id)
    }
    pub fn connected(&mut self, h: &Contact) {
        let kind = if h.blocked { burst::Kind::Guard } else { burst::Kind::Hit };
        self.bursts.push(Burst::new(kind, (h.point - Vec3::Y * self.y) / UNIT, self.tick));
        match &mut self.shot {
            Some(p) if p.stays() => p.spend(),
            Some(p) => {
                self.fading.extend(p.fades());
                self.shot = None;
            }
            None => self.actor.connect(h.blocked),
        }
        self.reach = None;
    }
    /// The strike of its own that `h` is like: the very one, if another of this fighter gave it, else one of that height
    /// that throws or leaves one standing as it does, the nearest in damage.
    fn kin(&self, h: &Contact) -> Option<u16> {
        let clips = &self.actor.library.clips;
        let strikes = |m: &Motion| m.damage > 0 && !m.grab;
        let own = format!("tobal2_{}_", self.actor.pick.slot);
        let same = h.attack.name.strip_prefix(&own).and_then(|id| id.parse().ok()).filter(|id| clips.get(id).is_some_and(|m| strikes(m)));
        let height = match h.attack.level {
            Level::High => 0,
            Level::Mid => 1,
            _ => 2,
        };
        let damage = h.attack.damage * HEALTH / 10000;
        same.or_else(|| {
            clips.iter().filter(|(_, m)| strikes(m)).min_by_key(|(id, m)| (m.height != height, m.impact.drops[0] != h.attack.knockdown, (m.damage - damage).abs(), **id)).map(|(id, _)| *id)
        })
    }
    pub fn hit(&mut self, h: &Contact, source: &View) {
        let Some(id) = self.kin(h) else { return };
        let mut other = self.start.as_ref().clone();
        (other.pos, other.face) = (flat(source.position) / UNIT, flat(source.forward).try_normalize().unwrap_or(-self.actor.face));
        other.begin(id, State::Strike);
        other.frame = other.library.clips[&id].startup;
        let point = (h.point - Vec3::Y * self.y) / UNIT;
        let near = |v: &Option<(Vec3, f32)>| v.map_or(f32::MAX, |(p, _)| p.distance_squared(point));
        let sphere = (0..self.actor.volumes.len()).min_by(|&i, &j| near(&self.actor.volumes[i]).total_cmp(&near(&self.actor.volumes[j]))).unwrap_or(0);
        let spheres = 1 << sphere;
        let health = if h.blocked { self.health } else { (self.health - h.attack.damage).max(0) };
        let damage = other.library.clips[&id].damage;
        // (the last blow has a fall of its own; the match says which one that is)
        self.actor.hp = if health == 0 { 1 } else { 2 * damage.max(HEALTH) };
        let touch = Touch { damage, point, guarded: h.blocked, part: part(joint(spheres)), thrown: false, spheres };
        let blow = other.blow(&self.actor, touch, true, h.counter, self.reactions.as_ref().as_ref());
        self.actor.take(&blow);
        self.health = health;
        self.actor.hp = health * HEALTH / 10000;
    }
    pub fn release(&mut self, v: &View) {
        self.pose(v.position, v.forward, false);
        self.health = v.health;
        if !v.down || !self.actor.lie(false, 30) {
            self.actor.begin(58, State::Hit);
            self.actor.stun = 12;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires OK_TOBAL2_EXPORT"]
    fn the_spell_of_everybody_is_seen_and_reaches() -> Result<()> {
        let root = std::path::PathBuf::from(std::env::var_os("OK_TOBAL2_EXPORT").context("disc")?);
        for slot in 0..10 {
            let mut g = Guest::load(&root, Pick::first(slot))?;
            g.reset(Vec3::ZERO, Vec3::X * 3.);
            let other = View { position: Vec3::X * 3., ..Default::default() };
            g.step(Pad::default(), &other, Vec3::X, Round::Fight);
            g.actor.begin(g.actor.library.special.context("no spell")?, State::Strike);
            let (mut seen, mut reaches) = (0, false);
            for _ in 0..400 {
                g.step(Pad::default(), &other, Vec3::X, Round::Fight);
                let there = |p: &Projectile| p.puffs().next().is_some() || p.spikes().next().is_some() || p.blades().next().is_some() || p.ball().is_some() || p.beam().is_some();
                seen += usize::from(g.spells().any(there));
                let meets = |v: &Sweep| (v.from.x.min(v.to.x) - v.radius..v.from.x.max(v.to.x) + v.radius).contains(&2.9) && v.from.y.min(v.to.y) < 1.9;
                reaches |= g.shot.is_some() && g.view().attack.is_some_and(|a| a.volumes.iter().any(meets));
            }
            ensure!(seen > 10 && reaches && g.spells().next().is_none(), "{slot}: seen {seen} ticks, reaches: {reaches}");
        }
        Ok(())
    }
}
