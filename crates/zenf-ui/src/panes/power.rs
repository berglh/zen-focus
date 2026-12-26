use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use adw::prelude::*;
use gtk::glib;
use zenf_core::cores::{self, Tier};
use zenf_core::hwmon::Kind;
use zenf_core::monitor::{ClockSource, Monitor, SensorInfo};
use zenf_core::smu::{CoreMetric, Metric, Status};
use zenf_core::stats::Stats;

use super::Pane;
use crate::config::{Config, settings_key};
use crate::sensor_table::SensorTable;

/// The PM table reports a limit of 4096 when the BIOS sets none
const NO_LIMIT_FROM: f64 = 4096.0;

/// Mouse-over descriptions of the PPT, TDC and EDC rows, in that order
const ROW_DESCRIPTIONS: [&str; 3] = [
    "Package Power Tracking: the most power the CPU package may draw, in watts. It includes \
     the cores and the SoC.",
    "Thermal Design Current: the most current the voltage regulators may deliver continuously, \
     in amps.",
    "Electrical Design Current: the most current the voltage regulators may deliver in short \
     bursts, in amps. The table has no measured value. This is an estimate: the table's field \
     scaled by the average core C0 residency, and not below the TDC. The bar widens when the \
     estimate exceeds the limit.",
];

/// The Power Usage content pane
pub struct Power {
    scrolled_window: gtk::ScrolledWindow,
}

impl Power {
    pub fn new(config: &Config, monitor: Arc<Monitor>) -> Self {
        let ranks: Vec<Option<u32>> = monitor.cores().iter().map(|core| core.rank).collect();
        let ranked: Vec<(Tier, Option<u32>)> =
            cores::tiers(&ranks).into_iter().zip(ranks).collect();
        let page = adw::PreferencesPage::new();
        let mut core_tables = Vec::new();
        let mut limit_rows = Vec::new();
        // The package power comes first
        if let Status::Supported(layout) = monitor.smu_status() {
            let (group, rows) = package_group(layout.name);
            page.add(&group);
            limit_rows = rows;
        }
        if let Some(source) = monitor.clock_source() {
            let subtitle = match (source, monitor.smu_status()) {
                (ClockSource::Smu, Status::Supported(layout)) => {
                    format!("Effective clock, SMU PM table ({})", layout.name)
                }
                _ => "Kernel average clock (cpuinfo_avg_freq)".to_owned(),
            };
            let table = CoreTable::new(&monitor, Source::Clock, &ranked);
            page.add(&table.group(
                "CPU frequency",
                &subtitle,
                match source {
                    ClockSource::Smu => CLOCK_DESCRIPTION_SMU,
                    ClockSource::Kernel => CLOCK_DESCRIPTION_KERNEL,
                },
                true,
            ));
            core_tables.push(table);
        }
        match monitor.smu_status() {
            Status::Supported(layout) => {
                if monitor.clock_source() == Some(ClockSource::Smu) {
                    let table = CoreTable::new(&monitor, Source::CorePower, &ranked);
                    page.add(&table.group(
                        "CPU core power",
                        &format!("SMU PM table ({})", layout.name),
                        CORE_POWER_DESCRIPTION,
                        false,
                    ));
                    core_tables.push(table);
                }
            }
            Status::Unsupported { version, .. } if core_tables.is_empty() => {
                return Self::from_status(
                    "Unsupported PM table",
                    &format!(
                        "The ryzen_smu driver reports PM table version {version:#010x}, which has no known layout yet. No values are shown rather than guessed ones."
                    ),
                );
            }
            Status::Missing if core_tables.is_empty() => {
                return Self::from_status(
                    "ryzen_smu driver not found",
                    "Install and load the ryzen_smu driver to see the package limits.",
                );
            }
            // The clocks are shown from the kernel, and the rest needs the PM table
            Status::Unsupported { version, .. } => {
                page.add(&notice_group(&format!(
                    "The ryzen_smu driver reports PM table version {version:#010x}, which has no known layout yet. The package limits and core power are not shown rather than guessed."
                )));
            }
            Status::Missing => page.add(&notice_group(
                "The ryzen_smu driver was not found. The package limits and core power need it.",
            )),
        }
        let scrolled_window = gtk::ScrolledWindow::builder()
            .vexpand(true)
            .child(&page)
            .build();
        connect_refresh(&scrolled_window, config, monitor, limit_rows, core_tables);
        Self { scrolled_window }
    }

