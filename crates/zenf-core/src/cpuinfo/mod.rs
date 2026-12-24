//! CPU identity, topology, caches and instruction set flags.
//!
//! Everything comes from `/proc/cpuinfo` and sysfs, so no privileges are needed and no
//! `unsafe` code is involved. The flags are the names the kernel reports, which are the
//! features the kernel has enabled (a feature the CPU has but the kernel disabled does not
//! appear). Both paths can be overridden, which lets the tests use a fake tree.
//! References: <https://docs.kernel.org/admin-guide/cputopology.html> and
//! <https://docs.kernel.org/admin-guide/pm/cpufreq.html>
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

mod architecture;
mod cache;
mod features;

pub use architecture::Architecture;
pub use cache::{Cache, CacheKind, format_bytes};
pub use features::{FEATURE_GROUPS, Feature, FeatureGroup};

pub const DEFAULT_CPUINFO: &str = "/proc/cpuinfo";
pub const DEFAULT_CPU_DIR: &str = "/sys/devices/system/cpu";

pub const VENDOR_AMD: &str = "AuthenticAMD";
pub const VENDOR_INTEL: &str = "GenuineIntel";

#[derive(Clone, Debug, Default)]
pub struct CpuInfo {
    pub vendor_id: String,
    pub model_name: String,
    pub family: Option<u32>,
    pub model: Option<u32>,
    pub stepping: Option<u32>,
    pub microcode: Option<String>,
    pub address_sizes: Option<String>,
    pub sockets: usize,
    pub physical_cores: usize,
    pub logical_cpus: usize,
    /// Flags as reported by the kernel, in the order of `/proc/cpuinfo`
    pub flags: Vec<String>,
    pub caches: Vec<Cache>,
    pub max_mhz: Option<f64>,
    pub min_mhz: Option<f64>,
    pub boost: Option<bool>,
    pub scaling_driver: Option<String>,
    pub scaling_governor: Option<String>,
}

impl CpuInfo {
    pub fn has(&self, flag: &str) -> bool {
        self.flags.iter().any(|candidate| candidate == flag)
    }

    /// Flags the CPU reports that are not in [`FEATURE_GROUPS`]
    pub fn other_flags(&self) -> Vec<&str> {
        self.flags
            .iter()
            .map(String::as_str)
            .filter(|flag| !features::is_catalogued(flag))
            .collect()
    }

    /// "AMD", "Intel", or the raw vendor string
    pub fn vendor_name(&self) -> &str {
        match self.vendor_id.as_str() {
            VENDOR_AMD => "AMD",
            VENDOR_INTEL => "Intel",
            other => other,
        }
    }

    /// The microarchitecture and codename, for AMD processors this crate knows about
    pub fn architecture(&self) -> Option<&'static Architecture> {
        if self.vendor_id != VENDOR_AMD {
            return None;
        }
        architecture::lookup(self.family?, self.model?)
    }

    /// Logical processors per physical core, when it divides evenly
    pub fn threads_per_core(&self) -> Option<usize> {
        if self.physical_cores > 0 && self.logical_cpus.is_multiple_of(self.physical_cores) {
            Some(self.logical_cpus / self.physical_cores)
        } else {
            None
        }
    }
}

/// Read the CPU description of this machine
pub fn read() -> CpuInfo {
    read_from(Path::new(DEFAULT_CPUINFO), Path::new(DEFAULT_CPU_DIR))
}

/// Read from an explicit `cpuinfo` file and CPU sysfs directory
pub fn read_from(cpuinfo: &Path, cpu_dir: &Path) -> CpuInfo {
    let mut info = fs::read_to_string(cpuinfo)
        .map(|text| parse_cpuinfo(&text))
        .unwrap_or_default();
    info.caches = cache::read_caches(cpu_dir);

    let cpufreq = cpu_dir.join("cpu0/cpufreq");
    info.max_mhz = read_khz(&cpufreq.join("cpuinfo_max_freq"));
    info.min_mhz = read_khz(&cpufreq.join("cpuinfo_min_freq"));
    info.scaling_driver = read_trimmed(&cpufreq.join("scaling_driver"));
    info.scaling_governor = read_trimmed(&cpufreq.join("scaling_governor"));
    info.boost = read_trimmed(&cpu_dir.join("cpufreq/boost"))
        .map(|value| value == "1")
        // intel_pstate has the opposite switch
        .or_else(|| read_trimmed(&cpu_dir.join("intel_pstate/no_turbo")).map(|value| value == "0"));
    info
}

fn parse_cpuinfo(text: &str) -> CpuInfo {
    let mut info = CpuInfo::default();
    let mut cores = BTreeSet::new();
    let mut sockets = BTreeSet::new();

    for (index, block) in text
        .split("\n\n")
        .filter(|block| !block.trim().is_empty())
        .enumerate()
    {
        let mut physical = None;
        let mut core = None;
        for line in block.lines() {
            let Some((key, value)) = line.split_once(':') else {
                continue;
            };
            let (key, value) = (key.trim(), value.trim());
            match key {
                "physical id" => physical = value.parse::<u32>().ok(),
                "core id" => core = value.parse::<u32>().ok(),
                _ => {}
            }
            // Every logical processor repeats the identity, so the first one is enough
            if index == 0 {
                match key {
                    "vendor_id" => info.vendor_id = value.to_owned(),
                    "model name" => info.model_name = value.to_owned(),
                    "cpu family" => info.family = value.parse().ok(),
                    "model" => info.model = value.parse().ok(),
                    "stepping" => info.stepping = value.parse().ok(),
                    "microcode" => info.microcode = Some(value.to_owned()),
                    "address sizes" => info.address_sizes = Some(value.to_owned()),
                    "flags" => info.flags = value.split_whitespace().map(str::to_owned).collect(),
                    _ => {}
                }
            }
        }
        info.logical_cpus += 1;
        let package = physical.unwrap_or(0);
        sockets.insert(package);
        if let Some(core) = core {
            cores.insert((package, core));
        }
    }

    info.sockets = sockets.len();
    info.physical_cores = if cores.is_empty() {
        info.logical_cpus
    } else {
        cores.len()
    };
    info
}

