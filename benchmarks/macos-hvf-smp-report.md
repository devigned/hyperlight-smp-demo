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

| Component | Pinned Revision / Artifact | Measured Run Revision / Artifact |
|---|---|---|
| `devigned/hyperlight-unikraft` | `df4029f7fc1a5b82e71cc50170c0f9ab00b51e48` (`v0.22.1`) | `acd9b2937207728e9e1d2edc87748a4e7b67dd00` |
| `devigned/hyperlight` | `b278174ddeb97ea83becc3b7becf66a56c80e153` | `81788c964ad1cf6c536443e4ef53c30595775015` |
| `devigned/unikraft` | `7037d6200ce44635edc9ff0ecd72dde2c418881b` (`0`-byte diff) | `eafcc05e231ed816bf3d6ba9ee529d294e5714d7` |
| `devigned/app-elfloader` | `9aa48144ef31366d1b87a0b5c29acc6404466dc0` (`0`-byte diff) | `3882accb0891d2afbe7a700eb5c12d41712f961c` |
| `elfloader_hyperlight-arm64` | `093302d5…` (`1,286,368` B) | `052cd1b3…` (`1,286,368` B) |
| `smp_showcase_guest-aarch64` | `f8a921f1…` (`76,344` B, static-PIE `#![no_std]`) | `f8a921f1…` (`76,344` B, static-PIE `#![no_std]`) |

## Architectural Properties on Apple Silicon HVF

1. **Residency-Filtered `PausedMachine` v3 (`mincore` Unpopulated-Page Skip + Memoized SHA-256):**
   `PausedMachine` v3 captures per-vCPU `arm64` general/FP-SIMD/system
   registers, conditional PAC keys, `mach_absolute_time`-anchored
   `vtimer_offset` / `vtimer_mask`, and `VcpuIpiControl` paravirtual interrupt
   state while tearing down the source `hv_vm` before creating the destination
   `hv_vm` within macOS's single-VM-per-process rule. Skipping unpopulated
   scratch pages via `mincore` and memoizing sparse blob SHA-256 digests
   (`81788c96`) speeds up `2, 4, 8`-vCPU `move` epoch p50 relative to
   `153292cc` by
   **`2.31x / 2.34x / 2.23x`**
   (`6.900 / 7.134 / 8.298 ms`,
   `122.20 moves/s` at `2`v), cutting `Capture` p50
   **`-51.8% / -51.3% / -48.1%`**,
   `Resume In-Place` **`-79.0% / -79.8% / -72.5%`**
   (**`0.961 / 1.022 / 1.545 ms`**),
   `Restore Cold` **`-42.6% / -41.6% / -52.3%`**
   (`5.431 / 5.690 / 5.969 ms`),
   and `Move In-Place` to
   **`6.630 / 6.394 / 7.602 ms` p50**.
   On `2, 4, 8`-vCPU `python-boot`, `Restore Cold` drops to
   **`10.878 / 11.350 / 10.775 ms`**
   (`-68.0% / -68.9% / -78.8%` vs. `153292cc`,
   **`10.38x–11.36x` faster** than cold boot).
2. **`O(1)` `ramfs` FNV-1a Dentry Hash & Single-Walk `ukcpio` Cold Boot (`python-boot`):**
   `1, 2, 4, 8`-vCPU CPython 3.12 cold boot speeds up relative to `153292cc` by
   **`1.12x / 1.17x / 1.21x / 1.13x`**,
   reaching **`98.940 ms` (`10.04 boots/s`)** at `1` vCPU
   and `117.761–122.378 ms` across `2, 4, 8` vCPUs
   (cutting host CPU `-10.5%` to `-14.4%`).
3. **Idle-CPU Wake Placement (`schedcoop_wake_place`), `8 µs` Pre-Park Poll, & Positive `8`-vCPU `pipeline` Scaling:**
   Direct wake placement onto idle CPUs and hardware inner-shareable TLB
   broadcast (`tlbi vmalle1is`) speed up `2, 4, 8`-vCPU `pipeline` relative to
   `153292cc` by
   **`1.06x / 1.36x / 1.57x`**
   (`3.721 / 2.962 / 3.972 ms`),
   restoring **positive multi-vCPU scaling across all vCPU counts
   (`1.28x / 1.64x / 1.06x`,
   peaking at `5396.53 pipelines/s` at `4`v;
   `29135.24 execs/s` on `4`v `pipeline-exec`)**.
   `4, 8`-vCPU `futex` improves `1.25x / 1.23x`
   (`7.531 / 6.845 ms`),
   and `8`-vCPU `mem` (`2 MiB` THP) improves `1.24x`
   to **`0.958 ms` (`65258.61 MiB/s`)**.
