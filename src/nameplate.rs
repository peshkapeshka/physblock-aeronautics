//! Именная табличка: ряд одноцветных табличек держит одну надпись, на постройке — её имя.
//! Поведение — как у `NameplateBlock(Entity)`, `NameplateRenderer`, `NameplateScreen`
//! Create Simulated (MIT), `THIRD_PARTY_NOTICES.md`.

use mod_api::*;
use physblock::api::bodies::{self, Bodies};
use physblock::api::contraptions::BlockRules;
use crate::materials::{self, Material};
use physblock::api::{State, clicks, clipboard, display, opposite};
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, MutexGuard, OnceLock};

const MOD: &str = "physblock_aeronautics";
const TAIL: &str = "_nameplate";
/// Цвета надписей: `DyeColor` и его `textColor`.
const COLORS: [(&str, u32); 16] = [
    ("white", 0xFF_FFFF), ("orange", 0xFF_681F), ("magenta", 0xFF_00FF), ("light_blue", 0x9A_C0CD), ("yellow", 0xFF_FF00), ("lime", 0xBF_FF00),
    ("pink", 0xFF_69B4), ("gray", 0x80_8080), ("light_gray", 0xD3_D3D3), ("cyan", 0x00_FFFF), ("purple", 0xA0_20F0), ("blue", 0x00_00FF),
    ("brown", 0x8B_4513), ("green", 0x00_FF00), ("red", 0xFF_0000), ("black", 0x00_0000),
];
const BLACK: usize = 15;
/// Шире этого надпись не набрать.
const WIDEST: f32 = 122.0;
const LONGEST: i32 = 64;

type Pos = [i32; 3];

#[derive(Clone, PartialEq, Debug)]
struct Label {
    name: String,
    color: usize,
    glow: bool,
    waxed: bool,
}

#[derive(PayloadCodec)]
struct Rename {
    x: i32,
    y: i32,
    z: i32,
    name: String,
}

struct Plate {
    label: Label,
    first: bool,
    seen: u64,
}

#[derive(Default)]
struct World {
    tick: u64,
    plates: HashMap<Pos, Plate>,
    names: HashMap<u64, String>,
    writes: HashMap<Pos, Label>,
    /// Надписи, вставленные из буфера обмена.
    pastes: HashMap<Pos, Label>,
}

static TO_SERVER: OnceLock<ToServer<Rename>> = OnceLock::new();
static INBOX: Mutex<Vec<(PlayerRef, Rename)>> = Mutex::new(Vec::new());
static OUTBOX: Mutex<Vec<Rename>> = Mutex::new(Vec::new());
static WORLDS: LazyLock<Mutex<HashMap<String, World>>> = LazyLock::new(Default::default);

struct Window {
    pos: Pos,
    block: String,
    text: Vec<char>,
    cursor: usize,
    color: u32,
    ticks: u32,
    close: bool,
}

static WINDOW: Mutex<Option<Window>> = Mutex::new(None);

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn ours(block: &str) -> bool {
    block.strip_prefix("physblock_aeronautics:").and_then(|b| b.strip_suffix(TAIL)).is_some_and(|c| COLORS.iter().any(|x| x.0 == c))
}

fn dye(item: &str) -> Option<usize> {
    let color = item.strip_prefix("minecraft:")?.strip_suffix("_dye")?;
    COLORS.iter().position(|c| c.0 == color)
}

/// `getClockWise`: в эту сторону от таблички начало ряда.
fn clockwise(d: Direction) -> Direction {
    match d {
        Direction::North => Direction::East,
        Direction::East => Direction::South,
        Direction::South => Direction::West,
        Direction::West => Direction::North,
        d => d,
    }
}

fn next(p: Pos, d: Direction) -> Pos {
    let n = crate::link_receivers::normal(d);
    [0, 1, 2].map(|i| p[i] + n[i])
}

