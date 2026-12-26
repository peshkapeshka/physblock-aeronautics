//! Ручка: за неё держатся правой кнопкой — висят на ней сами или, крадучись и в полёте, тянут
//! постройку за собой. Поведение — как у `HandleBlock(Entity)`, `ClientHandleHandler`,
//! `UpdatePlayerUsingHandlePacket` Create Simulated (MIT), `THIRD_PARTY_NOTICES.md`.

use mod_api::{BlockPart, BlockState, ClientHost, NeighbourUpdate, PayloadCodec, PayloadId, PlayerRef, Registrar, ServerHost, ToClient, ToServer};
use physblock::api::bodies::{self, Bodies, TICK};
use crate::materials::{self, Material};
use physblock::api::contraptions::BlockRules;
use physblock::api::{State, hold, opposite};
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, MutexGuard, OnceLock};

const NAMES: [&str; 18] = [
    "iron", "copper", "white", "orange", "magenta", "light_blue", "yellow", "lime", "pink", "gray", "light_gray", "cyan", "purple", "blue", "brown", "green", "red", "black",
];
/// `MAX_HANDLE_RANGE` и жёсткость, затухание и предел силы (`handleMaxForce`) связи с рукой.
const LONGEST: f64 = 5.0;
const STIFFNESS: f64 = 240.0;
const DAMPING: f64 = 30.0;
const SPIN_DAMPING: f64 = 4.5;
const FORCE: f64 = 120.0;

type Pos = [i32; 3];
type V = [f64; 3];

#[derive(PayloadCodec)]
struct Message {
    x: i32,
    y: i32,
    z: i32,
    /// Сотые доли блока; −1 — игрок висит сам.
    range: i32,
    /// Стоит на этой же постройке: тянуть её нельзя.
    aboard: bool,
    stop: bool,
}

/// Кто в измерении держится за ручки (`ClientboundPlayersHoldingHandlePacket`), по номерам сущностей.
#[derive(PayloadCodec)]
struct Hanging {
    players: Vec<i32>,
}

struct Holder {
    player: PlayerRef,
    range: f64,
    aboard: bool,
    left: i32,
}

static TO_SERVER: OnceLock<ToServer<Message>> = OnceLock::new();
static INBOX: Mutex<Vec<(PlayerRef, Message)>> = Mutex::new(Vec::new());
static OUTBOX: Mutex<Vec<Message>> = Mutex::new(Vec::new());
static HOLDERS: LazyLock<Mutex<HashMap<(String, Pos), Vec<Holder>>>> = LazyLock::new(Default::default);

#[derive(Clone, Copy)]
struct Grip {
    pos: Pos,
    range: f64,
    moving: bool,
}

static HANGING: OnceLock<ToClient<Hanging>> = OnceLock::new();
/// Кого рисовать с поднятыми руками и сколько ещё тиков верить этому списку.
static SHOWN: Mutex<(Vec<u32>, u8)> = Mutex::new((Vec::new(), 0));

static GRIP: Mutex<Option<Grip>> = Mutex::new(None);
/// Вперёд и назад.
static KEYS: Mutex<[bool; 2]> = Mutex::new([false; 2]);

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn id(name: &str) -> String {
    format!("physblock_aeronautics:{name}_handle")
}

fn ours(block: &str) -> bool {
    block.strip_prefix("physblock_aeronautics:").and_then(|s| s.strip_suffix("_handle")).is_some_and(|n| NAMES.contains(&n))
}

