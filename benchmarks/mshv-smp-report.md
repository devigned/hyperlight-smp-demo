# Linux MSHV Multi-vCPU Benchmark Report

Measured end-to-end multi-vCPU performance across `1, 2, 4, 8` vCPUs on Linux
`x86_64` Microsoft Hypervisor (`MSHV`, `/dev/mshv`), paired with
[`benchmarks/kvm-smp-report.md`](kvm-smp-report.md),
[`benchmarks/windows-whp-smp-report.md`](windows-whp-smp-report.md),
[`benchmarks/macos-hvf-smp-report.md`](macos-hvf-smp-report.md), and
[`benchmarks/cross-platform-smp-comparison.md`](cross-platform-smp-comparison.md).

## Testbed and Dependency Tuples

- **Host OS / Kernel:** `linux (mshv)` / `x86_64` (`6.18.58.mshv2-3.azl3`, Microsoft Azure Linux 3.0)
- **Processor:** `INTEL(R) XEON(R) PLATINUM 8573C` (`Azure Standard_D8ds_v5`: `4` physical cores / `8` hardware threads)
- **Compiler:** `rustc 1.100.1` (`--release --features mshv-smp`)
- **CPython Initrd (`linux/amd64`):** `python-conformance.cpio` (`71,410,688` B / `68.1 MiB`, SHA-256 `2e399c8770cc263d2bc2f7740d70eac0938bb715dfbaab50bf5c06b5cebdfa31`)

| Component | Revision / Artifact |
|---|---|
| `devigned/hyperlight-unikraft` | `7bbbcc7cc3c41a84c3587fec58039413c7da7834` |
| `devigned/hyperlight` | `a8a3b59c0d231cd6a9cc27ff3416a4cb7d252a8f` |
| `devigned/unikraft` | `781c765a72e95a86a0ce406cfb610acf6699dfff` |
| `devigned/app-elfloader` | `3882accb0891d2afbe7a700eb5c12d41712f961c` |
| `elfloader_hyperlight-x86_64` | `0787ee72…` (`1,032,024` B) |
| `smp_showcase_guest-x86_64` | `3dfcaad4…` (`51,344` B, static-PIE `#![no_std]`) |

## Architectural Properties on Linux MSHV

1. **Same-Privilege CPL0 Syscalls & `RDTSCP` CPU Identity:** Guest threads issue
   Linux syscalls via `syscall` at CPL0 (`MSR_LSTAR`), read their vCPU index
   (`0..N-1`) via `RDTSCP` (`MSR_TSC_AUX`), and sample `lfence; rdtsc` without
   VM exits. All 28 cells match the exact 64-bit output digests of Linux KVM,
   Windows WHP, and macOS HVF.
2. **In-Hypervisor LAPIC (`MSHV_PT_BIT_LAPIC`), Bounded ELF `pread`, & Shootdown Elision:**
   Partitions enable Hyper-V's in-hypervisor local APIC
   (`mshv_create_partition_v2` with `MSHV_PT_BIT_LAPIC`) and inject cross-vCPU
   wakeups (`PORT_SEND_IPI`) via `InterruptRequest`
   (`HV_X64_INTERRUPT_TYPE_FIXED`). Bounded `pread()` ELF header parsing,
   `MAP_ALIGNED` placement, `2 MiB` / `4 KiB` `mmap_roshare` caching, per-CPU
   32-frame `ukfallocbuddy` magazines, and local-owner `ukplat_smp_sync()`
   elision hold `pipeline` to `12.940 / 47.927 / 99.994 / 150.299 ms` p50 across
   `1, 2, 4, 8` vCPUs (`2`v `1.11x` faster than `2dd16d4c`, `4`v per-port
   `VM Exits` `-12.3%` from `4,120 -> 3,612` and `ParkVcpu` `-22.4%` from
   `1,203 -> 934`).
