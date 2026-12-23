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

        let preferences_group = adw::PreferencesGroup::new();
        preferences_group.add_css_class("settings-group");
        preferences_group.add(&interval_seconds);
        preferences_group.add(&refresh_seconds);
        preferences_group.add(&run_in_background);
        let preferences_page = adw::PreferencesPage::new();
        preferences_page.add(&preferences_group);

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
