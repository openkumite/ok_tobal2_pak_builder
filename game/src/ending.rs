//! What comes after a set that one has won: its last ticks once more from another side, and after the last set of a
//! match whom it belongs to, alone in a pose (0x8001797c of SLPM-86033, states 11 and 12).
use crate::rules::fight::{
    after::{Moment, Posture},
    camera::back_off,
    Fight,
};
use anyhow::Result;
use glam::Vec3;
use ok_pak_common::input::Pad;
use ok_tobal2_converter::{
    roster,
    shots::{self, Shot, Shots, Stand},
    sound,
};
use std::{collections::VecDeque, path::Path};

/// So many ticks are kept, and so many of them are shown (0x80079984). A shorter fight is shown from its start.
const TAPE: usize = 255;
const SHOWN: usize = 165;
/// Ticks one who has lost is seen, and how long the winner still is after the camera has stopped.
const LOST: usize = 320;
const REST: usize = 30;
/// How long one who has lost can think about going on, and how long it says that the game is over (0x80014510).
const CHOICE: usize = 959;
const OVER: usize = 192;
/// Of these ticks one is counted down.
const COUNT: usize = 96;
/// Ticks a winner dances (0x80018b18).
const DANCE: usize = 1600;
/// In the last ticks of a shot the camera turns to the winner's head.
const TURNS: usize = 128;
/// It does not come nearer to a body without a finer mesh, on the ground.
const NEAREST: f32 = 3072.;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum View {
    #[default]
    Fight,
    Replay,
    /// Who the match belongs to, or who has lost it, alone.
    Alone(usize),
}
/// What is asked behind one who has lost a tournament.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Asks {
    /// Whether to go on, and what is left of the time.
    Continue(usize),
    Over(usize),
}
impl Asks {
    pub fn count(ticks: usize) -> usize {
        ticks / COUNT
    }
}
/// What a winner does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Win {
    Pose(usize),
    /// The ten have one.
    Dance,
}
enum Scene {
    Replay {
        tick: usize,
    },
    Alone {
        who: usize,
        won: bool,
        posture: Option<Posture>,
        /// Its mesh is the finer one.
        fine: bool,
        tick: usize,
        dance: Option<Dance>,
    },
}
/// Around a winner who dances the camera goes where the pad says (0x8005b430).
struct Dance {
    song: usize,
    /// How far from the winner, from which side and from how high above.
    away: i32,
    yaw: i32,
    pitch: i32,
}
impl Dance {
    /// How high the middle of the picture is.
    const MIDDLE: f32 = 1024.;

    fn new(song: usize) -> Self {
        Self { song, away: 3072, yaw: 2048, pitch: 0 }
    }
    /// What L1 and R1 do there, high and low do here.
    fn turn(&mut self, pad: Pad) {
        let step = |more: bool, less: bool| i32::from(more) - i32::from(less);
        self.pitch = (self.pitch + 16 * step(pad.up, pad.down)).clamp(0, 768);
        self.yaw += 16 * step(pad.right, pad.left);
        self.away = (self.away + 128 * step(pad.buttons & 2 != 0, pad.buttons & 4 != 0)).clamp(3072, 7168);
    }
    /// It is behind what the pad says, and what it looks at too.
    fn seen(&self, base: Vec3, last: Option<Stand>) -> [Vec3; 2] {
        let [yaw, pitch] = [self.yaw, self.pitch].map(|a| a as f32 * std::f32::consts::TAU / 4096.);
        let target = base.with_y(Self::MIDDLE);
        let eye = target + self.away as f32 * Vec3::new(pitch.cos() * yaw.sin(), pitch.sin(), pitch.cos() * yaw.cos());
        let from = last.map_or([eye, target], |s| [s.eye, s.target].map(|p| Vec3::from_array(p.map(f32::from))));
        // (an eighth of the way in each tick, rounded down)
        [0, 1].map(|i| from[i] + (([eye, target][i] - from[i]) / 8.).floor())
    }
}