4. **Compute, Work Stealing, `hostio`, `HostSockRing` TCP, & Quiescent Step Overhead:**
   `compute` reaches **`6.16x`** (`2959.82 Mops/s` at `8`v),
   `skew` reaches **`7.21x`** (`3404.91 Mops/s` at `8`v,
   `1.21x` faster than `153292cc`),
   `hostio` peaks at `34432.80 ops/s` (`538.01 MiB/s`, `2.11x`)
   at `4`v, UDP `net` scales monotonically to `18293.23 dgrams/s` (`2.55x`),
   `net-tcp` reaches `71932.32 frames/s` (`140.49 MiB/s`) at `4`v,
   `net-tcp-pingpong` scales to `17526.16 frames/s` at `8`v,
   `1`-vCPU `snapshot-restore` runs in `0.350 ms`,
   and `idle-step` holds `8` VM exits at `0.008 ms` (`1`v)
   and `0.018–0.019 ms` (`2, 4, 8`v).

---

## Measured Suite Results (`acd9b293` + `81788c96` + `eafcc05e` + `3882accb`)

### Latency, Throughput, and Multi-vCPU Scaling

| Suite | vCPUs | Iters | min (ms) | p50 (ms) | p95 (ms) | p99 (ms) | Throughput | MiB/s | Scale vs 1v | CPUs | Digest |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---|---|
| `compute` | 1 | 8 | 89.022 | 89.417 | 91.126 | 91.126 | 480.43 Mops/s | 11.13 | 1.00x | `0x1` | `0xefde3c691f226b7d` |
| `compute` | 2 | 8 | 46.899 | 47.271 | 48.230 | 48.230 | 906.23 Mops/s | 21.00 | 1.89x | `0x3` | `0xefde3c691f226b7d` |
| `compute` | 4 | 8 | 24.442 | 24.588 | 25.073 | 25.073 | 1750.02 Mops/s | 40.55 | 3.64x | `0xf` | `0xefde3c691f226b7d` |
| `compute` | 8 | 8 | 14.032 | 14.067 | 18.176 | 18.176 | 2959.82 Mops/s | 68.58 | 6.16x | `0xff` | `0xefde3c691f226b7d` |
| `skew` | 1 | 8 | 194.427 | 200.079 | 201.468 | 201.468 | 472.53 Mops/s | 11.93 | 1.00x | `0x1` | `0x6af822981da6d9f6` |
| `skew` | 2 | 8 | 104.087 | 105.760 | 107.443 | 107.443 | 888.40 Mops/s | 22.43 | 1.88x | `0x3` | `0x6af822981da6d9f6` |
| `skew` | 4 | 8 | 52.889 | 54.051 | 54.444 | 54.444 | 1744.25 Mops/s | 44.04 | 3.69x | `0xf` | `0x6af822981da6d9f6` |
| `skew` | 8 | 8 | 27.251 | 27.346 | 29.278 | 29.278 | 3404.91 Mops/s | 85.97 | 7.21x | `0xff` | `0x6af822981da6d9f6` |
| `pipeline` | 1 | 8 | 4.544 | 4.777 | 5.321 | 5.321 | 3291.27 pipelines/s | 102.85 | 1.00x | `0x1` | `0x80805fbe82324911` |
| `pipeline` | 2 | 8 | 3.692 | 3.721 | 3.977 | 3.977 | 4223.02 pipelines/s | 131.97 | 1.28x | `0x3` | `0x80805fbe82324911` |
| `pipeline` | 4 | 8 | 2.867 | 2.962 | 3.038 | 3.038 | 5396.53 pipelines/s | 168.64 | 1.64x | `0xf` | `0x80805fbe82324911` |
| `pipeline` | 8 | 8 | 3.790 | 3.972 | 6.897 | 6.897 | 3489.64 pipelines/s | 109.05 | 1.06x | `0xff` | `0x80805fbe82324911` |
| `hostio` | 1 | 8 | 3.780 | 3.849 | 4.359 | 4.359 | 16337.04 ops/s | 255.27 | 1.00x | `0x1` | `0x53e7bd1dbb0a6f49` |
| `hostio` | 2 | 8 | 2.078 | 2.230 | 2.926 | 2.926 | 27162.70 ops/s | 424.42 | 1.66x | `0x3` | `0x53e7bd1dbb0a6f49` |
| `hostio` | 4 | 8 | 1.452 | 1.793 | 2.324 | 2.324 | 34432.80 ops/s | 538.01 | 2.11x | `0xf` | `0x53e7bd1dbb0a6f49` |
| `hostio` | 8 | 8 | 1.807 | 1.957 | 2.057 | 2.057 | 32820.78 ops/s | 512.82 | 2.01x | `0xff` | `0x53e7bd1dbb0a6f49` |
| `net` | 1 | 8 | 8.227 | 8.343 | 12.310 | 12.310 | 7178.52 dgrams/s | 14.02 | 1.00x | `0x1` | `0x6d323ed640f25384` |
| `net` | 2 | 8 | 4.549 | 5.319 | 5.461 | 5.461 | 12286.38 dgrams/s | 24.00 | 1.71x | `0x3` | `0x6d323ed640f25384` |
| `net` | 4 | 8 | 3.693 | 4.005 | 4.231 | 4.231 | 16010.13 dgrams/s | 31.27 | 2.23x | `0xf` | `0x6d323ed640f25384` |
| `net` | 8 | 8 | 3.394 | 3.462 | 3.729 | 3.729 | 18293.23 dgrams/s | 35.73 | 2.55x | `0xff` | `0x6d323ed640f25384` |
| `idle-step` | 1 | 8 | 0.008 | 0.008 | 0.011 | 0.011 | 106489.18 steps/s | 0.00 | 1.00x | `0x1` | `0x600d5afecafe0001` |
| `idle-step` | 2 | 8 | 0.017 | 0.019 | 0.028 | 0.028 | 43547.13 steps/s | 0.00 | 0.41x | `0x1` | `0x600d5afecafe0001` |
| `idle-step` | 4 | 8 | 0.017 | 0.018 | 0.031 | 0.031 | 44219.42 steps/s | 0.00 | 0.42x | `0x1` | `0x600d5afecafe0001` |
| `idle-step` | 8 | 8 | 0.017 | 0.018 | 0.028 | 0.028 | 49676.48 steps/s | 0.00 | 0.47x | `0x1` | `0x600d5afecafe0001` |
| `move` | 2 | 24 | 6.068 | 6.900 | 11.502 | 12.157 | 122.20 moves/s | 244.40 | - | `0x3` | `0xbeddaeca547491e9` |
| `move` | 4 | 24 | 6.266 | 7.134 | 12.081 | 12.175 | 119.65 moves/s | 239.29 | - | `0xf` | `0xbeddaeca547491e9` |
| `move` | 8 | 24 | 7.323 | 8.298 | 13.446 | 14.576 | 103.89 moves/s | 207.78 | - | `0xff` | `0xbeddaeca547491e9` |
| `python-boot` | 1 | 5 | 95.068 | 98.940 | 101.494 | 101.494 | 10.04 boots/s | 0.00 | 1.00x | `0x1` | `0x000000000000006e` |
| `python-boot` | 2 | 5 | 118.551 | 120.744 | 122.294 | 122.294 | 8.17 boots/s | 0.00 | 0.81x | `0x3` | `0x000000000000006e` |
| `python-boot` | 4 | 5 | 117.322 | 117.761 | 118.363 | 118.363 | 8.36 boots/s | 0.00 | 0.83x | `0xf` | `0x000000000000006e` |
| `python-boot` | 8 | 5 | 117.025 | 122.378 | 125.092 | 125.092 | 8.08 boots/s | 0.00 | 0.81x | `0xff` | `0x000000000000006e` |

