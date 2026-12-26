//! Файлы пакета держатся друг за друга: рецепты, открытие рецептов, обучающие сцены.
use mod_api::serde_json::{self, Value};
use std::{collections::BTreeSet, fs, path::{Path, PathBuf}};

const NS: &str = "physblock_aeronautics:";

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().find(|p| p.join("horizon-mod.toml").exists()).unwrap().to_owned()
}
fn json(p: &Path) -> Value {
    serde_json::from_slice(&fs::read(p).unwrap()).unwrap_or_else(|e| panic!("{p:?}: {e}"))
}
/// Имена файлов папки со всеми вложенными, без `.json`.
fn names(dir: &Path) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let mut dirs = vec![dir.to_owned()];
    while let Some(d) = dirs.pop() {
        for f in fs::read_dir(&d).unwrap().flatten().map(|f| f.path()) {
            if f.is_dir() {
                dirs.push(f);
            } else if let Some(name) = f.strip_prefix(dir).unwrap().to_str().unwrap().replace('\\', "/").strip_suffix(".json") {
                out.insert(name.to_owned());
            }
        }
    }
    out
}
/// Все строки с id аддона внутри значения.
fn own_ids(v: &Value, out: &mut BTreeSet<String>) {
    match v {
        Value::String(s) if s.trim_start_matches('#').starts_with(NS) => _ = out.insert(s.replace(NS, "")),
        Value::Array(a) => a.iter().for_each(|v| own_ids(v, out)),
        Value::Object(o) => for (k, v) in o {
            match v {
                Value::String(s) if k == "tag" => own_ids(&format!("#{s}").into(), out),
                _ if k == "group" => {}
                _ => own_ids(v, out),
            }
        },
        _ => {}
    }
}

struct Pack {
    data: PathBuf,
    things: BTreeSet<String>,
}
impl Pack {
    fn open() -> Self {
        let data = root().join("data/physblock_aeronautics");
        let mut things = names(&data.join("horizon/item"));
        things.extend(names(&data.join("horizon/block")));
        for fluid in names(&data.join("horizon/fluid")) {
            things.extend([format!("{fluid}_bucket"), fluid]);
        }
        things.extend(names(&data.join("tags/item")).into_iter().map(|t| format!("#{t}")));
        Self { data, things }
    }
    fn unknown(&self, v: &Value) -> Vec<String> {
        let mut ids = BTreeSet::new();
        own_ids(v, &mut ids);
        ids.into_iter().filter(|i| !self.things.contains(i)).collect()
    }
}

#[test]
fn recipes_name_only_things_we_have() {
    let pack = Pack::open();
    for r in names(&pack.data.join("recipe")) {
        let v = json(&pack.data.join(format!("recipe/{r}.json")));
        assert_eq!(pack.unknown(&v), Vec::<String>::new(), "{r}");
    }
}

/// Станки physblock и верстак понимают только строки: запись `{"item": …}` они молча пропускают.
#[test]
fn ingredients_are_written_the_new_way() {
    fn old(v: &Value) -> bool {
        match v {
            Value::Array(a) => a.iter().any(old),
            Value::Object(o) => (o.len() == 1 && (o.contains_key("item") || o.contains_key("tag"))) || o.values().any(old),
            _ => false,
        }
    }
    let pack = Pack::open();
    for r in names(&pack.data.join("recipe")) {
        assert!(!old(&json(&pack.data.join(format!("recipe/{r}.json")))), "{r}");
    }
}

