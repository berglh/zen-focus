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
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::thread::{self, Thread};
use std::time::{Duration, Instant};

use crate::cores::{self, Core};
use crate::hwmon::{self, Chip, Kind, Sensor};
use crate::onewire::Thermometer;
use crate::smu::{self, CoreMetric, CoreResidency, Metric};
use crate::stats::Stats;

const MIN_INTERVAL: Duration = Duration::from_millis(50);
/// How often a device with a fan or pump (an RPM sensor) is read, until the app sets it. Reading
/// a Super I/O chip such as the `nct6798` makes the driver re-read the whole chip, which cost
/// about 69 ms of CPU per refresh on an ASUS board (see `performance.md`), and fan speeds
/// change slowly. The app lets the user choose it (the `fan-interval` setting).
pub const DEFAULT_FAN_INTERVAL: Duration = Duration::from_secs(5);
/// The SMU table is refreshed by the driver on every read, so it is sampled no faster than this
const SMU_MIN_INTERVAL: Duration = Duration::from_millis(100);

/// The air sensor is read no more often than this: a measurement takes 0.8 s and air
/// temperature changes slowly
const AIR_MIN_INTERVAL: Duration = Duration::from_secs(5);

/// The minimum time between samples added to the mean. The current value, minimum and
/// maximum follow the sampling interval, which can be faster.
pub const MEAN_INTERVAL: Duration = Duration::from_secs(1);

/// The kind of hardware a table of sensors belongs to, in the order the tables are shown
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Group {
    Cpu,
    LiquidCooling,
    Motherboard,
    Fans,
    /// The clocks of the cores from cpufreq. Not listed by [`Monitor::devices`].
    CpuFrequency,
}

impl Group {
    pub fn title(self) -> &'static str {
        match self {
            Group::Cpu => "CPU",
            Group::LiquidCooling => "Liquid cooling",
            Group::Motherboard => "Motherboard",
            Group::Fans => "Fans",
            Group::CpuFrequency => "CPU frequency",
        }
    }
}

/// Chips whose `fan*_input` files are the system fans (Super I/O chips)
const SUPER_IO_PREFIXES: &[&str] = &["nct6", "nct7", "it87"];

/// Temperatures and fans with one of these words in their label belong to the motherboard
const MOTHERBOARD_LABELS: &[&str] = &["vrm", "chipset"];

fn is_super_io(chip_name: &str) -> bool {
    let name = chip_name.to_ascii_lowercase();
    SUPER_IO_PREFIXES
        .iter()
        .any(|prefix| name.starts_with(prefix))
}

/// Split a chip into the groups its sensors belong to. Sensors are matched by chip name and
/// label, case-insensitive, never by board. Chips and sensors without a group are not
/// monitored yet.
fn groups_for_chip(chip: &Chip) -> Vec<(Group, Vec<Sensor>)> {
    let name = chip.name.to_ascii_lowercase();
    if name == "k10temp" {
        return vec![(Group::Cpu, chip.sensors.clone())];
    }
    // A sensor labelled "coolant" is an AIO: its chip's pump and fan speeds go with it
    let has_coolant = chip.sensors.iter().any(|sensor| {
        sensor.kind == Kind::Temperature && sensor.label.to_ascii_lowercase().contains("coolant")
    });
    if has_coolant {
        return vec![(Group::LiquidCooling, chip.sensors.clone())];
    }
    let super_io = is_super_io(&name);
    let mut motherboard = Vec::new();
    let mut fans = Vec::new();
    for sensor in &chip.sensors {
        let label = sensor.label.to_ascii_lowercase();
        if MOTHERBOARD_LABELS.iter().any(|word| label.contains(word)) {
            let mut sensor = sensor.clone();
            // A chip can give a temperature and a fan the same label
            if sensor.kind == Kind::Fan && !label.contains("fan") {
                sensor.label.push_str(" fan");
            }
            motherboard.push(sensor);
        } else if sensor.kind == Kind::Fan && super_io {
            fans.push(sensor.clone());
        }
    }
    [(Group::Motherboard, motherboard), (Group::Fans, fans)]
        .into_iter()
        .filter(|(_, sensors)| !sensors.is_empty())
        .collect()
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
    pub kind: Kind,
    pub unit: &'static str,
    /// The chip's own critical limit, when it reports one
    pub limit: Option<f64>,
}