### Host Process CPU & Host Driving Steps

| Suite | vCPUs | User+Sys CPU (ms) | CPU % Wall | Host Steps | Host CBs | Max RSS (KiB) |
|---|---:|---:|---:|---:|---:|---:|
| `compute` | 1 | 718.43 | 100.0% | 8 | 0 | 22112 |
| `compute` | 2 | 740.19 | 194.3% | 8 | 0 | 22176 |
| `compute` | 4 | 756.09 | 383.3% | 8 | 0 | 22576 |
| `compute` | 8 | 757.90 | 649.7% | 8 | 0 | 23728 |
| `skew` | 1 | 1592.38 | 100.0% | 8 | 0 | 23744 |
| `skew` | 2 | 1619.89 | 191.2% | 8 | 0 | 23744 |
| `skew` | 4 | 1631.00 | 378.0% | 8 | 0 | 23744 |
| `skew` | 8 | 1649.67 | 746.4% | 8 | 0 | 26208 |
| `pipeline` | 1 | 38.89 | 100.0% | 8 | 0 | 26224 |
| `pipeline` | 2 | 51.25 | 169.1% | 8 | 0 | 26224 |
| `pipeline` | 4 | 70.65 | 297.9% | 8 | 0 | 26224 |
| `pipeline` | 8 | 203.51 | 554.8% | 8 | 0 | 26864 |
| `hostio` | 1 | 31.21 | 99.6% | 16 | 16 | 26880 |
| `hostio` | 2 | 34.86 | 184.9% | 16 | 16 | 26880 |
| `hostio` | 4 | 44.55 | 299.6% | 16 | 16 | 26880 |
| `hostio` | 8 | 63.57 | 407.5% | 16 | 16 | 26880 |
| `net` | 1 | 66.64 | 93.4% | 3060 | 0 | 26880 |
| `net` | 2 | 68.59 | 164.6% | 108 | 0 | 26880 |
| `net` | 4 | 67.75 | 211.9% | 53 | 0 | 26880 |
| `net` | 8 | 82.31 | 294.1% | 51 | 0 | 28160 |
| `idle-step` | 1 | 0.08 | 105.2% | 8 | 0 | 28176 |
| `idle-step` | 2 | 0.19 | 103.4% | 8 | 0 | 28176 |
| `idle-step` | 4 | 0.20 | 108.9% | 8 | 0 | 28176 |
| `idle-step` | 8 | 0.18 | 109.3% | 8 | 0 | 28176 |
| `move` | 2 | 219.00 | 103.3% | 25 | 0 | 51184 |
| `move` | 4 | 241.12 | 111.7% | 25 | 0 | 57696 |
| `move` | 8 | 498.78 | 181.6% | 25 | 0 | 62512 |
| `python-boot` | 1 | 497.70 | 99.9% | 5 | 0 | 179168 |
| `python-boot` | 2 | 609.72 | 99.6% | 5 | 0 | 180272 |
| `python-boot` | 4 | 595.67 | 99.6% | 5 | 0 | 372464 |
| `python-boot` | 8 | 620.48 | 100.3% | 5 | 0 | 571360 |

