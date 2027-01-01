//! Лазерная указка, лазерный датчик и оптический датчик.
//! Поведение — как у `LaserPointer*`, `LaserSensor*`, `OpticalSensor*` и `LaserBehaviour`
//! Create Simulated (MIT), `THIRD_PARTY_NOTICES.md`.

use mod_api::{
    BlockEntityClientTickEvent, BlockEntityClientTicksEvent, BlockEntityPart, BlockEntitySubmitEvent, BlockEntityTickEvent, BlockEntityTickReply, BlockEntityTicksEvent, BlockEntityUpdateTagEvent, BlockPart, BlockState, BlockUpdateFlags,
    ClientHost, Compound, Direction, Host, Identifier, InteractionResult, ItemStack, LevelRef, NeighbourUpdate, PipelineBlend, PipelineQuad, Registrar, RenderPipeline, RenderPipelineRef, ServerHost, SoundSource, Tag, WorldDepth,
};
use physblock::api::bodies::{self, Bodies};
use physblock::api::filters::{self, Place};
use physblock::api::{State, clicks, clipboard, display, draw, fluids, rays, values, wrench};
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, MutexGuard};

pub const POINTER: &str = "physblock_aeronautics:laser_pointer";
pub const SENSOR: &str = "physblock_aeronautics:laser_sensor";
pub const OPTICAL: &str = "physblock_aeronautics:optical_sensor";
const BEAM: &str = "physblock_aeronautics:laser_beam";
const LENS_ON: &str = "simulated:block/laser_pointer/lens_on";
const LENS_OFF: &str = "simulated:block/laser_pointer/lens_off";

const RANGE: &str = "PbRange";
const COLOR: &str = "PbColor";
const RAINBOW: &str = "PbRainbow";
const POWER: &str = "PbSignal";
/// До какого существа достал луч: клиент сам существ не ищет. −1 — ни до какого: данные у
/// клиента сливаются, и пропавший ключ остался бы прежним.
const STOP: &str = "PbStop";
const OPACITY: &str = "PbOpacity";

const POINTER_RANGE: i32 = 100;
const OPTICAL_RANGE: i32 = 15;
/// Цвет аметистовой линзы.
const AMETHYST: i32 = 0xBC76FF;
const LENS_TAG: &str = "physblock_aeronautics:laser_point_lens";
const RAINBOW_TAG: &str = "physblock_aeronautics:laser_point_rainbow";
/// Датчик не мигает чаще, чем раз в столько тиков.
const COOLDOWN: i32 = 3;

type Pos = [i32; 3];

