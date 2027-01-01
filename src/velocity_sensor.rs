//! Датчик скорости: на постройке меряет ход вдоль своей оси и даёт сигнал с одной из её сторон.
//! Поведение — как у `VelocitySensorBlock(Entity)` Create Simulated (MIT), `THIRD_PARTY_NOTICES.md`.

use mod_api::{
    BlockEntityClientTickEvent, BlockEntityClientTicksEvent, BlockEntityPart, BlockEntitySubmitEvent, BlockEntityTickEvent, BlockEntityTickReply, BlockEntityTicksEvent, BlockEntityUpdateTagEvent, BlockPart, BlockState, BlockUpdateFlags,
    ClientHost, Compound, Direction, Host, NeighbourUpdate, Registrar, ServerHost, Tag,
};
use physblock::api::bodies::{self, Bodies};
use physblock::api::{Axis, State, display, draw, goggles, kinetics, values, wrench};
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, MutexGuard};

pub const ID: &str = "physblock_aeronautics:velocity_sensor";
const FAN: &str = "simulated:block/velocity_sensor/fan";
const DIODE: &str = "simulated:block/velocity_sensor/diode";
/// Наибольшая скорость, м/с: с минусом сигнал выходит сзади по ходу, с плюсом — спереди.
const LIMIT: &str = "PbLimit";
const SPEED: &str = "PbSpeed";
const STRENGTH: &str = "PbSignal";
/// Медленнее этого — стоим.
const STILL: f64 = 0.05;

type Pos = [i32; 3];

struct Sensor {
    axis: Axis,
    seen: u64,
    /// Ход вдоль оси, м/с; None — датчик не на постройке.
    speed: Option<f64>,
    strength: i32,
}

#[derive(Default)]
struct World {
    tick: u64,
    sensors: HashMap<Pos, Sensor>,
}

static WORLDS: LazyLock<Mutex<HashMap<String, World>>> = LazyLock::new(Default::default);
/// Вентилятор на экране: скорость, угол и прошлый угол (радианы).
static FANS: LazyLock<Mutex<HashMap<Pos, [f32; 3]>>> = LazyLock::new(Default::default);

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn register(r: &mut dyn Registrar) {
    let kind = r.block_entity_type(ID).blocks(&[ID]).build();
    let _ = r.block_entity_part(&kind, Part);
    for m in [FAN, DIODE] {
        draw::load_model(m);
    }
    wrench::allow(ID);
    values::Amount {
        key: LIMIT,
        side_key: None,
        title: "simulated.velocity_sensor.description",
        row: "simulated.velocity_sensor.selection.towards",
        above: Some("simulated.velocity_sensor.selection.away"),
        format: "%s m/s",
        min: 1,
        max: values::Limit::Fixed(50),
        step: 1,
        default: -10,
        clipboard: "Settings",
        slot: |s, face, _| (axis_of(face) == Some(kinetics::cross_axis(s))).then(|| (face, face.map(|v| 0.5 + f64::from(v) * 4.8 / 16.0))),
    }
    .register(ID);
    goggles::info(ID, |host, target, tip| {
        if let Some(v) = target.data(host).and_then(|d| float(&d, SPEED)) {
            tip.line(format!("{} m/s", number(v.abs())));
        }
    });
    display::number(ID, "simulated.display_source.velocity_sensor.speed", |host, level, pos| {
        let v = host.block_entity(level, pos)?.data(&*host).and_then(|d| float(&d, SPEED)).unwrap_or(0.0);
        Some(format!("{} m/s", number(v.abs())))
    });
    bodies::on_tick(measure);
}

/// Число без лишних нулей, до сотых.
pub fn number(v: f64) -> String {
    let s = format!("{v:.2}");
    s.trim_end_matches('0').trim_end_matches('.').to_owned()
}

fn axis_of(face: Pos) -> Option<Axis> {
    match face.map(|v| v != 0) {
        [true, false, false] => Some(Axis::X),
        [false, true, false] => Some(Axis::Y),
        [false, false, true] => Some(Axis::Z),
        _ => None,
    }
}

fn unit(axis: Axis) -> Pos {
    match axis {
        Axis::X => [1, 0, 0],
        Axis::Y => [0, 1, 0],
        Axis::Z => [0, 0, 1],
    }
}

fn float(data: &Compound, key: &str) -> Option<f64> {
    match data.get(&key.into()) {
        // NaN — датчик не на постройке: пропавший ключ клиент бы не заметил.
        Some(Tag::Double(v)) => Some(f64::from_bits(*v)).filter(|v| v.is_finite()),
        _ => None,
    }
}

