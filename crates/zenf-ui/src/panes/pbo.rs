use std::cell::{Cell, RefCell};
use std::rc::Rc;

use adw::prelude::*;
use gtk::glib;
use zenf_core::pbo::{self, Pbo, Reading, Setting};

use super::{Pane, before_value};
use crate::config::{Config, settings_key};
use crate::tuning::{self, Hub};

/// The Precision Boost Overdrive pane, built when first shown
pub struct PrecisionBoost {
    root: adw::ToolbarView,
}

impl PrecisionBoost {
    pub fn new(config: &Config, hub: Rc<Hub>) -> Self {
        let root = adw::ToolbarView::new();
        let built = Cell::new(false);
        let settings = config.settings.clone();
        root.connect_map(move |root| {
            if !built.replace(true) {
                let view = View::new(root, Rc::clone(&hub));
                match hub.latest() {
                    Some(reading) => view.show(&reading),
                    None => {
                        view.show_prompt(None);
                        if settings.boolean(settings_key::CURVE_READ_ON_OPEN) {
                            view.run(Vec::new());
                        }
                    }
                }
            }
        });
        Self { root }
    }
}

/// The controls of one reading
struct Form {
    limits: Vec<(Setting, adw::SpinRow)>,
    thermal: adw::SpinRow,
    scalar: gtk::Scale,
    scalar_auto: adw::SwitchRow,
    now: Pbo,
    boot: Pbo,
}

impl Form {
    /// The settings whose control differs from the value in effect
    fn changes(&self) -> Vec<(Setting, u32)> {
        let value = |row: &adw::SpinRow| row.value().round() as u32;
        let thermal = value(&self.thermal);
        let scalar = if self.scalar_auto.is_active() {
            0
        } else {
            self.scalar.value().round() as u32
        };
        self.limits
            .iter()
            .map(|(setting, spin)| (*setting, value(spin)))
            .chain([(Setting::Thermal, thermal), (Setting::Scalar, scalar)])
            .filter(|&(setting, value)| setting.of(&self.now) != value)
            .collect()
    }
}

struct View {
    root: glib::WeakRef<adw::ToolbarView>,
    page: glib::WeakRef<adw::Bin>,
    buttons: [glib::WeakRef<gtk::Button>; 3],
    busy: Cell<bool>,
    form: RefCell<Option<Rc<Form>>>,
    hub: Rc<Hub>,
}

impl View {
    fn new(root: &adw::ToolbarView, hub: Rc<Hub>) -> Rc<Self> {
        let page = adw::Bin::new();
        root.set_content(Some(&page));
        let button = |label: &str, tooltip: &str| {
            gtk::Button::builder()
                .label(label)
                .tooltip_text(tooltip)
                .build()
        };
        let reset = button(
            "Reset",
            "Apply the values from before the first change since boot",
        );
        let refresh = button("Refresh", "Read the values in effect again");
        let apply = button("Apply", "Write the changes, until the next reboot");
        apply.add_css_class("destructive-action");
        apply.set_sensitive(false);
        let bar = gtk::Box::builder()
            .spacing(6)
            .margin_top(12)
            .margin_bottom(12)
            .margin_end(12)
            .halign(gtk::Align::End)
            .build();
        for button in [&reset, &refresh, &apply] {
            bar.append(button);
        }
        root.add_bottom_bar(&bar);

        let view = Rc::new(Self {
            root: root.downgrade(),
            page: page.downgrade(),
            buttons: [reset.downgrade(), refresh.downgrade(), apply.downgrade()],
            busy: Cell::new(false),
            form: RefCell::default(),
            hub,
        });
        let this = Rc::clone(&view);
        reset.connect_clicked(move |_| {
            let Some(reading) = this.hub.latest() else {
                return;
            };
            let changes: Vec<_> = Setting::ALL
                .into_iter()
                .filter(|setting| setting.of(&reading.boot) != setting.of(&reading.now))
                .map(|setting| (setting, setting.of(&reading.boot)))
                .collect();
            if changes.is_empty() {
                // Nothing to write: only drop what was edited
                this.show(&reading);
            } else {
                this.run(changes);
            }
        });
        let this = Rc::clone(&view);
        refresh.connect_clicked(move |_| this.run(Vec::new()));
        let this = Rc::clone(&view);
        apply.connect_clicked(move |_| {
            let changes = this.form.borrow().as_ref().map(|form| form.changes());
            if let Some(changes) = changes.filter(|changes| !changes.is_empty()) {
                this.run(changes);
            }
        });
        // A reading made by the other pane
        let weak = Rc::downgrade(&view);
        view.hub.subscribe(move |reading| {
            if let Some(view) = weak.upgrade() {
                let same = view
                    .form
                    .borrow()
                    .as_ref()
                    .is_some_and(|form| form.now == reading.now && form.boot == reading.boot);
                if !same {
                    view.show(reading);
                }
            }
        });
        view
    }

