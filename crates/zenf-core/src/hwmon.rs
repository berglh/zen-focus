//! Discovery of `hwmon` chips and their sensors in sysfs.
//!
//! The hwmon numbering (`hwmon2`) changes between boots, so chips are found by the name
//! in their `name` file. Reference: <https://www.kernel.org/doc/Documentation/hwmon/sysfs-interface>

use std::fs;
use std::path::{Path, PathBuf};

pub const DEFAULT_ROOT: &str = "/sys/class/hwmon";

/// The kind of a sensor, which gives its unit and how its raw reading is converted
///
/// Only [`Kind::ALL`] are found in hwmon. The others describe values from other sources
/// (cpufreq and the PM table), so one table can show any of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Temperature,
    Fan,
    /// A clock in MHz. A cpufreq file holds kHz.
    Frequency,
    /// Power in W
    Power,
    /// Voltage in V
    Voltage,
    /// A share of time in %
    Percent,
}

impl Kind {
    /// The kinds found in hwmon, in the order sensors are listed for a chip
    pub const ALL: [Kind; 2] = [Kind::Temperature, Kind::Fan];

    /// The sysfs file name prefix, for example `temp` in `temp1_input`
    fn prefix(self) -> &'static str {
        match self {
            Kind::Temperature => "temp",
            Kind::Fan => "fan",
            Kind::Frequency | Kind::Power | Kind::Voltage | Kind::Percent => "",
        }
    }

    /// The divisor that converts the raw sysfs integer to the unit
    fn divisor(self) -> f64 {
        match self {
            Kind::Temperature | Kind::Frequency => 1000.0,
            Kind::Fan | Kind::Power | Kind::Voltage | Kind::Percent => 1.0,
        }
    }

    pub fn unit(self) -> &'static str {
        match self {
            Kind::Temperature => "°C",
            Kind::Fan => "RPM",
            Kind::Frequency => "MHz",
            Kind::Power => "W",
            Kind::Voltage => "V",
            Kind::Percent => "%",
        }
    }

    /// How many decimals to show for a value of this kind
    pub fn decimals(self) -> usize {
        match self {
            Kind::Temperature => 1,
            Kind::Fan | Kind::Frequency | Kind::Percent => 0,
            Kind::Power => 2,
            Kind::Voltage => 3,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Sensor {
    pub label: String,
    pub kind: Kind,
    pub input: PathBuf,
    /// The critical limit from the chip's `tempN_crit` file, when it has one
    pub limit: Option<f64>,
}

#[derive(Clone, Debug)]
pub struct Chip {
    pub name: String,
    pub dir: PathBuf,
    pub sensors: Vec<Sensor>,
}

/// Find all chips below `root` (normally [`DEFAULT_ROOT`]), ordered by hwmon number
pub fn discover(root: &Path) -> Vec<Chip> {
    let Ok(entries) = fs::read_dir(root) else {
        return Vec::new();
    };

    let mut dirs: Vec<(u32, PathBuf)> = entries
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            let number = path
                .file_name()?
                .to_str()?
                .strip_prefix("hwmon")?
                .parse()
                .ok()?;
            Some((number, path))
        })
        .collect();
    dirs.sort_by_key(|(number, _)| *number);

    dirs.into_iter()
        .filter_map(|(_, dir)| read_chip(&dir))
        .collect()
}

fn read_chip(dir: &Path) -> Option<Chip> {
    let name = fs::read_to_string(dir.join("name")).ok()?.trim().to_owned();
    let mut sensors = Vec::new();
    for kind in Kind::ALL {
        let mut inputs: Vec<(u32, String)> = fs::read_dir(dir)
            .ok()?
            .flatten()
            .filter_map(|entry| {
                let file_name = entry.file_name().into_string().ok()?;
                let number = input_number(&file_name, kind)?;
                Some((number, file_name))
            })
            .collect();
        inputs.sort_by_key(|(number, _)| *number);
        sensors.extend(inputs.into_iter().filter_map(|(number, file_name)| {
            let input = dir.join(file_name);
            // A sensor that returns an error when read (asusec `temp2`: ENODATA) is skipped
            let first = fs::read(&input).ok()?;
            // A fan that reads 0 RPM has nothing connected to it (or is not running)
            if kind == Kind::Fan && parse_reading(&first, kind) == Some(0.0) {
                return None;
            }
            let label = fs::read_to_string(dir.join(format!("{}{number}_label", kind.prefix())))
                .map(|label| label.trim().to_owned())
                .ok()
                .filter(|label| !label.is_empty())
                .unwrap_or_else(|| format!("{}{number}", kind.prefix()));
            let limit = (kind == Kind::Temperature)
                .then(|| fs::read(dir.join(format!("{}{number}_crit", kind.prefix()))).ok())
                .flatten()
                .and_then(|bytes| parse_reading(&bytes, kind));
            Some(Sensor {
                label,
                kind,
                input,
                limit,
            })
        }));
    }
    Some(Chip {
        name,
        dir: dir.to_owned(),
        sensors,
    })
}
/// The sensor number in a file name such as `temp3_input`
fn input_number(file_name: &str, kind: Kind) -> Option<u32> {
    file_name
        .strip_prefix(kind.prefix())?
        .strip_suffix("_input")?
        .parse()
        .ok()
}

