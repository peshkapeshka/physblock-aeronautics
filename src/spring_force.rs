//! Силы пружины, `SpringBlockEntity.sable$physicsTick` Create Simulated (MIT).
//!
//! Числа и условия — оригинала. Отличаются два места, где там всё берётся с начала шага и толстая пружина разгоняет
//! лёгкую постройку до бесконечности. Тяга и выравнивание обоих концов находятся вместе и с учётом того, куда тела
//! уедут за этот шаг, — тем заметнее, чем пружина жёстче для этих масс. А гашение не заходит дальше, чем нужно,
//! чтобы тело остановить.

use crate::spring::{add, cross, dot, sub, unit};

type V = [f64; 3];

const PULL: f64 = 145.0;
const ALIGN: f64 = 20.0;
const DAMPING: f64 = 4.5;
const SPIN_DAMPING: f64 = 2.0;
/// Сильнее этого (рад) за шаг тяга тело не доворачивает: дальше сила, найденная для прежних осей, уже неверна.
const TURN: f64 = 0.25;

/// Неизвестные: импульсы тяги и выравнивания по осям мира.
const N: usize = 6;
type Row = [f64; N];

/// Конец пружины. У стоящего в мире обратные масса и инерция нулевые.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct End {
    /// Виток у основания: здесь действует сила.
    pub at: V,
    /// Середина клетки: к ней тянется другой конец.
    pub middle: V,
    /// Куда смотрит блок.
    pub normal: V,
    pub com: V,
    pub velocity: V,
    pub spin: V,
    pub inverse_mass: f64,
    pub inverse_inertia: [V; 3],
}

/// Импульс в точке [`End::at`] и закрутка.
pub(crate) type Kick = (V, V);

/// Ход центра масс и вращение.
type Motion = (V, V);

impl End {
    fn point(&self, (v, w): Motion, p: V) -> V {
        add(v, cross(w, sub(p, self.com)), 1.0)
    }

    /// Как меняет движение тела удар.
    pub fn answer(&self, (push, twist): Kick) -> Motion {
        let twist = add(cross(sub(self.at, self.com), push), twist, 1.0);
        (push.map(|v| v * self.inverse_mass), self.inverse_inertia.map(|row| dot(row, twist)))
    }

    /// Гашение, `getClampingFactor`: ход и вращение берут его порознь и только если оно их тормозит. Возвращает удар
    /// и движение после него.
    fn brake(&self, (push, twist): Kick) -> (Kick, Motion) {
        let (v, w) = self.answer((push, twist));
        let [f, g] = [(self.velocity, v), (self.spin, w)].map(|(speed, change)| {
            // Больше этой доли скорость уже снова растёт, пусть и в другую сторону.
            let most = -dot(speed, change) / dot(change, change);
            if most > 0.0 { most.min(1.0) } else { 0.0 }
        });
        let arm = cross(sub(self.at, self.com), push);
        let kick = (push.map(|v| v * f), add(twist.map(|v| v * g), arm, g - f));
        (kick, (add(self.velocity, v, f), add(self.spin, w, g)))
    }
}

