//! Соединяющий клей: слизью по двум постройкам — они сходятся и становятся одной.
//! Поведение — как у `MergingGlueBlock(Entity)`, `MergingGlueItemHandler`, `MergingGlueRenderer`
//! Create Simulated (MIT), `THIRD_PARTY_NOTICES.md`.

use crate::spring::{RED, SIDES, LIME, add, aimed, distance, face_of, frame, index, middle, next, side_of, step, sub};
use mod_api::*;
use physblock::api::bodies::{self, Bodies};
use physblock::api::contraptions::BlockRules;
use physblock::api::{State, clicks, opposite, replaceable};
use std::sync::{Mutex, MutexGuard, OnceLock};

const ID: &str = "physblock_aeronautics:merging_glue";
const SLIME: &str = "minecraft:slime_ball";
const RANGE: f64 = 4.0;
/// `DURATION`, `WAIT_ASSEMBLE`: сходятся, ждут, потом снимается клей и блоки сливаются.
const PULL: i32 = 10;
const UNGLUE: i32 = 12;
const MERGE: i32 = 15;
const ORANGE: u32 = 0xFF_9B4C;

type Pos = [i32; 3];

#[derive(PayloadCodec)]
struct Place {
    ax: i32,
    ay: i32,
    az: i32,
    bx: i32,
    by: i32,
    bz: i32,
    face_a: i32,
    face_b: i32,
    off_hand: bool,
}

/// Одна склейка. `child` — лёгкая постройка, она и едет.
struct Bond {
    dim: String,
    cells: [Pos; 2],
    faces: [Direction; 2],
    turn: [f64; 4],
    age: i32,
}

static TO_SERVER: OnceLock<ToServer<Place>> = OnceLock::new();
static OUTBOX: Mutex<Vec<Place>> = Mutex::new(Vec::new());
static INBOX: Mutex<Vec<(PlayerRef, Place)>> = Mutex::new(Vec::new());
static BONDS: Mutex<Vec<Bond>> = Mutex::new(Vec::new());
static DUST: OnceLock<ParticleKey> = OnceLock::new();
static LINK: Mutex<Option<(Pos, Direction)>> = Mutex::new(None);
static AIM: Mutex<Option<(Pos, Direction, bool)>> = Mutex::new(None);

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn say(key: &str, color: u32) -> Text {
    let mut style = text::TextStyle::default();
    style.color = Some(format!("#{color:06x}"));
    Text::translate(format!("simulated.merging_glue.{key}"), Vec::new()).with_style(style)
}

pub fn register(r: &mut dyn Registrar) {
    let kind = r.block_entity_type(ID).blocks(&[ID]).build();
    let _ = r.block_entity_part(&kind, Part);
    let item = r.item_key(SLIME);
    r.item_part(item, Slime);
    let _ = DUST.set(r.particle_key("minecraft:dust"));
    BlockRules::new().brittle().immovable().attached_to(|s, side| s.facing().map(opposite) == Some(side)).register(ID);
    clicks::item(SLIME);
    let mut payloads = r.payload_handlers();
    let mut view = payloads.registrar("1");
    let token = view.play_to_server_typed::<Place>(PayloadId("physblock_aeronautics:merging_glue".into()), |msg, cx| {
        let player = cx.player().map_err(|e| format!("{e:?}"))?;
        lock(&INBOX).push((player, msg));
        Ok(())
    });
    let _ = TO_SERVER.set(token);
    bodies::on_tick(tick);
}

// ───────────────────────── сервер ─────────────────────────

fn is_glue(host: &dyn Host, level: LevelRef, p: Pos) -> bool {
    level.block_state(host, p).and_then(|s| host.block_state_string(s)).is_some_and(|s| State::new(&s).id() == ID)
}

/// Точка грани, к которой прилип клей (`getCenter`).
fn root(p: Pos, facing: Direction) -> [f64; 3] {
    add(middle(p), step(facing).map(f64::from), -0.5)
}

fn quarter(k: usize) -> [f64; 4] {
    let half = k as f64 * std::f64::consts::FRAC_PI_4;
    [0.0, half.sin(), 0.0, half.cos()]
}

/// Поворот постройки `b` в сетке постройки `a` (`startControlling`): `now` — нынешний.
fn turn(now: [f64; 4], a: Direction, b: Direction) -> [f64; 4] {
    let all = (0..4).map(quarter);
    if step(a)[1] != 0 {
        // Крышка к дну: ближайшая четверть оборота.
        let fit = |q: &[f64; 4]| (0..4).map(|i| q[i] * now[i]).sum::<f64>().abs();
        return all.max_by(|p, q| fit(p).total_cmp(&fit(q))).unwrap_or(now);
    }
    // Бок к боку: грани смотрят друг на друга.
    let (na, nb) = (step(a), step(b));
    (0..4)
        .find(|k| (0..*k).fold(nb, |v, _| [v[2], v[1], -v[0]]) == na.map(|v| -v))
        .map_or(now, quarter)
}

