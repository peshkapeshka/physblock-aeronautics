//! Окно схемы конструкции: рисунок постройки, стрелки сил, выдвижной листок с видами сил и заметка с
//! увеличением — как `DiagramScreen`, `DiagramStickyNote`, `DiagramForceGroupToggle` и `DiagramButton`
//! Create Simulated (MIT), `THIRD_PARTY_NOTICES.md`.

use crate::anchor::V;
use crate::diagram_crew as crew;
use crate::diagram::{Ask, Config, Data, News, TO_SERVER};
use crate::diagram_view::{self as view, Arrow, Bundle, Cell, Doodle, Doodles, Face, Ink, Quad, Texture, View};
use crate::forces::{self, Group};
use crate::link_receivers::normal;
use mod_api::client::hud_layout::{Blend, PoseOp};
use mod_api::{BlockState, ClientHost, Direction, DrawContext, GuiDraw, Identifier, LightLayer, PackType, SoundPlay, SpriteRef};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::{Mutex, MutexGuard};

const MOD: &str = "physblock_aeronautics";
const SHEET: &str = "simulated:gui/diagram";
const PICTURES: [&str; 2] = ["physblock_aeronautics:diagram/main", "physblock_aeronautics:diagram/note"];
const SIZES: [[usize; 2]; 2] = [[256, 192], [88, 88]];
const W: f32 = 256.0;
const H: f32 = 192.0;
/// Листок с силами: спрятан и выдвинут.
const PAPER: [f32; 2] = [10.0, 99.0];
/// Заметка: спрятана и выдвинута.
const NOTE: [f32; 2] = [9.0, 104.0];
const SLIDE: f32 = 0.4;
/// Через столько тиков окно снова спрашивает силы.
const ASK: u32 = 10;
/// Короче этого рамка увеличения — просто щелчок.
const LEAST: f64 = 3.0;
const LABEL: u32 = 0xFFC2_937D;
const WHITE: u32 = 0xFFFF_FFFF;
const OUTLINE: u32 = 0xFFF9_F2DE;
const FADED: u32 = 0xAAAA_AAAA;

type Pos = [i32; 3];
/// Кусок строки и его цвет.
type Piece = (String, u32);

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

// ───────────────────────── окно ─────────────────────────

#[derive(Clone, Copy, Debug, PartialEq)]
enum Button {
    Paper,
    Merge,
    Center,
    Mass,
    Up,
    Down,
    Left,
    Right,
    Group(Group),
}

impl Button {
    /// Где кнопка на листе и её картинка.
    fn place(self, merged: bool) -> ([f32; 4], [f32; 2]) {
        let at = |x: f32, y: f32, w: f32, h: f32| [x, y, w, h];
        match self {
            Button::Paper => (at(9.0, 9.0, 16.0, 16.0), [0.0, 48.0]),
            Button::Merge => (at(9.0, 29.0, 16.0, 16.0), [if merged { 48.0 } else { 32.0 }, 32.0]),
            Button::Center => (at(9.0, 49.0, 16.0, 16.0), [32.0, 48.0]),
            Button::Mass => (at(9.0, 69.0, 16.0, 16.0), [16.0, 48.0]),
            Button::Up => (at(236.0, 8.0, 7.0, 7.0), [224.0, 48.0]),
            Button::Down => (at(236.0, 22.0, 7.0, 7.0), [208.0, 48.0]),
            Button::Left => (at(228.0, 12.0, 8.0, 13.0), [192.0, 48.0]),
            Button::Right => (at(243.0, 12.0, 8.0, 13.0), [240.0, 48.0]),
            Button::Group(g) => (at(-105.0, 11.0 * (g as u8 as f32 + 1.0) - 1.0, 90.0, 10.0), [240.0, 0.0]),
        }
    }
}

const TOOLS: [Button; 8] = [Button::Paper, Button::Center, Button::Mass, Button::Merge, Button::Up, Button::Down, Button::Left, Button::Right];

struct Window {
    pos: Pos,
    config: Config,
    data: Option<Data>,
    /// Рамка клеток постройки.
    bounds: Option<(Pos, Pos)>,
    /// Левый верхний угол листа на экране.
    corner: [f32; 2],
    open: bool,
    /// Прошлое и нынешнее положение: листок, закладки, заметка.
    paper: [f32; 2],
    tab: [f32; 2],
    note: [f32; 2],
    /// Где нажали, чтобы обвести место.
    press: Option<[f64; 2]>,
    doodles: Vec<Doodle>,
    dirty: bool,
    wait: u32,
    scan: u32,
    beat: bool,
    close: bool,
}

static WINDOW: Mutex<Option<Window>> = Mutex::new(None);
static NEWS: Mutex<Vec<News>> = Mutex::new(Vec::new());

pub fn hear(news: News) {
    lock(&NEWS).push(news);
}

fn lerp(t: f32, [a, b]: [f32; 2]) -> f32 {
    a + (b - a) * t
}

fn within(m: [f64; 2], [x, y, w, h]: [f32; 4]) -> bool {
    let at = |v: f64, from: f32, long: f32| v > f64::from(from) && v < f64::from(from + long);
    at(m[0], x, w) && at(m[1], y, h)
}

fn over(m: [f32; 2], [x, y, w, h]: [f32; 4]) -> bool {
    (x..x + w).contains(&m[0]) && (y..y + h).contains(&m[1])
}

/// Квадрат с серединой в `from` до мыши.
fn square(from: [f64; 2], to: [f64; 2]) -> [[f64; 2]; 2] {
    let half = (to[0] - from[0]).abs().max((to[1] - from[1]).abs());
    [from.map(|v| v - half), from.map(|v| v + half)]
}

/// Что вышло из щелчка: звуки, которые надо сыграть.
type Sounds = Vec<&'static str>;

const TAP: &str = "simulated:gui.contraption_diagram.tap";
const DRAWN: &str = "minecraft:entity.villager.work_cartographer";
const PAGE: &str = "minecraft:item.book.page_turn";

impl Window {
    fn new(pos: Pos, config: Config) -> Window {
        let note = NOTE[usize::from(config.note)];
        Window {
            pos,
            config,
            data: None,
            bounds: None,
            corner: [0.0; 2],
            open: false,
            paper: [PAPER[0]; 2],
            tab: [0.0; 2],
            note: [note; 2],
            press: None,
            doodles: Vec::new(),
            dirty: false,
            wait: ASK,
            scan: 0,
            beat: false,
            close: false,
        }
    }

