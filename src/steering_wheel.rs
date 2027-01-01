//! Штурвал: за колесо берутся правой кнопкой и крутят мышью, вал повторяет поворот градус в
//! градус. Поведение — как у `SteeringWheelBlock(Entity)`, `SteeringWheelHandler`,
//! `SteeringWheelRenderer` и `SteeringWheelPacket` Create Simulated (MIT),
//! `THIRD_PARTY_NOTICES.md`.

use mod_api::{
    BlockEntityClientTickEvent, BlockEntityClientTicksEvent, BlockEntityPart, BlockEntitySubmitEvent, BlockEntityTickEvent, BlockEntityTickReply, BlockEntityTicksEvent, BlockEntityUpdateTagEvent, BlockPart, BlockState, ClientHost,
    Compound, Direction, DrawContext, Host, InteractionResult, NeighbourUpdate, PayloadCodec, PayloadId, PlayerRef, Registrar, ServerHost, SoundSource, Tag, ToServer,
};
use physblock::api::bodies::{self, Bodies};
use physblock::api::kinetics::{self, KineticBlock, Shape};
use crate::materials::{self, Material};
use physblock::api::values::{Amount, Limit};
use physblock::api::{State, clicks, draw, goggles, hold, opposite};
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, MutexGuard, OnceLock};

const ID: &str = "physblock_aeronautics:steering_wheel";
/// Угол, на который колесо повернули и до которого вал ещё доходит, градусы.
const TARGET: &str = "TargetAngle";
const ANGLE: &str = "Angle";
const HELD: &str = "Held";
const LIMIT: &str = "ScrollValue";
const WOOD: &str = "PbWood";
/// Доски ванили: у колеса каждой породы своя модель.
const WOODS: [&str; 12] = ["oak", "spruce", "birch", "jungle", "acacia", "dark_oak", "mangrove", "cherry", "pale_oak", "bamboo", "crimson", "warped"];
/// Обороты вала в минуту и мощность за оборот.
const RPM: f32 = 16.0;
const CAPACITY: f64 = 16.0;
/// Градусов за тик на 1 об/мин.
pub const STEP: f32 = 0.3;

type Pos = [i32; 3];
type V = [f64; 3];

#[derive(PayloadCodec)]
struct Message {
    x: i32,
    y: i32,
    z: i32,
    /// Сотые доли градуса.
    angle: i32,
    stop: bool,
}

static TO_SERVER: OnceLock<ToServer<Message>> = OnceLock::new();
static INBOX: Mutex<Vec<(PlayerRef, Message)>> = Mutex::new(Vec::new());
static OUTBOX: Mutex<Vec<Message>> = Mutex::new(Vec::new());

/// Что читает компаратор: угол, цель, предел и держат ли колесо.
#[derive(Clone, Copy, Default, PartialEq)]
pub struct Reading {
    pub angle: f32,
    pub target: f32,
    pub limit: f32,
    pub held: bool,
}

static READINGS: LazyLock<Mutex<HashMap<(String, Pos), Reading>>> = LazyLock::new(Default::default);

/// Колесо на экране.
#[derive(Clone, Default)]
struct Wheel {
    state: String,
    angle: [f32; 2],
    target: f32,
    limit: f32,
    held: bool,
    seen: u64,
}

#[derive(Default)]
struct Wheels {
    tick: u64,
    all: HashMap<Pos, Wheel>,
}

static WHEELS: LazyLock<Mutex<Wheels>> = LazyLock::new(Default::default);
/// Колесо под прицелом.
static AIMED: Mutex<Option<Pos>> = Mutex::new(None);

#[derive(Clone, Copy, Debug)]
struct Grip {
    pos: Pos,
    raw: f32,
    angle: f32,
    limit: f32,
    sign: f32,
    shift: bool,
    updated: bool,
    goggles: bool,
}

static GRIPPED: Mutex<Option<Grip>> = Mutex::new(None);

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn model(wood: &str) -> String {
    format!("physblock_aeronautics:block/steering_wheel/{}", if WOODS.contains(&wood) { wood } else { "spruce" })
}

fn planks(item: &str) -> Option<&str> {
    item.strip_prefix("minecraft:")?.strip_suffix("_planks").filter(|w| WOODS.contains(w))
}

