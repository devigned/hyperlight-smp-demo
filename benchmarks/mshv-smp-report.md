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
| `devigned/hyperlight-unikraft` | `80d3a587a087f125b1a67605a4a88eb1144f5090` |
| `devigned/hyperlight` | `d92f78fb72601845dc3aa4c9e1397c9db28186cb` |
| `devigned/unikraft` | `e027c84cf05fac3273fbdd031d86c86a8c2ade3c` |
| `elfloader_hyperlight-x86_64` | `487e47d4…` (`1,007,320` B) |
| `smp_showcase_guest-x86_64` | `3dfcaad4…` (`51,344` B, static-PIE `#![no_std]`) |

## Architectural Properties on Linux MSHV

1. **Same-Privilege CPL0 Syscalls & `RDTSCP` CPU Identity:** Guest threads issue
   Linux syscalls via `syscall` at CPL0 (`MSR_LSTAR`), read their vCPU index
   (`0..N-1`) via `RDTSCP` (`MSR_TSC_AUX`), and sample `lfence; rdtsc` without
   VM exits. All 28 cells match the exact 64-bit output digests of Linux KVM,
   Windows WHP, and macOS HVF.
2. **In-Hypervisor LAPIC (`MSHV_PT_BIT_LAPIC`) & Fixed-Vector IPIs:** Partitions
   enable Hyper-V's in-hypervisor local APIC (`mshv_create_partition_v2` with
   `MSHV_PT_BIT_LAPIC`) and inject cross-vCPU wakeups (`PORT_SEND_IPI`) via
   `InterruptRequest` (`HV_X64_INTERRUPT_TYPE_FIXED`). Batched detached VMA
   page-table shootdowns (`UK_PAGING_PT_DEFER_MAX = 512`) hold `pipeline`
   `SendIpi` exits to `2,879 / 3,952 / 6,993` across `2 / 4 / 8` vCPUs (`51.448
   / 81.894 / 146.617 ms` p50).
3. **Persistent `ApPool`, Dormant-AP Epoch Elision, & `SIGRTMIN` Kicks:**
   Untimed-parked APs remain asleep across quiescent host turns (`8 / 24 / 56`
   `Dormant AP Epochs` on `2 / 4 / 8`-vCPU `idle-step`), holding `idle-step` to
   `8` VM exits (`1.0` exit/step) at `0.041 ms` (`1`v) and `0.055–0.057 ms`
   (`2, 4, 8`v).
4. **Compute Scaling, Work Stealing, & Inline Host I/O:** Across `4` physical
   Xeon cores (`8` SMT threads), `compute` scales `1.94x / 3.80x / 5.48x`
   (`2,448.30 Mops/s` at `8`v) and `skew` scales `1.90x / 3.69x / 6.44x`
   (`2,905.72 Mops/s` at `8`v) with `50% / 26% / 13%` hottest-vCPU work share.
   Inline `hostfs` servicing (`16` `Host Steps`) reaches `7.852 ms` p50 at `4`
   vCPUs (`7,759.30 ops/s`, `121.24 MiB/s`, `1.14x` vs `1` vCPU) and `net`
   reaches `5,355.58 dgrams/s` (`1.05x`) at `8` vCPUs.
5. **Fast Partition Creation & `SealedMshvSmpInitrd` Cold Boot:** Registering
   `mshv_user_mem_region` over the pre-sealed initrd and scratch arena boots
   minimal native SMP VMs in `9.29 ms` (`1`v) and `10.38–13.27 ms` (`2, 4, 8`v),
   and cold-boots the `68.1 MiB` CPython 3.12 initrd + 4-thread Python workload
   in `231.95 ms` (`1`v) and `257.26–267.14 ms` (`2, 4, 8`v). Stopped-machine
   2-VM `PausedMachine` live move (`--suite move`) is Linux KVM-only.

---

## Measured Suite Results (`80d3a587` + `d92f78fb` + `e027c84c`)

### Latency, Throughput, and Multi-vCPU Scaling

