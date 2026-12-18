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
| `devigned/hyperlight-unikraft` | `ada508338e34b504dc022b615245883c0c49573e` |
| `devigned/hyperlight` | `bc7201259258d8214a9ce19ba58f230c041dcf32` |
| `devigned/unikraft` | `bb90873505dbd68fc659e45c7f83bd1e9bc21899` |
| `devigned/app-elfloader` | `3882accb0891d2afbe7a700eb5c12d41712f961c` |
| `elfloader_hyperlight-x86_64` | `f41b929b…` (`1,060,824` B) |
| `smp_showcase_guest-x86_64` | `79c844be…` (`61,992` B, static-PIE `#![no_std]`) |

## Architectural Properties on Linux MSHV

1. **Same-Privilege CPL0 Syscalls & `RDTSCP` CPU Identity:** Guest threads issue
   Linux syscalls via `syscall` at CPL0 (`MSR_LSTAR`), read their vCPU index
   (`0..N-1`) via `RDTSCP` (`MSR_TSC_AUX`), and sample `lfence; rdtsc` without
   VM exits. All 28 `--suite all` cells and all 15 split-`pipeline` cells match
   the exact 64-bit output digests of Linux KVM, Windows WHP, and macOS HVF.
2. **In-Hypervisor LAPIC (`MSHV_PT_BIT_LAPIC`), Zero-Lock Signal Fast Path, & Spinlock Pipe I/O:**
   Partitions enable Hyper-V's in-hypervisor local APIC
   (`mshv_create_partition_v2` with `MSHV_PT_BIT_LAPIC`) and inject cross-vCPU
   wakeups (`PORT_SEND_IPI`) via `InterruptRequest`
   (`HV_X64_INTERRUPT_TYPE_FIXED`). Combining the zero-lock syscall-exit signal
   fast path (`deliver.c`), spinlock-serialized pipe buffers with edge-gated
   `POLLOUT` (`pipe.c`), ticket FIFO `uk_smp_lock`, bounded `pread()` ELF
   loading, `2 MiB` `mmap_roshare`, and per-CPU 32-frame `ukfallocbuddy`
   magazines speeds up `pipeline` **`2.30x / 3.80x / 7.06x / 8.26x`** relative to
   `7bbbcc7c` (`12.940 / 47.927 / 99.994 / 150.299 ms -> 5.635 / 12.604 /
   14.154 / 18.202 ms`), cutting `8`-vCPU host CPU `-90.4%` (`8,753.33 ->
   836.70 ms`) and per-port `VM Exits` `-35.0%` (`8,665 -> 5,629`). In the
   split-`pipeline` control, `pipeline-pipe` scales positively across
   `2, 4, 6, 8` vCPUs (`2.982 / 2.251 / 2.619 / 2.773 ms`, `1.01x / 1.31x /
   1.14x / 1.06x` vs. `1`v, reaching `6,983.00 pipelines/s` / `218.22 MiB/s` at
   `4`v).
3. **Persistent `ApPool`, Bounded Pre-`ParkVcpu` Spin, & Dormant-AP Elision:**
   Untimed-parked APs spin briefly (`<=4 µs`) only while sibling vCPUs are
   actively running (`schedcoop_busy_cpus != 0`) and sleep immediately across
   quiescent host turns (`8 / 24 / 56` `Dormant AP Epochs` on `2 / 4 / 8`-vCPU
   `idle-step`), holding `idle-step` to `8` VM exits (`1.0` exit/step) at
   `0.039 ms` (`1`v) and `0.043–0.044 ms` (`2, 4, 8`v).
4. **Compute Scaling, Immediate SMP `hl_async_enqueue` `hostio`, & Concurrent `hostsock`:**
   Across `4` physical Xeon cores (`8` SMT threads), `compute` scales
   `1.91x / 3.78x / 5.81x` (`2,540.78 Mops/s` at `8`v) and `skew` scales
   `1.89x / 3.68x / 6.42x` (`2,798.58 Mops/s` at `8`v) with `50% / 26% / 13%`
   hottest-vCPU work share. Immediate SMP `hl_async_enqueue` flush and busy-BSP
   syscall-exit `0xf4` draining drop `hostio` `Host Steps` on `2, 4, 8` vCPUs
   from `16 / 16 / 16` to `8 / 8 / 9`, scaling `hostio` positively across all
   vCPU counts (`7.739 / 5.712 / 6.195 ms` p50, `1.20x / 1.57x / 1.51x` vs. `1`v;
   `8`v `1.50x` faster than `7bbbcc7c` with `-50.6%` host CPU). Concurrent UDP
   reactor polling (`Host Steps = 8 / 8 / 9`) lifts `net` to `14,892.50 /
   19,667.64 / 18,250.73 dgrams/s` (`2.03x / 2.68x / 2.49x` vs. `1`v; `8`v
   `1.76x` faster than `7bbbcc7c` with `-61.9%` host CPU).