    fn seen(&self, b: Button) -> bool {
        match b {
            Button::Up => self.config.pitch > -45.0,
            Button::Down => self.config.pitch < 45.0,
            Button::Group(_) => self.open,
            _ => true,
        }
    }

    fn rect(&self, b: Button) -> [f32; 4] {
        let ([x, y, w, h], _) = b.place(false);
        [self.corner[0] + x, self.corner[1] + y, w, h]
    }

    fn at(&self, m: [f32; 2]) -> Option<Button> {
        TOOLS.into_iter().chain(Group::ALL.map(Button::Group)).find(|b| self.seen(*b) && over(m, self.rect(*b)))
    }

    /// Где рисунок листа и рисунок заметки.
    fn sheet(&self) -> [f32; 4] {
        [self.corner[0], self.corner[1], W, H]
    }

    fn slip(&self, note: f32) -> [f32; 4] {
        [self.corner[0] + 153.0 + note, self.corner[1] + 12.0, 88.0, 88.0]
    }

    fn in_note(&self, m: [f64; 2]) -> bool {
        self.config.note && within(m, self.slip(self.note[1]))
    }

    fn main_view(&self) -> Option<View> {
        let (min, max) = self.bounds?;
        Some(view::whole(self.config.yaw.round() as i32, self.config.pitch.round() as i32, min, max))
    }

    fn note_view(&self) -> Option<View> {
        let ((min, max), true) = (self.bounds?, self.config.note) else { return None };
        let c = &self.config;
        let mut scope = [0; 6];
        for (i, (to, from)) in scope.iter_mut().zip(&c.scope).enumerate() {
            *to = from + self.pos[i % 3];
        }
        Some(view::closer(c.note_yaw.round() as i32, c.note_pitch.round() as i32, scope, min, max))
    }

    fn turn(&mut self, yaw: f32, pitch: f32) {
        let yaw = if self.config.pitch > 45.0 { -yaw } else { yaw };
        self.config.yaw = (self.config.yaw + yaw * 90.0).rem_euclid(360.0);
        self.config.pitch = (self.config.pitch + pitch * 90.0).clamp(-90.0, 90.0);
        self.dirty = true;
    }

    fn click(&mut self, b: Button) -> Sounds {
        match b {
            Button::Paper => {
                self.open = !self.open;
                return vec![TAP, PAGE];
            }
            Button::Mass => return Vec::new(),
            Button::Merge => self.config.merge = !self.config.merge,
            Button::Center => self.config.center = !self.config.center,
            Button::Group(g) => {
                self.config.groups ^= 1 << g as u8;
                self.dirty = true;
                return vec![if self.config.shows(g) { "simulated:gui.contraption_diagram.check" } else { "simulated:gui.contraption_diagram.erase" }];
            }
            Button::Up | Button::Down | Button::Left | Button::Right => {
                match b {
                    Button::Up => self.turn(0.0, -1.0),
                    Button::Down => self.turn(0.0, 1.0),
                    Button::Left => self.turn(1.0, 0.0),
                    _ => self.turn(-1.0, 0.0),
                }
                return vec![TAP, DRAWN];
            }
        }
        self.dirty = true;
        vec![TAP]
    }

    fn pressed(&mut self, m: [f32; 2]) -> Sounds {
        let (button, exact) = (self.at(m), m.map(f64::from));
        let held = button.is_some_and(|b| b != Button::Mass) || self.on_note(m);
        self.press = (self.in_note(exact) || !held && within(exact, self.sheet())).then_some(exact);
        button.map(|b| self.click(b)).unwrap_or_default()
    }

    /// Мышь над самой бумажкой заметки, включая поля.
    fn on_note(&self, m: [f32; 2]) -> bool {
        self.config.note && over(m, [self.corner[0] + 145.0 + self.note[1], self.corner[1] + 5.0, 112.0, 112.0])
    }

    /// Обвели место: на листе — новая заметка, на заметке — ещё ближе.
    fn released(&mut self, m: [f32; 2]) -> Sounds {
        let Some(from) = self.press.take() else { return Vec::new() };
        let to = m.map(f64::from);
        let [lo, hi] = square(from, to);
        if (hi[0] - from[0]).hypot(hi[1] - from[1]) < LEAST {
            return Vec::new();
        }
        let inner = self.in_note(from);
        let area = if inner { self.slip(self.note[1]) } else { self.sheet() };
        let taken = !inner && (self.at(m).is_some_and(|b| b != Button::Mass) || self.on_note(m));
        if taken || !within(lo, area) || !within(hi, area) {
            return Vec::new();
        }
        let Some(view) = (if inner { self.note_view() } else { self.main_view() }) else { return Vec::new() };
        let size = [f64::from(area[2]), f64::from(area[3])];
        let plot = |p: [f64; 2]| view.to_plot([p[0] - f64::from(area[0]), p[1] - f64::from(area[1])], size);
        self.config.scope = view::scope(plot(lo), plot(hi)).into_iter().enumerate().map(|(i, v)| v - self.pos[i % 3]).collect();
        self.dirty = true;
        if inner {
            return vec![DRAWN];
        }
        (self.config.note_yaw, self.config.note_pitch) = (self.config.yaw, self.config.pitch);
        if std::mem::replace(&mut self.config.note, true) { vec![DRAWN] } else { vec![PAGE, DRAWN] }
    }

    fn slide(&mut self) {
        let step = |v: &mut [f32; 2], to: f32, speed: f32| *v = [v[1], v[1] + (to - v[1]) * speed];
        step(&mut self.paper, PAPER[usize::from(self.open)], SLIDE);
        step(&mut self.tab, f32::from(self.open), if self.open { SLIDE } else { 0.1 });
        step(&mut self.note, NOTE[usize::from(self.config.note)], SLIDE);
    }

    /// Показанные силы, слитые или как есть, и самая большая из них.
    fn arrows(&self) -> (Vec<(Group, Bundle)>, f64) {
        let Some(data) = &self.data else { return Default::default() };
        let all = data.forces();
        let mut out = Vec::new();
        for g in Group::ALL.into_iter().filter(|g| self.config.shows(*g)) {
            let mine: Vec<(V, V)> = all.iter().filter(|f| f.group == g).map(|f| (f.at, f.force)).collect();
            if self.config.merge {
                out.extend(view::bundles(&mine).into_iter().map(|b| (g, b)));
            } else {
                out.extend(mine.into_iter().map(|(at, force)| (g, Bundle { at, force, count: 1 })));
            }
        }
        let most = out.iter().map(|(_, b)| crate::anchor::length(b.force)).fold(0.0, f64::max);
        (out, most)
    }

