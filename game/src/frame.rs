//! Native match view.
use super::raster::{self, Frame, Page, Pixel, Vertex};
use crate::ending::View;
use crate::opening::Cue;
use crate::rules::fight::{
    camera::{Eye, HEIGHT},
    missile::Missiles,
    Fight, Fighter, Pick, DEFAULT_MATCH,
};
use crate::rules::rig;
use anyhow::{ensure, Context, Result};
use glam::{Affine3A, Mat3, Vec2, Vec3};
use ok_tobal2_converter::{
    blocks::parts,
    face::{self, Film},
    font::{self, Fonts},
    geometry::{self, Dimensions, Geometry},
    items,
    shots::Stand,
    texture,
    vram::Vram,
};
use std::path::Path;

#[path = "rooms.rs"]
mod rooms;
fn vector(p: [i32; 3]) -> Vec3 {
    Vec3::from_array(p.map(|x| x as f32))
}
// Arena block zero contains three directional lights and an ambient
// term. Directions and RGB weights are separate padded triplets.
pub struct Lights {
    pub directions: Mat3,
    pub colors: Mat3,
    pub ambient: Vec3,
}
impl Lights {
    pub fn read(data: &[u8]) -> Result<Self> {
        ensure!(data.len() >= 168, "Incomplete Tobal 2 arena lights");
        let at = |byte: usize| {
            let mut a = [0; 3];
            for (value, raw) in a.iter_mut().zip(data[byte..byte + 12].as_chunks::<4>().0) {
                *value = i32::from_le_bytes(*raw);
            }
            vector(a)
        };
        let directions = Mat3::from_cols_array_2d(&[60, 76, 92].map(|i| at(i).normalize_or_zero().to_array())).transpose();
        let colors = Mat3::from_cols(at(108), at(124), at(140)) / 4096.;
        Ok(Self { directions, colors, ambient: at(156) / 4096. })
    }
}
/// How the things in the bag are seen: from above, by 384 of 4096.
const TILT: f32 = 384. * std::f32::consts::TAU / 4096.;
pub struct ActorLight<'a> {
    stage: &'a Lights,
    local: [Mat3; 65],
}
impl ActorLight<'_> {
    fn shade(&self, joint: usize, normal: Vec3) -> Vec3 {
        let intensity = (self.local[joint] * (normal / 4096.)).max(Vec3::ZERO);
        self.stage.ambient + self.stage.colors * intensity
    }
}

