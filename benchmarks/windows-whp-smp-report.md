# Windows WHP Multi-vCPU Benchmark Report

Measured end-to-end multi-vCPU performance across `1, 2, 4, 8` vCPUs on Windows
`x86_64` Hypervisor Platform (`WHP`), paired with
[`benchmarks/kvm-smp-report.md`](kvm-smp-report.md),
[`benchmarks/mshv-smp-report.md`](mshv-smp-report.md),
[`benchmarks/macos-hvf-smp-report.md`](macos-hvf-smp-report.md), and
[`benchmarks/cross-platform-smp-comparison.md`](cross-platform-smp-comparison.md).

## Testbed and Dependency Tuples

- **Host OS / Kernel:** `windows (whp)` / `x86_64` (`Windows 10.0.26100`, Windows Server 2025 Datacenter)
- **Processor:** `INTEL(R) XEON(R) PLATINUM 8573C` (`4` physical cores / `8` hardware threads)
- **Compiler:** `rustc 1.100.1` (`x86_64-pc-windows-msvc`, `--release --features whp-smp`)
- **CPython Initrd (`linux/amd64`):** `python-conformance.cpio` (`71,410,688` B / `68.1 MiB`, SHA-256 `2e399c8770cc263d2bc2f7740d70eac0938bb715dfbaab50bf5c06b5cebdfa31`)

| Component | Pinned Revision / Artifact | Measured Run Revision / Artifact |
|---|---|---|
| `devigned/hyperlight-unikraft` | `df4029f7fc1a5b82e71cc50170c0f9ab00b51e48` (`v0.22.1`) | `acd9b2937207728e9e1d2edc87748a4e7b67dd00` |
| `devigned/hyperlight` | `b278174ddeb97ea83becc3b7becf66a56c80e153` | `81788c964ad1cf6c536443e4ef53c30595775015` |
| `devigned/unikraft` | `7037d6200ce44635edc9ff0ecd72dde2c418881b` (`0`-byte diff) | `eafcc05e231ed816bf3d6ba9ee529d294e5714d7` |
| `devigned/app-elfloader` | `9aa48144ef31366d1b87a0b5c29acc6404466dc0` (`0`-byte diff) | `3882accb0891d2afbe7a700eb5c12d41712f961c` |
| `elfloader_hyperlight-x86_64` | `76e041cb…` (`1,126,360` B) | `8ab82ae8…` (`1,126,360` B) |
| `smp_showcase_guest-x86_64` | `3ea1cae4…` (`79,416` B, static-PIE `#![no_std]`) | `3ea1cae4…` (`79,416` B, static-PIE `#![no_std]`) |

## Architectural Properties on Windows WHP

1. **Shared-`CR3` `x86_64` VMA TLB Quarantine & `pipeline-exec` / `pipeline` Gains:**
   Quarantining sole-owner and exiting VMAs under local `invlpg` /
   `ukplat_smp_flush_local()` (`eafcc05e`) cuts per-port `VM Exits` across
   `2, 4, 6, 8`-vCPU `pipeline-exec` relative to `153292cc` by
   **`-30.1% / -16.2% / -12.2% / -10.4%`**
   (`1614 -> 1128`,
   `2472 -> 2071`,
   `4069 -> 3574`,
   `5245 -> 4702`),
   speeding up `2, 4, 6`-vCPU `pipeline-exec` by
   `1.23x / 1.17x / 1.30x`,
   `4, 6, 8`-vCPU `pipeline-pipe` by
   **`1.45x / 3.63x / 1.24x`**,
   and `4`-vCPU `pipeline` in `--suite all` by **`1.24x`**
   (`46.882 -> 37.715 ms`,
   `VM Exits` `-11.7%`).
