//! Опора блоков, которые держатся за соседа: можно ли поставить и когда отвалиться
//! (`canSurvive` и `neighborChanged` оригинала; Create Simulated, MIT).

use mod_api::{BlockPart, BlockState, CanSurviveEvent, LevelHost, LevelTicksHost, UpdateShapeEvent};
use physblock::api::{State, opposite};

type Pos = [i32; 3];

/// Клетка за спиной блока: против его `facing`.
fn behind(pos: mod_api::BlockPos, state: &State<'_>) -> Option<Pos> {
    let n = crate::link_receivers::normal(state.facing()?);
    Some([pos.x - n[0], pos.y - n[1], pos.z - n[2]])
}

/// Опора годится, если её не заменить другим блоком, как траву или воду.
fn lasting(level: &dyn LevelHost, p: Pos) -> Option<bool> {
    level.block_states().replaceable(level.block_state(p)?).map(|r| !r)
}

/// Ответ на `can_survive` блока, которому хватает любой опоры с коллизией.
pub fn touches(level: &dyn LevelHost, e: &CanSurviveEvent) -> Option<bool> {
    let text = level.state_string(e.state)?;
    level.collision_shape(behind(e.pos, &State::new(&text))?).map(|s| !s.is_empty())
}

/// Ответ на `update_shape`: воздух, если изменился сосед за спиной и `held` о нём говорит «нет».
pub fn falls(level: &dyn LevelTicksHost, e: &UpdateShapeEvent, held: impl Fn(&dyn LevelTicksHost, Pos) -> Option<bool>) -> Option<BlockState> {
    let text = level.state_string(e.state)?;
    let state = State::new(&text);
    if state.facing() != Some(opposite(e.direction)) || held(level, behind(e.pos, &state)?) != Some(false) {
        return None;
    }
    level.block_state_id("minecraft:air")
}

/// Приёмники связи: стоят на всём, что не заменяется.
pub struct Receiver;

#[mod_api::horizon_part]
impl BlockPart for Receiver {
    fn can_survive(&self, level: &dyn LevelHost, e: &mut CanSurviveEvent) -> Option<bool> {
        let text = level.state_string(e.state)?;
        lasting(level, behind(e.pos, &State::new(&text))?)
    }

    fn update_shape(&self, level: &mut dyn LevelTicksHost, e: &mut UpdateShapeEvent) -> Option<BlockState> {
        falls(level, e, |level, p| level.block_states().replaceable(level.block_state(p)?).map(|r| !r))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn support_is_behind_the_face() {
        let at = mod_api::BlockPos { x: 1, y: 2, z: 3 };
        for (facing, want) in [("up", [1, 1, 3]), ("down", [1, 3, 3]), ("north", [1, 2, 4]), ("east", [0, 2, 3])] {
            assert_eq!(behind(at, &State::new(&format!("a:b[facing={facing}]"))), Some(want), "{facing}");
        }
        assert_eq!(behind(at, &State::new("a:b")), None);
    }
}
