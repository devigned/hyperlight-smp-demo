# Linux KVM Multi-vCPU Benchmark Report: Baseline vs. Optimized SMP

Measured end-to-end performance comparison across `1, 2, 4, 8` vCPUs on Linux
x86-64 KVM (`enable_apicv=N`), comparing the stopped-machine correctness
baseline against the optimized multi-vCPU host/guest stack.

## Testbed and Dependency Tuples

- **Host OS / Kernel:** `linux` / `x86_64` (`7.0.0-1020-azure`)
- **Processor:** `INTEL(R) XEON(R) PLATINUM 8573C` (`8` vCPUs, `enable_apicv=N`)
- **Compiler:** `rustc 1.99.1` (`--release --features kvm-smp`)
- **CPython Initrd:** `python-conformance.cpio` (`71,412,736` B, SHA-256 `c355a2cf5d2eeb83fa278c288090c9520843d2f28224d9260f7c9eb93b3a5330`)

| Component | Baseline Revision | Optimized Revision |
|---|---|---|
| `devigned/hyperlight-unikraft` | `91f27a00f019ec431f8bbc97c39eb4869753ffeb` | `767c8f0c1f7b9ed456893bf146c42618927d75b4` |
| `devigned/hyperlight` | `6dac532ab75e7ca8f02220cafa52df80246d9d37` | `56fa34922d89083aec731500c31769f0723f644a` |
| `devigned/unikraft` | `d78e7f834eafe14af819455ed0d649489e8d9d5e` | `9700696f38adbba8339cbc665fef88f072393f0f` |
| `elfloader_hyperlight-x86_64` | `084f73dc…` (`978,504` B) | `75265cb1…` (`986,696` B) |

## Architectural Optimizations Evaluated

1. **Persistent `ApPool` & Dormant-AP Epoch Elision:** Replaces per-step OS
   thread spawning with persistent AP workers and skips entering untimed-parked
   APs that have zero pending wake bits, cutting `8`-vCPU quiescent `idle-step`
   latency from `1.211 ms` to `0.042 ms` (`28.72x`) and KVM exits from `310` to
   `8` (`-97.4%`).
2. **Non-Kicking Host Scratch Access:** Services `G2H` virtqueue reads/writes
   and host callbacks without kicking sibling running vCPUs out of `KVM_RUN` via
   `SIGRTMIN`, reducing kernel `kvm_exits.signal_exits` from `18,173 -> 0` on
   `8`-vCPU `pipeline` and `1,187 -> 0` on `8`-vCPU `move` (and per-port
   `Kick EINTR` counters exposed by `AppSandbox::kvm_smp_exit_stats()` from
   `28,455 -> 0` on `8`-vCPU `pipeline` and `13,696 -> 0` on `8`-vCPU `move`),
   speeding up `net` (`4.90x`–`9.85x`) and `hostio` (`3.01x`–`3.50x`).
3. **Cooperative Idle-AP Work Stealing (`schedcoop`):** Allows idle APs to steal
   runnable threads from sibling run queues across cooperative yields, reducing
   `skew` hottest-vCPU work share from `89% / 84% / 42%` to `50% / 26% / 13%`
   (matching ideal `50.0% / 25.0% / 12.5%`) and lifting `4`-vCPU `skew` scaling
   from `1.19x` to `3.72x` (`3.13x` wall speedup).
4. **`SealedKvmSmpInitrd` & 2 MiB EPT Cold-Boot Mapping:** Pre-seals the guest
   CPIO into an immutable `memfd` reused zero-copy across boots and
   `PausedMachine` restores while reducing EPT fault traffic (`pf_fixed`
   `-69.3%` on `python-boot`). On `8`-vCPU `move` (`32 MiB` scratch), cold
   startup dropped from `35.71 ms` to `25.27 ms` (`-29.2%`), cold
   `PausedMachine` restore p50 from `18.28 ms` to `17.35 ms` (`-5.1%`), and
   in-place live move p50 from `30.54 ms` to `25.58 ms` (`-16.2%`). On `8`-vCPU
   `python-boot` (`71.4 MiB` CPIO, `256 MiB` scratch), cold startup dropped from
   `498.81 ms` to `315.12 ms` (`1.58x`, `-36.8%`), cold `PausedMachine` restore
   p50 from `215.37 ms` to `59.66 ms` (`3.61x`, `-72.3%`), and in-place live
   move p50 from `250.35 ms` to `97.29 ms` (`2.57x`, `-61.1%`).

