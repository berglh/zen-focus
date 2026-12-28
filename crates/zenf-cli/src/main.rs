use std::path::Path;
use std::process::ExitCode;
use std::thread;
use std::time::Duration;

use zenf_core::hwmon;
use zenf_core::monitor::Monitor;
use zenf_core::stats::Stats;
use zenf_core::{APP_NAME, VERSION};
use zenf_core::{cores, curve, smu};

/// Sampling time of the one-page snapshot
const SAMPLE_TIME: Duration = Duration::from_secs(1);
const SAMPLE_INTERVAL: Duration = Duration::from_millis(100);

/// Without arguments a snapshot of the sensors. `curve read` and `curve write` are for the
/// Curve Optimizer: the app runs them as root, so they take no paths, only checked numbers.
fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    match arguments
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        [] => snapshot(),
        ["curve", "read"] => print_offsets(curve::read_offsets(
            Path::new(smu::SMU_ROOT),
            Path::new(cores::CPU_DIR),
        )),
        ["curve", "write", changes @ ..] if !changes.is_empty() => write_curve(changes),
        _ => usage(),
    }
}

fn usage() -> ExitCode {
    eprintln!("Usage: zenf [curve read | curve write CORE:OFFSET...]");
    ExitCode::FAILURE
}

/// Set the offsets given as `core:offset`. Needs root.
fn write_curve(arguments: &[&str]) -> ExitCode {
    let changes: Option<Vec<(usize, i32)>> = arguments
        .iter()
        .map(|argument| curve::parse_change(argument))
        .collect();
    let Some(changes) = changes else {
        return usage();
    };
    print_offsets(curve::write_offsets(
        Path::new(smu::SMU_ROOT),
        Path::new(cores::CPU_DIR),
        &changes,
    ))
}

/// Print the offset of every core, or why it failed
fn print_offsets(offsets: std::io::Result<Vec<i32>>) -> ExitCode {
    match offsets {
        Ok(offsets) => {
            print!("{}", curve::format(&offsets));
            ExitCode::SUCCESS
        }
        Err(error) if error.kind() == std::io::ErrorKind::PermissionDenied => {
            eprintln!("The Curve Optimizer needs root: {error}");
            ExitCode::FAILURE
        }
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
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
