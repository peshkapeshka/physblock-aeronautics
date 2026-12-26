//! Схема конструкции: лист на стене или полу, который показывает постройку и силы на ней. Поведение —
//! как у `ContraptionDiagramItem/Entity`, `DiagramConfig` и `DiagramDataPacket` Create Simulated (MIT),
//! `THIRD_PARTY_NOTICES.md`.
//!
//! У оригинала это висящая сущность; здесь — тонкие блоки: большой лист держат несколько клеток, а
//! настройки хранит нижняя левая. Окно — в `diagram_ui.rs`, рисунок — в `diagram_view.rs`, учёт сил —
//! в `forces.rs`.

use crate::forces::{self, Force, Group};
use crate::velocity_sensor::name;
use crate::{diagram_ui, nameplate, sky};
use mod_api::*;
use physblock::api::bodies::{self, Bodies};
use physblock::api::contraptions::BlockRules;
use physblock::api::materials::{self, Material};
use physblock::api::{State, opposite, replaceable};
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, MutexGuard, OnceLock};

pub const ID: &str = "physblock_aeronautics:contraption_diagram";
/// Дальше этого настройки от игрока не принимаются (`DiagramSavePacket`).
const REACH: f64 = 64.0;
/// Столько тиков живёт список клеток постройки и ждёт ответа вопрос игрока.
const STALE: u64 = 20;

type Pos = [i32; 3];

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn text_at(host: &dyn Host, level: LevelRef, p: Pos) -> Option<String> {
    level.block_state(host, p).and_then(|s| host.block_state_string(s))
}

fn shift(p: Pos, d: Direction, n: i32) -> Pos {
    let s = crate::link_receivers::normal(d);
    [0, 1, 2].map(|i| p[i] + s[i] * n)
}

fn clockwise(d: Direction) -> Direction {
    match d {
        Direction::North => Direction::East,
        Direction::East => Direction::South,
        Direction::South => Direction::West,
        Direction::West => Direction::North,
        d => d,
    }
}

// ───────────────────────── лист ─────────────────────────

/// Клетка листа `size` × `size`: `right`-я вправо и `up`-я вверх от нижней левой.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sheet {
    pub facing: Direction,
    pub turn: Direction,
    pub size: i32,
    pub right: i32,
    pub up: i32,
}

impl Sheet {
    pub fn read(state: &State<'_>) -> Option<Sheet> {
        if state.id() != ID {
            return None;
        }
        let turn = [Direction::North, Direction::South, Direction::West, Direction::East].into_iter().find(|d| state.get("turn") == Some(name(*d)))?;
        let (size, i) = match state.get("part")? {
            "s1" => (1, 0),
            part => (part[1..2].parse().ok()?, part.get(3..)?.parse().ok()?),
        };
        Some(Sheet { facing: state.facing()?, turn, size, right: i % size, up: i / size })
    }

    pub fn state(&self) -> String {
        let part = if self.size == 1 { "s1".to_owned() } else { format!("s{}_{}", self.size, self.right + self.up * self.size) };
        format!("{ID}[facing={},part={part},turn={}]", name(self.facing), name(self.turn))
    }

    /// Куда у листа право и верх, если смотреть на него.
    pub fn axes(&self) -> [Direction; 2] {
        match self.facing {
            Direction::Up => [clockwise(self.turn), self.turn],
            Direction::Down => [clockwise(self.turn), opposite(self.turn)],
            side => [opposite(clockwise(side)), Direction::Up],
        }
    }

    /// Нижняя левая клетка листа, чья клетка `self` стоит в `p`.
    pub fn corner(&self, p: Pos) -> Pos {
        let [right, up] = self.axes();
        shift(shift(p, right, -self.right), up, -self.up)
    }

    /// Все клетки того же листа.
    pub fn all(&self, p: Pos) -> Vec<(Pos, Sheet)> {
        let ([right, up], corner) = (self.axes(), self.corner(p));
        (0..self.size * self.size)
            .map(|i| {
                let s = Sheet { right: i % self.size, up: i / self.size, ..*self };
                (shift(shift(corner, right, s.right), up, s.up), s)
            })
            .collect()
    }

