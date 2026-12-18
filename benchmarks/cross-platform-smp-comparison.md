# Cross-Platform Multi-vCPU Hypervisor Comparison: KVM, MSHV, WHP, & HVF

Side-by-side multi-vCPU performance, exit telemetry, split-`pipeline`
attribution, and cold-boot comparison across all four Hyperlight + Unikraft SMP
backends (`1, 2, 4, 8` vCPUs), measured at `devigned/hyperlight-unikraft`
`ada50833`, `devigned/hyperlight` `bc720125`, `devigned/unikraft` `bb908735`,
and `devigned/app-elfloader` `3882accb`:

- **Linux `x86_64` KVM:** [`benchmarks/kvm-smp-report.md`](kvm-smp-report.md)
- **Linux `x86_64` MSHV:** [`benchmarks/mshv-smp-report.md`](mshv-smp-report.md)
- **Windows `x86_64` WHP:** [`benchmarks/windows-whp-smp-report.md`](windows-whp-smp-report.md)
- **macOS `aarch64` HVF:** [`benchmarks/macos-hvf-smp-report.md`](macos-hvf-smp-report.md)

## 1. Testbed & Capability Matrix

All three `x86_64` hypervisors (`Linux KVM`, `Linux MSHV`, and `Windows WHP`)
were measured on the exact same cloud hardware SKU (`Azure Standard_D8ds_v5`,
`4` physical cores / `8` SMT hardware threads, `INTEL(R) XEON(R) PLATINUM
8573C`), executing the identical Unikraft SMP `elfloader` (`f41b929b…`,
`1,060,824` B) and static-PIE `x86_64` guest machine code (`79c844be…`,
`61,992` B). `macOS HVF` was measured natively on `Apple M1 Max` (`10` physical
cores: `8` performance + `2` efficiency, no SMT) executing the `aarch64` build
of the same `#![no_std]` guest source (`6d4652eb…`, `60,192` B) on `elfloader`
`1a687664…` (`1,229,464` B).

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
| **2-VM `PausedMachine` Move** | Supported (`24.001–28.130 ms` p50) | Not supported (`--suite move` refused) | Not supported (`--suite move` refused) | Not supported (`1` VM/process limit) |
| **Output Digest Parity** | `28/28` + `15/15` exact (`0` `-EIO`) | `28/28` + `15/15` exact (`0` `-EIO`) | `28/28` + `15/15` exact (`0` `-EIO`) | `28/28` + `15/15` exact (`0` `-EIO`) |

---

## 2. Key Architectural Findings

1. **Identical Silicon Compute Parity (`compute` & `skew`):** On `1, 2, 4` vCPUs
   (one thread per physical Xeon core), Linux KVM (`101.580 / 52.103 / 26.208 ms`,
   `3.88x` at `4`v) and Linux MSHV (`98.487 / 51.530 / 26.010 ms`, `3.78x` at
   `4`v) track within `0.8–3.1%` of each other, scaling across `8` SMT threads
   to `6.13x` (`2,601.66 Mops/s`) on KVM and `5.81x` (`2,540.78 Mops/s`) on MSHV,
   and `6.51x` (`2,813.12 Mops/s`) / `6.42x` (`2,798.58 Mops/s`) on `skew`.
   Windows WHP reaches `5.81x` (`2,471.09 Mops/s`) on `skew` and `3.00x` (`4`v)
   on `compute`, while `Apple M1 Max` (`8` performance cores) reaches `6.21x`
   (`2,952.88 Mops/s`) on `compute` and `6.94x` (`3,278.95 Mops/s`) on `skew`.
   Cooperative work stealing balances `skew` to `50% / 26% / 13%` hottest-vCPU
   share across all four hypervisors.
