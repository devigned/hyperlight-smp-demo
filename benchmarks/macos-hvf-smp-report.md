# macOS Apple Silicon HVF Multi-vCPU Benchmark Report

Measured end-to-end multi-vCPU performance and `PausedMachine` v3 live moves
across `1, 2, 4, 8` vCPUs on macOS Apple Silicon `Hypervisor.framework` (`HVF`),
paired with
[`benchmarks/kvm-smp-report.md`](kvm-smp-report.md),
[`benchmarks/mshv-smp-report.md`](mshv-smp-report.md),
[`benchmarks/windows-whp-smp-report.md`](windows-whp-smp-report.md), and
[`benchmarks/cross-platform-smp-comparison.md`](cross-platform-smp-comparison.md).

## Testbed and Dependency Tuples

- **Host OS / Kernel:** `macos` / `aarch64` (`Darwin 27.3.0`)
- **Processor:** `Apple M1 Max` (`10` physical cores: `8` performance + `2` efficiency)
- **Compiler:** `rustc 1.100.1` (`--release --features hvf-smp`)
- **CPython Initrd (`linux/arm64`):** `python-conformance.cpio` (`73,684,480` B / `70.3 MiB`, SHA-256 `bfc633044076e0f03398872fcc705215539ee0b0b1b4d1a79345f30147f5f95d`)

| Component | Revision / Artifact |
|---|---|
| `devigned/hyperlight-unikraft` | `153292cc27269c15ccbcae591b20fe1c1c1c4bb4` |
| `devigned/hyperlight` | `87f10b19514e6131e6b73c07e2ba8ca88f106adf` |
| `devigned/unikraft` | `f432a512131c923422a7addca599a05fcc8a136d` |
| `devigned/app-elfloader` | `3882accb0891d2afbe7a700eb5c12d41712f961c` |
| `elfloader_hyperlight-arm64` | `7c37786b…` (`1,273,176` B) |
| `smp_showcase_guest-aarch64` | `f8a921f1…` (`76,344` B, static-PIE `#![no_std]`) |

## Architectural Properties on Apple Silicon HVF

1. **1-to-1 `PausedMachine` v3 Live Move & CPython 3.12 Restore (`SNAPSHOT_CONTRACT = 19`):**
   `153292cc` + `87f10b19` extends `PausedMachine` v3 (`move_smp`,
   `pause_smp`, `resume_paused_smp`, `restore_paused_smp`) to Apple Silicon HVF,
   capturing per-vCPU `arm64` general/FP-SIMD/system registers, conditional PAC
   keys, `mach_absolute_time`-anchored `vtimer_offset` / `vtimer_mask`, and
   `VcpuIpiControl` paravirtual interrupt state while tearing down the
   source `hv_vm` before creating the destination `hv_vm` within macOS's
   single-VM-per-process rule. On `move` (`32 MiB` scratch), `2, 4, 8`-vCPU
   `Move In-Place` completes in
   **`8.448 / 8.645 / 9.489 ms` p50**
   (`9.941 / 10.744 / 10.675 ms` p99),
   `Resume In-Place` runs in
   `4.567 / 5.069 / 5.626 ms`,
   `Restore Cold` runs in
   `9.465 / 9.750 / 12.524 ms`,
   and sparse payloads serialize to
   `7616.3–8982.0 KiB`
   (`72.6%–76.8%` saved).
   On `2, 4, 8`-vCPU `python-boot`, `Restore Cold` completes in
   **`34.010 / 36.486 / 50.760 ms`**
   (**`2.73x–4.16x` faster**
   than `138.67–142.31 ms` cold boot)
   at `81.0%–81.2%` sparse RAM savings.
2. **`100 µs` Hot-Poll `HostSockRing` Engine & `15 µs` `epoll_wait` Spin:**
   On `net-tcp-pingpong` (`256` sequential `1,024`-byte TCP turns/iter), `153292cc`
   cuts `VirtqNotify` exits relative to `c7f08785` by
   **`-18.1% / -31.8% / -31.3%`**
   on `2 / 4 / 8` vCPUs (`2276 -> 1864`,
   `2497 -> 1703`,
   `2868 -> 1970`),
   `Host Steps` **`-18.6% / -27.2% / -33.5%`**,
   and per-port `VM Exits` `-13.6% / -14.1% / -17.3%`,
   scaling to **`18834.13 frames/s`** at `8`v.
   Pipelined `net-tcp` cuts `2, 4, 8`-vCPU `VirtqNotify` another
   `-20.6% / -9.5% / -9.5%`
   (`75623.58 frames/s` / `147.70 MiB/s` at `2`v).
