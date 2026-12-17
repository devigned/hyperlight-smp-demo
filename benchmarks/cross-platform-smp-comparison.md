# Cross-Platform Multi-vCPU Hypervisor Comparison: KVM, MSHV, WHP, & HVF

Side-by-side multi-vCPU performance, exit telemetry, and cold-boot comparison
across all four Hyperlight + Unikraft SMP backends (`1, 2, 4, 8` vCPUs),
measured at `devigned/hyperlight-unikraft` `2dd16d4c`, `devigned/hyperlight`
`9641ab77`, and `devigned/unikraft` `b907244a`:

- **Linux `x86_64` KVM:** [`benchmarks/kvm-smp-report.md`](kvm-smp-report.md)
- **Linux `x86_64` MSHV:** [`benchmarks/mshv-smp-report.md`](mshv-smp-report.md)
- **Windows `x86_64` WHP:** [`benchmarks/windows-whp-smp-report.md`](windows-whp-smp-report.md)
- **macOS `aarch64` HVF:** [`benchmarks/macos-hvf-smp-report.md`](macos-hvf-smp-report.md)

## 1. Testbed & Capability Matrix

All three `x86_64` hypervisors (`Linux KVM`, `Linux MSHV`, and `Windows WHP`)
were measured on the exact same cloud hardware SKU (`Azure Standard_D8ds_v5`,
`4` physical cores / `8` SMT hardware threads, `INTEL(R) XEON(R) PLATINUM
8573C`), executing the identical Unikraft SMP `elfloader` (`0d12f4be…`,
`1,019,672` B) and static-PIE `x86_64` guest machine code (`3dfcaad4…`,
`51,344` B). `macOS HVF` was measured natively on `Apple M1 Max` (`10` physical
cores: `8` performance + `2` efficiency, no SMT) executing the `aarch64` build
of the same `#![no_std]` guest source (`f1ca8500…`, `50,200` B) on `elfloader`
`615087ed…` (`1,202,136` B).

| Dimension | Linux `x86_64` KVM | Linux `x86_64` MSHV | Windows `x86_64` WHP | macOS `aarch64` HVF |
|---|---|---|---|---|
| **Host OS / Kernel** | Linux `7.0.0-1020-azure` | Azure Linux 3.0 `6.18.58.mshv2-3.azl3` | Windows Server 2025 (`Windows 10.0.26100`) | macOS (`Darwin 27.2.0`) |
| **Hardware / Cores** | Xeon Platinum 8573C (`4C/8T`) | Xeon Platinum 8573C (`4C/8T`) | Xeon Platinum 8573C (`4C/8T`) | Apple M1 Max (`8P+2E`, `10C/10T`) |
| **Cargo Feature** | `--features kvm-smp` | `--features mshv-smp` | `--features whp-smp` | `--features hvf-smp` |
| **Guest Syscall ABI** | CPL0 `syscall` (`MSR_LSTAR`) | CPL0 `syscall` (`MSR_LSTAR`) | CPL0 `syscall` (`MSR_LSTAR`) | EL1 `svc #0` (`VBAR_EL1`) |
| **Guest CPU ID / Timer** | `RDTSCP` (`MSR_TSC_AUX`) / `RDTSC` | `RDTSCP` (`MSR_TSC_AUX`) / `RDTSC` | `RDTSCP` (`MSR_TSC_AUX`) / `RDTSC` | `TPIDRRO_EL0` / `CNTVCT_EL0` |
| **Cross-vCPU Wake / IPI** | Split-irqchip MSI (`KVM_SIGNAL_MSI`) | In-HV LAPIC (`InterruptRequest`) | Emulated xAPIC (`WHvRequestInterrupt`) | Software SGI + `hv_vcpu_exit` |
| **TLB Shootdown Path** | Local-owner elision + batched xAPIC IPI (`defer[512]`) | Local-owner elision + batched xAPIC IPI (`defer[512]`) | Local-owner elision + batched xAPIC IPI (`defer[512]`) | Local-owner elision + `tlbi vmalle1is` (`0` IPIs) |
| **Sealed Initrd Backing** | `SealedKvmSmpInitrd` (`2 MiB` THP + `KVM_PRE_FAULT_MEMORY`) | `SealedMshvSmpInitrd` (`mshv_user_mem_region`) | `SealedWhpSmpInitrd` (surrogate view + `WHvAdviseGpaRange`) | `SealedHvfSmpInitrd` (`2 MiB`-aligned `hv_vm_map`) |
| **2-VM `PausedMachine` Move** | Supported (`24.685–26.975 ms` p50) | Not supported (`--suite move` refused) | Not supported (`--suite move` refused) | Not supported (`1` VM/process limit) |
| **Output Digest Parity** | `28/28` exact match (`0` `-EIO`) | `28/28` exact match (`0` `-EIO`) | `28/28` exact match (`0` `-EIO`) | `28/28` exact match (`0` `-EIO`) |

