//! Печатная машинка редстоун-связи: клавиши передают частоты, пока за ней кто-то сидит. Поведение —
//! как у `LinkedTypewriterBlock*`, `LinkedTypewriterInteractionHandler`, `LinkedTypewriterItem*`
//! Create Simulated (MIT), `THIRD_PARTY_NOTICES.md`. Окна — в `typewriter_ui`, передача — в `transmit`.

use crate::keys;
use crate::transmit::{self, Pair, of_stack};
use mod_api::{
    BlockClick, BlockEntityClientTickEvent, BlockEntityClientTicksEvent, BlockEntityPart, BlockEntitySubmitEvent, BlockEntityTickEvent, BlockEntityTickReply, BlockEntityTicksEvent, BlockEntityUpdateTagEvent,
    BlockPart, BlockState, BlockUpdateFlags, ClientHost, CloneItemStackEvent, Compound, Direction, DrawContext, Flow, Hand, Host, HostSide, Identifier, InteractionResult, ItemStack, KeyAction, LevelHost, LevelRef,
    LivingRef, NeighbourUpdate, PayloadCodec, PayloadId, PlayerRef, Registrar, ServerHost, SoundPlay, SoundSource, StateForPlacementEvent, Tag, Text, ToServer,
};
use physblock::api::bodies::{self, Bodies};
use crate::materials::{self, Material};
use physblock::api::{State, clipboard, display, draw, links, opposite, wrench};
use std::collections::{HashMap, HashSet};
use std::sync::{LazyLock, Mutex, MutexGuard, OnceLock};

pub const ID: &str = "physblock_aeronautics:linked_typewriter";
const CONTROLLER: &str = "create:linked_controller";
const LINKS: [&str; 3] = ["create:redstone_link", crate::link_receivers::DIRECTIONAL, crate::link_receivers::MODULATING];
const KEY: &str = "simulated:block/linked_typewriter/key";
const SPACEBAR: &str = "simulated:block/linked_typewriter/key_spacebar";

const KEYS: &str = "Keys";
const TYPED: &str = "typedEntry";
const USER: &str = "CurrentUser";
const NAME: &str = "CustomName";
const DATA: &str = "minecraft:block_entity_data";
const CUSTOM: &str = "minecraft:custom_data";
/// Клиент не видит данных блока в предмете, число клавиш для подсказки лежит отдельно.
const COUNT: &str = "typewriter_keys";
/// Управление, которое машинка гасит и копирует с контроллера; порядок — как в контроллере.
const CONTROLS: [&str; 6] = ["key.forward", "key.back", "key.left", "key.right", "key.jump", "key.sneak"];

pub type Pos = [i32; 3];

pub fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

// ───────────────────────── клавиши ─────────────────────────

/// Клавиша и два предмета её частоты; пустой предмет — пустые данные.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Entry {
    pub code: i32,
    pub items: [Compound; 2],
}

impl Entry {
    fn pair(&self) -> Pair {
        [of_stack(&self.items[0]), of_stack(&self.items[1])]
    }
}

/// Поставить клавишу: у занятой меняются предметы, место в списке прежнее.
pub fn put(all: &mut Vec<Entry>, e: Entry) {
    match all.iter_mut().find(|o| o.code == e.code) {
        Some(o) => *o = e,
        None => all.push(e),
    }
}

pub fn read(nbt: &Compound) -> Vec<Entry> {
    let mut out = Vec::new();
    let Some(Tag::List(l)) = nbt.get(&KEYS.into()) else { return out };
    for i in 0..l.len() {
        let Some(Tag::Compound(c)) = l.get(i) else { continue };
        let Some(Tag::Int(code)) = c.get(&"GLFWKey".into()) else { continue };
        let item = |key: &str| match c.get(&key.into()) {
            Some(Tag::Compound(c)) => c.clone(),
            _ => Compound::default(),
        };
        put(&mut out, Entry { code: *code, items: [item("FirstItem"), item("SecondItem")] });
    }
    out
}

pub fn write(all: &[Entry]) -> Tag {
    let one = |e: &Entry| {
        let [a, b] = e.items.clone().map(Tag::Compound);
        Tag::Compound(Compound::from_iter([("FirstItem".into(), a), ("SecondItem".into(), b), ("GLFWKey".into(), Tag::Int(e.code))]))
    };
    Tag::List(all.iter().map(one).collect::<Vec<_>>().into())
}

/// Что напечатано после нажатия: стирание убирает последний знак, строка не длиннее 24.
fn typed(text: &str, code: i32) -> String {
    let mut all: Vec<char> = text.chars().collect();
    if code == keys::BACKSPACE {
        all.pop();
    } else {
        all.extend(u32::try_from(code).ok().and_then(char::from_u32));
    }
    if all.len() >= 25 {
        all.remove(0);
    }
    all.into_iter().collect()
}

fn text(nbt: &Compound, key: &str) -> String {
    if let Some(Tag::String(s)) = nbt.get(&key.into()) { s.to_string_lossy() } else { String::new() }
}

fn uuid_tag(id: u128) -> Tag {
    Tag::IntArray([96, 64, 32, 0].map(|s| (id >> s) as u32 as i32).to_vec().into())
}

fn uuid(nbt: &Compound) -> Option<u128> {
    let Some(Tag::IntArray(v)) = nbt.get(&USER.into()) else { return None };
    let v: Vec<i32> = v.iter().copied().collect();
    (v.len() == 4).then(|| v.iter().fold(0, |all, p| all << 32 | u128::from(*p as u32)))
}

/// Компоненты предмета, хранящего эту машинку; у пустой их нет.
fn components(nbt: &Compound) -> Compound {
    let mut out = Compound::default();
    let n = read(nbt).len();
    if n > 0 || !text(nbt, TYPED).is_empty() {
        let mut data = Compound::from_iter([("id".into(), Tag::String(ID.into()))]);
        for key in [KEYS, TYPED] {
            if let Some(v) = nbt.get(&key.into()) {
                data.insert(key.into(), v.clone());
            }
        }
        out.insert(DATA.into(), Tag::Compound(data));
    }
    if n > 0 {
        out.insert(CUSTOM.into(), Tag::Compound(Compound::from_iter([(COUNT.into(), Tag::Int(n as i32))])));
    }
    if let Some(name) = nbt.get(&NAME.into()) {
        out.insert("minecraft:custom_name".into(), name.clone());
    }
    out
}

