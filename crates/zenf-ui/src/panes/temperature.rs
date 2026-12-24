use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use adw::prelude::*;
use gtk::{gio, glib};
use zenf_core::monitor::{Group, Monitor};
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

        let scrolled_window = gtk::ScrolledWindow::builder()
            .vexpand(true)
            .child(&page)
            .build();

        // The statistics are collected all the time, but the tables are only refreshed
        // while they are on screen
        let refresher = Rc::new(Refresher {
            monitor,
            tables,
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

/// Refreshes the tables from the monitor on a timer
struct Refresher {
    monitor: Arc<Monitor>,
    /// The device number, its table and whether it is the CPU (which uses the CPU limit setting)
    tables: Vec<(usize, SensorTable, bool)>,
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
