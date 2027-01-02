//! Горелка, паровой клапан и шары мира. Порт `HotAirBurnerBlock(Entity)`, `SteamVentBlock(Entity)`, `BlockEntityLiftingGasProvider` и
//! `BalloonMap` (Create Aeronautics, MIT).

use crate::balloon::{Balloon, Cells, Gas, Pos};
use mod_api::{
    BlockEntityPart, BlockEntityTickEvent, BlockEntityTickReply, BlockEntityTicksEvent, BlockEntityUpdateTagEvent, BlockFace, BlockPart, ClientHost, BlockState, BlockUpdateFlags, ClipBlock,
    ClipFluid, Compound, Host, InteractionResult, LevelRef, Registrar, ServerHost, SoundSource, Tag,
};
use physblock::api::bodies::{self, Bodies};
use physblock::api::{State, contraptions, display, goggles, heat, values, wrench};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::{LazyLock, Mutex};

const BURNER: &str = "physblock_aeronautics:adjustable_burner";
const VENT: &str = "physblock_aeronautics:steam_vent";
const TANKS: [&str; 2] = ["create:fluid_tank", "create:creative_fluid_tank"];
const AIRTIGHT: &str = "physblock_aeronautics:airtight";
/// `hot_air_burner_max`, `hot_air_burner_max_range`.
const BURNER_MAX: i32 = 500;
/// `steam_vent_hot_air_amount`.
const VENT_MAX: i32 = 5000;
const AMOUNT: &str = "ScrollValue";
const RANGE: f64 = 80.0;
/// Как часто источник ищет шар (`lazyTick`).
const SEARCH: u64 = 20;
/// Насколько далеко от шара блок ещё может его изменить.
const NEAR: i32 = 24;

pub fn register(r: &mut dyn Registrar) {
    let kind = r.block_entity_type(BURNER).blocks(&[BURNER]).build();
    let _ = r.block_entity_part(&kind, Burner);
    let kind = r.block_entity_type(VENT).blocks(&[VENT]).build();
    let _ = r.block_entity_part(&kind, Vent);
    heat::steam_consumer(VENT);
    contraptions::BlockRules::new().attached_to(|_, side| side == mod_api::Direction::Down).register(VENT);
    for id in [BURNER, VENT] {
        wrench::allow(id);
        display::choice(
            id,
            "aeronautics.display_source.lifting_gas.data",
            "GasDataSelection",
            &["aeronautics.display_source.lifting_gas.volume", "aeronautics.display_source.lifting_gas.total_lift"],
            |_, level, pos, chosen| {
                let worlds = lock(&AIR);
                let held = worlds.get(level.dimension_id()).and_then(|a| a.balloons.iter().find(|h| h.sources.contains(&pos)));
                Some(match held.map(|h| &h.balloon) {
                    None => "No Balloon above".into(),
                    Some(b) if chosen == 1 => crate::portable_engine::number(b.lift),
                    Some(b) => display_bar(b.filled + b.change, b.target, b.graph.capacity() as f64),
                })
            },
        );
        goggles::info(id, tooltip);
    }
    for (id, min, max, step, slot) in [(BURNER, 5, BURNER_MAX, 5, burner_slot as values::Slot), (VENT, 50, VENT_MAX, 50, vent_slot)] {
        values::Amount {
            key: AMOUNT,
        side_key: None,
            title: "aeronautics.scroll_option.hot_air_amount",
            row: "aeronautics.generic.hot_air",
            format: "aeronautics.unit.meter_cubed",
            min,
            max: values::Limit::Fixed(max),
            step,
            above: None,
            default: max,
            clipboard: "Hot Air",
            slot,
        }
        .register(id);
    }
    crate::gas_fx::register(r);
    bodies::on_tick(tick);
}

// ───────────────────────── шары мира ─────────────────────────

struct Source {
    gas: Gas,
    output: f64,
    /// Сигнал горелки, чьё пламя жжётся.
    fire: i32,
    /// Клетка под герметичным блоком над источником.
    cast: Option<Pos>,
    seen: u64,
    /// Газ, приехавший с блоком (сборка тела, загрузка мира).
    brought: [f64; 2],
    /// Только что появился: шар ищет сразу, не дожидаясь своей очереди.
    arrived: bool,
}

