# Cross-Platform Multi-vCPU Hypervisor Comparison: KVM, MSHV, WHP, & HVF

Side-by-side multi-vCPU performance, exit telemetry, and cold-boot comparison
across all four Hyperlight + Unikraft SMP backends (`1, 2, 4, 8` vCPUs),
measured at `devigned/hyperlight-unikraft` `7bbbcc7c`, `devigned/hyperlight`
`a8a3b59c`, `devigned/unikraft` `781c765a`, and `devigned/app-elfloader`
`3882accb`:

- **Linux `x86_64` KVM:** [`benchmarks/kvm-smp-report.md`](kvm-smp-report.md)
- **Linux `x86_64` MSHV:** [`benchmarks/mshv-smp-report.md`](mshv-smp-report.md)
- **Windows `x86_64` WHP:** [`benchmarks/windows-whp-smp-report.md`](windows-whp-smp-report.md)
- **macOS `aarch64` HVF:** [`benchmarks/macos-hvf-smp-report.md`](macos-hvf-smp-report.md)

## 1. Testbed & Capability Matrix

All three `x86_64` hypervisors (`Linux KVM`, `Linux MSHV`, and `Windows WHP`)
were measured on the exact same cloud hardware SKU (`Azure Standard_D8ds_v5`,
`4` physical cores / `8` SMT hardware threads, `INTEL(R) XEON(R) PLATINUM
8573C`), executing the identical Unikraft SMP `elfloader` (`0787ee72…`,
`1,032,024` B) and static-PIE `x86_64` guest machine code (`3dfcaad4…`,
`51,344` B). `macOS HVF` was measured natively on `Apple M1 Max` (`10` physical
cores: `8` performance + `2` efficiency, no SMT) executing the `aarch64` build
of the same `#![no_std]` guest source (`f1ca8500…`, `50,200` B) on `elfloader`
`3309f1c5…` (`1,210,968` B).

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
| **2-VM `PausedMachine` Move** | Supported (`24.099–25.458 ms` p50) | Not supported (`--suite move` refused) | Not supported (`--suite move` refused) | Not supported (`1` VM/process limit) |
| **Output Digest Parity** | `28/28` exact match (`0` `-EIO`) | `28/28` exact match (`0` `-EIO`) | `28/28` exact match (`0` `-EIO`) | `28/28` exact match (`0` `-EIO`) |

---

## 2. Key Architectural Findings

1. **Identical Silicon Compute Parity (`compute` & `skew`):** On `1, 2, 4` vCPUs
   (one thread per physical Xeon core), Linux KVM (`99.927 / 51.972 / 26.026 ms`,
   `3.83x` at `4`v) and Linux MSHV (`96.419 / 49.954 / 25.624 ms`, `3.74x` at
   `4`v) track within `1.6–3.6%` of each other. Stepping from `4` to `8` vCPUs
   schedules two vCPUs per physical core across SMT siblings, lifting scaling to
   `5.78x` (`2,493.30 Mops/s`) on KVM and `5.69x` (`2,547.51 Mops/s`) on MSHV,
   and `6.52x` / `6.43x` on `skew`. Windows WHP matches `1`-vCPU compute within
   `1.3–2.3%` (`98.647 ms` on `compute`, `216.614 ms` on `skew`) and reaches
   `3.17x` (`4`v) / `4.61x` (`8`v, `2,007.70 Mops/s`) on `compute` and `3.24x`
   (`4`v) / `5.74x` (`8`v, `2,494.74 Mops/s`) on `skew` under Hyper-V root/child
   VP scheduling. `Apple M1 Max` (`8` dedicated performance cores) scales to
   `5.79x` (`2,732.45 Mops/s` on `compute`) and `6.78x` (`3,199.60 Mops/s` on
   `skew`). Cooperative work stealing plus `4 µs` pre-`ParkVcpu` spinning
   balances `skew` to `50% / 26% / 13%` hottest-vCPU work share across all four
   hypervisors.
