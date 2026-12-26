//! One who takes too much sways on its feet for a while, open to anything (0x8004ffac, 0x80035b84). Hammering the pad
//! shortens it. One who keeps hopping back is punished, too.
use super::{Fighter, Library, State};
use crate::rules::noise::Noise;
use ok_pak_common::input::Pad;

/// Entry of a fighter's command block: how it sways.
pub(super) const SWAY: usize = 128;
/// How one stands whose leg hurts, for either: two clips in turns.
const LIMPS: [[u16; 2]; 2] = [[657, 663], [658, 662]];
/// The hop back, and how one stumbles who does it too often.
const HOP: u16 = 84;
pub(super) const STUMBLE: u16 = 752;
/// How one falls who is dazed by strikes out of a hold: Doctor V's (link 96).
const SHOCKS: [u16; 2] = [684, 713];
/// Such strikes daze with more than this together (0x80050158).
const SHOCK: u16 = 30;
/// So many ticks of hops back in a set are too many, and from so many at once on a blow dazes.
const HOPS: u16 = 100;
const TIRED: u16 = 10;
/// That does not count for more.
const TIREDEST: u16 = 40;
/// How long the word for it is seen.
const SIGN: u8 = 128;
/// So many ticks lie between the beginnings of two dazes.
const REST: u32 = 300;
/// The least it lasts, without hammering.
const LEAST: i32 = 120;
/// Its sound, and how often it is heard.
const RINGS: (u16, u32) = (54, 32);
/// Of the disc's spheres, as 0x800c9c50 has it: the head, and the lower part of either leg.
const HEAD: u32 = 0b11;
const LEGS: [u32; 2] = [0b1110_0000, 0b1110_0000_0000];
/// Spheres a strike to the head must not touch as well, by how strong it is (0x800c9b14): arms and chest.
const SHIELDS: [u32; 5] = [0xf_f004, 0xf_f004, 0xf_f000, 0xe_e000, 0x8_8000];
/// A counter is so much stronger (0x8004e8f4), and what is as strong as this always dazes.
const COUNTER: u8 = 2;
const STRONG: u8 = 6;
/// How fast one recovers, by the ticks since the last blow (0x800c5a48).
const RECOVERS: [(u32, u32); 8] = [(30, 9), (60, 15), (90, 26), (120, 41), (150, 83), (180, 141), (210, 210), (u32::MAX, 255)];

/// What a strike touches, for this.
#[derive(Clone, Copy, Default)]
pub(super) struct Knock {
    /// It meets the head, and nothing in front of it.
    head: bool,
    legs: [bool; 2],
    strong: bool,
    low: bool,
    behind: bool,
}
impl Knock {
    /// It meets the head, and nothing in front of it. That shows (0x8004e93c).
    pub fn clean(&self) -> bool {
        self.head
    }
    /// Of a strike as strong as this, which touches these spheres.
    pub fn new(spheres: u32, strength: u8, counter: bool, height: u8, behind: bool) -> Self {
        let strength = if counter && strength < STRONG { strength + COUNTER } else { strength };
        let shield = SHIELDS.get(usize::from(strength)).copied().unwrap_or(0);
        Self { head: spheres & HEAD != 0 && spheres & shield == 0, legs: LEGS.map(|leg| spheres & leg != 0), strong: strength >= STRONG, low: height == 2, behind }
    }
}

