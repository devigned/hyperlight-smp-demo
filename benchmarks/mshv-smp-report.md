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
| `devigned/hyperlight-unikraft` | `2dd16d4cb5e9a3ec7de79e5ba0181bd6a0a5ae6f` |
| `devigned/hyperlight` | `9641ab777b45a64fb4732898e5fbeff7325799ba` |
| `devigned/unikraft` | `b907244aed2b6846d6cffefd0900965849505dd5` |
| `elfloader_hyperlight-x86_64` | `0d12f4be…` (`1,019,672` B) |
| `smp_showcase_guest-x86_64` | `3dfcaad4…` (`51,344` B, static-PIE `#![no_std]`) |

## Architectural Properties on Linux MSHV

1. **Same-Privilege CPL0 Syscalls & `RDTSCP` CPU Identity:** Guest threads issue
   Linux syscalls via `syscall` at CPL0 (`MSR_LSTAR`), read their vCPU index
   (`0..N-1`) via `RDTSCP` (`MSR_TSC_AUX`), and sample `lfence; rdtsc` without
   VM exits. All 28 cells match the exact 64-bit output digests of Linux KVM,
   Windows WHP, and macOS HVF.
2. **In-Hypervisor LAPIC (`MSHV_PT_BIT_LAPIC`), Shared `ramfs` Frames, & Shootdown Elision:**
   Partitions enable Hyper-V's in-hypervisor local APIC
   (`mshv_create_partition_v2` with `MSHV_PT_BIT_LAPIC`) and inject cross-vCPU
   wakeups (`PORT_SEND_IPI`) via `InterruptRequest`
   (`HV_X64_INTERRUPT_TYPE_FIXED`). Shared read-only `ramfs` frame caching
   (`mmap_roshare`), local-owner `ukplat_smp_sync()` elision, and batched PFN
   shootdowns (`UK_PAGING_PT_DEFER_MAX = 512`) cut `2, 4, 8`-vCPU `pipeline`
   `SendIpi` exits `-36.2% / -26.4% / -27.7%` (from `2,879 / 3,952 / 6,993` in
   `80d3a587` to `1,836 / 2,909 / 5,055`) and total per-port `VM Exits` to
   `2,052 / 4,120 / 8,363` (`-36.4% / -15.1% / -24.8%`).
3. **Persistent `ApPool`, Bounded Pre-`ParkVcpu` Spin, & Dormant-AP Elision:**
   Untimed-parked APs spin briefly (`<=4 µs`) only while sibling vCPUs are
   actively running (`schedcoop_busy_cpus != 0`) and sleep immediately across
   quiescent host turns (`8 / 24 / 56` `Dormant AP Epochs` on `2 / 4 / 8`-vCPU
   `idle-step`), holding `idle-step` to `8` VM exits (`1.0` exit/step) at
   `0.041 ms` (`1`v) and `0.057–0.058 ms` (`2, 4, 8`v).
4. **Compute Scaling, Work Stealing, & Unpinned SMP Host I/O:** Across `4`
   physical Xeon cores (`8` SMT threads), `compute` scales `1.93x / 3.78x /
   5.69x` (`2,473.07 Mops/s` at `8`v) and `skew` scales `1.89x / 3.70x / 6.47x`
   (`2,826.60 Mops/s` at `8`v) with `50% / 26% / 13%` hottest-vCPU work share.
   Inline `hostfs` servicing (`16` `Host Steps`) reaches `8.905 ms` p50 at `4`
   vCPUs (`6,953.55 ops/s`, `108.65 MiB/s`, `1.04x` vs. `1` vCPU), while
   unpinned synchronous SMP `hostsock` sends + persistent datagram `POLLOUT` +
   fast-path `net_recvfrom` cut `2, 4, 8`-vCPU `net` `Host Steps` to `16`
   (`Halt` `16`) and speed up `net` `5.27x` at `2` vCPUs (`13,914.11 dgrams/s`,
   `1.87x` vs. `1` vCPU), `3.38x` at `4` vCPUs (`15,358.60 dgrams/s`,
   `30.00 MiB/s`, `2.07x` vs. `1` vCPU), and `1.89x` at `8` vCPUs
   (`10,439.27 dgrams/s`, `1.41x` vs. `1` vCPU) relative to `80d3a587`.