fn part_of(stack: &ItemStack, key: &str) -> Compound {
    match stack.components().and_then(|c| c.as_nbt().get(&key.into()).cloned()) {
        Some(Tag::Compound(c)) => c,
        _ => Compound::default(),
    }
}

/// Предмет с частоты связи: снимок целиком, если он есть, иначе сам предмет и его окраска.
fn sample(slot: Option<&Tag>) -> Compound {
    let bare = |id: Tag, color: Option<&Tag>| {
        let mut out = Compound::from_iter([("id".into(), id), ("count".into(), Tag::Int(1))]);
        if let Some(c) = color {
            out.insert("components".into(), Tag::Compound(Compound::from_iter([("minecraft:dyed_color".into(), c.clone())])));
        }
        out
    };
    match slot {
        Some(Tag::String(s)) if !s.to_string_lossy().is_empty() => bare(Tag::String(s.clone()), None),
        Some(Tag::Compound(c)) => match (c.get(&"Sample".into()), c.get(&"Item".into())) {
            (Some(Tag::Compound(s)), _) => s.clone(),
            (_, Some(Tag::String(s))) if !s.to_string_lossy().is_empty() => bare(Tag::String(s.clone()), c.get(&"Color".into())),
            _ => Compound::default(),
        },
        _ => Compound::default(),
    }
}

/// Двенадцать предметов контроллера по его слотам.
fn controller_items(stack: &ItemStack) -> [Compound; 12] {
    let mut out: [Compound; 12] = Default::default();
    if let Some(Tag::Compound(f)) = part_of(stack, CUSTOM).get(&"create_filter".into())
        && let Some(Tag::List(l)) = f.get(&"Items".into())
    {
        for i in 0..l.len() {
            if let Some(Tag::Compound(c)) = l.get(i)
                && let Some(Tag::Int(slot)) = c.get(&"Slot".into())
                && let Some(Tag::Compound(item)) = c.get(&"Item".into())
                && let Some(place) = usize::try_from(*slot).ok().and_then(|s| out.get_mut(s))
            {
                *place = item.clone();
            }
        }
    }
    out
}

/// Предмет от клиента: только настоящий и в одном экземпляре.
fn clean(host: &dyn Host, item: &Compound) -> Compound {
    if item.is_empty() {
        return Compound::default();
    }
    let Some(mut s) = ItemStack::from_nbt(host, item) else { return Compound::default() };
    let _ = s.set_count(1);
    s.to_nbt(host).unwrap_or_default()
}

// ───────────────────────── сервер ─────────────────────────

const SAVE: u8 = 0;
const CLEAR: u8 = 1;
const PRESS: u8 = 2;
const RELEASE: u8 = 3;
const STOP: u8 = 4;
const BIND: u8 = 5;
const COPY: u8 = 6;

#[derive(PayloadCodec)]
struct Message {
    op: u8,
    x: i32,
    y: i32,
    z: i32,
    code: i32,
    data: Vec<u8>,
}

static TO_SERVER: OnceLock<ToServer<Message>> = OnceLock::new();
static INBOX: Mutex<Vec<(PlayerRef, Message)>> = Mutex::new(Vec::new());

/// Машинка за работой.
#[derive(Default)]
struct Desk {
    user: Option<u128>,
    pressed: Vec<i32>,
    keys: Vec<Entry>,
    typed: String,
    /// Как её зовут, для надписи над панелью.
    name: Option<Tag>,
    signal: bool,
    seen: u64,
}

impl Desk {
    fn press(&mut self, code: i32) {
        if !self.pressed.contains(&code) {
            self.pressed.push(code);
        }
        self.typed = typed(&self.typed, code);
    }

    fn speaking(&self) -> Vec<Pair> {
        self.keys.iter().filter(|e| self.pressed.contains(&e.code)).map(Entry::pair).collect()
    }
}

#[derive(Default)]
struct World {
    tick: u64,
    desks: HashMap<Pos, Desk>,
}

static WORLDS: LazyLock<Mutex<HashMap<String, World>>> = LazyLock::new(Default::default);

fn title(host: &dyn Host, name: Option<&Tag>) -> Text {
    let own = name.and_then(|n| host.text_from_nbt(n).ok().flatten());
    own.unwrap_or_else(|| Text::translate("simulated.linked_typewriter.title", vec![]))
}

fn say(host: &mut dyn ServerHost, player: u128, key: &str, args: Vec<Text>) {
    if let Some(p) = host.player(player) {
        let _ = p.action_bar(host, Text::translate(&format!("simulated.linked_typewriter.{key}"), args));
    }
}

fn sound(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, id: &str) {
    let _ = level.play_sound(host, id, pos.map(|v| f64::from(v) + 0.5), SoundSource::Blocks, 1.0, 0.95 + 0.1 * crate::gas_fx::rand() as f32);
}

/// Посадить игрока за машинку; встаёт из-за прежней.
fn start(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, player: u128) -> bool {
    let dim = level.dimension_id().to_owned();
    let (previous, name) = {
        let mut all = lock(&WORLDS);
        let Some(d) = all.entry(dim).or_default().desks.get_mut(&pos).filter(|d| d.user.is_none()) else { return false };
        d.user = Some(player);
        let name = d.name.clone();
        let here = level.dimension_id();
        let previous = all.iter().flat_map(|(dim, w)| w.desks.iter().map(move |(p, d)| (dim, *p, d))).find(|(dim, p, d)| d.user == Some(player) && (dim.as_str(), *p) != (here, pos)).map(|(dim, p, _)| (dim.clone(), p));
        (previous, name)
    };
    if let Some((dim, p)) = previous
        && let Some(l) = host.level(&dim)
    {
        stop(host, l, p);
    }
    sound(host, level, pos, "create:controller_put");
    let name = title(&*host, name.as_ref());
    say(host, player, "start_controlling", vec![name]);
    true
}

fn stop(host: &mut dyn ServerHost, level: LevelRef, pos: Pos) {
    let (user, name) = {
        let mut all = lock(&WORLDS);
        let Some(d) = all.get_mut(level.dimension_id()).and_then(|w| w.desks.get_mut(&pos)) else { return };
        let Some(user) = d.user.take() else { return };
        d.pressed.clear();
        (user, d.name.clone())
    };
    transmit::speak(level.dimension_id(), pos, Vec::new());
    sound(host, level, pos, "simulated:block.linked_typewriter.ding");
    let name = title(&*host, name.as_ref());
    say(host, user, "stop_controlling", vec![name]);
}

