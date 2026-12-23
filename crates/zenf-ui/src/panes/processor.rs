use adw::prelude::*;

use super::Pane;

/// The Processor Info content pane
pub struct Processor {
    scrolled_window: gtk::ScrolledWindow,
}

impl Processor {
    pub fn new() -> Self {
        Self {
            scrolled_window: super::placeholder("Processor Info"),
        }
    }
}

impl Pane for Processor {
    fn title(&self) -> &'static str {
        "Processor Info"
    }

    fn widget(&self) -> &gtk::Widget {
        self.scrolled_window.upcast_ref()
    }
}