5. **Fast Partition Creation & `SealedMshvSmpInitrd` Cold Boot:** Registering
   `mshv_user_mem_region` over the pre-sealed initrd and scratch arena boots
   minimal native SMP VMs in `9.64 ms` (`1`v) and `11.23–14.80 ms` (`2, 4, 8`v),
   and cold-boots the `68.1 MiB` CPython 3.12 initrd + 4-thread Python workload
   in `237.88 ms` (`1`v) and `273.87–282.29 ms` (`2, 4, 8`v). Stopped-machine
   2-VM `PausedMachine` live move (`--suite move`) is Linux KVM-only.

---

## Measured Suite Results (`2dd16d4c` + `9641ab77` + `b907244a`)

### Latency, Throughput, and Multi-vCPU Scaling

| Suite | vCPUs | Iters | min (ms) | p50 (ms) | p95 (ms) | p99 (ms) | Throughput | MiB/s | Scale vs 1v | CPUs | Digest |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---|---|
| `compute` | 1 | 8 | 98.916 | 99.381 | 99.819 | 99.819 | 434.32 Mops/s | 10.06 | 1.00x | `0x1` | `0xefde3c691f226b7d` |
| `compute` | 2 | 8 | 51.137 | 51.434 | 52.069 | 52.069 | 837.08 Mops/s | 19.40 | 1.93x | `0x3` | `0xefde3c691f226b7d` |
| `compute` | 4 | 8 | 25.929 | 26.254 | 26.638 | 26.638 | 1641.94 Mops/s | 38.05 | 3.78x | `0xf` | `0xefde3c691f226b7d` |
| `compute` | 8 | 8 | 17.173 | 17.346 | 18.075 | 18.075 | 2473.07 Mops/s | 57.31 | 5.69x | `0xff` | `0xefde3c691f226b7d` |
| `skew` | 1 | 8 | 214.663 | 215.179 | 216.712 | 216.712 | 436.82 Mops/s | 11.03 | 1.00x | `0x1` | `0x6af822981da6d9f6` |
| `skew` | 2 | 8 | 113.421 | 113.740 | 114.349 | 114.349 | 826.54 Mops/s | 20.87 | 1.89x | `0x3` | `0x6af822981da6d9f6` |
| `skew` | 4 | 8 | 58.026 | 58.202 | 58.496 | 58.496 | 1616.31 Mops/s | 40.81 | 3.70x | `0xf` | `0x6af822981da6d9f6` |
| `skew` | 8 | 8 | 33.139 | 33.242 | 33.429 | 33.429 | 2826.60 Mops/s | 71.36 | 6.47x | `0xff` | `0x6af822981da6d9f6` |
| `pipeline` | 1 | 8 | 13.485 | 13.606 | 13.670 | 13.670 | 1176.49 pipelines/s | 36.77 | 1.00x | `0x1` | `0x80805fbe82324911` |
| `pipeline` | 2 | 8 | 51.902 | 53.117 | 54.556 | 54.556 | 300.79 pipelines/s | 9.40 | 0.26x | `0x3` | `0x80805fbe82324911` |
| `pipeline` | 4 | 8 | 97.917 | 100.578 | 102.912 | 102.912 | 159.09 pipelines/s | 4.97 | 0.14x | `0xf` | `0x80805fbe82324911` |
| `pipeline` | 8 | 8 | 149.110 | 153.127 | 157.525 | 157.525 | 104.27 pipelines/s | 3.26 | 0.09x | `0xff` | `0x80805fbe82324911` |
| `hostio` | 1 | 8 | 9.450 | 9.543 | 9.669 | 9.669 | 6689.16 ops/s | 104.52 | 1.00x | `0x1` | `0x53e7bd1dbb0a6f49` |
| `hostio` | 2 | 8 | 8.101 | 9.444 | 9.769 | 9.769 | 6862.06 ops/s | 107.22 | 1.03x | `0x3` | `0x53e7bd1dbb0a6f49` |
| `hostio` | 4 | 8 | 8.044 | 8.905 | 11.134 | 11.134 | 6953.55 ops/s | 108.65 | 1.04x | `0xf` | `0x53e7bd1dbb0a6f49` |
| `hostio` | 8 | 8 | 12.274 | 15.180 | 18.379 | 18.379 | 4143.84 ops/s | 64.75 | 0.62x | `0xff` | `0x53e7bd1dbb0a6f49` |
| `net` | 1 | 8 | 8.300 | 8.376 | 8.772 | 8.772 | 7423.38 dgrams/s | 14.50 | 1.00x | `0x1` | `0x6d323ed640f25384` |
| `net` | 2 | 8 | 4.124 | 4.366 | 5.099 | 5.099 | 13914.11 dgrams/s | 27.18 | 1.87x | `0x3` | `0x6d323ed640f25384` |
| `net` | 4 | 8 | 3.462 | 3.905 | 4.694 | 4.694 | 15358.60 dgrams/s | 30.00 | 2.07x | `0xf` | `0x6d323ed640f25384` |
| `net` | 8 | 8 | 5.345 | 6.048 | 6.232 | 6.232 | 10439.27 dgrams/s | 20.39 | 1.41x | `0xff` | `0x6d323ed640f25384` |
| `idle-step` | 1 | 8 | 0.041 | 0.041 | 0.047 | 0.047 | 22899.15 steps/s | 0.00 | 1.00x | `0x1` | `0x600d5afecafe0001` |
| `idle-step` | 2 | 8 | 0.057 | 0.057 | 0.063 | 0.063 | 16855.84 steps/s | 0.00 | 0.74x | `0x1` | `0x600d5afecafe0001` |
| `idle-step` | 4 | 8 | 0.058 | 0.058 | 0.064 | 0.064 | 16574.95 steps/s | 0.00 | 0.72x | `0x1` | `0x600d5afecafe0001` |
| `idle-step` | 8 | 8 | 0.057 | 0.058 | 0.065 | 0.065 | 16542.32 steps/s | 0.00 | 0.72x | `0x1` | `0x600d5afecafe0001` |
| `python-boot` | 1 | 5 | 236.830 | 237.880 | 242.124 | 242.124 | 4.16 boots/s | 0.00 | 1.00x | `0x1` | `0x000000000000006e` |
| `python-boot` | 2 | 5 | 272.666 | 273.870 | 286.677 | 286.677 | 3.59 boots/s | 0.00 | 0.86x | `0x3` | `0x000000000000006e` |
| `python-boot` | 4 | 5 | 275.848 | 276.416 | 278.542 | 278.542 | 3.58 boots/s | 0.00 | 0.86x | `0xf` | `0x000000000000006e` |
| `python-boot` | 8 | 5 | 279.427 | 282.290 | 284.420 | 284.420 | 3.49 boots/s | 0.00 | 0.84x | `0xff` | `0x000000000000006e` |

