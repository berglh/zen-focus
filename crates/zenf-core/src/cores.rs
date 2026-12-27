//! The physical cores of the CPU, with the firmware's preferred-core ranking.
//!
//! The ranking is `acpi_cppc/highest_perf` of a core's first logical CPU, which is readable
//! without root. The firmware ranks cores by how high they boost. It predicted the two best
//! cores of the 5950X, but not the order of the rest (see the tuning notes in the plan).
use std::fs;
use std::path::Path;

pub const CPU_DIR: &str = "/sys/devices/system/cpu";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Core {
    /// The kernel's `core_id`. On Vermeer it is also the slot of the core in the PM table.
    pub id: u32,
    /// The first logical CPU of the core, whose cpufreq and cppc files describe the core
    pub cpu: u32,
    /// `acpi_cppc/highest_perf`: higher boosts higher
    pub rank: Option<u32>,
}

/// How good a core is, by its rank
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tier {
    /// One of the best cores, marked with a star
    Best,
    /// One of the next best cores, marked with an outlined star
    Good,
    Other,
}

/// The cores below `cpu_dir` (normally [`CPU_DIR`]), ordered by `core_id`
pub fn discover(cpu_dir: &Path) -> Vec<Core> {
    let Ok(entries) = fs::read_dir(cpu_dir) else {
        return Vec::new();
    };
    // The lowest logical CPU of each core
    let mut first: Vec<(u32, u32)> = Vec::new();
    for entry in entries.flatten() {
        let Some(cpu) = entry
            .file_name()
            .to_str()
            .and_then(|name| name.strip_prefix("cpu"))
            .and_then(|number| number.parse::<u32>().ok())
        else {
            continue;
        };
        let Some(id) = read_number(&entry.path().join("topology/core_id")) else {
            continue;
        };
        match first.iter_mut().find(|(known, _)| *known == id) {
            Some((_, lowest)) => *lowest = (*lowest).min(cpu),
            None => first.push((id, cpu)),
        }
    }
    first.sort_unstable();
    first
        .into_iter()
        .map(|(id, cpu)| Core {
            id,
            cpu,
            rank: read_number(&cpu_dir.join(format!("cpu{cpu}/acpi_cppc/highest_perf"))),
        })
        .collect()
}

fn read_number(path: &Path) -> Option<u32> {
    fs::read_to_string(path).ok()?.trim().parse().ok()
}

/// Whether the core ids are 0, 1, 2, ... so that a core's id is its slot in the PM table.
/// Parts with gaps in the ids are not verified, so their per-core SMU values are not used.
pub fn ids_are_contiguous(cores: &[Core]) -> bool {
    cores
        .iter()
        .enumerate()
        .all(|(index, core)| u32::try_from(index) == Ok(core.id))
}

/// How many cores are good (the next best after the best), before ties are added
const GOOD_COUNT: usize = 2;

