//! Учёт сил для схемы конструкции: кто и куда толкает тело, на которое сейчас смотрят.
//! Тяга, шары, магниты записываются там, где прикладываются; подъём крыльев, сопротивление и
//! левитация — дело physblock, поэтому для схемы они пересчитываются по тем же формулам.

use crate::anchor::{self, V, add, dot, length, times};
use mod_api::{Direction, Host, LevelRef};
use physblock::api::State;
use physblock::api::bodies::{self, Bodies, TICK};
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard};

pub type Pos = [i32; 3];

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Group {
    Gravity,
    Lift,
    Drag,
    Levitation,
    Propulsion,
    BalloonLift,
    Magnetic,
}

impl Group {
    pub const ALL: [Group; 7] = [Self::Gravity, Self::Lift, Self::Drag, Self::Levitation, Self::Propulsion, Self::BalloonLift, Self::Magnetic];

    /// Имя в сохранениях и в ключе перевода.
    pub fn name(self) -> &'static str {
        ["gravity", "lift", "drag", "levitation", "propulsion", "balloon_lift", "magnetic_force"][self as usize]
    }

    pub fn color(self) -> u32 {
        [0x7A_5C99, 0x2F_7FB5, 0xA8_7A35, 0x3B_9C8F, 0xC1_5A3A, 0xD0_8A1E, 0xB0_3F6E][self as usize]
    }

    pub fn from_index(i: u8) -> Option<Group> {
        Self::ALL.get(usize::from(i)).copied()
    }
}

/// Сила в осях участка: где приложена и какая, кпг·м/с².
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Force {
    pub group: Group,
    pub at: V,
    pub force: V,
}

#[derive(Default)]
struct Watch {
    left: i32,
    /// Начат ли учёт с начала тика: неполный тик показывать нельзя.
    whole: bool,
    now: Vec<Force>,
    last: Option<Vec<Force>>,
}

impl Watch {
    /// Новый тик. `false` — смотреть перестали.
    fn turn(&mut self) -> bool {
        let done = std::mem::take(&mut self.now);
        if std::mem::replace(&mut self.whole, true) {
            self.last = Some(done);
        }
        self.left -= 1;
        self.left > 0
    }
}

static ANY: AtomicBool = AtomicBool::new(false);
static WATCHES: Mutex<Option<HashMap<(String, u64), Watch>>> = Mutex::new(None);

fn watches() -> MutexGuard<'static, Option<HashMap<(String, u64), Watch>>> {
    WATCHES.lock().unwrap_or_else(|e| e.into_inner())
}

/// Записывать силы тела ещё `ticks` тиков.
pub fn watch(dim: &str, body: u64, ticks: i32) {
    let mut all = watches();
    let w = all.get_or_insert_default().entry((dim.to_owned(), body)).or_default();
    w.left = w.left.max(ticks);
    ANY.store(true, Ordering::Relaxed);
}

/// Силы последнего целого тика.
pub fn last(dim: &str, body: u64) -> Option<Vec<Force>> {
    watches().as_ref()?.get(&(dim.to_owned(), body))?.last.clone()
}

/// Импульс `impulse` в точке мира `at`: для схемы, самого тела это не касается.
pub fn record(b: &Bodies<'_>, body: u64, group: Group, at: V, impulse: V) {
    if !ANY.load(Ordering::Relaxed) || dot(impulse, impulse) == 0.0 {
        return;
    }
    let mut all = watches();
    let Some(w) = all.as_mut().and_then(|all| all.get_mut(&(b.dimension.to_owned(), body))) else { return };
    let (Some(at), Some(turn)) = (b.to_plot(body, at), b.rotation(body)) else { return };
    w.now.push(Force { group, at, force: times(anchor::turned(anchor::inverse(turn), impulse), 1.0 / TICK) });
}

/// Регистрировать раньше всех, кто силы прикладывает.
pub fn register() {
    bodies::on_tick(|_, b| {
        if !ANY.load(Ordering::Relaxed) {
            return;
        }
        let mut all = watches();
        let all = all.get_or_insert_default();
        all.retain(|(dim, _), w| dim != b.dimension || w.turn());
        ANY.store(!all.is_empty(), Ordering::Relaxed);
    });
}

pub fn unload(dim: &str) {
    if let Some(all) = watches().as_mut() {
        all.retain(|(d, _), _| d != dim);
    }
}

// ───────────────────────── клетки тела ─────────────────────────

/// Больше этого схема не обходит.
const MOST: usize = 32768;

pub fn is_air(state: &str) -> bool {
    matches!(State::new(state).id(), "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air")
}