---

## Optimized Suite Measurements (`767c8f0c` + `56fa3492` + `9700696f`)

### Latency, Throughput, and Multi-vCPU Scaling

| Suite | vCPUs | Iters | min (ms) | p50 (ms) | p95 (ms) | p99 (ms) | Throughput | MiB/s | Scale vs 1v | CPUs | Digest |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---|---|
| `compute` | 1 | 8 | 99.757 | 100.996 | 101.486 | 101.486 | 428.11 Mops/s | 9.92 | 1.00x | `0x1` | `0xefde3c691f226b7d` |
| `compute` | 2 | 8 | 51.362 | 51.404 | 51.466 | 51.466 | 839.23 Mops/s | 19.45 | 1.96x | `0x3` | `0xefde3c691f226b7d` |
| `compute` | 4 | 8 | 26.211 | 26.251 | 26.778 | 26.778 | 1638.59 Mops/s | 37.97 | 3.83x | `0xf` | `0xefde3c691f226b7d` |
| `compute` | 8 | 8 | 17.194 | 17.235 | 17.447 | 17.447 | 2499.76 Mops/s | 57.92 | 5.84x | `0xff` | `0xefde3c691f226b7d` |
| `skew` | 1 | 8 | 217.043 | 217.220 | 217.366 | 217.366 | 433.06 Mops/s | 10.93 | 1.00x | `0x1` | `0x6af822981da6d9f6` |
| `skew` | 2 | 8 | 114.276 | 114.400 | 114.634 | 114.634 | 822.09 Mops/s | 20.76 | 1.90x | `0x3` | `0x6af822981da6d9f6` |
| `skew` | 4 | 8 | 58.228 | 58.313 | 58.618 | 58.618 | 1610.98 Mops/s | 40.67 | 3.72x | `0xf` | `0x6af822981da6d9f6` |
| `skew` | 8 | 8 | 33.711 | 33.753 | 33.854 | 33.854 | 2785.87 Mops/s | 70.34 | 6.43x | `0xff` | `0x6af822981da6d9f6` |
| `pipeline` | 1 | 8 | 11.145 | 11.202 | 11.346 | 11.346 | 1425.39 pipelines/s | 44.54 | 1.00x | `0x1` | `0x80805fbe82324911` |
| `pipeline` | 2 | 8 | 54.140 | 54.611 | 55.360 | 55.360 | 292.85 pipelines/s | 9.15 | 0.21x | `0x3` | `0x80805fbe82324911` |
| `pipeline` | 4 | 8 | 90.254 | 92.341 | 94.482 | 94.482 | 173.42 pipelines/s | 5.42 | 0.12x | `0xf` | `0x80805fbe82324911` |
| `pipeline` | 8 | 8 | 130.068 | 135.638 | 151.627 | 151.627 | 114.11 pipelines/s | 3.57 | 0.08x | `0xff` | `0x80805fbe82324911` |
| `hostio` | 1 | 8 | 12.098 | 12.204 | 12.577 | 12.577 | 5221.12 ops/s | 81.58 | 1.00x | `0x1` | `0x53e7bd1dbb0a6f49` |
| `hostio` | 2 | 8 | 18.607 | 19.954 | 20.699 | 20.699 | 3214.46 ops/s | 50.23 | 0.62x | `0x3` | `0x53e7bd1dbb0a6f49` |
| `hostio` | 4 | 8 | 17.873 | 18.822 | 19.278 | 19.278 | 3404.96 ops/s | 53.20 | 0.65x | `0xf` | `0x53e7bd1dbb0a6f49` |
| `hostio` | 8 | 8 | 26.803 | 32.173 | 44.780 | 44.780 | 1922.37 ops/s | 30.04 | 0.37x | `0xff` | `0x53e7bd1dbb0a6f49` |
| `net` | 1 | 8 | 7.180 | 7.375 | 7.692 | 7.692 | 8676.26 dgrams/s | 16.95 | 1.00x | `0x1` | `0x6d323ed640f25384` |
| `net` | 2 | 8 | 10.587 | 10.839 | 11.066 | 11.066 | 5906.56 dgrams/s | 11.54 | 0.68x | `0x3` | `0x6d323ed640f25384` |
| `net` | 4 | 8 | 8.318 | 9.117 | 10.106 | 10.106 | 6933.13 dgrams/s | 13.54 | 0.80x | `0xf` | `0x6d323ed640f25384` |
| `net` | 8 | 8 | 6.831 | 7.354 | 10.236 | 10.236 | 7464.85 dgrams/s | 14.58 | 0.86x | `0xff` | `0x6d323ed640f25384` |
| `idle-step` | 1 | 8 | 0.022 | 0.022 | 0.027 | 0.027 | 41913.56 steps/s | 0.00 | 1.00x | `0x1` | `0x600d5afecafe0001` |
| `idle-step` | 2 | 8 | 0.040 | 0.040 | 0.065 | 0.065 | 21855.48 steps/s | 0.00 | 0.52x | `0x1` | `0x600d5afecafe0001` |
| `idle-step` | 4 | 8 | 0.040 | 0.041 | 0.057 | 0.057 | 22112.58 steps/s | 0.00 | 0.53x | `0x1` | `0x600d5afecafe0001` |
| `idle-step` | 8 | 8 | 0.042 | 0.042 | 0.051 | 0.051 | 22043.67 steps/s | 0.00 | 0.53x | `0x1` | `0x600d5afecafe0001` |
| `move` | 2 | 24 | 24.735 | 34.686 | 42.750 | 48.023 | 29.13 moves/s | 58.26 | - | `0x3` | `0xbeddaeca547491e9` |
| `move` | 4 | 24 | 20.704 | 35.565 | 42.792 | 44.106 | 29.45 moves/s | 58.91 | - | `0xf` | `0xbeddaeca547491e9` |
| `move` | 8 | 24 | 23.514 | 39.034 | 48.447 | 49.332 | 27.05 moves/s | 54.10 | - | `0xff` | `0xbeddaeca547491e9` |
| `python-boot` | 1 | 5 | 247.211 | 247.448 | 250.017 | 250.017 | 3.87 boots/s | 0.00 | 1.00x | `0x1` | `0x000000000000006e` |
| `python-boot` | 2 | 5 | 311.542 | 311.752 | 315.006 | 315.006 | 3.11 boots/s | 0.00 | 0.80x | `0x3` | `0x000000000000006e` |
| `python-boot` | 4 | 5 | 310.863 | 312.528 | 313.651 | 313.651 | 3.12 boots/s | 0.00 | 0.80x | `0xf` | `0x000000000000006e` |
| `python-boot` | 8 | 5 | 312.636 | 315.119 | 317.930 | 317.930 | 3.09 boots/s | 0.00 | 0.80x | `0xff` | `0x000000000000006e` |

