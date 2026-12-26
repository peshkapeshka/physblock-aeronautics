//! Шнек: вал в кожухе, который гонит предметы вдоль себя, забирает их из хранилища позади и
//! собирает добычу буров и пил, стоящих за ним стеной. Шнек-шестерня крутится от соседних шестерён.
//! Поведение — как у `AugerShaftBlock(Entity)`, `AugerCogBlock` и `AugerDistributor` Create Simulated
//! (MIT), `THIRD_PARTY_NOTICES.md`.

use crate::gearshift::gaze;
use mod_api::{
    BlockDropsEvent, BlockEntityPart, BlockEntityRef, BlockEntitySubmitEvent, BlockEntityTickEvent, BlockEntityTickReply, BlockEntityTicksEvent, BlockEntityUpdateTagEvent, BlockPart,
    BlockState, BlockUpdateFlags, ClientHost, Compound, Direction, Flow, Host, HostBlockStates, HostTransaction, ITEMS, Identifier, InteractionResult, ItemKey, ItemResource, ItemStack, LevelHost,
    LevelRef, LevelTicksHost, LivingRef, ModContainer, Registrar, ResourceHandler, ServerHost, SoundSource, StateForPlacementEvent, Tag, Transaction, UpdateShapeEvent, UseItemOnEvent,
};
use physblock::api::bodies::{self, Bodies};
use physblock::api::contraptions::BlockRules;
use physblock::api::kinetics::{self, Cog, KineticBlock, Part as Detail, Shape};
use physblock::api::wrench::{self, WrenchUse};
use physblock::api::{Axis, State, clicks, display, draw, goggles, storage};
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{LazyLock, Mutex, MutexGuard, OnceLock};

pub const SHAFT: &str = "physblock_aeronautics:auger_shaft";
pub const COG: &str = "physblock_aeronautics:auger_cog";
/// Жнец режет только в движении и берёт семя на пересадку из самого урожая.
const REAPER: &str = "create:mechanical_harvester";
const IRON: &str = "create:industrial_iron_block";
const GEAR: &str = "simulated:block/auger_shaft/cog";
const LIT: &str = "simulated:block/auger_shaft/redstone_top_on";
const DARK: &str = "simulated:block/auger_shaft/redstone_top_off";
const SIDES: [Direction; 6] = [Direction::Down, Direction::Up, Direction::North, Direction::South, Direction::West, Direction::East];

/// Место под добычу буров, кроме передаваемой стопки.
const CATCH: usize = 8;
const ROOM: u32 = 64;
/// Столько тиков стопка идёт через шнек на 256 об/мин.
const FASTEST: f64 = 8.0;
/// Сколько шнек берёт из хранилища за раз.
const GULP: u32 = 16;
/// Как часто ищет буры и считает пропускную способность.
const LAZY: u32 = 20;
/// Дальше этого шнеки в линию по подсказке не ставятся.
const REACH: i32 = 12;
/// Предел стены буров на одну раздачу.
const WALL: usize = 4096;
const HELD: &str = "PbHeld";
const CAUGHT: &str = "PbCaught";
const PROGRESS: &str = "Progress";

type Pos = [i32; 3];
type Slots<S = ItemStack> = Vec<Option<S>>;

/// Стопка, как её видят раздача и склад шнека; в проверках её заменяет пара чисел.
trait Pile: Clone {
    fn amount(&self) -> u32;
    fn resize(&mut self, n: u32) -> bool;
    fn alike(&self, other: &Self) -> bool;
}

impl Pile for ItemStack {
    fn amount(&self) -> u32 {
        self.count()
    }
    fn resize(&mut self, n: u32) -> bool {
        self.set_count(n).is_ok()
    }
    fn alike(&self, other: &Self) -> bool {
        self.same_item(other) && self.same_components(other)
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn ours(id: &str) -> bool {
    id == SHAFT || id == COG
}

fn harvester(id: &str) -> bool {
    matches!(id, "create:mechanical_drill" | "create:mechanical_saw" | REAPER)
}

fn axis_of(s: &State<'_>) -> Axis {
    match s.get("axis") {
        Some("x") => Axis::X,
        Some("z") => Axis::Z,
        _ => Axis::Y,
    }
}

fn positive(axis: Axis) -> Direction {
    match axis {
        Axis::X => Direction::East,
        Axis::Y => Direction::Up,
        Axis::Z => Direction::South,
    }
}

fn step(pos: Pos, side: Direction, n: i32) -> Pos {
    let d = crate::gearshift::step(side);
    std::array::from_fn(|i| pos[i] + d[i] * n)
}

/// Какую долю пути стопка проходит за тик.
fn pace(rpm: f64) -> f64 {
    rpm.abs() / 256.0 / FASTEST
}

/// Каким концом линии стоит шнек (`updateShape`).
fn section(ahead: bool, behind: bool) -> &'static str {
    match (ahead, behind) {
        (true, false) => "end",
        (false, true) => "front",
        (true, true) => "middle",
        (false, false) => "single",
    }
}

/// Воронка, что открывается к шнеку, или жёлоб над и под ним: в кожухе нужно окно.
fn opening(side: Direction, other: &State<'_>) -> bool {
    let id = other.id();
    let funnel = id.starts_with("create:") && id.ends_with("_funnel");
    let chute = matches!(id, "create:chute" | "create:smart_chute");
    funnel && other.facing() == Some(side) || chute && matches!(side, Direction::Up | Direction::Down)
}

fn side_name(side: Direction) -> &'static str {
    crate::velocity_sensor::name(side)
}

fn text_at(level: &dyn LevelHost, pos: Pos) -> Option<String> {
    level.block_state(pos).and_then(|s| level.state_string(s))
}

