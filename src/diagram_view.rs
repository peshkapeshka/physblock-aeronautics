//! Рисунок схемы конструкции: вид тела сбоку, перерисованный палитрой чернил с обводкой, как
//! шейдер `contraption_diagram` Create Simulated (MIT), и сборка стрелок в пучки
//! (`ForceClusterFinder`). Здесь только счёт, игра не нужна.

use crate::anchor::{V, add, dot, length, times};
use crate::forces::Pos;
use mod_api::Direction;
use std::rc::Rc;

// ───────────────────────── png ─────────────────────────

#[derive(Clone, Debug, PartialEq)]
pub struct Image {
    pub w: usize,
    pub h: usize,
    pub rgba: Vec<u8>,
}

struct Bits<'a> {
    data: &'a [u8],
    at: usize,
}

impl Bits<'_> {
    fn bit(&mut self) -> Option<u32> {
        let b = *self.data.get(self.at / 8)? >> (self.at % 8) & 1;
        self.at += 1;
        Some(u32::from(b))
    }
    fn take(&mut self, n: u32) -> Option<u32> {
        (0..n).try_fold(0, |v, i| Some(v | self.bit()? << i))
    }
}

/// Код Хаффмана: сколько слов каждой длины и слова по порядку.
struct Code {
    count: [u16; 16],
    words: Vec<u16>,
}

impl Code {
    fn new(lengths: &[u8]) -> Code {
        let mut count = [0; 16];
        for &l in lengths {
            count[usize::from(l)] += 1;
        }
        count[0] = 0;
        let mut words: Vec<u16> = (0..lengths.len() as u16).filter(|&i| lengths[usize::from(i)] > 0).collect();
        words.sort_by_key(|&i| (lengths[usize::from(i)], i));
        Code { count, words }
    }
    fn read(&self, bits: &mut Bits<'_>) -> Option<u32> {
        let (mut code, mut first, mut index) = (0u32, 0u32, 0u32);
        for n in 1..16 {
            code |= bits.bit()?;
            let count = u32::from(self.count[n]);
            if code < first + count {
                return self.words.get((index + code - first) as usize).map(|&w| u32::from(w));
            }
            index += count;
            first = (first + count) << 1;
            code <<= 1;
        }
        None
    }
}

/// Распаковать zlib, не больше `most` байт.
pub fn inflate(data: &[u8], most: usize) -> Option<Vec<u8>> {
    const LENGTHS: [u16; 29] = [3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131, 163, 195, 227, 258];
    const FARS: [u16; 30] = [1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537, 2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577];
    const ORDER: [usize; 19] = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15];
    let mut bits = Bits { data: data.get(2..)?, at: 0 };
    let mut out = Vec::new();
    loop {
        let last = bits.bit()? == 1;
        let (words, fars) = match bits.take(2)? {
            0 => {
                bits.at = bits.at.next_multiple_of(8);
                let n = bits.take(16)?;
                bits.take(16)?;
                for _ in 0..n {
                    out.push(bits.take(8)? as u8);
                }
                if out.len() > most {
                    return None;
                }
                if last {
                    return Some(out);
                }
                continue;
            }
            1 => {
                let mut l = [8u8; 288];
                l[144..256].fill(9);
                l[256..280].fill(7);
                (Code::new(&l), Code::new(&[5; 30]))
            }
            2 => {
                let (nl, nd, nc) = (bits.take(5)? as usize + 257, bits.take(5)? as usize + 1, bits.take(4)? as usize + 4);
                let mut l = [0u8; 19];
                for &i in &ORDER[..nc] {
                    l[i] = bits.take(3)? as u8;
                }
                let code = Code::new(&l);
                let mut all: Vec<u8> = Vec::new();
                while all.len() < nl + nd {
                    match code.read(&mut bits)? {
                        16 => {
                            let v = *all.last()?;
                            let n = bits.take(2)? as usize + 3;
                            all.extend(std::iter::repeat_n(v, n));
                        }
                        17 => {
                            let n = bits.take(3)? as usize + 3;
                            all.extend(std::iter::repeat_n(0, n));
                        }
                        18 => {
                            let n = bits.take(7)? as usize + 11;
                            all.extend(std::iter::repeat_n(0, n));
                        }
                        v => all.push(v as u8),
                    }
                }
                (Code::new(&all[..nl]), Code::new(&all[nl..nl + nd]))
            }
            _ => return None,
        };
        loop {
            match words.read(&mut bits)? {
                v @ 0..256 => out.push(v as u8),
                256 => break,
                v => {
                    let k = v as usize - 257;
                    let extra = if (8..28).contains(&k) { (k as u32 - 4) / 4 } else { 0 };
                    let n = usize::from(*LENGTHS.get(k)?) + bits.take(extra)? as usize;
                    let k = fars.read(&mut bits)? as usize;
                    let far = usize::from(*FARS.get(k)?) + bits.take(if k > 3 { (k as u32 - 2) / 2 } else { 0 })? as usize;
                    let from = out.len().checked_sub(far)?;
                    for i in from..from + n {
                        out.push(out[i]);
                    }
                }
            }
            if out.len() > most {
                return None;
            }
        }
        if last {
            return Some(out);
        }
    }
}

