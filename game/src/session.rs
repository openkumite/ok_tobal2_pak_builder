//! Rules which apply around a fight. Replay stores both players' actual
//! inputs, including neutral and held frames.
use super::menu::{adventure::Panel, Menu, Mode};
use crate::rules::fight::hop::JUMP;
use crate::rules::fight::SECOND;
use crate::rules::fight::{
    mind::{Bout, Foe},
    missile,
};
use crate::rules::{
    fight::Fight,
    quest::{board, items, Replay, CLOCK},
};
use kumite_sdk::Key;
use ok_pak_common::input::Pad;

fn encode(p: Pad) -> u8 {
    (p.buttons & 15) << 4 | u8::from(p.left) | u8::from(p.right) << 1 | u8::from(p.up) << 2 | u8::from(p.down) << 3
}
fn decode(b: u8) -> Pad {
    Pad { buttons: b >> 4, left: b & 1 != 0, right: b & 2 != 0, up: b & 4 != 0, down: b & 8 != 0, start: false }
}
/// The jump buttons of both pads, a bit each.
fn springs(pads: &[Pad; 2]) -> u8 {
    pads.iter().enumerate().fold(0, |all, (i, p)| all | u8::from(p.buttons & JUMP != 0) << i)
}
fn demo_pad(word: u16) -> Pad {
    use ok_pak_common::input::console::*;
    let has = |bit: u16| u8::from(word & bit != 0);
    Pad {
        left: word & LEFT != 0,
        right: word & RIGHT != 0,
        up: word & UP != 0,
        down: word & DOWN != 0,
        // (the two together are no spell there)
        buttons: (has(SQUARE) & !has(TRIANGLE)) | has(TRIANGLE) << 1 | has(CROSS) << 2 | has(R1) << 3 | if has(L1) == 1 { JUMP } else { 0 },
        start: false,
    }
}
#[derive(Default)]
pub struct Round {
    tape: Vec<u16>,
    /// When the jump buttons of both changed, and which are down since.
    jumps: Vec<(u32, u8)>,
    index: usize,
    pub captured: bool,
    pub combo: u16,
    pub damage: i32,
    pub total: i32,
    last_hit: Option<u32>,
    pub input: Pad,
}
impl Round {
    pub fn start(&mut self, f: &mut Fight, m: &Menu) {
        *self = Self::default();
        f.sudden = matches!(m.mode, Mode::Tournament | Mode::Vs) && m.sudden;
        let mut hp = m.starting_hp;
        f.limit = match m.mode {
            Mode::Replay => m.progress.replay.as_ref().map_or(0, |r| {
                hp = r.health;
                f.sudden = r.sudden;
                r.limit
            }),
            Mode::Quest => {
                f.players.iter_mut().for_each(|p| p.indoors = true);
                let hero = m.progress.quest.as_ref().filter(|q| q.levels());
                f.quest = hero.map(|q| q.pack.clone());
                f.quest.iter_mut().for_each(|p| p.said = Default::default());
                // (it keeps the size it walked in with)
                f.players[0].grown = hero.map_or(1., |q| q.pack.status.bulk());
                f.rival = hero.and_then(|q| Some(items::Rival::dressed(items::enemy(m.picks[1].slot)?, q.worn)));
                0
            }
            Mode::Training => 0,
            Mode::Demo => 60 * SECOND,
            _ => u32::from(CLOCK[m.progress.clock]) * SECOND,
        };
        f.training = m.training();
        f.wins = m.wins;
        f.sets = if matches!(m.mode, Mode::Tournament | Mode::Vs) { m.progress.rounds } else { 0 };
        for (p, hp) in f.players.iter_mut().zip(hp) {
            (p.hp, p.trail) = (hp, hp);
        }
        // Both begin where they are on the floor, and the hero goes on with what he does (0x8008d2a4).
        if let (Mode::Quest, Some(q), Some(field)) = (m.mode, &m.progress.quest, &m.adventure.field)
            && let Some(site) = field.sites.get(usize::from(q.cell))
        {
            let from = |at: [i32; 2]| glam::Vec2::from_array([0, 1].map(|i| (at[i] - m.adventure.anchor[i]) as f32));
            let [hero, foe] = &mut f.players;
            (hero.pos, foe.pos) = (from(q.pos), from(site.at));
            hero.face = glam::Vec2::from_array(q.face.map(|v| v as f32)).normalize_or(glam::Vec2::NEG_Y);
            foe.face = (hero.pos - foe.pos).normalize_or(-hero.face);
            hero.free = Some(m.adventure.eye.yaw);
        }
    }
    /// A key for the bag, which opens in a fight too, while that goes on (0x800a3ff0). False if it is for something else.
    pub fn key(f: &mut Fight, m: &mut Menu, key: Key) -> bool {
        let closed = m.adventure.panel == Panel::Walk;
        if m.mode != Mode::Quest || f.ended != 0 || f.quest.is_none() || (closed && key != Key::Back) {
            return false;
        }
        if closed {
            m.adventure.panel(Panel::Status);
            return true;
        }
        // (what is put down lies where the hero is now)
        leave(f, m);
        let Some(q) = &mut m.progress.quest else { return false };
        if let Some(stats) = &f.quest {
            q.pack.after(stats);
        }
        q.hp = f.players[0].hp.max(0) as u16;
        m.field_key(key);
        let (panel, Some(q)) = (m.adventure.panel, &mut m.progress.quest) else { return true };
        if panel == Panel::Rest {
            m.adventure.panel(Panel::Status);
            q.pack.said.hear(board::REFUSED);
        }
        f.players[0].hp = q.hp.into();
        let pack = q.pack.clone();
        q.pack.said = Default::default();
        f.quest = Some(pack);
        true
    }
    pub fn step(&mut self, f: &mut Fight, m: &mut Menu, mut input: [Pad; 2]) {
        if f.quest.is_some() && m.adventure.panel != Panel::Walk {
            input[0] = Pad::default();
            if f.ended != 0 {
                m.adventure.panel(Panel::Walk);
            }
        }
        if f.ended != 0 {
            // (the last blow throws no one through a wall)
            let pad = if m.mode == Mode::Quest { input[0] } else { Pad::default() };
            advance(f, m, [pad, Pad::default()]);
            if m.mode == Mode::Quest && f.winner == Some(0) {
                leave(f, m);
            }
            listen(f, m);
            return;
        }
        let difficulty = m.progress.difficulty;
        if m.mode == Mode::Quest {
            f.look(m.adventure.eye.yaw);
        }
        match m.mode {
            Mode::Tournament => input[1] = f.cpu(1, Foe { level: difficulty, bout: Bout::Round(m.round) }),
            Mode::Quest => {
                input[1] = f.cpu(1, Foe { level: difficulty, bout: Bout::Quest });
                if let Some(q) = &mut m.progress.quest
                    && f.quest.is_none()
                {
                    q.pack.other_ticks = q.pack.other_ticks.saturating_add(1);
                }
                if let Some(q) = &m.progress.quest {
                    f.handle(&q.pack, &mut input[0]);
                }
                let hero = &mut f.players[0];
                hero.free = hero.free.map(|_| m.adventure.eye.yaw);
            }
            Mode::Training => {
                input[1] = match m.dummy {
                    0 => Pad::default(),
                    1 => Pad { buttons: 8, ..Pad::default() },
                    2 => f.cpu(1, Foe { level: difficulty, bout: Bout::Training }),
                    3 => input[1],
                    4 => Pad { down: true, buttons: 8, ..Pad::default() },
                    // (it guards for a second after a hit)
                    5 => Pad { buttons: if self.last_hit.is_some_and(|at| f.ticks - at < SECOND) { 8 } else { 0 }, ..Pad::default() },
                    6 => Pad { buttons: if f.ticks % 90 < 12 { JUMP } else { 0 }, ..Pad::default() },
                    n => Pad { buttons: if f.ticks.is_multiple_of(60) { [2, 1, 4][(n - 7) % 3] } else { 0 }, ..Pad::default() },
                };
                self.input = input[0];
            }
            Mode::Vs => {
                if self.tape.len() <= 36000 {
                    let jumps = springs(&input);
                    if self.jumps.last().map_or(0, |j| j.1) != jumps {
                        self.jumps.push((self.tape.len() as u32, jumps));
                    }
                    self.tape.push(u16::from_le_bytes(input.map(encode)));
                }
            }
            Mode::Demo => {
                let Some(pair) = m.demo.get(self.index) else {
                    m.progress.finish_demo();
                    m.dirty = true;
                    m.leave();
                    return;
                };
                input = pair.map(demo_pad);
                if let Some(&heading) = m.seen.get(self.index) {
                    f.look(heading.into());
                }
                self.index += 1;
            }
            Mode::Replay => {
                let Some(word) = m.progress.replay.as_ref().and_then(|r| r.frames.get(self.index)) else {
                    m.leave();
                    return;
                };
                input = word.to_le_bytes().map(decode);
                let jumps = m.progress.replay.as_ref().and_then(|r| r.jumps.iter().rev().find(|j| j.0 as usize <= self.index)).map_or(0, |j| j.1);
                for (i, p) in input.iter_mut().enumerate() {
                    p.buttons |= (jumps >> i & 1) * JUMP;
                }
                self.index += 1;
            }
        }
        let hits = f.hits[0];
        let stunned = f.players[1].stun > 0;
        if f.ended == 0 {
            m.tick();
        }
        advance(f, m, input);
        if let (Mode::Quest, Some(q)) = (m.mode, &mut m.progress.quest) {
            m.dirty |= f.finish(&mut q.pack);
        }
        listen(f, m);
        // What the hero throws can meet what lay in the room before the fight.
        if let (Mode::Quest, Some(q), Some(pack)) = (m.mode, &mut m.progress.quest, &f.quest) {
            let origin = m.adventure.anchor;
            for (item, at) in &mut q.litter {
                let at = glam::Vec3::new((at[0] - origin[0]) as f32, missile::REST, (at[1] - origin[1]) as f32);
                m.dirty |= f.missiles.mix(0, at, item, pack);
            }
        }
        if m.training() && f.hits[0] != hits {
            let follow = stunned || self.last_hit.is_some_and(|at| f.ticks - at <= 14);
            self.damage = f.damage[0];
            self.total = if follow { self.total + self.damage } else { self.damage };
            self.combo = if follow { self.combo.saturating_add(1) } else { 1 };
            self.last_hit = Some(f.ticks);
        }
        if f.ended == 0 {
            return;
        }
        let p = &mut m.progress;
        match m.mode {
            Mode::Quest => {
                if let (Some(q), Some(stats)) = (&mut p.quest, &f.quest) {
                    q.pack.after(stats);
                }
                let enemy = m.picks[1].slot;
                if f.winner == Some(0) {
                    let hp = f.players[0].hp;
                    let anchor = m.adventure.anchor;
                    let place = |x: f32, z: f32| {
                        let field = m.adventure.field.as_ref()?;
                        let at = [anchor[0] + x.round() as i32, anchor[1] + z.round() as i32];
                        field.settle(at, field.height(anchor)).map(|to| to.0)
                    };
                    let [winner, loser] = f.players.each_ref().map(|p| place(p.pos.x, p.pos.y));
                    let at = Some(loser.unwrap_or(anchor));
                    // The hero goes on from where the fight ended, and what missed lies there.
                    if let Some(q) = p.quest.as_mut().filter(|q| !q.boss()) {
                        q.pos = winner.unwrap_or(q.pos);
                        for p in f.missiles.all() {
                            let at = place(p.pos.x, p.pos.z).unwrap_or(anchor);
                            q.litter.extend(p.thing.map(|t| (t.item, at)));
                        }
                    }
                    if let (Some(q), Some(rival)) = (&mut p.quest, &f.rival) {
                        q.worn = rival.gems();
                    }
                    if let Some(before) = f.capture_hp {
                        self.captured = p.capture(enemy, before, hp, at);
                    }
                    if !self.captured {
                        p.victory(enemy, hp, at);
                    }
                } else if let Some(q) = p.quest.as_mut() {
                    q.fail();
                }
            }
            Mode::Vs if self.tape.len() <= 36000 => {
                p.save_replay(Replay {
                    arena: m.arena,
                    slots: m.picks.map(|a| a.slot),
                    costumes: m.picks.map(|a| a.alternate),
                    frames: std::mem::take(&mut self.tape),
                    jumps: std::mem::take(&mut self.jumps),
                    limit: f.limit,
                    health: m.starting_hp,
                    sudden: f.sudden,
                });
            }
            Mode::Demo => p.finish_demo(),
            _ => return,
        }
        m.dirty = true;
    }
}
/// What there is to say about the items of both.
fn listen(f: &mut Fight, m: &mut Menu) {
    if let Some(pack) = &mut f.quest {
        m.adventure.board.take(&mut pack.said, false);
    }
    if let Some(rival) = &mut f.rival {
        m.adventure.board.take(rival.said(), true);
    }
}
/// Where the hero goes on after a fight: where he is then.
fn leave(f: &Fight, m: &mut Menu) {
    let hero = &f.players[0];
    let Some(q) = m.progress.quest.as_mut().filter(|q| !q.boss()) else { return };
    let at = [0, 1].map(|i| m.adventure.anchor[i] + hero.pos[i].round() as i32);
    if let Some(field) = &m.adventure.field
        && let Some((at, _)) = field.settle(at, field.height(m.adventure.anchor))
    {
        q.pos = at;
        q.face = (hero.face * 4096.).to_array().map(|v| v.round() as i32);
    }
}
/// One tick of a fight. The walls of a Quest room push fighters too (0x8009e898).
fn advance(f: &mut Fight, m: &Menu, input: [Pad; 2]) {
    let before = f.players.each_ref().map(|p| p.pos);
    let flown: Vec<_> = f.missiles.all().map(|p| p.pos).collect();
    f.step(input);
    if m.mode != Mode::Quest {
        return;
    }
    for (actor, old) in f.players.iter_mut().zip(before) {
        m.adventure.confine(actor, old);
    }
    m.adventure.bound(&mut f.missiles, &flown);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn replay_preserves_all_fight_buttons_and_directions() {
        for word in u16::MIN..=u16::MAX {
            assert_eq!(word, u16::from_le_bytes(word.to_le_bytes().map(decode).map(encode)));
        }
    }
}

