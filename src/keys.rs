//! Клавиши: номера GLFW, под которыми их хранит машинка, и имена, которыми их зовёт игра.

use mod_api::{ClientHost, Text};

/// Номер, имя без `key.keyboard.` и подпись; пустая подпись — перевод из языка игры.
const KEYS: &[(i32, &str, &str)] = &[
    (32, "space", ""),
    (39, "apostrophe", "'"),
    (44, "comma", ","),
    (45, "minus", "-"),
    (46, "period", "."),
    (47, "slash", "/"),
    (59, "semicolon", ";"),
    (61, "equal", "="),
    (91, "left.bracket", "["),
    (92, "backslash", "\\"),
    (93, "right.bracket", "]"),
    (96, "grave.accent", "`"),
    (161, "world.1", ""),
    (162, "world.2", ""),
    (ESCAPE, "escape", ""),
    (257, "enter", ""),
    (258, "tab", ""),
    (BACKSPACE, "backspace", ""),
    (260, "insert", ""),
    (261, "delete", ""),
    (262, "right", ""),
    (263, "left", ""),
    (264, "down", ""),
    (265, "up", ""),
    (266, "page.up", ""),
    (267, "page.down", ""),
    (268, "home", ""),
    (269, "end", ""),
    (280, "caps.lock", ""),
    (281, "scroll.lock", ""),
    (282, "num.lock", ""),
    (283, "print.screen", ""),
    (284, "pause", ""),
    (330, "keypad.period", ""),
    (331, "keypad.divide", ""),
    (332, "keypad.multiply", ""),
    (333, "keypad.subtract", ""),
    (334, "keypad.add", ""),
    (335, "keypad.enter", ""),
    (336, "keypad.equal", ""),
    (340, "left.shift", ""),
    (341, "left.control", ""),
    (342, "left.alt", ""),
    (343, "left.win", ""),
    (344, "right.shift", ""),
    (345, "right.control", ""),
    (346, "right.alt", ""),
    (347, "right.win", ""),
    (348, "application", ""),
];

pub const ESCAPE: i32 = 256;
pub const BACKSPACE: i32 = 259;

/// Номер клавиши по имени `key.keyboard.*`; мышь и неизвестные — `None`.
pub fn code(name: &str) -> Option<i32> {
    let name = name.strip_prefix("key.keyboard.")?;
    let one = |s: &str| match s.as_bytes() {
        [c] => Some(i32::from(*c)),
        _ => None,
    };
    if let Some(c) = one(name).filter(|c| (48..58).contains(c) || (97..123).contains(c)) {
        return Some(if c >= 97 { c - 32 } else { c });
    }
    if let Some(c) = name.strip_prefix("keypad.").and_then(one).filter(|c| (48..58).contains(c)) {
        return Some(c - 48 + 320);
    }
    if let Some(n) = name.strip_prefix('f').and_then(|n| n.parse::<i32>().ok()).filter(|n| (1..=25).contains(n)) {
        return Some(289 + n);
    }
    if name == "menu" {
        return Some(348);
    }
    KEYS.iter().find(|k| k.1 == name).map(|k| k.0)
}

/// Имя клавиши по номеру.
pub fn name(code: i32) -> Option<String> {
    let short = match code {
        48..=57 | 65..=90 => char::from(code as u8).to_ascii_lowercase().to_string(),
        290..=314 => format!("f{}", code - 289),
        320..=329 => format!("keypad.{}", code - 320),
        _ => KEYS.iter().find(|k| k.0 == code)?.1.to_owned(),
    };
    Some(format!("key.keyboard.{short}"))
}

/// Подпись, как в настройках управления.
pub fn label(host: &dyn ClientHost, code: i32) -> String {
    if let Some(short) = sign(code) {
        return short;
    }
    let name = name(code).unwrap_or_else(|| "key.keyboard.unknown".into());
    // У этой клавиши GLFW и язык игры расходятся в имени.
    let key = if code == 348 { "key.keyboard.menu" } else { &name };
    host.translate(key).unwrap_or(name.clone())
}

/// То же для надписи с сервера.
pub fn text(code: i32) -> Text {
    let translated = || if code == 348 { "key.keyboard.menu".into() } else { name(code).unwrap_or_default() };
    sign(code).map_or_else(|| Text::translate(&translated(), vec![]), Text::literal)
}

fn sign(code: i32) -> Option<String> {
    match code {
        48..=57 | 65..=90 => Some(char::from(code as u8).to_string()),
        290..=314 => Some(format!("F{}", code - 289)),
        _ => KEYS.iter().find(|k| k.0 == code && !k.2.is_empty()).map(|k| k.2.to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_numbers_are_a_pair() {
        for c in 0..400 {
            if let Some(n) = name(c) {
                assert_eq!(code(&n), Some(c), "{n}");
            }
        }
        for (n, c) in [("q", 81), ("0", 48), ("f1", 290), ("f", 70), ("f12", 301), ("keypad.7", 327), ("left.shift", 340), ("menu", 348)] {
            assert_eq!(code(&format!("key.keyboard.{n}")), Some(c), "{n}");
        }
        for n in ["key.mouse.left", "key.keyboard.unknown", "q", "key.keyboard.f26", "key.keyboard."] {
            assert_eq!(code(n), None, "{n}");
        }
        assert_eq!(sign(81).as_deref(), Some("Q"));
        assert_eq!(sign(32), None);
    }
}
