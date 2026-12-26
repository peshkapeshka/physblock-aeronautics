//! Окна печатной машинки: клавиатура, список клавиш и правка одной клавиши — как `LinkedTypewriterScreen`,
//! `KeyEditorScreen`, `EntryModifierScreen` Create Simulated (MIT), `THIRD_PARTY_NOTICES.md`.

use crate::keys;
use crate::linked_typewriter::{self as typewriter, Entry, ID, Pos, lock, put};
use mod_api::{ClientHost, Compound, DrawContext, Identifier, ItemStack, SoundPlay, Text, TooltipElement};
use std::sync::Mutex;

const MOD: &str = "physblock_aeronautics";
const SHEET: &str = "simulated:gui/linked_typewriter/linked_typewriter";
const LIST_SHEET: &str = "simulated:gui/linked_typewriter/linked_typewriter_keys";
const ICONS: &str = "simulated:gui/icons";
const CREATE_ICONS: &str = "create:gui/icons";
const INVENTORY: &str = "create:gui/player_inventory";
const SIZE: [f32; 2] = [246.0, 127.0];
const LIST: [f32; 2] = [238.0, 195.0];
/// Строка списка вместе с промежутком.
const LINE: f32 = 33.0;
const WHITE: u32 = 0xFFFF_FFFF;