fn dark(color: usize, glow: bool) -> u32 {
    let c = COLORS[color].1;
    if color == BLACK && glow {
        return 0xF0_EBCC;
    }
    [16, 8, 0].iter().fold(0, |sum, s| sum | ((f64::from(c >> s & 0xFF) * 0.4) as u32) << s)
}

pub fn register(r: &mut dyn Registrar) {
    let ids: Vec<String> = COLORS.iter().map(|c| format!("physblock_aeronautics:{}{TAIL}", c.0)).collect();
    for id in &ids {
        let kind = r.block_entity_type(id).blocks(&[id.as_str()]).build();
        let _ = r.block_entity_part(&kind, Part);
        materials::set(id, Material::weight(0.25));
        clipboard::settings(id, "Name", &["Name", "TextColor"]);
        BlockRules::new().brittle().attached_to(|s, side| s.facing().map(opposite) == Some(side)).register(id);
        display::target(id, 1, 0, |host, level, pos| (!sealed(host, level, pos)).then_some("simulated.nameplate.target.unwaxed"), shown);
        clicks::takes(id, |s, item| dye(item).is_some() || matches!(item, "minecraft:glow_ink_sac" | "minecraft:ink_sac" | "minecraft:honeycomb") || item == s.id());
    }
    let mut payloads = r.payload_handlers();
    let mut view = payloads.registrar("1");
    let token = view.play_to_server_typed::<Rename>(PayloadId("physblock_aeronautics:nameplate".into()), |msg, cx| {
        let player = cx.player().map_err(|e| format!("{e:?}"))?;
        lock(&INBOX).push((player, msg));
        Ok(())
    });
    let _ = TO_SERVER.set(token);
    bodies::on_tick(tick);
}

fn text_at(host: &dyn Host, level: LevelRef, p: Pos) -> Option<String> {
    level.block_state(host, p).and_then(|s| host.block_state_string(s))
}

/// Такая же табличка того же ряда.
fn same(host: &dyn Host, level: LevelRef, p: Pos, block: &str, facing: Direction) -> bool {
    text_at(host, level, p).is_some_and(|s| State::new(&s).id() == block && State::new(&s).facing() == Some(facing))
}

/// Начало ряда (`findController`).
fn start(host: &dyn Host, level: LevelRef, mut p: Pos) -> Option<Pos> {
    let text = text_at(host, level, p)?;
    let state = State::new(&text);
    let (block, facing) = (state.id(), state.facing().filter(|_| ours(state.id()))?);
    for _ in 0..LONGEST {
        let q = next(p, clockwise(facing));
        if !same(host, level, q, block, facing) {
            break;
        }
        p = q;
    }
    Some(p)
}

fn row(host: &dyn Host, level: LevelRef, p: Pos, block: &str, facing: Direction) -> i32 {
    let step = opposite(clockwise(facing));
    let mut q = p;
    let mut n = 1;
    while n < LONGEST {
        q = next(q, step);
        if !same(host, level, q, block, facing) {
            break;
        }
        n += 1;
    }
    n
}

fn position(host: &dyn Host, level: LevelRef, p: Pos, block: &str, facing: Direction) -> &'static str {
    let left = same(host, level, next(p, clockwise(facing)), block, facing);
    let right = same(host, level, next(p, opposite(clockwise(facing))), block, facing);
    match (left, right) {
        (false, false) => "single",
        (true, true) => "middle",
        (true, false) => "right",
        (false, true) => "left",
    }
}

fn read(nbt: &Compound) -> Option<Label> {
    let name = if let Some(Tag::String(s)) = nbt.get(&"Name".into()) { s.to_string().unwrap_or_default() } else { return None };
    let color = if let Some(Tag::Int(v)) = nbt.get(&"TextColor".into()) { (*v).clamp(0, 15) as usize } else { BLACK };
    let flag = |k: &str| matches!(nbt.get(&k.into()), Some(Tag::Byte(v)) if *v != 0);
    Some(Label { name, color, glow: flag("Glow"), waxed: flag("Waxed") })
}

