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
| `devigned/hyperlight-unikraft` | `ada508338e34b504dc022b615245883c0c49573e` |
| `devigned/hyperlight` | `bc7201259258d8214a9ce19ba58f230c041dcf32` |
| `devigned/unikraft` | `bb90873505dbd68fc659e45c7f83bd1e9bc21899` |
| `devigned/app-elfloader` | `3882accb0891d2afbe7a700eb5c12d41712f961c` |
| `elfloader_hyperlight-arm64` | `1a687664…` (`1,229,464` B) |
| `smp_showcase_guest-aarch64` | `6d4652eb…` (`60,192` B, static-PIE `#![no_std]`) |

## Architectural Properties on Apple Silicon HVF

1. **Zero-Trap EL1 Syscalls, CPU Identity, & Cycle Timers:** `aarch64` guest
   threads issue Linux syscalls via `svc #0` directly into Unikraft's `VBAR_EL1`
   vector, read their vCPU index (`0..N-1`) from `TPIDRRO_EL0`, and sample
   monotonic hardware ticks via `isb; mrs cntvct_el0` without VM exits. Every
   `--suite all` and split-`pipeline` cell produces the exact same 64-bit output
   digest on `aarch64` HVF as on `x86_64` KVM, MSHV, and WHP.
2. **Hardware TLB Broadcast (`tlbi vmalle1is`), Zero-Lock Signal Fast Path, & Spinlock Pipe I/O:**
   AArch64 broadcasts inner-shareable TLB invalidations in hardware (`dsb ish;
   tlbi vmalle1is; dsb ish; isb`) with zero IPIs and zero VM exits. Paired with
   the zero-lock syscall-exit signal fast path (`deliver.c`), spinlock-serialized
   pipe buffers with edge-gated `POLLOUT` (`pipe.c`), `2 MiB` BBM-safe
   `mmap_roshare`, and per-CPU 32-frame `ukfallocbuddy` magazines, `pipeline`
   speeds up **`2.31x / 4.77x / 17.12x / 25.08x`** across `1, 2, 4, 8` vCPUs
   relative to `7bbbcc7c` (`10.484 / 17.597 / 49.288 / 146.689 ms -> 4.529 /
   3.693 / 2.879 / 5.850 ms`), reaching **`5,074.21 pipelines/s` (`158.57 MiB/s`,
   `1.45x` scaling vs. `1`v)** at `4` vCPUs while cutting `8`-vCPU host CPU
   `-96.5%` (`7,645.13 -> 270.64 ms`) and `VM Exits` `-61.4%` (`9,562 -> 3,688`).
   Split-`pipeline` attribution (`1, 2, 4, 6, 8` vCPUs) shows `pipeline-pipe`
   dropping **`78.77x`** at `8` vCPUs (`117.620 -> 1.493 ms`, `10,838.69
   pipelines/s` / `338.71 MiB/s` at `6`v, `1.32x / 1.69x / 1.70x / 1.67x`
   positive scaling across `2, 4, 6, 8`v, host CPU `-99.5%`), `pipeline-exec`
   reaching `28,181.93 execs/s` (`1.651 ms`, `1.28x`) at `2` vCPUs, and full
   `pipeline` scaling positively across `2, 4, 6, 8` vCPUs (`3.970 / 3.174 /
   3.847 / 3.915 ms`, `1.24x / 1.48x / 1.30x / 1.26x`).
3. **Persistent `ApPool`, Dormant-AP Epoch Elision, & `hv_vcpu_exit` Wakeups:**
   Untimed-parked APs remain asleep across quiescent host turns (`8 / 24 / 56`
   `Dormant AP Epochs` on `2 / 4 / 8`-vCPU `idle-step`), holding `idle-step` to
   `8` VM exits across `8` steps (`1.0` exit/step) at `0.008 ms` (`1`v) and
   `0.015–0.018 ms` (`2, 4, 8`v), with `2.77 ms` (`1`v) and `5.74–6.54 ms`
   (`2, 4, 8`v) cold native VM startup.