/// Пора ли источнику в клетке `x` искать шар. Приехавший с газом (участок высокой постройки
/// переносится на ходу) ищет сразу: секунда без подъёмной силы роняла бы дирижабль на пять метров.
fn searches(now: u64, x: i32, s: &mut Source) -> bool {
    let arrived = std::mem::take(&mut s.arrived) && s.brought.iter().any(|g| *g > 0.0);
    arrived || (now + x as u64).is_multiple_of(SEARCH)
}

struct Held {
    balloon: Balloon,
    sources: HashSet<Pos>,
}

#[derive(Default)]
struct Air {
    tick: u64,
    balloons: Vec<Held>,
    sources: HashMap<Pos, Source>,
    /// Порывы из пробоин: клетка, куда дует и сколько тиков осталось.
    gusts: Vec<(Pos, Pos, u32)>,
}

static AIR: LazyLock<Mutex<HashMap<String, Air>>> = LazyLock::new(Default::default);
type Change = (String, Pos, BlockState, BlockState);
static CHANGES: Mutex<Vec<Change>> = Mutex::new(Vec::new());

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn changed(dim: &str, pos: Pos, old: BlockState, new: BlockState) {
    if old != new && lock(&AIR).get(dim).is_some_and(|a| !a.balloons.is_empty()) {
        lock(&CHANGES).push((dim.to_owned(), pos, old, new));
    }
}

/// Блоки измерения глазами шара.
struct View<'a> {
    host: &'a dyn Host,
    level: LevelRef,
    height: (i32, i32),
    known: RefCell<HashMap<BlockState, (bool, bool)>>,
}

impl<'a> View<'a> {
    fn new(host: &'a dyn Host, level: LevelRef) -> View<'a> {
        View { host, level, height: level.height(host).unwrap_or((-64, 320)), known: Default::default() }
    }

    /// Герметичный, занятый.
    fn kind(&self, state: BlockState) -> (bool, bool) {
        *self.known.borrow_mut().entry(state).or_insert_with(|| {
            let text = self.host.block_state_string(state).unwrap_or_default();
            let id = State::new(&text).id();
            let air = matches!(id, "" | "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air");
            let tight = !air && self.host.block_key(id).and_then(|b| self.host.block_in_tag(b, AIRTIGHT)) == Some(true);
            (tight, !air)
        })
    }

    fn at(&self, p: Pos) -> (bool, bool) {
        self.level.block_state(self.host, p).map_or((false, false), |s| self.kind(s))
    }
}

impl Cells for View<'_> {
    fn airtight(&self, p: Pos) -> bool {
        self.at(p).0
    }
    fn solid(&self, p: Pos) -> bool {
        self.at(p).1
    }
    fn outside(&self, y: i32) -> bool {
        y < self.height.0 || y >= self.height.1
    }
}

/// Луч вверх от источника: клетка под первым блоком, если он герметичный.
fn cast(view: &View<'_>, pos: Pos) -> Option<Pos> {
    let from = [pos[0] as f64 + 0.5, pos[1] as f64 + 1.0, pos[2] as f64 + 0.5];
    let hit = view.level.clip(view.host, from, [from[0], from[1] + RANGE, from[2]], ClipBlock::Collider, ClipFluid::None)?;
    if hit.miss || !view.airtight(hit.block) {
        return None;
    }
    let n = match hit.face {
        BlockFace::Down => [0, -1, 0],
        BlockFace::Up => [0, 1, 0],
        BlockFace::North => [0, 0, -1],
        BlockFace::South => [0, 0, 1],
        BlockFace::West => [-1, 0, 0],
        BlockFace::East => [1, 0, 0],
        _ => return None,
    };
    Some([hit.block[0] + n[0], hit.block[1] + n[1], hit.block[2] + n[2]])
}

