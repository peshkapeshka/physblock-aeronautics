//! Буровая голова: медленно крутит постройку с камнерезными колёсами, грызёт всё, до чего они
//! достают, и складывает добычу в хранилища постройки. Поведение — как у
//! `BoreheadBearingBlock(Entity)`, `BoreheadBearingContraption` и `BoreheadAttachedStorage`
//! Create Offroad (MIT), `THIRD_PARTY_NOTICES.md`. Сборку и шарнир ведёт physblock
//! (`api::bearings`), трещины — `dig`.

use crate::dig::{self, Dig, Grade, Rock, Step, V};
use crate::gas_fx::rand;
use crate::rockcutting_wheel as wheel;
use crate::slowdown::{self, Slowdown};
use mod_api::{
    BlockEntityClientTickEvent, BlockEntityClientTicksEvent, BlockEntityPart, BlockEntitySubmitEvent, BlockEntityTickEvent, BlockEntityTickReply, BlockEntityTicksEvent, BlockEntityUpdateTagEvent, BlockPart, BlockState,
    BlockUpdateFlags, Capability, ClientHost, Compound, Direction, Host, HostBlockStates, ITEMS, InteractionResult, ItemResource, ItemStack, LevelRef, ParticleKey, ParticleOptions, Registrar, ResourceHandler, ServerHost, SoundSource,
    StateCollision, Tag, Transaction,
};
use physblock::api::bearings::{self, Turning};
use physblock::api::bodies::{self, Bodies};
use physblock::api::kinetics::{self, KineticBlock, Shape};
use physblock::api::{Axis, State, draw, goggles, storage, wrench};
use std::collections::{BTreeMap, HashMap};
use std::sync::{LazyLock, Mutex, MutexGuard, OnceLock};

pub const ID: &str = "physblock_aeronautics:borehead_bearing";
const TOP: &str = "create:block/bearing/top";
const VAULT: &str = "create:item_vault";
/// Блоки, которые голова берёт быстрее.
const GOOD: &str = "physblock_aeronautics:borehead_effective";
const BEST: &str = "physblock_aeronautics:borehead_super_effective";
const ORES: &str = "c:ores";
/// Нагрузка на 1 об/мин от каждого колеса.
const IMPACT: f64 = 8.0;
/// `boreheadBearingRotationDivisor`: во столько раз голова медленнее вала.
const DIVISOR: f64 = 4.0;
/// Градусов за тик на 1 об/мин.
const STEP: f64 = 0.3;
/// Медленнее этого вал не грызёт.
const SLOW: f64 = 0.1;
/// `boreheadBearingStallRecoveryTicks`: столько голова приходит в себя, когда место появилось.
const RECOVERY: i32 = 10;
/// Сколько ждать постройку после загрузки мира.
const GRACE: u64 = 200;
/// Больше крупиц за тик не шлём.
const DUST: usize = 32;

const SPEED: &str = "RotationSpeed";
const BUILT: &str = "ContraptionInitialized";
const SLOWING: &str = "DisassemblySlowdown";
const STALLED: &str = "Stalled";
const REST: &str = "StalledRecoveryTimer";
const WHEELS: &str = "PbWheels";
const FAULT: &str = "PbFault";

type Pos = [i32; 3];

/// Почему голова не собралась.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Fault {
    #[default]
    None,
    Wheels,
    Storage,
}

impl Fault {
    fn key(self) -> Option<&'static str> {
        match self {
            Fault::None => None,
            Fault::Wheels => Some("offroad.exceptions.borehead_bearing.insuffecient_rockcutting_wheels"),
            Fault::Storage => Some("offroad.exceptions.borehead_bearing.insuffecient_inventory_blocks"),
        }
    }

    fn of(code: i32) -> Fault {
        [Fault::None, Fault::Wheels, Fault::Storage].get(code as usize).copied().unwrap_or_default()
    }
}

/// То, что переживает перезагрузку и видно клиенту.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Saved {
    built: bool,
    /// Градусов за тик вокруг положительного конца оси.
    spin: f64,
    slowing: bool,
    stalled: bool,
    rest: i32,
    wheels: i32,
    fault: Fault,
}

/// Собранная голова.
struct Machine {
    facing: Pos,
    /// Места колёс и хранилищ относительно первой клетки перед подшипником.
    wheels: Vec<Pos>,
    stores: Vec<Pos>,
    fault: Fault,
    spin: f64,
    shaft: f64,
    slow: Option<Slowdown>,
    /// Остановку попросил игрок, а не сохранение.
    asked: bool,
    stalled: bool,
    rest: i32,
    seen: u64,
    /// Номер постройки и клетка участка, куда легла первая клетка перед подшипником.
    body: Option<(u64, Pos)>,
    /// Сколько клеток колёса трогали в прошлом тике.
    touched: usize,
    /// Сколько предметов было в хранилищах, пока голова стоит полная.
    full: Option<u64>,
}

