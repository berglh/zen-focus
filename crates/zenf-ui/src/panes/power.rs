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

/// Mouse-over descriptions of the SOC, PPT, TDC and EDC rows, in that order
const ROW_DESCRIPTIONS: [&str; 4] = [
    "The power drawn by the SOC, which on this CPU is the I/O die: the memory controller, \
     Infinity Fabric and I/O. It counts against the PPT.",
    "Package Power Tracking: the most power the CPU package may draw, in watts. It includes \
     the cores and the SOC.",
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
        let mut readouts = Vec::new();
        // The package power comes first
        if let Status::Supported(layout) = monitor.smu_status() {
            let (group, rows, values) = package_group(layout.name);
            page.add(&group);
            limit_rows = rows;
            readouts = values;
        }

        if let Some(source) = monitor.clock_source() {
            let subtitle = match (source, monitor.smu_status()) {
                (ClockSource::Smu, Status::Supported(layout)) => {
                    format!(
                        "Effective and requested clocks, SMU PM table ({})",
                        layout.name
                    )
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
        connect_refresh(
            &scrolled_window,
            config,
            monitor,
            limit_rows,
            readouts,
            core_tables,
        );
        Self { scrolled_window }
    }

    fn from_status(title: &str, description: &str) -> Self {
        Self {
            scrolled_window: status_page(title, description),
        }
    }
}

// The descriptions over the expander headers, in Pango markup
const CORE_POWER_DESCRIPTION: &str = "<b>Current</b>: The power and voltage of each physical core, from the ryzen_smu PM table.\n\n\
     <b>Mean and Max</b>: Of the power, then of the voltage.";

const CLOCK_DESCRIPTION_SMU: &str = "<b>Current</b>: The effective clock from the ryzen_smu PM table, in MHz. It is averaged over sleep; it is shown as 0 only when the same sample reports 0% active (C0).\n\n\
     <b>Requested</b>: The frequency requested by the firmware from the PM table. It can differ from the effective clock, for example under clock stretching. Min, Mean and Max are for Current.\n\n\
     <b>State</b>: Where the core spent most of its time in the last sample. A filled circle is active (C0), a ring is idle (CC1) and a moon is sleep (CC6). Mouse over an icon for the shares.\n\n\
     <b>Rank</b>: The firmware's preferred-core ranking (acpi_cppc highest_perf, higher boosts higher). A filled star marks the best-ranked cores and an outlined star the next best. The ranking predicts the best cores, but not the order of the rest.";

const CLOCK_DESCRIPTION_KERNEL: &str = "<b>Values</b>: The clock of each physical core, as the kernel reports it (cpuinfo_avg_freq). It is used because the ryzen_smu PM table is not available.\n\n\
     <b>Rank</b>: The firmware's preferred-core ranking (acpi_cppc highest_perf, higher boosts higher). A filled star marks the best-ranked cores and an outlined star the next best. The ranking predicts the best cores, but not the order of the rest.";

/// The fabric and memory clocks and the SOC voltages, then the package limits, in a
/// collapsible block like the tables on the Temperatures pane
fn package_group(layout_name: &str) -> (adw::PreferencesGroup, Vec<LimitRow>, Vec<Readout>) {
    let expander = adw::ExpanderRow::builder()
        .title("CPU package power")
        .subtitle(format!("SMU PM table ({layout_name})"))
        .expanded(true)
        .build();
    expander.set_css_classes(&["expander"]);
    let rows = vec![
        LimitRow::new("SOC", "I/O die power usage", Metric::SocPower, None),
        LimitRow::new(
            "PPT",
            "Package power tracking",
            Metric::Ppt,
            Some(Metric::PptLimit),
        ),
        LimitRow::new(
            "TDC",
            "Thermal design current",
            Metric::Tdc,
            Some(Metric::TdcLimit),
        ),
        LimitRow::new(
            "EDC",
            "Electrical design current",
            Metric::Edc,
            Some(Metric::EdcLimit),
        ),
    ];
    let (values_row, readouts) = readout_row();
    expander.add_row(&values_row);
    for (row, description) in rows.iter().zip(ROW_DESCRIPTIONS) {
        row.row.set_tooltip_text(Some(description));
        expander.add_row(&row.row);
    }
    header_tooltip(
        &expander,
        &values_row,
        "<b>Clocks and voltages</b>: The fabric and memory clocks and the SOC voltages, from the \
         ryzen_smu PM table.\n\n\
         <b>Limits</b>: The CPU package limits and their live values. The limits are the ones in \
         effect now, including any set in the BIOS.",
    );
    let group = adw::PreferencesGroup::new();
    group.add(&expander);
    (group, rows, readouts)
}

/// Show a description over the header of an expander only. A plain tooltip would also show
/// over everything inside it that has none of its own. `content` is its first row.
fn header_tooltip(expander: &adw::ExpanderRow, content: &impl IsA<gtk::Widget>, description: &str) {
    let content = content.upcast_ref::<gtk::Widget>().downgrade();
    let description = description.to_owned();
    expander.set_has_tooltip(true);
    expander.connect_query_tooltip(move |expander, _, y, _, tooltip| {
        // The content is unmapped while the expander is closed
        let over_content = content.upgrade().is_some_and(|content| {
            content.is_mapped()
                && content
                    .compute_bounds(expander)
                    .is_some_and(|bounds| f64::from(y) >= f64::from(bounds.y()))
        });
        if !over_content {
            tooltip.set_markup(Some(&description));
        }
        !over_content
    });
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
    show_requested: bool,
}

impl CoreTable {
    fn new(monitor: &Monitor, source: Source, ranked: &[(Tier, Option<u32>)]) -> Self {
        let show_requested =
            matches!(source, Source::Clock) && monitor.clock_source() == Some(ClockSource::Smu);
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
                // The states come from the PM table, like the clocks when it can be used
                let show_state = monitor.clock_source() == Some(ClockSource::Smu);
                if show_requested {
                    SensorTable::with_ranks_and_requested(&sensors, ranked, show_state)
                } else {
                    SensorTable::with_ranks(&sensors, ranked, show_state)
                }
            }
            Source::CorePower => SensorTable::core_power(&labels),
        };
        Self {
            source,
            table,
            show_requested,
        }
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
        expander.add_row(self.table.widget());
        header_tooltip(&expander, self.table.widget(), description);
        let group = adw::PreferencesGroup::new();
        group.add(&expander);
        group
    }

    fn update(&self, monitor: &Monitor) {
        match self.source {
            Source::Clock => {
                self.table.update(&monitor.clock_stats(), None);
                if self.show_requested {
                    self.table
                        .update_requested(&monitor.smu_core_stats(CoreMetric::RequestedClock));
                }
                self.table.update_states(&monitor.core_residency());
            }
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
    /// `None` for a value with no limit of its own
    limit: Option<Metric>,
    tooltip: RefCell<String>,
}

impl LimitRow {
    fn new(title: &str, subtitle: &str, metric: Metric, limit: Option<Metric>) -> Self {
        // Like the battery bars in GNOME Settings > Power. The default offsets would colour
        // the bar by how full it is, which only suits a battery.
        let bar = gtk::LevelBar::builder()
            .valign(gtk::Align::Center)
            .width_request(200)
            .build();
        bar.remove_offset_value(None);
        let value = gtk::Label::builder()
            .xalign(1.0)
            .width_chars(17)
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
        let limit = self
            .limit
            .and_then(|limit| monitor.smu_stats(limit))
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
            None if self.limit.is_none() => {
                format!("{:.1} {unit} of {:.1} {unit}", stats.current, stats.max)
            }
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

/// The values above the package limits, by column: a clock, then two voltages
const VALUE_COLUMNS: [&[Metric]; 3] = [
    &[Metric::Fclk, Metric::SocVoltageSet, Metric::SocVoltage],
    &[Metric::Uclk, Metric::VddgIod, Metric::VddgCcd],
    &[Metric::Memclk, Metric::Vddp, Metric::Vddm],
];

/// What a value is, for the mouse-over on its name
fn explanation(metric: Metric) -> &'static str {
    match metric {
        Metric::SocVoltageSet => {
            "The SOC voltage the firmware asks for, as set in the BIOS. It supplies the I/O die, \
             including the memory controller."
        }
        Metric::SocVoltage => "The SOC voltage as measured, usually a little below the target.",
        Metric::VddgIod => {
            "The voltage of the Infinity Fabric data links on the I/O die. It is regulated down \
             from the SOC voltage, so it has to stay below it."
        }
        Metric::VddgCcd => {
            "The voltage of the Infinity Fabric data links on the core chiplets (CCDs). It is \
             regulated down from the SOC voltage, so it has to stay below it."
        }
        Metric::Vddp => {
            "The voltage of the memory PHY, the circuits that carry signals between the CPU and \
             the memory modules (cLDO VDDP)."
        }
        Metric::Vddm => {
            "An internal regulator (cLDO VDDM) that AMD does not document. It is thought to \
             supply the L3 cache memory."
        }
        Metric::Fclk => {
            "The Infinity Fabric clock. The fabric links the cores, the memory controller and I/O."
        }
        Metric::Uclk => {
            "The memory controller clock. Running it at the memory clock (1:1) gives the lowest \
             latency."
        }
        Metric::Memclk => "The memory clock, half the DDR transfer rate: 1800 MHz is DDR4-3600.",
        // The package limits have their own descriptions
        _ => "",
    }
}

/// One value of a tile: its name, then the number in an outlined box
struct Readout {
    cell: gtk::Box,
    value: gtk::Label,
    metric: Metric,
    tooltip: RefCell<String>,
}

impl Readout {
    fn new(metric: Metric) -> Self {
        let name = gtk::Label::builder()
            .label(metric.label())
            .xalign(0.0)
            .hexpand(true)
            .tooltip_text(explanation(metric))
            .build();
        let value = gtk::Label::builder()
            .label("—")
            .width_chars(8)
            .xalign(0.5)
            .css_classes(["numeric", "value-box"])
            .build();
        let cell = gtk::Box::builder().spacing(8).build();
        cell.append(&name);
        cell.append(&value);
        Self {
            cell,
            value,
            metric,
            tooltip: RefCell::new(String::new()),
        }
    }

    fn update(&self, monitor: &Monitor) {
        let Some(stats) = monitor.smu_stats(self.metric) else {
            self.value.set_label("—");
            return;
        };
        let unit = self.metric.unit();
        let decimals = self.metric.decimals();
        self.value
            .set_label(&format!("{:.decimals$} {unit}", stats.current));
        let tooltip = format!(
            "Min {:.decimals$} {unit}, mean {:.decimals$} {unit}, max {:.decimals$} {unit}",
            stats.min, stats.mean, stats.max
        );
        if *self.tooltip.borrow() != tooltip {
            self.value.set_tooltip_text(Some(&tooltip));
            *self.tooltip.borrow_mut() = tooltip;
        }
    }
}

/// The row of clocks and voltages. A grid, not a wrapping box: each column is only as wide as
/// its own values, so three of them fit in the width of a preferences page.
fn readout_row() -> (gtk::ListBoxRow, Vec<Readout>) {
    let grid = gtk::Grid::builder()
        .column_spacing(24)
        .row_spacing(6)
        .margin_top(12)
        .margin_bottom(12)
        .margin_start(12)
        .margin_end(12)
        .build();
    // Every box is as wide as the widest value, whatever its unit
    let boxes = gtk::SizeGroup::new(gtk::SizeGroupMode::Horizontal);
    let mut readouts = Vec::new();
    for (x, column) in (0..).zip(VALUE_COLUMNS) {
        for (y, &metric) in (0..).zip(column) {
            let readout = Readout::new(metric);
            boxes.add_widget(&readout.value);
            grid.attach(&readout.cell, x, y, 1, 1);
            readouts.push(readout);
        }
    }
    // Nothing happens on a click, so the row does not highlight
    let row = gtk::ListBoxRow::builder()
        .activatable(false)
        .child(&grid)
        .build();
    (row, readouts)
}

/// Refresh the rows from the monitor on a timer, only while the pane is on screen
fn connect_refresh(
    scrolled_window: &gtk::ScrolledWindow,
    config: &Config,
    monitor: Arc<Monitor>,
    rows: Vec<LimitRow>,
    readouts: Vec<Readout>,
    tables: Vec<CoreTable>,
) {
    let refresher = Rc::new(Refresher {
        monitor,
        rows,
        readouts,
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
    readouts: Vec<Readout>,
    tables: Vec<CoreTable>,
    settings: gtk::gio::Settings,
    source: RefCell<Option<glib::SourceId>>,
}

impl Refresher {
    fn refresh(&self) {
        for row in &self.rows {
            row.update(&self.monitor);
        }
        for readout in &self.readouts {
            readout.update(&self.monitor);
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