    fn center(&self) -> Option<V> {
        match self.data.as_ref()?.center[..] {
            [x, y, z] => Some([x, y, z]),
            _ => None,
        }
    }
}

// ───────────────────────── картинка ─────────────────────────

/// Всё, что нужно рисунку и что дорого спрашивать заново.
#[derive(Default)]
struct Art {
    version: u64,
    textures: HashMap<(u32, u32), Rc<Texture>>,
    looks: HashMap<(String, Direction, u32), Rc<Vec<Face>>>,
    inks: Option<[Ink; 2]>,
    sets: Option<Vec<Doodles>>,
    blocks: Vec<(Pos, String)>,
    /// Что нарисовано: вид, клетки со светом и сама постройка без чернил.
    drawn: [Option<(View, Vec<(Pos, u8)>, view::Frame)>; 2],
    /// Кто на постройке: свет у ног и грани; `moved` — с прошлого кадра они изменились.
    crew: Vec<(u8, Vec<Quad>)>,
    moved: bool,
    changed: bool,
}

thread_local! {
    static ART: RefCell<Art> = RefCell::default();
}

/// Палитра `row` и цвета линий: 0 — лист, 1 — заметка.
fn mix(palette: &[[u8; 3]], dither: &(Vec<f32>, usize), row: usize) -> Ink {
    let (line, shadow, fade) = [([0x2E, 0x30, 0x32], [0x69, 0x69, 0x65], 1.0), ([0x6E, 0x68, 0x4D], [0x59, 0x54, 0x3E], 1.15)][row];
    Ink { palette: palette.to_vec(), dither: dither.0.clone(), edge: dither.1, line, shadow, fade }
}

/// Палитра на случай, когда картинок игры под рукой нет: от тёмных чернил к бумаге.
fn plain(row: usize) -> Vec<[u8; 3]> {
    let [from, to] = [[[70, 72, 76], [226, 219, 200]], [[104, 98, 72], [214, 200, 140]]][row];
    (0..8).map(|i| [0, 1, 2].map(|c| (from[c] + (to[c] - from[c]) * i / 7) as u8)).collect()
}

fn picture(host: &dyn ClientHost, path: &str) -> Option<view::Image> {
    let id = Identifier::parse(path).ok()?;
    view::png(&host.resource(PackType::ClientResources, &id)?)
}

fn inks(host: &dyn ClientHost) -> [Ink; 2] {
    let palette = picture(host, "simulated:textures/effects/diagram_palette.png").filter(|p| p.h >= 2 && p.w > 0);
    let dither = picture(host, "simulated:textures/effects/dither.png")
        .filter(|d| d.w == d.h && d.w > 0)
        .map(|d| (d.rgba.chunks_exact(4).map(|c| f32::from(c[0]) / 255.0).collect::<Vec<_>>(), d.w))
        .unwrap_or_else(view::bayer);
    [0, 1].map(|row| {
        let colors = palette.as_ref().map_or_else(
            || plain(row),
            |p| {
                let y = row * p.h / 2;
                p.rgba[y * p.w * 4..(y + 1) * p.w * 4].chunks_exact(4).map(|c| [c[0], c[1], c[2]]).collect()
            },
        );
        mix(&colors, &dither, row)
    })
}

/// Имя картинки, каким его берёт рисование в окне.
fn sheet_name(path: &str) -> String {
    path.replacen(":textures/", ":", 1).trim_end_matches(".png").to_owned()
}

/// Набор каракулей из файла Simulated.
fn doodles(json: &[u8]) -> Option<Doodles> {
    let v: mod_api::serde_json::Value = mod_api::serde_json::from_slice(json).ok()?;
    let number = |v: &mod_api::serde_json::Value| v.as_i64().map(|v| v as i32);
    let slices = v["slices"].as_array()?.iter().filter_map(|s| Some([number(&s[0])?, number(&s[1])?, number(&s[2])?, number(&s[3])?])).collect();
    Some(Doodles { texture: sheet_name(v["texture"].as_str()?), size: [number(&v["width"])?, number(&v["height"])?], slices, weight: v["weight"].as_f64().unwrap_or(100.0) as f32 })
}

fn sets(host: &dyn ClientHost) -> Vec<Doodles> {
    ["doodles", "easter_eggs", "equations"]
        .into_iter()
        .filter_map(|n| doodles(&host.resource(PackType::ClientResources, &Identifier::parse(&format!("simulated:simulated/greebles/{n}.json")).ok()?)?))
        .collect()
}

fn index(side: Direction) -> usize {
    Direction::ALL.iter().position(|d| *d == side).unwrap_or(0)
}

/// Прямоугольник и глубина коробки на стороне `side`.
fn boxed(side: Direction, b: [f64; 6]) -> ([f32; 4], f32) {
    let (i, j) = match side {
        Direction::Down | Direction::Up => (0, 2),
        Direction::North | Direction::South => (0, 1),
        Direction::West | Direction::East => (2, 1),
    };
    let n = normal(side);
    let axis = n.iter().position(|v| *v != 0).unwrap_or(1);
    let inset = if n[axis] > 0 { 1.0 - b[axis + 3] } else { b[axis] };
    ([b[i] as f32, b[j] as f32, b[i + 3] as f32, b[j + 3] as f32], inset as f32)
}

