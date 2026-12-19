# Cross-Platform Multi-vCPU Hypervisor Comparison: KVM, MSHV, WHP, & HVF

Side-by-side multi-vCPU performance, `PausedMachine` v3 live migration, `100 µs`
hot-poll `HostSockRing` TCP telemetry, scoped `2 MiB` THP scaling, and
split-`pipeline` attribution across all four Hyperlight + Unikraft SMP backends
(`1, 2, 4, 8` vCPUs), measured at `devigned/hyperlight-unikraft` `153292cc`,
`devigned/hyperlight` `87f10b19`, `devigned/unikraft` `f432a512`, and
`devigned/app-elfloader` `3882accb`:

- **Linux `x86_64` KVM:** [`benchmarks/kvm-smp-report.md`](kvm-smp-report.md)
- **Linux `x86_64` MSHV:** [`benchmarks/mshv-smp-report.md`](mshv-smp-report.md)
- **Windows `x86_64` WHP:** [`benchmarks/windows-whp-smp-report.md`](windows-whp-smp-report.md)
- **macOS `aarch64` HVF:** [`benchmarks/macos-hvf-smp-report.md`](macos-hvf-smp-report.md)

## 1. Testbed & Capability Matrix

All three `x86_64` hypervisors (`Linux KVM`, `Linux MSHV`, and `Windows WHP`)
were measured on the same cloud hardware SKU (`4` physical cores / `8` SMT
hardware threads, `INTEL(R) XEON(R) PLATINUM 8573C`), executing the identical Unikraft
SMP `elfloader` (`a949bd75…`, `1,114,072` B) and static-PIE
`x86_64` guest machine code (`3ea1cae4…`, `79,416` B).
`macOS HVF` was measured natively on `Apple M1 Max` (`10` physical
cores: `8` performance + `2` efficiency, no SMT) executing the `aarch64` build
of the same `#![no_std]` guest source (`f8a921f1…`, `76,344` B)
on `elfloader` `7c37786b…` (`1,273,176` B).

| Dimension | Linux `x86_64` KVM | Linux `x86_64` MSHV | Windows `x86_64` WHP | macOS `aarch64` HVF |
|---|---|---|---|---|
| **Host OS / Kernel** | Linux `7.0.0-1020-azure` | Azure Linux 3.0 `6.18.58.mshv2-3.azl3` | Windows Server 2025 (`Windows 10.0.26100`) | macOS (`Darwin 27.3.0`) |
| **Hardware / Cores** | Xeon Platinum 8573C (`4C/8T`) | Xeon Platinum 8573C (`4C/8T`) | Xeon Platinum 8573C (`4C/8T`) | Apple M1 Max (`8P+2E`, `10C/10T`) |
| **Cargo Feature** | `--features kvm-smp` | `--features mshv-smp` | `--features whp-smp` | `--features hvf-smp` |
| **Guest Syscall ABI** | CPL0 `syscall` (`MSR_LSTAR`) | CPL0 `syscall` (`MSR_LSTAR`) | CPL0 `syscall` (`MSR_LSTAR`) | EL1 `svc #0` (`VBAR_EL1`) |
| **Cross-vCPU Wake / IPI** | Split-irqchip MSI (`KVM_SIGNAL_MSI`) | In-HV LAPIC (`InterruptRequest`) | Emulated xAPIC (`WHvRequestInterrupt`) | Software SGI + `hv_vcpu_exit` |
| **PV Preemption / TLB Path** | `MSR_KVM_STEAL_TIME` + `KVM_HC_SCHED_YIELD` (`11`) + batched IPI | TLFS `CPUID.0x40000004:EBX` `HvCallNotifyLongSpinWait`; `tb_flush_hypercalls = 0` (`CONFIG_MSHV_ROOT`) | Broadcast shared-PT + batched xAPIC IPI (`defer[512]`) | Broadcast shared-PT + `tlbi vmalle1is` (`0` IPIs) |
| **TCP Stream Transport** | `68 KiB` `HostSockRing` + `100 µs` hot-poll (`SNAPSHOT_CONTRACT = 19`) | `68 KiB` `HostSockRing` + `100 µs` hot-poll (`SNAPSHOT_CONTRACT = 19`) | `68 KiB` `HostSockRing` + `100 µs` hot-poll (`SNAPSHOT_CONTRACT = 19`) | `68 KiB` `HostSockRing` + `100 µs` hot-poll (`SNAPSHOT_CONTRACT = 19`) |
| **SMP Anonymous THP** | `2 MiB` THP (`>= 4 MiB` anon / `MAP_SHARED` / `MADV_HUGEPAGE`) | `2 MiB` THP (`>= 4 MiB` anon / `MAP_SHARED` / `MADV_HUGEPAGE`) | `2 MiB` THP (`>= 4 MiB` anon / `MAP_SHARED` / `MADV_HUGEPAGE`) | `2 MiB` THP (`>= 4 MiB` anon / `MAP_SHARED` / `MADV_HUGEPAGE`) |
| **1-to-1 `PausedMachine` v3** | Supported v3 (`22.855–24.713 ms` p50) | Supported v3 (`16.908–26.396 ms` p50) | Not supported (`--suite move` skipped) | Supported v3 (`8.448–9.489 ms` p50) |
| **Output Digest Parity** | `31/31` + `15/15` + `17/17` exact (`0` `-EIO`) | `31/31` + `15/15` + `17/17` exact (`0` `-EIO`) | `28/28` + `15/15` + `17/17` exact (`0` `-EIO`) | `31/31` + `15/15` + `17/17` exact (`0` `-EIO`) |

---