2. **Zero-Lock Syscall-Exit Signal Fast Path & Spinlock Pipe I/O (`pipeline`, `pipeline-exec`, `pipeline-pipe`):**
   Decomposing `pipeline` into `pipeline-exec` (`48` `vfork + execve + exit`
   cycles, zero pipe I/O) and `pipeline-pipe` (`16` persistent 3-stage `32 KiB`
   pipe streams, zero `vfork`/`execve`) revealed that `86.7%–96.8%` of prior
   `8`-vCPU latency came from `192` global signal/tid spinlocks per syscall in
   `deliver.c` plus shared `uk_rwlock` / unconditional `POLLOUT` wakeups in
   `pipe.c`. Eliding syscall-exit signal locks when `(sigqueue.pending & ~mask)
   == 0`, serializing pipe rings with spinlocks and edge-gated `POLLOUT`, and
   using ticket FIFO `uk_smp_lock` on `x86_64` speeds up `8`-vCPU `pipeline`
   relative to `7bbbcc7c` by **`25.08x` on macOS HVF** (`146.689 -> 5.850 ms`;
   `4`v `49.288 -> 2.879 ms` **`17.12x`**, `5,074.21 pipelines/s`, `1.45x`
   positive scaling), **`13.43x` on Linux KVM** (`155.982 -> 11.614 ms`, host
   CPU `-94.1%`, `KVM Exits` `-53.3%`), **`8.26x` on Linux MSHV** (`150.299 ->
   18.202 ms`, host CPU `-90.4%`), and **`3.37x` on Windows WHP** (`160.645 ->
   47.663 ms`). On `pipeline-pipe`, `8`-vCPU latency drops **`78.77x` on HVF**
   (`117.620 -> 1.493 ms`, `1.67x` scaling) and **`65.13x` on KVM** (`129.541 ->
   1.989 ms`, `8,020.77 pipelines/s`, `1.48x` scaling; MSHV reaches `2.251 ms` /
   `6,983.00 pipelines/s` / `1.31x` at `4`v).
3. **Immediate SMP `hl_async_enqueue`, Busy-BSP `0xf4` Drain, & Concurrent UDP Reactor (`hostio` & `net`):**
   Flushing `G2H` virtqueue submissions immediately under SMP, draining
   completions on busy-BSP syscall exits, and polling UDP sockets concurrently
   deliver **positive multi-vCPU scaling all the way to `8` vCPUs**:
   - **`hostio`:** `macOS HVF` scales `1.81x / 2.38x / 2.20x` (`33,084.38 ops/s`
     / `516.94 MiB/s` at `4`v; `30,524.64 ops/s` at `8`v, `2.62x` faster than
     `7bbbcc7c`), `Linux KVM` scales `1.23x / 1.58x / 1.48x` (`19,295.80 ops/s`
     / `301.50 MiB/s` at `4`v; `18,097.60 ops/s` at `8`v, `2.33x` faster),
     `Linux MSHV` scales `1.20x / 1.57x / 1.51x` (`10,777.02 ops/s` at `4`v;
     `10,373.28 ops/s` at `8`v, `Host Steps = 8 / 8 / 9`), and `Windows WHP`
     drops `Host Steps` to `16 / 9 / 12 / 8` (`26.366 ms` at `8`v, `1.18x` faster).
   - **`net`:** `Linux KVM` scales `2.46x / 2.89x / 2.50x` (`31,821.67 dgrams/s`
     / `62.15 MiB/s` at `4`v; `27,602.40 dgrams/s` at `8`v — `2.65x` faster than
     `7bbbcc7c`, `Host Steps = 8 / 8 / 8`), `Linux MSHV` scales `2.03x / 2.68x /
     2.49x` (`19,667.64 dgrams/s` at `4`v; `18,250.73 dgrams/s` at `8`v, `Host
     Steps = 8 / 8 / 9`), `macOS HVF` scales monotonically `1.53x / 2.29x / 2.84x`
     (`16,890.58 dgrams/s` at `8`v, `Host Steps = 9`, `Signal SGIs` `-97.1%`),
     and `Windows WHP` scales monotonically `1.16x / 1.55x / 2.04x` (`8,212.76
     dgrams/s` at `8`v — `2.11x` faster than `7bbbcc7c`, `Host Steps = 9 / 8 / 9`).
4. **Quiescent Step Cost & Dormant-AP Elision (`idle-step`):** Every backend
   records `8` `VM Exits` across `8` quiescent steps (`1.0` exit/step) and
   elides `8 / 24 / 56` `Dormant AP Epochs` at `2 / 4 / 8` vCPUs:
   `0.008–0.018 ms` (HVF), `0.021–0.030 ms` (KVM), `0.039–0.044 ms` (MSHV), and
   `0.053–0.098 ms` (WHP).
