use adw::prelude::*;
use zenf_core::VERSION;

use super::Pane;
use crate::application::RESOURCE_PREFIX;
use crate::constructors::list_box as lb;

struct Link {
    label: &'static str,
    uri: &'static str,
    rmargin: i32,
    css: &'static [&'static str],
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
            rmargin: 0,
            css: &["grey_button", "rounded"],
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
                rmargin: 9,
                css: &["black_button", "rounded"],
            },
            Link {
                label: "github",
                uri: "https://github.com/gtk-rs/gtk4-rs",
                rmargin: 0,
                css: &["grey_button", "rounded"],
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
                rmargin: 9,
                css: &["black_button", "rounded"],
            },
            Link {
                label: "gitlab",
                uri: "https://gitlab.gnome.org/GNOME/libadwaita",
                rmargin: 0,
                css: &["orange_button", "rounded"],
            },
        ],
    },
];

const DONATE_TOOLTIP: &str = "If this tool is useful to you and only if you are able, support my time and effort with a one-off or recurring donation.";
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
        preferences_page.add(&source_donate_group());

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
                row = row.extra(&lb::link_button(
                    link.label,
                    link.uri,
                    link.rmargin,
                    link.css,
                ));
            }
            row
        })
        .collect();
    let group = adw::PreferencesGroup::new();
    group.add(&lb::info_expander("Libraries", &rows));
    group
}

/// Source and donate buttons
fn source_donate_group() -> adw::PreferencesGroup {
    let source_button = lb::link_button(
        "source",
        "https://github.com/berglh/zen-focus",
        9,
        &["black_button", "rounded"],
    );
    source_button.set_size_request(0, 36);

    let donate_button = adw::SplitButton::builder()
        .label("donate")
        .tooltip_text(DONATE_TOOLTIP)
        .build();
    if let Some(button) = donate_button.first_child() {
        button.set_css_classes(&["green_button", "rounded"]);
    }
    if let Some(arrow) = donate_button
        .last_child()
        .and_then(|menu| menu.first_child())
    {
        arrow.add_css_class("green_arrow");
    }
    donate_button.set_size_request(0, 36);
    donate_button.set_margin_end(2);
    donate_button.set_margin_start(0);

    let donate_box = gtk::Box::new(gtk::Orientation::Vertical, 0);
    donate_box.append(&lb::link_button(
        "paypal",
        PAYPAL_URI,
        0,
        &["yellow_button", "rounded"],
    ));
    let wallets = [
        (
            "ada",
            "addr1vxjm5ustzpq3yxlm90svlkeyy2m2fzwgt6uaukxrmtsmddcssuu0h",
            "blue_button",
        ),
        ("btc", "17gSiYARXvSfs2HB4FsQU66gy8x5JX7sto", "orange_button"),
        (
            "eth",
            "0x002b5d033fa6a9140729859a7c0417df6b608aba",
            "purple_button",
        ),
    ];
    for (label, address, css) in wallets {
        donate_box.append(&lb::clipboard_button(
            label,
            address,
            "Click to copy wallet address",
            "zenf-copy-symbolic",
            10,
            &[css, "rounded"],
        ));
    }
    let donate_popover = gtk::Popover::new();
    donate_popover.set_child(Some(&donate_box));
    donate_button.set_popover(Some(&donate_popover));

    let source_donate_box = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    source_donate_box.set_halign(gtk::Align::Center);
    source_donate_box.append(&source_button);
    source_donate_box.append(&donate_button);

    let group = adw::PreferencesGroup::new();
    group.set_valign(gtk::Align::Center);
    group.add(&source_donate_box);
    group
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