fn write(nbt: &mut Compound, l: &Label) {
    nbt.insert("Name".into(), Tag::String(l.name.as_str().into()));
    nbt.insert("TextColor".into(), Tag::Int(l.color as i32));
    nbt.insert("Glow".into(), Tag::Byte(i8::from(l.glow)));
    nbt.insert("Waxed".into(), Tag::Byte(i8::from(l.waxed)));
}

fn blank() -> Label {
    Label { name: String::new(), color: BLACK, glow: false, waxed: false }
}

/// Что вставили в табличку мимо неё самой: её данные разошлись с надписью `kept` прошлого тика.
/// Свечение и воск остаются её собственными.
fn pasted(own: Option<&Label>, kept: Option<&Label>) -> Option<Label> {
    let (own, kept) = (own?, kept?);
    (own.name != kept.name || own.color != kept.color).then(|| Label { name: own.name.clone(), color: own.color, ..kept.clone() })
}

fn label_at(host: &dyn Host, level: LevelRef, p: Pos) -> Option<Label> {
    host.block_entity(level, p).and_then(|b| b.data(host)).and_then(|d| read(&d))
}

/// Передатчик пишет только на запечатанную табличку (`NameplateBlockTarget`), имя постройки при этом прежнее.
fn sealed(host: &dyn Host, level: LevelRef, p: Pos) -> bool {
    start(host, level, p).and_then(|first| label_at(host, level, first)).is_some_and(|l| l.waxed)
}

fn shown(host: &mut dyn ServerHost, level: LevelRef, p: Pos, _: usize, text: &[String]) {
    let (Some(first), Some(name)) = (start(&*host, level, p), text.first()) else { return };
    let Some(label) = label_at(&*host, level, first).filter(|l| l.waxed && l.name != *name) else { return };
    let dim = level.dimension().id(&*host).map(|d| d.to_string()).unwrap_or_default();
    lock(&WORLDS).entry(dim).or_default().writes.insert(first, Label { name: name.clone(), ..label });
}

fn tick(host: &mut dyn ServerHost, b: &mut Bodies<'_>) {
    let mine: Vec<_> = lock(&INBOX).extract_if(.., |(p, _)| p.level(&*host).is_none_or(|l| l == b.level)).collect();
    let mut worlds = lock(&WORLDS);
    let world = worlds.entry(b.dimension.to_owned()).or_default();
    world.tick += 1;
    let now = world.tick;
    world.plates.retain(|_, p| p.seen + 3 >= now);
    for (player, m) in mine {
        let pos = [m.x, m.y, m.z];
        let Some(first) = start(&*host, b.level, pos) else { continue };
        let middle = pos.map(|v| f64::from(v) + 0.5);
        let body = b.at(first);
        let at = body.and_then(|k| b.to_world(k, middle)).unwrap_or(middle);
        let Some(eye) = player.entity().eye_position(&*host) else { continue };
        if (0..3).map(|i| (eye[i] - at[i]).powi(2)).sum::<f64>().sqrt() > 12.5 {
            continue;
        }
        let mut label = label_at(&*host, b.level, first).unwrap_or_else(blank);
        if label.waxed {
            continue;
        }
        label.name = m.name.chars().filter(|c| !c.is_control()).take(128).collect();
        if let Some(k) = body {
            if world.names.get(&k) != Some(&label.name) {
                crate::sky::give(host, player, "i_declare_thee");
            }
            world.names.insert(k, label.name.clone());
        }
        world.writes.insert(first, label);
    }
    for (pos, new) in std::mem::take(&mut world.pastes) {
        let Some(first) = start(&*host, b.level, pos) else { continue };
        let kept = world.plates.get(&first).map_or_else(|| label_at(&*host, b.level, first).unwrap_or_else(blank), |p| p.label.clone());
        if kept.waxed {
            continue;
        }
        if let Some(k) = b.at(first) {
            world.names.insert(k, new.name.clone());
        }
        world.writes.insert(first, Label { name: new.name, color: new.color, ..kept });
    }
    // Незапечатанные таблички одной постройки показывают одно имя.
    let mut firsts: Vec<Pos> = world.plates.iter().filter(|(_, p)| p.first && !p.label.waxed).map(|(p, _)| *p).collect();
    firsts.sort_unstable();
    let mut alive = Vec::new();
    for pos in firsts {
        let Some(body) = b.at(pos) else { continue };
        alive.push(body);
        let label = &world.plates[&pos].label;
        match world.names.get(&body) {
            Some(name) if *name != label.name && !world.writes.contains_key(&pos) => {
                let new = Label { name: name.clone(), ..label.clone() };
                world.writes.insert(pos, new);
            }
            None if !label.name.is_empty() => {
                world.names.insert(body, label.name.clone());
            }
            _ => {}
        }
    }
    if now % 200 == 0 {
        world.names.retain(|k, _| alive.contains(k));
    }
}

