//! Items, status and levels of a Quest hero, with the tables of the disc.
use super::{
    board::{self, Said},
    world::RELICS,
};
use crate::rules::fight::missile::{Deed, Thing};
use ok_tobal2_converter::rules::{Enemy, Item as Row, Rules, Use, COLORS, FILE};
use serde::{Deserialize, Deserializer, Serialize};
use std::{path::Path, sync::OnceLock};
/// What there are levels of: attacks with a part of the body, and the defence.
pub const STATS: [&str; 8] = ["HEAD", "BODY", "L HAND", "R HAND", "L FOOT", "R FOOT", "GRAB", "GUARD"];
pub const GRAB: usize = 6;
pub const DEFENCE: usize = 7;
/// So many of them are side by side on the screen.
pub const ACROSS: usize = 4;
pub const BAG: usize = 8;
/// How many things lie in the shop.
pub const SHELF: usize = 6;
const TOP: u8 = 99;
/// The most life and stamina there can be. The game shows a quarter of the stamina.
const LIFE: i32 = 512;
const STAMINA: i32 = 800;
const MONEY: u32 = 99_999;

static RULES: OnceLock<Rules> = OnceLock::new();
/// Read the tables once. Without them there are no items.
pub fn load(root: &Path) {
    let path = root.join(FILE);
    if RULES.get().is_none()
        && kumite_fs::exists(&path)
        && let Some(rules) = kumite_fs::read(&path).ok().and_then(|b| Rules::read(&b).ok())
    {
        let _ = RULES.set(rules);
    }
}
pub fn rules() -> &'static Rules {
    static NONE: OnceLock<Rules> = OnceLock::new();
    RULES.get().unwrap_or_else(|| NONE.get_or_init(Rules::default))
}
pub fn enemy(slot: usize) -> Option<&'static Enemy> {
    rules().enemies.get(&u8::try_from(slot).ok()?)
}

/// An item as the disc keeps it: the number, flags, and above them the plus of a gem or how many there are.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub struct Item(u32);
impl Item {
    /// It belongs to the shop until the hero pays.
    const UNPAID: u32 = 0x100;
    const UNKNOWN: u32 = 0x200;
    const CURSED: u32 = 0x400;
    /// An opponent had it from the start.
    const OWN: u32 = 0x800;
    const LAST_POTION: u8 = 30;
    const LIFE: u8 = 31;
    const STAMINA: u8 = 32;
    const HAND: u8 = 33;
    const FOOT: u8 = 34;
    const THROW: u8 = 35;
    const FOOD: u8 = 36;
    const ATTACK: u8 = 37;
    const DEFENCE: u8 = 38;
    /// An empty gem takes the life of the hero, and the full one gives it back.
    const EMPTY: u8 = 39;
    const FULL: u8 = 40;
    pub const STONE: u8 = 41;
    pub const MONEY: u8 = 56;
    const BONE: u8 = 59;
    pub const fn new(id: u8) -> Self {
        Self(id as u32)
    }
    pub const fn with(id: u8, plus: i8) -> Self {
        Self(id as u32 | (plus as u8 as u32) << 24)
    }
    pub fn id(self) -> u8 {
        self.0 as u8
    }
    pub fn plus(self) -> i8 {
        (self.0 >> 24) as u8 as i8
    }
    fn is(self, flag: u32) -> bool {
        self.0 & flag != 0
    }
    pub fn cursed(self) -> bool {
        self.is(Self::CURSED)
    }
    pub fn unpaid(self) -> bool {
        self.is(Self::UNPAID)
    }
    /// Whose it is.
    pub fn owned(self, shop: bool) -> Self {
        Self(self.0 & !Self::UNPAID | if shop { Self::UNPAID } else { 0 })
    }
    fn row(self) -> Option<&'static Row> {
        rules().item(self.id())
    }
    pub fn gem(self) -> bool {
        (Self::LIFE..Self::STONE).contains(&self.id())
    }
    fn filled(self) -> Self {
        Self(self.0 & !0xff | u32::from(Self::FULL))
    }
    pub fn potion(self) -> bool {
        (1..=Self::LAST_POTION).contains(&self.id())
    }
    pub fn price(self) -> u32 {
        let base = self.row().map_or(0, |r| i32::from(r.price));
        if base == 0 {
            return 0;
        }
        (base + base / 10 * i32::from(self.plus())).max(2) as u32
    }
    /// What the shop pays.
    pub fn worth(self) -> u32 {
        self.price().div_ceil(2)
    }
}
/// Items of saves from before the tables of the disc were used.
#[derive(Deserialize)]
enum Old {
    Meat,
    Fruit,
    Rotten,
    Potion(u8),
    Ruby,
    Jade,
    Amber,
    Cursed,
    Stone,
}
impl<'de> Deserialize<'de> for Item {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Any {
            Word(u32),
            Old(Old),
        }
        Ok(match Any::deserialize(d)? {
            Any::Word(word) => Self(word),
            Any::Old(old) => match old {
                Old::Meat => Self::new(75),
                Old::Fruit => Self::new(51),
                Old::Rotten => Self::new(79),
                Old::Potion(c) => Self::new([11, 26, 1, 3][usize::from(c % 4)]),
                Old::Ruby => Self::new(Self::ATTACK),
                Old::Jade => Self::new(Self::DEFENCE),
                Old::Amber => Self::new(Self::STAMINA),
                Old::Cursed => Self(Self::with(Self::ATTACK, -1).0 | Self::CURSED),
                Old::Stone => Self::with(Self::STONE, 1),
            },
        })
    }
}

