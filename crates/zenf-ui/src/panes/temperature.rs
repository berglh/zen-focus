use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use adw::prelude::*;
use gtk::{gio, glib};
use zenf_core::hwmon::Kind;
use zenf_core::monitor::{Group, Monitor, SensorInfo};
use zenf_core::smu;

use super::Pane;
use crate::config::{Config, settings_key};
use crate::sensor_table::{Colouring, SensorTable};

/// The Temperatures content pane: one table for each monitored device
pub struct Temperature {
    scrolled_window: gtk::ScrolledWindow,
}

impl Temperature {
    pub fn new(config: &Config, monitor: Arc<Monitor>) -> Self {
        let devices = monitor.devices();
        if devices.is_empty() {
            return Self {
                scrolled_window: no_sensors(),
            };
        }

        let page = adw::PreferencesPage::new();
        // The CPU's thermal limit, from the SMU. It is read once: it does not change.
        let cpu_limit = smu::cpu_thermal_limit();
        let mut tables = Vec::new();
        for (index, device) in devices.iter().enumerate() {
            let is_cpu = device.group == Group::Cpu;
            let table = SensorTable::new(&device.sensors, if is_cpu { cpu_limit } else { None });

            let expander = adw::ExpanderRow::builder()
                .title(device.group.title())
                .subtitle(device.chip.as_str())
                .expanded(true)
                .build();
            expander.set_css_classes(&["expander"]);
            expander.add_row(table.widget());

            let group = adw::PreferencesGroup::new();
            group.add(&expander);
            page.add(&group);

            tables.push((index, table, is_cpu));
        }

        let air = AirTable::new();
        page.add(&air.group);

        let scrolled_window = gtk::ScrolledWindow::builder()
            .vexpand(true)
            .child(&page)
            .build();

        // The statistics are collected all the time, but the tables are only refreshed
        // while they are on screen
        let refresher = Rc::new(Refresher {
            monitor,
            tables,
            air,
            settings: config.settings.clone(),
            source: RefCell::new(None),
        });
        scrolled_window.connect_map(glib::clone!(
            #[strong]
            refresher,
            move |_| refresher.start()
        ));
        scrolled_window.connect_unmap(glib::clone!(
            #[strong]
            refresher,
            move |_| refresher.stop()
        ));
        config.settings.connect_changed(
            Some(settings_key::REFRESH_INTERVAL),
            glib::clone!(
                #[strong]
                refresher,
                move |_, _| refresher.restart_if_running()
            ),
        );
        // Show a change of the colour settings straight away, not at the next refresh
        for key in [
            settings_key::COLOUR_TEMPERATURES,
            settings_key::COOL_BELOW,
            settings_key::THERMAL_LIMIT,
        ] {
            config.settings.connect_changed(
                Some(key),
                glib::clone!(
                    #[strong]
                    refresher,
                    move |_, _| refresher.refresh_if_running()
                ),
            );
        }

        Self { scrolled_window }
    }
}

/// The table of the 1-Wire air sensor, shown only while the sensor is turned on. It has no
/// temperature colours, which are about thermal limits.
struct AirTable {
    group: adw::PreferencesGroup,
    expander: adw::ExpanderRow,
    table: SensorTable,
}

impl AirTable {
    fn new() -> Self {
        let table = SensorTable::new(
            &[SensorInfo {
                label: "Ambient".to_owned(),
                kind: Kind::Temperature,
                unit: Kind::Temperature.unit(),
                limit: None,
            }],
            None,
        );
        // The subtitle can hold an error message, which is not markup
        let expander = adw::ExpanderRow::builder()
            .title("Air")
            .use_markup(false)
            .expanded(true)
            .build();
        expander.set_css_classes(&["expander"]);
        expander.add_row(table.widget());
        let group = adw::PreferencesGroup::builder().visible(false).build();
        group.add(&expander);
        Self {
            group,
            expander,
            table,
        }
    }

    fn update(&self, monitor: &Monitor) {
        let reading = monitor.air_reading();
        self.group.set_visible(reading.is_some());
        if let Some(reading) = reading {
            self.expander
                .set_subtitle(reading.error.as_deref().unwrap_or("DS18B20 on 1-Wire"));
            self.table.update(&[reading.stats], None);
        }
    }
}

/// Refreshes the tables from the monitor on a timer
struct Refresher {
    monitor: Arc<Monitor>,
    /// The device number, its table and whether it is the CPU (which uses the CPU limit setting)
    tables: Vec<(usize, SensorTable, bool)>,
    air: AirTable,
    settings: gio::Settings,
    source: RefCell<Option<glib::SourceId>>,
}

impl Refresher {
    fn refresh(&self) {
        let enabled = self.settings.boolean(settings_key::COLOUR_TEMPERATURES);
        let cool_below = self.settings.double(settings_key::COOL_BELOW);
        let limit = self.settings.double(settings_key::THERMAL_LIMIT);
        for (device, table, is_cpu) in &self.tables {
            let colouring = enabled.then_some(Colouring {
                cool_below,
                limit_override: (*is_cpu && limit > 0.0).then_some(limit),
            });
            table.update(&self.monitor.snapshot(*device), colouring);
        }
        self.air.update(&self.monitor);
    }

    fn start(self: &Rc<Self>) {
        self.stop();
        self.refresh();

        let refresher = Rc::clone(self);
        let interval =
            Duration::from_secs_f64(self.settings.double(settings_key::REFRESH_INTERVAL));
        let source = glib::timeout_add_local(interval, move || {
            refresher.refresh();
            glib::ControlFlow::Continue
        });
        *self.source.borrow_mut() = Some(source);
    }

    fn stop(&self) {
        if let Some(source) = self.source.borrow_mut().take() {
            source.remove();
        }
    }

    fn refresh_if_running(&self) {
        if self.source.borrow().is_some() {
            self.refresh();
        }
    }

    fn restart_if_running(self: &Rc<Self>) {
        if self.source.borrow().is_some() {
            self.start();
        }
    }
}

fn no_sensors() -> gtk::ScrolledWindow {
    let status = adw::StatusPage::builder()
        .icon_name("zenf-temp-symbolic")
        .title("No temperature sensors found")
        .description("The k10temp driver was not detected on this system.")
        .build();

    gtk::ScrolledWindow::builder()
        .vexpand(true)
        .child(&status)
        .build()
}

impl Pane for Temperature {
    fn title(&self) -> &'static str {
        "Temperatures"
    }

    fn widget(&self) -> &gtk::Widget {
        self.scrolled_window.upcast_ref()
    }
}
