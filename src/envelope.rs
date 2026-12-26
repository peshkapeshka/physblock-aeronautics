//! Оболочка шара: 16 цветов, с валом и без. Порт `EnvelopeBlock` и `EnvelopeEncasedShaftBlock`
//! (Create Aeronautics, MIT).

use crate::balloon::Pos;
use mod_api::{BlockPart, BlockUpdateFlags, InteractionResult, LevelRandomHost, LevelRef, LevelSide, Registrar, ServerHost, SoundSource};
use crate::materials::{self, Material};
use physblock::api::State;
use physblock::api::prelude::*;
use std::collections::{HashSet, VecDeque};

pub const COLORS: [&str; 16] = [
    "white", "orange", "magenta", "light_blue", "yellow", "lime", "pink", "gray", "light_gray", "cyan", "purple", "blue", "brown", "green", "red", "black",
];
const SHAFT: &str = "_envelope_encased_shaft";
const PLAIN: &str = "_envelope";
const HIT: &str = "aeronautics:block.envelope.hit";
/// Сопротивление воздуха одного блока.
pub const AIR_DRAG: f64 = 0.33;

pub fn register(r: &mut dyn Registrar) {
    for c in COLORS {
        let plain = r.block_key(&format!("physblock_aeronautics:{c}{PLAIN}"));
        r.block_part(plain, Envelope);
        let id = format!("physblock_aeronautics:{c}{SHAFT}");
        KineticBlock::new(&id).register(r);
        physblock::api::encasing::shaft(&format!("physblock_aeronautics:{c}{PLAIN}"), &id, Some("physblock_aeronautics:white_envelope"));
        let shaft = r.block_key(&id);
        r.block_part(shaft, Shafted);
        // Сверхлёгкие и упругие, а воздух их тормозит: 0.33 на блок.
        for id in [format!("physblock_aeronautics:{c}{PLAIN}"), id] {
            materials::set(&id, Material::weight(0.25).restitution(0.5).air_drag(AIR_DRAG));
        }
        // Шерсть тоже держит газ (`aeronautics:airtight`) и тормозит так же.
        materials::set(&format!("minecraft:{c}_wool"), Material::weight(0.25).air_drag(AIR_DRAG));
    }
}

pub fn ours(id: &str) -> bool {
    parse(id).is_some()
}

/// Цвет оболочки и есть ли в ней вал.
fn parse(id: &str) -> Option<(&str, bool)> {
    let name = id.strip_prefix("physblock_aeronautics:")?;
    let (color, shaft) = name.strip_suffix(SHAFT).map(|c| (c, true)).or_else(|| name.strip_suffix(PLAIN).map(|c| (c, false)))?;
    COLORS.contains(&color).then_some((color, shaft))
}

fn dyed(state: &str, color: &str) -> Option<String> {
    let (_, shaft) = parse(State::new(state).id())?;
    let rest = &state[State::new(state).id().len()..];
    Some(format!("physblock_aeronautics:{color}{}{rest}", if shaft { SHAFT } else { PLAIN }))
}

struct Envelope;

impl Envelope {
    fn state(host: &dyn ServerHost, level: LevelRef, p: Pos) -> Option<String> {
        level.block_state(host, p).and_then(|s| host.block_state_string(s))
    }

    /// Перекрасить; `None` — это не оболочка, `Some(false)` — цвет уже такой.
    fn paint(host: &mut dyn ServerHost, level: LevelRef, p: Pos, color: &str) -> Option<bool> {
        let old = Self::state(host, level, p)?;
        let new = dyed(&old, color)?;
        if new == old {
            return Some(false);
        }
        let id = host.block_state_id(&new)?;
        Some(level.set_block(host, p, id, BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS).is_ok())
    }

    /// Сначала сам блок, потом соседи, потом до 125 связанных блоков.
    fn dye(host: &mut dyn ServerHost, level: LevelRef, p: Pos, color: &str) {
        if Self::paint(host, level, p, color) == Some(true) {
            return;
        }
        let mut done = false;
        for d in SIDES {
            done |= Self::paint(host, level, add(p, d), color) == Some(true);
        }
        if done {
            return;
        }
        let (mut frontier, mut visited) = (VecDeque::from([p]), HashSet::from([p]));
        for _ in 0..=125 {
            let Some(cur) = frontier.pop_front() else { break };
            for d in SIDES.into_iter().chain(EDGES) {
                let n = add(cur, d);
                if !visited.contains(&n) && Self::paint(host, level, n, color).is_some() {
                    visited.insert(n);
                    frontier.push_back(n);
                }
            }
        }
    }
}

