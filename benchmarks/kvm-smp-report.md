# Linux KVM Multi-vCPU Benchmark Report: Baseline vs. Optimized SMP

Measured end-to-end performance comparison across `1, 2, 4, 8` vCPUs on Linux
x86-64 KVM (`enable_apicv=N`), comparing the stopped-machine correctness
baseline against the `smp/perf-v7` multi-vCPU host/guest stack. For
side-by-side comparison with Linux MSHV, Windows WHP, and macOS HVF, see
[`benchmarks/cross-platform-smp-comparison.md`](cross-platform-smp-comparison.md).

## Testbed and Dependency Tuples

- **Host OS / Kernel:** `linux` / `x86_64` (`7.0.0-1020-azure`)
- **Processor:** `INTEL(R) XEON(R) PLATINUM 8573C` (`4` physical cores / `8` SMT threads, `enable_apicv=N`)
- **Compiler:** `rustc 1.100.1` (`--release --features kvm-smp`)
- **CPython Initrd (Baseline):** `python-conformance.cpio` (`71,412,736` B, SHA-256 `c355a2cf5d2eeb83fa278c288090c9520843d2f28224d9260f7c9eb93b3a5330`)
- **CPython Initrd (Optimized):** `python-conformance.cpio` (`71,410,688` B, SHA-256 `2e399c8770cc263d2bc2f7740d70eac0938bb715dfbaab50bf5c06b5cebdfa31`)

| Component | Baseline Revision | Optimized Revision |
|---|---|---|
| `devigned/hyperlight-unikraft` | `91f27a00f019ec431f8bbc97c39eb4869753ffeb` | `153292cc27269c15ccbcae591b20fe1c1c1c4bb4` |
| `devigned/hyperlight` | `6dac532ab75e7ca8f02220cafa52df80246d9d37` | `87f10b19514e6131e6b73c07e2ba8ca88f106adf` |
| `devigned/unikraft` | `d78e7f834eafe14af819455ed0d649489e8d9d5e` | `f432a512131c923422a7addca599a05fcc8a136d` |
| `devigned/app-elfloader` | `36b0fd40c80e1cdef4a98bc2dd91a70f2f944655` | `3882accb0891d2afbe7a700eb5c12d41712f961c` |
| `elfloader_hyperlight-x86_64` | `084f73dc…` (`978,504` B) | `a949bd75…` (`1,114,072` B) |
| `smp_showcase_guest-x86_64` | `3dfcaad4…` (`51,344` B) | `3ea1cae4…` (`79,416` B, adds opt-in diagnostic controls) |

## Architectural Optimizations Evaluated

1. **`100 µs` Hot-Poll `HostSockRing` Engine & `15 µs` `epoll_wait` Spin (`SNAPSHOT_CONTRACT = 19`):**
   `Net::stream_kick` pumps TX and opportunistic RX inline and arms a `100 µs`
   `OFF_HOST_TX_ACTIVE = 1` hot-poll window on `hl-smp-reactor` during active
   multi-vCPU steps (`SeqCst` Dekker cool-down on expiry or step exit), paired
   with `15 µs` (`24 × pause + ukplat_smp_poll`) `epoll_poll_hostsock` spinning
   in Unikraft `uk_sys_epoll_pwait2` and multi-slice `hs_ring_send_iov`. On
   `net-tcp-pingpong` (`256` sequential `1,024`-byte request-response TCP
   frames/iter), `153292cc` cuts `VirtqNotify` exits relative to `c7f08785`
   by **`-61.5% / -36.8% / -7.3%`**
   on `2 / 4 / 8` vCPUs (`2256 -> 868`,
   `2432 -> 1538`,
   `2780 -> 2576`),
   reaching **`18964.03 frames/s`** at `4` vCPUs
   and speeding up `1` vCPU by **`1.18x`**
   (`16.051 -> 13.603 ms`,
   `18823.95 frames/s`). Pipelined `net-tcp`
   reaches **`127413.34 frames/s` (`248.85 MiB/s`)**
   at `1` vCPU and improves `2, 4, 8`-vCPU p50 latency to
   `3.205 / 3.518 / 4.796 ms`
   (`1.07x / 1.04x / 1.10x` vs. `c7f08785`).
2. **Scoped `2 MiB` Opportunistic Anonymous THP & `futex` Contention:**
   On `mem` (`64 MiB` `>= 8 MiB`/worker `mmap` + `16,384` page touches + `munmap`),
   `2, 4, 8`-vCPU p50 holds at
   `1.785 / 1.359 / 1.777 ms`,
   peaking at **`42662.63 MiB/s`** at `4` vCPUs (while `1`-vCPU
   preserves `4 KiB` faults at `31.061 ms` and `snapshot-restore`
   runs in `1.350 ms`). On `2`-vCPU `futex`,
   p50 latency improves **`2.24x`**
   vs. `c7f08785` (`25.696 -> 11.476 ms`,
   `KVM Exits` `-39.9%`).
3. **KVM Steal-Time Preemption Yield, Broadcast Shared-PT Shootdowns, & `pipeline` Scaling:**
   Combining `MSR_KVM_STEAL_TIME` (`0x4b56_4d03`) + `KVM_HC_SCHED_YIELD` (`11`),
   `4..64 KiB` VMA recycling, zero-lock syscall-exit signals, spinlock `pipe.c`
   rings, and conservative broadcast (`~0ULL`) shared-PT shootdowns during
   `vfork`/`execve` page-table teardown delivers `13.330 ms`
   p50 on `8`-vCPU `pipeline` (**`12.24x`**
   faster than the stopped-machine baseline `163.107 ms`,
   `KVM Exits` `-56.0%`,
   host CPU `-91.4%`),
   while `pipeline-pipe` scales positively across `2, 4, 6, 8` vCPUs
   (`1.20x / 1.59x / 1.57x / 1.51x`,
   peaking at **`8864.29 pipelines/s`** at `4`v).