impl Art {
    /// Узнать всё новое о блоках: какие грани у них на стороне `side` и что на гранях.
    fn learn(&mut self, host: &dyn ClientHost, side: Direction) -> Vec<Rc<Vec<Face>>> {
        let version = host.block_sprites_version();
        if self.version != version {
            self.version = version;
            self.textures.clear();
            self.looks.clear();
        }
        struct Look {
            state: Option<BlockState>,
            sprites: Option<mod_api::BlockSprites>,
        }
        let mut kinds: HashMap<&str, usize> = HashMap::new();
        let mut states = Vec::new();
        for (_, s) in &self.blocks {
            kinds.entry(s).or_insert_with(|| {
                states.push(host.block_state_id(s));
                states.len() - 1
            });
        }
        let known: Vec<BlockState> = states.iter().flatten().copied().collect();
        let mut found = host.block_sprites(&known).into_iter();
        let looks: Vec<Look> = states.into_iter().map(|state| Look { state, sprites: state.and_then(|_| found.next().flatten()) }).collect();
        let faces = |l: &Look| l.sprites.as_ref().map(|s| s.sides[index(side)].clone()).unwrap_or_default();
        let bare = |l: &Look| l.sprites.as_ref().is_some_and(|s| s.sides.iter().all(Vec::is_empty));
        let mut wanted: Vec<SpriteRef> = looks.iter().flat_map(|l| faces(l).into_iter().map(|f| f.sprite).chain(l.sprites.as_ref().filter(|_| bare(l)).and_then(|s| s.particle))).collect();
        wanted.retain(|s| !self.textures.contains_key(&(s.array, s.layer)));
        wanted.sort_by_key(|s| (s.array, s.layer));
        wanted.dedup_by_key(|s| (s.array, s.layer));
        if !wanted.is_empty() {
            let pixels = host.sprite_pixels(&wanted).unwrap_or_default();
            for (s, rgba) in wanted.iter().zip(pixels) {
                let Some(rgba) = rgba else { continue };
                let edge = (rgba.len() / 4).isqrt();
                if edge > 0 {
                    self.textures.insert((s.array, s.layer), Rc::new(Texture { edge, rgba }));
                }
            }
        }
        let empty = Rc::new(Vec::new());
        let mut out = Vec::with_capacity(self.blocks.len());
        for (p, s) in &self.blocks {
            let look = &looks[kinds[s.as_str()]];
            let (Some(state), Some(sprites)) = (look.state, look.sprites.as_ref()) else {
                out.push(empty.clone());
                continue;
            };
            let tint = sprites.sides[index(side)].iter().find(|f| f.tint_index >= 0).and_then(|f| host.block_tint_color(state, f.tint_index, *p)).unwrap_or(0xFF_FFFF) & 0xFF_FFFF;
            let key = (s.clone(), side, tint);
            if let Some(known) = self.looks.get(&key) {
                out.push(known.clone());
                continue;
            }
            let color = [16, 8, 0].map(|k| (tint >> k & 255) as f32 / 255.0);
            let mut all: Vec<Face> = Vec::new();
            for f in faces(look) {
                let Some(texture) = self.textures.get(&(f.sprite.array, f.sprite.layer)) else { continue };
                all.push(Face { rect: f.rect, inset: f.inset, uv: f.uv, texture: texture.clone(), tint: if f.tint_index >= 0 { color } else { [1.0; 3] } });
            }
            // Вал и прочее, что рисует не модель, а движок Create: по форме блока.
            if bare(look)
                && let Some(texture) = sprites.particle.and_then(|s| self.textures.get(&(s.array, s.layer)))
            {
                for b in host.block_collision(*p) {
                    let (rect, inset) = boxed(side, b);
                    all.push(Face { rect, inset, uv: [0.0, 1.0, 1.0, 0.0, 0.0, -1.0], texture: texture.clone(), tint: [1.0; 3] });
                }
            }
            let all = Rc::new(all);
            self.looks.insert(key, all.clone());
            out.push(all);
        }
        out
    }

    /// Нарисовать вид `i` заново, если он или постройка изменились. Пиксели — вместе с новизной.
    fn paint(&mut self, host: &dyn ClientHost, i: usize, view: View) -> Option<Vec<u8>> {
        let level = host.client_session().client_level()?;
        let side = view.side();
        let n = normal(side);
        let light: Vec<(Pos, u8)> = self
            .blocks
            .iter()
            .map(|(p, _)| {
                let front = [0, 1, 2].map(|k| p[k] + n[k]);
                (*p, level.brightness(host, LightLayer::Block, front).unwrap_or(0).clamp(0, 15) as u8)
            })
            .collect();
        let same = !self.changed && self.drawn[i].as_ref().is_some_and(|(v, l, _)| *v == view && *l == light);
        if same && !self.moved {
            return None;
        }
        if !same {
            let faces = self.learn(host, side);
            let cells: Vec<Cell> = light.iter().zip(faces).map(|(&(at, light), faces)| Cell { at, light, faces }).collect();
            let [w, h] = SIZES[i];
            self.drawn[i] = Some((view, light, view::draw(&view, w, h, &cells)));
        }
        let mut frame = self.drawn[i].as_ref()?.2.clone();
        for (light, quads) in &self.crew {
            view::figures(&mut frame, &view, quads, *light);
        }
        let inks = self.inks.get_or_insert_with(|| inks(host));
        Some(view::ink(&frame, &inks[i]))
    }

    /// Узнать, кто сейчас на постройке.
    fn meet(&mut self, host: &dyn ClientHost, bounds: (Pos, Pos)) {
        let Some(level) = host.client_session().client_level() else { return };
        let cells: HashSet<Pos> = self.blocks.iter().map(|(p, _)| *p).collect();
        let crew: Vec<_> = crew::aboard_models(host, level, bounds, |p| cells.contains(&p))
            .into_iter()
            .map(|(feet, quads)| {
                let at = [feet[0], feet[1] + 0.5, feet[2]].map(|v| v.floor() as i32);
                (level.brightness(host, LightLayer::Block, at).unwrap_or(0).clamp(0, 15) as u8, quads)
            })
            .collect();
        self.moved = crew != self.crew;
        self.crew = crew;
    }
}

fn show(host: &mut dyn ClientHost, i: usize, rgba: &[u8]) {
    let Ok(id) = Identifier::parse(PICTURES[i]) else { return };
    let [w, h] = SIZES[i].map(|v| v as u32);
    if host.update_dynamic_texture(&id, w, h, rgba).is_err() {
        let _ = host.create_dynamic_texture(&id, w, h, rgba);
    }
}

fn bounds(cells: &[(Pos, String)]) -> Option<(Pos, Pos)> {
    let first = cells.first()?.0;
    Some(cells.iter().fold((first, first), |(lo, hi), (p, _)| ([0, 1, 2].map(|i| lo[i].min(p[i])), [0, 1, 2].map(|i| hi[i].max(p[i])))))
}

fn send(host: &mut dyn ClientHost, pos: Pos, config: Option<Config>) {
    if let Some(token) = TO_SERVER.get() {
        let _ = token.send(host, &Ask { pos: pos.to_vec(), config });
    }
}

fn play(host: &dyn ClientHost, sounds: Sounds) {
    for s in sounds {
        let _ = host.play_local_sound(&SoundPlay::ui(s), 0);
    }
}

