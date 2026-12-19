# Linux KVM Multi-vCPU Benchmark Report: Baseline vs. Optimized SMP

Measured end-to-end performance comparison across `1, 2, 4, 8` vCPUs on Linux
x86-64 KVM (`enable_apicv=N`), comparing the stopped-machine correctness
baseline against the optimized ABI-14 multi-vCPU host/guest stack. For
side-by-side comparison with Linux MSHV, Windows WHP, and macOS HVF, see
[`benchmarks/cross-platform-smp-comparison.md`](cross-platform-smp-comparison.md).

## Testbed and Dependency Tuples

- **Host OS / Kernel:** `linux` / `x86_64` (`7.0.0-1020-azure`)
- **Processor:** `INTEL(R) XEON(R) PLATINUM 8573C` (`Azure Standard_D8ds_v5`: `4` physical cores / `8` SMT threads, `enable_apicv=N`)
- **Compiler:** `rustc 1.100.1` (`--release --features kvm-smp`)
- **CPython Initrd (Baseline):** `python-conformance.cpio` (`71,412,736` B, SHA-256 `c355a2cf5d2eeb83fa278c288090c9520843d2f28224d9260f7c9eb93b3a5330`)
- **CPython Initrd (Optimized):** `python-conformance.cpio` (`71,410,688` B, SHA-256 `2e399c8770cc263d2bc2f7740d70eac0938bb715dfbaab50bf5c06b5cebdfa31`)

| Component | Baseline Revision | Optimized Revision |
|---|---|---|
| `devigned/hyperlight-unikraft` | `91f27a00f019ec431f8bbc97c39eb4869753ffeb` | `c7f08785320d9fc28dee4314df007b58009cb6b8` |
| `devigned/hyperlight` | `6dac532ab75e7ca8f02220cafa52df80246d9d37` | `96eced2d47ebf8904e1bcb3121536b0b4efb8407` |
| `devigned/unikraft` | `d78e7f834eafe14af819455ed0d649489e8d9d5e` | `99dd4295300daddb532731d89119027178332496` |
| `devigned/app-elfloader` | `36b0fd40c80e1cdef4a98bc2dd91a70f2f944655` | `3882accb0891d2afbe7a700eb5c12d41712f961c` |
| `elfloader_hyperlight-x86_64` | `084f73dc…` (`978,504` B) | `67bb310f…` (`1,109,976` B) |
| `smp_showcase_guest-x86_64` | `3dfcaad4…` (`51,344` B) | `c20200e9…` (`74,232` B, adds opt-in diagnostic controls) |

## Architectural Optimizations Evaluated

1. **Lazy `68 KiB` `HostSockRing` Scratch TCP Stream Rings (`SNAPSHOT_CONTRACT = 18`):**
   Connected `SOCK_STREAM` TCP sockets lazily bind a disjoint `17`-page
   (`69,632` B: `4 KiB` cacheline-padded header + `32 KiB` RX + `32 KiB` TX)
   user-scratch ring via `net_stream_ring_bind`, draining TX and refilling RX
   through lock-free `SeqCst` Dekker cursors and `0xf4` PV IRQ wakeups with
   zero `net_recvfrom` `VirtqNotify` exits. On `net-tcp` (`256 × 1,024`-byte
   pipelined TCP frames/iter), `c7f08785` speeds up `1, 2, 4, 8` vCPUs by
   **`9.43x / 3.77x / 2.07x / 1.50x`**
   relative to `ada50833` (`1.918 / 2.961 / 3.777 / 4.707 ms`),
   cutting per-port `VirtqNotify` exits **`-88.3% / -79.9% / -63.0%`**
   on `2 / 4 / 8` vCPUs (`5,271 -> 619`, `5,234 -> 1,054`, `5,169 -> 1,915`) and
   kernel `KVM Exits` **`-92.0%`** at `1` vCPU (`4,226 -> 336`, `131987.07 frames/s`, `257.79 MiB/s`).
2. **Scoped `2 MiB` Opportunistic Anonymous THP & `2 MiB`-Aligned Scratch Zones:**
   Aligns the primary `ukfallocbuddy` zone in `ukplat_mem_init` to `2 MiB`
   while serving early `4 KiB` allocations from the leading prefix, and maps
   `>= 4 MiB` SMP anonymous VMAs (`ukplat_smp_count() > 1`), `MAP_SHARED`
   arenas, and `MADV_HUGEPAGE` regions with `2 MiB` pages (preserving `4 KiB`
   granularity on `1`-vCPU `Snapshot` sandboxes). On `mem` (`64 MiB` `mmap` +
   `16,384` page touches + `munmap`), `2, 4, 8`-vCPU latency drops
   **`17.06x / 18.41x / 18.27x`**
   relative to `ada50833` (`1.665 / 1.861 / 2.262 ms`,
   peaking at **`32225.25 MiB/s`** at `4` vCPUs), cutting
   kernel `KVM Exits` `-66.0%` to `-70.3%` and host CPU `-93.3%` to `-95.6%`.
