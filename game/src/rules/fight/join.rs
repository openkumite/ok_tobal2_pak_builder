//! How one clip goes over into the next, and where that takes a fighter (0x8004b310, 0x8004629c). The limbs of a body
//! are where they are in the ring: a new clip begins there and takes over in up to sixteen frames, and it is laid so
//! that the foot or hand the last one stood on stays in its place. The end of a clip goes over into the fighter's stance.
use super::*;
use crate::rules::quest::field;

/// The standing limb a clip names, by its point (0x800c84b8).
const LIMBS: [usize; 5] = [0, 1, 2, 4, 5];
/// The limits of the shifts that divide by the frames of a change, from one on (0x800c8498).
#[rustfmt::skip]
const SHIFTS: [[u32; 2]; 16] = [
    [0, 31], [1, 31], [2, 3], [2, 31], [3, 4], [3, 5], [3, 6], [3, 31],
    [4, 5], [4, 5], [4, 6], [4, 6], [4, 6], [4, 7], [4, 8], [4, 31],
];
const LONGEST: usize = 16;

/// What a clip says about that.
#[derive(Clone, Default)]
pub(super) struct Seam {
    /// The limb it stands on, from a frame (from 0) on.
    stands: Vec<(u8, u8)>,
    /// How far its first frame is ahead of the last one of the clip before.
    step: [i32; 2],
    /// The first frame the end goes over into the stance after, if it does.
    until: Option<usize>,
    /// Frames the beginning takes. With 0 it begins at once.
    from: usize,
    /// The body moves, and does not only sway.
    moves: bool,
    /// Its own end is as good as its beginning.
    round: bool,
}
/// The flags a script adds to its clip.
pub(super) fn more<'a>(lines: impl Iterator<Item = &'a [u8]>) -> u32 {
    lines.fold(0, |all, line| match *line {
        [1, _, _, _, a, b, c, d, ..] => all | u32::from_le_bytes([a, b, c, d]),
        _ => all,
    })
}
impl Seam {
    pub(super) fn read<'a>(play: &super::super::action::Playback<'_>, lines: impl Iterator<Item = &'a [u8]>) -> Self {
        let (kind, words) = play.extra();
        let action = play.action();
        let (len, flags) = (usize::from(play.frames()), action.flags);
        let (mut more, mut same) = (0, false);
        for line in lines {
            match *line {
                [1, _, _, _, a, b, c, d, ..] => more |= u32::from_le_bytes([a, b, c, d]),
                [2, _, a, b, ..] => {
                    let next = u16::from_le_bytes([a, b]);
                    same = next == u16::MAX || next == action.id;
                }
                _ => {}
            }
        }
        let lasts = usize::from(kind & 0x40 != 0) + usize::from(kind & 0x20 != 0);
        let (stands, mut rest) = words.split_at(words.len().saturating_sub(lasts));
        let mut word = |bit: u8| {
            let (n, left) = rest.split_first().filter(|_| kind & bit != 0)?;
            rest = left;
            Some(i32::from(*n as i16))
        };
        let step = [word(0x40).unwrap_or(0), word(0x20).unwrap_or(0)];
        let from = match (more & 0x40_0000 != 0 || flags & 0x1_4000 != 0, flags & 0x200 != 0) {
            (true, _) => 8,
            _ if len < 15 => len / 2,
            (_, true) => usize::from(action.markers[0]).min(len).min(LONGEST),
            _ if len < 33 => len / 2,
            _ => LONGEST,
        };
        let until = match (from, flags & 0x200 != 0) {
            _ if more & 0x40_0000 != 0 || flags & 0x1_4000 != 0 => Some(len.saturating_sub(7)),
            _ if len < 15 => None,
            (_, true) => Some((usize::from(action.markers[0]).min(len) + 1).max(len - 15)),
            _ => Some((from + 1).max(len - 15)),
        };
        Self {
            stands: stands.iter().map(|w| w.to_le_bytes().into()).collect(),
            step,
            until: until.filter(|&at| action.pair[1] == 0 && !same && more & 0x2_0000 == 0 && at < len),
            from: if more & 0x1_0000 != 0 { 0 } else { from.max(1) },
            moves: flags & 0x40 != 0,
            round: flags & 0x1a_0100 != 0,
        }
    }
    /// The limb it stands on in this frame, from 1 on.
    fn limb(&self, frame: usize) -> usize {
        self.stands.iter().rev().find(|(at, _)| usize::from(*at) < frame).map_or(0, |(_, limb)| usize::from(*limb))
    }
}

