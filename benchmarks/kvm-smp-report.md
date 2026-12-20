# Linux KVM Multi-vCPU Benchmark Report: Baseline vs. Optimized SMP

Measured end-to-end performance comparison across `1, 2, 4, 8` vCPUs on Linux
x86-64 KVM (`enable_apicv=N`), comparing the stopped-machine correctness
baseline against the `df4029f7` (`v0.22.1`, measured at `acd9b293`) multi-vCPU
host/guest stack. For
side-by-side comparison with Linux MSHV, Windows WHP, and macOS HVF, see
[`benchmarks/cross-platform-smp-comparison.md`](cross-platform-smp-comparison.md).

## Testbed and Dependency Tuples

- **Host OS / Kernel:** `linux` / `x86_64` (`7.0.0-1020-azure`)
- **Processor:** `INTEL(R) XEON(R) PLATINUM 8573C` (`4` physical cores / `8` SMT threads, `enable_apicv=N`)
- **Compiler:** `rustc 1.100.1` (`--release --features kvm-smp`)
- **CPython Initrd (Baseline):** `python-conformance.cpio` (`71,412,736` B, SHA-256 `c355a2cf5d2eeb83fa278c288090c9520843d2f28224d9260f7c9eb93b3a5330`)
- **CPython Initrd (Optimized):** `python-conformance.cpio` (`71,410,688` B, SHA-256 `2e399c8770cc263d2bc2f7740d70eac0938bb715dfbaab50bf5c06b5cebdfa31`)

| Component | Baseline Revision | Measured Optimized Revision | Pinned Revision |
|---|---|---|---|
| `devigned/hyperlight-unikraft` | `91f27a00f019ec431f8bbc97c39eb4869753ffeb` | `acd9b2937207728e9e1d2edc87748a4e7b67dd00` | `df4029f7fc1a5b82e71cc50170c0f9ab00b51e48` (`v0.22.1`) |
| `devigned/hyperlight` | `6dac532ab75e7ca8f02220cafa52df80246d9d37` | `81788c964ad1cf6c536443e4ef53c30595775015` | `b278174ddeb97ea83becc3b7becf66a56c80e153` |
| `devigned/unikraft` | `d78e7f834eafe14af819455ed0d649489e8d9d5e` | `eafcc05e231ed816bf3d6ba9ee529d294e5714d7` | `7037d6200ce44635edc9ff0ecd72dde2c418881b` (`0`-byte diff) |
| `devigned/app-elfloader` | `36b0fd40c80e1cdef4a98bc2dd91a70f2f944655` | `3882accb0891d2afbe7a700eb5c12d41712f961c` | `9aa48144ef31366d1b87a0b5c29acc6404466dc0` (`0`-byte diff) |
| `elfloader_hyperlight-x86_64` | `084f73dc…` (`978,504` B) | `8ab82ae8…` (`1,126,360` B) | `76e041cb…` (`1,126,360` B) |
| `smp_showcase_guest-x86_64` | `3dfcaad4…` (`51,344` B) | `3ea1cae4…` (`79,416` B, adds opt-in diagnostic controls) | `3ea1cae4…` (`79,416` B) |

## Architectural Optimizations Evaluated

1. **Shared-`CR3` `x86_64` VMA TLB Quarantine, Sole-Owner `mprotect`, & Retained Upper Page Tables:**
   `unikraft` `eafcc05e` quarantines unmapped sole-owner and exiting anonymous,
   stack, and read-only shared VMAs (`<= 64` VMAs / `32 MiB`) under local
   `invlpg` or `ukplat_smp_flush_local()`, retains emptied user L0/L1/L2 page
   tables across `2 MiB` THP unmaps, and drains deferred remote shootdowns on
   watermark or piggyback `full_flush_seq`. Relative to `153292cc`, `2, 4, 6, 8`-vCPU
   `pipeline-exec` cuts `KVM Exits` by
   **`-24.1% / -17.3% / -11.3% / -10.5%`**
   (`5757 -> 4367`,
   `11230 -> 9289`,
   `16364 -> 14511`,
   `20686 -> 18519`)
   and speeds up p50 latency **`1.14x / 1.18x / 1.05x / 1.10x`**.
   In `--suite all`, `2, 4, 8`-vCPU `pipeline` cuts `KVM Exits`
   `-15.2% / -10.1% / -8.1%`
   vs. `153292cc`, reaching **`12.741 ms`** at `8` vCPUs
   (**`12.80x`** faster than
   baseline `163.107 ms`, `KVM Exits`
   `-59.6%`,
   host CPU `-91.8%`).
2. **Residency-Filtered `PausedMachine` v3 (`/proc/self/pagemap` Skip + Memoized SHA-256):**
   `hyperlight` `81788c96` skips unpopulated scratch pages via `/proc/self/pagemap`
   during `PausedMachine` capture/restore and memoizes sparse blob SHA-256
   digests across repeated moves/restores. Relative to `153292cc`, `2, 4, 8`-vCPU
   `move` speeds up epoch p50 by
   **`1.39x / 1.37x / 1.37x`**
   (`23.931 / 25.556 / 27.187 ms`),
   cutting `Capture` p50 `-23.1% / -20.5% / -20.6%`,
   `Resume In-Place` **`-59.1% / -58.6% / -57.2%`**
   (`3.563–4.662 ms`), and
   `Restore Cold` **`-35.0% / -34.2% / -37.8%`**
   (`9.246–10.314 ms`).
   On `2, 4, 8`-vCPU `python-boot`, `Restore Cold` drops to
   **`24.487 / 26.515 / 24.982 ms`**
   (`-61.4% / -58.3% / -61.8%` vs. `153292cc`,
   **`9.03x–10.00x` faster** than cold boot).