## 2. Key Architectural Findings

1. **Unified `PausedMachine` v3 Live Move & Cold Restore Across KVM, MSHV, & HVF (`move` & `python-boot`):**
   `153292cc` + `87f10b19` unifies multi-vCPU `PausedMachine` v3
   (`PAUSED_MACHINE_FORMAT_VERSION = 3`, `SNAPSHOT_CONTRACT = 19`) across Linux
   KVM, Linux MSHV (`/dev/mshv`), and macOS Apple Silicon HVF:
   - On `move` (`32 MiB` scratch, `2 / 4 / 8` vCPUs), `Move In-Place` p50 runs
     in **`8.448–9.489 ms` on HVF**,
     **`16.908–26.396 ms` on MSHV**, and
     **`22.855–24.713 ms` on KVM**
     (`71.9%–76.8%` sparse RAM saved across all three backends).
   - On `2, 4, 8`-vCPU CPython 3.12 (`python-boot`), `Restore Cold` completes in
     **`34.010–50.760 ms` on HVF**
     (`2.73x–4.16x` faster than cold boot),
     **`63.453–65.358 ms` on KVM**
     (`4.30x–4.41x` faster), and
     **`65.892–69.078 ms` on MSHV**
     (`4.04x–4.20x` faster),
     saving `78.2%–81.2%` of dense guest RAM.
2. **`100 µs` Hot-Poll `HostSockRing` Engine + `15 µs` `epoll_wait` Spin (`net-tcp-pingpong` & `net-tcp`):**
   Arming a `100 µs` `OFF_HOST_TX_ACTIVE = 1` hot-poll window inside
   `Net::stream_kick` and spinning up to `15 µs` in Unikraft
   `epoll_poll_hostsock` collapses request-response exits relative to `c7f08785`:
   on `2, 4, 8`-vCPU `net-tcp-pingpong`, `VirtqNotify` drops
   **`-7.3%` to `-61.5%` on KVM**,
   **`-18.1%` to `-31.8%` on HVF**,
   **`-4.9%` to `-29.3%` on MSHV**
   (`Host Steps` `-46.6%` to `-63.1%`,
   `1.05x–1.20x` faster), and **`-3.7%` to `-10.6%` on WHP**
   (`Host Steps` `-34.4%` to `-62.5%`,
   `1.11x–1.23x` faster across `1–4`v).
3. **TLFS `HvCallNotifyLongSpinWait` Threshold on Linux MSHV & Broadcast Shared-PT Shootdowns (`pipeline`):**
   - **Linux MSHV (`CONFIG_MSHV_ROOT`):** Honoring `CPUID.0x4000_0004:EBX`
     before issuing `HvCallNotifyLongSpinWait` (`0x10008`) (while keeping
     `tb_flush_hypercalls = 0` so parked `ApPool` VPs never block `MSHV_RUN_VP`)
     speeds up `2, 4, 8`-vCPU `pipeline` vs. `c7f08785` by
     **`1.19x / 1.59x / 1.09x`**
     (`16.124 / 18.782 / 25.806 ms`,
     `4`v host CPU `-38.9%`)
     and `4`v `pipeline-exec` by **`1.58x`**
     (`23.671 -> 15.026 ms`).
   - **Shared-PT Shootdowns (`f432a512`):** Broadcasting TLB shootdowns across
     all online CPUs when unmapping shared page tables during `vfork`/`execve`
     teardown preserves `pipeline-pipe` streaming (`1.470–2.126 ms`
     on HVF, `1.799–2.366 ms`
     on KVM, `2.280–2.931 ms`
     on MSHV, and `2.32x` faster at `8`v WHP) while adding explicit `pipeline-exec`
     shootdown exits on KVM, WHP, and `8`v HVF.
4. **Scoped `2 MiB` THP, Compute, `hostio`, & UDP `net` Scaling:**
   `64 MiB` `mem` reaches `51265.79 MiB/s` on HVF (`4`v),
   `42662.63 MiB/s` on KVM (`4`v), `29293.90 MiB/s`
   on MSHV (`4`v, `1.17x` faster at `2`v vs. `c7f08785`),
   and `13261.29 MiB/s` on WHP (`2`v). UDP `net` peaks at
   `30235.69 dgrams/s` (`2.42x`) on KVM,
   `20741.73 dgrams/s` (`2.61x`, `1.40x` vs. `c7f08785`) on HVF,
   `19682.40 dgrams/s` (`2.83x`) on MSHV, and
   `6076.50 dgrams/s` (`1.54x`) on WHP.
5. **Quiescent Step Cost, Cold Boot, & Host CPU Accounting:**
   `idle-step` runs in `0.008–0.022 ms` (HVF),
   `0.020–0.030 ms` (KVM),
   `0.040–0.046 ms` (MSHV), and
   `0.050–0.094 ms` (WHP), with
   native VM startup of `2.70–14.63 ms` (HVF),
   `9.56–16.06 ms` (MSHV),
   `9.33–36.99 ms` (KVM), and
   `64.06–73.10 ms` (WHP).
   On Linux (`KVM`, `MSHV`) and macOS (`HVF`), `getrusage(RUSAGE_SELF)` bills
   guest vCPU execution to the host process (`622.5–760.0%`
   across `8`-vCPU `compute` and `skew`), whereas Windows `GetProcessTimes`
   counts root-partition ticks only (`0.0%` on `compute`).

---

## 3. Side-by-Side 28-Cell Benchmark Tables

### p50 Wall Latency (ms) & Multi-vCPU Scaling vs. 1 vCPU

