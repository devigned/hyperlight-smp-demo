# Linux KVM Multi-vCPU Benchmark Report: Baseline vs. Optimized SMP

Measured end-to-end performance comparison across `1, 2, 4, 8` vCPUs on Linux
x86-64 KVM (`enable_apicv=N`), comparing the stopped-machine correctness
baseline against the optimized ABI-14 multi-vCPU host/guest stack. For
side-by-side comparison with Linux MSHV, Windows WHP, and macOS HVF, see
[`benchmarks/cross-platform-smp-comparison.md`](cross-platform-smp-comparison.md).

## Testbed and Dependency Tuples

- **Host OS / Kernel:** `linux` / `x86_64` (`7.0.0-1020-azure`)
- **Processor:** `INTEL(R) XEON(R) PLATINUM 8573C` (`Azure Standard_D8ds_v5`: `4` physical cores / `8` SMT threads, `enable_apicv=N`)
- **Compiler:** `rustc 1.100.1` (`--release --features kvm-smp`)
- **CPython Initrd (Baseline):** `python-conformance.cpio` (`71,412,736` B, SHA-256 `c355a2cf5d2eeb83fa278c288090c9520843d2f28224d9260f7c9eb93b3a5330`)
- **CPython Initrd (Optimized):** `python-conformance.cpio` (`71,410,688` B, SHA-256 `2e399c8770cc263d2bc2f7740d70eac0938bb715dfbaab50bf5c06b5cebdfa31`)

| Component | Baseline Revision | Optimized Revision |
|---|---|---|
| `devigned/hyperlight-unikraft` | `91f27a00f019ec431f8bbc97c39eb4869753ffeb` | `ada508338e34b504dc022b615245883c0c49573e` |
| `devigned/hyperlight` | `6dac532ab75e7ca8f02220cafa52df80246d9d37` | `bc7201259258d8214a9ce19ba58f230c041dcf32` |
| `devigned/unikraft` | `d78e7f834eafe14af819455ed0d649489e8d9d5e` | `bb90873505dbd68fc659e45c7f83bd1e9bc21899` |
| `devigned/app-elfloader` | `36b0fd40c80e1cdef4a98bc2dd91a70f2f944655` | `3882accb0891d2afbe7a700eb5c12d41712f961c` |
| `elfloader_hyperlight-x86_64` | `084f73dc…` (`978,504` B) | `f41b929b…` (`1,060,824` B) |
| `smp_showcase_guest-x86_64` | `3dfcaad4…` (`51,344` B) | `79c844be…` (`61,992` B, adds opt-in split controls) |

## Architectural Optimizations Evaluated

1. **Persistent `ApPool` & Dormant-AP Epoch Elision:** Replaces per-step OS
   thread spawning with persistent AP workers and skips entering untimed-parked
   APs that have zero pending wake bits (`8 / 24 / 56` `Dormant AP Epochs` at
   `2 / 4 / 8` vCPUs), cutting `8`-vCPU quiescent `idle-step` latency from
   `1.211 ms` to `0.030 ms` (`40.17x`) and KVM exits from `310` to `8`
   (`-97.4%`, `1.0` exit/step).
2. **Zero-Lock Syscall-Exit Signal Fast Path, Spinlock Pipe I/O, & FIFO `x86_64` `uk_smp_lock`:**
   Skips syscall-exit signal delivery and `rt_sigpending` scans in `deliver.c`
   when `(sigqueue.pending & ~mask) == 0` (eliminating `192` global spinlock
   acquisitions per syscall), replaces the global `sigaction_lock` with
   per-process/per-table locks, aligns futex hash buckets to `64` B, replaces
   shared pipe `uk_rwlock` / unconditional `POLLOUT` broadcasts in `pipe.c`
   with spinlock-serialized buffers and edge-gated wakeups, and uses ticket
   FIFO `xaddl` `uk_smp_lock` with hoisted `SEQ_CST` `ukplat_smp_poll_cpu()`.
   Paired with bounded `pread()` ELF header parsing, `2 MiB` `mmap_roshare`,
   per-CPU 32-frame `ukfallocbuddy` magazines, and local-owner shootdown
   elision, `pipeline` speeds up **`2.33x / 4.79x / 9.47x / 13.43x`** relative
   to `7bbbcc7c` (`13.340 / 50.185 / 91.961 / 155.982 ms -> 5.727 / 10.486 /
   9.710 / 11.614 ms`) and **`1.96x / 6.24x / 10.63x / 14.04x`** relative to the
   baseline, cutting `8`-vCPU host CPU `-94.1%` vs. `7bbbcc7c` (`9,214.58 ->
   547.28 ms`) and kernel KVM exits `-68.1%` vs. baseline (`62,144 -> 19,839`).
   Split-`pipeline` attribution (`1, 2, 4, 6, 8` vCPUs) confirms `pipeline-pipe`
   speeds up **`65.13x`** at `8` vCPUs (`129.541 -> 1.989 ms`, `8,020.77
   pipelines/s`, `1.48x` vs. `1`v; `8,558.75 pipelines/s`, `1.58x` at `4`v,
   host CPU `-99.2%`, KVM exits `-93.1%`), while `pipeline-exec` speeds up
   `1.53x–2.95x` (`2.135–7.314 ms`).
