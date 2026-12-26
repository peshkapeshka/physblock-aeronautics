//! Поворотный подшипник: постройка перед ним держит угол, который крутит шестерня, или
//! вертится свободно; вал проходит насквозь. Поведение — как у `SwivelBearingBlock(Entity)`,
//! `SwivelBearingRenderer` и `SwivelBearingPlateBlock(Entity)` Create Simulated (MIT),
//! `THIRD_PARTY_NOTICES.md`. Сборку, шарнир и пластину ведёт physblock (`api::bearings`).

use mod_api::{
    BlockEntityClientTickEvent, BlockEntityClientTicksEvent, BlockEntityPart, BlockEntityTickEvent, BlockEntityTickReply, BlockEntityTicksEvent, BlockPart, BlockState, BlockUpdateFlags, ClientHost, Direction, Host, InteractionResult,
    ParticleKey, ParticleOptions, Registrar, ServerHost,
};
use std::sync::OnceLock;
use physblock::api::bearings::{self, Grip, Swivel};
use physblock::api::kinetics::{self, KineticBlock, Part, Shape};
use crate::materials::{self, Material};
use physblock::api::values::Modes;
use physblock::api::{State, goggles, opposite};

const ID: &str = "physblock_aeronautics:swivel_bearing";
const BUILT: &str = "PbBuilt";
const PLATE: &str = "physblock_aeronautics:swivel_bearing_link_block";
const COG: &str = "simulated:block/swivel_bearing/ironcog";
const SHAFT: &str = "simulated:block/pedal_shaft/shaft_sixteenth";
/// `maxSwivelBearingSpeed`, об/мин.
const MAX: f64 = 96.0;
/// `swivel_stiffness`, `swivel_damping`, `swivel_friction`.
const STIFFNESS: f64 = 1600.0;
const DAMPING: f64 = 40.0;
const FRICTION: f64 = 0.3;

static CRIT: OnceLock<ParticleKey> = OnceLock::new();

