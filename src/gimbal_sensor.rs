//! Гироскоп: наклон постройки по двум горизонтальным осям — сигнал с той стороны, куда она кренится.
//! Поведение — как у `GimbalSensorBlock(Entity)` и `GimbalSensorRenderer` Create Simulated (MIT),
//! `THIRD_PARTY_NOTICES.md`.

use crate::velocity_sensor::{number, redstone};
use mod_api::{
    BlockEntityClientTickEvent, BlockEntityClientTicksEvent, BlockEntityPart, BlockEntitySubmitEvent, BlockEntityTickEvent, BlockEntityTickReply, BlockEntityTicksEvent, BlockEntityUpdateTagEvent, BlockPart, BlockState, ClientHost, Compound,
    Direction, Host, NeighbourUpdate, Registrar, ServerHost, Tag,
};
use physblock::api::bodies::{self, Bodies};
use physblock::api::{State, clipboard, display, draw, goggles, values, wrench};
use std::cell::Cell;
use std::collections::HashMap;
use std::f64::consts::{PI, TAU};
use std::sync::{LazyLock, Mutex, MutexGuard};

pub const ID: &str = "physblock_aeronautics:gimbal_sensor";
/// Предел наклона вдоль оси блока и поперёк неё, градусы; с минусом сигнал выходит с другой стороны.
const PRIMARY: &str = "ScrollValue1";
const SECONDARY: &str = "ScrollValue2";
const DEFAULT: i32 = 45;
const POWERS: &str = "Powers";
/// Наклоны вокруг x и z, радианы.
const ANGLES: [&str; 2] = ["x_angle", "zz_angle"];
const SIDES: [(&str, Pos); 4] = [("north", [0, 0, -1]), ("south", [0, 0, 1]), ("west", [-1, 0, 0]), ("east", [1, 0, 0])];

type Pos = [i32; 3];
type Vec3 = [f64; 3];

struct Sensor {
    seen: u64,
    /// Наклоны; None — датчик не на постройке.
    lean: Option<[f64; 2]>,
    powers: [i32; 4],
}

#[derive(Default)]
struct World {
    tick: u64,
    sensors: HashMap<Pos, Sensor>,
}

static WORLDS: LazyLock<Mutex<HashMap<String, World>>> = LazyLock::new(Default::default);
static SWINGS: LazyLock<Mutex<HashMap<Pos, Swing>>> = LazyLock::new(Default::default);

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn register(r: &mut dyn Registrar) {
    let kind = r.block_entity_type(ID).blocks(&[ID]).build();
    let _ = r.block_entity_part(&kind, Part);
    for m in ["gimbal", "compass", "needle", "redstone_indicator"] {
        draw::load_model(&model(m));
    }
    wrench::allow(ID);
    clipboard::settings(ID, "Settings", &[PRIMARY, SECONDARY]);
    values::Amount {
        key: PRIMARY,
        side_key: Some(|state, face| if along_x(state) == (face[0] != 0) { SECONDARY } else { PRIMARY }),
        title: "create.kinetics.valve_handle.rotated_angle",
        row: "\u{27F2}",
        above: Some("\u{27F3}"),
        format: "%s°",
        min: 0,
        max: values::Limit::Fixed(90),
        step: 1,
        default: DEFAULT,
        clipboard: "Settings",
        slot: |_, face, _| (face[1] == 0).then(|| (face, face.map(|v| 0.5 + f64::from(v) * 0.5))),
    }
    .register(ID);
    goggles::info(ID, |host, target, tip| {
        let data = target.data(host).unwrap_or_default();
        let lean = target.pos.and_then(frame).map_or_else(|| ANGLES.map(|k| double(&data, k)), |f| lean(&f));
        for (key, value, color) in [("x_angle", lean[0], goggles::RED), ("z_angle", lean[1], 0xFF55_55FF)] {
            let line = host.translate(&format!("simulated.gimbal_sensor.{key}")).unwrap_or_else(|| "%s".to_owned());
            let (before, after) = line.split_once("%s").unwrap_or((&line, ""));
            tip.spans(1, vec![(before.to_owned(), goggles::GRAY), (format!("{:.2}", value.to_degrees()), color), (after.to_owned(), goggles::GRAY)]);
        }
    });
    display::choice(
        ID,
        "simulated.display_source.gimbal_sensor.data",
        "GimbalSensorSelection",
        &["simulated.display_source.gimbal_sensor.x_angle", "simulated.display_source.gimbal_sensor.z_angle"],
        |host, level, pos, chosen| {
            let data = host.block_entity(level, pos)?.data(&*host)?;
            let live = lock(&WORLDS).get(level.dimension_id()).and_then(|w| w.sensors.get(&pos)?.lean);
            let lean = live.unwrap_or_else(|| ANGLES.map(|k| double(&data, k)));
            Some(number(lean[chosen.min(1)].to_degrees()))
        },
    );
    bodies::on_tick(measure);
}

