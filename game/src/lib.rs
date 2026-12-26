//! Tobal 2 as a game pak: menus, matches, Quest, the party modes and the picture. The match's rules are
//! `crate::rules`; the disc's data is the pak's `assets`.
mod art;
pub mod backdrop;
mod ending;
pub mod frame;
mod hud;
mod menu;
mod movie;
mod opening;
mod paint;
mod party;
pub mod raster;
pub mod rules;
mod session;
mod show;
mod sound;
mod times;
mod view;
use crate::rules::fight::hop::JUMP;
use crate::rules::fight::missile::Deed;
use crate::rules::{
    fight::{self, catalog, Fight},
    quest::eye,
};
use anyhow::{Context, Result};
use ending::{Asks, View, Win};
use kumite_sdk::{button, Game, Input, Key, TouchButton, TouchPlace};
use menu::{adventure::Panel, Action, Menu, Mode, Screen};
use ok_pak_common::input::Pad;
use ok_tobal2_converter::score;
use sound::{Song, Sound};
use std::path::Path;
use view::Scene;

const ROOT: &str = "assets";
const PROGRESS: &str = "progress";

pub(crate) fn bits(p: Pad) -> u16 {
    let flags = [p.up, p.down, p.left, p.right, p.start];
    let jump = if p.buttons & JUMP != 0 { button::TAG } else { 0 };
    flags.iter().enumerate().fold(u16::from(p.buttons & 15) | jump, |bits, (i, on)| bits | u16::from(*on) << (4 + i))
}
pub(crate) fn pad(bits: u16) -> Pad {
    let on = |b| bits & b != 0;
    Pad { up: on(button::UP), down: on(button::DOWN), left: on(button::LEFT), right: on(button::RIGHT), buttons: (bits & 15) as u8 | if on(button::TAG) { JUMP } else { 0 }, start: on(button::START) }
}

