//! Подсказки предметов: сводка по Shift, управление по Ctrl, нагрузка и мощность, свойства блока в очках.
//!
//! По `ItemDescription`, `KineticStats`, `TooltipHelper` Create и `KineticStatsMixin`, `BlockPropertiesTooltip`
//! Create Simulated. physblock то же самое делает только для предметов `create:`. Тексты — из jar модов.

use crate::materials::{self, Material};
use mod_api::text::TextStyle;
use mod_api::HostBlockStates as _;
use mod_api::{ClientHost, StateCollision, Text, TooltipElement};
use physblock::api::goggles;

/// Обычный цвет и цвет `_выделенного_`.
type Palette = [&'static str; 2];
const STANDARD: Palette = ["#C9974C", "#F1DD79"];
/// `SimColors.EPIC_OURPLE` и цвет редкости.
const EPIC: Palette = ["#A500AA", "light_purple"];
/// `SimColors.NUH_UH_RED`.
const RED: &str = "#FF7171";
const WIDTH: f32 = 200.0;
const BLOCKS: &str = "physblock_aeronautics";

/// Откуда у блока нагрузка: id, нагрузка на оборот, мощность на оборот, (скорость, бывает ли меньше).
struct Kinetic {
    impact: f64,
    capacity: f64,
    rpm: Option<(f64, bool)>,
}

/// Ключ описания предмета (`useKey`, `referKey`), без `.tooltip`.
fn key(id: &str) -> Option<&'static str> {
    let (space, path) = id.split_once(':')?;
    Some(match (space, path) {
        (BLOCKS, p) if p.ends_with("_nameplate") => "block.simulated.nameplate",
        (BLOCKS, p) if p.ends_with("_handle") => "block.simulated.handle",
        (BLOCKS, "linked_typewriter") => "block.simulated.linked_typewriter",
        (BLOCKS, "contraption_diagram") => "item.simulated.contraption_diagram",
        (BLOCKS, "creative_physics_staff") => "item.simulated.creative_physics_staff",
        (BLOCKS, "plunger_launcher") => "item.simulated.plunger_launcher",
        (BLOCKS, "spring") => "item.simulated.spring",
        (BLOCKS, "smart_propeller") => "block.aeronautics.smart_propeller",
        (BLOCKS, "aviators_goggles") => "item.aeronautics.aviators_goggles",
        ("offroad", "wheel_mount") => "block.offroad.wheel_mount",
        ("offroad", "small_tire") => "item.offroad.small_tire",
        ("offroad", "tire") => "item.offroad.tire",
        ("offroad", "large_tire") => "item.offroad.large_tire",
        ("offroad", "monstrous_tire") => "item.offroad.monstrous_tire",
        _ => return None,
    })
}

/// `SimStress`, `BlockStressValues`: значения по умолчанию из исходников.
fn stress(id: &str) -> Option<Kinetic> {
    let uses = |impact| Kinetic { impact, capacity: 0.0, rpm: None };
    let (space, path) = id.split_once(':')?;
    Some(match (space, path) {
        (BLOCKS, "auger_shaft" | "auger_cog") => uses(0.5),
        (BLOCKS, "propeller_bearing" | "gyroscopic_propeller_bearing" | "mounted_potato_cannon") => uses(2.0),
        (BLOCKS, "swivel_bearing" | "smart_propeller") | ("simulated", "rope_winch") | ("aeronautics", "andesite_propeller" | "wooden_propeller") => uses(4.0),
        (BLOCKS, "borehead_bearing") => uses(8.0),
        (BLOCKS, "torsion_spring") => Kinetic { impact: 16.0, capacity: 8.0, rpm: None },
        ("offroad", "wheel_mount") => uses(16.0),
        (BLOCKS, "steering_wheel") => Kinetic { impact: 0.0, capacity: 16.0, rpm: Some((16.0, false)) },
        (BLOCKS, p) if p.ends_with("_portable_engine") => Kinetic { impact: 0.0, capacity: 64.0, rpm: Some((32.0, false)) },
        _ => return None,
    })
}