pub struct Corner {
    pub index: usize,
    pub uv: Vec2,
    pub normal: Option<Vec3>,
    /// Which normal of a fighter model that is.
    pub lit: Option<usize>,
    pub color: Vec3,
}
pub struct Polygon {
    pub corners: Vec<Corner>,
    pub page: Option<Page>,
}
pub struct Model {
    pub vertices: Vec<(usize, Vec3)>,
    pub faces: Vec<Polygon>,
    pub mem: std::sync::Arc<Vram>,
    pub projected: Vec<Vec3>,
}
impl Model {
    /// The one that Oliems throws.
    pub fn blade(root: &Path) -> Result<Self> {
        Ok(Self::new(Geometry::tool(&kumite_fs::read(&root.join("parts/1087_000.bin"))?).context("Invalid Tobal 2 blade")?, Vram::default()))
    }
    fn new(g: Geometry<'_>, mem: impl Into<std::sync::Arc<Vram>>) -> Self {
        let projected = vec![Vec3::ZERO; g.vertices.len()];
        let vertices = g.vertices.iter().map(|v| (v.bone, vector(v.position))).collect();
        let faces = g
            .faces
            .iter()
            .map(|f| {
                let data = match f.opcode {
                    28..=31 => &f.packet[8..],
                    34 | 35 => &f.packet[4..],
                    _ => &[],
                };
                let page = (!data.is_empty()).then(|| Page { page: u16::from_le_bytes([data[6], data[7]]), clut: u16::from_le_bytes([data[2], data[3]]) });
                let corners = f
                    .indices()
                    .iter()
                    .enumerate()
                    .map(|(j, &index)| {
                        let v = &g.vertices[index];
                        let p = [0, 4, 8, 10][j];
                        let uv = if page.is_some() { Vec2::new(data[p] as f32, data[p + 1] as f32) } else { Vec2::ZERO };
                        let color = f.shades[j].or(f.color).or(v.color).unwrap_or([128; 3]);
                        Corner { index, uv, color: Vec3::from_array(color.map(f32::from)), normal: f.normal.or(v.normal).map(vector), lit: f.lit.or(v.lit) }
                    })
                    .collect();
                Polygon { corners, page }
            })
            .collect();
        Self { vertices, faces, mem: mem.into(), projected }
    }
    /// Draws a thing that does not turn.
    fn lay(&mut self, out: &mut Frame, stage: &Lights, project: impl Fn(Vec3) -> Vec3) {
        for (dst, &(_, p)) in self.projected.iter_mut().zip(&self.vertices) {
            *dst = project(p);
        }
        self.draw(out, Some(&ActorLight { stage, local: [stage.directions; 65] }), false);
    }
    /// The blades of Oliems that fly.
    fn blades(&mut self, out: &mut Frame, stage: &Lights, all: &Missiles, project: impl Fn(Vec3) -> Vec3) {
        for (at, turn) in all.seen().flat_map(|p| p.blades()) {
            for (dst, &(_, p)) in self.projected.iter_mut().zip(&self.vertices) {
                *dst = project(at + turn * p * 1.25);
            }
            self.draw(out, Some(&ActorLight { stage, local: [stage.directions * turn; 65] }), false);
        }
    }
    /// Turning about its middle, seen from a little above, in the middle of a place on the screen (0x800a49b8).
    pub(super) fn show(&mut self, out: &mut Frame, stage: &Lights, [x, y]: [usize; 2], away: f32, tick: u32) {
        let turn = Mat3::from_rotation_x(TILT) * Mat3::from_rotation_y((tick * 16 % 4096) as f32 * std::f32::consts::TAU / 4096.);
        for (dst, &(_, p)) in self.projected.iter_mut().zip(&self.vertices) {
            let p = turn * p;
            let z = away - p.z;
            *dst = Vec3::new(x as f32 + p.x * 512. / z, y as f32 - p.y * 512. / z, z);
        }
        self.draw(out, Some(&ActorLight { stage, local: [stage.directions * turn; 65] }), false);
    }
    /// A thing of Quest, about its middle.
    pub(super) fn thing(m: &items::Model, mem: std::sync::Arc<Vram>) -> Self {
        let point = |p: [i16; 3]| Vec3::from_array(p.map(f32::from));
        let vertices: Vec<_> = m.vertices.iter().map(|&p| (0, point(p))).collect();
        let side = |s: &items::Side| Polygon {
            corners: s.corners.iter().map(|&(i, c)| Corner { index: i.into(), uv: Vec2::ZERO, color: Vec3::from_array(c.map(f32::from)), normal: s.normal.map(point), lit: None }).collect(),
            page: None,
        };
        Self { projected: vec![Vec3::ZERO; vertices.len()], faces: m.sides.iter().map(side).collect(), vertices, mem }
    }
    fn place(&mut self, joints: &[Affine3A; 65], project: impl Fn(Vec3) -> Vec3) {
        for (dst, &(bone, local)) in self.projected.iter_mut().zip(&self.vertices) {
            *dst = project(joints[bone].transform_point3(local));
        }
    }
    fn draw(&self, out: &mut Frame, light: Option<&ActorLight<'_>>, shadow: bool) {
        for face in &self.faces {
            let mut points = [Vertex::default(); 4];
            let mut visible = true;
            for (vertex, c) in points.iter_mut().zip(&face.corners) {
                vertex.pos = self.projected[c.index];
                if vertex.pos.z <= 0. {
                    visible = false;
                    break;
                }
                vertex.uv = c.uv;
                vertex.color = if shadow {
                    Vec3::ZERO
                } else if let (Some(light), Some(normal)) = (light, c.normal) {
                    c.color * light.shade(self.vertices[c.index].0, normal)
                } else {
                    c.color
                };
            }
            if !visible {
                continue;
            }
            let page = if shadow { None } else { face.page };
            let [a, b, c, d] = points;
            if face.corners.len() == 4 {
                out.triangle(&self.mem, page, [a, b, d]);
                out.triangle(&self.mem, page, [b, c, d]);
            } else {
                out.triangle(&self.mem, page, [a, b, c])
            }
        }
    }
}
/// The head of one who says something.
struct Head {
    part: geometry::Talk,
    film: Film,
    /// Where its vertices are in the mesh.
    mesh: Vec<Vec3>,
    /// The corners of the model that have one of its normals, and which.
    lit: Vec<([usize; 2], usize)>,
}
impl Head {
    /// None if the pak has none for this one.
    fn load(root: &Path, record: usize, bytes: &[u8], model: &Model) -> Option<Self> {
        let part = geometry::talk(bytes)?;
        let data = face::files(record).map(|f| root.join(f)).find(|f| kumite_fs::exists(f)).and_then(|f| kumite_fs::read(&f).ok())?;
        let film = Film::read(&data).ok().filter(|f| f.fits(&part))?;
        let mesh = model.vertices.get(part.points.clone())?.iter().map(|v| v.1).collect();
        let corners = model.faces.iter().enumerate().flat_map(|(i, f)| f.corners.iter().enumerate().map(move |(j, c)| ([i, j], c.lit)));
        let lit = corners.filter_map(|(at, n)| Some((at, n.filter(|n| part.normals.contains(n))? - part.normals.start))).collect();
        Some(Self { part, film, mesh, lit })
    }
    /// How it looks so many ticks after it began to talk.
    fn go(&self, model: &mut Model, tick: usize) {
        let (points, normals) = self.film.frame(tick / face::TICKS, &self.part);
        for ((v, mesh), p) in model.vertices[self.part.points.clone()].iter_mut().zip(&self.mesh).zip(points) {
            v.1 = vector(face::whole(p, mesh.to_array().map(|c| c as i32)));
        }
        let normals: Vec<_> = normals.map(vector).collect();
        for &([i, j], n) in &self.lit {
            // (the last ones of one head are missing)
            if let Some(&n) = normals.get(n).filter(|n| **n != Vec3::ZERO) {
                model.faces[i].corners[j].normal = Some(n);
            }
        }
    }
}
pub struct Body {
    pub model: Model,
    /// The hands, and the paws of some monsters.
    shapes: Vec<geometry::Shape>,
    talk: Option<Head>,
    /// A coarser body, only to cast the shadow.
    shadow: Model,
    pub dimensions: Dimensions,
    /// Only the shadow shows.
    pub hidden: bool,
}
impl Body {
    pub fn load(root: &Path, id: usize) -> Result<Self> {
        let read = |j| kumite_fs::read(&root.join(format!("parts/{id:04}_{j:03}.bin")));
        let bytes = read(0)?;
        let (dimensions, g) = Geometry::fighter(&bytes).context("Invalid Tobal 2 fighter mesh")?;
        let shapes = geometry::shapes(&bytes);
        ensure!(shapes.iter().all(|s| s.first + s.keys[0].len() <= g.vertices.len()), "Invalid Tobal 2 hands");
        let coarse = read(1)?;
        let (_, shadow) = Geometry::fighter(&coarse).context("Invalid Tobal 2 shadow mesh")?;
        ensure!(g.vertices.iter().chain(&shadow.vertices).all(|v| v.bone < 65), "Invalid fighter joint");
        let mut mem = Vram::default();
        let pixels = read(2)?;
        if pixels != [0; 4] {
            mem.upload(&pixels)?;
        }
        Ok(Self { model: Model::new(g, mem), shapes, talk: None, shadow: Model::new(shadow, Vram::default()), dimensions, hidden: false })
    }
    fn draw(&mut self, out: &mut Frame, camera: &Camera, p: &Fighter, stage: &Lights) {
        self.draw_pose(out, p, stage, |point| camera.project(point));
    }
    /// It will say what a winner says, if there is a face for that.
    fn talks(&mut self, root: &Path, id: usize, record: usize) -> Result<()> {
        let bytes = kumite_fs::read(&root.join(format!("parts/{id:04}_000.bin")))?;
        self.talk = Head::load(root, record, &bytes, &self.model);
        Ok(())
    }
    pub fn draw_pose(&mut self, out: &mut Frame, p: &Fighter, stage: &Lights, project: impl Fn(Vec3) -> Vec3) {
        let joints = rig::solve(p, &self.dimensions);
        let light = ActorLight { stage, local: joints.map(|j| stage.directions * Mat3::from(j.matrix3) * p.grown.recip()) };
        // (0x8005cb18 of SLPM-86033 flattens the shadow straight down)
        if p.state != crate::rules::fight::State::Falling {
            self.shadow.place(&joints, |point| project(point.with_y(0.)));
            self.shadow.draw(out, None, true);
        }
        if self.hidden {
            return;
        }
        let open = p.hands.open();
        for s in &self.shapes {
            for ((_, at), to) in self.model.vertices[s.first..].iter_mut().zip(s.blend(open[s.part])) {
                *at = to.into();
            }
        }
        self.model.place(&joints, project);
        self.model.draw(out, Some(&light), false);
    }
}

