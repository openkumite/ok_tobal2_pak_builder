//! Native Quest tile rendering in local motion coordinates.
use super::super::raster::{H, W};
use super::*;
use crate::rules::fight::missile::{self, Missiles};
use crate::rules::quest::{field as quest_field, ground as quest_ground, walker};
use ok_tobal2_converter::{
    items,
    quest::{self, Scene, TILE},
};
use std::sync::Arc;

/// Which way the inside of a tile is from each of its walls.
const INSIDE: [Vec2; 4] = [Vec2::Y, Vec2::X, Vec2::NEG_Y, Vec2::NEG_X];
/// Walls across the view that are nearer than this are not shown (0x8008b694).
const NEAR: f32 = 1970.;

/// A floor or a wall of a tile.
struct Piece {
    /// By level of detail, the coarsest first.
    meshes: [usize; 3],
    turn: u8,
    base: Vec2,
    rise: f32,
    /// Walls show only from the inside of their tile, which is on this side of them.
    inside: Option<Vec2>,
}
pub(super) struct Room {
    id: usize,
    cells: Vec<u8>,
    pieces: Vec<Piece>,
    meshes: Vec<Model>,
    /// Which mesh is a gate.
    gate: Option<usize>,
    /// And which are a swinging door, near and far.
    door: Option<[usize; 2]>,
    /// The things of Quest by their kind.
    things: Vec<Model>,
}
impl Room {
    pub(super) fn load(root: &Path, field: &quest_field::Field) -> Result<Self> {
        let id = field.room;
        let [texture, geometry, map] = quest::records(id).context("Unknown Quest room")?;
        let read = |n| kumite_fs::read(&root.join(format!("raw/{n:04}.bin")));
        let b = read(texture)?;
        let mut mem = Vram::default();
        let pixels = *parts(&b).get(3).context("Missing Quest textures")?;
        if pixels.get(..4) != Some(&[0; 4]) {
            mem.upload(pixels)?;
        }
        let mem = Arc::new(mem);
        let bytes = read(geometry)?;
        let mut meshes = Vec::new();
        let mut lists = [0..0, 0..0];
        for (layer, list) in lists.iter_mut().enumerate() {
            let start = meshes.len();
            meshes.extend(quest::tile_meshes(&bytes, layer)?.into_iter().map(|g| Model::new(g, mem.clone())));
            *list = start..meshes.len();
        }
        let bytes = read(map)?;
        let scene = Scene::read(&bytes)?;
        let layout = quest::Floor { width: field.width, height: 0, entry: [0; 2], cells: &field.cells, events: &[] };
        let find = |layer: usize, id| -> Result<[usize; 3]> {
            let mut found = [0; 3];
            for (detail, slot) in found.iter_mut().enumerate() {
                *slot = scene.resolve(layer, id, detail).and_then(|i| lists[layer].clone().nth(i)).context("Missing Quest tile")?;
            }
            Ok(found)
        };
        let mut pieces = Vec::new();
        for tile in layout.tiles() {
            let base = Vec2::new(tile.x as f32, tile.y as f32) * TILE as f32;
            let rise = tile.rise as f32;
            pieces.push(Piece { meshes: find(0, tile.floor)?, turn: tile.turn, base, rise, inside: None });
            for (turn, (id, side)) in tile.walls.into_iter().zip(INSIDE).enumerate() {
                if id != 0 {
                    pieces.push(Piece { meshes: find(1, id)?, turn: turn as u8, base, rise, inside: Some(side) });
                }
            }
        }
        let gate = quest_ground::gate(&scene).and_then(|i| lists[1].clone().nth(i));
        let path = root.join(items::FILE);
        let things = if kumite_fs::exists(&path) { items::read(&kumite_fs::read(&path)?)? } else { Vec::new() };
        let things = things.iter().map(|m| Model::thing(m, mem.clone())).collect();
        let door = scene.door().map(|d| d.map(|i| lists[0].start + i)).filter(|d| d.iter().all(|i| lists[0].contains(i)));
        Ok(Self { id, cells: field.cells.clone(), pieces, meshes, gate, door, things })
    }
    /// Draws the gems of the hero in their slots (0x800a5868).
    fn worn(&mut self, out: &mut Frame, bag: &Pack, stage: &Lights, tick: u32) {
        for (i, gem) in bag.gems.iter().enumerate() {
            if let Some(mesh) = gem.and_then(|g| self.things.get_mut(bag.kind(g))) {
                mesh.show(out, stage, [387 + 27 * i, 350], 12288., tick);
            }
        }
    }
    /// Draws what lies on the floor.
    fn litter(&mut self, out: &mut Frame, q: &Quest, field: &quest_field::Field, stage: &Lights, view: &View) {
        for &(item, at) in q.litter.iter().filter(|l| field.gates().shows(walker::tile(l.1))) {
            let at = raised(at, field.height(at) as f32 + missile::REST);
            if view.project(at).z > 0.
                && let Some(mesh) = self.things.get_mut(q.pack.kind(item))
            {
                mesh.lay(out, stage, |p| view.over(at + p));
            }
        }
    }
    /// Draws what flies and lies in a fight, and what the fighters are about to throw.
    fn missiles<'a>(&mut self, out: &mut Frame, hud: &Vram, all: &Missiles, players: impl Iterator<Item = &'a Fighter>, stage: &Lights, project: impl Fn(Vec3) -> Vec3) {
        for p in all.seen().filter(|p| p.thing.is_none()) {
            hud::spell(out, hud, 1., p, &project);
        }
        let thrown = all.all().filter_map(|p| Some((p.pos, p.thing?)));
        for (at, thing) in thrown.chain(players.filter_map(Fighter::carried)) {
            if let Some(mesh) = self.things.get_mut(usize::from(thing.kind)) {
                mesh.lay(out, stage, |p| project(at + p));
            }
        }
    }
    pub(super) fn draw(&mut self, out: &mut Frame, cam: &View, field: &quest_field::Field) {
        let gates = field.gates();
        out.fill(0, H, [0; 3]);
        out.clear_depth();
        for piece in &self.pieces {
            let base = piece.base;
            if !gates.shows(walker::tile(base.to_array().map(|v| v as i32))) {
                continue;
            }
            if (base - cam.center).length_squared() > cam.reach.powi(2) {
                continue;
            }
            if piece.inside.is_some_and(|side| !cam.shows(base, side)) {
                continue;
            }
            // (the levels of detail are by the depth in tiles, 0x800d4940)
            let depth = cam.project(world(base)).z / TILE as f32;
            let detail = if depth < 2. { 2 } else { usize::from(depth < 4.) };
            place(&mut self.meshes[piece.meshes[detail]], out, cam, base, piece.turn, Vec3::Y * piece.rise);
        }
        if let Some(door) = self.door {
            for swing in &field.swings {
                let base = raised(swing.at, swing.height as f32);
                let mesh = &mut self.meshes[door[usize::from(cam.project(base).z > 4. * TILE as f32)]];
                let (sin, cos) = (swing.angle() as f32 * std::f32::consts::TAU / 4096.).sin_cos();
                for (dst, &(_, p)) in mesh.projected.iter_mut().zip(&mesh.vertices) {
                    *dst = cam.project(base + Vec3::new(p.x * cos - p.z * sin, p.y, p.x * sin + p.z * cos));
                }
                mesh.draw(out, None, false);
            }
        }
        if let Some(mesh) = self.gate {
            for &quest_ground::Gate { tile, side: turn, height, .. } in gates.all.iter().filter(|g| g.height < quest_ground::Gate::UP) {
                let base = coords(tile) * TILE as f32;
                let far = (base - cam.center).length_squared() > cam.reach.powi(2);
                if far || !gates.shows(tile) || !cam.shows(base, INSIDE[usize::from(turn)]) {
                    continue;
                }
                // (0x800906f4)
                let by = Vec3::new(0., height as f32, -TILE as f32 / 2.);
                place(&mut self.meshes[mesh], out, cam, base, turn, by);
            }
        }
    }
}
/// Draws a mesh of a tile, moved before it is turned.
fn place(mesh: &mut Model, out: &mut Frame, cam: &View, base: Vec2, turn: u8, by: Vec3) {
    for (dst, &(_, p)) in mesh.projected.iter_mut().zip(&mesh.vertices) {
        let p = p + by;
        let [x, z] = match turn {
            0 => [p.x, p.z],
            1 => [p.z, -p.x],
            2 => [-p.x, -p.z],
            _ => [-p.z, p.x],
        };
        *dst = cam.project(Vec3::new(x + base.x, p.y, z + base.y));
    }
    mesh.draw(out, None, false);
}
pub(super) struct View {
    pub center: Vec2,
    pub right: Vec2,
    pub distance: f32,
    pub pitch: f32,
    pub lift: f32,
    /// How far from its center there are tiles.
    pub reach: f32,
}
impl View {
    /// From behind the hero.
    fn trailing(eye: &Eye) -> Self {
        let back = -eye::facing(eye.yaw);
        let pitch = eye.stand.down as f32 * std::f32::consts::TAU / eye::ROUND as f32;
        let distance = eye.stand.behind as f32 / pitch.cos();
        let at = Vec2::new(eye.at.x, eye.at.z);
        Self { center: at - back * eye.stand.behind as f32, right: -back.perp(), distance, pitch, lift: eye.at.y - distance * pitch.sin(), reach: if pitch > 0. { 21000. } else { 14000. } }
    }
    /// Looking from the same point so far down and aside.
    fn jolted(self, [down, aside]: [f32; 2]) -> Self {
        let (eye, height) = (self.eye(), self.lift + self.distance * self.pitch.sin());
        let (pitch, right) = (self.pitch + down, Vec2::from_angle(aside).rotate(self.right));
        Self { center: eye - right.perp() * self.distance * pitch.cos(), lift: height - self.distance * pitch.sin(), pitch, right, ..self }
    }
    /// Where the camera is above the ground.
    fn eye(&self) -> Vec2 {
        self.center + self.right.perp() * self.distance * self.pitch.cos()
    }
    /// Whether it sees a wall of the tile at a point: from the inside, and not right before it. (The original leaves out
    /// those along the view too, but its picture is not so wide.)
    fn shows(&self, tile: Vec2, inside: Vec2) -> bool {
        let across = self.right.perp_dot(inside).abs() > 0.5;
        let wall = tile - inside * TILE as f32 / 2.;
        (self.eye() - wall).dot(inside) > 0. && !(across && self.project(world(wall)).z < NEAR)
    }
    /// For what stands in a room, so that a floor does not cut the feet and the shadow on it.
    fn over(&self, p: Vec3) -> Vec3 {
        let p = self.project(p);
        if p.z > 0. {
            p.with_z((p.z - 200.).max(1.))
        } else {
            p
        }
    }
    pub fn project(&self, p: Vec3) -> Vec3 {
        let d = Vec2::new(p.x, p.z) - self.center;
        let dz = d.dot(self.right.perp());
        let (s, c) = self.pitch.sin_cos();
        let y = p.y - self.lift;
        let depth = self.distance - c * dz - s * y;
        let k = 512. / depth.max(1.);
        Vec3::new(256. + d.dot(self.right) * k, 240. + (s * dz - c * y) * 1.25 * k, depth)
    }
}

