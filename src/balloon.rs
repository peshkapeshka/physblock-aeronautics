//! Воздушный шар: объём под герметичными блоками, газ в нём и подъёмная сила.
//!
//! Порт `BalloonBuilder`, `BalloonLayerGraph`, `BalloonLayerData`, `Balloon`, `ServerBalloon`
//! и `*LiftingGas` из Create Aeronautics (MIT, Copyright (c) The Simulated Team /
//! The Creators of Aeronautics). Модуль не знает об игре: блоки он видит через [`Cells`].

use std::collections::{HashSet, VecDeque};

pub type Pos = [i32; 3];
type Vec3 = [f64; 3];

pub trait Cells {
    fn airtight(&self, pos: Pos) -> bool;
    /// Не воздух.
    fn solid(&self, pos: Pos) -> bool;
    fn outside(&self, y: i32) -> bool;
}

const AROUND: [Pos; 6] = [[0, -1, 0], [0, 1, 0], [0, 0, -1], [0, 0, 1], [-1, 0, 0], [1, 0, 0]];
const SIDES: [(i32, i32); 4] = [(0, -1), (0, 1), (-1, 0), (1, 0)];

#[derive(Clone, Debug)]
pub struct Layer {
    y: i32,
    hot: HashSet<(i32, i32)>,
    solid: HashSet<(i32, i32)>,
    inward: Vec<usize>,
    outward: Vec<usize>,
    complete: bool,
}

/// Слои шара; удалённый слой — `None`, номера остальных не меняются.
#[derive(Clone, Debug, Default)]
pub struct Graph(Vec<Option<Layer>>);

impl Graph {
    fn layers(&self) -> impl Iterator<Item = (usize, &Layer)> {
        self.0.iter().enumerate().filter_map(|(i, l)| Some((i, l.as_ref()?)))
    }

    fn layer_at(&self, p: Pos) -> Option<usize> {
        self.layers().find(|(_, l)| l.y == p[1] && l.hot.contains(&(p[0], p[2]))).map(|(i, _)| i)
    }

    pub fn contains(&self, p: Pos) -> bool {
        self.layer_at(p).is_some()
    }

    /// Клетки с газом (без занятых блоками).
    fn free(&self) -> impl Iterator<Item = Pos> + '_ {
        self.layers().flat_map(|(_, l)| l.hot.difference(&l.solid).map(|&(x, z)| [x, l.y, z]))
    }

    pub fn capacity(&self) -> i32 {
        self.layers().map(|(_, l)| l.hot.len() as i32 - l.solid.len() as i32).sum()
    }

    fn rebuild_connections(&mut self, start: Pos) {
        for l in self.0.iter_mut().flatten() {
            l.inward.clear();
            l.outward.clear();
        }
        let Some(first) = self.layer_at(start) else { return };
        let (mut queue, mut visited) = (vec![first], HashSet::from([first]));
        while let Some(cur) = queue.pop() {
            let y = self.0[cur].as_ref().map_or(0, |l| l.y);
            for ny in [y - 1, y + 1] {
                let near: Vec<usize> = self.layers().filter(|(_, l)| l.y == ny).map(|(i, _)| i).collect();
                for n in near {
                    let (Some(a), Some(b)) = (&self.0[cur], &self.0[n]) else { continue };
                    if a.hot.is_disjoint(&b.hot) || b.outward.contains(&cur) || b.inward.contains(&cur) {
                        continue;
                    }
                    if let Some(l) = &mut self.0[cur] {
                        l.outward.push(n);
                    }
                    if let Some(l) = &mut self.0[n] {
                        l.inward.push(cur);
                    }
                    if visited.insert(n) {
                        queue.push(n);
                    }
                }
            }
        }
    }

    /// Газ уходит из слоя, из всех слоёв за ним и из слоёв под ними.
    fn propagate_removal(&mut self, start: usize) {
        let (mut frontier, mut visited) = (vec![start], HashSet::from([start]));
        while let Some(cur) = frontier.pop() {
            let Some(l) = &self.0[cur] else { continue };
            let below = l.inward.iter().filter(|&&i| self.0[i].as_ref().is_some_and(|b| l.y > b.y));
            for &n in l.outward.iter().chain(below) {
                if visited.insert(n) {
                    frontier.push(n);
                }
            }
        }
        for i in visited {
            self.0[i] = None;
        }
    }
}

