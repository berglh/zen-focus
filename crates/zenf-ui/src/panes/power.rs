use adw::prelude::*;

use super::Pane;

/// The Power Usage content pane
pub struct Power {
    scrolled_window: gtk::ScrolledWindow,
}

impl Power {
    pub fn new() -> Self {
        Self {
            scrolled_window: super::placeholder("Power Content"),
        }
    }
}

impl Pane for Power {
    fn title(&self) -> &'static str {
        "Power Usage"
    }

    fn widget(&self) -> &gtk::Widget {
        self.scrolled_window.upcast_ref()
    }
}
