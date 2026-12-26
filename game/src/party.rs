//! Shared local/online party flow. Only setup is local. Selection, menus,
//! exploration, encounters and results all consume the same confirmed pads.
use super::menu::{
    adventure::{Adventure, Panel},
    Menu, Mode, Screen,
};
use crate::rules::fight::hop::JUMP;
use crate::rules::fight::missile::{Deed, Missiles};
use crate::rules::{
    fight::{
        group::{Group, Rule},
        Fight, Fighter, Pick, PLAYABLE,
    },
    quest::{
        field::{Over, Place},
        Progress, Quest, STAGES,
    },
};
use crate::{bits, pad};
use anyhow::{bail, ensure, Context, Result};
use glam::Vec2;
use kumite_sdk::{Key, Room};
use ok_pak_common::input::Pad;
use std::path::Path;

#[path = "party_view.rs"]
mod view;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Setup,
    Waiting,
    Select,
    Field,
    Battle,
    Result,
}
#[derive(serde::Serialize, serde::Deserialize)]
struct Setup {
    seed: u32,
    rule: Rule,
    stage: usize,
    roster: Vec<usize>,
    progress: Vec<Progress>,
}
fn save_name(players: usize, online: bool) -> String {
    format!("party_{}_{players}", if online { "host" } else { "local" })
}
fn saved(players: usize, online: bool) -> Option<Vec<u8>> {
    kumite_sdk::saved(&save_name(players, online))
}
fn fingerprint(bytes: &[u8]) -> u32 {
    bytes.iter().fold(2166136261, |h, b| (h ^ u32::from(*b)).wrapping_mul(16777619))
}
fn change(i: usize, delta: isize, n: usize) -> usize {
    (i as isize + delta).rem_euclid(n as isize) as usize
}
fn edge(p: Pad, last: u16) -> u16 {
    bits(p) & !last
}
fn key(bits: u16) -> Option<Key> {
    [Key::Button(0), Key::Button(1), Key::Button(2), Key::Button(3), Key::Up, Key::Down, Key::Left, Key::Right, Key::Start].into_iter().enumerate().find(|(i, _)| bits & (1 << i) != 0).map(|(_, k)| k)
}
/// The online room, as last heard.
struct Online {
    host: bool,
    connected: u8,
    seat: Option<usize>,
}
pub(super) struct Party {
    phase: Phase,
    row: usize,
    count: usize,
    rule: Rule,
    stage: usize,
    method: usize,
    resume: bool,
    code: [u8; 5],
    digit: usize,
    signal: String,
    room: Option<Online>,
    note: String,
    last: [u16; 4],
    picks: [Pick; 4],
    ready: [bool; 4],
    roster: Vec<usize>,
    seed: u32,
    heroes: Vec<Menu>,
    battle: Option<Group>,
    /// What each hero has cast where nobody fights.
    casts: Vec<Missiles>,
    /// Buttons that did something else than strike, for as long as they are held.
    spent: [u8; 4],
    /// A new campaign was begun, and a movie to show now.
    begun: bool,
    movie: Option<usize>,
    /// Who lives where the heroes are.
    villager: Option<Fighter>,
    tick: u32,
    pub exit: bool,
    pub editing: bool,
}
impl Party {
    pub(super) fn drawing(&self) -> (Option<&Group>, &[Menu], usize, bool, u32) {
        (self.battle.as_ref(), &self.heroes, STAGES[self.stage], self.phase == Phase::Field, self.tick)
    }
    pub(super) fn villager(&self) -> Option<&Fighter> {
        self.villager.as_ref().filter(|_| self.phase == Phase::Field)
    }
    /// What the heroes have cast where nobody fights.
    pub(super) fn casts(&self) -> &[Missiles] {
        if self.phase == Phase::Field {
            &self.casts
        } else {
            &[]
        }
    }
    /// What each hero is heard with where nobody fights.
    pub(super) fn steps(&self) -> impl Iterator<Item = &Fighter> {
        self.battle.iter().filter(|_| self.phase == Phase::Field).flat_map(|g| &g.players)
    }
    /// Whether a new campaign begins now, and a movie to show. In an online room there is none: the others would not
    /// wait so long.
    pub fn film(&mut self) -> (bool, Option<usize>) {
        let film = (std::mem::take(&mut self.begun), self.movie.take());
        if self.room.is_some() {
            (false, None)
        } else {
            film
        }
    }
    pub(super) fn selection(&self) -> &[Pick] {
        if self.phase == Phase::Select {
            &self.picks[..self.count]
        } else {
            &[]
        }
    }
    pub fn new(signal: &str) -> Self {
        Self {
            phase: Phase::Setup,
            row: 0,
            count: 4,
            rule: Rule::Free,
            stage: 0,
            method: 0,
            resume: true,
            code: [0; 5],
            digit: 0,
            signal: signal.into(),
            room: None,
            note: String::new(),
            last: [0x1ff; 4],
            picks: std::array::from_fn(Pick::first),
            ready: [false; 4],
            roster: Vec::new(),
            seed: 0,
            heroes: vec![],
            battle: None,
            casts: vec![],
            spent: [!0; 4],
            begun: false,
            movie: None,
            villager: None,
            tick: 0,
            exit: false,
            editing: false,
        }
    }
    /// What is heard about the items of all heroes.
    pub fn noises(&mut self) -> std::collections::BTreeSet<u16> {
        self.heroes.iter_mut().flat_map(|m| m.adventure.board.noises.drain(..)).collect()
    }
    pub fn text(&mut self, ch: char) {
        if ch == '\u{8}' {
            self.signal.pop();
        } else if ch.is_ascii_graphic() && self.signal.len() < 192 {
            self.signal.push(ch);
        }
    }
    pub fn back(&mut self) {
        if self.editing {
            self.editing = false;
            return;
        }
        if self.phase == Phase::Setup {
            self.exit = true;
            return;
        }
        if self.phase == Phase::Field
            && let Err(e) = self.persist()
        {
            self.note = e.to_string();
        }
        self.close();
    }
    fn close(&mut self) {
        if self.room.take().is_some() {
            kumite_sdk::room_leave();
        }
        self.battle = None;
        self.heroes.clear();
        self.phase = Phase::Setup;
        self.ready = [false; 4];
        self.last = [511; 4];
    }
    fn code(&self) -> String {
        self.code.iter().map(|n| char::from(b'0' + *n)).collect()
    }
    fn setup(&mut self, root: &Path, menu: &Menu, bits: u16, seed: u32) -> Result<()> {
        if self.editing {
            if bits & 256 != 0 {
                self.editing = false;
            }
            return Ok(());
        }
        let delta = isize::from(bits & 128 != 0) - isize::from(bits & 64 != 0);
        let confirm = bits & 257 != 0;
        if bits & 8 != 0 {
            self.exit = true;
            return Ok(());
        }
        let online = self.method != 0;
        let last = if online { 6 } else { 4 };
        if bits & 48 != 0 {
            self.row = change(self.row, if bits & 16 != 0 { -1 } else { 1 }, last + 1);
            self.note.clear();
        }
        if self.row == last && confirm {
            self.note.clear();
            let has_save = self.rule == Rule::Quest && self.resume && self.method != 2;
            let progress = if has_save { saved(self.count, online).map(|s| serde_json::from_slice(&s)).transpose()?.unwrap_or_default() } else { vec![] };
            let roster = if self.rule == Rule::Quest { (0..10).collect() } else { (0..menu.roster.len()).filter(|&s| menu.unlock_all || menu.progress.available(s)).collect() };
            let setup = Setup { seed, rule: self.rule, stage: self.stage, roster, progress };
            if online {
                let host = self.method == 1;
                kumite_sdk::room_open(host, &self.code(), Some(&self.signal), self.count as u8, &serde_json::to_string(&setup)?);
                self.room = Some(Online { host, connected: 0, seat: None });
                self.phase = Phase::Waiting;
            } else {
                self.start(root, menu, setup)?;
            }
            self.last = [511; 4];
            return Ok(());
        }
        if self.row == 4 && online {
            self.digit = change(self.digit, delta, 5);
            if bits & 3 != 0 {
                self.code[self.digit] = change(self.code[self.digit] as usize, if bits & 1 != 0 { 1 } else { -1 }, 10) as u8;
            }
        } else if delta != 0 || confirm {
            let d = if delta == 0 { 1 } else { delta };
            match self.row {
                0 => {
                    let modes = [Rule::Free, Rule::Teams, Rule::Quest];
                    self.rule = modes[change(modes.iter().position(|&r| r == self.rule).unwrap_or(0), d, 3)];
                    if self.rule == Rule::Teams {
                        self.count = 4;
                    }
                }
                1 if self.rule != Rule::Teams => self.count = 2 + change(self.count - 2, d, 3),
                2 if self.rule == Rule::Quest => self.resume = !self.resume,
                2 => self.stage = change(self.stage, d, STAGES.len()),
                3 => self.method = change(self.method, d, 3),
                5 => self.editing = true,
                _ => {}
            }
        }
        Ok(())
    }
    fn start(&mut self, root: &Path, menu: &Menu, setup: Setup) -> Result<()> {
        ensure!(
            setup.stage < STAGES.len()
                && (10..=PLAYABLE).contains(&setup.roster.len())
                && setup.roster.starts_with(&(0..10).collect::<Vec<_>>())
                && setup.roster.windows(2).all(|p| p[0] < p[1])
                && setup.roster.iter().all(|&s| s < menu.roster.len()),
            "Invalid party selection"
        );
        self.seed = setup.seed;
        self.rule = setup.rule;
        self.stage = setup.stage;
        self.roster = setup.roster;
        self.tick = 0;
        self.picks = std::array::from_fn(Pick::first);
        self.ready = [false; 4];
        self.phase = Phase::Select;
        if self.rule == Rule::Quest {
            ensure!(self.roster.len() == 10 && menu.adventure.available, "Reconvert the disc for Quest");
            if !setup.progress.is_empty() {
                self.resume(root, setup.progress)?;
            }
        }
        Ok(())
    }
    fn resume(&mut self, root: &Path, progress: Vec<Progress>) -> Result<()> {
        ensure!(progress.len() == self.count, "Party size changed");
        self.heroes.clear();
        for (i, mut p) in progress.into_iter().enumerate() {
            p.replay = None;
            p.sanitize();
            let q = p.quest.as_ref().context("Invalid hero")?;
            ensure!(q.pos.iter().all(|x| x.unsigned_abs() < 1_000_000), "Invalid hero location");
            if let Some(a) = self.heroes.first().and_then(|m| m.progress.quest.as_ref()) {
                ensure!((q.place, q.dungeon, q.floor, q.phase, q.seed, q.entry, q.pending) == (a.place, a.dungeon, a.floor, a.phase, a.seed, a.entry, a.pending), "Different Quest rooms");
            }
            self.picks[i] = Pick { slot: q.hero, alternate: q.alternate };
            let mut m = Menu::new(false);
            m.mode = Mode::Quest;
            m.progress = p;
            m.adventure = Adventure::open(root);
            m.explore();
            ensure!(m.screen == Screen::Explore || m.screen == Screen::Battle, "Quest room unavailable");
            self.heroes.push(m);
        }
        self.field(root)
    }
    fn select(&mut self, root: &Path, menu: &Menu, buttons: [u16; 4]) -> Result<()> {
        for (i, &bits) in buttons.iter().enumerate().take(self.count) {
            if bits & 8 != 0 {
                if self.ready[i] {
                    self.ready[i] = false;
                } else if i == 0 {
                    self.close();
                    return Ok(());
                }
            }
            if self.ready[i] {
                continue;
            }
            let p = &mut self.picks[i];
            let delta = match bits & 240 {
                16 => -10,
                32 => 10,
                64 => -1,
                128 => 1,
                _ => 0,
            };
            if delta != 0 {
                let index = self.roster.iter().position(|n| *n == p.slot).unwrap_or(0);
                *p = Pick::first(self.roster[change(index, delta, self.roster.len())]);
            }
            if bits & 2 != 0 && menu.roster[p.slot].models[0] != menu.roster[p.slot].models[1] {
                p.alternate = !p.alternate;
            }
            // (before and after: another one may have confirmed in this tick)
            crate::menu::other_costume(&mut self.picks[..self.count], &self.ready[..self.count], &menu.roster);
            self.ready[i] = bits & 257 != 0;
            crate::menu::other_costume(&mut self.picks[..self.count], &self.ready[..self.count], &menu.roster);
        }
        if self.ready[..self.count].iter().all(|&r| r) {
            if self.rule == Rule::Quest {
                let heroes = self.picks[..self.count]
                    .iter()
                    .map(|p| {
                        let mut q = Quest::new(p.slot, self.seed);
                        q.alternate = p.alternate;
                        Progress { quest: Some(q), ..Default::default() }
                    })
                    .collect();
                self.begun = true;
                self.resume(root, heroes)?;
            } else {
                self.battle = Some(Group::load(root, &self.picks[..self.count], self.rule)?);
                self.phase = Phase::Battle;
            }
        }
        Ok(())
    }
    /// Nobody stands inside another where all of them come in.
    fn spread(&mut self) {
        let mut taken = Vec::new();
        for m in &mut self.heroes {
            let (Some(q), Some(field)) = (&mut m.progress.quest, &m.adventure.field) else { continue };
            if q.pending.is_none() && taken.contains(&q.pos) {
                q.step_aside(field, &taken);
            }
            taken.push(q.pos);
        }
    }
    fn field(&mut self, root: &Path) -> Result<()> {
        self.spread();
        let mut picks = self.picks[..self.count].to_vec();
        let enemy = self.heroes[0].progress.quest.as_ref().context("Missing hero")?.enemy();
        if let Some(slot) = enemy {
            picks.push(Pick::first(slot));
        }
        let mut group = Group::load(root, &picks, if enemy.is_some() { Rule::Quest } else { Rule::Free })?;
        if let Some(old) = self.battle.as_ref().filter(|_| enemy.is_none()) {
            group.players.iter_mut().zip(&old.players).take(self.count).for_each(|(a, old)| a.go_on(old));
        }
        for (a, m) in group.players.iter_mut().zip(&self.heroes) {
            a.hp = i32::from(m.progress.quest.as_ref().context("Missing hero")?.hp);
        }
        group.rival = self.heroes[0].progress.quest.as_ref().and_then(Quest::opponent);
        if let (Some(rival), Some(last)) = (&group.rival, group.players.last_mut()) {
            last.hp = rival.enemy.life.into();
        }
        if enemy.is_some() {
            // (all of them inside the room)
            for a in &mut group.players {
                let way = a.pos;
                let there = |n: &i32| {
                    let mut at = a.clone();
                    at.pos = way * *n as f32 / 10.;
                    self.heroes[0].adventure.confine(&mut at, Vec2::ZERO);
                    at.pos == way * *n as f32 / 10.
                };
                a.pos = way * (0..=10).take_while(there).last().unwrap_or(0) as f32 / 10.;
            }
        }
        self.casts = (0..self.count).map(|_| Missiles::new(1)).collect();
        self.spent = [!0; 4];
        let place = self.heroes[0].progress.quest.as_ref().map(|q| q.place);
        self.villager = match place.and_then(Place::villager) {
            Some(v) => Fight::fighters(root, &[Pick::first(v.slot)], &[])?.0.pop(),
            None => None,
        };
        for m in &mut self.heroes {
            self.movie = m.progress.quest.as_mut().and_then(|q| q.movie.take()).or(self.movie);
        }
        self.phase = if enemy.is_some() { Phase::Battle } else { Phase::Field };
        self.battle = Some(group);
        self.persist()?;
        Ok(())
    }
    fn persist(&mut self) -> Result<()> {
        if self.heroes.is_empty() || self.room.as_ref().is_some_and(|r| !r.host) {
            return Ok(());
        }
        let data = serde_json::to_vec(&self.heroes.iter().map(|m| &m.progress).collect::<Vec<_>>())?;
        ensure!(kumite_sdk::save(&save_name(self.count, self.room.is_some()), &data), "The party could not be saved");
        for m in &mut self.heroes {
            m.dirty = false;
        }
        Ok(())
    }
    fn explore(&mut self, root: &Path, pads: [Pad; 4], buttons: [u16; 4]) -> Result<()> {
        // (each hero has the same floor)
        if self.heroes.iter().any(Menu::walking) {
            let places: Vec<_> = self.heroes.iter().filter_map(|m| m.progress.quest.as_ref()).map(|q| q.pos).collect();
            self.heroes.iter_mut().for_each(|m| m.prowl(&places));
        }
        for i in 0..self.count {
            let m = &mut self.heroes[i];
            let was = m.progress.quest.as_ref().context("Missing hero")?;
            let before = (was.place, was.floor, was.dungeon, was.seed, was.pending);
            if was.finished() {
                if buttons[i] != 0 {
                    self.close();
                }
                return Ok(());
            }
            let hero = self.battle.as_mut().and_then(|b| b.players.get_mut(i)).context("Missing hero")?;
            if let Some(k) = key(buttons[i]) {
                let guards = pads[i].buttons & 8 != 0;
                let aloft = m.progress.quest.as_ref().is_some_and(|q| q.over != Over::Ground);
                match k {
                    _ if !m.walking() => {
                        m.field_key(k);
                        self.spent[i] = !0;
                    }
                    Key::Start => {
                        m.field_key(k);
                    }
                    Key::Button(2) if !guards && !aloft && pads[i].buttons & JUMP == 0 => {
                        m.field_key(k);
                    }
                    // The hero strikes, but where there is something to take or one to talk to.
                    Key::Button(n @ 0..=1) if !guards && !aloft && m.reaches() => {
                        self.spent[i] |= 1 << n;
                        if m.progress.quest.as_ref().is_none_or(|q| q.at_feet().is_none()) {
                            m.field_key(k);
                        } else if m.strolls() {
                            hero.begins(Deed::Take);
                        }
                    }
                    _ => {}
                }
            }
            if m.screen == Screen::Explore {
                let mut pad = if m.strolls() {
                    pads[i]
                } else {
                    self.spent[i] = !0;
                    Pad::default()
                };
                self.spent[i] &= pads[i].buttons;
                pad.buttons &= !self.spent[i];
                let cast = self.casts.get_mut(i).context("Missing hero")?;
                // (the camera looks to where -z is)
                m.roam(hero, cast, pad, 0);
            }
            if m.adventure.panel == Panel::Over {
                // One hero who starves ends the quest of all.
                for m in &mut self.heroes {
                    m.progress.quest.as_mut().context("Missing hero")?.fail();
                    m.explore();
                }
                return self.field(root);
            }
            let q = m.progress.quest.as_mut().context("Missing hero")?;
            self.movie = q.movie.take().or(self.movie);
            let told = std::mem::take(&mut q.told);
            let transition = (q.place, q.floor, q.dungeon, q.seed, q.pending) != before;
            let (a, b) = self.heroes.split_at_mut(i);
            let (leader, rest) = b.split_first_mut().context("Missing seat")?;
            let source = leader.progress.quest.as_ref().context("Missing hero")?;
            for other in a.iter_mut().chain(rest) {
                let peer = other.progress.quest.as_mut().context("Missing hero")?;
                // Share world events only. Inventory, health and learned
                // techniques remain attached to the hero who earned them.
                peer.share(source);
                other.adventure.see_doors(&leader.adventure);
                let peer = other.progress.quest.as_mut().context("Missing hero")?;
                if told {
                    peer.save();
                }
                if transition {
                    peer.follow(source);
                    other.explore();
                }
            }
            if transition {
                return self.field(root);
            }
        }
        let place = self.heroes.first().and_then(|m| m.progress.quest.as_ref()).map(|q| q.place);
        if let (Some(actor), Some(v)) = (&mut self.villager, place.and_then(Place::villager)) {
            actor.explore(glam::Vec2::from_array(v.face.map(|v| v as f32)), false, self.tick);
        }
        if self.heroes.iter().any(|m| m.dirty) {
            self.persist()?;
        }
        Ok(())
    }
    fn finish_encounter(&mut self, root: &Path) -> Result<()> {
        let b = self.battle.as_ref().context("Missing battle")?;
        // Mine 1 uses the hero's own mirror as its boss. Each hero earns
        // credit for their mirror when the team beats the leader's.

        let n = self.heroes.len();
        for (i, m) in self.heroes.iter_mut().enumerate() {
            let slot = m.progress.quest.as_ref().and_then(Quest::enemy).context("Missing encounter")?;
            if b.winning_team == Some(0) {
                let hp = b.players[i].hp.max(1);
                // (the heroes share its gems)
                if let (Some(q), Some(rival)) = (&mut m.progress.quest, &b.rival) {
                    let mut turn = (0..n).cycle();
                    q.worn = rival.gems().map(|gem| gem.filter(|_| turn.next() == Some(i)));
                }
                if !b.capture.is_some_and(|(seat, before)| seat == i && m.progress.capture(slot, before, hp, None)) {
                    m.progress.victory(slot, hp, None);
                }
            } else {
                m.progress.quest.as_mut().context("Missing hero")?.fail();
            }
            m.explore();
        }
        self.field(root)
    }
    fn checksum(&self) -> Result<u32> {
        let mut hash = self.tick ^ (self.phase as u32);
        if self.tick.is_multiple_of(60) {
            for m in &self.heroes {
                hash = hash.rotate_left(7) ^ fingerprint(&serde_json::to_vec(&m.progress)?);
            }
            let field = self.heroes.first().and_then(|m| m.adventure.field.as_ref());
            for v in field.iter().flat_map(|f| &f.sites).flat_map(|s| s.at) {
                hash = hash.rotate_left(7) ^ v as u32;
            }
            for p in self.picks {
                hash = hash.rotate_left(7) ^ p.slot as u32 ^ u32::from(p.alternate) << 16;
            }
            if let Some(g) = &self.battle {
                for p in &g.players {
                    for x in [p.pos.x.round() as u32, p.pos.y.round() as u32, p.hp as u32, u32::from(p.id), p.frame as u32] {
                        hash = hash.rotate_left(7) ^ x;
                    }
                }
            }
        }
        Ok(hash)
    }
    fn step(&mut self, root: &Path, menu: &Menu, mut pads: [Pad; 4], seed: u32) -> Result<()> {
        if let Some(room) = &mut self.room {
            let setup = match kumite_sdk::room() {
                Room::Failed(e) => bail!(e),
                Room::Waiting { connected } => {
                    room.connected = connected;
                    return Ok(());
                }
                Room::Playing { seat, setup } => {
                    room.seat = Some(usize::from(seat));
                    setup
                }
            };
            if self.phase == Phase::Waiting {
                return self.start(root, menu, serde_json::from_str(&setup)?);
            }
            let hash = self.checksum()?;
            let Some(frame) = kumite_sdk::room_advance(bits(pads[0]), hash) else { return Ok(()) };
            pads = frame.map(pad);
        }
        let pressed: [u16; 4] = std::array::from_fn(|i| edge(pads[i], self.last[i]));
        self.last = pads.map(bits);
        self.tick = self.tick.wrapping_add(1);
        self.heroes.iter_mut().for_each(Menu::floor_tick);
        // (they have one map)
        if let Some((first, rest)) = self.heroes.split_first_mut()
            && let Some(map) = &mut first.adventure.field
        {
            rest.iter().filter_map(|m| m.adventure.field.as_ref()).for_each(|f| map.learn(f));
            rest.iter_mut().filter_map(|m| m.adventure.field.as_mut()).for_each(|f| f.learn(map));
        }
        match self.phase {
            Phase::Setup => self.setup(root, menu, pressed[0], seed)?,
            Phase::Waiting => {}
            Phase::Select => self.select(root, menu, pressed)?,
            Phase::Field => self.explore(root, pads, pressed)?,
            Phase::Battle => {
                let mut heroes = self.heroes.iter_mut().map(|m| m.progress.quest.as_mut().context("Missing hero")).collect::<Result<Vec<_>>>()?;
                let group = self.battle.as_mut().context("Missing battle")?;
                let before: Vec<_> = group.players.iter().map(|p| p.pos).collect();
                let flown: Vec<_> = group.missiles.all().map(|p| p.pos).collect();
                group.step(pads, &mut heroes);
                if let Some(m) = self.heroes.first() {
                    group.players.iter_mut().zip(before).for_each(|(a, old)| m.adventure.confine(a, old));
                    m.adventure.bound(&mut group.missiles, &flown);
                }
                if let Some(rival) = &mut group.rival {
                    let said = std::mem::take(rival.said());
                    self.heroes.iter_mut().for_each(|m| m.adventure.board.take(&mut said.clone(), true));
                }
                if group.ended > 0 {
                    self.phase = Phase::Result;
                }
            }
            Phase::Result if pressed[0] & 257 != 0 => {
                if self.rule == Rule::Quest {
                    self.finish_encounter(root)?;
                } else {
                    self.phase = Phase::Select;
                    self.ready = [false; 4];
                    self.battle = None;
                }
            }
            Phase::Result if pressed[0] & 8 != 0 => {
                if self.rule == Rule::Quest {
                    self.finish_encounter(root)?;
                }
                self.close();
            }
            _ => {}
        }
        Ok(())
    }
    pub fn update(&mut self, root: &Path, menu: &Menu, pads: [Pad; 4], seed: u32) {
        if let Err(e) = self.step(root, menu, pads, seed) {
            self.note = e.to_string();
            self.close();
        }
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "party_tests.rs"]
mod tests;
