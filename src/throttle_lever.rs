//! Рычаг тяги: за ручку берутся правой кнопкой и ведут мышью, сигнал — от 0 до 15.
//! Поведение — как у `ThrottleLeverBlock(Entity)`, `ThrottleLeverHandler`, `ThrottleLeverRenderer`,
//! `ThrottleLeverClientGripHandler` и `ThrottleLeverSignalPacket` Create Simulated (MIT),
//! `THIRD_PARTY_NOTICES.md`.

use crate::velocity_sensor::redstone;
use mod_api::{
    BlockEntityClientTickEvent, BlockEntityClientTicksEvent, BlockEntityPart, BlockEntitySubmitEvent, BlockEntityTickEvent, BlockEntityTickReply, BlockEntityTicksEvent, BlockEntityUpdateTagEvent, BlockPart, BlockUpdateFlags, ClientHost,
    Compound, Direction, DrawContext, Host, LevelRef, NeighbourUpdate, ParticleKey, ParticleOptions, PayloadCodec, PayloadId, PlayerRef, RandomSource, Registrar, ServerHost, SoundSource, Tag, ToServer,
};
use physblock::api::bodies::{self, Bodies};
use physblock::api::contraptions::BlockRules;
use physblock::api::{State, draw, goggles, hold, wrench};
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, MutexGuard, OnceLock};

pub const ID: &str = "physblock_aeronautics:throttle_lever";
const SIGNAL: &str = "State";
const TIMER: &str = "ChangeTimer";
const PARTS: [&str; 3] = ["handle", "button", "diode"];
/// `ANGLE_LIMIT`.
const TILT: f32 = 40.0;
/// Ось ручки в клетке стоящего рычага.
const PIVOT: [f32; 3] = [0.5, 3.0 / 16.0, 0.5];
/// `THROTTLE_LEVER_HANDLE`: стержень и рукоятка.
const GRIP: [[f64; 6]; 2] = [[7.0, 3.0, 7.0, 9.0, 15.0, 9.0], [6.8, 15.0, 6.8, 9.2, 21.4, 9.2]];

type Pos = [i32; 3];

#[derive(PayloadCodec)]
struct Message {
    x: i32,
    y: i32,
    z: i32,
    signal: i32,
}

static TO_SERVER: OnceLock<ToServer<Message>> = OnceLock::new();
static DUST: OnceLock<ParticleKey> = OnceLock::new();
static INBOX: Mutex<Vec<(PlayerRef, Message)>> = Mutex::new(Vec::new());
static OUTBOX: Mutex<Vec<Message>> = Mutex::new(Vec::new());

struct Lever {
    seen: u64,
    signal: i32,
    support: Direction,
}

#[derive(Default)]
struct World {
    tick: u64,
    levers: HashMap<Pos, Lever>,
}

static WORLDS: LazyLock<Mutex<HashMap<String, World>>> = LazyLock::new(Default::default);

/// Рычаг на экране: наклон и нажатая кнопка, сейчас и тик назад.
#[derive(Clone, Default)]
struct Dial {
    state: String,
    signal: i32,
    angle: [f32; 2],
    press: [f32; 2],
    seen: u64,
}

#[derive(Default)]
struct Dials {
    tick: u64,
    all: HashMap<Pos, Dial>,
}

static DIALS: LazyLock<Mutex<Dials>> = LazyLock::new(Default::default);

/// Рычаг в руке: `value` — место мыши, `signal` — деление под ней (до переворота).
#[derive(Clone, Copy)]
struct Grip {
    pos: Pos,
    inverted: bool,
    value: f32,
    signal: i32,
    shown: f32,
}