    /// Держится ли клетка за блок с этой стороны: за стену или за соседнюю клетку листа.
    fn tied(&self, side: Direction) -> bool {
        let [right, up] = self.axes();
        side == opposite(self.facing)
            || side == right && self.right + 1 < self.size
            || side == opposite(right) && self.right > 0
            || side == up && self.up + 1 < self.size
            || side == opposite(up) && self.up > 0
    }

    /// Как висит лист, градусы (`getYRot`, `getXRot` сущности оригинала).
    fn angles(&self) -> [f32; 2] {
        let turn = |d: Direction| match d {
            Direction::West => 90.0,
            Direction::North => 180.0,
            Direction::East => 270.0,
            _ => 0.0,
        };
        match self.facing {
            Direction::Up => [180.0 + turn(self.turn), -90.0],
            Direction::Down => [180.0 + turn(self.turn), 90.0],
            side => [turn(side), 0.0],
        }
    }
}

/// Самый большой лист, который ложится от клетки `p`: до трёх клеток в ряду.
fn largest(facing: Direction, turn: Direction, p: Pos, fits: impl Fn(Pos) -> bool) -> Option<Sheet> {
    [3, 2, 1].into_iter().find_map(|size| {
        let middle = i32::from(size == 3);
        let s = Sheet { facing, turn, size, right: middle, up: middle };
        s.all(p).iter().all(|(q, _)| fits(*q)).then_some(s)
    })
}

fn face_of(d: Direction) -> BlockFace {
    match d {
        Direction::Down => BlockFace::Down,
        Direction::Up => BlockFace::Up,
        Direction::North => BlockFace::North,
        Direction::South => BlockFace::South,
        Direction::West => BlockFace::West,
        Direction::East => BlockFace::East,
    }
}

/// Держит и то, что оригинал считает твёрдым без опоры в середине грани: повторитель и компаратор.
fn diode(id: &str) -> bool {
    matches!(id, "minecraft:repeater" | "minecraft:comparator")
}

/// Стоит ли за клеткой опора; о незагруженной не судим.
fn held(host: &dyn Host, level: LevelRef, p: Pos, facing: Direction) -> bool {
    let q = shift(p, facing, -1);
    level.block_face_sturdy(host, q, face_of(facing), SupportType::Center) != Some(false) || text_at(host, level, q).is_none_or(|s| diode(State::new(&s).id()))
}

fn item(host: &dyn Host) -> Option<ItemStack> {
    ItemStack::new(host.item_key(&Identifier::parse(ID).ok()?)?, 1)
}

/// Убирает прочие клетки листа.
fn clear(host: &mut dyn ServerHost, level: LevelRef, sheet: Sheet, p: Pos) {
    let Some(air) = host.block_state_id("minecraft:air") else { return };
    for (q, s) in sheet.all(p) {
        if q != p && text_at(&*host, level, q).is_some_and(|t| Sheet::read(&State::new(&t)) == Some(s)) {
            let _ = level.set_block(host, q, air, BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS);
        }
    }
}

// ───────────────────────── настройки ─────────────────────────

/// Настройки одного листа (`DiagramConfig`). Рамка заметки считается от нижней левой клетки листа,
/// чтобы пережить сборку и разборку.
#[derive(Clone, Debug, PartialEq, PayloadCodec)]
pub struct Config {
    /// Показанные силы: бит на каждый вид.
    pub groups: u8,
    pub center: bool,
    pub merge: bool,
    pub yaw: f32,
    pub pitch: f32,
    pub note: bool,
    pub scope: Vec<i32>,
    pub note_yaw: f32,
    pub note_pitch: f32,
}

impl Config {
    fn new(sheet: &Sheet) -> Config {
        let [yaw, pitch] = sheet.angles();
        let groups = Group::ALL.iter().filter(|g| **g != Group::Drag).fold(0, |all, g| all | 1 << *g as u8);
        Config { groups, center: false, merge: false, yaw: -yaw, pitch, note: false, scope: vec![0; 6], note_yaw: 0.0, note_pitch: 0.0 }
    }

