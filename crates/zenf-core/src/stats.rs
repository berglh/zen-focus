/// Running statistics for one sensor: the latest value and its minimum, maximum and mean.
///
/// The mean is a running mean (Welford), so no samples are stored.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stats {
    pub current: f64,
    pub min: f64,
    pub max: f64,
    pub mean: f64,
    pub count: u64,
}

impl Stats {
    pub fn new(value: f64) -> Self {
        Self {
            current: value,
            min: value,
            max: value,
            mean: value,
            count: 1,
        }
    }

    /// Record a sample: the current value and the minimum and maximum
    pub fn record(&mut self, value: f64) {
        self.current = value;
        self.min = self.min.min(value);
        self.max = self.max.max(value);
    }

    /// Add a sample to the running mean. This is separate from [`Stats::record`] so a caller
    /// can average at a slower rate than it records.
    pub fn add_to_mean(&mut self, value: f64) {
        self.count += 1;
        self.mean += (value - self.mean) / self.count as f64;
    }

    /// Record a sample and add it to the mean
    pub fn update(&mut self, value: f64) {
        self.record(value);
        self.add_to_mean(value);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tracks_min_max_and_mean() {
        let mut stats = Stats::new(40.0);
        for value in [50.0, 30.0, 60.0] {
            stats.update(value);
        }
        assert_eq!(stats.current, 60.0);
        assert_eq!(stats.min, 30.0);
        assert_eq!(stats.max, 60.0);
        assert_eq!(stats.count, 4);
        assert!((stats.mean - 45.0).abs() < 1e-9);
    }

    #[test]
    fn mean_can_be_averaged_more_slowly_than_the_extremes_are_recorded() {
        let mut stats = Stats::new(50.0);
        stats.record(80.0);
        stats.record(60.0);
        stats.add_to_mean(60.0);

        assert_eq!(stats.current, 60.0);
        assert_eq!(stats.max, 80.0);
        assert_eq!(stats.min, 50.0);
        assert_eq!(stats.count, 2);
        assert!((stats.mean - 55.0).abs() < 1e-9);
    }

    #[test]
    fn mean_stays_accurate_over_many_samples() {
        let mut stats = Stats::new(0.0);
        for i in 1..=100_000u32 {
            stats.update(f64::from(i % 100));
        }
        assert_eq!(stats.count, 100_001);
        assert!((stats.mean - 49.5).abs() < 0.01);
    }
}