/// Клетки постройки вокруг `start`: на участке одно тело, и блоки его касаются хотя бы углом.
pub fn cells<T>(start: Pos, most: usize, mut get: impl FnMut(Pos) -> Option<T>) -> Vec<(Pos, T)> {
    let mut seen = HashSet::from([start]);
    let mut queue = VecDeque::from([start]);
    let mut out = Vec::new();
    while let Some(p) = queue.pop_front() {
        let Some(state) = get(p) else { continue };
        out.push((p, state));
        if out.len() >= most {
            break;
        }
        for i in 0..27 {
            let q = [p[0] + i % 3 - 1, p[1] + i / 3 % 3 - 1, p[2] + i / 9 - 1];
            if seen.insert(q) {
                queue.push_back(q);
            }
        }
    }
    out
}

pub fn body_cells(host: &dyn Host, level: LevelRef, start: Pos) -> Vec<(Pos, String)> {
    cells(start, MOST, |p| level.block_state(host, p).and_then(|s| host.block_state_string(s)).filter(|s| !is_air(s)))
}

// ───────────────────────── что считает physblock ─────────────────────────

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Sail {
    pub normal: V,
    pub lift: f64,
    pub drag: f64,
}

/// Парус Create или аддона, как его видит physblock.
fn sail(state: &str) -> Option<Sail> {
    let s = State::new(state);
    if let Some(s) = crate::sails::sail(&s) {
        return Some(Sail { normal: crate::link_receivers::normal(s.normal).map(f64::from), lift: s.lift, drag: s.drag });
    }
    let name = s.id().strip_prefix("create:")?;
    if name != "sail_frame" && !name.strip_suffix("_sail").is_some_and(|c| crate::envelope::COLORS.contains(&c)) {
        return None;
    }
    Some(Sail { normal: crate::link_receivers::normal(s.facing()?).map(|v| -f64::from(v)), lift: 0.475, drag: 0.75 })
}

fn air_drag(state: &str) -> f64 {
    if crate::envelope::ours(State::new(state).id()) { crate::envelope::AIR_DRAG } else { 0.0 }
}

/// Сила паруса, движущегося со скоростью `v` (всё в осях тела), при давлении `p`. Так же, как в
/// physblock: в подъём сопротивление входит уже умноженным на длину тика.
pub fn sail_force(s: &Sail, v: V, p: f64) -> (V, V) {
    let drag = times(s.normal, dot(s.normal, v) * s.drag * p);
    let lift = times(s.normal, length(add(v, drag, -TICK)) * s.lift * p);
    (times(lift, -1.0), times(add(drag, v, 0.068_882_022_61 * p), -1.0))
}

/// Во сколько раз ослабить подъём парящих блоков, чтобы он только уравновесил вес: `up` —
/// ускорение точки подъёма при полной силе.
pub fn levitation_share(gravity: f64, up: f64) -> f64 {
    if up > 0.0 { (gravity / up).min(1.0) } else { 0.0 }
}

/// Соседние паруса одной плоскости тянут вместе: одна стрелка на полотно.
pub fn sheets(sails: &[(Pos, Sail)]) -> Vec<Vec<usize>> {
    let index: HashMap<Pos, usize> = sails.iter().enumerate().map(|(i, s)| (s.0, i)).collect();
    let mut seen = vec![false; sails.len()];
    let mut out = Vec::new();
    for first in 0..sails.len() {
        if seen[first] {
            continue;
        }
        seen[first] = true;
        let (mut group, mut k) = (vec![first], 0);
        while let Some(&i) = group.get(k) {
            k += 1;
            for d in Direction::ALL {
                let n = crate::link_receivers::normal(d);
                let p = sails[i].0;
                if let Some(&j) = index.get(&[p[0] + n[0], p[1] + n[1], p[2] + n[2]])
                    && !seen[j]
                    && sails[j].1.normal == sails[i].1.normal
                {
                    seen[j] = true;
                    group.push(j);
                }
            }
        }
        out.push(group);
    }
    out
}

