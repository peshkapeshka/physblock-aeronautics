//! Портативный двигатель: жжёт печное топливо и крутит вал, от торта всполоха — вдвое быстрее.
//! Поведение и анимация — как у `PortableEngineBlock(Entity)`, `PortableEngineRenderer`
//! Create Simulated (MIT), `THIRD_PARTY_NOTICES.md`.

use crate::gas_fx::rand;
use mod_api::{
    BlockEntityClientTickEvent, BlockEntityClientTicksEvent, BlockEntityPart, BlockEntityRef, BlockEntitySubmitEvent, BlockEntityTickEvent, BlockEntityTickReply, BlockEntityTicksEvent, BlockEntityUpdateTagEvent, BlockPart, BlockState,
    BlockUpdateFlags, ClientHost, Compound, Direction, Host, HostTransaction, ITEMS, Identifier, InteractionResult, ItemResource, ItemStack, ModContainer, NeighbourUpdate, ParticleKey, ParticleOptions, Registrar, ResourceHandler, ServerHost, SoundPlay,
    SoundSource, Tag, Transaction,
};
use physblock::api::kinetics::{self, KineticBlock};
use physblock::api::values::Modes;
use physblock::api::arm::{self, ArmPoint};
use physblock::api::{State, clicks, display, draw, goggles, heat};
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, MutexGuard, OnceLock};

const COLORS: [&str; 16] = ["white", "orange", "magenta", "light_blue", "yellow", "lime", "pink", "gray", "light_gray", "cyan", "purple", "blue", "brown", "green", "red", "black"];
const TAIL: &str = "_portable_engine";
const CAKE: &str = "create:creative_blaze_cake";
/// Месяц горения считается бесконечным.
const INFINITE: i32 = 20 * 3600 * 24 * 30;
const SPEED: f32 = 32.0;
const BURN: &str = "BurnTime";
const HOT: &str = "SuperHeated";
const EATING: &str = "EatingCake";
/// Клиенту: предмет, сколько его и сколько горит один.
const FUEL: &str = "PbFuel";
const COUNT: &str = "PbCount";
const NEXT: &str = "PbNext";
const NEXT_HOT: &str = "PbNextHot";
const PARTS: [&str; 7] = ["exhaust_pipe_left", "exhaust_pipe_right", "exhaust_outlet_left", "exhaust_outlet_right", "hatch_bottom", "hatch_top", "mouth"];

type Pos = [i32; 3];

/// Вид двигателя на клиенте.
#[derive(Clone, Copy, Default)]
struct Look {
    angle: f32,
    speed: f32,
    heat: [f32; 2],
    hatch: [f32; 2],
    ticks: f32,
}

static KEYS: OnceLock<[ParticleKey; 3]> = OnceLock::new();
static LOOKS: LazyLock<Mutex<HashMap<Pos, Look>>> = LazyLock::new(Default::default);
/// Сила компаратора и сколько тиков осталось: сейчас и всего.
static BURNS: LazyLock<Mutex<HashMap<(String, Pos), [i32; 2]>>> = LazyLock::new(Default::default);

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn int(nbt: &Compound, key: &str) -> i32 {
    crate::hot_air::int(nbt, key).unwrap_or(0)
}

fn item(host: &dyn Host, id: &str) -> Option<ItemStack> {
    ItemStack::new(host.item_key(&Identifier::parse(id).ok()?)?, 1)
}

fn flag(nbt: &Compound, key: &str) -> bool {
    matches!(nbt.get(&key.into()), Some(Tag::Byte(1)))
}

fn dye(item: &str) -> Option<&str> {
    item.strip_prefix("minecraft:")?.strip_suffix("_dye").filter(|c| COLORS.contains(c))
}

fn engine(block: &str) -> bool {
    block.strip_prefix("physblock_aeronautics:").and_then(|s| s.strip_suffix(TAIL)).is_some_and(|c| COLORS.contains(&c))
}

fn path(kind: &str, part: &str) -> String {
    format!("simulated:block/portable_engine/{kind}{part}")
}