impl Machine {
    fn stuck(&self) -> bool {
        self.stalled || self.rest > 0
    }

    fn active(&self) -> bool {
        self.fault == Fault::None && self.shaft != 0.0 && self.slow.is_none() && !self.stuck()
    }
}

struct Bearing {
    since: u64,
    alive: u64,
    saved: Saved,
    machine: Option<Machine>,
}

struct Cutting {
    body: u64,
    point: V,
    tick: u64,
}

#[derive(Default)]
struct World {
    tick: u64,
    bearings: BTreeMap<Pos, Bearing>,
    /// Колёса построек, которые отозвались в последние тики.
    cutting: HashMap<Pos, Cutting>,
    /// Колесо на участке → подшипник и место на голове.
    held: HashMap<Pos, (Pos, Pos)>,
    dig: Dig,
}

/// Голова на экране.
#[derive(Clone, Copy)]
pub struct Shown {
    pub axis: Axis,
    pub spin: f64,
    pub cutting: bool,
    age: u32,
}

static WORLDS: LazyLock<Mutex<HashMap<String, World>>> = LazyLock::new(Default::default);
static SHOWN: LazyLock<Mutex<HashMap<Pos, Shown>>> = LazyLock::new(Default::default);
/// Крошка блока, пепел и искры.
static MOTES: OnceLock<[ParticleKey; 3]> = OnceLock::new();

pub fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn normal(side: Direction) -> Pos {
    match side {
        Direction::Down => [0, -1, 0],
        Direction::Up => [0, 1, 0],
        Direction::North => [0, 0, -1],
        Direction::South => [0, 0, 1],
        Direction::West => [-1, 0, 0],
        Direction::East => [1, 0, 0],
    }
}

fn add(a: Pos, b: Pos) -> Pos {
    std::array::from_fn(|i| a[i] + b[i])
}

fn middle(p: Pos) -> V {
    p.map(|v| f64::from(v) + 0.5)
}

fn wrap(a: f64) -> f64 {
    (a + 180.0).rem_euclid(360.0) - 180.0
}

pub fn register(r: &mut dyn Registrar) {
    let _ = MOTES.set(["minecraft:block", "minecraft:ash", "minecraft:crit"].map(|id| r.particle_key(id)));
    let kind = KineticBlock::new(ID)
        .shape(|s| {
            // Вал с отрицательной стороны крутится навстречу (`handleAxisModification`).
            let axis = kinetics::cross_axis(s);
            let back = match axis {
                Axis::X => Direction::West,
                Axis::Y => Direction::Down,
                Axis::Z => Direction::North,
            };
            Shape::through(axis).ratio(back, -1.0)
        })
        .stress_impact(IMPACT)
        .register(r);
    let _ = r.block_entity_part(&kind, Part);
    bearings::register(ID, 0, rotate);
    bearings::idle_actors(ID);
    goggles::hover(ID, tooltip);
    wrench::on_use(ID, wrenched);
    draw::load_model(TOP);
    let key = r.block_key(ID);
    r.block_capability(&ITEMS, &key, |host, side, _, _| {
        let stores = stores(side.level.dimension_id(), side.pos);
        let parts: Vec<_> = stores.into_iter().filter_map(|p| side.level.capability(host, &ITEMS, p, None)).collect();
        (!parts.is_empty()).then(|| Box::new(Outlet(parts)) as Box<dyn ResourceHandler<ItemResource>>)
    });
    bodies::on_tick(tick);
}

pub fn unload(dim: &str) {
    lock(&WORLDS).remove(dim);
}

pub fn client_tick() {
    lock(&SHOWN).retain(|_, s| {
        s.age += 1;
        s.age < 5
    });
}

/// Клиент: голова на подшипнике `pos`.
pub fn shown(pos: Pos) -> Option<Shown> {
    lock(&SHOWN).get(&pos).copied()
}

/// Колесо постройки `body` стоит на участке в клетке `pos` и грызёт вокруг `point`.
pub fn cutting(dim: &str, body: u64, pos: Pos, point: V) {
    if let Some(w) = lock(&WORLDS).get_mut(dim) {
        let tick = w.tick;
        w.cutting.insert(pos, Cutting { body, point, tick });
    }
}

/// Какая голова держит колесо и где оно на ней.
pub fn holder(dim: &str, pos: Pos) -> Option<(Pos, Pos)> {
    lock(&WORLDS).get(dim)?.held.get(&pos).copied()
}

// ───────────────────────── вращение ─────────────────────────

