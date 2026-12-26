//! Умный винт: стоит на валу сверху или снизу, на теле наклоняет лопасти к вертикали (до 45°).
//! Поведение — как у `SmartPropellerBlock(Entity)` Create Aeronautics (MIT).

use mod_api::{
    BlockEntityClientTickEvent, BlockEntityClientTicksEvent, BlockEntityPart, BlockEntitySubmitEvent, BlockEntityTickEvent, BlockEntityTickReply, BlockEntityTicksEvent, BlockEntityUpdateTagEvent, BlockPart, BlockState, BlockUpdateFlags,
    ClientHost, Compound, Direction, Host, Registrar, ServerHost, Tag,
};
use physblock::api::airflow::{self, Flow, Layer, Look};
use physblock::api::bodies::{self, Bodies};
use physblock::api::kinetics::{self, KineticBlock, Shape};
use physblock::api::{Axis, State, draw, goggles, wrench};
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

const ID: &str = "physblock_aeronautics:smart_propeller";
const BLADES: [&str; 2] = ["aeronautics:block/smart_propeller/propeller", "aeronautics:block/smart_propeller/propeller_reversed"];
const HINGE: &str = "aeronautics:block/smart_propeller/hinge";
/// Поток воздуха, м/с на 1 об/мин; тяга — 1 на 1 об/мин.
const AIRFLOW: f64 = 0.1;
/// Кольцо лопастей.
const RING: [Layer; 1] = [Layer { offset: 10.0 / 16.0, inner: 0.0, outer: 1.0 }];
const MAX_TILT: f64 = 45.0;
/// Насколько винт за тик догоняет скорость вала.
const SPIN_UP: f64 = 0.15;
/// Ниже этой скорости (об/мин) винт стоит.
const STILL: f64 = 0.01 / 0.3;
const THRUST: &str = "PbThrust";
const SPEED: &str = "PbSpeed";

type Pos = [i32; 3];

struct Spinning {
    rpm: f64,
    x_axis: bool,
    ceiling: bool,
    seen: u64,
    /// Тяга за последний тик — для очков.
    thrust: f64,
    /// Крутился ли в прошлый тик.
    running: bool,
}

#[derive(Default)]
struct World {
    tick: u64,
    blocks: HashMap<Pos, Spinning>,
}

static WORLDS: LazyLock<Mutex<HashMap<String, World>>> = LazyLock::new(Default::default);

fn worlds() -> std::sync::MutexGuard<'static, HashMap<String, World>> {
    WORLDS.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn register(r: &mut dyn Registrar) {
    let kind = KineticBlock::new(ID)
        .shape(|s| Shape::one(if s.is("ceiling") { Direction::Up } else { Direction::Down }))
        .stress_impact(4.0)
        .register(r);
    let _ = r.block_entity_part(&kind, Propeller);
    for m in BLADES.into_iter().chain([HINGE]) {
        draw::load_model(m);
    }
    wrench::on_use(ID, |host, click| {
        // Ключ по лопастям разворачивает тягу; по остальным граням не крутит ничего.
        let blades = if click.state.is("ceiling") { Direction::Down } else { Direction::Up };
        if click.face != blades {
            return false;
        }
        let next = click.state.with("reversed", if click.state.is("reversed") { "false" } else { "true" });
        host.block_state_id(&next).is_some_and(|s| click.level.set_block(host, click.pos, s, BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS).is_ok())
    });
    goggles::info(ID, tooltip);
    bodies::on_tick(tick);
}

/// Угол шарнира, градусы: `up` — вертикаль мира в осях тела.
fn hinge(up: [f64; 3], x_axis: bool, ceiling: bool) -> f64 {
    let side = if x_axis { up[0] } else { up[2] };
    let tilt = side.atan2(up[1]).to_degrees().clamp(-MAX_TILT, MAX_TILT);
    if ceiling { 180.0 - tilt } else { tilt }
}

/// Угол шарнира на клиенте — по видимому положению тела.
fn shown_hinge(pos: Pos, x_axis: bool, ceiling: bool) -> f64 {
    let middle = pos.map(|v| v as f64 + 0.5);
    let base = bodies::shown(middle)[1];
    let up = std::array::from_fn(|i| {
        let mut p = middle;
        p[i] += 1.0;
        bodies::shown(p)[1] - base
    });
    hinge(up, x_axis, ceiling)
}

/// Куда смотрят лопасти в осях тела.
fn blades(angle: f64, x_axis: bool) -> [f64; 3] {
    let (s, c) = angle.to_radians().sin_cos();
    if x_axis { [s, c, 0.0] } else { [0.0, c, s] }
}