| Suite | vCPUs | Linux KVM (`x86_64`) | Linux MSHV (`x86_64`) | Windows WHP (`x86_64`) | macOS HVF (`aarch64`) | Verified Digest |
|---|---:|---:|---:|---:|---:|---|
| `compute` | 1 | 98.094 (1.00x) | 100.305 (1.00x) | 97.828 (1.00x) | 92.203 (1.00x) | `0xefde3c691f226b7d` |
| `compute` | 2 | 50.675 (1.94x) | 51.995 (1.92x) | 58.825 (1.69x) | 47.482 (1.95x) | `0xefde3c691f226b7d` |
| `compute` | 4 | 25.514 (3.84x) | 26.673 (3.66x) | 30.611 (3.22x) | 24.812 (3.76x) | `0xefde3c691f226b7d` |
| `compute` | 8 | 16.685 (5.87x) | 17.825 (5.32x) | 54.334 (1.51x) | 15.520 (5.99x) | `0xefde3c691f226b7d` |
| `skew` | 1 | 210.907 (1.00x) | 217.485 (1.00x) | 212.207 (1.00x) | 201.372 (1.00x) | `0x6af822981da6d9f6` |
| `skew` | 2 | 110.487 (1.91x) | 114.566 (1.90x) | 129.120 (1.64x) | 106.649 (1.92x) | `0x6af822981da6d9f6` |
| `skew` | 4 | 56.506 (3.74x) | 58.559 (3.71x) | 66.328 (3.16x) | 54.762 (3.77x) | `0x6af822981da6d9f6` |
| `skew` | 8 | 32.345 (6.50x) | 33.824 (6.43x) | 35.807 (5.76x) | 32.956 (6.13x) | `0x6af822981da6d9f6` |
| `pipeline` | 1 | 5.652 (1.00x) | 5.812 (1.00x) | 5.611 (1.00x) | 4.904 (1.00x) | `0x80805fbe82324911` |
| `pipeline` | 2 | 11.697 (0.48x) | 16.124 (0.36x) | 36.359 (0.15x) | 3.942 (1.20x) | `0x80805fbe82324911` |
| `pipeline` | 4 | 10.993 (0.51x) | 18.782 (0.31x) | 46.882 (0.12x) | 4.037 (1.24x) | `0x80805fbe82324911` |
| `pipeline` | 8 | 13.330 (0.42x) | 25.806 (0.22x) | 65.996 (0.03x) | 6.245 (0.68x) | `0x80805fbe82324911` |
| `hostio` | 1 | 5.033 (1.00x) | 9.409 (1.00x) | 22.176 (1.00x) | 4.137 (1.00x) | `0x53e7bd1dbb0a6f49` |
| `hostio` | 2 | 4.351 (1.15x) | 7.986 (1.18x) | 21.652 (1.01x) | 2.426 (1.57x) | `0x53e7bd1dbb0a6f49` |
| `hostio` | 4 | 3.274 (1.48x) | 6.682 (1.41x) | 23.474 (0.87x) | 1.825 (2.11x) | `0x53e7bd1dbb0a6f49` |
| `hostio` | 8 | 3.482 (1.42x) | 6.310 (1.47x) | 21.321 (1.01x) | 2.058 (1.96x) | `0x53e7bd1dbb0a6f49` |
| `net` | 1 | 4.904 (1.00x) | 9.137 (1.00x) | 15.434 (1.00x) | 7.374 (1.00x) | `0x6d323ed640f25384` |
| `net` | 2 | 2.114 (2.28x) | 3.775 (2.40x) | 12.585 (1.23x) | 5.515 (1.45x) | `0x6d323ed640f25384` |
| `net` | 4 | 1.857 (2.42x) | 2.844 (2.83x) | 9.923 (1.54x) | 3.728 (2.10x) | `0x6d323ed640f25384` |
| `net` | 8 | 2.398 (2.01x) | 4.269 (2.02x) | 11.970 (1.25x) | 3.081 (2.61x) | `0x6d323ed640f25384` |
| `idle-step` | 1 | 0.020 (1.00x) | 0.040 (1.00x) | 0.086 (1.00x) | 0.008 (1.00x) | `0x600d5afecafe0001` |
| `idle-step` | 2 | 0.027 (0.81x) | 0.045 (0.79x) | 0.050 (1.99x) | 0.016 (0.47x) | `0x600d5afecafe0001` |
| `idle-step` | 4 | 0.028 (0.74x) | 0.044 (0.90x) | 0.094 (1.08x) | 0.018 (0.40x) | `0x600d5afecafe0001` |
| `idle-step` | 8 | 0.030 (0.68x) | 0.046 (0.72x) | 0.054 (1.84x) | 0.022 (0.35x) | `0x600d5afecafe0001` |
| `python-boot` | 1 | 249.680 (1.00x) | 242.191 (1.00x) | 276.312 (1.00x) | 110.435 (1.00x) | `0x000000000000006e` |
| `python-boot` | 2 | 274.768 (0.92x) | 277.468 (0.89x) | 333.925 (0.86x) | 141.555 (0.69x) | `0x000000000000006e` |
| `python-boot` | 4 | 280.631 (0.89x) | 276.554 (0.90x) | 330.612 (0.88x) | 142.307 (0.76x) | `0x000000000000006e` |
| `python-boot` | 8 | 281.185 (0.88x) | 278.818 (0.88x) | 341.846 (0.84x) | 138.666 (0.78x) | `0x000000000000006e` |

### Aggregate Throughput Across Platforms

