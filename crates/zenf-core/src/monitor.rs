//! Reads sensors on background threads and keeps their statistics up to date.
//!
//! There is one reader thread per device, so a slow chip only delays its own sensors. Each
//! thread keeps its sysfs files open and reads them with `pread` at offset 0 once per
//! interval, which avoids the open and close on every sample. sysfs attributes cannot be
//! waited on with `poll` or `inotify`, so polling is the only option.
//!
//! Statistics keep updating whether or not a window is visible. The UI only asks for a
//! snapshot when it wants to draw. The current value, minimum and maximum follow every
//! sample, while the mean is only updated once a second ([`MEAN_INTERVAL`]).

use std::fs::File;
use std::os::unix::fs::FileExt;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{self, Thread};
use std::time::{Duration, Instant};

use crate::hwmon::{self, Chip};
use crate::stats::Stats;

const MIN_INTERVAL: Duration = Duration::from_millis(50);

/// The minimum time between samples added to the mean. The current value, minimum and
/// maximum follow the sampling interval, which can be faster.
pub const MEAN_INTERVAL: Duration = Duration::from_secs(1);

/// The kind of hardware a table of sensors belongs to
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    Cpu,
}

impl Group {
    pub fn title(self) -> &'static str {
        match self {
            Group::Cpu => "CPU",
        }
    }
}

/// Which group a hwmon chip belongs to. Chips without a group are not monitored yet.
fn group_for_chip(name: &str) -> Option<Group> {
    match name {
        "k10temp" => Some(Group::Cpu),
        _ => None,
    }
}

/// What the UI needs to build a table for a device
#[derive(Clone, Debug)]
pub struct DeviceInfo {
    pub chip: String,
    pub group: Group,
    pub sensors: Vec<SensorInfo>,
}

#[derive(Clone, Debug)]
pub struct SensorInfo {
    pub label: String,
    pub unit: &'static str,
    /// The chip's own critical limit, when it reports one
    pub limit: Option<f64>,
}

struct Device {
    chip: Chip,
    group: Group,
    stats: Mutex<Vec<Option<Stats>>>,
}

struct Shared {
    interval_ms: AtomicU64,
    mean_interval: Duration,
    reset_epoch: AtomicU64,
    stop: AtomicBool,
}

pub struct Monitor {
    devices: Vec<Arc<Device>>,
    shared: Arc<Shared>,
    threads: Vec<Thread>,
}

impl Monitor {
    /// Discover the supported chips below `root` and start a reader thread for each.
    /// The mean is updated at most every [`MEAN_INTERVAL`].
    pub fn start(root: &Path, interval: Duration) -> Self {
        Self::start_with(root, interval, MEAN_INTERVAL)
    }

    /// Like [`Monitor::start`], with an explicit minimum time between samples added to
    /// the mean (zero adds every sample)
    pub fn start_with(root: &Path, interval: Duration, mean_interval: Duration) -> Self {
        let devices: Vec<Arc<Device>> = hwmon::discover(root)
            .into_iter()
            .filter(|chip| !chip.sensors.is_empty())
            .filter_map(|chip| {
                let group = group_for_chip(&chip.name)?;
                Some(Arc::new(Device {
                    stats: Mutex::new(vec![None; chip.sensors.len()]),
                    chip,
                    group,
                }))
            })
            .collect();

        let shared = Arc::new(Shared {
            interval_ms: AtomicU64::new(interval_ms(interval)),
            mean_interval,
            reset_epoch: AtomicU64::new(0),
            stop: AtomicBool::new(false),
        });

        let threads = devices
            .iter()
            .map(|device| {
                let device = Arc::clone(device);
                let shared = Arc::clone(&shared);
                thread::Builder::new()
                    .name(format!("zenf-{}", device.chip.name))
                    .spawn(move || read_loop(&device, &shared))
                    .expect("failed to spawn a reader thread")
                    .thread()
                    .clone()
            })
            .collect();

        Self {
            devices,
            shared,
            threads,
        }
    }

    pub fn devices(&self) -> Vec<DeviceInfo> {
        self.devices
            .iter()
            .map(|device| DeviceInfo {
                chip: device.chip.name.clone(),
                group: device.group,
                sensors: device
                    .chip
                    .sensors
                    .iter()
                    .map(|sensor| SensorInfo {
                        label: sensor.label.clone(),
                        unit: sensor.kind.unit(),
                        limit: sensor.limit,
                    })
                    .collect(),
            })
            .collect()
    }

    /// The current statistics of every sensor of a device, or `None` for a sensor that
    /// has not produced a reading yet
    pub fn snapshot(&self, device: usize) -> Vec<Option<Stats>> {
        self.devices.get(device).map_or_else(Vec::new, |device| {
            device
                .stats
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone()
        })
    }

    pub fn set_interval(&self, interval: Duration) {
        self.shared
            .interval_ms
            .store(interval_ms(interval), Ordering::Relaxed);
        self.wake_readers();
    }

    /// Restart the minimum, maximum and mean of every sensor from its next reading
    pub fn reset(&self) {
        self.shared.reset_epoch.fetch_add(1, Ordering::Release);
        self.wake_readers();
    }

    fn wake_readers(&self) {
        for thread in &self.threads {
            thread.unpark();
        }
    }
}

impl Drop for Monitor {
    // The reader threads are not joined: a read can block inside a driver, and the
    // process is about to exit anyway
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Release);
        self.wake_readers();
    }
}

fn interval_ms(interval: Duration) -> u64 {
    u64::try_from(interval.max(MIN_INTERVAL).as_millis()).unwrap_or(u64::MAX)
}

