//! Названия блоков для чужих модов. Перевод лежит в jar под именем оригинала (`block.simulated.…`), а подсказки вроде
//! Jade ищут его по имени блока (`block.physblock_aeronautics.…`): даём им тот же текст.

use mod_api::ClientHost;
use std::sync::Mutex;

const ID: &str = "physblock_aeronautics";

static SHOWN: Mutex<Option<String>> = Mutex::new(None);

/// Где искать перевод блока: у трёх модов оригинала. Схема там — предмет, а не блок.
fn sources(block: &str) -> [String; 4] {
    // Второй половине разъёма оригинал своего имени не дал.
    let block = block.strip_prefix("paired_").unwrap_or(block);
    ["block.simulated", "block.aeronautics", "block.offroad", "item.simulated"].map(|m| format!("{m}.{block}"))
}

pub fn client_tick(host: &dyn ClientHost) {
    let Some(language) = host.client_session().client_language() else { return };
    let mut shown = SHOWN.lock().unwrap_or_else(|e| e.into_inner());
    if shown.as_ref() == Some(&language) {
        return;
    }
    let blocks = host.registry_entries("minecraft:block").unwrap_or_default();
    let names: Vec<(String, String)> = blocks
        .iter()
        .map(ToString::to_string)
        .filter_map(|id| {
            let block = id.strip_prefix(ID)?.strip_prefix(':')?;
            Some((format!("block.{ID}.{block}"), sources(block).iter().find_map(|k| host.translate(k))?))
        })
        .collect();
    let _ = host.set_translations(&language, &names);
    *shown = Some(language);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Имя предмета у каждого блока — одно из тех, что мы ищем.
    #[test]
    fn every_block_finds_its_name() {
        let mut seen = 0;
        for f in std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../../data/physblock_aeronautics/horizon/block")).unwrap() {
            let path = f.unwrap().path();
            let json: mod_api::serde_json::Value = mod_api::serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
            let Some(key) = json["components"]["minecraft:item_name"]["translate"].as_str() else { continue };
            assert!(sources(path.file_stem().unwrap().to_str().unwrap()).iter().any(|k| k == key), "{key}");
            seen += 1;
        }
        assert!(seen > 130);
    }
}
