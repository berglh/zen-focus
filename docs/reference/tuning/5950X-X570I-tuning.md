# Tuning Voltage Curves on an AMD Zen 3 5950X<!-- omit from toc -->

<img align="right" height="240"  src="../../../crates/zenf-ui/resources/icons/scalable/categories/zenf-pbo-symbolic.svg" />

### Topics<!-- omit from toc -->
- [Introduction](#introduction)
- [Tuning Instruments](#tuning-instruments)
- [Methodology](#methodology)
- [Investigation](#investigation)
  - [1. Stock baseline](#1-stock-baseline)
  - [2. Raising the PBO limits](#2-raising-the-pbo-limits)
  - [3. Boost override: no effect on its own](#3-boost-override-no-effect-on-its-own)
  - [4. Curve Optimizer](#4-curve-optimizer)
  - [5. Finding the PPT sweet spot](#5-finding-the-ppt-sweet-spot)
  - [6. TDC](#6-tdc)
  - [7. EDC sweep](#7-edc-sweep)
- [Final Settings and Results](#final-settings-and-results)
- [Tuning Memory](#tuning-memory)
- [Lessons](#lessons)
- [Caveats](#caveats)
- [Voltage Frequency Curves](#voltage-frequency-curves)
  - [Methodology](#methodology-1)
  - [Voltage-Frequency Measurements](#voltage-frequency-measurements)
  - [Smoothed Voltage-Frequency Curves](#smoothed-voltage-frequency-curves)
- [Troubleshooting](#troubleshooting)
  - [Machine Check Exceptions](#machine-check-exceptions)
  - [Checking for MCE errors](#checking-for-mce-errors)
  - [Checking for general errors](#checking-for-general-errors)
- [Appendix: How Power Delivery Works](#appendix-how-power-delivery-works)

## Introduction

**Platform:** Ryzen 9 5950X, ROG STRIX X570-I GAMING, NZXT Kraken 240 mm AIO.

**Goal:** more single-core and all-core performance without the heat and power of "unlimited" PBO. The primary focus is collecting significant datapoints to support the findings.

**Result:** 17% higher all-core clocks and 19% more work done than stock, single-core boost past 5 GHz, and lower temperatures than a 210 W setup that performed worse. **Note**: 210W was actually better after undervolting, but was at the edge of the thermal limit of the CPU.

## Tuning Instruments

**PBO limits.** Precision Boost Overdrive raises clocks until one of three limits is reached:

| Limit | What it caps | Stock (5950X) |
|---|---|---|
| PPT | Package power, in watts | 142 W |
| TDC | Sustained current the VRM delivers, in amps | 95 A |
| EDC | Peak current for short bursts, in amps | 140 A |

Raising them only helps all-core loads. A single busy core draws 8–9 W stock, nowhere near any limit. With tuning, a single core on Zen 3 can consume north of 20 W under full-load.

**Curve Optimizer.** Each core has a factory voltage-frequency curve: the voltage it requests at each clock. Curve Optimizer shifts that curve per core. A negative offset asks for less voltage at every clock. Boost on Zen 3 stops when a core reaches its voltage ceiling or its power/current limits, so less voltage per clock means a higher clock before either is reached. Too large an offset makes a core unstable, usually at light loads rather than under stress.

**Boost override.** Raises the maximum clock the firmware will request, here by +200 MHz. It only helps a core that already reaches the stock ceiling.

## Methodology

- **Platform:** BIOS 5044 at optimised defaults, Ubuntu 26.10, kernel 7.3, SMU firmware 56.76.0. Memory stayed at JEDEC defaults (DDR4-2133, FCLK 1067 MHz) during CPU tuning, leaving more of the power budget for the cores. It was tuned last (see below).
- **Telemetry:** the `ryzen_smu` kernel driver's PM table, read 10×/s without root. It reports the effective clock per core, the requested clock, per-core power and voltage, and live PPT, TDC and EDC values. Board sensors added VRM and coolant temperatures.
- **Single-core test:** a tight `nop` loop pinned to one core at a time, 6 s per core. This drives cores to their maximum frequency.
- **All-core test:** `stress-ng --cpu 0 --cpu-method matrixprod --verify` on all 32 threads for 60 s, first 5 s discarded. `--verify` catches calculation errors from an unstable undervolt. Bogo-ops/s measured work completed.
- **Fair comparisons:** every run started with coolant at 38.5 °C or below, important settings were run twice, and only one variable changed at a time.
- **Fast iteration:** PPT, TDC and EDC were changed at runtime through SMU commands via the `ryzen_smu` kernel module, so each step needed no reboot. The PM table confirmed every change.

Two checks made the data trustworthy. The kernel's frequency counters and the SMU's effective clock agreed to within 5 MHz. Repeat runs differed by ~6 MHz single-core and under 10 MHz all-core, so any change of 20 MHz or more is considered significant.

## Investigation

### 1. Stock baseline

At stock, the best core (core 2) held 4984 MHz and the weakest 4707 MHz. All-core settled at **3767 MHz on 122 W**, held there by the 95 A TDC limit, at only 62 °C. The chip had significant thermal headroom.

### 2. Raising the PBO limits

Raising all three limits together lifted all-core quickly: 4047 MHz at 120 A, 4186 MHz at 135 A. Then it stopped. At 230 W / 160 A the CPU drew only 186 W and 137 A, with no limit reached and 11 °C to spare. **Power was no longer the constraint. Voltage was.**

### 3. Boost override: no effect on its own

Setting PBO boost override to +200 MHz raised the ceiling the kernel reports (5086 → 5276 MHz), but no core asked for more. No core was reaching even the stock ceiling, so a higher one changed nothing. The override needs Curve Optimizer to give cores the voltage headroom to use it.

### 4. Curve Optimizer

Curve Optimizer shifts the voltage/frequency curve per core. The curve also has a temperature component: at the same voltage, lower temperature allows higher frequency. Each `1` offset in Curve Optimizer equates to roughly 3–5 mV.

| Offset | Single-core (mean of 16) | All-core |
|---|---|---|
| −5, all cores | +16 MHz | +40 MHz |
| −10, all cores | +41 MHz over −5 | +30 MHz over −5; core 2 passes 5 GHz |
| Per core (below) | +47 MHz over −10; CCD1 +72 | +73 MHz over −10 |

Per-core voltage readings showed which cores were held by the voltage ceiling: core 2 and all of CCD1 peaked at 1.49–1.50 V. CCD1 took the largest offset (−20) and gained the most. The two fastest cores (2 and 7) stayed at −10.

| Cores | Offset |
|---|---|
| 2, 7 (fastest) | −10 |
| 0 | −13 |
| 1, 3, 4, 5, 6 | −15 |
| 8–15 (CCD1) | −20 |

> [!warning]
> These offsets proved unstable in later testing. Use Linux CoreCycler or similar to verify stability at high sustained load. This is a feature hoped to be built into Zen Focus. Even if stable under load, the CPU can be unstable at low load. Curve Shaper on Zen 5 addresses this by allowing different offsets at various load/temperature regimes. On Zen 3, offsets affect the entire voltage/frequency/temperature curve.

### 5. Finding the PPT sweet spot

> [!note]
> Before tuning power, it's useful to understand [How Power Delivery Works](#appendix-how-power-delivery-works) which is detailed in the appendix.

> **PPT** (Package Power Tracking) is the maximum socket power limit, in watts, that a Ryzen processor package may draw before boost clocks are throttled.

Once the curve is tuned and stable, the next limit to find is the maximum PPT before thermal throttling. Set TDC well above what your cooling can sustain; otherwise TDC caps PPT first (e.g., TDC 50 A will prevent the CPU from ever reaching a 200 W PPT setting).

On Zen 3 the default Tctl (T-junction) limit is 90 °C. When Tctl reaches it, the CPU reduces VRM current, which lowers PPT and thus frequency. Hitting that ceiling hurts performance because the resulting current fluctuations drop core clocks. Watch Tctl, TDC and VRM temperature during testing: if the minimum current drops sharply at high power levels, either the cooling or the motherboard VRMs can't handle the load. In this case the transition happened around 210–215 W: a 1-minute all-core load could be sustained without significant current reduction, but at 220 W the amperage dropped aggressively at least once to protect the CPU, and benchmark results suffered.

Run a benchmark with a performance output at each power level (e.g. `stress-ng`), doing several passes and logging PPT, TDC and EDC throughout. At 220 W the CPU drew under 150 A on TDC, so that was a good test target. Once you know the maximum power your cooling can handle, use that as your baseline. You can then back off PPT and/or lower Tj-max to a comfortable value, but knowing your cooling limit defines the upper bound.

A PPT sweep from 150 to 200 W showed a clear knee in clocks per watt:

| PPT | All-core | Gain per extra watt | Tctl peak |
|---|---|---|---|
| 150 W | 4216 MHz | | 69.5 °C |
| 170 W | 4362 MHz | 7.0 MHz/W | 74.9 °C |
| 180 W | 4402 MHz | 4.0 MHz/W | 77.8 °C |
| 200 W | 4432 MHz | 1.5 MHz/W | 81.8 °C |

Below 170 W every watt is worth about 7 MHz. Above 180 W it's under 2 MHz. **180 W is the last step that provides a significant performance increase for the extra heat.**

### 6. TDC

> **TDC** (Thermal Design Current) is the maximum sustained current, in amps, that a motherboard's VRM can deliver under thermally constrained conditions.

Once you've found the optimal PPT in step 5, set TDC to roughly 10 A above the sustained TDC drawn at that PPT. This keeps you just below the Tj-max ceiling without hitting it. This should be safe, though some boards with weaker VRMs may not sustain high current for long so your mileage may vary. Setting TDC too low will limit PPT entirely.

### 7. EDC sweep

> **EDC** (Electrical Design Current) is the maximum peak current, in amps, that a motherboard's VRM can deliver to an AMD Ryzen CPU during short bursts or transient spikes.

EDC is the maximum current available for short-duration workloads, i.e. PBO core boosting. Counterintuitively, *reducing* EDC limits the amperage each core can draw, which lowers temperature. Combined with undervolting, this can yield higher single-core boost clocks. The EDC budget is roughly divided across all cores, so if the CPU is allowed to run at higher total amps, PBO will consume them, raising temperature. Reducing total EDC can therefore improve overall performance, even under all-core loads.

> [!important]
> Measure performance per clock cycle to confirm the gain is genuine. Clock stretching can make the CPU appear to run at a target frequency when it isn't actually completing cycles at that rate.

Lowering EDC raised the all-core clock at the same power. At 170 W, EDC 140 A beat 190 A by **98 MHz** in alternating runs, with power, current and temperature unchanged.

A higher clock at the same power deserved suspicion, so the next sweep measured work done as well as clocks. At 180 W:

| EDC | All-core | Work done | Work per MHz |
|---|---|---|---|
| 190 A | 4324 MHz | 21,808 ops/s | 5.04 |
| 140 A | 4400 MHz | 22,204 ops/s (+1.8%) | 5.05 |
| 120 A | 4416 MHz | 22,285 ops/s (+2.2%) | 5.05 |
| 100 A | 4469 MHz | 20,244 ops/s (−7.2%) | **4.53** |

Down to 120 A the gain is legitimate with work rising with the clock. At 100 A the clock looks better but work falls 7%, because the CPU throttles instructions to respect the current limit. **The clock reading alone doesn't tell you whether the CPU is doing more work.**

> [!note]
> With EDC at 120 A, TDC was still pulling 135 A, which effectively clamps EDC to match it. Even so, the lower EDC still performed significantly better.

## Final Settings and Results

**Update:** I settled on 190 W for daily use, because at that level the CPU never reaches Tj-max and I can also set Tj-max to 85 °C, which I feel more comfortable with. The results are slightly better. For benchmark runs I increase PPT to 210 W and set Tj-max to 90 °C for maximum all-core PBO which with undervolting the system can handle in a stable fashion.

| Setting | Value |
|---|---|
| PPT / TDC / EDC | 180 W / 150 A / 120 A |
| Curve Optimizer | per core, as above |
| Boost override | +200 MHz |
| PBO scalar | Auto or 1× |
| Thermal limit | 85 °C |

| | Stock | 210 W, tuned curve | **Final, 180 W** |
|---|---|---|---|
| Best core | 4984 MHz | 5020 MHz | **5021 MHz** (peak 5025) |
| Single-core, mean of 16 | 4802 MHz | 4907 MHz | **4919 MHz** |
| All-core | 3767 MHz | 4402 MHz | **4421 MHz** |
| Work done | 18,850 ops/s | | **22,396 ops/s** |
| Package power | 122 W | 197 W | **180 W** |
| Tctl peak | 61.8 °C | 80.9 °C | **77.2 °C** |
| VRM peak | 52 °C | 60 °C | **60 °C** |

The final setup matches or beats the 210 W configuration on every count while drawing 17 W less and running 3.7 °C cooler. Against stock: +654 MHz all-core (+17.4%), +18.8% work done, +117 MHz average single-core, and +157 MHz across CCD1, the weaker die. A heavier cache and memory stress test peaked at 83.2 °C on the hottest CCD, inside the 85 °C limit. All runs passed stress-ng's verification.

## Tuning Memory

With the CPU settled, memory was tuned last. The kit is G.Skill 32 GB (2 × 16 GB) Samsung B-die rated at DDR4-3600. It was overclocked to DDR4-3733 for a 1:1 ratio with FCLK at 1866 MHz, with the SoC at 1.05 V, DRAM at 1.385 V and tuned timings. 1866 MHz is this chip's FCLK ceiling and is unstable at 1900+ MHz. PBO limits stayed at 180 / 150 / 120.

| | JEDEC (DDR4-2133) | DDR4-3733, FCLK 1866 |
|---|---|---|
| SoC power | 4.8 W | **16.0 W** |
| Core power | 157.8 W | **150.9 W** |
| All-core | 4421 MHz | **4392 MHz** (−0.7%) |
| Work done (compute) | 22,396 ops/s | 22,300 ops/s (−0.4%) |
| TDC | 135.8 A | 131.7 A |
| Tctl peak | 77.2 °C | 75.6 °C |
| Single-core, mean of 16 | 4919 MHz | 4913 MHz |

> [!note]
> Whether memory should be tuned before or after PBO limits, Curve Optimizer and the boost override is an open question. Tuning it first settles one source of instability before the CPU work begins, and the CPU is then tuned within the power budget it will really have. On the other hand, the CPU settings are then optimised against an overclocked memory configuration rather than a standard one, which may introduce system instability during the testing campaign and make it harder to distinguish undervolt instability from memory instability. Your mileage may vary.

PPT caps the whole package; cores and SoC together. The SoC includes the Infinity Fabric, I/O hub that connects things such as PCIe, and the memory controller. Any extra power they draw comes out of the SoC PPT budget. The DRAM itself is powered by the board, outside PPT. At DDR4-3733 the fabric and memory controller drew 11 W more, and that came straight out of the cores' share of the 180 W: 7 W less core power and 29 MHz less all-core. Single-core boost was unaffected, since one core is nowhere near the package limit.

The compute benchmark barely touches memory, so this shows the cost side only. Memory-bound work gains far more from the faster memory and fabric than it loses here. If all-core clocks matter, raise PPT by roughly the SoC's increase: about 10 W at this point on the curve.

## Lessons

1. **Find the real limit first.** Stock all-core was capped by PPT and TDC, then by voltage. Raising limits past the voltage ceiling just adds heat. Avoid hitting Tj-max in all-core workloads to maximise actual compute performance.
2. **Curve Optimizer provides the largest impact.** It improved both single-core and all-core boost. The boost override did nothing until the curve gave cores the voltage headroom to use it.
3. **Tune per core.** The weaker CCD was stable with twice the offset of the best cores and gained the most.
4. **Stop at the knee.** Diminishing returns hit at 180 W. The last 20 W bought 30 MHz. Only run higher PPT for benchmark runs; daily use should be comfortably below, in this case 180–190 W.
5. **Measure work, not just clocks.** A low EDC raised clocks while cutting benchmark throughput by 7%.
6. **PPT includes the SoC.** Faster memory and fabric took 11 W of the 180 W budget from the cores.

## Caveats

- Every chip is different. These offsets and limits suit this 5950X and won't transfer directly.
- Memory ran at JEDEC defaults during CPU tuning. Faster memory changes SoC power and can move the PPT trade-off slightly. This was deliberately avoided to ensure maximum power budget for tuning PBO limits and Curve Optimizer. The final memory configuration was benchmarked afterwards to show its impact (see above). That was a single run, so its single-core differences are within noise.
- Curve Optimizer stability is proven under stress here, but light-load and idle stability needs longer testing, since that's where undervolting usually fails. Typically, the best-ranked cores are more susceptible to stability issues.
- The PM table offsets are specific to table version `0x380805` (Vermeer). The table's EDC field reports the limit rather than a measured current, so EDC effects were judged by clocks and work done.

## Voltage Frequency Curves

The voltage frequency curve was plotted from stock to the final tuned configuration. This allows for a visual comparison of how the tuning affected the voltage and frequency behavior of each core across the different CCDs.

### Methodology

The HSPM SMU mailbox was used to limit the boost frequency for each CCD, ensuring that the voltage-frequency measurements reflect the tuned configuration accurately. A series of single-core no-op tests were conducted to capture the voltage and frequency behavior of each core on each CCD under the stock and tuned settings. 

The resulting data is bucketed into frequency bins, and the votlage of the cores within each bin and CCD is averaged together to create a clear representation of the voltage-frequency relationship for each CCD.

A normalized representation of the curves is shown at a fixed temperature of 50 °C for a more equal comparisson of the silicon quality across cores, allowing for a clearer comparison of the tuning effects across different CCDs.

### Voltage-Frequency Measurements

<a href="curve/results/compare_single_noop_ccd0.svg" target="_blank" rel="noopener"><img src="curve/results/compare_single_noop_ccd0.svg" alt="Stock and tuned voltage-frequency curves for CCD0" width="100%" /></a>

On CCD0, the actual cores that can hit the higher frequencies are less (1 to 2 cores only) at stock settings, and the ones that do are efficient out of the factory. This results in the dogleg shape in the voltage-frequency curve. With the tuning, it is bringing up the performance of the other cores so more of them can hit higher boost frequencies giving us a smoother curve at a lower voltage and temperature.

<a href="curve/results/compare_single_noop_ccd1.svg" target="_blank" rel="noopener"><img src="curve/results/compare_single_noop_ccd1.svg" alt="Stock and tuned voltage-frequency curves for CCD1" width="100%" /></a>

The quality of the silicon on CCD1 is generally lower, with fewer cores able to reach the higher frequencies at stock settings. The tuning helps elevate the performance of the weaker cores, resulting in a more uniform voltage-frequency curve across the CCD and improved overall performance.

### Smoothed Voltage-Frequency Curves

<a href="curve/results/compare_single_noop_smooth_ccd0.svg" target="_blank" rel="noopener"><img src="curve/results/compare_single_noop_smooth_ccd0.svg" alt="Smoothed stock and tuned voltage-frequency curves for CCD0" width="100%" /></a>

<a href="curve/results/compare_single_noop_smooth_ccd1.svg" target="_blank" rel="noopener"><img src="curve/results/compare_single_noop_smooth_ccd1.svg" alt="Smoothed stock and tuned voltage-frequency curves for CCD1" width="100%" /></a>

Overall, the cores on CCD0 improved between 5-15%, and CCD1 saw improvements of around 20%, indicating a more balanced performance across both CCDs after tuning. Another benefit is at idle the tuned configuration allows for lower voltages and temperatures, improving efficiency and thermal management.

## Troubleshooting

After applying an undervolt, FCLK or memory OC on Zen 3, check `dmesg` for hardware errors.

Errors from the first command below may come from the undervolt. Undervolts can cause voltage droop during low-power states. In this case the offset on core 23 (second thread of core 7) was too low. The machine rebooted at this point; on startup the MCE error is displayed briefly but can be retrieved from `dmesg`. `lscpu -e` can help confirm the physical core from the virtual core.

USB or audio controller errors usually mean the SoC voltage is too low for the PBO and memory configuration, especially if you raised the DRAM voltage. Raise the SoC voltage by 50–100 mV, within the safe limit for your motherboard.

Set VDDG_IOD about 50 mV below the SoC voltage and VDDG_CCD about 100 mV below it.

A low SoC voltage can corrupt Infinity Fabric signalling between the CPU and external devices, or between CCDs. Watch the logs after each change. A SoC voltage that is already high can also cause errors, so lowering it can help.

### Machine Check Exceptions

`dac_mce_amd` is a Linux kernel module that decodes and logs Machine Check Exceptions (MCEs) on AMD processors, serving as the AMD-native replacement for `mcelog`. Built from `CONFIG_EDAC_DECODE_MCE`, it translates raw MCE status registers into human-readable messages in the kernel log, covering cache errors, DRAM ECC errors, bus errors, and more.

Reference: [mce_amd.c](https://github.com/torvalds/linux/blob/master/drivers/edac/mce_amd.c)

### Checking for MCE errors

The MCE logger gives hints on Ryzen processor instability, similar to WHEA logs in Windows. Searching for the specific error codes online should provide context.

```bash
$ sudo dmesg -T | grep -iE 'mce|machine check|hardware error|edac|ghes'
```

```log
# The system will likely reboot when this is experienced. You can disable the C6 sleep state
# using kernel parameters to prevent this if you want to maintain an aggressive undervolt.
[Wed Dec 30 01:26:48 2026] EDAC MC: Ver: 3.0.0
[Wed Dec 30 01:26:48 2026] mce: [Hardware Error]: CPU 23: Machine Check: 0 Bank 5: bea0000000000108
[Wed Dec 30 01:26:48 2026] mce: [Hardware Error]: TSC 0 ADDR 57fbecf3f524 MISC d01a000000000000 SYND 4d000000 IPID 500b000000000
[Wed Dec 30 01:26:48 2026] mce: [Hardware Error]: PROCESSOR 2:a20f10 TIME 1798558007 SOCKET 0 APIC f microcode a201030
[Wed Dec 30 01:26:53 2026] MCE: In-kernel MCE decoding enabled.

# Example of Infinity Fabric instability:
# A corrected error in the IOD/fabric domain (MC27, "mem/io: IO"). The fabric caught it
# and recovered, but it indicates the IOD is marginal at the current FCLK.
[Tue Dec 29 07:37:24 2026] mce: [Hardware Error]: Machine check events logged
[Tue Dec 29 07:37:24 2026] [Hardware Error]: Corrected error, no action required.
[Tue Dec 29 07:37:24 2026] [Hardware Error]: CPU:0 (19:21:0) MC27_STATUS[Over|CE|MiscV|-|-|-|SyndV|-|-|-]: 0xd82000000002080b
[Tue Dec 29 07:37:24 2026] [Hardware Error]: IPID: 0x0001002e00000500, Syndrome: 0x000000005a020005
[Tue Dec 29 07:37:24 2026] [Hardware Error]: Power, Interrupts, etc. Ext. Error Code: 2
[Tue Dec 29 07:37:24 2026] [Hardware Error]: cache level: L3/GEN, mem/io: IO, mem-tx: GEN, part-proc: SRC (no timeout)
[Tue Dec 29 07:37:25 2026] mce: [Hardware Error]: Machine check events logged

# Memory error example:
[Hardware Error]: EDAC MC1: 0 CE memory read error on CPU_SrcID#0_MC#1_Chan#2_DIMM#0
```

### Checking for general errors

Other errors such as peripheral device failures can indicate the SoC (I/O die) voltage is too low. This is common when you increase FCLK and RAM frequency while keeping the SoC voltage at its default. The I/O die connects to and controls the CCDs and to memory, PCIe devices, etc. If the fabric frequency goes higher, the Infinity Fabric consumes more power, leaving the Unified Memory Controller and I/O Hub Controllers on the SoC with less power, leading to instability.

- **VDDG_IOD**: Infinity Fabric voltage on the I/O die; this link communicates with the CCDs.
- **VDDG_CCD**: Infinity Fabric voltage on the CCD dies; this links back to the SoC. Should be less than VDDG_IOD.
- **VDDP**: voltage of the memory (RAM) PHY circuits that carry data signals from the CCDs to the memory chips. Separate from the actual DRAM voltage.
- **VDDM**: unconfirmed, but thought to supply L3 cache power.

```bash
$ sudo dmesg -T --level=err,warn
```

```log
## Example USB controller issues
[Sat Dec 26 07:47:48 2026] usb 3-3: WARN: invalid context state for evaluate context command.
[Sat Dec 26 07:47:48 2026] usb usb3-port3: unable to enumerate USB device
[Sat Dec 26 07:47:52 2026] usb 3-3: device descriptor read/64, error -71
[Sat Dec 26 07:47:53 2026] usb 3-3: Device not responding to setup address.
[Sat Dec 26 07:47:53 2026] usb 3-3: device not accepting address 21, error -71

## Example onboard audio controller error
[Sat Dec 26 16:26:11 2026] snd_hda_intel 0000:0a:00.1: stream 0 dma error: 0x28
[Sat Dec 26 16:26:15 2026] snd_hdac_bus_handle_stream_irq: 31 callbacks suppressed
```

## Appendix: How Power Delivery Works

A VRM (voltage regulator module) is a multiphase buck converter on the motherboard that steps 12 V from the PSU down to the ~0.6–1.5 V a CPU needs, controlled by a PWM controller chip.

- **Core components:** MOSFETs switch power on/off hundreds of thousands of times per second; chokes smooth the pulses into steady DC; capacitors filter ripple before it reaches the CPU.
- **PWM controller:** monitors output voltage via a feedback loop, comparing the CPU's reference voltage against actual output and adjusting duty cycle in microseconds.
- **AMD communication:** AMD CPUs use the SVI/SVI2/SVI3 protocol, where three pins carry Serial VID clock, Serial VID data, and telemetry back from the VRM. The CPU sends VID bits at startup telling the VRM what voltage it needs, then dynamically adjusts voltage for each power state through this serial interface.
- **AMD SMU:** the System Management Unit is a dedicated microcontroller embedded within AMD processors that autonomously manages power delivery, thermal control, clock frequencies, and voltage regulation across the chip.

VRM phases fire in staggered sequence to spread heat, reduce ripple, and respond faster to sudden load changes.

> [!important]
> The sections above adjust the power limits in the AMD SMU, which dictate how much power the CPU will consume. This in turn controls the VRM power supplied to the CPU. The fundamental power-to-frequency relationship comes from CMOS switching physics:
>
> $P_{\text{dynamic}} = \alpha \cdot C \cdot V^2 \cdot f$
>
> In practice, voltage and frequency are coupled, so the power needed to maintain higher frequencies rises roughly cubically: $P \propto f^3$.
>
> This results in diminishing returns for additional input power, constrained by the ability to cool the CPU or the VRMs' ability to supply stable power.