fn in_hands(host: &dyn Host, player: PlayerRef, id: &str) -> Option<(Hand, ItemStack)> {
    [Hand::Main, Hand::Off].into_iter().find_map(|h| LivingRef::new(player.entity()).hand_item(host, h).filter(|s| s.count() > 0 && s.item().id(host) == id).map(|s| (h, s)))
}

fn reach(host: &dyn Host, player: PlayerRef, b: &Bodies<'_>, pos: Pos) -> Option<[f64; 2]> {
    let eye = player.entity().eye_position(host)?;
    let center = pos.map(|v| f64::from(v) + 0.5);
    let at = b.at(pos).and_then(|body| b.to_world(body, center)).unwrap_or(center);
    let far = (0..3).map(|k| (at[k] - eye[k]).powi(2)).sum::<f64>().sqrt();
    let range = LivingRef::new(player.entity()).attribute_value(host, "minecraft:block_interaction_range").unwrap_or(4.5);
    Some([far, range])
}

fn block_at(host: &dyn ServerHost, level: LevelRef, pos: Pos) -> String {
    let text = level.block_state(host, pos).and_then(|s| host.block_state_string(s)).unwrap_or_default();
    State::new(&text).id().to_owned()
}

fn tick(host: &mut dyn ServerHost, b: &mut Bodies<'_>) {
    let (dim, level) = (b.dimension.to_owned(), b.level);
    let mine: Vec<_> = lock(&INBOX).extract_if(.., |(p, _)| p.level(&*host).is_none_or(|l| l == level)).collect();
    for (player, m) in mine {
        receive(host, b, player, m);
    }
    let users: Vec<_> = {
        let mut all = lock(&WORLDS);
        let w = all.entry(dim).or_default();
        w.tick += 1;
        let now = w.tick;
        // Выгружена, снята или уехала с телом: клавиши отпущены, `transmit` замолчит сам.
        w.desks.retain(|_, d| d.seen + 3 >= now);
        w.desks.iter().filter_map(|(p, d)| Some((*p, d.user?))).collect()
    };
    for (pos, user) in users {
        let near = host.player(user).filter(|p| p.level(&*host) == Some(level)).and_then(|p| reach(&*host, p, b, pos)).is_some_and(|[far, range]| far < range);
        if !near {
            stop(host, level, pos);
        }
    }
}

fn receive(host: &mut dyn ServerHost, b: &Bodies<'_>, player: PlayerRef, m: Message) {
    let (level, pos) = (b.level, [m.x, m.y, m.z]);
    let Some([far, range]) = reach(&*host, player, b, pos) else { return };
    if m.op == STOP {
        let own = lock(&WORLDS).get(b.dimension).and_then(|w| w.desks.get(&pos)).is_some_and(|d| d.user == Some(player.uuid()));
        if own {
            stop(host, level, pos);
        }
        return;
    }
    if far > range + 4.0 || (m.op == BIND) != (block_at(&*host, level, pos) != ID) {
        return;
    }
    let known = keys::name(m.code).is_some();
    match m.op {
        PRESS | RELEASE => {
            let mut all = lock(&WORLDS);
            let Some(d) = all.get_mut(b.dimension).and_then(|w| w.desks.get_mut(&pos)).filter(|d| d.user == Some(player.uuid())) else { return };
            if m.op == RELEASE {
                d.pressed.retain(|c| *c != m.code);
            } else if d.keys.iter().any(|e| e.code == m.code) {
                d.press(m.code);
            }
        }
        SAVE | CLEAR => {
            let mut new = match Tag::from_network_bytes(&m.data, None) {
                Ok((Tag::Compound(c), _)) if m.op == SAVE => read(&c),
                _ => Vec::new(),
            };
            new.retain(|e| keys::name(e.code).is_some());
            for e in &mut new {
                e.items = e.items.clone().map(|i| clean(&*host, &i));
            }
            replace(host, level, pos, new, player);
        }
        COPY => {
            let Some((_, stack)) = in_hands(&*host, player, CONTROLLER) else { return };
            let Ok((Tag::IntArray(codes), _)) = Tag::from_network_bytes(&m.data, None) else { return };
            let items = controller_items(&stack);
            let mut new = Vec::new();
            for (i, code) in codes.iter().take(6).enumerate().filter(|(_, c)| keys::name(**c).is_some()) {
                put(&mut new, Entry { code: *code, items: [clean(&*host, &items[2 * i]), clean(&*host, &items[2 * i + 1])] });
            }
            replace(host, level, pos, new, player);
            say(host, player.uuid(), "linked_controller_copy", vec![]);
        }
        BIND if known && LINKS.contains(&block_at(&*host, level, pos).as_str()) => {
            let Some((hand, mut stack)) = in_hands(&*host, player, ID) else { return };
            let Some(link) = host.block_entity(level, pos).and_then(|be| be.data(&*host)) else { return };
            let slot = |i| match link.get(&transmit::FREQ.into()) {
                Some(Tag::List(l)) => sample(l.get(i)),
                _ => Compound::default(),
            };
            let mut data = part_of(&stack, DATA);
            let mut all = read(&data);
            put(&mut all, Entry { code: m.code, items: [clean(&*host, &slot(0)), clean(&*host, &slot(1))] });
            data.insert("id".into(), Tag::String(ID.into()));
            data.insert(KEYS.into(), write(&all));
            let mut custom = part_of(&stack, CUSTOM);
            custom.insert(COUNT.into(), Tag::Int(all.len() as i32));
            let _ = stack.apply_components(&Compound::from_iter([(DATA.into(), Tag::Compound(data)), (CUSTOM.into(), Tag::Compound(custom))]));
            let _ = LivingRef::new(player.entity()).set_hand_item(host, hand, Some(stack));
            say(host, player.uuid(), "bind_success", vec![keys::text(m.code)]);
        }
        _ => {}
    }
}

/// Новые клавиши вместо прежних; нажатые отпускаются.
fn replace(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, new: Vec<Entry>, player: PlayerRef) {
    let Some(be) = host.block_entity(level, pos) else { return };
    let _ = be.merge_data(host, Compound::from_iter([(KEYS.into(), write(&new))]));
    if let Some(d) = lock(&WORLDS).get_mut(level.dimension_id()).and_then(|w| w.desks.get_mut(&pos)) {
        d.pressed.clear();
    }
    if new.len() >= 26 {
        crate::sky::give(host, player, "i_paid_for_the_whole_typewriter");
    }
    host.block_entity_sync(pos);
}

