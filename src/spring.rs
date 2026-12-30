//! Пружина: два конца на блоках, между ними упругая связь постройки с миром или с другой
//! постройкой. Поведение — как у `SpringBlock(Entity)`, `SpringItemHandler`, `SpringRenderer`
//! Create Simulated (MIT), `THIRD_PARTY_NOTICES.md`.

use mod_api::*;
use physblock::api::bodies::{self, Bodies, TICK};
use physblock::api::contraptions::BlockRules;
use crate::materials::{self, Material};
use crate::spring_force::{self, End, Kick};
use physblock::api::{State, clicks, opposite, replaceable, wrench};
use std::collections::{BTreeMap, HashMap};
use std::sync::{LazyLock, Mutex, MutexGuard, OnceLock};

const ID: &str = "physblock_aeronautics:spring";
/// На сколько клик меняет длину.
const STEP: f64 = 0.25;
const LONGEST: f64 = 9.0;
/// Секунд сверх предела растяжения до обрыва.
const SNAP_TIME: f64 = 0.75;
pub(crate) const RED: u32 = 0xFF_7171;
pub(crate) const LIME: u32 = 0x9E_DE73;
pub(crate) const SIDES: [Direction; 6] = [Direction::Down, Direction::Up, Direction::North, Direction::South, Direction::West, Direction::East];

type Pos = [i32; 3];
type V = [f64; 3];

#[derive(Clone, Copy, PartialEq, Debug)]
struct Spring {
    partner: Pos,
    controller: bool,
    length: f64,
    /// Сколько тиков конец перерастянут и сколько нет пары.
    over: i32,
    alone: i32,
    /// Столько тиков после переезда пару не ищем: блоки участка появляются не сразу.
    grace: i32,
}

#[derive(PayloadCodec)]
struct Place {
    ax: i32,
    ay: i32,
    az: i32,
    bx: i32,
    by: i32,
    bz: i32,
    face_a: i32,
    face_b: i32,
    off_hand: bool,
}

enum Order {
    Place(Place),
    Adjust(Pos, f64),
}

static TO_SERVER: OnceLock<ToServer<Place>> = OnceLock::new();
static OUTBOX: Mutex<Vec<Place>> = Mutex::new(Vec::new());
static INBOX: Mutex<Vec<(PlayerRef, Order)>> = Mutex::new(Vec::new());
static SPRINGS: LazyLock<Mutex<HashMap<String, BTreeMap<Pos, Spring>>>> = LazyLock::new(Default::default);
static DUST: OnceLock<ParticleKey> = OnceLock::new();
/// Клиент: первый выбранный блок и его грань.
static LINK: Mutex<Option<(Pos, Direction)>> = Mutex::new(None);
/// Второй конец под прицелом и подходит ли он.
static AIM: Mutex<Option<(Pos, Direction, bool)>> = Mutex::new(None);

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

pub(crate) fn step(d: Direction) -> Pos {
    crate::link_receivers::normal(d)
}

pub(crate) fn side_of(face: Pos) -> Option<Direction> {
    SIDES.into_iter().find(|d| step(*d) == face)
}

pub(crate) fn face_of(d: Direction) -> BlockFace {
    match d {
        Direction::Down => BlockFace::Down,
        Direction::Up => BlockFace::Up,
        Direction::North => BlockFace::North,
        Direction::South => BlockFace::South,
        Direction::West => BlockFace::West,
        Direction::East => BlockFace::East,
    }
}

pub(crate) fn next(p: Pos, d: Direction) -> Pos {
    let n = step(d);
    [0, 1, 2].map(|i| p[i] + n[i])
}

pub(crate) fn middle(p: Pos) -> V {
    p.map(|v| f64::from(v) + 0.5)
}

pub(crate) fn add(a: V, b: V, k: f64) -> V {
    [0, 1, 2].map(|i| a[i] + b[i] * k)
}

pub(crate) fn sub(a: V, b: V) -> V {
    add(a, b, -1.0)
}

