//! Reusable lists of rows: a title on the left, then an optional description, a dimmed value
//! and any extra widgets, such as link buttons, on the right.
//!
//! The About and Processor Info panes both build their lists here, so every list looks the
//! same. The list is a libadwaita `boxed-list`, so the background, separators, corners and
//! shadow come from libadwaita and match the GNOME Settings app in both styles. The text is styled
//! like a `property` row there: the title (left) is dimmed and small, the value (right) is plain.
//! Both come from libadwaita classes (`dim-label`, `caption`), so there is no CSS of ours.
use adw::prelude::*;
use gtk::gdk;

/// One row of an info list
#[derive(Default)]
pub struct InfoRow {
    title: String,
    description: Option<String>,
    tooltip: Option<String>,
    value: Option<String>,
    extras: Vec<gtk::Widget>,
}

impl InfoRow {
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            ..Self::default()
        }
    }

    /// Dimmed text right after the title, for example "(DKMS)"
    pub fn description(mut self, description: impl Into<String>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// A tooltip on the title
    pub fn tooltip(mut self, tooltip: impl Into<String>) -> Self {
        self.tooltip = Some(tooltip.into());
        self
    }

    /// A dimmed value on the right. A line break in the text starts a second line.
    pub fn value(mut self, value: impl Into<String>) -> Self {
        self.value = Some(value.into());
        self
    }

    /// A widget at the right end of the row, after the value
    pub fn extra(mut self, widget: &impl IsA<gtk::Widget>) -> Self {
        self.extras.push(widget.upcast_ref::<gtk::Widget>().clone());
        self
    }

    fn build(&self) -> gtk::ListBoxRow {
        let row = gtk::ListBoxRow::builder()
            .activatable(false)
            .hexpand(true)
            .vexpand(false)
            .build();
        // The height of a libadwaita row, so these rows match the headers and the settings rows
        row.set_size_request(0, 50);

        let row_box = gtk::Box::builder()
            .halign(gtk::Align::Fill)
            .valign(gtk::Align::Center)
            .hexpand(true)
            .margin_start(12)
            .margin_end(12)
            .build();

        // Dimmed and small, like the title of a `property` row in GNOME Settings
        let title = gtk::Label::builder()
            .label(self.title.as_str())
            .vexpand(false)
            .margin_end(7)
            .css_classes(["dim-label", "caption"])
            .build();
        title.set_tooltip_text(self.tooltip.as_deref());
        let title_box = gtk::Box::builder()
            .halign(gtk::Align::Fill)
            .hexpand(true)
            .vexpand(false)
            .margin_end(7)
            .build();
        title_box.append(&title);
        if let Some(description) = &self.description {
            title.set_margin_end(2);
            title_box.append(
                &gtk::Label::builder()
                    .label(description.as_str())
                    .vexpand(false)
                    .css_classes(["dim-label", "caption"])
                    .build(),
            );
        }
        row_box.append(&title_box);

        if let Some(value) = &self.value {
            row_box.append(&value_label(value));
        }
        for extra in &self.extras {
            row_box.append(extra);
        }
        row.set_child(Some(&row_box));
        row
    }
}

/// The value on the right of a row, selectable for copying. It never wraps; a line break in the text starts a
/// second line, right aligned.
fn value_label(text: &str) -> gtk::Label {
    gtk::Label::builder()
        .label(text)
        .selectable(true)
        .justify(gtk::Justification::Right)
        .xalign(1.0)
        .valign(gtk::Align::Center)
        .build()
}

/// A list of rows in a rounded, shadowed box
pub fn info_list(rows: &[InfoRow]) -> gtk::ListBox {
    let list = gtk::ListBox::builder()
        .selection_mode(gtk::SelectionMode::None)
        .css_classes(["boxed-list"])
        .build();
    for row in rows {
        list.append(&row.build());
    }
    list
}

/// An info list in a preferences group with a title
pub fn info_group(title: &str, rows: &[InfoRow]) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::builder().title(title).build();
    group.add(&info_list(rows));
    group
}

/// Rows inside an expander
pub fn info_expander(title: &str, rows: &[InfoRow]) -> adw::ExpanderRow {
    let expander = adw::ExpanderRow::builder().title(title).build();
    expander.set_css_classes(&["expander"]);
    for row in rows {
        expander.add_row(&row.build());
    }
    expander
}

/// Returns a `gtk::Box` with a `gtk::LinkButton` as its child
pub fn link_button(label: &str, uri: &str, rmargin: i32, css: &[&str]) -> gtk::Box {
    let button_box = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    button_box.set_halign(gtk::Align::Center);
    button_box.set_vexpand(false);
    button_box.set_size_request(0, 32);
    button_box.set_margin_end(rmargin);

    let button = gtk::LinkButton::builder().label(label).uri(uri).build();
    button.set_size_request(0, 32);
    if !css.is_empty() {
        button.set_css_classes(css);
    }
    button_box.append(&button);
    button_box
}

/// Returns a `gtk::Box` with a button that copies a value to the clipboard
pub fn clipboard_button(
    label: &str,
    value: &str,
    tooltip_text: &str,
    icon_name: &str,
    tmargin: i32,
    css: &[&str],
) -> gtk::Box {
    let button_box = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    button_box.set_halign(gtk::Align::End);
    button_box.set_vexpand(false);
    button_box.set_size_request(0, 32);
    button_box.set_margin_top(tmargin);

    let button = gtk::Button::new();
    button.set_tooltip_text(Some(tooltip_text));
    button.set_child(Some(
        &adw::ButtonContent::builder()
            .label(label)
            .icon_name(icon_name)
            .build(),
    ));
    button.set_size_request(0, 32);
    if !css.is_empty() {
        button.set_css_classes(css);
    }

    let value = value.to_owned();
    button.connect_clicked(move |_| {
        if let Some(display) = gdk::Display::default() {
            display.clipboard().set_text(&value);
        }
    });

    button_box.append(&button);
    button_box
}
