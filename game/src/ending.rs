//! What comes after a set that one has won: its last ticks once more from another side, and after the last set of a
//! match whom it belongs to, alone in a pose (0x8001797c of SLPM-86033, states 11 and 12).
use crate::rules::fight::{
    after::{Moment, Posture},
    camera::back_off,
    Fight,
};
use anyhow::Result;
use glam::Vec3;
use ok_tobal2_converter::{
    roster,
    shots::{self, Shot, Shots, Stand},
};
use std::{collections::VecDeque, path::Path};

/// So many ticks are kept, and so many of them are shown (0x80079984). A shorter fight is shown from its start.
const TAPE: usize = 255;
const SHOWN: usize = 165;
/// Ticks one who has lost is seen, and how long the winner still is after the camera has stopped.
const LOST: usize = 320;
const REST: usize = 30;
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
    },
}

#[derive(Default)]
pub struct Ending {
    /// Empty in a pak that is older than these.
    shots: Shots,
    /// Which shot a replay, a winner and one who lost has, and which pose the last one. Each time it is the next one.
    turns: [usize; 4],
    tape: VecDeque<[Moment; 2]>,
    scene: Option<Scene>,
    stand: Option<Stand>,
}
impl Ending {
    pub fn load(root: &Path) -> Result<Self> {
        let path = root.join(shots::FILE);
        let shots = if kumite_fs::exists(&path) { Shots::read(&kumite_fs::read(&path)?)? } else { Shots::default() };
        Ok(Self { shots, ..Self::default() })
    }
    pub fn clear(&mut self) {
        self.tape.clear();
        (self.scene, self.stand) = (None, None);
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
    pub fn replay(&mut self, f: &mut Fight) {
        if self.tape.len() == TAPE {
            self.tape.drain(..TAPE - SHOWN);
        }
        self.turn(0, self.shots.pair.len());
        self.scene = Some(Scene::Replay { tick: 0 });
        self.look(f);
    }
    /// One is alone from now on: `which` is the pose of a winner.
    pub fn alone(&mut self, root: &Path, f: &mut Fight, who: usize, won: bool, which: usize) -> Result<()> {
        if won {
            self.turn(1, self.shots.winner.len());
        } else {
            self.turn(2, self.shots.pair.len());
            self.turn(3, 4);
        }
        let p = &mut f.players[who];
        p.pose();
        let mut posture = Posture::load(root, p, won, if won { which } else { self.turns[3] })?;
        if let Some(posture) = &mut posture {
            posture.step(p);
        }
        let fine = finer(root, p.model).is_some();
        self.scene = Some(Scene::Alone { who, won, posture, fine, tick: 0 });
        self.look(f);
        Ok(())
    }
    /// One tick. False if it is over.
    pub fn step(&mut self, f: &mut Fight) -> bool {
        let shot = self.around(true).map_or(0, Vec::len);
        match &mut self.scene {
            None => return false,
            Some(Scene::Replay { tick }) => {
                *tick += 1;
                if *tick >= self.tape.len() {
                    return false;
                }
            }
            Some(Scene::Alone { who, won, posture, tick, .. }) => {
                *tick += 1;
                if *tick >= if *won && shot > 0 { shot + REST } else { LOST } {
                    return false;
                }
                let p = &mut f.players[*who];
                match posture {
                    Some(posture) => posture.step(p),
                    None => p.preview(*tick as u32),
                }
            }
        }
        self.look(f);
        true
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
            Some(Scene::Alone { who, won, fine, tick, .. }) => {
                let (shot, p) = (self.around(*won), &f.players[*who]);
                at(shot, *tick).map(|[eye, target]| {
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
    use ok_pak_common::input::Pad;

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
        while e.step(&mut f) {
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
        assert_eq!((0..).take_while(|_| e.step(&mut f)).count(), 99);
        Ok(())
    }
    #[test]
    #[ignore = "requires OK_TOBAL2_EXPORT"]
    fn the_camera_ends_at_the_winners_head() -> Result<()> {
        let root = root()?;
        let mut f = fight(&root)?;
        let mut e = Ending::load(&root)?;
        for shot in 0..e.shots.winner.len() {
            e.alone(&root, &mut f, 1, true, shot % 4)?;
            let mut ticks = 1;
            while e.step(&mut f) {
                ticks += 1;
            }
            assert_eq!((e.view(), ticks), (View::Alone(1), 240 + REST));
            let target = Vec3::from_array(e.stand().context("no camera")?.target.map(f32::from));
            assert!(target.distance(f.players[1].head()) < 40., "{target}");
        }
        e.alone(&root, &mut f, 0, false, 0)?;
        assert_eq!((0..).take_while(|_| e.step(&mut f)).count(), LOST - 1);
        // One who has lost stays in the picture.
        let s = e.stand().context("no camera")?;
        let target = Vec3::from_array(s.target.map(f32::from));
        assert!(target.distance(f.players[0].base().with_y(1024.)) < 2., "{target}");
        Ok(())
    }
}