5. **Fast Partition Creation & `SealedMshvSmpInitrd` Cold Boot:** Registering
   `mshv_user_mem_region` over the pre-sealed initrd and scratch arena boots
   minimal native SMP VMs in `9.49 ms` (`1`v) and `11.45–14.83 ms` (`2, 4, 8`v),
   and cold-boots the `68.1 MiB` CPython 3.12 initrd + 4-thread Python workload
   in `235.79 ms` (`1`v) and `270.83–275.33 ms` (`2, 4, 8`v). Stopped-machine
   2-VM `PausedMachine` live move (`--suite move`) is Linux KVM-only.

---

## Measured Suite Results (`ada50833` + `bc720125` + `bb908735` + `3882accb`)

### Latency, Throughput, and Multi-vCPU Scaling

| Suite | vCPUs | Iters | min (ms) | p50 (ms) | p95 (ms) | p99 (ms) | Throughput | MiB/s | Scale vs 1v | CPUs | Digest |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---|---|
| `compute` | 1 | 8 | 98.193 | 98.487 | 99.127 | 99.127 | 437.39 Mops/s | 10.14 | 1.00x | `0x1` | `0xefde3c691f226b7d` |
| `compute` | 2 | 8 | 51.135 | 51.530 | 51.904 | 51.904 | 837.54 Mops/s | 19.41 | 1.91x | `0x3` | `0xefde3c691f226b7d` |
| `compute` | 4 | 8 | 25.549 | 26.010 | 26.560 | 26.560 | 1654.49 Mops/s | 38.34 | 3.78x | `0xf` | `0xefde3c691f226b7d` |
| `compute` | 8 | 8 | 16.786 | 16.925 | 17.322 | 17.322 | 2540.78 Mops/s | 58.87 | 5.81x | `0xff` | `0xefde3c691f226b7d` |
| `skew` | 1 | 8 | 214.635 | 216.008 | 216.637 | 216.637 | 435.86 Mops/s | 11.00 | 1.00x | `0x1` | `0x6af822981da6d9f6` |
| `skew` | 2 | 8 | 113.845 | 114.043 | 114.598 | 114.598 | 824.23 Mops/s | 20.81 | 1.89x | `0x3` | `0x6af822981da6d9f6` |
| `skew` | 4 | 8 | 58.215 | 58.571 | 58.746 | 58.746 | 1605.87 Mops/s | 40.54 | 3.68x | `0xf` | `0x6af822981da6d9f6` |
| `skew` | 8 | 8 | 33.494 | 33.561 | 33.796 | 33.796 | 2798.58 Mops/s | 70.66 | 6.42x | `0xff` | `0x6af822981da6d9f6` |
| `pipeline` | 1 | 8 | 5.484 | 5.635 | 5.907 | 5.907 | 2835.06 pipelines/s | 88.60 | 1.00x | `0x1` | `0x80805fbe82324911` |
| `pipeline` | 2 | 8 | 12.511 | 12.604 | 13.598 | 13.598 | 1247.92 pipelines/s | 39.00 | 0.44x | `0x3` | `0x80805fbe82324911` |
| `pipeline` | 4 | 8 | 13.583 | 14.154 | 14.758 | 14.758 | 1122.20 pipelines/s | 35.07 | 0.40x | `0xf` | `0x80805fbe82324911` |
| `pipeline` | 8 | 8 | 17.488 | 18.202 | 23.390 | 23.390 | 846.14 pipelines/s | 26.44 | 0.30x | `0xff` | `0x80805fbe82324911` |
| `hostio` | 1 | 8 | 9.236 | 9.316 | 9.398 | 9.398 | 6850.51 ops/s | 107.04 | 1.00x | `0x1` | `0x53e7bd1dbb0a6f49` |
| `hostio` | 2 | 8 | 7.633 | 7.739 | 8.011 | 8.011 | 8239.34 ops/s | 128.74 | 1.20x | `0x3` | `0x53e7bd1dbb0a6f49` |
| `hostio` | 4 | 8 | 5.059 | 5.712 | 6.982 | 6.982 | 10777.02 ops/s | 168.39 | 1.57x | `0xf` | `0x53e7bd1dbb0a6f49` |
| `hostio` | 8 | 8 | 5.689 | 6.195 | 6.584 | 6.584 | 10373.28 ops/s | 162.08 | 1.51x | `0xff` | `0x53e7bd1dbb0a6f49` |
| `net` | 1 | 8 | 8.213 | 8.441 | 8.920 | 8.920 | 7329.02 dgrams/s | 14.31 | 1.00x | `0x1` | `0x6d323ed640f25384` |
| `net` | 2 | 8 | 3.719 | 4.107 | 5.104 | 5.104 | 14892.50 dgrams/s | 29.09 | 2.03x | `0x3` | `0x6d323ed640f25384` |
| `net` | 4 | 8 | 2.479 | 2.845 | 4.775 | 4.775 | 19667.64 dgrams/s | 38.41 | 2.68x | `0xe` | `0x6d323ed640f25384` |
| `net` | 8 | 8 | 2.987 | 3.061 | 4.469 | 4.469 | 18250.73 dgrams/s | 35.65 | 2.49x | `0xfe` | `0x6d323ed640f25384` |
| `idle-step` | 1 | 8 | 0.039 | 0.039 | 0.096 | 0.096 | 20919.46 steps/s | 0.00 | 1.00x | `0x1` | `0x600d5afecafe0001` |
| `idle-step` | 2 | 8 | 0.043 | 0.043 | 0.048 | 0.048 | 22202.86 steps/s | 0.00 | 1.06x | `0x1` | `0x600d5afecafe0001` |
| `idle-step` | 4 | 8 | 0.042 | 0.043 | 0.049 | 0.049 | 22218.15 steps/s | 0.00 | 1.06x | `0x1` | `0x600d5afecafe0001` |
| `idle-step` | 8 | 8 | 0.042 | 0.044 | 0.052 | 0.052 | 21171.81 steps/s | 0.00 | 1.01x | `0x1` | `0x600d5afecafe0001` |
| `python-boot` | 1 | 5 | 235.423 | 235.791 | 243.716 | 243.716 | 4.18 boots/s | 0.00 | 1.00x | `0x1` | `0x000000000000006e` |
| `python-boot` | 2 | 5 | 269.443 | 270.833 | 271.237 | 271.237 | 3.66 boots/s | 0.00 | 0.88x | `0x3` | `0x000000000000006e` |
| `python-boot` | 4 | 5 | 272.452 | 273.225 | 278.199 | 278.199 | 3.61 boots/s | 0.00 | 0.86x | `0xf` | `0x000000000000006e` |
| `python-boot` | 8 | 5 | 273.756 | 275.333 | 277.562 | 277.562 | 3.57 boots/s | 0.00 | 0.86x | `0xff` | `0x000000000000006e` |