2. **Bounded ELF `pread`, Frame Magazines, & Hardware vs. IPI Shootdowns (`pipeline`):**
   `vfork` + `execve` + process exit parses ELF headers via bounded `pread()`,
   maps shared read-only `ramfs` slices (`mmap_roshare`), allocates order-0
   pages through 32-frame per-CPU `ukfallocbuddy` magazines, and elides
   local-owner TLB shootdowns. `aarch64` HVF invalidates cross-CPU TLBs in
   hardware via `tlbi vmalle1is` without IPIs (`SendIpi = 208 / 459 / 3,946`;
   p50 `17.597 / 49.288 / 146.689 ms` at `2 / 4 / 8`v), while all three `x86_64`
   backends converge within `1.07x` at `8` vCPUs: Linux MSHV (`47.927 / 99.994 /
   150.299 ms`), Linux KVM (`50.185 / 91.961 / 155.982 ms`), and Windows WHP
   (`62.130 / 93.495 / 160.645 ms`). Relative to `2dd16d4c`, `8`-vCPU KVM
   `pipeline` per-port `VM Exits` dropped `-10.9%` (`9,381 -> 8,356`), `4`-vCPU
   MSHV `VM Exits` dropped `-12.3%` (`4,120 -> 3,612`), and `2`-vCPU WHP p50
   improved `1.26x` (`78.568 -> 62.130 ms`).
3. **Reader-Shared VFS Locks & Unpinned SMP `hostsock` Scaling (`hostio` & `net`):**
   Converting `dentry_hash_lock`, `ramfs_lock`, and `rn_iolock` to reader-shared
   rwlocks alongside 3-state wake-one `uk_mutex` cuts `8`-vCPU `hostio`
   per-port `SendIpi` `-37.8%` on KVM (`981 -> 610`), `-40.4%` on MSHV (`1,125
   -> 670`), `-16.8%` on WHP (`935 -> 778`), and `-45.1%` on HVF (`811 -> 445`)
   relative to `2dd16d4c`, lifting `4`-vCPU `hostio` to `25,187.04 ops/s`
   (`393.55 MiB/s`, `1.72x`) on HVF, `14,769.02 ops/s` (`230.77 MiB/s`, `1.32x`)
   on KVM, and `9,143.35 ops/s` (`142.86 MiB/s`, `1.34x`; `8`v `1.63x` faster at
   `9.314 ms`) on MSHV, while speeding up `8`-vCPU WHP `hostio` `1.29x` (`40.220
   -> 31.196 ms`). On `net` (`1,024` B UDP echo), unpinned synchronous SMP
   `hostsock` (`16` `Host Steps` on `2, 4, 8`v KVM/MSHV/WHP; `162 / 29 / 16` on
   HVF) delivers **positive multi-vCPU UDP scaling on every hypervisor**:
   `21,286.72 dgrams/s` (`1.76x` at `4`v) on Linux KVM, `14,751.95 dgrams/s`
   (`1.89x` at `4`v) on Linux MSHV, `14,101.83 dgrams/s` (`2.48x` at `8`v) on
   macOS HVF, and `5,485.50 dgrams/s` (`1.40x` at `4`v) on Windows WHP.
4. **Quiescent Step Cost & Dormant-AP Elision (`idle-step`):** Every backend
   records `8` `VM Exits` across `8` quiescent steps (`1.0` exit/step) and
   elides `8 / 24 / 56` `Dormant AP Epochs` at `2 / 4 / 8` vCPUs, isolating raw
   single-VP hypervisor round-trip latency: `0.009–0.025 ms` (HVF),
   `0.022–0.042 ms` (KVM), `0.040–0.056 ms` (MSHV), and `0.064–0.110 ms` (WHP).
5. **Cold Partition Startup, Stage-2 Pre-Faulting, & Stage-1 `2 MiB` Block Decoding (`idle-step`, `python-boot`, & `move`):**
   On identical Xeon silicon, `2 MiB` THP `SealedKvmSmpInitrd` +
   `KVM_PRE_FAULT_MEMORY` holds KVM `2, 4, 8`-vCPU `python-boot` `pf_fixed`
   Stage-2 EPT faults to `4,990 / 5,970 / 7,930` across `5` cold boots
   (`~998–1,586` faults/boot), keeping **Linux KVM (`288.03–308.76 ms`) within
   `1.05x–1.10x` of Linux MSHV (`273.48–279.66 ms`)** on `68.1 MiB` SMP CPython
   cold boot while trading upfront pre-fault setup on minimal `idle-step` VM
   creation (`26.30–39.62 ms` on KVM vs. `10.55–13.56 ms` on MSHV, `2.49x–
   2.92x`). O(1) Stage-1 `2 MiB` block leaf decoding in `walk_va_spaces` cuts
   `8`-vCPU `python-boot` in-place live move p50 on KVM by `-30.1%` (`152.024 ->
   106.297 ms`) and holds `32 MiB` `move` in-place live move p50 to
   `24.099–25.458 ms`. On **Windows WHP**, lazy surrogate spawning,
   `WHvAdviseGpaRange(WHvAdviseGpaRangeCodePopulate)`, and buffered CPIO
   metadata caching hold `68.1 MiB` CPython cold boot to `284.60 ms` (`1`v) and
   `349.86–358.46 ms` (`2, 4, 8`v) — within **`1.12x–1.21x`** of Linux KVM — and
   native `idle-step` startup to `67.22–73.51 ms`. `macOS HVF` cold-boots native
   SMP VMs in `3.04–6.75 ms` and `70.3 MiB` `arm64` CPython in `115.02–
   150.46 ms`.
