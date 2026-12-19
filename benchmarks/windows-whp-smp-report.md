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

| Component | Revision / Artifact |
|---|---|
| `devigned/hyperlight-unikraft` | `153292cc27269c15ccbcae591b20fe1c1c1c4bb4` |
| `devigned/hyperlight` | `87f10b19514e6131e6b73c07e2ba8ca88f106adf` |
| `devigned/unikraft` | `f432a512131c923422a7addca599a05fcc8a136d` |
| `devigned/app-elfloader` | `3882accb0891d2afbe7a700eb5c12d41712f961c` |
| `elfloader_hyperlight-x86_64` | `a949bd75…` (`1,114,072` B) |
| `smp_showcase_guest-x86_64` | `3ea1cae4…` (`79,416` B, static-PIE `#![no_std]`) |

## Architectural Properties on Windows WHP

1. **`100 µs` Hot-Poll `HostSockRing` Engine & `15 µs` `epoll_wait` Spin (`SNAPSHOT_CONTRACT = 19`):**
   Multi-VP WHP partitions (`WHvPartitionPropertyCodeProcessorCount = N`,
   `WHvX64LocalApicEmulationModeXApic`) share one `hyperlight_surrogate.exe`
   mapping across all `N` VPs and expose `UserScratchHandle` over user scratch
   for `HostSockRing`. On `net-tcp-pingpong` (`256` sequential `1,024`-byte TCP
   turns/iter), `153292cc` speeds up `1, 2, 4` vCPUs relative to `c7f08785`
   by **`1.11x / 1.23x / 1.17x`**
   (`48.824 / 62.665 / 46.277 ms`,
   peaking at **`5289.10 frames/s`** at `4`v),
   cutting `2, 4, 8`-vCPU `Host Steps`
   **`-62.5% / -34.4% / -53.2%`**
   (`136 -> 51`,
   `93 -> 61`,
   `79 -> 37`)
   and `VirtqNotify` `-3.7% / -10.6% / -4.2%`.
   Pipelined `net-tcp` reaches `43968.03 frames/s` (`85.88 MiB/s`)
   at `1`v and cuts `4, 8`-vCPU `VirtqNotify` `-34.1% / -12.6%`.
2. **Scoped `2 MiB` Anonymous THP, `futex`, & `pipeline-pipe` Scaling:**
   On `mem` (`64 MiB`), `2`-vCPU p50 improves to `4.488 ms`
   (`1.10x` vs. `c7f08785`,
   **`13261.29 MiB/s`**), while `2`-vCPU `futex` improves
   **`1.58x`**
   (`4.178 -> 2.642 ms`,
   per-port `VM Exits` `-52.7%`).
   In the split control, `8`-vCPU `pipeline-pipe` speeds up
   **`2.32x`**
   (`24.569 -> 10.590 ms`,
   `1280.15 pipelines/s`), while broadcast shared-PT
   shootdowns (`f432a512`) add shootdown exits on `pipeline-exec` under nested WHP.
3. **Compute, Work Stealing, `hostio`, UDP `net`, & Dormant-AP Elision:**
   Across `4` physical Xeon cores (`8` SMT threads), `compute` scales
   `1.69x / 3.22x` at `2 / 4`v
   (`97.828 / 58.825 / 30.611 ms`,
   `1409.77 Mops/s` at `4`v; `54.334 ms` at `8`v SMT)
   and `skew` scales `1.64x / 3.16x / 5.76x`
   (`2551.56 Mops/s` at `8`v). `hostio` improves `8`-vCPU p50
   by **`1.25x`** vs. `c7f08785`
   (`26.757 -> 21.321 ms`, `2903.40 ops/s`),
   UDP `net` scales positively across `2, 4, 8` vCPUs (`1.23x / 1.54x / 1.25x`,
   peaking at `6076.50 dgrams/s` at `4`v), and `idle-step` holds
   `8` VM exits (`0.050–0.094 ms` p50).
4. **Root-Partition `GetProcessTimes` & `PeakWorkingSetSize` Telemetry:**
   Under Hyper-V's Type-1 architecture, Win32 `GetProcessTimes` counts `15.625 ms`
   root-partition ticks (`0.0%` on `compute`, vs.
   `35.0–97.5%` on `hostio`), while
   `K32GetProcessMemoryInfo` reports private `PeakWorkingSetSize`
   (`12,348–19,928 KiB` native;
   `85,660–89,668 KiB` `python-boot`).
