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
- **CPython Initrd (`linux/arm64`):** `python-conformance.cpio` (`73,684,480` B, SHA-256 `bfc633044076e0f03398872fcc705215539ee0b0b1b4d1a79345f30147f5f95d`)

| Component | Revision / Artifact |
|---|---|
| `devigned/hyperlight-unikraft` | `3ca7790e532e530979e037b25bbd3d4422223058` |
| `devigned/hyperlight` | `6da2704a6407c4c570dc841f6a86565428460711` |
| `devigned/unikraft` | `c997006e702728c9de914e14d0ed39eb5222a924` |
| `elfloader_hyperlight-arm64` | `f208243c…` (`1,183,768` B) |
| `smp_showcase_guest-aarch64` | `f1ca8500…` (`50,200` B, static-PIE `#![no_std]`) |

## Architectural Properties on Apple Silicon HVF

1. **Zero-Trap EL1 Syscalls, CPU Identity, & Cycle Timers:** `aarch64` guest
   threads issue Linux syscalls via `svc #0` directly into Unikraft's `VBAR_EL1`
   vector, read their vCPU index (`0..N-1`) from `TPIDRRO_EL0`, and sample
   monotonic hardware ticks via `isb; mrs cntvct_el0` without VM exits. Every
   suite produces the exact same 64-bit output digest across `1, 2, 4, 8` vCPUs
   on `aarch64` HVF as on `x86_64` KVM.
2. **Hardware Inner-Shareable TLB Broadcast (`tlbi vmalle1is`):** Unlike `x86_64`,
   where cross-CPU page-table shootdowns require inter-processor interrupts,
   AArch64 broadcasts inner-shareable TLB invalidations in hardware (`dsb ish;
   tlbi vmalle1is; dsb ish; isb`) with zero IPIs and zero VM exits. On
   `pipeline` (`vfork` + `execve` + VMA unmaps), `SendIpi` exits measure `484`,
   `528`, and `4,751` across `2, 4, 8` vCPUs (`18.025 ms`, `50.160 ms`, and
   `111.214 ms` p50).
3. **Persistent `ApPool`, Dormant-AP Epoch Elision, & `hv_vcpu_exit` Wakeups:**
   Untimed-parked APs remain asleep across quiescent host turns (`8 / 24 / 56`
   `Dormant AP Epochs` on `2 / 4 / 8`-vCPU `idle-step`), holding `idle-step` to
   `8` VM exits across `8` steps (`1.0` exit/step) at `0.010 ms` (`1`v) and
   `0.018–0.023 ms` (`2, 4, 8`v), with `2.80 ms` (`1`v) and `5.74–6.50 ms`
   (`2, 4, 8`v) cold native VM startup.
4. **Non-Kicking Host I/O & Cooperative Idle-AP Work Stealing:** Inline `hostfs`
   servicing (`16` `Host Steps`) reaches `2.236 ms` p50 at `4` vCPUs (`21,272.25
   ops/s` / `332.38 MiB/s` at `2` vCPUs, `1.44x` vs `1` vCPU), `net` scales
   monotonically from `6,670.77 dgrams/s` (`1`v) to `13,781.87 dgrams/s` at `8`
   vCPUs (`2.07x` vs `1` vCPU), `compute` reaches `6.14x` at `8` vCPUs
   (`2,923.60 Mops/s`), and `skew` reaches `6.98x` at `8` vCPUs (`3,354.14
   Mops/s`) with `50% / 26% / 13%` hottest-vCPU work share.
5. **`SealedHvfSmpInitrd` Cold Boot & Single-VM Process Constraint:** Pre-sealed
   page-aligned initrd buffers map directly into `hv_vm_map`, booting the
   `70.3 MiB` `linux/arm64` CPython 3.12 image and running a 4-thread Python
   workload in `115.25 ms` (`1`v) and `129.20–133.52 ms` (`2, 4, 8`v). Because
   Apple's `Hypervisor.framework` permits at most one `hv_vm` per host process,
   2-VM stopped-machine live move (`--suite move`) remains Linux `x86_64`
   KVM-only.

---

## Measured Suite Results (`3ca7790e` + `6da2704a` + `c997006e`)

### Latency, Throughput, and Multi-vCPU Scaling

