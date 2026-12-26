//! Jumps, with what one does in them (0x8002d50c, 0x8003d684).
use super::*;
use crate::rules::quest::field::Over;
pub const JUMP: u8 = ok_pak_common::input::TAG;
/// Entries of the command block: a high and a low jump.
const JUMPS: [usize; 2] = [47, 48];
/// The strikes of the three buttons before it leaves the ground, high, mid and low.
const EARLY: [usize; 3] = [257, 258, 259];
/// Those in the air for any of them, by when the button is pressed, and those of a low jump.
const LATE: [(usize, usize); 2] = [(21, 260), (31, 261)];
const SMALL: [(usize, usize); 2] = [(6, 262), (16, 263)];
/// Who guards just before it leaves the ground does this instead, by where the opponent is.
const TWISTS: usize = 264;
/// The same jump with the legs drawn up, over a low strike from so near (0x8003d8e8).
pub(super) const TUCKED: u16 = 681;
const NEAR: f32 = 2048.;
/// Who lets go of the button before this frame jumps low, from the next one on.
const TAPPED: usize = 9;
const LOWERS: usize = 6;
/// So shortly before the ground a low attack ends a jump forward.
const NEARLY: f32 = 13.;
/// How far a jump goes in a tick, and how high, of 1024 (0x8002cbd0).
const PLAIN: (f32, f32) = (81., 1024.);
const DASHED: (f32, f32) = (102., 1126.);
const RAN: (f32, f32) = (112., 1228.);
/// What a jump reckons with as its weight (0x800f8410).
const WEIGHT: i32 = 10;
/// It turns to the opponent only if it comes down further away than this.
const OVER: f32 = 1024.;

/// The clips of a fighter's jumps. An entry that is no clip is 0.
#[derive(Clone, Default)]
pub(super) struct Jumps {
    kinds: [u16; 2],
    early: [u16; 3],
    late: [u16; 2],
    small: [u16; 2],
    twists: [u16; 5],
}
impl Jumps {
    pub fn read(entry: impl Fn(usize) -> u16, known: impl Fn(&u16) -> bool) -> Self {
        let clip = |i| Some(entry(i)).filter(&known).unwrap_or(0);
        if JUMPS.map(clip).contains(&0) {
            return Self::default();
        }
        Self { kinds: JUMPS.map(clip), early: EARLY.map(clip), late: LATE.map(|(_, i)| clip(i)), small: SMALL.map(|(_, i)| clip(i)), twists: std::array::from_fn(|side| clip(TWISTS + side)) }
    }
    pub fn ids(&self) -> impl Iterator<Item = u16> {
        self.kinds.into_iter().chain(self.early).chain(self.late).chain(self.small).chain(self.twists).filter(|&id| id != 0)
    }
}

