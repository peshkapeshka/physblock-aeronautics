//! Винтовой и гироскопический винтовой подшипники: крутят постройку из парусов, та даёт тягу и
//! гонит воздух. Гироскопический наклоняет ось к вертикали. Поведение — как у
//! `PropellerBearingBlockEntity` и `GyroscopicPropellerBearingBlockEntity` Create Aeronautics (MIT).

use crate::slowdown::{self, Slowdown};
use mod_api::{
    BlockEntityClientTickEvent, BlockEntityClientTicksEvent, BlockEntityPart, BlockEntitySubmitEvent, BlockEntityTickEvent, BlockEntityTickReply, BlockEntityTicksEvent,
    BlockEntityUpdateTagEvent, BlockPart, BlockState, ClientHost, Compound, Direction, Host, InteractionResult, Registrar, ServerHost, SoundPlay, SoundRef, SoundSource, SoundState, Tag,
};
use physblock::api::airflow::{self, Flow, Layer, Look};
use physblock::api::bearings::{self, Turning};
use physblock::api::bodies::{self, Bodies};
use physblock::api::kinetics::{self, KineticBlock};
use physblock::api::values::{self, Modes};
use physblock::api::{State, draw, goggles};
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

const PLAIN: &str = "physblock_aeronautics:propeller_bearing";
const GYRO: &str = "physblock_aeronautics:gyroscopic_propeller_bearing";
const PLATE: &str = "aeronautics:block/propeller_bearing/bearing_plate";
const GYRO_PLATE: &str = "aeronautics:block/gyroscopic_propeller_bearing/metal_bearing_plate";
const HEAD: &str = "aeronautics:block/gyroscopic_propeller_bearing/piston_head";
const POLE: &str = "aeronautics:block/gyroscopic_propeller_bearing/piston_pole";
/// Тяга и поток на 1 об/мин: с ними растут паруса в степени 1.5 и 0.5.
const THRUST: f64 = 0.2;
const AIRFLOW: f64 = 0.05;
const IMPACT: f64 = 2.0;
const MIN_SAILS: usize = 2;
/// Наибольший наклон оси и насколько он меняется за тик.
const CONE: f64 = 12.0;
const TILT_STEP: f64 = 0.05;
/// Градусов за тик на 1 об/мин.
const STEP: f64 = 0.3;
const MAX_SHOWN: usize = 512;

const SPEED: &str = "RotationSpeed";
const FORCE: &str = "PbThrust";
const SAILS: &str = "PbSails";

type Pos = [i32; 3];
type V = [f64; 3];

fn dot(a: V, b: V) -> f64 {
    (0..3).map(|i| a[i] * b[i]).sum()
}

fn cross(a: V, b: V) -> V {
    std::array::from_fn(|i| a[(i + 1) % 3] * b[(i + 2) % 3] - a[(i + 2) % 3] * b[(i + 1) % 3])
}

fn unit(v: V) -> V {
    let n = dot(v, v).sqrt();
    if n > 1e-9 { v.map(|c| c / n) } else { v }
}

fn add(a: V, b: V, k: f64) -> V {
    std::array::from_fn(|i| a[i] + b[i] * k)
}

fn normal(side: Direction) -> Pos {
    match side {
        Direction::Down => [0, -1, 0],
        Direction::Up => [0, 1, 0],
        Direction::North => [0, 0, -1],
        Direction::South => [0, 0, 1],
        Direction::West => [-1, 0, 0],
        Direction::East => [1, 0, 0],
    }
}

/// Кратчайший поворот от `a` к `b` (единичные).
fn arc(a: V, b: V) -> [f64; 4] {
    let (c, w) = (cross(a, b), 1.0 + dot(a, b));
    let n = (dot(c, c) + w * w).sqrt();
    if n < 1e-9 { [0.0, 0.0, 0.0, 1.0] } else { [c[0] / n, c[1] / n, c[2] / n, w / n] }
}

