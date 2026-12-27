fn aero_diagram_crew(game: &Game<'_>, entity: EntityRef) {
    use mod_physblock_aeronautics::diagram_crew as crew;
    if !crew::asked() {
        return;
    }
    let Ok(mob) = game.prepare_gui_entity(&mod_api::GuiEntity::existing(entity)) else { return };
    let mut verts = Vec::new();
    game.gui_entity_geometry(&mob, &mut verts);
    let atlas = &game.gui.atlas;
    let (wide, high) = (atlas.width, atlas.height);
    // Кожи и плащи докачаны в атлас после запуска: их пиксели есть только у загрузчика.
    let downloads = game.skin_downloads.borrow();
    let skins: Vec<([u32; 2], &str, &[u8])> = [mob.skin.as_deref(), mob.cape.as_deref()]
        .into_iter()
        .flatten()
        .filter_map(|name| {
            let r = atlas.sprites.get(name)?;
            Some(([(r.u0 * wide as f32).round() as u32, (r.v0 * high as f32).round() as u32], name, downloads.image(name)?))
        })
        .collect();
    let skin = |[x, y, w, h]: [u32; 4]| skins.iter().find(|(at, ..)| x >= at[0] && y >= at[1] && x + w <= at[0] + 64 && y + h <= at[1] + 64);
    let all = ::std::cell::OnceCell::new();
    let sides = verts.as_chunks::<4>().0.iter().filter_map(|q| {
        // Блоки мира берут картинку не из этого атласа; тень и отблеск чар — не сам предмет.
        let layer = q[0].layer;
        let odd = horizon_client::gfx::is_native_terrain(layer) || horizon_client::gfx::is_dynamic_overlay(layer) || matches!(layer & 0xffff, 14 | 47);
        (!odd && q[0].color >> 24 != 0).then(|| crew::Side {
            at: ::std::array::from_fn(|i| q[i].pos),
            uv: ::std::array::from_fn(|i| [q[i].uv[0] * wide as f32, q[i].uv[1] * high as f32]),
            color: q[0].color,
            lit: !matches!(q[0].normal[3], 0) && q[0].normal != horizon_client::mesher::CULL_BACK,
        })
    });
    crew::take(
        sides,
        |area| skin(area).map(|s| s.1.to_owned()),
        |area| {
            let [x, y, w, h] = area.map(|v| v as usize);
            let cut = |from: &[u8], long: usize, x: usize, y: usize| {
                (y..y + h).map(|row| from.get((row * long + x) * 4..(row * long + x + w) * 4)).collect::<Option<Vec<_>>>().map(|rows| rows.concat())
            };
            match skin(area) {
                Some((at, _, image)) => cut(image, 64, x - at[0] as usize, y - at[1] as usize),
                None => cut(all.get_or_init(|| atlas.pixels().to_vec()), wide as usize, x, y),
            }
        },
    );
}