static GRIPPED: Mutex<Option<Grip>> = Mutex::new(None);

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn register(r: &mut dyn Registrar) {
    let kind = r.block_entity_type(ID).blocks(&[ID]).build();
    let _ = r.block_entity_part(&kind, Part);
    let _ = DUST.set(r.particle_key("minecraft:dust"));
    for p in PARTS {
        draw::load_model(&model(p));
    }
    let mut payloads = r.payload_handlers();
    let mut view = payloads.registrar("1");
    let token = view.play_to_server_typed::<Message>(PayloadId(ID.into()), |msg, cx| {
        let player = cx.player().map_err(|e| format!("{e:?}"))?;
        lock(&INBOX).push((player, msg));
        Ok(())
    });
    let _ = TO_SERVER.set(token);
    BlockRules::new().brittle().attached_to(|s, side| side == support(s)).register(ID);
    hold::register(ID, Handle);
    wrench::on_use(ID, |host, click| {
        // Ручка стоит на месте, меняется её смысл.
        let Some(be) = host.block_entity(click.level, click.pos) else { return false };
        let Some(data) = be.data(&*host) else { return false };
        let inverted = click.state.is("inverted");
        let next = click.state.with("inverted", if inverted { "false" } else { "true" });
        let Some(id) = host.block_state_id(&next) else { return false };
        if click.level.set_block(host, click.pos, id, BlockUpdateFlags::CLIENTS).is_err() {
            return false;
        }
        let at = place(inverted, int(&data, SIGNAL));
        set_signal(host, click.level, click.pos, !inverted, at);
        true
    });
    goggles::info(ID, |host, target, tip| {
        let Some(data) = target.data(host) else { return };
        let line = host.translate("create.tooltip.analogStrength").unwrap_or_else(|| "%1$s".to_owned());
        tip.title(line.replace("%1$s", &int(&data, SIGNAL).to_string()).replace("%s", &int(&data, SIGNAL).to_string()));
    });
    bodies::on_tick(receive);
}

fn model(part: &str) -> String {
    format!("simulated:block/throttle_lever/{part}")
}

fn int(data: &Compound, key: &str) -> i32 {
    match data.get(&key.into()) {
        Some(Tag::Int(v)) => *v,
        _ => 0,
    }
}

/// Сторона, которой рычаг держится.
fn support(s: &State<'_>) -> Direction {
    match (s.get("face"), s.get("facing")) {
        (Some("floor"), _) => Direction::Down,
        (Some("ceiling"), _) => Direction::Up,
        (_, Some("north")) => Direction::South,
        (_, Some("south")) => Direction::North,
        (_, Some("west")) => Direction::East,
        _ => Direction::West,
    }
}

fn step(d: Direction) -> Pos {
    match d {
        Direction::Down => [0, -1, 0],
        Direction::Up => [0, 1, 0],
        Direction::North => [0, 0, -1],
        Direction::South => [0, 0, 1],
        Direction::West => [-1, 0, 0],
        Direction::East => [1, 0, 0],
    }
}

fn beside(p: Pos, d: Direction) -> Pos {
    let s = step(d);
    [0, 1, 2].map(|i| p[i] + s[i])
}

/// Место ручки при сигнале и наоборот: у перевёрнутого рычага ноль наверху.
fn place(inverted: bool, signal: i32) -> i32 {
    if inverted { 15 - signal } else { signal }
}

/// `setSignal`: ручка встала на деление `at`.
fn set_signal(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, inverted: bool, at: i32) {
    let Some(be) = host.block_entity(level, pos) else { return };
    let signal = place(inverted, at);
    let mut change = Compound::default();
    change.insert(SIGNAL.into(), Tag::Int(signal));
    change.insert(TIMER.into(), Tag::Int(2));
    let _ = be.merge_data(host, change);
    if let Some(l) = lock(&WORLDS).get_mut(level.dimension_id()).and_then(|w| w.levers.get_mut(&pos)) {
        l.signal = signal;
    }
    let _ = level.play_sound(host, "minecraft:block.lever.click", pos.map(|v| f64::from(v) + 0.5), SoundSource::Blocks, 0.2, 0.25 + (at + 5) as f32 / 15.0 * 0.5);
}