pub fn register(r: &mut dyn Registrar) {
    let kind = KineticBlock::new(ID)
        .shape(|s| Shape::one(if s.is("on_floor") { Direction::Down } else { Direction::Up }))
        .generates(|_| 0.0)
        .stress_capacity(CAPACITY)
        .register(r);
    let _ = r.block_entity_part(&kind, Part);
    for wood in WOODS {
        draw::load_model(&model(wood));
    }
    Amount {
        key: LIMIT,
        side_key: None,
        title: "simulated.torsion_spring.angle_limit",
        row: "\u{27f3}",
        above: None,
        format: "%s°",
        min: 1,
        max: Limit::Fixed(360),
        step: 1,
        default: 180,
        clipboard: "Settings",
        slot: |s, _, _| Some(if s.is("on_floor") { ([0, 1, 0], [0.5, 15.5 / 16.0, 0.5]) } else { ([0, -1, 0], [0.5, 0.5 / 16.0, 0.5]) }),
    }
    .register(ID);
    clicks::takes(ID, |_, held| planks(held).is_some());
    materials::set(ID, Material::weight(0.5));
    hold::register(ID, Handle);
    let mut payloads = r.payload_handlers();
    let mut view = payloads.registrar("1");
    let token = view.play_to_server_typed::<Message>(PayloadId(ID.into()), |msg, cx| {
        let player = cx.player().map_err(|e| format!("{e:?}"))?;
        lock(&INBOX).push((player, msg));
        Ok(())
    });
    let _ = TO_SERVER.set(token);
    bodies::on_tick(receive);
}

pub fn float(data: &Compound, key: &str) -> f32 {
    match data.get(&key.into()) {
        Some(Tag::Float(v)) => Some(f32::from_bits(*v)).filter(|v| v.is_finite()).unwrap_or(0.0),
        _ => 0.0,
    }
}

fn limit(data: &Compound) -> f32 {
    match data.get(&LIMIT.into()) {
        Some(Tag::Int(v)) => (*v).clamp(1, 360) as f32,
        _ => 180.0,
    }
}

fn held(data: &Compound) -> bool {
    matches!(data.get(&HELD.into()), Some(Tag::Byte(v)) if *v != 0)
}

fn wood(data: &Compound) -> String {
    match data.get(&WOOD.into()) {
        Some(Tag::String(s)) => s.to_string_lossy(),
        _ => "spruce".to_owned(),
    }
}

/// В какую сторону крутится вал при повороте колеса вперёд.
fn output(s: &State<'_>) -> f32 {
    let back = matches!(s.facing(), Some(Direction::North | Direction::West));
    if back == s.is("on_floor") { -1.0 } else { 1.0 }
}

/// Скорость на этот тик: предельная, а под конец — ровно на остаток угла.
fn drive(angle: f32, target: f32) -> f32 {
    let left = target - angle;
    if left.abs() < 0.001 { 0.0 } else { (left / STEP).clamp(-RPM, RPM) }
}

fn receive(host: &mut dyn ServerHost, b: &mut Bodies<'_>) {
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
        if State::new(&text).id() != ID {
            continue;
        }
        let Some(be) = host.block_entity(b.level, pos) else { continue };
        let limit = be.data(&*host).map_or(180.0, |d| limit(&d));
        let mut change = Compound::default();
        change.insert(TARGET.into(), Tag::Float((m.angle as f32 / 100.0).clamp(-limit, limit).to_bits()));
        change.insert(HELD.into(), Tag::Byte(i8::from(!m.stop)));
        let _ = be.merge_data(host, change);
        if !m.stop {
            crate::sky::give(host, player, "unpowered_steering");
        }
    }
}

/// `getAnalogOutputSignalFrom`: `dir` — куда смотрит компаратор.
pub fn comparator(facing: Direction, dir: Direction, r: Reading) -> i32 {
    if facing == dir {
        return if r.held { 15 } else { 0 };
    }
    if r.angle.abs() < 0.99 || r.limit <= 0.0 {
        return 0;
    }
    let part = (r.target / r.limit).clamp(-1.0, 1.0) * 15.0;
    let value = if part < 0.0 { part.floor() } else { part.ceil() } as i32;
    let value = if matches!(facing, Direction::East | Direction::South) { -value } else { value };
    let clockwise = match facing {
        Direction::North => Direction::East,
        Direction::East => Direction::South,
        Direction::South => Direction::West,
        _ => Direction::North,
    };
    if dir == clockwise {
        value.max(0)
    } else if dir == opposite(clockwise) {
        (-value).max(0)
    } else {
        0
    }
}