pub struct Camera {
    pub at: Vec3,
    pub right: Vec2,
    /// How far up it looks.
    pub pitch: f32,
}
impl Camera {
    /// It looks from one point to another, never up (0x8005b430).
    fn shot(stand: &Stand) -> Self {
        let [mut at, target] = [stand.eye, stand.target].map(|p| Vec3::from_array(p.map(f32::from)));
        at.y = at.y.max(target.y);
        let way = target - at;
        let ground = Vec2::new(way.x, way.z);
        Self { at, right: ground.try_normalize().unwrap_or(Vec2::NEG_Y).perp(), pitch: way.y.atan2(ground.length()) }
    }
    /// To its right, down, and ahead: the picture is 512 wide so far away. (Its pixels are not square: 480 rows are as
    /// high as 384 columns are wide.)
    fn project(&self, p: Vec3) -> Vec3 {
        let d = p - self.at;
        let ground = Vec2::new(d.x, d.z);
        let ahead = -ground.dot(self.right.perp());
        let (sin, cos) = self.pitch.sin_cos();
        let (z, up) = (ahead * cos + d.y * sin, d.y * cos - ahead * sin);
        let k = 512. / z.max(1.);
        Vec3::new((256. + k * ground.dot(self.right)).floor(), (240. - k * up * 1.25).floor(), z)
    }
}
/// What stands around a ring is so much larger than its mesh, and the ring by another third (0x8005c030).
const SCENERY: f32 = 4.;
const RING: f32 = SCENERY * 4. / 3.;
pub struct Stage {
    pub lights: Lights,
    pub mesh: Model,
    pub sky: super::backdrop::Backdrop,
    scenery: Vec<geometry::Scenery>,
    /// Scenery is only seen behind here, seen from the camera, in units of its mesh from the middle of the ring.
    limit: f32,
    /// How far below the ring its ground is.
    pub depth: Option<i32>,
    pub id: usize,
}
impl Stage {
    pub fn load(root: &Path, id: usize) -> Result<Self> {
        let data = kumite_fs::read(&root.join(format!("raw/{id:04}.bin")))?;
        let blocks = parts(&data);
        let header = blocks.first().context("Missing arena settings")?;
        let lights = Lights::read(header)?;
        let mut g = Geometry::arena(&blocks).context("Invalid Tobal 2 arena")?;
        let scenery = std::mem::take(&mut g.scenery);
        let mut mem = Vram::default();
        let maps = texture::scan(blocks.get(3).context("Missing arena textures")?).take(64).map(|(_, tex)| tex).collect::<Vec<_>>();
        for t in &maps {
            mem.tim(t)?;
        }
        let sky = super::backdrop::Backdrop::new(header, blocks[3], &maps)?;
        let word = |at: usize| header.get(at..at + 4).and_then(|b| Some(i32::from_le_bytes(b.try_into().ok()?)));
        let depth = word(216).map(|d| -d).filter(|&d| d > 0);
        // (some have a farther one too, for when there is too much to draw)
        let limit = word(200).unwrap_or(0) as f32 / SCENERY;
        Ok(Self { id, depth, lights, mesh: Model::new(g, mem), sky, scenery, limit })
    }
    /// The arena without its sky, behind all fighters drawn since the depth was cleared.
    pub fn ground(&mut self, out: &mut Frame, cam: &Camera) {
        out.behind();
        let Model { vertices, projected, .. } = &mut self.mesh;
        for (dst, &(_, p)) in projected.iter_mut().zip(&*vertices) {
            *dst = cam.project(p * RING);
        }
        for s in &self.scenery {
            let ahead = -Vec2::new(s.center[0] as f32, s.center[2] as f32).dot(cam.right.perp());
            // (0x8001eb48)
            let seen = ahead + s.radius as f32 / 4. >= self.limit;
            for (dst, &(_, p)) in projected[s.vertices.clone()].iter_mut().zip(&vertices[s.vertices.clone()]) {
                *dst = if seen { cam.project(p * SCENERY) } else { Vec3::ZERO };
            }
        }
        self.mesh.draw(out, None, false);
    }
}
/// What stands still behind a menu, kept as the picture of the last size.
pub(super) struct MenuStage {
    pub stage: Stage,
    title: bool,
    kept: (usize, Vec<Pixel>),
}
impl MenuStage {
    pub fn load(root: &Path, id: usize) -> Result<Self> {
        Ok(Self { stage: Stage::load(root, id)?, title: id == 635, kept: (0, Vec::new()) })
    }
    pub fn draw(&mut self, out: &mut Frame) {
        if self.kept.0 != out.width() {
            // (that of the title is where a fight begins; that of the selection was measured)
            let at = if self.title { Eye::default().at() } else { Vec3::new(0., 1067., 5803.) };
            out.clear_depth();
            self.stage.sky.draw(out, 0., 0.);
            self.stage.ground(out, &Camera { at, right: Vec2::X, pitch: 0. });
            self.kept = (out.width(), out.pixels.clone());
        }
        out.pixels.copy_from_slice(&self.kept.1);
    }
}