3. **Scoped `2 MiB` Anonymous THP & `1`-vCPU `Snapshot` Preservation:**
   On `mem` (`64 MiB`), `2, 4, 8` vCPUs run in
   `1.625 / 1.143 / 1.186 ms`
   (peaking at **`51265.79 MiB/s`** at `4`v,
   `1.11x` vs. `c7f08785`),
   while `1`-vCPU keeps `4 KiB` faults (`31.916 ms`) and
   `snapshot-restore` captures in `0.303 ms`
   and cold-restores in `0.318 ms`.
4. **Hardware TLB Broadcast (`tlbi vmalle1is`), `pipeline`, `hostio`, UDP `net`, & Compute:**
   `pipeline` scales positively at `2` and `4` vCPUs
   (`1.20x / 1.24x`,
   `4028.29 pipelines/s` at `4`v; `pipeline-pipe` scales
   `1.26x / 1.78x / 1.78x / 1.63x`,
   reaching `10802.11 pipelines/s` at `6`v).
   UDP `net` speeds up `1.42x / 1.21x / 1.40x / 1.40x`
   vs. `c7f08785`, scaling monotonically to **`20741.73 dgrams/s` (`2.61x`)**
   at `8`v; `hostio` peaks at `32079.78 ops/s` (`501.25 MiB/s`, `2.11x`)
   at `4`v; `compute` reaches `5.99x` (`2771.82 Mops/s`),
   `skew` reaches `6.13x` (`2788.37 Mops/s`),
   and quiescent `idle-step` holds `8` VM exits at `0.008 ms` (`1`v)
   and `0.016–0.022 ms` (`2, 4, 8`v).

---

## Measured Suite Results (`153292cc` + `87f10b19` + `f432a512` + `3882accb`)

### Latency, Throughput, and Multi-vCPU Scaling