/// Ряды клавиатуры: номер и ширина.
const ROWS: [&[(i32, f32)]; 5] = [
    &[(96, 14.0), (49, 14.0), (50, 14.0), (51, 14.0), (52, 14.0), (53, 14.0), (54, 14.0), (55, 14.0), (56, 14.0), (57, 14.0), (48, 14.0), (45, 14.0), (61, 14.0), (259, 26.0), (261, 14.0)],
    &[(258, 20.0), (81, 14.0), (87, 14.0), (69, 14.0), (82, 14.0), (84, 14.0), (89, 14.0), (85, 14.0), (73, 14.0), (79, 14.0), (80, 14.0), (91, 14.0), (93, 14.0), (92, 20.0), (266, 14.0)],
    &[(280, 26.0), (65, 14.0), (83, 14.0), (68, 14.0), (70, 14.0), (71, 14.0), (72, 14.0), (74, 14.0), (75, 14.0), (76, 14.0), (59, 14.0), (39, 14.0), (257, 28.0), (267, 14.0)],
    &[(340, 32.0), (90, 14.0), (88, 14.0), (67, 14.0), (86, 14.0), (66, 14.0), (78, 14.0), (77, 14.0), (44, 14.0), (46, 14.0), (47, 14.0), (344, 22.0), (265, 14.0), (269, 14.0)],
    &[(341, 18.0), (343, 14.0), (342, 14.0), (32, 88.0), (346, 14.0), (348, 14.0), (345, 18.0), (263, 14.0), (264, 14.0), (262, 14.0)],
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Button {
    /// Кнопка нарисованной клавиатуры.
    Key(i32),
    Clear,
    Open,
    Leave,
    Add,
    Back,
    Edit(i32),
    Delete(i32),
    Prompt,
    Done,
    Drop,
    Ghost(usize),
    Slot(u32),
}

impl Button {
    /// Срабатывает со второго щелчка.
    fn careful(self) -> bool {
        matches!(self, Button::Clear | Button::Drop)
    }

    fn icon(self) -> Option<(&'static str, [f32; 2])> {
        Some(match self {
            Button::Clear | Button::Drop | Button::Delete(_) => (CREATE_ICONS, [16.0, 0.0]),
            Button::Open => (ICONS, [16.0, 16.0]),
            Button::Leave | Button::Back | Button::Done => (CREATE_ICONS, [0.0, 16.0]),
            Button::Add => (CREATE_ICONS, [0.0, 0.0]),
            Button::Edit(_) => (ICONS, [0.0, 16.0]),
            _ => return None,
        })
    }
}

/// Правка одной клавиши поверх обоих окон.
#[derive(Default)]
struct Draft {
    code: Option<i32>,
    items: [Compound; 2],
    waiting: bool,
}

struct Window {
    pos: Pos,
    keys: Vec<Entry>,
    list: bool,
    draft: Option<Draft>,
    scroll: f32,
    shown: [f32; 2],
    armed: Option<Button>,
    /// Предмет на курсоре; настоящий остаётся в рюкзаке.
    carried: Option<Compound>,
    corner: [f32; 2],
    down: bool,
    close: bool,
}

static WINDOW: Mutex<Option<Window>> = Mutex::new(None);

fn inside(m: [f32; 2], [x, y, w, h]: [f32; 4]) -> bool {
    (x..x + w).contains(&m[0]) && (y..y + h).contains(&m[1])
}

impl Window {
    fn new(pos: Pos, keys: Vec<Entry>) -> Window {
        Window { pos, keys, list: false, draft: None, scroll: 0.0, shown: [0.0; 2], armed: None, carried: None, corner: [0.0; 2], down: false, close: false }
    }

    fn limit(&self) -> f32 {
        (self.keys.len() as f32 - 4.0).max(0.0) * LINE
    }

    fn row(&self, i: usize, scroll: f32) -> [f32; 2] {
        [self.corner[0] + 12.0, self.corner[1] - 15.0 - scroll + i as f32 * LINE]
    }

    /// Кнопки главного окна или списка, какие на виду.
    fn back(&self, scroll: f32) -> Vec<(Button, [f32; 4])> {
        let [x, y] = self.corner;
        let mut out = Vec::new();
        if !self.list {
            for (i, row) in ROWS.iter().enumerate() {
                let mut left = x + 8.0;
                for (code, wide) in *row {
                    out.push((Button::Key(*code), [left, y + 21.0 + 14.0 * i as f32, *wide, 14.0]));
                    left += wide;
                }
            }
            let low = y + SIZE[1] - 24.0;
            for (b, at) in [(Button::Clear, 8.0), (Button::Open, SIZE[0] - 62.0), (Button::Leave, SIZE[0] - 33.0)] {
                out.push((b, [x + at, low, 18.0, 18.0]));
            }
            return out;
        }
        let top = y - 40.0;
        for (b, at) in [(Button::Clear, 8.0), (Button::Add, LIST[0] - 54.0), (Button::Back, LIST[0] - 25.0)] {
            out.push((b, [x + at, top + LIST[1] - 24.0, 18.0, 18.0]));
        }
        for (i, e) in self.keys.iter().enumerate() {
            let [rx, ry] = self.row(i, scroll);
            // Видна только полоса списка; по краю щёлкнуть нельзя, как и увидеть.
            let (from, to) = ((ry + 6.0).max(top + 20.0), (ry + 24.0).min(top + LIST[1] - 35.0));
            if from < to {
                out.push((Button::Edit(e.code), [rx + 167.0, from, 18.0, to - from]));
                out.push((Button::Delete(e.code), [rx + 190.0, from, 18.0, to - from]));
            }
        }
        out
    }

    fn front(&self) -> Vec<(Button, [f32; 4])> {
        let [x, y] = [self.corner[0] + 11.0, self.corner[1] - 31.0];
        let mut out = vec![(Button::Prompt, [x + 19.0, y + 32.0, 68.0, 16.0]), (Button::Done, [x + 156.0, y + 31.0, 18.0, 18.0]), (Button::Drop, [x + 179.0, y + 31.0, 18.0, 18.0])];
        out.extend([0, 1].map(|i| (Button::Ghost(i), [x + 94.0 + 18.0 * i as f32, y + 32.0, 16.0, 16.0])));
        out.extend((0..36).map(|i| {
            let (column, row) = (i % 9, i / 9);
            let down = if row == 0 { 58.0 } else { 18.0 * (row - 1) as f32 };
            (Button::Slot(i), [self.corner[0] + 38.0 + 18.0 * column as f32, self.corner[1] + 59.0 + down, 16.0, 16.0])
        }));
        out
    }

    fn at(&self, m: [f32; 2]) -> Option<Button> {
        let all = if self.draft.is_some() { self.front() } else { self.back(self.shown[1]) };
        all.into_iter().find(|(_, r)| inside(m, *r)).map(|(b, _)| b)
    }

    /// Взять клавишу в правку: из списка она уходит до подтверждения.
    fn edit(&mut self, code: Option<i32>) {
        let old = code.and_then(|c| self.keys.iter().position(|e| e.code == c)).map(|i| self.keys.remove(i));
        self.draft = Some(Draft { code, items: old.map(|e| e.items).unwrap_or_default(), waiting: false });
        self.carried = None;
    }

    fn keep(&mut self) {
        if let Some(Draft { code: Some(code), items, .. }) = self.draft.take() {
            put(&mut self.keys, Entry { code, items });
        }
        self.carried = None;
    }

    /// Щелчок; `slot` — что лежит в ячейке рюкзака. `true` — очистить машинку на сервере.
    fn press(&mut self, b: Button, slot: Option<Compound>, shift: bool) -> bool {
        if b.careful() && self.armed != Some(b) {
            self.armed = Some(b);
            return false;
        }
        self.armed = None;
        match b {
            Button::Key(code) | Button::Edit(code) => self.edit(Some(code)),
            Button::Add => self.edit(None),
            Button::Clear => {
                self.keys.clear();
                return true;
            }
            Button::Open => self.list = true,
            Button::Back => self.list = false,
            Button::Leave => self.close = true,
            Button::Delete(code) => self.keys.retain(|e| e.code != code),
            Button::Done => self.keep(),
            Button::Drop => (self.draft, self.carried) = (None, None),
            Button::Prompt => {
                if let Some(d) = &mut self.draft {
                    d.waiting = !d.waiting;
                }
            }
            Button::Ghost(i) => {
                if let Some(d) = &mut self.draft {
                    d.items[i] = self.carried.clone().unwrap_or_default();
                }
            }
            Button::Slot(_) if shift => {
                if let (Some(item), Some(d)) = (slot, &mut self.draft)
                    && let Some(free) = d.items.iter_mut().find(|i| i.is_empty())
                {
                    *free = item;
                }
            }
            // Своя ячейка и пустая кладут предмет обратно, другая — меняет его на свой (`GhostItemMenu.clicked`).
            Button::Slot(_) => self.carried = if self.carried == slot { None } else { slot },
        }
        false
    }
}

pub fn open(host: &mut dyn ClientHost, pos: Pos, keys: Vec<Entry>) -> bool {
    let open = host.mod_screen_open(MOD);
    if open {
        *lock(&WINDOW) = Some(Window::new(pos, keys));
    }
    open
}

pub fn client_tick(host: &mut dyn ClientHost) {
    let open = host.mod_screen() == Some(MOD);
    let gone = {
        let mut window = lock(&WINDOW);
        let Some(w) = &mut *window else { return };
        w.scroll = w.scroll.clamp(0.0, w.limit());
        w.shown = [w.shown[1], w.shown[1] + (w.scroll - w.shown[1]) * 0.8];
        if w.close || !open { window.take() } else { None }
    };
    let Some(mut w) = gone else { return };
    if open {
        host.mod_screen_close(MOD);
    }
    w.keep();
    typewriter::finish(w.pos, &w.keys);
}

fn mine(host: &dyn ClientHost) -> bool {
    host.mod_screen() == Some(MOD)
}

fn item(host: &dyn ClientHost, draw: &mut dyn DrawContext, item: &Compound, at: [f32; 2]) {
    if !item.is_empty() && let Some(s) = ItemStack::from_nbt(host, item) {
        draw.item_stack(&s, at, 16.0);
    }
}

fn slots(host: &dyn ClientHost) -> Vec<(u32, ItemStack)> {
    // `inventory_slots` отвечает только серверу; клиенту виден рюкзак открытого окна игрока (46 ячеек).
    let Some(menu) = host.local_player().and_then(|p| p.container_menu(host)).filter(|m| m.slot_count(host) == Some(46)) else { return Vec::new() };
    (0..36).filter_map(|i| Some((i, menu.slot(host, if i < 9 { i as usize + 36 } else { i as usize })??))).collect()
}

fn icon_button(draw: &mut dyn DrawContext, w: &Window, b: Button, [x, y]: [f32; 2], over: bool, active: bool) {
    let Some((sheet, [u, v])) = b.icon() else { return };
    let shade = match (active, over, w.down) {
        (false, ..) => 90.0,
        (_, true, true) => 36.0,
        (_, true, false) => 18.0,
        _ => 0.0,
    };
    draw.sprite("create:gui/widgets", [shade, 0.0, 18.0, 18.0], [x, y, 18.0, 18.0], None);
    draw.sprite(sheet, [u, v, 16.0, 16.0], [x + 1.0, y + 1.0, 16.0, 16.0], None);
}

fn tr(host: &dyn ClientHost, key: &str) -> String {
    host.translate(&format!("simulated.linked_typewriter.{key}")).unwrap_or_default()
}

pub fn render(host: &dyn ClientHost, draw: &mut dyn DrawContext, mouse: [f32; 2], partial: f32) {
    if !mine(host) {
        return;
    }
    let mut window = lock(&WINDOW);
    let Some(w) = &mut *window else { return };
    let size = draw.size();
    w.corner = [((size[0] - SIZE[0]) / 2.0).floor(), ((size[1] - SIZE[1]) / 2.0).floor()];
    let w = &*w;
    draw.fill_gradient([0.0, 0.0, size[0], size[1]], 0xC010_1010, 0xD010_1010);
    let over = w.at(mouse);
    if w.list {
        list(host, draw, w, over, w.shown[0] + (w.shown[1] - w.shown[0]) * partial);
    } else {
        main(host, draw, w, over);
    }
    if let Some(d) = &w.draft {
        draw.fill_gradient([0.0, 0.0, size[0], size[1]], 0xC010_1010, 0xD010_1010);
        draft(host, draw, w, d, over, mouse);
    }
    if let Some(b) = w.armed.filter(|b| over == Some(*b)) {
        let mut style = mod_api::text::TextStyle::default();
        style.color = Some("#ff0000".into());
        let key = if b == Button::Clear { "confirm_delete_all" } else { "delete.key" };
        let _ = draw.gui_tooltip(&[Text::literal(tr(host, key)).with_style(style)], mouse);
    }
}

fn main(host: &dyn ClientHost, draw: &mut dyn DrawContext, w: &Window, over: Option<Button>) {
    let [x, y] = w.corner;
    draw.sprite(SHEET, [0.0, 0.0, SIZE[0], SIZE[1]], [x, y, SIZE[0], SIZE[1]], None);
    let title = tr(host, "title");
    draw.text(&title, [x + SIZE[0] / 2.0 - (draw.text_width(&title) / 2.0).floor(), y + 4.0], 0xFF59_2424, false);
    if w.draft.is_none() && let Some(key) = Identifier::parse(ID).ok().and_then(|id| host.item_key(&id)) {
        draw.item(key, [x + SIZE[0] + 4.0, y + SIZE[1] - 56.0], 60.0);
    }
    let active = w.draft.is_none();
    let mut hint = None;
    for (b, [bx, by, wide, _]) in w.back(0.0) {
        let on = active && over == Some(b);
        let Button::Key(code) = b else {
            icon_button(draw, w, b, [bx, by], on, active);
            continue;
        };
        let bound = w.keys.iter().find(|e| e.code == code);
        let ky = by + if on { 2.0 } else { 0.0 };
        let [start, middle, end] = if bound.is_some() { [60.0, 66.0, 68.0] } else { [73.0, 79.0, 81.0] };
        draw.sprite(SHEET, [start, 127.0, 6.0, 14.0], [bx, ky, 6.0, 14.0], None);
        for i in 0..((wide - 12.0) / 2.0) as i32 {
            draw.sprite(SHEET, [middle, 127.0, 2.0, 14.0], [bx + 6.0 + 2.0 * i as f32, ky, 2.0, 14.0], None);
        }
        draw.sprite(SHEET, [end, 127.0, 6.0, 14.0], [bx + wide - 6.0, ky, 6.0, 14.0], None);
        let arrow = [265, 263, 264, 262].iter().position(|c| *c == code);
        if let Some(i) = arrow {
            let tint = if bound.is_some() { 0xFF72_4731 } else { 0xFF51_2018 };
            draw.sprite(ICONS, [16.0 * i as f32, 32.0, 16.0, 16.0], [bx + 3.0, ky + 4.0, 16.0, 16.0], Some(tint));
        }
        if on {
            hint = Some((code, bound, bx + wide / 2.0, ky));
        }
    }
    let Some((code, bound, center, ky)) = hint else { return };
    let name = keys::label(host, code);
    let long = draw.text_width(&name);
    let wide = (long + 8.0).max(42.0);
    let high = 41.0;
    let _ = draw.gui_nine_slice("simulated:widgets/item_background", [center.floor() - (wide / 2.0).floor(), ky - high - 8.0, wide, high], WHITE);
    draw.sprite(SHEET, [36.0, 127.0, 18.0, 11.0], [center - 9.0, ky - 10.0, 18.0, 11.0], None);
    draw.sprite(SHEET, [0.0, 127.0, 36.0, 18.0], [center - 18.0, ky - high - 4.0, 36.0, 18.0], None);
    if let Some(e) = bound {
        for (i, s) in e.items.iter().enumerate() {
            item(host, draw, s, [center - 17.0 + 18.0 * i as f32, ky - high - 3.0]);
        }
    }
    draw.text(&name, [center.floor() - (long / 2.0).floor(), ky - 19.0], 0xFF00_0000, false);
}

fn list(host: &dyn ClientHost, draw: &mut dyn DrawContext, w: &Window, over: Option<Button>, scroll: f32) {
    let [x, y] = [w.corner[0], w.corner[1] - 40.0];
    draw.sprite(LIST_SHEET, [0.0, 0.0, LIST[0], LIST[1]], [x, y, LIST[0], LIST[1]], None);
    let active = w.draft.is_none();
    let clip = draw.push_clip([x, y + 20.0, LIST[0], LIST[1] - 55.0]).is_ok();
    for (i, e) in w.keys.iter().enumerate() {
        let [rx, ry] = w.row(i, scroll);
        if ry + LINE < y + 20.0 || ry > y + LIST[1] - 35.0 {
            continue;
        }
        draw.sprite(LIST_SHEET, [0.0, 225.0, 214.0, 30.0], [rx, ry, 214.0, 30.0], None);
        for (b, at) in [(Button::Edit(e.code), 167.0), (Button::Delete(e.code), 190.0)] {
            icon_button(draw, w, b, [rx + at, ry + 6.0], over == Some(b), active);
        }
        if active {
            for (k, s) in e.items.iter().enumerate() {
                item(host, draw, s, [rx + 82.0 + 18.0 * k as f32, ry + 7.0]);
            }
        }
        draw.text(&keys::label(host, e.code), [rx + 9.0, ry + 11.0], WHITE, true);
    }
    if clip {
        let _ = draw.pop_clip();
    }
    for (b, [bx, by, ..]) in w.back(scroll) {
        if matches!(b, Button::Clear | Button::Add | Button::Back) {
            icon_button(draw, w, b, [bx, by], over == Some(b), active);
        }
    }
    draw.fill_gradient([x + 7.0, y + 20.0, 224.0, 10.0], 0x7700_0000, 0);
    draw.fill_gradient([x + 7.0, y + 150.0, 224.0, 10.0], 0, 0x7700_0000);
}

fn draft(host: &dyn ClientHost, draw: &mut dyn DrawContext, w: &Window, d: &Draft, over: Option<Button>, mouse: [f32; 2]) {
    let [x, y] = [w.corner[0] + 11.0, w.corner[1] - 31.0];
    draw.sprite(SHEET, [0.0, 145.0, 214.0, 80.0], [x, y, 214.0, 80.0], None);
    let [ix, iy] = [x + 19.0, y + 72.0];
    draw.sprite(INVENTORY, [0.0, 0.0, 176.0, 108.0], [ix, iy, 176.0, 108.0], None);
    draw.text(&host.translate("container.inventory").unwrap_or_default(), [ix + 8.0, iy + 6.0], 0xFF40_4040, false);
    let own = slots(host);
    let mut tip = None;
    for (b, [bx, by, ..]) in w.front() {
        let on = over == Some(b);
        let stack = match b {
            Button::Ghost(i) => (!d.items[i].is_empty()).then(|| ItemStack::from_nbt(host, &d.items[i])).flatten(),
            Button::Slot(i) => own.iter().find(|(s, _)| *s == i).map(|(_, s)| s.clone()).filter(|s| s.count() > 0),
            Button::Prompt => {
                let text = match d.code {
                    _ if d.waiting => tr(host, "bind_screen_prompt"),
                    Some(c) => keys::label(host, c),
                    None => tr(host, "bind_new_key"),
                };
                draw.text(&text, [bx + 3.0, by + 4.0], WHITE, true);
                continue;
            }
            _ => {
                icon_button(draw, w, b, [bx, by], on, true);
                continue;
            }
        };
        if let Some(s) = &stack {
            let count = (s.count() > 1).then(|| s.count().to_string());
            let _ = draw.gui_draw_item_with(s, [bx, by], count.as_deref());
        }
        if on {
            draw.fill([bx, by, 16.0, 16.0], 0x80FF_FFFF);
            tip = stack;
        }
    }
    match (&w.carried, tip) {
        (Some(s), _) => item(host, draw, s, [mouse[0] - 8.0, mouse[1] - 8.0]),
        (None, Some(s)) => {
            let lines = mod_api::ItemResource::of(&s).tooltip(host, false, false).unwrap_or_default();
            let mut lines: Vec<_> = lines.into_iter().filter_map(|l| if let TooltipElement::Text(t, _) = l { Some(t) } else { None }).collect();
            if lines.is_empty() {
                lines.push(Text::literal(host.hover_name(&s)));
            }
            let _ = draw.gui_tooltip(&lines, mouse);
        }
        _ => {}
    }
}

fn shift(host: &dyn ClientHost) -> bool {
    host.is_key_down("key.keyboard.left.shift") || host.is_key_down("key.keyboard.right.shift")
}

pub fn button(host: &dyn ClientHost, mouse: [f32; 2], released: bool) -> bool {
    if !mine(host) {
        return false;
    }
    let mut window = lock(&WINDOW);
    let Some(w) = &mut *window else { return false };
    w.down = !released;
    if released {
        return true;
    }
    let Some(b) = w.at(mouse) else {
        // Мимо кнопок: взведённая остывает, предмет с курсора пропадает.
        (w.armed, w.carried) = (None, None);
        return true;
    };
    let slot = match b {
        Button::Slot(i) => slots(host).into_iter().find(|(s, _)| *s == i).map(|(_, s)| s).filter(|s| s.count() > 0).and_then(|mut s| {
            let _ = s.set_count(1);
            s.to_nbt(host)
        }),
        _ => None,
    };
    if w.press(b, slot, shift(host)) {
        typewriter::save(w.pos, &[], true);
    }
    if !matches!(b, Button::Slot(_) | Button::Ghost(_)) {
        let _ = host.play_local_sound(&SoundPlay::ui("minecraft:ui.button.click"), 0);
    }
    true
}

pub fn scroll(host: &dyn ClientHost, by: f64) -> bool {
    if !mine(host) {
        return false;
    }
    let mut window = lock(&WINDOW);
    let Some(w) = &mut *window else { return false };
    if w.list && w.draft.is_none() && by != 0.0 {
        w.scroll = (w.scroll - 19.0 * by.signum() as f32).clamp(0.0, w.limit());
    }
    true
}

pub fn key(host: &dyn ClientHost, key: &str) -> bool {
    if !mine(host) {
        return false;
    }
    let mut window = lock(&WINDOW);
    let Some(w) = &mut *window else { return false };
    let Some(code) = keys::code(key).filter(|c| *c != keys::ESCAPE) else { return false };
    if let Some(d) = w.draft.as_mut().filter(|d| d.waiting) {
        (d.code, d.waiting) = (Some(code), false);
        return true;
    }
    let inventory = crate::altitude_sensor::inventory_key(host, key);
    w.close |= inventory;
    inventory
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stack(id: &str) -> Compound {
        Compound::from_iter([("id".into(), mod_api::Tag::String(id.into()))])
    }

    fn window(codes: &[i32]) -> Window {
        Window::new([0; 3], codes.iter().map(|c| Entry { code: *c, items: [stack("a:a"), stack("a:b")] }).collect())
    }

    #[test]
    fn keyboard_fits_the_picture() {
        let w = window(&[]);
        let mut seen = std::collections::HashSet::new();
        for (row, wide) in ROWS.iter().zip([222.0; 5]) {
            assert_eq!(row.iter().map(|k| k.1).sum::<f32>(), wide);
            for (code, wide) in *row {
                assert!(seen.insert(*code) && keys::name(*code).is_some() && wide % 2.0 == 0.0, "{code}");
            }
        }
        for (b, r) in w.back(0.0) {
            assert_eq!(w.at([r[0] + r[2] / 2.0, r[1] + 1.0]), Some(b));
        }
    }

    #[test]
    fn deleting_takes_two_clicks() {
        let mut w = window(&[81, 87]);
        assert!(!w.press(Button::Clear, None, false));
        assert_eq!(w.keys.len(), 2);
        // Другая кнопка между щелчками сбивает взвод.
        w.press(Button::Open, None, false);
        assert!(!w.press(Button::Clear, None, false));
        assert!(w.press(Button::Clear, None, false));
        assert!(w.keys.is_empty());
    }

    #[test]
    fn a_key_is_edited_and_moved() {
        let mut w = window(&[81, 87]);
        w.press(Button::Key(81), None, false);
        assert_eq!(w.keys.len(), 1);
        assert_eq!(w.draft.as_ref().unwrap().items[1], stack("a:b"));
        w.press(Button::Slot(3), Some(stack("a:c")), false);
        w.press(Button::Ghost(0), None, false);
        // Та же клавиша у другой записи: новая её заменяет.
        w.draft.as_mut().unwrap().code = Some(87);
        w.press(Button::Done, None, false);
        assert_eq!(w.keys, [Entry { code: 87, items: [stack("a:c"), stack("a:b")] }]);
        assert!(w.carried.is_none() && w.draft.is_none());
    }

    #[test]
    fn a_dropped_or_nameless_key_is_gone() {
        let mut w = window(&[81]);
        w.press(Button::Edit(81), None, false);
        w.press(Button::Drop, None, false);
        assert!(w.draft.is_some());
        w.press(Button::Drop, None, false);
        assert!(w.keys.is_empty() && w.draft.is_none());
        w.press(Button::Add, None, false);
        w.press(Button::Slot(0), Some(stack("a:c")), true);
        assert_eq!(w.draft.as_ref().unwrap().items, [stack("a:c"), Compound::default()]);
        w.press(Button::Done, None, false);
        assert!(w.keys.is_empty());
    }

    #[test]
    fn hidden_lines_do_not_answer() {
        let mut w = window(&(49..=57).collect::<Vec<_>>());
        w.list = true;
        assert_eq!(w.limit(), 5.0 * LINE);
        let codes = |w: &Window, s: f32| w.back(s).into_iter().filter_map(|(b, _)| if let Button::Edit(c) = b { Some(c) } else { None }).collect::<Vec<_>>();
        assert_eq!(codes(&w, 0.0), [49, 50, 51, 52]);
        assert_eq!(codes(&w, w.limit()), [54, 55, 56, 57]);
    }
}