/// `convertToDirection`: вперёд по оси — как есть, назад — наоборот.
fn spin(state: &State<'_>, hot: bool) -> f32 {
    let along = matches!(state.facing(), Some(Direction::South | Direction::East));
    let turn = if state.is("reversed") { -1.0 } else { 1.0 };
    SPEED * turn * if along { 1.0 } else { -1.0 } * if hot { 2.0 } else { 1.0 }
}

fn power(burn: i32) -> i32 {
    if burn > 0 { (burn / 200).min(14) + 1 } else { 0 }
}

fn total(burn: i32, count: i32, next: i32) -> i32 {
    burn.saturating_add(count.saturating_mul(next))
}

pub fn register(r: &mut dyn Registrar) {
    let _ = KEYS.set(["minecraft:smoke", "minecraft:flame", "minecraft:soul_fire_flame"].map(|id| r.particle_key(id)));
    for color in COLORS {
        let id = format!("physblock_aeronautics:{color}{TAIL}");
        let kind = KineticBlock::new(&id).front_shaft().stress_capacity(64.0).register(r);
        let _ = r.block_entity_part(&kind, Part);
        let key = r.block_key(&id);
        r.block_container(&key, ModContainer { slots: 1, faces: std::array::from_fn(|_| vec![0]), inputs: vec![0], outputs: vec![0], menu: None });
        r.block_capability_before_game(&ITEMS, &key, |_, _, _, be| Some(Box::new(Slot(be?)) as Box<dyn ResourceHandler<ItemResource>>));
        Modes::icons("reversed", "create.contraptions.windmill.rotation_direction")
            .mode("false", "create.generic.clockwise", [10, 3])
            .mode("true", "create.generic.counter_clockwise", [11, 3])
            .register(&id);
        clicks::takes(&id, |_, held| held != "create:wrench" && held != "minecraft:air");
        goggles::info(&id, tooltip);
        // `PortableEngineInteractionPoint` — `DepotPoint`.
        arm::point(&id, |_| Some(ArmPoint::top().target([0.5, 0.875, 0.5])));
        display::choice(
            &id,
            "simulated.display_source.portable_engine.data",
            "PortableEngineSelection",
            &["simulated.display_source.portable_engine.current_burn", "simulated.display_source.portable_engine.total_burn"],
            |_, level, pos, chosen| {
                let burn = *lock(&BURNS).get(&(level.dimension_id().to_owned(), pos))?;
                Some(if burn[0] >= INFINITE { "∞".into() } else { number(f64::from(burn[usize::from(chosen == 1)]) / 20.0) })
            },
        );
    }
    for kind in ["", "heated/", "superheated/"] {
        for part in PARTS {
            draw::load_model(&path(kind, part));
        }
    }
}

pub(crate) fn number(v: f64) -> String {
    let s = format!("{v:.2}");
    s.trim_end_matches('0').trim_end_matches('.').to_owned()
}

/// `getTime`.
fn time(seconds: i32) -> String {
    let (h, m, s) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    match (h, m) {
        (0, 0) => format!("{s}s"),
        (0, _) => format!("{m}m {s:02}s"),
        (_, 0) => format!("{h}h 00m {s}s"),
        _ => format!("{h}h {m:02}m {s:02}s"),
    }
}