3. **Idle-CPU Wake Placement (`schedcoop_wake_place`), `8 µs` Pre-Park Poll, & `HostSockRing` TCP:**
   Placing woken threads directly onto unparked idle CPUs (`0` IPIs when an AP
   is spinning) and polling `8 µs` pre-park speeds up `2`-vCPU `futex` by
   **`9.97x`** vs. `153292cc`
   (`11.476 -> 1.151 ms`,
   `KVM Exits` **`12901 -> 1612 (-87.5%)`**,
   host CPU `-85.6%`),
   speeds up `2, 4, 8`-vCPU `net-tcp-pingpong` by
   `1.12x / 1.04x / 1.06x`
   (peaking at **`19660.68 frames/s`** at `4`v),
   and improves `2`-vCPU `hostio` by `1.13x`
   (`KVM Exits` `-22.4%`).
4. **`O(1)` `ramfs` FNV-1a Dentry Hash & Single-Walk `ukcpio` Cold Boot (`python-boot`):**
   Replacing linear `ramfs` directory scans with an open-chained FNV-1a hash
   table and extracting CPIO entries in a single path walk (`vfscore_fchmod` +
   descriptor `utimensat`) speeds up `1, 2, 4, 8`-vCPU `python-boot` relative to
   `153292cc` by
   **`1.27x / 1.18x / 1.17x / 1.13x`**
   (`197.108 / 232.224 / 239.406 / 249.889 ms` —
   **`1.79x / 2.14x / 2.07x / 2.00x`**
   faster than the stopped-machine baseline).
5. **Compute, Work Stealing, `2 MiB` THP, & Quiescent Step Overhead:**
   `compute` scales `1.91x / 3.77x / 5.83x`
   (`2568.01 Mops/s` at `8`v), `skew` scales
   `1.91x / 3.72x / 6.33x`
   (`2814.30 Mops/s`), `mem` (`64 MiB` `2 MiB` THP) reaches
   `33091.11 MiB/s` at `4`v, UDP `net` peaks at
   `28617.89 dgrams/s` (`2.85x` at `4`v;
   `29.55x` vs. baseline at `8`v),
   and `idle-step` holds `8` KVM exits (`0.020–0.031 ms` p50).

---

## Optimized Suite Measurements (`acd9b293` + `81788c96` + `eafcc05e` + `3882accb`)

### Latency, Throughput, and Multi-vCPU Scaling