pub fn unload(dim: &str) {
    lock(&WORLDS).remove(dim);
}

pub fn register(r: &mut dyn Registrar) {
    let kind = r.block_entity_type(ID).blocks(&[ID]).build();
    let _ = r.block_entity_part(&kind, Part);
    let item = r.item_key(ID);
    r.item_part(item, Item);
    materials::set(ID, Material::weight(1.0));
    wrench::allow(ID);
    clipboard::settings(ID, "TypewriterKeys", &[KEYS]);
    display::source(ID, "simulated.display_source.typewriter.typed_text", |_, level, pos| Some(lock(&WORLDS).get(level.dimension_id()).and_then(|w| w.desks.get(&pos)).map_or_else(String::new, |d| d.typed.clone())));
    for m in [KEY, SPACEBAR] {
        draw::load_model(m);
    }
    let mut payloads = r.payload_handlers();
    let mut view = payloads.registrar("1");
    let token = view.play_to_server_typed::<Message>(PayloadId(ID.into()), |msg, cx| {
        let player = cx.player().map_err(|e| format!("{e:?}"))?;
        lock(&INBOX).push((player, msg));
        Ok(())
    });
    let _ = TO_SERVER.set(token);
    bodies::on_tick(tick);
}

struct Part;

#[mod_api::horizon_part]
impl BlockPart for Part {
    fn state_for_placement(&self, level: &dyn LevelHost, e: &mut StateForPlacementEvent<'_>) -> Option<Option<BlockState>> {
        let text = level.state_string(e.state)?;
        let look = [Direction::South, Direction::West, Direction::North, Direction::East][(e.context.yaw / 90.0 + 0.5).floor().rem_euclid(4.0) as usize];
        let facing = if e.context.sneaking { look } else { opposite(look) };
        level.block_state_id(&State::new(&text).with("facing", crate::velocity_sensor::name(facing))).map(Some)
    }

    fn set_placed_by(&self, host: &mut dyn ServerHost, e: &mut mod_api::SetPlacedByEvent<'_>) {
        let name = e.stack.and_then(|s| s.components()).and_then(|c| c.as_nbt().get(&"minecraft:custom_name".into()).cloned());
        if let Some(name) = name
            && let Some(be) = host.block_entity(e.level, e.pos)
        {
            let _ = be.merge_data(host, Compound::from_iter([(NAME.into(), name)]));
        }
    }

    /// Пустая рука: сесть, встать. Чужая машинка не отвечает.
    fn use_without_item(&self, host: &mut dyn ServerHost, e: &mut mod_api::UseWithoutItemEvent<'_>) -> Option<InteractionResult> {
        if e.click.hand != Hand::Main || e.click.stack.is_some_and(|s| s.count() > 0) {
            return None;
        }
        let (pos, player) = (e.click.pos, e.click.player);
        let level = host.player(player)?.level(&*host)?;
        let own = lock(&WORLDS).get(level.dimension_id()).and_then(|w| w.desks.get(&pos)).is_some_and(|d| d.user == Some(player));
        if own {
            stop(host, level, pos);
            return Some(InteractionResult::Success);
        }
        start(host, level, pos, player).then_some(InteractionResult::Success)
    }

    fn has_analog_output(&self, _: &dyn LevelHost, e: &mut mod_api::HasAnalogOutputEvent) {
        e.output = true;
    }

    fn analog_output(&self, _: &dyn LevelHost, e: &mut mod_api::AnalogOutputEvent) {
        let used = lock(&WORLDS).get(e.dimension.key().id()).and_then(|w| w.desks.get(&[e.pos.x, e.pos.y, e.pos.z])).is_some_and(|d| d.user.is_some());
        e.output = if used { 15 } else { 0 };
    }

    fn clone_item_stack(&self, host: &dyn Host, e: &mut CloneItemStackEvent<'_>) -> Option<ItemStack> {
        let level = host.level(e.dimension.key().id())?;
        let nbt = host.block_entity(level, [e.pos.x, e.pos.y, e.pos.z])?.data(host)?;
        packed(host, &nbt)
    }

    /// Творческий режим не выбрасывает блоки, но настроенную машинку терять жалко.
    fn on_destroyed_by_player(&self, host: &mut dyn ServerHost, e: &mut mod_api::OnDestroyedByPlayerEvent<'_>) -> Option<bool> {
        let player = host.player(e.player)?;
        if player.is_creative(&*host) != Some(true) {
            return None;
        }
        let level = player.level(&*host)?;
        let nbt = host.block_entity(level, e.pos)?.data(&*host)?;
        if !read(&nbt).is_empty() || nbt.get(&NAME.into()).is_some() {
            let stack = packed(&*host, &nbt)?;
            let _ = level.pop_resource(host, e.pos, stack);
        }
        None
    }
}

fn packed(host: &dyn Host, nbt: &Compound) -> Option<ItemStack> {
    let mut s = ItemStack::new(host.item_key(&Identifier::parse(ID).ok()?)?, 1)?;
    let _ = s.apply_components(&components(nbt));
    Some(s)
}

#[mod_api::horizon_part]
impl BlockEntityPart for Part {
    fn block_entity_ticks(&self, _: &dyn Host, e: &mut BlockEntityTicksEvent<'_>) {
        e.ticks = true;
    }

    fn block_entity_tick(&self, host: &mut dyn ServerHost, e: &mut BlockEntityTickEvent<'_>) {
        *e.reply = BlockEntityTickReply::Unchanged;
        let (dim, pos) = (host.dimension().to_owned(), e.pos);
        let nbt = &mut e.entity.nbt;
        let (user, text, pairs, stale) = {
            let mut all = lock(&WORLDS);
            let w = all.entry(dim.clone()).or_default();
            let now = w.tick;
            let d = w.desks.entry(pos).or_insert_with(|| Desk { typed: text(nbt, TYPED), ..Desk::default() });
            d.seen = now;
            // Клавиши меняют окно, буфер обмена и сохранение мира: хозяин им — данные блока.
            d.keys = read(nbt);
            d.name = nbt.get(&NAME.into()).cloned();
            let stale = d.signal != d.user.is_some();
            d.signal = d.user.is_some();
            (d.user, d.typed.clone(), d.speaking(), stale)
        };
        transmit::speak(&dim, pos, pairs);
        let Some(level) = host.level(&dim) else { return };
        let block = level.block_state(&*host, pos);
        if let Some(state) = block.and_then(|s| host.block_state_string(s))
            && State::new(&state).is("powered") != user.is_some()
            && let Some(id) = host.block_state_id(&State::new(&state).with("powered", if user.is_some() { "true" } else { "false" }))
        {
            let _ = level.set_block(host, pos, id, BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS);
        }
        if stale && let Some(s) = level.block_state(&*host, pos) {
            let _ = level.update_neighbors(host, pos, s, NeighbourUpdate::OutputSignal);
        }
        if self::text(nbt, TYPED) != text {
            nbt.insert(TYPED.into(), Tag::String(text.as_str().into()));
            *e.reply = BlockEntityTickReply::Changed;
        }
        if uuid(nbt) != user {
            match user {
                Some(u) => drop(nbt.insert(USER.into(), uuid_tag(u))),
                None => drop(nbt.remove(&USER.into())),
            }
            *e.reply = BlockEntityTickReply::Changed;
            host.block_entity_sync(pos);
        }
    }

