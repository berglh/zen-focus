use adw::prelude::*;
use zenf_core::APP_NAME;

use crate::config::Config;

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
        ("width", "default-width"),
        ("height", "default-height"),
        ("is-maximized", "maximized"),
        ("is-fullscreen", "fullscreened"),
    ] {
        config.window.bind(key, &window, property).build();
    }

    // The `win.color-scheme` action is backed by the setting, so choosing a value in the
    // menu stores it and the change handler applies it
    apply_color_scheme(&config.window.string("color-scheme"));
    config
        .window
        .connect_changed(Some("color-scheme"), |settings, key| {
            apply_color_scheme(&settings.string(key));
        });
    window.add_action(&config.window.create_action("color-scheme"));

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