fn turn(q: [f64; 4], v: V) -> V {
    let u = [q[0], q[1], q[2]];
    let t = cross(u, v).map(|c| c * 2.0);
    add(add(v, t, q[3]), cross(u, t), 1.0)
}

/// Не дальше `CONE` градусов от оси; направление назад — тоже к ближайшему краю.
fn into_cone(v: V, axis: V) -> V {
    let along = dot(v, axis);
    // Запас 1 % сглаживает поворот, когда вертикаль почти против оси.
    let side = (dot(v, v) * 1.01 - along * along).max(0.0).sqrt();
    let lift = side / CONE.to_radians().tan() - along;
    if lift < 0.0 { v } else { unit(add(v, axis, lift)) }
}

/// Шаг наклона `tilt` к `target`, приглушённому до доли `share`.
fn lean(tilt: V, target: V, axis: V, share: f64) -> V {
    let clamped = into_cone(target, axis);
    let want: V = std::array::from_fn(|i| axis[i] + (clamped[i] - axis[i]) * share);
    let gap = add(want, tilt, -1.0);
    let far = dot(gap, gap).sqrt();
    unit(if far > TILT_STEP { add(tilt, gap, TILT_STEP / far) } else { want })
}

/// Кольца парусов по слоям вдоль оси.
fn layers(sails: &[Pos], axis: Pos) -> Vec<Layer> {
    let mut found: std::collections::BTreeMap<i32, (i32, i32)> = Default::default();
    for p in sails {
        let along: i32 = (0..3).map(|i| p[i] * axis[i]).sum();
        let side = (0..3).map(|i| (p[i] - axis[i] * along).pow(2)).sum();
        let r = found.entry(along).or_insert((side, side));
        *r = (r.0.min(side), r.1.max(side));
    }
    found.into_iter().map(|(at, (a, b))| Layer { offset: f64::from(at + 1), inner: (f64::from(a).sqrt() - 0.5).max(0.0), outer: f64::from(b).sqrt() + 0.5 }).collect()
}

struct Rotor {
    gyro: bool,
    facing: Pos,
    sails: Vec<Pos>,
    layers: Vec<Layer>,
    symmetry: f64,
    /// Градусов за тик вокруг положительного конца оси.
    spin: f64,
    shaft: f64,
    slow: Option<Slowdown>,
    /// Лопасти толкают воздух, а не тянут.
    push: bool,
    tilt: V,
    thrust: f64,
    seen: u64,
}

impl Rotor {
    fn speed(&self) -> f64 {
        let spin = self.slow.as_ref().map_or(self.spin, Slowdown::thrust_speed);
        spin / STEP * f64::from(self.facing.iter().sum::<i32>()) * if self.push { -1.0 } else { 1.0 }
    }

    fn power(&self) -> f64 {
        self.sails.len() as f64
    }
}

#[derive(Default)]
struct World {
    tick: u64,
    rotors: HashMap<Pos, Rotor>,
    /// Сигнал рядом с гироскопическим: ось стоит прямо.
    powered: HashMap<Pos, bool>,
    /// Скорость из сохранения.
    saved: HashMap<Pos, f64>,
}

static WORLDS: LazyLock<Mutex<HashMap<String, World>>> = LazyLock::new(Default::default);

fn worlds() -> std::sync::MutexGuard<'static, HashMap<String, World>> {
    WORLDS.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn register(r: &mut dyn Registrar) {
    for id in [PLAIN, GYRO] {
        let kind = KineticBlock::new(id).back_shaft().stress_impact(IMPACT).register(r);
        let _ = r.block_entity_part(&kind, Bearing);
        Modes::icons("thrust", "aeronautics.scroll_option.thrust_direction")
            .mode("pull", "aeronautics.generic.pull_when_clockwise", [3, 1])
            .mode("push", "aeronautics.generic.push_when_clockwise", [4, 5])
            .register(id);
        bearings::register(id, MIN_SAILS, rotate);
        goggles::info(id, tooltip);
    }
    for m in [PLATE, GYRO_PLATE, HEAD, POLE] {
        draw::load_model(m);
    }
    bodies::on_tick(tick);
}