fn sectioned(level: &dyn LevelHost, pos: Pos, text: &str) -> String {
    let state = State::new(text);
    let axis = axis_of(&state);
    let joins = |n: i32| {
        text_at(level, step(pos, positive(axis), n)).is_some_and(|t| {
            let other = State::new(&t);
            other.id() == state.id() && axis_of(&other) == axis
        })
    };
    state.with("section", section(joins(1), joins(-1)))
}

// ───────────────────────── предметы ─────────────────────────

/// Сложить `stack` в `slots`: сперва к таким же, потом в пустые. `most` — предел стопки; не известен —
/// ни к чему не добавлять. Ответ — что не влезло.
fn stow<S: Pile>(slots: &mut [Option<S>], stack: S, most: Option<u32>) -> Option<S> {
    let mut left = stack.amount();
    if let Some(most) = most {
        for held in slots.iter_mut().flatten().filter(|h| h.alike(&stack)) {
            let n = most.saturating_sub(held.amount()).min(left);
            if n > 0 && held.resize(held.amount() + n) {
                left -= n;
            }
        }
    }
    let most = most.unwrap_or(stack.amount()).max(1);
    for slot in slots.iter_mut().filter(|s| s.is_none()) {
        if left == 0 {
            break;
        }
        let mut part = stack.clone();
        let n = left.min(most);
        if part.resize(n) {
            *slot = Some(part);
            left -= n;
        }
    }
    let mut rest = stack;
    (left > 0 && rest.resize(left)).then_some(rest)
}

/// Самая большая из пойманных стопок уходит в передачу целиком.
fn biggest<S: Pile>(slots: &mut [Option<S>]) -> Option<S> {
    let mut best: Option<(usize, u32)> = None;
    for (i, s) in slots.iter().enumerate() {
        if let Some(s) = s
            && best.is_none_or(|(_, n)| n < s.amount())
        {
            best = Some((i, s.amount()));
        }
    }
    slots[best?.0].take()
}

fn count<S: Pile>(slots: &[Option<S>]) -> u32 {
    slots.iter().flatten().map(S::amount).sum()
}

/// Скользящее среднее пропускной способности (`ItemThroughputDisplaySource`).
#[derive(Clone, Copy, Default)]
struct Meter {
    last: [f32; 10],
    at: usize,
}

impl Meter {
    fn record(&mut self, moved: u32) {
        self.last[self.at] = moved as f32 / LAZY as f32;
        self.at = (self.at + 1) % self.last.len();
    }

    /// Предметов в секунду, минуту или час.
    fn rate(&self, interval: usize) -> f32 {
        self.last.iter().sum::<f32>() / self.last.len() as f32 * 20.0 * 60f32.powi(interval as i32)
    }
}

// ───────────────────────── раздача добычи ─────────────────────────

struct Auger<S> {
    caught: Slots<S>,
    /// Крутится, и сеть не перегружена.
    works: bool,
    group: Option<u64>,
    moved: u32,
    meter: Meter,
    clock: u32,
    /// Тик, в который шнек ещё был на месте.
    seen: u64,
}

#[derive(Default)]
struct Group {
    receivers: Vec<Pos>,
    next: usize,
}

struct World<S = ItemStack> {
    tick: u64,
    augers: HashMap<Pos, Auger<S>>,
    harvesters: HashMap<Pos, u64>,
    groups: HashMap<u64, Group>,
    fresh: u64,
    /// Содержимое шнека, который ключ только что превратил в другой.
    kept: HashMap<Pos, (Slots<S>, f64)>,
    /// Концы буров и пил, которые едут на постройках: точка мира и клетка участка.
    tips: Vec<([f64; 3], Pos)>,
    /// Пила, срубившая блок в этом тике: дальше валится дерево, и оно тоже её.
    felling: Option<Pos>,
}

impl<S> Default for World<S> {
    fn default() -> Self {
        Self { tick: 0, augers: HashMap::new(), harvesters: HashMap::new(), groups: HashMap::new(), fresh: 0, kept: HashMap::new(), tips: Vec::new(), felling: None }
    }
}

impl<S: Pile> World<S> {
    fn leave(&mut self, pos: Pos, group: u64) {
        let Some(g) = self.groups.get_mut(&group) else { return };
        g.receivers.retain(|p| *p != pos);
        if g.receivers.is_empty() {
            self.groups.remove(&group);
            self.harvesters.retain(|_, g| *g != group);
        }
    }

    /// `refreshActors`: шнек у бура `behind` делит с соседями добычу всей стены буров.
    fn join(&mut self, pos: Pos, behind: Pos) {
        let old = self.augers.get(&pos).and_then(|a| a.group);
        let known = self.harvesters.get(&behind).copied().filter(|g| self.groups.contains_key(g));
        let group = known.unwrap_or_else(|| {
            self.fresh += 1;
            self.fresh
        });
        self.groups.entry(group).or_default();
        // Сначала войти, потом выйти: иначе последний шнек распустил бы свою же раздачу.
        if old != Some(group) {
            if let Some(g) = self.groups.get_mut(&group) {
                g.receivers.push(pos);
            }
            if let Some(old) = old {
                self.leave(pos, old);
            }
        }
        if let Some(a) = self.augers.get_mut(&pos) {
            a.group = Some(group);
        }
    }

    fn cover(&mut self, group: u64, found: &[Pos]) {
        self.harvesters.retain(|_, g| *g != group);
        self.harvesters.extend(found.iter().map(|p| (*p, group)));
    }

    /// `distributeItem`: по кругу, первому работающему шнеку, который что-нибудь возьмёт.
    fn deliver(&mut self, from: Pos, stack: S, most: Option<u32>) -> Option<S> {
        let Some(g) = self.harvesters.get(&from).and_then(|g| self.groups.get_mut(g)) else { return Some(stack) };
        let n = g.receivers.len();
        for _ in 0..n {
            let at = g.receivers[g.next % n];
            g.next = (g.next + 1) % n;
            let Some(a) = self.augers.get_mut(&at).filter(|a| a.works) else { continue };
            let rest = stow(&mut a.caught, stack.clone(), most);
            if rest.as_ref().map_or(0, S::amount) != stack.amount() {
                return rest;
            }
        }
        Some(stack)
    }

