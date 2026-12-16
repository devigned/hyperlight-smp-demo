# Cross-Platform Multi-vCPU Hypervisor Comparison: KVM, MSHV, WHP, & HVF

Side-by-side multi-vCPU performance, exit telemetry, and cold-boot comparison
across all four Hyperlight + Unikraft SMP backends (`1, 2, 4, 8` vCPUs):

- **Linux `x86_64` KVM:** [`benchmarks/kvm-smp-report.md`](kvm-smp-report.md)
- **Linux `x86_64` MSHV:** [`benchmarks/mshv-smp-report.md`](mshv-smp-report.md)
- **Windows `x86_64` WHP:** [`benchmarks/windows-whp-smp-report.md`](windows-whp-smp-report.md)
- **macOS `aarch64` HVF:** [`benchmarks/macos-hvf-smp-report.md`](macos-hvf-smp-report.md)

## 1. Testbed & Capability Matrix

All three `x86_64` hypervisors (`Linux KVM`, `Linux MSHV`, and `Windows WHP`)
were measured on the exact same cloud hardware SKU (`Azure Standard_D8ds_v5`,
`4` physical cores / `8` SMT hardware threads, `INTEL(R) XEON(R) PLATINUM
8573C`), executing the identical Unikraft SMP `elfloader` and static-PIE
`x86_64` guest machine code. `macOS HVF` was measured natively on `Apple M1 Max`
(`10` physical cores: `8` performance + `2` efficiency, no SMT) executing the
`aarch64` build of the same `#![no_std]` guest source.

| Dimension | Linux `x86_64` KVM | Linux `x86_64` MSHV | Windows `x86_64` WHP | macOS `aarch64` HVF |
|---|---|---|---|---|
| **Host OS / Kernel** | Linux `7.0.0-1020-azure` | Azure Linux 3.0 `6.18.58.mshv2-3.azl3` | Windows Server 2025 (`Windows 10.0.26100`) | macOS (`Darwin 27.2.0`) |
| **Hardware / Cores** | Xeon Platinum 8573C (`4C/8T`) | Xeon Platinum 8573C (`4C/8T`) | Xeon Platinum 8573C (`4C/8T`) | Apple M1 Max (`8P+2E`, `10C/10T`) |
| **Cargo Feature** | `--features kvm-smp` | `--features mshv-smp` | `--features whp-smp` | `--features hvf-smp` |
| **Guest Syscall ABI** | CPL0 `syscall` (`MSR_LSTAR`) | CPL0 `syscall` (`MSR_LSTAR`) | CPL0 `syscall` (`MSR_LSTAR`) | EL1 `svc #0` (`VBAR_EL1`) |
| **Guest CPU ID / Timer** | `RDTSCP` (`MSR_TSC_AUX`) / `RDTSC` | `RDTSCP` (`MSR_TSC_AUX`) / `RDTSC` | `RDTSCP` (`MSR_TSC_AUX`) / `RDTSC` | `TPIDRRO_EL0` / `CNTVCT_EL0` |
| **Cross-vCPU Wake / IPI** | Split-irqchip MSI (`KVM_SIGNAL_MSI`) | In-HV LAPIC (`InterruptRequest`) | Emulated xAPIC (`WHvRequestInterrupt`) | Software SGI + `hv_vcpu_exit` |
| **TLB Shootdown Path** | Batched xAPIC IPI (`defer[512]`) | Batched xAPIC IPI (`defer[512]`) | Batched xAPIC IPI (`defer[512]`) | Hardware `tlbi vmalle1is` (`0` IPIs) |
| **Sealed Initrd Backing** | `SealedKvmSmpInitrd` (`memfd`) | `SealedMshvSmpInitrd` (`user_mem`) | `SealedWhpSmpInitrd` (surrogate view) | `SealedHvfSmpInitrd` (`hv_vm_map`) |
| **2-VM `PausedMachine` Move** | Supported (`23.24–27.60 ms` p50) | Not supported (`--suite move` refused) | Not supported (`--suite move` refused) | Not supported (`1` VM/process limit) |
| **Output Digest Parity** | `28/28` exact match (`0` `-EIO`) | `28/28` exact match (`0` `-EIO`) | `28/28` exact match (`0` `-EIO`) | `28/28` exact match (`0` `-EIO`) |

---

## 2. Key Architectural Findings