/// Картинка 8 бит на цвет, без чередования строк; другого у схемы нет.
pub fn png(data: &[u8]) -> Option<Image> {
    let mut rest = data.strip_prefix(b"\x89PNG\r\n\x1a\n")?;
    let (mut size, mut kind, mut packed) = ((0, 0), 0, Vec::new());
    let (mut palette, mut clear) = (Vec::new(), Vec::new());
    while rest.len() >= 12 {
        let n = u32::from_be_bytes(rest[..4].try_into().ok()?) as usize;
        let body = rest.get(8..n.checked_add(8)?)?;
        match &rest[4..8] {
            b"IHDR" => {
                let word = |i: usize| Some(u32::from_be_bytes(body.get(i..i + 4)?.try_into().ok()?) as usize);
                size = (word(0)?, word(4)?);
                kind = *body.get(9)?;
                if *body.get(8)? != 8 || *body.get(12)? != 0 {
                    return None;
                }
            }
            b"PLTE" => palette = body.to_vec(),
            b"tRNS" => clear = body.to_vec(),
            b"IDAT" => packed.extend_from_slice(body),
            b"IEND" => break,
            _ => {}
        }
        rest = rest.get(n + 12..)?;
    }
    let (w, h) = size;
    let step = match kind {
        0 | 3 => 1,
        2 => 3,
        4 => 2,
        6 => 4,
        _ => return None,
    };
    if w == 0 || h == 0 || w > 4096 || h > 4096 {
        return None;
    }
    let raw = inflate(&packed, (w * step + 1) * h)?;
    let line = w * step;
    let mut px = vec![0u8; line * h];
    for y in 0..h {
        let row = raw.get(y * (line + 1)..(y + 1) * (line + 1))?;
        for x in 0..line {
            let left = if x >= step { px[y * line + x - step] } else { 0 };
            let up = if y > 0 { px[(y - 1) * line + x] } else { 0 };
            let corner = if x >= step && y > 0 { px[(y - 1) * line + x - step] } else { 0 };
            let guess = match row[0] {
                0 => 0,
                1 => left,
                2 => up,
                3 => ((u16::from(left) + u16::from(up)) / 2) as u8,
                4 => {
                    let [a, b, c] = [left, up, corner].map(i32::from);
                    let (pa, pb, pc) = ((b - c).abs(), (a - c).abs(), (a + b - 2 * c).abs());
                    if pa <= pb && pa <= pc { left } else if pb <= pc { up } else { corner }
                }
                _ => return None,
            };
            px[y * line + x] = row[x + 1].wrapping_add(guess);
        }
    }
    let rgba = px
        .chunks_exact(step)
        .flat_map(|p| match kind {
            0 => [p[0], p[0], p[0], 255],
            2 => [p[0], p[1], p[2], 255],
            3 => {
                let i = usize::from(p[0]);
                let c = |k: usize| palette.get(i * 3 + k).copied().unwrap_or(0);
                [c(0), c(1), c(2), clear.get(i).copied().unwrap_or(255)]
            }
            4 => [p[0], p[0], p[0], p[1]],
            _ => [p[0], p[1], p[2], p[3]],
        })
        .collect();
    Some(Image { w, h, rgba })
}

// ───────────────────────── камера ─────────────────────────

/// Вид без перспективы. Углы кратны 90°.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct View {
    pub yaw: i32,
    pub pitch: i32,
    /// На что смотрит, в клетках участка.
    pub center: V,
    /// Половина высоты кадра в блоках.
    pub radius: f64,
    /// Как далеко от середины стоит камера; видно вдвое дальше.
    pub distance: f64,
}

const NEAR: f64 = 0.1;

fn quarter(deg: i32) -> (f64, f64) {
    [(0.0, 1.0), (1.0, 0.0), (0.0, -1.0), (-1.0, 0.0)][(deg as f64 / 90.0).round().rem_euclid(4.0) as usize]
}

impl View {
    /// Вправо, вверх и к зрителю.
    pub fn axes(&self) -> [V; 3] {
        let ((sy, cy), (sx, cx)) = (quarter(self.yaw), quarter(self.pitch));
        // rotateY(yaw) · rotateX(pitch)
        [[cy, 0.0, -sy], [sy * sx, cx, cy * sx], [sy * cx, -sx, cy * cx]]
    }

    /// Сторона блоков, обращённая к зрителю.
    pub fn side(&self) -> Direction {
        let back = self.axes()[2];
        Direction::ALL.into_iter().max_by(|a, b| {
            let d = |d: &Direction| dot(crate::link_receivers::normal(*d).map(f64::from), back);
            d(a).total_cmp(&d(b))
        }).unwrap_or(Direction::Up)
    }

    fn camera(&self) -> V {
        add(self.center, self.axes()[2], self.distance)
    }

    /// Точка участка на рисунке `w`×`h`.
    pub fn to_screen(&self, p: V, [w, h]: [f64; 2]) -> [f64; 2] {
        let [right, up, _] = self.axes();
        let d = add(p, self.camera(), -1.0);
        let k = h / (2.0 * self.radius);
        [dot(d, right) * k + w / 2.0, h / 2.0 - dot(d, up) * k]
    }

    /// Точка рисунка на участке, посередине видимой глубины.
    pub fn to_plot(&self, [x, y]: [f64; 2], [w, h]: [f64; 2]) -> V {
        let [right, up, back] = self.axes();
        let k = 2.0 * self.radius / h;
        let p = add(self.camera(), back, -(NEAR + 2.0 * self.distance) / 2.0);
        add(add(p, right, (x - w / 2.0) * k), up, (h / 2.0 - y) * k)
    }
}

/// Вид на всё тело: рамка клеток `min..=max`.
pub fn whole(yaw: i32, pitch: i32, min: Pos, max: Pos) -> View {
    let most = (0..3).map(|i| max[i] - min[i]).max().unwrap_or(0);
    let radius = (f64::from(most + 1) * 0.55).max(2.0);
    View { yaw, pitch, center: [0, 1, 2].map(|i| f64::from(min[i] + max[i] + 1) / 2.0), radius, distance: radius }
}

/// Вид на листок с увеличением: `scope` — рамка клеток, тело целиком — `min..=max`.
pub fn closer(yaw: i32, pitch: i32, scope: [i32; 6], min: Pos, max: Pos) -> View {
    let most = (0..3).map(|i| scope[i + 3] - scope[i]).max().unwrap_or(0);
    let far = (0..3).map(|i| max[i] - min[i]).max().unwrap_or(0);
    View {
        yaw,
        pitch,
        center: [0, 1, 2].map(|i| f64::from(scope[i] + scope[i + 3] + 1) / 2.0),
        radius: (f64::from(most + 1) * 0.55).max(1.0),
        distance: f64::from(far + 1),
    }
}

/// Рамка клеток по двум углам прямоугольника на рисунке.
pub fn scope(a: V, b: V) -> [i32; 6] {
    let lo = [0, 1, 2].map(|i| a[i].min(b[i]) as i32);
    let hi = [0, 1, 2].map(|i| a[i].max(b[i]) as i32);
    [lo[0], lo[1], lo[2], hi[0], hi[1], hi[2]]
}

// ───────────────────────── кадр ─────────────────────────

/// Квадратная текстура.
#[derive(Debug)]
pub struct Texture {
    pub edge: usize,
    pub rgba: Vec<u8>,
}

