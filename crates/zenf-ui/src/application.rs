use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use adw::prelude::*;
use gtk::{gdk, gio, glib};
use zenf_core::APP_ID;
use zenf_core::cores;
use zenf_core::hwmon;
use zenf_core::monitor::Monitor;
use zenf_core::smu;

use crate::config::{Config, settings_key};
use crate::content::Content;
use crate::panes::{
    About, CurveOptimizer, Pane, Power, PrecisionBoost, Processor, Settings, Temperature,
};
use crate::sidebar::{ListItem, Sidebar};
use crate::tray::Tray;
use crate::tuning::Hub;
use crate::window;

pub const RESOURCE_PREFIX: &str = "/com/github/berglh/zen-focus";

pub fn run() -> glib::ExitCode {
    gio::resources_register_include!("zenf.gresource").expect("Failed to register resources");

    let app = adw::Application::builder().application_id(APP_ID).build();
    app.connect_startup(|_| load_assets());
    app.connect_activate(activate);
    app.run()
}

/// Only one window exists: activating the running instance again shows it
fn activate(app: &adw::Application) {
    match app.windows().first() {
        Some(window) => window.present(),
        None => build_ui(app),
    }
}

/// Make the bundled icons and the application CSS available to the whole display
fn load_assets() {
    gtk::Window::set_default_icon_name(APP_ID);

    let display = gdk::Display::default().expect("Could not connect to a display");

    gtk::IconTheme::for_display(&display).add_resource_path(&format!("{RESOURCE_PREFIX}/icons"));

    let css = gio::resources_lookup_data(
        &format!("{RESOURCE_PREFIX}/css/application.css"),
        gio::ResourceLookupFlags::NONE,
    )
    .expect("Missing application.css resource");
    let provider = gtk::CssProvider::new();
    provider.load_from_string(&String::from_utf8_lossy(&css));
    gtk::style_context_add_provider_for_display(
        &display,
        &provider,
        gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
    );
}