| Suite | vCPUs | Unit | Linux KVM (`x86_64`) | Linux MSHV (`x86_64`) | Windows WHP (`x86_64`) | macOS HVF (`aarch64`) |
|---|---:|---|---:|---:|---:|---:|
| `compute` | 1 | `Mops/s` | 438.58 | 430.49 | 437.49 | 463.07 |
| `compute` | 2 | `Mops/s` | 851.85 | 827.67 | 738.57 | 901.94 |
| `compute` | 4 | `Mops/s` | 1686.06 | 1576.43 | 1409.77 | 1741.46 |
| `compute` | 8 | `Mops/s` | 2575.62 | 2288.40 | 661.49 | 2771.82 |
| `skew` | 1 | `Mops/s` | 445.24 | 432.71 | 443.15 | 454.70 |
| `skew` | 2 | `Mops/s` | 850.22 | 821.40 | 728.03 | 873.04 |
| `skew` | 4 | `Mops/s` | 1664.60 | 1605.74 | 1399.41 | 1713.84 |
| `skew` | 8 | `Mops/s` | 2896.17 | 2780.48 | 2551.56 | 2788.37 |
| `pipeline` | 1 | `pipelines/s` | 2821.10 | 2745.16 | 2794.72 | 3259.90 |
| `pipeline` | 2 | `pipelines/s` | 1358.78 | 992.78 | 417.98 | 3907.68 |
| `pipeline` | 4 | `pipelines/s` | 1446.69 | 847.70 | 328.19 | 4028.29 |
| `pipeline` | 8 | `pipelines/s` | 1193.23 | 607.27 | 71.86 | 2216.99 |
| `hostio` | 1 | `ops/s` | 12694.26 | 6796.71 | 2865.76 | 15191.38 |
| `hostio` | 2 | `ops/s` | 14559.85 | 8021.58 | 2895.74 | 23799.98 |
| `hostio` | 4 | `ops/s` | 18732.12 | 9603.55 | 2483.62 | 32079.78 |
| `hostio` | 8 | `ops/s` | 18075.36 | 9989.17 | 2903.40 | 29815.69 |
| `net` | 1 | `dgrams/s` | 12519.49 | 6961.35 | 3942.45 | 7939.11 |
| `net` | 2 | `dgrams/s` | 28526.21 | 16708.40 | 4831.12 | 11520.84 |
| `net` | 4 | `dgrams/s` | 30235.69 | 19682.40 | 6076.50 | 16635.75 |
| `net` | 8 | `dgrams/s` | 25110.98 | 14045.62 | 4924.39 | 20741.73 |
| `idle-step` | 1 | `steps/s` | 41291.39 | 23790.83 | 9614.23 | 114695.34 |
| `idle-step` | 2 | `steps/s` | 33618.95 | 18783.22 | 19166.27 | 53736.36 |
| `idle-step` | 4 | `steps/s` | 30713.71 | 21507.92 | 10335.92 | 45660.02 |
| `idle-step` | 8 | `steps/s` | 27885.64 | 17198.24 | 17663.94 | 40025.02 |
| `python-boot` | 1 | `boots/s` | 3.82 | 4.00 | 2.88 | 8.99 |
| `python-boot` | 2 | `boots/s` | 3.51 | 3.58 | 2.49 | 6.25 |
| `python-boot` | 4 | `boots/s` | 3.40 | 3.58 | 2.53 | 6.80 |
| `python-boot` | 8 | `boots/s` | 3.37 | 3.51 | 2.42 | 7.00 |

### Cold-Boot Startup Latency (ms)

| Suite | vCPUs | Linux KVM (`x86_64`) | Linux MSHV (`x86_64`) | Windows WHP (`x86_64`) | macOS HVF (`aarch64`) |
|---|---:|---:|---:|---:|---:|
| `idle-step` | 1 | 9.33 | 9.56 | 64.06 | 2.70 |
| `idle-step` | 2 | 22.95 | 12.63 | 68.39 | 14.63 |
| `idle-step` | 4 | 27.12 | 14.02 | 71.72 | 9.99 |
| `idle-step` | 8 | 36.99 | 16.06 | 73.10 | 6.95 |
| `python-boot` | 1 | 249.68 | 242.19 | 276.31 | 110.44 |
| `python-boot` | 2 | 274.77 | 277.47 | 333.92 | 141.56 |
| `python-boot` | 4 | 280.63 | 276.55 | 330.61 | 142.31 |
| `python-boot` | 8 | 281.18 | 278.82 | 341.85 | 138.67 |

### Per-Port SMP Telemetry (`VM Exits / SendIpi / Dormant AP Epochs`)

