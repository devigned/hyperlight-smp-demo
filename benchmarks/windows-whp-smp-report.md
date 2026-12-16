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
| `devigned/hyperlight-unikraft` | `80d3a587a087f125b1a67605a4a88eb1144f5090` |
| `devigned/hyperlight` | `d92f78fb72601845dc3aa4c9e1397c9db28186cb` |
| `devigned/unikraft` | `e027c84cf05fac3273fbdd031d86c86a8c2ade3c` |
| `elfloader_hyperlight-x86_64` | `487e47d4…` (`1,007,320` B) |
| `smp_showcase_guest-x86_64` | `3dfcaad4…` (`51,344` B, static-PIE `#![no_std]`) |

## Architectural Properties on Windows WHP

1. **Shared Per-Partition Surrogate Mapping & xAPIC Emulation:** Multi-VP WHP
   partitions (`WHvPartitionPropertyCodeProcessorCount = N`,
   `WHvX64LocalApicEmulationModeXApic`) share one `hyperlight_surrogate.exe`
   file-mapping view across all `N` virtual processors (`WHvMapGpaRange2` /
   `WHvMapGpaRange`) and map `SealedWhpSmpInitrd` read-only into the partition.
   Every cell produces the exact 64-bit output digest of Linux KVM, Linux MSHV,
   and macOS HVF, and releases all surrogate processes cleanly on drop.
2. **Persistent `ApPool`, `RwLock`-Guarded Cancellation, & Dormant-AP Elision:**
   `WhpKicks` synchronizes `WHvCancelRunVirtualProcessor` readers against
   `WHvDeletePartition` and injects cross-VP IPIs via `WHvRequestInterrupt`
   (`WHvX64InterruptTypeFixed`). Dormant-AP epoch elision skips `8 / 24 / 56`
   AP entries on `2 / 4 / 8`-vCPU `idle-step`, holding quiescent `idle-step` to
   `8` VM exits (`1.0` exit/step, `0.117–0.178 ms` p50).
3. **Compute & Cooperative Work-Stealing Scaling:** Across `4` physical Xeon
   cores (`8` SMT threads), `compute` scales `1.68x / 3.17x / 4.66x` (`2,000.81
   Mops/s` at `8`v) and `skew` scales `1.74x / 3.24x / 5.21x` (`2,181.14 Mops/s`
   at `8`v) with `50% / 26% / 13%` hottest-vCPU work share.
4. **Root-Partition `GetProcessTimes` & `PeakWorkingSetSize` Telemetry:** Under
   Hyper-V's Type-1 architecture, Windows NT runs in the root partition and
   dispatches guest VPs via `HvCallDispatchVp`. Win32 `GetProcessTimes` samples
   `15.625 ms` (`64 Hz`) root-partition clock ticks and therefore isolates
   root-partition host/kernel work (`0.00–31.25 ms` on uninterrupted guest-bound
   `compute`, vs. `140.62–531.25 ms` on `hostio` NTFS I/O and `1,781.25–2,140.62
   ms` on `python-boot` partition memory setup), while `K32GetProcessMemoryInfo`
   reports the host process's private `PeakWorkingSetSize` (`13,284–20,808 KiB`
   native; `87,084–90,376 KiB` `python-boot`).
5. **Cold Partition Mapping Cost:** Allocating, zeroing, and committing `256 MiB`
   file-backed section views plus `WHvMapGpaRange` SLAT population on Windows
   dominates fresh-boot latency (`177.79–240.62 ms` on `idle-step` startup;
   `1,659.11–1,747.67 ms` on `68.1 MiB` CPython `python-boot`), whereas steady
   retained sandboxes amortize that cost across calls. Stopped-machine 2-VM
   `PausedMachine` live move (`--suite move`) is Linux KVM-only.

---

## Measured Suite Results (`80d3a587` + `d92f78fb` + `e027c84c`)

### Latency, Throughput, and Multi-vCPU Scaling