/// `updateSpeed`: тяжёлая голова разгоняется долго, а останавливается быстрее.
fn accelerate(spin: f64, shaft: f64, wheels: usize, stuck: bool) -> f64 {
    if spin.abs() <= 0.05 && shaft == 0.0 {
        return 0.0;
    }
    let mut mass = wheels.max(10) as f64;
    let mut target = shaft * STEP / DIVISOR;
    if stuck {
        target /= 4.0;
    } else if shaft != 0.0 {
        mass *= 5.0;
    }
    spin + (target - spin) / mass
}

/// Хранилище, которое едет на постройке. У составного хранилища Create хватит одной клетки:
/// любая открывает его целиком.
fn holds_items(state: &State<'_>) -> bool {
    let id = state.id();
    if id == VAULT {
        return matches!(state.get("col"), None | Some("0")) && matches!(state.get("row"), None | Some("0")) && matches!(state.get("part"), None | Some("single" | "start"));
    }
    matches!(id, "minecraft:chest" | "minecraft:trapped_chest" | "minecraft:barrel" | "create:depot" | "create:creative_crate") || id.ends_with("shulker_box") || id.starts_with("create:") && id.ends_with("_toolbox")
}

fn build(t: &Turning<'_>, facing: Pos, saved: &Saved) -> Machine {
    let cells = t.cells();
    let of = |test: &dyn Fn(&State<'_>) -> bool| {
        let mut all: Vec<Pos> = cells.iter().filter(|c| test(&State::new(&c.state))).map(|c| c.offset).collect();
        all.sort_unstable_by_key(|p| (p[1], p[0], p[2]));
        all
    };
    let (wheels, stores) = (of(&|s| s.id() == wheel::ID), of(&holds_items));
    let fault = if wheels.is_empty() {
        Fault::Wheels
    } else if stores.is_empty() {
        Fault::Storage
    } else {
        Fault::None
    };
    let mut m = Machine {
        facing,
        wheels,
        stores,
        fault,
        spin: 0.0,
        shaft: t.shaft,
        slow: None,
        asked: false,
        stalled: false,
        rest: 0,
        seen: 0,
        body: None,
        touched: 0,
        full: None,
    };
    if saved.built {
        (m.spin, m.stalled, m.rest) = (saved.spin, saved.stalled, saved.rest);
        if saved.slowing {
            m.slow = Some(stopping(&m, t.angle));
        }
    }
    m
}

/// Голова встаёт только в исходное положение: постройку на хранилищах и колёсах не повернуть.
fn stopping(m: &Machine, angle: f64) -> Slowdown {
    let time = 1.0 + slowdown::TIME_SCALE * (m.wheels.len().max(12) as f64).powi(2);
    Slowdown::new(time, angle, m.spin, 360.0)
}

/// Тик собранной головы, до физики.
fn rotate(t: &mut Turning<'_>) {
    let Some(facing) = t.state.facing().map(normal) else { return };
    let mut worlds = lock(&WORLDS);
    let Some(world) = worlds.get_mut(t.dimension) else { return };
    let now = world.tick;
    // Блок-сущность ещё не отозвалась: неизвестно, новая это постройка или из сохранения.
    let Some(b) = world.bearings.get_mut(&t.pos) else { return };
    // Разобрали и тут же собрали снова.
    if b.machine.as_ref().is_some_and(|m| m.asked && !t.stop) {
        (b.machine, b.saved) = (None, Saved::default());
    }
    let m = b.machine.get_or_insert_with(|| build(t, facing, &b.saved));
    (m.seen, m.shaft) = (now, t.shaft);
    b.saved.fault = m.fault;
    if m.fault != Fault::None {
        t.release = true;
        return;
    }
    if t.stop && m.slow.is_none() {
        m.slow = Some(stopping(m, t.angle));
    }
    m.asked |= t.stop;
    if let Some(slow) = &mut m.slow {
        t.release = slow.step();
        m.spin = wrap(slow.angle() - t.angle);
    } else {
        m.spin = accelerate(m.spin, t.shaft, m.wheels.len(), m.stuck());
    }
    t.turn = m.spin;
}

// ───────────────────────── бурение ─────────────────────────

/// Клетка участка, в которой постройка `body` держит то, что стоит перед подшипником.
fn base(b: &Bodies<'_>, front: V, body: u64) -> Option<Pos> {
    let p = b.to_plot(body, front)?;
    let cell = p.map(|v| v.floor() as i32);
    let off = (0..3).map(|i| (p[i] - f64::from(cell[i]) - 0.5).powi(2)).sum::<f64>();
    (off < 0.09).then_some(cell)
}

fn tick(host: &mut dyn ServerHost, b: &mut Bodies<'_>) {
    // Добыча и поломка блоков зовут чужой код: держать замок нельзя.
    let Some(mut world) = lock(&WORLDS).get_mut(b.dimension).map(std::mem::take) else { return };
    world.work(host, b);
    lock(&WORLDS).insert(b.dimension.to_owned(), world);
}