struct Device {
    chip: Chip,
    group: Group,
    stats: Mutex<Vec<Option<Stats>>>,
}

impl Device {
    /// The time between reads of this device: the sampling interval, or for a device with a
    /// fan the fan interval when that is slower
    ///
    /// The exception is motherboard sensors outside a Super I/O chip (`asusec`): they are
    /// cheap to read, and the VRM temperature should stay current.
    fn interval(&self, sampling: Duration, fan: Duration) -> Duration {
        let cheap = self.group == Group::Motherboard && !is_super_io(&self.chip.name);
        let has_fan = self.chip.sensors.iter().any(|s| s.kind == Kind::Fan);
        if has_fan && !cheap {
            sampling.max(fan)
        } else {
            sampling
        }
    }
}

/// The SMU PM table as a device with its own reader thread
struct SmuDevice {
    root: PathBuf,
    layout: &'static smu::Layout,
    /// The CPU's physical cores, for the EDC estimate
    cores: usize,
    stats: Mutex<Vec<Option<Stats>>>,
}

/// The 1-Wire air temperature sensor. It has no thread and opens nothing until
/// [`Monitor::set_air_sensor`] gives it a serial port.
struct AirDevice {
    state: Mutex<AirState>,
    /// One entry, for the one sensor
    stats: Mutex<Vec<Option<Stats>>>,
}

#[derive(Default)]
struct AirState {
    port: Option<PathBuf>,
    /// Why the last reading failed
    error: Option<String>,
}

/// What the air sensor shows
#[derive(Clone, Debug)]
pub struct AirReading {
    /// `None` before the first reading and while the sensor fails
    pub stats: Option<Stats>,
    pub error: Option<String>,
}

struct Shared {
    interval_ms: AtomicU64,
    fan_interval_ms: AtomicU64,
    mean_interval: Duration,
    reset_epoch: AtomicU64,
    stop: AtomicBool,
}

/// Where the clocks of the cores come from
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClockSource {
    /// The effective clock in the `ryzen_smu` PM table
    Smu,
    /// The kernel's `cpuinfo_avg_freq`
    Kernel,
}