1. **Identical Silicon Compute Parity (`compute` & `skew`):** On `1, 2, 4` vCPUs
   (one thread per physical Xeon core), Linux KVM (`97.065 / 49.965 / 25.483 ms`,
   `3.79x` at `4`v) and Linux MSHV (`96.257 / 49.668 / 25.361 ms`, `3.80x` at
   `4`v) execute within `<1%` of each other. Stepping from `4` to `8` vCPUs
   schedules two vCPUs per physical core across SMT siblings, lifting scaling to
   `5.81x` (`2,582.72 Mops/s`) on KVM and `5.48x` (`2,448.30 Mops/s`) on MSHV,
   and `6.47x` / `6.44x` on `skew`. Windows WHP tracks within `3–4%` at `1` vCPU
   (`100.220 ms`) and reaches `3.17x` (`4`v) / `4.66x` (`8`v) on `compute` and
   `3.24x` (`4`v) / `5.21x` (`8`v) on `skew` under Hyper-V root/child VP
   scheduling. `Apple M1 Max` (`8` dedicated performance cores) scales to `6.14x`
   (`compute`) and `6.98x` (`skew`). Every platform balances `skew` to
   `50% / 26% / 13%` hottest-vCPU share.
2. **Hardware Broadcast vs. IPI Shootdowns (`pipeline`):** `vfork` + `execve` +
   process exit tears down temporary address spaces across waves. `aarch64` HVF
   invalidates TLBs in hardware via `tlbi vmalle1is` without cross-vCPU IPIs
   (`SendIpi = 484 / 528 / 4,751`; p50 `18.025 / 50.160 / 111.214 ms` at
   `2 / 4 / 8`v). On `x86_64`, batched page-table shootdowns (`defer[512]`) keep
   Linux KVM (`51.336 / 92.378 / 133.857 ms`) and Linux MSHV (`51.448 / 81.894 /
   146.617 ms`) closely matched (`MSHV` `1.13x` faster at `4`v), while Windows
   WHP (`88.041 / 96.611 / 249.309 ms`) pays higher root-partition I/O-port +
   `WHvRequestInterrupt` turnaround when all `8` SMT threads contend.
3. **Host Filesystem & Socket Paths (`hostio` & `net`):** Inline virtqueue
   servicing holds `hostio` to `16` `Host Steps` on every platform. Linux KVM
   (`4.420 ms` p50, `14,555.44 ops/s`, `227.43 MiB/s`, `1.30x` at `4`v), Linux
   MSHV (`7.852 ms` p50, `7,759.30 ops/s`, `121.24 MiB/s`, `1.14x` at `4`v), and
   macOS HVF (`2.236 ms` p50 at `4`v, `21,272.25 ops/s` / `332.38 MiB/s` at `2`v)
   scale above `1` vCPU, whereas Windows WHP (`26.478–72.968 ms` p50) is bounded
   by per-file Win32/NTFS open/stat/read latency across `64` hostfs operations
   per iteration. On `net` (`1,024` B UDP echo), macOS HVF (`4.315 ms`,
   `13,781.87 dgrams/s`, `2.07x` at `8`v) and Linux MSHV (`11.425 ms`, `5,355.58
   dgrams/s`, `1.05x` at `8`v) scale positively with vCPU count, Linux KVM peaks
   at `8,831.74 dgrams/s` (`1`v) / `7,790.72 dgrams/s` (`8`v), and Windows WHP
   sustains `2,552.71 dgrams/s` (`1`v) / `1,320.48 dgrams/s` (`8`v).
4. **Quiescent Step Cost & Dormant-AP Elision (`idle-step`):** Every backend
   records `8` `VM Exits` across `8` quiescent steps (`1.0` exit/step) and
   elides `8 / 24 / 56` `Dormant AP Epochs` at `2 / 4 / 8` vCPUs, isolating raw
   single-VP hypervisor round-trip latency: `0.010–0.023 ms` (HVF),
   `0.023–0.042 ms` (KVM), `0.041–0.057 ms` (MSHV), and `0.117–0.178 ms` (WHP).
