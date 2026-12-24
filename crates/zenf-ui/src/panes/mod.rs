mod about;
mod appearance;
mod power;
mod processor;
mod settings;
mod temperature;

pub use about::About;
pub use power::Power;
pub use processor::Processor;
pub use settings::Settings;
pub use temperature::Temperature;

use adw::prelude::*;

/// A pane that can be shown in the content area of the navigation split view
pub trait Pane {
    fn title(&self) -> &'static str;
    fn widget(&self) -> &gtk::Widget;

    /// Whether the common bottom toolbar is shown for this pane
    fn bottom_bar(&self) -> bool {
        true
    }
}

/// A scrolled window with a centred label, used until a pane has real content
fn placeholder(label: &str) -> gtk::ScrolledWindow {
    let content_box = gtk::Box::builder()
        .halign(gtk::Align::Center)
        .valign(gtk::Align::Center)
        .build();
    content_box.append(&gtk::Label::new(Some(label)));

    gtk::ScrolledWindow::builder()
        .vexpand(true)
        .child(&content_box)
        .build()
}
