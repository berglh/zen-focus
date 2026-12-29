# Tuning voltage curves on an AMD Zen 3 5950X

The computer tested was a Ryzen 9 5950X in a ROG STRIX X570-I GAMING, cooled by an NZXT Kraken 240 mm AIO. The goal was simple: more single-core and all-core performance, without the heat and power of "unlimited" PBO. The primary focus is on collecting a dense array of datapoints to support findings.

**Result:** 17% higher all-core clocks and 19% more work done than stock, single-core boost past 5 GHz, and lower temperatures than a 210 W setup that performed worse.

## Tuning Instruments

**PBO limits.** Precision Boost Overdrive raises clocks until one of three limits is reached:

| Limit | What it caps | Stock (5950X) |
|---|---|---|
| PPT | Package power, in watts | 142 W |
| TDC | Sustained current the VRM delivers, in amps | 95 A |
| EDC | Peak current for short bursts, in amps | 140 A |

Raising them only helps all-core loads. A single busy core draws 8 to 9 W, nowhere near any limit.

**Curve Optimizer.** Each core has a factory voltage-frequency curve: the voltage it asks for at each clock. Curve Optimizer shifts that curve per core. A negative offset asks for less voltage at every clock. Boost on Zen 3 stops when a core reaches its voltage ceiling or its power and current limits, so less voltage per clock means a higher clock before either is reached. Too large an offset makes a core unstable, usually at light loads rather than under stress.

**Boost override.** Raises the maximum clock the firmware will request, here by +200 MHz. It only helps a core that already reaches the stock ceiling.

## Methodology

- **Platform:** BIOS 5044 at optimised defaults, Ubuntu 26.10, kernel 7.3, SMU firmware 56.76.0. Memory stayed at JEDEC defaults (DDR4-2133, FCLK 1067 MHz) during the CPU tuning, which left more of the power budget for the cores. It was tuned last (see below).
- **Telemetry:** the `ryzen_smu` kernel driver's PM table, read 10 times a second, without root. It reports the clock each core ran at (the effective clock), the clock the firmware requested, per-core power and voltage, and the live PPT, TDC and EDC values. Board sensors added the VRM and coolant temperatures.
- **Single-core test:** a tight `nop` loop pinned to one core at a time, 6 s per core. This tends to result in the cores reaching their maximum frequency.
- **All-core test:** `stress-ng --cpu 0 --cpu-method matrixprod --verify` on all 32 threads for 60 s, with the first 5 s discarded. `--verify` catches calculation errors from an unstable undervolt. stress-ng's bogo-ops per second measured the work completed.
- **Fair comparisons:** every run started with the coolant at 38.5 °C or below, important settings were run twice, and only one variable changed at a time.
- **Fast iteration:** PPT, TDC and EDC were changed at runtime through SMU commands via the `ryzen_smu` kernel module, so each step needed no reboot. The PM table confirmed every change.

Two checks made the data trustworthy. The kernel's frequency counters and the SMU's effective clock agreed to within 5 MHz. Repeat runs differed by about 6 MHz single-core and under 10 MHz all-core, so any change of 20 MHz or more is considered significant.

## Investigation

### 1. Stock baseline

At stock, the best core (core 2) held 4984 MHz and the weakest 4707 MHz. All-core settled at **3767 MHz on 122 W**, held there by the 95 A TDC limit, at only 62 °C. The chip had significant thermal headroom available.

### 2. Raising the PBO limits

Raising all three PBO limits together lifted all-core quickly: 4047 MHz at 120 A, 4186 MHz at 135 A. Then it stopped. At 230 W and 160 A the CPU drew only 186 W and 137 A, with no limit reached and 11 °C to spare. **Power was no longer the constraint. Voltage was.**

### 3. Boost override: no effect on its own

Setting PBO boost override to +200 MHz raised the ceiling the kernel reports (from 5086 to 5276 MHz), but no core asked for more. No core was reaching even the stock ceiling, so a higher one changed nothing. The override needs Curve Optimizer to give the cores voltage headroom to boost further.

### 4. Curve Optimizer

| Offset | Single-core, mean of 16 cores | All-core |
|---|---|---|
| -5, all cores | +16 MHz | +40 MHz |
| -10, all cores | +41 MHz over -5 | +30 MHz over -5; core 2 passes 5 GHz |
| Per core (below) | +47 MHz over -10, CCD1 +72 | +73 MHz over -10 |

