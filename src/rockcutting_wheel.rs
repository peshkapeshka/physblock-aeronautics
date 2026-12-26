//! Камнерезное колесо: рабочая часть буровой головы. Липнет к соседям без клея, на собранной
//! голове крутится и говорит ей, где грызть. Поведение — как у `RockCuttingWheelBlock(Entity)`,
//! `RockCuttingWheelActor` и `RockCuttingWheelRenderer` Create Offroad (MIT),
//! `THIRD_PARTY_NOTICES.md`.

use crate::borehead_bearing as head;
use crate::materials::{self, Material};
use mod_api::{
    BlockEntityClientTickEvent, BlockEntityClientTicksEvent, BlockEntityPart, BlockEntitySubmitEvent, BlockEntityTickEvent, BlockEntityTickReply, BlockEntityTicksEvent, BlockEntityUpdateTagEvent, BlockPart, BlockState,
    BlockUpdateFlags, ClientHost, Compound, Direction, Host, Registrar, ServerHost, Tag,
};
use physblock::api::contraptions::{self, Actor, ActorContext, BlockRules};
use physblock::api::{Axis, State, draw, wheels, wrench};
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

pub const ID: &str = "physblock_aeronautics:rockcutting_wheel";
const WHEEL: &str = "offroad:block/rockcutting_wheel/wheel";
/// Середина, вокруг которой колесо грызёт, — на блок впереди него.
const AHEAD: f64 = 1.0;
/// Колесо крутится быстрее головы и догоняет цель на эту долю за тик.
const GEAR: f64 = 8.0;
const CHASE: f64 = 0.3;
/// Подшипник и место колеса относительно первой клетки перед ним.
const LINK: &str = "PbHead";

type Pos = [i32; 3];

/// Угол колеса на экране.
#[derive(Clone, Copy, Default)]
struct Roll {
    before: f64,
    now: f64,
    target: f64,
}

static ROLLS: LazyLock<Mutex<HashMap<Pos, Roll>>> = LazyLock::new(Default::default);

pub fn register(r: &mut dyn Registrar) {
    let kind = r.block_entity_type(ID).blocks(&[ID]).build();
    let _ = r.block_entity_part(&kind, Part);
    BlockRules::new().attached_to(|s, side| s.facing() != Some(side)).supports(|s, side| s.facing() != Some(side)).register(ID);
    contraptions::actor(ID, Cutter);
    materials::set(ID, Material::weight(4.0));
    // `TireLike.ROCKCUTTING_WHEEL`: ещё и шина.
    wheels::tire(ID, 0.8, WHEEL);
    wrench::allow(ID);
    // Ключом по лицу — повернуть само колесо.
    wrench::on_use(ID, |host, u| {
        u.state.facing() == Some(u.face) && {
            let next = u.state.with("axis_along_first", if u.state.is("axis_along_first") { "false" } else { "true" });
            host.block_state_id(&next).is_some_and(|s| u.level.set_block(host, u.pos, s, BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS).is_ok())
        }
    });
}

struct Cutter;

impl Actor for Cutter {
    fn reach(&self, _: &State<'_>) -> f64 {
        AHEAD
    }

    fn tick(&self, _: &mut dyn ServerHost, actor: &mut ActorContext<'_>) {
        head::cutting(actor.level.dimension_id(), actor.contraption, actor.pos, actor.point);
    }
}

/// Ось, вокруг которой катится колесо.
fn roll_axis(facing: Direction, along: bool) -> Axis {
    match facing {
        Direction::Up | Direction::Down => if along { Axis::Z } else { Axis::X },
        Direction::North | Direction::South => if along { Axis::Y } else { Axis::X },
        Direction::East | Direction::West => if along { Axis::Z } else { Axis::Y },
    }
}

/// `reverseRotation`: крутить ли колесо в обратную сторону. У оси вращения головы колёса
/// катятся к середине, дальше от неё — вдоль вращения. `bearing` — ось головы, `ahead` —
/// голова крутится вокруг положительного конца оси, `at` — место колеса на ней.
fn reversed(bearing: Axis, ahead: bool, facing: Direction, along: bool, at: Pos) -> bool {
    let [x, y, z] = at;
    if Axis::of(facing) != bearing {
        return false;
    }
    let positive = matches!(facing, Direction::Up | Direction::South | Direction::East);
    match roll_axis(facing, along) {
        Axis::Z if z != 0 => z < 0,
        Axis::Z if bearing == Axis::X => (y > 0) == ahead,
        Axis::Z => (x > 0) != ahead,
        Axis::Y if y != 0 => (y > 0) == positive,
        Axis::Y if bearing == Axis::Z => (positive == (x > 0)) != ahead,
        Axis::Y => (positive == (z > 0)) == ahead,
        Axis::X if x != 0 => (x > 0) != (facing == Direction::Down),
        Axis::X if bearing == Axis::Y => (positive == (z > 0)) != ahead,
        Axis::X => (y > 0) == ahead,
    }
}

