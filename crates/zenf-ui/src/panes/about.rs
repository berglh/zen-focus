use adw::prelude::*;
use gtk::gio;
use zenf_core::VERSION;

use super::Pane;
use crate::application::RESOURCE_PREFIX;
use crate::constructors::list_box as lb;

struct Link {
    label: &'static str,
    uri: &'static str,
}

struct Package {
    title: &'static str,
    tooltip: &'static str,
    desc: &'static str,
    links: &'static [Link],
}

const PACKAGES: &[Package] = &[
    Package {
        title: "Ryzen SMU",
        tooltip: "Linux kernel driver for accessing the SMU (System Management Unit) on certain AMD Ryzen CPUs.",
        desc: "(DKMS)",
        links: &[Link {
            label: "github",
            uri: "https://github.com/amkillam/ryzen_smu",
        }],
    },
    Package {
        title: "gtk-rs",
        tooltip: "Rust bindings for GTK4 and the GNOME platform libraries",
        desc: "(GTK4)",
        links: &[
            Link {
                label: "docs",
                uri: "https://gtk-rs.org/gtk4-rs/stable/latest/docs/gtk4/",
            },
            Link {
                label: "github",
                uri: "https://github.com/gtk-rs/gtk4-rs",
            },
        ],
    },
    Package {
        title: "Libadwaita",
        tooltip: "Building blocks for modern GNOME GTK4 applications",
        desc: "(v1.9+)",
        links: &[
            Link {
                label: "docs",
                uri: "https://gnome.pages.gitlab.gnome.org/libadwaita/doc/main/index.html",
            },
            Link {
                label: "gitlab",
                uri: "https://gitlab.gnome.org/GNOME/libadwaita",
            },
        ],
    },
];

const SOURCE_URI: &str = "https://github.com/berglh/zen-focus";
const PAYPAL_URI: &str =
    "https://www.paypal.com/donate/?business=36N4G4LD3TBYC&no_recurring=0&currency_code=AUD";

/// The About content pane
pub struct About {
    scrolled_window: gtk::ScrolledWindow,
}

impl About {
    pub fn new() -> Self {
        let preferences_page = adw::PreferencesPage::new();
        preferences_page.add(&logo_group());
        preferences_page.add(&package_group());
        preferences_page.add(&libraries_group());
        preferences_page.add(&links_group());

        let scrolled_window = gtk::ScrolledWindow::builder()
            .vexpand(true)
            .max_content_width(576)
            .child(&preferences_page)
            .build();

        Self { scrolled_window }
    }
}

impl Pane for About {
    fn title(&self) -> &'static str {
        "About"
    }

    fn widget(&self) -> &gtk::Widget {
        self.scrolled_window.upcast_ref()
    }

    fn bottom_bar(&self) -> bool {
        false
    }
}

fn logo_group() -> adw::PreferencesGroup {
    let logo_box = gtk::CenterBox::builder()
        .height_request(192)
        .halign(gtk::Align::Center)
        .valign(gtk::Align::Start)
        .build();
    logo_box.set_center_widget(Some(&themed_logo()));

    let logo_clamp = adw::Clamp::builder()
        .maximum_size(192)
        .child(&logo_box)
        .build();

    let group = adw::PreferencesGroup::new();
    group.add(&logo_clamp);
    group
}

/// Version and author, as `property` rows like the ones in GNOME Settings > System > About
fn package_group() -> adw::PreferencesGroup {
    // TODO: Bring in the version from the Git tag or commit
    let group = adw::PreferencesGroup::new();
    group.add(&property_row("Version", &format!("v{VERSION}")));
    group.add(&property_row("Author", "Berg Lloyd-Haig"));
    group
}

/// A dimmed title with the selectable value below it (the text is Pango markup, so it must
/// not contain `&` or `<`)
fn property_row(title: &str, value: &str) -> adw::ActionRow {
    let row = adw::ActionRow::builder()
        .title(title)
        .subtitle(value)
        .subtitle_selectable(true)
        .build();
    row.add_css_class("property");
    row
}

/// Libraries with an expander
fn libraries_group() -> adw::PreferencesGroup {
    let rows: Vec<lb::InfoRow> = PACKAGES
        .iter()
        .map(|package| {
            let mut row = lb::InfoRow::new(package.title)
                .description(package.desc)
                .tooltip(package.tooltip);
            for link in package.links {
                row = row.extra(
                    &gtk::LinkButton::builder()
                        .label(link.label)
                        .uri(link.uri)
                        .valign(gtk::Align::Center)
                        .build(),
                );
            }
            row
        })
        .collect();
    let group = adw::PreferencesGroup::new();
    group.add(&lb::info_expander("Libraries", &rows));
    group
}

/// Source code and donation, like the "Support GNOME" row of GNOME Settings > System > About
fn links_group() -> adw::PreferencesGroup {
    let source_row = adw::ActionRow::builder()
        .title("Source Code")
        .activatable(true)
        .build();
    source_row.add_suffix(&gtk::Image::from_icon_name("adw-external-link-symbolic"));
    source_row.connect_activated(|row| open_uri(row, SOURCE_URI));

    let donate_button = gtk::Button::builder()
        .label("PayPal")
        .valign(gtk::Align::Center)
        .css_classes(["suggested-action", "accent-blue"])
        .build();
    donate_button.connect_clicked(|button| open_uri(button, PAYPAL_URI));
    // Not italic: the top of the italic f was clipped in the subtitle line
    let donate_row = adw::ActionRow::builder()
        .title("Donations")
        .subtitle("Support the development of <b>zen</b>focus")
        .build();
    donate_row.add_suffix(&donate_button);

    let group = adw::PreferencesGroup::new();
    group.add(&source_row);
    group.add(&donate_row);
    group
}

/// Open a link in the default application
fn open_uri(widget: &impl IsA<gtk::Widget>, uri: &str) {
    let window = widget.root().and_downcast::<gtk::Window>();
    gtk::UriLauncher::new(uri).launch(window.as_ref(), gio::Cancellable::NONE, |result| {
        if let Err(error) = result {
            eprintln!("Could not open the link: {error}");
        }
    });
}

/// The full logo. Its paths use the symbolic foreground and accent colours (see the SVG),
/// so it follows the theme and the system accent, including while the app is running.
fn themed_logo() -> gtk::Image {
    let logo = gtk::Svg::from_resource(&format!(
        "{RESOURCE_PREFIX}/icons/scalable/apps/zen-focus-full-logo.svg"
    ));

    gtk::Image::builder()
        .paintable(&logo)
        .pixel_size(192)
        .css_classes(["zenf-logo"])
        .halign(gtk::Align::Center)
        .valign(gtk::Align::Center)
        .build()
}
