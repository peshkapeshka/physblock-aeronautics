//! Горелка и паровой клапан на экране: индикатор, пламя, пар, дым и гул. Порт клиентской части
//! `HotAirBurnerBlockEntity`, `HotAirBurnerRenderer`, `SteamVentRenderer`,
//! `GasEmitterRenderHandler` и `BalloonBurnerSoundInstance` (Create Aeronautics, MIT).
//!
//! Пламя своё: оригинал рисует его шейдером из закрытых `assets/`. Здесь — игровой огонь.

use crate::hot_air::int;
use mod_api::{
    BlockEntityClientTickEvent, BlockEntitySubmitEvent, ClientHost, Compound, ParticleKey, ParticleOptions, Registrar, SoundPlay, SoundRef, SoundSource, SoundState,
};
use physblock::api::{State, bodies, draw, values};
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::OnceLock;

type Pos = [i32; 3];

const BURNER_LIGHT: &str = "aeronautics:block/adjustable_burner/redstone_indicator";
const VENT_LIGHT: &str = "aeronautics:block/steam_vent/redstone";
const STEAM_BASE: &str = "aeronautics:block/steam_vent/steam_base";
const STEAM_JET: &str = "aeronautics:block/steam_vent/steam_jet";
/// `MAX_DISTANCE`, `VOLUME_SCALE`.
const HEARD: f64 = 10.0;
const VOLUME: f32 = 0.325;

const EMBER: &str = "physblock_aeronautics:ember";

struct Keys {
    smoke: ParticleKey,
    lava: ParticleKey,
    ember: ParticleKey,
    poof: ParticleKey,
}

static KEYS: OnceLock<Keys> = OnceLock::new();

pub fn register(r: &mut dyn Registrar) {
    let _ = KEYS.set(Keys { smoke: r.particle_key("minecraft:large_smoke"), lava: r.particle_key("minecraft:lava"), ember: r.particle_key(EMBER), poof: r.particle_key("minecraft:poof") });
    for m in [BURNER_LIGHT, VENT_LIGHT, STEAM_BASE, STEAM_JET] {
        draw::load_model(m);
    }
}

/// `LerpedFloat` с погоней `EXP`.
#[derive(Clone, Copy, Default)]
struct Chase {
    last: f32,
    now: f32,
}

impl Chase {
    fn tick(&mut self, target: f32, speed: f32) {
        self.last = self.now;
        self.now += (target - self.now) * speed;
        if (self.now - target).abs() < 1.0 / 4096.0 {
            self.now = target;
        }
    }

    fn at(&self, partial: f32) -> f32 {
        self.last + (self.now - self.last) * partial
    }
}

#[derive(Clone, Copy, Default)]
struct Shown {
    vent: bool,
    /// Сколько тиков назад блок был жив.
    idle: u32,
    active: bool,
    intensity: Chase,
    position: Chase,
    fade: Chase,
}

#[derive(Default)]
struct Client {
    blocks: HashMap<Pos, Shown>,
    /// Общий гул горелок и общий — клапанов.
    hum: [Option<SoundRef>; 2],
    seed: u32,
}

thread_local! {
    static CLIENT: RefCell<Client> = RefCell::default();
}

/// Случайное от 0 до 1 для звуков и частиц.
pub fn rand() -> f64 {
    CLIENT.with_borrow_mut(|c| {
        let mut x = c.seed | 1;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        c.seed = x;
        f64::from(x) / f64::from(u32::MAX)
    })
}

/// Общая часть тика: сигнал, работает ли, насколько разгорелось.
fn step(pos: Pos, data: &Compound, vent: bool) -> (i32, Shown) {
    let signal = int(data, "SignalStrength").unwrap_or(0);
    let active = int(data, "Active").unwrap_or(0) != 0;
    CLIENT.with_borrow_mut(|c| {
        let s = c.blocks.entry(pos).or_default();
        (s.vent, s.idle, s.active) = (vent, 0, active);
        s.intensity.tick(signal as f32 / 15.0, 0.1);
        let target = if vent && !active { 0.0 } else { signal as f32 / 15.0 };
        s.position.tick(target, 0.2);
        s.fade.tick((target > 0.0 || s.position.now > 0.5) as i32 as f32, 0.2);
        (signal, *s)
    })
}