3. **Persistent `ApPool`, Bounded Pre-`ParkVcpu` Spin, & Dormant-AP Elision:**
   Untimed-parked APs spin briefly (`<=4 µs`) only while sibling vCPUs are
   actively running (`schedcoop_busy_cpus != 0`) and sleep immediately across
   quiescent host turns (`8 / 24 / 56` `Dormant AP Epochs` on `2 / 4 / 8`-vCPU
   `idle-step`), holding `idle-step` to `8` VM exits (`1.0` exit/step) at
   `0.040 ms` (`1`v) and `0.055–0.056 ms` (`2, 4, 8`v).
4. **Compute Scaling, Reader-Shared VFS `hostio`, & Unpinned SMP `hostsock`:**
   Across `4` physical Xeon cores (`8` SMT threads), `compute` scales
   `1.92x / 3.74x / 5.69x` (`2,547.51 Mops/s` at `8`v) and `skew` scales
   `1.90x / 3.69x / 6.43x` (`2,890.16 Mops/s` at `8`v) with `50% / 26% / 13%`
   hottest-vCPU work share. Reader-shared `dentry_hash_lock` (lockless `dref` /
   non-final `drele`) and wake-one `uk_mutex` speed up `hostio` `1.33x` at `4`
   vCPUs (`8.905 -> 6.693 ms` p50, `9,143.35 ops/s`, `142.86 MiB/s`, `1.34x` vs.
   `1`v) and `1.63x` at `8` vCPUs (`15.180 -> 9.314 ms` p50 vs. `2dd16d4c`,
   cutting `SendIpi` `-32.0% / -40.4%` and `VM Exits` `-12.8% / -24.7%` at
   `4 / 8`v). Unpinned synchronous SMP `hostsock` (`16` `Host Steps`) scales
   `net` to `13,960.73 dgrams/s` (`1.78x` at `2`v) and `14,751.95 dgrams/s`
   (`28.81 MiB/s`, `1.89x` at `4`v).
5. **Fast Partition Creation & `SealedMshvSmpInitrd` Cold Boot:** Registering
   `mshv_user_mem_region` over the pre-sealed initrd and scratch arena boots
   minimal native SMP VMs in `9.56 ms` (`1`v) and `10.55–13.56 ms` (`2, 4, 8`v),
   and cold-boots the `68.1 MiB` CPython 3.12 initrd + 4-thread Python workload
   in `232.08 ms` (`1`v) and `273.48–279.66 ms` (`2, 4, 8`v). Stopped-machine
   2-VM `PausedMachine` live move (`--suite move`) is Linux KVM-only.

---

## Measured Suite Results (`7bbbcc7c` + `a8a3b59c` + `781c765a` + `3882accb`)

### Latency, Throughput, and Multi-vCPU Scaling