---

## 2. Key Architectural Findings

1. **Identical Silicon Compute Parity (`compute` & `skew`):** On `1, 2, 4` vCPUs
   (one thread per physical Xeon core), Linux KVM (`99.875 / 51.915 / 26.202 ms`,
   `3.82x` at `4`v) and Linux MSHV (`99.381 / 51.434 / 26.254 ms`, `3.78x` at
   `4`v) execute within `<1%` of each other. Stepping from `4` to `8` vCPUs
   schedules two vCPUs per physical core across SMT siblings, lifting scaling to
   `5.83x` (`2,516.47 Mops/s`) on KVM and `5.69x` (`2,473.07 Mops/s`) on MSHV,
   and `6.48x` / `6.47x` on `skew`. Windows WHP matches `1`-vCPU compute within
   `2.4%` (`97.503 ms` on `compute`, `212.369 ms` on `skew`) and reaches `3.17x`
   (`4`v) / `4.87x` (`8`v, `2,125.35 Mops/s`) on `compute` and `3.19x` (`4`v) /
   `5.27x` (`8`v, `2,330.77 Mops/s`) on `skew` under Hyper-V root/child VP
   scheduling. `Apple M1 Max` (`8` dedicated performance cores) scales to
   `6.32x` (`3,044.01 Mops/s` on `compute`) and `6.96x` (`3,361.72 Mops/s` on
   `skew`). Cooperative work stealing plus `4 µs` pre-`ParkVcpu` spinning
   balances `skew` to `50% / 26% / 13%` hottest-vCPU work share across all four
   hypervisors.
2. **Hardware Broadcast, Shared `ramfs` Frames, & Shootdown Elision (`pipeline`):**
   `vfork` + `execve` + process exit maps ELF segments and tears down temporary
   address spaces across waves. Shared read-only `ramfs` frame caching
   (`mmap_roshare`), local-owner `ukplat_smp_sync()` elision, and batched PFN
   shootdowns (`defer[512]`) cut `SendIpi` exits `-18.5%` to `-43.0%` across all
   four hypervisors relative to the prior revision. `aarch64` HVF invalidates
   cross-CPU TLBs in hardware via `tlbi vmalle1is` without IPIs (`SendIpi = 276
   / 411 / 3,874`; p50 `16.847 / 48.564 / 109.272 ms` at `2 / 4 / 8`v), while
   all three `x86_64` backends converge closely at `4` and `8` vCPUs: Linux KVM
   (`49.135 / 91.515 / 147.726 ms`), Linux MSHV (`53.117 / 100.578 /
   153.127 ms`), and Windows WHP (`78.568 / 87.897 / 153.105 ms`).
