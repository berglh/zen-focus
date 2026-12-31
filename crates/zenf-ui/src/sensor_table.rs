use std::cell::RefCell;

use adw::prelude::*;
use gtk::{gio, glib};
use zenf_core::cores::Tier;
use zenf_core::hwmon::Kind;
use zenf_core::monitor::SensorInfo;
use zenf_core::smu::{CoreResidency, CoreState};
use zenf_core::stats::Stats;
use zenf_core::thermal::{self, Band};

mod imp {
    use std::cell::RefCell;

    use glib::Properties;
    use gtk::glib;
    use gtk::prelude::*;
    use gtk::subclass::prelude::*;

    /// One table row. The cells are bound to its properties, so changing a property
    /// updates the cell without rebuilding the model.
    #[derive(Properties, Default)]
    #[properties(wrapper_type = super::SensorRow)]
    pub struct SensorRow {
        #[property(get, set)]
        label: RefCell<String>,
        /// The firmware ranking of a core, as text
        #[property(get, set)]
        rank: RefCell<String>,
        /// The icon before the rank, such as the star of a best-ranked core
        #[property(get, set, nullable)]
        marker: RefCell<Option<String>>,
        #[property(get, set)]
        marker_classes: RefCell<Vec<String>>,
        /// The icon of the C-state the core was mostly in, with its classes and mouse-over
        #[property(get, set, nullable)]
        state_icon: RefCell<Option<String>>,
        #[property(get, set)]
        state_classes: RefCell<Vec<String>>,
        #[property(get, set, nullable)]
        state_tooltip: RefCell<Option<String>>,
        #[property(get, set)]
        current: RefCell<String>,
        #[property(get, set)]
        requested: RefCell<String>,
        #[property(get, set)]
        minimum: RefCell<String>,
        #[property(get, set)]
        mean: RefCell<String>,
        #[property(get, set)]
        maximum: RefCell<String>,
        /// The mean and maximum voltage, in the core power table
        #[property(get, set)]
        voltage_mean: RefCell<String>,
        #[property(get, set)]
        voltage_maximum: RefCell<String>,
        // The CSS classes of each value cell: "numeric", plus a colour class for its band
        #[property(get, set)]
        current_classes: RefCell<Vec<String>>,
        #[property(get, set)]
        minimum_classes: RefCell<Vec<String>>,
        #[property(get, set)]
        mean_classes: RefCell<Vec<String>>,
        #[property(get, set)]
        maximum_classes: RefCell<Vec<String>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for SensorRow {
        const NAME: &'static str = "ZenfSensorRow";
        type Type = super::SensorRow;
    }

    #[glib::derived_properties]
    impl ObjectImpl for SensorRow {}
}

glib::wrapper! {
    pub struct SensorRow(ObjectSubclass<imp::SensorRow>);
}

/// The value columns: the text property and the property holding the classes of its cell
const VALUE_COLUMNS: [(&str, &str); 4] = [
    ("current", "current-classes"),
    ("minimum", "minimum-classes"),
    ("mean", "mean-classes"),
    ("maximum", "maximum-classes"),
];

impl SensorRow {
    fn new(label: &str) -> Self {
        let row: Self = glib::Object::builder().property("label", label).build();
        for (_, classes) in VALUE_COLUMNS {
            row.set_classes(classes, Band::Normal);
        }
        row
    }

    fn set_ranking(&self, tier: Tier, rank: Option<u32>) {
        // A filled and an outlined star, so neither looks like a core state
        let (marker, class) = match tier {
            Tier::Best => (Some("zenf-rank-best-symbolic"), Some("rank-best")),
            Tier::Good => (Some("zenf-rank-good-symbolic"), Some("rank-good")),
            Tier::Other => (None, None),
        };
        self.set_rank(rank.map_or_else(String::new, |rank| rank.to_string()));
        self.set_marker(marker);
        self.set_marker_classes(class.map(str::to_owned).into_iter().collect::<Vec<_>>());
    }

