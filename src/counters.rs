//! Накопитель и индуктор редстоуна: выход растёт и падает по единице за выбранный промежуток.
//! Поведение — как у `RedstoneAccumulatorBlock(Entity)` и `RedstoneInductorBlock(Entity)`
//! Create Simulated (MIT), `THIRD_PARTY_NOTICES.md`.

use crate::velocity_sensor::redstone;
use mod_api::{
    BlockEntityClientTickEvent, BlockEntityClientTicksEvent, BlockEntityPart, BlockEntitySubmitEvent, BlockEntityTickEvent, BlockEntityTickReply, BlockEntityTicksEvent, BlockEntityUpdateTagEvent, BlockFace, BlockPart, BlockState,
    BlockUpdateFlags, ClientHost, Compound, Direction, Host, InteractionResult, LevelRef, NeighbourUpdate, ParticleKey, ParticleOptions, Registrar, ServerHost, SoundSource, SupportType, Tag,
};
use mod_api::RandomSource;
use physblock::api::{State, clicks, draw, values, wrench};
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, MutexGuard, OnceLock};

pub const ACCUMULATOR: &str = "physblock_aeronautics:redstone_accumulator";
pub const INDUCTOR: &str = "physblock_aeronautics:redstone_inductor";
/// Погасшая шкала — модель из jar, стоит у угла клетки.
const DIAL: &str = "simulated:block/redstone_accumulator/diode";
/// Горящая — своя оболочка вокруг неё.
const GLOW: &str = "physblock_aeronautics:block/accumulator_glow";
const COIL: &str = "simulated:block/redstone_inductor/redstone_indicator";

const DELAY: &str = "PbDelay";
const OUTPUT: &str = "PbOutput";
const WAIT: &str = "PbWait";
const DEFAULT: i32 = 10;
const HOUR: i32 = 60 * 60 * 20;

type Pos = [i32; 3];

/// Счётчик блока: что на выходе и сколько тиков ждёт следующий шаг.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Counter {
    output: i32,
    wait: i32,
}

static WORLDS: LazyLock<Mutex<HashMap<String, HashMap<Pos, Counter>>>> = LazyLock::new(Default::default);
/// Шкалы на экране: сейчас и в прошлый тик.
static DIALS: LazyLock<Mutex<HashMap<Pos, [f32; 2]>>> = LazyLock::new(Default::default);
static DUST: OnceLock<ParticleKey> = OnceLock::new();

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Counter {
    /// `RedstoneAccumulatorBlockEntity.tick`: сзади прибавляют, сбоку убавляют, вместе — стоит.
    fn accumulate(&mut self, back: bool, side: bool, delay: i32) {
        if back && side {
            return;
        }
        if !back && !side {
            self.wait = 0;
        }
        if self.wait != delay {
            self.wait = (self.wait + 1).min(delay);
        } else if back || side {
            self.output = (self.output + if back { 1 } else { -1 }).clamp(0, 15);
            self.wait = 0;
        }
    }

    /// `RedstoneInductorBlockEntity.tick`: выход догоняет вход; без промежутка — повторяет его.
    fn follow(&mut self, input: i32, powered: bool, delay: i32) {
        if self.output == 0 && !powered {
            self.wait = 0;
        }
        if delay != 0 && self.wait >= delay {
            self.wait = 0;
            self.output += (input - self.output).signum();
        } else if delay == 0 && self.wait > 2 {
            self.wait = 0;
            self.output = input;
        }
        self.wait += 1;
    }
}

pub fn register(r: &mut dyn Registrar) {
    let _ = DUST.set(r.particle_key("minecraft:dust"));
    for id in [ACCUMULATOR, INDUCTOR] {
        let kind = r.block_entity_type(id).blocks(&[id]).build();
        let _ = r.block_entity_part(&kind, Part);
        wrench::allow(id);
        // Лёгкие, как повторитель (`sable:diode`).
        crate::materials::set(id, crate::materials::Material::weight(0.25).volume(0.25));
    }
    for m in [DIAL, GLOW, COIL] {
        draw::load_model(m);
    }
    // Накопитель переключается от клика любым предметом, индуктор — любым, кроме ключа.
    clicks::takes(ACCUMULATOR, |_, _| true);
    clicks::takes(INDUCTOR, |_, held| held != "create:wrench");
    values::Interval {
        key: DELAY,
        title: "block.simulated.redstone_accumulator.input_delay",
        min: 2,
        max: HOUR,
        default: DEFAULT,
        ticks: 19,
        zero: None,
        click: None,
        inverts: true,
        center: [0.5, 6.6 / 16.0, 0.5],
    }
    .register(ACCUMULATOR);
    values::Interval {
        key: DELAY,
        title: "create.logistics.redstone_interval",
        min: 0,
        max: HOUR,
        default: DEFAULT,
        ticks: 60,
        zero: Some(|s| if s.is("inverted") { "block.simulated.redstone_inductor.invert" } else { "block.simulated.redstone_inductor.copy" }),
        click: Some(|host, level, pos, _| drop(toggle(host, level, pos))),
        inverts: true,
        center: [0.5, 5.5 / 16.0, 0.5],
    }
    .register(INDUCTOR);
}