pub(super) struct MatchScene {
    room: Option<rooms::Room>,
    frame: Frame,
    pub stage: Stage,
    hud: Vram,
    fonts: Fonts,
    said: super::hud::Captions,
    /// What Oliems throws.
    blade: Model,
    party: Vec<(usize, Body)>,
    bodies: [Body; 2],
    /// The winner's, with more faces.
    star: Option<Body>,
    picks: [Pick; 2],
}
impl MatchScene {
    pub fn load(root: &Path) -> Result<Self> {
        let mut hud = Vram::default();
        for id in [1089, 1093, 1100] {
            let bytes = kumite_fs::read(&root.join(format!("raw/{id}.bin"))).context("Reconvert Tobal 2 for the match graphics")?;
            hud.hud(id, &bytes)?;
        }
        Ok(Self {
            room: None,
            frame: Frame::new(),
            stage: Stage::load(root, 632)?,
            hud,
            fonts: Fonts::read(&kumite_fs::read(&root.join(font::FILE))?, &kumite_fs::read(&root.join(format!("raw/{}.bin", font::RECORD)))?)?,
            said: Default::default(),
            blade: Model::blade(root)?,
            picks: DEFAULT_MATCH,
            party: Vec::new(),
            star: None,
            bodies: [Body::load(root, crate::rules::fight::STARTERS[0].models[0])?, Body::load(root, crate::rules::fight::STARTERS[1].models[0])?],
        })
    }
    /// The words over the next picture.
    pub fn say(&mut self, said: super::hud::Captions) {
        self.said = said;
    }
    /// Every picture from now on is so wide.
    /// What was drawn last.
    pub fn picture(&self) -> &[Pixel] {
        &self.frame.pixels
    }
    pub fn resize(&mut self, width: usize) {
        self.frame.resize(width);
    }
    pub fn show(&mut self, art: &mut super::art::Art, show: &crate::show::Show) -> &[Pixel] {
        show.draw(&mut self.frame, |out| art.title_stage(out));
        &self.frame.pixels
    }
    pub fn menu(&mut self, art: &mut super::art::Art, menu: &super::menu::Menu, fight: &Fight, tick: u32) -> &[Pixel] {
        if menu.screen == super::menu::Screen::Explore {
            self.exploration(menu, fight, tick);
            self.said.rest(&mut self.frame, &self.hud, &self.fonts);
            return &self.frame.pixels;
        }
        art.draw(&mut self.frame, &self.hud, menu, tick);
        if menu.screen == super::menu::Screen::Select {
            let camera = Camera { at: Vec3::new(0., HEIGHT, 4953.), right: Vec2::X, pitch: 0. };
            self.frame.clear_depth();
            for (i, body) in self.bodies.iter_mut().enumerate() {
                if menu.locked[i] {
                    body.draw(&mut self.frame, &camera, &fight.players[i], &self.stage.lights);
                }
            }
        }
        &self.frame.pixels
    }
    pub fn environment(&mut self, root: &Path, id: usize) -> Result<()> {
        let id = if kumite_fs::exists(&root.join(format!("raw/{id:04}.bin"))) { id } else { 632 };
        if self.stage.id != id {
            self.stage = Stage::load(root, id)?;
        }
        Ok(())
    }
    /// A finer mesh for the one who will be alone.
    /// If it has won, `pose` is how it stands there.
    pub fn star(&mut self, root: &Path, p: &Fighter, pose: Option<usize>) -> Result<()> {
        self.star = None;
        if let Some(id) = crate::ending::finer(root, p.model) {
            let mut body = Body::load(root, id)?;
            if let Some(record) = pose.and_then(|pose| face::record(p.pick.slot, p.pick.alternate.into(), pose)) {
                body.talks(root, id, record)?;
            }
            self.star = Some(body);
        }
        Ok(())
    }
    pub fn select(&mut self, root: &Path, fight: &Fight) -> Result<()> {
        self.star = None;
        let picks = fight.players.each_ref().map(|p| p.pick);
        for (i, pick) in picks.into_iter().enumerate() {
            if self.picks[i] != pick {
                self.bodies[i] = Body::load(root, fight.players[i].model)?;
                self.picks[i] = pick;
            }
        }
        Ok(())
    }
    pub fn render(&mut self, f: &Fight, cue: Cue) -> &[Pixel] {
        let out = &mut self.frame;
        let mut cam = cue.stand.as_ref().map_or_else(|| Camera { at: f.eye.at(), right: f.eye.right(), pitch: f.eye.pitch() }, Camera::shot);
        let [down, aside] = f.jolt.turn();
        (cam.pitch, cam.right) = (cam.pitch - down, Vec2::from_angle(aside).rotate(cam.right));
        self.stage.sky.draw(out, cam.right.to_angle(), cam.pitch);
        self.actors(f, cue, cam)
    }
    fn actors(&mut self, f: &Fight, cue: Cue, cam: Camera) -> &[Pixel] {
        let out = &mut self.frame;
        out.clear_depth();
        if let View::Alone(who) = cue.view {
            let body = self.star.as_mut().unwrap_or(&mut self.bodies[who]);
            if let Some(head) = &body.talk {
                head.go(&mut body.model, cue.tick);
            }
            body.draw(out, &cam, &f.players[who], &self.stage.lights);
        } else {
            for (body, p) in self.bodies.iter_mut().zip(&f.players) {
                body.draw(out, &cam, p, &self.stage.lights);
            }
        }
        self.stage.ground(out, &cam);
        if cue.view != View::Fight {
            self.said.after(out, &self.hud, &self.fonts, f, cue);
            return &out.pixels;
        }
        self.blade.blades(out, &self.stage.lights, &f.missiles, |p| cam.project(p));
        for spell in f.missiles.seen() {
            super::hud::spell(out, &self.hud, 1., spell, |p| cam.project(p));
        }
        super::hud::bursts(out, &self.hud, &f.bursts, 1., |p| cam.project(p));
        if !f.training {
            super::hud::draw(out, &self.hud, &self.fonts, &self.said, f, cue.word);
        }
        &out.pixels
    }
}