### Host Process CPU & Host Driving Steps

| Suite | vCPUs | User+Sys CPU (ms) | CPU % Wall | Host Steps | Host CBs | Max RSS (KiB) |
|---|---:|---:|---:|---:|---:|---:|
| `compute` | 1 | 789.52 | 100.0% | 8 | 0 | 33020 |
| `compute` | 2 | 802.61 | 194.7% | 8 | 0 | 37776 |
| `compute` | 4 | 800.79 | 383.8% | 8 | 0 | 38376 |
| `compute` | 8 | 912.55 | 671.6% | 8 | 0 | 40452 |
| `skew` | 1 | 1726.77 | 100.0% | 8 | 0 | 40452 |
| `skew` | 2 | 1747.45 | 191.4% | 8 | 0 | 40452 |
| `skew` | 4 | 1763.04 | 376.2% | 8 | 0 | 40452 |
| `skew` | 8 | 2038.63 | 758.1% | 8 | 0 | 45228 |
| `pipeline` | 1 | 45.30 | 100.3% | 8 | 0 | 45228 |
| `pipeline` | 2 | 196.85 | 191.9% | 8 | 0 | 45228 |
| `pipeline` | 4 | 398.02 | 349.0% | 8 | 0 | 45228 |
| `pipeline` | 8 | 836.70 | 553.1% | 8 | 0 | 45324 |
| `hostio` | 1 | 74.87 | 100.2% | 16 | 16 | 45324 |
| `hostio` | 2 | 108.47 | 174.6% | 8 | 16 | 45324 |
| `hostio` | 4 | 129.20 | 272.0% | 8 | 16 | 45324 |
| `hostio` | 8 | 185.41 | 375.6% | 9 | 16 | 45324 |
| `net` | 1 | 82.32 | 117.8% | 1056 | 0 | 45324 |
| `net` | 2 | 65.93 | 191.8% | 8 | 0 | 45324 |
| `net` | 4 | 84.95 | 326.3% | 8 | 0 | 45324 |
| `net` | 8 | 112.04 | 399.4% | 9 | 0 | 45528 |
| `idle-step` | 1 | 0.47 | 122.1% | 8 | 0 | 45528 |
| `idle-step` | 2 | 0.46 | 128.5% | 8 | 0 | 45528 |
| `idle-step` | 4 | 0.47 | 129.7% | 8 | 0 | 45528 |
| `idle-step` | 8 | 0.51 | 135.0% | 8 | 0 | 45528 |
| `python-boot` | 1 | 1197.05 | 100.0% | 5 | 0 | 469256 |
| `python-boot` | 2 | 1371.37 | 100.4% | 5 | 0 | 482544 |
| `python-boot` | 4 | 1394.02 | 100.7% | 5 | 0 | 482544 |
| `python-boot` | 8 | 1412.69 | 100.9% | 5 | 0 | 484592 |