5. **Cold Partition Startup, Stage-2 Pre-Faulting, & Live Move (`idle-step`, `python-boot`, & `move`):**
   On identical Xeon silicon, `2 MiB` THP `SealedKvmSmpInitrd` +
   `KVM_PRE_FAULT_MEMORY` holds KVM `2, 4, 8`-vCPU `python-boot` `pf_fixed`
   Stage-2 EPT faults to `5,786 / 5,975 / 7,935` across `5` cold boots
   (`~1,157–1,587` faults/boot), keeping **Linux KVM (`283.63–298.50 ms`) within
   `1.04x–1.08x` of Linux MSHV (`270.83–275.33 ms`)** on `68.1 MiB` SMP CPython
   cold boot while holding `32 MiB` `move` in-place live move p50 to
   `24.001–28.130 ms` (`15.728–17.842 ms` cold restore). `Windows WHP` boots
   native `idle-step` VMs in `66.97–74.78 ms` and `1`v `python-boot` in
   `289.53 ms` (`min` `286.13–450.20 ms` across `1–8`v; multi-VP p50 reflects
   concurrent Windows Defender scanning on temporary CPIO files). `macOS HVF`
   boots native SMP VMs in `2.77–6.54 ms` and `70.3 MiB` `arm64` CPython in
   `112.48–135.68 ms`.
6. **Type-2 vs. Type-1 Host CPU Accounting:** On Linux (`KVM`, `MSHV`) and macOS
   (`HVF`), `getrusage(RUSAGE_SELF)` bills guest vCPU execution to the host
   process (`~100%` per active vCPU, `654.7%–760.0%` across `8`-vCPU `compute`
   and `skew`). Under Windows Hyper-V (`WHP`), `GetProcessTimes` counts
   `15.625 ms` root-partition ticks and excludes uninterrupted child-partition
   VP time inside `HvCallDispatchVp` (`0.0–5.9%` on `compute`, vs.
   `39.9–185.3%` on `hostio`).

---

## 3. Side-by-Side 28-Cell Benchmark Tables

### p50 Wall Latency (ms) & Multi-vCPU Scaling vs. 1 vCPU