4. **Compute, Work Stealing, `hostio`, UDP `net`, & Dormant-AP Elision:**
   `compute` scales `1.94x / 3.84x / 5.87x`
   (`2575.62 Mops/s` at `8`v, `-15.4%`
   fewer `KVM Exits` than `c7f08785`), and `skew` scales
   `1.91x / 3.74x / 6.50x`
   (`2896.17 Mops/s`, `-30.6%`
   fewer `KVM Exits` than `c7f08785`). `hostio` scales
   `1.15x / 1.48x / 1.42x`
   (peaking at `18732.12 ops/s` / `292.69 MiB/s` at `4`v;
   `29.48x` vs. baseline at `8`v),
   UDP `net` scales `2.28x / 2.42x / 2.01x`
   (`30235.69 dgrams/s` at `4`v; `30.22x` vs. baseline at `8`v),
   and `idle-step` runs in `0.020–0.030 ms` p50
   (`40.86x` faster at `8`v).
5. **Backend-Neutral `PausedMachine` v3 (`move` & `python-boot`):**
   Upgrades live migration and cold restore to `PausedMachine` v3 (`PAUSED_MACHINE_FORMAT_VERSION = 3`).
   On `move` (`32 MiB` scratch), in-place live move p50 runs in **sub-`25 ms` across
   all vCPU counts (`23.979 / 22.855 / 24.713 ms`
   at `2 / 4 / 8`v)**, cold restore p50 runs in
   `14.215–16.573 ms`, and `8`v
   `move` host CPU drops `-56.1%`
   vs. `c7f08785`. On `2, 4, 8`-vCPU `python-boot`, cold-boot p50 runs in
   `274.768 / 280.631 / 281.185 ms`
   (`1.81x / 1.76x / 1.77x`
   vs. baseline) and `Restore Cold` completes in
   `63.453 / 63.583 / 65.358 ms`
   (`78.2%–78.5%` sparse RAM saved).

---

## Optimized Suite Measurements (`153292cc` + `87f10b19` + `f432a512` + `3882accb`)

### Latency, Throughput, and Multi-vCPU Scaling