struct Play {
    scene: Scene,
    fight: Fight,
    party: Option<Box<party::Party>>,
    server: String,
    menu: Menu,
    round: session::Round,
    tick: u32,
    paused: bool,
    opening: opening::Opening,
    ending: ending::Ending,
    /// What is seen before anything else goes on.
    show: Option<show::Show>,
    sound: sound::Sound,
    /// A match was loaded in this tick.
    loaded: bool,
    /// Ticks the picture before has been going dark.
    fade: Option<u8>,
    /// The size and the shapes of the last picture, as long as no tick changed anything: a screen may be faster.
    /// The first player has the guard up.
    guards: bool,
    /// Buttons that did something else than strike, for as long as they are held.
    spent: u8,
    /// What both hold now.
    held: [Pad; 2],
    /// What the winner is about to say: who, and in which pose.
    boast: Option<(usize, usize)>,
    last: Option<([f32; 2], Vec<kumite_sdk::Draw>)>,
}
impl Play {
    fn new() -> Result<Self> {
        // (R1 of the on-screen pad, which is the engine's fifth button)
        kumite_sdk::touch_pad(vec![TouchButton { place: TouchPlace::TopRight, label: "JUMP".into(), buttons: 1 << 5 }]);
        let root = Path::new(ROOT);
        let wanted = kumite_sdk::preferences();
        let mut menu = Menu::new(false);
        menu.roster = catalog(root)?;
        menu.adventure = menu::adventure::Adventure::open(root);
        menu.unlock_all = wanted.unlock_all;
        menu.progress = kumite_sdk::saved(PROGRESS).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        // (the save is the player's file, edited or broken any way)
        menu.progress.sanitize();
        menu.movies = movie::there(root);
        let fight = Fight::load(root)?;
        Ok(Self {
            scene: Scene::new(root, &fight)?,
            fight,
            party: None,
            server: wanted.server,
            menu,
            round: session::Round::default(),
            tick: 0,
            paused: false,
            opening: opening::Opening::load(root)?,
            ending: ending::Ending::load(root)?,
            show: show::Show::movie(root, movie::LOGO),
            sound: Sound::load(root)?,
            loaded: false,
            fade: None,
            guards: false,
            spent: 0,
            held: Default::default(),
            boast: None,
            last: None,
        })
    }
    fn persist(&mut self) -> Result<()> {
        if std::mem::take(&mut self.menu.dirty) {
            kumite_sdk::save(PROGRESS, &serde_json::to_vec(&self.menu.progress)?);
        }
        Ok(())
    }
    fn load_match(&mut self) -> Result<()> {
        let root = Path::new(ROOT);
        let mut fight = self.fight.after(root, self.menu.picks)?;
        let quest = self.menu.mode == Mode::Quest;
        if quest {
            fight.players[0].go_on(&self.fight.players[0]);
        }
        self.round.start(&mut fight, &self.menu);
        self.scene.select(root, &fight, self.menu.arena)?;
        fight.stage(self.scene.depth());
        self.scene.field(root, &self.menu)?;
        self.fight = fight;
        if self.menu.screen == Screen::Explore {
            self.fight.players[0].pos = glam::Vec2::ZERO;
        }
        // (a fight of a Quest begins at once)
        self.opening.end();
        self.ending.clear();
        if !self.menu.training() && !quest {
            let word = if self.fight.sudden { opening::Word::Sudden } else { opening::Word::Set(self.menu.set) };
            self.opening.begin(word, self.menu.versus());
        }
        self.loaded = true;
        Ok(())
    }
    /// What is loaded for a screen. The pages of the menu are one.
    fn place(&self) -> (Option<show::Kind>, bool, Screen) {
        let screen = match self.menu.screen {
            Screen::Battle if self.menu.mode == Mode::Quest => Screen::Explore,
            s @ (Screen::Select | Screen::Battle | Screen::Explore | Screen::Champion) => s,
            _ => Screen::Title,
        };
        (self.show.as_ref().map(show::Show::kind), self.party.is_some(), screen)
    }
    /// The arena one is in, or the map of the Quest.
    fn whereabouts(&self) -> (usize, Option<usize>) {
        let room = |m: &Menu| m.adventure.field.as_ref().map(|f| f.room);
        match &self.party {
            Some(party) => {
                let (_, heroes, arena, field, _) = party.drawing();
                (arena, heroes.first().filter(|_| field).and_then(room))
            }
            None => (self.menu.arena, Some(&self.menu).filter(|m| m.mode == Mode::Quest && matches!(m.screen, Screen::Explore | Screen::Battle)).and_then(room)),
        }
    }
    /// The song of what is on the screen.
    fn song(&self) -> Song {
        if let Some(show) = &self.show {
            return show.song();
        }
        if let Some(party) = &self.party {
            return match party.drawing() {
                (Some(group), _, arena, false, _) => self.sound.arena_song(arena, group.players.iter().map(|p| p.pick.slot)),
                (_, _, _, true, _) => sound::QUEST_SONG,
                _ => Song::Notes(score::TITLE),
            };
        }
        match self.menu.screen {
            Screen::Battle if self.ending.asks().is_some() => match self.ending.asks() {
                Some(Asks::Over(_)) => Song::Notes(score::GAME_OVER),
                _ => Song::Notes(score::CONTINUE),
            },
            Screen::Battle if self.ending.dance().is_some() => Song::Once(self.ending.dance().unwrap_or(0)),
            Screen::Battle if matches!(self.ending.view(), View::Alone(_)) => Song::Notes(if self.ending.won() { score::WIN } else { score::LOSE }),
            Screen::Battle if self.menu.mode != Mode::Quest => self.sound.arena_song(self.menu.arena, self.menu.picks.map(|p| p.slot)),
            Screen::Battle | Screen::Explore => sound::QUEST_SONG,
            Screen::Champion => sound::ENDING_SONG,
            Screen::Select => Song::Notes(score::SELECT),
            _ => Song::Notes(score::TITLE),
        }
    }
    /// The voice that calls the end of a round. It says nothing when the time is up.
    fn call(&self) -> Option<u16> {
        let f = &self.fight;
        let down = f.players.each_ref().map(|p| p.hp == 0);
        Some(match f.winner {
            _ if f.ring_out => sound::RING_OUT,
            None if down == [true; 2] => sound::DOUBLE,
            Some(i) if down[1 - i] && f.players[i].hp >= fight::HEALTH => sound::PERFECT,
            Some(i) if down[1 - i] => sound::KNOCK_OUT,
            _ => return None,
        })
    }
    /// [`Self::command`], with the menu's sound for it.
    fn press(&mut self, side: usize, key: Key) -> Result<bool> {
        let state = |m: &Menu| (m.screen, m.mode, [m.title, m.cursor, m.dummy], m.picks.map(|p| (p.slot, p.alternate)), m.locked);
        let before = state(&self.menu);
        let panel = (self.menu.adventure.panel, self.menu.adventure.row);
        let (silent, party) = (matches!(before.0, Screen::Battle | Screen::Explore), self.party.is_some());
        let taken = self.command(side, key)?;
        let after = state(&self.menu);
        let changed = before != after || party != self.party.is_some();
        let noise = match key {
            _ if !party && (before.0 == Screen::Explore || panel.0 != self.menu.adventure.panel || panel.0 != Panel::Walk) => self.in_quest(key, panel),
            _ if party || silent => None,
            Key::Up | Key::Down | Key::Left | Key::Right => changed.then_some(sound::CURSOR),
            Key::Back | Key::Button(3) => changed.then_some(sound::CANCEL),
            _ if after.0 == Screen::Select && before.0 != Screen::Select => Some(sound::SELECT),
            Key::Start | Key::Button(0..=2) => Some(if changed { sound::CONFIRM } else { sound::REFUSED }),
            _ => None,
        };
        if let Some(id) = noise {
            self.sound.play(Path::new(ROOT), id);
        }
        Ok(taken)
    }
    /// What a key in the menus of a Quest sounds like. What it did to an item has a sound of its own.
    fn in_quest(&self, key: Key, (panel, row): (Panel, usize)) -> Option<u16> {
        let a = &self.menu.adventure;
        let packs = self.menu.progress.quest.iter().map(|q| &q.pack).chain(&self.fight.quest);
        if packs.into_iter().any(|p| !p.said.noises.is_empty()) {
            return None;
        }
        match key {
            _ if a.panel != panel => Some(if matches!(key, Key::Back | Key::Button(3)) { sound::CANCEL } else { sound::CONFIRM }),
            Key::Up | Key::Down | Key::Left | Key::Right => (a.row != row).then_some(sound::CURSOR),
            _ if matches!(panel, Panel::Walk | Panel::Talk | Panel::Over) => None,
            _ => Some(sound::REFUSED),
        }
    }
    /// A menu key. True: the menu took it, and the keys held with it.
    fn command(&mut self, side: usize, key: Key) -> Result<bool> {
        let direction = matches!(key, Key::Up | Key::Down | Key::Left | Key::Right);
        if let Some(party) = &mut self.party {
            if key == Key::Back {
                party.back();
            } else if key == Key::Start && party.editing {
                party.editing = false;
            }
            return Ok(false);
        }
        if side >= 2 || (self.menu.walking() && direction) {
            return Ok(false);
        }
        if side == 0
            && self.menu.walking()
            && let Some(q) = self.menu.progress.quest.as_ref().filter(|q| !q.finished())
        {
            let takes = q.at_feet().is_some();
            match key {
                Key::Start => {
                    self.paused = !self.paused;
                    return Ok(false);
                }
                // (it leaves the Quest)
                Key::Back if self.paused => {}
                _ if self.paused => return Ok(false),
                Key::Back => {
                    self.menu.field_key(Key::Start);
                    return Ok(true);
                }
                // The hero strikes, but where there is something to take or one to talk to.
                Key::Button(n) => {
                    if n > 1 || self.guards || !self.menu.reaches() {
                        return Ok(false);
                    }
                    self.spent |= 1 << n;
                    if takes {
                        if self.menu.strolls() {
                            self.fight.players[0].begins(Deed::Take);
                        }
                        return Ok(false);
                    }
                }
                _ => {}
            }
        }
        if side == 0 && self.menu.screen == Screen::Title && self.menu.title == 5 && matches!(key, Key::Start | Key::Button(0..=2)) {
            self.party = Some(Box::new(party::Party::new(&self.server)));
            self.menu.idle = 0;
            return Ok(true);
        }
        let action = if self.menu.screen != Screen::Battle {
            self.menu.seed = self.tick;
            // Both players steer 1P outside versus.
            self.menu.input(if direction && !self.menu.versus() { 0 } else { side }, key)
        } else if side == 0 && !self.paused && !self.opening.on() && session::Round::key(&mut self.fight, &mut self.menu, key) {
            return Ok(true);
        } else {
            match key {
                _ if self.ending.asks().is_some() => {
                    let other = key == Key::Back;
                    match (self.ending.asks(), key) {
                        (Some(Asks::Continue(_)), Key::Start | Key::Back) => {
                            self.sound.play(Path::new(ROOT), sound::CONFIRM);
                            self.ending.clear();
                            self.menu.go_on(other)
                        }
                        (_, Key::Button(_)) => {
                            self.ending.hurry();
                            return Ok(false);
                        }
                        _ => return Ok(false),
                    }
                }
                Key::Back => {
                    self.menu.leave();
                    Action::None
                }
                _ if self.menu.mode == Mode::Demo => {
                    self.menu.leave();
                    Action::None
                }
                // (what comes after a set ends with this key only)
                Key::Start if self.ending.view() != View::Fight => {
                    self.go_on()?;
                    return Ok(true);
                }
                Key::Button(_) if self.ending.view() != View::Fight => return Ok(false),
                Key::Start | Key::Button(0..=2) if self.fight.ended > hud::VERDICT => self.menu.result(self.fight.winner, self.fight.players.each_ref().map(|p| p.hp)),
                Key::Left | Key::Right if self.paused && self.menu.training() => {
                    self.menu.dummy = (self.menu.dummy + if key == Key::Left { 3 } else { 1 }) % 4;
                    return Ok(true);
                }
                Key::Button(0) if self.paused && self.menu.training() => Action::Load,
                Key::Start if self.fight.ended > 0 => return Ok(false),
                Key::Start => {
                    if self.opening.on() {
                        self.opening.end();
                    } else {
                        self.paused = !self.paused;
                    }
                    return Ok(false);
                }
                _ => return Ok(self.paused && self.menu.training()),
            }
        };
        self.persist()?;
        self.paused = false;
        match action {
            Action::Exit => kumite_sdk::exit(""),
            Action::Load | Action::Preview => self.load_match().context("The match could not be loaded")?,
            Action::None => {}
        }
        Ok(true)
    }
    fn update(&mut self, input: &Input) -> Result<()> {
        self.last = None;
        if let Some(ticks) = &mut self.fade {
            // (the next picture stands still behind this one)
            *ticks += 1;
            if *ticks < view::FADE {
                return Ok(());
            }
            self.fade = None;
            kumite_sdk::release_keys();
        }
        let place = self.place();
        self.play(input)?;
        let movie = self.menu.movie.take().or_else(|| self.menu.progress.quest.as_mut()?.movie.take());
        if self.menu.screen == Screen::Champion && place.2 != Screen::Champion {
            // (one of the ten has a movie before it)
            match movie::ending(self.menu.picks[0].slot) {
                Some(ending) => self.watch(ending)?,
                None => self.show = show::Show::staff(Path::new(ROOT))?,
            }
        } else if let Some(movie) = movie {
            self.watch(movie)?;
        } else if std::mem::take(&mut self.menu.adventure.begun) {
            self.show = show::Show::prologue(Path::new(ROOT))?;
        }
        let next = self.place();
        // (who practises again does not wait for it)
        let again = std::mem::take(&mut self.loaded) && next.2 == Screen::Battle && !self.menu.training();
        if next != place || again {
            self.fade = Some(0);
        }
        Ok(())
    }
    /// A movie, or what comes after it if the pak has none.
    fn watch(&mut self, movie: usize) -> Result<()> {
        self.show = show::Show::movie(Path::new(ROOT), movie);
        if self.show.is_none() {
            return self.watched(movie, true);
        }
        if self.menu.progress.movies >> movie & 1 == 0 {
            self.menu.progress.movies |= 1 << movie;
            self.menu.dirty = true;
        }
        Ok(())
    }
    /// What comes after a movie.
    fn watched(&mut self, movie: usize, stopped: bool) -> Result<()> {
        match movie {
            _ if self.menu.screen == Screen::Movies => {}
            movie::LOGO if !stopped => self.watch(movie::OPENING)?,
            movie::QUEST | movie::ENDINGS.. => self.show = show::Show::staff(Path::new(ROOT))?,
            _ => {}
        }
        Ok(())
    }
    /// What was shown is over.
    fn seen(&mut self) -> Result<()> {
        kumite_sdk::release_keys();
        let Some(show) = self.show.take() else { return Ok(()) };
        match show.kind() {
            show::Kind::Movie(movie) => self.watched(movie, show.stopped())?,
            show::Kind::Prologue => self.watch(movie::TAGARO)?,
            show::Kind::Staff if self.menu.mode == Mode::Quest => self.menu.home(),
            show::Kind::Staff => {
                let (ticks, slot) = (self.menu.time[0], self.menu.picks[0].slot);
                // (a tournament without the bosses is a short one)
                let row = if self.menu.full() { times::enter(&mut self.menu.progress.times, ticks, slot) } else { None };
                self.menu.dirty |= row.is_some();
                if row.is_some() {
                    self.times(row)?;
                }
                self.menu.home();
            }
            show::Kind::Times => self.menu.home(),
        }
        Ok(())
    }
    fn times(&mut self, row: Option<usize>) -> Result<()> {
        let rows = self.menu.progress.times.iter().map(|t| (t.clone(), self.menu.name(t.slot).to_owned())).collect();
        self.show = show::Show::times(Path::new(ROOT), times::Table::new(rows, row))?;
        Ok(())
    }
    fn play(&mut self, input: &Input) -> Result<()> {
        let (arena, room) = self.whereabouts();
        self.sound.enter(arena, room);
        self.sound.work(Path::new(ROOT));
        if let Some(show) = &mut self.show {
            let keys: Vec<_> = input.keys.iter().map(|(_, key)| *key).collect();
            let pads = input.pads.map(pad);
            let way = if pads.iter().any(|p| p.right) { Some(Key::Right) } else { pads.iter().any(|p| p.left).then_some(Key::Left) };
            let heard = self.sound.plays(show.song());
            let on = show.step(&keys, way, heard, |id| self.sound.play(Path::new(ROOT), id));
            if let Some((row, name)) = show.signed()
                && let Some(time) = self.menu.progress.times.get_mut(row)
                && time.name != name
            {
                time.name = name;
                self.menu.dirty = true;
            }
            if !on {
                self.seen()?;
            }
            self.persist()?;
            self.sound.music(Path::new(ROOT), self.song(), self.menu.progress.mono);
            return Ok(());
        }
        if input.blurred {
            self.paused = self.menu.walking() || (self.menu.screen == Screen::Battle && !self.opening.on() && self.fight.ended == 0);
        }
        if let Some(party) = self.party.as_mut().filter(|p| p.editing) {
            input.text.chars().for_each(|c| party.text(c));
        }
        let mut pads = input.pads.map(pad);
        self.guards = pads[0].buttons & 8 != 0;
        self.held = [pads[0], pads[1]];
        for &(side, key) in &input.keys {
            if self.press(usize::from(side), key)? {
                kumite_sdk::release_keys();
                pads = Default::default();
            }
        }
        self.step(pads)?;
        self.sound.music(Path::new(ROOT), self.song(), self.menu.progress.mono);
        kumite_sdk::typing(self.party.as_ref().is_some_and(|p| p.editing));
        kumite_sdk::share_keyboard(self.party.is_some() || (self.menu.screen == Screen::Battle && (self.menu.versus() || (self.menu.training() && self.menu.dummy == 3))));
        Ok(())
    }
    /// Whether there is something to see after a set.
    fn ends(&self) -> bool {
        matches!(self.menu.mode, Mode::Tournament | Mode::Vs)
    }
    /// From the replay of a set to the next one, or to who has the match, and from there to what comes after it.
    fn go_on(&mut self) -> Result<()> {
        let root = Path::new(ROOT);
        let decided = self.menu.decided(self.fight.winner);
        let Some(i) = decided.filter(|_| !matches!(self.ending.view(), View::Alone(_))) else {
            if decided == Some(1) && !self.menu.versus() {
                self.ending.ask();
                self.sound.play(root, sound::SELECT);
                kumite_sdk::release_keys();
                return Ok(());
            }
            self.ending.clear();
            self.press(0, Key::Start)?;
            kumite_sdk::release_keys();
            return Ok(());
        };
        // In a tournament the player is seen, who may have lost.
        let (who, won) = if self.menu.versus() { (i, true) } else { (0, i == 0) };
        // (whoever holds a direction chooses the pose with it: 0x80071580)
        let pad = self.held[who];
        let way = [pad.left, pad.down, pad.right, pad.up].iter().position(|on| *on).map(|i| 3 - i);
        let which = way.unwrap_or((self.tick.wrapping_mul(1664525) >> 16) as usize & 3);
        // (L2 with up and right there: 0x80018880)
        let dances = won && pad.up && pad.right && !pad.left && !pad.down && pad.buttons == 8;
        self.ending.alone(root, &mut self.fight, who, won, if dances { Win::Dance } else { Win::Pose(which) })?;
        // Whoever dances says nothing.
        let which = (won && self.ending.dance().is_none()).then_some(which);
        self.scene.star(root, &self.fight.players[who], which)?;
        self.boast = which.map(|which| (self.fight.players[who].pick.slot, which));
        self.fade = Some(0);
        Ok(())
    }
    /// What both are heard with in this tick of what comes after a set.
    fn voices(&mut self) {
        let root = Path::new(ROOT);
        if let Some((slot, which)) = self.boast.take() {
            self.sound.boast(root, slot, which);
        }
        let alone = match self.ending.view() {
            View::Alone(who) => Some(who),
            _ => None,
        };
        for (i, p) in self.fight.players.iter().enumerate() {
            if alone.is_none_or(|who| who == i) {
                self.sound.heard(root, self.menu.arena, i as u8, &p.heard);
            }
        }
    }
    /// Whether the hero of a Quest has won the fight.
    fn won(&self) -> bool {
        self.menu.mode == Mode::Quest && self.menu.screen == Screen::Battle && self.fight.ended > 0 && self.fight.winner == Some(0)
    }
    /// The camera of a Quest's fight.
    fn look(&mut self) {
        if self.menu.mode == Mode::Quest {
            let hero = &self.fight.players[0];
            self.menu.look(Some((hero.pos.to_array(), hero.face.to_array())));
        }
    }
    fn step(&mut self, pads: [Pad; 4]) -> Result<()> {
        self.tick = self.tick.wrapping_add(1);
        if self.tick == 1 {
            self.sound.play(Path::new(ROOT), sound::TITLE);
        }
        if let Some(party) = &mut self.party {
            party.update(Path::new(ROOT), &self.menu, pads, self.tick);
            for id in party.noises() {
                self.sound.play(Path::new(ROOT), id);
            }
            if let (Some(group), _, arena, false, _) = party.drawing() {
                for (who, p) in (0..).zip(&group.players) {
                    self.sound.heard(Path::new(ROOT), arena, who, &p.heard);
                }
            }
            if party.exit {
                self.party = None;
                kumite_sdk::release_keys();
            }
            return Ok(());
        }
        if !self.paused {
            self.menu.floor_tick();
            for id in std::mem::take(&mut self.menu.adventure.board.noises) {
                self.sound.play(Path::new(ROOT), id);
            }
        }
        if self.menu.screen == Screen::Explore {
            if self.paused {
                return Ok(());
            }
            if self.menu.walking()
                && let Some(at) = self.menu.progress.quest.as_ref().map(|q| q.pos)
            {
                self.menu.prowl(&[at]);
            }
            let hero = &mut self.fight.players[0];
            let mut pad = if self.menu.strolls() {
                pads[0]
            } else {
                self.spent = !0;
                Pad::default()
            };
            self.spent &= pads[0].buttons;
            pad.buttons &= !self.spent;
            let mut from = [0; 2];
            self.menu.open_door(hero);
            let at_door = self.menu.at_door();
            if let Some(q) = self.menu.progress.quest.as_mut() {
                if at_door {
                    q.face = (hero.face * eye::ROUND as f32).round().to_array().map(|v| v as i32);
                }
                from = q.pos;
                hero.hp = q.hp.into();
                hero.handle(&q.pack, &mut pad, q.roomy());
                hero.grow(q.pack.status.bulk());
                hero.face = glam::Vec2::from_array(q.face.map(|v| v as f32)).normalize_or(glam::Vec2::NEG_Y);
            }
            if let (Some(q), Some(field)) = (&self.menu.progress.quest, &self.menu.adventure.field) {
                hero.ledge = pad.buttons & JUMP != 0 && field.ledge(q.pos, q.height, hero.face.to_array());
            }
            let by = hero.stroll(pad, self.menu.adventure.eye.yaw);
            if let Some(q) = &mut self.menu.progress.quest {
                // (a spell costs health here too)
                q.hp = hero.hp as u16;
            }
            self.menu.handle(hero, &mut self.fight.missiles);
            let whole = |v: glam::Vec2| v.round().to_array().map(|v| v as i32);
            let action = self.menu.field_stride(whole(by), whole(hero.face * eye::ROUND as f32), hero);
            // (he is on the next map then)
            if at_door && !self.menu.at_door() {
                hero.stand();
            }
            if let (Some(q), Some(field)) = (&self.menu.progress.quest, &self.menu.adventure.field) {
                let by = glam::Vec3::new((q.pos[0] - from[0]) as f32, 0., (q.pos[1] - from[1]) as f32);
                self.fight.missiles.roam(by, |x, z| field.valid([q.pos[0] + x as i32, q.pos[1] + z as i32]));
            }
            self.sound.heard(Path::new(ROOT), self.menu.arena, 0, &hero.heard);
            if self.menu.adventure.panel == Panel::Over && self.menu.adventure.timer == menu::adventure::GAME_OVER {
                self.sound.play(Path::new(ROOT), sound::OVER);
            }
            if matches!(action, Action::Load | Action::Preview) {
                self.load_match()?;
                if self.menu.screen != Screen::Battle {
                    kumite_sdk::release_keys();
                }
            }
            if self.menu.screen == Screen::Explore
                && let Some(q) = &self.menu.progress.quest
            {
                match q.place.villager() {
                    Some(v) => self.fight.players[1].explore(glam::Vec2::from_array(v.face.map(|v| v as f32)), false, self.tick),
                    None => self.fight.players[1].preview(self.tick),
                }
            }
            self.menu.look(None);
            return self.persist();
        }
        if self.menu.screen != Screen::Battle {
            if self.menu.attract(Path::new(ROOT))? == Action::Load {
                self.load_match()?;
            }
            if self.menu.screen == Screen::Select {
                for (player, locked) in self.fight.players.iter_mut().zip(self.menu.locked) {
                    if locked {
                        player.preview(self.tick);
                    }
                }
            }
            return Ok(());
        }
        if self.opening.on() {
            self.look();
            let stood = self.opening.stood();
            self.fight.players.iter_mut().for_each(|p| p.wait(stood));
            if let Some(call) = self.opening.step() {
                let voice = match call {
                    opening::Call::Ready => sound::READY,
                    opening::Call::Fight => sound::FIGHT,
                };
                self.sound.play(Path::new(ROOT), voice);
            }
            return Ok(());
        }
        if self.paused {
            return Ok(());
        }
        if self.ending.asks().is_some() {
            match self.ending.count(&mut self.fight) {
                Some(Asks::Continue(left)) if left % 96 == 0 && left > 0 => self.sound.play(Path::new(ROOT), sound::TICK),
                Some(_) => {}
                None if matches!(self.ending.asks(), Some(Asks::Continue(_))) => {
                    self.ending.give_up();
                    self.sound.play(Path::new(ROOT), sound::OVER);
                }
                None => {
                    self.ending.clear();
                    self.menu.home();
                }
            }
            return Ok(());
        }
        if self.ending.view() != View::Fight {
            let [a, b] = [pads[0], pads[1]];
            // (both pads turn the camera of a dance)
            let both = Pad { up: a.up || b.up, down: a.down || b.down, left: a.left || b.left, right: a.right || b.right, buttons: a.buttons | b.buttons, start: false };
            if self.ending.step(&mut self.fight, both) {
                self.voices();
            } else {
                self.go_on()?;
            }
            return Ok(());
        }
        let demo = self.menu.mode == Mode::Demo;
        self.round.step(&mut self.fight, &mut self.menu, [pads[0], pads[1]]);
        if demo && self.menu.mode != Mode::Demo {
            // (its pads are over)
            self.times(None)?;
        }
        self.look();
        if self.menu.mode != Mode::Quest {
            self.ending.around_throw(&mut self.fight);
        }
        self.persist()?;
        if self.ends() && self.fight.ended <= hud::VERDICT {
            self.ending.record(&self.fight);
        }
        if self.fight.ended > 120 && matches!(self.menu.mode, Mode::Demo | Mode::Replay) {
            if self.menu.mode == Mode::Demo {
                self.times(None)?;
            }
            self.menu.leave();
        } else if self.fight.ended > hud::VERDICT && self.ends() {
            if self.fight.repeats() {
                self.ending.replay(&mut self.fight);
                self.voices();
            } else {
                self.go_on()?;
            }
            return Ok(());
        } else if self.fight.ended > hud::VERDICT && self.won() {
            // (the hero of a Quest just goes on)
            self.press(0, Key::Start)?;
        } else if self.fight.ended > hud::VERDICT + 200 {
            // (the original does not wait for a button for ever)
            self.press(0, Key::Start)?;
            kumite_sdk::release_keys();
        }
        if self.menu.screen == Screen::Battle {
            for (who, p) in (0..).zip(&self.fight.players) {
                self.sound.heard(Path::new(ROOT), self.menu.arena, who, &p.heard);
            }
            if self.fight.ended == 1
                && self.menu.mode != Mode::Quest
                && let Some(id) = self.call()
            {
                self.sound.play(Path::new(ROOT), id);
            }
            if self.fight.ended == hud::VERDICT + 1 && self.menu.mode == Mode::Quest && self.fight.winner != Some(0) {
                self.sound.play(Path::new(ROOT), sound::OVER);
            }
        }
        Ok(())
    }
    fn paint(&mut self, view: [f32; 2]) -> Result<()> {
        if let Some((_, shapes)) = self.last.as_ref().filter(|(size, _)| *size == view) {
            kumite_sdk::draw(shapes.clone());
            return Ok(());
        }
        let mut p = paint::Painter::default();
        if let Some(ticks) = self.fade {
            self.scene.fade(&mut p, ticks);
        } else if let Some(show) = &self.show {
            self.scene.show(&mut p, view, show);
        } else if let Some(party) = &self.party {
            self.scene.party(&mut p, view, Path::new(ROOT), party, &self.menu)?;
        } else {
            let mut cue = self.opening.cue();
            if !self.opening.on() {
                (cue.view, cue.stand, cue.tick, cue.asks) = (self.ending.view(), self.ending.stand(), self.ending.tick(), self.ending.asks());
            }
            self.scene.paint(&mut p, view, &self.fight, &self.menu, self.paused, cue, self.tick);
            if self.menu.screen == Screen::Battle {
                hud::status(&mut p, view, &self.menu, &self.round, &self.fight, self.paused);
            }
        }
        if self.fade.is_none() {
            self.scene.keep(&p);
        }
        self.last = Some((view, p.0.clone()));
        kumite_sdk::draw(p.0);
        Ok(())
    }
}

/// None: it could not start, and said so.
pub struct Tobal(Option<Box<Play>>);
fn told<T>(r: Result<T>) -> Option<T> {
    r.map_err(|e| kumite_sdk::exit(&format!("Tobal 2 stopped. {e:#}"))).ok()
}
impl Game for Tobal {
    fn new() -> Self {
        kumite_fs::set_source(|path| kumite_sdk::file(path.to_str()?), |path| kumite_sdk::file_size(path.to_str()?));
        Self(told(Play::new()).map(Box::new))
    }
    fn tick(&mut self, input: &Input) {
        if let Some(play) = &mut self.0 {
            told(play.update(input));
        }
    }
    fn draw(&mut self, size: [f32; 2]) {
        if let Some(play) = &mut self.0 {
            told(play.paint(size));
        }
    }
}
#[cfg(all(target_os = "wasi", feature = "game"))]
kumite_sdk::game!(Tobal);
