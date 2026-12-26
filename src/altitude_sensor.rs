//! Высотомер: сигнал растёт с высотой между двумя отметками, которые игрок двигает в своём окне.
//! Поведение — как у `AltitudeSensorBlock(Entity)`, `AltitudeSensorRenderer`, `AltitudeSensorScreen`
//! и `ConfigureAltitudeSensorPacket` Create Simulated (MIT), `THIRD_PARTY_NOTICES.md`.

use crate::velocity_sensor::redstone;
use mod_api::{
    BlockClick, BlockEntityClientTickEvent, BlockEntityClientTicksEvent, BlockEntityPart, BlockEntitySubmitEvent, BlockEntityTickEvent, BlockEntityTickReply, BlockEntityTicksEvent, BlockEntityUpdateTagEvent, BlockPart, BlockState,
    BlockUpdateFlags, ClientHost, Compound, Direction, DrawContext, Host, NeighbourUpdate, PayloadCodec, PayloadId, PlayerRef, Registrar, ServerHost, SoundPlay, Tag, ToServer,
};
use physblock::api::bodies::{self, Bodies};
use physblock::api::{State, clipboard, display, draw, goggles, wrench};
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, MutexGuard, OnceLock};

pub const ID: &str = "physblock_aeronautics:altitude_sensor";
const MOD: &str = "physblock_aeronautics";
const HIGH: &str = "high_signal";
const LOW: &str = "low_signal";
const SIGNAL: &str = "PbSignal";
const PARTS: [&str; 5] = ["linear_case", "linear_hand", "radial_case", "radial_hand", "indicator"];
/// Дальше этого (в квадрате) настройку не принимаем: `maxRangeSqr`.
const REACH: f64 = 20.0;

type Pos = [i32; 3];

/// Настройка из окна (`seen` = false) или весть о том, что игрок смотрит на датчик в очках.
#[derive(PayloadCodec)]
struct Message {
    x: i32,
    y: i32,
    z: i32,
    high: f32,
    low: f32,
    seen: bool,
}

static TO_SERVER: OnceLock<ToServer<Message>> = OnceLock::new();
static INBOX: Mutex<Vec<(PlayerRef, Message)>> = Mutex::new(Vec::new());
static OUTBOX: Mutex<Vec<Message>> = Mutex::new(Vec::new());

struct Sensor {
    seen: u64,
    /// Высота в мире и потолок мира.
    height: f64,
    signal: i32,
}

#[derive(Default)]
struct World {
    tick: u64,
    sensors: HashMap<Pos, Sensor>,
}

static WORLDS: LazyLock<Mutex<HashMap<String, World>>> = LazyLock::new(Default::default);

/// На экране: высота, прошлая высота, тики с появления.
static DIALS: LazyLock<Mutex<HashMap<Pos, (f32, f32, u32)>>> = LazyLock::new(Default::default);

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn register(r: &mut dyn Registrar) {
    let kind = r.block_entity_type(ID).blocks(&[ID]).build();
    let _ = r.block_entity_part(&kind, Part);
    for p in PARTS {
        draw::load_model(&model(p));
    }
    let mut payloads = r.payload_handlers();
    let mut view = payloads.registrar("1");
    let token = view.play_to_server_typed::<Message>(PayloadId("physblock_aeronautics:altitude_sensor".into()), |msg, cx| {
        let player = cx.player().map_err(|e| format!("{e:?}"))?;
        lock(&INBOX).push((player, msg));
        Ok(())
    });
    let _ = TO_SERVER.set(token);
    clipboard::settings(ID, "Altitude", &[HIGH, LOW]);
    wrench::on_use(ID, |host, click| {
        if Some(click.face) != click.state.facing() {
            return false;
        }
        let next = click.state.with("dial", if click.state.get("dial") == Some("linear") { "radial" } else { "linear" });
        host.block_state_id(&next).is_some_and(|s| click.level.set_block(host, click.pos, s, BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS).is_ok())
    });
    goggles::info(ID, |host, target, tip| {
        let Some(pos) = target.pos else { return };
        let (y, (_, top)) = (seen_height(pos), limits(host));
        let air = bodies::air_pressure(y, top);
        for (key, value) in [("height", format!("{y:.2}")), ("air_pressure", format!("{:.2}%", air * 100.0))] {
            let line = host.translate(&format!("simulated.altitude_sensor.{key}")).unwrap_or_else(|| "%s".to_owned());
            let (before, after) = line.split_once("%s").unwrap_or((&line, ""));
            tip.spans(1, vec![(before.to_owned(), goggles::GRAY), (value, goggles::AQUA), (after.to_owned(), goggles::GRAY)]);
        }
        if air <= 0.0 {
            let mut out = lock(&OUTBOX);
            if out.is_empty() {
                out.push(Message { x: pos[0], y: pos[1], z: pos[2], high: 0.0, low: 0.0, seen: true });
            }
        }
    });
    display::choice(
        ID,
        "simulated.display_source.altitude_sensor.data",
        "AltitudeSensorSelection",
        &["simulated.display_source.altitude_sensor.air_pressure", "simulated.display_source.altitude_sensor.height"],
        |host, level, pos, chosen| {
            let y = lock(&WORLDS).get(level.dimension_id())?.sensors.get(&pos)?.height;
            let (min, height) = level.height(&*host)?;
            Some(if chosen == 0 { format!("{:.2}%", bodies::air_pressure(y, f64::from(min + height)) * 100.0) } else { format!("{y:.2}") })
        },
    );
    bodies::on_tick(measure);
}