/// Parse the contents of an `*_input` file into the sensor's unit
pub fn parse_reading(bytes: &[u8], kind: Kind) -> Option<f64> {
    let raw: i64 = std::str::from_utf8(bytes).ok()?.trim().parse().ok()?;
    Some(raw as f64 / kind.divisor())
}

#[cfg(test)]
pub(crate) mod fake {
    use std::path::Path;

    use crate::testutil::TempDir;

    /// A throwaway directory standing in for `/sys/class/hwmon`
    pub struct FakeRoot(TempDir);

    impl FakeRoot {
        pub fn new(test: &str) -> Self {
            Self(TempDir::new(test))
        }

        pub fn path(&self) -> &Path {
            self.0.path()
        }

        /// Write a file below the root, for example `hwmon0/temp1_crit`
        pub fn write(&self, file: &str, contents: &str) {
            self.0.write(file, contents);
        }

        pub fn add_chip(&self, dir: &str, name: &str, sensors: &[(&str, Option<&str>, &str)]) {
            self.write(&format!("{dir}/name"), &format!("{name}\n"));
            for (id, label, value) in sensors {
                self.write(&format!("{dir}/{id}_input"), &format!("{value}\n"));
                if let Some(label) = label {
                    self.write(&format!("{dir}/{id}_label"), &format!("{label}\n"));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::fake::FakeRoot;
    use super::*;

    #[test]
    fn reads_the_critical_limit_when_present() {
        let root = FakeRoot::new("crit");
        root.add_chip(
            "hwmon0",
            "nvme",
            &[
                ("temp1", Some("Composite"), "40000"),
                ("temp2", None, "30000"),
            ],
        );
        root.write("hwmon0/temp1_crit", "84800\n");

        let chips = discover(root.path());
        assert_eq!(chips[0].sensors[0].limit, Some(84.8));
        assert_eq!(chips[0].sensors[1].limit, None);
    }

    #[test]
    fn parses_millidegrees() {
        assert_eq!(parse_reading(b"54625\n", Kind::Temperature), Some(54.625));
        assert_eq!(parse_reading(b"-1500", Kind::Temperature), Some(-1.5));
        assert_eq!(parse_reading(b"garbage", Kind::Temperature), None);
        assert_eq!(parse_reading(b"", Kind::Temperature), None);
    }

    #[test]
    fn discovers_chips_in_numeric_order_with_labels() {
        let root = FakeRoot::new("discover");
        root.add_chip("hwmon10", "nvme", &[("temp1", Some("Composite"), "40000")]);
        root.add_chip(
            "hwmon2",
            "k10temp",
            &[
                ("temp4", Some("Tccd2"), "51000"),
                ("temp1", Some("Tctl"), "54625"),
                ("temp3", None, "66000"),
            ],
        );

        let chips = discover(root.path());
        let names: Vec<&str> = chips.iter().map(|chip| chip.name.as_str()).collect();
        assert_eq!(names, ["k10temp", "nvme"]);

        let labels: Vec<&str> = chips[0]
            .sensors
            .iter()
            .map(|sensor| sensor.label.as_str())
            .collect();
        assert_eq!(labels, ["Tctl", "temp3", "Tccd2"]);
    }

    #[test]
    fn finds_fans_and_skips_stopped_fans_and_unreadable_sensors() {
        let root = FakeRoot::new("fans");
        root.add_chip(
            "hwmon0",
            "nct6798",
            &[
                ("fan1", None, "0"),
                ("fan2", None, "1024"),
                ("temp1", Some("SYSTIN"), "45000"),
            ],
        );
        // A directory cannot be read as a file, like a sensor that returns ENODATA
        root.write("hwmon0/temp2_input/unreadable", "");
        root.write("hwmon0/temp2_label", "T_Sensor\n");
        let chips = discover(root.path());
        let sensors: Vec<(&str, Kind)> = chips[0]
            .sensors
            .iter()
            .map(|sensor| (sensor.label.as_str(), sensor.kind))
            .collect();
        assert_eq!(
            sensors,
            [("SYSTIN", Kind::Temperature), ("fan2", Kind::Fan)]
        );
    }
    #[test]
    fn parses_rpm() {
        assert_eq!(parse_reading(b"2253\n", Kind::Fan), Some(2253.0));
        assert_eq!(Kind::Fan.unit(), "RPM");
    }
    #[test]
    fn missing_root_gives_no_chips() {
        assert!(discover(Path::new("/nonexistent/zenf")).is_empty());
    }
}
