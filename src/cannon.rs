//! Стационарная картофельная пушка: заряжается от вала, стреляет по сигналу, отдаёт телу.
//! Поведение — `MountedPotatoCannonBlock(Entity)`, `MountedPotatoCannonInventory` и
//! `MountedPotatoCannonRenderer` Create Aeronautics (MIT).

use mod_api::{
    BlockEntityClientTickEvent, BlockEntityClientTicksEvent, BlockEntityPart, BlockEntityRef, BlockEntitySubmitEvent, BlockEntityTickEvent, BlockEntityTickReply, BlockEntityTicksEvent,
    BlockEntityUpdateTagEvent, BlockPart, BlockState, BlockUpdateFlags, ClientHost, ClipBlock, ClipFluid, Compound, Direction, Host, ITEMS, InteractionResult, ItemDisplayContext, ItemResource,
    ItemStack, LevelRef, ModContainer, ParticleKey, ParticleOptions, Registrar, ResourceHandler, ServerHost, HostTransaction, SoundSource, Tag, Transaction,
};
use physblock::api::arm::{self, ArmPoint};
use physblock::api::bodies::{self, Bodies};
use physblock::api::kinetics::{self, KineticBlock, Shape};
use physblock::api::{State, clicks, draw, goggles, potato};
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, OnceLock};

const ID: &str = "physblock_aeronautics:mounted_potato_cannon";
const BARREL: &str = "aeronautics:block/mounted_potato_cannon/partials/barrel";
const BELLOW: &str = "aeronautics:block/mounted_potato_cannon/partials/bellow";
const COG: &str = "aeronautics:block/mounted_potato_cannon/partials/cog";
/// Сколько снарядов влезает.
const ROOM: u32 = 16;
/// Во сколько раз больнее ручной пушки.
const DAMAGE: f32 = 2.0;
/// Отдача за снаряд, кпг·м/с за шаг физики; за тик их два.
const RECOIL: f64 = 0.2 / 2.0;
const STEPS: f64 = 2.0;
/// Этот люк пушку не затыкает.
const TRAPDOOR: &str = "minecraft:mangrove_trapdoor";

const CHARGING: i32 = 0;
const CHARGED: i32 = 1;
const FIRING: i32 = 2;

type Pos = [i32; 3];

struct Shot {
    dimension: String,
    pos: Pos,
    aim: [f64; 3],
    /// Откуда вылетает снаряд, от середины блока.
    reach: f64,
    stack: ItemStack,
}

static SHOTS: Mutex<Vec<Shot>> = Mutex::new(Vec::new());
static RECOILS: Mutex<Vec<(String, Pos, [f64; 3], f64)>> = Mutex::new(Vec::new());
static AIR: OnceLock<ParticleKey> = OnceLock::new();

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn register(r: &mut dyn Registrar) {
    let kind = KineticBlock::new(ID).shape(|s| Shape::through(kinetics::cross_axis(s))).stress_impact(2.0).register(r);
    let _ = r.block_entity_part(&kind, Cannon);
    let _ = AIR.set(r.particle_key("physblock:air_shot"));
    let key = r.block_key(ID);
    r.block_container(&key, ModContainer { slots: 1, faces: std::array::from_fn(|_| vec![0]), inputs: vec![0], outputs: vec![0], menu: None });
    r.block_capability_before_game(&ITEMS, &key, |_, _, _, be| Some(Box::new(Slot(be?)) as Box<dyn ResourceHandler<ItemResource>>));
    for m in [BARREL, BELLOW, COG] {
        draw::load_model(m);
    }
    // `ArmInteractionPoint` без своей точки целится в середину блока.
    arm::point(ID, |_| Some(ArmPoint::top().deposit_only().target([0.5; 3])));
    clicks::takes(ID, |_, held| potato::ammo(held).is_some());
    goggles::info(ID, tooltip);
    bodies::on_tick(tick);
}

fn normal(d: Direction) -> [f64; 3] {
    match d {
        Direction::Down => [0.0, -1.0, 0.0],
        Direction::Up => [0.0, 1.0, 0.0],
        Direction::North => [0.0, 0.0, -1.0],
        Direction::South => [0.0, 0.0, 1.0],
        Direction::West => [-1.0, 0.0, 0.0],
        Direction::East => [1.0, 0.0, 0.0],
    }
}