#[derive(Clone, Copy)]
struct Spell {
    left: i32,
    /// The leg that hurts, if it is only that.
    leg: Option<usize>,
    /// It has begun to sway.
    begun: bool,
}
#[derive(Clone)]
pub(super) struct Daze {
    /// What it took lately: everything, and on either leg.
    sore: u16,
    legs: [u16; 2],
    /// By strikes out of a hold.
    shock: u16,
    /// Parts of a point it has recovered from, of 256.
    part: u32,
    /// Ticks since the last blow, and since it was dazed.
    calm: u32,
    rest: u32,
    now: Option<Spell>,
    /// The last blow was a low one.
    low: bool,
    /// Ticks of hops back: in this set, and at once.
    hops: u16,
    tired: u16,
    sign: u8,
    keys: u8,
}
impl Default for Daze {
    fn default() -> Self {
        Self { sore: 0, legs: [0; 2], shock: 0, part: 0, calm: u32::MAX, rest: u32::MAX, now: None, low: false, hops: 0, tired: 0, sign: 0, keys: 0 }
    }
}
impl Daze {
    /// A blow lands that takes this much. `falls`: it throws one down. `flies`: one who is in the air already.
    /// `chained`: it is one of the strikes out of a hold.
    pub fn take(&mut self, k: Knock, amount: i32, falls: bool, flies: bool, chained: bool) {
        self.calm = 0;
        self.low = k.low;
        let tired = std::mem::take(&mut self.tired) > TIRED;
        if self.now.is_some() || self.rest <= REST {
            return;
        }
        let points = amount.clamp(0, 1000) as u16;
        let sum = if chained { &mut self.shock } else { &mut self.sore };
        *sum = sum.saturating_add(points);
        for (sum, _) in self.legs.iter_mut().zip(k.legs).filter(|(_, hit)| *hit) {
            *sum = sum.saturating_add(points);
        }
        if flies {
            return;
        }
        if chained && self.shock > SHOCK {
            return self.begin(2 * self.sore, None);
        }
        let hard = k.head && (amount >= 40 || (amount >= 25 && k.behind) || self.sore >= 100 || k.strong);
        if tired || hard {
            self.begin(self.sore, None);
            if tired {
                self.sign = SIGN;
            }
        } else if amount >= 30
            && !falls
            && let Some(leg) = [1, 0].into_iter().find(|&leg| self.legs[leg] >= 120)
        {
            self.begin(self.legs[leg], Some(leg));
        }
    }
    fn begin(&mut self, sore: u16, leg: Option<usize>) {
        self.now = Some(Spell { left: i32::from(sore) + LEAST, leg, begun: false });
        self.rest = 0;
    }
    /// How long one stays down who is thrown off its feet with this much (0x8004edd4).
    pub fn floors(&mut self, amount: i32) -> i32 {
        (i32::from(std::mem::take(&mut self.sore) / 2) + amount) * 2 / 3
    }
    fn recover(&mut self, lies: bool) {
        let speed = RECOVERS.iter().find(|r| self.calm <= r.0).map_or(255, |r| r.1);
        self.part += if lies { speed / 2 } else { speed };
        if self.part >= 256 {
            self.part -= 256;
            self.sore = self.sore.saturating_sub(2);
            self.legs = self.legs.map(|v| v.saturating_sub(1));
            self.shock = self.shock.saturating_sub(1);
        }
    }
    fn over(&mut self) {
        (self.now, self.sore, self.legs, self.shock) = (None, 0, [0; 2], 0);
    }
}

/// What a command of a script says about it: when, and how long.
pub(super) fn command(line: &[u8]) -> Option<(usize, i32)> {
    match *line {
        [0x9a, _, at, _, a, b, ..] => Some((at.into(), u16::from_le_bytes([a, b]).into())),
        _ => None,
    }
}
/// The keys that count as hammering: all but the guard.
fn keys(p: Pad) -> u8 {
    p.buttons & 7 | [p.up, p.down, p.left, p.right].iter().enumerate().map(|(i, &on)| u8::from(on) << (4 + i)).sum::<u8>()
}

