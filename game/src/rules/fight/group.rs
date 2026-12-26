//! Local and network games consume the same ordered set of pads per tick.
//! Resolve contacts from one snapshot, then commit damage (including trades).
use super::{
    mind::{Bout, Foe},
    *,
};
use crate::rules::quest::Quest;

/// For how many ticks one who is beaten stays in the picture. (The original has no more than two.)
const LIES: u16 = 120;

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
    pub jolt: camera::Jolt,
    /// For how many ticks each of them has been beaten.
    beaten: [u16; 5],
    pub hits: [u16; 5],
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
            jolt: Default::default(),
            beaten: [0; 5],
            hits: [0; 5],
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
        self.jolt.go_on(self.players.iter().any(|p| p.hp <= 0 && p.heard.iter().any(|h| h.noise == Noise::Jolt)));
        self.players.iter_mut().for_each(|p| p.heard.clear());
        Burst::go_on(&mut self.bursts);
        self.bursts.extend(self.players.iter_mut().flat_map(|p| p.dust(self.ticks)));
        if self.ended > 0 {
            self.ended = self.ended.saturating_add(1);
            self.missiles.settle();
            for i in 0..self.players.len() {
                self.idle(i);
            }
            self.players.iter_mut().for_each(Fighter::measure);
            self.apart();
            return;
        }
        let n = self.players.len();
        for (ticks, p) in self.beaten.iter_mut().zip(&self.players) {
            *ticks = if p.hp == 0 { ticks.saturating_add(1) } else { 0 };
        }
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
            let Some(j) = j else {
                self.idle(i);
                continue;
            };
            let mut pad = if self.rule == Rule::Quest && i + 1 == n { self.cpu(i, Foe { level: 2, bout: Bout::Quest }) } else { input[i] };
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
                a.handle(&q.pack, &mut pad, self.missiles.free(i));
            }
            if let Ok([a, b]) = self.players.get_disjoint_mut([i, j]) {
                a.grabs = a.wrestles(b);
                a.eyes(b);
                a.advance(pad, pos[j]);
            }
            pads[i] = pad;
        }
        for (i, target) in targets.iter().enumerate().take(n) {
            let a = &mut self.players[i];
            if let (true, Some(id), Some(j)) = (std::mem::take(&mut a.pounces), a.prey, *target) {
                self.meet([i, j], |c| c.seize(0, id));
            }
        }
        self.wrestle(&pads, heroes);
        for (i, target) in targets.iter().enumerate().take(n) {
            let Some(j) = target.filter(|&j| j != i) else { continue };
            let (left, right) = self.players.split_at_mut(i.max(j));
            let (a, b) = if i < j { (&mut left[i], &right[0]) } else { (&mut right[0], &left[j]) };
            a.watch(b);
        }
        self.players.iter_mut().for_each(Fighter::measure);
        self.apart();
        let mut contacts: [Option<Touch>; 5] = std::array::from_fn(|i| self.players.get(i)?.hit(&self.players[targets[i]?]));
        for i in 0..n {
            let Some(j) = targets[i].filter(|&j| j > i && targets[j] == Some(i)) else { continue };
            if contacts[i].is_some()
                && contacts[j].is_some()
                && let Some(first) = first([&self.players[i], &self.players[j]])
            {
                contacts[[j, i][first]] = None;
            }
        }
        for i in 0..n {
            let Some(j) = targets[i].filter(|_| contacts[i].is_some()) else { continue };
            if self.meet([i, j], |c| c.parry(0)) {
                (contacts[i], contacts[j]) = (None, None);
                for k in 0..n {
                    // (nobody else reaches the two of a hold)
                    if targets[k].is_some_and(|t| self.holds(t)) {
                        contacts[k] = None;
                    }
                }
            }
        }
        let mut hits = Vec::with_capacity(n);
        self.missiles.settle();
        for (i, &target) in targets.iter().enumerate().take(n) {
            let Some(j) = target else { continue };
            self.missiles.release(i, &mut self.players[i]);
            if let Some(q) = heroes.get_mut(i) {
                self.missiles.blend(i, &q.pack);
                let actor = &mut self.players[i];
                let mut hp = actor.hp.max(0) as u16;
                if actor.finish(&mut q.pack, &mut hp) == Some(Deed::Light) {
                    self.bursts.push(Burst::new(burst::Kind::Blast, actor.target(0), self.ticks));
                }
                actor.hp = hp.into();
            }
            let a = &self.players[i];
            let b = &self.players[j];
            let mut contact = contacts[i].take();
            let (mut melee, mut thrown, mut blast) = (true, false, false);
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
                    blast = true;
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
            if blast {
                self.players[i].say(Noise::Effect(BLAST));
            }
        }
        for (i, _, _, melee, blow) in &hits {
            if *melee {
                self.players[*i].connect(blow.guarded);
            }
        }
        let mut quiet = [true; 5];
        let mut seized = [false; 5];
        for (i, j, point, melee, blow) in hits {
            (quiet[i], quiet[j]) = (false, false);
            if seized[i] || seized[j] {
                continue;
            }
            let harm = self.players[j].harm(&blow).1;
            if melee && !blow.guarded && self.meet([i, j], |c| c.turn(0, harm)) {
                self.players[j].say(Noise::Contact { kind: blow.kind, damage: harm, guarded: false });
                (seized[i], seized[j]) = (true, true);
                continue;
            }
            self.bursts.push(blow.burst(point, self.ticks));
            self.players[j].take(&blow);
            if blow.chained && self.players[j].dazed() {
                (self.players[i].chain, self.players[i].queued) = (false, None);
            }
            if self.capture.is_some_and(|(by, _)| by == i) {
                self.players[j].hp = 0;
            }
            self.hits[i] = self.hits[i].saturating_add(u16::from(!blow.guarded));
        }
        for k in 0..n {
            // (the first one changes by turns)
            let i = (k + self.ticks as usize) % n;
            let Some(j) = targets[i] else { continue };
            if quiet[i] && quiet[j] {
                self.meet([i, j], |c| c.catch(0));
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
    /// This one holds another one, or is held.
    fn holds(&self, i: usize) -> bool {
        self.pairs.iter().any(|(p, _)| p.contains(&i))
    }
    /// What two who are free do that can end in a hold.
    fn meet(&mut self, ids: [usize; 2], act: impl FnOnce(&mut pair::Couple) -> bool) -> bool {
        if ids.iter().any(|&i| self.holds(i)) {
            return false;
        }
        let Ok(players) = self.players.get_disjoint_mut(ids) else { return false };
        let mut couple = pair::Couple { players, grip: None, done: None };
        let done = act(&mut couple);
        if let Some(grip) = couple.grip {
            self.pairs.push((ids, grip));
            ids.iter().for_each(|&i| self.missiles.flying[i] = None);
        }
        done
    }
    /// One who has nothing to do goes on, and ends a fall.
    fn idle(&mut self, i: usize) {
        let at = self.players[i].pos;
        let near = |p: &&Fighter| p.pos != at;
        let other = self.players.iter().filter(near).min_by(|a, b| a.pos.distance_squared(at).total_cmp(&b.pos.distance_squared(at))).map(|p| p.pos);
        let a = &mut self.players[i];
        a.advance(Pad::default(), other.unwrap_or(at + a.face));
    }
    /// Those who stand do not stand in each other.
    fn apart(&mut self) {
        for i in 0..self.players.len() {
            for j in i + 1..self.players.len() {
                let held = self.pairs.iter().any(|(p, _)| *p == [i, j] || *p == [j, i]);
                if let Ok([a, b]) = self.players.get_disjoint_mut([i, j])
                    && a.hp > 0
                    && b.hp > 0
                    && !held
                {
                    Fighter::part(a, b);
                }
            }
        }
    }
    /// It is still to be seen: one who is beaten is not in the way of the others for long.
    pub fn seen(&self, i: usize) -> bool {
        self.players[i].hp > 0 || self.ended > 0 || self.beaten[i] < LIES
    }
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
    fn four(slots: [usize; 4], at: [(f32, f32); 4]) -> Result<Group> {
        kumite_sdk::set_handler(|_| Some(vec![]));
        let root = PathBuf::from(std::env::var_os("OK_TOBAL2_EXPORT").context("set OK_TOBAL2_EXPORT")?);
        let mut g = Group::load(&root, &slots.map(Pick::first), Rule::Free)?;
        for (p, (x, z)) in g.players.iter_mut().zip(at) {
            p.pos = Vec2::new(x, z);
        }
        g.step(Default::default(), &mut []);
        Ok(g)
    }
    #[test]
    #[ignore = "requires OK_TOBAL2_EXPORT"]
    fn moves_catch_a_strike_among_four_too() -> Result<()> {
        // A high strike of Chuji's at Fei, who throws or pushes it aside, and at Mary, who takes it first.
        for (slot, id, ids, held) in [(4, 3685, [3682, 3681], true), (4, 3687, [3692, 3687], false), (5, 4235, [4257, 4256], true)] {
            let mut g = four([0, slot, 1, 2], [(-450., 0.), (450., 0.), (-5000., 4000.), (5000., 4000.)])?;
            g.players[0].begin(1027, State::Strike);
            for _ in 0..60 {
                let at = g.players[1].library.clips[&id].startup + 2;
                g.players[1].begin(id, State::Strike);
                g.players[1].frame = at;
                g.step(Default::default(), &mut []);
                if g.players[0].id != 1027 || g.players[1].id != id {
                    break;
                }
            }
            assert_eq!(([g.players[0].id, g.players[1].id], g.holds(0)), (ids, held));
            assert_eq!(g.players[1].hp < HEALTH, slot == 5);
            for _ in 0..400 {
                g.step(Default::default(), &mut []);
            }
            assert!(g.pairs.is_empty() && g.players[2..].iter().all(|p| p.hp == HEALTH));
        }
        Ok(())
    }
    #[test]
    #[ignore = "requires OK_TOBAL2_EXPORT"]
    fn one_of_four_who_is_beaten_falls_and_is_gone() -> Result<()> {
        let mut g = four([0, 1, 2, 3], [(-450., 0.), (450., 0.), (-5000., 4000.), (5000., 4000.)])?;
        g.players[1].hp = 1;
        g.players[0].begin(1112, State::Strike);
        let mut frames = 0;
        for _ in 0..60 {
            let was = g.players[1].frame;
            g.step(Default::default(), &mut []);
            frames += usize::from(g.players[1].hp == 0 && g.players[1].frame != was);
        }
        assert!(frames > 20 && g.players[1].hp == 0 && g.seen(1), "{frames}");
        for _ in 0..120 {
            g.step(Default::default(), &mut []);
        }
        assert!(!g.seen(1) && g.seen(0) && g.ended == 0 && g.target(0) == Some(2));
        // The last one does not freeze when all others are out.
        g.players[2].hp = 0;
        g.players[3].hp = 0;
        g.step(Default::default(), &mut []);
        let was = g.players[0].frame;
        g.step(Default::default(), &mut []);
        assert!(g.ended == 2 && g.winning_team == Some(0) && g.players[0].frame != was);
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