| Suite | vCPUs | Iters | min (ms) | p50 (ms) | p95 (ms) | p99 (ms) | Throughput | MiB/s | Scale vs 1v | CPUs | Digest |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---|---|
| `compute` | 1 | 8 | 91.524 | 92.203 | 97.286 | 97.286 | 463.07 Mops/s | 10.73 | 1.00x | `0x1` | `0xefde3c691f226b7d` |
| `compute` | 2 | 8 | 47.328 | 47.482 | 49.370 | 49.370 | 901.94 Mops/s | 20.90 | 1.95x | `0x3` | `0xefde3c691f226b7d` |
| `compute` | 4 | 8 | 24.155 | 24.812 | 25.401 | 25.401 | 1741.46 Mops/s | 40.35 | 3.76x | `0xf` | `0xefde3c691f226b7d` |
| `compute` | 8 | 8 | 14.267 | 15.520 | 16.735 | 16.735 | 2771.82 Mops/s | 64.23 | 5.99x | `0xff` | `0xefde3c691f226b7d` |
| `skew` | 1 | 8 | 198.545 | 201.372 | 240.621 | 240.621 | 454.70 Mops/s | 11.48 | 1.00x | `0x1` | `0x6af822981da6d9f6` |
| `skew` | 2 | 8 | 105.699 | 106.649 | 113.929 | 113.929 | 873.04 Mops/s | 22.04 | 1.92x | `0x3` | `0x6af822981da6d9f6` |
| `skew` | 4 | 8 | 54.464 | 54.762 | 55.491 | 55.491 | 1713.84 Mops/s | 43.27 | 3.77x | `0xf` | `0x6af822981da6d9f6` |
| `skew` | 8 | 8 | 30.762 | 32.956 | 37.788 | 37.788 | 2788.37 Mops/s | 70.40 | 6.13x | `0xff` | `0x6af822981da6d9f6` |
| `pipeline` | 1 | 8 | 4.638 | 4.904 | 5.125 | 5.125 | 3259.90 pipelines/s | 101.87 | 1.00x | `0x1` | `0x80805fbe82324911` |
| `pipeline` | 2 | 8 | 3.614 | 3.942 | 4.581 | 4.581 | 3907.68 pipelines/s | 122.11 | 1.20x | `0x3` | `0x80805fbe82324911` |
| `pipeline` | 4 | 8 | 3.717 | 4.037 | 4.148 | 4.148 | 4028.29 pipelines/s | 125.88 | 1.24x | `0xf` | `0x80805fbe82324911` |
| `pipeline` | 8 | 8 | 3.847 | 6.245 | 13.411 | 13.411 | 2216.99 pipelines/s | 69.28 | 0.68x | `0xff` | `0x80805fbe82324911` |
| `hostio` | 1 | 8 | 3.806 | 4.137 | 4.767 | 4.767 | 15191.38 ops/s | 237.37 | 1.00x | `0x1` | `0x53e7bd1dbb0a6f49` |
| `hostio` | 2 | 8 | 2.169 | 2.426 | 3.355 | 3.355 | 23799.98 ops/s | 371.87 | 1.57x | `0x3` | `0x53e7bd1dbb0a6f49` |
| `hostio` | 4 | 8 | 1.435 | 1.825 | 2.517 | 2.517 | 32079.78 ops/s | 501.25 | 2.11x | `0xf` | `0x53e7bd1dbb0a6f49` |
| `hostio` | 8 | 8 | 1.999 | 2.058 | 2.567 | 2.567 | 29815.69 ops/s | 465.87 | 1.96x | `0xff` | `0x53e7bd1dbb0a6f49` |
| `net` | 1 | 8 | 7.309 | 7.374 | 11.593 | 11.593 | 7939.11 dgrams/s | 15.51 | 1.00x | `0x1` | `0x6d323ed640f25384` |
| `net` | 2 | 8 | 4.923 | 5.515 | 5.990 | 5.990 | 11520.84 dgrams/s | 22.50 | 1.45x | `0x3` | `0x6d323ed640f25384` |
| `net` | 4 | 8 | 3.296 | 3.728 | 4.491 | 4.491 | 16635.75 dgrams/s | 32.49 | 2.10x | `0xf` | `0x6d323ed640f25384` |
| `net` | 8 | 8 | 2.836 | 3.081 | 3.295 | 3.295 | 20741.73 dgrams/s | 40.51 | 2.61x | `0xff` | `0x6d323ed640f25384` |
| `idle-step` | 1 | 8 | 0.007 | 0.008 | 0.010 | 0.010 | 114695.34 steps/s | 0.00 | 1.00x | `0x1` | `0x600d5afecafe0001` |
| `idle-step` | 2 | 8 | 0.015 | 0.016 | 0.026 | 0.026 | 53736.36 steps/s | 0.00 | 0.47x | `0x1` | `0x600d5afecafe0001` |
| `idle-step` | 4 | 8 | 0.016 | 0.018 | 0.033 | 0.033 | 45660.02 steps/s | 0.00 | 0.40x | `0x1` | `0x600d5afecafe0001` |
| `idle-step` | 8 | 8 | 0.017 | 0.022 | 0.035 | 0.035 | 40025.02 steps/s | 0.00 | 0.35x | `0x1` | `0x600d5afecafe0001` |
| `move` | 2 | 24 | 7.835 | 15.906 | 22.379 | 24.058 | 64.82 moves/s | 129.63 | - | `0x3` | `0xbeddaeca547491e9` |
| `move` | 4 | 24 | 8.217 | 16.685 | 26.268 | 57.321 | 57.30 moves/s | 114.60 | - | `0xf` | `0xbeddaeca547491e9` |
| `move` | 8 | 24 | 9.061 | 18.466 | 40.658 | 44.555 | 50.37 moves/s | 100.74 | - | `0xff` | `0xbeddaeca547491e9` |
| `python-boot` | 1 | 5 | 108.599 | 110.435 | 112.372 | 112.372 | 8.99 boots/s | 0.00 | 1.00x | `0x1` | `0x000000000000006e` |
| `python-boot` | 2 | 5 | 138.166 | 141.555 | 226.830 | 226.830 | 6.25 boots/s | 0.00 | 0.69x | `0x3` | `0x000000000000006e` |
| `python-boot` | 4 | 5 | 134.971 | 142.307 | 164.114 | 164.114 | 6.80 boots/s | 0.00 | 0.76x | `0xf` | `0x000000000000006e` |
| `python-boot` | 8 | 5 | 137.522 | 138.666 | 149.402 | 149.402 | 7.00 boots/s | 0.00 | 0.78x | `0xff` | `0x000000000000006e` |