    /// Чья это добыча: блок `pos` сломан без игрока и без инструмента.
    fn culprit(&mut self, pos: Pos, state: &str, at: impl Fn(Pos) -> Option<String>) -> Option<Pos> {
        for side in SIDES {
            let p = step(pos, side, -1);
            if !self.harvesters.contains_key(&p) {
                continue;
            }
            let Some(text) = at(p) else { continue };
            let s = State::new(&text);
            // Пила лицом вверх обрабатывает предметы, а не ломает.
            if harvester(s.id()) && s.id() != REAPER && s.facing() == Some(side) && !(s.id().ends_with("saw") && side == Direction::Up) {
                self.felling = s.id().ends_with("saw").then_some(p);
                return Some(p);
            }
        }
        let middle = pos.map(|v| f64::from(v) + 0.5);
        let near = |t: &[f64; 3]| (0..3).map(|i| (t[i] - middle[i]).powi(2)).sum::<f64>();
        if let Some((_, p)) = self.tips.iter().filter(|(t, _)| near(t) < 1.0).min_by(|a, b| near(&a.0).total_cmp(&near(&b.0))) {
            let p = *p;
            self.felling = at(p).is_some_and(|t| State::new(&t).id().ends_with("saw")).then_some(p);
            return Some(p);
        }
        self.felling.filter(|_| timber(State::new(state).id()))
    }
}

/// Что падает вместе с деревом (`TreeCutter`).
fn timber(id: &str) -> bool {
    let name = id.split_once(':').map_or(id, |n| n.1);
    ["_log", "_wood", "_stem", "_hyphae", "_leaves", "_roots", "_mushroom_block", "_wart_block", "_plant", "_flower", "_propagule"].iter().any(|e| name.ends_with(e))
        || matches!(name, "shroomlight" | "vine" | "cocoa" | "bee_nest" | "bamboo" | "cactus" | "sugar_cane" | "kelp" | "snow" | "mushroom_stem" | "moss_carpet" | "pale_moss_carpet" | "pale_hanging_moss")
}

/// Чем засеяны грядки, которые сажают не самими собой.
const SOWN: [(&str, &str); 9] = [
    ("minecraft:wheat", "minecraft:wheat_seeds"),
    ("minecraft:beetroots", "minecraft:beetroot_seeds"),
    ("minecraft:carrots", "minecraft:carrot"),
    ("minecraft:potatoes", "minecraft:potato"),
    ("minecraft:cocoa", "minecraft:cocoa_beans"),
    ("minecraft:sweet_berry_bush", "minecraft:sweet_berries"),
    ("minecraft:torchflower_crop", "minecraft:torchflower_seeds"),
    ("minecraft:pitcher_crop", "minecraft:pitcher_pod"),
    ("minecraft:nether_wart", "minecraft:nether_wart"),
];
static SEEDS: OnceLock<HashMap<&'static str, ItemKey>> = OnceLock::new();

/// Стена буров: по клеткам с блоками-сущностями поперёк оси шнека.
fn wall(start: Pos, axis: Axis, kind: impl Fn(Pos) -> (bool, bool)) -> Vec<Pos> {
    let around: Vec<Direction> = SIDES.into_iter().filter(|s| Axis::of(*s) != axis).collect();
    let (mut seen, mut queue, mut found) = (HashSet::from([start]), VecDeque::from([start]), Vec::new());
    while let Some(p) = queue.pop_front() {
        let (bores, solid) = kind(p);
        if !bores && !solid {
            continue;
        }
        if bores {
            found.push(p);
        }
        for side in &around {
            let q = step(p, *side, 1);
            if seen.len() < WALL && seen.insert(q) {
                queue.push_back(q);
            }
        }
    }
    found
}

static WORLDS: LazyLock<Mutex<HashMap<String, World>>> = LazyLock::new(Default::default);
/// Пределы стопок предметов, которые шнеки уже держали: у обработчика добычи хозяина нет.
static MOST: LazyLock<Mutex<HashMap<ItemKey, u32>>> = LazyLock::new(Default::default);

fn learn(host: &dyn Host, stack: &ItemStack) -> u32 {
    let most = host.max_stack_size(stack.item()).unwrap_or(ROOM).min(ROOM);
    lock(&MOST).insert(stack.item(), most);
    most
}

pub fn unload(dim: &str) {
    lock(&WORLDS).remove(dim);
}

/// Начало тика мира: чужие опавшие листья уже не от прошлого дерева.
pub fn begin(dim: &str) {
    if let Some(w) = lock(&WORLDS).get_mut(dim) {
        w.felling = None;
    }
}

