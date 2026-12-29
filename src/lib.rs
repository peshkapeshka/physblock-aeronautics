//! Create Aeronautics, Simulated и Offroad для physblock: блоки, которых нет в самом physblock.
//! Откуда что перенесено — `THIRD_PARTY_NOTICES.md`.

mod altitude_sensor;
mod anchor;
mod auger;
mod balloon;
mod blend;
mod borehead_bearing;
mod cannon;
mod counters;
mod crystal;
mod diagram;
pub mod diagram_crew;
mod diagram_ui;
mod diagram_view;
mod dig;
mod docking_connector;
mod end_sea;
mod envelope;
mod forces;
mod gas_fx;
mod gearshift;
mod keys;
mod lasers;
mod levitite;
mod nav_table;
mod gimbal_sensor;
mod hot_air;
mod propeller_bearing;
mod rockcutting_wheel;
mod sky;
mod slowdown;
mod spring;
mod spring_force;
mod merging_glue;
mod music;
mod nameplate;
mod names;
mod smart_propeller;
mod staff_client;
mod steering_wheel;
mod link_receivers;
mod linked_typewriter;
mod torsion_spring;
mod magnet;
mod materials;
mod handle;
mod physics_staff;
mod goals;
#[cfg(test)]
mod pack_test;
mod plunger;
mod plunger_client;
mod portable_engine;
mod support;
mod swivel_bearing;
pub mod tab;
mod sails;
mod throttle_lever;
mod tips;
mod transmission;
mod transmit;
mod typewriter_ui;
mod velocity_sensor;

use mod_api::{self, Hooks, Registrar, RegistrationContext};

#[derive(Default)]
struct Mod;

#[mod_api::horizon_mod]
impl Hooks for Mod {
    fn register(&self, r: &mut dyn Registrar, _cx: &RegistrationContext) {
        forces::register();
        end_sea::register();
        envelope::register(r);
        hot_air::register(r);
        smart_propeller::register(r);
        propeller_bearing::register(r);
        cannon::register(r);
        levitite::register(r);
        blend::register();
        sky::register(r);
        velocity_sensor::register(r);
        altitude_sensor::register(r);
        gimbal_sensor::register(r);
        lasers::register(r);
        counters::register(r);
        gearshift::register(r);
        transmission::register(r);
        sails::register(r);
        throttle_lever::register(r);
        nav_table::register(r);
        swivel_bearing::register(r);
        steering_wheel::register(r);
        torsion_spring::register(r);
        link_receivers::register(r);
        transmit::register(r, &[link_receivers::DIRECTIONAL, link_receivers::MODULATING]);
        magnet::register(r);
        handle::register(r);
        portable_engine::register(r);
        spring::register(r);
        rockcutting_wheel::register(r);
        borehead_bearing::register(r);
        auger::register(r);
        docking_connector::register(r);
        linked_typewriter::register(r);
        physics_staff::register(r);
        staff_client::register(r);
        plunger::register(r);
        goals::register();
        plunger_client::register(r);
        merging_glue::register(r);
        nameplate::register(r);
        music::register(r);
        diagram::register(r);
    }

    fn register_particle_providers(&self, _cx: &RegistrationContext, e: &mut mod_api::RegisterParticleProvidersEvent<'_>) {
        gas_fx::particles(e);
        magnet::particles(e);
    }

    fn modify_default_components(&self, _: &dyn mod_api::DataLoadContext, e: &mut mod_api::ModifyDefaultComponentsEvent<'_>) {
        blend::name(e.item, e.components);
    }

    fn client_tick_post(&self, host: &mut dyn mod_api::ClientHost, _: &mut mod_api::ClientTickPostEvent) {
        gas_fx::client_tick(host);
        propeller_bearing::client_tick(host);
        cannon::client_tick();
        blend::client_tick(host);
        altitude_sensor::client_tick(host);
        lasers::client_tick();
        throttle_lever::client_tick(host);
        steering_wheel::client_tick(host);
        link_receivers::client_tick(host);
        typewriter_ui::client_tick(host);
        linked_typewriter::client_tick(host);
        handle::client_tick(host);
        spring::client_tick(host);
        borehead_bearing::client_tick();
        staff_client::client_tick(host);
        plunger_client::client_tick(host);
        merging_glue::client_tick(host);
        nameplate::client_tick(host);
        diagram_ui::client_tick(host);
        names::client_tick(host);
    }

    fn block_animate_tick(&self, host: &mut dyn mod_api::ClientHost, e: &mut mod_api::BlockAnimateTickEvent<'_>) {
        counters::sparkle(host, e);
        throttle_lever::sparkle(host, e);
    }

    fn register_render_pipelines(&self, _cx: &RegistrationContext, e: &mut mod_api::RegisterRenderPipelinesEvent<'_>) {
        lasers::pipelines(e);
    }

