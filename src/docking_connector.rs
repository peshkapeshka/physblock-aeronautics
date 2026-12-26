//! Стыковочный разъём: под сигналом выдвигается на блок, тянет к себе встречный разъём другой
//! постройки, сцепляется с ним и передаёт через стык предметы и жидкость. Поведение — как у
//! `DockingConnectorBlock(Entity)`, `DockingConnectorPair`, `PairedDockingConnectorBlock`,
//! `DockingConnectorRenderer` Create Simulated (MIT), `THIRD_PARTY_NOTICES.md`.

use crate::anchor::{Anchor, Q, V, add, arc, cross, dot, from_arc, inverse, length, product, times, turned};
use crate::gas_fx::rand;
use crate::link_receivers::normal;
use mod_api::{
    BlockEntityClientTickEvent, BlockEntityClientTicksEvent, BlockEntityPart, BlockEntityRef, BlockEntityRenderBoundingBoxEvent, BlockEntitySubmitEvent, BlockEntityTickEvent,
    BlockEntityTickReply, BlockEntityTicksEvent, BlockEntityUpdateTagEvent, BlockPart, BlockState, BlockUpdateFlags, ClientHost, CloneItemStackEvent, Components, Compound, Direction, FLUIDS,
    FluidResource, FluidStack, Host, ITEMS, Identifier, ItemResource, ItemStack, LevelHost, LevelRef, LevelTicksHost, ModContainer, NeighbourUpdate, Registrar, ResourceHandler, ServerHost,
    SoundPlay, SoundSource, StateForPlacementEvent, Tag, Transaction, UpdateShapeEvent,
};
use physblock::api::bodies::{self, Bodies, TICK};
use physblock::api::contraptions::BlockRules;
use crate::materials;
use physblock::api::{State, display, draw, opposite};
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, MutexGuard};

const ID: &str = "physblock_aeronautics:docking_connector";
/// Невидимый блок на месте выдвинутой головки.
const PAIRED: &str = "physblock_aeronautics:paired_docking_connector";
const AIR: &str = "minecraft:air";

/// Середина магнита и торец головки — в стольких блоках от середины разъёма.
const MAGNET: f64 = 1.4;
const TIP: f64 = 1.5;
/// Дальше этого пара не ищется, а магнит не тянет.
const SEARCH: f64 = 8.0;
const PULL: f64 = 4.0;
/// `dockingConnectorStrength` и пределы ускорения.
const STRENGTH: f64 = 1000.0;
const LINEAR: f64 = 500.0;
const ANGULAR: f64 = 50.0;
/// Сцепляются, если ближе полублока и ровнее 20°.
const CLOSE: f64 = 0.5;
const STRAIGHT: f64 = 20.0;
/// За тик: выдвижение и поворот лапок.
const STRETCH: f32 = 0.1;
const GRIP: f32 = 0.15;
const TANK: u32 = 1000;

const EXTENSION: &str = "Extension";
const FEET: &str = "Feet";
const TARGET: &str = "Target";
const OTHER: &str = "OtherConnector";
const FLUID: &str = "Tank";

type Pos = [i32; 3];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
enum Phase {
    #[default]
    Off,
    Extended,
    Locking,
    Locked,
}

#[derive(Clone, Debug)]
struct Dock {
    facing: Direction,
    powered: bool,
    extension: f32,
    feet: f32,
    phase: Phase,
    other: Option<Pos>,
    closest: f64,
    /// Доля пути к сцепке, уже пройденная суставом.
    path: f64,
    anchor: Anchor,
    /// Торец головки в мире: туда звучит.
    tip: V,
    seen: u64,
    signal: i32,
    /// Имя постройки, на которой стоит второй разъём.
    name: String,
}

impl Dock {
    fn new(facing: Direction, extension: f32, feet: f32, other: Option<Pos>) -> Dock {
        let phase = match other {
            Some(_) if feet >= 1.0 => Phase::Locked,
            Some(_) => Phase::Locking,
            None if extension >= 1.0 => Phase::Extended,
            None => Phase::Off,
        };
        Dock { facing, powered: false, extension, feet, phase, other, closest: f64::MAX, path: 0.0, anchor: Anchor::default(), tip: [0.0; 3], seen: 0, signal: 0, name: String::new() }
    }

    fn extended(&self) -> bool {
        self.powered && self.extension >= 1.0
    }

    fn release(&mut self) {
        (self.other, self.closest, self.path, self.anchor) = (None, f64::MAX, 0.0, Anchor::default());
        self.name.clear();
        self.phase = if self.extended() { Phase::Extended } else { Phase::Off };
    }

    /// Что читает компаратор.
    fn comparator(&self) -> i32 {
        match (self.extended(), self.other) {
            (false, _) => 0,
            (true, Some(_)) => 15,
            (true, None) => 14i32.saturating_sub((14.0 * self.closest / 4.0) as i32).clamp(0, 14),
        }
    }
}

#[derive(Default)]
struct World {
    tick: u64,
    docks: HashMap<Pos, Dock>,
}

impl World {
    /// Расцепить разъём и его пару; ответ — где это было.
    fn undock(&mut self, pos: Pos) -> Option<V> {
        let a = self.docks.get_mut(&pos)?;
        let (other, tip) = (a.other?, a.tip);
        a.release();
        let mut at = tip;
        if let Some(b) = self.docks.get_mut(&other).filter(|b| b.other == Some(pos)) {
            at = times(add(tip, b.tip, 1.0), 0.5);
            b.release();
        }
        Some(at)
    }
}