5. **Lazy Surrogate Pool, SLAT Pre-Population, Cold Boot, & `1`-vCPU `Snapshot`:**
   Native `idle-step` VMs boot in `64.06–73.10 ms`,
   `68.1 MiB` CPython `python-boot` improves across all vCPU counts to
   `276.31 ms` (`1`v) and
   `330.61–341.85 ms` (`2, 4, 8`v),
   and `1`-vCPU `snapshot-restore` captures in `1.551 ms`
   and cold-restores in `12.239 ms`.
   Stopped-machine `PausedMachine` v3 live move (`--suite move`) is supported on
   Linux KVM, Linux MSHV, and macOS HVF, and skipped on Windows WHP (`NotSupported`).

---

## Measured Suite Results (`153292cc` + `87f10b19` + `f432a512` + `3882accb`)

### Latency, Throughput, and Multi-vCPU Scaling

| Suite | vCPUs | Iters | min (ms) | p50 (ms) | p95 (ms) | p99 (ms) | Throughput | MiB/s | Scale vs 1v | CPUs | Digest |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---|---|
| `compute` | 1 | 8 | 96.936 | 97.828 | 104.232 | 104.232 | 437.49 Mops/s | 10.14 | 1.00x | `0x1` | `0xefde3c691f226b7d` |
| `compute` | 2 | 8 | 56.603 | 58.825 | 59.276 | 59.276 | 738.57 Mops/s | 17.11 | 1.69x | `0x3` | `0xefde3c691f226b7d` |
| `compute` | 4 | 8 | 30.512 | 30.611 | 30.731 | 30.731 | 1409.77 Mops/s | 32.67 | 3.22x | `0xf` | `0xefde3c691f226b7d` |
| `compute` | 8 | 8 | 34.519 | 54.334 | 123.077 | 123.077 | 661.49 Mops/s | 15.33 | 1.51x | `0xff` | `0xefde3c691f226b7d` |
| `skew` | 1 | 8 | 209.445 | 212.207 | 214.340 | 214.340 | 443.15 Mops/s | 11.19 | 1.00x | `0x1` | `0x6af822981da6d9f6` |
| `skew` | 2 | 8 | 127.181 | 129.120 | 131.523 | 131.523 | 728.03 Mops/s | 18.38 | 1.64x | `0x3` | `0x6af822981da6d9f6` |
| `skew` | 4 | 8 | 65.064 | 66.328 | 70.300 | 70.300 | 1399.41 Mops/s | 35.33 | 3.16x | `0xf` | `0x6af822981da6d9f6` |
| `skew` | 8 | 8 | 34.970 | 35.807 | 39.186 | 39.186 | 2551.56 Mops/s | 64.42 | 5.76x | `0xff` | `0x6af822981da6d9f6` |
| `pipeline` | 1 | 8 | 5.500 | 5.611 | 6.325 | 6.325 | 2794.72 pipelines/s | 87.34 | 1.00x | `0x1` | `0x80805fbe82324911` |
| `pipeline` | 2 | 8 | 33.404 | 36.359 | 45.000 | 45.000 | 417.98 pipelines/s | 13.06 | 0.15x | `0x3` | `0x80805fbe82324911` |
| `pipeline` | 4 | 8 | 41.158 | 46.882 | 66.740 | 66.740 | 328.19 pipelines/s | 10.26 | 0.12x | `0xf` | `0x80805fbe82324911` |
| `pipeline` | 8 | 8 | 52.434 | 65.996 | 927.708 | 927.708 | 71.86 pipelines/s | 2.25 | 0.03x | `0xff` | `0x80805fbe82324911` |
| `hostio` | 1 | 8 | 20.025 | 22.176 | 25.609 | 25.609 | 2865.76 ops/s | 44.78 | 1.00x | `0x1` | `0x53e7bd1dbb0a6f49` |
| `hostio` | 2 | 8 | 18.508 | 21.652 | 26.589 | 26.589 | 2895.74 ops/s | 45.25 | 1.01x | `0x3` | `0x53e7bd1dbb0a6f49` |
| `hostio` | 4 | 8 | 21.680 | 23.474 | 32.815 | 32.815 | 2483.62 ops/s | 38.81 | 0.87x | `0xf` | `0x53e7bd1dbb0a6f49` |
| `hostio` | 8 | 8 | 18.640 | 21.321 | 26.604 | 26.604 | 2903.40 ops/s | 45.37 | 1.01x | `0xff` | `0x53e7bd1dbb0a6f49` |
| `net` | 1 | 8 | 14.605 | 15.434 | 16.919 | 16.919 | 3942.45 dgrams/s | 7.70 | 1.00x | `0x1` | `0x6d323ed640f25384` |
| `net` | 2 | 8 | 11.003 | 12.585 | 15.352 | 15.352 | 4831.12 dgrams/s | 9.44 | 1.23x | `0x3` | `0x6d323ed640f25384` |
| `net` | 4 | 8 | 8.356 | 9.923 | 13.420 | 13.420 | 6076.50 dgrams/s | 11.87 | 1.54x | `0xf` | `0x6d323ed640f25384` |
| `net` | 8 | 8 | 10.661 | 11.970 | 19.750 | 19.750 | 4924.39 dgrams/s | 9.62 | 1.25x | `0xff` | `0x6d323ed640f25384` |
| `idle-step` | 1 | 8 | 0.082 | 0.086 | 0.219 | 0.219 | 9614.23 steps/s | 0.00 | 1.00x | `0x1` | `0x600d5afecafe0001` |
| `idle-step` | 2 | 8 | 0.049 | 0.050 | 0.055 | 0.055 | 19166.27 steps/s | 0.00 | 1.99x | `0x1` | `0x600d5afecafe0001` |
| `idle-step` | 4 | 8 | 0.093 | 0.094 | 0.099 | 0.099 | 10335.92 steps/s | 0.00 | 1.08x | `0x1` | `0x600d5afecafe0001` |
| `idle-step` | 8 | 8 | 0.053 | 0.054 | 0.062 | 0.062 | 17663.94 steps/s | 0.00 | 1.84x | `0x1` | `0x600d5afecafe0001` |
| `python-boot` | 1 | 5 | 275.038 | 276.312 | 282.856 | 282.856 | 2.88 boots/s | 0.00 | 1.00x | `0x1` | `0x000000000000006e` |
| `python-boot` | 2 | 5 | 330.334 | 333.925 | 350.254 | 350.254 | 2.49 boots/s | 0.00 | 0.86x | `0x3` | `0x000000000000006e` |
| `python-boot` | 4 | 5 | 328.875 | 330.612 | 333.527 | 333.527 | 2.53 boots/s | 0.00 | 0.88x | `0xf` | `0x000000000000006e` |
| `python-boot` | 8 | 5 | 333.578 | 341.846 | 374.573 | 374.573 | 2.42 boots/s | 0.00 | 0.84x | `0xff` | `0x000000000000006e` |