2. **Idle-CPU Wake Placement (`schedcoop_wake_place`), `2 MiB` THP, & `HostSockRing` TCP:**
   Direct wake placement onto unparked APs speeds up `2`-vCPU `futex` by
   **`2.07x`** vs. `153292cc`
   (`2.642 -> 1.278 ms`,
   per-port `VM Exits` **`602 -> 140 (-76.7%)`**).
   Retaining upper THP page tables stabilizes `8`-vCPU `mem` (`64 MiB`) at
   **`5.045 ms`** (**`11.58x`**
   faster than `153292cc` `58.434 ms`, peaking at
   `13370.73 MiB/s` at `2`v and `12724.95 MiB/s` at `4`v),
   while `2, 4`-vCPU `net-tcp` speeds up
   **`1.75x / 1.22x`**
   (`2`v `VirtqNotify` `-27.5%`)
   and `8`-vCPU `net-tcp-pingpong` improves `1.13x`
   (`4462.46 frames/s`).
3. **`O(1)` `ramfs` FNV-1a Dentry Hash, Single-Walk `ukcpio`, & `1`-vCPU `Snapshot`:**
   `1, 2, 4, 8`-vCPU `python-boot` cold boot speeds up relative to `153292cc` by
   **`1.19x / 1.13x / 1.11x / 1.13x`**
   (`232.443 / 295.034 / 298.413 / 301.406 ms`),
   native `idle-step` VMs boot in `64.44–74.43 ms`,
   and `1`-vCPU `snapshot-restore` improves `1.12x`
   (`12.968 ms` p50, `1.538 ms` capture,
   `12.699 ms` cold restore).
   Stopped-machine `PausedMachine` v3 live move (`--suite move`) is supported on
   Linux KVM, Linux MSHV, and macOS HVF, and skipped on Windows WHP (`NotSupported`).
4. **Compute, Work Stealing, `hostio`, UDP `net`, & Root-Partition Telemetry:**
   `compute` scales `1.70x / 3.17x / 2.71x`
   (`8`v `1.70x` faster than `153292cc` at `31.933 ms`),
   `skew` scales `1.65x / 3.22x / 5.77x`
   (`2512.79 Mops/s`), `hostio` peaks at `2959.89 ops/s` at `4`v,
   UDP `net` reaches `4706.55 dgrams/s` (`1.10x` at `2`v),
   and `idle-step` holds `8` VM exits (`0.075–0.105 ms` p50).
   Win32 `GetProcessTimes` counts `15.625 ms` root-partition ticks
   (`0.0–5.2%` on `compute`, vs. `24.4–99.4%` on `hostio`),
   and `K32GetProcessMemoryInfo` reports private `PeakWorkingSetSize`
   (`13,328–20,228 KiB` native; `85,904–89,956 KiB` `python-boot`).

---

## Measured Suite Results (`acd9b293` + `81788c96` + `eafcc05e` + `3882accb`)

### Latency, Throughput, and Multi-vCPU Scaling