fn receive(host: &mut dyn ServerHost, b: &mut Bodies<'_>) {
    let gone: Vec<(Pos, Direction)> = match lock(&WORLDS).get_mut(b.dimension) {
        Some(world) => {
            world.tick += 1;
            let now = world.tick;
            world.levers.extract_if(|_, l| l.seen + 2 < now).filter(|(_, l)| l.signal != 0).map(|(p, l)| (p, l.support)).collect()
        }
        None => Vec::new(),
    };
    // Снятый рычаг больше не питает блок, на котором висел (`onRemove`).
    for (pos, side) in gone {
        let Some(id) = b.level.block_state(&*host, pos) else { continue };
        let text = host.block_state_string(id).unwrap_or_default();
        if State::new(&text).id() != ID {
            for p in [pos, beside(pos, side)] {
                let _ = b.level.update_neighbors(host, p, id, NeighbourUpdate::Neighbours);
            }
        }
    }
    let mine: Vec<_> = lock(&INBOX).extract_if(.., |(p, _)| p.level(&*host).is_none_or(|l| l == b.level)).collect();
    for (player, m) in mine {
        let pos = [m.x, m.y, m.z];
        let Some(eye) = player.entity().eye_position(&*host) else { continue };
        let reach = mod_api::LivingRef::new(player.entity()).attribute_value(&*host, "minecraft:block_interaction_range").unwrap_or(4.5) + 4.0;
        let center = pos.map(|v| f64::from(v) + 0.5);
        let at = b.at(pos).and_then(|body| b.to_world(body, center)).unwrap_or(center);
        if (0..3).map(|i| (at[i] - eye[i]).powi(2)).sum::<f64>() >= reach * reach {
            continue;
        }
        let text = b.level.block_state(&*host, pos).and_then(|s| host.block_state_string(s)).unwrap_or_default();
        let state = State::new(&text);
        if state.id() == ID {
            set_signal(host, b.level, pos, state.is("inverted"), m.signal.clamp(0, 15));
        }
    }
}

struct Part;

#[mod_api::horizon_part]
impl BlockPart for Part {
    fn is_signal_source(&self, _: &dyn mod_api::LevelHost, e: &mut mod_api::IsSignalSourceEvent) {
        e.source = true;
    }

    fn block_signal(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::BlockSignalEvent) {
        let Some(text) = level.state_string(e.state) else { return };
        // Насквозь — только опора.
        if e.direct && e.face != support(&State::new(&text)) {
            e.signal = 0;
            return;
        }
        let worlds = lock(&WORLDS);
        let lever = worlds.get(e.dimension.key().id()).and_then(|w| w.levers.get(&[e.pos.x, e.pos.y, e.pos.z]));
        e.signal = lever.map_or(0, |l| l.signal);
    }

    // Шаблон — ванильный рычаг, а этот щелчком не переключается.
    fn use_without_item(&self, host: &mut dyn ServerHost, e: &mut mod_api::UseWithoutItemEvent<'_>) -> Option<mod_api::InteractionResult> {
        let held = host.player(e.click.player).and_then(|p| mod_api::LivingRef::new(p.entity()).hand_item(&*host, mod_api::Hand::Main));
        let wrench = held.is_some_and(|s| s.item().id(&*host).as_str() == "create:wrench");
        Some(if wrench { mod_api::InteractionResult::Pass } else { mod_api::InteractionResult::Consume })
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
        let Some(id) = level.block_state(&*host, e.pos) else { return };
        let Some(text) = host.block_state_string(id) else { return };
        let support = support(&State::new(&text));
        {
            let mut worlds = lock(&WORLDS);
            let world = worlds.entry(dim).or_default();
            let lever = Lever { seen: world.tick, signal: int(&e.entity.nbt, SIGNAL), support };
            world.levers.insert(e.pos, lever);
        }
        let left = int(&e.entity.nbt, TIMER);
        if left <= 0 {
            return;
        }
        e.entity.nbt.insert(TIMER.into(), Tag::Int(left - 1));
        *e.reply = BlockEntityTickReply::Changed;
        if left == 1 {
            for p in [e.pos, beside(e.pos, support)] {
                let _ = level.update_neighbors(host, p, id, NeighbourUpdate::Neighbours);
            }
        }
    }

    fn block_entity_update_tag(&self, e: &mut BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        let mut out = Compound::default();
        out.insert(SIGNAL.into(), Tag::Int(int(&e.entity.nbt, SIGNAL)));
        Some(out)
    }

    fn block_entity_client_ticks(&self, _: &dyn ClientHost, e: &mut BlockEntityClientTicksEvent<'_>) {
        e.ticks = true;
    }