    pub fn shows(&self, g: Group) -> bool {
        self.groups >> g as u8 & 1 != 0
    }

    fn sane(mut self) -> Config {
        let angle = |v: f32| if v.is_finite() { v.rem_euclid(360.0) } else { 0.0 };
        let tilt = |v: f32| if v.is_finite() { v.clamp(-90.0, 90.0) } else { 0.0 };
        self.scope.resize(6, 0);
        self.scope.iter_mut().for_each(|v| *v = (*v).clamp(-4096, 4096));
        Config { yaw: angle(self.yaw), pitch: tilt(self.pitch), note_yaw: angle(self.note_yaw), note_pitch: tilt(self.note_pitch), ..self }
    }
}

const CONFIG: &str = "Config";

fn read(nbt: &Compound, sheet: &Sheet) -> Config {
    let start = Config::new(sheet);
    let Some(Tag::Compound(c)) = nbt.get(&CONFIG.into()) else { return start };
    let float = |k: &str, or: f32| if let Some(Tag::Float(v)) = c.get(&k.into()) { f32::from_bits(*v) } else { or };
    let flag = |k: &str| matches!(c.get(&k.into()), Some(Tag::Byte(v)) if *v != 0);
    Config {
        groups: if let Some(Tag::Int(v)) = c.get(&"Groups".into()) { *v as u8 } else { start.groups },
        center: flag("Center"),
        merge: flag("Merge"),
        yaw: float("Yaw", start.yaw),
        pitch: float("Pitch", start.pitch),
        note: flag("Note"),
        scope: if let Some(Tag::IntArray(v)) = c.get(&"NoteScope".into()) { v.to_vec() } else { start.scope },
        note_yaw: float("NoteYaw", 0.0),
        note_pitch: float("NotePitch", 0.0),
    }
    .sane()
}

fn write(c: &Config) -> Compound {
    let flag = |v: bool| Tag::Byte(i8::from(v));
    let float = |v: f32| Tag::Float(v.to_bits());
    let inner = Compound::from_iter([
        ("Groups".into(), Tag::Int(i32::from(c.groups))),
        ("Center".into(), flag(c.center)),
        ("Merge".into(), flag(c.merge)),
        ("Yaw".into(), float(c.yaw)),
        ("Pitch".into(), float(c.pitch)),
        ("Note".into(), flag(c.note)),
        ("NoteScope".into(), Tag::IntArray(c.scope.clone().into())),
        ("NoteYaw".into(), float(c.note_yaw)),
        ("NotePitch".into(), float(c.note_pitch)),
    ]);
    Compound::from_iter([(CONFIG.into(), Tag::Compound(inner))])
}

// ───────────────────────── разговор с окном ─────────────────────────

/// От окна: `config` — сохранить, без него — спросить силы.
#[derive(Clone, Debug, PartialEq, PayloadCodec)]
pub struct Ask {
    pub pos: Vec<i32>,
    pub config: Option<Config>,
}

/// Силы и масса постройки: на каждую силу шесть чисел — точка и вектор, в координатах участка.
#[derive(Clone, Debug, Default, PartialEq, PayloadCodec)]
pub struct Data {
    pub name: String,
    pub mass: f64,
    pub center: Vec<f64>,
    pub groups: Vec<u8>,
    pub values: Vec<f64>,
}

impl Data {
    fn pack(name: String, mass: f64, center: [f64; 3], forces: &[Force]) -> Data {
        Data { name, mass, center: center.to_vec(), groups: forces.iter().map(|f| f.group as u8).collect(), values: forces.iter().flat_map(|f| f.at.into_iter().chain(f.force)).collect() }
    }

    pub fn forces(&self) -> Vec<Force> {
        let three = |v: &[f64]| [v[0], v[1], v[2]];
        self.groups.iter().zip(self.values.chunks_exact(6)).filter_map(|(g, v)| Some(Force { group: Group::from_index(*g)?, at: three(v), force: three(&v[3..]) })).collect()
    }
}

