//! Направленный и дальномерный приёмники редстоун-связи: сила сигнала — от направления на
//! передатчик или от расстояния до него. Поведение — как у `DirectionalLinkedReceiver*`,
//! `ModulatingLinkedReceiver*`, `ConfigureModulatingLinkedRecieverPacket` Create Simulated (MIT),
//! `THIRD_PARTY_NOTICES.md`. Частоты и сигнал ведёт physblock (`api::links`).

use mod_api::{
    BlockClick, BlockEntityClientTickEvent, BlockEntityClientTicksEvent, BlockEntityPart, BlockEntitySubmitEvent, BlockEntityTickEvent, BlockEntityTickReply, BlockEntityTicksEvent, ClientHost, Compound, DrawContext,
    Host, PayloadCodec, PayloadId, PlayerRef, Registrar, ServerHost, SoundPlay, Tag, Text, ToServer,
};
use physblock::api::bodies::{self, Bodies};
use physblock::api::contraptions::BlockRules;
use physblock::api::links::{self, Source};
use crate::materials::{self, Material};
use physblock::api::{State, clipboard, draw, opposite};
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, MutexGuard, OnceLock};

const MOD: &str = "physblock_aeronautics";
pub const DIRECTIONAL: &str = "physblock_aeronautics:directional_linked_receiver";
pub const MODULATING: &str = "physblock_aeronautics:modulating_linked_receiver";
const PLATE: &str = "simulated:block/modulating_linked_receiver/gold_plate";
const MIN: &str = "MinRange";
const MAX: &str = "MaxRange";
const CLOSEST: &str = "DistanceToClosest";
/// Дальше этого расстояние не показывают (`RANGE_LIMIT`).
const FAR: f32 = 256.0;

type Pos = [i32; 3];

#[derive(PayloadCodec)]
struct Message {
    x: i32,
    y: i32,
    z: i32,
    min: i32,
    max: i32,
}

static TO_SERVER: OnceLock<ToServer<Message>> = OnceLock::new();
static INBOX: Mutex<Vec<(PlayerRef, Message)>> = Mutex::new(Vec::new());
static OUTBOX: Mutex<Vec<Message>> = Mutex::new(Vec::new());

#[derive(Clone, Copy)]
struct Tuned {
    range: [i32; 2],
    closest: f32,
}

static TUNED: LazyLock<Mutex<HashMap<(String, Pos), Tuned>>> = LazyLock::new(Default::default);

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn length(v: [f64; 3]) -> f64 {
    v.iter().map(|x| x * x).sum::<f64>().sqrt()
}

/// Чем прямее передатчик перед приёмником, тем сильнее.
fn by_direction(facing: [f64; 3], sources: &[Source], range: f64) -> i32 {
    let one = |s: &Source| {
        let far = length(s.offset);
        let dot = (0..3).map(|k| s.offset[k] * facing[k]).sum::<f64>() / far;
        if far > range || dot.is_nan() || dot < 0.0 {
            return 0;
        }
        (dot.min(1.0).asin() / std::f64::consts::FRAC_PI_2 * f64::from(s.power)).ceil() as i32
    };
    sources.iter().map(one).max().unwrap_or(0)
}

/// Полная сила не дальше `min`, ноль — дальше `max`.
fn by_distance([min, max]: [i32; 2], sources: &[Source]) -> i32 {
    let (min, max) = (f64::from(min), f64::from(max));
    let one = |s: &Source| {
        let far = length(s.offset);
        if far > max {
            0
        } else if min == max {
            s.power
        } else {
            (((far - max) / (min - max)).clamp(0.0, 1.0) * f64::from(s.power)).ceil() as i32
        }
    };
    sources.iter().map(one).max().unwrap_or(0)
}

/// Передатчики Create вместе с передатчиками аддона.
fn heard(h: &links::Heard<'_>) -> Vec<Source> {
    let mut all = crate::transmit::sources(h.dimension, h.pos);
    all.extend_from_slice(h.sources);
    all
}