pub(crate) fn dot(a: V, b: V) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub(crate) fn cross(a: V, b: V) -> V {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

pub(crate) fn unit(a: V) -> V {
    let l = dot(a, a).sqrt();
    if l > 1e-9 { a.map(|v| v / l) } else { a }
}

pub(crate) fn distance(a: V, b: V) -> f64 {
    dot(sub(a, b), sub(a, b)).sqrt()
}

/// Середина витка у основания (`getCenter`).
fn root(p: Pos, facing: Direction) -> V {
    add(middle(p), step(facing).map(f64::from), -0.25)
}

fn say(key: &str, color: u32, args: Vec<Text>) -> Text {
    let mut style = text::TextStyle::default();
    style.color = Some(format!("#{color:06x}"));
    Text::translate(format!("simulated.spring.{key}"), args).with_style(style)
}

pub fn register(r: &mut dyn Registrar) {
    let kind = r.block_entity_type(ID).blocks(&[ID]).build();
    let _ = r.block_entity_part(&kind, Part);
    let item = r.item_key(ID);
    r.item_part(item, SpringItem);
    let _ = DUST.set(r.particle_key("minecraft:dust"));
    materials::set(ID, Material::weight(0.5));
    BlockRules::new().brittle().immovable().attached_to(|s, side| s.facing().map(opposite) == Some(side)).register(ID);
    clicks::takes(ID, |_, item| item == ID);
    wrench::on_use(ID, |host, u| {
        let dim = u.level.dimension().id(&*host).map(|d| d.to_string()).unwrap_or_default();
        let Some(partner) = lock(&SPRINGS).get(&dim).and_then(|l| l.get(&u.pos)).map(|s| s.partner) else { return true };
        let size = match u.state.get("size") {
            Some("small") => "medium",
            Some("medium") => "large",
            _ => "small",
        };
        for pos in [u.pos, partner] {
            let Some(text) = spring_at(&*host, u.level, pos) else { continue };
            if let Some(id) = host.block_state_id(&State::new(&text).with("size", size)) {
                let _ = u.level.set_block(host, pos, id, BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS);
            }
        }
        true
    });
    let mut payloads = r.payload_handlers();
    let mut view = payloads.registrar("1");
    let token = view.play_to_server_typed::<Place>(PayloadId("physblock_aeronautics:spring".into()), |msg, cx| {
        let player = cx.player().map_err(|e| format!("{e:?}"))?;
        lock(&INBOX).push((player, Order::Place(msg)));
        Ok(())
    });
    let _ = TO_SERVER.set(token);
    bodies::on_tick(tick);
    bodies::on_moved(|dim, map| {
        if let Some(list) = lock(&SPRINGS).get_mut(dim) {
            *list = moved(std::mem::take(list), map);
        }
    });
}

/// Концы едут вместе со своими блоками, ссылки пар — следом.
fn moved(list: BTreeMap<Pos, Spring>, map: &HashMap<Pos, Pos>) -> BTreeMap<Pos, Spring> {
    let to = |p: Pos| map.get(&p).copied().unwrap_or(p);
    let shift = |(p, s): (Pos, Spring)| {
        let new = Spring { partner: to(s.partner), ..s };
        let gone = to(p) != p || new.partner != s.partner;
        (to(p), if gone { Spring { grace: 60, alone: 0, ..new } } else { new })
    };
    list.into_iter().map(shift).collect()
}

// ───────────────────────── сервер ─────────────────────────

fn spring_at(host: &dyn Host, level: LevelRef, p: Pos) -> Option<String> {
    level.block_state(host, p).and_then(|s| host.block_state_string(s)).filter(|s| State::new(s).id() == ID)
}

/// Предел длины и сообщение об отказе (`tryChangeLengthOrError`).
fn change(length: f64, by: f64, distance: f64) -> Result<f64, &'static str> {
    if by > 0.0 && length >= LONGEST {
        return Err("max_length");
    }
    if by < 0.0 && length <= 1.0 {
        return Err("min_length");
    }
    let new = ((length + by).clamp(1.0, LONGEST) * 4.0).round() / 4.0;
    let now = distance * distance + 1.0;
    if by < 0.0 && now > new * new * 4.0 {
        return Err("too_stretched");
    }
    if by > 0.0 && now < new * new / 4.0 {
        return Err("too_compressed");
    }
    Ok(new)
}

fn in_world(b: &Bodies<'_>, body: Option<u64>, at: V) -> V {
    body.and_then(|k| b.to_world(k, at)).unwrap_or(at)
}

fn apart(b: &Bodies<'_>, p: Pos, q: Pos) -> f64 {
    distance(in_world(b, b.at(p), middle(p)), in_world(b, b.at(q), middle(q)))
}

fn place(host: &mut dyn ServerHost, b: &Bodies<'_>, player: PlayerRef, m: &Place) -> Option<()> {
    let side = |i: i32| usize::try_from(i).ok().and_then(|i| SIDES.get(i)).copied();
    let ends = [([m.ax, m.ay, m.az], side(m.face_a)?), ([m.bx, m.by, m.bz], side(m.face_b)?)];
    let [a, z] = ends.map(|(p, d)| next(p, d));
    let living = LivingRef::new(player.entity());
    let hand = if m.off_hand { Hand::Off } else { Hand::Main };
    let stack = living.hand_item(&*host, hand).filter(|s| s.item().id(&*host).as_str() == ID)?;
    // Клетки ещё пустые и ничьи: постройку знает блок-опора.
    let [from, to] = [(ends[0].0, a), (ends[1].0, z)].map(|(support, p)| in_world(b, b.at(support), middle(p)));
    let far = distance(from, to);
    let eye = player.entity().eye_position(&*host)?;
    let reach = living.attribute_value(&*host, "minecraft:block_interaction_range").unwrap_or(4.5) + 5.0;
    if a == z || far > LONGEST + 1.0 || distance(eye, to) > reach {
        return None;
    }
    for ((support, face), p) in ends.into_iter().zip([a, z]) {
        let free = b.level.block_state(&*host, p).and_then(|s| host.block_state_string(s)).is_some_and(|s| replaceable(State::new(&s).id()));
        if !free || b.level.block_face_sturdy(&*host, support, face_of(face), SupportType::Center) != Some(true) {
            return None;
        }
    }
    let length = (far + 1.0).clamp(1.0, LONGEST);
    for ((_, face), (p, partner, controller)) in ends.into_iter().zip([(a, z, true), (z, a, false)]) {
        let id = host.block_state_id(&format!("{ID}[facing={},size=medium]", crate::velocity_sensor::name(face)))?;
        lock(&SPRINGS).entry(b.dimension.to_owned()).or_default().insert(p, Spring { partner, controller, length, over: 0, alone: 0, grace: 60 });
        b.level.set_block(host, p, id, BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS).ok()?;
    }
    if !player.abilities(&*host).is_some_and(|a| a.instabuild) {
        let _ = living.set_hand_item(host, hand, stack.shrink(1));
    }
    Some(())
}