| Suite | vCPUs | Iters | min (ms) | p50 (ms) | p95 (ms) | p99 (ms) | Throughput | MiB/s | Scale vs 1v | CPUs | Digest |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---|---|
| `compute` | 1 | 8 | 99.152 | 100.822 | 113.052 | 113.052 | 423.51 Mops/s | 9.81 | 1.00x | `0x1` | `0xefde3c691f226b7d` |
| `compute` | 2 | 8 | 58.710 | 59.869 | 61.246 | 61.246 | 717.90 Mops/s | 16.64 | 1.70x | `0x3` | `0xefde3c691f226b7d` |
| `compute` | 4 | 8 | 31.090 | 31.447 | 35.103 | 35.103 | 1343.54 Mops/s | 31.13 | 3.17x | `0xf` | `0xefde3c691f226b7d` |
| `compute` | 8 | 8 | 26.745 | 31.933 | 77.041 | 77.041 | 1147.29 Mops/s | 26.58 | 2.71x | `0xff` | `0xefde3c691f226b7d` |
| `skew` | 1 | 8 | 215.029 | 215.518 | 218.616 | 218.616 | 435.26 Mops/s | 10.99 | 1.00x | `0x1` | `0x6af822981da6d9f6` |
| `skew` | 2 | 8 | 128.758 | 129.978 | 134.076 | 134.076 | 720.28 Mops/s | 18.19 | 1.65x | `0x3` | `0x6af822981da6d9f6` |
| `skew` | 4 | 8 | 66.171 | 66.662 | 68.855 | 68.855 | 1402.58 Mops/s | 35.41 | 3.22x | `0xf` | `0x6af822981da6d9f6` |
| `skew` | 8 | 8 | 35.248 | 36.442 | 39.775 | 39.775 | 2512.79 Mops/s | 63.44 | 5.77x | `0xff` | `0x6af822981da6d9f6` |
| `pipeline` | 1 | 8 | 5.514 | 5.574 | 5.722 | 5.722 | 2847.91 pipelines/s | 89.00 | 1.00x | `0x1` | `0x80805fbe82324911` |
| `pipeline` | 2 | 8 | 31.958 | 36.639 | 57.765 | 57.765 | 406.54 pipelines/s | 12.70 | 0.14x | `0x3` | `0x80805fbe82324911` |
| `pipeline` | 4 | 8 | 36.619 | 37.715 | 50.298 | 50.298 | 399.97 pipelines/s | 12.50 | 0.14x | `0xf` | `0x80805fbe82324911` |
| `pipeline` | 8 | 8 | 55.002 | 64.436 | 72.652 | 72.652 | 250.30 pipelines/s | 7.82 | 0.09x | `0xff` | `0x80805fbe82324911` |
| `hostio` | 1 | 8 | 19.657 | 20.606 | 25.809 | 25.809 | 2907.65 ops/s | 45.43 | 1.00x | `0x1` | `0x53e7bd1dbb0a6f49` |
| `hostio` | 2 | 8 | 22.316 | 23.913 | 25.376 | 25.376 | 2668.36 ops/s | 41.69 | 0.92x | `0x3` | `0x53e7bd1dbb0a6f49` |
| `hostio` | 4 | 8 | 19.281 | 21.827 | 23.802 | 23.802 | 2959.89 ops/s | 46.25 | 1.02x | `0xf` | `0x53e7bd1dbb0a6f49` |
| `hostio` | 8 | 8 | 25.898 | 30.079 | 55.474 | 55.474 | 1754.04 ops/s | 27.41 | 0.60x | `0xff` | `0x53e7bd1dbb0a6f49` |
| `net` | 1 | 8 | 13.274 | 14.286 | 15.861 | 15.861 | 4264.87 dgrams/s | 8.33 | 1.00x | `0x1` | `0x6d323ed640f25384` |
| `net` | 2 | 8 | 9.677 | 12.461 | 18.117 | 18.117 | 4706.55 dgrams/s | 9.19 | 1.10x | `0x3` | `0x6d323ed640f25384` |
| `net` | 4 | 8 | 8.954 | 10.800 | 31.486 | 31.486 | 4694.57 dgrams/s | 9.17 | 1.10x | `0xf` | `0x6d323ed640f25384` |
| `net` | 8 | 8 | 12.689 | 18.700 | 30.622 | 30.622 | 3173.21 dgrams/s | 6.20 | 0.74x | `0xff` | `0x6d323ed640f25384` |
| `idle-step` | 1 | 8 | 0.073 | 0.075 | 0.086 | 0.086 | 12736.83 steps/s | 0.00 | 1.00x | `0x1` | `0x600d5afecafe0001` |
| `idle-step` | 2 | 8 | 0.102 | 0.103 | 0.116 | 0.116 | 9357.82 steps/s | 0.00 | 0.73x | `0x1` | `0x600d5afecafe0001` |
| `idle-step` | 4 | 8 | 0.100 | 0.100 | 0.105 | 0.105 | 9701.67 steps/s | 0.00 | 0.76x | `0x1` | `0x600d5afecafe0001` |
| `idle-step` | 8 | 8 | 0.103 | 0.105 | 0.111 | 0.111 | 9265.69 steps/s | 0.00 | 0.73x | `0x1` | `0x600d5afecafe0001` |
| `python-boot` | 1 | 5 | 230.432 | 232.443 | 233.864 | 233.864 | 3.31 boots/s | 0.00 | 1.00x | `0x1` | `0x000000000000006e` |
| `python-boot` | 2 | 5 | 293.055 | 295.034 | 299.032 | 299.032 | 2.77 boots/s | 0.00 | 0.84x | `0x3` | `0x000000000000006e` |
| `python-boot` | 4 | 5 | 293.946 | 298.413 | 300.756 | 300.756 | 2.75 boots/s | 0.00 | 0.83x | `0xf` | `0x000000000000006e` |
| `python-boot` | 8 | 5 | 298.301 | 301.406 | 306.425 | 306.425 | 2.71 boots/s | 0.00 | 0.82x | `0xff` | `0x000000000000006e` |