| Suite | vCPUs | Iters | min (ms) | p50 (ms) | p95 (ms) | p99 (ms) | Throughput | MiB/s | Scale vs 1v | CPUs | Digest |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---|---|
| `compute` | 1 | 8 | 97.767 | 97.921 | 98.161 | 98.161 | 440.68 Mops/s | 10.21 | 1.00x | `0x1` | `0xefde3c691f226b7d` |
| `compute` | 2 | 8 | 50.474 | 51.352 | 52.110 | 52.110 | 840.33 Mops/s | 19.47 | 1.91x | `0x3` | `0xefde3c691f226b7d` |
| `compute` | 4 | 8 | 25.555 | 25.749 | 27.247 | 27.247 | 1662.53 Mops/s | 38.52 | 3.77x | `0xf` | `0xefde3c691f226b7d` |
| `compute` | 8 | 8 | 16.161 | 16.843 | 17.048 | 17.048 | 2568.01 Mops/s | 59.51 | 5.83x | `0xff` | `0xefde3c691f226b7d` |
| `skew` | 1 | 8 | 210.371 | 211.209 | 213.294 | 213.294 | 444.73 Mops/s | 11.23 | 1.00x | `0x1` | `0x6af822981da6d9f6` |
| `skew` | 2 | 8 | 110.574 | 110.963 | 111.092 | 111.092 | 848.07 Mops/s | 21.41 | 1.91x | `0x3` | `0x6af822981da6d9f6` |
| `skew` | 4 | 8 | 56.265 | 56.678 | 57.952 | 57.952 | 1655.24 Mops/s | 41.79 | 3.72x | `0xf` | `0x6af822981da6d9f6` |
| `skew` | 8 | 8 | 32.126 | 32.214 | 36.682 | 36.682 | 2814.30 Mops/s | 71.05 | 6.33x | `0xff` | `0x6af822981da6d9f6` |
| `pipeline` | 1 | 8 | 5.680 | 5.716 | 6.049 | 6.049 | 2773.33 pipelines/s | 86.67 | 1.00x | `0x1` | `0x80805fbe82324911` |
| `pipeline` | 2 | 8 | 10.601 | 10.871 | 11.577 | 11.577 | 1459.06 pipelines/s | 45.60 | 0.53x | `0x3` | `0x80805fbe82324911` |
| `pipeline` | 4 | 8 | 10.146 | 10.433 | 11.284 | 11.284 | 1509.75 pipelines/s | 47.18 | 0.54x | `0xf` | `0x80805fbe82324911` |
| `pipeline` | 8 | 8 | 12.018 | 12.741 | 14.417 | 14.417 | 1241.46 pipelines/s | 38.80 | 0.45x | `0xff` | `0x80805fbe82324911` |
| `hostio` | 1 | 8 | 5.306 | 5.323 | 5.464 | 5.464 | 11957.43 ops/s | 186.83 | 1.00x | `0x1` | `0x53e7bd1dbb0a6f49` |
| `hostio` | 2 | 8 | 3.486 | 3.859 | 4.065 | 4.065 | 16747.15 ops/s | 261.67 | 1.40x | `0x3` | `0x53e7bd1dbb0a6f49` |
| `hostio` | 4 | 8 | 2.943 | 3.131 | 4.011 | 4.011 | 18823.86 ops/s | 294.12 | 1.57x | `0xf` | `0x53e7bd1dbb0a6f49` |
| `hostio` | 8 | 8 | 3.140 | 3.419 | 3.711 | 3.711 | 18617.41 ops/s | 290.90 | 1.56x | `0xff` | `0x53e7bd1dbb0a6f49` |
| `net` | 1 | 8 | 4.953 | 6.247 | 6.813 | 6.813 | 10057.59 dgrams/s | 19.64 | 1.00x | `0x1` | `0x6d323ed640f25384` |
| `net` | 2 | 8 | 2.162 | 2.279 | 4.452 | 4.452 | 24190.30 dgrams/s | 47.25 | 2.41x | `0x3` | `0x6d323ed640f25384` |
| `net` | 4 | 8 | 1.614 | 1.929 | 4.468 | 4.468 | 28617.89 dgrams/s | 55.89 | 2.85x | `0xf` | `0x6d323ed640f25384` |
| `net` | 8 | 8 | 2.319 | 2.452 | 2.792 | 2.792 | 25751.95 dgrams/s | 50.30 | 2.56x | `0xff` | `0x6d323ed640f25384` |
| `idle-step` | 1 | 8 | 0.020 | 0.020 | 0.025 | 0.025 | 46032.57 steps/s | 0.00 | 1.00x | `0x1` | `0x600d5afecafe0001` |
| `idle-step` | 2 | 8 | 0.027 | 0.027 | 0.034 | 0.034 | 33970.13 steps/s | 0.00 | 0.74x | `0x1` | `0x600d5afecafe0001` |
| `idle-step` | 4 | 8 | 0.028 | 0.028 | 0.037 | 0.037 | 32528.52 steps/s | 0.00 | 0.71x | `0x1` | `0x600d5afecafe0001` |
| `idle-step` | 8 | 8 | 0.030 | 0.031 | 0.053 | 0.053 | 27171.05 steps/s | 0.00 | 0.59x | `0x1` | `0x600d5afecafe0001` |
| `move` | 2 | 24 | 19.252 | 23.931 | 29.083 | 35.732 | 41.10 moves/s | 82.20 | - | `0x3` | `0xbeddaeca547491e9` |
| `move` | 4 | 24 | 20.911 | 25.556 | 30.894 | 31.356 | 38.44 moves/s | 76.89 | - | `0xf` | `0xbeddaeca547491e9` |
| `move` | 8 | 24 | 22.193 | 27.187 | 32.607 | 33.329 | 36.10 moves/s | 72.19 | - | `0xff` | `0xbeddaeca547491e9` |
| `python-boot` | 1 | 5 | 194.894 | 197.108 | 199.335 | 199.335 | 4.81 boots/s | 0.00 | 1.00x | `0x1` | `0x000000000000006e` |
| `python-boot` | 2 | 5 | 231.350 | 232.224 | 233.577 | 233.577 | 4.15 boots/s | 0.00 | 0.86x | `0x3` | `0x000000000000006e` |
| `python-boot` | 4 | 5 | 237.373 | 239.406 | 270.355 | 270.355 | 3.95 boots/s | 0.00 | 0.82x | `0xf` | `0x000000000000006e` |
| `python-boot` | 8 | 5 | 248.635 | 249.889 | 250.713 | 250.713 | 3.88 boots/s | 0.00 | 0.81x | `0xff` | `0x000000000000006e` |

### Host Process CPU vs. KVM Hardware Exits vs. Host Steps

