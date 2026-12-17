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
| `devigned/hyperlight-unikraft` | `7bbbcc7cc3c41a84c3587fec58039413c7da7834` |
| `devigned/hyperlight` | `a8a3b59c0d231cd6a9cc27ff3416a4cb7d252a8f` |
| `devigned/unikraft` | `781c765a72e95a86a0ce406cfb610acf6699dfff` |
| `devigned/app-elfloader` | `3882accb0891d2afbe7a700eb5c12d41712f961c` |
| `elfloader_hyperlight-x86_64` | `0787ee72…` (`1,032,024` B) |
| `smp_showcase_guest-x86_64` | `3dfcaad4…` (`51,344` B, static-PIE `#![no_std]`) |

## Architectural Properties on Windows WHP

1. **Shared Per-Partition Surrogate Mapping & xAPIC Emulation:** Multi-VP WHP
   partitions (`WHvPartitionPropertyCodeProcessorCount = N`,
   `WHvX64LocalApicEmulationModeXApic`) share one `hyperlight_surrogate.exe`
   file-mapping view across all `N` virtual processors (`WHvMapGpaRange2` /
   `WHvMapGpaRange`) and map `SealedWhpSmpInitrd` read-only into the partition.
   Every cell produces the exact 64-bit output digest of Linux KVM, Linux MSHV,
   and macOS HVF, and releases all surrogate processes cleanly on drop.
2. **Reader-Shared VFS Locks, Wake-One `uk_mutex`, & Unpinned SMP `hostsock`:**
   `WhpKicks` synchronizes `WHvCancelRunVirtualProcessor` readers against
   `WHvDeletePartition` and injects cross-VP IPIs via `WHvRequestInterrupt`
   (`WHvX64InterruptTypeFixed`). Bounded `pread()` ELF loading, per-CPU
   32-frame `ukfallocbuddy` magazines, reader-shared `dentry_hash_lock` /
   `ramfs_lock` / `rn_iolock`, and 3-state wake-one `uk_mutex` speed up `2`-vCPU
   `pipeline` `1.26x` (`78.568 -> 62.130 ms` vs. `2dd16d4c`, `256.43
   pipelines/s`) and `8`-vCPU `hostio` `1.29x` (`40.220 -> 31.196 ms`, cutting
   `SendIpi` `-16.8%` from `935 -> 778` and `VM Exits` `-12.1%` from `3,268 ->
   2,873`). Unpinned synchronous SMP `hostsock` (`16` `Host Steps`, `16` `Halt`)
   scales `net` positively across `2, 4, 8` vCPUs (`4,532.74 / 5,485.50 /
   4,350.49 dgrams/s`, `1.16x / 1.40x / 1.11x` vs. `1`v). Dormant-AP epoch
   elision skips `8 / 24 / 56` AP entries on `2 / 4 / 8`-vCPU `idle-step` (`8`
   VM exits, `0.064–0.110 ms` p50).
3. **Compute & Cooperative Work-Stealing Scaling:** Across `4` physical Xeon
   cores (`8` SMT threads), `compute` scales `1.68x / 3.17x / 4.61x` (`2,007.70
   Mops/s` at `8`v) and `skew` scales `1.65x / 3.24x / 5.74x` (`2,494.74 Mops/s`
   at `8`v) with `50% / 26% / 13%` hottest-vCPU work share.
4. **Root-Partition `GetProcessTimes` & `PeakWorkingSetSize` Telemetry:** Under
   Hyper-V's Type-1 architecture, Windows NT runs in the root partition and
   dispatches guest VPs via `HvCallDispatchVp`. Win32 `GetProcessTimes` samples
   `15.625 ms` (`64 Hz`) root-partition clock ticks and therefore isolates
   root-partition host/kernel work (`0.00–15.62 ms` on uninterrupted guest-bound
   `compute`, vs. `31.25–484.38 ms` on `hostio` NTFS I/O and `734.38–906.25 ms`
   on `python-boot` partition setup), while `K32GetProcessMemoryInfo` reports
   the host process's private `PeakWorkingSetSize` (`14,216–20,760 KiB` native;
   `87,240–90,544 KiB` `python-boot`).
