# Windows WHP Multi-vCPU Benchmark Report

Measured end-to-end multi-vCPU performance across `1, 2, 4, 8` vCPUs on Windows
`x86_64` Hypervisor Platform (`WHP`), paired with
[`benchmarks/kvm-smp-report.md`](kvm-smp-report.md),
[`benchmarks/mshv-smp-report.md`](mshv-smp-report.md),
[`benchmarks/macos-hvf-smp-report.md`](macos-hvf-smp-report.md), and
[`benchmarks/cross-platform-smp-comparison.md`](cross-platform-smp-comparison.md).

## Testbed and Dependency Tuples

- **Host OS / Kernel:** `windows (whp)` / `x86_64` (`Windows 10.0.26100`, Windows Server 2025 Datacenter)
- **Processor:** `INTEL(R) XEON(R) PLATINUM 8573C` (`Azure Standard_D8ds_v5`: `4` physical cores / `8` hardware threads)
- **Compiler:** `rustc 1.100.1` (`x86_64-pc-windows-msvc`, `--release --features whp-smp`)
- **CPython Initrd (`linux/amd64`):** `python-conformance.cpio` (`71,410,688` B / `68.1 MiB`, SHA-256 `2e399c8770cc263d2bc2f7740d70eac0938bb715dfbaab50bf5c06b5cebdfa31`)

| Component | Revision / Artifact |
|---|---|
| `devigned/hyperlight-unikraft` | `1ce883c7b8cc18dfac9bf0e8142e50d4ed99ca87` |
| `devigned/hyperlight` | `f4bcb607e5a6f6f16146c721b1b7d36f2e339919` |
| `devigned/unikraft` | `e027c84cf05fac3273fbdd031d86c86a8c2ade3c` |
| `elfloader_hyperlight-x86_64` | `487e47d4…` (`1,007,320` B) |
| `smp_showcase_guest-x86_64` | `3dfcaad4…` (`51,344` B, static-PIE `#![no_std]`) |

## Architectural Properties on Windows WHP

1. **Shared Per-Partition Surrogate Mapping & xAPIC Emulation:** Multi-VP WHP
   partitions (`WHvPartitionPropertyCodeProcessorCount = N`,
   `WHvX64LocalApicEmulationModeXApic`) share one `hyperlight_surrogate.exe`
   file-mapping view across all `N` virtual processors (`WHvMapGpaRange2` /
   `WHvMapGpaRange`) and map `SealedWhpSmpInitrd` read-only into the partition.
   Every cell produces the exact 64-bit output digest of Linux KVM, Linux MSHV,
   and macOS HVF, and releases all surrogate processes cleanly on drop.
2. **Persistent `ApPool`, `RwLock`-Guarded Cancellation, & Dormant-AP Elision:**
   `WhpKicks` synchronizes `WHvCancelRunVirtualProcessor` readers against
   `WHvDeletePartition` and injects cross-VP IPIs via `WHvRequestInterrupt`
   (`WHvX64InterruptTypeFixed`). Dormant-AP epoch elision skips `8 / 24 / 56`
   AP entries on `2 / 4 / 8`-vCPU `idle-step`, holding quiescent `idle-step` to
   `8` VM exits (`1.0` exit/step, `0.066–0.107 ms` p50).
3. **Compute & Cooperative Work-Stealing Scaling:** Across `4` physical Xeon
   cores (`8` SMT threads), `compute` scales `1.69x / 3.13x / 3.79x` (`1,634.62
   Mops/s` at `8`v) and `skew` scales `1.63x / 3.19x / 5.56x` (`2,422.20 Mops/s`
   at `8`v) with `50% / 26% / 14%` hottest-vCPU work share.
4. **Root-Partition `GetProcessTimes` & `PeakWorkingSetSize` Telemetry:** Under
   Hyper-V's Type-1 architecture, Windows NT runs in the root partition and
   dispatches guest VPs via `HvCallDispatchVp`. Win32 `GetProcessTimes` samples
   `15.625 ms` (`64 Hz`) root-partition clock ticks and therefore isolates
   root-partition host/kernel work (`0.00–15.62 ms` on uninterrupted guest-bound
   `compute`, vs. `93.75–406.25 ms` on `hostio` NTFS I/O and `765.62–828.12 ms`
   on `python-boot` partition setup), while `K32GetProcessMemoryInfo` reports
   the host process's private `PeakWorkingSetSize` (`14,204–21,172 KiB` native;
   `87,452–90,816 KiB` `python-boot`).
