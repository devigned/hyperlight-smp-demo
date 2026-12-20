# Cross-Platform Multi-vCPU Hypervisor Comparison: KVM, MSHV, WHP, & HVF

Side-by-side multi-vCPU performance, residency-filtered `PausedMachine` v3 live
migration, shared-`CR3` TLB quarantine, idle-CPU wake placement, `O(1)` `ramfs`
/ single-walk `ukcpio` cold boot, and `HostSockRing` TCP telemetry across all
four Hyperlight + Unikraft SMP backends (`1, 2, 4, 8` vCPUs), pinned at
`devigned/hyperlight-unikraft` `df4029f7` (`v0.22.1`), `devigned/hyperlight`
`b278174d`, `devigned/unikraft` `7037d620`, and `devigned/app-elfloader`
`9aa48144` (measured at `acd9b293` / `81788c96` / `eafcc05e` / `3882accb`;
`unikraft` `7037d620` and `app-elfloader` `9aa48144` have `0`-byte source diffs
against `eafcc05e` and `3882accb`):

- **Linux `x86_64` KVM:** [`benchmarks/kvm-smp-report.md`](kvm-smp-report.md)
- **Linux `x86_64` MSHV:** [`benchmarks/mshv-smp-report.md`](mshv-smp-report.md)
- **Windows `x86_64` WHP:** [`benchmarks/windows-whp-smp-report.md`](windows-whp-smp-report.md)
- **macOS `aarch64` HVF:** [`benchmarks/macos-hvf-smp-report.md`](macos-hvf-smp-report.md)

## 1. Testbed & Capability Matrix

All three `x86_64` hypervisors (`Linux KVM`, `Linux MSHV`, and `Windows WHP`)
were measured on the same cloud hardware SKU (`4` physical cores / `8` SMT
hardware threads, `INTEL(R) XEON(R) PLATINUM 8573C`), executing the identical Unikraft
SMP `elfloader` (`8ab82ae8…`, `1,126,360` B; deterministic `v0.22.1` rebuild
`76e041cb…`, `1,126,360` B) and static-PIE
`x86_64` guest machine code (`3ea1cae4…`, `79,416` B).
`macOS HVF` was measured natively on `Apple M1 Max` (`10` physical
cores: `8` performance + `2` efficiency, no SMT) executing the `aarch64` build
of the same `#![no_std]` guest source (`f8a921f1…`, `76,344` B)
on `elfloader` `052cd1b3…` (`1,286,368` B; deterministic `v0.22.1` rebuild
`093302d5…`, `1,286,368` B).

| Dimension | Linux `x86_64` KVM | Linux `x86_64` MSHV | Windows `x86_64` WHP | macOS `aarch64` HVF |
|---|---|---|---|---|
| **Host OS / Kernel** | Linux `7.0.0-1020-azure` | Azure Linux 3.0 `6.18.58.mshv2-3.azl3` | Windows Server 2025 (`Windows 10.0.26100`) | macOS (`Darwin 27.3.0`) |
| **Hardware / Cores** | Xeon Platinum 8573C (`4C/8T`) | Xeon Platinum 8573C (`4C/8T`) | Xeon Platinum 8573C (`4C/8T`) | Apple M1 Max (`8P+2E`, `10C/10T`) |
| **Cargo Feature** | `--features kvm-smp` | `--features mshv-smp` | `--features whp-smp` | `--features hvf-smp` |
| **Guest Syscall ABI** | CPL0 `syscall` (`MSR_LSTAR`) | CPL0 `syscall` (`MSR_LSTAR`) | CPL0 `syscall` (`MSR_LSTAR`) | EL1 `svc #0` (`VBAR_EL1`) |
| **Cross-vCPU Wake / IPI** | Split-irqchip MSI (`KVM_SIGNAL_MSI`) | In-HV LAPIC (`InterruptRequest`) | Emulated xAPIC (`WHvRequestInterrupt`) | Software SGI + `hv_vcpu_exit` |
| **PV Preemption / TLB Path** | `x86_64` VMA TLB quarantine + `MSR_KVM_STEAL_TIME` + `KVM_HC_SCHED_YIELD` (`11`) | `x86_64` VMA TLB quarantine + TLFS `HvCallNotifyLongSpinWait`; `tb_flush_hypercalls = 0` | `x86_64` VMA TLB quarantine + batched xAPIC IPI (`defer[512]`) | Broadcast shared-PT + `tlbi vmalle1is` (`0` IPIs) |
| **TCP Stream Transport** | `68 KiB` `HostSockRing` + `100 µs` hot-poll (`SNAPSHOT_CONTRACT = 19`) | `68 KiB` `HostSockRing` + `100 µs` hot-poll (`SNAPSHOT_CONTRACT = 19`) | `68 KiB` `HostSockRing` + `100 µs` hot-poll (`SNAPSHOT_CONTRACT = 19`) | `68 KiB` `HostSockRing` + `100 µs` hot-poll (`SNAPSHOT_CONTRACT = 19`) |
| **SMP Anonymous THP** | `2 MiB` THP + retained L0/L1/L2 page tables | `2 MiB` THP + retained L0/L1/L2 page tables | `2 MiB` THP + retained L0/L1/L2 page tables | `2 MiB` THP (`>= 4 MiB` anon / `MAP_SHARED` / `MADV_HUGEPAGE`) |
| **1-to-1 `PausedMachine` v3** | Supported v3 (`22.695–25.491 ms` p50) | Supported v3 (`15.151–24.399 ms` p50) | Not supported (`--suite move` skipped) | Supported v3 (`6.394–7.602 ms` p50) |
| **Output Digest Parity** | `31/31` + `15/15` + `17/17` exact (`0` `-EIO`) | `31/31` + `15/15` + `17/17` exact (`0` `-EIO`) | `28/28` + `15/15` + `17/17` exact (`0` `-EIO`) | `31/31` + `15/15` + `17/17` exact (`0` `-EIO`) |