| Suite | vCPUs | Iters | min (ms) | p50 (ms) | p95 (ms) | p99 (ms) | Throughput | MiB/s | Scale vs 1v | CPUs | Digest |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---|---|
| `compute` | 1 | 8 | 97.708 | 100.220 | 102.772 | 102.772 | 429.64 Mops/s | 9.96 | 1.00x | `0x1` | `0xefde3c691f226b7d` |
| `compute` | 2 | 8 | 58.545 | 59.425 | 62.139 | 62.139 | 719.69 Mops/s | 16.68 | 1.68x | `0x3` | `0xefde3c691f226b7d` |
| `compute` | 4 | 8 | 30.921 | 31.445 | 32.418 | 32.418 | 1364.04 Mops/s | 31.61 | 3.17x | `0xf` | `0xefde3c691f226b7d` |
| `compute` | 8 | 8 | 19.576 | 20.443 | 24.174 | 24.174 | 2000.81 Mops/s | 46.36 | 4.66x | `0xff` | `0xefde3c691f226b7d` |
| `skew` | 1 | 8 | 215.631 | 217.225 | 252.336 | 252.336 | 418.80 Mops/s | 10.57 | 1.00x | `0x1` | `0x6af822981da6d9f6` |
| `skew` | 2 | 8 | 126.875 | 128.365 | 133.673 | 133.673 | 728.17 Mops/s | 18.38 | 1.74x | `0x3` | `0x6af822981da6d9f6` |
| `skew` | 4 | 8 | 66.531 | 67.164 | 75.173 | 75.173 | 1356.74 Mops/s | 34.25 | 3.24x | `0xf` | `0x6af822981da6d9f6` |
| `skew` | 8 | 8 | 37.964 | 41.589 | 49.851 | 49.851 | 2181.14 Mops/s | 55.07 | 5.21x | `0xff` | `0x6af822981da6d9f6` |
| `pipeline` | 1 | 8 | 14.307 | 14.525 | 14.845 | 14.845 | 1097.31 pipelines/s | 34.29 | 1.00x | `0x1` | `0x80805fbe82324911` |
| `pipeline` | 2 | 8 | 79.809 | 88.041 | 100.986 | 100.986 | 181.12 pipelines/s | 5.66 | 0.17x | `0x3` | `0x80805fbe82324911` |
| `pipeline` | 4 | 8 | 95.035 | 96.611 | 114.523 | 114.523 | 158.24 pipelines/s | 4.94 | 0.14x | `0xf` | `0x80805fbe82324911` |
| `pipeline` | 8 | 8 | 162.200 | 249.309 | 824.430 | 824.430 | 39.13 pipelines/s | 1.22 | 0.04x | `0xff` | `0x80805fbe82324911` |
| `hostio` | 1 | 8 | 25.661 | 26.478 | 29.308 | 29.308 | 2374.26 ops/s | 37.10 | 1.00x | `0x1` | `0x53e7bd1dbb0a6f49` |
| `hostio` | 2 | 8 | 24.121 | 29.582 | 32.400 | 32.400 | 2203.14 ops/s | 34.42 | 0.93x | `0x3` | `0x53e7bd1dbb0a6f49` |
| `hostio` | 4 | 8 | 30.427 | 31.535 | 42.115 | 42.115 | 1861.04 ops/s | 29.08 | 0.78x | `0xf` | `0x53e7bd1dbb0a6f49` |
| `hostio` | 8 | 8 | 61.585 | 72.968 | 98.856 | 98.856 | 816.66 ops/s | 12.76 | 0.34x | `0xff` | `0x53e7bd1dbb0a6f49` |
| `net` | 1 | 8 | 19.852 | 21.305 | 32.652 | 32.652 | 2552.71 dgrams/s | 4.99 | 1.00x | `0x1` | `0x6d323ed640f25384` |
| `net` | 2 | 8 | 39.510 | 45.845 | 51.667 | 51.667 | 1385.29 dgrams/s | 2.71 | 0.54x | `0x3` | `0x6d323ed640f25384` |
| `net` | 4 | 8 | 41.548 | 49.559 | 86.125 | 86.125 | 1194.56 dgrams/s | 2.33 | 0.47x | `0xf` | `0x6d323ed640f25384` |
| `net` | 8 | 8 | 33.487 | 43.606 | 72.280 | 72.280 | 1320.48 dgrams/s | 2.58 | 0.52x | `0xff` | `0x6d323ed640f25384` |
| `idle-step` | 1 | 8 | 0.160 | 0.172 | 0.194 | 0.194 | 5734.36 steps/s | 0.00 | 1.00x | `0x1` | `0x600d5afecafe0001` |
| `idle-step` | 2 | 8 | 0.168 | 0.168 | 0.177 | 0.177 | 5853.94 steps/s | 0.00 | 1.02x | `0x1` | `0x600d5afecafe0001` |
| `idle-step` | 4 | 8 | 0.115 | 0.117 | 0.125 | 0.125 | 8377.84 steps/s | 0.00 | 1.46x | `0x1` | `0x600d5afecafe0001` |
| `idle-step` | 8 | 8 | 0.168 | 0.178 | 0.186 | 0.186 | 5591.67 steps/s | 0.00 | 0.98x | `0x1` | `0x600d5afecafe0001` |
| `python-boot` | 1 | 5 | 1624.470 | 1659.114 | 1729.278 | 1729.278 | 0.59 boots/s | 0.00 | 1.00x | `0x1` | `0x000000000000006e` |
| `python-boot` | 2 | 5 | 1639.354 | 1675.876 | 1729.417 | 1729.417 | 0.59 boots/s | 0.00 | 1.00x | `0x3` | `0x000000000000006e` |
| `python-boot` | 4 | 5 | 1662.740 | 1702.334 | 1742.838 | 1742.838 | 0.58 boots/s | 0.00 | 0.98x | `0xf` | `0x000000000000006e` |
| `python-boot` | 8 | 5 | 1724.142 | 1747.668 | 1795.879 | 1795.879 | 0.56 boots/s | 0.00 | 0.95x | `0xff` | `0x000000000000006e` |

