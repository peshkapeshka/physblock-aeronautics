//! Творческий посох физики на клиенте: щелчки, колесо, поворот мышью, лучи, замки и сам посох в
//! руке.
//!
//! Перенесено из Simulated (MIT): `content/physics_staff/{PhysicsStaffClientHandler,
//! PhysicsStaffItemRenderer,PhysicsStaffRenderHandler}`, `config/client/items/SimItemConfigs`.

use crate::anchor::{self, Q, V};
use crate::linked_typewriter::lock;
use crate::physics_staff::{self as staff, Message, News, RANGE, Ray};
use crate::spring;
use mod_api::{
    BlockEntityDrawContext, CameraType, ClickInput, ClientHost, DrawContext, EntityRef, Hand, HudMode, Identifier, ItemStack, ParticleKey, ParticleOptions, Registrar, SoundPlay, SoundRef, SoundSource, SoundState,
    SpecialModelPart, SubmitCustomGeometryEvent, Tag, WorldDepth, WorldQuad,
};
use physblock::api::{bodies, draw, rays};
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex, OnceLock};

type Pos = [i32; 3];

/// `physicsStaffScrollSensitivity`, `physicsStaffRotateSensitivity`.
const SCROLL: f64 = 0.6;
const ROTATE: f64 = 0.35;
const NEAREST: f64 = 2.0;
const KEY: &str = "rotate_mode";
/// Рука рисуется со своим полем зрения.
const HAND_FOV: f64 = 70.0;

const BASE: &str = "simulated:item/creative_physics_staff/item";
const CORE: &str = "simulated:item/creative_physics_staff/core";
const GLOW: &str = "simulated:item/creative_physics_staff/core_glow";
const RING: &str = "simulated:item/creative_physics_staff/ring";
const SIGMA: &str = "simulated:item/creative_physics_staff/sigma";
const INNER: &str = "simulated:item/creative_physics_staff/inner_cube";
const OUTER: &str = "simulated:item/creative_physics_staff/outer_cube";
const MODELS: [&str; 7] = [BASE, CORE, GLOW, RING, SIGMA, INNER, OUTER];
const RENDERER: &str = "physblock_aeronautics:creative_physics_staff";
const LOCK_ICON: &str = "simulated:gui/lock";

static END_ROD: OnceLock<ParticleKey> = OnceLock::new();

pub fn register(r: &mut dyn Registrar) {
    for m in MODELS {
        draw::load_model(m);
    }
    let _ = END_ROD.set(r.particle_key("minecraft:end_rod"));
    r.register_key_mapping(mod_api::KeyRegistration::new(KEY, "key.keyboard.tab").label("simulated.keyinfo.rotate_mode").context(mod_api::KeyConflictContext::InGame));
}

pub fn renderers(e: &mut mod_api::RegisterSpecialModelRendererEvent<'_>) {
    e.renderers.register(RENDERER.into(), Arc::new(Model));
}

// ───────────────────────── состояние ─────────────────────────

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum State {
    #[default]
    Passive,
    Locking,
    Dragging,
    Opening,
}

/// Что держит луч (`ClientDragSession`): точка участка, нужный поворот и расстояние от глаз.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Session {
    at: V,
    turn: Q,
    far: f64,
}

/// Значение прошлого и этого тика.
#[derive(Clone, Copy, Debug, Default)]
struct Eased {
    last: f64,
    now: f64,
}

impl Eased {
    fn step(&mut self, to: f64) {
        self.last = self.now;
        self.now += (to - self.now) * 0.65;
    }
    fn at(&self, partial: f32) -> f64 {
        self.last + (self.now - self.last) * f64::from(partial)
    }
}

#[derive(Default)]
struct Client {
    holding: Option<Hand>,
    state: State,
    session: Option<Session>,
    extension: Eased,
    cube: Eased,
    tilt: Eased,
    /// Поворот кубика, каким он был при последнем перетаскивании.
    shown: Option<Q>,
    /// Где в мире кубик посоха от первого лица — оттуда идёт луч.
    focus: Option<V>,
    beams: HashMap<u128, Beam>,
    locks: Vec<(Pos, V)>,
    drags: Vec<(u128, V)>,
    flashes: Vec<(u128, V)>,
    idle: Option<SoundRef>,
}

static CLIENT: LazyLock<Mutex<Client>> = LazyLock::new(Default::default);

pub fn news(n: News) {
    let mut c = lock(&CLIENT);
    c.locks = n.locks.iter().filter_map(|m| Some((<Pos>::try_from(m.cell.as_slice()).ok()?, staff::point(&m.center)?))).collect();
    c.drags = n.drags.iter().filter_map(|r| Some((staff::whole(&r.who)?, staff::point(&r.at)?))).collect();
}

pub fn flash(r: Ray) {
    if let Some(ray) = staff::whole(&r.who).zip(staff::point(&r.at)) {
        lock(&CLIENT).flashes.push(ray);
    }
}