/// Сопряжённый `a`, умноженный на `b`.
fn between(a: [f64; 4], b: [f64; 4]) -> [f64; 4] {
    let ([x, y, z, w], [p, q, r, s]) = ([-a[0], -a[1], -a[2], a[3]], b);
    [w * p + x * s + y * r - z * q, w * q - x * r + y * s + z * p, w * r + x * q - y * p + z * s, w * s - x * p - y * q - z * r]
}

fn place(host: &mut dyn ServerHost, b: &Bodies<'_>, player: PlayerRef, m: &Place) -> Option<()> {
    let side = |i: i32| usize::try_from(i).ok().and_then(|i| SIDES.get(i)).copied();
    let mut ends = [([m.ax, m.ay, m.az], side(m.face_a)?), ([m.bx, m.by, m.bz], side(m.face_b)?)];
    let hand = if m.off_hand { Hand::Off } else { Hand::Main };
    let living = LivingRef::new(player.entity());
    let stack = living.hand_item(&*host, hand).filter(|s| s.item().id(&*host).as_str() == SLIME)?;
    let own = ends.map(|(p, _)| b.at(p));
    let (one, two) = (own[0]?, own[1]?);
    let at = [0, 1].map(|i| b.to_world(own[i].unwrap_or(0), middle(ends[i].0)));
    let eye = player.entity().eye_position(&*host)?;
    if one == two || distance(at[0]?, at[1]?) > RANGE + 1.0 || distance(eye, at[1]?) > 9.5 || bad_faces(ends[0].1, ends[1].1).is_some() {
        return None;
    }
    // Главная — тяжёлая: лёгкая постройка вливается в неё.
    if b.mass(one) < b.mass(two) {
        ends.swap(0, 1);
    }
    let cells = ends.map(|(p, d)| next(p, d));
    for ((support, face), p) in ends.into_iter().zip(cells) {
        let free = b.level.block_state(&*host, p).and_then(|s| host.block_state_string(s)).is_some_and(|s| replaceable(State::new(&s).id()));
        if !free || b.level.block_face_sturdy(&*host, support, face_of(face), SupportType::Center) != Some(true) {
            return None;
        }
    }
    let now = between(b.rotation(b.at(ends[0].0)?)?, b.rotation(b.at(ends[1].0)?)?);
    let faces = ends.map(|e| e.1);
    for i in 0..2 {
        let id = host.block_state_id(&format!("{ID}[facing={}]", crate::velocity_sensor::name(faces[i])))?;
        b.level.set_block(host, cells[i], id, BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS).ok()?;
        if i == 0
            && let Some(be) = host.block_entity(b.level, cells[0])
        {
            let mut nbt = Compound::default();
            for (k, v) in GOAL.iter().zip(cells[1]) {
                nbt.insert((*k).into(), Tag::Int(v));
            }
            let _ = be.merge_data(host, nbt);
            host.block_entity_sync(cells[0]);
        }
    }
    let _ = b.level.play_sound(host, "minecraft:block.slime_block.place", at[1]?, SoundSource::Blocks, 1.0, 0.8);
    lock(&BONDS).push(Bond { dim: b.dimension.to_owned(), cells, faces, turn: turn(now, faces[0], faces[1]), age: 0 });
    if !player.abilities(&*host).is_some_and(|a| a.instabuild) {
        let _ = living.set_hand_item(host, hand, stack.shrink(1));
    }
    Some(())
}

/// Доля остатка пути на этом тике: весь путь идёт по пятой степени времени.
fn share(age: i32) -> f64 {
    let f = |t: i32| (f64::from(t) / f64::from(PULL)).min(1.0).powi(5);
    if age + 1 >= PULL { 1.0 } else { (f(age + 1) - f(age)) / (1.0 - f(age)) }
}