### Host Process CPU vs. KVM Hardware Exits vs. Host Steps

| Suite | vCPUs | User+Sys CPU (ms) | CPU % Wall | Host Steps | Host CBs | KVM Exits | IO Exits | Halt Exits | IRQ Exits | Sig Exits | TLB Flush | PF Fixed |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `compute` | 1 | 806.69 | 100.0% | 8 | 0 | 818 | 8 | 0 | 810 | 0 | 1 | 0 |
| `compute` | 2 | 801.97 | 194.9% | 8 | 0 | 898 | 48 | 0 | 810 | 0 | 0 | 0 |
| `compute` | 4 | 821.77 | 390.0% | 8 | 0 | 1183 | 123 | 0 | 914 | 0 | 0 | 0 |
| `compute` | 8 | 954.64 | 691.2% | 8 | 0 | 1930 | 249 | 0 | 1238 | 0 | 0 | 0 |
| `skew` | 1 | 1737.93 | 100.0% | 8 | 0 | 1749 | 8 | 0 | 1741 | 0 | 0 | 0 |
| `skew` | 2 | 1829.64 | 199.9% | 8 | 0 | 2109 | 104 | 0 | 1909 | 0 | 0 | 0 |
| `skew` | 4 | 1801.32 | 385.6% | 8 | 0 | 2944 | 245 | 0 | 2216 | 0 | 0 | 0 |
| `skew` | 8 | 2079.46 | 769.8% | 8 | 0 | 6222 | 468 | 0 | 3842 | 1 | 0 | 0 |
| `pipeline` | 1 | 90.02 | 100.2% | 8 | 0 | 862 | 8 | 0 | 86 | 0 | 0 | 0 |
| `pipeline` | 2 | 860.59 | 196.9% | 8 | 0 | 17422 | 4617 | 0 | 4899 | 0 | 1 | 2 |
| `pipeline` | 4 | 2857.21 | 387.1% | 8 | 0 | 37012 | 6013 | 0 | 11938 | 0 | 3 | 2 |
| `pipeline` | 8 | 7765.42 | 692.3% | 8 | 0 | 72261 | 15153 | 0 | 20387 | 0 | 24 | 2 |
| `hostio` | 1 | 87.66 | 89.4% | 1552 | 16 | 1585 | 1560 | 0 | 25 | 0 | 0 | 0 |
| `hostio` | 2 | 225.03 | 141.3% | 778 | 16 | 7506 | 3779 | 0 | 793 | 7 | 2 | 0 |
| `hostio` | 4 | 331.19 | 220.2% | 346 | 16 | 11727 | 5210 | 0 | 1492 | 5 | 5 | 0 |
| `hostio` | 8 | 964.09 | 362.0% | 189 | 16 | 25613 | 11043 | 0 | 2436 | 5 | 63 | 0 |
| `net` | 1 | 63.86 | 108.2% | 1554 | 0 | 2090 | 2073 | 0 | 17 | 0 | 0 | 0 |
| `net` | 2 | 118.55 | 136.8% | 790 | 0 | 3045 | 2268 | 0 | 72 | 6 | 1 | 0 |
| `net` | 4 | 157.29 | 213.0% | 414 | 0 | 4937 | 2763 | 0 | 351 | 27 | 9 | 0 |
| `net` | 8 | 204.30 | 297.9% | 193 | 0 | 4845 | 2824 | 0 | 263 | 44 | 71 | 0 |
| `idle-step` | 1 | 0.33 | 175.0% | 8 | 0 | 8 | 8 | 0 | 0 | 0 | 0 | 0 |
| `idle-step` | 2 | 0.55 | 151.3% | 8 | 0 | 9 | 8 | 0 | 1 | 0 | 0 | 0 |
| `idle-step` | 4 | 0.59 | 164.2% | 8 | 0 | 8 | 8 | 0 | 0 | 0 | 0 | 0 |
| `idle-step` | 8 | 0.68 | 187.6% | 8 | 0 | 8 | 8 | 0 | 0 | 0 | 0 | 0 |
| `move` | 2 | 830.12 | 86.4% | 25 | 0 | 13008 | 2780 | 0 | 2726 | 0 | 97 | 2118 |
| `move` | 4 | 976.07 | 105.6% | 25 | 0 | 18098 | 2915 | 0 | 4286 | 1 | 192 | 2338 |
| `move` | 8 | 1590.30 | 153.7% | 25 | 0 | 21698 | 3320 | 0 | 5634 | 0 | 394 | 2730 |
| `python-boot` | 1 | 1247.07 | 96.6% | 5 | 0 | 26834 | 115 | 0 | 1089 | 0 | 10 | 25275 |
| `python-boot` | 2 | 1578.87 | 98.1% | 5 | 0 | 30593 | 219 | 0 | 1422 | 0 | 22 | 26920 |
| `python-boot` | 4 | 1584.43 | 98.7% | 5 | 0 | 30732 | 263 | 0 | 1447 | 0 | 41 | 26965 |
| `python-boot` | 8 | 1611.76 | 99.5% | 5 | 0 | 30854 | 292 | 0 | 1512 | 0 | 92 | 27005 |