5. **Cold Partition Startup & Memory Population (`idle-step` & `python-boot`):**
   On identical Xeon hardware, **Linux MSHV creates multi-vCPU partitions
   `1.97x–2.14x` faster than Linux KVM** (`10.38–13.27 ms` vs. `22.21–26.08 ms`
   on `idle-step`) and **cold-boots `68.1 MiB` SMP CPython `1.16x–1.20x` faster
   than Linux KVM** (`257.26–267.14 ms` vs. `308.35–309.29 ms`) because MSHV
   pins and populates SLAT translations upfront during `mshv_user_mem_region`
   setup rather than taking `~5,400` demand EPT faults per cold boot (`~27,000`
   `pf_fixed` across `5` boots) during guest execution. Windows WHP fresh-boot
   latency (`177.79–240.62 ms` native; `1,659.11–1,747.67 ms` `python-boot`)
   reflects Win32 section commitment + shared `hyperlight_surrogate.exe`
   `WHvMapGpaRange` mapping across `256 MiB` scratch RAM on each fresh sandbox.
6. **Type-2 vs. Type-1 Host CPU Accounting:** On Linux (`KVM`, `MSHV`) and macOS
   (`HVF`), `getrusage(RUSAGE_SELF)` bills guest vCPU execution to the host
   process (`~100%` per active vCPU, up to `669%–770%` at `8`v). Under Windows
   Hyper-V (`WHP`), `GetProcessTimes` counts `15.625 ms` root-partition ticks
   and excludes uninterrupted child-partition VP time inside `HvCallDispatchVp`,
   measuring pure root-partition host/I/O work (`0.0–9.1%` on `compute`, vs.
   `62.5–87.4%` on `hostio`).

---

## 3. Side-by-Side 28-Cell Benchmark Tables

### p50 Wall Latency (ms) & Multi-vCPU Scaling vs. 1 vCPU

| Suite | vCPUs | Linux KVM (`x86_64`) | Linux MSHV (`x86_64`) | Windows WHP (`x86_64`) | macOS HVF (`aarch64`) | Verified Digest |
|---|---:|---:|---:|---:|---:|---|
| `compute` | 1 | 97.065 (1.00x) | 96.257 (1.00x) | 100.220 (1.00x) | 90.162 (1.00x) | `0xefde3c691f226b7d` |
| `compute` | 2 | 49.965 (1.94x) | 49.668 (1.94x) | 59.425 (1.68x) | 47.578 (1.90x) | `0xefde3c691f226b7d` |
| `compute` | 4 | 25.483 (3.79x) | 25.361 (3.80x) | 31.445 (3.17x) | 24.368 (3.71x) | `0xefde3c691f226b7d` |
| `compute` | 8 | 16.614 (5.81x) | 17.019 (5.48x) | 20.443 (4.66x) | 14.375 (6.14x) | `0xefde3c691f226b7d` |
| `skew` | 1 | 209.380 (1.00x) | 208.301 (1.00x) | 217.225 (1.00x) | 195.453 (1.00x) | `0x6af822981da6d9f6` |
| `skew` | 2 | 110.403 (1.90x) | 109.646 (1.90x) | 128.365 (1.74x) | 104.653 (1.87x) | `0x6af822981da6d9f6` |
| `skew` | 4 | 56.458 (3.71x) | 56.480 (3.69x) | 67.164 (3.24x) | 53.912 (3.62x) | `0x6af822981da6d9f6` |
| `skew` | 8 | 32.133 (6.47x) | 32.341 (6.44x) | 41.589 (5.21x) | 27.772 (6.98x) | `0x6af822981da6d9f6` |
| `pipeline` | 1 | 13.953 (1.00x) | 14.030 (1.00x) | 14.525 (1.00x) | 10.105 (1.00x) | `0x80805fbe82324911` |
| `pipeline` | 2 | 51.336 (0.27x) | 51.448 (0.27x) | 88.041 (0.17x) | 18.025 (0.56x) | `0x80805fbe82324911` |
| `pipeline` | 4 | 92.378 (0.15x) | 81.894 (0.17x) | 96.611 (0.14x) | 50.160 (0.21x) | `0x80805fbe82324911` |
| `pipeline` | 8 | 133.857 (0.10x) | 146.617 (0.10x) | 249.309 (0.04x) | 111.214 (0.09x) | `0x80805fbe82324911` |
| `hostio` | 1 | 5.719 (1.00x) | 9.386 (1.00x) | 26.478 (1.00x) | 4.216 (1.00x) | `0x53e7bd1dbb0a6f49` |
| `hostio` | 2 | 5.289 (1.08x) | 9.114 (1.04x) | 29.582 (0.93x) | 2.724 (1.44x) | `0x53e7bd1dbb0a6f49` |
| `hostio` | 4 | 4.420 (1.30x) | 7.852 (1.14x) | 31.535 (0.78x) | 2.236 (1.22x) | `0x53e7bd1dbb0a6f49` |
| `hostio` | 8 | 8.834 (0.65x) | 10.638 (0.79x) | 72.968 (0.34x) | 5.445 (0.83x) | `0x53e7bd1dbb0a6f49` |
| `net` | 1 | 7.228 (1.00x) | 12.473 (1.00x) | 21.305 (1.00x) | 9.057 (1.00x) | `0x6d323ed640f25384` |
| `net` | 2 | 10.317 (0.69x) | 23.025 (0.54x) | 45.845 (0.54x) | 7.196 (1.29x) | `0x6d323ed640f25384` |
| `net` | 4 | 9.315 (0.76x) | 13.184 (0.89x) | 49.559 (0.47x) | 5.743 (1.63x) | `0x6d323ed640f25384` |
| `net` | 8 | 8.146 (0.88x) | 11.425 (1.05x) | 43.606 (0.52x) | 4.315 (2.07x) | `0x6d323ed640f25384` |
| `idle-step` | 1 | 0.023 (1.00x) | 0.041 (1.00x) | 0.172 (1.00x) | 0.010 (1.00x) | `0x600d5afecafe0001` |
| `idle-step` | 2 | 0.040 (0.58x) | 0.055 (0.75x) | 0.168 (1.02x) | 0.018 (0.53x) | `0x600d5afecafe0001` |
| `idle-step` | 4 | 0.040 (0.58x) | 0.056 (0.75x) | 0.117 (1.46x) | 0.021 (0.37x) | `0x600d5afecafe0001` |
| `idle-step` | 8 | 0.042 (0.51x) | 0.057 (0.72x) | 0.178 (0.98x) | 0.023 (0.44x) | `0x600d5afecafe0001` |
| `python-boot` | 1 | 245.553 (1.00x) | 231.954 (1.00x) | 1659.114 (1.00x) | 115.251 (1.00x) | `0x000000000000006e` |
| `python-boot` | 2 | 308.349 (0.80x) | 257.259 (0.90x) | 1675.876 (1.00x) | 129.200 (0.87x) | `0x000000000000006e` |
| `python-boot` | 4 | 308.953 (0.80x) | 258.435 (0.90x) | 1702.334 (0.98x) | 130.145 (0.87x) | `0x000000000000006e` |
| `python-boot` | 8 | 309.291 (0.79x) | 267.143 (0.87x) | 1747.668 (0.95x) | 133.516 (0.85x) | `0x000000000000006e` |