    fn client_player_logging_out(&self, _: &mut dyn mod_api::ClientHost, _: &mut mod_api::ClientPlayerLoggingOutEvent) {
        music::clear_client();
    }

    fn living_model_posed(&self, _: &dyn mod_api::LoopContext, e: &mut mod_api::LivingModelPosedEvent<'_>) {
        handle::pose(e);
    }

    fn music(&self, host: &dyn mod_api::ClientHost, e: &mut mod_api::MusicEvent<'_>) {
        music::choose(host, e.music);
    }

    fn client_setup(&self, host: &mut dyn mod_api::ClientHost, _: &mut mod_api::ClientSetupEvent) {
        lasers::resolve(&*host);
    }

    fn client_resources_reloaded(&self, host: &mut dyn mod_api::ClientHost, _: &mut mod_api::ClientResourcesReloadedEvent) {
        lasers::resolve(&*host);
    }

    fn submit_custom_geometry(&self, host: &dyn mod_api::ClientHost, e: &mut mod_api::SubmitCustomGeometryEvent<'_>) {
        lasers::render(e);
        linked_typewriter::outline(host, e);
        spring::render(e, e.view.partial_tick);
        merging_glue::render(e, e.view.partial_tick);
        staff_client::render(host, e);
        plunger_client::render(host, e);
    }

    fn edit_creative_mode_tab_contents(&self, host: &dyn mod_api::Host, e: &mut mod_api::EditCreativeModeTabContentsEvent<'_>) {
        tab::edit(host, e);
    }

    fn screen_render_foreground(&self, host: &dyn mod_api::ClientHost, e: &mut mod_api::ScreenRenderForegroundEvent<'_>) {
        tab::render(host, e);
    }

    fn screen_render_post(&self, host: &dyn mod_api::ClientHost, e: &mut mod_api::ScreenRenderPostEvent<'_>) {
        altitude_sensor::render(host, e.draw, e.screen.mouse, e.screen.partial_tick);
        nameplate::render(host, e.draw, e.screen.mouse);
        link_receivers::render(host, e.draw, e.screen.mouse, e.screen.partial_tick);
        typewriter_ui::render(host, e.draw, e.screen.mouse, e.screen.partial_tick);
        diagram_ui::render(host, e.draw, e.screen.mouse, e.screen.partial_tick);
    }

    fn screen_mouse_button_pressed_pre(&self, host: &dyn mod_api::ClientHost, e: &mut mod_api::ScreenMouseButtonPressedPreEvent<'_>) -> mod_api::Flow {
        if nameplate::button(host, e.screen.mouse, false) || typewriter_ui::button(host, e.screen.mouse, false) || link_receivers::button(host, e.screen.mouse, false) || altitude_sensor::button(host, e.screen.mouse, false) || diagram_ui::button(host, e.screen.mouse, false) { mod_api::Flow::Cancel } else { mod_api::Flow::Continue }
    }

    fn screen_mouse_button_released_pre(&self, host: &dyn mod_api::ClientHost, e: &mut mod_api::ScreenMouseButtonReleasedPreEvent<'_>) -> mod_api::Flow {
        if nameplate::button(host, e.screen.mouse, true) || typewriter_ui::button(host, e.screen.mouse, true) || link_receivers::button(host, e.screen.mouse, true) || altitude_sensor::button(host, e.screen.mouse, true) || diagram_ui::button(host, e.screen.mouse, true) { mod_api::Flow::Cancel } else { mod_api::Flow::Continue }
    }

    fn screen_mouse_scrolled_pre(&self, host: &dyn mod_api::ClientHost, e: &mut mod_api::ScreenMouseScrolledPreEvent<'_>) -> mod_api::Flow {
        if typewriter_ui::scroll(host, e.scroll[1]) || link_receivers::scroll(host, e.screen.mouse, e.scroll[1]) { mod_api::Flow::Cancel } else { mod_api::Flow::Continue }
    }

    fn screen_mouse_moved_pre(&self, host: &dyn mod_api::ClientHost, e: &mut mod_api::ScreenMouseMovedPreEvent<'_>) -> mod_api::Flow {
        altitude_sensor::moved(host, e.screen.mouse, e.modifiers);
        mod_api::Flow::Continue
    }

    fn screen_key_pressed_pre(&self, host: &dyn mod_api::ClientHost, e: &mut mod_api::ScreenKeyPressedPreEvent<'_>) -> mod_api::Flow {
        if nameplate::key(host, e.key, e.modifiers) || typewriter_ui::key(host, e.key) || link_receivers::key(host, e.key) || altitude_sensor::key(host, e.key) || diagram_ui::key(host, e.key) { mod_api::Flow::Cancel } else { mod_api::Flow::Continue }
    }