---

## 2. Key Architectural Findings

1. **Residency-Filtered `PausedMachine` v3 (`/proc/self/pagemap` + `mincore` Skip + Memoized SHA-256):**
   Skipping unpopulated scratch pages (`/proc/self/pagemap` on Linux KVM/MSHV;
   `mincore` on macOS HVF) and memoizing sparse blob SHA-256 digests (`81788c96`)
   sharply reduces capture, resume, and cold-restore latency relative to `153292cc`:
   - **`move` (`32 MiB` scratch, `2 / 4 / 8` vCPUs):** Epoch p50 speeds up
     **`2.23x–2.34x` on HVF**
     (`6.900–8.298 ms`, `Resume In-Place`
     **`0.961–1.545 ms`**, `Move In-Place`
     `6.394–7.602 ms`),
     **`1.58x–1.84x` on MSHV**
     (`15.229–24.951 ms`, `Move In-Place`
     **`15.151–24.399 ms`**), and
     **`1.37x–1.39x` on KVM**
     (`23.931–27.187 ms`, `Resume In-Place`
     `3.563–4.662 ms`, `Restore Cold`
     `9.246–10.314 ms`).
   - **`python-boot` (`256 MiB` scratch, `2 / 4 / 8` vCPUs):** `Restore Cold`
     drops to **`10.775–11.350 ms` on HVF**
     (`-68.0%` to `-78.8%` vs. `153292cc`),
     **`23.230–27.323 ms` on MSHV**
     (`-60.4%` to `-65.7%`), and
     **`24.487–26.515 ms` on KVM**
     (`-58.3%` to `-61.8%`) — **`8.65x–11.36x` faster than cold CPython boot**.
2. **`O(1)` `ramfs` FNV-1a Dentry Hash & Single-Walk `ukcpio` Cold Boot (`python-boot`):**
   Eliminating quadratic `ramfs` directory lookups and extracting CPIO files in
   one path walk (`eafcc05e`) speeds up `1, 2, 4, 8`-vCPU `python-boot` cold
   boot across **every hypervisor** relative to `153292cc`:
   **`1.18x–1.28x` on MSHV** (`189.560–236.401 ms`),
   **`1.13x–1.27x` on KVM** (`197.108–249.889 ms`),
   **`1.12x–1.21x` on HVF** (`98.940–122.378 ms`,
   sub-`100 ms` at `1`v), and **`1.11x–1.19x` on WHP**
   (`232.443–301.406 ms`).
3. **Shared-`CR3` `x86_64` VMA TLB Quarantine & Retained Upper THP Page Tables (`pipeline-exec`, `pipeline`, & `mem`):**
   Quarantining sole-owner and exiting VMAs under local `invlpg` /
   `ukplat_smp_flush_local()` cuts `2, 4, 6, 8`-vCPU `pipeline-exec` exits
   relative to `153292cc` by **`-10.5%` to `-24.1%` on KVM** (`1.05x–1.18x`
   faster), **`-8.6%` to `-28.4%` on MSHV** (`1.02x–1.16x` faster), and
   **`-10.4%` to `-30.1%` on WHP** (`1.17x–1.30x` faster on `2–6`v), while
   speeding up `2, 4, 8`-vCPU `--suite all` `pipeline` by **`1.05x–1.08x` on KVM**
   and **`1.10x–1.15x` on MSHV** (and **`1.06x–1.57x` on HVF**, restoring positive
   `1.06x–1.64x` scaling across `2, 4, 8`v). Retaining upper L0/L1/L2 page tables
   stabilizes `8`v WHP `mem` (`11.58x` faster than `153292cc`, `5.045 ms`).
4. **Idle-CPU Wake Placement (`schedcoop_wake_place`) & `8 µs` Pre-Park Spin (`futex` & `net-tcp-pingpong`):**
   Placing woken threads directly onto unparked idle CPUs collapses `2`-vCPU
   `futex` contention relative to `153292cc`: **`22.41x` faster on MSHV**
   (`33.553 -> 1.497 ms`, `VM Exits` `-85.5%`), **`9.97x` faster on KVM**
   (`11.476 -> 1.151 ms`, `KVM Exits` `-87.5%`), **`2.07x` faster on WHP**
   (`2.642 -> 1.278 ms`, `VM Exits` `-76.7%`), and **`1.23x–1.25x` faster on `4, 8`v HVF**
   (`7.531 / 6.845 ms`). `net-tcp-pingpong` improves `1.04x–1.12x` on `2, 4, 8`v
   KVM (`19660.68 frames/s` at `4`v) and `1.17x` on `2`v MSHV (`VirtqNotify` `-15.8%`).
5. **Quiescent Step Cost, Cold Boot, & Host CPU Accounting:**
   `idle-step` runs in `0.008–0.019 ms` (HVF),
   `0.020–0.031 ms` (KVM),
   `0.040–0.046 ms` (MSHV), and
   `0.075–0.105 ms` (WHP), with
   native VM startup of `3.10–7.79 ms` (HVF),
   `8.64–15.27 ms` (MSHV),
   `10.06–40.78 ms` (KVM), and
   `64.44–74.43 ms` (WHP).
   On Linux (`KVM`, `MSHV`) and macOS (`HVF`), `getrusage(RUSAGE_SELF)` bills
   guest vCPU execution to the host process (`649.7–759.2%`
   across `8`-vCPU `compute` and `skew`), whereas Windows `GetProcessTimes`
   counts root-partition ticks only (`0.0–5.2%` on `compute`).

