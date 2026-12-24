use adw::prelude::*;
use zenf_core::APP_NAME;

use crate::config::{Config, window_key};

/// Build the primary Zen Focus window with persisted geometry and colour scheme handling
pub fn build(app: &adw::Application, config: &Config) -> adw::ApplicationWindow {
    let window = adw::ApplicationWindow::builder()
        .application(app)
        .title(APP_NAME)
        .width_request(360)
        .height_request(400)
        .build();

    // Bind the window dimensions to the stored state
    for (key, property) in [
        (window_key::WIDTH, "default-width"),
        (window_key::HEIGHT, "default-height"),
        (window_key::IS_MAXIMIZED, "maximized"),
        (window_key::IS_FULLSCREEN, "fullscreened"),
    ] {
        config.window.bind(key, &window, property).build();
    }

    // The Appearance page of Settings stores the choice, and this handler applies it
    apply_color_scheme(&config.window.string(window_key::COLOR_SCHEME));
    config
        .window
        .connect_changed(Some(window_key::COLOR_SCHEME), |settings, key| {
            apply_color_scheme(&settings.string(key));
        });

    window
}

fn apply_color_scheme(value: &str) {
    let scheme = match value {
        "light" => adw::ColorScheme::ForceLight,
        "dark" => adw::ColorScheme::ForceDark,
        _ => adw::ColorScheme::Default,
    };
    adw::StyleManager::default().set_color_scheme(scheme);
}
