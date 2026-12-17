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
| `devigned/hyperlight-unikraft` | `7bbbcc7cc3c41a84c3587fec58039413c7da7834` |
| `devigned/hyperlight` | `a8a3b59c0d231cd6a9cc27ff3416a4cb7d252a8f` |
| `devigned/unikraft` | `781c765a72e95a86a0ce406cfb610acf6699dfff` |
| `devigned/app-elfloader` | `3882accb0891d2afbe7a700eb5c12d41712f961c` |
| `elfloader_hyperlight-arm64` | `3309f1c5…` (`1,210,968` B) |
| `smp_showcase_guest-aarch64` | `f1ca8500…` (`50,200` B, static-PIE `#![no_std]`) |

## Architectural Properties on Apple Silicon HVF

1. **Zero-Trap EL1 Syscalls, CPU Identity, & Cycle Timers:** `aarch64` guest
   threads issue Linux syscalls via `svc #0` directly into Unikraft's `VBAR_EL1`
   vector, read their vCPU index (`0..N-1`) from `TPIDRRO_EL0`, and sample
   monotonic hardware ticks via `isb; mrs cntvct_el0` without VM exits. Every
   suite produces the exact same 64-bit output digest across `1, 2, 4, 8` vCPUs
   on `aarch64` HVF as on `x86_64` KVM, MSHV, and WHP.
2. **Hardware Inner-Shareable TLB Broadcast (`tlbi vmalle1is`), BBM-Safe `2 MiB` `mmap_roshare`, & Magazines:**
   AArch64 broadcasts inner-shareable TLB invalidations in hardware (`dsb ish;
   tlbi vmalle1is; dsb ish; isb`) with zero IPIs and zero VM exits, enforcing
   architectural break-before-make invalidation across `2 MiB` L2 block splits.
   Combined with bounded `pread()` ELF header parsing, per-CPU 32-frame
   `ukfallocbuddy` magazines, reader-shared `ramfs` / `dentry` rwlocks, and
   wake-one `uk_mutex`, `pipeline` `VM Exits` drop `-22.1%` at `2` vCPUs (`588
   -> 458` vs. `2dd16d4c`, `SendIpi` `276 -> 208` `-24.6%`) and `-6.4%` at `8`
   vCPUs (`10,217 -> 9,562`, `ParkVcpu` `3,065 -> 2,700` `-11.9%`).
3. **Persistent `ApPool`, Dormant-AP Epoch Elision, & `hv_vcpu_exit` Wakeups:**
   Untimed-parked APs remain asleep across quiescent host turns (`8 / 24 / 56`
   `Dormant AP Epochs` on `2 / 4 / 8`-vCPU `idle-step`), holding `idle-step` to
   `8` VM exits across `8` steps (`1.0` exit/step) at `0.009 ms` (`1`v) and
   `0.019–0.025 ms` (`2, 4, 8`v), with `3.04 ms` (`1`v) and `5.98–6.75 ms`
   (`2, 4, 8`v) cold native VM startup.
4. **Reader-Shared VFS `hostio`, Unpinned SMP `hostsock`, & Cooperative Work Stealing:**
   Inline `hostfs` servicing (`16` `Host Steps`) with reader-shared
   `dentry_hash_lock` and wake-one `uk_mutex` reaches `2.196 ms` p50 at `4`
   vCPUs (`25,187.04 ops/s`, `393.55 MiB/s`, `1.72x` vs. `1` vCPU) and cuts
   `8`-vCPU `hostio` `SendIpi` `-45.1%` (`811 -> 445` vs. `2dd16d4c`),
   `ParkVcpu` `-43.6%` (`785 -> 443`), and `VM Exits` `-29.1%` (`3,638 ->
   2,580`). Unpinned synchronous SMP `hostsock` (`162 / 29 / 16` `Host Steps`
   across `2 / 4 / 8`v) reaches `14,101.83 dgrams/s` (`27.54 MiB/s`, `2.48x` vs.
   `1` vCPU) at `8` vCPUs, while `compute` reaches `5.79x` (`2,732.45 Mops/s`)
   and `skew` reaches `6.78x` (`3,199.60 Mops/s`) with `50% / 26% / 13%`
   hottest-vCPU work share.