/// Тяга вдоль лопастей: воздух, который уже бежит навстречу потоку винта, её гасит.
fn thrust(rpm: f64, along: f64, pressure: f64) -> f64 {
    let flow = AIRFLOW * rpm;
    let share = if flow.abs() <= 0.001 { 1.0 } else { ((flow + along) / flow).clamp(0.0, 1.0) };
    -rpm * share * pressure
}

fn tick(host: &mut dyn ServerHost, b: &mut Bodies<'_>) {
    let mut worlds = worlds();
    let Some(world) = worlds.get_mut(b.dimension) else { return };
    world.tick += 1;
    let now = world.tick;
    world.blocks.retain(|_, s| s.seen + 2 >= now);
    for (pos, s) in &mut world.blocks {
        let middle = pos.map(|v| v as f64 + 0.5);
        let body = b.at(*pos);
        if s.rpm.abs() <= STILL {
            (s.thrust, s.running) = (0.0, false);
            continue;
        }
        if !std::mem::replace(&mut s.running, true) {
            crate::sky::earn(b.dimension, *pos, "for_every_action");
        }
        let Some(body) = body else {
            s.thrust = thrust(s.rpm, 0.0, b.air_pressure(middle[1]));
            let dir = blades(hinge([0.0, 1.0, 0.0], s.x_axis, s.ceiling), s.x_axis);
            airflow::push(host, b, &Flow { pos: *pos, direction: dir, airflow: AIRFLOW * s.rpm, layers: &RING });
            continue;
        };
        let axes = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]].map(|a| b.direction(body, a).unwrap_or(a));
        let dir = blades(hinge(axes.map(|a| a[1]), s.x_axis, s.ceiling), s.x_axis);
        airflow::push(host, b, &Flow { pos: *pos, direction: dir, airflow: AIRFLOW * s.rpm, layers: &RING });
        let (Some(at), Some(dir)) = (b.to_world(body, middle), b.direction(body, dir)) else { continue };
        // Набегающий поток, как и в оригинале, меряется вдоль оси вала, а не наклонённых лопастей.
        let v = b.velocity(body, at);
        let along = (0..3).map(|i| v[i] * axes[1][i]).sum();
        s.thrust = thrust(s.rpm, along, b.air_pressure(at[1]));
        let push = dir.map(|c| c * s.thrust * bodies::TICK);
        crate::forces::record(b, body, crate::forces::Group::Propulsion, at, push);
        b.push(body, push, at);
    }
}

fn float(data: &Compound, key: &str) -> f64 {
    match data.get(&key.into()) {
        Some(Tag::Double(v)) => f64::from_bits(*v),
        _ => 0.0,
    }
}

fn tooltip(host: &dyn ClientHost, target: &goggles::Target<'_>, tip: &mut goggles::Tooltip<'_>) {
    let Some(data) = target.data(host) else { return };
    let rpm = float(&data, SPEED);
    if rpm.abs() <= STILL {
        return;
    }
    airflow::lines(host, tip, "aeronautics.smart_propeller", float(&data, THRUST), AIRFLOW * rpm);
}

struct Propeller;

#[mod_api::horizon_part]
impl BlockEntityPart for Propeller {
    fn block_entity_ticks(&self, _: &dyn Host, e: &mut BlockEntityTicksEvent<'_>) {
        e.ticks = true;
    }

    fn block_entity_tick(&self, host: &mut dyn ServerHost, e: &mut BlockEntityTickEvent<'_>) {
        *e.reply = BlockEntityTickReply::Unchanged;
        let dim = host.dimension().to_owned();
        let Some(level) = host.level(&dim) else { return };
        let text = level.block_state(&*host, e.pos).and_then(|s| host.block_state_string(s)).unwrap_or_default();
        let state = State::new(&text);
        let target = f64::from(kinetics::speed(&*host, e.pos)) * if state.is("reversed") { -1.0 } else { 1.0 };
        let (rpm, thrust, sync) = {
            let mut worlds = worlds();
            let world = worlds.entry(dim).or_default();
            let now = world.tick;
            let s = world.blocks.entry(e.pos).or_insert_with(|| Spinning { rpm: float(&e.entity.nbt, SPEED), x_axis: false, ceiling: false, seen: now, thrust: 0.0, running: false });
            s.rpm += (target - s.rpm) * SPIN_UP;
            if (target - s.rpm).abs() < 0.01 {
                s.rpm = target;
            }
            (s.x_axis, s.ceiling, s.seen) = (state.axis() == Some(Axis::X), state.is("ceiling"), now);
            (s.rpm, s.thrust, now.is_multiple_of(10))
        };
        let changed = (rpm - float(&e.entity.nbt, SPEED)).abs() > 0.01 || (thrust - float(&e.entity.nbt, THRUST)).abs() > 0.01;
        if sync && changed {
            e.entity.nbt.insert(SPEED.into(), Tag::Double(rpm.to_bits()));
            e.entity.nbt.insert(THRUST.into(), Tag::Double(thrust.to_bits()));
            *e.reply = BlockEntityTickReply::Changed;
            host.block_entity_sync(e.pos);
        }
    }