    fn block_entity_client_tick(&self, host: &mut dyn ClientHost, e: &mut BlockEntityClientTickEvent<'_>) {
        let Some(text) = host.block_state_string(e.state) else { return };
        let signal = int(&e.entity.nbt, SIGNAL);
        let at = place(State::new(&text).is("inverted"), signal) as f32;
        let held = if hold::holds(e.pos) { 1.0 } else { 0.0 };
        let mut dials = lock(&DIALS);
        let now = dials.tick;
        let d = dials.all.entry(e.pos).or_insert_with(|| Dial { angle: [at; 2], ..Dial::default() });
        d.angle = [d.angle[1], d.angle[1] + (at - d.angle[1]) * 0.5];
        d.press = [d.press[1], d.press[1] + (held - d.press[1]) * 0.45];
        (d.state, d.signal, d.seen) = (text, signal, now);
    }

    fn block_entity_submit(&self, host: &dyn ClientHost, e: &mut BlockEntitySubmitEvent<'_>) {
        let Some(text) = host.block_state_string(e.state) else { return };
        let state = State::new(&text);
        let signal = int(&e.entity.nbt, SIGNAL);
        let rest = place(state.is("inverted"), signal) as f32;
        let d = &mut *e.draw;
        let partial = d.partial();
        let dial = lock(&DIALS).all.get(&e.pos).cloned().unwrap_or(Dial { angle: [rest; 2], ..Dial::default() });
        let turns = turns(&state, dial.tilt(partial));
        let press = (dial.press[0] + (dial.press[1] - dial.press[0]) * partial) * -7.0;
        let wall = if state.get("face") == Some("wall") { 180.0 } else { 0.0 };
        for part in PARTS {
            d.push();
            // Диод — на корпусе, ручка с кнопкой ходят.
            let moving = part != "diode";
            for (axis, degrees, pivot) in &turns[..if moving { 4 } else { 3 }] {
                d.rotate_about(*axis, *degrees, *pivot);
            }
            if moving {
                d.rotate_about([0.0, 1.0, 0.0], wall, [0.5; 3]);
            }
            match part {
                "diode" => draw::tinted(d, &model(part), redstone(signal as f32 / 15.0)),
                "button" => {
                    d.rotate_about([1.0, 0.0, 0.0], press, [0.0, 14.0 / 16.0, 0.5]);
                    draw::model(d, &model(part));
                }
                _ => draw::model(d, &model(part)),
            }
            d.pop();
        }
    }
}

impl Dial {
    fn tilt(&self, partial: f32) -> f32 {
        (self.angle[0] + (self.angle[1] - self.angle[0]) * partial) / 15.0 * TILT * 2.0 - TILT
    }
}

type Turn = ([f32; 3], f32, [f32; 3]);

/// `transformHandleExternal`: повороты от клетки к ручке; первые три — корпус.
fn turns(s: &State<'_>, tilt: f32) -> [Turn; 4] {
    let yaw = match s.get("facing") {
        Some("north") => 180.0,
        Some("west") => -90.0,
        Some("east") => 90.0,
        _ => 0.0,
    };
    let (lean, back, tilt) = match s.get("face") {
        Some("wall") => (90.0, 0.0, -tilt),
        Some("ceiling") => (180.0, 180.0, tilt),
        _ => (0.0, 0.0, tilt),
    };
    let (up, east) = ([0.0, 1.0, 0.0], [1.0, 0.0, 0.0]);
    [(up, yaw, [0.5; 3]), (east, lean, [0.5; 3]), (up, back, [0.5; 3]), (east, tilt, PIVOT)]
}

/// Поворот точки вокруг X или Y, как `rotate_about`.
fn turned(p: [f64; 3], (axis, degrees, pivot): &Turn, back: bool) -> [f64; 3] {
    let (sin, cos) = f64::from(if back { -degrees } else { *degrees }).to_radians().sin_cos();
    let c = pivot.map(f64::from);
    let [x, y, z] = [p[0] - c[0], p[1] - c[1], p[2] - c[2]];
    let r = if axis[0] != 0.0 { [x, y * cos - z * sin, y * sin + z * cos] } else { [x * cos + z * sin, y, z * cos - x * sin] };
    [r[0] + c[0], r[1] + c[1], r[2] + c[2]]
}

