# Linux MSHV Multi-vCPU Benchmark Report

Measured end-to-end multi-vCPU performance and `PausedMachine` v3 live moves
across `1, 2, 4, 8` vCPUs on Linux `x86_64` Microsoft Hypervisor (`MSHV`,
`/dev/mshv`), paired with
[`benchmarks/kvm-smp-report.md`](kvm-smp-report.md),
[`benchmarks/windows-whp-smp-report.md`](windows-whp-smp-report.md),
[`benchmarks/macos-hvf-smp-report.md`](macos-hvf-smp-report.md), and
[`benchmarks/cross-platform-smp-comparison.md`](cross-platform-smp-comparison.md).

## Testbed and Dependency Tuples

- **Host OS / Kernel:** `linux (mshv)` / `x86_64` (`6.18.58.mshv2-3.azl3`, Microsoft Azure Linux 3.0)
- **Processor:** `INTEL(R) XEON(R) PLATINUM 8573C` (`4` physical cores / `8` hardware threads)
- **Compiler:** `rustc 1.100.1` (`--release --features mshv-smp`)
- **CPython Initrd (`linux/amd64`):** `python-conformance.cpio` (`71,410,688` B / `68.1 MiB`, SHA-256 `2e399c8770cc263d2bc2f7740d70eac0938bb715dfbaab50bf5c06b5cebdfa31`)

| Component | Pinned Revision / Artifact | Measured Run Revision / Artifact |
|---|---|---|
| `devigned/hyperlight-unikraft` | `df4029f7fc1a5b82e71cc50170c0f9ab00b51e48` (`v0.22.1`) | `acd9b2937207728e9e1d2edc87748a4e7b67dd00` |
| `devigned/hyperlight` | `b278174ddeb97ea83becc3b7becf66a56c80e153` | `81788c964ad1cf6c536443e4ef53c30595775015` |
| `devigned/unikraft` | `7037d6200ce44635edc9ff0ecd72dde2c418881b` (`0`-byte diff) | `eafcc05e231ed816bf3d6ba9ee529d294e5714d7` |
| `devigned/app-elfloader` | `9aa48144ef31366d1b87a0b5c29acc6404466dc0` (`0`-byte diff) | `3882accb0891d2afbe7a700eb5c12d41712f961c` |
| `elfloader_hyperlight-x86_64` | `76e041cb…` (`1,126,360` B) | `8ab82ae8…` (`1,126,360` B) |
| `smp_showcase_guest-x86_64` | `3ea1cae4…` (`79,416` B, static-PIE `#![no_std]`) | `3ea1cae4…` (`79,416` B, static-PIE `#![no_std]`) |

## Architectural Properties on Linux MSHV

1. **Residency-Filtered `PausedMachine` v3 (`/proc/self/pagemap` Skip + Memoized SHA-256):**
   Skipping unpopulated scratch pages via `/proc/self/pagemap` and memoizing
   sparse blob SHA-256 digests (`81788c96`) speeds up `2, 4, 8`-vCPU `move`
   epoch p50 relative to `153292cc` by
   **`1.84x / 1.75x / 1.58x`**
   (`15.229 / 18.202 / 24.951 ms`),
   pushing `Move In-Place` p50 **under `25 ms` across all vCPU counts
   (`15.151 / 17.993 / 24.399 ms`)**,
   cutting `Capture` `-41.5% / -38.3% / -33.6%`,
   `Resume In-Place` **`-57.1% / -52.5% / -45.9%`**,
   and `Restore Cold` **`-48.1% / -46.3% / -41.1%`**
   (`7.096–11.166 ms`).
   On `2, 4, 8`-vCPU `python-boot`, `Restore Cold` drops to
   **`23.230 / 24.667 / 27.323 ms`**
   (`-65.7% / -62.6% / -60.4%` vs. `153292cc`,
   **`8.65x–9.85x` faster** than cold boot).