use super::super::{
    art::{small, text, Ink},
    hud,
    menu::{adventure::Panel, Menu, Mode},
};
use crate::rules::quest::{
    board::{Board, TALL},
    eye::{self, Eye},
    field::{Place, Plot, Side},
    items::{Pack, Status, ACROSS, BAG, STATS},
    world::RELIC,
    Quest, DUNGEONS,
};
const GOLD: [u8; 3] = [255, 200, 35];
const WHITE: [u8; 3] = [232, 240, 255];
const BLUE: [u8; 3] = [126, 211, 255];
fn coords(p: [i32; 2]) -> Vec2 {
    Vec2::from_array(p.map(|v| v as f32))
}
fn world(p: Vec2) -> Vec3 {
    Vec3::new(p.x, 0., p.y)
}
fn raised(p: [i32; 2], height: f32) -> Vec3 {
    Vec3::Y * height + world(coords(p))
}
impl MatchScene {
    pub(crate) fn field(&mut self, root: &Path, m: &Menu) -> Result<()> {
        if m.mode != Mode::Quest {
            self.room = None;
            return Ok(());
        }
        if let Some(layout) = &m.adventure.field
            && self.room.as_ref().is_none_or(|r| r.id != layout.room || r.cells != layout.cells)
        {
            self.room = Some(Room::load(root, layout)?);
        }
        Ok(())
    }
    pub(crate) fn battle(&mut self, f: &Fight, m: &Menu, cue: Cue) -> &[Pixel] {
        if m.mode != Mode::Quest || self.room.is_none() {
            return self.render(f, cue);
        }

        let ground = m.adventure.field.as_ref().map_or(0, |l| l.height(m.adventure.anchor)) as f32;
        let offset = raised(m.adventure.anchor, ground);
        let view = View::trailing(&m.adventure.eye).jolted(f.jolt.turn());
        let out = &mut self.frame;
        if let (Some(room), Some(field)) = (&mut self.room, &m.adventure.field) {
            room.draw(out, &view, field);
            hud::lights(out, &self.hud, &field.lights, f.ticks, |at, v| if field.gates().shows(walker::tile(at)) { view.project(raised(at, 0.) + v) } else { Vec3::ZERO });
        }
        let project = |p| view.over(p + offset);
        self.bodies[1].hidden = f.rival.as_ref().is_some_and(|r| r.status().hidden > 0);
        self.bodies[0].hidden = f.quest.as_ref().is_some_and(|p| p.status.hidden > 0);
        for (body, p) in self.bodies.iter_mut().zip(&f.players) {
            body.draw_pose(out, p, &self.stage.lights, project);
        }
        if let Some(room) = &mut self.room {
            if let (Some(q), Some(field)) = (&m.progress.quest, &m.adventure.field) {
                room.litter(out, q, field, &self.stage.lights, &view);
            }
            room.missiles(out, &self.hud, &f.missiles, f.players.iter(), &self.stage.lights, project);
        }
        hud::bursts(out, &self.hud, &f.bursts, 1., project);
        hud::draw(out, &self.hud, &self.fonts, &self.said, f, cue.word);
        if f.capture_hp.is_some() {
            line(out, 256 - 17 * 8 / 2, 300, "CAPTURED", GOLD);
        }
        if let Some(q) = m.progress.quest.as_ref().filter(|_| f.ended == 0) {
            let bag = f.quest.as_ref().unwrap_or(&q.pack);
            let open = m.adventure.panel != Panel::Walk;
            if let (true, Some(room)) = (open, &mut self.room) {
                // (the hero stands in it as he does in the fight)
                sheet(out, room, &mut self.bodies[0], &f.players[0], &self.stage.lights, &m.adventure, bag, f.ticks);
            }
            if let Some((name, n, _)) = bag.ready().filter(|_| !open) {
                let many = if n > 1 { format!(" x{n}") } else { String::new() };
                line(out, 28, 440, &format!("Guard+High {name}{many}"), WHITE);
            }
            effects(out, 26, 94, &bag.status, f.ticks);
            let hp = format!("HP {}", f.players[1].hp);
            line(out, 486 - 17 * hp.len(), 94, &hp, WHITE);
        }
        said(out, &m.adventure.board);
        &out.pixels
    }
    pub(crate) fn exploration(&mut self, m: &Menu, f: &Fight, tick: u32) {
        let out = &mut self.frame;
        let Some(q) = &m.progress.quest else { return };
        let a = &m.adventure;
        if q.finished() {
            out.fill(0, H, [0; 3]);
            text(out, 136, 210, "QUEST CLEARED", GOLD);
            text(out, 210, 266, "START", WHITE);
            return;
        }
        let (Some(field), Some(room)) = (&a.field, &mut self.room) else { return };
        let view = match q.place {
            Place::Palace => View { center: coords(q.pos), right: Vec2::NEG_Y, distance: 6150., pitch: 0.42, lift: q.height as f32 + 2530., reach: 14000. },
            _ => View::trailing(&a.eye),
        };
        room.draw(out, &view, field);
        hud::lights(out, &self.hud, &field.lights, tick, |at, v| view.project(raised(at, 0.) + v));
        let bodies = &mut self.bodies;
        for (i, s) in field.sites.iter().enumerate() {
            if !field.open(q, i) {
                continue;
            }
            if let Some(walker) = &s.walker {
                let height = field.height(s.at) as f32;
                hud::flame(out, &self.hud, walker, tick, i, |at, v| view.over(raised(at, height) + v));
            }
        }
        room.litter(out, q, field, &self.stage.lights, &view);
        if let (Some((at, high, turn)), Some(mesh)) = (a.relic(), room.things.get_mut(RELIC)) {
            let turn = glam::Quat::from_rotation_y(turn as f32 * std::f32::consts::TAU / 4096.);
            mesh.lay(out, &self.stage.lights, |p| view.over(raised(at, high as f32) + turn * p));
        }
        let player = &f.players[0];
        bodies[0].hidden = q.pack.status.hidden > 0;
        bodies[0].draw_pose(out, player, &self.stage.lights, |p| {
            let local = p - world(player.pos);
            let oriented = if q.place == Place::Palace { Vec3::new(local.z, local.y, -local.x) } else { local };
            view.over(oriented + raised(q.pos, (q.height + q.drop) as f32))
        });
        let over = |at| view.over(at + raised(q.pos, (q.height + q.drop) as f32));
        self.blade.blades(out, &self.stage.lights, &f.missiles, over);
        for p in f.missiles.seen().filter(|p| p.thing.is_none()) {
            hud::spell(out, &self.hud, 1., p, over);
        }
        let held = player.carried().map(|(at, thing)| (at - world(player.pos) + raised(q.pos, (q.height + q.drop) as f32), thing));
        let thrown = a.air.iter().filter_map(|p| Some((p.pos + Vec3::Y * field.height(p.lies()?.1) as f32, p.thing?)));
        for (at, thing) in thrown.chain(held) {
            if let Some(mesh) = room.things.get_mut(usize::from(thing.kind)) {
                mesh.lay(out, &self.stage.lights, |p| view.over(at + p));
            }
        }
        if let Some(v) = field.villager.filter(|v| v.slot == f.players[1].pick.slot) {
            let at = raised(v.at, field.height(v.at) as f32);
            let villager = &f.players[1];
            bodies[1].draw_pose(out, villager, &self.stage.lights, |p| {
                let local = p - world(villager.pos);
                view.over(at + local)
            });
        }
        if q.place == Place::Palace {
            dialogue(out, a.lines.get(a.line).map(String::as_str), tick);
            return;
        }
        let bag = &q.pack;
        hud::name(out, &self.hud, &player.name, 16, 42, false, [255, 116, 17]);
        effects(out, 120, 44, &bag.status, tick);
        let chart = field.chart();
        // The line of text leaves the corner of the map free.
        let bar = |out: &mut Frame, s: &str| if chart.is_some() { bar_in(out, 306, s) } else { bar(out, s) };
        if let Some(plots) = &chart {
            map(out, &self.hud, plots, field.width, [352, 336], &[(q, None)], tick);
        }
        out.rect([10, 65, 196, 17], [165, 170, 186]);
        out.rect([12, 67, 192, 13], [23, 16, 23]);
        out.rect([14, 69, 188, 9], [140, 12, 24]);
        let w = 188 * usize::from(q.hp) / usize::from(bag.max_hp);
        out.rect([14, 69, w, 9], if bag.status.poison > 0 && tick % 30 < 14 { [245, 46, 46] } else { [20, 228, 40] });
        out.rect([14, 70, w, 2], [151, 255, 166]);
        text(out, 220, 66, &format!("{}/{}", q.hp, bag.max_hp), [79, 248, 36]);
        out.rect([12, 87, 98, 6], [130, 15, 18]);
        out.rect([12, 87, 98 * usize::from(bag.stamina) / usize::from(bag.max_stamina), 6], GOLD);
        if q.place == Place::Dungeon {
            text(out, 17, 110, &format!("{} B{}", DUNGEONS[q.dungeon], q.floor + 1), WHITE);
        }
        match a.panel {
            Panel::Walk => {
                let owes = bag.owes();
                if owes > 0 {
                    // (0x80058d60)
                    let sum = format!("{owes} Mol");
                    text(out, 494 - 17 * sum.len(), 384, &sum, GOLD);
                }
                if a.board.shown().is_some() || a.relic().is_some() {
                } else if let Some((_, item)) = q.at_feet() {
                    bar(out, &format!("TAKE {}", bag.name(item)));
                } else if let Some((_, event)) = field.near(q) {
                    bar(out, event.label());
                }
            }
            Panel::Talk => dialogue(out, a.lines.get(a.line).map(String::as_str), tick),
            Panel::Rest => bar(out, "RESTING"),
            Panel::Over => hud::game_over(out, &self.hud, &self.fonts),
            Panel::Ask(_) | Panel::Deal(_) => ask(out, a.lines.first().map_or("", String::as_str), a.row),
            _ => sheet(out, room, &mut bodies[0], player, &self.stage.lights, a, bag, tick),
        }
        said(out, &a.board);
    }
}
/// The pages of the hero and the bag.
#[allow(clippy::too_many_arguments)]
fn sheet(out: &mut Frame, room: &mut Room, body: &mut Body, player: &Fighter, stage: &Lights, a: &crate::menu::adventure::Adventure, bag: &Pack, tick: u32) {
    match a.panel {
        Panel::Status => {
            status(out, bag, a.row);
            figure(out, body, player, stage);
            room.worn(out, bag, stage, tick);
        }
        state => {
            let gems = state == Panel::Equip;
            let item = if gems { bag.gems[a.row] } else { bag.at(a.row) };
            // (the second page is reached from the lower row, 0x800a4c40)
            let first = a.row - a.row % BAG;
            plate(out, bag, item.map(|i| bag.note(i)).as_deref().unwrap_or_default());
            // Its places pulse: the chosen one is grey, up to white at the bottom (0x800a49b8, 0x800a59c4).
            let wave = (tick * 8) as u8 ^ if tick % 64 < 32 { 0 } else { 255 };
            let glow = [[wave / 2; 3], [wave / 2; 3], [wave; 3], [wave; 3]];
            out.clear_depth();
            if gems {
                blend(out, [375 + 27 * a.row, 339, 24, 23], glow);
                figure(out, body, player, stage);
            } else {
                let [left, top, wide, high] = [100, 343, 200, 116];
                pane(out, [left, top, wide, high], [[0; 3]; 4]);
                let place = |i: usize| [left + wide / ACROSS * (i % ACROSS) + 25, top + high / 2 * (i / ACROSS) + 29];
                let [x, y] = place(a.row - first);
                blend(out, [x - 20, y - 22, 40, 44], glow);
                for (i, item) in (0..BAG).filter_map(|i| Some((i, bag.at(first + i)?))) {
                    if let Some(mesh) = room.things.get_mut(bag.kind(item)) {
                        mesh.show(out, stage, place(i), 10240., tick);
                    }
                }
            }
            room.worn(out, bag, stage, tick);
            if !gems {
                let help = match state {
                    Panel::Choose(_) => "SELECT GEM",
                    Panel::Mix(_) => "MIX WITH",
                    _ if first > 0 => "KEY ITEM",
                    _ => "HIGH: MIX  LOW: DROP",
                };
                out.rect([304, 394, 208, 60], [0, 0, 6]);
                small(out, 312, 401, help, BLUE);
            }
            if let Some(item) = item {
                let name = bag.name(item);
                window(out, 306, 424, 196.max(9 * name.len() + 12), 24);
                small(out, 313, 429, &name, WHITE);
            }
        }
    }
}
fn dialogue(out: &mut Frame, page: Option<&str>, tick: u32) {
    let lines = page.unwrap_or_default();
    let n = lines.lines().map(|l| l.chars().count()).max().unwrap_or(0).clamp(12, 23);
    let w = n * 17 + 42;
    window(out, 43, 106, w, 144);
    for (i, s) in lines.lines().take(5).enumerate() {
        text(out, 62, 117 + i * 24, s, WHITE);
    }
    if tick % 40 < 28 {
        for i in 0..8 {
            out.rect([43 + w - 24 + i, 233 + i, 16 - 2 * i, 1], WHITE);
        }
    }
}

