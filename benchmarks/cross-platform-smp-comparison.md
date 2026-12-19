# Cross-Platform Multi-vCPU Hypervisor Comparison: KVM, MSHV, WHP, & HVF

Side-by-side multi-vCPU performance, `HostSockRing` TCP stream ring telemetry,
scoped `2 MiB` THP scaling, split-`pipeline` attribution, and cold-boot
comparison across all four Hyperlight + Unikraft SMP backends (`1, 2, 4, 8`
vCPUs), measured at `devigned/hyperlight-unikraft` `c7f08785`,
`devigned/hyperlight` `96eced2d`, `devigned/unikraft` `99dd4295`, and
`devigned/app-elfloader` `3882accb`:

- **Linux `x86_64` KVM:** [`benchmarks/kvm-smp-report.md`](kvm-smp-report.md)
- **Linux `x86_64` MSHV:** [`benchmarks/mshv-smp-report.md`](mshv-smp-report.md)
- **Windows `x86_64` WHP:** [`benchmarks/windows-whp-smp-report.md`](windows-whp-smp-report.md)
- **macOS `aarch64` HVF:** [`benchmarks/macos-hvf-smp-report.md`](macos-hvf-smp-report.md)

## 1. Testbed & Capability Matrix

All three `x86_64` hypervisors (`Linux KVM`, `Linux MSHV`, and `Windows WHP`)
were measured on the exact same cloud hardware SKU (`Azure Standard_D8ds_v5`,
`4` physical cores / `8` SMT hardware threads, `INTEL(R) XEON(R) PLATINUM
8573C`), executing the identical Unikraft SMP `elfloader` (`67bb310f…`,
`1,109,976` B) and static-PIE `x86_64` guest machine code (`c20200e9…`,
`74,232` B). `macOS HVF` was measured natively on `Apple M1 Max` (`10` physical
cores: `8` performance + `2` efficiency, no SMT) executing the `aarch64` build
of the same `#![no_std]` guest source (`6dde51e2…`, `71,480` B) on `elfloader`
`29922b81…` (`1,272,824` B).

| Dimension | Linux `x86_64` KVM | Linux `x86_64` MSHV | Windows `x86_64` WHP | macOS `aarch64` HVF |
|---|---|---|---|---|
| **Host OS / Kernel** | Linux `7.0.0-1020-azure` | Azure Linux 3.0 `6.18.58.mshv2-3.azl3` | Windows Server 2025 (`Windows 10.0.26100`) | macOS (`Darwin 27.2.0`) |
| **Hardware / Cores** | Xeon Platinum 8573C (`4C/8T`) | Xeon Platinum 8573C (`4C/8T`) | Xeon Platinum 8573C (`4C/8T`) | Apple M1 Max (`8P+2E`, `10C/10T`) |
| **Cargo Feature** | `--features kvm-smp` | `--features mshv-smp` | `--features whp-smp` | `--features hvf-smp` |
| **Guest Syscall ABI** | CPL0 `syscall` (`MSR_LSTAR`) | CPL0 `syscall` (`MSR_LSTAR`) | CPL0 `syscall` (`MSR_LSTAR`) | EL1 `svc #0` (`VBAR_EL1`) |
| **Cross-vCPU Wake / IPI** | Split-irqchip MSI (`KVM_SIGNAL_MSI`) | In-HV LAPIC (`InterruptRequest`) | Emulated xAPIC (`WHvRequestInterrupt`) | Software SGI + `hv_vcpu_exit` |
| **PV Preemption / TLB Path** | `MSR_KVM_STEAL_TIME` (`0x4b56_4d03`) + `KVM_HC_SCHED_YIELD` (`11`) + batched IPI | `HvCallNotifyLongSpinWait` (`0x10008`); `tb_flush_hypercalls = 0` (`CONFIG_MSHV_ROOT`) | Lazy `owner->cpumask` shrink + batched xAPIC IPI (`defer[512]`) | Lazy `owner->cpumask` shrink + `tlbi vmalle1is` (`0` IPIs) |
| **TCP Stream Transport** | `68 KiB` `HostSockRing` (`SNAPSHOT_CONTRACT = 18`) | `68 KiB` `HostSockRing` (`SNAPSHOT_CONTRACT = 18`) | `68 KiB` `HostSockRing` (`SNAPSHOT_CONTRACT = 18`) | `68 KiB` `HostSockRing` (`SNAPSHOT_CONTRACT = 18`) |
| **SMP Anonymous THP** | `2 MiB` THP (`>= 4 MiB` anon / `MAP_SHARED` / `MADV_HUGEPAGE`) | `2 MiB` THP (`>= 4 MiB` anon / `MAP_SHARED` / `MADV_HUGEPAGE`) | `2 MiB` THP (`>= 4 MiB` anon / `MAP_SHARED` / `MADV_HUGEPAGE`) | `2 MiB` THP (`>= 4 MiB` anon / `MAP_SHARED` / `MADV_HUGEPAGE`) |
| **2-VM `PausedMachine` Move** | Supported v2 (`24.211–26.129 ms` p50) | Not supported (`--suite move` refused) | Not supported (`--suite move` refused) | Not supported (`1` VM/process limit) |
| **Output Digest Parity** | `28/28` + `15/15` + `13/13` exact (`0` `-EIO`) | `28/28` + `15/15` + `13/13` exact (`0` `-EIO`) | `28/28` + `15/15` + `13/13` exact (`0` `-EIO`) | `28/28` + `15/15` + `13/13` exact (`0` `-EIO`) |

