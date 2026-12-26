//! Навигационный стол: стрелка и сигнал показывают на цель предмета — компаса, компаса
//! восстановления, карты или магнита. Поведение — как у `NavTableBlock(Entity)`,
//! `NavTableRenderer`, `NavigationTarget`, `*NavigationTarget` и `NavigationTableDisplaySource`
//! Create Simulated (MIT), `THIRD_PARTY_NOTICES.md`.

use crate::velocity_sensor::redstone;
use mod_api::{
    BlockEntityClientTickEvent, BlockEntityClientTicksEvent, BlockEntityPart, BlockEntityRef, BlockEntitySubmitEvent, BlockEntityTickEvent, BlockEntityTickReply, BlockEntityTicksEvent, BlockEntityUpdateTagEvent, BlockPart, BlockState,
    ClientHost, Compound, Direction, Host, HostTransaction, ITEMS, InteractionResult, ItemDisplayContext, ItemResource, ItemStack, ModContainer, NeighbourUpdate, Registrar, ResourceHandler, ServerHost, SoundSource, Tag,
    Transaction,
};
use physblock::api::bodies::{self, Bodies};
use physblock::api::arm::{self, ArmPoint};
use physblock::api::{State, clicks, display, draw, wrench};
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, MutexGuard};

pub const ID: &str = "physblock_aeronautics:navigation_table";
const MAGNET: &str = "physblock_aeronautics:redstone_magnet";
const POINTER: &str = "simulated:block/navigation_table/nav_table_pointer";
const LAMP: &str = "simulated:block/navigation_table/redstone_indicator";

const STACK: &str = "PbStack";
const ANGLE: &str = "RelativeAngle";
const SIDES: &str = "PbSides";
/// Хозяин компаса восстановления и место его гибели: оригинал пишет их в сам предмет и
/// стирает, когда его вынимают.
const OWNER: &str = "PbOwner";
const DEATH: &str = "PbDeath";
const DEATH_DIM: &str = "PbDeathDim";

/// Ближе этого стол молчит (`getDeadzone`).
const DEADZONE: f64 = 2.0;
/// Метки карты, на которые стол показывает (`nav_table_findable`).
const FINDABLE: [&str; 11] =
    ["village_desert", "village_plains", "village_savanna", "village_snowy", "village_taiga", "jungle_temple", "swamp_hut", "trial_chambers", "mansion", "monument", "red_x"];
/// Стороны стола в его осях, лицом вверх: юг, восток, север, запад.
const PLANE: [[f64; 3]; 4] = [[0.0, 0.0, 1.0], [1.0, 0.0, 0.0], [0.0, 0.0, -1.0], [-1.0, 0.0, 0.0]];

type Pos = [i32; 3];