fn along(pos: Pos, aim: [f64; 3], by: f64) -> [f64; 3] {
    std::array::from_fn(|i| pos[i] as f64 + 0.5 + aim[i] * by)
}

/// Во что упирается ствол: доля луча до преграды, как в оригинале, — или ничего.
fn blocked(host: &dyn Host, level: LevelRef, pos: Pos, aim: [f64; 3]) -> Option<f64> {
    let (a, b) = (along(pos, aim, 0.65), along(pos, aim, 1.15));
    let hit = level.clip(host, a, b, ClipBlock::Collider, ClipFluid::None).filter(|h| !h.miss)?;
    let far = (0..3).map(|i| (hit.location[i] - a[i]) * aim[i]).sum::<f64>() / 0.5;
    Some(1.0 - far + 3.0 / 16.0)
}

/// Доля зарядки за тик.
fn charge(rpm: f64, reload: i32) -> f64 {
    rpm.abs() / (64.0 * reload.max(1) as f64)
}

// ───────────────────────── выстрел и отдача ─────────────────────────

fn tick(host: &mut dyn ServerHost, b: &mut Bodies<'_>) {
    let shots: Vec<Shot> = {
        let mut all = lock(&SHOTS);
        let (mine, rest) = std::mem::take(&mut *all).into_iter().partition(|s| s.dimension == b.dimension);
        *all = rest;
        mine
    };
    for s in shots {
        let id = s.stack.item().id(&*host).to_string();
        let Some(ammo) = potato::ammo(&id) else { continue };
        let (mut at, mut aim) = (along(s.pos, s.aim, s.reach), s.aim);
        let mut carried = [0.0; 3];
        if let Some(body) = b.at(s.pos) {
            let (Some(p), Some(d)) = (b.to_world(body, at), b.direction(body, aim)) else { continue };
            (at, aim) = (p, d);
            // Снаряд уносит с собой скорость тела.
            carried = b.velocity(body, at).map(|v| v * bodies::TICK);
        }
        let motion = std::array::from_fn(|i| aim[i] * 2.0 * f64::from(ammo.velocity) + carried[i]);
        potato::launch(host, b.dimension, at, motion, &s.stack, DAMAGE);
        crate::sky::earn(b.dimension, s.pos, "heavier_artillery");
        let pitch = ammo.sound_pitch + crate::gas_fx::rand() as f32 * 0.2;
        b.level.play_sound(host, "create:fwoomp", at, SoundSource::Blocks, 1.0, pitch);
        lock(&RECOILS).push((s.dimension, s.pos, s.aim, f64::from(ammo.split) * RECOIL));
    }
    lock(&RECOILS).retain_mut(|(dim, pos, aim, force)| {
        if dim != b.dimension {
            return true;
        }
        let Some(body) = b.at(*pos) else { return false };
        if let (Some(at), Some(dir)) = (b.to_world(body, along(*pos, *aim, 0.0)), b.direction(body, *aim)) {
            b.push(body, dir.map(|v| -v * *force * STEPS), at);
        }
        *force *= 0.5;
        *force > 1.0e-4
    });
}

// ───────────────────────── хранилище ─────────────────────────

/// Одна ячейка на 16 штук, только для снарядов.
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
        ROOM
    }
    fn insert(&self, host: &mut dyn ServerHost, tx: &Transaction, _: usize, resource: &ItemResource, amount: u32) -> u32 {
        let new = resource.as_stack();
        if potato::ammo(new.item().id(&*host).as_str()).is_none() {
            return 0;
        }
        let held = self.stack(&*host);
        if held.as_ref().is_some_and(|h| !(h.same_item(new) && h.same_components(new))) {
            return 0;
        }
        let have = held.map_or(0, |h| h.count());
        let max = ROOM.min(host.max_stack_size(resource.item()).unwrap_or(64));
        let n = amount.min(max.saturating_sub(have));
        let mut out = new.clone();
        if n == 0 || out.set_count(have + n).is_err() {
            return 0;
        }
        if self.0.set_item_slot(host, tx, 0, Some(out)) == Ok(true) { n } else { 0 }
    }
    fn extract(&self, host: &mut dyn ServerHost, tx: &Transaction, _: usize, resource: &ItemResource, amount: u32) -> u32 {
        let Some(held) = self.stack(&*host) else { return 0 };
        let want = resource.as_stack();
        if !(held.same_item(want) && held.same_components(want)) {
            return 0;
        }
        let n = amount.min(held.count());
        let rest = if n >= held.count() { None } else { held.shrink(n) };
        if self.0.set_item_slot(host, tx, 0, rest) == Ok(true) { n } else { 0 }
    }
}

