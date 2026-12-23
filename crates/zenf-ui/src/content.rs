use adw::prelude::*;
use gtk::gio;

use crate::panes::Pane;

/// The content pane is a shell that swaps panes in and out of the content area of
/// the navigation split view.
///
/// It consists of a top bar, a content area and a bottom bar. The bottom toolbar will
/// control the state of the data collection for the linked panes, and is hidden for
/// the others.
pub struct Content {
    pub page: adw::NavigationPage,
    toolbar: adw::ToolbarView,
}

impl Content {
    pub fn new(on_reset: impl Fn() + 'static) -> Self {
        let toolbar = adw::ToolbarView::builder()
            .top_bar_style(adw::ToolbarStyle::Flat)
            .build();

        let header = adw::HeaderBar::builder()
            .decoration_layout("menu:close")
            .build();

        let menu = gio::Menu::new();
        let appearance = gio::Menu::new();
        appearance.append(Some("Follow System"), Some("win.color-scheme::system"));
        appearance.append(Some("Light"), Some("win.color-scheme::light"));
        appearance.append(Some("Dark"), Some("win.color-scheme::dark"));
        menu.append_section(Some("Appearance"), &appearance);
        let session = gio::Menu::new();
        session.append(Some("Quit"), Some("app.quit"));
        menu.append_section(None, &session);
        let menu_button = gtk::MenuButton::builder()
            .icon_name("zenf-menu-symbolic")
            .menu_model(&menu)
            .build();
        header.pack_start(&menu_button);
        toolbar.add_top_bar(&header);

        let reset_button = gtk::Button::builder()
            .label("Reset")
            .tooltip_text("Restart the minimum, maximum and mean values")
            .build();
        reset_button.connect_clicked(move |_| on_reset());
        let start_button = gtk::Button::builder()
            .label("Start")
            .halign(gtk::Align::Center)
            .css_classes(["suggested-action"])
            .build();
        let bottom_bar = gtk::Box::builder()
            .spacing(6)
            .margin_top(12)
            .margin_bottom(12)
            .margin_end(12)
            .halign(gtk::Align::End)
            .build();
        bottom_bar.append(&reset_button);
        bottom_bar.append(&start_button);
        toolbar.add_bottom_bar(&bottom_bar);
        toolbar.set_reveal_bottom_bars(true);

        let page = adw::NavigationPage::builder()
            .visible(true)
            .child(&toolbar)
            .build();

        Self { page, toolbar }
    }

    /// Set the pane shown in the content area, along with its title and bottom bar visibility
    pub fn show(&self, pane: &dyn Pane) {
        self.page.set_title(pane.title());
        self.toolbar.set_content(Some(pane.widget()));
        self.toolbar.set_reveal_bottom_bars(pane.bottom_bar());
    }
}