6. **Type-2 vs. Type-1 Host CPU Accounting:** On Linux (`KVM`, `MSHV`) and macOS
   (`HVF`), `getrusage(RUSAGE_SELF)` bills guest vCPU execution to the host
   process (`~100%` per active vCPU, `645.3%–771.8%` across `8`-vCPU `compute`,
   `skew`, and `pipeline`). Under Windows Hyper-V (`WHP`), `GetProcessTimes`
   counts `15.625 ms` root-partition ticks and excludes uninterrupted
   child-partition VP time inside `HvCallDispatchVp`, measuring pure
   root-partition host/I/O work (`0.0–9.1%` on `compute`, vs. `17.6–178.8%` on
   `hostio`).

---

## 3. Side-by-Side 28-Cell Benchmark Tables

### p50 Wall Latency (ms) & Multi-vCPU Scaling vs. 1 vCPU

| Suite | vCPUs | Linux KVM (`x86_64`) | Linux MSHV (`x86_64`) | Windows WHP (`x86_64`) | macOS HVF (`aarch64`) | Verified Digest |
|---|---:|---:|---:|---:|---:|---|
| `compute` | 1 | 99.927 (1.00x) | 96.419 (1.00x) | 98.647 (1.00x) | 90.195 (1.00x) | `0xefde3c691f226b7d` |
| `compute` | 2 | 51.972 (1.92x) | 49.954 (1.92x) | 59.072 (1.68x) | 48.734 (1.84x) | `0xefde3c691f226b7d` |
| `compute` | 4 | 26.026 (3.83x) | 25.624 (3.74x) | 30.893 (3.17x) | 24.732 (3.67x) | `0xefde3c691f226b7d` |
| `compute` | 8 | 17.308 (5.78x) | 16.898 (5.69x) | 20.375 (4.61x) | 14.927 (5.79x) | `0xefde3c691f226b7d` |
| `skew` | 1 | 214.787 (1.00x) | 209.150 (1.00x) | 216.614 (1.00x) | 199.493 (1.00x) | `0x6af822981da6d9f6` |
| `skew` | 2 | 112.864 (1.90x) | 109.990 (1.90x) | 128.973 (1.65x) | 105.018 (1.88x) | `0x6af822981da6d9f6` |
| `skew` | 4 | 57.419 (3.74x) | 56.571 (3.69x) | 66.398 (3.24x) | 53.735 (3.68x) | `0x6af822981da6d9f6` |
| `skew` | 8 | 32.990 (6.52x) | 32.279 (6.43x) | 37.331 (5.74x) | 29.089 (6.78x) | `0x6af822981da6d9f6` |
| `pipeline` | 1 | 13.340 (1.00x) | 12.940 (1.00x) | 12.983 (1.00x) | 10.484 (1.00x) | `0x80805fbe82324911` |
| `pipeline` | 2 | 50.185 (0.27x) | 47.927 (0.27x) | 62.130 (0.21x) | 17.597 (0.63x) | `0x80805fbe82324911` |
| `pipeline` | 4 | 91.961 (0.14x) | 99.994 (0.13x) | 93.495 (0.13x) | 49.288 (0.21x) | `0x80805fbe82324911` |
| `pipeline` | 8 | 155.982 (0.09x) | 150.299 (0.09x) | 160.645 (0.08x) | 146.689 (0.08x) | `0x80805fbe82324911` |
| `hostio` | 1 | 5.732 (1.00x) | 9.365 (1.00x) | 20.926 (1.00x) | 4.354 (1.00x) | `0x53e7bd1dbb0a6f49` |
| `hostio` | 2 | 4.952 (1.13x) | 9.194 (1.03x) | 26.996 (0.80x) | 3.160 (1.30x) | `0x53e7bd1dbb0a6f49` |
| `hostio` | 4 | 4.329 (1.32x) | 6.693 (1.34x) | 30.227 (0.77x) | 2.196 (1.72x) | `0x53e7bd1dbb0a6f49` |
| `hostio` | 8 | 8.063 (0.71x) | 9.314 (0.95x) | 31.196 (0.66x) | 5.191 (0.82x) | `0x53e7bd1dbb0a6f49` |
| `net` | 1 | 5.151 (1.00x) | 7.960 (1.00x) | 15.641 (1.00x) | 10.669 (1.00x) | `0x6d323ed640f25384` |
| `net` | 2 | 3.129 (1.64x) | 4.346 (1.78x) | 12.162 (1.16x) | 6.239 (1.83x) | `0x6d323ed640f25384` |
| `net` | 4 | 2.687 (1.76x) | 4.001 (1.89x) | 10.886 (1.40x) | 6.430 (1.56x) | `0x6d323ed640f25384` |
| `net` | 8 | 5.332 (0.78x) | 5.391 (1.15x) | 14.621 (1.11x) | 4.484 (2.48x) | `0x6d323ed640f25384` |
| `idle-step` | 1 | 0.022 (1.00x) | 0.040 (1.00x) | 0.095 (1.00x) | 0.009 (1.00x) | `0x600d5afecafe0001` |
| `idle-step` | 2 | 0.040 (0.55x) | 0.055 (0.73x) | 0.110 (0.84x) | 0.025 (0.39x) | `0x600d5afecafe0001` |
| `idle-step` | 4 | 0.039 (0.57x) | 0.055 (0.74x) | 0.110 (0.84x) | 0.019 (0.53x) | `0x600d5afecafe0001` |
| `idle-step` | 8 | 0.042 (0.54x) | 0.056 (0.74x) | 0.064 (1.39x) | 0.021 (0.49x) | `0x600d5afecafe0001` |
| `python-boot` | 1 | 253.284 (1.00x) | 232.082 (1.00x) | 284.598 (1.00x) | 115.017 (1.00x) | `0x000000000000006e` |
| `python-boot` | 2 | 288.029 (0.90x) | 273.478 (0.85x) | 349.859 (0.86x) | 146.162 (0.81x) | `0x000000000000006e` |
| `python-boot` | 4 | 297.629 (0.87x) | 275.340 (0.84x) | 356.661 (0.85x) | 150.455 (0.79x) | `0x000000000000006e` |
| `python-boot` | 8 | 308.763 (0.83x) | 279.664 (0.82x) | 358.463 (0.84x) | 148.708 (0.78x) | `0x000000000000006e` |