fn model(part: &str) -> String {
    format!("simulated:block/altitude_sensor/{part}")
}

/// Дно и потолок мира на клиенте.
fn limits(host: &dyn ClientHost) -> (f64, f64) {
    let level = host.local_player().and_then(|p| p.entity().level(host));
    let (min, height) = level.and_then(|l| l.height(host)).unwrap_or((-64, 384));
    (f64::from(min), f64::from(min + height))
}

/// Высота блока, какой её видит игрок: с постройки — у её тела.
fn seen_height(pos: Pos) -> f64 {
    bodies::shown(pos.map(|v| f64::from(v) + 0.5))[1]
}

fn float(data: &Compound, key: &str, default: f32) -> f32 {
    match data.get(&key.into()) {
        Some(Tag::Float(v)) => f32::from_bits(*v),
        _ => default,
    }
}

fn marks(data: &Compound) -> (f32, f32) {
    (float(data, HIGH, 1.0), float(data, LOW, 0.0))
}

/// Место высоты `y` между отметками, 0..=1. При равных отметках оригинал делит на ноль: выше
/// отметки — полный сигнал, ниже — никакого.
fn value(y: f64, (min, top): (f64, f64), (high, low): (f32, f32)) -> f32 {
    let h = ((y - min) / (top - min)) as f32;
    let v = (h - low) / (high - low);
    if v.is_nan() { 0.0 } else { v.clamp(0.0, 1.0) }
}

fn measure(host: &mut dyn ServerHost, b: &mut Bodies<'_>) {
    let place = |b: &Bodies<'_>, pos: Pos| {
        let center = pos.map(|v| f64::from(v) + 0.5);
        b.at(pos).and_then(|body| b.to_world(body, center)).unwrap_or(center)
    };
    if let Some(world) = lock(&WORLDS).get_mut(b.dimension) {
        world.tick += 1;
        let now = world.tick;
        world.sensors.retain(|_, s| s.seen + 2 >= now);
        for (pos, s) in &mut world.sensors {
            s.height = place(b, *pos)[1];
        }
    }
    let mine: Vec<_> = lock(&INBOX).extract_if(.., |(p, _)| p.level(&*host).is_none_or(|l| l == b.level)).collect();
    for (player, m) in mine {
        let pos = [m.x, m.y, m.z];
        let Some(at) = player.entity().position(&*host) else { continue };
        let mut center = place(b, pos);
        center[1] -= 0.5;
        let far = (0..3).map(|i| (at[i] - center[i]).powi(2)).sum::<f64>() > REACH;
        let state = b.level.block_state(&*host, pos).and_then(|s| host.block_state_string(s)).unwrap_or_default();
        if State::new(&state).id() != ID {
            continue;
        }
        if m.seen {
            let Some((min, height)) = b.level.height(&*host) else { continue };
            if bodies::air_pressure(center[1] + 0.5, f64::from(min + height)) <= 0.0 {
                crate::sky::give(host, player, "can_we_get_much_higher");
            }
        } else if !far && m.high.is_finite() && m.low.is_finite() {
            let Some(be) = host.block_entity(b.level, pos) else { continue };
            let mut change = Compound::default();
            change.insert(HIGH.into(), Tag::Float(m.high.clamp(0.0, 1.0).to_bits()));
            change.insert(LOW.into(), Tag::Float(m.low.clamp(0.0, 1.0).to_bits()));
            let _ = be.merge_data(host, change);
        }
    }
}