/// Удары по обоим концам за шаг в `seconds`. `length` — выбранная длина, `scale` — толщина.
pub(crate) fn solve([a, z]: &[End; 2], length: f64, scale: f64, seconds: f64) -> [Kick; 2] {
    let [stiff, align, damp, still] = [PULL, ALIGN, DAMPING, SPIN_DAMPING].map(|k| k * scale * seconds);
    let far = z.normal.map(|v| -v);
    let along = add(a.normal, far, 1.0).map(|v| v / 2.0);
    let axis = unit(along);
    let half = (length - 0.75) / 2.0;
    let wish = add(sub(z.middle, a.at).map(|v| v / 2.0), along, -half);
    let force = pair(wish.map(|v| v * stiff), cross(a.normal, far).map(|v| v * align));

    let slip = sub(a.point((a.velocity, a.spin), a.at), z.point((z.velocity, z.spin), z.at));
    let roll = dot(axis, sub(a.spin, z.spin));
    let (brake_a, after_a) = a.brake((slip.map(|v| v * -damp), axis.map(|v| v * -still * roll)));
    let (brake_z, after_z) = z.brake((slip.map(|v| v * damp), axis.map(|v| v * still * roll)));

    // Насколько тяга и выравнивание изменятся за шаг при таком движении концов.
    let change = |va: Motion, vz: Motion| -> Row {
        let (da, dz) = (cross(va.1, a.normal), cross(vz.1, far));
        let apart = sub(z.point(vz, z.middle), a.point(va, a.at)).map(|v| v / 2.0);
        let wish = add(apart, add(da, dz, 1.0), -half / 2.0);
        let bend = add(cross(da, far), cross(a.normal, dz), 1.0);
        pair(wish.map(|v| v * stiff * seconds), bend.map(|v| v * align * seconds))
    };
    let mut rows = [[0.0; N]; N];
    for j in 0..N {
        let mut one = [0.0; N];
        one[j] = 1.0;
        let [ka, kz] = kicks(one);
        let got = change(a.answer(ka), z.answer(kz));
        for i in 0..N {
            rows[i][j] = -got[i];
        }
    }
    // Пока за шаг пружина почти не меняется, её сила — с начала шага, как в оригинале; у жёсткой — с конца.
    let hard: f64 = (0..N).map(|i| rows[i][i].max(0.0)).sum();
    let late = hard * hard / (4.0 + hard * hard);
    let mut right = change(after_a, after_z);
    for i in 0..N {
        right[i] = force[i] + late * right[i];
        for (j, v) in rows[i].iter_mut().enumerate() {
            *v = *v * late + f64::from(u8::from(i == j));
        }
    }
    let Some(x) = eliminate(rows, right) else { return Default::default() };
    let [ka, kz] = kicks(x);
    let turn = |(_, w): Motion| dot(w, w).sqrt() * seconds;
    let share = (TURN / turn(a.answer(ka)).max(turn(z.answer(kz)))).min(1.0);
    [(ka, brake_a), (kz, brake_z)].map(|(pull, brake)| (add(brake.0, pull.0, share), add(brake.1, pull.1, share)))
}

fn pair(a: V, b: V) -> Row {
    [a[0], a[1], a[2], b[0], b[1], b[2]]
}

/// Равные и противоположные удары по концам.
fn kicks(x: Row) -> [Kick; 2] {
    [1.0, -1.0].map(|sign| ([0, 1, 2].map(|i| x[i] * sign), [3, 4, 5].map(|i| x[i] * sign)))
}

