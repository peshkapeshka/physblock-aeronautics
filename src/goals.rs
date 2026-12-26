//! Достижения за блоки и предметы, которые держит сам physblock: их события видно только по
//! щелчкам игрока.
//!
//! Перенесено из Simulated (MIT): места выдачи `SimAdvancements`.

use crate::linked_typewriter::lock;
use mod_api::{BlockClick, Hand, Host, ItemStack, LivingRef, PlayerRef, ServerHost, Tag};
use std::sync::Mutex;

const GLUE: &str = "simulated:honey_glue";
const ROPE: &str = "simulated:rope_coupling";
/// Первый конец верёвки, запомненный мотком.
const FIRST: &str = "simulated:rope_first_connection";

/// Щелчок вторым концом верёвки; связывает её physblock на ближайших тиках.
struct Tie {
    player: PlayerRef,
    hand: Hand,
    before: i32,
    left: u8,
}

static TIES: Mutex<Vec<Tie>> = Mutex::new(Vec::new());

fn first(stack: &ItemStack) -> Option<[i32; 3]> {
    match stack.components()?.as_nbt().get(&FIRST.into())? {
        Tag::IntArray(v) => v.as_slice().try_into().ok(),
        _ => None,
    }
}

fn is_holder(state: &str) -> bool {
    matches!(state.split('[').next(), Some("simulated:rope_connector" | "simulated:rope_winch"))
}

pub fn register() {
    physblock::api::bodies::on_tick(|host, b| {
        tick(host);
        glued(host, b.level);
    });
}

/// Кому «Not Gonna Sugarcoat It» уже выдано с запуска игры.
static GLUED: Mutex<Vec<PlayerRef>> = Mutex::new(Vec::new());

/// physblock засчитывает использование клея ровно тогда, когда область склеена.
fn glued(host: &mut dyn ServerHost, level: mod_api::LevelRef) {
    if level.game_time(&*host).is_none_or(|t| t % 20 != 0) {
        return;
    }
    for p in level.online_players(&*host).unwrap_or_default() {
        if lock(&GLUED).contains(&p) || p.stat(&*host, mod_api::StatType::Used, GLUE).unwrap_or(0) <= 0 {
            continue;
        }
        crate::sky::give(host, p, "not_gonna_sugarcoat_it");
        lock(&GLUED).push(p);
    }
}

/// Щелчок на сервере; ничего не отменяет.
pub fn click(host: &dyn Host, c: &BlockClick) {
    let Some((stack, from)) = c.stack.filter(|s| s.item().id(host) == ROPE).and_then(|s| Some((s, first(s)?))) else { return };
    let holder = host.level(c.dimension.key().id()).and_then(|l| l.block_state(host, c.pos)).and_then(|s| host.block_state_string(s)).is_some_and(|s| is_holder(&s));
    let Some(player) = host.player(c.player).filter(|p| holder && from != c.pos && p.entity().is_shift_key_down(host) != Some(true)) else { return };
    lock(&TIES).push(Tie { player, hand: c.hand, before: stack.count() as i32, left: 15 });
}

fn tick(host: &mut dyn ServerHost) {
    let mut ties = std::mem::take(&mut *lock(&TIES));
    ties.retain_mut(|t| {
        let now = LivingRef::new(t.player.entity()).hand_item(&*host, t.hand).filter(|s| s.item().id(&*host) == ROPE).map_or(0, |s| s.count() as i32);
        // В творчестве моток не тратится, и отказ не отличить: верим щелчку.
        if now < t.before || t.player.is_creative(&*host) == Some(true) {
            crate::sky::give(host, t.player, "learning_the_ropes");
            return false;
        }
        t.left -= 1;
        t.left > 0
    });
    lock(&TIES).append(&mut ties);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ropes_hang_on_connectors_and_winches() {
        assert!(is_holder("simulated:rope_winch[facing=up]") && is_holder("simulated:rope_connector") && !is_holder("simulated:rope"));
    }
}