/// `CustomStressImpactTooltipProvider`: длина полосы и за что платят оборотами.
fn dynamic(id: &str) -> Option<(usize, &'static str)> {
    Some(match id.strip_prefix(BLOCKS)?.strip_prefix(':')? {
        "propeller_bearing" | "gyroscopic_propeller_bearing" => (3, "aeronautics.propeller.sails"),
        "borehead_bearing" => (4, "offroad.tooltip.borehead_bearing_stress"),
        _ => return None,
    })
}

fn styled(text: &str, color: &str) -> Text {
    let mut style = TextStyle::default();
    style.color = Some(color.into());
    Text::literal(text).with_style(style)
}

/// Первая подстановка в переводе.
fn fill(text: &str, arg: &str) -> String {
    text.replacen("%1$s", arg, 1).replacen("%s", arg, 1).replace("%%", "%")
}

/// `cutTextComponent`: строки не шире `WIDTH`; кусок — текст и выделен ли он.
fn cut(text: &str, width: &dyn Fn(&str) -> f32) -> Vec<Vec<(String, bool)>> {
    let (mut out, mut lit) = (Vec::new(), false);
    for part in text.split('\n') {
        let (mut line, mut used): (Vec<(String, bool)>, f32) = (Vec::new(), 0.0);
        for word in part.split_inclusive(' ') {
            let wide = width(&word.replace('_', ""));
            if used > 0.0 && used + wide > WIDTH {
                out.push(std::mem::take(&mut line));
                used = 0.0;
            }
            used += wide;
            for (i, piece) in word.split('_').enumerate() {
                lit ^= i > 0;
                match line.last_mut() {
                    _ if piece.is_empty() => {}
                    Some((t, l)) if *l == lit => t.push_str(piece),
                    _ => line.push((piece.to_owned(), lit)),
                }
            }
        }
        out.push(line);
    }
    out
}

/// Чем подсказка смотрит на игру: в тестах заменяется.
struct Look<'a> {
    text: &'a dyn Fn(&str) -> Option<String>,
    width: &'a dyn Fn(&str) -> f32,
    shift: bool,
    ctrl: bool,
    goggles: bool,
    /// Русские разделители в числах.
    russian: bool,
}