3. **Immediate SMP `hl_async_enqueue` Flush, Busy-BSP `0xf4` Syscall-Exit Drain, & Concurrent Reactor:**
   Flushes `G2H` virtqueue submissions immediately under SMP (`hl_async_enqueue`),
   drains pending completions on busy-BSP syscall exits without waiting for
   idle loops, services `hostfs` inline alongside reader-shared
   `dentry_hash_lock` and wake-one `uk_mutex`, and polls `hostnet` UDP sockets
   concurrently via `Arc<OwnedFd>`. On `hostio`, multi-vCPU throughput scales
   positively across `2, 4, 8` vCPUs (`4.213 / 3.256 / 3.459 ms` p50,
   `1.23x / 1.58x / 1.48x` vs. `1`v, `19,295.80 ops/s` / `301.50 MiB/s` at `4`v;
   `8`v `2.33x` faster than `7bbbcc7c` and `29.68x` faster than baseline, host
   CPU `-71.3%` vs. `7bbbcc7c`). On `net`, `Host Steps` drop to `8` (`1.0`
   step/iteration across `2, 4, 8`v), scaling `2, 4, 8` vCPUs to
   `2.378 / 1.764 / 2.015 ms` (`2.46x / 2.89x / 2.50x` vs. `1`v; `31,821.67
   dgrams/s` / `62.15 MiB/s` at `4`v; `27,602.40 dgrams/s` at `8`v — `2.65x`
   faster than `7bbbcc7c` and `35.95x` faster than baseline).
4. **Cooperative Idle-AP Work Stealing & Bounded Pre-`ParkVcpu` Spin:** Allows
   idle APs to steal runnable threads across cooperative yields and spin-polls
   peer queues for up to `4 µs` while sibling CPUs are busy, balancing `skew`
   hottest-vCPU work share from `89% / 84% / 42%` to `50% / 26% / 13%` and
   lifting `skew` scaling vs. `1` vCPU from `1.12x / 1.19x / 2.18x` to
   `1.90x / 3.73x / 6.51x` (`2,813.12 Mops/s` at `8`v; `compute` reaches
   `1.95x / 3.88x / 6.13x`, `2,601.66 Mops/s`).
5. **`2 MiB` THP Initrd, `KVM_PRE_FAULT_MEMORY`, & Stage-1 `2 MiB` Block Decoding:**
   Stages `SealedKvmSmpInitrd` in a `2 MiB`-aligned `MADV_HUGEPAGE` mapping,
   pre-faults Stage-2 EPT via `KVM_PRE_FAULT_MEMORY`, and decodes `2 MiB` /
   `1 GiB` Stage-1 block leaves in O(1) during `PausedMachine` capture/move.
   On `2, 4, 8`-vCPU `python-boot` (`5` cold boots/cell), `pf_fixed` Stage-2
   EPT faults drop `-93.4% / -93.2% / -91.0%` vs. baseline (`87,740 / 88,030 /
   88,520 -> 5,786 / 5,975 / 7,935`), cold-boot p50 drops to `283.634 / 284.210
   / 298.497 ms` (`1.76x / 1.74x / 1.67x` vs. baseline), and cold restore p50
   reaches `65.849 / 65.732 / 67.499 ms`. On `move` (`32 MiB` scratch), in-place
   live move p50 reaches `24.483 / 24.001 / 28.130 ms` and cold restore p50
   reaches `15.728 / 16.281 / 17.842 ms` (`0` `signal_exits` at `4 / 8`v).

---

## Optimized Suite Measurements (`ada50833` + `bc720125` + `bb908735` + `3882accb`)

### Latency, Throughput, and Multi-vCPU Scaling

