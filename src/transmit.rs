//! Передача по редстоун-связи из блока аддона. physblock сам таких передатчиков пока не принимает
//! (`PHYSBLOCK_REQUESTS.md`, п. 9), поэтому приёмник, услышавший передачу, даёт сигнал отсюда.
//! Частоты и дальность — как у `RedstoneLinkNetworkHandler` Create (MIT).

use mod_api::{BlockEntityPart, BlockEntityTickPostEvent, BlockKey, BlockPart, BlockSignalEvent, BlockState, Compound, Direction, LevelHost, NeighbourUpdate, Registrar, ServerHost, Tag};
use physblock::api::bodies::{self, Bodies};
use physblock::api::links::{self, Source};
use physblock::api::{State, opposite};
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, MutexGuard};

const LINK: &str = "create:redstone_link";
/// Под этим именем physblock хранит частоты связи.
pub const FREQ: &str = "PbFreq";
const FULL: i32 = 15;

type Pos = [i32; 3];
type V = [f64; 3];

/// Половина частоты: предмет и его окраска. Пустая — тоже частота.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Freq {
    item: String,
    color: Option<i32>,
}

pub type Pair = [Freq; 2];

fn text(c: &Compound, key: &str) -> Option<String> {
    if let Some(Tag::String(s)) = c.get(&key.into()) { Some(s.to_string_lossy()) } else { None }
}

fn color(tag: &Tag) -> Option<i32> {
    match tag {
        Tag::Int(v) => Some(*v),
        Tag::Compound(c) => c.get(&"rgb".into()).and_then(color),
        _ => None,
    }
}

fn clean(item: String, color: Option<i32>) -> Freq {
    if item.is_empty() || item == "minecraft:air" { Freq::default() } else { Freq { item, color } }
}

/// Частота предмета из его сохранённого вида.
pub fn of_stack(stack: &Compound) -> Freq {
    let dye = match stack.get(&"components".into()) {
        Some(Tag::Compound(c)) => c.get(&"minecraft:dyed_color".into()).and_then(color),
        _ => None,
    };
    clean(text(stack, "id").unwrap_or_default(), dye)
}

/// Частоты связи из её данных.
fn of_link(tag: &Tag) -> Pair {
    let one = |t: Option<&Tag>| match t {
        Some(Tag::String(s)) => clean(s.to_string_lossy(), None),
        Some(Tag::Compound(c)) => clean(text(c, "Item").unwrap_or_default(), c.get(&"Color".into()).and_then(color)),
        _ => Freq::default(),
    };
    let Tag::List(l) = tag else { return Pair::default() };
    [one(l.get(0)), one(l.get(1))]
}

struct Speaker {
    /// Где он в мире; до первого `on_tick` — там же, где в чертеже.
    at: V,
    pairs: Vec<Pair>,
    seen: u64,
}

struct Ear {
    tag: Tag,
    pair: Pair,
    state: BlockState,
    facing: Direction,
    /// Приёмник аддона: силу считает он сам по `sources`.
    own: bool,
    on: bool,
    sources: Vec<Source>,
    seen: u64,
}

#[derive(Default)]
struct World {
    tick: u64,
    speakers: HashMap<Pos, Speaker>,
    ears: HashMap<Pos, Ear>,
}

static WORLDS: LazyLock<Mutex<HashMap<String, World>>> = LazyLock::new(Default::default);

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn middle(p: Pos) -> V {
    p.map(|v| f64::from(v) + 0.5)
}

impl World {
    /// Кто слышит пару частот из точки `at`: сдвиги до передатчиков, у приёмника аддона — на любом расстоянии.
    fn heard(&self, pair: &Pair, at: V, own: bool, range: f64) -> Vec<V> {
        let far = |d: &V| d.iter().map(|x| x * x).sum::<f64>() < range * range;
        self.speakers
            .values()
            .filter(|s| s.pairs.contains(pair))
            .map(|s| [0, 1, 2].map(|k| s.at[k] - at[k]))
            .filter(|d| own || far(d))
            .collect()
    }
}

/// Блок в `pos` передаёт эти частоты; звать каждый тик, пока передаёт. Пустой список — замолчал.
pub fn speak(dim: &str, pos: Pos, pairs: Vec<Pair>) {
    let mut all = lock(&WORLDS);
    let w = all.entry(dim.to_owned()).or_default();
    if pairs.is_empty() {
        w.speakers.remove(&pos);
        return;
    }
    let seen = w.tick;
    let s = w.speakers.entry(pos).or_insert_with(|| Speaker { at: middle(pos), pairs: Vec::new(), seen });
    (s.pairs, s.seen) = (pairs, seen);
}

