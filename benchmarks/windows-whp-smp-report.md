# Windows WHP Multi-vCPU Benchmark Report

Measured end-to-end multi-vCPU performance across `1, 2, 4, 8` vCPUs on Windows
`x86_64` Hypervisor Platform (`WHP`), paired with
[`benchmarks/kvm-smp-report.md`](kvm-smp-report.md),
[`benchmarks/mshv-smp-report.md`](mshv-smp-report.md),
[`benchmarks/macos-hvf-smp-report.md`](macos-hvf-smp-report.md), and
[`benchmarks/cross-platform-smp-comparison.md`](cross-platform-smp-comparison.md).

## Testbed and Dependency Tuples

- **Host OS / Kernel:** `windows (whp)` / `x86_64` (`Windows 10.0.26100`, Windows Server 2025 Datacenter)
- **Processor:** `INTEL(R) XEON(R) PLATINUM 8573C` (`Azure Standard_D8ds_v5`: `4` physical cores / `8` hardware threads)
- **Compiler:** `rustc 1.100.1` (`x86_64-pc-windows-msvc`, `--release --features whp-smp`)
- **CPython Initrd (`linux/amd64`):** `python-conformance.cpio` (`71,410,688` B / `68.1 MiB`, SHA-256 `2e399c8770cc263d2bc2f7740d70eac0938bb715dfbaab50bf5c06b5cebdfa31`)

| Component | Revision / Artifact |
|---|---|
| `devigned/hyperlight-unikraft` | `ada508338e34b504dc022b615245883c0c49573e` |
| `devigned/hyperlight` | `bc7201259258d8214a9ce19ba58f230c041dcf32` |
| `devigned/unikraft` | `bb90873505dbd68fc659e45c7f83bd1e9bc21899` |
| `devigned/app-elfloader` | `3882accb0891d2afbe7a700eb5c12d41712f961c` |
| `elfloader_hyperlight-x86_64` | `f41b929b…` (`1,060,824` B) |
| `smp_showcase_guest-x86_64` | `79c844be…` (`61,992` B, static-PIE `#![no_std]`) |

## Architectural Properties on Windows WHP

1. **Shared Per-Partition Surrogate Mapping & xAPIC Emulation:** Multi-VP WHP
   partitions (`WHvPartitionPropertyCodeProcessorCount = N`,
   `WHvX64LocalApicEmulationModeXApic`) share one `hyperlight_surrogate.exe`
   file-mapping view across all `N` virtual processors (`WHvMapGpaRange2` /
   `WHvMapGpaRange`) and map `SealedWhpSmpInitrd` read-only into the partition.
   Every `--suite all` and split-`pipeline` cell produces the exact 64-bit
   output digest of Linux KVM, Linux MSHV, and macOS HVF, and releases all
   surrogate processes cleanly on drop.
2. **Zero-Lock Signal Fast Path, Spinlock Pipe I/O, & Immediate SMP `hl_async_enqueue`:**
   `WhpKicks` synchronizes `WHvCancelRunVirtualProcessor` readers against
   `WHvDeletePartition` and injects cross-VP IPIs via `WHvRequestInterrupt`
   (`WHvX64InterruptTypeFixed`). Skipping `192` global signal/tid spinlocks per
   syscall when no unmasked signal is pending (`deliver.c`), serializing pipe
   ring I/O with spinlocks and edge-gated `POLLOUT` (`pipe.c`), and using
   ticket FIFO `uk_smp_lock` speed up `pipeline` **`2.37x / 1.92x / 2.33x /
   3.37x`** across `1, 2, 4, 8` vCPUs relative to `7bbbcc7c` (`12.983 / 62.130 /
   93.495 / 160.645 ms -> 5.478 / 32.279 / 40.139 / 47.663 ms`; `8`v throughput
   `99.50 -> 316.19 pipelines/s` = `3.18x`, `VM Exits` `7,188 -> 5,410` `-24.7%`,
   `Signal MSIs` `8,295 -> 5,226` `-37.0%`), with `pipeline-pipe` reaching
   `3.006 / 5.859 / 6.069 / 13.895 / 21.336 ms` across `1, 2, 4, 6, 8` vCPUs.
   Immediate SMP `hl_async_enqueue` flush and busy-BSP `0xf4` syscall-exit
   draining drop `hostio` `Host Steps` to `16 / 9 / 12 / 8` (`23.534 / 24.547 /
   24.701 / 26.366 ms` p50, `1.10x–1.22x` faster on `2, 4, 8`v) and scale `net`
   monotonically across `1, 2, 4, 8` vCPUs (`15.140 / 11.781 / 9.758 / 6.941 ms`,
   `1.16x / 1.55x / 2.04x` vs. `1`v, **`8,212.76 dgrams/s`** at `8`v — `2.11x`
   faster than `7bbbcc7c`, `Host Steps = 9 / 8 / 9`, `Signal MSIs` `-62.9%`).
   Dormant-AP epoch elision skips `8 / 24 / 56` AP entries on `2 / 4 / 8`-vCPU
   `idle-step` (`8` VM exits, `0.053–0.098 ms` p50).