fn tooltip(host: &dyn ClientHost, target: &goggles::Target<'_>, tip: &mut goggles::Tooltip<'_>) {
    const GRAY: u32 = goggles::GRAY;
    let Some(data) = target.data(host) else { return };
    let tr = |key: &str| host.translate(&format!("simulated.portable_engine.{key}")).unwrap_or_else(|| key.to_owned());
    let row = |tip: &mut goggles::Tooltip<'_>, key: &str, value: (String, u32)| {
        let line = tr(key);
        let (a, b) = line.split_once("%s").unwrap_or((&line, ""));
        tip.spans(1, vec![(a.to_owned(), GRAY), value, (b.to_owned(), GRAY)]);
    };
    let (burn, count, next) = (int(&data, BURN), int(&data, COUNT), int(&data, NEXT));
    let (hot, endless) = (flag(&data, HOT), burn >= INFINITE);
    tip.title(format!("{}:", tr("tooltip_name")));
    if !endless {
        let name = match data.get(&FUEL.into()) {
            Some(Tag::String(s)) if count > 0 => Some(s.to_string_lossy()),
            _ => None,
        };
        let value = name.map_or_else(|| (tr("none"), goggles::RED), |n| (format!("{} x{count}", item(host, &n).map_or(n, |s| host.hover_name(&s))), 0xFF55_FF55));
        row(tip, if count > 0 && next == 0 { "byproduct" } else { "fuel" }, value);
    }
    if burn > 0 {
        let all = total(burn, count, next) / 20;
        let value = if endless || next >= INFINITE { (tr("infinite"), 0xFFFF_55FF) } else { (time(all), if hot { goggles::GOLD } else { goggles::AQUA }) };
        row(tip, "time", value);
        if hot && endless {
            tip.value(tr("superheated"), goggles::GOLD);
        } else if hot {
            let left = time(if flag(&data, NEXT_HOT) { all } else { burn / 20 });
            tip.value(tr("superheated_time").replacen("%s", &left, 1), goggles::GOLD);
        }
    }
}

// ───────────────────────── топливо ─────────────────────────

struct Slot(BlockEntityRef);

impl Slot {
    fn stack(&self, host: &dyn Host) -> Option<ItemStack> {
        self.0.item_slot(host, 0).ok().flatten().filter(|s| s.count() > 0)
    }
}

fn burns(host: &dyn Host, stack: &ItemStack) -> i32 {
    host.item_burn_time(stack.item()).unwrap_or(0)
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
    fn capacity(&self, host: &mut dyn ServerHost, _: usize, resource: &ItemResource) -> u32 {
        host.max_stack_size(resource.as_stack().item()).unwrap_or(64).min(64)
    }
    fn insert(&self, host: &mut dyn ServerHost, tx: &Transaction, _: usize, resource: &ItemResource, amount: u32) -> u32 {
        let mut new = resource.as_stack().clone();
        if burns(&*host, &new) <= 0 {
            return 0;
        }
        let held = self.stack(&*host);
        if held.as_ref().is_some_and(|h| !(h.same_item(&new) && h.same_components(&new))) {
            return 0;
        }
        let old = held.map_or(0, |h| h.count());
        let n = amount.min(host.max_stack_size(new.item()).unwrap_or(64).min(64).saturating_sub(old));
        if n == 0 || new.set_count(old + n).is_err() || self.0.set_item_slot(host, tx, 0, Some(new)) != Ok(true) {
            return 0;
        }
        n
    }
    fn extract(&self, host: &mut dyn ServerHost, tx: &Transaction, _: usize, resource: &ItemResource, amount: u32) -> u32 {
        let Some(held) = self.stack(&*host) else { return 0 };
        let want = resource.as_stack();
        let n = amount.min(held.count());
        if n == 0 || !(held.same_item(want) && held.same_components(want)) {
            return 0;
        }
        let left = held.shrink(n);
        if self.0.set_item_slot(host, tx, 0, left) == Ok(true) { n } else { 0 }
    }
}

struct Part;

