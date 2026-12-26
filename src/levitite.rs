//! Левитит и его смесь в мире: физика, кристаллизация, поджигание рукой, парящие предметы и
//! соединённые текстуры. Порт `LevititeBlendHelper`, `LevititeCatalystCrystallizationPacket`,
//! `Levitating`, `ItemEntityMixin` и `AeroSpriteShift` (Create Aeronautics, MIT).

use crate::crystal::{Cell, Effect, Kind, Pos, Queue, SIDES, World, beside};
use mod_api::{
    AttachmentCodec, AttachmentType, BlockAndTintGetter, BlockPart, BlockUpdateFlags, Compound, Direction, FaceSpritePicker, Holder, Host,
    LevelRef, LivingRef, LoopContext, ParticleKey, ParticleOptions, PickedFace, Registrar, ServerHost, SoundSource, SpritePick, Tag,
};
use physblock::api::materials::{self, Floating, Material};
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, OnceLock};

pub const BLEND: &str = "physblock_aeronautics:levitite_blend";
const LEVITITE: &str = "physblock_aeronautics:levitite";
const PEARL: &str = "physblock_aeronautics:pearlescent_levitite";

/// `floating_materials/levitite.json`.
pub const FLOATING: Floating = Floating {
    prevent_self_lift: true,
    scale_with_pressure: false,
    scale_friction_with_gravity: true,
    lift_strength: 10.0,
    transition_speed: 3.0,
    slow_vertical_friction: 2.0,
    fast_vertical_friction: 0.1,
    slow_horizontal_friction: 1.5,
    fast_horizontal_friction: 0.05,
};

static QUEUES: LazyLock<Mutex<HashMap<String, Queue>>> = LazyLock::new(Mutex::default);
/// Тики смеси за этот тик мира: `fluid_tick` мир менять не может.
static TICKED: Mutex<Vec<(String, Pos)>> = Mutex::new(Vec::new());

static SAVED: AttachmentType<Compound> = AttachmentType {
    namespace: "physblock_aeronautics",
    name: "levitite",
    default: Compound::new,
    codec: Some(AttachmentCodec { encode: |c| Ok(c.clone()), decode: |c: &Compound| Ok(c.clone()) }),
    copy_on_death: false,
    sync: false,
};

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn encode(q: &Queue) -> Compound {
    let rows = q.cells.iter().map(|c| {
        let n = [c.pos[0], c.pos[1], c.pos[2], c.age, c.attempts, i32::from(c.kind == Kind::Soul), i32::from(c.needs_catalyst), i32::from(c.dormant)];
        Tag::IntArray(n.to_vec().into())
    });
    [("Cells".into(), Tag::List(rows.collect::<Vec<_>>().into()))].into()
}

fn decode(c: &Compound) -> Queue {
    let mut q = Queue::default();
    if let Some(Tag::List(rows)) = c.get(&"Cells".into()) {
        for row in rows.iter() {
            if let Tag::IntArray(n) = row
                && let [x, y, z, age, attempts, soul, needs, dormant] = n[..]
            {
                let kind = if soul != 0 { Kind::Soul } else { Kind::Standard };
                q.cells.push(Cell { pos: [x, y, z], kind, age, attempts, needs_catalyst: needs != 0, dormant: dormant != 0 });
            }
        }
    }
    q
}

struct Game<'a> {
    host: &'a mut dyn ServerHost,
    level: LevelRef,
}

impl Game<'_> {
    fn tagged(&self, pos: Pos, tag: &str) -> bool {
        self.level.block_state(&*self.host, pos).is_some_and(|b| self.host.block_in_tag(b.block(), tag) == Some(true))
    }
}

/// Каким огнём горит блок (`getContextFromBlock`).
fn burning(state: &str, tagged: impl Fn(&str) -> bool) -> Option<Kind> {
    let block = state.split('[').next().unwrap_or(state);
    let has = |p: &str| state.contains(p);
    match block {
        "create:blaze_burner" if !has("blaze=none") => return Some(Kind::Standard),
        "create:lit_blaze_burner" => return Some(if has("flame_type=soul") { Kind::Soul } else { Kind::Standard }),
        _ if has("lit=false") => return None,
        _ => {}
    }
    if tagged("physblock_aeronautics:levitite_catalyzer") {
        Some(Kind::Standard)
    } else if tagged("physblock_aeronautics:levitite_soul_catalyzer") {
        Some(Kind::Soul)
    } else {
        None
    }
}