---

## 3. Side-by-Side 28-Cell Benchmark Tables

### p50 Wall Latency (ms) & Multi-vCPU Scaling vs. 1 vCPU

| Suite | vCPUs | Linux KVM (`x86_64`) | Linux MSHV (`x86_64`) | Windows WHP (`x86_64`) | macOS HVF (`aarch64`) | Verified Digest |
|---|---:|---:|---:|---:|---:|---|
| `compute` | 1 | 97.921 (1.00x) | 98.878 (1.00x) | 100.822 (1.00x) | 89.417 (1.00x) | `0xefde3c691f226b7d` |
| `compute` | 2 | 51.352 (1.91x) | 51.350 (1.92x) | 59.869 (1.70x) | 47.271 (1.89x) | `0xefde3c691f226b7d` |
| `compute` | 4 | 25.749 (3.77x) | 26.564 (3.73x) | 31.447 (3.17x) | 24.588 (3.64x) | `0xefde3c691f226b7d` |
| `compute` | 8 | 16.843 (5.83x) | 17.516 (5.67x) | 31.933 (2.71x) | 14.067 (6.16x) | `0xefde3c691f226b7d` |
| `skew` | 1 | 211.209 (1.00x) | 215.968 (1.00x) | 215.518 (1.00x) | 200.079 (1.00x) | `0x6af822981da6d9f6` |
| `skew` | 2 | 110.963 (1.91x) | 113.506 (1.90x) | 129.978 (1.65x) | 105.760 (1.88x) | `0x6af822981da6d9f6` |
| `skew` | 4 | 56.678 (3.72x) | 57.913 (3.72x) | 66.662 (3.22x) | 54.051 (3.69x) | `0x6af822981da6d9f6` |
| `skew` | 8 | 32.214 (6.33x) | 33.591 (6.42x) | 36.442 (5.77x) | 27.346 (7.21x) | `0x6af822981da6d9f6` |
| `pipeline` | 1 | 5.716 (1.00x) | 5.707 (1.00x) | 5.574 (1.00x) | 4.777 (1.00x) | `0x80805fbe82324911` |
| `pipeline` | 2 | 10.871 (0.53x) | 14.065 (0.40x) | 36.639 (0.14x) | 3.721 (1.28x) | `0x80805fbe82324911` |
| `pipeline` | 4 | 10.433 (0.54x) | 16.820 (0.34x) | 37.715 (0.14x) | 2.962 (1.64x) | `0x80805fbe82324911` |
| `pipeline` | 8 | 12.741 (0.45x) | 23.470 (0.24x) | 64.436 (0.09x) | 3.972 (1.06x) | `0x80805fbe82324911` |
| `hostio` | 1 | 5.323 (1.00x) | 9.307 (1.00x) | 20.606 (1.00x) | 3.849 (1.00x) | `0x53e7bd1dbb0a6f49` |
| `hostio` | 2 | 3.859 (1.40x) | 7.819 (1.25x) | 23.913 (0.92x) | 2.230 (1.66x) | `0x53e7bd1dbb0a6f49` |
| `hostio` | 4 | 3.131 (1.57x) | 6.467 (1.44x) | 21.827 (1.02x) | 1.793 (2.11x) | `0x53e7bd1dbb0a6f49` |
| `hostio` | 8 | 3.419 (1.56x) | 6.293 (1.47x) | 30.079 (0.60x) | 1.957 (2.01x) | `0x53e7bd1dbb0a6f49` |
| `net` | 1 | 6.247 (1.00x) | 8.214 (1.00x) | 14.286 (1.00x) | 8.343 (1.00x) | `0x6d323ed640f25384` |
| `net` | 2 | 2.279 (2.41x) | 3.744 (2.23x) | 12.461 (1.10x) | 5.319 (1.71x) | `0x6d323ed640f25384` |
| `net` | 4 | 1.929 (2.85x) | 2.966 (2.62x) | 10.800 (1.10x) | 4.005 (2.23x) | `0x6d323ed640f25384` |
| `net` | 8 | 2.452 (2.56x) | 3.766 (1.25x) | 18.700 (0.74x) | 3.462 (2.55x) | `0x6d323ed640f25384` |
| `idle-step` | 1 | 0.020 (1.00x) | 0.040 (1.00x) | 0.075 (1.00x) | 0.008 (1.00x) | `0x600d5afecafe0001` |
| `idle-step` | 2 | 0.027 (0.74x) | 0.045 (0.88x) | 0.103 (0.73x) | 0.019 (0.41x) | `0x600d5afecafe0001` |
| `idle-step` | 4 | 0.028 (0.71x) | 0.045 (0.80x) | 0.100 (0.76x) | 0.018 (0.42x) | `0x600d5afecafe0001` |
| `idle-step` | 8 | 0.031 (0.59x) | 0.046 (0.87x) | 0.105 (0.73x) | 0.018 (0.47x) | `0x600d5afecafe0001` |
| `python-boot` | 1 | 197.108 (1.00x) | 189.560 (1.00x) | 232.443 (1.00x) | 98.940 (1.00x) | `0x000000000000006e` |
| `python-boot` | 2 | 232.224 (0.86x) | 228.767 (0.84x) | 295.034 (0.84x) | 120.744 (0.81x) | `0x000000000000006e` |
| `python-boot` | 4 | 239.406 (0.82x) | 231.534 (0.83x) | 298.413 (0.83x) | 117.761 (0.83x) | `0x000000000000006e` |
| `python-boot` | 8 | 249.889 (0.81x) | 236.401 (0.81x) | 301.406 (0.82x) | 122.378 (0.81x) | `0x000000000000006e` |