fn read_trimmed(path: &Path) -> Option<String> {
    let text = fs::read_to_string(path).ok()?;
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

/// A sysfs frequency file in kHz, returned in MHz
fn read_khz(path: &Path) -> Option<f64> {
    read_trimmed(path)?
        .parse::<f64>()
        .ok()
        .map(|khz| khz / 1000.0)
}

/// "5.28 GHz" or "572 MHz"
pub fn format_mhz(mhz: f64) -> String {
    if mhz >= 1000.0 {
        format!("{:.2} GHz", mhz / 1000.0)
    } else {
        format!("{mhz:.0} MHz")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::TempDir;

    const CPUINFO: &str = "processor\t: 0
vendor_id\t: AuthenticAMD
cpu family\t: 25
model\t\t: 33
model name\t: AMD Ryzen 9 5950X 16-Core Processor
stepping\t: 0
microcode\t: 0xa20102e
physical id\t: 0
core id\t\t: 0
flags\t\t: fpu avx2 svm made_up_flag
address sizes\t: 48 bits physical, 48 bits virtual

processor\t: 1
vendor_id\t: AuthenticAMD
model name\t: ignored
physical id\t: 0
core id\t\t: 0

processor\t: 2
vendor_id\t: AuthenticAMD
physical id\t: 0
core id\t\t: 1
";

    fn amd_cpu(family: u32, model: u32) -> CpuInfo {
        CpuInfo {
            vendor_id: VENDOR_AMD.to_owned(),
            family: Some(family),
            model: Some(model),
            ..CpuInfo::default()
        }
    }

    #[test]
    fn parses_identity_from_the_first_processor_only() {
        let info = parse_cpuinfo(CPUINFO);
        assert_eq!(info.vendor_id, "AuthenticAMD");
        assert_eq!(info.vendor_name(), "AMD");
        assert_eq!(info.model_name, "AMD Ryzen 9 5950X 16-Core Processor");
        assert_eq!(
            (info.family, info.model, info.stepping),
            (Some(25), Some(33), Some(0))
        );
        assert_eq!(info.microcode.as_deref(), Some("0xa20102e"));
        assert_eq!(info.flags, ["fpu", "avx2", "svm", "made_up_flag"]);
    }

    #[test]
    fn counts_topology() {
        let info = parse_cpuinfo(CPUINFO);
        assert_eq!(info.logical_cpus, 3);
        assert_eq!(info.physical_cores, 2);
        assert_eq!(info.sockets, 1);
        assert_eq!(info.threads_per_core(), None);
    }

    #[test]
    fn without_core_ids_every_processor_is_a_core() {
        let info = parse_cpuinfo("processor : 0\nmodel name : x\n\nprocessor : 1\n");
        assert_eq!(info.logical_cpus, 2);
        assert_eq!(info.physical_cores, 2);
        assert_eq!(info.threads_per_core(), Some(1));
    }

    #[test]
    fn classifies_flags() {
        let info = parse_cpuinfo(CPUINFO);
        assert!(info.has("avx2"));
        assert!(!info.has("avx512f"));
        assert_eq!(info.other_flags(), ["made_up_flag"]);
    }

    #[test]
    fn names_the_architecture_of_amd_processors_only() {
        assert_eq!(
            amd_cpu(25, 33).architecture().map(|a| a.codename),
            Some("Vermeer")
        );
        let mut info = amd_cpu(25, 33);
        info.vendor_id = VENDOR_INTEL.to_owned();
        assert!(info.architecture().is_none());
    }

    #[test]
    fn formats_frequencies() {
        assert_eq!(format_mhz(5276.3179), "5.28 GHz");
        assert_eq!(format_mhz(572.131), "572 MHz");
    }

    #[test]
    fn reads_frequencies_and_boost() {
        let tree = TempDir::new("cpu-freq");
        tree.write("cpu0/cpufreq/cpuinfo_max_freq", "5276318\n");
        tree.write("cpu0/cpufreq/cpuinfo_min_freq", "572131\n");
        tree.write("cpu0/cpufreq/scaling_driver", "amd-pstate-epp\n");
        tree.write("cpufreq/boost", "1\n");
        tree.write("cpuinfo", CPUINFO);

        let info = read_from(&tree.path().join("cpuinfo"), tree.path());
        assert_eq!(info.max_mhz.map(|mhz| mhz.round()), Some(5276.0));
        assert_eq!(info.min_mhz.map(|mhz| mhz.round()), Some(572.0));
        assert_eq!(info.boost, Some(true));
        assert_eq!(info.scaling_driver.as_deref(), Some("amd-pstate-epp"));
        assert_eq!(info.scaling_governor, None);
    }

    #[test]
    fn missing_files_give_an_empty_description() {
        let info = read_from(Path::new("/nonexistent/cpuinfo"), Path::new("/nonexistent"));
        assert!(info.model_name.is_empty());
        assert!(info.caches.is_empty());
        assert_eq!(info.max_mhz, None);
        assert_eq!(info.boost, None);
    }
}