// ───────────────────────── блок ─────────────────────────

struct Cannon;

#[mod_api::horizon_part]
impl BlockPart for Cannon {
    fn state_for_placement(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::StateForPlacementEvent<'_>) -> Option<Option<BlockState>> {
        kinetics::directional_axis_placement(level, e).map(Some)
    }

    fn use_item_on(&self, host: &mut dyn ServerHost, e: &mut mod_api::UseItemOnEvent<'_>) -> Option<InteractionResult> {
        let held = e.click.stack?.clone();
        potato::ammo(held.item().id(&*host).as_str())?;
        let player = host.player(e.click.player)?;
        let level = player.entity().level(&*host)?;
        let slot = Slot(host.block_entity(level, e.click.pos)?);
        let add = |host: &mut dyn ServerHost| {
            let n = held.count().min(ROOM);
            host.transaction(|h, tx| Ok::<_, ()>(slot.insert(h, tx, 0, &ItemResource::of(&held), n))).unwrap_or(0)
        };
        let mut n = add(host);
        let mut free = player.is_creative(&*host) == Some(true);
        if n == 0 {
            let old = slot.stack(&*host).filter(|s| !s.same_item(&held))?;
            if !host.transaction(|h, tx| slot.0.set_item_slot(h, tx, 0, None).map_err(|_| ())).unwrap_or(false) {
                return None;
            }
            if player.give_stack(host, old.clone()).is_err() {
                let [x, y, z] = e.click.pos.map(|v| v as f64 + 0.5);
                let _ = level.spawn_item(host, x, y + 0.5, z, old, 10);
            }
            n = add(host);
            free = false;
        }
        if !free && n > 0 {
            let _ = mod_api::LivingRef::new(player.entity()).set_hand_item(host, e.click.hand, held.shrink(n));
        }
        Some(InteractionResult::SuccessServer)
    }
}

fn int(data: &Compound, key: &str) -> i32 {
    crate::hot_air::int(data, key).unwrap_or(0)
}

fn float(data: &Compound, key: &str) -> f64 {
    match data.get(&key.into()) {
        Some(Tag::Double(v)) => f64::from_bits(*v),
        _ => 0.0,
    }
}

fn ammo_in(host: &dyn Host, data: &Compound) -> Option<ItemStack> {
    match data.get(&"PbAmmo".into()) {
        Some(Tag::Compound(c)) if !c.is_empty() => ItemStack::from_nbt(host, c),
        _ => None,
    }
}

/// Поля, которые видит клиент.
const SHOWN: [&str; 7] = ["State", "ChargeTimer", "BarrelTimer", "ItemTimer", "ItemRotationID", "PbShots", "PbAmmo"];

#[mod_api::horizon_part]
impl BlockEntityPart for Cannon {
    fn block_entity_ticks(&self, _: &dyn Host, e: &mut BlockEntityTicksEvent<'_>) {
        e.ticks = true;
    }