| Suite | vCPUs | User+Sys CPU (ms) | CPU % Wall | Host Steps | Host CBs | KVM Exits | IO Exits | Halt Exits | IRQ Exits | Sig Exits | TLB Flush | PF Fixed |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `compute` | 1 | 783.50 | 100.0% | 8 | 0 | 793 | 8 | 0 | 785 | 0 | 0 | 0 |
| `compute` | 2 | 798.62 | 194.4% | 8 | 0 | 924 | 48 | 0 | 839 | 0 | 1 | 0 |
| `compute` | 4 | 789.77 | 380.3% | 8 | 0 | 1160 | 155 | 0 | 857 | 0 | 1 | 0 |
| `compute` | 8 | 896.50 | 666.8% | 8 | 0 | 2075 | 296 | 0 | 1221 | 0 | 0 | 0 |
| `skew` | 1 | 1692.23 | 100.0% | 8 | 0 | 1719 | 8 | 0 | 1711 | 0 | 0 | 0 |
| `skew` | 2 | 1695.99 | 191.1% | 8 | 0 | 1998 | 135 | 0 | 1753 | 0 | 0 | 0 |
| `skew` | 4 | 1714.49 | 377.1% | 8 | 0 | 2879 | 283 | 0 | 2109 | 0 | 4 | 0 |
| `skew` | 8 | 1990.14 | 744.3% | 8 | 0 | 7197 | 521 | 0 | 3605 | 0 | 0 | 2 |
| `pipeline` | 1 | 46.36 | 100.4% | 8 | 0 | 823 | 8 | 0 | 45 | 0 | 0 | 2 |
| `pipeline` | 2 | 168.26 | 191.8% | 8 | 0 | 7091 | 2002 | 0 | 1636 | 0 | 1 | 6 |
| `pipeline` | 4 | 310.30 | 366.0% | 8 | 0 | 12965 | 2538 | 0 | 3416 | 0 | 2 | 6 |
| `pipeline` | 8 | 618.49 | 599.9% | 8 | 0 | 25109 | 5824 | 0 | 5378 | 1 | 26 | 7 |
| `hostio` | 1 | 42.99 | 100.4% | 16 | 16 | 1575 | 1560 | 0 | 15 | 0 | 0 | 0 |
| `hostio` | 2 | 57.89 | 189.4% | 16 | 16 | 2158 | 1760 | 0 | 81 | 0 | 0 | 0 |
| `hostio` | 4 | 78.57 | 288.9% | 12 | 16 | 2885 | 2108 | 0 | 78 | 0 | 2 | 0 |
| `hostio` | 8 | 110.49 | 401.8% | 16 | 16 | 4066 | 2615 | 0 | 137 | 0 | 6 | 0 |
| `net` | 1 | 61.14 | 120.1% | 1058 | 0 | 1091 | 1075 | 0 | 16 | 0 | 0 | 0 |
| `net` | 2 | 41.62 | 196.6% | 8 | 0 | 1340 | 1274 | 0 | 17 | 0 | 1 | 0 |
| `net` | 4 | 48.91 | 273.4% | 8 | 0 | 1537 | 1410 | 0 | 22 | 0 | 7 | 0 |
| `net` | 8 | 77.41 | 389.4% | 8 | 0 | 2128 | 1733 | 0 | 51 | 0 | 49 | 0 |
| `idle-step` | 1 | 0.31 | 176.6% | 8 | 0 | 8 | 8 | 0 | 0 | 0 | 0 | 0 |
| `idle-step` | 2 | 0.41 | 175.4% | 8 | 0 | 8 | 8 | 0 | 0 | 0 | 0 | 0 |
| `idle-step` | 4 | 0.48 | 195.2% | 8 | 0 | 8 | 8 | 0 | 0 | 0 | 0 | 0 |
| `idle-step` | 8 | 0.65 | 219.7% | 8 | 0 | 8 | 8 | 0 | 0 | 0 | 0 | 0 |
| `move` | 2 | 582.05 | 84.0% | 25 | 0 | 15390 | 3266 | 0 | 3219 | 1 | 97 | 2515 |
| `move` | 4 | 748.42 | 103.3% | 25 | 0 | 19479 | 2752 | 0 | 4490 | 1 | 192 | 2866 |
| `move` | 8 | 1699.81 | 199.9% | 25 | 0 | 27822 | 3563 | 0 | 7071 | 0 | 428 | 3543 |
| `python-boot` | 1 | 993.89 | 95.6% | 5 | 0 | 26495 | 115 | 0 | 810 | 0 | 11 | 25215 |
| `python-boot` | 2 | 1173.68 | 97.4% | 5 | 0 | 8821 | 262 | 0 | 1089 | 0 | 22 | 5070 |
| `python-boot` | 4 | 1245.33 | 98.3% | 5 | 0 | 10471 | 316 | 0 | 1157 | 0 | 41 | 6070 |
| `python-boot` | 8 | 1274.23 | 98.9% | 5 | 0 | 13615 | 352 | 0 | 1267 | 0 | 86 | 8050 |

### Work-Stealing Balance (`skew`)

| vCPUs | Baseline Hottest vCPU Share | Optimized Hottest vCPU Share | Ideal Share | Baseline vs 1v | Optimized vs 1v |
|---:|---:|---:|---:|---:|---:|
| 1 | 100% | 100% | 100.0% | 1.00x | 1.00x |
| 2 | 89% | 50% | 50.0% | 1.12x | 1.91x |
| 4 | 84% | 26% | 25.0% | 1.19x | 3.72x |
| 8 | 42% | 13% | 12.5% | 2.18x | 6.33x |

### `PausedMachine` Live Move & Cold-Boot Lifecycle Breakdown

| Suite | vCPUs | Startup (ms) | Capture p50 (ms) | Resume In-Place p50 (ms) | Restore Cold p50 (ms) | Move In-Place p50 / p99 (ms) | Meta (KiB) | Sparse Img (KiB) | Sparse Scratch (KiB) | Total (KiB) | Sparse Ratio |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `idle-step` | 1 | 10.06 | - | - | - | - | - | - | - | - | - |
| `idle-step` | 2 | 24.64 | - | - | - | - | - | - | - | - | - |
| `idle-step` | 4 | 30.25 | - | - | - | - | - | - | - | - | - |
| `idle-step` | 8 | 40.78 | - | - | - | - | - | - | - | - | - |
| `move` | 2 | 24.51 | 18.737 | 3.563 | 9.246 | 22.695 / 25.078 | 32.8 | 1244.2 | 6424.3 | 7701.4 | 4.25x (76.5% saved) |
| `move` | 4 | 28.96 | 20.438 | 3.867 | 9.835 | 23.346 / 26.041 | 57.0 | 1300.2 | 6832.3 | 8189.6 | 4.00x (75.0% saved) |
| `move` | 8 | 39.34 | 21.015 | 4.662 | 10.314 | 25.491 / 30.165 | 105.4 | 1408.4 | 7704.3 | 9218.1 | 3.55x (71.9% saved) |
| `python-boot` | 1 | 197.11 | - | - | - | - | - | - | - | - | - |
| `python-boot` | 2 | 232.22 | 76.773 | 18.023 | 24.487 | 108.102 / 108.102 | 32.9 | 1256.2 | 56508.5 | 57797.6 | 4.54x (78.0% saved) |
| `python-boot` | 4 | 239.41 | 77.861 | 19.345 | 26.515 | 99.636 / 99.636 | 57.2 | 1312.2 | 56680.6 | 58050.0 | 4.52x (77.9% saved) |
| `python-boot` | 8 | 249.89 | 79.990 | 19.856 | 24.982 | 99.674 / 99.674 | 105.5 | 1360.3 | 56968.6 | 58434.3 | 4.49x (77.7% saved) |