### Work-Stealing Balance (`skew`)

| vCPUs | Baseline Hottest vCPU Share | Optimized Hottest vCPU Share | Ideal Share | Baseline vs 1v | Optimized vs 1v |
|---:|---:|---:|---:|---:|---:|
| 1 | 100% | 100% | 100.0% | 1.00x | 1.00x |
| 2 | 89% | 50% | 50.0% | 1.12x | 1.90x |
| 4 | 84% | 26% | 25.0% | 1.19x | 3.72x |
| 8 | 42% | 13% | 12.5% | 2.18x | 6.43x |

### `PausedMachine` Live Move & Cold-Boot Lifecycle Breakdown

| Suite | vCPUs | Startup (ms) | Capture p50 (ms) | Resume In-Place p50 (ms) | Restore Cold p50 (ms) | Move In-Place p50 / p99 (ms) | Meta (KiB) | Sparse Img (KiB) | Sparse Scratch (KiB) | Total (KiB) | Sparse Ratio |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `idle-step` | 1 | 10.22 | - | - | - | - | - | - | - | - | - |
| `idle-step` | 2 | 22.23 | - | - | - | - | - | - | - | - | - |
| `idle-step` | 4 | 23.06 | - | - | - | - | - | - | - | - | - |
| `idle-step` | 8 | 24.71 | - | - | - | - | - | - | - | - | - |
| `move` | 2 | 20.94 | 25.453 | 9.069 | 15.411 | 25.691 / 29.341 | 30.9 | 1068.2 | 6368.3 | 7467.3 | 4.39x (77.2% saved) |
| `move` | 4 | 21.82 | 26.174 | 9.319 | 15.736 | 25.066 / 26.005 | 55.0 | 1104.2 | 6724.3 | 7883.5 | 4.16x (75.9% saved) |
| `move` | 8 | 25.27 | 28.193 | 10.815 | 17.348 | 25.579 / 30.541 | 103.3 | 1160.3 | 7440.3 | 8703.9 | 3.76x (73.4% saved) |
| `python-boot` | 1 | 247.45 | - | - | - | - | - | - | - | - | - |
| `python-boot` | 2 | 311.75 | 107.240 | 52.316 | 57.662 | 97.674 / 97.674 | 30.9 | 1068.2 | 48056.4 | 49155.4 | 5.33x (81.2% saved) |
| `python-boot` | 4 | 312.53 | 110.810 | 51.178 | 57.840 | 92.571 / 92.571 | 55.2 | 1104.2 | 48252.4 | 49411.8 | 5.31x (81.2% saved) |
| `python-boot` | 8 | 315.12 | 110.479 | 52.880 | 59.663 | 97.294 / 97.294 | 103.4 | 1132.2 | 48600.4 | 49836.0 | 5.26x (81.0% saved) |

