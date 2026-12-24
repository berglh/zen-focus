use adw::prelude::*;

use super::Pane;
use crate::config::Config;

/// The Settings content pane
pub struct Settings {
    scrolled_window: gtk::ScrolledWindow,
}

impl Settings {
    pub fn new(config: &Config) -> Self {
        let adjustment =
            gtk::Adjustment::new(config.settings.double("interval"), 0.1, 10.0, 0.1, 1.0, 0.0);
        let interval_seconds = adw::SpinRow::builder()
            .title("Sampling interval (seconds)")
            .subtitle(
                "How often the sensors are read. Current, min and max follow every sample; \
                 the mean is updated once a second.",
            )
            .digits(1)
            .snap_to_ticks(true)
            .can_focus(true)
            .selectable(false)
            .adjustment(&adjustment)
            .build();
        config
            .settings
            .bind("interval", &interval_seconds, "value")
            .build();
        let refresh_adjustment = gtk::Adjustment::new(
            config.settings.double("refresh-interval"),
            0.1,
            10.0,
            0.1,
            1.0,
            0.0,
        );
        let refresh_seconds = adw::SpinRow::builder()
            .title("Display refresh interval (seconds)")
            .subtitle(
                "How often the tables are redrawn. A faster refresh increases the overhead of \
                 this app: each redraw costs about 0.7 ms of CPU, roughly 0.1% of a core at 1 s \
                 and 0.8% at 0.1 s.",
            )
            .digits(1)
            .snap_to_ticks(true)
            .can_focus(true)
            .selectable(false)
            .adjustment(&refresh_adjustment)
            .build();
        config
            .settings
            .bind("refresh-interval", &refresh_seconds, "value")
            .build();

        let run_in_background = adw::SwitchRow::builder()
            .title("Run in background")
            .subtitle("Keep running in the system tray when the window is closed")
            .build();
        config
            .settings
            .bind("run-in-background", &run_in_background, "active")
            .build();

        let colour_temperatures = adw::SwitchRow::builder()
            .title("Colour temperatures")
            .subtitle(
                "Colour the values by how close they are to the CPU's thermal limit: yellow within \
                 20 °C, orange within 10 °C and red within 5 °C. Cool values are light blue.",
            )
            .build();
        config
            .settings
            .bind("colour-temperatures", &colour_temperatures, "active")
            .build();

        let cool_adjustment = gtk::Adjustment::new(
            config.settings.double("cool-below"),
            0.0,
            100.0,
            1.0,
            5.0,
            0.0,
        );
        let cool_below = adw::SpinRow::builder()
            .title("Cool below (°C)")
            .subtitle("Values under this temperature are shown in light blue.")
            .snap_to_ticks(true)
            .can_focus(true)
            .selectable(false)
            .adjustment(&cool_adjustment)
            .build();
        config
            .settings
            .bind("cool-below", &cool_below, "value")
            .build();

        let limit_adjustment = gtk::Adjustment::new(
            config.settings.double("thermal-limit"),
            0.0,
            125.0,
            1.0,
            5.0,
            0.0,
        );
        let thermal_limit = adw::SpinRow::builder()
            .title("CPU thermal limit (°C)")
            .subtitle(
                "0 uses the limit read from the CPU, when it can be read. Set a value to use \
                 your own, for example when the CPU does not report one.",
            )
            .snap_to_ticks(true)
            .can_focus(true)
            .selectable(false)
            .adjustment(&limit_adjustment)
            .build();
        config
            .settings
            .bind("thermal-limit", &thermal_limit, "value")
            .build();

        // The two thresholds only matter while the colours are on
        for row in [&cool_below, &thermal_limit] {
            colour_temperatures
                .bind_property("active", row, "sensitive")
                .sync_create()
                .build();
        }

        let colour_group = adw::PreferencesGroup::builder()
            .title("Temperature colours")
            .build();
        colour_group.add_css_class("settings-group");
        colour_group.add(&colour_temperatures);
        colour_group.add(&cool_below);
        colour_group.add(&thermal_limit);

        let preferences_group = adw::PreferencesGroup::new();
        preferences_group.add_css_class("settings-group");
        preferences_group.add(&interval_seconds);
        preferences_group.add(&refresh_seconds);
        preferences_group.add(&run_in_background);
        let preferences_page = adw::PreferencesPage::new();
        preferences_page.add(&preferences_group);
        preferences_page.add(&colour_group);

        let scrolled_window = gtk::ScrolledWindow::builder()
            .vexpand(true)
            .child(&preferences_page)
            .build();

        Self { scrolled_window }
    }
}

impl Pane for Settings {
    fn title(&self) -> &'static str {
        "Settings"
    }

    fn widget(&self) -> &gtk::Widget {
        self.scrolled_window.upcast_ref()
    }

    fn bottom_bar(&self) -> bool {
        false
    }
}
