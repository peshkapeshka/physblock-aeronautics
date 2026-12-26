//! Творческий посох физики: серверная часть. Правая кнопка по постройке берёт её и тянет за
//! взглядом, левая запирает в воздухе; окно игрока и рисование — `staff_client.rs`.
//!
//! Перенесено из Simulated (MIT): `content/physics_staff/{PhysicsStaffServerHandler,
//! PhysicsStaffItem,PhysicsStaffAction}`, `config/server/physics/SimPhysics`.

use crate::anchor::{self, Anchor, Q, V};
use crate::linked_typewriter::lock;
use mod_api::{Hand, Host, ItemStack, LivingRef, PayloadCodec, PayloadId, PlayerRef, Registrar, ServerHost, ToClient, ToServer};
use physblock::api::bodies::{self, Bodies, TICK};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{LazyLock, Mutex, OnceLock};

type Pos = [i32; 3];

pub const ID: &str = "physblock_aeronautics:creative_physics_staff";
/// `PhysicsStaffItem.RANGE`.
pub const RANGE: f64 = 128.0;

/// `SimPhysics.physicsStaff*`: жёсткость и затухание тяги и поворота.
const LINEAR: [f64; 2] = [2650.0, 125.0];
const ANGULAR: [f64; 2] = [10000.0, 850.0];
/// Раз во сколько тиков списки замков и лучей повторяются для вновь пришедших.
const REPEAT: u32 = 20;
/// С этой координаты по x и z начинаются участки построек: клетка ближе — уже обычный мир.
const PLOTS: i32 = 19_000_000;

/// Что делает посох (`PhysicsStaffAction` и пакет перетаскивания).
pub const DRAG: u8 = 0;
pub const STOP: u8 = 1;
pub const LOCK: u8 = 2;

/// От игрока: точка постройки, цель относительно глаз и нужный поворот.
#[derive(Clone, Debug, PartialEq, PayloadCodec)]
pub struct Message {
    pub action: u8,
    pub at: Vec<f64>,
    pub goal: Vec<f64>,
    pub turn: Vec<f64>,
}

/// Кому виден луч: половины имени игрока и точка постройки.
#[derive(Clone, Debug, PartialEq, PayloadCodec)]
pub struct Ray {
    pub who: Vec<i64>,
    pub at: Vec<f64>,
    /// Разовый луч запирания, а не перетаскивание.
    pub flash: bool,
}

/// Замок постройки: клетка на ней и её центр масс, в координатах участка.
#[derive(Clone, Debug, PartialEq, PayloadCodec)]
pub struct Mark {
    pub cell: Vec<i32>,
    pub center: Vec<f64>,
}

/// Игрокам измерения: что заперто и кто что тянет.
#[derive(Clone, Debug, Default, PartialEq, PayloadCodec)]
pub struct News {
    pub locks: Vec<Mark>,
    pub drags: Vec<Ray>,
}

static TO_SERVER: OnceLock<ToServer<Message>> = OnceLock::new();
static NEWS: OnceLock<ToClient<News>> = OnceLock::new();
static FLASH: OnceLock<ToClient<Ray>> = OnceLock::new();
static INBOX: Mutex<Vec<(PlayerRef, Message)>> = Mutex::new(Vec::new());

#[derive(Clone, Debug)]
struct Held {
    /// Клетка, по которой щёлкнули: по ней узнаётся постройка.
    cell: Pos,
    /// Центр масс в миг запирания: точка участка и место в мире.
    center: V,
    to: V,
    turn: Q,
    anchor: Anchor,
}

#[derive(Clone, Debug)]
struct Drag {
    player: PlayerRef,
    who: u128,
    at: V,
    goal: V,
    turn: Q,
    rest: Six,
}

#[derive(Default)]
struct World {
    locks: Vec<Held>,
    drags: Vec<Drag>,
    changed: bool,
    ticks: u32,
}

/// Замки всех измерений и файл мира, к которому они относятся.
#[derive(Default)]
struct Store {
    file: Option<PathBuf>,
    worlds: HashMap<String, World>,
}

static STORE: LazyLock<Mutex<Store>> = LazyLock::new(Default::default);

