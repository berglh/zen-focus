//! CPU identity, topology, caches and instruction set flags.
//!
//! Everything comes from `/proc/cpuinfo` and sysfs, so no privileges are needed and no
//! `unsafe` code is involved. The flags are the names the kernel reports, which are the
//! features the kernel has enabled (a feature the CPU has but the kernel disabled does not
//! appear). Both paths can be overridden, which lets the tests use a fake tree.
//! References: <https://docs.kernel.org/admin-guide/cputopology.html> and
//! <https://docs.kernel.org/admin-guide/pm/cpufreq.html>
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

pub const DEFAULT_CPUINFO: &str = "/proc/cpuinfo";
pub const DEFAULT_CPU_DIR: &str = "/sys/devices/system/cpu";

pub const VENDOR_AMD: &str = "AuthenticAMD";
pub const VENDOR_INTEL: &str = "GenuineIntel";

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum CacheKind {
    Data,
    Instruction,
    Unified,
}

impl CacheKind {
    fn parse(text: &str) -> Option<Self> {
        match text {
            "Data" => Some(Self::Data),
            "Instruction" => Some(Self::Instruction),
            "Unified" => Some(Self::Unified),
            _ => None,
        }
    }
}

/// One kind of cache at one level, for example the L1 data cache of every core
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cache {
    pub level: u8,
    pub kind: CacheKind,
    /// Size of one instance in bytes
    pub size_bytes: u64,
    pub ways: Option<u32>,
    pub line_size: Option<u32>,
    /// How many separate caches of this kind there are (one per core for L1 and L2)
    pub instances: usize,
}

impl Cache {
    /// "L1 data", "L1 instruction" or "L2"
    pub fn title(&self) -> String {
        match self.kind {
            CacheKind::Data => format!("L{} data", self.level),
            CacheKind::Instruction => format!("L{} instruction", self.level),
            CacheKind::Unified => format!("L{}", self.level),
        }
    }

    /// For example "16 × 32 KiB (512 KiB total)", or "32 MiB" for a single cache
    pub fn capacity(&self) -> String {
        if self.instances > 1 {
            let total = self.size_bytes * self.instances as u64;
            format!(
                "{} × {} ({} total)",
                self.instances,
                format_bytes(self.size_bytes),
                format_bytes(total)
            )
        } else {
            format_bytes(self.size_bytes)
        }
    }

    /// For example "8-way, 64 B lines", when the kernel reports either
    pub fn geometry(&self) -> Option<String> {
        let parts: Vec<String> = [
            self.ways.map(|ways| format!("{ways}-way")),
            self.line_size.map(|line| format!("{line} B lines")),
        ]
        .into_iter()
        .flatten()
        .collect();
        (!parts.is_empty()).then(|| parts.join(", "))
    }
}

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
            .filter(|flag| !is_catalogued(flag))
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
        let (family, model) = (self.family?, self.model?);
        AMD_ARCHITECTURES
            .iter()
            .find(|entry| entry.family == family && (entry.first..=entry.last).contains(&model))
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
    info.caches = read_caches(cpu_dir);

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

fn read_caches(cpu_dir: &Path) -> Vec<Cache> {
    // Per (level, kind): the properties of one instance and the set of distinct sharing
    // lists, since every core in a cluster that shares a cache reports the same list
    let mut found: BTreeMap<(u8, CacheKind), (Cache, BTreeSet<String>)> = BTreeMap::new();

    let Ok(entries) = fs::read_dir(cpu_dir) else {
        return Vec::new();
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if !name.strip_prefix("cpu").is_some_and(is_number) {
            continue;
        }
        let Ok(indexes) = fs::read_dir(entry.path().join("cache")) else {
            continue;
        };
        for index in indexes.flatten() {
            let dir = index.path();
            let Some(level) = read_trimmed(&dir.join("level")).and_then(|v| v.parse::<u8>().ok())
            else {
                continue;
            };
            let Some(kind) = read_trimmed(&dir.join("type")).and_then(|v| CacheKind::parse(&v))
            else {
                continue;
            };
            let Some(size_bytes) = read_trimmed(&dir.join("size")).and_then(|v| parse_size(&v))
            else {
                continue;
            };
            let sharing =
                read_trimmed(&dir.join("shared_cpu_list")).unwrap_or_else(|| name.to_string());
            let (_, lists) = found.entry((level, kind)).or_insert_with(|| {
                let cache = Cache {
                    level,
                    kind,
                    size_bytes,
                    ways: read_trimmed(&dir.join("ways_of_associativity"))
                        .and_then(|v| v.parse().ok()),
                    line_size: read_trimmed(&dir.join("coherency_line_size"))
                        .and_then(|v| v.parse().ok()),
                    instances: 0,
                };
                (cache, BTreeSet::new())
            });
            lists.insert(sharing);
        }
    }

    found
        .into_values()
        .map(|(mut cache, lists)| {
            cache.instances = lists.len();
            cache
        })
        .collect()
}