| Suite | vCPUs | Linux KVM (`x86_64`) | Linux MSHV (`x86_64`) | Windows WHP (`x86_64`) | macOS HVF (`aarch64`) | Verified Digest |
|---|---:|---:|---:|---:|---:|---|
| `compute` | 1 | 101.580 (1.00x) | 98.487 (1.00x) | 99.733 (1.00x) | 90.497 (1.00x) | `0xefde3c691f226b7d` |
| `compute` | 2 | 52.103 (1.95x) | 51.530 (1.91x) | 60.117 (1.64x) | 47.335 (1.92x) | `0xefde3c691f226b7d` |
| `compute` | 4 | 26.208 (3.88x) | 26.010 (3.78x) | 33.344 (3.00x) | 24.432 (3.72x) | `0xefde3c691f226b7d` |
| `compute` | 8 | 16.569 (6.13x) | 16.925 (5.81x) | 30.360 (2.73x) | 14.362 (6.21x) | `0xefde3c691f226b7d` |
| `skew` | 1 | 217.610 (1.00x) | 216.008 (1.00x) | 220.501 (1.00x) | 198.401 (1.00x) | `0x6af822981da6d9f6` |
| `skew` | 2 | 114.204 (1.90x) | 114.043 (1.89x) | 129.734 (1.70x) | 104.565 (1.90x) | `0x6af822981da6d9f6` |
| `skew` | 4 | 58.289 (3.73x) | 58.571 (3.68x) | 68.537 (3.24x) | 53.716 (3.70x) | `0x6af822981da6d9f6` |
| `skew` | 8 | 33.395 (6.51x) | 33.561 (6.42x) | 37.876 (5.81x) | 28.368 (6.94x) | `0x6af822981da6d9f6` |
| `pipeline` | 1 | 5.727 (1.00x) | 5.635 (1.00x) | 5.478 (1.00x) | 4.529 (1.00x) | `0x80805fbe82324911` |
| `pipeline` | 2 | 10.486 (0.54x) | 12.604 (0.44x) | 32.279 (0.16x) | 3.693 (1.17x) | `0x80805fbe82324911` |
| `pipeline` | 4 | 9.710 (0.59x) | 14.154 (0.40x) | 40.139 (0.13x) | 2.879 (1.45x) | `0x80805fbe82324911` |
| `pipeline` | 8 | 11.614 (0.49x) | 18.202 (0.30x) | 47.663 (0.11x) | 5.850 (0.70x) | `0x80805fbe82324911` |
| `hostio` | 1 | 5.238 (1.00x) | 9.316 (1.00x) | 23.534 (1.00x) | 4.551 (1.00x) | `0x53e7bd1dbb0a6f49` |
| `hostio` | 2 | 4.213 (1.23x) | 7.739 (1.20x) | 24.547 (0.95x) | 2.407 (1.81x) | `0x53e7bd1dbb0a6f49` |
| `hostio` | 4 | 3.256 (1.58x) | 5.712 (1.57x) | 24.701 (0.90x) | 1.800 (2.38x) | `0x53e7bd1dbb0a6f49` |
| `hostio` | 8 | 3.459 (1.48x) | 6.195 (1.51x) | 26.366 (0.82x) | 1.983 (2.20x) | `0x53e7bd1dbb0a6f49` |
| `net` | 1 | 5.853 (1.00x) | 8.441 (1.00x) | 15.140 (1.00x) | 10.661 (1.00x) | `0x6d323ed640f25384` |
| `net` | 2 | 2.378 (2.46x) | 4.107 (2.03x) | 11.781 (1.16x) | 6.958 (1.53x) | `0x6d323ed640f25384` |
| `net` | 4 | 1.764 (2.89x) | 2.845 (2.68x) | 9.758 (1.55x) | 4.646 (2.29x) | `0x6d323ed640f25384` |
| `net` | 8 | 2.015 (2.50x) | 3.061 (2.49x) | 6.941 (2.04x) | 3.830 (2.84x) | `0x6d323ed640f25384` |
| `idle-step` | 1 | 0.021 (1.00x) | 0.039 (1.00x) | 0.091 (1.00x) | 0.008 (1.00x) | `0x600d5afecafe0001` |
| `idle-step` | 2 | 0.028 (0.76x) | 0.043 (1.06x) | 0.098 (0.91x) | 0.015 (0.50x) | `0x600d5afecafe0001` |
| `idle-step` | 4 | 0.029 (0.78x) | 0.043 (1.06x) | 0.053 (1.68x) | 0.017 (0.42x) | `0x600d5afecafe0001` |
| `idle-step` | 8 | 0.030 (0.75x) | 0.044 (1.01x) | 0.096 (0.91x) | 0.018 (0.46x) | `0x600d5afecafe0001` |
| `python-boot` | 1 | 252.469 (1.00x) | 235.791 (1.00x) | 289.529 (1.00x) | 112.479 (1.00x) | `0x000000000000006e` |
| `python-boot` | 2 | 283.634 (0.90x) | 270.833 (0.88x) | 616.393 (0.53x) | 131.530 (0.85x) | `0x000000000000006e` |
| `python-boot` | 4 | 284.210 (0.91x) | 273.225 (0.86x) | 478.606 (0.60x) | 135.677 (0.83x) | `0x000000000000006e` |
| `python-boot` | 8 | 298.497 (0.85x) | 275.333 (0.86x) | 430.127 (0.63x) | 134.490 (0.83x) | `0x000000000000006e` |

### Aggregate Throughput Across Platforms