// ───────────────────────── луч ─────────────────────────

/// `PhysicsBeam`: дрожащая ломаная от посоха до постройки.
#[derive(Clone, Debug)]
struct Beam {
    nodes: Vec<(V, V)>,
    intensity: f64,
    radius: f64,
    long: f64,
    /// Конец на участке постройки: прошлый тик, этот и только что присланный.
    end: [V; 3],
}

impl Beam {
    fn new(end: V, long: f64) -> Self {
        let mut b = Self { nodes: Vec::new(), intensity: 1.0, radius: 0.0, long, end: [end; 3] };
        b.update();
        b
    }

    fn update(&mut self) {
        let scaled = self.long / 1.5;
        let target = 64.0 / (scaled + 8.0) + scaled;
        // Не число — тоже не рисовать.
        if !(target <= 4096.0) {
            return;
        }
        self.radius = 0.2 * (scaled / target).sqrt();
        while (self.nodes.len() as f64) < target - 0.7 {
            self.nodes.push(Default::default());
        }
        while self.nodes.len() as f64 > target + 0.7 {
            self.nodes.remove(0);
        }
        let last = self.nodes.len().saturating_sub(1);
        for n in self.nodes.iter_mut().take(last).skip(1) {
            *n = (n.1, n.1.map(|v| (v + (crate::gas_fx::rand() - 0.5) * 3.0) * 0.5));
        }
    }

    /// Правда — луч ещё виден.
    fn tick(&mut self) {
        self.end[0] = self.end[1];
        self.end[1] = self.end[2];
        self.intensity *= 0.6;
        self.update();
    }

    fn line(&self, from: V, to: V, partial: f32) -> Vec<V> {
        let way = anchor::add(to, from, -1.0);
        let n = self.nodes.len();
        std::iter::once(from)
            .chain((1..n).map(|i| {
                let (a, b) = self.nodes[i];
                let off = [0, 1, 2].map(|k| a[k] + (b[k] - a[k]) * f64::from(partial));
                anchor::add(anchor::add(from, way, i as f64 / n as f64), off, self.radius)
            }))
            .collect()
    }
}

fn aim(beams: &mut HashMap<u128, Beam>, who: u128, from: V, end: V) {
    match beams.get_mut(&who) {
        Some(b) => {
            b.end[2] = end;
            b.intensity = 1.0;
        }
        None => {
            beams.insert(who, Beam::new(end, spring::distance(from, bodies::shown(end))));
        }
    }
}

/// Лента шириной `wide`, повёрнутая к камере.
fn ribbon(line: &[V], eye: V, wide: f64, color: u32) -> Vec<WorldQuad> {
    line.windows(2)
        .filter_map(|p| {
            let side = anchor::cross(anchor::add(p[1], p[0], -1.0), anchor::add(eye, p[0], -1.0));
            let size = anchor::length(side);
            let side = anchor::times(side, wide / 2.0 / size);
            (size > 1.0e-9).then(|| WorldQuad::new([anchor::add(p[0], side, 1.0), anchor::add(p[0], side, -1.0), anchor::add(p[1], side, -1.0), anchor::add(p[1], side, 1.0)], color, WorldDepth::Tested))
        })
        .collect()
}

// ───────────────────────── управление ─────────────────────────

fn body_of(at: V) -> Option<u64> {
    bodies::shown_body(staff::cell(at))
}

/// Поворот постройки с этой клеткой, каким он виден.
pub fn turn_of(cell: Pos, partial: f32) -> Q {
    quat(spring::frame(cell, partial))
}

/// Кватернион по столбцам матрицы поворота.
pub fn quat(m: [V; 3]) -> Q {
    let [x, y, z] = m;
    let sum = x[0] + y[1] + z[2];
    let q = if sum > 0.0 {
        [y[2] - z[1], z[0] - x[2], x[1] - y[0], 1.0 + sum]
    } else if x[0] > y[1] && x[0] > z[2] {
        [1.0 + x[0] - y[1] - z[2], y[0] + x[1], z[0] + x[2], y[2] - z[1]]
    } else if y[1] > z[2] {
        [y[0] + x[1], 1.0 + y[1] - x[0] - z[2], z[1] + y[2], z[0] - x[2]]
    } else {
        [z[0] + x[2], z[1] + y[2], 1.0 + z[2] - x[0] - y[1], x[1] - y[0]]
    };
    let size = q.iter().map(|v| v * v).sum::<f64>().sqrt();
    if size > 1.0e-9 { q.map(|v| v / size) } else { [0.0, 0.0, 0.0, 1.0] }
}

fn sound(host: &dyn ClientHost, name: &str) {
    if let Some(at) = host.local_player().and_then(|p| p.entity().position(host)) {
        let _ = host.play_local_sound(&SoundPlay::at(&format!("simulated:item.physics_staff.{name}"), SoundSource::Players, at), 0);
    }
}