/// The hero in a small place of its own.
fn figure(out: &mut Frame, body: &mut Body, player: &Fighter, stage: &Lights) {
    out.clear_depth();
    body.hidden = false;
    let height = (player.target(3).y.max(player.target(0).y) + 200.).max(1500.);
    body.draw_pose(out, player, stage, |p| {
        let local = p - world(player.pos);
        let d = Vec2::new(local.x, local.z);
        let x = d.dot(player.face.perp());
        let z = d.dot(player.face);
        Vec3::new((166. - x * 72. / height).clamp(132., 200.), (446. - local.y * 78. / height).clamp(362., 447.), 4096. - z)
    });
}
fn status(out: &mut Frame, bag: &Pack, choice: usize) {
    list_with_width(out, &["Item", "Rest", "Equip"], choice, 158, 132);
    plate(out, bag, ["Manage items in bag.", "Rest to recover life", "Equip stones."][choice]);
}
/// What the hero can do and has, and a line of text above it.
fn plate(out: &mut Frame, bag: &Pack, hint: &str) {
    window(out, 12, 302, 488, 34);
    text(out, 27, 312, hint, WHITE);
    out.rect([0, 338, 512, 116], [0, 0, 6]);
    const LINES: [u8; 3] = [28, 70, 174];
    // The left and right sides of the body use separate experience counters.
    for (column, parts) in [[0, 2, 4, 6], [1, 3, 5, 7]].iter().enumerate() {
        let x = column * 206;
        small(out, x + 65, 339, "LV EXP", BLUE);
        for (index, &part) in parts.iter().enumerate() {
            let y = 356 + index * 24;
            let xp = bag.xp[part];
            out.rect([x, y, 128, 22], LINES);
            out.rect([x + 1, y + 1, 126, 20], [0, 0, 12]);
            out.rect([x + 60, y, 1, 22], LINES);
            out.rect([x + 91, y, 1, 22], LINES);
            small(out, x + 3, y + 4, STATS[part], BLUE);
            small(out, x + 66, y + 4, &format!("{:>2}", bag.levels[part]), WHITE);
            small(out, x + 98, y + 4, &format!("{xp:>2}"), WHITE);
        }
    }
    small(out, 341, 343, "GEM", BLUE);
    for i in 0..bag.gems.len() {
        let x = 374 + i * 27;
        out.rect([x, 338, 26, 25], LINES);
        out.rect([x + 1, 339, 24, 23], [0, 0, 12]);
    }
    let seconds = bag.elapsed_seconds();
    let values =
        [("FOOD", format!("{}/{}", bag.stamina.div_ceil(4), bag.max_stamina / 4)), ("MOL", bag.gold.to_string()), ("TIME", format!("{}:{:02}:{:02}", seconds / 3600, seconds / 60 % 60, seconds % 60))];
    for (i, (label, value)) in values.into_iter().enumerate() {
        let y = 367 + i * 29;
        out.rect([338, y, 170, 27], LINES);
        out.rect([339, y + 1, 168, 25], [0, 0, 12]);
        small(out, 342, y + 6, label, BLUE);
        small(out, 500 - 9 * value.len(), y + 6, &value, WHITE);
    }
}
/// Text over the room of a fight.
fn line(out: &mut Frame, x: usize, y: usize, s: &str, color: [u8; 3]) {
    text(out, x + 1, y + 2, s, [8; 3]);
    text(out, x, y, s, color);
}
/// What works on the hero now, in changing colors.
fn effects(out: &mut Frame, x: usize, y: usize, status: &Status, tick: u32) {
    let color = [[255, 80, 80], [255, 255, 80], [80, 255, 255], WHITE][tick as usize / 8 % 4];
    small(out, x, y, &status.labels(), color);
}
fn bar(out: &mut Frame, s: &str) {
    bar_in(out, 444, s);
}
fn bar_in(out: &mut Frame, width: usize, s: &str) {
    window(out, 34, 411, width, 37);
    text(out, 34 + width / 2 - 17 * s.len().min(width / 17 - 2) / 2, 422, s, WHITE);
}
/// The map of a floor, and on it the hero as an arrow (0x8006ac04). Those of a party have a color of their own.
fn map(out: &mut Frame, mem: &Vram, plots: &[Plot], width: usize, from: [i32; 2], heroes: &[(&Quest, Option<[u8; 3]>)], tick: u32) {
    let size = if width < 17 { 8 } else { 5 };
    for plot in plots {
        let [x, y] = [0, 1].map(|i| from[i] + plot.at[i] * size);
        out.block([x, y], [size; 2], if plot.shaft { [255, 0, 0] } else { [0, 0, 80] });
        let far = size - 1;
        let lines = [([x, y], [size, 1]), ([x, y], [1, size]), ([x, y + far], [size, 1]), ([x + far, y], [1, size])];
        for (side, (at, size)) in plot.sides.into_iter().zip(lines) {
            match side {
                Side::Open => {}
                Side::Wall => out.block(at, size, [128, 128, 255]),
                Side::Door => out.block(at, size, [255, 0, 0]),
            }
        }
    }
    let pulse = (tick << 3 & 255) as f32;
    out.clear_depth();
    for (q, color) in heroes {
        let middle = Vec2::from_array([0, 1].map(|i| (from[i] + size / 2 + (q.pos[i] * size).div_euclid(TILE)) as f32));
        let ahead = coords(q.face).normalize_or(Vec2::NEG_Y);
        let corner = |by: Vec2, color| {
            let at = middle + by;
            raster::Vertex { pos: Vec3::new(at.x, at.y, 1.), uv: Vec2::ZERO, color }
        };
        let own = color.map(|c| Vec3::from_array(c.map(f32::from)));
        let (tip, back) = (own.unwrap_or(Vec3::new(pulse, 255., 255.)), own.unwrap_or(Vec3::new(255., pulse, pulse)));
        out.triangle(mem, None, [corner(ahead * 9., tip), corner((-ahead + ahead.perp()) * 5., back), corner((-ahead - ahead.perp()) * 5., back)]);
    }
}
/// The corners of a window: at the top on the left and on the right, then below (0x800f8ea6, 0x800a2d34).
const BLUES: [[u8; 3]; 4] = [[0, 0, 200], [0, 0, 159], [0, 0, 80], [0, 0, 68]];
const REDS: [[u8; 3]; 4] = [[229, 0, 63], [132, 33, 40], [80, 0, 26], [225, 0, 58]];
fn window(out: &mut Frame, x: usize, y: usize, w: usize, h: usize) {
    pane(out, [x, y, w, h], BLUES);
}
/// A rectangle between the colors of its corners.
fn blend(out: &mut Frame, [x, y, w, h]: [usize; 4], [a, b, c, d]: [[u8; 3]; 4]) {
    let mix = |a: [u8; 3], b: [u8; 3], i: usize, n: usize| -> [u8; 3] { std::array::from_fn(|k| ((usize::from(a[k]) * (n - i) + usize::from(b[k]) * i) / n) as u8) };
    for j in 0..h {
        let (from, to) = (mix(a, c, j, h), mix(b, d, j, h));
        for i in 0..w {
            out.rect([x + i, y + j, 1, 1], mix(from, to, i, w));
        }
    }
}
/// A window with its shadow and its frame, which is around it (0x800a2a20, 0x800a2190).
fn pane(out: &mut Frame, [x, y, w, h]: [usize; 4], [a, b, c, d]: [[u8; 3]; 4]) {
    const SHADOW: usize = 12;
    out.dim([x + w, y + SHADOW, SHADOW, h.saturating_sub(SHADOW)]);
    out.dim([x + SHADOW, y + h, w, SHADOW]);
    blend(out, [x, y, w, h], [a, b, c, d]);
    for (color, out_by, wide, tall) in [([128; 3], 3, 3, 4), ([255; 3], 2, 1, 2)] {
        let (up, down) = (y - tall - usize::from(tall == 2), y + h + usize::from(tall == 2));
        for y in [up, down] {
            out.rect([x + 1, y, w - 2, tall], color);
        }
        for x in [x - out_by, x + w + out_by - wide] {
            out.rect([x, y, wide, h], color);
        }
    }
    // (the corners are cut)
    for x in [x - 2, x + w - 1] {
        for y in [y - 2, y + h - 1] {
            out.rect([x, y, 3, 3], [192; 3]);
        }
    }
}
/// What there is to say, over all else (0x800a44dc).
fn said(out: &mut Frame, board: &Board) {
    let Some((line, foe, tall)) = board.shown() else { return };
    let line: String = line.chars().take(27).collect();
    let (w, h) = (line.len() * 17 + 36, usize::from(tall));
    let x = (W - w) / 2;
    pane(out, [x, 152 + (usize::from(TALL) - h) / 2, w, h], if foe { REDS } else { BLUES });
    if tall == TALL {
        text(out, x + 18, 163, &line, WHITE);
    }
}
fn row(out: &mut Frame, x: usize, y: usize, s: &str, on: bool) {
    if on {
        text(out, x, y, ">", [255, 64, 32]);
    }
    text(out, x + 27, y, s, if on { Ink::CHOSEN } else { WHITE.into() });
}
/// A question and its answers in the middle of the screen (0x800a6a0c, 0x800a32c4).
fn ask(out: &mut Frame, question: &str, chosen: usize) {
    let lines: Vec<_> = question.lines().chain(["Yes", "No"]).collect();
    let longest = lines.iter().map(|l| l.len()).max().unwrap_or(0);
    let (w, h) = (longest * 17 + 19, (lines.len() - 1) * 24 + 36);
    let (x, y) = ((W - w) / 2, (H - h) / 2);
    window(out, x, y, w, h);
    for (i, line) in lines.iter().enumerate() {
        text(out, x + 10, y + 10 + 24 * i, line, if i + 2 == lines.len() + chosen { Ink::CHOSEN } else { WHITE.into() });
    }
}
fn list_with_width(out: &mut Frame, items: &[&str], active: usize, y: usize, width: usize) {
    window(out, 25, y, width, items.len() * 27 + 16);
    for (i, label) in items.iter().enumerate() {
        row(out, 36, y + 13 + i * 27, label, i == active);
    }
}