pub fn register(r: &mut dyn Registrar) {
    let mut payloads = r.payload_handlers();
    let mut view = payloads.registrar("1");
    let token = view.play_to_server_typed::<Message>(PayloadId(ID.into()), |msg, cx| {
        let player = cx.player().map_err(|e| format!("{e:?}"))?;
        lock(&INBOX).push((player, msg));
        Ok(())
    });
    let _ = TO_SERVER.set(token);
    let token = view.play_to_client_typed::<News>(PayloadId("physblock_aeronautics:staff_news".into()), |msg, _| {
        crate::staff_client::news(msg);
        Ok(())
    });
    let _ = NEWS.set(token);
    let token = view.play_to_client_typed::<Ray>(PayloadId("physblock_aeronautics:staff_beam".into()), |msg, _| {
        crate::staff_client::flash(msg);
        Ok(())
    });
    let _ = FLASH.set(token);
    physblock::api::clicks::no_mining(ID, true);
    bodies::on_tick(tick);
    bodies::on_moved(|dim, cells| {
        let mut s = lock(&STORE);
        if let Some(w) = s.worlds.get_mut(dim)
            && moved(&mut w.locks, cells)
        {
            w.changed = true;
            save(&s);
        }
    });
}

pub fn send(host: &mut dyn mod_api::ClientHost, m: &Message) {
    if let Some(token) = TO_SERVER.get() {
        let _ = token.send(host, m);
    }
}

/// `PhysicsStaffItem.isHolding`: посох в главной или другой руке.
pub fn held(host: &dyn Host, player: PlayerRef) -> Option<(Hand, ItemStack)> {
    [Hand::Main, Hand::Off].into_iter().find_map(|h| LivingRef::new(player.entity()).hand_item(host, h).filter(|s| s.count() > 0 && s.item().id(host) == ID).map(|s| (h, s)))
}

pub fn halves(id: u128) -> Vec<i64> {
    vec![(id >> 64) as i64, id as i64]
}

pub fn whole(halves: &[i64]) -> Option<u128> {
    match halves {
        [a, b] => Some(u128::from(*a as u64) << 64 | u128::from(*b as u64)),
        _ => None,
    }
}

pub fn point(v: &[f64]) -> Option<V> {
    v.try_into().ok().filter(|v: &V| v.iter().all(|c| c.is_finite() && c.abs() < 1.0e8))
}

pub fn cell(at: V) -> Pos {
    at.map(|v| v.floor() as i32)
}

fn rotation(v: &[f64]) -> Option<Q> {
    let q: Q = v.try_into().ok()?;
    let size = q.iter().map(|c| c * c).sum::<f64>().sqrt();
    (size.is_finite() && size > 1.0e-3).then(|| q.map(|c| c / size))
}

// ───────────────────────── физика ─────────────────────────