    fn set_content(&self, widget: &impl IsA<gtk::Widget>, with_bar: bool) {
        if let Some(page) = self.page.upgrade() {
            page.set_child(Some(widget));
        }
        if let Some(root) = self.root.upgrade() {
            root.set_reveal_bottom_bars(with_bar);
        }
    }

    fn update_buttons(&self) {
        let busy = self.busy.get();
        let changed = self
            .form
            .borrow()
            .as_ref()
            .is_some_and(|form| !form.changes().is_empty());
        for (index, button) in self.buttons.iter().enumerate() {
            if let Some(button) = button.upgrade() {
                // The last button is Apply
                button.set_sensitive(!busy && (index < 2 || changed));
            }
        }
        if let Some(page) = self.page.upgrade() {
            page.set_sensitive(!busy);
        }
    }

    fn show_prompt(self: &Rc<Self>, error: Option<&str>) {
        let button = gtk::Button::builder()
            .label("Read values")
            .halign(gtk::Align::Center)
            .css_classes(["pill", "suggested-action"])
            .build();
        let view = Rc::clone(self);
        button.connect_clicked(move |_| view.run(Vec::new()));
        let description = error.map_or_else(
            || "Reading the PBO values needs administrator rights".to_owned(),
            |error| glib::markup_escape_text(error).to_string(),
        );
        let status = adw::StatusPage::builder()
            .icon_name("zenf-pbo-symbolic")
            .title("Precision Boost Overdrive")
            .description(description)
            .child(&button)
            .vexpand(true)
            .build();
        self.set_content(&status, false);
    }

    /// Ask for the password, then read, or write these changes first
    fn run(self: &Rc<Self>, changes: Vec<(Setting, u32)>) {
        if self.busy.replace(true) {
            return;
        }
        self.update_buttons();
        let view = Rc::clone(self);
        glib::spawn_future_local(async move {
            let arguments: Vec<String> = if changes.is_empty() {
                vec!["read".to_owned()]
            } else {
                ["pbo", "write"]
                    .map(str::to_owned)
                    .into_iter()
                    .chain(
                        changes
                            .iter()
                            .map(|&(setting, value)| pbo::format_change(setting, value)),
                    )
                    .collect()
            };
            match tuning::run(&arguments).await {
                Ok(Some(reading)) => {
                    // Drop the controls, so that they are rebuilt even if nothing differs
                    view.form.replace(None);
                    view.hub.publish(reading);
                }
                Ok(None) => {}
                Err(error) if !changes.is_empty() => view.show_write_error(&error),
                Err(error) => {
                    view.form.replace(None);
                    view.show_prompt(Some(&error));
                }
            }
            view.busy.set(false);
            view.update_buttons();
        });
    }

    fn show_write_error(&self, error: &str) {
        let Some(root) = self.root.upgrade() else {
            return;
        };
        let body = format!("{error}\n\nRefresh to see what is in effect.");
        let dialog = adw::AlertDialog::new(Some("Could not apply the settings"), Some(&body));
        dialog.add_response("close", "Close");
        dialog.present(Some(&root));
    }

