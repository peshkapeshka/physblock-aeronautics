//! Пусковая установка вантуза: серверная часть. Два выстрела — два вантуза на верёвке; когда оба
//! прилипли, постройки под ними тянет друг к другу. Рисование и руки — `plunger_client.rs`.
//!
//! Перенесено из Simulated (MIT): `content/items/plunger_launcher/PlungerLauncherItem`,
//! `content/entities/launched_plunger/{LaunchedPlungerEntity,LaunchedPlungerServerHandler}`,
//! `config/server/items/SimEquipment`; расход воздуха и ствол — по образцу `BacktankUtil` и
//! `ShootableGadgetItemMethods` Create (MIT).
//!
//! Сущности у вантуза нет: оригинал и сам убирает его при загрузке мира, поэтому полёт считается
//! здесь и рассылается игрокам.

use crate::anchor::{self, Q, V};
use crate::linked_typewriter::lock;
use crate::physics_staff::{cell, halves, point, whole};
use crate::spring::{self, side_of};
use mod_api::{
    ClientHost, Compound, Direction, EquipmentSlot, Flow, Hand, Host, HostSide, HostTransaction, Identifier, InteractionResult, ItemPlace, ItemStack, LivingRef, PayloadCodec, PayloadId, PlayerRef, Registrar, ServerHost,
    SoundSource, StatType, Tag, Text, ToClient, ToServer, text,
};
use physblock::api::bodies::{self, Bodies, TICK};
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, OnceLock};

type Pos = [i32; 3];

pub const ID: &str = "physblock_aeronautics:plunger_launcher";
/// `AllDataComponents.SHAPER_SWAP`: очередь второй установки.
const SWAP: &str = "create:shaper_swap";
/// `maxPlungerLauncherShots`, `maxPlungerLauncherRange`.
const SHOTS: i32 = 100;
const RANGE: f64 = 64.0;
/// `airInBacktank`, `enchantedBacktankCapacity`.
const AIR: i32 = 900;
const CAPACITY: i32 = 300;
/// Дальше этого прицел не ищет блок.
const SIGHT: f64 = 48.0;
/// Верёвка крепится на таком расстоянии от прилипшего края.
pub const STEM: f64 = 0.6;
/// Половина коробки вантуза, по которой попадает удар.
pub const HALF: f64 = 0.25;
/// Раз во сколько тиков список повторяется для вновь пришедших.
const REPEAT: u32 = 20;

/// Прилипший вантуз: клетка и грань блока, на постройке — в сетке её участка.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stuck {
    pub cell: Pos,
    pub face: Direction,
}

#[derive(Clone, Debug, PartialEq)]
struct Plunger {
    id: i32,
    owner: u128,
    first: bool,
    other: Option<i32>,
    /// Место: у прилипшего к постройке — на её участке, иначе в мире.
    at: V,
    speed: V,
    stuck: Option<Stuck>,
    age: i32,
    held: i32,
}

/// То же для игроков. `flags`: 1 — первый в паре, 2 — прилип; `face` — номер стороны.
#[derive(Clone, Debug, Default, PartialEq, PayloadCodec)]
pub struct Shown {
    pub id: i32,
    pub other: i32,
    pub flags: u8,
    pub face: u8,
    pub age: i32,
    pub held: i32,
    pub owner: Vec<i64>,
    pub at: Vec<f64>,
    pub speed: Vec<f64>,
}

#[derive(Clone, Debug, Default, PartialEq, PayloadCodec)]
pub struct News {
    pub list: Vec<Shown>,
}

/// Стрелку: отдача и воздух из ствола (`PlungerLauncherShootPacket`).
#[derive(Clone, Debug, PartialEq, PayloadCodec)]
pub struct Shot {
    pub main: bool,
    pub linked: bool,
}

/// От игрока: сбить вантуз ударом.
#[derive(Clone, Debug, PartialEq, PayloadCodec)]
pub struct Knock {
    pub id: i32,
}

static NEWS: OnceLock<ToClient<News>> = OnceLock::new();
static SHOT: OnceLock<ToClient<Shot>> = OnceLock::new();
static KNOCK: OnceLock<ToServer<Knock>> = OnceLock::new();

enum Order {
    Fire(PlayerRef, Hand),
    Clear(PlayerRef),
    Knock(PlayerRef, i32),
}

static INBOX: Mutex<Vec<Order>> = Mutex::new(Vec::new());

#[derive(Default)]
struct World {
    list: Vec<Plunger>,
    changed: bool,
    ticks: u32,
}

static WORLDS: LazyLock<Mutex<HashMap<String, World>>> = LazyLock::new(Default::default);
static NEXT: Mutex<i32> = Mutex::new(0);