/// Грань блока на его стороне: где лежит, как глубоко, что на ней.
#[derive(Clone, Debug)]
pub struct Face {
    pub rect: [f32; 4],
    pub inset: f32,
    pub uv: [f32; 6],
    pub texture: Rc<Texture>,
    pub tint: [f32; 3],
}

pub struct Cell {
    pub at: Pos,
    /// Свет перед гранью, 0..15.
    pub light: u8,
    pub faces: Rc<Vec<Face>>,
}

/// Оси стороны, вдоль которых меряются `rect` и `uv`.
fn side_axes(side: Direction) -> (usize, usize) {
    match side {
        Direction::Down | Direction::Up => (0, 2),
        Direction::North | Direction::South => (0, 1),
        Direction::West | Direction::East => (2, 1),
    }
}

/// Насколько яркой схема рисует грань при свете блоков `level`: карта света с её правками.
pub fn glow(level: u8) -> [f32; 3] {
    let f = f32::from(level.min(15)) / 15.0;
    let r = f / (4.0 - 3.0 * f) * 0.6 + 0.15;
    let g = r * ((r * 0.6 + 0.4) * 0.6 + 0.4);
    let b = r * (r * r * 0.6 + 0.4);
    let mut out = [r, g, b];
    for (c, to) in out.iter_mut().zip([0.99, 1.12, 1.0]) {
        *c = (*c + (to - *c) * 0.25).clamp(0.0, 1.0);
        let bright = 1.0 - (1.0 - *c).powi(4);
        *c += (bright - *c) * 0.55;
        *c = (*c + (0.75 - *c) * 0.04).clamp(0.0, 1.0) * 0.65;
    }
    out
}

#[derive(Clone)]
pub struct Frame {
    pub w: usize,
    pub h: usize,
    color: Vec<[f32; 3]>,
    /// 0 у камеры, 1 — пусто.
    depth: Vec<f32>,
}

pub fn draw(view: &View, w: usize, h: usize, cells: &[Cell]) -> Frame {
    let mut out = Frame { w, h, color: vec![[0.0; 3]; w * h], depth: vec![1.0; w * h] };
    let side = view.side();
    let (a, b) = side_axes(side);
    let normal = crate::link_receivers::normal(side).map(f64::from);
    let axis = normal.iter().position(|v| *v != 0.0).unwrap_or(1);
    let shade = match side {
        Direction::Up => 1.0,
        Direction::Down => 0.5,
        Direction::North | Direction::South => 0.8,
        _ => 0.6,
    };
    let size = [w as f64, h as f64];
    let camera = view.camera();
    let origin = view.to_plot([0.0, 0.0], size);
    // Сдвиг точки участка на один пиксель вправо и вниз.
    let dx = add(view.to_plot([1.0, 0.0], size), origin, -1.0);
    let dy = add(view.to_plot([0.0, 1.0], size), origin, -1.0);
    let far = 2.0 * view.distance;
    for cell in cells {
        let glow = glow(cell.light);
        let at = cell.at.map(f64::from);
        for face in cell.faces.iter() {
            let plane = at[axis] + if normal[axis] > 0.0 { 1.0 - f64::from(face.inset) } else { f64::from(face.inset) };
            let away = (camera[axis] - plane) * normal[axis];
            let depth = ((away - NEAR) / (far - NEAR)) as f32;
            if !(0.0..1.0).contains(&depth) {
                continue;
            }
            let corner = |i: usize, j: usize| {
                let mut p = at;
                p[axis] = plane;
                p[a] += f64::from(face.rect[i]);
                p[b] += f64::from(face.rect[j]);
                view.to_screen(p, size)
            };
            let (p, q) = (corner(0, 1), corner(2, 3));
            // Пиксель закрашен, если его середина внутри грани.
            let span = |u: f64, v: f64, most: usize| {
                let edge = |x: f64| (x - 0.5).ceil().clamp(0.0, most as f64) as usize;
                edge(u.min(v))..edge(u.max(v))
            };
            for y in span(p[1], q[1], h) {
                for x in span(p[0], q[0], w) {
                    let i = y * w + x;
                    // Ближняя грань, а из лежащих вровень — нарисованная последней.
                    if depth > out.depth[i] + 1.0e-6 {
                        continue;
                    }
                    let point = add(add(origin, dx, x as f64 + 0.5), dy, y as f64 + 0.5);
                    let (s, t) = ((point[a] - at[a]) as f32, (point[b] - at[b]) as f32);
                    let [u0, v0, su, sv, tu, tv] = face.uv;
                    let edge = face.texture.edge;
                    let texel = |v: f32| ((v * edge as f32).floor().max(0.0) as usize).min(edge - 1);
                    let k = (texel(v0 + s * sv + t * tv) * edge + texel(u0 + s * su + t * tu)) * 4;
                    let Some(c) = face.texture.rgba.get(k..k + 4) else { continue };
                    if c[3] < 26 {
                        continue;
                    }
                    out.depth[i] = depth;
                    out.color[i] = [0, 1, 2].map(|j| f32::from(c[j]) / 255.0 * face.tint[j] * shade * glow[j]);
                }
            }
        }
    }
    out
}

/// Кусок картинки игры.
#[derive(Debug, PartialEq)]
pub struct Picture {
    pub w: usize,
    pub h: usize,
    pub rgba: Vec<u8>,
}

/// Четырёхугольник существа: углы, точки картинки в её пикселях, цвет и нужен ли ему свет.
#[derive(Clone, Debug, PartialEq)]
pub struct Quad {
    pub at: [V; 4],
    pub uv: [[f32; 2]; 4],
    pub picture: Rc<Picture>,
    pub tint: [f32; 3],
    pub lit: bool,
}

/// Два рассеянных источника `Lighting.setupNetherLevel` на грани с нормалью `n`.
fn nether(n: V) -> f32 {
    let long = 1.53_f64.sqrt();
    let l = dot(n, [0.2 / long, 1.0 / long, -0.7 / long]);
    // Второй светит ровно навстречу первому.
    (l.abs() * 0.6 + 0.4).min(1.0) as f32
}

