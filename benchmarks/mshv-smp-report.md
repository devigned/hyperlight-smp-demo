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

| Component | Revision / Artifact |
|---|---|
| `devigned/hyperlight-unikraft` | `153292cc27269c15ccbcae591b20fe1c1c1c4bb4` |
| `devigned/hyperlight` | `87f10b19514e6131e6b73c07e2ba8ca88f106adf` |
| `devigned/unikraft` | `f432a512131c923422a7addca599a05fcc8a136d` |
| `devigned/app-elfloader` | `3882accb0891d2afbe7a700eb5c12d41712f961c` |
| `elfloader_hyperlight-x86_64` | `a949bd75…` (`1,114,072` B) |
| `smp_showcase_guest-x86_64` | `3ea1cae4…` (`79,416` B, static-PIE `#![no_std]`) |

## Architectural Properties on Linux MSHV

1. **1-to-1 `PausedMachine` v3 Live Move & CPython 3.12 Restore (`SNAPSHOT_CONTRACT = 19`):**
   `153292cc` + `87f10b19` brings stopped-machine multi-vCPU capture,
   in-place resume, cold restore, and live `move_smp` to `/dev/mshv`, preserving
   per-VP general/special/FPU/debug/XSave state, in-hypervisor LAPIC pages, and
   synthetic Hyper-V MSRs. On `move` (`32 MiB` scratch), `2, 4, 8`-vCPU
   `Move In-Place` completes in
   **`16.908 / 20.608 / 26.396 ms` p50**
   (`17.362 / 20.996 / 26.718 ms` p99),
   `Restore Cold` runs in
   `13.677 / 15.430 / 18.950 ms`,
   and sparse payloads serialize to
   `7675.5–9195.0 KiB`
   (`71.9%–76.6%` saved).
   On `2, 4, 8`-vCPU `python-boot`, `Restore Cold` runs in
   **`67.696 / 65.892 / 69.078 ms`**
   (**`4.04x–4.20x` faster**
   than `276.55–278.82 ms` cold boot)
   and `Move In-Place` completes in
   `86.930 / 87.016 / 92.437 ms`
   (`78.2%–78.5%` saved).
2. **`100 µs` Hot-Poll `HostSockRing` Engine & `15 µs` `epoll_wait` Spin:**
   On `net-tcp-pingpong` (`256` sequential `1,024`-byte TCP turns/iter), `153292cc`
   speeds up `2, 4, 8` vCPUs relative to `c7f08785` by
   **`1.20x / 1.05x / 1.06x`**
   (`27.265 / 25.861 / 28.201 ms`),
   cutting `Host Steps` **`-63.1% / -46.6% / -51.1%`**
   (`379 -> 140`,
   `320 -> 171`,
   `229 -> 112`)
   and `VirtqNotify` exits **`-29.3% / -14.4% / -4.9%`**.
   Pipelined `net-tcp` reaches **`88053.25 frames/s` (`171.98 MiB/s`)**
   at `1`v and cuts `2, 4, 8`-vCPU `VirtqNotify` another
   `-21.9% / -16.1% / -12.0%`
   vs. `c7f08785`.
3. **TLFS `CPUID.0x4000_0004:EBX` Spin-Wait Threshold & `CONFIG_MSHV_ROOT` Hypercall Policy:**
   On `CONFIG_MSHV_ROOT` root-scheduler kernels, `hyperlight` `87f10b19` keeps
   `tb_flush_hypercalls = 0` (`CPUID.0x4000_0004:EAX` bit `2 == 0`) so
   `HvCallFlushVirtualAddress*` never blocks inside `MSHV_RUN_VP` when peer VPs
   are parked in `ApPool`, while `unikraft` `f432a512` honors the Hyper-V TLFS
   `CPUID.0x4000_0004:EBX` spin-wait retry count before issuing
   `HvCallNotifyLongSpinWait` (`0x10008`). Avoiding premature hypercall exits on
   short spinlocks speeds up `2, 4, 8`-vCPU `pipeline` in `--suite all` by
   **`1.19x / 1.59x / 1.09x`**
   vs. `c7f08785` (`16.124 / 18.782 / 25.806 ms`,
   cutting `4`v host CPU **`-38.9%`**,
   `886.20 -> 541.80 ms`) and
   speeds up `4`v `pipeline-exec` by **`1.58x`**
   (`23.671 -> 15.026 ms`,
   host CPU `-37.7%`).
