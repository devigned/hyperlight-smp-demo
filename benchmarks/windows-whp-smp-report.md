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
| `devigned/hyperlight-unikraft` | `2dd16d4cb5e9a3ec7de79e5ba0181bd6a0a5ae6f` |
| `devigned/hyperlight` | `9641ab777b45a64fb4732898e5fbeff7325799ba` |
| `devigned/unikraft` | `b907244aed2b6846d6cffefd0900965849505dd5` |
| `elfloader_hyperlight-x86_64` | `0d12f4be…` (`1,019,672` B) |
| `smp_showcase_guest-x86_64` | `3dfcaad4…` (`51,344` B, static-PIE `#![no_std]`) |

## Architectural Properties on Windows WHP

1. **Shared Per-Partition Surrogate Mapping & xAPIC Emulation:** Multi-VP WHP
   partitions (`WHvPartitionPropertyCodeProcessorCount = N`,
   `WHvX64LocalApicEmulationModeXApic`) share one `hyperlight_surrogate.exe`
   file-mapping view across all `N` virtual processors (`WHvMapGpaRange2` /
   `WHvMapGpaRange`) and map `SealedWhpSmpInitrd` read-only into the partition.
   Every cell produces the exact 64-bit output digest of Linux KVM, Linux MSHV,
   and macOS HVF, and releases all surrogate processes cleanly on drop.
2. **Persistent `ApPool`, Shootdown Elision, & Unpinned SMP `hostsock`:**
   `WhpKicks` synchronizes `WHvCancelRunVirtualProcessor` readers against
   `WHvDeletePartition` and injects cross-VP IPIs via `WHvRequestInterrupt`
   (`WHvX64InterruptTypeFixed`). Shared read-only `ramfs` frame caching
   (`mmap_roshare`), local-owner `ukplat_smp_sync()` elision, and `4 µs`
   pre-`ParkVcpu` spinning cut `2, 4, 8`-vCPU `pipeline` `SendIpi` exits
   `-33.1% / -31.6% / -33.4%` (`3,122 / 3,376 / 6,299 -> 2,090 / 2,309 / 4,197`
   vs. `1ce883c7`) and per-port `VM Exits` `-26.8% / -23.8% / -32.5%`
   (`2,485 / 2,951 / 6,556`, cutting `2 / 4`-vCPU `pipeline` p50 to `78.568 /
   87.897 ms`). Unpinned synchronous SMP `hostsock` sends + persistent datagram
   `POLLOUT` + optimistic `net_recvfrom` cut `2, 4, 8`-vCPU `net` `Host Steps`
   to `16` (`Halt` `16`) and speed up `net` `3.14x` at `2` vCPUs (`4,266.48
   dgrams/s`, `1.21x` vs. `1`v), `4.21x` at `4` vCPUs (`5,573.07 dgrams/s`,
   `10.88 MiB/s`, `1.58x` vs. `1`v), and `2.77x` at `8` vCPUs (`4,492.02
   dgrams/s`, `1.27x` vs. `1`v) relative to `1ce883c7`. Dormant-AP epoch elision
   skips `8 / 24 / 56` AP entries on `2 / 4 / 8`-vCPU `idle-step` (`8` VM exits,
   `0.076–0.114 ms` p50).
3. **Compute & Cooperative Work-Stealing Scaling:** Across `4` physical Xeon
   cores (`8` SMT threads), `compute` scales `1.68x / 3.17x / 4.87x` (`2,125.35
   Mops/s` at `8`v) and `skew` scales `1.67x / 3.19x / 5.27x` (`2,330.77 Mops/s`
   at `8`v) with `50% / 26% / 13%` hottest-vCPU work share.
4. **Root-Partition `GetProcessTimes` & `PeakWorkingSetSize` Telemetry:** Under
   Hyper-V's Type-1 architecture, Windows NT runs in the root partition and
   dispatches guest VPs via `HvCallDispatchVp`. Win32 `GetProcessTimes` samples
   `15.625 ms` (`64 Hz`) root-partition clock ticks and therefore isolates
   root-partition host/kernel work (`0.00–31.25 ms` on uninterrupted guest-bound
   `compute`, vs. `93.75–390.62 ms` on `hostio` NTFS I/O and `750.00–843.75 ms`
   on `python-boot` partition setup), while `K32GetProcessMemoryInfo` reports
   the host process's private `PeakWorkingSetSize` (`14,208–20,876 KiB` native;
   `87,224–90,568 KiB` `python-boot`).