fn tick(host: &mut dyn ServerHost, bodies: &mut Bodies<'_>) {
    let mut worlds = lock(&AIR);
    let Some(air) = worlds.get_mut(bodies.dimension) else { return };
    air.tick += 1;
    let now = air.tick;
    air.sources.retain(|_, s| s.seen + 2 >= now);
    // Источники уехали вместе с телом: их газ теперь там.
    let sources = &air.sources;
    air.balloons.retain(|h| h.sources.is_empty() || h.sources.iter().any(|p| sources.contains_key(p)));
    for (p, s) in air.sources.iter().filter(|(_, s)| s.fire > 0) {
        burn(host, bodies.level, bodies, *p, s.fire);
    }
    let view = View::new(&*host, bodies.level);

    let mut mine = Vec::new();
    lock(&CHANGES).retain(|c| {
        let ours = c.0 == bodies.dimension;
        if ours {
            mine.push((c.1, view.kind(c.2), view.kind(c.3)));
        }
        !ours
    });
    let mut fresh = Vec::new();
    for (p, old, new) in mine {
        for h in air.balloons.iter_mut().filter(|h| h.balloon.near(p, NEAR)) {
            match (old.0, new.0) {
                (false, true) => h.balloon.airtight_added(&view),
                (true, false) => fresh.extend(h.balloon.airtight_removed(&view, p)),
                _ if old.1 != new.1 => h.balloon.solid_changed(p, new.1),
                _ => {}
            }
        }
    }

    for (p, d) in fresh {
        air.gusts.push((p, d, 6));
        crate::gas_fx::gust(host, bodies, p, d);
    }
    air.gusts.retain_mut(|(p, d, left)| {
        if let Some(b) = bodies.at_plot(*p)
            && let (Some(at), Some(dir)) = (bodies.to_world(b, p.map(|v| v as f64 + 0.5)), bodies.direction(b, d.map(f64::from)))
        {
            bodies.push(b, dir.map(|v| v * -3.0), at);
        }
        *left -= 1;
        *left > 0
    });
    let view = View::new(&*host, bodies.level);
    for h in &mut air.balloons {
        let casts: Vec<(Pos, Pos)> = h.sources.iter().filter_map(|p| Some((*p, air.sources.get(p).filter(|s| s.output > 0.0)?.cast?))).collect();
        if let Some((_, top)) = casts.iter().max_by_key(|(_, c)| c[1]) {
            h.balloon.move_controller(&view, *top);
        }
        h.sources = casts.into_iter().filter(|(_, c)| h.balloon.graph.contains(*c)).map(|(p, _)| p).collect();
        let mut output = [0.0; 2];
        for s in h.sources.iter().filter_map(|p| air.sources.get(p)) {
            output[s.gas as usize] += s.output;
        }
        h.balloon.tick(output);
    }
    air.balloons.retain(|h| h.balloon.valid());

    // Слившиеся шары: газ и источники переходят к тому, что остался.
    let mut i = 0;
    while i < air.balloons.len() {
        let into = (0..air.balloons.len()).find(|&j| j != i && air.balloons[i].balloon.graph.contains(air.balloons[j].balloon.controller));
        if let Some(j) = into {
            let gone = air.balloons.remove(i);
            let keep = &mut air.balloons[if j > i { j - 1 } else { j }];
            keep.sources.extend(gone.sources);
            keep.balloon.absorb(&gone.balloon);
        } else {
            i += 1;
        }
    }

    let held: HashSet<Pos> = air.balloons.iter().flat_map(|h| h.sources.iter().copied()).collect();
    for (p, s) in air.sources.iter_mut().filter(|(p, s)| s.output > 0.0 && !held.contains(*p)) {
        let Some(start) = s.cast else { continue };
        if let Some(h) = air.balloons.iter_mut().find(|h| h.balloon.graph.contains(start)) {
            h.sources.insert(*p);
            h.balloon.add_gas(std::mem::take(&mut s.brought));
        } else if searches(now, p[0], s)
            && let Some(mut balloon) = Balloon::new(&view, start)
        {
            balloon.add_gas(std::mem::take(&mut s.brought));
            let mut output = [0.0; 2];
            output[s.gas as usize] = s.output;
            balloon.tick(output);
            air.balloons.push(Held { balloon, sources: HashSet::from([*p]) });
        }
    }

    for h in &air.balloons {
        lift(bodies, &h.balloon);
    }
}