5. **Lazy Surrogate Pool, SLAT Pre-Population, & Buffered CPIO Cold Boot:**
   Three cold-path optimizations cut `python-boot` latency `4.93x–5.75x`
   (`1,659.11–1,747.67 ms` -> `288.45–354.67 ms`) and native `idle-step` VM
   startup `2.58x–3.25x` (`177.79–240.62 ms` -> `67.03–74.11 ms`):
   - `DEFAULT_INITIAL_SURROGATES = 0` spawns `hyperlight_surrogate.exe`
     processes lazily on demand rather than pre-spawning `512` surrogates during
     pool initialization.
   - `WHvAdviseGpaRange(WHvAdviseGpaRangeCodePopulate)` pre-populates SLAT
     translations across mapped guest RAM and initrd ranges upfront, eliminating
     `~45,000` per-page 4 KiB first-touch SLAT exits into `vid.sys` (also
     speeding up `8`-vCPU `pipeline` `1.61x`, `249.309 -> 154.874 ms`, and
     `8`-vCPU `hostio` `1.83x`, `72.968 -> 39.789 ms`) while leaving
     `PAGE_NOACCESS` guard pages unmapped.
   - `256 KiB` buffered CPIO header scanning with stat-validated scan caching
     avoids repeated unbuffered archive walks across `SandboxBuilder::boot`.
   Stopped-machine 2-VM `PausedMachine` live move (`--suite move`) remains Linux
   KVM-only.

---

## Measured Suite Results (`1ce883c7` + `f4bcb607` + `e027c84c`)

### Latency, Throughput, and Multi-vCPU Scaling

| Suite | vCPUs | Iters | min (ms) | p50 (ms) | p95 (ms) | p99 (ms) | Throughput | MiB/s | Scale vs 1v | CPUs | Digest |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---|---|
| `compute` | 1 | 8 | 97.892 | 99.071 | 103.503 | 103.503 | 431.45 Mops/s | 10.00 | 1.00x | `0x1` | `0xefde3c691f226b7d` |
| `compute` | 2 | 8 | 57.054 | 59.151 | 60.726 | 60.726 | 728.98 Mops/s | 16.89 | 1.69x | `0x3` | `0xefde3c691f226b7d` |
| `compute` | 4 | 8 | 30.099 | 30.723 | 35.546 | 35.546 | 1351.59 Mops/s | 31.32 | 3.13x | `0xf` | `0xefde3c691f226b7d` |
| `compute` | 8 | 8 | 18.815 | 22.042 | 35.717 | 35.717 | 1634.62 Mops/s | 37.88 | 3.79x | `0xff` | `0xefde3c691f226b7d` |
| `skew` | 1 | 8 | 210.718 | 213.618 | 234.256 | 234.256 | 435.47 Mops/s | 10.99 | 1.00x | `0x1` | `0x6af822981da6d9f6` |
| `skew` | 2 | 8 | 125.203 | 127.916 | 142.481 | 142.481 | 708.78 Mops/s | 17.90 | 1.63x | `0x3` | `0x6af822981da6d9f6` |
| `skew` | 4 | 8 | 65.915 | 66.471 | 70.726 | 70.726 | 1389.54 Mops/s | 35.08 | 3.19x | `0xf` | `0x6af822981da6d9f6` |
| `skew` | 8 | 8 | 35.588 | 37.779 | 43.073 | 43.073 | 2422.20 Mops/s | 61.15 | 5.56x | `0xff` | `0x6af822981da6d9f6` |
| `pipeline` | 1 | 8 | 14.319 | 14.653 | 16.016 | 16.016 | 1080.88 pipelines/s | 33.78 | 1.00x | `0x1` | `0x80805fbe82324911` |
| `pipeline` | 2 | 8 | 81.830 | 90.983 | 107.536 | 107.536 | 170.61 pipelines/s | 5.33 | 0.16x | `0x3` | `0x80805fbe82324911` |
| `pipeline` | 4 | 8 | 90.522 | 100.789 | 109.371 | 109.371 | 157.38 pipelines/s | 4.92 | 0.15x | `0xf` | `0x80805fbe82324911` |
| `pipeline` | 8 | 8 | 143.076 | 154.874 | 212.208 | 212.208 | 95.92 pipelines/s | 3.00 | 0.09x | `0xff` | `0x80805fbe82324911` |
| `hostio` | 1 | 8 | 20.350 | 23.635 | 25.614 | 25.614 | 2718.36 ops/s | 42.47 | 1.00x | `0x1` | `0x53e7bd1dbb0a6f49` |
| `hostio` | 2 | 8 | 24.302 | 25.297 | 27.538 | 27.538 | 2515.94 ops/s | 39.31 | 0.93x | `0x3` | `0x53e7bd1dbb0a6f49` |
| `hostio` | 4 | 8 | 26.840 | 32.738 | 38.495 | 38.495 | 1917.46 ops/s | 29.96 | 0.71x | `0xf` | `0x53e7bd1dbb0a6f49` |
| `hostio` | 8 | 8 | 36.380 | 39.789 | 57.363 | 57.363 | 1443.16 ops/s | 22.55 | 0.53x | `0xff` | `0x53e7bd1dbb0a6f49` |
| `net` | 1 | 8 | 21.515 | 25.079 | 28.992 | 28.992 | 2567.00 dgrams/s | 5.01 | 1.00x | `0x1` | `0x6d323ed640f25384` |
| `net` | 2 | 8 | 37.588 | 46.412 | 65.478 | 65.478 | 1208.07 dgrams/s | 2.36 | 0.47x | `0x3` | `0x6d323ed640f25384` |
| `net` | 4 | 8 | 38.906 | 44.130 | 48.189 | 48.189 | 1443.44 dgrams/s | 2.82 | 0.56x | `0xf` | `0x6d323ed640f25384` |
| `net` | 8 | 8 | 29.507 | 33.372 | 43.729 | 43.729 | 1789.61 dgrams/s | 3.50 | 0.70x | `0xff` | `0x6d323ed640f25384` |
| `idle-step` | 1 | 8 | 0.093 | 0.096 | 0.102 | 0.102 | 10106.11 steps/s | 0.00 | 1.00x | `0x1` | `0x600d5afecafe0001` |
| `idle-step` | 2 | 8 | 0.106 | 0.107 | 0.143 | 0.143 | 8529.69 steps/s | 0.00 | 0.84x | `0x1` | `0x600d5afecafe0001` |
| `idle-step` | 4 | 8 | 0.066 | 0.066 | 0.071 | 0.071 | 14574.60 steps/s | 0.00 | 1.44x | `0x1` | `0x600d5afecafe0001` |
| `idle-step` | 8 | 8 | 0.067 | 0.068 | 0.074 | 0.074 | 14334.35 steps/s | 0.00 | 1.42x | `0x1` | `0x600d5afecafe0001` |
| `python-boot` | 1 | 5 | 284.118 | 288.452 | 296.657 | 296.657 | 2.72 boots/s | 0.00 | 1.00x | `0x1` | `0x000000000000006e` |
| `python-boot` | 2 | 5 | 335.695 | 336.835 | 339.471 | 339.471 | 2.44 boots/s | 0.00 | 0.90x | `0x3` | `0x000000000000006e` |
| `python-boot` | 4 | 5 | 333.660 | 339.493 | 341.465 | 341.465 | 2.43 boots/s | 0.00 | 0.89x | `0xf` | `0x000000000000006e` |
| `python-boot` | 8 | 5 | 341.142 | 354.666 | 392.572 | 392.572 | 2.26 boots/s | 0.00 | 0.83x | `0xff` | `0x000000000000006e` |