5. **`SealedHvfSmpInitrd` `2 MiB`-Aligned Cold Boot & Single-VM Process Constraint:**
   `2 MiB` GPA-modulo aligned pre-sealed initrd buffers map directly into
   `hv_vm_map`, booting the `70.3 MiB` `linux/arm64` CPython 3.12 image and
   running a 4-thread Python workload in `115.02 ms` (`1`v) and
   `146.16–150.46 ms` (`2, 4, 8`v). Because Apple's `Hypervisor.framework`
   permits at most one `hv_vm` per host process, 2-VM stopped-machine live move
   (`--suite move`) remains Linux `x86_64` KVM-only.

---

## Measured Suite Results (`7bbbcc7c` + `a8a3b59c` + `781c765a` + `3882accb`)

### Latency, Throughput, and Multi-vCPU Scaling

| Suite | vCPUs | Iters | min (ms) | p50 (ms) | p95 (ms) | p99 (ms) | Throughput | MiB/s | Scale vs 1v | CPUs | Digest |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---|---|
| `compute` | 1 | 8 | 89.740 | 90.195 | 96.515 | 96.515 | 472.22 Mops/s | 10.94 | 1.00x | `0x1` | `0xefde3c691f226b7d` |
| `compute` | 2 | 8 | 47.334 | 48.734 | 55.321 | 55.321 | 870.57 Mops/s | 20.17 | 1.84x | `0x3` | `0xefde3c691f226b7d` |
| `compute` | 4 | 8 | 24.545 | 24.732 | 25.479 | 25.479 | 1734.27 Mops/s | 40.19 | 3.67x | `0xf` | `0xefde3c691f226b7d` |
| `compute` | 8 | 8 | 14.398 | 14.927 | 17.545 | 17.545 | 2732.45 Mops/s | 63.32 | 5.79x | `0xff` | `0xefde3c691f226b7d` |
| `skew` | 1 | 8 | 196.159 | 199.493 | 201.760 | 201.760 | 472.16 Mops/s | 11.92 | 1.00x | `0x1` | `0x6af822981da6d9f6` |
| `skew` | 2 | 8 | 103.954 | 105.018 | 109.699 | 109.699 | 887.15 Mops/s | 22.40 | 1.88x | `0x3` | `0x6af822981da6d9f6` |
| `skew` | 4 | 8 | 53.345 | 53.735 | 55.930 | 55.930 | 1735.67 Mops/s | 43.82 | 3.68x | `0xf` | `0x6af822981da6d9f6` |
| `skew` | 8 | 8 | 27.940 | 29.089 | 32.074 | 32.074 | 3199.60 Mops/s | 80.78 | 6.78x | `0xff` | `0x6af822981da6d9f6` |
| `pipeline` | 1 | 8 | 9.861 | 10.484 | 13.171 | 13.171 | 1411.09 pipelines/s | 44.10 | 1.00x | `0x1` | `0x80805fbe82324911` |
| `pipeline` | 2 | 8 | 16.765 | 17.597 | 19.255 | 19.255 | 889.57 pipelines/s | 27.80 | 0.63x | `0x3` | `0x80805fbe82324911` |
| `pipeline` | 4 | 8 | 45.198 | 49.288 | 60.368 | 60.368 | 303.00 pipelines/s | 9.47 | 0.21x | `0xf` | `0x80805fbe82324911` |
| `pipeline` | 8 | 8 | 118.340 | 146.689 | 181.222 | 181.222 | 108.27 pipelines/s | 3.38 | 0.08x | `0xff` | `0x80805fbe82324911` |
| `hostio` | 1 | 8 | 4.256 | 4.354 | 4.507 | 4.507 | 14650.74 ops/s | 228.92 | 1.00x | `0x1` | `0x53e7bd1dbb0a6f49` |
| `hostio` | 2 | 8 | 2.938 | 3.160 | 4.576 | 4.576 | 19010.28 ops/s | 297.04 | 1.30x | `0x3` | `0x53e7bd1dbb0a6f49` |
| `hostio` | 4 | 8 | 2.047 | 2.196 | 3.200 | 3.200 | 25187.04 ops/s | 393.55 | 1.72x | `0xf` | `0x53e7bd1dbb0a6f49` |
| `hostio` | 8 | 8 | 4.338 | 5.191 | 5.865 | 5.865 | 12058.51 ops/s | 188.41 | 0.82x | `0xff` | `0x53e7bd1dbb0a6f49` |
| `net` | 1 | 8 | 10.212 | 10.669 | 15.280 | 15.280 | 5695.31 dgrams/s | 11.12 | 1.00x | `0x1` | `0x6d323ed640f25384` |
| `net` | 2 | 8 | 4.489 | 6.239 | 7.114 | 7.114 | 10402.13 dgrams/s | 20.32 | 1.83x | `0x3` | `0x6d323ed640f25384` |
| `net` | 4 | 8 | 4.612 | 6.430 | 12.735 | 12.735 | 8905.48 dgrams/s | 17.39 | 1.56x | `0xe` | `0x6d323ed640f25384` |
| `net` | 8 | 8 | 4.354 | 4.484 | 4.635 | 4.635 | 14101.83 dgrams/s | 27.54 | 2.48x | `0xfe` | `0x6d323ed640f25384` |
| `idle-step` | 1 | 8 | 0.009 | 0.009 | 0.012 | 0.012 | 91734.70 steps/s | 0.00 | 1.00x | `0x1` | `0x600d5afecafe0001` |
| `idle-step` | 2 | 8 | 0.019 | 0.025 | 0.036 | 0.036 | 35734.23 steps/s | 0.00 | 0.39x | `0x1` | `0x600d5afecafe0001` |
| `idle-step` | 4 | 8 | 0.018 | 0.019 | 0.023 | 0.023 | 48521.61 steps/s | 0.00 | 0.53x | `0x1` | `0x600d5afecafe0001` |
| `idle-step` | 8 | 8 | 0.020 | 0.021 | 0.024 | 0.024 | 44682.25 steps/s | 0.00 | 0.49x | `0x1` | `0x600d5afecafe0001` |
| `python-boot` | 1 | 5 | 114.895 | 115.017 | 124.482 | 124.482 | 8.35 boots/s | 0.00 | 1.00x | `0x1` | `0x000000000000006e` |
| `python-boot` | 2 | 5 | 139.824 | 146.162 | 149.274 | 149.274 | 6.80 boots/s | 0.00 | 0.81x | `0x3` | `0x000000000000006e` |
| `python-boot` | 4 | 5 | 140.613 | 150.455 | 155.970 | 155.970 | 6.60 boots/s | 0.00 | 0.79x | `0xf` | `0x000000000000006e` |
| `python-boot` | 8 | 5 | 144.707 | 148.708 | 157.400 | 157.400 | 6.54 boots/s | 0.00 | 0.78x | `0xff` | `0x000000000000006e` |