| Suite | vCPUs | Iters | min (ms) | p50 (ms) | p95 (ms) | p99 (ms) | Throughput | MiB/s | Scale vs 1v | CPUs | Digest |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---|---|
| `compute` | 1 | 8 | 98.015 | 98.094 | 99.147 | 99.147 | 438.58 Mops/s | 10.16 | 1.00x | `0x1` | `0xefde3c691f226b7d` |
| `compute` | 2 | 8 | 50.258 | 50.675 | 50.895 | 50.895 | 851.85 Mops/s | 19.74 | 1.94x | `0x3` | `0xefde3c691f226b7d` |
| `compute` | 4 | 8 | 25.489 | 25.514 | 25.816 | 25.816 | 1686.06 Mops/s | 39.07 | 3.84x | `0xf` | `0xefde3c691f226b7d` |
| `compute` | 8 | 8 | 16.207 | 16.685 | 17.919 | 17.919 | 2575.62 Mops/s | 59.68 | 5.87x | `0xff` | `0xefde3c691f226b7d` |
| `skew` | 1 | 8 | 210.608 | 210.907 | 212.674 | 212.674 | 445.24 Mops/s | 11.24 | 1.00x | `0x1` | `0x6af822981da6d9f6` |
| `skew` | 2 | 8 | 110.288 | 110.487 | 111.666 | 111.666 | 850.22 Mops/s | 21.47 | 1.91x | `0x3` | `0x6af822981da6d9f6` |
| `skew` | 4 | 8 | 56.363 | 56.506 | 56.596 | 56.596 | 1664.60 Mops/s | 42.03 | 3.74x | `0xf` | `0x6af822981da6d9f6` |
| `skew` | 8 | 8 | 32.245 | 32.345 | 33.402 | 33.402 | 2896.17 Mops/s | 73.12 | 6.50x | `0xff` | `0x6af822981da6d9f6` |
| `pipeline` | 1 | 8 | 5.629 | 5.652 | 5.718 | 5.718 | 2821.10 pipelines/s | 88.16 | 1.00x | `0x1` | `0x80805fbe82324911` |
| `pipeline` | 2 | 8 | 11.629 | 11.697 | 12.112 | 12.112 | 1358.78 pipelines/s | 42.46 | 0.48x | `0x3` | `0x80805fbe82324911` |
| `pipeline` | 4 | 8 | 10.873 | 10.993 | 11.450 | 11.450 | 1446.69 pipelines/s | 45.21 | 0.51x | `0xf` | `0x80805fbe82324911` |
| `pipeline` | 8 | 8 | 12.896 | 13.330 | 13.955 | 13.955 | 1193.23 pipelines/s | 37.29 | 0.42x | `0xff` | `0x80805fbe82324911` |
| `hostio` | 1 | 8 | 4.995 | 5.033 | 5.076 | 5.076 | 12694.26 ops/s | 198.35 | 1.00x | `0x1` | `0x53e7bd1dbb0a6f49` |
| `hostio` | 2 | 8 | 4.189 | 4.351 | 4.538 | 4.538 | 14559.85 ops/s | 227.50 | 1.15x | `0x3` | `0x53e7bd1dbb0a6f49` |
| `hostio` | 4 | 8 | 2.979 | 3.274 | 3.893 | 3.893 | 18732.12 ops/s | 292.69 | 1.48x | `0xf` | `0x53e7bd1dbb0a6f49` |
| `hostio` | 8 | 8 | 3.126 | 3.482 | 3.801 | 3.801 | 18075.36 ops/s | 282.43 | 1.42x | `0xff` | `0x53e7bd1dbb0a6f49` |
| `net` | 1 | 8 | 4.821 | 4.904 | 5.243 | 5.243 | 12519.49 dgrams/s | 24.45 | 1.00x | `0x1` | `0x6d323ed640f25384` |
| `net` | 2 | 8 | 1.917 | 2.114 | 3.552 | 3.552 | 28526.21 dgrams/s | 55.72 | 2.28x | `0x3` | `0x6d323ed640f25384` |
| `net` | 4 | 8 | 1.696 | 1.857 | 3.717 | 3.717 | 30235.69 dgrams/s | 59.05 | 2.42x | `0xf` | `0x6d323ed640f25384` |
| `net` | 8 | 8 | 2.068 | 2.398 | 3.251 | 3.251 | 25110.98 dgrams/s | 49.04 | 2.01x | `0xff` | `0x6d323ed640f25384` |
| `idle-step` | 1 | 8 | 0.020 | 0.020 | 0.034 | 0.034 | 41291.39 steps/s | 0.00 | 1.00x | `0x1` | `0x600d5afecafe0001` |
| `idle-step` | 2 | 8 | 0.027 | 0.027 | 0.035 | 0.035 | 33618.95 steps/s | 0.00 | 0.81x | `0x1` | `0x600d5afecafe0001` |
| `idle-step` | 4 | 8 | 0.028 | 0.028 | 0.052 | 0.052 | 30713.71 steps/s | 0.00 | 0.74x | `0x1` | `0x600d5afecafe0001` |
| `idle-step` | 8 | 8 | 0.029 | 0.030 | 0.058 | 0.058 | 27885.64 steps/s | 0.00 | 0.68x | `0x1` | `0x600d5afecafe0001` |
| `move` | 2 | 24 | 22.703 | 33.183 | 42.220 | 46.615 | 30.84 moves/s | 61.68 | - | `0x3` | `0xbeddaeca547491e9` |
| `move` | 4 | 24 | 21.178 | 35.025 | 42.542 | 44.846 | 30.10 moves/s | 60.19 | - | `0xf` | `0xbeddaeca547491e9` |
| `move` | 8 | 24 | 23.392 | 37.370 | 46.778 | 53.307 | 27.57 moves/s | 55.15 | - | `0xff` | `0xbeddaeca547491e9` |
| `python-boot` | 1 | 5 | 248.642 | 249.680 | 249.798 | 249.798 | 3.82 boots/s | 0.00 | 1.00x | `0x1` | `0x000000000000006e` |
| `python-boot` | 2 | 5 | 271.978 | 274.768 | 276.330 | 276.330 | 3.51 boots/s | 0.00 | 0.92x | `0x3` | `0x000000000000006e` |
| `python-boot` | 4 | 5 | 278.959 | 280.631 | 295.573 | 295.573 | 3.40 boots/s | 0.00 | 0.89x | `0xf` | `0x000000000000006e` |
| `python-boot` | 8 | 5 | 280.871 | 281.185 | 308.667 | 308.667 | 3.37 boots/s | 0.00 | 0.88x | `0xff` | `0x000000000000006e` |

### Host Process CPU vs. KVM Hardware Exits vs. Host Steps