### Host Process CPU & Host Driving Steps

| Suite | vCPUs | User+Sys CPU (ms) | CPU % Wall | Host Steps | Host CBs | Max RSS (KiB) |
|---|---:|---:|---:|---:|---:|---:|
| `compute` | 1 | 794.96 | 100.0% | 8 | 0 | 33312 |
| `compute` | 2 | 823.11 | 199.6% | 8 | 0 | 39280 |
| `compute` | 4 | 820.07 | 390.0% | 8 | 0 | 39908 |
| `compute` | 8 | 979.49 | 701.6% | 8 | 0 | 41436 |
| `skew` | 1 | 1722.78 | 100.0% | 8 | 0 | 41436 |
| `skew` | 2 | 1819.05 | 199.8% | 8 | 0 | 41436 |
| `skew` | 4 | 1798.05 | 386.2% | 8 | 0 | 41436 |
| `skew` | 8 | 2052.46 | 770.9% | 8 | 0 | 42504 |
| `pipeline` | 1 | 108.96 | 100.2% | 8 | 0 | 42504 |
| `pipeline` | 2 | 841.17 | 197.7% | 8 | 0 | 42504 |
| `pipeline` | 4 | 3084.38 | 383.3% | 8 | 0 | 44640 |
| `pipeline` | 8 | 8975.22 | 731.1% | 8 | 0 | 46692 |
| `hostio` | 1 | 76.58 | 100.1% | 16 | 16 | 46692 |
| `hostio` | 2 | 131.72 | 176.5% | 16 | 16 | 46692 |
| `hostio` | 4 | 225.21 | 305.9% | 16 | 16 | 46692 |
| `hostio` | 8 | 580.22 | 469.6% | 16 | 16 | 46692 |
| `net` | 1 | 82.87 | 120.1% | 1060 | 0 | 46692 |
| `net` | 2 | 74.87 | 203.5% | 16 | 0 | 46692 |
| `net` | 4 | 112.83 | 338.4% | 16 | 0 | 46692 |
| `net` | 8 | 261.41 | 533.0% | 16 | 0 | 46692 |
| `idle-step` | 1 | 0.44 | 126.2% | 8 | 0 | 46692 |
| `idle-step` | 2 | 0.57 | 121.2% | 8 | 0 | 46692 |
| `idle-step` | 4 | 0.59 | 122.9% | 8 | 0 | 46692 |
| `idle-step` | 8 | 0.61 | 125.3% | 8 | 0 | 46692 |
| `python-boot` | 1 | 1201.97 | 99.9% | 5 | 0 | 471224 |
| `python-boot` | 2 | 1402.33 | 100.6% | 5 | 0 | 483984 |
| `python-boot` | 4 | 1412.87 | 101.1% | 5 | 0 | 484004 |
| `python-boot` | 8 | 1458.60 | 101.8% | 5 | 0 | 486120 |