fn link(data: &Compound) -> Option<(Pos, Pos)> {
    match data.get(&LINK.into()) {
        Some(Tag::IntArray(v)) if v.len() == 6 => Some(([v[0], v[1], v[2]], [v[3], v[4], v[5]])),
        _ => None,
    }
}

/// Поворот блока лицом вверх к `facing`: сперва вокруг X, затем вокруг Z (`Direction.getRotation`).
fn lean(facing: Direction) -> (f32, f32) {
    match facing {
        Direction::Up => (0.0, 0.0),
        Direction::Down => (180.0, 0.0),
        Direction::North => (90.0, 180.0),
        Direction::South => (90.0, 0.0),
        Direction::West => (90.0, 90.0),
        Direction::East => (90.0, -90.0),
    }
}

/// Стоит ли колесо «поперёк» в осях блока, повёрнутого лицом вверх.
fn sideways(facing: Direction, along: bool) -> bool {
    !matches!(facing, Direction::East | Direction::West) != along
}

struct Part;

#[mod_api::horizon_part]
impl BlockPart for Part {
    fn state_for_placement(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::StateForPlacementEvent<'_>) -> Option<Option<BlockState>> {
        crate::velocity_sensor::placement(level, e)
    }
}

#[mod_api::horizon_part]
impl BlockEntityPart for Part {
    fn block_entity_ticks(&self, _: &dyn Host, e: &mut BlockEntityTicksEvent<'_>) {
        e.ticks = true;
    }

    /// Клиенту нужно знать, какая голова крутит колесо и где оно на ней.
    fn block_entity_tick(&self, host: &mut dyn ServerHost, e: &mut BlockEntityTickEvent<'_>) {
        *e.reply = BlockEntityTickReply::Unchanged;
        let now = head::holder(host.dimension(), e.pos);
        if now == link(&e.entity.nbt) {
            return;
        }
        match now {
            Some((a, b)) => {
                e.entity.nbt.insert(LINK.into(), Tag::IntArray([a[0], a[1], a[2], b[0], b[1], b[2]].to_vec().into()));
            }
            None => {
                e.entity.nbt.remove(&LINK.into());
            }
        }
        *e.reply = BlockEntityTickReply::Changed;
        host.block_entity_sync(e.pos);
    }

    fn block_entity_update_tag(&self, e: &mut BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        let mut out = Compound::default();
        out.insert(LINK.into(), crate::materials::sent(&e.entity.nbt, LINK));
        Some(out)
    }

    fn block_entity_client_ticks(&self, _: &dyn ClientHost, e: &mut BlockEntityClientTicksEvent<'_>) {
        e.ticks = true;
    }

    fn block_entity_client_tick(&self, host: &mut dyn ClientHost, e: &mut BlockEntityClientTickEvent<'_>) {
        let mut rolls = head::lock(&ROLLS);
        let Some((bearing, at)) = link(&e.entity.nbt) else {
            rolls.remove(&e.pos);
            return;
        };
        if rolls.len() > 4096 {
            rolls.clear();
        }
        let roll = rolls.entry(e.pos).or_default();
        if let (Some(h), Some(text)) = (head::shown(bearing), host.block_state_string(e.state)) {
            let s = State::new(&text);
            if let (true, Some(facing)) = (h.cutting, s.facing()) {
                let back = reversed(h.axis, h.spin > 0.0, facing, s.is("axis_along_first"), at);
                roll.target = roll.now + h.spin * if back { -GEAR } else { GEAR };
            }
        }
        roll.before = roll.now;
        roll.now += (roll.target - roll.now) * CHASE;
        if roll.now.abs() > 36000.0 {
            let whole = (roll.now / 360.0).trunc() * 360.0;
            (roll.before, roll.now, roll.target) = (roll.before - whole, roll.now - whole, roll.target - whole);
        }
    }