fn tick(host: &mut dyn ServerHost, b: &mut Bodies<'_>) {
    let mine: Vec<_> = lock(&INBOX).extract_if(.., |(p, _)| p.level(&*host).is_none_or(|l| l == b.level)).collect();
    for (player, m) in mine {
        let _ = place(host, b, player, &m);
    }
    let dim = b.dimension.to_owned();
    let list: Vec<Bond> = lock(&BONDS).extract_if(.., |x| x.dim == dim).collect();
    for mut x in list {
        // Клей висит на соседнем с ним блоке: по нему и узнаётся постройка.
        let hold = [0, 1].map(|i| next(x.cells[i], opposite(x.faces[i])));
        let ends = [0, 1].map(|i| root(x.cells[i], x.faces[i]));
        let (Some(parent), Some(child)) = (b.at(hold[0]), b.at(hold[1])) else { continue };
        if parent == child {
            continue;
        }
        let glued = x.cells.map(|p| is_glue(&*host, b.level, p));
        if x.age > 3 && x.age <= UNGLUE && glued != [true; 2] {
            unglue(host, b.level, x.cells);
            continue;
        }
        b.draw_together(child, parent, ends[1], ends[0], x.turn, share(x.age));
        x.age += 1;
        if x.age == UNGLUE + 1 {
            unglue(host, b.level, x.cells);
        }
        if x.age >= MERGE {
            b.merge(host, child, parent, ends[1], ends[0], x.turn);
            continue;
        }
        lock(&BONDS).push(x);
    }
}

fn unglue(host: &mut dyn ServerHost, level: LevelRef, cells: [Pos; 2]) {
    for p in cells {
        if is_glue(&*host, level, p) {
            let _ = level.destroy_block(host, p, false, None, false);
        }
    }
}

const GOAL: [&str; 3] = ["PartnerX", "PartnerY", "PartnerZ"];

struct Part;

#[horizon_part]
impl BlockPart for Part {}

#[horizon_part]
impl BlockEntityPart for Part {
    fn block_entity_ticks(&self, _: &dyn Host, e: &mut BlockEntityTicksEvent<'_>) {
        e.ticks = true;
    }

    /// Клей без склейки (мир перезапущен, постройка сломана) отваливается.
    fn block_entity_tick(&self, host: &mut dyn ServerHost, e: &mut BlockEntityTickEvent<'_>) {
        *e.reply = BlockEntityTickReply::Unchanged;
        let dim = host.dimension().to_owned();
        if lock(&BONDS).iter().any(|x| x.dim == dim && x.cells.contains(&e.pos)) {
            return;
        }
        if let Some(level) = host.level(&dim) {
            let _ = level.destroy_block(host, e.pos, false, None, false);
        }
    }

    fn block_entity_update_tag(&self, e: &mut BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        let mut out = Compound::default();
        for k in GOAL {
            out.insert(k.into(), e.entity.nbt.get(&k.into())?.clone());
        }
        Some(out)
    }

    fn block_entity_render_bounding_box(&self, _: &dyn ClientHost, e: &mut BlockEntityRenderBoundingBoxEvent<'_>) {
        *e.bounds = [-6.0, -6.0, -6.0, 7.0, 7.0, 7.0];
    }

    fn block_entity_submit(&self, host: &dyn ClientHost, e: &mut BlockEntitySubmitEvent<'_>) {
        let int = |k: &str| if let Some(Tag::Int(v)) = e.entity.nbt.get(&k.into()) { Some(*v) } else { None };
        let (Some(x), Some(y), Some(z)) = (int(GOAL[0]), int(GOAL[1]), int(GOAL[2])) else { return };
        let partner = [x, y, z];
        let Some(level) = host.local_player().and_then(|p| p.entity().level(host)) else { return };
        let facing = |s: Option<String>| s.filter(|s| State::new(s).id() == ID).and_then(|s| State::new(&s).facing());
        let own = facing(host.block_state_string(e.state));
        let other = facing(level.block_state(host, partner).and_then(|s| host.block_state_string(s)));
        let (Some(fa), Some(fb)) = (own, other) else { return };
        let partial = e.draw.partial();
        let (mine, theirs) = (frame(e.pos, partial), frame(partner, partial));
        let inward = |v: [f64; 3]| [0, 1, 2].map(|i| (0..3).map(|k| v[k] * mine[i][k]).sum::<f64>());
        let turned = |v: [f64; 3]| inward((0..3).fold([0.0; 3], |sum, i| add(sum, theirs[i], v[i])));
        // `getClockWise` у своего и `getCounterClockWise` у чужого; стоящим — общие оси.
        let flat = step(fa)[1] == 0;
        let right = |d: Direction, sign: f64| if flat { let n = step(d).map(f64::from); [-n[2] * sign, 0.0, n[0] * sign] } else { [0.0, 0.0, -1.0] };
        let up = if flat { [0.0, 1.0, 0.0] } else { [1.0, 0.0, 0.0] };
        let (ra, rb, ub) = (right(fa, 1.0), turned(right(fb, -1.0)), turned(up));
        let start = root(e.pos, fa);
        // У грани клетка уже чужая: середину берём чуть внутри своей.
        let inside = |p: Pos, f: Direction| add(middle(p), step(f).map(f64::from), -0.49);
        let to = inward(sub(bodies::shown_frame(inside(partner, fb), partial), bodies::shown_frame(inside(e.pos, fa), partial)));
        let from = sub(start, e.pos.map(f64::from));
        let d = &mut *e.draw;
        d.still();
        for [a, b] in [[[0.25, 0.25], [0.45, 0.3]], [[0.6, 0.6], [0.65, 0.7]]] {
            let shift = |v: [f64; 2]| v.map(|x: f64| (x - 0.5) * 0.75);
            let (a, b) = (shift(a), shift(b));
            let one = add(add(from, ra, a[0]), up, a[1]);
            let two = add(add(add(from, to, 1.0), rb, b[0]), ub, b[1]);
            for (va, vb) in [(up, ub), (ra, rb)] {
                let c = [add(one, va, -0.5), add(one, va, 0.5), add(two, vb, 0.5), add(two, vb, -0.5)].map(|p| p.map(|v| v as f32));
                d.quad("simulated:block/merging_glue/strand", c, [0.0, 0.0, 16.0, 16.0], 0xFF_FFFF);
                d.quad("simulated:block/merging_glue/strand", [c[3], c[2], c[1], c[0]], [16.0, 0.0, 0.0, 16.0], 0xFF_FFFF);
            }
        }
    }
}