### Work-Stealing Balance (`skew`)

| vCPUs | Hottest vCPU Work Share | Ideal Balanced Share | Speedup vs 1v | Ideal Work-Stealing Ceiling |
|---:|---:|---:|---:|---:|
| 1 | 100% | 100.0% | 1.00x | 1.00x |
| 2 | 50% | 50.0% | 1.89x | 2.00x |
| 4 | 26% | 25.0% | 3.70x | 4.00x |
| 8 | 13% | 12.5% | 6.47x | 8.00x |

### Cold-Boot Startup Latency

| Suite | vCPUs | Startup (ms) |
|---|---:|---:|
| `idle-step` | 1 | 9.64 |
| `idle-step` | 2 | 11.23 |
| `idle-step` | 4 | 12.42 |
| `idle-step` | 8 | 14.80 |
| `python-boot` | 1 | 237.88 |
| `python-boot` | 2 | 273.87 |
| `python-boot` | 4 | 276.42 |
| `python-boot` | 8 | 282.29 |

### Hyperlight MSHV SMP Per-Port Exit, Interrupt, & Dormant-AP Telemetry

| Suite | vCPUs | VM Exits | VirtqNotify | Halt | SendIpi | ParkVcpu | Kick EINTR | Scalar OUT | Signal MSIs | Coalesced IPIs | Dormant AP Epochs |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `compute` | 2 | 56 | 0 | 8 | 32 | 16 | 0 | 0 | 32 | 0 | 0 |
| `compute` | 4 | 120 | 0 | 8 | 64 | 48 | 0 | 0 | 89 | 0 | 0 |
| `compute` | 8 | 252 | 0 | 8 | 128 | 116 | 0 | 0 | 335 | 0 | 0 |
| `skew` | 2 | 120 | 0 | 8 | 88 | 24 | 0 | 0 | 88 | 0 | 0 |
| `skew` | 4 | 222 | 0 | 8 | 163 | 51 | 0 | 0 | 385 | 0 | 0 |
| `skew` | 8 | 452 | 0 | 8 | 325 | 119 | 0 | 0 | 1661 | 0 | 0 |
| `pipeline` | 2 | 2052 | 0 | 8 | 1836 | 208 | 1 | 0 | 1836 | 0 | 0 |
| `pipeline` | 4 | 4120 | 0 | 8 | 2909 | 1203 | 4 | 0 | 4962 | 16 | 0 |
| `pipeline` | 8 | 8363 | 0 | 8 | 5055 | 3300 | 0 | 0 | 8878 | 93 | 0 |
| `hostio` | 2 | 1889 | 1301 | 24 | 284 | 280 | 8 | 0 | 284 | 0 | 0 |
| `hostio` | 4 | 2469 | 1388 | 24 | 531 | 526 | 7 | 0 | 554 | 0 | 33 |
| `hostio` | 8 | 3603 | 1295 | 24 | 1125 | 1159 | 0 | 0 | 1216 | 3 | 102 |
| `net` | 2 | 1157 | 1087 | 16 | 35 | 19 | 3 | 0 | 35 | 0 | 5 |
| `net` | 4 | 1392 | 1224 | 16 | 85 | 67 | 1 | 0 | 122 | 1 | 17 |
| `net` | 8 | 1949 | 1395 | 16 | 279 | 259 | 0 | 0 | 387 | 25 | 51 |
| `idle-step` | 2 | 8 | 0 | 8 | 0 | 0 | 0 | 0 | 0 | 0 | 8 |
| `idle-step` | 4 | 8 | 0 | 8 | 0 | 0 | 0 | 0 | 0 | 0 | 24 |
| `idle-step` | 8 | 8 | 0 | 8 | 0 | 0 | 0 | 0 | 0 | 0 | 56 |
| `python-boot` | 2 | 205 | 105 | 10 | 60 | 25 | 0 | 0 | 60 | 0 | 0 |
| `python-boot` | 4 | 229 | 105 | 10 | 62 | 37 | 0 | 0 | 62 | 0 | 0 |
| `python-boot` | 8 | 276 | 105 | 10 | 65 | 61 | 0 | 0 | 65 | 0 | 20 |