static WORLDS: LazyLock<Mutex<HashMap<String, World>>> = LazyLock::new(Default::default);

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn register(r: &mut dyn Registrar) {
    let kind = r.block_entity_type(ID).blocks(&[ID]).build();
    let _ = r.block_entity_part(&kind, Part);
    let key = r.block_key(ID);
    r.block_container(&key, ModContainer { slots: 1, faces: std::array::from_fn(|_| Vec::new()), inputs: Vec::new(), outputs: Vec::new(), menu: None });
    r.block_capability_before_game(&ITEMS, &key, |_, at, _, be| Some(Box::new(Items { pos: at.pos, be: be? }) as Box<dyn ResourceHandler<ItemResource>>));
    r.block_capability_before_game(&FLUIDS, &key, |_, at, _, be| Some(Box::new(Fluids { pos: at.pos, be: be? }) as Box<dyn ResourceHandler<FluidResource>>));
    let head = r.block_key(PAIRED);
    r.block_part(head, Paired);
    // В оригинале постройки Create его не берут (`create:non_movable`). Здесь брать можно: по тем же
    // правилам physblock собирает и следящий подшипник, а под ним разъём нужен (запрос 25).
    BlockRules::new().attached_to(|s, side| s.is("extended") && s.facing() == Some(side)).register(ID);
    materials::set(ID, materials::Material::weight(1.0));
    materials::set(PAIRED, materials::Material::weight(0.5).volume(0.5));
    for part in PARTS {
        draw::load_model(&model(part));
    }
    display::source(ID, "simulated.display_source.sublevel_name", |_, level, pos| {
        Some(lock(&WORLDS).get(level.dimension_id()).and_then(|w| w.docks.get(&pos)).map_or_else(String::new, |d| d.name.clone()))
    });
    bodies::on_tick(tick);
    bodies::on_moved(|dim, cells| {
        if let Some(w) = lock(&WORLDS).get_mut(dim) {
            moved(w, cells);
        }
    });
}

fn moved(w: &mut World, cells: &HashMap<Pos, Pos>) {
    for (from, dock) in std::mem::take(&mut w.docks) {
        let other = dock.other.map(|o| cells.get(&o).copied().unwrap_or(o));
        w.docks.insert(cells.get(&from).copied().unwrap_or(from), Dock { other, ..dock });
    }
}

pub fn unload(dim: &str) {
    lock(&WORLDS).remove(dim);
}

fn middle(p: Pos) -> V {
    p.map(|v| f64::from(v) + 0.5)
}

fn step(p: Pos, d: Direction, n: i32) -> Pos {
    let s = normal(d);
    [0, 1, 2].map(|i| p[i] + s[i] * n)
}

// ───────────────────────── взаимное положение ─────────────────────────

/// Поворот, который ведёт +y туда, куда смотрит блок (`Direction.getRotation`).
pub(crate) fn upright(d: Direction) -> Q {
    use std::f64::consts::{FRAC_PI_2, PI};
    let tip = from_arc([FRAC_PI_2, 0.0, 0.0]);
    let spin = |a: f64| product(tip, from_arc([0.0, 0.0, a]));
    match d {
        Direction::Up => [0.0, 0.0, 0.0, 1.0],
        Direction::Down => from_arc([PI, 0.0, 0.0]),
        Direction::South => tip,
        Direction::North => spin(PI),
        Direction::West => spin(FRAC_PI_2),
        Direction::East => spin(-FRAC_PI_2),
    }
}

/// Каким повороту второго разъёма быть, чтобы он смотрел навстречу первому: из четырёх положений
/// через 90° — ближайшее к нынешнему. Всё в сетке первого; `two` — нынешний поворот второго.
fn target(one: Q, two: Q) -> Q {
    use std::f64::consts::{FRAC_PI_2, PI};
    let flip = product(one, from_arc([PI, 0.0, 0.0]));
    let near = |q: &Q| (0..4).map(|i| q[i] * two[i]).sum::<f64>().abs();
    (0..4).map(|k| product(flip, from_arc([0.0, FRAC_PI_2 * f64::from(k), 0.0]))).max_by(|a, b| near(a).total_cmp(&near(b))).unwrap_or(flip)
}

/// Как стоят друг к другу разъёмы разных построек.
struct Meeting {
    /// Поворот сетки второго в сетке первого после сцепки.
    turn: Q,
    /// На сколько второму повернуться до него (ось·угол, в мире).
    left: V,
}

fn meeting(facing: [Direction; 2], turns: [Q; 2]) -> Meeting {
    let own = facing.map(upright);
    let grid = product(inverse(turns[0]), turns[1]);
    let two = product(grid, own[1]);
    let goal = target(own[0], two);
    let left = turned(turns[0], arc(product(goal, inverse(two))));
    Meeting { turn: product(goal, inverse(own[1])), left }
}

/// Какую долю остатка пройти, чтобы из `path` пройденного стало `next`.
fn share(path: f64, next: f64) -> f64 {
    if next >= 1.0 { 1.0 } else { ((next - path) / (1.0 - path)).clamp(0.0, 1.0) }
}

// ───────────────────────── магнит ─────────────────────────

/// Сила на первый магнит и моменты обоих, без пределов; `fs`, `ts` — насколько поле ослабло.
struct Field {
    force: V,
    torque: [V; 2],
    fs: f64,
    ts: f64,
}

/// `r` — от второго магнита к первому, `m` — их моменты, `left` — сколько первому доворачиваться
/// вокруг общей оси, `k` — ослабление: у кого-то есть пара ближе.
fn field(r: V, m: [V; 2], left: V, k: f64) -> Field {
    let far = length(r);
    let fs = 4.0 * k / (1.0 + (far - 0.25).max(0.0)).powi(4);
    let ts = k / (1.0 + (far - 0.5).max(0.0)).powi(2);
    let (a, b) = (dot(m[0], r), dot(m[1], r));
    let f = add(add(times(m[1], -a), m[0], -b), r, dot(m[0], m[1]) + 3.0 * a * b / (far * far + 1.0e-12));
    let v = times(add(m[0], m[1], -1.0), 0.5);
    let spin = times(v, dot(v, left) * ts);
    let torque = [times(cross(m[1], m[0]), ts), times(cross(m[0], m[1]), ts)];
    Field { force: times(f, fs / 3.0), torque: [add(torque[0], spin, 1.0), add(torque[1], spin, -1.0)], fs, ts }
}

struct Placed {
    pos: Pos,
    body: Option<u64>,
    turn: Q,
    tip: V,
    magnet: V,
    facing: V,
    dock: Dock,
}