/// Имя постройки, если его дала табличка.
pub fn body_name(dim: &str, body: u64) -> Option<String> {
    lock(&WORLDS).get(dim)?.names.get(&body).cloned()
}

struct Part;

#[horizon_part]
impl BlockPart for Part {
    fn state_for_placement(&self, level: &dyn LevelHost, e: &mut StateForPlacementEvent<'_>) -> Option<Option<BlockState>> {
        let text = level.state_string(e.state)?;
        let facing = match e.context.face {
            Direction::Up | Direction::Down => [Direction::North, Direction::East, Direction::South, Direction::West][((e.context.yaw / 90.0).round() as i32).rem_euclid(4) as usize],
            side => side,
        };
        level.block_state_id(&State::new(&text).with("facing", crate::velocity_sensor::name(facing))).map(Some)
    }

    /// Ставится на любой блок сзади или в ряд к такой же табличке.
    fn can_survive(&self, level: &dyn LevelHost, e: &mut mod_api::CanSurviveEvent) -> Option<bool> {
        let text = level.state_string(e.state)?;
        let state = State::new(&text);
        let (facing, at) = (state.facing()?, [e.pos.x, e.pos.y, e.pos.z]);
        let other = |side| level.block_state(next(at, side)).and_then(|s| level.state_string(s));
        let air = other(opposite(facing)).is_none_or(|s| matches!(State::new(&s).id(), "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air"));
        let mate = |side| other(side).is_some_and(|s| State::new(&s).id() == state.id() && State::new(&s).facing() == Some(facing));
        Some(!air || mate(clockwise(facing)) || mate(opposite(clockwise(facing))))
    }

    fn use_item_on(&self, host: &mut dyn ServerHost, e: &mut UseItemOnEvent<'_>) -> Option<InteractionResult> {
        let c = e.click;
        let player = host.player(c.player)?;
        let level = player.entity().level(&*host)?;
        let living = LivingRef::new(player.entity());
        let held = living.hand_item(&*host, c.hand)?;
        let item = held.item().id(&*host).as_str().to_owned();
        if player.entity().is_shift_key_down(&*host).unwrap_or(false) {
            return None;
        }
        let first = start(&*host, level, c.pos)?;
        if ours(&item) {
            return extend(host, player, level, c, &item, held);
        }
        let mut label = label_at(&*host, level, first).unwrap_or_else(blank);
        if label.waxed || label.name.is_empty() {
            return None;
        }
        let sound = match item.as_str() {
            "minecraft:glow_ink_sac" if !label.glow => { label.glow = true; "minecraft:item.glow_ink_sac.use" }
            "minecraft:ink_sac" if label.glow => { label.glow = false; "minecraft:item.ink_sac.use" }
            "minecraft:honeycomb" => { label.waxed = true; "minecraft:item.honeycomb.wax_on" }
            other => {
                let color = dye(other).filter(|c| *c != label.color)?;
                label.color = color;
                "minecraft:item.dye.use"
            }
        };
        let _ = level.play_sound(host, sound, c.pos.map(|v| f64::from(v) + 0.5), SoundSource::Blocks, 1.0, 1.0);
        lock(&WORLDS).entry(level.dimension().id(&*host).map(|d| d.to_string()).unwrap_or_default()).or_default().writes.insert(first, label);
        if !player.abilities(&*host).is_some_and(|a| a.instabuild) {
            let _ = living.set_hand_item(host, c.hand, held.shrink(1));
        }
        Some(InteractionResult::SuccessServer)
    }
}