fn adjust(host: &mut dyn ServerHost, b: &Bodies<'_>, player: PlayerRef, pos: Pos, by: f64) {
    let Some(s) = lock(&SPRINGS).get(b.dimension).and_then(|l| l.get(&pos)).copied() else { return };
    let got = change(s.length, by, apart(b, pos, s.partner));
    if let (Ok(length), Some(list)) = (got, lock(&SPRINGS).get_mut(b.dimension)) {
        for p in [pos, s.partner] {
            if let Some(s) = list.get_mut(&p) {
                s.length = length;
            }
        }
    }
    let (key, color) = got.map_or_else(|e| (e, RED), |_| ("new_length", LIME));
    let _ = player.action_bar(host, say(key, color, vec![Text::literal(format!("{:.2}", got.unwrap_or(s.length)))]));
}

fn tick(host: &mut dyn ServerHost, b: &mut Bodies<'_>) {
    let mine: Vec<_> = lock(&INBOX).extract_if(.., |(p, _)| p.level(&*host).is_none_or(|l| l == b.level)).collect();
    for (player, order) in mine {
        match order {
            Order::Place(m) => {
                let _ = place(host, b, player, &m);
            }
            Order::Adjust(pos, by) => adjust(host, b, player, pos, by),
        }
    }
    let all: Vec<(Pos, Spring)> = lock(&SPRINGS).get(b.dimension).map(|l| l.iter().map(|(p, s)| (*p, *s)).collect()).unwrap_or_default();
    for (pos, mut s) in all {
        let loaded = |p: Pos| b.level.block_state(&*host, p).is_some();
        let own = spring_at(&*host, b.level, pos);
        s.grace = (s.grace - 1).max(0);
        if own.is_none() {
            // Блок сняли: вторая половина исчезнет сама, без предмета.
            if loaded(pos) && s.grace == 0 {
                lock(&SPRINGS).get_mut(b.dimension).map(|l| l.remove(&pos));
            } else {
                keep(b.dimension, pos, s);
            }
            continue;
        }
        let other = spring_at(&*host, b.level, s.partner);
        let paired = other.is_some() && lock(&SPRINGS).get(b.dimension).and_then(|l| l.get(&s.partner)).is_none_or(|o| o.partner == pos);
        s.alone = if !paired && loaded(s.partner) && s.grace == 0 { s.alone + 1 } else { 0 };
        if let (Some(own), Some(other), true) = (&own, &other, paired) {
            s.grace = 0;
            pull(b, pos, &mut s, own, other);
        }
        let snapped = f64::from(s.over) * TICK > SNAP_TIME;
        if snapped || s.alone > 1 {
            lock(&SPRINGS).get_mut(b.dimension).map(|l| l.remove(&pos));
            let _ = b.level.destroy_block(host, pos, snapped, None, false);
        } else {
            keep(b.dimension, pos, s);
        }
    }
}

fn keep(dim: &str, pos: Pos, s: Spring) {
    if let Some(old) = lock(&SPRINGS).get_mut(dim).and_then(|l| l.get_mut(&pos)) {
        *old = s;
    }
}

/// Пара концов на этот тик: клетка и направление каждого, где он стоит (`None` — в мире).
#[derive(Clone, Copy)]
struct Pair {
    ends: [(Option<u64>, Pos, Direction); 2],
    length: f64,
    scale: f64,
}

impl Pair {
    /// Силы одного шага. `frame` переводит точки и направления, `state` — центр масс, скорости, обратные масса и инерция.
    fn kicks(&self, seconds: f64, frame: impl Fn(u64, V, V) -> Option<(V, V)>, state: impl Fn(u64) -> Option<(V, V, V, (f64, [V; 3]))>) -> Option<[(V, Kick); 2]> {
        let end = |(body, pos, facing): (Option<u64>, Pos, Direction)| {
            let (root, middle, normal) = (root(pos, facing), middle(pos), step(facing).map(f64::from));
            let Some(k) = body else { return Some(End { at: root, middle, normal, com: root, ..End::default() }) };
            let ((at, normal), (middle, _)) = (frame(k, root, normal)?, frame(k, middle, normal)?);
            let (com, velocity, spin, (inverse_mass, inverse_inertia)) = state(k)?;
            Some(End { at, middle, normal, com, velocity, spin, inverse_mass, inverse_inertia })
        };
        let [a, z] = self.ends;
        let ends = [end(a)?, end(z)?];
        let [ka, kz] = spring_force::solve(&ends, self.length, self.scale, seconds);
        Some([(ends[0].at, ka), (ends[1].at, kz)])
    }
}

