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
| `devigned/hyperlight-unikraft` | `c7f08785320d9fc28dee4314df007b58009cb6b8` |
| `devigned/hyperlight` | `96eced2d47ebf8904e1bcb3121536b0b4efb8407` |
| `devigned/unikraft` | `99dd4295300daddb532731d89119027178332496` |
| `devigned/app-elfloader` | `3882accb0891d2afbe7a700eb5c12d41712f961c` |
| `elfloader_hyperlight-x86_64` | `67bb310f…` (`1,109,976` B) |
| `smp_showcase_guest-x86_64` | `c20200e9…` (`74,232` B, static-PIE `#![no_std]`) |

## Architectural Properties on Windows WHP

1. **Shared Per-Partition Surrogate Mapping & Lazy `68 KiB` `HostSockRing` TCP Rings:**
   Multi-VP WHP partitions (`WHvPartitionPropertyCodeProcessorCount = N`,
   `WHvX64LocalApicEmulationModeXApic`) share one `hyperlight_surrogate.exe`
   view across all `N` VPs and expose `UserScratchHandle` over user scratch for
   `HostSockRing` (`SNAPSHOT_CONTRACT = 18`). On `net-tcp` (`256 × 1,024`-byte
   pipelined TCP frames/iter), `c7f08785` speeds up `1, 2, 4, 8` vCPUs by
   **`9.44x / 2.36x / 2.32x / 1.56x`**
   relative to `ada50833` (`6.177 / 24.300 / 21.690 / 20.754 ms`),
   cutting per-port `VirtqNotify` exits **`-83.1% / -75.2% / -62.0%`**
   on `2 / 4 / 8` vCPUs (`5,805 -> 979`, `5,724 -> 1,421`, `5,244 -> 1,993`) and
   `1`-vCPU `Host Steps` `-96.0%` (`4,144 -> 167`).
2. **Scoped `2 MiB` Anonymous THP, VMA Recycle Cache, & Lazy `owner->cpumask` Shrink:**
   On `mem` (`64 MiB` `>= 8 MiB`/worker `mmap` + touch + `munmap`), `2, 4, 8`
   vCPUs speed up **`5.90x / 9.35x / 2.28x`**
   relative to `ada50833` (`5.329 / 4.296 / 21.160 ms`,
   peaking at **`12834.78 MiB/s`** at `4` vCPUs). Combined
   with the `4..64 KiB` VMA recycle cache and lazy `owner->cpumask` shrink,
   `pipeline` reaches `5.799 / 27.241 / 37.625 / 50.047 ms`
   (`2`v `1.18x` and `4`v `1.07x` faster than `ada50833`, cutting `VM Exits`
   `-12.4% / -7.5%`; in the split control, `pipeline-pipe` reaches `4.135 ms` at
   `4`v and `9.222 ms` at `6`v — `1.47x / 1.51x` faster than `ada50833`).
3. **Compute, Work Stealing, `hostio`, `net`, & Dormant-AP Elision:**
   Across `4` physical Xeon cores (`8` SMT threads), `compute` reaches
   `99.156 / 58.569 / 31.198 / 20.775 ms`
   (`1.70x / 2.83x / 3.65x`,
   `8`v `1.46x` faster than `ada50833`) and `skew` scales
   `1.67x / 3.23x / 5.49x`
   (`2363.17 Mops/s`, `50% / 26% / 13%` hottest share).
   `hostio` runs in `22.849 / 22.152 / 23.255 / 26.757 ms`,
   UDP `net` scales positively across `2, 4, 8` vCPUs (`1.25x / 1.38x / 1.20x`,
   `0x1 / 0x3 / 0xf / 0xff` CPU participation), and `idle-step` holds `8` VM
   exits (`0.053–0.105 ms` p50).
4. **Root-Partition `GetProcessTimes` & `PeakWorkingSetSize` Telemetry:**
   Under Hyper-V's Type-1 architecture, Win32 `GetProcessTimes` counts `15.625 ms`
   root-partition ticks and excludes uninterrupted child-partition VP time inside
   `HvCallDispatchVp` (`0.0–7.1%` on `compute`, vs.
   `17.2–110.8%` on `hostio`), while
   `K32GetProcessMemoryInfo` reports private `PeakWorkingSetSize`
   (`13,544–25,116 KiB` native; `90,840–94,844 KiB` `python-boot`).