3. **Inline `hostfs` & Unpinned SMP `hostsock` Scaling (`hostio` & `net`):**
   Inline virtqueue servicing holds `hostio` to `16` `Host Steps` on every
   platform: macOS HVF reaches `2.065 ms` p50 (`30,853.52 ops/s`, `482.09 MiB/s`,
   `2.01x` at `4`v), Linux KVM reaches `4.687 ms` p50 (`13,501.80 ops/s`,
   `210.97 MiB/s`, `1.23x` at `4`v), Linux MSHV reaches `8.905 ms` p50
   (`6,953.55 ops/s`, `108.65 MiB/s`, `1.04x` at `4`v), and Windows WHP records
   `22.778–40.220 ms` p50 (`2,752.11–1,496.33 ops/s`) across Win32/NTFS file
   opens and reads. On `net` (`1,024` B UDP echo), routing SMP `hostsock` sends
   through each vCPU's synchronous G2H lane with persistent datagram `POLLOUT`
   and optimistic fast-path `net_recvfrom` collapses `2, 4, 8`-vCPU `Host Steps`
   to `16` on KVM, MSHV, and WHP (`167 / 32 / 16` on HVF) and delivers
   **positive multi-vCPU UDP scaling on every hypervisor**: `21,196.59 dgrams/s`
   (`1.81x` at `4`v) on Linux KVM, `15,358.60 dgrams/s` (`2.07x` at `4`v) on
   Linux MSHV, `13,891.28 dgrams/s` (`2.37x` at `8`v) on macOS HVF, and
   `5,573.07 dgrams/s` (`1.58x` at `4`v) on Windows WHP.
4. **Quiescent Step Cost & Dormant-AP Elision (`idle-step`):** Every backend
   records `8` `VM Exits` across `8` quiescent steps (`1.0` exit/step) and
   elides `8 / 24 / 56` `Dormant AP Epochs` at `2 / 4 / 8` vCPUs (with zero
   pre-`ParkVcpu` spin when `schedcoop_busy_cpus == 0`), isolating raw single-VP
   hypervisor round-trip latency: `0.009–0.022 ms` (HVF), `0.023–0.043 ms`
   (KVM), `0.041–0.058 ms` (MSHV), and `0.076–0.114 ms` (WHP).
5. **Cold Partition Startup & Stage-2 / SLAT Pre-Population (`idle-step` & `python-boot`):**
   On identical Xeon silicon, staging `SealedKvmSmpInitrd` in `2 MiB` THPs and
   invoking `KVM_PRE_FAULT_MEMORY` cuts KVM `2, 4, 8`-vCPU `python-boot`
   `pf_fixed` Stage-2 EPT faults `-70.6%` to `-81.4%` (`~1,003–1,591` faults per
   cold boot, `5,015–7,955` across `5` boots), bringing **Linux KVM (`286.96–
   302.14 ms`) within `1.05x–1.07x` of Linux MSHV (`273.87–282.29 ms`)** on
   `68.1 MiB` SMP CPython cold boot while trading upfront pre-fault setup on
   minimal `idle-step` VM creation (`26.75–42.94 ms` on KVM vs. `11.23–14.80 ms`
   on MSHV, `2.38x–2.90x`). On **Windows WHP**, lazy surrogate spawning
   (`DEFAULT_INITIAL_SURROGATES = 0`), `WHvAdviseGpaRange(WHvAdviseGpaRangeCodePopulate)`
   SLAT pre-population, and buffered CPIO metadata caching hold `68.1 MiB`
   CPython cold boot to `289.04 ms` (`1`v) and `342.38–350.32 ms` (`2, 4, 8`v) —
   within **`1.12x–1.19x`** of Linux KVM — and native `idle-step` startup to
   `65.44–72.42 ms`. `macOS HVF` cold-boots native SMP VMs in `2.55–6.00 ms` and
   `70.3 MiB` `arm64` CPython in `108.05–129.38 ms`.
6. **Type-2 vs. Type-1 Host CPU Accounting:** On Linux (`KVM`, `MSHV`) and macOS
   (`HVF`), `getrusage(RUSAGE_SELF)` bills guest vCPU execution to the host
   process (`~100%` per active vCPU, `693.4%–770.9%` across `8`-vCPU `compute`,
   `skew`, and `pipeline`). Under Windows
   Hyper-V (`WHP`), `GetProcessTimes` counts `15.625 ms` root-partition ticks
   and excludes uninterrupted child-partition VP time inside `HvCallDispatchVp`,
   measuring pure root-partition host/I/O work (`0.0–19.2%` on `compute`, vs.
   `50.4–114.2%` on `hostio`).