/// A jump that goes on.
#[derive(Clone, Copy)]
pub(super) struct Hop {
    /// By eighths to the left. None: straight up.
    way: Option<usize>,
    speed: f32,
    lift: f32,
    low: bool,
    /// It is off the ground, and it has its speed.
    pub aloft: bool,
    flies: bool,
    /// It has come down, and whether it may do something else at once.
    landed: Option<bool>,
    /// A strike that waits for its frame.
    next: Option<u16>,
}
impl Hop {
    pub(super) fn ahead(&self) -> bool {
        matches!(self.way, Some(0 | 1 | 7))
    }
}
impl Fighter {
    /// Whether it goes up a ledge instead of a jump.
    pub(super) fn climbs(&self) -> bool {
        self.free.is_some() && self.ledge && self.library.clips.contains_key(&field::CLIMB)
    }
    /// How the hero of a Quest goes over the ground.
    pub fn over(&self) -> Over {
        match (self.air, self.library.clips[&self.id].arc) {
            _ if self.id == field::CLIMB && self.state == State::Strike => Over::Ledge,
            (Some((y, _)), Some(arc)) if self.hop.is_some_and(|h| h.aloft) => Over::Air((y - arc.height).max(0.) as i32),
            _ => Over::Ground,
        }
    }
    /// It has come to the last frame of its clip.
    pub fn ends(&self) -> bool {
        self.spent() || self.frame >= self.library.clips[&self.id].frames.len()
    }
    /// The ground under it is so much higher now, and it stays where it is.
    pub fn stay(&mut self, by: f32) {
        let tall = self.tall();
        if let Some((y, _)) = &mut self.air {
            *y -= by;
        }
        self.pose.points.iter_mut().for_each(|p| p.y -= by / tall);
    }
    /// The jump it can begin now, with the way its pad is held in.
    pub(super) fn springs(&self) -> Option<(u16, Hop)> {
        let id = Some(self.library.jumps.kinds[0]).filter(|&id| id != 0)?;
        let flags = if self.state == State::Walk { self.library.clips[&self.id].flags } else { 0 };
        let runs = flags & 0x0100_0000 != 0;
        let way = if runs { Some(0) } else { eighth(self.history.held()) };
        let mut hop = Hop { way, speed: PLAIN.0, lift: PLAIN.1, low: false, aloft: false, flies: false, landed: None, next: None };
        if hop.ahead() {
            (hop.speed, hop.lift) = match (runs, flags & 2 != 0) {
                (true, false) => RAN,
                (true, true) => DASHED,
                _ if flags & 0x0020_0000 != 0 => DASHED,
                _ => PLAIN,
            };
        } else if matches!(way, Some(3..=5)) {
            hop.speed = (hop.speed * 2. / 3.).floor();
        }
        Some((id, hop))
    }
    /// It strikes low, and this one is near enough to draw its legs up in a jump.
    pub(super) fn sweeps(&self, other: &Self) -> bool {
        let clip = &self.library.clips[&self.id];
        self.state == State::Strike && clip.damage > 0 && clip.height == 2 && self.pos.distance(other.pos) < NEAR
    }
    /// Another clip in the same jump.
    fn within(&mut self, id: u16, state: State) {
        let (hop, air) = (self.hop, self.air);
        self.begin(id, state);
        (self.hop, self.air) = (hop, air);
    }
    /// The ticks until it is on the ground, if it goes down.
    fn sinks(&self) -> Option<f32> {
        match (self.air, self.library.clips[&self.id].arc) {
            (Some((y, v)), Some(arc)) => (v <= 0.).then(|| Self::airtime(y - arc.height, v)),
            _ => Some(0.),
        }
    }
    /// One tick of a jump. False: it is over, and the pad counts as ever.
    pub(super) fn soar(&mut self, pad: Pad, press: u8, other: Vec2) -> bool {
        let Some(mut hop) = self.hop else { return false };
        let library = self.library.clone();
        let (jumps, now) = (&library.jumps, self.frame);
        let clip = &library.clips[&self.id];
        let over = now >= clip.frames.len() || self.spent();
        if let Some(free) = hop.landed {
            let acts = press != 0 || pad.buttons & 8 != 0 || pad.up || pad.down || pad.left || pad.right;
            if over || free && acts {
                self.hop = None;
                self.state = State::Idle;
                return false;
            }
            return true;
        }
        let Some(arc) = clip.arc else {
            self.hop = None;
            return false;
        };
        let some = |id: u16| Some(id).filter(|&id| id != 0);
        // (high, mid and low, of which the last counts)
        let button = [2, 1, 4].iter().position(|b| press & b != 0);
        let dives = button == Some(2);
        if clip.leap.is_some_and(|(_, to)| now < usize::from(to)) {
            let tapped = !hop.low && self.id == jumps.kinds[0] && now < TAPPED && pad.buttons & JUMP == 0 && !pad.up;
            let mut lands = false;
            if hop.low || tapped {
                hop.low = true;
                lands = dives && self.sinks().is_some();
                if let Some(i) = SMALL.iter().position(|&(to, _)| now < to).filter(|_| button.is_some()) {
                    hop.next = some(jumps.small[i]).or(hop.next);
                } else if tapped {
                    hop.next = hop.next.filter(|&id| id == jumps.early[1]).and_then(|_| some(jumps.small[0]));
                }
            } else if !hop.flies {
                hop.next = button.and_then(|b| some(jumps.early[b])).or(hop.next);
            } else {
                lands = dives && hop.ahead() && self.sinks().is_some_and(|t| t < NEARLY);
                if let Some(i) = LATE.iter().position(|&(to, _)| now < to).filter(|_| button.is_some()) {
                    hop.next = some(jumps.late[i]).or(hop.next);
                }
            }
            if lands {
                (self.hop, self.air, self.state) = (None, None, State::Idle);
                return false;
            }
        }
        if hop.flies && self.swept && self.state == State::Jump && self.id != TUCKED && button.is_none() && library.clips.contains_key(&TUCKED) {
            self.within(TUCKED, State::Jump);
            (self.frame, self.hop) = (now, Some(hop));
            return true;
        }
        let side = self.sector((other - self.pos).normalize_or(self.face));
        if press & 8 != 0
            && !self.indoors
            && (arc.leaves.saturating_sub(4)..arc.leaves).contains(&now)
            && let Some(id) = some(jumps.twists[side])
        {
            self.begin(id, State::Strike);
            return true;
        }
        self.hop = Some(hop);
        let starts = |id: &u16| (hop.flies || !hop.low) && library.clips[id].leap.is_some_and(|(from, _)| now >= usize::from(from));
        if let Some(id) = hop.next.filter(starts) {
            hop.next = None;
            self.hop = Some(hop);
            self.within(id, State::Strike);
            self.aim = (other - self.pos).normalize_or(self.aim);
        } else if !hop.aloft && hop.low && self.state == State::Jump && now >= LOWERS && self.id != jumps.kinds[1] {
            self.within(jumps.kinds[1], State::Jump);
        }
        let Some(arc) = library.clips[&self.id].arc else { return true };
        if !hop.aloft && self.frame + 1 >= arc.leaves {
            // (for one tick it only does not come down)
            self.air = Some((self.pose.points[0].y * self.tall(), GRAVITY));
            hop.aloft = true;
        }
        if hop.aloft && !hop.flies && self.frame >= arc.leaves {
            // So fast that it is back on the ground when the clip says so (0x8002d6f0).
            let (y, left) = (self.pose.points[0].y * self.tall(), (arc.lands + 1).saturating_sub(self.frame).max(1) as i32);
            let v = ((left + 1) * WEIGHT / 2 + (arc.height - y) as i32 / left) as f32;
            let v = if hop.low { v } else { v * hop.lift / 1024. };
            // (its weight counts from the next tick on)
            self.air = Some((y, v + GRAVITY));
            let way = hop.way.map_or(Vec2::ZERO, |w| Vec2::from_angle(-(w as f32) * std::f32::consts::FRAC_PI_4).rotate(self.front()));
            self.slide = way * hop.speed;
            let there = other - (self.pos + self.slide * left as f32);
            if self.free.is_none() {
                self.aim = if there.length() > OVER { there.normalize() } else { self.front() };
            }
            hop.flies = true;
        } else if hop.aloft && self.frame >= arc.lands {
            // One who strikes or jumped back has to come to rest first.
            hop.landed = Some(self.state == State::Jump && (hop.way.is_none() || hop.ahead()));
            hop.aloft = false;
        }
        self.hop = Some(hop);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fight() -> Result<Fight> {
        kumite_sdk::set_handler(|_| Some(vec![]));
        let root = std::path::PathBuf::from(std::env::var("OK_TOBAL2_EXPORT")?);
        let mut f = Fight::matchup(&root, [0, 1].map(|slot| Pick { slot, alternate: false }))?;
        f.training = true;
        f.players[0].pos = Vec2::new(-2500., 0.);
        f.players[1].pos = Vec2::new(2500., 0.);
        Ok(f)
    }
    /// Its way with these pads: how high its middle gets, how far it goes and the ticks in the air.
    fn way(f: &mut Fight, pads: impl Iterator<Item = Pad>) -> (f32, f32, usize) {
        let from = f.players[0].pos;
        let (mut top, mut ticks) = (0f32, 0);
        for pad in pads {
            f.step([pad, Pad::default()]);
            let p = &f.players[0];
            top = top.max(p.pose.points[0].y);
            ticks += usize::from(p.air.is_some());
            assert!(p.pose.points[0].y > 200., "in the floor: {} at {}", p.id, p.frame);
        }
        assert!(f.players[0].hop.is_none() && f.players[0].air.is_none());
        (top, (f.players[0].pos - from).dot(-START[0].normalize()), ticks)
    }
    fn hold(pad: Pad, ticks: usize) -> impl Iterator<Item = Pad> {
        std::iter::repeat_n(pad, ticks)
    }
    const UP: Pad = Pad { up: false, down: false, left: false, right: false, buttons: JUMP, start: false };
    const REST: Pad = Pad { buttons: 0, ..UP };
    #[test]
    #[ignore = "requires OK_TOBAL2_EXPORT"]
    fn a_tap_jumps_low_and_the_way_counts() -> Result<()> {
        let mut f = fight()?;
        let high = way(&mut f, hold(UP, 20).chain(hold(REST, 60)));
        let low = way(&mut fight()?, hold(UP, 2).chain(hold(REST, 60)));
        let on = way(&mut fight()?, hold(Pad { right: true, ..UP }, 20).chain(hold(REST, 60)));
        let back = way(&mut fight()?, hold(Pad { left: true, ..UP }, 20).chain(hold(REST, 60)));
        println!("{high:?} {low:?} {on:?} {back:?}");
        assert!(high.0 > low.0 + 200. && high.2 > low.2);
        assert!(high.1.abs() < 60. && on.1 > 1500. && back.1 < -800. && on.1 > -back.1);
        assert!((21..=25).contains(&high.2), "in the air for {}", high.2);
        // (a run makes it longer)
        let run = [hold(Pad { right: true, ..REST }, 3), hold(REST, 3), hold(Pad { right: true, ..REST }, 26)];
        let far = way(&mut fight()?, run.into_iter().flatten().chain(hold(Pad { right: true, ..UP }, 20)).chain(hold(REST, 90)));
        println!("{far:?}");
        assert!(far.0 > high.0 + 100.);
        Ok(())
    }
    #[test]
    #[ignore = "requires OK_TOBAL2_EXPORT"]
    fn it_draws_its_legs_up_over_a_low_strike() -> Result<()> {
        for tucks in [true, false] {
            let mut f = fight()?;
            (f.players[0].pos.x, f.players[1].pos.x) = (-600., 600.);
            let (mut ids, mut last) = (vec![], f.players[0].pose.points[0]);
            for t in 0..70 {
                if t == 14 {
                    let strikes = f.players[1].library.clips.iter().find(|(_, c)| c.damage > 0 && c.flags & 0x200 != 0 && (c.height == 2) == tucks && c.startup > 6 && c.arc.is_none());
                    let id = *strikes.context("no strike")?.0;
                    f.players[1].begin(id, State::Strike);
                    assert_eq!(f.players[1].library.clips[&id].height == 2, tucks, "{id}");
                }
                f.step([if t < 12 { UP } else { REST }, Pad::default()]);
                let p = &f.players[0];
                assert!((p.pose.points[0].y - last.y).abs() < 220., "a leap at {t}, {}", p.id);
                last = p.pose.points[0];
                if ids.last() != Some(&p.id) {
                    ids.push(p.id);
                }
            }
            assert_eq!(ids.contains(&TUCKED), tucks, "{ids:?}");
            assert!(f.players[0].hop.is_none());
        }
        Ok(())
    }
    #[test]
    #[ignore = "requires OK_TOBAL2_EXPORT"]
    fn one_strikes_before_and_in_a_jump() -> Result<()> {
        for (at, button, id) in [(5, 2, 171), (5, 4, 345), (16, 1, 395), (28, 1, 396)] {
            let mut f = fight()?;
            f.players[1].pos = Vec2::new(-900., 0.);
            let mut seen = false;
            for t in 0..120 {
                let mut pad = if t < 12 { Pad { right: true, ..UP } } else { REST };
                pad.buttons |= if t == at { button } else { 0 };
                f.step([pad, Pad::default()]);
                let p = &f.players[0];
                seen |= p.id == id && p.state == State::Strike;
                assert!(p.pose.points[0].y > -60.);
            }
            println!("{id}: {:?}", f.hits);
            assert!(seen, "{id} never began");
            assert!(f.hits[0] > 0 || id == 396, "{id} missed");
            assert_eq!(f.players[0].state, State::Idle);
        }
        Ok(())
    }
}
