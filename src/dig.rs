//! Как буровая голова грызёт породу: какие клетки достают колёса, с какой скоростью они
//! трескаются и кому достаётся добыча. Поведение — как у `BoreheadBearingBlockEntity`,
//! `MultiMiningServerManager` и `BlockBreakingData` Create Offroad (MIT),
//! `THIRD_PARTY_NOTICES.md`.

use std::collections::{BTreeMap, BTreeSet};

pub type Pos = [i32; 3];
pub type V = [f64; 3];

/// `boreheadBearingSearchRadius`: колесо достаёт на столько блоков от середины.
const REACH: f64 = 1.5;
/// Скругление куба, которым ищут клетки.
const ROUND: f64 = 1.0;
/// Наибольшая скорость вала Create.
pub const MAX_SPEED: f64 = 256.0;
/// Сколько работы стоит блок прочности 1.
const WORK: f64 = 10.0;
/// Столько тиков клетка ещё трескается без колеса рядом и столько помнит свои трещины.
const FRESH: u32 = 5;
const FORGET: u32 = 20;
/// Клиент забывает трещины через 400 тиков.
const REMIND: u32 = 200;
/// Номера «ломающих» с запасом от игроков, буров Create и чужих модов.
const FIRST_ID: i32 = -0x5000_0000;

/// Достаёт ли колесо с серединой `from` до клетки: расстояние до куба со скруглёнными рёбрами.
fn touches(from: V, cell: Pos) -> bool {
    let d: V = std::array::from_fn(|i| (f64::from(cell[i]) + 0.5 - from[i]).abs() - REACH + ROUND);
    let out = d.iter().map(|v| v.max(0.0).powi(2)).sum::<f64>().sqrt();
    out + d.iter().copied().fold(f64::MIN, f64::max).min(0.0) <= ROUND
}

/// Клетки, до которых достаёт хоть одно колесо.
pub fn reached(wheels: &[V]) -> BTreeSet<Pos> {
    let mut all = BTreeSet::new();
    for w in wheels.iter().filter(|w| w.iter().all(|v| v.is_finite())) {
        let middle = w.map(|v| v.floor() as i32);
        for i in 0..125 {
            let cell = [middle[0] + i % 5 - 2, middle[1] + i / 5 % 5 - 2, middle[2] + i / 25 - 2];
            if touches(*w, cell) {
                all.insert(cell);
            }
        }
    }
    all
}

/// Насколько хорошо колёса берут блок.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Grade {
    Plain,
    /// `borehead_effective`: руды.
    Good,
    /// `borehead_super_effective`: древние обломки.
    Best,
}

/// Блок, который можно сломать.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rock {
    pub hardness: f64,
    pub grade: Grade,
}

/// `getBreakingSpeed`: `turn` — градусов за тик, `shaft` — об/мин, `touched` — сколько клеток
/// голова трогает сразу. Чем их больше, тем медленнее каждая.
pub fn strength(turn: f64, shaft: f64, touched: usize, grade: Grade) -> f64 {
    let times = match grade {
        Grade::Plain => 5.0,
        Grade::Good => 10.0,
        Grade::Best => 100.0,
    };
    let speed = (turn * times).abs() / 100.0;
    speed.clamp(0.01, 16.0) / (touched as f64 / 50.0 * (shaft / MAX_SPEED).abs()).max(1.0)
}

/// Что стало с клеткой за тик.
#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    /// Показать трещины `stage` (0–9), −1 — убрать.
    Crack { id: i32, at: Pos, stage: i32 },
    /// Сломать; добычу делят головы `heads`.
    Break { id: i32, at: Pos, heads: Vec<Pos> },
}

struct Entry {
    id: i32,
    heads: Vec<Pos>,
    idle: u32,
    age: u32,
    done: f64,
    stage: i32,
}

/// Клетки одного измерения, которые сейчас грызут.
#[derive(Default)]
pub struct Dig {
    cells: BTreeMap<Pos, Entry>,
    free: Vec<i32>,
    next: i32,
}