/// Блок сломан: добычу бура или пилы забирают шнеки.
pub fn drops(level: &dyn LevelHost, e: &mut BlockDropsEvent<'_>) -> Flow {
    if e.breaker.is_some() || e.breaker_entity.is_some() {
        return Flow::Continue;
    }
    let mut all = lock(&WORLDS);
    let Some(w) = all.get_mut(e.dimension.key().id()).filter(|w| !w.harvesters.is_empty()) else { return Flow::Continue };
    let Some(state) = level.state_string(e.state) else { return Flow::Continue };
    let Some(from) = w.culprit([e.pos.x, e.pos.y, e.pos.z], &state, |p| text_at(level, p)) else { return Flow::Continue };
    let reaps = text_at(level, from).is_some_and(|t| State::new(&t).id() == REAPER);
    // Инструмент без хозяина — это ножницы жнеца; остальное сломал не бур.
    if e.tool.is_some() && !reaps {
        return Flow::Continue;
    }
    // Семя, которое жнец сейчас посадит обратно, остаётся ему.
    let mut seed = SEEDS.get().filter(|_| reaps).and_then(|s| s.get(State::new(&state).id())).copied();
    let known = lock(&MOST);
    let mut left = Vec::with_capacity(e.drops.len());
    for mut d in e.drops.drain(..) {
        let mut stack = d.stack.clone();
        let mut spared = 0;
        if seed == Some(stack.item()) {
            (seed, spared) = (None, 1);
        }
        let n = stack.count();
        let rest = if n > spared && stack.set_count(n - spared).is_ok() {
            w.deliver(from, stack, known.get(&d.stack.item()).copied()).map_or(0, |r| r.count())
        } else {
            n - spared
        };
        if rest + spared > 0 && d.stack.set_count(rest + spared).is_ok() {
            left.push(d);
        }
    }
    *e.drops = left;
    Flow::Continue
}

/// Каждый тик измерения: забыть пропавшие шнеки и найти концы буров на постройках.
fn tick(host: &mut dyn ServerHost, b: &mut Bodies<'_>) {
    SEEDS.get_or_init(|| SOWN.iter().filter_map(|(crop, seed)| Some((*crop, host.item_key(&Identifier::parse(seed).ok()?)?))).collect());
    let mut all = lock(&WORLDS);
    let Some(w) = all.get_mut(b.dimension) else { return };
    w.tick += 1;
    let now = w.tick;
    let gone: Vec<(Pos, Option<u64>)> = w.augers.iter().filter(|(_, a)| a.seen + 2 < now).map(|(p, a)| (*p, a.group)).collect();
    for (p, group) in gone {
        if let Some(g) = group {
            w.leave(p, g);
        }
        w.augers.remove(&p);
    }
    w.tips.clear();
    let moving: Vec<(Pos, u64)> = w.harvesters.keys().filter_map(|p| Some((*p, b.at_plot(*p)?))).collect();
    for (p, body) in moving {
        let Some(facing) = b.level.block_state(&*host, p).and_then(|s| host.block_state_string(s)).and_then(|t| State::new(&t).facing()) else { continue };
        let tip = crate::gearshift::step(facing);
        if let Some(at) = b.to_world(body, std::array::from_fn(|i| f64::from(p[i]) + 0.5 + f64::from(tip[i]))) {
            w.tips.push((at, p));
        }
    }
}

// ───────────────────────── регистрация ─────────────────────────

pub fn register(r: &mut dyn Registrar) {
    for id in [SHAFT, COG] {
        BlockRules::new().girder().register(id);
        let mut block = KineticBlock::new(id).shape(|s| Shape::through(axis_of(s))).stress_impact(0.5);
        if id == COG {
            block = block.cog(Cog::Small).part(Detail::along_axis(GEAR).cog_phase()).hide_shafts();
        }
        let kind = block.register(r);
        let _ = r.block_entity_part(&kind, Part);
        let key = r.block_key(id);
        // Воронкам и трубам открыта только передаваемая стопка и только с боков; у шестерни — ничего.
        r.block_container(&key, ModContainer { slots: 1 + CATCH, faces: std::array::from_fn(|_| Vec::new()), inputs: Vec::new(), outputs: Vec::new(), menu: None });
        r.block_capability_before_game(&ITEMS, &key, |host, at, state, be| {
            let text = host.block_state_string(state)?;
            let state = State::new(&text);
            if state.id() == COG || Axis::of(at.side?) == axis_of(&state) {
                return None;
            }
            Some(Box::new(Slot(be?)) as Box<dyn ResourceHandler<ItemResource>>)
        });
        clicks::takes(id, |state, held| ours(held) || held == IRON && state.id() == SHAFT && !state.is("encased"));
        wrench::on_use(id, wrenched);
        goggles::info(id, tooltip);
        display::choice(
            id,
            "simulated.display_source.item_throughput",
            "Interval",
            &["create.display_source.item_throughput.interval.second", "create.display_source.item_throughput.interval.minute", "create.display_source.item_throughput.interval.hour"],
            |_, level, pos, chosen| {
                let rate = lock(&WORLDS).get(level.dimension_id()).and_then(|w| w.augers.get(&pos)).map_or(0.0, |a| a.meter.rate(chosen));
                Some(number(f64::from(rate)))
            },
        );
    }
    for m in [LIT, DARK] {
        draw::load_model(m);
    }
    bodies::on_tick(tick);
}

/// `LangNumberFormat`: не больше двух знаков после точки.
fn number(v: f64) -> String {
    let text = format!("{v:.2}");
    text.trim_end_matches('0').trim_end_matches('.').to_owned()
}

fn tooltip(host: &dyn ClientHost, target: &goggles::Target<'_>, tip: &mut goggles::Tooltip<'_>) {
    let Some(pos) = target.pos else { return };
    let say = |key: &str, args: &[String]| {
        let mut text = host.translate(key).unwrap_or_default();
        for (i, a) in args.iter().enumerate() {
            text = text.replace(&format!("%{}$s", i + 1), a).replacen("%s", a, 1);
        }
        text
    };
    let rpm = f64::from(kinetics::client_speed(pos));
    if rpm > 0.0 {
        tip.spans(1, vec![(say("simulated.auger_shaft.item_flow", &[number((pace(rpm) * 2000.0).floor() / 100.0)]), 0xFFFF_FF55)]);
    }
    let Some(data) = target.data(host) else { return };
    if let Some(Tag::Int(n @ 1..)) = data.get(&CAUGHT.into()) {
        tip.spans(1, vec![(say("simulated.auger_shaft.actor_items", &[n.to_string()]), goggles::GRAY)]);
    }
    if let Some(Tag::Compound(c)) = data.get(&HELD.into())
        && let Some(s) = ItemStack::from_nbt(host, c)
    {
        let name = s.display_name_plain(host).unwrap_or_default();
        tip.spans(1, vec![(say("create.tooltip.chute.contains", &[name, s.count().to_string()]), goggles::GREEN)]);
    }
}