### Host Process CPU & Host Driving Steps

| Suite | vCPUs | User+Sys CPU (ms) | CPU % Wall | Host Steps | Host CBs | Max RSS (KiB) |
|---|---:|---:|---:|---:|---:|---:|
| `compute` | 1 | 0.00 | 0.0% | 8 | 0 | 12348 |
| `compute` | 2 | 0.00 | 0.0% | 8 | 0 | 17608 |
| `compute` | 4 | 0.00 | 0.0% | 8 | 0 | 17748 |
| `compute` | 8 | 0.00 | 0.0% | 8 | 0 | 17960 |
| `skew` | 1 | 0.00 | 0.0% | 8 | 0 | 17960 |
| `skew` | 2 | 31.25 | 3.0% | 8 | 0 | 18460 |
| `skew` | 4 | 15.62 | 2.9% | 8 | 0 | 18496 |
| `skew` | 8 | 46.88 | 15.9% | 8 | 0 | 18496 |
| `pipeline` | 1 | 0.00 | 0.0% | 8 | 0 | 18496 |
| `pipeline` | 2 | 31.25 | 10.2% | 8 | 0 | 18548 |
| `pipeline` | 4 | 31.25 | 8.0% | 8 | 0 | 18596 |
| `pipeline` | 8 | 218.75 | 12.3% | 8 | 0 | 18712 |
| `hostio` | 1 | 62.50 | 35.0% | 16 | 16 | 18712 |
| `hostio` | 2 | 109.38 | 61.9% | 10 | 16 | 18992 |
| `hostio` | 4 | 156.25 | 75.8% | 13 | 16 | 19112 |
| `hostio` | 8 | 171.88 | 97.5% | 8 | 16 | 19308 |
| `net` | 1 | 62.50 | 48.1% | 1058 | 0 | 19308 |
| `net` | 2 | 46.88 | 44.2% | 8 | 0 | 19564 |
| `net` | 4 | 0.00 | 0.0% | 8 | 0 | 19724 |
| `net` | 8 | 62.50 | 60.1% | 8 | 0 | 19912 |
| `idle-step` | 1 | 0.00 | 0.0% | 8 | 0 | 19912 |
| `idle-step` | 2 | 0.00 | 0.0% | 8 | 0 | 19912 |
| `idle-step` | 4 | 0.00 | 0.0% | 8 | 0 | 19912 |
| `idle-step` | 8 | 0.00 | 0.0% | 8 | 0 | 19928 |
| `python-boot` | 1 | 765.62 | 44.2% | 5 | 0 | 85660 |
| `python-boot` | 2 | 734.38 | 36.6% | 5 | 0 | 89544 |
| `python-boot` | 4 | 687.50 | 34.8% | 5 | 0 | 89588 |
| `python-boot` | 8 | 750.00 | 36.3% | 5 | 0 | 89668 |