/// Подъёмная сила шара — на тело, на котором он стоит.
fn lift(bodies: &mut Bodies<'_>, b: &Balloon) {
    let Some((body, center)) = bodies.at_plot(b.controller).zip(b.center()) else { return };
    let (Some(at), Some(com)) = (bodies.to_world(body, center), bodies.center_of_mass(body).and_then(|c| bodies.to_plot(body, c))) else { return };
    let axes = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]].map(|a| bodies.direction(body, a).unwrap_or(a));
    // Вертикаль мира в осях тела.
    let up = axes.map(|a| a[1]);
    let pressure = bodies.air_pressure(at[1]);
    let slope = (bodies.air_pressure(at[1] + 0.1) - pressure) / 0.1;
    let Some((force, torque)) = b.force(com, up.map(|v| -v * bodies.gravity()), pressure, up.map(|v| v * slope)) else { return };
    let world = |v: [f64; 3]| std::array::from_fn(|k| (0..3).map(|i| axes[i][k] * v[i]).sum::<f64>() * bodies::TICK);
    if let Some(com) = bodies.center_of_mass(body) {
        crate::forces::record(bodies, body, crate::forces::Group::BalloonLift, at, world(force));
        bodies.push(body, world(force), com);
        bodies.twist(body, world(torque));
    }
}

// ───────────────────────── горелка ─────────────────────────

struct Burner;

/// Окошко на боку: (8, 5, `out`)/16 от лица, снизу — по центру грани.
fn side_slot(face: Pos, out: f64) -> Option<(Pos, [f64; 3])> {
    match face {
        [0, -1, 0] => Some((face, [0.5, 0.0, 0.5])),
        [0, _, 0] => None,
        [x, _, z] => Some((face, [0.5 + x as f64 * out, 5.0 / 16.0, 0.5 + z as f64 * out])),
    }
}

fn burner_slot(_: &State<'_>, face: Pos, _: [f64; 3]) -> Option<(Pos, [f64; 3])> {
    side_slot(face, 7.75 / 16.0)
}

/// Верх нижней ступени клапана тоже считается боком: ближайшим к прицелу.
fn vent_slot(_: &State<'_>, face: Pos, at: [f64; 3]) -> Option<(Pos, [f64; 3])> {
    let face = if face == [0, 1, 0] && at[1] < 0.9 {
        let (x, z) = (at[0] - 0.5, at[2] - 0.5);
        if x.abs() > z.abs() { [x.signum() as i32, 0, 0] } else { [0, 0, z.signum() as i32] }
    } else {
        face
    };
    side_slot(face, 5.75 / 16.0)
}

/// Стоящих в пламени жжёт (`entityInside`); на теле — тоже.
fn burn(host: &mut dyn ServerHost, level: LevelRef, bodies: &Bodies<'_>, pos: Pos, signal: i32) {
    let middle = [pos[0] as f64 + 0.5, pos[1] as f64 + 0.75, pos[2] as f64 + 0.5];
    let body = bodies.at_plot(pos);
    let Some(c) = body.map_or(Some(middle), |b| bodies.to_world(b, middle)) else { return };
    // Полуразмеры куба пламени по осям мира.
    let mut half = [0.0; 3];
    for axis in [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]] {
        let d = body.and_then(|b| bodies.direction(b, axis)).unwrap_or(axis);
        for i in 0..3 {
            half[i] += d[i].abs() * 5.0 / 16.0;
        }
    }
    let lo = [0, 1, 2].map(|i| c[i] - half[i]);
    let hi = [0, 1, 2].map(|i| c[i] + half[i]);
    for e in level.entities_in(&*host, lo, hi).unwrap_or_default() {
        if mod_api::LivingRef::new(e).health(&*host).is_some() && e.fire_immune(&*host) != Some(true) {
            e.hurt(host, "minecraft:in_fire", signal as f32 / 7.5, None, None);
        }
    }
}

const GAS: [&str; 2] = ["PbHotAir", "PbSteam"];
const ACTIVE: &str = "Active";
const INFO: [&str; 6] = ["Volume", "Filled", "Target", "Lift", "Output", "Height"];

fn double(data: &Compound, key: &str) -> f64 {
    match data.get(&key.into()) {
        Some(Tag::Double(v)) => f64::from_bits(*v),
        _ => 0.0,
    }
}