| Suite | vCPUs | User+Sys CPU (ms) | CPU % Wall | Host Steps | Host CBs | KVM Exits | IO Exits | Halt Exits | IRQ Exits | Sig Exits | TLB Flush | PF Fixed |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `compute` | 1 | 787.43 | 100.0% | 8 | 0 | 846 | 8 | 0 | 838 | 0 | 0 | 0 |
| `compute` | 2 | 789.69 | 194.8% | 8 | 0 | 912 | 48 | 0 | 824 | 0 | 1 | 0 |
| `compute` | 4 | 787.15 | 384.4% | 8 | 0 | 1148 | 152 | 0 | 852 | 0 | 1 | 0 |
| `compute` | 8 | 897.81 | 669.8% | 8 | 0 | 1942 | 275 | 0 | 1225 | 0 | 0 | 0 |
| `skew` | 1 | 1690.38 | 100.0% | 8 | 0 | 1708 | 8 | 0 | 1700 | 0 | 0 | 0 |
| `skew` | 2 | 1693.75 | 191.4% | 8 | 0 | 2032 | 133 | 0 | 1778 | 0 | 3 | 0 |
| `skew` | 4 | 1701.58 | 376.4% | 8 | 0 | 2899 | 285 | 0 | 2122 | 0 | 0 | 0 |
| `skew` | 8 | 1974.73 | 760.0% | 8 | 0 | 6006 | 518 | 0 | 3643 | 0 | 0 | 2 |
| `pipeline` | 1 | 45.57 | 100.4% | 8 | 0 | 823 | 8 | 0 | 45 | 0 | 0 | 2 |
| `pipeline` | 2 | 181.44 | 192.6% | 8 | 0 | 8365 | 2346 | 0 | 2000 | 0 | 1 | 6 |
| `pipeline` | 4 | 321.11 | 362.9% | 8 | 0 | 14426 | 2779 | 0 | 3884 | 0 | 0 | 6 |
| `pipeline` | 8 | 649.52 | 605.5% | 8 | 0 | 27322 | 6246 | 0 | 5928 | 0 | 2 | 6 |
| `hostio` | 1 | 40.51 | 100.4% | 16 | 16 | 1578 | 1560 | 0 | 18 | 0 | 0 | 0 |
| `hostio` | 2 | 64.66 | 183.9% | 15 | 16 | 2780 | 2033 | 0 | 101 | 4 | 0 | 0 |
| `hostio` | 4 | 77.52 | 283.6% | 16 | 16 | 3148 | 2249 | 0 | 70 | 0 | 1 | 0 |
| `hostio` | 8 | 115.29 | 407.0% | 15 | 16 | 4424 | 2796 | 0 | 147 | 0 | 5 | 0 |
| `net` | 1 | 51.48 | 125.9% | 1058 | 0 | 1086 | 1075 | 0 | 11 | 0 | 0 | 0 |
| `net` | 2 | 36.23 | 201.8% | 8 | 0 | 1310 | 1252 | 0 | 12 | 0 | 0 | 0 |
| `net` | 4 | 49.88 | 294.5% | 8 | 0 | 1672 | 1518 | 0 | 20 | 0 | 8 | 0 |
| `net` | 8 | 80.89 | 396.7% | 8 | 0 | 2238 | 1810 | 0 | 61 | 0 | 65 | 0 |
| `idle-step` | 1 | 0.33 | 172.4% | 8 | 0 | 8 | 8 | 0 | 0 | 0 | 0 | 0 |
| `idle-step` | 2 | 0.41 | 173.6% | 8 | 0 | 8 | 8 | 0 | 0 | 0 | 0 | 0 |
| `idle-step` | 4 | 0.49 | 186.2% | 8 | 0 | 8 | 8 | 0 | 0 | 0 | 0 | 0 |
| `idle-step` | 8 | 0.60 | 210.2% | 8 | 0 | 9 | 8 | 0 | 1 | 0 | 0 | 0 |
| `move` | 2 | 753.92 | 85.1% | 25 | 0 | 15458 | 3283 | 0 | 3244 | 0 | 96 | 2469 |
| `move` | 4 | 919.95 | 102.6% | 25 | 0 | 19334 | 2722 | 0 | 4498 | 0 | 193 | 2830 |
| `move` | 8 | 1517.36 | 151.7% | 25 | 0 | 27043 | 3556 | 0 | 6656 | 0 | 432 | 3513 |
| `python-boot` | 1 | 1256.61 | 95.9% | 5 | 0 | 26728 | 115 | 0 | 1068 | 0 | 10 | 25190 |
| `python-boot` | 2 | 1386.15 | 97.4% | 5 | 0 | 8972 | 268 | 0 | 1308 | 0 | 20 | 5025 |
| `python-boot` | 4 | 1445.62 | 98.4% | 5 | 0 | 10594 | 317 | 0 | 1364 | 0 | 40 | 6025 |
| `python-boot` | 8 | 1472.86 | 99.3% | 5 | 0 | 13722 | 355 | 0 | 1453 | 0 | 86 | 8005 |

### Work-Stealing Balance (`skew`)

| vCPUs | Baseline Hottest vCPU Share | Optimized Hottest vCPU Share | Ideal Share | Baseline vs 1v | Optimized vs 1v |
|---:|---:|---:|---:|---:|---:|
| 1 | 100% | 100% | 100.0% | 1.00x | 1.00x |
| 2 | 89% | 50% | 50.0% | 1.12x | 1.91x |
| 4 | 84% | 26% | 25.0% | 1.19x | 3.74x |
| 8 | 42% | 13% | 12.5% | 2.18x | 6.50x |

### `PausedMachine` Live Move & Cold-Boot Lifecycle Breakdown

| Suite | vCPUs | Startup (ms) | Capture p50 (ms) | Resume In-Place p50 (ms) | Restore Cold p50 (ms) | Move In-Place p50 / p99 (ms) | Meta (KiB) | Sparse Img (KiB) | Sparse Scratch (KiB) | Total (KiB) | Sparse Ratio |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `idle-step` | 1 | 9.33 | - | - | - | - | - | - | - | - | - |
| `idle-step` | 2 | 22.95 | - | - | - | - | - | - | - | - | - |
| `idle-step` | 4 | 27.12 | - | - | - | - | - | - | - | - | - |
| `idle-step` | 8 | 36.99 | - | - | - | - | - | - | - | - | - |
| `move` | 2 | 22.31 | 24.350 | 8.719 | 14.215 | 23.979 / 30.043 | 32.8 | 1228.2 | 6412.3 | 7673.4 | 4.27x (76.6% saved) |
| `move` | 4 | 27.82 | 25.712 | 9.352 | 14.953 | 22.855 / 31.841 | 57.0 | 1284.2 | 6852.3 | 8193.6 | 4.00x (75.0% saved) |
| `move` | 8 | 35.94 | 26.483 | 10.899 | 16.573 | 24.713 / 32.106 | 105.4 | 1392.4 | 7688.3 | 9186.1 | 3.57x (72.0% saved) |
| `python-boot` | 1 | 249.68 | - | - | - | - | - | - | - | - | - |
| `python-boot` | 2 | 274.77 | 117.238 | 56.400 | 63.453 | 107.965 / 107.965 | 32.9 | 1236.2 | 55184.5 | 56453.6 | 4.64x (78.5% saved) |
| `python-boot` | 4 | 280.63 | 119.890 | 57.999 | 63.583 | 101.630 / 101.630 | 57.2 | 1292.2 | 55392.5 | 56741.9 | 4.62x (78.4% saved) |
| `python-boot` | 8 | 281.18 | 119.210 | 58.778 | 65.358 | 102.625 / 102.625 | 105.5 | 1340.3 | 55720.5 | 57166.2 | 4.59x (78.2% saved) |

