//! Пусковая установка вантуза у игрока: вантузы и верёвка в мире, установка в руке, отдача,
//! удар по вантузу.
//!
//! Перенесено из Simulated (MIT): `LaunchedPlungerEntityRenderer`, `PlungerLauncherItemRenderer`;
//! движение руки — `ShootableGadgetRenderHandler` Create (MIT).

use crate::anchor::{self, Q, V};
use crate::linked_typewriter::lock;
use crate::physics_staff::cell;
use crate::plunger::{self, HALF, News, STEM, Shot, Shown};
use crate::spring;
use crate::staff_client::{Place, X, Y, Z, camera_turn, hand_to_world, stand, turn_of, view};
use mod_api::{
    CameraType, ClickInput, ClientHost, CrosshairTarget, Direction, Hand, Identifier, ItemStack, LevelRef, LightCoords, LightLayer, LivingRef, ModelInstance, ModelRef, Overlay, ParticleKey, ParticleOptions, Registrar,
    SpecialModelPart, SubmitCustomGeometryEvent, Tag,
};
use physblock::api::{bodies, draw, rays};
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex, OnceLock};

const GUN: &str = "simulated:item/plunger_launcher/item";
const BODY: &str = "simulated:item/plunger_launcher/plunger_tether";
const SPOOL: &str = "simulated:item/plunger_launcher/tether_spool";
const JOINT: &str = "simulated:item/plunger_launcher/spool_joint";
const ROPE: &str = "simulated:block/rope/rope";
const RENDERER: &str = "physblock_aeronautics:plunger_launcher";

static AIR: OnceLock<ParticleKey> = OnceLock::new();

pub fn register(r: &mut dyn Registrar) {
    for name in [GUN, BODY, SPOOL, JOINT, ROPE] {
        draw::load_model(name);
    }
    let _ = AIR.set(r.particle_key("physblock:air_shot"));
}

pub fn renderers(e: &mut mod_api::RegisterSpecialModelRendererEvent<'_>) {
    e.renderers.register(RENDERER.into(), Arc::new(Model));
}

// ───────────────────────── состояние ─────────────────────────

/// Вантуз сейчас и тиком раньше.
#[derive(Clone, Debug)]
struct Seen {
    was: Shown,
    now: Shown,
}

#[derive(Clone, Copy, Debug, Default)]
struct Kick {
    now: f64,
    before: f64,
    /// Не разыгрывать доставание предмета, пока он в руке.
    still: bool,
}

impl Kick {
    fn at(self, partial: f32) -> f64 {
        self.before + (self.now - self.before) * f64::from(partial)
    }
}

#[derive(Default)]
struct Client {
    seen: HashMap<i32, Seen>,
    fresh: Option<News>,
    shots: Vec<Shot>,
    /// Правая и левая рука.
    kicks: [Kick; 2],
    /// Перезарядка после пары, а не пауза между двумя выстрелами.
    reload: bool,
    focus: Option<V>,
    level: Option<LevelRef>,
}

static CLIENT: LazyLock<Mutex<Client>> = LazyLock::new(Default::default);

pub fn news(n: News) {
    lock(&CLIENT).fresh = Some(n);
}

pub fn shot(s: Shot) {
    lock(&CLIENT).shots.push(s);
}

fn side(host: &dyn ClientHost, hand: Hand) -> usize {
    usize::from((hand == Hand::Main) == host.gui_options().main_hand_left)
}

pub fn keep_still(host: &dyn ClientHost, hand: Hand) {
    let side = side(host, hand);
    lock(&CLIENT).kicks[side].still = true;
}

/// Новый тик: прежнее становится прошлым, свежий список — нынешним.
fn advance(seen: &mut HashMap<i32, Seen>, fresh: Option<News>) {
    for s in seen.values_mut() {
        s.was = s.now.clone();
        s.now.age += 1;
        if s.now.face().is_some() {
            s.now.held = (s.now.held + 1).min(20);
        }
    }
    let Some(news) = fresh else { return };
    seen.retain(|id, _| news.list.iter().any(|n| n.id == *id));
    for n in news.list {
        let was = seen.get(&n.id).map_or_else(|| n.clone(), |s| s.was.clone());
        seen.insert(n.id, Seen { was, now: n });
    }
}

