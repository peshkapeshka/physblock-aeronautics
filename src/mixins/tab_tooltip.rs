fn tab_tooltip(mut lines: Vec<(horizon_client::text::Text, u32)>, game: &Game<'_>, stack: &ItemStack) -> Vec<(horizon_client::text::Text, u32)> {
    let at = game.creative_screen.tabs_containing(stack).len();
    // Пусто — подсказка обычной вкладки, там названий нет.
    if !lines.is_empty()
        && at <= lines.len()
        && let Some(key) = mod_physblock_aeronautics::tab::title_of(&stack.item)
    {
        let title = game.translate_with_fallback(key, key);
        lines.insert(at, (horizon_client::text::Text::literal(title), rgba(85, 85, 255, 255)));
    }
    lines
}