fn model(part: &str) -> String {
    format!("simulated:block/gimbal_sensor/{part}")
}

fn along_x(state: &State<'_>) -> bool {
    state.get("axis") == Some("x")
}

fn double(data: &Compound, key: &str) -> f64 {
    match data.get(&key.into()) {
        Some(Tag::Double(v)) => f64::from_bits(*v),
        _ => 0.0,
    }
}

fn limits(data: &Compound) -> [i32; 2] {
    [PRIMARY, SECONDARY].map(|k| match data.get(&k.into()) {
        Some(Tag::Int(v)) => *v,
        _ => DEFAULT,
    })
}

fn powers(data: &Compound) -> [i32; 4] {
    let Some(Tag::Compound(c)) = data.get(&POWERS.into()) else { return [0; 4] };
    SIDES.map(|(name, _)| match c.get(&name.into()) {
        Some(Tag::Int(v)) => *v,
        _ => 0,
    })
}

/// Наклоны вокруг x и z: куда в сетке постройки смотрит низ мира. `f` — оси постройки в мире.
fn lean(f: &[Vec3; 3]) -> [f64; 2] {
    let [x, y, z] = f.map(|axis| -axis[1]);
    // Вверх дном угол у нуля прыгает — там его не считаем.
    let angle = |v: f64| if y < 0.0 || v * v > 0.001 { v.atan2(-y) } else { 0.0 };
    [angle(z), angle(x)]
}

/// Сила сигнала на сторонах (`SIDES`) при наклонах `[x, z]`.
fn signals([x, z]: [f64; 2], along_x: bool, [primary, secondary]: [i32; 2]) -> [i32; 4] {
    let power = |angle: f64, limit: i32| if limit == 0 { 0 } else { ((14.5 * angle / f64::from(limit).to_radians() + 0.5) as i32).clamp(0, 15) };
    let (ns, we) = if along_x { (secondary, primary) } else { (primary, secondary) };
    [power(-x, ns), power(x, ns), power(-z, we), power(z, we)]
}

fn measure(_: &mut dyn ServerHost, b: &mut Bodies<'_>) {
    let mut worlds = lock(&WORLDS);
    let Some(world) = worlds.get_mut(b.dimension) else { return };
    world.tick += 1;
    let now = world.tick;
    world.sensors.retain(|_, s| s.seen + 2 >= now);
    for (pos, s) in &mut world.sensors {
        s.lean = b.at(*pos).and_then(|body| {
            let axis = |v: Vec3| b.direction(body, v);
            Some(lean(&[axis([1.0, 0.0, 0.0])?, axis([0.0, 1.0, 0.0])?, axis([0.0, 0.0, 1.0])?]))
        });
    }
}

pub fn unload(dim: &str) {
    lock(&WORLDS).remove(dim);
}

// ───────────────────────── качание на экране ─────────────────────────

/// Кольцо, чаша и стрелка: углы (вокруг z, x и y), их прошлый тик и скорости.
#[derive(Default)]
struct Swing {
    angles: Vec3,
    before: Vec3,
    speed: Vec3,
    /// Оси постройки в прошлом тике.
    frame: Option<[Vec3; 3]>,
    along_x: Option<bool>,
    needle: Vec3,
    wander: Vec3,
    timer: i32,
}

