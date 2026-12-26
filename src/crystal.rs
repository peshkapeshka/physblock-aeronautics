//! Кристаллизация смеси левитита: очередь клеток и её ход. Порт `LevititeCrystallizerManager`,
//! `LevititeBlendTicker`, `LevititeBlendHelper` и обоих `CrystalPropagationContext`
//! (Create Aeronautics, MIT). О Horizon модуль не знает: мир даёт `World`.

pub type Pos = [i32; 3];

pub const SIDES: [Pos; 6] = [[0, -1, 0], [0, 1, 0], [0, 0, -1], [0, 0, 1], [-1, 0, 0], [1, 0, 0]];

pub fn beside(p: Pos, d: Pos) -> Pos {
    [p[0] + d[0], p[1] + d[1], p[2] + d[2]]
}

/// Чем разбужена смесь: обычным огнём (левитит) или огнём душ (перламутровый).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Standard,
    Soul,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cell {
    pub pos: Pos,
    pub kind: Kind,
    pub age: i32,
    pub attempts: i32,
    pub needs_catalyst: bool,
    pub dormant: bool,
}

/// Что показать и поменять в мире.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    Started { pos: Pos, kind: Kind, dormant: bool },
    Failed(Pos),
    Crystal { pos: Pos, kind: Kind },
}

pub trait World {
    fn blend(&self, pos: Pos) -> bool;
    fn source(&self, pos: Pos) -> bool;
    fn catalyst(&self, pos: Pos) -> Option<Kind>;
    /// Сколько соседей склоняют к обычному и к перламутровому.
    fn weights(&self, pos: Pos) -> [i32; 2];
    /// Случайное число от 0 до `n` (не включая).
    fn below(&mut self, n: i32) -> i32;
    /// Поставить кристалл сразу: соседи того же тика его уже видят.
    fn crystallize(&mut self, pos: Pos, kind: Kind);
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Queue {
    pub cells: Vec<Cell>,
    waiting: Vec<Cell>,
}

fn new_age(w: &mut dyn World) -> i32 {
    10 + w.below(30)
}

/// Во что перейдёт соседняя смесь: решают блоки вокруг, без них — тот же вид.
pub fn spread_kind(w: &mut dyn World, own: Kind, pos: Pos) -> Kind {
    let [standard, soul] = w.weights(pos);
    if standard + soul == 0 {
        own
    } else if standard > 0 && (soul == 0 || w.below(standard + soul) < standard) {
        Kind::Standard
    } else {
        Kind::Soul
    }
}

impl Queue {
    pub fn is_idle(&self) -> bool {
        self.cells.is_empty() && self.waiting.is_empty()
    }

    pub fn add(&mut self, w: &mut dyn World, pos: Pos, kind: Kind, needs_catalyst: bool, dormant: bool) {
        let age = new_age(w);
        self.waiting.push(Cell { pos, kind, age, attempts: 0, needs_catalyst, dormant });
    }

    /// Тик жидкости в клетке: источник рядом с огнём начинает дремать.
    pub fn fluid_tick(&mut self, w: &mut dyn World, pos: Pos) {
        if self.cells.iter().any(|c| c.pos == pos) || !w.source(pos) {
            return;
        }
        if let Some(kind) = SIDES.iter().find_map(|d| w.catalyst(beside(pos, *d))) {
            self.add(w, pos, kind, true, true);
        }
    }

