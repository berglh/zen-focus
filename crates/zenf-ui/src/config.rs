use gtk::gio;

const WINDOW_SCHEMA: &str = "com.github.berglh.zen-focus.window";
const SETTINGS_SCHEMA: &str = "com.github.berglh.zen-focus.settings";

/// Persistent Zen Focus settings stored in dconf/GSettings.
///
/// The schemas are defined in `data/schemas` and are addressed independently.
#[derive(Clone)]
pub struct Config {
    pub window: gio::Settings,
    pub settings: gio::Settings,
}

impl Config {
    pub fn new() -> Self {
        // gio aborts the process on a missing schema, so check first and explain
        for id in [WINDOW_SCHEMA, SETTINGS_SCHEMA] {
            let installed = gio::SettingsSchemaSource::default()
                .and_then(|source| source.lookup(id, true))
                .is_some();
            if !installed {
                eprintln!(
                    "GSettings schema '{id}' is not installed. For a development run, \
                     point GSETTINGS_SCHEMA_DIR at data/schemas (see `make run`)."
                );
                std::process::exit(1);
            }
        }

        Self {
            window: gio::Settings::new(WINDOW_SCHEMA),
            settings: gio::Settings::new(SETTINGS_SCHEMA),
        }
    }
}