| Suite | vCPUs | Iters | min (ms) | p50 (ms) | p95 (ms) | p99 (ms) | Throughput | MiB/s | Scale vs 1v | CPUs | Digest |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---|---|
| `compute` | 1 | 8 | 101.518 | 101.580 | 101.940 | 101.940 | 424.42 Mops/s | 9.83 | 1.00x | `0x1` | `0xefde3c691f226b7d` |
| `compute` | 2 | 8 | 51.977 | 52.103 | 52.233 | 52.233 | 828.40 Mops/s | 19.20 | 1.95x | `0x3` | `0xefde3c691f226b7d` |
| `compute` | 4 | 8 | 26.156 | 26.208 | 26.392 | 26.392 | 1645.06 Mops/s | 38.12 | 3.88x | `0xf` | `0xefde3c691f226b7d` |
| `compute` | 8 | 8 | 16.540 | 16.569 | 16.656 | 16.656 | 2601.66 Mops/s | 60.28 | 6.13x | `0xff` | `0xefde3c691f226b7d` |
| `skew` | 1 | 8 | 217.441 | 217.610 | 217.891 | 217.891 | 432.17 Mops/s | 10.91 | 1.00x | `0x1` | `0x6af822981da6d9f6` |
| `skew` | 2 | 8 | 114.013 | 114.204 | 114.589 | 114.589 | 823.19 Mops/s | 20.78 | 1.90x | `0x3` | `0x6af822981da6d9f6` |
| `skew` | 4 | 8 | 58.270 | 58.289 | 58.404 | 58.404 | 1613.31 Mops/s | 40.73 | 3.73x | `0xf` | `0x6af822981da6d9f6` |
| `skew` | 8 | 8 | 33.310 | 33.395 | 33.708 | 33.708 | 2813.12 Mops/s | 71.02 | 6.51x | `0xff` | `0x6af822981da6d9f6` |
| `pipeline` | 1 | 8 | 5.714 | 5.727 | 5.875 | 5.875 | 2782.45 pipelines/s | 86.95 | 1.00x | `0x1` | `0x80805fbe82324911` |
| `pipeline` | 2 | 8 | 10.374 | 10.486 | 11.107 | 11.107 | 1509.93 pipelines/s | 47.19 | 0.54x | `0x3` | `0x80805fbe82324911` |
| `pipeline` | 4 | 8 | 9.486 | 9.710 | 9.964 | 9.964 | 1645.74 pipelines/s | 51.43 | 0.59x | `0xf` | `0x80805fbe82324911` |
| `pipeline` | 8 | 8 | 11.163 | 11.614 | 12.050 | 12.050 | 1372.09 pipelines/s | 42.88 | 0.49x | `0xff` | `0x80805fbe82324911` |
| `hostio` | 1 | 8 | 5.202 | 5.238 | 5.270 | 5.270 | 12216.12 ops/s | 190.88 | 1.00x | `0x1` | `0x53e7bd1dbb0a6f49` |
| `hostio` | 2 | 8 | 3.854 | 4.213 | 4.531 | 4.531 | 15061.78 ops/s | 235.34 | 1.23x | `0x3` | `0x53e7bd1dbb0a6f49` |
| `hostio` | 4 | 8 | 3.031 | 3.256 | 3.546 | 3.546 | 19295.80 ops/s | 301.50 | 1.58x | `0xf` | `0x53e7bd1dbb0a6f49` |
| `hostio` | 8 | 8 | 3.272 | 3.459 | 3.789 | 3.789 | 18097.60 ops/s | 282.78 | 1.48x | `0xff` | `0x53e7bd1dbb0a6f49` |
| `net` | 1 | 8 | 5.077 | 5.853 | 6.069 | 6.069 | 11021.20 dgrams/s | 21.53 | 1.00x | `0x1` | `0x6d323ed640f25384` |
| `net` | 2 | 8 | 1.996 | 2.378 | 2.748 | 2.748 | 27081.64 dgrams/s | 52.89 | 2.46x | `0x3` | `0x6d323ed640f25384` |
| `net` | 4 | 8 | 1.621 | 1.764 | 3.069 | 3.069 | 31821.67 dgrams/s | 62.15 | 2.89x | `0xf` | `0x6d323ed640f25384` |
| `net` | 8 | 8 | 1.692 | 2.015 | 3.958 | 3.958 | 27602.40 dgrams/s | 53.91 | 2.50x | `0xfe` | `0x6d323ed640f25384` |
| `idle-step` | 1 | 8 | 0.021 | 0.021 | 0.033 | 0.033 | 40702.11 steps/s | 0.00 | 1.00x | `0x1` | `0x600d5afecafe0001` |
| `idle-step` | 2 | 8 | 0.028 | 0.028 | 0.042 | 0.042 | 30994.06 steps/s | 0.00 | 0.76x | `0x1` | `0x600d5afecafe0001` |
| `idle-step` | 4 | 8 | 0.029 | 0.029 | 0.036 | 0.036 | 31825.72 steps/s | 0.00 | 0.78x | `0x1` | `0x600d5afecafe0001` |
| `idle-step` | 8 | 8 | 0.030 | 0.030 | 0.039 | 0.039 | 30634.67 steps/s | 0.00 | 0.75x | `0x1` | `0x600d5afecafe0001` |
| `move` | 2 | 24 | 23.525 | 35.775 | 42.136 | 48.747 | 29.40 moves/s | 58.80 | - | `0x3` | `0xbeddaeca547491e9` |
| `move` | 4 | 24 | 23.194 | 36.698 | 43.758 | 44.089 | 28.96 moves/s | 57.92 | - | `0xf` | `0xbeddaeca547491e9` |
| `move` | 8 | 24 | 26.820 | 40.400 | 48.672 | 53.805 | 25.44 moves/s | 50.87 | - | `0xff` | `0xbeddaeca547491e9` |
| `python-boot` | 1 | 5 | 251.882 | 252.469 | 258.370 | 258.370 | 3.78 boots/s | 0.00 | 1.00x | `0x1` | `0x000000000000006e` |
| `python-boot` | 2 | 5 | 280.012 | 283.634 | 294.339 | 294.339 | 3.40 boots/s | 0.00 | 0.90x | `0x3` | `0x000000000000006e` |
| `python-boot` | 4 | 5 | 283.203 | 284.210 | 285.174 | 285.174 | 3.42 boots/s | 0.00 | 0.91x | `0xf` | `0x000000000000006e` |
| `python-boot` | 8 | 5 | 297.166 | 298.497 | 321.787 | 321.787 | 3.20 boots/s | 0.00 | 0.85x | `0xff` | `0x000000000000006e` |