/// Табличкой по табличке — продолжить ряд с ближней к прицелу стороны.
fn extend(host: &mut dyn ServerHost, player: PlayerRef, level: LevelRef, c: &BlockClick<'_>, item: &str, held: ItemStack) -> Option<InteractionResult> {
    let text = text_at(&*host, level, c.pos)?;
    let state = State::new(&text);
    if state.id() != item {
        return None;
    }
    let facing = state.facing()?;
    let left = clockwise(facing);
    let n = crate::link_receivers::normal(left);
    let lean: f64 = (0..3).map(|i| (c.hit.point[i] - f64::from(c.pos[i]) - 0.5) * f64::from(n[i])).sum();
    let sides = if lean > 0.0 { [left, opposite(left)] } else { [opposite(left), left] };
    let free = |p: Pos| text_at(&*host, level, p).is_some_and(|s| physblock::api::replaceable(State::new(&s).id()));
    let to = sides.into_iter().map(|s| next(c.pos, s)).find(|p| free(*p))?;
    let id = host.block_state_id(&format!("{item}[facing={},position=single]", crate::velocity_sensor::name(facing)))?;
    level.set_block(host, to, id, BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS).ok()?;
    let _ = level.play_sound(host, "minecraft:block.wood.place", to.map(|v| f64::from(v) + 0.5), SoundSource::Blocks, 1.0, 0.8);
    if !player.abilities(&*host).is_some_and(|a| a.instabuild) {
        let _ = LivingRef::new(player.entity()).set_hand_item(host, c.hand, held.shrink(1));
    }
    Some(InteractionResult::SuccessServer)
}