/// Источник за этот тик: сколько даёт и куда. Раз в секунду — поиск шара, доля газа в данные
/// блока и сведения для очков.
fn feed(host: &mut dyn ServerHost, level: LevelRef, e: &mut BlockEntityTickEvent<'_>, gas: Gas, output: f64, fire: i32) {
    let dim = host.dimension().to_owned();
    let mut worlds = lock(&AIR);
    let air = worlds.entry(dim).or_default();
    let old = air.sources.remove(&e.pos);
    let search = old.is_none() || air.tick.is_multiple_of(SEARCH);
    let at = match &old {
        _ if output <= 0.0 => None,
        Some(s) if !search && s.output > 0.0 => s.cast,
        _ => cast(&View::new(&*host, level), e.pos),
    };
    let arrived = old.as_ref().is_none_or(|s| s.arrived);
    let brought = old.map_or_else(|| GAS.map(|k| double(&e.entity.nbt, k)), |s| s.brought);
    air.sources.insert(e.pos, Source { gas, output, fire, cast: at, seen: air.tick, brought, arrived });
    if !search {
        return;
    }
    let mut info = [0.0; 6];
    // Пока газ не отдан шару, он остаётся в блоке.
    let mut share = brought;
    if let Some(h) = air.balloons.iter().find(|h| h.sources.contains(&e.pos)) {
        let b = &h.balloon;
        share = b.gas.map(|g| g.amount / h.sources.len() as f64);
        let height = b.center().map_or(0.0, |c| c[1]);
        info = [b.graph.capacity() as f64, b.filled, b.target, b.lift, output, height];
        if b.filled > 1.0 {
            crate::sky::earn(level.dimension_id(), e.pos, "head_in_the_clouds");
        }
    }
    drop(worlds);
    let mut changed = false;
    // `canOutputGas`: у клапана ещё и котёл должен работать.
    if int(&e.entity.nbt, ACTIVE) != Some((output > 0.0) as i32) {
        e.entity.nbt.insert(ACTIVE.into(), Tag::Int((output > 0.0) as i32));
        changed = true;
    }
    for (k, v) in GAS.into_iter().zip(share).chain(INFO.into_iter().zip(info)) {
        if (double(&e.entity.nbt, k) - v).abs() > 1e-3 {
            e.entity.nbt.insert(k.into(), Tag::Double(v.to_bits()));
            changed = true;
        }
    }
    if changed {
        *e.reply = BlockEntityTickReply::Changed;
        host.block_entity_sync(e.pos);
    }
}

/// Что видит клиент.
fn shown(nbt: &Compound) -> Compound {
    let mut out = Compound::new();
    for key in ["SignalStrength", AMOUNT, ACTIVE] {
        if let Some(v) = int(nbt, key) {
            out.insert(key.into(), Tag::Int(v));
        }
    }
    for key in INFO {
        out.insert(key.into(), Tag::Double(double(nbt, key).to_bits()));
    }
    out
}

/// `addBalloonGoggleInformation`.
fn tooltip(host: &dyn ClientHost, target: &goggles::Target<'_>, tip: &mut goggles::Tooltip<'_>) {
    let Some(data) = target.data(host) else { return };
    if int(&data, ACTIVE).unwrap_or(0) == 0 {
        return;
    }
    let tr = |key: &str| host.translate(key).unwrap_or_else(|| key.to_owned());
    let with = |key: &str, args: &[String]| args.iter().fold(tr(key), |s, a| s.replacen("%s", a, 1));
    let id = target.state.id();
    tip.title(format!("{}:", tr(&format!("block.aeronautics.{}", id.rsplit(':').next().unwrap_or(id)))));
    let [volume, filled, wanted, lift, output] = ["Volume", "Filled", "Target", "Lift", "Output"].map(|k| double(&data, k));
    if volume <= 0.0 {
        tip.value(tr("aeronautics.lifting_gas.no_suitable_balloon"), goggles::RED);
        return;
    }
    let row = |key: &str, args: &[String], value: String| {
        let text = with(key, args);
        let (a, b) = text.split_once("%s").map_or((text.clone(), String::new()), |(a, b)| (a.to_owned(), b.to_owned()));
        vec![(a, goggles::GRAY), (value, goggles::AQUA), (b, goggles::GRAY)]
    };
    let cubic = |v: String| with("aeronautics.unit.meter_cubed", &[v]);
    let gas = tr(if id == VENT { "aeronautics.lifting_gas.steam" } else { "aeronautics.lifting_gas.default" });
    tip.spans(1, row("aeronautics.lifting_gas.gas_output", &[gas], cubic(format!("{output:.2}"))));
    tip.blank();
    tip.title(tr("aeronautics.lifting_gas.balloon"));
    let mut fill = vec![(with("aeronautics.lifting_gas.fill", &[String::new()]), goggles::GRAY)];
    fill.extend(bar(filled / volume, wanted / volume));
    tip.spans(1, fill);
    tip.spans(1, row("aeronautics.lifting_gas.total_lift", &[], with("aeronautics.unit.kpg", &[format!("{lift:.2}")])));
    tip.spans(1, row("aeronautics.lifting_gas.balloon_volume", &[], cubic(format!("{volume:.0}"))));
}