| Suite | vCPUs | Iters | min (ms) | p50 (ms) | p95 (ms) | p99 (ms) | Throughput | MiB/s | Scale vs 1v | CPUs | Digest |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---|---|
| `compute` | 1 | 8 | 96.023 | 96.419 | 96.692 | 96.692 | 447.63 Mops/s | 10.37 | 1.00x | `0x1` | `0xefde3c691f226b7d` |
| `compute` | 2 | 8 | 49.768 | 49.954 | 50.831 | 50.831 | 861.69 Mops/s | 19.97 | 1.92x | `0x3` | `0xefde3c691f226b7d` |
| `compute` | 4 | 8 | 25.369 | 25.624 | 26.003 | 26.003 | 1676.22 Mops/s | 38.84 | 3.74x | `0xf` | `0xefde3c691f226b7d` |
| `compute` | 8 | 8 | 16.715 | 16.898 | 17.217 | 17.217 | 2547.51 Mops/s | 59.03 | 5.69x | `0xff` | `0xefde3c691f226b7d` |
| `skew` | 1 | 8 | 208.866 | 209.150 | 210.341 | 210.341 | 449.29 Mops/s | 11.34 | 1.00x | `0x1` | `0x6af822981da6d9f6` |
| `skew` | 2 | 8 | 109.871 | 109.990 | 110.492 | 110.492 | 854.23 Mops/s | 21.57 | 1.90x | `0x3` | `0x6af822981da6d9f6` |
| `skew` | 4 | 8 | 56.359 | 56.571 | 57.595 | 57.595 | 1657.81 Mops/s | 41.86 | 3.69x | `0xf` | `0x6af822981da6d9f6` |
| `skew` | 8 | 8 | 32.175 | 32.279 | 33.412 | 33.412 | 2890.16 Mops/s | 72.97 | 6.43x | `0xff` | `0x6af822981da6d9f6` |
| `pipeline` | 1 | 8 | 12.839 | 12.940 | 13.096 | 13.096 | 1235.14 pipelines/s | 38.60 | 1.00x | `0x1` | `0x80805fbe82324911` |
| `pipeline` | 2 | 8 | 47.817 | 47.927 | 49.358 | 49.358 | 331.80 pipelines/s | 10.37 | 0.27x | `0x3` | `0x80805fbe82324911` |
| `pipeline` | 4 | 8 | 97.970 | 99.994 | 101.948 | 101.948 | 159.83 pipelines/s | 4.99 | 0.13x | `0xf` | `0x80805fbe82324911` |
| `pipeline` | 8 | 8 | 148.250 | 150.299 | 153.290 | 153.290 | 106.28 pipelines/s | 3.32 | 0.09x | `0xff` | `0x80805fbe82324911` |
| `hostio` | 1 | 8 | 9.313 | 9.365 | 9.424 | 9.424 | 6826.46 ops/s | 106.66 | 1.00x | `0x1` | `0x53e7bd1dbb0a6f49` |
| `hostio` | 2 | 8 | 8.156 | 9.194 | 9.373 | 9.373 | 7037.28 ops/s | 109.96 | 1.03x | `0x3` | `0x53e7bd1dbb0a6f49` |
| `hostio` | 4 | 8 | 5.902 | 6.693 | 8.410 | 8.410 | 9143.35 ops/s | 142.86 | 1.34x | `0xf` | `0x53e7bd1dbb0a6f49` |
| `hostio` | 8 | 8 | 8.588 | 9.314 | 11.860 | 11.860 | 6469.51 ops/s | 101.09 | 0.95x | `0xff` | `0x53e7bd1dbb0a6f49` |
| `net` | 1 | 8 | 7.951 | 7.960 | 8.281 | 8.281 | 7821.50 dgrams/s | 15.28 | 1.00x | `0x1` | `0x6d323ed640f25384` |
| `net` | 2 | 8 | 4.137 | 4.346 | 5.147 | 5.147 | 13960.73 dgrams/s | 27.27 | 1.78x | `0x3` | `0x6d323ed640f25384` |
| `net` | 4 | 8 | 3.511 | 4.001 | 4.751 | 4.751 | 14751.95 dgrams/s | 28.81 | 1.89x | `0xf` | `0x6d323ed640f25384` |
| `net` | 8 | 8 | 4.638 | 5.391 | 13.785 | 13.785 | 9027.30 dgrams/s | 17.63 | 1.15x | `0xff` | `0x6d323ed640f25384` |
| `idle-step` | 1 | 8 | 0.040 | 0.040 | 0.044 | 0.044 | 23817.75 steps/s | 0.00 | 1.00x | `0x1` | `0x600d5afecafe0001` |
| `idle-step` | 2 | 8 | 0.054 | 0.055 | 0.060 | 0.060 | 17461.23 steps/s | 0.00 | 0.73x | `0x1` | `0x600d5afecafe0001` |
| `idle-step` | 4 | 8 | 0.054 | 0.055 | 0.060 | 0.060 | 17668.27 steps/s | 0.00 | 0.74x | `0x1` | `0x600d5afecafe0001` |
| `idle-step` | 8 | 8 | 0.048 | 0.056 | 0.061 | 0.061 | 17589.07 steps/s | 0.00 | 0.74x | `0x1` | `0x600d5afecafe0001` |
| `python-boot` | 1 | 5 | 230.749 | 232.082 | 235.363 | 235.363 | 4.27 boots/s | 0.00 | 1.00x | `0x1` | `0x000000000000006e` |
| `python-boot` | 2 | 5 | 272.376 | 273.478 | 275.527 | 275.527 | 3.62 boots/s | 0.00 | 0.85x | `0x3` | `0x000000000000006e` |
| `python-boot` | 4 | 5 | 273.819 | 275.340 | 276.366 | 276.366 | 3.60 boots/s | 0.00 | 0.84x | `0xf` | `0x000000000000006e` |
| `python-boot` | 8 | 5 | 277.213 | 279.664 | 284.456 | 284.456 | 3.51 boots/s | 0.00 | 0.82x | `0xff` | `0x000000000000006e` |