5. **Lazy Surrogate Pool, SLAT Pre-Population, Cold Boot, & `1`-vCPU `Snapshot`:**
   Native `idle-step` VMs boot in `69.11–75.97 ms`,
   `68.1 MiB` CPython `python-boot` runs in `286.90 ms` (`1`v) and
   `340.50–347.65 ms` (`2, 4, 8`v), and `1`-vCPU
   `snapshot-restore` captures in `1.680 ms`
   and cold-restores in `12.951 ms`.
   Stopped-machine 2-VM `PausedMachine` live move (`--suite move`) remains Linux KVM-only.

---

## Measured Suite Results (`c7f08785` + `96eced2d` + `99dd4295` + `3882accb`)

### Latency, Throughput, and Multi-vCPU Scaling

| Suite | vCPUs | Iters | min (ms) | p50 (ms) | p95 (ms) | p99 (ms) | Throughput | MiB/s | Scale vs 1v | CPUs | Digest |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---|---|
| `compute` | 1 | 8 | 97.660 | 99.156 | 107.297 | 107.297 | 431.12 Mops/s | 9.99 | 1.00x | `0x1` | `0xefde3c691f226b7d` |
| `compute` | 2 | 8 | 57.063 | 58.569 | 60.821 | 60.821 | 733.27 Mops/s | 16.99 | 1.70x | `0x3` | `0xefde3c691f226b7d` |
| `compute` | 4 | 8 | 30.445 | 31.198 | 49.793 | 49.793 | 1220.68 Mops/s | 28.29 | 2.83x | `0xf` | `0xefde3c691f226b7d` |
| `compute` | 8 | 8 | 17.545 | 20.775 | 71.304 | 71.304 | 1574.01 Mops/s | 36.47 | 3.65x | `0xff` | `0xefde3c691f226b7d` |
| `skew` | 1 | 8 | 213.835 | 216.880 | 228.634 | 228.634 | 430.40 Mops/s | 10.87 | 1.00x | `0x1` | `0x6af822981da6d9f6` |
| `skew` | 2 | 8 | 127.746 | 129.394 | 133.925 | 133.925 | 720.82 Mops/s | 18.20 | 1.67x | `0x3` | `0x6af822981da6d9f6` |
| `skew` | 4 | 8 | 66.030 | 67.018 | 69.790 | 69.790 | 1389.88 Mops/s | 35.09 | 3.23x | `0xf` | `0x6af822981da6d9f6` |
| `skew` | 8 | 8 | 35.458 | 36.004 | 47.402 | 47.402 | 2363.17 Mops/s | 59.66 | 5.49x | `0xff` | `0x6af822981da6d9f6` |
| `pipeline` | 1 | 8 | 5.612 | 5.799 | 6.105 | 6.105 | 2751.23 pipelines/s | 85.98 | 1.00x | `0x1` | `0x80805fbe82324911` |
| `pipeline` | 2 | 8 | 23.175 | 27.241 | 28.603 | 28.603 | 596.61 pipelines/s | 18.64 | 0.22x | `0x3` | `0x80805fbe82324911` |
| `pipeline` | 4 | 8 | 34.929 | 37.625 | 46.306 | 46.306 | 401.61 pipelines/s | 12.55 | 0.15x | `0xf` | `0x80805fbe82324911` |
| `pipeline` | 8 | 8 | 41.368 | 50.047 | 295.067 | 295.067 | 198.45 pipelines/s | 6.20 | 0.07x | `0xff` | `0x80805fbe82324911` |
| `hostio` | 1 | 8 | 20.241 | 22.849 | 24.058 | 24.058 | 2825.65 ops/s | 44.15 | 1.00x | `0x1` | `0x53e7bd1dbb0a6f49` |
| `hostio` | 2 | 8 | 18.501 | 22.152 | 27.185 | 27.185 | 2829.73 ops/s | 44.21 | 1.00x | `0x3` | `0x53e7bd1dbb0a6f49` |
| `hostio` | 4 | 8 | 20.904 | 23.255 | 29.814 | 29.814 | 2594.39 ops/s | 40.54 | 0.92x | `0xf` | `0x53e7bd1dbb0a6f49` |
| `hostio` | 8 | 8 | 23.017 | 26.757 | 32.093 | 32.093 | 2363.93 ops/s | 36.94 | 0.84x | `0xff` | `0x53e7bd1dbb0a6f49` |
| `net` | 1 | 8 | 11.724 | 15.218 | 18.983 | 18.983 | 3902.51 dgrams/s | 7.62 | 1.00x | `0x1` | `0x6d323ed640f25384` |
| `net` | 2 | 8 | 9.807 | 12.491 | 16.513 | 16.513 | 4867.30 dgrams/s | 9.51 | 1.25x | `0x3` | `0x6d323ed640f25384` |
| `net` | 4 | 8 | 8.952 | 11.488 | 14.327 | 14.327 | 5399.66 dgrams/s | 10.55 | 1.38x | `0xf` | `0x6d323ed640f25384` |
| `net` | 8 | 8 | 10.254 | 12.382 | 22.937 | 22.937 | 4701.75 dgrams/s | 9.18 | 1.20x | `0xff` | `0x6d323ed640f25384` |
| `idle-step` | 1 | 8 | 0.082 | 0.083 | 0.091 | 0.091 | 11663.51 steps/s | 0.00 | 1.00x | `0x1` | `0x600d5afecafe0001` |
| `idle-step` | 2 | 8 | 0.098 | 0.105 | 0.152 | 0.152 | 8461.13 steps/s | 0.00 | 0.73x | `0x1` | `0x600d5afecafe0001` |
| `idle-step` | 4 | 8 | 0.052 | 0.053 | 0.063 | 0.063 | 17861.13 steps/s | 0.00 | 1.53x | `0x1` | `0x600d5afecafe0001` |
| `idle-step` | 8 | 8 | 0.056 | 0.057 | 0.093 | 0.093 | 15381.66 steps/s | 0.00 | 1.32x | `0x1` | `0x600d5afecafe0001` |
| `python-boot` | 1 | 5 | 285.626 | 286.898 | 290.471 | 290.471 | 2.74 boots/s | 0.00 | 1.00x | `0x1` | `0x000000000000006e` |
| `python-boot` | 2 | 5 | 339.221 | 340.498 | 353.582 | 353.582 | 2.40 boots/s | 0.00 | 0.87x | `0x3` | `0x000000000000006e` |
| `python-boot` | 4 | 5 | 339.589 | 341.961 | 342.827 | 342.827 | 2.41 boots/s | 0.00 | 0.88x | `0xf` | `0x000000000000006e` |
| `python-boot` | 8 | 5 | 343.467 | 347.648 | 352.481 | 352.481 | 2.35 boots/s | 0.00 | 0.86x | `0xff` | `0x000000000000006e` |