### Hyperlight SMP Per-Port Exit, MSI, & Dormant-AP Telemetry

| Suite | vCPUs | VM Exits | VirtqNotify | Halt | SendIpi | ParkVcpu | Kick EINTR | Scalar OUT | Signal MSIs | Coalesced IPIs | Dormant AP Epochs |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `compute` | 2 | 48 | 0 | 8 | 24 | 16 | 0 | 24 | 24 | 0 | 0 |
| `compute` | 4 | 155 | 0 | 8 | 78 | 69 | 0 | 77 | 101 | 1 | 0 |
| `compute` | 8 | 296 | 0 | 8 | 154 | 134 | 0 | 142 | 369 | 0 | 0 |
| `skew` | 2 | 135 | 0 | 8 | 95 | 32 | 0 | 40 | 89 | 6 | 0 |
| `skew` | 4 | 283 | 0 | 8 | 196 | 79 | 0 | 87 | 430 | 0 | 0 |
| `skew` | 8 | 521 | 0 | 8 | 365 | 148 | 0 | 156 | 1666 | 0 | 0 |
| `pipeline` | 2 | 2002 | 0 | 8 | 1760 | 234 | 0 | 242 | 1759 | 1 | 0 |
| `pipeline` | 4 | 2538 | 0 | 8 | 2082 | 448 | 0 | 456 | 3701 | 5 | 0 |
| `pipeline` | 8 | 5825 | 0 | 8 | 3790 | 2026 | 1 | 2034 | 7492 | 176 | 0 |
| `hostio` | 2 | 1760 | 1435 | 24 | 154 | 147 | 0 | 171 | 154 | 0 | 14 |
| `hostio` | 4 | 2108 | 1396 | 20 | 349 | 343 | 0 | 363 | 353 | 2 | 34 |
| `hostio` | 8 | 2615 | 1327 | 24 | 627 | 637 | 0 | 661 | 670 | 1 | 108 |
| `net` | 2 | 1274 | 1226 | 9 | 22 | 17 | 0 | 26 | 22 | 0 | 1 |
| `net` | 4 | 1410 | 1319 | 9 | 44 | 38 | 0 | 47 | 45 | 0 | 0 |
| `net` | 8 | 1733 | 1418 | 8 | 153 | 154 | 0 | 162 | 174 | 0 | 0 |
| `idle-step` | 2 | 8 | 0 | 8 | 0 | 0 | 0 | 8 | 0 | 0 | 8 |
| `idle-step` | 4 | 8 | 0 | 8 | 0 | 0 | 0 | 8 | 0 | 0 | 24 |
| `idle-step` | 8 | 8 | 0 | 8 | 0 | 0 | 0 | 8 | 0 | 0 | 56 |
| `move` | 2 | 3267 | 0 | 25 | 3181 | 60 | 1 | 85 | 3181 | 0 | 0 |
| `move` | 4 | 2753 | 0 | 25 | 2491 | 236 | 1 | 261 | 4520 | 5 | 0 |
| `move` | 8 | 3563 | 0 | 25 | 3098 | 440 | 0 | 465 | 6048 | 2 | 0 |
| `python-boot` | 2 | 262 | 105 | 10 | 84 | 58 | 0 | 68 | 84 | 0 | 0 |
| `python-boot` | 4 | 316 | 105 | 10 | 95 | 91 | 0 | 101 | 95 | 0 | 0 |
| `python-boot` | 8 | 352 | 105 | 10 | 92 | 110 | 0 | 120 | 92 | 0 | 20 |

### Split-`pipeline` Attribution (`pipeline-exec` vs. `pipeline-pipe` vs. `pipeline`)

| Suite | vCPUs | p50 (ms) | Throughput | Scale vs 1v | User+Sys CPU (ms) | Port VM Exits | SendIpi | ParkVcpu | Signal MSIs | KVM Exits | Digest |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---|
| `pipeline-exec` | 1 | 2.183 | 21823.74 execs/s | 1.00x | 17.79 | - | - | - | - | 794 | `0xbf7379622a8ac5ed` |
| `pipeline-exec` | 2 | 6.536 | 7344.42 execs/s | 0.34x | 103.75 | 1026 | 906 | 111 | 905 | 4367 | `0xbf7379622a8ac5ed` |
| `pipeline-exec` | 4 | 7.267 | 6637.67 execs/s | 0.30x | 218.07 | 1898 | 1468 | 422 | 2435 | 9289 | `0xbf7379622a8ac5ed` |
| `pipeline-exec` | 6 | 8.195 | 5845.79 execs/s | 0.27x | 353.24 | 3154 | 2143 | 1003 | 4107 | 14511 | `0xbf7379622a8ac5ed` |
| `pipeline-exec` | 8 | 8.928 | 5270.74 execs/s | 0.24x | 468.48 | 4541 | 2722 | 1811 | 5254 | 18519 | `0xbf7379622a8ac5ed` |
| `pipeline-pipe` | 1 | 2.860 | 5355.22 pipelines/s | 1.00x | 24.09 | - | - | - | - | 32 | `0x80805fbe82324911` |
| `pipeline-pipe` | 2 | 2.434 | 6591.63 pipelines/s | 1.23x | 35.10 | 334 | 196 | 130 | 196 | 661 | `0x80805fbe82324911` |
| `pipeline-pipe` | 4 | 1.841 | 8659.05 pipelines/s | 1.62x | 41.33 | 451 | 261 | 182 | 239 | 926 | `0x80805fbe82324911` |
| `pipeline-pipe` | 6 | 1.760 | 8804.65 pipelines/s | 1.64x | 52.95 | 574 | 332 | 234 | 310 | 1161 | `0x80805fbe82324911` |
| `pipeline-pipe` | 8 | 1.828 | 8736.26 pipelines/s | 1.63x | 63.27 | 683 | 371 | 304 | 365 | 1377 | `0x80805fbe82324911` |
| `pipeline` | 1 | 5.581 | 2852.55 pipelines/s | 1.00x | 45.06 | - | - | - | - | 821 | `0x80805fbe82324911` |
| `pipeline` | 2 | 10.893 | 1470.15 pipelines/s | 0.52x | 166.79 | 2030 | 1778 | 244 | 1777 | 7132 | `0x80805fbe82324911` |
| `pipeline` | 4 | 10.619 | 1502.28 pipelines/s | 0.53x | 311.23 | 2482 | 2042 | 432 | 3667 | 12772 | `0x80805fbe82324911` |
| `pipeline` | 6 | 11.700 | 1356.90 pipelines/s | 0.48x | 474.63 | 4188 | 2989 | 1191 | 5887 | 19830 | `0x80805fbe82324911` |
| `pipeline` | 8 | 12.946 | 1223.56 pipelines/s | 0.43x | 631.72 | 5993 | 3854 | 2131 | 7759 | 25919 | `0x80805fbe82324911` |

