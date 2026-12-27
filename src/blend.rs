//! Смесь левитита как жидкость: вязкое движение без тяжести, дыхание, туман, звуки ведра.
//! Horizon двигает существ только в воде и лаве, поэтому шаг в смеси пересчитывается здесь
//! поверх обычного шага по воздуху. Числа — Create Aeronautics (MIT), `THIRD_PARTY_NOTICES.md`.

use crate::levitite::{is_blend, BLEND};
use mod_api::{ClientHost, EntityRef, Host, LevelRef, LivingRef, ServerHost};
use physblock::api::fluids::{self, Fluid};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Глубже этого существо уже плывёт (`getFluidJumpThreshold`).
const DEEP: f64 = 0.4;
/// Рывок вверх за тик, пока держат прыжок.
const SWIM_UP: f64 = 0.04;
const AIR_DRAG: f64 = 0.91;
const GROUND_DRAG: f64 = 0.6 * 0.91;

pub fn register() {
    fluids::world(BLEND, Fluid::new("aeronautics:fluid/levitite_blend_still")
        .flow("aeronautics:fluid/levitite_blend_flow")
        .fog(0x103E44, || 96.0 / 32.0 * fluids::chocolate_transparency())
        .rock("minecraft:calcite")
        .backwards());
}

/// Скорость, с которой существо только что шагнуло: движок уже применил к ней воздух.
fn stepped(v: [f64; 3], on_ground: bool, gravity: f64) -> [f64; 3] {
    let k = if on_ground { GROUND_DRAG } else { AIR_DRAG };
    let y = if on_ground { 0.0 } else { v[1] / 0.98 + gravity };
    [v[0] / k, y, v[2] / k]
}

/// Скорость после шага `v` в смеси глубиной `depth`.
fn thick(v: [f64; 3], depth: f64, gravity: f64, falling: bool, crouching: bool) -> [f64; 3] {
    let g = if crouching { gravity } else { (gravity * (1.0 - depth)).clamp(0.0, gravity) };
    let mut y = v[1];
    if depth <= DEEP {
        y *= 0.7;
        if g != 0.0 {
            y = if falling && (y - 0.005).abs() >= 0.003 && (y - g / 16.0).abs() < 0.003 { -0.003 } else { y - g / 16.0 };
        }
    } else {
        y *= 0.5;
    }
    [v[0] * 0.5, y - g / 4.0, v[2] * 0.5]
}

/// Насколько существо погружено; None — смеси рядом нет.
fn depth(host: &dyn Host, level: LevelRef, e: EntityRef) -> Option<f64> {
    let [lo, hi] = e.bounding_box(host)?;
    let cell = |x: f64| x.floor() as i32;
    let mut top = f64::NEG_INFINITY;
    for x in cell(lo[0] + 0.001)..=cell(hi[0] - 0.001) {
        for y in cell(lo[1] + 0.001)..=cell(hi[1] - 0.001) {
            for z in cell(lo[2] + 0.001)..=cell(hi[2] - 0.001) {
                let Some(f) = level.fluid_state(host, [x, y, z]).filter(|f| !f.is_empty()) else { continue };
                if is_blend(&f.fluid.id(host)) {
                    top = top.max(f64::from(y) + f64::from(level.fluid_height(host, [x, y, z]).unwrap_or(1.0)));
                }
            }
        }
    }
    (top > lo[1]).then(|| top - lo[1])
}

/// Новая скорость существа или None, если смесь его не держит.
fn swim(host: &dyn Host, e: EntityRef, jump: bool) -> Option<[f64; 3]> {
    if e.is_passenger(host) == Some(true) || e.is_in_water(host) == Some(true) || e.is_in_lava(host) == Some(true) {
        return None;
    }
    let level = e.level(host)?;
    let depth = depth(host, level, e)?;
    let gravity = if e.no_gravity(host) == Some(true) { 0.0 } else { LivingRef::new(e).attribute_value(host, "minecraft:gravity").unwrap_or(0.08) };
    let ground = e.on_ground(host).unwrap_or(false);
    let step = stepped(e.velocity(host)?, ground, gravity);
    let mut v = thick(step, depth, gravity, step[1] < 0.0, e.is_crouching(host).unwrap_or(false));
    if e.horizontal_collision(host) == Some(true) && free(host, level, e, [v[0], v[1] + 0.6 - step[1], v[2]]) {
        v[1] = 0.3;
    }
    if jump {
        v[1] += SWIM_UP;
    }
    Some(v)
}

/// Свободно ли место, если сдвинуться на `d`: ни блоков, ни жидкости.
fn free(host: &dyn Host, level: LevelRef, e: EntityRef, d: [f64; 3]) -> bool {
    let Some([lo, hi]) = e.bounding_box(host) else { return false };
    let (a, b) = ([0, 1, 2].map(|i| lo[i] + d[i]), [0, 1, 2].map(|i| hi[i] + d[i]));
    if level.has_collisions(host, [a[0], a[1], a[2], b[0], b[1], b[2]]) != Some(false) {
        return false;
    }
    let cells = [0, 1, 2].map(|i| a[i].floor() as i32..=(b[i].ceil() as i32 - 1));
    cells[0].clone().all(|x| cells[1].clone().all(|y| cells[2].clone().all(|z| level.fluid_state(host, [x, y, z]).is_none_or(|f| f.is_empty()))))
}

// ───────────────────────── игрок ─────────────────────────

/// Прыжок забрала смесь: вместо него игрок всплывает.
static RISING: Mutex<bool> = Mutex::new(false);

fn swimmer(host: &dyn ClientHost) -> Option<EntityRef> {
    let p = host.local_player()?;
    let flies = p.abilities(host).is_some_and(|a| a.flying) || p.is_spectator(host) == Some(true);
    (!flies).then(|| p.entity())
}