### Work-Stealing Balance (`skew`)

| vCPUs | Hottest vCPU Work Share | Ideal Balanced Share | Speedup vs 1v | Ideal Work-Stealing Ceiling |
|---:|---:|---:|---:|---:|
| 1 | 100% | 100.0% | 1.00x | 1.00x |
| 2 | 50% | 50.0% | 1.64x | 2.00x |
| 4 | 26% | 25.0% | 3.16x | 4.00x |
| 8 | 13% | 12.5% | 5.76x | 8.00x |

### Cold-Boot Startup Latency

| Suite | vCPUs | Startup (ms) |
|---|---:|---:|
| `idle-step` | 1 | 64.06 |
| `idle-step` | 2 | 68.39 |
| `idle-step` | 4 | 71.72 |
| `idle-step` | 8 | 73.10 |
| `python-boot` | 1 | 276.31 |
| `python-boot` | 2 | 333.92 |
| `python-boot` | 4 | 330.61 |
| `python-boot` | 8 | 341.85 |

### Hyperlight WHP SMP Per-Port Exit, Interrupt, & Dormant-AP Telemetry

| Suite | vCPUs | VM Exits | VirtqNotify | Halt | SendIpi | ParkVcpu | Kick EINTR | Scalar OUT | Signal MSIs | Coalesced IPIs | Dormant AP Epochs |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `compute` | 2 | 68 | 0 | 8 | 37 | 23 | 0 | 0 | 37 | 0 | 0 |
| `compute` | 4 | 147 | 0 | 8 | 71 | 68 | 0 | 0 | 97 | 0 | 0 |
| `compute` | 8 | 307 | 0 | 8 | 157 | 142 | 1 | 0 | 349 | 0 | 0 |
| `skew` | 2 | 134 | 0 | 8 | 90 | 36 | 5 | 0 | 90 | 0 | 0 |
| `skew` | 4 | 284 | 0 | 8 | 194 | 82 | 5 | 0 | 424 | 0 | 0 |
| `skew` | 8 | 581 | 0 | 8 | 397 | 176 | 6 | 0 | 1724 | 15 | 0 |
| `pipeline` | 2 | 2183 | 0 | 8 | 1928 | 247 | 2 | 0 | 1924 | 4 | 0 |
| `pipeline` | 4 | 2884 | 0 | 8 | 2323 | 553 | 6 | 0 | 3598 | 18 | 0 |
| `pipeline` | 8 | 6753 | 0 | 8 | 4163 | 2582 | 4 | 0 | 7316 | 83 | 0 |
| `hostio` | 2 | 1895 | 1389 | 18 | 244 | 244 | 0 | 0 | 244 | 0 | 10 |
| `hostio` | 4 | 2446 | 1409 | 21 | 511 | 505 | 4 | 0 | 511 | 3 | 35 |
| `hostio` | 8 | 2807 | 1330 | 16 | 727 | 734 | 2 | 0 | 749 | 5 | 54 |
| `net` | 2 | 1323 | 1265 | 8 | 26 | 24 | 0 | 0 | 26 | 0 | 0 |
| `net` | 4 | 1373 | 1281 | 8 | 44 | 40 | 0 | 0 | 46 | 0 | 0 |
| `net` | 8 | 1540 | 1307 | 8 | 106 | 119 | 0 | 0 | 142 | 0 | 0 |
| `idle-step` | 2 | 8 | 0 | 8 | 0 | 0 | 0 | 0 | 0 | 0 | 8 |
| `idle-step` | 4 | 8 | 0 | 8 | 0 | 0 | 0 | 0 | 0 | 0 | 24 |
| `idle-step` | 8 | 8 | 0 | 8 | 0 | 0 | 0 | 0 | 0 | 0 | 56 |
| `python-boot` | 2 | 286 | 105 | 10 | 92 | 74 | 0 | 0 | 92 | 0 | 0 |
| `python-boot` | 4 | 315 | 105 | 10 | 97 | 88 | 0 | 0 | 97 | 0 | 0 |
| `python-boot` | 8 | 345 | 105 | 10 | 91 | 104 | 0 | 0 | 91 | 0 | 20 |

