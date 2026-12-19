# macOS Apple Silicon HVF Multi-vCPU Benchmark Report

Measured end-to-end multi-vCPU performance across `1, 2, 4, 8` vCPUs on macOS
Apple Silicon `Hypervisor.framework` (`HVF`), paired with
[`benchmarks/kvm-smp-report.md`](kvm-smp-report.md),
[`benchmarks/mshv-smp-report.md`](mshv-smp-report.md),
[`benchmarks/windows-whp-smp-report.md`](windows-whp-smp-report.md), and
[`benchmarks/cross-platform-smp-comparison.md`](cross-platform-smp-comparison.md).

## Testbed and Dependency Tuples

- **Host OS / Kernel:** `macos` / `aarch64` (`Darwin 27.2.0`)
- **Processor:** `Apple M1 Max` (`10` physical cores: `8` performance + `2` efficiency)
- **Compiler:** `rustc 1.100.1` (`--release --features hvf-smp`)
- **CPython Initrd (`linux/arm64`):** `python-conformance.cpio` (`73,684,480` B / `70.3 MiB`, SHA-256 `bfc633044076e0f03398872fcc705215539ee0b0b1b4d1a79345f30147f5f95d`)

| Component | Revision / Artifact |
|---|---|
| `devigned/hyperlight-unikraft` | `c7f08785320d9fc28dee4314df007b58009cb6b8` |
| `devigned/hyperlight` | `96eced2d47ebf8904e1bcb3121536b0b4efb8407` |
| `devigned/unikraft` | `99dd4295300daddb532731d89119027178332496` |
| `devigned/app-elfloader` | `3882accb0891d2afbe7a700eb5c12d41712f961c` |
| `elfloader_hyperlight-arm64` | `29922b81…` (`1,272,824` B) |
| `smp_showcase_guest-aarch64` | `6dde51e2…` (`71,480` B, static-PIE `#![no_std]`) |

## Architectural Properties on Apple Silicon HVF

1. **Lazy `68 KiB` `HostSockRing` Scratch TCP Stream Rings (`SNAPSHOT_CONTRACT = 18`):**
   Connected `SOCK_STREAM` TCP sockets bind a `68 KiB` (`17`-page) user-scratch
   ring (`32 KiB` RX + `32 KiB` TX) with `SeqCst` Dekker wakeups and software
   SGI `0xf4` completion delivery. On `net-tcp` (`256 × 1,024`-byte pipelined
   TCP frames/iter), `c7f08785` speeds up `1, 2, 4, 8` vCPUs by
   **`5.87x / 2.21x / 1.82x / 1.25x`**
   relative to `ada50833` (`2.849 / 2.655 / 2.446 / 3.142 ms`,
   peaking at **`103077.95 frames/s` (`201.32 MiB/s`)** at `4` vCPUs),
   cutting per-port `VirtqNotify` exits **`-91.0% / -83.2% / -70.5%`**
   on `2 / 4 / 8` vCPUs (`5,102 -> 459`, `4,985 -> 837`, `5,000 -> 1,477`),
   `1`-vCPU `Host Steps` `-93.5%` (`4,160 -> 269`), and host CPU `-28.7%` to
   `-84.5%`.
2. **Scoped `2 MiB` Anonymous THP (`63.9 GiB/s` at `8`v) & `4..64 KiB` VMA Recycle Cache:**
   On `mem` (`64 MiB` `>= 8 MiB`/worker `mmap` + touch + `munmap`), `2, 4, 8`
   vCPUs speed up **`20.10x / 33.26x / 38.10x`**
   relative to `ada50833` (`1.605 / 1.065 / 0.989 ms`,
   scaling to **`63909.79 MiB/s`** at `8` vCPUs) and cut
   host CPU `-95.1%` to `-98.0%`, while `1`-vCPU preserves `4 KiB` faults
   (`31.370 ms`) and `snapshot-restore` captures in
   `0.386 ms`
   and cold-restores in `0.696 ms`.
