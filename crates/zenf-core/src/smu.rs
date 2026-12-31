//! Values read from the `ryzen_smu` driver's PM table.
//!
//! The driver exposes the table as a binary sysfs file whose layout depends on the table
//! version, so a value is only read for versions whose layout is known (see the plan).
//! Reading the file is allowed for any user, and each read makes the driver refresh the table.
use std::fs::{self, File};
use std::os::unix::fs::FileExt;
use std::path::Path;

use crate::hwmon::Kind;

pub const SMU_ROOT: &str = "/sys/kernel/ryzen_smu_drv";

/// A value the app reads from the PM table
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Metric {
    PptLimit,
    Ppt,
    TdcLimit,
    Tdc,
    EdcLimit,
    Edc,
    SocPower,
    /// The SoC voltage the firmware asks for
    SocVoltageSet,
    /// The SoC voltage as measured
    SocVoltage,
    VddgIod,
    VddgCcd,
    Vddp,
    Vddm,
    Fclk,
    Uclk,
    Memclk,
}

impl Metric {
    pub fn label(self) -> &'static str {
        match self {
            Metric::PptLimit => "PPT limit",
            Metric::Ppt => "PPT",
            Metric::TdcLimit => "TDC limit",
            Metric::Tdc => "TDC",
            Metric::EdcLimit => "EDC limit",
            Metric::Edc => "EDC",
            Metric::SocPower => "SOC power",
            Metric::SocVoltageSet => "SOC request",
            Metric::SocVoltage => "SOC actual",
            Metric::VddgIod => "VDDG IOD",
            Metric::VddgCcd => "VDDG CCD",
            Metric::Vddp => "VDDP",
            Metric::Vddm => "VDDM",
            Metric::Fclk => "FCLK",
            Metric::Uclk => "UCLK",
            Metric::Memclk => "MEMCLK",
        }
    }

    pub fn unit(self) -> &'static str {
        match self {
            Metric::PptLimit | Metric::Ppt | Metric::SocPower => "W",
            Metric::TdcLimit | Metric::Tdc | Metric::EdcLimit | Metric::Edc => "A",
            Metric::SocVoltageSet
            | Metric::SocVoltage
            | Metric::VddgIod
            | Metric::VddgCcd
            | Metric::Vddp
            | Metric::Vddm => "V",
            Metric::Fclk | Metric::Uclk | Metric::Memclk => "MHz",
        }
    }
    /// How many decimals to show for a value of this metric
    pub fn decimals(self) -> usize {
        match self.unit() {
            "V" => Kind::Voltage.decimals(),
            "MHz" => Kind::Frequency.decimals(),
            _ => 1,
        }
    }
}

/// A value the table has for every core
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CoreMetric {
    /// The effective clock: averaged over sleep, so idle cores read near 0
    Clock,
    /// The clock requested by the firmware, which can differ from the effective clock
    RequestedClock,
    Power,
    Voltage,
    /// The share of time the core is awake (C-state C0)
    Active,
    /// The share of time in light sleep (CC1)
    Idle,
    /// The share of time in deep sleep (CC6)
    Sleep,
}

/// The share of time a core spent in each C-state, in %, as the hardware reports it
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CoreResidency {
    pub active: f64,
    pub idle: f64,
    pub sleep: f64,
}

/// The C-state a core spent most of its time in
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CoreState {
    Active,
    Idle,
    Sleep,
}

impl CoreResidency {
    /// The state with the largest share. A tie goes to the more awake state.
    pub fn dominant(self) -> CoreState {
        if self.active >= self.idle && self.active >= self.sleep {
            CoreState::Active
        } else if self.idle >= self.sleep {
            CoreState::Idle
        } else {
            CoreState::Sleep
        }
    }
}

impl CoreMetric {
    pub fn kind(self) -> Kind {
        match self {
            CoreMetric::Clock | CoreMetric::RequestedClock => Kind::Frequency,
            CoreMetric::Power => Kind::Power,
            CoreMetric::Voltage => Kind::Voltage,
            CoreMetric::Active | CoreMetric::Idle | CoreMetric::Sleep => Kind::Percent,
        }
    }