/// `GasDisplaySource.barComponent`: пятнадцать клеток табло — заполнено, осталось до цели (саму цель не считают).
fn display_bar(filled: f64, target: f64, capacity: f64) -> String {
    const TOTAL: f64 = 15.0;
    let cells = |v: f64| if capacity > 0.0 { (TOTAL * v / capacity).ceil() as i32 } else { 0 };
    let (amount, target) = (cells(filled).clamp(0, TOTAL as i32), cells(target));
    let lower = amount.min(target - 1);
    let part = |n: i32, c: &str, color: &str| format!("{{\"text\":\"{}\",\"color\":\"{color}\"}}", c.repeat(n.max(0) as usize));
    format!("[\"\",{},{}]", part(lower, "█", "dark_aqua"), part(target - lower - 1, "▒", "dark_gray"))
}

/// `barComponent`: 30 чёрточек, золотая — цель.
fn bar(filled: f64, target: f64) -> Vec<(String, u32)> {
    const TOTAL: i32 = 30;
    const DARK_AQUA: u32 = 0xFF00_AAAA;
    let amount = ((TOTAL as f64 * filled).ceil() as i32).clamp(0, TOTAL);
    let target = (TOTAL as f64 * target).ceil() as i32;
    let (lower, upper) = (amount.min(target - 1), (amount - target).max(0));
    [
        (lower, DARK_AQUA),
        (target - lower - 1, goggles::DARK_GRAY),
        ((target != 0) as i32, goggles::GOLD),
        (upper, DARK_AQUA),
        (TOTAL - target - upper, goggles::DARK_GRAY),
    ]
    .into_iter()
    .filter(|(n, _)| *n > 0)
    .map(|(n, c)| ("|".repeat(n as usize), c))
    .collect()
}

pub fn int(data: &Compound, key: &str) -> Option<i32> {
    match data.get(&key.into()) {
        Some(Tag::Int(v)) => Some(*v),
        _ => None,
    }
}

#[mod_api::horizon_part]
impl BlockEntityPart for Burner {
    fn block_entity_ticks(&self, _host: &dyn Host, e: &mut BlockEntityTicksEvent<'_>) {
        e.ticks = true;
    }

    fn block_entity_tick(&self, host: &mut dyn ServerHost, e: &mut BlockEntityTickEvent<'_>) {
        *e.reply = BlockEntityTickReply::Unchanged;
        let dim = host.dimension().to_owned();
        let Some(level) = host.level(&dim) else { return };
        let signal = level.best_neighbor_signal(&*host, e.pos).unwrap_or(0);
        let before = int(&e.entity.nbt, "SignalStrength").unwrap_or(0);
        if signal != before {
            let at = e.pos.map(|v| v as f64 + 0.5);
            let (a, b) = (crate::gas_fx::rand() as f32, crate::gas_fx::rand() as f32);
            if before == 0 {
                level.play_sound(host, "minecraft:item.firecharge.use", at, SoundSource::Blocks, 0.125 + a * 0.125, 0.75 - b * 0.25);
            } else if signal == 0 {
                level.play_sound(host, "minecraft:block.fire.extinguish", at, SoundSource::Blocks, 0.125 + a * 0.125, 1.1 - b * 0.2);
            }
            e.entity.nbt.insert("SignalStrength".into(), Tag::Int(signal));
            let text = level.block_state(&*host, e.pos).and_then(|s| host.block_state_string(s)).unwrap_or_default();
            if let Some(id) = host.block_state_id(&State::new(&text).with("powered", if signal > 0 { "true" } else { "false" })) {
                let _ = level.set_block(host, e.pos, id, BlockUpdateFlags::CLIENTS);
            }
            *e.reply = BlockEntityTickReply::Changed;
            host.block_entity_sync(e.pos);
        }
        let amount = int(&e.entity.nbt, AMOUNT).unwrap_or(BURNER_MAX);
        feed(host, level, e, Gas::HotAir, (amount * signal) as f64 / 15.0, signal);
    }

