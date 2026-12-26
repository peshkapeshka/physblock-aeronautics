//! Музыка полёта: на постройке выше сотой высоты и под дождём вместо обычной музыки мира играет своя.
//! Порт `CustomSituationalMusic`, `AeroSituationalMusic`, `MinecraftMixin` Create Aeronautics (MIT). Сами
//! мелодии — события `aeronautics:music.*` из официального jar.
//!
//! Стоит ли игрок на постройке, клиенту physblock говорит только по клетке постройки, а её здесь нет: раз в
//! секунду это проверяет сервер и шлёт игроку, если ответ изменился.

use crate::end_sea::Known;
use mod_api::{ClientHost, PayloadCodec, PayloadId, PlayerRef, Registrar, ServerHost, ToClient, client::music::Music};
use physblock::api::bodies::{self, Bodies};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

/// `Musics.GAME`: подменяется только она, а музыка биомов, воды и творческого режима остаётся.
const GAME: &str = "minecraft:music.game";
const HEIGHT: f64 = 100.0;
/// Сколько секунд после прыжка игрок ещё считается стоящим на постройке.
const JUMP: u8 = 2;

#[derive(Clone, Debug, PartialEq, PayloadCodec)]
struct Aboard {
    aboard: bool,
}

static NEWS: OnceLock<ToClient<Aboard>> = OnceLock::new();
static ABOARD: AtomicBool = AtomicBool::new(false);

#[derive(Default)]
struct World {
    bodies: Known,
    /// Сколько секунд игроку ещё считаться стоящим на постройке.
    riders: HashMap<PlayerRef, u8>,
}

static WORLDS: Mutex<Option<HashMap<String, World>>> = Mutex::new(None);

pub fn register(r: &mut dyn Registrar) {
    let mut payloads = r.payload_handlers();
    let token = payloads.registrar("1").play_to_client_typed::<Aboard>(PayloadId("physblock_aeronautics:aboard".into()), |msg, _| {
        ABOARD.store(msg.aboard, Ordering::Relaxed);
        Ok(())
    });
    let _ = NEWS.set(token);
    bodies::on_tick(tick);
}

pub fn unload(dim: &str) {
    if let Some(all) = WORLDS.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        all.remove(dim);
    }
}

fn tick(host: &mut dyn ServerHost, b: &mut Bodies<'_>) {
    if b.level.game_time(&*host).is_none_or(|t| t % 20 != 0) {
        return;
    }
    let mut world = {
        let mut all = WORLDS.lock().unwrap_or_else(|e| e.into_inner());
        all.get_or_insert_default().remove(b.dimension).unwrap_or_default()
    };
    // `Known` смотрит далеко вперёд раз в двадцать вызовов, а здесь каждый вызов — уже секунда.
    let ids = world.bodies.turn_far(|id| b.center_of_mass(id).is_some());
    let players = b.level.online_players(&*host).unwrap_or_default();
    world.riders.retain(|p, _| players.contains(p));
    for p in players {
        let on = p.entity().position(&*host).filter(|at| at[1] > HEIGHT).is_some_and(|at| ids.iter().any(|id| stands(b, *id, at)));
        let left = world.riders.get(&p).copied();
        let now = seconds(left, on);
        // Первый раз ответ уходит всегда: клиент мог прийти из другого мира.
        if left.is_none_or(|l| (l > 0) != (now > 0))
            && let Some(token) = NEWS.get()
        {
            let _ = token.send(host, p, &Aboard { aboard: now > 0 });
        }
        world.riders.insert(p, now);
    }
    WORLDS.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_default().insert(b.dimension.to_owned(), world);
}

fn seconds(left: Option<u8>, on: bool) -> u8 {
    if on { JUMP } else { left.unwrap_or(0).saturating_sub(1) }
}

/// Блок постройки под ногами: на полблока ниже стоп и чуть глубже — ковры и плиты ниже полного блока.
fn stands(b: &Bodies<'_>, body: u64, feet: [f64; 3]) -> bool {
    [0.1, 0.6].into_iter().any(|down| {
        b.to_plot(body, [feet[0], feet[1] - down, feet[2]]).is_some_and(|p| b.at(p.map(|v| v.floor() as i32)) == Some(body))
    })
}

/// Что играть вместо обычной музыки (`testClear`, `testRain`). `&&` в оригинале сильнее `||`, поэтому под дождём
/// музыка дождя играет и на земле, а высота и постройка нужны только грозе.
fn choice(rain: bool, thunder: bool, aloft: bool, chance: f64) -> Option<&'static str> {
    let aloft = aloft && chance > 0.25;
    if !rain && !thunder && aloft {
        Some("aeronautics:music.clear")
    } else if rain || thunder && aloft {
        Some("aeronautics:music.rain")
    } else {
        None
    }
}

pub fn choose(host: &dyn ClientHost, music: &mut Option<Music>) {
    if music.as_ref().is_none_or(|m| m.sound != GAME) {
        return;
    }
    let Some(player) = host.local_player() else { return };
    let Some(level) = player.entity().level(host) else { return };
    let (rain, thunder) = (level.is_raining(host).unwrap_or(false), level.is_thundering(host).unwrap_or(false));
    let high = player.entity().position(host).is_some_and(|at| at[1] > HEIGHT);
    if let Some(sound) = choice(rain, thunder, high && ABOARD.load(Ordering::Relaxed), crate::gimbal_sensor::random()) {
        // `create`: 3…4 минуты, умноженные в оригинале на 60000; это тики, так что на деле 2,5…3,3 часа.
        // Паузу раньше задаёт обычная музыка: игра берёт меньшую из двух.
        *music = Some(Music::new(sound, 3 * 60_000, 4 * 60_000, false));
    }
}

pub fn clear_client() {
    ABOARD.store(false, Ordering::Relaxed);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flying_music_needs_a_ship_and_luck_and_rain_music_only_rain() {
        assert_eq!(choice(false, false, true, 0.5), Some("aeronautics:music.clear"));
        assert_eq!(choice(false, false, true, 0.2), None);
        assert_eq!(choice(false, false, false, 0.9), None);
        assert_eq!(choice(true, false, false, 0.0), Some("aeronautics:music.rain"));
        assert_eq!(choice(false, true, false, 0.9), None);
        assert_eq!(choice(false, true, true, 0.9), Some("aeronautics:music.rain"));
    }

    #[test]
    fn a_jump_does_not_leave_the_ship() {
        assert_eq!(seconds(None, false), 0);
        assert_eq!(seconds(None, true), 2);
        assert_eq!(seconds(Some(2), false), 1);
        assert_eq!(seconds(Some(1), false), 0);
    }
}