5. **Lazy Surrogate Pool, SLAT Pre-Population, & Buffered CPIO Cold Boot:**
   `DEFAULT_INITIAL_SURROGATES = 0` lazy surrogate spawning,
   `WHvAdviseGpaRange(WHvAdviseGpaRangeCodePopulate)` upfront SLAT population
   (eliminating `~45,000` per-page 4 KiB first-touch SLAT exits into `vid.sys`),
   and `256 KiB` buffered CPIO header caching cut `python-boot` latency
   `4.77x–5.83x` relative to the initial unoptimized WHP stack (`1,659.11–
   1,747.67 ms -> 284.60–358.46 ms`) and native `idle-step` VM startup
   `2.58x–3.27x` (`177.79–240.62 ms -> 67.22–73.51 ms`). Stopped-machine 2-VM
   `PausedMachine` live move (`--suite move`) remains Linux KVM-only.

---

## Measured Suite Results (`7bbbcc7c` + `a8a3b59c` + `781c765a` + `3882accb`)

### Latency, Throughput, and Multi-vCPU Scaling

| Suite | vCPUs | Iters | min (ms) | p50 (ms) | p95 (ms) | p99 (ms) | Throughput | MiB/s | Scale vs 1v | CPUs | Digest |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---|---|
| `compute` | 1 | 8 | 97.408 | 98.647 | 101.476 | 101.476 | 435.10 Mops/s | 10.08 | 1.00x | `0x1` | `0xefde3c691f226b7d` |
| `compute` | 2 | 8 | 58.814 | 59.072 | 59.380 | 59.380 | 730.21 Mops/s | 16.92 | 1.68x | `0x3` | `0xefde3c691f226b7d` |
| `compute` | 4 | 8 | 29.610 | 30.893 | 32.978 | 32.978 | 1381.03 Mops/s | 32.00 | 3.17x | `0xf` | `0xefde3c691f226b7d` |
| `compute` | 8 | 8 | 18.420 | 20.375 | 25.588 | 25.588 | 2007.70 Mops/s | 46.52 | 4.61x | `0xff` | `0xefde3c691f226b7d` |
| `skew` | 1 | 8 | 212.810 | 216.614 | 219.628 | 219.628 | 434.70 Mops/s | 10.98 | 1.00x | `0x1` | `0x6af822981da6d9f6` |
| `skew` | 2 | 8 | 127.699 | 128.973 | 141.186 | 141.186 | 717.72 Mops/s | 18.12 | 1.65x | `0x3` | `0x6af822981da6d9f6` |
| `skew` | 4 | 8 | 63.970 | 66.398 | 68.841 | 68.841 | 1409.72 Mops/s | 35.59 | 3.24x | `0xf` | `0x6af822981da6d9f6` |
| `skew` | 8 | 8 | 35.514 | 37.331 | 39.427 | 39.427 | 2494.74 Mops/s | 62.99 | 5.74x | `0xff` | `0x6af822981da6d9f6` |
| `pipeline` | 1 | 8 | 12.792 | 12.983 | 13.310 | 13.310 | 1227.21 pipelines/s | 38.35 | 1.00x | `0x1` | `0x80805fbe82324911` |
| `pipeline` | 2 | 8 | 55.214 | 62.130 | 67.944 | 67.944 | 256.43 pipelines/s | 8.01 | 0.21x | `0x3` | `0x80805fbe82324911` |
| `pipeline` | 4 | 8 | 89.477 | 93.495 | 111.205 | 111.205 | 165.58 pipelines/s | 5.17 | 0.13x | `0xf` | `0x80805fbe82324911` |
| `pipeline` | 8 | 8 | 153.539 | 160.645 | 170.404 | 170.404 | 99.50 pipelines/s | 3.11 | 0.08x | `0xff` | `0x80805fbe82324911` |
| `hostio` | 1 | 8 | 20.681 | 20.926 | 26.389 | 26.389 | 2882.20 ops/s | 45.03 | 1.00x | `0x1` | `0x53e7bd1dbb0a6f49` |
| `hostio` | 2 | 8 | 25.078 | 26.996 | 30.952 | 30.952 | 2298.32 ops/s | 35.91 | 0.80x | `0x3` | `0x53e7bd1dbb0a6f49` |
| `hostio` | 4 | 8 | 21.928 | 30.227 | 36.506 | 36.506 | 2224.93 ops/s | 34.76 | 0.77x | `0xf` | `0x53e7bd1dbb0a6f49` |
| `hostio` | 8 | 8 | 27.979 | 31.196 | 43.296 | 43.296 | 1889.63 ops/s | 29.53 | 0.66x | `0xff` | `0x53e7bd1dbb0a6f49` |
| `net` | 1 | 8 | 15.226 | 15.641 | 17.447 | 17.447 | 3921.23 dgrams/s | 7.66 | 1.00x | `0x1` | `0x6d323ed640f25384` |
| `net` | 2 | 8 | 10.821 | 12.162 | 19.288 | 19.288 | 4532.74 dgrams/s | 8.85 | 1.16x | `0x3` | `0x6d323ed640f25384` |
| `net` | 4 | 8 | 9.114 | 10.886 | 15.585 | 15.585 | 5485.50 dgrams/s | 10.71 | 1.40x | `0xf` | `0x6d323ed640f25384` |
| `net` | 8 | 8 | 9.567 | 14.621 | 17.523 | 17.523 | 4350.49 dgrams/s | 8.50 | 1.11x | `0xfe` | `0x6d323ed640f25384` |
| `idle-step` | 1 | 8 | 0.086 | 0.095 | 0.096 | 0.096 | 10552.70 steps/s | 0.00 | 1.00x | `0x1` | `0x600d5afecafe0001` |
| `idle-step` | 2 | 8 | 0.108 | 0.110 | 0.127 | 0.127 | 8825.15 steps/s | 0.00 | 0.84x | `0x1` | `0x600d5afecafe0001` |
| `idle-step` | 4 | 8 | 0.108 | 0.110 | 0.119 | 0.119 | 8815.43 steps/s | 0.00 | 0.84x | `0x1` | `0x600d5afecafe0001` |
| `idle-step` | 8 | 8 | 0.062 | 0.064 | 0.080 | 0.080 | 14711.29 steps/s | 0.00 | 1.39x | `0x1` | `0x600d5afecafe0001` |
| `python-boot` | 1 | 5 | 283.267 | 284.598 | 287.344 | 287.344 | 2.75 boots/s | 0.00 | 1.00x | `0x1` | `0x000000000000006e` |
| `python-boot` | 2 | 5 | 345.106 | 349.859 | 354.917 | 354.917 | 2.37 boots/s | 0.00 | 0.86x | `0x3` | `0x000000000000006e` |
| `python-boot` | 4 | 5 | 348.852 | 356.661 | 360.889 | 360.889 | 2.34 boots/s | 0.00 | 0.85x | `0xf` | `0x000000000000006e` |
| `python-boot` | 8 | 5 | 353.243 | 358.463 | 364.925 | 364.925 | 2.30 boots/s | 0.00 | 0.84x | `0xff` | `0x000000000000006e` |