    fn block_entity_update_tag(&self, e: &mut BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        let nbt = &e.entity.nbt;
        let mut out = Compound::from_iter([(USER.into(), crate::materials::sent(nbt, USER))]);
        if let Some(keys) = nbt.get(&KEYS.into()) {
            out.insert(KEYS.into(), keys.clone());
        }
        Some(out)
    }

    fn block_entity_collect_components(&self, e: &mut mod_api::BlockEntityCollectComponentsEvent<'_>) -> Option<Compound> {
        let c = components(&e.entity.nbt);
        (!c.is_empty()).then_some(c)
    }

    fn block_entity_client_ticks(&self, _: &dyn ClientHost, e: &mut BlockEntityClientTicksEvent<'_>) {
        e.ticks = true;
    }

    fn block_entity_client_tick(&self, host: &mut dyn ClientHost, e: &mut BlockEntityClientTickEvent<'_>) {
        let me = host.local_player().map(|p| p.uuid());
        let mine = me.is_some() && uuid(&e.entity.nbt) == me;
        let editor = {
            let mut c = lock(&CLIENT);
            if c.leaving == Some(e.pos) {
                if mine {
                    return;
                }
                c.leaving = None;
            }
            match (c.seat == Some(e.pos), mine) {
                (true, true) => {}
                (true, false) => {
                    c.rise();
                    return;
                }
                (false, true) => {
                    c.rise();
                    c.seat = Some(e.pos);
                }
                (false, false) => return,
            }
            c.missed = 0;
            if c.source.as_ref() != e.entity.nbt.get(&KEYS.into()) {
                c.source = e.entity.nbt.get(&KEYS.into()).cloned();
                c.bound = read(&e.entity.nbt).iter().map(|k| k.code).collect();
            }
            let editor = c.editor.take_if(|(p, _)| *p == e.pos).is_some();
            c.editing |= editor;
            editor
        };
        if editor && !crate::typewriter_ui::open(host, e.pos, read(&e.entity.nbt)) {
            lock(&CLIENT).editing = false;
        }
    }

    fn block_entity_submit(&self, host: &dyn ClientHost, e: &mut BlockEntitySubmitEvent<'_>) {
        let Some(facing) = host.block_state_string(e.state).and_then(|t| State::new(&t).facing()) else { return };
        let d = &mut *e.draw;
        let partial = d.partial();
        let down = {
            let c = lock(&CLIENT);
            if c.seat == Some(e.pos) { c.levels.map(|l| l[0] + (l[1] - l[0]) * partial) } else { [0.0; 14] }
        };
        d.still();
        d.push();
        d.translate([0.5, 0.0, 0.5]);
        d.rotate_about([0.0, 1.0, 0.0], angle(facing), [0.0; 3]);
        for (i, at) in spots().into_iter().enumerate() {
            d.push();
            d.translate([at[0] / 16.0, (at[1] - 0.75 * down[i]) / 16.0, at[2] / 16.0]);
            draw::model(d, if i == 13 { SPACEBAR } else { KEY });
            d.pop();
        }
        d.pop();
    }
}

/// `AngleHelper.horizontalAngle`.
fn angle(facing: Direction) -> f32 {
    match facing {
        Direction::North => 180.0,
        Direction::East => 90.0,
        Direction::West => 270.0,
        _ => 0.0,
    }
}

/// Где стоят клавиши от середины низа блока, в шестнадцатых: ряд из шести, из семи и пробел.
pub fn spots() -> [[f32; 3]; 14] {
    std::array::from_fn(|i| match i {
        0..6 => [-5.0 + 2.0 * i as f32, 5.0, 2.0],
        6..13 => [-6.0 + 2.0 * (i - 6) as f32, 4.0, 4.0],
        _ => [0.0, 3.0, 6.0],
    })
}

/// Какая из нарисованных клавиш опускается под этой кнопкой.
fn spot(code: i32) -> usize {
    match code {
        81 => 0,
        87 => 1,
        69 => 2,
        65 => 6,
        83 => 7,
        68 => 8,
        265 => 4,
        263 => 10,
        264 => 11,
        262 => 12,
        32 => 13,
        48 | 320 => 12,
        49..=57 => (code - 49) as usize,
        321..=329 => (code - 321) as usize,
        _ => scattered(code),
    }
}

/// `RandomSource.create(code).nextInt(13)`: первое число генератора Java.
fn scattered(code: i32) -> usize {
    const MASK: u64 = (1 << 48) - 1;
    let mut seed = (code as u64 ^ 0x5_DEEC_E66D) & MASK;
    loop {
        seed = seed.wrapping_mul(0x5_DEEC_E66D).wrapping_add(0xB) & MASK;
        let bits = (seed >> 17) as i32;
        let left = bits % 13;
        if bits.wrapping_sub(left).wrapping_add(12) >= 0 {
            return left as usize;
        }
    }
}

// ───────────────────────── клиент ─────────────────────────

#[derive(Default)]
struct Client {
    /// За какой машинкой сидит игрок.
    seat: Option<Pos>,
    /// Тиков подряд без вестей от неё.
    missed: u32,
    /// Встал сам, сервер ещё не подтвердил.
    leaving: Option<Pos>,
    /// Открыть окно, как только сервер посадит; второе — тиков ожидания.
    editor: Option<(Pos, u32)>,
    editing: bool,
    source: Option<Tag>,
    bound: HashSet<i32>,
    held: Vec<i32>,
    levels: [[f32; 2]; 14],
    /// Связь, частоту которой ждёт клавиша машинки в руке.
    bind: Option<Pos>,
    /// Клавиши управления: имя настройки и номер.
    mappings: HashMap<String, i32>,
    out: Vec<Message>,
}