pub fn register(r: &mut dyn Registrar) {
    let directional = r.block_entity_type(DIRECTIONAL).blocks(&[DIRECTIONAL]).build();
    links::receiver(r, DIRECTIONAL, &directional, |h| {
        let facing = h.state.facing().map_or([0.0; 3], |f| normal(f).map(f64::from));
        by_direction(facing, &heard(h), links::range())
    });
    let modulating = r.block_entity_type(MODULATING).blocks(&[MODULATING]).build();
    links::receiver(r, MODULATING, &modulating, |h| {
        let sources = heard(h);
        let mut tuned = lock(&TUNED);
        let Some(t) = tuned.get_mut(&(h.dimension.to_owned(), h.pos)) else { return 0 };
        t.closest = sources.iter().map(|s| length(s.offset) as f32).fold(FAR, f32::min);
        by_distance(t.range, &sources)
    });
    let _ = r.block_entity_part(&modulating, Modulating);
    links::sync(&[MIN, MAX, CLOSEST]);
    draw::load_model(PLATE);
    clipboard::settings(MODULATING, "LinkRange", &[MIN, MAX]);
    for id in [DIRECTIONAL, MODULATING] {
        // Тонкие: вода держит их вчетверо слабее полного блока.
        materials::set(id, Material::weight(0.25).volume(0.25));
        BlockRules::new().brittle().attached_to(|s, side| s.facing().map(opposite) == Some(side)).register(id);
        let key = r.block_key(id);
        r.block_part(key, crate::support::Receiver);
    }
    let mut payloads = r.payload_handlers();
    let mut view = payloads.registrar("1");
    let token = view.play_to_server_typed::<Message>(PayloadId(MODULATING.into()), |msg, cx| {
        let player = cx.player().map_err(|e| format!("{e:?}"))?;
        lock(&INBOX).push((player, msg));
        Ok(())
    });
    let _ = TO_SERVER.set(token);
    bodies::on_tick(receive);
}

pub fn normal(d: mod_api::Direction) -> Pos {
    use mod_api::Direction::*;
    match d {
        Down => [0, -1, 0],
        Up => [0, 1, 0],
        North => [0, 0, -1],
        South => [0, 0, 1],
        West => [-1, 0, 0],
        East => [1, 0, 0],
    }
}

fn range(data: &Compound) -> [i32; 2] {
    let int = |key: &str, default| match data.get(&key.into()) {
        Some(Tag::Int(v)) => (*v).clamp(1, 256),
        _ => default,
    };
    let min = int(MIN, 8);
    [min, int(MAX, 64).max(min)]
}

fn closest(data: &Compound) -> f32 {
    match data.get(&CLOSEST.into()) {
        Some(Tag::Float(v)) => f32::from_bits(*v),
        _ => FAR,
    }
}

fn receive(host: &mut dyn ServerHost, b: &mut Bodies<'_>) {
    let mine: Vec<_> = lock(&INBOX).extract_if(.., |(p, _)| p.level(&*host).is_none_or(|l| l == b.level)).collect();
    for (player, m) in mine {
        let pos = [m.x, m.y, m.z];
        let Some(eye) = player.entity().eye_position(&*host) else { continue };
        let center = pos.map(|v| f64::from(v) + 0.5);
        let at = b.at(pos).and_then(|body| b.to_world(body, center)).unwrap_or(center);
        if length([0, 1, 2].map(|k| at[k] - eye[k])) > 20.0 {
            continue;
        }
        let text = b.level.block_state(&*host, pos).and_then(|s| host.block_state_string(s)).unwrap_or_default();
        if State::new(&text).id() != MODULATING {
            continue;
        }
        let Some(be) = host.block_entity(b.level, pos) else { continue };
        let min = m.min.clamp(1, 256);
        let mut change = Compound::default();
        change.insert(MIN.into(), Tag::Int(min));
        change.insert(MAX.into(), Tag::Int(m.max.clamp(min, 256)));
        let _ = be.merge_data(host, change);
    }
}

/// На сколько шестнадцатых выдвинута пластина (и отметка на шкале окна) при такой дальности.
fn scale(value: f32, width: f32) -> f32 {
    const SMOOTH: f32 = 20.0;
    width * (value - 1.0) * (SMOOTH + FAR - 1.0) / ((FAR - 1.0) * (SMOOTH + value - 1.0))
}

struct Modulating;

#[mod_api::horizon_part]
impl mod_api::BlockPart for Modulating {}

#[mod_api::horizon_part]
impl BlockEntityPart for Modulating {
    fn block_entity_ticks(&self, _: &dyn Host, e: &mut BlockEntityTicksEvent<'_>) {
        e.ticks = true;
    }

