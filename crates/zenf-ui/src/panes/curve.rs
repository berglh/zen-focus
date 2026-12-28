use std::cell::{Cell, RefCell};
use std::cmp::Reverse;
use std::ffi::OsStr;
use std::path::PathBuf;
use std::rc::{Rc, Weak};

use adw::prelude::*;
use gtk::{gio, glib};
use zenf_core::cores::{self, Core, Tier};
use zenf_core::curve::{self, MAX_OFFSET};

use super::Pane;
use crate::config::{Config, settings_key};

/// The firmware ranking of a core and how good that makes it
#[derive(Clone, Copy)]
struct Ranking {
    core: u32,
    tier: Tier,
    rank: Option<u32>,
}

/// By its full path, so that nothing else on `PATH` can stand in for it
const PKEXEC: &str = "/usr/bin/pkexec";
/// The exit code of `pkexec` when the password dialog is closed
const DISMISSED: i32 = 126;

/// The order of the core rows
#[derive(Clone, Copy, PartialEq, Eq)]
enum Order {
    /// By core number
    Name,
    /// Best ranked first
    Rank,
}

impl Order {
    fn next(self) -> Self {
        match self {
            Order::Name => Order::Rank,
            Order::Rank => Order::Name,
        }
    }
}

/// The core numbers `0..count` in the order of the rows. Cores with the same rank, or none,
/// keep their number order.
fn ordered(count: u32, rankings: &[Ranking], order: Order) -> Vec<u32> {
    let mut cores: Vec<u32> = (0..count).collect();
    if order == Order::Rank {
        cores.sort_by_key(|&core| {
            let ranking = rankings.iter().find(|ranking| ranking.core == core);
            Reverse(ranking.and_then(|ranking| ranking.rank))
        });
    }
    cores
}

/// The Curve Optimizer content pane, a tool. Its content is only built when it is first shown,
/// and nothing privileged runs without a click or the setting to read on opening.
pub struct CurveOptimizer {
    root: adw::ToolbarView,
}

impl CurveOptimizer {
    /// `cores` give the ranking shown beside each offset
    pub fn new(config: &Config, cores: &[Core]) -> Self {
        let ranks: Vec<Option<u32>> = cores.iter().map(|core| core.rank).collect();
        let rankings: Rc<[Ranking]> = cores
            .iter()
            .zip(cores::tiers(&ranks))
            .map(|(core, tier)| Ranking {
                core: core.id,
                tier,
                rank: core.rank,
            })
            .collect();

        let root = adw::ToolbarView::new();
        let built = Cell::new(false);
        let settings = config.settings.clone();
        root.connect_map(move |root| {
            if !built.replace(true) {
                let view = View::new(root, Rc::clone(&rankings));
                view.show_prompt(None);
                if settings.boolean(settings_key::CURVE_READ_ON_OPEN) {
                    view.read();
                }
            }
        });
        Self { root }
    }
}

/// An offset as text, with a sign for positive values too
fn signed(offset: i32) -> String {
    match offset {
        ..0 => format!("−{}", offset.unsigned_abs()),
        0 => "0".to_owned(),
        _ => format!("+{offset}"),
    }
}

/// A value and its sign, as edited for one core or for all of them
struct OffsetControl {
    spin: gtk::SpinButton,
    sign: gtk::Button,
    negative: Cell<bool>,
}

impl OffsetControl {
    fn new(magnitude: u32, negative: bool) -> Self {
        let spin = gtk::SpinButton::with_range(0.0, f64::from(MAX_OFFSET), 1.0);
        spin.set_value(f64::from(magnitude));
        spin.set_valign(gtk::Align::Center);
        let sign = gtk::Button::builder()
            .width_request(96)
            .valign(gtk::Align::Center)
            .tooltip_text("Switch between negative and positive")
            .build();
        let control = Self {
            spin,
            sign,
            negative: Cell::new(negative),
        };
        control.set_negative(negative);
        control
    }

    fn set_negative(&self, negative: bool) {
        self.negative.set(negative);
        self.sign
            .set_label(if negative { "Negative" } else { "Positive" });
    }

    fn set(&self, magnitude: i32, negative: bool) {
        self.spin.set_value(f64::from(magnitude));
        self.set_negative(negative);
    }