    /// The factor from the `f32` in the table to the unit of [`CoreMetric::kind`]
    /// (the table holds clocks in GHz)
    fn scale(self) -> f64 {
        match self {
            CoreMetric::Clock | CoreMetric::RequestedClock => 1000.0,
            CoreMetric::Power
            | CoreMetric::Voltage
            | CoreMetric::Active
            | CoreMetric::Idle
            | CoreMetric::Sleep => 1.0,
        }
    }

    /// Values above this, in the unit of [`CoreMetric::kind`], are not trusted
    fn plausible_max(self) -> f64 {
        match self {
            CoreMetric::Clock | CoreMetric::RequestedClock => 10_000.0,
            CoreMetric::Power => 500.0,
            CoreMetric::Voltage => 3.0,
            // Rounding can take a share just over 100
            CoreMetric::Active | CoreMetric::Idle | CoreMetric::Sleep => 101.0,
        }
    }
}

/// Where the metrics are in the PM table of one table version. Layouts are derived from our
/// own idle and load dumps (see the plan). The SoC, VDDG, VDDP, VDDM and clock offsets were
/// found with the `ryzen_monitor` project's table and then checked on the 5950X (see the
/// plan). No code from it is used.
///
/// The EDC field (`0x024`) is the limit most of the time, so it is not shown as it is: see
/// [`edc_estimate`].
#[derive(Debug)]
pub struct Layout {
    pub version: u32,
    pub name: &'static str,
    /// The size the driver reports in `pm_table_size`. A different size means another table.
    pub table_size: usize,
    /// Metric and byte offset of its little-endian `f32`
    pub fields: &'static [(Metric, usize)],
    /// Metric and byte offset of the first slot of each per-core array of `f32`
    pub core_fields: &'static [(CoreMetric, usize)],
    /// Offset of the per-core C0 residency array (% of time awake), one `f32` per core slot
    pub c0_offset: usize,
    /// The number of core slots in the per-core arrays
    pub core_slots: usize,
}

/// Vermeer (Ryzen 5000), from the 5950X dumps
const VERMEER: Layout = Layout {
    version: 0x0038_0805,
    name: "Vermeer",
    table_size: 2288,
    fields: &[
        (Metric::PptLimit, 0x000),
        (Metric::Ppt, 0x004),
        (Metric::TdcLimit, 0x008),
        (Metric::Tdc, 0x00C),
        (Metric::EdcLimit, 0x020),
        (Metric::Edc, 0x024),
        (Metric::SocPower, 0x064),
        (Metric::SocVoltageSet, 0x0B0),
        (Metric::SocVoltage, 0x0B4),
        (Metric::VddgIod, 0x228),
        (Metric::VddgCcd, 0x22C),
        (Metric::Vddp, 0x224),
        (Metric::Vddm, 0x220),
        (Metric::Fclk, 0x0C0),
        (Metric::Uclk, 0x0C8),
        (Metric::Memclk, 0x0CC),
    ],
    core_fields: &[
        (CoreMetric::Clock, 0x430),
        (CoreMetric::RequestedClock, 0x3F0),
        (CoreMetric::Power, 0x2B0),
        (CoreMetric::Voltage, 0x2F0),
        (CoreMetric::Active, 0x470),
        (CoreMetric::Idle, 0x4B0),
        (CoreMetric::Sleep, 0x4F0),
    ],
    c0_offset: 0x470,
    core_slots: 16,
};

impl Layout {
    /// The number of values in a sample: the scalar fields, then the slots of each core array
    pub fn value_count(&self) -> usize {
        self.fields.len() + self.core_fields.len() * self.core_slots
    }

    /// The position of a core's value in a sample
    pub fn core_index(&self, metric: CoreMetric, core: usize) -> Option<usize> {
        let array = self.core_fields.iter().position(|(m, _)| *m == metric)?;
        (core < self.core_slots).then_some(self.fields.len() + array * self.core_slots + core)
    }
}

/// The table versions with a known layout
pub const LAYOUTS: &[&Layout] = &[&VERMEER];