### Host Process CPU vs. KVM Hardware Exits vs. Host Steps

| Suite | vCPUs | User+Sys CPU (ms) | CPU % Wall | Host Steps | Host CBs | KVM Exits | IO Exits | Halt Exits | IRQ Exits | Sig Exits | TLB Flush | PF Fixed |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `compute` | 1 | 813.71 | 100.0% | 8 | 0 | 828 | 8 | 0 | 820 | 0 | 0 | 0 |
| `compute` | 2 | 813.62 | 195.2% | 8 | 0 | 908 | 47 | 0 | 822 | 0 | 0 | 1 |
| `compute` | 4 | 806.76 | 384.4% | 8 | 0 | 1186 | 157 | 0 | 879 | 0 | 0 | 2 |
| `compute` | 8 | 904.11 | 681.3% | 8 | 0 | 1909 | 266 | 0 | 1199 | 0 | 0 | 3 |
| `skew` | 1 | 1741.47 | 100.0% | 8 | 0 | 1748 | 8 | 0 | 1740 | 0 | 0 | 0 |
| `skew` | 2 | 1750.00 | 191.4% | 8 | 0 | 2079 | 133 | 0 | 1826 | 0 | 1 | 0 |
| `skew` | 4 | 1762.85 | 377.9% | 8 | 0 | 2929 | 282 | 0 | 2155 | 0 | 1 | 1 |
| `skew` | 8 | 2033.09 | 760.0% | 8 | 0 | 6101 | 519 | 0 | 3742 | 0 | 0 | 4 |
| `pipeline` | 1 | 46.23 | 100.5% | 8 | 0 | 820 | 8 | 0 | 42 | 0 | 0 | 2 |
| `pipeline` | 2 | 161.81 | 190.9% | 8 | 0 | 6003 | 1700 | 0 | 1311 | 0 | 0 | 3 |
| `pipeline` | 4 | 275.80 | 354.6% | 8 | 0 | 9745 | 2056 | 0 | 2453 | 0 | 0 | 5 |
| `pipeline` | 8 | 547.28 | 586.6% | 8 | 0 | 19839 | 5212 | 0 | 3903 | 0 | 7 | 3 |
| `hostio` | 1 | 42.10 | 100.5% | 16 | 16 | 1576 | 1560 | 0 | 16 | 0 | 0 | 0 |
| `hostio` | 2 | 63.18 | 185.9% | 16 | 16 | 2425 | 1881 | 0 | 97 | 2 | 2 | 0 |
| `hostio` | 4 | 75.43 | 284.3% | 16 | 16 | 3130 | 2251 | 0 | 73 | 0 | 0 | 1 |
| `hostio` | 8 | 114.91 | 406.2% | 16 | 16 | 4312 | 2747 | 0 | 135 | 0 | 0 | 2 |
| `net` | 1 | 57.55 | 123.9% | 1062 | 0 | 1093 | 1080 | 0 | 13 | 0 | 0 | 0 |
| `net` | 2 | 39.81 | 210.6% | 8 | 0 | 1360 | 1266 | 0 | 19 | 0 | 0 | 0 |
| `net` | 4 | 56.18 | 349.2% | 8 | 0 | 1932 | 1672 | 0 | 35 | 0 | 4 | 0 |
| `net` | 8 | 84.81 | 457.2% | 8 | 0 | 2437 | 1891 | 0 | 85 | 0 | 44 | 4 |
| `idle-step` | 1 | 0.34 | 172.0% | 8 | 0 | 8 | 8 | 0 | 0 | 0 | 0 | 0 |
| `idle-step` | 2 | 0.45 | 174.3% | 8 | 0 | 8 | 8 | 0 | 0 | 0 | 0 | 0 |
| `idle-step` | 4 | 0.52 | 205.7% | 8 | 0 | 8 | 8 | 0 | 0 | 0 | 0 | 0 |
| `idle-step` | 8 | 0.60 | 230.9% | 8 | 0 | 8 | 8 | 0 | 0 | 0 | 0 | 0 |
| `move` | 2 | 808.91 | 87.0% | 25 | 0 | 15247 | 3289 | 0 | 3237 | 2 | 96 | 2330 |
| `move` | 4 | 980.42 | 105.1% | 25 | 0 | 18983 | 2685 | 0 | 4545 | 0 | 192 | 2589 |
| `move` | 8 | 1579.79 | 146.7% | 25 | 0 | 25861 | 3551 | 0 | 6713 | 0 | 429 | 3059 |
| `python-boot` | 1 | 1278.38 | 96.6% | 5 | 0 | 26705 | 115 | 0 | 1050 | 0 | 10 | 25185 |
| `python-boot` | 2 | 1431.64 | 97.3% | 5 | 0 | 9704 | 255 | 0 | 1327 | 0 | 23 | 5786 |
| `python-boot` | 4 | 1440.84 | 98.5% | 5 | 0 | 10491 | 312 | 0 | 1360 | 0 | 42 | 5975 |
| `python-boot` | 8 | 1553.55 | 99.4% | 5 | 0 | 13627 | 351 | 0 | 1490 | 0 | 86 | 7935 |