impl World for Game<'_> {
    fn blend(&self, pos: Pos) -> bool {
        self.level.fluid_state(&*self.host, pos).is_some_and(|f| !f.is_empty() && is_blend(&f.fluid.id(&*self.host)))
    }
    fn source(&self, pos: Pos) -> bool {
        self.level.fluid_state(&*self.host, pos).is_some_and(|f| f.is_source() && is_blend(&f.fluid.id(&*self.host)))
    }
    fn catalyst(&self, pos: Pos) -> Option<Kind> {
        let state = self.level.block_state(&*self.host, pos).and_then(|b| self.host.block_state_string(b))?;
        burning(&state, |t| self.tagged(pos, t))
    }
    fn weights(&self, pos: Pos) -> [i32; 2] {
        ["physblock_aeronautics:levitite_adjacent_catalyzer", "physblock_aeronautics:levitite_adjacent_soul_catalyzer"]
            .map(|t| SIDES.iter().filter(|d| self.tagged(beside(pos, **d), t)).count() as i32)
    }
    fn below(&mut self, n: i32) -> i32 {
        (roll() * f64::from(n)) as i32
    }
    fn crystallize(&mut self, pos: Pos, kind: Kind) {
        let id = if kind == Kind::Soul { PEARL } else { LEVITITE };
        if let Some(state) = self.host.block_state_id(id) {
            let _ = self.level.set_block(self.host, pos, state, BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS);
        }
        for d in SIDES {
            let next = beside(pos, d);
            if self.tagged(next, "physblock_aeronautics:levitite_breakable") && !SIDES.iter().any(|e| self.blend(beside(next, *e))) {
                let _ = self.level.destroy_block(self.host, next, true, None, false);
            }
        }
    }
}

/// Случайное число от 0 до 1.
fn roll() -> f64 {
    static SEED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0x9e37_79b9_7f4a_7c15);
    let mut x = SEED.load(std::sync::atomic::Ordering::Relaxed);
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    SEED.store(x, std::sync::atomic::Ordering::Relaxed);
    (x >> 11) as f64 / (1u64 << 53) as f64
}

pub fn is_blend(id: &str) -> bool {
    id == BLEND || id == "physblock_aeronautics:flowing_levitite_blend"
}

pub fn fluid_tick(dim: &str, pos: Pos, fluid: &str) {
    if is_blend(fluid) {
        lock(&TICKED).push((dim.to_owned(), pos));
    }
}

fn puff(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, particle: ParticleKey, count: i32) {
    let at = pos.map(|x| f64::from(x) + 0.5);
    let _ = level.send_particles(host, &ParticleOptions::simple(particle), None, at, [0.3; 3], 0.0, count);
}

struct Keys {
    flame: ParticleKey,
    soul: ParticleKey,
    smoke: ParticleKey,
}

static KEYS: OnceLock<Keys> = OnceLock::new();

fn flame(keys: &Keys, kind: Kind) -> ParticleKey {
    if kind == Kind::Soul { keys.soul } else { keys.flame }
}

pub fn level_tick(host: &mut dyn ServerHost, level: LevelRef) {
    let Some(keys) = KEYS.get() else { return };
    let dim = level.dimension_id().to_owned();
    let known = lock(&QUEUES).remove(&dim);
    let mut queue = known.unwrap_or_else(|| SAVED.get_existing(host, Holder::Level).ok().flatten().map_or_else(Queue::default, |c| decode(&c)));
    let mut ticked = Vec::new();
    lock(&TICKED).retain(|(d, p)| if *d == dim { ticked.push(*p); false } else { true });
    let busy = !queue.is_idle() || !ticked.is_empty();
    if busy {
        let mut game = Game { host, level };
        for p in ticked {
            queue.fluid_tick(&mut game, p);
        }
        for effect in queue.tick(&mut game) {
            match effect {
                Effect::Started { pos, kind, dormant } => {
                    let _ = level.play_sound(host_of(&mut game), "minecraft:block.fire.extinguish", pos.map(|x| f64::from(x) + 0.5), SoundSource::Blocks, 0.2, 1.5);
                    if !dormant {
                        puff(host_of(&mut game), level, pos, flame(keys, kind), 20);
                    }
                    puff(host_of(&mut game), level, pos, keys.smoke, 15);
                }
                Effect::Failed(pos) => puff(host_of(&mut game), level, pos, keys.smoke, 15),
                Effect::Crystal { pos, kind } => {
                    let at = pos.map(|x| f64::from(x) + 0.5);
                    let _ = level.play_sound(host_of(&mut game), "aeronautics:fluid.levitite_blend.crystallize", at, SoundSource::Blocks, 1.0, 1.0);
                    puff(host_of(&mut game), level, pos, flame(keys, kind), 30);
                    let name = if kind == Kind::Soul { "now_available_in_pink" } else { "unidentified_floating_object" };
                    crate::sky::earn(&dim, pos, name);
                }
            }
        }
        let _ = SAVED.set(host, Holder::Level, encode(&queue));
    }
    lock(&QUEUES).insert(dim, queue);
}