---

## 2. Key Architectural Findings

1. **Lazy `68 KiB` `HostSockRing` Scratch TCP Stream Rings (`net-tcp`):**
   Binding a `17`-page (`68 KiB`) user-scratch ring per connected `SOCK_STREAM`
   socket eliminates `net_recvfrom` virtqueue exits and coalesces pipelined
   sends via `SeqCst` Dekker cursors and `0xf4` PV IRQ wakeups. Across
   `256 × 1,024`-byte pipelined TCP frames/iter (`ada50833 -> c7f08785`), `1`-vCPU
   `Host Steps` drop **`-93.5%` to `-96.0%`** (`4,144–4,160 -> 167–269`) and
   `2, 4, 8`-vCPU `VirtqNotify` exits drop **`-63.0%` to `-88.3%` on KVM**,
   **`-64.1%` to `-85.8%` on MSHV**, **`-70.5%` to `-91.0%` on HVF**, and
   **`-62.0%` to `-83.1%` on WHP**, speeding up `net-tcp` p50 latency by
   **`1.50x–9.43x` on KVM** (`1.918–4.707 ms`), **`1.48x–10.16x` on MSHV**
   (`2.926–6.978 ms`), **`1.25x–5.87x` on HVF** (`2.446–3.142 ms`, peaking at
   `103077.95 frames/s` / `201.32 MiB/s`),
   and **`1.56x–9.44x` on WHP** (`6.177–24.300 ms`).
2. **Scoped `2 MiB` SMP Anonymous THP & `1`-vCPU `Snapshot` Granularity (`mem` & `snapshot-restore`):**
   Aligning the main `ukfallocbuddy` scratch zone to `2 MiB` and faulting
   `>= 4 MiB` SMP anonymous VMAs with `2 MiB` pages speeds up `64 MiB` `mem`
   (`ada50833 -> c7f08785` across `2, 4, 8` vCPUs) by **`20.10x–38.10x` on HVF**
   (`0.989–1.605 ms`, up to `63909.79 MiB/s`, CPU `-95.1%` to
   `-98.0%`), **`17.06x–18.41x` on KVM** (`1.665–2.262 ms`, up to
   `32225.25 MiB/s`, `KVM Exits` `-66.0%` to `-70.3%`, CPU
   `-93.3%` to `-95.6%`), **`12.82x–15.76x` on MSHV** (`1.934–3.145 ms`, up to
   `30694.22 MiB/s`, CPU `-91.7%` to `-94.7%`), and
   **`2.28x–9.35x` on WHP** (`4.296–21.160 ms`, up to `12834.78 MiB/s`).
   Keeping `1`-vCPU private anonymous faults at `4 KiB` (`31.00–32.95 ms`)
   preserves compact `1`-vCPU `Snapshot` capture/restore (`0.386–1.680 ms`
   capture, `0.696–12.951 ms`
   cold restore across all four backends).
3. **Paravirtual Preemption Hints, `4..64 KiB` VMA Cache, & Lazy `owner->cpumask` Shrink (`pipeline`):**
   - **macOS HVF (`aarch64`):** `tlbi vmalle1is` + VMA recycle cache + lazy
     `owner->cpumask` shrink speed up `8`-vCPU `pipeline` another `1.45x` over
     `ada50833` (`5.850 -> 4.043 ms`), achieving
     positive multi-vCPU scaling across `2, 4, 8` vCPUs (`1.11x / 1.34x / 1.06x`).
   - **Linux KVM (`x86_64`):** `MSR_KVM_STEAL_TIME` (`0x4b56_4d03`) +
     `KVM_HC_SCHED_YIELD` (`11`) + VMA recycle cache push `4`v and `8`v
     `pipeline` to `9.247` and `10.937 ms`
     (`11.16x` and `14.91x` faster than baseline; `8`v `pipeline-exec` `+33.7%`
     throughput and `-12.9%` `KVM Exits`).
   - **Linux MSHV (`x86_64`, `CONFIG_MSHV_ROOT`):** `hyperlight` `96eced2d`
     intentionally sets `tb_flush_hypercalls = 0` (`CPUID.0x4000_0004:EAX` bit
     `2 == 0`) because `HvCallFlushVirtualAddress*` blocks inside `MSHV_RUN_VP`
     when peer VPs are parked in userspace (`ParkVcpu` / `ApPool`), while
     retaining `HvCallNotifyLongSpinWait` (`0x10008`); `pipeline-pipe` holds at
     `2.515–2.822 ms` across `2, 4, 6, 8`v while `HvCallNotifyLongSpinWait`
     intercepts under `vfork`/`execve` lock contention put full `pipeline` at
     `19.228–29.902 ms`.