### Host Process CPU & Host Driving Steps

| Suite | vCPUs | User+Sys CPU (ms) | CPU % Wall | Host Steps | Host CBs | Max RSS (KiB) |
|---|---:|---:|---:|---:|---:|---:|
| `compute` | 1 | 0.00 | 0.0% | 8 | 0 | 13544 |
| `compute` | 2 | 0.00 | 0.0% | 8 | 0 | 17784 |
| `compute` | 4 | 15.62 | 5.5% | 8 | 0 | 17972 |
| `compute` | 8 | 15.62 | 7.1% | 8 | 0 | 18232 |
| `skew` | 1 | 0.00 | 0.0% | 8 | 0 | 18788 |
| `skew` | 2 | 0.00 | 0.0% | 8 | 0 | 23656 |
| `skew` | 4 | 15.62 | 2.9% | 8 | 0 | 23704 |
| `skew` | 8 | 0.00 | 0.0% | 8 | 0 | 23940 |
| `pipeline` | 1 | 0.00 | 0.0% | 8 | 0 | 23940 |
| `pipeline` | 2 | 31.25 | 14.6% | 8 | 0 | 24400 |
| `pipeline` | 4 | 31.25 | 9.8% | 8 | 0 | 24440 |
| `pipeline` | 8 | 218.75 | 33.9% | 8 | 0 | 24520 |
| `hostio` | 1 | 31.25 | 17.2% | 16 | 16 | 24520 |
| `hostio` | 2 | 109.38 | 60.4% | 14 | 16 | 24520 |
| `hostio` | 4 | 218.75 | 110.8% | 13 | 16 | 24520 |
| `hostio` | 8 | 125.00 | 57.7% | 10 | 16 | 24908 |
| `net` | 1 | 62.50 | 47.6% | 1060 | 0 | 24908 |
| `net` | 2 | 46.88 | 44.6% | 8 | 0 | 24908 |
| `net` | 4 | 46.88 | 49.4% | 8 | 0 | 24964 |
| `net` | 8 | 62.50 | 57.4% | 8 | 0 | 25116 |
| `idle-step` | 1 | 0.00 | 0.0% | 8 | 0 | 25116 |
| `idle-step` | 2 | 0.00 | 0.0% | 8 | 0 | 25116 |
| `idle-step` | 4 | 0.00 | 0.0% | 8 | 0 | 25116 |
| `idle-step` | 8 | 0.00 | 0.0% | 8 | 0 | 25116 |
| `python-boot` | 1 | 843.75 | 46.2% | 5 | 0 | 90840 |
| `python-boot` | 2 | 781.25 | 37.4% | 5 | 0 | 94720 |
| `python-boot` | 4 | 796.88 | 38.4% | 5 | 0 | 94764 |
| `python-boot` | 8 | 843.75 | 39.7% | 5 | 0 | 94844 |