/// The heroes of a party.
const COLORS: [[u8; 3]; 4] = [GOLD, BLUE, [210, 250, 100], [255, 130, 200]];
impl MatchScene {
    pub(crate) fn party_frame(&mut self, root: &Path, party: &crate::party::Party, art: &mut crate::art::Art) -> Result<&[Pixel]> {
        use crate::rules::fight::STARTERS;
        let (battle, heroes, stage, walking, tick) = party.drawing();
        let Some(g) = battle else {
            art.selection_stage(&mut self.frame);
            for (i, p) in party.selection().iter().enumerate() {
                if let Some(f) = STARTERS.get(p.slot) {
                    let x = 55 + (i % 2) * 242;
                    let y = 120 + (i / 2) * 139;
                    self.frame.sprite(&self.hud, Page { page: 141, clut: f.palette_row * 64 }, [x as i32, y as i32], f.portrait, [56, 70], [128; 3]);
                }
            }
            return Ok(&self.frame.pixels);
        };
        if let Some(m) = heroes.first() {
            self.field(root, m)?;
        } else {
            self.environment(root, stage)?;
        }
        let villager = party.villager();
        self.party.truncate(g.players.len() + 1);
        let mut places = Vec::new();
        for (i, a) in g.players.iter().chain(villager).enumerate() {
            if self.party.len() <= i {
                self.party.push((a.model, Body::load(root, a.model)?));
            } else if self.party[i].0 != a.model {
                self.party[i] = (a.model, Body::load(root, a.model)?);
            }
            if i == g.players.len() {
                break;
            }
            let pos = if walking { coords(heroes[i].progress.quest.as_ref().context("Missing hero")?.pos) } else { a.pos };
            places.push(pos);
        }
        let out = &mut self.frame;
        let mut lo = Vec2::splat(f32::INFINITY);
        let mut hi = -lo;
        for (pos, a) in places.iter().zip(&g.players) {
            if a.hp > 0 || walking || g.ended > 0 {
                lo = lo.min(*pos);
                hi = hi.max(*pos);
            }
        }
        let center = lo.midpoint(hi);
        let half = (hi - lo) * 0.5;
        let height = g.players.iter().map(|p| p.target(3).y.max(p.target(0).y)).fold(1750., f32::max);
        let span = ((half.x + 620.) * 2.35 + half.y).max(4100. + half.y).max(height * 2.85);
        let [down, aside] = g.jolt.turn();
        let cam = Camera { at: Vec3::new(center.x, HEIGHT, center.y + span), right: Vec2::from_angle(aside), pitch: -down };
        let offset = heroes.first().filter(|_| !walking).map_or(Vec2::ZERO, |m| coords(m.adventure.anchor));
        // (all in one room, and nearly on one level)
        let ground = heroes.first().map_or(0, |m| match &m.adventure.field {
            Some(l) if !walking => l.height(m.adventure.anchor),
            _ => m.progress.quest.as_ref().map_or(0, |q| q.height),
        }) as f32;
        let distance = if walking { span.max(7600.).max(half.y * 4.55 + 4700.) } else { span * 1.18 };
        let view = View { center: center + offset, right: Vec2::X, distance, pitch: if walking { 0.87 } else { 0.51 }, lift: ground + 800., reach: distance * 1.6 + 4000. }.jolted(g.jolt.turn());
        let project = |p| if heroes.is_empty() { cam.project(p) } else { view.over(p + world(offset) + Vec3::Y * ground) };
        if heroes.is_empty() {
            self.stage.sky.draw(out, cam.right.to_angle(), cam.pitch);
        } else if let (Some(room), Some(field)) = (&mut self.room, heroes.first().and_then(|m| m.adventure.field.as_ref())) {
            room.draw(out, &view, field);
            hud::lights(out, &self.hud, &field.lights, tick, |at, v| view.project(raised(at, 0.) + v));
        } else {
            out.fill(0, H, [0; 3]);
        }
        if heroes.is_empty() {
            out.clear_depth();
        }
        if walking && let Some(field) = &heroes[0].adventure.field {
            let quest = heroes[0].progress.quest.as_ref().context("Missing hero")?;
            for (i, s) in field.sites.iter().enumerate() {
                if let Some(walker) = s.walker.as_ref().filter(|_| field.open(quest, i)) {
                    hud::flame(out, &self.hud, walker, tick, i, |at, v| project(raised(at, 0.) + v));
                }
            }
        }
        for (i, ((_, body), a)) in self.party.iter_mut().zip(&g.players).enumerate() {
            if !g.seen(i) {
                continue;
            }
            let quest = heroes.get(i).and_then(|m| m.progress.quest.as_ref());
            let shift = world(places[i] - a.pos) + Vec3::Y * quest.filter(|_| walking).map_or(0., |q| (q.height + q.drop) as f32 - ground);
            body.hidden = quest.is_some_and(|q| q.pack.status.hidden > 0);
            body.draw_pose(out, a, &self.stage.lights, |v| project(v + shift));
        }
        if let (Some(a), Some(field)) = (villager, heroes.first().and_then(|m| m.adventure.field.as_ref()))
            && let (Some(v), Some((_, body))) = (field.villager, self.party.get_mut(g.players.len()))
        {
            let at = raised(v.at, field.height(v.at) as f32);
            body.draw_pose(out, a, &self.stage.lights, |p| view.over(at + p - world(a.pos)));
        }
        if heroes.is_empty() {
            self.stage.ground(out, &cam);
        }
        for (i, a) in g.players.iter().enumerate() {
            if a.hp == 0 && g.ended == 0 {
                continue;
            }
            let shift = world(places[i] - a.pos);
            let tag = project(a.target(3) + shift + Vec3::Y * if walking { 870. } else { 480. });
            if tag.z > 1. && (14.0..490.).contains(&tag.x) && (52.0..450.).contains(&tag.y) {
                let name = if !heroes.is_empty() && i == heroes.len() { "CPU".into() } else { format!("P{}", i + 1) };
                small(out, tag.x as usize - 8, tag.y as usize, &name, COLORS.get(i).copied().unwrap_or(WHITE));
            }
        }
        self.blade.blades(out, &self.stage.lights, &g.missiles, project);
        for ((m, cast), a) in heroes.iter().zip(party.casts()).zip(&g.players) {
            let (Some(q), Some(field), Some(room)) = (&m.progress.quest, &m.adventure.field, &mut self.room) else { continue };
            room.litter(out, q, field, &self.stage.lights, &view);
            let here = raised(q.pos, (q.height + q.drop) as f32);
            room.missiles(out, &self.hud, cast, std::iter::once(a), &self.stage.lights, |p| view.over(here + p));
            for (at, thing) in m.adventure.air.iter().filter_map(|p| Some((p.pos + Vec3::Y * field.height(p.lies()?.1) as f32, p.thing?))) {
                if let Some(mesh) = room.things.get_mut(usize::from(thing.kind)) {
                    mesh.lay(out, &self.stage.lights, |p| view.over(at + p));
                }
            }
            if let (Some((at, high, turn)), Some(mesh)) = (m.adventure.relic(), room.things.get_mut(RELIC)) {
                let turn = glam::Quat::from_rotation_y(turn as f32 * std::f32::consts::TAU / 4096.);
                mesh.lay(out, &self.stage.lights, |p| view.over(raised(at, high as f32) + turn * p));
            }
        }
        if walking && let Some((field, plots)) = heroes[0].adventure.field.as_ref().and_then(|f| Some((f, f.chart()?))) {
            let arrows: Vec<_> = heroes.iter().zip(COLORS).filter_map(|(m, color)| Some((m.progress.quest.as_ref()?, Some(color)))).collect();
            map(out, &self.hud, &plots, field.width, [332, 62], &arrows, tick);
        }
        match &mut self.room {
            Some(room) if !heroes.is_empty() => room.missiles(out, &self.hud, &g.missiles, g.players.iter(), &self.stage.lights, project),
            _ => {
                for p in g.missiles.seen() {
                    hud::spell(out, &self.hud, 1., p, project);
                }
            }
        }
        hud::bursts(out, &self.hud, &g.bursts, 1., project);
        Ok(&out.pixels)
    }
}