fn int(data: &Compound, key: &str) -> Option<i32> {
    match data.get(&key.into()) {
        Some(Tag::Int(v)) => Some(*v),
        _ => None,
    }
}

/// Сигнал со знаком стороны: дробь отбрасывается к нулю.
fn strength(speed: f64, limit: i32) -> i32 {
    let limit = if limit == 0 { -10 } else { limit };
    (speed / f64::from(limit) * 15.0).clamp(-15.0, 15.0) as i32
}

fn powered(strength: i32) -> &'static str {
    match strength.signum() {
        0 => "0",
        1 => "2",
        _ => "1",
    }
}

/// Сила сигнала, выходящего через `face`.
fn output(state: &State<'_>, face: Pos, direct: bool, strength: i32) -> i32 {
    let axis = kinetics::cross_axis(state);
    // Со стены сигнал пробивает блок сверху и снизу, иначе из вертикального датчика его не взять.
    let on_wall = state.facing().is_some_and(|f| !matches!(f, Direction::Up | Direction::Down));
    if direct && !(on_wall && matches!(axis, Axis::Y)) {
        return 0;
    }
    let side = match state.get("powered") {
        Some("2") => 1,
        Some("1") => -1,
        _ => return 0,
    };
    if face == unit(axis).map(|v| v * side) { strength.abs() } else { 0 }
}

fn measure(_: &mut dyn ServerHost, b: &mut Bodies<'_>) {
    let mut worlds = lock(&WORLDS);
    let Some(world) = worlds.get_mut(b.dimension) else { return };
    world.tick += 1;
    let now = world.tick;
    world.sensors.retain(|_, s| s.seen + 2 >= now);
    for (pos, s) in &mut world.sensors {
        s.speed = b.at(*pos).and_then(|body| {
            let at = b.to_world(body, pos.map(|v| f64::from(v) + 0.5))?;
            let along = b.direction(body, unit(s.axis).map(f64::from))?;
            let v = b.velocity(body, at);
            let dot: f64 = (0..3).map(|i| v[i] * along[i]).sum();
            Some(if dot.abs() > STILL { dot } else { 0.0 })
        });
    }
}

pub fn unload(dim: &str) {
    lock(&WORLDS).remove(dim);
}

/// `AbstractDirectionalAxisBlock.getStateForPlacement`.
pub fn placement(level: &dyn mod_api::LevelHost, e: &mut mod_api::StateForPlacementEvent<'_>) -> Option<Option<BlockState>> {
    let text = level.state_string(e.state)?;
    let face = e.context.face;
    let along = match face {
        Direction::North | Direction::South => true,
        Direction::East | Direction::West => false,
        _ => ((e.context.yaw / 90.0).round() as i32).rem_euclid(2) == 0,
    } != e.context.sneaking;
    let text = State::new(&text).with("facing", name(face));
    let text = State::new(&text).with("axis_along_first", if along { "true" } else { "false" });
    level.block_state_id(&text).map(Some)
}

struct Part;

#[mod_api::horizon_part]
impl BlockPart for Part {
    fn state_for_placement(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::StateForPlacementEvent<'_>) -> Option<Option<BlockState>> {
        placement(level, e)
    }

    fn is_signal_source(&self, _: &dyn mod_api::LevelHost, e: &mut mod_api::IsSignalSourceEvent) {
        e.source = true;
    }

    fn block_signal(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::BlockSignalEvent) {
        let Some(text) = level.state_string(e.state) else { return };
        let held = lock(&WORLDS).get(e.dimension.key().id()).and_then(|w| w.sensors.get(&[e.pos.x, e.pos.y, e.pos.z]).map(|s| s.strength)).unwrap_or(0);
        e.signal = output(&State::new(&text), step(e.face), e.direct, held);
    }
}

pub fn name(d: Direction) -> &'static str {
    match d {
        Direction::Down => "down",
        Direction::Up => "up",
        Direction::North => "north",
        Direction::South => "south",
        Direction::West => "west",
        Direction::East => "east",
    }
}