3. **Compute & Cooperative Work-Stealing Scaling:** Across `4` physical Xeon
   cores (`8` SMT threads), `skew` scales `1.70x / 3.24x / 5.81x` (`2,471.09
   Mops/s` at `8`v) with `50% / 26% / 13%` hottest-vCPU work share, and
   `compute` reaches `99.733 / 60.117 / 33.344 / 30.360 ms` p50 (`min` `18.639 ms`
   at `8`v; `1.64x / 3.00x / 2.73x` under Hyper-V root/child SMT scheduling).
4. **Root-Partition `GetProcessTimes` & `PeakWorkingSetSize` Telemetry:** Under
   Hyper-V's Type-1 architecture, Windows NT runs in the root partition and
   dispatches guest VPs via `HvCallDispatchVp`. Win32 `GetProcessTimes` samples
   `15.625 ms` (`64 Hz`) root-partition clock ticks and therefore isolates
   root-partition host/kernel work (`0.00–15.62 ms` on guest-bound `compute`,
   vs. `78.12–421.88 ms` on `hostio` NTFS I/O and `796.88–1,203.12 ms` on
   `python-boot` partition setup), while `K32GetProcessMemoryInfo` reports
   private `PeakWorkingSetSize` (`13,380–24,468 KiB` native; `90,144–94,108 KiB`
   `python-boot`).
5. **Lazy Surrogate Pool, SLAT Pre-Population, & Buffered CPIO Cold Boot:**
   `DEFAULT_INITIAL_SURROGATES = 0` lazy surrogate spawning,
   `WHvAdviseGpaRange(WHvAdviseGpaRangeCodePopulate)` upfront SLAT population,
   and `256 KiB` buffered CPIO header caching boot native `idle-step` VMs in
   `66.97–74.78 ms` and achieve `python-boot` best-iteration (`min`) cold boots
   of `286.134 / 347.310 / 450.201 / 381.346 ms` (`289.529 ms` `1`v p50;
   `430.127–616.393 ms` multi-VP p50 when Windows Defender real-time file
   scanning overlaps temporary `68.1 MiB` CPIO staging). Stopped-machine 2-VM
   `PausedMachine` live move (`--suite move`) remains Linux KVM-only.

---

## Measured Suite Results (`ada50833` + `bc720125` + `bb908735` + `3882accb`)

### Latency, Throughput, and Multi-vCPU Scaling