pub fn register(r: &mut dyn Registrar) {
    let _ = CRIT.set(r.particle_key("minecraft:crit"));
    let whole: fn(&State<'_>) -> bool = |s| !s.is("assembled");
    let kind = KineticBlock::new(ID)
        .shape(|s| {
            let facing = s.facing().unwrap_or(mod_api::Direction::Up);
            if s.is("assembled") { Shape::one(opposite(facing)) } else { Shape::through(s.axis().unwrap_or(physblock::api::Axis::Y)) }
        })
        .outer_cog(|_| 0.0)
        .hide_shafts()
        .part(Part::up(COG).outer())
        .part(Part::south(SHAFT).when(whole))
        .part(Part::south(SHAFT).back())
        .register(r);
    let _ = r.block_entity_part(&kind, Bearing);
    let plate = KineticBlock::new(PLATE).front_shaft().hide_shafts().part(Part::south(SHAFT)).register(r);
    let _ = r.block_entity_part(&plate, Plate);
    Modes::icons("lock", "simulated.scroll_option.swivel_default_locked")
        .mode("always_locked", "simulated.generic.swivel_default_always_locked", [1, 10])
        .mode("locked", "simulated.generic.swivel_default_locked", [1, 10])
        .mode("unlocked", "simulated.generic.swivel_default_unlocked", [0, 10])
        .mode("always_unlocked", "simulated.generic.swivel_default_always_unlocked", [0, 10])
        .register(ID);
    bearings::register_swivel(ID, PLATE, swing);
    for id in [ID, PLATE] {
        physblock::api::contraptions::BlockRules::new().immovable().register(id);
    }
    materials::set(PLATE, Material::weight(0.25));
    goggles::hover(ID, tooltip);
}

fn swing(t: &Swivel<'_>) -> Grip {
    if t.state.is("powered") {
        // Об/мин → градусы за тик.
        Grip::Hold { turn: t.cog.clamp(-MAX, MAX) * 0.3, stiffness: STIFFNESS, damping: DAMPING }
    } else {
        Grip::Free { friction: FRICTION }
    }
}

/// `LockingSetting.shouldLock`: держать ли угол при таком сигнале.
fn locks(mode: &str, signal: bool) -> bool {
    match mode {
        "always_locked" => true,
        "always_unlocked" => false,
        "unlocked" => signal,
        _ => !signal,
    }
}

fn tooltip(host: &dyn ClientHost, target: &goggles::Target<'_>, tip: &mut goggles::Tooltip<'_>) {
    if target.state.is("assembled") && target.pos.is_some_and(|p| f64::from(kinetics::client_outer_speed(p)).abs() > MAX) {
        let text = |key: &str| host.translate(&format!("simulated.swivel_bearing.{key}")).unwrap_or_default();
        tip.spans(0, vec![(text("too_fast"), goggles::GOLD)]);
        tip.wrapped(host, &text("too_fast_error"));
    }
}

/// Пустой рукой — собрать или разобрать; у пластины — то же для подшипника под ней.
fn toggle(host: &mut dyn ServerHost, click: &mod_api::BlockClick<'_>) -> Option<InteractionResult> {
    let hand = mod_api::LivingRef::new(host.player(click.player)?.entity());
    if hand.hand_item(&*host, mod_api::Hand::Main).is_some() {
        return None;
    }
    if hand.entity().is_shift_key_down(&*host).unwrap_or(false) {
        return Some(InteractionResult::Fail);
    }
    bearings::toggle(&*host, click.pos, click.player);
    Some(InteractionResult::Success)
}

struct Bearing;
struct Plate;

#[mod_api::horizon_part]
impl BlockPart for Bearing {
    fn state_for_placement(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::StateForPlacementEvent<'_>) -> Option<Option<BlockState>> {
        kinetics::directional_placement(level, e).map(Some)
    }

    fn use_without_item(&self, host: &mut dyn ServerHost, e: &mut mod_api::UseWithoutItemEvent<'_>) -> Option<InteractionResult> {
        toggle(host, e.click)
    }
}

#[mod_api::horizon_part]
impl BlockPart for Plate {
    fn use_without_item(&self, host: &mut dyn ServerHost, e: &mut mod_api::UseWithoutItemEvent<'_>) -> Option<InteractionResult> {
        toggle(host, e.click)
    }
}

#[mod_api::horizon_part]
impl BlockEntityPart for Plate {}

#[mod_api::horizon_part]
impl BlockEntityPart for Bearing {
    fn block_entity_ticks(&self, _: &dyn Host, e: &mut BlockEntityTicksEvent<'_>) {
        e.ticks = true;
    }

    fn block_entity_tick(&self, host: &mut dyn ServerHost, e: &mut BlockEntityTickEvent<'_>) {
        *e.reply = BlockEntityTickReply::Unchanged;
        let dim = host.dimension().to_owned();
        let Some(level) = host.level(&dim) else { return };
        let Some(text) = level.block_state(&*host, e.pos).and_then(|s| host.block_state_string(s)) else { return };
        let state = State::new(&text);
        let lock = locks(state.get("lock").unwrap_or("locked"), level.has_neighbor_signal(&*host, e.pos));
        if lock != state.is("powered")
            && let Some(new) = host.block_state_id(&state.with("powered", if lock { "true" } else { "false" }))
        {
            let _ = level.set_block(host, e.pos, new, BlockUpdateFlags::CLIENTS);
        }
        // Достижение — за каждую сборку.
        let (built, known) = (state.is("assembled"), e.entity.nbt.get(&BUILT.into()).is_some());
        if built != known {
            if built {
                crate::sky::earn(&dim, e.pos, "you_spin_me_right_round");
                e.entity.nbt.insert(BUILT.into(), mod_api::Tag::Byte(1));
            } else {
                e.entity.nbt.remove(&BUILT.into());
            }
            *e.reply = BlockEntityTickReply::Changed;
        }
    }

    fn block_entity_client_ticks(&self, _: &dyn ClientHost, e: &mut BlockEntityClientTicksEvent<'_>) {
        e.ticks = true;
    }

    /// Искры, когда шестерня быстрее предела.
    fn block_entity_client_tick(&self, host: &mut dyn ClientHost, e: &mut BlockEntityClientTickEvent<'_>) {
        if f64::from(kinetics::client_outer_speed(e.pos)).abs() <= MAX {
            return;
        }
        let Some(facing) = host.block_state_string(e.state).and_then(|s| State::new(&s).facing()) else { return };
        let n = match facing {
            Direction::Down => [0, -1, 0],
            Direction::Up => [0, 1, 0],
            Direction::North => [0, 0, -1],
            Direction::South => [0, 0, 1],
            Direction::West => [-1, 0, 0],
            Direction::East => [1, 0, 0],
        };
        for _ in 0..2 {
            let at = [0, 1, 2].map(|i| {
                let spread = if n[i] == 0 { crate::gas_fx::rand() - 0.5 } else { 0.0 };
                f64::from(e.pos[i]) + 0.5 + f64::from(n[i]) * 7.0 / 16.0 + spread
            });
            if let Some(crit) = CRIT.get() {
                let _ = host.add_particle(&ParticleOptions::simple(*crit), physblock::api::bodies::shown(at), [0.0; 3]);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redstone_picks_the_lock() {
        assert!(locks("always_locked", false) && locks("always_locked", true));
        assert!(!locks("always_unlocked", false) && !locks("always_unlocked", true));
        assert!(locks("locked", false) && !locks("locked", true));
        assert!(!locks("unlocked", false) && locks("unlocked", true));
    }

    #[test]
    fn cog_turns_the_target_up_to_96_rpm() {
        let at = |state, cog| swing(&Swivel { dimension: "", pos: [0; 3], state: State::new(state), cog, angle: 0.0 });
        assert_eq!(at("a:b[powered=true]", 200.0), Grip::Hold { turn: 96.0 * 0.3, stiffness: STIFFNESS, damping: DAMPING });
        assert_eq!(at("a:b[powered=true]", -10.0), Grip::Hold { turn: -3.0, stiffness: STIFFNESS, damping: DAMPING });
        assert_eq!(at("a:b[powered=false]", 64.0), Grip::Free { friction: FRICTION });
    }
}
