use std::rc::Rc;

use adw::prelude::*;
use gtk::glib;

use crate::content::Content;
use crate::panes::Pane;

/// A sidebar button and the pane it shows
pub struct ListItem {
    title: &'static str,
    icon: &'static str,
    pane: Rc<dyn Pane>,
}

impl ListItem {
    pub fn new(title: &'static str, icon: &'static str, pane: Rc<dyn Pane>) -> Self {
        Self { title, icon, pane }
    }
}

/// The sidebar pane for Zen Focus
pub struct Sidebar {
    pub page: adw::NavigationPage,
}

impl Sidebar {
    pub fn new(
        split_view: &adw::NavigationSplitView,
        content: &Rc<Content>,
        top_items: Vec<ListItem>,
        bottom_items: Vec<ListItem>,
    ) -> Self {
        // Header title box
        let header_logo = gtk::Image::from_icon_name("zen-focus-symbolic");
        let header_title_box = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        header_title_box.append(
            &gtk::Label::builder()
                .label("zen")
                .css_classes(["sidebar-title-start"])
                .build(),
        );
        header_title_box.append(
            &gtk::Label::builder()
                .label("focus")
                .css_classes(["sidebar-title-end"])
                .build(),
        );
        let header_box = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        header_box.append(&header_logo);
        header_box.append(&header_title_box);

        // Shows the content when the sidebar is collapsed
        let show_button = gtk::ToggleButton::builder()
            .icon_name("zenf-next-symbolic")
            .active(false)
            .visible(false)
            .margin_top(0)
            .margin_bottom(0)
            .build();
        show_button
            .bind_property("active", split_view, "show-content")
            .bidirectional()
            .build();
        split_view.connect_collapsed_notify(glib::clone!(
            #[weak]
            show_button,
            move |split_view| show_button.set_visible(split_view.is_collapsed())
        ));

        let header = adw::HeaderBar::builder()
            .title_widget(&header_box)
            .show_back_button(true)
            .can_focus(false)
            .decoration_layout("menu:close")
            .build();
        header.pack_end(&show_button);

        let list = gtk::ListBox::builder()
            .vexpand(false)
            .margin_top(12)
            .margin_start(6)
            .margin_end(6)
            .selection_mode(gtk::SelectionMode::Single)
            .build();
        list.connect_row_activated(glib::clone!(
            #[weak]
            split_view,
            move |_, _| split_view.set_show_content(true)
        ));

        add_rows(&list, top_items, content);

        let separator = gtk::Separator::builder()
            .orientation(gtk::Orientation::Horizontal)
            .margin_start(2)
            .margin_end(2)
            .build();
        list.append(&separator);
        // The list wraps the separator in a row, which must not be selectable
        if let Some(row) = separator.parent().and_downcast::<gtk::ListBoxRow>() {
            row.set_selectable(false);
            row.set_activatable(false);
        }

        add_rows(&list, bottom_items, content);

        let toolbar = adw::ToolbarView::new();
        toolbar.add_top_bar(&header);
        toolbar.set_content(Some(&list));

        let page = adw::NavigationPage::builder()
            .title("Zen Focus")
            .vexpand(true)
            .child(&toolbar)
            .build();
        page.set_size_request(220, -1);

        Self { page }
    }
}

fn add_rows(list: &gtk::ListBox, items: Vec<ListItem>, content: &Rc<Content>) {
    for item in items {
        let row = adw::ActionRow::builder()
            .activatable(true)
            .title(item.title)
            .margin_bottom(0)
            .margin_top(0)
            .css_classes(["action-row-rounded"])
            .build();
        row.add_prefix(&gtk::Image::from_icon_name(item.icon));
        row.set_focus_on_click(true);
        row.set_can_focus(true);

        let pane = item.pane;
        row.connect_activated(glib::clone!(
            #[strong]
            content,
            move |_| content.show(pane.as_ref())
        ));
        list.append(&row);
    }
}