/// Окну: открыться с настройками `open`, показать `data`; ни того ни другого — закрыться.
#[derive(Clone, Debug, PartialEq, PayloadCodec)]
pub struct News {
    pub pos: Vec<i32>,
    pub open: Option<Config>,
    pub data: Option<Data>,
}

pub static TO_SERVER: OnceLock<ToServer<Ask>> = OnceLock::new();
static TO_CLIENT: OnceLock<ToClient<News>> = OnceLock::new();

enum Order {
    Open(Pos),
    Say(Ask),
}

static INBOX: Mutex<Vec<(PlayerRef, Order)>> = Mutex::new(Vec::new());

/// Кто ждёт ответа, о каком листе и на какой постройке, и с какого тика.
struct Wait {
    player: PlayerRef,
    pos: Pos,
    body: u64,
    since: u64,
}

#[derive(Default)]
struct World {
    tick: u64,
    waits: Vec<Wait>,
    cells: HashMap<u64, (u64, Vec<(Pos, String)>)>,
}

static WORLDS: LazyLock<Mutex<HashMap<String, World>>> = LazyLock::new(Default::default);

fn sheet_at(host: &dyn Host, level: LevelRef, p: Pos) -> Option<Sheet> {
    Sheet::read(&State::new(&text_at(host, level, p)?))
}

fn send(host: &mut dyn ServerHost, player: PlayerRef, news: &News) {
    if let Some(token) = TO_CLIENT.get() {
        let _ = token.send(host, player, news);
    }
}

fn tick(host: &mut dyn ServerHost, b: &mut Bodies<'_>) {
    let mine: Vec<_> = lock(&INBOX).extract_if(.., |(p, _)| p.level(&*host).is_none_or(|l| l == b.level)).collect();
    let mut all = lock(&WORLDS);
    let world = all.entry(b.dimension.to_owned()).or_default();
    world.tick += 1;
    let now = world.tick;
    for (player, order) in mine {
        let pos = match &order {
            Order::Open(p) => *p,
            Order::Say(a) => match a.pos[..] {
                [x, y, z] => [x, y, z],
                _ => continue,
            },
        };
        let gone = News { pos: pos.to_vec(), open: None, data: None };
        let sheet = sheet_at(&*host, b.level, pos).filter(|s| s.right == 0 && s.up == 0);
        let (Some(sheet), Some(body)) = (sheet, b.at(pos)) else {
            if let Order::Open(_) = order {
                let mut style = text::TextStyle::default();
                style.color = Some("red".into());
                let _ = player.action_bar(host, Text::translate("simulated.contraption_diagram.cannot_use", vec![]).with_style(style));
            } else {
                send(host, player, &gone);
            }
            continue;
        };
        let middle = pos.map(|v| f64::from(v) + 0.5);
        let at = b.to_world(body, middle).unwrap_or(middle);
        let near = player.entity().eye_position(&*host).is_some_and(|e| (0..3).map(|i| (e[i] - at[i]).powi(2)).sum::<f64>() < REACH * REACH);
        let Some(be) = host.block_entity(b.level, pos).filter(|_| near) else {
            send(host, player, &gone);
            continue;
        };
        match order {
            Order::Open(_) => {
                forces::watch(b.dimension, body, 30);
                let config = read(&be.data(&*host).unwrap_or_default(), &sheet);
                sky::give(host, player, "measure_once_build_twice");
                send(host, player, &News { open: Some(config), ..gone });
            }
            Order::Say(Ask { config: Some(c), .. }) => {
                let _ = be.merge_data(host, write(&c.sane()));
            }
            Order::Say(_) => {
                forces::watch(b.dimension, body, 30);
                world.waits.push(Wait { player, pos, body, since: now });
            }
        }
    }
    world.cells.retain(|_, (since, _)| now < *since + STALE);
    // Силы за целый тик известны не раньше следующего: ответ ждёт их.
    let mut answers = Vec::new();
    world.waits.retain(|w| {
        let Some(forces) = forces::last(b.dimension, w.body) else { return now < w.since + STALE };
        answers.push((w.player, w.pos, w.body, forces));
        false
    });
    for (player, pos, body, mut forces) in answers {
        let (_, cells) = world.cells.entry(body).or_insert_with(|| (now, forces::body_cells(&*host, b.level, pos)));
        forces.extend(forces::natural(b, body, cells));
        let center = b.center_of_mass(body).and_then(|c| b.to_plot(body, c)).unwrap_or(pos.map(f64::from));
        let name = nameplate::body_name(b.dimension, body).unwrap_or_default();
        let data = Data::pack(name, b.mass(body), center, &forces);
        send(host, player, &News { pos: pos.to_vec(), open: None, data: Some(data) });
    }
}