pub fn register(r: &mut dyn Registrar) {
    let key = r.item_key(ID);
    r.item_part(key, Part);
    let mut payloads = r.payload_handlers();
    let mut view = payloads.registrar("1");
    let token = view.play_to_client_typed::<News>(PayloadId("physblock_aeronautics:plungers".into()), |msg, _| {
        crate::plunger_client::news(msg);
        Ok(())
    });
    let _ = NEWS.set(token);
    let token = view.play_to_client_typed::<Shot>(PayloadId("physblock_aeronautics:plunger_shot".into()), |msg, _| {
        crate::plunger_client::shot(msg);
        Ok(())
    });
    let _ = SHOT.set(token);
    let token = view.play_to_server_typed::<Knock>(PayloadId("physblock_aeronautics:plunger_knock".into()), |msg, cx| {
        let player = cx.player().map_err(|e| format!("{e:?}"))?;
        lock(&INBOX).push(Order::Knock(player, msg.id));
        Ok(())
    });
    let _ = KNOCK.set(token);
    physblock::api::clicks::no_mining(ID, false);
    bodies::on_tick(tick);
    bodies::on_moved(|dim, cells| {
        if let Some(w) = lock(&WORLDS).get_mut(dim)
            && moved(&mut w.list, cells)
        {
            w.changed = true;
        }
    });
}

pub fn unload(dim: &str) {
    lock(&WORLDS).remove(dim);
}

pub fn knock(host: &mut dyn ClientHost, id: i32) {
    if let Some(token) = KNOCK.get() {
        let _ = token.send(host, &Knock { id });
    }
}

// ───────────────────────── предмет ─────────────────────────

pub fn is_launcher(host: &dyn Host, stack: Option<&ItemStack>) -> bool {
    stack.is_some_and(|s| s.count() > 0 && s.item().id(host) == ID)
}

pub fn hand_of(host: &dyn Host, player: PlayerRef, hand: Hand) -> Option<ItemStack> {
    LivingRef::new(player.entity()).hand_item(host, hand).filter(|s| is_launcher(host, Some(s)))
}

fn other(hand: Hand) -> Hand {
    if hand == Hand::Main { Hand::Off } else { Hand::Main }
}

fn own(stack: &ItemStack, key: &str) -> Option<Tag> {
    stack.components().and_then(|c| c.as_nbt().get(&key.into()).cloned())
}

fn mark(stack: &mut ItemStack, swap: bool) {
    let mut c = stack.components().map(|c| c.as_nbt().clone()).unwrap_or_default();
    if swap {
        c.insert(SWAP.into(), Tag::Compound(Compound::new()));
    } else {
        c.remove(&SWAP.into());
    }
    let _ = stack.set_components(c);
}

/// `ShootableGadgetItemMethods.shouldSwap`: с двумя установками стреляют по очереди.
fn should_swap(host: &mut dyn ServerHost, player: PlayerRef, hand: Hand, held: &ItemStack) -> bool {
    let living = LivingRef::new(player.entity());
    let main = hand == Hand::Main;
    let swap = own(held, SWAP).is_some();
    let second = hand_of(&*host, player, other(hand));
    if main && swap && second.is_some() {
        return true;
    }
    if main != swap && (!main || second.is_some()) {
        let mut stack = held.clone();
        mark(&mut stack, main);
        let _ = living.set_hand_item(host, hand, Some(stack));
    }
    if let Some(mut main_stack) = second.filter(|_| !main)
        && own(&main_stack, SWAP).is_some()
    {
        mark(&mut main_stack, false);
        let _ = living.set_hand_item(host, Hand::Main, Some(main_stack));
    }
    false
}

/// Пауза в тиках: пара перезаряжается дольше, две установки — в полтора раза быстрее.
fn pause(linking: bool, both: bool) -> i32 {
    let ticks = if linking { 16 } else { 4 };
    if both { ticks * 2 / 3 } else { ticks }
}

/// Есть ли у игрока вантуз, который ждёт пару; учитываются и выстрелы этого же тика.
fn waiting(who: u128) -> bool {
    let worlds = lock(&WORLDS);
    let flying = worlds.values().flat_map(|w| &w.list).filter(|p| p.owner == who && p.other.is_none()).count();
    let queued = lock(&INBOX).iter().filter(|o| matches!(o, Order::Fire(p, _) if p.uuid() == who)).count();
    (flying + queued) % 2 == 1
}

struct Part;

#[mod_api::horizon_part]
impl mod_api::ItemPart for Part {
    fn use_item(&self, host: HostSide, e: &mut mod_api::UseItemEvent<'_>) -> Option<InteractionResult> {
        match host {
            HostSide::Client(h) => {
                let player = h.local_player()?;
                if e.hand == Hand::Main && own(e.stack, SWAP).is_some() && hand_of(&*h, player, Hand::Off).is_some() {
                    return Some(InteractionResult::Fail);
                }
                crate::plunger_client::keep_still(&*h, e.hand);
                Some(InteractionResult::Success)
            }
            HostSide::Server(h) => {
                let player = h.player(e.player)?;
                if should_swap(h, player, e.hand, e.stack) {
                    return Some(InteractionResult::Fail);
                }
                if player.entity().is_shift_key_down(&*h) == Some(true) {
                    lock(&INBOX).push(Order::Clear(player));
                    let mut style = text::TextStyle::default();
                    style.color = Some("#aaaaaa".into());
                    let text = Text::translate("simulated.plunger_launcher.clear_plungers", Vec::new()).with_style(style);
                    let _ = player.action_bar(h, text);
                    return Some(InteractionResult::Success);
                }
                let linking = waiting(player.uuid());
                lock(&INBOX).push(Order::Fire(player, e.hand));
                let both = hand_of(&*h, player, other(e.hand)).is_some();
                let group = h.item_cooldown_group(e.stack);
                let _ = player.set_item_cooldown(h, &group, pause(linking, both));
                let _ = player.award_stat(h, StatType::Used, ID, 1);
                if let Some(token) = SHOT.get() {
                    let _ = token.send(h, player, &Shot { main: e.hand == Hand::Main, linked: linking });
                }
                if !breathe(h, player) {
                    let slot = if e.hand == Hand::Main { EquipmentSlot::MainHand } else { EquipmentSlot::OffHand };
                    let _ = LivingRef::new(player.entity()).hurt_and_break(h, slot, 1);
                }
                Some(InteractionResult::Success)
            }
        }
    }