    fn block_entity_tick(&self, host: &mut dyn ServerHost, e: &mut BlockEntityTickEvent<'_>) {
        *e.reply = BlockEntityTickReply::Unchanged;
        let dim = host.dimension().to_owned();
        let Some(level) = host.level(&dim) else { return };
        let Some(text) = level.block_state(&*host, e.pos).and_then(|s| host.block_state_string(s)) else { return };
        let state = State::new(&text);
        let Some(aim) = state.facing().map(normal) else { return };

        let wall = blocked(&*host, level, e.pos, aim);
        let powered = level.has_neighbor_signal(&*host, e.pos);
        if state.is("powered") != powered || state.is("blocked") != wall.is_some() {
            let next = state.with("powered", if powered { "true" } else { "false" });
            let next = State::new(&next).with("blocked", if wall.is_some() { "true" } else { "false" });
            if let Some(s) = host.block_state_id(&next) {
                let _ = level.set_block(host, e.pos, s, BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS);
            }
        }

        let nbt = &e.entity.nbt;
        let stack = e.entity.items.first().cloned().flatten().filter(|s| s.count() > 0);
        let ammo = stack.as_ref().and_then(|s| potato::ammo(s.item().id(&*host).as_str()));
        let old = ammo_in(&*host, nbt);
        let mut mode = int(nbt, "State");
        let mut load = float(nbt, "ChargeTimer");
        let (mut barrel, mut item) = ((int(nbt, "BarrelTimer") + 1).min(100), (int(nbt, "ItemTimer") + 1).min(20));
        let (mut turn, mut shots) = (int(nbt, "ItemRotationID"), int(nbt, "PbShots"));
        let mut sync = old.as_ref().map(ItemStack::count) != stack.as_ref().map(ItemStack::count);
        let same = match (&old, &stack) {
            (Some(a), Some(b)) => a.same_item(b),
            (None, None) => true,
            _ => false,
        };
        if !same {
            (mode, load, item, sync) = (CHARGING, 0.0, 0, true);
            turn = (crate::gas_fx::rand() * 10000.0) as i32;
        }
        let mut left = stack.clone();
        match mode {
            CHARGED => {
                let front: Pos = std::array::from_fn(|i| e.pos[i] + aim[i] as i32);
                let open = wall.is_none() || level.block_state(&*host, front).and_then(|s| host.block_state_string(s)).is_some_and(|s| State::new(&s).id() == TRAPDOOR);
                if open && powered {
                    (mode, barrel, sync) = (FIRING, 0, true);
                }
            }
            FIRING if barrel > 2 => {
                if let (Some(s), Some(_)) = (&stack, ammo) {
                    let reach = wall.map_or(1.2, |w| w / 1.725);
                    lock(&SHOTS).push(Shot { dimension: dim, pos: e.pos, aim, reach, stack: s.clone() });
                    left = s.clone().shrink(1);
                    shots += 1;
                }
                (mode, load, item, sync) = (CHARGING, 0.0, 0, true);
            }
            FIRING => {}
            _ => {
                if let Some(a) = ammo {
                    load = (load + charge(f64::from(kinetics::speed(&*host, e.pos)), a.reload_ticks)).min(1.0);
                    if load >= 1.0 {
                        (mode, sync) = (CHARGED, true);
                    }
                }
            }
        }
        if left != stack {
            e.entity.items = vec![left.clone()];
        }
        let shown = left.as_ref().and_then(|s| s.to_nbt(&*host)).unwrap_or_default();
        let nbt = &mut e.entity.nbt;
        let mut changed = false;
        for (key, value) in [
            ("State", Tag::Int(mode)),
            ("ChargeTimer", Tag::Double(load.to_bits())),
            ("BarrelTimer", Tag::Int(barrel)),
            ("ItemTimer", Tag::Int(item)),
            ("ItemRotationID", Tag::Int(turn)),
            ("PbShots", Tag::Int(shots)),
            ("PbAmmo", Tag::Compound(shown)),
        ] {
            if nbt.get(&key.into()) != Some(&value) {
                nbt.insert(key.into(), value);
                changed = true;
            }
        }
        if changed {
            *e.reply = BlockEntityTickReply::Changed;
        }
        if sync {
            host.block_entity_sync(e.pos);
        }
    }