3. **Hardware TLB Broadcast (`tlbi vmalle1is`), Lazy `owner->cpumask` Shrink, & Positive `8`-vCPU `pipeline` Scaling:**
   Combining hardware inner-shareable TLB invalidations (`0` IPIs), per-CPU TLB
   flush generation tracking, `4..64 KiB` VMA recycling with deferred zombie
   VMA free, zero-lock syscall-exit signals, and spinlock `pipe.c` rings speeds
   up `8`-vCPU `pipeline` in `--suite all` by **`1.45x`**
   relative to `ada50833` (`5.850 -> 4.043 ms`,
   host CPU `-35.4%`), achieving **positive multi-vCPU `pipeline` scaling across
   all vCPU counts (`1.11x / 1.34x / 1.06x`
   at `2 / 4 / 8`v, `4885.88 pipelines/s` at `4`v;
   `11212.78 pipelines/s` / `350.40 MiB/s`
   on `4`v `pipeline-pipe`)**.
4. **Persistent `ApPool`, Dormant-AP Elision, `hostio`, `net`, & Compute Scaling:**
   Quiescent `idle-step` holds `8` VM exits (`1.0` exit/step) at `0.008 ms`
   (`1`v) and `0.016–0.019 ms` (`2, 4, 8`v),
   with `2.83 ms` (`1`v) and `5.90–6.06 ms`
   (`2, 4, 8`v) native VM startup. `hostio` scales `1.68x / 2.57x / 1.98x`
   (peaking at **`40496.72 ops/s` / `632.76 MiB/s`** at `4`v),
   UDP `net` scales monotonically `1.58x / 2.03x / 2.39x`
   (`14645.66 dgrams/s` at `8`v, `0x1 / 0x3 / 0xf / 0xff` CPU masks),
   `compute` reaches `6.04x` (`2888.63 Mops/s`),
   and `skew` reaches `6.97x` (`3360.83 Mops/s`,
   `50% / 26% / 13%` hottest share).
5. **`SealedHvfSmpInitrd` `2 MiB`-Aligned Cold Boot & Single-VM Process Constraint:**
   `2 MiB` GPA-modulo aligned pre-sealed initrd buffers map directly into
   `hv_vm_map`, booting the `70.3 MiB` `linux/arm64` CPython 3.12 image and
   running its 4-thread workload in `113.23 ms` (`1`v) and
   `132.07–136.98 ms` (`2, 4, 8`v). Because
   Apple's `Hypervisor.framework` permits at most one `hv_vm` per host process,
   2-VM stopped-machine live move (`--suite move`) remains Linux `x86_64` KVM-only.

---

## Measured Suite Results (`c7f08785` + `96eced2d` + `99dd4295` + `3882accb`)

### Latency, Throughput, and Multi-vCPU Scaling