3. **KVM Steal-Time Preemption Yield (`MSR_KVM_STEAL_TIME`), `4..64 KiB` VMA Recycle Cache, & Lazy `owner->cpumask` Shrink:**
   Registers `MSR_KVM_STEAL_TIME` (`0x4b56_4d03`) per vCPU and issues
   `KVM_HC_SCHED_YIELD` (`11`) when a TLB-shootdown target or spinlock holder
   is marked `KVM_VCPU_PREEMPTED`, shrinks `process_mmap_owner` CPU masks across
   per-CPU TLB flush generations, recycles `4..64 KiB` private RW anonymous
   VMAs with deferred zombie VMA freeing, and adds `10 µs` runqueue wait
   hysteresis (`SCHEDCOOP_STEAL_MIN_WAIT_NS`) atop the zero-lock `deliver.c`
   signal fast path and spinlock `pipe.c` rings. On `8`-vCPU `pipeline`, p50
   reaches `10.937 ms` (**`14.91x`**
   faster than baseline `163.107 ms`; `1.06x` faster than `ada50833` with
   `-6.1%` fewer `KVM Exits`, `19,839 -> 18,620`), while `8`-vCPU
   `pipeline-exec` throughput rises `+33.7%` (`5,436.64 -> 7,267.08 execs/s`,
   `-12.9%` `KVM Exits`, `-25.7%` host CPU).
4. **Persistent `ApPool`, Dormant-AP Elision, Immediate `hl_async_enqueue`, & Concurrent UDP Reactor:**
   Holds quiescent `idle-step` to `8` KVM exits (`1.0` exit/step,
   `0.020–0.030 ms` p50, **`40.83x`**
   faster at `8`v), scales `hostio` positively across `2, 4, 8` vCPUs
   (`1.28x / 1.81x / 1.69x`,
   `19273.02 ops/s` / `301.14 MiB/s` at `4`v;
   `30.13x` vs. baseline at `8`v), and
   scales `net` across `2, 4, 8` vCPUs (`2.53x / 2.90x / 2.68x`,
   `29859.80 dgrams/s` at `4`v; `31.71x` vs. baseline at `8`v).
5. **`PausedMachine` v2 (`MSR_KVM_STEAL_TIME` Migration), `2 MiB` THP Initrd, & `KVM_PRE_FAULT_MEMORY`:**
   Extends `STOPPED_MOVE_MSR_MANIFEST` (`PausedMachine` v2) to preserve and
   re-arm `MSR_KVM_STEAL_TIME` (`0x4b56_4d03`) across live moves and cold
   restores. On `move` (`32 MiB` scratch), in-place live move p50 holds at
   `24.211–26.129 ms` (`26.129 ms` at `8`v, `-7.1%` vs.
   `ada50833`) and cold restore p50 improves to `14.785–17.076 ms`
   (`-4.3%` to `-7.7%`). On `2, 4, 8`-vCPU `python-boot`, `pf_fixed` Stage-2 EPT
   faults drop `-94.3% / -93.2% / -91.0%` vs. baseline (`5,026 / 6,025 / 8,005`
   across `5` boots) and cold-boot p50 reaches `271.407 / 276.493 / 298.407 ms`
   (`1.83x / 1.79x / 1.67x` vs. baseline).

---

## Optimized Suite Measurements (`c7f08785` + `96eced2d` + `99dd4295` + `3882accb`)

### Latency, Throughput, and Multi-vCPU Scaling