### Work-Stealing Balance (`skew`)

| vCPUs | Hottest vCPU Work Share | Ideal Balanced Share | Speedup vs 1v | Ideal Work-Stealing Ceiling |
|---:|---:|---:|---:|---:|
| 1 | 100% | 100.0% | 1.00x | 1.00x |
| 2 | 50% | 50.0% | 1.67x | 2.00x |
| 4 | 26% | 25.0% | 3.23x | 4.00x |
| 8 | 13% | 12.5% | 5.49x | 8.00x |

### Cold-Boot Startup Latency

| Suite | vCPUs | Startup (ms) |
|---|---:|---:|
| `idle-step` | 1 | 69.11 |
| `idle-step` | 2 | 72.68 |
| `idle-step` | 4 | 72.95 |
| `idle-step` | 8 | 75.97 |
| `python-boot` | 1 | 286.90 |
| `python-boot` | 2 | 340.50 |
| `python-boot` | 4 | 341.96 |
| `python-boot` | 8 | 347.65 |

### Hyperlight WHP SMP Per-Port Exit, Interrupt, & Dormant-AP Telemetry

| Suite | vCPUs | VM Exits | VirtqNotify | Halt | SendIpi | ParkVcpu | Kick EINTR | Scalar OUT | Signal MSIs | Coalesced IPIs | Dormant AP Epochs |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `compute` | 2 | 60 | 0 | 8 | 32 | 20 | 0 | 0 | 32 | 0 | 0 |
| `compute` | 4 | 145 | 0 | 8 | 75 | 62 | 2 | 0 | 99 | 2 | 0 |
| `compute` | 8 | 271 | 0 | 8 | 136 | 127 | 0 | 0 | 306 | 2 | 0 |
| `skew` | 2 | 137 | 0 | 8 | 94 | 35 | 2 | 0 | 92 | 2 | 0 |
| `skew` | 4 | 269 | 0 | 8 | 188 | 73 | 5 | 0 | 421 | 0 | 0 |
| `skew` | 8 | 578 | 0 | 8 | 374 | 196 | 8 | 0 | 1648 | 0 | 0 |
| `pipeline` | 2 | 1385 | 0 | 8 | 1171 | 206 | 2 | 0 | 1171 | 0 | 0 |
| `pipeline` | 4 | 2134 | 0 | 8 | 1639 | 487 | 3 | 0 | 2476 | 22 | 0 |
| `pipeline` | 8 | 5411 | 0 | 8 | 3299 | 2104 | 3 | 0 | 4988 | 93 | 0 |
| `hostio` | 2 | 1829 | 1445 | 22 | 182 | 180 | 0 | 0 | 182 | 0 | 14 |
| `hostio` | 4 | 2385 | 1415 | 21 | 480 | 469 | 1 | 0 | 479 | 4 | 37 |
| `hostio` | 8 | 2832 | 1328 | 18 | 739 | 747 | 3 | 0 | 768 | 2 | 68 |
| `net` | 2 | 1257 | 1222 | 8 | 14 | 13 | 0 | 0 | 14 | 0 | 0 |
| `net` | 4 | 1356 | 1261 | 8 | 43 | 44 | 0 | 0 | 49 | 0 | 0 |
| `net` | 8 | 1550 | 1307 | 8 | 116 | 119 | 0 | 0 | 151 | 0 | 0 |
| `idle-step` | 2 | 8 | 0 | 8 | 0 | 0 | 0 | 0 | 0 | 0 | 8 |
| `idle-step` | 4 | 8 | 0 | 8 | 0 | 0 | 0 | 0 | 0 | 0 | 24 |
| `idle-step` | 8 | 8 | 0 | 8 | 0 | 0 | 0 | 0 | 0 | 0 | 56 |
| `python-boot` | 2 | 277 | 105 | 10 | 87 | 70 | 0 | 0 | 87 | 0 | 0 |
| `python-boot` | 4 | 303 | 105 | 10 | 91 | 82 | 0 | 0 | 91 | 0 | 0 |
| `python-boot` | 8 | 366 | 105 | 10 | 103 | 113 | 0 | 0 | 103 | 0 | 20 |