/// Дорисовать существ при свете блоков `light` поверх постройки, с её глубиной.
pub fn figures(out: &mut Frame, view: &View, quads: &[Quad], light: u8) {
    let size = [out.w as f64, out.h as f64];
    let (camera, back) = (view.camera(), view.axes()[2]);
    let far = 2.0 * view.distance;
    // Карта света существ не приглушена, в отличие от блоков.
    let glow = glow(light).map(|v| v / 0.65);
    for q in quads {
        let (a, b) = (add(q.at[1], q.at[0], -1.0), add(q.at[2], q.at[0], -1.0));
        let n = [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
        let long = dot(n, n).sqrt();
        if long < 1.0e-12 {
            continue;
        }
        let shade = if q.lit { nether(n.map(|v| v / long)) } else { 1.0 };
        let p = q.at.map(|p| view.to_screen(p, size));
        let depth = q.at.map(|p| (dot(add(camera, p, -1.0), back) - NEAR) / (far - NEAR));
        for t in [[0, 1, 2], [0, 2, 3]] {
            let [p0, p1, p2] = t.map(|i| p[i]);
            let area = (p1[0] - p0[0]) * (p2[1] - p0[1]) - (p2[0] - p0[0]) * (p1[1] - p0[1]);
            if area.abs() < 1.0e-9 {
                continue;
            }
            let span = |k: usize, most: usize| {
                let (lo, hi) = (p0[k].min(p1[k]).min(p2[k]), p0[k].max(p1[k]).max(p2[k]));
                let edge = |x: f64| (x - 0.5).ceil().clamp(0.0, most as f64) as usize;
                edge(lo)..edge(hi)
            };
            for y in span(1, out.h) {
                for x in span(0, out.w) {
                    let c = [x as f64 + 0.5, y as f64 + 0.5];
                    let side = |a: [f64; 2], b: [f64; 2]| ((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])) / area;
                    let share = [side(p1, p2), side(p2, p0), side(p0, p1)];
                    if share.iter().any(|v| *v < 0.0) {
                        continue;
                    }
                    let mix = |v: [f64; 3]| dot(share, v);
                    let d = mix(t.map(|i| depth[i])) as f32;
                    let i = y * out.w + x;
                    if !(0.0..1.0).contains(&d) || d > out.depth[i] + 1.0e-6 {
                        continue;
                    }
                    let texel = |k: usize, most: usize| (mix(t.map(|i| f64::from(q.uv[i][k]))).floor().max(0.0) as usize).min(most.saturating_sub(1));
                    let at = (texel(1, q.picture.h) * q.picture.w + texel(0, q.picture.w)) * 4;
                    let Some(c) = q.picture.rgba.get(at..at + 4).filter(|c| c[3] >= 26) else { continue };
                    out.depth[i] = d;
                    out.color[i] = [0, 1, 2].map(|j| f32::from(c[j]) / 255.0 * q.tint[j] * shade * glow[j]);
                }
            }
        }
    }
}

// ───────────────────────── чернила ─────────────────────────

/// Палитра — цвета от тёмного к светлому, узор — квадрат порогов 0..1.
#[derive(Clone, Debug, PartialEq)]
pub struct Ink {
    pub palette: Vec<[u8; 3]>,
    pub dither: Vec<f32>,
    pub edge: usize,
    pub line: [u8; 3],
    pub shadow: [u8; 3],
    pub fade: f32,
}

/// Пороги Байера 8×8 — если узора игры под рукой нет.
pub fn bayer() -> (Vec<f32>, usize) {
    let at = |x: usize, y: usize| (0..3).fold(0, |v, k| v | ((x ^ y) >> k & 1) << (5 - 2 * k) | (y >> k & 1) << (4 - 2 * k));
    ((0..64).map(|i| at(i % 8, i / 8) as f32 / 64.0).collect(), 8)
}

/// Какая из `n + 1` ступеней показывает яркость `v` в точке с порогом `threshold`.
fn stepped(v: f32, n: f32, threshold: f32) -> f32 {
    let v = ((v - 0.5 + 0.18) * 1.8 + 0.5).clamp(0.0, 1.0);
    let v = ((v * 32.0).floor() / 32.0 - 0.00001).max(0.0) * n;
    (v.floor() + f32::from(u8::from(v.fract() >= threshold * 0.99 + 0.005))) / n
}

/// Цвет палитры; между ступенями — смесь соседних.
fn shade(palette: &[[u8; 3]], v: f32) -> [f32; 3] {
    let last = palette.len() - 1;
    let x = (v * palette.len() as f32 - 0.5).clamp(0.0, last as f32);
    let (i, t) = (x as usize, x.fract());
    [0, 1, 2].map(|k| f32::from(palette[i][k]) * (1.0 - t) + f32::from(palette[(i + 1).min(last)][k]) * t)
}

fn boxed(p: [f32; 2], half: [f32; 2]) -> f32 {
    let d = [p[0].abs() - half[0], p[1].abs() - half[1]];
    (d[0].max(0.0).powi(2) + d[1].max(0.0).powi(2)).sqrt() + d[0].max(d[1]).min(0.0)
}

/// Насколько точка (y снизу вверх) за краем рисунка: углы с кнопками вырезаны.
fn outside(p: [f32; 2], [w, h]: [f32; 2], fade: f32) -> f32 {
    let page = boxed([p[0] - w / 2.0, p[1] - h / 2.0], [w / 2.3 / fade, h / 2.4 / fade]);
    let turn = boxed([p[0] - 238.0, p[1] - 175.0], [25.0, 26.0]);
    let buttons = boxed([p[0] - 12.0, p[1] - 161.0], [25.0, 66.0]);
    page.max(-turn.min(buttons))
}

pub fn ink(frame: &Frame, ink: &Ink) -> Vec<u8> {
    let (w, h) = (frame.w, frame.h);
    let depth = |x: usize, y: usize| frame.depth[y.min(h - 1) * w + x.min(w - 1)];
    let mut out = vec![0; w * h * 4];
    for y in 0..h {
        for x in 0..w {
            let here = depth(x, y);
            if here > 0.99 {
                continue;
            }
            // Шейдер считает строки снизу.
            let low = h - 1 - y;
            let threshold = ink.dither[(low % ink.edge) * ink.edge + x % ink.edge];
            let dist = outside([x as f32 + 0.5, low as f32 + 0.5], [w as f32, h as f32], ink.fade);
            let alpha = stepped(1.0 - dist * 0.08, 7.0, threshold);
            if alpha <= 0.0 {
                continue;
            }
            let c = frame.color[y * w + x];
            let v = stepped((c[0] * 0.299 + c[1] * 0.587 + c[2] * 0.114) * 1.7, ink.palette.len() as f32 * 1.5 - 1.0, threshold);
            let base = shade(&ink.palette, v);
            let gap = |x: usize, y: usize| (here - depth(x, y)).abs().powf(1.04);
            let (left, right, down, up) = (gap(x.saturating_sub(1), y), gap(x + 1, y), gap(x, y + 1), gap(x, y.saturating_sub(1)));
            let edge = ((left + right + up + down).min(1.0) * 20.0).min(1.0);
            let line = if left > right || down > up { ink.shadow } else { ink.line };
            let at = (y * w + x) * 4;
            for k in 0..3 {
                out[at + k] = (base[k] + (f32::from(line[k]) - base[k]) * edge).round() as u8;
            }
            out[at + 3] = (alpha * 255.0).round() as u8;
        }
    }
    out
}