### Opt-In Diagnostic Suites (`mem`, `futex`, `net-tcp`, `net-tcp-pingpong`, `snapshot-restore`: `153292cc` vs. `acd9b293`)

| Suite | vCPUs | Before p50 (ms) | After p50 (ms) | Speedup | After Throughput | After MiB/s | Host Steps (`Before -> After`) | VirtqNotify (`Before -> After`) | KVM Exits (`153292cc -> acd9b293`) | Digest |
|---|---:|---:|---:|---:|---:|---:|---|---|---|---|
| `mem` | 1 | 31.061 | 31.227 | **0.99x** | 524688.53 pages/s | 2049.56 | 8 -> 8 | - | 263 -> 260 (-1.1%) | `0xb63c5240547d06cc` |
| `mem` | 2 | 1.785 | 2.073 | **0.86x** | 7203485.89 pages/s | 28138.62 | 8 -> 8 | - | 141 -> 167 (+18.4%) | `0xb63c5240547d06cc` |
| `mem` | 4 | 1.359 | 1.828 | **0.74x** | 8471323.90 pages/s | 33091.11 | 8 -> 8 | - | 516 -> 446 (-13.6%) | `0xb63c5240547d06cc` |
| `mem` | 8 | 1.777 | 1.740 | **1.02x** | 7448904.29 pages/s | 29097.28 | 8 -> 8 | - | 1293 -> 1358 (+5.0%) | `0xb63c5240547d06cc` |
| `futex` | 1 | 0.107 | 0.108 | **1.00x** | 4358272.10 ops/s | 0.00 | 8 -> 8 | - | 9 -> 9 (+0.0%) | `0x15cae58d05e95fde` |
| `futex` | 2 | 11.476 | 1.151 | **9.97x** | 217606.62 ops/s | 0.00 | 8 -> 8 | - | 12901 -> 1612 (-87.5%) | `0x15cae58d05e95fde` |
| `futex` | 4 | 22.544 | 23.897 | **0.94x** | 21433.21 ops/s | 0.00 | 8 -> 8 | - | 22493 -> 22815 (+1.4%) | `0x15cae58d05e95fde` |
| `futex` | 8 | 27.384 | 28.170 | **0.97x** | 17949.92 ops/s | 0.00 | 8 -> 8 | - | 28802 -> 28004 (-2.8%) | `0x15cae58d05e95fde` |
| `net-tcp` | 1 | 1.964 | 2.135 | **0.92x** | 118672.74 frames/s | 231.78 | 170 -> 176 | - | 338 -> 340 (+0.6%) | `0x5c7811fa3f1f9a43` |
| `net-tcp` | 2 | 3.205 | 3.240 | **0.99x** | 80588.39 frames/s | 157.40 | 23 -> 27 | 517 -> 509 (-1.5%) | 1302 -> 1240 (-4.8%) | `0x5c7811fa3f1f9a43` |
| `net-tcp` | 4 | 3.518 | 3.791 | **0.93x** | 65785.02 frames/s | 128.49 | 22 -> 23 | 943 -> 975 (+3.4%) | 1835 -> 1900 (+3.5%) | `0x5c7811fa3f1f9a43` |
| `net-tcp` | 8 | 4.796 | 4.782 | **1.00x** | 49965.47 frames/s | 97.59 | 14 -> 13 | 2078 -> 1752 (-15.7%) | 3370 -> 3211 (-4.7%) | `0x5c7811fa3f1f9a43` |
| `net-tcp-pingpong` | 1 | 13.603 | 16.297 | **0.83x** | 16518.27 frames/s | 32.26 | 2095 -> 2096 | - | 4182 -> 4180 (-0.0%) | `0x5c7811fa3f1f9a43` |
| `net-tcp-pingpong` | 2 | 18.902 | 16.841 | **1.12x** | 15294.33 frames/s | 29.87 | 230 -> 235 | 868 -> 816 (-6.0%) | 12660 -> 11867 (-6.3%) | `0x5c7811fa3f1f9a43` |
| `net-tcp-pingpong` | 4 | 13.239 | 12.786 | **1.04x** | 19660.68 frames/s | 38.40 | 79 -> 60 | 1538 -> 1423 (-7.5%) | 11609 -> 11394 (-1.9%) | `0x5c7811fa3f1f9a43` |
| `net-tcp-pingpong` | 8 | 16.830 | 15.922 | **1.06x** | 15908.38 frames/s | 31.07 | 165 -> 135 | 2576 -> 2507 (-2.7%) | 14326 -> 14073 (-1.8%) | `0x5c7811fa3f1f9a43` |
| `snapshot-restore` | 1 | 1.350 | 1.388 | **0.97x** | 133.69 restores/s | 0.00 | 8 -> 8 | - | 436 -> 436 (+0.0%) | `0x600d5afecafe0001` |