4. **Scoped `2 MiB` Anonymous THP, Compute, `hostio`, & UDP `net` Scaling:**
   `mem` (`64 MiB`) improves another `1.17x / 1.12x / 1.08x`
   on `2, 4, 8` vCPUs vs. `c7f08785` (`2.743 / 2.002 / 2.866 ms`,
   peaking at **`29293.90 MiB/s`** at `4`v), while `1`-vCPU
   `snapshot-restore` captures in `0.829 ms`
   and cold-restores in `3.567 ms`.
   `compute` scales `1.92x / 3.66x / 5.32x`
   (`2288.40 Mops/s` at `8`v), `skew` scales
   `1.90x / 3.71x / 6.43x`
   (`2780.48 Mops/s`), `hostio` scales monotonically
   `1.18x / 1.41x / 1.47x`
   (`9989.17 ops/s` at `8`v), UDP `net` reaches
   **`19682.40 dgrams/s`** (`2.83x` at `4`v),
   and `idle-step` holds `8` VM exits (`0.040 ms` at `1`v;
   `0.044–0.046 ms` at `2, 4, 8`v).

---

## Measured Suite Results (`153292cc` + `87f10b19` + `f432a512` + `3882accb`)

### Latency, Throughput, and Multi-vCPU Scaling

| Suite | vCPUs | Iters | min (ms) | p50 (ms) | p95 (ms) | p99 (ms) | Throughput | MiB/s | Scale vs 1v | CPUs | Digest |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---|---|
| `compute` | 1 | 8 | 100.016 | 100.305 | 100.397 | 100.397 | 430.49 Mops/s | 9.98 | 1.00x | `0x1` | `0xefde3c691f226b7d` |
| `compute` | 2 | 8 | 51.872 | 51.995 | 52.589 | 52.589 | 827.67 Mops/s | 19.18 | 1.92x | `0x3` | `0xefde3c691f226b7d` |
| `compute` | 4 | 8 | 26.428 | 26.673 | 29.990 | 29.990 | 1576.43 Mops/s | 36.53 | 3.66x | `0xf` | `0xefde3c691f226b7d` |
| `compute` | 8 | 8 | 17.418 | 17.825 | 24.953 | 24.953 | 2288.40 Mops/s | 53.03 | 5.32x | `0xff` | `0xefde3c691f226b7d` |
| `skew` | 1 | 8 | 216.936 | 217.485 | 217.874 | 217.874 | 432.71 Mops/s | 10.92 | 1.00x | `0x1` | `0x6af822981da6d9f6` |
| `skew` | 2 | 8 | 114.180 | 114.566 | 114.792 | 114.792 | 821.40 Mops/s | 20.74 | 1.90x | `0x3` | `0x6af822981da6d9f6` |
| `skew` | 4 | 8 | 58.320 | 58.559 | 58.737 | 58.737 | 1605.74 Mops/s | 40.54 | 3.71x | `0xf` | `0x6af822981da6d9f6` |
| `skew` | 8 | 8 | 33.678 | 33.824 | 33.990 | 33.990 | 2780.48 Mops/s | 70.20 | 6.43x | `0xff` | `0x6af822981da6d9f6` |
| `pipeline` | 1 | 8 | 5.748 | 5.812 | 5.905 | 5.905 | 2745.16 pipelines/s | 85.79 | 1.00x | `0x1` | `0x80805fbe82324911` |
| `pipeline` | 2 | 8 | 15.526 | 16.124 | 16.640 | 16.640 | 992.78 pipelines/s | 31.02 | 0.36x | `0x3` | `0x80805fbe82324911` |
| `pipeline` | 4 | 8 | 18.079 | 18.782 | 19.694 | 19.694 | 847.70 pipelines/s | 26.49 | 0.31x | `0xf` | `0x80805fbe82324911` |
| `pipeline` | 8 | 8 | 24.824 | 25.806 | 28.131 | 28.131 | 607.27 pipelines/s | 18.98 | 0.22x | `0xff` | `0x80805fbe82324911` |
| `hostio` | 1 | 8 | 9.253 | 9.409 | 9.517 | 9.517 | 6796.71 ops/s | 106.20 | 1.00x | `0x1` | `0x53e7bd1dbb0a6f49` |
| `hostio` | 2 | 8 | 7.639 | 7.986 | 8.360 | 8.360 | 8021.58 ops/s | 125.34 | 1.18x | `0x3` | `0x53e7bd1dbb0a6f49` |
| `hostio` | 4 | 8 | 5.782 | 6.682 | 7.277 | 7.277 | 9603.55 ops/s | 150.06 | 1.41x | `0xf` | `0x53e7bd1dbb0a6f49` |
| `hostio` | 8 | 8 | 5.956 | 6.310 | 6.778 | 6.778 | 9989.17 ops/s | 156.08 | 1.47x | `0xff` | `0x53e7bd1dbb0a6f49` |
| `net` | 1 | 8 | 8.412 | 9.137 | 9.675 | 9.675 | 6961.35 dgrams/s | 13.60 | 1.00x | `0x1` | `0x6d323ed640f25384` |
| `net` | 2 | 8 | 3.562 | 3.775 | 4.102 | 4.102 | 16708.40 dgrams/s | 32.63 | 2.40x | `0x3` | `0x6d323ed640f25384` |
| `net` | 4 | 8 | 2.596 | 2.844 | 4.196 | 4.196 | 19682.40 dgrams/s | 38.44 | 2.83x | `0xf` | `0x6d323ed640f25384` |
| `net` | 8 | 8 | 3.477 | 4.269 | 6.615 | 6.615 | 14045.62 dgrams/s | 27.43 | 2.02x | `0xff` | `0x6d323ed640f25384` |
| `idle-step` | 1 | 8 | 0.040 | 0.040 | 0.045 | 0.045 | 23790.83 steps/s | 0.00 | 1.00x | `0x1` | `0x600d5afecafe0001` |
| `idle-step` | 2 | 8 | 0.044 | 0.045 | 0.094 | 0.094 | 18783.22 steps/s | 0.00 | 0.79x | `0x1` | `0x600d5afecafe0001` |
| `idle-step` | 4 | 8 | 0.044 | 0.044 | 0.050 | 0.050 | 21507.92 steps/s | 0.00 | 0.90x | `0x1` | `0x600d5afecafe0001` |
| `idle-step` | 8 | 8 | 0.046 | 0.046 | 0.125 | 0.125 | 17198.24 steps/s | 0.00 | 0.72x | `0x1` | `0x600d5afecafe0001` |
| `move` | 2 | 24 | 16.840 | 28.042 | 31.520 | 31.590 | 39.40 moves/s | 78.81 | - | `0x3` | `0xbeddaeca547491e9` |
| `move` | 4 | 24 | 20.382 | 31.791 | 35.414 | 36.525 | 34.22 moves/s | 68.43 | - | `0xf` | `0xbeddaeca547491e9` |
| `move` | 8 | 24 | 26.032 | 39.515 | 42.811 | 43.064 | 27.65 moves/s | 55.31 | - | `0xff` | `0xbeddaeca547491e9` |
| `python-boot` | 1 | 5 | 239.052 | 242.191 | 269.044 | 269.044 | 4.00 boots/s | 0.00 | 1.00x | `0x1` | `0x000000000000006e` |
| `python-boot` | 2 | 5 | 274.544 | 277.468 | 277.896 | 277.896 | 3.58 boots/s | 0.00 | 0.89x | `0x3` | `0x000000000000006e` |
| `python-boot` | 4 | 5 | 273.064 | 276.554 | 280.150 | 280.150 | 3.58 boots/s | 0.00 | 0.90x | `0xf` | `0x000000000000006e` |
| `python-boot` | 8 | 5 | 278.534 | 278.818 | 289.535 | 289.535 | 3.51 boots/s | 0.00 | 0.88x | `0xff` | `0x000000000000006e` |

