use std::cell::{Cell, RefCell};
use std::cmp::Reverse;
use std::ffi::OsStr;
use std::path::PathBuf;
use std::rc::Rc;

use adw::prelude::*;
use gtk::{gio, glib};
use zenf_core::cores::{self, Core, Tier};
use zenf_core::curve::{self, Mode};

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

/// What the pane shows: the prompt to read, then the offsets with the action bar below them
struct View {
    root: glib::WeakRef<adw::ToolbarView>,
    page: glib::WeakRef<adw::Bin>,
    refresh: glib::WeakRef<gtk::Button>,
    reading: Cell<bool>,
    order: Cell<Order>,
    /// The last offsets read, one per core number. Empty before the first read.
    offsets: RefCell<Vec<i32>>,
    rankings: Rc<[Ranking]>,
}

impl View {
    fn new(root: &adw::ToolbarView, rankings: Rc<[Ranking]>) -> Rc<Self> {
        let page = adw::Bin::new();
        root.set_content(Some(&page));

        // The same bar as the panes with statistics have
        let sort = gtk::Button::with_label("Sort");
        sort.set_tooltip_text(Some("Switch between core number and best rank first"));
        let refresh = gtk::Button::builder()
            .label("Refresh")
            .tooltip_text("Read the offsets again")
            .css_classes(["suggested-action"])
            .build();
        let bar = gtk::Box::builder()
            .spacing(6)
            .margin_top(12)
            .margin_bottom(12)
            .margin_end(12)
            .halign(gtk::Align::End)
            .build();
        bar.append(&sort);
        bar.append(&refresh);
        root.add_bottom_bar(&bar);

        let view = Rc::new(Self {
            root: root.downgrade(),
            page: page.downgrade(),
            refresh: refresh.downgrade(),
            reading: Cell::new(false),
            order: Cell::new(Order::Name),
            offsets: RefCell::default(),
            rankings,
        });
        let sorter = Rc::clone(&view);
        sort.connect_clicked(move |_| {
            sorter.order.set(sorter.order.get().next());
            sorter.show_offsets();
        });
        let reader = Rc::clone(&view);
        refresh.connect_clicked(move |_| reader.read());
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

    /// The page before the first read, with the reason when a read failed
    fn show_prompt(self: &Rc<Self>, error: Option<&str>) {
        let button = gtk::Button::builder()
            .label("Read offsets")
            .halign(gtk::Align::Center)
            .css_classes(["pill", "suggested-action"])
            .build();
        let view = Rc::clone(self);
        button.connect_clicked(move |button| {
            button.set_sensitive(false);
            view.read();
        });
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

    /// Ask for the password and read the offsets, without blocking the app
    fn read(self: &Rc<Self>) {
        if self.reading.replace(true) {
            return;
        }
        if let Some(refresh) = self.refresh.upgrade() {
            refresh.set_sensitive(false);
        }
        let view = Rc::clone(self);
        glib::spawn_future_local(async move {
            match read_offsets().await {
                Ok(Some(offsets)) => {
                    view.offsets.replace(offsets);
                    view.show_offsets();
                }
                // The password dialog was closed: keep what is on the page
                Ok(None) => {
                    if view.offsets.borrow().is_empty() {
                        view.show_prompt(None);
                    }
                }
                Err(error) => {
                    view.offsets.borrow_mut().clear();
                    view.show_prompt(Some(&error));
                }
            }
            if let Some(refresh) = view.refresh.upgrade() {
                refresh.set_sensitive(true);
            }
            view.reading.set(false);
        });
    }

    /// A row for each core. Controls replace the boxes once offsets can be changed.
    fn show_offsets(&self) {
        let offsets = self.offsets.borrow();
        let mode = adw::ActionRow::builder()
            .title("Mode")
            .subtitle("Inferred from the values, the BIOS setting cannot be read")
            .build();
        mode.add_suffix(&gtk::Label::new(Some(match curve::mode(&offsets) {
            Mode::Unset => "Auto or off",
            Mode::AllCores => "All cores",
            Mode::PerCore => "Per core",
        })));
        let summary = adw::PreferencesGroup::new();
        summary.add(&mode);

        let cores = adw::PreferencesGroup::builder()
            .title("Offsets")
            .description("The values in effect now. Changing them is not built yet.")
            .build();
        // The names share a width, so the values of all rows are centred on the same line
        let names = gtk::SizeGroup::new(gtk::SizeGroupMode::Horizontal);
        let count = u32::try_from(offsets.len()).unwrap_or(0);
        for core in ordered(count, &self.rankings, self.order.get()) {
            let ranking = self.rankings.iter().find(|ranking| ranking.core == core);
            // An offset's position is its core number
            if let Some(&offset) = offsets.get(core as usize) {
                cores.add(&core_row(core, ranking, offset, &names));
            }
        }

        let page = adw::PreferencesPage::new();
        page.add(&summary);
        page.add(&cores);
        self.set_content(&page, true);
    }
}

/// The star and name of a core, then its offset centred in the rest of the row. The values are
/// plain boxes, not greyed out controls, so that they stay easy to read.
fn core_row(
    core: u32,
    ranking: Option<&Ranking>,
    offset: i32,
    names: &gtk::SizeGroup,
) -> adw::PreferencesRow {
    let direction = match offset {
        ..0 => "Negative",
        0 => "None",
        _ => "Positive",
    };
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

    let values = gtk::Box::builder()
        .spacing(6)
        .hexpand(true)
        .halign(gtk::Align::Center)
        .build();
    values.append(&value_box(&offset.abs().to_string(), 4));
    values.append(&value_box(direction, 8));

    let content = gtk::Box::builder()
        .spacing(12)
        .margin_top(8)
        .margin_bottom(8)
        .margin_start(12)
        .margin_end(12)
        .build();
    content.append(&star(ranking.map(|ranking| ranking.tier)));
    content.append(&name);
    content.append(&values);
    adw::PreferencesRow::builder()
        .title(title)
        .activatable(false)
        .child(&content)
        .build()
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

/// A value in an outlined box, like those of the Power pane, on the colour of the page
fn value_box(text: &str, width: i32) -> gtk::Label {
    gtk::Label::builder()
        .label(text)
        .width_chars(width)
        .valign(gtk::Align::Center)
        .css_classes(["numeric", "value-box", "on-page"])
        .build()
}

/// The `zenf` command line tool beside this program. In a development build it is in a folder
/// the user can write to: packaging has to install it root-owned (see the plan).
fn helper() -> std::io::Result<PathBuf> {
    Ok(std::env::current_exe()?.with_file_name("zenf"))
}

/// Run `zenf curve read` as root. `None` when the password dialog was closed.
async fn read_offsets() -> Result<Option<Vec<i32>>, String> {
    let helper = helper().map_err(|error| error.to_string())?;
    let process = gio::Subprocess::newv(
        &[
            OsStr::new(PKEXEC),
            helper.as_os_str(),
            OsStr::new("curve"),
            OsStr::new("read"),
        ],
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
        .unwrap_or_else(|| "Reading the offsets failed".to_owned()))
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
