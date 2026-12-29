mod application;
mod config;
mod constructors;
mod content;
mod panes;
mod sensor_table;
mod sidebar;
mod tray;
mod tuning;
mod window;

fn main() -> gtk::glib::ExitCode {
    application::run()
}