#[derive(Default)]
pub struct Ending {
    /// Empty in a pak that is older than these.
    shots: Shots,
    /// Which shot a replay, a winner and one who lost has, which pose the last one, and which shot a throw has. Each
    /// time it is the next one.
    turns: [usize; 5],
    tape: VecDeque<[Moment; 2]>,
    scene: Option<Scene>,
    stand: Option<Stand>,
    throw: Option<Throw>,
    asks: Option<Asks>,
}
/// The camera of a long throw: what it looks at, and from where.
struct Throw {
    tick: usize,
    seen: Option<[Vec3; 2]>,
}
impl Ending {
    pub fn load(root: &Path) -> Result<Self> {
        let path = root.join(shots::FILE);
        let shots = if kumite_fs::exists(&path) { Shots::read(&kumite_fs::read(&path)?)? } else { Shots::default() };
        Ok(Self { shots, ..Self::default() })
    }
    pub fn clear(&mut self) {
        self.tape.clear();
        (self.scene, self.stand, self.throw, self.asks) = (None, None, None, None);
    }
    pub fn record(&mut self, f: &Fight) {
        if self.tape.len() == TAPE {
            self.tape.pop_front();
        }
        self.tape.push_back(f.players.each_ref().map(|p| p.moment()));
    }
    pub fn view(&self) -> View {
        match self.scene {
            None => View::Fight,
            Some(Scene::Replay { .. }) => View::Replay,
            Some(Scene::Alone { who, .. }) => View::Alone(who),
        }
    }
    /// Whether one is alone who has won.
    pub fn won(&self) -> bool {
        matches!(self.scene, Some(Scene::Alone { won: true, .. }))
    }
    /// The song of a dance.
    pub fn dance(&self) -> Option<usize> {
        match &self.scene {
            Some(Scene::Alone { dance: Some(dance), .. }) => Some(dance.song),
            _ => None,
        }
    }
    pub fn asks(&self) -> Option<Asks> {
        self.asks
    }
    pub fn ask(&mut self) {
        self.asks = Some(Asks::Continue(CHOICE));
    }
    pub fn give_up(&mut self) {
        self.asks = Some(Asks::Over(OVER));
    }
    /// The time runs faster.
    pub fn hurry(&mut self) {
        if let Some(Asks::Continue(left)) = &mut self.asks {
            *left &= !63;
        }
    }
    /// One tick of the time to choose. None: there is none left.
    pub fn count(&mut self, f: &mut Fight) -> Option<Asks> {
        self.go_on(f);
        self.look(f);
        let (Asks::Continue(left) | Asks::Over(left)) = self.asks.as_mut()?;
        *left = left.checked_sub(1)?;
        self.asks
    }
    /// For how long one has been alone.
    pub fn tick(&self) -> usize {
        match self.scene {
            Some(Scene::Alone { tick, .. }) => tick,
            _ => 0,
        }
    }
    pub fn stand(&self) -> Option<Stand> {
        self.stand
    }
    /// The next one of so many.
    fn turn(&mut self, i: usize, of: usize) {
        self.turns[i] = (self.turns[i] + 1) % of.max(1);
    }
    /// The camera around one who is alone. It sees one who has lost as it does two in a replay (0x8005b1c4).
    fn around(&self, won: bool) -> Option<&Shot> {
        if won {
            self.shots.winner.get(self.turns[1])
        } else {
            self.shots.pair.get(self.turns[2])
        }
    }
    /// The camera goes around those of whom one throws the other, if that takes long (0x8005e4ac).
    pub fn around_throw(&mut self, f: &mut Fight) {
        let Some(throw) = &mut self.throw else {
            if !self.shots.pair.is_empty() && f.spectacular() {
                self.turn(4, self.shots.pair.len());
                self.throw = Some(Throw { tick: 0, seen: None });
            }
            return;
        };
        if !f.engaged() {
            if let Some([eye, target]) = throw.seen {
                f.eye.take(eye, target);
                f.look(f.eye.yaw());
            }
            (self.throw, self.stand) = (None, None);
            return;
        }
        let shot = &self.shots.pair[self.turns[4]];
        let Some(s) = shot.get(throw.tick % shot.len().max(1)) else { return };
        throw.tick += 1;
        let middle = (f.players[0].base() + f.players[1].base()) / 2.;
        let mut now = [Vec3::from_array(s.eye.map(f32::from)) + middle.with_y(0.), middle];
        let last = throw.seen.unwrap_or(now);
        if throw.seen.is_some() {
            now = [0, 1].map(|i| last[i].lerp(now[i], 1. / 8.));
        }
        now[0] = back_off(now, last, f.players.each_ref().map(|p| p.middle()));
        now[0].y = now[0].y.max(now[1].y);
        throw.seen = Some(now);
        let [eye, target] = now.map(|p| p.round().to_array().map(|v| v as i16));
        self.stand = Some(Stand { eye, target });
    }
    pub fn replay(&mut self, f: &mut Fight) {
        self.throw = None;
        if self.tape.len() == TAPE {
            self.tape.drain(..TAPE - SHOWN);
        }
        self.turn(0, self.shots.pair.len());
        self.scene = Some(Scene::Replay { tick: 0 });
        self.look(f);
    }
    /// One is alone from now on: `which` is the pose of a winner.
    pub fn alone(&mut self, root: &Path, f: &mut Fight, who: usize, won: bool, which: Win) -> Result<()> {
        if won {
            self.turn(1, self.shots.winner.len());
        } else {
            self.turn(2, self.shots.pair.len());
            self.turn(3, 4);
        }
        let p = &mut f.players[who];
        p.pose();
        let dance = sound::dance(p.pick.slot).filter(|_| won && which == Win::Dance);
        let mut posture = match (dance, which) {
            (Some((action, _)), _) => Posture::action(root, p, true, action)?,
            (None, Win::Pose(which)) if won => Posture::load(root, p, true, which)?,
            _ => Posture::load(root, p, won, self.turns[3])?,
        };
        if let Some(posture) = &mut posture {
            posture.step(p);
        }
        let fine = finer(root, p.model).is_some();
        self.scene = Some(Scene::Alone { who, won, posture, fine, tick: 0, dance: dance.map(|d| Dance::new(d.1)) });
        self.stand = None;
        self.look(f);
        Ok(())
    }
    /// One tick. False if it is over.
    pub fn step(&mut self, f: &mut Fight, pad: Pad) -> bool {
        let shot = self.around(true).map_or(0, Vec::len);
        match &mut self.scene {
            None => return false,
            Some(Scene::Replay { tick }) => {
                *tick += 1;
                if *tick >= self.tape.len() {
                    return false;
                }
            }
            Some(Scene::Alone { won, tick, dance, .. }) => {
                let ticks = match dance {
                    Some(_) => DANCE,
                    None if *won && shot > 0 => shot + REST,
                    None => LOST,
                };
                if *tick + 1 >= ticks {
                    return false;
                }
                if let Some(dance) = dance {
                    dance.turn(pad);
                }
                self.go_on(f);
            }
        }
        self.look(f);
        true
    }
    /// One tick of whoever is alone.
    fn go_on(&mut self, f: &mut Fight) {
        if let Some(Scene::Alone { who, posture, tick, .. }) = &mut self.scene {
            *tick += 1;
            let p = &mut f.players[*who];
            match posture {
                Some(posture) => posture.step(p),
                None => p.preview(*tick as u32),
            }
        }
    }
    /// Show what there is in this tick, and put the camera to where its shot has it.
    fn look(&mut self, f: &mut Fight) {
        let at = |shot: Option<&Shot>, tick: usize| shot.and_then(|s| s.get(tick).or(s.last())).map(|s| [s.eye, s.target].map(|p| Vec3::from_array(p.map(f32::from))));
        let over = |base: Vec3| Vec3::new(base.x, 0., base.z);
        let seen = match &self.scene {
            None => None,
            Some(Scene::Replay { tick }) => {
                for (p, m) in f.players.iter_mut().zip(&self.tape[*tick]) {
                    p.relive(m);
                }
                at(self.shots.pair.get(self.turns[0]), *tick).map(|both| {
                    let base = over((f.players[0].base() + f.players[1].base()) / 2.);
                    let shot = both.map(|p| base + p);
                    let last = self.stand.filter(|_| *tick > 0).map_or(shot, |s| [s.eye, s.target].map(|p| Vec3::from_array(p.map(f32::from))));
                    [back_off(shot, last, f.players.each_ref().map(|p| p.middle())), shot[1]]
                })
            }
            Some(Scene::Alone { who, dance: Some(dance), .. }) => Some(dance.seen(over(f.players[*who].base()), self.stand)),
            Some(Scene::Alone { who, won, fine, tick, .. }) => {
                let (shot, p) = (self.around(*won), &f.players[*who]);
                // (around one who has lost it goes on and on: 0x8005bcec)
                let now = if *won { *tick } else { *tick % shot.map_or(1, |s| s.len().max(1)) };
                at(shot, now).map(|[eye, target]| {
                    let out = eye.with_y(0.).length();
                    let away = if *won && !*fine && out > 0. && out < NEAREST { NEAREST / out } else { 1. };
                    let base = over(p.base());
                    let (eye, mut target) = (base + eye * Vec3::new(away, 1., away), base + target);
                    let late = (*tick + TURNS).saturating_sub(shot.map_or(0, Vec::len)).min(TURNS);
                    if *won {
                        target = target.lerp(p.head(), late as f32 / TURNS as f32);
                    }
                    [eye, target]
                })
            }
        };
        self.stand = seen.map(|both| {
            let [eye, target] = both.map(|p| p.round().to_array().map(|v| v as i16));
            Stand { eye, target }
        });
    }
}
/// The mesh of a winner, if the pak has another one for that.
pub fn finer(root: &Path, model: usize) -> Option<usize> {
    roster::finer(model).filter(|id| kumite_fs::exists(&root.join(format!("parts/{id:04}_000.bin"))))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::fight::Pick;
    use anyhow::Context;

    fn fight(root: &Path) -> Result<Fight> {
        Fight::matchup(root, [Pick::first(0), Pick::first(1)])
    }
    fn root() -> Result<std::path::PathBuf> {
        Ok(std::env::var_os("OK_TOBAL2_EXPORT").context("disc")?.into())
    }
    #[test]
    #[ignore = "requires OK_TOBAL2_EXPORT"]
    fn the_last_ticks_of_a_set_are_seen_again() -> Result<()> {
        let root = root()?;
        let mut f = fight(&root)?;
        let mut e = Ending::load(&root)?;
        let walk = Pad { right: true, ..Pad::default() };
        let mut places = vec![];
        for _ in 0..300 {
            f.step([walk, Pad::default()]);
            e.record(&f);
            places.push(f.players[0].pos);
        }
        e.replay(&mut f);
        let mut again = vec![f.players[0].pos];
        assert_eq!(e.view(), View::Replay);
        while e.step(&mut f, Pad::default()) {
            again.push(f.players[0].pos);
            let s = e.stand().context("no camera")?;
            assert!(s.eye[1] > 0 && s.eye != s.target);
        }
        assert_eq!(again, places[300 - SHOWN..]);
        // A short one is seen from its start.
        e.clear();
        assert_eq!((e.view(), e.stand()), (View::Fight, None));
        (0..100).for_each(|_| e.record(&f));
        e.replay(&mut f);
        assert_eq!((0..).take_while(|_| e.step(&mut f, Pad::default())).count(), 99);
        Ok(())
    }
    #[test]
    #[ignore = "requires OK_TOBAL2_EXPORT"]
    fn the_camera_goes_around_a_long_throw() -> Result<()> {
        let root = root()?;
        let mut f = Fight::matchup(&root, [Pick::first(8), Pick::first(1)])?;
        let mut e = Ending::load(&root)?;
        let guard = Pad { buttons: 8, ..Pad::default() };
        let mut views = vec![];
        for tick in 0..900 {
            // Near enough it grabs with guard and the middle attack, and throws with both once more.
            let near = f.players[0].pos.distance(f.players[1].pos) < 900.;
            let pad = match tick % 12 {
                _ if !near && !f.held() => Pad { right: true, ..Pad::default() },
                0..6 => guard,
                _ => Pad { buttons: 9, ..Pad::default() },
            };
            let long = f.engaged();
            f.step([pad, Pad::default()]);
            e.around_throw(&mut f);
            if let Some(s) = e.stand() {
                assert!(f.engaged());
                assert!(s.eye[1] >= s.target[1]);
                views.push(s);
            } else if long && !views.is_empty() {
                // The camera of the fight goes on from there.
                let from = Vec3::from_array(views.last().unwrap().eye.map(f32::from));
                assert!(f.eye.at().distance(from) < 40., "{} {from}", f.eye.at());
                break;
            }
        }
        assert!(views.len() >= 100, "{}", views.len());
        // It jumps there, and then moves without a jump.
        let jump = |a: &Stand, b: &Stand| (0..3).map(|i| (i32::from(a.eye[i]) - i32::from(b.eye[i])).abs()).max();
        assert!(views.windows(2).all(|v| jump(&v[0], &v[1]) < Some(900)));
        Ok(())
    }
    #[test]
    #[ignore = "requires OK_TOBAL2_EXPORT"]
    fn the_camera_ends_at_the_winners_head() -> Result<()> {
        let root = root()?;
        let mut f = fight(&root)?;
        let mut e = Ending::load(&root)?;
        for shot in 0..e.shots.winner.len() {
            e.alone(&root, &mut f, 1, true, Win::Pose(shot % 4))?;
            let mut ticks = 1;
            while e.step(&mut f, Pad::default()) {
                ticks += 1;
            }
            assert_eq!((e.view(), ticks), (View::Alone(1), 240 + REST));
            let target = Vec3::from_array(e.stand().context("no camera")?.target.map(f32::from));
            assert!(target.distance(f.players[1].head()) < 40., "{target}");
        }
        e.alone(&root, &mut f, 0, false, Win::Pose(0))?;
        assert_eq!((0..).take_while(|_| e.step(&mut f, Pad::default())).count(), LOST - 1);
        // One who has lost stays in the picture.
        let s = e.stand().context("no camera")?;
        let target = Vec3::from_array(s.target.map(f32::from));
        assert!(target.distance(f.players[0].base().with_y(1024.)) < 2., "{target}");
        // The camera goes on around them for the fifteen seconds they can think about it, and as long as it is over.
        e.ask();
        let first = e.count(&mut f);
        assert_eq!((first, Asks::count(958), Asks::count(95)), (Some(Asks::Continue(958)), 9, 0));
        let seen = e.stand();
        assert_eq!((0..255).filter(|_| e.count(&mut f).is_none()).count(), 0);
        assert_eq!(e.stand(), seen);
        e.hurry();
        assert_eq!(e.asks(), Some(Asks::Continue(640)));
        assert_eq!((0..).take_while(|_| e.count(&mut f).is_some()).count(), 640);
        e.give_up();
        assert_eq!((0..).take_while(|_| e.count(&mut f).is_some()).count(), OVER);
        e.clear();
        assert_eq!(e.asks(), None);
        Ok(())
    }
    #[test]
    #[ignore = "requires OK_TOBAL2_EXPORT"]
    fn the_ten_dance_and_the_pad_turns_the_camera() -> Result<()> {
        let root = root()?;
        let away = |e: &Ending| -> Result<Vec3> {
            let s = e.stand().context("no camera")?;
            Ok(Vec3::from_array(s.eye.map(f32::from)) - Vec3::from_array(s.target.map(f32::from)))
        };
        for slot in 0..10 {
            let mut f = Fight::matchup(&root, [Pick::first(slot), Pick::first(1)])?;
            let mut e = Ending::load(&root)?;
            e.alone(&root, &mut f, 0, true, Win::Dance)?;
            assert!(e.dance().is_some_and(|song| (20..=22).contains(&song)), "{slot}");
            // It begins in front of the winner.
            assert!(away(&e)?.distance(Vec3::NEG_Z * 3072.) < 2., "{slot} {}", away(&e)?);
            let (mut ticks, mut poses) = (1, vec![]);
            let pad = Pad { up: true, right: true, buttons: 2, ..Pad::default() };
            while e.step(&mut f, if ticks < 200 { pad } else { Pad::default() }) {
                ticks += 1;
                poses.push(f.players[0].pose.points[2]);
                assert!(e.stand().is_some_and(|s| s.eye[1] >= s.target[1]));
                if ticks == 300 {
                    let away = away(&e)?;
                    assert!((away.length() - 7168.).abs() < 16., "{slot} {away}");
                    assert!((away.y / away.length() - (768. / 4096. * std::f32::consts::TAU).sin()).abs() < 0.01, "{slot} {away}");
                }
            }
            assert_eq!(ticks, DANCE, "{slot}");
            // Five clips or six, and then the last pose stays.
            let last = poses.windows(2).rposition(|p| p[0].distance(p[1]) > 4.).context("no dance")?;
            assert!((1100..1500).contains(&last), "{slot} {last}");
        }
        // Mufu, who is a boss, does not.
        let mut f = Fight::matchup(&root, [Pick::first(10), Pick::first(1)])?;
        let mut e = Ending::load(&root)?;
        e.alone(&root, &mut f, 0, true, Win::Dance)?;
        assert_eq!(e.dance(), None);
        Ok(())
    }
}