fn wrap(a: f64) -> f64 {
    (a + 180.0).rem_euclid(360.0) - 180.0
}

/// Тик собранного подшипника: скорость, наклон и остановка.
fn rotate(t: &mut Turning<'_>) {
    let Some(facing) = t.state.facing().map(normal) else { return };
    let mut worlds = worlds();
    let world = worlds.entry(t.dimension.to_owned()).or_default();
    let (now, saved) = (world.tick, world.saved.remove(&t.pos).unwrap_or(0.0));
    let rotor = world.rotors.entry(t.pos).or_insert_with(|| {
        crate::sky::earn(t.dimension, t.pos, "in_thrust_we_trust");
        let cells = t.cells();
        let sails: Vec<Pos> = cells.iter().filter(|c| c.sail).map(|c| c.offset).collect();
        let names: Vec<(Pos, &str)> = cells.iter().map(|c| (c.offset, State::new(&c.state).id())).collect();
        Rotor {
            gyro: t.state.id() == GYRO,
            facing,
            layers: layers(&sails, facing),
            symmetry: slowdown::symmetry(&names, facing),
            sails,
            spin: saved,
            shaft: 0.0,
            slow: None,
            push: false,
            tilt: facing.map(f64::from),
            thrust: 0.0,
            seen: now,
        }
    });
    (rotor.seen, rotor.shaft, rotor.push) = (now, t.shaft, t.state.get("thrust") == Some("push"));
    if t.stop && rotor.slow.is_none() {
        let time = 1.0 + slowdown::TIME_SCALE * rotor.power().sqrt();
        rotor.slow = Some(Slowdown::new(time, t.angle, rotor.spin, rotor.symmetry));
    }
    if let Some(slow) = &mut rotor.slow {
        let done = slow.step();
        rotor.spin = wrap(slow.angle() - t.angle);
        // Последний доворот — ровно в клетки.
        t.release = done;
    } else {
        // Большой винт разгоняется дольше.
        let k = if rotor.sails.is_empty() { 1.0 } else { (0.4 / rotor.power().sqrt()).min(1.0) };
        rotor.spin += (t.shaft * STEP - rotor.spin) * k;
    }
    t.turn = rotor.spin;
    if rotor.gyro && !t.release {
        t.tilt = arc(facing.map(f64::from), rotor.tilt);
    }
}

/// Тяга винтов на телах, наклон к вертикали и ветер.
fn tick(host: &mut dyn ServerHost, b: &mut Bodies<'_>) {
    let mut worlds = worlds();
    let Some(world) = worlds.get_mut(b.dimension) else { return };
    world.tick += 1;
    let now = world.tick;
    world.rotors.retain(|_, r| r.seen + 2 >= now);
    let gravity = b.gravity();
    for (pos, r) in &mut world.rotors {
        let middle = pos.map(|v| v as f64 + 0.5);
        let body = b.at(*pos);
        let axis = r.facing.map(f64::from);
        if r.gyro {
            // Вертикаль мира в осях тела.
            let up = body.filter(|_| gravity > 0.0).and_then(|id| {
                let v = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]].map(|a| b.direction(id, a).map(|d| d[1]));
                Some([v[0]?, v[1]?, v[2]?])
            });
            let target = up.filter(|_| world.powered.get(pos) != Some(&true)).unwrap_or(axis);
            let share = r.shaft.abs().min(1.0) * r.slow.as_ref().map_or(1.0, Slowdown::share);
            r.tilt = lean(r.tilt, target, axis, share);
        }
        let rpm = r.speed();
        if rpm.abs() <= 0.01 / STEP {
            r.thrust = 0.0;
            continue;
        }
        let force = THRUST * r.power().powf(1.5) * rpm;
        let air = AIRFLOW * r.power().sqrt() * rpm;
        let dir = if r.gyro { r.tilt } else { axis };
        let at = body.and_then(|id| b.to_world(id, middle)).unwrap_or(middle);
        let pressure = b.air_pressure(at[1]);
        r.thrust = force * pressure;
        if let Some(id) = body
            && let (Some(way), Some(along)) = (b.direction(id, dir), b.direction(id, axis))
        {
            let f = -r.thrust * share(air, dot(b.velocity(id, at), along));
            let push = way.map(|c| c * f * bodies::TICK);
            crate::forces::record(b, id, crate::forces::Group::Propulsion, at, push);
            b.push(id, push, at);
        }
        airflow::push(host, b, &Flow { pos: *pos, direction: dir, airflow: air, layers: &r.layers });
    }
}