---

## 3. Side-by-Side 28-Cell Benchmark Tables

### p50 Wall Latency (ms) & Multi-vCPU Scaling vs. 1 vCPU

| Suite | vCPUs | Linux KVM (`x86_64`) | Linux MSHV (`x86_64`) | Windows WHP (`x86_64`) | macOS HVF (`aarch64`) | Verified Digest |
|---|---:|---:|---:|---:|---:|---|
| `compute` | 1 | 99.875 (1.00x) | 99.381 (1.00x) | 97.503 (1.00x) | 89.741 (1.00x) | `0xefde3c691f226b7d` |
| `compute` | 2 | 51.915 (1.93x) | 51.434 (1.93x) | 58.463 (1.68x) | 47.338 (1.88x) | `0xefde3c691f226b7d` |
| `compute` | 4 | 26.202 (3.82x) | 26.254 (3.78x) | 30.430 (3.17x) | 24.475 (3.67x) | `0xefde3c691f226b7d` |
| `compute` | 8 | 16.999 (5.83x) | 17.346 (5.69x) | 19.247 (4.87x) | 14.199 (6.32x) | `0xefde3c691f226b7d` |
| `skew` | 1 | 215.439 (1.00x) | 215.179 (1.00x) | 212.369 (1.00x) | 194.662 (1.00x) | `0x6af822981da6d9f6` |
| `skew` | 2 | 113.763 (1.89x) | 113.740 (1.89x) | 127.480 (1.67x) | 104.187 (1.87x) | `0x6af822981da6d9f6` |
| `skew` | 4 | 57.773 (3.71x) | 58.202 (3.70x) | 66.348 (3.19x) | 53.711 (3.62x) | `0x6af822981da6d9f6` |
| `skew` | 8 | 33.225 (6.48x) | 33.242 (6.47x) | 41.537 (5.27x) | 27.674 (6.96x) | `0x6af822981da6d9f6` |
| `pipeline` | 1 | 13.782 (1.00x) | 13.606 (1.00x) | 13.367 (1.00x) | 9.607 (1.00x) | `0x80805fbe82324911` |
| `pipeline` | 2 | 49.135 (0.28x) | 53.117 (0.26x) | 78.568 (0.17x) | 16.847 (0.58x) | `0x80805fbe82324911` |
| `pipeline` | 4 | 91.515 (0.15x) | 100.578 (0.14x) | 87.897 (0.14x) | 48.564 (0.20x) | `0x80805fbe82324911` |
| `pipeline` | 8 | 147.726 (0.09x) | 153.127 (0.09x) | 153.105 (0.09x) | 109.272 (0.09x) | `0x80805fbe82324911` |
| `hostio` | 1 | 5.798 (1.00x) | 9.543 (1.00x) | 22.778 (1.00x) | 4.196 (1.00x) | `0x53e7bd1dbb0a6f49` |
| `hostio` | 2 | 5.320 (1.10x) | 9.444 (1.03x) | 25.381 (0.89x) | 2.610 (1.59x) | `0x53e7bd1dbb0a6f49` |
| `hostio` | 4 | 4.687 (1.23x) | 8.905 (1.04x) | 29.603 (0.81x) | 2.065 (2.01x) | `0x53e7bd1dbb0a6f49` |
| `hostio` | 8 | 8.817 (0.62x) | 15.180 (0.62x) | 40.220 (0.54x) | 5.131 (0.77x) | `0x53e7bd1dbb0a6f49` |
| `net` | 1 | 5.305 (1.00x) | 8.376 (1.00x) | 18.093 (1.00x) | 10.365 (1.00x) | `0x6d323ed640f25384` |
| `net` | 2 | 2.930 (1.76x) | 4.366 (1.87x) | 14.787 (1.21x) | 6.602 (1.75x) | `0x6d323ed640f25384` |
| `net` | 4 | 2.788 (1.81x) | 3.905 (2.07x) | 10.482 (1.58x) | 4.779 (2.24x) | `0x6d323ed640f25384` |
| `net` | 8 | 5.446 (0.95x) | 6.048 (1.41x) | 12.033 (1.27x) | 4.528 (2.37x) | `0x6d323ed640f25384` |
| `idle-step` | 1 | 0.023 (1.00x) | 0.041 (1.00x) | 0.076 (1.00x) | 0.009 (1.00x) | `0x600d5afecafe0001` |
| `idle-step` | 2 | 0.041 (0.64x) | 0.057 (0.74x) | 0.114 (0.64x) | 0.021 (0.43x) | `0x600d5afecafe0001` |
| `idle-step` | 4 | 0.043 (0.56x) | 0.058 (0.72x) | 0.109 (0.69x) | 0.019 (0.50x) | `0x600d5afecafe0001` |
| `idle-step` | 8 | 0.043 (0.60x) | 0.058 (0.72x) | 0.101 (0.73x) | 0.022 (0.42x) | `0x600d5afecafe0001` |
| `python-boot` | 1 | 259.172 (1.00x) | 237.880 (1.00x) | 289.040 (1.00x) | 108.052 (1.00x) | `0x000000000000006e` |
| `python-boot` | 2 | 286.960 (0.91x) | 273.870 (0.86x) | 342.385 (0.95x) | 127.900 (0.82x) | `0x000000000000006e` |
| `python-boot` | 4 | 292.828 (0.90x) | 276.416 (0.86x) | 346.537 (0.94x) | 127.872 (0.84x) | `0x000000000000006e` |
| `python-boot` | 8 | 302.143 (0.85x) | 282.290 (0.84x) | 350.316 (0.92x) | 129.375 (0.83x) | `0x000000000000006e` |

