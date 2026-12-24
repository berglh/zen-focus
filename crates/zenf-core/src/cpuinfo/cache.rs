//! Cache sizes and sharing, read from `/sys/devices/system/cpu/cpu*/cache`.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use super::read_trimmed;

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

pub(super) fn read_caches(cpu_dir: &Path) -> Vec<Cache> {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::TempDir;

    fn write_cache(
        dir: &TempDir,
        cpu: u32,
        index: u32,
        level: u32,
        kind: &str,
        size: &str,
        shared: &str,
    ) {
        let cache = format!("cpu{cpu}/cache/index{index}");
        dir.write(&format!("{cache}/level"), format!("{level}\n"));
        dir.write(&format!("{cache}/type"), format!("{kind}\n"));
        dir.write(&format!("{cache}/size"), format!("{size}\n"));
        dir.write(&format!("{cache}/shared_cpu_list"), format!("{shared}\n"));
        dir.write(&format!("{cache}/ways_of_associativity"), "8\n");
        dir.write(&format!("{cache}/coherency_line_size"), "64\n");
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

    #[test]
    fn counts_cache_instances_by_distinct_sharing_list() {
        let tree = TempDir::new("cpu-caches");
        // Two cores sharing one L1d each (SMT siblings 0 and 2), and a second pair 1 and 3
        for (cpu, l1, l3) in [(0, "0,2", "0-3"), (1, "1,3", "0-3"), (2, "0,2", "0-3")] {
            write_cache(&tree, cpu, 0, 1, "Data", "32K", l1);
            write_cache(&tree, cpu, 1, 1, "Instruction", "32K", l1);
            write_cache(&tree, cpu, 2, 3, "Unified", "32768K", l3);
        }
        tree.write("not_a_cpu/cache/index0/level", "9\n");

        let caches = read_caches(tree.path());
        let titles: Vec<String> = caches.iter().map(Cache::title).collect();
        assert_eq!(titles, ["L1 data", "L1 instruction", "L3"]);
        assert_eq!(caches[0].instances, 2);
        assert_eq!(caches[2].instances, 1);
        assert_eq!(caches[0].capacity(), "2 × 32 KiB (64 KiB total)");
        assert_eq!(caches[0].geometry().as_deref(), Some("8-way, 64 B lines"));
        assert_eq!(caches[2].capacity(), "32 MiB");
    }
}
