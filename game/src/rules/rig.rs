//! Where the joints of a body are, as 0x80046d98 of SLPM-86033 has it. A clip says where the pelvis, both feet, the
//! chest and both hands go, and how the parts of the body are turned. Limbs are bent as those of a standard body, and
//! then the fighter's own bones are laid along them. Beasts have clips of angles only. A mesh is drawn with joints
//! of its own, many of them halfway between two others (0x80071854).
use super::fight::{Fighter, State};
use glam::{Affine3A, Mat3, Mat3A, Vec3};
use ok_tobal2_converter::{
    bodies::{Frame, Neck},
    geometry::Dimensions,
};
use std::f32::consts::{FRAC_PI_2, PI, TAU};

/// The bones a mesh can have.
pub const BONES: usize = 65;
pub type Matrices = [Affine3A; BONES];
/// Those of the body, and from 41 on those only a mesh has.
type Joints = [Affine3A; 72];

/// Turns are in 4096 parts of a full one on the disc.
pub const PART: f32 = TAU / 4096.;
/// How many joints a clip can turn.
pub const SLOTS: usize = 19;
/// The standard body: shoulders, arms and legs, of the left side. The right one mirrors `z`.
const SHOULDER: Vec3 = Vec3::new(296., 0., 102.);
const COLLAR: f32 = 143.;
const ARM: [f32; 2] = [245.; 2];
const HIP: Vec3 = Vec3::new(184., 0., 92.);
const LEG: [f32; 2] = [409., 440.];
/// How high a wrist or an ankle is at least.
const FLOOR: f32 = 122.;
/// How high a tail that hangs down stays at its first joint, and how much lower at each further one.
const DRAG: [f32; 2] = [143., 20.];
/// The joint of each bone of a mesh (0x80011c18).
#[rustfmt::skip]
const DRAWN: [u8; BONES] = [
    0, 1, 1, 62, 41, 47, 2, 52, 3, 54, 4, 56, 5, 48, 6, 53, 7, 55, 8, 57, 9,
    20, 21, 22, 23, 24, 25, 20, 21, 22, 23, 24, 24,
    49, 12, 58, 13, 60, 14, 50, 15, 59, 16, 61, 17,
    63, 42, 43, 26, 27, 71, 44, 64, 45, 65, 46, 66, 66, 68, 69, 70, 35, 51, 36, 37,
];

/// What a clip says besides targets and the turns of the joints.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Extra {
    /// A beast's clip, of angles only.
    pub beast: bool,
    /// The angles of 14 on are the clip's own.
    pub head: bool,
    /// How both toes are bent. Of a beast: the jaw, both hind and both front legs.
    pub bends: [f32; 5],
    /// How the root of the tail and the rest of it are turned, if the clip says so.
    pub tail: Option<[f32; 4]>,
}

/// What a body does by itself: its tail sways, and its head turns to the opponent.
#[derive(Clone, Copy, Debug)]
pub struct Bearing {
    pub tail: [f32; 4],
    sway: [f32; 2],
    look: [f32; 2],
}
impl Default for Bearing {
    fn default() -> Self {
        Self { tail: [-1000., 0., -108., 0.], sway: [6.; 2], look: [0.; 2] }
    }
}
impl Bearing {
    /// One tick of the tail (0x80044ae8).
    pub fn swing(&mut self, clip: Option<[f32; 4]>, tick: usize) {
        if let Some(tail) = clip {
            self.tail = tail.map(|a| a / PART);
            return;
        }
        let [lift, side, ..] = &mut self.tail;
        let ease = |d: f32| d.clamp(-128., 128.);
        *lift = -1000. - ease(-1000. - *lift - 3.);
        *side = ease(*side + 3.);
        for (i, (angle, by)) in self.tail[2..].iter_mut().zip(&mut self.sway).enumerate() {
            let most = [128., 256.][i];
            if angle.abs() > most {
                *angle = most.copysign(*angle);
                *by = -(2. + ((tick + 5 * i) % 8) as f32).copysign(*angle);
            } else {
                *angle += *by;
            }
        }
    }
    /// The head turns to what it sees at these angles (0x800430d0), and comes back when there is nothing to look at.
    pub fn watch(&mut self, seen: Option<[f32; 2]>) {
        for (i, angle) in self.look.iter_mut().enumerate() {
            let (step, most) = [(64., 768.), (16., 512.)][i];
            *angle = seen.map_or(*angle * 0.875, |s| (*angle + (s[i] - *angle).clamp(-step, step)).clamp(-most, most));
        }
    }
    fn gaze(&self) -> Mat3 {
        Mat3::from_rotation_z(self.look[0] * PART) * Mat3::from_rotation_y(self.look[1] * PART)
    }
}