4. **Compute, `hostio`, & UDP `net` Scaling Across All `N` vCPUs:**
   Running worker `0` on BSP and spawning `1..vcpus` behind a start gate gives
   full `0x1 / 0x3 / 0xf / 0xff` CPU participation under `10 µs`
   `SCHEDCOOP_STEAL_MIN_WAIT_NS` hysteresis: `hostio` peaks at
   `40496.72 ops/s` (`632.76 MiB/s`, `2.57x`) on HVF,
   `19273.02 ops/s` (`301.14 MiB/s`, `1.81x`) on KVM, and
   `10510.77 ops/s` (`1.51x` at `8`v) on MSHV;
   UDP `net` scales positively on every hypervisor (`29859.80 dgrams/s`, `2.90x` on KVM;
   `17042.29 dgrams/s`, `2.47x` on MSHV;
   `14645.66 dgrams/s`, `2.39x` on HVF;
   `5399.66 dgrams/s`, `1.38x` on WHP).
5. **Quiescent Step Cost, Cold Boot, & `PausedMachine` v2 (`idle-step`, `python-boot`, `move`):**
   Every backend records `8` `VM Exits` across `8` quiescent `idle-step` turns
   (`1.0` exit/step) and elides `8 / 24 / 56` `Dormant AP Epochs`:
   `0.008–0.019 ms` (HVF),
   `0.020–0.030 ms` (KVM),
   `0.039–0.045 ms` (MSHV), and
   `0.053–0.105 ms` (WHP). Native `idle-step`
   cold startup runs in `2.83–6.06 ms` (HVF),
   `9.36–15.09 ms` (MSHV),
   `9.29–40.42 ms` (KVM), and
   `69.11–75.97 ms` (WHP), while `python-boot`
   runs in `113.23–136.98 ms` (`70.3 MiB` `arm64` HVF),
   `232.68–267.51 ms` (MSHV),
   `248.47–298.41 ms` (KVM), and
   `286.90–347.65 ms` (WHP).
6. **Type-2 vs. Type-1 Host CPU Accounting:**
   On Linux (`KVM`, `MSHV`) and macOS (`HVF`), `getrusage(RUSAGE_SELF)` bills
   guest vCPU execution to the host process (`~100%` per active vCPU,
   `610.1%–752.9%` across `8`-vCPU
   `compute` and `skew`). Under Windows Hyper-V (`WHP`), `GetProcessTimes`
   counts `15.625 ms` root-partition ticks (`0.0–7.1%` on
   `compute`, vs. `17.2–110.8%` on `hostio`).

---

## 3. Side-by-Side 28-Cell Benchmark Tables

### p50 Wall Latency (ms) & Multi-vCPU Scaling vs. 1 vCPU