/// Силы, которых нет в записи: вес, крылья, сопротивление воздуха, левитация.
pub fn natural(b: &Bodies<'_>, body: u64, cells: &[(Pos, String)]) -> Vec<Force> {
    let (Some(turn), Some(com)) = (b.rotation(body), b.center_of_mass(body)) else { return Vec::new() };
    let local = |v: V| anchor::turned(anchor::inverse(turn), v);
    let middle = |p: Pos| p.map(|v| f64::from(v) + 0.5);
    let up = local([0.0, 1.0, 0.0]);
    let mut out = Vec::new();
    if let Some(at) = b.to_plot(body, com) {
        out.push(Force { group: Group::Gravity, at, force: times(up, -b.gravity() * b.mass(body)) });
    }

    let flow = |p: Pos| -> Option<(V, f64)> {
        let at = b.to_world(body, middle(p))?;
        Some((local(b.velocity(body, at)), b.air_pressure(at[1])))
    };
    let sails: Vec<(Pos, Sail)> = cells.iter().filter_map(|(p, s)| Some((*p, sail(s)?))).collect();
    for sheet in sheets(&sails) {
        let (mut lift, mut drag, mut at) = ([0.0; 3], [0.0; 3], [0.0; 3]);
        for &i in &sheet {
            let (p, s) = &sails[i];
            at = add(at, middle(*p), 1.0 / sheet.len() as f64);
            if let Some((v, air)) = flow(*p).filter(|f| f.1 > 0.0) {
                let (l, d) = sail_force(s, v, air);
                lift = add(lift, l, 1.0);
                drag = add(drag, d, 1.0);
            }
        }
        out.push(Force { group: Group::Lift, at, force: lift });
        out.push(Force { group: Group::Drag, at, force: drag });
    }

    let (mut drag, mut at, mut count) = ([0.0; 3], [0.0; 3], 0.0);
    let (mut held, mut hung) = (0.0, [0.0; 3]);
    for (p, s) in cells {
        let k = air_drag(s);
        if k > 0.0 {
            at = add(at, middle(*p), 1.0);
            count += 1.0;
            if let Some((v, air)) = flow(*p) {
                drag = add(drag, v, -k * air);
            }
        }
        if crate::levitite::floats(State::new(s).id()) {
            held += crate::levitite::FLOATING.lift_strength;
            hung = add(hung, middle(*p), crate::levitite::FLOATING.lift_strength);
        }
    }
    if count > 0.0 {
        out.push(Force { group: Group::Drag, at: times(at, 1.0 / count), force: drag });
    }
    if held > 0.0 {
        let at = times(hung, 1.0 / held);
        if let Some(world) = b.to_world(body, at) {
            let full = held * b.gravity();
            let share = levitation_share(b.gravity(), full * b.inverse_mass(body, world, [0.0, 1.0, 0.0]));
            out.push(Force { group: Group::Levitation, at, force: times(up, full * share) });
        }
    }
    out.retain(|f| dot(f.force, f.force) > 0.0);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_partial_tick_is_dropped() {
        let f = Force { group: Group::Lift, at: [0.0; 3], force: [1.0, 0.0, 0.0] };
        let mut w = Watch { left: 3, ..Watch::default() };
        w.now.push(f);
        assert!(w.turn());
        assert_eq!(w.last, None);
        w.now.extend([f, f]);
        assert!(w.turn());
        assert_eq!(w.last.as_ref().map(Vec::len), Some(2));
        assert!(!w.turn());
    }

    #[test]
    fn body_is_walked_through_corners_only() {
        let solid = [[0, 0, 0], [1, 1, 1], [2, 1, 1], [5, 1, 1]];
        let got = cells([0, 0, 0], 100, |p| solid.contains(&p).then_some(()));
        assert_eq!(got.len(), 3);
        assert_eq!(cells([0, 0, 0], 2, |p| solid.contains(&p).then_some(())).len(), 2);
        assert!(cells([9, 9, 9], 9, |p| solid.contains(&p).then_some(())).is_empty());
    }

    #[test]
    fn wing_pulls_along_its_face_and_brakes() {
        let wing = sail("create:white_sail[facing=up]").unwrap();
        assert_eq!(wing.normal, [0.0, -1.0, 0.0]);
        // Летит вперёд: подъём вверх, сопротивление назад.
        let (lift, drag) = sail_force(&wing, [10.0, 0.0, 0.0], 1.0);
        assert!((lift[1] - 4.75).abs() < 1e-9 && lift[0] == 0.0);
        assert!(drag[0] < 0.0 && drag[1] == 0.0);
        // Падает плашмя: тормозит вверх.
        let (_, drag) = sail_force(&wing, [0.0, -10.0, 0.0], 0.5);
        assert!((drag[1] - (3.75 + 0.344_410_113)).abs() < 1e-6);
        assert!(sail("create:shaft[axis=x]").is_none());
        let plane = sail("physblock_aeronautics:white_symmetric_sail[axis=y]").unwrap();
        assert_eq!((plane.normal, plane.lift), ([0.0, 1.0, 0.0], 0.0));
    }

    #[test]
    fn one_arrow_for_a_sheet_of_sails() {
        let s = |normal| Sail { normal, lift: 1.0, drag: 1.0 };
        let (a, b) = (s([0.0, 1.0, 0.0]), s([1.0, 0.0, 0.0]));
        let got = sheets(&[([0, 0, 0], a), ([1, 0, 0], a), ([2, 0, 0], b), ([5, 0, 0], a)]);
        assert_eq!(got, vec![vec![0, 1], vec![2], vec![3]]);
    }

    #[test]
    fn levitation_never_beats_gravity() {
        assert_eq!(levitation_share(10.0, 5.0), 1.0);
        assert_eq!(levitation_share(10.0, 40.0), 0.25);
        assert_eq!(levitation_share(10.0, 0.0), 0.0);
    }

    #[test]
    fn group_names_are_stable() {
        for (i, g) in Group::ALL.into_iter().enumerate() {
            assert_eq!(Group::from_index(i as u8), Some(g));
        }
        assert_eq!(Group::from_index(7), None);
        assert_eq!(Group::Magnetic.name(), "magnetic_force");
    }
}