### Host Process CPU & Host Driving Steps

| Suite | vCPUs | User+Sys CPU (ms) | CPU % Wall | Host Steps | Host CBs | Max RSS (KiB) |
|---|---:|---:|---:|---:|---:|---:|
| `compute` | 1 | 802.10 | 100.0% | 8 | 0 | 33312 |
| `compute` | 2 | 811.88 | 194.6% | 8 | 0 | 38104 |
| `compute` | 4 | 830.02 | 379.0% | 8 | 0 | 39316 |
| `compute` | 8 | 977.69 | 648.0% | 8 | 0 | 41384 |
| `skew` | 1 | 1739.15 | 100.0% | 8 | 0 | 41384 |
| `skew` | 2 | 1753.14 | 191.4% | 8 | 0 | 41384 |
| `skew` | 4 | 1766.29 | 376.9% | 8 | 0 | 41384 |
| `skew` | 8 | 2056.95 | 760.0% | 8 | 0 | 46040 |
| `pipeline` | 1 | 46.82 | 100.4% | 8 | 0 | 46040 |
| `pipeline` | 2 | 251.09 | 194.7% | 8 | 0 | 46040 |
| `pipeline` | 4 | 541.80 | 358.8% | 8 | 0 | 46040 |
| `pipeline` | 8 | 1232.80 | 584.9% | 8 | 0 | 46128 |
| `hostio` | 1 | 75.47 | 100.2% | 16 | 16 | 46128 |
| `hostio` | 2 | 119.39 | 187.0% | 8 | 16 | 46128 |
| `hostio` | 4 | 148.31 | 278.2% | 8 | 16 | 46128 |
| `hostio` | 8 | 197.77 | 385.8% | 8 | 16 | 46128 |
| `net` | 1 | 85.16 | 115.8% | 1062 | 0 | 46128 |
| `net` | 2 | 60.74 | 198.2% | 8 | 0 | 46128 |
| `net` | 4 | 77.87 | 299.3% | 8 | 0 | 46128 |
| `net` | 8 | 130.13 | 357.0% | 8 | 0 | 46412 |
| `idle-step` | 1 | 0.43 | 127.3% | 8 | 0 | 46412 |
| `idle-step` | 2 | 0.55 | 128.4% | 8 | 0 | 46412 |
| `idle-step` | 4 | 0.49 | 133.1% | 8 | 0 | 46412 |
| `idle-step` | 8 | 0.61 | 130.9% | 8 | 0 | 46412 |
| `move` | 2 | 943.68 | 120.4% | 25 | 0 | 58220 |
| `move` | 4 | 1477.13 | 162.4% | 25 | 0 | 61420 |
| `move` | 8 | 3312.82 | 273.0% | 25 | 0 | 66492 |
| `python-boot` | 1 | 1248.35 | 99.9% | 5 | 0 | 475188 |
| `python-boot` | 2 | 1405.07 | 100.6% | 5 | 0 | 487700 |
| `python-boot` | 4 | 1407.34 | 100.9% | 5 | 0 | 610596 |
| `python-boot` | 8 | 1441.12 | 101.2% | 5 | 0 | 611740 |