| Suite | vCPUs | Linux KVM (`x86_64`) | Linux MSHV (`x86_64`) | Windows WHP (`x86_64`) | macOS HVF (`aarch64`) | Verified Digest |
|---|---:|---:|---:|---:|---:|---|
| `compute` | 1 | 97.261 (1.00x) | 96.133 (1.00x) | 99.156 (1.00x) | 90.080 (1.00x) | `0xefde3c691f226b7d` |
| `compute` | 2 | 50.385 (1.94x) | 49.986 (1.92x) | 58.569 (1.70x) | 47.847 (1.88x) | `0xefde3c691f226b7d` |
| `compute` | 4 | 25.668 (3.69x) | 25.483 (3.77x) | 31.198 (2.83x) | 24.693 (3.66x) | `0xefde3c691f226b7d` |
| `compute` | 8 | 16.226 (4.92x) | 16.854 (5.60x) | 20.775 (3.65x) | 14.788 (6.04x) | `0xefde3c691f226b7d` |
| `skew` | 1 | 211.815 (1.00x) | 210.639 (1.00x) | 216.880 (1.00x) | 194.925 (1.00x) | `0x6af822981da6d9f6` |
| `skew` | 2 | 111.233 (1.91x) | 110.946 (1.90x) | 129.394 (1.67x) | 103.760 (1.88x) | `0x6af822981da6d9f6` |
| `skew` | 4 | 56.476 (3.75x) | 56.983 (3.68x) | 67.018 (3.23x) | 53.618 (3.64x) | `0x6af822981da6d9f6` |
| `skew` | 8 | 33.023 (5.73x) | 32.770 (6.43x) | 36.004 (5.49x) | 27.671 (6.97x) | `0x6af822981da6d9f6` |
| `pipeline` | 1 | 5.708 (1.00x) | 5.550 (1.00x) | 5.799 (1.00x) | 4.315 (1.00x) | `0x80805fbe82324911` |
| `pipeline` | 2 | 10.502 (0.54x) | 19.228 (0.28x) | 27.241 (0.22x) | 3.869 (1.11x) | `0x80805fbe82324911` |
| `pipeline` | 4 | 9.247 (0.61x) | 29.902 (0.19x) | 37.625 (0.15x) | 3.037 (1.34x) | `0x80805fbe82324911` |
| `pipeline` | 8 | 10.937 (0.50x) | 28.142 (0.20x) | 50.047 (0.07x) | 4.043 (1.06x) | `0x80805fbe82324911` |
| `hostio` | 1 | 5.363 (1.00x) | 9.164 (1.00x) | 22.849 (1.00x) | 4.051 (1.00x) | `0x53e7bd1dbb0a6f49` |
| `hostio` | 2 | 4.717 (1.28x) | 7.446 (1.22x) | 22.152 (1.00x) | 2.340 (1.68x) | `0x53e7bd1dbb0a6f49` |
| `hostio` | 4 | 3.268 (1.81x) | 6.180 (1.45x) | 23.255 (0.92x) | 1.526 (2.57x) | `0x53e7bd1dbb0a6f49` |
| `hostio` | 8 | 3.406 (1.69x) | 5.951 (1.51x) | 26.757 (0.84x) | 2.016 (1.98x) | `0x53e7bd1dbb0a6f49` |
| `net` | 1 | 6.491 (1.00x) | 9.315 (1.00x) | 15.218 (1.00x) | 10.485 (1.00x) | `0x6d323ed640f25384` |
| `net` | 2 | 2.050 (2.53x) | 4.049 (2.06x) | 12.491 (1.25x) | 6.657 (1.58x) | `0x6d323ed640f25384` |
| `net` | 4 | 2.016 (2.90x) | 2.979 (2.47x) | 11.488 (1.38x) | 5.227 (2.03x) | `0x6d323ed640f25384` |
| `net` | 8 | 2.285 (2.68x) | 4.047 (2.24x) | 12.382 (1.20x) | 4.316 (2.39x) | `0x6d323ed640f25384` |
| `idle-step` | 1 | 0.020 (1.00x) | 0.039 (1.00x) | 0.083 (1.00x) | 0.008 (1.00x) | `0x600d5afecafe0001` |
| `idle-step` | 2 | 0.029 (0.70x) | 0.043 (0.91x) | 0.105 (0.73x) | 0.017 (0.39x) | `0x600d5afecafe0001` |
| `idle-step` | 4 | 0.028 (0.70x) | 0.044 (0.90x) | 0.053 (1.53x) | 0.016 (0.45x) | `0x600d5afecafe0001` |
| `idle-step` | 8 | 0.030 (0.68x) | 0.045 (0.88x) | 0.057 (1.32x) | 0.019 (0.41x) | `0x600d5afecafe0001` |
| `python-boot` | 1 | 248.468 (1.00x) | 232.679 (1.00x) | 286.898 (1.00x) | 113.226 (1.00x) | `0x000000000000006e` |
| `python-boot` | 2 | 271.407 (0.97x) | 263.083 (0.89x) | 340.498 (0.87x) | 132.445 (0.85x) | `0x000000000000006e` |
| `python-boot` | 4 | 276.493 (0.95x) | 265.413 (0.89x) | 341.961 (0.88x) | 132.070 (0.85x) | `0x000000000000006e` |
| `python-boot` | 8 | 298.407 (0.87x) | 267.512 (0.87x) | 347.648 (0.86x) | 136.985 (0.82x) | `0x000000000000006e` |

### Aggregate Throughput Across Platforms

| Suite | vCPUs | Unit | Linux KVM (`x86_64`) | Linux MSHV (`x86_64`) | Windows WHP (`x86_64`) | macOS HVF (`aarch64`) |
|---|---:|---|---:|---:|---:|---:|
| `compute` | 1 | `Mops/s` | 441.28 | 448.53 | 431.12 | 478.08 |
| `compute` | 2 | `Mops/s` | 856.14 | 862.93 | 733.27 | 897.00 |
| `compute` | 4 | `Mops/s` | 1628.88 | 1691.52 | 1220.68 | 1751.15 |
| `compute` | 8 | `Mops/s` | 2168.92 | 2511.96 | 1574.01 | 2888.63 |
| `skew` | 1 | `Mops/s` | 443.02 | 446.42 | 430.40 | 482.42 |
| `skew` | 2 | `Mops/s` | 845.42 | 847.25 | 720.82 | 905.50 |
| `skew` | 4 | `Mops/s` | 1662.59 | 1642.86 | 1389.88 | 1754.99 |
| `skew` | 8 | `Mops/s` | 2536.33 | 2869.05 | 2363.17 | 3360.83 |
| `pipeline` | 1 | `pipelines/s` | 2788.32 | 2870.37 | 2751.23 | 3637.79 |
| `pipeline` | 2 | `pipelines/s` | 1517.94 | 805.31 | 596.61 | 4039.38 |
| `pipeline` | 4 | `pipelines/s` | 1701.39 | 531.30 | 401.61 | 4885.88 |
| `pipeline` | 8 | `pipelines/s` | 1387.60 | 562.61 | 198.45 | 3866.99 |
| `hostio` | 1 | `ops/s` | 10666.20 | 6974.51 | 2825.65 | 15785.96 |
| `hostio` | 2 | `ops/s` | 13672.21 | 8534.91 | 2829.73 | 26590.03 |
| `hostio` | 4 | `ops/s` | 19273.02 | 10145.63 | 2594.39 | 40496.72 |
| `hostio` | 8 | `ops/s` | 18046.96 | 10510.77 | 2363.93 | 31285.88 |
| `net` | 1 | `dgrams/s` | 10282.04 | 6890.28 | 3902.51 | 6117.17 |
| `net` | 2 | `dgrams/s` | 26059.46 | 14196.28 | 4867.30 | 9678.36 |
| `net` | 4 | `dgrams/s` | 29859.80 | 17042.29 | 5399.66 | 12389.66 |
| `net` | 8 | `dgrams/s` | 27563.35 | 15404.95 | 4701.75 | 14645.66 |
| `idle-step` | 1 | `steps/s` | 45519.72 | 24341.93 | 11663.51 | 117216.12 |
| `idle-step` | 2 | `steps/s` | 31736.33 | 22190.48 | 8461.13 | 45133.99 |
| `idle-step` | 4 | `steps/s` | 32044.22 | 21861.39 | 17861.13 | 53170.98 |
| `idle-step` | 8 | `steps/s` | 30981.93 | 21436.46 | 15381.66 | 47560.16 |
| `python-boot` | 1 | `boots/s` | 3.69 | 4.21 | 2.74 | 8.63 |
| `python-boot` | 2 | `boots/s` | 3.59 | 3.76 | 2.40 | 7.31 |
| `python-boot` | 4 | `boots/s` | 3.50 | 3.73 | 2.41 | 7.35 |
| `python-boot` | 8 | `boots/s` | 3.22 | 3.68 | 2.35 | 7.11 |