| Suite | vCPUs | Iters | min (ms) | p50 (ms) | p95 (ms) | p99 (ms) | Throughput | MiB/s | Scale vs 1v | CPUs | Digest |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---|---|
| `compute` | 1 | 8 | 89.880 | 90.162 | 91.854 | 91.854 | 476.30 Mops/s | 11.04 | 1.00x | `0x1` | `0xefde3c691f226b7d` |
| `compute` | 2 | 8 | 47.361 | 47.578 | 47.884 | 47.884 | 906.38 Mops/s | 21.00 | 1.90x | `0x3` | `0xefde3c691f226b7d` |
| `compute` | 4 | 8 | 24.045 | 24.368 | 24.740 | 24.740 | 1767.68 Mops/s | 40.96 | 3.71x | `0xf` | `0xefde3c691f226b7d` |
| `compute` | 8 | 8 | 14.268 | 14.375 | 16.364 | 16.364 | 2923.60 Mops/s | 67.74 | 6.14x | `0xff` | `0xefde3c691f226b7d` |
| `skew` | 1 | 8 | 194.983 | 195.453 | 197.059 | 197.059 | 480.77 Mops/s | 12.14 | 1.00x | `0x1` | `0x6af822981da6d9f6` |
| `skew` | 2 | 8 | 103.919 | 104.653 | 105.934 | 105.934 | 898.04 Mops/s | 22.67 | 1.87x | `0x3` | `0x6af822981da6d9f6` |
| `skew` | 4 | 8 | 53.636 | 53.912 | 54.685 | 54.685 | 1739.54 Mops/s | 43.92 | 3.62x | `0xf` | `0x6af822981da6d9f6` |
| `skew` | 8 | 8 | 27.547 | 27.772 | 28.990 | 28.990 | 3354.14 Mops/s | 84.68 | 6.98x | `0xff` | `0x6af822981da6d9f6` |
| `pipeline` | 1 | 8 | 9.629 | 10.105 | 11.005 | 11.005 | 1566.35 pipelines/s | 48.95 | 1.00x | `0x1` | `0x80805fbe82324911` |
| `pipeline` | 2 | 8 | 17.912 | 18.025 | 19.766 | 19.766 | 872.29 pipelines/s | 27.26 | 0.56x | `0x3` | `0x80805fbe82324911` |
| `pipeline` | 4 | 8 | 39.446 | 50.160 | 57.656 | 57.656 | 324.72 pipelines/s | 10.15 | 0.21x | `0xf` | `0x80805fbe82324911` |
| `pipeline` | 8 | 8 | 90.388 | 111.214 | 118.630 | 118.630 | 146.71 pipelines/s | 4.58 | 0.09x | `0xff` | `0x80805fbe82324911` |
| `hostio` | 1 | 8 | 4.186 | 4.216 | 4.506 | 4.506 | 14794.07 ops/s | 231.16 | 1.00x | `0x1` | `0x53e7bd1dbb0a6f49` |
| `hostio` | 2 | 8 | 2.659 | 2.724 | 3.817 | 3.817 | 21272.25 ops/s | 332.38 | 1.44x | `0x3` | `0x53e7bd1dbb0a6f49` |
| `hostio` | 4 | 8 | 2.132 | 2.236 | 11.103 | 11.103 | 17993.69 ops/s | 281.15 | 1.22x | `0xf` | `0x53e7bd1dbb0a6f49` |
| `hostio` | 8 | 8 | 4.327 | 5.445 | 5.759 | 5.759 | 12259.95 ops/s | 191.56 | 0.83x | `0xff` | `0x53e7bd1dbb0a6f49` |
| `net` | 1 | 8 | 8.699 | 9.057 | 13.411 | 13.411 | 6670.77 dgrams/s | 13.03 | 1.00x | `0x1` | `0x6d323ed640f25384` |
| `net` | 2 | 8 | 6.918 | 7.196 | 7.955 | 7.955 | 8625.74 dgrams/s | 16.85 | 1.29x | `0x3` | `0x6d323ed640f25384` |
| `net` | 4 | 8 | 5.414 | 5.743 | 6.489 | 6.489 | 10898.76 dgrams/s | 21.29 | 1.63x | `0xf` | `0x6d323ed640f25384` |
| `net` | 8 | 8 | 4.211 | 4.315 | 4.901 | 4.901 | 13781.87 dgrams/s | 26.92 | 2.07x | `0xff` | `0x6d323ed640f25384` |
| `idle-step` | 1 | 8 | 0.009 | 0.010 | 0.012 | 0.012 | 88970.94 steps/s | 0.00 | 1.00x | `0x1` | `0x600d5afecafe0001` |
| `idle-step` | 2 | 8 | 0.018 | 0.018 | 0.028 | 0.028 | 47512.99 steps/s | 0.00 | 0.53x | `0x1` | `0x600d5afecafe0001` |
| `idle-step` | 4 | 8 | 0.018 | 0.021 | 0.058 | 0.058 | 33200.81 steps/s | 0.00 | 0.37x | `0x1` | `0x600d5afecafe0001` |
| `idle-step` | 8 | 8 | 0.020 | 0.023 | 0.030 | 0.030 | 39064.03 steps/s | 0.00 | 0.44x | `0x1` | `0x600d5afecafe0001` |
| `python-boot` | 1 | 5 | 112.738 | 115.251 | 116.495 | 116.495 | 8.65 boots/s | 0.00 | 1.00x | `0x1` | `0x000000000000006e` |
| `python-boot` | 2 | 5 | 125.949 | 129.200 | 136.451 | 136.451 | 7.55 boots/s | 0.00 | 0.87x | `0x3` | `0x000000000000006e` |
| `python-boot` | 4 | 5 | 128.983 | 130.145 | 131.807 | 131.807 | 7.54 boots/s | 0.00 | 0.87x | `0xf` | `0x000000000000006e` |
| `python-boot` | 8 | 5 | 131.497 | 133.516 | 134.351 | 134.351 | 7.36 boots/s | 0.00 | 0.85x | `0xff` | `0x000000000000006e` |