pub fn burner_tick(host: &mut dyn ClientHost, e: &mut BlockEntityClientTickEvent<'_>) {
    let (signal, view) = step(e.pos, &e.entity.nbt, false);
    let Some(keys) = KEYS.get() else { return };
    let [x, y, z] = e.pos.map(f64::from);
    let amount = int(&e.entity.nbt, "ScrollValue").unwrap_or(500);
    let power = signal as f64 / 15.0;
    let chance = 0.4 * (amount as f64 * power / 500.0).sqrt();
    let spread = || rand() / 5.0 * if rand() < 0.5 { 1.0 } else { -1.0 };
    if chance > rand() {
        let at = [x + 0.5 + spread(), y + (rand() + rand()) * 0.5 + 0.56, z + 0.5 + spread()];
        host.add_particle(&ParticleOptions::simple(keys.smoke), at, [0.0, power * power * 0.3, 0.0]);
    }
    if signal > 0 && rand() < 0.05 {
        let s = SoundPlay::at("minecraft:block.campfire.crackle", SoundSource::Blocks, [x + 0.5, y + 0.5, z + 0.5])
            .with_volume(0.25 + rand() as f32 * 0.25)
            .with_pitch(rand() as f32 * 0.7 + 0.6);
        let _ = host.play_local_sound(&s, 0);
    }
    if rand() < 0.5 * f64::from(view.intensity.now) {
        let soul = host.block_state_string(e.state).is_some_and(|s| State::new(&s).get("variant") == Some("soulful"));
        let v: [f64; 3] = std::array::from_fn(|_| rand() * 2.0 - 1.0);
        let len = v.iter().map(|c| c * c).sum::<f64>().sqrt().max(1e-3);
        let speed = (rand() + rand() + 1.0) * 0.15 * 0.1;
        let power = f64::from(view.intensity.now);
        let v = [0, 1, 2].map(|i| (v[i] / len * speed + if i == 1 { 0.1 } else { 0.0 }) * power);
        let at = [x + 0.5 + (rand() - 0.5) * 0.5, y + 0.6, z + 0.5 + (rand() - 0.5) * 0.5];
        host.add_particle_data(&ParticleOptions::simple(keys.ember), [soul as u8 as f32, 0.0, 0.0, 0.0], at, v);
    }
    if chance / 5.0 > rand() {
        host.add_particle(&ParticleOptions::simple(keys.lava), [x + 0.5, y + 0.5, z + 0.5], [rand() / 2.0, 5.0e-5, rand() / 2.0]);
    }
}

/// Искра: 18 тиков летит вверх и остывает (`HotAirEmberParticle`). Синяя, если `state[0]` — 1.
/// Цвета и точка свои: текстура оригинала — полоса кадров, которую Horizon не нарежет.
struct Ember;

impl mod_api::ParticleProvider for Ember {
    fn tick(&self, p: &mut mod_api::ModParticle) {
        if p.age <= 1 {
            (p.lifetime, p.size) = (18, 1.0 / 32.0);
        }
        for i in 0..3 {
            p.position[i] += p.velocity[i];
            p.velocity[i] *= 0.98;
        }
        let life = (p.age as f32 / p.lifetime as f32).clamp(0.0, 1.0);
        let (hot, cold) = if p.state[0] > 0.5 { ([0.55, 0.95, 1.0], [0.05, 0.2, 0.45]) } else { ([1.0, 0.85, 0.4], [0.5, 0.1, 0.05]) };
        let c = |i: usize| hot[i] + (cold[i] - hot[i]) * life;
        p.rgba = [c(0), c(1), c(2), if p.age >= p.lifetime - 1 { 0.5 } else { 1.0 }];
    }
}

pub fn particles(e: &mut mod_api::RegisterParticleProvidersEvent<'_>) {
    e.providers.register(EMBER.into(), std::sync::Arc::new(Ember));
}

/// Порыв из пробоины: звук и клубы воздуха (`GustEntity.spawnClientEffects`).
pub fn gust(host: &mut dyn mod_api::ServerHost, b: &bodies::Bodies<'_>, pos: Pos, dir: Pos) {
    let (at, d) = (pos.map(|v| v as f64 + 0.5), dir.map(f64::from));
    let body = b.at_plot(pos);
    let at = body.and_then(|id| b.to_world(id, at)).unwrap_or(at);
    let d = body.and_then(|id| b.direction(id, d)).unwrap_or(d);
    b.level.play_sound(host, "aeronautics:entity.gust", at, SoundSource::Blocks, 0.65, 0.35);
    let Some(keys) = KEYS.get() else { return };
    for _ in 0..30 {
        let from = [0, 1, 2].map(|i| at[i] - d[i] + 0.7 * (rand() - 0.5));
        // Количество 0: `spread` — направление, `speed` — скорость.
        let _ = b.level.send_particles(host, &ParticleOptions::simple(keys.poof), None, from, d, 0.07 + rand() * 0.1, 0);
    }
}

pub fn vent_tick(_: &mut dyn ClientHost, e: &mut BlockEntityClientTickEvent<'_>) {
    step(e.pos, &e.entity.nbt, true);
}

