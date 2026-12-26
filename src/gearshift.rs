//! Направленная коробка передач: сигнал с прямой стороны пропускает вращение, с обратной —
//! разворачивает, без сигнала или с обеих сторон валы разъединены.
//! Поведение — как у `DirectionalGearshiftBlock(Entity)` Create Simulated (MIT),
//! `THIRD_PARTY_NOTICES.md`.

use mod_api::{BlockEntityPart, BlockEntitySubmitEvent, BlockEntityTickEvent, BlockEntityTickReply, BlockEntityTicksEvent, BlockPart, BlockState, BlockUpdateFlags, ClientHost, Direction, Host, Registrar, ServerHost};
use physblock::api::kinetics::{self, KineticBlock, Shape};
use physblock::api::{Axis, State, draw};

pub const ID: &str = "physblock_aeronautics:directional_gearshift";
const BARREL: &str = "simulated:block/directional_gearshift/barrel";
const BARREL_SHAFT: &str = "simulated:block/directional_gearshift/barrel_shaft";

type Pos = [i32; 3];

/// Скорость половины вала, дальней от источника.
fn far(state: &State<'_>) -> f32 {
    match (state.is("left_powered"), state.is("right_powered")) {
        (true, false) => 1.0,
        (false, true) => -1.0,
        _ => 0.0,
    }
}

pub fn register(r: &mut dyn Registrar) {
    let kind = KineticBlock::new(ID).shape(|s| Shape::split(kinetics::cross_axis(s), far(s))).register(r);
    let _ = r.block_entity_part(&kind, Part);
    for m in [BARREL, BARREL_SHAFT] {
        draw::load_model(m);
    }
}

pub(crate) fn step(d: Direction) -> Pos {
    match d {
        Direction::Down => [0, -1, 0],
        Direction::Up => [0, 1, 0],
        Direction::North => [0, 0, -1],
        Direction::South => [0, 0, 1],
        Direction::West => [-1, 0, 0],
        Direction::East => [1, 0, 0],
    }
}

fn name(v: Pos) -> &'static str {
    match v {
        [0, -1, 0] => "down",
        [0, 1, 0] => "up",
        [0, 0, -1] => "north",
        [0, 0, 1] => "south",
        [-1, 0, 0] => "west",
        _ => "east",
    }
}

/// Куда смотрит игрок: ближайшая из шести сторон и ближайшая горизонтальная.
pub(crate) fn gaze(yaw: f32, pitch: f32) -> (Pos, Pos) {
    let (sy, cy) = yaw.to_radians().sin_cos();
    let (sp, cp) = pitch.to_radians().sin_cos();
    let flat = if sy.abs() > cy.abs() { [-sy.signum() as i32, 0, 0] } else { [0, 0, cy.signum() as i32] };
    let up = sp.abs() > sy.abs().max(cy.abs()) * cp;
    (if up { [0, -sp.signum() as i32, 0] } else { flat }, flat)
}

/// Прямая сторона и `axis_along_first`: к соседнему валу, а без него — валом от игрока.
fn placed(look: Pos, flat: Pos, shaft: Option<Axis>, sneaking: bool) -> (Pos, bool) {
    let axis = [Axis::X, Axis::Y, Axis::Z][look.iter().position(|v| *v != 0).unwrap_or(0)];
    if let Some(shaft) = shaft.filter(|a| *a != axis && !sneaking) {
        return (look, shaft == Axis::X || shaft == Axis::Y && axis == Axis::X);
    }
    // Против часовой стрелки от взгляда.
    let [x, _, z] = if look[1] == 0 { look } else { flat };
    let dark = [z, 0, -x];
    let along = if look[1] == 0 { axis == Axis::X } else { flat[2] != 0 };
    (if sneaking { dark.map(|v| -v) } else { dark }, along)
}

struct Part;