    fn block_entity_submit(&self, host: &dyn ClientHost, e: &mut BlockEntitySubmitEvent<'_>) {
        let Some(text) = host.block_state_string(e.state) else { return };
        let s = State::new(&text);
        let Some(facing) = s.facing() else { return };
        let roll = head::lock(&ROLLS).get(&e.pos).copied().unwrap_or_default();
        let angle = (roll.before + (roll.now - roll.before) * f64::from(e.draw.partial())) as f32;
        let (x, z) = lean(facing);
        let d = &mut *e.draw;
        let middle = [0.5; 3];
        d.push();
        d.rotate_about([1.0, 0.0, 0.0], x, middle);
        d.rotate_about([0.0, 0.0, 1.0], z, middle);
        if sideways(facing, s.is("axis_along_first")) {
            d.rotate_about([0.0, 0.0, 1.0], 90.0, middle);
            d.translate([0.625, 0.5, 0.0]);
        } else {
            d.rotate_about([1.0, 0.0, 0.0], 90.0, middle);
            d.translate([0.0, 0.5, -0.625]);
        }
        d.rotate_about([0.0, 1.0, 0.0], angle, middle);
        draw::model(d, WHEEL);
        d.pop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [Direction; 6] = [Direction::Down, Direction::Up, Direction::North, Direction::South, Direction::West, Direction::East];

    fn turn(v: [f64; 3], axis: usize, degrees: f32) -> [f64; 3] {
        let (s, c) = f64::from(degrees).to_radians().sin_cos();
        let (a, b) = ((axis + 1) % 3, (axis + 2) % 3);
        let mut out = v;
        (out[a], out[b]) = (v[a] * c - v[b] * s, v[a] * s + v[b] * c);
        out
    }

    /// Где середина колеса и его ось после поворотов из `block_entity_submit`.
    fn drawn(facing: Direction, along: bool) -> ([i32; 3], Axis) {
        let (x, z) = lean(facing);
        let whole = |v: [f64; 3]| if sideways(facing, along) { turn(v, 2, 90.0) } else { turn(v, 0, 90.0) };
        let shift = if sideways(facing, along) { [0.625, 0.5, 0.0] } else { [0.0, 0.5, -0.625] };
        let out = |v: [f64; 3]| turn(turn(whole(v), 2, z), 0, x).map(|v| (v * 1000.0).round() as i32);
        let axis = [Axis::X, Axis::Y, Axis::Z][out([0.0, 1.0, 0.0]).iter().position(|v| *v != 0).unwrap()];
        (out(shift), axis)
    }

    #[test]
    fn the_wheel_sticks_out_of_the_face_and_rolls_about_its_shaft() {
        for facing in ALL {
            for along in [false, true] {
                let (at, axis) = drawn(facing, along);
                assert_eq!(axis, roll_axis(facing, along), "{facing:?} {along}");
                // Вынесено вперёд на 5/8 блока и на полблока вдоль своей оси: модель стоит на полу.
                let n = head::normal(facing);
                assert_eq!((0..3).map(|i| at[i] * n[i]).sum::<i32>(), 625, "{facing:?} {along} {at:?}");
                assert_eq!(at.iter().map(|v| v.abs()).sum::<i32>(), 1125);
            }
        }
    }

    #[test]
    fn opposite_wheels_roll_against_each_other() {
        for facing in ALL {
            for along in [false, true] {
                let (bearing, axis) = (Axis::of(facing), roll_axis(facing, along));
                assert_ne!(bearing, axis);
                // Соседи с двух сторон от оси, на обеих осях поперёк головы.
                for i in (0..3).filter(|i| [Axis::X, Axis::Y, Axis::Z][*i] != bearing) {
                    let mut at = [0; 3];
                    at[i] = 1;
                    let far = at.map(|v: i32| -v);
                    for ahead in [false, true] {
                        assert_ne!(reversed(bearing, ahead, facing, along, at), reversed(bearing, ahead, facing, along, far), "{facing:?} {along} {at:?}");
                    }
                }
            }
        }
        // Колесо сбоку головы не переворачивается.
        assert!(!reversed(Axis::Y, true, Direction::North, false, [1, 0, 0]));
    }

    #[test]
    fn link_survives_only_whole() {
        let mut nbt = Compound::default();
        assert_eq!(link(&nbt), None);
        nbt.insert(LINK.into(), Tag::IntArray(vec![1, 2, 3, 0, -1, 0].into()));
        assert_eq!(link(&nbt), Some(([1, 2, 3], [0, -1, 0])));
        nbt.insert(LINK.into(), Tag::IntArray(vec![1, 2].into()));
        assert_eq!(link(&nbt), None);
    }
}