### Aggregate Throughput Across Platforms

| Suite | vCPUs | Unit | Linux KVM (`x86_64`) | Linux MSHV (`x86_64`) | Windows WHP (`x86_64`) | macOS HVF (`aarch64`) |
|---|---:|---|---:|---:|---:|---:|
| `compute` | 1 | `Mops/s` | 444.16 | 447.13 | 429.64 | 476.30 |
| `compute` | 2 | `Mops/s` | 860.82 | 868.39 | 719.69 | 906.38 |
| `compute` | 4 | `Mops/s` | 1684.03 | 1698.02 | 1364.04 | 1767.68 |
| `compute` | 8 | `Mops/s` | 2582.72 | 2448.30 | 2000.81 | 2923.60 |
| `skew` | 1 | `Mops/s` | 448.92 | 451.23 | 418.80 | 480.77 |
| `skew` | 2 | `Mops/s` | 851.62 | 857.81 | 728.17 | 898.04 |
| `skew` | 4 | `Mops/s` | 1663.65 | 1665.05 | 1356.74 | 1739.54 |
| `skew` | 8 | `Mops/s` | 2905.22 | 2905.72 | 2181.14 | 3354.14 |
| `pipeline` | 1 | `pipelines/s` | 1145.28 | 1139.76 | 1097.31 | 1566.35 |
| `pipeline` | 2 | `pipelines/s` | 310.14 | 310.23 | 181.12 | 872.29 |
| `pipeline` | 4 | `pipelines/s` | 173.24 | 194.95 | 158.24 | 324.72 |
| `pipeline` | 8 | `pipelines/s` | 119.78 | 109.16 | 39.13 | 146.71 |
| `hostio` | 1 | `ops/s` | 11194.59 | 6802.11 | 2374.26 | 14794.07 |
| `hostio` | 2 | `ops/s` | 12055.83 | 7050.53 | 2203.14 | 21272.25 |
| `hostio` | 4 | `ops/s` | 14555.44 | 7759.30 | 1861.04 | 17993.69 |
| `hostio` | 8 | `ops/s` | 7250.16 | 5388.22 | 816.66 | 12259.95 |
| `net` | 1 | `dgrams/s` | 8831.74 | 5110.22 | 2552.71 | 6670.77 |
| `net` | 2 | `dgrams/s` | 6071.48 | 2748.55 | 1385.29 | 8625.74 |
| `net` | 4 | `dgrams/s` | 6676.88 | 4552.44 | 1194.56 | 10898.76 |
| `net` | 8 | `dgrams/s` | 7790.72 | 5355.58 | 1320.48 | 13781.87 |
| `idle-step` | 1 | `steps/s` | 40730.29 | 23279.97 | 5734.36 | 88970.94 |
| `idle-step` | 2 | `steps/s` | 23509.98 | 17559.57 | 5853.94 | 47512.99 |
| `idle-step` | 4 | `steps/s` | 23569.13 | 17375.85 | 8377.84 | 33200.81 |
| `idle-step` | 8 | `steps/s` | 20636.75 | 16860.60 | 5591.67 | 39064.03 |
| `python-boot` | 1 | `boots/s` | 3.93 | 4.26 | 0.59 | 8.65 |
| `python-boot` | 2 | `boots/s` | 3.14 | 3.85 | 0.59 | 7.55 |
| `python-boot` | 4 | `boots/s` | 3.14 | 3.82 | 0.58 | 7.54 |
| `python-boot` | 8 | `boots/s` | 3.09 | 3.70 | 0.56 | 7.36 |

