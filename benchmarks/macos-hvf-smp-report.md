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
| `devigned/hyperlight-unikraft` | `2dd16d4cb5e9a3ec7de79e5ba0181bd6a0a5ae6f` |
| `devigned/hyperlight` | `9641ab777b45a64fb4732898e5fbeff7325799ba` |
| `devigned/unikraft` | `b907244aed2b6846d6cffefd0900965849505dd5` |
| `elfloader_hyperlight-arm64` | `615087ed…` (`1,202,136` B) |
| `smp_showcase_guest-aarch64` | `f1ca8500…` (`50,200` B, static-PIE `#![no_std]`) |

## Architectural Properties on Apple Silicon HVF

1. **Zero-Trap EL1 Syscalls, CPU Identity, & Cycle Timers:** `aarch64` guest
   threads issue Linux syscalls via `svc #0` directly into Unikraft's `VBAR_EL1`
   vector, read their vCPU index (`0..N-1`) from `TPIDRRO_EL0`, and sample
   monotonic hardware ticks via `isb; mrs cntvct_el0` without VM exits. Every
   suite produces the exact same 64-bit output digest across `1, 2, 4, 8` vCPUs
   on `aarch64` HVF as on `x86_64` KVM, MSHV, and WHP.
2. **Hardware Inner-Shareable TLB Broadcast (`tlbi vmalle1is`), Shared `ramfs` Frames, & Pre-`ParkVcpu` Spin:**
   Unlike `x86_64`, where cross-CPU page-table shootdowns require
   inter-processor interrupts, AArch64 broadcasts inner-shareable TLB
   invalidations in hardware (`dsb ish; tlbi vmalle1is; dsb ish; isb`) with zero
   IPIs and zero VM exits. Combined with shared read-only `ramfs` ELF frame
   caching (`mmap_roshare`), local-owner `ukplat_smp_sync()` elision, and `4 µs`
   bounded pre-`ParkVcpu` spinning, `pipeline` `SendIpi` exits drop
   `-43.0% / -22.2% / -18.5%` (from `484 / 528 / 4,751` in `3ca7790e` to
   `276 / 411 / 3,874`) and total `VM Exits` fall `-57.1% / -21.5% / -18.7%`
   (`588 / 1,097 / 10,217`, with `16.847 / 48.564 / 109.272 ms` p50 across
   `2, 4, 8` vCPUs).
3. **Persistent `ApPool`, Dormant-AP Epoch Elision, & `hv_vcpu_exit` Wakeups:**
   Untimed-parked APs remain asleep across quiescent host turns (`8 / 24 / 56`
   `Dormant AP Epochs` on `2 / 4 / 8`-vCPU `idle-step`), holding `idle-step` to
   `8` VM exits across `8` steps (`1.0` exit/step) at `0.009 ms` (`1`v) and
   `0.019–0.022 ms` (`2, 4, 8`v), with `2.55 ms` (`1`v) and `5.53–6.00 ms`
   (`2, 4, 8`v) cold native VM startup.
4. **Non-Kicking Host I/O, Unpinned SMP `hostsock`, & Cooperative Work Stealing:**
   Inline `hostfs` servicing (`16` `Host Steps`) reaches `2.065 ms` p50 at `4`
   vCPUs (`30,853.52 ops/s`, `482.09 MiB/s`, `2.01x` vs. `1` vCPU), unpinned
   synchronous SMP `hostsock` sends + persistent datagram `POLLOUT` + optimistic
   `net_recvfrom` cut `2 / 4 / 8`-vCPU `net` `Host Steps` from `911 / 486 / 173`
   to `167 / 32 / 16` and scale `net` monotonically from `5,867.72 dgrams/s`
   (`1`v) to `10,239.58 / 13,132.37 / 13,891.28 dgrams/s` (`1.75x / 2.24x /
   2.37x` across `2 / 4 / 8` vCPUs), `compute` reaches `6.32x` at `8` vCPUs
   (`3,044.01 Mops/s`), and `skew` reaches `6.96x` at `8` vCPUs (`3,361.72
   Mops/s`) with `50% / 26% / 13%` hottest-vCPU work share.
5. **`SealedHvfSmpInitrd` `2 MiB`-Aligned Cold Boot & Single-VM Process Constraint:**
   `2 MiB` GPA-modulo aligned pre-sealed initrd buffers map directly into
   `hv_vm_map`, booting the `70.3 MiB` `linux/arm64` CPython 3.12 image and
   running a 4-thread Python workload in `108.05 ms` (`1`v) and
   `127.87–129.38 ms` (`2, 4, 8`v). Because Apple's `Hypervisor.framework`
   permits at most one `hv_vm` per host process, 2-VM stopped-machine live move
   (`--suite move`) remains Linux `x86_64` KVM-only.

