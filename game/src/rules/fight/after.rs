//! What is seen of a fight when it is over: its last ticks once more, and who the match belongs to.
use super::*;
use ok_tobal2_converter::play::POSES;

/// A fighter in one tick, as far as it is seen and heard.
#[derive(Clone)]
pub struct Moment {
    pos: Vec2,
    face: Vec2,
    pose: Pose,
    bearing: Bearing,
    state: State,
    heard: Vec<Heard>,
}
impl Fighter {
    pub fn moment(&self) -> Moment {
        Moment { pos: self.pos, face: self.face, pose: self.pose, bearing: self.bearing, state: self.state, heard: self.heard.clone() }
    }
    pub fn relive(&mut self, m: &Moment) {
        (self.pos, self.face, self.pose, self.bearing, self.state) = (m.pos, m.face, m.pose, m.bearing, m.state);
        self.heard.clone_from(&m.heard);
    }
    fn joint(&self, n: usize) -> Vec3 {
        rig::skeleton(self, &self.shape.dimensions)[n].translation.into()
    }
    /// The middle of its body.
    pub fn middle(&self) -> Vec3 {
        self.joint(1)
    }
    pub fn base(&self) -> Vec3 {
        self.joint(0)
    }
    pub fn head(&self) -> Vec3 {
        self.joint(if self.frame().neck == Neck::Short { 11 } else { 28 })
    }
}
impl Fight {
    /// Whether its end is shown once more: one of the two has beaten the other (0x800184ec).
    pub fn repeats(&self) -> bool {
        self.winner.is_some() && (self.ring_out || !self.timed_out())
    }
}

/// The entries of a fighter's command block for one who has won a match, and for one who has lost it (0x80034610).
const VICTORY: usize = 470;
const DEFEAT: usize = 474;

/// How a fighter stands there after a match.
pub struct Posture {
    clips: BTreeMap<u16, Motion>,
    id: u16,
    frame: usize,
}
impl Posture {
    /// One of the four a fighter has for either. None if the pak has no such clips.
    pub fn load(root: &Path, p: &Fighter, won: bool, which: usize) -> Result<Option<Self>> {
        let bank = catalog(root)?.get(p.pick.slot).context("Invalid fighter slot")?.bank;
        let commands = kumite_fs::read(&root.join(format!("parts/{bank:04}_000.bin")))?;
        let at = 2 * (if won { VICTORY } else { DEFEAT } + which % 4);
        let id = commands.get(at..at + 2).map_or(0, |b| u16::from_le_bytes([b[0], b[1]]));
        Self::action(root, p, won, id)
    }
    /// An action of its own. None if the pak does not have it.
    pub fn action(root: &Path, p: &Fighter, won: bool, id: u16) -> Result<Option<Self>> {
        let bank = catalog(root)?.get(p.pick.slot).context("Invalid fighter slot")?.bank;
        let tables = kumite_fs::read(&root.join("parts/actions.bin"))?;
        let mut records = vec![usize::from(bank)];
        records.extend(roster::victory(p.pick.slot).filter(|_| won));
        records.extend([POSES, 908]);
        let mut files = Vec::new();
        for record in records {
            let [dir, tracks] = [1, 2].map(|j| root.join(format!("parts/{record:04}_{j:03}.bin")));
            if kumite_fs::exists(&dir) {
                files.push((kumite_fs::read(&dir)?, kumite_fs::read(&tracks)?));
            }
        }
        let banks = files.iter().map(|(dir, tracks)| Moves::read(dir, tracks, &tables)).collect::<Result<Vec<_>>>()?;
        let sounds = kumite_fs::read(&root.join(sound::FILE)).unwrap_or_default();
        let sounds = Tables::read(&sounds).ok();
        let bodies = Bodies::read(&kumite_fs::read(&root.join(bodies::FILE))?)?;
        let disc = Disc { sounds: sounds.as_ref(), bodies: &bodies };
        let mut clips = BTreeMap::new();
        let mut next = Some(id);
        while let Some(id) = next.filter(|id| !clips.contains_key(id)) {
            let Some(bank) = banks.iter().find(|b| b.ids().contains(&id)) else { break };
            let clip = Motion::read(bank, id, &p.shape.dimensions, disc).with_context(|| format!("pose {id:#x}"))?;
            next = clip.pair.and_then(|p| p.next);
            clips.insert(id, clip);
        }
        let rest = p.library.clips[&p.library.idle].frames[0].angles;
        settle(p.frame().neck, &rest, clips.values_mut().flat_map(|c| &mut c.frames));
        Ok(clips.contains_key(&id).then_some(Self { clips, id, frame: 0 }))
    }
    /// One tick of it, from the middle of the ring on.
    pub fn step(&mut self, p: &mut Fighter) {
        p.heard.clear();
        let mut clip = &self.clips[&self.id];
        if self.frame == clip.frames.len() {
            // (some go on with another clip or begin anew, and the others hold the last frame)
            let Some(pair) = clip.pair else { return };
            self.id = pair.next.filter(|id| self.clips.contains_key(id)).unwrap_or(self.id);
            self.frame = 0;
            p.hands.begin();
            clip = &self.clips[&self.id];
        }
        let mut pose = clip.frames[self.frame];
        let by = pose.points[0] - clip.frames[self.frame.saturating_sub(1)].points[0];
        p.pos += p.face.perp() * by.x - p.face * by.z;
        pose.center();
        p.pose = pose;
        self.frame += 1;
        p.hands.step(clip, self.frame);
        for &(at, noise) in &clip.noises {
            if usize::from(at) == self.frame {
                p.say(noise);
            }
        }
        p.bearing.swing(p.pose.extra.tail, self.frame);
    }
}
impl Fighter {
    /// Alone in the middle of the ring, for its [`Posture`].
    pub fn pose(&mut self) {
        (self.pos, self.face, self.state) = (Vec2::ZERO, Vec2::NEG_Y, State::Idle);
        self.bearing = Bearing::default();
        self.heard.clear();
        self.preview(0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires OK_TOBAL2_EXPORT"]
    fn everybody_has_a_pose_for_the_end() -> Result<()> {
        let root = std::path::PathBuf::from(std::env::var_os("OK_TOBAL2_EXPORT").context("disc")?);
        for slot in (0..QUEST_START).chain([15, 40, 120, 199]) {
            let mut f = Fight::matchup(&root, [Pick::first(slot), Pick::first(1)])?;
            let p = &mut f.players[0];
            for (won, which) in [true, false].into_iter().flat_map(|won| (0..4).map(move |i| (won, i))) {
                let mut posture = Posture::load(&root, p, won, which)?.with_context(|| format!("{slot} has no pose {which} ({won})"))?;
                p.pose();
                for _ in 0..600 {
                    posture.step(p);
                }
                assert!(p.pos.length() < 3000., "{slot} goes away in pose {which} ({won}): {}", p.pos);
                assert!(p.head().is_finite() && p.head().y > 0., "{slot} {which} {won}");
            }
        }
        Ok(())
    }
}