fn sparks(host: &mut dyn ClientHost, at: V) {
    let Some(key) = END_ROD.get() else { return };
    for _ in 0..10 {
        let speed = [(); 3].map(|()| (crate::gas_fx::rand() - 0.5) * 0.2);
        host.add_particle(&ParticleOptions::simple(*key), at, speed);
    }
}

fn is_locked(c: &Client, body: Option<u64>) -> bool {
    body.is_some() && c.locks.iter().any(|(cell, _)| bodies::shown_body(*cell) == body)
}

fn order(action: u8, at: V) -> Message {
    Message { action, at: at.to_vec(), goal: Vec::new(), turn: Vec::new() }
}

/// `clampDistance`.
fn near(far: f64) -> f64 {
    far.clamp(NEAREST, RANGE)
}

/// Колесо мыши: насколько станет далеко.
fn scrolled(far: f64, notches: f64, sprint: bool) -> f64 {
    near(far + notches * SCROLL * (far / 10.0).sqrt().clamp(1.0, 5.0) * if sprint { 4.0 } else { 1.0 })
}

pub fn about(axis: V, angle: f64) -> Q {
    anchor::from_arc(anchor::times(axis, angle))
}

/// `Entity.calculateViewVector`.
pub fn view(pitch: f64, yaw: f64) -> V {
    let (p, y) = (pitch.to_radians(), -yaw.to_radians());
    [y.sin() * p.cos(), -p.sin(), y.cos() * p.cos()]
}

/// Мышь в режиме поворота: вокруг вертикали и вокруг оси вправо от взгляда.
fn rotated(turn: Q, dx: f64, dy: f64, yaw: f64) -> Q {
    let turned = anchor::product(about([0.0, 1.0, 0.0], dx.to_radians() * ROTATE), turn);
    anchor::product(about(view(0.0, yaw - 90.0), -dy.to_radians() * ROTATE), turned)
}

/// Щелчки с посохом в руке достаются только ему.
pub fn clicks(host: &mut dyn ClientHost, e: &mut mod_api::ClientClickInputEvent) -> Option<ClickInput> {
    let player = host.local_player()?;
    staff::held(&*host, player)?;
    if !e.held_repeat {
        for _ in 0..e.vanilla.attack_clicks.min(4) {
            use_staff(host, staff::LOCK);
        }
        for _ in 0..e.vanilla.use_clicks.min(4) {
            use_staff(host, staff::DRAG);
        }
    }
    Some(ClickInput { attack_clicks: 0, use_clicks: 0, attack_down: false, use_down: false, ..e.vanilla })
}

fn stop(host: &mut dyn ClientHost) {
    let session = {
        let mut c = lock(&CLIENT);
        c.state = State::Passive;
        if let Some(who) = host.local_player().map(|p| p.uuid()) {
            c.beams.remove(&who);
        }
        c.session.take()
    };
    if let Some(s) = session {
        staff::send(host, &order(staff::STOP, s.at));
    }
}

/// `onItemUsed`.
fn use_staff(host: &mut dyn ClientHost, action: u8) {
    let Some(player) = host.local_player() else { return };
    let (state, session) = {
        let c = lock(&CLIENT);
        (c.state, c.session)
    };
    if action == staff::DRAG && state == State::Dragging {
        sound(&*host, "extinguish");
        stop(host);
        return;
    }
    // Запереть то, что держит луч.
    if let (staff::LOCK, Some(s)) = (action, session) {
        let locked = is_locked(&lock(&CLIENT), body_of(s.at));
        sound(&*host, if locked { "unlock" } else { "lock" });
        stop(host);
        staff::send(host, &order(staff::LOCK, s.at));
        sparks(host, bodies::shown(s.at));
        lock(&CLIENT).state = State::Locking;
        return;
    }
    let entity = player.entity();
    let look = entity.eye_position(&*host).zip(entity.view_vector(&*host)).zip(entity.level(&*host));
    let hit = look.and_then(|((eye, look), level)| Some((eye, rays::seen(&*host, level, eye, anchor::add(eye, look, RANGE), false)?)));
    let Some((eye, hit)) = hit.filter(|(_, h)| h.body.is_some()) else {
        lock(&CLIENT).state = State::Opening;
        return;
    };
    let center = hit.block.map(|v| f64::from(v) + 0.5);
    let locked = is_locked(&lock(&CLIENT), hit.body);
    if action == staff::DRAG {
        let mut c = lock(&CLIENT);
        c.session = Some(Session { at: center, turn: turn_of(hit.block, 1.0), far: near(spring::distance(eye, bodies::shown(center))) });
        c.state = State::Dragging;
        drop(c);
        sound(&*host, if locked { "unlock" } else { "ignite" });
    } else {
        // Точка попадания на участке: луч держится за неё, пока постройка движется.
        let m = spring::frame(hit.block, 1.0);
        let off = anchor::add(hit.point, bodies::shown_frame(center, 1.0), -1.0);
        let at = [0, 1, 2].map(|i| center[i] + anchor::dot(off, m[i]));
        staff::send(host, &order(staff::LOCK, at));
        sound(&*host, if locked { "unlock" } else { "lock" });
        let from = focus(&*host, player.entity(), true, 1.0).unwrap_or(eye);
        let mut c = lock(&CLIENT);
        aim(&mut c.beams, player.uuid(), from, at);
        c.state = State::Locking;
    }
    sparks(host, hit.point);
}