#[cfg(test)]
mod tests {
    use super::super::raster::{H, W};
    use super::*;
    use crate::opening::Word;

    #[test]
    #[ignore = "needs OK_TOBAL2_EXPORT"]
    fn everybody_has_a_shadow_of_its_own() -> Result<()> {
        let root = std::path::PathBuf::from(std::env::var_os("OK_TOBAL2_EXPORT").context("set OK_TOBAL2_EXPORT")?);
        let fighters = crate::rules::fight::catalog(&root)?;
        assert!(!fighters.is_empty());
        for model in fighters.iter().flat_map(|f| f.models) {
            let body = Body::load(&root, model).with_context(|| format!("model {model}"))?;
            assert!(!body.shadow.faces.is_empty(), "model {model}");
            assert!(body.shadow.vertices.len() < body.model.vertices.len(), "model {model}");
        }
        Ok(())
    }

    #[test]
    #[ignore = "needs OK_TOBAL2_EXPORT"]
    fn each_demo_stage_has_its_own_backdrop() -> Result<()> {
        let path = std::env::var_os("OK_TOBAL2_EXPORT").context("set OK_TOBAL2_EXPORT")?;
        let root = Path::new(&path);
        let mut scene = MatchScene::load(root)?;
        let fight = Fight::load(root)?;
        let mut frames = std::collections::HashSet::new();
        for id in crate::rules::quest::STAGES {
            scene.environment(root, id)?;
            let pixels = scene.render(&fight, Cue::default());
            assert!(frames.insert(pixels[..W * 150].to_vec()), "repeated sky on stage {id}");
        }
        Ok(())
    }

