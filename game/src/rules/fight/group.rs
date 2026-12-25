//! Local and network games consume the same ordered set of pads per tick.
//! Resolve contacts from one snapshot, then commit damage (including trades).
use super::{mind::Foe, *};
use crate::rules::quest::Quest;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Rule {
    Free,
    Teams,
    Quest,
}
impl Rule {
    pub fn team(self, seat: usize, count: usize) -> usize {
        match self {
            Self::Free => seat,
            Self::Teams => seat % 2,
            Self::Quest => usize::from(seat + 1 == count),
        }
    }
}
pub struct Group {
    pub rule: Rule,
    pub players: Vec<Fighter>,
    pub missiles: Missiles,
    pub ticks: u32,
    pub ended: u16,
    pub winning_team: Option<usize>,
    pub bursts: Vec<Burst>,
    pub capture: Option<(usize, i32)>,
    pub hits: [u16; 5],
    throwing: [bool; 4],
    /// Who hold each other.
    pairs: Vec<([usize; 2], pair::Grip)>,
    reactions: Option<Reactions>,
    /// The opponent in Quest.
    pub rival: Option<Rival>,
}
impl Group {
    pub fn load(root: &Path, picks: &[Pick], rule: Rule) -> Result<Self> {
        ensure!(
            match rule {
                Rule::Teams => picks.len() == 4,
                Rule::Free => (2..=4).contains(&picks.len()),
                Rule::Quest => (3..=5).contains(&picks.len()),
            },
            "wrong party size"
        );
        let (players, reactions) = Fight::fighters(root, picks, &[])?;
        Ok(Self { reactions, ..Self::new(players, rule) })
    }
    fn new(mut players: Vec<Fighter>, rule: Rule) -> Self {
        let n = players.len();
        for (i, a) in players.iter_mut().enumerate() {
            let z = if rule == Rule::Quest {
                if i == n - 1 {
                    0.
                } else {
                    (i as f32 - (n - 2) as f32 * 0.5) * 1200.
                }
            } else if n == 3 && i == 2 {
                1200.
            } else if n > 2 {
                if i < 2 {
                    -800.
                } else {
                    800.
                }
            } else {
                0.
            };
            a.side = if (rule == Rule::Quest && i + 1 < n) || (rule != Rule::Quest && i % 2 == 0) { 1. } else { -1. };
            a.face = Vec2::X * a.side;
            let offset = if rule == Rule::Quest {
                if i + 1 == n {
                    1380.
                } else {
                    840. + (i % 2) as f32 * 1110.
                }
            } else if i >= 2 {
                2020.
            } else {
                980.
            };
            a.pos = Vec2::new(-a.side * offset, z);
            a.indoors = rule == Rule::Quest;
        }
        Self {
            rule,
            players,
            missiles: Missiles::new(n),
            ticks: 0,
            ended: 0,
            winning_team: None,
            bursts: vec![],
            capture: None,
            hits: [0; 5],
            throwing: [false; 4],
            pairs: vec![],
            reactions: None,
            rival: None,
        }
    }
    fn team(&self, i: usize) -> usize {
        self.rule.team(i, self.players.len())
    }
    pub fn target(&self, i: usize) -> Option<usize> {
        let a = &self.players[i];
        self.players
            .iter()
            .enumerate()
            .filter(|(j, b)| b.hp > 0 && self.team(i) != self.team(*j))
            .min_by(|(_, b), (_, c)| a.pos.distance_squared(b.pos).total_cmp(&a.pos.distance_squared(c.pos)))
            .map(|(j, _)| j)
    }
    pub fn cpu(&mut self, i: usize, foe: Foe) -> Pad {
        let Some(j) = self.target(i) else { return Pad::default() };
        let other = self.players[j].clone();
        self.players[i].decide(&other, foe)
    }
    pub fn step(&mut self, input: [Pad; 4], heroes: &mut [&mut Quest]) {
        // (one who is out does not move any more)
        self.players.iter_mut().for_each(|p| p.heard.clear());
        Burst::go_on(&mut self.bursts);
        self.bursts.extend(self.players.iter().filter_map(|p| p.dust(self.ticks)));
        if self.ended > 0 {
            self.ended = self.ended.saturating_add(1);
            return;
        }
        let n = self.players.len();
        let mut pos = [Vec2::ZERO; 5];
        let mut startup = [false; 5];
        let mut targets = [None; 5];
        for (i, a) in self.players.iter().enumerate() {
            pos[i] = a.pos;
            startup[i] = a.state == State::Strike && a.pose.phase == Phase::Startup;
            if a.hp > 0 {
                targets[i] = self.target(i);
            }
        }
        for &([a, b], _) in &self.pairs {
            (targets[a], targets[b]) = (Some(b), Some(a));
        }
        let mut pads = [Pad::default(); 5];
        for (i, j) in targets.iter().copied().enumerate().take(n) {
            let Some(j) = j else { continue };
            let mut pad = if self.rule == Rule::Quest && i + 1 == n { self.cpu(i, Foe { level: 2, rung: None }) } else { input[i] };
            let a = &mut self.players[i];
            if let Some(foe) = self.rival.as_mut().filter(|_| i + 1 == n) {
                foe.affect(a);
                if foe.status().out > 0 {
                    pad = Pad::default();
                }
            }
            a.side = if pos[j].x >= pos[i].x { 1. } else { -1. };
            if let Some(q) = heroes.get_mut(i) {
                if q.levels() {
                    let mut hp = a.hp as u16;
                    q.pack.clock(&mut hp, false, true);
                    a.hp = hp.into();
                    a.hyper = q.pack.status.hyper > 0;
                    a.grow(q.pack.status.bulk());
                    if q.pack.status.out > 0 {
                        pad = Pad::default();
                    }
                } else {
                    q.pack.other_ticks = q.pack.other_ticks.saturating_add(1);
                }
                // (in a hold the same buttons strike)
                let held = pad.buttons & 12 == 12 && a.state != State::Paired;
                if held {
                    pad.buttons = 0;
                    if !self.throwing[i]
                        && let Some(thing) = q.missile()
                        && self.missiles.free(i)
                        && a.hurl(thing)
                    {
                        q.throw();
                        self.throwing[i] = true;
                    }
                }
                self.throwing[i] &= held;
            }
            self.players[i].grabs = self.players[i].wrestles(&self.players[j]);
            self.players[i].advance(pad, pos[j]);
            pads[i] = pad;
        }
        self.wrestle(&pads, heroes);
        for (i, target) in targets.iter().enumerate().take(n) {
            let Some(j) = target.filter(|&j| j != i) else { continue };
            let (left, right) = self.players.split_at_mut(i.max(j));
            let (a, b) = if i < j { (&mut left[i], &right[0]) } else { (&mut right[0], &left[j]) };
            a.watch(b);
        }
        self.players.iter_mut().for_each(Fighter::measure);
        for i in 0..n {
            for j in i + 1..n {
                let (left, right) = self.players.split_at_mut(j);
                let (a, b) = (&mut left[i], &mut right[0]);
                if a.hp == 0 || b.hp == 0 || self.pairs.iter().any(|(p, _)| *p == [i, j] || *p == [j, i]) {
                    continue;
                }
                Fighter::part(a, b);
            }
        }
        let mut hits = Vec::with_capacity(n);
        self.missiles.settle();
        for (i, &target) in targets.iter().enumerate().take(n) {
            let Some(j) = target else { continue };
            self.missiles.release(i, &mut self.players[i]);
            if let Some(q) = heroes.get(i) {
                self.missiles.blend(i, &q.pack);
            }
            let a = &self.players[i];
            let b = &self.players[j];
            let mut contact = a.hit(b);
            let (mut melee, mut thrown) = (true, false);
            if let Some(strike) = self.missiles.fly(i, b, self.rival.as_ref()) {
                if let Some(id) = strike.potion() {
                    self.bursts.push(Burst::new(burst::Kind::Guard, strike.touch.point, self.ticks));
                    // (it is the last one that heroes throw at)
                    if let Some(rival) = self.rival.as_mut().filter(|_| j + 1 == n) {
                        rival.drink(id, &mut self.players[j].hp);
                    }
                    if let Some(q) = heroes.get_mut(i) {
                        q.pack.learned(id);
                    }
                    continue;
                }
                if let (Some(gem), Some(rival)) = (strike.gem(), self.rival.as_mut()) {
                    self.bursts.push(Burst::new(burst::Kind::Guard, strike.touch.point, self.ticks));
                    rival.wear(gem, &mut self.players[j].hp);
                    continue;
                }
                if strike.catches() && self.capture.is_none() {
                    self.capture = Some((i, b.hp));
                }
                if strike.thing.is_some_and(|t| t.blast) {
                    self.bursts.push(Burst::new(burst::Kind::Blast, strike.touch.point, self.ticks));
                }
                thrown = strike.thing.is_some();
                contact = Some(strike.touch);
                melee = false;
            }
            if let Some(mut touch) = contact {
                let point = touch.point;
                for (k, offensive) in [(i, true), (j, false)] {
                    if let Some(q) = heroes.get_mut(k).filter(|q| q.levels())
                        && !(offensive && thrown)
                    {
                        let sure = if offensive { Some(&q.pack.status) } else { self.rival.as_ref().map(Rival::status) };
                        touch.guarded &= sure.is_none_or(|s| s.unblocked == 0);
                        let duel = Duel { foe: self.rival.as_ref(), offensive, guard: touch.guarded, life: b.hp };
                        touch.damage = duel.damage(&mut q.pack, limb(a, point), touch.damage);
                    }
                }
                let blow = a.blow(b, touch, melee, startup[j], self.reactions.as_ref());
                if let Some(q) = heroes.get_mut(i).filter(|q| q.levels())
                    && !thrown
                {
                    Duel { foe: self.rival.as_ref(), offensive: true, guard: touch.guarded, life: b.hp }.learn(&mut q.pack, limb(a, point), b.harm(&blow).1);
                }
                hits.push((i, j, point, melee, blow));
            }
        }
        for (i, _, _, melee, blow) in &hits {
            if *melee {
                self.players[*i].connect(blow.guarded);
            }
        }
        let mut quiet = [true; 5];
        for (i, j, point, _, blow) in hits {
            (quiet[i], quiet[j]) = (false, false);
            self.bursts.push(blow.burst(point, self.ticks));
            self.players[j].take(&blow);
            if self.capture.is_some_and(|(by, _)| by == i) {
                self.players[j].hp = 0;
            }
            self.hits[i] = self.hits[i].saturating_add(u16::from(!blow.guarded));
        }
        for k in 0..n {
            // (the first one changes by turns)
            let i = (k + self.ticks as usize) % n;
            let Some(j) = targets[i] else { continue };
            let free = |i: usize| quiet[i] && !self.pairs.iter().any(|(p, _)| p.contains(&i));
            if !free(i) || !free(j) {
                continue;
            }
            let Ok(players) = self.players.get_disjoint_mut([i, j]) else { continue };
            let mut couple = pair::Couple { players, grip: None, done: None };
            couple.catch(0);
            if let Some(grip) = couple.grip {
                self.pairs.push(([i, j], grip));
                (self.missiles.flying[i], self.missiles.flying[j]) = (None, None);
            }
        }
        self.ticks += 1;
        for (a, q) in self.players.iter_mut().zip(heroes.iter_mut()) {
            if a.hp == 0 && q.pack.revive() {
                a.hp = q.pack.max_hp.into();
            }
        }
        if let (Some(rival), Some(last), None) = (&mut self.rival, self.players.last_mut(), self.capture) {
            rival.revive(&mut last.hp);
        }
        let mut total = [0; 4];
        for (i, a) in self.players.iter_mut().enumerate() {
            if a.state == State::Paired {
                // (a throw is played to its end)
            } else if a.beyond(OUT) && a.hp > 0 {
                a.hp = 0;
                a.begin(if a.pos.dot(a.face) > 0. { 265 } else { 264 }, State::Falling);
            } else if a.hp == 0 && !matches!(a.state, State::Down | State::Falling) {
                a.begin(4, State::Down);
            }
            total[self.rule.team(i, n)] += a.hp;
        }
        if !self.pairs.is_empty() {
            return;
        }
        if total.iter().filter(|&&hp| hp > 0).count() < 2 || (self.rule != Rule::Quest && self.ticks >= 5400) {
            self.ended = 1;
            let best = total.iter().max().unwrap_or(&0);
            if total.iter().filter(|&hp| hp == best).count() == 1 {
                self.winning_team = total.iter().position(|hp| hp == best);
            }
        }
    }
}
impl Group {
    /// One tick of all holds and throws.
    fn wrestle(&mut self, pads: &[Pad; 5], heroes: &mut [&mut Quest]) {
        for (ids, grip) in std::mem::take(&mut self.pairs) {
            let Ok(players) = self.players.get_disjoint_mut(ids) else { continue };
            let mut couple = pair::Couple { players, grip: Some(grip), done: None };
            let (capture, rival) = (self.capture.is_some(), self.rival.as_ref());
            couple.wrestle(ids.map(|i| pads[i]), &mut |players, by, mut damage| {
                for (k, offensive) in [(by, true), (1 - by, false)] {
                    if let Some(q) = heroes.get_mut(ids[k]).filter(|q| q.levels())
                        && !(offensive && capture)
                    {
                        let duel = Duel { foe: rival, offensive, guard: false, life: players[1 - by].hp };
                        damage = duel.damage(&mut q.pack, items::GRAB, damage);
                        duel.learn(&mut q.pack, items::GRAB, damage);
                    }
                }
                damage
            });
            if let Some((by, _)) = couple.done {
                self.hits[ids[by]] = self.hits[ids[by]].saturating_add(1);
            }
            if let Some(grip) = couple.grip {
                self.pairs.push((ids, grip));
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    fn game(rule: Rule) -> Result<Group> {
        let a = super::super::tests::battle()?.players;
        Ok(Group::new(a.iter().cloned().cycle().take(4).collect(), rule))
    }
    #[test]
    fn ally_cannot_be_targeted_and_ko_does_not_end_a_team_round() -> Result<()> {
        let mut g = game(Rule::Teams)?;
        g.players[2].pos = g.players[0].pos;
        assert_eq!(g.target(0), Some(1));
        g.players[1].hp = 0;
        g.step(Default::default(), &mut []);
        assert_eq!(g.target(0), Some(3));
        assert_eq!(g.ended, 0);
        g.players[3].pos.x = OUT + 200.;
        g.step(Default::default(), &mut []);
        assert_eq!(g.winning_team, Some(0));
        Ok(())
    }
    #[test]
    #[ignore = "needs OK_TOBAL2_EXPORT"]
    fn one_of_four_is_thrown_while_the_others_go_on() -> Result<()> {
        let root = PathBuf::from(std::env::var_os("OK_TOBAL2_EXPORT").context("set OK_TOBAL2_EXPORT")?);
        let mut g = Group::load(&root, &[0, 1, 2, 3].map(Pick::first), Rule::Free)?;
        for (i, (x, z)) in [(-350., 0.), (350., 0.), (-5000., 4000.), (5000., 4000.)].into_iter().enumerate() {
            g.players[i].pos = Vec2::new(x, z);
        }
        let hold = |buttons| Pad { buttons, ..Pad::default() };
        let walk = Pad { left: true, ..Pad::default() };
        let mut thrown = false;
        for tick in 0..260 {
            let buttons = if tick == 1 || tick == 60 { 9 } else { 8 };
            g.step([hold(buttons), Pad::default(), walk, Pad::default()], &mut []);
            thrown |= !g.pairs.is_empty();
            assert!(g.players.iter().all(|p| p.pos.is_finite()));
        }
        assert!(thrown && g.pairs.is_empty(), "{thrown} {}", g.pairs.len());
        assert!(g.players[1].hp < HEALTH && g.players[0].hp == HEALTH, "{}", g.players[1].hp);
        assert!(g.players[2].pos.distance(Vec2::new(-5000., 4000.)) > 500.);
        Ok(())
    }
    #[test]
    fn free_for_all_last_survivor_and_draw() -> Result<()> {
        for survivor in [None, Some(3)] {
            let mut g = game(Rule::Free)?;
            for (i, a) in g.players.iter_mut().enumerate() {
                if Some(i) != survivor {
                    a.hp = 0;
                }
            }
            g.step(Default::default(), &mut []);
            assert_eq!((g.ended, g.winning_team), (1, survivor));
        }
        Ok(())
    }
}
