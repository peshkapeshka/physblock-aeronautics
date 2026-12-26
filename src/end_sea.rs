//! Море Края: ниже поверхности постройки всплывают и вязнут. Порт `EndSeaPhysics` Create Simulated.
//!
//! physblock не отдаёт список тел, поэтому тела ищутся по номерам: они идут подряд с единицы.

use crate::anchor::{V, dot, times};
use crate::forces::{self, Group};
use mod_api::ServerHost;
use physblock::api::bodies::{self, Bodies, TICK};
use std::collections::{BTreeSet, HashMap};
use std::sync::Mutex;

/// `data/simulated/end_sea`: измерение и высота поверхности. Прочие числа у обоих морей равны 1.
const SEAS: [(&str, f64); 2] = [("minecraft:the_end", -40.0), ("aether:the_aether", 1.0)];
const LINEAR_DRAG: f64 = 3.5;
const ANGULAR_DRAG: f64 = 3.0;
/// Сколько номеров за последним известным проверять каждый тик и раз в секунду.
const NEAR: u64 = 32;
const FAR: u64 = 4096;

#[derive(Default)]
pub(crate) struct Known {
    ids: BTreeSet<u64>,
    top: u64,
    ticks: u64,
}

static KNOWN: Mutex<Option<HashMap<String, Known>>> = Mutex::new(None);

impl Known {
    /// Живые тела; новые ищутся за самым большим из известных номеров.
    pub fn turn(&mut self, alive: impl Fn(u64) -> bool) -> Vec<u64> {
        let reach = if self.ticks.is_multiple_of(20) { FAR } else { NEAR };
        self.search(reach, alive)
    }

    /// То же для тех, кто ищет реже: каждый раз далеко.
    pub fn turn_far(&mut self, alive: impl Fn(u64) -> bool) -> Vec<u64> {
        self.search(FAR, alive)
    }

    fn search(&mut self, reach: u64, alive: impl Fn(u64) -> bool) -> Vec<u64> {
        self.ids.retain(|id| alive(*id));
        self.ticks += 1;
        let mut id = self.top + 1;
        while id <= self.top + reach {
            if alive(id) {
                self.ids.insert(id);
                self.top = id;
            }
            id += 1;
        }
        self.ids.iter().copied().collect()
    }
}

/// Ускорение вверх и доли скоростей, которые море отнимает за тик.
fn sea(depth: f64, gravity: f64) -> Option<(f64, f64, f64)> {
    (depth >= 0.0).then_some((gravity * depth, LINEAR_DRAG * TICK, ANGULAR_DRAG * TICK))
}

pub fn register() {
    bodies::on_tick(tick);
}

pub fn unload(dim: &str) {
    if let Some(all) = KNOWN.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        all.remove(dim);
    }
}

fn tick(host: &mut dyn ServerHost, b: &mut Bodies<'_>) {
    let Some((_, surface)) = SEAS.iter().find(|s| s.0 == b.dimension) else { return };
    let (ids, second) = {
        let mut all = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
        let known = all.get_or_insert_default().entry(b.dimension.to_owned()).or_default();
        let ids = known.turn(|id| b.center_of_mass(id).is_some());
        (ids, known.ticks.is_multiple_of(20))
    };
    for id in ids {
        let mass = b.mass(id);
        let Some(at) = b.center_of_mass(id).filter(|_| mass > 0.0) else { continue };
        let Some((lift, slow, calm)) = sea(surface - at[1], b.gravity()) else { continue };
        let drag = times(b.velocity(id, at), -slow * mass);
        let up: V = [0.0, lift * TICK * mass, 0.0];
        b.push(id, drag, at);
        b.push(id, up, at);
        forces::record(b, id, Group::Drag, at, drag);
        forces::record(b, id, Group::Levitation, at, up);
        let spin = b.angular_velocity(id);
        let speed = dot(spin, spin).sqrt();
        if speed > 1e-6 {
            let axis = times(spin, 1.0 / speed);
            let ease = b.inverse_inertia(id, axis);
            if ease > 0.0 {
                b.twist(id, times(axis, -calm * speed / ease));
            }
        }
        if second {
            crate::sky::award(host, b.level, at.map(|v| v.floor() as i32), "call_of_the_void", 16.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_falling_ship_comes_to_rest_a_block_under_the_surface() {
        const G: f64 = 11.0;
        let (mut y, mut v, mut lowest) = (0.0, -60.0, 0.0f64);
        for _ in 0..400 {
            if let Some((lift, slow, _)) = sea(-y, G) {
                v += lift * TICK - v * slow;
            }
            v -= G * TICK;
            y += v * TICK;
            lowest = lowest.min(y);
        }
        assert!((y + 1.0).abs() < 0.01, "{y}");
        assert!(lowest > -20.0, "{lowest}");
        assert!(v.abs() < 0.01);
    }

    #[test]
    fn nothing_acts_above_the_surface() {
        assert_eq!(sea(-0.5, 11.0), None);
    }

    #[test]
    fn bodies_are_found_by_their_numbers() {
        let mut k = Known::default();
        let mut alive = vec![1, 2, 900];
        assert_eq!(k.turn(|id| alive.contains(&id)), [1, 2, 900]);
        alive = vec![2, 905];
        assert_eq!(k.turn(|id| alive.contains(&id)), [2, 905]);
        alive.push(938);
        // Дальний номер находится не сразу, а раз в секунду.
        assert_eq!(k.turn(|id| alive.contains(&id)), [2, 905]);
        for _ in 0..20 {
            k.turn(|id| alive.contains(&id));
        }
        assert_eq!(k.turn(|id| alive.contains(&id)), [2, 905, 938]);
    }
}