    pub fn tick(&mut self, w: &mut dyn World) -> Vec<Effect> {
        let mut out = Vec::new();
        let mut kept = Vec::with_capacity(self.cells.len());
        for mut c in std::mem::take(&mut self.cells) {
            if c.age > 0 {
                if c.needs_catalyst && !SIDES.iter().any(|d| w.catalyst(beside(c.pos, *d)) == Some(c.kind)) {
                    continue;
                }
                c.age -= 1;
                kept.push(c);
                continue;
            }
            if !w.blend(c.pos) {
                continue;
            }
            // Шанс растёт с каждой попыткой: из десяти у дремлющей, из пяти у задетой соседом.
            if w.below(if c.dormant { 10 } else { 5 }) < c.attempts {
                w.crystallize(c.pos, c.kind);
                out.push(Effect::Crystal { pos: c.pos, kind: c.kind });
                for d in SIDES {
                    let next = beside(c.pos, d);
                    if w.blend(next) {
                        let kind = spread_kind(w, c.kind, next);
                        self.add(w, next, kind, false, false);
                    }
                }
                continue;
            }
            out.push(Effect::Failed(c.pos));
            c.age = new_age(w);
            c.attempts += 1;
            kept.push(c);
        }
        self.cells = kept;
        for c in std::mem::take(&mut self.waiting) {
            if self.cells.iter().all(|o| o.pos != c.pos) {
                self.cells.push(c);
                out.push(Effect::Started { pos: c.pos, kind: c.kind, dormant: c.dormant });
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{HashMap, HashSet};

    #[derive(Default)]
    struct Fake {
        blend: HashSet<Pos>,
        fire: HashMap<Pos, Kind>,
        weights: [i32; 2],
        crystals: HashMap<Pos, Kind>,
        seed: u32,
    }

    impl World for Fake {
        fn blend(&self, p: Pos) -> bool {
            self.blend.contains(&p)
        }
        fn source(&self, p: Pos) -> bool {
            self.blend.contains(&p)
        }
        fn catalyst(&self, p: Pos) -> Option<Kind> {
            self.fire.get(&p).copied()
        }
        fn weights(&self, _: Pos) -> [i32; 2] {
            self.weights
        }
        fn below(&mut self, n: i32) -> i32 {
            self.seed = self.seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
            ((self.seed >> 16) % n as u32) as i32
        }
        fn crystallize(&mut self, p: Pos, k: Kind) {
            self.blend.remove(&p);
            self.crystals.insert(p, k);
        }
    }

    fn pool() -> Fake {
        Fake { blend: (0..5).map(|x| [x, 0, 0]).collect(), ..Fake::default() }
    }

    #[test]
    fn fire_turns_the_whole_pool() {
        let mut w = pool();
        w.fire.insert([0, -1, 0], Kind::Standard);
        let mut q = Queue::default();
        q.fluid_tick(&mut w, [0, 0, 0]);
        for _ in 0..5000 {
            q.tick(&mut w);
        }
        assert_eq!(w.crystals.len(), 5);
        assert!(w.crystals.values().all(|k| *k == Kind::Standard) && q.is_idle());
    }

    #[test]
    fn a_blend_without_fire_sleeps() {
        let mut w = pool();
        let mut q = Queue::default();
        q.fluid_tick(&mut w, [0, 0, 0]);
        assert!(q.is_idle());
    }

    #[test]
    fn removing_the_fire_stops_a_dormant_cell() {
        let mut w = pool();
        w.fire.insert([0, -1, 0], Kind::Soul);
        let mut q = Queue::default();
        q.fluid_tick(&mut w, [0, 0, 0]);
        assert_eq!(q.tick(&mut w), [Effect::Started { pos: [0, 0, 0], kind: Kind::Soul, dormant: true }]);
        w.fire.clear();
        q.tick(&mut w);
        assert!(q.is_idle() && w.crystals.is_empty());
    }

    #[test]
    fn neighbours_choose_the_kind() {
        let mut w = pool();
        assert_eq!(spread_kind(&mut w, Kind::Soul, [0; 3]), Kind::Soul);
        w.weights = [2, 0];
        assert_eq!(spread_kind(&mut w, Kind::Soul, [0; 3]), Kind::Standard);
        w.weights = [0, 1];
        assert_eq!(spread_kind(&mut w, Kind::Standard, [0; 3]), Kind::Soul);
    }
}