fn is_number(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit())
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

/// Parse a sysfs cache size such as "32K", "1024K" or "32M" into bytes
fn parse_size(text: &str) -> Option<u64> {
    let (digits, multiplier) = match text.chars().last()? {
        'K' => (&text[..text.len() - 1], 1024),
        'M' => (&text[..text.len() - 1], 1024 * 1024),
        'G' => (&text[..text.len() - 1], 1024 * 1024 * 1024),
        _ => (text, 1),
    };
    digits.parse::<u64>().ok().map(|value| value * multiplier)
}

/// Binary units, exact when the value divides evenly: "32 KiB", "64 MiB", "1536 KiB"
pub fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["B", "KiB", "MiB", "GiB"];
    let mut value = bytes;
    let mut unit = 0;
    while value >= 1024 && value.is_multiple_of(1024) && unit < UNITS.len() - 1 {
        value /= 1024;
        unit += 1;
    }
    format!("{value} {}", UNITS[unit])
}

/// "5.28 GHz" or "572 MHz"
pub fn format_mhz(mhz: f64) -> String {
    if mhz >= 1000.0 {
        format!("{:.2} GHz", mhz / 1000.0)
    } else {
        format!("{mhz:.0} MHz")
    }
}

/// A microarchitecture and codename for a range of CPU model numbers in one family
#[derive(Clone, Copy, Debug)]
pub struct Architecture {
    pub family: u32,
    pub first: u32,
    pub last: u32,
    pub microarchitecture: &'static str,
    pub codename: &'static str,
}

const fn arch(
    family: u32,
    first: u32,
    last: u32,
    microarchitecture: &'static str,
    codename: &'static str,
) -> Architecture {
    Architecture {
        family,
        first,
        last,
        microarchitecture,
        codename,
    }
}

/// AMD family and model numbers (decimal, as `/proc/cpuinfo` prints them) to codenames.
/// The first match wins, so exact models go before the ranges that contain them. Cross-checked
/// against the models the `ryzen_smu` driver recognises. Several server and desktop parts
/// share one model number (Summit Ridge, Naples and Threadripper), so the desktop name is used.
/// Unknown models simply have no entry.
const AMD_ARCHITECTURES: &[Architecture] = &[
    // Family 17h: Zen, Zen+ and Zen 2
    arch(23, 0x01, 0x01, "Zen", "Summit Ridge"),
    arch(23, 0x08, 0x08, "Zen+", "Pinnacle Ridge"),
    arch(23, 0x11, 0x11, "Zen", "Raven Ridge"),
    arch(23, 0x18, 0x18, "Zen+", "Picasso"),
    arch(23, 0x20, 0x20, "Zen", "Dali"),
    arch(23, 0x31, 0x31, "Zen 2", "Castle Peak"),
    arch(23, 0x60, 0x60, "Zen 2", "Renoir"),
    arch(23, 0x68, 0x68, "Zen 2", "Lucienne"),
    arch(23, 0x71, 0x71, "Zen 2", "Matisse"),
    arch(23, 0x90, 0x90, "Zen 2", "Van Gogh"),
    // Family 19h: Zen 3 and Zen 4. AMD reserves 16 model numbers per generation.
    arch(25, 0x00, 0x07, "Zen 3", "Milan"),
    arch(25, 0x08, 0x0F, "Zen 3", "Chagall"),
    arch(25, 0x10, 0x17, "Zen 4", "Genoa"),
    arch(25, 0x18, 0x1F, "Zen 4", "Storm Peak"),
    arch(25, 0x20, 0x2F, "Zen 3", "Vermeer"),
    arch(25, 0x40, 0x4F, "Zen 3+", "Rembrandt"),
    arch(25, 0x50, 0x5F, "Zen 3", "Cezanne"),
    arch(25, 0x60, 0x6F, "Zen 4", "Raphael"),
    arch(25, 0x75, 0x75, "Zen 4", "Hawk Point"),
    arch(25, 0x70, 0x7F, "Zen 4", "Phoenix"),
    // Family 1Ah: Zen 5
    arch(26, 0x20, 0x2F, "Zen 5", "Strix Point"),
    arch(26, 0x40, 0x4F, "Zen 5", "Granite Ridge"),
    arch(26, 0x60, 0x6F, "Zen 5", "Strix Point"),
    arch(26, 0x70, 0x7F, "Zen 5", "Strix Halo"),
];