/// `useItemOn`: краска, творческий торт, топливо; пустой рукой или другим предметом — забрать.
fn click(host: &mut dyn ServerHost, c: &mod_api::BlockClick<'_>) -> Option<InteractionResult> {
    let player = host.player(c.player)?;
    let level = player.entity().level(&*host)?;
    let be = host.block_entity(level, c.pos)?;
    let at = c.pos.map(|v| f64::from(v) + 0.5);
    let held = mod_api::LivingRef::new(player.entity()).hand_item(&*host, c.hand).filter(|s| s.count() > 0 && s.item().id(&*host) != "minecraft:air");
    let name = held.as_ref().map(|s| s.item().id(&*host).as_str().to_owned()).unwrap_or_default();
    if name == "create:wrench" {
        return None;
    }
    let slot = Slot(be);
    let old = slot.stack(&*host);
    if held.is_none() && old.is_none() {
        return None;
    }
    if let Some(color) = dye(&name) {
        let text = level.block_state(&*host, c.pos).and_then(|s| host.block_state_string(s))?;
        let rest = &text[State::new(&text).id().len()..];
        let _ = level.play_sound(host, "minecraft:item.dye.use", at, SoundSource::Blocks, 1.0, 1.1 - rand() as f32 * 0.2);
        let new = format!("physblock_aeronautics:{color}{TAIL}{rest}");
        if new != text {
            // У каждого цвета своя блок-сущность: топливо и огонь переносятся.
            let data = be.data(&*host)?;
            let _ = host.transaction(|h, tx| be.set_item_slot(h, tx, 0, None).map_err(|_| ()));
            let id = host.block_state_id(&new)?;
            let _ = level.set_block(host, c.pos, id, BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS | BlockUpdateFlags::SUPPRESS_DROPS);
            let be = host.block_entity(level, c.pos)?;
            let mut keep = Compound::default();
            for key in [BURN, HOT] {
                if let Some(v) = data.get(&key.into()) {
                    keep.insert(key.into(), v.clone());
                }
            }
            let _ = be.merge_data(host, keep);
            let _ = host.transaction(|h, tx| be.set_item_slot(h, tx, 0, old.clone()).map_err(|_| ()));
            host.block_entity_sync(c.pos);
        }
        return Some(InteractionResult::SuccessServer);
    }
    let data = be.data(&*host).unwrap_or_default();
    let (mut burn, mut hot) = (int(&data, BURN), flag(&data, HOT));
    if name == CAKE {
        match (burn >= INFINITE, hot) {
            (true, true) => (burn, hot) = (0, false),
            (true, false) => hot = true,
            _ => burn = INFINITE,
        }
        let mut change = Compound::default();
        change.insert(BURN.into(), Tag::Int(burn));
        change.insert(HOT.into(), Tag::Byte(hot.into()));
        let _ = be.merge_data(host, change);
    } else {
        if held.as_ref().is_some_and(|s| burns(&*host, s) <= 0) {
            return Some(InteractionResult::Fail);
        }
        let hand = mod_api::LivingRef::new(player.entity());
        match (&held, &old) {
            (Some(new), old) if old.as_ref().is_none_or(|o| o.same_item(new) && o.same_components(new)) => {
                let n = host.transaction(|h, tx| Ok::<_, ()>(slot.insert(h, tx, 0, &ItemResource::of(new), new.count()))).unwrap_or(0);
                if n > 0 {
                    let _ = hand.set_hand_item(host, c.hand, new.clone().shrink(n));
                }
            }
            (_, Some(old)) => {
                if !host.transaction(|h, tx| be.set_item_slot(h, tx, 0, None).map_err(|_| ())).unwrap_or(false) {
                    return None;
                }
                if player.give_stack(host, old.clone()).is_err() {
                    let _ = level.spawn_item(host, at[0], at[1] + 0.5, at[2], old.clone(), 10);
                }
                let _ = level.play_sound(host, "minecraft:entity.item.pickup", at, SoundSource::Players, 0.2, 1.0 + rand() as f32);
            }
            _ => {}
        }
        if let Some(s) = slot.stack(&*host) {
            let next = burns(&*host, &s);
            if next < INFINITE && burn < INFINITE && total(burn, s.count() as i32, next) >= 20 * 60 * 60 * 10 {
                crate::sky::give(host, player, "that_should_do_for_now");
            }
        }
    }
    if slot.stack(&*host).is_some() {
        crate::sky::give(host, player, "steamless_engine");
    }
    host.block_entity_sync(c.pos);
    Some(InteractionResult::SuccessServer)
}

