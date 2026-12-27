use adw::prelude::*;
use gtk::glib;

use super::{Pane, appearance};
use crate::config::{Config, settings_key, window_key};

/// The Settings content pane
pub struct Settings {
    scrolled_window: gtk::ScrolledWindow,
}

impl Settings {
    /// `navigation` is where sub-pages, like Appearance, are pushed
    pub fn new(config: &Config, navigation: &adw::NavigationView) -> Self {
        let adjustment = gtk::Adjustment::new(
            config.settings.double(settings_key::INTERVAL),
            0.1,
            10.0,
            0.1,
            1.0,
            0.0,
        );
        let interval_seconds = adw::SpinRow::builder()
            .title("Sampling interval")
            .subtitle("How often the sensors are read in seconds")
            .digits(1)
            .snap_to_ticks(true)
            .can_focus(true)
            .selectable(false)
            .adjustment(&adjustment)
            .build();
        config
            .settings
            .bind(settings_key::INTERVAL, &interval_seconds, "value")
            .build();
        let refresh_adjustment = gtk::Adjustment::new(
            config.settings.double(settings_key::REFRESH_INTERVAL),
            0.1,
            10.0,
            0.1,
            1.0,
            0.0,
        );
        let refresh_seconds = adw::SpinRow::builder()
            .title("Display refresh interval")
            .subtitle("How often the tables are redrawn in seconds, faster uses more CPU")
            .digits(1)
            .snap_to_ticks(true)
            .can_focus(true)
            .selectable(false)
            .adjustment(&refresh_adjustment)
            .build();
        config
            .settings
            .bind(settings_key::REFRESH_INTERVAL, &refresh_seconds, "value")
            .build();

        let fan_adjustment = gtk::Adjustment::new(
            config.settings.double(settings_key::FAN_INTERVAL),
            1.0,
            30.0,
            1.0,
            5.0,
            0.0,
        );
        let fan_seconds = adw::SpinRow::builder()
            .title("Fan and pump polling interval")
            .subtitle(
                "How often chips with fan or pump speeds are read in seconds, reads can be slow",
            )
            .digits(0)
            .snap_to_ticks(true)
            .can_focus(true)
            .selectable(false)
            .adjustment(&fan_adjustment)
            .build();
        config
            .settings
            .bind(settings_key::FAN_INTERVAL, &fan_seconds, "value")
            .build();
        let run_in_background = adw::SwitchRow::builder()
            .title("Run in background")
            .subtitle("Keep running in the system tray when the window is closed")
            .build();
        config
            .settings
            .bind(
                settings_key::RUN_IN_BACKGROUND,
                &run_in_background,
                "active",
            )
            .build();

        let colour_temperatures = adw::SwitchRow::builder()
            .title("Colour temperatures")
            .subtitle("Colour values by how close they are to the thermal limit")
            .build();
        config
            .settings
            .bind(
                settings_key::COLOUR_TEMPERATURES,
                &colour_temperatures,
                "active",
            )
            .build();

        let cool_adjustment = gtk::Adjustment::new(
            config.settings.double(settings_key::COOL_BELOW),
            0.0,
            100.0,
            1.0,
            5.0,
            0.0,
        );
        let cool_below = adw::SpinRow::builder()
            .title("Cool below (°C)")
            .subtitle("Show values below this temperature in light blue")
            .snap_to_ticks(true)
            .can_focus(true)
            .selectable(false)
            .adjustment(&cool_adjustment)
            .build();
        config
            .settings
            .bind(settings_key::COOL_BELOW, &cool_below, "value")
            .build();

        let limit_adjustment = gtk::Adjustment::new(
            config.settings.double(settings_key::THERMAL_LIMIT),
            0.0,
            125.0,
            1.0,
            5.0,
            0.0,
        );
        let thermal_limit = adw::SpinRow::builder()
            .title("CPU thermal limit (°C)")
            .subtitle("Use 0 to read the limit from the CPU (if retrievable)")
            .snap_to_ticks(true)
            .can_focus(true)
            .selectable(false)
            .adjustment(&limit_adjustment)
            .build();
        config
            .settings
            .bind(settings_key::THERMAL_LIMIT, &thermal_limit, "value")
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
        colour_group.add(&colour_temperatures);
        colour_group.add(&cool_below);
        colour_group.add(&thermal_limit);
        let air_sensor = adw::SwitchRow::builder()
            .title("Ambient air sensor")
            .subtitle("Read a DS18B20 1-Wire sensor on a serial port")
            .build();
        config
            .settings
            .bind(settings_key::AIR_SENSOR, &air_sensor, "active")
            .build();
        // Saved with the apply button, so a half-typed path is never opened
        let air_port = adw::EntryRow::builder().title("Serial port").build();
        air_port.set_text(&config.settings.string(settings_key::AIR_SENSOR_PORT));
        air_port.set_show_apply_button(true);
        air_port.connect_apply(glib::clone!(
            #[strong]
            config,
            move |row| {
                if let Err(error) = config
                    .settings
                    .set_string(settings_key::AIR_SENSOR_PORT, &row.text())
                {
                    eprintln!("Could not save the serial port: {error}");
                }
            }
        ));
        air_sensor
            .bind_property("active", &air_port, "sensitive")
            .sync_create()
            .build();

        let development_group = adw::PreferencesGroup::builder()
            .title("Development")
            .build();
        development_group.add(&air_sensor);
        development_group.add(&air_port);

        let curve_read = adw::SwitchRow::builder()
            .title("Read offsets when the page opens")
            .subtitle("Ask for the password straight away instead of waiting for the button")
            .build();
        config
            .settings
            .bind(settings_key::CURVE_READ_ON_OPEN, &curve_read, "active")
            .build();
        let curve_group = adw::PreferencesGroup::builder()
            .title("Curve Optimizer")
            .build();
        curve_group.add(&curve_read);

        // Opens the Appearance page, like the Alert Sound row of GNOME Settings (a CcListRow:
        // the current value, then an arrow)
        let appearance_value = gtk::Label::builder()
            .label(appearance::label(
                &config.window.string(window_key::COLOR_SCHEME),
            ))
            .valign(gtk::Align::Center)
            .css_classes(["dim-label"])
            .build();
        config.window.connect_changed(
            Some(window_key::COLOR_SCHEME),
            glib::clone!(
                #[weak]
                appearance_value,
                move |settings, key| {
                    appearance_value.set_label(appearance::label(&settings.string(key)));
                }
            ),
        );
        let appearance_row = adw::ActionRow::builder()
            .title("Appearance")
            .activatable(true)
            .build();
        appearance_row.add_suffix(&appearance_value);
        appearance_row.add_suffix(&gtk::Image::from_icon_name("zenf-next-symbolic"));
        appearance_row.connect_activated(glib::clone!(
            #[weak]
            navigation,
            #[strong]
            config,
            move |_| navigation.push(&appearance::page(&config))
        ));

        let preferences_group = adw::PreferencesGroup::new();
        preferences_group.add(&appearance_row);
        preferences_group.add(&interval_seconds);
        preferences_group.add(&refresh_seconds);
        preferences_group.add(&fan_seconds);
        preferences_group.add(&run_in_background);
        let preferences_page = adw::PreferencesPage::new();
        preferences_page.add(&preferences_group);
        preferences_page.add(&colour_group);
        preferences_page.add(&curve_group);
        preferences_page.add(&development_group);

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