| Suite | vCPUs | Iters | min (ms) | p50 (ms) | p95 (ms) | p99 (ms) | Throughput | MiB/s | Scale vs 1v | CPUs | Digest |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---|---|
| `compute` | 1 | 8 | 96.088 | 96.257 | 97.392 | 97.392 | 447.13 Mops/s | 10.36 | 1.00x | `0x1` | `0xefde3c691f226b7d` |
| `compute` | 2 | 8 | 49.544 | 49.668 | 49.900 | 49.900 | 868.39 Mops/s | 20.12 | 1.94x | `0x3` | `0xefde3c691f226b7d` |
| `compute` | 4 | 8 | 25.294 | 25.361 | 25.586 | 25.586 | 1698.02 Mops/s | 39.35 | 3.80x | `0xf` | `0xefde3c691f226b7d` |
| `compute` | 8 | 8 | 16.932 | 17.019 | 21.686 | 21.686 | 2448.30 Mops/s | 56.73 | 5.48x | `0xff` | `0xefde3c691f226b7d` |
| `skew` | 1 | 8 | 208.057 | 208.301 | 209.323 | 209.323 | 451.23 Mops/s | 11.39 | 1.00x | `0x1` | `0x6af822981da6d9f6` |
| `skew` | 2 | 8 | 109.453 | 109.646 | 109.974 | 109.974 | 857.81 Mops/s | 21.66 | 1.90x | `0x3` | `0x6af822981da6d9f6` |
| `skew` | 4 | 8 | 56.290 | 56.480 | 56.703 | 56.703 | 1665.05 Mops/s | 42.04 | 3.69x | `0xf` | `0x6af822981da6d9f6` |
| `skew` | 8 | 8 | 32.259 | 32.341 | 32.515 | 32.515 | 2905.72 Mops/s | 73.36 | 6.44x | `0xff` | `0x6af822981da6d9f6` |
| `pipeline` | 1 | 8 | 13.907 | 14.030 | 14.163 | 14.163 | 1139.76 pipelines/s | 35.62 | 1.00x | `0x1` | `0x80805fbe82324911` |
| `pipeline` | 2 | 8 | 49.640 | 51.448 | 53.124 | 53.124 | 310.23 pipelines/s | 9.69 | 0.27x | `0x3` | `0x80805fbe82324911` |
| `pipeline` | 4 | 8 | 79.532 | 81.894 | 84.123 | 84.123 | 194.95 pipelines/s | 6.09 | 0.17x | `0xf` | `0x80805fbe82324911` |
| `pipeline` | 8 | 8 | 139.281 | 146.617 | 153.844 | 153.844 | 109.16 pipelines/s | 3.41 | 0.10x | `0xff` | `0x80805fbe82324911` |
| `hostio` | 1 | 8 | 9.362 | 9.386 | 9.480 | 9.480 | 6802.11 ops/s | 106.28 | 1.00x | `0x1` | `0x53e7bd1dbb0a6f49` |
| `hostio` | 2 | 8 | 8.883 | 9.114 | 9.189 | 9.189 | 7050.53 ops/s | 110.16 | 1.04x | `0x3` | `0x53e7bd1dbb0a6f49` |
| `hostio` | 4 | 8 | 7.288 | 7.852 | 9.710 | 9.710 | 7759.30 ops/s | 121.24 | 1.14x | `0xf` | `0x53e7bd1dbb0a6f49` |
| `hostio` | 8 | 8 | 9.473 | 10.638 | 16.170 | 16.170 | 5388.22 ops/s | 84.19 | 0.79x | `0xff` | `0x53e7bd1dbb0a6f49` |
| `net` | 1 | 8 | 12.447 | 12.473 | 12.600 | 12.600 | 5110.22 dgrams/s | 9.98 | 1.00x | `0x1` | `0x6d323ed640f25384` |
| `net` | 2 | 8 | 15.930 | 23.025 | 28.050 | 28.050 | 2748.55 dgrams/s | 5.37 | 0.54x | `0x3` | `0x6d323ed640f25384` |
| `net` | 4 | 8 | 12.973 | 13.184 | 13.849 | 13.849 | 4552.44 dgrams/s | 8.89 | 0.89x | `0xe` | `0x6d323ed640f25384` |
| `net` | 8 | 8 | 10.887 | 11.425 | 11.990 | 11.990 | 5355.58 dgrams/s | 10.46 | 1.05x | `0xfe` | `0x6d323ed640f25384` |
| `idle-step` | 1 | 8 | 0.041 | 0.041 | 0.045 | 0.045 | 23279.97 steps/s | 0.00 | 1.00x | `0x1` | `0x600d5afecafe0001` |
| `idle-step` | 2 | 8 | 0.055 | 0.055 | 0.060 | 0.060 | 17559.57 steps/s | 0.00 | 0.75x | `0x1` | `0x600d5afecafe0001` |
| `idle-step` | 4 | 8 | 0.055 | 0.056 | 0.060 | 0.060 | 17375.85 steps/s | 0.00 | 0.75x | `0x1` | `0x600d5afecafe0001` |
| `idle-step` | 8 | 8 | 0.057 | 0.057 | 0.062 | 0.062 | 16860.60 steps/s | 0.00 | 0.72x | `0x1` | `0x600d5afecafe0001` |
| `python-boot` | 1 | 5 | 229.365 | 231.954 | 236.485 | 236.485 | 4.26 boots/s | 0.00 | 1.00x | `0x1` | `0x000000000000006e` |
| `python-boot` | 2 | 5 | 256.612 | 257.259 | 257.850 | 257.850 | 3.85 boots/s | 0.00 | 0.90x | `0x3` | `0x000000000000006e` |
| `python-boot` | 4 | 5 | 258.122 | 258.435 | 259.813 | 259.813 | 3.82 boots/s | 0.00 | 0.90x | `0xf` | `0x000000000000006e` |
| `python-boot` | 8 | 5 | 263.400 | 267.143 | 267.925 | 267.925 | 3.70 boots/s | 0.00 | 0.87x | `0xff` | `0x000000000000006e` |