5. **Lazy Surrogate Pool, SLAT Pre-Population, & Buffered CPIO Cold Boot:**
   `DEFAULT_INITIAL_SURROGATES = 0` lazy surrogate spawning,
   `WHvAdviseGpaRange(WHvAdviseGpaRangeCodePopulate)` upfront SLAT population
   (eliminating `~45,000` per-page 4 KiB first-touch SLAT exits into `vid.sys`),
   and `256 KiB` buffered CPIO header caching cut `python-boot` latency
   `4.89x–5.74x` relative to the initial unoptimized WHP stack (`1,659.11–
   1,747.67 ms -> 289.04–350.32 ms`) and native `idle-step` VM startup
   `2.61x–3.32x` (`177.79–240.62 ms -> 65.44–72.42 ms`). Stopped-machine 2-VM
   `PausedMachine` live move (`--suite move`) remains Linux KVM-only.

---

## Measured Suite Results (`2dd16d4c` + `9641ab77` + `b907244a`)

### Latency, Throughput, and Multi-vCPU Scaling

| Suite | vCPUs | Iters | min (ms) | p50 (ms) | p95 (ms) | p99 (ms) | Throughput | MiB/s | Scale vs 1v | CPUs | Digest |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---|---|
| `compute` | 1 | 8 | 96.321 | 97.503 | 106.903 | 106.903 | 436.76 Mops/s | 10.12 | 1.00x | `0x1` | `0xefde3c691f226b7d` |
| `compute` | 2 | 8 | 57.109 | 58.463 | 60.507 | 60.507 | 733.04 Mops/s | 16.99 | 1.68x | `0x3` | `0xefde3c691f226b7d` |
| `compute` | 4 | 8 | 29.880 | 30.430 | 34.617 | 34.617 | 1383.42 Mops/s | 32.06 | 3.17x | `0xf` | `0xefde3c691f226b7d` |
| `compute` | 8 | 8 | 18.183 | 19.247 | 22.662 | 22.662 | 2125.35 Mops/s | 49.25 | 4.87x | `0xff` | `0xefde3c691f226b7d` |
| `skew` | 1 | 8 | 211.414 | 212.369 | 214.307 | 214.307 | 441.90 Mops/s | 11.16 | 1.00x | `0x1` | `0x6af822981da6d9f6` |
| `skew` | 2 | 8 | 125.620 | 127.480 | 129.097 | 129.097 | 738.45 Mops/s | 18.64 | 1.67x | `0x3` | `0x6af822981da6d9f6` |
| `skew` | 4 | 8 | 64.417 | 66.348 | 70.102 | 70.102 | 1407.67 Mops/s | 35.54 | 3.19x | `0xf` | `0x6af822981da6d9f6` |
| `skew` | 8 | 8 | 35.843 | 41.537 | 42.626 | 42.626 | 2330.77 Mops/s | 58.85 | 5.27x | `0xff` | `0x6af822981da6d9f6` |
| `pipeline` | 1 | 8 | 13.132 | 13.367 | 13.933 | 13.933 | 1186.62 pipelines/s | 37.08 | 1.00x | `0x1` | `0x80805fbe82324911` |
| `pipeline` | 2 | 8 | 71.000 | 78.568 | 81.942 | 81.942 | 204.45 pipelines/s | 6.39 | 0.17x | `0x3` | `0x80805fbe82324911` |
| `pipeline` | 4 | 8 | 85.296 | 87.897 | 111.905 | 111.905 | 170.64 pipelines/s | 5.33 | 0.14x | `0xf` | `0x80805fbe82324911` |
| `pipeline` | 8 | 8 | 143.024 | 153.105 | 174.948 | 174.948 | 102.87 pipelines/s | 3.21 | 0.09x | `0xff` | `0x80805fbe82324911` |
| `hostio` | 1 | 8 | 20.302 | 22.778 | 29.623 | 29.623 | 2752.11 ops/s | 43.00 | 1.00x | `0x1` | `0x53e7bd1dbb0a6f49` |
| `hostio` | 2 | 8 | 23.991 | 25.381 | 29.791 | 29.791 | 2447.22 ops/s | 38.24 | 0.89x | `0x3` | `0x53e7bd1dbb0a6f49` |
| `hostio` | 4 | 8 | 22.102 | 29.603 | 32.299 | 32.299 | 2242.58 ops/s | 35.04 | 0.81x | `0xf` | `0x53e7bd1dbb0a6f49` |
| `hostio` | 8 | 8 | 34.943 | 40.220 | 60.207 | 60.207 | 1496.33 ops/s | 23.38 | 0.54x | `0xff` | `0x53e7bd1dbb0a6f49` |
| `net` | 1 | 8 | 12.093 | 18.093 | 22.238 | 22.238 | 3536.25 dgrams/s | 6.91 | 1.00x | `0x1` | `0x6d323ed640f25384` |
| `net` | 2 | 8 | 11.626 | 14.787 | 18.599 | 18.599 | 4266.48 dgrams/s | 8.33 | 1.21x | `0x3` | `0x6d323ed640f25384` |
| `net` | 4 | 8 | 9.249 | 10.482 | 15.874 | 15.874 | 5573.07 dgrams/s | 10.88 | 1.58x | `0xf` | `0x6d323ed640f25384` |
| `net` | 8 | 8 | 11.119 | 12.033 | 24.025 | 24.025 | 4492.02 dgrams/s | 8.77 | 1.27x | `0xfe` | `0x6d323ed640f25384` |
| `idle-step` | 1 | 8 | 0.072 | 0.076 | 0.082 | 0.082 | 12951.27 steps/s | 0.00 | 1.00x | `0x1` | `0x600d5afecafe0001` |
| `idle-step` | 2 | 8 | 0.112 | 0.114 | 0.135 | 0.135 | 8238.08 steps/s | 0.00 | 0.64x | `0x1` | `0x600d5afecafe0001` |
| `idle-step` | 4 | 8 | 0.108 | 0.109 | 0.122 | 0.122 | 8876.07 steps/s | 0.00 | 0.69x | `0x1` | `0x600d5afecafe0001` |
| `idle-step` | 8 | 8 | 0.100 | 0.101 | 0.115 | 0.115 | 9431.74 steps/s | 0.00 | 0.73x | `0x1` | `0x600d5afecafe0001` |
| `python-boot` | 1 | 5 | 283.358 | 289.040 | 412.128 | 412.128 | 2.54 boots/s | 0.00 | 1.00x | `0x1` | `0x000000000000006e` |
| `python-boot` | 2 | 5 | 337.330 | 342.385 | 347.984 | 347.984 | 2.41 boots/s | 0.00 | 0.95x | `0x3` | `0x000000000000006e` |
| `python-boot` | 4 | 5 | 342.533 | 346.537 | 348.414 | 348.414 | 2.39 boots/s | 0.00 | 0.94x | `0xf` | `0x000000000000006e` |
| `python-boot` | 8 | 5 | 344.875 | 350.316 | 362.459 | 362.459 | 2.34 boots/s | 0.00 | 0.92x | `0xff` | `0x000000000000006e` |