### Hyperlight SMP Per-Port Exit, MSI, & Dormant-AP Telemetry

| Suite | vCPUs | VM Exits | VirtqNotify | Halt | SendIpi | ParkVcpu | Kick EINTR | Scalar OUT | Signal MSIs | Coalesced IPIs | Dormant AP Epochs |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `compute` | 2 | 48 | 0 | 8 | 24 | 16 | 0 | 24 | 24 | 0 | 0 |
| `compute` | 4 | 123 | 0 | 8 | 66 | 49 | 0 | 57 | 102 | 0 | 0 |
| `compute` | 8 | 249 | 0 | 8 | 128 | 113 | 0 | 121 | 326 | 0 | 0 |
| `skew` | 2 | 104 | 0 | 8 | 80 | 16 | 0 | 24 | 80 | 0 | 0 |
| `skew` | 4 | 245 | 0 | 8 | 183 | 54 | 0 | 62 | 439 | 0 | 0 |
| `skew` | 8 | 469 | 0 | 8 | 342 | 118 | 1 | 126 | 1779 | 0 | 0 |
| `pipeline` | 2 | 4617 | 0 | 8 | 4395 | 214 | 0 | 222 | 4395 | 0 | 0 |
| `pipeline` | 4 | 6013 | 0 | 8 | 5184 | 821 | 0 | 829 | 10146 | 10 | 0 |
| `pipeline` | 8 | 15153 | 0 | 8 | 9703 | 5442 | 0 | 5450 | 19102 | 53 | 0 |
| `hostio` | 2 | 3786 | 518 | 786 | 1566 | 909 | 7 | 1695 | 1566 | 0 | 0 |
| `hostio` | 4 | 5215 | 928 | 354 | 2501 | 1427 | 5 | 1781 | 2696 | 0 | 392 |
| `hostio` | 8 | 11048 | 995 | 197 | 5615 | 4236 | 5 | 4433 | 6217 | 1 | 385 |
| `net` | 2 | 2274 | 520 | 1062 | 356 | 330 | 6 | 1392 | 356 | 0 | 777 |
| `net` | 4 | 2790 | 835 | 542 | 722 | 664 | 27 | 1206 | 956 | 0 | 1141 |
| `net` | 8 | 2868 | 1078 | 241 | 746 | 759 | 44 | 1000 | 895 | 0 | 1012 |
| `idle-step` | 2 | 8 | 0 | 8 | 0 | 0 | 0 | 8 | 0 | 0 | 8 |
| `idle-step` | 4 | 8 | 0 | 8 | 0 | 0 | 0 | 8 | 0 | 0 | 24 |
| `idle-step` | 8 | 8 | 0 | 8 | 0 | 0 | 0 | 8 | 0 | 0 | 56 |
| `move` | 2 | 2780 | 0 | 25 | 2690 | 65 | 0 | 90 | 2688 | 2 | 0 |
| `move` | 4 | 2916 | 0 | 25 | 2710 | 180 | 1 | 205 | 4215 | 0 | 0 |
| `move` | 8 | 3320 | 0 | 25 | 2858 | 437 | 0 | 462 | 4817 | 2 | 0 |
| `python-boot` | 2 | 219 | 105 | 10 | 67 | 32 | 0 | 42 | 67 | 0 | 0 |
| `python-boot` | 4 | 263 | 105 | 10 | 79 | 54 | 0 | 64 | 79 | 0 | 0 |
| `python-boot` | 8 | 292 | 105 | 10 | 73 | 69 | 0 | 79 | 73 | 0 | 20 |