pub fn client_tick(host: &mut dyn ClientHost) {
    for news in std::mem::take(&mut *lock(&NEWS)) {
        let [x, y, z] = news.pos[..] else { continue };
        let pos = [x, y, z];
        if let Some(config) = news.open {
            if host.mod_screen_open(MOD) {
                *lock(&WINDOW) = Some(Window::new(pos, config));
                ART.take();
                play(&*host, vec![DRAWN]);
            }
            continue;
        }
        if let Some(w) = lock(&WINDOW).as_mut().filter(|w| w.pos == pos) {
            w.close |= news.data.is_none();
            w.data = news.data.or(w.data.take());
        }
    }
    // Окно — у нас, пока идёт работа: отправка и картинки требуют игру целиком.
    let Some(mut w) = lock(&WINDOW).take() else { return };
    let open = host.mod_screen() == Some(MOD);
    if w.dirty {
        w.dirty = false;
        send(host, w.pos, Some(w.config.clone()));
    }
    if w.close || !open {
        if open {
            host.mod_screen_close(MOD);
        }
        ART.take();
        crew::forget();
        for id in PICTURES.iter().filter_map(|p| Identifier::parse(p).ok()) {
            let _ = host.free_dynamic_texture(&id);
        }
        return;
    }
    w.wait += 1;
    if w.wait > ASK {
        w.wait = 0;
        send(host, w.pos, None);
    }
    w.slide();
    ART.with_borrow_mut(|art| {
        w.scan = w.scan.saturating_sub(1);
        if w.scan == 0
            && let Some(level) = host.client_session().client_level()
        {
            let now = forces::body_cells(&*host, level, w.pos);
            // Большую постройку осматриваем реже.
            w.scan = 10 + now.len() as u32 / 200;
            art.changed = now != art.blocks || art.version != host.block_sprites_version();
            art.blocks = now;
            w.bounds = bounds(&art.blocks);
        }
        // Оригинал перерисовывает схему 12 раз в секунду.
        w.beat = !w.beat;
        if w.beat && let Some(bounds) = w.bounds {
            art.meet(&*host, bounds);
        }
        for (i, view) in [w.main_view(), w.note_view()].into_iter().enumerate() {
            let Some(rgba) = view.and_then(|v| art.paint(&*host, i, v)) else { continue };
            show(host, i, &rgba);
            if i == 0 && art.sets.is_none() {
                let sets = sets(&*host);
                w.doodles = view::scatter(&sets, &rgba, SIZES[0].map(|v| v as i32), || crate::gas_fx::rand() as f32);
                art.sets = Some(sets);
            }
        }
        (art.changed, art.moved) = (false, false);
    });
    *lock(&WINDOW) = Some(w);
}

// ───────────────────────── рисование ─────────────────────────

fn mine(host: &dyn ClientHost) -> bool {
    host.mod_screen() == Some(MOD)
}

fn piece(draw: &mut dyn DrawContext, src: [f32; 4], at: [f32; 2], tint: Option<u32>) {
    draw.sprite(SHEET, src, [at[0], at[1], src[2], src[3]], tint);
}

/// Вставить куски в строку перевода вместо `%s`, `%1$s` и сохранить цвет остального.
fn fill_in(form: &str, args: &[Piece], color: u32) -> Vec<Piece> {
    let (mut out, mut rest, mut next) = (Vec::new(), form, 0);
    let mut plain = String::new();
    while let Some(i) = rest.find('%') {
        plain.push_str(&rest[..i]);
        rest = &rest[i + 1..];
        let digits = rest.find(|c: char| !c.is_ascii_digit()).unwrap_or(rest.len());
        let which = rest[..digits].parse::<usize>().ok().filter(|_| rest[digits..].starts_with("$s"));
        let arg = if let Some(n) = which {
            rest = &rest[digits + 2..];
            n.checked_sub(1)
        } else if let Some(r) = rest.strip_prefix('s') {
            rest = r;
            next += 1;
            Some(next - 1)
        } else {
            plain.push('%');
            rest = rest.strip_prefix('%').unwrap_or(rest);
            continue;
        };
        if !plain.is_empty() {
            out.push((std::mem::take(&mut plain), color));
        }
        out.extend(arg.and_then(|a| args.get(a)).cloned());
    }
    plain.push_str(rest);
    if !plain.is_empty() {
        out.push((plain, color));
    }
    out
}

/// `%,.2f`.
fn grouped(v: f64) -> String {
    let text = format!("{:.2}", v.abs());
    let (whole, part) = text.split_once('.').unwrap_or((&text, "00"));
    let mut out = String::new();
    for (i, c) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    format!("{}{out}.{part}", if v < 0.0 { "-" } else { "" })
}

fn tr(host: &dyn ClientHost, key: &str) -> String {
    host.translate(&format!("simulated.contraption_diagram.{key}")).unwrap_or_default()
}

fn title(host: &dyn ClientHost, g: Group) -> String {
    host.translate(&format!("force_group.physblock_aeronautics.{}", g.name())).unwrap_or_default()
}

/// Подсказка коричневой бумагой (`RemovedGuiUtils.drawHoveringText`).
fn tooltip(draw: &mut dyn DrawContext, lines: &[Vec<Piece>], mouse: [f32; 2]) {
    if lines.is_empty() {
        return;
    }
    let long = |draw: &dyn DrawContext, l: &[Piece]| l.iter().map(|(t, _)| draw.text_width(t)).sum::<f32>();
    let wide = lines.iter().map(|l| long(draw, l)).fold(0.0, f32::max);
    let high = if lines.len() > 1 { 10.0 + 10.0 * (lines.len() - 1) as f32 } else { 8.0 };
    let [sw, sh] = draw.size();
    let [mx, my] = mouse.map(f32::floor);
    let x = if mx + 12.0 + wide + 4.0 > sw { (mx - 16.0 - wide).max(4.0) } else { mx + 12.0 };
    let y = (my - 12.0).min(sh - high - 4.0).max(4.0);
    let (bg, edge) = (0xFF3D_322A, 0xFF5D_483A);
    for r in [[x - 3.0, y - 4.0, wide + 6.0, high + 8.0], [x - 4.0, y - 3.0, 1.0, high + 6.0], [x + wide + 3.0, y - 3.0, 1.0, high + 6.0]] {
        draw.fill(r, bg);
    }
    for r in [[x - 3.0, y - 3.0, wide + 6.0, 1.0], [x - 3.0, y + high + 2.0, wide + 6.0, 1.0], [x - 3.0, y - 2.0, 1.0, high + 4.0], [x + wide + 2.0, y - 2.0, 1.0, high + 4.0]] {
        draw.fill(r, edge);
    }
    for (i, line) in lines.iter().enumerate() {
        let mut at = x;
        for (text, color) in line {
            draw.text(text, [at, y + 10.0 * i as f32], *color, true);
            at += draw.text_width(text);
        }
    }
}