pub fn unload(dim: &str) {
    lock(&WORLDS).remove(dim);
}

pub fn register(r: &mut dyn Registrar) {
    let kind = r.block_entity_type(ID).blocks(&[ID]).build();
    let _ = r.block_entity_part(&kind, Part);
    let block = r.block_key(ID);
    r.block_part(block, Part);
    // У сущности оригинала веса нет.
    materials::set(ID, Material::weight(0.01));
    BlockRules::new().brittle().attached_to(|s, side| Sheet::read(s).is_some_and(|s| s.tied(side))).register(ID);
    let mut payloads = r.payload_handlers();
    let mut view = payloads.registrar("1");
    let token = view.play_to_server_typed::<Ask>(PayloadId(ID.into()), |msg, cx| {
        let player = cx.player().map_err(|e| format!("{e:?}"))?;
        lock(&INBOX).push((player, Order::Say(msg)));
        Ok(())
    });
    let _ = TO_SERVER.set(token);
    let token = view.play_to_client_typed::<News>(PayloadId(format!("{ID}/news")), |msg, _| {
        diagram_ui::hear(msg);
        Ok(())
    });
    let _ = TO_CLIENT.set(token);
    bodies::on_tick(tick);
}

struct Part;

#[horizon_part]
impl BlockPart for Part {
    /// На кликнутой грани; верх листа на полу и потолке — куда смотрит игрок.
    fn state_for_placement(&self, level: &dyn LevelHost, e: &mut StateForPlacementEvent<'_>) -> Option<Option<BlockState>> {
        let facing = e.context.face;
        let look = [Direction::South, Direction::West, Direction::North, Direction::East][(e.context.yaw / 90.0 + 0.5).floor().rem_euclid(4.0) as usize];
        let turn = if matches!(facing, Direction::Up | Direction::Down) { look } else { Direction::North };
        let p = e.context.pos;
        let id = |q: Pos| level.block_state(q).and_then(|s| level.state_block(s)).map(str::to_owned);
        let sheet = largest(facing, turn, [p.x, p.y, p.z], |q| {
            let back = shift(q, facing, -1);
            id(q).is_some_and(|b| replaceable(&b)) && (level.face_sturdy(back, face_of(facing), SupportType::Center) == Some(true) || id(back).is_some_and(|b| diode(&b)))
        });
        Some(sheet.and_then(|s| level.block_state_id(&s.state())))
    }

    fn set_placed_by(&self, host: &mut dyn ServerHost, e: &mut SetPlacedByEvent<'_>) {
        let Some(sheet) = host.block_state_string(e.state).and_then(|s| Sheet::read(&State::new(&s))) else { return };
        for (q, s) in sheet.all(e.pos) {
            if q != e.pos
                && text_at(&*host, e.level, q).is_some_and(|t| replaceable(State::new(&t).id()))
                && let Some(id) = host.block_state_id(&s.state())
            {
                let _ = e.level.set_block(host, q, id, BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS);
            }
        }
    }

    fn use_without_item(&self, host: &mut dyn ServerHost, e: &mut UseWithoutItemEvent<'_>) -> Option<InteractionResult> {
        let player = host.player(e.click.player)?;
        let sheet = sheet_at(&*host, player.level(&*host)?, e.click.pos)?;
        // Постройку под листом знает только тик физики.
        lock(&INBOX).push((player, Order::Open(sheet.corner(e.click.pos))));
        Some(InteractionResult::Success)
    }