    fn offset(&self) -> i32 {
        let magnitude = self.spin.value_as_int();
        if self.negative.get() {
            -magnitude
        } else {
            magnitude
        }
    }
}

/// One core: the offset in effect, and the one being edited
struct CoreRow {
    core: u32,
    /// The offset in effect, as last read
    current: i32,
    row: adw::PreferencesRow,
    control: OffsetControl,
    /// What Apply would change
    change: gtk::Label,
    warning: gtk::Label,
}

impl CoreRow {
    /// The star and name of a core, what would change in the middle, then the controls
    fn new(core: u32, current: i32, ranking: Option<&Ranking>, names: &gtk::SizeGroup) -> Self {
        let title = format!("Core {core}");
        let name = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(3)
            .valign(gtk::Align::Center)
            .build();
        name.append(&gtk::Label::builder().label(&title).xalign(0.0).build());
        if let Some(rank) = ranking.and_then(|ranking| ranking.rank) {
            let subtitle = gtk::Label::builder()
                .label(format!("Rank {rank}"))
                .xalign(0.0)
                .css_classes(["caption", "dim-label"])
                .build();
            name.append(&subtitle);
            name.set_tooltip_text(Some(
                "Preferred-core ranking from the firmware, higher boosts higher",
            ));
        }
        names.add_widget(&name);

        let change = gtk::Label::new(None);
        let warning = gtk::Label::builder()
            .label("Adds voltage, probably not what you want")
            .wrap(true)
            .justify(gtk::Justification::Center)
            .css_classes(["caption", "warning"])
            .build();
        let middle = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(3)
            .hexpand(true)
            .valign(gtk::Align::Center)
            .build();
        middle.append(&change);
        middle.append(&warning);

        // A zero starts out negative, so that typing a value does not add voltage
        let control = OffsetControl::new(current.unsigned_abs(), current <= 0);

        let content = gtk::Box::builder()
            .spacing(12)
            .margin_top(8)
            .margin_bottom(8)
            .margin_start(12)
            .margin_end(12)
            .build();
        content.append(&star(ranking.map(|ranking| ranking.tier)));
        content.append(&name);
        content.append(&middle);
        content.append(&control.spin);
        content.append(&control.sign);
        let row = adw::PreferencesRow::builder()
            .title(title)
            .activatable(false)
            .child(&content)
            .build();
        Self {
            core,
            current,
            row,
            control,
            change,
            warning,
        }
    }

    fn refresh(&self) {
        let offset = self.control.offset();
        let text = if offset == self.current {
            String::new()
        } else {
            format!("{} → {}", signed(self.current), signed(offset))
        };
        self.change.set_label(&text);
        self.change.set_css_classes(if offset > 0 {
            &["numeric", "warning"]
        } else {
            &["numeric", "accent"]
        });
        self.warning.set_visible(offset > 0);
    }
}

/// The offsets of one read, being edited. Nothing is written until Apply.
struct Editor {
    all: OffsetControl,
    rows: Vec<CoreRow>,
    group: adw::PreferencesGroup,
    apply: glib::WeakRef<gtk::Button>,
}

impl Editor {
    /// The cores whose offset differs from the one in effect
    fn changes(&self) -> Vec<(usize, i32)> {
        self.rows
            .iter()
            .filter(|row| row.control.offset() != row.current)
            .map(|row| (row.core as usize, row.control.offset()))
            .collect()
    }

    fn update(&self) {
        for row in &self.rows {
            row.refresh();
        }
        if let Some(apply) = self.apply.upgrade() {
            apply.set_sensitive(!self.changes().is_empty());
        }
    }

    /// Give every core the value and sign of the All cores row
    fn fill(&self) {
        let magnitude = self.all.spin.value_as_int();
        let negative = self.all.negative.get();
        for row in &self.rows {
            row.control.set(magnitude, negative);
        }
        self.update();
    }

    /// Make every core negative, or positive when all are negative already, keeping the values
    fn flip_signs(&self) {
        let all_negative = self.rows.iter().all(|row| row.control.negative.get());
        for row in &self.rows {
            row.control.set_negative(!all_negative);
        }
        self.update();
    }

    /// Set every offset to positive 0, which turns the Curve Optimizer off once applied
    fn reset(&self) {
        // First, because a change of its value fills the rows
        self.all.set(0, true);
        for row in &self.rows {
            row.control.set(0, false);
        }
        self.update();
    }