### Hyperlight SMP Per-Port Exit, MSI, & Dormant-AP Telemetry

| Suite | vCPUs | VM Exits | VirtqNotify | Halt | SendIpi | ParkVcpu | Kick EINTR | Scalar OUT | Signal MSIs | Coalesced IPIs | Dormant AP Epochs |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `compute` | 2 | 48 | 0 | 8 | 24 | 16 | 0 | 24 | 24 | 0 | 0 |
| `compute` | 4 | 152 | 0 | 8 | 78 | 66 | 0 | 74 | 102 | 0 | 0 |
| `compute` | 8 | 275 | 0 | 8 | 143 | 124 | 0 | 132 | 353 | 0 | 0 |
| `skew` | 2 | 133 | 0 | 8 | 93 | 32 | 0 | 40 | 93 | 0 | 0 |
| `skew` | 4 | 285 | 0 | 8 | 197 | 80 | 0 | 88 | 430 | 0 | 0 |
| `skew` | 8 | 518 | 0 | 8 | 361 | 149 | 0 | 157 | 1726 | 0 | 0 |
| `pipeline` | 2 | 2346 | 0 | 8 | 2120 | 218 | 0 | 226 | 2118 | 2 | 0 |
| `pipeline` | 4 | 2779 | 0 | 8 | 2345 | 426 | 0 | 434 | 4159 | 9 | 0 |
| `pipeline` | 8 | 6246 | 0 | 8 | 4178 | 2060 | 0 | 2069 | 8256 | 80 | 0 |
| `hostio` | 2 | 2037 | 1364 | 23 | 328 | 318 | 4 | 341 | 328 | 0 | 10 |
| `hostio` | 4 | 2249 | 1396 | 24 | 419 | 410 | 0 | 434 | 420 | 1 | 44 |
| `hostio` | 8 | 2796 | 1288 | 23 | 745 | 740 | 0 | 763 | 771 | 11 | 99 |
| `net` | 2 | 1252 | 1205 | 8 | 23 | 16 | 0 | 24 | 23 | 0 | 0 |
| `net` | 4 | 1518 | 1383 | 8 | 66 | 61 | 0 | 69 | 67 | 0 | 0 |
| `net` | 8 | 1810 | 1464 | 8 | 171 | 167 | 0 | 175 | 185 | 0 | 0 |
| `idle-step` | 2 | 8 | 0 | 8 | 0 | 0 | 0 | 8 | 0 | 0 | 8 |
| `idle-step` | 4 | 8 | 0 | 8 | 0 | 0 | 0 | 8 | 0 | 0 | 24 |
| `idle-step` | 8 | 8 | 0 | 8 | 0 | 0 | 0 | 8 | 0 | 0 | 56 |
| `move` | 2 | 3283 | 0 | 25 | 3206 | 52 | 0 | 77 | 3205 | 1 | 0 |
| `move` | 4 | 2722 | 0 | 25 | 2451 | 246 | 0 | 271 | 4513 | 3 | 0 |
| `move` | 8 | 3556 | 0 | 25 | 3093 | 438 | 0 | 463 | 6032 | 2 | 0 |
| `python-boot` | 2 | 268 | 105 | 10 | 84 | 64 | 0 | 74 | 84 | 0 | 0 |
| `python-boot` | 4 | 317 | 105 | 10 | 96 | 91 | 0 | 101 | 96 | 0 | 0 |
| `python-boot` | 8 | 355 | 105 | 10 | 95 | 110 | 0 | 120 | 95 | 0 | 20 |

### Split-`pipeline` Attribution (`pipeline-exec` vs. `pipeline-pipe` vs. `pipeline`)

| Suite | vCPUs | p50 (ms) | Throughput | Scale vs 1v | User+Sys CPU (ms) | Port VM Exits | SendIpi | ParkVcpu | Signal MSIs | KVM Exits | Digest |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---|
| `pipeline-exec` | 1 | 2.200 | 21740.42 execs/s | 1.00x | 17.84 | - | - | - | - | 794 | `0xbf7379622a8ac5ed` |
| `pipeline-exec` | 2 | 7.462 | 6421.99 execs/s | 0.30x | 118.72 | 1434 | 1267 | 157 | 1267 | 5757 | `0xbf7379622a8ac5ed` |
| `pipeline-exec` | 4 | 8.549 | 5592.94 execs/s | 0.26x | 260.22 | 2203 | 1736 | 459 | 3011 | 11230 | `0xbf7379622a8ac5ed` |
| `pipeline-exec` | 6 | 8.598 | 5459.68 execs/s | 0.25x | 381.88 | 3341 | 2379 | 954 | 4658 | 16364 | `0xbf7379622a8ac5ed` |
| `pipeline-exec` | 8 | 9.792 | 4874.41 execs/s | 0.22x | 500.20 | 5008 | 3087 | 1913 | 5897 | 20686 | `0xbf7379622a8ac5ed` |
| `pipeline-pipe` | 1 | 2.846 | 5585.64 pipelines/s | 1.00x | 23.09 | - | - | - | - | 31 | `0x80805fbe82324911` |
| `pipeline-pipe` | 2 | 2.366 | 6720.78 pipelines/s | 1.20x | 34.17 | 328 | 192 | 128 | 192 | 662 | `0x80805fbe82324911` |
| `pipeline-pipe` | 4 | 1.799 | 8864.29 pipelines/s | 1.59x | 38.69 | 419 | 251 | 160 | 227 | 818 | `0x80805fbe82324911` |
| `pipeline-pipe` | 6 | 1.826 | 8764.97 pipelines/s | 1.57x | 51.59 | 621 | 350 | 263 | 330 | 1204 | `0x80805fbe82324911` |
| `pipeline-pipe` | 8 | 1.855 | 8414.40 pipelines/s | 1.51x | 62.17 | 736 | 403 | 325 | 374 | 1414 | `0x80805fbe82324911` |
| `pipeline` | 1 | 5.641 | 2817.64 pipelines/s | 1.00x | 45.63 | - | - | - | - | 826 | `0x80805fbe82324911` |
| `pipeline` | 2 | 11.632 | 1369.92 pipelines/s | 0.49x | 179.86 | 2377 | 2122 | 247 | 2122 | 8435 | `0x80805fbe82324911` |
| `pipeline` | 4 | 11.465 | 1369.04 pipelines/s | 0.49x | 338.17 | 2931 | 2441 | 482 | 4227 | 14657 | `0x80805fbe82324911` |
| `pipeline` | 6 | 12.473 | 1142.03 pipelines/s | 0.41x | 567.85 | 4539 | 3346 | 1185 | 6534 | 21832 | `0x80805fbe82324911` |
| `pipeline` | 8 | 13.733 | 1094.43 pipelines/s | 0.39x | 712.51 | 6570 | 4271 | 2291 | 8615 | 28547 | `0x80805fbe82324911` |