| Suite | vCPUs | Iters | min (ms) | p50 (ms) | p95 (ms) | p99 (ms) | Throughput | MiB/s | Scale vs 1v | CPUs | Digest |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---|---|
| `compute` | 1 | 8 | 98.630 | 99.733 | 100.807 | 100.807 | 432.45 Mops/s | 10.02 | 1.00x | `0x1` | `0xefde3c691f226b7d` |
| `compute` | 2 | 8 | 59.039 | 60.117 | 63.350 | 63.350 | 710.71 Mops/s | 16.47 | 1.64x | `0x3` | `0xefde3c691f226b7d` |
| `compute` | 4 | 8 | 29.848 | 33.344 | 36.936 | 36.936 | 1296.65 Mops/s | 30.05 | 3.00x | `0xf` | `0xefde3c691f226b7d` |
| `compute` | 8 | 8 | 18.639 | 30.360 | 73.591 | 73.591 | 1180.46 Mops/s | 27.35 | 2.73x | `0xff` | `0xefde3c691f226b7d` |
| `skew` | 1 | 8 | 218.109 | 220.501 | 227.044 | 227.044 | 425.14 Mops/s | 10.73 | 1.00x | `0x1` | `0x6af822981da6d9f6` |
| `skew` | 2 | 8 | 128.552 | 129.734 | 132.850 | 132.850 | 721.19 Mops/s | 18.21 | 1.70x | `0x3` | `0x6af822981da6d9f6` |
| `skew` | 4 | 8 | 66.614 | 68.537 | 69.710 | 69.710 | 1375.82 Mops/s | 34.74 | 3.24x | `0xf` | `0x6af822981da6d9f6` |
| `skew` | 8 | 8 | 35.205 | 37.876 | 41.153 | 41.153 | 2471.09 Mops/s | 62.39 | 5.81x | `0xff` | `0x6af822981da6d9f6` |
| `pipeline` | 1 | 8 | 5.415 | 5.478 | 5.554 | 5.554 | 2919.95 pipelines/s | 91.25 | 1.00x | `0x1` | `0x80805fbe82324911` |
| `pipeline` | 2 | 8 | 30.432 | 32.279 | 38.924 | 38.924 | 476.38 pipelines/s | 14.89 | 0.16x | `0x3` | `0x80805fbe82324911` |
| `pipeline` | 4 | 8 | 31.239 | 40.139 | 52.844 | 52.844 | 383.65 pipelines/s | 11.99 | 0.13x | `0xf` | `0x80805fbe82324911` |
| `pipeline` | 8 | 8 | 42.292 | 47.663 | 71.842 | 71.842 | 316.19 pipelines/s | 9.88 | 0.11x | `0xff` | `0x80805fbe82324911` |
| `hostio` | 1 | 8 | 20.230 | 23.534 | 25.362 | 25.362 | 2748.35 ops/s | 42.94 | 1.00x | `0x1` | `0x53e7bd1dbb0a6f49` |
| `hostio` | 2 | 8 | 21.141 | 24.547 | 28.477 | 28.477 | 2616.25 ops/s | 40.88 | 0.95x | `0x3` | `0x53e7bd1dbb0a6f49` |
| `hostio` | 4 | 8 | 22.721 | 24.701 | 31.799 | 31.799 | 2479.56 ops/s | 38.74 | 0.90x | `0xf` | `0x53e7bd1dbb0a6f49` |
| `hostio` | 8 | 8 | 23.491 | 26.366 | 34.390 | 34.390 | 2248.91 ops/s | 35.14 | 0.82x | `0xff` | `0x53e7bd1dbb0a6f49` |
| `net` | 1 | 8 | 14.522 | 15.140 | 17.605 | 17.605 | 4023.90 dgrams/s | 7.86 | 1.00x | `0x1` | `0x6d323ed640f25384` |
| `net` | 2 | 8 | 8.588 | 11.781 | 19.945 | 19.945 | 4651.59 dgrams/s | 9.09 | 1.16x | `0x3` | `0x6d323ed640f25384` |
| `net` | 4 | 8 | 9.033 | 9.758 | 12.465 | 12.465 | 6226.66 dgrams/s | 12.16 | 1.55x | `0xf` | `0x6d323ed640f25384` |
| `net` | 8 | 8 | 6.624 | 6.941 | 10.042 | 10.042 | 8212.76 dgrams/s | 16.04 | 2.04x | `0xfe` | `0x6d323ed640f25384` |
| `idle-step` | 1 | 8 | 0.090 | 0.091 | 0.097 | 0.097 | 10728.17 steps/s | 0.00 | 1.00x | `0x1` | `0x600d5afecafe0001` |
| `idle-step` | 2 | 8 | 0.081 | 0.098 | 0.114 | 0.114 | 9726.44 steps/s | 0.00 | 0.91x | `0x1` | `0x600d5afecafe0001` |
| `idle-step` | 4 | 8 | 0.051 | 0.053 | 0.060 | 0.060 | 18046.47 steps/s | 0.00 | 1.68x | `0x1` | `0x600d5afecafe0001` |
| `idle-step` | 8 | 8 | 0.093 | 0.096 | 0.115 | 0.115 | 9719.35 steps/s | 0.00 | 0.91x | `0x1` | `0x600d5afecafe0001` |
| `python-boot` | 1 | 5 | 286.134 | 289.529 | 292.521 | 292.521 | 2.72 boots/s | 0.00 | 1.00x | `0x1` | `0x000000000000006e` |
| `python-boot` | 2 | 5 | 347.310 | 616.393 | 875.561 | 875.561 | 1.43 boots/s | 0.00 | 0.53x | `0x3` | `0x000000000000006e` |
| `python-boot` | 4 | 5 | 450.201 | 478.606 | 717.326 | 717.326 | 1.63 boots/s | 0.00 | 0.60x | `0xf` | `0x000000000000006e` |
| `python-boot` | 8 | 5 | 381.346 | 430.127 | 818.249 | 818.249 | 1.70 boots/s | 0.00 | 0.63x | `0xff` | `0x000000000000006e` |