    fn block_entity_update_tag(&self, e: &mut BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        let mut out = Compound::default();
        for key in SHOWN {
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
        let Some(text) = host.block_state_string(e.state) else { return };
        let Some(aim) = State::new(&text).facing().map(normal) else { return };
        let level = host.local_player().and_then(|p| p.entity().level(&*host));
        let wall = level.and_then(|l| blocked(&*host, l, e.pos, aim));
        let nbt = &e.entity.nbt;
        let ammo = ammo_in(&*host, nbt).and_then(|s| potato::ammo(s.item().id(&*host).as_str()));
        let rpm = f64::from(kinetics::client_speed(e.pos));
        let shots = int(nbt, "PbShots");
        let fired = {
            let mut all = lock(&SEEN);
            let known = all.contains_key(&e.pos);
            let v = all.entry(e.pos).or_default();
            v.idle = 0;
            v.wall = wall;
            let packet = (int(nbt, "State"), float(nbt, "ChargeTimer").to_bits(), shots, int(nbt, "ItemRotationID"));
            if v.packet != Some(packet) {
                v.packet = Some(packet);
                (v.mode, v.load) = (packet.0, f64::from_bits(packet.1));
                (v.barrel, v.item) = (int(nbt, "BarrelTimer"), int(nbt, "ItemTimer"));
            } else {
                (v.barrel, v.item) = ((v.barrel + 1).min(100), (v.item + 1).min(20));
                if v.mode == CHARGING {
                    v.load = (v.load + ammo.map_or(0.0, |a| charge(rpm, a.reload_ticks))).min(1.0);
                }
            }
            v.step = ammo.map_or(0.0, |a| charge(rpm, a.reload_ticks));
            // Шестерня разгоняется плавно, а выстрел её дёргает.
            let target = (1.0 - (-rpm.abs() / 32.0).exp()) * 32.0 * 0.3;
            v.spin += (target - v.spin) * 0.3;
            if v.mode == FIRING {
                v.spin = f64::from(v.barrel) * 75.0;
            }
            v.before = v.angle;
            v.angle += v.spin;
            if v.angle > 360.0 {
                v.angle -= 360.0;
                v.before -= 360.0;
            }
            let fired = known && shots > v.shots;
            v.shots = shots;
            fired
        };
        if let (true, Some(&air)) = (fired, AIR.get()) {
            let middle = along(e.pos, aim, 0.0);
            let from = bodies::shown(along(e.pos, aim, wall.map_or(1.2, |w| w / 1.725)));
            let (zero, tip) = (bodies::shown(middle), bodies::shown(along(e.pos, aim, 1.0)));
            for _ in 0..8 {
                let v = std::array::from_fn(|i| (tip[i] - zero[i] + crate::gas_fx::rand() - 0.5) * 1.5);
                host.add_particle(&ParticleOptions::simple(air), from, v);
            }
        }
    }

    fn block_entity_submit(&self, host: &dyn ClientHost, e: &mut BlockEntitySubmitEvent<'_>) {
        let Some(text) = host.block_state_string(e.state) else { return };
        let state = State::new(&text);
        let Some(facing) = state.facing() else { return };
        let Some(v) = lock(&SEEN).get(&e.pos).cloned() else { return };
        let d = &mut *e.draw;
        let partial = f64::from(d.partial());
        d.push();
        for (axis, turn) in turns(facing, state.is("axis_along_first")) {
            if turn != 0.0 {
                d.rotate_about(axis, turn, [0.5; 3]);
            }
        }
        let bellow = v.bellow(partial) as f32;
        d.push();
        d.translate([0.0, 0.0, v.wall.map_or_else(|| v.recoil(partial), |w| -w / 2.0) as f32]);
        draw::model(d, BARREL);
        d.pop();
        for turn in [0.0, 180.0] {
            d.push();
            d.rotate_about([0.0, 0.0, 1.0], turn, [0.5; 3]);
            d.translate([0.0, -bellow, 0.0]);
            draw::model(d, BELLOW);
            d.pop();
        }
        d.push();
        d.rotate_about([0.0, 0.0, 1.0], ((v.before + (v.angle - v.before) * partial) % 360.0) as f32, [0.5; 3]);
        draw::model(d, COG);
        d.pop();
        d.pop();

        let Some(stack) = ammo_in(host, &e.entity.nbt) else { return };
        let out = if v.wall.is_some() { 0.0 } else { 0.8 * (1.0 - (-0.25 * (f64::from(v.item) + partial)).exp()) };
        let id = f64::from(int(&e.entity.nbt, "ItemRotationID"));
        let q = [(id * 0.4).sin(), (id * 1.4).cos(), (id * 3.0).sin(), (id * 5.0).cos()];
        let side = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2]).sqrt();
        d.push();
        d.translate(normal(facing).map(|n| (0.5 + n * out) as f32));
        d.scale([0.35; 3]);
        if side > 1.0e-6 {
            d.rotate_about([q[0], q[1], q[2]].map(|c| (c / side) as f32), (2.0 * side.atan2(q[3])).to_degrees() as f32, [0.0; 3]);
        }
        d.item(&stack, ItemDisplayContext::Fixed, None, 0);
        d.pop();
    }
}

/// Повороты модели, что смотрит на юг, к лицу пушки — по порядку, снаружи внутрь.
fn turns(facing: Direction, first: bool) -> [([f32; 3], f32); 5] {
    const SOUTH: [f32; 3] = [0.0, 0.0, 1.0];
    const UP: [f32; 3] = [0.0, 1.0, 0.0];
    let tall = if matches!(facing, Direction::Up | Direction::Down) { 90.0 } else { 0.0 };
    let yaw = match facing {
        Direction::North => 180.0,
        Direction::West => -90.0,
        Direction::East => 90.0,
        _ => 0.0,
    };
    let roll = if first ^ matches!(facing, Direction::North | Direction::South) { 90.0 } else { 0.0 };
    [(SOUTH, tall), (UP, -tall), (UP, yaw), (SOUTH, roll), (UP, if facing == Direction::Up { 180.0 } else { 0.0 })]
}