impl Look<'_> {
    fn get(&self, key: &str) -> String {
        (self.text)(key).unwrap_or_else(|| key.to_owned())
    }

    fn number(&self, v: f64) -> String {
        number(v, self.russian)
    }

    /// `ItemDescription.Builder.build` для нажатых сейчас клавиш.
    fn description(&self, key: &str, palette: Palette) -> Vec<Text> {
        let get = |s: &str| (self.text)(&format!("{key}.tooltip.{s}"));
        let pairs = |head: &str, body: &str| -> Vec<(String, String)> { (1..100).map_while(|i| get(&format!("{head}{i}")).map(|h| (h, get(&format!("{body}{i}")).unwrap_or_default()))).collect() };
        let put = |text: &str, indent: &str, out: &mut Vec<Text>| {
            for row in cut(text, self.width) {
                out.push(row.into_iter().fold(Text::literal(indent), |line, (part, lit)| line.append(styled(&part, palette[usize::from(lit)]))));
            }
        };
        let Some(summary) = get("summary") else { return Vec::new() };
        let controls = pairs("control", "action");
        let ctrl = self.ctrl && !self.shift && !controls.is_empty();
        let hold = |line: &str, name: &str, on: bool| {
            let text = self.get(line);
            let (a, b) = text.split_once("%1$s").or_else(|| text.split_once("%s")).unwrap_or((&text, ""));
            styled(a, "dark_gray").append(styled(&self.get(name), if on { "white" } else { "gray" })).append(styled(b, "dark_gray"))
        };
        let mut out = vec![hold("create.tooltip.holdForDescription", "create.tooltip.keyShift", self.shift)];
        if !controls.is_empty() {
            out.push(hold("create.tooltip.holdForControls", "create.tooltip.keyCtrl", ctrl));
        }
        let list = if self.shift {
            out.push(Text::literal(""));
            put(&summary, "", &mut out);
            let list = pairs("condition", "behaviour");
            if !list.is_empty() {
                out.push(Text::literal(""));
            }
            list
        } else if ctrl {
            out.push(Text::literal(""));
            controls
        } else {
            Vec::new()
        };
        for (head, body) in list {
            out.push(styled(&head, "gray"));
            put(&body, " ", &mut out);
        }
        out
    }

    /// `KineticStats.getKineticStats`. Пороги — настройки Create по умолчанию.
    fn kinetic(&self, id: &str) -> Vec<Text> {
        let Some(k) = stress(id) else { return Vec::new() };
        let bar = |full: usize, all: usize| format!(" {}{} ", "\u{2588}".repeat(full), "\u{2592}".repeat(all - full));
        let level = |v: f64, medium: f64, high: f64| usize::from(v >= medium) + usize::from(v >= high);
        const NAMES: [&str; 3] = ["low", "medium", "high"];
        const COLORS: [&str; 3] = ["yellow", "gold", "red"];
        let amount = |v: f64| format!("{}x {}", self.number(v), self.get("create.generic.unit.rpm"));
        let mut out = vec![Text::literal("")];
        if k.impact > 0.0 {
            let at = level(k.impact, 4.0, 8.0);
            out.push(styled(&self.get("create.tooltip.stressImpact"), "gray"));
            let text = match (dynamic(id), self.goggles) {
                (Some((len, what)), true) => format!("{}{} x {}", bar(len, len), amount(k.impact), self.get(what)),
                // Миксин оригинала начинает строку заново, поэтому полосы здесь нет.
                (Some(_), false) => format!(" {}", self.get("simulated.tooltip.dynamic_stress_impact")),
                (None, true) => bar(at + 1, 3) + &amount(k.impact),
                (None, false) => bar(at + 1, 3) + &self.get(&format!("create.tooltip.stressImpact.{}", NAMES[at])),
            };
            out.push(styled(&text, COLORS[at]));
        }
        if k.capacity > 0.0 {
            let at = level(k.capacity, 256.0, 1024.0);
            out.push(styled(&self.get("create.tooltip.capacityProvided"), "gray"));
            let text = if self.goggles { amount(k.capacity) } else { self.get(&format!("create.tooltip.capacityProvided.{}", NAMES[at])) };
            out.push(styled(&(bar(at + 1, 3) + &text), COLORS[2 - at]));
            if let Some((rpm, less)) = k.rpm.filter(|_| self.goggles) {
                let amount = self.number(k.capacity * rpm) + &self.get("create.generic.unit.stress");
                let amount = if less { fill(&self.get("create.tooltip.up_to"), &amount) } else { amount };
                out.push(styled(&format!(" -> {amount}"), "dark_gray"));
            }
        }
        out
    }

    /// `BlockPropertiesTooltip.appendTooltip`: чем блок отличается на физическом теле.
    fn properties(&self, id: &str, m: &Material, solid: bool) -> Vec<Text> {
        let mut out = Vec::new();
        let mut add = |key: &str, color: &str, value: Option<(&str, f64)>| {
            let line = Text::literal(" ").append(styled(&self.get(&format!("simulated.tooltip.{key}")), color));
            out.push(match value {
                Some((unit, v)) => line.append(styled(&format!(" ({})", fill(&self.get(&format!("simulated.unit.{unit}")), &self.number(v))), "dark_gray")),
                None => line,
            });
        };
        let mass = if solid { m.mass } else { 0.0 };
        let word = match mass {
            1.0 => None,
            m if m <= 0.0 => Some(("mass.none", "gray")),
            m if m <= 0.25 => Some(("mass.super_light", "aqua")),
            m if m <= 0.5 => Some(("mass.light", "green")),
            m if m < 4.0 => Some(("mass.heavy", "yellow")),
            m if m < 50.0 => Some(("mass.super_heavy", RED)),
            _ => Some(("mass.absurdly_heavy", RED)),
        };
        if let Some((key, color)) = word {
            add(key, color, Some(("mass", mass)));
        }
        if m.friction != 1.0 {
            let (key, color) = if m.friction < 1.0 { ("friction.slippery", "aqua") } else { ("friction.sticky", "dark_green") };
            add(key, color, Some(("friction", m.friction)));
        }
        if m.restitution != 0.0 {
            add("bouncy", "green", Some(("restitution", m.restitution * 100.0)));
        }
        if m.fragile {
            add("fragile", RED, None);
        }
        // Тег `aeronautics:airtight`: оболочки и шерсть.
        if id.starts_with(BLOCKS) && id.ends_with("_envelope") || id.starts_with("minecraft:") && id.ends_with("_wool") {
            add("airtight", "white", None);
        }
        if let Some(f) = m.floating.filter(|f| f.lift_strength > 0.0) {
            add("floating", "dark_green", Some(("floating", f.lift_strength)));
        }
        out
    }
}