#[cfg(test)]
mod match_tests {
    use super::super::menu::{Action, Screen};
    use super::*;
    use crate::rules::fight::catalog;
    use anyhow::{Context, Result};
    use kumite_sdk::Key;
    use std::path::PathBuf;
    #[test]
    #[ignore = "needs OK_TOBAL2_EXPORT"]
    fn original_demo_rotation_selects_both_outfits_and_all_stages() -> Result<()> {
        use crate::rules::quest::STAGES;
        let root = PathBuf::from(std::env::var_os("OK_TOBAL2_EXPORT").context("Tobal 2")?);
        let mut m = Menu::new(false);
        let mut arenas = std::collections::BTreeSet::new();
        let mut ticks = 0;
        for j in 0..106 {
            m.progress.demos = j;
            m.screen = Screen::Title;
            m.idle = 598;
            assert_eq!(m.attract(&root)?, Action::None);
            assert_eq!(m.attract(&root)?, Action::Load);
            assert_eq!(m.mode, Mode::Demo);
            let mut f = Fight::matchup(&root, m.picks)?;
            let mut r = Round::default();
            r.start(&mut f, &m);
            assert_eq!(f.players.each_ref().map(|p| p.hp), [256; 2]);
            ticks += m.demo.len();
            arenas.insert(m.arena);
            r.step(&mut f, &mut m, [Pad::default(); 2]);
            assert_eq!(r.index, 1);
            m.leave();
            assert_eq!(m.progress.demos, j);
        }
        assert_eq!(ticks, 156_656);
        assert_eq!(arenas, STAGES.into_iter().collect());
        Ok(())
    }
    /// What the original shows in its recorded fights at the last tick up to which ours goes the same way: the tick, the
    /// frames that both begin with, then the clip and the health of both.
    const ORIGINAL: [(usize, [usize; 2], [(u16, i32); 2]); 106] = [
        (21, [15, 17], [(1187, 256), (2131, 256)]),
        (28, [5, 21], [(71, 246), (7187, 256)]),
        (23, [15, 27], [(571, 219), (4702, 256)]),
        (55, [32, 37], [(298, 226), (5186, 256)]),
        (23, [17, 37], [(493, 238), (5657, 256)]),
        (34, [5, 15], [(135, 229), (1179, 256)]),
        (17, [17, 5], [(571, 219), (1546, 256)]),
        (17, [17, 37], [(2053, 256), (5178, 241)]),
        (32, [15, 17], [(40, 246), (2144, 256)]),
        (41, [5, 21], [(8, 256), (4, 241)]),
        (26, [15, 27], [(1196, 256), (71, 256)]),
        (20, [15, 21], [(72, 256), (84, 256)]),
        (33, [17, 37], [(2063, 238), (5657, 256)]),
        (14, [5, 15], [(1551, 256), (209, 256)]),
        (19, [17, 5], [(571, 219), (1546, 256)]),
        (17, [5, 27], [(571, 231), (4702, 256)]),
        (26, [17, 17], [(3655, 256), (670, 231)]),
        (19, [5, 21], [(249, 236), (7181, 256)]),
        (35, [15, 27], [(1171, 256), (4672, 256)]),
        (78, [15, 21], [(1196, 256), (7275, 236)]),
        (18, [17, 37], [(2053, 256), (5657, 239)]),
        (28, [5, 15], [(194, 228), (1057, 256)]),
        (42, [17, 17], [(2200, 256), (299, 234)]),
        (124, [15, 17], [(1177, 256), (57, 256)]),
        (42, [5, 21], [(764, 217), (7234, 256)]),
        (44, [15, 27], [(1160, 256), (162, 226)]),
        (11, [15, 21], [(209, 256), (7204, 256)]),
        (40, [17, 37], [(2139, 256), (5171, 256)]),
        (27, [5, 15], [(1546, 256), (571, 219)]),
        (98, [17, 17], [(2219, 256), (8, 256)]),
        (28, [5, 27], [(1655, 256), (4623, 256)]),
        (15, [15, 17], [(209, 256), (2057, 256)]),
        (28, [5, 21], [(71, 246), (7202, 256)]),
        (19, [15, 32], [(1190, 234), (4115, 256)]),
        (25, [5, 15], [(764, 236), (1196, 256)]),
        (26, [17, 37], [(2200, 256), (162, 234)]),
        (23, [5, 15], [(1655, 226), (1187, 256)]),
        (41, [17, 17], [(135, 226), (3647, 256)]),
        (40, [5, 27], [(1546, 256), (299, 219)]),
        (19, [17, 37], [(2204, 256), (299, 234)]),
        (40, [32, 21], [(764, 217), (7234, 256)]),
        (34, [5, 21], [(37, 241), (7202, 256)]),
        (28, [15, 32], [(1171, 256), (4255, 256)]),
        (64, [15, 21], [(249, 226), (7203, 256)]),
        (35, [17, 37], [(134, 241), (5171, 256)]),
        (35, [17, 17], [(162, 234), (3587, 256)]),
        (21, [5, 27], [(162, 219), (4702, 256)]),
        (11, [17, 37], [(2083, 256), (5138, 256)]),
        (16, [5, 27], [(1546, 256), (4715, 236)]),
        (30, [5, 15], [(1677, 256), (194, 236)]),
        (19, [17, 17], [(3656, 256), (2654, 256)]),
        (23, [5, 37], [(1675, 256), (78, 241)]),
        (38, [15, 21], [(71, 256), (7234, 256)]),
        (38, [17, 17], [(3693, 256), (2640, 240)]),
        (11, [5, 27], [(1546, 256), (4609, 256)]),
        (25, [27, 17], [(56, 256), (2677, 256)]),
        (18, [5, 37], [(764, 241), (5747, 256)]),
        (17, [5, 15], [(1546, 256), (1179, 219)]),
        (25, [17, 17], [(3684, 256), (2567, 256)]),
        (35, [5, 37], [(418, 244), (5657, 256)]),
        (45, [15, 27], [(1057, 256), (144, 256)]),
        (29, [17, 17], [(3684, 256), (2641, 256)]),
        (11, [5, 27], [(1546, 256), (4609, 256)]),
        (15, [27, 17], [(4624, 256), (2641, 256)]),
        (10, [5, 37], [(1537, 256), (753, 256)]),
        (24, [5, 27], [(1674, 256), (144, 256)]),
        (25, [17, 17], [(3759, 256), (325, 234)]),
        (37, [5, 27], [(139, 241), (4625, 256)]),
        (32, [5, 15], [(1557, 256), (78, 244)]),
        (33, [17, 17], [(3616, 256), (2639, 256)]),
        (43, [5, 27], [(1546, 256), (55, 231)]),
        (58, [17, 17], [(2646, 256), (134, 246)]),
        (18, [5, 37], [(71, 256), (5747, 256)]),
        (23, [17, 37], [(493, 238), (5657, 256)]),
        (36, [17, 5], [(418, 241), (1678, 256)]),
        (20, [21, 37], [(7245, 256), (55, 256)]),
        (33, [5, 15], [(135, 238), (1179, 256)]),
        (19, [17, 17], [(3656, 256), (2654, 256)]),
        (24, [15, 32], [(58, 256), (71, 256)]),
        (29, [5, 27], [(162, 219), (298, 219)]),
        (17, [17, 17], [(3666, 256), (486, 211)]),
        (20, [21, 37], [(7245, 256), (55, 256)]),
        (13, [17, 32], [(2072, 256), (85, 256)]),
        (45, [17, 5], [(83, 256), (299, 234)]),
        (20, [17, 17], [(3677, 256), (2654, 256)]),
        (34, [5, 27], [(139, 241), (4625, 256)]),
        (37, [5, 27], [(1549, 256), (4, 241)]),
        (23, [21, 37], [(571, 226), (5187, 256)]),
        (45, [17, 32], [(2140, 256), (4305, 256)]),
        (41, [17, 5], [(2139, 256), (55, 256)]),
        (47, [17, 17], [(3684, 256), (2594, 256)]),
        (23, [5, 27], [(1675, 256), (4, 241)]),
        (22, [5, 27], [(1655, 256), (4719, 256)]),
        (28, [27, 17], [(4671, 256), (2677, 256)]),
        (38, [17, 21], [(764, 226), (7234, 256)]),
        (30, [17, 27], [(2119, 256), (249, 220)]),
        (40, [17, 5], [(299, 219), (1546, 256)]),
        (38, [5, 27], [(1546, 256), (299, 231)]),
        (18, [17, 37], [(764, 241), (5747, 256)]),
        (24, [17, 17], [(571, 226), (2677, 256)]),
        (40, [5, 27], [(1546, 256), (299, 219)]),
        (4, [17, 27], [(11, 256), (4705, 256)]),
        (37, [15, 17], [(1173, 256), (298, 214)]),
        (65, [17, 21], [(3684, 256), (289, 226)]),
        (20, [17, 27], [(162, 219), (4702, 256)]),
        (34, [27, 17], [(71, 256), (3684, 256)]),
    ];
    #[test]
    #[ignore = "needs OK_TOBAL2_EXPORT"]
    fn recorded_fights_go_as_in_the_original() -> Result<()> {
        kumite_sdk::set_handler(|_| Some(vec![]));
        let root = PathBuf::from(std::env::var_os("OK_TOBAL2_EXPORT").context("Tobal 2")?);
        let data = std::fs::read(root.join(ok_tobal2_converter::replay::FILE))?;
        let demos = ok_tobal2_converter::replay::read(&data)?;
        assert_eq!(demos.len(), ORIGINAL.len());
        for (j, (d, (last, frames, want))) in demos.iter().zip(ORIGINAL).enumerate() {
            let mut f = Fight::matchup(&root, std::array::from_fn(|i| crate::rules::fight::Pick { slot: d.slots[i], alternate: d.alternate[i] }))?;
            f.limit = 60 * SECOND;
            (0..2).for_each(|k| f.players[k].place(frames[k]));
            for (pads, seen) in d.pads()?.into_iter().zip(d.headings()?).take(last + 1) {
                f.look(seen.into());
                f.step(pads.map(demo_pad));
            }
            // (what begins on this tick shows on the next one there)
            for (p, (id, hp)) in f.players.iter().zip(want).filter(|(p, _)| p.at() > 0) {
                assert_eq!((p.id, p.hp), (id, hp), "fight {j}, tick {last}");
            }
        }
        Ok(())
    }
    #[test]
    #[ignore = "needs OK_TOBAL2_EXPORT"]
    fn a_dummy_does_what_its_name_says() -> Result<()> {
        use super::super::menu::DUMMIES;
        kumite_sdk::set_handler(|_| Some(vec![]));
        let root = PathBuf::from(std::env::var_os("OK_TOBAL2_EXPORT").context("Tobal 2")?);
        let mut m = Menu::new(false);
        (m.mode, m.screen) = (Mode::Training, Screen::Battle);
        let mut seen = std::collections::BTreeMap::new();
        for name in ["STAND", "CROUCH", "JUMP", "HIGH", "MIDDLE", "LOW", "1 HIT"] {
            m.dummy = DUMMIES.iter().position(|n| *n == name).context(name)?;
            let mut f = Fight::matchup(&root, m.picks)?;
            let mut r = Round::default();
            r.start(&mut f, &m);
            f.players[0].pos = glam::Vec2::new(-700., 0.);
            f.players[1].pos = glam::Vec2::new(700., 0.);
            let (mut low, mut top, mut ids) = (f32::MAX, 0f32, std::collections::BTreeSet::new());
            for tick in 0..150 {
                let strikes = name == "1 HIT" && tick % 40 == 5;
                r.step(&mut f, &mut m, [Pad { buttons: u8::from(strikes), ..Pad::default() }, Pad::default()]);
                let p = &f.players[1];
                (low, top) = (low.min(p.pose.points[3].y), top.max(p.pose.points[0].y));
                ids.insert(p.id);
            }
            seen.insert(name, (low, top, ids));
        }
        let stands = seen["STAND"].clone();
        assert!(seen["CROUCH"].0 < stands.0 - 300. && seen["JUMP"].1 > stands.1 + 300.);
        let strikes: std::collections::BTreeSet<_> = ["HIGH", "MIDDLE", "LOW"].map(|n| seen[n].2.clone()).into_iter().collect();
        assert!(strikes.len() == 3 && !strikes.contains(&stands.2));
        assert!(seen["1 HIT"].2.contains(&58), "{:?}", seen["1 HIT"].2);
        Ok(())
    }
    #[test]
    #[ignore = "needs OK_TOBAL2_EXPORT"]
    fn save_and_play_back_a_round_without_new_inputs() -> Result<()> {
        let root = PathBuf::from(std::env::var_os("OK_TOBAL2_EXPORT").context("Tobal 2")?);
        let mut m = Menu::new(true);
        m.roster = catalog(&root)?;
        m.input(0, Key::Start);
        m.input(1, Key::Right);
        assert_eq!(m.input(1, Key::Start), Action::Load);
        let mut r = Round::default();
        let mut f = Fight::matchup(&root, m.picks)?;
        r.start(&mut f, &m);
        for _ in 0..5000 {
            let input = [0, 1].map(|i| f.cpu(i, Foe::usual(1)));
            r.step(&mut f, &mut m, input);
            if f.ended > 0 {
                break;
            }
        }
        assert_eq!(m.progress.replays, 1);
        assert_eq!(m.progress.watched, 0);
        let expected = (f.winner, f.hits, f.ticks, f.players.each_ref().map(|a| a.hp));
        let data = serde_json::to_vec(&m.progress)?;
        m.progress = serde_json::from_slice(&data)?;
        m.progress.sanitize();
        m.screen = Screen::Options;
        m.cursor = 1;
        assert_eq!(m.input(0, Key::Start), Action::Load);
        let mut f = Fight::matchup(&root, m.picks)?;
        r.start(&mut f, &m);
        for _ in 0..5000 {
            r.step(&mut f, &mut m, [Pad::default(); 2]);
        }
        assert_eq!((f.winner, f.hits, f.ticks, f.players.each_ref().map(|a| a.hp)), expected);
        assert_eq!(m.progress.watched, 1);
        assert_eq!(m.progress.replays, 1);
        Ok(())
    }
    /// A hero just inside the room of an opponent, in a dungeon.
    fn met(root: &std::path::Path) -> Result<Menu> {
        use crate::rules::quest::field::{Event, Place};
        let mut m = Menu::new(false);
        m.roster = catalog(root)?;
        m.adventure = super::super::menu::adventure::Adventure::open(root);
        for k in [Key::Down, Key::Down, Key::Start, Key::Start, Key::Start, Key::Back] {
            m.input(0, k);
        }
        let q = m.progress.quest.as_mut().context("Quest")?;
        q.visit(Place::Dungeon);
        // (the floors of the first dungeon are not made anew)
        (q.dungeon, q.floor, q.seed) = (1, 1, 40);
        m.explore();
        let field = m.adventure.field.as_ref().context("field")?;
        let (i, slot, at) = field.sites.iter().enumerate().find_map(|(i, s)| if let Event::Encounter(slot) = s.event { Some((i, slot, s.at)) } else { None }).context("opponent")?;
        let door = [[4800, 0], [-4800, 0], [0, 4800], [0, -4800]].into_iter().map(|d| [at[0] + d[0], at[1] + d[1]]).find(|&at| field.valid(at)).context("way in")?;
        let q = m.progress.quest.as_mut().context("Quest")?;
        (q.pos, q.cell, q.pending) = (door, i as u8, Some(slot));
        q.face = [0, 1].map(|i| (at[i] - door[i]).signum() * 4096);
        m.explore();
        assert_eq!(m.screen, Screen::Battle);
        Ok(m)
    }
    #[test]
    #[ignore = "needs OK_TOBAL2_EXPORT"]
    fn a_quest_fight_begins_and_ends_where_they_stand() -> Result<()> {
        let root = PathBuf::from(std::env::var_os("OK_TOBAL2_EXPORT").context("Tobal 2")?);
        let mut m = met(&root)?;
        let floor = |m: &Menu, f: &Fight, i: usize| [0, 1].map(|a| m.adventure.anchor[a] + f.players[i].pos[a].round() as i32);
        let mut f = Fight::matchup(&root, m.picks)?;
        let mut r = Round::default();
        r.start(&mut f, &m);
        let (from, foe) = (m.progress.quest.as_ref().context("Quest")?.pos, m.adventure.field.as_ref().context("field")?.sites[usize::from(m.progress.quest.as_ref().context("Quest")?.cell)].at);
        assert_eq!([floor(&m, &f, 0), floor(&m, &f, 1)], [from, foe]);
        // The hero looks where he likes, until the opponent is near.
        let up = Pad { up: true, ..Pad::default() };
        let mut free = 0;
        for _ in 0..600 {
            f.players.iter_mut().for_each(|p| p.hp = 200);
            let hero = &f.players[0];
            m.look(Some((hero.pos.to_array(), hero.face.to_array())));
            r.step(&mut f, &mut m, [up, Pad::default()]);
            let far = f.players[0].pos.distance(f.players[1].pos);
            if f.players[0].free.is_none() {
                break;
            }
            assert!(far > 2900., "{far}");
            free += 1;
        }
        assert!(free > 5 && f.players[0].free.is_none(), "{free}");
        // He goes on from where he is when it is over, and may walk before.
        f.players[1].hp = 0;
        r.step(&mut f, &mut m, Default::default());
        assert_eq!((f.ended, f.winner), (1, Some(0)));
        for _ in 0..64 {
            r.step(&mut f, &mut m, [Pad { down: true, ..Pad::default() }, Pad::default()]);
        }
        let at = floor(&m, &f, 0);
        m.result(f.winner, [200, 0]);
        assert_eq!(m.screen, Screen::Explore);
        let q = m.progress.quest.as_ref().context("Quest")?;
        assert!((0..2).all(|i| (q.pos[i] - at[i]).abs() <= 1), "{:?} {at:?}", q.pos);
        assert!((glam::Vec2::from_array(q.face.map(|v| v as f32 / 4096.)) - f.players[0].face).length() < 0.01);
        Ok(())
    }
    #[test]
    #[ignore = "needs OK_TOBAL2_EXPORT"]
    fn quest_stone_flight_unlocks_only_the_defeated_target() -> Result<()> {
        let root = PathBuf::from(std::env::var_os("OK_TOBAL2_EXPORT").context("Tobal 2")?);
        let mut m = Menu::new(false);
        m.roster = catalog(&root)?;
        m.adventure = super::super::menu::adventure::Adventure::open(&root);
        m.seed = 12;
        for k in [Key::Down, Key::Down, Key::Start, Key::Start, Key::Start] {
            m.input(0, k);
        }
        assert_eq!(m.screen, Screen::Explore);
        m.input(0, Key::Back);
        m.progress.quest.as_mut().unwrap().visit(crate::rules::quest::field::Place::Dungeon);
        m.explore();
        let locations = m.adventure.field.as_ref().context("field")?.sites.clone();
        let fight = locations.iter().find(|s| matches!(s.event, crate::rules::quest::field::Event::Encounter(_))).context("opponent")?;
        m.progress.quest.as_mut().unwrap().pos = fight.at;
        m.progress.quest.as_mut().unwrap().pack.keep(items::Item::with(items::Item::STONE, 1));
        m.input(0, Key::Button(0));
        assert_eq!(m.screen, Screen::Battle);
        let slot = m.picks[1].slot;
        assert!(m.progress.seen.contains(&slot));
        assert!(!m.progress.available(slot));
        // The blow that ends a round throws no one out of the room.
        let room = |m: &Menu, f: &Fight| {
            let field = m.adventure.field.as_ref().unwrap();
            f.players.iter().all(|p| field.valid([0, 1].map(|i| m.adventure.anchor[i] + p.pos[i].round() as i32)))
        };
        let mut beaten = m.progress.clone();
        let mut f = Fight::matchup(&root, m.picks)?;
        let mut r = Round::default();
        r.start(&mut f, &m);
        for _ in 0..3600 {
            if f.ended == 0 {
                f.players[0].hp = f.players[0].hp.min(4);
            }
            r.step(&mut f, &mut m, Default::default());
            assert!(room(&m, &f), "ended {}", f.ended);
            if f.ended > 200 {
                break;
            }
        }
        assert_eq!((f.winner, f.ended > 200), (Some(1), true));
        std::mem::swap(&mut m.progress, &mut beaten);
        // The bag opens in the fight, which goes on. What is worn there works at once.
        let q = m.progress.quest.as_mut().context("Quest")?;
        let bag = std::mem::replace(&mut q.pack.bag, vec![items::Item::with(31, 4), items::Item::new(59)]);
        let mut f = Fight::matchup(&root, m.picks)?;
        let mut r = Round::default();
        r.start(&mut f, &m);
        let life = f.quest.as_ref().context("pack")?.max_hp;
        assert!(!Round::key(&mut f, &mut m, Key::Button(0)) && Round::key(&mut f, &mut m, Key::Back));
        for key in [Key::Up, Key::Button(0), Key::Button(0), Key::Button(0), Key::Back, Key::Button(0), Key::Button(0)] {
            assert!(Round::key(&mut f, &mut m, key), "{key:?}");
            let ticks = f.ticks;
            r.step(&mut f, &mut m, [Pad { buttons: 1, ..Pad::default() }, Pad::default()]);
            assert_eq!(f.ticks, ticks + 1);
        }
        let pack = f.quest.as_ref().context("pack")?;
        assert!(pack.max_hp > life && pack.gems[0].is_some());
        assert_eq!((pack.held, m.adventure.panel), (Some(items::Item::new(59)), Panel::Walk));
        let q = m.progress.quest.as_mut().context("Quest")?;
        assert_eq!((q.pack.held.take(), q.pack.bag.len(), m.screen), (Some(items::Item::new(59)), 0, Screen::Battle));
        (q.pack.bag, q.pack.gems) = (bag, [None; 5]);
        assert!(q.stones() > 0);
        // (the opponent may guard or step aside)
        q.pack.held = Some(items::Item::with(items::Item::STONE, 21));
        let stones = q.stones() - 20;
        let mut f = Fight::matchup(&root, m.picks)?;
        let mut r = Round::default();
        r.start(&mut f, &m);
        let mut thrown = 0;
        for tick in 0..1200 {
            if f.ended > 0 {
                break;
            }
            f.players[1].hp = 9;
            // (fingers do not land at once: guard comes first)
            let buttons = [8, 8, 10][(tick % 60).min(2)] * u8::from(tick % 60 < 50);
            let before = m.progress.quest.as_ref().context("Quest")?.stones();
            r.step(&mut f, &mut m, [Pad { buttons, ..Pad::default() }, Pad::default()]);
            thrown += before - m.progress.quest.as_ref().context("Quest")?.stones();
        }
        assert!(thrown > 0);
        assert!(r.captured);
        assert_eq!(f.winner, Some(0));
        assert_eq!(m.progress.controlled.len(), 1);
        assert!(m.progress.available(slot));
        assert_eq!(m.progress.quest.as_ref().context("Quest")?.stones(), stones + 20 - thrown);
        m.result(f.winner, [100, 0]);
        assert_eq!(m.screen, Screen::Explore);
        m.unlock_all = false;
        assert_eq!(m.choices().len(), 10);
        m.input(0, Key::Back);
        m.input(0, Key::Back);
        assert_eq!(m.choices().len(), 11);
        Ok(())
    }
}