### Aggregate Throughput Across Platforms

| Suite | vCPUs | Unit | Linux KVM (`x86_64`) | Linux MSHV (`x86_64`) | Windows WHP (`x86_64`) | macOS HVF (`aarch64`) |
|---|---:|---|---:|---:|---:|---:|
| `compute` | 1 | `Mops/s` | 431.47 | 434.32 | 436.76 | 481.32 |
| `compute` | 2 | `Mops/s` | 831.27 | 837.08 | 733.04 | 906.34 |
| `compute` | 4 | `Mops/s` | 1646.10 | 1641.94 | 1383.42 | 1766.71 |
| `compute` | 8 | `Mops/s` | 2516.47 | 2473.07 | 2125.35 | 3044.01 |
| `skew` | 1 | `Mops/s` | 436.48 | 436.82 | 441.90 | 483.15 |
| `skew` | 2 | `Mops/s` | 826.54 | 826.54 | 738.45 | 902.18 |
| `skew` | 4 | `Mops/s` | 1617.85 | 1616.31 | 1407.67 | 1746.71 |
| `skew` | 8 | `Mops/s` | 2828.15 | 2826.60 | 2330.77 | 3361.72 |
| `pipeline` | 1 | `pipelines/s` | 1161.43 | 1176.49 | 1186.62 | 1638.77 |
| `pipeline` | 2 | `pipelines/s` | 324.63 | 300.79 | 204.45 | 956.20 |
| `pipeline` | 4 | `pipelines/s` | 175.36 | 159.09 | 170.64 | 335.08 |
| `pipeline` | 8 | `pipelines/s` | 107.88 | 104.27 | 102.87 | 144.84 |
| `hostio` | 1 | `ops/s` | 11008.94 | 6689.16 | 2752.11 | 15334.87 |
| `hostio` | 2 | `ops/s` | 12080.87 | 6862.06 | 2447.22 | 24441.81 |
| `hostio` | 4 | `ops/s` | 13501.80 | 6953.55 | 2242.58 | 30853.52 |
| `hostio` | 8 | `ops/s` | 6841.03 | 4143.84 | 1496.33 | 11744.58 |
| `net` | 1 | `dgrams/s` | 11713.81 | 7423.38 | 3536.25 | 5867.72 |
| `net` | 2 | `dgrams/s` | 20673.64 | 13914.11 | 4266.48 | 10239.58 |
| `net` | 4 | `dgrams/s` | 21196.59 | 15358.60 | 5573.07 | 13132.37 |
| `net` | 8 | `dgrams/s` | 11113.36 | 10439.27 | 4492.02 | 13891.28 |
| `idle-step` | 1 | `steps/s` | 36129.29 | 22899.15 | 12951.27 | 98765.43 |
| `idle-step` | 2 | `steps/s` | 23101.62 | 16855.84 | 8238.08 | 42714.05 |
| `idle-step` | 4 | `steps/s` | 20087.18 | 16574.95 | 8876.07 | 49433.68 |
| `idle-step` | 8 | `steps/s` | 21698.03 | 16542.32 | 9431.74 | 41370.39 |
| `python-boot` | 1 | `boots/s` | 3.70 | 4.16 | 2.54 | 9.13 |
| `python-boot` | 2 | `boots/s` | 3.38 | 3.59 | 2.41 | 7.51 |
| `python-boot` | 4 | `boots/s` | 3.32 | 3.58 | 2.39 | 7.69 |
| `python-boot` | 8 | `boots/s` | 3.14 | 3.49 | 2.34 | 7.59 |