/// До сотых, с разделителями тысяч.
fn number(v: f64, russian: bool) -> String {
    let (group, point) = if russian { ('\u{a0}', ',') } else { (',', '.') };
    let hundredths = (v.abs() * 100.0).round_ties_even() as u64;
    let whole = (hundredths / 100).to_string();
    let mut out = if v < 0.0 && hundredths > 0 { "-".to_owned() } else { String::new() };
    for (i, c) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i) % 3 == 0 {
            out.push(group);
        }
        out.push(c);
    }
    let part = format!("{:02}", hundredths % 100);
    let part = part.trim_end_matches('0');
    if !part.is_empty() {
        out.push(point);
        out += part;
    }
    out
}

/// Есть ли у блока столкновения (`hasCollision`).
fn solid(host: &dyn ClientHost, block: mod_api::BlockKey) -> bool {
    let shape = host.block_state_default(block).and_then(|s| host.block_states().collision(s));
    !matches!(shape, Some(StateCollision::Fixed(b)) if b.is_empty())
}

pub fn gather(host: &dyn ClientHost, e: &mut mod_api::RenderTooltipGatherComponentsEvent<'_>) {
    let item = e.stack.item();
    let id = item.id(host).to_string();
    let held = host.modifiers();
    let look = Look {
        text: &|k| host.translate(k),
        width: &|s| host.text_width(&Text::literal(s)).unwrap_or(0) as f32,
        shift: held.shift(),
        ctrl: held.control(),
        goggles: goggles::worn(host),
        russian: host.client_session().client_language().is_some_and(|l| l.starts_with("ru")),
    };
    let line = |t| TooltipElement::Text(t, u32::MAX);
    if let Some(key) = key(&id) {
        let palette = if key.ends_with("creative_physics_staff") { EPIC } else { STANDARD };
        let at = e.elements.len().min(1);
        e.elements.splice(at..at, look.description(key, palette).into_iter().map(line));
    }
    e.elements.extend(look.kinetic(&id).into_iter().map(line));
    if look.goggles
        && let Some(block) = host.item_block(item)
    {
        let id = block.id(host).to_string();
        e.elements.extend(look.properties(&id, &materials::of(&id), solid(host, block)).into_iter().map(line));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(key: &str) -> Option<String> {
        Some(
            match key {
                "create.tooltip.holdForDescription" => "Hold [%1$s] for Summary",
                "create.tooltip.holdForControls" => "Hold [%1$s] for Controls",
                "create.tooltip.keyShift" => "Shift",
                "create.tooltip.keyCtrl" => "Ctrl",
                "create.tooltip.stressImpact" => "Kinetic Stress Impact:",
                "create.tooltip.stressImpact.medium" => "Moderate",
                "create.tooltip.capacityProvided" => "Kinetic Stress Capacity:",
                "create.tooltip.capacityProvided.low" => "Small",
                "create.generic.unit.rpm" => "RPM",
                "create.generic.unit.stress" => "su",
                "simulated.tooltip.dynamic_stress_impact" => "Dynamic",
                "offroad.tooltip.borehead_bearing_stress" => "Rock Cutting Wheels",
                "simulated.tooltip.mass.super_heavy" => "Super Heavy",
                "simulated.tooltip.mass.none" => "Massless",
                "simulated.tooltip.friction.sticky" => "Sticky",
                "simulated.tooltip.bouncy" => "Bouncy",
                "simulated.unit.mass" => "%s kpg",
                "simulated.unit.friction" => "%s \u{3bc}",
                "simulated.unit.restitution" => "%s%%",
                "t.tooltip.summary" => "One _two three_ four",
                "t.tooltip.condition1" => "When used",
                "t.tooltip.behaviour1" => "_Does_ it",
                "t.tooltip.control1" => "Click",
                "t.tooltip.action1" => "Acts",
                _ => return None,
            }
            .to_owned(),
        )
    }

    fn look(shift: bool, ctrl: bool, goggles: bool) -> Look<'static> {
        Look { text: &words, width: &|s| s.chars().count() as f32 * 6.0, shift, ctrl, goggles, russian: false }
    }

    fn plain(all: &[Text]) -> Vec<String> {
        all.iter().map(|t| t.plain()).collect()
    }

    #[test]
    fn long_lines_are_cut_and_keep_the_highlight() {
        let rows = cut("aaa _bbb ccc_ ddd", &|s| s.len() as f32 * 25.0);
        assert_eq!(rows, [vec![("aaa ".to_owned(), false), ("bbb ".to_owned(), true)], vec![("ccc".to_owned(), true), (" ".to_owned(), false), ("ddd".to_owned(), false)]].map(|r| r.into_iter().fold(Vec::new(), |mut v: Vec<(String, bool)>, p| {
            match v.last_mut() {
                Some(l) if l.1 == p.1 => l.0 += &p.0,
                _ => v.push(p),
            }
            v
        })));
    }

    #[test]
    fn keys_open_the_summary_or_the_controls() {
        assert_eq!(plain(&look(false, false, false).description("t", STANDARD)), ["Hold [Shift] for Summary", "Hold [Ctrl] for Controls"]);
        assert_eq!(plain(&look(true, true, false).description("t", STANDARD)), ["Hold [Shift] for Summary", "Hold [Ctrl] for Controls", "", "One two three four", "", "When used", " Does it"]);
        assert_eq!(plain(&look(false, true, false).description("t", STANDARD))[2..], ["", "Click", " Acts"]);
        assert!(look(true, false, false).description("unknown", STANDARD).is_empty());
    }

    #[test]
    fn stress_reads_like_the_original() {
        let of = |id: &str, goggles| plain(&look(false, false, goggles).kinetic(id));
        assert_eq!(of("physblock_aeronautics:swivel_bearing", false), ["", "Kinetic Stress Impact:", " ██▒ Moderate"]);
        assert_eq!(of("physblock_aeronautics:swivel_bearing", true)[2], " ██▒ 4x RPM");
        assert_eq!(of("physblock_aeronautics:borehead_bearing", false)[2], " Dynamic");
        assert_eq!(of("physblock_aeronautics:borehead_bearing", true)[2], " ████ 8x RPM x Rock Cutting Wheels");
        assert_eq!(of("physblock_aeronautics:red_portable_engine", true)[1..], ["Kinetic Stress Capacity:", " █▒▒ 64x RPM", " -> 2,048su"]);
        assert!(of("physblock_aeronautics:white_nameplate", true).is_empty());
    }

    #[test]
    fn properties_name_only_what_is_unusual() {
        let of = |id: &str, solid| plain(&look(false, false, true).properties(id, &materials::of(id), solid));
        assert_eq!(of("minecraft:iron_block", true), [" Super Heavy (4 kpg)"]);
        assert_eq!(of("minecraft:honey_block", true), [" Sticky (1.65 \u{3bc})"]);
        assert_eq!(of("minecraft:slime_block", true), [" Bouncy (50%)"]);
        assert_eq!(of("minecraft:torch", false), [" Massless (0 kpg)"]);
        assert!(of("minecraft:dirt", true).is_empty());
    }

    #[test]
    fn numbers_are_grouped() {
        assert_eq!((number(1234567.5, false), number(1234.0, true), number(0.256, false)), ("1,234,567.5".to_owned(), "1\u{a0}234".to_owned(), "0.26".to_owned()));
    }
}