---

## Baseline vs. Optimized Delta Tables

### Throughput Speedup, Latency Reduction, Exit Reduction, & CPU Savings

| Suite | vCPUs | Before p50 (ms) | After p50 (ms) | Speedup | Before Throughput | After Throughput | KVM Exits Delta | Host CPU Delta |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| `compute` | 1 | 101.223 | 100.996 | **1.00x** | 425.88 Mops/s | 428.11 Mops/s | 883 -> 818 (-7.4%) | 810.93 -> 806.69 ms (-0.5%) |
| `compute` | 2 | 52.948 | 51.404 | **1.03x** | 815.22 Mops/s | 839.23 Mops/s | 955 -> 898 (-6.0%) | 820.15 -> 801.97 ms (-2.2%) |
| `compute` | 4 | 27.656 | 26.251 | **1.05x** | 1557.21 Mops/s | 1638.59 Mops/s | 1322 -> 1183 (-10.5%) | 833.29 -> 821.77 ms (-1.4%) |
| `compute` | 8 | 19.898 | 17.235 | **1.15x** | 2160.22 Mops/s | 2499.76 Mops/s | 2512 -> 1930 (-23.2%) | 1003.42 -> 954.64 ms (-4.9%) |
| `skew` | 1 | 217.173 | 217.220 | **1.00x** | 433.02 Mops/s | 433.06 Mops/s | 1863 -> 1749 (-6.1%) | 1738.05 -> 1737.93 ms (-0.0%) |
| `skew` | 2 | 194.042 | 114.400 | **1.70x** | 483.95 Mops/s | 822.09 Mops/s | 3496 -> 2109 (-39.7%) | 3105.43 -> 1829.64 ms (-41.1%) |
| `skew` | 4 | 182.514 | 58.313 | **3.13x** | 515.14 Mops/s | 1610.98 Mops/s | 4214 -> 2944 (-30.1%) | 3121.00 -> 1801.32 ms (-42.3%) |
| `skew` | 8 | 99.046 | 33.753 | **2.93x** | 942.75 Mops/s | 2785.87 Mops/s | 7425 -> 6222 (-16.2%) | 2684.45 -> 2079.46 ms (-22.5%) |
| `pipeline` | 1 | 11.221 | 11.202 | **1.00x** | 1419.88 pipelines/s | 1425.39 pipelines/s | 878 -> 862 (-1.8%) | 90.31 -> 90.02 ms (-0.3%) |
| `pipeline` | 2 | 65.457 | 54.611 | **1.20x** | 238.56 pipelines/s | 292.85 pipelines/s | 15913 -> 17422 (+9.5%) | 938.47 -> 860.59 ms (-8.3%) |
| `pipeline` | 4 | 103.220 | 92.341 | **1.12x** | 155.16 pipelines/s | 173.42 pipelines/s | 26851 -> 37012 (+37.8%) | 2853.24 -> 2857.21 ms (+0.1%) |
| `pipeline` | 8 | 163.107 | 135.638 | **1.20x** | 97.21 pipelines/s | 114.11 pipelines/s | 62144 -> 72261 (+16.3%) | 7549.01 -> 7765.42 ms (+2.9%) |
| `hostio` | 1 | 12.097 | 12.204 | **0.99x** | 5266.24 ops/s | 5221.12 ops/s | 1593 -> 1585 (-0.5%) | 87.15 -> 87.66 ms (+0.6%) |
| `hostio` | 2 | 60.023 | 19.954 | **3.01x** | 1069.02 ops/s | 3214.46 ops/s | 13741 -> 7506 (-45.4%) | 683.95 -> 225.03 ms (-67.1%) |
| `hostio` | 4 | 65.890 | 18.822 | **3.50x** | 962.19 ops/s | 3404.96 ops/s | 23135 -> 11727 (-49.3%) | 1104.33 -> 331.19 ms (-70.0%) |
| `hostio` | 8 | 102.648 | 32.173 | **3.19x** | 625.98 ops/s | 1922.37 ops/s | 38295 -> 25613 (-33.1%) | 2673.90 -> 964.09 ms (-63.9%) |
| `net` | 1 | 6.971 | 7.375 | **0.95x** | 8914.22 dgrams/s | 8676.26 dgrams/s | 2096 -> 2090 (-0.3%) | 62.49 -> 63.86 ms (+2.2%) |
| `net` | 2 | 53.109 | 10.839 | **4.90x** | 1113.38 dgrams/s | 5906.56 dgrams/s | 10496 -> 3045 (-71.0%) | 688.07 -> 118.55 ms (-82.8%) |
| `net` | 4 | 53.806 | 9.117 | **5.90x** | 1192.09 dgrams/s | 6933.13 dgrams/s | 14722 -> 4937 (-66.5%) | 928.95 -> 157.29 ms (-83.1%) |
| `net` | 8 | 72.460 | 7.354 | **9.85x** | 862.08 dgrams/s | 7464.85 dgrams/s | 16806 -> 4845 (-71.2%) | 1832.39 -> 204.30 ms (-88.9%) |
| `idle-step` | 1 | 0.030 | 0.022 | **1.39x** | 30626.70 steps/s | 41913.56 steps/s | 16 -> 8 (-50.0%) | 0.41 -> 0.33 ms (-19.1%) |
| `idle-step` | 2 | 0.298 | 0.040 | **7.40x** | 3045.86 steps/s | 21855.48 steps/s | 56 -> 9 (-83.9%) | 4.05 -> 0.55 ms (-86.3%) |
| `idle-step` | 4 | 0.521 | 0.041 | **12.72x** | 1829.56 steps/s | 22112.58 steps/s | 137 -> 8 (-94.2%) | 9.76 -> 0.59 ms (-93.9%) |
| `idle-step` | 8 | 1.211 | 0.042 | **28.72x** | 805.16 steps/s | 22043.67 steps/s | 310 -> 8 (-97.4%) | 31.39 -> 0.68 ms (-97.8%) |
| `move` | 2 | 39.412 | 34.686 | **1.14x** | 25.92 moves/s | 29.13 moves/s | 28343 -> 13008 (-54.1%) | 1029.32 -> 830.12 ms (-19.4%) |
| `move` | 4 | 41.617 | 35.565 | **1.17x** | 24.59 moves/s | 29.45 moves/s | 31447 -> 18098 (-42.4%) | 1404.22 -> 976.07 ms (-30.5%) |
| `move` | 8 | 44.543 | 39.034 | **1.14x** | 23.96 moves/s | 27.05 moves/s | 38317 -> 21698 (-43.4%) | 2854.78 -> 1590.30 ms (-44.3%) |
| `python-boot` | 1 | 353.388 | 247.448 | **1.43x** | 2.62 boots/s | 3.87 boots/s | 88870 -> 26834 (-69.8%) | 1855.69 -> 1247.07 ms (-32.8%) |
| `python-boot` | 2 | 497.810 | 311.752 | **1.60x** | 1.95 boots/s | 3.11 boots/s | 91518 -> 30593 (-66.6%) | 2538.09 -> 1578.87 ms (-37.8%) |
| `python-boot` | 4 | 494.668 | 312.528 | **1.58x** | 1.95 boots/s | 3.12 boots/s | 91997 -> 30732 (-66.6%) | 2550.48 -> 1584.43 ms (-37.9%) |
| `python-boot` | 8 | 498.811 | 315.119 | **1.58x** | 1.94 boots/s | 3.09 boots/s | 92722 -> 30854 (-66.7%) | 2599.20 -> 1611.76 ms (-38.0%) |

