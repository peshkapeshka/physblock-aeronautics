//! Симметричные паруса 16 цветов: тормозят движение поперёк полотна и не дают подъёмной силы.
//! Поведение — как у `SymmetricSailBlock` Create Simulated (MIT), `THIRD_PARTY_NOTICES.md`.

use crate::envelope::COLORS;
use crate::gearshift::gaze;
use mod_api::{BlockPart, BlockState, BlockUpdateFlags, CloneItemStackEvent, Direction, Host, Identifier, InteractionResult, ItemStack, LevelRandomHost, LevelRef, LevelSide, Registrar, ServerHost, SoundSource};
use physblock::api::contraptions::BlockRules;
use physblock::api::materials::{self, Material};
use physblock::api::sails::{self, Sail};
use physblock::api::{State, clicks, wrench};
use std::collections::{HashSet, VecDeque};

const SAIL: &str = "_symmetric_sail";
const WHITE: &str = "physblock_aeronautics:white_symmetric_sail";
const SIDES: [Pos; 6] = [[0, -1, 0], [0, 1, 0], [0, 0, -1], [0, 0, 1], [-1, 0, 0], [1, 0, 0]];

type Pos = [i32; 3];

pub fn register(r: &mut dyn Registrar) {
    for c in COLORS {
        let id = format!("physblock_aeronautics:{c}{SAIL}");
        let key = r.block_key(&id);
        r.block_part(key, Part);
        wrench::allow(&id);
        clicks::takes(&id, |_, held| dye(held).is_some() || is_sail(held));
        materials::set(&id, Material::weight(0.25));
        sails::register(&id, sail);
        // Соседние паруса держатся друг за друга в плоскости полотна.
        BlockRules::new().attached_to(|s, d| axis(s).is_some_and(|a| a != along(d))).register(&id);
    }
}

/// Крыло этого состояния, если это наш парус.
pub fn sail(s: &State<'_>) -> Option<Sail> {
    is_sail(s.id()).then_some(())?;
    Some(Sail { normal: [Direction::East, Direction::Up, Direction::South][axis(s)?], lift: 0.0, drag: 1.75 })
}

fn is_sail(id: &str) -> bool {
    id.strip_prefix("physblock_aeronautics:").and_then(|n| n.strip_suffix(SAIL)).is_some_and(|c| COLORS.contains(&c))
}

fn dye(item: &str) -> Option<&str> {
    item.strip_prefix("minecraft:")?.strip_suffix("_dye").filter(|c| COLORS.contains(c))
}

fn axis(state: &State<'_>) -> Option<usize> {
    ["x", "y", "z"].iter().position(|a| state.get("axis") == Some(a))
}

fn along(d: Direction) -> usize {
    match d {
        Direction::West | Direction::East => 0,
        Direction::Down | Direction::Up => 1,
        _ => 2,
    }
}

fn add(a: Pos, b: Pos) -> Pos {
    [0, 1, 2].map(|i| a[i] + b[i])
}

/// Стороны в плоскости паруса, начиная с ближайшей к точке клика (`hit` — от угла клетки).
fn nearest(axis: usize, hit: [f64; 3]) -> Vec<Pos> {
    let far = |d: &Pos| (0..3).map(|i| (hit[i] - 0.5 - f64::from(d[i])).powi(2)).sum::<f64>();
    let mut out: Vec<Pos> = SIDES.into_iter().filter(|d| d[axis] == 0).collect();
    out.sort_by(|a, b| far(a).total_cmp(&far(b)));
    out
}

fn text_at(host: &dyn ServerHost, level: LevelRef, p: Pos) -> Option<String> {
    level.block_state(host, p).and_then(|s| host.block_state_string(s))
}