type Points = [[i32; 3]; 6];
/// A change that is going on: by how much each point, turn and toe still differs, for each frame that is left.
#[derive(Clone, Copy)]
struct Change {
    points: Points,
    angles: [Vec3; rig::SLOTS],
    bends: [f32; 5],
    lean: f32,
    /// How many frames each point takes.
    spans: [usize; 6],
}
#[derive(Clone, Copy, Default)]
pub(super) struct Join {
    /// Where the clip is laid, where that has taken the fighter, and how it looks there.
    base: [i32; 2],
    at: Vec2,
    heading: i32,
    /// It begins in this tick, after one that stood on this limb and moved.
    fresh: Option<Fresh>,
    begins: Option<Change>,
    ends: Option<Change>,
}
#[derive(Clone, Copy)]
pub(super) struct Fresh {
    limb: usize,
    moved: bool,
    /// It was thrown (0x8004a070).
    thrown: bool,
    /// It only goes round.
    again: bool,
}

/// A point of a clip, turned to where its fighter looks.
fn across([sin, cos]: [i32; 2], [x, z]: [i32; 2]) -> [i32; 2] {
    [((x * cos) >> 12) + ((z * sin) >> 12), ((z * cos) >> 12) - ((x * sin) >> 12)]
}
fn turn(heading: i32) -> [i32; 2] {
    let (sin, cos) = (heading as f32 * rig::PART).sin_cos();
    [sin, cos].map(|v| (v * 4096.).round() as i32)
}
fn share(d: i32, [a, b]: [u32; 2]) -> i32 {
    (d >> a) + (d >> b)
}
fn whole(v: f32) -> i32 {
    v.round() as i32
}
/// These joints do not go over a way of more than a quarter, and not at all into a throw (0x8004a0d4, 0x80049aac).
const STIFF: [usize; 2] = [3, 5];
/// The way of a joint from one turn to another, whichever of the two ways to write it is the shorter (0x800499d4).
/// `whirls`: its body turns over in the air or at the end of its clip. The turn of the whole body is there at once.
fn way(joint: usize, whirls: bool, from: Vec3, to: Vec3) -> Vec3 {
    use std::f32::consts::{FRAC_PI_2, PI, TAU};
    if joint == 0 || STIFF.contains(&joint) && (whirls || (to.y - from.y).abs() > FRAC_PI_2) {
        return Vec3::ZERO;
    }
    let near = |v: Vec3| v - (v / TAU).round() * TAU;
    let (plain, other) = (near(to - from), near(Vec3::new(to.x + PI, PI - to.y, to.z + PI) - from));
    if plain.abs().element_sum() <= other.abs().element_sum() {
        plain
    } else {
        other
    }
}