### Host Process CPU & Host Driving Steps

| Suite | vCPUs | User+Sys CPU (ms) | CPU % Wall | Host Steps | Host CBs | Max RSS (KiB) |
|---|---:|---:|---:|---:|---:|---:|
| `compute` | 1 | 0.00 | 0.0% | 8 | 0 | 13328 |
| `compute` | 2 | 0.00 | 0.0% | 8 | 0 | 17884 |
| `compute` | 4 | 0.00 | 0.0% | 8 | 0 | 18020 |
| `compute` | 8 | 15.62 | 5.2% | 8 | 0 | 18212 |
| `skew` | 1 | 0.00 | 0.0% | 8 | 0 | 18212 |
| `skew` | 2 | 0.00 | 0.0% | 8 | 0 | 18220 |
| `skew` | 4 | 0.00 | 0.0% | 8 | 0 | 18300 |
| `skew` | 8 | 31.25 | 10.4% | 8 | 0 | 18436 |
| `pipeline` | 1 | 0.00 | 0.0% | 8 | 0 | 18436 |
| `pipeline` | 2 | 15.62 | 5.0% | 8 | 0 | 18436 |
| `pipeline` | 4 | 93.75 | 29.3% | 8 | 0 | 18440 |
| `pipeline` | 8 | 109.38 | 21.4% | 8 | 0 | 19048 |
| `hostio` | 1 | 62.50 | 35.5% | 16 | 16 | 19048 |
| `hostio` | 2 | 46.88 | 24.4% | 13 | 16 | 19424 |
| `hostio` | 4 | 171.88 | 99.4% | 10 | 16 | 19424 |
| `hostio` | 8 | 125.00 | 42.8% | 9 | 16 | 19752 |
| `net` | 1 | 46.88 | 39.0% | 1062 | 0 | 19752 |
| `net` | 2 | 31.25 | 28.7% | 8 | 0 | 19752 |
| `net` | 4 | 46.88 | 43.0% | 8 | 0 | 20064 |
| `net` | 8 | 140.62 | 87.2% | 9 | 0 | 20228 |
| `idle-step` | 1 | 0.00 | 0.0% | 8 | 0 | 20228 |
| `idle-step` | 2 | 0.00 | 0.0% | 8 | 0 | 20228 |
| `idle-step` | 4 | 0.00 | 0.0% | 8 | 0 | 20228 |
| `idle-step` | 8 | 0.00 | 0.0% | 8 | 0 | 20228 |
| `python-boot` | 1 | 750.00 | 49.6% | 5 | 0 | 85904 |
| `python-boot` | 2 | 750.00 | 41.5% | 5 | 0 | 89824 |
| `python-boot` | 4 | 734.38 | 40.4% | 5 | 0 | 89868 |
| `python-boot` | 8 | 765.62 | 41.4% | 5 | 0 | 89956 |

### Work-Stealing Balance (`skew`)