2. **Shared-`CR3` VMA TLB Quarantine & `CONFIG_MSHV_ROOT` Paravirtual Policy:**
   On `CONFIG_MSHV_ROOT` root-scheduler kernels, `hyperlight` `81788c96` keeps
   `tb_flush_hypercalls = 0` (`CPUID.0x4000_0004:EAX` bit `2 == 0`) so parked
   `ApPool` VPs never block `MSHV_RUN_VP`, while `unikraft` `eafcc05e` combines
   TLFS `CPUID.0x4000_0004:EBX` `HvCallNotifyLongSpinWait` retries with `x86_64`
   VMA TLB quarantine and sole-owner local `mprotect`. Relative to `153292cc`,
   `2, 4, 8`-vCPU `pipeline` in `--suite all` speeds up
   **`1.15x / 1.12x / 1.10x`**
   (`14.065 / 16.820 / 23.470 ms`,
   cutting per-port `VM Exits` `-12.0% / -11.8% / -7.4%`
   and host CPU `-10.9% / -11.0% / -11.1%`),
   while `2, 4, 6, 8`-vCPU `pipeline-exec` cuts per-port `VM Exits`
   **`-28.4% / -13.8% / -15.6% / -8.6%`**.
3. **Idle-CPU Wake Placement (`schedcoop_wake_place`), `8 µs` Pre-Park Poll, & `HostSockRing` TCP:**
   Direct idle-AP wake placement speeds up `2`-vCPU `futex` by
   **`22.41x`** vs. `153292cc`
   (`33.553 -> 1.497 ms`,
   per-port `VM Exits` **`7223 -> 1048 (-85.5%)`**,
   host CPU `-82.6%`)
   and speeds up `2`-vCPU `net-tcp-pingpong` by
   **`1.17x`**
   (`10726.34 frames/s`, `VirtqNotify`
   `-15.8%`,
   `VM Exits` `-19.3%`).
4. **`O(1)` `ramfs` Dentry Hash, Single-Walk `ukcpio`, `2 MiB` THP, & Multi-vCPU Scaling:**
   `1, 2, 4, 8`-vCPU `python-boot` cold boot speeds up by
   **`1.28x / 1.21x / 1.19x / 1.18x`**
   vs. `153292cc` (`189.560 / 228.767 / 231.534 / 236.401 ms`,
   host CPU `-15.7%` to `-22.6%`),
   `64 MiB` `mem` reaches **`31391.35 MiB/s`** at `4`v
   (`2`v `1.10x` faster),
   `compute` scales `1.92x / 3.73x / 5.67x`
   (`2469.47 Mops/s`), `skew` scales
   `1.90x / 3.72x / 6.42x`
   (`2796.20 Mops/s`), `hostio` scales monotonically to
   `10144.65 ops/s` (`1.47x`),
   UDP `net` reaches `19569.03 dgrams/s` (`2.62x` at `4`v),
   and `idle-step` holds `8` VM exits (`0.040–0.046 ms` p50).

---

## Measured Suite Results (`acd9b293` + `81788c96` + `eafcc05e` + `3882accb`)

### Latency, Throughput, and Multi-vCPU Scaling