    /// `onEntitySwing` → правда: рука не машет.
    fn on_entity_swing(&self, _: HostSide, _: &mut mod_api::OnEntitySwingEvent<'_>) -> Flow {
        Flow::Cancel
    }

    fn should_cause_reequip_animation(&self, host: &dyn ClientHost, e: &mut mod_api::ShouldCauseReequipAnimationEvent<'_>) {
        let same = e.old.is_some_and(|o| o.item().id(host) == e.stack.item().id(host));
        e.reequip = e.slot_changed || !same;
    }

    /// Пока за спиной баллон с воздухом, полоса показывает его, а не прочность.
    fn item_bar(&self, host: &dyn ClientHost, e: &mut mod_api::ItemBarEvent<'_>) {
        let Some(player) = host.local_player() else { return };
        let tanks: Vec<i32> = tanks(host, player).iter().map(|(_, s)| bar(air(s), max_air(s))).collect();
        if !tanks.is_empty() {
            *e.bar = Some(((tanks.iter().sum::<i32>() as f32 / tanks.len() as f32).round() as i32, 0xEFEFEF));
        }
    }
}

// ───────────────────────── воздух ─────────────────────────

/// Настоящее имя запаса у Create и то, что пишут старые сохранения physblock.
const AIRS: [&str; 2] = ["create:banktank_air", "create:backtank_air"];
const ARMOR: [(EquipmentSlot, i32); 4] = [(EquipmentSlot::Feet, 100), (EquipmentSlot::Legs, 101), (EquipmentSlot::Chest, 102), (EquipmentSlot::Head, 103)];

fn number(t: &Tag) -> Option<i32> {
    match t {
        Tag::Int(v) => Some(*v),
        Tag::Short(v) => Some(i32::from(*v)),
        Tag::Byte(v) => Some(i32::from(*v)),
        _ => None,
    }
}

fn read_air(c: &Compound) -> i32 {
    AIRS.iter().find_map(|k| c.get(&(*k).into()).and_then(number)).unwrap_or(0).max(0)
}

fn air(stack: &ItemStack) -> i32 {
    stack.components().map_or(0, |c| read_air(c.as_nbt()))
}

fn capacity(c: &Compound) -> i32 {
    let Some(Tag::Compound(e)) = c.get(&"minecraft:enchantments".into()) else { return 0 };
    let levels = match e.get(&"levels".into()) {
        Some(Tag::Compound(l)) => l,
        _ => e,
    };
    levels.get(&"create:capacity".into()).and_then(number).unwrap_or(0)
}

fn max_air(stack: &ItemStack) -> i32 {
    AIR + CAPACITY * stack.components().map_or(0, |c| capacity(c.as_nbt()))
}

fn bar(air: i32, max: i32) -> i32 {
    (13.0 * (air as f32 / max as f32).clamp(0.0, 1.0)).round() as i32
}

/// `BacktankUtil.getAllWithAir`: надетые баллоны с воздухом, сначала самые пустые.
fn tanks(host: &dyn Host, player: PlayerRef) -> Vec<(i32, ItemStack)> {
    let Some(tag) = Identifier::parse("create:pressurized_air_sources").ok().and_then(|id| host.tags().key(&id)) else { return Vec::new() };
    let living = LivingRef::new(player.entity());
    let mut all: Vec<_> = ARMOR
        .iter()
        .filter_map(|(slot, number)| Some((*number, living.equipment(host, *slot)?)))
        .filter(|(_, s)| host.tags().is_in_tag(s.item(), tag).unwrap_or(false) && air(s) > 0)
        .collect();
    all.sort_by_key(|(_, s)| air(s).min(max_air(s)));
    all
}

/// `BacktankUtil.canAbsorbDamage`: правда — выстрел оплачен воздухом или бесплатен.
fn breathe(host: &mut dyn ServerHost, player: PlayerRef) -> bool {
    if player.is_creative(&*host) == Some(true) {
        return true;
    }
    let Some((slot, stack)) = tanks(&*host, player).into_iter().next() else { return false };
    let (max, now) = (max_air(&stack), air(&stack).min(max_air(&stack)));
    let left = (now - (AIR / SHOTS).max(1)).max(0);
    let place = ItemPlace::PlayerSlot { player: player.uuid(), slot };
    let done = host.transaction(|h, tx| {
        let wrote = place.edit(h, tx, |live| {
            let mut c = live.components().map(|c| c.as_nbt().clone()).unwrap_or_default();
            c.remove(&AIRS[1].into());
            c.insert(AIRS[0].into(), Tag::Int(left));
            let _ = live.set_components(c);
        });
        if wrote { Ok::<(), ()>(()) } else { Err(()) }
    });
    if done.is_err() {
        return false;
    }
    for (limit, key, color) in [(max as f32 / 10.0, "low", "gold"), (1.0, "depleted", "red")] {
        if crossed(now, left, limit) {
            warn(host, player, key, color);
        }
    }
    true
}

