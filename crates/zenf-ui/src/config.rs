use gtk::gio;

const WINDOW_SCHEMA: &str = "com.github.berglh.zen-focus.window";
const SETTINGS_SCHEMA: &str = "com.github.berglh.zen-focus.settings";

/// Keys of the `settings` schema. Use these instead of string literals: GSettings aborts the
/// process on a key that is not in the schema, and the test below checks every constant
/// against `data/schemas`. Add a key here when you add it to the schema.
pub mod settings_key {
    pub const INTERVAL: &str = "interval";
    pub const REFRESH_INTERVAL: &str = "refresh-interval";
    pub const FAN_INTERVAL: &str = "fan-interval";
    pub const AIR_SENSOR: &str = "air-sensor";
    pub const AIR_SENSOR_PORT: &str = "air-sensor-port";
    pub const CURVE_READ_ON_OPEN: &str = "curve-read-on-open";
    pub const RUN_IN_BACKGROUND: &str = "run-in-background";
    pub const COLOUR_TEMPERATURES: &str = "colour-temperatures";
    pub const COOL_BELOW: &str = "cool-below";
    pub const THERMAL_LIMIT: &str = "thermal-limit";
}

/// Keys of the `window` schema
pub mod window_key {
    pub const WIDTH: &str = "width";
    pub const HEIGHT: &str = "height";
    pub const IS_MAXIMIZED: &str = "is-maximized";
    pub const IS_FULLSCREEN: &str = "is-fullscreen";
    pub const COLOR_SCHEME: &str = "color-scheme";
}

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

#[cfg(test)]
mod tests {
    use super::{settings_key, window_key};

    const SCHEMA: &str =
        include_str!("../../../data/schemas/com.github.berglh.zen-focus.gschema.xml");

    #[test]
    fn every_key_constant_is_in_the_schema() {
        let keys = [
            settings_key::INTERVAL,
            settings_key::REFRESH_INTERVAL,
            settings_key::FAN_INTERVAL,
            settings_key::AIR_SENSOR,
            settings_key::AIR_SENSOR_PORT,
            settings_key::CURVE_READ_ON_OPEN,
            settings_key::RUN_IN_BACKGROUND,
            settings_key::COLOUR_TEMPERATURES,
            settings_key::COOL_BELOW,
            settings_key::THERMAL_LIMIT,
            window_key::WIDTH,
            window_key::HEIGHT,
            window_key::IS_MAXIMIZED,
            window_key::IS_FULLSCREEN,
            window_key::COLOR_SCHEME,
        ];
        for key in keys {
            assert!(
                SCHEMA.contains(&format!("<key name=\"{key}\"")),
                "key {key} is not in the schema"
            );
        }
    }
}