pub fn scroll(host: &dyn ClientHost, notches: f64) -> bool {
    let sprint = host.mapping_physical_down("key.sprint").ok().flatten().unwrap_or(false);
    let mut c = lock(&CLIENT);
    match &mut c.session {
        Some(s) => {
            s.far = scrolled(s.far, notches, sprint);
            true
        }
        None => false,
    }
}

pub fn mouse(host: &dyn ClientHost, dx: f64, dy: f64) -> bool {
    if lock(&CLIENT).session.is_none() || !host.is_down("physblock_aeronautics", KEY) {
        return false;
    }
    let Some(look) = host.local_player().and_then(|p| p.entity().view_vector(host)) else { return false };
    let yaw = (-look[0]).atan2(look[2]).to_degrees();
    if let Some(s) = &mut lock(&CLIENT).session {
        s.turn = rotated(s.turn, dx, dy, yaw);
    }
    true
}

/// `getStaffFocusPos`: откуда у игрока идёт луч.
fn focus(host: &dyn ClientHost, entity: EntityRef, main: bool, partial: f32) -> Option<V> {
    let own = host.local_player().is_some_and(|p| p.entity() == entity);
    if own && host.camera_type() == CameraType::FirstPerson {
        let seen = lock(&CLIENT).focus;
        return seen.or_else(|| entity.eye_position(host));
    }
    let feet = entity.position_at(host, partial)?;
    let yaw = match host.local_body_yaw().filter(|_| own) {
        Some([a, b]) => f64::from(a + ((b - a + 180.0).rem_euclid(360.0) - 180.0) * partial),
        None => entity.view_vector(host).map(|l| (-l[0]).atan2(l[2]).to_degrees())?,
    };
    let mut at = anchor::add(feet, [0.0, 1.28, 0.0], 1.0);
    at = anchor::add(at, view(0.0, yaw), 1.275);
    Some(anchor::add(at, view(0.0, yaw + 90.0), if main { 0.325 } else { -0.325 }))
}

pub fn client_tick(host: &mut dyn ClientHost) {
    let Some(player) = host.local_player() else {
        *lock(&CLIENT) = Client::default();
        return;
    };
    let who = player.uuid();
    let holding = staff::held(&*host, player).map(|(h, _)| h);
    let (dragging, silent) = {
        let mut c = lock(&CLIENT);
        c.holding = holding;
        if holding.is_none() {
            c.state = State::Passive;
            c.session = None;
        }
        if matches!(c.state, State::Locking | State::Opening) && c.extension.now > 0.97 {
            c.state = State::Passive;
        }
        (c.session.filter(|_| c.state == State::Dragging), if c.state == State::Dragging { None } else { c.idle.take() })
    };
    if let Some(s) = silent {
        let _ = s.stop(&*host);
    }
    if let Some(s) = dragging {
        if body_of(s.at).is_none() {
            stop(host);
        } else {
            let from = focus(&*host, player.entity(), holding == Some(Hand::Main), 1.0);
            if let Some(from) = from {
                aim(&mut lock(&CLIENT).beams, who, from, s.at);
            }
            if let Some(look) = player.entity().view_vector(&*host) {
                let goal = anchor::times(look, s.far).to_vec();
                staff::send(host, &Message { action: staff::DRAG, at: s.at.to_vec(), goal, turn: s.turn.to_vec() });
            }
            hum(&*host);
        }
    }
    // Лучи других игроков.
    let (drags, flashes) = {
        let mut c = lock(&CLIENT);
        (c.drags.clone(), std::mem::take(&mut c.flashes))
    };
    for (id, end) in drags.into_iter().chain(flashes).filter(|(id, _)| *id != who) {
        if body_of(end).is_none() {
            continue;
        }
        let Some(other) = host.player(id) else { continue };
        let main = staff::held(&*host, other).is_none_or(|(h, _)| h == Hand::Main);
        if let Some(from) = focus(&*host, other.entity(), main, 1.0) {
            aim(&mut lock(&CLIENT).beams, id, from, end);
        }
    }
    let mut c = lock(&CLIENT);
    let (busy, open) = (c.state != State::Passive, c.state == State::Opening);
    c.extension.step(f64::from(busy));
    c.cube.step(f64::from(busy && !open));
    let tilt = f64::from(c.state == State::Dragging);
    c.tilt.step(tilt);
    c.beams.retain(|_, b| b.intensity >= 0.4);
    c.beams.values_mut().for_each(Beam::tick);
}