#[mod_api::horizon_part]
impl BlockPart for Part {
    fn state_for_placement(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::StateForPlacementEvent<'_>) -> Option<Option<BlockState>> {
        let text = level.state_string(e.state)?;
        let look = [Direction::South, Direction::West, Direction::North, Direction::East][((e.context.yaw / 90.0).round() as i32).rem_euclid(4) as usize];
        let around = [Direction::North, Direction::South, Direction::West, Direction::East].into_iter().filter(|d| {
            let n = crate::link_receivers::normal(*d);
            let p = [e.context.pos.x + n[0], e.context.pos.y + n[1], e.context.pos.z + n[2]];
            kinetics::shaft_towards(level, p, physblock::api::opposite(*d))
        });
        // Один вал рядом — к нему; на разных осях или без валов — по взгляду.
        let near: Vec<_> = around.collect();
        let across = |d: &Direction| matches!(d, Direction::West | Direction::East);
        let same = near.iter().all(|d| across(d) == across(&near[0]));
        let facing = match near.last() {
            Some(d) if same && !e.context.sneaking => *d,
            _ if e.context.sneaking => physblock::api::opposite(look),
            _ => look,
        };
        level.block_state_id(&State::new(&text).with("facing", crate::velocity_sensor::name(facing))).map(Some)
    }

    fn use_item_on(&self, host: &mut dyn ServerHost, e: &mut mod_api::UseItemOnEvent<'_>) -> Option<InteractionResult> {
        click(host, e.click)
    }

    fn use_without_item(&self, host: &mut dyn ServerHost, e: &mut mod_api::UseWithoutItemEvent<'_>) -> Option<InteractionResult> {
        click(host, e.click)
    }

    fn has_analog_output(&self, _: &dyn mod_api::LevelHost, e: &mut mod_api::HasAnalogOutputEvent) {
        e.output = true;
    }