/// Перекрасить: сам парус, а если он уже такой — ближайший сосед другого цвета, а без него — всё
/// полотно, до сотни парусов.
fn paint(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, hit: [f64; 3], color: &str) -> Option<()> {
    let old = text_at(host, level, pos)?;
    let state = State::new(&old);
    let (axis, name) = (axis(&state)?, state.get("axis")?.to_owned());
    let target = format!("physblock_aeronautics:{color}{SAIL}");
    let ready = |s: &str| State::new(s).id() == target;
    let same = |s: &str| is_sail(State::new(s).id()) && State::new(s).get("axis") == Some(&name);
    // Меняется только цвет: ось и вода в клетке остаются.
    let dip = |host: &mut dyn ServerHost, p: Pos, s: &str| {
        if let Some(id) = host.block_state_id(&format!("{target}{}", &s[State::new(s).id().len()..])) {
            let _ = level.set_block(host, p, id, BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS);
        }
    };
    if !ready(&old) {
        dip(host, pos, &old);
        return Some(());
    }
    let near = nearest(axis, hit).into_iter().map(|d| add(pos, d)).find_map(|p| text_at(host, level, p).filter(|s| same(s) && !ready(s)).map(|s| (p, s)));
    if let Some((p, s)) = near {
        dip(host, p, &s);
        return Some(());
    }
    let (mut frontier, mut visited) = (VecDeque::from([pos]), HashSet::from([pos]));
    for _ in 0..=100 {
        let Some(cur) = frontier.pop_front() else { break };
        for p in SIDES.into_iter().filter(|d| d[axis] == 0).map(|d| add(cur, d)) {
            let Some(s) = text_at(host, level, p).filter(|s| same(s)) else { continue };
            if visited.insert(p) {
                if !ready(&s) {
                    dip(host, p, &s);
                }
                frontier.push_back(p);
            }
        }
    }
    Some(())
}

struct Part;

#[mod_api::horizon_part]
impl BlockPart for Part {
    fn state_for_placement(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::StateForPlacementEvent<'_>) -> Option<Option<BlockState>> {
        let text = level.state_string(e.state)?;
        let look = gaze(e.context.yaw, e.context.pitch).0;
        let axis = ["x", "y", "z"][look.iter().position(|v| *v != 0).unwrap_or(1)];
        level.block_state_id(&State::new(&text).with("axis", axis)).map(Some)
    }

    fn use_item_on(&self, host: &mut dyn ServerHost, e: &mut mod_api::UseItemOnEvent<'_>) -> Option<InteractionResult> {
        let stack = e.click.stack?;
        let item = stack.item().id(&*host).to_string();
        let player = host.player(e.click.player)?;
        let level = player.entity().level(&*host)?;
        let pos = e.click.pos;
        let hit = [0, 1, 2].map(|i| e.click.hit.point[i] - f64::from(pos[i]));
        if let Some(color) = dye(&item) {
            level.play_sound(host, "minecraft:item.dye.use", pos.map(|v| f64::from(v) + 0.5), SoundSource::Blocks, 1.0, 1.0);
            paint(host, level, pos, hit, color);
            return Some(InteractionResult::Success);
        }
        if !is_sail(&item) {
            return None;
        }
        // Парус по парусу продолжает полотно в ближайшую к прицелу свободную сторону.
        let text = text_at(host, level, pos)?;
        let state = State::new(&text);
        let new = host.block_state_id(&format!("{item}[axis={}]", state.get("axis")?))?;
        let free = nearest(axis(&state)?, hit).into_iter().map(|d| add(pos, d)).find(|p| text_at(&*host, level, *p).is_some_and(|s| physblock::api::replaceable(State::new(&s).id())));
        if let Some(p) = free
            && level.set_block(host, p, new, BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS).is_ok()
        {
            level.play_sound(host, "minecraft:block.scaffolding.place", p.map(|v| f64::from(v) + 0.5), SoundSource::Blocks, 1.0, 0.8);
            if !player.is_creative(&*host).unwrap_or(false) {
                let _ = mod_api::LivingRef::new(player.entity()).set_hand_item(host, e.click.hand, stack.clone().shrink(1));
            }
        }
        Some(InteractionResult::Success)
    }

    fn clone_item_stack(&self, host: &dyn Host, _: &mut CloneItemStackEvent<'_>) -> Option<ItemStack> {
        ItemStack::new(host.item_key(&Identifier::parse(WHITE).ok()?)?, 1)
    }

    fn fall_on(&self, _: &mut dyn LevelRandomHost, e: &mut mod_api::FallOnEvent<'_>) {
        e.damage = 0.0;
    }

    fn bounce_restitution(&self, _: LevelSide, e: &mut mod_api::BounceRestitutionEvent<'_>) {
        e.factor = 0.26;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nearest_side_stays_in_the_plane() {
        assert_eq!(nearest(1, [0.9, 0.5, 0.5])[0], [1, 0, 0]);
        assert_eq!(nearest(0, [0.5, 0.1, 0.4])[0], [0, -1, 0]);
        assert!(nearest(2, [0.5, 0.5, 1.0]).iter().all(|d| d[2] == 0));
    }

    #[test]
    fn names() {
        assert!(is_sail("physblock_aeronautics:light_blue_symmetric_sail") && !is_sail("create:white_sail"));
        assert_eq!((dye("minecraft:light_gray_dye"), dye("minecraft:dye")), (Some("light_gray"), None));
    }
}