| Suite | vCPUs | Iters | min (ms) | p50 (ms) | p95 (ms) | p99 (ms) | Throughput | MiB/s | Scale vs 1v | CPUs | Digest |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---|---|
| `compute` | 1 | 8 | 98.374 | 98.878 | 99.871 | 99.871 | 435.40 Mops/s | 10.09 | 1.00x | `0x1` | `0xefde3c691f226b7d` |
| `compute` | 2 | 8 | 51.091 | 51.350 | 52.539 | 52.539 | 835.94 Mops/s | 19.37 | 1.92x | `0x3` | `0xefde3c691f226b7d` |
| `compute` | 4 | 8 | 26.305 | 26.564 | 27.034 | 27.034 | 1623.60 Mops/s | 37.62 | 3.73x | `0xf` | `0xefde3c691f226b7d` |
| `compute` | 8 | 8 | 17.084 | 17.516 | 17.583 | 17.583 | 2469.47 Mops/s | 57.22 | 5.67x | `0xff` | `0xefde3c691f226b7d` |
| `skew` | 1 | 8 | 214.783 | 215.968 | 218.726 | 218.726 | 435.22 Mops/s | 10.99 | 1.00x | `0x1` | `0x6af822981da6d9f6` |
| `skew` | 2 | 8 | 112.905 | 113.506 | 113.849 | 113.849 | 828.99 Mops/s | 20.93 | 1.90x | `0x3` | `0x6af822981da6d9f6` |
| `skew` | 4 | 8 | 57.840 | 57.913 | 58.571 | 58.571 | 1619.61 Mops/s | 40.89 | 3.72x | `0xf` | `0x6af822981da6d9f6` |
| `skew` | 8 | 8 | 33.396 | 33.591 | 34.027 | 34.027 | 2796.20 Mops/s | 70.60 | 6.42x | `0xff` | `0x6af822981da6d9f6` |
| `pipeline` | 1 | 8 | 5.613 | 5.707 | 5.872 | 5.872 | 2784.48 pipelines/s | 87.02 | 1.00x | `0x1` | `0x80805fbe82324911` |
| `pipeline` | 2 | 8 | 13.894 | 14.065 | 14.899 | 14.899 | 1114.64 pipelines/s | 34.83 | 0.40x | `0x3` | `0x80805fbe82324911` |
| `pipeline` | 4 | 8 | 16.319 | 16.820 | 17.719 | 17.719 | 948.37 pipelines/s | 29.64 | 0.34x | `0xf` | `0x80805fbe82324911` |
| `pipeline` | 8 | 8 | 22.973 | 23.470 | 24.303 | 24.303 | 680.37 pipelines/s | 21.26 | 0.24x | `0xff` | `0x80805fbe82324911` |
| `hostio` | 1 | 8 | 9.085 | 9.307 | 9.393 | 9.393 | 6885.99 ops/s | 107.59 | 1.00x | `0x1` | `0x53e7bd1dbb0a6f49` |
| `hostio` | 2 | 8 | 5.896 | 7.819 | 8.260 | 8.260 | 8581.25 ops/s | 134.08 | 1.25x | `0x3` | `0x53e7bd1dbb0a6f49` |
| `hostio` | 4 | 8 | 5.663 | 6.467 | 6.759 | 6.759 | 9932.65 ops/s | 155.20 | 1.44x | `0xf` | `0x53e7bd1dbb0a6f49` |
| `hostio` | 8 | 8 | 5.880 | 6.293 | 6.647 | 6.647 | 10144.65 ops/s | 158.51 | 1.47x | `0xff` | `0x53e7bd1dbb0a6f49` |
| `net` | 1 | 8 | 8.092 | 8.214 | 8.956 | 8.956 | 7481.93 dgrams/s | 14.61 | 1.00x | `0x1` | `0x6d323ed640f25384` |
| `net` | 2 | 8 | 3.554 | 3.744 | 4.477 | 4.477 | 16657.95 dgrams/s | 32.54 | 2.23x | `0x3` | `0x6d323ed640f25384` |
| `net` | 4 | 8 | 2.432 | 2.966 | 4.432 | 4.432 | 19569.03 dgrams/s | 38.22 | 2.62x | `0xf` | `0x6d323ed640f25384` |
| `net` | 8 | 8 | 3.267 | 3.766 | 24.768 | 24.768 | 9383.36 dgrams/s | 18.33 | 1.25x | `0xff` | `0x6d323ed640f25384` |
| `idle-step` | 1 | 8 | 0.040 | 0.040 | 0.045 | 0.045 | 23770.33 steps/s | 0.00 | 1.00x | `0x1` | `0x600d5afecafe0001` |
| `idle-step` | 2 | 8 | 0.044 | 0.045 | 0.050 | 0.050 | 20937.53 steps/s | 0.00 | 0.88x | `0x1` | `0x600d5afecafe0001` |
| `idle-step` | 4 | 8 | 0.044 | 0.045 | 0.091 | 0.091 | 18952.59 steps/s | 0.00 | 0.80x | `0x1` | `0x600d5afecafe0001` |
| `idle-step` | 8 | 8 | 0.046 | 0.046 | 0.052 | 0.052 | 20724.80 steps/s | 0.00 | 0.87x | `0x1` | `0x600d5afecafe0001` |
| `move` | 2 | 24 | 14.324 | 15.229 | 17.392 | 17.628 | 63.72 moves/s | 127.44 | - | `0x3` | `0xbeddaeca547491e9` |
| `move` | 4 | 24 | 17.480 | 18.202 | 20.833 | 20.877 | 53.30 moves/s | 106.60 | - | `0xf` | `0xbeddaeca547491e9` |
| `move` | 8 | 24 | 23.740 | 24.951 | 27.200 | 27.557 | 39.37 moves/s | 78.73 | - | `0xff` | `0xbeddaeca547491e9` |
| `python-boot` | 1 | 5 | 188.489 | 189.560 | 196.426 | 196.426 | 5.18 boots/s | 0.00 | 1.00x | `0x1` | `0x000000000000006e` |
| `python-boot` | 2 | 5 | 228.279 | 228.767 | 230.475 | 230.475 | 4.33 boots/s | 0.00 | 0.84x | `0x3` | `0x000000000000006e` |
| `python-boot` | 4 | 5 | 231.387 | 231.534 | 232.266 | 232.266 | 4.27 boots/s | 0.00 | 0.83x | `0xf` | `0x000000000000006e` |
| `python-boot` | 8 | 5 | 234.257 | 236.401 | 236.904 | 236.904 | 4.17 boots/s | 0.00 | 0.81x | `0xff` | `0x000000000000006e` |