    fn block_entity_tick(&self, host: &mut dyn ServerHost, e: &mut BlockEntityTickEvent<'_>) {
        *e.reply = BlockEntityTickReply::Unchanged;
        let dim = host.dimension().to_owned();
        let time = host.level(&dim).and_then(|l| l.game_time(&*host)).unwrap_or(0);
        let nbt = &mut e.entity.nbt;
        let now = {
            let mut tuned = lock(&TUNED);
            let t = tuned.entry((dim, e.pos)).or_insert(Tuned { range: [8, 64], closest: FAR });
            t.range = range(nbt);
            t.closest
        };
        if time % 20 == 0 && now != closest(nbt) {
            nbt.insert(CLOSEST.into(), Tag::Float(now.to_bits()));
            host.block_entity_sync(e.pos);
            *e.reply = BlockEntityTickReply::Changed;
        }
    }

    fn block_entity_client_ticks(&self, _: &dyn ClientHost, e: &mut BlockEntityClientTicksEvent<'_>) {
        e.ticks = true;
    }

    fn block_entity_client_tick(&self, _: &mut dyn ClientHost, e: &mut BlockEntityClientTickEvent<'_>) {
        if let Some(w) = lock(&WINDOW).as_mut().filter(|w| w.pos == e.pos) {
            let to = closest(&e.entity.nbt);
            w.closest = [w.closest[1], w.closest[1] + (to - w.closest[1]) / 20.0];
        }
    }

    fn block_entity_submit(&self, host: &dyn ClientHost, e: &mut BlockEntitySubmitEvent<'_>) {
        let Some(facing) = host.block_state_string(e.state).and_then(|s| State::new(&s).facing()) else { return };
        let own = lock(&WINDOW).as_ref().filter(|w| w.pos == e.pos).map(|w| w.range);
        let [min, max] = own.unwrap_or_else(|| range(&e.entity.nbt));
        let d = &mut *e.draw;
        d.still();
        for out in [scale(min as f32, 5.5), 0.5 + scale(max as f32, 5.5)] {
            d.push();
            d.translate(normal(facing).map(|v| v as f32 * out / 16.0));
            draw::model_up(d, PLATE, facing);
            d.pop();
        }
    }
}

// ───────────────────────── окно ─────────────────────────

const SHEET: &str = "simulated:gui/modulating_linked_receiver";
const SIZE: [f32; 2] = [182.0, 99.0];
/// Полоса дальности: начало и ширина.
const BAND: [f32; 2] = [37.0, 119.0];

struct Window {
    pos: Pos,
    range: [i32; 2],
    closest: [f32; 2],
    corner: [f32; 2],
    /// Тиков после последней правки: через двадцать она уходит на сервер.
    edited: Option<u32>,
    down: bool,
    close: bool,
}

static WINDOW: Mutex<Option<Window>> = Mutex::new(None);

impl Window {
    fn send(&self) {
        let ([x, y, z], [min, max]) = (self.pos, self.range);
        lock(&OUTBOX).push(Message { x, y, z, min, max });
    }

    fn over(&self, m: [f32; 2], [x, y, w, h]: [f32; 4]) -> bool {
        (x..x + w).contains(&(m[0] - self.corner[0])) && (y..y + h).contains(&(m[1] - self.corner[1]))
    }

    /// Сдвинуть предел `i`; второй уступает ему дорогу.
    fn change(&mut self, i: usize, by: i32) -> bool {
        let new = (self.range[i] + by).clamp(1, 256);
        let changed = new != self.range[i];
        self.range[i] = new;
        self.range = if i == 0 { [new, self.range[1].max(new)] } else { [self.range[0].min(new), new] };
        changed
    }
}

const INPUTS: [[f32; 4]; 2] = [[55.0, 47.0, 26.0, 16.0], [132.0, 47.0, 26.0, 16.0]];
const CONFIRM: [f32; 4] = [SIZE[0] - 33.0, SIZE[1] - 24.0, 18.0, 18.0];

/// Клик не по окошку частоты открывает окно.
pub fn click(host: &mut dyn ClientHost, click: &BlockClick<'_>) -> bool {
    let Some(player) = host.local_player().map(|p| p.entity()) else { return false };
    let Some(level) = player.level(&*host) else { return false };
    let state = level.block_state(&*host, click.pos).and_then(|s| host.block_state_string(s)).unwrap_or_default();
    if State::new(&state).id() != MODULATING || links::takes_click(&*host, click) {
        return false;
    }
    let item = click.stack.map(|s| s.item().id(&*host).to_string()).unwrap_or_default();
    let sneaking = player.is_shift_key_down(&*host).unwrap_or(false);
    if matches!(item.as_str(), "create:wrench" | "create:clipboard" | "create:linked_controller" | "physblock_aeronautics:linked_typewriter") || (sneaking && !item.is_empty() && item != "minecraft:air") {
        return false;
    }
    let Some(data) = host.block_entity(level, click.pos).and_then(|be| be.data(&*host)) else { return true };
    if host.mod_screen_open(MOD) {
        *lock(&WINDOW) = Some(Window { pos: click.pos, range: range(&data), closest: [closest(&data); 2], corner: [0.0; 2], edited: None, down: false, close: false });
    }
    true
}