### Cold-Boot Startup Latency (ms)

| Suite | vCPUs | Linux KVM (`x86_64`) | Linux MSHV (`x86_64`) | Windows WHP (`x86_64`) | macOS HVF (`aarch64`) |
|---|---:|---:|---:|---:|---:|
| `idle-step` | 1 | 10.44 | 9.64 | 65.44 | 2.55 |
| `idle-step` | 2 | 26.75 | 11.23 | 68.15 | 5.53 |
| `idle-step` | 4 | 31.91 | 12.42 | 70.30 | 5.74 |
| `idle-step` | 8 | 42.94 | 14.80 | 72.42 | 6.00 |
| `python-boot` | 1 | 259.17 | 237.88 | 289.04 | 108.05 |
| `python-boot` | 2 | 286.96 | 273.87 | 342.38 | 127.90 |
| `python-boot` | 4 | 292.83 | 276.42 | 346.54 | 127.87 |
| `python-boot` | 8 | 302.14 | 282.29 | 350.32 | 129.38 |

### Per-Port SMP Telemetry (`VM Exits / SendIpi / Dormant AP Epochs`)

| Suite | vCPUs | Linux KVM (`x86_64`) | Linux MSHV (`x86_64`) | Windows WHP (`x86_64`) | macOS HVF (`aarch64`) |
|---|---:|---:|---:|---:|---:|
| `compute` | 2 | 48 / 24 / 0 | 56 / 32 / 0 | 57 / 31 / 0 | 40 / 16 / 0 |
| `compute` | 4 | 121 / 65 / 0 | 120 / 64 / 0 | 122 / 66 / 0 | 106 / 36 / 0 |
| `compute` | 8 | 246 / 125 / 0 | 252 / 128 / 0 | 241 / 126 / 0 | 199 / 66 / 0 |
| `skew` | 2 | 110 / 83 / 0 | 120 / 88 / 0 | 108 / 81 / 0 | 59 / 22 / 0 |
| `skew` | 4 | 235 / 173 / 0 | 222 / 163 / 0 | 217 / 158 / 0 | 116 / 38 / 0 |
| `skew` | 8 | 453 / 327 / 0 | 452 / 325 / 0 | 553 / 412 / 0 | 243 / 100 / 0 |
| `pipeline` | 2 | 2117 / 1905 / 0 | 2052 / 1836 / 0 | 2485 / 2090 / 0 | 588 / 276 / 0 |
| `pipeline` | 4 | 3537 / 2634 / 0 | 4120 / 2909 / 0 | 2951 / 2309 / 0 | 1097 / 411 / 0 |
| `pipeline` | 8 | 9381 / 5594 / 0 | 8363 / 5055 / 0 | 6556 / 4197 / 0 | 10217 / 3874 / 0 |
| `hostio` | 2 | 1769 / 234 / 3 | 1889 / 284 / 0 | 2015 / 343 / 3 | 1629 / 42 / 16 |
| `hostio` | 4 | 2186 / 392 / 40 | 2469 / 531 / 33 | 2400 / 500 / 40 | 2019 / 198 / 48 |
| `hostio` | 8 | 3192 / 981 / 102 | 3603 / 1125 / 102 | 3268 / 935 / 105 | 3638 / 811 / 112 |
| `net` | 2 | 1203 / 43 / 2 | 1157 / 35 / 5 | 1272 / 50 / 6 | 4301 / 694 / 8 |
| `net` | 4 | 1416 / 92 / 19 | 1392 / 85 / 17 | 1386 / 77 / 16 | 4068 / 655 / 29 |
| `net` | 8 | 1747 / 196 / 51 | 1949 / 279 / 51 | 1583 / 158 / 53 | 3657 / 596 / 62 |
| `idle-step` | 2 | 8 / 0 / 8 | 8 / 0 / 8 | 8 / 0 / 8 | 8 / 0 / 8 |
| `idle-step` | 4 | 8 / 0 / 24 | 8 / 0 / 24 | 8 / 0 / 24 | 8 / 0 / 24 |
| `idle-step` | 8 | 8 / 0 / 56 | 8 / 0 / 56 | 8 / 0 / 56 | 8 / 0 / 56 |
| `python-boot` | 2 | 205 / 60 / 0 | 205 / 60 / 0 | 206 / 60 / 0 | 185 / 20 / 0 |
| `python-boot` | 4 | 251 / 73 / 0 | 229 / 62 / 0 | 234 / 64 / 0 | 205 / 20 / 0 |
| `python-boot` | 8 | 286 / 69 / 20 | 276 / 65 / 20 | 273 / 63 / 20 | 254 / 23 / 20 |