/// A documented instruction set or CPU feature, named as the kernel names the flag
#[derive(Clone, Copy, Debug)]
pub struct Feature {
    pub flag: &'static str,
    pub description: &'static str,
    /// When set, the feature only exists on this vendor, so its absence is not worth showing
    /// on another vendor's CPU
    pub vendor: Option<&'static str>,
}

impl Feature {
    pub fn applies_to(&self, vendor_id: &str) -> bool {
        self.vendor.is_none_or(|vendor| vendor == vendor_id)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct FeatureGroup {
    pub title: &'static str,
    pub features: &'static [Feature],
}

const fn any(flag: &'static str, description: &'static str) -> Feature {
    Feature {
        flag,
        description,
        vendor: None,
    }
}

const fn amd(flag: &'static str, description: &'static str) -> Feature {
    Feature {
        flag,
        description,
        vendor: Some(VENDOR_AMD),
    }
}

const fn intel(flag: &'static str, description: &'static str) -> Feature {
    Feature {
        flag,
        description,
        vendor: Some(VENDOR_INTEL),
    }
}

fn is_catalogued(flag: &str) -> bool {
    FEATURE_GROUPS
        .iter()
        .flat_map(|group| group.features)
        .any(|feature| feature.flag == flag)
}

pub const FEATURE_GROUPS: &[FeatureGroup] = &[
    FeatureGroup {
        title: "Vector and SIMD",
        features: &[
            any("mmx", "MMX: 64-bit integer SIMD"),
            any("sse", "SSE: 128-bit single-precision SIMD"),
            any("sse2", "SSE2: 128-bit double-precision and integer SIMD"),
            any("pni", "SSE3 (the kernel calls it pni)"),
            any("ssse3", "Supplemental SSE3"),
            any("sse4_1", "SSE4.1"),
            any("sse4_2", "SSE4.2: string and CRC32 instructions"),
            amd(
                "sse4a",
                "SSE4a: AMD bit-field and streaming store instructions",
            ),
            any("avx", "AVX: 256-bit floating-point SIMD"),
            any("avx2", "AVX2: 256-bit integer SIMD"),
            any("fma", "FMA3: fused multiply-add"),
            any("f16c", "F16C: half-precision float conversion"),
            any(
                "avx_vnni",
                "AVX-VNNI: 256-bit neural network integer instructions",
            ),
            any("avx512f", "AVX-512 Foundation: 512-bit SIMD"),
            any("avx512dq", "AVX-512 doubleword and quadword instructions"),
            any("avx512cd", "AVX-512 conflict detection"),
            any("avx512bw", "AVX-512 byte and word instructions"),
            any("avx512vl", "AVX-512 vector length extensions"),
            any("avx512ifma", "AVX-512 integer fused multiply-add"),
            any("avx512vbmi", "AVX-512 vector byte manipulation"),
            any("avx512_vbmi2", "AVX-512 vector byte manipulation 2"),
            any("avx512_vnni", "AVX-512 vector neural network instructions"),
            any("avx512_bitalg", "AVX-512 bit algorithms"),
            any("avx512_vpopcntdq", "AVX-512 vector population count"),
            any("avx512_bf16", "AVX-512 bfloat16 instructions"),
            any("avx512_vp2intersect", "AVX-512 vector pair intersection"),
        ],
    },
    FeatureGroup {
        title: "Integer and bit manipulation",
        features: &[
            any("popcnt", "POPCNT: population count"),
            any("abm", "ABM: advanced bit manipulation (LZCNT)"),
            any("bmi1", "BMI1: bit manipulation instructions"),
            any("bmi2", "BMI2: bit manipulation instructions 2 (PDEP, PEXT)"),
            any("adx", "ADX: multi-precision add-carry"),
            any("movbe", "MOVBE: byte-swapping load and store"),
            any("cx16", "CMPXCHG16B: 128-bit compare and exchange"),
            any("lahf_lm", "LAHF and SAHF in 64-bit mode"),
        ],
    },
    FeatureGroup {
        title: "Cryptography and random numbers",
        features: &[
            any("aes", "AES-NI: AES encryption and decryption"),
            any("vaes", "VAES: AES on wide vector registers"),
            any(
                "pclmulqdq",
                "PCLMULQDQ: carry-less multiplication (GCM, CRC)",
            ),
            any(
                "vpclmulqdq",
                "VPCLMULQDQ: carry-less multiplication on wide vectors",
            ),
            any("sha_ni", "SHA-1 and SHA-256 instructions"),
            any("gfni", "GFNI: Galois field instructions"),
            any("rdrand", "RDRAND: hardware random numbers"),
            any("rdseed", "RDSEED: hardware random seed"),
        ],
    },
    FeatureGroup {
        title: "Virtualisation",
        features: &[
            amd("svm", "AMD-V: hardware virtualisation"),
            amd("npt", "Nested page tables"),
            amd("avic", "Advanced virtual interrupt controller"),
            amd("vgif", "Virtual global interrupt flag"),
            amd("nrip_save", "Next RIP saved on VM exit"),
            amd("vmcb_clean", "VMCB clean bits"),
            amd("flushbyasid", "Flush by address space ID"),
            amd("decodeassists", "Decode assists"),
            amd("tsc_scale", "TSC rate scaling for guests"),
            amd("pausefilter", "Pause intercept filter"),
            amd("pfthreshold", "Pause filter threshold"),
            amd("v_vmsave_vmload", "Virtualised VMSAVE and VMLOAD"),
            amd("lbrv", "Last branch record virtualisation"),
            intel("vmx", "VT-x: hardware virtualisation"),
            intel("ept", "Extended page tables"),
            intel("vpid", "Virtual processor identifiers"),
            intel("flexpriority", "APIC virtualisation priority"),
            any("hypervisor", "Running under a hypervisor"),
        ],
    },
    FeatureGroup {
        title: "Security",
        features: &[
            any("nx", "No-execute page protection"),
            any("smep", "Supervisor mode execution prevention"),
            any("smap", "Supervisor mode access prevention"),
            any("umip", "User-mode instruction prevention"),
            any("pku", "Memory protection keys"),
            any("ospke", "Memory protection keys enabled by the OS"),
            any(
                "user_shstk",
                "User-mode shadow stack (control-flow enforcement)",
            ),
            any("ibrs", "Indirect branch restricted speculation"),
            any("ibpb", "Indirect branch prediction barrier"),
            any("stibp", "Single thread indirect branch predictors"),
            any("ssbd", "Speculative store bypass disable"),
            amd("sme", "Secure memory encryption"),
            amd("sev", "Secure encrypted virtualisation"),
            amd("sev_es", "SEV encrypted state"),
            amd("sev_snp", "SEV secure nested paging"),
        ],
    },
    FeatureGroup {
        title: "Memory and state management",
        features: &[
            any("pdpe1gb", "1 GiB pages"),
            any("clflush", "CLFLUSH: cache line flush"),
            any("clflushopt", "CLFLUSHOPT: optimised cache line flush"),
            any("clwb", "CLWB: cache line write back"),
            amd("clzero", "CLZERO: zero a cache line"),
            any("wbnoinvd", "WBNOINVD: write back without invalidating"),
            any("invpcid", "INVPCID: invalidate by process context ID"),
            any("erms", "Enhanced REP MOVSB and STOSB"),
            any("fsrm", "Fast short REP MOV"),
            any("fsgsbase", "Read and write FS and GS base from user mode"),
            any("monitor", "MONITOR and MWAIT"),
            amd("mwaitx", "MWAITX: monitor wait with timeout"),
            any("xsave", "XSAVE: extended state save"),
            any("xsaveopt", "XSAVEOPT"),
            any("xsavec", "XSAVEC: compacted XSAVE"),
            any("xsaves", "XSAVES: supervisor XSAVE"),
            any("xgetbv1", "XGETBV with ECX=1"),
        ],
    },
    FeatureGroup {
        title: "Power, performance monitoring and resources",
        features: &[
            amd("cpb", "Core performance boost"),
            amd("hw_pstate", "Hardware P-states"),
            any("constant_tsc", "Time-stamp counter runs at a constant rate"),
            any(
                "nonstop_tsc",
                "Time-stamp counter does not stop in deep sleep",
            ),
            any(
                "aperfmperf",
                "APERF and MPERF counters (effective frequency)",
            ),
            any("rapl", "Running average power limit energy counters"),
            amd("ibs", "Instruction-based sampling"),
            amd("perfctr_core", "Core performance counters"),
            amd("perfctr_nb", "Northbridge performance counters"),
            amd("perfctr_llc", "Last-level cache performance counters"),
            amd("rdpru", "RDPRU: read processor register at user level"),
            amd("smca", "Scalable machine check architecture"),
            amd("succor", "Software uncorrectable error containment"),
            any("cqm", "Cache quality-of-service monitoring"),
            any("cat_l3", "L3 cache allocation technology"),
            any("cdp_l3", "L3 code and data prioritisation"),
            any("mba", "Memory bandwidth allocation"),
        ],
    },
    FeatureGroup {
        title: "Platform",
        features: &[
            any("fpu", "x87 floating-point unit"),
            any("lm", "64-bit long mode"),
            any("tsc", "Time-stamp counter"),
            any("msr", "Model-specific registers"),
            any("apic", "On-chip APIC"),
            any("x2apic", "x2APIC: extended APIC mode"),
            any("ht", "Multiple logical processors per package (SMT)"),
        ],
    },
];

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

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

    struct Tree(PathBuf);

    impl Tree {
        fn new(test: &str) -> Self {
            let path = std::env::temp_dir().join(format!("zenf-cpu-{test}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        fn write(&self, file: &str, text: &str) {
            let path = self.0.join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }

        fn cache(&self, cpu: u32, index: u32, level: u32, kind: &str, size: &str, shared: &str) {
            let dir = format!("cpu{cpu}/cache/index{index}");
            self.write(&format!("{dir}/level"), &format!("{level}\n"));
            self.write(&format!("{dir}/type"), &format!("{kind}\n"));
            self.write(&format!("{dir}/size"), &format!("{size}\n"));
            self.write(&format!("{dir}/shared_cpu_list"), &format!("{shared}\n"));
            self.write(&format!("{dir}/ways_of_associativity"), "8\n");
            self.write(&format!("{dir}/coherency_line_size"), "64\n");
        }
    }

    impl Drop for Tree {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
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
    fn catalogue_has_no_duplicate_flags() {
        let mut seen = BTreeSet::new();
        for feature in FEATURE_GROUPS.iter().flat_map(|group| group.features) {
            assert!(seen.insert(feature.flag), "duplicate flag {}", feature.flag);
        }
    }

    #[test]
    fn vendor_specific_features_apply_only_to_their_vendor() {
        let svm = amd("svm", "x");
        assert!(svm.applies_to(VENDOR_AMD));
        assert!(!svm.applies_to(VENDOR_INTEL));
        assert!(any("avx2", "x").applies_to(VENDOR_INTEL));
    }

    #[test]
    fn parses_and_formats_sizes() {
        assert_eq!(parse_size("32K"), Some(32 * 1024));
        assert_eq!(parse_size("32768K"), Some(32 * 1024 * 1024));
        assert_eq!(parse_size("2M"), Some(2 * 1024 * 1024));
        assert_eq!(parse_size("junk"), None);
        assert_eq!(format_bytes(32 * 1024), "32 KiB");
        assert_eq!(format_bytes(32 * 1024 * 1024), "32 MiB");
        assert_eq!(format_bytes(1536 * 1024), "1536 KiB");
        assert_eq!(format_bytes(100), "100 B");
    }

    fn amd_cpu(family: u32, model: u32) -> CpuInfo {
        CpuInfo {
            vendor_id: VENDOR_AMD.to_owned(),
            family: Some(family),
            model: Some(model),
            ..CpuInfo::default()
        }
    }

    #[test]
    fn names_the_amd_architecture_from_family_and_model() {
        let name = |family, model| {
            amd_cpu(family, model)
                .architecture()
                .map(|a| (a.microarchitecture, a.codename))
        };
        // The two machines this project targets, and the driver's exact models
        assert_eq!(name(25, 33), Some(("Zen 3", "Vermeer")));
        assert_eq!(name(26, 68), Some(("Zen 5", "Granite Ridge")));
        assert_eq!(name(25, 0x61), Some(("Zen 4", "Raphael")));
        assert_eq!(name(25, 0x75), Some(("Zen 4", "Hawk Point")));
        assert_eq!(name(25, 0x74), Some(("Zen 4", "Phoenix")));
        assert_eq!(name(26, 0x24), Some(("Zen 5", "Strix Point")));
        assert_eq!(name(25, 0xFF), None);
        assert_eq!(name(99, 1), None);
    }

    #[test]
    fn other_vendors_have_no_architecture() {
        let mut info = amd_cpu(25, 33);
        info.vendor_id = VENDOR_INTEL.to_owned();
        assert!(info.architecture().is_none());
    }

    #[test]
    fn architecture_ranges_are_ordered() {
        for entry in AMD_ARCHITECTURES {
            assert!(entry.first <= entry.last, "{}", entry.codename);
        }
    }

    #[test]
    fn formats_frequencies() {
        assert_eq!(format_mhz(5276.3179), "5.28 GHz");
        assert_eq!(format_mhz(572.131), "572 MHz");
    }

    #[test]
    fn counts_cache_instances_by_distinct_sharing_list() {
        let tree = Tree::new("caches");
        // Two cores sharing one L1d each (SMT siblings 0 and 2), and a second pair 1 and 3
        for (cpu, l1, l3) in [(0, "0,2", "0-3"), (1, "1,3", "0-3"), (2, "0,2", "0-3")] {
            tree.cache(cpu, 0, 1, "Data", "32K", l1);
            tree.cache(cpu, 1, 1, "Instruction", "32K", l1);
            tree.cache(cpu, 2, 3, "Unified", "32768K", l3);
        }
        tree.write("not_a_cpu/cache/index0/level", "9\n");

        let caches = read_caches(&tree.0);
        let titles: Vec<String> = caches.iter().map(Cache::title).collect();
        assert_eq!(titles, ["L1 data", "L1 instruction", "L3"]);
        assert_eq!(caches[0].instances, 2);
        assert_eq!(caches[2].instances, 1);
        assert_eq!(caches[0].capacity(), "2 × 32 KiB (64 KiB total)");
        assert_eq!(caches[0].geometry().as_deref(), Some("8-way, 64 B lines"));
        assert_eq!(caches[2].capacity(), "32 MiB");
    }

    #[test]
    fn reads_frequencies_and_boost() {
        let tree = Tree::new("freq");
        tree.write("cpu0/cpufreq/cpuinfo_max_freq", "5276318\n");
        tree.write("cpu0/cpufreq/cpuinfo_min_freq", "572131\n");
        tree.write("cpu0/cpufreq/scaling_driver", "amd-pstate-epp\n");
        tree.write("cpufreq/boost", "1\n");
        let cpuinfo = tree.0.join("cpuinfo");
        fs::write(&cpuinfo, CPUINFO).unwrap();

        let info = read_from(&cpuinfo, &tree.0);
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