### Work-Stealing Balance (`skew`)

| vCPUs | Hottest vCPU Work Share | Ideal Balanced Share | Speedup vs 1v | Ideal Work-Stealing Ceiling |
|---:|---:|---:|---:|---:|
| 1 | 100% | 100.0% | 1.00x | 1.00x |
| 2 | 50% | 50.0% | 1.90x | 2.00x |
| 4 | 26% | 25.0% | 3.71x | 4.00x |
| 8 | 13% | 12.5% | 6.43x | 8.00x |

### `PausedMachine` Live Move & Cold-Boot Lifecycle Breakdown

| Suite | vCPUs | Startup (ms) | Capture p50 (ms) | Resume In-Place p50 (ms) | Restore Cold p50 (ms) | Move In-Place p50 / p99 (ms) | Meta (KiB) | Sparse Img (KiB) | Sparse Scratch (KiB) | Total (KiB) | Sparse Ratio |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `idle-step` | 1 | 9.56 | - | - | - | - | - | - | - | - | - |
| `idle-step` | 2 | 12.63 | - | - | - | - | - | - | - | - | - |
| `idle-step` | 4 | 14.02 | - | - | - | - | - | - | - | - | - |
| `idle-step` | 8 | 16.06 | - | - | - | - | - | - | - | - | - |
| `move` | 2 | 10.60 | 17.235 | 10.739 | 13.677 | 16.908 / 17.362 | 35.0 | 1228.2 | 6412.3 | 7675.5 | 4.27x (76.6% saved) |
| `move` | 4 | 12.20 | 19.426 | 12.311 | 15.430 | 20.608 / 20.996 | 61.4 | 1284.2 | 6852.3 | 8198.0 | 4.00x (75.0% saved) |
| `move` | 8 | 15.14 | 23.647 | 15.794 | 18.950 | 26.396 / 26.718 | 114.3 | 1392.4 | 7688.3 | 9195.0 | 3.56x (71.9% saved) |
| `python-boot` | 1 | 242.19 | - | - | - | - | - | - | - | - | - |
| `python-boot` | 2 | 277.47 | 106.200 | 62.830 | 67.696 | 86.930 / 86.930 | 35.0 | 1236.2 | 55184.5 | 56455.7 | 4.64x (78.5% saved) |
| `python-boot` | 4 | 276.55 | 106.014 | 62.386 | 65.892 | 87.016 / 87.016 | 61.5 | 1292.2 | 55392.5 | 56746.3 | 4.62x (78.4% saved) |
| `python-boot` | 8 | 278.82 | 108.953 | 65.528 | 69.078 | 92.437 / 92.437 | 114.3 | 1340.3 | 55720.5 | 57175.1 | 4.58x (78.2% saved) |