/// Метод Гаусса с выбором строки. `None` — решения нет или числа испорчены.
fn eliminate(mut m: [Row; N], mut right: Row) -> Option<Row> {
    for c in 0..N {
        let best = (c..N).max_by(|&i, &j| m[i][c].abs().total_cmp(&m[j][c].abs()))?;
        if m[best][c].abs() < 1e-12 {
            return None;
        }
        m.swap(c, best);
        right.swap(c, best);
        for r in c + 1..N {
            let k = m[r][c] / m[c][c];
            for i in c..N {
                m[r][i] -= k * m[c][i];
            }
            right[r] -= k * right[c];
        }
    }
    let mut out = [0.0; N];
    for r in (0..N).rev() {
        out[r] = (right[r] - (r + 1..N).map(|i| m[r][i] * out[i]).sum::<f64>()) / m[r][r];
    }
    out.iter().all(|v| v.is_finite()).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const STEP: f64 = 0.025;
    const SIZES: [f64; 3] = [0.5, 1.0, 8.0];
    const LENGTHS: [f64; 3] = [1.0, 4.0, 9.0];

    fn turned(v: V, w: V, dt: f64) -> V {
        let angle = dot(w, w).sqrt() * dt;
        if angle < 1e-12 {
            return v;
        }
        let k = unit(w);
        let side = cross(k, v);
        [0, 1, 2].map(|i| v[i] * angle.cos() + side[i] * angle.sin() + k[i] * dot(k, v) * (1.0 - angle.cos()))
    }

    fn length(v: V) -> f64 {
        dot(v, v).sqrt()
    }

    /// Брус с пружиной посередине грани; `mass` 0 — стена.
    #[derive(Clone, Copy)]
    struct Block {
        com: V,
        axes: [V; 3],
        v: V,
        w: V,
        mass: f64,
        inertia: V,
        /// Середина клетки пружины и её направление в осях бруса.
        middle: V,
        normal: V,
    }

    impl Block {
        /// `side` — с какой стороны пружина: 1 или -1 по x.
        fn new(size: V, density: f64, side: f64, com: V, tilt: V) -> Self {
            let mass = size[0] * size[1] * size[2] * density;
            let q = size.map(|v| v * v);
            Self {
                com,
                axes: [0, 1, 2].map(|i| turned(unit_axis(i), tilt, 1.0)),
                v: [0.0; 3],
                w: [0.0; 3],
                mass,
                inertia: [q[1] + q[2], q[0] + q[2], q[0] + q[1]].map(|v| v * mass / 12.0),
                middle: [side * (size[0] / 2.0 + 0.5), 0.0, 0.0],
                normal: [side, 0.0, 0.0],
            }
        }

        fn wall() -> Self {
            Self { middle: [0.0; 3], ..Self::new([0.0; 3], 0.0, -1.0, [0.0; 3], [0.0; 3]) }
        }

        fn world(&self, d: V) -> V {
            (0..3).fold([0.0; 3], |sum, i| add(sum, self.axes[i], d[i]))
        }

        fn end(&self) -> End {
            let normal = self.world(self.normal);
            let middle = add(self.com, self.world(self.middle), 1.0);
            let back = |m: f64| if m > 0.0 { 1.0 / m } else { 0.0 };
            let inverse = self.inertia.map(back);
            End {
                at: add(middle, normal, -0.25),
                middle,
                normal,
                com: self.com,
                velocity: self.v,
                spin: self.w,
                inverse_mass: back(self.mass),
                inverse_inertia: [0, 1, 2].map(|r| [0, 1, 2].map(|c| (0..3).map(|i| self.axes[i][r] * self.axes[i][c] * inverse[i]).sum())),
            }
        }

        fn hit(&mut self, (v, w): (V, V)) {
            self.v = add(self.v, v, 1.0);
            self.w = add(self.w, w, 1.0);
        }

        /// Как подшаг rapier: гироскопический момент, тяжесть, сопротивление, перенос.
        fn go(&mut self, gravity: f64, dt: f64) {
            if self.mass == 0.0 {
                return;
            }
            let spin = (0..3).fold([0.0; 3], |sum, i| add(sum, self.axes[i], dot(self.axes[i], self.w) * self.inertia[i]));
            self.w = add(self.w, self.end().answer(([0.0; 3], cross(self.w, spin))).1, -dt);
            self.v[1] -= gravity * dt;
            let drag = 1.0 / (1.0 + 0.09 * dt);
            self.v = self.v.map(|v| v * drag);
            self.w = self.w.map(|v| v * drag);
            // Тяжесть rapier разносит по своим мелким шагам: путь короче, чем при полной скорости конца шага.
            self.com = add(self.com, self.v, dt);
            self.com[1] += gravity * dt * dt * 0.47;
            self.axes = self.axes.map(|a| turned(a, self.w, dt));
        }
    }

    /// Формула оригинала как есть: сила с начала шага, гашение каждого тела ограничено отдельно.
    fn original([a, z]: &[End; 2], length: f64, scale: f64, dt: f64) -> [(V, V); 2] {
        let far = z.normal.map(|v| -v);
        let along = add(a.normal, far, 1.0).map(|v| v / 2.0);
        let wish = add(sub(z.middle, a.at).map(|v| v / 2.0), along, -(length - 0.75) / 2.0);
        let pull = (wish.map(|v| v * PULL * scale * dt), cross(a.normal, far).map(|v| v * ALIGN * scale * dt));
        let slip = sub(a.point((a.velocity, a.spin), a.at), z.point((z.velocity, z.spin), z.at));
        let axis = unit(along);
        let spin = axis.map(|v| v * -SPIN_DAMPING * scale * dt * dot(axis, sub(a.spin, z.spin)));
        let slip = slip.map(|v| v * -DAMPING * scale * dt);
        let limit = |speed: V, change: V| {
            let (k, v) = (-dot(speed, change), dot(speed, speed));
            if k < 0.0 {
                0.0
            } else if 10.0 * k < v {
                1.0
            } else if v < 1e-10 {
                v / (k + 1e-10)
            } else {
                v * (1.0 - (-k / v).exp()) / k
            }
        };
        [(a, 1.0), (z, -1.0)].map(|(e, sign)| {
            let minus = |v: V| v.map(|v| v * sign);
            let (v, w) = e.answer((minus(slip), minus(spin)));
            let (dv, dw) = e.answer((minus(pull.0), minus(pull.1)));
            (add(dv, v, limit(e.velocity, v)), add(dw, w, limit(e.spin, w)))
        })
    }

    #[derive(Clone, Copy, Debug)]
    struct Run {
        size: V,
        density: f64,
        two: bool,
        length: f64,
        scale: f64,
        tilt: V,
    }

    /// Путь первого тела по тикам и наибольшая скорость концов друг относительно друга (м/с + рад/с) за последнюю секунду.
    fn fly(r: Run, seconds: usize, steps: usize, force: impl Fn(&[End; 2], f64) -> [(V, V); 2]) -> (Vec<V>, f64) {
        let side = r.size[0] / 2.0;
        let mut a = Block::new(r.size, r.density, 1.0, [-(r.length + side - 0.5), 0.3, -0.2], r.tilt);
        let mut z = if r.two { Block::new(r.size, r.density, -1.0, [0.5 + side, 0.0, 0.0], [0.0; 3]) } else { Block::wall() };
        let gravity = if r.two { 0.0 } else { 11.0 };
        let dt = 0.05 / steps as f64;
        let (mut path, mut top) = (Vec::new(), 0.0f64);
        for tick in 0..seconds * 20 {
            for _ in 0..steps {
                let [ka, kz] = force(&[a.end(), z.end()], dt);
                a.hit(ka);
                z.hit(kz);
                a.go(gravity, dt);
                z.go(gravity, dt);
            }
            path.push(sub(a.com, z.com));
            // Общее вращение свободной пары — не дрожь: пружина его и не должна гасить.
            let common = if r.two { cross(add(a.w, z.w, 1.0).map(|v| v / 2.0), sub(a.com, z.com)) } else { [0.0; 3] };
            let speed = length(sub(sub(a.v, z.v), common)) + length(sub(a.w, z.w));
            assert!(speed < 200.0, "{r:?}: разнесло на тике {tick}, скорость {speed}");
            if tick >= (seconds - 1) * 20 {
                top = top.max(speed);
            }
        }
        (path, top)
    }

    fn ours(r: Run) -> impl Fn(&[End; 2], f64) -> [(V, V); 2] {
        move |ends, dt| {
            let [ka, kz] = solve(ends, r.length, r.scale, dt);
            [ends[0].answer(ka), ends[1].answer(kz)]
        }
    }

    fn runs(shapes: &[(V, f64)], tilt: V) -> impl Iterator<Item = Run> {
        let all = shapes.iter().flat_map(move |&(size, density)| {
            [false, true].into_iter().flat_map(move |two| {
                LENGTHS.into_iter().flat_map(move |length| SIZES.map(|scale| Run { size, density, two, length, scale, tilt }))
            })
        });
        all.collect::<Vec<_>>().into_iter()
    }

    const CUBE: V = [1.0; 3];

    fn unit_axis(i: usize) -> V {
        [0, 1, 2].map(|k| f64::from(u8::from(k == i)))
    }

    /// Жалоба: толстая пружина дёргалась. Лёгкие постройки — худший случай, прежний расчёт доводил их до 100 м/с.
    #[test]
    fn light_builds_come_to_rest_on_any_spring() {
        for tilt in [[0.0, 0.2, 0.3], [0.6, -0.9, 0.7], [0.0, 0.0, 1.5]] {
            for r in runs(&[(CUBE, 1.0), (CUBE, 0.5), (CUBE, 0.1), (CUBE, 0.01), ([5.0, 1.0, 1.0], 0.1)], tilt).filter(|r| r.scale > 1.0 || r.size == CUBE && (r.two || r.density < 1.0)) {
                let (path, top) = fly(r, 12, 2, ours(r));
                assert!(top < 0.5, "{r:?}: не успокоилась, {top}");
                // И висит у своего места, а не где попало.
                let gap = length(path[path.len() - 1]);
                assert!((0.0..r.length + r.size[0] + 2.0).contains(&gap), "{r:?}: ушла на {gap}");
            }
        }
    }

    /// Там, где оригинал сам устойчив, мы идём его путём: эталон — его формула очень мелкими шагами.
    #[test]
    fn builds_move_as_in_the_original() {
        let shapes = [([1.0, 3.0, 3.0], 1.0), ([5.0, 1.0, 1.0], 1.0), ([5.0; 3], 1.0), ([3.0, 1.0, 5.0], 3.0)];
        let mut worst = (0.0, None);
        for r in runs(&shapes, [0.0, 0.2, 0.3]).chain(runs(&[(CUBE, 1.0)], [0.0, 0.2, 0.3]).filter(|r| r.scale < 8.0)) {
            let (path, _) = fly(r, 3, 2, ours(r));
            let (exact, _) = fly(r, 3, 40, |ends, dt| original(ends, r.length, r.scale, dt));
            let far = path.iter().zip(&exact).map(|(p, q)| length(sub(*p, *q))).sum::<f64>() / path.len() as f64;
            // Лёгкий брус на самой толстой пружине оригинал тоже считает неточно.
            assert!(far < if r.scale < 8.0 { 0.25 } else { 0.9 }, "{r:?}: в среднем в {far} от оригинала");
            if r.scale < 8.0 && far > worst.0 {
                worst = (far, Some(r));
            }
        }
        println!("дальше всего от оригинала: {worst:?}");
    }

    /// Длинный брус на короткой толстой пружине качается и затихает не хуже, чем в оригинале с мелкими шагами.
    #[test]
    fn swinging_dies_down_as_in_the_original() {
        let shapes = [([3.0, 1.0, 1.0], 0.25), ([5.0, 1.0, 1.0], 0.25), ([5.0, 1.0, 1.0], 1.0), ([1.0, 3.0, 3.0], 0.25)];
        for r in runs(&shapes, [0.0, 0.2, 0.3]).filter(|r| !r.two && r.scale >= 1.0) {
            let (_, top) = fly(r, 12, 2, ours(r));
            let (_, exact) = fly(r, 12, 30, |ends, dt| original(ends, r.length, r.scale, dt));
            assert!(top < exact + 0.3, "{r:?}: {top} против {exact}");
        }
    }

    /// Пружина не разгоняет то, что связывает: без тяжести скорость не выходит за начальный рывок.
    #[test]
    fn spring_gives_no_free_energy() {
        for r in runs(&[(CUBE, 0.1), (CUBE, 1.0), ([5.0, 1.0, 1.0], 1.0), ([5.0; 3], 1.0)], [0.4, 0.8, -0.5]).filter(|r| r.two) {
            let (_, early) = fly(r, 3, 2, ours(r));
            let (_, late) = fly(r, 30, 2, ours(r));
            assert!(late <= early.max(0.05), "{r:?}: было {early}, стало {late}");
            assert!(late < 1.0, "{r:?}: не гаснет, {late}");
        }
    }

    /// Две пружины на одной постройке считаются по очереди и не раскачивают друг друга.
    #[test]
    fn springs_side_by_side_agree() {
        for (scale, density) in [(1.0, 0.2), (8.0, 0.2), (8.0, 1.0), (8.0, 20.0)] {
            let mut a = Block::new([1.0, 5.0, 1.0], density, 1.0, [-3.6, 0.2, 0.1], [0.0, 0.2, 0.2]);
            let mut top = 0.0f64;
            for tick in 0..400 {
                for _ in 0..2 {
                    for row in -2..=2 {
                        let shift = [0.0, f64::from(row), 0.0];
                        let hook = Block { middle: add(a.middle, shift, 1.0), ..a };
                        let wall = Block { middle: shift, ..Block::wall() };
                        let ends = [hook.end(), wall.end()];
                        let [ka, _] = solve(&ends, 3.0, scale, STEP);
                        a.hit(ends[0].answer(ka));
                    }
                    a.go(11.0, STEP);
                }
                let speed = length(a.v) + length(a.w);
                assert!(speed < 60.0, "x{scale} {density}: {speed}");
                if tick >= 380 {
                    top = top.max(speed);
                }
            }
            assert!(top < 0.35, "x{scale} {density}: {top}");
        }
    }

    /// Ключ и длина посреди движения: рывок в пределах того, что даёт оригинал мелкими шагами, потом покой.
    #[test]
    fn size_and_length_change_on_the_fly() {
        for (size, density) in [(CUBE, 0.1), (CUBE, 1.0), ([5.0, 1.0, 1.0], 0.25), ([3.0; 3], 4.0)] {
            // Каждые полсекунды новая толщина, каждые четверть секунды новая длина; последние 15 секунд без смен.
            let ride = |steps: usize, exact: bool| {
                let mut a = Block::new(size, density, 1.0, [-3.0 - size[0] / 2.0, 0.3, -0.2], [0.0, 0.2, 0.3]);
                let (mut jolt, mut rest) = (0.0f64, 0.0f64);
                for tick in 0..700 {
                    let (scale, length_now) = if tick < 400 { ([1.0, 8.0, 0.5][tick / 10 % 3], 2.0 + 0.25 * (tick / 5 % 9) as f64) } else { (8.0, 2.0) };
                    let dt = 0.05 / steps as f64;
                    for _ in 0..steps {
                        let ends = [a.end(), Block::wall().end()];
                        a.hit(if exact { original(&ends, length_now, scale, dt)[0] } else { ends[0].answer(solve(&ends, length_now, scale, dt)[0]) });
                        a.go(11.0, dt);
                    }
                    let speed = length(a.v) + length(a.w);
                    assert!(speed.is_finite(), "{size:?} {density}: тик {tick}");
                    if tick < 400 { jolt = jolt.max(speed) } else if tick >= 680 { rest = rest.max(speed) }
                }
                (jolt, rest)
            };
            let ((jolt, rest), (exact, _)) = (ride(2, false), ride(60, true));
            assert!(jolt < exact * 1.5 + 2.0, "{size:?} {density}: рывок {jolt} против {exact}");
            assert!(rest < 0.5, "{size:?} {density}: не успокоилась, {rest}");
        }
    }

    /// Концы под прямым углом: постройка доворачивается и встаёт.
    #[test]
    fn ends_at_a_right_angle_settle() {
        for (size, density) in [(CUBE, 0.1), (CUBE, 1.0), ([3.0, 1.0, 3.0], 1.0), ([3.0; 3], 4.0)] {
            for r in runs(&[(size, density)], [0.0, 0.0, std::f64::consts::FRAC_PI_2]).filter(|r| r.two || r.scale > 1.0) {
                let (_, top) = fly(r, 20, 2, ours(r));
                if top > 0.5 {
                    // Тяжёлая пара качается долго и в оригинале: не хуже него.
                    let (_, exact) = fly(r, 20, 30, |ends, dt| original(ends, r.length, r.scale, dt));
                    assert!(top < exact + 0.3, "{r:?}: не успокоилась, {top} против {exact}");
                }
            }
        }
    }

    /// Платформа на четырёх пружинах по углам держится ровно и гасит толчок в край.
    #[test]
    fn platform_on_four_springs_stays_level() {
        for (scale, density) in [(8.0, 0.2), (8.0, 1.0), (8.0, 4.0), (1.0, 0.2), (1.0, 1.0)] {
            for rest in [1.0, 3.0] {
                // Пружины снизу: верх платформы — её ось -x, поэтому она лежит на боку модели.
                let mut a = Block::new([1.0, 5.0, 5.0], density, -1.0, [0.0, rest + 1.0, 0.0], [0.0, 0.0, std::f64::consts::FRAC_PI_2]);
                let mut top = 0.0f64;
                for tick in 0..600 {
                    if tick == 300 {
                        a.hit(([1.0, 0.0, 0.0], [0.0, 0.0, 1.0]));
                    }
                    for _ in 0..2 {
                        for (y, z) in [(-2.0f64, -2.0), (-2.0, 2.0), (2.0, -2.0), (2.0, 2.0)] {
                            let hook = Block { middle: add(a.middle, [0.0, y, z], 1.0), ..a };
                            let foot = hook.end().middle;
                            let ground = Block { middle: [-y, 0.0, z], normal: [0.0, 1.0, 0.0], ..Block::wall() };
                            assert!(tick > 0 || (foot[0] - ground.middle[0]).abs() < 0.1, "пружины стоят отвесно: {foot:?}");
                            let ends = [hook.end(), ground.end()];
                            a.hit(ends[0].answer(solve(&ends, rest, scale, STEP)[0]));
                        }
                        a.go(11.0, STEP);
                    }
                    let speed = length(a.v) + length(a.w);
                    assert!(speed < 60.0, "x{scale} {density} L{rest}: {speed}");
                    if tick >= 580 {
                        top = top.max(speed);
                    }
                }
                let up = a.world([1.0, 0.0, 0.0])[1];
                assert!(top < 0.35 && up > 0.99, "x{scale} {density} L{rest}: скорость {top}, наклон {up}");
            }
        }
    }

    /// Вагон на рельсах едет только вдоль пути, не поворачивается и берёт силу раз в тик; постройку тянет за собой.
    #[test]
    fn wagon_pulls_a_build_smoothly() {
        for (size, density) in [(CUBE, 0.1), (CUBE, 1.0), ([3.0; 3], 1.0)] {
            for scale in SIZES {
                for start in [0.0, 8.0, 20.0] {
                    let mut car = Block::new([3.0, 1.0, 3.0], 4.0, 1.0, [0.0; 3], [0.0; 3]);
                    car.v = [start, 0.0, 0.0];
                    let mut a = Block::new(size, density, -1.0, [5.5 + size[0] / 2.0, 0.0, 0.0], [0.0, 0.2, 0.1]);
                    let (mut top, mut fastest) = (0.0f64, 0.0f64);
                    // Тяжёлое на тонкой пружине качается долго.
                    let ticks = if scale < 1.0 { 1600 } else { 600 };
                    for tick in 0..ticks {
                        let rail = End { inverse_inertia: [[0.0; 3]; 3], ..car.end() };
                        let ends = [rail, a.end()];
                        let [ka, kz] = solve(&ends, 2.0, scale, 0.05);
                        car.v[0] += rail.answer(ka).0[0];
                        a.hit(ends[1].answer(kz));
                        car.com[0] += car.v[0] * 0.05;
                        a.go(0.0, STEP);
                        a.go(0.0, STEP);
                        let speed = length(sub(a.v, car.v)) + length(a.w);
                        fastest = fastest.max(speed);
                        if tick >= ticks - 20 {
                            top = top.max(speed);
                        }
                    }
                    assert!(fastest < start + 45.0 && top < 0.7, "{size:?} {density} x{scale} v{start}: рывок {fastest}, в конце {top}");
                }
            }
        }
    }

    #[test]
    fn odd_places_give_finite_forces() {
        let one = Block::new(CUBE, 0.001, 1.0, [0.0; 3], [0.0; 3]).end();
        let fixed = End { inverse_mass: 0.0, inverse_inertia: [[0.0; 3]; 3], ..one };
        for z in [
            one,
            fixed,
            // Концы смотрят в одну сторону: оси у пружины нет.
            End { normal: one.normal, at: one.middle, ..fixed },
            End { normal: [0.0, 1.0, 0.0], middle: [0.0, 1e4, 0.0], at: [0.0, 1e4, 0.0], ..fixed },
        ] {
            for a in [one, fixed, End { velocity: [0.0, 500.0, 0.0], spin: [300.0, 0.0, 40.0], ..one }] {
                for (push, twist) in solve(&[a, z], 9.0, 8.0, STEP) {
                    assert!(push.iter().chain(&twist).all(|v| v.is_finite()), "{push:?} {twist:?}");
                }
            }
        }
        let broken = End { velocity: [f64::NAN; 3], ..one };
        assert_eq!(solve(&[broken, fixed], 2.0, 8.0, STEP), [Kick::default(); 2], "порча не идёт дальше");
    }
}
