//! Temperature bands relative to a thermal limit.
//!
//! A band says how close a temperature is to the limit: critical within 5 °C of it, hot
//! within 10 °C, warm within 20 °C. Below a configurable temperature a value is cool. The
//! limit comes from the chip's `tempN_crit` file when it has one, or for the CPU from the
//! `ryzen_smu` PM table (see [`crate::smu`]). The default of the cool threshold is in the
//! GSettings schema.

/// A temperature this close to the limit, or closer, is critical
pub const CRITICAL_MARGIN: f64 = 5.0;
pub const HOT_MARGIN: f64 = 10.0;
pub const WARM_MARGIN: f64 = 20.0;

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
}
