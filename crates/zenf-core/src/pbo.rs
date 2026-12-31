//! PBO limits, scalar and thermal limit, and the reading that both tuning panes share.
//!
//! The limits come from the PM table. The scalar, the fused boost clock and the boost clock limit
//! need a mailbox command, and so does every write, so the app runs `zenf` as root. Vermeer only
//! (see [`crate::curve`]).
//! Written values last until the next reboot.

use std::path::Path;
use std::time::Duration;
use std::{fs, io, thread};

use crate::cores;
use crate::curve::{self, Mailbox, Mp1, STATUS_OK};
use crate::smu;

/// The values from before the first write of this boot. `/run` is root-writable only and is
/// cleared at reboot.
const BOOT_DIR: &str = "/run/zenf";
const BOOT_FILE: &str = "/run/zenf/pbo-boot";
const GET_SCALAR: u32 = 0x6c;
const GET_BOOST: u32 = 0x6e;
/// The socket boost clock limit on the HSMP mailbox, in MHz
const HSMP_SET_BOOST_LIMIT: u32 = 0x09;
const HSMP_GET_BOOST_LIMIT: u32 = 0x0a;
/// The thermal limit on the MP1 mailbox, tried when the RSMU refuses
const SET_THERMAL_MP1: u32 = 0x3e;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pbo {
    pub ppt: u32,
    pub tdc: u32,
    pub edc: u32,
    pub thermal: u32,
    pub scalar: u32,
    /// The fused maximum boost clock, which is read only
    pub boost_mhz: u32,
    /// The boost clock limit in effect, at most the fused maximum
    pub boost_limit: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Setting {
    Ppt,
    Tdc,
    Edc,
    Thermal,
    Scalar,
    Boost,
}

impl Setting {
    pub const ALL: [Setting; 6] = [
        Setting::Ppt,
        Setting::Tdc,
        Setting::Edc,
        Setting::Thermal,
        Setting::Scalar,
        Setting::Boost,
    ];

    fn key(self) -> &'static str {
        match self {
            Setting::Ppt => "ppt",
            Setting::Tdc => "tdc",
            Setting::Edc => "edc",
            Setting::Thermal => "thermal",
            Setting::Scalar => "scalar",
            Setting::Boost => "boost",
        }
    }

    /// The values that may be written. A scalar of 0 means automatic.
    pub fn range(self) -> (u32, u32) {
        match self {
            Setting::Ppt => (45, 300),
            Setting::Tdc | Setting::Edc => (30, 230),
            Setting::Thermal => (50, 90),
            Setting::Scalar => (0, 10),
            Setting::Boost => (1000, 7000),
        }
    }

    pub fn of(self, pbo: &Pbo) -> u32 {
        match self {
            Setting::Ppt => pbo.ppt,
            Setting::Tdc => pbo.tdc,
            Setting::Edc => pbo.edc,
            Setting::Thermal => pbo.thermal,
            Setting::Scalar => pbo.scalar,
            Setting::Boost => pbo.boost_limit,
        }
    }

    /// The RSMU command and the factor its argument takes. The boost limit is not an RSMU
    /// command: see [`HSMP_SET_BOOST_LIMIT`].
    fn command(self) -> (u32, u32) {
        match self {
            Setting::Ppt => (0x53, 1000),
            Setting::Tdc => (0x54, 1000),
            Setting::Edc => (0x55, 1000),
            Setting::Thermal => (0x56, 1),
            Setting::Scalar => (0x58, 100),
            Setting::Boost => (HSMP_SET_BOOST_LIMIT, 1),
        }
    }

    /// Where the PM table reports the value in effect
    fn table_offset(self) -> Option<usize> {
        match self {
            Setting::Ppt => Some(0x000),
            Setting::Tdc => Some(0x008),
            Setting::Edc => Some(0x020),
            Setting::Thermal => Some(0x010),
            Setting::Scalar | Setting::Boost => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reading {
    /// The Curve Optimizer offset of each core
    pub offsets: Vec<i32>,
    pub now: Pbo,
    /// The values from before the first write of this boot
    pub boot: Pbo,
}

fn line(pbo: &Pbo) -> String {
    format!(
        "{} {} {} {} {} {} {}",
        pbo.ppt, pbo.tdc, pbo.edc, pbo.thermal, pbo.scalar, pbo.boost_mhz, pbo.boost_limit
    )
}

fn parse_line(text: &str) -> Option<Pbo> {
    let values: Vec<u32> = text
        .split_whitespace()
        .map(|value| value.parse().ok())
        .collect::<Option<_>>()?;
    let &[ppt, tdc, edc, thermal, scalar, boost_mhz, boost_limit] = values.as_slice() else {
        return None;
    };
    Some(Pbo {
        ppt,
        tdc,
        edc,
        thermal,
        scalar,
        boost_mhz,
        boost_limit,
    })
}

/// The output of `zenf`, which [`parse`] reads back
pub fn format(reading: &Reading) -> String {
    format!(
        "{}now {}\nboot {}\n",
        curve::format(&reading.offsets),
        line(&reading.now),
        line(&reading.boot)
    )
}

pub fn parse(text: &str) -> Option<Reading> {
    let (offsets, rest) = text.split_once("now ")?;
    let (now, boot) = rest.split_once("boot ")?;
    Some(Reading {
        offsets: curve::parse(offsets)?,
        now: parse_line(now)?,
        boot: parse_line(boot)?,
    })
}

/// A change as an argument of `zenf pbo write`, `setting=value`
pub fn format_change(setting: Setting, value: u32) -> String {
    format!("{}={value}", setting.key())
}

pub fn parse_change(argument: &str) -> Option<(Setting, u32)> {
    let (key, value) = argument.split_once('=')?;
    let setting = Setting::ALL.into_iter().find(|s| s.key() == key)?;
    Some((setting, value.parse().ok()?))
}

/// Each setting once, and in range or back to its value at boot
fn valid(changes: &[(Setting, u32)], boot: &Pbo) -> bool {
    !changes.is_empty()
        && changes
            .iter()
            .enumerate()
            .all(|(index, &(setting, value))| {
                let (low, high) = setting.range();
                ((low..=high).contains(&value) || value == setting.of(boot))
                    && !changes[..index].iter().any(|&(other, _)| other == setting)
            })
}

fn table_value(smu_root: &Path, offset: usize) -> io::Result<u32> {
    let table = fs::read(smu_root.join("pm_table"))?;
    table
        .get(offset..offset + 4)
        .and_then(|bytes| bytes.try_into().ok())
        .map(f32::from_le_bytes)
        .filter(|value| (0.0..=5000.0).contains(value))
        .map(|value| value.round() as u32)
        .ok_or_else(|| io::Error::other("implausible value in the PM table"))
}

fn rsmu(smu_root: &Path) -> Mp1 {
    Mp1 {
        args: smu_root.join("smu_args"),
        command: smu_root.join("rsmu_cmd"),
    }
}

fn hsmp(smu_root: &Path) -> Mp1 {
    Mp1 {
        args: smu_root.join("smu_args"),
        command: smu_root.join("hsmp_smu_cmd"),
    }
}

/// The boost clock limit in effect, from the HSMP mailbox
fn read_boost_limit(smu_root: &Path) -> io::Result<u32> {
    let (status, limit) = hsmp(smu_root).send(HSMP_GET_BOOST_LIMIT, 0)?;
    if status != STATUS_OK || !(1000..=7000).contains(&limit) {
        return Err(io::Error::other("implausible boost clock limit"));
    }
    Ok(limit)
}

fn get(mailbox: &mut Mp1, command: u32) -> io::Result<u32> {
    let (status, result) = mailbox.send(command, 0)?;
    if status != STATUS_OK {
        return Err(io::Error::other(format!(
            "the SMU refused command {command:#04x} (status {status:#04x})"
        )));
    }
    Ok(result)
}

fn read_pbo(smu_root: &Path) -> io::Result<Pbo> {
    let mut mailbox = rsmu(smu_root);
    let scalar = f32::from_bits(get(&mut mailbox, GET_SCALAR)?);
    let boost_mhz = get(&mut mailbox, GET_BOOST)?;
    if !(0.0..=10.0).contains(&scalar) || !(1000..=7000).contains(&boost_mhz) {
        return Err(io::Error::other("implausible PBO scalar or boost clock"));
    }
    let limit = |setting: Setting| {
        setting
            .table_offset()
            .map_or(Ok(0), |offset| table_value(smu_root, offset))
    };
    // Without HSMP the limit is the fused maximum, and writing it fails
    let boost_limit = read_boost_limit(smu_root).unwrap_or(boost_mhz);
    Ok(Pbo {
        ppt: limit(Setting::Ppt)?,
        tdc: limit(Setting::Tdc)?,
        edc: limit(Setting::Edc)?,
        thermal: limit(Setting::Thermal)?,
        scalar: scalar.round() as u32,
        boost_mhz,
        boost_limit,
    })
}

fn saved_boot() -> Option<Pbo> {
    parse_line(&fs::read_to_string(BOOT_FILE).ok()?)
}

/// Read the offsets and the PBO values. Needs root.
pub fn read(smu_root: &Path, cpu_dir: &Path) -> io::Result<Reading> {
    let offsets = curve::read_offsets(smu_root, cpu_dir)?;
    let now = read_pbo(smu_root)?;
    Ok(Reading {
        offsets,
        now,
        boot: saved_boot().unwrap_or(now),
    })
}

/// Change PBO settings and check that they took effect. Needs root.
pub fn write(smu_root: &Path, cpu_dir: &Path, changes: &[(Setting, u32)]) -> io::Result<()> {
    // Refuses any CPU the commands are not verified on
    let mut mp1 = curve::mailbox(smu_root, cpu_dir)?;
    let now = read_pbo(smu_root)?;
    let boot = saved_boot().unwrap_or(now);
    if !valid(changes, &boot) {
        return Err(io::Error::other("a PBO setting is out of range"));
    }
    if saved_boot().is_none() {
        fs::create_dir_all(BOOT_DIR)?;
        fs::write(BOOT_FILE, line(&now))?;
    }
    let mut mailbox = rsmu(smu_root);
    for &(setting, value) in changes {
        let (command, factor) = setting.command();
        let mut hsmp_mailbox = hsmp(smu_root);
        let mailbox: &mut dyn Mailbox = if setting == Setting::Boost {
            &mut hsmp_mailbox
        } else {
            &mut mailbox
        };
        let argument = value
            .checked_mul(factor)
            .ok_or_else(|| io::Error::other("value too large"))?;
        let (mut status, _) = mailbox.send(command, argument)?;
        if status != STATUS_OK && setting == Setting::Thermal {
            (status, _) = mp1.send(SET_THERMAL_MP1, argument)?;
        }
        if status != STATUS_OK {
            return Err(io::Error::other(format!(
                "the SMU refused {} (status {status:#04x})",
                setting.key()
            )));
        }
    }
    for &(setting, value) in changes {
        if setting == Setting::Boost {
            let read = read_boost_limit(smu_root)?;
            if read != value {
                return Err(io::Error::other(format!(
                    "boost was accepted but reads {read} instead of {value}"
                )));
            }
        }
        let Some(offset) = setting.table_offset() else {
            continue;
        };
        // The table can take a moment to follow
        let mut read = table_value(smu_root, offset)?;
        for _ in 0..40 {
            if read == value {
                break;
            }
            thread::sleep(Duration::from_millis(50));
            read = table_value(smu_root, offset)?;
        }
        if read != value {
            return Err(io::Error::other(format!(
                "{} was accepted but reads {read} instead of {value}. Raising above the BIOS \
                 value does not always apply.",
                setting.key()
            )));
        }
    }
    Ok(())
}

/// The default locations of [`read`] and [`write`]
pub fn paths() -> (&'static Path, &'static Path) {
    (Path::new(smu::SMU_ROOT), Path::new(cores::CPU_DIR))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_only_safe_changes_and_parses_its_output() {
        let pbo = Pbo {
            ppt: 4096,
            tdc: 150,
            edc: 120,
            thermal: 85,
            scalar: 5,
            boost_mhz: 5250,
            boost_limit: 5250,
        };
        assert!(valid(&[(Setting::Ppt, 180), (Setting::Scalar, 0)], &pbo));
        assert!(valid(&[(Setting::Ppt, 4096)], &pbo));
        assert!(!valid(&[(Setting::Thermal, 91)], &pbo));
        assert!(!valid(&[(Setting::Tdc, 100), (Setting::Tdc, 110)], &pbo));
        let reading = Reading {
            offsets: vec![-10; 16],
            now: pbo,
            boot: pbo,
        };
        assert_eq!(parse(&format(&reading)), Some(reading));
        assert_eq!(parse_change("edc=120"), Some((Setting::Edc, 120)));
    }
}