### Aggregate Throughput Across Platforms

| Suite | vCPUs | Unit | Linux KVM (`x86_64`) | Linux MSHV (`x86_64`) | Windows WHP (`x86_64`) | macOS HVF (`aarch64`) |
|---|---:|---|---:|---:|---:|---:|
| `compute` | 1 | `Mops/s` | 431.70 | 447.63 | 435.10 | 472.22 |
| `compute` | 2 | `Mops/s` | 830.86 | 861.69 | 730.21 | 870.57 |
| `compute` | 4 | `Mops/s` | 1654.63 | 1676.22 | 1381.03 | 1734.27 |
| `compute` | 8 | `Mops/s` | 2493.30 | 2547.51 | 2007.70 | 2732.45 |
| `skew` | 1 | `Mops/s` | 437.66 | 449.29 | 434.70 | 472.16 |
| `skew` | 2 | `Mops/s` | 832.79 | 854.23 | 717.72 | 887.15 |
| `skew` | 4 | `Mops/s` | 1635.30 | 1657.81 | 1409.72 | 1735.67 |
| `skew` | 8 | `Mops/s` | 2853.51 | 2890.16 | 2494.74 | 3199.60 |
| `pipeline` | 1 | `pipelines/s` | 1196.75 | 1235.14 | 1227.21 | 1411.09 |
| `pipeline` | 2 | `pipelines/s` | 317.16 | 331.80 | 256.43 | 889.57 |
| `pipeline` | 4 | `pipelines/s` | 172.16 | 159.83 | 165.58 | 303.00 |
| `pipeline` | 8 | `pipelines/s` | 102.74 | 106.28 | 99.50 | 108.27 |
| `hostio` | 1 | `ops/s` | 11158.65 | 6826.46 | 2882.20 | 14650.74 |
| `hostio` | 2 | `ops/s` | 12650.58 | 7037.28 | 2298.32 | 19010.28 |
| `hostio` | 4 | `ops/s` | 14769.02 | 9143.35 | 2224.93 | 25187.04 |
| `hostio` | 8 | `ops/s` | 7883.79 | 6469.51 | 1889.63 | 12058.51 |
| `net` | 1 | `dgrams/s` | 12116.91 | 7821.50 | 3921.23 | 5695.31 |
| `net` | 2 | `dgrams/s` | 19848.41 | 13960.73 | 4532.74 | 10402.13 |
| `net` | 4 | `dgrams/s` | 21286.72 | 14751.95 | 5485.50 | 8905.48 |
| `net` | 8 | `dgrams/s` | 9443.79 | 9027.30 | 4350.49 | 14101.83 |
| `idle-step` | 1 | `steps/s` | 41523.50 | 23817.75 | 10552.70 | 91734.70 |
| `idle-step` | 2 | `steps/s` | 22640.63 | 17461.23 | 8825.15 | 35734.23 |
| `idle-step` | 4 | `steps/s` | 23539.38 | 17668.27 | 8815.43 | 48521.61 |
| `idle-step` | 8 | `steps/s` | 22231.36 | 17589.07 | 14711.29 | 44682.25 |
| `python-boot` | 1 | `boots/s` | 3.76 | 4.27 | 2.75 | 8.35 |
| `python-boot` | 2 | `boots/s` | 3.39 | 3.62 | 2.37 | 6.80 |
| `python-boot` | 4 | `boots/s` | 3.25 | 3.60 | 2.34 | 6.60 |
| `python-boot` | 8 | `boots/s` | 3.11 | 3.51 | 2.30 | 6.54 |