pub fn client_tick(host: &mut dyn ClientHost) {
    let Some(player) = host.local_player() else {
        *lock(&CLIENT) = Client::default();
        return;
    };
    let held = [Hand::Main, Hand::Off].map(|h| plunger::hand_of(&*host, player, h).is_some());
    let sides = [Hand::Main, Hand::Off].map(|h| side(&*host, h));
    let level = player.entity().level(&*host);
    let (shots, focus) = {
        let mut c = lock(&CLIENT);
        // В другом измерении прежних вантузов нет, а список придёт, только если там есть свои.
        if c.level != level {
            c.level = level;
            c.seen.clear();
        }
        let fresh = c.fresh.take();
        advance(&mut c.seen, fresh);
        for (i, k) in sides.into_iter().enumerate() {
            let kick = &mut c.kicks[k];
            kick.before = kick.now;
            kick.now *= 0.8;
            kick.still &= held[i];
        }
        let shots = std::mem::take(&mut c.shots);
        for s in &shots {
            let k = sides[usize::from(!s.main)];
            c.kicks[k] = Kick { now: 0.2, before: 0.2, still: false };
            c.reload = s.linked;
        }
        (shots, c.focus)
    };
    let (Some(&air), Some(look)) = (AIR.get(), player.entity().view_vector(&*host)) else { return };
    let Some(from) = focus.or_else(|| player.entity().eye_position(&*host)) else { return };
    for _ in shots {
        let mut i = 0.0;
        while i < crate::gas_fx::rand() * 4.0 {
            let v = std::array::from_fn(|k| look[k] + (crate::gas_fx::rand() - 0.5) * 0.5);
            host.add_particle(&ParticleOptions::simple(air), from, v);
            i += 1.0;
        }
    }
}

// ───────────────────────── удар ─────────────────────────

/// Где луч входит в коробку: доля пути от `from` до `to`.
fn enters(from: V, to: V, middle: V, half: f64) -> Option<f64> {
    let (mut near, mut far) = (0.0f64, 1.0f64);
    for i in 0..3 {
        let way = to[i] - from[i];
        let (a, b) = (middle[i] - half - from[i], middle[i] + half - from[i]);
        if way.abs() < 1.0e-12 {
            if a > 0.0 || b < 0.0 {
                return None;
            }
            continue;
        }
        let (a, b) = (a / way, b / way);
        near = near.max(a.min(b));
        far = far.min(a.max(b));
    }
    (near <= far).then_some(near)
}

/// Удар сбивает вантуз, а установкой в руке блоки не ломают (`canAttackBlock`).
pub fn clicks(host: &mut dyn ClientHost, e: &mut mod_api::ClientClickInputEvent) -> Option<ClickInput> {
    if e.vanilla.attack_clicks == 0 && !e.vanilla.attack_down {
        return None;
    }
    let calm = ClickInput { attack_clicks: 0, attack_down: false, ..e.vanilla };
    let player = host.local_player()?;
    let ent = player.entity();
    if e.vanilla.attack_clicks > 0
        && !e.held_repeat
        && let (Some(eye), Some(look), Some(level)) = (ent.eye_position(&*host), ent.view_vector(&*host), ent.level(&*host))
    {
        let reach = LivingRef::new(ent).attribute_value(&*host, "minecraft:entity_interaction_range").unwrap_or(3.0);
        let to = anchor::add(eye, look, reach);
        let wall = rays::seen(&*host, level, eye, to, false).map_or(1.0, |h| h.distance / reach);
        let seen: Vec<Seen> = lock(&CLIENT).seen.values().cloned().collect();
        let hit = seen.iter().filter_map(|s| Some((enters(eye, to, stance(s, 1.0)?.at, HALF)?, s.now.id))).filter(|(d, _)| *d <= wall).min_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((_, id)) = hit {
            plunger::knock(host, id);
            return Some(calm);
        }
    }
    let gun = plunger::hand_of(&*host, player, Hand::Main).is_some();
    (gun && !matches!(host.crosshair_target(), Some(CrosshairTarget::Entity { .. }))).then_some(calm)
}