const AXES: [V; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
/// На сколько шагов делится тик при расчёте пружины.
const STEPS: usize = 16;

/// Сдвиг точки и поворот тела одним столбцом.
type Six = [f64; 6];

/// То, что нужно физике от постройки; у проверок — своё тело.
pub trait Body {
    fn at(&self) -> V;
    fn turn(&self) -> Q;
    fn center(&self) -> V;
    fn speed(&self) -> V;
    fn spin(&self) -> V;
    fn sway(&self, dir: V) -> f64;
    /// Тяжесть, которую физика добавит за тик, и масса.
    fn weight(&self) -> [f64; 2];
    fn push(&mut self, impulse: V);
    fn twist(&mut self, impulse: V);
}

/// Решить `m·x = b` (Гаусс с выбором строки).
fn solve(mut m: [Six; 6], mut b: Six) -> Option<Six> {
    for i in 0..6 {
        let best = (i..6).max_by(|a, c| m[*a][i].abs().total_cmp(&m[*c][i].abs()))?;
        m.swap(i, best);
        b.swap(i, best);
        if !m[i][i].is_finite() || m[i][i].abs() < 1.0e-15 {
            return None;
        }
        for k in i + 1..6 {
            let f = m[k][i] / m[i][i];
            for j in i..6 {
                m[k][j] -= f * m[i][j];
            }
            b[k] -= f * b[i];
        }
    }
    for i in (0..6).rev() {
        let sum: f64 = (i + 1..6).map(|j| m[i][j] * b[j]).sum();
        b[i] = (b[i] - sum) / m[i][i];
    }
    b.iter().all(|v| v.is_finite()).then_some(b)
}

/// Отклик тела: ускорения точки и поворота от единичных силы в этой точке и момента.
fn response(body: &impl Body) -> [Six; 6] {
    let own = AXES.map(|a| body.sway(a));
    let inertia: [V; 3] = std::array::from_fn(|i| {
        std::array::from_fn(|j| match i == j {
            true => own[i],
            false => body.sway(anchor::times(anchor::add(AXES[i], AXES[j], 1.0), std::f64::consts::FRAC_1_SQRT_2)) - (own[i] + own[j]) / 2.0,
        })
    });
    let swing = |m: V| (0..3).fold([0.0; 3], |a, i| anchor::add(a, inertia[i], m[i]));
    let (arm, mass) = (anchor::add(body.at(), body.center(), -1.0), body.weight()[1]);
    let mut out = [[0.0; 6]; 6];
    for k in 0..6 {
        let (force, moment) = if k < 3 { (AXES[k], anchor::cross(arm, AXES[k])) } else { ([0.0; 3], AXES[k - 3]) };
        let spin = swing(moment);
        let speed = anchor::add(anchor::times(force, 1.0 / mass), anchor::cross(spin, arm), 1.0);
        for i in 0..3 {
            out[i][k] = speed[i];
            out[i + 3][k] = spin[i];
        }
    }
    out
}

/// Мотор связи (`PhysicsStaffServerHandler.physicsTick`): точка тянется к `to`, постройка — к
/// повороту `turn`. Оригинал считает пружину мелкими шагами внутри физики, а здесь толчок один на
/// тик, поэтому тик сначала проигрывается мелкими устойчивыми шагами, и толчок даёт ту скорость, с
/// которой за тик пройдётся столько же. `rest` — чем скорость в конце тика отличалась от средней.
pub fn pull(body: &mut impl Body, to: V, turn: Q, rest: &mut Six) {
    const H: f64 = TICK / STEPS as f64;
    let six = |a: V, b: V| -> Six { [a[0], a[1], a[2], b[0], b[1], b[2]] };
    let gravity = body.weight()[0];
    let reply = response(body);
    let off = six(anchor::add(body.at(), to, -1.0), anchor::arc(anchor::product(turn, anchor::inverse(body.turn()))).map(|v| -v));
    let now = six(body.speed(), body.spin());
    let motor: [[f64; 2]; 6] = std::array::from_fn(|i| if i < 3 { LINEAR } else { ANGULAR });
    let fall = six([0.0, -gravity, 0.0], [0.0; 3]);
    let row = |i: usize, v: &Six| -> f64 { (0..6).map(|k| reply[i][k] * v[k]).sum() };
    let matrix: [Six; 6] = std::array::from_fn(|i| std::array::from_fn(|k| f64::from(i == k) + H * reply[i][k] * (motor[k][1] + H * motor[k][0])));
    let (mut x, mut v): (Six, Six) = (off, std::array::from_fn(|i| now[i] + rest[i]));
    for _ in 0..STEPS {
        let pull: Six = std::array::from_fn(|k| motor[k][0] * x[k]);
        let Some(next) = solve(matrix, std::array::from_fn(|i| v[i] + H * (fall[i] - row(i, &pull)))) else { return };
        v = next;
        x = std::array::from_fn(|i| x[i] + H * v[i]);
    }
    let mean: Six = std::array::from_fn(|i| (x[i] - off[i]) / TICK);
    let Some(j) = solve(reply, std::array::from_fn(|i| mean[i] - now[i] - TICK * fall[i])) else { return };
    *rest = std::array::from_fn(|i| v[i] - mean[i]);
    body.push([j[0], j[1], j[2]]);
    body.twist([j[3], j[4], j[5]]);
}

struct Real<'a, 'b> {
    b: &'a mut Bodies<'b>,
    id: u64,
    at: V,
    turn: Q,
}

impl Body for Real<'_, '_> {
    fn at(&self) -> V {
        self.at
    }
    fn turn(&self) -> Q {
        self.turn
    }
    fn speed(&self) -> V {
        self.b.velocity(self.id, self.at)
    }
    fn spin(&self) -> V {
        self.b.angular_velocity(self.id)
    }
    fn center(&self) -> V {
        self.b.center_of_mass(self.id).unwrap_or(self.at)
    }
    fn sway(&self, dir: V) -> f64 {
        self.b.inverse_inertia(self.id, dir)
    }
    fn weight(&self) -> [f64; 2] {
        [self.b.gravity(), self.b.mass(self.id)]
    }
    fn push(&mut self, impulse: V) {
        self.b.push(self.id, impulse, self.at);
    }
    fn twist(&mut self, impulse: V) {
        self.b.twist(self.id, impulse);
    }
}

// ───────────────────────── замки ─────────────────────────

/// Постройки разрезали, слили или разобрали: клетки переехали. Правда, если что-то изменилось.
fn moved(locks: &mut Vec<Held>, cells: &HashMap<Pos, Pos>) -> bool {
    let mut any = false;
    locks.retain_mut(|l| {
        let Some(new) = cells.get(&l.cell) else { return true };
        any = true;
        // Разобранная постройка стала блоками мира, запирать больше нечего.
        if new[0] < PLOTS || new[2] < PLOTS {
            return false;
        }
        l.center = [0, 1, 2].map(|i| l.center[i] + f64::from(new[i] - l.cell[i]));
        l.cell = *new;
        true
    });
    any
}

fn text(worlds: &HashMap<String, World>) -> String {
    let mut out = String::new();
    for (dim, w) in worlds {
        for l in &w.locks {
            let numbers: Vec<String> = l.center.iter().chain(&l.to).chain(&l.turn).map(f64::to_string).collect();
            out.push_str(&format!("{dim} {} {} {} {}\n", l.cell[0], l.cell[1], l.cell[2], numbers.join(" ")));
        }
    }
    out
}

fn parse(text: &str) -> HashMap<String, World> {
    let mut out: HashMap<String, World> = HashMap::new();
    for line in text.lines() {
        let mut words = line.split_whitespace();
        let Some(dim) = words.next() else { continue };
        let numbers: Vec<f64> = words.map_while(|w| w.parse().ok()).collect();
        if numbers.len() != 13 {
            continue;
        }
        let (Some(cell), Some(center), Some(to), Some(turn)) = (point(&numbers[..3]), point(&numbers[3..6]), point(&numbers[6..9]), rotation(&numbers[9..])) else { continue };
        let w = out.entry(dim.to_owned()).or_default();
        w.changed = true;
        w.locks.push(Held { cell: cell.map(|v| v as i32), center, to, turn, anchor: Anchor::default() });
    }
    out
}

fn save(s: &Store) {
    let Some(file) = &s.file else { return };
    let text = text(&s.worlds);
    if text.is_empty() && !file.exists() {
        return;
    }
    if let Some(dir) = file.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let draft = file.with_extension("tmp");
    if std::fs::write(&draft, text).is_ok() {
        let _ = std::fs::rename(&draft, file);
    }
}

/// Открыт другой мир — прочитать его замки.
fn bind(s: &mut Store, dir: Option<PathBuf>) {
    let file = dir.map(|d| d.join("physblock_aeronautics").join("staff_locks.txt"));
    if s.file != file {
        s.worlds = file.as_ref().and_then(|f| std::fs::read_to_string(f).ok()).map(|t| parse(&t)).unwrap_or_default();
        s.file = file;
    }
}

pub fn unload(dim: &str) {
    let mut s = lock(&STORE);
    s.worlds.remove(dim);
    // Следующий тик прочитает файл заново: там всё, что было заперто.
    s.file = None;
}

fn tick(host: &mut dyn ServerHost, b: &mut Bodies<'_>) {
    let dim = b.dimension.to_string();
    let dir = host.world_dir();
    let mut world = {
        let mut s = lock(&STORE);
        bind(&mut s, dir);
        std::mem::take(s.worlds.entry(dim.clone()).or_default())
    };
    let mine: Vec<_> = lock(&INBOX).extract_if(.., |(p, _)| p.level(&*host).is_none_or(|l| l == b.level)).collect();
    let mut locks_changed = false;
    let mut flashes = Vec::new();
    for (player, m) in mine {
        locks_changed |= receive(&*host, b, &mut world, player, m, &mut flashes);
    }
    let before = (world.locks.len(), world.drags.len());
    drag(&*host, b, &mut world);
    locks_changed |= hold(&*host, b, &mut world);
    locks_changed |= before.0 != world.locks.len();
    world.changed |= locks_changed || before.1 != world.drags.len();
    world.ticks += 1;
    let busy = !world.locks.is_empty() || !world.drags.is_empty();
    let news = (world.changed || busy && world.ticks % REPEAT == 0).then(|| News {
        locks: world.locks.iter().map(|l| Mark { cell: l.cell.to_vec(), center: l.center.to_vec() }).collect(),
        drags: world.drags.iter().map(|d| Ray { who: halves(d.who), at: d.at.to_vec(), flash: false }).collect(),
    });
    world.changed = false;
    {
        let mut s = lock(&STORE);
        s.worlds.insert(dim, world);
        if locks_changed {
            save(&s);
        }
    }
    if let (Some(news), Some(token)) = (news, NEWS.get()) {
        let _ = token.send_in_level(host, b.level, &news);
    }
    if let Some(token) = FLASH.get() {
        for ray in flashes {
            let _ = token.send_in_level(host, b.level, &ray);
        }
    }
}

fn owner(b: &Bodies<'_>, at: Pos) -> Option<u64> {
    b.at(at).or_else(|| b.at_plot(at))
}

/// Правда, если изменились замки.
fn receive(host: &dyn ServerHost, b: &mut Bodies<'_>, w: &mut World, player: PlayerRef, m: Message, flashes: &mut Vec<Ray>) -> bool {
    let who = player.uuid();
    if m.action == STOP {
        let count = w.drags.len();
        w.drags.retain(|d| d.who != who);
        w.changed |= count != w.drags.len();
        return false;
    }
    if held(host, player).is_none() {
        return false;
    }
    let Some(at) = point(&m.at) else { return false };
    let Some(body) = owner(b, cell(at)) else { return false };
    let locked = w.locks.iter().position(|l| owner(b, l.cell) == Some(body));
    if m.action == DRAG {
        let (Some(goal), Some(turn)) = (point(&m.goal).filter(|g| anchor::length(*g) <= RANGE * 1.01), rotation(&m.turn)) else { return false };
        // Перетаскивание снимает замок.
        if let Some(i) = locked {
            w.locks.remove(i);
        }
        let new = Drag { player, who, at, goal, turn, rest: Default::default() };
        match w.drags.iter_mut().find(|d| d.who == who) {
            Some(d) => {
                w.changed |= d.at != at;
                *d = Drag { rest: d.rest, ..new };
            }
            None => {
                w.changed = true;
                w.drags.push(new);
            }
        }
        return locked.is_some();
    }
    if m.action != LOCK {
        return false;
    }
    if let Some(i) = locked {
        w.locks.remove(i);
    } else {
        // Точка на грани округляется и в пустую соседнюю клетку, а замку нужна клетка с блоком: по ней
        // постройку узнают после загрузки мира.
        let Some((_, pin)) = b.nearest(cell(at)) else { return false };
        let (Some(to), Some(turn)) = (b.center_of_mass(body), b.rotation(body)) else { return false };
        let Some(center) = b.to_plot(body, to) else { return false };
        w.locks.push(Held { cell: pin, center, to, turn, anchor: Anchor::default() });
    }
    flashes.push(Ray { who: halves(who), at: at.to_vec(), flash: true });
    true
}

fn drag(host: &dyn ServerHost, b: &mut Bodies<'_>, w: &mut World) {
    w.drags.retain_mut(|d| {
        if host.player(d.who).is_none() || d.player.level(host) != Some(b.level) || held(host, d.player).is_none() {
            return false;
        }
        let Some(eye) = d.player.entity().eye_position(host) else { return false };
        let Some(id) = owner(b, cell(d.at)) else { return false };
        let (Some(at), Some(turn)) = (b.to_world(id, d.at), b.rotation(id)) else { return false };
        pull(&mut Real { b, id, at, turn }, anchor::add(eye, d.goal, 1.0), d.turn, &mut d.rest);
        true
    });
}

/// Правда, если замок перешёл на другую клетку.
fn hold(host: &dyn ServerHost, b: &mut Bodies<'_>, w: &mut World) -> bool {
    let mut moved = false;
    w.locks.retain_mut(|l| match owner(b, l.cell) {
        Some(body) => {
            // Блок под замком сломали — держаться за соседний.
            if b.at(l.cell) != Some(body)
                && let Some((_, near)) = b.nearest(l.cell)
            {
                l.cell = near;
                moved = true;
            }
            l.anchor.hold(b, body, l.center, l.to, l.turn, 1.0);
            true
        }
        // Участок ещё не загружен — ждать; загружен, а блока нет — постройки больше нет.
        None => b.level.block_state(host, l.cell).and_then(|s| host.block_state_string(s)).is_none_or(|s| !s.starts_with("minecraft:air")),
    });
    moved
}

#[cfg(test)]
mod tests {
    use super::*;

    const GRAVITY: f64 = 11.0;

    /// Кирпич `size` массой `mass`, его держат за точку `arm` от центра.
    struct Brick {
        mass: f64,
        ease: V,
        center: V,
        turn: Q,
        arm: V,
        v: V,
        w: V,
    }

    impl Brick {
        fn new(mass: f64, size: V, arm: V) -> Self {
            let [x, y, z] = size.map(|s| s * s);
            let ease = [y + z, x + z, x + y].map(|s| 12.0 / (mass * s));
            Self { mass, ease, center: [0.0; 3], turn: [0.0, 0.0, 0.0, 1.0], arm, v: [0.0; 3], w: [0.0; 3] }
        }
        fn swing(&self, v: V) -> V {
            let own = anchor::turned(anchor::inverse(self.turn), v);
            anchor::turned(self.turn, [0, 1, 2].map(|i| own[i] * self.ease[i]))
        }
        fn reach(&self) -> V {
            anchor::turned(self.turn, self.arm)
        }
        fn step(&mut self) {
            self.v[1] -= GRAVITY * TICK;
            self.drift(TICK);
        }
        fn drift(&mut self, h: f64) {
            self.center = anchor::add(self.center, self.v, h);
            self.turn = anchor::product(anchor::from_arc(anchor::times(self.w, h)), self.turn);
        }
        /// Тик оригинала: та же пружина очень мелкими шагами.
        fn fine(&mut self, to: V, turn: Q) {
            const N: usize = 200;
            let h = TICK / N as f64;
            for _ in 0..N {
                self.v[1] -= GRAVITY * h;
                let (off, speed) = (anchor::add(self.at(), to, -1.0), self.speed());
                let (lean, spin) = (anchor::arc(anchor::product(turn, anchor::inverse(self.turn))), self.w);
                self.push([0, 1, 2].map(|i| -h * (LINEAR[0] * off[i] + LINEAR[1] * speed[i])));
                self.twist([0, 1, 2].map(|i| h * (ANGULAR[0] * lean[i] - ANGULAR[1] * spin[i])));
                self.drift(h);
            }
        }
    }

    impl Body for Brick {
        fn at(&self) -> V {
            anchor::add(self.center, self.reach(), 1.0)
        }
        fn turn(&self) -> Q {
            self.turn
        }
        fn speed(&self) -> V {
            anchor::add(self.v, anchor::cross(self.w, self.reach()), 1.0)
        }
        fn spin(&self) -> V {
            self.w
        }
        fn center(&self) -> V {
            self.center
        }
        fn sway(&self, d: V) -> f64 {
            anchor::dot(d, self.swing(d))
        }
        fn weight(&self) -> [f64; 2] {
            [GRAVITY, self.mass]
        }
        fn push(&mut self, j: V) {
            self.v = anchor::add(self.v, j, 1.0 / self.mass);
            self.w = anchor::add(self.w, self.swing(anchor::cross(self.reach(), j)), 1.0);
        }
        fn twist(&mut self, j: V) {
            self.w = anchor::add(self.w, self.swing(j), 1.0);
        }
    }

    #[test]
    fn one_push_goes_where_small_steps_go() {
        let turn = anchor::from_arc([0.2, 0.7, -0.3]);
        for (mass, size, arm) in [(3.0, [1.0; 3], [0.0; 3]), (30.0, [3.0, 2.0, 9.0], [0.0, 0.0, 4.0]), (120.0, [12.0, 1.0, 12.0], [5.5, 0.0, -5.5]), (400.0, [7.0, 5.0, 11.0], [2.0, 1.0, -4.5])] {
            let mut a = Brick::new(mass, size, arm);
            let mut b = Brick::new(mass, size, arm);
            let (to, mut rest) = (anchor::add(a.at(), [2.0, 1.5, -1.0], 1.0), Six::default());
            let mut worst: f64 = 0.0;
            for _ in 0..80 {
                pull(&mut a, to, turn, &mut rest);
                a.step();
                b.fine(to, turn);
                worst = worst.max(spring_gap(&a, &b));
            }
            assert!(worst < 0.25, "{mass} {size:?}: разошлись на {worst}");
        }
    }

    fn spring_gap(a: &Brick, b: &Brick) -> f64 {
        anchor::length(anchor::add(a.at(), b.at(), -1.0)).max(anchor::length(anchor::add(a.center, b.center, -1.0)))
    }

    #[test]
    fn dragged_bodies_arrive_and_stay_calm() {
        let turn = anchor::from_arc([0.4, 1.2, -0.3]);
        for mass in [0.25, 1.0, 30.0, 400.0] {
            for (size, arm) in [([1.0; 3], [0.0; 3]), ([1.0, 1.0, 9.0], [0.0, 0.0, 4.0]), ([12.0, 1.0, 12.0], [5.5, 0.0, -5.5]), ([3.0, 8.0, 3.0], [1.0, -3.5, 1.0])] {
                let mut brick = Brick::new(mass, size, arm);
                let to = [6.0, 4.0, -5.0];
                let (mut most, mut rest): (f64, Six) = (0.0, Six::default());
                // Тяжёлую плиту за угол качает долго, как и в оригинале.
                for _ in 0..if mass > 100.0 { 5000 } else { 1000 } {
                    pull(&mut brick, to, turn, &mut rest);
                    brick.step();
                    most = most.max(anchor::length(brick.v));
                }
                let sag = mass * GRAVITY / LINEAR[0];
                let left = anchor::add(brick.at(), to, -1.0);
                assert!((left[1] + sag).abs() < sag * 0.02 + 0.01 && left[0].abs() < 0.05 && left[2].abs() < 0.05, "{mass} {size:?}: {left:?}, просадка {sag}");
                assert!(anchor::length(brick.v) < 0.02 + GRAVITY * TICK && anchor::length(brick.w) < 0.05, "{mass} {size:?}: {:?} {:?}", brick.v, brick.w);
                assert!(most < 300.0, "{mass} {size:?}: разогнался до {most}");
            }
        }
    }

    fn sample(cell: Pos) -> Held {
        Held { cell, center: cell.map(|v| f64::from(v) + 0.25), to: [1.5, 80.0, -3.25], turn: [0.0, 1.0, 0.0, 0.0], anchor: Anchor::default() }
    }

    #[test]
    fn locks_survive_the_file() {
        let mut worlds: HashMap<String, World> = HashMap::new();
        worlds.entry("minecraft:the_end".into()).or_default().locks.push(sample([20_000_256, 70, 20_000_256]));
        let back = parse(&text(&worlds));
        let l = &back["minecraft:the_end"].locks[0];
        let o = sample([20_000_256, 70, 20_000_256]);
        assert_eq!((l.cell, l.center, l.to, l.turn), (o.cell, o.center, o.to, o.turn));
        assert!(parse("minecraft:overworld 1 2 3 nan\nобрывок\n\n").values().all(|w| w.locks.is_empty()));
    }

    #[test]
    fn locks_follow_cut_bodies_and_go_with_taken_apart() {
        let (a, b) = ([20_000_256, 70, 20_000_256], [20_000_800, 64, 20_000_800]);
        let mut locks = vec![sample(a), sample(b)];
        assert!(!moved(&mut locks, &HashMap::from([([1, 2, 3], [4, 5, 6])])));
        let new = [20_001_000, 71, 20_001_001];
        assert!(moved(&mut locks, &HashMap::from([(a, new), (b, [10, 64, -8])])));
        assert_eq!(locks.len(), 1);
        assert_eq!((locks[0].cell, locks[0].center), (new, new.map(|v| f64::from(v) + 0.25)));
    }

    #[test]
    fn names_and_numbers_are_checked() {
        for id in [0, 1, u128::MAX, 0x1234_5678_9abc_def0_0fed_cba9_8765_4321] {
            assert_eq!(whole(&halves(id)), Some(id));
        }
        assert_eq!(whole(&[1]), None);
        assert_eq!(point(&[1.0, f64::NAN, 2.0]), None);
        assert_eq!(point(&[1.0, 2.0]), None);
        assert_eq!(rotation(&[0.0; 4]), None);
        assert_eq!(rotation(&[0.0, 0.0, 0.0, 2.0]), Some([0.0, 0.0, 0.0, 1.0]));
        assert_eq!(cell([-0.5, 1.0, 2.9]), [-1, 1, 2]);
    }
}