### Aggregate Throughput Across Platforms

| Suite | vCPUs | Unit | Linux KVM (`x86_64`) | Linux MSHV (`x86_64`) | Windows WHP (`x86_64`) | macOS HVF (`aarch64`) |
|---|---:|---|---:|---:|---:|---:|
| `compute` | 1 | `Mops/s` | 440.68 | 435.40 | 423.51 | 480.43 |
| `compute` | 2 | `Mops/s` | 840.33 | 835.94 | 717.90 | 906.23 |
| `compute` | 4 | `Mops/s` | 1662.53 | 1623.60 | 1343.54 | 1750.02 |
| `compute` | 8 | `Mops/s` | 2568.01 | 2469.47 | 1147.29 | 2959.82 |
| `skew` | 1 | `Mops/s` | 444.73 | 435.22 | 435.26 | 472.53 |
| `skew` | 2 | `Mops/s` | 848.07 | 828.99 | 720.28 | 888.40 |
| `skew` | 4 | `Mops/s` | 1655.24 | 1619.61 | 1402.58 | 1744.25 |
| `skew` | 8 | `Mops/s` | 2814.30 | 2796.20 | 2512.79 | 3404.91 |
| `pipeline` | 1 | `pipelines/s` | 2773.33 | 2784.48 | 2847.91 | 3291.27 |
| `pipeline` | 2 | `pipelines/s` | 1459.06 | 1114.64 | 406.54 | 4223.02 |
| `pipeline` | 4 | `pipelines/s` | 1509.75 | 948.37 | 399.97 | 5396.53 |
| `pipeline` | 8 | `pipelines/s` | 1241.46 | 680.37 | 250.30 | 3489.64 |
| `hostio` | 1 | `ops/s` | 11957.43 | 6885.99 | 2907.65 | 16337.04 |
| `hostio` | 2 | `ops/s` | 16747.15 | 8581.25 | 2668.36 | 27162.70 |
| `hostio` | 4 | `ops/s` | 18823.86 | 9932.65 | 2959.89 | 34432.80 |
| `hostio` | 8 | `ops/s` | 18617.41 | 10144.65 | 1754.04 | 32820.78 |
| `net` | 1 | `dgrams/s` | 10057.59 | 7481.93 | 4264.87 | 7178.52 |
| `net` | 2 | `dgrams/s` | 24190.30 | 16657.95 | 4706.55 | 12286.38 |
| `net` | 4 | `dgrams/s` | 28617.89 | 19569.03 | 4694.57 | 16010.13 |
| `net` | 8 | `dgrams/s` | 25751.95 | 9383.36 | 3173.21 | 18293.23 |
| `idle-step` | 1 | `steps/s` | 46032.57 | 23770.33 | 12736.83 | 106489.18 |
| `idle-step` | 2 | `steps/s` | 33970.13 | 20937.53 | 9357.82 | 43547.13 |
| `idle-step` | 4 | `steps/s` | 32528.52 | 18952.59 | 9701.67 | 44219.42 |
| `idle-step` | 8 | `steps/s` | 27171.05 | 20724.80 | 9265.69 | 49676.48 |
| `python-boot` | 1 | `boots/s` | 4.81 | 5.18 | 3.31 | 10.04 |
| `python-boot` | 2 | `boots/s` | 4.15 | 4.33 | 2.77 | 8.17 |
| `python-boot` | 4 | `boots/s` | 3.95 | 4.27 | 2.75 | 8.36 |
| `python-boot` | 8 | `boots/s` | 3.88 | 4.17 | 2.71 | 8.08 |

### Cold-Boot Startup Latency (ms)

| Suite | vCPUs | Linux KVM (`x86_64`) | Linux MSHV (`x86_64`) | Windows WHP (`x86_64`) | macOS HVF (`aarch64`) |
|---|---:|---:|---:|---:|---:|
| `idle-step` | 1 | 10.06 | 8.64 | 64.44 | 3.10 |
| `idle-step` | 2 | 24.64 | 12.20 | 69.97 | 7.27 |
| `idle-step` | 4 | 30.25 | 12.81 | 72.42 | 7.34 |
| `idle-step` | 8 | 40.78 | 15.27 | 74.43 | 7.79 |
| `python-boot` | 1 | 197.11 | 189.56 | 232.44 | 98.94 |
| `python-boot` | 2 | 232.22 | 228.77 | 295.03 | 120.74 |
| `python-boot` | 4 | 239.41 | 231.53 | 298.41 | 117.76 |
| `python-boot` | 8 | 249.89 | 236.40 | 301.41 | 122.38 |

### Per-Port SMP Telemetry (`VM Exits / SendIpi / Dormant AP Epochs`)