// ───────────────────────── каракули на полях ─────────────────────────

#[derive(Clone, Debug, PartialEq)]
pub struct Doodles {
    pub texture: String,
    pub size: [i32; 2],
    pub slices: Vec<[i32; 4]>,
    pub weight: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Doodle {
    pub set: usize,
    pub slice: [i32; 4],
    pub at: [i32; 2],
}

/// Рассыпать каракули по свободным местам листа. `rand` — от 0 до 1.
pub fn scatter(sets: &[Doodles], ink: &[u8], [w, h]: [i32; 2], mut rand: impl FnMut() -> f32) -> Vec<Doodle> {
    const PAD: i32 = 10;
    let mut left: Vec<Vec<[i32; 4]>> = sets.iter().map(|s| s.slices.clone()).collect();
    let mut busy = vec![[0, 0, 26, 66], [227, 8, 250, 28]];
    let mut out = Vec::new();
    let total: f32 = sets.iter().map(|s| s.weight).sum();
    for _ in 0..8 {
        let mut pick = rand() * total;
        let Some(set) = sets.iter().position(|s| {
            pick -= s.weight;
            pick <= 0.0
        }) else { continue };
        let n = left[set].len();
        if n == 0 {
            continue;
        }
        let slice = left[set].swap_remove(((rand() * n as f32) as usize).min(n - 1));
        let place = |r: f32, free: i32| PAD + (r * (free - 2 * PAD).max(1) as f32) as i32;
        let [x, y] = [place(rand(), w - slice[2]), place(rand(), h - slice[3])];
        let mine = [x, y, x + slice[2], y + slice[3]];
        let clash = busy.iter().any(|b| mine[0] < b[2] && b[0] < mine[2] && mine[1] < b[3] && b[1] < mine[3]);
        let drawn = |x: i32, y: i32| ink.get(((y * w + x) * 4 + 3) as usize).is_some_and(|a| *a != 0);
        if clash || (mine[1]..mine[3]).any(|y| (mine[0]..mine[2]).any(|x| drawn(x, y))) {
            continue;
        }
        busy.push(mine);
        out.push(Doodle { set, slice, at: [x, y] });
    }
    out
}

// ───────────────────────── стрелки ─────────────────────────

#[derive(Clone, Debug, PartialEq)]
pub struct Bundle {
    pub at: V,
    pub force: V,
    pub count: usize,
}

/// 2(1 − cos): квадрат угла между силами, пока он мал.
fn apart(a: V, b: V) -> f64 {
    2.0 * (1.0 - dot(a, b) / (dot(a, a) * dot(b, b)).sqrt())
}

/// Собрать силы, смотрящие почти в одну сторону (разброс до 0.4 рад), в пучки.
pub fn bundles(forces: &[(V, V)]) -> Vec<Bundle> {
    const FAR: f64 = 0.4 * 0.4;
    let forces: Vec<(V, V)> = forces.iter().copied().filter(|f| dot(f.1, f.1) > 0.0).collect();
    if forces.is_empty() {
        return Vec::new();
    }
    let sum = forces.iter().fold([0.0; 3], |s, f| add(s, f.1.map(f64::abs), 1.0));
    let mut ways = vec![times(sum, 1.0 / length(sum))];
    let mut of = vec![0usize; forces.len()];
    let nearest = |ways: &[V], f: V| (0..ways.len()).min_by(|&a, &b| apart(f, ways[a]).total_cmp(&apart(f, ways[b]))).unwrap_or(0);
    // Направления пучков — суммы их сил; пустые пучки пропадают.
    let settle = |ways: &mut Vec<V>, of: &mut Vec<usize>| {
        for _ in 0..64 {
            let next: Vec<usize> = forces.iter().map(|f| nearest(ways, f.1)).collect();
            let still = next == *of;
            let mut used = next.clone();
            used.sort_unstable();
            used.dedup();
            *of = next.iter().map(|k| used.binary_search(k).unwrap_or(0)).collect();
            let old: Vec<V> = used.iter().map(|&k| ways[k]).collect();
            *ways = vec![[0.0; 3]; used.len()];
            for (f, &k) in forces.iter().zip(of.iter()) {
                ways[k] = add(ways[k], f.1, 1.0);
            }
            for (w, old) in ways.iter_mut().zip(old) {
                if length(*w) < 1.0e-9 {
                    *w = old;
                }
            }
            if still {
                break;
            }
        }
    };
    settle(&mut ways, &mut of);
    for _ in 0..forces.len() {
        let lone = (0..forces.len()).map(|i| (i, apart(ways[of[i]], forces[i].1))).max_by(|a, b| a.1.total_cmp(&b.1));
        let Some((i, _)) = lone.filter(|l| l.1 > FAR) else { break };
        ways.push(forces[i].1);
        settle(&mut ways, &mut of);
    }
    let mut out: Vec<Bundle> = ways.iter().map(|_| Bundle { at: [0.0; 3], force: [0.0; 3], count: 0 }).collect();
    for (f, &k) in forces.iter().zip(&of) {
        out[k].force = add(out[k].force, f.1, 1.0);
        out[k].count += 1;
    }
    for (f, &k) in forces.iter().zip(&of) {
        let total = out[k].force;
        out[k].at = add(out[k].at, f.0, dot(total, f.1) / dot(total, total).max(1.0e-12));
    }
    out
}

/// Клетки отрезка по Брезенхэму.
pub fn line([mut x, mut y]: [i32; 2], [to_x, to_y]: [i32; 2]) -> Vec<[i32; 2]> {
    let (dx, dy) = ((to_x - x).abs(), (to_y - y).abs());
    let (sx, sy) = ((to_x - x).signum(), (to_y - y).signum());
    let mut err = dx - dy;
    let mut out = vec![[x, y]];
    while [x, y] != [to_x, to_y] {
        let e = 2 * err;
        if e > -dy {
            err -= dy;
            x += sx;
        }
        if e < dx {
            err += dx;
            y += sy;
        }
        out.push([x, y]);
    }
    out
}

#[derive(Clone, Debug, PartialEq)]
pub enum Arrow {
    /// На зрителя или от него: значок.
    Head { at: [i32; 2], away: bool },
    /// Поперёк взгляда; `None` — слишком коротка, только точка.
    Shaft { from: [i32; 2], to: Option<[i32; 2]>, wings: [[i32; 2]; 2] },
}

/// Где и как рисовать силу. `most` — самая большая сила схемы, `length` — длина её стрелки в
/// блоках. Второе — навели ли мышь.
pub fn arrow(view: &View, size: [f64; 2], b: &Bundle, most: f64, long: f64, mouse: [f64; 2]) -> Option<(Arrow, bool)> {
    let strength = length(b.force);
    if strength <= 0.01 {
        return None;
    }
    let fits = |p: [f64; 2]| (0..2).all(|i| p[i].trunc() >= 8.0 && p[i].trunc() < size[i] - 8.0);
    let from = view.to_screen(b.at, size);
    if !fits(from) {
        return None;
    }
    let far = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).hypot(a[1] - b[1]);
    let cut = |p: [f64; 2]| p.map(|v| v as i32);
    let way = times(b.force, 1.0 / strength);
    let toward = dot(way, view.axes()[2]);
    if toward.abs() > 0.85 {
        return Some((Arrow::Head { at: cut(from), away: toward < 0.0 }, far(mouse, from) < 8.0));
    }
    let mut to = view.to_screen(add(b.at, way, (strength / most).max(0.25) * long), size);
    let mut len = far(from, to);
    let dir = [0, 1].map(|i| (to[i] - from[i]) / len);
    while len > 0.0 && !fits(to) {
        to = [0, 1].map(|i| to[i] - 3.0 * dir[i]);
        len -= 3.0;
    }
    let along = ((mouse[0] - from[0]) * dir[0] + (mouse[1] - from[1]) * dir[1]).clamp(0.0, len.max(0.0));
    let hit = far([0, 1].map(|i| from[i] + dir[i] * along), mouse) < 5.0;
    let tip = cut(to);
    let wing = |s: f64| [(f64::from(tip[0]) - dir[0] * 6.0 - dir[1] * 4.0 * s) as i32, (f64::from(tip[1]) - dir[1] * 6.0 + dir[0] * 4.0 * s) as i32];
    Some((Arrow::Shaft { from: cut(from), to: (far(from, to) > 6.0).then_some(tip), wings: [wing(1.0), wing(-1.0)] }, hit))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn face(texture: &Rc<Texture>) -> Rc<Vec<Face>> {
        Rc::new(vec![Face { rect: [0.0, 0.0, 1.0, 1.0], inset: 0.0, uv: [0.0, 1.0, 1.0, 0.0, 0.0, -1.0], texture: texture.clone(), tint: [1.0; 3] }])
    }