| Suite | vCPUs | Iters | min (ms) | p50 (ms) | p95 (ms) | p99 (ms) | Throughput | MiB/s | Scale vs 1v | CPUs | Digest |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---|---|
| `compute` | 1 | 8 | 96.596 | 97.261 | 99.156 | 99.156 | 441.28 Mops/s | 10.23 | 1.00x | `0x1` | `0xefde3c691f226b7d` |
| `compute` | 2 | 8 | 50.215 | 50.385 | 50.678 | 50.678 | 856.14 Mops/s | 19.84 | 1.94x | `0x3` | `0xefde3c691f226b7d` |
| `compute` | 4 | 8 | 25.293 | 25.668 | 29.139 | 29.139 | 1628.88 Mops/s | 37.74 | 3.69x | `0xf` | `0xefde3c691f226b7d` |
| `compute` | 8 | 8 | 15.972 | 16.226 | 34.376 | 34.376 | 2168.92 Mops/s | 50.26 | 4.92x | `0xff` | `0xefde3c691f226b7d` |
| `skew` | 1 | 8 | 210.874 | 211.815 | 214.904 | 214.904 | 443.02 Mops/s | 11.19 | 1.00x | `0x1` | `0x6af822981da6d9f6` |
| `skew` | 2 | 8 | 110.907 | 111.233 | 111.611 | 111.611 | 845.42 Mops/s | 21.34 | 1.91x | `0x3` | `0x6af822981da6d9f6` |
| `skew` | 4 | 8 | 56.437 | 56.476 | 56.947 | 56.947 | 1662.59 Mops/s | 41.98 | 3.75x | `0xf` | `0x6af822981da6d9f6` |
| `skew` | 8 | 8 | 32.367 | 33.023 | 47.967 | 47.967 | 2536.33 Mops/s | 64.04 | 5.73x | `0xff` | `0x6af822981da6d9f6` |
| `pipeline` | 1 | 8 | 5.660 | 5.708 | 5.863 | 5.863 | 2788.32 pipelines/s | 87.14 | 1.00x | `0x1` | `0x80805fbe82324911` |
| `pipeline` | 2 | 8 | 10.266 | 10.502 | 10.905 | 10.905 | 1517.94 pipelines/s | 47.44 | 0.54x | `0x3` | `0x80805fbe82324911` |
| `pipeline` | 4 | 8 | 9.093 | 9.247 | 10.124 | 10.124 | 1701.39 pipelines/s | 53.17 | 0.61x | `0xf` | `0x80805fbe82324911` |
| `pipeline` | 8 | 8 | 10.582 | 10.937 | 14.400 | 14.400 | 1387.60 pipelines/s | 43.36 | 0.50x | `0xff` | `0x80805fbe82324911` |
| `hostio` | 1 | 8 | 5.317 | 5.363 | 7.163 | 7.163 | 10666.20 ops/s | 166.66 | 1.00x | `0x1` | `0x53e7bd1dbb0a6f49` |
| `hostio` | 2 | 8 | 3.830 | 4.717 | 5.363 | 5.363 | 13672.21 ops/s | 213.63 | 1.28x | `0x3` | `0x53e7bd1dbb0a6f49` |
| `hostio` | 4 | 8 | 3.073 | 3.268 | 3.600 | 3.600 | 19273.02 ops/s | 301.14 | 1.81x | `0xf` | `0x53e7bd1dbb0a6f49` |
| `hostio` | 8 | 8 | 3.380 | 3.406 | 3.885 | 3.885 | 18046.96 ops/s | 281.98 | 1.69x | `0xff` | `0x53e7bd1dbb0a6f49` |
| `net` | 1 | 8 | 4.873 | 6.491 | 6.622 | 6.622 | 10282.04 dgrams/s | 20.08 | 1.00x | `0x1` | `0x6d323ed640f25384` |
| `net` | 2 | 8 | 1.842 | 2.050 | 5.269 | 5.269 | 26059.46 dgrams/s | 50.90 | 2.53x | `0x3` | `0x6d323ed640f25384` |
| `net` | 4 | 8 | 1.860 | 2.016 | 2.540 | 2.540 | 29859.80 dgrams/s | 58.32 | 2.90x | `0xf` | `0x6d323ed640f25384` |
| `net` | 8 | 8 | 2.000 | 2.285 | 2.663 | 2.663 | 27563.35 dgrams/s | 53.83 | 2.68x | `0xff` | `0x6d323ed640f25384` |
| `idle-step` | 1 | 8 | 0.020 | 0.020 | 0.024 | 0.024 | 45519.72 steps/s | 0.00 | 1.00x | `0x1` | `0x600d5afecafe0001` |
| `idle-step` | 2 | 8 | 0.028 | 0.029 | 0.039 | 0.039 | 31736.33 steps/s | 0.00 | 0.70x | `0x1` | `0x600d5afecafe0001` |
| `idle-step` | 4 | 8 | 0.028 | 0.028 | 0.040 | 0.040 | 32044.22 steps/s | 0.00 | 0.70x | `0x1` | `0x600d5afecafe0001` |
| `idle-step` | 8 | 8 | 0.029 | 0.030 | 0.038 | 0.038 | 30981.93 steps/s | 0.00 | 0.68x | `0x1` | `0x600d5afecafe0001` |
| `move` | 2 | 24 | 22.982 | 34.298 | 42.027 | 42.717 | 29.79 moves/s | 59.57 | - | `0x3` | `0xbeddaeca547491e9` |
| `move` | 4 | 24 | 23.386 | 35.188 | 41.893 | 43.337 | 30.19 moves/s | 60.38 | - | `0xf` | `0xbeddaeca547491e9` |
| `move` | 8 | 24 | 24.798 | 39.271 | 46.793 | 52.494 | 26.53 moves/s | 53.06 | - | `0xff` | `0xbeddaeca547491e9` |
| `python-boot` | 1 | 5 | 247.220 | 248.468 | 301.298 | 301.298 | 3.69 boots/s | 0.00 | 1.00x | `0x1` | `0x000000000000006e` |
| `python-boot` | 2 | 5 | 269.899 | 271.407 | 275.610 | 275.610 | 3.59 boots/s | 0.00 | 0.97x | `0x3` | `0x000000000000006e` |
| `python-boot` | 4 | 5 | 275.700 | 276.493 | 276.953 | 276.953 | 3.50 boots/s | 0.00 | 0.95x | `0xf` | `0x000000000000006e` |
| `python-boot` | 8 | 5 | 290.574 | 298.407 | 314.268 | 314.268 | 3.22 boots/s | 0.00 | 0.87x | `0xff` | `0x000000000000006e` |

### Host Process CPU vs. KVM Hardware Exits vs. Host Steps