4. **Immediate SMP `hl_async_enqueue` `hostio`, Concurrent `hostsock`, & Work Stealing:**
   Immediate SMP `hl_async_enqueue` flush, busy-BSP syscall-exit draining, and
   reader-shared `dentry_hash_lock` scale `hostio` positively across `2, 4, 8`
   vCPUs (`2.407 / 1.800 / 1.983 ms` p50, **`1.81x / 2.38x / 2.20x`** vs. `1`v),
   peaking at **`33,084.38 ops/s` (`516.94 MiB/s`)** at `4` vCPUs and **`30,524.64
   ops/s` (`476.95 MiB/s`, `2.62x` faster than `7bbbcc7c`, host CPU `-75.3%`)**
   at `8` vCPUs. Concurrent UDP `hostsock` (`Host Steps = 9` and `Signal SGIs`
   `579 -> 17` `-97.1%` at `8`v) scales `net` monotonically across `2, 4, 8`
   vCPUs (`6.958 / 4.646 / 3.830 ms`, `1.53x / 2.29x / 2.84x` vs. `1`v,
   **`16,890.58 dgrams/s` / `32.99 MiB/s`** at `8`v). Across `8` performance
   cores, `compute` reaches **`6.21x` (`2,952.88 Mops/s`)** and `skew` reaches
   **`6.94x` (`3,278.95 Mops/s`)** with `50% / 26% / 13%` hottest-vCPU share.
5. **`SealedHvfSmpInitrd` `2 MiB`-Aligned Cold Boot & Single-VM Process Constraint:**
   `2 MiB` GPA-modulo aligned pre-sealed initrd buffers map directly into
   `hv_vm_map`, booting the `70.3 MiB` `linux/arm64` CPython 3.12 image and
   running a 4-thread Python workload in `112.48 ms` (`1`v) and
   `131.53–135.68 ms` (`2, 4, 8`v — `1.11x` faster than `7bbbcc7c`).
   Because Apple's `Hypervisor.framework` permits at most one `hv_vm` per host
   process, 2-VM stopped-machine live move (`--suite move`) remains Linux
   `x86_64` KVM-only.

---

## Measured Suite Results (`ada50833` + `bc720125` + `bb908735` + `3882accb`)

### Latency, Throughput, and Multi-vCPU Scaling