    /// Add the rows in this order
    fn populate(&self, order: Order, rankings: &[Ranking]) {
        let count = u32::try_from(self.rows.len()).unwrap_or(0);
        for core in ordered(count, rankings, order) {
            if let Some(row) = self.rows.iter().find(|row| row.core == core) {
                self.group.add(&row.row);
            }
        }
    }

    /// Reorder the rows, keeping what was edited
    fn sort(&self, order: Order, rankings: &[Ranking]) {
        for row in &self.rows {
            self.group.remove(&row.row);
        }
        self.populate(order, rankings);
    }

    /// The handlers hold the editor weakly, as it holds their widgets
    fn connect(editor: &Rc<Self>) {
        let weak: Weak<Self> = Rc::downgrade(editor);
        editor.all.spin.connect_value_changed(move |_| {
            if let Some(editor) = weak.upgrade() {
                editor.fill();
            }
        });
        let weak = Rc::downgrade(editor);
        editor.all.sign.connect_clicked(move |_| {
            if let Some(editor) = weak.upgrade() {
                editor.all.set_negative(!editor.all.negative.get());
                // With no value there is nothing to give the cores
                if editor.all.spin.value_as_int() > 0 {
                    editor.fill();
                }
            }
        });
        for (index, row) in editor.rows.iter().enumerate() {
            let weak = Rc::downgrade(editor);
            row.control.spin.connect_value_changed(move |_| {
                if let Some(editor) = weak.upgrade() {
                    editor.update();
                }
            });
            let weak = Rc::downgrade(editor);
            row.control.sign.connect_clicked(move |_| {
                if let Some(editor) = weak.upgrade() {
                    if let Some(row) = editor.rows.get(index) {
                        row.control.set_negative(!row.control.negative.get());
                    }
                    editor.update();
                }
            });
        }
    }
}

/// What the pane shows: the prompt to read, then the offsets with the action bar below them
struct View {
    root: glib::WeakRef<adw::ToolbarView>,
    page: glib::WeakRef<adw::Bin>,
    reset: glib::WeakRef<gtk::Button>,
    refresh: glib::WeakRef<gtk::Button>,
    apply: glib::WeakRef<gtk::Button>,
    busy: Cell<bool>,
    order: Cell<Order>,
    /// `None` until the offsets have been read
    editor: RefCell<Option<Rc<Editor>>>,
    rankings: Rc<[Ranking]>,
}

