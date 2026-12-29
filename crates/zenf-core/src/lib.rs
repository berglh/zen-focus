//! GTK-free core for Zen Focus. Shared by the `zenf` CLI and the `zenf-ui` app.

pub mod cores;
pub mod cpuinfo;
pub mod curve;
pub mod hwmon;
pub mod monitor;
mod onewire;
pub mod pbo;
pub mod smu;
pub mod stats;
pub mod thermal;

#[cfg(test)]
mod testutil;

pub const APP_ID: &str = "com.github.berglh.zen-focus";
pub const APP_NAME: &str = "Zen Focus";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