### Split-`pipeline` Attribution (`pipeline-exec` vs. `pipeline-pipe` vs. `pipeline`)

| Suite | vCPUs | p50 (ms) | Throughput | Scale vs 1v | User+Sys CPU (ms) | Port VM Exits | SendIpi | ParkVcpu | Signal MSIs | Digest |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---|
| `pipeline-exec` | 1 | 2.103 | 22718.40 execs/s | 1.00x | 15.62 | - | - | - | - | `0xbf7379622a8ac5ed` |
| `pipeline-exec` | 2 | 25.289 | 1865.95 execs/s | 0.08x | 31.25 | 1614 | 1393 | 213 | 1390 | `0xbf7379622a8ac5ed` |
| `pipeline-exec` | 4 | 33.604 | 1378.49 execs/s | 0.06x | 93.75 | 2472 | 1884 | 580 | 3159 | `0xbf7379622a8ac5ed` |
| `pipeline-exec` | 6 | 43.108 | 1062.40 execs/s | 0.05x | 187.50 | 4069 | 2666 | 1395 | 4829 | `0xbf7379622a8ac5ed` |
| `pipeline-exec` | 8 | 43.225 | 1046.97 execs/s | 0.05x | 109.38 | 5245 | 3057 | 2180 | 5599 | `0xbf7379622a8ac5ed` |
| `pipeline-pipe` | 1 | 2.927 | 5418.88 pipelines/s | 1.00x | 0.00 | - | - | - | - | `0x80805fbe82324911` |
| `pipeline-pipe` | 2 | 6.608 | 2253.78 pipelines/s | 0.42x | 15.62 | 304 | 162 | 134 | 162 | `0x80805fbe82324911` |
| `pipeline-pipe` | 4 | 8.599 | 1476.50 pipelines/s | 0.27x | 0.00 | 379 | 207 | 164 | 192 | `0x80805fbe82324911` |
| `pipeline-pipe` | 6 | 27.106 | 582.77 pipelines/s | 0.11x | 31.25 | 849 | 487 | 354 | 452 | `0x80805fbe82324911` |
| `pipeline-pipe` | 8 | 10.590 | 1280.15 pipelines/s | 0.24x | 31.25 | 989 | 527 | 454 | 495 | `0x80805fbe82324911` |
| `pipeline` | 1 | 5.520 | 2880.87 pipelines/s | 1.00x | 0.00 | - | - | - | - | `0x80805fbe82324911` |
| `pipeline` | 2 | 38.249 | 407.41 pipelines/s | 0.14x | 62.50 | 2244 | 1941 | 295 | 1939 | `0x80805fbe82324911` |
| `pipeline` | 4 | 43.407 | 376.34 pipelines/s | 0.13x | 46.88 | 3035 | 2390 | 637 | 3784 | `0x80805fbe82324911` |
| `pipeline` | 6 | 50.484 | 313.11 pipelines/s | 0.11x | 171.88 | 4879 | 3324 | 1547 | 6041 | `0x80805fbe82324911` |
| `pipeline` | 8 | 54.187 | 279.14 pipelines/s | 0.10x | 234.38 | 6835 | 4210 | 2617 | 7925 | `0x80805fbe82324911` |

### Opt-In Diagnostic Suites (`mem`, `futex`, `net-tcp`, `net-tcp-pingpong`, `snapshot-restore`: `c7f08785` vs. `153292cc`)