/// Что слышит приёмник аддона в `pos`.
pub fn sources(dim: &str, pos: Pos) -> Vec<Source> {
    lock(&WORLDS).get(dim).and_then(|w| w.ears.get(&pos)).map_or_else(Vec::new, |e| e.sources.clone())
}

/// Повернуть вектор мира в оси тела: обратный поворот кватерниона `[x, y, z, w]`.
fn inward(q: [f64; 4], v: V) -> V {
    crate::anchor::turned(crate::anchor::inverse(q), v)
}

fn tick(host: &mut dyn ServerHost, b: &mut Bodies<'_>) {
    let mut turned = Vec::new();
    {
        let mut all = lock(&WORLDS);
        let Some(w) = all.get_mut(b.dimension) else { return };
        w.tick += 1;
        let now = w.tick;
        w.speakers.retain(|_, s| now - s.seen <= 2);
        w.ears.retain(|_, e| now - e.seen <= 2);
        for (pos, s) in &mut w.speakers {
            s.at = b.at(*pos).and_then(|id| b.to_world(id, middle(*pos))).unwrap_or(middle(*pos));
        }
        let silent = w.speakers.is_empty();
        let range = links::range();
        let mut found = Vec::new();
        for (pos, e) in &w.ears {
            if silent || !w.speakers.values().any(|s| s.pairs.contains(&e.pair)) {
                if e.on || !e.sources.is_empty() {
                    found.push((*pos, Vec::new()));
                }
                continue;
            }
            let body = b.at(*pos);
            let at = body.and_then(|id| b.to_world(id, middle(*pos))).unwrap_or(middle(*pos));
            let mut from = w.heard(&e.pair, at, e.own, range);
            if e.own && let Some(q) = body.and_then(|id| b.rotation(id)) {
                from.iter_mut().for_each(|v| *v = inward(q, *v));
            }
            found.push((*pos, from));
        }
        for (pos, from) in found {
            let Some(e) = w.ears.get_mut(&pos) else { continue };
            if e.own {
                e.sources = from.into_iter().map(|offset| Source { offset, power: FULL }).collect();
            } else if e.on == from.is_empty() {
                e.on = !e.on;
                turned.push((pos, e.state, e.facing));
            }
        }
    }
    for (pos, state, facing) in turned {
        let _ = b.level.update_neighbors(host, pos, state, NeighbourUpdate::Neighbours);
        // Связь питает и блок, на котором стоит, и его соседей.
        let n = links_normal(opposite(facing));
        let base = [0, 1, 2].map(|k| pos[k] + n[k]);
        if let Some(s) = b.level.block_state(&*host, base) {
            let _ = b.level.update_neighbors(host, base, s, NeighbourUpdate::Neighbours);
        }
    }
}

fn links_normal(d: Direction) -> Pos {
    crate::link_receivers::normal(d)
}

struct Hearing;

#[mod_api::horizon_part]
impl BlockPart for Hearing {}

#[mod_api::horizon_part]
impl BlockEntityPart for Hearing {
    fn block_entity_tick_post(&self, host: &mut dyn ServerHost, e: &mut BlockEntityTickPostEvent<'_>) {
        let dim = host.dimension().to_owned();
        let Some(pos) = e.entity.position(&*host) else { return };
        let known = {
            let mut all = lock(&WORLDS);
            let Some(w) = all.get_mut(&dim) else { return };
            // Никто не передаёт — приёмнику нечего слушать.
            if w.speakers.is_empty() && w.ears.is_empty() {
                return;
            }
            let now = w.tick;
            w.ears.get_mut(&pos).filter(|ear| ear.state == e.state).map(|ear| {
                ear.seen = now;
                ear.tag.clone()
            })
        };
        let Some(tag) = e.entity.data(&*host).and_then(|d| d.get(&FREQ.into()).cloned()) else { return };
        if known.as_ref() == Some(&tag) {
            return;
        }
        let Some(text) = host.block_state_string(e.state) else { return };
        let state = State::new(&text);
        let own = state.id() != LINK;
        let Some(facing) = state.facing() else { return };
        if !own && !state.is("receiver") {
            // Стал передатчиком: physblock сам известил соседей.
            if let Some(w) = lock(&WORLDS).get_mut(&dim) {
                w.ears.remove(&pos);
            }
            return;
        }
        let mut all = lock(&WORLDS);
        let Some(w) = all.get_mut(&dim) else { return };
        let (pair, seen) = (of_link(&tag), w.tick);
        let ear = w.ears.entry(pos).or_insert_with(|| Ear { tag: Tag::Byte(0), pair: Pair::default(), state: e.state, facing, own, on: false, sources: Vec::new(), seen });
        (ear.tag, ear.pair, ear.state, ear.facing, ear.own, ear.seen) = (tag, pair, e.state, facing, own, seen);
    }
}