### Host Process CPU & Host Driving Steps

| Suite | vCPUs | User+Sys CPU (ms) | CPU % Wall | Host Steps | Host CBs | Max RSS (KiB) |
|---|---:|---:|---:|---:|---:|---:|
| `compute` | 1 | 0.00 | 0.0% | 8 | 0 | 14208 |
| `compute` | 2 | 0.00 | 0.0% | 8 | 0 | 19092 |
| `compute` | 4 | 0.00 | 0.0% | 8 | 0 | 19208 |
| `compute` | 8 | 31.25 | 19.2% | 8 | 0 | 19344 |
| `skew` | 1 | 0.00 | 0.0% | 8 | 0 | 19344 |
| `skew` | 2 | 0.00 | 0.0% | 8 | 0 | 19460 |
| `skew` | 4 | 31.25 | 5.8% | 8 | 0 | 19476 |
| `skew` | 8 | 62.50 | 19.4% | 8 | 0 | 19612 |
| `pipeline` | 1 | 0.00 | 0.0% | 8 | 0 | 19612 |
| `pipeline` | 2 | 62.50 | 10.0% | 8 | 0 | 19612 |
| `pipeline` | 4 | 62.50 | 8.3% | 8 | 0 | 19620 |
| `pipeline` | 8 | 218.75 | 17.6% | 8 | 0 | 19724 |
| `hostio` | 1 | 93.75 | 50.4% | 16 | 16 | 19724 |
| `hostio` | 2 | 171.88 | 82.2% | 16 | 16 | 19956 |
| `hostio` | 4 | 140.62 | 61.6% | 16 | 16 | 20064 |
| `hostio` | 8 | 390.62 | 114.2% | 16 | 16 | 20308 |
| `net` | 1 | 46.88 | 32.4% | 1050 | 0 | 20308 |
| `net` | 2 | 46.88 | 39.1% | 16 | 0 | 20572 |
| `net` | 4 | 31.25 | 34.0% | 16 | 0 | 20700 |
| `net` | 8 | 109.38 | 96.0% | 16 | 0 | 20876 |
| `idle-step` | 1 | 0.00 | 0.0% | 8 | 0 | 20876 |
| `idle-step` | 2 | 0.00 | 0.0% | 8 | 0 | 20876 |
| `idle-step` | 4 | 0.00 | 0.0% | 8 | 0 | 20876 |
| `idle-step` | 8 | 0.00 | 0.0% | 8 | 0 | 20876 |
| `python-boot` | 1 | 828.12 | 42.1% | 5 | 0 | 87224 |
| `python-boot` | 2 | 750.00 | 36.2% | 5 | 0 | 90440 |
| `python-boot` | 4 | 781.25 | 37.3% | 5 | 0 | 90484 |
| `python-boot` | 8 | 843.75 | 39.6% | 5 | 0 | 90568 |