| Suite | vCPUs | Linux KVM (`x86_64`) | Linux MSHV (`x86_64`) | Windows WHP (`x86_64`) | macOS HVF (`aarch64`) |
|---|---:|---:|---:|---:|---:|
| `compute` | 2 | 48 / 24 / 0 | 78 / 40 / 0 | 68 / 37 / 0 | 41 / 20 / 0 |
| `compute` | 4 | 152 / 78 / 0 | 146 / 79 / 0 | 147 / 71 / 0 | 117 / 63 / 0 |
| `compute` | 8 | 275 / 143 / 0 | 301 / 159 / 0 | 307 / 157 / 0 | 167 / 92 / 0 |
| `skew` | 2 | 133 / 93 / 0 | 125 / 87 / 0 | 134 / 90 / 0 | 97 / 47 / 0 |
| `skew` | 4 | 285 / 197 / 0 | 266 / 185 / 0 | 284 / 194 / 0 | 133 / 68 / 0 |
| `skew` | 8 | 518 / 361 / 0 | 506 / 352 / 0 | 581 / 397 / 0 | 305 / 203 / 0 |
| `pipeline` | 2 | 2346 / 2120 / 0 | 1851 / 1643 / 0 | 2183 / 1928 / 0 | 512 / 253 / 0 |
| `pipeline` | 4 | 2779 / 2345 / 0 | 2885 / 2364 / 0 | 2884 / 2323 / 0 | 602 / 303 / 0 |
| `pipeline` | 8 | 6246 / 4178 / 0 | 6470 / 4115 / 0 | 6753 / 4163 / 0 | 3880 / 2168 / 0 |
| `hostio` | 2 | 2037 / 328 / 10 | 2010 / 343 / 7 | 1895 / 244 / 10 | 1678 / 83 / 16 |
| `hostio` | 4 | 2249 / 419 / 44 | 2366 / 469 / 20 | 2446 / 511 / 35 | 1970 / 245 / 48 |
| `hostio` | 8 | 2796 / 745 / 99 | 2741 / 698 / 51 | 2807 / 727 / 54 | 2474 / 559 / 112 |
| `net` | 2 | 1252 / 23 / 0 | 1154 / 11 / 0 | 1323 / 26 / 0 | 4522 / 343 / 48 |
| `net` | 4 | 1518 / 66 / 0 | 1371 / 47 / 0 | 1373 / 44 / 0 | 3676 / 446 / 147 |
| `net` | 8 | 1810 / 171 / 0 | 1775 / 160 / 0 | 1540 / 106 / 0 | 3357 / 507 / 293 |
| `idle-step` | 2 | 8 / 0 / 8 | 8 / 0 / 8 | 8 / 0 / 8 | 8 / 0 / 8 |
| `idle-step` | 4 | 8 / 0 / 24 | 8 / 0 / 24 | 8 / 0 / 24 | 8 / 0 / 24 |
| `idle-step` | 8 | 8 / 0 / 56 | 8 / 0 / 56 | 8 / 0 / 56 | 8 / 0 / 56 |
| `python-boot` | 2 | 268 / 84 / 0 | 279 / 91 / 0 | 286 / 92 / 0 | 233 / 57 / 0 |
| `python-boot` | 4 | 317 / 96 / 0 | 305 / 93 / 0 | 315 / 97 / 0 | 256 / 63 / 0 |
| `python-boot` | 8 | 355 / 95 / 20 | 345 / 95 / 20 | 345 / 91 / 20 | 330 / 68 / 20 |

### Host Process CPU Time (`User + Sys`) & `% of Wall`

*(Note: Linux `getrusage` and macOS `getrusage` include guest vCPU runtime; Windows `GetProcessTimes` counts root-partition ticks only, excluding uninterrupted Hyper-V child-VP execution.)*

| Suite | vCPUs | Linux KVM (`x86_64`) | Linux MSHV (`x86_64`) | Windows WHP (`x86_64`) | macOS HVF (`aarch64`) |
|---|---:|---:|---:|---:|---:|
| `compute` | 1 | 787.43 ms (100.0%) | 802.10 ms (100.0%) | 0.00 ms (0.0%) | 739.48 ms (99.2%) |
| `compute` | 2 | 789.69 ms (194.8%) | 811.88 ms (194.6%) | 0.00 ms (0.0%) | 741.54 ms (193.7%) |
| `compute` | 4 | 787.15 ms (384.4%) | 830.02 ms (379.0%) | 0.00 ms (0.0%) | 754.68 ms (380.7%) |
| `compute` | 8 | 897.81 ms (669.8%) | 977.69 ms (648.0%) | 0.00 ms (0.0%) | 775.35 ms (622.5%) |
| `skew` | 1 | 1690.38 ms (100.0%) | 1739.15 ms (100.0%) | 0.00 ms (0.0%) | 1610.01 ms (97.3%) |
| `skew` | 2 | 1693.75 ms (191.4%) | 1753.14 ms (191.4%) | 31.25 ms (3.0%) | 1626.73 ms (188.7%) |
| `skew` | 4 | 1701.58 ms (376.4%) | 1766.29 ms (376.9%) | 15.62 ms (2.9%) | 1644.07 ms (374.4%) |
| `skew` | 8 | 1974.73 ms (760.0%) | 2056.95 ms (760.0%) | 46.88 ms (15.9%) | 1714.74 ms (635.4%) |
| `pipeline` | 1 | 45.57 ms (100.4%) | 46.82 ms (100.4%) | 0.00 ms (0.0%) | 39.18 ms (99.8%) |
| `pipeline` | 2 | 181.44 ms (192.6%) | 251.09 ms (194.7%) | 31.25 ms (10.2%) | 56.47 ms (172.4%) |
| `pipeline` | 4 | 321.11 ms (362.9%) | 541.80 ms (358.8%) | 31.25 ms (8.0%) | 103.05 ms (324.3%) |
| `pipeline` | 8 | 649.52 ms (605.5%) | 1232.80 ms (584.9%) | 218.75 ms (12.3%) | 276.91 ms (479.6%) |
| `hostio` | 1 | 40.51 ms (100.4%) | 75.47 ms (100.2%) | 62.50 ms (35.0%) | 33.19 ms (98.5%) |
| `hostio` | 2 | 64.66 ms (183.9%) | 119.39 ms (187.0%) | 109.38 ms (61.9%) | 39.15 ms (182.0%) |
| `hostio` | 4 | 77.52 ms (283.6%) | 148.31 ms (278.2%) | 156.25 ms (75.8%) | 45.93 ms (287.8%) |
| `hostio` | 8 | 115.29 ms (407.0%) | 197.77 ms (385.8%) | 171.88 ms (97.5%) | 66.36 ms (386.5%) |
| `net` | 1 | 51.48 ms (125.9%) | 85.16 ms (115.8%) | 62.50 ms (48.1%) | 62.03 ms (96.2%) |
| `net` | 2 | 36.23 ms (201.8%) | 60.74 ms (198.2%) | 46.88 ms (44.2%) | 72.24 ms (162.5%) |
| `net` | 4 | 49.88 ms (294.5%) | 77.87 ms (299.3%) | 0.00 ms (0.0%) | 62.54 ms (203.2%) |
| `net` | 8 | 80.89 ms (396.7%) | 130.13 ms (357.0%) | 62.50 ms (60.1%) | 72.28 ms (292.8%) |
| `idle-step` | 1 | 0.33 ms (172.4%) | 0.43 ms (127.3%) | 0.00 ms (0.0%) | 0.07 ms (101.8%) |
| `idle-step` | 2 | 0.41 ms (173.6%) | 0.55 ms (128.4%) | 0.00 ms (0.0%) | 0.15 ms (102.8%) |
| `idle-step` | 4 | 0.49 ms (186.2%) | 0.49 ms (133.1%) | 0.00 ms (0.0%) | 0.18 ms (102.7%) |
| `idle-step` | 8 | 0.60 ms (210.2%) | 0.61 ms (130.9%) | 0.00 ms (0.0%) | 0.20 ms (99.6%) |
| `python-boot` | 1 | 1256.61 ms (95.9%) | 1248.35 ms (99.9%) | 765.62 ms (44.2%) | 555.79 ms (100.0%) |
| `python-boot` | 2 | 1386.15 ms (97.4%) | 1405.07 ms (100.6%) | 734.38 ms (36.6%) | 700.89 ms (87.6%) |
| `python-boot` | 4 | 1445.62 ms (98.4%) | 1407.34 ms (100.9%) | 687.50 ms (34.8%) | 695.71 ms (94.7%) |
| `python-boot` | 8 | 1472.86 ms (99.3%) | 1441.12 ms (101.2%) | 750.00 ms (36.3%) | 704.23 ms (98.6%) |