fn build_ui(app: &adw::Application) {
    let config = Config::new();
    let window = window::build(app, &config);

    let split_view = adw::NavigationSplitView::builder().vexpand(true).build();

    // The breakpoint collapses the sidebar when the window is narrow
    let breakpoint = adw::Breakpoint::new(adw::BreakpointCondition::new_length(
        adw::BreakpointConditionLengthType::MaxWidth,
        540.0,
        adw::LengthUnit::Px,
    ));
    breakpoint.add_setter(&split_view, "collapsed", Some(&true.to_value()));
    window.add_breakpoint(breakpoint);

    // An invisible header bar is required for the split header bar view in the navigation split view
    let dummy_header_bar = adw::HeaderBar::new();
    dummy_header_bar.set_visible(false);

    let main_window_box = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(0)
        .vexpand(true)
        .build();
    main_window_box.append(&dummy_header_bar);
    main_window_box.append(&split_view);
    window.set_content(Some(&main_window_box));

    let monitor = Arc::new(Monitor::start_with_smu(
        Path::new(hwmon::DEFAULT_ROOT),
        Path::new(smu::SMU_ROOT),
        Path::new(cores::CPU_DIR),
        Duration::from_secs_f64(config.settings.double(settings_key::INTERVAL)),
    ));
    monitor.set_fan_interval(fan_interval(&config.settings));
    config.settings.connect_changed(
        Some(settings_key::FAN_INTERVAL),
        glib::clone!(
            #[strong]
            monitor,
            move |settings, _| monitor.set_fan_interval(fan_interval(settings))
        ),
    );
    for key in [settings_key::AIR_SENSOR, settings_key::AIR_SENSOR_PORT] {
        config.settings.connect_changed(
            Some(key),
            glib::clone!(
                #[strong]
                monitor,
                move |settings, _| monitor.set_air_sensor(air_sensor_port(settings))
            ),
        );
    }
    monitor.set_air_sensor(air_sensor_port(&config.settings));
    config.settings.connect_changed(
        Some(settings_key::INTERVAL),
        glib::clone!(
            #[strong]
            monitor,
            move |settings, key| monitor
                .set_interval(Duration::from_secs_f64(settings.double(key)))
        ),
    );

    let temperature: Rc<dyn Pane> = Rc::new(Temperature::new(&config, Arc::clone(&monitor)));
    let power: Rc<dyn Pane> = Rc::new(Power::new(&config, Arc::clone(&monitor)));
    let processor: Rc<dyn Pane> = Rc::new(Processor::new());
    let navigation = adw::NavigationView::new();
    let settings: Rc<dyn Pane> = Rc::new(Settings::new(&config, &navigation));
    let about: Rc<dyn Pane> = Rc::new(About::new());
    // Shared by the tuning panes, so that one password fills both
    let hub = Rc::new(Hub::default());
    let pbo: Rc<dyn Pane> = Rc::new(PrecisionBoost::new(&config, Rc::clone(&hub)));
    let curve: Rc<dyn Pane> = Rc::new(CurveOptimizer::new(&config, monitor.cores(), hub));

    let content = Rc::new(Content::new(
        &navigation,
        glib::clone!(
            #[strong]
            monitor,
            move || monitor.reset()
        ),
    ));
    content.show(temperature.as_ref());

    // The sidebar sections: what the machine is doing, the tools, then the app itself
    let status_items = vec![
        ListItem::new("Temperatures", "zenf-temp-symbolic", temperature),
        ListItem::new("Power Usage", "zenf-power-symbolic", power),
    ];
    let tool_items = vec![
        ListItem::new("Precision Boost Overdrive", "zenf-pbo-symbolic", pbo),
        ListItem::new("Curve Optimizer", "zenf-curve-symbolic", curve),
    ];
    let app_items = vec![
        ListItem::new("Processor Info", "zenf-cpu-symbolic", processor),
        ListItem::new("Settings", "zenf-settings-symbolic", settings),
        ListItem::new("About", "zenf-about-symbolic", about),
    ];
    let sidebar = Sidebar::new(
        &split_view,
        &content,
        vec![status_items, tool_items, app_items],
    );

    split_view.set_sidebar(Some(&sidebar.page));
    split_view.set_content(Some(&content.page));

    setup_app_actions(app, &window);

    // With a working tray icon, closing the window hides it and the app keeps running
    let tray = Tray::start();
    let app_settings = config.settings.clone();
    window.connect_close_request(move |window| {
        if app_settings.boolean(settings_key::RUN_IN_BACKGROUND) && tray.is_available() {
            window.set_visible(false);
            glib::Propagation::Stop
        } else {
            glib::Propagation::Proceed
        }
    });

    window.present();
}

/// The fan interval setting, in whole seconds
fn fan_interval(settings: &gio::Settings) -> Duration {
    Duration::from_secs_f64(settings.double(settings_key::FAN_INTERVAL).round())
}

/// The serial port of the air sensor, when the sensor is turned on
fn air_sensor_port(settings: &gio::Settings) -> Option<PathBuf> {
    settings
        .boolean(settings_key::AIR_SENSOR)
        .then(|| PathBuf::from(settings.string(settings_key::AIR_SENSOR_PORT).as_str()))
}

/// Actions shared by the tray menu, the app menu and keyboard shortcuts
fn setup_app_actions(app: &adw::Application, window: &adw::ApplicationWindow) {
    let show_window = gio::SimpleAction::new("show-window", None);
    show_window.connect_activate(glib::clone!(
        #[weak]
        window,
        move |_, _| window.present()
    ));
    app.add_action(&show_window);

    let quit = gio::SimpleAction::new("quit", None);
    quit.connect_activate(glib::clone!(
        #[weak]
        app,
        move |_, _| app.quit()
    ));
    app.add_action(&quit);
    app.set_accels_for_action("app.quit", &["<Control>q"]);
}