/// `sable$physicsTick`: тянет тот конец, что на постройке; между двумя постройками — главный.
fn pull(b: &mut Bodies<'_>, pos: Pos, s: &mut Spring, own: &str, other: &str) {
    let (own, other) = (State::new(own), State::new(other));
    let (Some(fa), Some(fb)) = (own.facing(), other.facing()) else { return };
    let (Some(a), z) = (b.at(pos), b.at(s.partner)) else { return };
    if z == Some(a) || (z.is_some() && !s.controller) {
        s.over = 0;
        return;
    }
    let scale = match own.get("size") {
        Some("large") => 8.0,
        Some("small") => 0.5,
        _ => 1.0,
    };
    let (at, goal) = (in_world(b, Some(a), root(pos, fa)), in_world(b, z, middle(s.partner)));
    s.over = if distance(at, goal) > s.length * 4.0 + 2.0 { s.over + 1 } else { 0 };

    let pair = Pair { ends: [(Some(a), pos, fa), (z, s.partner, fb)], length: s.length, scale };
    if !b.on_rails(a) && !z.is_some_and(|k| b.on_rails(k)) {
        b.each_substep(move |s| {
            let kicks = pair.kicks(
                s.seconds,
                |k, p, n| Some((s.to_world(k, p)?, s.direction(k, n)?)),
                |k| s.center_of_mass(k).map(|com| (com, s.velocity(k, com), s.angular_velocity(k), s.inverse(k))),
            );
            for ((body, _, _), (at, (push, twist))) in pair.ends.into_iter().zip(kicks.into_iter().flatten()) {
                if let Some(k) = body {
                    s.push(k, push, at);
                    s.twist(k, twist);
                }
            }
        });
        return;
    }
    // Вагон ведёт путь: силы он принимает раз в тик и повернуться от них не может.
    let kicks = pair.kicks(
        TICK,
        |k, p, n| Some((b.to_world(k, p)?, b.direction(k, n)?)),
        |k| {
            let (mass, inertia) = b.inverse(k);
            let inertia = if b.on_rails(k) { Default::default() } else { inertia };
            b.center_of_mass(k).map(|com| (com, b.velocity(k, com), b.angular_velocity(k), (mass, inertia)))
        },
    );
    for ((body, _, _), (at, (push, twist))) in pair.ends.into_iter().zip(kicks.into_iter().flatten()) {
        if let Some(k) = body {
            b.push(k, push, at);
            b.twist(k, twist);
        }
    }
}

const GOAL: [&str; 3] = ["GoalX", "GoalY", "GoalZ"];

fn read(nbt: &Compound) -> Option<Spring> {
    let int = |k: &str| if let Some(Tag::Int(v)) = nbt.get(&k.into()) { Some(*v) } else { None };
    let length = if let Some(Tag::Float(v)) = nbt.get(&"DesiredLength".into()) { f64::from(f32::from_bits(*v)) } else { 1.0 };
    let partner = [int(GOAL[0])?, int(GOAL[1])?, int(GOAL[2])?];
    let controller = matches!(nbt.get(&"Controller".into()), Some(Tag::Byte(v)) if *v != 0);
    Some(Spring { partner, controller, length, over: 0, alone: 0, grace: 20 })
}

fn write(nbt: &mut Compound, s: &Spring) {
    for (k, v) in GOAL.iter().zip(s.partner) {
        nbt.insert((*k).into(), Tag::Int(v));
    }
    nbt.insert("DesiredLength".into(), Tag::Float((s.length as f32).to_bits()));
    nbt.insert("Controller".into(), Tag::Byte(i8::from(s.controller)));
}

struct Part;

#[horizon_part]
impl BlockPart for Part {
    fn use_item_on(&self, host: &mut dyn ServerHost, e: &mut UseItemOnEvent<'_>) -> Option<InteractionResult> {
        let player = host.player(e.click.player)?;
        let held = LivingRef::new(player.entity()).hand_item(&*host, e.click.hand)?;
        if held.item().id(&*host).as_str() != ID {
            return None;
        }
        lock(&INBOX).push((player, Order::Adjust(e.click.pos, STEP)));
        Some(InteractionResult::Success)
    }

    fn update_shape(&self, level: &mut dyn LevelTicksHost, e: &mut UpdateShapeEvent) -> Option<BlockState> {
        let text = level.state_string(e.state)?;
        if State::new(&text).facing() != Some(opposite(e.direction)) {
            return None;
        }
        let other = level.state_string(e.neighbour)?;
        let gone = matches!(State::new(&other).id(), "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air" | "minecraft:water" | "minecraft:lava");
        if gone { level.block_state_id("minecraft:air") } else { None }
    }
}

#[horizon_part]
impl BlockEntityPart for Part {
    fn block_entity_ticks(&self, _: &dyn Host, e: &mut BlockEntityTicksEvent<'_>) {
        e.ticks = true;
    }

    fn block_entity_tick(&self, host: &mut dyn ServerHost, e: &mut BlockEntityTickEvent<'_>) {
        *e.reply = BlockEntityTickReply::Unchanged;
        let mut all = lock(&SPRINGS);
        let list = all.entry(host.dimension().to_owned()).or_default();
        let saved = read(&e.entity.nbt);
        let known = *list.entry(e.pos).or_insert_with(|| saved.unwrap_or(Spring { partner: e.pos, controller: false, length: 1.0, over: 0, alone: 0, grace: 5 }));
        let same = saved.is_some_and(|s| s.partner == known.partner && s.controller == known.controller && s.length == known.length);
        if !same {
            write(&mut e.entity.nbt, &known);
            *e.reply = BlockEntityTickReply::Changed;
            host.block_entity_sync(e.pos);
        }
    }

    fn block_entity_update_tag(&self, e: &mut BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        let mut out = Compound::default();
        write(&mut out, &read(&e.entity.nbt)?);
        Some(out)
    }

    fn block_entity_render_bounding_box(&self, _: &dyn ClientHost, e: &mut BlockEntityRenderBoundingBoxEvent<'_>) {
        *e.bounds = [-40.0, -40.0, -40.0, 41.0, 41.0, 41.0];
    }

    fn block_entity_submit(&self, host: &dyn ClientHost, e: &mut BlockEntitySubmitEvent<'_>) {
        let Some(s) = read(&e.entity.nbt).filter(|s| s.controller) else { return };
        let Some(level) = host.local_player().and_then(|p| p.entity().level(host)) else { return };
        let Some(own) = host.block_state_string(e.state) else { return };
        let Some(other) = spring_at(host, level, s.partner) else { return };
        draw(e.draw, e.pos, &s, State::new(&own), State::new(&other));
    }
}