fn attract(b: &mut Bodies<'_>, one: &Placed, two: &Placed, left: V) {
    let r = add(one.magnet, two.magnet, -1.0);
    let far = length(r);
    let m = [one, two].map(|p| times(p.facing, STRENGTH.sqrt()));
    let facing = -dot(m[0], m[1]);
    if far >= PULL || facing <= 0.0 {
        return;
    }
    let d = one.dock.closest.min(two.dock.closest);
    let k = if d < 0.9 * far { (d / (far + 1.0e-5)).powi(2) } else { 1.0 };
    let f = field(r, m, times(left, -1.0), k);
    let turn = add(f.torque[0], f.torque[1], -1.0);
    let sides = [one, two];
    let mass = |dir: V| -> f64 { sides.iter().filter_map(|p| Some(b.inverse_mass(p.body?, p.magnet, dir))).sum() };
    let spin = |dir: V| -> f64 { sides.iter().filter_map(|p| Some(b.inverse_inertia(p.body?, dir))).sum() };
    let limit = |a: f64, most: f64| if a > most { most / a } else { 1.0 };
    let sf = limit(length(f.force) * mass(f.force), LINEAR);
    let st = limit(length(turn) * spin(turn), ANGULAR);
    let k = sf.min(st);
    let mut force = times(f.force, k);
    let mut torque = f.torque.map(|t| times(t, k));
    // Гашение: критическое с запасом.
    let damp = |k: f64, ease: f64| if ease > 0.0 { 2.0 * 0.8 * (facing * k / ease).sqrt() } else { 0.0 };
    let speed = |p: &Placed| p.body.map_or([0.0; 3], |id| b.velocity(id, p.magnet));
    let slip = add(speed(two), speed(one), -1.0);
    force = add(force, slip, damp(sf * f.fs, mass(slip)));
    let whirl = |p: &Placed| p.body.map_or([0.0; 3], |id| b.angular_velocity(id));
    let size = dot(turn, turn);
    if size > 1.0e-12 {
        let slip = times(turn, dot(add(whirl(two), whirl(one), -1.0), turn) / size);
        let d = damp(st * f.ts, spin(turn));
        torque = [add(torque[0], slip, d), add(torque[1], slip, -d)];
    }
    for (p, f, t) in [(one, force, torque[0]), (two, times(force, -1.0), torque[1])] {
        if let Some(id) = p.body {
            crate::forces::record(b, id, crate::forces::Group::Magnetic, p.magnet, times(f, TICK));
            b.push(id, times(f, TICK), p.magnet);
            b.twist(id, times(t, TICK));
        }
    }
}

// ───────────────────────── пары ─────────────────────────

/// Стоят ли разъёмы одной сетки ровно друг против друга.
fn opposed(a: (Pos, Direction), b: (Pos, Direction)) -> bool {
    step(a.0, a.1, 3) == b.0 && b.1 == opposite(a.1)
}

enum Event {
    Docked(V),
    Parted(V),
}

fn tick(host: &mut dyn ServerHost, b: &mut Bodies<'_>) {
    let mut events = Vec::new();
    {
        let mut worlds = lock(&WORLDS);
        let Some(world) = worlds.get_mut(b.dimension) else { return };
        world.tick += 1;
        let now = world.tick;
        // Переехавший блок появляется на участке не сразу, поэтому помнится дольше, чем работает.
        world.docks.retain(|_, d| d.seen + 100 >= now);
        let mut placed: Vec<Placed> = world.docks.iter().filter(|(_, d)| d.seen + 3 >= now).map(|(pos, d)| {
            let facing = normal(d.facing).map(f64::from);
            let body = b.at(*pos);
            let put = |v: V| body.and_then(|id| b.to_world(id, v)).unwrap_or(v);
            Placed {
                pos: *pos,
                body,
                turn: body.and_then(|id| b.rotation(id)).unwrap_or([0.0, 0.0, 0.0, 1.0]),
                tip: put(add(middle(*pos), facing, TIP)),
                magnet: put(add(middle(*pos), facing, MAGNET)),
                facing: body.and_then(|id| b.direction(id, facing)).unwrap_or(facing),
                dock: d.clone(),
            }
        }).collect();
        placed.sort_unstable_by_key(|p| p.pos);
        for p in &mut placed {
            p.dock.tip = p.tip;
            if p.dock.other.is_none() {
                p.dock.closest = f64::MAX;
            }
        }
        let pairs: Vec<(usize, usize)> = (0..placed.len()).flat_map(|i| (i + 1..placed.len()).map(move |j| (i, j))).filter(|&(i, j)| {
            let (one, two) = (&placed[i], &placed[j]);
            let linked = one.dock.other == Some(two.pos) && two.dock.other == Some(one.pos);
            let free = one.dock.other.is_none() && two.dock.other.is_none();
            one.dock.extended() && two.dock.extended() && (linked || free && length(add(one.magnet, two.magnet, -1.0)) < SEARCH)
        }).collect();
        for &(i, j) in &pairs {
            if placed[i].body != placed[j].body && placed[i].dock.other.is_none() {
                let far = length(add(placed[i].magnet, placed[j].magnet, -1.0));
                for k in [i, j] {
                    placed[k].dock.closest = placed[k].dock.closest.min(far);
                }
            }
        }
        for (i, j) in pairs {
            let (head, tail) = placed.split_at_mut(j);
            let (one, two) = (&mut head[i], &mut tail[0]);
            // К концу обхода кто-то из них уже мог сцепиться с третьим.
            let linked = one.dock.other == Some(two.pos) && two.dock.other == Some(one.pos);
            if !linked && (one.dock.other.is_some() || two.dock.other.is_some()) {
                continue;
            }
            pair(b, one, two, linked, &mut events);
        }
        let names: HashMap<Pos, String> = placed.iter().filter_map(|p| Some((p.pos, crate::nameplate::body_name(b.dimension, p.body?)?))).collect();
        for mut p in placed {
            p.dock.name = p.dock.other.and_then(|o| names.get(&o).cloned()).unwrap_or_default();
            world.docks.insert(p.pos, p.dock);
        }
    }
    for e in events {
        match e {
            Event::Docked(at) => {
                let _ = b.level.play_sound(host, "simulated:block.docking_connector.dock", at, SoundSource::Blocks, 1.0, 0.9 + rand() as f32 * 0.3);
                crate::sky::award(host, b.level, at.map(|v| v.floor() as i32), "a_calculated_connection", 16.0);
            }
            Event::Parted(at) => thud(host, b.level, at),
        }
    }
}

fn thud(host: &mut dyn ServerHost, level: LevelRef, at: V) {
    let _ = level.play_sound(host, "minecraft:block.netherite_block.fall", at, SoundSource::Blocks, 0.25, 0.75);
}

