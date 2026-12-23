use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use adw::prelude::*;
use gtk::{gio, glib};
use ksni::blocking::TrayMethods;
use zenf_core::{APP_ID, APP_NAME};

/// The system tray (StatusNotifierItem) icon for Zen Focus
pub struct Tray {
    online: Arc<AtomicBool>,
    // Kept alive for as long as the application runs
    _handle: Option<ksni::blocking::Handle<ZenfTray>>,
}

impl Tray {
    /// Start the tray service. Without a tray host (for example stock GNOME without the
    /// AppIndicator extension) the tray is unavailable and [`Tray::is_available`] is false.
    pub fn start() -> Self {
        let online = Arc::new(AtomicBool::new(false));
        let handle = match (ZenfTray {
            online: Arc::clone(&online),
        })
        .spawn()
        {
            Ok(handle) => {
                online.store(true, Ordering::Release);
                Some(handle)
            }
            Err(err) => {
                eprintln!("The tray icon is unavailable: {err}");
                None
            }
        };
        Self {
            online,
            _handle: handle,
        }
    }

    /// Whether a tray host is currently showing the icon
    pub fn is_available(&self) -> bool {
        self.online.load(Ordering::Acquire)
    }
}

struct ZenfTray {
    online: Arc<AtomicBool>,
}

/// Activate an application action from the tray thread, on the GTK main loop
fn activate_app_action(name: &'static str) {
    glib::MainContext::default().invoke(move || {
        if let Some(app) = gio::Application::default() {
            app.activate_action(name, None);
        }
    });
}

impl ksni::Tray for ZenfTray {
    fn id(&self) -> String {
        APP_ID.into()
    }

    fn title(&self) -> String {
        APP_NAME.into()
    }

    // A symbolic icon is recoloured by the panel to match the theme (light or dark)
    fn icon_name(&self) -> String {
        format!("{APP_ID}-symbolic")
    }

    fn activate(&mut self, _x: i32, _y: i32) {
        activate_app_action("show-window");
    }

    fn secondary_activate(&mut self, _x: i32, _y: i32) {
        activate_app_action("show-window");
    }

    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        use ksni::menu::StandardItem;

        vec![
            StandardItem {
                label: "Open Zen Focus".into(),
                activate: Box::new(|_| activate_app_action("show-window")),
                ..Default::default()
            }
            .into(),
            ksni::MenuItem::Separator,
            StandardItem {
                label: "Quit".into(),
                icon_name: "application-exit-symbolic".into(),
                activate: Box::new(|_| activate_app_action("quit")),
                ..Default::default()
            }
            .into(),
        ]
    }

    fn watcher_online(&self) {
        self.online.store(true, Ordering::Release);
    }

    // The tray host went away (for example the shell restarted). Keep the service
    // running, as the host may come back; closing the window quits while it is offline.
    fn watcher_offline(&self, _reason: ksni::OfflineReason) -> bool {
        self.online.store(false, Ordering::Release);
        true
    }
}