### Host Process CPU & Host Driving Steps

| Suite | vCPUs | User+Sys CPU (ms) | CPU % Wall | Host Steps | Host CBs | Max RSS (KiB) |
|---|---:|---:|---:|---:|---:|---:|
| `compute` | 1 | 0.00 | 0.0% | 8 | 0 | 14216 |
| `compute` | 2 | 0.00 | 0.0% | 8 | 0 | 19160 |
| `compute` | 4 | 0.00 | 0.0% | 8 | 0 | 19296 |
| `compute` | 8 | 15.62 | 9.1% | 8 | 0 | 19444 |
| `skew` | 1 | 0.00 | 0.0% | 8 | 0 | 19444 |
| `skew` | 2 | 0.00 | 0.0% | 8 | 0 | 19444 |
| `skew` | 4 | 31.25 | 5.9% | 8 | 0 | 19448 |
| `skew` | 8 | 0.00 | 0.0% | 8 | 0 | 19544 |
| `pipeline` | 1 | 15.62 | 15.0% | 8 | 0 | 19544 |
| `pipeline` | 2 | 93.75 | 18.8% | 8 | 0 | 19544 |
| `pipeline` | 4 | 62.50 | 8.1% | 8 | 0 | 19544 |
| `pipeline` | 8 | 328.12 | 25.5% | 8 | 0 | 19632 |
| `hostio` | 1 | 31.25 | 17.6% | 16 | 16 | 19632 |
| `hostio` | 2 | 109.38 | 49.1% | 16 | 16 | 19856 |
| `hostio` | 4 | 218.75 | 95.1% | 16 | 16 | 20000 |
| `hostio` | 8 | 484.38 | 178.8% | 16 | 16 | 20232 |
| `net` | 1 | 31.25 | 23.9% | 1054 | 0 | 20232 |
| `net` | 2 | 78.12 | 69.2% | 16 | 0 | 20448 |
| `net` | 4 | 31.25 | 33.5% | 16 | 0 | 20584 |
| `net` | 8 | 281.25 | 239.0% | 16 | 0 | 20760 |
| `idle-step` | 1 | 0.00 | 0.0% | 8 | 0 | 20760 |
| `idle-step` | 2 | 0.00 | 0.0% | 8 | 0 | 20760 |
| `idle-step` | 4 | 0.00 | 0.0% | 8 | 0 | 20760 |
| `idle-step` | 8 | 0.00 | 0.0% | 8 | 0 | 20760 |
| `python-boot` | 1 | 796.88 | 43.9% | 5 | 0 | 87240 |
| `python-boot` | 2 | 765.62 | 36.2% | 5 | 0 | 90404 |
| `python-boot` | 4 | 734.38 | 34.3% | 5 | 0 | 90448 |
| `python-boot` | 8 | 906.25 | 41.7% | 5 | 0 | 90544 |