fn pair(b: &mut Bodies<'_>, one: &mut Placed, two: &mut Placed, linked: bool, events: &mut Vec<Event>) {
    let same = one.body == two.body;
    let gap = add(two.tip, one.tip, -1.0);
    let m = meeting([one.dock.facing, two.dock.facing], [one.turn, two.turn]);
    let fits = if same {
        opposed((one.pos, one.dock.facing), (two.pos, two.dock.facing))
    } else {
        let near = one.dock.closest.min(two.dock.closest);
        length(m.left) < STRAIGHT.to_radians() && length(gap) < CLOSE && (linked || dot(gap, gap) <= 2.0 * near * near)
    };
    let locked = one.dock.phase == Phase::Locked && two.dock.phase == Phase::Locked;
    if fits {
        for (d, other) in [(&mut one.dock, two.pos), (&mut two.dock, one.pos)] {
            d.other = Some(other);
            if d.phase != Phase::Locked {
                d.phase = Phase::Locking;
            }
        }
        if linked && !locked && one.dock.feet >= 1.0 && two.dock.feet >= 1.0 {
            (one.dock.phase, two.dock.phase) = (Phase::Locked, Phase::Locked);
            events.push(Event::Docked(times(add(one.tip, two.tip, 1.0), 0.5)));
        }
    } else if linked && !locked || linked && same {
        one.dock.release();
        two.dock.release();
        events.push(Event::Parted(times(add(one.tip, two.tip, 1.0), 0.5)));
        return;
    }
    if same {
        return;
    }
    if one.dock.other.is_none() {
        attract(b, one, two, m.left);
        return;
    }
    // Сцепка: сустав сводит тем ближе, чем дальше закрылись лапки.
    let grip = f64::from(one.dock.feet.min(two.dock.feet)).powi(2);
    let part = share(one.dock.path, grip);
    let path = one.dock.path.max(grip);
    (one.dock.path, two.dock.path) = (path, path);
    let end = |p: &Placed| add(middle(p.pos), normal(p.dock.facing).map(f64::from), TIP);
    match (one.body, two.body) {
        (Some(parent), Some(child)) => {
            b.draw_together(child, parent, end(two), end(one), m.turn, part);
        }
        (None, Some(body)) => {
            one.dock.anchor.hold(b, body, end(two), one.tip, m.turn, part);
        }
        (Some(body), None) => {
            one.dock.anchor.hold(b, body, end(one), two.tip, inverse(m.turn), part);
        }
        (None, None) => {}
    }
}

// ───────────────────────── предметы и жидкость ─────────────────────────

/// Блок-сущность второго разъёма; `locked` — только если сцепка закончена.
fn mate(host: &dyn Host, dim: &str, pos: Pos, locked: bool) -> Option<BlockEntityRef> {
    let other = {
        let worlds = lock(&WORLDS);
        let docks = &worlds.get(dim)?.docks;
        let a = docks.get(&pos)?;
        let other = a.other?;
        let b = docks.get(&other)?;
        (b.other == Some(pos) && (!locked || a.phase == Phase::Locked && b.phase == Phase::Locked)).then_some(other)?
    };
    host.block_entity(host.level(dim)?, other)
}

/// Ячейка 0 — чужая, на приём; ячейка 1 — своя, на выдачу.
struct Items {
    pos: Pos,
    be: BlockEntityRef,
}

fn stack(be: BlockEntityRef, host: &dyn Host) -> Option<ItemStack> {
    be.item_slot(host, 0).ok().flatten().filter(|s| s.count() > 0)
}

fn alike(a: &ItemStack, b: &ItemStack) -> bool {
    a.same_item(b) && a.same_components(b)
}

impl Items {
    fn cell(&self, host: &dyn ServerHost, index: usize) -> Option<BlockEntityRef> {
        if index == 0 { mate(host, host.dimension(), self.pos, false) } else { Some(self.be) }
    }
}

impl ResourceHandler<ItemResource> for Items {
    fn size(&self, _: &mut dyn ServerHost) -> usize {
        2
    }
    fn resource(&self, host: &mut dyn ServerHost, index: usize) -> Option<ItemResource> {
        stack(self.cell(&*host, index)?, &*host).map(|s| ItemResource::of(&s))
    }
    fn amount(&self, host: &mut dyn ServerHost, index: usize) -> u32 {
        self.cell(&*host, index).and_then(|be| stack(be, &*host)).map_or(0, |s| s.count())
    }
    fn capacity(&self, host: &mut dyn ServerHost, index: usize, _: &ItemResource) -> u32 {
        if self.cell(&*host, index).is_some() { 64 } else { 0 }
    }
    fn insert(&self, host: &mut dyn ServerHost, tx: &Transaction, index: usize, resource: &ItemResource, amount: u32) -> u32 {
        let Some(be) = self.cell(&*host, index).filter(|_| index == 0) else { return 0 };
        let held = stack(be, &*host);
        if held.as_ref().is_some_and(|h| !alike(h, resource.as_stack())) {
            return 0;
        }
        let has = held.map_or(0, |h| h.count());
        let most = host.max_stack_size(resource.as_stack().item()).unwrap_or(64).min(64);
        let n = amount.min(most.saturating_sub(has));
        let mut out = resource.as_stack().clone();
        if n == 0 || out.set_count(has + n).is_err() {
            return 0;
        }
        if be.set_item_slot(host, tx, 0, Some(out)) == Ok(true) { n } else { 0 }
    }
    fn extract(&self, host: &mut dyn ServerHost, tx: &Transaction, index: usize, resource: &ItemResource, amount: u32) -> u32 {
        if index != 1 {
            return 0;
        }
        let Some(held) = stack(self.be, &*host).filter(|h| alike(h, resource.as_stack())) else { return 0 };
        let n = amount.min(held.count());
        let rest = if n >= held.count() { None } else { held.shrink(n) };
        if self.be.set_item_slot(host, tx, 0, rest) == Ok(true) { n } else { 0 }
    }
}

struct Fluids {
    pos: Pos,
    be: BlockEntityRef,
}

fn fluid(be: BlockEntityRef, host: &dyn Host) -> Option<FluidStack> {
    let data = be.data(host)?;
    let Some(Tag::Compound(t)) = data.get(&FLUID.into()) else { return None };
    let (Some(Tag::String(id)), Some(Tag::Int(n))) = (t.get(&"id".into()), t.get(&"amount".into())) else { return None };
    let mut out = FluidStack::new(host.fluid_key(&id.to_string_lossy())?, u32::try_from(*n).ok().filter(|n| *n > 0)?);
    if let Some(Tag::Compound(c)) = t.get(&"components".into()) {
        out.components = Some(Box::new(Components::from(c.clone())));
    }
    Some(out)
}