    fn analog_output(&self, _: &dyn mod_api::LevelHost, e: &mut mod_api::AnalogOutputEvent) {
        let key = (e.dimension.key().id().to_owned(), [e.pos.x, e.pos.y, e.pos.z]);
        e.output = lock(&BURNS).get(&key).map_or(0, |b| if b[0] >= INFINITE || b[1] >= INFINITE { 15 } else { power(b[1]) });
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
        let Some(mut text) = host.block_state_string(id).filter(|s| engine(State::new(s).id())) else { return };
        let Some(facing) = State::new(&text).facing() else { return };
        let at = e.pos.map(|v| f64::from(v) + 0.5);
        let stack = e.entity.items.first().cloned().flatten().filter(|s| s.count() > 0);
        let (was, was_hot, was_eating) = (int(&e.entity.nbt, BURN), flag(&e.entity.nbt, HOT), flag(&e.entity.nbt, EATING));
        let (mut burn, mut hot, mut eating) = (was, was_hot, false);
        let mut sync = false;
        if burn > 0 && burn < INFINITE {
            burn -= 1;
        }
        let mut left = stack.clone();
        if burn <= 0
            && let Some(s) = &stack
        {
            burn = burns(&*host, s);
            hot = burn > 0 && heat::superheats(&*host, s);
            if burn > 0 {
                left = match (s.count(), s.item().id(&*host).as_str() == "minecraft:lava_bucket") {
                    (1, true) => item(&*host, "minecraft:bucket"),
                    (1, false) => None,
                    _ => s.clone().shrink(1),
                };
                e.entity.items = vec![left.clone()];
                sync = true;
            }
        }
        if burn <= 0 {
            hot = false;
        }
        // Торт у дверцы: двигатель откусывает раз в три секунды.
        let n = crate::link_receivers::normal(facing);
        let mouth = [0, 1, 2].map(|i| e.pos[i] - n[i]);
        if level.game_time(&*host).unwrap_or(1) % 60 == 0
            && let Some(cake) = level.block_state(&*host, mouth).and_then(|s| host.block_state_string(s)).filter(|s| s.starts_with("minecraft:cake"))
        {
            eating = true;
            let bites = State::new(&cake).number("bites").unwrap_or(0);
            let next = if bites < 6 { State::new(&cake).with("bites", &(bites + 1).to_string()) } else { "minecraft:air".into() };
            if let Some(id) = host.block_state_id(&next) {
                let _ = level.set_block(host, mouth, id, BlockUpdateFlags::CLIENTS);
            }
            burn = burn.saturating_add(100);
            let _ = level.play_sound(host, "minecraft:entity.generic.eat", at, SoundSource::Blocks, 1.0, 1.0);
        }
        let lit = burn > 0;
        let turning = kinetics::speed(&*host, e.pos);
        if lit != State::new(&text).is("lit") {
            // Вал уже крутят в другую сторону — двигатель подстраивается.
            if lit && turning != 0.0 && turning.signum() != spin(&State::new(&text), hot).signum() {
                let flip = if State::new(&text).is("reversed") { "false" } else { "true" };
                text = State::new(&text).with("reversed", flip);
            }
            text = State::new(&text).with("lit", if lit { "true" } else { "false" });
            if let Some(new) = host.block_state_id(&text) {
                let _ = level.set_block(host, e.pos, new, BlockUpdateFlags::CLIENTS);
            }
            if lit {
                let _ = level.play_sound(host, "simulated:block.portable_engine.activate", at, SoundSource::Blocks, 0.125 + rand() as f32 * 0.125, 0.75 - rand() as f32 * 0.25);
                let flame = KEYS.get().map(|k| k[1]);
                let from = [0, 1, 2].map(|i| at[i] - f64::from(n[i]) * 0.53 - if i == 1 { 0.1 } else { 0.0 });
                if let Some(key) = flame {
                    let _ = level.send_particles(host, &ParticleOptions::simple(key), None, from, [0.05; 3], 0.01, 2);
                }
            }
        }
        kinetics::set_generated_speed(&*host, e.pos, if lit { spin(&State::new(&text), hot) } else { 0.0 });
        let (count, next) = left.as_ref().map_or((0, 0), |s| (s.count() as i32, burns(&*host, s)));
        let now = [burn, total(burn, count, next)];
        let before = lock(&BURNS).insert((dim, e.pos), now).unwrap_or([-1; 2]);
        if power(before[1]) != power(now[1]) || (before[0] >= INFINITE) != (burn >= INFINITE) {
            let _ = level.update_neighbors(host, e.pos, id, NeighbourUpdate::OutputSignal);
        }
        let nbt = &mut e.entity.nbt;
        nbt.insert(BURN.into(), Tag::Int(burn));
        for (key, v) in [(HOT, hot), (EATING, eating), (NEXT_HOT, left.as_ref().is_some_and(|s| heat::superheats(&*host, s)))] {
            nbt.insert(key.into(), Tag::Byte(v.into()));
        }
        let name = left.as_ref().map(|s| s.item().id(&*host).as_str().to_owned()).unwrap_or_default();
        let shown = [int(nbt, COUNT), int(nbt, NEXT)] != [count, next];
        nbt.insert(FUEL.into(), Tag::String(name.as_str().into()));
        nbt.insert(COUNT.into(), Tag::Int(count));
        nbt.insert(NEXT.into(), Tag::Int(next));
        if burn != was || shown || hot != was_hot || eating != was_eating {
            *e.reply = BlockEntityTickReply::Changed;
        }
        // Время горения клиент досчитывает по этим отметкам.
        if sync || shown || hot != was_hot || eating != was_eating || lit != (was > 0) || burn > was || burn % 20 == 0 && lit && burn < INFINITE {
            host.block_entity_sync(e.pos);
        }
    }

