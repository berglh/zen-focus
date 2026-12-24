use std::cell::RefCell;

use adw::prelude::*;
use gtk::{gio, glib};
use zenf_core::monitor::SensorInfo;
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
        #[property(get, set)]
        current: RefCell<String>,
        #[property(get, set)]
        minimum: RefCell<String>,
        #[property(get, set)]
        mean: RefCell<String>,
        #[property(get, set)]
        maximum: RefCell<String>,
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

/// A table of sensors with Current, Min, Mean and Max columns
pub struct SensorTable {
    widget: gtk::ScrolledWindow,
    rows: Vec<SensorRow>,
    units: Vec<&'static str>,
    /// The thermal limit of each sensor, from its chip or the CPU
    limits: Vec<Option<f64>>,
    /// The band last applied to each value cell, so a class changes only when a value
    /// crosses into another band
    bands: RefCell<Vec<[Band; 4]>>,
}

impl SensorTable {
    /// `fallback_limit` is the thermal limit for sensors whose chip reports none
    pub fn new(sensors: &[SensorInfo], fallback_limit: Option<f64>) -> Self {
        let rows: Vec<SensorRow> = sensors
            .iter()
            .map(|sensor| SensorRow::new(&sensor.label))
            .collect();
        let store = gio::ListStore::new::<SensorRow>();
        store.extend_from_slice(&rows);

        let view = gtk::ColumnView::builder()
            .model(&gtk::NoSelection::new(Some(store)))
            .css_classes(["sensor-table"])
            .build();
        view.append_column(&text_column("Sensor", "label", None));
        for (title, (text, classes)) in ["Current", "Min", "Mean", "Max"]
            .into_iter()
            .zip(VALUE_COLUMNS)
        {
            view.append_column(&text_column(title, text, Some(classes)));
        }

        // The table is as tall as its rows, the pane around it does the scrolling
        let widget = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .vscrollbar_policy(gtk::PolicyType::Never)
            .propagate_natural_height(true)
            .child(&view)
            .build();

        Self {
            widget,
            bands: RefCell::new(vec![[Band::Normal; 4]; rows.len()]),
            rows,
            units: sensors.iter().map(|sensor| sensor.unit).collect(),
            limits: sensors
                .iter()
                .map(|sensor| sensor.limit.or(fallback_limit))
                .collect(),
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
                    &value.map_or_else(|| "—".to_owned(), |value| format!("{value:.1} {unit}")),
                );
                let band = match (colouring, value) {
                    (Some(colouring), Some(value)) => {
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

/// A column showing one text property of the row, which follows the row's changes.
/// A value column also has the property that holds the CSS classes of its cell.
fn text_column(
    title: &str,
    property: &'static str,
    classes: Option<&'static str>,
) -> gtk::ColumnViewColumn {
    let numeric = classes.is_some();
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

        item.set_child(Some(&label));
    });

    gtk::ColumnViewColumn::builder()
        .title(title)
        .factory(&factory)
        .expand(true)
        .resizable(true)
        .build()
}
