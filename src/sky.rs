//! Достижения и пластинка из облаков. Порт `SimulatedAdvancement.awardToNearby`, `Converter` и
//! `ItemEntityMixin` (Create Aeronautics, MIT).

use mod_api::{EntityRef, Host, Identifier, LevelRef, ParticleKey, ParticleOptions, Registrar, ServerHost, SoundSource};
use std::sync::{Mutex, MutexGuard, OnceLock};

const DISC: &str = "physblock_aeronautics:music_disc_cloud_skipper";
/// Облака Верхнего мира и сколько тиков пластинка в них меняется.
const CLOUDS: std::ops::RangeInclusive<f64> = 192.0..=196.0;
const TICKS: i32 = 60;

static SMOKE: OnceLock<ParticleKey> = OnceLock::new();
/// Брошенные пластинки: предмет и сколько ему осталось (None — облаков ещё не коснулась).
static DISCS_OUT: Mutex<Vec<(EntityRef, Option<i32>)>> = Mutex::new(Vec::new());

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn register(r: &mut dyn Registrar) {
    let _ = SMOKE.set(r.particle_key("minecraft:white_smoke"));
    let goggles = "physblock_aeronautics:aviators_goggles";
    physblock::api::goggles::wearable(goggles);
    physblock::api::armor::helmet(goggles, "aeronautics:models/armor/aviators_goggles_layer_1");
}

static EARNED: Mutex<Vec<(String, [i32; 3], &'static str)>> = Mutex::new(Vec::new());

/// Заслужить достижение у клетки; игрокам рядом его выдаст ближайший тик мира.
pub fn earn(dim: &str, pos: [i32; 3], name: &'static str) {
    lock(&EARNED).push((dim.to_owned(), pos, name));
}

/// Выдать достижение одному игроку.
pub fn give(host: &mut dyn ServerHost, player: mod_api::PlayerRef, name: &str) {
    if let Ok(id) = Identifier::parse(&format!("physblock_aeronautics:{name}")) {
        let _ = player.award_advancement(host, &id, Some("0"));
    }
}

/// Выдать достижение игрокам в `radius` блоках от клетки.
pub fn award(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3], name: &str, radius: f64) {
    let Ok(id) = Identifier::parse(&format!("physblock_aeronautics:{name}")) else { return };
    let (lo, hi) = (pos.map(|v| f64::from(v) - radius), pos.map(|v| f64::from(v) + 1.0 + radius));
    for e in level.entities_in(&*host, lo, hi).unwrap_or_default() {
        if let Some(p) = mod_api::LivingRef::new(e).player(&*host) {
            let _ = p.award_advancement(host, &id, Some("0"));
        }
    }
}

pub fn joined(host: &dyn Host, dim: &str, entity: EntityRef, stack: &mod_api::ItemStack) {
    // Тег `c:music_discs` наполняет NeoForge, здесь он почти пуст: пластинка — то, что играет в проигрывателе.
    if dim == "minecraft:overworld" && host.jukebox_song(stack).is_some() && stack.item().id(host) != DISC {
        lock(&DISCS_OUT).push((entity, None));
    }
}

/// Шаг пластинки на высоте `y`: сколько осталось и пора ли менять.
fn step(left: Option<i32>, y: f64) -> (Option<i32>, bool) {
    match left {
        None => (CLOUDS.contains(&y).then_some(TICKS), false),
        Some(0) => (None, true),
        Some(n) => (Some(n - 1), false),
    }
}

pub fn tick(host: &mut dyn ServerHost, level: LevelRef) {
    let dim = level.dimension_id().to_owned();
    let earned: Vec<_> = lock(&EARNED).extract_if(.., |(d, ..)| *d == dim).collect();
    for (_, pos, name) in earned {
        award(host, level, pos, name, 10.0);
    }
    if dim != "minecraft:overworld" {
        return;
    }
    let mut kept = Vec::new();
    for (entity, left) in std::mem::take(&mut *lock(&DISCS_OUT)) {
        let (Some(at), Some(item)) = (entity.position(&*host), host.item_entity(entity)) else { continue };
        let (next, done) = step(left, at[1]);
        if left.is_none() && next.is_some() {
            let _ = entity.set_no_gravity(host, true);
            if let Some(v) = entity.velocity(&*host) {
                let _ = entity.set_velocity(host, v.map(|x| x * 0.5));
            }
            crate::levitite::float(level.dimension_id(), entity, 0.93);
        }
        if !done {
            kept.push((entity, next));
            continue;
        }
        let (Some(old), Some(new)) = (item.stack(&*host), Identifier::parse(DISC).ok().and_then(|i| host.item_key(&i))) else { continue };
        if let Some(disc) = mod_api::ItemStack::new(new, old.count()) {
            let _ = item.set_stack(host, disc);
        }
        let _ = level.play_sound(host, "aeronautics:item.cloud_skipper_transform", at, SoundSource::Ambient, 5.0, 1.0);
        if let Some(k) = SMOKE.get() {
            let _ = level.send_particles(host, &ParticleOptions::simple(*k), None, [at[0], at[1] + 0.375, at[2]], [0.0; 3], 0.05, 20);
        }
    }
    lock(&DISCS_OUT).append(&mut kept);
}

pub fn unload(dim: &str) {
    lock(&EARNED).retain(|(d, ..)| d != dim);
    if dim == "minecraft:overworld" {
        lock(&DISCS_OUT).clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_disc_changes_after_sixty_ticks_in_the_clouds() {
        assert_eq!(step(None, 150.0), (None, false));
        let (mut left, mut n) = (step(None, 194.0).0, 0);
        // Вылетев из облаков, она всё равно дойдёт.
        while let (next, false) = step(left, 100.0) {
            left = next;
            n += 1;
        }
        assert_eq!(n, 60);
    }
}