const STILL: [Vec3; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
const INERTIA: Vec3 = [110.0, 110.0, 34.0];
const DAMPING: f64 = 0.2;

pub(crate) fn random() -> f64 {
    thread_local!(static SEED: Cell<u64> = const { Cell::new(0x9E37_79B9_7F4A_7C15) });
    SEED.with(|s| {
        let mut v = s.get();
        v ^= v << 13;
        v ^= v >> 7;
        v ^= v << 17;
        s.set(v);
        (v >> 11) as f64 / (1u64 << 53) as f64
    })
}

fn dot(a: Vec3, b: Vec3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: Vec3, b: Vec3) -> Vec3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn unit(v: Vec3) -> Vec3 {
    let l = dot(v, v).sqrt();
    if l > 1e-9 { v.map(|c| c / l) } else { v }
}

/// Поворот вокруг оси `axis` (0 — x, 1 — y, 2 — z).
fn turn(v: Vec3, axis: usize, angle: f64) -> Vec3 {
    let (s, c) = angle.sin_cos();
    let (i, j) = ((axis + 1) % 3, (axis + 2) % 3);
    let mut out = v;
    out[i] = v[i] * c - v[j] * s;
    out[j] = v[i] * s + v[j] * c;
    out
}

/// Оси постройки в мире, какими их видит игрок; None — блок стоит на месте.
fn frame(pos: Pos) -> Option<[Vec3; 3]> {
    let p = pos.map(|v| f64::from(v) + 0.5);
    let at = bodies::shown(p);
    if at == p {
        return None;
    }
    Some([0, 1, 2].map(|i| {
        let mut q = p;
        q[i] += 1.0;
        let q = bodies::shown(q);
        unit([q[0] - at[0], q[1] - at[1], q[2] - at[2]])
    }))
}

impl Swing {
    fn nudge(&mut self) {
        self.speed = [0; 3].map(|_| (random() - 0.5) * 0.4);
        self.angles = [0.0, 0.0, random() * TAU];
    }

    /// Из мира — в основание датчика.
    fn base(&self, v: Vec3, f: &[Vec3; 3]) -> Vec3 {
        let local = f.map(|axis| dot(v, axis));
        turn(local, 1, -yaw(self.along_x == Some(true)))
    }

    fn step(&mut self, on: Option<[Vec3; 3]>, along_x: bool, lost: bool, limits: [i32; 2]) {
        if self.along_x != Some(along_x) {
            // Поставили или повернули ключом.
            self.along_x = Some(along_x);
            self.nudge();
        }
        self.before = self.angles;
        let f = on.unwrap_or(STILL);
        let shell = match (on, self.frame) {
            (Some(now), Some(old)) => self.shell(&now, &old),
            _ => [0.0; 3],
        };
        self.frame = on;
        let [a, b, c] = self.angles;

        // Тяжесть тянет чашу вниз.
        let down = turn(self.base([0.0, -11.0, 0.0], &f), 2, -a);
        let pull = cross(turn([0.0, -1.0, 0.0], 0, b), down);
        let mut force = [pull[2], pull[0], 0.0];
        // Стрелка ищет север, а в Незере и Крае мечется.
        self.seek(lost);
        let goal = self.needle.map(|v| v * if lost { 3.0 } else { 1.0 });
        let goal = turn(turn(turn(self.base(goal, &f), 2, -a), 0, -b), 1, -c);
        force[2] += cross([0.0, 0.0, -1.0], goal)[1];
        if lost {
            force[2] += (2.0 * random() - 1.0) * 2.1;
        }
        let mut total = [0.0; 3];
        for i in 0..3 {
            self.speed[i] += force[i] / INERTIA[i] - (self.speed[i] + shell[i]) * DAMPING;
            total[i] = self.speed[i] + shell[i];
            self.angles[i] += total[i];
        }
        for (i, limit) in [(1, limits[0]), (0, limits[1])] {
            let limit = f64::from(limit.abs()).to_radians();
            let side = if self.angles[i] > 0.0 { 1.0 } else { -1.0 };
            if self.angles[i] * side >= limit {
                self.angles[i] = limit * side;
                if total[i] * side > 0.0 {
                    total[i] *= -0.9;
                }
            }
        }
        for i in 0..3 {
            self.speed[i] = total[i] - shell[i];
        }
        // Стрелка крутится без конца — держим угол малым, вместе с прошлым тиком.
        let turns = (self.angles[2] / TAU).trunc() * TAU;
        self.angles[2] -= turns;
        self.before[2] -= turns;
    }

    /// Корпус провернулся вокруг колец на столько за тик.
    fn shell(&self, now: &[Vec3; 3], old: &[Vec3; 3]) -> Vec3 {
        // old · now⁻¹: столбцы матриц — оси постройки.
        let r = |i: usize, j: usize| (0..3).map(|k| old[k][i] * now[k][j]).sum::<f64>();
        let cos = ((r(0, 0) + r(1, 1) + r(2, 2) - 1.0) / 2.0).clamp(-1.0, 1.0);
        let half = ((1.0 + cos) / 2.0).sqrt().max(1e-6);
        let spin = [r(2, 1) - r(1, 2), r(0, 2) - r(2, 0), r(1, 0) - r(0, 1)].map(|v| v / 2.0 / half);
        let v = self.base(spin, now);
        let ring = turn(v, 2, -self.angles[0]);
        let bowl = turn(ring, 0, -self.angles[1]);
        [v[2], ring[0], bowl[1]]
    }

    fn seek(&mut self, lost: bool) {
        if !lost {
            self.needle = [0.0, 0.0, -1.0];
            return;
        }
        if self.timer < 0 {
            self.wander = [0; 3].map(|_| (random() - 0.5) * 2.0);
            self.timer = 5 + (random() * 10.0) as i32;
        }
        self.timer -= 1;
        self.wander = unit(self.wander.map(|v| v + (random() - 0.5) * 0.6));
        self.needle = unit([0, 1, 2].map(|i| self.needle[i] * 0.5 + self.wander[i] * 0.5));
    }
}

/// Поворот основания: модель смотрит вдоль z.
fn yaw(along_x: bool) -> f64 {
    if along_x { PI * 1.5 } else { 0.0 }
}

// ───────────────────────── блок ─────────────────────────

struct Part;

#[mod_api::horizon_part]
impl BlockPart for Part {
    fn state_for_placement(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::StateForPlacementEvent<'_>) -> Option<Option<BlockState>> {
        let text = level.state_string(e.state)?;
        // Поперёк взгляда.
        let looks_z = ((e.context.yaw / 90.0).round() as i32).rem_euclid(2) == 0;
        level.block_state_id(&State::new(&text).with("axis", if looks_z { "x" } else { "z" })).map(Some)
    }

    fn is_signal_source(&self, _: &dyn mod_api::LevelHost, e: &mut mod_api::IsSignalSourceEvent) {
        e.source = true;
    }

    fn block_signal(&self, _: &dyn mod_api::LevelHost, e: &mut mod_api::BlockSignalEvent) {
        if e.direct {
            return;
        }
        let side = match e.face {
            Direction::North => 0,
            Direction::South => 1,
            Direction::West => 2,
            Direction::East => 3,
            _ => return,
        };
        let worlds = lock(&WORLDS);
        let sensor = worlds.get(e.dimension.key().id()).and_then(|w| w.sensors.get(&[e.pos.x, e.pos.y, e.pos.z]));
        e.signal = sensor.map_or(0, |s| s.powers[side]);
    }
}

#[mod_api::horizon_part]
impl BlockEntityPart for Part {
    fn block_entity_ticks(&self, _: &dyn Host, e: &mut BlockEntityTicksEvent<'_>) {
        e.ticks = true;
    }

    fn block_entity_tick(&self, host: &mut dyn ServerHost, e: &mut BlockEntityTickEvent<'_>) {
        *e.reply = BlockEntityTickReply::Unchanged;
        let dim = host.dimension().to_owned();
        let Some(level) = host.level(&dim) else { return };
        let Some(id) = level.block_state(&*host, e.pos) else { return };
        let text = host.block_state_string(id).unwrap_or_default();
        let saved = powers(&e.entity.nbt);
        let (lean, new) = {
            let mut worlds = lock(&WORLDS);
            let world = worlds.entry(dim).or_default();
            let now = world.tick;
            let s = world.sensors.entry(e.pos).or_insert(Sensor { seen: now, lean: None, powers: saved });
            s.seen = now;
            // Вне постройки датчик помнит последний сигнал.
            let Some(lean) = s.lean else { return };
            s.powers = signals(lean, along_x(&State::new(&text)), limits(&e.entity.nbt));
            (lean, s.powers)
        };
        if new == saved {
            return;
        }
        let mut c = Compound::default();
        for ((name, _), v) in SIDES.iter().zip(new) {
            c.insert((*name).into(), Tag::Int(v));
        }
        e.entity.nbt.insert(POWERS.into(), Tag::Compound(c));
        for (key, v) in ANGLES.iter().zip(lean) {
            e.entity.nbt.insert((*key).into(), Tag::Double(v.to_bits()));
        }
        *e.reply = BlockEntityTickReply::Changed;
        host.block_entity_sync(e.pos);
        let _ = level.update_neighbors(host, e.pos, id, NeighbourUpdate::Neighbours);
        for (i, (_, d)) in SIDES.iter().enumerate() {
            if new[i] != saved[i] {
                let _ = level.update_neighbors(host, [0, 1, 2].map(|k| e.pos[k] + d[k]), id, NeighbourUpdate::Neighbours);
            }
        }
    }

    fn block_entity_update_tag(&self, e: &mut BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        let mut out = Compound::default();
        for key in [PRIMARY, SECONDARY, POWERS, ANGLES[0], ANGLES[1]] {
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
        let Some(text) = host.block_state_string(e.state) else { return };
        let level = host.local_player().and_then(|p| p.entity().level(&*host));
        let lost = level.is_some_and(|l| matches!(l.dimension_id(), "minecraft:the_nether" | "minecraft:the_end"));
        let mut swings = lock(&SWINGS);
        if swings.len() > 4096 {
            swings.clear();
        }
        swings.entry(e.pos).or_default().step(frame(e.pos), along_x(&State::new(&text)), lost, limits(&e.entity.nbt));
    }

    fn block_entity_submit(&self, host: &dyn ClientHost, e: &mut BlockEntitySubmitEvent<'_>) {
        let Some(text) = host.block_state_string(e.state) else { return };
        let angles = lock(&SWINGS).get(&e.pos).map(|s| (s.before, s.angles)).unwrap_or_default();
        let pos = e.pos;
        let d = &mut *e.draw;
        for ((_, side), power) in SIDES.iter().zip(powers(&e.entity.nbt)) {
            d.push();
            d.translate([0.5, 0.0, 0.5]);
            let yaw = match side {
                [0, _, 1] => 180.0,
                [-1, ..] => 90.0,
                [1, ..] => 270.0,
                _ => 0.0,
            };
            d.rotate_about([0.0, 1.0, 0.0], yaw, [0.0; 3]);
            d.translate([0.0, 0.0, -0.5]);
            draw::tinted(d, &model("redstone_indicator"), redstone(power as f32 / 15.0));
            d.pop();
        }
        let t = f64::from(d.partial());
        let [ring, bowl, needle] = [0, 1, 2].map(|i| (angles.0[i] + (angles.1[i] - angles.0[i]) * t).to_degrees() as f32);
        d.push();
        d.translate([0.5; 3]);
        d.rotate_about([0.0, 1.0, 0.0], yaw(along_x(&State::new(&text))).to_degrees() as f32, [0.0; 3]);
        d.rotate_about([0.0, 0.0, 1.0], ring, [0.0; 3]);
        draw::model(d, &model("gimbal"));
        d.rotate_about([1.0, 0.0, 0.0], bowl, [0.0; 3]);
        draw::model(d, &model("compass"));
        d.rotate_about([0.0, 1.0, 0.0], needle, [0.0; 3]);
        draw::model(d, &model("needle"));
        d.pop();
        values::render(d, pos);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Оси постройки, накренённой на `degrees` вокруг оси `axis`.
    fn tilted(axis: usize, degrees: f64) -> [Vec3; 3] {
        STILL.map(|v| turn(v, axis, degrees.to_radians()))
    }

    #[test]
    fn a_level_ship_gives_nothing() {
        assert_eq!(signals(lean(&STILL), true, [45, 45]), [0; 4]);
    }

    #[test]
    fn the_lower_side_gives_the_signal() {
        // Вокруг z на −45°: восток опущен.
        let l = lean(&tilted(2, -45.0));
        assert!((l[1].to_degrees() - 45.0).abs() < 1e-9 && l[0].abs() < 1e-9);
        assert_eq!(signals(l, true, [45, 90]), [0, 0, 0, 15]);
        assert_eq!(signals(l, false, [45, 90]), [0, 0, 0, 7]);
        assert_eq!(signals(l, true, [-45, 90]), [0, 0, 15, 0]);
        assert_eq!(signals(l, true, [0, 90]), [0; 4]);
        // Вокруг x на 45°: юг опущен.
        assert_eq!(signals(lean(&tilted(0, 45.0)), true, [45, 45]), [0, 15, 0, 0]);
    }

    #[test]
    fn the_bowl_settles_level_and_the_needle_points_north() {
        for (along_x, axis) in [(true, 0), (true, 2), (false, 0), (false, 2)] {
            let f = tilted(axis, 20.0);
            let mut s = Swing::default();
            for _ in 0..3000 {
                s.step(Some(f), along_x, false, [45, 45]);
            }
            let [a, b, c] = s.angles;
            let world = |v: Vec3| {
                let v = turn(turn(turn(turn(v, 1, c), 0, b), 2, a), 1, yaw(along_x));
                [0, 1, 2].map(|i| (0..3).map(|k| f[k][i] * v[k]).sum::<f64>())
            };
            assert!(world([0.0, 1.0, 0.0])[1] > 0.999, "{along_x} {axis} {:?}", s.angles);
            assert!(world([0.0, 0.0, -1.0])[2] < -0.99, "{along_x} {axis} {:?}", s.angles);
        }
    }
}