| vCPUs | Hottest vCPU Work Share | Ideal Balanced Share | Speedup vs 1v | Ideal Work-Stealing Ceiling |
|---:|---:|---:|---:|---:|
| 1 | 100% | 100.0% | 1.00x | 1.00x |
| 2 | 50% | 50.0% | 1.65x | 2.00x |
| 4 | 26% | 25.0% | 3.22x | 4.00x |
| 8 | 13% | 12.5% | 5.77x | 8.00x |

### Cold-Boot Startup Latency

| Suite | vCPUs | Startup (ms) |
|---|---:|---:|
| `idle-step` | 1 | 64.44 |
| `idle-step` | 2 | 69.97 |
| `idle-step` | 4 | 72.42 |
| `idle-step` | 8 | 74.43 |
| `python-boot` | 1 | 232.44 |
| `python-boot` | 2 | 295.03 |
| `python-boot` | 4 | 298.41 |
| `python-boot` | 8 | 301.41 |

### Hyperlight WHP SMP Per-Port Exit, Interrupt, & Dormant-AP Telemetry

| Suite | vCPUs | VM Exits | VirtqNotify | Halt | SendIpi | ParkVcpu | Kick EINTR | Scalar OUT | Signal MSIs | Coalesced IPIs | Dormant AP Epochs |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `compute` | 2 | 59 | 0 | 8 | 31 | 20 | 0 | 0 | 31 | 0 | 0 |
| `compute` | 4 | 147 | 0 | 8 | 74 | 65 | 1 | 0 | 102 | 0 | 0 |
| `compute` | 8 | 297 | 0 | 8 | 153 | 136 | 2 | 0 | 359 | 0 | 0 |
| `skew` | 2 | 135 | 0 | 8 | 92 | 35 | 3 | 0 | 89 | 3 | 0 |
| `skew` | 4 | 272 | 0 | 8 | 187 | 77 | 3 | 0 | 416 | 4 | 0 |
| `skew` | 8 | 626 | 0 | 8 | 422 | 196 | 5 | 0 | 1754 | 0 | 0 |
| `pipeline` | 2 | 1900 | 0 | 8 | 1675 | 217 | 1 | 0 | 1675 | 0 | 0 |
| `pipeline` | 4 | 2546 | 0 | 8 | 2001 | 537 | 2 | 0 | 3204 | 18 | 0 |
| `pipeline` | 8 | 6558 | 0 | 8 | 3901 | 2649 | 3 | 0 | 7184 | 108 | 0 |
| `hostio` | 2 | 1876 | 1360 | 21 | 249 | 246 | 0 | 0 | 249 | 0 | 12 |
| `hostio` | 4 | 2282 | 1427 | 18 | 423 | 414 | 3 | 0 | 419 | 4 | 26 |
| `hostio` | 8 | 2641 | 1333 | 17 | 638 | 653 | 3 | 0 | 661 | 0 | 60 |
| `net` | 2 | 1340 | 1283 | 8 | 25 | 24 | 0 | 0 | 25 | 0 | 0 |
| `net` | 4 | 1321 | 1236 | 8 | 39 | 38 | 0 | 0 | 42 | 0 | 0 |
| `net` | 8 | 1653 | 1384 | 9 | 128 | 132 | 4 | 0 | 152 | 0 | 6 |
| `idle-step` | 2 | 8 | 0 | 8 | 0 | 0 | 0 | 0 | 0 | 0 | 8 |
| `idle-step` | 4 | 8 | 0 | 8 | 0 | 0 | 0 | 0 | 0 | 0 | 24 |
| `idle-step` | 8 | 8 | 0 | 8 | 0 | 0 | 0 | 0 | 0 | 0 | 56 |
| `python-boot` | 2 | 267 | 105 | 10 | 86 | 61 | 0 | 0 | 86 | 0 | 0 |
| `python-boot` | 4 | 294 | 105 | 10 | 87 | 77 | 0 | 0 | 87 | 0 | 0 |
| `python-boot` | 8 | 329 | 105 | 10 | 83 | 96 | 0 | 0 | 83 | 0 | 20 |