impl World {
    fn work(&mut self, host: &mut dyn ServerHost, b: &mut Bodies<'_>) {
        self.tick += 1;
        let now = self.tick;
        self.bearings.retain(|_, m| m.alive + 20 >= now);
        self.cutting.retain(|_, c| c.tick + 3 >= now);
        self.held.clear();
        let level = b.level;
        let mut cells = Vec::new();
        for (pos, bearing) in &mut self.bearings {
            let Some(m) = bearing.machine.as_mut().filter(|m| m.fault == Fault::None && m.seen + 1 >= now) else { continue };
            if m.body.is_none() {
                m.body = find(b, &self.cutting, *pos, m);
            }
            let Some((_, base)) = m.body else { continue };
            for w in &m.wheels {
                self.held.insert(add(base, *w), (*pos, *w));
            }
            m.rest = (m.rest - 1).max(0);
            if m.stalled {
                let total = count(host, level, base, &m.stores);
                if m.full.is_some_and(|f| total < f) {
                    // Что-то забрали: место появилось.
                    (m.stalled, m.rest, m.full) = (false, RECOVERY, None);
                } else {
                    m.full = Some(total);
                }
            }
            m.touched = 0;
            if m.active() && m.shaft.abs() > SLOW {
                let wheels: Vec<V> = m.wheels.iter().filter_map(|w| self.cutting.get(&add(base, *w))).map(|c| c.point).collect();
                cells.push((*pos, dig::reached(&wheels)));
            }
        }
        let mut kinds: HashMap<BlockState, Option<Rock>> = HashMap::new();
        let mut rock = |host: &dyn ServerHost, at: Pos| {
            let state = level.block_state(host, at)?;
            *kinds.entry(state).or_insert_with(|| rock_of(host, state))
        };
        for (pos, cells) in cells {
            let mut touched = 0;
            for at in cells.into_iter().filter(|at| rock(&*host, *at).is_some()) {
                touched += 1;
                self.dig.touch(at, pos);
            }
            if let Some(m) = self.bearings.get_mut(&pos).and_then(|b| b.machine.as_mut()) {
                m.touched = touched;
            }
        }
        if self.dig.is_empty() {
            return;
        }
        let bearings = &self.bearings;
        let steps = self.dig.tick(
            |at| rock(&*host, at),
            |head, grade| {
                let m = bearings.get(&head)?.machine.as_ref().filter(|m| m.active() && m.seen + 1 >= now)?;
                Some(dig::strength(m.spin, m.shaft, m.touched, grade))
            },
        );
        for step in steps {
            match step {
                Step::Crack { id, at, stage } => {
                    let _ = level.set_break_progress(host, id, at, stage);
                }
                Step::Break { id, at, mut heads } => {
                    let _ = level.set_break_progress(host, id, at, -1);
                    let drops = level.destroy_block(host, at, true, None, true).ok().flatten().unwrap_or_default();
                    // Общий блок достаётся случайной из голов.
                    let first = (rand() * heads.len() as f64) as usize % heads.len().max(1);
                    heads.rotate_left(first);
                    for stack in drops {
                        if let Some(rest) = self.keep(host, level, &heads, stack) {
                            let _ = level.pop_resource(host, at, rest);
                        }
                    }
                }
            }
        }
        self.dust(host, level);
    }

    /// Положить добычу в хранилища голов. Не влезло ничего — голова встаёт.
    fn keep(&mut self, host: &mut dyn ServerHost, level: LevelRef, heads: &[Pos], stack: ItemStack) -> Option<ItemStack> {
        let mut rest = Some(stack);
        for head in heads {
            let Some(m) = self.bearings.get_mut(head).and_then(|b| b.machine.as_mut()) else { continue };
            let Some((_, base)) = m.body else { continue };
            let before = rest.as_ref()?.count();
            for s in &m.stores {
                rest = storage::insert(host, level, add(base, *s), None, rest?);
                rest.as_ref()?;
            }
            if rest.as_ref()?.count() == before {
                (m.stalled, m.full) = (true, None);
            }
        }
        rest
    }