### Host Process CPU & Host Driving Steps

| Suite | vCPUs | User+Sys CPU (ms) | CPU % Wall | Host Steps | Host CBs | Max RSS (KiB) |
|---|---:|---:|---:|---:|---:|---:|
| `compute` | 1 | 793.09 | 100.0% | 8 | 0 | 33152 |
| `compute` | 2 | 804.08 | 194.7% | 8 | 0 | 37984 |
| `compute` | 4 | 815.42 | 383.5% | 8 | 0 | 39236 |
| `compute` | 8 | 929.09 | 664.6% | 8 | 0 | 41300 |
| `skew` | 1 | 1729.10 | 100.0% | 8 | 0 | 41300 |
| `skew` | 2 | 1741.81 | 191.9% | 8 | 0 | 41300 |
| `skew` | 4 | 1753.74 | 377.4% | 8 | 0 | 41300 |
| `skew` | 8 | 2043.14 | 759.2% | 8 | 0 | 45936 |
| `pipeline` | 1 | 46.09 | 100.3% | 8 | 0 | 45936 |
| `pipeline` | 2 | 223.84 | 194.9% | 8 | 0 | 45936 |
| `pipeline` | 4 | 481.95 | 357.1% | 8 | 0 | 45936 |
| `pipeline` | 8 | 1096.46 | 582.8% | 8 | 0 | 46076 |
| `hostio` | 1 | 74.48 | 100.2% | 16 | 16 | 46076 |
| `hostio` | 2 | 111.44 | 186.8% | 8 | 16 | 46076 |
| `hostio` | 4 | 141.33 | 274.2% | 8 | 16 | 46076 |
| `hostio` | 8 | 202.56 | 401.3% | 8 | 16 | 46076 |
| `net` | 1 | 80.18 | 117.2% | 1056 | 0 | 46076 |
| `net` | 2 | 59.27 | 192.8% | 8 | 0 | 46076 |
| `net` | 4 | 76.91 | 294.0% | 8 | 0 | 46076 |
| `net` | 8 | 266.93 | 489.2% | 8 | 0 | 46076 |
| `idle-step` | 1 | 0.42 | 123.3% | 8 | 0 | 46076 |
| `idle-step` | 2 | 0.48 | 126.1% | 8 | 0 | 46076 |
| `idle-step` | 4 | 0.53 | 124.9% | 8 | 0 | 46076 |
| `idle-step` | 8 | 0.50 | 130.6% | 8 | 0 | 46076 |
| `move` | 2 | 724.20 | 130.3% | 25 | 0 | 61900 |
| `move` | 4 | 1258.17 | 189.7% | 25 | 0 | 62280 |
| `move` | 8 | 3077.64 | 321.3% | 25 | 0 | 67772 |
| `python-boot` | 1 | 965.78 | 100.0% | 5 | 0 | 481272 |
| `python-boot` | 2 | 1163.20 | 100.6% | 5 | 0 | 491676 |
| `python-boot` | 4 | 1182.21 | 101.0% | 5 | 0 | 619992 |
| `python-boot` | 8 | 1215.45 | 101.4% | 5 | 0 | 620988 |