#[horizon_part]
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
        let (Some(facing), block) = (state.facing(), state.id()) else { return };
        // Ряд держится, пока за одной из его табличек есть блок.
        let step = opposite(clockwise(facing));
        let first = start(&*host, level, e.pos).unwrap_or(e.pos);
        let back = |p: Pos| text_at(&*host, level, next(p, opposite(facing))).is_none_or(|s| !matches!(State::new(&s).id(), "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air"));
        let long = row(&*host, level, first, block, facing);
        let mut p = first;
        let held = back(e.pos) || (0..long).any(|_| {
            let ok = back(p);
            p = next(p, step);
            ok
        });
        if !held {
            let _ = level.destroy_block(host, e.pos, true, None, false);
            return;
        }
        let shape = position(&*host, level, e.pos, block, facing);
        if state.get("position") != Some(shape)
            && let Some(id) = host.block_state_id(&state.with("position", shape))
        {
            let _ = level.set_block(host, e.pos, id, BlockUpdateFlags::CLIENTS);
        }
        let stored = read(&e.entity.nbt);
        let mut own = stored.clone();
        let order = {
            let mut worlds = lock(&WORLDS);
            let world = worlds.entry(dim.clone()).or_default();
            let kept = world.plates.get(&e.pos).map(|p| &p.label);
            if let Some(new) = pasted(own.as_ref(), kept) {
                // Своё — назад: вставку для всего ряда и постройки разберёт общий тик.
                own = kept.cloned();
                world.pastes.insert(e.pos, new);
            }
            world.writes.remove(&e.pos)
        };
        let is_first = first == e.pos;
        let label = order.or_else(|| {
            if is_first {
                // Новая первая табличка перенимает надпись у бывшей первой.
                own.clone().or_else(|| (long > 1).then(|| label_at(&*host, level, next(e.pos, step))).flatten())
            } else {
                label_at(&*host, level, first).or_else(|| own.clone())
            }
        });
        let label = label.unwrap_or_else(blank);
        if stored.as_ref() != Some(&label) {
            write(&mut e.entity.nbt, &label);
            *e.reply = BlockEntityTickReply::Changed;
            host.block_entity_sync(e.pos);
        }
        let mut worlds = lock(&WORLDS);
        let world = worlds.entry(dim).or_default();
        let seen = world.tick;
        world.plates.insert(e.pos, Plate { label, first: is_first, seen });
    }

    fn block_entity_update_tag(&self, e: &mut BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        let mut out = Compound::default();
        write(&mut out, &read(&e.entity.nbt)?);
        Some(out)
    }

    fn block_entity_render_bounding_box(&self, _: &dyn ClientHost, e: &mut BlockEntityRenderBoundingBoxEvent<'_>) {
        *e.bounds = [-9.0, 0.0, -9.0, 10.0, 1.0, 10.0];
    }

    fn block_entity_submit(&self, host: &dyn ClientHost, e: &mut BlockEntitySubmitEvent<'_>) {
        let Some(text) = host.block_state_string(e.state) else { return };
        let state = State::new(&text);
        let Some(facing) = state.facing().filter(|_| matches!(state.get("position"), Some("left" | "single"))) else { return };
        let Some(label) = read(&e.entity.nbt).filter(|l| !l.name.is_empty()) else { return };
        let Some(level) = host.local_player().and_then(|p| p.entity().level(host)) else { return };
        let long = row(host, level, e.pos, state.id(), facing);
        let d = &mut *e.draw;
        let tall = if label.glow { 5 } else { 6 };
        let space = ((long * 16 - 6) * 7 / tall + 1) as f32;
        let mut shown = label.name.clone();
        while !shown.is_empty() && d.text_width(&Text::literal(shown.clone())).is_ok_and(|w| w > space) {
            shown.pop();
        }
        let line = Text::literal(shown);
        let wide = d.text_width(&line).unwrap_or(0.0);
        let turn = match facing {
            Direction::East => 270.0,
            Direction::South => 180.0,
            Direction::West => 90.0,
            _ => 0.0,
        };
        d.still();
        d.push();
        d.rotate_about([0.0, 1.0, 0.0], turn, [0.5; 3]);
        // Лицо таблички смотрит на север: начало строки — у её левого для читателя края.
        d.translate([1.0 - 3.0 / 16.0, 1.0 - (16 - tall) as f32 / 32.0, 1.0 - 4.05 / 16.0]);
        let k = tall as f32 / 16.0 / 7.0;
        d.scale([-k, -k, -k]);
        let color = if label.glow { COLORS[label.color].1 } else { dark(label.color, false) };
        let _ = d.text(&line, [((space - 1.0) / 2.0 - wide / 2.0).max(0.0), 0.0], color, label.glow, label.glow.then(|| dark(label.color, true)));
        d.pop();
    }
}

// ───────────────────────── окно ─────────────────────────

/// ПКМ пустой рукой или обычным предметом открывает окно с надписью.
pub fn open(host: &mut dyn ClientHost, click: &BlockClick<'_>) -> bool {
    let Some(player) = host.local_player() else { return false };
    let Some(level) = player.entity().level(&*host) else { return false };
    let Some(text) = text_at(&*host, level, click.pos) else { return false };
    let state = State::new(&text);
    if !ours(state.id()) || player.entity().is_shift_key_down(&*host).unwrap_or(false) {
        return false;
    }
    let item = click.stack.map(|s| s.item().id(&*host).as_str().to_owned()).unwrap_or_default();
    if dye(&item).is_some() || item == state.id() || matches!(item.as_str(), "minecraft:glow_ink_sac" | "minecraft:ink_sac" | "minecraft:honeycomb" | "create:wrench" | "create:clipboard") {
        return false;
    }
    let first = start(&*host, level, click.pos).unwrap_or(click.pos);
    let label = label_at(&*host, level, first).unwrap_or_else(blank);
    if label.waxed {
        let _ = host.play_local_sound(&SoundPlay::at("minecraft:block.sign.waxed_interact_fail", SoundSource::Blocks, click.pos.map(|v| f64::from(v) + 0.5)), 0);
        return true;
    }
    if host.mod_screen_open(MOD) {
        let chars: Vec<char> = label.name.chars().collect();
        *lock(&WINDOW) = Some(Window { pos: first, block: state.id().to_owned(), cursor: chars.len(), text: chars, color: 0xFF00_0000 | dark(label.color, label.glow), ticks: 0, close: false });
    }
    true
}