### Opt-In Diagnostic Suites (`mem`, `futex`, `net-tcp`, `net-tcp-pingpong`, `snapshot-restore`: `c7f08785` vs. `153292cc`)

| Suite | vCPUs | Before p50 (ms) | After p50 (ms) | Speedup | After Throughput | After MiB/s | Host Steps (`Before -> After`) | VirtqNotify (`Before -> After`) | KVM Exits (`c7f08785 -> 153292cc`) | Digest |
|---|---:|---:|---:|---:|---:|---:|---|---|---|---|
| `mem` | 1 | 31.364 | 31.061 | **1.01x** | 525528.61 pages/s | 2052.85 | 8 -> 8 | - | 276 -> 263 (-4.7%) | `0xb63c5240547d06cc` |
| `mem` | 2 | 1.865 | 1.785 | **1.05x** | 7729643.18 pages/s | 30193.92 | 8 -> 8 | - | 142 -> 141 (-0.7%) | `0xb63c5240547d06cc` |
| `mem` | 4 | 1.311 | 1.359 | **0.96x** | 10921633.66 pages/s | 42662.63 | 8 -> 8 | - | 478 -> 516 (+7.9%) | `0xb63c5240547d06cc` |
| `mem` | 8 | 1.626 | 1.777 | **0.91x** | 8767183.69 pages/s | 34246.81 | 8 -> 8 | - | 1227 -> 1293 (+5.4%) | `0xb63c5240547d06cc` |
| `futex` | 1 | 0.107 | 0.107 | **1.00x** | 4505009.84 ops/s | 0.00 | 8 -> 8 | - | 9 -> 9 (+0.0%) | `0x15cae58d05e95fde` |
| `futex` | 2 | 25.696 | 11.476 | **2.24x** | 30145.16 ops/s | 0.00 | 8 -> 8 | - | 21466 -> 12901 (-39.9%) | `0x15cae58d05e95fde` |
| `futex` | 4 | 24.340 | 22.544 | **1.08x** | 21201.43 ops/s | 0.00 | 8 -> 8 | - | 24277 -> 22493 (-7.3%) | `0x15cae58d05e95fde` |
| `futex` | 8 | 26.370 | 27.384 | **0.96x** | 18468.75 ops/s | 0.00 | 8 -> 8 | - | 28998 -> 28802 (-0.7%) | `0x15cae58d05e95fde` |
| `net-tcp` | 1 | 1.998 | 1.964 | **1.02x** | 127413.34 frames/s | 248.85 | 175 -> 170 | - | 342 -> 338 (-1.2%) | `0x5c7811fa3f1f9a43` |
| `net-tcp` | 2 | 3.440 | 3.205 | **1.07x** | 78303.78 frames/s | 152.94 | 20 -> 23 | 628 -> 517 (-17.7%) | 1439 -> 1302 (-9.5%) | `0x5c7811fa3f1f9a43` |
| `net-tcp` | 4 | 3.645 | 3.518 | **1.04x** | 71688.96 frames/s | 140.02 | 19 -> 22 | 1009 -> 943 (-6.5%) | 1869 -> 1835 (-1.8%) | `0x5c7811fa3f1f9a43` |
| `net-tcp` | 8 | 5.253 | 4.796 | **1.10x** | 52502.82 frames/s | 102.54 | 12 -> 14 | 1991 -> 2078 (+4.4%) | 3200 -> 3370 (+5.3%) | `0x5c7811fa3f1f9a43` |
| `net-tcp-pingpong` | 1 | 16.051 | 13.603 | **1.18x** | 18823.95 frames/s | 36.77 | 2096 -> 2095 | - | 4194 -> 4182 (-0.3%) | `0x5c7811fa3f1f9a43` |
| `net-tcp-pingpong` | 2 | 20.130 | 18.902 | **1.06x** | 13896.20 frames/s | 27.14 | 192 -> 230 | 2256 -> 868 (-61.5%) | 13896 -> 12660 (-8.9%) | `0x5c7811fa3f1f9a43` |
| `net-tcp-pingpong` | 4 | 13.243 | 13.239 | **1.00x** | 18964.03 frames/s | 37.04 | 45 -> 79 | 2432 -> 1538 (-36.8%) | 12182 -> 11609 (-4.7%) | `0x5c7811fa3f1f9a43` |
| `net-tcp-pingpong` | 8 | 15.848 | 16.830 | **0.94x** | 15138.35 frames/s | 29.57 | 166 -> 165 | 2780 -> 2576 (-7.3%) | 13947 -> 14326 (+2.7%) | `0x5c7811fa3f1f9a43` |
| `snapshot-restore` | 1 | 1.219 | 1.350 | **0.90x** | 132.49 restores/s | 0.00 | 8 -> 8 | - | 449 -> 436 (-2.9%) | `0x600d5afecafe0001` |