---

## 4. Split-`pipeline` Attribution Across Platforms (`1, 2, 4, 6, 8` vCPUs)

*(Opt-in diagnostic controls isolating `vfork + execve + exit` process lifecycle (`pipeline-exec`) vs. persistent 3-stage `32 KiB` pipe streaming (`pipeline-pipe`) vs. end-to-end `pipeline`; p50 wall latency in ms and scaling vs. `1` vCPU.)*

| Suite | vCPUs | Linux KVM (`x86_64`) | Linux MSHV (`x86_64`) | Windows WHP (`x86_64`) | macOS HVF (`aarch64`) | Verified Digest |
|---|---:|---:|---:|---:|---:|---|
| `pipeline-exec` | 1 | 2.200 (1.00x) | 2.146 (1.00x) | 2.103 (1.00x) | 1.783 (1.00x) | `0xbf7379622a8ac5ed` |
| `pipeline-exec` | 2 | 7.462 (0.30x) | 11.638 (0.19x) | 25.289 (0.08x) | 1.920 (0.80x) | `0xbf7379622a8ac5ed` |
| `pipeline-exec` | 4 | 8.549 (0.26x) | 15.026 (0.14x) | 33.604 (0.06x) | 2.616 (0.70x) | `0xbf7379622a8ac5ed` |
| `pipeline-exec` | 6 | 8.598 (0.25x) | 18.229 (0.12x) | 43.108 (0.05x) | 2.838 (0.63x) | `0xbf7379622a8ac5ed` |
| `pipeline-exec` | 8 | 9.792 (0.22x) | 18.435 (0.12x) | 43.225 (0.05x) | 4.042 (0.26x) | `0xbf7379622a8ac5ed` |
| `pipeline-pipe` | 1 | 2.846 (1.00x) | 3.019 (1.00x) | 2.927 (1.00x) | 2.583 (1.00x) | `0x80805fbe82324911` |
| `pipeline-pipe` | 2 | 2.366 (1.20x) | 2.931 (1.01x) | 6.608 (0.42x) | 2.126 (1.26x) | `0x80805fbe82324911` |
| `pipeline-pipe` | 4 | 1.799 (1.59x) | 2.280 (1.29x) | 8.599 (0.27x) | 1.474 (1.78x) | `0x80805fbe82324911` |
| `pipeline-pipe` | 6 | 1.826 (1.57x) | 2.582 (1.17x) | 27.106 (0.11x) | 1.470 (1.78x) | `0x80805fbe82324911` |
| `pipeline-pipe` | 8 | 1.855 (1.51x) | 2.771 (1.06x) | 10.590 (0.24x) | 1.604 (1.63x) | `0x80805fbe82324911` |
| `pipeline` | 1 | 5.641 (1.00x) | 5.834 (1.00x) | 5.520 (1.00x) | 4.958 (1.00x) | `0x80805fbe82324911` |
| `pipeline` | 2 | 11.632 (0.49x) | 15.950 (0.36x) | 38.249 (0.14x) | 3.943 (1.21x) | `0x80805fbe82324911` |
| `pipeline` | 4 | 11.465 (0.49x) | 19.354 (0.29x) | 43.407 (0.13x) | 4.047 (1.18x) | `0x80805fbe82324911` |
| `pipeline` | 6 | 12.473 (0.41x) | 23.635 (0.25x) | 50.484 (0.11x) | 4.023 (1.23x) | `0x80805fbe82324911` |
| `pipeline` | 8 | 13.733 (0.39x) | 26.408 (0.22x) | 54.187 (0.10x) | 6.276 (0.48x) | `0x80805fbe82324911` |