fn distance(a: V, b: V) -> f64 {
    (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f64>().sqrt()
}

pub fn register(r: &mut dyn Registrar) {
    for name in NAMES {
        let id = id(name);
        let key = r.block_key(&id);
        r.block_part(key, Part);
        materials::set(&id, Material::weight(0.25));
        hold::register(&id, Handle);
        BlockRules::new().brittle().attached_to(|s, side| s.facing().map(opposite) == Some(side)).register(&id);
    }
    let mut payloads = r.payload_handlers();
    let mut view = payloads.registrar("1");
    let token = view.play_to_server_typed::<Message>(PayloadId("physblock_aeronautics:handle".into()), |msg, cx| {
        let player = cx.player().map_err(|e| format!("{e:?}"))?;
        lock(&INBOX).push((player, msg));
        Ok(())
    });
    let _ = TO_SERVER.set(token);
    let token = view.play_to_client_typed::<Hanging>(PayloadId("physblock_aeronautics:hanging".into()), |msg, _| {
        *lock(&SHOWN) = (msg.players.iter().map(|&i| i as u32).collect(), 30);
        Ok(())
    });
    let _ = HANGING.set(token);
    bodies::on_tick(tick);
}

/// Середина перекладины в клетке (`getGrabCenter`).
fn bar(pos: Pos, state: &str) -> Option<V> {
    let n = crate::link_receivers::normal(State::new(state).facing()?);
    Some([0, 1, 2].map(|i| f64::from(pos[i]) + 0.5 - f64::from(n[i]) * (0.5 - 5.0 / 16.0)))
}

// ───────────────────────── сервер ─────────────────────────

/// Импульс пружины с затуханием за тик, устойчивый при любой массе: `inverse` — обратная масса.
fn spring(gap: f64, speed: f64, inverse: f64, stiffness: f64, damping: f64) -> f64 {
    let soft = stiffness * TICK + damping;
    let force = -(stiffness * gap + soft * speed) / (1.0 + soft * inverse * TICK);
    force.clamp(-FORCE, FORCE) * TICK
}

fn tick(host: &mut dyn ServerHost, b: &mut Bodies<'_>) {
    let mine: Vec<_> = lock(&INBOX).extract_if(.., |(p, _)| p.level(&*host).is_none_or(|l| l == b.level)).collect();
    let mut all = lock(&HOLDERS);
    let mut touched = Vec::new();
    for (player, m) in mine {
        let key = (b.dimension.to_owned(), [m.x, m.y, m.z]);
        let list = all.entry(key.clone()).or_default();
        let was = list.iter().position(|h| h.player == player);
        if m.stop {
            if let Some(i) = was {
                list.remove(i);
                touched.push(key.1);
            }
            continue;
        }
        let range = f64::from(m.range) / 100.0;
        match was {
            Some(i) => (list[i].range, list[i].aboard, list[i].left) = (range.min(2.5), m.aboard, 20),
            None => {
                list.push(Holder { player, range, aboard: m.aboard, left: 20 });
                touched.push(key.1);
                crate::sky::give(host, player, "get_a_grip");
                if player.entity().fall_distance(&*host).unwrap_or(0.0) > 64.0 {
                    crate::sky::give(host, player, "got_a_grip");
                }
            }
        }
    }
    let dim = b.dimension;
    for ((_, pos), list) in all.iter_mut().filter(|((d, _), _)| d == dim) {
        let state = b.level.block_state(&*host, *pos).and_then(|s| host.block_state_string(s)).filter(|s| ours(State::new(s).id()));
        let before = list.len();
        list.retain_mut(|h| {
            h.left -= 1;
            state.is_some() && h.left > 0 && h.player.entity().is_alive(&*host).unwrap_or(false)
        });
        if list.len() != before {
            touched.push(*pos);
        }
        let Some(at) = state.as_deref().and_then(|s| bar(*pos, s)) else { continue };
        for h in list.iter() {
            if h.range < 0.0 {
                let _ = h.player.entity().reset_fall_distance(host);
            } else if !h.aboard {
                drag(host, b, h, *pos, at);
            }
        }
    }
    all.retain(|_, l| !l.is_empty());
    let players: Vec<i32> = all.iter().filter(|((d, _), _)| d == dim).flat_map(|(_, l)| l).map(|h| h.player.entity().id() as i32).collect();
    drop(all);
    // Повтор раз в полсекунды — для тех, кто только что вошёл.
    let again = !players.is_empty() && b.level.game_time(&*host).is_some_and(|t| t % 10 == 0);
    if (again || !touched.is_empty())
        && let Some(token) = HANGING.get()
    {
        let _ = token.send_in_level(host, b.level, &Hanging { players });
    }
    for pos in touched {
        if let Some(s) = b.level.block_state(&*host, pos) {
            let _ = b.level.update_neighbors(host, pos, s, NeighbourUpdate::OutputSignal);
        }
    }
}

/// `HandleConstraint.physicsTick`: постройка тянется ручкой к точке перед глазами.
fn drag(host: &mut dyn ServerHost, b: &mut Bodies<'_>, h: &Holder, pos: Pos, at: V) {
    let Some(body) = b.at(pos) else { return };
    let e = h.player.entity();
    let flying = h.player.abilities(&*host).is_some_and(|a| a.flying);
    if !flying && !e.on_ground(&*host).unwrap_or(false) && !e.is_in_water(&*host).unwrap_or(false) {
        return;
    }
    let (Some(eye), Some(look), Some(at)) = (e.eye_position(&*host), e.view_vector(&*host), b.to_world(body, at)) else { return };
    let goal = [0, 1, 2].map(|i| eye[i] + look[i] * h.range.max(2.0));
    let reach = mod_api::LivingRef::new(e).attribute_value(&*host, "minecraft:block_interaction_range").unwrap_or(4.5) + 2.0;
    if distance(goal, at) > reach {
        return;
    }
    let (speed, spin) = (b.velocity(body, at), b.angular_velocity(body));
    let axis = |i: usize| [0, 1, 2].map(|k| if k == i { 1.0 } else { 0.0 });
    let push = [0, 1, 2].map(|i| spring(at[i] - goal[i], speed[i], b.inverse_mass(body, at, axis(i)), STIFFNESS, DAMPING));
    let twist = [0, 1, 2].map(|i| spring(0.0, spin[i], b.inverse_inertia(body, axis(i)), 0.0, SPIN_DAMPING));
    b.push(body, push, at);
    b.twist(body, twist);
}

struct Part;

#[mod_api::horizon_part]
impl BlockPart for Part {
    fn state_for_placement(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::StateForPlacementEvent<'_>) -> Option<Option<BlockState>> {
        crate::velocity_sensor::placement(level, e)
    }

    /// Без опоры ручка отваливается.
    fn update_shape(&self, level: &mut dyn mod_api::LevelTicksHost, e: &mut mod_api::UpdateShapeEvent) -> Option<BlockState> {
        let text = level.state_string(e.state)?;
        if State::new(&text).facing() != Some(physblock::api::opposite(e.direction)) {
            return None;
        }
        let other = level.state_string(e.neighbour)?;
        let gone = matches!(State::new(&other).id(), "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air" | "minecraft:water" | "minecraft:lava");
        if gone { level.block_state_id("minecraft:air") } else { None }
    }

    fn has_analog_output(&self, _: &dyn mod_api::LevelHost, e: &mut mod_api::HasAnalogOutputEvent) {
        e.output = true;
    }

    fn analog_output(&self, _: &dyn mod_api::LevelHost, e: &mut mod_api::AnalogOutputEvent) {
        let key = (e.dimension.key().id().to_owned(), [e.pos.x, e.pos.y, e.pos.z]);
        e.output = if lock(&HOLDERS).contains_key(&key) { 15 } else { 0 };
    }
}

// ───────────────────────── клиент ─────────────────────────

fn seen_bar(host: &dyn ClientHost, pos: Pos) -> Option<V> {
    let level = host.local_player()?.entity().level(host)?;
    let state = level.block_state(host, pos).and_then(|s| host.block_state_string(s)).filter(|s| ours(State::new(s).id()))?;
    Some(bodies::shown(bar(pos, &state)?))
}

fn longest(host: &dyn ClientHost) -> f64 {
    let reach = host.local_player().and_then(|p| mod_api::LivingRef::new(p.entity()).attribute_value(host, "minecraft:block_interaction_range"));
    reach.unwrap_or(4.5).min(LONGEST)
}

struct Handle;

impl hold::Hold for Handle {
    fn start(&self, host: &dyn ClientHost, pos: Pos, item: &str) -> bool {
        if !matches!(item, "" | "minecraft:air" | "create:extendo_grip") {
            return false;
        }
        let Some((player, at)) = host.local_player().zip(seen_bar(host, pos)) else { return false };
        let Some(eye) = player.entity().eye_position(host) else { return false };
        let moving = player.entity().is_shift_key_down(host).unwrap_or(false);
        *lock(&GRIP) = Some(Grip { pos, range: distance(at, eye).min(longest(host)), moving });
        true
    }

    fn turn(&self, _: &dyn ClientHost, _: f64, _: f64) -> bool {
        false
    }

    fn tick(&self, host: &dyn ClientHost, pos: Pos) -> bool {
        let held = host.local_player().and_then(|p| mod_api::LivingRef::new(p.entity()).hand_item(host, mod_api::Hand::Main));
        let free = held.is_none_or(|s| matches!(s.item().id(host).as_str(), "minecraft:air" | "create:extendo_grip"));
        free && seen_bar(host, pos).is_some()
    }

    fn stop(&self, _: &dyn ClientHost, [x, y, z]: Pos, _: bool) {
        *lock(&GRIP) = None;
        lock(&OUTBOX).push(Message { x, y, z, range: -100, aboard: false, stop: true });
    }

    fn scroll(&self, host: &dyn ClientHost, by: f64) -> bool {
        let most = longest(host);
        if let Some(g) = &mut *lock(&GRIP) {
            g.range = (g.range + by).clamp(1.0, most);
        }
        true
    }

    fn catches(&self) -> bool {
        true
    }
}

/// `PlayerHoldingHandleRenderer.setHangingPose`: повороты левой и правой руки (x, y, z) у головы,
/// наклонённой на `head`. Наклон правой по z оригинал не трогает.
fn raised(head: f32) -> [(f32, f32, Option<f32>); 2] {
    let up = (-80f32).to_radians() + head;
    [(up, 15f32.to_radians(), Some(0.0)), (up, (-15f32).to_radians(), None)]
}

/// Висящего на ручке игрока видно с поднятыми руками.
pub fn pose(e: &mut mod_api::LivingModelPosedEvent<'_>) {
    // Броня позируется вслед за телом: `HumanoidModelMixin` тоже правит каждую модель.
    if !e.layer.starts_with("minecraft:player") || !lock(&SHOWN).0.contains(&e.entity.id) {
        return;
    }
    let Some(head) = e.model.pose_by_name("head").map(|h| h.x_rot) else { return };
    for (name, (x, y, z)) in ["left_arm", "right_arm"].into_iter().zip(raised(head)) {
        if let Some(mut arm) = e.model.pose_by_name(name) {
            (arm.x_rot, arm.y_rot, arm.z_rot) = (x, y, z.unwrap_or(arm.z_rot));
            e.model.set_pose_by_name(name, arm);
        }
    }
}

/// Толчок, который подтягивает глаза игрока к точке под ручкой.
fn hang(bar: V, eye: V, look: V, velocity: V, range: f64) -> V {
    let back = range * 0.4 + (-look[1]).max(0.0);
    let gap = [0, 1, 2].map(|i| bar[i] - look[i] * back - eye[i]);
    let far = distance(gap, [0.0; 3]);
    let k = if far > 2.0 { 2.0 / far } else { 1.0 };
    [0, 1, 2].map(|i| gap[i] * k * 0.3 - velocity[i] * 0.75)
}

pub fn input(e: &mod_api::MovementInputEvent) {
    *lock(&KEYS) = [e.forward_key, e.backward_key];
}

pub fn client_tick(host: &mut dyn ClientHost) {
    {
        let mut shown = lock(&SHOWN);
        shown.1 = shown.1.saturating_sub(1);
        if shown.1 == 0 {
            shown.0.clear();
        }
    }
    let grip = *lock(&GRIP);
    if let Some(g) = grip
        && let Some(player) = host.local_player()
        && let Some(bar) = seen_bar(&*host, g.pos)
    {
        let [x, y, z] = g.pos;
        let flying = player.abilities(&*host).is_some_and(|a| a.flying);
        if g.moving || flying {
            lock(&OUTBOX).push(Message { x, y, z, range: (g.range * 100.0) as i32, aboard: bodies::standing_on(g.pos), stop: false });
        } else {
            let [ahead, back] = *lock(&KEYS);
            let step = if ahead { -0.5 } else { 0.0 } + if back { 0.5 } else { 0.0 };
            let range = (g.range + step).clamp(1.0, longest(&*host));
            if let Some(g) = &mut *lock(&GRIP) {
                g.range = range;
            }
            lock(&OUTBOX).push(Message { x, y, z, range: -100, aboard: false, stop: false });
            let e = player.entity();
            if let (Some(eye), Some(look)) = (e.eye_position(&*host), e.view_vector(&*host)) {
                let kick = hang(bar, eye, look, e.velocity(&*host).unwrap_or([0.0; 3]), range);
                host.push_player(kick.map(|v| v as f32));
            }
        }
    }
    let out = std::mem::take(&mut *lock(&OUTBOX));
    if let Some(token) = TO_SERVER.get() {
        for m in out {
            let _ = token.send(host, &m);
        }
    }
}

pub fn unload(dim: &str) {
    lock(&HOLDERS).retain(|(d, _), _| d != dim);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hand_spring_is_stable_and_limited() {
        for mass in [0.1, 1.0, 5.0] {
            let (mut at, mut v) = (1.0, 0.0);
            for _ in 0..200 {
                v += spring(at, v, 1.0 / mass, STIFFNESS, DAMPING) / mass;
                at += v * TICK;
                assert!(at.abs() < 1.6, "{mass}: {at}");
            }
            assert!(at.abs() < 0.01, "{mass}: {at}");
        }
        assert_eq!(spring(9.0, 0.0, 0.001, STIFFNESS, DAMPING), -FORCE * TICK);
    }

    #[test]
    fn arms_go_up_and_follow_the_head() {
        let [left, right] = raised(0.0);
        assert!(left.0 < -1.3 && left.0 == right.0 && left.1 == -right.1 && left.2 == Some(0.0) && right.2.is_none());
        assert!((raised(0.5)[0].0 - left.0 - 0.5).abs() < 1e-6);
    }

    #[test]
    fn hanging_player_settles_under_the_bar() {
        let (bar, look) = ([0.0, 5.0, 0.0], [0.0, 0.0, 1.0]);
        let (mut eye, mut v) = ([0.0, 2.0, 0.0], [0.0; 3]);
        for _ in 0..60 {
            let kick = hang(bar, eye, look, v, 2.0);
            v = [0, 1, 2].map(|i| v[i] + kick[i]);
            eye = [0, 1, 2].map(|i| eye[i] + v[i]);
        }
        assert!(distance(eye, [0.0, 5.0, -0.8]) < 0.01, "{eye:?}");
    }

    #[test]
    fn bar_is_by_the_wall() {
        let at = bar([0; 3], "physblock_aeronautics:iron_handle[axis_along_first=false,facing=up]").unwrap();
        assert_eq!(at, [0.5, 0.3125, 0.5]);
        assert!(ours("physblock_aeronautics:light_blue_handle") && !ours("physblock_aeronautics:steering_wheel"));
    }
}