    /// Крошка сыплется вниз, над верхними блоками — искры, и изредка слышен удар.
    fn dust(&self, host: &mut dyn ServerHost, level: LevelRef) {
        let Some([crumb, ash, crit]) = MOTES.get() else { return };
        let cells: Vec<Pos> = self.dig.cells().collect();
        let mut sent = 0;
        for at in &cells {
            let luck = rand();
            if luck >= 0.2 || sent >= DUST {
                continue;
            }
            let Some(state) = level.block_state(&*host, *at) else { continue };
            let air = |host: &dyn ServerHost, d: i32| level.block_state(host, [at[0], at[1] + d, at[2]]).and_then(|s| host.block_state_string(s)).is_some_and(|s| State::new(&s).id().ends_with("air"));
            let spot = |y: f64| [f64::from(at[0]) + rand(), f64::from(at[1]) + y, f64::from(at[2]) + rand()];
            let down = [0.0, -1.0, 0.0];
            if air(&*host, -1) {
                let _ = level.send_particles(host, &ParticleOptions::simple(*crumb), Some(state), spot(0.0), down, 1.0, 0);
                if luck < 0.04 {
                    let _ = level.send_particles(host, &ParticleOptions::simple(*ash), None, spot(0.0), down, 1.0, 0);
                }
                sent += 1;
            } else if luck < 0.05 && air(&*host, 1) {
                let _ = level.send_particles(host, &ParticleOptions::simple(*crit), None, spot(1.2), [0.0; 3], 0.0, 1);
                sent += 1;
            }
        }
        // У каждого блока шанс 0.4 на число блоков.
        if !cells.is_empty() && rand() < 0.4 {
            let at = cells[(rand() * cells.len() as f64) as usize % cells.len()];
            if let Some(sound) = level.block_state(&*host, at).and_then(|s| host.block_states().sound(s)) {
                level.play_sound(host, &sound.hit, middle(at), SoundSource::Blocks, 0.4, 0.1);
            }
        }
    }
}

/// Постройка этого подшипника: та, чья клетка сейчас перед ним и чьи колёса на своих местах.
fn find(b: &Bodies<'_>, cutting: &HashMap<Pos, Cutting>, pos: Pos, m: &Machine) -> Option<(u64, Pos)> {
    let front = middle(add(pos, m.facing));
    let front = b.at(pos).and_then(|id| b.to_world(id, front)).unwrap_or(front);
    let mut bodies: Vec<u64> = cutting.values().map(|c| c.body).collect();
    bodies.sort_unstable();
    bodies.dedup();
    bodies.into_iter().find_map(|body| {
        let base = base(b, front, body)?;
        let ours = |cell: &Pos| m.wheels.iter().any(|w| add(base, *w) == *cell);
        cutting.iter().filter(|(_, c)| c.body == body).all(|(cell, _)| ours(cell)).then_some((body, base))
    })
}

/// Что за порода; None — воздух, жидкость, неломаемое или без столкновений.
fn rock_of(host: &dyn ServerHost, state: BlockState) -> Option<Rock> {
    let all = host.block_states();
    let hardness = f64::from(all.destroy_speed(state)?);
    let tagged = |tag: &str| host.block_in_tag(state.block(), tag) == Some(true);
    let hollow = matches!(all.collision(state)?, StateCollision::Fixed(v) | StateCollision::Contextual(v) if v.is_empty());
    if hardness < 0.0 || hollow || tagged("create:non_breakable") {
        return None;
    }
    let grade = if tagged(BEST) {
        Grade::Best
    } else if tagged(GOOD) || tagged(ORES) {
        Grade::Good
    } else {
        Grade::Plain
    };
    Some(Rock { hardness, grade })
}

// ───────────────────────── хранилища ─────────────────────────

fn count(host: &mut dyn ServerHost, level: LevelRef, base: Pos, stores: &[Pos]) -> u64 {
    let mut total = 0;
    for s in stores {
        let Some(cap) = level.capability(host, &ITEMS, add(base, *s), None) else { continue };
        for i in 0..cap.size(host) {
            total += u64::from(cap.amount(host, i));
        }
    }
    total
}

/// Клетки хранилищ головы на подшипнике `pos`.
fn stores(dim: &str, pos: Pos) -> Vec<Pos> {
    let worlds = lock(&WORLDS);
    let Some(m) = worlds.get(dim).and_then(|w| w.bearings.get(&pos)?.machine.as_ref()) else { return Vec::new() };
    let Some((_, base)) = m.body else { return Vec::new() };
    m.stores.iter().map(|s| add(base, *s)).collect()
}

/// Добыча головы у подшипника: брать можно, класть — нет.
struct Outlet(Vec<Capability<dyn ResourceHandler<ItemResource>>>);

impl Outlet {
    fn part(&self, host: &mut dyn ServerHost, mut index: usize) -> Option<(&Capability<dyn ResourceHandler<ItemResource>>, usize)> {
        for p in &self.0 {
            let size = p.size(host);
            if index < size {
                return Some((p, index));
            }
            index -= size;
        }
        None
    }
}