### Split-`pipeline` Attribution (`pipeline-exec` vs. `pipeline-pipe` vs. `pipeline`)

| Suite | vCPUs | p50 (ms) | Throughput | Scale vs 1v | User+Sys CPU (ms) | Port VM Exits | SendIpi | ParkVcpu | Signal MSIs | Digest |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---|
| `pipeline-exec` | 1 | 2.105 | 22645.78 execs/s | 1.00x | 0.00 | - | - | - | - | `0xbf7379622a8ac5ed` |
| `pipeline-exec` | 2 | 20.526 | 2178.06 execs/s | 0.10x | 0.00 | 1128 | 954 | 166 | 954 | `0xbf7379622a8ac5ed` |
| `pipeline-exec` | 4 | 28.788 | 1677.51 execs/s | 0.07x | 93.75 | 2071 | 1553 | 510 | 2657 | `0xbf7379622a8ac5ed` |
| `pipeline-exec` | 6 | 33.247 | 1225.06 execs/s | 0.05x | 140.62 | 3574 | 2250 | 1316 | 4290 | `0xbf7379622a8ac5ed` |
| `pipeline-exec` | 8 | 49.428 | 476.88 execs/s | 0.02x | 93.75 | 4702 | 2726 | 1968 | 5103 | `0xbf7379622a8ac5ed` |
| `pipeline-pipe` | 1 | 2.954 | 5400.00 pipelines/s | 1.00x | 0.00 | - | - | - | - | `0x80805fbe82324911` |
| `pipeline-pipe` | 2 | 6.245 | 2062.06 pipelines/s | 0.38x | 15.62 | 320 | 178 | 134 | 178 | `0x80805fbe82324911` |
| `pipeline-pipe` | 4 | 5.938 | 2647.36 pipelines/s | 0.49x | 0.00 | 415 | 245 | 162 | 226 | `0x80805fbe82324911` |
| `pipeline-pipe` | 6 | 7.460 | 1661.41 pipelines/s | 0.31x | 31.25 | 645 | 347 | 290 | 332 | `0x80805fbe82324911` |
| `pipeline-pipe` | 8 | 8.524 | 1631.88 pipelines/s | 0.30x | 15.62 | 925 | 475 | 442 | 460 | `0x80805fbe82324911` |
| `pipeline` | 1 | 5.567 | 2858.02 pipelines/s | 1.00x | 0.00 | - | - | - | - | `0x80805fbe82324911` |
| `pipeline` | 2 | 41.914 | 385.35 pipelines/s | 0.13x | 0.00 | 1966 | 1711 | 247 | 1709 | `0x80805fbe82324911` |
| `pipeline` | 4 | 37.500 | 397.08 pipelines/s | 0.14x | 31.25 | 2617 | 2038 | 571 | 3266 | `0x80805fbe82324911` |
| `pipeline` | 6 | 46.577 | 203.07 pipelines/s | 0.07x | 140.62 | 4591 | 3096 | 1487 | 5717 | `0x80805fbe82324911` |
| `pipeline` | 8 | 53.589 | 275.31 pipelines/s | 0.10x | 140.62 | 6318 | 3826 | 2484 | 6852 | `0x80805fbe82324911` |

### Opt-In Diagnostic Suites (`mem`, `futex`, `net-tcp`, `net-tcp-pingpong`, `snapshot-restore`: `153292cc` vs. `acd9b293`)