    fn set_state(&self, residency: Option<CoreResidency>) {
        let (icon, class) = match residency.map(CoreResidency::dominant) {
            Some(CoreState::Active) => (Some("zenf-state-active-symbolic"), Some("state-active")),
            Some(CoreState::Idle) => (Some("zenf-state-idle-symbolic"), Some("state-idle")),
            Some(CoreState::Sleep) => (Some("zenf-state-sleep-symbolic"), Some("state-sleep")),
            None => (None, None),
        };
        // Only a change is set, so an icon is not reloaded on every refresh
        if self.state_icon().as_deref() != icon {
            self.set_state_icon(icon);
            self.set_state_classes(class.map(str::to_owned).into_iter().collect::<Vec<_>>());
        }
        let tooltip = residency.map(|r| {
            format!(
                "Active {:.0}%, idle {:.0}%, sleep {:.0}%",
                r.active, r.idle, r.sleep
            )
        });
        if self.state_tooltip() != tooltip {
            self.set_state_tooltip(tooltip);
        }
    }

    /// Set the classes of a value cell: "numeric" and the colour of the band, if it has one
    fn set_classes(&self, property: &str, band: Band) {
        let mut classes = vec!["numeric".to_owned()];
        classes.extend(band.css_class().map(str::to_owned));
        self.set_property_from_value(property, &classes.to_value());
    }

    fn set_text(&self, property: &str, text: &str) {
        if self.property::<String>(property) != text {
            self.set_property_from_value(property, &text.to_value());
        }
    }
}

/// How to colour the values by temperature
#[derive(Clone, Copy, Debug)]
pub struct Colouring {
    /// Values below this are cool
    pub cool_below: f64,
    /// A thermal limit that replaces the one of the sensors, when the user set one
    pub limit_override: Option<f64>,
}

/// A table of sensors with Current, Min, Mean and Max columns. A table can leave out the Min
/// column (the minimum is still kept) and add a Rank column.
pub struct SensorTable {
    widget: gtk::ScrolledWindow,
    rows: Vec<SensorRow>,
    units: Vec<&'static str>,
    decimals: Vec<usize>,
    /// Only temperatures are coloured by the thermal bands
    coloured: Vec<bool>,
    /// The thermal limit of each sensor, from its chip or the CPU
    limits: Vec<Option<f64>>,
    /// The band last applied to each value cell, so a class changes only when a value
    /// crosses into another band
    bands: RefCell<Vec<[Band; 4]>>,
}

impl SensorTable {
    /// `fallback_limit` is the thermal limit for sensors whose chip reports none
    pub fn new(sensors: &[SensorInfo], fallback_limit: Option<f64>) -> Self {
        Self::build(sensors, fallback_limit, true, None, false, false)
    }

    /// A table of cores without the Min column, with a Rank column: the firmware ranking
    /// and a star for the best cores. With `show_state` it also has a State column, filled by
    /// [`SensorTable::update_states`].
    pub fn with_ranks(
        sensors: &[SensorInfo],
        ranks: &[(Tier, Option<u32>)],
        show_state: bool,
    ) -> Self {
        Self::build(sensors, None, false, Some(ranks), show_state, false)
    }

    /// A ranked core table with an additional live requested-frequency column.
    pub fn with_ranks_and_requested(
        sensors: &[SensorInfo],
        ranks: &[(Tier, Option<u32>)],
        show_state: bool,
    ) -> Self {
        Self::build(sensors, None, false, Some(ranks), show_state, true)
    }