/// Гул, пока луч держит постройку.
fn hum(host: &dyn ClientHost) {
    let Some(at) = host.local_player().and_then(|p| p.entity().position(host)) else { return };
    let idle = lock(&CLIENT).idle;
    if let Some(s) = idle.filter(|s| !matches!(s.state(host), None | Some(SoundState::Stopped))) {
        let _ = s.set_position(host, at);
        return;
    }
    lock(&CLIENT).idle = host.play_local_sound(&SoundPlay::at("simulated:item.physics_staff.idle", SoundSource::Players, at).looping(0), 0);
}

// ───────────────────────── мир ─────────────────────────

const EDGES: [[usize; 2]; 12] = [[0, 1], [2, 3], [4, 5], [6, 7], [0, 2], [1, 3], [4, 6], [5, 7], [0, 4], [1, 5], [2, 6], [3, 7]];
const GREY: u32 = 0xFFBF_BFBF;

pub fn render(host: &dyn ClientHost, e: &mut SubmitCustomGeometryEvent<'_>) {
    let partial = e.view.partial_tick;
    let eye = e.view.camera;
    let (beams, holding, session) = {
        let c = lock(&CLIENT);
        (c.beams.clone(), c.holding.is_some(), c.session)
    };
    let mut quads = Vec::new();
    for (who, beam) in &beams {
        let Some(player) = host.player(*who) else { continue };
        let main = staff::held(host, player).is_none_or(|(h, _)| h == Hand::Main);
        let Some(from) = focus(host, player.entity(), main, partial) else { continue };
        let [a, b, _] = beam.end;
        let end = [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * f64::from(partial));
        if body_of(end).is_none() {
            continue;
        }
        let to = bodies::shown_frame(end, partial);
        quads.extend(ribbon(&beam.line(from, to, partial), eye, 0.6 / 16.0, 0xFFFF_FFFF));
        if let Some(b) = lock(&CLIENT).beams.get_mut(who) {
            b.long = spring::distance(from, to);
        }
    }
    if holding && host.hud_mode() == HudMode::AllVisible {
        let cell = match session {
            Some(s) => Some(staff::cell(s.at)),
            None => host.local_player().and_then(|p| {
                let entity = p.entity();
                let (from, look) = (entity.eye_position(host)?, entity.view_vector(host)?);
                rays::seen(host, entity.level(host)?, from, anchor::add(from, look, RANGE), false).filter(|h| h.body.is_some()).map(|h| h.block)
            }),
        };
        if let Some(cell) = cell {
            quads.extend(outline(cell, partial, eye));
        }
    }
    if !quads.is_empty() {
        let _ = e.draw.quads(&quads);
    }
}

/// Рамка выбранного блока: рёбра в 1/32 и клетчатые грани.
fn outline(cell: Pos, partial: f32, eye: V) -> Vec<WorldQuad> {
    let m = spring::frame(cell, partial);
    let zero = bodies::shown_frame(cell.map(|v| f64::from(v) + 0.5), partial);
    let at = |p: V| (0..3).fold(zero, |a, i| anchor::add(a, m[i], (p[i] - 0.5) * 1.004));
    let corner = |k: usize| at([k & 1, k >> 1 & 1, k >> 2 & 1].map(|v| v as f64));
    let mut out: Vec<WorldQuad> = EDGES.iter().flat_map(|[a, b]| ribbon(&[corner(*a), corner(*b)], eye, 1.0 / 32.0, GREY)).collect();
    for axis in 0..3 {
        for side in [0.0, 1.0] {
            for k in (0..16).filter(|k| (k % 4 + k / 4) % 2 == 0) {
                let (u, v) = (f64::from(k % 4) / 4.0, f64::from(k / 4) / 4.0);
                let spot = |du: f64, dv: f64| {
                    let mut p = [side; 3];
                    p[(axis + 1) % 3] = u + du;
                    p[(axis + 2) % 3] = v + dv;
                    at(p)
                };
                out.push(WorldQuad::new([spot(0.0, 0.0), spot(0.25, 0.0), spot(0.25, 0.25), spot(0.0, 0.25)], 0x40BF_BFBF, WorldDepth::Tested));
            }
        }
    }
    out
}

/// Значки замков: видны сквозь стены, поэтому рисуются поверх экрана.
pub fn icons(host: &dyn ClientHost, d: &mut dyn DrawContext) {
    let locks = {
        let c = lock(&CLIENT);
        if c.holding.is_none() || c.locks.is_empty() {
            return;
        }
        c.locks.clone()
    };
    let Some(camera) = host.camera().filter(|_| host.hud_mode() == HudMode::AllVisible) else { return };
    let [w, h] = d.size();
    for (cell, center) in locks {
        if bodies::shown_body(cell).is_none() {
            continue;
        }
        let at = bodies::shown_frame(center, camera.partial_tick);
        let Some([x, y, _]) = host.project(at) else { continue };
        let deep = anchor::dot(anchor::add(at, camera.position, -1.0), view(f64::from(camera.pitch), f64::from(camera.yaw)));
        let size = icon(f64::from(h), f64::from(camera.fov_degrees), deep) as f32;
        if size > 0.0 {
            d.sprite(LOCK_ICON, [0.0, 0.0, 16.0, 16.0], [(x + 1.0) / 2.0 * w - size / 2.0, (1.0 - y) / 2.0 * h - size / 2.0, size, size], None);
        }
    }
}