### Work-Stealing Balance (`skew`)

| vCPUs | Hottest vCPU Work Share | Ideal Balanced Share | Speedup vs 1v | Ideal Work-Stealing Ceiling |
|---:|---:|---:|---:|---:|
| 1 | 100% | 100.0% | 1.00x | 1.00x |
| 2 | 50% | 50.0% | 1.90x | 2.00x |
| 4 | 26% | 25.0% | 3.72x | 4.00x |
| 8 | 13% | 12.5% | 6.42x | 8.00x |

### `PausedMachine` Live Move & Cold-Boot Lifecycle Breakdown

| Suite | vCPUs | Startup (ms) | Capture p50 (ms) | Resume In-Place p50 (ms) | Restore Cold p50 (ms) | Move In-Place p50 / p99 (ms) | Meta (KiB) | Sparse Img (KiB) | Sparse Scratch (KiB) | Total (KiB) | Sparse Ratio |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `idle-step` | 1 | 8.64 | - | - | - | - | - | - | - | - | - |
| `idle-step` | 2 | 12.20 | - | - | - | - | - | - | - | - | - |
| `idle-step` | 4 | 12.81 | - | - | - | - | - | - | - | - | - |
| `idle-step` | 8 | 15.27 | - | - | - | - | - | - | - | - | - |
| `move` | 2 | 9.49 | 10.082 | 4.605 | 7.096 | 15.151 / 15.852 | 35.0 | 1244.2 | 6424.3 | 7703.5 | 4.25x (76.5% saved) |
| `move` | 4 | 11.34 | 11.995 | 5.847 | 8.286 | 17.993 / 18.776 | 61.4 | 1300.2 | 6832.3 | 8194.0 | 4.00x (75.0% saved) |
| `move` | 8 | 14.09 | 15.707 | 8.538 | 11.166 | 24.399 / 26.447 | 114.2 | 1408.4 | 7704.3 | 9226.9 | 3.55x (71.8% saved) |
| `python-boot` | 1 | 189.56 | - | - | - | - | - | - | - | - | - |
| `python-boot` | 2 | 228.77 | 60.720 | 20.476 | 23.230 | 81.836 / 81.836 | 35.0 | 1256.2 | 56508.5 | 57799.7 | 4.54x (78.0% saved) |
| `python-boot` | 4 | 231.53 | 61.743 | 21.625 | 24.667 | 84.076 / 84.076 | 61.5 | 1312.2 | 56652.6 | 58026.3 | 4.52x (77.9% saved) |
| `python-boot` | 8 | 236.40 | 65.237 | 23.673 | 27.323 | 89.544 / 89.544 | 114.3 | 1360.3 | 56968.6 | 58443.1 | 4.49x (77.7% saved) |

