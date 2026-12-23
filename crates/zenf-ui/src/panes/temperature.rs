use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use adw::prelude::*;
use gtk::{gio, glib};
use zenf_core::monitor::Monitor;

use super::Pane;
use crate::config::Config;
use crate::sensor_table::SensorTable;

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
        let mut tables = Vec::new();
        for (index, device) in devices.iter().enumerate() {
            let table = SensorTable::new(&device.sensors);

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

            tables.push((index, table));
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
            Some("refresh-interval"),
            glib::clone!(
                #[strong]
                refresher,
                move |_, _| refresher.restart_if_running()
            ),
        );

        Self { scrolled_window }
    }
}

/// Refreshes the tables from the monitor on a timer
struct Refresher {
    monitor: Arc<Monitor>,
    tables: Vec<(usize, SensorTable)>,
    settings: gio::Settings,
    source: RefCell<Option<glib::SourceId>>,
}

impl Refresher {
    fn refresh(&self) {
        for (device, table) in &self.tables {
            table.update(&self.monitor.snapshot(*device));
        }
    }

    fn start(self: &Rc<Self>) {
        self.stop();
        self.refresh();

        let refresher = Rc::clone(self);
        let interval = Duration::from_secs_f64(self.settings.double("refresh-interval"));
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