### Host Process CPU & Host Driving Steps

| Suite | vCPUs | User+Sys CPU (ms) | CPU % Wall | Host Steps | Host CBs | Max RSS (KiB) |
|---|---:|---:|---:|---:|---:|---:|
| `compute` | 1 | 771.45 | 100.0% | 8 | 0 | 33340 |
| `compute` | 2 | 799.46 | 199.5% | 8 | 0 | 39304 |
| `compute` | 4 | 802.17 | 389.5% | 8 | 0 | 39940 |
| `compute` | 8 | 951.42 | 702.0% | 8 | 0 | 41468 |
| `skew` | 1 | 1675.15 | 100.0% | 8 | 0 | 41468 |
| `skew` | 2 | 1760.40 | 199.8% | 8 | 0 | 41468 |
| `skew` | 4 | 1745.17 | 384.4% | 8 | 0 | 41468 |
| `skew` | 8 | 1991.76 | 764.9% | 8 | 0 | 46624 |
| `pipeline` | 1 | 103.80 | 100.2% | 8 | 0 | 46624 |
| `pipeline` | 2 | 760.39 | 197.1% | 8 | 0 | 46624 |
| `pipeline` | 4 | 3069.59 | 383.3% | 8 | 0 | 46624 |
| `pipeline` | 8 | 8753.33 | 726.8% | 8 | 0 | 46688 |
| `hostio` | 1 | 75.12 | 100.2% | 16 | 16 | 46688 |
| `hostio` | 2 | 129.29 | 177.7% | 16 | 16 | 46688 |
| `hostio` | 4 | 173.39 | 309.7% | 16 | 16 | 46688 |
| `hostio` | 8 | 375.24 | 474.1% | 16 | 16 | 46688 |
| `net` | 1 | 77.88 | 119.0% | 1056 | 0 | 46688 |
| `net` | 2 | 74.17 | 202.2% | 16 | 0 | 46688 |
| `net` | 4 | 115.01 | 331.4% | 16 | 0 | 46688 |
| `net` | 8 | 293.86 | 518.1% | 16 | 0 | 46688 |
| `idle-step` | 1 | 0.42 | 124.2% | 8 | 0 | 46688 |
| `idle-step` | 2 | 0.54 | 119.0% | 8 | 0 | 46688 |
| `idle-step` | 4 | 0.54 | 120.1% | 8 | 0 | 46688 |
| `idle-step` | 8 | 0.56 | 123.1% | 8 | 0 | 46688 |
| `python-boot` | 1 | 1169.54 | 99.9% | 5 | 0 | 471336 |
| `python-boot` | 2 | 1390.22 | 100.7% | 5 | 0 | 483552 |
| `python-boot` | 4 | 1404.36 | 101.0% | 5 | 0 | 484108 |
| `python-boot` | 8 | 1450.49 | 101.9% | 5 | 0 | 486264 |

### Work-Stealing Balance (`skew`)