fn pour(be: BlockEntityRef, host: &mut dyn ServerHost, stack: Option<&FluidStack>) -> bool {
    let mut t = Compound::default();
    if let Some(s) = stack.filter(|s| s.amount > 0) {
        let Some(id) = s.key().map(|k| k.id(&*host)) else { return false };
        t.insert("id".into(), Tag::String(id.as_str().into()));
        t.insert("amount".into(), Tag::Int(s.amount as i32));
        if let Some(c) = s.components.as_ref().map(|c| c.as_nbt()).filter(|c| !c.is_empty()) {
            t.insert("components".into(), Tag::Compound(c.clone()));
        }
    }
    // Слияние оставило бы в баке старые составные части, поэтому запись целиком.
    let Some(mut all) = be.data(&*host) else { return false };
    all.insert(FLUID.into(), Tag::Compound(t));
    be.replace_data(host, all) == Ok(true)
}

impl Fluids {
    fn cell(&self, host: &dyn ServerHost, index: usize) -> Option<BlockEntityRef> {
        if index == 0 { mate(host, host.dimension(), self.pos, true) } else { Some(self.be) }
    }
}

impl ResourceHandler<FluidResource> for Fluids {
    fn size(&self, _: &mut dyn ServerHost) -> usize {
        2
    }
    fn resource(&self, host: &mut dyn ServerHost, index: usize) -> Option<FluidResource> {
        fluid(self.cell(&*host, index)?, &*host).map(|s| FluidResource::of(&s))
    }
    fn amount(&self, host: &mut dyn ServerHost, index: usize) -> u32 {
        self.cell(&*host, index).and_then(|be| fluid(be, &*host)).map_or(0, |s| s.amount)
    }
    fn capacity(&self, host: &mut dyn ServerHost, index: usize, _: &FluidResource) -> u32 {
        if self.cell(&*host, index).is_some() { TANK } else { 0 }
    }
    fn insert(&self, host: &mut dyn ServerHost, _: &Transaction, index: usize, resource: &FluidResource, amount: u32) -> u32 {
        let Some(be) = self.cell(&*host, index).filter(|_| index == 0) else { return 0 };
        let held = fluid(be, &*host);
        if held.as_ref().is_some_and(|h| !resource.matches(h)) {
            return 0;
        }
        let has = held.map_or(0, |h| h.amount);
        let n = amount.min(TANK.saturating_sub(has));
        if n > 0 && pour(be, host, Some(&resource.to_stack(has + n))) { n } else { 0 }
    }
    fn extract(&self, host: &mut dyn ServerHost, _: &Transaction, index: usize, resource: &FluidResource, amount: u32) -> u32 {
        if index != 1 {
            return 0;
        }
        let Some(held) = fluid(self.be, &*host).filter(|h| resource.matches(h)) else { return 0 };
        let n = amount.min(held.amount);
        if n > 0 && pour(self.be, host, Some(&held.with_amount(held.amount - n))) { n } else { 0 }
    }
}

// ───────────────────────── блоки ─────────────────────────

fn faces_back(text: &str, id: &str, facing: Direction) -> bool {
    let s = State::new(text);
    s.id() == id && s.facing() == Some(opposite(facing))
}

struct Paired;

#[mod_api::horizon_part]
impl BlockPart for Paired {
    fn update_shape(&self, level: &mut dyn LevelTicksHost, e: &mut UpdateShapeEvent) -> Option<BlockState> {
        let level: &dyn LevelHost = level;
        let facing = State::new(&level.state_string(e.state)?).facing()?;
        if facing != e.direction || level.state_string(e.neighbour).is_some_and(|t| faces_back(&t, ID, facing)) {
            return None;
        }
        level.block_state_id(AIR)
    }

    fn can_survive(&self, level: &dyn LevelHost, e: &mut mod_api::CanSurviveEvent) -> Option<bool> {
        let facing = State::new(&level.state_string(e.state)?).facing()?;
        let at = step([e.pos.x, e.pos.y, e.pos.z], facing, 1);
        Some(level.block_state(at).and_then(|s| level.state_string(s)).is_some_and(|t| faces_back(&t, ID, facing) && State::new(&t).is("powered")))
    }

    /// В творческом режиме вместе с головкой пропадает и сам разъём.
    fn on_destroyed_by_player(&self, host: &mut dyn ServerHost, e: &mut mod_api::OnDestroyedByPlayerEvent<'_>) -> Option<bool> {
        let player = host.player(e.player)?;
        let level = player.entity().level(&*host)?;
        let facing = State::new(&host.block_state_string(e.state)?).facing()?;
        let at = step(e.pos, facing, 1);
        let ours = level.block_state(&*host, at).and_then(|s| host.block_state_string(s)).is_some_and(|t| State::new(&t).id() == ID);
        if ours && player.is_creative(&*host) == Some(true) {
            let air = host.block_state_id(AIR)?;
            let _ = level.set_block(host, at, air, BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS);
        }
        None
    }

    fn clone_item_stack(&self, host: &dyn Host, _: &mut CloneItemStackEvent<'_>) -> Option<ItemStack> {
        ItemStack::new(host.item_key(&Identifier::parse(ID).ok()?)?, 1)
    }
}

struct Part;

#[mod_api::horizon_part]
impl BlockPart for Part {
    fn state_for_placement(&self, level: &dyn LevelHost, e: &mut StateForPlacementEvent<'_>) -> Option<Option<BlockState>> {
        let text = level.state_string(e.state)?;
        let (yaw, pitch) = (e.context.yaw.to_radians(), e.context.pitch.to_radians());
        let side = [-yaw.sin() * pitch.cos(), -pitch.sin(), yaw.cos() * pitch.cos()];
        let axis = (0..3).max_by(|a, b| side[*a].abs().total_cmp(&side[*b].abs())).unwrap_or(1);
        let look = [[Direction::West, Direction::East], [Direction::Down, Direction::Up], [Direction::North, Direction::South]][axis][usize::from(side[axis] > 0.0)];
        let facing = if e.context.sneaking { look } else { opposite(look) };
        level.block_state_id(&State::new(&text).with("facing", crate::velocity_sensor::name(facing))).map(Some)
    }

    fn has_analog_output(&self, _: &dyn LevelHost, e: &mut mod_api::HasAnalogOutputEvent) {
        e.output = true;
    }

    fn analog_output(&self, _: &dyn LevelHost, e: &mut mod_api::AnalogOutputEvent) {
        e.output = lock(&WORLDS).get(e.dimension.key().id()).and_then(|w| w.docks.get(&[e.pos.x, e.pos.y, e.pos.z])).map_or(0, Dock::comparator);
    }
}