### Host Process CPU Time (`User + Sys`) & `% of Wall`

*(Note: Linux `getrusage` and macOS `getrusage` include guest vCPU runtime; Windows `GetProcessTimes` counts root-partition ticks only, excluding uninterrupted Hyper-V child-VP execution.)*

| Suite | vCPUs | Linux KVM (`x86_64`) | Linux MSHV (`x86_64`) | Windows WHP (`x86_64`) | macOS HVF (`aarch64`) |
|---|---:|---:|---:|---:|---:|
| `compute` | 1 | 800.40 ms (100.0%) | 794.96 ms (100.0%) | 0.00 ms (0.0%) | 716.72 ms (99.9%) |
| `compute` | 2 | 808.96 ms (194.8%) | 823.11 ms (199.6%) | 0.00 ms (0.0%) | 739.51 ms (194.1%) |
| `compute` | 4 | 820.16 ms (391.0%) | 820.07 ms (390.0%) | 0.00 ms (0.0%) | 762.12 ms (390.0%) |
| `compute` | 8 | 951.37 ms (693.4%) | 979.49 ms (701.6%) | 31.25 ms (19.2%) | 791.38 ms (697.8%) |
| `skew` | 1 | 1724.30 ms (100.0%) | 1722.78 ms (100.0%) | 0.00 ms (0.0%) | 1556.06 ms (99.9%) |
| `skew` | 2 | 1820.13 ms (199.9%) | 1819.05 ms (199.8%) | 0.00 ms (0.0%) | 1665.57 ms (199.7%) |
| `skew` | 4 | 1786.89 ms (384.2%) | 1798.05 ms (386.2%) | 31.25 ms (5.8%) | 1655.80 ms (384.3%) |
| `skew` | 8 | 2046.39 ms (769.1%) | 2052.46 ms (770.9%) | 62.50 ms (19.4%) | 1690.09 ms (755.0%) |
| `pipeline` | 1 | 110.24 ms (100.0%) | 108.96 ms (100.2%) | 0.00 ms (0.0%) | 78.10 ms (100.0%) |
| `pipeline` | 2 | 776.40 ms (196.9%) | 841.17 ms (197.7%) | 62.50 ms (10.0%) | 258.12 ms (192.8%) |
| `pipeline` | 4 | 2829.34 ms (387.6%) | 3084.38 ms (383.3%) | 62.50 ms (8.3%) | 1488.20 ms (389.6%) |
| `pipeline` | 8 | 8866.23 ms (747.2%) | 8975.22 ms (731.1%) | 218.75 ms (17.6%) | 6597.98 ms (746.6%) |
| `hostio` | 1 | 46.70 ms (100.4%) | 76.58 ms (100.1%) | 93.75 ms (50.4%) | 33.39 ms (100.0%) |
| `hostio` | 2 | 82.69 ms (195.1%) | 131.72 ms (176.5%) | 171.88 ms (82.2%) | 40.47 ms (193.2%) |
| `hostio` | 4 | 134.26 ms (354.1%) | 225.21 ms (305.9%) | 140.62 ms (61.6%) | 58.64 ms (353.4%) |
| `hostio` | 8 | 478.90 ms (639.9%) | 580.22 ms (469.6%) | 390.62 ms (114.2%) | 281.14 ms (644.9%) |
| `net` | 1 | 54.65 ms (125.0%) | 82.87 ms (120.1%) | 46.88 ms (32.4%) | 75.71 ms (86.8%) |
| `net` | 2 | 52.19 ms (210.7%) | 74.87 ms (203.5%) | 46.88 ms (39.1%) | 82.37 ms (164.7%) |
| `net` | 4 | 88.72 ms (367.3%) | 112.83 ms (338.4%) | 31.25 ms (34.0%) | 110.99 ms (284.7%) |
| `net` | 8 | 305.63 ms (663.4%) | 261.41 ms (533.0%) | 109.38 ms (96.0%) | 188.14 ms (510.5%) |
| `idle-step` | 1 | 0.37 ms (167.1%) | 0.44 ms (126.2%) | 0.00 ms (0.0%) | 0.08 ms (103.7%) |
| `idle-step` | 2 | 0.53 ms (153.0%) | 0.57 ms (121.2%) | 0.00 ms (0.0%) | 0.18 ms (95.6%) |
| `idle-step` | 4 | 0.64 ms (161.5%) | 0.59 ms (122.9%) | 0.00 ms (0.0%) | 0.18 ms (113.1%) |
| `idle-step` | 8 | 0.74 ms (201.8%) | 0.61 ms (125.3%) | 0.00 ms (0.0%) | 0.20 ms (105.0%) |
| `python-boot` | 1 | 1302.70 ms (96.3%) | 1201.97 ms (99.9%) | 828.12 ms (42.1%) | 547.68 ms (100.0%) |
| `python-boot` | 2 | 1454.91 ms (98.3%) | 1402.33 ms (100.6%) | 750.00 ms (36.2%) | 649.80 ms (97.5%) |
| `python-boot` | 4 | 1486.96 ms (98.8%) | 1412.87 ms (101.1%) | 781.25 ms (37.3%) | 645.55 ms (99.3%) |
| `python-boot` | 8 | 1580.24 ms (99.4%) | 1458.60 ms (101.8%) | 843.75 ms (39.6%) | 664.50 ms (100.9%) |

---

## 4. Linux `x86_64` KVM 1-to-1 `PausedMachine` Live Move Reference

*(Supported on Linux `x86_64` KVM split-irqchip SMP; see [`benchmarks/kvm-smp-report.md`](kvm-smp-report.md) for full lifecycle and sparse-page details.)*

| Suite | vCPUs | Startup (ms) | Capture p50 (ms) | Resume In-Place p50 (ms) | Restore Cold p50 (ms) | Move In-Place p50 / p99 (ms) | Sparse Payload (`32 MiB` Scratch) |
|---|---:|---:|---:|---:|---:|---:|---|
| `move` | 2 | 25.47 | 25.834 | 9.354 | 15.817 | 24.685 / 28.136 | 7556.9 KiB (4.34x, 76.9% saved) |
| `move` | 4 | 29.15 | 27.601 | 9.940 | 16.124 | 25.573 / 26.827 | 7981.1 KiB (4.11x, 75.6% saved) |
| `move` | 8 | 41.79 | 28.656 | 11.487 | 17.905 | 26.975 / 30.297 | 8805.5 KiB (3.72x, 73.1% saved) |