| Suite | vCPUs | Linux KVM (`x86_64`) | Linux MSHV (`x86_64`) | Windows WHP (`x86_64`) | macOS HVF (`aarch64`) |
|---|---:|---:|---:|---:|---:|
| `compute` | 2 | 48 / 24 / 0 | 67 / 37 / 0 | 59 / 31 / 0 | 32 / 16 / 0 |
| `compute` | 4 | 155 / 78 / 0 | 144 / 79 / 0 | 147 / 74 / 0 | 107 / 54 / 0 |
| `compute` | 8 | 296 / 154 / 0 | 305 / 161 / 0 | 297 / 153 / 0 | 182 / 84 / 0 |
| `skew` | 2 | 135 / 95 / 0 | 113 / 78 / 0 | 135 / 92 / 0 | 95 / 56 / 0 |
| `skew` | 4 | 283 / 196 / 0 | 282 / 194 / 0 | 272 / 187 / 0 | 135 / 73 / 0 |
| `skew` | 8 | 521 / 365 / 0 | 510 / 351 / 0 | 626 / 422 / 0 | 231 / 132 / 0 |
| `pipeline` | 2 | 2002 / 1760 / 0 | 1628 / 1449 / 0 | 1900 / 1675 / 0 | 644 / 420 / 0 |
| `pipeline` | 4 | 2538 / 2082 / 0 | 2545 / 2079 / 0 | 2546 / 2001 / 0 | 745 / 378 / 0 |
| `pipeline` | 8 | 5825 / 3790 / 0 | 5988 / 3781 / 0 | 6558 / 3901 / 0 | 3372 / 1629 / 0 |
| `hostio` | 2 | 1760 / 154 / 14 | 1923 / 277 / 8 | 1876 / 249 / 12 | 1560 / 48 / 16 |
| `hostio` | 4 | 2108 / 349 / 34 | 2294 / 422 / 20 | 2282 / 423 / 26 | 1825 / 190 / 48 |
| `hostio` | 8 | 2615 / 627 / 108 | 2769 / 724 / 52 | 2641 / 638 / 60 | 2214 / 427 / 112 |
| `net` | 2 | 1274 / 22 / 1 | 1192 / 12 / 0 | 1340 / 25 / 0 | 4579 / 348 / 38 |
| `net` | 4 | 1410 / 44 / 0 | 1355 / 45 / 0 | 1321 / 39 / 0 | 3670 / 436 / 140 |
| `net` | 8 | 1733 / 153 / 0 | 1708 / 145 / 0 | 1653 / 128 / 6 | 3388 / 503 / 357 |
| `idle-step` | 2 | 8 / 0 / 8 | 8 / 0 / 8 | 8 / 0 / 8 | 8 / 0 / 8 |
| `idle-step` | 4 | 8 / 0 / 24 | 8 / 0 / 24 | 8 / 0 / 24 | 8 / 0 / 24 |
| `idle-step` | 8 | 8 / 0 / 56 | 8 / 0 / 56 | 8 / 0 / 56 | 8 / 0 / 56 |
| `python-boot` | 2 | 262 / 84 / 0 | 272 / 91 / 0 | 267 / 86 / 0 | 254 / 70 / 0 |
| `python-boot` | 4 | 316 / 95 / 0 | 304 / 96 / 0 | 294 / 87 / 0 | 289 / 78 / 0 |
| `python-boot` | 8 | 352 / 92 / 20 | 353 / 99 / 20 | 329 / 83 / 20 | 316 / 71 / 20 |

### Host Process CPU Time (`User + Sys`) & `% of Wall`

*(Note: Linux `getrusage` and macOS `getrusage` include guest vCPU runtime; Windows `GetProcessTimes` counts root-partition ticks only, excluding uninterrupted Hyper-V child-VP execution.)*

| Suite | vCPUs | Linux KVM (`x86_64`) | Linux MSHV (`x86_64`) | Windows WHP (`x86_64`) | macOS HVF (`aarch64`) |
|---|---:|---:|---:|---:|---:|
| `compute` | 1 | 783.50 ms (100.0%) | 793.09 ms (100.0%) | 0.00 ms (0.0%) | 718.43 ms (100.0%) |
| `compute` | 2 | 798.62 ms (194.4%) | 804.08 ms (194.7%) | 0.00 ms (0.0%) | 740.19 ms (194.3%) |
| `compute` | 4 | 789.77 ms (380.3%) | 815.42 ms (383.5%) | 0.00 ms (0.0%) | 756.09 ms (383.3%) |
| `compute` | 8 | 896.50 ms (666.8%) | 929.09 ms (664.6%) | 15.62 ms (5.2%) | 757.90 ms (649.7%) |
| `skew` | 1 | 1692.23 ms (100.0%) | 1729.10 ms (100.0%) | 0.00 ms (0.0%) | 1592.38 ms (100.0%) |
| `skew` | 2 | 1695.99 ms (191.1%) | 1741.81 ms (191.9%) | 0.00 ms (0.0%) | 1619.89 ms (191.2%) |
| `skew` | 4 | 1714.49 ms (377.1%) | 1753.74 ms (377.4%) | 0.00 ms (0.0%) | 1631.00 ms (378.0%) |
| `skew` | 8 | 1990.14 ms (744.3%) | 2043.14 ms (759.2%) | 31.25 ms (10.4%) | 1649.67 ms (746.4%) |
| `pipeline` | 1 | 46.36 ms (100.4%) | 46.09 ms (100.3%) | 0.00 ms (0.0%) | 38.89 ms (100.0%) |
| `pipeline` | 2 | 168.26 ms (191.8%) | 223.84 ms (194.9%) | 15.62 ms (5.0%) | 51.25 ms (169.1%) |
| `pipeline` | 4 | 310.30 ms (366.0%) | 481.95 ms (357.1%) | 93.75 ms (29.3%) | 70.65 ms (297.9%) |
| `pipeline` | 8 | 618.49 ms (599.9%) | 1096.46 ms (582.8%) | 109.38 ms (21.4%) | 203.51 ms (554.8%) |
| `hostio` | 1 | 42.99 ms (100.4%) | 74.48 ms (100.2%) | 62.50 ms (35.5%) | 31.21 ms (99.6%) |
| `hostio` | 2 | 57.89 ms (189.4%) | 111.44 ms (186.8%) | 46.88 ms (24.4%) | 34.86 ms (184.9%) |
| `hostio` | 4 | 78.57 ms (288.9%) | 141.33 ms (274.2%) | 171.88 ms (99.4%) | 44.55 ms (299.6%) |
| `hostio` | 8 | 110.49 ms (401.8%) | 202.56 ms (401.3%) | 125.00 ms (42.8%) | 63.57 ms (407.5%) |
| `net` | 1 | 61.14 ms (120.1%) | 80.18 ms (117.2%) | 46.88 ms (39.0%) | 66.64 ms (93.4%) |
| `net` | 2 | 41.62 ms (196.6%) | 59.27 ms (192.8%) | 31.25 ms (28.7%) | 68.59 ms (164.6%) |
| `net` | 4 | 48.91 ms (273.4%) | 76.91 ms (294.0%) | 46.88 ms (43.0%) | 67.75 ms (211.9%) |
| `net` | 8 | 77.41 ms (389.4%) | 266.93 ms (489.2%) | 140.62 ms (87.2%) | 82.31 ms (294.1%) |
| `idle-step` | 1 | 0.31 ms (176.6%) | 0.42 ms (123.3%) | 0.00 ms (0.0%) | 0.08 ms (105.2%) |
| `idle-step` | 2 | 0.41 ms (175.4%) | 0.48 ms (126.1%) | 0.00 ms (0.0%) | 0.19 ms (103.4%) |
| `idle-step` | 4 | 0.48 ms (195.2%) | 0.53 ms (124.9%) | 0.00 ms (0.0%) | 0.20 ms (108.9%) |
| `idle-step` | 8 | 0.65 ms (219.7%) | 0.50 ms (130.6%) | 0.00 ms (0.0%) | 0.18 ms (109.3%) |
| `python-boot` | 1 | 993.89 ms (95.6%) | 965.78 ms (100.0%) | 750.00 ms (49.6%) | 497.70 ms (99.9%) |
| `python-boot` | 2 | 1173.68 ms (97.4%) | 1163.20 ms (100.6%) | 750.00 ms (41.5%) | 609.72 ms (99.6%) |
| `python-boot` | 4 | 1245.33 ms (98.3%) | 1182.21 ms (101.0%) | 734.38 ms (40.4%) | 595.67 ms (99.6%) |
| `python-boot` | 8 | 1274.23 ms (98.9%) | 1215.45 ms (101.4%) | 765.62 ms (41.4%) | 620.48 ms (100.3%) |