| Suite | vCPUs | User+Sys CPU (ms) | CPU % Wall | Host Steps | Host CBs | KVM Exits | IO Exits | Halt Exits | IRQ Exits | Sig Exits | TLB Flush | PF Fixed |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `compute` | 1 | 782.61 | 100.0% | 8 | 0 | 791 | 8 | 0 | 783 | 0 | 0 | 0 |
| `compute` | 2 | 786.08 | 194.9% | 8 | 0 | 881 | 48 | 0 | 799 | 0 | 0 | 0 |
| `compute` | 4 | 793.00 | 374.1% | 8 | 0 | 1156 | 146 | 0 | 863 | 0 | 2 | 0 |
| `compute` | 8 | 971.16 | 610.1% | 8 | 0 | 2296 | 277 | 0 | 1242 | 0 | 14 | 0 |
| `skew` | 1 | 1698.79 | 100.0% | 8 | 0 | 1723 | 8 | 0 | 1715 | 0 | 2 | 0 |
| `skew` | 2 | 1703.90 | 191.4% | 8 | 0 | 2028 | 132 | 0 | 1774 | 0 | 1 | 0 |
| `skew` | 4 | 1711.18 | 378.0% | 8 | 0 | 2878 | 281 | 0 | 2106 | 0 | 0 | 0 |
| `skew` | 8 | 2039.86 | 687.5% | 8 | 0 | 8656 | 531 | 0 | 3705 | 0 | 5 | 2 |
| `pipeline` | 1 | 46.11 | 100.4% | 8 | 0 | 822 | 8 | 0 | 44 | 0 | 0 | 2 |
| `pipeline` | 2 | 162.74 | 193.0% | 8 | 0 | 6167 | 1736 | 0 | 1351 | 0 | 0 | 6 |
| `pipeline` | 4 | 267.80 | 356.0% | 8 | 0 | 9754 | 2150 | 0 | 2342 | 0 | 1 | 6 |
| `pipeline` | 8 | 528.54 | 573.0% | 8 | 0 | 18620 | 5450 | 0 | 3499 | 0 | 22 | 6 |
| `hostio` | 1 | 48.17 | 100.3% | 16 | 16 | 1579 | 1560 | 0 | 19 | 0 | 1 | 0 |
| `hostio` | 2 | 67.43 | 180.1% | 15 | 16 | 2481 | 1934 | 0 | 59 | 1 | 1 | 0 |
| `hostio` | 4 | 75.21 | 283.1% | 16 | 16 | 3113 | 2240 | 0 | 79 | 0 | 1 | 0 |
| `hostio` | 8 | 114.02 | 401.9% | 15 | 16 | 4352 | 2771 | 0 | 156 | 0 | 2 | 0 |
| `net` | 1 | 60.99 | 122.5% | 1056 | 0 | 1089 | 1072 | 0 | 17 | 0 | 0 | 0 |
| `net` | 2 | 38.70 | 197.0% | 9 | 0 | 1314 | 1248 | 0 | 16 | 0 | 2 | 0 |
| `net` | 4 | 48.16 | 280.9% | 8 | 0 | 1563 | 1439 | 0 | 16 | 0 | 2 | 0 |
| `net` | 8 | 74.56 | 401.4% | 8 | 0 | 2083 | 1714 | 0 | 52 | 0 | 46 | 0 |
| `idle-step` | 1 | 0.30 | 170.7% | 8 | 0 | 8 | 8 | 0 | 0 | 0 | 0 | 0 |
| `idle-step` | 2 | 0.44 | 175.3% | 8 | 0 | 8 | 8 | 0 | 0 | 0 | 0 | 0 |
| `idle-step` | 4 | 0.50 | 200.7% | 8 | 0 | 8 | 8 | 0 | 0 | 0 | 0 | 0 |
| `idle-step` | 8 | 0.58 | 224.6% | 8 | 0 | 8 | 8 | 0 | 0 | 0 | 0 | 0 |
| `move` | 2 | 782.86 | 85.5% | 25 | 0 | 14810 | 3135 | 0 | 3072 | 2 | 96 | 2493 |
| `move` | 4 | 943.53 | 105.0% | 25 | 0 | 19333 | 2704 | 0 | 4538 | 0 | 192 | 2832 |
| `move` | 8 | 3454.77 | 263.4% | 25 | 0 | 32466 | 3563 | 0 | 8645 | 0 | 435 | 3516 |
| `python-boot` | 1 | 1302.29 | 96.2% | 5 | 0 | 26734 | 115 | 0 | 1058 | 0 | 10 | 25205 |
| `python-boot` | 2 | 1373.60 | 98.6% | 5 | 0 | 8965 | 268 | 0 | 1307 | 0 | 21 | 5026 |
| `python-boot` | 4 | 1400.27 | 98.2% | 5 | 0 | 10531 | 304 | 0 | 1338 | 0 | 42 | 6025 |
| `python-boot` | 8 | 1533.56 | 98.8% | 5 | 0 | 13729 | 358 | 0 | 1502 | 0 | 89 | 8005 |

### Work-Stealing Balance (`skew`)

| vCPUs | Baseline Hottest vCPU Share | Optimized Hottest vCPU Share | Ideal Share | Baseline vs 1v | Optimized vs 1v |
|---:|---:|---:|---:|---:|---:|
| 1 | 100% | 100% | 100.0% | 1.00x | 1.00x |
| 2 | 89% | 50% | 50.0% | 1.12x | 1.91x |
| 4 | 84% | 26% | 25.0% | 1.19x | 3.75x |
| 8 | 42% | 13% | 12.5% | 2.18x | 5.73x |

### `PausedMachine` Live Move & Cold-Boot Lifecycle Breakdown

| Suite | vCPUs | Startup (ms) | Capture p50 (ms) | Resume In-Place p50 (ms) | Restore Cold p50 (ms) | Move In-Place p50 / p99 (ms) | Meta (KiB) | Sparse Img (KiB) | Sparse Scratch (KiB) | Total (KiB) | Sparse Ratio |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `idle-step` | 1 | 9.29 | - | - | - | - | - | - | - | - | - |
| `idle-step` | 2 | 25.60 | - | - | - | - | - | - | - | - | - |
| `idle-step` | 4 | 30.80 | - | - | - | - | - | - | - | - | - |
| `idle-step` | 8 | 40.42 | - | - | - | - | - | - | - | - | - |
| `move` | 2 | 24.31 | 25.349 | 8.974 | 14.785 | 25.579 / 31.070 | 32.8 | 1224.2 | 6412.3 | 7669.3 | 4.27x (76.6% saved) |
| `move` | 4 | 28.50 | 25.755 | 9.540 | 15.023 | 24.211 / 25.711 | 57.0 | 1280.2 | 6852.3 | 8189.5 | 4.00x (75.0% saved) |
| `move` | 8 | 37.65 | 28.354 | 11.032 | 17.076 | 26.129 / 31.677 | 105.3 | 1388.4 | 7688.3 | 9182.0 | 3.57x (72.0% saved) |
| `python-boot` | 1 | 248.47 | - | - | - | - | - | - | - | - | - |
| `python-boot` | 2 | 271.41 | 120.272 | 58.710 | 64.853 | 147.824 / 147.824 | 32.8 | 1232.2 | 55184.5 | 56449.6 | 4.64x (78.5% saved) |
| `python-boot` | 4 | 276.49 | 118.586 | 57.901 | 64.423 | 103.071 / 103.071 | 57.1 | 1288.2 | 55392.5 | 56737.9 | 4.62x (78.4% saved) |
| `python-boot` | 8 | 298.41 | 124.576 | 58.277 | 64.784 | 107.543 / 107.543 | 105.4 | 1336.3 | 55720.5 | 57162.2 | 4.59x (78.2% saved) |