| Suite | vCPUs | Before p50 (ms) | After p50 (ms) | Speedup | After Throughput | After MiB/s | Host Steps (`Before -> After`) | VirtqNotify (`Before -> After`) | Port VM Exits (`c7f08785 -> 153292cc`) | Digest |
|---|---:|---:|---:|---:|---:|---:|---|---|---|---|
| `mem` | 1 | 31.467 | 31.521 | **1.00x** | 518265.75 pages/s | 2024.48 | 8 -> 8 | - | - | `0xb63c5240547d06cc` |
| `mem` | 2 | 4.922 | 4.488 | **1.10x** | 3394891.29 pages/s | 13261.29 | 8 -> 8 | - | 78 -> 79 (+1.3%) | `0xb63c5240547d06cc` |
| `mem` | 4 | 4.100 | 4.976 | **0.82x** | 1853834.06 pages/s | 7241.54 | 8 -> 8 | - | 184 -> 202 (+9.8%) | `0xb63c5240547d06cc` |
| `mem` | 8 | 26.000 | 58.434 | **0.44x** | 280046.36 pages/s | 1093.93 | 8 -> 8 | - | 349 -> 345 (-1.1%) | `0xb63c5240547d06cc` |
| `futex` | 1 | 0.177 | 0.161 | **1.10x** | 3061514.31 ops/s | 0.00 | 8 -> 8 | - | - | `0x15cae58d05e95fde` |
| `futex` | 2 | 4.178 | 2.642 | **1.58x** | 82082.52 ops/s | 0.00 | 8 -> 8 | - | 1274 -> 602 (-52.7%) | `0x15cae58d05e95fde` |
| `futex` | 4 | 96.455 | 102.239 | **0.94x** | 4980.00 ops/s | 0.00 | 8 -> 8 | - | 11823 -> 11790 (-0.3%) | `0x15cae58d05e95fde` |
| `futex` | 8 | 107.406 | 114.654 | **0.94x** | 4504.89 ops/s | 0.00 | 8 -> 8 | - | 13988 -> 14024 (+0.3%) | `0x15cae58d05e95fde` |
| `net-tcp` | 1 | 5.644 | 5.749 | **0.98x** | 43968.03 frames/s | 85.88 | 167 -> 168 | - | - | `0x5c7811fa3f1f9a43` |
| `net-tcp` | 2 | 14.466 | 21.767 | **0.66x** | 12098.73 frames/s | 23.63 | 39 -> 34 | 830 -> 1054 (+27.0%) | 1105 -> 1303 (+17.9%) | `0x5c7811fa3f1f9a43` |
| `net-tcp` | 4 | 17.420 | 19.495 | **0.89x** | 11308.98 frames/s | 22.09 | 11 -> 22 | 1579 -> 1041 (-34.1%) | 1946 -> 1410 (-27.5%) | `0x5c7811fa3f1f9a43` |
| `net-tcp` | 8 | 19.385 | 20.672 | **0.94x** | 9970.56 frames/s | 19.47 | 11 -> 13 | 2044 -> 1786 (-12.6%) | 2584 -> 2344 (-9.3%) | `0x5c7811fa3f1f9a43` |
| `net-tcp-pingpong` | 1 | 54.228 | 48.824 | **1.11x** | 4892.71 frames/s | 9.56 | 2095 -> 2094 | - | - | `0x5c7811fa3f1f9a43` |
| `net-tcp-pingpong` | 2 | 76.888 | 62.665 | **1.23x** | 3956.67 frames/s | 7.73 | 136 -> 51 | 2242 -> 2158 (-3.7%) | 4779 -> 4382 (-8.3%) | `0x5c7811fa3f1f9a43` |
| `net-tcp-pingpong` | 4 | 53.959 | 46.277 | **1.17x** | 5289.10 frames/s | 10.33 | 93 -> 61 | 2445 -> 2187 (-10.6%) | 5829 -> 5348 (-8.3%) | `0x5c7811fa3f1f9a43` |
| `net-tcp-pingpong` | 8 | 55.841 | 61.806 | **0.90x** | 4061.76 frames/s | 7.93 | 79 -> 37 | 2669 -> 2557 (-4.2%) | 7342 -> 7192 (-2.0%) | `0x5c7811fa3f1f9a43` |
| `snapshot-restore` | 1 | 13.056 | 14.554 | **0.90x** | 38.36 restores/s | 0.00 | 8 -> 8 | - | - | `0x600d5afecafe0001` |