### Work-Stealing Balance (`skew`)

| vCPUs | Hottest vCPU Work Share | Ideal Balanced Share | Speedup vs 1v | Ideal Work-Stealing Ceiling |
|---:|---:|---:|---:|---:|
| 1 | 100% | 100.0% | 1.00x | 1.00x |
| 2 | 50% | 50.0% | 1.65x | 2.00x |
| 4 | 26% | 25.0% | 3.24x | 4.00x |
| 8 | 13% | 12.5% | 5.74x | 8.00x |

### Cold-Boot Startup Latency

| Suite | vCPUs | Startup (ms) |
|---|---:|---:|
| `idle-step` | 1 | 67.22 |
| `idle-step` | 2 | 69.00 |
| `idle-step` | 4 | 70.11 |
| `idle-step` | 8 | 73.51 |
| `python-boot` | 1 | 284.60 |
| `python-boot` | 2 | 349.86 |
| `python-boot` | 4 | 356.66 |
| `python-boot` | 8 | 358.46 |

### Hyperlight WHP SMP Per-Port Exit, Interrupt, & Dormant-AP Telemetry

| Suite | vCPUs | VM Exits | VirtqNotify | Halt | SendIpi | ParkVcpu | Kick EINTR | Scalar OUT | Signal MSIs | Coalesced IPIs | Dormant AP Epochs |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `compute` | 2 | 65 | 0 | 8 | 35 | 22 | 2 | 0 | 35 | 0 | 0 |
| `compute` | 4 | 116 | 0 | 8 | 59 | 49 | 3 | 0 | 94 | 0 | 0 |
| `compute` | 8 | 248 | 0 | 8 | 131 | 109 | 0 | 0 | 356 | 2 | 0 |
| `skew` | 2 | 109 | 0 | 8 | 80 | 21 | 8 | 0 | 80 | 0 | 0 |
| `skew` | 4 | 236 | 0 | 8 | 172 | 56 | 4 | 0 | 413 | 0 | 0 |
| `skew` | 8 | 515 | 0 | 8 | 371 | 136 | 5 | 0 | 1692 | 22 | 0 |
| `pipeline` | 2 | 2365 | 0 | 8 | 2029 | 328 | 5 | 0 | 2029 | 0 | 0 |
| `pipeline` | 4 | 3088 | 0 | 8 | 2368 | 712 | 3 | 0 | 4223 | 9 | 0 |
| `pipeline` | 8 | 7188 | 0 | 8 | 4535 | 2645 | 6 | 0 | 8295 | 116 | 0 |
| `hostio` | 2 | 1968 | 1372 | 24 | 290 | 282 | 9 | 0 | 290 | 0 | 5 |
| `hostio` | 4 | 2225 | 1376 | 24 | 417 | 408 | 7 | 0 | 436 | 3 | 38 |
| `hostio` | 8 | 2873 | 1266 | 24 | 778 | 805 | 7 | 0 | 882 | 1 | 105 |
| `net` | 2 | 1250 | 1159 | 16 | 46 | 29 | 8 | 0 | 46 | 0 | 4 |
| `net` | 4 | 1362 | 1203 | 16 | 79 | 64 | 7 | 0 | 112 | 0 | 17 |
| `net` | 8 | 1537 | 1241 | 16 | 144 | 136 | 7 | 0 | 313 | 0 | 52 |
| `idle-step` | 2 | 8 | 0 | 8 | 0 | 0 | 0 | 0 | 0 | 0 | 8 |
| `idle-step` | 4 | 8 | 0 | 8 | 0 | 0 | 0 | 0 | 0 | 0 | 24 |
| `idle-step` | 8 | 8 | 0 | 8 | 0 | 0 | 0 | 0 | 0 | 0 | 56 |
| `python-boot` | 2 | 214 | 105 | 10 | 64 | 30 | 0 | 0 | 64 | 0 | 0 |
| `python-boot` | 4 | 245 | 105 | 10 | 69 | 46 | 0 | 0 | 69 | 0 | 0 |
| `python-boot` | 8 | 277 | 105 | 10 | 66 | 61 | 0 | 0 | 66 | 0 | 20 |