---

## 4. Split-`pipeline` Attribution Across Platforms (`1, 2, 4, 6, 8` vCPUs)

*(Opt-in diagnostic controls isolating `vfork + execve + exit` process lifecycle (`pipeline-exec`) vs. persistent 3-stage `32 KiB` pipe streaming (`pipeline-pipe`) vs. end-to-end `pipeline`; p50 wall latency in ms and scaling vs. `1` vCPU.)*

| Suite | vCPUs | Linux KVM (`x86_64`) | Linux MSHV (`x86_64`) | Windows WHP (`x86_64`) | macOS HVF (`aarch64`) | Verified Digest |
|---|---:|---:|---:|---:|---:|---|
| `pipeline-exec` | 1 | 2.183 (1.00x) | 2.273 (1.00x) | 2.105 (1.00x) | 1.842 (1.00x) | `0xbf7379622a8ac5ed` |
| `pipeline-exec` | 2 | 6.536 (0.34x) | 9.998 (0.23x) | 20.526 (0.10x) | 1.696 (1.11x) | `0xbf7379622a8ac5ed` |
| `pipeline-exec` | 4 | 7.267 (0.30x) | 13.745 (0.17x) | 28.788 (0.07x) | 1.643 (1.17x) | `0xbf7379622a8ac5ed` |
| `pipeline-exec` | 6 | 8.195 (0.27x) | 15.987 (0.14x) | 33.247 (0.05x) | 2.745 (0.68x) | `0xbf7379622a8ac5ed` |
| `pipeline-exec` | 8 | 8.928 (0.24x) | 18.034 (0.13x) | 49.428 (0.02x) | 3.042 (0.50x) | `0xbf7379622a8ac5ed` |
| `pipeline-pipe` | 1 | 2.860 (1.00x) | 2.939 (1.00x) | 2.954 (1.00x) | 2.515 (1.00x) | `0x80805fbe82324911` |
| `pipeline-pipe` | 2 | 2.434 (1.23x) | 3.001 (0.99x) | 6.245 (0.38x) | 2.034 (1.24x) | `0x80805fbe82324911` |
| `pipeline-pipe` | 4 | 1.841 (1.62x) | 2.311 (1.29x) | 5.938 (0.49x) | 1.461 (1.73x) | `0x80805fbe82324911` |
| `pipeline-pipe` | 6 | 1.760 (1.64x) | 2.630 (1.13x) | 7.460 (0.31x) | 1.552 (1.64x) | `0x80805fbe82324911` |
| `pipeline-pipe` | 8 | 1.828 (1.63x) | 2.963 (0.99x) | 8.524 (0.30x) | 1.550 (1.64x) | `0x80805fbe82324911` |
| `pipeline` | 1 | 5.581 (1.00x) | 5.833 (1.00x) | 5.567 (1.00x) | 4.449 (1.00x) | `0x80805fbe82324911` |
| `pipeline` | 2 | 10.893 (0.52x) | 15.146 (0.38x) | 41.914 (0.13x) | 3.827 (1.10x) | `0x80805fbe82324911` |
| `pipeline` | 4 | 10.619 (0.53x) | 18.709 (0.31x) | 37.500 (0.14x) | 3.185 (1.07x) | `0x80805fbe82324911` |
| `pipeline` | 6 | 11.700 (0.48x) | 22.974 (0.26x) | 46.577 (0.07x) | 3.861 (1.17x) | `0x80805fbe82324911` |
| `pipeline` | 8 | 12.946 (0.43x) | 26.251 (0.22x) | 53.589 (0.10x) | 4.084 (1.13x) | `0x80805fbe82324911` |