#[mod_api::horizon_part]
impl BlockPart for Part {
    fn state_for_placement(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::StateForPlacementEvent<'_>) -> Option<Option<BlockState>> {
        let text = level.state_string(e.state)?;
        let c = e.context;
        let (look, flat) = gaze(c.yaw, c.pitch);
        let (facing, along) = placed(look, flat, kinetics::preferred_axis(level, [c.pos.x, c.pos.y, c.pos.z]), c.sneaking);
        let text = State::new(&text).with("facing", name(facing));
        level.block_state_id(&State::new(&text).with("axis_along_first", if along { "true" } else { "false" })).map(Some)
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
        let Some(text) = level.block_state(&*host, e.pos).and_then(|s| host.block_state_string(s)) else { return };
        let state = State::new(&text);
        let Some(left) = state.facing() else { return };
        let lit = |d: Direction| {
            let v = step(d);
            let on = level.signal(&*host, [0, 1, 2].map(|i| e.pos[i] + v[i]), d).unwrap_or(0) > 0;
            if on { "true" } else { "false" }
        };
        let new = state.with("left_powered", lit(left));
        let new = State::new(&new).with("right_powered", lit(opposite(left)));
        if new != text && let Some(id) = host.block_state_id(&new) {
            let _ = level.set_block(host, e.pos, id, BlockUpdateFlags::CLIENTS);
        }
    }

    fn block_entity_submit(&self, host: &dyn ClientHost, e: &mut BlockEntitySubmitEvent<'_>) {
        let Some(text) = host.block_state_string(e.state) else { return };
        let state = State::new(&text);
        let Some(facing) = state.facing() else { return };
        let axis = kinetics::cross_axis(&state);
        let upright = axis == Axis::Y || step(facing)[1] != 0 && !state.is("axis_along_first");
        let (speed, far) = (kinetics::client_speed(e.pos), far(&state));
        let (x, y) = ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0]);
        let (around, turn) = match facing {
            Direction::Down => (x, -90.0),
            Direction::Up => (x, 90.0),
            Direction::North => (y, 0.0),
            Direction::South => (y, 180.0),
            Direction::West => (y, 90.0),
            Direction::East => (y, 270.0),
        };
        let pos = e.pos;
        let d = &mut *e.draw;
        // Барабан: на прямой передаче крутится вместе с валом, на обратной крутятся его шестерни.
        for part in 0..3 {
            d.push();
            if far > 0.0 {
                draw::spin(d, axis, speed, pos);
            }
            d.rotate_about(around, turn, [0.5; 3]);
            if upright {
                d.rotate_about([0.0, 0.0, 1.0], 90.0, [0.5; 3]);
            }
            if part == 1 {
                d.rotate_about([0.0, 0.0, 1.0], 180.0, [0.5; 3]);
            }
            if part == 0 {
                draw::model(d, BARREL);
            } else {
                if far < 0.0 {
                    draw::spin(d, Axis::Y, speed, [0; 3]);
                }
                draw::model(d, BARREL_SHAFT);
            }
            d.still();
            d.pop();
        }
    }
}

fn opposite(d: Direction) -> Direction {
    match d {
        Direction::Down => Direction::Up,
        Direction::Up => Direction::Down,
        Direction::North => Direction::South,
        Direction::South => Direction::North,
        Direction::West => Direction::East,
        Direction::East => Direction::West,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_one_powered_side_connects() {
        let of = |l: bool, r: bool| far(&State::new(&format!("x:y[left_powered={l},right_powered={r}]")));
        assert_eq!([of(false, false), of(true, false), of(false, true), of(true, true)], [0.0, 1.0, -1.0, 0.0]);
    }

    #[test]
    fn placement_joins_a_shaft_or_runs_from_the_player() {
        let north = [0, 0, -1];
        // Без валов вал идёт вдоль взгляда, прямая сторона слева.
        let (facing, along) = placed(north, north, None, false);
        assert_eq!((facing, along), ([-1, 0, 0], false));
        assert_eq!(kinetics::cross_axis(&State::new("x:y[facing=west,axis_along_first=false]")), Axis::Z);
        assert_eq!(placed(north, north, None, true).0, [1, 0, 0]);
        // Рядом вал поперёк взгляда: блок встаёт на него лицом от игрока.
        assert_eq!(placed(north, north, Some(Axis::X), false), (north, true));
        assert_eq!(placed(north, north, Some(Axis::Y), false), (north, false));
        let east = [1, 0, 0];
        assert_eq!(placed(east, east, Some(Axis::Y), false), (east, true));
        assert_eq!(placed(east, east, None, false), (north, true));
    }
}