pub fn euler(a: Vec3) -> Mat3 {
    Mat3::from_rotation_z(a.z) * Mat3::from_rotation_y(a.y) * Mat3::from_rotation_x(a.x)
}
fn at(point: Vec3, rotation: Mat3) -> Affine3A {
    Affine3A::from_mat3_translation(rotation, point)
}
fn turned(m: Affine3A, r: Mat3) -> Affine3A {
    Affine3A { matrix3: m.matrix3 * Mat3A::from(r), translation: m.translation }
}
fn moved(m: Affine3A, v: Vec3) -> Affine3A {
    m * Affine3A::from_translation(v)
}
fn along(m: Affine3A, d: &Dimensions, i: usize) -> Affine3A {
    moved(m, Vec3::X * d[i][0] as f32)
}
fn row(d: &Dimensions, i: usize) -> Vec3 {
    Vec3::from_array(d[i].map(|n| n as f32))
}
/// The shortest turn of `m` that brings its X axis to a point seen from it (0x800433f8).
fn aimed(m: Mat3, to: Vec3) -> Mat3 {
    let flat = to.x.hypot(to.y);
    m * Mat3::from_rotation_z(to.y.atan2(to.x)) * Mat3::from_rotation_y((-to.z).atan2(flat))
}
/// Two bones that reach for a point (0x80043a5c): how each is turned.
fn reach(m: Mat3, to: Vec3, [upper, lower]: [f32; 2], elbow: bool) -> [Mat3; 2] {
    let m = aimed(m, to);
    let far = to.length();
    if far >= upper + lower {
        return [m; 2];
    }
    let far = far.max((upper - lower).abs() + 1.);
    let angle = |a: f32, b: f32, c: f32| ((a * a + b * b - c * c) / (2. * a * b)).clamp(-1., 1.).acos();
    let (near, open) = (angle(far, lower, upper), angle(lower, upper, far));
    let way = if elbow { 1. } else { -1. };
    let second = m * Mat3::from_rotation_z(way * near);
    [second * Mat3::from_rotation_z(-way * (PI - open)), second]
}
/// Halfway between two joints, at the second one (0x8002a454).
fn half(a: Affine3A, b: Affine3A) -> Affine3A {
    mixed(a.matrix3 + b.matrix3, b)
}
fn mixed(sum: Mat3A, b: Affine3A) -> Affine3A {
    let rows = Mat3::from(sum).transpose();
    let (y, z) = (rows.y_axis.normalize_or_zero(), rows.x_axis.cross(rows.y_axis).normalize_or_zero());
    if y == Vec3::ZERO || z == Vec3::ZERO {
        return b;
    }
    Affine3A { matrix3: Mat3::from_cols(y.cross(z), y, z).transpose().into(), translation: b.translation }
}