### `PausedMachine` & Cold-Boot Lifecycle Deltas

| Suite | vCPUs | Startup Delta | Capture p50 Delta | Resume In-Place Delta | Restore Cold Delta | Move In-Place Delta | Sparse Payload Delta |
|---|---:|---:|---:|---:|---:|---:|---:|
| `idle-step` | 1 | 17.85 -> 10.22 ms (-42.8%) | - | - | - | - | - |
| `idle-step` | 2 | 30.98 -> 22.23 ms (-28.3%) | - | - | - | - | - |
| `idle-step` | 4 | 32.20 -> 23.06 ms (-28.4%) | - | - | - | - | - |
| `idle-step` | 8 | 34.87 -> 24.71 ms (-29.1%) | - | - | - | - | - |
| `move` | 2 | 30.00 -> 20.94 ms (-30.2%) | 29.56 -> 25.45 ms (-13.9%) | 10.03 -> 9.07 ms (-9.6%) | 16.18 -> 15.41 ms (-4.8%) | 29.26 -> 25.69 ms (-12.2%) | 7638347 -> 7646528 (+0.1%) |
| `move` | 4 | 31.79 -> 21.82 ms (-31.4%) | 30.78 -> 26.17 ms (-15.0%) | 10.89 -> 9.32 ms (-14.4%) | 17.22 -> 15.74 ms (-8.6%) | 30.62 -> 25.07 ms (-18.1%) | 8064563 -> 8072751 (+0.1%) |
| `move` | 8 | 35.71 -> 25.27 ms (-29.2%) | 31.88 -> 28.19 ms (-11.6%) | 11.83 -> 10.81 ms (-8.6%) | 18.28 -> 17.35 ms (-5.1%) | 30.54 -> 25.58 ms (-16.2%) | 8904664 -> 8912837 (+0.1%) |
| `python-boot` | 1 | 353.39 -> 247.45 ms (-30.0%) | - | - | - | - | - |
| `python-boot` | 2 | 497.81 -> 311.75 ms (-37.4%) | 193.78 -> 107.24 ms (-44.7%) | 116.21 -> 52.32 ms (-55.0%) | 214.69 -> 57.66 ms (-73.1%) | 245.65 -> 97.67 ms (-60.2%) | 50326989 -> 50335180 (+0.0%) |
| `python-boot` | 4 | 494.67 -> 312.53 ms (-36.8%) | 194.23 -> 110.81 ms (-43.0%) | 116.75 -> 51.18 ms (-56.2%) | 216.89 -> 57.84 ms (-73.3%) | 246.65 -> 92.57 ms (-62.5%) | 50589462 -> 50597665 (+0.0%) |
| `python-boot` | 8 | 498.81 -> 315.12 ms (-36.8%) | 195.41 -> 110.48 ms (-43.5%) | 117.50 -> 52.88 ms (-55.0%) | 215.37 -> 59.66 ms (-72.3%) | 250.35 -> 97.29 ms (-61.1%) | 51036163 -> 51032044 (-0.0%) |