### Host Process CPU & Host Driving Steps

| Suite | vCPUs | User+Sys CPU (ms) | CPU % Wall | Host Steps | Host CBs | Max RSS (KiB) |
|---|---:|---:|---:|---:|---:|---:|
| `compute` | 1 | 0.00 | 0.0% | 8 | 0 | 13380 |
| `compute` | 2 | 15.62 | 3.2% | 8 | 0 | 19476 |
| `compute` | 4 | 15.62 | 5.9% | 8 | 0 | 20288 |
| `compute` | 8 | 15.62 | 5.3% | 8 | 0 | 20288 |
| `skew` | 1 | 0.00 | 0.0% | 8 | 0 | 20288 |
| `skew` | 2 | 15.62 | 1.5% | 8 | 0 | 22968 |
| `skew` | 4 | 0.00 | 0.0% | 8 | 0 | 23008 |
| `skew` | 8 | 46.88 | 15.4% | 8 | 0 | 23224 |
| `pipeline` | 1 | 0.00 | 0.0% | 8 | 0 | 23224 |
| `pipeline` | 2 | 78.12 | 29.1% | 8 | 0 | 23224 |
| `pipeline` | 4 | 93.75 | 28.1% | 8 | 0 | 23224 |
| `pipeline` | 8 | 296.88 | 73.3% | 8 | 0 | 23816 |
| `hostio` | 1 | 109.38 | 58.7% | 16 | 16 | 23816 |
| `hostio` | 2 | 78.12 | 39.9% | 9 | 16 | 23816 |
| `hostio` | 4 | 250.00 | 121.1% | 12 | 16 | 23992 |
| `hostio` | 8 | 421.88 | 185.3% | 8 | 16 | 23992 |
| `net` | 1 | 93.75 | 73.7% | 1056 | 0 | 23992 |
| `net` | 2 | 15.62 | 14.2% | 9 | 0 | 23992 |
| `net` | 4 | 62.50 | 76.0% | 8 | 0 | 24312 |
| `net` | 8 | 31.25 | 50.1% | 9 | 0 | 24468 |
| `idle-step` | 1 | 0.00 | 0.0% | 8 | 0 | 24468 |
| `idle-step` | 2 | 0.00 | 0.0% | 8 | 0 | 24468 |
| `idle-step` | 4 | 0.00 | 0.0% | 8 | 0 | 24468 |
| `idle-step` | 8 | 0.00 | 0.0% | 8 | 0 | 24468 |
| `python-boot` | 1 | 796.88 | 43.3% | 5 | 0 | 90144 |
| `python-boot` | 2 | 1203.12 | 34.4% | 5 | 0 | 94024 |
| `python-boot` | 4 | 1046.88 | 34.1% | 5 | 0 | 94068 |
| `python-boot` | 8 | 1109.38 | 37.8% | 5 | 0 | 94108 |