pub fn input(host: &dyn ClientHost, e: &mut mod_api::MovementInputEvent) {
    let mut rising = false;
    if let Some(me) = swimmer(host)
        && let Some(depth) = me.level(host).and_then(|l| depth(host, l, me))
    {
        let ground = me.on_ground(host).unwrap_or(false);
        if ground {
            // По земле разгон впятеро сильнее, чем в жидкости.
            e.forward *= 0.2;
            e.strafe *= 0.2;
        }
        if !(ground && depth <= DEEP) {
            rising = e.jump;
            e.jump = false;
        }
        e.sprint = false;
    }
    *RISING.lock().unwrap_or_else(|x| x.into_inner()) = rising;
}

pub fn client_tick(host: &mut dyn ClientHost) {
    let rising = *RISING.lock().unwrap_or_else(|x| x.into_inner());
    if let Some(v) = swimmer(&*host).and_then(|e| swim(&*host, e, rising)) {
        host.set_local_player_velocity(v);
    }
}

// ───────────────────────── мобы и дыхание ─────────────────────────

pub fn mob_tick(host: &mut dyn ServerHost, id: u32) {
    let Some(e) = host.entity(id) else { return };
    if e.is_alive(&*host) != Some(true) || LivingRef::new(e).health(&*host).is_none() {
        return;
    }
    let jump = LivingRef::new(e).is_jumping(&*host).unwrap_or(false);
    if let Some(v) = swim(&*host, e, jump) {
        let _ = e.set_velocity(host, v);
        let _ = e.set_fall_distance(host, 0.0);
    }
}

pub fn breathe(host: &dyn Host, e: &mut mod_api::LivingBreatheEvent) {
    let living = e.entity;
    let Some(eye) = living.entity().eye_position(host) else { return };
    let cell = eye.map(|x| x.floor() as i32);
    let Some(level) = living.entity().level(host) else { return };
    let inside = level.fluid_state(host, cell).is_some_and(|f| is_blend(&f.fluid.id(host)))
        && eye[1] < f64::from(cell[1]) + f64::from(level.fluid_height(host, cell).unwrap_or(1.0));
    let immune = living.can_breathe_underwater(host) == Some(true)
        || living.player(host).is_some_and(|p| p.abilities(host).is_some_and(|a| a.invulnerable))
        || living.effects(host).is_some_and(|all| all.iter().any(|x| matches!(x.id.id(host).as_str(), "minecraft:water_breathing" | "minecraft:conduit_power")));
    if inside && !immune {
        e.can_breathe = false;
        e.consume = e.consume.max(1);
    }
}

// ───────────────────────── ведро ─────────────────────────

/// Ведро заводит сама игра по жидкости, и имя у него по моду аддона; перевод есть только у имени оригинала.
pub fn name(item: &str, components: &mut mod_api::serde_json::Map<String, mod_api::serde_json::Value>) {
    if item == "physblock_aeronautics:levitite_blend_bucket" {
        components.insert("minecraft:item_name".into(), mod_api::serde_json::json!({"translate": "item.aeronautics.levitite_blend_bucket"}));
    }
}

static BUCKET: Mutex<Option<(&'static str, Instant)>> = Mutex::new(None);

/// Клик ведром на клиенте: сейчас игра сыграет водяной звук, его нужно подменить.
pub fn bucket(host: &dyn Host, player: u128, stack: &mod_api::ItemStack) {
    let sound = match stack.item().id(host).as_str() {
        "physblock_aeronautics:levitite_blend_bucket" => "aeronautics:fluid.levitite_blend.empty",
        "minecraft:bucket" if host.player(player).is_some_and(|p| crate::levitite::aimed(host, p).is_some()) => "aeronautics:fluid.levitite_blend.fill",
        _ => return,
    };
    *BUCKET.lock().unwrap_or_else(|x| x.into_inner()) = Some((sound, Instant::now()));
}

pub fn sound(e: &mut mod_api::PlaySoundEvent<'_>) {
    if !e.starting || !e.original.identifier.starts_with("minecraft:item.bucket.") {
        return;
    }
    let mut waiting = BUCKET.lock().unwrap_or_else(|x| x.into_inner());
    if let Some((sound, at)) = waiting.take()
        && at.elapsed() < Duration::from_millis(500)
        && let Some(s) = e.sound.as_mut()
    {
        s.identifier = sound.to_owned();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_air_step_is_undone() {
        let step = [0.1, -0.2, 0.05];
        let after = [step[0] * 0.91, (step[1] - 0.08) * 0.98, step[2] * 0.91];
        let back = stepped(after, false, 0.08);
        assert!(back.iter().zip(step).all(|(a, b)| (a - b).abs() < 1e-9), "{back:?}");
    }

    #[test]
    fn a_covered_body_has_no_weight() {
        assert_eq!(thick([0.0, 0.0, 0.0], 1.8, 0.08, false, false), [0.0; 3]);
        assert_eq!(thick([0.0, -0.4, 0.0], 1.8, 0.08, true, false)[1], -0.2);
    }

    #[test]
    fn crouching_sinks() {
        assert!((thick([0.0; 3], 1.8, 0.08, false, true)[1] + 0.02).abs() < 1e-12);
    }

    #[test]
    fn only_the_bucket_is_renamed() {
        let mut c = mod_api::serde_json::Map::new();
        name("minecraft:bucket", &mut c);
        assert!(c.is_empty());
        name("physblock_aeronautics:levitite_blend_bucket", &mut c);
        assert_eq!(c["minecraft:item_name"]["translate"], "item.aeronautics.levitite_blend_bucket");
    }
}
