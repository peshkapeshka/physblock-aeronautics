//! Редстоун-магнит: диполь, который притягивает, отталкивает и разворачивает магниты других
//! построек. Поведение — как у `RedstoneMagnetBlock(Entity)`, `MagnetPair`, `MagnetMap`,
//! `MagnetFieldParticle` Create Simulated (MIT), `THIRD_PARTY_NOTICES.md`.

use crate::gas_fx::rand;
use mod_api::{BlockEntityPart, BlockEntityTickEvent, BlockEntityTickReply, BlockEntityTicksEvent, BlockPart, BlockState, BlockUpdateFlags, Direction, Host, ParticleKey, ParticleOptions, Registrar, ServerHost};
use physblock::api::bodies::{self, Bodies, TICK};
use physblock::api::{State, opposite};
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, OnceLock};

const ID: &str = "physblock_aeronautics:redstone_magnet";
/// Частица поля, её картинки — из jar.
const FIELD: &str = "simulated:magnet_field";
/// `redstoneMagnetStrength` и пределы ускорения пары.
const STRENGTH: f64 = 1000.0;
const LINEAR: f64 = 500.0;
const ANGULAR: f64 = 50.0;
const REACH: f64 = 8.0;

type Pos = [i32; 3];
type V = [f64; 3];