### Hyperlight SMP Per-Port Exit, MSI, & Dormant-AP Telemetry

| Suite | vCPUs | VM Exits | VirtqNotify | Halt | SendIpi | ParkVcpu | Kick EINTR | Scalar OUT | Signal MSIs | Coalesced IPIs | Dormant AP Epochs |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `compute` | 2 | 48 | 0 | 8 | 24 | 16 | 0 | 24 | 24 | 0 | 0 |
| `compute` | 4 | 146 | 0 | 8 | 75 | 63 | 0 | 71 | 99 | 0 | 0 |
| `compute` | 8 | 277 | 0 | 8 | 141 | 128 | 0 | 136 | 310 | 3 | 0 |
| `skew` | 2 | 132 | 0 | 8 | 92 | 32 | 0 | 40 | 92 | 0 | 0 |
| `skew` | 4 | 281 | 0 | 8 | 200 | 73 | 0 | 81 | 432 | 0 | 0 |
| `skew` | 8 | 531 | 0 | 8 | 377 | 146 | 0 | 154 | 1638 | 24 | 0 |
| `pipeline` | 2 | 1736 | 0 | 8 | 1487 | 241 | 0 | 249 | 1485 | 2 | 0 |
| `pipeline` | 4 | 2150 | 0 | 8 | 1679 | 463 | 0 | 471 | 2647 | 18 | 0 |
| `pipeline` | 8 | 5450 | 0 | 8 | 3504 | 1938 | 0 | 1946 | 5214 | 232 | 0 |
| `hostio` | 2 | 1935 | 1431 | 23 | 245 | 235 | 1 | 258 | 245 | 0 | 11 |
| `hostio` | 4 | 2240 | 1424 | 24 | 405 | 387 | 0 | 411 | 406 | 1 | 45 |
| `hostio` | 8 | 2771 | 1294 | 23 | 735 | 719 | 0 | 742 | 753 | 13 | 101 |
| `net` | 2 | 1248 | 1204 | 10 | 20 | 14 | 0 | 24 | 20 | 0 | 1 |
| `net` | 4 | 1439 | 1331 | 8 | 54 | 46 | 0 | 54 | 54 | 0 | 0 |
| `net` | 8 | 1714 | 1412 | 8 | 150 | 144 | 0 | 152 | 159 | 3 | 0 |
| `idle-step` | 2 | 8 | 0 | 8 | 0 | 0 | 0 | 8 | 0 | 0 | 8 |
| `idle-step` | 4 | 8 | 0 | 8 | 0 | 0 | 0 | 8 | 0 | 0 | 24 |
| `idle-step` | 8 | 8 | 0 | 8 | 0 | 0 | 0 | 8 | 0 | 0 | 56 |
| `move` | 2 | 3137 | 0 | 25 | 3052 | 58 | 2 | 83 | 3051 | 1 | 0 |
| `move` | 4 | 2704 | 0 | 25 | 2490 | 189 | 0 | 214 | 4466 | 4 | 0 |
| `move` | 8 | 3563 | 0 | 25 | 3109 | 429 | 0 | 455 | 6029 | 2 | 0 |
| `python-boot` | 2 | 268 | 105 | 10 | 85 | 63 | 0 | 73 | 85 | 0 | 0 |
| `python-boot` | 4 | 304 | 105 | 10 | 87 | 87 | 0 | 97 | 87 | 0 | 0 |
| `python-boot` | 8 | 358 | 105 | 10 | 97 | 111 | 0 | 121 | 97 | 0 | 20 |

### Split-`pipeline` Attribution (`pipeline-exec` vs. `pipeline-pipe` vs. `pipeline`)