    fn plain(v: u8) -> Rc<Texture> {
        Rc::new(Texture { edge: 1, rgba: vec![v, v, v, 255] })
    }

    fn test_ink() -> Ink {
        let (dither, edge) = bayer();
        Ink { palette: (0..8).map(|i| [i * 30, i * 30, i * 30]).collect(), dither, edge, line: [255, 0, 0], shadow: [0, 0, 255], fade: 1.0 }
    }

    #[test]
    fn figure_hides_behind_blocks_and_shows_in_front() {
        let red = Rc::new(Picture { w: 1, h: 1, rgba: vec![255, 0, 0, 255] });
        let quad = |z: f64| Quad { at: [[-0.5, -0.5, z], [1.5, -0.5, z], [1.5, 1.5, z], [-0.5, 1.5, z]], uv: [[0.0; 2]; 4], picture: red.clone(), tint: [1.0; 3], lit: false };
        let view = whole(0, 0, [0; 3], [0; 3]);
        let base = draw(&view, 32, 24, &[Cell { at: [0; 3], light: 15, faces: face(&plain(255)) }]);
        let seen = |z: f64| {
            let mut f = base.clone();
            figures(&mut f, &view, &[quad(z)], 15);
            let red = |c: &[f32; 3]| c[0] > 0.0 && c[1] == 0.0;
            (red(&f.color[12 * 32 + 16]), f.color.iter().filter(|c| red(c)).count())
        };
        let (front, whole_quad) = seen(1.5);
        let (behind, rest) = seen(-0.5);
        assert!(front && !behind);
        assert_eq!((whole_quad, rest), (144, 108));
    }

    #[test]
    fn inflate_reads_every_kind_of_block() {
        // Без сжатия.
        assert_eq!(inflate(&[0x78, 1, 1, 3, 0, 0xFC, 0xFF, 1, 2, 3], 9), Some(vec![1, 2, 3]));
        // zlib.compress(b"abcabcabcabcabcabc") — постоянный код и повтор.
        assert_eq!(inflate(&[120, 156, 75, 76, 74, 78, 68, 69, 0, 65, 124, 6, 229], 99).as_deref(), Some(&b"abcabcabcabcabcabc"[..]));
        assert_eq!(inflate(&[120, 156, 75, 76, 74, 78, 68, 69, 0, 65, 124, 6, 229], 5), None);
        assert_eq!(inflate(&[120, 156, 75], 99), None);
        assert_eq!(inflate(&[], 99), None);
    }

    /// Картинка 24×16, сохранённая PIL: свой код Хаффмана и разные фильтры строк.
    const SAMPLE: &str = concat!(
        "89504e470d0a1a0a0000000d49484452000000180000001008060000000c24bf95000000f74944415478daad93c96ec3300c441f6dc98bec58cd52f4ffbf943984729822ad97f83030f920",
        "69400e2c0009343dbe4572140b6414042701398c0532d654402550a9d587306f20502bd4387dcc8a81b9d740281208eafa5d2c90b1bd553c0da240548838ed622ee4d9c00e34380934bbd8",
        "af906b1b2dda811668055ab57a337b1372c01908740a1d4e9bd81f21471bb7b54b7d9140afae5f64ff84dcd8b8c52009247df96757b085906703bb34e024302cb0af352177366eb24b2330",
        "0a8c6af51b7636f6b336e41e6720705238e1e4d805f89ed9869093ad60b487a6228149e16afdcdb1696bc883ada0186481ac8f472f40762c03993bf60e57d10cfff6650000000049454e44",
        "ae426082",
    );