fn host_of<'a>(g: &'a mut Game<'_>) -> &'a mut dyn ServerHost {
    &mut *g.host
}

pub fn unload(dim: &str) {
    lock(&AFLOAT).retain(|(d, ..)| d != dim);
    lock(&QUEUES).remove(dim);
}

// ───────────────────────── соединённые текстуры ─────────────────────────

/// Плитка листа 8×8: стороны `[вверх, вниз, влево, вправо]` и углы
/// `[верх-лево, верх-право, низ-лево, низ-право]`, которые соединены.
fn tile(side: [bool; 4], corner: [bool; 4]) -> [u32; 2] {
    let n = |b: bool, k: u32| if b { k } else { 0 };
    let [up, down, left, right] = side;
    let [tl, tr, bl, br] = corner;
    let plain = [n(up, 1) + n(down, 2), n(left, 1) + n(right, 2)];
    // Одна закрытая сторона: свой ряд, если соединён хоть один дальний угол.
    let row = |y: u32, a: bool, b: bool| if a || b { [n(a, 1) + n(b, 2) - 1, y] } else { plain };
    match side.iter().filter(|s| !**s).count() {
        0 => [plain[0] + n(tr, 1) + n(tl, 2), plain[1] + n(bl, 1) + n(br, 2)],
        1 if !right => row(4, bl, tl),
        1 if !left => row(5, br, tr),
        1 if !down => row(6, tl, tr),
        1 => row(7, bl, br),
        2 if (up && left && tl) || (down && left && bl) || (up && right && tr) || (down && right && br) => [plain[0] + 3, plain[1]],
        _ => plain,
    }
}

struct Joined;

impl FaceSpritePicker for Joined {
    fn pick(&self, face: &PickedFace<'_>, level: &dyn BlockAndTintGetter) -> SpritePick {
        if face.sprite % 2 != 0 {
            return SpritePick::Keep;
        }
        // Направления грани, если смотреть на неё снаружи: вправо, вверх, наружу.
        let (right, up, out): (Pos, Pos, Pos) = match face.side {
            Direction::North => ([-1, 0, 0], [0, 1, 0], [0, 0, -1]),
            Direction::South => ([1, 0, 0], [0, 1, 0], [0, 0, 1]),
            Direction::West => ([0, 0, 1], [0, 1, 0], [-1, 0, 0]),
            Direction::East => ([0, 0, -1], [0, 1, 0], [1, 0, 0]),
            Direction::Up => ([1, 0, 0], [0, 0, -1], [0, 1, 0]),
            Direction::Down => ([1, 0, 0], [0, 0, 1], [0, -1, 0]),
        };
        let own = face.state.block();
        let joins = |r: i32, u: i32| {
            let p = [0, 1, 2].map(|i| face.pos[i] + right[i] * r + up[i] * u);
            // Сосед, закрытый спереди таким же блоком, на грани не виден.
            level.block_state(p).block() == own && level.block_state(beside(p, out)).block() != own
        };
        let [x, y] = tile([joins(0, 1), joins(0, -1), joins(-1, 0), joins(1, 0)], [joins(-1, 1), joins(1, 1), joins(-1, -1), joins(1, -1)]);
        let (x, y) = (x as f32 / 8.0, y as f32 / 8.0);
        SpritePick::Sprite { sprite: face.sprite + 1, uv: [x, y, x + 0.125, y + 0.125] }
    }
}

pub fn pickers(e: &mut mod_api::RegisterFaceSpritePickersEvent<'_>) {
    let sprites = ["levitite", "pearlescent_levitite"].iter().flat_map(|n| [format!("aeronautics:block/{n}"), format!("aeronautics:block/{n}_connected")]);
    e.pickers.register(Arc::new(Joined), vec![LEVITITE.into(), PEARL.into()], sprites.collect());
}