    fn from_status(title: &str, description: &str) -> Self {
        Self {
            scrolled_window: status_page(title, description),
        }
    }
}

const CORE_POWER_DESCRIPTION: &str = "The power and voltage of each physical core, from the ryzen_smu PM table. \
     Current shows both. The mean and maximum of the power, then of the voltage, follow.";

const CLOCK_DESCRIPTION_SMU: &str = "The clock of each physical core. This is the effective clock from the ryzen_smu PM table, averaged over sleep, so idle cores read near 0 MHz. \
     Rank is the firmware's preferred-core ranking (acpi_cppc highest_perf, higher boosts higher). A star marks the best-ranked cores and a dot the next best. The ranking predicts the best cores, but not the order of the rest.";

const CLOCK_DESCRIPTION_KERNEL: &str = "The clock of each physical core, as the kernel reports it (cpuinfo_avg_freq). It is used because the ryzen_smu PM table is not available. \
     Rank is the firmware's preferred-core ranking (acpi_cppc highest_perf, higher boosts higher). A star marks the best-ranked cores and a dot the next best. The ranking predicts the best cores, but not the order of the rest.";

/// The PPT, TDC and EDC rows in a collapsible block, like the tables on the Temperatures pane
fn package_group(layout_name: &str) -> (adw::PreferencesGroup, Vec<LimitRow>) {
    let expander = adw::ExpanderRow::builder()
        .title("CPU package power")
        .subtitle(format!("SMU PM table ({layout_name})"))
        .expanded(true)
        .build();
    expander.set_css_classes(&["expander"]);
    let rows = vec![
        LimitRow::new(
            "PPT",
            "Package power tracking",
            Metric::Ppt,
            Metric::PptLimit,
        ),
        LimitRow::new(
            "TDC",
            "Thermal design current",
            Metric::Tdc,
            Metric::TdcLimit,
        ),
        LimitRow::new(
            "EDC",
            "Electrical design current",
            Metric::Edc,
            Metric::EdcLimit,
        ),
    ];
    // Mouse-over descriptions. The rows have their own, so the one of the expander only
    // shows over its header.
    expander.set_tooltip_text(Some(
        "The CPU package limits and their live values, read from the ryzen_smu PM table. \
         The limits are the ones in effect now, including any set in the BIOS.",
    ));
    for (row, description) in rows.iter().zip(ROW_DESCRIPTIONS) {
        row.row.set_tooltip_text(Some(description));
        expander.add_row(&row.row);
    }
    let group = adw::PreferencesGroup::new();
    group.add(&expander);
    (group, rows)
}

fn notice_group(text: &str) -> adw::PreferencesGroup {
    adw::PreferencesGroup::builder().description(text).build()
}

/// Which per-core values a table shows
#[derive(Clone, Copy)]
enum Source {
    /// The clocks, from the PM table or the kernel
    Clock,
    /// The power and voltage, from the PM table
    CorePower,
}

/// A table with a row for each physical core
struct CoreTable {
    source: Source,
    table: SensorTable,
}

impl CoreTable {
    fn new(monitor: &Monitor, source: Source, ranked: &[(Tier, Option<u32>)]) -> Self {
        let labels: Vec<String> = monitor
            .cores()
            .iter()
            .map(|core| format!("Core {}", core.id))
            .collect();
        let table = match source {
            Source::Clock => {
                let sensors: Vec<SensorInfo> = labels
                    .into_iter()
                    .map(|label| SensorInfo {
                        label,
                        kind: Kind::Frequency,
                        unit: Kind::Frequency.unit(),
                        limit: None,
                    })
                    .collect();
                SensorTable::with_ranks(&sensors, ranked)
            }
            Source::CorePower => SensorTable::core_power(&labels),
        };
        Self { source, table }
    }

    /// The table in a collapsible block, like the tables on the Temperatures pane
    fn group(
        &self,
        title: &str,
        subtitle: &str,
        description: &str,
        expanded: bool,
    ) -> adw::PreferencesGroup {
        let expander = adw::ExpanderRow::builder()
            .title(title)
            .subtitle(subtitle)
            .expanded(expanded)
            .build();
        expander.set_css_classes(&["expander"]);
        expander.set_tooltip_text(Some(description));
        expander.add_row(self.table.widget());
        let group = adw::PreferencesGroup::new();
        group.add(&expander);
        group
    }

