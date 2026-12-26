//! Вес и поведение блоков аддона: те же записи, что в `physblock::api::materials`, но с чтением назад.
//!
//! physblock свои записи не отдаёт, а подсказке предмета (`tips`) нужны и они, и материалы чужих блоков.
//! Поэтому записи аддона дублируются здесь, а правила по названию блока повторяют `material_for` physblock.

use std::collections::HashMap;
use std::sync::{LazyLock, RwLock};

pub use physblock::api::materials::Floating;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Material {
    pub mass: f64,
    pub friction: f64,
    pub restitution: f64,
    pub fragile: bool,
    volume: f64,
    air_drag: f64,
    pub floating: Option<Floating>,
}

impl Material {
    pub fn weight(mass: f64) -> Self {
        Self { mass, friction: 1.0, restitution: 0.0, fragile: false, volume: 1.0, air_drag: 0.0, floating: None }
    }

    /// Объём для плавучести: полный блок 1.
    pub fn volume(mut self, volume: f64) -> Self {
        self.volume = volume;
        self
    }

    /// Упругость при ударе тела: у слизи 0.5.
    pub fn restitution(mut self, restitution: f64) -> Self {
        self.restitution = restitution;
        self
    }

    pub fn air_drag(mut self, drag: f64) -> Self {
        self.air_drag = drag;
        self
    }

    pub fn floating(mut self, floating: Floating) -> Self {
        self.floating = Some(floating);
        self
    }
}

static OWN: LazyLock<RwLock<HashMap<String, Material>>> = LazyLock::new(Default::default);

/// Задать свойства блока: и physblock, и подсказке. Звать в `register`.
pub fn set(block: &str, m: Material) {
    let mut out = physblock::api::materials::Material::weight(m.mass).friction(m.friction).restitution(m.restitution).air_drag(m.air_drag).volume(m.volume);
    if let Some(f) = m.floating {
        out = out.floating(f);
    }
    physblock::api::materials::set(block, out);
    OWN.write().unwrap_or_else(|e| e.into_inner()).insert(block.to_owned(), m);
}

/// Как physblock судит о блоке `id`: запись аддона, иначе правила по названию.
pub fn of(id: &str) -> Material {
    OWN.read().unwrap_or_else(|e| e.into_inner()).get(id).copied().unwrap_or_else(|| by_name(id))
}

/// Копия `physblock::material_for` (98d65cc). Нужна, пока physblock не отдаёт материал блока сам.
fn by_name(id: &str) -> Material {
    let path = id.split_once(':').map_or(id, |p| p.1);
    let has = |s: &str| path.contains(s);
    let any = |list: &[&str]| list.iter().any(|s| path.contains(s));
    let is = |list: &[&str]| list.contains(&path);
    let wooden = any(&["oak", "spruce", "birch", "jungle", "acacia", "mangrove", "cherry", "bamboo", "crimson", "warped"]);
    let super_light = any(&["wool", "carpet", "leaves", "sapling", "candle", "pane", "fence", "trapdoor", "door", "ladder", "_bars", "sail", "table_cloth"])
        || (wooden && any(&["slab", "stairs"]))
        || is(&["cocoa", "lily_pad", "big_dripleaf", "turtle_egg", "snow", "bamboo", "sea_pickle", "chain", "lightning_rod", "flower_pot", "end_rod", "lantern", "soul_lantern", "repeater", "comparator", "clipboard", "redstone_link", "copycat_step", "copycat_panel"]);
    let normal_slab = is(&["stone_slab", "cobblestone_slab", "mossy_cobblestone_slab", "granite_slab", "diorite_slab", "andesite_slab", "cobbled_deepslate_slab", "tuff_slab", "blackstone_slab"]);
    let light = any(&["planks", "_log", "_wood", "stem", "hyphae", "slab", "stairs", "encased_", "cluster", "valve_handle", "seat"])
        || is(&["piston_head", "barrel", "chest", "trapped_chest", "bamboo_block", "stripped_bamboo_block", "belt", "track", "nixie_tube", "desk_bell", "piston_extension_pole", "turntable", "andesite_funnel", "brass_funnel", "factory_gauge", "display_link", "stock_link", "cardboard_block", "bound_cardboard_block", "shaft", "cogwheel", "large_cogwheel", "hand_crank"]);
    let super_heavy = (path.ends_with("_block") && any(&["iron", "gold", "diamond", "emerald", "netherite", "lapis", "redstone", "coal", "raw_", "amethyst", "quartz"]) && !is(&["quartz_block", "amethyst_block"]))
        || has("anvil")
        || is(&["heavy_core", "flywheel"]);
    let heavy = is(&["stone", "cobblestone", "mossy_cobblestone", "cobbled_deepslate", "deepslate", "granite", "diorite", "andesite", "tuff", "infested_stone", "blackstone", "basalt", "smooth_basalt", "polished_basalt", "obsidian", "crying_obsidian"]);
    let mass = match () {
        () if path == "bedrock" => 1000.0,
        () if is(&["rope", "pulley_magnet"]) => 0.0,
        () if super_light => 0.25,
        () if normal_slab => 1.0,
        () if super_heavy => 4.0,
        () if heavy => 2.0,
        () if light => 0.5,
        () => 1.0,
    };
    let friction = match () {
        () if has("ice") && !has("slice") => 0.0,
        () if is(&["soul_sand", "soul_soil", "honey_block", "cactus", "belt"]) || has("tread_plate") => 1.65,
        () if path == "mud" => 0.25,
        () if path == "grindstone" => 0.05,
        () => 1.0,
    };
    let fragile = has("leaves") || is(&["bamboo", "melon", "pumpkin", "carved_pumpkin", "jack_o_lantern", "cactus", "ice", "frosted_ice", "lily_pad"]);
    Material { friction, restitution: if path == "slime_block" { 0.5 } else { 0.0 }, fragile, ..Material::weight(mass) }
}

/// Массив для клиента: Horizon дополняет данные блока у клиента, а не заменяет, и пропавший ключ
/// остался бы там навсегда. Вместо него уходит пустой массив — читатели считают его пустотой.
pub fn sent(nbt: &mod_api::Compound, key: &str) -> mod_api::Tag {
    nbt.get(&key.into()).cloned().unwrap_or_else(|| mod_api::Tag::IntArray(Vec::new().into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_give_the_same_weights_as_physblock() {
        let mass = |id: &str| by_name(id).mass;
        for (id, want) in [("minecraft:iron_block", 4.0), ("minecraft:stone", 2.0), ("minecraft:oak_planks", 0.5), ("minecraft:oak_slab", 0.25), ("minecraft:stone_slab", 1.0), ("minecraft:white_wool", 0.25), ("create:flywheel", 4.0), ("minecraft:quartz_block", 1.0), ("minecraft:bedrock", 1000.0), ("minecraft:dirt", 1.0)] {
            assert_eq!(mass(id), want, "{id}");
        }
        assert_eq!(by_name("minecraft:blue_ice").friction, 0.0);
        assert_eq!(by_name("minecraft:slime_block").restitution, 0.5);
        assert!(by_name("minecraft:melon").fragile && !by_name("minecraft:melon_stem").fragile);
    }

    #[test]
    fn own_blocks_are_read_back() {
        set("physblock_aeronautics:for_test", Material::weight(0.75));
        assert_eq!(of("physblock_aeronautics:for_test").mass, 0.75);
    }
}
