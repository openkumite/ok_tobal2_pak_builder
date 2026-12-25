//! Holds and throws. Two clips play at once, both from one common place: the one who is held looks back along the
//! pair's front (a root turned by half a circle in every one of its clips), and the other stands where its own says.
use super::{Fight, Fighter, Noise, Phase, Pose, State};
use crate::rules::body;
use glam::{EulerRot, Mat3, Vec2, Vec3};
use ok_pak_common::input::Pad;
use ok_tobal2_converter::bodies::SPHERES;

/// Entries of a fighter's command block: the grab with guard and the middle attack (0x8003a954), what it becomes by
/// where the other one is caught (0x800504c8: in front, on two sides, from behind), and the throws out of each hold
/// (0x8003ca90, 0x8003cc18). The front has four. Which direction picks which of them is our own choice.
pub(super) const GRAB: usize = 327;
pub(super) const HOLDS: [usize; 4] = [339, 340, 341, 342];
pub(super) const THROWS: [[usize; 4]; 4] = [[386, 388, 389, 390], [382; 4], [383; 4], [384; 4]];
/// The spheres of a body that can be caught (0x8004d428).
const CAUGHT: u32 = 0x1bc47;
/// Without a throw, a hold opens by itself after so many ticks. (its own: how one struggles free is not read)
const HOLD: u16 = 90;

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
}
impl Pair {
    pub fn read<'a>(lines: impl Iterator<Item = &'a [u8]>) -> Option<Self> {
        let mut pair = None::<Self>;
        for line in lines {
            let &[op, value, lo, hi, ..] = line else { continue };
            let word = u16::from_le_bytes([lo, hi]);
            match op {
                2 => pair.get_or_insert_default().next = (word != u16::MAX).then_some(word),
                5 => {
                    let p = pair.get_or_insert_default();
                    (p.mate, p.damage) = (word, value.into());
                }
                6 => pair.get_or_insert_default().lands = word.into(),
                _ => {}
            }
        }
        pair
    }
}

impl Pose {
    /// Take the turn of the root out of the pose. The angle it had.
    pub(super) fn level(&mut self) -> f32 {
        let turn = self.angles[0].y;
        self.lean = self.angles[0].x;
        let back = Mat3::from_rotation_y(-turn);
        for v in &mut self.points {
            *v = back * *v;
        }
        // Feet and paws have angles of their own, seen from the same front.
        for i in if self.extra.beast { [0, 15, 16, 17, 18] } else { [0, 3, 5, 17, 18] } {
            let a = self.angles[i];
            let (z, y, x) = (back * Mat3::from_euler(EulerRot::ZYX, a.z, a.y, a.x)).to_euler(EulerRot::ZYX);
            self.angles[i] = Vec3::new(x, y, z);
        }
        turn
    }
}

/// Two fighters who hold each other.
#[derive(Clone, Copy)]
pub(super) struct Grip {
    by: usize,
    /// The place both clips start from, and the front they are seen along.
    origin: Vec2,
    front: Vec2,
    /// What is left of the way to where the clips have them.
    slip: [Vec2; 2],
    ticks: u16,
    /// The row of [`THROWS`].
    side: usize,
    wanted: bool,
    thrown: bool,
    hurt: bool,
}

fn across(front: Vec2, p: Vec3) -> Vec2 {
    front.perp() * p.x - front * p.z
}

impl Fighter {
    fn paired(&self) -> Pair {
        self.library.clips[&self.id].pair.unwrap_or_default()
    }
    /// Where its clip starts, from the common place.
    fn root(&self) -> Vec3 {
        self.library.clips[&self.id].frames[0].points[0]
    }
    fn done(&self) -> bool {
        self.frame >= self.library.clips[&self.id].frames.len()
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
        }
    }
    /// From which side a grab catches the other one: the row of [`HOLDS`].
    fn catches(&self, enemy: &Self) -> Option<usize> {
        let clip = &self.library.clips[&self.id];
        let stands = matches!(enemy.state, State::Idle | State::Walk | State::Guard | State::Strike) && !enemy.low;
        if !clip.grab || self.state != State::Strike || self.connected || self.pose.phase != Phase::Active || !stands {
            return None;
        }
        let body: body::Volumes = std::array::from_fn(|i| enemy.volumes[i].filter(|_| i < SPHERES && CAUGHT >> i & 1 != 0));
        self.strikes().into_iter().find_map(|(from, to, r)| body::meet(from, to, r, &body))?;
        let way = (self.pos - enemy.pos).normalize_or(enemy.face);
        let (ahead, aside) = (way.dot(enemy.face), way.dot(enemy.face.perp()));
        Some(if aside.abs() > ahead.abs() {
            if aside < 0. {
                1
            } else {
                2
            }
        } else if ahead > 0. {
            0
        } else {
            3
        })
    }
}

