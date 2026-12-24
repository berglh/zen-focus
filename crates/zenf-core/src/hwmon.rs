//! Discovery of `hwmon` chips and their sensors in sysfs.
//!
//! The hwmon numbering (`hwmon2`) changes between boots, so chips are found by the name
//! in their `name` file. Reference: <https://www.kernel.org/doc/Documentation/hwmon/sysfs-interface>

use std::fs;
use std::path::{Path, PathBuf};

pub const DEFAULT_ROOT: &str = "/sys/class/hwmon";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Temperature,
}

impl Kind {
    /// The sysfs file name prefix, for example `temp` in `temp1_input`
    fn prefix(self) -> &'static str {
        match self {
            Kind::Temperature => "temp",
        }
    }

    /// The divisor that converts the raw sysfs integer to the unit
    fn divisor(self) -> f64 {
        match self {
            Kind::Temperature => 1000.0,
        }
    }

    pub fn unit(self) -> &'static str {
        match self {
            Kind::Temperature => "°C",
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

    let kind = Kind::Temperature;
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

    let sensors = inputs
        .into_iter()
        .map(|(number, file_name)| {
            let label = fs::read_to_string(dir.join(format!("{}{number}_label", kind.prefix())))
                .map(|label| label.trim().to_owned())
                .unwrap_or_else(|_| format!("{}{number}", kind.prefix()));
            let limit = fs::read(dir.join(format!("{}{number}_crit", kind.prefix())))
                .ok()
                .and_then(|bytes| parse_reading(&bytes, kind));
            Sensor {
                label,
                kind,
                input: dir.join(file_name),
                limit,
            }
        })
        .collect();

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
    use std::fs;
    use std::path::{Path, PathBuf};

    /// A throwaway directory standing in for `/sys/class/hwmon`
    pub struct FakeRoot(PathBuf);

    impl FakeRoot {
        pub fn new(test: &str) -> Self {
            let path = std::env::temp_dir().join(format!("zenf-{test}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        pub fn path(&self) -> &Path {
            &self.0
        }

        pub fn add_chip(&self, dir: &str, name: &str, sensors: &[(&str, Option<&str>, &str)]) {
            let chip = self.0.join(dir);
            fs::create_dir_all(&chip).unwrap();
            fs::write(chip.join("name"), format!("{name}\n")).unwrap();
            for (id, label, value) in sensors {
                fs::write(chip.join(format!("{id}_input")), format!("{value}\n")).unwrap();
                if let Some(label) = label {
                    fs::write(chip.join(format!("{id}_label")), format!("{label}\n")).unwrap();
                }
            }
        }
    }

    impl Drop for FakeRoot {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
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
        std::fs::write(root.path().join("hwmon0/temp1_crit"), "84800\n").unwrap();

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
    fn missing_root_gives_no_chips() {
        assert!(discover(Path::new("/nonexistent/zenf")).is_empty());
    }
}