| vCPUs | Hottest vCPU Work Share | Ideal Balanced Share | Speedup vs 1v | Ideal Work-Stealing Ceiling |
|---:|---:|---:|---:|---:|
| 1 | 100% | 100.0% | 1.00x | 1.00x |
| 2 | 50% | 50.0% | 1.90x | 2.00x |
| 4 | 26% | 25.0% | 3.69x | 4.00x |
| 8 | 13% | 12.5% | 6.43x | 8.00x |

### Cold-Boot Startup Latency

| Suite | vCPUs | Startup (ms) |
|---|---:|---:|
| `idle-step` | 1 | 9.56 |
| `idle-step` | 2 | 10.55 |
| `idle-step` | 4 | 11.49 |
| `idle-step` | 8 | 13.56 |
| `python-boot` | 1 | 232.08 |
| `python-boot` | 2 | 273.48 |
| `python-boot` | 4 | 275.34 |
| `python-boot` | 8 | 279.66 |

### Hyperlight MSHV SMP Per-Port Exit, Interrupt, & Dormant-AP Telemetry

| Suite | vCPUs | VM Exits | VirtqNotify | Halt | SendIpi | ParkVcpu | Kick EINTR | Scalar OUT | Signal MSIs | Coalesced IPIs | Dormant AP Epochs |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `compute` | 2 | 56 | 0 | 8 | 32 | 16 | 0 | 0 | 32 | 0 | 0 |
| `compute` | 4 | 122 | 0 | 8 | 66 | 48 | 0 | 0 | 89 | 2 | 0 |
| `compute` | 8 | 259 | 0 | 8 | 138 | 113 | 0 | 0 | 382 | 0 | 0 |
| `skew` | 2 | 107 | 0 | 8 | 82 | 17 | 7 | 0 | 82 | 0 | 0 |
| `skew` | 4 | 226 | 0 | 8 | 168 | 50 | 6 | 0 | 407 | 0 | 0 |
| `skew` | 8 | 450 | 0 | 8 | 327 | 115 | 0 | 0 | 1700 | 0 | 0 |
| `pipeline` | 2 | 2071 | 0 | 8 | 1861 | 202 | 2 | 0 | 1861 | 0 | 0 |
| `pipeline` | 4 | 3612 | 0 | 8 | 2670 | 934 | 4 | 0 | 4818 | 7 | 0 |
| `pipeline` | 8 | 8665 | 0 | 8 | 5208 | 3449 | 0 | 0 | 9046 | 93 | 0 |
| `hostio` | 2 | 1883 | 1296 | 24 | 282 | 281 | 8 | 0 | 282 | 0 | 0 |
| `hostio` | 4 | 2154 | 1418 | 24 | 361 | 351 | 7 | 0 | 380 | 3 | 33 |
| `hostio` | 8 | 2712 | 1310 | 24 | 670 | 708 | 1 | 0 | 784 | 3 | 101 |
| `net` | 2 | 1164 | 1098 | 16 | 34 | 16 | 9 | 0 | 34 | 0 | 2 |
| `net` | 4 | 1413 | 1240 | 16 | 87 | 70 | 14 | 0 | 123 | 3 | 16 |
| `net` | 8 | 1889 | 1359 | 17 | 272 | 241 | 0 | 0 | 391 | 19 | 51 |
| `idle-step` | 2 | 8 | 0 | 8 | 0 | 0 | 0 | 0 | 0 | 0 | 8 |
| `idle-step` | 4 | 8 | 0 | 8 | 0 | 0 | 0 | 0 | 0 | 0 | 24 |
| `idle-step` | 8 | 8 | 0 | 8 | 0 | 0 | 0 | 0 | 0 | 0 | 56 |
| `python-boot` | 2 | 205 | 105 | 10 | 60 | 25 | 0 | 0 | 60 | 0 | 0 |
| `python-boot` | 4 | 231 | 105 | 10 | 63 | 38 | 0 | 0 | 63 | 0 | 0 |
| `python-boot` | 8 | 292 | 105 | 10 | 73 | 69 | 0 | 0 | 73 | 0 | 20 |