fn step(d: Direction) -> Pos {
    match d {
        Direction::Down => [0, -1, 0],
        Direction::Up => [0, 1, 0],
        Direction::North => [0, 0, -1],
        Direction::South => [0, 0, 1],
        Direction::West => [-1, 0, 0],
        Direction::East => [1, 0, 0],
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
        let text = level.block_state(&*host, e.pos).and_then(|s| host.block_state_string(s)).unwrap_or_default();
        let state = State::new(&text);
        let axis = kinetics::cross_axis(&state);
        let saved = int(&e.entity.nbt, STRENGTH).unwrap_or(0);
        let limit = int(&e.entity.nbt, LIMIT).unwrap_or(-10);
        let (speed, new, sync) = {
            let mut worlds = lock(&WORLDS);
            let world = worlds.entry(dim).or_default();
            let now = world.tick;
            let s = world.sensors.entry(e.pos).or_insert_with(|| Sensor { axis, seen: now, speed: float(&e.entity.nbt, SPEED), strength: saved });
            (s.axis, s.seen) = (axis, now);
            s.strength = s.speed.map_or(0, |v| strength(v, limit));
            (s.speed, s.strength, now.is_multiple_of(4))
        };
        let shown = float(&e.entity.nbt, SPEED);
        let moved = match (speed, shown) {
            (Some(a), Some(b)) => (a - b).abs() > 0.005,
            (a, b) => a.is_some() != b.is_some(),
        };
        if new == saved && !(moved && sync) {
            return;
        }
        e.entity.nbt.insert(SPEED.into(), Tag::Double(speed.unwrap_or(f64::NAN).to_bits()));
        e.entity.nbt.insert(STRENGTH.into(), Tag::Int(new));
        *e.reply = BlockEntityTickReply::Changed;
        host.block_entity_sync(e.pos);
        if new == saved {
            return;
        }
        let Some(id) = host.block_state_id(&state.with("powered", powered(new))) else { return };
        let _ = level.set_block(host, e.pos, id, BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS);
        let along = unit(axis);
        for k in [0, 1, -1] {
            let at = [0, 1, 2].map(|i| e.pos[i] + along[i] * k);
            let _ = level.update_neighbors(host, at, id, NeighbourUpdate::Neighbours);
        }
    }

    fn block_entity_update_tag(&self, e: &mut BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        let mut out = Compound::default();
        for key in [LIMIT, SPEED, STRENGTH] {
            if let Some(v) = e.entity.nbt.get(&key.into()) {
                out.insert(key.into(), v.clone());
            }
        }
        Some(out)
    }

    fn block_entity_client_ticks(&self, _: &dyn ClientHost, e: &mut BlockEntityClientTicksEvent<'_>) {
        e.ticks = true;
    }

    fn block_entity_client_tick(&self, _: &mut dyn ClientHost, e: &mut BlockEntityClientTickEvent<'_>) {
        let limit = f64::from(int(&e.entity.nbt, LIMIT).unwrap_or(-10));
        let target = (float(&e.entity.nbt, SPEED).unwrap_or(0.0) / limit).clamp(-1.0, 1.0) as f32;
        let mut fans = lock(&FANS);
        if fans.len() > 4096 {
            fans.clear();
        }
        let f = fans.entry(e.pos).or_default();
        f[0] += (target - f[0]) * 0.5;
        f[2] = f[1];
        f[1] += f[0];
    }

    fn block_entity_submit(&self, host: &dyn ClientHost, e: &mut BlockEntitySubmitEvent<'_>) {
        let Some(text) = host.block_state_string(e.state) else { return };
        let state = State::new(&text);
        let (facing, axis) = (state.facing().unwrap_or(Direction::Up), kinetics::cross_axis(&state));
        let glow = int(&e.entity.nbt, STRENGTH).unwrap_or(0).unsigned_abs() as f32 / 15.0;
        let lit = match state.get("powered") {
            Some("2") => 1,
            Some("1") => -1,
            _ => 0,
        };
        let [_, now, old] = lock(&FANS).get(&e.pos).copied().unwrap_or_default();
        let pos = e.pos;
        let d = &mut *e.draw;
        let angle = (old + (now - old) * d.partial()).to_degrees();
        for side in [1, -1] {
            d.push();
            // Диод модели смотрит вдоль −z; второй — с другой стороны той же оси.
            stand(d, facing, axis, side);
            draw::tinted(d, DIODE, if side == lit { redstone(glow) } else { redstone(0.0) });
            d.pop();
        }
        d.push();
        d.rotate_about(unit(axis).map(|v| v as f32), angle, [0.5; 3]);
        stand(d, facing, axis, 1);
        draw::model(d, FAN);
        d.pop();
        values::render(d, pos);
    }
}