/// Сколько точек экрана высотой `h` занимает блок на глубине `deep`.
fn icon(h: f64, fov: f64, deep: f64) -> f64 {
    if deep < 0.1 { 0.0 } else { h / 2.0 / (fov.to_radians() / 2.0).tan() / deep }
}

// ───────────────────────── посох ─────────────────────────

/// Положение детали: поворот, место и размер.
#[derive(Clone, Copy, Debug)]
pub struct Place {
    pub turn: Q,
    pub at: V,
    pub size: f64,
}

pub const X: V = [1.0, 0.0, 0.0];
pub const Y: V = [0.0, 1.0, 0.0];
pub const Z: V = [0.0, 0.0, 1.0];

impl Place {
    pub fn new(at: V) -> Self {
        Self { turn: [0.0, 0.0, 0.0, 1.0], at, size: 1.0 }
    }
    pub fn shift(self, by: V) -> Self {
        Self { at: anchor::add(self.at, anchor::turned(self.turn, by), self.size), ..self }
    }
    pub fn spin(self, axis: V, degrees: f64) -> Self {
        self.by(about(axis, degrees.to_radians()))
    }
    pub fn by(self, q: Q) -> Self {
        Self { turn: anchor::product(self.turn, q), ..self }
    }
    pub fn grow(self, by: f64) -> Self {
        Self { size: self.size * by, ..self }
    }
    /// Матрица модели, у которой начало — угол, а не середина.
    pub fn matrix(self) -> [f32; 12] {
        self.shift([-0.5; 3]).bare()
    }
    /// Матрица модели, у которой начало уже в середине.
    pub fn bare(self) -> [f32; 12] {
        let c = [X, Y, Z].map(|a| anchor::times(anchor::turned(self.turn, a), self.size));
        let from = self.at;
        let mut out = [0.0; 12];
        for r in 0..3 {
            for k in 0..3 {
                out[r * 4 + k] = c[k][r] as f32;
            }
            out[r * 4 + 3] = from[r] as f32;
        }
        out
    }
}