fn float(nbt: &Compound, key: &str) -> f32 {
    if let Some(Tag::Float(v)) = nbt.get(&key.into()) { f32::from_bits(*v) } else { 0.0 }
}

fn cell(nbt: &Compound, key: &str) -> Option<Pos> {
    if let Some(Tag::IntArray(v)) = nbt.get(&key.into()) { v.iter().copied().collect::<Vec<_>>().try_into().ok() } else { None }
}

/// Подвинуть к цели на `by`.
fn chase(now: f32, goal: bool, by: f32) -> f32 {
    if goal { (now + by).min(1.0) } else { (now - by).max(0.0) }
}

#[mod_api::horizon_part]
impl BlockEntityPart for Part {
    fn block_entity_ticks(&self, _: &dyn Host, e: &mut BlockEntityTicksEvent<'_>) {
        e.ticks = true;
    }

    fn block_entity_tick(&self, host: &mut dyn ServerHost, e: &mut BlockEntityTickEvent<'_>) {
        *e.reply = BlockEntityTickReply::Unchanged;
        let (dim, pos) = (host.dimension().to_owned(), e.pos);
        let Some(level) = host.level(&dim) else { return };
        let read = |host: &dyn ServerHost, p: Pos| level.block_state(host, p).and_then(|s| host.block_state_string(s));
        let Some(text) = read(&*host, pos) else { return };
        let state = State::new(&text);
        let Some(facing) = state.facing() else { return };
        let signal = level.best_neighbor_signal(&*host, pos).unwrap_or(0) > 0;
        let front = step(pos, facing, 1);
        let ahead = read(&*host, front).unwrap_or_default();
        let head = faces_back(&ahead, PAIRED, facing);
        let powered = signal && (head || State::new(&ahead).id().ends_with("air"));

        let mut parted = None;
        let (extension, feet, other, stale) = {
            let mut all = lock(&WORLDS);
            let w = all.entry(dim.clone()).or_default();
            let now = w.tick;
            let nbt = &e.entity.nbt;
            let d = w.docks.entry(pos).or_insert_with(|| Dock::new(facing, float(nbt, EXTENSION), float(nbt, FEET), cell(nbt, OTHER)));
            (d.facing, d.powered, d.seen) = (facing, powered, now);
            d.extension = chase(d.extension, powered, STRETCH);
            let other = d.other;
            // Второй разъём сняли, или он сцеплен не с этим. Не загружен — ещё не повод.
            let lost = other.is_some_and(|o| w.docks.get(&o).map_or_else(|| read(&*host, o).is_some_and(|t| State::new(&t).id() != ID), |b| b.other != Some(pos)));
            if !powered || lost {
                parted = w.undock(pos);
            }
            let Some(d) = w.docks.get_mut(&pos) else { return };
            d.feet = chase(d.feet, d.other.is_some(), GRIP);
            d.phase = match d.phase {
                _ if !d.extended() => Phase::Off,
                Phase::Off => Phase::Extended,
                p => p,
            };
            let out = d.comparator();
            let stale = out != d.signal;
            d.signal = out;
            (d.extension, d.feet, d.other, stale)
        };

        let long = extension >= 1.0;
        if state.is("powered") != signal || state.is("extended") != long {
            let flag = |v: bool| if v { "true" } else { "false" };
            let next = state.with("powered", flag(signal));
            let next = State::new(&next).with("extended", flag(long));
            if let Some(id) = host.block_state_id(&next) {
                let _ = level.set_block(host, pos, id, BlockUpdateFlags::CLIENTS);
            }
        }
        let head_at = |host: &mut dyn ServerHost, text: &str| {
            if let Some(id) = host.block_state_id(text) {
                let _ = level.set_block(host, front, id, BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS);
            }
        };
        if long && powered && !head {
            head_at(host, &format!("{PAIRED}[facing={}]", crate::velocity_sensor::name(opposite(facing))));
        } else if !powered && head {
            head_at(host, AIR);
        }
        if let Some(at) = parted {
            thud(host, level, at);
        }
        if stale && let Some(s) = level.block_state(&*host, pos) {
            let _ = level.update_neighbors(host, pos, s, NeighbourUpdate::OutputSignal);
        }

        let nbt = &mut e.entity.nbt;
        let mut sync = false;
        let now = [
            (EXTENSION, Some(Tag::Float(extension.to_bits())), false),
            (FEET, Some(Tag::Float(feet.to_bits())), false),
            (TARGET, Some(Tag::Byte(i8::from(powered))), true),
            (OTHER, other.map(|o| Tag::IntArray(o.to_vec().into())), true),
        ];
        for (key, value, shown) in now {
            if nbt.get(&key.into()) == value.as_ref() {
                continue;
            }
            match value {
                Some(v) => drop(nbt.insert(key.into(), v)),
                None => drop(nbt.remove(&key.into())),
            }
            *e.reply = BlockEntityTickReply::Changed;
            sync |= shown;
        }
        if sync {
            host.block_entity_sync(pos);
        }
    }

    fn block_entity_update_tag(&self, e: &mut BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        let mut out = Compound::default();
        out.insert(OTHER.into(), materials::sent(&e.entity.nbt, OTHER));
        for key in [EXTENSION, FEET, TARGET] {
            if let Some(v) = e.entity.nbt.get(&key.into()) {
                out.insert(key.into(), v.clone());
            }
        }
        Some(out)
    }

    fn block_entity_client_ticks(&self, _: &dyn ClientHost, e: &mut BlockEntityClientTicksEvent<'_>) {
        e.ticks = true;
    }

    fn block_entity_client_tick(&self, host: &mut dyn ClientHost, e: &mut BlockEntityClientTickEvent<'_>) {
        let nbt = &e.entity.nbt;
        let goal = matches!(nbt.get(&TARGET.into()), Some(Tag::Byte(v)) if *v != 0);
        let held = cell(nbt, OTHER).is_some();
        let turned_to = {
            let mut shown = lock(&SHOWN);
            if shown.len() > 4096 {
                shown.clear();
            }
            let s = shown.entry(e.pos).or_insert_with(|| Shown { extension: [float(nbt, EXTENSION); 2], feet: [float(nbt, FEET); 2], goal, held });
            let turned_to = (s.goal != goal).then_some(goal);
            (s.goal, s.held) = (goal, held);
            s.extension = [s.extension[1], chase(s.extension[1], goal, STRETCH)];
            s.feet = [s.feet[1], chase(s.feet[1], held, GRIP)];
            turned_to
        };
        if let Some(out) = turned_to {
            let id = if out { "simulated:block.docking_connector.extend" } else { "simulated:block.docking_connector.retract" };
            let _ = host.play_local_sound(&SoundPlay::at(id, SoundSource::Blocks, bodies::shown(middle(e.pos))).with_volume(0.75), 0);
        }
    }