### Hyperlight MSHV SMP Per-Port Exit, Interrupt, & Dormant-AP Telemetry

| Suite | vCPUs | VM Exits | VirtqNotify | Halt | SendIpi | ParkVcpu | Kick EINTR | Scalar OUT | Signal MSIs | Coalesced IPIs | Dormant AP Epochs |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `compute` | 2 | 67 | 0 | 8 | 37 | 22 | 0 | 0 | 35 | 2 | 0 |
| `compute` | 4 | 144 | 0 | 8 | 79 | 57 | 0 | 0 | 103 | 0 | 0 |
| `compute` | 8 | 305 | 0 | 8 | 161 | 136 | 0 | 0 | 376 | 0 | 0 |
| `skew` | 2 | 113 | 0 | 8 | 78 | 27 | 0 | 0 | 78 | 0 | 0 |
| `skew` | 4 | 282 | 0 | 8 | 194 | 80 | 0 | 0 | 426 | 0 | 0 |
| `skew` | 8 | 510 | 0 | 8 | 351 | 151 | 0 | 0 | 1711 | 0 | 0 |
| `pipeline` | 2 | 1628 | 0 | 8 | 1449 | 171 | 1 | 0 | 1449 | 0 | 0 |
| `pipeline` | 4 | 2545 | 0 | 8 | 2079 | 458 | 0 | 0 | 3417 | 13 | 0 |
| `pipeline` | 8 | 5988 | 0 | 8 | 3781 | 2199 | 0 | 0 | 6840 | 102 | 0 |
| `hostio` | 2 | 1923 | 1356 | 16 | 277 | 274 | 0 | 0 | 277 | 0 | 8 |
| `hostio` | 4 | 2294 | 1442 | 16 | 422 | 414 | 0 | 0 | 423 | 0 | 20 |
| `hostio` | 8 | 2769 | 1310 | 16 | 724 | 719 | 0 | 0 | 753 | 0 | 52 |
| `net` | 2 | 1192 | 1162 | 8 | 12 | 10 | 0 | 0 | 12 | 0 | 0 |
| `net` | 4 | 1355 | 1255 | 8 | 45 | 47 | 0 | 0 | 52 | 0 | 0 |
| `net` | 8 | 1708 | 1404 | 8 | 145 | 151 | 0 | 0 | 177 | 0 | 0 |
| `idle-step` | 2 | 8 | 0 | 8 | 0 | 0 | 0 | 0 | 0 | 0 | 8 |
| `idle-step` | 4 | 8 | 0 | 8 | 0 | 0 | 0 | 0 | 0 | 0 | 24 |
| `idle-step` | 8 | 8 | 0 | 8 | 0 | 0 | 0 | 0 | 0 | 0 | 56 |
| `move` | 2 | 3253 | 0 | 25 | 3180 | 48 | 5 | 0 | 3180 | 0 | 0 |
| `move` | 4 | 3404 | 0 | 25 | 3171 | 208 | 3 | 0 | 5201 | 0 | 0 |
| `move` | 8 | 3288 | 0 | 25 | 2829 | 434 | 4 | 0 | 5623 | 3 | 0 |
| `python-boot` | 2 | 272 | 105 | 10 | 91 | 61 | 0 | 0 | 91 | 0 | 0 |
| `python-boot` | 4 | 304 | 105 | 10 | 96 | 78 | 0 | 0 | 96 | 0 | 0 |
| `python-boot` | 8 | 353 | 105 | 10 | 99 | 104 | 0 | 0 | 99 | 0 | 20 |

### Split-`pipeline` Attribution (`pipeline-exec` vs. `pipeline-pipe` vs. `pipeline`)