### Cold-Boot Startup Latency (ms)

| Suite | vCPUs | Linux KVM (`x86_64`) | Linux MSHV (`x86_64`) | Windows WHP (`x86_64`) | macOS HVF (`aarch64`) |
|---|---:|---:|---:|---:|---:|
| `idle-step` | 1 | 10.22 | 9.56 | 67.22 | 3.04 |
| `idle-step` | 2 | 26.30 | 10.55 | 69.00 | 6.67 |
| `idle-step` | 4 | 31.78 | 11.49 | 70.11 | 5.98 |
| `idle-step` | 8 | 39.62 | 13.56 | 73.51 | 6.75 |
| `python-boot` | 1 | 253.28 | 232.08 | 284.60 | 115.02 |
| `python-boot` | 2 | 288.03 | 273.48 | 349.86 | 146.16 |
| `python-boot` | 4 | 297.63 | 275.34 | 356.66 | 150.46 |
| `python-boot` | 8 | 308.76 | 279.66 | 358.46 | 148.71 |

### Per-Port SMP Telemetry (`VM Exits / SendIpi / Dormant AP Epochs`)

| Suite | vCPUs | Linux KVM (`x86_64`) | Linux MSHV (`x86_64`) | Windows WHP (`x86_64`) | macOS HVF (`aarch64`) |
|---|---:|---:|---:|---:|---:|
| `compute` | 2 | 50 / 26 / 0 | 56 / 32 / 0 | 65 / 35 / 0 | 41 / 15 / 0 |
| `compute` | 4 | 121 / 65 / 0 | 122 / 66 / 0 | 116 / 59 / 0 | 116 / 36 / 0 |
| `compute` | 8 | 256 / 136 / 0 | 259 / 138 / 0 | 248 / 131 / 0 | 202 / 64 / 0 |
| `skew` | 2 | 107 / 82 / 0 | 107 / 82 / 0 | 109 / 80 / 0 | 56 / 22 / 0 |
| `skew` | 4 | 235 / 177 / 0 | 226 / 168 / 0 | 236 / 172 / 0 | 125 / 38 / 0 |
| `skew` | 8 | 449 / 329 / 0 | 450 / 327 / 0 | 515 / 371 / 0 | 204 / 75 / 0 |
| `pipeline` | 2 | 2143 / 1939 / 0 | 2071 / 1861 / 0 | 2365 / 2029 / 0 | 458 / 208 / 0 |
| `pipeline` | 4 | 3687 / 2713 / 0 | 3612 / 2670 / 0 | 3088 / 2368 / 0 | 1159 / 459 / 0 |
| `pipeline` | 8 | 8356 / 5100 / 0 | 8665 / 5208 / 0 | 7188 / 4535 / 0 | 9562 / 3946 / 0 |
| `hostio` | 2 | 1779 / 232 / 8 | 1883 / 282 / 0 | 1968 / 290 / 5 | 1645 / 59 / 16 |
| `hostio` | 4 | 2023 / 329 / 40 | 2154 / 361 / 33 | 2225 / 417 / 38 | 2048 / 218 / 48 |
| `hostio` | 8 | 2474 / 610 / 104 | 2712 / 670 / 101 | 2873 / 778 / 105 | 2580 / 445 / 112 |
| `net` | 2 | 1194 / 46 / 3 | 1164 / 34 / 2 | 1250 / 46 / 4 | 4266 / 687 / 8 |
| `net` | 4 | 1405 / 98 / 19 | 1413 / 87 / 16 | 1362 / 79 / 17 | 3892 / 627 / 31 |
| `net` | 8 | 1723 / 216 / 51 | 1889 / 272 / 51 | 1537 / 144 / 52 | 3736 / 609 / 56 |
| `idle-step` | 2 | 8 / 0 / 8 | 8 / 0 / 8 | 8 / 0 / 8 | 8 / 0 / 8 |
| `idle-step` | 4 | 8 / 0 / 24 | 8 / 0 / 24 | 8 / 0 / 24 | 8 / 0 / 24 |
| `idle-step` | 8 | 8 / 0 / 56 | 8 / 0 / 56 | 8 / 0 / 56 | 8 / 0 / 56 |
| `python-boot` | 2 | 213 / 64 / 0 | 205 / 60 / 0 | 214 / 64 / 0 | 185 / 20 / 0 |
| `python-boot` | 4 | 240 / 66 / 0 | 231 / 63 / 0 | 245 / 69 / 0 | 208 / 21 / 0 |
| `python-boot` | 8 | 293 / 73 / 20 | 292 / 73 / 20 | 277 / 66 / 20 | 245 / 20 / 20 |