### Cold-Boot Startup Latency (ms)

| Suite | vCPUs | Linux KVM (`x86_64`) | Linux MSHV (`x86_64`) | Windows WHP (`x86_64`) | macOS HVF (`aarch64`) |
|---|---:|---:|---:|---:|---:|
| `idle-step` | 1 | 9.29 | 9.36 | 69.11 | 2.83 |
| `idle-step` | 2 | 25.60 | 11.99 | 72.68 | 5.90 |
| `idle-step` | 4 | 30.80 | 13.26 | 72.95 | 6.06 |
| `idle-step` | 8 | 40.42 | 15.09 | 75.97 | 5.96 |
| `python-boot` | 1 | 248.47 | 232.68 | 286.90 | 113.23 |
| `python-boot` | 2 | 271.41 | 263.08 | 340.50 | 132.44 |
| `python-boot` | 4 | 276.49 | 265.41 | 341.96 | 132.07 |
| `python-boot` | 8 | 298.41 | 267.51 | 347.65 | 136.98 |

### Per-Port SMP Telemetry (`VM Exits / SendIpi / Dormant AP Epochs`)

| Suite | vCPUs | Linux KVM (`x86_64`) | Linux MSHV (`x86_64`) | Windows WHP (`x86_64`) | macOS HVF (`aarch64`) |
|---|---:|---:|---:|---:|---:|
| `compute` | 2 | 48 / 24 / 0 | 68 / 38 / 0 | 60 / 32 / 0 | 46 / 19 / 0 |
| `compute` | 4 | 146 / 75 / 0 | 136 / 72 / 0 | 145 / 75 / 0 | 122 / 63 / 0 |
| `compute` | 8 | 277 / 141 / 0 | 278 / 143 / 0 | 271 / 136 / 0 | 180 / 94 / 0 |
| `skew` | 2 | 132 / 92 / 0 | 118 / 83 / 0 | 137 / 94 / 0 | 90 / 59 / 0 |
| `skew` | 4 | 281 / 200 / 0 | 283 / 193 / 0 | 269 / 188 / 0 | 115 / 63 / 0 |
| `skew` | 8 | 531 / 377 / 0 | 521 / 362 / 0 | 578 / 374 / 0 | 246 / 145 / 0 |
| `pipeline` | 2 | 1736 / 1487 / 0 | 1454 / 1236 / 0 | 1385 / 1171 / 0 | 676 / 427 / 0 |
| `pipeline` | 4 | 2150 / 1679 / 0 | 2470 / 1842 / 0 | 2134 / 1639 / 0 | 675 / 339 / 0 |
| `pipeline` | 8 | 5450 / 3504 / 0 | 5866 / 3387 / 0 | 5411 / 3299 / 0 | 3794 / 1856 / 0 |
| `hostio` | 2 | 1935 / 245 / 11 | 1893 / 285 / 8 | 1829 / 182 / 14 | 1641 / 43 / 16 |
| `hostio` | 4 | 2240 / 405 / 45 | 2359 / 443 / 23 | 2385 / 480 / 37 | 1799 / 154 / 48 |
| `hostio` | 8 | 2771 / 735 / 101 | 2693 / 676 / 54 | 2832 / 739 / 68 | 2354 / 487 / 112 |
| `net` | 2 | 1248 / 20 / 1 | 1263 / 16 / 0 | 1257 / 14 / 0 | 4800 / 458 / 23 |
| `net` | 4 | 1439 / 54 / 0 | 1405 / 42 / 0 | 1356 / 43 / 0 | 3870 / 435 / 110 |
| `net` | 8 | 1714 / 150 / 0 | 1791 / 171 / 0 | 1550 / 116 / 0 | 3517 / 520 / 217 |
| `idle-step` | 2 | 8 / 0 / 8 | 8 / 0 / 8 | 8 / 0 / 8 | 8 / 0 / 8 |
| `idle-step` | 4 | 8 / 0 / 24 | 8 / 0 / 24 | 8 / 0 / 24 | 8 / 0 / 24 |
| `idle-step` | 8 | 8 / 0 / 56 | 8 / 0 / 56 | 8 / 0 / 56 | 8 / 0 / 56 |
| `python-boot` | 2 | 268 / 85 / 0 | 279 / 95 / 0 | 277 / 87 / 0 | 245 / 73 / 0 |
| `python-boot` | 4 | 304 / 87 / 0 | 325 / 105 / 0 | 303 / 91 / 0 | 273 / 73 / 0 |
| `python-boot` | 8 | 358 / 97 / 20 | 354 / 99 / 20 | 366 / 103 / 20 | 306 / 72 / 20 |

