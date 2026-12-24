//! AMD family and model numbers to microarchitecture and codename.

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

/// The architecture of an AMD processor, if its family and model are in the table
pub(super) fn lookup(family: u32, model: u32) -> Option<&'static Architecture> {
    AMD_ARCHITECTURES
        .iter()
        .find(|entry| entry.family == family && (entry.first..=entry.last).contains(&model))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_the_amd_architecture_from_family_and_model() {
        let name = |family, model| lookup(family, model).map(|a| (a.microarchitecture, a.codename));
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
    fn architecture_ranges_are_ordered() {
        for entry in AMD_ARCHITECTURES {
            assert!(entry.first <= entry.last, "{}", entry.codename);
        }
    }
}