### Work-Stealing Balance (`skew`)

| vCPUs | Baseline Hottest vCPU Share | Optimized Hottest vCPU Share | Ideal Share | Baseline vs 1v | Optimized vs 1v |
|---:|---:|---:|---:|---:|---:|
| 1 | 100% | 100% | 100.0% | 1.00x | 1.00x |
| 2 | 89% | 50% | 50.0% | 1.12x | 1.90x |
| 4 | 84% | 26% | 25.0% | 1.19x | 3.73x |
| 8 | 42% | 13% | 12.5% | 2.18x | 6.51x |

### `PausedMachine` Live Move & Cold-Boot Lifecycle Breakdown

| Suite | vCPUs | Startup (ms) | Capture p50 (ms) | Resume In-Place p50 (ms) | Restore Cold p50 (ms) | Move In-Place p50 / p99 (ms) | Meta (KiB) | Sparse Img (KiB) | Sparse Scratch (KiB) | Total (KiB) | Sparse Ratio |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `idle-step` | 1 | 10.46 | - | - | - | - | - | - | - | - | - |
| `idle-step` | 2 | 25.32 | - | - | - | - | - | - | - | - | - |
| `idle-step` | 4 | 29.72 | - | - | - | - | - | - | - | - | - |
| `idle-step` | 8 | 39.60 | - | - | - | - | - | - | - | - | - |
| `move` | 2 | 24.04 | 25.934 | 9.508 | 15.728 | 24.483 / 27.622 | 32.5 | 1160.2 | 6408.3 | 7601.0 | 4.31x (76.8% saved) |
| `move` | 4 | 28.51 | 25.846 | 10.019 | 16.281 | 24.001 / 26.219 | 56.6 | 1200.2 | 6816.3 | 8073.1 | 4.06x (75.4% saved) |
| `move` | 8 | 38.91 | 28.682 | 11.761 | 17.842 | 28.130 / 34.219 | 104.8 | 1276.4 | 7684.3 | 9065.5 | 3.61x (72.3% saved) |
| `python-boot` | 1 | 252.47 | - | - | - | - | - | - | - | - | - |
| `python-boot` | 2 | 283.63 | 122.904 | 59.903 | 65.849 | 142.906 / 142.906 | 32.5 | 1168.2 | 55160.5 | 56361.2 | 4.65x (78.5% saved) |
| `python-boot` | 4 | 284.21 | 125.087 | 60.290 | 65.732 | 126.059 / 126.059 | 56.7 | 1208.2 | 55396.5 | 56661.4 | 4.63x (78.4% saved) |
| `python-boot` | 8 | 298.50 | 126.311 | 61.255 | 67.499 | 121.676 / 121.676 | 104.9 | 1240.3 | 55760.5 | 57105.6 | 4.59x (78.2% saved) |

### Hyperlight SMP Per-Port Exit, MSI, & Dormant-AP Telemetry

| Suite | vCPUs | VM Exits | VirtqNotify | Halt | SendIpi | ParkVcpu | Kick EINTR | Scalar OUT | Signal MSIs | Coalesced IPIs | Dormant AP Epochs |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `compute` | 2 | 47 | 0 | 8 | 24 | 15 | 0 | 23 | 23 | 1 | 0 |
| `compute` | 4 | 157 | 0 | 8 | 80 | 69 | 0 | 77 | 104 | 0 | 0 |
| `compute` | 8 | 266 | 0 | 8 | 140 | 118 | 0 | 126 | 351 | 0 | 0 |
| `skew` | 2 | 133 | 0 | 8 | 93 | 32 | 0 | 40 | 93 | 0 | 0 |
| `skew` | 4 | 282 | 0 | 8 | 197 | 77 | 0 | 85 | 429 | 0 | 0 |
| `skew` | 8 | 519 | 0 | 8 | 361 | 150 | 0 | 158 | 1725 | 0 | 0 |
| `pipeline` | 2 | 1700 | 0 | 8 | 1441 | 251 | 0 | 259 | 1441 | 0 | 0 |
| `pipeline` | 4 | 2056 | 0 | 8 | 1674 | 374 | 0 | 382 | 2667 | 10 | 0 |
| `pipeline` | 8 | 5212 | 0 | 8 | 3351 | 1853 | 0 | 1861 | 5738 | 90 | 0 |
| `hostio` | 2 | 1883 | 1416 | 24 | 227 | 214 | 2 | 238 | 226 | 1 | 11 |
| `hostio` | 4 | 2251 | 1408 | 24 | 417 | 402 | 0 | 426 | 419 | 3 | 45 |
| `hostio` | 8 | 2747 | 1328 | 24 | 702 | 693 | 0 | 717 | 735 | 8 | 107 |
| `net` | 2 | 1266 | 1181 | 8 | 45 | 32 | 0 | 40 | 41 | 4 | 0 |
| `net` | 4 | 1672 | 1414 | 8 | 137 | 113 | 0 | 121 | 134 | 3 | 0 |
| `net` | 8 | 1891 | 1425 | 9 | 243 | 214 | 0 | 223 | 243 | 18 | 0 |
| `idle-step` | 2 | 8 | 0 | 8 | 0 | 0 | 0 | 8 | 0 | 0 | 8 |
| `idle-step` | 4 | 8 | 0 | 8 | 0 | 0 | 0 | 8 | 0 | 0 | 24 |
| `idle-step` | 8 | 8 | 0 | 8 | 0 | 0 | 0 | 8 | 0 | 0 | 56 |
| `move` | 2 | 3291 | 0 | 25 | 3204 | 60 | 2 | 85 | 3202 | 2 | 0 |
| `move` | 4 | 2685 | 0 | 25 | 2432 | 228 | 0 | 253 | 4487 | 4 | 0 |
| `move` | 8 | 3551 | 0 | 25 | 3091 | 435 | 0 | 460 | 5991 | 2 | 0 |
| `python-boot` | 2 | 255 | 105 | 10 | 79 | 56 | 0 | 66 | 79 | 0 | 0 |
| `python-boot` | 4 | 312 | 105 | 10 | 92 | 90 | 0 | 100 | 92 | 0 | 0 |
| `python-boot` | 8 | 351 | 105 | 10 | 92 | 109 | 0 | 119 | 90 | 2 | 20 |