| Suite | vCPUs | p50 (ms) | Throughput | Scale vs 1v | User+Sys CPU (ms) | Port VM Exits | SendIpi | ParkVcpu | Signal MSIs | KVM Exits | Digest |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---|
| `pipeline-exec` | 1 | 2.196 | 21713.50 execs/s | 1.00x | 17.86 | - | - | - | - | 795 | `0xbf7379622a8ac5ed` |
| `pipeline-exec` | 2 | 6.279 | 7521.25 execs/s | 0.35x | 101.00 | 869 | 709 | 152 | 709 | 3607 | `0xbf7379622a8ac5ed` |
| `pipeline-exec` | 4 | 6.462 | 7415.92 execs/s | 0.34x | 191.95 | 1468 | 1048 | 412 | 1579 | 6427 | `0xbf7379622a8ac5ed` |
| `pipeline-exec` | 6 | 7.124 | 6600.44 execs/s | 0.30x | 297.79 | 2885 | 1902 | 975 | 2622 | 9952 | `0xbf7379622a8ac5ed` |
| `pipeline-exec` | 8 | 6.573 | 7267.08 execs/s | 0.33x | 330.23 | 3526 | 2092 | 1426 | 2869 | 10930 | `0xbf7379622a8ac5ed` |
| `pipeline-pipe` | 1 | 2.858 | 5535.55 pipelines/s | 1.00x | 23.27 | - | - | - | - | 32 | `0x80805fbe82324911` |
| `pipeline-pipe` | 2 | 2.371 | 6659.87 pipelines/s | 1.20x | 34.65 | 332 | 195 | 129 | 194 | 657 | `0x80805fbe82324911` |
| `pipeline-pipe` | 4 | 1.840 | 8731.69 pipelines/s | 1.58x | 39.08 | 426 | 255 | 163 | 232 | 832 | `0x80805fbe82324911` |
| `pipeline-pipe` | 6 | 1.974 | 8044.74 pipelines/s | 1.45x | 56.24 | 633 | 365 | 260 | 336 | 1261 | `0x80805fbe82324911` |
| `pipeline-pipe` | 8 | 1.909 | 7268.75 pipelines/s | 1.31x | 67.09 | 788 | 425 | 355 | 398 | 1549 | `0x80805fbe82324911` |
| `pipeline` | 1 | 5.678 | 2811.94 pipelines/s | 1.00x | 45.69 | - | - | - | - | 825 | `0x80805fbe82324911` |
| `pipeline` | 2 | 10.329 | 1553.36 pipelines/s | 0.55x | 158.46 | 1678 | 1425 | 245 | 1425 | 5984 | `0x80805fbe82324911` |
| `pipeline` | 4 | 9.448 | 1673.42 pipelines/s | 0.60x | 274.01 | 2166 | 1699 | 459 | 2696 | 9866 | `0x80805fbe82324911` |
| `pipeline` | 6 | 11.039 | 1448.02 pipelines/s | 0.51x | 428.21 | 3797 | 2679 | 1110 | 4281 | 15108 | `0x80805fbe82324911` |
| `pipeline` | 8 | 11.071 | 1220.01 pipelines/s | 0.43x | 619.68 | 5236 | 3315 | 1913 | 5213 | 18582 | `0x80805fbe82324911` |

### Opt-In Diagnostic Suites (`mem`, `futex`, `net-tcp`, `snapshot-restore`: `ada50833` vs. `c7f08785`)

| Suite | vCPUs | Before p50 (ms) | After p50 (ms) | Speedup | After Throughput | After MiB/s | Host Steps (`Before -> After`) | VirtqNotify (`Before -> After`) | KVM Exits (`ada50833 -> c7f08785`) | Digest |
|---|---:|---:|---:|---:|---:|---:|---|---|---|---|
| `mem` | 1 | 30.166 | 31.002 | **0.97x** | 527747.14 pages/s | 2061.51 | 8 -> 8 | - | 267 -> 260 (-2.6%) | `0xb63c5240547d06cc` |
| `mem` | 2 | 28.409 | 1.665 | **17.06x** | 8166689.90 pages/s | 31901.13 | 8 -> 8 | - | 609 -> 181 (-70.3%) | `0xb63c5240547d06cc` |
| `mem` | 4 | 34.268 | 1.861 | **18.41x** | 8249665.16 pages/s | 32225.25 | 8 -> 8 | - | 1582 -> 504 (-68.1%) | `0xb63c5240547d06cc` |
| `mem` | 8 | 41.325 | 2.262 | **18.27x** | 4554063.50 pages/s | 17789.31 | 8 -> 8 | - | 4156 -> 1412 (-66.0%) | `0xb63c5240547d06cc` |
| `futex` | 1 | 0.130 | 0.107 | **1.22x** | 4574042.31 ops/s | 0.00 | 8 -> 8 | - | 9 -> 9 (+0.0%) | `0x15cae58d05e95fde` |
| `futex` | 2 | 1.446 | 24.120 | **0.06x** | 24805.60 ops/s | 0.00 | 8 -> 8 | - | 2335 -> 19021 (+714.6%) | `0x15cae58d05e95fde` |
| `futex` | 4 | 25.943 | 26.114 | **0.99x** | 19207.78 ops/s | 0.00 | 8 -> 8 | - | 23371 -> 24274 (+3.9%) | `0x15cae58d05e95fde` |
| `futex` | 8 | 29.126 | 27.944 | **1.04x** | 18081.45 ops/s | 0.00 | 8 -> 8 | - | 28894 -> 28598 (-1.0%) | `0x15cae58d05e95fde` |
| `net-tcp` | 1 | 18.084 | 1.918 | **9.43x** | 131987.07 frames/s | 257.79 | 4144 -> 169 | - | 4226 -> 336 (-92.0%) | `0x5c7811fa3f1f9a43` |
| `net-tcp` | 2 | 11.175 | 2.961 | **3.77x** | 85203.33 frames/s | 166.41 | 8 -> 22 | 5271 -> 619 (-88.3%) | 5385 -> 1392 (-74.2%) | `0x5c7811fa3f1f9a43` |
| `net-tcp` | 4 | 7.834 | 3.777 | **2.07x** | 65870.49 frames/s | 128.65 | 8 -> 14 | 5234 -> 1054 (-79.9%) | 5556 -> 2012 (-63.8%) | `0x5c7811fa3f1f9a43` |
| `net-tcp` | 8 | 7.048 | 4.707 | **1.50x** | 48676.78 frames/s | 95.07 | 8 -> 9 | 5169 -> 1915 (-63.0%) | 6079 -> 3229 (-46.9%) | `0x5c7811fa3f1f9a43` |
| `snapshot-restore` | 1 | 1.483 | 1.390 | **1.07x** | 114.15 restores/s | 0.00 | 8 -> 8 | - | 441 -> 448 (+1.6%) | `0x600d5afecafe0001` |