/// `tickAudio`: щелчок спицы при переходе между восьмыми оборота; громкость и высота.
fn spoke(old: i32, new: i32) -> Option<(f32, f32)> {
    if old == new {
        return None;
    }
    let crossed = if old > new { new + 1 } else { new };
    if crossed == (old - new).signum() * 4 {
        return None;
    }
    Some(match crossed {
        -4 | 4 => (1.25, 0.85),
        0 => (1.25, 0.5),
        _ => (0.5, 1.25),
    })
}

struct Part;

#[mod_api::horizon_part]
impl BlockPart for Part {
    fn state_for_placement(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::StateForPlacementEvent<'_>) -> Option<Option<BlockState>> {
        let text = level.state_string(e.state)?;
        let c = e.context;
        let floor = match c.face {
            Direction::Up => true,
            Direction::Down => false,
            _ => c.pitch >= 0.0,
        };
        // Лицом к игроку.
        let facing = ["north", "east", "south", "west"][(f64::from(c.yaw) / 90.0).round().rem_euclid(4.0) as usize];
        let text = State::new(&text).with("facing", facing);
        level.block_state_id(&State::new(&text).with("on_floor", if floor { "true" } else { "false" })).map(Some)
    }

    /// Доски меняют дерево колеса.
    fn use_item_on(&self, host: &mut dyn ServerHost, e: &mut mod_api::UseItemOnEvent<'_>) -> Option<InteractionResult> {
        let player = host.player(e.click.player)?;
        if player.entity().is_shift_key_down(&*host).unwrap_or(false) {
            return None;
        }
        let item = e.click.stack?.item().id(&*host);
        let new = planks(item.as_str())?.to_owned();
        let level = player.entity().level(&*host)?;
        let be = host.block_entity(level, e.click.pos)?;
        if wood(&be.data(&*host)?) == new {
            return None;
        }
        let mut change = Compound::default();
        change.insert(WOOD.into(), Tag::String(new.as_str().into()));
        let _ = be.merge_data(host, change);
        if let Some(id) = host.block_state_id(item.as_str()) {
            let _ = level.block_break_effect(host, e.click.pos, id);
        }
        Some(InteractionResult::Success)
    }

    fn has_analog_output(&self, _: &dyn mod_api::LevelHost, e: &mut mod_api::HasAnalogOutputEvent) {
        e.output = true;
    }

    fn analog_output(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::AnalogOutputEvent) {
        let Some(facing) = level.state_string(e.state).and_then(|s| State::new(&s).facing()) else { return };
        let key = (e.dimension.key().id().to_owned(), [e.pos.x, e.pos.y, e.pos.z]);
        let r = lock(&READINGS).get(&key).copied().unwrap_or_default();
        e.output = comparator(facing, opposite(e.face), r);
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
        let state = State::new(&text);
        let nbt = &mut e.entity.nbt;
        let limit = limit(nbt);
        let (old, target) = (float(nbt, ANGLE), float(nbt, TARGET).clamp(-limit, limit));
        // Колесо идёт за валом: перегруженная сеть его держит.
        let angle = old + kinetics::speed(&*host, e.pos) * output(&state) * STEP;
        // Чужой, более быстрый привод колесо не раскручивает.
        let angle = if (target - old) * (angle - old) <= 0.0 { old } else if (target - old).abs() <= (angle - old).abs() { target } else { angle };
        kinetics::set_generated_speed(&*host, e.pos, drive(angle, target) * output(&state));
        if angle != old {
            nbt.insert(ANGLE.into(), Tag::Float(angle.to_bits()));
            *e.reply = BlockEntityTickReply::Changed;
            let turn = |a: f32| {
                let a = if matches!(state.facing(), Some(Direction::North | Direction::West)) { -a } else { a };
                // Предел редко ровно 180.
                let a = if (a.abs() - limit).abs() < 0.01 { a + a.signum() * 0.01 } else { a };
                (a / 45.0).floor() as i32
            };
            if let Some((volume, pitch)) = spoke(turn(old), turn(angle)) {
                let _ = level.play_sound(host, "create:cranking", e.pos.map(|v| f64::from(v) + 0.5), SoundSource::Blocks, volume, pitch);
            }
        }
        let now = Reading { angle, target, limit, held: held(nbt) };
        if lock(&READINGS).insert((dim, e.pos), now) != Some(now) {
            let _ = level.update_neighbors(host, e.pos, id, NeighbourUpdate::OutputSignal);
        }
    }