### Split-`pipeline` Attribution (`pipeline-exec` vs. `pipeline-pipe` vs. `pipeline`)

| Suite | vCPUs | p50 (ms) | Throughput | Scale vs 1v | User+Sys CPU (ms) | Port VM Exits | SendIpi | ParkVcpu | Signal MSIs | KVM Exits | Digest |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---|
| `pipeline-exec` | 1 | 2.135 | 22354.74 execs/s | 1.00x | 17.37 | - | - | - | - | 792 | `0xbf7379622a8ac5ed` |
| `pipeline-exec` | 2 | 6.295 | 7673.31 execs/s | 0.34x | 99.13 | 828 | 673 | 144 | 673 | 3443 | `0xbf7379622a8ac5ed` |
| `pipeline-exec` | 4 | 6.620 | 7222.63 execs/s | 0.32x | 200.11 | 1452 | 1044 | 400 | 1614 | 6581 | `0xbf7379622a8ac5ed` |
| `pipeline-exec` | 6 | 7.314 | 6586.55 execs/s | 0.29x | 309.30 | 2727 | 1824 | 895 | 2732 | 10424 | `0xbf7379622a8ac5ed` |
| `pipeline-exec` | 8 | 6.931 | 5436.64 execs/s | 0.24x | 444.19 | 3717 | 2236 | 1473 | 3326 | 12543 | `0xbf7379622a8ac5ed` |
| `pipeline-pipe` | 1 | 2.945 | 5406.07 pipelines/s | 1.00x | 23.87 | - | - | - | - | 32 | `0x80805fbe82324911` |
| `pipeline-pipe` | 2 | 2.587 | 6206.14 pipelines/s | 1.15x | 36.56 | 378 | 222 | 148 | 221 | 733 | `0x80805fbe82324911` |
| `pipeline-pipe` | 4 | 1.857 | 8558.75 pipelines/s | 1.58x | 39.79 | 417 | 250 | 159 | 226 | 839 | `0x80805fbe82324911` |
| `pipeline-pipe` | 6 | 1.865 | 8393.99 pipelines/s | 1.55x | 53.32 | 631 | 367 | 256 | 342 | 1212 | `0x80805fbe82324911` |
| `pipeline-pipe` | 8 | 1.989 | 8020.77 pipelines/s | 1.48x | 63.44 | 720 | 394 | 318 | 376 | 1400 | `0x80805fbe82324911` |
| `pipeline` | 1 | 5.767 | 2766.09 pipelines/s | 1.00x | 46.52 | - | - | - | - | 818 | `0x80805fbe82324911` |
| `pipeline` | 2 | 10.529 | 1513.84 pipelines/s | 0.55x | 161.35 | 1676 | 1414 | 254 | 1414 | 5912 | `0x80805fbe82324911` |
| `pipeline` | 4 | 10.028 | 1598.59 pipelines/s | 0.58x | 284.46 | 2011 | 1619 | 384 | 2601 | 9570 | `0x80805fbe82324911` |
| `pipeline` | 6 | 11.274 | 1402.61 pipelines/s | 0.51x | 446.46 | 3908 | 2734 | 1166 | 4621 | 16159 | `0x80805fbe82324911` |
| `pipeline` | 8 | 11.627 | 1354.35 pipelines/s | 0.49x | 547.10 | 5394 | 3445 | 1941 | 5766 | 19953 | `0x80805fbe82324911` |

---

## Baseline vs. Optimized Delta Tables

### Throughput Speedup, Latency Reduction, Exit Reduction, & CPU Savings