| Suite | vCPUs | Iters | min (ms) | p50 (ms) | p95 (ms) | p99 (ms) | Throughput | MiB/s | Scale vs 1v | CPUs | Digest |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---|---|
| `compute` | 1 | 8 | 89.695 | 90.080 | 91.096 | 91.096 | 478.08 Mops/s | 11.08 | 1.00x | `0x1` | `0xefde3c691f226b7d` |
| `compute` | 2 | 8 | 47.248 | 47.847 | 49.269 | 49.269 | 897.00 Mops/s | 20.78 | 1.88x | `0x3` | `0xefde3c691f226b7d` |
| `compute` | 4 | 8 | 23.980 | 24.693 | 25.017 | 25.017 | 1751.15 Mops/s | 40.58 | 3.66x | `0xf` | `0xefde3c691f226b7d` |
| `compute` | 8 | 8 | 14.119 | 14.788 | 16.721 | 16.721 | 2888.63 Mops/s | 66.93 | 6.04x | `0xff` | `0xefde3c691f226b7d` |
| `skew` | 1 | 8 | 194.554 | 194.925 | 195.405 | 195.405 | 482.42 Mops/s | 12.18 | 1.00x | `0x1` | `0x6af822981da6d9f6` |
| `skew` | 2 | 8 | 103.593 | 103.760 | 104.174 | 104.174 | 905.50 Mops/s | 22.86 | 1.88x | `0x3` | `0x6af822981da6d9f6` |
| `skew` | 4 | 8 | 52.827 | 53.618 | 54.123 | 54.123 | 1754.99 Mops/s | 44.31 | 3.64x | `0xf` | `0x6af822981da6d9f6` |
| `skew` | 8 | 8 | 27.328 | 27.671 | 29.298 | 29.298 | 3360.83 Mops/s | 84.85 | 6.97x | `0xff` | `0x6af822981da6d9f6` |
| `pipeline` | 1 | 8 | 4.111 | 4.315 | 4.834 | 4.834 | 3637.79 pipelines/s | 113.68 | 1.00x | `0x1` | `0x80805fbe82324911` |
| `pipeline` | 2 | 8 | 3.619 | 3.869 | 4.851 | 4.851 | 4039.38 pipelines/s | 126.23 | 1.11x | `0x3` | `0x80805fbe82324911` |
| `pipeline` | 4 | 8 | 2.902 | 3.037 | 4.028 | 4.028 | 4885.88 pipelines/s | 152.68 | 1.34x | `0xf` | `0x80805fbe82324911` |
| `pipeline` | 8 | 8 | 3.836 | 4.043 | 4.698 | 4.698 | 3866.99 pipelines/s | 120.84 | 1.06x | `0xff` | `0x80805fbe82324911` |
| `hostio` | 1 | 8 | 3.929 | 4.051 | 4.150 | 4.150 | 15785.96 ops/s | 246.66 | 1.00x | `0x1` | `0x53e7bd1dbb0a6f49` |
| `hostio` | 2 | 8 | 2.279 | 2.340 | 2.817 | 2.817 | 26590.03 ops/s | 415.47 | 1.68x | `0x3` | `0x53e7bd1dbb0a6f49` |
| `hostio` | 4 | 8 | 1.414 | 1.526 | 1.962 | 1.962 | 40496.72 ops/s | 632.76 | 2.57x | `0xf` | `0x53e7bd1dbb0a6f49` |
| `hostio` | 8 | 8 | 1.888 | 2.016 | 2.246 | 2.246 | 31285.88 ops/s | 488.84 | 1.98x | `0xff` | `0x53e7bd1dbb0a6f49` |
| `net` | 1 | 8 | 10.249 | 10.485 | 10.782 | 10.782 | 6117.17 dgrams/s | 11.95 | 1.00x | `0x1` | `0x6d323ed640f25384` |
| `net` | 2 | 8 | 6.042 | 6.657 | 6.866 | 6.866 | 9678.36 dgrams/s | 18.90 | 1.58x | `0x3` | `0x6d323ed640f25384` |
| `net` | 4 | 8 | 4.227 | 5.227 | 5.697 | 5.697 | 12389.66 dgrams/s | 24.20 | 2.03x | `0xf` | `0x6d323ed640f25384` |
| `net` | 8 | 8 | 4.095 | 4.316 | 4.629 | 4.629 | 14645.66 dgrams/s | 28.60 | 2.39x | `0xff` | `0x6d323ed640f25384` |
| `idle-step` | 1 | 8 | 0.007 | 0.008 | 0.009 | 0.009 | 117216.12 steps/s | 0.00 | 1.00x | `0x1` | `0x600d5afecafe0001` |
| `idle-step` | 2 | 8 | 0.015 | 0.017 | 0.033 | 0.033 | 45133.99 steps/s | 0.00 | 0.39x | `0x1` | `0x600d5afecafe0001` |
| `idle-step` | 4 | 8 | 0.015 | 0.016 | 0.023 | 0.023 | 53170.98 steps/s | 0.00 | 0.45x | `0x1` | `0x600d5afecafe0001` |
| `idle-step` | 8 | 8 | 0.017 | 0.019 | 0.025 | 0.025 | 47560.16 steps/s | 0.00 | 0.41x | `0x1` | `0x600d5afecafe0001` |
| `python-boot` | 1 | 5 | 110.722 | 113.226 | 125.732 | 125.732 | 8.63 boots/s | 0.00 | 1.00x | `0x1` | `0x000000000000006e` |
| `python-boot` | 2 | 5 | 131.133 | 132.445 | 135.758 | 135.758 | 7.31 boots/s | 0.00 | 0.85x | `0x3` | `0x000000000000006e` |
| `python-boot` | 4 | 5 | 130.368 | 132.070 | 134.827 | 134.827 | 7.35 boots/s | 0.00 | 0.85x | `0xf` | `0x000000000000006e` |
| `python-boot` | 8 | 5 | 132.782 | 136.985 | 139.246 | 139.246 | 7.11 boots/s | 0.00 | 0.82x | `0xff` | `0x000000000000006e` |

### Host Process CPU & Host Driving Steps