### Work-Stealing Balance (`skew`)

| vCPUs | Hottest vCPU Work Share | Ideal Balanced Share | Speedup vs 1v | Ideal Work-Stealing Ceiling |
|---:|---:|---:|---:|---:|
| 1 | 100% | 100.0% | 1.00x | 1.00x |
| 2 | 50% | 50.0% | 1.70x | 2.00x |
| 4 | 26% | 25.0% | 3.24x | 4.00x |
| 8 | 13% | 12.5% | 5.81x | 8.00x |

### Cold-Boot Startup Latency

| Suite | vCPUs | Startup (ms) |
|---|---:|---:|
| `idle-step` | 1 | 66.97 |
| `idle-step` | 2 | 69.95 |
| `idle-step` | 4 | 69.84 |
| `idle-step` | 8 | 74.78 |
| `python-boot` | 1 | 289.53 |
| `python-boot` | 2 | 616.39 |
| `python-boot` | 4 | 478.61 |
| `python-boot` | 8 | 430.13 |

### Hyperlight WHP SMP Per-Port Exit, Interrupt, & Dormant-AP Telemetry

| Suite | vCPUs | VM Exits | VirtqNotify | Halt | SendIpi | ParkVcpu | Kick EINTR | Scalar OUT | Signal MSIs | Coalesced IPIs | Dormant AP Epochs |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `compute` | 2 | 65 | 0 | 8 | 36 | 21 | 0 | 0 | 34 | 2 | 0 |
| `compute` | 4 | 132 | 0 | 8 | 68 | 56 | 0 | 0 | 89 | 3 | 0 |
| `compute` | 8 | 315 | 0 | 8 | 162 | 145 | 1 | 0 | 362 | 1 | 0 |
| `skew` | 2 | 138 | 0 | 8 | 93 | 37 | 5 | 0 | 93 | 0 | 0 |
| `skew` | 4 | 284 | 0 | 8 | 192 | 84 | 4 | 0 | 424 | 0 | 0 |
| `skew` | 8 | 632 | 0 | 8 | 467 | 157 | 3 | 0 | 1741 | 49 | 0 |
| `pipeline` | 2 | 1581 | 0 | 8 | 1318 | 255 | 1 | 0 | 1318 | 0 | 0 |
| `pipeline` | 4 | 2306 | 0 | 8 | 1773 | 525 | 5 | 0 | 2636 | 16 | 0 |
| `pipeline` | 8 | 5410 | 0 | 8 | 3253 | 2149 | 5 | 0 | 5226 | 94 | 0 |
| `hostio` | 2 | 1904 | 1388 | 17 | 250 | 249 | 0 | 0 | 250 | 0 | 9 |
| `hostio` | 4 | 2458 | 1428 | 20 | 509 | 501 | 1 | 0 | 510 | 1 | 32 |
| `hostio` | 8 | 2824 | 1354 | 16 | 725 | 729 | 4 | 0 | 751 | 4 | 53 |
| `net` | 2 | 1372 | 1281 | 9 | 43 | 39 | 4 | 0 | 43 | 0 | 0 |
| `net` | 4 | 1507 | 1360 | 8 | 75 | 64 | 3 | 0 | 75 | 2 | 0 |
| `net` | 8 | 1493 | 1281 | 9 | 103 | 100 | 1 | 0 | 116 | 2 | 7 |
| `idle-step` | 2 | 8 | 0 | 8 | 0 | 0 | 0 | 0 | 0 | 0 | 8 |
| `idle-step` | 4 | 8 | 0 | 8 | 0 | 0 | 0 | 0 | 0 | 0 | 24 |
| `idle-step` | 8 | 8 | 0 | 8 | 0 | 0 | 0 | 0 | 0 | 0 | 56 |
| `python-boot` | 2 | 292 | 105 | 10 | 93 | 79 | 0 | 0 | 93 | 0 | 0 |
| `python-boot` | 4 | 322 | 105 | 10 | 97 | 95 | 0 | 0 | 97 | 0 | 0 |
| `python-boot` | 8 | 339 | 105 | 10 | 85 | 104 | 0 | 0 | 85 | 0 | 20 |