### Work-Stealing Balance (`skew`)

| vCPUs | Hottest vCPU Work Share | Ideal Balanced Share | Speedup vs 1v | Ideal Work-Stealing Ceiling |
|---:|---:|---:|---:|---:|
| 1 | 100% | 100.0% | 1.00x | 1.00x |
| 2 | 50% | 50.0% | 1.88x | 2.00x |
| 4 | 26% | 25.0% | 3.69x | 4.00x |
| 8 | 13% | 12.5% | 7.21x | 8.00x |

### `PausedMachine` Live Move & Cold-Boot Lifecycle Breakdown

| Suite | vCPUs | Startup (ms) | Capture p50 (ms) | Resume In-Place p50 (ms) | Restore Cold p50 (ms) | Move In-Place p50 / p99 (ms) | Meta (KiB) | Sparse Img (KiB) | Sparse Scratch (KiB) | Total (KiB) | Sparse Ratio |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `idle-step` | 1 | 3.10 | - | - | - | - | - | - | - | - | - |
| `idle-step` | 2 | 7.27 | - | - | - | - | - | - | - | - | - |
| `idle-step` | 4 | 7.34 | - | - | - | - | - | - | - | - | - |
| `idle-step` | 8 | 7.79 | - | - | - | - | - | - | - | - | - |
| `move` | 2 | 6.63 | 5.381 | 0.961 | 5.431 | 6.630 / 7.660 | 11.8 | 1192.2 | 6436.3 | 7640.3 | 4.29x (76.7% saved) |
| `move` | 4 | 6.66 | 5.709 | 1.022 | 5.690 | 6.394 / 8.255 | 15.0 | 1220.2 | 6840.3 | 8075.5 | 4.06x (75.4% saved) |
| `move` | 8 | 6.53 | 6.597 | 1.545 | 5.969 | 7.602 / 8.468 | 21.4 | 1288.3 | 7704.3 | 9014.0 | 3.64x (72.5% saved) |
| `python-boot` | 1 | 98.94 | - | - | - | - | - | - | - | - | - |
| `python-boot` | 2 | 120.74 | 36.945 | 4.758 | 10.878 | 46.679 / 46.679 | 12.2 | 1200.1 | 49356.5 | 50568.9 | 5.18x (80.7% saved) |
| `python-boot` | 4 | 117.76 | 37.807 | 6.194 | 11.350 | 47.101 / 47.101 | 15.9 | 1224.2 | 49548.6 | 50788.7 | 5.16x (80.6% saved) |
| `python-boot` | 8 | 122.38 | 67.714 | 7.328 | 10.775 | 80.640 / 80.640 | 21.9 | 1236.2 | 49856.6 | 51114.7 | 5.13x (80.5% saved) |