/// Какая доля тяги остаётся на ходу: воздух, бегущий через винт сам, его разгружает.
fn share(flow: f64, along: f64) -> f64 {
    if flow.abs() <= 0.001 { 1.0 } else { ((flow + along) / flow).clamp(0.0, 1.0) }
}

fn float(data: &Compound, key: &str) -> f64 {
    match data.get(&key.into()) {
        Some(Tag::Double(v)) => f64::from_bits(*v),
        _ => 0.0,
    }
}

fn sails_of(data: &Compound) -> Vec<Pos> {
    match data.get(&SAILS.into()) {
        Some(Tag::IntArray(v)) => v.chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect(),
        _ => Vec::new(),
    }
}

/// Скорость с учётом стороны винта и воздух за ним.
fn shown_air(state: &State<'_>, facing: Pos, spin: f64, sails: usize) -> f64 {
    let sign = f64::from(facing.iter().sum::<i32>()) * if state.get("thrust") == Some("push") { -1.0 } else { 1.0 };
    AIRFLOW * (sails as f64).sqrt() * spin / STEP * sign
}

fn tooltip(host: &dyn ClientHost, target: &goggles::Target<'_>, tip: &mut goggles::Tooltip<'_>) {
    let (Some(data), Some(facing)) = (target.data(host), target.state.facing()) else { return };
    let (spin, sails) = (float(&data, SPEED), sails_of(&data).len());
    if spin.abs() <= 0.01 || sails == 0 {
        return;
    }
    let (_, name) = target.state.id().split_once(':').unwrap_or_default();
    let force = float(&data, FORCE);
    airflow::lines(host, tip, &format!("aeronautics.{name}"), force, shown_air(&target.state, normal(facing), spin, sails));
    if target.state.id() == GYRO {
        let tr = |key: &str| host.translate(key).unwrap_or_else(|| key.to_owned());
        let text = tr("aeronautics.propeller.can_lift");
        let (a, b) = text.split_once("%s").unwrap_or((&text, ""));
        let lift = tr("aeronautics.unit.kpg").replacen("%s", &format!("{:.2}", force.abs() / GRAVITY), 1);
        tip.spans(1, vec![(a.to_owned(), goggles::GRAY), (lift, goggles::AQUA), (b.to_owned(), goggles::GRAY)]);
    }
}

/// Ускорение свободного падения physblock, м/с².
const GRAVITY: f64 = 11.0;

struct Bearing;

#[mod_api::horizon_part]
impl BlockEntityPart for Bearing {
    fn block_entity_ticks(&self, _: &dyn Host, e: &mut BlockEntityTicksEvent<'_>) {
        e.ticks = true;
    }