/// Стрелки сил на рисунке с углом `at`; в `tips` — подсказки о тех, на которые навели.
#[allow(clippy::too_many_arguments)]
fn arrows(host: &dyn ClientHost, draw: &mut dyn DrawContext, all: &(Vec<(Group, Bundle)>, f64), view: &View, long: f64, area: [f32; 4], mouse: [f32; 2], tips: &mut Vec<Vec<Piece>>) {
    let at = [area[0].floor(), area[1].floor()];
    let m = [0, 1].map(|i| f64::from(mouse[i].floor() - at[i]));
    let dot = |draw: &mut dyn DrawContext, [x, y]: [i32; 2], by: i32, color: u32| {
        let edge = (2 * by + 1) as f32;
        draw.fill([at[0] + (x - by) as f32, at[1] + (y - by) as f32, edge, edge], color);
    };
    for (g, b) in &all.0 {
        let Some((arrow, hit)) = view::arrow(view, [f64::from(area[2]), f64::from(area[3])], b, all.1, long, m) else { continue };
        let color = 0xFF00_0000 | g.color();
        if hit {
            let much = fill_in(&tr(host, "force_arrow_magnitude"), &[(grouped(crate::anchor::length(b.force)), WHITE)], WHITE);
            let much = (much.into_iter().map(|p| p.0).collect::<String>(), WHITE);
            let name = (title(host, *g), color);
            tips.push(if b.count > 1 {
                fill_in(&tr(host, "merged_force_arrow"), &[(b.count.to_string(), WHITE), name, much], LABEL)
            } else {
                fill_in(&tr(host, "force_arrow"), &[name, much], LABEL)
            });
        }
        match arrow {
            Arrow::Head { at: [x, y], away } => {
                let to = [at[0] + (x - 8) as f32, at[1] + (y - 8) as f32];
                let u = if away { 0.0 } else { 16.0 };
                piece(draw, [u, 16.0, 16.0, 16.0], to, Some(OUTLINE));
                piece(draw, [u, 32.0, 16.0, 16.0], to, Some(color));
            }
            Arrow::Shaft { from, to, wings } => {
                dot(draw, from, 3, OUTLINE);
                if let Some(to) = to {
                    for (by, color) in [(1, OUTLINE), (0, color)] {
                        for (a, b) in [(to, wings[0]), (to, wings[1]), (from, to)] {
                            for p in view::line(a, b) {
                                dot(draw, p, by, color);
                            }
                        }
                    }
                }
                dot(draw, from, 2, color);
            }
        }
    }
}

fn note(host: &dyn ClientHost, draw: &mut dyn DrawContext, w: &Window, all: &(Vec<(Group, Bundle)>, f64), partial: f32, mouse: [f32; 2], tips: &mut Vec<Vec<Piece>>) {
    let [x, y, ..] = w.slip(lerp(partial, w.note));
    piece(draw, [256.0, 128.0, 112.0, 112.0], [x - 8.0, y - 7.0], None);
    let (Some(view), Some(main)) = (w.note_view(), w.main_view()) else { return };
    draw.sprite(PICTURES[1], [0.0, 0.0, 88.0, 88.0], [x, y, 88.0, 88.0], None);
    arrows(host, draw, all, &view, main.radius * 0.5, [x, y, 88.0, 88.0], mouse, tips);
    let Some(center) = w.center().filter(|_| w.config.center) else { return };
    let at = view.to_screen(center, [88.0; 2]);
    let icon = at.map(|v| v - 8.0);
    if icon.iter().all(|v| *v > 0.0 && *v < 88.0) {
        piece(draw, [48.0, 0.0, 16.0, 16.0], [x + icon[0] as f32, y + icon[1] as f32], None);
        return;
    }
    let turn = (at[0] - 44.0).atan2(44.0 - at[1]) as f32;
    let arrow = GuiDraw::Blit { texture: SHEET.into(), blend: Blend::Textured, x: 0, y: 0, w: 16, h: 16, uv: [48.0, 16.0], src: [16, 16], tex: [512, 256], color: WHITE };
    let _ = draw.gui_paint(&[GuiDraw::Push(vec![PoseOp::Translate(x + 44.0, y + 44.0), PoseOp::Rotate(turn), PoseOp::Translate(-8.0, -48.0)]), arrow, GuiDraw::Pop]);
}

/// Строка листка с видом силы.
fn row(host: &dyn ClientHost, draw: &mut dyn DrawContext, w: &Window, g: Group, slide: f32) {
    let [x, y, ..] = w.rect(Button::Group(g));
    let [x, y] = [x + PAPER[1] - slide + 18.0, y + 2.0];
    let on = w.config.shows(g);
    let count = w.data.as_ref().map_or(0, |d| d.groups.iter().filter(|v| **v == g as u8).count());
    let mut texts = vec![(title(host, g), 0.0)];
    if count > 0 {
        let text = count.to_string();
        let at = 95.0 - draw.text_width(&text);
        texts.push((text, at));
    }
    for (i, (text, at)) in texts.iter().enumerate() {
        if on {
            draw.text_scaled(text, [x + (at + 1.0) * 0.75, y + 0.75], 0xFFE2_D9C3, false, 0.75);
            draw.text_scaled(text, [x + at * 0.75, y], 0xFF00_0000 | g.color(), false, 0.75);
            continue;
        }
        draw.text_scaled(text, [x + at * 0.75, y], FADED, false, 0.75);
        if i == 0 {
            let wide = draw.text_width(text);
            draw.fill([x - 0.75, y + 2.625, (wide + 1.0) * 0.75, 0.75], FADED);
        }
    }
}

fn hint(host: &dyn ClientHost, w: &Window, b: Button) -> Option<Vec<Piece>> {
    let pair = |key: &str, value: Piece| Some(vec![(tr(host, key), LABEL), value]);
    match b {
        Button::Paper => Some(vec![(tr(host, "toggle_paper"), WHITE)]),
        Button::Merge => pair("merge_forces", (tr(host, if w.config.merge { "merged" } else { "unmerged" }), WHITE)),
        Button::Center => pair("center_of_mass", (tr(host, if w.config.center { "shown" } else { "hidden" }), WHITE)),
        Button::Mass => {
            let mass = w.data.as_ref().map_or_else(|| "---".to_owned(), |d| grouped(d.mass));
            let text: String = fill_in(&tr(host, "mass"), &[(mass, WHITE)], WHITE).into_iter().map(|p| p.0).collect();
            pair("total_mass", (text, WHITE))
        }
        _ => None,
    }
}