### Host Process CPU & Host Driving Steps

| Suite | vCPUs | User+Sys CPU (ms) | CPU % Wall | Host Steps | Host CBs | Max RSS (KiB) |
|---|---:|---:|---:|---:|---:|---:|
| `compute` | 1 | 722.00 | 99.6% | 8 | 0 | 23872 |
| `compute` | 2 | 741.88 | 194.8% | 8 | 0 | 24448 |
| `compute` | 4 | 759.61 | 388.9% | 8 | 0 | 25072 |
| `compute` | 8 | 790.35 | 669.3% | 8 | 0 | 25920 |
| `skew` | 1 | 1562.18 | 99.8% | 8 | 0 | 25936 |
| `skew` | 2 | 1669.38 | 199.2% | 8 | 0 | 25936 |
| `skew` | 4 | 1671.81 | 386.4% | 8 | 0 | 25936 |
| `skew` | 8 | 1691.50 | 753.9% | 8 | 0 | 27840 |
| `pipeline` | 1 | 81.63 | 99.9% | 8 | 0 | 27856 |
| `pipeline` | 2 | 282.01 | 192.2% | 8 | 0 | 27856 |
| `pipeline` | 4 | 1526.68 | 387.3% | 8 | 0 | 29648 |
| `pipeline` | 8 | 6239.45 | 715.2% | 8 | 0 | 30768 |
| `hostio` | 1 | 34.56 | 99.9% | 16 | 16 | 30784 |
| `hostio` | 2 | 46.27 | 192.2% | 16 | 16 | 30784 |
| `hostio` | 4 | 84.72 | 297.7% | 16 | 16 | 30784 |
| `hostio` | 8 | 256.77 | 614.8% | 16 | 16 | 30784 |
| `net` | 1 | 62.17 | 81.0% | 2576 | 0 | 30784 |
| `net` | 2 | 82.60 | 139.2% | 911 | 0 | 30784 |
| `net` | 4 | 94.23 | 200.6% | 486 | 0 | 30784 |
| `net` | 8 | 130.02 | 350.0% | 173 | 0 | 30784 |
| `idle-step` | 1 | 0.09 | 104.5% | 8 | 0 | 30784 |
| `idle-step` | 2 | 0.17 | 103.9% | 8 | 0 | 30784 |
| `idle-step` | 4 | 0.20 | 83.0% | 8 | 0 | 30784 |
| `idle-step` | 8 | 0.21 | 101.6% | 8 | 0 | 30784 |
| `python-boot` | 1 | 577.47 | 99.9% | 5 | 0 | 169360 |
| `python-boot` | 2 | 656.30 | 99.1% | 5 | 0 | 169360 |
| `python-boot` | 4 | 659.43 | 99.5% | 5 | 0 | 169360 |
| `python-boot` | 8 | 680.35 | 100.2% | 5 | 0 | 169360 |