### Host Process CPU Time (`User + Sys`) & `% of Wall`

*(Note: Linux `getrusage` and macOS `getrusage` include guest vCPU runtime; Windows `GetProcessTimes` counts root-partition ticks only, excluding uninterrupted Hyper-V child-VP execution.)*

| Suite | vCPUs | Linux KVM (`x86_64`) | Linux MSHV (`x86_64`) | Windows WHP (`x86_64`) | macOS HVF (`aarch64`) |
|---|---:|---:|---:|---:|---:|
| `compute` | 1 | 782.61 ms (100.0%) | 769.88 ms (100.0%) | 0.00 ms (0.0%) | 721.20 ms (99.9%) |
| `compute` | 2 | 786.08 ms (194.9%) | 778.59 ms (194.6%) | 0.00 ms (0.0%) | 748.26 ms (194.4%) |
| `compute` | 4 | 793.00 ms (374.1%) | 782.35 ms (383.3%) | 15.62 ms (5.5%) | 753.08 ms (382.0%) |
| `compute` | 8 | 971.16 ms (610.1%) | 895.01 ms (651.2%) | 15.62 ms (7.1%) | 763.30 ms (638.6%) |
| `skew` | 1 | 1698.79 ms (100.0%) | 1685.85 ms (100.0%) | 0.00 ms (0.0%) | 1559.13 ms (99.9%) |
| `skew` | 2 | 1703.90 ms (191.4%) | 1700.81 ms (191.5%) | 0.00 ms (0.0%) | 1589.02 ms (191.2%) |
| `skew` | 4 | 1711.18 ms (378.0%) | 1721.74 ms (375.9%) | 15.62 ms (2.9%) | 1620.37 ms (377.9%) |
| `skew` | 8 | 2039.86 ms (687.5%) | 1974.92 ms (752.9%) | 0.00 ms (0.0%) | 1657.86 ms (740.4%) |
| `pipeline` | 1 | 46.11 ms (100.4%) | 44.74 ms (100.3%) | 0.00 ms (0.0%) | 35.15 ms (99.9%) |
| `pipeline` | 2 | 162.74 ms (193.0%) | 308.75 ms (194.3%) | 31.25 ms (14.6%) | 53.07 ms (167.5%) |
| `pipeline` | 4 | 267.80 ms (356.0%) | 886.20 ms (367.8%) | 31.25 ms (9.8%) | 78.66 ms (300.2%) |
| `pipeline` | 8 | 528.54 ms (573.0%) | 1169.33 ms (514.0%) | 218.75 ms (33.9%) | 174.75 ms (527.9%) |
| `hostio` | 1 | 48.17 ms (100.3%) | 73.54 ms (100.2%) | 31.25 ms (17.2%) | 32.41 ms (99.9%) |
| `hostio` | 2 | 67.43 ms (180.1%) | 104.47 ms (174.2%) | 109.38 ms (60.4%) | 35.42 ms (184.0%) |
| `hostio` | 4 | 75.21 ms (283.1%) | 131.56 ms (260.7%) | 218.75 ms (110.8%) | 39.87 ms (315.3%) |
| `hostio` | 8 | 114.02 ms (401.9%) | 195.72 ms (401.8%) | 125.00 ms (57.7%) | 64.13 ms (391.9%) |
| `net` | 1 | 60.99 ms (122.5%) | 86.84 ms (116.9%) | 62.50 ms (47.6%) | 73.65 ms (88.0%) |
| `net` | 2 | 38.70 ms (197.0%) | 66.08 ms (183.2%) | 46.88 ms (44.6%) | 83.23 ms (157.3%) |
| `net` | 4 | 48.16 ms (280.9%) | 79.58 ms (264.9%) | 46.88 ms (49.4%) | 88.43 ms (214.0%) |
| `net` | 8 | 74.56 ms (401.4%) | 116.22 ms (349.7%) | 62.50 ms (57.4%) | 95.33 ms (272.7%) |
| `idle-step` | 1 | 0.30 ms (170.7%) | 0.41 ms (124.1%) | 0.00 ms (0.0%) | 0.07 ms (107.0%) |
| `idle-step` | 2 | 0.44 ms (175.3%) | 0.45 ms (125.9%) | 0.00 ms (0.0%) | 0.18 ms (103.8%) |
| `idle-step` | 4 | 0.50 ms (200.7%) | 0.47 ms (128.2%) | 0.00 ms (0.0%) | 0.17 ms (111.7%) |
| `idle-step` | 8 | 0.58 ms (224.6%) | 0.49 ms (132.1%) | 0.00 ms (0.0%) | 0.18 ms (105.8%) |
| `python-boot` | 1 | 1302.29 ms (96.2%) | 1187.50 ms (100.0%) | 843.75 ms (46.2%) | 579.09 ms (99.9%) |
| `python-boot` | 2 | 1373.60 ms (98.6%) | 1335.74 ms (100.5%) | 781.25 ms (37.4%) | 668.56 ms (97.7%) |
| `python-boot` | 4 | 1400.27 ms (98.2%) | 1350.23 ms (100.7%) | 796.88 ms (38.4%) | 669.04 ms (98.4%) |
| `python-boot` | 8 | 1533.56 ms (98.8%) | 1373.00 ms (101.0%) | 843.75 ms (39.7%) | 685.56 ms (97.5%) |

