//! Плавная остановка подшипника: за отведённое время постройка доворачивается до угла, в котором
//! совпадает сама с собой. Кривая — как у `BearingSlowdownController` Create Simulated (MIT).

/// Насколько круто гаснет скорость.
const EASE: f64 = 2.5;
/// Тиков на корень из числа парусов.
pub const TIME_SCALE: f64 = 3.5;
const LONGEST: f64 = 30.0;

/// Через сколько градусов вокруг оси `axis` постройка переходит в себя: 90, 180 или 360.
pub fn symmetry(cells: &[([i32; 3], &str)], axis: [i32; 3]) -> f64 {
    let quarter = |p: [i32; 3]| {
        let along: i32 = (0..3).map(|i| p[i] * axis[i]).sum();
        std::array::from_fn(|i| {
            let (a, b) = ((i + 1) % 3, (i + 2) % 3);
            p[a] * axis[b] - p[b] * axis[a] + along * axis[i]
        })
    };
    let all: std::collections::HashMap<[i32; 3], &str> = cells.iter().copied().collect();
    let same = |turn: &dyn Fn([i32; 3]) -> [i32; 3]| all.iter().all(|(p, b)| all.get(&turn(*p)) == Some(b));
    if same(&quarter) {
        90.0
    } else if same(&|p| quarter(quarter(p))) {
        180.0
    } else {
        360.0
    }
}

#[derive(Clone, Debug)]
pub struct Slowdown {
    speed: f64,
    time: f64,
    left: f64,
    stop: f64,
    offset: f64,
    path: f64,
    drift: f64,
}

impl Slowdown {
    /// `time` — тиков на остановку, `angle` — градусы, `speed` — градусы за тик.
    pub fn new(time: f64, angle: f64, speed: f64, symmetry: f64) -> Slowdown {
        let time = time.min(LONGEST) * (symmetry / 90.0).sqrt();
        let path = time * speed;
        let stop = symmetry * ((angle + path / EASE) / symmetry).round();
        let offset = angle - stop;
        let mut s = Slowdown { speed, time, left: time, stop, offset, path, drift: offset * EASE + path };
        // Медленному винту столько времени не нужно.
        let (peak, enough) = (s.peak(), 120.0 / time);
        if peak < enough {
            s.time = (time * peak / enough).max(2.0);
            s.path = s.time * speed;
        }
        s.left = s.time;
        s
    }

    fn peak(&self) -> f64 {
        let a = (1.0 + EASE) * self.offset + self.path;
        let b = (1.0 + EASE) * self.drift;
        let at = (a + self.path) / b;
        let mut peak = self.speed.abs();
        if b.abs() > 0.001 && at > 0.0 && at < 1.0 {
            let turn = -a * ((EASE - 1.0) * a / b).powf(EASE - 1.0) / self.time;
            if turn.is_finite() {
                peak = peak.max(turn.abs());
            }
        }
        peak
    }

    /// Следующий тик; `true` — приехали.
    pub fn step(&mut self) -> bool {
        self.left = (self.left - 1.0).max(0.0);
        self.left <= 0.5
    }

    /// Какая доля остановки впереди.
    pub fn share(&self) -> f64 {
        self.left / self.time
    }

    pub fn angle(&self) -> f64 {
        if self.left <= 0.5 {
            return self.stop;
        }
        let t = 1.0 - self.share();
        self.stop + (self.offset + t * self.drift) * (1.0 - t).powf(EASE)
    }

    /// Скорость, градусы за тик: не больше начальной и не в обратную сторону — чтобы тяга не
    /// дёргалась.
    pub fn thrust_speed(&self) -> f64 {
        if self.left <= 0.5 {
            return 0.0;
        }
        let t = 1.0 - self.share();
        let v = (self.path - (1.0 + EASE) * t * self.drift) * (1.0 - t).powf(EASE - 1.0) / self.time;
        v.clamp(self.speed.min(0.0), self.speed.max(0.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stops_where_the_shape_matches_itself() {
        for (speed, angle, symmetry) in [(20.0, 33.0, 90.0), (-76.8, -120.0, 180.0), (0.5, 10.0, 360.0), (5.0, 170.0, 90.0)] {
            let mut s = Slowdown::new(1.0 + TIME_SCALE * 4.0, angle, speed, symmetry);
            assert!((s.angle() - angle).abs() < 1e-9);
            let mut ticks = 0;
            while !s.step() {
                assert!(s.thrust_speed() * speed >= 0.0 && s.thrust_speed().abs() <= f64::abs(speed));
                ticks += 1;
                assert!(ticks < 61);
            }
            assert!((s.angle() / symmetry).fract().abs() < 1e-9 && s.thrust_speed() == 0.0);
        }
    }

    #[test]
    fn finds_the_symmetry() {
        let up = [0, 1, 0];
        let cross = [([0, 0, 0], "a"), ([1, 0, 0], "s"), ([-1, 0, 0], "s"), ([0, 0, 1], "s"), ([0, 0, -1], "s")];
        assert_eq!(symmetry(&cross, up), 90.0);
        assert_eq!(symmetry(&cross[..3], up), 180.0);
        assert_eq!(symmetry(&cross[..2], up), 360.0);
    }
}