### Work-Stealing Balance (`skew`)

| vCPUs | Hottest vCPU Work Share | Ideal Balanced Share | Speedup vs 1v | Ideal Work-Stealing Ceiling |
|---:|---:|---:|---:|---:|
| 1 | 100% | 100.0% | 1.00x | 1.00x |
| 2 | 50% | 50.0% | 1.87x | 2.00x |
| 4 | 26% | 25.0% | 3.62x | 4.00x |
| 8 | 13% | 12.5% | 6.98x | 8.00x |

### Cold-Boot Startup Latency

| Suite | vCPUs | Startup (ms) |
|---|---:|---:|
| `idle-step` | 1 | 2.80 |
| `idle-step` | 2 | 5.74 |
| `idle-step` | 4 | 6.17 |
| `idle-step` | 8 | 6.50 |
| `python-boot` | 1 | 115.25 |
| `python-boot` | 2 | 129.20 |
| `python-boot` | 4 | 130.14 |
| `python-boot` | 8 | 133.52 |

### Hyperlight HVF SMP Per-Port Exit, SGI, & Dormant-AP Telemetry

| Suite | vCPUs | VM Exits | VirtqNotify | Halt | SendIpi | ParkVcpu | Kick EINTR | Scalar OUT | Signal SGIs | Coalesced IPIs | Dormant AP Epochs |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `compute` | 2 | 43 | 0 | 8 | 16 | 9 | 1 | 0 | 9 | 7 | 0 |
| `compute` | 4 | 116 | 0 | 8 | 38 | 33 | 8 | 0 | 29 | 9 | 0 |
| `compute` | 8 | 196 | 0 | 8 | 65 | 60 | 3 | 0 | 60 | 5 | 0 |
| `skew` | 2 | 58 | 0 | 8 | 20 | 14 | 5 | 0 | 11 | 9 | 0 |
| `skew` | 4 | 112 | 0 | 8 | 35 | 32 | 8 | 0 | 29 | 6 | 0 |
| `skew` | 8 | 249 | 0 | 8 | 112 | 62 | 7 | 0 | 60 | 52 | 0 |
| `pipeline` | 2 | 1372 | 0 | 8 | 484 | 354 | 190 | 0 | 336 | 148 | 0 |
| `pipeline` | 4 | 1397 | 0 | 8 | 528 | 413 | 43 | 0 | 405 | 123 | 0 |
| `pipeline` | 8 | 12567 | 0 | 8 | 4751 | 3752 | 342 | 0 | 3714 | 1037 | 0 |
| `hostio` | 2 | 1713 | 1492 | 24 | 68 | 64 | 2 | 0 | 63 | 5 | 16 |
| `hostio` | 4 | 2364 | 1405 | 24 | 319 | 307 | 4 | 0 | 305 | 14 | 48 |
| `hostio` | 8 | 3971 | 1230 | 24 | 915 | 895 | 14 | 0 | 893 | 22 | 112 |
| `net` | 2 | 2746 | 520 | 1372 | 287 | 283 | 5 | 0 | 279 | 8 | 1099 |
| `net` | 4 | 2894 | 792 | 726 | 464 | 453 | 9 | 0 | 450 | 14 | 1768 |
| `net` | 8 | 3305 | 1107 | 281 | 638 | 637 | 6 | 0 | 636 | 2 | 1406 |
| `idle-step` | 2 | 8 | 0 | 8 | 0 | 0 | 0 | 0 | 0 | 0 | 8 |
| `idle-step` | 4 | 8 | 0 | 8 | 0 | 0 | 0 | 0 | 0 | 0 | 24 |
| `idle-step` | 8 | 8 | 0 | 8 | 0 | 0 | 0 | 0 | 0 | 0 | 56 |
| `python-boot` | 2 | 185 | 105 | 10 | 20 | 25 | 0 | 0 | 20 | 0 | 0 |
| `python-boot` | 4 | 227 | 105 | 10 | 26 | 41 | 4 | 0 | 26 | 0 | 0 |
| `python-boot` | 8 | 297 | 105 | 10 | 36 | 71 | 4 | 0 | 36 | 0 | 20 |
