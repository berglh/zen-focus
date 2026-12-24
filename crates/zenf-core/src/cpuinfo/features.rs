//! The catalogue of instruction set and CPU features, with the kernel's flag names.

use super::{VENDOR_AMD, VENDOR_INTEL};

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

pub(super) fn is_catalogued(flag: &str) -> bool {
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
    use std::collections::BTreeSet;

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
}