| Suite | vCPUs | Unit | Linux KVM (`x86_64`) | Linux MSHV (`x86_64`) | Windows WHP (`x86_64`) | macOS HVF (`aarch64`) |
|---|---:|---|---:|---:|---:|---:|
| `compute` | 1 | `Mops/s` | 424.42 | 437.39 | 432.45 | 475.23 |
| `compute` | 2 | `Mops/s` | 828.40 | 837.54 | 710.71 | 910.44 |
| `compute` | 4 | `Mops/s` | 1645.06 | 1654.49 | 1296.65 | 1768.35 |
| `compute` | 8 | `Mops/s` | 2601.66 | 2540.78 | 1180.46 | 2952.88 |
| `skew` | 1 | `Mops/s` | 432.17 | 435.86 | 425.14 | 472.62 |
| `skew` | 2 | `Mops/s` | 823.19 | 824.23 | 721.19 | 899.89 |
| `skew` | 4 | `Mops/s` | 1613.31 | 1605.87 | 1375.82 | 1747.80 |
| `skew` | 8 | `Mops/s` | 2813.12 | 2798.58 | 2471.09 | 3278.95 |
| `pipeline` | 1 | `pipelines/s` | 2782.45 | 2835.06 | 2919.95 | 3500.42 |
| `pipeline` | 2 | `pipelines/s` | 1509.93 | 1247.92 | 476.38 | 4083.31 |
| `pipeline` | 4 | `pipelines/s` | 1645.74 | 1122.20 | 383.65 | 5074.21 |
| `pipeline` | 8 | `pipelines/s` | 1372.09 | 846.14 | 316.19 | 2435.64 |
| `hostio` | 1 | `ops/s` | 12216.12 | 6850.51 | 2748.35 | 13900.88 |
| `hostio` | 2 | `ops/s` | 15061.78 | 8239.34 | 2616.25 | 25116.40 |
| `hostio` | 4 | `ops/s` | 19295.80 | 10777.02 | 2479.56 | 33084.38 |
| `hostio` | 8 | `ops/s` | 18097.60 | 10373.28 | 2248.91 | 30524.64 |
| `net` | 1 | `dgrams/s` | 11021.20 | 7329.02 | 4023.90 | 5947.51 |
| `net` | 2 | `dgrams/s` | 27081.64 | 14892.50 | 4651.59 | 9094.62 |
| `net` | 4 | `dgrams/s` | 31821.67 | 19667.64 | 6226.66 | 13629.16 |
| `net` | 8 | `dgrams/s` | 27602.40 | 18250.73 | 8212.76 | 16890.58 |
| `idle-step` | 1 | `steps/s` | 40702.11 | 20919.46 | 10728.17 | 112084.06 |
| `idle-step` | 2 | `steps/s` | 30994.06 | 22202.86 | 9726.44 | 56222.42 |
| `idle-step` | 4 | `steps/s` | 31825.72 | 22218.15 | 18046.47 | 46955.25 |
| `idle-step` | 8 | `steps/s` | 30634.67 | 21171.81 | 9719.35 | 51626.89 |
| `python-boot` | 1 | `boots/s` | 3.78 | 4.18 | 2.72 | 8.78 |
| `python-boot` | 2 | `boots/s` | 3.40 | 3.66 | 1.43 | 7.43 |
| `python-boot` | 4 | `boots/s` | 3.42 | 3.61 | 1.63 | 7.27 |
| `python-boot` | 8 | `boots/s` | 3.20 | 3.57 | 1.70 | 7.28 |

### Cold-Boot Startup Latency (ms)

| Suite | vCPUs | Linux KVM (`x86_64`) | Linux MSHV (`x86_64`) | Windows WHP (`x86_64`) | macOS HVF (`aarch64`) |
|---|---:|---:|---:|---:|---:|
| `idle-step` | 1 | 10.46 | 9.49 | 66.97 | 2.77 |
| `idle-step` | 2 | 25.32 | 11.45 | 69.95 | 6.06 |
| `idle-step` | 4 | 29.72 | 12.46 | 69.84 | 5.74 |
| `idle-step` | 8 | 39.60 | 14.83 | 74.78 | 6.54 |
| `python-boot` | 1 | 252.47 | 235.79 | 289.53 | 112.48 |
| `python-boot` | 2 | 283.63 | 270.83 | 616.39 | 131.53 |
| `python-boot` | 4 | 284.21 | 273.23 | 478.61 | 135.68 |
| `python-boot` | 8 | 298.50 | 275.33 | 430.13 | 134.49 |

### Per-Port SMP Telemetry (`VM Exits / SendIpi / Dormant AP Epochs`)