    #[test]
    #[ignore = "needs OK_TOBAL2_EXPORT"]
    fn quest_status_draws_each_starter_and_keeps_time_without_spending_food() -> Result<()> {
        use crate::rules::fight::{catalog, STARTERS};
        use crate::{
            art::Art,
            menu::{
                adventure::{Adventure, Panel},
                Menu,
            },
        };
        use kumite_sdk::Key;
        let path = std::env::var_os("OK_TOBAL2_EXPORT").context("set OK_TOBAL2_EXPORT")?;
        let root = Path::new(&path);
        let mut art = Art::load(root)?;
        let mut scene = MatchScene::load(root)?;
        let mut portraits = std::collections::HashSet::new();
        for slot in 0..STARTERS.len() {
            let mut m = Menu::new(false);
            m.roster = catalog(root)?;
            m.adventure = Adventure::open(root);
            for key in [Key::Down, Key::Down, Key::Start, Key::Start] {
                m.input(0, key);
            }
            for _ in 0..slot {
                m.input(0, Key::Right);
            }
            for key in [Key::Start, Key::Back, Key::Start] {
                m.input(0, key);
            }
            assert_eq!(m.picks[0].slot, slot);
            assert_eq!(m.adventure.panel, Panel::Status);
            for _ in 0..360 {
                m.field_tick(Default::default());
            }
            let pack = &m.progress.quest.as_ref().unwrap().pack;
            assert_eq!((pack.elapsed_seconds(), pack.time, pack.stamina), (6, 0, 400));
            let f = Fight::matchup(root, m.picks)?;
            scene.select(root, &f)?;
            scene.field(root, &m)?;
            let pixels = scene.menu(&mut art, &m, &f, 360);
            let portrait: Vec<_> = (362..448).flat_map(|y| &pixels[y * W + 132..y * W + 201]).copied().collect();
            assert!(portrait.iter().filter(|px| px[0] > 40).count() > 10, "missing figure for starter {slot}");
            assert!(portraits.insert(portrait), "repeated figure for starter {slot}");
        }
        Ok(())
    }