impl ResourceHandler<ItemResource> for Outlet {
    fn size(&self, host: &mut dyn ServerHost) -> usize {
        self.0.iter().map(|p| p.size(host)).sum()
    }
    fn resource(&self, host: &mut dyn ServerHost, index: usize) -> Option<ItemResource> {
        let (p, i) = self.part(host, index)?;
        p.resource(host, i)
    }
    fn amount(&self, host: &mut dyn ServerHost, index: usize) -> u32 {
        self.part(host, index).map_or(0, |(p, i)| p.amount(host, i))
    }
    fn capacity(&self, host: &mut dyn ServerHost, index: usize, resource: &ItemResource) -> u32 {
        self.part(host, index).map_or(0, |(p, i)| p.capacity(host, i, resource))
    }
    fn insert(&self, _: &mut dyn ServerHost, _: &Transaction, _: usize, _: &ItemResource, _: u32) -> u32 {
        0
    }
    fn extract(&self, host: &mut dyn ServerHost, tx: &Transaction, index: usize, resource: &ItemResource, amount: u32) -> u32 {
        self.part(host, index).map_or(0, |(p, i)| p.extract(host, tx, i, resource, amount))
    }
}

// ───────────────────────── блок ─────────────────────────

/// Ключом вдоль лица — повернуть вал. Собранную голову поворот сперва останавливает.
fn wrenched(host: &mut dyn ServerHost, u: &wrench::WrenchUse<'_>) -> bool {
    let Some(facing) = u.state.facing() else { return false };
    if Axis::of(facing) == Axis::of(u.face) {
        let next = u.state.with("axis_along_first", if u.state.is("axis_along_first") { "false" } else { "true" });
        return host.block_state_id(&next).is_some_and(|s| u.level.set_block(host, u.pos, s, BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS).is_ok());
    }
    let running = lock(&WORLDS).get(u.level.dimension_id()).and_then(|w| w.bearings.get(&u.pos)?.machine.as_ref()).map(|m| m.slow.is_some());
    if running == Some(false) {
        bearings::toggle(&*host, u.pos, u.player.uuid());
    }
    running.is_some()
}

fn number(data: &Compound, key: &str) -> i32 {
    match data.get(&key.into()) {
        Some(Tag::Int(v)) => *v,
        Some(Tag::Byte(v)) => i32::from(*v),
        _ => 0,
    }
}

impl Saved {
    fn read(data: &Compound) -> Saved {
        let spin = match data.get(&SPEED.into()) {
            Some(Tag::Double(v)) => Some(f64::from_bits(*v)).filter(|v| v.is_finite()).unwrap_or(0.0),
            _ => 0.0,
        };
        let on = |key| number(data, key) != 0;
        Saved { built: on(BUILT), spin, slowing: on(SLOWING), stalled: on(STALLED), rest: number(data, REST), wheels: number(data, WHEELS), fault: Fault::of(number(data, FAULT)) }
    }

    fn write(&self, data: &mut Compound) {
        data.insert(SPEED.into(), Tag::Double(self.spin.to_bits()));
        for (key, on) in [(BUILT, self.built), (SLOWING, self.slowing), (STALLED, self.stalled)] {
            data.insert(key.into(), Tag::Byte(i8::from(on)));
        }
        for (key, v) in [(REST, self.rest), (WHEELS, self.wheels), (FAULT, self.fault as i32)] {
            data.insert(key.into(), Tag::Int(v));
        }
    }

    /// Стоит ли сразу слать клиенту: плавная скорость и таймер подождут.
    fn differs(&self, old: &Saved) -> bool {
        (Saved { spin: 0.0, rest: 0, ..*self }) != (Saved { spin: 0.0, rest: 0, ..*old }) || (self.rest > 0) != (old.rest > 0)
    }
}

impl Bearing {
    /// Что сейчас с головой; постройка, от которой давно не слышно, разобрана.
    fn state(&mut self, now: u64) -> Saved {
        if self.machine.as_ref().is_some_and(|m| m.seen + 3 < now) {
            self.machine = None;
            self.saved = Saved { fault: self.saved.fault, ..Saved::default() };
        }
        match self.machine.as_ref().filter(|m| m.fault == Fault::None) {
            Some(m) => {
                self.saved = Saved { built: true, spin: m.spin, slowing: m.slow.is_some(), stalled: m.stalled, rest: m.rest, wheels: m.wheels.len() as i32, fault: Fault::None };
            }
            None if self.machine.is_some() || now > self.since + GRACE => self.saved = Saved { fault: self.saved.fault, ..Saved::default() },
            None => {}
        }
        self.saved
    }
}