### Hyperlight MSHV SMP Per-Port Exit, Interrupt, & Dormant-AP Telemetry

| Suite | vCPUs | VM Exits | VirtqNotify | Halt | SendIpi | ParkVcpu | Kick EINTR | Scalar OUT | Signal MSIs | Coalesced IPIs | Dormant AP Epochs |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `compute` | 2 | 78 | 0 | 8 | 40 | 30 | 0 | 0 | 40 | 0 | 0 |
| `compute` | 4 | 146 | 0 | 8 | 79 | 59 | 0 | 0 | 103 | 0 | 0 |
| `compute` | 8 | 301 | 0 | 8 | 159 | 134 | 0 | 0 | 358 | 2 | 0 |
| `skew` | 2 | 125 | 0 | 8 | 87 | 30 | 1 | 0 | 87 | 0 | 0 |
| `skew` | 4 | 266 | 0 | 8 | 185 | 73 | 0 | 0 | 417 | 0 | 0 |
| `skew` | 8 | 506 | 0 | 8 | 352 | 146 | 0 | 0 | 1707 | 0 | 0 |
| `pipeline` | 2 | 1851 | 0 | 8 | 1643 | 200 | 0 | 0 | 1643 | 0 | 0 |
| `pipeline` | 4 | 2885 | 0 | 8 | 2364 | 513 | 0 | 0 | 3803 | 25 | 0 |
| `pipeline` | 8 | 6470 | 0 | 8 | 4115 | 2347 | 0 | 0 | 7377 | 114 | 0 |
| `hostio` | 2 | 2010 | 1308 | 16 | 343 | 343 | 1 | 0 | 343 | 0 | 7 |
| `hostio` | 4 | 2366 | 1417 | 16 | 469 | 464 | 0 | 0 | 469 | 2 | 20 |
| `hostio` | 8 | 2741 | 1333 | 16 | 698 | 694 | 0 | 0 | 733 | 2 | 51 |
| `net` | 2 | 1154 | 1127 | 8 | 11 | 8 | 0 | 0 | 11 | 0 | 0 |
| `net` | 4 | 1371 | 1271 | 8 | 47 | 45 | 0 | 0 | 52 | 0 | 0 |
| `net` | 8 | 1775 | 1448 | 9 | 160 | 158 | 0 | 0 | 177 | 0 | 0 |
| `idle-step` | 2 | 8 | 0 | 8 | 0 | 0 | 0 | 0 | 0 | 0 | 8 |
| `idle-step` | 4 | 8 | 0 | 8 | 0 | 0 | 0 | 0 | 0 | 0 | 24 |
| `idle-step` | 8 | 8 | 0 | 8 | 0 | 0 | 0 | 0 | 0 | 0 | 56 |
| `move` | 2 | 3282 | 0 | 25 | 3199 | 58 | 1 | 0 | 3199 | 0 | 0 |
| `move` | 4 | 3437 | 0 | 25 | 3208 | 204 | 0 | 0 | 5202 | 2 | 0 |
| `move` | 8 | 3223 | 0 | 25 | 2775 | 423 | 1 | 0 | 5574 | 2 | 0 |
| `python-boot` | 2 | 279 | 105 | 10 | 91 | 68 | 0 | 0 | 91 | 0 | 0 |
| `python-boot` | 4 | 305 | 105 | 10 | 93 | 82 | 0 | 0 | 93 | 0 | 0 |
| `python-boot` | 8 | 345 | 105 | 10 | 95 | 100 | 0 | 0 | 95 | 0 | 20 |