impl Fighter {
    #[cfg(test)]
    pub fn place(&mut self, frame: usize) {
        self.show(frame);
        self.frame = frame;
    }
    #[cfg(test)]
    pub fn at(&self) -> usize {
        self.frame
    }
    /// What the clip that ends leaves to the next one.
    pub(super) fn leave(&self, id: u16) -> Fresh {
        let clip = &self.library.clips.get(&self.id);
        let seam = clip.map(|c| &c.seam);
        let again = id == self.id && clip.is_some_and(|c| c.seam.round && self.frame >= c.frames.len());
        let ended = clip.is_some_and(|c| self.frame >= c.frames.len());
        let limb = seam.map_or(0, |s| s.limb(self.frame.max(1)));
        // (a Quest puts the hero where he has climbed to)
        let climbed = self.free.is_some() && self.id == field::CLIMB;
        Fresh {
            limb,
            moved: self.state == State::Paired || climbed || seam.is_some_and(|s| s.moves || s.until.is_some() && ended && limb > 0),
            thrown: clip.is_some_and(|c| c.flags & 0x4000 != 0),
            again,
        }
    }
    /// Another body pushes it: its clip is laid elsewhere from the next tick on, unless another one begins there.
    pub(super) fn shove(&mut self, by: Vec2) {
        self.join.base[0] += whole(by.x);
        self.join.base[1] += whole(by.y);
    }
    pub(super) fn arrive(&mut self, fresh: Fresh) {
        self.join.fresh = Some(fresh);
    }
    /// How many frames each point takes from the last clip into this one. In a throw the part that was hit goes ahead
    /// of the others (0x80049db8).
    pub(super) fn spans(&self) -> [usize; 6] {
        let clip = &self.library.clips[&self.id];
        let from = clip.seam.from;
        if clip.flags & 0x1_4000 == 0 || self.join.fresh.is_some_and(|f| f.limb > 0) || from == 0 {
            return [from; 6];
        }
        let shift = match from {
            ..5 => 2,
            5..9 => 3,
            _ => 4,
        };
        let ahead = match self.joint {
            ..2 => 0..1,
            2..6 => 1..2,
            6..10 => 2..3,
            _ => 3..6,
        };
        std::array::from_fn(|i| 1 << if ahead.contains(&i) { shift >> 2 } else { shift })
    }
    /// Where the points of its body were in the ring before it slid in this tick.
    fn spread(&self) -> Points {
        let face = self.face;
        self.pose.points.map(|p| {
            let v = self.pos - self.slid + face.perp() * p.x - face * p.z;
            [v.x, p.y, v.y].map(whole)
        })
    }
    /// The point it strikes with, and how much higher that is on this frame than in its clip (0x8004ab58).
    fn bends(&self, clip: &Motion, frame: usize) -> Option<(usize, i32)> {
        if !clip.bends || self.taller.abs() <= 10 {
            return None;
        }
        let limb = match clip.kind {
            1 => 4,
            2 => 5,
            5 | 15 => 1,
            6 | 16 => 2,
            _ => return None,
        };
        let at = clip.startup + 1;
        let (span, part) = match at.min(clip.frames.len().saturating_sub(at)) {
            9.. => (9, 3),
            5.. => (5, 2),
            3.. => (3, 1),
            _ => return None,
        };
        let step = (self.taller * 4) >> (part + i32::from(clip.kind < 3));
        let left = span - frame.abs_diff(at) as i32;
        (left > 0).then_some((limb, step * left))
    }
    /// This frame of its clip, from 1 on, with what is left of a change, and where that takes the fighter.
    pub(super) fn show(&mut self, frame: usize) {
        let library = self.library.clone();
        let clip = &library.clips[&self.id];
        let seam = &clip.seam;
        let mut pose = clip.frames[frame - 1];
        let spans = self.spans();
        if self.state == State::Down {
            // (one who was thrown down lies as its paired clip ends)
            pose.level();
        }
        let heading = eye::heading(self.face);
        let turned = turn(heading);
        let moved = self.pos - self.join.at;
        let mut join = self.join;
        join.base[0] += whole(moved.x);
        join.base[1] += whole(moved.y);
        // (it turns about itself, and not about where the clip is laid)
        if join.fresh.is_none() && heading != join.heading {
            let at = self.pos.to_array().map(whole);
            let by = across(turn(heading - join.heading), std::array::from_fn(|i| join.base[i] - at[i]));
            join.base = [at[0] + by[0], at[1] + by[1]];
        }
        join.heading = heading;
        let lay = |base: [i32; 2], pose: &Pose| -> Points {
            pose.points.map(|p| {
                let [x, z] = across(turned, [whole(p.x), whole(p.z)]);
                [base[0] + x, whole(p.y), base[1] + z]
            })
        };
        let alike = |a: &Pose, b: &Pose| a.extra.beast == b.extra.beast;
        let mut points;
        if let Some(fresh) = join.fresh.take() {
            (join.begins, join.ends) = (None, None);
            if fresh.moved || seam.moves {
                let [x, z] = [across(turned, [whole(pose.points[0].x), whole(pose.points[0].z)]), across(turned, seam.step)].into_iter().reduce(|a, b| [b[0] - a[0], b[1] - a[1]]).unwrap_or_default();
                join.base = [whole(self.pos.x) + x, whole(self.pos.y) + z];
            }
            points = lay(join.base, &pose);
            if seam.from > 0 && !fresh.again && alike(&self.pose, &pose) {
                let old = self.spread();
                let by = spans.map(|n| SHIFTS[n.min(LONGEST) - 1]);
                let limb = LIMBS.get(fresh.limb).copied().filter(|&l| l > 0 && !pose.extra.beast);
                let off = limb.map_or([0; 3], |l| [points[l][0] - old[l][0], 0, points[l][2] - old[l][2]]);
                let steps: Points = std::array::from_fn(|i| std::array::from_fn(|k| if pose.extra.beast && fresh.limb > 0 { 0 } else { share(old[i][k] - points[i][k] + off[k], by[i]) }));
                if limb.is_some() {
                    join.base[0] -= steps[0][0] * seam.from as i32;
                    join.base[1] -= steps[0][2] * seam.from as i32;
                }
                points = std::array::from_fn(|i| std::array::from_fn(|k| old[i][k] - steps[i][k]));
                let part = 1. / seam.from as f32;
                let thrown = clip.flags & 0x4000 != 0 || fresh.thrown;
                let angles = std::array::from_fn(|i| way(i, thrown, pose.angles[i], self.pose.angles[i]) * part);
                let bends = std::array::from_fn(|i| (self.pose.extra.bends[i] - pose.extra.bends[i]) * part);
                let change = Change { points: steps, angles, bends, lean: (self.pose.lean - pose.lean) * part, spans };
                change.turn(&mut pose, seam.from as f32 - 1.);
                join.begins = Some(change);
            }
        } else {
            if seam.until == Some(frame) {
                let last = &clip.frames[clip.frames.len() - 1];
                let rest = &library.clips[&library.idle].frames[0];
                if alike(last, rest) {
                    let left = clip.frames.len() - frame;
                    let by = SHIFTS[left.clamp(1, LONGEST) - 1];
                    // (the stance looks where the clip has turned to)
                    let front = turn(i32::from(clip.links.front));
                    let [end, mut rest_points] = [last, rest].map(|p| p.points.map(|p| p.to_array().map(whole)));
                    let root = rest_points[0];
                    for p in &mut rest_points[1..] {
                        let [x, z] = across(front, [p[0] - root[0], p[2] - root[2]]);
                        (p[0], p[2]) = (root[0] + x, root[2] + z);
                    }
                    let limb = LIMBS.get(seam.limb(clip.frames.len())).copied().filter(|_| !rest.extra.beast).unwrap_or(0);
                    let off = [end[limb][0] - rest_points[limb][0], 0, end[limb][2] - rest_points[limb][2]];
                    let part = 1. / left as f32;
                    join.ends = Some(Change {
                        points: std::array::from_fn(|i| std::array::from_fn(|k| share(rest_points[i][k] - end[i][k] + off[k], by))),
                        angles: std::array::from_fn(|i| way(i, clip.flags & 0x80 != 0, last.angles[i], rest.angles[i]) * part),
                        bends: std::array::from_fn(|i| (rest.extra.bends[i] - last.extra.bends[i]) * part),
                        lean: 0.,
                        spans,
                    });
                }
            }
            let late = seam.until.and_then(|at| join.ends.map(|c| (c, frame.saturating_sub(at)))).filter(|_| seam.until.is_some_and(|at| frame >= at));
            if let Some((change, n)) = late {
                for (p, by) in pose.points.iter_mut().zip(&change.points) {
                    *p += Vec3::from_array(by.map(|v| (v * n as i32) as f32));
                }
                change.turn(&mut pose, n as f32);
                points = lay(join.base, &pose);
            } else {
                points = lay(join.base, &pose);
                if let Some(change) = join.begins {
                    let left = seam.from.saturating_sub(frame);
                    for ((p, by), span) in points.iter_mut().zip(&change.points).zip(change.spans) {
                        (0..3).for_each(|k| p[k] += by[k] * span.saturating_sub(frame) as i32);
                    }
                    change.turn(&mut pose, left as f32);
                }
            }
        }
        // (the limb it strikes with goes to where one of another height is hit, 0x800460c0)
        if let Some((limb, by)) = self.bends(clip, frame) {
            points[limb][1] += whole(by as f32 / self.tall());
        }
        self.pos = Vec2::new(points[0][0] as f32, points[0][2] as f32);
        join.at = self.pos;
        for (p, v) in pose.points.iter_mut().zip(&points) {
            let d = Vec2::new((v[0] - points[0][0]) as f32, (v[2] - points[0][2]) as f32);
            *p = Vec3::new(self.face.perp().dot(d), v[1] as f32, -self.face.dot(d));
        }
        self.join = join;
        self.pose = pose;
        (self.slid, self.joint) = (Vec2::ZERO, 0);
    }
}
impl Change {
    fn turn(&self, pose: &mut Pose, times: f32) {
        pose.angles.iter_mut().zip(&self.angles).for_each(|(a, by)| *a += *by * times);
        pose.extra.bends.iter_mut().zip(&self.bends).for_each(|(a, by)| *a += *by * times);
        pose.lean += self.lean * times;
    }
}