    fn block_entity_render_bounding_box(&self, _: &dyn ClientHost, e: &mut BlockEntityRenderBoundingBoxEvent<'_>) {
        *e.bounds = [-2.0, -2.0, -2.0, 3.0, 3.0, 3.0];
    }

    fn block_entity_submit(&self, host: &dyn ClientHost, e: &mut BlockEntitySubmitEvent<'_>) {
        let Some(facing) = host.block_state_string(e.state).and_then(|t| State::new(&t).facing()) else { return };
        let d = &mut *e.draw;
        let partial = d.partial();
        let (out, grip) = lock(&SHOWN).get(&e.pos).map_or((float(&e.entity.nbt, EXTENSION), 0.0), |s| {
            let mix = |v: [f32; 2]| v[0] + (v[1] - v[0]) * partial;
            let feet = mix(s.feet);
            (mix(s.extension), if s.held { feet * feet } else { feet })
        });
        d.still();
        d.push();
        // Модель смотрит вверх; поворот — как у `rotateToFace`.
        let (tilt, round) = match facing {
            Direction::Up => (0.0, 0.0),
            Direction::Down => (180.0, 0.0),
            Direction::South => (90.0, 0.0),
            Direction::East => (90.0, 90.0),
            Direction::North => (90.0, 180.0),
            Direction::West => (90.0, 270.0),
        };
        d.rotate_about([0.0, 1.0, 0.0], round, [0.5; 3]);
        d.rotate_about([1.0, 0.0, 0.0], tilt, [0.5; 3]);
        let g = Gear::at(out * out * (3.0 - 2.0 * out), grip * 90.0);
        for (part, up) in [("main_piston_1", g.out * 0.5), ("main_piston_2", g.out)] {
            d.push();
            d.translate([0.0, up, 0.0]);
            draw::model(d, &model(part));
            d.pop();
        }
        for i in 0..4 {
            d.push();
            d.translate([0.5, 0.0, 0.5]);
            d.rotate_about([0.0, 1.0, 0.0], 90.0 * i as f32, [0.0; 3]);
            for (part, at, turn) in [("side_piston_1", g.bottom, g.tilt), ("side_piston_2", g.top, g.tilt), ("foot", g.foot, g.turn)] {
                d.push();
                d.translate([0.0, at[1], at[0]]);
                d.rotate_about([1.0, 0.0, 0.0], turn, [0.0; 3]);
                draw::model(d, &model(part));
                d.pop();
            }
            d.pop();
        }
        d.pop();
    }
}

// ───────────────────────── вид ─────────────────────────

const PARTS: [&str; 5] = ["main_piston_1", "main_piston_2", "side_piston_1", "side_piston_2", "foot"];

fn model(part: &str) -> String {
    format!("simulated:block/docking_connector/{part}")
}

struct Shown {
    extension: [f32; 2],
    feet: [f32; 2],
    goal: bool,
    held: bool,
}

static SHOWN: LazyLock<Mutex<HashMap<Pos, Shown>>> = LazyLock::new(Default::default);

/// Одна из четырёх лапок со своим поршнем: точки в плоскости (от оси, вверх).
struct Gear {
    out: f32,
    foot: [f32; 2],
    top: [f32; 2],
    bottom: [f32; 2],
    /// Наклон поршня и лапки, градусы вокруг X.
    tilt: f32,
    turn: f32,
}