fn add(a: Pos, b: Pos) -> Pos {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

const SIDES: [Pos; 6] = [[1, 0, 0], [-1, 0, 0], [0, 1, 0], [0, -1, 0], [0, 0, 1], [0, 0, -1]];
const EDGES: [Pos; 12] = [
    [1, 1, 0], [-1, -1, 0], [1, -1, 0], [-1, 1, 0], [1, 0, 1], [-1, 0, -1], [1, 0, -1], [-1, 0, 1], [0, 1, 1], [0, -1, -1], [0, -1, 1], [0, 1, -1],
];

#[mod_api::horizon_part]
impl BlockPart for Envelope {
    fn use_item_on(&self, host: &mut dyn ServerHost, e: &mut mod_api::UseItemOnEvent<'_>) -> Option<InteractionResult> {
        let item = e.click.stack?.item().id(&*host).to_string();
        let color = item.strip_prefix("minecraft:")?.strip_suffix("_dye").filter(|c| COLORS.contains(c))?.to_owned();
        let level = host.player(e.click.player)?.entity().level(&*host)?;
        let at = e.click.pos.map(|v| v as f64 + 0.5);
        level.play_sound(host, "minecraft:item.dye.use", at, SoundSource::Blocks, 1.0, 1.0);
        Self::dye(host, level, e.click.pos, &color);
        Some(InteractionResult::SuccessServer)
    }

    /// Рвётся и ставится своим звуком, шаги и падение — как у шерсти.
    fn sound_type(&self, _: &dyn mod_api::LoopContext, e: &mut mod_api::SoundTypeEvent<'_>) {
        e.sound.break_sound = "aeronautics:block.envelope.break".into();
        e.sound.place = "aeronautics:block.envelope.place".into();
        e.sound.hit = HIT.into();
    }

    /// Звук удара игра берёт у самого состояния, `sound_type` для него не спрашивают.
    fn play_hit_sound(&self, host: &mut dyn mod_api::ClientHost, e: &mut mod_api::PlayHitSoundEvent) -> mod_api::Flow {
        let at = [e.pos.x, e.pos.y, e.pos.z].map(|v| f64::from(v) + 0.5);
        match host.play_local_sound(&mod_api::SoundPlay::at(HIT, SoundSource::Blocks, at).with_volume(0.25).with_pitch(0.5), 0) {
            Some(_) => mod_api::Flow::Cancel,
            None => mod_api::Flow::Continue,
        }
    }

    fn fall_on(&self, _level: &mut dyn LevelRandomHost, e: &mut mod_api::FallOnEvent<'_>) {
        e.damage = 0.0;
    }

    /// Горит, как настроено в оригинале (30/60).
    fn fire_odds(&self, _: &dyn mod_api::LevelHost, _: &mut mod_api::FireOddsEvent) -> Option<(i32, i32)> {
        Some((30, 60))
    }

    /// 0.65 живым; остальным движок сам множит на 0.8.
    fn bounce_restitution(&self, _level: LevelSide, e: &mut mod_api::BounceRestitutionEvent<'_>) {
        e.factor = 0.65;
    }
}

/// Оболочка с валом: жёстче пустой.
struct Shafted;

#[mod_api::horizon_part]
impl BlockPart for Shafted {
    fn sound_type(&self, context: &dyn mod_api::LoopContext, e: &mut mod_api::SoundTypeEvent<'_>) {
        Envelope.sound_type(context, e);
    }

    fn play_hit_sound(&self, host: &mut dyn mod_api::ClientHost, e: &mut mod_api::PlayHitSoundEvent) -> mod_api::Flow {
        Envelope.play_hit_sound(host, e)
    }

    fn use_item_on(&self, host: &mut dyn ServerHost, e: &mut mod_api::UseItemOnEvent<'_>) -> Option<InteractionResult> {
        Envelope.use_item_on(host, e)
    }

    fn fall_on(&self, _level: &mut dyn LevelRandomHost, e: &mut mod_api::FallOnEvent<'_>) {
        e.damage *= 0.5;
    }

    /// 0.5 живым и 0.25 остальным; 0.8 движка здесь учтено.
    fn bounce_restitution(&self, _level: LevelSide, e: &mut mod_api::BounceRestitutionEvent<'_>) {
        e.factor = 0.5;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dyeing_keeps_shape_and_axis() {
        assert_eq!(dyed("physblock_aeronautics:light_blue_envelope", "red").as_deref(), Some("physblock_aeronautics:red_envelope"));
        assert_eq!(dyed("physblock_aeronautics:white_envelope_encased_shaft[axis=x]", "gray").as_deref(), Some("physblock_aeronautics:gray_envelope_encased_shaft[axis=x]"));
        assert_eq!(dyed("minecraft:white_wool", "red"), None);
    }
}