### Host Process CPU & Host Driving Steps

| Suite | vCPUs | User+Sys CPU (ms) | CPU % Wall | Host Steps | Host CBs | Max RSS (KiB) |
|---|---:|---:|---:|---:|---:|---:|
| `compute` | 1 | 31.25 | 3.9% | 8 | 0 | 13284 |
| `compute` | 2 | 15.62 | 3.3% | 8 | 0 | 19120 |
| `compute` | 4 | 0.00 | 0.0% | 8 | 0 | 19216 |
| `compute` | 8 | 15.62 | 9.1% | 8 | 0 | 19372 |
| `skew` | 1 | 0.00 | 0.0% | 8 | 0 | 19372 |
| `skew` | 2 | 15.62 | 1.5% | 8 | 0 | 19372 |
| `skew` | 4 | 0.00 | 0.0% | 8 | 0 | 19560 |
| `skew` | 8 | 93.75 | 27.2% | 8 | 0 | 19656 |
| `pipeline` | 1 | 0.00 | 0.0% | 8 | 0 | 19656 |
| `pipeline` | 2 | 46.88 | 6.6% | 8 | 0 | 19656 |
| `pipeline` | 4 | 171.88 | 21.2% | 8 | 0 | 19656 |
| `pipeline` | 8 | 765.62 | 23.4% | 8 | 0 | 19736 |
| `hostio` | 1 | 140.62 | 65.2% | 16 | 16 | 19736 |
| `hostio` | 2 | 203.12 | 87.4% | 16 | 16 | 20464 |
| `hostio` | 4 | 171.88 | 62.5% | 16 | 16 | 20568 |
| `hostio` | 8 | 531.25 | 84.7% | 16 | 16 | 20568 |
| `net` | 1 | 93.75 | 46.7% | 1552 | 0 | 20568 |
| `net` | 2 | 203.12 | 55.0% | 789 | 0 | 20568 |
| `net` | 4 | 250.00 | 58.3% | 367 | 0 | 20592 |
| `net` | 8 | 203.12 | 52.4% | 204 | 0 | 20808 |
| `idle-step` | 1 | 0.00 | 0.0% | 8 | 0 | 20808 |
| `idle-step` | 2 | 0.00 | 0.0% | 8 | 0 | 20808 |
| `idle-step` | 4 | 0.00 | 0.0% | 8 | 0 | 20808 |
| `idle-step` | 8 | 0.00 | 0.0% | 8 | 0 | 20808 |
| `python-boot` | 1 | 1906.25 | 22.5% | 5 | 0 | 87084 |
| `python-boot` | 2 | 2078.12 | 24.5% | 5 | 0 | 90256 |
| `python-boot` | 4 | 1781.25 | 20.7% | 5 | 0 | 90300 |
| `python-boot` | 8 | 2140.62 | 24.1% | 5 | 0 | 90376 |