/// Гул: один на все горелки рядом и один на клапаны, из середины между ними.
pub fn client_tick(host: &mut dyn ClientHost) {
    let camera = host.camera().map(|c| c.position);
    CLIENT.with_borrow_mut(|c| {
        c.blocks.retain(|_, s| {
            s.idle += 1;
            s.idle < 5
        });
        for (vent, sound) in [(false, "aeronautics:block.hot_air_burner.head"), (true, "aeronautics:block.steam_vent.head")] {
            let hum = &mut c.hum[vent as usize];
            let far = |p: [f64; 3]| camera.map_or(f64::MAX, |c| (0..3).map(|i| (p[i] - c[i]).powi(2)).sum::<f64>().sqrt());
            let near: Vec<([f64; 3], f32)> = c
                .blocks
                .iter()
                .filter(|(_, s)| s.vent == vent && s.active)
                .map(|(p, s)| (bodies::shown(p.map(|v| v as f64 + 0.5)), s.intensity.now))
                .filter(|(p, _)| far(*p) < HEARD)
                .collect();
            let Some((at, volume)) = mix(&near) else {
                if let Some(s) = hum.take() {
                    s.stop(&*host);
                }
                continue;
            };
            let volume = (volume * (1.0 - far(at) / HEARD) as f32 * VOLUME).max(0.0);
            match hum.filter(|s| !matches!(s.state(&*host), None | Some(SoundState::Stopped))) {
                Some(s) => {
                    s.set_position(&*host, at);
                    // Затихание до нуля остановило бы звук совсем.
                    s.fade(&*host, volume.max(0.001), 1);
                }
                None => {
                    let mut play = SoundPlay::at(sound, SoundSource::Ambient, at).with_volume(volume.max(0.001)).with_pitch(1.0);
                    play.looping = true;
                    *hum = host.play_local_sound(&play, 0);
                }
            }
        }
    });
}

/// Середина между источниками и средняя громкость (`updateInformation`).
fn mix(near: &[([f64; 3], f32)]) -> Option<([f64; 3], f32)> {
    let n = near.len();
    if n == 0 {
        return None;
    }
    let at = [0, 1, 2].map(|i| near.iter().map(|(p, _)| p[i]).sum::<f64>() / n as f64);
    let volume = near.iter().map(|(_, v)| (v.clamp(0.0, 1.0) * 4.0).min(2.0)).sum::<f32>() + 0.001;
    Some((at, volume / n as f32))
}

/// `SimColors.redstone`: от погасшего (86, 1, 1) до (205, 0, 0).
fn redstone(power: f32) -> u32 {
    let mix = |a: f32, b: f32| (a + (b - a) * power.clamp(0.0, 1.0)) as u32;
    0xFF00_0000 | mix(86.0, 205.0) << 16 | mix(1.0, 0.0) << 8 | mix(1.0, 0.0)
}

fn shown(pos: Pos) -> Shown {
    CLIENT.with_borrow(|c| c.blocks.get(&pos).copied().unwrap_or_default())
}

pub fn burner_draw(host: &dyn ClientHost, e: &mut BlockEntitySubmitEvent<'_>) {
    let signal = int(&e.entity.nbt, "SignalStrength").unwrap_or(0);
    draw::tinted(e.draw, BURNER_LIGHT, redstone(signal as f32 / 15.0));
    if signal > 0 {
        let soul = host.block_state_string(e.state).is_some_and(|s| State::new(&s).get("variant") == Some("soulful"));
        let power = shown(e.pos).intensity.at(e.draw.partial());
        flame(e.draw, if soul { "block/soul_fire_0" } else { "block/fire_0" }, power);
    }
    values::render(e.draw, e.pos);
}

/// Два скрещённых листа огня; высота растёт с силой.
fn flame(draw: &mut dyn mod_api::BlockEntityDrawContext, sprite: &str, power: f32) {
    let (r, low, high) = (0.3 + 0.1 * power, 0.45, 0.75 + 0.95 * power);
    draw.unlit(true);
    for [a, b] in [[[-r, -r], [r, r]], [[-r, r], [r, -r]]] {
        let at = |p: [f32; 2], y: f32| [0.5 + p[0], y, 0.5 + p[1]];
        for (a, b) in [(a, b), (b, a)] {
            draw.quad(sprite, [at(a, high), at(a, low), at(b, low), at(b, high)], [0.0, 0.0, 16.0, 16.0], 0xFF_FFFF);
        }
    }
    draw.unlit(false);
}

pub fn vent_draw(_: &dyn ClientHost, e: &mut BlockEntitySubmitEvent<'_>) {
    let signal = int(&e.entity.nbt, "SignalStrength").unwrap_or(0);
    draw::tinted(e.draw, VENT_LIGHT, redstone(signal as f32 / 15.0));
    let (s, partial) = (shown(e.pos), e.draw.partial());
    let alpha = (s.fade.at(partial) * 255.0) as u32;
    if alpha > 2 {
        let color = alpha.min(255) << 24 | 0xFF_FFFF;
        e.draw.unlit(true);
        draw::tinted(e.draw, STEAM_BASE, color);
        e.draw.push();
        e.draw.translate([0.0, (s.position.at(partial) - 1.0) / 3.0, 0.0]);
        draw::tinted(e.draw, STEAM_JET, color);
        e.draw.pop();
        e.draw.unlit(false);
    }
    values::render(e.draw, e.pos);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn indicator_colours_match_the_ends() {
        assert_eq!((redstone(0.0), redstone(1.0)), (0xFF56_0101, 0xFFCD_0000));
    }

    #[test]
    fn hum_sits_between_the_sources() {
        assert!(mix(&[]).is_none());
        let (at, v) = mix(&[([0.0; 3], 1.0), ([4.0, 0.0, 2.0], 0.0)]).unwrap();
        assert_eq!(at, [2.0, 0.0, 1.0]);
        assert!((v - 1.0005).abs() < 1e-4);
    }
}