// ───────────────────────── предмет ─────────────────────────

fn bad_faces(a: Direction, b: Direction) -> Option<&'static str> {
    if (step(a)[1] == 0) != (step(b)[1] == 0) {
        return Some("invalid_directions.horizontal_vertical");
    }
    match (a, b) {
        (Direction::Up, Direction::Up) => Some("invalid_directions.up_up"),
        (Direction::Down, Direction::Down) => Some("invalid_directions.down_down"),
        _ => None,
    }
}

fn problem(host: &dyn ClientHost, first: Option<(Pos, Direction)>, support: Pos, face: Direction) -> Option<&'static str> {
    let level = host.local_player()?.entity().level(host)?;
    let Some(body) = bodies::shown_body(support) else { return Some("only_between_sub_levels") };
    let cell = next(support, face);
    if let Some((p, d)) = first {
        if distance(bodies::shown(middle(p)), bodies::shown(middle(support))) > RANGE {
            return Some("out_of_range");
        }
        if next(p, d) == cell {
            return Some("same_block");
        }
    }
    // Соседний чанк участка клиенту не присылают: занято ли там, решит сервер.
    if !level.block_state(host, cell).and_then(|s| host.block_state_string(s)).is_none_or(|s| replaceable(State::new(&s).id())) {
        return Some("block_exists");
    }
    if let Some((p, d)) = first {
        if let Some(why) = bad_faces(d, face) {
            return Some(why);
        }
        if bodies::shown_body(p) == Some(body) {
            return Some("same_sub_level");
        }
    }
    (level.block_face_sturdy(host, support, face_of(face), SupportType::Center) != Some(true)).then_some("not_enough_support")
}

fn forget(host: &mut dyn ClientHost) {
    if lock(&LINK).take().is_some() {
        let _ = host.show_action_bar(say("connection_terminated", ORANGE));
    }
}

struct Slime;

#[horizon_part]
impl ItemPart for Slime {
    fn use_on(&self, host: HostSide, e: &mut UseOnEvent<'_>) -> Option<InteractionResult> {
        let HostSide::Client(host) = host else { return None };
        if host.local_player()?.entity().is_shift_key_down(&*host).unwrap_or(false) {
            forget(host);
            return None;
        }
        let face = side_of(e.face)?;
        let first = *lock(&LINK);
        if let Some(why) = problem(&*host, first, e.pos, face) {
            let _ = host.show_action_bar(say(why, RED));
            return None;
        }
        let Some(first) = first else {
            *lock(&LINK) = Some((e.pos, face));
            return Some(InteractionResult::Success);
        };
        *lock(&LINK) = None;
        let ([ax, ay, az], [bx, by, bz]) = (first.0, e.pos);
        lock(&OUTBOX).push(Place { ax, ay, az, bx, by, bz, face_a: index(first.1), face_b: index(face), off_hand: matches!(e.hand, Hand::Off) });
        Some(InteractionResult::Success)
    }

