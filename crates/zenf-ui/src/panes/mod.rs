use adw::prelude::*;

mod about;
mod appearance;
mod curve;
mod pbo;
mod power;
mod processor;
mod settings;
mod temperature;

pub use about::About;
pub use curve::CurveOptimizer;
pub use pbo::PrecisionBoost;
pub use power::Power;
pub use processor::Processor;
pub use settings::Settings;
pub use temperature::Temperature;

/// Put a widget to the left of the value or switch of a row. A suffix would otherwise follow it.
/// The spin button of a spin row is kept from filling the row, so the widget sits against it.
fn before_value(row: &impl IsA<adw::ActionRow>, widget: &impl IsA<gtk::Widget>) {
    row.add_suffix(widget);
    if let Some(suffixes) = widget.parent().and_downcast::<gtk::Box>() {
        suffixes.reorder_child_after(widget, gtk::Widget::NONE);
        if let Some(spin) = suffixes.last_child().and_downcast::<gtk::SpinButton>() {
            spin.set_hexpand(false);
            // With the spin button compact, the title takes the free space and pushes the rest
            // to the right
            if let Some(titles) = suffixes.prev_sibling() {
                titles.set_hexpand(true);
            }
        }
    }
}

/// A pane that can be shown in the content area of the navigation split view
pub trait Pane {
    fn title(&self) -> &'static str;
    fn widget(&self) -> &gtk::Widget;

    /// Whether the common bottom toolbar is shown for this pane
    fn bottom_bar(&self) -> bool {
        true
    }
}