impl Dig {
    /// Голова `head` достаёт до клетки `at` в этом тике.
    pub fn touch(&mut self, at: Pos, head: Pos) {
        let (free, next) = (&mut self.free, &mut self.next);
        let e = self.cells.entry(at).or_insert_with(|| {
            let id = free.pop().unwrap_or_else(|| {
                *next += 1;
                FIRST_ID - *next
            });
            Entry { id, heads: Vec::new(), idle: 0, age: 0, done: 0.0, stage: 0 }
        });
        e.idle = 0;
        if !e.heads.contains(&head) {
            e.heads.push(head);
        }
    }

    pub fn is_empty(&self) -> bool {
        self.cells.is_empty()
    }

    /// Клетки, которые трескаются, — для пыли и звука.
    pub fn cells(&self) -> impl Iterator<Item = Pos> + '_ {
        self.cells.keys().copied()
    }

    /// Тик: `rock` — что в клетке (None — воздух или не ломается), `speed` — с какой силой её
    /// грызёт голова (None — голова встала).
    pub fn tick(&mut self, mut rock: impl FnMut(Pos) -> Option<Rock>, speed: impl Fn(Pos, Grade) -> Option<f64>) -> Vec<Step> {
        let mut steps = Vec::new();
        let free = &mut self.free;
        self.cells.retain(|at, e| {
            let late = e.idle > FORGET;
            e.idle += 1;
            e.age += 1;
            let found = if late { None } else { rock(*at) };
            let grade = found.map_or(Grade::Plain, |r| r.grade);
            e.heads.retain(|h| speed(*h, grade).is_some());
            let Some(rock) = found.filter(|_| !e.heads.is_empty()) else {
                steps.push(Step::Crack { id: e.id, at: *at, stage: -1 });
                free.push(e.id);
                return false;
            };
            if e.idle < FRESH {
                let sum: f64 = e.heads.iter().filter_map(|h| speed(*h, grade)).map(f64::abs).sum();
                e.done += if rock.hardness > 0.0 { sum / e.heads.len() as f64 / rock.hardness } else { WORK };
            }
            if e.done >= WORK {
                steps.push(Step::Break { id: e.id, at: *at, heads: std::mem::take(&mut e.heads) });
                free.push(e.id);
                return false;
            }
            let stage = e.done as i32;
            if stage != e.stage || e.age.is_multiple_of(REMIND) {
                e.stage = stage;
                steps.push(Step::Crack { id: e.id, at: *at, stage });
            }
            true
        });
        steps
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEAD: Pos = [0, 70, 0];
    const STONE: Rock = Rock { hardness: 1.5, grade: Grade::Plain };

    #[test]
    fn wheel_reaches_a_rounded_cube() {
        // Из середины клетки — всё 3×3×3 с углами и ничего дальше.
        let all = reached(&[[0.5, 0.5, 0.5]]);
        assert_eq!(all.iter().filter(|c| c.iter().all(|v| v.abs() <= 1)).count(), all.len());
        assert!(all.contains(&[1, 0, 0]) && all.contains(&[1, 1, 0]) && all.contains(&[1, 1, 1]));
        assert_eq!(all.len(), 27);
        // Со сдвигом дальние углы отпадают.
        let all = reached(&[[0.9, 0.5, 0.5]]);
        assert!(all.contains(&[-1, 0, 0]) && !all.contains(&[-1, 1, 1]) && all.contains(&[1, 1, 1]) && !all.contains(&[2, 0, 0]));
        // Отрицательные координаты и две головы без повторов.
        assert_eq!(reached(&[[-3.5, -60.5, 7.5], [-3.5, -60.5, 7.5]]).len(), 27);
        assert!(reached(&[[f64::NAN, 0.0, 0.0]]).is_empty());
    }

    #[test]
    fn search_window_is_wide_enough() {
        // Дальше ±2 клеток колесо не достаёт при любом сдвиге внутри клетки.
        for i in 0..1000 {
            let w = [f64::from(i % 10) / 10.0, f64::from(i / 10 % 10) / 10.0, f64::from(i / 100) / 10.0];
            for far in [-3, 3] {
                assert!(!touches(w, [far, 0, 0]) && !touches(w, [0, far, 0]) && !touches(w, [0, 0, far]));
            }
        }
    }

    #[test]
    fn ores_are_faster_and_a_crowd_is_slower() {
        // 256 об/мин: 19.2 градуса за тик.
        assert!((strength(19.2, 256.0, 10, Grade::Plain) - 0.96).abs() < 1e-9);
        assert!((strength(-19.2, 256.0, 10, Grade::Good) - 1.92).abs() < 1e-9);
        assert_eq!(strength(19.2, 256.0, 10, Grade::Best), 16.0);
        assert!((strength(19.2, 256.0, 100, Grade::Plain) - 0.48).abs() < 1e-9);
        // На малых оборотах толпа не мешает, но и быстрее сотой не бывает.
        assert!((strength(0.1, 16.0, 100, Grade::Plain) - 0.01).abs() < 1e-9);
    }

    fn run(dig: &mut Dig, ticks: usize, touch: bool, rock: Option<Rock>, speed: Option<f64>) -> Vec<Step> {
        let mut all = Vec::new();
        for _ in 0..ticks {
            if touch {
                dig.touch([1, 2, 3], HEAD);
            }
            all.extend(dig.tick(|_| rock, |_, _| speed));
        }
        all
    }

    #[test]
    fn stone_cracks_and_breaks_once() {
        let mut dig = Dig::default();
        // 10 × 1.5 / 0.96 = 15.6 → 16 тиков.
        let all = run(&mut dig, 15, true, Some(STONE), Some(0.96));
        let stages: Vec<i32> = all.iter().map(|s| if let Step::Crack { stage, .. } = s { *stage } else { -9 }).collect();
        assert_eq!(stages, [1, 2, 3, 4, 5, 6, 7, 8, 9]);
        let last = run(&mut dig, 1, true, Some(STONE), Some(0.96));
        assert!(matches!(&last[..], [Step::Break { at: [1, 2, 3], heads, .. }] if heads[..] == [HEAD]));
        assert!(dig.is_empty());
        // Трава и прочее с нулевой прочностью — сразу.
        let soft = Rock { hardness: 0.0, grade: Grade::Plain };
        assert!(matches!(run(&mut dig, 1, true, Some(soft), Some(0.01))[..], [Step::Break { .. }]));
    }

    #[test]
    fn cracks_fade_when_the_wheel_leaves() {
        let mut dig = Dig::default();
        run(&mut dig, 5, true, Some(STONE), Some(0.96));
        // Ещё четыре тика по инерции, потом ждёт, потом забывает.
        let all = run(&mut dig, 20, false, Some(STONE), Some(0.96));
        assert!(all.iter().all(|s| matches!(s, Step::Crack { stage: 0..=9, .. })) && !dig.is_empty());
        let end = run(&mut dig, 2, false, Some(STONE), Some(0.96));
        assert!(matches!(end[..], [Step::Crack { stage: -1, .. }]) && dig.is_empty());
    }

    #[test]
    fn stops_with_the_head_and_the_block() {
        for (rock, speed) in [(Some(STONE), None), (None, Some(1.0))] {
            let mut dig = Dig::default();
            run(&mut dig, 3, true, Some(STONE), Some(0.96));
            assert!(matches!(run(&mut dig, 1, true, rock, speed)[..], [Step::Crack { stage: -1, .. }]) && dig.is_empty());
        }
    }

    #[test]
    fn two_heads_share_one_block() {
        let mut dig = Dig::default();
        let other = [9, 70, 0];
        let mut ticks = 0;
        let heads = loop {
            ticks += 1;
            dig.touch([1, 2, 3], HEAD);
            dig.touch([1, 2, 3], other);
            // Скорость — средняя, а не сумма.
            if let Some(Step::Break { heads, .. }) = dig.tick(|_| Some(STONE), |h, _| Some(if h == HEAD { 1.0 } else { 0.5 })).pop() {
                break heads;
            }
            assert!(ticks < 100);
        };
        assert_eq!((heads, ticks), (vec![HEAD, other], 20));
    }

    #[test]
    fn breaker_ids_do_not_collide() {
        let mut dig = Dig::default();
        dig.touch([0, 0, 0], HEAD);
        dig.touch([1, 0, 0], HEAD);
        let ids: BTreeSet<i32> = dig.cells.values().map(|e| e.id).collect();
        assert_eq!(ids.len(), 2);
        dig.tick(|_| None, |_, _| Some(1.0));
        dig.touch([5, 0, 0], HEAD);
        assert!(ids.contains(&dig.cells[&[5, 0, 0]].id) && ids.iter().all(|i| *i < FIRST_ID + 1));
    }
}