struct Part;

#[mod_api::horizon_part]
impl BlockPart for Part {
    fn state_for_placement(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::StateForPlacementEvent<'_>) -> Option<Option<BlockState>> {
        let text = level.state_string(e.state)?;
        // Лицом к игроку; на стене — от стены.
        let look = ["north", "east", "south", "west"][((e.context.yaw / 90.0).round() as i32).rem_euclid(4) as usize];
        let (face, facing) = match e.context.face {
            Direction::Up => ("floor", look),
            Direction::Down => ("ceiling", look),
            Direction::North => ("wall", "north"),
            Direction::South => ("wall", "south"),
            Direction::West => ("wall", "west"),
            Direction::East => ("wall", "east"),
        };
        let text = State::new(&text).with("face", face);
        let text = State::new(&text).with("facing", facing);
        level.block_state_id(&State::new(&text).with("dial", "linear")).map(Some)
    }

    fn is_signal_source(&self, _: &dyn mod_api::LevelHost, e: &mut mod_api::IsSignalSourceEvent) {
        e.source = true;
    }

    fn block_signal(&self, _: &dyn mod_api::LevelHost, e: &mut mod_api::BlockSignalEvent) {
        // Насквозь — только блок под датчиком.
        if e.direct && !matches!(e.face, Direction::Down) {
            return;
        }
        let worlds = lock(&WORLDS);
        let sensor = worlds.get(e.dimension.key().id()).and_then(|w| w.sensors.get(&[e.pos.x, e.pos.y, e.pos.z]));
        e.signal = sensor.map_or(0, |s| s.signal);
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
        let Some((min, height)) = level.height(&*host) else { return };
        let saved = match e.entity.nbt.get(&SIGNAL.into()) {
            Some(Tag::Int(v)) => *v,
            _ => 0,
        };
        let new = {
            let mut worlds = lock(&WORLDS);
            let world = worlds.entry(dim).or_default();
            let now = world.tick;
            // Высоту на постройке узнаём только в ближайший тик тел: до него держим прежний сигнал.
            let fresh = !world.sensors.contains_key(&e.pos);
            let s = world.sensors.entry(e.pos).or_insert(Sensor { seen: now, height: f64::from(e.pos[1]) + 0.5, signal: saved });
            s.seen = now;
            if fresh {
                return;
            }
            s.signal = (value(s.height, (f64::from(min), f64::from(min + height)), marks(&e.entity.nbt)) * 15.0).round() as i32;
            s.signal
        };
        if new == saved {
            return;
        }
        e.entity.nbt.insert(SIGNAL.into(), Tag::Int(new));
        *e.reply = BlockEntityTickReply::Changed;
        let Some(id) = level.block_state(&*host, e.pos) else { return };
        for y in [0, -1] {
            let _ = level.update_neighbors(host, [e.pos[0], e.pos[1] + y, e.pos[2]], id, NeighbourUpdate::Neighbours);
        }
    }