| Suite | vCPUs | Linux KVM (`x86_64`) | Linux MSHV (`x86_64`) | Windows WHP (`x86_64`) | macOS HVF (`aarch64`) |
|---|---:|---:|---:|---:|---:|
| `compute` | 2 | 47 / 24 / 0 | 71 / 39 / 0 | 65 / 36 / 0 | 32 / 16 / 0 |
| `compute` | 4 | 157 / 80 / 0 | 137 / 72 / 0 | 132 / 68 / 0 | 123 / 64 / 0 |
| `compute` | 8 | 266 / 140 / 0 | 310 / 160 / 0 | 315 / 162 / 0 | 183 / 97 / 0 |
| `skew` | 2 | 133 / 93 / 0 | 113 / 81 / 0 | 138 / 93 / 0 | 91 / 55 / 0 |
| `skew` | 4 | 282 / 197 / 0 | 289 / 197 / 0 | 284 / 192 / 0 | 146 / 77 / 0 |
| `skew` | 8 | 519 / 361 / 0 | 518 / 360 / 0 | 632 / 467 / 0 | 245 / 138 / 0 |
| `pipeline` | 2 | 1700 / 1441 / 0 | 1411 / 1200 / 0 | 1581 / 1318 / 0 | 630 / 406 / 0 |
| `pipeline` | 4 | 2056 / 1674 / 0 | 2283 / 1753 / 0 | 2306 / 1773 / 0 | 577 / 308 / 0 |
| `pipeline` | 8 | 5212 / 3351 / 0 | 5629 / 3435 / 0 | 5410 / 3253 / 0 | 3688 / 2031 / 0 |
| `hostio` | 2 | 1883 / 227 / 11 | 1884 / 281 / 8 | 1904 / 250 / 9 | 1641 / 59 / 16 |
| `hostio` | 4 | 2251 / 417 / 45 | 2260 / 425 / 21 | 2458 / 509 / 32 | 1947 / 237 / 48 |
| `hostio` | 8 | 2747 / 702 / 107 | 2813 / 755 / 60 | 2824 / 725 / 53 | 2390 / 525 / 112 |
| `net` | 2 | 1266 / 45 / 0 | 1241 / 28 / 0 | 1372 / 43 / 0 | 4798 / 696 / 0 |
| `net` | 4 | 1672 / 137 / 0 | 1485 / 72 / 0 | 1507 / 75 / 0 | 4052 / 722 / 1 |
| `net` | 8 | 1891 / 243 / 0 | 1795 / 224 / 7 | 1493 / 103 / 7 | 3525 / 647 / 6 |
| `idle-step` | 2 | 8 / 0 / 8 | 8 / 0 / 8 | 8 / 0 / 8 | 8 / 0 / 8 |
| `idle-step` | 4 | 8 / 0 / 24 | 8 / 0 / 24 | 8 / 0 / 24 | 8 / 0 / 24 |
| `idle-step` | 8 | 8 / 0 / 56 | 8 / 0 / 56 | 8 / 0 / 56 | 8 / 0 / 56 |
| `python-boot` | 2 | 255 / 79 / 0 | 273 / 86 / 0 | 292 / 93 / 0 | 254 / 79 / 0 |
| `python-boot` | 4 | 312 / 92 / 0 | 322 / 101 / 0 | 322 / 97 / 0 | 287 / 86 / 0 |
| `python-boot` | 8 | 351 / 92 / 20 | 369 / 105 / 20 | 339 / 85 / 20 | 324 / 84 / 20 |

### Host Process CPU Time (`User + Sys`) & `% of Wall`

*(Note: Linux `getrusage` and macOS `getrusage` include guest vCPU runtime; Windows `GetProcessTimes` counts root-partition ticks only, excluding uninterrupted Hyper-V child-VP execution.)*