### Split-`pipeline` Attribution (`pipeline-exec` vs. `pipeline-pipe` vs. `pipeline`)

| Suite | vCPUs | p50 (ms) | Throughput | Scale vs 1v | User+Sys CPU (ms) | Port VM Exits | SendIpi | ParkVcpu | Signal MSIs | Digest |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---|
| `pipeline-exec` | 1 | 2.146 | 22206.75 execs/s | 1.00x | 17.45 | - | - | - | - | `0xbf7379622a8ac5ed` |
| `pipeline-exec` | 2 | 11.638 | 4150.56 execs/s | 0.19x | 184.01 | 1433 | 1265 | 160 | 1265 | `0xbf7379622a8ac5ed` |
| `pipeline-exec` | 4 | 15.026 | 3193.64 execs/s | 0.14x | 444.49 | 2429 | 1916 | 505 | 3276 | `0xbf7379622a8ac5ed` |
| `pipeline-exec` | 6 | 18.229 | 2644.75 execs/s | 0.12x | 747.52 | 3862 | 2673 | 1181 | 4686 | `0xbf7379622a8ac5ed` |
| `pipeline-exec` | 8 | 18.435 | 2600.09 execs/s | 0.12x | 898.81 | 4729 | 2875 | 1846 | 4941 | `0xbf7379622a8ac5ed` |
| `pipeline-pipe` | 1 | 3.019 | 5290.21 pipelines/s | 1.00x | 24.36 | - | - | - | - | `0x80805fbe82324911` |
| `pipeline-pipe` | 2 | 2.931 | 5322.40 pipelines/s | 1.01x | 43.95 | 273 | 135 | 130 | 135 | `0x80805fbe82324911` |
| `pipeline-pipe` | 4 | 2.280 | 6802.07 pipelines/s | 1.29x | 50.38 | 355 | 212 | 135 | 182 | `0x80805fbe82324911` |
| `pipeline-pipe` | 6 | 2.582 | 6165.80 pipelines/s | 1.17x | 76.33 | 609 | 362 | 239 | 330 | `0x80805fbe82324911` |
| `pipeline-pipe` | 8 | 2.771 | 5594.93 pipelines/s | 1.06x | 96.77 | 763 | 424 | 331 | 376 | `0x80805fbe82324911` |
| `pipeline` | 1 | 5.834 | 2744.75 pipelines/s | 1.00x | 46.80 | - | - | - | - | `0x80805fbe82324911` |
| `pipeline` | 2 | 15.950 | 981.97 pipelines/s | 0.36x | 254.91 | 1903 | 1708 | 187 | 1708 | `0x80805fbe82324911` |
| `pipeline` | 4 | 19.354 | 798.55 pipelines/s | 0.29x | 552.13 | 2876 | 2346 | 522 | 3721 | `0x80805fbe82324911` |
| `pipeline` | 6 | 23.635 | 686.14 pipelines/s | 0.25x | 901.97 | 4738 | 3331 | 1399 | 5930 | `0x80805fbe82324911` |
| `pipeline` | 8 | 26.408 | 599.74 pipelines/s | 0.22x | 1236.67 | 6487 | 4110 | 2369 | 7270 | `0x80805fbe82324911` |

### Opt-In Diagnostic Suites (`mem`, `futex`, `net-tcp`, `net-tcp-pingpong`, `snapshot-restore`: `c7f08785` vs. `153292cc`)