---

## 4. Split-`pipeline` Attribution Across Platforms (`1, 2, 4, 6, 8` vCPUs)

*(Opt-in diagnostic controls isolating `vfork + execve + exit` process lifecycle (`pipeline-exec`) vs. persistent 3-stage `32 KiB` pipe streaming (`pipeline-pipe`) vs. end-to-end `pipeline`; p50 wall latency in ms and scaling vs. `1` vCPU.)*

| Suite | vCPUs | Linux KVM (`x86_64`) | Linux MSHV (`x86_64`) | Windows WHP (`x86_64`) | macOS HVF (`aarch64`) | Verified Digest |
|---|---:|---:|---:|---:|---:|---|
| `pipeline-exec` | 1 | 2.196 (1.00x) | 2.008 (1.00x) | 2.058 (1.00x) | 1.848 (1.00x) | `0xbf7379622a8ac5ed` |
| `pipeline-exec` | 2 | 6.279 (0.35x) | 11.960 (0.17x) | 19.875 (0.10x) | 1.906 (0.95x) | `0xbf7379622a8ac5ed` |
| `pipeline-exec` | 4 | 6.462 (0.34x) | 23.671 (0.09x) | 28.422 (0.07x) | 1.775 (0.95x) | `0xbf7379622a8ac5ed` |
| `pipeline-exec` | 6 | 7.124 (0.30x) | 19.885 (0.10x) | 33.602 (0.06x) | 2.827 (0.64x) | `0xbf7379622a8ac5ed` |
| `pipeline-exec` | 8 | 6.573 (0.33x) | 18.575 (0.11x) | 32.865 (0.06x) | 2.978 (0.53x) | `0xbf7379622a8ac5ed` |
| `pipeline-pipe` | 1 | 2.858 (1.00x) | 2.913 (1.00x) | 3.006 (1.00x) | 2.561 (1.00x) | `0x80805fbe82324911` |
| `pipeline-pipe` | 2 | 2.371 (1.20x) | 2.822 (1.02x) | 6.662 (0.40x) | 1.827 (1.38x) | `0x80805fbe82324911` |
| `pipeline-pipe` | 4 | 1.840 (1.58x) | 2.540 (1.13x) | 4.135 (0.55x) | 1.397 (1.82x) | `0x80805fbe82324911` |
| `pipeline-pipe` | 6 | 1.974 (1.45x) | 2.515 (1.16x) | 9.222 (0.32x) | 1.469 (1.74x) | `0x80805fbe82324911` |
| `pipeline-pipe` | 8 | 1.909 (1.31x) | 2.721 (1.06x) | 24.569 (0.12x) | 1.543 (1.67x) | `0x80805fbe82324911` |
| `pipeline` | 1 | 5.678 (1.00x) | 5.581 (1.00x) | 5.791 (1.00x) | 4.358 (1.00x) | `0x80805fbe82324911` |
| `pipeline` | 2 | 10.329 (0.55x) | 19.981 (0.27x) | 31.119 (0.18x) | 3.760 (1.14x) | `0x80805fbe82324911` |
| `pipeline` | 4 | 9.448 (0.60x) | 29.918 (0.19x) | 33.143 (0.17x) | 3.333 (1.33x) | `0x80805fbe82324911` |
| `pipeline` | 6 | 11.039 (0.51x) | 29.656 (0.19x) | 38.681 (0.14x) | 3.916 (1.16x) | `0x80805fbe82324911` |
| `pipeline` | 8 | 11.071 (0.43x) | 28.423 (0.19x) | 43.497 (0.12x) | 4.019 (1.09x) | `0x80805fbe82324911` |

---

## 5. `HostSockRing` TCP, `2 MiB` THP, `futex`, & `1`-vCPU `Snapshot` Across Platforms

*(Opt-in diagnostic suites: p50 wall latency in ms at `c7f08785` and speedup relative to `ada50833`, followed by `net-tcp` `VirtqNotify` / `1`-vCPU `Host Steps` deltas.)*

### p50 Wall Latency (ms) & Speedup vs. `ada50833`