// ───────────────────────── вантуз в мире ─────────────────────────

/// Как вантуз стоит в мире: место, нормаль, поворот «+Y — от стены», перпендикуляр катушки.
#[derive(Clone, Copy, Debug)]
struct Stance {
    at: V,
    normal: V,
    turn: Q,
    perpendicular: Option<V>,
}

impl Stance {
    fn knot(&self) -> V {
        anchor::add(self.at, self.normal, STEM)
    }
}

/// `dir.getOpposite()` полёта: +Y модели смотрит назад.
fn flying(speed: V) -> (V, Q) {
    let flat = speed[0].hypot(speed[2]);
    let (yaw, pitch) = (speed[0].atan2(speed[2]).to_degrees(), speed[1].atan2(flat).to_degrees());
    let p = Place::new([0.0; 3]).spin(Y, yaw - 90.0).spin(Z, pitch).spin(Z, 90.0);
    (anchor::turned(p.turn, Y), p.turn)
}

fn stance(s: &Seen, partial: f32) -> Option<Stance> {
    let (now, speed) = s.now.place()?;
    let (was, old) = s.was.place()?;
    let part = f64::from(partial);
    let shown = |at: V| bodies::shown_frame(at, partial);
    let (a, b) = (shown(was), shown(now));
    let at = anchor::add(a, anchor::add(b, a, -1.0), part);
    let Some(face) = s.now.face() else {
        let (normal, turn) = flying(anchor::add(old, anchor::add(speed, old, -1.0), part));
        return Some(Stance { at, normal, turn, perpendicular: None });
    };
    let normal = spring::step(face).map(f64::from);
    let body = turn_of(cell(anchor::add(now, normal, -0.5)), partial);
    let side = if matches!(face, Direction::Up | Direction::Down) { [0.0, 0.0, -1.0] } else { Y };
    Some(Stance {
        at,
        normal: anchor::turned(body, normal),
        turn: anchor::product(body, crate::docking_connector::upright(face)),
        perpendicular: Some(anchor::turned(body, side)),
    })
}

/// Поворот катушки к верёвке, градусы.
fn spool(s: &Stance, target: V) -> f64 {
    let Some(p) = s.perpendicular else { return 0.0 };
    let way = anchor::add(target, s.knot(), -1.0);
    if anchor::length(way) < 1.0e-9 {
        return 0.0;
    }
    anchor::dot(anchor::cross(p, way), s.normal).atan2(anchor::dot(p, way)).to_degrees() + 90.0
}

