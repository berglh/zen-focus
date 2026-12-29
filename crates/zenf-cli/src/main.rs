use std::path::Path;
use std::process::ExitCode;
use std::thread;
use std::time::Duration;

use zenf_core::hwmon;
use zenf_core::monitor::Monitor;
use zenf_core::stats::Stats;
use zenf_core::{APP_NAME, VERSION};
use zenf_core::{curve, pbo};

/// Sampling time of the one-page snapshot
const SAMPLE_TIME: Duration = Duration::from_secs(1);
const SAMPLE_INTERVAL: Duration = Duration::from_millis(100);

/// Without arguments a snapshot of the sensors. `read`, `curve write` and `pbo write` are for
/// the tuning panes: the app runs them as root, so they take no paths, only checked values.
/// Each prints every value in effect afterwards.
fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
    let (smu_root, cpu_dir) = pbo::paths();
    let written = match arguments.as_slice() {
        [] => return snapshot(),
        ["read"] => Ok(()),
        ["curve", "write", changes @ ..] => {
            let changes: Option<Vec<_>> = changes.iter().map(|c| curve::parse_change(c)).collect();
            let Some(changes) = changes else {
                return usage();
            };
            curve::write_offsets(smu_root, cpu_dir, &changes).map(drop)
        }
        ["pbo", "write", changes @ ..] => {
            let changes: Option<Vec<_>> = changes.iter().map(|c| pbo::parse_change(c)).collect();
            let Some(changes) = changes else {
                return usage();
            };
            pbo::write(smu_root, cpu_dir, &changes)
        }
        _ => return usage(),
    };
    match written.and_then(|()| pbo::read(smu_root, cpu_dir)) {
        Ok(reading) => {
            print!("{}", pbo::format(&reading));
            ExitCode::SUCCESS
        }
        Err(error) if error.kind() == std::io::ErrorKind::PermissionDenied => {
            eprintln!("Tuning needs root: {error}");
            ExitCode::FAILURE
        }
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

fn usage() -> ExitCode {
    eprintln!("Usage: zenf [read | curve write CORE:OFFSET... | pbo write SETTING=VALUE...]");
    ExitCode::FAILURE
}

fn snapshot() -> ExitCode {
    println!("{APP_NAME} {VERSION}");

    // Add every sample to the mean, so the short snapshot has meaningful values
    let monitor = Monitor::start_with(
        Path::new(hwmon::DEFAULT_ROOT),
        SAMPLE_INTERVAL,
        Duration::ZERO,
    );
    let devices = monitor.devices();
    if devices.is_empty() {
        eprintln!("No supported sensors found (looked for k10temp, coolant, VRM and fan sensors).");
        std::process::exit(1);
    }

    thread::sleep(SAMPLE_TIME);

    for (index, device) in devices.iter().enumerate() {
        println!("\n{} ({})", device.group.title(), device.chip);
        println!(
            "  {:<12} {:>10} {:>10} {:>10} {:>10}",
            "Sensor", "Current", "Min", "Mean", "Max"
        );
        for (sensor, stats) in device.sensors.iter().zip(monitor.snapshot(index)) {
            match stats {
                Some(Stats {
                    current,
                    min,
                    mean,
                    max,
                    ..
                }) => {
                    let d = sensor.kind.decimals();
                    println!(
                        "  {:<12} {:>10} {:>10} {:>10} {:>10}",
                        sensor.label,
                        format!("{current:.d$} {}", sensor.unit),
                        format!("{min:.d$} {}", sensor.unit),
                        format!("{mean:.d$} {}", sensor.unit),
                        format!("{max:.d$} {}", sensor.unit),
                    );
                }
                None => println!("  {:<12} {:>10}", sensor.label, "n/a"),
            }
        }
    }
    ExitCode::SUCCESS
}