/// Поставить модель, стоящую на полу и смотрящую вдоль −z, на грань `facing` лицом к `side` по оси.
fn stand(d: &mut dyn mod_api::BlockEntityDrawContext, facing: Direction, axis: Axis, side: i32) {
    for (around, turn) in turns(facing, unit(axis).map(|v| v * side)) {
        d.rotate_about(around, turn, [0.5; 3]);
    }
}

/// Повороты по порядку: наклон к грани, затем вокруг собственной вертикали.
fn turns(facing: Direction, look: Pos) -> [([f32; 3], f32); 2] {
    let tilt = match facing {
        Direction::Up => ([1.0, 0.0, 0.0], 0.0),
        Direction::Down => ([1.0, 0.0, 0.0], 180.0),
        Direction::North => ([1.0, 0.0, 0.0], -90.0),
        Direction::South => ([1.0, 0.0, 0.0], 90.0),
        Direction::East => ([0.0, 0.0, 1.0], -90.0),
        Direction::West => ([0.0, 0.0, 1.0], 90.0),
    };
    let want = look.map(|v| v as f32);
    let yaw = [0.0, 90.0, 180.0, 270.0].into_iter().find(|&yaw| {
        let v = rotate(rotate([0.0, 0.0, -1.0], [0.0, 1.0, 0.0], yaw), tilt.0, tilt.1);
        (0..3).all(|i| (v[i] - want[i]).abs() < 0.01)
    });
    [tilt, ([0.0, 1.0, 0.0], yaw.unwrap_or(0.0))]
}

/// Поворот вектора вокруг единичной оси (правило правой руки).
fn rotate(v: [f32; 3], k: [f32; 3], degrees: f32) -> [f32; 3] {
    let (s, c) = degrees.to_radians().sin_cos();
    let dot: f32 = (0..3).map(|i| v[i] * k[i]).sum();
    let cross = [k[1] * v[2] - k[2] * v[1], k[2] * v[0] - k[0] * v[2], k[0] * v[1] - k[1] * v[0]];
    [0, 1, 2].map(|i| v[i] * c + cross[i] * s + k[i] * dot * (1.0 - c))
}

/// Цвет красной пыли от погасшей к горящей.
pub fn redstone(k: f32) -> u32 {
    let mix = |a: f32, b: f32| (a + (b - a) * k.clamp(0.0, 1.0)) as u32;
    0xFF00_0000 | mix(86.0, 205.0) << 16 | mix(1.0, 0.0) << 8 | mix(1.0, 0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signal_grows_with_speed_and_picks_the_side() {
        assert_eq!(strength(5.0, -10), -7);
        assert_eq!(strength(5.0, 10), 7);
        assert_eq!(strength(-40.0, 10), -15);
        assert_eq!((powered(-7), powered(0), powered(3)), ("1", "0", "2"));
    }

    #[test]
    fn only_one_end_of_the_axis_is_powered() {
        let s = State::new("a:b[facing=up,axis_along_first=true,powered=2]");
        let axis = unit(kinetics::cross_axis(&s));
        assert_eq!(output(&s, axis, false, 9), 9);
        assert_eq!(output(&s, axis.map(|v| -v), false, 9), 0);
        assert_eq!(output(&s, axis, true, 9), 0);
    }

    #[test]
    fn a_sensor_on_a_wall_powers_through_its_top() {
        for (facing, along) in [("east", "true"), ("north", "false")] {
            let text = format!("a:b[facing={facing},axis_along_first={along},powered=2]");
            assert_eq!(output(&State::new(&text), [0, 1, 0], true, 4), 4, "{text}");
        }
    }

    #[test]
    fn the_model_can_face_every_end() {
        for facing in [Direction::Up, Direction::Down, Direction::North, Direction::South, Direction::East, Direction::West] {
            for look in [[1, 0, 0], [0, 1, 0], [0, 0, 1], [-1, 0, 0], [0, -1, 0], [0, 0, -1]] {
                if step(facing).iter().zip(look).any(|(a, b)| a * b != 0) {
                    continue;
                }
                let [tilt, yaw] = turns(facing, look);
                let v = rotate(rotate([0.0, 0.0, -1.0], yaw.0, yaw.1), tilt.0, tilt.1);
                assert!((0..3).all(|i| (v[i] - look[i] as f32).abs() < 0.01), "{facing:?} {look:?} {v:?}");
            }
        }
    }
}
