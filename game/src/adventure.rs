//! Controller-driven field interaction and inventory screens.
use super::{shift, Action, Key, Menu, Screen};
use crate::rules::{
    fight::{Pick, HEALTH},
    quest::{
        field::{Event, Field, Place},
        items, Quest,
    },
};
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
    Shop,
    Buy,
    Sell,
    Rest,
    Travel,
    /// The hero starved, or the poison won.
    Over,
}
/// Ticks the end of a quest is shown.
pub const GAME_OVER: u16 = 320;
#[derive(Default)]
pub struct Adventure {
    root: PathBuf,
    pub available: bool,
    pub field: Option<Field>,
    pub panel: Panel,
    pub row: usize,
    pub note: String,
    pub timer: u16,
    pub anchor: [i32; 2],
    pub lines: Vec<String>,
    pub line: usize,
    dialogue: Vec<u8>,
    /// How often one has talked at each place.
    met: std::collections::BTreeMap<&'static str, usize>,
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
    pub fn panel(&mut self, panel: Panel) {
        self.panel = panel;
        self.row = 0;
        self.timer = 0;
    }
    fn note(&mut self, text: impl Into<String>) {
        self.note = text.into();
        self.timer = 115;
    }
    fn talk(&mut self, q: &Quest) {
        let met = self.met.entry(q.place.name()).or_default();
        let (group, said): (usize, Vec<usize>) = match (q.place, *met) {
            // (0x8009594c, 0x80095c14, 0x80095adc, 0x800959ec)
            (Place::Lobby, 0) => (16, (0..4).collect()),
            (Place::Lobby, _) => (16, vec![4]),
            (Place::Temple, 0) => (19, (0..7).collect()),
            (Place::Temple, _) => (19, vec![7]),
            (Place::Store, 0) => (14, (0..5).collect()),
            (Place::Store, n) => (14, [15..20, 20..22, 3..5][(n - 1) % 3].clone().collect()),
            (Place::Elder, 0) => (45, (0..14).chain([6]).collect()),
            (Place::Elder, _) => (45, (7..14).chain([6]).collect()),
            _ => (53, Vec::new()),
        };
        *met += 1;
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
            self.lines.push(q.place.name().to_owned());
        }
        self.panel(Panel::Talk);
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
        let old = a.field.take();
        let Ok(mut field) = Field::load(&a.root, q) else {
            a.available = false;
            self.page(Screen::Quest, 2);
            return Action::None;
        };
        if let Some(old) = &old {
            field.go_on(old);
        }
        let place = (q.pos != [0; 2]).then(|| field.settle(q.pos, q.height)).flatten();
        (q.pos, q.height) = place.unwrap_or_else(|| (field.spawn, field.height(field.spawn)));
        q.moving = false;
        self.picks[0] = Pick { slot: q.hero, alternate: q.alternate };
        self.starting_hp = [i32::from(q.hp), q.rival().map_or(HEALTH, |e| e.life.into())];
        let enemy = q.enemy();
        let preview = field.sites.iter().enumerate().find_map(|(i, s)| match s.event {
            Event::Encounter(slot) if field.open(q, i) => Some(slot),
            _ => None,
        });
        a.anchor = match field.sites.get(usize::from(q.cell)).filter(|_| enemy.is_some()) {
            Some(site) => field.stage(site.at),
            None => q.pos,
        };
        if enemy.is_some() {
            field.shut(a.anchor);
        } else {
            field.unshut();
        }
        a.field = Some(field);
        if let Some(item) = q.found.take() {
            a.note(format!("Got {}", q.pack.name(item)));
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
    /// One tick of the opponents of the floor.
    pub fn prowl(&mut self, heroes: &[[i32; 2]]) {
        if let (Some(field), Some(q)) = (&mut self.adventure.field, &self.progress.quest) {
            field.prowl(q, heroes);
        }
    }
    /// One tick of the floor, in a fight too.
    pub fn floor_tick(&mut self) {
        if let (Some(field), Some(q)) = (&mut self.adventure.field, &mut self.progress.quest) {
            field.step(q.pos);
            if std::mem::take(&mut q.pack.reveals) {
                field.reveal();
            }
        }
    }
    pub fn field_tick(&mut self, pad: Pad) -> Action {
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
            q.walk(field, i32::from(pad.right) - i32::from(pad.left), i32::from(pad.down) - i32::from(pad.up));
            if q.fell {
                q.descend(q.pos);
                return self.explore();
            }
            if let Some(to) = field.enters(q) {
                q.visit(to);
                return self.explore();
            }
            if q.drop == 0
                && let Some((i, slot)) = field.meets(q)
            {
                q.cell = i as u8;
                q.pending = Some(slot);
                return self.explore();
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
                Buy | Sell => a.panel(Shop),
                _ => a.panel(Walk),
            }
            return Action::None;
        }
        if !confirm {
            let n = match a.panel {
                Bag | Sell | Choose(_) | Mix(_) => items::BAG,
                Buy => items::SHELF,
                Equip => 5,
                Shop | Status => 3,
                Travel => 5,
                _ => return Action::None,
            };
            a.row = shift(a.row, prev, n);
            a.timer = 0;
            return Action::None;
        }
        self.dirty = true;
        let row = a.row;
        match a.panel {
            Walk => {
                if matches!(key, Key::Start | Key::Button(2)) {
                    a.panel(Status);
                } else if key == Key::Button(1) && q.place == Place::Town {
                    a.panel(Travel);
                } else if let Some(note) = q.pick_up() {
                    a.note(note);
                } else if let Some((index, event)) = a.field.as_ref().and_then(|f| f.near(q)) {
                    match event {
                        Event::Travel(to) => {
                            q.visit(to);
                            return self.explore();
                        }
                        Event::Talk => a.talk(q),
                        Event::Shop => a.panel(Shop),
                        Event::Purify => {
                            q.pack.bless();
                            a.note("BLESSED");
                        }
                        Event::Rest => {
                            q.hp = q.pack.max_hp;
                            q.pack.rested();
                            a.note("RESTED");
                        }
                        Event::Stairs => {
                            q.descend(a.field.as_ref().map_or(q.pos, |f| f.sites[index].at));
                            return self.explore();
                        }
                        Event::Encounter(slot) => {
                            q.cell = index as u8;
                            q.pending = Some(slot);
                            return self.explore();
                        }
                    }
                } else {
                    match q.place {
                        Place::Town => a.panel(Travel),
                        Place::Inn => {
                            q.visit(Place::Lobby);
                            return self.explore();
                        }
                        _ => a.note("MOVE CLOSER"),
                    }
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
                    if q.place == Place::Temple {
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
            Bag if key == Key::Button(1) => {
                if q.pack.bag.get(row).is_some() {
                    a.panel(Mix(row));
                    a.row = row;
                }
            }
            Bag => a.note(q.pack.use_item(row, &mut q.hp, None)),
            Mix(first) => {
                let result = q.pack.mix(first, row);
                a.panel(Bag);
                a.note(result);
            }
            Rest => a.panel(Walk),
            Over => {}
            Equip if q.pack.gems[row].is_some() => a.note(q.pack.remove(row)),
            Equip => a.panel(Choose(row)),
            Choose(i) => {
                let result = q.pack.use_item(row, &mut q.hp, Some(i));
                if q.pack.gems[i].is_some() {
                    a.panel(Equip);
                    a.row = i;
                }
                a.note(result);
            }
            Travel => {
                q.visit([Place::Dungeon, Place::Store, Place::Lobby, Place::Temple, Place::Elder][row]);
                return self.explore();
            }
            Shop if row == 2 => a.talk(q),
            Shop => a.panel(if row == 0 { Buy } else { Sell }),
            Buy => a.note(q.pack.buy(row)),
            Sell => a.note(q.pack.sell(row)),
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
        for key in [Key::Button(0), Key::Button(0), Key::Button(1), Key::Down, Key::Button(0)] {
            m.input(0, key);
        }
        assert_eq!(m.progress.quest.as_ref().unwrap().place, Place::Store);
        let pack = &mut m.progress.quest.as_mut().unwrap().pack;
        pack.gold = 200;
        pack.shop = vec![Item::new(42), Item::new(33)];
        for key in [Key::Button(0), Key::Button(0), Key::Down, Key::Button(0), Key::Back, Key::Back, Key::Start, Key::Up, Key::Button(0), Key::Button(0), Key::Button(0)] {
            m.input(0, key);
        }
        assert_eq!(m.adventure.panel, Panel::Equip);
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
        assert_eq!((q.pack.gold, q.pack.shop.len()), (40, 1));
        assert!(q.alternate);
        assert_eq!(q.hero, 1);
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
        assert_eq!((q.place, q.pack.gold), (Place::Temple, 40));
        assert!(q.hp > 1);
        Ok(())
    }
}