static CLIENT: LazyLock<Mutex<Client>> = LazyLock::new(Default::default);

impl Client {
    fn rise(&mut self) {
        (self.seat, self.editing, self.source, self.missed) = (None, false, None, 0);
        self.bound.clear();
        self.held.clear();
        self.levels = Default::default();
    }

    fn send(&mut self, op: u8, [x, y, z]: Pos, code: i32, data: Vec<u8>) {
        self.out.push(Message { op, x, y, z, code, data });
    }

    fn leave(&mut self) {
        if let Some(pos) = self.seat {
            self.send(STOP, pos, 0, Vec::new());
            self.leaving = Some(pos);
            self.rise();
        }
    }

    /// Нужна ли клавиша машинке, а не игре.
    fn takes(&self, mapping: &str) -> bool {
        let code = self.mappings.get(mapping);
        if self.bind.is_some() {
            return code.is_some_and(|c| *c != keys::ESCAPE);
        }
        self.seat.is_some() && !self.editing && (CONTROLS.contains(&mapping) || code.is_some_and(|c| self.bound.contains(c)))
    }
}

/// Окно закрыли: клавиши уходят на сервер, игрок встаёт.
pub fn finish(pos: Pos, all: &[Entry]) {
    save(pos, all, false);
    let mut c = lock(&CLIENT);
    if c.seat == Some(pos) {
        c.leave();
    }
}

pub fn save(pos: Pos, all: &[Entry], clear: bool) {
    let mut c = lock(&CLIENT);
    let data = Tag::Compound(Compound::from_iter([(KEYS.into(), write(all))])).to_network_bytes().unwrap_or_default();
    c.send(if clear { CLEAR } else { SAVE }, pos, 0, data);
}

fn code_of(host: &dyn ClientHost, mapping: &str) -> i32 {
    host.all_keybinds().iter().find(|k| k.id == mapping).and_then(|k| keys::code(&k.key)).unwrap_or(-1)
}

/// Щелчок по блоку на клиенте; `true` — ответ за машинкой.
pub fn click(host: &mut dyn ClientHost, click: &BlockClick<'_>) -> bool {
    let Some(player) = host.local_player() else { return false };
    let Some(level) = player.entity().level(&*host) else { return false };
    let state = level.block_state(&*host, click.pos).and_then(|s| host.block_state_string(s)).unwrap_or_default();
    let block = State::new(&state).id().to_owned();
    let held = click.stack.filter(|s| s.count() > 0);
    if held.is_some_and(|s| s.item().id(&*host) == ID) {
        let mut c = lock(&CLIENT);
        if !LINKS.contains(&block.as_str()) {
            c.bind = None;
            return false;
        }
        drop(c);
        if links::takes_click(&*host, click) {
            return false;
        }
        c = lock(&CLIENT);
        c.bind = if c.bind.is_some() { None } else { Some(click.pos) };
        return true;
    }
    if block != ID {
        return false;
    }
    if in_hands(&*host, player, CONTROLLER).is_some() {
        let codes = CONTROLS.map(|m| code_of(&*host, m));
        let data = Tag::IntArray(codes.to_vec().into()).to_network_bytes().unwrap_or_default();
        lock(&CLIENT).send(COPY, click.pos, 0, data);
        return true;
    }
    if held.is_some() || click.hand != Hand::Main {
        return false;
    }
    if player.entity().is_shift_key_down(&*host).unwrap_or(false) {
        let mut c = lock(&CLIENT);
        if c.seat != Some(click.pos) {
            c.editor = Some((click.pos, 0));
        }
    }
    true
}

/// Щелчок контроллером: сам он при этом не включается.
pub fn copied(host: &dyn ServerHost, click: &BlockClick<'_>) -> bool {
    let Some(player) = host.player(click.player) else { return false };
    player.level(host).is_some_and(|l| block_at(host, l, click.pos) == ID) && in_hands(host, player, CONTROLLER).is_some()
}

pub fn client_tick(host: &mut dyn ClientHost) {
    let screen = host.mod_screen().is_some() || host.observed_screen_id().is_some();
    let paused = host.is_paused();
    let binding = lock(&CLIENT).bind;
    let lost = binding.is_some_and(|pos| {
        let held = host.local_player().is_some_and(|p| in_hands(&*host, p, ID).is_some());
        let link = host.local_player().and_then(|p| p.entity().level(&*host)).and_then(|l| l.block_state(&*host, pos)).and_then(|s| host.block_state_string(s)).is_some_and(|t| LINKS.contains(&State::new(&t).id()));
        screen || !held || !link
    });
    let busy = {
        let c = lock(&CLIENT);
        c.seat.is_some() || c.bind.is_some()
    };
    let mappings: Option<HashMap<_, _>> = busy.then(|| host.all_keybinds().into_iter().filter_map(|k| Some((k.id, keys::code(&k.key)?))).collect());
    let out = {
        let mut c = lock(&CLIENT);
        if let Some(m) = mappings {
            c.mappings = m;
        }
        if lost {
            c.bind = None;
        }
        c.editor = c.editor.take().map(|(p, t)| (p, t + 1)).filter(|(_, t)| *t < 40);
        if c.seat.is_some() && !paused {
            c.missed += 1;
            let down: HashSet<usize> = c.held.iter().map(|k| spot(*k)).collect();
            for (i, l) in c.levels.iter_mut().enumerate() {
                let goal = if down.contains(&i) { 1.0 } else { 0.0 };
                *l = [l[1], l[1] + (goal - l[1]) * 0.4];
            }
            if c.missed > 10 {
                c.rise();
            } else if screen && !c.editing {
                c.leave();
            }
        }
        std::mem::take(&mut c.out)
    };
    if let Some(token) = TO_SERVER.get() {
        for m in out {
            let _ = token.send(host, &m);
        }
    }
}