    #[test]
    fn png_with_own_code_and_filters() {
        let file: Vec<u8> = (0..SAMPLE.len()).step_by(2).map(|i| u8::from_str_radix(&SAMPLE[i..i + 2], 16).unwrap()).collect();
        let img = png(&file).unwrap();
        assert_eq!((img.w, img.h), (24, 16));
        for y in 0..16usize {
            for x in 0..24usize {
                let want = [(x * 10) as u8, (y * 15) as u8, ((x * y) % 251) as u8, if (x + y) % 5 == 0 { 0 } else { 255 }];
                assert_eq!(img.rgba[(y * 24 + x) * 4..][..4], want, "{x} {y}");
            }
        }
        assert_eq!(png(b"not a png"), None);
        assert_eq!(png(&file[..60]), None);
    }

    #[test]
    fn camera_axes_and_sides() {
        let v = |yaw, pitch| View { yaw, pitch, center: [0.0; 3], radius: 2.0, distance: 2.0 };
        assert_eq!(v(0, 0).side(), Direction::South);
        assert_eq!(v(90, 0).side(), Direction::East);
        assert_eq!(v(180, 0).side(), Direction::North);
        assert_eq!(v(-90, 0).side(), Direction::West);
        assert_eq!(v(0, -90).side(), Direction::Up);
        assert_eq!(v(270, 90).side(), Direction::Down);
        for yaw in [0, 90, 180, 270] {
            for pitch in [-90, 0, 90] {
                let [r, u, b] = v(yaw, pitch).axes();
                assert_eq!(crate::anchor::cross(r, u), b, "{yaw} {pitch}");
            }
        }
    }

    #[test]
    fn screen_and_plot_undo_each_other() {
        let size = [256.0, 192.0];
        for (yaw, pitch) in [(0, 0), (90, 0), (180, 90), (270, -90)] {
            let view = whole(yaw, pitch, [100, 60, -20], [106, 63, -11]);
            assert_eq!(view.radius, 5.5);
            assert_eq!(view.to_screen(view.center, size), [128.0, 96.0]);
            for p in [[10.0, 20.0], [200.0, 170.0]] {
                let back = view.to_screen(view.to_plot(p, size), size);
                assert!((back[0] - p[0]).abs() < 1e-9 && (back[1] - p[1]).abs() < 1e-9);
            }
        }
        // Выше на участке — выше на рисунке.
        let view = whole(0, 0, [0, 0, 0], [0, 0, 0]);
        assert!(view.to_screen([0.5, 1.5, 0.5], size)[1] < 96.0);
        assert!(view.to_screen([1.5, 0.5, 0.5], size)[0] > 128.0);
    }

    #[test]
    fn near_blocks_hide_far_ones() {
        let (dark, light) = (plain(10), plain(200));
        let view = whole(0, 0, [0, 0, 0], [0, 0, 3]);
        let cells = [Cell { at: [0, 0, 3], light: 0, faces: face(&light) }, Cell { at: [0, 0, 0], light: 0, faces: face(&dark) }];
        let f = draw(&view, 64, 48, &cells);
        let mid = 24 * 64 + 32;
        assert!(f.color[mid][0] > 0.05);
        assert!(f.depth[mid] < 0.5);
        assert_eq!(f.depth[0], 1.0);
        let turned = draw(&whole(180, 0, [0, 0, 0], [0, 0, 3]), 64, 48, &cells);
        assert!(turned.color[mid][0] < f.color[mid][0]);
    }

    #[test]
    fn picture_is_not_mirrored() {
        // Слева сверху красный, справа сверху зелёный, низ синий.
        let t = Rc::new(Texture { edge: 2, rgba: vec![255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 0, 0, 255, 255] });
        let cells = [Cell { at: [0, 0, 0], light: 15, faces: face(&t) }];
        let f = draw(&whole(0, 0, [0; 3], [0; 3]), 64, 48, &cells);
        let at = |x: usize, y: usize| f.color[y * 64 + x];
        assert!(at(28, 20)[0] > 0.0 && at(28, 20)[1] == 0.0);
        assert!(at(36, 20)[1] > 0.0 && at(36, 20)[0] == 0.0);
        assert!(at(28, 28)[2] > 0.0 && at(28, 28)[0] == 0.0);
    }

    #[test]
    fn clear_texels_are_holes_and_overlays_win() {
        let hole = Rc::new(Texture { edge: 1, rgba: vec![255, 255, 255, 0] });
        let cells = [Cell { at: [0, 0, 0], light: 0, faces: face(&hole) }];
        assert!(draw(&whole(0, 0, [0; 3], [0; 3]), 32, 24, &cells).depth.iter().all(|d| *d == 1.0));
        let both: Vec<Face> = face(&plain(255)).iter().chain(face(&plain(0)).iter()).cloned().collect();
        let f = draw(&whole(0, 0, [0; 3], [0; 3]), 32, 24, &[Cell { at: [0; 3], light: 0, faces: Rc::new(both) }]);
        assert_eq!(f.color[12 * 32 + 16], [0.0; 3]);
    }

    #[test]
    fn light_makes_it_brighter() {
        let all: Vec<f32> = (0..16).map(|l| glow(l)[1]).collect();
        assert!(all.windows(2).all(|w| w[0] <= w[1]));
        assert!(all[0] > 0.2 && all[15] <= 0.65);
    }

    #[test]
    fn ink_draws_edges_and_fades_out() {
        let view = whole(0, 0, [0, 0, 0], [6, 6, 0]);
        let cells: Vec<Cell> = (0..49).map(|i| Cell { at: [i % 7, i / 7, 0], light: 15, faces: face(&plain(128)) }).collect();
        let f = draw(&view, 256, 192, &cells);
        let px = ink(&f, &test_ink());
        let at = |x: usize, y: usize| -> [u8; 4] { px[(y * 256 + x) * 4..][..4].try_into().unwrap() };
        assert_eq!(at(5, 5), [0; 4]);
        let mid = at(128, 96);
        assert_eq!(mid[3], 255);
        assert!(mid[0] == mid[1] && mid[1] == mid[2]);
        // Край тела обведён: слева — тень, справа — линия.
        let edges: Vec<usize> = (0..256).filter(|&x| f.depth[96 * 256 + x] < 1.0).collect();
        assert_eq!(at(edges[0], 96), [0, 0, 255, 255]);
        assert_eq!(at(*edges.last().unwrap(), 96), [255, 0, 0, 255]);
    }