---

## Baseline vs. Optimized Delta Tables

### Throughput Speedup, Latency Reduction, Exit Reduction, & CPU Savings

| Suite | vCPUs | Before p50 (ms) | After p50 (ms) | Speedup | Before Throughput | After Throughput | KVM Exits Delta | Host CPU Delta |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| `compute` | 1 | 101.223 | 97.261 | **1.04x** | 425.88 Mops/s | 441.28 Mops/s | 883 -> 791 (-10.4%) | 810.93 -> 782.61 ms (-3.5%) |
| `compute` | 2 | 52.948 | 50.385 | **1.05x** | 815.22 Mops/s | 856.14 Mops/s | 955 -> 881 (-7.7%) | 820.15 -> 786.08 ms (-4.2%) |
| `compute` | 4 | 27.656 | 25.668 | **1.08x** | 1557.21 Mops/s | 1628.88 Mops/s | 1322 -> 1156 (-12.6%) | 833.29 -> 793.00 ms (-4.8%) |
| `compute` | 8 | 19.898 | 16.226 | **1.23x** | 2160.22 Mops/s | 2168.92 Mops/s | 2512 -> 2296 (-8.6%) | 1003.42 -> 971.16 ms (-3.2%) |
| `skew` | 1 | 217.173 | 211.815 | **1.03x** | 433.02 Mops/s | 443.02 Mops/s | 1863 -> 1723 (-7.5%) | 1738.05 -> 1698.79 ms (-2.3%) |
| `skew` | 2 | 194.042 | 111.233 | **1.74x** | 483.95 Mops/s | 845.42 Mops/s | 3496 -> 2028 (-42.0%) | 3105.43 -> 1703.90 ms (-45.1%) |
| `skew` | 4 | 182.514 | 56.476 | **3.23x** | 515.14 Mops/s | 1662.59 Mops/s | 4214 -> 2878 (-31.7%) | 3121.00 -> 1711.18 ms (-45.2%) |
| `skew` | 8 | 99.046 | 33.023 | **3.00x** | 942.75 Mops/s | 2536.33 Mops/s | 7425 -> 8656 (+16.6%) | 2684.45 -> 2039.86 ms (-24.0%) |
| `pipeline` | 1 | 11.221 | 5.708 | **1.97x** | 1419.88 pipelines/s | 2788.32 pipelines/s | 878 -> 822 (-6.4%) | 90.31 -> 46.11 ms (-48.9%) |
| `pipeline` | 2 | 65.457 | 10.502 | **6.23x** | 238.56 pipelines/s | 1517.94 pipelines/s | 15913 -> 6167 (-61.2%) | 938.47 -> 162.74 ms (-82.7%) |
| `pipeline` | 4 | 103.220 | 9.247 | **11.16x** | 155.16 pipelines/s | 1701.39 pipelines/s | 26851 -> 9754 (-63.7%) | 2853.24 -> 267.80 ms (-90.6%) |
| `pipeline` | 8 | 163.107 | 10.937 | **14.91x** | 97.21 pipelines/s | 1387.60 pipelines/s | 62144 -> 18620 (-70.0%) | 7549.01 -> 528.54 ms (-93.0%) |
| `hostio` | 1 | 12.097 | 5.363 | **2.26x** | 5266.24 ops/s | 10666.20 ops/s | 1593 -> 1579 (-0.9%) | 87.15 -> 48.17 ms (-44.7%) |
| `hostio` | 2 | 60.023 | 4.717 | **12.72x** | 1069.02 ops/s | 13672.21 ops/s | 13741 -> 2481 (-81.9%) | 683.95 -> 67.43 ms (-90.1%) |
| `hostio` | 4 | 65.890 | 3.268 | **20.16x** | 962.19 ops/s | 19273.02 ops/s | 23135 -> 3113 (-86.5%) | 1104.33 -> 75.21 ms (-93.2%) |
| `hostio` | 8 | 102.648 | 3.406 | **30.13x** | 625.98 ops/s | 18046.96 ops/s | 38295 -> 4352 (-88.6%) | 2673.90 -> 114.02 ms (-95.7%) |
| `net` | 1 | 6.971 | 6.491 | **1.07x** | 8914.22 dgrams/s | 10282.04 dgrams/s | 2096 -> 1089 (-48.0%) | 62.49 -> 60.99 ms (-2.4%) |
| `net` | 2 | 53.109 | 2.050 | **25.90x** | 1113.38 dgrams/s | 26059.46 dgrams/s | 10496 -> 1314 (-87.5%) | 688.07 -> 38.70 ms (-94.4%) |
| `net` | 4 | 53.806 | 2.016 | **26.70x** | 1192.09 dgrams/s | 29859.80 dgrams/s | 14722 -> 1563 (-89.4%) | 928.95 -> 48.16 ms (-94.8%) |
| `net` | 8 | 72.460 | 2.285 | **31.71x** | 862.08 dgrams/s | 27563.35 dgrams/s | 16806 -> 2083 (-87.6%) | 1832.39 -> 74.56 ms (-95.9%) |
| `idle-step` | 1 | 0.030 | 0.020 | **1.52x** | 30626.70 steps/s | 45519.72 steps/s | 16 -> 8 (-50.0%) | 0.41 -> 0.30 ms (-27.4%) |
| `idle-step` | 2 | 0.298 | 0.029 | **10.40x** | 3045.86 steps/s | 31736.33 steps/s | 56 -> 8 (-85.7%) | 4.05 -> 0.44 ms (-89.1%) |
| `idle-step` | 4 | 0.521 | 0.028 | **18.46x** | 1829.56 steps/s | 32044.22 steps/s | 137 -> 8 (-94.2%) | 9.76 -> 0.50 ms (-94.9%) |
| `idle-step` | 8 | 1.211 | 0.030 | **40.83x** | 805.16 steps/s | 30981.93 steps/s | 310 -> 8 (-97.4%) | 31.39 -> 0.58 ms (-98.2%) |
| `move` | 2 | 39.412 | 34.298 | **1.15x** | 25.92 moves/s | 29.79 moves/s | 28343 -> 14810 (-47.7%) | 1029.32 -> 782.86 ms (-23.9%) |
| `move` | 4 | 41.617 | 35.188 | **1.18x** | 24.59 moves/s | 30.19 moves/s | 31447 -> 19333 (-38.5%) | 1404.22 -> 943.53 ms (-32.8%) |
| `move` | 8 | 44.543 | 39.271 | **1.13x** | 23.96 moves/s | 26.53 moves/s | 38317 -> 32466 (-15.3%) | 2854.78 -> 3454.77 ms (+21.0%) |
| `python-boot` | 1 | 353.388 | 248.468 | **1.42x** | 2.62 boots/s | 3.69 boots/s | 88870 -> 26734 (-69.9%) | 1855.69 -> 1302.29 ms (-29.8%) |
| `python-boot` | 2 | 497.810 | 271.407 | **1.83x** | 1.95 boots/s | 3.59 boots/s | 91518 -> 8965 (-90.2%) | 2538.09 -> 1373.60 ms (-45.9%) |
| `python-boot` | 4 | 494.668 | 276.493 | **1.79x** | 1.95 boots/s | 3.50 boots/s | 91997 -> 10531 (-88.6%) | 2550.48 -> 1400.27 ms (-45.1%) |
| `python-boot` | 8 | 498.811 | 298.407 | **1.67x** | 1.94 boots/s | 3.22 boots/s | 92722 -> 13729 (-85.2%) | 2599.20 -> 1533.56 ms (-41.0%) |