pub fn input_key(host: &mut dyn ClientHost, key: &str, action: KeyAction) {
    let Some(code) = keys::code(key) else { return };
    let ring = {
        let mut c = lock(&CLIENT);
        if let Some(pos) = c.bind {
            if action == KeyAction::Press {
                c.bind = None;
                if code != keys::ESCAPE {
                    c.send(BIND, pos, code, Vec::new());
                }
            }
            return;
        }
        let Some(pos) = c.seat.filter(|_| !c.editing) else { return };
        if code == keys::ESCAPE && action == KeyAction::Press {
            c.leave();
            return;
        }
        match action {
            KeyAction::Press if c.bound.contains(&code) && !c.held.contains(&code) => {
                c.held.push(code);
                c.send(PRESS, pos, code, Vec::new());
                "tap"
            }
            KeyAction::Release if c.held.contains(&code) => {
                c.held.retain(|k| *k != code);
                c.send(RELEASE, pos, code, Vec::new());
                "untap"
            }
            _ => return,
        }
    };
    if let Some(at) = host.local_player().and_then(|p| p.entity().position(&*host)) {
        let _ = host.play_local_sound(&SoundPlay::at(&format!("simulated:block.linked_typewriter.{ring}"), SoundSource::Players, at.map(|v| v.floor() + 0.5)), 0);
    }
}

/// Нажатие, которое игре отдавать нельзя. Отпускания проходят, иначе клавиша залипнет.
pub fn mapping(name: &str, pressed: bool) -> Flow {
    if pressed && lock(&CLIENT).takes(name) { Flow::Cancel } else { Flow::Continue }
}

/// За машинкой Esc встаёт из-за неё, а не открывает меню.
pub fn keeps_playing(screen: &str) -> bool {
    screen == "paused" && {
        let c = lock(&CLIENT);
        (c.seat.is_some() || c.leaving.is_some()) && !c.editing
    }
}

pub fn movement(e: &mut mod_api::MovementInputEvent) {
    let c = lock(&CLIENT);
    if c.seat.is_none() || c.editing {
        return;
    }
    (e.forward, e.strafe) = (0.0, 0.0);
    for key in [&mut e.jump, &mut e.sneak, &mut e.forward_key, &mut e.backward_key, &mut e.left_key, &mut e.right_key, &mut e.sprint] {
        *key = false;
    }
}

/// Рамка связи, чья частота ждёт клавишу.
pub fn outline(host: &dyn ClientHost, e: &mut mod_api::SubmitCustomGeometryEvent<'_>) {
    let Some(pos) = lock(&CLIENT).bind else { return };
    let mut out = Vec::new();
    for b in host.block_collision(pos) {
        let corner = |i: usize| [0, 1, 2].map(|k| f64::from(pos[k]) + b[if i >> k & 1 == 1 { k + 3 } else { k }]);
        for i in 0..8 {
            for k in (0..3).filter(|k| i >> k & 1 == 0) {
                let [from, to] = [corner(i), corner(i | 1 << k)].map(bodies::shown);
                out.push(mod_api::WorldLine::new(from, to, 0xFF_B73C2D, 1.0, mod_api::WorldDepth::Tested));
            }
        }
    }
    let _ = e.draw.lines(&out);
}

fn colored(text: Text, color: &str) -> Text {
    let mut style = mod_api::text::TextStyle::default();
    style.color = Some(color.into());
    text.with_style(style)
}

pub fn hud(host: &dyn ClientHost, draw: &mut dyn DrawContext) {
    if lock(&CLIENT).bind.is_none() {
        return;
    }
    let mut lines = vec![colored(Text::translate("create.linked_controller.bind_mode", vec![]), "gold")];
    let full = host.translate("simulated.linked_typewriter.bind_item").unwrap_or_default();
    let mut line = String::new();
    for word in full.split(' ') {
        let longer = if line.is_empty() { word.to_owned() } else { format!("{line} {word}") };
        if !line.is_empty() && draw.text_width(&longer) > 200.0 {
            lines.push(colored(Text::literal(std::mem::replace(&mut line, word.to_owned())), "gray"));
        } else {
            line = longer;
        }
    }
    lines.push(colored(Text::literal(line), "gray"));
    let [w, h] = draw.size();
    let wide = lines.iter().map(|l| host.text_width(l).unwrap_or(0)).max().unwrap_or(0) as f32;
    let _ = draw.gui_tooltip(&lines, [(w / 3.0).floor() - (wide / 2.0).floor(), h - lines.len() as f32 * 9.0 - 24.0]);
}

struct Item;

#[mod_api::horizon_part]
impl mod_api::ItemPart for Item {
    /// По связи машинка не ставится: клиент ждёт клавишу.
    fn use_on(&self, host: HostSide, e: &mut mod_api::UseOnEvent<'_>) -> Option<InteractionResult> {
        let HostSide::Server(host) = host else { return None };
        let level = host.player(e.player)?.level(&*host)?;
        LINKS.contains(&block_at(&*host, level, e.pos).as_str()).then_some(InteractionResult::Consume)
    }

    fn use_item(&self, host: HostSide, _: &mut mod_api::UseItemEvent<'_>) -> Option<InteractionResult> {
        if let HostSide::Client(_) = host {
            lock(&CLIENT).bind = None;
        }
        None
    }