### Hyperlight HVF SMP Per-Port Exit, SGI, & Dormant-AP Telemetry

| Suite | vCPUs | VM Exits | VirtqNotify | Halt | SendIpi | ParkVcpu | Kick EINTR | Scalar OUT | Signal SGIs | Coalesced IPIs | Dormant AP Epochs |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `compute` | 2 | 32 | 0 | 8 | 16 | 8 | 0 | 0 | 8 | 8 | 0 |
| `compute` | 4 | 107 | 0 | 8 | 54 | 37 | 4 | 0 | 9 | 45 | 0 |
| `compute` | 8 | 182 | 0 | 8 | 84 | 74 | 8 | 0 | 12 | 72 | 0 |
| `skew` | 2 | 95 | 0 | 8 | 56 | 21 | 5 | 0 | 12 | 44 | 0 |
| `skew` | 4 | 135 | 0 | 8 | 73 | 44 | 5 | 0 | 16 | 57 | 0 |
| `skew` | 8 | 231 | 0 | 8 | 132 | 83 | 4 | 0 | 14 | 118 | 0 |
| `pipeline` | 2 | 644 | 0 | 8 | 420 | 154 | 32 | 0 | 55 | 365 | 0 |
| `pipeline` | 4 | 745 | 0 | 8 | 378 | 228 | 67 | 0 | 106 | 272 | 0 |
| `pipeline` | 8 | 3372 | 0 | 8 | 1629 | 1241 | 252 | 0 | 320 | 1309 | 0 |
| `hostio` | 2 | 1560 | 1442 | 24 | 48 | 41 | 1 | 0 | 6 | 42 | 16 |
| `hostio` | 4 | 1825 | 1423 | 24 | 190 | 181 | 3 | 0 | 8 | 182 | 48 |
| `hostio` | 8 | 2214 | 1342 | 24 | 427 | 421 | 0 | 0 | 10 | 417 | 112 |
| `net` | 2 | 4579 | 3596 | 116 | 348 | 371 | 32 | 0 | 13 | 335 | 38 |
| `net` | 4 | 3670 | 2700 | 61 | 436 | 437 | 9 | 0 | 5 | 431 | 140 |
| `net` | 8 | 3388 | 2315 | 59 | 503 | 503 | 3 | 0 | 0 | 503 | 357 |
| `idle-step` | 2 | 8 | 0 | 8 | 0 | 0 | 0 | 0 | 0 | 0 | 8 |
| `idle-step` | 4 | 8 | 0 | 8 | 0 | 0 | 0 | 0 | 0 | 0 | 24 |
| `idle-step` | 8 | 8 | 0 | 8 | 0 | 0 | 0 | 0 | 0 | 0 | 56 |
| `move` | 2 | 130 | 0 | 25 | 53 | 39 | 5 | 0 | 21 | 32 | 0 |
| `move` | 4 | 262 | 0 | 25 | 131 | 93 | 6 | 0 | 44 | 87 | 0 |
| `move` | 8 | 532 | 0 | 25 | 259 | 210 | 18 | 0 | 55 | 204 | 0 |
| `python-boot` | 2 | 254 | 105 | 10 | 70 | 52 | 8 | 0 | 8 | 62 | 0 |
| `python-boot` | 4 | 289 | 105 | 10 | 78 | 65 | 10 | 0 | 11 | 67 | 0 |
| `python-boot` | 8 | 316 | 105 | 10 | 71 | 86 | 7 | 0 | 8 | 63 | 20 |