### Host Process CPU & Host Driving Steps

| Suite | vCPUs | User+Sys CPU (ms) | CPU % Wall | Host Steps | Host CBs | Max RSS (KiB) |
|---|---:|---:|---:|---:|---:|---:|
| `compute` | 1 | 0.00 | 0.0% | 8 | 0 | 14204 |
| `compute` | 2 | 0.00 | 0.0% | 8 | 0 | 19400 |
| `compute` | 4 | 15.62 | 6.1% | 8 | 0 | 19540 |
| `compute` | 8 | 15.62 | 7.4% | 8 | 0 | 19656 |
| `skew` | 1 | 0.00 | 0.0% | 8 | 0 | 19656 |
| `skew` | 2 | 0.00 | 0.0% | 8 | 0 | 19656 |
| `skew` | 4 | 0.00 | 0.0% | 8 | 0 | 20368 |
| `skew` | 8 | 46.88 | 15.1% | 8 | 0 | 20368 |
| `pipeline` | 1 | 0.00 | 0.0% | 8 | 0 | 20368 |
| `pipeline` | 2 | 125.00 | 16.7% | 8 | 0 | 20368 |
| `pipeline` | 4 | 156.25 | 19.2% | 8 | 0 | 20368 |
| `pipeline` | 8 | 578.12 | 43.3% | 8 | 0 | 20368 |
| `hostio` | 1 | 93.75 | 49.8% | 16 | 16 | 20368 |
| `hostio` | 2 | 109.38 | 53.7% | 16 | 16 | 20368 |
| `hostio` | 4 | 156.25 | 58.5% | 16 | 16 | 20368 |
| `hostio` | 8 | 406.25 | 114.5% | 16 | 16 | 20516 |
| `net` | 1 | 93.75 | 47.0% | 1556 | 0 | 20516 |
| `net` | 2 | 250.00 | 59.0% | 789 | 0 | 20816 |
| `net` | 4 | 218.75 | 61.7% | 422 | 0 | 20900 |
| `net` | 8 | 234.38 | 81.9% | 198 | 0 | 21172 |
| `idle-step` | 1 | 0.00 | 0.0% | 8 | 0 | 21172 |
| `idle-step` | 2 | 0.00 | 0.0% | 8 | 0 | 21172 |
| `idle-step` | 4 | 0.00 | 0.0% | 8 | 0 | 21172 |
| `idle-step` | 8 | 0.00 | 0.0% | 8 | 0 | 21172 |
| `python-boot` | 1 | 812.50 | 44.2% | 5 | 0 | 87452 |
| `python-boot` | 2 | 765.62 | 37.3% | 5 | 0 | 90668 |
| `python-boot` | 4 | 796.88 | 38.8% | 5 | 0 | 90716 |
| `python-boot` | 8 | 828.12 | 37.5% | 5 | 0 | 90816 |