---

## Baseline vs. Optimized Delta Tables

### Throughput Speedup, Latency Reduction, Exit Reduction, & CPU Savings

| Suite | vCPUs | Before p50 (ms) | After p50 (ms) | Speedup | Before Throughput | After Throughput | KVM Exits Delta | Host CPU Delta |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| `compute` | 1 | 101.223 | 98.094 | **1.03x** | 425.88 Mops/s | 438.58 Mops/s | 883 -> 846 (-4.2%) | 810.93 -> 787.43 ms (-2.9%) |
| `compute` | 2 | 52.948 | 50.675 | **1.04x** | 815.22 Mops/s | 851.85 Mops/s | 955 -> 912 (-4.5%) | 820.15 -> 789.69 ms (-3.7%) |
| `compute` | 4 | 27.656 | 25.514 | **1.08x** | 1557.21 Mops/s | 1686.06 Mops/s | 1322 -> 1148 (-13.2%) | 833.29 -> 787.15 ms (-5.5%) |
| `compute` | 8 | 19.898 | 16.685 | **1.19x** | 2160.22 Mops/s | 2575.62 Mops/s | 2512 -> 1942 (-22.7%) | 1003.42 -> 897.81 ms (-10.5%) |
| `skew` | 1 | 217.173 | 210.907 | **1.03x** | 433.02 Mops/s | 445.24 Mops/s | 1863 -> 1708 (-8.3%) | 1738.05 -> 1690.38 ms (-2.7%) |
| `skew` | 2 | 194.042 | 110.487 | **1.76x** | 483.95 Mops/s | 850.22 Mops/s | 3496 -> 2032 (-41.9%) | 3105.43 -> 1693.75 ms (-45.5%) |
| `skew` | 4 | 182.514 | 56.506 | **3.23x** | 515.14 Mops/s | 1664.60 Mops/s | 4214 -> 2899 (-31.2%) | 3121.00 -> 1701.58 ms (-45.5%) |
| `skew` | 8 | 99.046 | 32.345 | **3.06x** | 942.75 Mops/s | 2896.17 Mops/s | 7425 -> 6006 (-19.1%) | 2684.45 -> 1974.73 ms (-26.4%) |
| `pipeline` | 1 | 11.221 | 5.652 | **1.99x** | 1419.88 pipelines/s | 2821.10 pipelines/s | 878 -> 823 (-6.3%) | 90.31 -> 45.57 ms (-49.5%) |
| `pipeline` | 2 | 65.457 | 11.697 | **5.60x** | 238.56 pipelines/s | 1358.78 pipelines/s | 15913 -> 8365 (-47.4%) | 938.47 -> 181.44 ms (-80.7%) |
| `pipeline` | 4 | 103.220 | 10.993 | **9.39x** | 155.16 pipelines/s | 1446.69 pipelines/s | 26851 -> 14426 (-46.3%) | 2853.24 -> 321.11 ms (-88.7%) |
| `pipeline` | 8 | 163.107 | 13.330 | **12.24x** | 97.21 pipelines/s | 1193.23 pipelines/s | 62144 -> 27322 (-56.0%) | 7549.01 -> 649.52 ms (-91.4%) |
| `hostio` | 1 | 12.097 | 5.033 | **2.40x** | 5266.24 ops/s | 12694.26 ops/s | 1593 -> 1578 (-0.9%) | 87.15 -> 40.51 ms (-53.5%) |
| `hostio` | 2 | 60.023 | 4.351 | **13.79x** | 1069.02 ops/s | 14559.85 ops/s | 13741 -> 2780 (-79.8%) | 683.95 -> 64.66 ms (-90.5%) |
| `hostio` | 4 | 65.890 | 3.274 | **20.13x** | 962.19 ops/s | 18732.12 ops/s | 23135 -> 3148 (-86.4%) | 1104.33 -> 77.52 ms (-93.0%) |
| `hostio` | 8 | 102.648 | 3.482 | **29.48x** | 625.98 ops/s | 18075.36 ops/s | 38295 -> 4424 (-88.4%) | 2673.90 -> 115.29 ms (-95.7%) |
| `net` | 1 | 6.971 | 4.904 | **1.42x** | 8914.22 dgrams/s | 12519.49 dgrams/s | 2096 -> 1086 (-48.2%) | 62.49 -> 51.48 ms (-17.6%) |
| `net` | 2 | 53.109 | 2.114 | **25.12x** | 1113.38 dgrams/s | 28526.21 dgrams/s | 10496 -> 1310 (-87.5%) | 688.07 -> 36.23 ms (-94.7%) |
| `net` | 4 | 53.806 | 1.857 | **28.97x** | 1192.09 dgrams/s | 30235.69 dgrams/s | 14722 -> 1672 (-88.6%) | 928.95 -> 49.88 ms (-94.6%) |
| `net` | 8 | 72.460 | 2.398 | **30.22x** | 862.08 dgrams/s | 25110.98 dgrams/s | 16806 -> 2238 (-86.7%) | 1832.39 -> 80.89 ms (-95.6%) |
| `idle-step` | 1 | 0.030 | 0.020 | **1.51x** | 30626.70 steps/s | 41291.39 steps/s | 16 -> 8 (-50.0%) | 0.41 -> 0.33 ms (-19.1%) |
| `idle-step` | 2 | 0.298 | 0.027 | **10.91x** | 3045.86 steps/s | 33618.95 steps/s | 56 -> 8 (-85.7%) | 4.05 -> 0.41 ms (-89.8%) |
| `idle-step` | 4 | 0.521 | 0.028 | **18.62x** | 1829.56 steps/s | 30713.71 steps/s | 137 -> 8 (-94.2%) | 9.76 -> 0.49 ms (-95.0%) |
| `idle-step` | 8 | 1.211 | 0.030 | **40.86x** | 805.16 steps/s | 27885.64 steps/s | 310 -> 9 (-97.1%) | 31.39 -> 0.60 ms (-98.1%) |
| `move` | 2 | 39.412 | 33.183 | **1.19x** | 25.92 moves/s | 30.84 moves/s | 28343 -> 15458 (-45.5%) | 1029.32 -> 753.92 ms (-26.8%) |
| `move` | 4 | 41.617 | 35.025 | **1.19x** | 24.59 moves/s | 30.10 moves/s | 31447 -> 19334 (-38.5%) | 1404.22 -> 919.95 ms (-34.5%) |
| `move` | 8 | 44.543 | 37.370 | **1.19x** | 23.96 moves/s | 27.57 moves/s | 38317 -> 27043 (-29.4%) | 2854.78 -> 1517.36 ms (-46.8%) |
| `python-boot` | 1 | 353.388 | 249.680 | **1.42x** | 2.62 boots/s | 3.82 boots/s | 88870 -> 26728 (-69.9%) | 1855.69 -> 1256.61 ms (-32.3%) |
| `python-boot` | 2 | 497.810 | 274.768 | **1.81x** | 1.95 boots/s | 3.51 boots/s | 91518 -> 8972 (-90.2%) | 2538.09 -> 1386.15 ms (-45.4%) |
| `python-boot` | 4 | 494.668 | 280.631 | **1.76x** | 1.95 boots/s | 3.40 boots/s | 91997 -> 10594 (-88.5%) | 2550.48 -> 1445.62 ms (-43.3%) |
| `python-boot` | 8 | 498.811 | 281.185 | **1.77x** | 1.94 boots/s | 3.37 boots/s | 92722 -> 13722 (-85.2%) | 2599.20 -> 1472.86 ms (-43.3%) |