    /// Лист ломается целиком и бросает один предмет.
    fn on_destroyed_by_player(&self, host: &mut dyn ServerHost, e: &mut OnDestroyedByPlayerEvent<'_>) -> Option<bool> {
        let player = host.player(e.player)?;
        let level = player.level(&*host)?;
        let sheet = host.block_state_string(e.state).and_then(|s| Sheet::read(&State::new(&s))).filter(|s| s.size > 1)?;
        clear(host, level, sheet, e.pos);
        if player.is_creative(&*host) != Some(true)
            && let Some(stack) = item(&*host)
        {
            let _ = level.pop_resource(host, e.pos, stack);
        }
        None
    }

    fn sound_type(&self, _: &dyn LoopContext, e: &mut SoundTypeEvent<'_>) {
        // Игра понижает тон поставленного и сломанного блока, картины звучат своим.
        (e.sound.volume, e.sound.pitch) = (1.0, 1.25);
        e.sound.place = "minecraft:entity.painting.place".into();
        e.sound.break_sound = "minecraft:entity.painting.break".into();
    }
}

#[horizon_part]
impl BlockEntityPart for Part {
    fn block_entity_ticks(&self, _: &dyn Host, e: &mut BlockEntityTicksEvent<'_>) {
        e.ticks = true;
    }

