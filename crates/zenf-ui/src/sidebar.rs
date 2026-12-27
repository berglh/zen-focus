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
        sections: Vec<Vec<ListItem>>,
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

        // The same list as the GNOME Settings sidebar (shell/cc-panel-list.blp): a ListBox with
        // libadwaita's navigation-sidebar class, which draws the background, rows and selection
        let list = gtk::ListBox::builder()
            .css_classes(["navigation-sidebar"])
            .selection_mode(gtk::SelectionMode::Single)
            .build();
        // The separator between two sections is the header of the first row of the second
        let mut rows = 0;
        let separator_indices: Vec<i32> = sections
            .iter()
            .map(|section| {
                let first = rows;
                rows += i32::try_from(section.len()).unwrap_or(0);
                first
            })
            .skip(1)
            .collect();
        list.set_header_func(move |row, _| {
            if !separator_indices.contains(&row.index()) {
                row.set_header(None::<&gtk::Widget>);
            } else if row.header().is_none() {
                row.set_header(Some(&gtk::Separator::new(gtk::Orientation::Horizontal)));
            }
        });
        let mut panes = Vec::new();
        for item in sections.into_iter().flatten() {
            list.append(&row(item.title, item.icon));
            panes.push(item.pane);
        }
        list.connect_row_activated(glib::clone!(
            #[weak]
            split_view,
            #[strong]
            content,
            move |_, row| {
                let pane = usize::try_from(row.index())
                    .ok()
                    .and_then(|index| panes.get(index));
                if let Some(pane) = pane {
                    content.show(pane.as_ref());
                }
                split_view.set_show_content(true);
            }
        ));

        let scrolled_window = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .child(&list)
            .build();
        let toolbar = adw::ToolbarView::new();
        toolbar.add_top_bar(&header);
        toolbar.set_content(Some(&scrolled_window));

        let page = adw::NavigationPage::builder()
            .title("Zen Focus")
            .vexpand(true)
            .child(&toolbar)
            .build();
        page.set_size_request(220, -1);

        Self { page }
    }
}

/// A row like those of the GNOME Settings sidebar: the icon, then the name
fn row(title: &str, icon: &str) -> gtk::ListBoxRow {
    let grid = gtk::Grid::builder()
        .hexpand(true)
        .margin_top(12)
        .margin_bottom(12)
        .margin_start(6)
        .margin_end(6)
        .column_spacing(12)
        .build();
    grid.attach(&gtk::Image::from_icon_name(icon), 0, 0, 1, 1);
    grid.attach(
        &gtk::Label::builder()
            .label(title)
            .xalign(0.0)
            .hexpand(true)
            .build(),
        1,
        0,
        1,
        1,
    );
    gtk::ListBoxRow::builder().child(&grid).build()
}
