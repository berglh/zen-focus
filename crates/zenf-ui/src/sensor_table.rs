use adw::prelude::*;
use gtk::{gio, glib};
use zenf_core::monitor::SensorInfo;
use zenf_core::stats::Stats;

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

impl SensorRow {
    fn new(label: &str) -> Self {
        glib::Object::builder().property("label", label).build()
    }

    fn set_text(&self, property: &str, text: &str) {
        if self.property::<String>(property) != text {
            self.set_property_from_value(property, &text.to_value());
        }
    }
}

/// A table of sensors with Current, Min, Mean and Max columns
pub struct SensorTable {
    widget: gtk::ScrolledWindow,
    rows: Vec<SensorRow>,
    units: Vec<&'static str>,
}

impl SensorTable {
    pub fn new(sensors: &[SensorInfo]) -> Self {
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
        view.append_column(&text_column("Sensor", "label", false));
        view.append_column(&text_column("Current", "current", true));
        view.append_column(&text_column("Min", "minimum", true));
        view.append_column(&text_column("Mean", "mean", true));
        view.append_column(&text_column("Max", "maximum", true));

        // The table is as tall as its rows, the pane around it does the scrolling
        let widget = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .vscrollbar_policy(gtk::PolicyType::Never)
            .propagate_natural_height(true)
            .child(&view)
            .build();

        Self {
            widget,
            rows,
            units: sensors.iter().map(|sensor| sensor.unit).collect(),
        }
    }

    pub fn widget(&self) -> &gtk::ScrolledWindow {
        &self.widget
    }

    /// Show new statistics, one entry per sensor in the order the table was built with
    pub fn update(&self, stats: &[Option<Stats>]) {
        for ((row, unit), stats) in self.rows.iter().zip(&self.units).zip(stats) {
            let text = |value: Option<f64>| {
                value.map_or_else(|| "—".to_owned(), |value| format!("{value:.1} {unit}"))
            };
            row.set_text("current", &text(stats.map(|stats| stats.current)));
            row.set_text("minimum", &text(stats.map(|stats| stats.min)));
            row.set_text("mean", &text(stats.map(|stats| stats.mean)));
            row.set_text("maximum", &text(stats.map(|stats| stats.max)));
        }
    }
}

/// A column showing one text property of the row, which follows the row's changes
fn text_column(title: &str, property: &'static str, numeric: bool) -> gtk::ColumnViewColumn {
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

        item.set_child(Some(&label));
    });

    gtk::ColumnViewColumn::builder()
        .title(title)
        .factory(&factory)
        .expand(true)
        .resizable(true)
        .build()
}