impl Gear {
    fn at(out: f32, turn: f32) -> Gear {
        let (s, c) = turn.to_radians().sin_cos();
        let foot = [-7.5 / 16.0, 15.5 / 16.0 + out];
        let v = [1.5 / 16.0, -2.5 / 16.0];
        let top = [foot[0] + v[0] * c + v[1] * s, foot[1] + v[1] * c - v[0] * s];
        let bottom = [-6.0 / 16.0, 2.0 / 16.0 + out / 2.0];
        let tilt = (top[0] - bottom[0]).atan2(top[1] - bottom[1]).to_degrees();
        Gear { out, foot, top, bottom, tilt, turn }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mod_api::serde_json::{Value, from_str, json};

    const SIDES: [Direction; 6] = [Direction::Down, Direction::Up, Direction::North, Direction::South, Direction::West, Direction::East];
    const STILL: Q = [0.0, 0.0, 0.0, 1.0];

    fn near(a: V, b: V) -> bool {
        length(add(a, b, -1.0)) < 1.0e-9
    }

    fn dock(facing: Direction, extension: f32, other: Option<Pos>) -> Dock {
        Dock { powered: true, ..Dock::new(facing, extension, 0.0, other) }
    }

    #[test]
    fn upright_points_where_the_block_looks() {
        for d in SIDES {
            assert!(near(turned(upright(d), [0.0, 1.0, 0.0]), normal(d).map(f64::from)), "{d:?}");
        }
    }

    #[test]
    fn docked_connectors_face_each_other_whatever_the_grids() {
        let tilt = from_arc([0.1, -0.15, 0.05]);
        for a in SIDES {
            for b in SIDES {
                for k in 0..4 {
                    // Второй стоит почти встречно, с поворотом около k·90° вокруг оси.
                    let one = from_arc([0.4, 1.2, -0.3]);
                    let axis = normal(a).map(f64::from);
                    let spin = from_arc(times(axis, std::f64::consts::FRAC_PI_2 * f64::from(k)));
                    let exact = product(spin, product(product(upright(a), from_arc([std::f64::consts::PI, 0.0, 0.0])), inverse(upright(b))));
                    let two = product(product(one, exact), tilt);
                    let m = meeting([a, b], [one, two]);
                    let met = turned(m.turn, normal(b).map(f64::from));
                    assert!(near(met, times(axis, -1.0)), "{a:?} {b:?} {k}: {met:?}");
                    assert!(length(arc(product(m.turn, inverse(exact)))) < 1.0e-9);
                    // Доворот приводит второго ровно туда.
                    let done = product(from_arc(m.left), two);
                    assert!(length(arc(product(inverse(product(one, m.turn)), done))) < 1.0e-9);
                    assert!((length(m.left) - length(arc(tilt))).abs() < 1.0e-9);
                }
            }
        }
    }

    #[test]
    fn magnets_pull_and_straighten() {
        // Первый неподвижен и смотрит вверх, второй висит над ним косо и сбоку, смотрит вниз.
        let k = STRENGTH.sqrt();
        let (mut at, mut speed): (V, V) = ([0.6, 2.5, -0.4], [0.0; 3]);
        let (mut turn, mut whirl): (Q, V) = (product(from_arc([0.3, 0.5, 0.2]), from_arc([std::f64::consts::PI, 0.0, 0.0])), [0.0; 3]);
        for _ in 0..200 {
            let m = [[0.0, k, 0.0], times(turned(turn, [0.0, 1.0, 0.0]), k)];
            let left = meeting([Direction::Up, Direction::Up], [STILL, turn]).left;
            let f = field(times(at, -1.0), m, times(left, -1.0), 1.0);
            // Масса и инерция — единица, пределы и гашение — как в `attract`.
            let facing = -dot(m[0], m[1]);
            assert!(facing > 0.0);
            let limit = |a: f64, most: f64| if a > most { most / a } else { 1.0 };
            let spin = add(f.torque[0], f.torque[1], -1.0);
            let (sf, st) = (limit(length(f.force), LINEAR), limit(length(spin), ANGULAR));
            let k = sf.min(st);
            let force = add(times(f.force, -k), speed, -1.6 * (facing * sf * f.fs).sqrt());
            let own = times(spin, dot(whirl, spin) / dot(spin, spin).max(1.0e-12));
            let torque = add(times(f.torque[1], k), own, -1.6 * (facing * st * f.ts).sqrt());
            // Решатель делит тик на части; здесь это нужно, чтобы не раскачать явный шаг.
            let small = TICK / 8.0;
            speed = add(speed, force, small);
            whirl = add(whirl, torque, small);
            at = add(at, speed, small);
            turn = product(from_arc(times(whirl, small)), turn);
        }
        let left = meeting([Direction::Up, Direction::Up], [STILL, turn]).left;
        assert!(length(at) < 0.4, "{at:?}");
        assert!(length(left).to_degrees() < STRAIGHT, "{left:?}");
    }

    #[test]
    fn the_joint_arrives_with_the_last_step() {
        let mut path = 0.0;
        let mut rest = 1.0;
        let mut feet = 0.0f32;
        while feet < 1.0 {
            feet = chase(feet, true, GRIP);
            let next = f64::from(feet).powi(2);
            rest *= 1.0 - share(path, next);
            path = next;
            assert!((rest - (1.0 - next)).abs() < 1.0e-6, "{feet} {rest}");
        }
        assert_eq!(share(1.0, 1.0), 1.0);
        assert_eq!(share(0.5, 0.2), 0.0);
    }

    #[test]
    fn comparator_tells_the_distance() {
        let mut d = dock(Direction::Up, 1.0, None);
        assert_eq!(d.comparator(), 0);
        for (far, out) in [(0.0, 14), (1.0, 11), (2.0, 7), (3.99, 1), (8.0, 0)] {
            d.closest = far;
            assert_eq!(d.comparator(), out, "{far}");
        }
        d.other = Some([0; 3]);
        assert_eq!(d.comparator(), 15);
        d.extension = 0.9;
        assert_eq!(d.comparator(), 0);
    }

    #[test]
    fn letting_go_frees_both() {
        let mut w = World::default();
        let (a, b) = ([0, 0, 0], [0, 3, 0]);
        w.docks.insert(a, Dock { tip: [0.0, 1.0, 0.0], ..dock(Direction::Up, 1.0, Some(b)) });
        w.docks.insert(b, Dock { tip: [0.0, 2.0, 0.0], ..dock(Direction::Down, 1.0, Some(a)) });
        // Переезд меняет и клетки, и ссылки.
        moved(&mut w, &HashMap::from([(b, [9, 9, 9])]));
        assert_eq!(w.docks[&a].other, Some([9, 9, 9]));
        assert_eq!(w.docks[&[9, 9, 9]].other, Some(a));
        assert_eq!(w.undock(a), Some([0.0, 1.5, 0.0]));
        assert!(w.docks.values().all(|d| d.other.is_none() && d.phase == Phase::Extended));
        assert_eq!(w.undock(a), None);
    }

    #[test]
    fn neighbours_in_one_grid_meet_across_two_cells() {
        assert!(opposed(([0, 0, 0], Direction::East), ([3, 0, 0], Direction::West)));
        assert!(!opposed(([0, 0, 0], Direction::East), ([3, 0, 0], Direction::East)));
        assert!(!opposed(([0, 0, 0], Direction::East), ([2, 0, 0], Direction::West)));
    }

    #[test]
    fn legs_close_over_the_joint() {
        let open = Gear::at(0.0, 0.0);
        assert!((open.top[0] - (-6.0 / 16.0)).abs() < 1.0e-6 && open.tilt.abs() < 1.0e-4);
        let shut = Gear::at(1.0, 90.0);
        assert!((shut.foot[1] - 31.5 / 16.0).abs() < 1.0e-6);
        assert!(shut.top[1] > open.top[1] + 0.9 && shut.tilt < 0.0, "{} {:?}", shut.tilt, shut.top);
    }

    #[test]
    fn data_matches_the_code() {
        let block = include_str!("../data/physblock_aeronautics/horizon/block/docking_connector.json");
        let v: Value = from_str(block).unwrap();
        for p in ["facing", "powered", "extended"] {
            assert!(v["state_properties"][p].is_object(), "{p}");
        }
        let shapes = v["shapes"]["values"].as_object().unwrap();
        assert_eq!(shapes.len(), 12);
        assert_eq!(shapes["east,true"], json!([[0.0, 0.0, 0.0, 2.0, 1.0, 1.0]]));
        assert_eq!(shapes["down,true"], json!([[0.0, -1.0, 0.0, 1.0, 1.0, 1.0]]));
        let head: Value = from_str(include_str!("../data/physblock_aeronautics/horizon/block/paired_docking_connector.json")).unwrap();
        assert_eq!(head["shapes"]["values"]["west"], json!([[-1.0, 0.0, 0.0, 1.0, 1.0, 1.0]]));
        let recipe = include_str!("../data/physblock_aeronautics/recipe/mechanical_crafting/docking_connector.json");
        assert!(recipe.contains(ID) && !recipe.contains("\"simulated:"));
        assert!(include_str!("../data/physblock_aeronautics/advancement/a_calculated_connection.json").contains(ID));
    }
}