---

## 5. `HostSockRing` TCP (`net-tcp` & `net-tcp-pingpong`), `2 MiB` THP, `futex`, & `1`-vCPU `Snapshot` Across Platforms

*(Opt-in diagnostic suites: p50 wall latency in ms at `153292cc` and speedup relative to `c7f08785`, followed by `net-tcp` and `net-tcp-pingpong` `VirtqNotify` / `1`-vCPU `Host Steps` deltas.)*

### p50 Wall Latency (ms) & Speedup vs. `c7f08785`

| Suite | vCPUs | Linux KVM (`x86_64`) | Linux MSHV (`x86_64`) | Windows WHP (`x86_64`) | macOS HVF (`aarch64`) | Verified Digest |
|---|---:|---:|---:|---:|---:|---|
| `mem` | 1 | 31.061 (1.01x) | 32.315 (1.00x) | 31.521 (1.00x) | 31.916 (0.97x) | `0xb63c5240547d06cc` |
| `mem` | 2 | 1.785 (1.05x) | 2.743 (1.17x) | 4.488 (1.10x) | 1.625 (0.96x) | `0xb63c5240547d06cc` |
| `mem` | 4 | 1.359 (0.96x) | 2.002 (1.12x) | 4.976 (0.82x) | 1.143 (1.11x) | `0xb63c5240547d06cc` |
| `mem` | 8 | 1.777 (0.91x) | 2.866 (1.08x) | 58.434 (0.44x) | 1.186 (0.82x) | `0xb63c5240547d06cc` |
| `futex` | 1 | 0.107 (1.00x) | 0.130 (1.00x) | 0.161 (1.10x) | 0.072 (1.00x) | `0x15cae58d05e95fde` |
| `futex` | 2 | 11.476 (2.24x) | 33.553 (0.25x) | 2.642 (1.58x) | 0.388 (1.03x) | `0x15cae58d05e95fde` |
| `futex` | 4 | 22.544 (1.08x) | 47.369 (0.98x) | 102.239 (0.94x) | 9.390 (0.80x) | `0x15cae58d05e95fde` |
| `futex` | 8 | 27.384 (0.96x) | 52.272 (0.99x) | 114.654 (0.94x) | 8.437 (0.94x) | `0x15cae58d05e95fde` |
| `net-tcp` | 1 | 1.964 (1.02x) | 2.865 (1.02x) | 5.749 (0.98x) | 3.922 (0.95x) | `0x5c7811fa3f1f9a43` |
| `net-tcp` | 2 | 3.205 (1.07x) | 4.801 (1.15x) | 21.767 (0.66x) | 3.337 (0.98x) | `0x5c7811fa3f1f9a43` |
| `net-tcp` | 4 | 3.518 (1.04x) | 5.705 (1.04x) | 19.495 (0.89x) | 3.482 (0.85x) | `0x5c7811fa3f1f9a43` |
| `net-tcp` | 8 | 4.796 (1.10x) | 7.594 (0.90x) | 20.672 (0.94x) | 4.237 (1.00x) | `0x5c7811fa3f1f9a43` |
| `net-tcp-pingpong` | 1 | 13.603 (1.18x) | 26.505 (0.97x) | 48.824 (1.11x) | 16.995 (1.01x) | `0x5c7811fa3f1f9a43` |
| `net-tcp-pingpong` | 2 | 18.902 (1.06x) | 27.265 (1.20x) | 62.665 (1.23x) | 20.393 (0.96x) | `0x5c7811fa3f1f9a43` |
| `net-tcp-pingpong` | 4 | 13.239 (1.00x) | 25.861 (1.05x) | 46.277 (1.17x) | 14.551 (1.05x) | `0x5c7811fa3f1f9a43` |
| `net-tcp-pingpong` | 8 | 16.830 (0.94x) | 28.201 (1.06x) | 61.806 (0.90x) | 13.519 (1.05x) | `0x5c7811fa3f1f9a43` |
| `snapshot-restore` | 1 | 1.350 (0.90x) | 3.576 (0.98x) | 14.554 (0.90x) | 0.361 (0.99x) | `0x600d5afecafe0001` |

### `HostSockRing` `net-tcp` & `net-tcp-pingpong` `VirtqNotify` & `1`-vCPU `Host Steps` Deltas (`c7f08785 -> 153292cc`)

| Suite | vCPUs | Linux KVM (`x86_64`) | Linux MSHV (`x86_64`) | Windows WHP (`x86_64`) | macOS HVF (`aarch64`) |
|---|---:|---|---|---|---|
| `net-tcp` | 1 | steps 175 -> 170 (-2.9%) | steps 168 -> 167 (-0.6%) | steps 167 -> 168 (+0.6%) | steps 310 -> 296 (-4.5%) |
| `net-tcp` | 2 | 628 -> 517 (-17.7%) | 702 -> 548 (-21.9%) | 830 -> 1054 (+27.0%) | 383 -> 304 (-20.6%) |
| `net-tcp` | 4 | 1009 -> 943 (-6.5%) | 1142 -> 958 (-16.1%) | 1579 -> 1041 (-34.1%) | 600 -> 543 (-9.5%) |
| `net-tcp` | 8 | 1991 -> 2078 (+4.4%) | 2037 -> 1792 (-12.0%) | 2044 -> 1786 (-12.6%) | 1061 -> 960 (-9.5%) |
| `net-tcp-pingpong` | 1 | steps 2096 -> 2095 (-0.0%) | steps 2095 -> 2095 (+0.0%) | steps 2095 -> 2094 (-0.0%) | steps 2120 -> 2120 (+0.0%) |
| `net-tcp-pingpong` | 2 | 2256 -> 868 (-61.5%) | 2254 -> 1593 (-29.3%) | 2242 -> 2158 (-3.7%) | 2276 -> 1864 (-18.1%) |
| `net-tcp-pingpong` | 4 | 2432 -> 1538 (-36.8%) | 2458 -> 2105 (-14.4%) | 2445 -> 2187 (-10.6%) | 2497 -> 1703 (-31.8%) |
| `net-tcp-pingpong` | 8 | 2780 -> 2576 (-7.3%) | 2680 -> 2548 (-4.9%) | 2669 -> 2557 (-4.2%) | 2868 -> 1970 (-31.3%) |