| Suite | vCPUs | Before p50 (ms) | After p50 (ms) | Speedup | After Throughput | After MiB/s | Host Steps (`Before -> After`) | VirtqNotify (`Before -> After`) | Port VM Exits (`153292cc -> acd9b293`) | Digest |
|---|---:|---:|---:|---:|---:|---:|---|---|---|---|
| `mem` | 1 | 31.521 | 32.272 | **0.98x** | 500984.60 pages/s | 1956.97 | 8 -> 8 | - | - | `0xb63c5240547d06cc` |
| `mem` | 2 | 4.488 | 4.417 | **1.02x** | 3422906.78 pages/s | 13370.73 | 8 -> 8 | - | 79 -> 76 (-3.8%) | `0xb63c5240547d06cc` |
| `mem` | 4 | 4.976 | 4.233 | **1.18x** | 3257588.37 pages/s | 12724.95 | 8 -> 8 | - | 202 -> 190 (-5.9%) | `0xb63c5240547d06cc` |
| `mem` | 8 | 58.434 | 5.045 | **11.58x** | 1977478.18 pages/s | 7724.52 | 8 -> 8 | - | 345 -> 378 (+9.6%) | `0xb63c5240547d06cc` |
| `futex` | 1 | 0.161 | 0.179 | **0.90x** | 2817443.94 ops/s | 0.00 | 8 -> 8 | - | - | `0x15cae58d05e95fde` |
| `futex` | 2 | 2.642 | 1.278 | **2.07x** | 194964.99 ops/s | 0.00 | 8 -> 8 | - | 602 -> 140 (-76.7%) | `0x15cae58d05e95fde` |
| `futex` | 4 | 102.239 | 113.985 | **0.90x** | 4432.69 ops/s | 0.00 | 8 -> 8 | - | 11790 -> 10347 (-12.2%) | `0x15cae58d05e95fde` |
| `futex` | 8 | 114.654 | 150.013 | **0.76x** | 2359.40 ops/s | 0.00 | 8 -> 8 | - | 14024 -> 13554 (-3.4%) | `0x15cae58d05e95fde` |
| `net-tcp` | 1 | 5.749 | 6.278 | **0.92x** | 40643.39 frames/s | 79.38 | 168 -> 166 | - | - | `0x5c7811fa3f1f9a43` |
| `net-tcp` | 2 | 21.767 | 12.412 | **1.75x** | 16494.98 frames/s | 32.22 | 34 -> 27 | 1054 -> 764 (-27.5%) | 1303 -> 1002 (-23.1%) | `0x5c7811fa3f1f9a43` |
| `net-tcp` | 4 | 19.495 | 15.984 | **1.22x** | 14656.38 frames/s | 28.63 | 22 -> 21 | 1041 -> 1036 (-0.5%) | 1410 -> 1427 (+1.2%) | `0x5c7811fa3f1f9a43` |
| `net-tcp` | 8 | 20.672 | 22.619 | **0.91x** | 11226.81 frames/s | 21.93 | 13 -> 15 | 1786 -> 1818 (+1.8%) | 2344 -> 2367 (+1.0%) | `0x5c7811fa3f1f9a43` |
| `net-tcp-pingpong` | 1 | 48.824 | 52.151 | **0.94x** | 4786.44 frames/s | 9.35 | 2094 -> 2092 | - | - | `0x5c7811fa3f1f9a43` |
| `net-tcp-pingpong` | 2 | 62.665 | 64.582 | **0.97x** | 3957.12 frames/s | 7.73 | 51 -> 77 | 2158 -> 2038 (-5.6%) | 4382 -> 4449 (+1.5%) | `0x5c7811fa3f1f9a43` |
| `net-tcp-pingpong` | 4 | 46.277 | 60.167 | **0.77x** | 3107.15 frames/s | 6.07 | 61 -> 13 | 2187 -> 2097 (-4.1%) | 5348 -> 5532 (+3.4%) | `0x5c7811fa3f1f9a43` |
| `net-tcp-pingpong` | 8 | 61.806 | 54.647 | **1.13x** | 4462.46 frames/s | 8.72 | 37 -> 62 | 2557 -> 2558 (+0.0%) | 7192 -> 7068 (-1.7%) | `0x5c7811fa3f1f9a43` |
| `snapshot-restore` | 1 | 14.554 | 12.968 | **1.12x** | 52.36 restores/s | 0.00 | 8 -> 8 | - | - | `0x600d5afecafe0001` |