    fn block_entity_tick(&self, host: &mut dyn ServerHost, e: &mut BlockEntityTickEvent<'_>) {
        *e.reply = BlockEntityTickReply::Unchanged;
        let dim = host.dimension().to_owned();
        let Some(level) = host.level(&dim) else { return };
        let powered = level.best_neighbor_signal(&*host, e.pos).unwrap_or(0) > 0;
        let old = float(&e.entity.nbt, SPEED);
        let (spin, thrust, sails, busy, sync) = {
            let mut worlds = worlds();
            let world = worlds.entry(dim).or_default();
            world.powered.insert(e.pos, powered);
            match world.rotors.get(&e.pos) {
                Some(r) => (r.spin, r.thrust, r.sails.clone(), r.slow.is_none(), world.tick.is_multiple_of(5)),
                None => {
                    if old != 0.0 && !world.saved.contains_key(&e.pos) && world.tick < 40 {
                        // Мир только загрузился: подшипник ещё не отозвался.
                        world.saved.insert(e.pos, old);
                        return;
                    }
                    (0.0, 0.0, Vec::new(), false, world.tick >= 40 || old == 0.0)
                }
            }
        };
        kinetics::set_stress_impact(&*host, e.pos, if busy { IMPACT * sails.len().max(MIN_SAILS) as f64 } else { 0.0 });
        let sails: Vec<i32> = sails.into_iter().take(MAX_SHOWN).flatten().collect();
        let known = matches!(e.entity.nbt.get(&SAILS.into()), Some(Tag::IntArray(v)) if v[..] == sails[..]);
        let changed = !known || (spin - old).abs() > 0.01 || (thrust - float(&e.entity.nbt, FORCE)).abs() > 0.01;
        if changed && (sync || !known) {
            e.entity.nbt.insert(SPEED.into(), Tag::Double(spin.to_bits()));
            e.entity.nbt.insert(FORCE.into(), Tag::Double(thrust.to_bits()));
            e.entity.nbt.insert(SAILS.into(), Tag::IntArray(sails.into()));
            *e.reply = BlockEntityTickReply::Changed;
            host.block_entity_sync(e.pos);
        }
    }

    fn block_entity_update_tag(&self, e: &mut BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        let mut out = Compound::default();
        for key in [SPEED, FORCE, SAILS] {
            if let Some(v) = e.entity.nbt.get(&key.into()) {
                out.insert(key.into(), v.clone());
            }
        }
        Some(out)
    }

    fn block_entity_client_ticks(&self, _: &dyn ClientHost, e: &mut BlockEntityClientTicksEvent<'_>) {
        e.ticks = true;
    }

    fn block_entity_client_tick(&self, host: &mut dyn ClientHost, e: &mut BlockEntityClientTickEvent<'_>) {
        let (sails, spin) = (sails_of(&e.entity.nbt), float(&e.entity.nbt, SPEED));
        let (Some(text), Some(q)) = (host.block_state_string(e.state), bearings::client_rotation(e.pos)) else { return };
        let state = State::new(&text);
        let (Some(facing), false) = (state.facing().map(normal), sails.is_empty() || spin.abs() <= 0.01) else { return };
        let axis = facing.map(f64::from);
        let (rings, dir) = (layers(&sails, facing), turn(q, axis));
        let flow = Flow { pos: e.pos, direction: dir, airflow: shown_air(&state, facing, spin, sails.len()), layers: &rings };
        let look = Look { amount: 0.02 * spin.abs() * sails.len() as f64, smoothing: 10.0, max: 50 };
        airflow::show(host, &flow, look, &mut || {
            // Точка на случайном парусе, в его плоскости.
            let sail = sails[(rand() * sails.len() as f64) as usize % sails.len()];
            let off: V = std::array::from_fn(|_| rand() - 0.5);
            add(add(turn(q, sail.map(f64::from)), add(off, dir, -dot(off, dir)), 1.0), axis, 1.0)
        });
        let radius = rings.iter().map(|l| l.outer).fold(0.0, f64::max);
        // Середина колец с весом по площади.
        let (sum, area) = rings.iter().fold((0.0, 0.0), |(s, w), l| {
            let a = l.outer * l.outer - l.inner * l.inner;
            (s + l.offset * a, w + a)
        });
        let at = add(e.pos.map(|v| v as f64 + 0.5), dir, if area > 0.0 { sum / area } else { 0.0 });
        SOUNDS.with_borrow_mut(|s| {
            let s = s.entry(e.pos).or_default();
            (s.idle, s.at, s.spin, s.radius) = (0, at, spin, radius);
        });
    }