| Suite | vCPUs | Iters | min (ms) | p50 (ms) | p95 (ms) | p99 (ms) | Throughput | MiB/s | Scale vs 1v | CPUs | Digest |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---|---|
| `compute` | 1 | 8 | 90.049 | 90.497 | 92.519 | 92.519 | 475.23 Mops/s | 11.01 | 1.00x | `0x1` | `0xefde3c691f226b7d` |
| `compute` | 2 | 8 | 46.966 | 47.335 | 47.932 | 47.932 | 910.44 Mops/s | 21.10 | 1.92x | `0x3` | `0xefde3c691f226b7d` |
| `compute` | 4 | 8 | 24.184 | 24.432 | 24.583 | 24.583 | 1768.35 Mops/s | 40.98 | 3.72x | `0xf` | `0xefde3c691f226b7d` |
| `compute` | 8 | 8 | 14.091 | 14.362 | 15.628 | 15.628 | 2952.88 Mops/s | 68.42 | 6.21x | `0xff` | `0xefde3c691f226b7d` |
| `skew` | 1 | 8 | 196.753 | 198.401 | 201.423 | 201.423 | 472.62 Mops/s | 11.93 | 1.00x | `0x1` | `0x6af822981da6d9f6` |
| `skew` | 2 | 8 | 104.205 | 104.565 | 104.748 | 104.748 | 899.89 Mops/s | 22.72 | 1.90x | `0x3` | `0x6af822981da6d9f6` |
| `skew` | 4 | 8 | 53.116 | 53.716 | 54.602 | 54.602 | 1747.80 Mops/s | 44.13 | 3.70x | `0xf` | `0x6af822981da6d9f6` |
| `skew` | 8 | 8 | 27.804 | 28.368 | 29.969 | 29.969 | 3278.95 Mops/s | 82.79 | 6.94x | `0xff` | `0x6af822981da6d9f6` |
| `pipeline` | 1 | 8 | 4.207 | 4.529 | 4.978 | 4.978 | 3500.42 pipelines/s | 109.39 | 1.00x | `0x1` | `0x80805fbe82324911` |
| `pipeline` | 2 | 8 | 3.572 | 3.693 | 4.505 | 4.505 | 4083.31 pipelines/s | 127.60 | 1.17x | `0x3` | `0x80805fbe82324911` |
| `pipeline` | 4 | 8 | 2.810 | 2.879 | 3.898 | 3.898 | 5074.21 pipelines/s | 158.57 | 1.45x | `0xf` | `0x80805fbe82324911` |
| `pipeline` | 8 | 8 | 4.519 | 5.850 | 11.743 | 11.743 | 2435.64 pipelines/s | 76.11 | 0.70x | `0xff` | `0x80805fbe82324911` |
| `hostio` | 1 | 8 | 4.204 | 4.551 | 5.068 | 5.068 | 13900.88 ops/s | 217.20 | 1.00x | `0x1` | `0x53e7bd1dbb0a6f49` |
| `hostio` | 2 | 8 | 2.386 | 2.407 | 2.960 | 2.960 | 25116.40 ops/s | 392.44 | 1.81x | `0x3` | `0x53e7bd1dbb0a6f49` |
| `hostio` | 4 | 8 | 1.563 | 1.800 | 2.311 | 2.311 | 33084.38 ops/s | 516.94 | 2.38x | `0xf` | `0x53e7bd1dbb0a6f49` |
| `hostio` | 8 | 8 | 1.875 | 1.983 | 2.554 | 2.554 | 30524.64 ops/s | 476.95 | 2.20x | `0xff` | `0x53e7bd1dbb0a6f49` |
| `net` | 1 | 8 | 10.271 | 10.661 | 11.537 | 11.537 | 5947.51 dgrams/s | 11.62 | 1.00x | `0x1` | `0x6d323ed640f25384` |
| `net` | 2 | 8 | 6.416 | 6.958 | 7.552 | 7.552 | 9094.62 dgrams/s | 17.76 | 1.53x | `0x3` | `0x6d323ed640f25384` |
| `net` | 4 | 8 | 4.390 | 4.646 | 4.971 | 4.971 | 13629.16 dgrams/s | 26.62 | 2.29x | `0xf` | `0x6d323ed640f25384` |
| `net` | 8 | 8 | 3.561 | 3.830 | 3.922 | 3.922 | 16890.58 dgrams/s | 32.99 | 2.84x | `0xfe` | `0x6d323ed640f25384` |
| `idle-step` | 1 | 8 | 0.007 | 0.008 | 0.010 | 0.010 | 112084.06 steps/s | 0.00 | 1.00x | `0x1` | `0x600d5afecafe0001` |
| `idle-step` | 2 | 8 | 0.014 | 0.015 | 0.025 | 0.025 | 56222.42 steps/s | 0.00 | 0.50x | `0x1` | `0x600d5afecafe0001` |
| `idle-step` | 4 | 8 | 0.016 | 0.017 | 0.028 | 0.028 | 46955.25 steps/s | 0.00 | 0.42x | `0x1` | `0x600d5afecafe0001` |
| `idle-step` | 8 | 8 | 0.017 | 0.018 | 0.022 | 0.022 | 51626.89 steps/s | 0.00 | 0.46x | `0x1` | `0x600d5afecafe0001` |
| `python-boot` | 1 | 5 | 110.856 | 112.479 | 115.655 | 115.655 | 8.78 boots/s | 0.00 | 1.00x | `0x1` | `0x000000000000006e` |
| `python-boot` | 2 | 5 | 130.958 | 131.530 | 134.418 | 134.418 | 7.43 boots/s | 0.00 | 0.85x | `0x3` | `0x000000000000006e` |
| `python-boot` | 4 | 5 | 131.101 | 135.677 | 137.848 | 137.848 | 7.27 boots/s | 0.00 | 0.83x | `0xf` | `0x000000000000006e` |
| `python-boot` | 8 | 5 | 131.814 | 134.490 | 139.863 | 139.863 | 7.28 boots/s | 0.00 | 0.83x | `0xff` | `0x000000000000006e` |

### Host Process CPU & Host Driving Steps