| Suite | vCPUs | Before p50 (ms) | After p50 (ms) | Speedup | Before Throughput | After Throughput | KVM Exits Delta | Host CPU Delta |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| `compute` | 1 | 101.223 | 101.580 | **1.00x** | 425.88 Mops/s | 424.42 Mops/s | 883 -> 828 (-6.2%) | 810.93 -> 813.71 ms (+0.3%) |
| `compute` | 2 | 52.948 | 52.103 | **1.02x** | 815.22 Mops/s | 828.40 Mops/s | 955 -> 908 (-4.9%) | 820.15 -> 813.62 ms (-0.8%) |
| `compute` | 4 | 27.656 | 26.208 | **1.06x** | 1557.21 Mops/s | 1645.06 Mops/s | 1322 -> 1186 (-10.3%) | 833.29 -> 806.76 ms (-3.2%) |
| `compute` | 8 | 19.898 | 16.569 | **1.20x** | 2160.22 Mops/s | 2601.66 Mops/s | 2512 -> 1909 (-24.0%) | 1003.42 -> 904.11 ms (-9.9%) |
| `skew` | 1 | 217.173 | 217.610 | **1.00x** | 433.02 Mops/s | 432.17 Mops/s | 1863 -> 1748 (-6.2%) | 1738.05 -> 1741.47 ms (+0.2%) |
| `skew` | 2 | 194.042 | 114.204 | **1.70x** | 483.95 Mops/s | 823.19 Mops/s | 3496 -> 2079 (-40.5%) | 3105.43 -> 1750.00 ms (-43.6%) |
| `skew` | 4 | 182.514 | 58.289 | **3.13x** | 515.14 Mops/s | 1613.31 Mops/s | 4214 -> 2929 (-30.5%) | 3121.00 -> 1762.85 ms (-43.5%) |
| `skew` | 8 | 99.046 | 33.395 | **2.97x** | 942.75 Mops/s | 2813.12 Mops/s | 7425 -> 6101 (-17.8%) | 2684.45 -> 2033.09 ms (-24.3%) |
| `pipeline` | 1 | 11.221 | 5.727 | **1.96x** | 1419.88 pipelines/s | 2782.45 pipelines/s | 878 -> 820 (-6.6%) | 90.31 -> 46.23 ms (-48.8%) |
| `pipeline` | 2 | 65.457 | 10.486 | **6.24x** | 238.56 pipelines/s | 1509.93 pipelines/s | 15913 -> 6003 (-62.3%) | 938.47 -> 161.81 ms (-82.8%) |
| `pipeline` | 4 | 103.220 | 9.710 | **10.63x** | 155.16 pipelines/s | 1645.74 pipelines/s | 26851 -> 9745 (-63.7%) | 2853.24 -> 275.80 ms (-90.3%) |
| `pipeline` | 8 | 163.107 | 11.614 | **14.04x** | 97.21 pipelines/s | 1372.09 pipelines/s | 62144 -> 19839 (-68.1%) | 7549.01 -> 547.28 ms (-92.8%) |
| `hostio` | 1 | 12.097 | 5.238 | **2.31x** | 5266.24 ops/s | 12216.12 ops/s | 1593 -> 1576 (-1.1%) | 87.15 -> 42.10 ms (-51.7%) |
| `hostio` | 2 | 60.023 | 4.213 | **14.25x** | 1069.02 ops/s | 15061.78 ops/s | 13741 -> 2425 (-82.4%) | 683.95 -> 63.18 ms (-90.8%) |
| `hostio` | 4 | 65.890 | 3.256 | **20.23x** | 962.19 ops/s | 19295.80 ops/s | 23135 -> 3130 (-86.5%) | 1104.33 -> 75.43 ms (-93.2%) |
| `hostio` | 8 | 102.648 | 3.459 | **29.68x** | 625.98 ops/s | 18097.60 ops/s | 38295 -> 4312 (-88.7%) | 2673.90 -> 114.91 ms (-95.7%) |
| `net` | 1 | 6.971 | 5.853 | **1.19x** | 8914.22 dgrams/s | 11021.20 dgrams/s | 2096 -> 1093 (-47.9%) | 62.49 -> 57.55 ms (-7.9%) |
| `net` | 2 | 53.109 | 2.378 | **22.33x** | 1113.38 dgrams/s | 27081.64 dgrams/s | 10496 -> 1360 (-87.0%) | 688.07 -> 39.81 ms (-94.2%) |
| `net` | 4 | 53.806 | 1.764 | **30.50x** | 1192.09 dgrams/s | 31821.67 dgrams/s | 14722 -> 1932 (-86.9%) | 928.95 -> 56.18 ms (-94.0%) |
| `net` | 8 | 72.460 | 2.015 | **35.95x** | 862.08 dgrams/s | 27602.40 dgrams/s | 16806 -> 2437 (-85.5%) | 1832.39 -> 84.81 ms (-95.4%) |
| `idle-step` | 1 | 0.030 | 0.021 | **1.44x** | 30626.70 steps/s | 40702.11 steps/s | 16 -> 8 (-50.0%) | 0.41 -> 0.34 ms (-18.2%) |
| `idle-step` | 2 | 0.298 | 0.028 | **10.53x** | 3045.86 steps/s | 30994.06 steps/s | 56 -> 8 (-85.7%) | 4.05 -> 0.45 ms (-88.9%) |
| `idle-step` | 4 | 0.521 | 0.029 | **17.79x** | 1829.56 steps/s | 31825.72 steps/s | 137 -> 8 (-94.2%) | 9.76 -> 0.52 ms (-94.7%) |
| `idle-step` | 8 | 1.211 | 0.030 | **40.17x** | 805.16 steps/s | 30634.67 steps/s | 310 -> 8 (-97.4%) | 31.39 -> 0.60 ms (-98.1%) |
| `move` | 2 | 39.412 | 35.775 | **1.10x** | 25.92 moves/s | 29.40 moves/s | 28343 -> 15247 (-46.2%) | 1029.32 -> 808.91 ms (-21.4%) |
| `move` | 4 | 41.617 | 36.698 | **1.13x** | 24.59 moves/s | 28.96 moves/s | 31447 -> 18983 (-39.6%) | 1404.22 -> 980.42 ms (-30.2%) |
| `move` | 8 | 44.543 | 40.400 | **1.10x** | 23.96 moves/s | 25.44 moves/s | 38317 -> 25861 (-32.5%) | 2854.78 -> 1579.79 ms (-44.7%) |
| `python-boot` | 1 | 353.388 | 252.469 | **1.40x** | 2.62 boots/s | 3.78 boots/s | 88870 -> 26705 (-70.0%) | 1855.69 -> 1278.38 ms (-31.1%) |
| `python-boot` | 2 | 497.810 | 283.634 | **1.76x** | 1.95 boots/s | 3.40 boots/s | 91518 -> 9704 (-89.4%) | 2538.09 -> 1431.64 ms (-43.6%) |
| `python-boot` | 4 | 494.668 | 284.210 | **1.74x** | 1.95 boots/s | 3.42 boots/s | 91997 -> 10491 (-88.6%) | 2550.48 -> 1440.84 ms (-43.5%) |
| `python-boot` | 8 | 498.811 | 298.497 | **1.67x** | 1.94 boots/s | 3.20 boots/s | 92722 -> 13627 (-85.3%) | 2599.20 -> 1553.55 ms (-40.2%) |