    fn block_entity_update_tag(&self, e: &mut BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        let mut out = Compound::default();
        for key in [SPEED, THRUST] {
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
        let rpm = float(&e.entity.nbt, SPEED);
        let Some(text) = host.block_state_string(e.state).filter(|_| rpm.abs() > STILL) else { return };
        let state = State::new(&text);
        let x_axis = state.axis() == Some(Axis::X);
        let direction = blades(shown_hinge(e.pos, x_axis, state.is("ceiling")), x_axis);
        // Одна частица за тик на любой скорости.
        airflow::show(host, &Flow { pos: e.pos, direction, airflow: AIRFLOW * rpm, layers: &RING }, Look { amount: 4.0, smoothing: 0.0, max: 1 }, &mut || airflow::ring(&RING[0], direction));
    }

    fn block_entity_submit(&self, host: &dyn ClientHost, e: &mut BlockEntitySubmitEvent<'_>) {
        let Some(text) = host.block_state_string(e.state) else { return };
        let state = State::new(&text);
        let x_axis = state.axis() == Some(Axis::X);
        let angle = shown_hinge(e.pos, x_axis, state.is("ceiling")) as f32;
        let rpm = kinetics::client_speed(e.pos);
        let d = &mut *e.draw;
        d.push();
        // Наклон, затем поворот модели к своей оси.
        d.rotate_about(if x_axis { [0.0, 0.0, -1.0] } else { [1.0, 0.0, 0.0] }, angle, [0.5; 3]);
        d.rotate_about([0.0, 1.0, 0.0], if x_axis { -90.0 } else { 180.0 }, [0.5; 3]);
        d.push();
        d.translate([0.0, -1.0 / 16.0, 0.0]);
        draw::model(d, HINGE);
        d.pop();
        d.translate([0.0, 10.0 / 16.0, 0.0]);
        draw::spin(d, Axis::Y, rpm, e.pos);
        draw::model(d, BLADES[state.is("reversed") as usize]);
        d.still();
        d.pop();
    }
}

#[mod_api::horizon_part]
impl BlockPart for Propeller {
    /// Шарнир качается вдоль взгляда игрока; на потолке винт висит вниз.
    fn state_for_placement(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::StateForPlacementEvent<'_>) -> Option<Option<BlockState>> {
        let text = level.state_string(e.state)?;
        let turn = (e.context.yaw / 90.0).round() as i32;
        let axis = if turn.rem_euclid(2) == 0 { "z" } else { "x" };
        let text = State::new(&text).with("axis", axis);
        let text = State::new(&text).with("ceiling", if e.context.face == Direction::Down { "true" } else { "false" });
        level.block_state_id(&text).map(Some)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blades_follow_the_vertical_up_to_45_degrees() {
        for x_axis in [true, false] {
            let lean = |deg: f64| {
                let (s, c) = deg.to_radians().sin_cos();
                if x_axis { [s, c, 0.0] } else { [0.0, c, s] }
            };
            let dir = blades(hinge(lean(30.0), x_axis, false), x_axis);
            assert!((0..3).all(|i| (dir[i] - lean(30.0)[i]).abs() < 1e-9), "{dir:?}");
            assert!((hinge(lean(80.0), x_axis, false) - 45.0).abs() < 1e-9);
            assert_eq!(hinge([0.0, 1.0, 0.0], x_axis, true), 180.0);
        }
    }

    #[test]
    fn thrust_fades_with_speed_and_height() {
        assert_eq!(thrust(-64.0, 0.0, 1.0), 64.0);
        assert_eq!(thrust(-64.0, 0.0, 0.5), 32.0);
        assert!((thrust(-64.0, 3.2, 1.0) - 32.0).abs() < 1e-9);
        assert_eq!(thrust(-64.0, 6.4, 1.0), 0.0);
        assert_eq!(thrust(-64.0, -5.0, 1.0), 64.0);
    }
}