### Host Process CPU Time (`User + Sys`) & `% of Wall`

*(Note: Linux `getrusage` and macOS `getrusage` include guest vCPU runtime; Windows `GetProcessTimes` counts root-partition ticks only, excluding uninterrupted Hyper-V child-VP execution.)*

| Suite | vCPUs | Linux KVM (`x86_64`) | Linux MSHV (`x86_64`) | Windows WHP (`x86_64`) | macOS HVF (`aarch64`) |
|---|---:|---:|---:|---:|---:|
| `compute` | 1 | 799.93 ms (100.0%) | 771.45 ms (100.0%) | 0.00 ms (0.0%) | 730.46 ms (99.9%) |
| `compute` | 2 | 813.35 ms (195.7%) | 799.46 ms (199.5%) | 0.00 ms (0.0%) | 761.20 ms (191.9%) |
| `compute` | 4 | 814.74 ms (390.5%) | 802.17 ms (389.5%) | 0.00 ms (0.0%) | 769.16 ms (386.4%) |
| `compute` | 8 | 968.12 ms (699.2%) | 951.42 ms (702.0%) | 15.62 ms (9.1%) | 815.30 ms (645.3%) |
| `skew` | 1 | 1719.62 ms (100.0%) | 1675.15 ms (100.0%) | 0.00 ms (0.0%) | 1591.75 ms (99.9%) |
| `skew` | 2 | 1806.63 ms (199.9%) | 1760.40 ms (199.8%) | 0.00 ms (0.0%) | 1690.98 ms (199.3%) |
| `skew` | 4 | 1773.06 ms (385.3%) | 1745.17 ms (384.4%) | 31.25 ms (5.9%) | 1641.66 ms (378.6%) |
| `skew` | 8 | 2035.50 ms (771.8%) | 1991.76 ms (764.9%) | 0.00 ms (0.0%) | 1703.51 ms (724.3%) |
| `pipeline` | 1 | 107.06 ms (100.1%) | 103.80 ms (100.2%) | 15.62 ms (15.0%) | 90.62 ms (99.9%) |
| `pipeline` | 2 | 796.12 ms (197.3%) | 760.39 ms (197.1%) | 93.75 ms (18.8%) | 277.48 ms (192.8%) |
| `pipeline` | 4 | 2877.98 ms (387.1%) | 3069.59 ms (383.3%) | 62.50 ms (8.1%) | 1634.27 ms (386.9%) |
| `pipeline` | 8 | 9214.58 ms (739.6%) | 8753.33 ms (726.8%) | 328.12 ms (25.5%) | 7645.13 ms (646.7%) |
| `hostio` | 1 | 46.09 ms (100.4%) | 75.12 ms (100.2%) | 31.25 ms (17.6%) | 34.92 ms (99.9%) |
| `hostio` | 2 | 78.52 ms (194.0%) | 129.29 ms (177.7%) | 109.38 ms (49.1%) | 50.74 ms (188.4%) |
| `hostio` | 4 | 121.97 ms (351.8%) | 173.39 ms (309.7%) | 218.75 ms (95.1%) | 68.93 ms (339.1%) |
| `hostio` | 8 | 400.64 ms (616.9%) | 375.24 ms (474.1%) | 484.38 ms (178.8%) | 271.70 ms (639.9%) |
| `net` | 1 | 52.86 ms (125.1%) | 77.88 ms (119.0%) | 31.25 ms (23.9%) | 81.47 ms (90.6%) |
| `net` | 2 | 53.46 ms (207.2%) | 74.17 ms (202.2%) | 78.12 ms (69.2%) | 83.41 ms (169.5%) |
| `net` | 4 | 86.22 ms (358.5%) | 115.01 ms (331.4%) | 31.25 ms (33.5%) | 138.32 ms (240.6%) |
| `net` | 8 | 329.54 ms (607.8%) | 293.86 ms (518.1%) | 281.25 ms (239.0%) | 190.42 ms (524.5%) |
| `idle-step` | 1 | 0.32 ms (167.1%) | 0.42 ms (124.2%) | 0.00 ms (0.0%) | 0.09 ms (105.5%) |
| `idle-step` | 2 | 0.52 ms (147.4%) | 0.54 ms (119.0%) | 0.00 ms (0.0%) | 0.23 ms (102.7%) |
| `idle-step` | 4 | 0.57 ms (167.4%) | 0.54 ms (120.1%) | 0.00 ms (0.0%) | 0.18 ms (107.4%) |
| `idle-step` | 8 | 0.71 ms (197.3%) | 0.56 ms (123.1%) | 0.00 ms (0.0%) | 0.18 ms (102.2%) |
| `python-boot` | 1 | 1273.77 ms (95.7%) | 1169.54 ms (99.9%) | 796.88 ms (43.9%) | 597.04 ms (99.7%) |
| `python-boot` | 2 | 1458.38 ms (98.9%) | 1390.22 ms (100.7%) | 765.62 ms (36.2%) | 730.01 ms (99.2%) |
| `python-boot` | 4 | 1518.51 ms (98.8%) | 1404.36 ms (101.0%) | 734.38 ms (34.3%) | 755.39 ms (99.6%) |
| `python-boot` | 8 | 1606.42 ms (99.9%) | 1450.49 ms (101.9%) | 906.25 ms (41.7%) | 765.45 ms (100.1%) |

---

## 4. Linux `x86_64` KVM 1-to-1 `PausedMachine` Live Move Reference

*(Supported on Linux `x86_64` KVM split-irqchip SMP; see [`benchmarks/kvm-smp-report.md`](kvm-smp-report.md) for full lifecycle and sparse-page details.)*

| Suite | vCPUs | Startup (ms) | Capture p50 (ms) | Resume In-Place p50 (ms) | Restore Cold p50 (ms) | Move In-Place p50 / p99 (ms) | Sparse Payload (`32 MiB` Scratch) |
|---|---:|---:|---:|---:|---:|---:|---|
| `move` | 2 | 25.18 | 25.045 | 8.911 | 15.410 | 24.099 / 28.225 | 7500.9 KiB (4.37x, 77.1% saved) |
| `move` | 4 | 31.95 | 26.110 | 9.480 | 15.714 | 24.621 / 27.059 | 7957.1 KiB (4.12x, 75.7% saved) |
| `move` | 8 | 41.24 | 25.815 | 10.578 | 16.516 | 25.458 / 29.562 | 8805.5 KiB (3.72x, 73.1% saved) |