    fn block_entity_submit(&self, host: &dyn ClientHost, e: &mut BlockEntitySubmitEvent<'_>) {
        let Some(text) = host.block_state_string(e.state) else { return };
        let state = State::new(&text);
        let Some(side) = state.facing() else { return };
        let (axis, gyro) = (normal(side).map(f64::from), state.id() == GYRO);
        let q = bearings::client_rotation(e.pos).unwrap_or([0.0, 0.0, 0.0, 1.0]);
        let d = &mut *e.draw;
        d.push();
        rotate_by(d, q, add([0.5; 3], axis, bearings::PIVOT));
        draw::model_up(d, if gyro { GYRO_PLATE } else { PLATE }, side);
        d.pop();
        if gyro {
            let lean = arc(axis, turn(q, axis));
            let face = arc([0.0, 1.0, 0.0], axis);
            let face = if side == Direction::Down { [1.0, 0.0, 0.0, 0.0] } else { face };
            let plate = turn(q, axis);
            for i in 0..4 {
                let (s, c) = (-90.0 * f64::from(i)).to_radians().sin_cos();
                let arm = turn(face, [c * 5.9 / 16.0, 0.0, -s * 5.9 / 16.0]);
                // Шток выдвинут до наклонённой тарелки.
                let reach = 3.0 / 16.0 - dot(arm, plate) / dot(axis, plate).max(0.1);
                let foot = add(add([0.5; 3], arm, 1.0), axis, reach);
                for (model, tilted) in [(HEAD, true), (POLE, false)] {
                    d.push();
                    d.translate(foot.map(|v| v as f32));
                    if tilted {
                        rotate_by(d, lean, [0.0; 3]);
                    }
                    rotate_by(d, face, [0.0; 3]);
                    if !tilted {
                        d.translate([0.0, 0.5 / 16.0, 0.0]);
                    }
                    d.rotate_about([0.0, 1.0, 0.0], -90.0 * i as f32, [0.0; 3]);
                    draw::model(d, model);
                    d.pop();
                }
            }
        }
        values::render(d, e.pos);
    }
}

fn rotate_by(d: &mut dyn mod_api::BlockEntityDrawContext, q: [f64; 4], pivot: V) {
    let s = (1.0 - q[3] * q[3]).max(0.0).sqrt();
    if s > 1e-6 {
        let angle = 2.0 * s.atan2(q[3]).to_degrees();
        d.rotate_about([q[0] / s, q[1] / s, q[2] / s].map(|v| v as f32), angle as f32, pivot.map(|v| v as f32));
    }
}

#[mod_api::horizon_part]
impl BlockPart for Bearing {
    fn state_for_placement(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::StateForPlacementEvent<'_>) -> Option<Option<BlockState>> {
        kinetics::directional_placement(level, e).map(Some)
    }

    /// Пустой рукой — собрать, собранный — плавно остановить и разобрать.
    fn use_without_item(&self, host: &mut dyn ServerHost, e: &mut mod_api::UseWithoutItemEvent<'_>) -> Option<InteractionResult> {
        let hand = mod_api::LivingRef::new(host.entity(e.click.player_entity_id as u32)?);
        if hand.hand_item(&*host, mod_api::Hand::Main).is_some() {
            return None;
        }
        if hand.entity().is_shift_key_down(&*host).unwrap_or(false) {
            return Some(InteractionResult::Fail);
        }
        bearings::toggle(&*host, e.click.pos, e.click.player);
        Some(InteractionResult::Success)
    }
}

// ───────────────────────── гул ─────────────────────────