    fn update(&self, monitor: &Monitor) {
        match self.source {
            Source::Clock => self.table.update(&monitor.clock_stats(), None),
            Source::CorePower => self.table.update_core_power(
                &monitor.smu_core_stats(CoreMetric::Power),
                &monitor.smu_core_stats(CoreMetric::Voltage),
            ),
        }
    }
}

fn status_page(title: &str, description: &str) -> gtk::ScrolledWindow {
    let status = adw::StatusPage::builder()
        .icon_name("zenf-power-symbolic")
        .title(title)
        .description(description)
        .build();
    gtk::ScrolledWindow::builder()
        .vexpand(true)
        .child(&status)
        .build()
}

/// One package limit: a level bar of the live value against its limit, and the numbers
struct LimitRow {
    row: adw::ActionRow,
    bar: gtk::LevelBar,
    value: gtk::Label,
    metric: Metric,
    limit: Metric,
    tooltip: RefCell<String>,
}

impl LimitRow {
    fn new(title: &str, subtitle: &str, metric: Metric, limit: Metric) -> Self {
        // Like the battery bars in GNOME Settings > Power. The default offsets would colour
        // the bar by how full it is, which only suits a battery.
        let bar = gtk::LevelBar::builder()
            .valign(gtk::Align::Center)
            .width_request(200)
            .build();
        bar.remove_offset_value(None);
        let value = gtk::Label::builder()
            .xalign(1.0)
            .width_chars(14)
            .css_classes(["numeric"])
            .label("—")
            .build();
        let suffix = gtk::Box::builder()
            .spacing(12)
            .valign(gtk::Align::Center)
            .build();
        suffix.append(&bar);
        suffix.append(&value);
        let row = adw::ActionRow::builder()
            .title(title)
            .subtitle(subtitle)
            .build();
        row.add_suffix(&suffix);
        Self {
            row,
            bar,
            value,
            metric,
            limit,
            tooltip: RefCell::new(String::new()),
        }
    }

    fn update(&self, monitor: &Monitor) {
        let limit = monitor
            .smu_stats(self.limit)
            .map(|stats| stats.current)
            .filter(|limit| *limit > 0.0 && *limit < NO_LIMIT_FROM);
        let unit = self.metric.unit();
        let Some(stats) = monitor.smu_stats(self.metric) else {
            self.value.set_label("—");
            return;
        };
        // The scale is the limit in the table, raised to the highest value seen when a value
        // exceeds it (EDC can). With no limit it is the highest value seen.
        let scale = limit.map_or(stats.max.max(1.0), |limit| limit.max(stats.max));
        self.bar.set_max_value(scale);
        self.bar.set_value(stats.current);
        let text = match limit {
            Some(limit) => format!("{:.1} {unit} of {limit:.0} {unit}", stats.current),
            None => format!("{:.1} {unit}", stats.current),
        };
        self.value.set_label(&text);
        self.set_tooltip(&stats, unit);
    }

    fn set_tooltip(&self, stats: &Stats, unit: &str) {
        let text = format!(
            "Min {:.1} {unit}, mean {:.1} {unit}, max {:.1} {unit}",
            stats.min, stats.mean, stats.max
        );
        if *self.tooltip.borrow() != text {
            self.bar.set_tooltip_text(Some(&text));
            *self.tooltip.borrow_mut() = text;
        }
    }
}

/// Refresh the rows from the monitor on a timer, only while the pane is on screen
fn connect_refresh(
    scrolled_window: &gtk::ScrolledWindow,
    config: &Config,
    monitor: Arc<Monitor>,
    rows: Vec<LimitRow>,
    tables: Vec<CoreTable>,
) {
    let refresher = Rc::new(Refresher {
        monitor,
        rows,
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
}

struct Refresher {
    monitor: Arc<Monitor>,
    rows: Vec<LimitRow>,
    tables: Vec<CoreTable>,
    settings: gtk::gio::Settings,
    source: RefCell<Option<glib::SourceId>>,
}

impl Refresher {
    fn refresh(&self) {
        for row in &self.rows {
            row.update(&self.monitor);
        }
        for table in &self.tables {
            table.update(&self.monitor);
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

    fn restart_if_running(self: &Rc<Self>) {
        if self.source.borrow().is_some() {
            self.start();
        }
    }
}

impl Pane for Power {
    fn title(&self) -> &'static str {
        "Power Usage"
    }

    fn widget(&self) -> &gtk::Widget {
        self.scrolled_window.upcast_ref()
    }
}