/// Everything about one pose, seen along the fighter's front (which is -Z) from where it stands.
struct Body<'a> {
    fighter: &'a Fighter,
    own: &'a Dimensions,
    frame: Frame,
    out: Joints,
}
impl Body<'_> {
    fn angle(&self, slot: usize) -> Mat3 {
        euler(self.fighter.pose.angles[slot])
    }
    fn bend(&self, i: usize) -> Mat3 {
        Mat3::from_rotation_z(self.fighter.pose.extra.bends[i])
    }
    fn target(&self, i: usize) -> Vec3 {
        let v = self.fighter.pose.points[i];
        // (one who falls beside the ring goes below its floor)
        let limb = !matches!(i, 0 | 3);
        if limb && self.fighter.state != State::Falling {
            v.with_y(v.y.max(FLOOR))
        } else {
            v
        }
    }
    fn solve(&mut self) {
        let points = &self.fighter.pose.points;
        let root = at(points[0], self.angle(0));
        self.out = [Affine3A { translation: (points[0] * Vec3::new(1., self.fighter.scale(), 1.)).into(), ..root }; 72];
        if self.fighter.pose.extra.beast {
            self.chain();
        } else {
            self.reaches(root);
        }
        self.tail();
        self.lift();
        self.draw();
    }
    /// Whoever crouches and is not one of the first ten keeps the lower toe above the floor (0x8004757c).
    fn lift(&mut self) {
        let low = self.out[5].translation.y.min(self.out[9].translation.y);
        if low < 0. && self.fighter.pick.slot >= 10 && self.fighter.ducks() {
            self.out[..41].iter_mut().for_each(|m| m.translation.y -= low);
        }
    }
    /// The common case: with targets.
    fn reaches(&mut self, root: Affine3A) {
        let base = Mat3::from(root.matrix3);
        let start = Vec3::from(root.translation);
        let chest = base * self.angle(6);
        let chest = aimed(chest, chest.transpose() * (self.target(3) - start));
        self.out[10] = Affine3A { matrix3: chest.into(), ..self.out[0] };
        self.head(turned(along(self.out[10], self.own, 11), self.angle(7)));
        for side in 0..2 {
            self.arm(side, at(start, chest));
        }
        self.out[1] = turned(self.out[0], self.angle(1));
        for side in 0..2 {
            self.leg(side, turned(root, self.angle(1)));
        }
    }
    fn head(&mut self, neck: Affine3A) {
        let look = self.fighter.bearing.gaze();
        if self.frame.neck == Neck::Short {
            self.out[11] = turned(neck, look);
            return;
        }
        // The head of a long neck turns, and not the neck.
        let long = self.frame.neck == Neck::Long;
        self.out[11] = if long { neck } else { turned(neck, look) };
        let head = turned(moved(self.out[11], row(self.own, 28)), self.angle(14));
        self.out[28] = if long { turned(head, look) } else { head };
        let jaw = if long && self.fighter.pose.extra.head { self.angle(15) } else { Mat3::from_rotation_x(FRAC_PI_2) };
        self.out[29] = turned(moved(self.out[28], row(self.own, 29)), jaw);
    }
    fn arm(&mut self, side: usize, chest: Affine3A) {
        let (slot, joint, bone) = (9 + 3 * side, 12 + 3 * side, 12 + 4 * side);
        let shoulder = turned(moved(chest, SHOULDER * Vec3::new(1., 1., [-1., 1.][side])), self.angle(slot - 1));
        let collar = turned(moved(shoulder, Vec3::X * COLLAR), self.angle(slot));
        let seen = collar.inverse().transform_point3(self.target(4 + side));
        let [upper, lower] = reach(collar.matrix3.into(), seen, ARM, true);
        let own = Affine3A { matrix3: shoulder.matrix3, ..moved(self.out[10], row(self.own, bone)) };
        self.out[30 + side] = own;
        self.out[joint] = Affine3A { matrix3: upper.into(), ..along(own, self.own, bone + 1) };
        self.out[joint + 1] = Affine3A { matrix3: lower.into(), ..along(self.out[joint], self.own, bone + 2) };
        self.out[joint + 2] = turned(along(self.out[joint + 1], self.own, bone + 3), self.angle(slot + 1));
        if self.frame.neck == Neck::Beast {
            self.paw(side);
        }
    }
    fn paw(&mut self, side: usize) {
        let end = along(self.out[14 + 3 * side], self.own, 26 + side);
        self.out[26 + side] = Affine3A { matrix3: self.angle(17 + side).into(), ..end };
    }
    fn leg(&mut self, side: usize, pelvis: Affine3A) {
        let (slot, joint) = (2 + 2 * side, 2 + 4 * side);
        let mut hip = moved(pelvis, HIP * Vec3::new(1., 1., [-1., 1.][side]));
        if self.frame.turned {
            hip = turned(hip, Mat3::from_rotation_y(PI));
        }
        let hip = turned(hip, self.angle(slot));
        let seen = hip.inverse().transform_point3(self.target(1 + side));
        let [upper, lower] = reach(hip.matrix3.into(), seen, LEG, false);
        self.out[joint] = Affine3A { matrix3: upper.into(), ..moved(self.out[1], row(self.own, joint)) };
        self.out[joint + 1] = Affine3A { matrix3: lower.into(), ..along(self.out[joint], self.own, joint + 1) };
        self.out[joint + 2] = Affine3A { matrix3: self.angle(slot + 1).into(), ..along(self.out[joint + 1], self.own, joint + 2) };
        self.toe(joint, self.bend(side));
    }
    fn toe(&mut self, joint: usize, bend: Mat3) {
        self.out[joint + 3] = turned(moved(self.out[joint + 2], row(self.own, joint + 3)), bend);
    }
    /// A beast's clip (0x800480a4): each joint is turned against the one before it.
    fn chain(&mut self) {
        let root = self.out[0];
        self.out[10] = turned(root, self.angle(6));
        let bearing = self.fighter.bearing;
        let look = Bearing { look: bearing.look.map(|a| a / 2.), ..bearing }.gaze();
        self.out[11] = turned(along(self.out[10], self.own, 11), self.angle(7) * look);
        self.out[28] = turned(moved(self.out[11], row(self.own, 28)), self.angle(14) * look);
        self.out[29] = turned(moved(self.out[28], row(self.own, 29)), Mat3::from_rotation_x(FRAC_PI_2) * self.bend(0));
        self.out[1] = turned(root, self.angle(1));
        for side in 0..2 {
            let (slot, joint, bone) = (8 + 3 * side, 12 + 3 * side, 12 + 4 * side);
            let shoulder = turned(moved(self.out[10], row(self.own, bone)), self.angle(slot));
            self.out[30 + side] = shoulder;
            self.out[joint] = turned(along(shoulder, self.own, bone + 1), self.angle(slot + 1));
            self.out[joint + 1] = turned(along(self.out[joint], self.own, bone + 2), self.bend(3 + side));
            self.out[joint + 2] = turned(along(self.out[joint + 1], self.own, bone + 3), self.angle(slot + 2));
            self.paw(side);
            let (slot, joint) = (2 + 2 * side, 2 + 4 * side);
            self.out[joint] = turned(moved(self.out[1], row(self.own, joint)), self.angle(slot));
            self.out[joint + 1] = turned(along(self.out[joint], self.own, joint + 1), self.bend(1 + side));
            self.out[joint + 2] = turned(along(self.out[joint + 1], self.own, joint + 2), self.angle(slot + 1));
            self.toe(joint, Mat3::IDENTITY);
            self.out[joint + 3].matrix3 = self.angle(15 + side).into();
        }
    }
    /// One that a clip turns (0x80047630), or one that hangs and does not sink into the floor (0x80044ae8).
    fn tail(&mut self) {
        let led = self.fighter.pose.extra.tail.is_some();
        if !(self.frame.tail || led) {
            return;
        }
        let [lift, side, mut curl, mut sweep] = self.fighter.bearing.tail.map(|a| a * PART);
        let turn = |a: f32, b: f32| Mat3::from_rotation_z(a) * Mat3::from_rotation_y(b);
        let mut m = turned(moved(self.out[1], row(self.own, 20)), turn(lift, side));
        self.out[20] = m;
        for i in 21..25 {
            let length = self.own[i][0] as f32;
            let lowest = DRAG[0] - DRAG[1] * (i - 21) as f32;
            let end = moved(m, Vec3::X * length);
            let height = Vec3::from(m.translation).y;
            let lies = !led && self.fighter.state != State::Falling && end.translation.y < lowest;
            if lies {
                let x = m.matrix3.x_axis;
                let heading = Mat3::from_rotation_y((-x.z).atan2(x.x));
                let dip = ((height - lowest).max(0.) / length.max(1.)).min(1.).asin();
                m.matrix3 = (heading * Mat3::from_rotation_z(-dip)).into();
                self.out[i - 1].matrix3 = m.matrix3;
            }
            m = moved(m, Vec3::X * length);
            if i == 23 {
                (curl, sweep) = (curl * 1.5, sweep * 1.5);
            }
            if !lies {
                m = turned(m, turn(curl, sweep));
            }
            self.out[i] = m;
        }
    }
    /// The joints of the mesh.
    fn draw(&mut self) {
        let j = &mut self.out;
        let cols = |m: Affine3A, f: fn(Mat3A) -> Mat3A| Affine3A { matrix3: f(m.matrix3), ..m };
        j[41] = cols(j[10], |m| Mat3A::from_cols(-m.x_axis, -m.y_axis, m.z_axis));
        for (to, from) in [(42, 11), (43, 28), (44, 29)] {
            j[to] = cols(j[from], |m| Mat3A::from_cols(-m.z_axis, m.x_axis, -m.y_axis));
        }
        for (to, y) in [(45, -FRAC_PI_2), (46, FRAC_PI_2)] {
            j[to] = turned(j[to - 15], Mat3::from_rotation_x(-FRAC_PI_2) * Mat3::from_rotation_y(y));
        }
        if self.frame.neck == Neck::Short {
            j[43] = j[42];
        }
        let halves = [
            (62, 1, 41),
            (47, 1, 2),
            (48, 1, 6),
            (52, 2, 3),
            (53, 6, 7),
            (54, 3, 4),
            (55, 7, 8),
            (56, 4, 5),
            (57, 8, 9),
            (64, 41, 45),
            (65, 41, 46),
            (49, 41, 12),
            (50, 41, 15),
            (58, 12, 13),
            (59, 15, 16),
            (63, 41, 42),
            (70, 42, 43),
            (71, 43, 44),
            (51, 2, 6),
        ];
        for (to, a, b) in halves {
            j[to] = half(j[a], j[b]);
        }
        j[51].translation = (j[2].translation + j[6].translation) / 2.;
        for (to, from) in [(60, 14), (61, 17), (66, 26), (67, 27)] {
            j[to] = j[from];
        }
        j[68] = mixed(j[1].matrix3 * 0.5 + j[41].matrix3, j[41]);
        j[69] = mixed(j[1].matrix3 + j[41].matrix3 * 0.5, j[41]);
        for i in [36, 37] {
            j[i] = moved(j[11], row(self.own, i));
        }
    }
}