struct Table {
    seen: u64,
    facing: Direction,
    stack: Option<ItemStack>,
    owner: Option<u128>,
    death: Option<(Pos, String)>,
    /// Что насчитал последний тик тел.
    out: Out,
    ready: bool,
    ticks: i32,
    /// Расстояние сейчас и 11 тиков назад.
    far: [f64; 2],
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Out {
    /// Угол стрелки; None — цели нет.
    angle: Option<f32>,
    sides: [i32; 4],
    distance: f64,
}

#[derive(Default)]
struct World {
    tick: u64,
    tables: HashMap<Pos, Table>,
}

static WORLDS: LazyLock<Mutex<HashMap<String, World>>> = LazyLock::new(Default::default);
/// Стрелки на экране: угол тик назад и сейчас.
static ARROWS: LazyLock<Mutex<HashMap<Pos, [f32; 2]>>> = LazyLock::new(Default::default);

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn register(r: &mut dyn Registrar) {
    let kind = r.block_entity_type(ID).blocks(&[ID]).build();
    let _ = r.block_entity_part(&kind, Part);
    let key = r.block_key(ID);
    r.block_container(&key, ModContainer { slots: 1, faces: std::array::from_fn(|_| vec![0]), inputs: vec![0], outputs: vec![0], menu: None });
    r.block_capability_before_game(&ITEMS, &key, |_, _, _, be| Some(Box::new(Slot(be?)) as Box<dyn ResourceHandler<ItemResource>>));
    for m in [POINTER, LAMP] {
        draw::load_model(m);
    }
    wrench::allow(ID);
    clicks::takes(ID, |_, held| guides(held));
    // `NavTablePoint` — `DepotPoint`: берёт и кладёт, к подставке на 14/16.
    arm::point(ID, |_| Some(ArmPoint::top().target([0.5, 0.875, 0.5])));
    display::choice(
        ID,
        "simulated.display_source.navigation_table.data",
        "NavTableSelection",
        &["simulated.display_source.navigation_table.distance", "simulated.display_source.navigation_table.eta_real"],
        |_, level, pos, chosen| {
            let worlds = lock(&WORLDS);
            let t = worlds.get(level.dimension_id())?.tables.get(&pos)?;
            t.stack.as_ref()?;
            if chosen == 1 {
                return Some(eta(t.far));
            }
            Some((if t.out.angle.is_some() { t.out.distance as i32 } else { -1 }).to_string())
        },
    );
    bodies::on_tick(measure);
}

/// Знает ли предмет, куда показывать (`NavigationTarget.ofStack`).
fn guides(item: &str) -> bool {
    matches!(item, "minecraft:compass" | "minecraft:recovery_compass" | "minecraft:filled_map" | MAGNET)
}

/// Время в пути по скорости сближения за полсекунды.
fn eta([now, before]: [f64; 2]) -> String {
    let change = before - now;
    let total = (now / (change / 0.5)) as i64;
    if total < 0 || change < 0.001 {
        return "N/A".into();
    }
    let tail = format!("{:02}:{:02}", total / 60 % 60, total % 60);
    match total / 3600 % 24 {
        0 => tail,
        h => format!("{h:02}:{tail}"),
    }
}

// ───────────────────────── повороты ─────────────────────────

/// `Direction.getRotation`: стол лицом вверх → лицом к `facing`; сперва вокруг Z, затем X.
fn lean(facing: Direction) -> (f64, f64) {
    match facing {
        Direction::Up => (0.0, 0.0),
        Direction::Down => (180.0, 0.0),
        Direction::North => (90.0, 180.0),
        Direction::South => (90.0, 0.0),
        Direction::West => (90.0, 90.0),
        Direction::East => (90.0, -90.0),
    }
}

fn about_x([x, y, z]: [f64; 3], degrees: f64) -> [f64; 3] {
    let (s, c) = degrees.to_radians().sin_cos();
    [x, y * c - z * s, y * s + z * c]
}

fn about_z([x, y, z]: [f64; 3], degrees: f64) -> [f64; 3] {
    let (s, c) = degrees.to_radians().sin_cos();
    [x * c - y * s, x * s + y * c, z]
}

/// Из клетки в оси стола.
fn inward(facing: Direction, v: [f64; 3]) -> [f64; 3] {
    let (x, z) = lean(facing);
    about_z(about_x(v, -x), -z)
}

/// Сторона клетки, на которую приходится сторона стола `i`.
fn side(facing: Direction, i: usize) -> Pos {
    let (x, z) = lean(facing);
    about_x(about_z(PLANE[i], z), x).map(|v| v.round() as i32)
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

fn add(p: Pos, d: Pos) -> Pos {
    [0, 1, 2].map(|i| p[i] + d[i])
}

fn center(p: Pos) -> [f64; 3] {
    p.map(|v| f64::from(v) + 0.5)
}

/// `updateCurrentAngle` и `calculateSideStrength`: `to` — от стола до цели в осях постройки.
fn aim(facing: Direction, to: [f64; 3]) -> Out {
    let distance = to.iter().map(|v| v * v).sum::<f64>().sqrt();
    let [x, _, z] = inward(facing, to);
    let flat = x.hypot(z);
    let sides = PLANE.map(|s| {
        if flat < DEADZONE - 0.0001 {
            return 0;
        }
        let dot = ((x * s[0] + z * s[2]) / flat).clamp(-1.0, 1.0);
        ((dot.asin() / std::f64::consts::PI * 30.0 + 0.5) as i32).max(0)
    });
    Out { angle: Some(((360.0 + z.atan2(x).to_degrees()) % 360.0) as f32), sides, distance }
}

// ───────────────────────── цели ─────────────────────────

fn measure(host: &mut dyn ServerHost, b: &mut Bodies<'_>) {
    let mut far = Vec::new();
    if let Some(world) = lock(&WORLDS).get_mut(b.dimension) {
        world.tick += 1;
        let now = world.tick;
        world.tables.retain(|_, t| t.seen + 2 >= now);
        for (pos, t) in &mut world.tables {
            let body = b.at(*pos);
            let own = center(*pos);
            let here = body.and_then(|id| b.to_world(id, own)).unwrap_or(own);
            let target = target(host, b, t, here);
            t.out = match target {
                Some(at) => {
                    let at = body.and_then(|id| b.to_plot(id, at)).unwrap_or(at);
                    aim(t.facing, [0, 1, 2].map(|i| at[i] - own[i]))
                }
                None => Out::default(),
            };
            t.ready = true;
            if t.out.angle.is_some() && t.out.distance >= 5000.0 {
                far.push(here.map(|v| v.floor() as i32));
            }
            if t.stack.is_some() {
                if t.ticks > 10 {
                    t.ticks = 0;
                    t.far = [if t.out.angle.is_some() { t.out.distance } else { -1.0 }, t.far[0]];
                }
                t.ticks += 1;
            }
        }
    }
    for pos in far {
        crate::sky::award(host, b.level, pos, "far_from_home", 40.0);
    }
}

fn target(host: &dyn ServerHost, b: &Bodies<'_>, t: &mut Table, here: [f64; 3]) -> Option<[f64; 3]> {
    let stack = t.stack.as_ref()?;
    match stack.item().id(host).as_str() {
        "minecraft:compass" => Some(lodestone(host, b, stack).unwrap_or_else(|| center(b.level.respawn_data(host).map_or([0; 3], |r| r.pos)))),
        "minecraft:recovery_compass" => {
            if let Some(player) = host.player(t.owner?) {
                t.death = player.last_death_location(host).map(|g| {
                    let p = g.pos();
                    ([p.x, p.y, p.z], g.dimension().to_string())
                });
            }
            t.death.as_ref().filter(|(_, dim)| dim == b.dimension).map(|(p, _)| center(*p))
        }
        "minecraft:filled_map" => marker(stack.components()?.as_nbt(), here),
        // Магнит показывает строго на север.
        MAGNET => Some([here[0], here[1], here[2] - 10.0]),
        _ => None,
    }
}

/// Магнетит компаса, в том числе едущий на постройке. Сломанный или из другого мира — None:
/// тогда компас показывает на точку появления.
fn lodestone(host: &dyn ServerHost, b: &Bodies<'_>, stack: &ItemStack) -> Option<[f64; 3]> {
    let Some(Tag::Compound(tracker)) = stack.components()?.as_nbt().get(&"minecraft:lodestone_tracker".into()) else { return None };
    let Some(Tag::Compound(target)) = tracker.get(&"target".into()) else { return None };
    let (Some(Tag::String(dim)), Some(Tag::IntArray(p))) = (target.get(&"dimension".into()), target.get(&"pos".into())) else { return None };
    let pos: Pos = p.as_slice().try_into().ok()?;
    if dim.to_string_lossy() != b.dimension {
        return None;
    }
    if b.level.is_loaded(host, pos) {
        let text = b.level.block_state(host, pos).and_then(|s| host.block_state_string(s))?;
        if State::new(&text).id() != "minecraft:lodestone" {
            return None;
        }
    }
    Some(b.at(pos).and_then(|id| b.to_world(id, center(pos))).unwrap_or(center(pos)))
}

/// Ближайшая метка сокровища или постройки на карте.
fn marker(components: &Compound, here: [f64; 3]) -> Option<[f64; 3]> {
    components.get(&"minecraft:map_id".into())?;
    let Some(Tag::Compound(all)) = components.get(&"minecraft:map_decorations".into()) else { return None };
    let near = all.iter().filter_map(|(_, d)| {
        let Tag::Compound(d) = d else { return None };
        let Some(Tag::String(kind)) = d.get(&"type".into()) else { return None };
        let kind = kind.to_string_lossy();
        if !FINDABLE.contains(&kind.strip_prefix("minecraft:").unwrap_or(&kind)) {
            return None;
        }
        let at = |k: &str| match d.get(&k.into()) {
            Some(Tag::Double(v)) => Some(f64::from_bits(*v)),
            _ => None,
        };
        Some([at("x")?, here[1], at("z")?])
    });
    let far = |p: &[f64; 3]| (p[0] - here[0]).powi(2) + (p[2] - here[2]).powi(2);
    near.min_by(|a, b| far(a).total_cmp(&far(b)))
}

// ───────────────────────── хранилище ─────────────────────────

/// Одна ячейка на один предмет, который умеет показывать.
struct Slot(BlockEntityRef);

impl Slot {
    fn stack(&self, host: &dyn Host) -> Option<ItemStack> {
        self.0.item_slot(host, 0).ok().flatten().filter(|s| s.count() > 0)
    }
}

impl ResourceHandler<ItemResource> for Slot {
    fn size(&self, _: &mut dyn ServerHost) -> usize {
        1
    }
    fn resource(&self, host: &mut dyn ServerHost, _: usize) -> Option<ItemResource> {
        self.stack(&*host).map(|s| ItemResource::of(&s))
    }
    fn amount(&self, host: &mut dyn ServerHost, _: usize) -> u32 {
        self.stack(&*host).map_or(0, |s| s.count())
    }
    fn capacity(&self, _: &mut dyn ServerHost, _: usize, _: &ItemResource) -> u32 {
        1
    }
    fn insert(&self, host: &mut dyn ServerHost, tx: &Transaction, _: usize, resource: &ItemResource, amount: u32) -> u32 {
        let mut one = resource.as_stack().clone();
        if amount == 0 || !guides(one.item().id(&*host).as_str()) || self.stack(&*host).is_some() || one.set_count(1).is_err() {
            return 0;
        }
        u32::from(self.0.set_item_slot(host, tx, 0, Some(one)) == Ok(true))
    }
    fn extract(&self, host: &mut dyn ServerHost, tx: &Transaction, _: usize, resource: &ItemResource, amount: u32) -> u32 {
        let Some(held) = self.stack(&*host) else { return 0 };
        let want = resource.as_stack();
        if amount == 0 || !(held.same_item(want) && held.same_components(want)) {
            return 0;
        }
        u32::from(self.0.set_item_slot(host, tx, 0, None) == Ok(true))
    }
}

// ───────────────────────── блок ─────────────────────────

struct Part;

/// `switchStacks`: предмет из руки меняется местами с лежащим на столе.
fn switch(host: &mut dyn ServerHost, click: &mod_api::BlockClick<'_>) -> Option<InteractionResult> {
    let player = host.player(click.player)?;
    let level = player.entity().level(&*host)?;
    let be = host.block_entity(level, click.pos)?;
    let held = mod_api::LivingRef::new(player.entity()).hand_item(&*host, click.hand).filter(|s| s.count() > 0 && s.item().id(&*host) != "minecraft:air");
    let old = Slot(be).stack(&*host);
    let new = match &held {
        Some(s) if guides(s.item().id(&*host).as_str()) => {
            let mut one = s.clone();
            one.set_count(1).ok()?;
            Some(one)
        }
        Some(_) => return None,
        None => None,
    };
    if new.is_none() && old.is_none() {
        return None;
    }
    let put = new.clone();
    if !host.transaction(|h, tx| be.set_item_slot(h, tx, 0, put.clone()).map_err(|_| ())).unwrap_or(false) {
        return None;
    }
    let mut change = Compound::default();
    change.insert(OWNER.into(), Tag::String(format!("{:032x}", click.player).as_str().into()));
    change.insert(DEATH_DIM.into(), Tag::String("".into()));
    let _ = be.merge_data(host, change);
    if let Some(s) = held.filter(|_| new.is_some() && !player.has_infinite_materials(&*host).unwrap_or(false)) {
        let _ = mod_api::LivingRef::new(player.entity()).set_hand_item(host, click.hand, s.shrink(1));
    }
    let sound = if new.is_some() { "minecraft:entity.item_frame.add_item" } else { "minecraft:entity.item.pickup" };
    if let Some(old) = old
        && player.give_stack(host, old.clone()).is_err()
    {
        let [x, y, z] = center(click.pos);
        let _ = level.spawn_item(host, x, y + 0.5, z, old, 10);
    }
    let _ = level.play_sound(host, sound, center(click.pos), SoundSource::Players, 0.75, 0.8 + crate::gas_fx::rand() as f32 * 0.4);
    Some(InteractionResult::SuccessServer)
}

#[mod_api::horizon_part]
impl BlockPart for Part {
    fn state_for_placement(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::StateForPlacementEvent<'_>) -> Option<Option<BlockState>> {
        let text = level.state_string(e.state)?;
        let facing = match e.context.face {
            Direction::Down => "down",
            Direction::Up => "up",
            Direction::North => "north",
            Direction::South => "south",
            Direction::West => "west",
            Direction::East => "east",
        };
        level.block_state_id(&State::new(&text).with("facing", facing)).map(Some)
    }

    fn use_item_on(&self, host: &mut dyn ServerHost, e: &mut mod_api::UseItemOnEvent<'_>) -> Option<InteractionResult> {
        switch(host, e.click)
    }

    fn use_without_item(&self, host: &mut dyn ServerHost, e: &mut mod_api::UseWithoutItemEvent<'_>) -> Option<InteractionResult> {
        switch(host, e.click)
    }

    fn is_signal_source(&self, _: &dyn mod_api::LevelHost, e: &mut mod_api::IsSignalSourceEvent) {
        e.source = true;
    }

    fn block_signal(&self, _: &dyn mod_api::LevelHost, e: &mut mod_api::BlockSignalEvent) {
        e.signal = 0;
        let worlds = lock(&WORLDS);
        let Some(t) = worlds.get(e.dimension.key().id()).and_then(|w| w.tables.get(&[e.pos.x, e.pos.y, e.pos.z])) else { return };
        let lies = matches!(t.facing, Direction::Up | Direction::Down);
        // Насквозь — только вверх у стола на стене.
        if e.direct && (lies || e.face != Direction::Up) {
            return;
        }
        let face = step(e.face);
        e.signal = (0..4).find(|i| side(t.facing, *i) == face).map_or(0, |i| t.out.sides[i]);
    }
}

fn text(data: &Compound, key: &str) -> Option<String> {
    match data.get(&key.into()) {
        Some(Tag::String(s)) => Some(s.to_string_lossy()).filter(|s| !s.is_empty()),
        _ => None,
    }
}

fn float(data: &Compound, key: &str) -> Option<f32> {
    match data.get(&key.into()) {
        Some(Tag::Float(v)) => Some(f32::from_bits(*v)),
        _ => None,
    }
}

/// Силы сторон в одном числе; −1 — цели нет.
fn pack(out: &Out) -> i32 {
    if out.angle.is_none() { -1 } else { out.sides.iter().rev().fold(0, |n, s| n << 4 | s) }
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
        let Some(facing) = host.block_state_string(id).and_then(|s| State::new(&s).facing()) else { return };
        let stack = e.entity.items.first().cloned().flatten().filter(|s| s.count() > 0);
        let nbt = &mut e.entity.nbt;
        let owner = text(nbt, OWNER).and_then(|s| u128::from_str_radix(&s, 16).ok()).filter(|_| stack.is_some());
        let died = match nbt.get(&DEATH.into()) {
            Some(Tag::IntArray(p)) => p.as_slice().try_into().ok().zip(text(nbt, DEATH_DIM)),
            _ => None,
        };
        let (out, death, old) = {
            let mut worlds = lock(&WORLDS);
            let world = worlds.entry(dim).or_default();
            let now = world.tick;
            let t = world.tables.entry(e.pos).or_insert_with(|| Table {
                seen: now,
                facing,
                stack: None,
                owner: None,
                death: died.clone(),
                out: Out::default(),
                ready: false,
                ticks: 0,
                far: [0.0; 2],
            });
            if t.owner != owner {
                t.death = died;
            }
            (t.seen, t.facing, t.stack, t.owner) = (now, facing, stack.clone(), owner);
            // До первого счёта держим сохранённое: иначе при загрузке сигнал мигнул бы.
            if !t.ready {
                return;
            }
            (t.out, t.death.clone(), nbt.get(&SIDES.into()).cloned())
        };
        let mut changed = false;
        let mut set = |key: &str, value: Tag| {
            if nbt.get(&key.into()) != Some(&value) {
                nbt.insert(key.into(), value);
                changed = true;
            }
        };
        set(STACK, Tag::Compound(stack.as_ref().and_then(|s| s.to_nbt(&*host)).unwrap_or_default()));
        // Стрелка дрожит от каждого движения постройки: мельче десятой градуса не шлём.
        set(ANGLE, Tag::Float((((out.angle.unwrap_or(0.0) * 10.0).round()) / 10.0).to_bits()));
        set(SIDES, Tag::Int(pack(&out)));
        if stack.is_none() {
            set(OWNER, Tag::String("".into()));
        }
        let (at, dim) = death.unwrap_or_default();
        set(DEATH, Tag::IntArray(at.to_vec()));
        set(DEATH_DIM, Tag::String(dim.as_str().into()));
        if !changed {
            return;
        }
        *e.reply = BlockEntityTickReply::Changed;
        host.block_entity_sync(e.pos);
        let was = match old {
            Some(Tag::Int(v)) => v.max(0),
            _ => 0,
        };
        let now = pack(&out).max(0);
        for i in 0..4 {
            if (was ^ now) >> (i * 4) & 15 != 0 {
                let _ = level.update_neighbors(host, add(e.pos, side(facing, i)), id, NeighbourUpdate::Neighbours);
            }
        }
        if was != now {
            let _ = level.update_neighbors(host, e.pos, id, NeighbourUpdate::Neighbours);
        }
    }

    fn block_entity_update_tag(&self, e: &mut BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        let mut out = Compound::default();
        for key in [STACK, ANGLE, SIDES] {
            if let Some(v) = e.entity.nbt.get(&key.into()) {
                out.insert(key.into(), v.clone());
            }
        }
        Some(out)
    }

    fn block_entity_client_ticks(&self, _: &dyn ClientHost, e: &mut BlockEntityClientTicksEvent<'_>) {
        e.ticks = true;
    }

    fn block_entity_client_tick(&self, _: &mut dyn ClientHost, e: &mut BlockEntityClientTickEvent<'_>) {
        let to = float(&e.entity.nbt, ANGLE).unwrap_or(0.0);
        let mut arrows = lock(&ARROWS);
        if arrows.len() > 4096 {
            arrows.clear();
        }
        let a = arrows.entry(e.pos).or_insert([to; 2]);
        *a = [a[1], a[1] + turn(a[1], to) * 0.8];
    }

    fn block_entity_submit(&self, host: &dyn ClientHost, e: &mut BlockEntitySubmitEvent<'_>) {
        let Some(facing) = host.block_state_string(e.state).and_then(|s| State::new(&s).facing()) else { return };
        let nbt = &e.entity.nbt;
        let sides = match nbt.get(&SIDES.into()) {
            Some(Tag::Int(v)) => (*v).max(0),
            _ => 0,
        };
        let stack = match nbt.get(&STACK.into()) {
            Some(Tag::Compound(c)) if !c.is_empty() => ItemStack::from_nbt(host, c),
            _ => None,
        };
        let rest = float(nbt, ANGLE).unwrap_or(0.0);
        let [old, now] = lock(&ARROWS).get(&e.pos).copied().unwrap_or([rest; 2]);
        let d = &mut *e.draw;
        let arrow = -(old + (now - old) * d.partial()) - 90.0;
        let (x, z) = lean(facing);
        d.push();
        d.translate([0.5; 3]);
        d.rotate_about([1.0, 0.0, 0.0], x as f32, [0.0; 3]);
        d.rotate_about([0.0, 0.0, 1.0], z as f32, [0.0; 3]);
        for i in 0..4 {
            d.push();
            d.translate([0.0, -0.5, 0.0]);
            d.rotate_about([0.0, 1.0, 0.0], 90.0 * i as f32, [0.0; 3]);
            d.translate([0.0, 0.0, 0.5]);
            draw::tinted(d, LAMP, redstone((sides >> (i * 4) & 15) as f32 / 15.0));
            d.pop();
        }
        d.push();
        d.translate([0.0, 0.3, 0.0]);
        d.rotate_about([0.0, 1.0, 0.0], arrow, [0.0; 3]);
        draw::model(d, POINTER);
        d.pop();
        if let Some(stack) = stack {
            let id = stack.item().id(host);
            let solid = id == MAGNET;
            d.push();
            d.translate([0.0, 0.3 + if solid { 0.25 } else { 0.15 }, 0.0]);
            d.rotate_about([1.0, 0.0, 0.0], -90.0, [0.0; 3]);
            d.scale([if solid { 0.5 } else { 0.375 }; 3]);
            // Всё, кроме карты, поворачивается со стрелкой (`rotate_with_nav_arrow`).
            if id != "minecraft:filled_map" {
                d.rotate_about([0.0, 0.0, 1.0], arrow, [0.0; 3]);
            }
            d.item(&stack, ItemDisplayContext::Fixed, None, 0);
            d.pop();
        }
        d.pop();
    }
}

/// Кратчайший поворот от угла к углу.
fn turn(from: f32, to: f32) -> f32 {
    (to - from + 180.0).rem_euclid(360.0) - 180.0
}

pub fn unload(dim: &str) {
    lock(&WORLDS).remove(dim);
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [Direction; 6] = [Direction::Down, Direction::Up, Direction::North, Direction::South, Direction::West, Direction::East];

    #[test]
    fn table_looks_out_of_its_support() {
        for f in ALL {
            let up = inward(f, step(f).map(f64::from));
            assert!((up[1] - 1.0).abs() < 1e-9, "{f:?}: {up:?}");
            for i in 0..4 {
                let s = side(f, i);
                assert_eq!(s.iter().map(|v| v.abs()).sum::<i32>(), 1);
                assert_eq!((0..3).map(|k| s[k] * step(f)[k]).sum::<i32>(), 0, "{f:?}");
            }
        }
    }

    #[test]
    fn signal_goes_to_the_side_of_the_target() {
        for f in ALL {
            for i in 0..4 {
                let out = aim(f, side(f, i).map(|v| f64::from(v) * 50.0));
                assert_eq!(out.sides[i], 15, "{f:?} {i}");
                assert_eq!(out.sides.iter().sum::<i32>(), 15, "{f:?} {i}");
            }
        }
        // Наискось — почти поровну обеим сторонам, а вплотную стол молчит.
        assert_eq!(aim(Direction::Up, [30.0, 5.0, 29.0]).sides, [7, 8, 0, 0]);
        assert_eq!(aim(Direction::Up, [1.0, 90.0, 1.0]).sides, [0; 4]);
        assert_eq!(aim(Direction::Up, [0.0, 0.0, 9.0]).angle, Some(90.0));
    }

    #[test]
    fn eta_and_arrow() {
        assert_eq!(eta([100.0, 101.0]), "00:50");
        assert_eq!(eta([4000.0, 4000.5]), "01:06:40");
        assert_eq!((eta([5.0, 5.0]), eta([6.0, 5.0])), ("N/A".into(), "N/A".into()));
        assert_eq!((turn(350.0, 10.0), turn(10.0, 350.0)), (20.0, -20.0));
    }

    #[test]
    fn map_leads_to_the_nearest_known_mark() {
        let mark = |kind: &str, x: f64| {
            let mut c = Compound::default();
            c.insert("type".into(), Tag::String(kind.into()));
            c.insert("x".into(), Tag::Double(x.to_bits()));
            c.insert("z".into(), Tag::Double(0f64.to_bits()));
            Tag::Compound(c)
        };
        let mut all = Compound::default();
        all.insert("a".into(), mark("minecraft:red_x", 100.0));
        all.insert("b".into(), mark("minecraft:mansion", -40.0));
        all.insert("c".into(), mark("minecraft:player", 1.0));
        let mut c = Compound::default();
        c.insert("minecraft:map_decorations".into(), Tag::Compound(all));
        assert_eq!(marker(&c, [0.0, 70.0, 0.0]), None);
        c.insert("minecraft:map_id".into(), Tag::Int(0));
        assert_eq!(marker(&c, [0.0, 70.0, 0.0]), Some([-40.0, 70.0, 0.0]));
    }
}
