//! Аналоговая трансмиссия: вал и шестерня вокруг него крутятся порознь, сигнал замедляет шестерню
//! относительно вала, полный — расцепляет их.
//! Поведение — как у `AnalogTransmissionBlock(Entity)` Create Simulated (MIT),
//! `THIRD_PARTY_NOTICES.md`.

use crate::gearshift::{gaze, step};
use mod_api::{BlockEntityPart, BlockEntityTickEvent, BlockEntityTickReply, BlockEntityTicksEvent, BlockEntityUpdateTagEvent, BlockPart, BlockState, BlockUpdateFlags, Compound, Direction, Host, Registrar, ServerHost, Tag};
use physblock::api::kinetics::{self, KineticBlock, Part as Detail};
use physblock::api::{Axis, State, goggles};

pub const ID: &str = "physblock_aeronautics:analog_transmission";
const SIGNAL: &str = "PbSignal";
const SIDES: [Direction; 6] = [Direction::Down, Direction::Up, Direction::North, Direction::South, Direction::West, Direction::East];

/// Скорость шестерни относительно вала при таком сигнале; 0 — расцеплены.
fn ratio(signal: i32) -> f32 {
    match signal {
        ..=0 => 1.0,
        15.. => 0.0,
        s => 1.0 - (s + 1) as f32 / 16.0,
    }
}

/// Шестерня раскрутила бы вал выше предела, поэтому они расцеплены.
fn too_fast(cog: f32, signal: i32) -> bool {
    let r = ratio(signal);
    r != 0.0 && (cog / r).abs() > kinetics::max_speed()
}

pub fn register(r: &mut dyn Registrar) {
    let kind = KineticBlock::new(ID).outer_cog(|_| 1.0).part(Detail::along_axis("simulated:block/analog_transmission/gear").outer()).register(r);
    let _ = r.block_entity_part(&kind, Part);
    goggles::hover(ID, |host, target, tip| {
        let (Some(pos), Some(data)) = (target.pos, target.data(host)) else { return };
        if too_fast(kinetics::client_outer_speed(pos), signal(&data)) {
            let text = |key: &str| host.translate(&format!("simulated.analog_transmission.{key}")).unwrap_or_default();
            tip.spans(0, vec![(text("too_fast"), goggles::GOLD)]);
            tip.wrapped(host, &text("too_fast_error"));
        }
    });
}

fn signal(data: &Compound) -> i32 {
    match data.get(&SIGNAL.into()) {
        Some(Tag::Int(v)) => *v,
        _ => 0,
    }
}

struct Part;

#[mod_api::horizon_part]
impl BlockPart for Part {
    fn state_for_placement(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::StateForPlacementEvent<'_>) -> Option<Option<BlockState>> {
        let text = level.state_string(e.state)?;
        let c = e.context;
        let look = match gaze(c.yaw, c.pitch).0 {
            [0, _, 0] => Axis::Y,
            [0, 0, _] => Axis::Z,
            _ => Axis::X,
        };
        // По соседнему валу, без него — по взгляду; крадучись — по грани, к которой ставят.
        let axis = match kinetics::preferred_axis(level, [c.pos.x, c.pos.y, c.pos.z]) {
            Some(a) if !c.sneaking => a,
            Some(_) => Axis::of(c.face),
            None => look,
        };
        let name = match axis {
            Axis::X => "x",
            Axis::Y => "y",
            Axis::Z => "z",
        };
        level.block_state_id(&State::new(&text).with("axis", name)).map(Some)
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
        let input = SIDES
            .iter()
            .map(|&d| {
                let v = step(d);
                level.signal(&*host, [0, 1, 2].map(|i| e.pos[i] + v[i]), d).unwrap_or(0) as i32
            })
            .max()
            .unwrap_or(0);
        kinetics::set_outer_ratio(&*host, e.pos, ratio(input));
        if signal(&e.entity.nbt) != input {
            e.entity.nbt.insert(SIGNAL.into(), Tag::Int(input));
            *e.reply = BlockEntityTickReply::Changed;
        }
        let new = State::new(&text).with("powered", if input > 0 { "true" } else { "false" });
        if new != text && let Some(id) = host.block_state_id(&new) {
            let _ = level.set_block(host, e.pos, id, BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS);
        }
    }

    fn block_entity_update_tag(&self, e: &mut BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        let mut out = Compound::default();
        out.insert(SIGNAL.into(), Tag::Int(signal(&e.entity.nbt)));
        Some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signal_slows_the_cog_and_full_signal_parts_it() {
        assert_eq!([0, 1, 7, 14, 15].map(ratio), [1.0, 0.875, 0.5, 0.0625, 0.0]);
    }

    #[test]
    fn too_fast_only_when_the_cog_would_overspeed_the_shaft() {
        let top = kinetics::max_speed();
        assert!(!too_fast(top, 0) && !too_fast(top / 2.0, 7) && !too_fast(top, 15));
        assert!(too_fast(top / 2.0, 8) && too_fast(-top, 1));
    }
}