### Host Process CPU & Host Driving Steps

| Suite | vCPUs | User+Sys CPU (ms) | CPU % Wall | Host Steps | Host CBs | Max RSS (KiB) |
|---|---:|---:|---:|---:|---:|---:|
| `compute` | 1 | 730.46 | 99.9% | 8 | 0 | 23952 |
| `compute` | 2 | 761.20 | 191.9% | 8 | 0 | 25984 |
| `compute` | 4 | 769.16 | 386.4% | 8 | 0 | 26544 |
| `compute` | 8 | 815.30 | 645.3% | 8 | 0 | 27632 |
| `skew` | 1 | 1591.75 | 99.9% | 8 | 0 | 27648 |
| `skew` | 2 | 1690.98 | 199.3% | 8 | 0 | 27648 |
| `skew` | 4 | 1641.66 | 378.6% | 8 | 0 | 27648 |
| `skew` | 8 | 1703.51 | 724.3% | 8 | 0 | 30128 |
| `pipeline` | 1 | 90.62 | 99.9% | 8 | 0 | 30144 |
| `pipeline` | 2 | 277.48 | 192.8% | 8 | 0 | 30144 |
| `pipeline` | 4 | 1634.27 | 386.9% | 8 | 0 | 30144 |
| `pipeline` | 8 | 7645.13 | 646.7% | 8 | 0 | 30848 |
| `hostio` | 1 | 34.92 | 99.9% | 16 | 16 | 30864 |
| `hostio` | 2 | 50.74 | 188.4% | 16 | 16 | 30864 |
| `hostio` | 4 | 68.93 | 339.1% | 16 | 16 | 30864 |
| `hostio` | 8 | 271.70 | 639.9% | 16 | 16 | 30864 |
| `net` | 1 | 81.47 | 90.6% | 3072 | 0 | 30864 |
| `net` | 2 | 83.41 | 169.5% | 162 | 0 | 30864 |
| `net` | 4 | 138.32 | 240.6% | 29 | 0 | 30864 |
| `net` | 8 | 190.42 | 524.5% | 16 | 0 | 30864 |
| `idle-step` | 1 | 0.09 | 105.5% | 8 | 0 | 30864 |
| `idle-step` | 2 | 0.23 | 102.7% | 8 | 0 | 30864 |
| `idle-step` | 4 | 0.18 | 107.4% | 8 | 0 | 30864 |
| `idle-step` | 8 | 0.18 | 102.2% | 8 | 0 | 30864 |
| `python-boot` | 1 | 597.04 | 99.7% | 5 | 0 | 169120 |
| `python-boot` | 2 | 730.01 | 99.2% | 5 | 0 | 169952 |
| `python-boot` | 4 | 755.39 | 99.6% | 5 | 0 | 170352 |
| `python-boot` | 8 | 765.45 | 100.1% | 5 | 0 | 170848 |