---

## Measured Suite Results (`2dd16d4c` + `9641ab77` + `b907244a`)

### Latency, Throughput, and Multi-vCPU Scaling

| Suite | vCPUs | Iters | min (ms) | p50 (ms) | p95 (ms) | p99 (ms) | Throughput | MiB/s | Scale vs 1v | CPUs | Digest |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---|---|
| `compute` | 1 | 8 | 88.877 | 89.741 | 90.182 | 90.182 | 481.32 Mops/s | 11.15 | 1.00x | `0x1` | `0xefde3c691f226b7d` |
| `compute` | 2 | 8 | 47.240 | 47.338 | 48.295 | 48.295 | 906.34 Mops/s | 21.00 | 1.88x | `0x3` | `0xefde3c691f226b7d` |
| `compute` | 4 | 8 | 24.047 | 24.475 | 24.750 | 24.750 | 1766.71 Mops/s | 40.94 | 3.67x | `0xf` | `0xefde3c691f226b7d` |
| `compute` | 8 | 8 | 14.094 | 14.199 | 14.231 | 14.231 | 3044.01 Mops/s | 70.54 | 6.32x | `0xff` | `0xefde3c691f226b7d` |
| `skew` | 1 | 8 | 193.909 | 194.662 | 195.323 | 195.323 | 483.15 Mops/s | 12.20 | 1.00x | `0x1` | `0x6af822981da6d9f6` |
| `skew` | 2 | 8 | 103.984 | 104.187 | 104.691 | 104.691 | 902.18 Mops/s | 22.78 | 1.87x | `0x3` | `0x6af822981da6d9f6` |
| `skew` | 4 | 8 | 53.088 | 53.711 | 54.785 | 54.785 | 1746.71 Mops/s | 44.10 | 3.62x | `0xf` | `0x6af822981da6d9f6` |
| `skew` | 8 | 8 | 27.488 | 27.674 | 28.706 | 28.706 | 3361.72 Mops/s | 84.88 | 6.96x | `0xff` | `0x6af822981da6d9f6` |
| `pipeline` | 1 | 8 | 9.447 | 9.607 | 10.168 | 10.168 | 1638.77 pipelines/s | 51.21 | 1.00x | `0x1` | `0x80805fbe82324911` |
| `pipeline` | 2 | 8 | 15.921 | 16.847 | 17.316 | 17.316 | 956.20 pipelines/s | 29.88 | 0.58x | `0x3` | `0x80805fbe82324911` |
| `pipeline` | 4 | 8 | 42.033 | 48.564 | 53.517 | 53.517 | 335.08 pipelines/s | 10.47 | 0.20x | `0xf` | `0x80805fbe82324911` |
| `pipeline` | 8 | 8 | 102.446 | 109.272 | 119.793 | 119.793 | 144.84 pipelines/s | 4.53 | 0.09x | `0xff` | `0x80805fbe82324911` |
| `hostio` | 1 | 8 | 4.079 | 4.196 | 4.211 | 4.211 | 15334.87 ops/s | 239.61 | 1.00x | `0x1` | `0x53e7bd1dbb0a6f49` |
| `hostio` | 2 | 8 | 2.503 | 2.610 | 2.729 | 2.729 | 24441.81 ops/s | 381.90 | 1.59x | `0x3` | `0x53e7bd1dbb0a6f49` |
| `hostio` | 4 | 8 | 1.815 | 2.065 | 2.239 | 2.239 | 30853.52 ops/s | 482.09 | 2.01x | `0xf` | `0x53e7bd1dbb0a6f49` |
| `hostio` | 8 | 8 | 4.612 | 5.131 | 6.821 | 6.821 | 11744.58 ops/s | 183.51 | 0.77x | `0xff` | `0x53e7bd1dbb0a6f49` |
| `net` | 1 | 8 | 10.159 | 10.365 | 13.918 | 13.918 | 5867.72 dgrams/s | 11.46 | 1.00x | `0x1` | `0x6d323ed640f25384` |
| `net` | 2 | 8 | 4.717 | 6.602 | 7.012 | 7.012 | 10239.58 dgrams/s | 20.00 | 1.75x | `0x3` | `0x6d323ed640f25384` |
| `net` | 4 | 8 | 4.747 | 4.779 | 5.107 | 5.107 | 13132.37 dgrams/s | 25.65 | 2.24x | `0xf` | `0x6d323ed640f25384` |
| `net` | 8 | 8 | 4.142 | 4.528 | 5.201 | 5.201 | 13891.28 dgrams/s | 27.13 | 2.37x | `0xfe` | `0x6d323ed640f25384` |
| `idle-step` | 1 | 8 | 0.009 | 0.009 | 0.011 | 0.011 | 98765.43 steps/s | 0.00 | 1.00x | `0x1` | `0x600d5afecafe0001` |
| `idle-step` | 2 | 8 | 0.018 | 0.021 | 0.034 | 0.034 | 42714.05 steps/s | 0.00 | 0.43x | `0x1` | `0x600d5afecafe0001` |
| `idle-step` | 4 | 8 | 0.019 | 0.019 | 0.021 | 0.021 | 49433.68 steps/s | 0.00 | 0.50x | `0x1` | `0x600d5afecafe0001` |
| `idle-step` | 8 | 8 | 0.020 | 0.022 | 0.029 | 0.029 | 41370.39 steps/s | 0.00 | 0.42x | `0x1` | `0x600d5afecafe0001` |
| `python-boot` | 1 | 5 | 107.502 | 108.052 | 111.012 | 111.012 | 9.13 boots/s | 0.00 | 1.00x | `0x1` | `0x000000000000006e` |
| `python-boot` | 2 | 5 | 127.231 | 127.900 | 141.988 | 141.988 | 7.51 boots/s | 0.00 | 0.82x | `0x3` | `0x000000000000006e` |
| `python-boot` | 4 | 5 | 125.137 | 127.872 | 129.765 | 129.765 | 7.69 boots/s | 0.00 | 0.84x | `0xf` | `0x000000000000006e` |
| `python-boot` | 8 | 5 | 128.625 | 129.375 | 130.606 | 130.606 | 7.59 boots/s | 0.00 | 0.83x | `0xff` | `0x000000000000006e` |