fn crossed(before: i32, after: i32, limit: f32) -> bool {
    after as f32 <= limit && before as f32 > limit
}

/// `BacktankUtil.sendWarning`.
fn warn(host: &mut dyn ServerHost, player: PlayerRef, key: &str, color: &str) {
    let ent = player.entity();
    if let (Some(level), Some(at)) = (ent.level(&*host), ent.position(&*host)) {
        let _ = level.play_sound(host, "create:deny", at, SoundSource::Players, 1.0, 0.625);
        let _ = level.play_sound(host, "create:steam", at, SoundSource::Neutral, 0.5, 0.5);
    }
    let h = format!("{:032x}", player.uuid());
    let who = [&h[..8], &h[8..12], &h[12..16], &h[16..20], &h[20..]].join("-");
    for line in [
        format!("title {who} times 10 40 10"),
        format!("title {who} subtitle [{{\"text\":\"\u{26A0} \",\"color\":\"{color}\"}},{{\"translate\":\"create.backtank.{key}\",\"color\":\"gray\"}}]"),
        format!("title {who} title \"\""),
    ] {
        let _ = host.commands().run_command(&line);
    }
}

// ───────────────────────── полёт ─────────────────────────

/// `getGunBarrelVec`: точка у ствола. Правую руку сервер считает основной, как Create.
pub fn barrel(eye: V, yaw: f64, pitch: f64, main: bool, v: V) -> V {
    let (yaw, pitch) = (-yaw.to_radians(), -pitch.to_radians());
    let p = [if main { -v[0] } else { v[0] }, v[1], v[2]];
    let (s, c) = pitch.sin_cos();
    let p = [p[0], p[1] * c + p[2] * s, p[2] * c - p[1] * s];
    let (s, c) = yaw.sin_cos();
    anchor::add(eye, [p[0] * c + p[2] * s, p[1], p[2] * c - p[0] * s], 1.0)
}

/// Скорость следующего тика: сопротивление воздуха или воды, потом тяжесть (`ThrowableProjectile`).
fn slowed(speed: V, water: bool) -> V {
    let v = anchor::times(speed, if water { 0.8 } else { 0.99 });
    [v[0], v[1] - 0.03, v[2]]
}

/// Куда встаёт вантуз, попав в точку `hit`: чуть не доходя до неё.
fn landing(from: V, hit: V) -> V {
    let way = anchor::add(hit, from, -1.0);
    let long = anchor::length(way);
    if long > 1.0e-9 { anchor::add(hit, way, -0.05 / long) } else { hit }
}

fn normal(d: Direction) -> V {
    spring::step(d).map(f64::from)
}

fn water(host: &dyn Host, b: &Bodies<'_>, at: V) -> bool {
    b.level.block_state(host, cell(at)).and_then(|s| host.block_state_string(s)).is_some_and(|s| s.starts_with("minecraft:water") || s.contains("waterlogged=true"))
}

/// Постройка под прилипшим вантузом.
fn body_of(b: &Bodies<'_>, p: &Plunger) -> Option<u64> {
    p.stuck.and_then(|s| b.at_plot(s.cell))
}

fn in_world(b: &Bodies<'_>, p: &Plunger, at: V) -> V {
    body_of(b, p).and_then(|id| b.to_world(id, at)).unwrap_or(at)
}

/// Где привязана верёвка, в той же сетке, что и место вантуза.
fn knot(p: &Plunger) -> V {
    p.stuck.map_or(p.at, |s| anchor::add(p.at, normal(s.face), STEM))
}

// ───────────────────────── тяга ─────────────────────────

/// `physicsTick`: толчок за тик к другому концу. `ease` — наибольшая обратная масса вдоль тяги.
fn tug(way: V, ease: f64) -> V {
    let long = anchor::length(way);
    if long * 40.0 < 0.001 || !(ease > 0.0) {
        return [0.0; 3];
    }
    anchor::times(way, long.min(12.0) / long * 40.0 * 0.07 * TICK / ease)
}

/// Мотор без жёсткости: гасит взаимную скорость. `ease` — сколько скорости даёт единичный толчок.
fn brake(speed: V, damping: f64, ease: f64) -> V {
    anchor::times(speed, -damping * TICK / (1.0 + damping * TICK * ease))
}

fn unit(v: V) -> Option<V> {
    let long = anchor::length(v);
    (long > 1.0e-9).then(|| anchor::times(v, 1.0 / long))
}

