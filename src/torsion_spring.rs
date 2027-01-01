//! Торсионная пружина: выходной вал поворачивается вслед за входом до заданного угла, а когда
//! вход встал — возвращается; сигнал удерживает его на месте. Поведение — как у
//! `TorsionSpringBlock(Entity)`, `TorsionSpringRenderer` Create Simulated (MIT),
//! `THIRD_PARTY_NOTICES.md`.

use crate::steering_wheel::{Reading, STEP, comparator, float};
use mod_api::{
    BlockEntityClientTickEvent, BlockEntityClientTicksEvent, BlockEntityPart, BlockEntitySubmitEvent, BlockEntityTickEvent, BlockEntityTickReply, BlockEntityTicksEvent, BlockEntityUpdateTagEvent, BlockPart, BlockState, BlockUpdateFlags,
    ClientHost, Compound, Direction, Host, NeighbourUpdate, Registrar, ServerHost, Tag,
};
use physblock::api::kinetics::{self, KineticBlock, Part as Model, Shape};
use physblock::api::values::{Amount, Limit};
use physblock::api::{State, draw, opposite};
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, MutexGuard};

const ID: &str = "physblock_aeronautics:torsion_spring";
const SPRING: &str = "simulated:block/torsion_spring/spring";
const ANGLE: &str = "Angle";
const TARGET: &str = "TargetAngle";
/// Последняя скорость входа: с ней пружина и возвращается.
const LAST: &str = "LastSpringSpeed";
const LIMIT: &str = "ScrollValue";

type Pos = [i32; 3];

static ANGLES: LazyLock<Mutex<HashMap<(String, Pos), Reading>>> = LazyLock::new(Default::default);
/// Угол на экране: прошлый тик, этот и когда блок виден.
static SHOWN: LazyLock<Mutex<HashMap<Pos, [f32; 2]>>> = LazyLock::new(Default::default);

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn normal(d: Direction) -> Pos {
    match d {
        Direction::Down => [0, -1, 0],
        Direction::Up => [0, 1, 0],
        Direction::North => [0, 0, -1],
        Direction::South => [0, 0, 1],
        Direction::West => [-1, 0, 0],
        Direction::East => [1, 0, 0],
    }
}

pub fn register(r: &mut dyn Registrar) {
    let facing = |s: &State<'_>| s.facing().unwrap_or(Direction::Up);
    let kind = KineticBlock::new(ID)
        .shape(move |s| Shape::one(opposite(facing(s))))
        .second_shaft(move |s| Shape::one(facing(s)), 8.0)
        .stress_impact(16.0)
        .part(Model::south("create:block/shaft_half").second())
        .register(r);
    let _ = r.block_entity_part(&kind, Part);
    draw::load_model(SPRING);
    Amount {
        key: LIMIT,
        side_key: None,
        title: "simulated.torsion_spring.angle_limit",
        row: "\u{27f3}",
        above: None,
        format: "%s°",
        min: 1,
        max: Limit::Fixed(360),
        step: 1,
        default: 90,
        clipboard: "Settings",
        slot: |s, face, _| {
            let out = normal(s.facing()?);
            let side = (0..3).all(|k| face[k] * out[k] == 0);
            side.then(|| (face, [0, 1, 2].map(|k| 0.5 + f64::from(face[k]) * 7.5 / 16.0 - f64::from(out[k]) * 5.0 / 16.0)))
        },
    }
    .register(ID);
}

fn limit(data: &Compound) -> f32 {
    match data.get(&LIMIT.into()) {
        Some(Tag::Int(v)) => (*v).clamp(1, 360) as f32,
        _ => 90.0,
    }
}

/// Куда идёт пружина; None — стоит на месте.
fn goal(input: f32, powered: bool, limit: f32) -> Option<f32> {
    if input != 0.0 {
        Some(limit * input.signum())
    } else if powered {
        None
    } else {
        Some(0.0)
    }
}

/// Скорость выхода на этот тик: `last` по модулю, под конец — ровно на остаток угла.
fn drive(angle: f32, goal: Option<f32>, last: f32) -> f32 {
    let left = goal.map_or(0.0, |g| g - angle);
    if left.abs() < 0.001 { 0.0 } else { (left / STEP).clamp(-last.abs(), last.abs()) }
}

struct Part;

#[mod_api::horizon_part]
impl BlockPart for Part {
    fn state_for_placement(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::StateForPlacementEvent<'_>) -> Option<Option<BlockState>> {
        kinetics::directional_placement(level, e).map(Some)
    }

    fn has_analog_output(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::HasAnalogOutputEvent) {
        e.output = level.state_string(e.state).is_some_and(|s| !matches!(State::new(&s).facing(), Some(Direction::Up | Direction::Down)));
    }