### Split-`pipeline` Attribution (`pipeline-exec` vs. `pipeline-pipe` vs. `pipeline`)

| Suite | vCPUs | p50 (ms) | Throughput | Scale vs 1v | User+Sys CPU (ms) | Port VM Exits | SendIpi | ParkVcpu | Signal MSIs | Digest |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---|
| `pipeline-exec` | 1 | 1.988 | 23902.75 execs/s | 1.00x | 0.00 | - | - | - | - | `0xbf7379622a8ac5ed` |
| `pipeline-exec` | 2 | 18.560 | 2545.01 execs/s | 0.11x | 0.00 | 879 | 706 | 165 | 706 | `0xbf7379622a8ac5ed` |
| `pipeline-exec` | 4 | 23.517 | 1961.29 execs/s | 0.08x | 31.25 | 1560 | 1134 | 418 | 1680 | `0xbf7379622a8ac5ed` |
| `pipeline-exec` | 6 | 34.389 | 1417.55 execs/s | 0.06x | 109.38 | 2965 | 1879 | 1078 | 2764 | `0xbf7379622a8ac5ed` |
| `pipeline-exec` | 8 | 31.345 | 1396.40 execs/s | 0.06x | 109.38 | 3825 | 2115 | 1702 | 3348 | `0xbf7379622a8ac5ed` |
| `pipeline-pipe` | 1 | 3.006 | 5298.82 pipelines/s | 1.00x | 0.00 | - | - | - | - | `0x80805fbe82324911` |
| `pipeline-pipe` | 2 | 5.859 | 2283.80 pipelines/s | 0.43x | 15.62 | 289 | 154 | 127 | 154 | `0x80805fbe82324911` |
| `pipeline-pipe` | 4 | 6.069 | 2433.48 pipelines/s | 0.46x | 0.00 | 416 | 234 | 174 | 219 | `0x80805fbe82324911` |
| `pipeline-pipe` | 6 | 13.895 | 1246.29 pipelines/s | 0.24x | 78.12 | 711 | 393 | 310 | 362 | `0x80805fbe82324911` |
| `pipeline-pipe` | 8 | 21.336 | 744.44 pipelines/s | 0.14x | 31.25 | 1042 | 554 | 480 | 533 | `0x80805fbe82324911` |
| `pipeline` | 1 | 5.619 | 2819.74 pipelines/s | 1.00x | 0.00 | - | - | - | - | `0x80805fbe82324911` |
| `pipeline` | 2 | 32.278 | 460.04 pipelines/s | 0.16x | 46.88 | 1592 | 1350 | 234 | 1344 | `0x80805fbe82324911` |
| `pipeline` | 4 | 31.093 | 477.18 pipelines/s | 0.17x | 78.12 | 2333 | 1769 | 556 | 2628 | `0x80805fbe82324911` |
| `pipeline` | 6 | 49.202 | 288.43 pipelines/s | 0.10x | 156.25 | 4240 | 2824 | 1408 | 4487 | `0x80805fbe82324911` |
| `pipeline` | 8 | 45.351 | 327.03 pipelines/s | 0.12x | 125.00 | 5589 | 3381 | 2200 | 5477 | `0x80805fbe82324911` |
