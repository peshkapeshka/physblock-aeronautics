//! Сцены аддона проверкой physblock: разбор, проигрывание до конца, пределы, состояния блоков, ключи перевода.
//!
//! Работает только внутри physblock (модули сцен закрыты), поэтому в копии physblock: положить сюда как
//! `src/ponder/aero_test.rs`, добавить в `src/ponder.rs` `#[cfg(test)] mod aero_test;`, открыть `show::fluid_of` для
//! родителя и запустить
//! `AERO=<этот репозиторий> UPSTREAM=<исходники Simulated-Project> cargo test --lib --features horizon-mod-api/testing aero_scenes -- --nocapture`.
//! `ONLY=имя` — одна сцена, `DUMP=папка` — кадры: блоки и надписи двенадцатью снимками.
use super::{adapt, script::{Op, Script}, stage::{tests::Plain, Stage}, stage};
use mod_api::serde_json::{self, Map, Value};
use std::{collections::{BTreeMap, BTreeSet}, path::PathBuf, sync::Arc};

#[test]
fn aero_scenes() {
    let aero = PathBuf::from(std::env::var("AERO").unwrap());
    let up = PathBuf::from(std::env::var("UPSTREAM").unwrap());
    let read = |p: PathBuf| std::fs::read(&p).unwrap_or_else(|e| panic!("{p:?}: {e}"));
    let mut known: BTreeMap<String, Value> = BTreeMap::new();
    for (dir, ns) in [("create", "create"), ("simulated", "simulated"), ("aeronautics", "aeronautics"), ("offroad", "offroad")].map(|(a, n)| (stage::tests::root().join("data").join(a), n)).into_iter().chain([(aero.join("data/physblock_aeronautics"), "physblock_aeronautics")]) {
        for f in std::fs::read_dir(dir.join("horizon/block")).unwrap().flatten() {
            let name = f.file_name().into_string().unwrap();
            known.insert(format!("{ns}:{}", name.trim_end_matches(".json")), serde_json::from_slice(&read(f.path())).unwrap());
        }
    }
    let mut bad: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut files: Vec<_> = std::fs::read_dir(aero.join("assets/physblock_aeronautics/ponder/scenes")).unwrap().flatten().map(|f| f.path()).collect();
    files.sort();
    let only = std::env::var("ONLY").unwrap_or_default();
    for f in files {
        let name = f.file_stem().unwrap().to_str().unwrap().to_owned();
        if !name.contains(&only) { continue }
        let mut note = |why: String| { bad.entry(why).or_default().insert(name.clone()); };
        let s = match Script::parse(&String::from_utf8(read(f)).unwrap(), "physblock_aeronautics") { Ok(s) => Arc::new(s), Err(e) => { note(format!("разбор: {e}")); continue } };
        let (ns, path) = s.template.split_once(':').unwrap();
        let data = read(up.join(format!("{ns}/common/src/main/resources/assets/{ns}/{path}")));
        let (t, nbt) = crate::schematic_io::decode_with_data(&data).unwrap();
        let lang: Map<String, Value> = serde_json::from_slice(&read(up.join(format!("{ns}/common/src/generated/resources/assets/{ns}/lang/en_us.json")))).unwrap();
        for (_, op) in &s.steps { if let Op::Text { text, .. } = op {
            let key = if text.shared { format!("{}.ponder.shared.{}", s.lang, text.key) } else { format!("{}.ponder.{}.{}", s.lang, s.id, text.key) };
            if !lang.contains_key(&key) { note(format!("нет перевода {key}")) }
        } }
        if !lang.contains_key(&format!("{}.ponder.{}.header", s.lang, s.id)) { note("нет заголовка".into()) }
        let mk = || Stage::new(s.clone(), t.size, stage::cells(&t, crate::schematic_io::decode_with_data(&data).unwrap().1, &Plain));
        let _ = nbt;
        let mut st = mk();
        let (mut ticks, mut sparks, mut lines, mut slow) = (0, 0, 0, 0u128);
        let mut seen = BTreeSet::new();
        while !st.done() {
            let a = std::time::Instant::now();
            st.tick(&Plain);
            slow = slow.max(a.elapsed().as_micros());
            ticks += 1;
            if ticks >= 20_000 { note("не кончается".into()); break }
            if ticks % 5 == 0 { seen.extend(st.cells.iter().filter(|c| !c.1.air()).map(|(p, c)| adapt::state(&st, *p, c))); }
            if let Ok(dir) = std::env::var("DUMP") {
                use std::fmt::Write;
                let every = (s.total / 12).max(1);
                if ticks % every == every / 2 {
                    let mut out = String::new();
                    for x in st.sections.iter().filter(|x| x.visible) {
                        let (shift, turn, pivot) = x.pose(1.0);
                        for c in &x.cells { if let Some(cell) = st.cells.get(c).filter(|c| !c.air()) {
                            let mut pts = vec![];
                            for k in 0..8 { let v: [f32; 3] = std::array::from_fn(|i| c[i] as f32 + ((k >> i) & 1) as f32 - pivot[i]); let r = stage::rotate(v, turn); pts.push(std::array::from_fn::<f32, 3, _>(|i| r[i] + pivot[i] + shift[i])); }
                            writeln!(out, "B {} {}", cell.state, pts.iter().flatten().map(|v| format!("{v:.2}")).collect::<Vec<_>>().join(" ")).unwrap();
                        } }
                    }
                    for t in st.texts.iter().flatten() { writeln!(out, "T {}", t.what.key).unwrap(); }
                    std::fs::write(format!("{dir}/{name}.{:02}", ticks / every), out).unwrap();
                }
            }
            sparks = sparks.max(st.sparks.len());
            lines = lines.max(st.outlines.len());
            for x in &st.sections { if !x.pose(0.5).0.iter().all(|v| v.is_finite()) { note("не число".into()) } }
        }
        println!("{name}: {} тиков из {ticks}, шагов {}, искр {sparks}, рамок {lines}, клеток {}, тик до {slow} мкс", s.total, s.steps.len(), st.cells.len());
        if sparks > 512 { note(format!("искр {sparks}")) }
        if st.cells.len() > 4096 { note(format!("клеток {}", st.cells.len())) }
        if !st.sections.iter().any(|x| x.visible && !x.cells.is_empty()) { note("к концу пусто".into()) }
        let half = s.total / 2;
        st.seek(half, &Plain);
        let mut again = mk(); again.seek(half, &Plain);
        let dump = |st: &Stage| st.cells.iter().map(|(p, c)| (*p, c.state.clone(), c.rpm.to_bits())).collect::<Vec<_>>();
        if dump(&st) != dump(&again) { note("перемотка отличается".into()) }
        for state in &seen {
            let id = crate::kinetics::block_of(state);
            if id.starts_with("minecraft:") || super::show::fluid_of(state).is_some() { continue }
            let Some(def) = known.get(id) else { note(format!("нет блока {id}")); continue };
            let Some((_, list)) = state.trim_end_matches(']').split_once('[') else { continue };
            for kv in list.split(',') {
                let (k, v) = kv.split_once('=').unwrap();
                match &def["state_properties"][k] {
                    Value::Null if def["state_properties"].is_null() && !id.starts_with("physblock_a") => {}
                    Value::Null if matches!(k, "waterlogged" | "face" | "facing" | "axis" | "shape" | "powered") => {}
                    Value::Null => note(format!("{id}: нет свойства {k}={v}")),
                    p => {
                        let ok = match p["type"].as_str() {
                            Some("int") => v.parse::<i64>().is_ok_and(|v| p["min"].as_i64().is_none_or(|m| v >= m) && p["max"].as_i64().is_none_or(|m| v <= m)),
                            Some("bool") => matches!(v, "true" | "false"),
                            _ => p["values"].as_array().is_none_or(|a| a.iter().any(|x| x.as_str() == Some(v))),
                        };
                        if !ok { note(format!("{id}: {k}={v} вне значений")) }
                    }
                }
            }
        }
    }
    for (k, v) in &bad { println!("!! {k}  <- {v:?}"); }
    assert!(bad.is_empty());
}