/// Кому достаётся сигнал услышавшего приёмника: всем соседям, а насквозь — только опоре.
fn reaches(facing: Direction, face: Direction, direct: bool) -> bool {
    !direct || face == opposite(facing)
}

struct Lamp;

#[mod_api::horizon_part]
impl BlockPart for Lamp {
    fn block_signal(&self, _: &dyn LevelHost, e: &mut BlockSignalEvent) {
        let all = lock(&WORLDS);
        let Some(ear) = all.get(e.dimension.key().id()).and_then(|w| w.ears.get(&[e.pos.x, e.pos.y, e.pos.z])) else { return };
        if ear.on && !ear.own && reaches(ear.facing, e.face, e.direct) {
            e.signal = e.signal.max(FULL);
        }
    }
}

pub fn register(r: &mut dyn Registrar, receivers: &[&str]) {
    let link: BlockKey = r.block_key(LINK);
    r.block_part(link, Lamp);
    for id in receivers.iter().copied().chain([LINK]) {
        let key = r.block_key(id);
        r.block_entity_part_on_block(key, Hearing);
    }
    bodies::on_tick(tick);
}

pub fn unload(dim: &str) {
    lock(&WORLDS).remove(dim);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn freq(item: &str, color: Option<i32>) -> Freq {
        Freq { item: item.into(), color }
    }

    fn stack(id: &str, dye: Option<Tag>) -> Compound {
        let mut c = Compound::new();
        c.insert("id".into(), Tag::String(id.into()));
        if let Some(d) = dye {
            c.insert("components".into(), Tag::Compound(Compound::from_iter([("minecraft:dyed_color".into(), d)])));
        }
        c
    }

    #[test]
    fn stacks_and_links_give_the_same_frequency() {
        assert_eq!(of_stack(&stack("minecraft:stick", None)), freq("minecraft:stick", None));
        assert_eq!(of_stack(&stack("minecraft:leather_boots", Some(Tag::Int(7)))), freq("minecraft:leather_boots", Some(7)));
        let rgb = Tag::Compound(Compound::from_iter([("rgb".into(), Tag::Int(7))]));
        assert_eq!(of_stack(&stack("minecraft:leather_boots", Some(rgb))), freq("minecraft:leather_boots", Some(7)));
        assert_eq!(of_stack(&stack("minecraft:air", None)), Freq::default());
        assert_eq!(of_stack(&Compound::new()), Freq::default());
        let mut dyed = Compound::new();
        dyed.insert("Item".into(), Tag::String("minecraft:leather_boots".into()));
        dyed.insert("Color".into(), Tag::Int(7));
        let saved = Tag::List(vec![Tag::Compound(dyed), Tag::Compound(Compound::new())]);
        assert_eq!(of_link(&saved), [freq("minecraft:leather_boots", Some(7)), Freq::default()]);
        assert_eq!(of_link(&Tag::Byte(0)), Pair::default());
    }

    #[test]
    fn hears_only_its_frequency_and_only_near() {
        let (a, b) = ([freq("a", None), freq("b", None)], [freq("b", None), freq("a", None)]);
        let mut w = World::default();
        w.speakers.insert([0; 3], Speaker { at: [10.0, 0.0, 0.0], pairs: vec![a.clone()], seen: 0 });
        assert_eq!(w.heard(&a, [0.0; 3], false, 256.0), vec![[10.0, 0.0, 0.0]]);
        assert!(w.heard(&b, [0.0; 3], false, 256.0).is_empty(), "порядок половин важен");
        assert!(w.heard(&a, [500.0, 0.0, 0.0], false, 256.0).is_empty());
        // Приёмник аддона проверяет предел сам.
        assert_eq!(w.heard(&a, [500.0, 0.0, 0.0], true, 256.0).len(), 1);
    }

    #[test]
    fn strong_signal_goes_only_into_the_support() {
        use Direction::*;
        assert!(reaches(Up, North, false) && reaches(Up, Down, true));
        assert!(!reaches(Up, Up, true) && !reaches(Up, North, true));
    }

    #[test]
    fn silence_removes_the_speaker() {
        let dim = "test:transmit";
        speak(dim, [1, 2, 3], vec![Pair::default()]);
        assert_eq!(lock(&WORLDS)[dim].speakers[&[1, 2, 3]].at, [1.5, 2.5, 3.5]);
        speak(dim, [1, 2, 3], Vec::new());
        assert!(lock(&WORLDS)[dim].speakers.is_empty());
        unload(dim);
    }
}