pub struct Monitor {
    devices: Vec<Arc<Device>>,
    cores: Vec<Core>,
    /// The kernel's clocks, read only when the SMU cannot provide them
    kernel_clocks: Option<Arc<Device>>,
    smu: Option<Arc<SmuDevice>>,
    smu_status: smu::Status,
    air: Arc<AirDevice>,
    air_thread: OnceLock<Thread>,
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
        Self::start_inner(root, None, interval, mean_interval)
    }

    /// Like [`Monitor::start`], and also read the `ryzen_smu` PM table in `smu_root`
    /// (normally [`smu::SMU_ROOT`]) when its table version has a known layout
    ///
    /// The cores, their ranking and the kernel's clocks come from `cpu_dir` (normally
    /// [`cores::CPU_DIR`]). The kernel's clocks are only read when the PM table cannot give
    /// the per-core clocks.
    pub fn start_with_smu(
        root: &Path,
        smu_root: &Path,
        cpu_dir: &Path,
        interval: Duration,
    ) -> Self {
        Self::start_inner(root, Some((smu_root, cpu_dir)), interval, MEAN_INTERVAL)
    }

    fn start_inner(
        root: &Path,
        smu: Option<(&Path, &Path)>,
        interval: Duration,
        mean_interval: Duration,
    ) -> Self {
        let mut devices: Vec<Arc<Device>> = hwmon::discover(root)
            .into_iter()
            .flat_map(|chip| {
                groups_for_chip(&chip)
                    .into_iter()
                    .map(move |(group, sensors)| Device {
                        stats: Mutex::new(vec![None; sensors.len()]),
                        chip: Chip {
                            name: chip.name.clone(),
                            dir: chip.dir.clone(),
                            sensors,
                        },
                        group,
                    })
            })
            .filter(|device| !device.chip.sensors.is_empty())
            .map(Arc::new)
            .collect();
        // The sort is stable, so chips keep their hwmon order within a group
        devices.sort_by_key(|device| device.group);
        let smu_root = smu.map(|(root, _)| root);
        let cpu_dir = smu.map(|(_, cpu_dir)| cpu_dir);
        let cores = cpu_dir.map_or_else(Vec::new, cores::discover);
        let smu_status = smu_root.map_or(smu::Status::Missing, smu::detect);
        let smu = match (&smu_status, smu_root) {
            (smu::Status::Supported(layout), Some(root)) => Some(Arc::new(SmuDevice {
                root: root.to_owned(),
                layout,
                cores: crate::cpuinfo::read().physical_cores,
                stats: Mutex::new(vec![None; layout.value_count()]),
            })),
            _ => None,
        };
        // The SMU slot of a core is its id, which is only verified when the ids have no gaps
        let smu_clocks = smu.is_some()
            && cores::ids_are_contiguous(&cores)
            && smu
                .as_ref()
                .is_some_and(|smu| cores.len() <= smu.layout.core_slots);
        let kernel_clocks = cpu_dir
            .filter(|_| !smu_clocks)
            .and_then(|cpu_dir| kernel_clock_device(&cores, cpu_dir))
            .map(Arc::new);
        let shared = Arc::new(Shared {
            interval_ms: AtomicU64::new(interval_ms(interval)),
            fan_interval_ms: AtomicU64::new(interval_ms(DEFAULT_FAN_INTERVAL)),
            mean_interval,
            reset_epoch: AtomicU64::new(0),
            stop: AtomicBool::new(false),
        });
        let mut threads: Vec<Thread> = devices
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
        if let Some(device) = &kernel_clocks {
            let device = Arc::clone(device);
            let shared = Arc::clone(&shared);
            threads.push(
                thread::Builder::new()
                    .name("zenf-cpufreq".to_owned())
                    .spawn(move || read_loop(&device, &shared))
                    .expect("failed to spawn the cpufreq reader thread")
                    .thread()
                    .clone(),
            );
        }
        if let Some(smu) = &smu {
            let smu = Arc::clone(smu);
            let shared = Arc::clone(&shared);
            threads.push(
                thread::Builder::new()
                    .name("zenf-smu".to_owned())
                    .spawn(move || smu_loop(&smu, &shared))
                    .expect("failed to spawn the SMU reader thread")
                    .thread()
                    .clone(),
            );
        }
        Self {
            devices,
            cores,
            kernel_clocks,
            smu,
            smu_status,
            air: Arc::new(AirDevice {
                state: Mutex::default(),
                stats: Mutex::new(vec![None]),
            }),
            air_thread: OnceLock::new(),
            shared,
            threads,
        }
    }

    /// Whether the `ryzen_smu` driver is usable and its table version is known
    pub fn smu_status(&self) -> &smu::Status {
        &self.smu_status
    }

    /// The physical cores, ordered by id
    pub fn cores(&self) -> &[Core] {
        &self.cores
    }

    /// Where the clocks of the cores come from: the PM table when it has them, otherwise
    /// the kernel. `None` when there is neither.
    pub fn clock_source(&self) -> Option<ClockSource> {
        if self.smu.is_some() && self.kernel_clocks.is_none() {
            (!self.cores.is_empty()).then_some(ClockSource::Smu)
        } else {
            self.kernel_clocks.as_ref().map(|_| ClockSource::Kernel)
        }
    }

    /// The statistics of the clock of every core in MHz, in the order of [`Monitor::cores`]
    pub fn clock_stats(&self) -> Vec<Option<Stats>> {
        match self.clock_source() {
            Some(ClockSource::Smu) => self.smu_core_stats(CoreMetric::Clock),
            Some(ClockSource::Kernel) => {
                self.kernel_clocks.as_ref().map_or_else(Vec::new, |device| {
                    device
                        .stats
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .clone()
                })
            }
            None => Vec::new(),
        }
    }

    /// The statistics of a PM table value of every core, in the order of [`Monitor::cores`].
    /// Empty when the PM table cannot be used for the cores.
    pub fn smu_core_stats(&self, metric: CoreMetric) -> Vec<Option<Stats>> {
        let Some(smu) = &self.smu else {
            return Vec::new();
        };
        if self.clock_source() != Some(ClockSource::Smu) {
            return Vec::new();
        }
        let stats = smu.stats.lock().unwrap_or_else(PoisonError::into_inner);
        (0..self.cores.len())
            .map(|core| {
                let index = smu.layout.core_index(metric, core)?;
                stats.get(index).copied().flatten()
            })
            .collect()
    }

    /// The latest C-state residency of every core, in the order of [`Monitor::cores`]. Empty
    /// when the PM table cannot be used for the cores.
    pub fn core_residency(&self) -> Vec<Option<CoreResidency>> {
        let active = self.smu_core_stats(CoreMetric::Active);
        let idle = self.smu_core_stats(CoreMetric::Idle);
        let sleep = self.smu_core_stats(CoreMetric::Sleep);
        active
            .into_iter()
            .zip(idle)
            .zip(sleep)
            .map(|((active, idle), sleep)| {
                Some(CoreResidency {
                    active: active?.current,
                    idle: idle?.current,
                    sleep: sleep?.current,
                })
            })
            .collect()
    }

    /// The statistics of a PM table value, or `None` before the first reading or when the
    /// layout of this table version does not have the metric
    pub fn smu_stats(&self, metric: Metric) -> Option<Stats> {
        let smu = self.smu.as_ref()?;
        let index = smu.layout.fields.iter().position(|(m, _)| *m == metric)?;
        smu.stats
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(index)
            .copied()
            .flatten()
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
                        kind: sensor.kind,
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

    /// Set how often devices with a fan or pump are read. A device is read at the slower of
    /// this and the sampling interval.
    pub fn set_fan_interval(&self, interval: Duration) {
        self.shared
            .fan_interval_ms
            .store(interval_ms(interval), Ordering::Relaxed);
        self.wake_readers();
    }

    pub fn set_interval(&self, interval: Duration) {
        self.shared
            .interval_ms
            .store(interval_ms(interval), Ordering::Relaxed);
        self.wake_readers();
    }

    /// Read the DS18B20 air sensor on this serial port, or stop reading it with `None`.
    /// A change of port restarts its statistics.
    pub fn set_air_sensor(&self, port: Option<PathBuf>) {
        {
            let mut state = self
                .air
                .state
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            if state.port == port {
                return;
            }
            *state = AirState { port, error: None };
            *self
                .air
                .stats
                .lock()
                .unwrap_or_else(PoisonError::into_inner) = vec![None];
            if state.port.is_some() {
                self.air_thread.get_or_init(|| {
                    let air = Arc::clone(&self.air);
                    let shared = Arc::clone(&self.shared);
                    thread::Builder::new()
                        .name("zenf-air".to_owned())
                        .spawn(move || air_loop(&air, &shared))
                        .expect("failed to spawn the air sensor thread")
                        .thread()
                        .clone()
                });
            }
        }
        self.wake_readers();
    }

    /// The air sensor, or `None` when it is turned off
    pub fn air_reading(&self) -> Option<AirReading> {
        let state = self
            .air
            .state
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        state.port.as_ref()?;
        let stats = self
            .air
            .stats
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        Some(AirReading {
            stats: stats
                .first()
                .copied()
                .flatten()
                .filter(|_| state.error.is_none()),
            error: state.error.clone(),
        })
    }

    /// Restart the minimum, maximum and mean of every sensor from its next reading
    pub fn reset(&self) {
        self.shared.reset_epoch.fetch_add(1, Ordering::Release);
        self.wake_readers();
    }

    fn wake_readers(&self) {
        for thread in self.threads.iter().chain(self.air_thread.get()) {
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

/// A device for the kernel's average clock of each core, `None` when no core has one
fn kernel_clock_device(cores: &[Core], cpu_dir: &Path) -> Option<Device> {
    let sensors: Vec<Sensor> = cores
        .iter()
        .map(|core| Sensor {
            label: format!("Core {}", core.id),
            kind: Kind::Frequency,
            input: cpu_dir.join(format!("cpu{}/cpufreq/cpuinfo_avg_freq", core.cpu)),
            limit: None,
        })
        .collect();
    sensors
        .iter()
        .any(|sensor| sensor.input.is_file())
        .then(|| Device {
            stats: Mutex::new(vec![None; sensors.len()]),
            chip: Chip {
                name: "cpufreq".to_owned(),
                dir: cpu_dir.to_owned(),
                sensors,
            },
            group: Group::CpuFrequency,
        })
}

fn interval_ms(interval: Duration) -> u64 {
    u64::try_from(interval.max(MIN_INTERVAL).as_millis()).unwrap_or(u64::MAX)
}

/// Publishes readings into a device's statistics, following the reset epoch and the mean
/// interval
struct Publisher {
    epoch: u64,
    last_mean_update: Option<Instant>,
}

impl Publisher {
    fn new(shared: &Shared) -> Self {
        Self {
            epoch: shared.reset_epoch.load(Ordering::Acquire),
            last_mean_update: None,
        }
    }

    fn publish(
        &mut self,
        stats: &Mutex<Vec<Option<Stats>>>,
        shared: &Shared,
        readings: &[Option<f64>],
        started: Instant,
    ) {
        let current_epoch = shared.reset_epoch.load(Ordering::Acquire);
        let reset = current_epoch != self.epoch;
        self.epoch = current_epoch;
        // The current value, minimum and maximum follow every sample, but a sample is only
        // added to the mean once the mean interval has passed (and straight after a reset)
        let update_mean = reset
            || self
                .last_mean_update
                .is_none_or(|at| at.elapsed() >= shared.mean_interval);
        if update_mean {
            self.last_mean_update = Some(started);
        }
        let mut stats = stats.lock().unwrap_or_else(PoisonError::into_inner);
        for (slot, reading) in stats.iter_mut().zip(readings) {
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
    let mut publisher = Publisher::new(shared);
    while !shared.stop.load(Ordering::Acquire) {
        let started = Instant::now();
        for ((file, sensor), reading) in files.iter().zip(&device.chip.sensors).zip(&mut readings) {
            *reading = file.as_ref().and_then(|file| {
                let len = file.read_at(&mut buf, 0).ok()?;
                hwmon::parse_reading(&buf[..len], sensor.kind)
            });
        }
        publisher.publish(&device.stats, shared, &readings, started);
        let sampling = Duration::from_millis(shared.interval_ms.load(Ordering::Relaxed));
        let fan = Duration::from_millis(shared.fan_interval_ms.load(Ordering::Relaxed));
        thread::park_timeout(
            device
                .interval(sampling, fan)
                .saturating_sub(started.elapsed()),
        );
    }
}

fn smu_loop(device: &SmuDevice, shared: &Shared) {
    let Some(mut reader) = smu::Reader::open(&device.root, device.layout, device.cores) else {
        return;
    };
    let mut publisher = Publisher::new(shared);
    while !shared.stop.load(Ordering::Acquire) {
        let started = Instant::now();
        let readings = reader.sample();
        publisher.publish(&device.stats, shared, &readings, started);
        let interval =
            Duration::from_millis(shared.interval_ms.load(Ordering::Relaxed)).max(SMU_MIN_INTERVAL);
        thread::park_timeout(interval.saturating_sub(started.elapsed()));
    }
}

fn air_loop(device: &AirDevice, shared: &Shared) {
    // Kept open between readings, and reopened after an error, so that it comes back after
    // the adapter is unplugged
    let mut sensor: Option<(PathBuf, Thermometer)> = None;
    let mut publisher = Publisher::new(shared);
    while !shared.stop.load(Ordering::Acquire) {
        let started = Instant::now();
        let port = device
            .state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .port
            .clone();
        // Close a port that is no longer wanted, which releases its lock
        if sensor.as_ref().map(|(open, _)| open) != port.as_ref() {
            sensor = None;
        }
        let Some(port) = port else {
            thread::park();
            continue;
        };
        let reading = match sensor.take() {
            Some(open) => Ok(open),
            None => Thermometer::open(&port).map(|thermometer| (port.clone(), thermometer)),
        }
        .and_then(|mut open| {
            let value = open.1.read()?;
            sensor = Some(open);
            Ok(value)
        });
        {
            let mut state = device.state.lock().unwrap_or_else(PoisonError::into_inner);
            // The setting changed during the reading, which now belongs to nothing
            if state.port.as_ref() != Some(&port) {
                continue;
            }
            match reading {
                Ok(value) => {
                    state.error = None;
                    publisher.publish(&device.stats, shared, &[Some(value)], started);
                }
                Err(error) => state.error = Some(error.to_string()),
            }
        }
        let interval =
            Duration::from_millis(shared.interval_ms.load(Ordering::Relaxed)).max(AIR_MIN_INTERVAL);
        thread::park_timeout(interval.saturating_sub(started.elapsed()));
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use crate::hwmon::fake::FakeRoot;
    use crate::testutil::TempDir;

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
    fn the_air_sensor_is_off_until_it_has_a_port() {
        let root = FakeRoot::new("air-sensor");
        let monitor = Monitor::start(root.path(), Duration::from_millis(100));
        assert!(monitor.air_reading().is_none());

        monitor.set_air_sensor(Some(root.path().join("no-such-port")));
        wait_for("the port error", || {
            monitor.air_reading().and_then(|air| air.error).is_some()
        });
        assert!(monitor.air_reading().unwrap().stats.is_none());

        monitor.set_air_sensor(None);
        assert!(monitor.air_reading().is_none());
    }

    #[test]
    fn a_device_with_a_fan_is_read_at_the_fan_interval() {
        let root = FakeRoot::new("fan-interval");
        root.add_chip("hwmon0", "nct6798", &[("fan2", None, "1024")]);
        root.add_chip("hwmon1", "k10temp", &[("temp1", Some("Tctl"), "54625")]);
        root.add_chip("hwmon2", "asusec", &[("fan1", Some("VRM HS"), "1309")]);
        let monitor = Monitor::start(root.path(), Duration::from_millis(100));
        let by_group = |group| {
            monitor
                .devices
                .iter()
                .find(|device| device.group == group)
                .unwrap()
        };
        let sampling = Duration::from_millis(100);
        let fan = Duration::from_secs(5);
        assert_eq!(by_group(Group::Fans).interval(sampling, fan), fan);
        assert_eq!(by_group(Group::Cpu).interval(sampling, fan), sampling);
        // The motherboard's embedded controller is cheap, so its fans do not slow it
        assert_eq!(
            by_group(Group::Motherboard).interval(sampling, fan),
            sampling
        );
        // A sampling interval slower than the fan interval is kept
        let slow = Duration::from_secs(10);
        assert_eq!(by_group(Group::Fans).interval(slow, fan), slow);
        // The fan interval can be as fast as the sampling interval allows
        let one = Duration::from_secs(1);
        assert_eq!(by_group(Group::Fans).interval(sampling, one), one);
    }

    #[test]
    fn groups_coolant_vrm_and_fans_by_chip_and_label() {
        let root = FakeRoot::new("groups");
        root.add_chip(
            "hwmon0",
            "nct6798",
            &[("fan2", None, "1024"), ("temp1", Some("SYSTIN"), "45000")],
        );
        root.add_chip(
            "hwmon1",
            "asusec",
            &[
                ("temp1", Some("Chipset"), "67000"),
                ("temp3", Some("VRM"), "51000"),
                ("fan1", Some("VRM HS"), "1247"),
                ("fan2", Some("Chipset"), "2282"),
            ],
        );
        root.add_chip(
            "hwmon2",
            "kraken2",
            &[
                ("temp1", Some("Coolant"), "40700"),
                ("fan2", Some("Pump"), "2253"),
            ],
        );
        root.add_chip("hwmon3", "k10temp", &[("temp1", Some("Tctl"), "54625")]);
        let monitor = Monitor::start(root.path(), Duration::from_millis(50));
        let summary: Vec<(Group, String, Vec<String>)> = monitor
            .devices()
            .into_iter()
            .map(|device| {
                (
                    device.group,
                    device.chip,
                    device.sensors.into_iter().map(|s| s.label).collect(),
                )
            })
            .collect();
        assert_eq!(
            summary,
            [
                (Group::Cpu, "k10temp".to_owned(), vec!["Tctl".to_owned()]),
                (
                    Group::LiquidCooling,
                    "kraken2".to_owned(),
                    vec!["Coolant".to_owned(), "Pump".to_owned()]
                ),
                (
                    Group::Motherboard,
                    "asusec".to_owned(),
                    ["Chipset", "VRM", "VRM HS fan", "Chipset fan"]
                        .map(str::to_owned)
                        .to_vec()
                ),
                (Group::Fans, "nct6798".to_owned(), vec!["fan2".to_owned()]),
            ]
        );
    }

    fn fake_smu(test: &str, version: u32, ppt: f32) -> TempDir {
        let dir = TempDir::new(test);
        dir.write("pm_table_version", version.to_le_bytes());
        dir.write("pm_table_size", 2288u64.to_le_bytes());
        let mut table = vec![0u8; 2288];
        table[0x000..0x004].copy_from_slice(&180.0f32.to_le_bytes());
        table[0x004..0x008].copy_from_slice(&ppt.to_le_bytes());
        dir.write("pm_table", table);
        dir
    }

    #[test]
    fn reads_the_smu_table_and_resets_its_statistics() {
        let hwmon = FakeRoot::new("smu-hwmon");
        let driver = fake_smu("smu-driver", 0x0038_0805, 42.0);
        let monitor = Monitor::start_with_smu(
            hwmon.path(),
            driver.path(),
            Path::new("/nonexistent/cpu"),
            Duration::from_millis(100),
        );
        assert!(matches!(monitor.smu_status(), smu::Status::Supported(_)));
        wait_for("the first SMU reading", || {
            monitor.smu_stats(Metric::Ppt).is_some()
        });
        assert_eq!(monitor.smu_stats(Metric::PptLimit).unwrap().current, 180.0);
        assert_eq!(monitor.smu_stats(Metric::Ppt).unwrap().current, 42.0);
        // A metric the layout has but the table holds as 0 still reads; none are invented
        assert_eq!(monitor.smu_stats(Metric::Tdc).unwrap().current, 0.0);
        let mut table = vec![0u8; 2288];
        table[0x004..0x008].copy_from_slice(&90.0f32.to_le_bytes());
        driver.write("pm_table", table);
        wait_for("the new maximum", || {
            monitor
                .smu_stats(Metric::Ppt)
                .is_some_and(|s| s.max == 90.0)
        });
        monitor.reset();
        wait_for("the reset", || {
            monitor
                .smu_stats(Metric::Ppt)
                .is_some_and(|s| s.min == 90.0 && s.count == 1)
        });
    }

    fn fake_cpus(test: &str, khz: &[u32]) -> TempDir {
        let dir = TempDir::new(test);
        for (cpu, khz) in khz.iter().enumerate() {
            dir.write(&format!("cpu{cpu}/topology/core_id"), format!("{cpu}\n"));
            dir.write(
                &format!("cpu{cpu}/cpufreq/cpuinfo_avg_freq"),
                format!("{khz}\n"),
            );
        }
        dir
    }

    #[test]
    fn the_clocks_come_from_the_smu_when_it_has_them() {
        let hwmon = FakeRoot::new("clock-smu-hwmon");
        let driver = TempDir::new("clock-smu-driver");
        driver.write("pm_table_version", 0x0038_0805u32.to_le_bytes());
        driver.write("pm_table_size", 2288u64.to_le_bytes());
        let mut table = vec![0u8; 2288];
        table[0x430 + 4..0x430 + 8].copy_from_slice(&4.8f32.to_le_bytes());
        // Core 1 is awake, so its clock is not zeroed
        table[0x470 + 4..0x470 + 8].copy_from_slice(&50.0f32.to_le_bytes());
        driver.write("pm_table", table);
        let cpus = fake_cpus("clock-smu-cpus", &[1_000_000, 2_000_000]);
        let monitor = Monitor::start_with_smu(
            hwmon.path(),
            driver.path(),
            cpus.path(),
            Duration::from_millis(100),
        );
        assert_eq!(monitor.clock_source(), Some(ClockSource::Smu));
        assert_eq!(monitor.cores().len(), 2);
        wait_for("the SMU clocks", || {
            monitor.clock_stats().get(1).is_some_and(Option::is_some)
        });
        // Core 1 is slot 1 of the table, in MHz; the kernel's 2000 MHz is not used
        let clocks = monitor.clock_stats();
        assert!((clocks[1].unwrap().current - 4800.0).abs() < 0.01);
        assert_eq!(monitor.smu_core_stats(CoreMetric::Power).len(), 2);
    }

    #[test]
    fn the_clocks_fall_back_to_the_kernel_without_the_smu() {
        let hwmon = FakeRoot::new("clock-kernel-hwmon");
        let cpus = fake_cpus("clock-kernel-cpus", &[4_530_625, 3_878_482]);
        let monitor = Monitor::start_with_smu(
            hwmon.path(),
            Path::new("/nonexistent/ryzen_smu"),
            cpus.path(),
            Duration::from_millis(100),
        );
        assert_eq!(monitor.clock_source(), Some(ClockSource::Kernel));
        wait_for("the kernel clocks", || {
            monitor.clock_stats().iter().all(Option::is_some)
        });
        let clocks = monitor.clock_stats();
        assert!((clocks[0].unwrap().current - 4530.625).abs() < 1e-6);
        assert!((clocks[1].unwrap().current - 3878.482).abs() < 1e-6);
        // The per-core PM table values need the SMU
        assert!(monitor.smu_core_stats(CoreMetric::Power).is_empty());
    }

    #[test]
    fn no_clock_source_without_cores() {
        let hwmon = FakeRoot::new("clock-none-hwmon");
        let monitor = Monitor::start_with_smu(
            hwmon.path(),
            Path::new("/nonexistent/ryzen_smu"),
            Path::new("/nonexistent/cpu"),
            Duration::from_millis(100),
        );
        assert_eq!(monitor.clock_source(), None);
        assert!(monitor.clock_stats().is_empty());
    }

    #[test]
    fn an_unknown_smu_table_version_gives_no_values() {
        let hwmon = FakeRoot::new("smu-unknown-hwmon");
        let driver = fake_smu("smu-unknown-driver", 0x0054_0004, 42.0);
        let monitor = Monitor::start_with_smu(
            hwmon.path(),
            driver.path(),
            Path::new("/nonexistent/cpu"),
            Duration::from_millis(100),
        );
        assert!(matches!(
            monitor.smu_status(),
            smu::Status::Unsupported {
                version: 0x0054_0004,
                ..
            }
        ));
        thread::sleep(Duration::from_millis(200));
        assert!(monitor.smu_stats(Metric::Ppt).is_none());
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