    #[test]
    #[ignore = "needs OK_TOBAL2_EXPORT"]
    fn menu_pages_and_all_twenty_battle_models() -> Result<()> {
        use crate::rules::fight::STARTERS;
        use crate::{
            art::Art,
            menu::{Action, Menu},
        };
        use kumite_sdk::Key;
        let path = std::env::var_os("OK_TOBAL2_EXPORT").context("set OK_TOBAL2_EXPORT")?;
        let root = Path::new(&path);
        let mut art = Art::load(root)?;
        let mut scene = MatchScene::load(root)?;
        let f = Fight::load(root)?;
        let mut menu = Menu::new(false);
        let title = scene.menu(&mut art, &menu, &f, 0).to_vec();
        // Portraits and the right half of the logo occupy overlapping VRAM.
        // A return to the title must still show the red edge of the 2.
        let red = title[50 * W..260 * W].as_chunks::<W>().0.iter().flat_map(|row| &row[280..420]).filter(|p| p[0] > 100 && p[1] < 30 && p[2] < 30).count();
        assert!(red > 1000);
        menu.input(0, Key::Down);
        menu.input(0, Key::Start);
        let vs = scene.menu(&mut art, &menu, &f, 0).to_vec();
        for x in [50, 360] {
            assert!(vs[395 * W + x][1] > 180);
        }
        assert_eq!(menu.input(0, Key::Start), Action::Preview);
        let preview = scene.menu(&mut art, &menu, &f, 0);
        for y in 100..170 {
            assert_eq!(&vs[y * W + 256..(y + 1) * W], &preview[y * W + 256..(y + 1) * W]);
        }
        assert_ne!(vs, preview);
        menu.input(0, Key::Back);
        menu.input(0, Key::Back);
        assert_eq!(menu.screen, crate::menu::Screen::Title);
        assert!(title[..296 * W] == scene.menu(&mut art, &menu, &f, 0)[..296 * W]);
        for slot in 0..STARTERS.len() {
            let picks = [Pick::first(slot), Pick { slot, alternate: true }];
            let fight = Fight::matchup(root, picks)?;
            scene.select(root, &fight)?;
            let frame = scene.render(&fight, Cue::default()).to_vec();
            let reverse = [picks[1], picks[0]];
            let swapped = Fight::matchup(root, reverse)?;
            scene.select(root, &swapped)?;
            let other = scene.render(&swapped, Cue::default());
            for x in [32, 288] {
                assert!((110..440).any(|y| frame[y * W + x..y * W + x + 192] != other[y * W + x..y * W + x + 192]), "slot {slot}");
            }
        }
        Ok(())
    }