| Suite | vCPUs | User+Sys CPU (ms) | CPU % Wall | Host Steps | Host CBs | Max RSS (KiB) |
|---|---:|---:|---:|---:|---:|---:|
| `compute` | 1 | 721.20 | 99.9% | 8 | 0 | 23472 |
| `compute` | 2 | 748.26 | 194.4% | 8 | 0 | 23520 |
| `compute` | 4 | 753.08 | 382.0% | 8 | 0 | 23872 |
| `compute` | 8 | 763.30 | 638.6% | 8 | 0 | 25024 |
| `skew` | 1 | 1559.13 | 99.9% | 8 | 0 | 25040 |
| `skew` | 2 | 1589.02 | 191.2% | 8 | 0 | 25040 |
| `skew` | 4 | 1620.37 | 377.9% | 8 | 0 | 25040 |
| `skew` | 8 | 1657.86 | 740.4% | 8 | 0 | 27488 |
| `pipeline` | 1 | 35.15 | 99.9% | 8 | 0 | 27504 |
| `pipeline` | 2 | 53.07 | 167.5% | 8 | 0 | 27504 |
| `pipeline` | 4 | 78.66 | 300.2% | 8 | 0 | 27504 |
| `pipeline` | 8 | 174.75 | 527.9% | 8 | 0 | 27856 |
| `hostio` | 1 | 32.41 | 99.9% | 16 | 16 | 27872 |
| `hostio` | 2 | 35.42 | 184.0% | 16 | 16 | 27872 |
| `hostio` | 4 | 39.87 | 315.3% | 16 | 16 | 27872 |
| `hostio` | 8 | 64.13 | 391.9% | 16 | 16 | 27872 |
| `net` | 1 | 73.65 | 88.0% | 3080 | 0 | 27872 |
| `net` | 2 | 83.23 | 157.3% | 86 | 0 | 27872 |
| `net` | 4 | 88.43 | 214.0% | 56 | 0 | 27872 |
| `net` | 8 | 95.33 | 272.7% | 34 | 0 | 29296 |
| `idle-step` | 1 | 0.07 | 107.0% | 8 | 0 | 29312 |
| `idle-step` | 2 | 0.18 | 103.8% | 8 | 0 | 29312 |
| `idle-step` | 4 | 0.17 | 111.7% | 8 | 0 | 29312 |
| `idle-step` | 8 | 0.18 | 105.8% | 8 | 0 | 29312 |
| `python-boot` | 1 | 579.09 | 99.9% | 5 | 0 | 166304 |
| `python-boot` | 2 | 668.56 | 97.7% | 5 | 0 | 167248 |
| `python-boot` | 4 | 669.04 | 98.4% | 5 | 0 | 168144 |
| `python-boot` | 8 | 685.56 | 97.5% | 5 | 0 | 168768 |

### Work-Stealing Balance (`skew`)

| vCPUs | Hottest vCPU Work Share | Ideal Balanced Share | Speedup vs 1v | Ideal Work-Stealing Ceiling |
|---:|---:|---:|---:|---:|
| 1 | 100% | 100.0% | 1.00x | 1.00x |
| 2 | 50% | 50.0% | 1.88x | 2.00x |
| 4 | 26% | 25.0% | 3.64x | 4.00x |
| 8 | 13% | 12.5% | 6.97x | 8.00x |

### Cold-Boot Startup Latency

| Suite | vCPUs | Startup (ms) |
|---|---:|---:|
| `idle-step` | 1 | 2.83 |
| `idle-step` | 2 | 5.90 |
| `idle-step` | 4 | 6.06 |
| `idle-step` | 8 | 5.96 |
| `python-boot` | 1 | 113.23 |
| `python-boot` | 2 | 132.44 |
| `python-boot` | 4 | 132.07 |
| `python-boot` | 8 | 136.98 |

### Hyperlight HVF SMP Per-Port Exit, SGI, & Dormant-AP Telemetry