### Split-`pipeline` Attribution (`pipeline-exec` vs. `pipeline-pipe` vs. `pipeline`)

| Suite | vCPUs | p50 (ms) | Throughput | Scale vs 1v | User+Sys CPU (ms) | Port VM Exits | SendIpi | ParkVcpu | Signal MSIs | Digest |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---|
| `pipeline-exec` | 1 | 2.058 | 23061.95 execs/s | 1.00x | 0.00 | - | - | - | - | `0xbf7379622a8ac5ed` |
| `pipeline-exec` | 2 | 19.875 | 2317.72 execs/s | 0.10x | 31.25 | 927 | 710 | 209 | 710 | `0xbf7379622a8ac5ed` |
| `pipeline-exec` | 4 | 28.422 | 1510.95 execs/s | 0.07x | 31.25 | 1769 | 1265 | 496 | 1806 | `0xbf7379622a8ac5ed` |
| `pipeline-exec` | 6 | 33.602 | 1371.77 execs/s | 0.06x | 140.62 | 3054 | 1906 | 1140 | 2658 | `0xbf7379622a8ac5ed` |
| `pipeline-exec` | 8 | 32.865 | 1475.22 execs/s | 0.06x | 125.00 | 3702 | 2106 | 1588 | 2990 | `0xbf7379622a8ac5ed` |
| `pipeline-pipe` | 1 | 3.006 | 4913.34 pipelines/s | 1.00x | 0.00 | - | - | - | - | `0x80805fbe82324911` |
| `pipeline-pipe` | 2 | 6.662 | 1973.08 pipelines/s | 0.40x | 0.00 | 285 | 156 | 121 | 156 | `0x80805fbe82324911` |
| `pipeline-pipe` | 4 | 4.135 | 2721.16 pipelines/s | 0.55x | 0.00 | 375 | 208 | 159 | 199 | `0x80805fbe82324911` |
| `pipeline-pipe` | 6 | 9.222 | 1573.78 pipelines/s | 0.32x | 15.62 | 791 | 441 | 342 | 401 | `0x80805fbe82324911` |
| `pipeline-pipe` | 8 | 24.569 | 607.92 pipelines/s | 0.12x | 46.88 | 973 | 510 | 455 | 493 | `0x80805fbe82324911` |
| `pipeline` | 1 | 5.791 | 2753.04 pipelines/s | 1.00x | 0.00 | - | - | - | - | `0x80805fbe82324911` |
| `pipeline` | 2 | 31.119 | 494.90 pipelines/s | 0.18x | 15.62 | 1482 | 1242 | 232 | 1241 | `0x80805fbe82324911` |
| `pipeline` | 4 | 33.143 | 475.29 pipelines/s | 0.17x | 46.88 | 2101 | 1581 | 512 | 2449 | `0x80805fbe82324911` |
| `pipeline` | 6 | 38.681 | 383.34 pipelines/s | 0.14x | 125.00 | 3979 | 2637 | 1334 | 4107 | `0x80805fbe82324911` |
| `pipeline` | 8 | 43.497 | 334.80 pipelines/s | 0.12x | 187.50 | 5493 | 3306 | 2179 | 5146 | `0x80805fbe82324911` |