### `PausedMachine` & Cold-Boot Lifecycle Deltas

| Suite | vCPUs | Startup Delta | Capture p50 Delta | Resume In-Place Delta | Restore Cold Delta | Move In-Place Delta | Sparse Payload Delta |
|---|---:|---:|---:|---:|---:|---:|---:|
| `idle-step` | 1 | 17.85 -> 10.46 ms (-41.4%) | - | - | - | - | - |
| `idle-step` | 2 | 30.98 -> 25.32 ms (-18.3%) | - | - | - | - | - |
| `idle-step` | 4 | 32.20 -> 29.72 ms (-7.7%) | - | - | - | - | - |
| `idle-step` | 8 | 34.87 -> 39.60 ms (+13.6%) | - | - | - | - | - |
| `move` | 2 | 30.00 -> 24.04 ms (-19.9%) | 29.56 -> 25.93 ms (-12.3%) | 10.03 -> 9.51 ms (-5.2%) | 16.18 -> 15.73 ms (-2.8%) | 29.26 -> 24.48 ms (-16.3%) | 7638347 -> 7783416 (+1.9%) |
| `move` | 4 | 31.79 -> 28.51 ms (-10.3%) | 30.78 -> 25.85 ms (-16.0%) | 10.89 -> 10.02 ms (-8.0%) | 17.22 -> 16.28 ms (-5.5%) | 30.62 -> 24.00 ms (-21.6%) | 8064563 -> 8266888 (+2.5%) |
| `move` | 8 | 35.71 -> 38.91 ms (+9.0%) | 31.88 -> 28.68 ms (-10.0%) | 11.83 -> 11.76 ms (-0.6%) | 18.28 -> 17.84 ms (-2.4%) | 30.54 -> 28.13 ms (-7.9%) | 8904664 -> 9283043 (+4.2%) |
| `python-boot` | 1 | 353.39 -> 252.47 ms (-28.6%) | - | - | - | - | - |
| `python-boot` | 2 | 497.81 -> 283.63 ms (-43.0%) | 193.78 -> 122.90 ms (-36.6%) | 116.21 -> 59.90 ms (-48.5%) | 214.69 -> 65.85 ms (-69.3%) | 245.65 -> 142.91 ms (-41.8%) | 50326989 -> 57713823 (+14.7%) |
| `python-boot` | 4 | 494.67 -> 284.21 ms (-42.5%) | 194.23 -> 125.09 ms (-35.6%) | 116.75 -> 60.29 ms (-48.4%) | 216.89 -> 65.73 ms (-69.7%) | 246.65 -> 126.06 ms (-48.9%) | 50589462 -> 58021310 (+14.7%) |
| `python-boot` | 8 | 498.81 -> 298.50 ms (-40.2%) | 195.41 -> 126.31 ms (-35.4%) | 117.50 -> 61.26 ms (-47.9%) | 215.37 -> 67.50 ms (-68.7%) | 250.35 -> 121.68 ms (-51.4%) | 51036163 -> 58476161 (+14.6%) |