fn tooltip(host: &dyn ClientHost, target: &goggles::Target<'_>, tip: &mut goggles::Tooltip<'_>) {
    let Some(data) = target.data(host) else { return };
    let saved = Saved::read(&data);
    let tr = |key: &str| host.translate(key).unwrap_or_else(|| key.to_owned());
    let (title, text) = if let Some(key) = saved.fault.key() {
        ("create.gui.assembly.exception", tr(key))
    } else if saved.stalled || saved.rest > 0 {
        ("offroad.exceptions.borehead_bearing.too_many_items", tr("offroad.exceptions.borehead_bearing.too_many_items_description"))
    } else {
        return;
    };
    tip.spans(0, vec![(tr(title), goggles::GOLD)]);
    // В файле перевода перенос записан двумя знаками.
    for line in text.replace("\\n", "\n").split('\n') {
        tip.wrapped(host, line);
    }
}

struct Part;

#[mod_api::horizon_part]
impl BlockPart for Part {
    fn state_for_placement(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::StateForPlacementEvent<'_>) -> Option<Option<BlockState>> {
        kinetics::directional_axis_placement(level, e).map(Some)
    }

    /// Пустой рукой — собрать, собранную — плавно остановить и разобрать.
    fn use_without_item(&self, host: &mut dyn ServerHost, e: &mut mod_api::UseWithoutItemEvent<'_>) -> Option<InteractionResult> {
        let hand = mod_api::LivingRef::new(host.entity(e.click.player_entity_id as u32)?);
        if hand.hand_item(&*host, mod_api::Hand::Main).is_some() {
            return None;
        }
        let may = host.player(e.click.player).and_then(|p| p.may_build(&*host)).unwrap_or(true);
        if !may || hand.entity().is_shift_key_down(&*host).unwrap_or(false) {
            return Some(InteractionResult::Fail);
        }
        // Стоящий вал голову не соберёт.
        let running = lock(&WORLDS).get(host.dimension()).and_then(|w| w.bearings.get(&e.click.pos)).is_some_and(|b| b.machine.is_some());
        if running || kinetics::speed(&*host, e.click.pos) != 0.0 {
            bearings::toggle(&*host, e.click.pos, e.click.player);
        }
        Some(InteractionResult::Success)
    }
}

#[mod_api::horizon_part]
impl BlockEntityPart for Part {
    fn block_entity_ticks(&self, _: &dyn Host, e: &mut BlockEntityTicksEvent<'_>) {
        e.ticks = true;
    }

    fn block_entity_tick(&self, host: &mut dyn ServerHost, e: &mut BlockEntityTickEvent<'_>) {
        *e.reply = BlockEntityTickReply::Unchanged;
        let old = Saved::read(&e.entity.nbt);
        let (new, turn) = {
            let mut worlds = lock(&WORLDS);
            let world = worlds.entry(host.dimension().to_owned()).or_default();
            let now = world.tick;
            let b = world.bearings.entry(e.pos).or_insert_with(|| Bearing { since: now, alive: now, saved: old, machine: None });
            b.alive = now;
            (b.state(now), now.is_multiple_of(5))
        };
        kinetics::set_stress_impact(&*host, e.pos, IMPACT * f64::from(new.wheels.max(1)));
        let soon = new.differs(&old);
        if soon || turn && ((new.spin - old.spin).abs() > 0.01 || new.rest != old.rest) {
            new.write(&mut e.entity.nbt);
            *e.reply = BlockEntityTickReply::Changed;
            host.block_entity_sync(e.pos);
        }
    }

    fn block_entity_update_tag(&self, e: &mut BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        let mut out = Compound::default();
        Saved::read(&e.entity.nbt).write(&mut out);
        Some(out)
    }

    fn block_entity_client_ticks(&self, _: &dyn ClientHost, e: &mut BlockEntityClientTicksEvent<'_>) {
        e.ticks = true;
    }

    fn block_entity_client_tick(&self, host: &mut dyn ClientHost, e: &mut BlockEntityClientTickEvent<'_>) {
        let Some(facing) = host.block_state_string(e.state).and_then(|s| State::new(&s).facing()) else { return };
        let s = Saved::read(&e.entity.nbt);
        let cutting = s.built && !s.stalled && s.rest == 0 && !s.slowing && f64::from(kinetics::client_speed(e.pos)).abs() > SLOW;
        lock(&SHOWN).insert(e.pos, Shown { axis: Axis::of(facing), spin: s.spin, cutting, age: 0 });
    }

