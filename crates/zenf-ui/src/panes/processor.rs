use adw::prelude::*;
use zenf_core::cpuinfo::{self, CpuInfo, FEATURE_GROUPS, FeatureGroup};

use super::Pane;
use crate::constructors::list_box::{self as lb, InfoRow};

/// The Processor Info content pane: identity, topology, caches, frequencies and the
/// instruction set flags. The data is static, so it is read once at startup.
pub struct Processor {
    scrolled_window: gtk::ScrolledWindow,
}

impl Processor {
    pub fn new() -> Self {
        let info = cpuinfo::read();

        if info.model_name.is_empty() && info.flags.is_empty() {
            let status = adw::StatusPage::builder()
                .icon_name("zenf-info-symbolic")
                .title("No processor information")
                .description("/proc/cpuinfo could not be read.")
                .build();
            return Self {
                scrolled_window: gtk::ScrolledWindow::builder()
                    .vexpand(true)
                    .child(&status)
                    .build(),
            };
        }

        let page = adw::PreferencesPage::new();
        page.add(&lb::info_group("Processor", &identity_rows(&info)));
        page.add(&lb::info_group("Topology", &topology_rows(&info)));
        let frequency = frequency_rows(&info);
        if !frequency.is_empty() {
            page.add(&lb::info_group("Frequency", &frequency));
        }
        if !info.caches.is_empty() {
            page.add(&lb::info_group("Caches", &cache_rows(&info)));
        }
        for features in FEATURE_GROUPS {
            page.add(&feature_group(&info, features));
        }
        let other = info.other_flags();
        if !other.is_empty() {
            page.add(&other_flags_group(&other));
        }

        let scrolled_window = gtk::ScrolledWindow::builder()
            .vexpand(true)
            .child(&page)
            .build();
        Self { scrolled_window }
    }
}

fn identity_rows(info: &CpuInfo) -> Vec<InfoRow> {
    let number = |value: Option<u32>| value.map_or_else(|| "Unknown".to_owned(), |v| v.to_string());
    let mut rows = vec![
        InfoRow::new("Vendor").value(info.vendor_name()),
        InfoRow::new("Name").value(info.model_name.as_str()),
    ];
    if let Some(architecture) = info.architecture() {
        rows.push(InfoRow::new("Microarchitecture").value(architecture.microarchitecture));
        rows.push(InfoRow::new("Codename").value(architecture.codename));
    }
    rows.push(InfoRow::new("Family").value(number(info.family)));
    rows.push(InfoRow::new("Model").value(number(info.model)));
    rows.push(InfoRow::new("Stepping").value(number(info.stepping)));
    if let Some(microcode) = &info.microcode {
        rows.push(InfoRow::new("Microcode").value(microcode.as_str()));
    }
    if let Some(sizes) = &info.address_sizes {
        rows.push(InfoRow::new("Address sizes").value(sizes.as_str()));
    }
    rows
}

fn topology_rows(info: &CpuInfo) -> Vec<InfoRow> {
    let mut rows = vec![
        InfoRow::new("Sockets").value(info.sockets.to_string()),
        InfoRow::new("Physical cores").value(info.physical_cores.to_string()),
        InfoRow::new("Logical processors").value(info.logical_cpus.to_string()),
    ];
    if let Some(threads) = info.threads_per_core() {
        rows.push(InfoRow::new("Threads per core").value(threads.to_string()));
    }
    rows
}

/// The capacity on the first line and the associativity and line size on the second
fn cache_rows(info: &CpuInfo) -> Vec<InfoRow> {
    info.caches
        .iter()
        .map(|cache| {
            let value = match cache.geometry() {
                Some(geometry) => format!("{}\n{geometry}", cache.capacity()),
                None => cache.capacity(),
            };
            InfoRow::new(cache.title()).value(value)
        })
        .collect()
}

fn frequency_rows(info: &CpuInfo) -> Vec<InfoRow> {
    let mut rows = Vec::new();
    if let Some(mhz) = info.max_mhz {
        rows.push(InfoRow::new("Maximum frequency").value(cpuinfo::format_mhz(mhz)));
    }
    if let Some(mhz) = info.min_mhz {
        rows.push(InfoRow::new("Minimum frequency").value(cpuinfo::format_mhz(mhz)));
    }
    if let Some(boost) = info.boost {
        rows.push(InfoRow::new("Boost").value(if boost { "Enabled" } else { "Disabled" }));
    }
    if let Some(driver) = &info.scaling_driver {
        rows.push(InfoRow::new("Scaling driver").value(driver.as_str()));
    }
    if let Some(governor) = &info.scaling_governor {
        rows.push(InfoRow::new("Governor").value(governor.as_str()));
    }
    rows
}

/// A group of feature chips: supported ones are tinted with the accent colour and the
/// ones this CPU lacks are dimmed. Features that belong to another vendor are left out.
fn feature_group(info: &CpuInfo, features: &FeatureGroup) -> adw::PreferencesGroup {
    let flow = chip_box();
    let mut supported = 0;
    let mut shown = 0;
    for feature in features.features {
        let present = info.has(feature.flag);
        if !present && !feature.applies_to(&info.vendor_id) {
            continue;
        }
        shown += 1;
        if present {
            supported += 1;
        }
        let tooltip = if present {
            feature.description.to_owned()
        } else {
            format!("{} (not reported by the kernel)", feature.description)
        };
        flow.append(&chip(feature.flag, present, Some(&tooltip)));
    }
    let group = adw::PreferencesGroup::builder()
        .title(features.title)
        .description(format!("{supported} of {shown} supported"))
        .build();
    group.add(&card(&flow));
    group
}

fn other_flags_group(flags: &[&str]) -> adw::PreferencesGroup {
    let flow = chip_box();
    for flag in flags {
        flow.append(&chip(flag, true, None));
    }
    let group = adw::PreferencesGroup::builder()
        .title("Other flags")
        .description(format!("{} reported by the kernel", flags.len()))
        .build();
    group.add(&card(&flow));
    group
}

fn chip_box() -> gtk::FlowBox {
    gtk::FlowBox::builder()
        .selection_mode(gtk::SelectionMode::None)
        .homogeneous(false)
        .row_spacing(6)
        .column_spacing(6)
        .min_children_per_line(1)
        .max_children_per_line(40)
        .build()
}

fn chip(flag: &str, present: bool, tooltip: Option<&str>) -> gtk::Label {
    let label = gtk::Label::builder()
        .label(flag)
        .css_classes([
            "feature-chip",
            if present {
                "feature-present"
            } else {
                "feature-missing"
            },
        ])
        .build();
    label.set_tooltip_text(tooltip);
    label
}

/// Wraps the chips in a rounded box with the shared row background
fn card(flow: &gtk::FlowBox) -> gtk::Box {
    let card = gtk::Box::builder()
        .css_classes(["card", "feature-card"])
        .build();
    card.append(flow);
    card
}

impl Pane for Processor {
    fn title(&self) -> &'static str {
        "Processor Info"
    }

    fn widget(&self) -> &gtk::Widget {
        self.scrolled_window.upcast_ref()
    }

    fn bottom_bar(&self) -> bool {
        false
    }
}