### `PausedMachine` & Cold-Boot Lifecycle Deltas

| Suite | vCPUs | Startup Delta | Capture p50 Delta | Resume In-Place Delta | Restore Cold Delta | Move In-Place Delta | Sparse Payload Delta |
|---|---:|---:|---:|---:|---:|---:|---:|
| `idle-step` | 1 | 17.85 -> 9.29 ms (-47.9%) | - | - | - | - | - |
| `idle-step` | 2 | 30.98 -> 25.60 ms (-17.4%) | - | - | - | - | - |
| `idle-step` | 4 | 32.20 -> 30.80 ms (-4.4%) | - | - | - | - | - |
| `idle-step` | 8 | 34.87 -> 40.42 ms (+15.9%) | - | - | - | - | - |
| `move` | 2 | 30.00 -> 24.31 ms (-19.0%) | 29.56 -> 25.35 ms (-14.2%) | 10.03 -> 8.97 ms (-10.6%) | 16.18 -> 14.78 ms (-8.6%) | 29.26 -> 25.58 ms (-12.6%) | 7638347 -> 7853393 (+2.8%) |
| `move` | 4 | 31.79 -> 28.50 ms (-10.4%) | 30.78 -> 25.76 ms (-16.3%) | 10.89 -> 9.54 ms (-12.4%) | 17.22 -> 15.02 ms (-12.8%) | 30.62 -> 24.21 ms (-20.9%) | 8064563 -> 8386081 (+4.0%) |
| `move` | 8 | 35.71 -> 37.65 ms (+5.4%) | 31.88 -> 28.35 ms (-11.0%) | 11.83 -> 11.03 ms (-6.8%) | 18.28 -> 17.08 ms (-6.6%) | 30.54 -> 26.13 ms (-14.4%) | 8904664 -> 9402378 (+5.6%) |
| `python-boot` | 1 | 353.39 -> 248.47 ms (-29.7%) | - | - | - | - | - |
| `python-boot` | 2 | 497.81 -> 271.41 ms (-45.5%) | 193.78 -> 120.27 ms (-37.9%) | 116.21 -> 58.71 ms (-49.5%) | 214.69 -> 64.85 ms (-69.8%) | 245.65 -> 147.82 ms (-39.8%) | 50326989 -> 57804346 (+14.9%) |
| `python-boot` | 4 | 494.67 -> 276.49 ms (-44.1%) | 194.23 -> 118.59 ms (-38.9%) | 116.75 -> 57.90 ms (-50.4%) | 216.89 -> 64.42 ms (-70.3%) | 246.65 -> 103.07 ms (-58.2%) | 50589462 -> 58099584 (+14.8%) |
| `python-boot` | 8 | 498.81 -> 298.41 ms (-40.2%) | 195.41 -> 124.58 ms (-36.3%) | 117.50 -> 58.28 ms (-50.4%) | 215.37 -> 64.78 ms (-69.9%) | 250.35 -> 107.54 ms (-57.0%) | 51036163 -> 58534100 (+14.7%) |