// ───────────────────────── вид ─────────────────────────

/// Повернуть `v` тем же поворотом, что ведёт `from` к `to`.
fn carry(v: V, from: V, to: V) -> V {
    let (axis, c) = (cross(from, to), dot(from, to));
    if c < -0.9999 {
        return v;
    }
    let k = dot(axis, v) / (1.0 + c);
    let w = cross(axis, v);
    [0, 1, 2].map(|i| v[i] * c + w[i] + axis[i] * k)
}

fn rotate(v: V, axis: V, angle: f64) -> V {
    let (s, c) = angle.sin_cos();
    let (w, k) = (cross(axis, v), dot(axis, v) * (1.0 - c));
    [0, 1, 2].map(|i| v[i] * c + w[i] * s + axis[i] * k)
}

/// Кривая между концами: точка, направление и «верх» на каждом шаге (`generateSpline` и доворот).
fn curve(to: V, na: V, nb: V, sides: [V; 2], facing: Direction) -> Vec<(V, V, V)> {
    let far = dot(to, to).sqrt();
    let reach = far / 5.0 + 0.25;
    let (ca, cb) = (na.map(|v| v * reach), add(to, nb, reach));
    let count = (far.ceil() as usize).clamp(5, 8);
    let mut points: Vec<(V, V)> = Vec::with_capacity(count + 1);
    for i in 0..=count {
        let t = i as f64 / count as f64;
        let mix = |a: V, b: V| add(a, sub(b, a), t);
        let (one, two, three) = (mix([0.0; 3], ca), mix(ca, cb), mix(cb, to));
        let at = mix(mix(one, two), mix(two, three));
        let along = if i == 0 { na } else if i == count { nb.map(|v| -v) } else { unit(sub(at, points[i - 1].0)) };
        points.push((at, along));
    }
    let flat = add(to, na, -dot(to, na));
    let up = if dot(flat, flat) < 1e-6 {
        if step(facing)[1] == 0 { [0.0, 1.0, 0.0] } else { [0.0, 0.0, -1.0] }
    } else {
        let i = (0..3).max_by(|a, b| flat[*a].abs().total_cmp(&flat[*b].abs())).unwrap_or(0);
        [0, 1, 2].map(|k| if k == i { -flat[i].signum() } else { 0.0 })
    };
    // Довернуть так, чтобы конец встал по граням второго блока.
    let last = points.windows(2).fold(up, |u, w| carry(u, w[0].1, w[1].1));
    let end = points[count].1;
    let angle = dot(cross(sides[0], last), end).atan2(dot(sides[0], last));
    let quarter = std::f64::consts::FRAC_PI_2;
    let twist = (angle / quarter).round() * quarter - angle;
    let mut u = up;
    let mut out = vec![(points[0].0, points[0].1, up)];
    for w in points.windows(2) {
        u = rotate(carry(u, w[0].1, w[1].1), w[1].1, twist / count as f64);
        out.push((w[1].0, w[1].1, u));
    }
    out
}

/// Оси клетки на экране: у постройки они повёрнуты вместе с ней.
pub(crate) fn frame(p: Pos, partial: f32) -> [V; 3] {
    let c = middle(p);
    let zero = bodies::shown_frame(c, partial);
    [0, 1, 2].map(|i| sub(bodies::shown_frame([0, 1, 2].map(|k| c[k] + if k == i { 0.25 } else { 0.0 }), partial), zero).map(|v| v * 4.0))
}

pub(crate) fn index(d: Direction) -> i32 {
    SIDES.iter().position(|s| *s == d).unwrap_or(0) as i32
}