// ───────────────────────── клиент ─────────────────────────

/// Пушка, как её видит клиент: между пакетами он ведёт её сам.
#[derive(Clone, Default)]
struct Seen {
    packet: Option<(i32, u64, i32, i32)>,
    mode: i32,
    load: f64,
    step: f64,
    barrel: i32,
    item: i32,
    shots: i32,
    wall: Option<f64>,
    spin: f64,
    angle: f64,
    before: f64,
    idle: u32,
}

static SEEN: LazyLock<Mutex<HashMap<Pos, Seen>>> = LazyLock::new(Default::default);

pub fn client_tick() {
    lock(&SEEN).retain(|_, v| {
        v.idle += 1;
        v.idle < 40
    });
}

impl Seen {
    /// Откат ствола.
    fn recoil(&self, partial: f64) -> f64 {
        let x = (f64::from(self.barrel) - 1.5 + partial).max(0.0);
        -0.5 * std::f64::consts::E * x * 0.75 * (-x).exp()
    }

    /// Насколько сжаты мехи.
    fn bellow(&self, partial: f64) -> f64 {
        let x = if self.mode == FIRING { 1.0 - (2.0 - f64::from(self.barrel) - partial) * 0.75 } else { 1.0 - (self.load + self.step * partial).min(1.0) };
        x.clamp(0.0, 1.0) * 0.15
    }
}

fn tooltip(host: &dyn ClientHost, target: &goggles::Target<'_>, tip: &mut goggles::Tooltip<'_>) {
    const DARK_GREEN: u32 = 0xFF00_AA00;
    let Some(stack) = target.data(host).and_then(|d| ammo_in(host, &d)) else { return };
    let Some(ammo) = potato::ammo(stack.item().id(host).as_str()) else { return };
    let tr = |key: &str, args: &[String]| args.iter().fold(host.translate(key).unwrap_or_else(|| key.to_owned()), |s, a| s.replacen("%s", a, 1));
    tip.blank();
    tip.title(format!("{}:", tr("block.aeronautics.mounted_potato_cannon", &[])));
    let mut line = |key: &str, args: &[String], color: u32| tip.spans(1, vec![(tr(&format!("aeronautics.potato_cannon.{key}"), args), color)]);
    line("ammo", &[format!("[{}]", host.hover_name(&stack)), stack.count().to_string()], goggles::GRAY);
    line("attack_damage", &[format!("{:?}", ammo.damage as f32 * DAMAGE)], DARK_GREEN);
    let rpm = target.pos.map_or(0.0, |p| f64::from(kinetics::client_speed(p)));
    if rpm != 0.0 {
        line("reload_ticks", &[format!("{:.0}", 1.0 / charge(rpm, ammo.reload_ticks))], DARK_GREEN);
    }
    line("knockback", &[format!("{:?}", ammo.knockback)], DARK_GREEN);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Куда смотрит ствол модели (юг) после поворотов.
    fn aimed(facing: Direction, first: bool) -> [f64; 3] {
        turns(facing, first).iter().rev().fold([0.0, 0.0, 1.0], |v, (axis, deg)| {
            let (s, c) = f64::from(*deg).to_radians().sin_cos();
            if axis[1] != 0.0 { [v[0] * c + v[2] * s, v[1], v[2] * c - v[0] * s] } else { [v[0] * c - v[1] * s, v[0] * s + v[1] * c, v[2]] }
        })
    }

    #[test]
    fn barrel_points_where_the_block_faces() {
        for f in [Direction::Down, Direction::Up, Direction::North, Direction::South, Direction::West, Direction::East] {
            for first in [false, true] {
                let (a, n) = (aimed(f, first), normal(f));
                assert!((0..3).all(|i| (a[i] - n[i]).abs() < 1e-6), "{f:?} {a:?}");
            }
        }
    }

    #[test]
    fn a_potato_takes_its_reload_at_64_rpm() {
        assert_eq!(charge(64.0, 10), 0.1);
        assert_eq!(charge(-128.0, 10), 0.2);
        assert_eq!(charge(0.0, 10), 0.0);
    }
}