| Suite | vCPUs | Before p50 (ms) | After p50 (ms) | Speedup | After Throughput | After MiB/s | Host Steps (`Before -> After`) | VirtqNotify (`Before -> After`) | Port VM Exits (`c7f08785 -> 153292cc`) | Digest |
|---|---:|---:|---:|---:|---:|---:|---|---|---|---|
| `mem` | 1 | 32.382 | 32.315 | **1.00x** | 506464.76 pages/s | 1978.38 | 8 -> 8 | - | - | `0xb63c5240547d06cc` |
| `mem` | 2 | 3.197 | 2.743 | **1.17x** | 5632993.65 pages/s | 22003.88 | 8 -> 8 | - | 70 -> 60 (-14.3%) | `0xb63c5240547d06cc` |
| `mem` | 4 | 2.235 | 2.002 | **1.12x** | 7499239.05 pages/s | 29293.90 | 8 -> 8 | - | 157 -> 183 (+16.6%) | `0xb63c5240547d06cc` |
| `mem` | 8 | 3.084 | 2.866 | **1.08x** | 4990843.60 pages/s | 19495.48 | 8 -> 8 | - | 355 -> 368 (+3.7%) | `0xb63c5240547d06cc` |
| `futex` | 1 | 0.130 | 0.130 | **1.00x** | 3876504.56 ops/s | 0.00 | 8 -> 8 | - | - | `0x15cae58d05e95fde` |
| `futex` | 2 | 8.398 | 33.553 | **0.25x** | 16180.39 ops/s | 0.00 | 8 -> 8 | - | 3632 -> 7223 (+98.9%) | `0x15cae58d05e95fde` |
| `futex` | 4 | 46.537 | 47.369 | **0.98x** | 10588.79 ops/s | 0.00 | 8 -> 8 | - | 13309 -> 13580 (+2.0%) | `0x15cae58d05e95fde` |
| `futex` | 8 | 51.995 | 52.272 | **0.99x** | 9764.60 ops/s | 0.00 | 8 -> 8 | - | 14837 -> 14762 (-0.5%) | `0x15cae58d05e95fde` |
| `net-tcp` | 1 | 2.936 | 2.865 | **1.02x** | 88053.25 frames/s | 171.98 | 168 -> 167 | - | - | `0x5c7811fa3f1f9a43` |
| `net-tcp` | 2 | 5.525 | 4.801 | **1.15x** | 52634.87 frames/s | 102.80 | 22 -> 21 | 702 -> 548 (-21.9%) | 1049 -> 826 (-21.3%) | `0x5c7811fa3f1f9a43` |
| `net-tcp` | 4 | 5.960 | 5.705 | **1.04x** | 43620.75 frames/s | 85.20 | 30 -> 32 | 1142 -> 958 (-16.1%) | 1497 -> 1323 (-11.6%) | `0x5c7811fa3f1f9a43` |
| `net-tcp` | 8 | 6.821 | 7.594 | **0.90x** | 31855.32 frames/s | 62.22 | 14 -> 14 | 2037 -> 1792 (-12.0%) | 2536 -> 2360 (-6.9%) | `0x5c7811fa3f1f9a43` |
| `net-tcp-pingpong` | 1 | 25.693 | 26.505 | **0.97x** | 9549.33 frames/s | 18.65 | 2095 -> 2095 | - | - | `0x5c7811fa3f1f9a43` |
| `net-tcp-pingpong` | 2 | 32.714 | 27.265 | **1.20x** | 9525.09 frames/s | 18.60 | 379 -> 140 | 2254 -> 1593 (-29.3%) | 5824 -> 4897 (-15.9%) | `0x5c7811fa3f1f9a43` |
| `net-tcp-pingpong` | 4 | 27.173 | 25.861 | **1.05x** | 9858.91 frames/s | 19.26 | 320 -> 171 | 2458 -> 2105 (-14.4%) | 6217 -> 5489 (-11.7%) | `0x5c7811fa3f1f9a43` |
| `net-tcp-pingpong` | 8 | 29.756 | 28.201 | **1.06x** | 8885.97 frames/s | 17.36 | 229 -> 112 | 2680 -> 2548 (-4.9%) | 7325 -> 6895 (-5.9%) | `0x5c7811fa3f1f9a43` |
| `snapshot-restore` | 1 | 3.508 | 3.576 | **0.98x** | 201.78 restores/s | 0.00 | 8 -> 8 | - | - | `0x600d5afecafe0001` |