### Work-Stealing Balance (`skew`)

| vCPUs | Hottest vCPU Work Share | Ideal Balanced Share | Speedup vs 1v | Ideal Work-Stealing Ceiling |
|---:|---:|---:|---:|---:|
| 1 | 100% | 100.0% | 1.00x | 1.00x |
| 2 | 50% | 50.0% | 1.88x | 2.00x |
| 4 | 26% | 25.0% | 3.68x | 4.00x |
| 8 | 13% | 12.5% | 6.78x | 8.00x |

### Cold-Boot Startup Latency

| Suite | vCPUs | Startup (ms) |
|---|---:|---:|
| `idle-step` | 1 | 3.04 |
| `idle-step` | 2 | 6.67 |
| `idle-step` | 4 | 5.98 |
| `idle-step` | 8 | 6.75 |
| `python-boot` | 1 | 115.02 |
| `python-boot` | 2 | 146.16 |
| `python-boot` | 4 | 150.46 |
| `python-boot` | 8 | 148.71 |

### Hyperlight HVF SMP Per-Port Exit, SGI, & Dormant-AP Telemetry

| Suite | vCPUs | VM Exits | VirtqNotify | Halt | SendIpi | ParkVcpu | Kick EINTR | Scalar OUT | Signal SGIs | Coalesced IPIs | Dormant AP Epochs |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `compute` | 2 | 41 | 0 | 8 | 15 | 10 | 0 | 0 | 8 | 7 | 0 |
| `compute` | 4 | 116 | 0 | 8 | 36 | 34 | 9 | 0 | 29 | 7 | 0 |
| `compute` | 8 | 202 | 0 | 8 | 64 | 63 | 6 | 0 | 61 | 3 | 0 |
| `skew` | 2 | 56 | 0 | 8 | 22 | 13 | 2 | 0 | 11 | 11 | 0 |
| `skew` | 4 | 125 | 0 | 8 | 38 | 37 | 8 | 0 | 34 | 4 | 0 |
| `skew` | 8 | 204 | 0 | 8 | 75 | 60 | 2 | 0 | 59 | 16 | 0 |
| `pipeline` | 2 | 458 | 0 | 8 | 208 | 118 | 29 | 0 | 95 | 113 | 0 |
| `pipeline` | 4 | 1159 | 0 | 8 | 459 | 329 | 44 | 0 | 319 | 140 | 0 |
| `pipeline` | 8 | 9562 | 0 | 8 | 3946 | 2700 | 275 | 0 | 2630 | 1316 | 0 |
| `hostio` | 2 | 1645 | 1445 | 24 | 59 | 59 | 1 | 0 | 57 | 2 | 16 |
| `hostio` | 4 | 2048 | 1371 | 24 | 218 | 214 | 10 | 0 | 211 | 7 | 48 |
| `hostio` | 8 | 2580 | 1224 | 24 | 445 | 443 | 2 | 0 | 442 | 3 | 112 |
| `net` | 2 | 4266 | 2643 | 170 | 687 | 380 | 14 | 0 | 372 | 315 | 8 |
| `net` | 4 | 3892 | 2147 | 35 | 627 | 537 | 34 | 0 | 512 | 115 | 31 |
| `net` | 8 | 3736 | 1930 | 16 | 609 | 588 | 14 | 0 | 579 | 30 | 56 |
| `idle-step` | 2 | 8 | 0 | 8 | 0 | 0 | 0 | 0 | 0 | 0 | 8 |
| `idle-step` | 4 | 8 | 0 | 8 | 0 | 0 | 0 | 0 | 0 | 0 | 24 |
| `idle-step` | 8 | 8 | 0 | 8 | 0 | 0 | 0 | 0 | 0 | 0 | 56 |
| `python-boot` | 2 | 185 | 105 | 10 | 20 | 25 | 0 | 0 | 20 | 0 | 0 |
| `python-boot` | 4 | 208 | 105 | 10 | 21 | 36 | 0 | 0 | 21 | 0 | 0 |
| `python-boot` | 8 | 245 | 105 | 10 | 20 | 55 | 0 | 0 | 20 | 0 | 20 |