---

## 5. `HostSockRing` TCP (`net-tcp` & `net-tcp-pingpong`), `2 MiB` THP, `futex`, & `1`-vCPU `Snapshot` Across Platforms

*(Opt-in diagnostic suites: p50 wall latency in ms at `acd9b293` and speedup relative to `153292cc`, followed by `net-tcp` and `net-tcp-pingpong` `VirtqNotify` / `1`-vCPU `Host Steps` deltas.)*

### p50 Wall Latency (ms) & Speedup vs. `153292cc`

| Suite | vCPUs | Linux KVM (`x86_64`) | Linux MSHV (`x86_64`) | Windows WHP (`x86_64`) | macOS HVF (`aarch64`) | Verified Digest |
|---|---:|---:|---:|---:|---:|---|
| `mem` | 1 | 31.227 (0.99x) | 32.567 (0.99x) | 32.272 (0.98x) | 30.304 (1.05x) | `0xb63c5240547d06cc` |
| `mem` | 2 | 2.073 (0.86x) | 2.486 (1.10x) | 4.417 (1.02x) | 1.617 (1.01x) | `0xb63c5240547d06cc` |
| `mem` | 4 | 1.828 (0.74x) | 1.975 (1.01x) | 4.233 (1.18x) | 1.229 (0.93x) | `0xb63c5240547d06cc` |
| `mem` | 8 | 1.740 (1.02x) | 2.920 (0.98x) | 5.045 (11.58x) | 0.958 (1.24x) | `0xb63c5240547d06cc` |
| `futex` | 1 | 0.108 (1.00x) | 0.132 (0.98x) | 0.179 (0.90x) | 0.072 (0.99x) | `0x15cae58d05e95fde` |
| `futex` | 2 | 1.151 (9.97x) | 1.497 (22.41x) | 1.278 (2.07x) | 0.656 (0.59x) | `0x15cae58d05e95fde` |
| `futex` | 4 | 23.897 (0.94x) | 50.530 (0.94x) | 113.985 (0.90x) | 7.531 (1.25x) | `0x15cae58d05e95fde` |
| `futex` | 8 | 28.170 (0.97x) | 55.345 (0.94x) | 150.013 (0.76x) | 6.845 (1.23x) | `0x15cae58d05e95fde` |
| `net-tcp` | 1 | 2.135 (0.92x) | 3.022 (0.95x) | 6.278 (0.92x) | 4.219 (0.93x) | `0x5c7811fa3f1f9a43` |
| `net-tcp` | 2 | 3.240 (0.99x) | 5.516 (0.87x) | 12.412 (1.75x) | 4.339 (0.77x) | `0x5c7811fa3f1f9a43` |
| `net-tcp` | 4 | 3.791 (0.93x) | 5.694 (1.00x) | 15.984 (1.22x) | 3.448 (1.01x) | `0x5c7811fa3f1f9a43` |
| `net-tcp` | 8 | 4.782 (1.00x) | 7.216 (1.05x) | 22.619 (0.91x) | 5.237 (0.81x) | `0x5c7811fa3f1f9a43` |
| `net-tcp-pingpong` | 1 | 16.297 (0.83x) | 26.899 (0.99x) | 52.151 (0.94x) | 17.263 (0.98x) | `0x5c7811fa3f1f9a43` |
| `net-tcp-pingpong` | 2 | 16.841 (1.12x) | 23.225 (1.17x) | 64.582 (0.97x) | 19.325 (1.06x) | `0x5c7811fa3f1f9a43` |
| `net-tcp-pingpong` | 4 | 12.786 (1.04x) | 26.330 (0.98x) | 60.167 (0.77x) | 14.629 (0.99x) | `0x5c7811fa3f1f9a43` |
| `net-tcp-pingpong` | 8 | 15.922 (1.06x) | 28.993 (0.97x) | 54.647 (1.13x) | 12.887 (1.05x) | `0x5c7811fa3f1f9a43` |
| `snapshot-restore` | 1 | 1.388 (0.97x) | 3.393 (1.05x) | 12.968 (1.12x) | 0.350 (1.03x) | `0x600d5afecafe0001` |

### `HostSockRing` `net-tcp` & `net-tcp-pingpong` `VirtqNotify` & `1`-vCPU `Host Steps` Deltas (`153292cc -> acd9b293`)

| Suite | vCPUs | Linux KVM (`x86_64`) | Linux MSHV (`x86_64`) | Windows WHP (`x86_64`) | macOS HVF (`aarch64`) |
|---|---:|---|---|---|---|
| `net-tcp` | 1 | steps 170 -> 176 (+3.5%) | steps 167 -> 168 (+0.6%) | steps 168 -> 166 (-1.2%) | steps 296 -> 263 (-11.1%) |
| `net-tcp` | 2 | 517 -> 509 (-1.5%) | 548 -> 553 (+0.9%) | 1054 -> 764 (-27.5%) | 304 -> 331 (+8.9%) |
| `net-tcp` | 4 | 943 -> 975 (+3.4%) | 958 -> 949 (-0.9%) | 1041 -> 1036 (-0.5%) | 543 -> 578 (+6.4%) |
| `net-tcp` | 8 | 2078 -> 1752 (-15.7%) | 1792 -> 1940 (+8.3%) | 1786 -> 1818 (+1.8%) | 960 -> 1078 (+12.3%) |
| `net-tcp-pingpong` | 1 | steps 2095 -> 2096 (+0.0%) | steps 2095 -> 2096 (+0.0%) | steps 2094 -> 2092 (-0.1%) | steps 2120 -> 2120 (+0.0%) |
| `net-tcp-pingpong` | 2 | 868 -> 816 (-6.0%) | 1593 -> 1341 (-15.8%) | 2158 -> 2038 (-5.6%) | 1864 -> 1937 (+3.9%) |
| `net-tcp-pingpong` | 4 | 1538 -> 1423 (-7.5%) | 2105 -> 2081 (-1.1%) | 2187 -> 2097 (-4.1%) | 1703 -> 1825 (+7.2%) |
| `net-tcp-pingpong` | 8 | 2576 -> 2507 (-2.7%) | 2548 -> 2536 (-0.5%) | 2557 -> 2558 (+0.0%) | 1970 -> 2163 (+9.8%) |