### Host Process CPU & Host Driving Steps

| Suite | vCPUs | User+Sys CPU (ms) | CPU % Wall | Host Steps | Host CBs | Max RSS (KiB) |
|---|---:|---:|---:|---:|---:|---:|
| `compute` | 1 | 716.72 | 99.9% | 8 | 0 | 24064 |
| `compute` | 2 | 739.51 | 194.1% | 8 | 0 | 24576 |
| `compute` | 4 | 762.12 | 390.0% | 8 | 0 | 25168 |
| `compute` | 8 | 791.38 | 697.8% | 8 | 0 | 26096 |
| `skew` | 1 | 1556.06 | 99.9% | 8 | 0 | 26112 |
| `skew` | 2 | 1665.57 | 199.7% | 8 | 0 | 26112 |
| `skew` | 4 | 1655.80 | 384.3% | 8 | 0 | 26112 |
| `skew` | 8 | 1690.09 | 755.0% | 8 | 0 | 27984 |
| `pipeline` | 1 | 78.10 | 100.0% | 8 | 0 | 28000 |
| `pipeline` | 2 | 258.12 | 192.8% | 8 | 0 | 28000 |
| `pipeline` | 4 | 1488.20 | 389.6% | 8 | 0 | 28624 |
| `pipeline` | 8 | 6597.98 | 746.6% | 8 | 0 | 29216 |
| `hostio` | 1 | 33.39 | 100.0% | 16 | 16 | 29232 |
| `hostio` | 2 | 40.47 | 193.2% | 16 | 16 | 29232 |
| `hostio` | 4 | 58.64 | 353.4% | 16 | 16 | 29232 |
| `hostio` | 8 | 281.14 | 644.9% | 16 | 16 | 29232 |
| `net` | 1 | 75.71 | 86.8% | 3076 | 0 | 29232 |
| `net` | 2 | 82.37 | 164.7% | 167 | 0 | 29232 |
| `net` | 4 | 110.99 | 284.7% | 32 | 0 | 29232 |
| `net` | 8 | 188.14 | 510.5% | 16 | 0 | 29232 |
| `idle-step` | 1 | 0.08 | 103.7% | 8 | 0 | 29232 |
| `idle-step` | 2 | 0.18 | 95.6% | 8 | 0 | 29232 |
| `idle-step` | 4 | 0.18 | 113.1% | 8 | 0 | 29232 |
| `idle-step` | 8 | 0.20 | 105.0% | 8 | 0 | 29232 |
| `python-boot` | 1 | 547.68 | 100.0% | 5 | 0 | 167856 |
| `python-boot` | 2 | 649.80 | 97.5% | 5 | 0 | 169504 |
| `python-boot` | 4 | 645.55 | 99.3% | 5 | 0 | 169824 |
| `python-boot` | 8 | 664.50 | 100.9% | 5 | 0 | 170448 |