struct Fill<'a> {
    cells: &'a dyn Cells,
    known: [Option<&'a Graph>; 2],
}

impl Fill<'_> {
    fn candidate(&self, p: Pos, out: &Graph) -> bool {
        !out.contains(p) && !self.known.iter().flatten().any(|g| g.contains(p)) && !self.cells.airtight(p)
    }

    /// Заливка вбок; над каждой клеткой сначала заливается всё, что выше. `false` — газ уходит.
    fn up(&self, start: Pos, out: &mut Graph) -> bool {
        if self.cells.outside(start[1]) || !self.candidate(start, out) {
            return false;
        }
        let y = start[1];
        let mut layer = Layer { y, hot: HashSet::new(), solid: HashSet::new(), inward: vec![], outward: vec![], complete: false };
        let mut stack = vec![(start[0], start[2])];
        let mut visited = HashSet::from([(start[0], start[2])]);
        while let Some((x, z)) = stack.pop() {
            if !self.candidate([x, y, z], out) {
                continue;
            }
            layer.hot.insert((x, z));
            if self.cells.solid([x, y, z]) {
                layer.solid.insert((x, z));
            }
            if self.candidate([x, y + 1, z], out) && !self.up([x, y + 1, z], out) {
                return false;
            }
            for (dx, dz) in SIDES {
                if visited.insert((x + dx, z + dz)) {
                    stack.push((x + dx, z + dz));
                }
            }
        }
        out.0.push(Some(layer));
        true
    }
}

/// Объём шара от клетки `start`; `None` — он не закрыт сверху.
pub fn build(cells: &dyn Cells, start: Pos, main: Option<&Graph>) -> Option<Graph> {
    let mut graph = Graph::default();
    if !(Fill { cells, known: [None, main] }).up(start, &mut graph) {
        return None;
    }
    // Вниз: под каждым слоем ищутся карманы, из которых газ не уходит.
    loop {
        let next = graph.layers().filter(|(_, l)| !l.complete).min_by_key(|(i, l)| (l.y, *i)).map(|(i, _)| i);
        let Some(i) = next else { break };
        let Some(layer) = graph.0[i].as_mut() else { break };
        layer.complete = true;
        let y = layer.y - 1;
        let mut order: Vec<(i32, i32)> = layer.hot.iter().copied().collect();
        order.sort_unstable();
        let mut left: HashSet<(i32, i32)> = order.iter().copied().collect();
        for (x, z) in order {
            if !left.remove(&(x, z)) {
                continue;
            }
            let mut found = Graph::default();
            let fill = Fill { cells, known: [Some(&graph), main] };
            if !fill.candidate([x, y, z], &found) {
                continue;
            }
            if fill.up([x, y, z], &mut found) {
                left.retain(|&(x, z)| !found.contains([x, y, z]));
                graph.0.append(&mut found.0);
            } else {
                // Всё, куда отсюда можно дойти вбок, протекает так же.
                let mut frontier = VecDeque::from([(x, z)]);
                while let Some((x, z)) = frontier.pop_front() {
                    for (dx, dz) in SIDES {
                        let n = (x + dx, z + dz);
                        if left.contains(&n) && !cells.airtight([n.0, y, n.1]) {
                            left.remove(&n);
                            frontier.push_back(n);
                        }
                    }
                }
            }
        }
    }
    graph.rebuild_connections(start);
    Some(graph)
}