    #[test]
    fn opening_projection_and_tracking_share_a_frame_of_reference() {
        let camera = Camera { at: Eye::default().at(), right: Vec2::X, pitch: 0. };
        assert_eq!(camera.project(Vec3::ZERO), Vec3::new(256., 447., 4096.));
        let left = camera.project(Vec3::NEG_X * 1024.);
        let right = camera.project(Vec3::X * 1024.);
        assert_eq!([left.x, right.x], [128., 384.]);
        let moved = Camera { at: Vec3::new(342. - 4096., HEIGHT, -701.), right: Vec2::Y, pitch: 0. };
        assert_eq!(moved.project(Vec3::new(342., 0., -701. - 1024.)), left);
    }

    #[test]
    #[ignore = "needs OK_TOBAL2_EXPORT"]
    fn disc_match_draws_both_bars_and_changes_on_contact() -> Result<()> {
        let path = std::env::var_os("OK_TOBAL2_EXPORT").context("set OK_TOBAL2_EXPORT")?;
        let root = Path::new(&path);
        let mut f = Fight::load(root)?;
        let mut scene = MatchScene::load(root)?;
        let initial = scene.render(&f, Cue::default()).to_vec();
        assert_eq!(initial.len(), W * H);
        for x in [26, 215, 296, 485] {
            assert!(initial[59 * W + x][1] > 200);
        }
        assert_ne!(&scene.render(&f, Cue { word: Word::Ready, ..Cue::default() })[216 * W..256 * W], &initial[216 * W..256 * W]);
        assert_eq!(scene.render(&f, Cue::default()), initial);
        for _ in 0..240 {
            let pads = [0, 1].map(|i| f.cpu(i, crate::rules::fight::mind::Foe::usual(1)));
            f.step(pads);
            if !f.bursts.is_empty() {
                break;
            }
        }
        assert!(!f.bursts.is_empty());
        assert_ne!(&scene.render(&f, Cue::default())[160 * W..400 * W], &initial[160 * W..400 * W]);
        Ok(())
    }
}
#[cfg(test)]
mod depth_tests {
    use super::*;
    #[test]
    #[ignore = "needs OK_TOBAL2_EXPORT"]
    fn stages_have_grounds_of_their_own() -> Result<()> {
        let root = std::path::PathBuf::from(std::env::var_os("OK_TOBAL2_EXPORT").context("set OK_TOBAL2_EXPORT")?);
        for (id, depth) in [(632, 10240), (634, 2355), (643, 1024)] {
            assert_eq!(Stage::load(&root, id)?.depth, Some(depth), "{id}");
        }
        Ok(())
    }
    #[test]
    #[ignore = "requires OK_TOBAL2_EXPORT with the faces of a pak"]
    fn winners_move_their_faces() -> Result<()> {
        let root = std::path::PathBuf::from(std::env::var_os("OK_TOBAL2_EXPORT").context("disc")?);
        for (slot, pose) in (0..10).flat_map(|slot| (0..4).map(move |pose| (slot, pose))) {
            for alternate in [false, true] {
                let model = crate::rules::fight::STARTERS[slot].models[usize::from(alternate)];
                let id = crate::ending::finer(&root, model).context("no finer mesh")?;
                let mut body = Body::load(&root, id)?;
                let still: Vec<_> = body.model.vertices.iter().map(|v| v.1).collect();
                body.talks(&root, id, face::record(slot, alternate.into(), pose).context("no face")?)?;
                let head = body.talk.as_ref().with_context(|| format!("{slot} {pose} has no face"))?;
                assert!(head.lit.len() > 90);
                let mut moved = 0;
                for tick in (0..face::TICKS * head.film.len() + 100).step_by(face::TICKS) {
                    head.go(&mut body.model, tick);
                    let far = |(i, v): (usize, &(usize, Vec3))| (i, v.1.distance(still[i]));
                    let far: Vec<_> = body.model.vertices.iter().enumerate().map(far).filter(|(_, d)| *d > 2.).collect();
                    assert!(far.iter().all(|(i, d)| head.part.points.contains(i) && *d < 150.), "{slot} {pose} {tick}");
                    moved = moved.max(far.len());
                }
                assert!(moved > 20, "{slot} {pose}: {moved}");
            }
        }
        // Creatures say nothing.
        assert_eq!(face::record(20, 0, 0), None);
        Ok(())
    }
}