#[derive(Default)]
struct Hum {
    idle: u32,
    at: V,
    spin: f64,
    radius: f64,
    playing: [Option<SoundRef>; 2],
}

thread_local! {
    static SOUNDS: RefCell<HashMap<Pos, Hum>> = RefCell::default();
}

fn rand() -> f64 {
    crate::gas_fx::rand()
}

/// Громкость и высота гула винта радиуса `radius`, что делает `spin` градусов за тик.
fn hum(spin: f64, radius: f64) -> (f32, f32) {
    let fast = (spin.abs() / 64.0).clamp(0.0, 1.0);
    let size = if radius < 11.0 { 1.0 } else { (radius - 11.0) / 6.0 };
    ((size * fast * fast * radius) as f32, (1.6 * fast / (radius / 5.0).clamp(1.0, 5.0)) as f32)
}

pub fn client_tick(host: &mut dyn ClientHost) {
    SOUNDS.with_borrow_mut(|all| {
        all.retain(|_, s| {
            s.idle += 1;
            if s.idle > 3 {
                for p in s.playing.iter_mut().filter_map(Option::take) {
                    p.stop(&*host);
                }
                return false;
            }
            let (volume, pitch) = hum(s.spin, s.radius);
            let at = bodies::shown(s.at);
            for (name, slot) in ["aeronautics:block.propeller_bearing.small_loop", "aeronautics:block.propeller_bearing.large_loop"].into_iter().zip(&mut s.playing) {
                match slot.filter(|p| !matches!(p.state(&*host), None | Some(SoundState::Stopped))) {
                    Some(p) => {
                        p.set_position(&*host, at);
                        p.set_pitch(&*host, pitch.max(0.01));
                        p.fade(&*host, volume.max(0.001), 1);
                    }
                    None => {
                        let mut play = SoundPlay::at(name, SoundSource::Ambient, at).with_volume(volume.max(0.001)).with_pitch(pitch.max(0.01));
                        play.looping = true;
                        *slot = host.play_local_sound(&play, 0);
                    }
                }
            }
            true
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    const UP: V = [0.0, 1.0, 0.0];

    fn degrees(a: V, b: V) -> f64 {
        dot(unit(a), unit(b)).clamp(-1.0, 1.0).acos().to_degrees()
    }

    #[test]
    fn the_axis_leans_to_the_vertical_up_to_12_degrees() {
        let at = |deg: f64| [deg.to_radians().sin(), deg.to_radians().cos(), 0.0];
        assert!(degrees(into_cone(at(5.0), UP), at(5.0)) < 1e-6);
        assert!((degrees(into_cone(at(60.0), UP), UP) - 12.0).abs() < 0.1);
        let mut tilt = UP;
        for _ in 0..20 {
            tilt = lean(tilt, at(60.0), UP, 1.0);
        }
        assert!((degrees(tilt, UP) - 12.0).abs() < 0.1 && tilt[0] > 0.0);
        for _ in 0..20 {
            tilt = lean(tilt, at(60.0), UP, 0.0);
        }
        assert!(degrees(tilt, UP) < 1e-6);
        let q = arc(UP, at(10.0));
        assert!(degrees(turn(q, UP), at(10.0)) < 1e-5);
    }

    #[test]
    fn sails_make_rings() {
        let l = layers(&[[1, 0, 0], [3, 0, 0], [0, 2, 4]], [0, 1, 0]);
        assert_eq!(l, vec![Layer { offset: 1.0, inner: 0.5, outer: 3.5 }, Layer { offset: 3.0, inner: 3.5, outer: 4.5 }]);
    }

    #[test]
    fn moving_air_unloads_the_blades() {
        assert_eq!((share(10.0, 0.0), share(10.0, -5.0), share(10.0, -20.0), share(0.0, 3.0)), (1.0, 0.5, 0.0, 1.0));
        assert_eq!(hum(64.0, 3.0), (3.0, 1.6));
    }
}