### Work-Stealing Balance (`skew`)

| vCPUs | Hottest vCPU Work Share | Ideal Balanced Share | Speedup vs 1v | Ideal Work-Stealing Ceiling |
|---:|---:|---:|---:|---:|
| 1 | 100% | 100.0% | 1.00x | 1.00x |
| 2 | 50% | 50.0% | 1.89x | 2.00x |
| 4 | 26% | 25.0% | 3.68x | 4.00x |
| 8 | 13% | 12.5% | 6.42x | 8.00x |

### Cold-Boot Startup Latency

| Suite | vCPUs | Startup (ms) |
|---|---:|---:|
| `idle-step` | 1 | 9.49 |
| `idle-step` | 2 | 11.45 |
| `idle-step` | 4 | 12.46 |
| `idle-step` | 8 | 14.83 |
| `python-boot` | 1 | 235.79 |
| `python-boot` | 2 | 270.83 |
| `python-boot` | 4 | 273.23 |
| `python-boot` | 8 | 275.33 |

### Hyperlight MSHV SMP Per-Port Exit, Interrupt, & Dormant-AP Telemetry

| Suite | vCPUs | VM Exits | VirtqNotify | Halt | SendIpi | ParkVcpu | Kick EINTR | Scalar OUT | Signal MSIs | Coalesced IPIs | Dormant AP Epochs |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `compute` | 2 | 71 | 0 | 8 | 39 | 24 | 0 | 0 | 39 | 0 | 0 |
| `compute` | 4 | 137 | 0 | 8 | 72 | 57 | 0 | 0 | 96 | 0 | 0 |
| `compute` | 8 | 310 | 0 | 8 | 160 | 142 | 0 | 0 | 372 | 0 | 0 |
| `skew` | 2 | 113 | 0 | 8 | 81 | 24 | 8 | 0 | 81 | 0 | 0 |
| `skew` | 4 | 289 | 0 | 8 | 197 | 84 | 0 | 0 | 429 | 0 | 0 |
| `skew` | 8 | 518 | 0 | 8 | 360 | 150 | 0 | 0 | 1717 | 0 | 0 |
| `pipeline` | 2 | 1411 | 0 | 8 | 1200 | 203 | 2 | 0 | 1200 | 0 | 0 |
| `pipeline` | 4 | 2283 | 0 | 8 | 1753 | 522 | 0 | 0 | 2656 | 8 | 0 |
| `pipeline` | 8 | 5629 | 0 | 8 | 3435 | 2186 | 0 | 0 | 5565 | 103 | 0 |
| `hostio` | 2 | 1884 | 1307 | 16 | 281 | 280 | 0 | 0 | 281 | 0 | 8 |
| `hostio` | 4 | 2260 | 1403 | 16 | 425 | 416 | 0 | 0 | 425 | 0 | 21 |
| `hostio` | 8 | 2813 | 1307 | 17 | 755 | 734 | 0 | 0 | 774 | 17 | 60 |
| `net` | 2 | 1241 | 1178 | 8 | 28 | 27 | 1 | 0 | 28 | 0 | 0 |
| `net` | 4 | 1485 | 1336 | 10 | 72 | 67 | 0 | 0 | 73 | 0 | 0 |
| `net` | 8 | 1795 | 1362 | 12 | 224 | 197 | 0 | 0 | 228 | 12 | 7 |
| `idle-step` | 2 | 8 | 0 | 8 | 0 | 0 | 0 | 0 | 0 | 0 | 8 |
| `idle-step` | 4 | 8 | 0 | 8 | 0 | 0 | 0 | 0 | 0 | 0 | 24 |
| `idle-step` | 8 | 8 | 0 | 8 | 0 | 0 | 0 | 0 | 0 | 0 | 56 |
| `python-boot` | 2 | 273 | 105 | 10 | 86 | 67 | 0 | 0 | 86 | 0 | 0 |
| `python-boot` | 4 | 322 | 105 | 10 | 101 | 91 | 0 | 0 | 101 | 0 | 0 |
| `python-boot` | 8 | 369 | 105 | 10 | 105 | 114 | 0 | 0 | 105 | 0 | 20 |