/// Время наполнения и выхода газа в тиках; у горячего воздуха и пара одинаковое.
const EXCHANGE: f64 = 9.0 * 20.0;
const RESPONSE: f64 = 5.0;
const RESPONSE_RANGE: f64 = 0.05;
/// `hotAirStrength`, `steamStrength`: подъём на кубометр, кпг.
pub const STRENGTH: [f64; 2] = [1.5, 1.5];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gas {
    HotAir,
    Steam,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Amount {
    pub target: f64,
    pub amount: f64,
    nudge: f64,
}

#[derive(Clone, Debug)]
pub struct Balloon {
    pub controller: Pos,
    pub graph: Graph,
    /// По [`Gas`].
    pub gas: [Amount; 2],
    pub leaking: bool,
    pub lift: f64,
    pub filled: f64,
    pub target: f64,
    pub change: f64,
}

impl Balloon {
    pub fn new(cells: &dyn Cells, controller: Pos) -> Option<Balloon> {
        let graph = build(cells, controller, None)?;
        Some(Balloon { controller, graph, gas: Default::default(), leaking: false, lift: 0.0, filled: 0.0, target: 0.0, change: 0.0 })
    }

    fn rebuild(&mut self, cells: &dyn Cells) {
        match build(cells, self.controller, None) {
            Some(g) => {
                self.graph = g;
                self.leaking = false;
            }
            None => self.leaking = true,
        }
    }

    pub fn move_controller(&mut self, cells: &dyn Cells, to: Pos) {
        if to == self.controller {
            return;
        }
        let same = self.graph.layer_at(to) == self.graph.layer_at(self.controller);
        self.controller = to;
        if !same {
            self.rebuild(cells);
        }
    }

    pub fn airtight_added(&mut self, cells: &dyn Cells) {
        self.rebuild(cells);
    }

    /// `shouldSpawnGust`: газ доходит до высоты пробоины.
    fn gas_reaches(&self, y: i32) -> bool {
        let ys = || self.graph.layers().map(|(_, l)| l.y);
        let (Some(lo), Some(hi), capacity) = (ys().min(), ys().max(), self.graph.capacity() as f64) else { return false };
        let height = (y - lo) as f64 + 0.5;
        capacity > 0.0 && height / (hi - lo + 1) as f64 > 1.0 - (self.filled / capacity).clamp(0.0, 1.0)
    }

    /// `findGustDirections`: наружу там, где с другой стороны пробоины — шар.
    fn gust_directions(&self, cells: &dyn Cells, p: Pos) -> Vec<Pos> {
        AROUND
            .into_iter()
            .filter(|d| !cells.airtight([p[0] + d[0], p[1] + d[1], p[2] + d[2]]) && self.graph.contains([p[0] - d[0], p[1] - d[1], p[2] - d[2]]))
            .collect()
    }

    /// `spawnGust`: порыв уносит кубометр газа; если газа меньше, порыва нет.
    fn gust(&mut self, p: Pos, dirs: Vec<Pos>, out: &mut Vec<(Pos, Pos)>) {
        for d in dirs {
            let n = self.gas.iter().filter(|g| g.amount > 0.0).count();
            if n == 0 {
                return;
            }
            let nudge = 1.0 / n as f64;
            // Пустой газ оригинал тоже считает нехваткой, но в его списке такого газа нет.
            let mut enough = true;
            for g in self.gas.iter_mut().filter(|g| g.amount > 0.0) {
                enough &= g.amount >= nudge;
                g.amount = (g.amount - nudge).max(0.0);
            }
            if enough {
                out.push(([p[0] + d[0], p[1] + d[1], p[2] + d[2]], d));
            }
        }
    }

    /// Герметичный блок убрали; возвращает порывы: клетка и направление наружу.
    pub fn airtight_removed(&mut self, cells: &dyn Cells, p: Pos) -> Vec<(Pos, Pos)> {
        let mut gusts = Vec::new();
        let blows = self.gas_reaches(p[1]);
        for d in AROUND {
            let near = [p[0] + d[0], p[1] + d[1], p[2] + d[2]];
            let Some(i) = self.graph.layer_at(near) else { continue };
            let column = (near[0], near[2]);
            if let Some(l) = &mut self.graph.0[i] {
                l.hot.remove(&column);
            }
            let result = build(cells, near, Some(&self.graph));
            let mut alone = false;
            if let Some(l) = &mut self.graph.0[i] {
                l.hot.insert(column);
                alone = l.inward.is_empty();
            }
            if result.is_some() {
                self.rebuild(cells);
                return gusts;
            }
            let dirs = if blows && gusts.is_empty() { self.gust_directions(cells, p) } else { Vec::new() };
            if alone {
                self.gust(p, dirs, &mut gusts);
                self.leaking = true;
                return gusts;
            }
            let before = self.graph.capacity();
            self.graph.propagate_removal(i);
            if self.graph.capacity() < before {
                self.gust(p, dirs, &mut gusts);
            }
            self.graph.rebuild_connections(self.controller);
        }
        gusts
    }

    /// Обычный блок внутри шара поставили или убрали.
    pub fn solid_changed(&mut self, p: Pos, solid: bool) {
        let Some(l) = self.graph.layer_at(p).and_then(|i| self.graph.0[i].as_mut()) else { return };
        if solid {
            l.solid.insert((p[0], p[2]));
        } else {
            l.solid.remove(&(p[0], p[2]));
        }
    }

    /// Тик газа; `output` — сколько сейчас дают горелки и клапаны.
    pub fn tick(&mut self, output: [f64; 2]) {
        let capacity = self.graph.capacity() as f64;
        for (g, out) in self.gas.iter_mut().zip(output) {
            g.target = if self.leaking { 0.0 } else { out };
        }
        let wanted: f64 = self.gas.iter().map(|g| g.target).sum();
        let scale = if wanted > 0.0 { (capacity / wanted).min(1.0) } else { 1.0 };
        (self.lift, self.filled, self.change) = (0.0, 0.0, 0.0);
        for (g, strength) in self.gas.iter_mut().zip(STRENGTH) {
            let diff = g.target * scale - g.amount;
            g.nudge = diff / EXCHANGE;
            if capacity > 0.0 {
                let x = diff / (capacity * RESPONSE_RANGE);
                g.nudge *= 1.0 + RESPONSE / (1.0 + 3.0 * x * x);
            }
            g.amount += g.nudge;
            self.lift += g.amount * strength;
            self.filled += g.amount;
            self.change += g.nudge;
        }
        self.target = wanted.min(capacity);
    }

    /// Блок в клетке `p` может касаться шара.
    pub fn near(&self, p: Pos, pad: i32) -> bool {
        let mut b = [[i32::MAX; 3], [i32::MIN; 3]];
        for (_, l) in self.graph.layers() {
            for &(x, z) in &l.hot {
                for (k, v) in [x, l.y, z].into_iter().enumerate() {
                    b[0][k] = b[0][k].min(v);
                    b[1][k] = b[1][k].max(v);
                }
            }
        }
        (0..3).all(|k| p[k] > b[0][k].saturating_sub(pad) && p[k] < b[1][k].saturating_add(pad))
    }

    /// Добавить газ, приехавший с источником.
    pub fn add_gas(&mut self, gas: [f64; 2]) {
        for (g, more) in self.gas.iter_mut().zip(gas) {
            g.amount += more;
        }
    }

    /// Забрать газ слившегося шара.
    pub fn absorb(&mut self, other: &Balloon) {
        for (g, o) in self.gas.iter_mut().zip(other.gas) {
            g.amount += o.amount;
        }
    }

    pub fn valid(&self) -> bool {
        self.target > 0.05 || self.filled > 0.05
    }

    /// Середина газа в сетке участка.
    pub fn center(&self) -> Option<Vec3> {
        let (mut sum, mut n) = ([0.0; 3], 0.0);
        for p in self.graph.free() {
            for k in 0..3 {
                sum[k] += (p[k] - self.controller[k]) as f64 + 0.5;
            }
            n += 1.0;
        }
        (n > 0.0).then(|| std::array::from_fn(|k| sum[k] / n + self.controller[k] as f64))
    }

    /// Сила и момент относительно `com` в осях тела. `gravity` и `gradient` (наклон давления) —
    /// тоже в осях тела, `com` — в сетке участка.
    pub fn force(&self, com: Vec3, gravity: Vec3, pressure: f64, gradient: Vec3) -> Option<(Vec3, Vec3)> {
        let center = self.center()?;
        if self.filled == 0.0 || pressure < 1e-5 {
            return None;
        }
        // Разброс газа вокруг середины, умноженный на наклон давления: верх шара держит слабее.
        let (mut spread, mut n) = ([0.0; 3], 0.0);
        for p in self.graph.free() {
            let r: Vec3 = std::array::from_fn(|k| p[k] as f64 + 0.5 - center[k]);
            let along = dot(r, gradient);
            for k in 0..3 {
                spread[k] += r[k] * along;
            }
            n += 1.0;
        }
        let force = gravity.map(|g| -g * self.lift);
        let arm: Vec3 = std::array::from_fn(|k| (center[k] - com[k]) * pressure + spread[k] / n);
        Some((force.map(|f| f * pressure), cross(arm, force)))
    }
}

fn dot(a: Vec3, b: Vec3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: Vec3, b: Vec3) -> Vec3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Герметичные и обычные блоки в пустоте.
    #[derive(Default)]
    struct World(HashSet<Pos>, HashSet<Pos>);

    impl Cells for World {
        fn airtight(&self, p: Pos) -> bool {
            self.0.contains(&p)
        }
        fn solid(&self, p: Pos) -> bool {
            self.0.contains(&p) || self.1.contains(&p)
        }
        fn outside(&self, y: i32) -> bool {
            !(-20..40).contains(&y)
        }
    }

    /// Купол 5×5 с полостью 3×3×3 (y 0..3), снизу открыт.
    fn dome() -> World {
        let mut w = World::default();
        for x in -2..=2 {
            for z in -2..=2 {
                for y in 0..=3 {
                    if y == 3 || i32::abs(x) == 2 || i32::abs(z) == 2 {
                        w.0.insert([x, y, z]);
                    }
                }
            }
        }
        w
    }

    #[test]
    fn dome_holds_only_what_is_under_it() {
        assert_eq!(build(&dome(), [0, 2, 0], None).unwrap().capacity(), 27);
        assert!(build(&dome(), [0, -1, 0], None).is_none(), "под куполом газ уходит в стороны");
        assert!(build(&World::default(), [0, 0, 0], None).is_none());
    }

    #[test]
    fn solid_blocks_take_volume() {
        let mut w = dome();
        w.1.insert([0, 1, 0]);
        let mut b = Balloon::new(&w, [0, 2, 0]).unwrap();
        assert_eq!(b.graph.capacity(), 26);
        b.solid_changed([0, 1, 0], false);
        assert_eq!(b.graph.capacity(), 27);
    }

    #[test]
    fn hole_in_the_roof_leaks_and_patch_restores() {
        let mut w = dome();
        let mut b = Balloon::new(&w, [0, 2, 0]).unwrap();
        w.0.remove(&[0, 3, 0]);
        b.airtight_removed(&w, [0, 3, 0]);
        assert!(b.leaking);
        w.0.insert([0, 3, 0]);
        b.airtight_added(&w);
        assert!(!b.leaking && b.graph.capacity() == 27);
    }

    #[test]
    fn hole_in_the_side_keeps_the_top() {
        let mut w = dome();
        let mut b = Balloon::new(&w, [0, 2, 0]).unwrap();
        w.0.remove(&[2, 0, 0]);
        b.airtight_removed(&w, [2, 0, 0]);
        assert_eq!((b.leaking, b.graph.capacity()), (false, 18));
    }

    #[test]
    fn full_balloon_gusts_out_of_the_hole() {
        let mut w = dome();
        let mut b = Balloon::new(&w, [0, 2, 0]).unwrap();
        w.0.remove(&[0, 3, 0]);
        assert!(b.airtight_removed(&w, [0, 3, 0]).is_empty(), "без газа порыва нет");
        w.0.insert([0, 3, 0]);
        b.airtight_added(&w);
        for _ in 0..4000 {
            b.tick([500.0, 0.0]);
        }
        let gas = b.gas[0].amount;
        w.0.remove(&[0, 3, 0]);
        assert_eq!(b.airtight_removed(&w, [0, 3, 0]), [([0, 4, 0], [0, 1, 0])]);
        assert!((gas - b.gas[0].amount - 1.0).abs() < 1e-9);
    }

    #[test]
    fn gas_settles_at_capacity_and_lifts() {
        let mut b = Balloon::new(&dome(), [0, 2, 0]).unwrap();
        for _ in 0..4000 {
            b.tick([500.0, 0.0]);
        }
        assert!((b.filled - 27.0).abs() < 1e-3 && (b.lift - 40.5).abs() < 1e-2);
        let (f, t) = b.force([0.5, 1.5, 0.5], [0.0, -10.0, 0.0], 1.0, [0.0; 3]).unwrap();
        assert!((f[1] - 405.0).abs() < 0.1 && t.iter().all(|v| v.abs() < 1e-6));
        for _ in 0..4000 {
            b.tick([0.0, 0.0]);
        }
        assert!(!b.valid());
    }

    #[test]
    fn low_center_of_mass_rights_a_tilted_ship() {
        let mut b = Balloon::new(&dome(), [0, 2, 0]).unwrap();
        b.tick([500.0, 0.0]);
        // Тело наклонено: тяжесть в его осях смотрит вниз и к +x.
        let (_, t) = b.force([0.5, -4.0, 0.5], [3.0, -9.0, 0.0], 1.0, [0.0; 3]).unwrap();
        assert!(t[2] > 0.0);
    }
}