pub fn client_tick(host: &mut dyn ClientHost) {
    let open = host.mod_screen() == Some(MOD);
    let shut = {
        let mut window = lock(&WINDOW);
        match &mut *window {
            Some(w) => {
                if let Some(t) = &mut w.edited {
                    *t += 1;
                    if *t >= 20 {
                        w.edited = None;
                        w.send();
                    }
                }
                let shut = w.close;
                if shut || !open {
                    w.send();
                    *window = None;
                }
                shut && open
            }
            None => false,
        }
    };
    if shut {
        host.mod_screen_close(MOD);
    }
    let out = std::mem::take(&mut *lock(&OUTBOX));
    if let Some(token) = TO_SERVER.get() {
        for m in out {
            let _ = token.send(host, &m);
        }
    }
}

pub fn render(host: &dyn ClientHost, draw: &mut dyn DrawContext, mouse: [f32; 2], partial: f32) {
    if host.mod_screen() != Some(MOD) {
        return;
    }
    let mut window = lock(&WINDOW);
    let Some(w) = &mut *window else { return };
    let tr = |key: &str| host.translate(&format!("simulated.gui.modulating_linked_receiver.{key}")).unwrap_or_default();
    let size = draw.size();
    let [x, y] = [((size[0] - SIZE[0]) / 2.0).floor() - 20.0, ((size[1] - SIZE[1]) / 2.0).floor()];
    w.corner = [x, y];
    draw.fill_gradient([0.0, 0.0, size[0], size[1]], 0xC010_1010, 0xD010_1010);
    draw.sprite(SHEET, [0.0, 0.0, SIZE[0], SIZE[1]], [x, y, SIZE[0], SIZE[1]], None);
    let title = tr("title");
    draw.text(&title, [x + (SIZE[0] - 8.0) / 2.0 - (draw.text_width(&title) / 2.0).floor(), y + 4.0], 0xFF59_2424, false);
    for (i, key) in ["min", "max"].into_iter().enumerate() {
        let left = x + 22.0 + 77.0 * i as f32;
        draw.text(&tr(key), [left, y + 51.0], 0xFFFF_FFEE, true);
        let value = w.range[i].to_string();
        let wide = (draw.text_width(&value) / 2.0).floor();
        draw.text(&value, [left + 46.0 - wide, y + 51.0], 0xFFFF_FFEE, true);
    }
    let at = |v: f32| BAND[0] + scale(v, BAND[1]).round();
    let [min, max] = w.range.map(|v| at(v as f32));
    // До ближнего предела сигнал полный, к дальнему гаснет.
    let lane = |draw: &mut dyn DrawContext, from: f32, wide: f32, tint| draw.sprite(SHEET, [from - BAND[0], 100.0, wide, 16.0], [x + from, y + 25.0, wide, 16.0], tint);
    if min > BAND[0] {
        lane(draw, BAND[0] + 1.0, min - BAND[0], None);
    }
    let columns = (max - min) as i32;
    for k in 0..columns {
        let alpha = ((1.0 - (k as f32 + 0.5) / columns as f32) * 255.0) as u32;
        lane(draw, min + k as f32, 1.0, Some(alpha << 24 | 0xFF_FFFF));
    }
    for mark in [min, max] {
        draw.sprite(SHEET, [193.0, 4.0, 3.0, 20.0], [x + mark, y + 23.0, 3.0, 20.0], None);
    }
    let closest = w.closest[0] + (w.closest[1] - w.closest[0]) * partial;
    if closest < FAR - 0.5 {
        draw.sprite(SHEET, [188.0, 4.0, 4.0, 4.0], [x + at(closest.max(1.0)), y + 16.0, 4.0, 4.0], None);
    }
    let over = w.over(mouse, CONFIRM);
    let shade = if over && w.down { 36.0 } else if over { 18.0 } else { 0.0 };
    draw.sprite("create:gui/widgets", [shade, 0.0, 18.0, 18.0], [x + CONFIRM[0], y + CONFIRM[1], 18.0, 18.0], None);
    draw.sprite("create:gui/icons", [0.0, 16.0, 16.0, 16.0], [x + CONFIRM[0] + 1.0, y + CONFIRM[1] + 1.0, 16.0, 16.0], None);
    if let Some(key) = mod_api::Identifier::parse(MODULATING).ok().and_then(|id| host.item_key(&id)) {
        draw.item(key, [x + SIZE[0] + 4.0, y + SIZE[1] - 56.0], 60.0);
    }
    if INPUTS.iter().any(|b| w.over(mouse, *b)) {
        let hint = |key: &str| host.translate(&format!("create.gui.scrollInput.{key}")).unwrap_or_default();
        // Оба окошка оригинал подписывает одинаково.
        let tip = [tr("minimum_range"), hint("scrollToModify"), hint("shiftScrollsFaster")].map(Text::literal);
        let _ = draw.gui_tooltip(&tip, mouse);
    }
}