### Split-`pipeline` Attribution (`pipeline-exec` vs. `pipeline-pipe` vs. `pipeline`)

| Suite | vCPUs | p50 (ms) | Throughput | Scale vs 1v | User+Sys CPU (ms) | Port VM Exits | SendIpi | ParkVcpu | Signal SGIs | Digest |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---|
| `pipeline-exec` | 1 | 1.842 | 24952.35 execs/s | 1.00x | 15.38 | - | - | - | - | `0xbf7379622a8ac5ed` |
| `pipeline-exec` | 2 | 1.696 | 27778.11 execs/s | 1.11x | 25.77 | 430 | 276 | 102 | 37 | `0xbf7379622a8ac5ed` |
| `pipeline-exec` | 4 | 1.643 | 29135.24 execs/s | 1.17x | 47.08 | 726 | 370 | 241 | 88 | `0xbf7379622a8ac5ed` |
| `pipeline-exec` | 6 | 2.745 | 16983.98 execs/s | 0.68x | 112.94 | 1790 | 881 | 639 | 168 | `0xbf7379622a8ac5ed` |
| `pipeline-exec` | 8 | 3.042 | 12572.03 execs/s | 0.50x | 185.66 | 3141 | 1552 | 1243 | 251 | `0xbf7379622a8ac5ed` |
| `pipeline-pipe` | 1 | 2.515 | 6252.77 pipelines/s | 1.00x | 20.45 | - | - | - | - | `0x80805fbe82324911` |
| `pipeline-pipe` | 2 | 2.034 | 7778.65 pipelines/s | 1.24x | 26.10 | 325 | 195 | 91 | 31 | `0x80805fbe82324911` |
| `pipeline-pipe` | 4 | 1.461 | 10811.61 pipelines/s | 1.73x | 27.45 | 440 | 252 | 122 | 38 | `0x80805fbe82324911` |
| `pipeline-pipe` | 6 | 1.552 | 10241.40 pipelines/s | 1.64x | 33.54 | 672 | 370 | 239 | 38 | `0x80805fbe82324911` |
| `pipeline-pipe` | 8 | 1.550 | 10226.88 pipelines/s | 1.64x | 38.88 | 792 | 407 | 320 | 46 | `0x80805fbe82324911` |
| `pipeline` | 1 | 4.449 | 3451.44 pipelines/s | 1.00x | 37.09 | - | - | - | - | `0x80805fbe82324911` |
| `pipeline` | 2 | 3.827 | 3780.49 pipelines/s | 1.10x | 58.52 | 564 | 337 | 150 | 50 | `0x80805fbe82324911` |
| `pipeline` | 4 | 3.185 | 3688.05 pipelines/s | 1.07x | 99.45 | 587 | 297 | 196 | 60 | `0x80805fbe82324911` |
| `pipeline` | 6 | 3.861 | 4044.81 pipelines/s | 1.17x | 145.55 | 1865 | 923 | 613 | 197 | `0x80805fbe82324911` |
| `pipeline` | 8 | 4.084 | 3898.07 pipelines/s | 1.13x | 179.33 | 3680 | 1795 | 1273 | 368 | `0x80805fbe82324911` |

### Opt-In Diagnostic Suites (`mem`, `futex`, `net-tcp`, `net-tcp-pingpong`, `snapshot-restore`: `153292cc` vs. `acd9b293`)