fn draw(d: &mut dyn BlockEntityDrawContext, pos: Pos, s: &Spring, own: State<'_>, other: State<'_>) {
    let (Some(fa), Some(fb)) = (own.facing(), other.facing()) else { return };
    let partial = d.partial();
    // Оси своей и чужой постройки в мире.
    let (mine, theirs) = (frame(pos, partial), frame(s.partner, partial));
    let inward = |v: V| [0, 1, 2].map(|i| dot(v, mine[i]));
    let turned = |v: V| inward(add(add(theirs[0].map(|x| x * v[0]), theirs[1], v[1]), theirs[2], v[2]));
    let (start, end) = (root(pos, fa), root(s.partner, fb));
    let to = inward(sub(bodies::shown_frame(end, partial), bodies::shown_frame(start, partial)));
    let (na, nb) = (step(fa).map(f64::from), step(fb).map(f64::from));
    let i = (0..3).position(|i| nb[i] == 0.0).unwrap_or(0);
    let side = [0, 1, 2].map(|k| if k == i { 1.0 } else { 0.0 });
    let points = curve(to, na, turned(nb), [turned(side), turned(cross(nb, side))], fa);

    let (sprite, width, texture) = match own.get("size") {
        Some("small") => ("simulated:block/spring/small_spring", 6.0, 16.0),
        Some("large") => ("simulated:block/spring/large_spring", 10.0, 32.0),
        _ => ("simulated:block/spring/spring", 8.0, 16.0),
    };
    let long: f64 = points.windows(2).map(|w| distance(w[0].0, w[1].0)).sum();
    if long < 1e-6 {
        return;
    }
    let per = (s.length - 0.75) / long * 16.0 / texture;
    let far = dot(to, to).sqrt();
    let limit = s.length * 4.0 + 2.0;
    let begin = (s.length - 0.75) + (limit - (s.length - 0.75)) * 0.7;
    let wave = 0.25 + 0.75 * ((d.animation_time() / 3.0).sin() * 0.5 + 0.5);
    let red = ((far - begin) / (limit - begin)).clamp(0.0, 1.0) * 0.3 * wave;
    let part = |c: f64| ((255.0 + (c - 255.0) * red) as u32) & 0xFF;
    let tint = part(235.0) << 16 | part(50.0) << 8 | part(48.0);

    let base = sub(start, pos.map(f64::from));
    let half = width / 32.0;
    let wide = width / texture * 16.0;
    d.still();
    let mut run = 0.0;
    for w in points.windows(2) {
        let ((p, n, u), (q, m, v)) = (w[0], w[1]);
        let next = run + distance(p, q);
        for inside in [false, true] {
            let sign = if inside { -1.0 } else { 1.0 };
            // Изнутри и направление, и «верх» обратные, поэтому «лево» то же.
            let ring = |at: V, n: V, u: V| {
                let left = unit(cross(u, n));
                (add(base, at, 1.0), left.map(|x| x * half), u.map(|x| x * half * sign))
            };
            let (a, b) = (ring(p, n, u), ring(q, m, v));
            let corner = |r: &(V, V, V), k: [f64; 2]| add(add(r.0, r.1, k[0]), r.2, k[1]);
            let u0 = if inside { wide } else { 0.0 };
            let (from, till) = (sign * run * per, sign * next * per);
            for (one, two) in [([1.0, -1.0], [-1.0, -1.0]), ([-1.0, 1.0], [1.0, 1.0]), ([-1.0, -1.0], [-1.0, 1.0]), ([1.0, 1.0], [1.0, -1.0])] {
                for (x, y) in pieces(from, till) {
                    let at = |t: f64, k: [f64; 2]| {
                        let share = (t - from) / (till - from);
                        let (s, e) = (corner(&a, k), corner(&b, k));
                        add(s, sub(e, s), share).map(|v| v as f32)
                    };
                    let tile = x.min(y).floor();
                    let tile = if x.max(y) - tile > 1.0 + 1e-9 { tile + 1.0 } else { tile };
                    let uv = [u0, (x - tile) * 16.0, u0 + wide, (y - tile) * 16.0].map(|v| v as f32);
                    d.quad(sprite, [at(x, one), at(y, one), at(y, two), at(x, two)], uv, tint);
                }
            }
        }
        run = next;
    }
}

/// Отрезок текстуры, разрезанный по целым плиткам: из общего листа картинка сама не повторится.
fn pieces(from: f64, till: f64) -> Vec<(f64, f64)> {
    let (low, high) = (from.min(till), from.max(till));
    let mut cuts = vec![low];
    let mut k = low.floor() + 1.0;
    while k < high - 1e-6 {
        if k - low > 1e-6 {
            cuts.push(k);
        }
        k += 1.0;
    }
    cuts.push(high);
    let mut out: Vec<(f64, f64)> = cuts.windows(2).map(|w| (w[0], w[1])).collect();
    if from > till {
        out = out.into_iter().rev().map(|(a, b)| (b, a)).collect();
    }
    out
}

// ───────────────────────── предмет ─────────────────────────

fn problem(host: &dyn ClientHost, support: Pos, face: Direction) -> Option<&'static str> {
    let level = host.local_player()?.entity().level(host)?;
    let cell = next(support, face);
    // Соседний чанк участка клиенту не присылают: занято ли там, решит сервер.
    let free = level.block_state(host, cell).and_then(|s| host.block_state_string(s)).is_none_or(|s| replaceable(State::new(&s).id()));
    if !free {
        return Some("block_exists");
    }
    (level.block_face_sturdy(host, support, face_of(face), SupportType::Center) != Some(true)).then_some("not_enough_support")
}

fn second_problem(host: &dyn ClientHost, first: (Pos, Direction), support: Pos, face: Direction) -> Option<&'static str> {
    let (a, b) = (next(first.0, first.1), next(support, face));
    if distance(bodies::shown(middle(a)), bodies::shown(middle(b))) > LONGEST {
        return Some("out_of_range");
    }
    if a == b {
        return Some("same_block");
    }
    problem(host, support, face)
}

fn forget(host: &mut dyn ClientHost) {
    if lock(&LINK).take().is_some() {
        let _ = host.show_action_bar(say("connection_terminated", RED, vec![]));
    }
}

/// С Shift и предметом в руке игра не спрашивает блок (`use_item_on`), а сразу зовёт предмет.
fn shortens(host: &dyn Host, player: EntityRef, pos: Pos) -> bool {
    player.is_shift_key_down(host) == Some(true) && player.level(host).is_some_and(|l| spring_at(host, l, pos).is_some())
}

struct SpringItem;