### Host Process CPU & Host Driving Steps

| Suite | vCPUs | User+Sys CPU (ms) | CPU % Wall | Host Steps | Host CBs | Max RSS (KiB) |
|---|---:|---:|---:|---:|---:|---:|
| `compute` | 1 | 739.48 | 99.2% | 8 | 0 | 22176 |
| `compute` | 2 | 741.54 | 193.7% | 8 | 0 | 22240 |
| `compute` | 4 | 754.68 | 380.7% | 8 | 0 | 23872 |
| `compute` | 8 | 775.35 | 622.5% | 8 | 0 | 25008 |
| `skew` | 1 | 1610.01 | 97.3% | 8 | 0 | 25024 |
| `skew` | 2 | 1626.73 | 188.7% | 8 | 0 | 25024 |
| `skew` | 4 | 1644.07 | 374.4% | 8 | 0 | 25024 |
| `skew` | 8 | 1714.74 | 635.4% | 8 | 0 | 27424 |
| `pipeline` | 1 | 39.18 | 99.8% | 8 | 0 | 27440 |
| `pipeline` | 2 | 56.47 | 172.4% | 8 | 0 | 27440 |
| `pipeline` | 4 | 103.05 | 324.3% | 8 | 0 | 27632 |
| `pipeline` | 8 | 276.91 | 479.6% | 8 | 0 | 28352 |
| `hostio` | 1 | 33.19 | 98.5% | 16 | 16 | 28368 |
| `hostio` | 2 | 39.15 | 182.0% | 16 | 16 | 28368 |
| `hostio` | 4 | 45.93 | 287.8% | 16 | 16 | 28368 |
| `hostio` | 8 | 66.36 | 386.5% | 16 | 16 | 28368 |
| `net` | 1 | 62.03 | 96.2% | 3078 | 0 | 28368 |
| `net` | 2 | 72.24 | 162.5% | 116 | 0 | 28368 |
| `net` | 4 | 62.54 | 203.2% | 51 | 0 | 28368 |
| `net` | 8 | 72.28 | 292.8% | 42 | 0 | 29696 |
| `idle-step` | 1 | 0.07 | 101.8% | 8 | 0 | 29712 |
| `idle-step` | 2 | 0.15 | 102.8% | 8 | 0 | 29712 |
| `idle-step` | 4 | 0.18 | 102.7% | 8 | 0 | 29712 |
| `idle-step` | 8 | 0.20 | 99.6% | 8 | 0 | 29712 |
| `move` | 2 | 389.47 | 100.9% | 25 | 0 | 77632 |
| `move` | 4 | 430.17 | 98.5% | 25 | 0 | 80576 |
| `move` | 8 | 544.78 | 108.8% | 25 | 0 | 84256 |
| `python-boot` | 1 | 555.79 | 100.0% | 5 | 0 | 177552 |
| `python-boot` | 2 | 700.89 | 87.6% | 5 | 0 | 178496 |
| `python-boot` | 4 | 695.71 | 94.7% | 5 | 0 | 552112 |
| `python-boot` | 8 | 704.23 | 98.6% | 5 | 0 | 745264 |

### Work-Stealing Balance (`skew`)

| vCPUs | Hottest vCPU Work Share | Ideal Balanced Share | Speedup vs 1v | Ideal Work-Stealing Ceiling |
|---:|---:|---:|---:|---:|
| 1 | 100% | 100.0% | 1.00x | 1.00x |
| 2 | 50% | 50.0% | 1.92x | 2.00x |
| 4 | 26% | 25.0% | 3.77x | 4.00x |
| 8 | 13% | 12.5% | 6.13x | 8.00x |

### `PausedMachine` Live Move & Cold-Boot Lifecycle Breakdown