fn set(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, text: &str) -> bool {
    host.block_state_id(text).is_some_and(|s| level.set_block(host, pos, s, BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS).is_ok())
}

/// Ключ снимает кожух, а без кожуха превращает шнек в шестерню и обратно вместе с содержимым.
fn wrenched(host: &mut dyn ServerHost, u: &WrenchUse<'_>) -> bool {
    if u.state.id() == SHAFT && u.state.is("encased") {
        if !set(host, u.level, u.pos, &u.state.with("encased", "false")) {
            return false;
        }
        if let Some(s) = host.block_state_id(IRON) {
            let _ = u.level.block_break_effect(host, u.pos, s);
        }
        return true;
    }
    let Some(be) = host.block_entity(u.level, u.pos) else { return false };
    let slots: Slots = (0..=CATCH as u32).map(|i| be.item_slot(&*host, i).ok().flatten().filter(|s| s.count() > 0)).collect();
    let progress = be.data(&*host).map_or(0.0, |d| double(&d, PROGRESS));
    // Пусто раньше замены: иначе старый блок рассыпал бы содержимое.
    let emptied: Result<(), ()> = host.transaction(|h, tx| {
        for (i, _) in slots.iter().enumerate().filter(|(_, s)| s.is_some()) {
            if be.set_item_slot(h, tx, i as u32, None) != Ok(true) {
                return Err(());
            }
        }
        Ok(())
    });
    if emptied.is_err() {
        return false;
    }
    let dim = u.level.dimension_id().to_owned();
    {
        let mut all = lock(&WORLDS);
        let w = all.entry(dim).or_default();
        let mut slots = slots;
        // Добыча этого тика могла ещё не дойти до блока.
        if let Some(a) = w.augers.get(&u.pos) {
            slots.splice(1.., a.caught.iter().cloned());
        }
        w.kept.insert(u.pos, (slots, progress));
    }
    let next = if u.state.id() == COG { SHAFT } else { COG };
    let done = set(host, u.level, u.pos, &format!("{next}[axis={}]", axis_of(&u.state).name()));
    if done {
        let _ = u.level.play_sound(host, "create:wrench_rotate", u.pos.map(|v| f64::from(v) + 0.5), SoundSource::Blocks, 1.0, 0.5 + crate::gas_fx::rand() as f32);
    }
    done
}

fn double(data: &Compound, key: &str) -> f64 {
    match data.get(&key.into()) {
        Some(Tag::Double(v)) => f64::from_bits(*v),
        _ => 0.0,
    }
}

// ───────────────────────── доступ воронкам ─────────────────────────

struct Slot(BlockEntityRef);

fn slot(be: BlockEntityRef, host: &dyn Host) -> Option<ItemStack> {
    be.item_slot(host, 0).ok().flatten().filter(|s| s.count() > 0)
}

/// Добавить `stack` к передаваемой стопке; ответ — сколько вошло.
fn push(be: BlockEntityRef, host: &mut dyn ServerHost, tx: &Transaction, stack: &ItemStack, amount: u32) -> u32 {
    let held = slot(be, &*host);
    if held.as_ref().is_some_and(|h| !h.alike(stack)) {
        return 0;
    }
    let most = learn(&*host, stack);
    let has = held.as_ref().map_or(0, ItemStack::count);
    let n = amount.min(most.saturating_sub(has));
    let mut out = stack.clone();
    if n == 0 || out.set_count(has + n).is_err() {
        return 0;
    }
    if be.set_item_slot(host, tx, 0, Some(out)) == Ok(true) { n } else { 0 }
}

impl ResourceHandler<ItemResource> for Slot {
    fn size(&self, _: &mut dyn ServerHost) -> usize {
        1
    }
    fn resource(&self, host: &mut dyn ServerHost, _: usize) -> Option<ItemResource> {
        slot(self.0, &*host).map(|s| ItemResource::of(&s))
    }
    fn amount(&self, host: &mut dyn ServerHost, _: usize) -> u32 {
        slot(self.0, &*host).map_or(0, |s| s.count())
    }
    fn capacity(&self, _: &mut dyn ServerHost, _: usize, _: &ItemResource) -> u32 {
        ROOM
    }
    fn insert(&self, host: &mut dyn ServerHost, tx: &Transaction, _: usize, resource: &ItemResource, amount: u32) -> u32 {
        push(self.0, host, tx, resource.as_stack(), amount)
    }
    fn extract(&self, host: &mut dyn ServerHost, tx: &Transaction, _: usize, resource: &ItemResource, amount: u32) -> u32 {
        let Some(held) = slot(self.0, &*host).filter(|h| h.alike(resource.as_stack())) else { return 0 };
        let n = amount.min(held.count());
        let rest = if n >= held.count() { None } else { held.shrink(n) };
        if self.0.set_item_slot(host, tx, 0, rest) == Ok(true) { n } else { 0 }
    }
}

// ───────────────────────── блок ─────────────────────────

/// Подсказка линии (`PoleHelper`): стороны вдоль оси, ближняя к щелчку первой.
fn ends(axis: Axis, pos: Pos, point: [f64; 3]) -> [Direction; 2] {
    let i = axis as usize;
    let plus = positive(axis);
    if point[i] >= f64::from(pos[i]) + 0.5 { [plus, physblock::api::opposite(plus)] } else { [physblock::api::opposite(plus), plus] }
}

struct Part;