/// What the driver offers on this machine
#[derive(Debug)]
pub enum Status {
    /// The driver is not loaded, or its files cannot be read
    Missing,
    /// The driver is loaded but the table has no known layout. Nothing is guessed.
    Unsupported {
        version: u32,
        size: Option<u64>,
    },
    Supported(&'static Layout),
}

/// Check the driver in `root` (normally [`SMU_ROOT`]) and pick the layout for its table
pub fn detect(root: &Path) -> Status {
    let Some(version) = read_version(root) else {
        return Status::Missing;
    };
    let size = fs::read(root.join("pm_table_size"))
        .ok()
        .and_then(|bytes| parse_size(&bytes));
    match LAYOUTS.iter().find(|layout| layout.version == version) {
        Some(layout) if size == Some(layout.table_size as u64) => Status::Supported(layout),
        _ => Status::Unsupported { version, size },
    }
}

fn read_version(root: &Path) -> Option<u32> {
    let bytes = fs::read(root.join("pm_table_version")).ok()?;
    Some(u32::from_le_bytes(bytes.get(..4)?.try_into().ok()?))
}

/// `pm_table_size` is a little-endian integer of 4 or 8 bytes
fn parse_size(bytes: &[u8]) -> Option<u64> {
    match bytes.len() {
        4 => Some(u64::from(u32::from_le_bytes(bytes.try_into().ok()?))),
        8 => Some(u64::from_le_bytes(bytes.try_into().ok()?)),
        _ => None,
    }
}

/// One table read per sample; each value covers about 1 ms.
const SAMPLE_READS: usize = 1;
/// Values above this are not trusted (the PPT limit reads 4096 when the BIOS sets none)
const PLAUSIBLE_MAX: f64 = 5000.0;

/// Reads the PM table through one open file
pub struct Reader {
    file: File,
    buf: Vec<u8>,
    layout: &'static Layout,
    /// The CPU's physical cores, which fill the first core slots
    cores: usize,
}

impl Reader {
    pub fn open(root: &Path, layout: &'static Layout, cores: usize) -> Option<Self> {
        Some(Self {
            cores: cores.clamp(1, layout.core_slots),
            file: File::open(root.join("pm_table")).ok()?,
            buf: vec![0; layout.table_size],
            layout,
        })
    }

    /// Replace the EDC field in `values` with its estimate: the field scaled by the cores'
    /// C0 residency, and not below the TDC. Without both, the EDC is `None`.
    fn apply_edc_estimate(&self, table: &[u8], values: &mut [Option<f64>]) {
        let index = |wanted| {
            self.layout
                .fields
                .iter()
                .position(|(metric, _)| *metric == wanted)
        };
        let (Some(edc), Some(tdc)) = (index(Metric::Edc), index(Metric::Tdc)) else {
            return;
        };
        values[edc] = values[edc]
            .and_then(|field| edc_estimate(table, self.layout, self.cores, field))
            .zip(values[tdc])
            .map(|(estimate, tdc)| estimate.max(tdc));
    }