fn pull(b: &mut Bodies<'_>, one: &Plunger, two: &Plunger) {
    let (Some(_), Some(_)) = (one.stuck, two.stuck) else { return };
    let ids = [body_of(b, one), body_of(b, two)];
    if ids[0] == ids[1] {
        return;
    }
    let at = [in_world(b, one, knot(one)), in_world(b, two, knot(two))];
    let way = anchor::add(at[1], at[0], -1.0);
    let ease = |b: &Bodies<'_>, dir: V| [0, 1].map(|i| ids[i].map_or(0.0, |id| b.inverse_mass(id, at[i], dir)));
    if let Some(dir) = unit(way) {
        let [x, y] = ease(b, dir);
        let j = tug(way, x.max(y));
        for (i, sign) in [(0, 1.0), (1, -1.0)] {
            if let Some(id) = ids[i] {
                b.push(id, anchor::times(j, sign), at[i]);
            }
        }
    }
    let speed = [0, 1].map(|i| ids[i].map_or([0.0; 3], |id| b.velocity(id, at[i])));
    let speed = anchor::add(speed[0], speed[1], -1.0);
    if let Some(dir) = unit(speed) {
        let j = brake(speed, 1.0, ease(b, dir).iter().sum());
        for (i, sign) in [(0, 1.0), (1, -1.0)] {
            if let Some(id) = ids[i] {
                b.push(id, anchor::times(j, sign), at[i]);
            }
        }
    }
    let spin = ids.map(|id| id.map_or([0.0; 3], |id| b.angular_velocity(id)));
    let spin = anchor::add(spin[0], spin[1], -1.0);
    if let Some(dir) = unit(spin) {
        let ease: f64 = ids.iter().flatten().map(|id| b.inverse_inertia(*id, dir)).sum();
        let j = brake(spin, 0.25, ease);
        for (i, sign) in [(0, 1.0), (1, -1.0)] {
            if let Some(id) = ids[i] {
                b.twist(id, anchor::times(j, sign));
            }
        }
    }
}

// ───────────────────────── переезд блоков ─────────────────────────

const AXES: [Pos; 3] = [[1, 0, 0], [0, 1, 0], [0, 0, 1]];

/// Как повернулась сетка вокруг клетки: по тому, куда уехали её соседи.
fn turn(from: Pos, to: Pos, cells: &HashMap<Pos, Pos>) -> Q {
    let shift = |p: Pos, a: Pos, k: i32| [0, 1, 2].map(|i| p[i] + a[i] * k);
    let seen = AXES.map(|a| {
        (1..=16).flat_map(|k| [k, -k]).find_map(|k| {
            let new = cells.get(&shift(from, a, k))?;
            let way: Pos = [0, 1, 2].map(|i| (new[i] - to[i]) / k);
            (way.iter().map(|v| v.abs()).sum::<i32>() == 1 && shift(to, way, k) == *new).then(|| way.map(f64::from))
        })
    });
    let still = AXES.map(|a| a.map(f64::from));
    let axes = match seen {
        [Some(x), Some(y), _] => [x, y, anchor::cross(x, y)],
        [Some(x), None, Some(z)] => [x, anchor::cross(z, x), z],
        [None, Some(y), Some(z)] => [anchor::cross(y, z), y, z],
        [None, None, None] => still,
        // Один ряд блоков: поворот вокруг самого ряда не узнать, берётся кратчайший.
        one => {
            let i = one.iter().position(Option::is_some).unwrap_or(0);
            let new = one[i].unwrap_or(still[i]);
            return shortest(still[i], new);
        }
    };
    crate::staff_client::quat(axes)
}

fn shortest(from: V, to: V) -> Q {
    let axis = anchor::cross(from, to);
    let (sin, cos) = (anchor::length(axis), anchor::dot(from, to));
    match unit(axis) {
        Some(dir) => anchor::from_arc(anchor::times(dir, sin.atan2(cos))),
        None if cos > 0.0 => [0.0, 0.0, 0.0, 1.0],
        // Разворот: вокруг любой поперечной оси, у лежачего ряда — вокруг вертикали.
        None => anchor::from_arc(anchor::times(if from[1] == 0.0 { [0.0, 1.0, 0.0] } else { [1.0, 0.0, 0.0] }, std::f64::consts::PI)),
    }
}

/// Блоки переехали: вантузы едут вместе со своими.
fn moved(list: &mut [Plunger], cells: &HashMap<Pos, Pos>) -> bool {
    let mut any = false;
    for p in list {
        let Some(s) = p.stuck else { continue };
        let Some(new) = cells.get(&s.cell) else { continue };
        let q = turn(s.cell, *new, cells);
        let face = anchor::turned(q, normal(s.face)).map(|v| v.round() as i32);
        let off = anchor::turned(q, anchor::add(p.at, spring::middle(s.cell), -1.0));
        p.at = anchor::add(spring::middle(*new), off, 1.0);
        p.stuck = Some(Stuck { cell: *new, face: side_of(face).unwrap_or(s.face) });
        any = true;
    }
    any
}

// ───────────────────────── тик ─────────────────────────