### Work-Stealing Balance (`skew`)

| vCPUs | Hottest vCPU Work Share | Ideal Balanced Share | Speedup vs 1v | Ideal Work-Stealing Ceiling |
|---:|---:|---:|---:|---:|
| 1 | 100% | 100.0% | 1.00x | 1.00x |
| 2 | 50% | 50.0% | 1.67x | 2.00x |
| 4 | 26% | 25.0% | 3.19x | 4.00x |
| 8 | 13% | 12.5% | 5.27x | 8.00x |

### Cold-Boot Startup Latency

| Suite | vCPUs | Startup (ms) |
|---|---:|---:|
| `idle-step` | 1 | 65.44 |
| `idle-step` | 2 | 68.15 |
| `idle-step` | 4 | 70.30 |
| `idle-step` | 8 | 72.42 |
| `python-boot` | 1 | 289.04 |
| `python-boot` | 2 | 342.38 |
| `python-boot` | 4 | 346.54 |
| `python-boot` | 8 | 350.32 |

### Hyperlight WHP SMP Per-Port Exit, Interrupt, & Dormant-AP Telemetry

| Suite | vCPUs | VM Exits | VirtqNotify | Halt | SendIpi | ParkVcpu | Kick EINTR | Scalar OUT | Signal MSIs | Coalesced IPIs | Dormant AP Epochs |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `compute` | 2 | 57 | 0 | 8 | 31 | 18 | 0 | 0 | 31 | 0 | 0 |
| `compute` | 4 | 122 | 0 | 8 | 66 | 48 | 0 | 0 | 99 | 0 | 0 |
| `compute` | 8 | 241 | 0 | 8 | 126 | 107 | 0 | 0 | 322 | 2 | 0 |
| `skew` | 2 | 108 | 0 | 8 | 81 | 19 | 5 | 0 | 81 | 0 | 0 |
| `skew` | 4 | 217 | 0 | 8 | 158 | 51 | 4 | 0 | 388 | 0 | 0 |
| `skew` | 8 | 553 | 0 | 8 | 412 | 133 | 2 | 0 | 1689 | 24 | 0 |
| `pipeline` | 2 | 2485 | 0 | 8 | 2090 | 387 | 1 | 0 | 2088 | 2 | 0 |
| `pipeline` | 4 | 2951 | 0 | 8 | 2309 | 634 | 3 | 0 | 4114 | 9 | 0 |
| `pipeline` | 8 | 6556 | 0 | 8 | 4197 | 2351 | 1 | 0 | 7962 | 78 | 0 |
| `hostio` | 2 | 2015 | 1309 | 24 | 343 | 339 | 12 | 0 | 343 | 0 | 3 |
| `hostio` | 4 | 2400 | 1382 | 24 | 500 | 494 | 12 | 0 | 526 | 1 | 40 |
| `hostio` | 8 | 3268 | 1331 | 24 | 935 | 978 | 4 | 0 | 1048 | 3 | 105 |
| `net` | 2 | 1272 | 1172 | 16 | 50 | 34 | 2 | 0 | 50 | 0 | 6 |
| `net` | 4 | 1386 | 1230 | 16 | 77 | 63 | 9 | 0 | 116 | 0 | 16 |
| `net` | 8 | 1583 | 1261 | 16 | 158 | 148 | 1 | 0 | 323 | 1 | 53 |
| `idle-step` | 2 | 8 | 0 | 8 | 0 | 0 | 0 | 0 | 0 | 0 | 8 |
| `idle-step` | 4 | 8 | 0 | 8 | 0 | 0 | 0 | 0 | 0 | 0 | 24 |
| `idle-step` | 8 | 8 | 0 | 8 | 0 | 0 | 0 | 0 | 0 | 0 | 56 |
| `python-boot` | 2 | 206 | 105 | 10 | 60 | 26 | 0 | 0 | 60 | 0 | 0 |
| `python-boot` | 4 | 234 | 105 | 10 | 64 | 40 | 0 | 0 | 64 | 0 | 0 |
| `python-boot` | 8 | 273 | 105 | 10 | 63 | 60 | 0 | 0 | 63 | 0 | 20 |