/// Рамка увеличения, пока её тянут.
fn frame(draw: &mut dyn DrawContext, w: &Window, mouse: [f32; 2]) {
    let Some(from) = w.press else { return };
    let [lo, hi] = square(from, mouse.map(|v| f64::from(v.floor())));
    if (hi[0] - from[0]).hypot(hi[1] - from[1]) < LEAST {
        return;
    }
    let inner = w.in_note(from);
    let area = if inner { w.slip(w.note[1]) } else { w.sheet() };
    let good = within(lo, area) && within(hi, area);
    let last = if inner { 0.0 } else { 1.0 };
    let cut = |p: [f64; 2]| [0, 1].map(|i| (p[i] as f32).clamp(area[i], area[i] + area[i + 2] - last).trunc());
    let ([x, y], [to_x, to_y]) = (cut(lo), cut(hi));
    let (fill, line) = if good { (0x40FF_FCFC, 0x90FF_FFFF) } else { (0x40AA_AAAA, 0x90FF_AAAA) };
    draw.fill([x, y, to_x - x, to_y - y], fill);
    draw.fill([x, y, to_x - x + 1.0, 1.0], line);
    draw.fill([x, to_y, to_x - x + 1.0, 1.0], line);
    let high = (to_y - y - 1.0).max(0.0);
    draw.fill([x, y + 1.0, 1.0, high], line);
    draw.fill([to_x, y + 1.0, 1.0, high], line);
}

pub fn render(host: &dyn ClientHost, draw: &mut dyn DrawContext, mouse: [f32; 2], partial: f32) {
    if !mine(host) {
        return;
    }
    let mut window = lock(&WINDOW);
    let Some(w) = &mut *window else { return };
    let size = draw.size();
    w.corner = [(size[0] / 2.0).floor() - W / 2.0, (size[1] / 2.0).floor() - H / 2.0];
    let w = &*w;
    let [x, y] = w.corner;
    let mut tips = Vec::new();
    let all = w.arrows();
    draw.fill([0.0, 0.0, size[0], size[1]], 0x4FFF_FFFF);
    note(host, draw, w, &all, partial, mouse, &mut tips);
    let slide = lerp(partial, w.paper);
    for g in Group::ALL {
        let on = w.config.shows(g);
        let [bx, by, ..] = w.rect(Button::Group(g));
        let hide = (9.0 * (1.0 - lerp(partial, w.tab))).max(if on { 0.0 } else { 3.0 });
        piece(draw, [240.0, 0.0, 11.0, 10.0], [bx - 1.0 + PAPER[1] - slide + hide, by], Some(if on { 0xFF00_0000 | g.color() } else { 0xFFAA_AAAA }));
    }
    piece(draw, [256.0, 0.0, 96.0, 128.0], [x - slide, y], None);
    for g in Group::ALL {
        row(host, draw, w, g, slide);
    }
    piece(draw, [0.0, 64.0, W, H], [x, y], None);
    ART.with_borrow(|art| {
        for d in &w.doodles {
            let Some(set) = art.sets.as_ref().and_then(|s| s.get(d.set)) else { continue };
            let src = d.slice.map(|v| v as f32);
            draw.sprite(&set.texture, src, [x + d.at[0] as f32, y + d.at[1] as f32, src[2], src[3]], None);
        }
    });
    let view = w.main_view();
    if view.is_some() {
        draw.sprite(PICTURES[0], [0.0, 0.0, W, H], [x, y, W, H], None);
    }
    let hot = w.at(mouse);
    for b in TOOLS.into_iter().filter(|b| w.seen(*b)) {
        let ([bx, by, bw, bh], [u, v]) = b.place(w.config.merge);
        let tint = if hot == Some(b) { 0xFF6D_7177 } else { 0xFFB5_B1A8 };
        piece(draw, [u, v, bw, bh], [x + bx - 1.0, y + by - 1.0], Some(tint));
    }
    if let Some(name) = w.data.as_ref().map(|d| &d.name).filter(|n| !n.is_empty()) {
        let wide = draw.text_width(name);
        draw.fill([x + W - wide - 7.0, y + H - 14.0, wide + 3.0, 11.0], 0xFFF7_F0DD);
        draw.text(name, [x + W - wide - 5.0, y + H - 12.0], 0xFF4F_5257, false);
    }
    if let Some(view) = &view {
        arrows(host, draw, &all, view, view.radius * 0.5, w.sheet(), mouse, &mut tips);
        if let Some(center) = w.center().filter(|_| w.config.center) {
            let [cx, cy] = view.to_screen(center, [f64::from(W), f64::from(H)]);
            piece(draw, [48.0, 48.0, 16.0, 16.0], [x + cx as f32 - 8.0, y + cy as f32 - 8.0], None);
        }
    }
    frame(draw, w, mouse);
    if let Some(line) = hot.and_then(|b| hint(host, w, b)) {
        tips = vec![line];
    }
    tooltip(draw, &tips, mouse);
}

pub fn button(host: &dyn ClientHost, mouse: [f32; 2], released: bool) -> bool {
    if !mine(host) {
        return false;
    }
    let sounds = {
        let mut window = lock(&WINDOW);
        let Some(w) = &mut *window else { return false };
        if released { w.released(mouse) } else { w.pressed(mouse) }
    };
    play(host, sounds);
    true
}