| Suite | vCPUs | VM Exits | VirtqNotify | Halt | SendIpi | ParkVcpu | Kick EINTR | Scalar OUT | Signal SGIs | Coalesced IPIs | Dormant AP Epochs |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `compute` | 2 | 46 | 0 | 8 | 19 | 13 | 3 | 0 | 8 | 11 | 0 |
| `compute` | 4 | 122 | 0 | 8 | 63 | 39 | 6 | 0 | 14 | 49 | 0 |
| `compute` | 8 | 180 | 0 | 8 | 94 | 70 | 4 | 0 | 15 | 79 | 0 |
| `skew` | 2 | 90 | 0 | 8 | 59 | 20 | 1 | 0 | 9 | 50 | 0 |
| `skew` | 4 | 115 | 0 | 8 | 63 | 40 | 2 | 0 | 9 | 54 | 0 |
| `skew` | 8 | 246 | 0 | 8 | 145 | 85 | 4 | 0 | 18 | 127 | 0 |
| `pipeline` | 2 | 676 | 0 | 8 | 427 | 158 | 41 | 0 | 60 | 367 | 0 |
| `pipeline` | 4 | 675 | 0 | 8 | 339 | 227 | 51 | 0 | 77 | 262 | 0 |
| `pipeline` | 8 | 3794 | 0 | 8 | 1856 | 1296 | 334 | 0 | 395 | 1461 | 0 |
| `hostio` | 2 | 1641 | 1538 | 24 | 43 | 33 | 2 | 0 | 9 | 34 | 16 |
| `hostio` | 4 | 1799 | 1485 | 24 | 154 | 131 | 3 | 0 | 11 | 143 | 48 |
| `hostio` | 8 | 2354 | 1357 | 24 | 487 | 471 | 7 | 0 | 23 | 464 | 112 |
| `net` | 2 | 4800 | 3607 | 94 | 458 | 500 | 37 | 0 | 19 | 439 | 23 |
| `net` | 4 | 3870 | 2822 | 64 | 435 | 443 | 16 | 0 | 4 | 431 | 110 |
| `net` | 8 | 3517 | 2417 | 42 | 520 | 519 | 3 | 0 | 0 | 520 | 217 |
| `idle-step` | 2 | 8 | 0 | 8 | 0 | 0 | 0 | 0 | 0 | 0 | 8 |
| `idle-step` | 4 | 8 | 0 | 8 | 0 | 0 | 0 | 0 | 0 | 0 | 24 |
| `idle-step` | 8 | 8 | 0 | 8 | 0 | 0 | 0 | 0 | 0 | 0 | 56 |
| `python-boot` | 2 | 245 | 105 | 10 | 73 | 48 | 2 | 0 | 3 | 70 | 0 |
| `python-boot` | 4 | 273 | 105 | 10 | 73 | 61 | 6 | 0 | 6 | 67 | 0 |
| `python-boot` | 8 | 306 | 105 | 10 | 72 | 81 | 2 | 0 | 3 | 69 | 20 |

### Split-`pipeline` Attribution (`pipeline-exec` vs. `pipeline-pipe` vs. `pipeline`)

| Suite | vCPUs | p50 (ms) | Throughput | Scale vs 1v | User+Sys CPU (ms) | Port VM Exits | SendIpi | ParkVcpu | Signal SGIs | Digest |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---|
| `pipeline-exec` | 1 | 1.848 | 26431.34 execs/s | 1.00x | 14.50 | - | - | - | - | `0xbf7379622a8ac5ed` |
| `pipeline-exec` | 2 | 1.906 | 25108.84 execs/s | 0.95x | 27.96 | 600 | 370 | 149 | 55 | `0xbf7379622a8ac5ed` |
| `pipeline-exec` | 4 | 1.775 | 25009.90 execs/s | 0.95x | 53.54 | 781 | 426 | 245 | 80 | `0xbf7379622a8ac5ed` |
| `pipeline-exec` | 6 | 2.827 | 16795.94 execs/s | 0.64x | 112.22 | 1878 | 925 | 681 | 180 | `0xbf7379622a8ac5ed` |
| `pipeline-exec` | 8 | 2.978 | 14078.22 execs/s | 0.53x | 156.09 | 3212 | 1583 | 1247 | 260 | `0xbf7379622a8ac5ed` |
| `pipeline-pipe` | 1 | 2.561 | 6174.82 pipelines/s | 1.00x | 20.72 | - | - | - | - | `0x80805fbe82324911` |
| `pipeline-pipe` | 2 | 1.827 | 8532.62 pipelines/s | 1.38x | 23.62 | 286 | 201 | 73 | 11 | `0x80805fbe82324911` |
| `pipeline-pipe` | 4 | 1.397 | 11212.78 pipelines/s | 1.82x | 25.10 | 366 | 216 | 113 | 30 | `0x80805fbe82324911` |
| `pipeline-pipe` | 6 | 1.469 | 10772.98 pipelines/s | 1.74x | 31.55 | 612 | 343 | 202 | 45 | `0x80805fbe82324911` |
| `pipeline-pipe` | 8 | 1.543 | 10300.29 pipelines/s | 1.67x | 37.98 | 855 | 429 | 335 | 69 | `0x80805fbe82324911` |
| `pipeline` | 1 | 4.358 | 3542.30 pipelines/s | 1.00x | 36.10 | - | - | - | - | `0x80805fbe82324911` |
| `pipeline` | 2 | 3.760 | 4033.39 pipelines/s | 1.14x | 53.42 | 615 | 388 | 157 | 56 | `0x80805fbe82324911` |
| `pipeline` | 4 | 3.333 | 4719.39 pipelines/s | 1.33x | 82.83 | 614 | 324 | 203 | 63 | `0x80805fbe82324911` |
| `pipeline` | 6 | 3.916 | 4105.06 pipelines/s | 1.16x | 139.77 | 1770 | 884 | 588 | 170 | `0x80805fbe82324911` |
| `pipeline` | 8 | 4.019 | 3847.94 pipelines/s | 1.09x | 176.30 | 3742 | 1852 | 1321 | 351 | `0x80805fbe82324911` |