fn shoot(host: &mut dyn ServerHost, b: &Bodies<'_>, w: &mut World, player: PlayerRef, hand: Hand) {
    let ent = player.entity();
    let (Some(eye), Some([yaw, pitch]), Some(look)) = (ent.eye_position(&*host), ent.rotation(&*host), ent.view_vector(&*host)) else { return };
    let tip = barrel(eye, f64::from(yaw), f64::from(pitch), hand == Hand::Main, [0.825, -0.3, 1.5]);
    let from = b.ray(&*host, eye, tip, false).map_or(tip, |h| h.point);
    let speed = b
        .ray(&*host, eye, anchor::add(eye, look, SIGHT), false)
        .and_then(|h| unit(anchor::add(h.point, from, -1.0)))
        .map_or(look, |v| anchor::times(v, 1.35));
    let _ = b.level.play_sound(host, "simulated:item.plunger_launcher.fwoomp", from, SoundSource::Players, 1.0, 1.0);
    let id = {
        let mut next = lock(&NEXT);
        *next += 1;
        *next
    };
    let who = player.uuid();
    let pair = w.list.iter_mut().find(|p| p.owner == who && p.other.is_none());
    let other = pair.map(|p| {
        p.other = Some(id);
        p.id
    });
    w.list.push(Plunger { id, owner: who, first: other.is_none(), other, at: from, speed, stuck: None, age: 0, held: 0 });
    w.changed = true;
}

/// Один тик вантуза. Ложь — его больше нет.
fn step(host: &mut dyn ServerHost, b: &Bodies<'_>, p: &mut Plunger, list: &[Plunger]) -> bool {
    p.age += 1;
    if p.stuck.is_none() {
        let to = anchor::add(p.at, p.speed, 1.0);
        match b.ray(&*host, p.at, to, false) {
            Some(hit) => {
                let end = landing(p.at, hit.point);
                p.at = hit.body.and_then(|id| b.to_plot(id, end)).unwrap_or(end);
                p.stuck = side_of(hit.face).map(|face| Stuck { cell: hit.block, face });
                p.held = 0;
                let _ = b.level.play_sound(host, "simulated:block.plunger.place", hit.point, SoundSource::Players, 1.0, 1.0);
            }
            None => {
                let wet = water(&*host, b, p.at);
                p.speed = slowed(p.speed, wet);
                p.at = to;
            }
        }
    }
    let here = in_world(b, p, p.at);
    let near = |at: V| spring::distance(here, at) <= RANGE;
    // Хозяин ушёл из мира или в другое измерение.
    let Some(owner) = host.player(p.owner).filter(|o| o.level(&*host) == Some(b.level)) else { return false };
    let linked = match p.other {
        Some(id) => list.iter().find(|o| o.id == id).is_some_and(|o| near(in_world(b, o, o.at))),
        None => [Hand::Main, Hand::Off].into_iter().any(|h| hand_of(&*host, owner, h).is_some()) && owner.entity().position(&*host).is_some_and(near),
    };
    if !linked {
        return false;
    }
    if let Some(s) = p.stuck {
        p.speed = [0.0; 3];
        p.held = (p.held + 1).min(20);
        // Клетка не загружена — ещё не значит, что блок убрали.
        let gone = b.level.block_state(&*host, s.cell).and_then(|state| host.block_state_string(state)).is_some_and(|t| matches!(t.split('[').next(), Some("minecraft:air" | "minecraft:cave_air" | "minecraft:void_air")));
        if gone {
            p.at = here;
            p.stuck = None;
            let _ = b.level.play_sound(host, "simulated:item.plunger_launcher.release", here, SoundSource::Players, 1.0, 1.0);
        }
    }
    true
}

fn drop_sound(host: &mut dyn ServerHost, b: &Bodies<'_>, p: &Plunger) {
    let at = in_world(b, p, p.at);
    let pitch = 0.9 + 0.2 * crate::gas_fx::rand() as f32;
    let _ = b.level.play_sound(host, "simulated:item.plunger_launcher.release", at, SoundSource::Neutral, 1.0, pitch);
}

/// Вместе с вантузом пропадает и его пара.
fn doomed(list: &[Plunger], mut gone: Vec<i32>) -> Vec<i32> {
    let pairs: Vec<i32> = list.iter().filter(|p| gone.contains(&p.id)).filter_map(|p| p.other).collect();
    gone.extend(pairs);
    gone
}

fn tick(host: &mut dyn ServerHost, b: &mut Bodies<'_>) {
    let dim = b.dimension.to_string();
    let who = |o: &Order| match o {
        Order::Fire(p, _) | Order::Clear(p) | Order::Knock(p, _) => *p,
    };
    let orders: Vec<Order> = lock(&INBOX).extract_if(.., |o| who(o).level(&*host).is_none_or(|l| l == b.level)).collect();
    let mut w = std::mem::take(lock(&WORLDS).entry(dim.clone()).or_default());
    let mut gone = Vec::new();
    for o in orders {
        match o {
            Order::Fire(p, hand) => shoot(host, b, &mut w, p, hand),
            Order::Clear(p) => gone.extend(w.list.iter().filter(|x| x.owner == p.uuid()).map(|x| x.id)),
            Order::Knock(p, id) => gone.extend(w.list.iter().filter(|x| x.id == id && reaches(&*host, b, p, x)).map(|x| x.id)),
        }
    }
    let flying = w.list.iter().any(|p| p.stuck.is_none());
    for i in 0..w.list.len() {
        let mut p = w.list[i].clone();
        let was = p.stuck;
        if !gone.contains(&p.id) && !step(host, b, &mut p, &w.list) {
            gone.push(p.id);
        }
        w.changed |= was != p.stuck;
        w.list[i] = p;
    }
    let gone = doomed(&w.list, gone);
    if !gone.is_empty() {
        for p in w.list.iter().filter(|p| gone.contains(&p.id)) {
            drop_sound(host, b, p);
        }
        w.list.retain(|p| !gone.contains(&p.id));
        w.changed = true;
    }
    for (i, one) in w.list.iter().enumerate() {
        if let Some(two) = w.list[..i].iter().find(|o| one.other == Some(o.id)) {
            pull(b, one, two);
        }
    }
    w.ticks += 1;
    let news = (w.changed || flying || !w.list.is_empty() && w.ticks % REPEAT == 0).then(|| News { list: w.list.iter().map(pack).collect() });
    w.changed = false;
    lock(&WORLDS).insert(dim, w);
    if let (Some(news), Some(token)) = (news, NEWS.get()) {
        let _ = token.send_in_level(host, b.level, &news);
    }
}