    fn block_entity_update_tag(&self, e: &mut BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        let nbt = &e.entity.nbt;
        let mut out = Compound::default();
        out.insert(TARGET.into(), Tag::Float(float(nbt, TARGET).to_bits()));
        out.insert(HELD.into(), Tag::Byte(i8::from(held(nbt))));
        out.insert(LIMIT.into(), Tag::Int(limit(nbt) as i32));
        out.insert(WOOD.into(), Tag::String(wood(nbt).as_str().into()));
        Some(out)
    }

    fn block_entity_client_ticks(&self, _: &dyn ClientHost, e: &mut BlockEntityClientTicksEvent<'_>) {
        e.ticks = true;
    }

    fn block_entity_client_tick(&self, host: &mut dyn ClientHost, e: &mut BlockEntityClientTickEvent<'_>) {
        let Some(text) = host.block_state_string(e.state) else { return };
        let nbt = &e.entity.nbt;
        let own = lock(&GRIPPED).filter(|g| g.pos == e.pos).map(|g| g.angle);
        let target = own.unwrap_or_else(|| float(nbt, TARGET));
        let mut wheels = lock(&WHEELS);
        let now = wheels.tick;
        let w = wheels.all.entry(e.pos).or_insert_with(|| Wheel { angle: [target; 2], ..Wheel::default() });
        let next = if own.is_some() { target } else { w.angle[1] + (target - w.angle[1]) * 0.25 };
        w.angle = [w.angle[1], next];
        (w.state, w.target, w.limit, w.held, w.seen) = (text, target, limit(nbt), held(nbt), now);
    }

    fn block_entity_submit(&self, host: &dyn ClientHost, e: &mut BlockEntitySubmitEvent<'_>) {
        let Some(text) = host.block_state_string(e.state) else { return };
        let state = State::new(&text);
        let Some(facing) = state.facing() else { return };
        let nbt = &e.entity.nbt;
        let [old, now] = lock(&WHEELS).all.get(&e.pos).map_or([float(nbt, TARGET); 2], |w| w.angle);
        let d = &mut *e.draw;
        let angle = old + (now - old) * d.partial();
        let angle = if matches!(facing, Direction::North | Direction::West) { -angle } else { angle };
        d.still();
        d.push();
        d.rotate_about([1.0, 0.0, 0.0], 90.0, [0.5; 3]);
        d.rotate_about([0.0, 0.0, 1.0], spin(facing) as f32, [0.5; 3]);
        d.translate([0.0, 6.5 / 16.0, if state.is("on_floor") { -5.0 } else { 5.0 } / 16.0]);
        d.rotate_about([0.0, 1.0, 0.0], angle, [0.5; 3]);
        draw::model(d, &model(&wood(nbt)));
        d.pop();
    }
}

// ───────────────────────── колесо под прицелом ─────────────────────────

/// `Direction.getRotation` стены: сперва столько вокруг Z, затем 90° вокруг X.
fn spin(facing: Direction) -> f64 {
    match facing {
        Direction::North => 180.0,
        Direction::West => 90.0,
        Direction::East => -90.0,
        _ => 0.0,
    }
}

/// Из осей колеса в клетку и обратно (точки — в долях клетки).
fn to_cell(facing: Direction, p: V) -> V {
    let (s, c) = spin(facing).to_radians().sin_cos();
    let [x, y, z] = p.map(|v| v - 0.5);
    let [x, y] = [x * c - y * s, x * s + y * c];
    [x + 0.5, 0.5 - z, y + 0.5]
}

