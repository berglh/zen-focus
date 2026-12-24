//! The Appearance sub-page of Settings: choose the colour scheme from a list of options.
//!
//! Built like the Alert Sound page of GNOME Settings (panels/sound/cc-alert-chooser-page.blp): an
//! `AdwNavigationPage` with a header bar and a group of `AdwActionRow`s, each with a radio
//! `GtkCheckButton` as its prefix, all in one group. The Settings row that opens it shows the
//! current choice and an arrow, like `CcListRow`.
use adw::prelude::*;
use gtk::glib;

use crate::config::{Config, window_key};

/// The stored value and the name shown for each colour scheme
const CHOICES: [(&str, &str); 3] = [
    ("system", "Follow System"),
    ("light", "Light"),
    ("dark", "Dark"),
];

/// The name shown for a stored colour scheme value
pub fn label(value: &str) -> &'static str {
    CHOICES
        .iter()
        .find(|(stored, _)| *stored == value)
        .map_or(CHOICES[0].1, |(_, name)| *name)
}

/// A new page to push onto the navigation view. Choosing a value stores it at once; the window
/// applies the colour scheme when the setting changes.
pub fn page(config: &Config) -> adw::NavigationPage {
    let current = config.window.string(window_key::COLOR_SCHEME);
    let group = adw::PreferencesGroup::new();
    let mut first: Option<gtk::CheckButton> = None;
    for (value, name) in CHOICES {
        let button = gtk::CheckButton::builder()
            .valign(gtk::Align::Center)
            .build();
        match first.clone() {
            Some(group) => button.set_group(Some(&group)),
            None => first = Some(button.clone()),
        }
        button.set_active(current.as_str() == value);
        button.connect_toggled(glib::clone!(
            #[strong(rename_to = settings)]
            config.window,
            move |button| {
                if button.is_active() {
                    let _ = settings.set_string(window_key::COLOR_SCHEME, value);
                }
            }
        ));
        let row = adw::ActionRow::builder()
            .title(name)
            .activatable_widget(&button)
            .build();
        row.add_prefix(&button);
        group.add(&row);
    }

    let preferences_page = adw::PreferencesPage::new();
    preferences_page.add(&group);
    let toolbar = adw::ToolbarView::builder()
        .top_bar_style(adw::ToolbarStyle::Flat)
        .content(&preferences_page)
        .build();
    toolbar.add_top_bar(
        &adw::HeaderBar::builder()
            .decoration_layout("menu:close")
            .build(),
    );
    adw::NavigationPage::builder()
        .title("Appearance")
        .child(&toolbar)
        .build()
}