---

## 6. Unified 3-Hypervisor `PausedMachine` v3 Live Move & CPython 3.12 Lifecycle (`KVM`, `MSHV`, `HVF`)

*(Backend-neutral residency-filtered `PausedMachine` v3 (`PAUSED_MACHINE_FORMAT_VERSION = 3`, `SNAPSHOT_CONTRACT = 19`) across Linux `x86_64` KVM, Linux `x86_64` MSHV, and macOS `aarch64` HVF; `32 MiB` scratch on `move`, `256 MiB` scratch on `python-boot`. Windows WHP skips `move` with `NotSupported`.)*

| Suite | vCPUs | Backend | Startup (ms) | Capture p50 (ms) | Resume In-Place p50 (ms) | Restore Cold p50 (ms) | Move In-Place p50 / p99 (ms) | Sparse Payload |
|---|---:|---|---:|---:|---:|---:|---:|---|
| `move` | 2 | Linux KVM (`x86_64`) | 24.51 | 18.737 | 3.563 | 9.246 | 22.695 / 25.078 | 7701.4 KiB (4.25x, 76.5% saved) |
| `move` | 2 | Linux MSHV (`x86_64`) | 9.49 | 10.082 | 4.605 | 7.096 | 15.151 / 15.852 | 7703.5 KiB (4.25x, 76.5% saved) |
| `move` | 2 | macOS HVF (`aarch64`) | 6.63 | 5.381 | 0.961 | 5.431 | 6.630 / 7.660 | 7640.3 KiB (4.29x, 76.7% saved) |
| `move` | 4 | Linux KVM (`x86_64`) | 28.96 | 20.438 | 3.867 | 9.835 | 23.346 / 26.041 | 8189.6 KiB (4.00x, 75.0% saved) |
| `move` | 4 | Linux MSHV (`x86_64`) | 11.34 | 11.995 | 5.847 | 8.286 | 17.993 / 18.776 | 8194.0 KiB (4.00x, 75.0% saved) |
| `move` | 4 | macOS HVF (`aarch64`) | 6.66 | 5.709 | 1.022 | 5.690 | 6.394 / 8.255 | 8075.5 KiB (4.06x, 75.4% saved) |
| `move` | 8 | Linux KVM (`x86_64`) | 39.34 | 21.015 | 4.662 | 10.314 | 25.491 / 30.165 | 9218.1 KiB (3.55x, 71.9% saved) |
| `move` | 8 | Linux MSHV (`x86_64`) | 14.09 | 15.707 | 8.538 | 11.166 | 24.399 / 26.447 | 9226.9 KiB (3.55x, 71.8% saved) |
| `move` | 8 | macOS HVF (`aarch64`) | 6.53 | 6.597 | 1.545 | 5.969 | 7.602 / 8.468 | 9014.0 KiB (3.64x, 72.5% saved) |
| `python-boot` | 2 | Linux KVM (`x86_64`) | 232.22 | 76.773 | 18.023 | 24.487 | 108.102 / 108.102 | 57797.6 KiB (4.54x, 78.0% saved) |
| `python-boot` | 2 | Linux MSHV (`x86_64`) | 228.77 | 60.720 | 20.476 | 23.230 | 81.836 / 81.836 | 57799.7 KiB (4.54x, 78.0% saved) |
| `python-boot` | 2 | macOS HVF (`aarch64`) | 120.74 | 36.945 | 4.758 | 10.878 | 46.679 / 46.679 | 50568.9 KiB (5.18x, 80.7% saved) |
| `python-boot` | 4 | Linux KVM (`x86_64`) | 239.41 | 77.861 | 19.345 | 26.515 | 99.636 / 99.636 | 58050.0 KiB (4.52x, 77.9% saved) |
| `python-boot` | 4 | Linux MSHV (`x86_64`) | 231.53 | 61.743 | 21.625 | 24.667 | 84.076 / 84.076 | 58026.3 KiB (4.52x, 77.9% saved) |
| `python-boot` | 4 | macOS HVF (`aarch64`) | 117.76 | 37.807 | 6.194 | 11.350 | 47.101 / 47.101 | 50788.7 KiB (5.16x, 80.6% saved) |
| `python-boot` | 8 | Linux KVM (`x86_64`) | 249.89 | 79.990 | 19.856 | 24.982 | 99.674 / 99.674 | 58434.3 KiB (4.49x, 77.7% saved) |
| `python-boot` | 8 | Linux MSHV (`x86_64`) | 236.40 | 65.237 | 23.673 | 27.323 | 89.544 / 89.544 | 58443.1 KiB (4.49x, 77.7% saved) |
| `python-boot` | 8 | macOS HVF (`aarch64`) | 122.38 | 67.714 | 7.328 | 10.775 | 80.640 / 80.640 | 51114.7 KiB (5.13x, 80.5% saved) |