/// `PhysicsStaffItemRenderer.render`: детали посоха с началом в середине предмета и где вышел
/// кубик. `cube` — поворот кубика в той же системе; без него кубик стоит вместе с посохом.
fn pieces(start: Place, open: f64, cube_scale: f64, cube: Option<Q>) -> (Vec<(&'static str, Place)>, V) {
    let mut out = vec![(BASE, start), (CORE, start), (GLOW, start), (RING, start.shift([0.0, 6.5 / 16.0, 0.0]))];
    let arms = start.shift([0.0, 9.0 / 16.0, 0.0]);
    for half in [0.0, 180.0] {
        out.push((SIGMA, arms.spin(Y, half).shift([-3.0 / 16.0, 0.0, 0.0]).spin(Z, open * 20.0)));
    }
    let mut middle = arms.shift([0.0, 6.0 / 16.0, 0.0]);
    if let Some(turn) = cube {
        middle.turn = turn;
    }
    let size = (-0.05 + cube_scale * 1.05).clamp(0.0, 1.0) * 0.8;
    if size > 0.0 {
        out.push((INNER, middle.grow(size)));
        out.push((OUTER, middle.grow(size * 1.2)));
    }
    (out, middle.at)
}

/// Поворот камеры: взгляд вдоль −z становится взглядом игрока.
pub fn camera_turn(yaw: f64, pitch: f64) -> Q {
    anchor::product(about(Y, (180.0 - yaw).to_radians()), about(X, -pitch.to_radians()))
}

/// Поза посоха в руке: ванильный сдвиг руки, `firstperson_righthand` модели, наклон за целью.
/// `aim` — куда смотрит луч, в осях камеры.
fn in_hand(right: bool, equip: f64, tilt: f64, aim: Option<V>) -> Place {
    let side = if right { 1.0 } else { -1.0 };
    let mut p = Place::new([side * 0.56, -0.52 - equip * 0.6, -0.72]).shift([side * 4.0 / 16.0, 0.0, -1.0 / 16.0]).spin(X, 30.0).spin(Y, side * 104.0).spin(Z, side * -40.0);
    if let Some(aim) = aim {
        let from = [0.0, 0.0, -1.0];
        let axis = anchor::cross(from, aim);
        let sin = anchor::length(axis);
        if sin > 1.0e-6 {
            // `slerp` к покою на 0.6: остаётся 0.4 поворота.
            let lean = about(anchor::times(axis, 1.0 / sin), sin.atan2(anchor::dot(from, aim)) * 0.4);
            p = p.spin(Y, -90.0).by(lean).spin(Y, 90.0);
        }
    }
    p.spin(Z, (tilt * 0.5 + 0.5) * -61.0 * side)
}

/// Точка в осях руки — на её место в мире: рука рисуется со своим полем зрения.
pub fn hand_to_world(at: V, eye: V, turn: Q, fov: f64) -> V {
    let wide = (fov.to_radians() / 2.0).tan() / (HAND_FOV.to_radians() / 2.0).tan();
    anchor::add(eye, anchor::turned(turn, [at[0] * wide, at[1] * wide, at[2]]), 1.0)
}

/// Нарисовать посох в руке; `true` — ванильный предмет не нужен.
pub fn hand(host: &dyn ClientHost, e: &mut mod_api::RenderHandEvent<'_, '_>) -> bool {
    let render = &*e.render;
    if !render.stack.is_some_and(|s| s.item().id(host) == staff::ID) {
        return false;
    }
    let Some(camera) = host.camera() else { return false };
    let right = (render.hand == Hand::Main) != host.gui_options().main_hand_left;
    let partial = render.partial;
    let (open, cube, tilt, session, shown, first) = {
        let mut c = lock(&CLIENT);
        if let Some(s) = c.session {
            c.shown = Some(s.turn);
        }
        (c.extension.at(partial), c.cube.at(partial), c.tilt.at(partial), c.session, c.shown, c.holding == Some(render.hand))
    };
    let turn = camera_turn(f64::from(camera.yaw), f64::from(camera.pitch));
    let eye = camera.position;
    let aim = session.and_then(|s| {
        let way = anchor::add(bodies::shown_frame(s.at, partial), eye, -1.0);
        let long = anchor::length(way);
        (long > 1.0e-6).then(|| anchor::turned(anchor::inverse(turn), anchor::times(way, 1.0 / long)))
    });
    let start = in_hand(right, f64::from(render.equip), tilt, aim);
    let cube_turn = anchor::product(anchor::inverse(turn), shown.unwrap_or([0.0, 0.0, 0.0, 1.0]));
    let (parts, middle) = pieces(start, open, cube, Some(cube_turn));
    if first {
        lock(&CLIENT).focus = Some(hand_to_world(middle, eye, turn, f64::from(camera.fov_degrees)));
    }
    for (name, place) in parts {
        let Some(model) = Identifier::parse(name).ok().and_then(|id| host.render_assets().model(&id).ok()) else { continue };
        let glows = matches!(name, CORE | GLOW | INNER | OUTER);
        e.draw.push();
        put(&mut *e.draw, place);
        e.draw.unlit(glows);
        let _ = e.draw.model(model, u32::MAX);
        e.draw.unlit(false);
        e.draw.pop();
    }
    true
}

fn put(d: &mut dyn BlockEntityDrawContext, p: Place) {
    stand(d, p);
    d.translate([-0.5; 3]);
}

/// Перейти в систему `p`.
pub fn stand(d: &mut dyn BlockEntityDrawContext, p: Place) {
    d.translate(p.at.map(|v| v as f32));
    let arc = anchor::arc(p.turn);
    let angle = anchor::length(arc);
    if angle > 1.0e-9 {
        d.rotate_about(anchor::times(arc, 1.0 / angle).map(|v| v as f32), angle.to_degrees() as f32, [0.0; 3]);
    }
    d.scale([p.size as f32; 3]);
}

/// Посох не от первого лица: сложенный, без кубика.
struct Model;

impl mod_api::SpecialModelRenderer for Model {
    fn extract(&self, _: &dyn ClientHost, _: &ItemStack, _: &Tag) -> Result<Vec<SpecialModelPart>, String> {
        Ok(pieces(Place::new([0.5; 3]), 0.0, 0.0, None).0.into_iter().map(|(name, p)| SpecialModelPart::new(name).with_transform(p.matrix())).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mod_api::serde_json::{Value, from_str};

    fn close(a: V, b: V) -> bool {
        spring::distance(a, b) < 1.0e-6
    }

    #[test]
    fn beams_flicker_and_fade() {
        let mut b = Beam::new([1.0; 3], 30.0);
        assert!((21..=23).contains(&b.nodes.len()), "{}", b.nodes.len());
        for _ in 0..50 {
            b.update();
            assert!(b.nodes.iter().all(|n| n.1.iter().all(|v| v.abs() <= 1.5)));
            assert_eq!(b.nodes[0].1, [0.0; 3]);
        }
        let line = b.line([0.0; 3], [30.0, 0.0, 0.0], 0.5);
        assert_eq!((line.len(), line[0]), (b.nodes.len(), [0.0; 3]));
        assert!(line.windows(2).all(|w| w[1][0] > w[0][0] - 1.0));
        b.long = 3.0;
        b.end[2] = [5.0; 3];
        b.tick();
        assert_eq!((b.end[0], b.end[1]), ([1.0; 3], [5.0; 3]));
        assert!(b.nodes.len() <= 9);
        b.tick();
        assert!(b.intensity < 0.4, "луч гаснет за два тика без обновления");
        // Очень далёкий и сломанный луч не съедает память.
        b.long = f64::NAN;
        b.update();
        b.long = 1.0e9;
        b.update();
        assert!(b.nodes.len() <= 9);
    }

    #[test]
    fn wheel_moves_faster_far_away() {
        assert!((scrolled(5.0, 1.0, false) - 5.6).abs() < 1.0e-9);
        assert!((scrolled(40.0, 1.0, false) - 41.2).abs() < 1.0e-9);
        assert!((scrolled(40.0, -1.0, true) - 35.2).abs() < 1.0e-9);
        assert_eq!(scrolled(2.1, -5.0, true), 2.0);
        assert_eq!(scrolled(127.0, 5.0, true), 128.0);
    }

    #[test]
    fn mouse_turns_the_body_about_the_screen_axes() {
        let still = [0.0, 0.0, 0.0, 1.0];
        // Мышь вправо: игрок смотрит на юг, ближняя к нему сторона (север) едет вправо — на запад.
        let q = rotated(still, 90.0 / ROTATE, 0.0, 0.0);
        assert!(close(anchor::turned(q, [0.0, 0.0, -1.0]), [-1.0, 0.0, 0.0]));
        // Мышь вниз: ближняя сторона едет вниз.
        for yaw in [0.0, 90.0, -135.0] {
            let toward = view(0.0, yaw + 180.0);
            let q = rotated(still, 0.0, 90.0 / ROTATE, yaw);
            assert!(close(anchor::turned(q, toward), [0.0, -1.0, 0.0]), "{yaw}: {:?}", anchor::turned(q, toward));
        }
    }

    #[test]
    fn rotation_survives_the_matrix() {
        for arc in [[0.0; 3], [0.3, -2.0, 1.1], [3.1, 0.0, 0.1], [0.0, 3.14, 0.0], [0.0, 0.0, -3.1]] {
            let q = anchor::from_arc(arc);
            let back = quat([X, Y, Z].map(|a| anchor::turned(q, a)));
            for v in [X, Y, Z] {
                assert!(close(anchor::turned(q, v), anchor::turned(back, v)), "{arc:?}");
            }
        }
    }

    #[test]
    fn camera_looks_where_the_player_looks() {
        for (yaw, pitch) in [(0.0, 0.0), (90.0, 0.0), (-30.0, 45.0), (170.0, -80.0)] {
            assert!(close(anchor::turned(camera_turn(yaw, pitch), [0.0, 0.0, -1.0]), view(pitch, yaw)), "{yaw} {pitch}");
        }
        // Точка по оси взгляда остаётся на ней при любом поле зрения.
        let turn = camera_turn(40.0, 10.0);
        let at = hand_to_world([0.0, 0.0, -2.0], [1.0, 2.0, 3.0], turn, 110.0);
        assert!(close(at, anchor::add([1.0, 2.0, 3.0], view(10.0, 40.0), 2.0)));
        assert!((icon(1080.0, 90.0, 10.0) - 54.0).abs() < 1.0e-9);
        assert_eq!(icon(1080.0, 90.0, -3.0), 0.0);
    }

    #[test]
    fn hands_mirror_and_the_cube_floats_above_the_staff() {
        let (_, right) = pieces(in_hand(true, 0.0, 0.0, None), 0.0, 0.0, None);
        let (_, left) = pieces(in_hand(false, 0.0, 0.0, None), 0.0, 0.0, None);
        assert!(close(right, [-left[0], left[1], left[2]]), "{right:?} {left:?}");
        assert!(right[2] < -0.3, "кубик перед камерой: {right:?}");
        let (closed, _) = pieces(Place::new([0.5; 3]), 0.0, 0.0, None);
        assert_eq!(closed.len(), 6);
        let (open, _) = pieces(Place::new([0.5; 3]), 1.0, 1.0, None);
        assert_eq!(open.len(), 8);
        // Модель без поворота встаёт в свою клетку.
        assert_eq!(closed[0].1.matrix(), [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0]);
    }

    #[test]
    fn item_is_epic_and_uses_the_renderer() {
        let item: Value = from_str(include_str!("../data/physblock_aeronautics/horizon/item/creative_physics_staff.json")).unwrap();
        assert_eq!(item["components"]["minecraft:rarity"], "epic");
        assert_eq!(item["components"]["minecraft:max_stack_size"], 1);
        let look: Value = from_str(include_str!("../assets/physblock_aeronautics/items/creative_physics_staff.json")).unwrap();
        assert_eq!(look["model"]["model"]["type"], RENDERER);
        assert_eq!(look["model"]["base"], BASE);
    }
}