    fn screen_char_typed_pre(&self, host: &dyn mod_api::ClientHost, e: &mut mod_api::ScreenCharTypedPreEvent<'_>) -> mod_api::Flow {
        if nameplate::typed(host, e.c) { mod_api::Flow::Cancel } else { mod_api::Flow::Continue }
    }

    fn movement_input(&self, host: &dyn mod_api::ClientHost, e: &mut mod_api::MovementInputEvent) {
        handle::input(e);
        blend::input(host, e);
        linked_typewriter::movement(e);
    }

    fn input_key(&self, host: &mut dyn mod_api::ClientHost, e: &mut mod_api::InputKeyEvent<'_>) {
        linked_typewriter::input_key(host, e.key, e.action);
    }

    fn key_mapping_pre(&self, _: &mut dyn mod_api::ClientHost, e: &mut mod_api::KeyMappingPreEvent<'_>) -> mod_api::Flow {
        linked_typewriter::mapping(e.mapping, e.pressed)
    }

    fn screen_opening(&self, _: &dyn mod_api::ClientHost, e: &mut mod_api::ScreenOpeningEvent<'_>) -> Option<mod_api::ScreenOpening> {
        linked_typewriter::keeps_playing(e.new.id).then_some(mod_api::ScreenOpening::Cancel)
    }

    fn render_tooltip_gather_components(&self, host: &dyn mod_api::ClientHost, e: &mut mod_api::RenderTooltipGatherComponentsEvent<'_>) -> mod_api::Flow {
        tips::gather(host, e);
        mod_api::Flow::Continue
    }

    fn render_gui_post(&self, host: &dyn mod_api::ClientHost, e: &mut mod_api::RenderGuiPostEvent<'_>) {
        staff_client::icons(host, e.draw);
        linked_typewriter::hud(host, e.draw);
    }

    fn client_click_input(&self, host: &mut dyn mod_api::ClientHost, e: &mut mod_api::ClientClickInputEvent) -> Option<mod_api::ClickInput> {
        staff_client::clicks(host, e).or_else(|| plunger_client::clicks(host, e))
    }

    fn mouse_scrolling(&self, host: &mut dyn mod_api::ClientHost, e: &mut mod_api::MouseScrollingEvent) -> mod_api::Flow {
        if staff_client::scroll(&*host, e.scroll[1]) { mod_api::Flow::Cancel } else { mod_api::Flow::Continue }
    }

    fn player_turn(&self, host: &dyn mod_api::ClientHost, e: &mut mod_api::PlayerTurnEvent) -> mod_api::Flow {
        if staff_client::mouse(host, e.xo, e.yo) { mod_api::Flow::Cancel } else { mod_api::Flow::Continue }
    }

    fn render_hand(&self, host: &dyn mod_api::ClientHost, e: &mut mod_api::RenderHandEvent<'_, '_>) -> mod_api::Flow {
        if staff_client::hand(host, e) || plunger_client::hand(host, e) { mod_api::Flow::Cancel } else { mod_api::Flow::Continue }
    }

    fn register_special_model_renderer(&self, _cx: &RegistrationContext, e: &mut mod_api::RegisterSpecialModelRendererEvent<'_>) {
        staff_client::renderers(e);
        plunger_client::renderers(e);
    }

    fn get_arm_pose(&self, host: &dyn mod_api::ClientHost, e: &mut mod_api::GetArmPoseEvent<'_>) -> Option<mod_api::ArmPose> {
        plunger::is_launcher(host, Some(e.stack)).then_some(mod_api::ArmPose::CrossbowHold)
    }

    fn play_sound(&self, _: &dyn mod_api::LoopContext, e: &mut mod_api::PlaySoundEvent<'_>) {
        blend::sound(e);
    }

    fn entity_tick_listened(&self, _: &mut dyn mod_api::ServerHost, e: &mut mod_api::EntityTickListenedEvent) {
        e.listened = true;
    }

    fn entity_tick_pre(&self, host: &mut dyn mod_api::ServerHost, e: &mut mod_api::EntityTickPreEvent<'_>) -> mod_api::Flow {
        spring::before_item(&*host, e.kind, e.entity);
        mod_api::Flow::Continue
    }

    fn entity_tick_post(&self, host: &mut dyn mod_api::ServerHost, e: &mut mod_api::EntityTickPostEvent<'_>) {
        spring::after_item(host, e.kind, e.entity);
        blend::mob_tick(host, e.entity);
    }

    fn living_breathe(&self, host: &mut dyn mod_api::ServerHost, e: &mut mod_api::LivingBreatheEvent) {
        blend::breathe(&*host, e);
    }

    fn register_face_sprite_pickers(&self, _cx: &RegistrationContext, e: &mut mod_api::RegisterFaceSpritePickersEvent<'_>) {
        levitite::pickers(e);
    }

