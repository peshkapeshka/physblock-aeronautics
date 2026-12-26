fn tab_rows(game: &mut Game<'_>) {
    use mod_physblock_aeronautics::tab;
    let screen = &mut game.creative_screen;
    let selected = screen.selected;
    let Some(at) = screen.tabs.iter().position(|t| t.id == tab::ID) else { return };
    // Игра собирает вкладки заново при смене прав, языка и ресурсов; разложенная начинается с пустой ячейки.
    if screen.tabs[at].items.first().is_some_and(|s| s.count > 0) {
        let items = std::mem::take(&mut screen.tabs[at].items);
        screen.tabs[at].items = tab::arrange(items.iter().map(|s| &*s.item))
            .into_iter()
            .map(|i| i.map_or_else(|| ItemStack::new("minecraft:air", 0), |i| items[i].clone()))
            .collect();
        screen.forget_items();
    }
    if at == selected {
        tab::shown(screen.tabs[at].items.len(), screen.scroll);
    }
}