---

## Baseline vs. Optimized Delta Tables

### Throughput Speedup, Latency Reduction, Exit Reduction, & CPU Savings

| Suite | vCPUs | Before p50 (ms) | After p50 (ms) | Speedup | Before Throughput | After Throughput | KVM Exits Delta | Host CPU Delta |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| `compute` | 1 | 101.223 | 97.921 | **1.03x** | 425.88 Mops/s | 440.68 Mops/s | 883 -> 793 (-10.2%) | 810.93 -> 783.50 ms (-3.4%) |
| `compute` | 2 | 52.948 | 51.352 | **1.03x** | 815.22 Mops/s | 840.33 Mops/s | 955 -> 924 (-3.2%) | 820.15 -> 798.62 ms (-2.6%) |
| `compute` | 4 | 27.656 | 25.749 | **1.07x** | 1557.21 Mops/s | 1662.53 Mops/s | 1322 -> 1160 (-12.3%) | 833.29 -> 789.77 ms (-5.2%) |
| `compute` | 8 | 19.898 | 16.843 | **1.18x** | 2160.22 Mops/s | 2568.01 Mops/s | 2512 -> 2075 (-17.4%) | 1003.42 -> 896.50 ms (-10.7%) |
| `skew` | 1 | 217.173 | 211.209 | **1.03x** | 433.02 Mops/s | 444.73 Mops/s | 1863 -> 1719 (-7.7%) | 1738.05 -> 1692.23 ms (-2.6%) |
| `skew` | 2 | 194.042 | 110.963 | **1.75x** | 483.95 Mops/s | 848.07 Mops/s | 3496 -> 1998 (-42.8%) | 3105.43 -> 1695.99 ms (-45.4%) |
| `skew` | 4 | 182.514 | 56.678 | **3.22x** | 515.14 Mops/s | 1655.24 Mops/s | 4214 -> 2879 (-31.7%) | 3121.00 -> 1714.49 ms (-45.1%) |
| `skew` | 8 | 99.046 | 32.214 | **3.07x** | 942.75 Mops/s | 2814.30 Mops/s | 7425 -> 7197 (-3.1%) | 2684.45 -> 1990.14 ms (-25.9%) |
| `pipeline` | 1 | 11.221 | 5.716 | **1.96x** | 1419.88 pipelines/s | 2773.33 pipelines/s | 878 -> 823 (-6.3%) | 90.31 -> 46.36 ms (-48.7%) |
| `pipeline` | 2 | 65.457 | 10.871 | **6.02x** | 238.56 pipelines/s | 1459.06 pipelines/s | 15913 -> 7091 (-55.4%) | 938.47 -> 168.26 ms (-82.1%) |
| `pipeline` | 4 | 103.220 | 10.433 | **9.89x** | 155.16 pipelines/s | 1509.75 pipelines/s | 26851 -> 12965 (-51.7%) | 2853.24 -> 310.30 ms (-89.1%) |
| `pipeline` | 8 | 163.107 | 12.741 | **12.80x** | 97.21 pipelines/s | 1241.46 pipelines/s | 62144 -> 25109 (-59.6%) | 7549.01 -> 618.49 ms (-91.8%) |
| `hostio` | 1 | 12.097 | 5.323 | **2.27x** | 5266.24 ops/s | 11957.43 ops/s | 1593 -> 1575 (-1.1%) | 87.15 -> 42.99 ms (-50.7%) |
| `hostio` | 2 | 60.023 | 3.859 | **15.55x** | 1069.02 ops/s | 16747.15 ops/s | 13741 -> 2158 (-84.3%) | 683.95 -> 57.89 ms (-91.5%) |
| `hostio` | 4 | 65.890 | 3.131 | **21.05x** | 962.19 ops/s | 18823.86 ops/s | 23135 -> 2885 (-87.5%) | 1104.33 -> 78.57 ms (-92.9%) |
| `hostio` | 8 | 102.648 | 3.419 | **30.02x** | 625.98 ops/s | 18617.41 ops/s | 38295 -> 4066 (-89.4%) | 2673.90 -> 110.49 ms (-95.9%) |
| `net` | 1 | 6.971 | 6.247 | **1.12x** | 8914.22 dgrams/s | 10057.59 dgrams/s | 2096 -> 1091 (-47.9%) | 62.49 -> 61.14 ms (-2.2%) |
| `net` | 2 | 53.109 | 2.279 | **23.30x** | 1113.38 dgrams/s | 24190.30 dgrams/s | 10496 -> 1340 (-87.2%) | 688.07 -> 41.62 ms (-94.0%) |
| `net` | 4 | 53.806 | 1.929 | **27.89x** | 1192.09 dgrams/s | 28617.89 dgrams/s | 14722 -> 1537 (-89.6%) | 928.95 -> 48.91 ms (-94.7%) |
| `net` | 8 | 72.460 | 2.452 | **29.55x** | 862.08 dgrams/s | 25751.95 dgrams/s | 16806 -> 2128 (-87.3%) | 1832.39 -> 77.41 ms (-95.8%) |
| `idle-step` | 1 | 0.030 | 0.020 | **1.55x** | 30626.70 steps/s | 46032.57 steps/s | 16 -> 8 (-50.0%) | 0.41 -> 0.31 ms (-25.7%) |
| `idle-step` | 2 | 0.298 | 0.027 | **11.01x** | 3045.86 steps/s | 33970.13 steps/s | 56 -> 8 (-85.7%) | 4.05 -> 0.41 ms (-89.8%) |
| `idle-step` | 4 | 0.521 | 0.028 | **18.49x** | 1829.56 steps/s | 32528.52 steps/s | 137 -> 8 (-94.2%) | 9.76 -> 0.48 ms (-95.1%) |
| `idle-step` | 8 | 1.211 | 0.031 | **39.10x** | 805.16 steps/s | 27171.05 steps/s | 310 -> 8 (-97.4%) | 31.39 -> 0.65 ms (-97.9%) |
| `move` | 2 | 39.412 | 23.931 | **1.65x** | 25.92 moves/s | 41.10 moves/s | 28343 -> 15390 (-45.7%) | 1029.32 -> 582.05 ms (-43.5%) |
| `move` | 4 | 41.617 | 25.556 | **1.63x** | 24.59 moves/s | 38.44 moves/s | 31447 -> 19479 (-38.1%) | 1404.22 -> 748.42 ms (-46.7%) |
| `move` | 8 | 44.543 | 27.187 | **1.64x** | 23.96 moves/s | 36.10 moves/s | 38317 -> 27822 (-27.4%) | 2854.78 -> 1699.81 ms (-40.5%) |
| `python-boot` | 1 | 353.388 | 197.108 | **1.79x** | 2.62 boots/s | 4.81 boots/s | 88870 -> 26495 (-70.2%) | 1855.69 -> 993.89 ms (-46.4%) |
| `python-boot` | 2 | 497.810 | 232.224 | **2.14x** | 1.95 boots/s | 4.15 boots/s | 91518 -> 8821 (-90.4%) | 2538.09 -> 1173.68 ms (-53.8%) |
| `python-boot` | 4 | 494.668 | 239.406 | **2.07x** | 1.95 boots/s | 3.95 boots/s | 91997 -> 10471 (-88.6%) | 2550.48 -> 1245.33 ms (-51.2%) |
| `python-boot` | 8 | 498.811 | 249.889 | **2.00x** | 1.94 boots/s | 3.88 boots/s | 92722 -> 13615 (-85.3%) | 2599.20 -> 1274.23 ms (-51.0%) |