    #[test]
    fn steps_cover_the_palette() {
        assert_eq!(stepped(0.0, 11.0, 0.5), 0.0);
        assert_eq!(stepped(2.0, 11.0, 0.9), 1.0);
        let mid = stepped(0.4, 11.0, 0.2);
        assert!(mid >= stepped(0.4, 11.0, 0.8) && mid < 1.0);
        let two = [[0, 0, 0], [100, 50, 0]];
        assert_eq!([shade(&two, 0.0), shade(&two, 0.5), shade(&two, 1.0)], [[0.0; 3], [50.0, 25.0, 0.0], [100.0, 50.0, 0.0]]);
        let (mut b, _) = bayer();
        b.sort_by(f32::total_cmp);
        assert!(b.iter().enumerate().all(|(i, v)| *v == i as f32 / 64.0));
    }

    #[test]
    fn doodles_keep_off_the_drawing_and_each_other() {
        let sets = [Doodles { texture: "a".into(), size: [64, 64], slices: vec![[0, 0, 32, 16]; 12], weight: 1.0 }];
        let mut ink = vec![0u8; 256 * 192 * 4];
        for y in 40..150 {
            for x in 60..200 {
                ink[(y * 256 + x) * 4 + 3] = 255;
            }
        }
        let mut seed = 1u32;
        let mut rand = || {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            (seed >> 16 & 0x7FFF) as f32 / 32768.0
        };
        let mut some = 0;
        for _ in 0..50 {
            let got = scatter(&sets, &ink, [256, 192], &mut rand);
            some += got.len();
            for (i, d) in got.iter().enumerate() {
                let (a, b) = (d.at, [d.at[0] + 32, d.at[1] + 16]);
                assert!(a[0] >= 10 && a[1] >= 10 && b[0] <= 246 && b[1] <= 182);
                assert!(b[0] <= 60 || a[0] >= 200 || b[1] <= 40 || a[1] >= 150);
                for e in &got[..i] {
                    assert!(b[0] <= e.at[0] || e.at[0] + 32 <= a[0] || b[1] <= e.at[1] || e.at[1] + 16 <= a[1]);
                }
            }
        }
        assert!(some > 20);
        assert!(scatter(&[], &ink, [256, 192], &mut rand).is_empty());
    }

    #[test]
    fn close_forces_merge_and_opposite_do_not() {
        let up = |x: f64, f: f64| ([x, 0.0, 0.0], [0.0, f, 0.0]);
        let got = bundles(&[up(0.0, 1.0), up(4.0, 3.0), ([0.0; 3], [0.1, 2.0, 0.0])]);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].count, 3);
        assert!((got[0].force[1] - 6.0).abs() < 1e-9);
        assert!((got[0].at[0] - 2.0).abs() < 0.05);
        let got = bundles(&[up(0.0, 1.0), up(4.0, -3.0), ([0.0; 3], [5.0, 0.0, 0.0])]);
        assert_eq!(got.len(), 3);
        assert_eq!(got.iter().map(|b| b.count).sum::<usize>(), 3);
        // Равные и встречные не зацикливаются.
        assert_eq!(bundles(&[up(0.0, 1.0), up(1.0, -1.0)]).len(), 2);
        assert!(bundles(&[]).is_empty());
        assert!(bundles(&[up(0.0, 0.0)]).is_empty());
    }

    #[test]
    fn arrows_point_along_the_force() {
        let view = whole(0, 0, [0; 3], [4; 3]);
        let size = [256.0, 192.0];
        let b = |force| Bundle { at: [2.5; 3], force, count: 1 };
        let (a, hit) = arrow(&view, size, &b([0.0, 10.0, 0.0]), 10.0, view.radius * 0.5, [130.0, 80.0]).unwrap();
        assert!(hit);
        let Arrow::Shaft { from, to: Some(to), wings } = a else { panic!("{a:?}") };
        assert_eq!((from, to), ([128, 96], [128, 48]));
        assert_eq!((wings[0][1], wings[1][1]), (54, 54));
        assert_eq!((wings[0][0] - 128).abs(), 4);
        assert_eq!(wings[0][0] + wings[1][0], 256);
        assert_eq!(arrow(&view, size, &b([0.0, 0.0, 5.0]), 10.0, 1.0, [0.0; 2]).unwrap(), (Arrow::Head { at: [128, 96], away: false }, false));
        assert_eq!(arrow(&view, size, &b([0.0, 0.0, -5.0]), 10.0, 1.0, [128.0, 96.0]).unwrap(), (Arrow::Head { at: [128, 96], away: true }, true));
        assert!(arrow(&view, size, &b([0.001, 0.0, 0.0]), 10.0, 1.0, [0.0; 2]).is_none());
        // Слабую видно, но не короче четверти самой сильной; не помещается — укорачивается.
        let (a, _) = arrow(&view, size, &b([1.0, 0.0, 0.0]), 1000.0, 40.0, [0.0; 2]).unwrap();
        let Arrow::Shaft { to: Some(to), .. } = a else { panic!() };
        assert!(to[0] < 248 && to[0] > 240);
    }

    #[test]
    fn lines_have_no_gaps() {
        for to in [[5, 2], [-3, 7], [0, 0], [-4, -4]] {
            let l = line([0, 0], to);
            assert_eq!(*l.last().unwrap(), to);
            assert_eq!(l.len() as i32, to[0].abs().max(to[1].abs()) + 1);
        }
    }

    #[test]
    fn scope_is_ordered() {
        assert_eq!(scope([5.5, 1.0, 9.9], [2.2, 3.0, 9.9]), [2, 1, 9, 5, 3, 9]);
        let v = closer(0, 0, [2, 1, 9, 5, 3, 9], [0; 3], [9; 3]);
        assert_eq!((v.radius, v.distance), (2.2, 10.0));
    }
}