### `PausedMachine` & Cold-Boot Lifecycle Deltas

| Suite | vCPUs | Startup Delta | Capture p50 Delta | Resume In-Place Delta | Restore Cold Delta | Move In-Place Delta | Sparse Payload Delta |
|---|---:|---:|---:|---:|---:|---:|---:|
| `idle-step` | 1 | 17.85 -> 9.33 ms (-47.7%) | - | - | - | - | - |
| `idle-step` | 2 | 30.98 -> 22.95 ms (-25.9%) | - | - | - | - | - |
| `idle-step` | 4 | 32.20 -> 27.12 ms (-15.8%) | - | - | - | - | - |
| `idle-step` | 8 | 34.87 -> 36.99 ms (+6.1%) | - | - | - | - | - |
| `move` | 2 | 30.00 -> 22.31 ms (-25.6%) | 29.56 -> 24.35 ms (-17.6%) | 10.03 -> 8.72 ms (-13.1%) | 16.18 -> 14.21 ms (-12.2%) | 29.26 -> 23.98 ms (-18.0%) | 7638347 -> 7857524 (+2.9%) |
| `move` | 4 | 31.79 -> 27.82 ms (-12.5%) | 30.78 -> 25.71 ms (-16.5%) | 10.89 -> 9.35 ms (-14.1%) | 17.22 -> 14.95 ms (-13.2%) | 30.62 -> 22.85 ms (-25.4%) | 8064563 -> 8390227 (+4.0%) |
| `move` | 8 | 35.71 -> 35.94 ms (+0.7%) | 31.88 -> 26.48 ms (-16.9%) | 11.83 -> 10.90 ms (-7.9%) | 18.28 -> 16.57 ms (-9.3%) | 30.54 -> 24.71 ms (-19.1%) | 8904664 -> 9406567 (+5.6%) |
| `python-boot` | 1 | 353.39 -> 249.68 ms (-29.3%) | - | - | - | - | - |
| `python-boot` | 2 | 497.81 -> 274.77 ms (-44.8%) | 193.78 -> 117.24 ms (-39.5%) | 116.21 -> 56.40 ms (-51.5%) | 214.69 -> 63.45 ms (-70.4%) | 245.65 -> 107.96 ms (-56.0%) | 50326989 -> 57808483 (+14.9%) |
| `python-boot` | 4 | 494.67 -> 280.63 ms (-43.3%) | 194.23 -> 119.89 ms (-38.3%) | 116.75 -> 58.00 ms (-50.3%) | 216.89 -> 63.58 ms (-70.7%) | 246.65 -> 101.63 ms (-58.8%) | 50589462 -> 58103719 (+14.9%) |
| `python-boot` | 8 | 498.81 -> 281.18 ms (-43.6%) | 195.41 -> 119.21 ms (-39.0%) | 117.50 -> 58.78 ms (-50.0%) | 215.37 -> 65.36 ms (-69.7%) | 250.35 -> 102.63 ms (-59.0%) | 51036163 -> 58538238 (+14.7%) |