### `PausedMachine` & Cold-Boot Lifecycle Deltas

| Suite | vCPUs | Startup Delta | Capture p50 Delta | Resume In-Place Delta | Restore Cold Delta | Move In-Place Delta | Sparse Payload Delta |
|---|---:|---:|---:|---:|---:|---:|---:|
| `idle-step` | 1 | 17.85 -> 10.06 ms (-43.6%) | - | - | - | - | - |
| `idle-step` | 2 | 30.98 -> 24.64 ms (-20.5%) | - | - | - | - | - |
| `idle-step` | 4 | 32.20 -> 30.25 ms (-6.1%) | - | - | - | - | - |
| `idle-step` | 8 | 34.87 -> 40.78 ms (+17.0%) | - | - | - | - | - |
| `move` | 2 | 30.00 -> 24.51 ms (-18.3%) | 29.56 -> 18.74 ms (-36.6%) | 10.03 -> 3.56 ms (-64.5%) | 16.18 -> 9.25 ms (-42.9%) | 29.26 -> 22.70 ms (-22.4%) | 7638347 -> 7886208 (+3.2%) |
| `move` | 4 | 31.79 -> 28.96 ms (-8.9%) | 30.78 -> 20.44 ms (-33.6%) | 10.89 -> 3.87 ms (-64.5%) | 17.22 -> 9.83 ms (-42.9%) | 30.62 -> 23.35 ms (-23.8%) | 8064563 -> 8386157 (+4.0%) |
| `move` | 8 | 35.71 -> 39.34 ms (+10.2%) | 31.88 -> 21.02 ms (-34.1%) | 11.83 -> 4.66 ms (-60.6%) | 18.28 -> 10.31 ms (-43.6%) | 30.54 -> 25.49 ms (-16.5%) | 8904664 -> 9439303 (+6.0%) |
| `python-boot` | 1 | 353.39 -> 197.11 ms (-44.2%) | - | - | - | - | - |
| `python-boot` | 2 | 497.81 -> 232.22 ms (-53.4%) | 193.78 -> 76.77 ms (-60.4%) | 116.21 -> 18.02 ms (-84.5%) | 214.69 -> 24.49 ms (-88.6%) | 245.65 -> 108.10 ms (-56.0%) | 50326989 -> 59184709 (+17.6%) |
| `python-boot` | 4 | 494.67 -> 239.41 ms (-51.6%) | 194.23 -> 77.86 ms (-59.9%) | 116.75 -> 19.34 ms (-83.4%) | 216.89 -> 26.51 ms (-87.8%) | 246.65 -> 99.64 ms (-59.6%) | 50589462 -> 59443190 (+17.5%) |
| `python-boot` | 8 | 498.81 -> 249.89 ms (-49.9%) | 195.41 -> 79.99 ms (-59.1%) | 117.50 -> 19.86 ms (-83.1%) | 215.37 -> 24.98 ms (-88.4%) | 250.35 -> 99.67 ms (-60.2%) | 51036163 -> 59836725 (+17.2%) |