### Split-`pipeline` Attribution (`pipeline-exec` vs. `pipeline-pipe` vs. `pipeline`)

| Suite | vCPUs | p50 (ms) | Throughput | Scale vs 1v | User+Sys CPU (ms) | Port VM Exits | SendIpi | ParkVcpu | Signal MSIs | Digest |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---|
| `pipeline-exec` | 1 | 2.010 | 23807.03 execs/s | 1.00x | 16.26 | - | - | - | - | `0xbf7379622a8ac5ed` |
| `pipeline-exec` | 2 | 7.725 | 6095.59 execs/s | 0.26x | 124.46 | 816 | 646 | 162 | 646 | `0xbf7379622a8ac5ed` |
| `pipeline-exec` | 4 | 9.461 | 5054.31 execs/s | 0.21x | 272.53 | 1593 | 1134 | 451 | 1663 | `0xbf7379622a8ac5ed` |
| `pipeline-exec` | 6 | 10.681 | 4503.19 execs/s | 0.19x | 434.34 | 2837 | 1859 | 970 | 2796 | `0xbf7379622a8ac5ed` |
| `pipeline-exec` | 8 | 11.584 | 4138.64 execs/s | 0.17x | 531.98 | 3840 | 2137 | 1695 | 3442 | `0xbf7379622a8ac5ed` |
| `pipeline-pipe` | 1 | 3.013 | 5332.56 pipelines/s | 1.00x | 24.15 | - | - | - | - | `0x80805fbe82324911` |
| `pipeline-pipe` | 2 | 2.982 | 5360.71 pipelines/s | 1.01x | 41.30 | 271 | 133 | 130 | 133 | `0x80805fbe82324911` |
| `pipeline-pipe` | 4 | 2.251 | 6983.00 pipelines/s | 1.31x | 47.43 | 349 | 211 | 130 | 197 | `0x80805fbe82324911` |
| `pipeline-pipe` | 6 | 2.619 | 6100.73 pipelines/s | 1.14x | 71.28 | 622 | 367 | 247 | 339 | `0x80805fbe82324911` |
| `pipeline-pipe` | 8 | 2.773 | 5676.69 pipelines/s | 1.06x | 88.04 | 769 | 428 | 333 | 380 | `0x80805fbe82324911` |
| `pipeline` | 1 | 5.709 | 2743.82 pipelines/s | 1.00x | 46.79 | - | - | - | - | `0x80805fbe82324911` |
| `pipeline` | 2 | 13.513 | 1171.28 pipelines/s | 0.43x | 210.13 | 1484 | 1249 | 227 | 1249 | `0x80805fbe82324911` |
| `pipeline` | 4 | 14.119 | 1103.29 pipelines/s | 0.40x | 407.19 | 2218 | 1690 | 520 | 2616 | `0x80805fbe82324911` |
| `pipeline` | 6 | 17.156 | 920.62 pipelines/s | 0.34x | 629.57 | 4130 | 2763 | 1359 | 4331 | `0x80805fbe82324911` |
| `pipeline` | 8 | 18.960 | 835.09 pipelines/s | 0.30x | 835.03 | 5658 | 3413 | 2237 | 5521 | `0x80805fbe82324911` |