#[test]
fn recipe_book_opens_real_recipes() {
    let pack = Pack::open();
    let recipes = names(&pack.data.join("recipe"));
    let goals = pack.data.join("advancement/recipes");
    let mut opened = BTreeSet::new();
    for g in names(&goals) {
        let v = json(&goals.join(format!("{g}.json")));
        let id = v["rewards"]["recipes"][0].as_str().unwrap().strip_prefix(NS).unwrap().to_owned();
        assert!(recipes.contains(&id), "{g}: {id}");
        for c in v["criteria"].as_object().unwrap().values() {
            match c["trigger"].as_str().unwrap() {
                "minecraft:recipe_unlocked" => assert_eq!(c["conditions"]["recipes"], format!("{NS}{id}").as_str()),
                "minecraft:inventory_changed" => assert_eq!(pack.unknown(c), Vec::<String>::new(), "{g}"),
                t => panic!("{g}: {t}"),
            }
        }
        opened.insert(id);
    }
    // Обычный верстак открывается весь, кроме перекраски двигателя: у оригинала это особый рецепт без записи в книге.
    for r in recipes.difference(&opened).filter(|r| !r.contains("portable_engine_dyeing") && *r != "sail_from_symmetric") {
        let kind = json(&pack.data.join(format!("recipe/{r}.json")))["type"].as_str().unwrap().to_owned();
        assert!(!kind.starts_with("minecraft:crafting"), "{r} не открывается в книге");
    }
}

#[test]
fn every_scene_is_listed_and_every_listed_scene_exists() {
    let pack = Pack::open();
    let dir = root().join("assets/physblock_aeronautics/ponder");
    let index = json(&dir.join("index.json"));
    let files = names(&dir.join("scenes"));
    let mut listed = BTreeSet::new();
    for (item, scenes) in index["scenes"].as_object().unwrap() {
        if let Some(own) = item.strip_prefix(NS) {
            assert!(pack.things.contains(own), "{item}");
        }
        listed.extend(scenes.as_array().unwrap().iter().map(|s| s.as_str().unwrap().rsplit(':').next().unwrap().to_owned()));
    }
    for t in index["tags"].as_array().unwrap() {
        assert_eq!(pack.unknown(&t["items"]), Vec::<String>::new(), "{}", t["id"]);
    }
    assert_eq!(files, listed);
}

/// Что блок не назвал, Horizon берёт у образца: камень проводит редстоун и не выпадает без кирки.
#[test]
fn blocks_take_nothing_important_from_the_template() {
    let dir = root().join("data/physblock_aeronautics/horizon/block");
    let whole = serde_json::json!([[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]]);
    let numbers = |v: &Value| v.to_string().replace(".0", "");
    for path in std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().path()) {
        let name = path.file_stem().unwrap().to_string_lossy().into_owned();
        if name == "throttle_lever" {
            continue;
        }
        let block = json(&path);
        let p = &block["properties"];
        for key in ["requires_tool", "map_color", "ignited_by_lava", "instrument"] {
            assert!(!p[key].is_null(), "{name}: нет {key}, запусти tools/gen_props.py");
        }
        let shapes = &block["shapes"];
        let mut all = shapes["values"].as_object().into_iter().flat_map(|m| m.values()).chain(shapes.get("default"));
        if all.any(|s| numbers(s) != numbers(&whole)) {
            assert_eq!(p["redstone_conductor"], Value::Bool(false), "{name} проводит редстоун");
        }
    }
}

/// Вся регистрация мода так, как её проводит игра. Отказ здесь (блок отмечен дважды, чужое имя, два
/// одинаковых пакета) в игре не пустил бы мод совсем.
#[test]
fn game_accepts_the_registration() {
    use mod_api::__private as inner;
    inner::initialize().unwrap();
    let mods = [
        mod_api::ModEntry::new("physblock", physblock::hooks()),
        mod_api::ModEntry::new("physblock_aeronautics", crate::hooks()),
    ];
    // Чужие пространства имён держит physblock, как в его horizon-mod.toml.
    let package = |id: &str, more: &[&str]| {
        let names = std::iter::once(id).chain(more.iter().copied()).map(str::to_owned).collect();
        mod_api::PackageInfo::new(id.to_owned(), "1".to_owned(), mod_api::PackageKind::Code, mod_api::Side::Both, names, vec![])
    };
    let held = ["create", "simulated", "aeronautics", "offroad", "neoforge"];
    inner::install_packages(&[package("physblock", &held), package("physblock_aeronautics", &[])], &[]);
    let schema = inner::RuleSchema { category: &|_| true, position: &|_| None, rule_count: 0 };
    if let Err(refused) = inner::install_parts(&mods, &schema, |_| true) {
        panic!("игра отказала:\n{}", refused.join("\n"));
    }
}