    fn show(self: &Rc<Self>, reading: &Reading) {
        let (now, boot) = (reading.now, reading.boot);

        let limits_group = adw::PreferencesGroup::builder()
            .title("Limits")
            .description("Applied until the next reboot")
            .build();
        let limits: Vec<(Setting, adw::SpinRow)> = [
            (
                Setting::Ppt,
                "PPT <span alpha='55%'>W</span>",
                "Package power tracking",
                "Package Power Tracking: the most power the CPU package may draw, in watts. It \
                 includes the cores and the SOC.",
            ),
            (
                Setting::Tdc,
                "TDC <span alpha='55%'>A</span>",
                "Thermal design current",
                "Thermal Design Current: the most current the voltage regulators may deliver \
                 continuously, in amps.",
            ),
            (
                Setting::Edc,
                "EDC <span alpha='55%'>A</span>",
                "Electrical design current",
                "Electrical Design Current: the most current the voltage regulators may deliver in \
                 short bursts, in amps.",
            ),
        ]
        .into_iter()
        .map(|(setting, title, name, description)| {
            let row = spin_row(setting, setting.of(&now), title, name);
            row.set_tooltip_text(Some(description));
            before_value(&row, &boot_label(&setting.of(&boot).to_string()));
            limits_group.add(&row);
            (setting, row)
        })
        .collect();

        let boost = adw::ActionRow::builder()
            .title("CPU boost clock")
            .subtitle("The highest clock the firmware allows")
            .tooltip_text(
                "Read only on Zen 3. To raise it, set the boost clock override (+0 to +200 MHz) \
                 in the BIOS.",
            )
            .build();
        boost.add_suffix(&gtk::Label::new(Some(&format!("{} MHz", now.boost_mhz))));

        let scalar_auto = adw::SwitchRow::builder()
            .title("Automatic PBO scalar")
            .tooltip_text("Leave the scalar to the firmware. Turn off to choose a value.")
            .active(now.scalar == 0)
            .build();
        before_value(&scalar_auto, &gtk::Label::new(Some("Auto")));
        let scalar = gtk::Scale::with_range(gtk::Orientation::Horizontal, 1.0, 10.0, 1.0);
        scalar.set_value(f64::from(now.scalar.max(1)));
        scalar.set_round_digits(0);
        scalar.set_draw_value(true);
        scalar.set_value_pos(gtk::PositionType::Left);
        scalar.set_format_value_func(|_, value| format!("×{value:.0}"));
        scalar.set_width_request(220);
        // Activatable only so that it highlights on hover, like the spin rows
        let scalar_row = adw::ActionRow::builder()
            .title("PBO scalar")
            .activatable(true)
            .tooltip_text(
                "How readily the CPU holds its highest boost voltage. A higher scalar sustains \
                 boost for longer, with more heat and wear.",
            )
            .build();
        scalar_row.add_suffix(&boot_label(&format!("×{}", boot.scalar)));
        scalar_row.add_suffix(&scalar);
        scalar_auto
            .bind_property("active", &scalar_row, "sensitive")
            .invert_boolean()
            .sync_create()
            .build();

        let thermal = spin_row(
            Setting::Thermal,
            now.thermal,
            "Platform thermal limit <span alpha='55%'>°C</span>",
            "Temperature where the CPU throttles",
        );
        thermal.set_tooltip_text(Some(
            "The temperature at which the CPU slows down to protect itself. Lower it to run \
             cooler, at some cost in speed.",
        ));
        before_value(&thermal, &boot_label(&boot.thermal.to_string()));
        let boost_group = adw::PreferencesGroup::builder()
            .title("Other Settings")
            .build();
        boost_group.add(&boost);
        boost_group.add(&scalar_auto);
        boost_group.add(&scalar_row);
        boost_group.add(&thermal);

        // Apply follows every control
        let weak = Rc::downgrade(self);
        let update: Rc<dyn Fn()> = Rc::new(move || {
            if let Some(view) = weak.upgrade() {
                view.update_buttons();
            }
        });
        for spin in limits.iter().map(|(_, spin)| spin).chain([&thermal]) {
            let update = Rc::clone(&update);
            spin.connect_value_notify(move |_| update());
        }
        let switched = Rc::clone(&update);
        scalar_auto.connect_active_notify(move |_| switched());
        scalar.connect_value_changed(move |_| update());

        let page = adw::PreferencesPage::new();
        page.add(&limits_group);
        page.add(&boost_group);
        self.form.replace(Some(Rc::new(Form {
            limits,
            thermal,
            scalar,
            scalar_auto,
            now,
            boot,
        })));
        self.set_content(&page, true);
        self.update_buttons();
    }
}

/// A spin row for a setting. A value in effect outside the usual range is still shown as it is.
fn spin_row(setting: Setting, value: u32, title: &str, subtitle: &str) -> adw::SpinRow {
    let (low, high) = setting.range();
    let row = adw::SpinRow::with_range(f64::from(low.min(value)), f64::from(high.max(value)), 1.0);
    row.set_title(title);
    row.set_subtitle(subtitle);
    row.set_value(f64::from(value));
    row
}

/// The value from the BIOS, greyed out to the left of the control
fn boot_label(text: &str) -> gtk::Label {
    gtk::Label::builder()
        .label(text)
        .tooltip_text("BIOS setting: the value before the first change since boot")
        .margin_end(12)
        .css_classes(["numeric", "boot-value"])
        .build()
}

impl Pane for PrecisionBoost {
    fn title(&self) -> &'static str {
        "Precision Boost Overdrive"
    }

    fn widget(&self) -> &gtk::Widget {
        self.root.upcast_ref()
    }

    fn bottom_bar(&self) -> bool {
        false
    }
}