/// What works on the hero for a time, in ticks.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Status {
    /// Takes no damage.
    pub safe: u32,
    /// Cannot be guarded against.
    pub unblocked: u32,
    /// Dizzy or asleep.
    pub out: u32,
    /// No stamina is used.
    pub thrift: u32,
    pub poison: u32,
    /// How fast the poison works, from 0.
    pub venom: u8,
    /// Of damage taken, only one part of so many counts.
    pub armor: u8,
    pub armored: u32,
    pub size: i8,
    pub sized: u32,
    /// How much stronger the next item is.
    pub dose: u8,
    pub dosed: u32,
    /// Too awake to rest.
    pub awake: bool,
    /// Not to be seen.
    pub hidden: u32,
    /// Strikes have no recovery.
    pub hyper: u32,
}
impl Status {
    /// How big the hero is: twice or half the usual size.
    pub fn bulk(&self) -> f32 {
        match self.size {
            1.. => 2.,
            0 => 1.,
            _ => 0.5,
        }
    }
    /// What the original writes beside the hero's name (0x80058768).
    pub fn labels(&self) -> String {
        let mut all = Vec::new();
        if self.dose > 1 {
            all.push(format!("X{}", self.dose));
        }
        if self.safe > 0 {
            all.push("MUTEKI".into());
        }
        if self.hyper > 0 {
            all.push(format!("HYPER {}", self.hyper / 64));
        }
        if self.unblocked > 0 {
            all.push("TETSUJIN".into());
        }
        if self.armored > 0 {
            all.push(format!("GUARD X{}", self.armor));
        }
        all.join(" ")
    }
}
impl Status {
    /// A tick of all that works for a time. True when the poison takes a point of health.
    fn tick(&mut self) -> bool {
        let times = [&mut self.safe, &mut self.unblocked, &mut self.out, &mut self.thrift, &mut self.poison, &mut self.armored, &mut self.sized, &mut self.dosed, &mut self.hidden, &mut self.hyper];
        times.into_iter().for_each(|n| *n = n.saturating_sub(1));
        if self.sized == 0 {
            self.size = 0;
        }
        if self.dosed == 0 {
            self.dose = 0;
        }
        if self.poison == 0 {
            self.venom = 0;
        }
        self.poison > 0 && self.poison & (15 >> self.venom.min(3)) == 1
    }
    /// What a blow of this one does with that size.
    pub fn swings(&self, damage: i32) -> i32 {
        match self.size {
            1.. => damage * 2,
            0 => damage,
            _ => damage / 2,
        }
    }
    /// What a blow does to this one.
    pub fn bears(&self, damage: i32) -> i32 {
        if self.safe > 0 {
            return 0;
        }
        let mut damage = damage * i32::from(self.dose.max(1));
        damage = match self.size {
            1.. => damage / 2,
            0 => damage,
            _ => damage * 2,
        };
        if self.armored > 0 {
            damage /= i32::from(self.armor.max(1));
        }
        damage
    }
    /// The Double potion works on what comes next, and once more on itself.
    fn double(&mut self, id: u8) {
        (self.dose, self.dosed) = if id == 29 { (self.dose.max(1) + 1, 1920) } else { (0, 0) };
        self.dose = self.dose.min(9);
    }
}
/// An opponent of Quest: what the disc says about it, and what thrown potions made of that.
#[derive(Clone, Debug)]
pub struct Rival {
    /// With what its gems add to its life.
    pub enemy: Enemy,
    /// Its life without them.
    life: u16,
    pack: Pack,
}
impl Rival {
    pub fn new(enemy: &Enemy) -> Self {
        Self { enemy: enemy.clone(), life: enemy.life, pack: Pack::new(u32::from(enemy.life)) }
    }
    pub fn dressed(enemy: &Enemy, gems: [Option<Item>; 5]) -> Self {
        let mut new = Self::new(enemy);
        new.pack.gems = gems;
        new.measure();
        new
    }
    /// Levels that its gems add to its blows with a part of the body, and to its defence.
    pub fn plus(&self, part: usize) -> [i32; 2] {
        [part, DEFENCE].map(|part| self.pack.bonus(part))
    }
    pub fn gems(&self) -> [Option<Item>; 5] {
        self.pack.gems
    }
    fn measure(&mut self) {
        self.enemy.life = self.pack.whole(self.life, Item::LIFE, 1, LIFE);
    }
    /// A gem that hits an opponent goes into a free slot (0x80094410). False where it falls down.
    pub fn accepts(&self, gem: Item, hp: i32) -> bool {
        gem.gem() && hp > 0 && self.pack.gems.contains(&None) && (gem.id() != Item::EMPTY || hp >= self.enemy.life.into())
    }
    pub fn wear(&mut self, gem: Item, hp: &mut i32) {
        if !self.accepts(gem, *hp) {
            return;
        }
        let gem = if gem.id() == Item::EMPTY {
            *hp = 1;
            self.pack.said.both(board::GOOD, "Life Gem absorbed Life");
            gem.filled()
        } else {
            gem
        };
        if let Some(slot) = self.pack.gems.iter_mut().find(|g| g.is_none()) {
            *slot = Some(gem);
        }
        let name = self.pack.name(Item(gem.0 & !Item::UNKNOWN));
        self.pack.said.both(board::WORN, format!("{name} equipped"));
        self.measure();
        *hp = (*hp).min(self.enemy.life.into());
    }
    /// The full gem works for an opponent too.
    pub fn revive(&mut self, hp: &mut i32) {
        if *hp == 0 && self.pack.revive() {
            *hp = self.enemy.life.into();
        }
    }
    pub fn status(&self) -> &Status {
        &self.pack.status
    }
    pub fn said(&mut self) -> &mut Said {
        &mut self.pack.said
    }
    /// One tick of what works on it.
    pub fn tick(&mut self, hp: &mut i32) {
        *hp -= i32::from(*hp > 0 && self.pack.status.tick());
    }
    /// A potion works on whom it hits as on one who drinks it (0x80094248).
    pub fn drink(&mut self, id: u8, hp: &mut i32) {
        let amount = rules().item(id).map_or(0, |r| r.amount.into());
        self.apply(id, amount, hp);
        self.pack.status.double(id);
        self.measure();
        *hp = (*hp).clamp(0, self.enemy.life.into());
    }
    fn apply(&mut self, id: u8, amount: i32, hp: &mut i32) {
        let much = amount * i32::from(self.pack.dose());
        let life = i32::from(self.life);
        let whole = i32::from(self.enemy.life);
        // (the last ones are for the defence, 9 against throws)
        let (attack, defence) = self.enemy.levels.split_at_mut(9);
        let by = match id {
            1 => (life + much).min(LIFE.max(life)) - life,
            2 => (life - much).max(20.min(life)) - life,
            6 => train(attack, much),
            7 => train(attack, -much),
            8 => train(defence, much),
            9 => train(defence, -much),
            11 => much.min(whole - *hp),
            12 => -much,
            13 => whole - *hp,
            _ => 1,
        };
        match id {
            1 | 2 => self.life = (life + by) as u16,
            6..=9 => {}
            12 if self.pack.status.safe > 0 => {}
            11..=13 => *hp += by,
            // (it has no bag and no map)
            19 | 28 => return self.pack.said.say("No effect"),
            30 => {
                self.pack.cure();
                let id = 1 + self.pack.random(7) as u8;
                return self.apply(id, rules().item(id).map_or(0, |r| r.amount.into()), hp);
            }
            _ => return self.pack.drink(id, amount, &mut 0),
        }
        self.pack.report(id, by);
    }
}
/// Change levels, and by how much the one that changed most.
fn train(levels: &mut [u8], by: i32) -> i32 {
    let changes = levels.iter_mut().map(|l| {
        let to = (i32::from(*l) + by).clamp(1, TOP.into());
        to - i32::from(std::mem::replace(l, to as u8))
    });
    changes.max_by_key(|c| c.abs()).unwrap_or(0)
}
/// How long a new size lasts.
const RESIZED: u32 = 2560;
/// The longest time of Hyper.
const HYPER: u32 = 63936;
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Pack {
    /// Zero for saves from before the tables of the disc were used.
    #[serde(default = "old")]
    version: u8,
    pub bag: Vec<Item>,
    pub gems: [Option<Item>; 5],
    /// What the shop has today.
    pub shop: Vec<Item>,
    /// And whose shop it is, by its map.
    pub(super) stocked: u8,
    /// What the hero has in the hand, which is not in the bag (+6524).
    pub held: Option<Item>,
    pub xp: [u16; 8],
    pub levels: [u8; 8],
    pub gold: u32,
    #[serde(alias = "food")]
    pub stamina: u16,
    #[serde(alias = "capacity")]
    pub max_stamina: u16,
    pub max_hp: u16,
    /// Without what gems add.
    base_hp: u16,
    base_stamina: u16,
    /// Ticks since the last bit of stamina was used.
    hunger: u16,
    pub status: Status,
    /// The whole floor is to come on the map.
    #[serde(skip)]
    pub reveals: bool,
    /// What is to be said and heard about the items.
    #[serde(skip)]
    pub said: Said,
    /// Ticks during which stamina and poison advance.
    pub time: u32,
    /// Dialogue and inventory ticks count towards play time only.
    pub other_ticks: u32,
    /// The color of each potion, which is another one in every game.
    colors: Vec<u8>,
    /// The potions the hero knows.
    #[serde(rename = "potions")]
    known: Vec<u8>,
    luck: u32,
    /// The dungeons that are won, a bit each.
    pub keys: u8,
    /// The rocks, the seal and the keys, which take no room in the bag.
    pub relics: u8,
}
fn old() -> u8 {
    0
}
impl Default for Pack {
    fn default() -> Self {
        Self {
            version: 1,
            said: Said::default(),
            bag: Vec::new(),
            gems: [None; 5],
            shop: Vec::new(),
            stocked: 0,
            held: None,
            xp: [0; 8],
            levels: [1; 8],
            gold: 0,
            stamina: 400,
            max_stamina: 400,
            max_hp: 256,
            base_hp: 256,
            base_stamina: 400,
            hunger: 0,
            status: Status::default(),
            reveals: false,
            time: 0,
            other_ticks: 0,
            colors: Vec::new(),
            known: Vec::new(),
            luck: 0,
            keys: 0,
            relics: 0,
        }
    }
}
impl Pack {
    pub fn new(seed: u32) -> Self {
        let mut p = Self { luck: seed, ..Self::default() };
        p.shuffle();
        p
    }
    /// A number below `n`.
    fn random(&mut self, n: usize) -> usize {
        self.luck = self.luck.wrapping_mul(1664525).wrapping_add(1013904223);
        (self.luck >> 16) as usize % n.max(1)
    }
    fn shuffle(&mut self) {
        // (the White potion is always white)
        self.colors = (0..COLORS as u8 - 1).collect();
        for i in (1..self.colors.len()).rev() {
            let j = self.random(i + 1);
            self.colors.swap(i, j);
        }
    }
    pub fn sanitize(&mut self) {
        if self.version == 0 {
            self.version = 1;
            self.stamina = self.stamina.min(200) * 4;
            self.base_stamina = self.max_stamina.min(200) * 4;
            self.base_hp = self.max_hp;
            self.levels = self.xp.map(|n| 1 + (n / 100) as u8);
            self.xp = [0; 8];
            self.known.clear();
        }
        self.bag.truncate(BAG);
        self.shop.truncate(SHELF);
        self.base_hp = self.base_hp.clamp(20, LIFE as u16);
        self.base_stamina = self.base_stamina.clamp(4, STAMINA as u16);
        self.gold = self.gold.min(MONEY);
        for slot in &mut self.gems {
            if slot.is_some_and(|g| !g.gem()) {
                *slot = None;
            }
        }
        self.levels.iter_mut().for_each(|n| *n = (*n).clamp(1, TOP));
        self.status.venom = self.status.venom.min(3);
        self.status.size = self.status.size.clamp(-1, 1);
        self.status.dose = self.status.dose.min(9);
        let mut colors = self.colors.clone();
        colors.sort_unstable();
        if !colors.into_iter().eq(0..COLORS as u8 - 1) {
            self.shuffle();
        }
        self.measure();
    }
    fn whole(&self, base: u16, id: u8, low: i32, top: i32) -> u16 {
        let plus = self.gems.iter().flatten().filter(|g| g.id() == id).map(|g| i32::from(g.plus()));
        match plus.map(|n| 5 * if n < 0 { n } else { n + 1 }).sum::<i32>() {
            // (no limit for one without such gems)
            0 => base,
            percent => (i32::from(base) + i32::from(base) * percent / 100).clamp(low, top) as u16,
        }
    }
    /// Life and stamina with what the gems add (0x80094f38).
    fn measure(&mut self) {
        self.max_hp = self.whole(self.base_hp, Item::LIFE, 1, LIFE);
        self.max_stamina = self.whole(self.base_stamina, Item::STAMINA, 4, STAMINA);
        self.stamina = self.stamina.min(self.max_stamina);
    }
    /// Levels that gems add to a part of the body.
    pub fn bonus(&self, part: usize) -> i32 {
        let own = match part {
            2 | 3 => Item::HAND,
            4 | 5 => Item::FOOT,
            GRAB => Item::THROW,
            DEFENCE => Item::DEFENCE,
            _ => 0,
        };
        let counts = |id| id == own || part < DEFENCE && id == Item::ATTACK;
        self.gems.iter().flatten().filter(|g| counts(g.id())).map(|g| i32::from(g.plus()) + 1).sum()
    }
    fn level(&self, part: usize) -> i32 {
        i32::from(self.levels[part]) + self.bonus(part)
    }
    /// Experience that the next level takes.
    pub fn need(level: u8) -> u16 {
        (u16::from(level) * 10).min(150)
    }
    fn dose(&self) -> u16 {
        self.status.dose.max(1).into()
    }
    pub fn gain(&mut self, part: usize, amount: u16) {
        let (level, xp) = (&mut self.levels[part], &mut self.xp[part]);
        if *level >= TOP {
            return;
        }
        *xp = xp.saturating_add(amount);
        while *level < TOP && *xp >= Self::need(*level) {
            *xp -= Self::need(*level);
            *level += 1;
        }
    }
    /// Damage between two of these levels (0x80038564).
    fn scale(damage: i32, attack: i32, defence: i32) -> i32 {
        match attack - defence {
            n if n >= 0 => damage * (n + 4) / 4,
            n => damage * 4 / (4 - n),
        }
    }
    /// The defence of an opponent, of a throw or of a blow.
    fn foe_guard(foe: Option<&Enemy>, part: usize) -> i32 {
        foe.map_or(1, |e| e.levels[if part == GRAB { 9 } else { 12 }].into())
    }
    /// What the hero's blow does to an opponent whose gems add so much to its defence.
    pub fn strike(&self, part: usize, foe: Option<&Enemy>, plus: i32, damage: i32) -> i32 {
        Self::scale(self.status.swings(damage), self.level(part), Self::foe_guard(foe, part) + plus)
    }
    /// What the hero learns from a hit (0x80038768).
    pub fn learn(&mut self, part: usize, foe: Option<&Enemy>, last: bool) {
        if i32::from(self.levels[part]) - Self::foe_guard(foe, part) < 5 {
            self.gain(part, if last { 4 } else { 1 } * self.dose());
        }
    }
    /// What an opponent's blow does to the hero, if its gems add so much to it.
    pub fn suffer(&mut self, part: usize, foe: Option<&Enemy>, plus: i32, damage: i32) -> i32 {
        if self.status.safe > 0 {
            return 0;
        }
        let attack = foe.map_or(1, |e| i32::from(e.levels[part]));
        Self::scale(self.status.bears(damage), attack + plus, self.level(DEFENCE))
    }
    /// The hero stopped a blow: something to learn from who is better.
    pub fn guard(&mut self, part: usize, foe: Option<&Enemy>, life: i32) {
        let attack = foe.map_or(1, |e| e.levels[part]);
        if self.levels[DEFENCE] < attack {
            self.gain(DEFENCE, if life < 33 { 4 } else { 1 } * self.dose());
        }
    }
    pub fn knows(&self, item: Item) -> bool {
        // (that one is always white)
        !item.potion() || item.id() == Item::LAST_POTION || self.known.contains(&item.id())
    }
    fn color(&self, item: Item) -> usize {
        self.colors.get(usize::from(item.id()).wrapping_sub(1)).map_or(COLORS - 1, |&c| usize::from(c))
    }
    /// The color of a potion.
    /// Its model. That of a potion has the color that it has in this quest.
    pub fn kind(&self, item: Item) -> usize {
        if item.potion() {
            self.color(item)
        } else {
            item.row().map_or(0, |r| r.kind.into())
        }
    }
    fn tint(&self, item: Item) -> [u8; 3] {
        rules().colors.get(self.color(item)).map_or([255; 3], |c| c.1)
    }
    pub fn name(&self, item: Item) -> String {
        let Some(row) = item.row() else { return "?".into() };
        if !self.knows(item) {
            return format!("{} Potion", rules().colors[self.color(item)].0);
        }
        match item.plus() {
            _ if item.gem() && item.is(Item::UNKNOWN) => format!("{} ?", row.name),
            0 => row.name.clone(),
            n if item.gem() => format!("{} {n:+}", row.name),
            n => format!("{} x{n}", row.name),
        }
    }
    /// Its name in a message, which leaves out the plus.
    pub fn title(&self, item: Item) -> String {
        match item.id() {
            Item::MONEY => format!("{} Mol", item.plus() as u8),
            _ if item.gem() => self.name(Item::new(item.id())),
            _ => self.name(Item(item.0 & 0xff_ffff)),
        }
    }
    /// What an item does, as far as the hero knows.
    pub fn note(&self, item: Item) -> String {
        let Some(row) = item.row() else { return String::new() };
        if !self.knows(item) || item.gem() && item.is(Item::UNKNOWN) {
            return "Unknown".into();
        }
        let amount = match item.id() {
            Item::LIFE | Item::STAMINA => 5 * if item.plus() < 0 { i32::from(item.plus()) } else { i32::from(item.plus()) + 1 },
            _ if item.gem() => i32::from(item.plus()) + 1,
            _ => i32::from(row.amount),
        };
        row.note.replace("+%d", &format!("{amount:+}")).replace("%d", &amount.to_string())
    }
    pub fn insert(&mut self, item: Item) -> bool {
        if item.id() == Item::MONEY {
            self.gold = (self.gold + u32::from(item.plus() as u8)).min(MONEY);
            return true;
        }
        if RELICS.contains(&item.id()) {
            self.relics |= 1 << (item.id() - RELICS.start());
            return true;
        }
        if item.id() == Item::STONE
            && let Some(stones) = self.bag.iter_mut().find(|i| i.id() == Item::STONE && i.unpaid() == item.unpaid())
        {
            *stones = Item::with(Item::STONE, stones.plus().saturating_add(item.plus().max(1)).min(TOP as i8)).owned(item.unpaid());
            return true;
        }
        if self.bag.len() >= BAG {
            return false;
        }
        self.bag.push(item);
        true
    }
    pub fn stones(&self) -> usize {
        self.bag.iter().chain(&self.held).filter(|i| i.id() == Item::STONE).map(|i| i.plus().max(1) as usize).sum()
    }
    /// Take something of the bag in the hand, for what is there (0x800a6094).
    pub fn arm(&mut self, i: usize) {
        match (self.bag.get_mut(i), self.held.take()) {
            (Some(slot), Some(held)) => self.held = Some(std::mem::replace(slot, held)),
            (Some(_), None) => self.held = Some(self.bag.remove(i)),
            (None, Some(held)) => {
                self.bag.push(held);
            }
            (None, None) => return self.said.hear(board::REFUSED),
        }
        self.said.hear(board::HAND);
    }
    /// Something goes into the bag, or into the hand if that is full.
    pub fn keep(&mut self, item: Item) {
        if !self.insert(item) && self.held.is_none() {
            self.held = Some(item);
        }
    }
    /// Out of the hand into the bag (0x8002e4f4). False if that is full.
    pub fn stow(&mut self) -> bool {
        let Some(item) = self.held else { return true };
        if !self.insert(item) {
            self.said.both(board::REFUSED, "Bag is full");
            return false;
        }
        self.held = None;
        self.said.both(board::HAND, "Put item in bag.");
        true
    }
    /// What the buttons do with the thing in the hand while the guard is up (0x8003a1b0, 0x8002e364).
    pub fn deed(&self, buttons: u8) -> Option<Deed> {
        let row = self.held?.row()?;
        match buttons {
            10 => Some(Deed::Throw),
            12 => Some(Deed::Drop),
            9 => match row.action {
                Use::Nothing | Use::Throw => None,
                Use::Potion => Some(Deed::Drink),
                Use::Dynamite => Some(Deed::Light),
                _ => Some(Deed::Eat),
            },
            _ => None,
        }
    }
    /// The hands have done it.
    pub fn did(&mut self, deed: Deed, hp: &mut u16) {
        match deed {
            Deed::Take => {}
            Deed::Throw => self.hurl(),
            Deed::Drop => self.held = None,
            Deed::Drink | Deed::Eat | Deed::Light => {
                let Some(item) = self.held.take() else { return };
                let n = self.bag.len();
                self.bag.insert(0, item);
                self.use_item(0, hp, None);
                // (a bone is left, or it is not paid)
                if self.bag.len() > n {
                    self.held = Some(self.bag.remove(0));
                }
            }
        }
    }
    /// The hero saw what a potion does.
    pub fn learned(&mut self, id: u8) {
        if !self.known.contains(&id) {
            self.known.push(id);
        }
    }
    /// What is in the hand: its name, how many there are and what it does.
    pub fn ready(&self) -> Option<(String, usize, Thing)> {
        let item = self.held?;
        let n = if item.id() == Item::STONE { item.plus().max(1) as usize } else { 1 };
        Some((self.name(item), n, self.thing(item)?))
    }
    /// An item to throw.
    pub fn thing(&self, item: Item) -> Option<Thing> {
        let row = item.row()?;
        Some(Thing { item, kind: self.kind(item) as u8, damage: row.damage.into(), blast: row.action == Use::Dynamite })
    }
    /// It is thrown. Of some stones that is one.
    pub fn hurl(&mut self) {
        self.held = self.held.filter(|i| i.id() == Item::STONE && i.plus() > 1).map(|i| Item::with(Item::STONE, i.plus() - 1).owned(i.unpaid()));
    }
    /// Mix two potions to the one with the nearest color, or add the plus of a gem to another one (0x80093e8c).
    pub fn mix(&mut self, first: usize, second: usize) {
        let pair = self.bag.get(first).zip(self.bag.get(second)).filter(|_| first != second);
        let Some(mixed) = pair.and_then(|(&a, &b)| self.blend(a, b)) else { return self.said.both(board::REFUSED, "These do not mix") };
        self.bag[first] = mixed;
        self.bag.remove(second);
        self.said.both(board::MIXED, format!("{} combined", self.title(mixed)));
    }
    /// What becomes of the first one with the second one in it.
    pub fn blend(&self, a: Item, b: Item) -> Option<Item> {
        if a.unpaid() || b.unpaid() {
            return None;
        }
        let is = |item: Item, flag| item.row().is_some_and(|r| r.flags & flag != 0);
        if is(a, Row::GEM) && is(b, Row::GEM) {
            // (stones go with stones only)
            let fits = b.plus() != 0 && (b.id() != Item::STONE || a.id() == b.id());
            let plus = (i32::from(a.plus()) + i32::from(b.plus())).clamp(-99, 99) as i8;
            fits.then(|| Item(Item::with(a.id(), plus).0 | (a.0 | b.0) & (Item::UNKNOWN | Item::CURSED)))
        } else if is(a, Row::POTION) && is(b, Row::POTION) {
            let (x, y) = (self.tint(a), self.tint(b));
            let sum: [i32; 3] = std::array::from_fn(|i| (i32::from(x[i]) + i32::from(y[i])).min(255));
            let away = |id: u8| {
                let c = self.tint(Item::new(id));
                (0..3).map(|i| (i32::from(c[i]) - sum[i]).abs()).sum::<i32>()
            };
            // (of two that are as near, the color that comes first in the table)
            (1..=Item::LAST_POTION).min_by_key(|&id| (away(id), self.color(Item::new(id)))).map(Item::new)
        } else {
            None
        }
    }
    /// One of the items from `first` on that a dungeon has.
    fn pick(&mut self, dungeon: usize, first: u8, n: u8) -> u8 {
        let ids: Vec<_> = (first..first + n).filter(|id| rules().dungeons.get(dungeon).is_none_or(|d| d.items.contains(id))).collect();
        ids.get(self.random(ids.len())).copied().unwrap_or(first)
    }
    /// What an opponent leaves (0x800935d0).
    pub fn loot(&mut self, slot: usize, dungeon: usize) -> Option<Item> {
        // (the short dungeon between the mines has no list of its own)
        let dungeon = dungeon - usize::from(dungeon > 4);
        let drops = &enemy(slot)?.drops;
        let mut at = self.random(drops.iter().map(|d| usize::from(d.0)).sum());
        let (_, id) = drops.iter().find(|(chance, _)| {
            let hit = at < usize::from(*chance);
            at = at.saturating_sub(usize::from(*chance));
            hit
        })?;
        self.roll(*id, dungeon)
    }
    /// What an opponent wears when it comes (0x8008cf3c).
    pub fn dress(&mut self, slot: usize, dungeon: usize) -> [Option<Item>; 5] {
        let dungeon = dungeon - usize::from(dungeon > 4);
        let worn = enemy(slot).map_or(&[][..], |e| &e.worn);
        std::array::from_fn(|i| self.roll(*worn.get(i)?, dungeon).map(|item| Item(item.0 | Item::OWN)))
    }
    /// The worn gems that a beaten opponent leaves. A bad one that the hero threw at it has become better (0x8008d888).
    pub fn strip(&mut self, gems: [Option<Item>; 5]) -> Vec<Item> {
        let mut left = Vec::new();
        for gem in gems.into_iter().flatten().filter(|g| g.id() != Item::FOOD) {
            left.push(if gem.is(Item::OWN) {
                Item(gem.0 & !Item::OWN)
            } else if gem.plus() < 0 {
                let plus = (i32::from(gem.plus()) + 1 + self.random(4) as i32).min(0);
                Item(gem.0 & 0xff_ffff | u32::from(plus as i8 as u8) << 24)
            } else {
                gem
            });
        }
        left
    }
    fn roll(&mut self, id: u8, dungeon: usize) -> Option<Item> {
        Some(match id {
            255 => Item::new(self.pick(dungeon, 1, 29)),
            254 => Item::with(Item::MONEY, 1 + self.random(64) as i8),
            253 => {
                let id = self.pick(dungeon, Item::LIFE, 11);
                let n = self.random(rules().plus.len());
                let plus = rules().plus.get(n).copied().unwrap_or(0);
                if id == Item::STONE {
                    Item::with(id, plus.max(1))
                } else {
                    Item(Item::with(id, plus).0 | Item::UNKNOWN | if plus < 0 { Item::CURSED } else { 0 })
                }
            }
            252 => Item::with(Item::STONE, 1 + self.random(4) as i8),
            // (0x80093798 never puts it down)
            Item::FOOD => return None,
            _ => Item::new(id),
        })
        .filter(|item| item.id() != Item::FOOD)
    }
    /// Fill the shop (0x80094a68).
    pub fn restock(&mut self) {
        let stock = &rules().stock;
        self.shop = (0..SHELF).filter_map(|_| stock.get(self.random(stock.len()))).map(|&id| if id == Item::STONE { Item::with(id, 1) } else { Item::new(id) }).collect();
    }
    pub fn earn(&mut self, sum: u32) {
        self.gold = (self.gold + sum).min(MONEY);
    }
    /// What the hero took in the shop and has not paid (0x80094ce4).
    pub fn owes(&self) -> u32 {
        self.bag.iter().chain(&self.held).chain(self.gems.iter().flatten()).filter(|i| i.unpaid()).map(|i| i.price()).sum()
    }
    /// Pay it all.
    pub fn pay(&mut self) {
        let sum = self.owes();
        if self.gold < sum {
            return self.said.both(board::REFUSED, "Not enough Mol");
        }
        self.gold -= sum;
        self.bag.iter_mut().chain(&mut self.held).chain(self.gems.iter_mut().flatten()).for_each(|i| *i = i.owned(false));
        self.said.hear(board::DONE);
    }
    /// What is not paid stays in the shop.
    pub(super) fn give_back(&mut self) {
        self.bag.retain(|i| !i.unpaid());
        self.held = self.held.filter(|i| !i.unpaid());
        self.gems.iter_mut().for_each(|g| *g = g.filter(|i| !i.unpaid()));
        self.measure();
    }
    /// Whether another gem can go into a slot (0x800a6100).
    pub fn frees(&mut self, slot: usize) -> bool {
        let stuck = self.gems[slot].is_some_and(Item::cursed);
        if stuck {
            self.said.both(board::REFUSED, "Can't remove");
        }
        !stuck
    }
    /// The gem of a slot and what is in this place of the bag change places (0x800a61d4). False if they do not.
    pub fn change(&mut self, slot: usize, i: usize, hp: &mut u16) -> bool {
        let old = self.gems[slot];
        match (self.bag.get(i), old) {
            (Some(new), _) if new.gem() => {
                let n = self.bag.len();
                self.gems[slot] = None;
                self.use_item(i, hp, Some(slot));
                let worn = self.bag.len() < n;
                if !worn {
                    self.gems[slot] = old;
                } else if let Some(old) = old {
                    self.bag.insert(i, old);
                }
                worn
            }
            (None, Some(old)) => {
                self.bag.push(old);
                self.gems[slot] = None;
                self.measure();
                *hp = (*hp).min(self.max_hp);
                self.said.hear(board::WORN);
                true
            }
            _ => {
                self.said.hear(board::REFUSED);
                false
            }
        }
    }
    /// The page of the bag with what opens doors.
    pub fn key_items(&self) -> impl Iterator<Item = Item> + '_ {
        RELICS.enumerate().filter(|(i, _)| self.relics & 1 << i != 0).map(|(_, id)| Item::new(id))
    }
    /// What is in a place of the bag. The second half is that page.
    pub fn at(&self, i: usize) -> Option<Item> {
        i.checked_sub(BAG).map_or_else(|| self.bag.get(i).copied(), |i| self.key_items().nth(i))
    }
    /// A White potion, before it does something else (0x80092c44).
    fn cure(&mut self) {
        self.said.hear(board::GOOD);
        if self.gems.iter().flatten().any(|g| g.cursed()) {
            self.said.say("Equipped cursed gem");
        }
        if self.status.poison > 0 {
            self.said.say("Cured");
        }
        self.bless();
    }
    /// The priest, or a White potion, makes cursed gems usual ones.
    pub fn bless(&mut self) {
        for gem in self.gems.iter_mut().flatten().chain(&mut self.bag).chain(&mut self.held) {
            gem.0 &= !Item::CURSED;
        }
        self.status.poison = 0;
    }
    /// All that works on the hero for a time ends.
    pub fn calm(&mut self) {
        self.status = Status::default();
        self.hunger = 0;
    }
    pub fn rested(&mut self) {
        self.stamina = self.max_stamina;
        self.status.poison = 0;
    }
    /// By how much the stamina changes, as the game shows it.
    fn feed(&mut self, amount: i32) -> i32 {
        let to = i32::from(self.stamina) + amount * i32::from(self.dose());
        let old = std::mem::replace(&mut self.stamina, to.clamp(0, i32::from(self.max_stamina)) as u16);
        i32::from(self.stamina.div_ceil(4)) - i32::from(old.div_ceil(4))
    }
    /// "Life +5", say.
    fn count(&mut self, name: &str, by: i32) {
        self.said.say(if by == 0 { "No effect".into() } else { format!("{name} {by:+}") });
    }
    /// What a potion did is said and heard (the functions of the table at 0x800d4d54).
    fn report(&mut self, id: u8, by: i32) {
        use board::{BAD, GOOD, STRANGE};
        self.said.hear(match id {
            2 | 4 | 7 | 9 | 10 | 12 | 15..=18 | 25..=27 => BAD,
            21..=23 | 29 => STRANGE,
            _ => GOOD,
        });
        match id {
            1 | 2 => self.count("Max Life", by),
            3 | 4 => self.count("Max Stamina", by),
            6 | 7 => self.count("Atk LV", by),
            8 | 9 => self.count("Def LV", by),
            11..=13 => self.count("Life", by),
            15 => self.count("Stamina", by),
            _ if by == 0 => self.said.say("No effect"),
            // (more of the same only makes it last longer)
            22 | 23 if self.status.size != 0 && self.status.sized != RESIZED => {}
            _ => self.said.say(match id {
                5 => "Hyper",
                10 => "Object was cursed.",
                14 => "Invincible",
                16 => "Dizzy",
                17 => "Sleep",
                18 => "Awake",
                19 => "ID Items",
                20 => "Unblockable Attacks",
                21 => "Invisible",
                22 | 23 => match self.status.size {
                    0 => "Normal Size",
                    1.. => "Grow",
                    _ => "Shrink",
                },
                25 => "Equipped gem level down",
                26 => "Poisoned",
                27 => "Great Poisoned",
                28 => "See current floor map",
                _ => "Double next potion effect",
            }),
        }
    }
    fn poison(&mut self, level: u8, ticks: u32) {
        let s = &mut self.status;
        // (0x80091914: what is left of a weaker poison counts less in a stronger one)
        let level = level.min(3);
        s.poison = match (s.poison, s.venom < level) {
            (0, _) => ticks,
            (left, true) => ticks + (left >> (level - s.venom)),
            (left, false) => left + (ticks >> (s.venom - level)),
        };
        s.venom = if s.poison == ticks { level } else { s.venom.max(level) };
    }
    fn resize(&mut self, by: i8) {
        let s = &mut self.status;
        if s.size == -by {
            (s.size, s.sized) = (0, 0);
        } else {
            s.sized = if s.size == 0 { RESIZED } else { (s.sized + 640).min(RESIZED) };
            s.size = by;
        }
    }
    /// Change all levels of the attacks, or that of the defence.
    fn train(&mut self, attack: bool, by: i32) -> i32 {
        let parts = if attack { 0..DEFENCE } else { DEFENCE..8 };
        self.xp[parts.clone()].fill(0);
        train(&mut self.levels[parts], by)
    }
    /// The plus of a gem of the hero, or of all of them. The name of the last one.
    fn polish(&mut self, all: bool, by: i32) -> Option<String> {
        let gems: Vec<_> = (0..self.gems.len()).filter(|&i| self.gems[i].is_some()).collect();
        let one = gems.get(self.random(gems.len())).copied();
        let mut name = None;
        for i in gems {
            if (all || Some(i) == one)
                && let Some(gem) = &mut self.gems[i]
            {
                let plus = (i32::from(gem.plus()) + by).clamp(-99, 99) as i8;
                gem.0 = gem.0 & 0xff_ffff | u32::from(plus as u8) << 24;
                name = Some(*gem);
            }
        }
        name.map(|gem| self.title(gem))
    }
    fn drink(&mut self, id: u8, amount: i32, hp: &mut u16) {
        let dose = i32::from(self.dose());
        let much = amount * dose;
        let ticks = (amount * 64) as u32;
        let long = ticks * dose as u32;
        let (old, whole, bar) = (i32::from(*hp), self.max_hp, self.max_stamina);
        let by = match id {
            6 | 7 => self.train(true, if id == 6 { much } else { -much }),
            8 | 9 => self.train(false, if id == 8 { much } else { -much }),
            10 => self.gems.iter().flatten().count() as i32,
            11 => much.min(i32::from(whole) - old),
            12 => -much,
            13 => i32::from(whole) - old,
            15 => self.feed(-amount * 4),
            _ => 1,
        };
        match id {
            1 => self.base_hp = (i32::from(self.base_hp) + much).min(LIFE) as u16,
            2 => self.base_hp = (i32::from(self.base_hp) - much).max(20) as u16,
            3 => self.base_stamina = (i32::from(self.base_stamina) + much * 4).min(STAMINA) as u16,
            4 => self.base_stamina = (i32::from(self.base_stamina) - much * 4).max(4) as u16,
            // (the time adds up)
            5 => self.status.hyper = (self.status.hyper + long).min(HYPER),
            10 => self.gems.iter_mut().flatten().for_each(|g| g.0 |= Item::CURSED),
            12 if self.status.safe > 0 => {}
            11..=13 => *hp = (old + by).max(0) as u16,
            14 => self.status.safe = long,
            16 => self.status.out = long,
            // (coffee helps)
            17 => self.status.out = if self.status.awake { 60 } else { long },
            18 => self.status.awake = true,
            19 => {
                for item in &mut self.bag {
                    item.0 &= !Item::UNKNOWN;
                    if item.potion() && !self.known.contains(&item.id()) {
                        self.known.push(item.id());
                    }
                }
            }
            20 => self.status.unblocked = long,
            21 => self.status.hidden = long,
            22 => self.resize(1),
            23 => self.resize(-1),
            24 => {
                let name = self.polish(false, dose);
                return self.said.both(board::GOOD, name.map_or("No effect".into(), |name| format!("{name} level up")));
            }
            25 => {
                self.polish(true, -1);
            }
            26 => self.poison(dose as u8 - 1, ticks),
            27 => self.poison(dose as u8, ticks),
            28 => self.reveals = true,
            30 => {
                self.cure();
                let id = 1 + self.random(7) as u8;
                let amount = rules().item(id).map_or(0, |r| r.amount);
                return self.drink(id, amount.into(), hp);
            }
            _ => {}
        }
        self.measure();
        *hp = (*hp).min(self.max_hp);
        let changed = |new: u16, old: u16| i32::from(new) - i32::from(old);
        self.report(
            id,
            match id {
                1 | 2 => changed(self.max_hp, whole),
                3 | 4 => changed(self.max_stamina, bar) / 4,
                _ => by,
            },
        );
    }
    /// Use an item of the bag, or put a gem into a slot.
    pub fn use_item(&mut self, i: usize, hp: &mut u16, slot: Option<usize>) {
        let Some(&item) = self.bag.get(i) else { return self.said.hear(board::REFUSED) };
        if item.gem() {
            let index = slot.or_else(|| self.gems.iter().position(Option::is_none)).filter(|&i| self.gems.get(i).is_some_and(Option::is_none));
            // (0x80095154: an empty one takes all but one point of a full life)
            let ready = item.id() != Item::EMPTY || *hp >= self.max_hp;
            let Some(index) = index.filter(|_| ready) else { return self.said.hear(board::REFUSED) };
            let mut gem = Item(item.0 & !Item::UNKNOWN);
            if gem.id() == Item::EMPTY {
                gem = gem.filled();
                *hp = 1;
                self.said.both(board::GOOD, "Life Gem absorbed Life");
            }
            self.gems[index] = Some(gem);
            self.bag.remove(i);
            self.measure();
            *hp = (*hp).min(self.max_hp);
            return self.said.hear(if gem.cursed() { board::CURSED } else { board::WORN });
        }
        if item.unpaid() {
            return self.said.say("Can I help you?");
        }
        let Some(row) = item.row().filter(|_| slot.is_none()) else { return self.said.hear(board::REFUSED) };
        let amount = i32::from(row.amount);
        let dose = self.dose();
        match row.action {
            Use::Nothing | Use::Throw => return self.said.hear(board::REFUSED),
            // (0x80091afc)
            Use::Dynamite => *hp = hp.saturating_sub(200),
            Use::Potion => {
                self.drink(item.id(), amount, hp);
                self.learned(item.id());
            }
            Use::Food | Use::Chicken => self.eat(amount * 4),
            Use::Rotten | Use::BadChicken => {
                self.eat(amount * 4);
                self.poison(dose as u8 - 1, amount as u32 / 2 * 64);
                self.said.both(board::BAD, "Poisoned");
            }
            Use::BlueJelly | Use::GreenJelly | Use::YellowJelly | Use::RedJelly | Use::BlackJelly => {
                self.said.hear(board::GOOD);
                self.eat(40);
                match row.action {
                    Use::BlueJelly => {
                        (self.status.armor, self.status.armored) = (2 * dose as u8, 1280);
                        self.said.say(format!("Temp Def x{}", self.status.armor));
                    }
                    Use::GreenJelly => {
                        let by = (50 * dose).min(self.max_hp - *hp);
                        *hp += by;
                        self.count("Life", by.into());
                    }
                    Use::YellowJelly => {
                        self.status.thrift = 640 * u32::from(dose);
                        self.said.say("Consume less Stamina");
                    }
                    Use::RedJelly => {
                        self.status.unblocked = 960 * u32::from(dose);
                        self.said.say("Unblockable Attacks");
                    }
                    _ => {
                        self.status.safe = 960 * u32::from(dose);
                        self.said.say("Invincible");
                    }
                }
            }
        }
        if matches!(row.action, Use::Chicken | Use::BadChicken) {
            self.bag[i] = Item::new(Item::BONE);
        } else {
            self.bag.remove(i);
        }
        self.status.double(item.id());
    }
    fn eat(&mut self, amount: i32) {
        let by = self.feed(amount);
        self.count("Stamina", by);
    }
    pub fn elapsed_seconds(&self) -> u32 {
        self.time.saturating_add(self.other_ticks) / 60
    }
    /// Can the hero lie down?
    pub fn tired(&self, hp: u16) -> bool {
        hp < self.max_hp && self.stamina > 0 && !self.status.awake
    }
    /// A gem with life in it brings the hero back (0x80038890).
    pub fn revive(&mut self) -> bool {
        let Some(slot) = self.gems.iter_mut().find(|g| g.is_some_and(|g| g.id() == Item::FULL)) else { return false };
        *slot = None;
        self.said.both(board::STRANGE, "Life Gem released Life");
        true
    }
    /// A tick: what works for a time, then stamina (0x800389e4) and poison (0x80038998).
    pub fn clock(&mut self, hp: &mut u16, rest: bool, dungeon: bool) {
        self.time = self.time.wrapping_add(1);
        *hp = hp.saturating_sub(self.status.tick().into());
        let sick = self.status.poison > 0;
        if rest || dungeon {
            self.hunger += 1;
            if self.stamina == 0 {
                if self.hunger >= 30 && self.status.thrift == 0 {
                    self.hunger = 0;
                    *hp = hp.saturating_sub(1);
                }
            } else if self.hunger
                >= if *hp >= self.max_hp {
                    240
                } else if rest {
                    4
                } else {
                    120
                }
            {
                self.hunger = 0;
                if self.status.thrift == 0 {
                    self.stamina -= 1;
                }
                if !sick && *hp < self.max_hp {
                    *hp += 1;
                }
            }
        }
        if *hp == 0 && self.revive() {
            *hp = self.max_hp;
        }
    }
    /// Take over what a fight changed. The bag stayed with the hero.
    pub fn after(&mut self, fight: &Self) {
        let bag = std::mem::take(&mut self.bag);
        let other_ticks = self.other_ticks;
        *self = Self { bag, other_ticks, ..fight.clone() };
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn said(p: &mut Pack, go: impl FnOnce(&mut Pack)) -> Vec<String> {
        p.said = Said::default();
        go(p);
        std::mem::take(&mut p.said).lines
    }
    #[test]
    fn levels_scale_damage_and_take_more_experience() {
        assert_eq!(Pack::scale(20, 5, 1), 40);
        assert_eq!(Pack::scale(20, 1, 5), 10);
        assert_eq!(Pack::scale(20, 3, 3), 20);
        let mut p = Pack::default();
        p.gain(2, 10);
        assert_eq!((p.levels[2], p.xp[2]), (2, 0));
        p.gain(2, 19);
        assert_eq!((p.levels[2], p.xp[2]), (2, 19));
        p.gain(2, 60_000);
        assert_eq!(p.levels[2], TOP);
        // (nothing to learn from who is much weaker)
        let foe = Enemy { speed: 128, life: 50, levels: [1; 13], drops: vec![], worn: vec![] };
        p.levels[3] = 6;
        assert_eq!(p.strike(3, Some(&foe), 0, 8), 18);
        p.learn(3, Some(&foe), true);
        assert_eq!(p.xp[3], 0);
        p.levels[3] = 5;
        p.learn(3, Some(&foe), false);
        p.learn(3, Some(&foe), true);
        assert_eq!(p.xp[3], 5);
    }
    #[test]
    fn gems_change_the_limits_and_curses_hold() {
        let mut p = Pack::new(5);
        let mut hp = 256;
        p.bag = vec![Item::with(Item::LIFE, 1), Item(Item::with(Item::DEFENCE, -2).0 | Item::CURSED), Item::new(Item::EMPTY)];
        p.use_item(0, &mut hp, Some(4));
        assert_eq!(p.max_hp, 281);
        p.use_item(0, &mut hp, None);
        assert_eq!(p.bonus(DEFENCE), -1);
        assert!(!p.frees(0));
        p.bless();
        assert!(p.frees(0) && p.change(0, 1, &mut hp));
        assert!(p.gems[0].is_none());
        // A full life goes into the gem, and comes back in need.
        p.use_item(0, &mut hp, None);
        assert_eq!(p.bag.len(), 2);
        hp = p.max_hp;
        p.use_item(0, &mut hp, None);
        assert_eq!(hp, 1);
        p.stamina = 0;
        for _ in 0..30 {
            p.clock(&mut hp, false, true);
        }
        assert_eq!(hp, p.max_hp);
        assert!(p.gems[0].is_none());
        // One gem takes the place of another one, and nothing else does.
        let (life, hand, meat) = (Item::with(Item::LIFE, 4), Item::with(33, 1), Item::new(42));
        (p.bag, p.gems[4]) = (vec![meat, hand], Some(life));
        assert!(!p.change(4, 0, &mut hp) && !p.change(3, 5, &mut hp));
        assert!(p.change(4, 1, &mut hp));
        assert_eq!((p.gems[4], p.bag.clone(), p.max_hp, hp), (Some(hand), vec![meat, life], 256, 256));
        // What opens doors is on the second page.
        p.insert(Item::new(112));
        p.insert(Item::new(110));
        assert_eq!([1, 2, 8, 9, 10].map(|i| p.at(i).map(Item::id)), [Some(31), None, Some(110), Some(112), None]);
    }
    #[test]
    fn stamina_rest_and_poison() {
        let mut p = Pack::new(7);
        let mut hp = 90;
        for _ in 0..120 {
            p.clock(&mut hp, false, true);
        }
        assert_eq!((p.stamina, hp), (399, 91));
        for _ in 0..40 {
            p.clock(&mut hp, true, true);
        }
        assert_eq!((p.stamina, hp), (389, 101));
        p.poison(0, 160);
        for _ in 0..160 {
            p.clock(&mut hp, false, false);
        }
        assert_eq!((hp, p.status.poison), (91, 0));
    }
    #[test]
    fn stones_are_counted_in_one_place() {
        let mut p = Pack::default();
        p.insert(Item::with(Item::STONE, 3));
        p.insert(Item::with(Item::STONE, 2));
        assert_eq!((p.bag.len(), p.stones()), (1, 5));
        p.arm(0);
        for left in (0..5).rev() {
            p.hurl();
            assert_eq!(p.stones(), left);
        }
        assert!(p.bag.is_empty() && p.held.is_none());
    }
    #[test]
    fn old_saves_keep_what_they_had() -> anyhow::Result<()> {
        let mut p: Pack = serde_json::from_str(
            r#"{"bag":["Meat",{"Potion":2},"Stone"],"gems":["Ruby",null,null,"Cursed",null],"xp":[0,0,250,0,0,0,0,9899],"gold":37,"food":60,"capacity":110,"max_hp":300,"poison":0,"time":5,"other_ticks":6,"effects":[0,1,2,3],"known":4,"keys":1}"#,
        )?;
        p.sanitize();
        assert_eq!((p.stamina, p.max_stamina, p.max_hp, p.gold), (240, 440, 300, 37));
        assert_eq!((p.levels[2], p.levels[7], p.xp), (3, 99, [0; 8]));
        assert_eq!((p.bag.len(), p.stones()), (3, 1));
        assert!(p.gems[3].is_some_and(Item::cursed));
        let mut again: Pack = serde_json::from_slice(&serde_json::to_vec(&p)?)?;
        again.sanitize();
        assert_eq!((again.stamina, again.levels, again.colors, again.bag), (p.stamina, p.levels, p.colors, p.bag));
        Ok(())
    }
    #[test]
    fn hyper_adds_up_and_is_shown() {
        let (mut p, mut hp) = (Pack::new(1), 100);
        assert_eq!(p.status.labels(), "");
        p.drink(5, 60, &mut hp);
        p.drink(5, 60, &mut hp);
        assert_eq!((p.status.hyper, p.status.labels().as_str()), (7680, "HYPER 120"));
        p.clock(&mut hp, false, true);
        assert_eq!(p.status.hyper, 7679);
        p.drink(5, 5000, &mut hp);
        assert_eq!(p.status.hyper, HYPER);
    }
    #[test]
    #[ignore = "needs OK_TOBAL2_EXPORT"]
    fn mix_and_throw_items() -> anyhow::Result<()> {
        load(Path::new(&std::env::var_os("OK_TOBAL2_EXPORT").ok_or(anyhow::anyhow!("disc"))?));
        let mut p = Pack::new(3);
        // Any two make a potion whose color is the sum of both.
        let (red, blue) = (0, 1);
        let find = |p: &Pack, color| (1..=30).map(Item::new).find(|&i| p.color(i) == color).unwrap();
        p.bag = vec![find(&p, red), Item::new(75), find(&p, blue)];
        assert_eq!(said(&mut p, |p| p.mix(0, 1)), ["These do not mix"]);
        assert_eq!(said(&mut p, |p| p.mix(0, 0)), ["These do not mix"]);
        // (191, 25, 25) + (25, 51, 204) = (216, 76, 229) is nearest to pink.
        p.mix(0, 2);
        assert_eq!((p.bag.len(), rules().colors[p.color(p.bag[0])].0.as_str()), (2, "Pink"));
        assert_eq!((p.kind(p.bag[0]), p.kind(Item::new(Item::BONE))), (p.color(p.bag[0]), 42));
        p.bag = vec![Item::with(Item::HAND, 2), Item::with(Item::FOOT, -3), Item::with(Item::STONE, 2), Item::new(Item::LIFE)];
        assert_eq!(said(&mut p, |p| p.mix(0, 2)), ["These do not mix"]);
        assert_eq!(said(&mut p, |p| p.mix(0, 3)), ["These do not mix"]);
        assert_eq!(said(&mut p, |p| p.mix(0, 1)), ["Hand combined"]);
        assert_eq!(p.name(p.bag[0]), "Hand -1");
        // What a potion does is said, and by how much. The rest of what one moment has to say comes after it.
        let mut hp = 200;
        let mut drunk = |p: &mut Pack, item, dose| {
            p.bag = vec![item];
            p.status.dose = dose;
            let lines = said(p, |p| p.use_item(0, &mut hp, None));
            assert!(p.bag.is_empty() || item.row().is_some_and(|r| r.action == Use::Chicken));
            lines
        };
        assert_eq!(drunk(&mut p, Item::new(11), 0), ["Life +56"]);
        assert_eq!(drunk(&mut p, Item::new(11), 0), ["No effect"]);
        assert_eq!(drunk(&mut p, Item::new(6), 2), ["Atk LV +2"]);
        assert_eq!(drunk(&mut p, Item::new(6), 0), ["Atk LV +1"]);
        assert_eq!(drunk(&mut p, Item::new(7), 9), ["Atk LV -3"]);
        assert_eq!(drunk(&mut p, Item::new(22), 0), ["Grow"]);
        assert_eq!(drunk(&mut p, Item::new(23), 0), ["Normal Size"]);
        assert_eq!(drunk(&mut p, Item::new(24), 0), ["No effect"]);
        assert_eq!(drunk(&mut p, Item::new(52), 0), ["No effect", "Temp Def x2"]);
        p.gems[0] = Some(Item::with(Item::HAND, 1));
        assert_eq!(drunk(&mut p, Item::new(24), 0), ["Hand level up"]);
        assert_eq!(drunk(&mut p, Item::new(10), 0), ["Object was cursed."]);
        assert_eq!(said(&mut p, |p| assert!(!p.frees(0))), ["Can't remove"]);
        assert_eq!(drunk(&mut p, Item::new(26), 0), ["Poisoned"]);
        assert_eq!(drunk(&mut p, Item::new(30), 0)[..2], ["Equipped cursed gem", "Cured"]);
        p.gems[0] = None;
        p.calm();
        // What is chosen changes places with what is in the hand.
        let (bone, stones, meat) = (Item::new(Item::BONE), Item::with(Item::STONE, 2), Item::new(42));
        p.bag = vec![bone, stones, meat];
        assert_eq!((p.ready(), p.deed(10)), (None, None));
        p.arm(0);
        assert_eq!(p.ready(), Some(("Sm Bone".into(), 1, Thing { item: bone, kind: 42, damage: 30, blast: false })));
        assert_eq!([8, 9, 10, 12].map(|b| p.deed(b)), [None, None, Some(Deed::Throw), Some(Deed::Drop)]);
        p.arm(0);
        assert_eq!((p.held, p.bag.clone()), (Some(stones), vec![bone, meat]));
        p.did(Deed::Throw, &mut 100);
        assert_eq!((p.stones(), p.stow(), p.bag.len()), (1, true, 3));
        p.arm(1);
        assert_eq!(p.deed(9), Some(Deed::Eat));
        p.did(Deed::Eat, &mut 100);
        assert_eq!((p.held, p.bag.len()), (None, 2));
        // One that is not paid stays there, and dynamite is for others.
        p.held = Some(meat.owned(true));
        p.did(Deed::Eat, &mut 100);
        assert!(p.held.is_some() && p.owes() > 0);
        p.held = Some(Item::new(58));
        let mut hp = 100;
        assert_eq!(p.deed(9), Some(Deed::Light));
        p.did(Deed::Light, &mut hp);
        assert_eq!((hp, p.held), (0, None));
        Ok(())
    }
    #[test]
    #[ignore = "needs OK_TOBAL2_EXPORT"]
    fn items_of_the_disc() -> anyhow::Result<()> {
        load(Path::new(&std::env::var_os("OK_TOBAL2_EXPORT").ok_or(anyhow::anyhow!("disc"))?));
        let mut p = Pack::new(3);
        let mut hp = 100;
        p.gold = 1000;
        p.restock();
        assert_eq!(p.shop.len(), SHELF);
        // A potion has a color until the hero drinks it.
        p.bag = vec![Item::new(11), Item::new(29), Item::new(11), Item::new(52), Item::new(72)];
        assert!(!p.name(Item::new(11)).contains("Heal"));
        p.use_item(0, &mut hp, None);
        assert_eq!((hp, p.name(Item::new(11))), (200, "Heal Potion".into()));
        // The Double potion works once.
        hp = 10;
        p.use_item(0, &mut hp, None);
        p.use_item(0, &mut hp, None);
        assert_eq!((hp, p.status.dose), (210, 0));
        p.stamina = 0;
        p.use_item(0, &mut hp, None);
        assert_eq!((p.stamina, p.status.armor), (40, 2));
        // Chicken leaves a bone.
        p.use_item(0, &mut hp, None);
        assert_eq!((p.stamina, p.bag.clone()), (160, vec![Item::new(Item::BONE)]));
        assert_eq!(p.name(Item::with(Item::LIFE, 2)), "Life +2");
        assert_eq!(p.note(Item::with(Item::LIFE, 2)), "Max Life +15%");
        // Every potion and food can be used, whatever it does.
        for id in 1..=117 {
            for dose in [0, 9] {
                p.bag = vec![Item::new(id)];
                p.status.dose = dose;
                p.use_item(0, &mut hp, None);
                p.name(Item::new(id));
                hp = hp.clamp(1, p.max_hp);
            }
        }
        // What opponents leave belongs to the dungeon.
        for &slot in rules().enemies.keys() {
            for dungeon in 0..8 {
                let item = p.loot(slot.into(), dungeon);
                assert!(item.is_none_or(|i| i.row().is_some()), "{slot} {item:?}");
            }
        }
        Ok(())
    }
    #[test]
    #[ignore = "requires OK_TOBAL2_EXPORT"]
    fn super_shows_the_whole_floor() {
        let mut p = Pack { bag: vec![Item::new(11), Item::new(28)], ..Pack::default() };
        let mut hp = 100;
        p.use_item(0, &mut hp, None);
        assert!(!p.reveals);
        p.use_item(0, &mut hp, None);
        assert!(p.reveals && p.bag.is_empty());
    }
    #[test]
    #[ignore = "requires OK_TOBAL2_EXPORT"]
    fn opponents_leave_what_they_wear() -> anyhow::Result<()> {
        use anyhow::Context;
        load(&std::path::PathBuf::from(std::env::var_os("OK_TOBAL2_EXPORT").context("disc")?));
        let mut p = Pack::new(9);
        // (the gem that is full of life)
        let own = p.dress(114, 5);
        assert_eq!(p.strip(own), [Item::new(Item::FULL)]);
        let all: Vec<_> = (0..200).filter(|&s| p.dress(s, 1)[0].is_some()).collect();
        assert_eq!(all.len(), 22);
        for _ in 0..200 {
            let worn = p.dress(108, 5);
            assert!(worn[0].is_some_and(|g| g.is(Item::OWN)) && worn[1..] == [None; 4]);
            assert!(p.strip(worn).iter().all(|g| !g.is(Item::OWN)));
            // What the hero threw comes back better, but not good.
            let bad = Item(Item::with(Item::HAND, -6).0 | Item::CURSED);
            let better = p.strip([Some(bad), Some(Item::with(Item::FOOT, 3)), None, None, None]);
            assert!((-5..=-2).contains(&better[0].plus()) && better[0].cursed() && better[1].plus() == 3);
            assert_eq!(p.strip([Some(Item::with(Item::HAND, -1)); 5]), [Item::with(Item::HAND, 0); 5]);
        }
        // Its gems count for its blows, and against those of the hero.
        let foe = enemy(114).context("opponent")?;
        let gems = [Item::HAND, Item::ATTACK, Item::DEFENCE].map(|id| Some(Item::with(id, 3)));
        let foe = Rival::dressed(foe, [gems[0], gems[1], gems[2], None, None]);
        assert_eq!((foe.plus(2), foe.plus(4), foe.plus(GRAB)), ([8, 4], [4, 4], [4, 4]));
        assert!(p.suffer(2, Some(&foe.enemy), 8, 40) > p.suffer(2, Some(&foe.enemy), 0, 40));
        assert!(p.strike(2, Some(&foe.enemy), 4, 40) < p.strike(2, Some(&foe.enemy), 0, 40));
        Ok(())
    }
}