### Cold-Boot Startup Latency (ms)

| Suite | vCPUs | Linux KVM (`x86_64`) | Linux MSHV (`x86_64`) | Windows WHP (`x86_64`) | macOS HVF (`aarch64`) |
|---|---:|---:|---:|---:|---:|
| `idle-step` | 1 | 10.35 | 9.29 | 178.55 | 2.80 |
| `idle-step` | 2 | 22.21 | 10.38 | 177.79 | 5.74 |
| `idle-step` | 4 | 22.65 | 11.21 | 187.10 | 6.17 |
| `idle-step` | 8 | 26.08 | 13.27 | 240.62 | 6.50 |
| `python-boot` | 1 | 245.55 | 231.95 | 1659.11 | 115.25 |
| `python-boot` | 2 | 308.35 | 257.26 | 1675.88 | 129.20 |
| `python-boot` | 4 | 308.95 | 258.44 | 1702.33 | 130.14 |
| `python-boot` | 8 | 309.29 | 267.14 | 1747.67 | 133.52 |

### Per-Port SMP Telemetry (`VM Exits / SendIpi / Dormant AP Epochs`)

| Suite | vCPUs | Linux KVM (`x86_64`) | Linux MSHV (`x86_64`) | Windows WHP (`x86_64`) | macOS HVF (`aarch64`) |
|---|---:|---:|---:|---:|---:|
| `compute` | 2 | 48 / 24 / 0 | 60 / 34 / 0 | 54 / 30 / 0 | 43 / 16 / 0 |
| `compute` | 4 | 122 / 66 / 0 | 120 / 64 / 0 | 119 / 62 / 0 | 116 / 38 / 0 |
| `compute` | 8 | 249 / 127 / 0 | 252 / 129 / 0 | 247 / 127 / 0 | 196 / 65 / 0 |
| `skew` | 2 | 103 / 79 / 0 | 119 / 87 / 0 | 106 / 78 / 0 | 58 / 20 / 0 |
| `skew` | 4 | 241 / 177 / 0 | 237 / 174 / 0 | 246 / 186 / 0 | 112 / 35 / 0 |
| `skew` | 8 | 457 / 332 / 0 | 463 / 335 / 0 | 590 / 442 / 0 | 249 / 112 / 0 |
| `pipeline` | 2 | 3319 / 3113 / 0 | 3225 / 2879 / 0 | 3348 / 3062 / 0 | 1372 / 484 / 0 |
| `pipeline` | 4 | 4781 / 3914 / 0 | 4851 / 3952 / 0 | 4032 / 3444 / 0 | 1397 / 528 / 0 |
| `pipeline` | 8 | 14295 / 8686 / 0 | 11117 / 6993 / 0 | 9260 / 6102 / 0 | 12567 / 4751 / 0 |
| `hostio` | 2 | 1696 / 161 / 4 | 1912 / 306 / 0 | 1894 / 230 / 4 | 1713 / 68 / 16 |
| `hostio` | 4 | 2210 / 402 / 39 | 2409 / 510 / 32 | 2499 / 544 / 36 | 2364 / 319 / 48 |
| `hostio` | 8 | 3196 / 981 / 105 | 3331 / 984 / 103 | 2944 / 784 / 102 | 3971 / 915 / 112 |
| `net` | 2 | 2233 / 331 / 786 | 3001 / 811 / 300 | 2391 / 479 / 564 | 2746 / 287 / 1099 |
| `net` | 4 | 2765 / 661 / 960 | 2619 / 631 / 336 | 2594 / 632 / 699 | 2894 / 464 / 1768 |
| `net` | 8 | 2862 / 740 / 1309 | 2650 / 688 / 721 | 2719 / 722 / 1023 | 3305 / 638 / 1406 |
| `idle-step` | 2 | 8 / 0 / 8 | 8 / 0 / 8 | 8 / 0 / 8 | 8 / 0 / 8 |
| `idle-step` | 4 | 8 / 0 / 24 | 8 / 0 / 24 | 8 / 0 / 24 | 8 / 0 / 24 |
| `idle-step` | 8 | 8 / 0 / 56 | 8 / 0 / 56 | 8 / 0 / 56 | 8 / 0 / 56 |
| `python-boot` | 2 | 221 / 68 / 0 | 207 / 61 / 0 | 234 / 74 / 0 | 185 / 20 / 0 |
| `python-boot` | 4 | 247 / 71 / 0 | 229 / 62 / 0 | 243 / 68 / 0 | 227 / 26 / 0 |
| `python-boot` | 8 | 285 / 70 / 20 | 278 / 66 / 20 | 277 / 65 / 20 | 297 / 36 / 20 |