#[horizon_part]
impl ItemPart for SpringItem {
    fn use_on(&self, host: HostSide, e: &mut UseOnEvent<'_>) -> Option<InteractionResult> {
        let host = match host {
            HostSide::Client(host) => {
                let player = host.local_player()?.entity();
                if shortens(&*host, player, e.pos) {
                    return Some(InteractionResult::Success);
                }
                host
            }
            // Ставит пружину сервер по сообщению клиента, как `PlaceSpringPacket`.
            HostSide::Server(host) => {
                let player = host.player(e.player)?;
                if shortens(&*host, player.entity(), e.pos) {
                    lock(&INBOX).push((player, Order::Adjust(e.pos, -STEP)));
                }
                return Some(InteractionResult::Consume);
            }
        };
        let face = side_of(e.face)?;
        let first = *lock(&LINK);
        let Some(first) = first else {
            if let Some(why) = problem(&*host, e.pos, face) {
                let _ = host.show_action_bar(say(why, RED, vec![]));
                return Some(InteractionResult::Fail);
            }
            *lock(&LINK) = Some((e.pos, face));
            return Some(InteractionResult::Success);
        };
        if host.local_player()?.entity().is_shift_key_down(&*host).unwrap_or(false) {
            forget(host);
            return Some(InteractionResult::Success);
        }
        if let Some(why) = second_problem(&*host, first, e.pos, face) {
            let _ = host.show_action_bar(say(why, RED, vec![]));
            return Some(InteractionResult::Fail);
        }
        *lock(&LINK) = None;
        let ([ax, ay, az], [bx, by, bz]) = (first.0, e.pos);
        lock(&OUTBOX).push(Place { ax, ay, az, bx, by, bz, face_a: index(first.1), face_b: index(face), off_hand: matches!(e.hand, Hand::Off) });
        Some(InteractionResult::Success)
    }

    fn use_item(&self, host: HostSide, _: &mut UseItemEvent<'_>) -> Option<InteractionResult> {
        let HostSide::Client(host) = host else { return None };
        if lock(&LINK).is_none() || !host.local_player()?.entity().is_shift_key_down(&*host).unwrap_or(false) {
            return None;
        }
        forget(host);
        Some(InteractionResult::Success)
    }
}

/// Середина рамки на грани.
fn mark(support: Pos, face: Direction) -> V {
    add(middle(support), step(face).map(f64::from), 0.65)
}

pub fn client_tick(host: &mut dyn ClientHost) {
    let out = std::mem::take(&mut *lock(&OUTBOX));
    if let Some(token) = TO_SERVER.get() {
        for m in out {
            let _ = token.send(host, &m);
        }
    }
    *lock(&AIM) = None;
    let Some(first) = *lock(&LINK) else { return };
    let holds = host.local_player().is_some_and(|p| {
        let living = LivingRef::new(p.entity());
        [Hand::Main, Hand::Off].into_iter().any(|h| living.hand_item(&*host, h).is_some_and(|s| s.item().id(&*host).as_str() == ID))
    });
    if !holds {
        forget(host);
        return;
    }
    let Some((support, face)) = aimed(&*host) else { return };
    let good = second_problem(&*host, first, support, face).is_none();
    *lock(&AIM) = Some((support, face, good));
    let (from, to) = (bodies::shown(mark(first.0, first.1)), bodies::shown(mark(support, face)));
    let rgb = if good { [158.0, 222.0, 115.0] } else { [255.0, 113.0, 113.0] }.map(|v: f32| v / 255.0);
    if let Some(dust) = DUST.get() {
        for _ in 0..4 {
            let at = add(from, sub(to, from), crate::gas_fx::rand());
            let _ = host.add_particle(&ParticleOptions::dust(*dust, rgb, 1.0), at, [0.0; 3]);
        }
    }
}

pub(crate) fn aimed(host: &dyn ClientHost) -> Option<(Pos, Direction)> {
    let player = host.local_player()?;
    let e = player.entity();
    let (eye, look) = (e.eye_position(host)?, e.view_vector(host)?);
    let reach = LivingRef::new(e).attribute_value(host, "minecraft:block_interaction_range").unwrap_or(4.5);
    let hit = physblock::api::rays::seen(host, e.level(host)?, eye, add(eye, look, reach), false)?;
    Some((hit.block, side_of(hit.face)?))
}

/// Падающие пружины в этом тике: скорость вниз и высота до него.
static FALLING: Mutex<Vec<(u32, f64, f64)>> = Mutex::new(Vec::new());
/// Сколько уже пролетела каждая (`fallDistance`: у предметов Horizon его не отдаёт).
static FALLS: LazyLock<Mutex<HashMap<u32, f64>>> = LazyLock::new(Default::default);
const ITEM_GRAVITY: f64 = 0.04;
const ITEM_DRAG: f64 = 0.98;

/// Выброшенная пружина перед своим тиком (`spring_item_bounce/EntityMixin`).
pub fn before_item(host: &dyn Host, kind: &str, id: u32) {
    if kind != "minecraft:item" {
        return;
    }
    let Some(entity) = host.entity(id) else { return };
    if !host.item_entity(entity).and_then(|i| i.stack(host)).is_some_and(|s| s.item().id(host).as_str() == ID) {
        return;
    }
    if let (Some(v), Some(at)) = (entity.velocity(host), entity.position(host)) {
        lock(&FALLING).push((id, v[1], at[1]));
    }
}

/// Скорость вверх после удара о землю; лежащая не подпрыгивает.
fn bounce(before: f64) -> Option<f64> {
    let hit = before - ITEM_GRAVITY;
    (hit < -2.0 * ITEM_GRAVITY).then_some(-hit * ITEM_DRAG)
}