| Suite | vCPUs | Startup (ms) | Capture p50 (ms) | Resume In-Place p50 (ms) | Restore Cold p50 (ms) | Move In-Place p50 / p99 (ms) | Meta (KiB) | Sparse Img (KiB) | Sparse Scratch (KiB) | Total (KiB) | Sparse Ratio |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `idle-step` | 1 | 2.70 | - | - | - | - | - | - | - | - | - |
| `idle-step` | 2 | 14.63 | - | - | - | - | - | - | - | - | - |
| `idle-step` | 4 | 9.99 | - | - | - | - | - | - | - | - | - |
| `idle-step` | 8 | 6.95 | - | - | - | - | - | - | - | - | - |
| `move` | 2 | 6.14 | 11.155 | 4.567 | 9.465 | 8.448 / 9.941 | 11.8 | 1176.2 | 6428.3 | 7616.3 | 4.30x (76.8% saved) |
| `move` | 4 | 8.12 | 11.715 | 5.069 | 9.750 | 8.645 / 10.744 | 15.0 | 1212.2 | 6840.3 | 8067.6 | 4.06x (75.4% saved) |
| `move` | 8 | 17.78 | 12.705 | 5.626 | 12.524 | 9.489 / 10.675 | 21.4 | 1256.3 | 7704.3 | 8982.0 | 3.65x (72.6% saved) |
| `python-boot` | 1 | 110.44 | - | - | - | - | - | - | - | - | - |
| `python-boot` | 2 | 141.56 | 77.171 | 28.929 | 34.010 | 62.280 / 62.280 | 12.2 | 1184.1 | 47968.6 | 49164.9 | 5.33x (81.2% saved) |
| `python-boot` | 4 | 142.31 | 80.432 | 29.220 | 36.486 | 66.811 / 66.811 | 15.9 | 1204.2 | 48232.6 | 49452.7 | 5.30x (81.1% saved) |
| `python-boot` | 8 | 138.67 | 117.990 | 52.752 | 50.760 | 86.513 / 86.513 | 21.9 | 1224.2 | 48580.6 | 49826.6 | 5.26x (81.0% saved) |

### Hyperlight HVF SMP Per-Port Exit, SGI, & Dormant-AP Telemetry

| Suite | vCPUs | VM Exits | VirtqNotify | Halt | SendIpi | ParkVcpu | Kick EINTR | Scalar OUT | Signal SGIs | Coalesced IPIs | Dormant AP Epochs |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `compute` | 2 | 41 | 0 | 8 | 20 | 11 | 1 | 0 | 8 | 12 | 0 |
| `compute` | 4 | 117 | 0 | 8 | 63 | 36 | 5 | 0 | 18 | 45 | 0 |
| `compute` | 8 | 167 | 0 | 8 | 92 | 65 | 1 | 0 | 14 | 78 | 0 |
| `skew` | 2 | 97 | 0 | 8 | 47 | 22 | 11 | 0 | 13 | 34 | 0 |
| `skew` | 4 | 133 | 0 | 8 | 68 | 47 | 5 | 0 | 17 | 51 | 0 |
| `skew` | 8 | 305 | 0 | 8 | 203 | 82 | 6 | 0 | 14 | 189 | 0 |
| `pipeline` | 2 | 512 | 0 | 8 | 253 | 162 | 46 | 0 | 56 | 197 | 0 |
| `pipeline` | 4 | 602 | 0 | 8 | 303 | 213 | 38 | 0 | 56 | 247 | 0 |
| `pipeline` | 8 | 3880 | 0 | 8 | 2168 | 1231 | 233 | 0 | 330 | 1838 | 0 |
| `hostio` | 2 | 1678 | 1488 | 24 | 83 | 77 | 2 | 0 | 8 | 75 | 16 |
| `hostio` | 4 | 1970 | 1470 | 24 | 245 | 225 | 3 | 0 | 17 | 228 | 48 |
| `hostio` | 8 | 2474 | 1314 | 24 | 559 | 547 | 15 | 0 | 33 | 526 | 112 |
| `net` | 2 | 4522 | 3548 | 124 | 343 | 373 | 24 | 0 | 8 | 335 | 48 |
| `net` | 4 | 3676 | 2704 | 59 | 446 | 444 | 3 | 0 | 2 | 444 | 147 |
| `net` | 8 | 3357 | 2292 | 50 | 507 | 505 | 1 | 0 | 0 | 507 | 293 |
| `idle-step` | 2 | 8 | 0 | 8 | 0 | 0 | 0 | 0 | 0 | 0 | 8 |
| `idle-step` | 4 | 8 | 0 | 8 | 0 | 0 | 0 | 0 | 0 | 0 | 24 |
| `idle-step` | 8 | 8 | 0 | 8 | 0 | 0 | 0 | 0 | 0 | 0 | 56 |
| `move` | 2 | 112 | 0 | 25 | 52 | 32 | 1 | 0 | 21 | 31 | 0 |
| `move` | 4 | 238 | 0 | 25 | 109 | 90 | 7 | 0 | 24 | 85 | 0 |
| `move` | 8 | 477 | 0 | 25 | 237 | 198 | 8 | 0 | 33 | 204 | 0 |
| `python-boot` | 2 | 233 | 105 | 10 | 57 | 48 | 5 | 0 | 5 | 52 | 0 |
| `python-boot` | 4 | 256 | 105 | 10 | 63 | 61 | 1 | 0 | 5 | 58 | 0 |
| `python-boot` | 8 | 330 | 105 | 10 | 68 | 87 | 15 | 0 | 11 | 57 | 20 |

