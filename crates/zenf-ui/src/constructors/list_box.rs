//! Constructors for `gtk::ListBoxRow` objects and the widgets placed in them.
//!
//! Each row is a `gtk::Box` inside a `gtk::ListBoxRow`, and extra widgets are appended
//! to that box with [`add_to_row`]. This is a common pattern for the list rows in this
//! application.

use adw::prelude::*;
use gtk::gdk;

#[derive(Default)]
pub struct RowOpts<'a> {
    pub desc: Option<&'a str>,
    pub tooltip: Option<&'a str>,
    pub css: &'a [&'a str],
    pub desc_css: &'a [&'a str],
}

/// Returns the template `gtk::ListBoxRow` for Zen Focus.
///
/// The title label is placed in its own box, optionally followed by a description label.
pub fn row(title: &str, opts: RowOpts) -> gtk::ListBoxRow {
    let row = gtk::ListBoxRow::new();
    row.set_margin_top(0);
    row.set_margin_bottom(0);
    row.set_size_request(0, 51);
    row.set_hexpand(true);
    row.set_vexpand(false);
    if !opts.css.is_empty() {
        row.set_css_classes(opts.css);
    }

    let row_box = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    row_box.set_hexpand(true);
    row_box.set_halign(gtk::Align::Fill);
    row_box.set_valign(gtk::Align::Center);
    row_box.set_margin_start(12);
    row_box.set_margin_end(12);

    let label = gtk::Label::new(Some(title));
    label.set_margin_end(7);
    label.set_vexpand(false);

    let label_box = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    label_box.set_halign(gtk::Align::Fill);
    label_box.set_hexpand(true);
    label_box.set_margin_end(7);
    label_box.set_vexpand(false);
    label_box.append(&label);

    if let Some(tooltip) = opts.tooltip {
        label.set_tooltip_text(Some(tooltip));
    }
    if let Some(desc) = opts.desc {
        label.set_margin_end(2);
        let description = gtk::Label::new(Some(desc));
        description.set_vexpand(false);
        if !opts.desc_css.is_empty() {
            description.set_css_classes(opts.desc_css);
        }
        label_box.append(&description);
    }

    row_box.append(&label_box);
    row.set_child(Some(&row_box));
    row
}

/// Appends a widget to the primary box of a row created by [`row`]
pub fn add_to_row(row: &gtk::ListBoxRow, widget: &impl IsA<gtk::Widget>) {
    if let Some(row_box) = row.child().and_downcast::<gtk::Box>() {
        row_box.append(widget);
    }
}

/// Returns a `gtk::Box` with a `gtk::Label` as its child
pub fn text(text: &str, selectable: bool, css: &[&str]) -> gtk::Box {
    let text_box = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    let label = gtk::Label::new(Some(text));
    if selectable {
        label.set_selectable(true);
    }
    if !css.is_empty() {
        label.set_css_classes(css);
    }
    text_box.append(&label);
    text_box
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