| Suite | vCPUs | User+Sys CPU (ms) | CPU % Wall | Host Steps | Host CBs | Max RSS (KiB) |
|---|---:|---:|---:|---:|---:|---:|
| `compute` | 1 | 725.32 | 99.8% | 8 | 0 | 24016 |
| `compute` | 2 | 736.60 | 194.2% | 8 | 0 | 24992 |
| `compute` | 4 | 746.42 | 382.3% | 8 | 0 | 25632 |
| `compute` | 8 | 765.53 | 654.7% | 8 | 0 | 26752 |
| `skew` | 1 | 1587.93 | 99.7% | 8 | 0 | 26768 |
| `skew` | 2 | 1594.70 | 190.7% | 8 | 0 | 26768 |
| `skew` | 4 | 1618.16 | 375.8% | 8 | 0 | 26768 |
| `skew` | 8 | 1668.38 | 726.9% | 8 | 0 | 29792 |
| `pipeline` | 1 | 36.52 | 99.9% | 8 | 0 | 29808 |
| `pipeline` | 2 | 52.40 | 167.1% | 8 | 0 | 29808 |
| `pipeline` | 4 | 76.70 | 304.1% | 8 | 0 | 29872 |
| `pipeline` | 8 | 270.64 | 515.0% | 8 | 0 | 30352 |
| `hostio` | 1 | 35.18 | 95.5% | 16 | 16 | 30368 |
| `hostio` | 2 | 37.88 | 185.8% | 16 | 16 | 30368 |
| `hostio` | 4 | 46.54 | 300.8% | 16 | 16 | 30368 |
| `hostio` | 8 | 67.12 | 400.2% | 16 | 16 | 30464 |
| `net` | 1 | 76.73 | 89.1% | 3064 | 0 | 30480 |
| `net` | 2 | 85.15 | 151.3% | 219 | 0 | 30480 |
| `net` | 4 | 94.72 | 252.2% | 35 | 0 | 30480 |
| `net` | 8 | 98.72 | 325.7% | 9 | 0 | 31712 |
| `idle-step` | 1 | 0.08 | 107.9% | 8 | 0 | 31728 |
| `idle-step` | 2 | 0.15 | 106.1% | 8 | 0 | 31728 |
| `idle-step` | 4 | 0.19 | 110.3% | 8 | 0 | 31728 |
| `idle-step` | 8 | 0.17 | 109.1% | 8 | 0 | 31728 |
| `python-boot` | 1 | 568.57 | 99.8% | 5 | 0 | 169312 |
| `python-boot` | 2 | 668.07 | 99.2% | 5 | 0 | 170272 |
| `python-boot` | 4 | 678.01 | 98.6% | 5 | 0 | 170640 |
| `python-boot` | 8 | 681.09 | 99.2% | 5 | 0 | 171200 |

### Work-Stealing Balance (`skew`)

| vCPUs | Hottest vCPU Work Share | Ideal Balanced Share | Speedup vs 1v | Ideal Work-Stealing Ceiling |
|---:|---:|---:|---:|---:|
| 1 | 100% | 100.0% | 1.00x | 1.00x |
| 2 | 50% | 50.0% | 1.90x | 2.00x |
| 4 | 26% | 25.0% | 3.70x | 4.00x |
| 8 | 13% | 12.5% | 6.94x | 8.00x |

### Cold-Boot Startup Latency

| Suite | vCPUs | Startup (ms) |
|---|---:|---:|
| `idle-step` | 1 | 2.77 |
| `idle-step` | 2 | 6.06 |
| `idle-step` | 4 | 5.74 |
| `idle-step` | 8 | 6.54 |
| `python-boot` | 1 | 112.48 |
| `python-boot` | 2 | 131.53 |
| `python-boot` | 4 | 135.68 |
| `python-boot` | 8 | 134.49 |

### Hyperlight HVF SMP Per-Port Exit, SGI, & Dormant-AP Telemetry

| Suite | vCPUs | VM Exits | VirtqNotify | Halt | SendIpi | ParkVcpu | Kick EINTR | Scalar OUT | Signal SGIs | Coalesced IPIs | Dormant AP Epochs |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `compute` | 2 | 32 | 0 | 8 | 16 | 8 | 0 | 0 | 8 | 8 | 0 |
| `compute` | 4 | 123 | 0 | 8 | 64 | 39 | 6 | 0 | 13 | 51 | 0 |
| `compute` | 8 | 183 | 0 | 8 | 97 | 72 | 3 | 0 | 16 | 81 | 0 |
| `skew` | 2 | 91 | 0 | 8 | 55 | 21 | 3 | 0 | 10 | 45 | 0 |
| `skew` | 4 | 146 | 0 | 8 | 77 | 45 | 8 | 0 | 19 | 58 | 0 |
| `skew` | 8 | 245 | 0 | 8 | 138 | 85 | 7 | 0 | 13 | 125 | 0 |
| `pipeline` | 2 | 630 | 0 | 8 | 406 | 156 | 30 | 0 | 47 | 359 | 0 |
| `pipeline` | 4 | 577 | 0 | 8 | 308 | 189 | 37 | 0 | 64 | 244 | 0 |
| `pipeline` | 8 | 3688 | 0 | 8 | 2031 | 1087 | 291 | 0 | 356 | 1675 | 0 |
| `hostio` | 2 | 1641 | 1508 | 24 | 59 | 48 | 1 | 0 | 10 | 49 | 16 |
| `hostio` | 4 | 1947 | 1456 | 24 | 237 | 220 | 5 | 0 | 21 | 216 | 48 |
| `hostio` | 8 | 2390 | 1336 | 24 | 525 | 488 | 8 | 0 | 14 | 511 | 112 |
| `net` | 2 | 4798 | 3342 | 227 | 696 | 405 | 48 | 0 | 261 | 435 | 0 |
| `net` | 4 | 4052 | 2478 | 43 | 722 | 659 | 39 | 0 | 81 | 641 | 1 |
| `net` | 8 | 3525 | 2165 | 14 | 647 | 646 | 15 | 0 | 17 | 630 | 6 |
| `idle-step` | 2 | 8 | 0 | 8 | 0 | 0 | 0 | 0 | 0 | 0 | 8 |
| `idle-step` | 4 | 8 | 0 | 8 | 0 | 0 | 0 | 0 | 0 | 0 | 24 |
| `idle-step` | 8 | 8 | 0 | 8 | 0 | 0 | 0 | 0 | 0 | 0 | 56 |
| `python-boot` | 2 | 254 | 105 | 10 | 79 | 49 | 3 | 0 | 3 | 76 | 0 |
| `python-boot` | 4 | 287 | 105 | 10 | 86 | 64 | 6 | 0 | 8 | 78 | 0 |
| `python-boot` | 8 | 324 | 105 | 10 | 84 | 83 | 5 | 0 | 7 | 77 | 20 |

