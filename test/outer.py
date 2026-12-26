import pathlib
def sub(path,*pairs):
    p=pathlib.Path(path); s=p.read_text()
    for a,b in pairs:
        assert s.count(a)==1,(path,s.count(a),a[:80]); s=s.replace(a,b)
    p.write_text(s)

sub('src/kinetics.rs',
("/// Передача между соседями: скорость `b` = скорость `a` × ответ. None — не связаны.\npub fn link(pa: IVec3, a: &Node, pb: IVec3, b: &Node) -> Option<f64> {\n    let d = pb - pa;\n",
"""/// Наружная шестерня блока аддона — второй узел той же клетки, под ключом «клетка + OUTER».
/// Столько по высоте не бывает ни в мире, ни на участке тела.
pub(crate) const OUTER: IVec3 = IVec3::new(0, 1 << 24, 0);

/// Наружная ли это шестерня.
pub(crate) fn is_outer(p: IVec3) -> bool {
    p.y >= OUTER.y / 2
}

/// Клетка узла.
pub(crate) fn cell_of(p: IVec3) -> IVec3 {
    if is_outer(p) { p - OUTER } else { p }
}

/// Наружная шестерня блока, если она у него есть.
pub(crate) fn outer_node(n: &Node) -> Option<Node> {
    let Kind::Addon(a) = n.kind else { return None };
    Some(Node { kind: Kind::Addon(a.outer()?), ..*n })
}

/// Добавить блокам их наружные шестерни.
pub(crate) fn add_outer(nodes: &mut HashMap<IVec3, Node>) {
    let more: Vec<_> = nodes.iter().filter_map(|(p, n)| Some((*p + OUTER, outer_node(n)?))).collect();
    nodes.extend(more);
}

/// Передача между соседями: скорость `b` = скорость `a` × ответ. None — не связаны.
pub fn link(pa: IVec3, a: &Node, pb: IVec3, b: &Node) -> Option<f64> {
    if pa.y.abs_diff(pb.y) == OUTER.y as u32 && cell_of(pa) == cell_of(pb) {
        let Kind::Addon(k) = a.kind else { return None };
        let r = k.gear().filter(|r| *r != 0.0)?;
        return Some(if is_outer(pb) { r } else { 1.0 / r });
    }
    let (pa, pb) = (cell_of(pa), cell_of(pb));
    let d = pb - pa;
"""),
("                left = nodes.iter().filter(|(p, _)| !broken.contains(p))","                left = nodes.iter().filter(|(p, _)| !broken.contains(p))"),
("                broken.push(pos);\n                left = nodes.iter().filter(|(p, _)| !broken.contains(p))","                // Блок ломается целиком, с наружной шестернёй.\n                broken.push(cell_of(pos));\n                left = nodes.iter().filter(|(p, _)| !broken.contains(&cell_of(**p)))"),
("        let mut p = Propagator { nodes: current,","        let outer = current.keys().any(|p| is_outer(*p));\n        let mut p = Propagator { outer, nodes: current,"),
("struct Propagator<'a> {\n","struct Propagator<'a> {\n    /// Есть ли в сетях наружные шестерни: без них вторые узлы клеток не ищутся.\n    outer: bool,\n"),
("        let d = *self.parent.get(&p)? - p;\n","        let d = cell_of(*self.parent.get(&p)?) - cell_of(p);\n"),
("        let mut out = Vec::new();\n        for dx in -1..=1 {\n            for dy in -1..=1 {\n                for dz in -1..=1 {\n                    let q = p + IVec3::new(dx, dy, dz);\n                    if q != p && self.active.contains(&q) {\n                        out.push(q);\n                    }\n",
"        let mut out = Vec::new();\n        let cell = cell_of(p);\n        for dx in -1..=1 {\n            for dy in -1..=1 {\n                for dz in -1..=1 {\n                    let q = cell + IVec3::new(dx, dy, dz);\n                    if q != p && self.active.contains(&q) {\n                        out.push(q);\n                    }\n                    if self.outer && q + OUTER != p && self.active.contains(&(q + OUTER)) {\n                        out.push(q + OUTER);\n                    }\n"),
("        let (a, b, d) = (&self.nodes[&p], &self.nodes[&q], q - p);\n        if d.abs().max_element() > 1 {",
"        let (a, b, d) = (&self.nodes[&p], &self.nodes[&q], cell_of(q) - cell_of(p));\n        if d == IVec3::ZERO {\n            let r = link(p, a, q, b)?;\n            // Вал, которому шестерня дала бы скорость выше предельной, расцепляется с ней.\n            let wheel = if is_outer(p) { s } else { self.speed.get(&q).copied().unwrap_or(0.0) };\n            let shaft = if is_outer(p) { s * r } else { wheel / r };\n            return (shaft.abs() <= max_rpm() + 1e-6).then_some((s * r, s * r));\n        }\n        if d.abs().max_element() > 1 {"),
("    if !helped(held) || !(helped(target.kind) || pump) {","    // Блок с наружной шестернёй ведёт себя так же.\n    let outer = outer_node(target);\n    let pump = pump || outer.is_some();\n    let target = outer.as_ref().unwrap_or(target);\n    if !helped(held) || !(helped(target.kind) || pump) {"),
)
s=pathlib.Path('src/api/kinetics.rs')
sub('src/api/kinetics.rs',
("    cog: bool,\n    when: Option","    cog: bool,\n    outer: bool,\n    when: Option"),
("speed: 1.0, cog: false, when: None }","speed: 1.0, cog: false, outer: false, when: None }"),
("    /// Рисовать, только когда это верно для состояния блока.","    /// Деталь — наружная шестерня ([`KineticBlock::outer_cog`]): крутится с её скоростью.\n    pub fn outer(mut self) -> Part {\n        self.outer = true;\n        self.cog = true;\n        self\n    }\n\n    /// Рисовать, только когда это верно для состояния блока."),
("    shape: OfState<Shape>,\n    cog: Cog,\n    impact: f64,","    shape: OfState<Shape>,\n    cog: Cog,\n    outer: Option<OfState<f32>>,\n    impact: f64,"),
("    pub fn cog(mut self, cog: Cog) -> Self {\n        self.def.cog = cog;\n        self\n    }\n","""    pub fn cog(mut self, cog: Cog) -> Self {
        self.def.cog = cog;
        self
    }

    /// Малая шестерня снаружи, которая крутится отдельно от вала: `ratio` — её скорость
    /// относительно вала, 0 — расцеплены. Вести может и вал, и шестерня; если от шестерни вал
    /// пришлось бы раскрутить выше предельной скорости, они расцепляются. Отношение не из
    /// состояния блока задаёт [`set_outer_ratio`].
    pub fn outer_cog(mut self, ratio: impl Fn(&State<'_>) -> f32 + Send + Sync + 'static) -> Self {
        self.def.outer = Some(Box::new(ratio));
        self
    }
"""),
("    rpm: Option<f32>,\n    impact: Option<f64>,","    rpm: Option<f32>,\n    ratio: Option<f32>,\n    impact: Option<f64>,"),
("/// Сервер: нагрузка блока за 1 об/мин вместо описанной.","""/// Сервер: скорость наружной шестерни относительно вала вместо описанной; 0 — расцепить.
pub fn set_outer_ratio(host: &dyn ServerHost, pos: [i32; 3], ratio: f32) {
    live(host, pos, |l| l.ratio = Some(if ratio.is_finite() { ratio } else { 0.0 }));
}

/// Сервер: скорость наружной шестерни, об/мин.
pub fn outer_speed(host: &dyn ServerHost, pos: [i32; 3]) -> f32 {
    crate::mech::speed_at(host.dimension(), IVec3::from_array(pos) + net::OUTER) as f32
}

/// Клиент: скорость наружной шестерни.
pub fn client_outer_speed(pos: [i32; 3]) -> f32 {
    net::world_speed(IVec3::from_array(pos) + net::OUTER)
}

/// Сервер: нагрузка блока за 1 об/мин вместо описанной."""),
("        if let Some(v) = l.impact {\n            a.impact","        if let (Some(v), Some(_)) = (l.ratio, a.gear) {\n            a.gear = Some(v.to_bits());\n        }\n        if let Some(v) = l.impact {\n            a.impact"),
("    pub(crate) cog: Cog,\n    rpm: u32,","    pub(crate) cog: Cog,\n    /// Скорость наружной шестерни относительно вала; None — её нет.\n    gear: Option<u32>,\n    rpm: u32,"),
("    pub(crate) fn rpm(&self) -> f64 {","""    pub(crate) fn gear(&self) -> Option<f64> {
        self.gear.map(|g| f32::from_bits(g) as f64)
    }

    /// Узел наружной шестерни: только зубья, без нагрузки и мощности.
    pub(crate) fn outer(&self) -> Option<Addon> {
        self.gear?;
        Some(Addon { ends: [0; 2], far: 1f32.to_bits(), cog: Cog::Small, rpm: 0, impact: 0, capacity: 0, ..*self })
    }

    pub(crate) fn rpm(&self) -> f64 {"""),
("        cog: def.cog,\n        rpm: if","        cog: def.cog,\n        gear: def.outer.as_ref().map(|f| f(&view)).map(|r| if r.is_finite() { r } else { 0.0 }.to_bits()),\n        rpm: if"),
("            let phase = net::phase(if part.cog { node.kind } else { Kind::Shaft }, node.axis, cell);\n            crate::create::turn(draw, turn, [0.5; 3], speed * part.speed * 0.3, phase);",
"            let phase = net::phase(if part.cog { node.kind } else { Kind::Shaft }, node.axis, cell);\n            let speed = if part.outer { net::world_speed(cell + net::OUTER) } else { speed };\n            crate::create::turn(draw, turn, [0.5; 3], speed * part.speed * 0.3, phase);"),
("    #[test]\n    fn live_values_replace_declared_until_block_is_gone() {","""    #[test]
    fn outer_cog_turns_apart_from_the_shaft() {
        KineticBlock::new("apitest:outer").shape(|_| Shape::through(Axis::X)).outer_cog(|s| s.number("n").unwrap_or(0) as f32 / 4.0).define();
        let cog = IVec3::Y;
        // Мотор на валу либо на шестерне рядом с наружной.
        let run = |n: u8, rpm: i32, by_shaft: bool| {
            let (middle, motor) = (format!("apitest:outer[n={n}]"), format!("create:creative_motor[facing=east,rpm=p{rpm}]"));
            let mut all = nodes(&[(IVec3::ZERO, &middle), (cog, "create:cogwheel[axis=x]"), (IVec3::X, "create:shaft[axis=x]"), (if by_shaft { IVec3::NEG_X } else { cog - IVec3::X }, &motor)]);
            net::add_outer(&mut all);
            let v = net::solve(&all);
            [IVec3::X, net::OUTER, cog].map(|p| v.get(&p).copied())
        };
        assert_eq!(run(4, 32, true), [Some(32.0), Some(32.0), Some(-32.0)]);
        assert_eq!(run(1, 32, true), [Some(32.0), Some(8.0), Some(-8.0)]);
        assert_eq!(run(1, 32, false), [Some(-128.0), Some(-32.0), Some(32.0)]);
        // 0 — расцеплены, и каждая половина живёт сама.
        assert_eq!(run(0, 32, true), [Some(32.0), None, None]);
        assert_eq!(run(0, 32, false), [None, Some(-32.0), Some(32.0)]);
        // Вал пошёл бы вчетверо быстрее 128: расцепляется, а не ломается.
        assert_eq!(run(1, 128, false), [None, Some(-128.0), Some(128.0)]);
    }

    #[test]
    fn opposed_outer_cog_breaks_whole_block() {
        KineticBlock::new("apitest:outer_pair").shape(|_| Shape::through(Axis::X)).outer_cog(|_| 1.0).define();
        let mut all = nodes(&[
            (IVec3::NEG_X, "create:creative_motor[facing=east,rpm=p32]"),
            (IVec3::new(-1, 1, 0), "create:creative_motor[facing=east,rpm=p32]"),
            (IVec3::Y, "create:cogwheel[axis=x]"),
        ]);
        let known = all.clone();
        all.insert(IVec3::ZERO, net::parse("apitest:outer_pair").unwrap());
        net::add_outer(&mut all);
        let (speeds, _, broken) = net::solve_breaking(&all, &HashMap::new(), &HashMap::new(), &known);
        assert_eq!(broken, [IVec3::ZERO]);
        assert_eq!((speeds.get(&net::OUTER), speeds.get(&IVec3::Y)), (None, Some(&32.0)));
    }

    #[test]
    fn live_values_replace_declared_until_block_is_gone() {"""),
)
sub('src/create.rs',
("    let known = KNOWN.lock()","    kinetics::add_outer(&mut nodes);\n    let known = KNOWN.lock()"),
("    for p in broken {\n        nodes.remove(&p);\n        destroy_kinetic(","    for p in broken {\n        nodes.remove(&p);\n        nodes.remove(&(p + kinetics::OUTER));\n        destroy_kinetic("),
("                if nodes.contains_key(&p) {\n                    on_body.insert(p, (*id, v.local));\n                }","                if nodes.contains_key(&p) {\n                    on_body.insert(p, (*id, v.local));\n                }\n                if nodes.contains_key(&(p + kinetics::OUTER)) {\n                    on_body.insert(p + kinetics::OUTER, (*id, v.local + kinetics::OUTER));\n                }"),
)
sub('docs/addons/kinetics.md',("цепляются и друг за друга, и за шестерни Create.","""цепляются и друг за друга, и за шестерни Create.

`.outer_cog(|state| k)` — малая шестерня снаружи, которая крутится отдельно от вала: в `k` раз быстрее его, 0 —
расцеплены. Вести может и вал, и шестерня. Если от шестерни вал пришлось бы раскрутить выше предельной скорости, они
расцепляются. На ходу отношение меняет `kinetics::set_outer_ratio` (зовите каждый тик), скорость — `outer_speed` на
сервере и `client_outer_speed` на клиенте. Её деталь помечают `Part::along_axis("…").outer()`."""))
