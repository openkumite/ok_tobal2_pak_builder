//! Controller-driven field interaction and inventory screens.
use super::{shift, Action, Key, Menu, Screen};
use crate::rules::fight::{
    hop::JUMP,
    missile::{self, Deed, Missiles, Projectile},
    Fighter,
};
use crate::rules::quest::field::Over;
use crate::rules::{
    fight::{Pick, HEALTH},
    quest::{
        board::{self, Board, Said},
        eye::{self, Eye},
        field::{distance, Event, Field, Place, Swing},
        items,
        world::{self, Gate, Way, Words},
        Quest,
    },
};
use glam::{Vec2, Vec3};
use ok_pak_common::input::Pad;
use std::path::{Path, PathBuf};
#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
pub enum Panel {
    #[default]
    Walk,
    Talk,
    Status,
    Bag,
    /// Which one goes with this one of the bag?
    Mix(usize),
    Equip,
    Choose(usize),
    /// What the keeper of a shop asks.
    Deal(Deal),
    Rest,
    /// Through this door?
    Ask(Way),
    /// The hero starved, or the poison won.
    Over,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Deal {
    /// For what the hero laid down.
    Sell,
    /// For what the hero carries.
    Buy,
    /// How does one shop?
    Learn,
}
/// What the keeper in Tagaro says about it.
const LESSON: std::ops::Range<usize> = 8..15;
/// Ticks the end of a quest is shown.
pub const GAME_OVER: u16 = 320;
#[derive(Default)]
pub struct Adventure {
    /// A new Quest was begun in this tick.
    pub begun: bool,
    root: PathBuf,
    pub available: bool,
    pub field: Option<Field>,
    pub panel: Panel,
    pub row: usize,
    pub board: Board,
    /// The keeper has told how one shops.
    taught: bool,
    /// How long the end of the quest is still shown.
    pub timer: u16,
    pub anchor: [i32; 2],
    pub eye: Eye,
    pub lines: Vec<String>,
    pub line: usize,
    dialogue: Vec<u8>,
    /// What the hero has let go and does not lie yet.
    pub air: Vec<Projectile>,
    /// The door that swings open, where it leads to, and what to say then.
    opening: Option<(usize, Way, &'static str)>,
    /// How long the relic has flown at the barrier, and where that leads to.
    sealing: Option<(u16, Way)>,
    /// Where the hero looked who opens it with his own hand.
    hand: Option<[f32; 2]>,
}
impl Adventure {
    /// The relic that flies to the barrier: where, how high, and how far it has turned.
    pub fn relic(&self) -> Option<([i32; 2], i32, i32)> {
        world::relic(self.sealing?.0)
    }
    /// The walls of the room of a fight push one who has moved, or keep him where he was (0x8009e898).
    pub fn confine(&self, actor: &mut Fighter, old: Vec2) {
        let Some(field) = &self.field else { return };
        let origin = Vec2::from_array(self.anchor.map(|v| v as f32));
        let ground = field.height(self.anchor);
        let free = |v: Vec2| {
            let at = (origin + v).to_array().map(|x| x.round() as i32);
            let (to, _) = field.settle(at, ground)?;
            Some(if to == at { v } else { Vec2::from_array(to.map(|v| v as f32)) - origin })
        };
        let pos = actor.pos;
        actor.pos = [pos, Vec2::new(pos.x, old.y), Vec2::new(old.x, pos.y)].into_iter().find_map(free).unwrap_or(old);
    }
    /// The same for what flies: it was there before.
    pub fn bound(&self, missiles: &mut Missiles, flown: &[Vec3]) {
        let Some(field) = &self.field else { return };
        let origin = self.anchor.map(|v| v as f32);
        // (a missile that is new or has changed its list is at most a step from a place in the room)
        if flown.len() == missiles.all().count() {
            for (p, old) in missiles.all_mut().zip(flown) {
                p.collide(*old, |x, z| field.valid([origin[0] + x, origin[1] + z].map(|v| v.round() as i32)));
            }
        }
    }
    /// What is still in the air stays where the hero leaves.
    fn gather(&mut self, q: &mut Quest) {
        q.litter.extend(self.air.drain(..).filter_map(|p| p.lies()));
    }
}
// Preserve explicit line breaks in the converted messages and wrap long
// lines before pagination. The English prologue uses five rows per page.
fn pages(message: &str) -> Vec<String> {
    let mut rows = Vec::new();
    for line in message.lines() {
        let mut rest = line;
        while let Some((end, _)) = rest.char_indices().nth(23) {
            let split = rest[..end].rfind(' ').filter(|&i| i > 0).unwrap_or(end);
            rows.push(&rest[..split]);
            rest = rest[split..].trim_start();
        }
        rows.push(rest);
    }
    rows.chunks(5).map(|lines| lines.join("\n")).collect()
}

impl Adventure {
    pub fn open(root: &Path) -> Self {
        items::load(root);
        let dialogue = kumite_fs::read(&root.join("raw/1095.bin")).unwrap_or_default();
        let available = !dialogue.is_empty() && kumite_fs::exists(&root.join("raw/1049.bin"));
        Self { root: root.to_owned(), available, dialogue, ..Default::default() }
    }
    /// The door that another hero of the party opens.
    pub fn see_doors(&mut self, other: &Self) {
        if let (Some((door, ..)), Some(from), Some(field)) = (other.opening, &other.field, &mut self.field)
            && let (Some(from), Some(swing)) = (from.swings.get(door), field.swings.get_mut(door))
        {
            *swing = *from;
        }
    }
    pub fn panel(&mut self, panel: Panel) {
        self.panel = panel;
        self.row = 0;
        self.timer = 0;
    }
    fn note(&mut self, text: impl Into<String>) {
        self.board.take(&mut Said::from(text), false);
    }
    fn talk(&mut self, q: &mut Quest) {
        let (group, said) = q.say();
        self.lines.clear();
        self.line = 0;
        if q.place == Place::Palace
            && let Ok(bytes) = kumite_fs::read(&self.root.join("parts/prologue.txt"))
            && let Ok(s) = std::str::from_utf8(&bytes)
        {
            self.lines.extend(pages(s));
        }
        for i in said {
            if let Some(line) = ok_tobal2_converter::quest::message(&self.dialogue, group, i) {
                self.lines.extend(pages(&line));
            }
        }
        if self.lines.is_empty() {
            if world::trades(q.place) {
                return self.bargain(q, None);
            }
            if !world::remembers(q.place) {
                return;
            }
            self.lines.push("Want to save?".into());
        }
        self.panel(Panel::Talk);
    }
    /// After the greeting the keeper of a shop asks about a deal, and about the next one after an answer (0x800957a4).
    fn bargain(&mut self, q: &Quest, last: Option<Deal>) {
        let (offer, owes) = (q.offer(), q.pack.owes());
        let (deal, line) = match last {
            None if offer > 0 => (Deal::Sell, format!("I'll buy that\nfor {offer} Mol.\nWhat do you say?")),
            None | Some(Deal::Sell) if owes > 0 => (Deal::Buy, format!("That item will cost\nyou {owes} Mol.\nHow about it?")),
            // (0x80095adc: only in Tagaro)
            None if q.place == Place::Store => (Deal::Learn, "Want to learn\nhow to shop?".into()),
            _ => return self.panel(Panel::Walk),
        };
        (self.lines, self.line) = (vec![line], 0);
        self.panel(Panel::Deal(deal));
    }
}
impl Menu {
    pub fn explore(&mut self) -> Action {
        self.dirty = true;
        let Some(q) = &mut self.progress.quest else { return Action::None };
        self.screen = Screen::Explore;
        let a = &mut self.adventure;
        a.panel(Panel::Walk);
        if q.finished() {
            a.field = None;
            return Action::None;
        }
        (a.opening, a.hand, a.sealing) = (None, None, None);
        // (saves from when the shop had a list)
        q.lay_out();
        let old = a.field.take();
        let Ok(mut field) = Field::load(&a.root, q) else {
            a.available = false;
            self.page(Screen::Quest, 2);
            return Action::None;
        };
        if let Some(old) = &old {
            field.go_on(old, q);
        }
        let place = (q.pos != [0; 2]).then(|| field.land(q.pos, q.height)).flatten();
        (q.pos, q.height) = place.unwrap_or_else(|| (field.spawn, field.height(field.spawn)));
        q.moving = false;
        self.picks[0] = Pick { slot: q.hero, alternate: q.alternate };
        q.dress();
        self.starting_hp = [i32::from(q.hp), q.opponent().map_or(HEALTH, |r| r.enemy.life.into())];
        let enemy = q.enemy();
        // The nearest opponent is loaded before the fight.
        let there = field.sites.iter().enumerate().filter(|&(i, _)| field.open(q, i));
        let there = there.filter_map(|(_, s)| if let Event::Encounter(slot) = s.event { Some((distance(q.pos, s.at), slot)) } else { None });
        let preview = there.min().map(|n| n.1);
        a.anchor = match field.sites.get(usize::from(q.cell)).filter(|_| enemy.is_some()) {
            Some(site) => field.stage(site.at),
            None => q.pos,
        };
        if enemy.is_some() {
            field.begin(q, q.cell.into(), a.anchor);
        } else {
            field.end(q);
        }
        a.field = Some(field);
        if let Some(item) = q.found.take() {
            q.got(item);
        }
        if q.place == Place::Palace {
            a.talk(q);
        }
        let villager = q.place.villager().map(|v| v.slot);
        self.picks[1] = Pick::first(enemy.or(preview).or(villager).unwrap_or(usize::from(q.hero == 0)));
        if let Some(slot) = enemy {
            self.progress.encounter(slot);
            return self.battle();
        }
        Action::Preview
    }
    pub fn walking(&self) -> bool {
        self.screen == Screen::Explore && self.adventure.panel == Panel::Walk
    }
    /// Whether the hero has something before him to take, or one to talk to.
    pub fn reaches(&self) -> bool {
        let (Some(q), Some(field)) = (&self.progress.quest, &self.adventure.field) else { return false };
        q.at_feet().is_some() || field.near(q).is_some_and(|(_, e)| !matches!(e, Event::Encounter(_)))
    }
    /// One tick of the opponents of the floor.
    pub fn prowl(&mut self, heroes: &[[i32; 2]]) {
        if let (Some(field), Some(q)) = (&mut self.adventure.field, &self.progress.quest) {
            field.prowl(q, heroes);
        }
    }
    /// One tick of the floor, in a fight too.
    pub fn floor_tick(&mut self) {
        let board = &mut self.adventure.board;
        if let Some(q) = &mut self.progress.quest {
            board.take(&mut q.pack.said, false);
        }
        board.tick();
        if let (Some(field), Some(q)) = (&mut self.adventure.field, &mut self.progress.quest) {
            field.step(q.pos);
            if std::mem::take(&mut q.pack.reveals) {
                field.reveal();
            }
        }
    }
    /// One tick of a hero whose pad says where to go on the picture.
    #[cfg(test)]
    pub fn field_tick(&mut self, pad: Pad) -> Action {
        self.field_go(|q, field| q.walk(field, i32::from(pad.right) - i32::from(pad.left), i32::from(pad.down) - i32::from(pad.up)))
    }
    /// Whether the hero can go where the pad says now.
    pub fn strolls(&self) -> bool {
        self.walking() && self.adventure.opening.is_none() && self.adventure.sealing.is_none() && self.progress.quest.as_ref().is_some_and(|q| q.pack.status.out == 0 && q.drop == 0 && !q.finished())
    }
    /// The hero takes a door in the hand that opens, if he has a clip for it.
    pub fn open_door(&mut self, hero: &mut Fighter) {
        let a = &mut self.adventure;
        let (Some((door, ..)), None, Some(q)) = (a.opening, a.hand, &mut self.progress.quest) else { return };
        let Some(swing) = a.field.as_ref().and_then(|f| f.swings.get(door)) else { return };
        let (at, face, clip) = swing.hand(q.pos);
        if hero.open_door(clip) {
            (q.pos, a.hand) = (at, Some(face));
            hero.face = face.into();
        }
    }
    /// Whether the hero is on his way through a door that he opens.
    pub fn at_door(&self) -> bool {
        self.adventure.hand.is_some()
    }
    /// One tick of a hero who goes so far and then looks there.
    pub fn field_stride(&mut self, by: [i32; 2], face: [i32; 2], hero: &mut Fighter) -> Action {
        // (nothing stops him on the way through a door)
        if let (Some(q), Some(_)) = (&mut self.progress.quest, self.adventure.hand) {
            q.pos = [q.pos[0] + by[0], q.pos[1] + by[1]];
        }
        if let Some(q) = self.progress.quest.as_mut().filter(|_| self.screen == Screen::Explore) {
            q.face = face;
        }
        self.field_go(|q, field| {
            let rise = q.go(field, by, hero.over(), hero.ends());
            if q.over != Over::Ground {
                hero.stay(rise as f32);
            }
        })
    }
    /// One tick of a hero where nobody fights, with the pad as seen from a camera with this heading.
    pub fn roam(&mut self, hero: &mut Fighter, missiles: &mut Missiles, mut pad: Pad, yaw: i32) -> Action {
        self.open_door(hero);
        let at_door = self.at_door();
        let mut from = [0; 2];
        if let Some(q) = self.progress.quest.as_mut() {
            if at_door {
                q.face = (hero.face * eye::ROUND as f32).round().to_array().map(|v| v as i32);
            }
            from = q.pos;
            hero.hp = q.hp.into();
            hero.handle(&q.pack, &mut pad, q.roomy());
            hero.grow(q.pack.status.bulk());
            hero.face = glam::Vec2::from_array(q.face.map(|v| v as f32)).normalize_or(glam::Vec2::NEG_Y);
        }
        if let (Some(q), Some(field)) = (&self.progress.quest, &self.adventure.field) {
            hero.ledge = pad.buttons & JUMP != 0 && field.ledge(q.pos, q.height, hero.face.to_array());
        }
        let by = hero.stroll(pad, yaw);
        if let Some(q) = &mut self.progress.quest {
            // (a spell costs health here too)
            q.hp = hero.hp as u16;
        }
        self.handle(hero, missiles);
        let whole = |v: glam::Vec2| v.round().to_array().map(|v| v as i32);
        let action = self.field_stride(whole(by), whole(hero.face * eye::ROUND as f32), hero);
        // (the hero is on the next map then)
        if at_door && !self.at_door() {
            hero.stand();
        }
        if let (Some(q), Some(field)) = (&self.progress.quest, &self.adventure.field) {
            let by = Vec3::new((q.pos[0] - from[0]) as f32, 0., (q.pos[1] - from[1]) as f32);
            missiles.roam(by, |x, z| field.valid([q.pos[0] + x as i32, q.pos[1] + z as i32]));
        }
        action
    }
    /// One tick of the hero's hands where nobody fights, and of what they let go.
    pub fn handle(&mut self, hero: &mut Fighter, missiles: &mut Missiles) {
        missiles.release(0, hero);
        let (a, Some(q)) = (&mut self.adventure, &mut self.progress.quest) else { return };
        let here = Vec3::new(q.pos[0] as f32, 0., q.pos[1] as f32);
        a.air.extend(missiles.take().into_iter().map(|mut p| {
            p.pos += here;
            p
        }));
        if let Some(deed) = hero.finish(&mut q.pack, &mut q.hp) {
            self.dirty = true;
            if deed == Deed::Take {
                q.pick_up();
            }
        }
        let Some(field) = &a.field else { return };
        a.air.retain_mut(|p| {
            let still = p.drift(|x, z| field.valid([x, z].map(|v| v.round() as i32)));
            for (item, at) in &mut q.litter {
                if let Some(mixed) = p.meets(Vec3::new(at[0] as f32, missile::REST, at[1] as f32), *item, &q.pack) {
                    *item = mixed;
                    return false;
                }
            }
            if still {
                q.litter.extend(p.lies());
            }
            !still
        });
    }
    /// One tick of the camera: `fighter` is the hero in a fight, about its middle.
    pub fn look(&mut self, fighter: Option<([f32; 2], [f32; 2])>) {
        let a = &mut self.adventure;
        let (Some(q), Some(field)) = (&self.progress.quest, &a.field) else { return };
        let (at, height, face) = match fighter {
            Some((at, face)) => ([0, 1].map(|i| a.anchor[i] + at[i] as i32), field.height(a.anchor), face),
            None => (q.pos, q.height + q.drop, q.face.map(|v| v as f32)),
        };
        a.eye.follow(field.room, field.stand, [at[0], height, at[1]], eye::heading(face.into()));
    }
    fn field_go(&mut self, go: impl FnOnce(&mut Quest, &Field)) -> Action {
        let a = &mut self.adventure;
        let Some(q) = &mut self.progress.quest else { return Action::None };
        if q.finished() {
            return Action::None;
        }
        let Some(field) = &a.field else { return Action::None };
        a.timer = a.timer.saturating_sub(1);
        if a.panel == Panel::Over && a.timer == 0 {
            q.fail();
            self.dirty = true;
            self.home();
            return Action::None;
        }
        if let Some((tick, way)) = a.sealing {
            q.moving = false;
            q.sink_in();
            a.sealing = Some((tick + 1, way));
            return if a.relic().is_none() { self.arrive(way, "") } else { Action::None };
        }
        // (the hero waits for the door)
        if let Some((door, way, said)) = a.opening {
            q.moving = false;
            let through = |s: &Swing| a.hand.map_or(s.passes(), |face| s.passed(q.pos, face) || s.shut());
            return if field.swings.get(door).is_none_or(through) { self.arrive(way, said) } else { Action::None };
        }
        let rest = a.panel == Panel::Rest;
        let walk = a.panel == Panel::Walk;
        q.moving = false;
        if walk || rest {
            q.pack.clock(&mut q.hp, rest, q.place == Place::Dungeon);
            if q.hp == 0 {
                a.panel(Panel::Over);
                a.timer = GAME_OVER;
                return Action::None;
            }
            if rest && !q.pack.tired(q.hp) {
                a.panel(Panel::Walk);
                self.dirty = true;
                return Action::None;
            }
            self.dirty |= q.pack.time.is_multiple_of(180);
        } else {
            q.pack.other_ticks = q.pack.other_ticks.saturating_add(1);
        }
        if walk && q.pack.status.out == 0 {
            go(q, field);
            if q.fell {
                a.gather(q);
                q.descend(q.pos);
                return self.explore();
            }
            // (nobody is met half up a ledge)
            if q.over == Over::Ledge {
                return Action::None;
            }
            if let Some(way) = field.enters(q) {
                return self.through(way);
            }
            if q.drop == 0
                && let Some((i, slot)) = field.meets(q)
            {
                q.cell = i as u8;
                q.pending = Some(slot);
                a.gather(q);
                return self.explore();
            }
        }
        Action::None
    }
    fn arrive(&mut self, way: Way, said: &str) -> Action {
        let Some(q) = &mut self.progress.quest else { return Action::None };
        self.adventure.gather(q);
        q.travel(way);
        let next = self.explore();
        if !said.is_empty() {
            self.adventure.note(said);
        }
        next
    }
    /// Up to a door, which may be shut.
    fn through(&mut self, way: Way) -> Action {
        let a = &mut self.adventure;
        let Some(q) = &mut self.progress.quest else { return Action::None };
        self.dirty = true;
        // (one who has to stay does not ask again at once)
        q.passed = true;
        a.line = 0;
        match q.gate(&way) {
            Gate::Open(said) => {
                if let Some(door) = a.field.as_mut().and_then(|f| f.swing(way)) {
                    a.opening = Some((door, way, said));
                    return Action::None;
                }
                return self.arrive(way, said);
            }
            Gate::Ask(question) => {
                a.lines = vec![question];
                a.panel(Panel::Ask(way));
            }
            Gate::Shut(words) => {
                a.lines = match words {
                    Words::None => return Action::None,
                    Words::Text(text) => vec![text],
                    Words::Message(group, n) => ok_tobal2_converter::quest::message(&a.dialogue, group, n).map_or_else(Vec::new, |m| pages(&m)),
                };
                a.panel(Panel::Talk);
            }
        }
        Action::None
    }
    pub fn field_key(&mut self, key: Key) -> Action {
        use Panel::*;
        let a = &mut self.adventure;
        let Some(q) = &mut self.progress.quest else { return Action::None };
        if q.finished() {
            self.home();
            return Action::None;
        }
        if a.panel == Panel::Over {
            if key == Key::Start {
                a.timer = 1;
            }
            return Action::None;
        }
        if a.opening.is_some() || a.sealing.is_some() {
            return Action::None;
        }
        let back = matches!(key, Key::Back | Key::Button(3));
        let confirm = matches!(key, Key::Start | Key::Button(0..=2));
        let prev = matches!(key, Key::Left | Key::Up);
        if back {
            self.dirty = true;
            match a.panel {
                Walk => self.page(Screen::Quest, 1),
                Talk if q.place == Place::Palace => {
                    q.visit(Place::Inn);
                    return self.explore();
                }
                Bag | Equip => a.panel(Status),
                Choose(_) => a.panel(Equip),
                Mix(_) => a.panel(Bag),
                _ => a.panel(Walk),
            }
            return Action::None;
        }
        if !confirm {
            let n = match a.panel {
                Bag => 2 * items::BAG,
                Choose(_) | Mix(_) => items::BAG,
                Equip => 5,
                Status => 3,
                Ask(_) | Deal(_) => 2,
                _ => return Action::None,
            };
            let (col, wide) = (a.row % items::ACROSS, matches!(key, Key::Left | Key::Right));
            a.row = match a.panel {
                // (two rows of the bag, which end at the sides)
                Bag | Choose(_) | Mix(_) => match (wide, prev) {
                    (true, true) => a.row - usize::from(col > 0),
                    (true, false) => a.row + usize::from(col + 1 < items::ACROSS),
                    (false, true) => a.row.checked_sub(items::ACROSS).unwrap_or(a.row),
                    (false, false) => a.row + if a.row + items::ACROSS < n { items::ACROSS } else { 0 },
                },
                Equip if !wide => a.row,
                _ => shift(a.row, prev, n),
            };
            return Action::None;
        }
        self.dirty = true;
        let row = a.row;
        match a.panel {
            Walk => {
                if matches!(key, Key::Start | Key::Button(2)) {
                    a.panel(Status);
                } else if q.pick_up() {
                } else if let Some((index, event)) = a.field.as_ref().and_then(|f| f.near(q)) {
                    match event {
                        Event::Travel(way) => return self.through(way),
                        Event::Talk | Event::Shop => {
                            a.taught = false;
                            a.talk(q);
                        }
                        Event::Stairs => {
                            a.gather(q);
                            q.descend(a.field.as_ref().map_or(q.pos, |f| f.sites[index].at));
                            return self.explore();
                        }
                        Event::Encounter(slot) => {
                            q.cell = index as u8;
                            q.pending = Some(slot);
                            a.gather(q);
                            return self.explore();
                        }
                    }
                } else if q.pack.held.is_some() {
                    q.pack.stow();
                }
            }
            Talk => {
                a.line += 1;
                if a.line >= a.lines.len() {
                    if q.place == Place::Palace {
                        q.visit(Place::Inn);
                        return self.explore();
                    }
                    a.panel(Walk);
                    if world::trades(q.place) && !a.taught {
                        a.bargain(q, None);
                    }
                    if world::remembers(q.place) {
                        q.save();
                        q.told = true;
                        a.note("SAVED");
                    }
                }
            }
            Status => match row {
                0 => a.panel(Bag),
                1 if q.pack.tired(q.hp) => a.panel(Rest),
                1 => a.note("CANNOT REST"),
                _ => a.panel(Equip),
            },
            // (one can only look at the key items)
            Bag if row >= items::BAG => q.pack.said.hear(board::REFUSED),
            Bag if key == Key::Button(1) => {
                if q.pack.bag.get(row).is_some() {
                    a.panel(Mix(row));
                    a.row = row;
                }
            }
            Bag if key == Key::Button(2) => {
                q.put_down(row);
            }
            Bag => {
                // (0x800a6094: it is closed when there was nothing in the hand)
                let empty = q.pack.held.is_none();
                q.pack.arm(row);
                if empty && q.pack.held.is_some() {
                    a.panel(Walk);
                }
            }
            Mix(first) => {
                q.pack.mix(first, row);
                a.panel(Bag);
            }
            Rest => a.panel(Walk),
            Over => {}
            Equip => {
                if q.pack.frees(row) {
                    a.panel(Choose(row));
                }
            }
            Choose(i) => {
                if q.pack.change(i, row, &mut q.hp) {
                    a.panel(Equip);
                    a.row = i;
                }
            }
            Ask(way) => {
                a.panel(Walk);
                if row == 0 {
                    if q.place == Place::Land(world::BARRIER) {
                        a.sealing = Some((0, way));
                        return Action::None;
                    }
                    a.gather(q);
                    q.travel(way);
                    return self.explore();
                }
            }
            Deal(deal) => {
                match deal {
                    _ if row != 0 => {}
                    self::Deal::Sell => q.sell(),
                    self::Deal::Buy => q.pack.pay(),
                    self::Deal::Learn => {
                        a.taught = true;
                        a.lines = LESSON.filter_map(|i| ok_tobal2_converter::quest::message(&a.dialogue, 14, i)).flat_map(|m| pages(&m)).collect();
                        a.line = 0;
                        a.panel(Talk);
                        return Action::None;
                    }
                }
                a.bargain(q, Some(deal));
            }
        }
        Action::None
    }
}

#[cfg(test)]
mod tests {
    use super::super::Mode;
    use super::*;
    use crate::rules::{fight::catalog, quest::items::Item};
    use anyhow::{Context, Result};
    #[test]
    #[ignore = "requires OK_TOBAL2_EXPORT"]
    fn the_hero_throws_drinks_and_puts_down_where_nobody_fights() -> anyhow::Result<()> {
        use crate::rules::{
            fight::{catalog, Fight},
            quest::items::Item,
        };
        use anyhow::Context;
        let root = PathBuf::from(std::env::var_os("OK_TOBAL2_EXPORT").context("disc")?);
        let mut m = Menu::new(false);
        m.roster = catalog(&root)?;
        m.adventure = Adventure::open(&root);
        for key in [Key::Down, Key::Down, Key::Start, Key::Start, Key::Start, Key::Back] {
            m.input(0, key);
        }
        m.progress.quest.as_mut().context("Quest")?.visit(Place::Town);
        m.explore();
        let mut f = Fight::load(&root)?;
        // Ticks with these buttons, and what lies there then.
        let go = |m: &mut Menu, f: &mut Fight, buttons: u8, ticks: usize| {
            for _ in 0..ticks {
                let mut pad = Pad { buttons, ..Pad::default() };
                let q = m.progress.quest.as_ref().unwrap();
                f.players[0].handle(&q.pack, &mut pad, q.roomy());
                f.players[0].stroll(pad, 0);
                m.handle(&mut f.players[0], &mut f.missiles);
            }
        };
        let q = m.progress.quest.as_mut().context("Quest")?;
        q.litter.clear();
        (q.hp, q.pack.held) = (100, Some(Item::new(59)));
        let from = q.pos;
        go(&mut m, &mut f, 10, 40);
        let quest = |m: &Menu| m.progress.quest.clone().unwrap();
        assert_eq!((quest(&m).pack.held, quest(&m).litter.len(), m.adventure.air.len()), (None, 0, 1));
        // (the buttons do nothing else while they are held)
        go(&mut m, &mut f, 10, 260);
        assert_eq!((quest(&m).litter.len(), m.adventure.air.len()), (1, 0));
        let (item, at) = quest(&m).litter[0];
        assert!(item == Item::new(59) && distance(at, from) > 1000 * 1000, "{at:?} {from:?}");
        // It is put down at the feet, and taken from there.
        let q = m.progress.quest.as_mut().context("Quest")?;
        q.litter.clear();
        q.pack.held = Some(Item::new(11));
        go(&mut m, &mut f, 0, 2);
        go(&mut m, &mut f, 12, 120);
        assert_eq!((quest(&m).pack.held, quest(&m).litter.len()), (None, 1));
        assert_eq!(quest(&m).at_feet().map(|f| f.1), Some(Item::new(11)));
        go(&mut m, &mut f, 0, 2);
        assert!(f.players[0].begins(Deed::Take));
        go(&mut m, &mut f, 0, 60);
        assert_eq!((quest(&m).pack.held, quest(&m).litter.len()), (Some(Item::new(11)), 0));
        // The potion heals in the middle of the clip.
        go(&mut m, &mut f, 9, 4);
        assert_eq!(quest(&m).hp, 100);
        go(&mut m, &mut f, 9, 40);
        assert_eq!((quest(&m).hp, quest(&m).pack.held), (200, None));
        Ok(())
    }
    #[test]
    fn long_messages_keep_the_end_of_every_line() {
        let input = "one\ntwo\nthree\nfour\nfive\nsix seven eight nine ten\n01234567890123456789012éEND";
        let output = pages(input);
        assert_eq!(output[0], "one\ntwo\nthree\nfour\nfive");
        assert!(output.iter().all(|p| p.lines().count() <= 5 && p.lines().all(|l| l.chars().count() <= 23)));
        assert_eq!(output.join("").split_whitespace().collect::<String>(), input.split_whitespace().collect::<String>());
    }
    #[test]
    #[ignore = "needs OK_TOBAL2_EXPORT"]
    fn new_game_return_to_town_and_resume_inventory() -> Result<()> {
        let root = PathBuf::from(std::env::var_os("OK_TOBAL2_EXPORT").context("disc")?);
        let mut m = Menu::new(false);
        m.roster = catalog(&root)?;
        m.adventure = Adventure::open(&root);
        for key in [Key::Down, Key::Down, Key::Start, Key::Start, Key::Right, Key::Up, Key::Start] {
            m.input(0, key);
        }
        assert_eq!(m.mode, Mode::Quest);
        assert_eq!(m.screen, Screen::Explore);
        assert_eq!(m.adventure.panel, Panel::Talk);
        assert_eq!(m.picks[0], Pick { slot: 1, alternate: true });
        for _ in 0..20 {
            if m.adventure.panel != Panel::Talk {
                break;
            }
            m.input(0, Key::Button(0));
        }
        assert_eq!(m.progress.quest.as_ref().unwrap().place, Place::Inn);
        m.progress.quest.as_mut().unwrap().visit(Place::Store);
        m.explore();
        // Six things lie in the shop. The hero takes one, which is not paid.
        let q = m.progress.quest.as_mut().unwrap();
        assert!(q.litter.len() == 6 && q.litter.iter().all(|l| l.0.unpaid()));
        (q.pack.gold, q.pack.bag) = (200, vec![Item::new(42)]);
        q.litter = vec![(Item::new(33).owned(true), [8704, 5632]), (Item::new(1).owned(true), [8704, 7168])];
        let clerk = q.pos;
        q.pos = [8704, 5000];
        m.input(0, Key::Button(0));
        let quest = |m: &Menu| m.progress.quest.clone().unwrap();
        assert_eq!((quest(&m).pack.owes(), quest(&m).litter.len()), (160, 1));
        let Some(Event::Travel(out)) = m.adventure.field.as_ref().unwrap().sites.iter().map(|s| s.event).find(|e| matches!(e, Event::Travel(_))) else { unreachable!() };
        m.through(out);
        assert_eq!((quest(&m).place, m.adventure.panel), (Place::Store, Panel::Walk));
        // The meat of the hero is for sale.
        let q = m.progress.quest.as_mut().unwrap();
        q.pos = clerk;
        assert!(q.put_down(0));
        let worth = Item::new(42).worth();
        assert_eq!((q.offer(), q.pack.bag.len()), (worth, 0));
        let ask = |m: &mut Menu| {
            // (what lies at the feet comes first)
            m.progress.quest.as_mut().unwrap().litter.iter_mut().filter(|l| !l.0.unpaid()).for_each(|l| l.1 = [12000, 7000]);
            for _ in 0..20 {
                m.input(0, Key::Button(0));
                if let Panel::Deal(deal) = m.adventure.panel {
                    return deal;
                }
            }
            unreachable!()
        };
        assert_eq!(ask(&mut m), Deal::Sell);
        m.input(0, Key::Button(0));
        assert_eq!((m.adventure.panel, quest(&m).pack.gold, quest(&m).offer()), (Panel::Deal(Deal::Buy), 200 + worth, 0));
        m.input(0, Key::Down);
        m.input(0, Key::Button(0));
        assert_eq!((m.adventure.panel, quest(&m).pack.owes()), (Panel::Walk, 160));
        assert_eq!(ask(&mut m), Deal::Buy);
        m.input(0, Key::Button(0));
        assert_eq!((m.adventure.panel, quest(&m).pack.owes(), quest(&m).pack.gold), (Panel::Walk, 0, 40 + worth));
        // Without a deal the keeper tells how it goes.
        assert_eq!(ask(&mut m), Deal::Learn);
        m.input(0, Key::Button(0));
        for _ in 0..20 {
            assert!(matches!(m.adventure.panel, Panel::Talk | Panel::Walk));
            if m.adventure.panel == Panel::Talk {
                m.input(0, Key::Button(0));
            }
        }
        // (what is to be worn has to be in the bag)
        assert!(m.progress.quest.as_mut().unwrap().pack.stow());
        for key in [Key::Start, Key::Up, Key::Button(0), Key::Button(0), Key::Button(0)] {
            m.input(0, key);
        }
        assert_eq!(m.adventure.panel, Panel::Equip);
        // The bag has two rows of four, and the cursor stops at their ends.
        m.adventure.panel(Panel::Bag);
        let mut go = |key| {
            m.input(0, key);
            m.adventure.row
        };
        assert_eq!([Key::Left, Key::Up, Key::Right, Key::Down].map(&mut go), [0, 0, 1, 5]);
        assert_eq!([Key::Right, Key::Right, Key::Right, Key::Up].map(&mut go), [6, 7, 7, 3]);
        // Below them is a page with two more.
        assert_eq!([Key::Down, Key::Down, Key::Down, Key::Down, Key::Up].map(&mut go), [7, 11, 15, 15, 11]);
        m.adventure.panel(Panel::Equip);
        for _ in 0..3 {
            m.input(0, Key::Back);
        }
        assert_eq!(m.screen, Screen::Quest);
        let save = serde_json::to_vec(&m.progress)?;
        m.progress = serde_json::from_slice(&save)?;
        m.progress.sanitize();
        m.input(0, Key::Start);
        assert_eq!(m.screen, Screen::Explore);
        let q = m.progress.quest.as_ref().unwrap();
        assert_eq!(q.pack.gems[0], Some(Item::new(33)));
        assert_eq!((q.pack.gold, q.litter.len()), (40 + worth, 2));
        assert!(q.alternate);
        assert_eq!(q.hero, 1);
        // The door of the shop swings open before the hero goes through.
        m.progress.quest.as_mut().unwrap().visit(Place::Lobby);
        m.explore();
        let field = m.adventure.field.as_ref().unwrap();
        let (i, _) = field.sites.iter().enumerate().find(|(_, s)| matches!(s.event, Event::Travel(w) if w.place == Place::Town)).context("door")?;
        let Event::Travel(way) = field.sites[i].event else { unreachable!() };
        let shut = field.swings[0].angle();
        m.through(way);
        let mut waited = 0;
        while m.progress.quest.as_ref().unwrap().place == Place::Lobby {
            m.floor_tick();
            m.field_tick(Default::default());
            waited += 1;
            assert!(waited < 60);
            assert!(m.adventure.field.as_ref().unwrap().swings[0].angle() <= shut || waited > 40);
        }
        assert!(waited > 30);
        // The hero starves, and has only what the priest remembers.
        m.progress.quest.as_mut().unwrap().visit(Place::Temple);
        m.explore();
        let priest = m.adventure.field.as_ref().unwrap().sites.iter().find(|s| s.event == Event::Talk).context("priest")?.at;
        m.progress.quest.as_mut().unwrap().pos = priest;
        for _ in 0..20 {
            if m.adventure.panel == Panel::Walk && m.progress.quest.as_ref().unwrap().told {
                break;
            }
            m.input(0, Key::Button(0));
        }
        let q = m.progress.quest.as_mut().unwrap();
        assert!(q.told);
        q.pack.gold = 7;
        q.visit(Place::Dungeon);
        m.explore();
        let q = m.progress.quest.as_mut().unwrap();
        (q.hp, q.pack.stamina) = (1, 0);
        for _ in 0..400 {
            m.field_tick(Default::default());
            if m.adventure.panel == Panel::Over {
                break;
            }
        }
        assert_eq!(m.adventure.panel, Panel::Over);
        for _ in 0..400 {
            m.field_tick(Default::default());
            if m.screen == Screen::Title {
                break;
            }
        }
        assert_eq!(m.screen, Screen::Title);
        let q = m.progress.quest.as_ref().unwrap();
        assert_eq!((q.place, q.pack.gold), (Place::Temple, 40 + worth));
        assert!(q.hp > 1);
        Ok(())
    }
}