pub fn fluid_models(e: &mut mod_api::RegisterFluidModelsEvent<'_>) {
    let mut m = mod_api::FluidModel::default();
    m.fluid = BLEND.into();
    m.still = Some("aeronautics:fluid/levitite_blend_still".into());
    m.flowing = Some("aeronautics:fluid/levitite_blend_flow".into());
    e.models.push(m);
}

// ───────────────────────── звуки и регистрация ─────────────────────────

struct Block;

#[mod_api::horizon_part]
impl BlockPart for Block {
    fn sound_type(&self, _: &dyn LoopContext, e: &mut mod_api::SoundTypeEvent<'_>) {
        e.sound.volume = 1.0;
        e.sound.pitch = 1.0;
        e.sound.break_sound = "aeronautics:block.levitite.break".into();
        e.sound.place = "aeronautics:block.levitite.place".into();
    }
}

pub fn floats(id: &str) -> bool {
    matches!(id, LEVITITE | PEARL)
}

pub fn register(r: &mut dyn Registrar) {
    let _ = KEYS.set(Keys {
        flame: r.particle_key("minecraft:flame"),
        soul: r.particle_key("minecraft:soul_fire_flame"),
        smoke: r.particle_key("minecraft:smoke"),
    });
    for id in [LEVITITE, PEARL] {
        materials::set(id, Material::weight(1.0).floating(FLOATING));
        let block = r.block_key(id);
        r.block_part(block, Block);
    }
}

// ───────────────────────── поджечь рукой ─────────────────────────

const LIGHTERS: &str = "physblock_aeronautics:levitite_catalyzer";
const SOUL_LIGHTERS: &str = "physblock_aeronautics:levitite_soul_catalyzer";
const KEPT: &str = "physblock_aeronautics:levitite_catalyzer_no_consume";

fn item_in(host: &dyn Host, stack: &mod_api::ItemStack, tag: &str) -> bool {
    let Ok(tag) = mod_api::Identifier::parse(tag) else { return false };
    host.tags().key(&tag).and_then(|t| host.tags().is_in_tag(stack.item(), t)) == Some(true)
}

fn lighter(host: &dyn Host, stack: &mod_api::ItemStack) -> bool {
    item_in(host, stack, LIGHTERS) || item_in(host, stack, SOUL_LIGHTERS)
}

/// Источник смеси под прицелом (луч видит жидкость).
pub fn aimed(host: &dyn Host, player: mod_api::PlayerRef) -> Option<Pos> {
    let e = player.entity();
    let (at, dir) = (e.eye_position(host)?, e.view_vector(host)?);
    let reach = LivingRef::new(e).attribute_value(host, "minecraft:block_interaction_range").unwrap_or(4.5);
    let end = [0, 1, 2].map(|i| at[i] + dir[i] * reach);
    let level = e.level(host)?;
    let hit = level.clip(host, at, end, mod_api::ClipBlock::Collider, mod_api::ClipFluid::SourceOnly)?;
    (!hit.miss && level.fluid_state(host, hit.block).is_some_and(|f| is_blend(&f.fluid.id(host)))).then_some(hit.block)
}

/// Клик огнём: `true` — его забрала смесь, и ставить факел на дно не нужно.
pub fn click(side: mod_api::HostSide, player: u128, hand: mod_api::Hand, stack: &mod_api::ItemStack) -> bool {
    if hand != mod_api::Hand::Main {
        return false;
    }
    match side {
        mod_api::HostSide::Server(host) => {
            let Some(p) = lighter(&*host, stack).then(|| host.player(player)).flatten() else { return false };
            let (Some(pos), Some(level)) = (aimed(&*host, p), p.entity().level(&*host)) else { return false };
            ignite(host, level, p, hand, stack, pos);
            true
        }
        mod_api::HostSide::Client(host) => lighter(&*host, stack) && host.player(player).is_some_and(|p| aimed(&*host, p).is_some()),
    }
}