    fn block_entity_submit(&self, host: &dyn ClientHost, e: &mut BlockEntitySubmitEvent<'_>) {
        let Some(side) = host.block_state_string(e.state).and_then(|s| State::new(&s).facing()) else { return };
        let q = bearings::client_rotation(e.pos).unwrap_or([0.0, 0.0, 0.0, 1.0]);
        let s = (1.0 - q[3] * q[3]).max(0.0).sqrt();
        let d = &mut *e.draw;
        d.push();
        if s > 1e-6 {
            d.rotate_about([q[0] / s, q[1] / s, q[2] / s].map(|v| v as f32), (2.0 * s.atan2(q[3])).to_degrees() as f32, [0.5; 3]);
        }
        draw::model_up(d, TOP, side);
        d.pop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn heavy_heads_speed_up_slowly() {
        // 256 об/мин → 19.2 градуса за тик; за тик голова добирает пятидесятую.
        assert!((accelerate(0.0, 256.0, 1, false) - 19.2 / 50.0).abs() < 1e-9);
        assert!((accelerate(0.0, -256.0, 20, false) + 19.2 / 100.0).abs() < 1e-9);
        // Полная голова падает до четверти скорости впятеро быстрее.
        assert!((accelerate(19.2, 256.0, 1, true) - (19.2 - 14.4 / 10.0)).abs() < 1e-9);
        let mut spin = 0.0;
        for _ in 0..600 {
            spin = accelerate(spin, 256.0, 4, false);
        }
        assert!((spin - 19.2).abs() < 0.01);
        for _ in 0..200 {
            spin = accelerate(spin, 0.0, 4, false);
        }
        assert_eq!(spin, 0.0);
    }

    #[test]
    fn stops_in_its_first_position() {
        for (angle, spin) in [(0.0, 0.0), (90.0, 19.2), (-135.0, -4.0), (179.0, 0.3)] {
            let mut m = machine(1);
            m.spin = spin;
            let mut s = stopping(&m, angle);
            let mut ticks = 0;
            while !s.step() {
                ticks += 1;
                assert!(ticks <= 61, "{angle} {spin}");
            }
            assert!(wrap(s.angle()).abs() < 1e-9);
        }
    }

    fn machine(wheels: i32) -> Machine {
        Machine {
            facing: [0, 1, 0],
            wheels: (0..wheels).map(|i| [i, 0, 0]).collect(),
            stores: vec![[0, 1, 0]],
            fault: Fault::None,
            spin: 1.0,
            shaft: 64.0,
            slow: None,
            asked: false,
            stalled: false,
            rest: 0,
            seen: 10,
            body: None,
            touched: 0,
            full: None,
        }
    }

    #[test]
    fn only_a_running_head_digs() {
        assert!(machine(1).active());
        assert!(!Machine { shaft: 0.0, ..machine(1) }.active());
        assert!(!Machine { stalled: true, ..machine(1) }.active());
        assert!(!Machine { rest: 1, ..machine(1) }.active());
        assert!(!Machine { fault: Fault::Storage, ..machine(1) }.active());
        let m = machine(1);
        assert!(!Machine { slow: Some(stopping(&m, 0.0)), ..machine(1) }.active());
    }

    #[test]
    fn state_follows_the_machine() {
        let mut b = Bearing { since: 0, alive: 0, saved: Saved { built: true, spin: 3.0, ..Saved::default() }, machine: None };
        // После загрузки ждём постройку, потом забываем.
        assert!(b.state(100).built && !b.state(201).built);
        b.machine = Some(machine(3));
        let s = b.state(12);
        assert!(s.built && s.wheels == 3 && s.spin == 1.0);
        // Три тика тишины — разобрали.
        assert!(b.state(13).built && !b.state(14).built && b.machine.is_none());
        // Ошибка сборки остаётся видна.
        b.saved.fault = Fault::Storage;
        b.machine = Some(Machine { fault: Fault::Storage, ..machine(0) });
        assert_eq!(b.state(11), Saved { fault: Fault::Storage, ..Saved::default() });
        assert_eq!(b.state(500).fault, Fault::Storage);
    }

    #[test]
    fn saved_state_round_trips() {
        let s = Saved { built: true, spin: -4.8, slowing: true, stalled: true, rest: 7, wheels: 12, fault: Fault::Wheels };
        let mut nbt = Compound::default();
        s.write(&mut nbt);
        assert_eq!(Saved::read(&nbt), s);
        assert_eq!(Saved::read(&Compound::default()), Saved::default());
        assert!(!s.differs(&Saved { spin: 1.0, rest: 3, ..s }) && s.differs(&Saved { rest: 0, ..s }) && s.differs(&Saved { stalled: false, ..s }));
    }

    #[test]
    fn storages_ride_once() {
        let yes = |s: &str| holds_items(&State::new(s));
        assert!(yes("minecraft:chest[facing=north,type=left]") && yes("minecraft:red_shulker_box[facing=up]") && yes("create:brown_toolbox[facing=north]"));
        assert!(!yes("minecraft:hopper[facing=down]") && !yes("minecraft:stone"));
        // Составное хранилище — только первой клеткой.
        assert!(yes("create:item_vault[axis=x,col=0,large=true,part=start,row=0,width=3]"));
        assert!(!yes("create:item_vault[axis=x,col=1,large=true,part=start,row=0,width=3]") && !yes("create:item_vault[axis=x,col=0,large=true,part=end,row=0,width=3]"));
    }
}
