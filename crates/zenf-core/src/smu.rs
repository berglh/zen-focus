//! Values read from the `ryzen_smu` driver's PM table.
//!
//! The driver exposes the table as a binary sysfs file whose layout depends on the table
//! version, so a value is only read for versions whose layout is known (see the plan).
//! Reading the file is allowed for any user, and each read makes the driver refresh the table.
use std::fs;
use std::path::Path;

pub const SMU_ROOT: &str = "/sys/kernel/ryzen_smu_drv";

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
}