    fn block_entity_update_tag(&self, e: &mut BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        let mut out = Compound::default();
        for key in [BURN, HOT, EATING, FUEL, COUNT, NEXT, NEXT_HOT] {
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
        let (lit, hot, eating) = (int(nbt, BURN) > 0, flag(nbt, HOT), flag(nbt, EATING));
        let Some(player) = host.local_player() else { return };
        let Some(level) = player.entity().level(&*host) else { return };
        let Some(text) = level.block_state(&*host, e.pos).and_then(|s| host.block_state_string(s)) else { return };
        let state = State::new(&text);
        let Some(facing) = state.facing() else { return };
        let cell = e.pos.map(|v| f64::from(v) + 0.5);
        let at = physblock::api::bodies::shown(cell);
        let eye = player.entity().eye_position(&*host).unwrap_or(at);
        let far = (0..3).map(|i| (eye[i] - at[i]).powi(2)).sum::<f64>().sqrt();
        let reach = mod_api::LivingRef::new(player.entity()).attribute_value(&*host, "minecraft:block_interaction_range").unwrap_or(4.5) + 0.7;
        let held = mod_api::LivingRef::new(player.entity()).hand_item(&*host, mod_api::Hand::Main).filter(|s| s.count() > 0);
        let opens = far < reach && held.is_some_and(|s| burns(&*host, &s) > 0);
        let mut looks = lock(&LOOKS);
        if looks.len() > 4096 {
            looks.clear();
        }
        let l = looks.entry(e.pos).or_default();
        l.ticks += 1.0;
        let goal = if lit { spin(&state, hot) } else { 0.0 };
        l.speed += (goal - l.speed) / 8.0;
        let to = if lit { 1.0 } else { 0.0 };
        let rate = if l.heat[1] > to { 0.1 } else { 0.02 };
        l.heat = [l.heat[1], l.heat[1] + (to - l.heat[1]) * rate];
        if (l.heat[1] - to).abs() < 0.004 {
            l.heat[1] = to;
        }
        let step = if opens { 1.35 } else { -1.35 } * if eating { -5.0 } else { 1.0 };
        l.hatch = [l.hatch[1], (l.hatch[1] + step).clamp(0.0, 10.0)];
        let turn = l.speed * 0.3;
        let phase = (l.angle % 90.0).abs() - 45.0;
        l.angle = (l.angle + turn) % 360.0;
        let open = l.hatch[1] > 0.0;
        drop(looks);
        if phase > 0.0 && phase < turn.abs() {
            if far < 8.0 {
                let _ = host.play_local_sound(&SoundPlay::at("simulated:block.portable_engine.puff", SoundSource::Blocks, at).with_volume((1.0 - far / 8.0) as f32), 0);
            }
            if rand() < 0.05 {
                let _ = host.play_local_sound(&SoundPlay::at("simulated:block.portable_engine.ambient", SoundSource::Blocks, at).with_volume(0.8), 0);
            }
        }
        if !lit {
            return;
        }
        let n = crate::link_receivers::normal(facing).map(f64::from);
        let right = [n[2], 0.0, -n[0]];
        let jitter = |k: f64| [0; 3].map(|_| (rand() * 2.0 - 1.0) * k);
        let mut puffs = Vec::new();
        for side in [-1.0, 1.0] {
            if rand() < 0.25 {
                let j = jitter(1.0 / 16.0);
                puffs.push((0, [0, 1, 2].map(|i| cell[i] + n[i] * 0.5 + right[i] * 0.5 * side + j[i] + if i == 1 { 11.0 / 16.0 - 0.5 } else { 0.0 }), jitter(0.01)));
            }
        }
        if open && rand() < 0.08 {
            let j = jitter(0.1);
            let flame = if hot { 2 } else { 1 };
            puffs.push((flame, [0, 1, 2].map(|i| cell[i] - n[i] * 0.53 + j[i] * (1.0 - n[i].abs()) - if i == 1 { 0.1 } else { 0.0 }), [0.0; 3]));
        }
        for (name, from, v) in puffs {
            if let Some(keys) = KEYS.get() {
                let _ = host.add_particle(&ParticleOptions::simple(keys[name]), physblock::api::bodies::shown(from), v);
            }
        }
    }

    fn block_entity_submit(&self, host: &dyn ClientHost, e: &mut BlockEntitySubmitEvent<'_>) {
        let Some(text) = host.block_state_string(e.state) else { return };
        let state = State::new(&text);
        let Some(facing) = state.facing() else { return };
        let l = lock(&LOOKS).get(&e.pos).copied().unwrap_or_default();
        let d = &mut *e.draw;
        let p = d.partial();
        let mix = |v: [f32; 2]| v[0] + (v[1] - v[0]) * p;
        let (heat, hatch) = (mix(l.heat), (mix(l.hatch) / 10.0 * std::f32::consts::FRAC_PI_2).sin());
        let lit = state.is("lit");
        let warm = if flag(&e.entity.nbt, HOT) { "superheated/" } else { "heated/" };
        d.still();
        d.push();
        let turn = match facing {
            Direction::West => -90.0,
            Direction::North => 180.0,
            Direction::East => 90.0,
            _ => 0.0,
        };
        d.rotate_about([0.0, 1.0, 0.0], turn, [0.5; 3]);
        let beat = (l.ticks + p) / 20.0 * 7.0;
        let pulse = |t: f32, k: f32| ((t.sin() + 0.65).max(0.0) - 0.65) * k * heat + 1.0;
        for (kind, alpha) in [("", 1.0), (warm, heat)] {
            if alpha <= 0.0 {
                continue;
            }
            let glow = !kind.is_empty();
            let paint = |d: &mut dyn mod_api::BlockEntityDrawContext, part: &str, alpha: f32| {
                let argb = ((alpha.clamp(0.0, 1.0) * 255.0) as u32) << 24 | 0xFF_FFFF;
                if glow { draw::flat(d, &path(kind, part), argb) } else { draw::model(d, &path(kind, part)) }
            };
            if !glow || lit {
                let shown = if glow { 1.0 - hatch } else { 1.0 };
                d.push();
                d.rotate_about([1.0, 0.0, 0.0], -(hatch * 0.65).to_degrees(), [0.5, 4.9 / 16.0, 3.7 / 16.0]);
                paint(d, "hatch_bottom", shown);
                d.pop();
                paint(d, "hatch_top", shown);
                if glow == lit {
                    d.push();
                    d.rotate_about([0.0, 1.0, 0.0], 180.0, [0.5; 3]);
                    paint(d, "mouth", 1.0);
                    d.pop();
                }
            }
            for (side, x, pivot, tilt) in [("right", 14.0, 13.6, -7.5), ("left", 2.0, 2.2, 7.5)] {
                let center = [x / 16.0, 10.0 / 16.0, 0.5f32];
                for (part, size) in [("exhaust_pipe_", pulse(beat, 0.033)), ("exhaust_outlet_", pulse(beat - 1.15, 0.03))] {
                    d.push();
                    d.translate(center.map(|c| c * (1.0 - size)));
                    d.scale([size; 3]);
                    if part == "exhaust_outlet_" {
                        d.rotate_about([0.0, 1.0, 0.0], tilt, [pivot / 16.0, 10.2 / 16.0, 11.0 / 16.0]);
                    }
                    paint(d, &format!("{part}{side}"), alpha);
                    d.pop();
                }
            }
        }
        d.pop();
    }
}

pub fn unload(dim: &str) {
    lock(&BURNS).retain(|(d, _), _| d != dim);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speed_follows_facing_and_heat() {
        let s = |f: &str, r: bool| format!("physblock_aeronautics:red_portable_engine[facing={f},lit=true,reversed={r}]");
        assert_eq!(spin(&State::new(&s("south", false)), false), 32.0);
        assert_eq!(spin(&State::new(&s("north", false)), true), -64.0);
        assert_eq!(spin(&State::new(&s("west", true)), false), 32.0);
        assert!(engine("physblock_aeronautics:light_blue_portable_engine") && !engine("physblock_aeronautics:red_handle"));
    }

    #[test]
    fn comparator_and_time_match_the_original() {
        assert_eq!([0, 1, 199, 200, 1600, 9000].map(power), [0, 1, 1, 2, 9, 15]);
        assert_eq!([5, 65, 3600, 3665].map(time), ["5s", "1m 05s", "1h 00m 0s", "1h 01m 05s"]);
        assert_eq!(total(100, 64, i32::MAX), i32::MAX);
    }
}