/// Детали вантуза относительно его места: тело, шарнир, катушка.
fn pieces(turn: Q, angle: f64, long: f64) -> [(&'static str, Place); 3] {
    let body = Place { turn, at: [0.0; 3], size: 1.0 }.spin(X, -90.0).grow(1.75).shift([0.0, 0.0, 2.5 / 16.0]).spin(Z, 90.0);
    let joint = body.spin(Z, angle);
    [(BODY, body), (JOINT, joint), (SPOOL, joint.shift([0.0, 0.0, 3.0 / 16.0]).spin(X, long * 90.0 * 2.6))]
}

/// Точки верёвки: первые две секунды она извивается, прилипнув — быстро успокаивается.
fn cable(from: V, to: V, long: f64, time: f64, age: f64, held: f64) -> Vec<V> {
    let way = anchor::add(to, from, -1.0);
    let size = anchor::length(way);
    if size < 1.0e-6 {
        return Vec::new();
    }
    let free = way.map(|v| 1.0 - (v / size).abs());
    let fade = (1.0 - age / 40.0 - held / 8.0).max(0.0);
    let mut out = vec![from];
    if long < 1000.0 {
        // У спокойной верёвки хватает звеньев в целый блок: так ложится и её рисунок.
        let step = if fade > 0.0 { 0.5 } else { 1.0 };
        let mut j = if fade > 0.0 { 0.01 } else { 1.0 };
        while j < long {
            let share = j / long;
            let t = time / 10.0;
            let wave = [
                (t + j).cos() * free[0] + 2.0 * (t + j / 4.0).sin() * free[0],
                (t + j).cos() * free[1] + (t + j / 4.0).sin() * free[1],
                (t + j / 2.0).cos() * free[2] + (t + j / 4.0).sin() * free[2],
            ];
            let strength = fade * (1.0 - (2.0 * share - 1.0).powi(2));
            out.push(anchor::add(anchor::add(from, way, share), wave, -strength));
            j += step;
        }
    }
    out.push(to);
    out
}

/// Звено верёвки: модель шириной 3/16, у вантуза верёвка тоньше — 2/16.
fn link(a: V, b: V) -> Option<(V, [f32; 12])> {
    let way = anchor::add(b, a, -1.0);
    let long = anchor::length(way);
    if long < 1.0e-3 {
        return None;
    }
    let dir = anchor::times(way, 1.0 / long);
    let turn = if dir[1] < -0.15 { anchor::product(arc_to([0.0, -1.0, 0.0], dir), anchor::from_arc([0.0, 0.0, std::f64::consts::PI])) } else { arc_to(Y, dir) };
    let axes = [(X, 2.0 / 3.0), (Y, long), (Z, 2.0 / 3.0)].map(|(v, k)| anchor::times(anchor::turned(turn, v), k));
    let corner = anchor::add(anchor::add(a, axes[0], -0.5), axes[2], -0.5);
    let mut out = [0.0; 12];
    for (k, v) in axes.iter().enumerate() {
        for r in 0..3 {
            out[r * 4 + k] = v[r] as f32;
        }
    }
    Some((corner, out))
}

/// Кратчайший поворот между единичными векторами (не противоположными).
fn arc_to(from: V, to: V) -> Q {
    let c = anchor::cross(from, to);
    let w = 1.0 + anchor::dot(from, to);
    let size = (anchor::dot(c, c) + w * w).sqrt();
    [c[0] / size, c[1] / size, c[2] / size, w / size]
}

fn light_at(host: &dyn ClientHost, at: V) -> LightCoords {
    let Some(level) = host.local_player().and_then(|p| p.entity().level(host)) else { return LightCoords::FULL_BRIGHT };
    let read = |layer| level.brightness(host, layer, cell(at)).unwrap_or(15).clamp(0, 15) as u8;
    LightCoords::new(read(LightLayer::Block), read(LightLayer::Sky)).unwrap_or(LightCoords::FULL_BRIGHT)
}

/// Конец верёвки у стрелка: ствол от первого лица, иначе — руки.
fn owner_end(host: &dyn ClientHost, who: u128, partial: f32) -> Option<V> {
    let player = host.player(who)?;
    let ent = player.entity();
    let own = host.local_player().is_some_and(|p| p.uuid() == who);
    if own && host.camera_type() == CameraType::FirstPerson {
        let focus = lock(&CLIENT).focus;
        return focus.or_else(|| ent.eye_position(host));
    }
    let feet = ent.position_at(host, partial)?;
    let look = ent.view_vector(host)?;
    let (head, pitch) = ((-look[0]).atan2(look[2]).to_degrees(), (-look[1]).clamp(-1.0, 1.0).asin().to_degrees());
    let body = match host.local_body_yaw().filter(|_| own) {
        Some([a, b]) => f64::from(a) + f64::from(turn_between(a, b) * partial),
        None => ent.body_yaw(host).map_or(head, f64::from),
    };
    Some(anchor::add(feet, hands(head, body, pitch), 1.0))
}

fn turn_between(a: f32, b: f32) -> f32 {
    (b - a + 180.0).rem_euclid(360.0) - 180.0
}

/// Где у человека установка: перед грудью; когда он смотрит вниз — сбоку от тела.
fn hands(head: f64, body: f64, pitch: f64) -> V {
    let down = (pitch / 90.0).abs();
    let yaw = head + down * f64::from(turn_between(head as f32, body as f32));
    let at = anchor::add([0.0, 1.28, 0.0], view(pitch, yaw), 0.875);
    anchor::add(at, view(0.0, yaw + 90.0), 0.325 * down)
}

pub fn render(host: &dyn ClientHost, e: &mut SubmitCustomGeometryEvent<'_>) {
    let partial = e.view.partial_tick;
    let seen = lock(&CLIENT).seen.clone();
    if seen.is_empty() {
        return;
    }
    let model = |name: &str| -> Option<ModelRef> { Identifier::parse(name).ok().and_then(|id| host.render_assets().model(&id).ok()) };
    let mut parts: HashMap<&str, Vec<ModelInstance>> = HashMap::new();
    for s in seen.values() {
        let Some(own) = stance(s, partial) else { continue };
        let mate = seen.get(&s.now.other).and_then(|o| stance(o, partial)).map(|o| o.knot());
        let alone = mate.is_none();
        let target = mate.or_else(|| s.now.who().filter(|_| s.now.other < 0).and_then(|who| owner_end(host, who, partial)));
        let knot = own.knot();
        let light = light_at(host, own.at);
        let (angle, long) = target.map_or((0.0, 0.0), |t| (spool(&own, t), spring::distance(knot, t)));
        for (name, place) in pieces(own.turn, angle, long) {
            parts.entry(name).or_default().push(ModelInstance::new(own.at, place.bare(), u32::MAX, light, Overlay::NONE));
        }
        if let Some(to) = target.filter(|_| alone || s.now.first()) {
            let age = f64::from(s.now.age) + f64::from(partial);
            let held = if s.now.held > 0 { f64::from(s.now.held) + f64::from(partial) } else { 0.0 };
            // `getAnimationOffset`: у каждой верёвки свой сдвиг волны.
            let time = age + f64::from(s.now.id % 97) * 7.3;
            for w in cable(knot, to, spring::distance(own.at, to), time, age, held).windows(2) {
                if let Some((corner, t)) = link(w[0], w[1]) {
                    parts.entry(ROPE).or_default().push(ModelInstance::new(corner, t, u32::MAX, light_at(host, w[0]), Overlay::NONE));
                }
            }
        }
    }
    for (name, list) in parts {
        if let Some(model) = model(name) {
            let _ = e.draw.draw_model_instances(model, &list);
        }
    }
}

// ───────────────────────── в руке ─────────────────────────

/// Ванильный взмах и отдача (`onRenderHand`), потом сдвиг модели из её `display`.
fn in_hand(right: bool, equip: f64, swing: f64, recoil: f64) -> Place {
    use std::f64::consts::PI;
    let flip = if right { 1.0 } else { -1.0 };
    let root = swing.sqrt();
    let (f2, f3, f4) = (-0.3 * (root * PI).sin(), 0.4 * (root * 2.0 * PI).sin(), -0.4 * (swing * PI).sin());
    let (f5, f6) = ((swing * swing * PI).sin(), (root * PI).sin());
    Place::new([flip * (f2 + 0.64 - 0.1), f3 - 0.4 - equip * 0.6, f4 - 0.72 - 0.1 + recoil])
        .spin(Y, flip * f6 * 70.0)
        .spin(Z, flip * f5 * -20.0)
        .shift([flip * -0.1, 0.05, 0.14])
        .spin(X, recoil * 80.0)
        .shift([flip * 1.13 / 16.0, 3.2 / 16.0, 1.13 / 16.0])
}

fn gun(start: Place) -> Place {
    start.grow(0.8).shift([0.0, 0.0, 0.15])
}

/// Насколько вантуз ещё не въехал на место во время перезарядки.
fn slide(cooldown: f64, first: bool, reload: bool) -> f64 {
    if !reload || cooldown <= 0.0 {
        return 0.0;
    }
    ((cooldown - if first { 0.1 } else { 0.3 }) / 0.3).clamp(0.0, 1.0).powi(3) / 12.0
}

/// Сколько вантузов видно в стволах: (правый, левый).
fn loaded(cooldown: f64, waiting: bool) -> [bool; 2] {
    let right = cooldown <= 0.6 || waiting;
    [right, right && !waiting && cooldown <= 0.4]
}

/// Вантузы в стволах установки `gun`.
fn charges(gun: Place, cooldown: f64, waiting: bool, reload: bool) -> Vec<(&'static str, Place)> {
    let mut out = Vec::new();
    for (first, shown) in [false, true].into_iter().zip(loaded(cooldown, waiting)) {
        if shown {
            let at = gun.shift([if first { -2.0 } else { 2.0 } / 16.0, -1.0 / 16.0, -5.0 / 16.0 - slide(cooldown, first, reload)]);
            out.extend([(BODY, at), (JOINT, at), (SPOOL, at.shift([0.0, 0.0, 3.0 / 16.0]))]);
        }
    }
    out
}

/// Нарисовать установку в руке; `true` — ванильный предмет не нужен.
pub fn hand(host: &dyn ClientHost, e: &mut mod_api::RenderHandEvent<'_, '_>) -> bool {
    let render = &*e.render;
    if !plunger::is_launcher(host, render.stack) {
        return false;
    }
    let (Some(camera), Some(player)) = (host.camera(), host.local_player()) else { return false };
    let who = player.uuid();
    let side = side(host, render.hand);
    let partial = render.partial;
    let (kick, waiting, reload) = {
        let c = lock(&CLIENT);
        (c.kicks[side], c.seen.values().any(|s| s.now.other < 0 && s.now.who() == Some(who)), c.reload)
    };
    let recoil = kick.at(partial);
    let equip = if recoil > 0.01 || kick.still { 0.0 } else { f64::from(render.equip) };
    let start = gun(in_hand(side == 0, equip, f64::from(render.swing), recoil));
    let cooldown = f64::from(host.local_held_cooldown_percent(render.hand).unwrap_or(0.0));
    let tip = start.shift([2.0 / 16.0, -1.0 / 16.0, -4.0 / 16.0]).at;
    let turn = camera_turn(f64::from(camera.yaw), f64::from(camera.pitch));
    lock(&CLIENT).focus = Some(hand_to_world(tip, camera.position, turn, f64::from(camera.fov_degrees)));
    let parts = std::iter::once((GUN, start.shift([-0.5; 3]))).chain(charges(start, cooldown, waiting, reload));
    for (name, place) in parts {
        let Some(model) = Identifier::parse(name).ok().and_then(|id| host.render_assets().model(&id).ok()) else { continue };
        e.draw.push();
        stand(&mut *e.draw, place);
        let _ = e.draw.model(model, u32::MAX);
        e.draw.pop();
    }
    true
}

/// Не от первого лица: установка с обоими вантузами.
struct Model;

impl mod_api::SpecialModelRenderer for Model {
    fn extract(&self, _: &dyn ClientHost, _: &ItemStack, _: &Tag) -> Result<Vec<SpecialModelPart>, String> {
        let gun = gun(Place::new([0.5; 3]));
        let parts = std::iter::once((GUN, gun.shift([-0.5; 3]))).chain(charges(gun, 0.0, false, false));
        Ok(parts.map(|(name, p)| SpecialModelPart::new(name).with_transform(p.bare())).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mod_api::serde_json::{Value, from_str};

    fn close(a: V, b: V) -> bool {
        spring::distance(a, b) < 1.0e-6
    }

    fn apply(m: [f32; 12], v: V) -> V {
        std::array::from_fn(|r| (0..3).map(|k| f64::from(m[r * 4 + k]) * v[k]).sum::<f64>() + f64::from(m[r * 4 + 3]))
    }

    #[test]
    fn plunger_flies_bowl_first() {
        for speed in [[1.0, 0.0, 0.0], [0.0, 0.0, -2.0], [0.3, -0.8, 0.5], [0.0, 1.0, 0.0]] {
            let (normal, turn) = flying(speed);
            let want = anchor::times(speed, -1.0 / anchor::length(speed));
            assert!(close(normal, want), "{speed:?} {normal:?}");
            // Чаша модели смотрит в −Z, катушка — назад.
            let [body, _, spool] = pieces(turn, 0.0, 0.0);
            let bowl = apply(body.1.bare(), [0.0, 0.0, -3.0 / 16.0]);
            assert!(anchor::dot(bowl, want) < 0.0 && anchor::dot(spool.1.at, want) > 0.5, "{speed:?}");
        }
    }

    #[test]
    fn stuck_plunger_touches_the_wall_and_ties_at_the_spool() {
        for d in spring::SIDES {
            let normal = spring::step(d).map(f64::from);
            let [body, _, spool] = pieces(crate::docking_connector::upright(d), 30.0, 2.0);
            let rim = anchor::dot(apply(body.1.bare(), [0.0, 0.0, -3.0 / 16.0]), normal);
            assert!((rim + 0.0546875).abs() < 1.0e-6, "{d:?} {rim}");
            assert!((anchor::dot(spool.1.at, normal) - STEM).abs() < 0.01, "{d:?}");
        }
    }

    #[test]
    fn spool_looks_at_the_rope() {
        for d in spring::SIDES {
            let normal = spring::step(d).map(f64::from);
            let side = if matches!(d, Direction::Up | Direction::Down) { [0.0, 0.0, -1.0] } else { Y };
            let s = Stance { at: [0.0; 3], normal, turn: crate::docking_connector::upright(d), perpendicular: Some(side) };
            // Верёвка уходит вбок: ось катушки (X модели) всегда поперёк неё.
            for k in 0..8 {
                let out = anchor::turned(anchor::from_arc(anchor::times(normal, f64::from(k) * 0.7)), side);
                let target = anchor::add(s.knot(), out, 5.0);
                let [_, joint, _] = pieces(s.turn, spool(&s, target), 0.0);
                assert!(anchor::dot(anchor::turned(joint.1.turn, X), out).abs() < 1.0e-6, "{d:?} {k}");
            }
            assert_eq!(spool(&s, s.knot()), 0.0);
        }
    }

    #[test]
    fn cable_wriggles_then_settles() {
        let (a, b) = ([0.0; 3], [10.0, 0.0, 0.0]);
        let loose = cable(a, b, 10.0, 3.0, 3.0, 0.0);
        assert_eq!((loose[0], *loose.last().unwrap()), (a, b));
        assert!(loose.len() > 20 && loose.iter().any(|p| p[1].abs() > 0.3));
        // Вдоль самой верёвки волны нет.
        assert!(loose.windows(2).all(|w| w[1][0] > w[0][0]));
        for calm in [cable(a, b, 10.0, 3.0, 50.0, 0.0), cable(a, b, 10.0, 3.0, 3.0, 8.0)] {
            assert_eq!(calm.len(), 11);
            assert!(calm.iter().all(|p| p[1] == 0.0 && p[2] == 0.0));
        }
        assert!(cable(a, a, 0.0, 0.0, 0.0, 0.0).is_empty());
        assert_eq!(cable(a, [2000.0, 0.0, 0.0], 2000.0, 0.0, 0.0, 0.0).len(), 2);
    }

    #[test]
    fn links_span_between_their_ends() {
        for b in [[1.0, 0.0, 0.0], [0.0, 2.0, 0.0], [0.0, -2.0, 0.0], [0.4, -0.9, 0.3]] {
            let a = [5.0, 6.0, 7.0];
            let end = anchor::add(a, b, 1.0);
            let (corner, m) = link(a, end).unwrap();
            assert!(close(anchor::add(corner, apply(m, [0.5, 0.0, 0.5]), 1.0), a), "{b:?}");
            let far = anchor::add(corner, apply(m, [0.5, 1.0, 0.5]), 1.0);
            assert!(spring::distance(far, end) < 1.0e-5, "{b:?} {far:?}");
        }
        assert!(link([1.0; 3], [1.0; 3]).is_none());
    }

    #[test]
    fn a_blow_hits_only_what_is_in_the_way() {
        let (a, b) = ([0.0; 3], [4.0, 0.0, 0.0]);
        assert!((enters(a, b, [2.0, 0.1, 0.0], HALF).unwrap() - 1.75 / 4.0).abs() < 1.0e-9);
        assert_eq!(enters(a, b, [2.0, 0.5, 0.0], HALF), None);
        assert_eq!(enters(a, b, [5.0, 0.0, 0.0], HALF), None);
        assert_eq!(enters(a, b, [0.0; 3], HALF), Some(0.0));
        assert_eq!(enters(a, b, [-2.0, 0.0, 0.0], HALF), None);
    }

    #[test]
    fn barrels_empty_and_fill_one_by_one() {
        assert_eq!([loaded(0.0, false), loaded(0.5, false), loaded(0.9, false), loaded(0.9, true), loaded(0.0, true)], [[true, true], [true, false], [false, false], [true, false], [true, false]]);
        assert_eq!((slide(0.3, false, true), slide(0.1, true, true), slide(0.6, false, false)), (0.0, 0.0, 0.0));
        assert!((slide(0.6, false, true) - 1.0 / 12.0).abs() < 1.0e-9);
        assert_eq!(charges(Place::new([0.0; 3]), 0.0, false, false).len(), 6);
    }

    #[test]
    fn hands_mirror_and_recoil_moves_back() {
        let (r, l) = (in_hand(true, 0.0, 0.0, 0.0).at, in_hand(false, 0.0, 0.0, 0.0).at);
        assert!((r[0] + l[0]).abs() < 1.0e-9 && r[0] > 0.0 && close([0.0, r[1], r[2]], [0.0, l[1], l[2]]));
        assert!(in_hand(true, 0.0, 0.0, 0.2).at[2] > r[2]);
        // Взгляд прямо — перед грудью, вниз — сбоку от тела.
        assert!(close(hands(0.0, 40.0, 0.0), [0.0, 1.28, 0.875]));
        assert!(close(hands(30.0, 0.0, 90.0), [-0.325, 0.405, 0.0]));
    }

    #[test]
    fn news_move_smoothly_and_vanish() {
        let one = |x: f64, id: i32| Shown { id, other: -1, at: vec![x, 0.0, 0.0], speed: vec![1.0, 0.0, 0.0], owner: vec![0, 7], ..Shown::default() };
        let mut seen = HashMap::new();
        advance(&mut seen, Some(News { list: vec![one(1.0, 1), one(5.0, 2)] }));
        assert_eq!((seen[&1].was.at[0], seen[&1].now.at[0]), (1.0, 1.0));
        advance(&mut seen, Some(News { list: vec![one(2.0, 1)] }));
        assert_eq!((seen.len(), seen[&1].was.at[0], seen[&1].now.at[0]), (1, 1.0, 2.0));
        advance(&mut seen, None);
        assert_eq!((seen[&1].was.at[0], seen[&1].now.at[0], seen[&1].now.age), (2.0, 2.0, 1));
    }

    #[test]
    fn item_and_recipe_are_the_original_ones() {
        let item: Value = from_str(include_str!("../data/physblock_aeronautics/horizon/item/plunger_launcher.json")).unwrap();
        assert_eq!((item["components"]["minecraft:max_damage"].as_i64(), item["components"]["minecraft:max_stack_size"].as_i64()), (Some(200), Some(1)));
        let look: Value = from_str(include_str!("../assets/physblock_aeronautics/items/plunger_launcher.json")).unwrap();
        assert_eq!(look["model"]["model"]["type"], RENDERER);
        assert_eq!(look["model"]["base"], GUN);
        let recipe: Value = from_str(include_str!("../data/physblock_aeronautics/recipe/mechanical_crafting/plunger_launcher.json")).unwrap();
        assert_eq!(recipe["result"]["id"], plunger::ID);
        let goal: Value = from_str(include_str!("../data/physblock_aeronautics/advancement/stuck_together.json")).unwrap();
        assert_eq!(goal["criteria"]["0"]["trigger"], "minecraft:inventory_changed");
    }
}