### Host Process CPU & Host Driving Steps

| Suite | vCPUs | User+Sys CPU (ms) | CPU % Wall | Host Steps | Host CBs | Max RSS (KiB) |
|---|---:|---:|---:|---:|---:|---:|
| `compute` | 1 | 772.31 | 100.0% | 8 | 0 | 54992 |
| `compute` | 2 | 793.47 | 199.6% | 8 | 0 | 54992 |
| `compute` | 4 | 794.06 | 390.5% | 8 | 0 | 54992 |
| `compute` | 8 | 974.31 | 690.9% | 8 | 0 | 54992 |
| `skew` | 1 | 1667.78 | 100.0% | 8 | 0 | 54992 |
| `skew` | 2 | 1752.87 | 199.8% | 8 | 0 | 54992 |
| `skew` | 4 | 1742.95 | 385.6% | 8 | 0 | 54992 |
| `skew` | 8 | 1987.61 | 767.5% | 8 | 0 | 54992 |
| `pipeline` | 1 | 112.32 | 100.0% | 8 | 0 | 54992 |
| `pipeline` | 2 | 806.43 | 195.5% | 8 | 0 | 54992 |
| `pipeline` | 4 | 2513.72 | 382.9% | 8 | 0 | 54992 |
| `pipeline` | 8 | 8351.36 | 712.2% | 8 | 0 | 54992 |
| `hostio` | 1 | 75.39 | 100.2% | 16 | 16 | 54992 |
| `hostio` | 2 | 127.39 | 175.4% | 16 | 16 | 54992 |
| `hostio` | 4 | 203.39 | 308.2% | 16 | 16 | 54992 |
| `hostio` | 8 | 455.63 | 479.5% | 16 | 16 | 54992 |
| `net` | 1 | 103.84 | 103.6% | 1552 | 0 | 54992 |
| `net` | 2 | 259.54 | 139.3% | 787 | 0 | 54992 |
| `net` | 4 | 222.54 | 197.9% | 281 | 0 | 54992 |
| `net` | 8 | 258.77 | 270.7% | 169 | 0 | 54992 |
| `idle-step` | 1 | 0.42 | 122.8% | 8 | 0 | 54992 |
| `idle-step` | 2 | 0.54 | 118.1% | 8 | 0 | 54992 |
| `idle-step` | 4 | 0.55 | 119.0% | 8 | 0 | 54992 |
| `idle-step` | 8 | 0.57 | 121.0% | 8 | 0 | 54992 |
| `python-boot` | 1 | 1172.39 | 100.0% | 5 | 0 | 471316 |
| `python-boot` | 2 | 1306.93 | 100.7% | 5 | 0 | 475940 |
| `python-boot` | 4 | 1322.61 | 101.1% | 5 | 0 | 475940 |
| `python-boot` | 8 | 1377.11 | 101.9% | 5 | 0 | 484248 |