    fn block_entity_update_tag(&self, e: &mut BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        Some(shown(&e.entity.nbt))
    }

    fn block_entity_client_ticks(&self, _: &dyn ClientHost, e: &mut mod_api::BlockEntityClientTicksEvent<'_>) {
        e.ticks = true;
    }

    fn block_entity_client_tick(&self, host: &mut dyn ClientHost, e: &mut mod_api::BlockEntityClientTickEvent<'_>) {
        crate::gas_fx::burner_tick(host, e);
    }

    fn block_entity_submit(&self, host: &dyn ClientHost, e: &mut mod_api::BlockEntitySubmitEvent<'_>) {
        crate::gas_fx::burner_draw(host, e);
    }
}

#[mod_api::horizon_part]
impl BlockPart for Burner {
    /// Угольный блок или основа огня душ меняют пламя.
    fn use_item_on(&self, host: &mut dyn ServerHost, e: &mut mod_api::UseItemOnEvent<'_>) -> Option<InteractionResult> {
        let item = e.click.stack?.item().id(&*host).to_string();
        let (variant, sound) = match item.as_str() {
            "minecraft:coal_block" => ("fire", "minecraft:block.netherrack.place"),
            "minecraft:soul_sand" | "minecraft:soul_soil" => ("soulful", "minecraft:block.soul_sand.place"),
            _ => return None,
        };
        let text = host.block_state_string(e.state)?;
        let state = State::new(&text);
        if state.get("variant") == Some(variant) {
            return None;
        }
        let id = host.block_state_id(&state.with("variant", variant))?;
        let level = host.player(e.click.player)?.entity().level(&*host)?;
        let _ = level.set_block(host, e.click.pos, id, BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS);
        level.play_sound(host, sound, e.click.pos.map(|v| v as f64 + 0.5), SoundSource::Blocks, 1.0, 1.0);
        Some(InteractionResult::SuccessServer)
    }
}

// ───────────────────────── паровой клапан ─────────────────────────

struct Vent;

/// Клапаны на одном котле, стоящие рядом, открываются по самому сильному сигналу.
fn shared_signal(host: &dyn Host, level: LevelRef, start: Pos) -> i32 {
    let is = |p: Pos, ids: &[&str]| level.block_state(host, p).and_then(|s| host.block_state_string(s)).is_some_and(|s| ids.contains(&State::new(&s).id()));
    let under = |p: Pos| heat::boiler_base(host, level, [p[0], p[1] - 1, p[2]]);
    let boiler = under(start);
    let (mut stack, mut seen, mut best) = (vec![start], HashSet::from([start]), 0);
    while let Some(p) = stack.pop() {
        best = best.max(level.best_neighbor_signal(host, p).unwrap_or(0));
        for d in [[1, 0], [-1, 0], [0, 1], [0, -1]] {
            let n = [p[0] + d[0], p[1], p[2] + d[1]];
            if is(n, &[VENT]) && boiler.is_some() && under(n) == boiler && seen.insert(n) {
                stack.push(n);
            }
        }
    }
    best
}

#[mod_api::horizon_part]
impl BlockEntityPart for Vent {
    fn block_entity_ticks(&self, _host: &dyn Host, e: &mut BlockEntityTicksEvent<'_>) {
        e.ticks = true;
    }