fn to_cell(p: [f64; 3], turns: &[Turn; 4]) -> [f64; 3] {
    turns.iter().rev().fold(p, |p, t| turned(p, t, false))
}

fn to_handle(p: [f64; 3], turns: &[Turn; 4]) -> [f64; 3] {
    turns.iter().fold(p, |p, t| turned(p, t, true))
}

/// Где луч входит в коробку ручки (точки — в её осях); доля от `from` до `to`.
pub fn enter(from: [f64; 3], to: [f64; 3], b: &[f64; 6]) -> Option<f64> {
    let (mut near, mut far) = (0.0f64, 1.0f64);
    for i in 0..3 {
        let (lo, hi, d) = (b[i] / 16.0, b[i + 3] / 16.0, to[i] - from[i]);
        if d.abs() < 1e-9 {
            if from[i] < lo || from[i] > hi {
                return None;
            }
            continue;
        }
        let (t0, t1) = ((lo - from[i]) / d, (hi - from[i]) / d);
        near = near.max(t0.min(t1));
        far = far.min(t0.max(t1));
    }
    (near <= far).then_some(near)
}

/// Клетка в мире: середина и оси, какими их видно в кадре.
fn frame(pos: Pos, partial: f32) -> ([f64; 3], [[f64; 3]; 3]) {
    let c = pos.map(|v| f64::from(v) + 0.5);
    let o = bodies::shown_frame(c, partial);
    let axes = [0, 1, 2].map(|i| {
        let mut p = c;
        p[i] += 0.25;
        let q = bodies::shown_frame(p, partial);
        [0, 1, 2].map(|k| (q[k] - o[k]) * 4.0)
    });
    (o, axes)
}

struct Handle;

impl hold::Hold for Handle {
    fn start(&self, host: &dyn ClientHost, pos: Pos, item: &str) -> bool {
        if item == "create:wrench" {
            return false;
        }
        let Some(d) = lock(&DIALS).all.get(&pos).cloned() else { return false };
        let state = State::new(&d.state);
        let inverted = state.is("inverted");
        let signal = place(inverted, d.signal);
        let value = signal as f32 / 15.0;
        *lock(&GRIPPED) = Some(Grip { pos, inverted, value, signal, shown: value });
        let _ = host;
        lock(&PUFFS).push((pos, d.state));
        true
    }

    fn turn(&self, _: &dyn ClientHost, _: f64, pitch: f64) -> bool {
        if let Some(g) = &mut *lock(&GRIPPED)
            && g.drag(pitch)
        {
            let [x, y, z] = g.pos;
            lock(&OUTBOX).push(Message { x, y, z, signal: g.signal });
        }
        true
    }

    fn tick(&self, _: &dyn ClientHost, _: Pos) -> bool {
        if let Some(g) = &mut *lock(&GRIPPED) {
            g.shown += (g.signal as f32 / 15.0 - g.shown) * 0.85;
        }
        true
    }

    fn stop(&self, _: &dyn ClientHost, _: Pos, _: bool) {
        *lock(&GRIPPED) = None;
    }

    fn hud(&self, draw: &mut dyn DrawContext) {
        if let Some(g) = *lock(&GRIPPED) {
            scale(draw, &g);
        }
    }