/// The tier of each core. The best cores are the top eighth of the ranking (at least one),
/// the good ones the next two, and a core tied with the last of a tier joins it. Without at
/// least two different ranks nothing is marked.
pub fn tiers(ranks: &[Option<u32>]) -> Vec<Tier> {
    let mut sorted: Vec<u32> = ranks.iter().flatten().copied().collect();
    sorted.sort_unstable_by(|a, b| b.cmp(a));
    let distinct = sorted.windows(2).any(|pair| pair[0] != pair[1]);
    if !distinct {
        return vec![Tier::Other; ranks.len()];
    }
    let best_count = (sorted.len() / 8).max(1);
    let good_count = GOOD_COUNT;
    // The lowest rank that is still in each tier, taking ties with the last member
    let best_floor = sorted[best_count - 1];
    let good_floor = sorted[(best_count + good_count).min(sorted.len()) - 1];
    ranks
        .iter()
        .map(|rank| match rank {
            Some(rank) if *rank >= best_floor => Tier::Best,
            Some(rank) if *rank >= good_floor => Tier::Good,
            _ => Tier::Other,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::TempDir;

    fn fake_cpu(dir: &TempDir, cpu: u32, core: u32, rank: Option<u32>) {
        dir.write(&format!("cpu{cpu}/topology/core_id"), format!("{core}\n"));
        if let Some(rank) = rank {
            dir.write(
                &format!("cpu{cpu}/acpi_cppc/highest_perf"),
                format!("{rank}\n"),
            );
        }
    }

    #[test]
    fn finds_physical_cores_with_their_first_logical_cpu() {
        let dir = TempDir::new("cores");
        // Two cores with two threads each: logical CPUs 2 and 3 are the siblings
        fake_cpu(&dir, 0, 0, Some(231));
        fake_cpu(&dir, 1, 1, Some(211));
        fake_cpu(&dir, 2, 0, Some(231));
        fake_cpu(&dir, 3, 1, Some(211));
        dir.write("cpufreq/policy0", "");
        let cores = discover(dir.path());
        assert_eq!(
            cores,
            [
                Core {
                    id: 0,
                    cpu: 0,
                    rank: Some(231)
                },
                Core {
                    id: 1,
                    cpu: 1,
                    rank: Some(211)
                },
            ]
        );
        assert!(ids_are_contiguous(&cores));
        assert!(discover(Path::new("/nonexistent/cpu")).is_empty());
    }

    #[test]
    fn gaps_in_the_core_ids_are_detected() {
        let dir = TempDir::new("cores-gap");
        fake_cpu(&dir, 0, 0, None);
        fake_cpu(&dir, 1, 2, None);
        let cores = discover(dir.path());
        assert_eq!(cores[1].rank, None);
        assert!(!ids_are_contiguous(&cores));
    }

    #[test]
    fn marks_the_best_and_next_best_cores_of_the_5950x() {
        // acpi_cppc/highest_perf of cores 0 to 15 on the 5950X
        let ranks: Vec<Option<u32>> = [
            231, 211, 236, 221, 216, 206, 226, 236, 186, 196, 201, 171, 181, 176, 191, 166,
        ]
        .into_iter()
        .map(Some)
        .collect();
        let tiers = tiers(&ranks);
        let best: Vec<usize> = (0..16).filter(|i| tiers[*i] == Tier::Best).collect();
        let good: Vec<usize> = (0..16).filter(|i| tiers[*i] == Tier::Good).collect();
        assert_eq!(best, [2, 7]);
        assert_eq!(good, [0, 6]);
    }

    #[test]
    fn equal_or_missing_ranks_mark_nothing() {
        assert_eq!(tiers(&[Some(200); 4]), vec![Tier::Other; 4]);
        assert_eq!(tiers(&[None, None]), vec![Tier::Other; 2]);
        assert!(tiers(&[]).is_empty());
    }

    #[test]
    fn only_two_cores_are_good_unless_they_tie() {
        // One best core, then 240 and 230 are the two good ones; the second 230 ties and joins
        let ranks: Vec<Option<u32>> = [250, 240, 230, 230, 220, 210, 200, 190]
            .into_iter()
            .map(Some)
            .collect();
        let tiers = tiers(&ranks);
        assert_eq!(tiers[1], Tier::Good);
        assert_eq!(tiers[2], Tier::Good);
        assert_eq!(tiers[3], Tier::Good);
        assert_eq!(tiers[4], Tier::Other);
    }

    #[test]
    fn a_tie_at_the_edge_of_a_tier_joins_it() {
        // 8 cores: one best (the top rank), two good (the next two, and a tie with them)
        let ranks: Vec<Option<u32>> = [250, 240, 240, 230, 220, 210, 200, 190]
            .into_iter()
            .map(Some)
            .collect();
        let tiers = tiers(&ranks);
        assert_eq!(tiers[0], Tier::Best);
        assert_eq!(tiers[1], Tier::Good);
        assert_eq!(tiers[2], Tier::Good);
        assert_eq!(tiers[3], Tier::Other);
    }
}