    fn analog_output(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::AnalogOutputEvent) {
        let Some(facing) = level.state_string(e.state).and_then(|s| State::new(&s).facing()) else { return };
        let key = (e.dimension.key().id().to_owned(), [e.pos.x, e.pos.y, e.pos.z]);
        e.output = comparator(facing, opposite(e.face), lock(&ANGLES).get(&key).copied().unwrap_or_default());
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
        let Some(text) = host.block_state_string(id) else { return };
        let state = State::new(&text);
        let powered = level.has_neighbor_signal(&*host, e.pos);
        if powered != state.is("powered")
            && let Some(new) = host.block_state_id(&state.with("powered", if powered { "true" } else { "false" }))
        {
            let _ = level.set_block(host, e.pos, new, BlockUpdateFlags::CLIENTS);
        }
        let nbt = &mut e.entity.nbt;
        let input = kinetics::speed(&*host, e.pos);
        let last = if input == 0.0 { float(nbt, LAST) } else { input };
        let goal = goal(input, powered, limit(nbt));
        let old = float(nbt, ANGLE);
        let turned = old + kinetics::outer_speed(&*host, e.pos) * STEP;
        // Дальше цели и в обратную сторону чужой привод пружину не уводит.
        let angle = match goal {
            Some(g) if (g - old) * (turned - old) > 0.0 => if (g - old).abs() <= (turned - old).abs() { g } else { turned },
            _ => old,
        };
        kinetics::set_second_speed(&*host, e.pos, drive(angle, goal, last));
        let mut changed = false;
        let target = goal.unwrap_or(angle);
        if goal == Some(0.0) && angle != 0.0 && float(nbt, TARGET) != 0.0 {
            crate::sky::earn(&dim, e.pos, "rewind_time");
        }
        for (key, was, now) in [(ANGLE, old, angle), (LAST, float(nbt, LAST), last), (TARGET, float(nbt, TARGET), target)] {
            if was != now {
                nbt.insert(key.into(), Tag::Float(now.to_bits()));
                changed = true;
            }
        }
        let now = Reading { angle, target: angle, limit: limit(nbt), held: false };
        if changed {
            *e.reply = BlockEntityTickReply::Changed;
        }
        if angle != old {
            host.block_entity_sync(e.pos);
        }
        if lock(&ANGLES).insert((dim, e.pos), now) != Some(now) {
            let _ = level.update_neighbors(host, e.pos, id, NeighbourUpdate::OutputSignal);
        }
    }

    fn block_entity_update_tag(&self, e: &mut BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        let mut out = Compound::default();
        out.insert(ANGLE.into(), Tag::Float(float(&e.entity.nbt, ANGLE).to_bits()));
        out.insert(LIMIT.into(), Tag::Int(limit(&e.entity.nbt) as i32));
        Some(out)
    }

    fn block_entity_client_ticks(&self, _: &dyn ClientHost, e: &mut BlockEntityClientTicksEvent<'_>) {
        e.ticks = true;
    }

    fn block_entity_client_tick(&self, _: &mut dyn ClientHost, e: &mut BlockEntityClientTickEvent<'_>) {
        let now = float(&e.entity.nbt, ANGLE);
        let mut shown = lock(&SHOWN);
        if shown.len() > 4096 {
            shown.clear();
        }
        let s = shown.entry(e.pos).or_insert([now; 2]);
        *s = [s[1], now];
    }

    fn block_entity_submit(&self, host: &dyn ClientHost, e: &mut BlockEntitySubmitEvent<'_>) {
        let Some(text) = host.block_state_string(e.state) else { return };
        let Some(facing) = State::new(&text).facing() else { return };
        let [old, now] = lock(&SHOWN).get(&e.pos).copied().unwrap_or([float(&e.entity.nbt, ANGLE); 2]);
        let d = &mut *e.draw;
        let angle = old + (now - old) * d.partial();
        d.still();
        d.push();
        d.rotate_about(normal(facing).map(|v| v.abs() as f32), angle, [0.5; 3]);
        draw::model_up(d, SPRING, facing);
        d.pop();
    }
}

pub fn unload(dim: &str) {
    lock(&ANGLES).retain(|(d, _), _| d != dim);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_holds_and_returns() {
        assert_eq!(goal(32.0, false, 90.0), Some(90.0));
        assert_eq!(goal(-32.0, true, 90.0), Some(-90.0));
        assert_eq!((goal(0.0, true, 90.0), goal(0.0, false, 90.0)), (None, Some(0.0)));
        let run = |mut angle: f32, goal, last| {
            let mut ticks = 0;
            while drive(angle, goal, last) != 0.0 && ticks < 1000 {
                angle += drive(angle, goal, last) * STEP;
                ticks += 1;
            }
            (angle.round(), ticks)
        };
        assert_eq!(run(0.0, Some(90.0), 32.0), (90.0, 10));
        assert_eq!(run(90.0, Some(0.0), -32.0), (0.0, 10));
        assert_eq!(run(40.0, None, 32.0), (40.0, 0));
        assert_eq!(run(40.0, Some(0.0), 0.0), (40.0, 0));
    }
}