pub fn button(host: &dyn ClientHost, mouse: [f32; 2], released: bool) -> bool {
    let mut window = lock(&WINDOW);
    let Some(w) = window.as_mut().filter(|_| host.mod_screen() == Some(MOD)) else { return false };
    w.down = !released;
    if !released && w.over(mouse, CONFIRM) {
        w.close = true;
        let _ = host.play_local_sound(&SoundPlay::ui("minecraft:ui.button.click"), 0);
    }
    true
}

pub fn scroll(host: &dyn ClientHost, mouse: [f32; 2], by: f64) -> bool {
    let mut window = lock(&WINDOW);
    let Some(w) = window.as_mut().filter(|_| host.mod_screen() == Some(MOD)) else { return false };
    let shift = host.is_key_down("key.keyboard.left.shift") || host.is_key_down("key.keyboard.right.shift");
    if let Some(i) = INPUTS.iter().position(|b| w.over(mouse, *b))
        && by != 0.0
        && w.change(i, by.signum() as i32 * if shift { 10 } else { 1 })
    {
        w.edited = Some(0);
        let _ = host.play_local_sound(&SoundPlay::ui("create:scroll_value").with_volume(0.25).with_pitch(1.5), 0);
    }
    true
}

pub fn key(host: &dyn ClientHost, key: &str) -> bool {
    let mut window = lock(&WINDOW);
    let Some(w) = window.as_mut().filter(|_| host.mod_screen() == Some(MOD)) else { return false };
    let inventory = crate::altitude_sensor::inventory_key(host, key);
    w.close |= inventory;
    inventory
}

pub fn unload(dim: &str) {
    lock(&TUNED).retain(|(d, _), _| d != dim);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn from(offset: [f64; 3], power: i32) -> Source {
        Source { offset, power }
    }

    #[test]
    fn direction_sets_the_strength() {
        let up = [0.0, 1.0, 0.0];
        assert_eq!(by_direction(up, &[from([0.0, 9.0, 0.0], 15)], 256.0), 15);
        assert_eq!(by_direction(up, &[from([5.0, 5.0, 0.0], 15)], 256.0), 8);
        assert_eq!(by_direction(up, &[from([0.0, -5.0, 0.0], 15), from([0.0, 300.0, 0.0], 15)], 256.0), 0);
        assert_eq!(by_direction(up, &[from([0.0, 3.0, 0.0], 4), from([5.0, 5.0, 0.0], 15)], 256.0), 8);
    }

    #[test]
    fn distance_sets_the_strength() {
        let at = |d: f64| by_distance([8, 64], &[from([d, 0.0, 0.0], 15)]);
        assert_eq!((at(3.0), at(8.0), at(36.0), at(63.9), at(65.0)), (15, 15, 8, 1, 0));
        assert_eq!(by_distance([20, 20], &[from([19.0, 0.0, 0.0], 7)]), 7);
        assert_eq!((scale(1.0, 5.5), scale(256.0, 5.5)), (0.0, 5.5));
    }

    #[test]
    fn limits_push_each_other() {
        let mut w = Window { pos: [0; 3], range: [8, 64], closest: [FAR; 2], corner: [0.0; 2], edited: None, down: false, close: false };
        assert!(w.change(0, 100));
        assert_eq!(w.range, [108, 108]);
        assert!(w.change(1, -10));
        assert_eq!(w.range, [98, 98]);
        assert!(w.change(0, -500) && !w.change(0, -1));
        assert_eq!(w.range, [1, 98]);
    }
}