    fn block_entity_tick(&self, host: &mut dyn ServerHost, e: &mut BlockEntityTickEvent<'_>) {
        *e.reply = BlockEntityTickReply::Unchanged;
        let dim = host.dimension().to_owned();
        let Some(level) = host.level(&dim) else { return };
        let raw = level.best_neighbor_signal(&*host, e.pos).unwrap_or(0);
        let text = level.block_state(&*host, e.pos).and_then(|s| host.block_state_string(s)).unwrap_or_default();
        let state = State::new(&text);
        if state.is("powered") != (raw > 0)
            && let Some(id) = host.block_state_id(&state.with("powered", if raw > 0 { "true" } else { "false" }))
        {
            let _ = level.set_block(host, e.pos, id, BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS);
        }
        let signal = shared_signal(&*host, level, e.pos);
        let before = int(&e.entity.nbt, "SignalStrength").unwrap_or(0);
        if signal != before {
            let at = e.pos.map(|v| v as f64 + 0.5);
            let a = crate::gas_fx::rand() as f32;
            if before == 0 {
                level.play_sound(host, "aeronautics:block.steam_vent.open", at, SoundSource::Blocks, 0.25, 1.1 - a * 0.2);
            } else if signal == 0 {
                level.play_sound(host, "aeronautics:block.steam_vent.close", at, SoundSource::Blocks, 0.5, 0.7 - a * 0.2);
            }
            e.entity.nbt.insert("SignalStrength".into(), Tag::Int(signal));
            *e.reply = BlockEntityTickReply::Changed;
            host.block_entity_sync(e.pos);
        }
        let amount = int(&e.entity.nbt, AMOUNT).unwrap_or(VENT_MAX);
        let steam = heat::boiler_efficiency(&*host, level, [e.pos[0], e.pos[1] - 1, e.pos[2]]);
        feed(host, level, e, Gas::Steam, amount as f64 * steam * signal as f64 / 15.0, 0);
    }

    fn block_entity_update_tag(&self, e: &mut BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        Some(shown(&e.entity.nbt))
    }

    fn block_entity_client_ticks(&self, _: &dyn ClientHost, e: &mut mod_api::BlockEntityClientTicksEvent<'_>) {
        e.ticks = true;
    }

    fn block_entity_client_tick(&self, host: &mut dyn ClientHost, e: &mut mod_api::BlockEntityClientTickEvent<'_>) {
        crate::gas_fx::vent_tick(host, e);
    }

    fn block_entity_submit(&self, host: &dyn ClientHost, e: &mut mod_api::BlockEntitySubmitEvent<'_>) {
        crate::gas_fx::vent_draw(host, e);
    }
}

#[mod_api::horizon_part]
impl BlockPart for Vent {
    /// `SteamEngineBlock.canAttach`: только на баке.
    fn can_survive(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::CanSurviveEvent) -> Option<bool> {
        let below = level.block_state([e.pos.x, e.pos.y - 1, e.pos.z]);
        Some(below.and_then(|b| level.state_string(b)).is_some_and(|s| TANKS.contains(&State::new(&s).id())))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_bar_leaves_the_goal_out() {
        let blocks = |f, t| {
            let s = display_bar(f, t, 30.0);
            ["█", "▒"].map(|c| s.matches(c).count())
        };
        assert_eq!(blocks(0.0, 0.0), [0, 0]);
        assert_eq!(blocks(0.0, 30.0), [0, 14]);
        assert_eq!(blocks(15.0, 30.0), [8, 6]);
        assert_eq!(blocks(30.0, 30.0), [14, 0]);
        assert_eq!(blocks(30.0, 10.0), [4, 0]);
        assert!(display_bar(1.0, 1.0, 0.0).contains("dark_aqua"));
    }

    #[test]
    fn source_with_gas_finds_its_balloon_at_once() {
        let source = |gas: f64| Source { gas: Gas::HotAir, output: 1.0, fire: 0, cast: None, seen: 0, brought: [gas, 0.0], arrived: true };
        let (mut moved, mut new) = (source(5.0), source(0.0));
        assert!(searches(3, 0, &mut moved) && !searches(4, 0, &mut moved) && searches(20, 0, &mut moved));
        assert!(!searches(3, 0, &mut new) && searches(20, 0, &mut new));
    }

    #[test]
    fn bar_is_always_thirty_wide() {
        for (f, t) in [(0.0, 0.0), (0.0, 1.0), (0.5, 1.0), (1.0, 0.2), (1.0, 1.0), (0.3, 0.3)] {
            assert_eq!(bar(f, t).iter().map(|(s, _)| s.len()).sum::<usize>(), 30, "{f} {t}");
        }
    }
}