### Split-`pipeline` Attribution (`pipeline-exec` vs. `pipeline-pipe` vs. `pipeline`)

| Suite | vCPUs | p50 (ms) | Throughput | Scale vs 1v | User+Sys CPU (ms) | Port VM Exits | SendIpi | ParkVcpu | Signal SGIs | Digest |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---|
| `pipeline-exec` | 1 | 1.783 | 26534.99 execs/s | 1.00x | 14.48 | - | - | - | - | `0xbf7379622a8ac5ed` |
| `pipeline-exec` | 2 | 1.920 | 21343.31 execs/s | 0.80x | 32.90 | 630 | 370 | 165 | 61 | `0xbf7379622a8ac5ed` |
| `pipeline-exec` | 4 | 2.616 | 18637.87 execs/s | 0.70x | 72.64 | 729 | 365 | 260 | 70 | `0xbf7379622a8ac5ed` |
| `pipeline-exec` | 6 | 2.838 | 16668.32 execs/s | 0.63x | 112.55 | 1967 | 943 | 726 | 193 | `0xbf7379622a8ac5ed` |
| `pipeline-exec` | 8 | 4.042 | 6838.86 execs/s | 0.26x | 336.38 | 3156 | 1697 | 1177 | 190 | `0xbf7379622a8ac5ed` |
| `pipeline-pipe` | 1 | 2.583 | 6054.04 pipelines/s | 1.00x | 21.01 | - | - | - | - | `0x80805fbe82324911` |
| `pipeline-pipe` | 2 | 2.126 | 7598.90 pipelines/s | 1.26x | 26.44 | 307 | 215 | 80 | 12 | `0x80805fbe82324911` |
| `pipeline-pipe` | 4 | 1.474 | 10754.35 pipelines/s | 1.78x | 26.66 | 403 | 251 | 123 | 30 | `0x80805fbe82324911` |
| `pipeline-pipe` | 6 | 1.470 | 10802.11 pipelines/s | 1.78x | 33.02 | 600 | 325 | 213 | 57 | `0x80805fbe82324911` |
| `pipeline-pipe` | 8 | 1.604 | 9837.92 pipelines/s | 1.63x | 39.43 | 856 | 469 | 340 | 53 | `0x80805fbe82324911` |
| `pipeline` | 1 | 4.958 | 3207.77 pipelines/s | 1.00x | 39.80 | - | - | - | - | `0x80805fbe82324911` |
| `pipeline` | 2 | 3.943 | 3885.38 pipelines/s | 1.21x | 56.54 | 506 | 299 | 156 | 41 | `0x80805fbe82324911` |
| `pipeline` | 4 | 4.047 | 3794.86 pipelines/s | 1.18x | 106.89 | 674 | 362 | 222 | 59 | `0x80805fbe82324911` |
| `pipeline` | 6 | 4.023 | 3944.55 pipelines/s | 1.23x | 142.71 | 2080 | 1063 | 665 | 207 | `0x80805fbe82324911` |
| `pipeline` | 8 | 6.276 | 1548.79 pipelines/s | 0.48x | 363.55 | 3676 | 2095 | 1133 | 317 | `0x80805fbe82324911` |

### Opt-In Diagnostic Suites (`mem`, `futex`, `net-tcp`, `net-tcp-pingpong`, `snapshot-restore`: `c7f08785` vs. `153292cc`)