### Work-Stealing Balance (`skew`)

| vCPUs | Hottest vCPU Work Share | Ideal Balanced Share | Speedup vs 1v | Ideal Work-Stealing Ceiling |
|---:|---:|---:|---:|---:|
| 1 | 100% | 100.0% | 1.00x | 1.00x |
| 2 | 50% | 50.0% | 1.90x | 2.00x |
| 4 | 26% | 25.0% | 3.69x | 4.00x |
| 8 | 13% | 12.5% | 6.44x | 8.00x |

### Cold-Boot Startup Latency

| Suite | vCPUs | Startup (ms) |
|---|---:|---:|
| `idle-step` | 1 | 9.29 |
| `idle-step` | 2 | 10.38 |
| `idle-step` | 4 | 11.21 |
| `idle-step` | 8 | 13.27 |
| `python-boot` | 1 | 231.95 |
| `python-boot` | 2 | 257.26 |
| `python-boot` | 4 | 258.44 |
| `python-boot` | 8 | 267.14 |

### Hyperlight MSHV SMP Per-Port Exit, Interrupt, & Dormant-AP Telemetry

| Suite | vCPUs | VM Exits | VirtqNotify | Halt | SendIpi | ParkVcpu | Kick EINTR | Scalar OUT | Signal MSIs | Coalesced IPIs | Dormant AP Epochs |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `compute` | 2 | 60 | 0 | 8 | 34 | 18 | 0 | 0 | 34 | 0 | 0 |
| `compute` | 4 | 120 | 0 | 8 | 64 | 48 | 0 | 0 | 104 | 0 | 0 |
| `compute` | 8 | 252 | 0 | 8 | 129 | 115 | 0 | 0 | 337 | 0 | 0 |
| `skew` | 2 | 119 | 0 | 8 | 87 | 24 | 0 | 0 | 87 | 0 | 0 |
| `skew` | 4 | 237 | 0 | 8 | 174 | 55 | 0 | 0 | 415 | 0 | 0 |
| `skew` | 8 | 463 | 0 | 8 | 335 | 120 | 0 | 0 | 1735 | 0 | 0 |
| `pipeline` | 2 | 3225 | 0 | 8 | 2879 | 338 | 0 | 0 | 2879 | 0 | 0 |
| `pipeline` | 4 | 4851 | 0 | 8 | 3952 | 891 | 6 | 0 | 8113 | 8 | 0 |
| `pipeline` | 8 | 11117 | 0 | 8 | 6993 | 4116 | 0 | 0 | 13760 | 118 | 0 |
| `hostio` | 2 | 1912 | 1283 | 24 | 306 | 299 | 8 | 0 | 306 | 0 | 0 |
| `hostio` | 4 | 2409 | 1374 | 24 | 510 | 501 | 8 | 0 | 532 | 4 | 32 |
| `hostio` | 8 | 3331 | 1308 | 24 | 984 | 1015 | 0 | 0 | 1091 | 6 | 103 |
| `net` | 2 | 3001 | 525 | 1054 | 811 | 611 | 369 | 0 | 811 | 0 | 300 |
| `net` | 4 | 2619 | 1072 | 304 | 631 | 612 | 29 | 0 | 644 | 0 | 336 |
| `net` | 8 | 2650 | 1101 | 184 | 688 | 677 | 17 | 0 | 741 | 0 | 721 |
| `idle-step` | 2 | 8 | 0 | 8 | 0 | 0 | 0 | 0 | 0 | 0 | 8 |
| `idle-step` | 4 | 8 | 0 | 8 | 0 | 0 | 0 | 0 | 0 | 0 | 24 |
| `idle-step` | 8 | 8 | 0 | 8 | 0 | 0 | 0 | 0 | 0 | 0 | 56 |
| `python-boot` | 2 | 207 | 105 | 10 | 61 | 26 | 0 | 0 | 61 | 0 | 0 |
| `python-boot` | 4 | 229 | 105 | 10 | 62 | 37 | 0 | 0 | 62 | 0 | 0 |
| `python-boot` | 8 | 278 | 105 | 10 | 66 | 62 | 0 | 0 | 66 | 0 | 20 |
