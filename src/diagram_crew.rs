//! Кто стоит на постройке — для картинки схемы: игроки и мобы со всем, что на них надето. Оригинал рисует их
//! тем же кадром, что и блоки (`SimpleSubLevelGroupRenderer.renderGroup`). Модель собирает сама игра: миксин
//! `diagram_crew` отвечает на наш вопрос `player_skin` и складывает её сюда.

use crate::anchor::{V, add, dot};
use crate::diagram_view::{Picture, Quad};
use mod_api::{ClientHost, EntityRef, LevelRef};
use physblock::api::bodies;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

type Pos = [i32; 3];
/// Место куска в атласе (x, y, ширина, высота) и чья это кожа, если место занимают по очереди.
type Key = ([u32; 4], Option<String>);

thread_local! {
    static ASKED: Cell<bool> = const { Cell::new(false) };
    static MODEL: RefCell<Vec<Quad>> = const { RefCell::new(Vec::new()) };
    static PICTURES: RefCell<HashMap<Key, Rc<Picture>>> = RefCell::default();
}

/// Ждём ли мы сейчас модель (миксин).
pub fn asked() -> bool {
    ASKED.get()
}

/// Грань модели от игры: углы от ног существа, точки атласа в пикселях, цвет ABGR, нужен ли свет.
pub struct Side {
    pub at: [[f32; 3]; 4],
    pub uv: [[f32; 2]; 4],
    pub color: u32,
    pub lit: bool,
}

/// Принять модель (миксин). `owner` — чья кожа лежит в этом месте атласа, `cut` — вырезать из него кусок.
pub fn take(sides: impl Iterator<Item = Side>, owner: impl Fn([u32; 4]) -> Option<String>, mut cut: impl FnMut([u32; 4]) -> Option<Vec<u8>>) {
    let quads = PICTURES.with_borrow_mut(|known| {
        sides
            .filter_map(|s| {
                let area = area(s.uv)?;
                let key = (area, owner(area));
                let picture = match known.get(&key) {
                    Some(p) => p.clone(),
                    None => {
                        let p = Rc::new(Picture { w: area[2] as usize, h: area[3] as usize, rgba: cut(area)? });
                        known.insert(key, p.clone());
                        p
                    }
                };
                let uv = s.uv.map(|[u, v]| [u - area[0] as f32, v - area[1] as f32]);
                let tint = [0, 8, 16].map(|k| (s.color >> k & 255) as f32 / 255.0);
                Some(Quad { at: s.at.map(|p| p.map(f64::from)), uv, picture, tint, lit: s.lit })
            })
            .collect()
    });
    MODEL.set(quads);
}

/// Пиксели атласа, которые накрывает грань.
fn area(uv: [[f32; 2]; 4]) -> Option<[u32; 4]> {
    let [(x0, x1), (y0, y1)] = [0, 1].map(|k| {
        let v = uv.map(|p| p[k]);
        let (lo, hi) = (v.into_iter().fold(f32::MAX, f32::min), v.into_iter().fold(f32::MIN, f32::max));
        ((lo + 0.02).floor(), (hi - 0.02).ceil())
    });
    (x0 >= 0.0 && y0 >= 0.0 && x1 > x0 && y1 > y0 && x1 - x0 <= 1024.0 && y1 - y0 <= 1024.0).then(|| [x0 as u32, y0 as u32, (x1 - x0) as u32, (y1 - y0) as u32])
}

pub fn forget() {
    PICTURES.take();
}

/// Оси постройки в мире и точка участка, от которой они меряются.
struct Frame {
    base: V,
    at: V,
    axes: [V; 3],
}

impl Frame {
    fn new(cell: Pos) -> Frame {
        let base = cell.map(f64::from);
        let at = bodies::shown(base);
        let axes = [0, 1, 2].map(|i| {
            let mut p = base;
            p[i] += 1.0;
            add(bodies::shown(p), at, -1.0)
        });
        Frame { base, at, axes }
    }

    fn to_plot(&self, p: V) -> V {
        let d = add(p, self.at, -1.0);
        [0, 1, 2].map(|i| self.base[i] + dot(d, self.axes[i]))
    }

    fn to_world(&self, p: V) -> V {
        let d = add(p, self.base, -1.0);
        (0..3).fold(self.at, |sum, i| add(sum, self.axes[i], d[i]))
    }
}

/// Стоит ли на постройке тот, чьи ноги в точке `feet`; в прыжке он ещё на ней.
fn aboard(feet: V, has: impl Fn(Pos) -> bool) -> bool {
    let low = (feet[1] - 1.5).floor() as i32;
    (low..=(feet[1] + 0.01).floor() as i32).any(|y| [-0.3, 0.3].iter().any(|dx| [-0.3, 0.3].iter().any(|dz| has([(feet[0] + dx).floor() as i32, y, (feet[2] + dz).floor() as i32]))))
}

/// Модели всех, кто на постройке с рамкой `lo..=hi`, в клетках её участка: ноги и грани.
pub fn aboard_models(host: &dyn ClientHost, level: LevelRef, (lo, hi): (Pos, Pos), has: impl Fn(Pos) -> bool) -> Vec<(V, Vec<Quad>)> {
    let frame = Frame::new(lo);
    let mut world = [[f64::MAX; 3], [f64::MIN; 3]];
    for i in 0..8 {
        let p = frame.to_world([0, 1, 2].map(|k| if i >> k & 1 == 0 { f64::from(lo[k]) - 3.0 } else { f64::from(hi[k]) + 4.0 }));
        world = [[0, 1, 2].map(|k| world[0][k].min(p[k])), [0, 1, 2].map(|k| world[1][k].max(p[k]))];
    }
    let near = level.entities_in(host, world[0], world[1]).unwrap_or_default();
    near.into_iter()
        .filter_map(|e| {
            let at = e.position(host)?;
            let feet = frame.to_plot(at);
            if !aboard(feet, &has) {
                return None;
            }
            let mut quads = model(host, e);
            for q in &mut quads {
                q.at = q.at.map(|p| frame.to_plot(add(at, p, 1.0)));
            }
            (!quads.is_empty()).then_some((feet, quads))
        })
        .collect()
}

fn model(host: &dyn ClientHost, e: EntityRef) -> Vec<Quad> {
    MODEL.take();
    ASKED.set(true);
    let _ = host.player_skin(e);
    ASKED.set(false);
    MODEL.take()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_those_on_the_deck_are_aboard() {
        let deck = |p: Pos| p[1] == 4 && (0..3).contains(&p[0]) && (0..3).contains(&p[2]);
        assert!(aboard([1.5, 5.0, 1.5], deck));
        // В прыжке и на самом краю — ещё да, рядом и под полом — нет.
        assert!(aboard([1.5, 6.2, 1.5], deck) && aboard([3.2, 5.0, 1.5], deck));
        assert!(!aboard([3.4, 5.0, 1.5], deck) && !aboard([1.5, 2.0, 1.5], deck) && !aboard([1.5, 9.0, 1.5], deck));
    }

    #[test]
    fn piece_of_the_atlas_covers_the_side() {
        assert_eq!(area([[8.0, 8.0], [16.0, 8.0], [16.0, 20.0], [8.0, 20.0]]), Some([8, 8, 8, 12]));
        assert_eq!(area([[8.0, 8.0]; 4]), None);
    }
}