impl Fight {
    /// Both have the clips of a grab, and bodies they fit.
    pub(super) fn wrestlers(&self) -> bool {
        self.players.iter().all(|p| !p.creature() && p.library.clips.contains_key(&p.library.grab))
    }
    /// Start a clip of the holder's and the one that belongs to it.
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
    /// Does one of them catch the other in this tick?
    pub(super) fn catch(&mut self) {
        let sides = [0, 1].map(|i| self.players[i].catches(&self.players[1 - i]));
        // (of two at once, one is first by turns, as 0x8004c8cc has it)
        let first = (self.ticks & 1) as usize;
        let Some((by, side)) = [first, 1 - first].into_iter().find_map(|i| Some((i, sides[i]?))) else { return };
        let was = self.players.each_ref().map(|p| p.pos);
        if !self.play(by, self.players[by].library.holds[side]) {
            return;
        }
        let front = -self.players[1 - by].face;
        let origin = was[1 - by] - across(front, self.players[1 - by].root());
        let slip = std::array::from_fn(|i| was[i] - origin - across(front, self.players[i].root()));
        self.projectiles = [None; 2];
        self.pair = Some(Grip { by, origin, front, slip, ticks: 0, side, wanted: false, thrown: false, hurt: false });
    }
    /// One tick of a hold or a throw.
    pub(super) fn wrestle(&mut self, pads: [Pad; 2]) {
        let Some(mut g) = self.pair else { return };
        let (a, b) = (g.by, 1 - g.by);
        g.ticks = g.ticks.saturating_add(1);
        let pad = pads[a];
        if g.thrown {
            if self.players[a].done() && self.players[b].done() {
                self.hurt(&mut g);
                return self.part();
            }
        } else {
            let p = &self.players[a];
            g.wanted |= p.tap & 1 != 0;
            let next = p.paired().next.filter(|&id| id != p.id);
            if pad.buttons & 8 == 0 || g.ticks > HOLD {
                return self.part();
            }
            if let Some(next) = next {
                if p.done() && !self.play(a, next) {
                    return self.part();
                }
            } else if g.wanted {
                let forward = if p.side > 0. { pad.right } else { pad.left };
                let row = p.library.throws[g.side];
                let id = if forward {
                    row[1]
                } else if pad.up {
                    row[2]
                } else if pad.down {
                    row[3]
                } else {
                    row[0]
                };
                // The clips of a throw may count from another place. The one who throws stays where it is.
                let at = self.players[a].pos;
                let was = self.players[b].pos;
                if !self.play(a, id) {
                    return self.part();
                }
                g.origin = at - across(g.front, self.players[a].root());
                g.slip[a] = Vec2::ZERO;
                g.slip[b] = was - g.origin - across(g.front, self.players[b].root());
                g.thrown = true;
            } else {
                for p in &mut self.players {
                    if p.done() {
                        p.frame = 0;
                    }
                }
            }
        }
        for (p, slip) in self.players.iter_mut().zip(&mut g.slip) {
            *slip *= 0.75;
            p.follow(g.origin + *slip, g.front);
        }
        if g.thrown && self.players[b].frame >= self.players[b].paired().lands.max(1) {
            self.hurt(&mut g);
        }
        self.pair = Some(g);
    }
    fn hurt(&mut self, g: &mut Grip) {
        if std::mem::replace(&mut g.hurt, true) {
            return;
        }
        let (a, b) = (g.by, 1 - g.by);
        let mut damage = self.players[a].paired().damage;
        if let Some(stats) = self.quest.as_mut() {
            damage = Self::quest_damage(stats, &self.players[0], a == 0, false, self.capture_hp.is_some(), self.players[b].target(0), damage);
        }
        let p = &mut self.players[b];
        p.hp = (p.hp - damage).max(0);
        p.say(Noise::Contact { kind: 1, damage, guarded: false });
        self.damage[a] = damage;
        self.hits[a] = self.hits[a].saturating_add(1);
    }
    /// Let go. One who was thrown lies on the ground and gets up.
    fn part(&mut self) {
        self.pair = None;
        for p in &mut self.players {
            let lies = p.pose.points[0].y < 500.;
            let id = p.library.rises[usize::from(p.pose.lean.sin() < 0.)];
            if p.hp == 0 {
                // (it stays in the last pose of its clip)
                p.state = State::Down;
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
        assert_eq!(read(&[&[5, 50, 0x6e, 4], &[14, 0, 5, 26]]), Some(Pair { mate: 1134, next: None, damage: 50, lands: 0 }));
        assert_eq!(read(&[&[2, 0, 0xff, 0xff], &[5, 0, 19, 0]]), Some(Pair { mate: 19, ..Pair::default() }));
        assert_eq!(read(&[&[6, 0, 55, 0]]), Some(Pair { lands: 55, ..Pair::default() }));
        assert_eq!(read(&[&[4, 0, 15, 11]]), None);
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
            assert!(f.pair.is_some_and(|g| g.side == 0), "no hold");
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
    fn a_hold_opens_without_guard_and_one_who_crouches_is_not_caught() -> Result<()> {
        let mut f = wrestle()?;
        f.step([hold(8), NONE]);
        f.step([hold(9), NONE]);
        for _ in 0..30 {
            f.step([hold(8), NONE]);
        }
        assert!(f.pair.is_some());
        f.step([NONE; 2]);
        assert!(f.pair.is_none() && f.players.iter().all(|p| p.state == State::Idle));
        let mut f = wrestle()?;
        let low = Pad { down: true, ..hold(8) };
        f.step([hold(8), low]);
        f.step([hold(9), low]);
        for _ in 0..40 {
            f.step([hold(8), low]);
            assert!(f.pair.is_none());
        }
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
            f.step([hold(if i == 30 { 9 } else { 8 }), NONE]);
            assert!(f.pair.is_none() || f.ended == 0);
        }
        assert!(f.ended > 0 && f.winner == Some(0) && f.verdict() == "PERFECT");
        assert_eq!(f.players[1].state, State::Down);
        Ok(())
    }
}