    fn tip(&self, _: &State<'_>) -> Option<&'static str> {
        Some("simulated.gui.hold_tip.hold_to_adjust")
    }

    fn grab(&self, _: &dyn ClientHost, eye: [f64; 3], look: [f64; 3], reach: f64) -> Option<(Pos, f64)> {
        let dials = lock(&DIALS);
        let hits = dials.all.iter().filter_map(|(pos, d)| {
            let (o, axes) = frame(*pos, 1.0);
            let from = [0, 1, 2].map(|k| eye[k] - o[k]);
            if from.iter().map(|v| v * v).sum::<f64>() > (reach + 2.0).powi(2) {
                return None;
            }
            let turns = turns(&State::new(&d.state), d.tilt(1.0));
            let local = |p: [f64; 3]| to_handle(axes.map(|a| (0..3).map(|k| a[k] * p[k]).sum::<f64>() + 0.5), &turns);
            let to = [0, 1, 2].map(|k| from[k] + look[k] * reach);
            let t = GRIP.iter().filter_map(|b| enter(local(from), local(to), b)).min_by(f64::total_cmp)?;
            Some((*pos, t * reach))
        });
        hits.min_by(|a, b| a.1.total_cmp(&b.1))
    }

    fn outline(&self, pos: Pos, partial: f32) -> Vec<([f64; 3], [f64; 3])> {
        let Some(d) = lock(&DIALS).all.get(&pos).cloned() else { return Vec::new() };
        let turns = turns(&State::new(&d.state), d.tilt(partial));
        let (o, axes) = frame(pos, partial);
        let world = |p: [f64; 3]| {
            let c = to_cell(p.map(|v| v / 16.0), &turns).map(|v| v - 0.5);
            [0, 1, 2].map(|k| o[k] + (0..3).map(|i| axes[i][k] * c[i]).sum::<f64>())
        };
        let mut out = Vec::new();
        for b in &GRIP {
            let corner = |i: usize| world([0, 1, 2].map(|k| b[if i >> k & 1 == 1 { k + 3 } else { k }]));
            for i in 0..8usize {
                for k in 0..3 {
                    if i >> k & 1 == 0 {
                        out.push((corner(i), corner(i | 1 << k)));
                    }
                }
            }
        }
        out
    }
}

impl Grip {
    /// `activeOnMouseMove`; сменилось ли деление.
    fn drag(&mut self, pitch: f64) -> bool {
        self.value = (self.value - (pitch / 180.0) as f32).clamp(0.0, 1.0);
        let signal = (self.value * 15.0).round() as i32;
        std::mem::replace(&mut self.signal, signal) != signal
    }
}

const SHEET: &str = "create:gui/value_settings";

/// Стоячая шкала: оригинал поворачивает лежачую на четверть, а Horizon текстуру в окне не
/// крутит — кладём её по пикселю.
fn scale(draw: &mut dyn DrawContext, g: &Grip) {
    let size = draw.size();
    let (cx, cy) = ((size[0] / 2.0).floor() + 16.0, (size[1] / 2.0).floor());
    // Точка лежачей шкалы 100 × 14.
    let mut put = |x: i32, y: i32, u: i32, v: i32, w: i32, h: i32| {
        for i in 0..w {
            for k in 0..h {
                let at = [cx - (y + k - 7) as f32 - 1.0, cy + (x + i - 50) as f32, 1.0, 1.0];
                draw.sprite(SHEET, [(u + i) as f32, (v + k) as f32, 1.0, 1.0], at, None);
            }
        }
    };
    put(3, 3, 0, 0, 94, 8);
    for (x, y, u, v) in [(0, 0, 65, 9), (96, 0, 70, 9), (0, 10, 65, 19), (96, 10, 70, 19)] {
        put(x, y, u, v, 4, 4);
    }
    for k in 0..6 {
        put(0, 4 + k, 65, 14 + k * 4 / 6, 3, 1);
        put(97, 4 + k, 71, 14 + k * 4 / 6, 3, 1);
    }
    put(4, 0, 0, 24, 92, 3);
    put(4, 11, 0, 27, 92, 3);
    let (x, y) = (cx - 7.0, cy - 9.0 + (1.0 - 2.0 * g.shown) * 42.0 + 2.0);
    for (u, w, dx) in [(0.0, 3.0, -3.0), (4.0, 14.0, 0.0), (61.0, 3.0, 14.0)] {
        draw.sprite(SHEET, [u, 9.0, w, 14.0], [x + dx, y, w, 14.0], None);
    }
    draw.text(&place(g.inverted, g.signal).to_string(), [x + 1.0, y + 3.0], 0xFF44_2000, false);
}

static PUFFS: Mutex<Vec<(Pos, String)>> = Mutex::new(Vec::new());

/// `addParticles`: красная пыль у корпуса.
fn puff(host: &mut dyn ClientHost, pos: Pos, state: &State<'_>, size: f32) {
    let Some(&dust) = DUST.get() else { return };
    let back = match state.get("facing") {
        Some("north") => [0.0, 1.0],
        Some("south") => [0.0, -1.0],
        Some("west") => [1.0, 0.0],
        _ => [-1.0, 0.0],
    };
    let s = step(support(state)).map(f64::from);
    let at = [f64::from(pos[0]) + 0.5 + 0.1 * back[0] + 0.2 * s[0], f64::from(pos[1]) + 0.5 + 0.2 * s[1], f64::from(pos[2]) + 0.5 + 0.1 * back[1] + 0.2 * s[2]];
    let _ = host.add_particle(&ParticleOptions::dust(dust, [1.0, 0.0, 0.0], size), at, [0.0; 3]);
}

pub fn sparkle(host: &mut dyn ClientHost, e: &mut mod_api::BlockAnimateTickEvent<'_>) {
    let Some(text) = host.block_state_string(e.state) else { return };
    let state = State::new(&text);
    if state.id() == ID && lock(&DIALS).all.get(&e.pos).is_some_and(|d| d.signal != 0) && e.random.next_float() < 0.25 {
        puff(host, e.pos, &state, 0.5);
    }
}

pub fn client_tick(host: &mut dyn ClientHost) {
    {
        let mut dials = lock(&DIALS);
        dials.tick += 1;
        let now = dials.tick;
        dials.all.retain(|_, d| d.seen + 3 >= now);
    }
    let puffs = std::mem::take(&mut *lock(&PUFFS));
    for (pos, state) in puffs {
        puff(host, pos, &State::new(&state), 1.0);
    }
    let out = std::mem::take(&mut *lock(&OUTBOX));
    if let Some(token) = TO_SERVER.get() {
        for m in out {
            let _ = token.send(host, &m);
        }
    }
}

pub fn unload(dim: &str) {
    lock(&WORLDS).remove(dim);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(face: &str, facing: &str) -> String {
        format!("{ID}[face={face},facing={facing},inverted=false,powered=false]")
    }

    #[test]
    fn mouse_moves_the_lever_by_whole_steps() {
        let mut g = Grip { pos: [0; 3], inverted: false, value: 0.0, signal: 0, shown: 0.0 };
        assert!(!g.drag(-5.0), "меньше половины деления");
        assert!(g.drag(-5.0));
        assert_eq!(g.signal, 1);
        g.drag(-1000.0);
        assert_eq!(g.signal, 15);
        g.drag(90.0);
        assert_eq!((g.signal, place(true, g.signal)), (8, 7));
    }

    #[test]
    fn handle_sticks_out_of_the_support() {
        for (face, facing, out) in [("floor", "north", [0, 1, 0]), ("ceiling", "east", [0, -1, 0]), ("wall", "north", [0, 0, -1]), ("wall", "east", [1, 0, 0])] {
            let text = state(face, facing);
            let s = State::new(&text);
            // Ручка посередине хода смотрит ровно от опоры.
            let top = to_cell([0.5, 21.4 / 16.0, 0.5], &turns(&s, 0.0));
            for k in 0..3 {
                assert!((top[k] - 0.5 - f64::from(out[k]) * (21.4 / 16.0 - 0.5)).abs() < 1e-6, "{text}: {top:?}");
            }
            assert_eq!(step(support(&s)), out.map(|v: i32| -v), "{text}");
        }
    }

    #[test]
    fn look_hits_the_tilted_handle() {
        let text = state("floor", "south");
        let t = turns(&State::new(&text), 40.0);
        let tip = to_cell([0.5, 1.2, 0.5], &t);
        let (from, to) = ([tip[0] - 2.0, tip[1], tip[2]], [tip[0] + 2.0, tip[1], tip[2]]);
        let hit = GRIP.iter().filter_map(|b| enter(to_handle(from, &t), to_handle(to, &t), b)).min_by(f64::total_cmp).unwrap();
        assert!((hit - (2.0 - 0.075) / 4.0).abs() < 1e-6, "{hit}");
        let above = [from[0], 1.5, 0.5];
        assert!(GRIP.iter().all(|b| enter(to_handle(above, &t), to_handle([to[0], 1.5, 0.5], &t), b).is_none()));
    }
}