| Suite | vCPUs | p50 (ms) | Throughput | Scale vs 1v | User+Sys CPU (ms) | Port VM Exits | SendIpi | ParkVcpu | Signal MSIs | Digest |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---|
| `pipeline-exec` | 1 | 2.273 | 20929.45 execs/s | 1.00x | 18.47 | - | - | - | - | `0xbf7379622a8ac5ed` |
| `pipeline-exec` | 2 | 9.998 | 4880.24 execs/s | 0.23x | 156.04 | 1026 | 887 | 131 | 884 | `0xbf7379622a8ac5ed` |
| `pipeline-exec` | 4 | 13.745 | 3507.61 execs/s | 0.17x | 408.42 | 2095 | 1601 | 486 | 2654 | `0xbf7379622a8ac5ed` |
| `pipeline-exec` | 6 | 15.987 | 2952.11 execs/s | 0.14x | 687.23 | 3258 | 2239 | 1011 | 4024 | `0xbf7379622a8ac5ed` |
| `pipeline-exec` | 8 | 18.034 | 2661.15 execs/s | 0.13x | 888.78 | 4323 | 2614 | 1701 | 4720 | `0xbf7379622a8ac5ed` |
| `pipeline-pipe` | 1 | 2.939 | 5401.86 pipelines/s | 1.00x | 23.82 | - | - | - | - | `0x80805fbe82324911` |
| `pipeline-pipe` | 2 | 3.001 | 5322.76 pipelines/s | 0.99x | 44.75 | 272 | 136 | 128 | 136 | `0x80805fbe82324911` |
| `pipeline-pipe` | 4 | 2.311 | 6944.55 pipelines/s | 1.29x | 51.24 | 340 | 198 | 134 | 195 | `0x80805fbe82324911` |
| `pipeline-pipe` | 6 | 2.630 | 6117.38 pipelines/s | 1.13x | 77.20 | 569 | 328 | 233 | 313 | `0x80805fbe82324911` |
| `pipeline-pipe` | 8 | 2.963 | 5347.36 pipelines/s | 0.99x | 101.64 | 764 | 395 | 361 | 377 | `0x80805fbe82324911` |
| `pipeline` | 1 | 5.833 | 2734.92 pipelines/s | 1.00x | 46.93 | - | - | - | - | `0x80805fbe82324911` |
| `pipeline` | 2 | 15.146 | 1052.03 pipelines/s | 0.38x | 237.64 | 1657 | 1475 | 174 | 1475 | `0x80805fbe82324911` |
| `pipeline` | 4 | 18.709 | 846.11 pipelines/s | 0.31x | 549.38 | 2604 | 2092 | 504 | 3363 | `0x80805fbe82324911` |
| `pipeline` | 6 | 22.974 | 697.99 pipelines/s | 0.26x | 891.14 | 4334 | 3017 | 1309 | 5520 | `0x80805fbe82324911` |
| `pipeline` | 8 | 26.251 | 610.48 pipelines/s | 0.22x | 1227.51 | 6022 | 3781 | 2233 | 6716 | `0x80805fbe82324911` |

### Opt-In Diagnostic Suites (`mem`, `futex`, `net-tcp`, `net-tcp-pingpong`, `snapshot-restore`: `153292cc` vs. `acd9b293`)