fn read_loop(device: &Device, shared: &Shared) {
    // The files stay open for the lifetime of the thread
    let files: Vec<Option<File>> = device
        .chip
        .sensors
        .iter()
        .map(|sensor| File::open(&sensor.input).ok())
        .collect();
    let mut readings: Vec<Option<f64>> = vec![None; files.len()];
    let mut buf = [0u8; 32];
    let mut epoch = shared.reset_epoch.load(Ordering::Acquire);
    let mut last_mean_update: Option<Instant> = None;

    while !shared.stop.load(Ordering::Acquire) {
        let started = Instant::now();

        for ((file, sensor), reading) in files.iter().zip(&device.chip.sensors).zip(&mut readings) {
            *reading = file.as_ref().and_then(|file| {
                let len = file.read_at(&mut buf, 0).ok()?;
                hwmon::parse_reading(&buf[..len], sensor.kind)
            });
        }

        let current_epoch = shared.reset_epoch.load(Ordering::Acquire);
        let reset = current_epoch != epoch;
        epoch = current_epoch;

        // The current value, minimum and maximum follow every sample, but a sample is only
        // added to the mean once the mean interval has passed (and straight after a reset)
        let update_mean =
            reset || last_mean_update.is_none_or(|at| at.elapsed() >= shared.mean_interval);
        if update_mean {
            last_mean_update = Some(started);
        }

        {
            let mut stats = device.stats.lock().unwrap_or_else(PoisonError::into_inner);
            for (slot, reading) in stats.iter_mut().zip(&readings) {
                if reset {
                    *slot = None;
                }
                if let Some(value) = *reading {
                    match slot {
                        Some(stats) => {
                            stats.record(value);
                            if update_mean {
                                stats.add_to_mean(value);
                            }
                        }
                        None => *slot = Some(Stats::new(value)),
                    }
                }
            }
        }

        let interval = Duration::from_millis(shared.interval_ms.load(Ordering::Relaxed));
        thread::park_timeout(interval.saturating_sub(started.elapsed()));
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use crate::hwmon::fake::FakeRoot;

    fn wait_for(what: &str, mut condition: impl FnMut() -> bool) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while !condition() {
            assert!(Instant::now() < deadline, "timed out waiting for {what}");
            thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn only_monitors_supported_chips() {
        let root = FakeRoot::new("supported");
        root.add_chip("hwmon0", "nvme", &[("temp1", Some("Composite"), "40000")]);
        root.add_chip("hwmon1", "k10temp", &[("temp1", Some("Tctl"), "54625")]);

        let monitor = Monitor::start(root.path(), Duration::from_millis(50));
        let devices = monitor.devices();
        assert_eq!(devices.len(), 1);
        assert_eq!(devices[0].chip, "k10temp");
        assert_eq!(devices[0].group, Group::Cpu);
        assert_eq!(devices[0].sensors[0].label, "Tctl");
        assert_eq!(devices[0].sensors[0].unit, "°C");
    }

    #[test]
    fn reads_values_and_resets_statistics() {
        let root = FakeRoot::new("monitor");
        root.add_chip("hwmon0", "k10temp", &[("temp1", Some("Tctl"), "50000")]);
        let input = root.path().join("hwmon0/temp1_input");

        let monitor = Monitor::start_with(root.path(), Duration::from_millis(50), Duration::ZERO);
        wait_for("the first reading", || monitor.snapshot(0)[0].is_some());
        assert_eq!(monitor.snapshot(0)[0].unwrap().current, 50.0);

        fs::write(&input, "60000\n").unwrap();
        wait_for("the new maximum", || {
            monitor.snapshot(0)[0].is_some_and(|stats| stats.max == 60.0)
        });

        // After a reset the old maximum is gone
        fs::write(&input, "40000\n").unwrap();
        monitor.reset();
        wait_for("the reset", || {
            monitor.snapshot(0)[0].is_some_and(|stats| stats.max == 40.0 && stats.min == 40.0)
        });
    }

    #[test]
    fn extremes_follow_every_sample_but_the_mean_is_floored() {
        let root = FakeRoot::new("floored");
        root.add_chip("hwmon0", "k10temp", &[("temp1", Some("Tctl"), "50000")]);
        let input = root.path().join("hwmon0/temp1_input");

        // A mean interval far longer than the test
        let monitor = Monitor::start_with(
            root.path(),
            Duration::from_millis(50),
            Duration::from_secs(600),
        );
        wait_for("the first reading", || monitor.snapshot(0)[0].is_some());

        // A short spike is caught by the maximum and then gone from the current value
        fs::write(&input, "80000\n").unwrap();
        wait_for("the spike", || {
            monitor.snapshot(0)[0].is_some_and(|stats| stats.max == 80.0)
        });
        fs::write(&input, "70000\n").unwrap();
        wait_for("the new current value", || {
            monitor.snapshot(0)[0].is_some_and(|stats| stats.current == 70.0)
        });

        // The mean has not been updated since the first reading
        let stats = monitor.snapshot(0)[0].unwrap();
        assert_eq!(stats.max, 80.0);
        assert_eq!(stats.min, 50.0);
        assert_eq!(stats.count, 1);
        assert_eq!(stats.mean, 50.0);

        // A reset starts the statistics again from the current reading
        monitor.reset();
        wait_for("the reset", || {
            monitor.snapshot(0)[0].is_some_and(|stats| stats.min == 70.0 && stats.max == 70.0)
        });
    }

    #[test]
    fn unreadable_sensors_stay_empty() {
        let root = FakeRoot::new("unreadable");
        root.add_chip(
            "hwmon0",
            "k10temp",
            &[("temp1", Some("Tctl"), "not a number")],
        );

        let monitor = Monitor::start(root.path(), Duration::from_millis(50));
        thread::sleep(Duration::from_millis(200));
        assert!(monitor.snapshot(0)[0].is_none());
        assert!(monitor.snapshot(7).is_empty());
    }
}