    fn block_entity_update_tag(&self, e: &mut BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        let mut out = Compound::default();
        for key in [HIGH, LOW] {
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
        let y = seen_height(e.pos) as f32;
        let mut dials = lock(&DIALS);
        if dials.len() > 4096 {
            dials.clear();
        }
        let d = dials.entry(e.pos).or_insert((y, y, 0));
        *d = (d.0 * 0.85 + y * 0.15, d.0, d.2.saturating_add(1));
    }

    fn block_entity_submit(&self, host: &dyn ClientHost, e: &mut BlockEntitySubmitEvent<'_>) {
        let Some(text) = host.block_state_string(e.state) else { return };
        let state = State::new(&text);
        let y = seen_height(e.pos);
        let shown = value(y, limits(host), marks(&e.entity.nbt));
        let (now, old, ticks) = lock(&DIALS).get(&e.pos).copied().unwrap_or((y as f32, y as f32, 1000));
        let d = &mut *e.draw;
        let partial = d.partial();
        let height = old + (now - old) * partial;
        let (yaw, ahead) = match state.get("facing") {
            Some("west") => (90.0, [-1.0, 0.0, 0.0]),
            Some("south") => (180.0, [0.0, 0.0, 1.0]),
            Some("east") => (270.0, [1.0, 0.0, 0.0]),
            _ => (0.0, [0.0, 0.0, -1.0]),
        };
        // Поставленный датчик покачивается и замирает.
        let time = ticks as f32 + partial;
        let wobble = (-(time * 0.8).sin() * (-time / 3.5).exp() * 0.7).to_degrees();
        let radial = state.get("dial") == Some("radial");
        let turn = |d: &mut dyn mod_api::BlockEntityDrawContext, tilt: f32| {
            d.rotate_about([0.0, 1.0, 0.0], yaw, [0.5; 3]);
            d.rotate_about([-1.0, 0.0, 0.0], tilt, [0.5; 3]);
        };
        d.push();
        turn(d, wobble);
        draw::model(d, &model(if radial { "radial_case" } else { "linear_case" }));
        d.pop();
        d.push();
        if radial {
            // Полный оборот стрелки — четыре блока высоты.
            d.rotate_about(ahead, -(height * 90.0) % 360.0, [0.5; 3]);
        } else {
            d.translate([0.0, (shown * 8.0 - 4.0) / 16.0, 0.0]);
        }
        turn(d, wobble);
        draw::model(d, &model(if radial { "radial_hand" } else { "linear_hand" }));
        d.pop();
        d.push();
        turn(d, match state.get("face") {
            Some("wall") => 90.0,
            Some("ceiling") => 180.0,
            _ => 0.0,
        });
        draw::tinted(d, &model("indicator"), redstone(shown));
        d.pop();
    }
}

// ───────────────────────── окно ─────────────────────────

const SHEET: &str = "simulated:gui/altitude_sensor";
const BAR: f32 = 200.0;
const BROWN: u32 = 0xFF8E_6F49;
const WHITE: u32 = 0xFFDD_DDDD;

struct Window {
    pos: Pos,
    /// Отметки: нижняя (левая ручка) и верхняя (правая).
    marks: [f32; 2],
    /// Их вид на экране и прошлый тик — ручки догоняют мышь.
    shown: [f32; 2],
    before: [f32; 2],
    held: [bool; 2],
    corner: [f32; 2],
    ticks: u32,
    step: i32,
    close: bool,
}

static WINDOW: Mutex<Option<Window>> = Mutex::new(None);

/// Клик игрока по датчику открывает окно; ключ остаётся ключом.
pub fn click(host: &mut dyn ClientHost, click: &BlockClick<'_>) -> bool {
    let Some(level) = host.local_player().and_then(|p| p.entity().level(&*host)) else { return false };
    let state = level.block_state(&*host, click.pos).and_then(|s| host.block_state_string(s)).unwrap_or_default();
    if State::new(&state).id() != ID {
        return false;
    }
    let item = click.stack.map(|s| s.item().id(&*host).to_string()).unwrap_or_default();
    let sneaking = host.local_player().and_then(|p| p.entity().is_shift_key_down(&*host)).unwrap_or(false);
    // С Shift и предметом в руке игра блок не спрашивает.
    if matches!(item.as_str(), "create:wrench" | "create:clipboard") || (sneaking && !item.is_empty() && item != "minecraft:air") {
        return false;
    }
    let Some(data) = host.block_entity(level, click.pos).and_then(|be| be.data(&*host)) else { return true };
    if host.mod_screen_open(MOD) {
        let (high, low) = marks(&data);
        *lock(&WINDOW) = Some(Window { pos: click.pos, marks: [low, high], shown: [low, high], before: [low, high], held: [false; 2], corner: [0.0; 2], ticks: 0, step: -1, close: false });
    }
    true
}

pub fn client_tick(host: &mut dyn ClientHost) {
    let close = {
        let mut window = lock(&WINDOW);
        if let Some(w) = &mut *window {
            w.ticks += 1;
            w.before = w.shown;
            for i in 0..2 {
                w.shown[i] += (w.marks[i] - w.shown[i]) * 0.85;
            }
        }
        window.as_ref().is_some_and(|w| w.close)
    };
    if close {
        host.mod_screen_close(MOD);
        closing();
    } else if host.mod_screen() != Some(MOD) {
        closing();
    }
    let out = std::mem::take(&mut *lock(&OUTBOX));
    if let Some(token) = TO_SERVER.get() {
        for m in out {
            let _ = token.send(host, &m);
        }
    }
}

/// Окно закрыли: отметки уходят на сервер.
fn closing() {
    if let Some(Window { pos: [x, y, z], marks: [low, high], .. }) = lock(&WINDOW).take() {
        lock(&OUTBOX).push(Message { x, y, z, high, low, seen: false });
    }
}

/// Верх ручки `i` (0 — нижняя отметка слева, 1 — верхняя справа) при отметке `v`.
fn handle([x, y]: [f32; 2], i: usize, v: f32) -> [f32; 2] {
    [x + [3.0, 28.0][i] - 6.0, y + 3.0 - 8.0 + ((1.0 - v) * BAR).trunc()]
}

fn over(w: &Window, i: usize, m: [f32; 2]) -> bool {
    let [x, y] = handle(w.corner, i, w.shown[i]);
    m[0] > x && m[0] < x + 26.0 && m[1] > y && m[1] < y + 16.0
}

pub fn render(host: &dyn ClientHost, draw: &mut dyn DrawContext, mouse: [f32; 2], partial: f32) {
    if host.mod_screen() != Some(MOD) {
        return;
    }
    let (min, top) = limits(host);
    let mut window = lock(&WINDOW);
    let Some(w) = &mut *window else { return };
    let size = draw.size();
    let corner = [(size[0] / 2.0).floor() - 21.0, (size[1] / 2.0).floor() - 103.0];
    w.corner = corner;
    let fade = (0x50 as f32 * ((w.ticks as f32 + partial) / 20.0).min(1.0)) as u32;
    draw.fill([0.0, 0.0, size[0], size[1]], fade << 24 | 0x10_1010);
    draw.sprite(SHEET, [0.0, 0.0, 42.0, 206.0], [corner[0], corner[1], 42.0, 206.0], None);

    let [low, high] = [0, 1].map(|i| w.before[i] + (w.shown[i] - w.before[i]) * partial);
    let (x, y) = ((size[0] / 2.0).floor() - 5.0, (size[1] / 2.0).floor() - BAR / 2.0);
    let (high_px, low_px) = ((high * BAR).trunc(), (low * BAR).trunc());
    // Полный сигнал: выше верхней отметки, а у перевёрнутого датчика — ниже её.
    let (from, tall) = if w.marks[0] > w.marks[1] { (BAR - high_px, high_px) } else { (0.0, BAR - high_px) };
    if tall > 0.0 {
        draw.sprite(SHEET, [48.0, from, 10.0, tall], [x, y + from, 10.0, tall], None);
    }
    // Между отметками полоса гаснет.
    let rows = (high_px - low_px).abs() as i32;
    for k in 0..rows {
        let t = (k as f32 + 0.5) / rows as f32;
        let at = high_px + (low_px - high_px) * t;
        let alpha = ((1.0 - t) * 255.0) as u32;
        draw.sprite(SHEET, [48.0, at.floor(), 10.0, 1.0], [x, y + BAR - at.ceil(), 10.0, 1.0], Some(alpha << 24 | 0xFF_FFFF));
    }
    for (i, v) in [low, high].into_iter().enumerate() {
        let [hx, hy] = handle(corner, i, v);
        draw.sprite(SHEET, [64.0, 0.0, 26.0, 16.0], [hx, hy, 26.0, 16.0], None);
        let text = ((min + (top - min) * f64::from(w.marks[i])) as i32).to_string();
        let middle = corner[0] + [7.0, 35.0][i];
        let color = if w.held[i] || over(w, i, mouse) { WHITE } else { BROWN };
        draw.text(&text, [middle - (draw.text_width(&text) / 2.0).floor(), hy + 4.0], color, true);
    }
    let title = host.translate("simulated.gui.altitude_sensor.title").unwrap_or_default();
    let wide = draw.text_width(&title);
    draw.text(&title, [corner[0] - (wide / 2.0).floor() - 10.0 - (wide / 2.0).floor(), (size[1] / 2.0).floor() - 9.0], WHITE, true);
}

pub fn button(host: &dyn ClientHost, mouse: [f32; 2], released: bool) -> bool {
    if host.mod_screen() != Some(MOD) {
        return false;
    }
    if let Some(w) = &mut *lock(&WINDOW) {
        w.held = [0, 1].map(|i| !released && over(w, i, mouse));
    }
    true
}

/// Отметки после движения ручки к `to`; с Ctrl идут обе, и ни одна не выходит за край.
fn drag(marks: [f32; 2], held: usize, to: f32, both: bool) -> Option<[f32; 2]> {
    let change = if both { to - marks[held] } else { 0.0 };
    if marks.iter().any(|v| !(0.0..=1.0).contains(&(v + change))) {
        return None;
    }
    let mut next = marks.map(|v| v + change);
    next[held] = to;
    Some(next)
}

pub fn moved(host: &dyn ClientHost, mouse: [f32; 2], modifiers: u32) {
    if host.mod_screen() != Some(MOD) {
        return;
    }
    let mut window = lock(&WINDOW);
    let Some(w) = &mut *window else { return };
    let Some(held) = w.held.iter().position(|h| *h) else { return };
    let to = (1.0 - (mouse[1] - w.corner[1] - 3.0) / BAR).clamp(0.0, 1.0);
    let Some(next) = drag(w.marks, held, to, modifiers & 2 != 0) else { return };
    w.marks = next;
    let step = (to * 15.0).floor() as i32;
    if step != w.step {
        w.step = step;
        let _ = host.play_local_sound(&SoundPlay::ui("minecraft:block.lever.click").with_volume(0.2).with_pitch(0.25 + to * 0.5), 0);
    }
}

/// Клавиша инвентаря закрывает окно, как у всех окон Create.
pub fn key(host: &dyn ClientHost, key: &str) -> bool {
    if host.mod_screen() != Some(MOD) || key == "key.keyboard.escape" {
        return false;
    }
    let inventory = inventory_key(host, key);
    if inventory && let Some(w) = &mut *lock(&WINDOW) {
        w.close = true;
    }
    inventory
}

/// Клавиша ли это инвентаря.
pub fn inventory_key(host: &dyn ClientHost, key: &str) -> bool {
    // Игра отдаёт только подпись клавиши; на нелатинской раскладке остаётся обычная E.
    let label = host.mapping("key.inventory").ok().flatten().map(|m| m.label.plain()).unwrap_or_default();
    let name = key.strip_prefix("key.keyboard.").unwrap_or(key);
    if label.is_ascii() { name.eq_ignore_ascii_case(&label) } else { name == "e" }
}

pub fn unload(dim: &str) {
    lock(&WORLDS).remove(dim);
}

#[cfg(test)]
mod tests {
    use super::*;

    const WORLD: (f64, f64) = (-64.0, 320.0);

    #[test]
    fn signal_follows_the_height_between_the_marks() {
        assert_eq!(value(-64.0, WORLD, (1.0, 0.0)), 0.0);
        assert_eq!(value(128.0, WORLD, (1.0, 0.0)), 0.5);
        assert_eq!(value(400.0, WORLD, (1.0, 0.0)), 1.0);
        // Отметки наоборот: сигнал растёт вниз.
        assert_eq!(value(-64.0, WORLD, (0.0, 1.0)), 1.0);
        assert_eq!(value(128.0, WORLD, (0.5, 0.5)), 0.0);
        assert_eq!(value(200.0, WORLD, (0.5, 0.5)), 1.0);
    }

    #[test]
    fn ctrl_moves_both_marks_and_stops_at_the_edge() {
        assert_eq!(drag([0.25, 0.5], 0, 0.5, false), Some([0.5, 0.5]));
        assert_eq!(drag([0.25, 0.5], 0, 0.5, true), Some([0.5, 0.75]));
        assert_eq!(drag([0.25, 0.75], 0, 0.75, true), None);
    }
}