### Work-Stealing Balance (`skew`)

| vCPUs | Hottest vCPU Work Share | Ideal Balanced Share | Speedup vs 1v | Ideal Work-Stealing Ceiling |
|---:|---:|---:|---:|---:|
| 1 | 100% | 100.0% | 1.00x | 1.00x |
| 2 | 50% | 50.0% | 1.63x | 2.00x |
| 4 | 26% | 25.0% | 3.19x | 4.00x |
| 8 | 14% | 12.5% | 5.56x | 8.00x |

### Cold-Boot Startup Latency

| Suite | vCPUs | Startup (ms) |
|---|---:|---:|
| `idle-step` | 1 | 67.03 |
| `idle-step` | 2 | 69.02 |
| `idle-step` | 4 | 71.26 |
| `idle-step` | 8 | 74.11 |
| `python-boot` | 1 | 288.45 |
| `python-boot` | 2 | 336.83 |
| `python-boot` | 4 | 339.49 |
| `python-boot` | 8 | 354.67 |

### Hyperlight WHP SMP Per-Port Exit, Interrupt, & Dormant-AP Telemetry

| Suite | vCPUs | VM Exits | VirtqNotify | Halt | SendIpi | ParkVcpu | Kick EINTR | Scalar OUT | Signal MSIs | Coalesced IPIs | Dormant AP Epochs |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `compute` | 2 | 56 | 0 | 8 | 31 | 17 | 0 | 0 | 31 | 0 | 0 |
| `compute` | 4 | 118 | 0 | 8 | 63 | 47 | 1 | 0 | 97 | 0 | 0 |
| `compute` | 8 | 250 | 0 | 8 | 130 | 112 | 1 | 0 | 320 | 0 | 0 |
| `skew` | 2 | 108 | 0 | 8 | 79 | 21 | 3 | 0 | 79 | 0 | 0 |
| `skew` | 4 | 228 | 0 | 8 | 167 | 53 | 3 | 0 | 407 | 0 | 0 |
| `skew` | 8 | 600 | 0 | 8 | 448 | 144 | 1 | 0 | 1816 | 52 | 0 |
| `pipeline` | 2 | 3397 | 0 | 8 | 3122 | 267 | 1 | 0 | 3119 | 3 | 0 |
| `pipeline` | 4 | 3873 | 0 | 8 | 3376 | 489 | 5 | 0 | 6698 | 4 | 0 |
| `pipeline` | 8 | 9712 | 0 | 8 | 6299 | 3405 | 3 | 0 | 12933 | 77 | 0 |
| `hostio` | 2 | 2014 | 1332 | 24 | 333 | 325 | 10 | 0 | 333 | 0 | 4 |
| `hostio` | 4 | 2593 | 1382 | 24 | 600 | 587 | 3 | 0 | 620 | 2 | 41 |
| `hostio` | 8 | 3365 | 1328 | 24 | 990 | 1023 | 14 | 0 | 1099 | 4 | 101 |
| `net` | 2 | 2451 | 522 | 928 | 531 | 470 | 281 | 0 | 531 | 0 | 484 |
| `net` | 4 | 2652 | 868 | 478 | 652 | 654 | 151 | 0 | 704 | 1 | 882 |
| `net` | 8 | 2658 | 1059 | 231 | 688 | 680 | 59 | 0 | 749 | 0 | 1035 |
| `idle-step` | 2 | 8 | 0 | 8 | 0 | 0 | 0 | 0 | 0 | 0 | 8 |
| `idle-step` | 4 | 8 | 0 | 8 | 0 | 0 | 0 | 0 | 0 | 0 | 24 |
| `idle-step` | 8 | 8 | 0 | 8 | 0 | 0 | 0 | 0 | 0 | 0 | 56 |
| `python-boot` | 2 | 224 | 105 | 10 | 69 | 35 | 0 | 0 | 69 | 0 | 0 |
| `python-boot` | 4 | 255 | 105 | 10 | 75 | 50 | 0 | 0 | 75 | 0 | 0 |
| `python-boot` | 8 | 295 | 105 | 10 | 74 | 71 | 0 | 0 | 74 | 0 | 20 |
