//! Удержание тела у места в мире. `draw_together` сводит два тела, а у мира тела нет, поэтому
//! скорости считаются здесь: такие, чтобы за тик тело встало куда надо. Тем же держит тело
//! творческий посох.

use physblock::api::bodies::{Bodies, TICK};

pub type V = [f64; 3];
pub type Q = [f64; 4];

/// Какая доля промаха идёт в поправку следующего тика.
const LEARN: f64 = 0.5;
/// Поправка больше этой (м/с, рад/с) значит, что тело не пускают: копить её нельзя, иначе
/// освобождённое тело выстрелит.
const MOST: f64 = 4.0;

pub fn dot(a: V, b: V) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
pub fn cross(a: V, b: V) -> V {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
/// a + b·k
pub fn add(a: V, b: V, k: f64) -> V {
    [0, 1, 2].map(|i| a[i] + b[i] * k)
}
pub fn times(a: V, k: f64) -> V {
    a.map(|v| v * k)
}
pub fn length(a: V) -> f64 {
    dot(a, a).sqrt()
}

/// Сначала `b`, потом `a`.
pub fn product(a: Q, b: Q) -> Q {
    let ([x, y, z, w], [p, q, r, s]) = (a, b);
    [w * p + x * s + y * r - z * q, w * q - x * r + y * s + z * p, w * r + x * q - y * p + z * s, w * s - x * p - y * q - z * r]
}
pub fn inverse(q: Q) -> Q {
    [-q[0], -q[1], -q[2], q[3]]
}
pub fn turned(q: Q, v: V) -> V {
    let u = [q[0], q[1], q[2]];
    let t = times(cross(u, v), 2.0);
    add(add(v, t, q[3]), cross(u, t), 1.0)
}
/// Ось поворота, умноженная на угол; из двух путей — короткий.
pub fn arc(q: Q) -> V {
    let q = if q[3] < 0.0 { q.map(|v| -v) } else { q };
    let v = [q[0], q[1], q[2]];
    let s = length(v);
    if s < 1.0e-12 { times(v, 2.0) } else { times(v, 2.0 * s.atan2(q[3]) / s) }
}
pub fn from_arc(v: V) -> Q {
    let a = length(v);
    if a < 1.0e-12 {
        return [v[0] / 2.0, v[1] / 2.0, v[2] / 2.0, 1.0];
    }
    let k = (a / 2.0).sin() / a;
    [v[0] * k, v[1] * k, v[2] * k, (a / 2.0).cos()]
}

/// Где тело сейчас.
#[derive(Clone, Copy, Debug)]
pub struct Pose {
    pub center: V,
    pub turn: Q,
}

/// Сдвиг центра масс и поворот за тик, чтобы точка `at` прошла долю `share` пути до `to`, а
/// поворот — ту же долю пути до `turn`.
pub fn stride(now: &Pose, at: V, to: V, turn: Q, share: f64) -> (V, V) {
    let spin = times(arc(product(turn, inverse(now.turn))), share);
    let arm = add(now.center, at, -1.0);
    let end = add(add(at, add(to, at, -1.0), share), turned(from_arc(spin), arm), 1.0);
    (add(end, now.center, -1.0), spin)
}

/// Момент импульса, меняющий угловую скорость на `change`. `ease(dir)` — сколько угловой скорости
/// вдоль единичного `dir` даёт единичный момент вдоль него же: по шести таким числам
/// восстанавливается весь обратный тензор инерции.
pub fn moment(ease: impl Fn(V) -> f64, change: V) -> Option<V> {
    let axis = |i: usize| [0, 1, 2].map(|k| if k == i { 1.0 } else { 0.0 });
    let own = [0, 1, 2].map(|i| ease(axis(i)));
    let pair = |i: usize, j: usize| ease(times(add(axis(i), axis(j), 1.0), std::f64::consts::FRAC_1_SQRT_2)) - (own[i] + own[j]) / 2.0;
    let (xy, xz, yz) = (pair(0, 1), pair(0, 2), pair(1, 2));
    let rows = [[own[0], xy, xz], [xy, own[1], yz], [xz, yz, own[2]]];
    let det = dot(rows[0], cross(rows[1], rows[2]));
    let size = own.iter().copied().fold(0.0, f64::max);
    if !det.is_finite() || det <= size.powi(3) * 1.0e-9 {
        return None;
    }
    // Матрица симметричная, так что строки — они же столбцы.
    let part = |a: usize, b: usize| dot(change, cross(rows[a], rows[b])) / det;
    Some([part(1, 2), part(2, 0), part(0, 1)])
}

/// Поправка удержания: сила, которая каждый тик уводит тело (тяжесть, тяга), узнаётся по промаху.
#[derive(Clone, Copy, Debug, Default)]
pub struct Anchor {
    push: V,
    spin: V,
}

impl Anchor {
    /// Учесть промах: столько осталось пройти после полного шага.
    pub fn learn(&mut self, left: V, turn: V) {
        let keep = |v: V| if length(v) > MOST { [0.0; 3] } else { v };
        self.push = keep(add(self.push, left, LEARN / TICK));
        self.spin = keep(add(self.spin, turn, LEARN / TICK));
    }

    /// Скорость центра масс и угловая на этот тик.
    pub fn speeds(&self, step: V, spin: V) -> (V, V) {
        (add(self.push, step, 1.0 / TICK), add(self.spin, spin, 1.0 / TICK))
    }

    /// Вести точку участка `at` тела к точке мира `to`, а само тело — к повороту `turn` в мире.
    pub fn hold(&mut self, b: &mut Bodies<'_>, body: u64, at: V, to: V, turn: Q, share: f64) -> bool {
        let (Some(center), Some(now), Some(at)) = (b.center_of_mass(body), b.rotation(body), b.to_world(body, at)) else { return false };
        let (step, spin) = stride(&Pose { center, turn: now }, at, to, turn, share);
        if share >= 1.0 {
            self.learn(step, spin);
        }
        let (speed, whirl) = self.speeds(step, spin);
        let ease = b.inverse_mass(body, center, [0.0, 1.0, 0.0]);
        if ease <= 0.0 {
            return false;
        }
        let kick = add(speed, b.velocity(body, center), -1.0);
        b.push(body, times(kick, 1.0 / ease), center);
        let change = add(whirl, b.angular_velocity(body), -1.0);
        if let Some(m) = moment(|d| b.inverse_inertia(body, d), change) {
            b.twist(body, m);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(a: V, b: V) -> bool {
        length(add(a, b, -1.0)) < 1.0e-9
    }

    #[test]
    fn turns_compose() {
        let (a, b) = (from_arc([0.3, -0.7, 0.2]), from_arc([-0.1, 0.4, 1.1]));
        let v = [1.0, 2.0, 3.0];
        assert!(near(turned(product(a, b), v), turned(a, turned(b, v))));
        assert!(near(turned(inverse(a), turned(a, v)), v));
        assert!(near(arc(a), [0.3, -0.7, 0.2]));
        assert!(near(arc(a.map(|v| -v)), [0.3, -0.7, 0.2]));
    }

    #[test]
    fn moment_undoes_the_inertia_tensor() {
        // Обратный тензор — повёрнутая диагональ.
        let q = from_arc([0.5, 0.8, -0.3]);
        let ease = |v: V| {
            let l = turned(inverse(q), v);
            turned(q, [l[0] * 0.2, l[1] * 0.5, l[2] * 0.05])
        };
        let m = moment(|d| dot(d, ease(d)), [1.0, -2.0, 0.5]).unwrap();
        assert!(near(ease(m), [1.0, -2.0, 0.5]), "{m:?}");
        assert!(moment(|_| 0.0, [1.0, 0.0, 0.0]).is_none());
    }

    #[test]
    fn a_full_stride_lands_on_the_spot() {
        let now = Pose { center: [1.0, 5.0, 0.0], turn: from_arc([0.0, 0.4, 0.0]) };
        let (at, to, goal) = ([2.0, 5.0, 1.0], [2.3, 4.9, 1.2], from_arc([0.0, 0.9, 0.1]));
        let (step, spin) = stride(&now, at, to, goal, 1.0);
        let center = add(now.center, step, 1.0);
        let point = add(center, turned(from_arc(spin), add(at, now.center, -1.0)), 1.0);
        assert!(near(point, to), "{point:?}");
        assert!(near(arc(product(product(from_arc(spin), now.turn), inverse(goal))), [0.0; 3]));
    }

    #[test]
    fn learns_to_hold_against_gravity() {
        // Тело, которое каждый тик проседает на 0,03 и подворачивается.
        let mut a = Anchor::default();
        let (mut y, mut roll) = (0.0, 0.0);
        for _ in 0..40 {
            let (left, back) = ([0.0, -y, 0.0], [-roll, 0.0, 0.0]);
            a.learn(left, back);
            let (v, w) = a.speeds(left, back);
            y += v[1] * TICK - 0.03;
            roll += w[0] * TICK + 0.01;
        }
        assert!(y.abs() < 1.0e-6 && roll.abs() < 1.0e-6, "{y} {roll}");
        // Упёрлось — поправка не копится.
        for _ in 0..100 {
            a.learn([1.0, 0.0, 0.0], [0.0; 3]);
        }
        assert!(length(a.push) <= MOST);
    }
}