    fn use_item(&self, host: HostSide, _: &mut UseItemEvent<'_>) -> Option<InteractionResult> {
        if let HostSide::Client(host) = host
            && host.local_player()?.entity().is_shift_key_down(&*host).unwrap_or(false)
        {
            forget(host);
        }
        None
    }
}

pub fn client_tick(host: &mut dyn ClientHost) {
    let out = std::mem::take(&mut *lock(&OUTBOX));
    if let Some(token) = TO_SERVER.get() {
        for m in out {
            let _ = token.send(host, &m);
        }
    }
    *lock(&AIM) = None;
    let Some(first) = *lock(&LINK) else { return };
    let holds = host.local_player().is_some_and(|p| {
        let living = LivingRef::new(p.entity());
        [Hand::Main, Hand::Off].into_iter().any(|h| living.hand_item(&*host, h).is_some_and(|s| s.item().id(&*host).as_str() == SLIME))
    });
    if !holds {
        forget(host);
        return;
    }
    let Some((support, face)) = aimed(&*host).filter(|(p, _)| bodies::shown_body(*p).is_some()) else { return };
    let good = problem(&*host, Some(first), support, face).is_none();
    *lock(&AIM) = Some((support, face, good));
    let edge = |p: Pos, d: Direction| bodies::shown(add(middle(p), step(d).map(f64::from), 0.49));
    let (from, to) = (edge(first.0, first.1), edge(support, face));
    let rgb = if good { [158.0, 222.0, 115.0] } else { [255.0, 113.0, 113.0] }.map(|v: f32| v / 255.0);
    let rand = crate::gas_fx::rand;
    let at = add(from, sub(to, from), rand() * 0.8 + 0.1).map(|v| v + 0.8 * (rand() * 0.5 - 0.25));
    if let Some(dust) = DUST.get() {
        let _ = host.add_particle(&ParticleOptions::dust(*dust, rgb, 1.0), at, [0.0; 3]);
    }
}

/// Рамки на выбранных гранях.
pub fn render(e: &mut SubmitCustomGeometryEvent<'_>, partial: f32) {
    let Some(first) = *lock(&LINK) else { return };
    let aim = *lock(&AIM);
    let mut lines = Vec::new();
    for (support, face, good) in [Some((first.0, first.1, true)), aim].into_iter().flatten() {
        let n = step(face).map(f64::from);
        let axes = frame(support, partial);
        let zero = bodies::shown_frame(middle(support), partial);
        let corner = |bits: usize| {
            let p = [0, 1, 2].map(|i| if n[i] != 0.0 { n[i] * 0.52 } else if bits >> i & 1 == 1 { 0.4 } else { -0.4 });
            (0..3).fold(zero, |sum, i| add(sum, axes[i], p[i]))
        };
        for bits in 0..8 {
            for i in (0..3).filter(|i| bits >> i & 1 == 0 && n[*i] == 0.0) {
                lines.push(WorldLine::new(corner(bits), corner(bits | 1 << i), 0xFF00_0000 | if good { LIME } else { RED }, 4.0, WorldDepth::Tested));
            }
        }
    }
    let _ = e.draw.lines(&lines);
}

pub fn unload(dim: &str) {
    lock(&BONDS).retain(|b| b.dim != dim);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn faces_must_be_able_to_meet() {
        assert_eq!(bad_faces(Direction::Up, Direction::Up), Some("invalid_directions.up_up"));
        assert_eq!(bad_faces(Direction::Up, Direction::North), Some("invalid_directions.horizontal_vertical"));
        assert_eq!(bad_faces(Direction::Up, Direction::Down), None);
        assert_eq!(bad_faces(Direction::East, Direction::North), None);
    }

    #[test]
    fn side_faces_turn_to_each_other() {
        let still = quarter(0);
        assert_eq!(turn(still, Direction::East, Direction::West), quarter(0));
        assert_eq!(turn(still, Direction::East, Direction::East), quarter(2));
        // Южная грань четвертью оборота вокруг +y приходит на восток.
        assert_eq!(turn(still, Direction::West, Direction::South), quarter(1));
        // Крышка к дну: ближайшая четверть.
        let half = 50f64.to_radians() / 2.0;
        assert_eq!(turn([0.0, half.sin(), 0.0, half.cos()], Direction::Up, Direction::Down), quarter(1));
    }

    #[test]
    fn relative_turn_and_full_way() {
        let q = between(quarter(1), quarter(3));
        assert!((0..4).all(|i| (q[i] - quarter(2)[i]).abs() < 1e-9), "{q:?}");
        let left = (0..PULL).fold(1.0, |rest, t| rest * (1.0 - share(t)));
        assert!(left.abs() < 1e-9 && share(0) < 0.01);
    }
}