| Suite | vCPUs | Before p50 (ms) | After p50 (ms) | Speedup | After Throughput | After MiB/s | Host Steps (`Before -> After`) | VirtqNotify (`Before -> After`) | Port VM Exits (`153292cc -> acd9b293`) | Digest |
|---|---:|---:|---:|---:|---:|---:|---|---|---|---|
| `mem` | 1 | 32.315 | 32.567 | **0.99x** | 503618.87 pages/s | 1967.26 | 8 -> 8 | - | - | `0xb63c5240547d06cc` |
| `mem` | 2 | 2.743 | 2.486 | **1.10x** | 6099724.96 pages/s | 23827.05 | 8 -> 8 | - | 60 -> 71 (+18.3%) | `0xb63c5240547d06cc` |
| `mem` | 4 | 2.002 | 1.975 | **1.01x** | 8036185.89 pages/s | 31391.35 | 8 -> 8 | - | 183 -> 177 (-3.3%) | `0xb63c5240547d06cc` |
| `mem` | 8 | 2.866 | 2.920 | **0.98x** | 5096727.47 pages/s | 19909.09 | 8 -> 8 | - | 368 -> 372 (+1.1%) | `0xb63c5240547d06cc` |
| `futex` | 1 | 0.130 | 0.132 | **0.98x** | 3562956.73 ops/s | 0.00 | 8 -> 8 | - | - | `0x15cae58d05e95fde` |
| `futex` | 2 | 33.553 | 1.497 | **22.41x** | 92410.46 ops/s | 0.00 | 8 -> 8 | - | 7223 -> 1048 (-85.5%) | `0x15cae58d05e95fde` |
| `futex` | 4 | 47.369 | 50.530 | **0.94x** | 10087.40 ops/s | 0.00 | 8 -> 8 | - | 13580 -> 13378 (-1.5%) | `0x15cae58d05e95fde` |
| `futex` | 8 | 52.272 | 55.345 | **0.94x** | 9153.24 ops/s | 0.00 | 8 -> 8 | - | 14762 -> 14326 (-3.0%) | `0x15cae58d05e95fde` |
| `net-tcp` | 1 | 2.865 | 3.022 | **0.95x** | 84795.84 frames/s | 165.62 | 167 -> 168 | - | - | `0x5c7811fa3f1f9a43` |
| `net-tcp` | 2 | 4.801 | 5.516 | **0.87x** | 47566.32 frames/s | 92.90 | 21 -> 30 | 548 -> 553 (+0.9%) | 826 -> 811 (-1.8%) | `0x5c7811fa3f1f9a43` |
| `net-tcp` | 4 | 5.705 | 5.694 | **1.00x** | 44241.00 frames/s | 86.41 | 32 -> 30 | 958 -> 949 (-0.9%) | 1323 -> 1298 (-1.9%) | `0x5c7811fa3f1f9a43` |
| `net-tcp` | 8 | 7.594 | 7.216 | **1.05x** | 34156.16 frames/s | 66.71 | 14 -> 16 | 1792 -> 1940 (+8.3%) | 2360 -> 2472 (+4.7%) | `0x5c7811fa3f1f9a43` |
| `net-tcp-pingpong` | 1 | 26.505 | 26.899 | **0.99x** | 9534.95 frames/s | 18.62 | 2095 -> 2096 | - | - | `0x5c7811fa3f1f9a43` |
| `net-tcp-pingpong` | 2 | 27.265 | 23.225 | **1.17x** | 10726.34 frames/s | 20.95 | 140 -> 139 | 1593 -> 1341 (-15.8%) | 4897 -> 3952 (-19.3%) | `0x5c7811fa3f1f9a43` |
| `net-tcp-pingpong` | 4 | 25.861 | 26.330 | **0.98x** | 9804.63 frames/s | 19.15 | 171 -> 188 | 2105 -> 2081 (-1.1%) | 5489 -> 5375 (-2.1%) | `0x5c7811fa3f1f9a43` |
| `net-tcp-pingpong` | 8 | 28.201 | 28.993 | **0.97x** | 8766.94 frames/s | 17.12 | 112 -> 106 | 2548 -> 2536 (-0.5%) | 6895 -> 6790 (-1.5%) | `0x5c7811fa3f1f9a43` |
| `snapshot-restore` | 1 | 3.576 | 3.393 | **1.05x** | 237.85 restores/s | 0.00 | 8 -> 8 | - | - | `0x600d5afecafe0001` |