The per-core voltage readings showed which cores were held by the voltage ceiling: core 2 and all of CCD1 peaked at 1.49 to 1.50 V. CCD1 took the largest offset (-20) and gained the most. The two fastest cores (2 and 7) stayed at -10.

| Cores | Offset |
|---|---|
| 2, 7 (fastest) | -10 |
| 0 | -13 |
| 1, 3, 4, 5, 6 | -15 |
| 8 to 15 (CCD1) | -20 |

### 5. Finding the PPT sweet spot

With the curve tuned, a PPT sweep from 150 to 200 W showed a clear knee:

| PPT | All-core | Gain per extra watt | Tctl peak |
|---|---|---|---|
| 150 W | 4216 MHz | | 69.5 °C |
| 170 W | 4362 MHz | 7.0 MHz/W | 74.9 °C |
| 180 W | 4402 MHz | 4.0 MHz/W | 77.8 °C |
| 200 W | 4432 MHz | 1.5 MHz/W | 81.8 °C |

Below 170 W every watt is worth about 7 MHz. Above 180 W it's under 2 MHz. 180 W is the last step that provides a significant performance increase for extra heat.

### 6. EDC sweep

Lowering EDC raised the all-core clock at the same power. At 170 W, EDC 140 A beat 190 A by **98 MHz** in alternating runs, with power, current and temperature unchanged.

A higher clock at the same power deserved suspicion, so the next sweep measured work done as well as clocks. At 180 W:

| EDC | All-core | Work done | Work per MHz |
|---|---|---|---|
| 190 A | 4324 MHz | 21,808 ops/s | 5.04 |
| 140 A | 4400 MHz | 22,204 ops/s (+1.8%) | 5.05 |
| 120 A | 4416 MHz | 22,285 ops/s (+2.2%) | 5.05 |
| 100 A | 4469 MHz | 20,244 ops/s (-7.2%) | **4.53** |

Down to 120 A the gain is real: work rises with the clock. At 100 A the clock looks better but work falls 7%, because the CPU throttles instructions to respect the current limit. **The clock reading alone doesn't inform you whether the CPU is doing more work.**

> [!note]
> With a lower EDC of 120 A, the TDC was still pulling 135 A which also causes the EDC to match it. A lower EDC still performed significantly better.

## Final settings and results

| Setting | Value |
|---|---|
| PPT / TDC / EDC | 180 W / 150 A / 120 A |
| Curve Optimizer | per core, as above |
| Boost override | +200 MHz |
| PBO scalar | Auto |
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

With the CPU settled, the memory was tuned last. The kit is a G.Skill 32 GB (2 x 16 GB) Samsung B-die set rated at DDR4-3600. It was overclocked to DDR4-3733 so that it runs 1:1 with FCLK at 1866 MHz, with the SoC at 1.05 V, the DRAM at 1.385 V and tuned timings. 1866 MHz is this chip's FCLK ceiling, since it is unstable at 1900 MHz. PBO limits stayed at 180 / 150 / 120.

| | JEDEC (DDR4-2133) | DDR4-3733, FCLK 1866 |
|---|---|---|
| SoC power | 4.8 W | **16.0 W** |
| Core power | 157.8 W | **150.9 W** |
| All-core | 4421 MHz | **4392 MHz** (-0.7%) |
| Work done (compute) | 22,396 ops/s | 22,300 ops/s (-0.4%) |
| TDC | 135.8 A | 131.7 A |
| Tctl peak | 77.2 °C | 75.6 °C |
| Single-core, mean of 16 | 4919 MHz | 4913 MHz |

> [!note]
> Whether memory should be tuned before or after PBO limits, Curve Optimizer and the boost override is an open question. Tuning it first settles one source of instability before the CPU work begins, and the CPU is then tuned within the power budget it will really have. On the other hand, the CPU settings are then optimised against an overclocked memory configuration rather than a standard one, which may introduce system instability during the testing campaign. Whether your system was unstable due to undervolting or memory could cause confusion. Your mileage may vary.

PPT caps the whole package, cores and SoC together. The SoC includes the Infinity Fabric and the memory controller, so any extra power they draw comes out of the PPT budget. The DRAM itself is powered by the board, outside PPT. At DDR4-3733 the fabric and memory controller drew 11 W more, and that came straight out of the cores' share of the 180 W: 7 W less core power and 29 MHz less all-core. Single-core boost was unaffected, since one core is nowhere near the package limit.