### Host Process CPU Time (`User + Sys`) & `% of Wall`

*(Note: Linux `getrusage` and macOS `getrusage` include guest vCPU runtime; Windows `GetProcessTimes` counts root-partition ticks only, excluding uninterrupted Hyper-V child-VP execution.)*

| Suite | vCPUs | Linux KVM (`x86_64`) | Linux MSHV (`x86_64`) | Windows WHP (`x86_64`) | macOS HVF (`aarch64`) |
|---|---:|---:|---:|---:|---:|
| `compute` | 1 | 777.55 ms (100.0%) | 772.31 ms (100.0%) | 31.25 ms (3.9%) | 722.00 ms (99.6%) |
| `compute` | 2 | 780.57 ms (194.6%) | 793.47 ms (199.6%) | 15.62 ms (3.3%) | 741.88 ms (194.8%) |
| `compute` | 4 | 799.64 ms (390.0%) | 794.06 ms (390.5%) | 0.00 ms (0.0%) | 759.61 ms (388.9%) |
| `compute` | 8 | 926.39 ms (693.0%) | 974.31 ms (690.9%) | 15.62 ms (9.1%) | 790.35 ms (669.3%) |
| `skew` | 1 | 1676.53 ms (100.0%) | 1667.78 ms (100.0%) | 0.00 ms (0.0%) | 1562.18 ms (99.8%) |
| `skew` | 2 | 1766.00 ms (199.8%) | 1752.87 ms (199.8%) | 15.62 ms (1.5%) | 1669.38 ms (199.2%) |
| `skew` | 4 | 1759.72 ms (389.0%) | 1742.95 ms (385.6%) | 0.00 ms (0.0%) | 1671.81 ms (386.4%) |
| `skew` | 8 | 1993.74 ms (769.7%) | 1987.61 ms (767.5%) | 93.75 ms (27.2%) | 1691.50 ms (753.9%) |
| `pipeline` | 1 | 112.01 ms (100.2%) | 112.32 ms (100.0%) | 0.00 ms (0.0%) | 81.63 ms (99.9%) |
| `pipeline` | 2 | 812.95 ms (197.0%) | 806.43 ms (195.5%) | 46.88 ms (6.6%) | 282.01 ms (192.2%) |
| `pipeline` | 4 | 2873.62 ms (388.9%) | 2513.72 ms (382.9%) | 171.88 ms (21.2%) | 1526.68 ms (387.3%) |
| `pipeline` | 8 | 7611.59 ms (712.3%) | 8351.36 ms (712.2%) | 765.62 ms (23.4%) | 6239.45 ms (715.2%) |
| `hostio` | 1 | 45.92 ms (100.4%) | 75.39 ms (100.2%) | 140.62 ms (65.2%) | 34.56 ms (99.9%) |
| `hostio` | 2 | 80.96 ms (190.6%) | 127.39 ms (175.4%) | 203.12 ms (87.4%) | 46.27 ms (192.2%) |
| `hostio` | 4 | 120.94 ms (343.8%) | 203.39 ms (308.2%) | 171.88 ms (62.5%) | 84.72 ms (297.7%) |
| `hostio` | 8 | 460.08 ms (651.5%) | 455.63 ms (479.5%) | 531.25 ms (84.7%) | 256.77 ms (614.8%) |
| `net` | 1 | 62.24 ms (107.4%) | 103.84 ms (103.6%) | 93.75 ms (46.7%) | 62.17 ms (81.0%) |
| `net` | 2 | 118.74 ms (140.8%) | 259.54 ms (139.3%) | 203.12 ms (55.0%) | 82.60 ms (139.2%) |
| `net` | 4 | 148.22 ms (193.3%) | 222.54 ms (197.9%) | 250.00 ms (58.3%) | 94.23 ms (200.6%) |
| `net` | 8 | 196.98 ms (299.7%) | 258.77 ms (270.7%) | 203.12 ms (52.4%) | 130.02 ms (350.0%) |
| `idle-step` | 1 | 0.34 ms (173.6%) | 0.42 ms (122.8%) | 0.00 ms (0.0%) | 0.09 ms (104.5%) |
| `idle-step` | 2 | 0.54 ms (157.8%) | 0.54 ms (118.1%) | 0.00 ms (0.0%) | 0.17 ms (103.9%) |
| `idle-step` | 4 | 0.57 ms (167.0%) | 0.55 ms (119.0%) | 0.00 ms (0.0%) | 0.20 ms (83.0%) |
| `idle-step` | 8 | 0.72 ms (185.0%) | 0.57 ms (121.0%) | 0.00 ms (0.0%) | 0.21 ms (101.6%) |
| `python-boot` | 1 | 1234.81 ms (97.1%) | 1172.39 ms (100.0%) | 1906.25 ms (22.5%) | 577.47 ms (99.9%) |
| `python-boot` | 2 | 1567.05 ms (98.3%) | 1306.93 ms (100.7%) | 2078.12 ms (24.5%) | 656.30 ms (99.1%) |
| `python-boot` | 4 | 1568.60 ms (98.5%) | 1322.61 ms (101.1%) | 1781.25 ms (20.7%) | 659.43 ms (99.5%) |
| `python-boot` | 8 | 1615.00 ms (99.9%) | 1377.11 ms (101.9%) | 2140.62 ms (24.1%) | 680.35 ms (100.2%) |

---

## 4. Linux `x86_64` KVM 1-to-1 `PausedMachine` Live Move Reference

*(Supported on Linux `x86_64` KVM split-irqchip SMP; see [`benchmarks/kvm-smp-report.md`](kvm-smp-report.md) for full lifecycle and sparse-page details.)*

| Suite | vCPUs | Startup (ms) | Capture p50 (ms) | Resume In-Place p50 (ms) | Restore Cold p50 (ms) | Move In-Place p50 / p99 (ms) | Sparse Payload (`32 MiB` Scratch) |
|---|---:|---:|---:|---:|---:|---:|---|
| `move` | 2 | 21.29 | 26.402 | 9.121 | 15.596 | 24.239 / 29.408 | 7528.9 KiB (4.35x, 77.0% saved) |
| `move` | 4 | 23.10 | 25.044 | 9.435 | 15.791 | 23.236 / 26.051 | 7925.1 KiB (4.13x, 75.8% saved) |
| `move` | 8 | 25.02 | 27.772 | 10.779 | 17.095 | 27.601 / 33.539 | 8729.5 KiB (3.75x, 73.4% saved) |