    /// Лист висит, пока цел и пока за каждой клеткой есть опора.
    fn block_entity_tick(&self, host: &mut dyn ServerHost, e: &mut BlockEntityTickEvent<'_>) {
        *e.reply = BlockEntityTickReply::Unchanged;
        let dim = host.dimension().to_owned();
        let Some(level) = host.level(&dim) else { return };
        let Some(sheet) = sheet_at(&*host, level, e.pos) else { return };
        let whole = sheet.all(e.pos).iter().all(|(q, s)| text_at(&*host, level, *q).is_none_or(|t| Sheet::read(&State::new(&t)) == Some(*s)));
        if whole && held(&*host, level, e.pos, sheet.facing) {
            return;
        }
        clear(host, level, sheet, e.pos);
        let _ = level.destroy_block(host, e.pos, true, None, false);
        if sheet.size > 1
            && let Some(stack) = item(&*host)
        {
            let _ = level.pop_resource(host, e.pos, stack);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mod_api::serde_json::{Value, from_str};

    const SIDES: [Direction; 6] = [Direction::Down, Direction::Up, Direction::North, Direction::South, Direction::West, Direction::East];
    const TURNS: [Direction; 4] = [Direction::North, Direction::South, Direction::West, Direction::East];

    #[test]
    fn state_names_every_cell() {
        for facing in SIDES {
            for turn in TURNS {
                for size in 1..=3 {
                    let s = Sheet { facing, turn, size, right: 0, up: 0 };
                    let all = s.all([5, 6, 7]);
                    assert_eq!(all[0], ([5, 6, 7], s));
                    assert_eq!(all.len() as i32, size * size);
                    for (q, one) in &all {
                        assert_eq!(Sheet::read(&State::new(&one.state())), Some(*one));
                        assert_eq!(one.corner(*q), [5, 6, 7]);
                        assert_eq!(one.all(*q), all);
                        // Лист плоский: ни одна клетка не выходит из своей стены.
                        let n = crate::link_receivers::normal(facing);
                        assert_eq!((0..3).map(|i| (q[i] - [5, 6, 7][i]) * n[i]).sum::<i32>(), 0);
                    }
                }
            }
        }
        assert_eq!(Sheet::read(&State::new("minecraft:stone")), None);
    }

    #[test]
    fn right_and_up_as_the_reader_sees() {
        let at = |facing, turn| Sheet { facing, turn, size: 1, right: 0, up: 0 }.axes();
        // Стена смотрит на юг, читатель стоит к югу лицом на север: право — восток.
        assert_eq!(at(Direction::South, Direction::North), [Direction::East, Direction::Up]);
        assert_eq!(at(Direction::Up, Direction::North), [Direction::East, Direction::North]);
        assert_eq!(at(Direction::Down, Direction::North), [Direction::East, Direction::South]);
    }

    #[test]
    fn sheet_takes_the_room_it_has() {
        let find = |free: &dyn Fn(Pos) -> bool| largest(Direction::South, Direction::North, [0; 3], free);
        let at = |s: Sheet| (s.size, s.right, s.up);
        assert_eq!(find(&|_| true).map(at), Some((3, 1, 1)));
        // Ниже нуля занято: три не встают, два растут вверх и вправо.
        assert_eq!(find(&|p| p[1] >= 0).map(at), Some((2, 0, 0)));
        assert_eq!(find(&|p| p == [0; 3]).map(at), Some((1, 0, 0)));
        assert_eq!(find(&|_| false), None);
    }

    #[test]
    fn cells_hold_each_other() {
        let s = Sheet { facing: Direction::South, turn: Direction::North, size: 2, right: 0, up: 0 };
        let tied: Vec<_> = SIDES.into_iter().filter(|d| s.tied(*d)).collect();
        assert_eq!(tied, [Direction::Up, Direction::North, Direction::East]);
        assert!(!Sheet { size: 1, ..s }.tied(Direction::East));
        for (_, one) in s.all([0; 3]) {
            assert_eq!(SIDES.into_iter().filter(|d| one.tied(*d)).count(), 3);
        }
    }

    #[test]
    fn config_survives_saving() {
        let sheet = Sheet { facing: Direction::West, turn: Direction::North, size: 3, right: 0, up: 0 };
        let start = read(&Compound::default(), &sheet);
        assert_eq!((start.yaw, start.pitch, start.groups), (-90.0, 0.0, 0b111_1011));
        assert!(!start.shows(Group::Drag) && start.shows(Group::Gravity));
        let c = Config { groups: 5, center: true, merge: true, yaw: 270.0, pitch: -90.0, note: true, scope: vec![-1, 2, 3, 4, 5, 6], note_yaw: 90.0, note_pitch: 90.0 };
        assert_eq!(read(&write(&c), &sheet), c);
        let odd = Config { yaw: f32::NAN, pitch: 400.0, scope: vec![9; 2], ..c }.sane();
        assert_eq!((odd.yaw, odd.pitch, odd.scope), (0.0, 90.0, vec![9, 9, 0, 0, 0, 0]));
    }

    #[test]
    fn data_survives_packing() {
        let all = [Force { group: Group::Drag, at: [1.0, 2.0, 3.0], force: [4.0, 5.0, 6.0] }, Force { group: Group::Magnetic, at: [0.5; 3], force: [-1.0; 3] }];
        let d = Data::pack("Чайка".into(), 12.5, [1.0; 3], &all);
        assert_eq!(d.forces(), all);
        assert_eq!(Data { groups: vec![99], ..d }.forces(), []);
    }

    #[test]
    fn data_files_know_every_state() {
        let block: Value = from_str(include_str!("../data/physblock_aeronautics/horizon/block/contraption_diagram.json")).unwrap();
        let parts: Vec<&str> = block["state_properties"]["part"]["values"].as_array().unwrap().iter().filter_map(Value::as_str).collect();
        assert_eq!(parts.len(), 14);
        let looks: Value = from_str(include_str!("../assets/physblock_aeronautics/blockstates/contraption_diagram.json")).unwrap();
        for facing in SIDES {
            for turn in TURNS {
                for size in 1..=3 {
                    for (_, s) in (Sheet { facing, turn, size, right: 0, up: 0 }).all([0; 3]) {
                        let text = s.state();
                        let state = State::new(&text);
                        let part = state.get("part").unwrap();
                        assert!(parts.contains(&part));
                        let flat = matches!(facing, Direction::Up | Direction::Down);
                        let key = format!("facing={},part={part}{}", name(facing), if flat { format!(",turn={}", name(turn)) } else { String::new() });
                        assert!(looks["variants"][&key]["model"].is_string(), "{key}");
                    }
                }
            }
        }
    }
}