| Suite | vCPUs | Linux KVM (`x86_64`) | Linux MSHV (`x86_64`) | Windows WHP (`x86_64`) | macOS HVF (`aarch64`) |
|---|---:|---:|---:|---:|---:|
| `compute` | 1 | 813.71 ms (100.0%) | 789.52 ms (100.0%) | 0.00 ms (0.0%) | 725.32 ms (99.8%) |
| `compute` | 2 | 813.62 ms (195.2%) | 802.61 ms (194.7%) | 15.62 ms (3.2%) | 736.60 ms (194.2%) |
| `compute` | 4 | 806.76 ms (384.4%) | 800.79 ms (383.8%) | 15.62 ms (5.9%) | 746.42 ms (382.3%) |
| `compute` | 8 | 904.11 ms (681.3%) | 912.55 ms (671.6%) | 15.62 ms (5.3%) | 765.53 ms (654.7%) |
| `skew` | 1 | 1741.47 ms (100.0%) | 1726.77 ms (100.0%) | 0.00 ms (0.0%) | 1587.93 ms (99.7%) |
| `skew` | 2 | 1750.00 ms (191.4%) | 1747.45 ms (191.4%) | 15.62 ms (1.5%) | 1594.70 ms (190.7%) |
| `skew` | 4 | 1762.85 ms (377.9%) | 1763.04 ms (376.2%) | 0.00 ms (0.0%) | 1618.16 ms (375.8%) |
| `skew` | 8 | 2033.09 ms (760.0%) | 2038.63 ms (758.1%) | 46.88 ms (15.4%) | 1668.38 ms (726.9%) |
| `pipeline` | 1 | 46.23 ms (100.5%) | 45.30 ms (100.3%) | 0.00 ms (0.0%) | 36.52 ms (99.9%) |
| `pipeline` | 2 | 161.81 ms (190.9%) | 196.85 ms (191.9%) | 78.12 ms (29.1%) | 52.40 ms (167.1%) |
| `pipeline` | 4 | 275.80 ms (354.6%) | 398.02 ms (349.0%) | 93.75 ms (28.1%) | 76.70 ms (304.1%) |
| `pipeline` | 8 | 547.28 ms (586.6%) | 836.70 ms (553.1%) | 296.88 ms (73.3%) | 270.64 ms (515.0%) |
| `hostio` | 1 | 42.10 ms (100.5%) | 74.87 ms (100.2%) | 109.38 ms (58.7%) | 35.18 ms (95.5%) |
| `hostio` | 2 | 63.18 ms (185.9%) | 108.47 ms (174.6%) | 78.12 ms (39.9%) | 37.88 ms (185.8%) |
| `hostio` | 4 | 75.43 ms (284.3%) | 129.20 ms (272.0%) | 250.00 ms (121.1%) | 46.54 ms (300.8%) |
| `hostio` | 8 | 114.91 ms (406.2%) | 185.41 ms (375.6%) | 421.88 ms (185.3%) | 67.12 ms (400.2%) |
| `net` | 1 | 57.55 ms (123.9%) | 82.32 ms (117.8%) | 93.75 ms (73.7%) | 76.73 ms (89.1%) |
| `net` | 2 | 39.81 ms (210.6%) | 65.93 ms (191.8%) | 15.62 ms (14.2%) | 85.15 ms (151.3%) |
| `net` | 4 | 56.18 ms (349.2%) | 84.95 ms (326.3%) | 62.50 ms (76.0%) | 94.72 ms (252.2%) |
| `net` | 8 | 84.81 ms (457.2%) | 112.04 ms (399.4%) | 31.25 ms (50.1%) | 98.72 ms (325.7%) |
| `idle-step` | 1 | 0.34 ms (172.0%) | 0.47 ms (122.1%) | 0.00 ms (0.0%) | 0.08 ms (107.9%) |
| `idle-step` | 2 | 0.45 ms (174.3%) | 0.46 ms (128.5%) | 0.00 ms (0.0%) | 0.15 ms (106.1%) |
| `idle-step` | 4 | 0.52 ms (205.7%) | 0.47 ms (129.7%) | 0.00 ms (0.0%) | 0.19 ms (110.3%) |
| `idle-step` | 8 | 0.60 ms (230.9%) | 0.51 ms (135.0%) | 0.00 ms (0.0%) | 0.17 ms (109.1%) |
| `python-boot` | 1 | 1278.38 ms (96.6%) | 1197.05 ms (100.0%) | 796.88 ms (43.3%) | 568.57 ms (99.8%) |
| `python-boot` | 2 | 1431.64 ms (97.3%) | 1371.37 ms (100.4%) | 1203.12 ms (34.4%) | 668.07 ms (99.2%) |
| `python-boot` | 4 | 1440.84 ms (98.5%) | 1394.02 ms (100.7%) | 1046.88 ms (34.1%) | 678.01 ms (98.6%) |
| `python-boot` | 8 | 1553.55 ms (99.4%) | 1412.69 ms (100.9%) | 1109.38 ms (37.8%) | 681.09 ms (99.2%) |

---

## 4. Split-`pipeline` Attribution Across Platforms (`1, 2, 4, 6, 8` vCPUs)

*(Opt-in diagnostic controls isolating `vfork + execve + exit` process lifecycle (`pipeline-exec`) vs. persistent 3-stage `32 KiB` pipe streaming (`pipeline-pipe`) vs. end-to-end `pipeline`; p50 wall latency in ms and scaling vs. `1` vCPU.)*