### Opt-In Diagnostic Suites (`mem`, `futex`, `net-tcp`, `snapshot-restore`: `ada50833` vs. `c7f08785`)

| Suite | vCPUs | Before p50 (ms) | After p50 (ms) | Speedup | After Throughput | After MiB/s | Host Steps (`Before -> After`) | VirtqNotify (`Before -> After`) | Port VM Exits (`ada50833 -> c7f08785`) | Digest |
|---|---:|---:|---:|---:|---:|---:|---|---|---|---|
| `mem` | 1 | 33.118 | 32.952 | **1.01x** | 491522.52 pages/s | 1920.01 | 8 -> 8 | - | - | `0xb63c5240547d06cc` |
| `mem` | 2 | 31.431 | 5.329 | **5.90x** | 2926870.66 pages/s | 11433.09 | 8 -> 8 | - | 69 -> 75 (+8.7%) | `0xb63c5240547d06cc` |
| `mem` | 4 | 40.168 | 4.296 | **9.35x** | 3285704.26 pages/s | 12834.78 | 8 -> 8 | - | 193 -> 178 (-7.8%) | `0xb63c5240547d06cc` |
| `mem` | 8 | 48.183 | 21.160 | **2.28x** | 780933.76 pages/s | 3050.52 | 8 -> 8 | - | 366 -> 356 (-2.7%) | `0xb63c5240547d06cc` |
| `futex` | 1 | 0.187 | 0.134 | **1.40x** | 3698753.84 ops/s | 0.00 | 8 -> 8 | - | - | `0x15cae58d05e95fde` |
| `futex` | 2 | 2.330 | 1.932 | **1.21x** | 54135.71 ops/s | 0.00 | 8 -> 8 | - | 558 -> 919 (+64.7%) | `0x15cae58d05e95fde` |
| `futex` | 4 | 104.450 | 104.374 | **1.00x** | 5070.00 ops/s | 0.00 | 8 -> 8 | - | 11784 -> 11416 (-3.1%) | `0x15cae58d05e95fde` |
| `futex` | 8 | 117.605 | 122.055 | **0.96x** | 3961.02 ops/s | 0.00 | 8 -> 8 | - | 13873 -> 13798 (-0.5%) | `0x15cae58d05e95fde` |
| `net-tcp` | 1 | 58.334 | 6.177 | **9.44x** | 41710.03 frames/s | 81.46 | 4144 -> 167 | - | - | `0x5c7811fa3f1f9a43` |
| `net-tcp` | 2 | 57.335 | 24.300 | **2.36x** | 8455.99 frames/s | 16.52 | 8 -> 31 | 5805 -> 979 (-83.1%) | 5846 -> 1292 (-77.9%) | `0x5c7811fa3f1f9a43` |
| `net-tcp` | 4 | 50.319 | 21.690 | **2.32x** | 10081.93 frames/s | 19.69 | 8 -> 12 | 5724 -> 1421 (-75.2%) | 5865 -> 1800 (-69.3%) | `0x5c7811fa3f1f9a43` |
| `net-tcp` | 8 | 32.320 | 20.754 | **1.56x** | 11585.62 frames/s | 22.63 | 8 -> 14 | 5244 -> 1993 (-62.0%) | 5528 -> 2561 (-53.7%) | `0x5c7811fa3f1f9a43` |
| `snapshot-restore` | 1 | 13.256 | 13.729 | **0.97x** | 49.03 restores/s | 0.00 | 8 -> 8 | - | - | `0x600d5afecafe0001` |