/// Луч блока: чего хочет сам блок и куда луч попал.
#[derive(Clone, Debug)]
struct Ray {
    seen: u64,
    dir: Pos,
    range: f64,
    fluids: bool,
    /// Чем светит указка; None — оптический датчик, живых он не замечает.
    light: Option<Light>,
    hit: Option<rays::Hit>,
    /// Расстояние до существа, если оно ближе блока.
    stop: Option<f64>,
    cast: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Light {
    power: i32,
    color: i32,
    rainbow: bool,
}

/// Что лазерный датчик увидел за тик и что уже отдаёт.
#[derive(Clone, Debug, Default, PartialEq)]
struct Eye {
    seen: u64,
    /// Куда он смотрит и какой свет принимает (None — любой).
    face: Pos,
    wants: Option<Light>,
    now: i32,
    next: i32,
    caught: i32,
    wait: i32,
    near: Option<f64>,
    caught_near: Option<f64>,
}

#[derive(Default)]
struct World {
    tick: u64,
    rays: HashMap<Pos, Ray>,
    eyes: HashMap<Pos, Eye>,
    /// Сила сигнала оптических датчиков.
    signals: HashMap<Pos, i32>,
}

/// Луч на экране.
#[derive(Clone, Copy)]
struct Shine {
    tick: u64,
    dir: Pos,
    width: f64,
    range: f64,
    length: f64,
    alpha: f32,
    rgb: u32,
    /// Оттенок, с которого начинается радуга.
    hue: Option<f64>,
}

static WORLDS: LazyLock<Mutex<HashMap<String, World>>> = LazyLock::new(Default::default);
static SHINES: LazyLock<Mutex<(u64, HashMap<Pos, Shine>)>> = LazyLock::new(Default::default);
static PIPELINE: Mutex<Option<RenderPipelineRef>> = Mutex::new(None);

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn register(r: &mut dyn Registrar) {
    for id in [POINTER, SENSOR, OPTICAL] {
        let kind = r.block_entity_type(id).blocks(&[id]).build();
        let _ = match id {
            POINTER => r.block_entity_part(&kind, Pointer),
            SENSOR => r.block_entity_part(&kind, Sensor),
            _ => r.block_entity_part(&kind, Optical),
        };
        wrench::allow(id);
    }
    for m in [LENS_ON, LENS_OFF] {
        draw::load_model(m);
    }
    wrench::on_use(POINTER, |host, u| {
        let Some(facing) = u.state.facing() else { return false };
        if !step(u.face).iter().zip(step(facing)).all(|(a, b)| a.abs() == b.abs()) {
            return false;
        }
        let text = u.state.with("inverted", if u.state.is("inverted") { "false" } else { "true" });
        let Some(id) = host.block_state_id(&text) else { return false };
        u.level.set_block(host, u.pos, id, BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS).is_ok()
    });
    range(POINTER, "simulated.laser_pointer.max_length", POINTER_RANGE);
    range(OPTICAL, "simulated.optical_sensor.max_length", OPTICAL_RANGE);
    clipboard::settings(POINTER, "LaserPointer", &[COLOR, RAINBOW]);
    clipboard::settings(OPTICAL, "OpticalSensor", &[OPACITY]);
    filters::Slot { places, accepts: |host, s| light_of(host, s).is_some() }.register(SENSOR);
    filters::Slot { places, accepts: |_, _| true }.register(OPTICAL);
    clicks::takes(POINTER, |_, held| dye(held).is_some() || matches!(held, "minecraft:amethyst_shard" | "minecraft:nether_star"));
    clicks::takes(OPTICAL, |_, held| dye(held).is_some_and(|c| gray(c).is_some()));
    display::choice(SENSOR, "simulated.display_source.laser_sensor.data", "LaserSensorSelection", &["simulated.display_source.laser_sensor.laser_distance"], |host, level, pos, _| {
        let dim = level.dimension().id(&*host)?.to_string();
        Some(lock(&WORLDS).get(&dim)?.eyes.get(&pos)?.near.map(blocks).unwrap_or_default())
    });
    display::choice(
        OPTICAL,
        "simulated.display_source.optical_sensor.data",
        "OpticalSensorSelection",
        &["simulated.display_source.optical_sensor.detected_block", "simulated.display_source.optical_sensor.block_distance"],
        |host, level, pos, chosen| {
            let text = level.block_state(&*host, pos).and_then(|s| host.block_state_string(s))?;
            let dim = level.dimension().id(&*host)?.to_string();
            let hit = lock(&WORLDS).get(&dim)?.rays.get(&pos)?.hit.filter(|_| State::new(&text).is("powered"));
            let Some(hit) = hit else { return Some("No Block Detected".into()) };
            if chosen == 1 {
                return Some(blocks(hit.distance));
            }
            let found = level.block_state(&*host, hit.block).and_then(|s| host.block_state_string(s))?;
            display::block_name(&*host, State::new(&found).id())
        },
    );
    bodies::on_tick(cast);
}

fn blocks(v: f64) -> String {
    let n = crate::velocity_sensor::number(v);
    let one = n == "1";
    format!("{n} block{}", if one { "" } else { "s" })
}

fn range(id: &str, title: &'static str, max: i32) {
    values::Amount {
        key: RANGE,
        side_key: None,
        title,
        row: if id == OPTICAL { "simulated.unit.length_blocks" } else { "Value" },
        above: None,
        format: "%s",
        min: 1,
        max: values::Limit::Fixed(max),
        step: 1,
        default: max,
        clipboard: "Settings",
        slot: |s, face, _| (face == look(s).map(|v| -v)).then(|| (face, middle(face))),
    }
    .register(id);
}

/// Окошко посреди грани, на полпикселя внутрь.
fn middle(face: Pos) -> [f64; 3] {
    face.map(|v| 0.5 + f64::from(v) * 7.5 / 16.0)
}

/// Окошки фильтра датчиков: сверху и снизу, а у лежащих — по оси `facing`.
fn places(s: &State<'_>) -> Vec<Place> {
    let facing = s.facing().map_or([0, 0, -1], step);
    let axis = if s.get("target") == Some("wall") { [0, 1, 0] } else { facing };
    [axis, axis.map(|v| -v)]
        .into_iter()
        .map(|face| Place { face, center: middle(face), turn: if face == [0, 1, 0] { 180.0 - angle(facing) } else { 0.0 } })
        .collect()
}

/// Угол стороны света от юга, градусы.
fn angle(d: Pos) -> f32 {
    match d {
        [1, 0, 0] => 90.0,
        [0, 0, -1] => 180.0,
        [-1, 0, 0] => 270.0,
        _ => 0.0,
    }
}

/// Куда светит указка или смотрит датчик.
fn look(s: &State<'_>) -> Pos {
    match s.get("target") {
        Some("ceiling") => [0, 1, 0],
        Some("floor") => [0, -1, 0],
        _ => s.facing().map_or([0, 0, -1], step),
    }
}

fn name(d: Pos) -> &'static str {
    match d {
        [0, -1, 0] => "down",
        [0, 1, 0] => "up",
        [0, 0, 1] => "south",
        [-1, 0, 0] => "west",
        [1, 0, 0] => "east",
        _ => "north",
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

/// Сторона, ближайшая к взгляду, и то же без вертикали.
fn gaze(yaw: f32, pitch: f32) -> (Pos, Pos) {
    let (sy, cy) = yaw.to_radians().sin_cos();
    let (sp, cp) = pitch.to_radians().sin_cos();
    let flat = if sy.abs() > cy.abs() { [-sy.signum() as i32, 0, 0] } else { [0, 0, cy.signum() as i32] };
    let level = sy.abs().max(cy.abs()) * cp;
    (if sp.abs() > level { [0, -sp.signum() as i32, 0] } else { flat }, flat)
}

/// Цвет текста красителя.
fn dye(item: &str) -> Option<i32> {
    Some(match item.strip_prefix("minecraft:")?.strip_suffix("_dye")? {
        "white" => 0xFFFFFF,
        "orange" => 0xFF681F,
        "magenta" => 0xFF00FF,
        "light_blue" => 0x9AC0CD,
        "yellow" => 0xFFFF00,
        "lime" => 0xBFFF00,
        "pink" => 0xFF69B4,
        "gray" => 0x808080,
        "light_gray" => 0xD3D3D3,
        "cyan" => 0x00FFFF,
        "purple" => 0xA020F0,
        "blue" => 0x0000FF,
        "brown" => 0x8B4513,
        "green" => 0x00FF00,
        "red" => 0xFF0000,
        "black" => 0x000000,
        _ => return None,
    })
}

/// Непрозрачность луча оптического датчика от серого красителя.
fn gray(color: i32) -> Option<f32> {
    let [_, r, g, b] = color.to_be_bytes();
    (r == g && g == b).then(|| (f32::from(r) / 255.0).powi(2))
}

/// Свет, который задаёт предмет: краситель, аметист или звезда Незера.
fn light_of(host: &dyn Host, item: &ItemStack) -> Option<Light> {
    if let Some(color) = dye(item.item().id(host).as_str()) {
        return Some(Light { power: 0, color, rainbow: false });
    }
    if filters::in_tag(host, item, LENS_TAG) {
        return Some(Light { power: 0, color: AMETHYST, rainbow: false });
    }
    filters::in_tag(host, item, RAINBOW_TAG).then_some(Light { power: 0, color: -1, rainbow: true })
}

/// Принимает ли датчик с фильтром `wants` такой луч.
fn suits(wants: Option<Light>, light: Light) -> bool {
    wants.is_none_or(|w| w.rainbow == light.rainbow && (w.rainbow || w.color == light.color))
}

fn int(data: &Compound, key: &str) -> Option<i32> {
    match data.get(&key.into()) {
        Some(Tag::Int(v)) => Some(*v),
        Some(Tag::Byte(v)) => Some(i32::from(*v)),
        _ => None,
    }
}

fn float(data: &Compound, key: &str) -> Option<f32> {
    match data.get(&key.into()) {
        Some(Tag::Float(v)) => Some(f32::from_bits(*v)),
        _ => None,
    }
}

fn stop_of(data: &Compound) -> Option<f64> {
    float(data, STOP).map(f64::from).filter(|v| *v >= 0.0)
}

/// Свет указки по её данным.
fn light(state: &State<'_>, data: &Compound) -> Light {
    let power = int(data, POWER).unwrap_or(0);
    Light {
        power: if state.is("inverted") { 15 - power } else { power },
        color: int(data, COLOR).unwrap_or(AMETHYST),
        rainbow: int(data, RAINBOW) == Some(1),
    }
}

/// Сигнал оптического датчика: чем ближе блок, тем сильнее.
fn strength(range: f64, distance: f64) -> i32 {
    ((range - distance) * 15.0 / range).round() as i32
}

impl Eye {
    /// Тик датчика: true — сигнал изменился.
    fn tick(&mut self) -> bool {
        let mut changed = false;
        if self.now != self.next {
            let toggles = (self.now == 0) != (self.next == 0);
            if !toggles || self.wait <= 0 {
                self.now = self.next;
                changed = true;
                if toggles {
                    self.wait = COOLDOWN;
                }
            }
        }
        self.wait = (self.wait - 1).max(0);
        self.next = std::mem::take(&mut self.caught);
        self.near = self.caught_near.take();
        changed
    }
}

fn middle_of(e: mod_api::EntityRef, host: &dyn Host) -> Option<[f64; 3]> {
    let [lo, hi] = e.bounding_box(host)?;
    Some([0, 1, 2].map(|i| (lo[i] + hi[i]) / 2.0))
}

fn far(a: [f64; 3], b: [f64; 3]) -> f64 {
    (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f64>().sqrt()
}

/// Концы луча в сетке блока.
fn ends(pos: Pos, dir: Pos, range: f64) -> [[f64; 3]; 2] {
    [0.5, 0.5 + range].map(|k| [0, 1, 2].map(|i| f64::from(pos[i]) + 0.5 + f64::from(dir[i]) * k))
}

/// Все лучи уровня — раз в тик: позы построек есть только здесь.
fn cast(host: &mut dyn ServerHost, b: &mut Bodies<'_>) {
    let mut list = {
        let mut worlds = lock(&WORLDS);
        let Some(world) = worlds.get_mut(b.dimension) else { return };
        world.tick += 1;
        let now = world.tick;
        world.rays.retain(|_, r| r.seen + 2 >= now);
        world.eyes.retain(|_, e| e.seen + 2 >= now);
        let World { rays, signals, .. } = world;
        signals.retain(|p, _| rays.contains_key(p));
        rays.clone()
    };
    for (pos, r) in &mut list {
        let [from, to] = ends(*pos, r.dir, r.range);
        let (from, to) = match b.at(*pos) {
            Some(body) => match (b.to_world(body, from), b.to_world(body, to)) {
                (Some(a), Some(c)) => (a, c),
                _ => continue,
            },
            None => (from, to),
        };
        r.hit = b.ray(&*host, from, to, r.fluids);
        r.cast = true;
        r.stop = r.light.and_then(|_| {
            let found = b.level.ray_trace_entities(&*host, from, to, 0.1, None)?;
            // Отметки и картинки — не существа: у них нет тела, которое закрыло бы луч.
            let e = found.into_iter().find(|h| !h.entity.kind(&*host).map(|k| k.id(&*host).to_string()).is_some_and(|t| t.ends_with("_display") || matches!(t.as_str(), "minecraft:marker" | "minecraft:interaction")))?;
            let d = far(from, middle_of(e.entity, &*host)?);
            r.hit.is_none_or(|h| d < h.distance).then_some(d)
        });
    }
    let mut worlds = lock(&WORLDS);
    let Some(world) = worlds.get_mut(b.dimension) else { return };
    for r in list.values() {
        let (Some(light), Some(hit), None) = (r.light, r.hit, r.stop) else { continue };
        if let Some(eye) = world.eyes.get_mut(&hit.block).filter(|e| e.face == hit.face && suits(e.wants, light)) {
            eye.caught = eye.caught.max(light.power);
            eye.caught_near = Some(eye.caught_near.map_or(hit.distance, |d| d.min(hit.distance)));
        }
    }
    world.rays = list;
}

pub fn unload(dim: &str) {
    lock(&WORLDS).remove(dim);
}

struct Here {
    dim: String,
    level: LevelRef,
    text: String,
}

fn here(host: &dyn ServerHost, pos: Pos) -> Option<Here> {
    let dim = host.dimension().to_owned();
    let level = host.level(&dim)?;
    let text = level.block_state(host, pos).and_then(|s| host.block_state_string(s))?;
    Some(Here { dim, level, text })
}

/// Записать луч блока и взять, куда он попал в прошлый раз.
fn aim(dim: &str, pos: Pos, dir: Pos, range: f64, fluids: bool, light: Option<Light>) -> Option<Ray> {
    let mut worlds = lock(&WORLDS);
    let world = worlds.entry(dim.to_owned()).or_default();
    let seen = world.tick;
    let r = world.rays.entry(pos).or_insert(Ray { seen, dir, range, fluids, light, hit: None, stop: None, cast: false });
    (r.seen, r.dir, r.range, r.fluids, r.light) = (seen, dir, range, fluids, light);
    r.cast.then(|| r.clone())
}

/// Поставить `powered` и сказать соседям, если сигнал изменился.
fn power(host: &mut dyn ServerHost, here: &Here, pos: Pos, on: bool, tell: bool) {
    let state = State::new(&here.text);
    let Some(id) = host.block_state_id(&state.with("powered", if on { "true" } else { "false" })) else { return };
    if state.is("powered") != on {
        let _ = here.level.set_block(host, pos, id, BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS);
    }
    if tell {
        let _ = here.level.update_neighbors(host, pos, id, NeighbourUpdate::Neighbours);
    }
}

fn tag(data: &Compound, keys: &[&'static str]) -> Compound {
    let mut out = Compound::default();
    for key in keys {
        if let Some(v) = data.get(&(*key).into()) {
            out.insert((*key).into(), v.clone());
        }
    }
    out.extend(filters::saved(data).map(|(k, v)| (k.into(), v)));
    out
}

/// Клик красителем: записать данные, звук и ответ.
fn paint(host: &mut dyn ServerHost, click: &mod_api::BlockClick<'_>, data: Compound) -> Option<InteractionResult> {
    let level = host.player(click.player)?.entity().level(&*host)?;
    host.block_entity(level, click.pos)?.merge_data(host, data).ok()?;
    host.block_entity_sync(click.pos);
    let at = click.pos.map(|v| f64::from(v) + 0.5);
    let _ = level.play_sound(host, "minecraft:item.dye.use", at, SoundSource::Players, 0.3, 1.0);
    Some(InteractionResult::SuccessServer)
}

/// Состояние датчиков: на пол или потолок они ложатся, `flip` — разворот лежащего.
fn placed(level: &dyn mod_api::LevelHost, e: &mod_api::StateForPlacementEvent<'_>, flip: i32) -> Option<Option<BlockState>> {
    let text = level.state_string(e.state)?;
    let (near, flat) = gaze(e.context.yaw, e.context.pitch);
    let toward = if e.context.sneaking { near } else { near.map(|v| -v) };
    let (target, facing) = match toward[1] {
        0 => ("wall", toward),
        1 => ("ceiling", flat.map(|v| v * flip)),
        _ => ("floor", flat.map(|v| v * flip)),
    };
    let text = State::new(&text).with("target", target);
    level.block_state_id(&State::new(&text).with("facing", name(facing))).map(Some)
}

// ───────────────────────── указка ─────────────────────────

struct Pointer;

#[mod_api::horizon_part]
impl BlockPart for Pointer {
    fn state_for_placement(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::StateForPlacementEvent<'_>) -> Option<Option<BlockState>> {
        let text = level.state_string(e.state)?;
        let (near, _) = gaze(e.context.yaw, e.context.pitch);
        let facing = if e.context.sneaking { near } else { near.map(|v| -v) };
        level.block_state_id(&State::new(&text).with("facing", name(facing))).map(Some)
    }

    fn use_item_on(&self, host: &mut dyn ServerHost, e: &mut mod_api::UseItemOnEvent<'_>) -> Option<InteractionResult> {
        let new = light_of(&*host, e.click.stack?)?;
        let level = host.player(e.click.player)?.entity().level(&*host)?;
        let data = host.block_entity(level, e.click.pos)?.data(&*host)?;
        let (color, rainbow) = (int(&data, COLOR).unwrap_or(AMETHYST), int(&data, RAINBOW) == Some(1));
        // Краситель радугу не снимает, её снимает только линза.
        let lens = new.color == AMETHYST;
        let next = (if new.rainbow { color } else { new.color }, new.rainbow || rainbow && !lens);
        if next == (color, rainbow) {
            return None;
        }
        let mut data = Compound::default();
        data.insert(COLOR.into(), Tag::Int(next.0));
        data.insert(RAINBOW.into(), Tag::Byte(next.1 as i8));
        paint(host, e.click, data)
    }
}

#[mod_api::horizon_part]
impl BlockEntityPart for Pointer {
    fn block_entity_ticks(&self, _: &dyn Host, e: &mut BlockEntityTicksEvent<'_>) {
        e.ticks = true;
    }

    fn block_entity_tick(&self, host: &mut dyn ServerHost, e: &mut BlockEntityTickEvent<'_>) {
        *e.reply = BlockEntityTickReply::Unchanged;
        let Some(here) = here(&*host, e.pos) else { return };
        let signal = here.level.best_neighbor_signal(&*host, e.pos).unwrap_or(0);
        let mut changed = int(&e.entity.nbt, POWER).unwrap_or(0) != signal;
        if changed {
            e.entity.nbt.insert(POWER.into(), Tag::Int(signal));
        }
        let state = State::new(&here.text);
        if state.is("powered") != (signal > 0) {
            power(host, &here, e.pos, signal > 0, false);
            if signal > 0 {
                crate::sky::award(host, here.level, e.pos, "big_beam", 10.0);
            }
        }
        let light = light(&state, &e.entity.nbt);
        let range = int(&e.entity.nbt, RANGE).unwrap_or(POINTER_RANGE);
        let stop = (light.power != 0).then(|| aim(&here.dim, e.pos, look(&state), f64::from(range), false, Some(light))).flatten().and_then(|r| r.stop);
        let shown = stop_of(&e.entity.nbt).map(|v| v as f32);
        if match (stop, shown) {
            (Some(a), Some(b)) => (a - f64::from(b)).abs() > 0.02,
            (a, b) => a.is_some() != b.is_some(),
        } {
            e.entity.nbt.insert(STOP.into(), Tag::Float((stop.unwrap_or(-1.0) as f32).to_bits()));
            changed = true;
        }
        if changed {
            *e.reply = BlockEntityTickReply::Changed;
            host.block_entity_sync(e.pos);
        }
    }

    fn block_entity_update_tag(&self, e: &mut BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        Some(tag(&e.entity.nbt, &[RANGE, COLOR, RAINBOW, POWER, STOP]))
    }

    fn block_entity_client_ticks(&self, _: &dyn ClientHost, e: &mut BlockEntityClientTicksEvent<'_>) {
        e.ticks = true;
    }

    fn block_entity_client_tick(&self, host: &mut dyn ClientHost, e: &mut BlockEntityClientTickEvent<'_>) {
        let Some(text) = client_state(&*host, e.pos) else { return };
        let state = State::new(&text);
        let light = light(&state, &e.entity.nbt);
        if light.power == 0 || light.color & 0xFFFFFF == 0 && !light.rainbow {
            return;
        }
        let range = f64::from(int(&e.entity.nbt, RANGE).unwrap_or(POINTER_RANGE));
        let stop = stop_of(&e.entity.nbt);
        shine(&*host, e.pos, look(&state), range, false, stop, |s| {
            s.width = 0.48;
            s.alpha = light.power as f32 / 60.0;
            s.rgb = light.color as u32 & 0xFFFFFF;
            s.hue = light.rainbow.then(|| hue(s.rgb));
        });
    }

    fn block_entity_submit(&self, host: &dyn ClientHost, e: &mut BlockEntitySubmitEvent<'_>) {
        let Some(text) = host.block_state_string(e.state) else { return };
        let state = State::new(&text);
        let light = light(&state, &e.entity.nbt);
        let time = e.draw.game_time() as f64 + f64::from(e.draw.partial());
        let rgb = if light.rainbow { rainbow(hue(light.color as u32 & 0xFFFFFF), time) } else { light.color as u32 & 0xFFFFFF };
        let pos = e.pos;
        let d = &mut *e.draw;
        d.push();
        // Модель линзы смотрит на север.
        let (axis, turn) = match look(&state) {
            [0, 1, 0] => ([1.0, 0.0, 0.0], 90.0),
            [0, -1, 0] => ([1.0, 0.0, 0.0], -90.0),
            [0, 0, 1] => ([0.0, 1.0, 0.0], 180.0),
            [-1, 0, 0] => ([0.0, 1.0, 0.0], 90.0),
            [1, 0, 0] => ([0.0, 1.0, 0.0], 270.0),
            _ => ([0.0, 1.0, 0.0], 0.0),
        };
        d.rotate_about(axis, turn, [0.5; 3]);
        let own = d.light();
        if light.power != 0 {
            d.set_light(0x00F0_00F0);
        }
        draw::flat(d, if light.power != 0 && rgb != 0 { LENS_ON } else { LENS_OFF }, 0xFF00_0000 | rgb);
        d.set_light(own);
        d.pop();
        values::render(d, pos);
    }
}

// ───────────────────────── лазерный датчик ─────────────────────────

struct Sensor;

#[mod_api::horizon_part]
impl BlockPart for Sensor {
    fn state_for_placement(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::StateForPlacementEvent<'_>) -> Option<Option<BlockState>> {
        placed(level, e, 1)
    }

    fn is_signal_source(&self, _: &dyn mod_api::LevelHost, e: &mut mod_api::IsSignalSourceEvent) {
        e.source = true;
    }

    fn block_signal(&self, _: &dyn mod_api::LevelHost, e: &mut mod_api::BlockSignalEvent) {
        let held = lock(&WORLDS).get(e.dimension.key().id()).and_then(|w| w.eyes.get(&[e.pos.x, e.pos.y, e.pos.z]).map(|s| s.now)).unwrap_or(0);
        e.signal = if e.direct { 0 } else { held.clamp(0, 15) };
    }
}

#[mod_api::horizon_part]
impl BlockEntityPart for Sensor {
    fn block_entity_ticks(&self, _: &dyn Host, e: &mut BlockEntityTicksEvent<'_>) {
        e.ticks = true;
    }

    fn block_entity_tick(&self, host: &mut dyn ServerHost, e: &mut BlockEntityTickEvent<'_>) {
        *e.reply = BlockEntityTickReply::Unchanged;
        let Some(here) = here(&*host, e.pos) else { return };
        let face = look(&State::new(&here.text));
        let wants = filters::item(&*host, &e.entity.nbt).and_then(|s| light_of(&*host, &s));
        let saved = int(&e.entity.nbt, POWER).unwrap_or(0);
        let (now, changed) = {
            let mut worlds = lock(&WORLDS);
            let world = worlds.entry(here.dim.clone()).or_default();
            let seen = world.tick;
            let eye = world.eyes.entry(e.pos).or_insert_with(|| Eye { now: saved, next: saved, ..Eye::default() });
            (eye.seen, eye.face, eye.wants) = (seen, face, wants);
            let changed = eye.tick();
            (eye.now, changed)
        };
        if !changed {
            return;
        }
        e.entity.nbt.insert(POWER.into(), Tag::Int(now));
        *e.reply = BlockEntityTickReply::Changed;
        power(host, &here, e.pos, now > 0, true);
        if now > 0 && saved == 0 {
            crate::sky::award(host, here.level, e.pos, "my_eye", 10.0);
        }
    }

    fn block_entity_update_tag(&self, e: &mut BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        Some(tag(&e.entity.nbt, &[]))
    }

    fn block_entity_submit(&self, host: &dyn ClientHost, e: &mut BlockEntitySubmitEvent<'_>) {
        let Some(text) = host.block_state_string(e.state) else { return };
        filters::render(host, &mut *e.draw, e.pos, &State::new(&text), &e.entity.nbt);
    }
}

// ───────────────────────── оптический датчик ─────────────────────────

struct Optical;

#[mod_api::horizon_part]
impl BlockPart for Optical {
    fn state_for_placement(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::StateForPlacementEvent<'_>) -> Option<Option<BlockState>> {
        placed(level, e, -1)
    }

    fn use_item_on(&self, host: &mut dyn ServerHost, e: &mut mod_api::UseItemOnEvent<'_>) -> Option<InteractionResult> {
        let opacity = gray(dye(e.click.stack?.item().id(&*host).as_str())?)?;
        let mut data = Compound::default();
        data.insert(OPACITY.into(), Tag::Float(opacity.to_bits()));
        paint(host, e.click, data)
    }

    fn on_destroyed_by_player(&self, host: &mut dyn ServerHost, e: &mut mod_api::OnDestroyedByPlayerEvent<'_>) -> Option<bool> {
        let level = host.player(e.player)?.entity().level(&*host)?;
        let data = host.block_entity(level, e.pos)?.data(&*host)?;
        filters::drop(host, level, e.pos, &data);
        None
    }

    fn is_signal_source(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::IsSignalSourceEvent) {
        e.source = level.state_string(e.state).is_some_and(|s| State::new(&s).is("powered"));
    }

    fn block_signal(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::BlockSignalEvent) {
        let Some(text) = level.state_string(e.state) else { return };
        let state = State::new(&text);
        let front = state.facing().map(step) == Some(step(e.face));
        let held = lock(&WORLDS).get(e.dimension.key().id()).and_then(|w| w.signals.get(&[e.pos.x, e.pos.y, e.pos.z]).copied()).unwrap_or(0);
        e.signal = if e.direct || front || !state.is("powered") { 0 } else { held };
    }
}

/// Подходит ли фильтру то, во что упёрся луч.
fn passes(host: &dyn ServerHost, level: LevelRef, filter: Option<&ItemStack>, block: Pos) -> bool {
    let Some(filter) = filter else { return true };
    if let (Some(a), Some(b)) = (filters::fluid(host, filter), fluids::at(host, level, block)) {
        return a == b;
    }
    let Some(text) = level.block_state(host, block).and_then(|s| host.block_state_string(s)) else { return false };
    let item = Identifier::parse(State::new(&text).id()).ok().and_then(|id| host.item_key(&id)).and_then(|k| ItemStack::new(k, 1));
    item.is_some_and(|i| filters::test(host, level, Some(filter), &i))
}

#[mod_api::horizon_part]
impl BlockEntityPart for Optical {
    fn block_entity_ticks(&self, _: &dyn Host, e: &mut BlockEntityTicksEvent<'_>) {
        e.ticks = true;
    }

    fn block_entity_tick(&self, host: &mut dyn ServerHost, e: &mut BlockEntityTickEvent<'_>) {
        *e.reply = BlockEntityTickReply::Unchanged;
        let Some(here) = here(&*host, e.pos) else { return };
        let state = State::new(&here.text);
        let filter = filters::item(&*host, &e.entity.nbt);
        let wet = filter.as_ref().is_some_and(|f| filters::fluid(&*host, f).is_some());
        let range = f64::from(int(&e.entity.nbt, RANGE).unwrap_or(OPTICAL_RANGE)) + 0.5;
        let Some(ray) = aim(&here.dim, e.pos, look(&state), range, wet, None) else { return };
        let hit = ray.hit.filter(|h| passes(&*host, here.level, filter.as_ref(), h.block));
        let new = hit.map_or(0, |h| strength(range, h.distance));
        let old = lock(&WORLDS).get_mut(&here.dim).and_then(|w| w.signals.insert(e.pos, new));
        let tell = old != Some(new);
        if tell || state.is("powered") != hit.is_some() {
            power(host, &here, e.pos, hit.is_some(), tell);
        }
    }

    fn block_entity_update_tag(&self, e: &mut BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        Some(tag(&e.entity.nbt, &[RANGE, OPACITY]))
    }

    fn block_entity_client_ticks(&self, _: &dyn ClientHost, e: &mut BlockEntityClientTicksEvent<'_>) {
        e.ticks = true;
    }

    fn block_entity_client_tick(&self, host: &mut dyn ClientHost, e: &mut BlockEntityClientTickEvent<'_>) {
        let Some(text) = client_state(&*host, e.pos) else { return };
        let state = State::new(&text);
        let opacity = float(&e.entity.nbt, OPACITY).unwrap_or(1.0).clamp(0.0, 1.0);
        if opacity == 0.0 {
            return;
        }
        let range = f64::from(int(&e.entity.nbt, RANGE).unwrap_or(OPTICAL_RANGE)) + 0.5;
        let wet = filters::item(&*host, &e.entity.nbt).is_some_and(|f| filters::fluid(&*host, &f).is_some());
        shine(&*host, e.pos, look(&state), range, wet, None, |s| {
            s.width = 0.378;
            s.alpha = 0.4 * opacity;
            s.rgb = if state.is("powered") { 0x000DCC } else { 0xBF2626 };
        });
    }

    fn block_entity_submit(&self, host: &dyn ClientHost, e: &mut BlockEntitySubmitEvent<'_>) {
        let Some(text) = host.block_state_string(e.state) else { return };
        filters::render(host, &mut *e.draw, e.pos, &State::new(&text), &e.entity.nbt);
        values::render(&mut *e.draw, e.pos);
    }
}

// ───────────────────────── луч на экране ─────────────────────────

fn client_state(host: &dyn ClientHost, pos: Pos) -> Option<String> {
    let level = host.local_player()?.entity().level(host)?;
    level.block_state(host, pos).and_then(|s| host.block_state_string(s))
}

fn shine(host: &dyn ClientHost, pos: Pos, dir: Pos, range: f64, wet: bool, stop: Option<f64>, look: impl FnOnce(&mut Shine)) {
    let Some(level) = host.local_player().and_then(|p| p.entity().level(host)) else { return };
    let [from, to] = ends(pos, dir, range).map(bodies::shown);
    let hit = rays::seen(host, level, from, to, wet).map(|h| h.distance);
    let near = match (hit, stop) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (a, b) => a.or(b),
    };
    let mut all = lock(&SHINES);
    let mut s = Shine { tick: all.0, dir, width: 0.0, range, length: near.map_or(range, |d| d - 0.1), alpha: 0.0, rgb: 0, hue: None };
    look(&mut s);
    all.1.insert(pos, s);
}

/// Погасшие и пропавшие лучи больше не рисуются.
pub fn client_tick() {
    let mut all = lock(&SHINES);
    all.0 += 1;
    let now = all.0;
    all.1.retain(|_, s| s.tick + 2 >= now);
}

pub fn pipelines(e: &mut mod_api::RegisterRenderPipelinesEvent<'_>) {
    let Ok(id) = Identifier::parse(BEAM) else { return };
    e.pipelines.push(RenderPipeline::new(id.clone(), id, PipelineBlend::Translucent, WorldDepth::Tested).optional());
}

pub fn resolve(host: &dyn ClientHost) {
    *lock(&PIPELINE) = Identifier::parse(BEAM).ok().and_then(|id| host.render_assets().render_pipeline(&id).ok());
}

/// Четыре плоскости луча: `along` — вдоль, `u` и `v` — поперёк (единичные, в мире).
fn planes(from: [f64; 3], along: [f64; 3], u: [f64; 3], v: [f64; 3], s: &Shine, argb: u32) -> [PipelineQuad; 4] {
    let part = (s.length / s.range) as f32;
    let (wide, far) = (f64::from(part) / 10.0, s.length + 0.5);
    // Последний блок луча тает; сам он слабеет по всей длине.
    let taper = [-s.length as f32, 1.0];
    let uv = [[taper[0], 1.0], [taper[0], 1.0], [taper[1], 1.0 - part], [taper[1], 1.0 - part]];
    [0, 1, 2, 3].map(|turn| {
        let corner = |x: f64, y: f64, z: f64| {
            let (x, y) = (0..turn).fold((x, y), |(x, y), _| (y, -x));
            [0, 1, 2].map(|i| from[i] + along[i] * z + (u[i] * x + v[i] * y) * s.width)
        };
        let corners = [corner(-0.5, -0.5, 0.0), corner(0.5, -0.5, 0.0), corner(0.5 + wide, -0.5 - wide, far), corner(-0.5 - wide, -0.5 - wide, far)];
        PipelineQuad::new(corners, uv, argb)
    })
}

pub fn render(e: &mut mod_api::SubmitCustomGeometryEvent<'_>) {
    let Some(pipeline) = *lock(&PIPELINE) else { return };
    let partial = e.view.partial_tick;
    let time = e.view.game_time as f64 + f64::from(partial);
    let mut quads = Vec::new();
    for (pos, s) in &lock(&SHINES).1 {
        let middle = pos.map(|v| f64::from(v) + 0.5);
        let at = |k: f64, d: Pos| bodies::shown_frame([0, 1, 2].map(|i| middle[i] + f64::from(d[i]) * k), partial);
        // Поперечные оси берутся в клетке блока: за её краем точка уже чужая.
        let (a, b) = if s.dir[1] != 0 { ([1, 0, 0], [0, 0, 1]) } else { ([0, 1, 0], [s.dir[2], 0, s.dir[0]]) };
        let center = bodies::shown_frame(middle, partial);
        let axis = |d: Pos| {
            let p = at(0.25, d);
            [0, 1, 2].map(|i| (p[i] - center[i]) * 4.0)
        };
        let rgb = s.hue.map_or(s.rgb, |h| rainbow(h, time));
        let argb = ((s.alpha.clamp(0.0, 1.0) * 255.0).round() as u32) << 24 | rgb;
        quads.extend(planes(at(7.0 / 16.0, s.dir), axis(s.dir), axis(a), axis(b), s, argb));
    }
    let usage = e.draw.usage();
    if !quads.is_empty() && quads.len() <= usage.quad_capacity.saturating_sub(usage.quads) as usize {
        let _ = e.draw.pipeline_quads(pipeline, &quads);
    }
}

/// Оттенок цвета в OkLab (как считает оригинал: угол от второй оси).
fn hue(rgb: u32) -> f64 {
    let [_, r, g, b] = rgb.to_be_bytes().map(|v| f64::from(v) / 255.0);
    let l = (0.412_221_470_8 * r + 0.536_332_536_3 * g + 0.051_445_992_9 * b).cbrt();
    let m = (0.211_903_498_2 * r + 0.680_699_545_1 * g + 0.107_396_956_6 * b).cbrt();
    let s = (0.088_302_461_9 * r + 0.281_718_837_6 * g + 0.629_978_700_5 * b).cbrt();
    let x = 1.977_998_495_1 * l - 2.428_592_205 * m + 0.450_593_709_9 * s;
    let y = 0.025_904_037_1 * l + 0.782_771_766_2 * m - 0.808_675_766 * s;
    x.atan2(y)
}

/// Цвет радуги: круг за 100 тиков при светлоте 0.8 и насыщенности 0.3.
fn rainbow(start: f64, time: f64) -> u32 {
    let t = start + time.rem_euclid(100.0) * std::f64::consts::TAU / 100.0;
    let (a, b) = (0.3 * t.cos(), 0.3 * t.sin());
    let l = (0.8 + 0.396_337_777_4 * a + 0.215_803_757_3 * b).powi(3);
    let m = (0.8 - 0.105_561_345_8 * a - 0.063_854_172_8 * b).powi(3);
    let s = (0.8 - 0.089_484_177_5 * a - 1.291_485_548 * b).powi(3);
    let rgb = [
        4.076_741_662_1 * l - 3.307_711_591_3 * m + 0.230_969_929_2 * s,
        -1.268_438_004_6 * l + 2.609_757_401_1 * m - 0.341_319_396_5 * s,
        -0.004_196_086_3 * l - 0.703_418_614_7 * m + 1.707_614_701 * s,
    ];
    rgb.iter().fold(0, |c, v| c << 8 | (v.clamp(0.0, 1.0) * 255.0).round() as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn optical_signal_grows_as_the_block_comes_closer() {
        assert_eq!(strength(15.5, 0.0), 15);
        assert_eq!(strength(15.5, 7.75), 8);
        assert_eq!(strength(15.5, 15.4), 0);
    }

    #[test]
    fn sensor_waits_before_it_toggles_again_but_follows_strength_at_once() {
        let mut eye = Eye { next: 7, ..Eye::default() };
        eye.caught = 9;
        assert!(eye.tick() && eye.now == 7);
        eye.caught = 0;
        assert!(eye.tick() && eye.now == 9);
        // Луч пропал: гаснет, только когда выйдет пауза.
        let off = (0..5).position(|_| eye.tick());
        assert_eq!((off, eye.now), (Some(1), 0));
    }

    #[test]
    fn filter_lets_through_only_its_own_light() {
        let l = |color, rainbow| Light { power: 5, color, rainbow };
        assert!(suits(None, l(1, true)));
        assert!(suits(Some(l(0xFF0000, false)), l(0xFF0000, false)));
        assert!(!suits(Some(l(0xFF0000, false)), l(0xFF0000, true)));
        assert!(suits(Some(l(-1, true)), l(5, true)) && !suits(Some(l(-1, true)), l(5, false)));
    }

    #[test]
    fn only_gray_dyes_change_opacity() {
        let of = |d: &str| gray(dye(&format!("minecraft:{d}_dye")).unwrap());
        assert_eq!((of("white"), of("black"), of("red")), (Some(1.0), Some(0.0), None));
        assert!((of("gray").unwrap() - 0.252).abs() < 0.001);
    }

    #[test]
    fn gaze_is_the_nearest_side() {
        assert_eq!(gaze(0.0, 0.0), ([0, 0, 1], [0, 0, 1]));
        assert_eq!(gaze(90.0, 10.0).0, [-1, 0, 0]);
        assert_eq!(gaze(180.0, 80.0), ([0, -1, 0], [0, 0, -1]));
        assert_eq!(gaze(-90.0, -80.0), ([0, 1, 0], [1, 0, 0]));
    }

    #[test]
    fn beam_starts_square_and_spreads() {
        let s = Shine { tick: 0, dir: [0, 0, 1], width: 0.48, range: 100.0, length: 50.0, alpha: 0.25, rgb: 0, hue: None };
        let q = planes([0.0; 3], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], &s, 0);
        for p in &q {
            assert!(p.corners[0].iter().take(2).all(|v| (v.abs() - 0.24).abs() < 1e-9));
            assert!(p.corners[2].iter().take(2).all(|v| (v.abs() - 0.55 * 0.48).abs() < 1e-9) && p.corners[2][2] == 50.5);
        }
        // Плоскости разные: каждая на своей стороне квадрата.
        let sides: std::collections::HashSet<_> = q.iter().map(|p| [0, 1].map(|i| (p.corners[0][i] + p.corners[1][i]) as i32 * 10 + ((p.corners[0][i] + p.corners[1][i]) * 10.0) as i32)).collect();
        assert_eq!(sides.len(), 4);
    }

    #[test]
    fn rainbow_returns_after_a_hundred_ticks() {
        let h = hue(AMETHYST as u32);
        assert_eq!(rainbow(h, 3.0), rainbow(h, 103.0));
        assert_ne!(rainbow(h, 3.0), rainbow(h, 53.0));
    }
}