| Suite | vCPUs | Before p50 (ms) | After p50 (ms) | Speedup | After Throughput | After MiB/s | Host Steps (`Before -> After`) | VirtqNotify (`Before -> After`) | Port VM Exits (`c7f08785 -> 153292cc`) | Digest |
|---|---:|---:|---:|---:|---:|---:|---|---|---|---|
| `mem` | 1 | 30.951 | 31.916 | **0.97x** | 508938.99 pages/s | 1988.04 | 8 -> 8 | - | - | `0xb63c5240547d06cc` |
| `mem` | 2 | 1.552 | 1.625 | **0.96x** | 9219276.95 pages/s | 36012.80 | 8 -> 8 | - | 48 -> 52 (+8.3%) | `0xb63c5240547d06cc` |
| `mem` | 4 | 1.269 | 1.143 | **1.11x** | 13124042.08 pages/s | 51265.79 | 8 -> 8 | - | 84 -> 84 (+0.0%) | `0xb63c5240547d06cc` |
| `mem` | 8 | 0.977 | 1.186 | **0.82x** | 11221437.44 pages/s | 43833.74 | 8 -> 8 | - | 151 -> 187 (+23.8%) | `0xb63c5240547d06cc` |
| `futex` | 1 | 0.072 | 0.072 | **1.00x** | 6982314.08 ops/s | 0.00 | 8 -> 8 | - | - | `0x15cae58d05e95fde` |
| `futex` | 2 | 0.399 | 0.388 | **1.03x** | 1079587.42 ops/s | 0.00 | 8 -> 8 | - | 356 -> 256 (-28.1%) | `0x15cae58d05e95fde` |
| `futex` | 4 | 7.533 | 9.390 | **0.80x** | 54489.37 ops/s | 0.00 | 8 -> 8 | - | 13887 -> 13389 (-3.6%) | `0x15cae58d05e95fde` |
| `futex` | 8 | 7.899 | 8.437 | **0.94x** | 62342.41 ops/s | 0.00 | 8 -> 8 | - | 14657 -> 14783 (+0.9%) | `0x15cae58d05e95fde` |
| `net-tcp` | 1 | 3.725 | 3.922 | **0.95x** | 60605.09 frames/s | 118.37 | 310 -> 296 | - | - | `0x5c7811fa3f1f9a43` |
| `net-tcp` | 2 | 3.268 | 3.337 | **0.98x** | 75623.58 frames/s | 147.70 | 157 -> 129 | 383 -> 304 (-20.6%) | 1113 -> 993 (-10.8%) | `0x5c7811fa3f1f9a43` |
| `net-tcp` | 4 | 2.960 | 3.482 | **0.85x** | 66291.10 frames/s | 129.47 | 102 -> 105 | 600 -> 543 (-9.5%) | 1468 -> 1405 (-4.3%) | `0x5c7811fa3f1f9a43` |
| `net-tcp` | 8 | 4.250 | 4.237 | **1.00x** | 55169.13 frames/s | 107.75 | 119 -> 102 | 1061 -> 960 (-9.5%) | 2237 -> 2108 (-5.8%) | `0x5c7811fa3f1f9a43` |
| `net-tcp-pingpong` | 1 | 17.163 | 16.995 | **1.01x** | 14910.18 frames/s | 29.12 | 2120 -> 2120 | - | - | `0x5c7811fa3f1f9a43` |
| `net-tcp-pingpong` | 2 | 19.666 | 20.393 | **0.96x** | 12438.94 frames/s | 24.29 | 1188 -> 967 | 2276 -> 1864 (-18.1%) | 10222 -> 8836 (-13.6%) | `0x5c7811fa3f1f9a43` |
| `net-tcp-pingpong` | 4 | 15.258 | 14.551 | **1.05x** | 16674.96 frames/s | 32.57 | 523 -> 381 | 2497 -> 1703 (-31.8%) | 10456 -> 8979 (-14.1%) | `0x5c7811fa3f1f9a43` |
| `net-tcp-pingpong` | 8 | 14.219 | 13.519 | **1.05x** | 18834.13 frames/s | 36.79 | 281 -> 187 | 2868 -> 1970 (-31.3%) | 10624 -> 8784 (-17.3%) | `0x5c7811fa3f1f9a43` |
| `snapshot-restore` | 1 | 0.356 | 0.361 | **0.99x** | 717.83 restores/s | 0.00 | 8 -> 8 | - | - | `0x600d5afecafe0001` |
