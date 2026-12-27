//! Векторы и повороты.

pub type V = [f64; 3];
pub type Q = [f64; 4];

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
}