    fn tooltip(&self, _: &dyn ClientHost, e: &mut mod_api::TooltipEvent<'_>) {
        if let Some(Tag::Int(n)) = part_of(e.stack, CUSTOM).get(&COUNT.into()) {
            e.lines.push((colored(Text::translate("simulated.linked_typewriter.key_count", vec![Text::literal(n.to_string())]), "gold"), u32::MAX));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mod_api::serde_json::{Value, from_str};

    fn item(id: &str) -> Compound {
        Compound::from_iter([("id".into(), Tag::String(id.into())), ("count".into(), Tag::Int(1))])
    }

    fn entry(code: i32, a: &str) -> Entry {
        Entry { code, items: [item(a), Compound::default()] }
    }

    #[test]
    fn keys_survive_saving() {
        let all = vec![entry(81, "minecraft:stone"), entry(32, "minecraft:dirt")];
        let nbt = Compound::from_iter([(KEYS.into(), write(&all))]);
        assert_eq!(read(&nbt), all);
        // И дорогу по сети: пустой предмет в списке не теряется.
        let bytes = Tag::Compound(nbt).to_network_bytes().unwrap();
        let Ok((Tag::Compound(back), _)) = Tag::from_network_bytes(&bytes, None) else { panic!() };
        assert_eq!(read(&back), all);
        assert!(read(&Compound::default()).is_empty());
    }

    #[test]
    fn a_key_has_one_frequency() {
        let mut all = vec![entry(81, "a:a"), entry(87, "a:b")];
        put(&mut all, entry(81, "a:c"));
        assert_eq!(all, [entry(81, "a:c"), entry(87, "a:b")]);
    }

    #[test]
    fn text_is_typed_and_erased() {
        assert_eq!(typed("A", 66), "AB");
        assert_eq!(typed("AB", keys::BACKSPACE), "A");
        assert_eq!(typed("", keys::BACKSPACE), "");
        let long = "A".repeat(24);
        assert_eq!(typed(&long, 66), format!("{}B", "A".repeat(23)));
    }

    #[test]
    fn pressed_keys_speak_their_frequency() {
        let mut d = Desk { keys: vec![entry(81, "a:a"), entry(87, "a:b")], ..Desk::default() };
        assert!(d.speaking().is_empty());
        d.press(87);
        d.press(87);
        assert_eq!(d.speaking(), [entry(87, "a:b").pair()]);
        assert_ne!(entry(87, "a:b").pair(), entry(81, "a:a").pair());
        assert_eq!((d.pressed.len(), d.typed.as_str()), (1, "WW"));
        // Клавишу убрали из списка, пока её держат.
        d.keys.pop();
        assert!(d.speaking().is_empty());
    }

    #[test]
    fn the_player_survives_saving() {
        let id = 0x0123_4567_89AB_CDEF_FEDC_BA98_7654_3210_u128;
        assert_eq!(uuid(&Compound::from_iter([(USER.into(), uuid_tag(id))])), Some(id));
        assert_eq!(uuid(&Compound::default()), None);
    }

    #[test]
    fn an_empty_typewriter_stacks_with_a_fresh_one() {
        assert!(components(&Compound::from_iter([(KEYS.into(), write(&[])), (TYPED.into(), Tag::String("".into()))])).is_empty());
        let c = components(&Compound::from_iter([(KEYS.into(), write(&[entry(81, "a:a")])), (USER.into(), uuid_tag(1))]));
        let Some(Tag::Compound(data)) = c.get(&DATA.into()) else { panic!() };
        assert_eq!(read(data), [entry(81, "a:a")]);
        // Кто сидел — в предмет не уходит, а без `id` игра данные отвергнет.
        assert!(data.get(&USER.into()).is_none() && data.get(&"id".into()).is_some());
        let Some(Tag::Compound(custom)) = c.get(&CUSTOM.into()) else { panic!() };
        assert_eq!(custom.get(&COUNT.into()), Some(&Tag::Int(1)));
    }

    #[test]
    fn a_link_gives_its_frequency() {
        assert_eq!(sample(Some(&Tag::String("a:a".into()))), item("a:a"));
        assert_eq!(sample(Some(&Tag::String("".into()))), Compound::default());
        assert_eq!(sample(None), Compound::default());
        let full = Tag::Compound(Compound::from_iter([("Item".into(), Tag::String("a:a".into())), ("Sample".into(), Tag::Compound(item("a:b")))]));
        assert_eq!(sample(Some(&full)), item("a:b"));
        let dyed = Tag::Compound(Compound::from_iter([("Item".into(), Tag::String("a:a".into())), ("Color".into(), Tag::Int(5))]));
        let mut want = item("a:a");
        want.insert("components".into(), Tag::Compound(Compound::from_iter([("minecraft:dyed_color".into(), Tag::Int(5))])));
        assert_eq!(sample(Some(&dyed)), want);
        // Частота от этого та же, что у самой связи.
        assert_eq!(of_stack(&sample(Some(&Tag::String("a:a".into())))), of_stack(&item("a:a")));
    }

    #[test]
    fn drawn_keys() {
        for code in 0..400 {
            assert!(spot(code) < 14 && scattered(code) < 13, "{code}");
        }
        assert_eq!((spot(32), spot(49), spot(57), spot(87)), (13, 0, 8, 1));
        for [x, y, z] in spots() {
            assert!(x.abs() < 8.0 && (0.0..16.0).contains(&y) && z.abs() < 8.0);
        }
    }

    #[test]
    fn the_seat_takes_only_its_keys() {
        let mut c = Client::default();
        c.mappings = [("key.forward".into(), 87), ("key.inventory".into(), 69), ("key.drop".into(), 81), ("key.menu".into(), keys::ESCAPE)].into();
        assert!(!c.takes("key.forward"));
        c.seat = Some([0; 3]);
        c.bound = [81].into();
        assert!(c.takes("key.forward") && c.takes("key.drop") && !c.takes("key.inventory"));
        c.editing = true;
        assert!(!c.takes("key.drop"));
        c.rise();
        assert!(!c.takes("key.forward") && c.bound.is_empty());
        c.bind = Some([0; 3]);
        assert!(c.takes("key.inventory") && !c.takes("key.menu"));
    }

    #[test]
    fn leaving_tells_the_server_once() {
        let mut c = Client { seat: Some([1, 2, 3]), ..Client::default() };
        c.leave();
        c.leave();
        assert_eq!(c.out.iter().map(|m| (m.op, m.x, m.y, m.z)).collect::<Vec<_>>(), [(STOP, 1, 2, 3)]);
        assert_eq!(c.leaving, Some([1, 2, 3]));
    }

    #[test]
    fn data_files() {
        let block: Value = from_str(include_str!("../data/physblock_aeronautics/horizon/block/linked_typewriter.json")).unwrap();
        let states: Value = from_str(include_str!("../assets/physblock_aeronautics/blockstates/linked_typewriter.json")).unwrap();
        let recipe: Value = from_str(include_str!("../data/physblock_aeronautics/recipe/mechanical_crafting/linked_typewriter.json")).unwrap();
        let loot: Value = from_str(include_str!("../data/physblock_aeronautics/loot_table/blocks/linked_typewriter.json")).unwrap();
        let earned: Value = from_str(include_str!("../data/physblock_aeronautics/advancement/i_paid_for_the_whole_typewriter.json")).unwrap();
        assert!(block.is_object());
        for f in ["north", "south", "west", "east"] {
            assert!(states.to_string().contains(&format!("facing={f}")), "{states}");
        }
        assert!(recipe.to_string().contains(ID) && loot.to_string().contains("minecraft:block_entity_data"), "{loot}");
        assert!(earned["criteria"]["0"].is_object());
        for tag in [include_str!("../data/minecraft/tags/block/mineable/axe.json"), include_str!("../data/minecraft/tags/block/mineable/pickaxe.json")] {
            assert!(tag.contains(ID));
        }
    }
}