fn to_wheel(facing: Direction, p: V) -> V {
    let (s, c) = spin(facing).to_radians().sin_cos();
    let [x, y, z] = p.map(|v| v - 0.5);
    let (x, y, z) = (x, z, -y);
    [x * c + y * s + 0.5, y * c - x * s + 0.5, z + 0.5]
}

/// Коробки крепления и колеса в осях колеса, в шестнадцатых.
const MOUNT: [f64; 6] = [2.0, 2.0, 0.0, 14.0, 12.0, 16.0];

fn rim(floor: bool) -> [f64; 6] {
    if floor { [-1.0, 13.5, -6.0, 17.0, 15.5, 12.0] } else { [-1.0, 13.5, 4.0, 17.0, 15.5, 22.0] }
}

/// Клетка в мире: середина и оси, какими их видно в кадре.
fn frame(pos: Pos, partial: f32) -> (V, [V; 3]) {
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
        if *lock(&AIMED) != Some(pos) {
            return false;
        }
        let Some(w) = lock(&WHEELS).all.get(&pos).cloned() else { return false };
        // Доски красят колесо, а занятое другим — его.
        if w.held || item == "create:wrench" || planks(item).is_some() {
            return false;
        }
        let sign = if matches!(State::new(&w.state).facing(), Some(Direction::North | Direction::West)) { 1.0 } else { -1.0 };
        *lock(&GRIPPED) = Some(Grip { pos, raw: w.angle[1], angle: w.angle[1], limit: w.limit, sign, shift: false, updated: true, goggles: goggles::worn(host) });
        true
    }

    fn turn(&self, _: &dyn ClientHost, yaw: f64, _: f64) -> bool {
        if let Some(g) = &mut *lock(&GRIPPED) {
            g.drag(yaw);
        }
        true
    }

    fn tick(&self, host: &dyn ClientHost, _: Pos) -> bool {
        let shift = host.local_player().and_then(|p| p.entity().is_shift_key_down(host)).unwrap_or(false);
        if let Some(g) = &mut *lock(&GRIPPED) {
            g.goggles = goggles::worn(host);
            if g.settle(shift) {
                lock(&OUTBOX).push(g.message(false));
            }
        }
        true
    }

    fn stop(&self, _: &dyn ClientHost, _: Pos, _: bool) {
        if let Some(g) = lock(&GRIPPED).take() {
            lock(&OUTBOX).push(g.message(true));
        }
    }

    fn hud(&self, draw: &mut dyn DrawContext) {
        if let Some(g) = lock(&GRIPPED).filter(|g| g.goggles) {
            scale(draw, &g);
        }
    }

    fn tip(&self, _: &State<'_>) -> Option<&'static str> {
        lock(&AIMED).is_some().then_some("simulated.gui.hold_tip.hold_to_rotate")
    }

    fn grab(&self, _: &dyn ClientHost, eye: V, look: V, reach: f64) -> Option<(Pos, f64)> {
        let hit = {
            let wheels = lock(&WHEELS);
            let hits = wheels.all.iter().filter_map(|(pos, w)| {
                let (o, axes) = frame(*pos, 1.0);
                let from = [0, 1, 2].map(|k| eye[k] - o[k]);
                if from.iter().map(|v| v * v).sum::<f64>() > (reach + 2.0).powi(2) {
                    return None;
                }
                let state = State::new(&w.state);
                let facing = state.facing()?;
                let local = |p: V| to_wheel(facing, axes.map(|a| (0..3).map(|k| a[k] * p[k]).sum::<f64>() + 0.5));
                let to = [0, 1, 2].map(|k| from[k] + look[k] * reach);
                let (from, to) = (local(from), local(to));
                let t = crate::throttle_lever::enter(from, to, &rim(state.is("on_floor")))?;
                let mount = crate::throttle_lever::enter(from, to, &MOUNT);
                mount.is_none_or(|m| t < m).then_some((*pos, t * reach))
            });
            hits.min_by(|a, b| a.1.total_cmp(&b.1))
        };
        *lock(&AIMED) = hit.map(|h| h.0);
        hit
    }

    fn outline(&self, pos: Pos, partial: f32) -> Vec<(V, V)> {
        let Some(w) = lock(&WHEELS).all.get(&pos).cloned() else { return Vec::new() };
        let state = State::new(&w.state);
        let Some(facing) = state.facing() else { return Vec::new() };
        let (o, axes) = frame(pos, partial);
        let b = rim(state.is("on_floor"));
        let corner = |i: usize| {
            let p = [0, 1, 2].map(|k| b[if i >> k & 1 == 1 { k + 3 } else { k }] / 16.0);
            let c = to_cell(facing, p).map(|v| v - 0.5);
            [0, 1, 2].map(|k| o[k] + (0..3).map(|i| axes[i][k] * c[i]).sum::<f64>())
        };
        let edges = (0..8usize).flat_map(|i| (0..3).filter(move |k| i >> k & 1 == 0).map(move |k| (i, i | 1 << k)));
        edges.map(|(a, b)| (corner(a), corner(b))).collect()
    }
}