/// Дремать смесь уже не будет.
fn ignite(host: &mut dyn ServerHost, level: LevelRef, player: mod_api::PlayerRef, hand: mod_api::Hand, stack: &mod_api::ItemStack, pos: Pos) {
    let soul = item_in(&*host, stack, SOUL_LIGHTERS);
    let living = LivingRef::new(player.entity());
    if !item_in(&*host, stack, KEPT) {
        if host.max_damage(stack.item()).is_some_and(|d| d > 0) {
            let slot = if hand == mod_api::Hand::Main { mod_api::EquipmentSlot::MainHand } else { mod_api::EquipmentSlot::OffHand };
            let _ = living.hurt_and_break(host, slot, 1);
        } else if player.has_infinite_materials(&*host) != Some(true) {
            let _ = living.set_hand_item(host, hand, stack.clone().shrink(1));
        }
    }
    let _ = living.swing(host, hand, true);
    let dim = level.dimension_id().to_owned();
    let mut queue = lock(&QUEUES).remove(&dim).unwrap_or_default();
    let mut game = Game { host, level };
    let kind = crate::crystal::spread_kind(&mut game, if soul { Kind::Soul } else { Kind::Standard }, pos);
    queue.add(&mut game, pos, kind, false, false);
    lock(&QUEUES).insert(dim, queue);
}

// ───────────────────────── парящие предметы ─────────────────────────

/// Предметы на земле, которые не падают, и во сколько раз они замедляются за тик.
static AFLOAT: Mutex<Vec<(String, mod_api::EntityRef, f64)>> = Mutex::new(Vec::new());

fn drag(item: &str) -> Option<f64> {
    match item {
        LEVITITE | PEARL | "physblock_aeronautics:music_disc_cloud_skipper" => Some(0.93),
        "physblock_aeronautics:end_stone_powder" => Some(0.85),
        _ => None,
    }
}

pub fn joined(host: &mut dyn ServerHost, e: &mod_api::EntityJoinLevelEvent<'_>) {
    if e.kind != "minecraft:item" {
        return;
    }
    let Some(entity) = host.entity(e.entity) else { return };
    let stack = host.item_entity(entity).and_then(|i| i.stack(&*host));
    let Some(stack) = stack else { return };
    crate::sky::joined(&*host, e.dimension, entity, &stack);
    if let Some(k) = drag(&stack.item().id(&*host)) {
        let _ = entity.set_no_gravity(host, true);
        float(e.dimension, entity, k);
    }
}

/// Предмет парит и теряет скорость в `k` раз за тик.
pub fn float(dim: &str, entity: mod_api::EntityRef, k: f64) {
    lock(&AFLOAT).push((dim.to_owned(), entity, k));
}

pub fn drift(host: &mut dyn ServerHost, level: LevelRef) {
    let dim = level.dimension_id().to_owned();
    let mine: Vec<_> = lock(&AFLOAT).extract_if(.., |(d, ..)| *d == dim).collect();
    let mut kept = Vec::with_capacity(mine.len());
    for (d, entity, k) in mine {
        // Нет скорости — предмет подобрали или выгрузили; при загрузке он войдёт в мир снова.
        if let Some(v) = entity.velocity(&*host) {
            if v != [0.0; 3] {
                let _ = entity.set_velocity(host, v.map(|x| x * k));
            }
            kept.push((d, entity, k));
        }
    }
    lock(&AFLOAT).append(&mut kept);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tiles_follow_the_sheet() {
        assert_eq!(tile([false; 4], [false; 4]), [0, 0]);
        assert_eq!(tile([true; 4], [true; 4]), [6, 6]);
        assert_eq!(tile([true; 4], [false; 4]), [3, 3]);
        assert_eq!(tile([true, false, true, false], [true, false, false, false]), [4, 1]);
        assert_eq!(tile([true, true, true, false], [true, false, true, false]), [2, 4]);
        assert_eq!(tile([false, true, true, true], [false, false, true, true]), [2, 7]);
    }

    #[test]
    fn fire_kinds() {
        let none = |_: &str| false;
        assert_eq!(burning("create:blaze_burner[blaze=smouldering]", none), Some(Kind::Standard));
        assert_eq!(burning("create:blaze_burner[blaze=none]", none), None);
        assert_eq!(burning("create:lit_blaze_burner[flame_type=soul]", none), Some(Kind::Soul));
        assert_eq!(burning("minecraft:campfire[lit=false]", |_| true), None);
    }

    #[test]
    fn the_queue_survives_saving() {
        let mut q = Queue::default();
        q.cells.push(Cell { pos: [1, -60, 3], kind: Kind::Soul, age: 12, attempts: 4, needs_catalyst: true, dormant: false });
        assert_eq!(decode(&encode(&q)), q);
    }
}