---

## 6. Unified 3-Hypervisor `PausedMachine` v3 Live Move & CPython 3.12 Lifecycle (`KVM`, `MSHV`, `HVF`)

*(Backend-neutral `PausedMachine` v3 (`PAUSED_MACHINE_FORMAT_VERSION = 3`, `SNAPSHOT_CONTRACT = 19`) across Linux `x86_64` KVM, Linux `x86_64` MSHV, and macOS `aarch64` HVF; `32 MiB` scratch on `move`, `256 MiB` scratch on `python-boot`. Windows WHP skips `move` with `NotSupported`.)*

| Suite | vCPUs | Backend | Startup (ms) | Capture p50 (ms) | Resume In-Place p50 (ms) | Restore Cold p50 (ms) | Move In-Place p50 / p99 (ms) | Sparse Payload |
|---|---:|---|---:|---:|---:|---:|---:|---|
| `move` | 2 | Linux KVM (`x86_64`) | 22.31 | 24.350 | 8.719 | 14.215 | 23.979 / 30.043 | 7673.4 KiB (4.27x, 76.6% saved) |
| `move` | 2 | Linux MSHV (`x86_64`) | 10.60 | 17.235 | 10.739 | 13.677 | 16.908 / 17.362 | 7675.5 KiB (4.27x, 76.6% saved) |
| `move` | 2 | macOS HVF (`aarch64`) | 6.14 | 11.155 | 4.567 | 9.465 | 8.448 / 9.941 | 7616.3 KiB (4.30x, 76.8% saved) |
| `move` | 4 | Linux KVM (`x86_64`) | 27.82 | 25.712 | 9.352 | 14.953 | 22.855 / 31.841 | 8193.6 KiB (4.00x, 75.0% saved) |
| `move` | 4 | Linux MSHV (`x86_64`) | 12.20 | 19.426 | 12.311 | 15.430 | 20.608 / 20.996 | 8198.0 KiB (4.00x, 75.0% saved) |
| `move` | 4 | macOS HVF (`aarch64`) | 8.12 | 11.715 | 5.069 | 9.750 | 8.645 / 10.744 | 8067.6 KiB (4.06x, 75.4% saved) |
| `move` | 8 | Linux KVM (`x86_64`) | 35.94 | 26.483 | 10.899 | 16.573 | 24.713 / 32.106 | 9186.1 KiB (3.57x, 72.0% saved) |
| `move` | 8 | Linux MSHV (`x86_64`) | 15.14 | 23.647 | 15.794 | 18.950 | 26.396 / 26.718 | 9195.0 KiB (3.56x, 71.9% saved) |
| `move` | 8 | macOS HVF (`aarch64`) | 17.78 | 12.705 | 5.626 | 12.524 | 9.489 / 10.675 | 8982.0 KiB (3.65x, 72.6% saved) |
| `python-boot` | 2 | Linux KVM (`x86_64`) | 274.77 | 117.238 | 56.400 | 63.453 | 107.965 / 107.965 | 56453.6 KiB (4.64x, 78.5% saved) |
| `python-boot` | 2 | Linux MSHV (`x86_64`) | 277.47 | 106.200 | 62.830 | 67.696 | 86.930 / 86.930 | 56455.7 KiB (4.64x, 78.5% saved) |
| `python-boot` | 2 | macOS HVF (`aarch64`) | 141.56 | 77.171 | 28.929 | 34.010 | 62.280 / 62.280 | 49164.9 KiB (5.33x, 81.2% saved) |
| `python-boot` | 4 | Linux KVM (`x86_64`) | 280.63 | 119.890 | 57.999 | 63.583 | 101.630 / 101.630 | 56741.9 KiB (4.62x, 78.4% saved) |
| `python-boot` | 4 | Linux MSHV (`x86_64`) | 276.55 | 106.014 | 62.386 | 65.892 | 87.016 / 87.016 | 56746.3 KiB (4.62x, 78.4% saved) |
| `python-boot` | 4 | macOS HVF (`aarch64`) | 142.31 | 80.432 | 29.220 | 36.486 | 66.811 / 66.811 | 49452.7 KiB (5.30x, 81.1% saved) |
| `python-boot` | 8 | Linux KVM (`x86_64`) | 281.18 | 119.210 | 58.778 | 65.358 | 102.625 / 102.625 | 57166.2 KiB (4.59x, 78.2% saved) |
| `python-boot` | 8 | Linux MSHV (`x86_64`) | 278.82 | 108.953 | 65.528 | 69.078 | 92.437 / 92.437 | 57175.1 KiB (4.58x, 78.2% saved) |
| `python-boot` | 8 | macOS HVF (`aarch64`) | 138.67 | 117.990 | 52.752 | 50.760 | 86.513 / 86.513 | 49826.6 KiB (5.26x, 81.0% saved) |