fn int(data: &Compound, key: &str) -> Option<i32> {
    match data.get(&key.into()) {
        Some(Tag::Int(v)) => Some(*v),
        _ => None,
    }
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

fn next(p: Pos, d: Direction) -> Pos {
    let s = step(d);
    [0, 1, 2].map(|i| p[i] + s[i])
}

/// Направление по часовой стрелке, если смотреть сверху.
fn clockwise(d: Direction) -> Direction {
    match d {
        Direction::North => Direction::East,
        Direction::East => Direction::South,
        Direction::South => Direction::West,
        _ => Direction::North,
    }
}

fn opposite(d: Direction) -> Direction {
    clockwise(clockwise(d))
}

/// Вход: `facing` смотрит на того, кто ставил блок; выход — с другой стороны.
fn back(state: &State<'_>) -> Direction {
    state.facing().filter(|d| !matches!(d, Direction::Up | Direction::Down)).unwrap_or(Direction::North)
}

fn text_at(host: &dyn Host, level: LevelRef, pos: Pos) -> Option<String> {
    level.block_state(host, pos).and_then(|s| host.block_state_string(s))
}

fn held(dimension: &str, pos: Pos) -> i32 {
    lock(&WORLDS).get(dimension).and_then(|w| w.get(&pos)).map_or(0, |c| c.output)
}

/// Сигнал с учётом переворота.
fn signal(state: &State<'_>, output: i32) -> i32 {
    if state.is("inverted") { 15 - output } else { output }
}

/// `updateFacingBlock`: соседи блока и соседи того, на кого он смотрит.
fn notify(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, id: BlockState, front: Direction) {
    for at in [pos, next(pos, front)] {
        let _ = level.update_neighbors(host, at, id, NeighbourUpdate::Neighbours);
    }
}

fn toggle(host: &mut dyn ServerHost, level: LevelRef, pos: Pos) -> Option<()> {
    let text = text_at(&*host, level, pos)?;
    let state = State::new(&text);
    let was = state.is("inverted");
    let mut new = state.with("inverted", if was { "false" } else { "true" });
    if state.id() == ACCUMULATOR {
        let on = signal(&State::new(&new), held(level.dimension_id(), pos)) > 0;
        new = State::new(&new).with("powering", if on { "true" } else { "false" });
    }
    let id = host.block_state_id(&new)?;
    level.set_block(host, pos, id, BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS).ok()?;
    notify(host, level, pos, id, opposite(back(&state)));
    let at = pos.map(|v| f64::from(v) + 0.5);
    let _ = level.play_sound(host, "minecraft:block.lever.click", at, SoundSource::Blocks, 0.3, if was { 0.5 } else { 0.6 });
    Some(())
}

fn click(host: &mut dyn ServerHost, click: &mod_api::BlockClick<'_>) -> Option<InteractionResult> {
    let player = host.player(click.player)?;
    let level = player.entity().level(&*host)?;
    let text = text_at(&*host, level, click.pos)?;
    if State::new(&text).id() == INDUCTOR {
        let wrench = click.stack.is_some_and(|s| s.item().id(&*host) == "create:wrench");
        if wrench || player.may_build(&*host) != Some(true) || player.entity().is_shift_key_down(&*host) == Some(true) {
            return None;
        }
    }
    toggle(host, level, click.pos)?;
    Some(InteractionResult::SuccessServer)
}

struct Part;

#[mod_api::horizon_part]
impl BlockPart for Part {
    fn state_for_placement(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::StateForPlacementEvent<'_>) -> Option<Option<BlockState>> {
        let text = level.state_string(e.state)?;
        // Выходом от игрока, как все диоды.
        let quarter = ((e.context.yaw / 90.0 + 0.5).floor() as i32).rem_euclid(4) as usize;
        level.block_state_id(&State::new(&text).with("facing", ["north", "east", "south", "west"][quarter])).map(Some)
    }

    fn can_survive(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::CanSurviveEvent) -> Option<bool> {
        level.face_sturdy([e.pos.x, e.pos.y - 1, e.pos.z], BlockFace::Up, SupportType::Rigid)
    }

    /// Как всякий диод, без опоры снизу выпадает.
    fn update_shape(&self, level: &mut dyn mod_api::LevelTicksHost, e: &mut mod_api::UpdateShapeEvent) -> Option<BlockState> {
        let held = e.direction != mod_api::Direction::Down || level.face_sturdy([e.pos.x, e.pos.y - 1, e.pos.z], BlockFace::Up, SupportType::Rigid) != Some(false);
        if held { None } else { level.block_state_id("minecraft:air") }
    }

    fn is_signal_source(&self, _: &dyn mod_api::LevelHost, e: &mut mod_api::IsSignalSourceEvent) {
        e.source = true;
    }

    fn block_signal(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::BlockSignalEvent) {
        let Some(text) = level.state_string(e.state) else { return };
        let state = State::new(&text);
        // Диоды питают блок перед собой и напрямую.
        e.signal = if step(e.face) == step(opposite(back(&state))) { signal(&state, held(e.dimension.key().id(), [e.pos.x, e.pos.y, e.pos.z])) } else { 0 };
    }

    fn should_redstone_wire_connect_to(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::ShouldRedstoneWireConnectToEvent) {
        let Some(text) = level.state_string(e.state) else { return };
        let state = State::new(&text);
        let front = step(back(&state));
        e.connected = e.direction.is_some_and(|d| step(d)[1] == 0 && (state.id() == ACCUMULATOR || (step(d)[0] != 0) == (front[0] != 0)));
    }

    fn use_item_on(&self, host: &mut dyn ServerHost, e: &mut mod_api::UseItemOnEvent<'_>) -> Option<InteractionResult> {
        click(host, e.click)
    }

    fn use_without_item(&self, host: &mut dyn ServerHost, e: &mut mod_api::UseWithoutItemEvent<'_>) -> Option<InteractionResult> {
        click(host, e.click)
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
        let Some(text) = text_at(&*host, level, e.pos) else { return };
        let state = State::new(&text);
        let below = next(e.pos, Direction::Down);
        if level.block_face_sturdy(&*host, below, BlockFace::Up, SupportType::Rigid) == Some(false) {
            let _ = level.destroy_block(host, e.pos, true, None, false);
            return;
        }
        let input = back(&state);
        let delay = int(&e.entity.nbt, DELAY).unwrap_or(DEFAULT);
        let read = |d: Direction| level.signal(&*host, next(e.pos, d), d).unwrap_or(0);
        let behind = read(input);
        let accumulator = state.id() == ACCUMULATOR;
        let side = accumulator && [clockwise(input), opposite(clockwise(input))].into_iter().any(|d| read(d) > 0);
        let saved = Counter { output: int(&e.entity.nbt, OUTPUT).unwrap_or(0), wait: int(&e.entity.nbt, WAIT).unwrap_or(0) };
        let (old, now) = {
            let mut worlds = lock(&WORLDS);
            let c = worlds.entry(dim).or_default().entry(e.pos).or_insert(saved);
            // Блок мог встать на место другого: выход помнят данные.
            if c.output != saved.output {
                *c = saved;
            }
            let old = *c;
            if accumulator {
                c.accumulate(behind > 0, side, delay);
            } else {
                c.follow(behind, state.is("powered"), delay);
            }
            (old, *c)
        };
        let word = |v: bool| if v { "true" } else { "false" };
        let mut new = state.with("powered", word(behind > 0));
        if accumulator {
            new = State::new(&new).with("side_powered", word(side));
            new = State::new(&new).with("powering", word(signal(&state, now.output) > 0));
        }
        let turned = old.output != now.output;
        // Долгое ожидание сохраняется раз в секунду, выход — сразу.
        if turned || now.wait != saved.wait && now.wait % 20 == 0 {
            e.entity.nbt.insert(OUTPUT.into(), Tag::Int(now.output));
            e.entity.nbt.insert(WAIT.into(), Tag::Int(now.wait));
            *e.reply = BlockEntityTickReply::Changed;
        }
        let Some(id) = host.block_state_id(&new) else { return };
        if new != text {
            let _ = level.set_block(host, e.pos, id, BlockUpdateFlags::CLIENTS);
        }
        if turned {
            host.block_entity_sync(e.pos);
            notify(host, level, e.pos, id, opposite(input));
        }
    }

    fn block_entity_update_tag(&self, e: &mut BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        let mut out = Compound::default();
        for key in [DELAY, OUTPUT] {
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
        let target = int(&e.entity.nbt, OUTPUT).unwrap_or(0) as f32;
        let mut dials = lock(&DIALS);
        if dials.len() > 4096 {
            dials.clear();
        }
        let d = dials.entry(e.pos).or_insert([target; 2]);
        d[1] = d[0];
        d[0] += (target - d[0]) * 0.4;
    }

    fn block_entity_submit(&self, host: &dyn ClientHost, e: &mut BlockEntitySubmitEvent<'_>) {
        let Some(text) = host.block_state_string(e.state) else { return };
        let state = State::new(&text);
        let [now, old] = lock(&DIALS).get(&e.pos).copied().unwrap_or_else(|| [int(&e.entity.nbt, OUTPUT).unwrap_or(0) as f32; 2]);
        let pos = e.pos;
        let d = &mut *e.draw;
        let level = (old + (now - old) * d.partial()).clamp(0.0, 15.0) / 15.0;
        d.push();
        let turn = match back(&state) {
            Direction::North => 180.0,
            Direction::East => 90.0,
            Direction::West => -90.0,
            _ => 0.0,
        };
        d.rotate_about([0.0, 1.0, 0.0], turn, [0.5; 3]);
        if state.id() == ACCUMULATOR {
            d.push();
            d.translate([0.5, 0.0, 0.5]);
            draw::model(d, DIAL);
            d.pop();
            // Степень выравнивает яркость на глаз, как в оригинале.
            let shine = (level.powf(1.5) * 255.0) as u32;
            if shine > 0 {
                draw::flat(d, GLOW, shine << 24 | 0xFF_FFFF);
            }
        } else {
            d.translate([0.5, 0.0, 0.5]);
            draw::tinted(d, COIL, redstone(level));
        }
        d.pop();
        values::render(d, pos);
    }
}

/// Красная пыль над работающим блоком (`animateTick`).
pub fn sparkle(host: &mut dyn ClientHost, e: &mut mod_api::BlockAnimateTickEvent<'_>) {
    let Some(text) = host.block_state_string(e.state) else { return };
    let state = State::new(&text);
    if state.id() != ACCUMULATOR && state.id() != INDUCTOR {
        return;
    }
    let busy = state.is("powered") || lock(&DIALS).get(&e.pos).is_some_and(|d| d[0] > 0.01);
    if busy && e.random.next_float() < 0.25 && let Some(&dust) = DUST.get() {
        let _ = host.add_particle(&ParticleOptions::dust(dust, [1.0, 0.0, 0.0], 1.0), e.pos.map(|v| f64::from(v) + 0.5), [0.0; 3]);
    }
}

pub fn unload() {
    lock(&WORLDS).clear();
    lock(&DIALS).clear();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accumulator_steps_once_per_delay_and_freezes_between_two_inputs() {
        let mut c = Counter::default();
        let mut run = |back, side, ticks| {
            for _ in 0..ticks {
                c.accumulate(back, side, 10);
            }
            c
        };
        assert_eq!(run(true, false, 10).output, 0);
        assert_eq!(run(true, false, 1), Counter { output: 1, wait: 0 });
        assert_eq!(run(true, true, 50), Counter { output: 1, wait: 0 });
        assert_eq!(run(true, false, 11 * 20).output, 15);
        assert_eq!(run(false, false, 50).output, 15);
        assert_eq!(run(false, true, 11 * 3 + 1).output, 12);
    }

    #[test]
    fn inductor_walks_to_the_input_or_copies_it() {
        let mut c = Counter::default();
        for _ in 0..11 {
            c.follow(7, true, 10);
        }
        assert_eq!(c.output, 1);
        for _ in 0..200 {
            c.follow(7, true, 10);
        }
        assert_eq!(c.output, 7);
        for _ in 0..200 {
            c.follow(0, false, 10);
        }
        assert_eq!(c.output, 0);
        for _ in 0..4 {
            c.follow(9, true, 0);
        }
        assert_eq!(c.output, 9);
    }
}