/// Упала — отскакивает с той же скоростью; пролетев 128 блоков, приносит достижение бросившему.
pub fn after_item(host: &mut dyn ServerHost, kind: &str, id: u32) {
    if kind != "minecraft:item" {
        return;
    }
    let Some((_, before, high)) = lock(&FALLING).extract_if(.., |x| x.0 == id).last() else { return };
    let entity = host.entity(id);
    let low = entity.and_then(|e| e.position(&*host)).map(|at| at[1]);
    let (Some(entity), Some(low)) = (entity, low) else {
        lock(&FALLS).remove(&id);
        return;
    };
    let fallen = lock(&FALLS).remove(&id).unwrap_or(0.0) + (high - low).max(0.0);
    if entity.on_ground(&*host) != Some(true) {
        let mut falls = lock(&FALLS);
        // Выгруженные в полёте не копятся.
        if falls.len() > 256 {
            falls.retain(|id, _| host.entity(*id).is_some());
        }
        falls.insert(id, fallen);
        return;
    }
    let (Some(v), Some(up)) = (entity.velocity(&*host), bounce(before)) else { return };
    let _ = entity.set_velocity(host, [v[0], up, v[2]]);
    if fallen >= 128.0
        && let Some(player) = host.item_entity(entity).and_then(|i| i.owner(&*host)).and_then(|o| LivingRef::new(o).player(&*host))
    {
        crate::sky::give(host, player, "must_come_up");
    }
}

/// Рамки вокруг выбранных мест.
pub fn render(e: &mut SubmitCustomGeometryEvent<'_>, partial: f32) {
    let Some(first) = *lock(&LINK) else { return };
    let aim = *lock(&AIM);
    let mut lines = Vec::new();
    for (support, face, good) in [Some((first.0, first.1, true)), aim].into_iter().flatten() {
        let c = mark(support, face);
        let cell = middle(support);
        // Точка за гранью — уже чужая клетка: рамку ведут оси блока-опоры.
        let zero = bodies::shown_frame(cell, partial);
        let axes = frame(support, partial);
        let at = |p: V| (0..3).fold(zero, |sum, i| add(sum, axes[i], p[i] - cell[i]));
        let corner = |bits: usize| at([0, 1, 2].map(|i| c[i] + if bits >> i & 1 == 1 { 0.2 } else { -0.2 }));
        for bits in 0..8 {
            for i in (0..3).filter(|i| bits >> i & 1 == 0) {
                lines.push(WorldLine::new(corner(bits), corner(bits | 1 << i), 0xFF00_0000 | if good { LIME } else { RED }, 4.0, WorldDepth::Tested));
            }
        }
    }
    let _ = e.draw.lines(&lines);
}

pub fn unload(dim: &str) {
    lock(&SPRINGS).remove(dim);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thrown_spring_bounces_but_rests() {
        assert!((bounce(-0.96).unwrap() - 0.98).abs() < 1e-9);
        assert_eq!(bounce(0.0), None);
        assert_eq!(bounce(0.3), None);
    }

    #[test]
    fn length_has_limits_and_reasons() {
        assert_eq!(change(3.0, 0.25, 2.0), Ok(3.25));
        assert_eq!(change(9.0, 0.25, 8.0), Err("max_length"));
        assert_eq!(change(1.0, -0.25, 1.0), Err("min_length"));
        assert_eq!(change(2.0, -0.25, 5.0), Err("too_stretched"));
        assert_eq!(change(8.0, 0.25, 1.0), Err("too_compressed"));
    }

    #[test]
    fn ends_follow_their_blocks() {
        let s = |partner| Spring { partner, controller: true, length: 2.0, over: 0, alone: 0, grace: 0 };
        let list = BTreeMap::from([([0, 0, 0], s([5, 0, 0])), ([5, 0, 0], s([0, 0, 0])), ([9, 0, 0], s([9, 5, 0]))]);
        let new = moved(list, &HashMap::from([([5, 0, 0], [900, 0, 0])]));
        assert_eq!(new[&[0, 0, 0]].partner, [900, 0, 0]);
        assert_eq!((new[&[900, 0, 0]].partner, new[&[900, 0, 0]].grace), ([0, 0, 0], 60));
        assert_eq!(new[&[9, 0, 0]].grace, 0);
        assert!(!new.contains_key(&[5, 0, 0]));
    }

    #[test]
    fn curve_joins_both_ends_without_twist() {
        let up = [0.0, 1.0, 0.0];
        let c = curve([0.0, 4.0, 0.0], up, [0.0, -1.0, 0.0], [[1.0, 0.0, 0.0], [0.0, 0.0, 1.0]], Direction::Up);
        assert_eq!(c.len(), 6);
        assert!(distance(c[5].0, [0.0, 4.0, 0.0]) < 1e-9);
        for (_, n, u) in &c {
            assert!(distance(*n, up) < 1e-9 && distance(*u, [0.0, 0.0, -1.0]) < 1e-9, "{n:?} {u:?}");
        }
        // Под углом «верх» остаётся поперёк и приходит к граням второго блока.
        let c = curve([3.0, 2.0, 0.0], up, [-1.0, 0.0, 0.0], [[0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], Direction::Up);
        let (_, n, u) = c[c.len() - 1];
        assert!(dot(n, u).abs() < 1e-6 && u.iter().filter(|v| v.abs() > 0.99).count() == 1, "{u:?}");
    }

    #[test]
    fn texture_is_cut_by_tiles() {
        assert_eq!(pieces(0.5, 2.25), [(0.5, 1.0), (1.0, 2.0), (2.0, 2.25)]);
        assert_eq!(pieces(-0.5, -1.5), [(-0.5, -1.0), (-1.0, -1.5)]);
        assert_eq!(pieces(1.0, 1.5), [(1.0, 1.5)]);
    }

    #[test]
    fn spring_survives_save_and_load() {
        let s = Spring { partner: [-3, 70, 1_000_000], controller: true, length: 8.75, over: 9, alone: 1, grace: 0 };
        let mut nbt = Compound::default();
        write(&mut nbt, &s);
        assert_eq!(read(&nbt), Some(Spring { over: 0, alone: 0, grace: 20, ..s }));
        assert_eq!(read(&Compound::default()), None);
    }
}
