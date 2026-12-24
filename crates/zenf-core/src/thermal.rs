//! Temperature bands relative to a thermal limit, and where the CPU's limit comes from.
//!
//! A band says how close a temperature is to the limit: critical within 5 °C of it, hot
//! within 10 °C, warm within 20 °C. Below 45 °C (configurable) a value is cool. The limit
//! comes from the chip's `tempN_crit` file when it has one. `k10temp` has none, so for the
//! CPU it is read from the `ryzen_smu` PM table instead, for the table versions whose layout
//! is known.
use std::fs;
use std::path::Path;

pub const SMU_ROOT: &str = "/sys/kernel/ryzen_smu_drv";

/// A temperature this close to the limit, or closer, is critical
pub const CRITICAL_MARGIN: f64 = 5.0;
pub const HOT_MARGIN: f64 = 10.0;
pub const WARM_MARGIN: f64 = 20.0;
/// The default for "cool below"
pub const DEFAULT_COOL_BELOW: f64 = 45.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Band {
    Cool,
    #[default]
    Normal,
    Warm,
    Hot,
    Critical,
}

impl Band {
    /// The CSS class for the band, or `None` for a normal value, which keeps the default colour
    pub fn css_class(self) -> Option<&'static str> {
        match self {
            Band::Cool => Some("temp-cool"),
            Band::Normal => None,
            Band::Warm => Some("temp-warm"),
            Band::Hot => Some("temp-hot"),
            Band::Critical => Some("temp-critical"),
        }
    }
}

/// The band of a temperature. Without a limit only [`Band::Cool`] and [`Band::Normal`]
/// are possible.
pub fn band(temperature: f64, limit: Option<f64>, cool_below: f64) -> Band {
    if let Some(limit) = limit {
        if temperature >= limit - CRITICAL_MARGIN {
            return Band::Critical;
        }
        if temperature >= limit - HOT_MARGIN {
            return Band::Hot;
        }
        if temperature >= limit - WARM_MARGIN {
            return Band::Warm;
        }
    }
    if temperature < cool_below {
        Band::Cool
    } else {
        Band::Normal
    }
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

    #[test]
    fn bands_follow_the_distance_to_the_limit() {
        let band = |temperature| band(temperature, Some(90.0), 30.0);
        assert_eq!(band(25.0), Band::Cool);
        assert_eq!(band(30.0), Band::Normal);
        assert_eq!(band(69.9), Band::Normal);
        assert_eq!(band(70.0), Band::Warm);
        assert_eq!(band(79.9), Band::Warm);
        assert_eq!(band(80.0), Band::Hot);
        assert_eq!(band(84.9), Band::Hot);
        assert_eq!(band(85.0), Band::Critical);
        assert_eq!(band(95.0), Band::Critical);
    }

    #[test]
    fn without_a_limit_only_cool_and_normal_exist() {
        assert_eq!(band(25.0, None, 30.0), Band::Cool);
        assert_eq!(band(99.0, None, 30.0), Band::Normal);
    }

    #[test]
    fn the_limit_wins_over_a_high_cool_threshold() {
        assert_eq!(band(75.0, Some(90.0), 80.0), Band::Warm);
    }

    #[test]
    fn normal_values_have_no_class() {
        assert_eq!(Band::Normal.css_class(), None);
        assert_eq!(Band::Critical.css_class(), Some("temp-critical"));
    }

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
        let dir = std::env::temp_dir().join(format!("zenf-smu-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("pm_table_version"), 0x0054_0004u32.to_le_bytes()).unwrap();
        fs::write(dir.join("pm_table"), vec![0u8; 64]).unwrap();
        assert_eq!(thermal_limit_from(&dir), None);

        let mut table = vec![0u8; 64];
        table[0x10..0x14].copy_from_slice(&90.0f32.to_le_bytes());
        fs::write(dir.join("pm_table_version"), 0x0038_0805u32.to_le_bytes()).unwrap();
        fs::write(dir.join("pm_table"), table).unwrap();
        assert_eq!(thermal_limit_from(&dir), Some(90.0));

        let _ = fs::remove_dir_all(&dir);
        assert_eq!(thermal_limit_from(&dir), None);
    }
}