impl View {
    fn new(root: &adw::ToolbarView, rankings: Rc<[Ranking]>) -> Rc<Self> {
        let page = adw::Bin::new();
        root.set_content(Some(&page));

        // The same bar as the panes with statistics have
        let sort = gtk::Button::builder()
            .label("Sort")
            .tooltip_text("Switch between core number and best rank first")
            .build();
        let reset = gtk::Button::builder()
            .label("Reset")
            .tooltip_text("Set every offset to positive 0 (off), then Apply")
            .build();
        let refresh = gtk::Button::builder()
            .label("Refresh")
            .tooltip_text("Read the offsets again, discarding changes not applied")
            .build();
        let apply = gtk::Button::builder()
            .label("Apply")
            .tooltip_text("Write the changed offsets, until the next reboot")
            .css_classes(["destructive-action"])
            .sensitive(false)
            .build();
        let bar = gtk::Box::builder()
            .spacing(6)
            .margin_top(12)
            .margin_bottom(12)
            .margin_end(12)
            .halign(gtk::Align::End)
            .build();
        bar.append(&sort);
        bar.append(&reset);
        bar.append(&refresh);
        bar.append(&apply);
        root.add_bottom_bar(&bar);

        let view = Rc::new(Self {
            root: root.downgrade(),
            page: page.downgrade(),
            reset: reset.downgrade(),
            refresh: refresh.downgrade(),
            apply: apply.downgrade(),
            busy: Cell::new(false),
            order: Cell::new(Order::Name),
            editor: RefCell::default(),
            rankings,
        });
        let sorter = Rc::clone(&view);
        sort.connect_clicked(move |_| {
            sorter.order.set(sorter.order.get().next());
            if let Some(editor) = sorter.editor.borrow().as_ref() {
                editor.sort(sorter.order.get(), &sorter.rankings);
            }
        });
        let resetter = Rc::clone(&view);
        reset.connect_clicked(move |_| {
            if let Some(editor) = resetter.editor.borrow().as_ref() {
                editor.reset();
            }
        });
        let reader = Rc::clone(&view);
        refresh.connect_clicked(move |_| reader.run(None));
        let writer = Rc::clone(&view);
        apply.connect_clicked(move |_| {
            let changes = writer
                .editor
                .borrow()
                .as_ref()
                .map(|editor| editor.changes());
            if let Some(changes) = changes.filter(|changes| !changes.is_empty()) {
                writer.run(Some(changes));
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

    /// Nothing can be edited or started while `zenf` runs
    fn set_busy(&self, busy: bool) {
        self.busy.set(busy);
        if let Some(page) = self.page.upgrade() {
            page.set_sensitive(!busy);
        }
        for button in [&self.reset, &self.refresh] {
            if let Some(button) = button.upgrade() {
                button.set_sensitive(!busy);
            }
        }
        if let Some(apply) = self.apply.upgrade() {
            let changed = self
                .editor
                .borrow()
                .as_ref()
                .is_some_and(|editor| !editor.changes().is_empty());
            apply.set_sensitive(!busy && changed);
        }
    }

    /// The page before the first read, with the reason when a read failed
    fn show_prompt(self: &Rc<Self>, error: Option<&str>) {
        let button = gtk::Button::builder()
            .label("Read offsets")
            .halign(gtk::Align::Center)
            .css_classes(["pill", "suggested-action"])
            .build();
        let view = Rc::clone(self);
        button.connect_clicked(move |_| view.run(None));
        let description = error.map_or_else(
            || "Reading the per-core offsets needs administrator rights".to_owned(),
            |error| glib::markup_escape_text(error).to_string(),
        );
        let status = adw::StatusPage::builder()
            .icon_name("zenf-curve-symbolic")
            .title("Curve Optimizer")
            .description(description)
            .child(&button)
            .vexpand(true)
            .build();
        self.set_content(&status, false);
    }

    fn read(self: &Rc<Self>) {
        self.run(None);
    }

    /// Ask for the password, then read the offsets, or write these changes first. The app is
    /// not blocked meanwhile.
    fn run(self: &Rc<Self>, changes: Option<Vec<(usize, i32)>>) {
        if self.busy.get() {
            return;
        }
        self.set_busy(true);
        let view = Rc::clone(self);
        glib::spawn_future_local(async move {
            let mut arguments = vec!["curve".to_owned()];
            match &changes {
                None => arguments.push("read".to_owned()),
                Some(changes) => {
                    arguments.push("write".to_owned());
                    arguments.extend(
                        changes
                            .iter()
                            .map(|&(core, offset)| curve::format_change(core, offset)),
                    );
                }
            }
            match run_zenf(&arguments).await {
                Ok(Some(offsets)) => view.show_offsets(&offsets),
                // The password dialog was closed: keep the page and what was edited
                Ok(None) => {}
                Err(error) if changes.is_some() => view.show_write_error(&error),
                Err(error) => {
                    view.editor.replace(None);
                    view.show_prompt(Some(&error));
                }
            }
            view.set_busy(false);
        });
    }

    fn show_write_error(&self, error: &str) {
        let Some(root) = self.root.upgrade() else {
            return;
        };
        let body =
            format!("{error}\n\nSome cores may have changed. Refresh to see what is in effect.");
        let dialog = adw::AlertDialog::new(Some("Could not apply the offsets"), Some(&body));
        dialog.add_response("close", "Close");
        dialog.present(Some(&root));
    }

    /// The All cores row, then a row for each core
    fn show_offsets(&self, offsets: &[i32]) {
        // All cores starts at the shared negative offset, if there is one
        let first = offsets.first().copied().unwrap_or(0);
        let shared = if first < 0 && offsets.iter().all(|&offset| offset == first) {
            first.unsigned_abs()
        } else {
            0
        };
        let all = OffsetControl::new(shared, true);
        let all_row = adw::ActionRow::builder()
            .title("All cores")
            .subtitle("Quickly update all core values, click Refresh to revert")
            .build();
        all_row.add_suffix(&all.spin);
        all_row.add_suffix(&all.sign);
        let summary = adw::PreferencesGroup::new();
        summary.add(&all_row);

        let sign = gtk::Button::builder()
            .label("Sign")
            .tooltip_text("Make every core negative, or positive, keeping the values")
            .valign(gtk::Align::Center)
            .build();
        let group = adw::PreferencesGroup::builder()
            .title("Offsets")
            .description("Applying overrides the BIOS settings until the next reboot")
            .header_suffix(&sign)
            .build();
        // The names share a width, so the changes of all rows are centred on the same line
        let names = gtk::SizeGroup::new(gtk::SizeGroupMode::Horizontal);
        // An offset's position is its core number
        let rows = (0..)
            .zip(offsets)
            .map(|(core, &offset)| {
                let ranking = self.rankings.iter().find(|ranking| ranking.core == core);
                CoreRow::new(core, offset, ranking, &names)
            })
            .collect();
        let editor = Rc::new(Editor {
            all,
            rows,
            group: group.clone(),
            apply: self.apply.clone(),
        });
        editor.populate(self.order.get(), &self.rankings);
        Editor::connect(&editor);
        let weak = Rc::downgrade(&editor);
        sign.connect_clicked(move |_| {
            if let Some(editor) = weak.upgrade() {
                editor.flip_signs();
            }
        });
        editor.update();

        let page = adw::PreferencesPage::new();
        page.add(&summary);
        page.add(&group);
        self.editor.replace(Some(editor));
        self.set_content(&page, true);
    }
}

/// The star of a best or next best core. Other cores keep its space, so the names line up.
fn star(tier: Option<Tier>) -> gtk::Image {
    let star = gtk::Image::builder().width_request(16).build();
    let icon = match tier {
        Some(Tier::Best) => Some(("zenf-rank-best-symbolic", "rank-best")),
        Some(Tier::Good) => Some(("zenf-rank-good-symbolic", "rank-good")),
        Some(Tier::Other) | None => None,
    };
    if let Some((name, class)) = icon {
        star.set_icon_name(Some(name));
        star.add_css_class(class);
    }
    star
}

/// The `zenf` command line tool beside this program. In a development build it is in a folder
/// the user can write to: packaging has to install it root-owned (see the plan).
fn helper() -> std::io::Result<PathBuf> {
    Ok(std::env::current_exe()?.with_file_name("zenf"))
}

/// Run `zenf` as root with these arguments, which asks for the password, and return the
/// offsets it prints. `None` when the password dialog was closed.
async fn run_zenf(arguments: &[String]) -> Result<Option<Vec<i32>>, String> {
    let helper = helper().map_err(|error| error.to_string())?;
    let mut command: Vec<&OsStr> = vec![OsStr::new(PKEXEC), helper.as_os_str()];
    command.extend(arguments.iter().map(OsStr::new));
    let process = gio::Subprocess::newv(
        &command,
        gio::SubprocessFlags::STDOUT_PIPE | gio::SubprocessFlags::STDERR_PIPE,
    )
    .map_err(|error| error.to_string())?;
    let (output, errors) = process
        .communicate_utf8_future(None)
        .await
        .map_err(|error| error.to_string())?;
    if process.is_successful() {
        return output
            .and_then(|output| curve::parse(&output))
            .map(Some)
            .ok_or_else(|| "The answer could not be understood".to_owned());
    }
    if process.has_exited() && process.exit_status() == DISMISSED {
        return Ok(None);
    }
    Err(errors
        .map(|errors| errors.trim().to_owned())
        .filter(|errors| !errors.is_empty())
        .unwrap_or_else(|| "zenf failed without saying why".to_owned()))
}

impl Pane for CurveOptimizer {
    fn title(&self) -> &'static str {
        "Curve Optimizer"
    }

    fn widget(&self) -> &gtk::Widget {
        self.root.upcast_ref()
    }

    fn bottom_bar(&self) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn orders_by_number_or_by_best_rank() {
        let rankings: Vec<Ranking> = [Some(211), Some(236), None, Some(236)]
            .into_iter()
            .zip(0..)
            .map(|(rank, core)| Ranking {
                core,
                tier: Tier::Other,
                rank,
            })
            .collect();
        assert_eq!(ordered(4, &rankings, Order::Name), [0, 1, 2, 3]);
        // The two equal ranks keep their number order, and no rank comes last
        assert_eq!(ordered(4, &rankings, Order::Rank), [1, 3, 0, 2]);
    }
}