The compute benchmark barely touches memory, so this shows the cost side only. Memory-bound work gains far more from the faster memory and fabric than it loses here. If all-core clocks matter, raise PPT by roughly the SoC's increase: about 10 W at this point on the curve.

## Lessons

1. **Find the real limit first.** Stock all-core was capped by TDC, then by voltage. Raising limits past the voltage ceiling just adds heat.
2. **Curve Optimizer provides the largest impact.** It improved both single-core and all-core boost. The boost override did nothing until the curve gave cores the voltage headroom to use it.
3. **Tune per core.** The weaker CCD was stable with twice the offset of the best cores and gained the most.
4. **Stop at the knee.** Diminishing returns hit at 180 W. The last 20 W bought 30 MHz.
5. **Measure work, and do not follow the clocks alone.** A low EDC raised clocks while cutting throughput by 7%.
6. **PPT includes the SoC.** Faster memory and fabric took 11 W of the 180 W budget from the cores.

## Caveats

- Every chip is different. These offsets and limits suit this 5950X and won't transfer directly.
- Memory ran at JEDEC defaults during the CPU tuning. Faster memory changes SoC power and can move the PPT trade-off slightly. This was deliberately avoided to ensure maximum power budget for tuning PBO Limits and Curve Optimizer. The final memory configuration was benchmarked afterwards to show its impact (see above). That was a single run, so its single-core differences are within noise.
- Curve Optimizer stability is proven under stress here, but light-load and idle stability needs longer testing, since that's where undervolting usually fails. Typically, the best ranked cores are more susceptible to stability issues.
- The PM table offsets are specific to table version `0x380805` (Vermeer). The table's EDC field reports the limit rather than a measured current, so EDC effects were judged by clocks and work done.

## Troubleshooting

After applying an undervolt, FCLK or memory OC on Zen 3, check `dmesg` for hardware errors.

Errors from the first command below may come from the undervolt. It's often the case the undervolts may cause voltage droop during low power states. In this case the offset on core 23, second thread of core 7 was too low. The machine just rebooted at this point, on startup the MCE error is displayed briefly, but can be returned from dmesg. `lscpu -e` can help you confirm the phyiscal core from the virtual core.

USB or audio controller errors usually mean the SoC voltage is too low for the PBO and memory configuration, especially if you raised the DRAM voltage. Raise the SoC voltage by 50 to 100 mV, within the safe limit for your motherboard.

Set VDDG_IOD about 50 mV below the SoC voltage and VDDG_CCD about 100 mV below it.

A low SoC voltage can corrupt Infinity Fabric signalling between the CPU and external devices, or between CCDs. Watch the logs after each change. A SoC voltage that is already high can also cause errors, so lowering it can help.

```bash
## After running system for a while check for hardware errors
$ sudo dmesg -T | grep -iE 'mce|machine check|hardware error|edac|ghes'

[Wed Dec 30 01:26:48 2026] EDAC MC: Ver: 3.0.0
[Wed Dec 30 01:26:48 2026] mce: [Hardware Error]: CPU 23: Machine Check: 0 Bank 5: bea0000000000108
[Wed Dec 30 01:26:48 2026] mce: [Hardware Error]: TSC 0 ADDR 57fbecf3f524 MISC d01a000000000000 SYND 4d000000 IPID 500b000000000 
[Wed Dec 30 01:26:48 2026] mce: [Hardware Error]: PROCESSOR 2:a20f10 TIME 1798558007 SOCKET 0 APIC f microcode a201030
[Wed Dec 30 01:26:53 2026] MCE: In-kernel MCE decoding enabled.

## Check general errors
$ sudo dmesg -T --level=err,warn

## Example USB controller issues
[Sat Dec 26 07:47:48 2026] usb 3-3: WARN: invalid context state for evaluate context command. 
[Sat Dec 26 07:47:48 2026] usb usb3-port3: unable to enumerate USB device
[Sat Dec 26 07:47:52 2026] usb 3-3: device descriptor read/64, error -71
[Sat Dec 26 07:47:53 2026] usb 3-3: Device not responding to setup address.
[Sat Dec 26 07:47:53 2026] usb 3-3: device not accepting address 21, error -71
## Exmaple Onboard Audio Controller
[Sat Dec 26 16:26:11 2026] snd_hda_intel 0000:0a:00.1: stream 0 dma error: 0x28
[Sat Dec 26 16:26:15 2026] snd_hdac_bus_handle_stream_irq: 31 callbacks suppressed
```