pub fn key(host: &dyn ClientHost, key: &str) -> bool {
    if !mine(host) || lock(&WINDOW).is_none() {
        return false;
    }
    let inventory = crate::altitude_sensor::inventory_key(host, key);
    if let Some(w) = &mut *lock(&WINDOW) {
        w.close |= inventory;
    }
    inventory
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::forces::Force;

    fn window() -> Window {
        let config = Config { groups: 0b111_1011, center: false, merge: false, yaw: 0.0, pitch: 0.0, note: false, scope: vec![0; 6], note_yaw: 0.0, note_pitch: 0.0 };
        let mut w = Window::new([10, 5, 10], config);
        w.corner = [100.0, 50.0];
        w.bounds = Some(([10, 5, 10], [19, 9, 12]));
        w
    }

    fn middle(w: &Window, b: Button) -> [f32; 2] {
        let [x, y, ww, h] = w.rect(b);
        [x + ww / 2.0, y + h / 2.0]
    }

    /// Окна мода открыты под одним именем: закрытый датчик высоты не должен забирать щелчки у схемы.
    #[test]
    fn closed_windows_leave_clicks_to_others() {
        for f in [include_str!("altitude_sensor.rs"), include_str!("nameplate.rs"), include_str!("link_receivers.rs"), include_str!("typewriter_ui.rs")] {
            for name in ["pub fn button(", "pub fn key("] {
                let body = f.split(name).nth(1).unwrap().split("\n}").next().unwrap();
                assert!(body.contains("else { return false }"), "{name}");
            }
        }
    }

    #[test]
    fn buttons_answer_where_they_are_drawn() {
        let mut w = window();
        for b in TOOLS {
            assert_eq!(w.at(middle(&w, b)), Some(b));
        }
        let gravity = Button::Group(Group::Gravity);
        assert_eq!(w.at(middle(&w, gravity)), None);
        w.pressed(middle(&w, Button::Paper));
        assert_eq!(w.at(middle(&w, gravity)), Some(gravity));
        assert_eq!(w.pressed(middle(&w, gravity)), ["simulated:gui.contraption_diagram.erase"]);
        assert!(!w.config.shows(Group::Gravity) && w.dirty);
        // Все строки на листке.
        assert!(Group::ALL.iter().all(|g| w.rect(Button::Group(*g))[1] + 10.0 < w.corner[1] + 128.0));
    }

    #[test]
    fn turning_stops_at_the_poles() {
        let mut w = window();
        w.click(Button::Up);
        assert_eq!(w.config.pitch, -90.0);
        assert!(!w.seen(Button::Up) && w.seen(Button::Down));
        w.click(Button::Down);
        w.click(Button::Down);
        assert_eq!(w.config.pitch, 90.0);
        // Снизу стрелки влево и вправо меняются.
        w.click(Button::Left);
        assert_eq!(w.config.yaw, 270.0);
    }

    #[test]
    fn a_square_makes_a_note() {
        let mut w = window();
        let center = [100.0 + 128.0, 50.0 + 96.0];
        w.pressed(center);
        assert!(w.released([center[0] + 1.0, center[1]]).is_empty() && !w.config.note);
        w.pressed(center);
        assert_eq!(w.released([center[0] + 200.0, center[1]]), Sounds::new());
        w.pressed(center);
        assert_eq!(w.released([center[0] + 30.0, center[1] + 4.0]), [PAGE, DRAWN]);
        assert!(w.config.note && w.dirty);
        // Вид с юга: 30 пикселей из 192 на высоту 11 блоков — чуть меньше двух блоков в каждую сторону.
        let s = &w.config.scope;
        assert_eq!((s[0], s[3], s[1], s[4]), (3, 6, 0, 4));
        w.slide();
        for _ in 0..40 {
            w.slide();
        }
        let slip = w.slip(w.note[1]);
        let at = [slip[0] + 44.0, slip[1] + 44.0];
        let before = w.config.scope.clone();
        w.pressed(at);
        assert_eq!(w.released([at[0] + 12.0, at[1]]), [DRAWN]);
        assert!(w.config.scope[3] - w.config.scope[0] < before[3] - before[0]);
        // По кнопке обвести нельзя.
        w.pressed(middle(&w, Button::Merge));
        assert!(w.press.is_none());
    }

    #[test]
    fn arrows_follow_the_settings() {
        let mut w = window();
        let all = [
            Force { group: Group::Gravity, at: [12.0, 7.0, 11.0], force: [0.0, -10.0, 0.0] },
            Force { group: Group::Lift, at: [12.0, 7.0, 11.0], force: [0.0, 4.0, 0.0] },
            Force { group: Group::Lift, at: [12.5, 7.0, 11.0], force: [0.0, 4.0, 0.0] },
            Force { group: Group::Drag, at: [12.0, 7.0, 11.0], force: [99.0, 0.0, 0.0] },
        ];
        w.data = Some(Data { name: String::new(), mass: 1.0, center: vec![12.0, 7.0, 11.0], groups: all.iter().map(|f| f.group as u8).collect(), values: all.iter().flat_map(|f| f.at.into_iter().chain(f.force)).collect() });
        let (some, most) = w.arrows();
        assert_eq!((some.len(), most), (3, 10.0));
        w.config.merge = true;
        let (some, _) = w.arrows();
        assert_eq!(some.iter().map(|(_, b)| b.count).collect::<Vec<_>>(), [1, 2]);
    }

    #[test]
    fn words_keep_their_colours() {
        let args = [("2".to_owned(), 1), ("подъём".to_owned(), 2), ("5 pN".to_owned(), 3)];
        assert_eq!(fill_in("%s %s forces totalling %s", &args, 9), [args[0].clone(), (" ".into(), 9), args[1].clone(), (" forces totalling ".into(), 9), args[2].clone()]);
        assert_eq!(fill_in("%2$s: %1$s, 100%%", &args, 9), [args[1].clone(), (": ".into(), 9), args[0].clone(), (", 100%".into(), 9)]);
        assert_eq!(fill_in("%s", &[], 9), []);
        assert_eq!(fill_in("50% x", &args, 9), [("50% x".into(), 9)]);
    }

    #[test]
    fn numbers_are_grouped() {
        assert_eq!([0.0, 12.345, 1234.5, -9876543.21].map(grouped), ["0.00", "12.35", "1,234.50", "-9,876,543.21"].map(str::to_owned));
    }

    #[test]
    fn doodle_files_are_read() {
        let d = doodles(br#"{"texture": "simulated:textures/gui/a.png", "width": 64, "height": 32, "slices": [[0, 1, 2, 3], [4, 5, 6, 7]], "weight": 0.2}"#).unwrap();
        assert_eq!((d.texture.as_str(), d.size, d.slices.len(), d.weight), ("simulated:gui/a", [64, 32], 2, 0.2));
        assert_eq!(doodles(b"{}"), None);
        assert_eq!(plain(0).len(), 8);
    }

    #[test]
    fn a_shaft_is_drawn_by_its_shape() {
        let shaft = [0.375, 0.375, 0.0, 0.625, 0.625, 1.0];
        assert_eq!(boxed(Direction::Up, shaft), ([0.375, 0.0, 0.625, 1.0], 0.375));
        assert_eq!(boxed(Direction::South, shaft), ([0.375, 0.375, 0.625, 0.625], 0.0));
        assert_eq!(boxed(Direction::West, shaft), ([0.0, 0.375, 1.0, 0.625], 0.375));
    }
}