### Opt-In Diagnostic Suites (`mem`, `futex`, `net-tcp`, `snapshot-restore`: `ada50833` vs. `c7f08785`)

| Suite | vCPUs | Before p50 (ms) | After p50 (ms) | Speedup | After Throughput | After MiB/s | Host Steps (`Before -> After`) | VirtqNotify (`Before -> After`) | Port VM Exits (`ada50833 -> c7f08785`) | Digest |
|---|---:|---:|---:|---:|---:|---:|---|---|---|---|
| `mem` | 1 | 29.237 | 31.370 | **0.93x** | 493449.31 pages/s | 1927.54 | 8 -> 8 | - | - | `0xb63c5240547d06cc` |
| `mem` | 2 | 32.247 | 1.605 | **20.10x** | 10130386.06 pages/s | 39571.82 | 8 -> 8 | - | 52 -> 57 (+9.6%) | `0xb63c5240547d06cc` |
| `mem` | 4 | 35.417 | 1.065 | **33.26x** | 14224602.25 pages/s | 55564.85 | 8 -> 8 | - | 102 -> 86 (-15.7%) | `0xb63c5240547d06cc` |
| `mem` | 8 | 37.659 | 0.989 | **38.10x** | 16360906.58 pages/s | 63909.79 | 8 -> 8 | - | 203 -> 156 (-23.2%) | `0xb63c5240547d06cc` |
| `futex` | 1 | 0.072 | 0.070 | **1.03x** | 7152511.24 ops/s | 0.00 | 8 -> 8 | - | - | `0x15cae58d05e95fde` |
| `futex` | 2 | 0.346 | 0.422 | **0.82x** | 1045976.22 ops/s | 0.00 | 8 -> 8 | - | 209 -> 280 (+34.0%) | `0x15cae58d05e95fde` |
| `futex` | 4 | 6.891 | 6.445 | **1.07x** | 70579.47 ops/s | 0.00 | 8 -> 8 | - | 14060 -> 13735 (-2.3%) | `0x15cae58d05e95fde` |
| `futex` | 8 | 7.852 | 8.349 | **0.94x** | 58449.40 ops/s | 0.00 | 8 -> 8 | - | 14828 -> 14721 (-0.7%) | `0x15cae58d05e95fde` |
| `net-tcp` | 1 | 16.736 | 2.849 | **5.87x** | 70313.07 frames/s | 137.33 | 4160 -> 269 | - | - | `0x5c7811fa3f1f9a43` |
| `net-tcp` | 2 | 5.867 | 2.655 | **2.21x** | 96255.49 frames/s | 188.00 | 8 -> 92 | 5102 -> 459 (-91.0%) | 5199 -> 945 (-81.8%) | `0x5c7811fa3f1f9a43` |
| `net-tcp` | 4 | 4.451 | 2.446 | **1.82x** | 103077.95 frames/s | 201.32 | 8 -> 43 | 4985 -> 837 (-83.2%) | 5229 -> 1289 (-75.3%) | `0x5c7811fa3f1f9a43` |
| `net-tcp` | 8 | 3.939 | 3.142 | **1.25x** | 77375.12 frames/s | 151.12 | 8 -> 26 | 5000 -> 1477 (-70.5%) | 5455 -> 2013 (-63.1%) | `0x5c7811fa3f1f9a43` |
| `snapshot-restore` | 1 | 0.431 | 1.054 | **0.41x** | 406.46 restores/s | 0.00 | 8 -> 8 | - | - | `0x600d5afecafe0001` |