/// All joints of a fighter in the world.
fn joints(p: &Fighter, d: &Dimensions) -> Joints {
    let mut body = Body { fighter: p, own: d, frame: p.frame(), out: [Affine3A::IDENTITY; 72] };
    body.solve();
    let place = stand(p);
    let size = Affine3A::from_scale(Vec3::splat(p.grown));
    body.out.map(|m| place * size * m)
}
/// The disc's axes: X to the side, Z away from the opponent.
fn stand(p: &Fighter) -> Affine3A {
    let front = Vec3::new(p.face.x, 0., p.face.y);
    at(Vec3::new(p.pos.x, 0., p.pos.y), Mat3::from_cols(front.cross(Vec3::Y), Vec3::Y, -front))
}
/// Those the spheres of [`super::body`] are at.
pub fn skeleton(p: &Fighter, d: &Dimensions) -> [Affine3A; 30] {
    let all = joints(p, d);
    std::array::from_fn(|i| all[i])
}
/// Those a mesh is drawn with.
pub fn solve(p: &Fighter, d: &Dimensions) -> Matrices {
    let all = joints(p, d);
    DRAWN.map(|i| all[usize::from(i)])
}
/// At which angles the head of a fighter would look straight at the neck of the other one.
pub fn gaze(p: &Fighter, d: &Dimensions, other: &Fighter, e: &Dimensions) -> [f32; 2] {
    let head = skeleton(p, d)[if p.frame().neck == Neck::Short { 11 } else { 28 }];
    let point = skeleton(other, e)[11].translation;
    // (without what it looks aside already)
    let base = head.matrix3 * Mat3A::from(p.bearing.gaze().transpose());
    let v = Vec3::from(base.transpose() * (point - head.translation));
    [v.y.atan2(v.x) / PART, (-v.z).atan2(v.x.hypot(v.y)) / PART]
}

/// A beast's clip has no targets: where its feet, chest and hands are, for those who ask.
pub(super) fn chain_targets(root: Vec3, angles: &[[i16; 3]], d: &Dimensions) -> [Vec3; 6] {
    let turn = |slot: usize| angles.get(slot).map_or(Mat3::IDENTITY, |a| euler(Vec3::from_array(a.map(f32::from)) * PART));
    let start = at(root, turn(0));
    let limb = |from: Affine3A, bones: std::ops::RangeInclusive<usize>, slot: usize| {
        let first = *bones.start();
        bones.fold(from, |m, i| if i == first { turned(moved(m, row(d, i)), turn(slot)) } else { along(m, d, i) })
    };
    let (hip, chest) = (turned(start, turn(1)), turned(start, turn(6)));
    let ends = [start, limb(hip, 2..=4, 2), limb(hip, 6..=8, 4), along(chest, d, 11), limb(chest, 12..=15, 8), limb(chest, 16..=19, 11)];
    ends.map(|m| m.translation.into())
}