impl Grip {
    /// `activeOnMouseMove`.
    fn drag(&mut self, yaw: f64) {
        let next = (self.raw + (yaw / 10.0) as f32 * self.sign).clamp(-self.limit, self.limit);
        self.updated |= next != self.raw;
        self.raw = next;
    }

    /// `activeTick`: крадучись — по восьмым оборота. Слать ли угол серверу.
    fn settle(&mut self, shift: bool) -> bool {
        self.angle = if shift { ((self.raw / 45.0).round() * 45.0).clamp(-self.limit, self.limit) } else { self.raw };
        self.updated |= shift != self.shift;
        self.shift = shift;
        std::mem::take(&mut self.updated)
    }

    fn message(&self, stop: bool) -> Message {
        let [x, y, z] = self.pos;
        Message { x, y, z, angle: (self.angle * 100.0).round() as i32, stop }
    }
}

/// `wrapDegrees`: в (−180, 180), сами края переходят на другую сторону.
fn wrap(v: f32) -> f32 {
    let f = v % 360.0;
    if f >= 180.0 {
        f - 360.0
    } else if f <= -180.0 {
        f + 360.0
    } else {
        f
    }
}

const SHEET: &str = "simulated:gui/steering_wheel";

/// `renderOverlay`: шкала вверху экрана, видна в очках.
fn scale(draw: &mut dyn DrawContext, g: &Grip) {
    const PER_DEGREE: f32 = 0.56;
    let x = ((draw.size()[0] - 223.0) / 2.0).trunc();
    let y = 10.0;
    let mut blit = |x: f32, y: f32, u: f32, v: f32, w: f32, h: f32| {
        if w > 0.0 {
            draw.sprite(SHEET, [u, v, w, h], [x, y, w, h], None);
        }
    };
    blit(x, y, 0.0, 0.0, 223.0, 31.0);
    let wide = g.limit > 180.0;
    let offset = wrap(g.limit) * PER_DEGREE;
    let active = offset.abs().trunc();
    let center = x + 107.0;
    let real = -g.sign * g.angle;
    // Куда колесо не дойдёт.
    let left = |w: f32| (x, w);
    let right = |from: f32| (from, x + 223.0 - from);
    let dead = if !wide {
        [Some(left(107.0 - active + 4.0)), Some(right(center + active + 8.0))]
    } else {
        [(real <= -180.0).then(|| right(center - active + 4.0)), (real >= 180.0).then(|| left(107.0 + active + 4.0))]
    };
    for (from, w) in dead.into_iter().flatten() {
        blit(from, y, from - x, 32.0, w, 31.0);
    }
    for (side, on) in [(offset, !wide || real <= -180.0), (-offset, !wide || real >= 180.0)] {
        if on {
            blit((center + side).trunc() + 2.0, y + 10.0, 239.0, 0.0, 6.0, 20.0);
        }
    }
    let shown = if wide { wrap(real) } else { real.clamp(-180.0, 180.0) };
    let mark = (center - shown * PER_DEGREE).trunc() + 1.0;
    blit(mark, y + 11.0, 224.0, 0.0, 9.0, 18.0);
    let text = format!("{}°", -real as i32);
    let at = mark + 6.0 - (draw.text_width(&text) / 2.0).trunc();
    for dx in [-1.0, 0.0, 1.0] {
        for dy in [-1.0, 0.0, 1.0] {
            if dx != 0.0 || dy != 0.0 {
                draw.text(&text, [at + dx, y + dy], 0xFF2B_2117, false);
            }
        }
    }
    draw.text(&text, [at, y], 0xFF88_6539, false);
}