    /// One averaged sample: a value per entry of the layout's fields, `None` when the table
    /// could not be read or the value is not plausible
    pub fn sample(&mut self) -> Vec<Option<f64>> {
        let mut sums = vec![(0.0, 0u32); self.layout.value_count()];
        for _ in 0..SAMPLE_READS {
            let Ok(len) = self.file.read_at(&mut self.buf, 0) else {
                continue;
            };
            let table = &self.buf[..len];
            let mut values = parse_table(table, self.layout.fields);
            self.apply_edc_estimate(table, &mut values);
            let mut core_values = parse_core_arrays(table, self.layout);
            zero_clock_when_inactive(&mut core_values, self.layout);
            values.extend(core_values);
            for (sum, value) in sums.iter_mut().zip(values) {
                if let Some(value) = value {
                    sum.0 += value;
                    sum.1 += 1;
                }
            }
        }
        sums.into_iter()
            .map(|(sum, count)| (count > 0).then(|| sum / f64::from(count)))
            .collect()
    }
}

/// An estimate of the EDC in use. The table has no measured EDC: its field (`0x024`) is the
/// limit most of the time. It is scaled by the average C0 residency of the cores, and the
/// caller keeps it at or above the TDC. This is the estimate the `monitor_cpu.py` script of
/// the `ryzen_smu` project reports, so the two agree. It is an estimate, not a measurement.
fn edc_estimate(table: &[u8], layout: &Layout, cores: usize, field: f64) -> Option<f64> {
    let mut total = 0.0;
    for core in 0..cores {
        let offset = layout.c0_offset + 4 * core;
        let bytes: [u8; 4] = table.get(offset..offset + 4)?.try_into().ok()?;
        let c0 = f64::from(f32::from_le_bytes(bytes));
        if !(0.0..=100.0).contains(&c0) {
            return None;
        }
        total += c0;
    }
    Some(field * total / cores as f64 / 100.0)
}

/// The per-core arrays of a table, in the unit of each metric: slot by slot, array by array.
/// A value is `None` when it lies outside the table, is not finite or is implausible.
fn parse_core_arrays(table: &[u8], layout: &Layout) -> Vec<Option<f64>> {
    let mut values = Vec::with_capacity(layout.core_fields.len() * layout.core_slots);
    for &(metric, base) in layout.core_fields {
        for slot in 0..layout.core_slots {
            let offset = base + 4 * slot;
            values.push(
                table
                    .get(offset..offset + 4)
                    .and_then(|bytes| bytes.try_into().ok())
                    .map(|bytes: [u8; 4]| f64::from(f32::from_le_bytes(bytes)) * metric.scale())
                    .filter(|value| (0.0..=metric.plausible_max()).contains(value)),
            );
        }
    }
    values
}

/// Keep the effective clock at 0 only when the same table sample reports no C0 residency.
fn zero_clock_when_inactive(values: &mut [Option<f64>], layout: &Layout) {
    let array_index = |metric| {
        layout
            .core_fields
            .iter()
            .position(|(field, _)| *field == metric)
    };
    let (Some(clock_array), Some(active_array)) = (
        array_index(CoreMetric::Clock),
        array_index(CoreMetric::Active),
    ) else {
        return;
    };

    for core in 0..layout.core_slots {
        let clock = clock_array * layout.core_slots + core;
        let active = active_array * layout.core_slots + core;
        if values.get(active).copied().flatten() == Some(0.0)
            && let Some(clock) = values.get_mut(clock)
        {
            *clock = Some(0.0);
        }
    }
}

/// The values of `fields` in a table. A value is `None` when it lies outside the table, is
/// not finite or is implausible.
fn parse_table(table: &[u8], fields: &[(Metric, usize)]) -> Vec<Option<f64>> {
    fields
        .iter()
        .map(|&(_, offset)| {
            let bytes: [u8; 4] = table.get(offset..offset + 4)?.try_into().ok()?;
            let value = f64::from(f32::from_le_bytes(bytes));
            (0.0..=PLAUSIBLE_MAX).contains(&value).then_some(value)
        })
        .collect()
}

/// PM table versions whose thermal limit offset is known, from the Vermeer dumps in the plan
const THERMAL_LIMIT_OFFSETS: &[(u32, usize)] = &[(0x0038_0805, 0x010)];

/// The CPU's thermal limit in °C from the `ryzen_smu` PM table, if the driver is loaded
/// and the table version is known
pub fn cpu_thermal_limit() -> Option<f64> {
    thermal_limit_from(Path::new(SMU_ROOT))
}

/// Like [`cpu_thermal_limit`], reading from an explicit driver directory
pub fn thermal_limit_from(root: &Path) -> Option<f64> {
    let version = fs::read(root.join("pm_table_version")).ok()?;
    let version = u32::from_le_bytes(version.get(..4)?.try_into().ok()?);
    let (_, offset) = THERMAL_LIMIT_OFFSETS
        .iter()
        .find(|(known, _)| *known == version)?;
    let table = fs::read(root.join("pm_table")).ok()?;
    parse_limit(&table, *offset)
}

/// A plausible limit is a finite float between 50 and 125 °C, anything else is not trusted
fn parse_limit(table: &[u8], offset: usize) -> Option<f64> {
    let bytes: [u8; 4] = table.get(offset..offset + 4)?.try_into().ok()?;
    let value = f32::from_le_bytes(bytes);
    (50.0..=125.0).contains(&value).then_some(f64::from(value))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::TempDir;

    #[test]
    fn reads_the_limit_from_a_known_table_version() {
        let mut table = vec![0u8; 64];
        table[0x10..0x14].copy_from_slice(&90.0f32.to_le_bytes());
        assert_eq!(parse_limit(&table, 0x10), Some(90.0));
    }

    #[test]
    fn rejects_implausible_limits_and_short_tables() {
        let mut table = vec![0u8; 64];
        assert_eq!(parse_limit(&table, 0x10), None);
        table[0x10..0x14].copy_from_slice(&f32::NAN.to_le_bytes());
        assert_eq!(parse_limit(&table, 0x10), None);
        table[0x10..0x14].copy_from_slice(&4096.0f32.to_le_bytes());
        assert_eq!(parse_limit(&table, 0x10), None);
        assert_eq!(parse_limit(&table[..8], 0x10), None);
    }

    #[test]
    fn unknown_table_versions_and_a_missing_driver_give_no_limit() {
        let dir = TempDir::new("smu-limit");
        dir.write("pm_table_version", 0x0054_0004u32.to_le_bytes());
        dir.write("pm_table", vec![0u8; 64]);
        assert_eq!(thermal_limit_from(dir.path()), None);
        let mut table = vec![0u8; 64];
        table[0x10..0x14].copy_from_slice(&90.0f32.to_le_bytes());
        dir.write("pm_table_version", 0x0038_0805u32.to_le_bytes());
        dir.write("pm_table", table);
        assert_eq!(thermal_limit_from(dir.path()), Some(90.0));
        assert_eq!(
            thermal_limit_from(Path::new("/nonexistent/ryzen_smu")),
            None
        );
    }

    fn vermeer_table() -> Vec<u8> {
        let mut table = vec![0u8; 2288];
        for (offset, value) in [
            (0x000, 180.0f32),
            (0x004, 42.5),
            (0x008, 150.0),
            (0x00C, 11.5),
            (0x020, 120.0),
            (0x024, 118.0),
            (0x064, 19.0),
            (0x0B0, 1.1),
            (0x0B4, 1.08),
            (0x228, 1.05),
            (0x22C, 1.0),
            (0x224, 0.95),
            (0x220, 0.95),
            (0x0C0, 1867.0),
            (0x0C8, 1867.0),
            (0x0CC, 1867.0),
        ] {
            table[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
        }
        table
    }

    fn fake_driver(test: &str, version: u32, size: u64, table: Vec<u8>) -> TempDir {
        let dir = TempDir::new(test);
        dir.write("pm_table_version", version.to_le_bytes());
        dir.write("pm_table_size", size.to_le_bytes());
        dir.write("pm_table", table);
        dir
    }

    #[test]
    fn parses_the_vermeer_fields() {
        let values = parse_table(&vermeer_table(), VERMEER.fields);
        assert_eq!(
            values[..6],
            [
                Some(180.0),
                Some(42.5),
                Some(150.0),
                Some(11.5),
                Some(120.0),
                Some(118.0)
            ]
        );
    }

    #[test]
    fn implausible_values_and_short_tables_give_none() {
        let mut table = vermeer_table();
        table[0x004..0x008].copy_from_slice(&f32::NAN.to_le_bytes());
        table[0x00C..0x010].copy_from_slice(&(-1.0f32).to_le_bytes());
        table[0x020..0x024].copy_from_slice(&1.0e9f32.to_le_bytes());
        let values = parse_table(&table, VERMEER.fields);
        assert_eq!(values[0], Some(180.0));
        assert_eq!(values[1], None);
        assert_eq!(values[3], None);
        assert_eq!(values[4], None);
        assert_eq!(parse_table(&table[..0x00C], VERMEER.fields)[3], None);
    }

    #[test]
    fn detects_the_driver_state() {
        let dir = fake_driver("smu-detect", 0x0038_0805, 2288, vermeer_table());
        assert!(
            matches!(detect(dir.path()), Status::Supported(layout) if layout.name == "Vermeer")
        );
        // A known version with another size is a different table
        let dir = fake_driver("smu-size", 0x0038_0805, 1000, vermeer_table());
        assert!(matches!(
            detect(dir.path()),
            Status::Unsupported {
                version: 0x0038_0805,
                size: Some(1000)
            }
        ));
        let dir = fake_driver("smu-unknown", 0x0054_0004, 2288, vermeer_table());
        assert!(matches!(detect(dir.path()), Status::Unsupported { .. }));
        assert!(matches!(
            detect(Path::new("/nonexistent/ryzen_smu")),
            Status::Missing
        ));
    }

    #[test]
    fn reads_the_per_core_arrays_in_their_units() {
        let mut table = vermeer_table();
        let mut set = |offset: usize, value: f32| {
            table[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
        };
        set(0x430 + 4 * 7, 4.8); // GHz in the table, MHz out
        set(0x3F0 + 4 * 7, 5.0); // requested GHz
        set(0x2B0 + 4 * 7, 11.7);
        set(0x2F0 + 4 * 7, 1.35);
        set(0x2F0 + 4 * 8, 9.0); // implausible voltage
        let values = parse_core_arrays(&table, &VERMEER);
        let index = |metric, core| VERMEER.core_index(metric, core).unwrap() - VERMEER.fields.len();
        assert_eq!(values.len(), 112);
        assert!((values[index(CoreMetric::Clock, 7)].unwrap() - 4800.0).abs() < 0.01);
        assert!((values[index(CoreMetric::RequestedClock, 7)].unwrap() - 5000.0).abs() < 0.01);
        assert!((values[index(CoreMetric::Power, 7)].unwrap() - 11.7).abs() < 1e-4);
        assert!((values[index(CoreMetric::Voltage, 7)].unwrap() - 1.35).abs() < 1e-4);
        assert_eq!(values[index(CoreMetric::Voltage, 8)], None);
        assert_eq!(VERMEER.core_index(CoreMetric::Clock, 16), None);
        assert_eq!(VERMEER.value_count(), VERMEER.fields.len() + 112);
    }

    #[test]
    fn effective_clock_is_zeroed_only_for_a_zero_c0_sample() {
        let mut table = vermeer_table();
        let set = |table: &mut [u8], offset: usize, value: f32| {
            table[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
        };
        set(&mut table, 0x430, 4.8);
        set(&mut table, 0x470, 0.0);
        set(&mut table, 0x430 + 4, 4.8);
        set(&mut table, 0x470 + 4, 0.01);

        let mut values = parse_core_arrays(&table, &VERMEER);
        zero_clock_when_inactive(&mut values, &VERMEER);
        let index = |metric, core| VERMEER.core_index(metric, core).unwrap() - VERMEER.fields.len();

        assert_eq!(values[index(CoreMetric::Clock, 0)], Some(0.0));
        assert!((values[index(CoreMetric::Clock, 1)].unwrap() - 4800.0).abs() < 0.01);
    }

    #[test]
    fn sample_reports_effective_and_requested_clocks_from_one_table_snapshot() {
        let mut table = vermeer_table();
        let set = |table: &mut [u8], offset: usize, value: f32| {
            table[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
        };
        set(&mut table, 0x430, 4.8);
        set(&mut table, 0x470, 0.0);
        set(&mut table, 0x3F0, 5.0);
        set(&mut table, 0x430 + 4, 4.6);
        set(&mut table, 0x470 + 4, 0.01);
        set(&mut table, 0x3F0 + 4, 4.9);

        let dir = fake_driver("smu-clock-sample", 0x0038_0805, 2288, table);
        let sample = Reader::open(dir.path(), &VERMEER, 16).unwrap().sample();
        let value = |metric, core| sample[VERMEER.core_index(metric, core).unwrap()];

        assert_eq!(value(CoreMetric::Clock, 0), Some(0.0));
        assert_eq!(value(CoreMetric::RequestedClock, 0), Some(5000.0));
        assert!((value(CoreMetric::Clock, 1).unwrap() - 4600.0).abs() < 0.01);
        assert!((value(CoreMetric::RequestedClock, 1).unwrap() - 4900.0).abs() < 0.01);
    }

    #[test]
    fn a_sample_reads_the_table() {
        let dir = fake_driver("smu-sample", 0x0038_0805, 2288, vermeer_table());
        let mut reader = Reader::open(dir.path(), &VERMEER, 16).unwrap();
        let sample = reader.sample();
        assert_eq!(sample[1], Some(42.5));
        assert_eq!(sample[4], Some(120.0));
    }

    #[test]
    fn the_edc_is_the_field_scaled_by_c0_and_not_below_the_tdc() {
        let mut table = vermeer_table();
        // 4 cores at 50% C0 and the rest asleep: 12.5% on average over 16 slots
        for core in 0..4 {
            let offset = VERMEER.c0_offset + 4 * core;
            table[offset..offset + 4].copy_from_slice(&50.0f32.to_le_bytes());
        }
        let dir = fake_driver("smu-edc", 0x0038_0805, 2288, table.clone());
        let edc = |cores| Reader::open(dir.path(), &VERMEER, cores).unwrap().sample()[5];
        // 118 A field x 12.5% = 14.75 A, which is above the 11.5 A TDC
        assert!((edc(16).unwrap() - 14.75).abs() < 1e-4);
        // Over the 4 busy cores of a 4-core part the average is 50%
        assert!((edc(4).unwrap() - 59.0).abs() < 1e-4);
        // Never below the TDC
        table[0x00C..0x010].copy_from_slice(&30.0f32.to_le_bytes());
        let dir = fake_driver("smu-edc-floor", 0x0038_0805, 2288, table);
        let sample = Reader::open(dir.path(), &VERMEER, 16).unwrap().sample();
        assert_eq!(sample[5], Some(30.0));
    }

    #[test]
    fn a_sample_has_the_voltages_and_clocks() {
        let dir = fake_driver("smu-voltages", 0x0038_0805, 2288, vermeer_table());
        let sample = Reader::open(dir.path(), &VERMEER, 16).unwrap().sample();
        let value = |wanted| {
            let index = VERMEER.fields.iter().position(|(m, _)| *m == wanted);
            sample[index.unwrap()].unwrap()
        };
        for (metric, expected) in [
            (Metric::SocPower, 19.0),
            (Metric::SocVoltageSet, 1.1),
            (Metric::SocVoltage, 1.08),
            (Metric::VddgIod, 1.05),
            (Metric::VddgCcd, 1.0),
            (Metric::Vddp, 0.95),
            (Metric::Vddm, 0.95),
            (Metric::Fclk, 1867.0),
            (Metric::Uclk, 1867.0),
            (Metric::Memclk, 1867.0),
        ] {
            assert!((value(metric) - expected).abs() < 1e-3, "{metric:?}");
        }
    }

    #[test]
    fn the_dominant_state_has_the_largest_share() {
        let state = |active, idle, sleep| {
            CoreResidency {
                active,
                idle,
                sleep,
            }
            .dominant()
        };
        assert_eq!(state(60.0, 30.0, 10.0), CoreState::Active);
        assert_eq!(state(14.0, 86.0, 0.0), CoreState::Idle);
        assert_eq!(state(1.0, 7.0, 92.0), CoreState::Sleep);
        // Ties go to the more awake state
        assert_eq!(state(50.0, 50.0, 0.0), CoreState::Active);
        assert_eq!(state(0.0, 50.0, 50.0), CoreState::Idle);
    }

    #[test]
    fn parses_both_size_widths() {
        assert_eq!(parse_size(&2288u32.to_le_bytes()), Some(2288));
        assert_eq!(parse_size(&2288u64.to_le_bytes()), Some(2288));
        assert_eq!(parse_size(b"22"), None);
    }
}