impl Library {
    /// The clips of one who is dazed.
    pub(super) fn swaying(sway: u16) -> impl Iterator<Item = u16> {
        LIMPS.into_iter().flatten().chain([sway, STUMBLE]).chain(SHOCKS)
    }
}
impl Fighter {
    /// It sways, or will when what the blow does to it is over.
    pub fn dazed(&self) -> bool {
        self.daze.now.is_some()
    }
    /// The word for one who hops back too much is seen.
    pub fn warned(&self) -> bool {
        self.daze.sign > 0
    }
    fn sways(&self) -> bool {
        self.state == State::Hit && (self.id == self.library.sway || LIMPS.iter().flatten().any(|&id| id == self.id))
    }
    /// A tick of all this, with the pad as it is held now.
    pub(super) fn suffer(&mut self, pad: Pad) {
        let d = &mut self.daze;
        let hammers = keys(pad) != std::mem::replace(&mut d.keys, keys(pad));
        d.sign = d.sign.saturating_sub(1);
        (d.calm, d.rest) = (d.calm.saturating_add(1), d.rest.saturating_add(1));
        self.hop();
        let lies = self.fallen().is_some();
        let sways = self.sways();
        // (some throws daze whom they throw, long before that one is down)
        let thrown = self.library.clips[&self.id].dazes.filter(|_| self.state == State::Paired);
        let hit = self.state == State::Hit || thrown.is_some();
        let d = &mut self.daze;
        if let Some((_, left)) = thrown.filter(|t| t.0 == self.frame) {
            d.now = Some(Spell { left, leg: None, begun: false });
            d.rest = 0;
        }
        let Some(now) = &mut d.now else { return d.recover(lies) };
        if !hit {
            // (it is held, or thrown out of the ring)
            d.now = None;
            return;
        }
        now.left -= match (hammers, now.begun) {
            (false, _) => 1,
            (true, false) => 2,
            (true, true) => 4,
        };
        let (left, begun, rings) = (now.left, now.begun, d.rest.is_multiple_of(RINGS.1));
        if left > 0 || self.state == State::Paired {
            self.frame += usize::from(hammers && sways);
        } else if begun || sways {
            d.over();
            if sways {
                (self.state, self.stun, self.taken) = (State::Idle, 0, 0);
            }
        } else {
            now.begun = true;
        }
        if rings {
            self.say(Noise::Effect(RINGS.0));
        }
    }
    /// One who is dazed and at the end of a clip goes on swaying, or stays down. Not if there is nothing left of it.
    pub(super) fn sway(&mut self, last: bool) -> bool {
        let (lands, low) = (self.library.clips[&self.id].lands.is_some(), self.daze.low);
        let Some(now) = &mut self.daze.now else { return false };
        if lands {
            self.stun = self.stun.max(1);
            return true;
        }
        if !last {
            return true;
        }
        // (a leg only gives way to a low blow)
        let next = match now.leg {
            Some(_) if !low => None,
            Some(leg) => Some(LIMPS[leg][usize::from(self.id == LIMPS[leg][0])]),
            None => Some(self.library.sway),
        };
        now.begun = true;
        match next.filter(|id| self.library.clips.contains_key(id)) {
            Some(id) => {
                self.begin(id, State::Hit);
                self.stun = 1;
                true
            }
            None => {
                self.daze.over();
                false
            }
        }
    }
    /// Let go by a throw that dazed it: it lies or sways until that is over.
    pub(super) fn reel(&mut self, lies: bool) -> bool {
        let Some(now) = self.daze.now.as_mut().filter(|now| now.left > 0) else { return false };
        now.begun = true;
        if !lies && self.library.clips.contains_key(&self.library.sway) {
            self.begin(self.library.sway, State::Hit);
        }
        (self.state, self.stun) = (State::Hit, 1);
        true
    }
    /// Count its hops back. After too many of them it stumbles (0x80036a5c, 0x8003b5cc).
    fn hop(&mut self) {
        let hops = self.state == State::Walk && self.id == HOP;
        let d = &mut self.daze;
        if self.indoors {
            return;
        }
        if hops {
            (d.hops, d.tired) = (d.hops + 1, (d.tired + 1).min(TIREDEST));
        } else {
            d.tired = d.tired.saturating_sub(1);
        }
        if d.hops >= HOPS
            && matches!(self.state, State::Idle | State::Walk | State::Guard)
            && let Some(clip) = self.library.clips.get(&STUMBLE)
        {
            let ticks = clip.frames.len().min(255) as u8;
            (d.hops, d.sign) = (0, SIGN);
            self.begin(STUMBLE, State::Hit);
            self.stun = ticks;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::*;
    use super::*;

    #[test]
    fn only_a_blow_to_the_open_head_dazes() {
        let dazes = |spheres, strength, counter, behind, amount| {
            let mut d = Daze::default();
            d.take(Knock::new(spheres, strength, counter, 0, behind), amount, false, false, false);
            d.now.is_some()
        };
        assert!(dazes(HEAD, 0, false, false, 40) && !dazes(HEAD, 0, false, false, 39) && !dazes(4 | 8, 0, false, false, 90));
        assert!(dazes(HEAD, 0, false, true, 25) && !dazes(HEAD, 0, false, true, 24));
        // An arm in front of it takes the most of it, but not that of a strong strike.
        assert!(!dazes(HEAD | 1 << 12, 0, false, false, 60) && dazes(HEAD | 1 << 12, 5, false, false, 60));
        assert!(!dazes(HEAD, 4, false, false, 5) && dazes(HEAD, 4, true, false, 5));
    }
    #[test]
    fn blows_add_up_and_wear_off() {
        let head = Knock::new(HEAD, 0, false, 0, false);
        let mut d = Daze::default();
        for n in 0..5 {
            assert!(d.now.is_none(), "{n}");
            d.take(head, 20, false, false, false);
        }
        assert_eq!(d.now.map(|s| s.left), Some(100 + LEAST));
        // No other one follows too soon.
        d.over();
        (0..5).for_each(|_| d.take(head, 20, false, false, false));
        assert!(d.now.is_none() && d.sore == 0);
        let mut d = Daze::default();
        d.take(head, 20, false, false, false);
        for _ in 0..30 {
            d.calm += 1;
            d.recover(false);
        }
        // 30 * 9 / 256
        assert_eq!(d.sore, 18);
        // A leg gives way to low blows alone.
        let mut d = Daze::default();
        (0..4).for_each(|_| d.take(Knock::new(1 << 10, 0, false, 2, false), 30, false, false, false));
        assert_eq!(d.now.and_then(|s| s.leg), Some(1));
    }
    fn exported() -> Result<Fight> {
        let root = std::path::PathBuf::from(std::env::var_os("OK_TOBAL2_EXPORT").context("disc")?);
        Fight::load(&root)
    }
    #[test]
    #[ignore = "requires OK_TOBAL2_EXPORT"]
    fn one_who_is_dazed_sways_and_hammers_itself_free() -> Result<()> {
        let sways = |hammer: bool| -> Result<(usize, usize)> {
            let mut f = exported()?;
            let b = &mut f.players[1];
            b.daze.begin(0, None);
            b.begin(195, State::Hit);
            b.stun = 10;
            let (mut all, mut stood) = (0, 0);
            while f.players[1].dazed() {
                let on = hammer && all % 2 == 0;
                // (the guard is no help)
                f.players[1].advance(Pad { buttons: 8 | u8::from(on), ..Pad::default() }, Vec2::ZERO);
                all += 1;
                stood += usize::from(f.players[1].sways());
                ensure!(all < 1000, "for ever");
            }
            assert_ne!(f.players[1].state, State::Hit);
            Ok((all, stood))
        };
        let (long, stood) = sways(false)?;
        assert!((120..123).contains(&long) && stood > 60, "{long} {stood}");
        assert!(sways(true)?.0 < 70);
        Ok(())
    }
    #[test]
    #[ignore = "requires OK_TOBAL2_EXPORT"]
    fn one_who_hops_back_all_the_time_stumbles() -> Result<()> {
        let mut f = exported()?;
        let p = &mut f.players[0];
        let mut ticks = 0;
        while !p.warned() {
            let back = Pad { left: !matches!(ticks % 40, 0 | 2), ..Pad::default() };
            p.advance(back, Vec2::new(4000., 0.));
            ticks += 1;
            ensure!(ticks < 1000, "never");
        }
        assert_eq!((p.id, p.state, p.daze.hops), (STUMBLE, State::Hit, 0));
        for _ in 0..71 {
            p.advance(Pad::default(), Vec2::new(4000., 0.));
        }
        assert_eq!(p.state, State::Idle);
        Ok(())
    }
}