    fn build(
        sensors: &[SensorInfo],
        fallback_limit: Option<f64>,
        show_min: bool,
        ranks: Option<&[(Tier, Option<u32>)]>,
        show_state: bool,
        show_requested: bool,
    ) -> Self {
        let rows: Vec<SensorRow> = sensors
            .iter()
            .map(|sensor| SensorRow::new(&sensor.label))
            .collect();
        for (row, (tier, rank)) in rows.iter().zip(ranks.unwrap_or_default()) {
            row.set_ranking(*tier, *rank);
        }
        let view = table_view(&rows);
        // A table of cores has the rank first and names its first column "Core"
        if ranks.is_some() {
            view.append_column(&rank_column());
        }
        let title = if ranks.is_some() { "Core" } else { "Sensor" };
        let name = text_column(title, "label", None, false);
        // A core name is short, so the values get the width
        name.set_expand(ranks.is_none());
        view.append_column(&name);
        if show_state {
            // The CSS takes out the space between the core and its state
            view.add_css_class("core-states");
            view.append_column(&state_column());
        }
        let mut headers = Vec::new();
        if ranks.is_some() {
            headers.push(gtk::Align::End);
        }
        headers.push(gtk::Align::Start);
        if show_state {
            headers.push(gtk::Align::Center);
        }
        for (title, (text, classes)) in ["Current", "Min", "Mean", "Max"]
            .into_iter()
            .zip(VALUE_COLUMNS)
        {
            if show_requested && text == "minimum" {
                view.append_column(&text_column("Requested", "requested", None, true));
                headers.push(gtk::Align::End);
            }
            if show_min || text != "minimum" {
                view.append_column(&text_column(title, text, Some(classes), true));
                headers.push(gtk::Align::End);
            }
        }
        align_headers(&view, &headers);

        Self {
            widget: scrolled(&view),
            bands: RefCell::new(vec![[Band::Normal; 4]; rows.len()]),
            rows,
            units: sensors.iter().map(|sensor| sensor.unit).collect(),
            decimals: sensors.iter().map(|s| s.kind.decimals()).collect(),
            coloured: sensors
                .iter()
                .map(|s| s.kind == Kind::Temperature)
                .collect(),
            limits: sensors
                .iter()
                .map(|sensor| sensor.limit.or(fallback_limit))
                .collect(),
        }
    }

    /// A table of core power with the voltage beside it: the Current column shows both, then
    /// the mean and maximum power and the mean and maximum voltage. Fill it with
    /// [`SensorTable::update_core_power`].
    pub fn core_power(labels: &[String]) -> Self {
        let rows: Vec<SensorRow> = labels.iter().map(|label| SensorRow::new(label)).collect();
        let view = table_view(&rows);
        view.append_column(&text_column("Core", "label", None, false));
        for (title, property) in [
            ("Current", "current"),
            ("Mean", "mean"),
            ("Max", "maximum"),
            ("Mean V", "voltage-mean"),
            ("Max V", "voltage-maximum"),
        ] {
            view.append_column(&text_column(title, property, None, true));
        }
        let mut headers = vec![gtk::Align::End; 6];
        headers[0] = gtk::Align::Start;
        align_headers(&view, &headers);
        Self {
            widget: scrolled(&view),
            bands: RefCell::new(Vec::new()),
            rows,
            units: Vec::new(),
            decimals: Vec::new(),
            coloured: Vec::new(),
            limits: Vec::new(),
        }
    }

    /// Show the state of each core in a table made with a State column
    pub fn update_states(&self, states: &[Option<CoreResidency>]) {
        for (row, state) in self.rows.iter().zip(states) {
            row.set_state(*state);
        }
    }

    /// Show the latest requested frequency for each core.
    pub fn update_requested(&self, stats: &[Option<Stats>]) {
        for (row, stats) in self.rows.iter().zip(stats) {
            row.set_text(
                "requested",
                &stats.map_or_else(
                    || "—".to_owned(),
                    |stats| format!("{:.0} MHz", stats.current),
                ),
            );
        }
    }

    pub fn widget(&self) -> &gtk::ScrolledWindow {
        &self.widget
    }