pub fn client_tick(host: &mut dyn ClientHost) {
    {
        let mut wheels = lock(&WHEELS);
        wheels.tick += 1;
        let now = wheels.tick;
        wheels.all.retain(|_, w| w.seen + 3 >= now);
    }
    let out = std::mem::take(&mut *lock(&OUTBOX));
    if let Some(token) = TO_SERVER.get() {
        for m in out {
            let _ = token.send(host, &m);
        }
    }
}

pub fn unload(dim: &str) {
    lock(&READINGS).retain(|(d, _), _| d != dim);
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIDES: [Direction; 4] = [Direction::North, Direction::East, Direction::South, Direction::West];

    #[test]
    fn shaft_turns_exactly_as_far_as_the_wheel() {
        for (from, to) in [(0.0, 90.0), (10.0, -47.3), (-180.0, 180.0), (3.0, 3.0)] {
            let (mut angle, mut shaft) = (from, 0.0);
            for _ in 0..200 {
                let rpm = drive(angle, to);
                assert!(rpm.abs() <= RPM);
                shaft += rpm * STEP;
                angle += rpm * STEP;
            }
            assert!((shaft - (to - from)).abs() < 0.01, "{from} → {to}: {shaft}");
        }
    }

    #[test]
    fn rim_is_in_front_of_the_mount() {
        for f in SIDES {
            for floor in [true, false] {
                let b = rim(floor);
                let middle = [0, 1, 2].map(|k| (b[k] + b[k + 3]) / 32.0);
                let p = to_cell(f, middle);
                let out = match f {
                    Direction::North => 0.5 - p[2],
                    Direction::South => p[2] - 0.5,
                    Direction::West => 0.5 - p[0],
                    _ => p[0] - 0.5,
                };
                assert!((out - 6.5 / 16.0).abs() < 1e-9, "{f:?}: {p:?}");
                assert!((p[1] - 0.5 - if floor { 5.0 } else { -5.0 } / 16.0).abs() < 1e-9, "{f:?} {floor}: {p:?}");
                let back = to_wheel(f, p);
                assert!((0..3).all(|k| (back[k] - middle[k]).abs() < 1e-9));
            }
        }
    }

    #[test]
    fn comparators_read_the_turn_from_the_sides() {
        let r = |target: f32| Reading { angle: target, target, limit: 180.0, held: true };
        assert_eq!(comparator(Direction::North, Direction::North, r(0.0)), 15);
        assert_eq!(comparator(Direction::North, Direction::East, r(90.0)), 8);
        assert_eq!(comparator(Direction::North, Direction::West, r(90.0)), 0);
        assert_eq!(comparator(Direction::North, Direction::West, r(-180.0)), 15);
        assert_eq!(comparator(Direction::South, Direction::East, r(90.0)), 8);
        assert_eq!(comparator(Direction::South, Direction::North, r(90.0)), 0);
    }

    #[test]
    fn mouse_and_shift() {
        let mut g = Grip { pos: [0; 3], raw: 0.0, angle: 0.0, limit: 100.0, sign: -1.0, shift: false, updated: false, goggles: false };
        assert!(!g.settle(false));
        g.drag(-300.0);
        assert!(g.settle(false) && !g.settle(false));
        assert_eq!(g.angle, 30.0);
        assert!(g.settle(true));
        assert_eq!(g.angle, 45.0);
        g.drag(-3000.0);
        assert!(g.settle(true));
        assert_eq!((g.raw, g.angle), (100.0, 90.0));
        assert_eq!((wrap(180.0), wrap(-180.0), wrap(270.0)), (-180.0, 180.0, -90.0));
    }

    #[test]
    fn spokes_click() {
        assert_eq!(spoke(0, 0), None);
        assert_eq!(spoke(0, 1), Some((0.5, 1.25)));
        assert_eq!(spoke(0, -1), Some((1.25, 0.5)));
        assert_eq!(spoke(3, 4), Some((1.25, 0.85)));
        assert_eq!(spoke(4, 3), None);
    }
}