### Work-Stealing Balance (`skew`)

| vCPUs | Hottest vCPU Work Share | Ideal Balanced Share | Speedup vs 1v | Ideal Work-Stealing Ceiling |
|---:|---:|---:|---:|---:|
| 1 | 100% | 100.0% | 1.00x | 1.00x |
| 2 | 50% | 50.0% | 1.87x | 2.00x |
| 4 | 26% | 25.0% | 3.62x | 4.00x |
| 8 | 13% | 12.5% | 6.96x | 8.00x |

### Cold-Boot Startup Latency

| Suite | vCPUs | Startup (ms) |
|---|---:|---:|
| `idle-step` | 1 | 2.55 |
| `idle-step` | 2 | 5.53 |
| `idle-step` | 4 | 5.74 |
| `idle-step` | 8 | 6.00 |
| `python-boot` | 1 | 108.05 |
| `python-boot` | 2 | 127.90 |
| `python-boot` | 4 | 127.87 |
| `python-boot` | 8 | 129.38 |

### Hyperlight HVF SMP Per-Port Exit, SGI, & Dormant-AP Telemetry

| Suite | vCPUs | VM Exits | VirtqNotify | Halt | SendIpi | ParkVcpu | Kick EINTR | Scalar OUT | Signal SGIs | Coalesced IPIs | Dormant AP Epochs |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `compute` | 2 | 40 | 0 | 8 | 16 | 8 | 0 | 0 | 8 | 8 | 0 |
| `compute` | 4 | 106 | 0 | 8 | 36 | 29 | 5 | 0 | 28 | 8 | 0 |
| `compute` | 8 | 199 | 0 | 8 | 66 | 62 | 5 | 0 | 58 | 8 | 0 |
| `skew` | 2 | 59 | 0 | 8 | 22 | 14 | 3 | 0 | 11 | 11 | 0 |
| `skew` | 4 | 116 | 0 | 8 | 38 | 33 | 6 | 0 | 31 | 7 | 0 |
| `skew` | 8 | 243 | 0 | 8 | 100 | 64 | 10 | 0 | 60 | 40 | 0 |
| `pipeline` | 2 | 588 | 0 | 8 | 276 | 138 | 49 | 0 | 117 | 159 | 0 |
| `pipeline` | 4 | 1097 | 0 | 8 | 411 | 331 | 23 | 0 | 324 | 87 | 0 |
| `pipeline` | 8 | 10217 | 0 | 8 | 3874 | 3065 | 268 | 0 | 3001 | 873 | 0 |
| `hostio` | 2 | 1629 | 1494 | 24 | 42 | 34 | 1 | 0 | 34 | 8 | 16 |
| `hostio` | 4 | 2019 | 1420 | 24 | 198 | 187 | 6 | 0 | 184 | 14 | 48 |
| `hostio` | 8 | 3638 | 1222 | 24 | 811 | 785 | 19 | 0 | 777 | 34 | 112 |
| `net` | 2 | 4301 | 2620 | 175 | 694 | 392 | 41 | 0 | 379 | 315 | 8 |
| `net` | 4 | 4068 | 2187 | 39 | 655 | 588 | 31 | 0 | 568 | 87 | 29 |
| `net` | 8 | 3657 | 1899 | 18 | 596 | 568 | 20 | 0 | 556 | 40 | 62 |
| `idle-step` | 2 | 8 | 0 | 8 | 0 | 0 | 0 | 0 | 0 | 0 | 8 |
| `idle-step` | 4 | 8 | 0 | 8 | 0 | 0 | 0 | 0 | 0 | 0 | 24 |
| `idle-step` | 8 | 8 | 0 | 8 | 0 | 0 | 0 | 0 | 0 | 0 | 56 |
| `python-boot` | 2 | 185 | 105 | 10 | 20 | 25 | 0 | 0 | 20 | 0 | 0 |
| `python-boot` | 4 | 205 | 105 | 10 | 20 | 35 | 0 | 0 | 20 | 0 | 0 |
| `python-boot` | 8 | 254 | 105 | 10 | 23 | 58 | 0 | 0 | 23 | 0 | 20 |