    /// Show new statistics, one entry per sensor in the order the table was built with.
    /// With `colouring` set, each value is coloured by how close it is to the thermal limit.
    pub fn update(&self, stats: &[Option<Stats>], colouring: Option<Colouring>) {
        let mut bands = self.bands.borrow_mut();
        for (index, ((row, unit), stats)) in
            self.rows.iter().zip(&self.units).zip(stats).enumerate()
        {
            let values = [
                stats.map(|stats| stats.current),
                stats.map(|stats| stats.min),
                stats.map(|stats| stats.mean),
                stats.map(|stats| stats.max),
            ];
            let limit = colouring
                .and_then(|colouring| colouring.limit_override)
                .or(self.limits[index]);
            for (column, (value, (text, classes))) in
                values.into_iter().zip(VALUE_COLUMNS).enumerate()
            {
                row.set_text(
                    text,
                    &value.map_or_else(
                        || "—".to_owned(),
                        |value| format!("{value:.*} {unit}", self.decimals[index]),
                    ),
                );
                let band = match (colouring, value) {
                    (Some(colouring), Some(value)) if self.coloured[index] => {
                        thermal::band(value, limit, colouring.cool_below)
                    }
                    _ => Band::Normal,
                };
                if bands[index][column] != band {
                    bands[index][column] = band;
                    row.set_classes(classes, band);
                }
            }
        }
    }
}

impl SensorTable {
    /// Show new statistics in a table made by [`SensorTable::core_power`], one entry per core
    pub fn update_core_power(&self, power: &[Option<Stats>], voltage: &[Option<Stats>]) {
        let value = |stats: Option<&Option<Stats>>, pick: fn(&Stats) -> f64, decimals, unit| {
            stats.copied().flatten().map_or_else(
                || "—".to_owned(),
                |stats| format!("{:.decimals$} {unit}", pick(&stats)),
            )
        };
        for (index, row) in self.rows.iter().enumerate() {
            let (power, voltage) = (power.get(index), voltage.get(index));
            let current = format!(
                "{} / {}",
                value(
                    power,
                    |s| s.current,
                    Kind::Power.decimals(),
                    Kind::Power.unit()
                ),
                value(
                    voltage,
                    |s| s.current,
                    Kind::Voltage.decimals(),
                    Kind::Voltage.unit()
                ),
            );
            row.set_text("current", &current);
            row.set_text(
                "mean",
                &value(
                    power,
                    |s| s.mean,
                    Kind::Power.decimals(),
                    Kind::Power.unit(),
                ),
            );
            row.set_text(
                "maximum",
                &value(power, |s| s.max, Kind::Power.decimals(), Kind::Power.unit()),
            );
            row.set_text(
                "voltage-mean",
                &value(
                    voltage,
                    |s| s.mean,
                    Kind::Voltage.decimals(),
                    Kind::Voltage.unit(),
                ),
            );
            row.set_text(
                "voltage-maximum",
                &value(
                    voltage,
                    |s| s.max,
                    Kind::Voltage.decimals(),
                    Kind::Voltage.unit(),
                ),
            );
        }
    }
}

/// A column view of the rows, where one row at a time can be selected to follow it
fn table_view(rows: &[SensorRow]) -> gtk::ColumnView {
    let store = gio::ListStore::new::<SensorRow>();
    store.extend_from_slice(rows);
    // Automatic selection is turned off before the model is set, so no row starts selected
    let selection = gtk::SingleSelection::new(None::<gio::ListStore>);
    selection.set_autoselect(false);
    selection.set_can_unselect(true);
    selection.set_model(Some(&store));
    gtk::ColumnView::builder()
        .model(&selection)
        .css_classes(["sensor-table"])
        .build()
}

/// Put each column title over its values, one alignment per column. GTK has no property for
/// this, so it sets the alignment of the widget inside each title button. The header row is
/// the first child of the view.
fn align_headers(view: &gtk::ColumnView, alignments: &[gtk::Align]) {
    let mut title = view.first_child().and_then(|header| header.first_child());
    for &alignment in alignments {
        let Some(widget) = title else {
            return;
        };
        if let Some(content) = widget.first_child() {
            content.set_halign(alignment);
        }
        title = widget.next_sibling();
    }
}

/// The table is as tall as its rows, the pane around it does the scrolling
fn scrolled(view: &gtk::ColumnView) -> gtk::ScrolledWindow {
    gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .vscrollbar_policy(gtk::PolicyType::Never)
        .propagate_natural_height(true)
        .child(view)
        .build()
}

/// The State column: the icon of the C-state, coloured by the classes of the row
fn state_column() -> gtk::ColumnViewColumn {
    let factory = gtk::SignalListItemFactory::new();
    factory.connect_setup(|_, object| {
        let Some(item) = object.downcast_ref::<gtk::ListItem>() else {
            return;
        };
        let image = gtk::Image::new();
        let item_expression = gtk::PropertyExpression::new(
            gtk::ListItem::static_type(),
            None::<gtk::Expression>,
            "item",
        );
        for (property, target) in [
            ("state-icon", "icon-name"),
            ("state-classes", "css-classes"),
            ("state-tooltip", "tooltip-text"),
        ] {
            let _ = gtk::PropertyExpression::new(
                SensorRow::static_type(),
                Some(&item_expression),
                property,
            )
            .bind(&image, target, Some(item));
        }
        deselect_on_click(&image, item);
        item.set_child(Some(&image));
    });
    gtk::ColumnViewColumn::builder()
        .title("State")
        .factory(&factory)
        .resizable(true)
        .build()
}

/// The Rank column: the marker (a star, coloured by the classes of the row) and the firmware
/// ranking
fn rank_column() -> gtk::ColumnViewColumn {
    let factory = gtk::SignalListItemFactory::new();
    factory.connect_setup(|_, object| {
        let Some(item) = object.downcast_ref::<gtk::ListItem>() else {
            return;
        };
        let marker = gtk::Image::new();
        let rank = gtk::Label::builder()
            .xalign(1.0)
            .width_chars(3)
            .css_classes(["numeric"])
            .build();
        let item_expression = gtk::PropertyExpression::new(
            gtk::ListItem::static_type(),
            None::<gtk::Expression>,
            "item",
        );
        for (property, target, label) in [
            ("marker", "icon-name", marker.upcast_ref::<gtk::Widget>()),
            ("marker-classes", "css-classes", marker.upcast_ref()),
            ("rank", "label", rank.upcast_ref()),
        ] {
            let _ = gtk::PropertyExpression::new(
                SensorRow::static_type(),
                Some(&item_expression),
                property,
            )
            .bind(label, target, Some(item));
        }
        let content = gtk::Box::builder()
            .spacing(6)
            .halign(gtk::Align::End)
            .build();
        content.append(&marker);
        content.append(&rank);
        deselect_on_click(&content, item);
        item.set_child(Some(&content));
    });
    gtk::ColumnViewColumn::builder()
        .title("Rank")
        .factory(&factory)
        .resizable(true)
        .build()
}

/// Deselect a selected row when it is clicked again. GTK does that only with Ctrl held, so
/// the cell takes the click before the row sees it.
fn deselect_on_click(cell: &impl IsA<gtk::Widget>, item: &gtk::ListItem) {
    let click = gtk::GestureClick::new();
    click.connect_pressed(glib::clone!(
        #[weak]
        item,
        move |click, _, _, _| {
            if item.is_selected() {
                click.set_state(gtk::EventSequenceState::Claimed);
            }
        }
    ));
    click.connect_released(glib::clone!(
        #[weak]
        item,
        move |click, _, _, _| {
            let view = click
                .widget()
                .and_then(|cell| cell.ancestor(gtk::ColumnView::static_type()))
                .and_downcast::<gtk::ColumnView>();
            if let Some(selection) = view.and_then(|view| view.model())
                && item.is_selected()
            {
                selection.unselect_item(item.position());
            }
        }
    ));
    cell.add_controller(click);
}

/// A column showing one text property of the row, which follows the row's changes.
/// A value column also has the property that holds the CSS classes of its cell.
fn text_column(
    title: &str,
    property: &'static str,
    classes: Option<&'static str>,
    numeric: bool,
) -> gtk::ColumnViewColumn {
    let factory = gtk::SignalListItemFactory::new();
    factory.connect_setup(move |_, object| {
        let Some(item) = object.downcast_ref::<gtk::ListItem>() else {
            return;
        };

        let label = gtk::Label::builder()
            .xalign(if numeric { 1.0 } else { 0.0 })
            .build();
        if numeric {
            label.add_css_class("numeric");
        }

        let item_expression = gtk::PropertyExpression::new(
            gtk::ListItem::static_type(),
            None::<gtk::Expression>,
            "item",
        );
        let _ = gtk::PropertyExpression::new(
            SensorRow::static_type(),
            Some(&item_expression),
            property,
        )
        .bind(&label, "label", Some(item));
        if let Some(classes) = classes {
            let _ = gtk::PropertyExpression::new(
                SensorRow::static_type(),
                Some(&item_expression),
                classes,
            )
            .bind(&label, "css-classes", Some(item));
        }

        deselect_on_click(&label, item);
        item.set_child(Some(&label));
    });

    gtk::ColumnViewColumn::builder()
        .title(title)
        .factory(&factory)
        .expand(true)
        .resizable(true)
        .build()
}