### Work-Stealing Balance (`skew`)

| vCPUs | Hottest vCPU Work Share | Ideal Balanced Share | Speedup vs 1v | Ideal Work-Stealing Ceiling |
|---:|---:|---:|---:|---:|
| 1 | 100% | 100.0% | 1.00x | 1.00x |
| 2 | 50% | 50.0% | 1.74x | 2.00x |
| 4 | 26% | 25.0% | 3.24x | 4.00x |
| 8 | 13% | 12.5% | 5.21x | 8.00x |

### Cold-Boot Startup Latency

| Suite | vCPUs | Startup (ms) |
|---|---:|---:|
| `idle-step` | 1 | 178.55 |
| `idle-step` | 2 | 177.79 |
| `idle-step` | 4 | 187.10 |
| `idle-step` | 8 | 240.62 |
| `python-boot` | 1 | 1659.11 |
| `python-boot` | 2 | 1675.88 |
| `python-boot` | 4 | 1702.33 |
| `python-boot` | 8 | 1747.67 |

### Hyperlight WHP SMP Per-Port Exit, Interrupt, & Dormant-AP Telemetry

| Suite | vCPUs | VM Exits | VirtqNotify | Halt | SendIpi | ParkVcpu | Kick EINTR | Scalar OUT | Signal MSIs | Coalesced IPIs | Dormant AP Epochs |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `compute` | 2 | 54 | 0 | 8 | 30 | 16 | 0 | 0 | 30 | 0 | 0 |
| `compute` | 4 | 119 | 0 | 8 | 62 | 49 | 1 | 0 | 99 | 0 | 0 |
| `compute` | 8 | 247 | 0 | 8 | 127 | 112 | 0 | 0 | 330 | 2 | 0 |
| `skew` | 2 | 106 | 0 | 8 | 78 | 20 | 3 | 0 | 78 | 0 | 0 |
| `skew` | 4 | 246 | 0 | 8 | 186 | 52 | 1 | 0 | 418 | 13 | 0 |
| `skew` | 8 | 590 | 0 | 8 | 442 | 140 | 3 | 0 | 1856 | 12 | 0 |
| `pipeline` | 2 | 3348 | 0 | 8 | 3062 | 278 | 1 | 0 | 3058 | 4 | 0 |
| `pipeline` | 4 | 4032 | 0 | 8 | 3444 | 580 | 5 | 0 | 6570 | 4 | 0 |
| `pipeline` | 8 | 9260 | 0 | 8 | 6102 | 3150 | 7 | 0 | 11444 | 65 | 0 |
| `hostio` | 2 | 1894 | 1418 | 24 | 230 | 222 | 14 | 0 | 230 | 0 | 4 |
| `hostio` | 4 | 2499 | 1394 | 24 | 544 | 537 | 15 | 0 | 566 | 1 | 36 |
| `hostio` | 8 | 2944 | 1334 | 24 | 784 | 802 | 10 | 0 | 900 | 1 | 102 |
| `net` | 2 | 2391 | 521 | 949 | 479 | 442 | 172 | 0 | 479 | 0 | 564 |
| `net` | 4 | 2594 | 940 | 408 | 632 | 614 | 98 | 0 | 659 | 1 | 699 |
| `net` | 8 | 2719 | 1048 | 233 | 722 | 716 | 81 | 0 | 790 | 1 | 1023 |
| `idle-step` | 2 | 8 | 0 | 8 | 0 | 0 | 0 | 0 | 0 | 0 | 8 |
| `idle-step` | 4 | 8 | 0 | 8 | 0 | 0 | 0 | 0 | 0 | 0 | 24 |
| `idle-step` | 8 | 8 | 0 | 8 | 0 | 0 | 0 | 0 | 0 | 0 | 56 |
| `python-boot` | 2 | 234 | 105 | 10 | 74 | 40 | 0 | 0 | 74 | 0 | 0 |
| `python-boot` | 4 | 243 | 105 | 10 | 68 | 45 | 0 | 0 | 68 | 0 | 0 |
| `python-boot` | 8 | 277 | 105 | 10 | 65 | 62 | 0 | 0 | 65 | 0 | 20 |