fn dot(a: V, b: V) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: V, b: V) -> V {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
/// a + b·k
fn add(a: V, b: V, k: f64) -> V {
    [0, 1, 2].map(|i| a[i] + b[i] * k)
}
fn times(a: V, k: f64) -> V {
    a.map(|v| v * k)
}
fn length(a: V) -> f64 {
    dot(a, a).sqrt()
}

#[derive(Clone, Copy)]
struct Magnet {
    facing: Pos,
    signal: i32,
    seen: u64,
}

/// Крупица поля: летит по силовой линии.
struct Mote {
    at: V,
    step: V,
    left: i32,
    negative: bool,
    field: Vec<(V, V)>,
}

#[derive(Default)]
struct World {
    tick: u64,
    magnets: HashMap<Pos, Magnet>,
    motes: Vec<Mote>,
}

static WORLDS: LazyLock<Mutex<HashMap<String, World>>> = LazyLock::new(Default::default);
static KEY: OnceLock<ParticleKey> = OnceLock::new();

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn register(r: &mut dyn Registrar) {
    let _ = KEY.set(r.particle_key(FIELD));
    let kind = r.block_entity_type(ID).blocks(&[ID]).build();
    let _ = r.block_entity_part(&kind, Part);
    bodies::on_tick(tick);
}

/// Сила на первый магнит и моменты обоих. `r` — от второго к первому, `m1`, `m2` — моменты
/// диполей в мире.
fn forces(r: V, m1: V, m2: V) -> (V, V, V) {
    let far = length(r).max(1e-6);
    let near = far.max(1.0);
    let f = times(m2, dot(m1, r));
    let f = add(f, m1, dot(m2, r));
    let f = add(f, r, dot(m1, m2) - 5.0 * dot(m1, r) * dot(m2, r) / (far * far));
    let torque = |r: V, own: V, other: V| times(cross(own, add(times(r, 3.0 * dot(other, r) / (far * far)), other, -1.0)), 1.0 / (6.0 * near * near));
    (times(f, 0.5 / near.powi(4)), torque(r, m1, m2), torque(times(r, -1.0), m2, m1))
}

struct Placed {
    body: Option<u64>,
    at: V,
    moment: V,
    signal: i32,
    facing: V,
}

fn tick(host: &mut dyn ServerHost, b: &mut Bodies<'_>) {
    let mut worlds = lock(&WORLDS);
    let Some(world) = worlds.get_mut(b.dimension) else { return };
    world.tick += 1;
    let now = world.tick;
    world.magnets.retain(|_, m| m.seen + 3 >= now);
    let mut cells: Vec<(Pos, Magnet)> = world.magnets.iter().map(|(p, m)| (*p, *m)).collect();
    cells.sort_unstable_by_key(|c| c.0);
    let placed: Vec<Placed> = cells.iter().map(|(p, m)| {
        let (at, facing) = (p.map(|v| f64::from(v) + 0.5), m.facing.map(f64::from));
        let body = b.at(*p);
        let at = body.and_then(|id| b.to_world(id, at)).unwrap_or(at);
        let facing = body.and_then(|id| b.direction(id, facing)).unwrap_or(facing);
        Placed { body, at, moment: times(facing, f64::from(m.signal) / 15.0 * STRENGTH.sqrt()), signal: m.signal, facing }
    }).collect();
    for (i, one) in placed.iter().enumerate() {
        for two in &placed[i + 1..] {
            let r = add(one.at, two.at, -1.0);
            if one.signal > 0 && two.signal > 0 && one.body != two.body && dot(r, r) < REACH * REACH {
                pull(b, one, two, r);
            }
        }
    }
    for m in &placed {
        let power = f64::from(m.signal) / 15.0;
        if rand() >= 0.1 * power {
            continue;
        }
        let negative = rand() < 0.5;
        let out = times(m.facing, if negative { -1.0 } else { 1.0 });
        let off = [0; 3].map(|_| (rand() - 0.5) * 0.7);
        let off = add(add(off, out, -dot(off, out)), out, 0.55);
        let field: Vec<(V, V)> = placed.iter().filter(|o| length(add(o.at, m.at, -1.0)) < 2.0 * REACH).map(|o| (o.at, o.moment)).collect();
        let at = add(m.at, off, 1.0);
        let mut mote = Mote { at, step: [0.0; 3], left: 4 + (20.0 * power * rand()) as i32, negative, field };
        mote.aim();
        world.motes.push(mote);
    }
    for m in &mut world.motes {
        m.left -= 1;
        let cell = m.at.map(|v| v.floor() as i32);
        if m.left < 0 || b.level.block_state(&*host, cell).and_then(|s| host.block_state_string(s)).is_some_and(|s| !s.ends_with("air")) {
            m.left = -1;
            continue;
        }
        m.at = add(m.at, m.step, 1.0);
        m.aim();
        if let Some(key) = KEY.get() {
            // Количество 0: разброс уходит частице как скорость. Сама она стоит, а знак x — полюс.
            let pole = [if m.negative { -1.0 } else { 1.0 }, 0.0, 0.0];
            let at = m.at.map(|v| v + 0.03 * (rand() - 0.5));
            let _ = b.level.send_particles(host, &ParticleOptions::simple(*key), None, at, pole, 1.0, 0);
        }
    }
    world.motes.retain(|m| m.left >= 0);
}

/// `applyForces` с пределами ускорения.
fn pull(b: &mut Bodies<'_>, one: &Placed, two: &Placed, r: V) {
    let (force, t1, t2) = forces(r, one.moment, two.moment);
    let sides = [one, two];
    let inverse: f64 = sides.iter().filter_map(|m| Some(b.inverse_mass(m.body?, m.at, force))).sum();
    let turn = add(t1, t2, -1.0);
    let spin: f64 = sides.iter().filter_map(|m| Some(b.inverse_inertia(m.body?, turn))).sum();
    let limit = |a: f64, most: f64| if a > most { most / a } else { 1.0 };
    let k = limit(length(force) * inverse, LINEAR).min(limit(length(turn) * spin, ANGULAR)) * TICK;
    for (m, f, t) in [(one, force, t1), (two, times(force, -1.0), t2)] {
        if let Some(id) = m.body {
            crate::forces::record(b, id, crate::forces::Group::Magnetic, m.at, times(f, k));
            b.push(id, times(f, k), m.at);
            b.twist(id, times(t, k));
        }
    }
}

impl Mote {
    fn flow(&mut self, at: V) -> V {
        let mut sum = [0.0; 3];
        for (from, moment) in &self.field {
            let r = add(at, *from, -1.0);
            let far = dot(r, r);
            if dot(*moment, *moment) == 0.0 {
                continue;
            }
            if far < 0.2 {
                self.left = -1;
                return [0.0; 3];
            }
            let m = times(*moment, if self.negative { -1.0 } else { 1.0 });
            sum = add(sum, add(times(r, 3.0 * dot(m, r) / far), m, -1.0), 1.0 / far);
        }
        let l = length(sum);
        if l > 0.0 { times(sum, 1.0 / l) } else { sum }
    }

    /// Шаг Рунге — Кутты по силовой линии.
    fn aim(&mut self) {
        const DT: f64 = 0.2;
        let k1 = self.flow(self.at);
        let k2 = self.flow(add(self.at, k1, DT * 0.5));
        let k3 = self.flow(add(self.at, k2, DT * 0.5));
        let k4 = self.flow(add(self.at, k3, DT));
        self.step = [0, 1, 2].map(|i| (k1[i] + 2.0 * k2[i] + 2.0 * k3[i] + k4[i]) * DT / 6.0);
    }
}

/// Красноватая у северного полюса, синеватая у южного.
struct Spark;

impl mod_api::ParticleProvider for Spark {
    fn tick(&self, p: &mut mod_api::ModParticle) {
        if p.age <= 1 {
            p.lifetime = 5;
            p.size = 0.15 * (rand() as f32 * 0.5 + 0.5);
        }
        p.frame = (p.age.max(0) as u32 * 4) / 8;
        p.rgba = if p.velocity[0] < 0.0 { [0.7, 0.7, 1.0, 0.4] } else { [1.0, 0.7, 0.7, 0.4] };
    }
}

pub fn particles(e: &mut mod_api::RegisterParticleProvidersEvent<'_>) {
    e.providers.register(FIELD.into(), Arc::new(Spark));
}

struct Part;

#[mod_api::horizon_part]
impl BlockPart for Part {
    fn state_for_placement(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::StateForPlacementEvent<'_>) -> Option<Option<BlockState>> {
        let text = level.state_string(e.state)?;
        let (yaw, pitch) = (e.context.yaw.to_radians(), e.context.pitch.to_radians());
        let side = [-yaw.sin() * pitch.cos(), -pitch.sin(), yaw.cos() * pitch.cos()];
        let axis = (0..3).max_by(|a, b| side[*a].abs().total_cmp(&side[*b].abs())).unwrap_or(1);
        let look = [[Direction::West, Direction::East], [Direction::Down, Direction::Up], [Direction::North, Direction::South]][axis][usize::from(side[axis] > 0.0)];
        let facing = if e.context.sneaking { look } else { opposite(look) };
        level.block_state_id(&State::new(&text).with("facing", crate::velocity_sensor::name(facing))).map(Some)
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
        let state = State::new(&text);
        let Some(facing) = state.facing().map(crate::link_receivers::normal) else { return };
        let signal = level.best_neighbor_signal(&*host, e.pos).unwrap_or(0).clamp(0, 15);
        if (signal > 0) != state.is("powered") {
            if let Some(new) = host.block_state_id(&state.with("powered", if signal > 0 { "true" } else { "false" })) {
                let _ = level.set_block(host, e.pos, new, BlockUpdateFlags::CLIENTS);
            }
            if signal > 0 {
                crate::sky::earn(&dim, e.pos, "opposite_attract");
            }
        }
        let mut worlds = lock(&WORLDS);
        let world = worlds.entry(dim).or_default();
        let seen = world.tick;
        world.magnets.insert(e.pos, Magnet { facing, signal, seen });
    }
}

pub fn unload(dim: &str) {
    lock(&WORLDS).remove(dim);
}

#[cfg(test)]
mod tests {
    use super::*;

    const UP: V = [0.0, 30.0, 0.0];
    const DOWN: V = [0.0, -30.0, 0.0];

    #[test]
    fn opposite_poles_attract() {
        // Второй магнит под первым: одинаково направленные притягиваются.
        let (f, t1, t2) = forces([0.0, 2.0, 0.0], UP, UP);
        assert!(f[1] < 0.0 && f[0] == 0.0, "{f:?}");
        assert_eq!((length(t1), length(t2)), (0.0, 0.0));
        assert!(forces([0.0, 2.0, 0.0], UP, DOWN).0[1] > 0.0);
        // Рядом — наоборот.
        assert!(forces([2.0, 0.0, 0.0], UP, UP).0[0] > 0.0);
        let near = length(forces([0.0, 2.0, 0.0], UP, UP).0) / length(forces([0.0, 4.0, 0.0], UP, UP).0);
        assert!((near - 8.0).abs() < 1e-9);
    }

    #[test]
    fn a_tilted_magnet_turns_along_the_field() {
        let (_, t, _) = forces([0.0, 2.0, 0.0], [30.0, 0.0, 0.0], UP);
        // Момент ведёт +x к +y: вокруг +z.
        assert!(t[2] > 0.0, "{t:?}");
    }

    #[test]
    fn the_sign_of_x_colours_the_mote() {
        let tint = |x: f64| {
            let mut p = mod_api::ModParticle {
                position: [0.0; 3],
                previous: [0.0; 3],
                velocity: [x, 0.1, 0.0],
                age: 1,
                lifetime: 10,
                size: 0.1,
                rgba: [1.0; 4],
                frame: 0,
                removed: false,
                state: [0.0; 4],
            };
            mod_api::ParticleProvider::tick(&Spark, &mut p);
            p.rgba
        };
        assert!(tint(0.03)[0] > tint(0.03)[2], "север красноватый");
        assert!(tint(-0.03)[0] < tint(-0.03)[2], "юг синеватый");
    }

    #[test]
    fn motes_leave_the_pole() {
        let mut m = Mote { at: [0.0, 0.6, 0.0], step: [0.0; 3], left: 9, negative: false, field: vec![([0.0; 3], UP)] };
        m.aim();
        assert!(m.step[1] > 0.19 && m.left == 9);
        m.at = [0.6, 0.0, 0.0];
        m.aim();
        assert!(m.step[1] < 0.0);
    }
}