| Suite | vCPUs | Linux KVM (`x86_64`) | Linux MSHV (`x86_64`) | Windows WHP (`x86_64`) | macOS HVF (`aarch64`) | Verified Digest |
|---|---:|---:|---:|---:|---:|---|
| `mem` | 1 | 31.002 (0.97x) | 31.319 (1.01x) | 32.952 (1.01x) | 31.370 (0.93x) | `0xb63c5240547d06cc` |
| `mem` | 2 | 1.665 (17.06x) | 1.934 (14.51x) | 5.329 (5.90x) | 1.605 (20.10x) | `0xb63c5240547d06cc` |
| `mem` | 4 | 1.861 (18.41x) | 2.098 (15.76x) | 4.296 (9.35x) | 1.065 (33.26x) | `0xb63c5240547d06cc` |
| `mem` | 8 | 2.262 (18.27x) | 3.145 (12.82x) | 21.160 (2.28x) | 0.989 (38.10x) | `0xb63c5240547d06cc` |
| `futex` | 1 | 0.107 (1.22x) | 0.127 (0.99x) | 0.134 (1.40x) | 0.070 (1.03x) | `0x15cae58d05e95fde` |
| `futex` | 2 | 24.120 (0.06x) | 3.004 (0.79x) | 1.932 (1.21x) | 0.422 (0.82x) | `0x15cae58d05e95fde` |
| `futex` | 4 | 26.114 (0.99x) | 46.705 (1.03x) | 104.374 (1.00x) | 6.445 (1.07x) | `0x15cae58d05e95fde` |
| `futex` | 8 | 27.944 (1.04x) | 51.494 (0.99x) | 122.055 (0.96x) | 8.349 (0.94x) | `0x15cae58d05e95fde` |
| `net-tcp` | 1 | 1.918 (9.43x) | 2.926 (10.16x) | 6.177 (9.44x) | 2.849 (5.87x) | `0x5c7811fa3f1f9a43` |
| `net-tcp` | 2 | 2.961 (3.77x) | 5.501 (3.76x) | 24.300 (2.36x) | 2.655 (2.21x) | `0x5c7811fa3f1f9a43` |
| `net-tcp` | 4 | 3.777 (2.07x) | 5.919 (2.30x) | 21.690 (2.32x) | 2.446 (1.82x) | `0x5c7811fa3f1f9a43` |
| `net-tcp` | 8 | 4.707 (1.50x) | 6.978 (1.48x) | 20.754 (1.56x) | 3.142 (1.25x) | `0x5c7811fa3f1f9a43` |
| `snapshot-restore` | 1 | 1.390 (1.07x) | 3.181 (1.00x) | 13.729 (0.97x) | 1.054 (0.41x) | `0x600d5afecafe0001` |

### `HostSockRing` `net-tcp` `VirtqNotify` & `1`-vCPU `Host Steps` Reduction (`ada50833 -> c7f08785`)

| Suite | vCPUs | Linux KVM (`x86_64`) | Linux MSHV (`x86_64`) | Windows WHP (`x86_64`) | macOS HVF (`aarch64`) |
|---|---:|---|---|---|---|
| `net-tcp` | 1 | steps 4144 -> 169 (-95.9%) | steps 4144 -> 169 (-95.9%) | steps 4144 -> 167 (-96.0%) | steps 4160 -> 269 (-93.5%) |
| `net-tcp` | 2 | 5271 -> 619 (-88.3%) | 5487 -> 781 (-85.8%) | 5805 -> 979 (-83.1%) | 5102 -> 459 (-91.0%) |
| `net-tcp` | 4 | 5234 -> 1054 (-79.9%) | 5224 -> 1154 (-77.9%) | 5724 -> 1421 (-75.2%) | 4985 -> 837 (-83.2%) |
| `net-tcp` | 8 | 5169 -> 1915 (-63.0%) | 5080 -> 1824 (-64.1%) | 5244 -> 1993 (-62.0%) | 5000 -> 1477 (-70.5%) |

---

## 6. Linux `x86_64` KVM 1-to-1 `PausedMachine` v2 Live Move Reference

*(Supported on Linux `x86_64` KVM split-irqchip SMP including `MSR_KVM_STEAL_TIME` migration; see [`benchmarks/kvm-smp-report.md`](kvm-smp-report.md) for full lifecycle and sparse-page details.)*

| Suite | vCPUs | Startup (ms) | Capture p50 (ms) | Resume In-Place p50 (ms) | Restore Cold p50 (ms) | Move In-Place p50 / p99 (ms) | Sparse Payload (`32 MiB` Scratch) |
|---|---:|---:|---:|---:|---:|---:|---|
| `move` | 2 | 24.31 | 25.349 | 8.974 | 14.785 | 25.579 / 31.070 | 7669.3 KiB (4.27x, 76.6% saved) |
| `move` | 4 | 28.50 | 25.755 | 9.540 | 15.023 | 24.211 / 25.711 | 8189.5 KiB (4.00x, 75.0% saved) |
| `move` | 8 | 37.65 | 28.354 | 11.032 | 17.076 | 26.129 / 31.677 | 9182.0 KiB (3.57x, 72.0% saved) |