### Split-`pipeline` Attribution (`pipeline-exec` vs. `pipeline-pipe` vs. `pipeline`)

| Suite | vCPUs | p50 (ms) | Throughput | Scale vs 1v | User+Sys CPU (ms) | Port VM Exits | SendIpi | ParkVcpu | Signal SGIs | Digest |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---|
| `pipeline-exec` | 1 | 2.070 | 22086.42 execs/s | 1.00x | 17.32 | - | - | - | - | `0xbf7379622a8ac5ed` |
| `pipeline-exec` | 2 | 1.651 | 28181.93 execs/s | 1.28x | 26.16 | 384 | 177 | 112 | 56 | `0xbf7379622a8ac5ed` |
| `pipeline-exec` | 4 | 1.696 | 26347.31 execs/s | 1.19x | 50.62 | 796 | 406 | 257 | 84 | `0xbf7379622a8ac5ed` |
| `pipeline-exec` | 6 | 2.705 | 17457.72 execs/s | 0.79x | 107.00 | 1743 | 911 | 623 | 140 | `0xbf7379622a8ac5ed` |
| `pipeline-exec` | 8 | 2.797 | 16116.51 execs/s | 0.73x | 135.82 | 2955 | 1550 | 1110 | 208 | `0xbf7379622a8ac5ed` |
| `pipeline-pipe` | 1 | 2.479 | 6372.80 pipelines/s | 1.00x | 20.08 | - | - | - | - | `0x80805fbe82324911` |
| `pipeline-pipe` | 2 | 1.873 | 8431.94 pipelines/s | 1.32x | 23.35 | 307 | 211 | 78 | 13 | `0x80805fbe82324911` |
| `pipeline-pipe` | 4 | 1.442 | 10797.93 pipelines/s | 1.69x | 26.00 | 359 | 222 | 110 | 28 | `0x80805fbe82324911` |
| `pipeline-pipe` | 6 | 1.467 | 10838.69 pipelines/s | 1.70x | 31.64 | 637 | 352 | 216 | 52 | `0x80805fbe82324911` |
| `pipeline-pipe` | 8 | 1.493 | 10664.19 pipelines/s | 1.67x | 36.76 | 828 | 449 | 308 | 64 | `0x80805fbe82324911` |
| `pipeline` | 1 | 5.065 | 3224.36 pipelines/s | 1.00x | 39.33 | - | - | - | - | `0x80805fbe82324911` |
| `pipeline` | 2 | 3.970 | 3995.63 pipelines/s | 1.24x | 54.00 | 657 | 415 | 160 | 51 | `0x80805fbe82324911` |
| `pipeline` | 4 | 3.174 | 4778.08 pipelines/s | 1.48x | 81.36 | 652 | 341 | 202 | 74 | `0x80805fbe82324911` |
| `pipeline` | 6 | 3.847 | 4192.15 pipelines/s | 1.30x | 134.79 | 1425 | 778 | 459 | 103 | `0x80805fbe82324911` |
| `pipeline` | 8 | 3.915 | 4070.56 pipelines/s | 1.26x | 167.89 | 3250 | 1732 | 1067 | 291 | `0x80805fbe82324911` |