| Suite | vCPUs | Linux KVM (`x86_64`) | Linux MSHV (`x86_64`) | Windows WHP (`x86_64`) | macOS HVF (`aarch64`) | Verified Digest |
|---|---:|---:|---:|---:|---:|---|
| `pipeline-exec` | 1 | 2.135 (1.00x) | 2.010 (1.00x) | 1.988 (1.00x) | 2.070 (1.00x) | `0xbf7379622a8ac5ed` |
| `pipeline-exec` | 2 | 6.295 (0.34x) | 7.725 (0.26x) | 18.560 (0.11x) | 1.651 (1.28x) | `0xbf7379622a8ac5ed` |
| `pipeline-exec` | 4 | 6.620 (0.32x) | 9.461 (0.21x) | 23.517 (0.08x) | 1.696 (1.19x) | `0xbf7379622a8ac5ed` |
| `pipeline-exec` | 6 | 7.314 (0.29x) | 10.681 (0.19x) | 34.389 (0.06x) | 2.705 (0.79x) | `0xbf7379622a8ac5ed` |
| `pipeline-exec` | 8 | 6.931 (0.24x) | 11.584 (0.17x) | 31.345 (0.06x) | 2.797 (0.73x) | `0xbf7379622a8ac5ed` |
| `pipeline-pipe` | 1 | 2.945 (1.00x) | 3.013 (1.00x) | 3.006 (1.00x) | 2.479 (1.00x) | `0x80805fbe82324911` |
| `pipeline-pipe` | 2 | 2.587 (1.15x) | 2.982 (1.01x) | 5.859 (0.43x) | 1.873 (1.32x) | `0x80805fbe82324911` |
| `pipeline-pipe` | 4 | 1.857 (1.58x) | 2.251 (1.31x) | 6.069 (0.46x) | 1.442 (1.69x) | `0x80805fbe82324911` |
| `pipeline-pipe` | 6 | 1.865 (1.55x) | 2.619 (1.14x) | 13.895 (0.24x) | 1.467 (1.70x) | `0x80805fbe82324911` |
| `pipeline-pipe` | 8 | 1.989 (1.48x) | 2.773 (1.06x) | 21.336 (0.14x) | 1.493 (1.67x) | `0x80805fbe82324911` |
| `pipeline` | 1 | 5.767 (1.00x) | 5.709 (1.00x) | 5.619 (1.00x) | 5.065 (1.00x) | `0x80805fbe82324911` |
| `pipeline` | 2 | 10.529 (0.55x) | 13.513 (0.43x) | 32.278 (0.16x) | 3.970 (1.24x) | `0x80805fbe82324911` |
| `pipeline` | 4 | 10.028 (0.58x) | 14.119 (0.40x) | 31.093 (0.17x) | 3.174 (1.48x) | `0x80805fbe82324911` |
| `pipeline` | 6 | 11.274 (0.51x) | 17.156 (0.34x) | 49.202 (0.10x) | 3.847 (1.30x) | `0x80805fbe82324911` |
| `pipeline` | 8 | 11.627 (0.49x) | 18.960 (0.30x) | 45.351 (0.12x) | 3.915 (1.26x) | `0x80805fbe82324911` |

---

## 5. Linux `x86_64` KVM 1-to-1 `PausedMachine` Live Move Reference

*(Supported on Linux `x86_64` KVM split-irqchip SMP; see [`benchmarks/kvm-smp-report.md`](kvm-smp-report.md) for full lifecycle and sparse-page details.)*

| Suite | vCPUs | Startup (ms) | Capture p50 (ms) | Resume In-Place p50 (ms) | Restore Cold p50 (ms) | Move In-Place p50 / p99 (ms) | Sparse Payload (`32 MiB` Scratch) |
|---|---:|---:|---:|---:|---:|---:|---|
| `move` | 2 | 24.04 | 25.934 | 9.508 | 15.728 | 24.483 / 27.622 | 7601.0 KiB (4.31x, 76.8% saved) |
| `move` | 4 | 28.51 | 25.846 | 10.019 | 16.281 | 24.001 / 26.219 | 8073.1 KiB (4.06x, 75.4% saved) |
| `move` | 8 | 38.91 | 28.682 | 11.761 | 17.842 | 28.130 / 34.219 | 9065.5 KiB (3.61x, 72.3% saved) |