#[mod_api::horizon_part]
impl BlockPart for Part {
    fn state_for_placement(&self, level: &dyn LevelHost, e: &mut StateForPlacementEvent<'_>) -> Option<Option<BlockState>> {
        let text = level.state_string(e.state)?;
        let c = e.context;
        let pos = [c.pos.x, c.pos.y, c.pos.z];
        let look = match gaze(c.yaw, c.pitch).0 {
            [0, _, 0] => Axis::Y,
            [0, 0, _] => Axis::Z,
            _ => Axis::X,
        };
        // По соседнему валу, без него — по взгляду; крадучись — по грани, к которой ставят.
        let axis = match kinetics::preferred_axis(level, pos) {
            Some(a) if !c.sneaking => a,
            Some(_) => Axis::of(c.face),
            None => look,
        };
        let mut text = sectioned(level, pos, &State::new(&text).with("axis", axis.name()));
        for side in SIDES {
            if text_at(level, step(pos, side, 1)).is_some_and(|o| opening(side, &State::new(&o))) {
                text = State::new(&text).with(side_name(side), "true");
            }
        }
        level.block_state_id(&text).map(Some)
    }

    fn update_shape(&self, level: &mut dyn LevelTicksHost, e: &mut UpdateShapeEvent) -> Option<BlockState> {
        let level: &dyn LevelHost = level;
        let text = level.state_string(e.state)?;
        let open = level.state_string(e.neighbour).is_some_and(|o| opening(e.direction, &State::new(&o)));
        let next = sectioned(level, [e.pos.x, e.pos.y, e.pos.z], &text);
        let next = State::new(&next).with(side_name(e.direction), if open { "true" } else { "false" });
        level.block_state_id(&next).filter(|s| *s != e.state)
    }

    fn use_item_on(&self, host: &mut dyn ServerHost, e: &mut UseItemOnEvent<'_>) -> Option<InteractionResult> {
        let held = e.click.stack?.clone();
        let item = held.item().id(&*host).to_string();
        let player = host.player(e.click.player)?;
        let level = player.entity().level(&*host)?;
        let pos = e.click.pos;
        let text = host.block_state_string(e.state)?;
        let state = State::new(&text);
        if item == IRON && state.id() == SHAFT && !state.is("encased") {
            if !set(host, level, pos, &state.with("encased", "true")) {
                return None;
            }
            let _ = level.play_sound(host, "simulated:block.auger_shaft.encase", pos.map(|v| f64::from(v) + 0.5), SoundSource::Blocks, 0.5, 1.05);
            return Some(InteractionResult::SuccessServer);
        }
        if !ours(&item) || player.may_build(&*host) == Some(false) {
            return None;
        }
        let axis = axis_of(&state);
        for side in ends(axis, pos, e.click.hit.point) {
            let line = |p: Pos| {
                level.block_state(&*host, p).and_then(|s| host.block_state_string(s)).is_some_and(|t| {
                    let s = State::new(&t);
                    ours(s.id()) && axis_of(&s) == axis
                })
            };
            let Some(n) = (1..=REACH).find(|n| !line(step(pos, side, *n))) else { continue };
            let at = step(pos, side, n);
            let free = level.block_state(&*host, at).is_some_and(|s| host.block_states().replaceable(s) == Some(true));
            let next = format!("{item}[axis={}]", axis.name());
            let Some(id) = host.block_state_id(&next).filter(|_| free) else { continue };
            if level.is_unobstructed(&*host, at, id) == Ok(false) || !set(host, level, at, &next) {
                continue;
            }
            let _ = level.play_sound(host, "minecraft:block.netherite_block.place", at.map(|v| f64::from(v) + 0.5), SoundSource::Blocks, 1.0, 0.8);
            if player.is_creative(&*host) != Some(true) {
                let _ = LivingRef::new(player.entity()).set_hand_item(host, e.click.hand, held.shrink(1));
            }
            return Some(InteractionResult::SuccessServer);
        }
        None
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
        let pos = e.pos;
        let Some(level) = host.level(&dim) else { return };
        let read = |host: &dyn ServerHost, p: Pos| level.block_state(host, p).and_then(|s| host.block_state_string(s));
        let Some(text) = read(&*host, pos) else { return };
        let axis = axis_of(&State::new(&text));
        let rpm = f64::from(kinetics::speed(&*host, pos));
        let works = rpm != 0.0 && !kinetics::network(&*host, pos).overstressed();
        let flow = if rpm > 0.0 { positive(axis) } else { physblock::api::opposite(positive(axis)) };
        let behind = step(pos, flow, -1);

        let old: Slots = {
            let mut items = e.entity.items.clone();
            items.resize(1 + CATCH, None);
            items.into_iter().map(|s| s.filter(|s| s.count() > 0)).collect()
        };
        let mut progress = double(&e.entity.nbt, PROGRESS);
        let mut held = old[0].clone();
        let (mut caught, lazy) = {
            let mut all = lock(&WORLDS);
            let w = all.entry(dim.clone()).or_default();
            let kept = w.kept.remove(&pos);
            let now = w.tick;
            if let Some((slots, p)) = &kept {
                progress = *p;
                held = slots[0].clone();
            }
            let a = w.augers.entry(pos).or_insert_with(|| Auger { caught: old[1..].to_vec(), works, group: None, moved: 0, meter: Meter::default(), clock: 0, seen: now });
            if let Some((slots, _)) = kept {
                a.caught = slots[1..].to_vec();
            }
            (a.works, a.seen) = (works, now);
            a.clock += 1;
            let lazy = a.clock % LAZY == 0;
            if lazy {
                a.meter.record(std::mem::take(&mut a.moved));
            }
            (a.caught.clone(), lazy)
        };

        let mut moved = 0;
        if rpm == 0.0 {
            progress = 0.0;
        } else {
            if held.is_none() {
                held = biggest(&mut caught);
                let near = read(&*host, behind).unwrap_or_default();
                if held.is_none() && !ours(State::new(&near).id()) {
                    held = storage::extract(host, level, behind, Some(physblock::api::opposite(flow)), GULP, |_, _| true);
                }
            }
            match held.clone() {
                None => progress = 0.0,
                Some(stack) => {
                    progress += pace(rpm);
                    if progress >= 1.0 - 1.0e-9 {
                        progress = 0.0;
                        let front = step(pos, flow, 1);
                        if read(&*host, front).is_some_and(|t| ours(State::new(&t).id()))
                            && let Some(be) = host.block_entity(level, front)
                        {
                            moved = host.transaction(|h, tx| Ok::<_, ()>(push(be, h, tx, &stack, stack.count()))).unwrap_or(0);
                            held = if moved >= stack.count() { None } else { stack.shrink(moved) };
                        }
                    }
                }
            }
        }

        // Стена буров за шнеком.
        if lazy && rpm != 0.0 {
            let kind = |p: Pos| {
                let bores = read(&*host, p).is_some_and(|t| harvester(State::new(&t).id()));
                (bores, bores || host.block_entity(level, p).is_some())
            };
            let (bores, solid) = kind(behind);
            let found = if solid { wall(behind, axis, kind) } else { Vec::new() };
            let mut all = lock(&WORLDS);
            if let Some(w) = all.get_mut(&dim).filter(|_| solid) {
                if bores {
                    w.join(pos, behind);
                }
                if let Some(g) = w.augers.get(&pos).and_then(|a| a.group) {
                    w.cover(g, &found);
                }
            }
        }

        if let Some(a) = lock(&WORLDS).get_mut(&dim).and_then(|w| w.augers.get_mut(&pos)) {
            a.moved += moved;
            a.caught = caught.clone();
        }
        for s in held.iter().chain(caught.iter().flatten()) {
            learn(&*host, s);
        }

        let mut now: Slots = vec![held.clone()];
        now.extend(caught.iter().cloned());
        if now != old {
            e.entity.items = now;
            *e.reply = BlockEntityTickReply::Changed;
        }
        if double(&e.entity.nbt, PROGRESS) != progress {
            e.entity.nbt.insert(PROGRESS.into(), Tag::Double(progress.to_bits()));
            *e.reply = BlockEntityTickReply::Changed;
        }
        // Клиенту содержимое нужно только для подсказки, поэтому не каждый тик.
        if (level.game_time(&*host).unwrap_or(0) + i64::from(pos[0] ^ pos[1] ^ pos[2])) % 5 != 0 {
            return;
        }
        let shown = held.and_then(|s| s.to_nbt(&*host)).unwrap_or_default();
        let mut sync = false;
        for (key, value) in [(HELD, Tag::Compound(shown)), (CAUGHT, Tag::Int(count(&caught) as i32))] {
            if e.entity.nbt.get(&key.into()) != Some(&value) {
                e.entity.nbt.insert(key.into(), value);
                sync = true;
            }
        }
        if sync {
            *e.reply = BlockEntityTickReply::Changed;
            host.block_entity_sync(pos);
        }
    }