/// Достаёт ли игрок до вантуза, который хочет сбить.
fn reaches(host: &dyn Host, b: &Bodies<'_>, player: PlayerRef, p: &Plunger) -> bool {
    let ent = player.entity();
    let reach = LivingRef::new(ent).attribute_value(host, "minecraft:entity_interaction_range").unwrap_or(3.0);
    ent.eye_position(host).is_some_and(|eye| spring::distance(eye, in_world(b, p, p.at)) <= reach + 3.0)
}

fn pack(p: &Plunger) -> Shown {
    Shown {
        id: p.id,
        other: p.other.unwrap_or(-1),
        flags: u8::from(p.first) | u8::from(p.stuck.is_some()) << 1,
        face: p.stuck.map_or(0, |s| spring::index(s.face) as u8),
        age: p.age,
        held: p.held,
        owner: halves(p.owner),
        at: p.at.to_vec(),
        speed: p.speed.to_vec(),
    }
}

impl Shown {
    pub fn who(&self) -> Option<u128> {
        whole(&self.owner)
    }
    pub fn first(&self) -> bool {
        self.flags & 1 != 0
    }
    pub fn face(&self) -> Option<Direction> {
        (self.flags & 2 != 0).then(|| spring::SIDES.get(usize::from(self.face)).copied()).flatten()
    }
    pub fn place(&self) -> Option<(V, V)> {
        Some((point(&self.at)?, point(&self.speed)?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flying(id: i32) -> Plunger {
        Plunger { id, owner: 7, first: false, other: None, at: [0.0; 3], speed: [0.0; 3], stuck: None, age: 0, held: 0 }
    }

    fn near(a: V, b: V) -> bool {
        spring::distance(a, b) < 1.0e-6
    }

    #[test]
    fn barrel_is_right_of_the_eye_and_follows_the_look() {
        // Взгляд на юг: правая рука — на западе.
        assert!(near(barrel([0.0; 3], 0.0, 0.0, true, [0.825, -0.3, 1.5]), [-0.825, -0.3, 1.5]));
        // Взгляд на запад (90°): вперёд — −x, правая рука — на севере.
        assert!(near(barrel([0.0; 3], 90.0, 0.0, true, [0.825, -0.3, 1.5]), [-1.5, -0.3, -0.825]));
        // Взгляд вниз.
        assert!(near(barrel([0.0; 3], 0.0, 90.0, false, [0.0, 0.0, 1.0]), [0.0, -1.0, 0.0]));
    }

    #[test]
    fn plunger_stops_just_before_the_block() {
        assert!(near(landing([0.0; 3], [2.0, 0.0, 0.0]), [1.95, 0.0, 0.0]));
        assert_eq!(landing([1.0; 3], [1.0; 3]), [1.0; 3]);
        assert!(near(slowed([1.0, 0.0, 0.0], false), [0.99, -0.03, 0.0]));
        assert!(near(slowed([1.0, 0.0, 0.0], true), [0.8, -0.03, 0.0]));
    }

    #[test]
    fn pause_depends_on_the_pair_and_the_second_launcher() {
        assert_eq!([pause(false, false), pause(true, false), pause(false, true), pause(true, true)], [4, 16, 2, 10]);
    }

    /// Две постройки: тяга сводит их, не раскачивая, и импульс не берётся из ниоткуда.
    #[test]
    fn rope_draws_bodies_together_calmly() {
        for (ma, mb) in [(3.0, 3.0), (3.0, 400.0), (50.0, f64::INFINITY)] {
            let (mut a, mut b, mut va, mut vb) = (0.0, 10.0, 0.0, 0.0);
            let mut far: f64 = 0.0;
            for t in 0..400 {
                let j = tug([b - a, 0.0, 0.0], f64::max(1.0 / ma, 1.0 / mb))[0];
                va += j / ma;
                vb -= j / mb;
                let d = brake([va - vb, 0.0, 0.0], 1.0, 1.0 / ma + 1.0 / mb)[0];
                va += d / ma;
                vb -= d / mb;
                a += va * TICK;
                b += vb * TICK;
                far = far.max(f64::abs(b - a));
                assert!(f64::abs(va - vb) < 25.0, "{ma} {mb} {t}");
            }
            assert!(far <= 10.0 + 1.0e-6, "{ma} {mb}: разлетелись на {far}");
            if mb.is_finite() {
                assert!((ma * va + mb * vb).abs() < 1.0e-6);
            }
        }
    }

    #[test]
    fn tug_is_capped_and_ignores_touching_ends() {
        assert_eq!(tug([0.0; 3], 1.0), [0.0; 3]);
        assert!(near(tug([12.0, 0.0, 0.0], 0.5), tug([40.0, 0.0, 0.0], 0.5)));
        // 2.8 м/с² на блок длины.
        assert!((tug([1.0, 0.0, 0.0], 0.1)[0] * 0.1 / TICK - 2.8).abs() < 1.0e-9);
        assert_eq!(tug([1.0, 0.0, 0.0], 0.0), [0.0; 3]);
    }

    #[test]
    fn plungers_ride_blocks_through_every_turn() {
        let offsets = [[0, 0, 0], [1, 0, 0], [0, 1, 0], [0, 0, 1], [1, 1, 0]];
        for d in spring::SIDES {
            for k in 0..4 {
                let q = anchor::product(crate::docking_connector::upright(d), anchor::from_arc([0.0, std::f64::consts::FRAC_PI_2 * f64::from(k), 0.0]));
                let base = [5, 60, -3];
                let new = [20_000_010, 90, 20_000_400];
                let cells: HashMap<Pos, Pos> = offsets
                    .iter()
                    .map(|o| {
                        let r = anchor::turned(q, o.map(f64::from)).map(|v| v.round() as i32);
                        ([0, 1, 2].map(|i| base[i] + o[i]), [0, 1, 2].map(|i| new[i] + r[i]))
                    })
                    .collect();
                let mut list = vec![Plunger { at: [5.3, 61.05, -2.4], stuck: Some(Stuck { cell: base, face: Direction::Up }), ..flying(1) }];
                assert!(moved(&mut list, &cells));
                let s = list[0].stuck.unwrap();
                assert_eq!(s.cell, new);
                assert!(near(normal(s.face), anchor::turned(q, [0.0, 1.0, 0.0])), "{d:?} {k}");
                let want = anchor::add(spring::middle(new), anchor::turned(q, [-0.2, 0.55, 0.1]), 1.0);
                assert!(near(list[0].at, want), "{d:?} {k}: {:?} {want:?}", list[0].at);
            }
        }
    }

    #[test]
    fn a_lone_block_or_a_row_keeps_its_plunger_outside() {
        let mut list = vec![Plunger { at: [0.5, 1.05, 0.5], stuck: Some(Stuck { cell: [0; 3], face: Direction::Up }), ..flying(1) }];
        assert!(!moved(&mut list, &HashMap::from([([9, 9, 9], [1, 1, 1])])));
        assert!(moved(&mut list, &HashMap::from([([0; 3], [7, 7, 7])])));
        assert!(near(list[0].at, [7.5, 8.05, 7.5]));
        // Ряд вдоль x развернулся: верх остался верхом.
        assert!(moved(&mut list, &HashMap::from([([7, 7, 7], [0; 3]), ([8, 7, 7], [-1, 0, 0])])));
        assert_eq!(list[0].stuck, Some(Stuck { cell: [0; 3], face: Direction::Up }));
        assert!(near(list[0].at, [0.5, 1.05, 0.5]));
    }

    #[test]
    fn a_pair_goes_together() {
        let list = [Plunger { other: Some(2), ..flying(1) }, Plunger { other: Some(1), ..flying(2) }, flying(3)];
        assert_eq!(doomed(&list, vec![2]), [2, 1]);
        assert_eq!(doomed(&list, vec![3]), [3]);
    }

    #[test]
    fn air_is_read_from_either_name() {
        let c = |k: &str, v: i32| Compound::from_iter([(k.into(), Tag::Int(v))]);
        assert_eq!([read_air(&c("create:banktank_air", 5)), read_air(&c("create:backtank_air", 6)), read_air(&Compound::new()), read_air(&c("create:banktank_air", -4))], [5, 6, 0, 0]);
        assert_eq!([bar(900, 900), bar(450, 900), bar(5000, 900), bar(0, 900)], [13, 7, 13, 0]);
        assert_eq!([crossed(91, 82, 90.0), crossed(82, 73, 90.0), crossed(9, 0, 1.0)], [true, false, true]);
        let level = Compound::from_iter([("create:capacity".into(), Tag::Int(2))]);
        assert_eq!(capacity(&Compound::from_iter([("minecraft:enchantments".into(), Tag::Compound(level))])), 2);
    }

    #[test]
    fn news_carry_everything_the_client_draws() {
        let p = Plunger { at: [1.5, 2.0, 3.0], other: Some(4), first: true, stuck: Some(Stuck { cell: [1, 2, 3], face: Direction::West }), held: 3, age: 9, ..flying(5) };
        let s = pack(&p);
        assert_eq!((s.who(), s.first(), s.face(), s.place(), s.other), (Some(7), true, Some(Direction::West), Some(([1.5, 2.0, 3.0], [0.0; 3])), 4));
        assert_eq!(pack(&flying(1)).face(), None);
    }
}
