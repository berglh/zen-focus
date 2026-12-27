mod about;
mod appearance;
mod curve;
mod power;
mod processor;
mod settings;
mod temperature;

pub use about::About;
pub use curve::CurveOptimizer;
pub use power::Power;
pub use processor::Processor;
pub use settings::Settings;
pub use temperature::Temperature;

/// A pane that can be shown in the content area of the navigation split view
pub trait Pane {
    fn title(&self) -> &'static str;
    fn widget(&self) -> &gtk::Widget;

    /// Whether the common bottom toolbar is shown for this pane
    fn bottom_bar(&self) -> bool {
        true
    }
}