fn closing() {
    if let Some(w) = lock(&WINDOW).take() {
        let [x, y, z] = w.pos;
        lock(&OUTBOX).push(Rename { x, y, z, name: w.text.into_iter().collect() });
    }
}

pub fn client_tick(host: &mut dyn ClientHost) {
    let close = lock(&WINDOW).as_mut().is_some_and(|w| {
        w.ticks += 1;
        w.close
    });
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

fn fits(host: &dyn ClientHost, text: &[char]) -> bool {
    host.text_width(&Text::literal(text.iter().collect::<String>())).is_ok_and(|w| w as f32 <= WIDEST)
}

pub fn typed(host: &dyn ClientHost, c: char) -> bool {
    let mut window = lock(&WINDOW);
    let Some(w) = window.as_mut().filter(|_| host.mod_screen() == Some(MOD)) else { return false };
    insert(host, w, &[c]);
    true
}

fn insert(host: &dyn ClientHost, w: &mut Window, new: &[char]) {
    let mut text = w.text.clone();
    let new: Vec<char> = new.iter().copied().filter(|c| !c.is_control() && *c != '§').collect();
    text.splice(w.cursor..w.cursor, new.iter().copied());
    if fits(host, &text) {
        w.text = text;
        w.cursor += new.len();
    }
}

pub fn key(host: &dyn ClientHost, key: &str, modifiers: u32) -> bool {
    let mut window = lock(&WINDOW);
    let Some(w) = window.as_mut().filter(|_| host.mod_screen() == Some(MOD)) else { return false };
    let control = modifiers & 2 != 0;
    match key {
        "key.keyboard.escape" => return false,
        "key.keyboard.backspace" if w.cursor > 0 => {
            w.cursor -= 1;
            w.text.remove(w.cursor);
        }
        "key.keyboard.delete" if w.cursor < w.text.len() => {
            w.text.remove(w.cursor);
        }
        "key.keyboard.left" => w.cursor = w.cursor.saturating_sub(1),
        "key.keyboard.right" => w.cursor = (w.cursor + 1).min(w.text.len()),
        "key.keyboard.home" => w.cursor = 0,
        "key.keyboard.end" => w.cursor = w.text.len(),
        "key.keyboard.v" if control => {
            let new: Vec<char> = host.clipboard_text().unwrap_or_default().chars().collect();
            insert(host, w, &new);
        }
        "key.keyboard.c" if control => {
            let _ = host.set_clipboard_text(&w.text.iter().collect::<String>());
        }
        _ => {}
    }
    true
}

fn done(size: [f32; 2]) -> [f32; 4] {
    [(size[0] / 2.0).floor() - 100.0, (size[1] / 4.0).floor() + 144.0, 200.0, 20.0]
}

fn over(b: [f32; 4], m: [f32; 2]) -> bool {
    m[0] >= b[0] && m[0] < b[0] + b[2] && m[1] >= b[1] && m[1] < b[1] + b[3]
}

static SIZE: Mutex<[f32; 2]> = Mutex::new([0.0; 2]);

pub fn button(host: &dyn ClientHost, mouse: [f32; 2], released: bool) -> bool {
    let mut window = lock(&WINDOW);
    let Some(w) = window.as_mut().filter(|_| host.mod_screen() == Some(MOD)) else { return false };
    w.close |= !released && over(done(*lock(&SIZE)), mouse);
    true
}

pub fn render(host: &dyn ClientHost, draw: &mut dyn DrawContext, mouse: [f32; 2]) {
    if host.mod_screen() != Some(MOD) {
        return;
    }
    let window = lock(&WINDOW);
    let Some(w) = &*window else { return };
    let size = draw.size();
    *lock(&SIZE) = size;
    draw.fill_gradient([0.0, 0.0, size[0], size[1]], 0xC010_1010, 0xD010_1010);
    let title = host.translate("simulated.nameplate.edit").unwrap_or_default();
    draw.text(&title, [(size[0] / 2.0).floor() - (draw.text_width(&title) / 2.0).floor(), 40.0], 0xFFFF_FFFF, true);

    // Восемь табличек вчетверо крупнее текселя: масштаб 2 × 15/12, листок 32 × 32.
    let color = w.block.trim_start_matches("physblock_aeronautics:");
    let sheet = format!("simulated:block/nameplate/{color}");
    let (cx, cy) = ((size[0] / 2.0).floor(), (size[1] / 2.0).floor() - 26.0);
    let k = 2.5;
    for i in 0..8 {
        let u = if i == 0 { 0.0 } else if i == 7 { 16.0 } else { 8.0 };
        let left = 8.0 - 64.0 + 16.0 * i as f32 - 8.0;
        draw.sprite(&sheet, [u, 12.0, 16.0, 10.0], [cx + left * k, cy + (5.7 - 8.0) * k, 16.0 * k, 10.0 * k], None);
    }
    let text: String = w.text.iter().collect();
    let wide = draw.text_width(&text);
    let from = cx - (wide / 2.0).floor() * 2.0;
    draw.text_scaled(&text, [from, cy], w.color, false, 2.0);
    if w.ticks / 6 % 2 == 0 {
        let before: String = w.text[..w.cursor].iter().collect();
        let x = from + draw.text_width(&before) * 2.0;
        if w.cursor == w.text.len() {
            draw.text_scaled("_", [x, cy], w.color, false, 2.0);
        } else {
            draw.fill([x, cy - 2.0, 2.0, 18.0], w.color);
        }
    }
    let b = done(size);
    let sprite = if over(b, mouse) { "minecraft:widget/button_highlighted" } else { "minecraft:widget/button" };
    draw.sprite(sprite, [0.0, 0.0, 200.0, 20.0], b, None);
    let ready = host.translate("gui.done").unwrap_or_default();
    draw.text(&ready, [b[0] + 100.0 - (draw.text_width(&ready) / 2.0).floor(), b[1] + 6.0], 0xFFFF_FFFF, true);
}

pub fn unload(dim: &str) {
    lock(&WORLDS).remove(dim);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dark_text_is_forty_percent() {
        assert_eq!(dark(0, false), 0x66_6666);
        assert_eq!(dark(BLACK, false), 0);
        assert_eq!(dark(BLACK, true), 0xF0_EBCC);
    }

    #[test]
    fn label_survives_saving() {
        let l = Label { name: "Чайка".into(), color: 4, glow: true, waxed: false };
        let mut nbt = Compound::default();
        assert_eq!(read(&nbt), None);
        write(&mut nbt, &l);
        assert_eq!(read(&nbt), Some(l));
    }

    #[test]
    fn a_paste_keeps_wax_and_glow() {
        let kept = Label { name: "Борт".into(), color: 3, glow: true, waxed: false };
        assert_eq!(pasted(Some(&kept), Some(&kept)), None);
        assert_eq!(pasted(None, Some(&kept)), None);
        assert_eq!(pasted(Some(&kept), None), None);
        let waxed = Label { waxed: true, ..kept.clone() };
        assert_eq!(pasted(Some(&waxed), Some(&kept)), None);
        let new = Label { name: "Чайка".into(), color: 5, glow: false, waxed: true };
        assert_eq!(pasted(Some(&new), Some(&kept)), Some(Label { name: "Чайка".into(), color: 5, glow: true, waxed: false }));
    }

    #[test]
    fn row_starts_clockwise() {
        assert_eq!(clockwise(Direction::North), Direction::East);
        assert!(ours("physblock_aeronautics:light_blue_nameplate") && !ours("physblock_aeronautics:pale_nameplate"));
    }
}