    fn register_fluid_models(&self, _cx: &RegistrationContext, e: &mut mod_api::RegisterFluidModelsEvent<'_>) {
        levitite::fluid_models(e);
    }

    fn fluid_tick(&self, _level: &dyn mod_api::LevelHost, e: &mut mod_api::FluidTickEvent<'_>) -> mod_api::Flow {
        levitite::fluid_tick(e.dimension.key().id(), [e.pos.x, e.pos.y, e.pos.z], e.fluid);
        mod_api::Flow::Continue
    }

    fn level_tick_post(&self, host: mod_api::HostSide, e: &mut mod_api::LevelTickPostEvent) {
        if let mod_api::HostSide::Server(host) = host {
            levitite::level_tick(host, e.level);
            sky::tick(host, e.level);
        }
    }

    fn level_tick_pre(&self, host: mod_api::HostSide, e: &mut mod_api::LevelTickPreEvent) {
        if let mod_api::HostSide::Server(host) = host {
            levitite::drift(host, e.level);
            auger::begin(e.level.dimension_id());
        }
    }

    fn entity_join_level(&self, host: &mut dyn mod_api::ServerHost, e: &mut mod_api::EntityJoinLevelEvent<'_>) -> mod_api::Flow {
        levitite::joined(host, e);
        mod_api::Flow::Continue
    }

    fn right_click_item(&self, host: mod_api::HostSide, e: &mut mod_api::RightClickItemEvent<'_>) -> mod_api::Flow {
        if let mod_api::HostSide::Client(host) = &host {
            blend::bucket(&**host, e.click.player, e.click.stack);
        }
        if levitite::click(host, e.click.player, e.click.hand, e.click.stack) {
            *e.cancellation_result = mod_api::InteractionResult::Success;
            return mod_api::Flow::Cancel;
        }
        mod_api::Flow::Continue
    }

    fn right_click_block(&self, mut host: mod_api::HostSide, e: &mut mod_api::RightClickBlockEvent<'_>) -> mod_api::Flow {
        if let mod_api::HostSide::Client(host) = &mut host
            && (linked_typewriter::click(&mut **host, e.click) || altitude_sensor::click(&mut **host, e.click) || link_receivers::click(&mut **host, e.click) || nameplate::open(&mut **host, e.click))
        {
            *e.cancellation_result = mod_api::InteractionResult::Success;
            return mod_api::Flow::Cancel;
        }
        if let mod_api::HostSide::Server(host) = &host {
            goals::click(&**host, e.click);
        }
        if let mod_api::HostSide::Server(host) = &host && linked_typewriter::copied(&**host, e.click) {
            *e.cancellation_result = mod_api::InteractionResult::Success;
            return mod_api::Flow::Cancel;
        }
        if e.click.stack.is_some_and(|s| levitite::click(host, e.click.player, e.click.hand, s)) {
            *e.cancellation_result = mod_api::InteractionResult::Success;
            return mod_api::Flow::Cancel;
        }
        mod_api::Flow::Continue
    }

    fn level_unload(&self, _host: &mut dyn mod_api::ServerHost, e: &mut mod_api::LevelUnloadEvent<'_>) {
        forces::unload(e.dimension);
        end_sea::unload(e.dimension);
        music::unload(e.dimension);
        levitite::unload(e.dimension);
        sky::unload(e.dimension);
        altitude_sensor::unload(e.dimension);
        gimbal_sensor::unload(e.dimension);
        lasers::unload(e.dimension);
        counters::unload();
        velocity_sensor::unload(e.dimension);
        throttle_lever::unload(e.dimension);
        steering_wheel::unload(e.dimension);
        torsion_spring::unload(e.dimension);
        link_receivers::unload(e.dimension);
        transmit::unload(e.dimension);
        magnet::unload(e.dimension);
        spring::unload(e.dimension);
        borehead_bearing::unload(e.dimension);
        auger::unload(e.dimension);
        docking_connector::unload(e.dimension);
        linked_typewriter::unload(e.dimension);
        physics_staff::unload(e.dimension);
        plunger::unload(e.dimension);
        merging_glue::unload(e.dimension);
        nameplate::unload(e.dimension);
        diagram::unload(e.dimension);
        handle::unload(e.dimension);
        portable_engine::unload(e.dimension);
        nav_table::unload(e.dimension);
    }

    fn block_drops(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::BlockDropsEvent<'_>) -> mod_api::Flow {
        auger::drops(level, e)
    }

    fn block_changed(&self, _level: &dyn mod_api::LevelHost, e: &mut mod_api::BlockChangedEvent) {
        hot_air::changed(e.dimension.key().id(), [e.pos.x, e.pos.y, e.pos.z], e.old, e.new);
    }
}