| Suite | vCPUs | Before p50 (ms) | After p50 (ms) | Speedup | After Throughput | After MiB/s | Host Steps (`Before -> After`) | VirtqNotify (`Before -> After`) | Port VM Exits (`153292cc -> acd9b293`) | Digest |
|---|---:|---:|---:|---:|---:|---:|---|---|---|---|
| `mem` | 1 | 31.916 | 30.304 | **1.05x** | 532642.59 pages/s | 2080.64 | 8 -> 8 | - | - | `0xb63c5240547d06cc` |
| `mem` | 2 | 1.625 | 1.617 | **1.01x** | 9118369.33 pages/s | 35618.63 | 8 -> 8 | - | 52 -> 52 (+0.0%) | `0xb63c5240547d06cc` |
| `mem` | 4 | 1.143 | 1.229 | **0.93x** | 12150406.52 pages/s | 47462.53 | 8 -> 8 | - | 84 -> 86 (+2.4%) | `0xb63c5240547d06cc` |
| `mem` | 8 | 1.186 | 0.958 | **1.24x** | 16706204.21 pages/s | 65258.61 | 8 -> 8 | - | 187 -> 160 (-14.4%) | `0xb63c5240547d06cc` |
| `futex` | 1 | 0.072 | 0.072 | **0.99x** | 6931599.53 ops/s | 0.00 | 8 -> 8 | - | - | `0x15cae58d05e95fde` |
| `futex` | 2 | 0.388 | 0.656 | **0.59x** | 714408.30 ops/s | 0.00 | 8 -> 8 | - | 256 -> 391 (+52.7%) | `0x15cae58d05e95fde` |
| `futex` | 4 | 9.390 | 7.531 | **1.25x** | 67130.07 ops/s | 0.00 | 8 -> 8 | - | 13389 -> 13517 (+1.0%) | `0x15cae58d05e95fde` |
| `futex` | 8 | 8.437 | 6.845 | **1.23x** | 74766.30 ops/s | 0.00 | 8 -> 8 | - | 14783 -> 14226 (-3.8%) | `0x15cae58d05e95fde` |
| `net-tcp` | 1 | 3.922 | 4.219 | **0.93x** | 58100.18 frames/s | 113.48 | 296 -> 263 | - | - | `0x5c7811fa3f1f9a43` |
| `net-tcp` | 2 | 3.337 | 4.339 | **0.77x** | 53060.09 frames/s | 103.63 | 129 -> 168 | 304 -> 331 (+8.9%) | 993 -> 1052 (+5.9%) | `0x5c7811fa3f1f9a43` |
| `net-tcp` | 4 | 3.482 | 3.448 | **1.01x** | 71932.32 frames/s | 140.49 | 105 -> 111 | 543 -> 578 (+6.4%) | 1405 -> 1487 (+5.8%) | `0x5c7811fa3f1f9a43` |
| `net-tcp` | 8 | 4.237 | 5.237 | **0.81x** | 47281.50 frames/s | 92.35 | 102 -> 161 | 960 -> 1078 (+12.3%) | 2108 -> 2374 (+12.6%) | `0x5c7811fa3f1f9a43` |
| `net-tcp-pingpong` | 1 | 16.995 | 17.263 | **0.98x** | 12855.41 frames/s | 25.11 | 2120 -> 2120 | - | - | `0x5c7811fa3f1f9a43` |
| `net-tcp-pingpong` | 2 | 20.393 | 19.325 | **1.06x** | 11085.53 frames/s | 21.65 | 967 -> 973 | 1864 -> 1937 (+3.9%) | 8836 -> 8874 (+0.4%) | `0x5c7811fa3f1f9a43` |
| `net-tcp-pingpong` | 4 | 14.551 | 14.629 | **0.99x** | 15073.66 frames/s | 29.44 | 381 -> 428 | 1703 -> 1825 (+7.2%) | 8979 -> 8970 (-0.1%) | `0x5c7811fa3f1f9a43` |
| `net-tcp-pingpong` | 8 | 13.519 | 12.887 | **1.05x** | 17526.16 frames/s | 34.23 | 187 -> 275 | 1970 -> 2163 (+9.8%) | 8784 -> 9284 (+5.7%) | `0x5c7811fa3f1f9a43` |
| `snapshot-restore` | 1 | 0.361 | 0.350 | **1.03x** | 625.86 restores/s | 0.00 | 8 -> 8 | - | - | `0x600d5afecafe0001` |