    fn block_entity_update_tag(&self, e: &mut BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        let mut out = Compound::default();
        for key in [HELD, CAUGHT] {
            if let Some(v) = e.entity.nbt.get(&key.into()) {
                out.insert(key.into(), v.clone());
            }
        }
        Some(out)
    }

    /// У шестерни огонёк горит с той стороны, куда идут предметы.
    fn block_entity_submit(&self, host: &dyn ClientHost, e: &mut BlockEntitySubmitEvent<'_>) {
        let Some(text) = host.block_state_string(e.state) else { return };
        let state = State::new(&text);
        if state.id() != COG {
            return;
        }
        let rpm = kinetics::client_speed(e.pos);
        let plus = positive(axis_of(&state));
        for (side, lit) in [(plus, rpm > 0.0), (physblock::api::opposite(plus), rpm < 0.0)] {
            draw::model_up(&mut *e.draw, if lit { LIT } else { DARK }, side);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Вид и число.
    #[derive(Clone, Copy, Debug, PartialEq)]
    struct Fake(u32, u32);

    impl Pile for Fake {
        fn amount(&self) -> u32 {
            self.1
        }
        fn resize(&mut self, n: u32) -> bool {
            self.1 = n;
            true
        }
        fn alike(&self, other: &Self) -> bool {
            self.0 == other.0
        }
    }

    fn auger(works: bool, group: Option<u64>) -> Auger<Fake> {
        Auger { caught: vec![None; CATCH], works, group, moved: 0, meter: Meter::default(), clock: 0, seen: 0 }
    }

    #[test]
    fn line_ends() {
        assert_eq!(section(false, false), "single");
        assert_eq!(section(true, false), "end");
        assert_eq!(section(false, true), "front");
        assert_eq!(section(true, true), "middle");
    }

    #[test]
    fn nearer_end_first() {
        assert_eq!(ends(Axis::X, [10, 0, 0], [10.9, 0.5, 0.5])[0], Direction::East);
        assert_eq!(ends(Axis::X, [10, 0, 0], [10.1, 0.5, 0.5])[0], Direction::West);
        assert_eq!(ends(Axis::Z, [0, 0, -5], [0.5, 0.5, -4.9])[0], Direction::North);
        assert_eq!(ends(Axis::Y, [0, 64, 0], [0.5, 64.7, 0.5]), [Direction::Up, Direction::Down]);
    }

    #[test]
    fn funnels_open_the_casing() {
        assert!(opening(Direction::North, &State::new("create:andesite_funnel[facing=north,powered=false]")));
        assert!(!opening(Direction::North, &State::new("create:andesite_funnel[facing=south,powered=false]")));
        assert!(opening(Direction::Up, &State::new("create:chute[facing=down,shape=normal]")));
        assert!(!opening(Direction::East, &State::new("create:chute[facing=down,shape=normal]")));
    }

    #[test]
    fn stacks_merge_then_fill() {
        let mut slots = vec![Some(Fake(1, 60)), None, Some(Fake(2, 1))];
        assert!(stow(&mut slots, Fake(1, 10), Some(64)).is_none());
        assert_eq!((slots[0].unwrap().1, slots[1].unwrap().1), (64, 6));
        let rest = stow(&mut slots, Fake(2, 80), Some(64)).unwrap();
        assert_eq!((slots[2].unwrap().1, rest.1), (64, 17));
        // Предел стопки не известен: ни к чему не добавлять.
        let mut slots = vec![Some(Fake(1, 1)), None];
        assert!(stow(&mut slots, Fake(1, 1), None).is_none());
        assert_eq!(count(&slots), 2);
        assert!(slots[1].is_some());
    }

    #[test]
    fn biggest_goes_first() {
        let mut slots = vec![Some(Fake(1, 3)), Some(Fake(2, 9)), Some(Fake(3, 9))];
        assert_eq!(biggest(&mut slots).unwrap(), Fake(2, 9));
        assert!(slots[1].is_none());
        assert!(biggest::<Fake>(&mut [None, None]).is_none());
    }

    #[test]
    fn loot_goes_round() {
        let (a, b, bore) = ([0, 0, 0], [1, 0, 0], [0, 0, 1]);
        let mut w = World::default();
        w.augers.insert(a, auger(true, None));
        w.augers.insert(b, auger(true, None));
        w.join(a, bore);
        w.cover(1, &[bore, [1, 0, 1]]);
        w.join(b, [1, 0, 1]);
        assert_eq!(w.groups.len(), 1);
        for _ in 0..4 {
            assert!(w.deliver(bore, Fake(1, 1), Some(64)).is_none());
        }
        assert_eq!((count(&w.augers[&a].caught), count(&w.augers[&b].caught)), (2, 2));
        // Остановленный шнек не берёт ничего.
        w.augers.get_mut(&a).unwrap().works = false;
        assert!(w.deliver(bore, Fake(1, 1), Some(64)).is_none());
        assert_eq!((count(&w.augers[&a].caught), count(&w.augers[&b].caught)), (2, 3));
        w.augers.get_mut(&b).unwrap().works = false;
        assert_eq!(w.deliver(bore, Fake(1, 5), Some(64)).unwrap().1, 5);
        // Чужому буру раздавать некому.
        assert!(w.deliver([9, 9, 9], Fake(1, 1), Some(64)).is_some());
        w.leave(a, 1);
        w.leave(b, 1);
        assert!(w.groups.is_empty() && w.harvesters.is_empty());
    }

    #[test]
    fn wall_turns_with_the_auger() {
        let near = |p: Pos| (0..3).contains(&p[0]) && (0..2).contains(&p[1]) && (0..2).contains(&p[2]);
        let kind = |p: Pos| (near(p) && p != [1, 0, 0], near(p));
        assert_eq!(wall([0, 0, 0], Axis::Z, kind).len(), 5);
        assert_eq!(wall([0, 0, 0], Axis::X, kind).len(), 4);
        assert!(wall([5, 5, 5], Axis::X, kind).is_empty());
    }

    #[test]
    fn who_broke_it() {
        let (drill, saw) = ([0, 0, 0], [4, 0, 0]);
        let mut w = World::<Fake>::default();
        w.harvesters.extend([(drill, 1), (saw, 1)]);
        let at = |p: Pos| {
            Some(if p == drill { "create:mechanical_drill[facing=north]" } else if p == saw { "create:mechanical_saw[axis_along_first=false,facing=north]" } else { "minecraft:air" }.to_owned())
        };
        assert_eq!(w.culprit([0, 0, -1], "minecraft:stone", at), Some(drill));
        assert_eq!(w.culprit([0, 1, 0], "minecraft:stone", at), None);
        assert_eq!(w.culprit([4, 3, -1], "minecraft:oak_log[axis=y]", at), None);
        assert_eq!(w.culprit([4, 0, -1], "minecraft:oak_log[axis=y]", at), Some(saw));
        assert_eq!(w.culprit([4, 3, -1], "minecraft:oak_leaves[distance=1]", at), Some(saw));
        assert_eq!(w.culprit([4, 3, -1], "minecraft:torch", at), None);
        // На постройке бур узнаётся по точке мира.
        w.tips = vec![([100.6, 64.4, 0.5], drill)];
        assert_eq!(w.culprit([100, 64, 0], "minecraft:stone", at), Some(drill));
        assert_eq!(w.culprit([102, 64, 0], "minecraft:stone", at), None);
    }

    #[test]
    fn throughput() {
        assert_eq!(pace(-256.0), 0.125);
        let mut m = Meter::default();
        for _ in 0..10 {
            m.record(40);
        }
        assert!((m.rate(0) - 40.0).abs() < 1e-3 && (m.rate(1) - 2400.0).abs() < 0.1);
        assert_eq!((number(2.5), number(40.0), number(0.256)), ("2.5".into(), "40".into(), "0.26".into()));
    }

    #[test]
    fn data_covers_every_state() {
        for text in [include_str!("../data/physblock_aeronautics/horizon/block/auger_shaft.json"), include_str!("../data/physblock_aeronautics/horizon/block/auger_cog.json")] {
            for axis in ["x", "y", "z"] {
                for s in ["front", "middle", "end", "single"] {
                    assert!(text.contains(&format!("\"{axis},{s},true\"")) && text.contains(&format!("\"{axis},{s},false\"")));
                }
            }
        }
    }
}
