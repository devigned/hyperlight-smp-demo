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
| `devigned/hyperlight-unikraft` | `91f27a00f019ec431f8bbc97c39eb4869753ffeb` | `7bbbcc7cc3c41a84c3587fec58039413c7da7834` |
| `devigned/hyperlight` | `6dac532ab75e7ca8f02220cafa52df80246d9d37` | `a8a3b59c0d231cd6a9cc27ff3416a4cb7d252a8f` |
| `devigned/unikraft` | `d78e7f834eafe14af819455ed0d649489e8d9d5e` | `781c765a72e95a86a0ce406cfb610acf6699dfff` |
| `devigned/app-elfloader` | `36b0fd40c80e1cdef4a98bc2dd91a70f2f944655` | `3882accb0891d2afbe7a700eb5c12d41712f961c` |
| `elfloader_hyperlight-x86_64` | `084f73dc…` (`978,504` B) | `0787ee72…` (`1,032,024` B) |

## Architectural Optimizations Evaluated

1. **Persistent `ApPool` & Dormant-AP Epoch Elision:** Replaces per-step OS
   thread spawning with persistent AP workers and skips entering untimed-parked
   APs that have zero pending wake bits (`8 / 24 / 56` `Dormant AP Epochs` at
   `2 / 4 / 8` vCPUs), cutting `8`-vCPU quiescent `idle-step` latency from
   `1.211 ms` to `0.042 ms` (`28.77x`) and KVM exits from `310` to `8`
   (`-97.4%`, `1.0` exit/step).
2. **Non-Kicking Scratch Access, Inline `hostfs`, Reader-Shared VFS Locks, & Unpinned SMP `hostsock`:**
   Services `G2H` virtqueue operations without kicking sibling vCPUs (`8`-vCPU
   `signal_exits` `18,173 -> 0` on `pipeline`, `6,212 -> 0` on `hostio`, and
   `1,187 -> 0` on `move`), pairs inline `hostfs` servicing (`Host Steps` `1,552
   / 783 / 385 / 191 -> 16`) with reader-shared `dentry_hash_lock` (lockless
   `dref` / non-final `drele`) and 3-state wake-one `uk_mutex`, cutting `8`-vCPU
   `hostio` per-port `SendIpi` `-37.8%` (`981 -> 610`) and kernel KVM exits
   `-25.9%` (`5,858 -> 4,341` vs. `2dd16d4c`; `-88.7%` vs. baseline `38,295`)
   and speeding up `hostio` `12.12x–15.22x` on `2, 4, 8` vCPUs (`4.329 ms` p50,
   `14,769.02 ops/s`, `230.77 MiB/s`, `1.32x` vs. `1` vCPU at `4` vCPUs).
   Unpinned synchronous SMP `hostsock` sends with persistent UDP `POLLOUT` and
   fast-path `net_recvfrom` (`Host Steps` `16`) speed up `net` `16.97x` at `2`
   vCPUs (`19,848.41 dgrams/s`, `1.64x` vs. `1`v), `20.03x` at `4` vCPUs
   (`21,286.72 dgrams/s`, `41.58 MiB/s`, `1.76x` vs. `1`v), and `13.59x` at `8`
   vCPUs (`9,443.79 dgrams/s`).
3. **Cooperative Idle-AP Work Stealing & Bounded Pre-`ParkVcpu` Spin:** Allows
   idle APs to steal runnable threads from sibling run queues across cooperative
   yields and spin-polls local and stealable peer queues for up to `4 µs` while
   peer CPUs are busy (`schedcoop_busy_cpus != 0`), reducing `skew` hottest-vCPU
   work share from `89% / 84% / 42%` to `50% / 26% / 13%` (matching ideal
   `50.0% / 25.0% / 12.5%`) and lifting `skew` scaling vs. `1` vCPU from
   `1.12x / 1.19x / 2.18x` to `1.90x / 3.74x / 6.52x` (`1.72x / 3.18x / 3.00x`
   wall speedup).
4. **Bounded `pread` ELF Load, `MAP_ALIGNED`, `2 MiB` `mmap_roshare`, Per-CPU Frame Magazines, & Shootdown Elision:**
   Parses VFS ELF64 headers via bounded `pread()` without full-file `mmap`,
   reserves `>= 2 MiB` PIE spans via `MAP_ALIGNED(21)` and aligns `execve`
   stacks within an `8 MiB` span, backs read-only `ramfs` slices with `2 MiB` /
   `4 KiB` shared frames (`mmap_roshare` + `rn_iolock` + direct-frame `pread`),
   caches 32 order-0 (`4 KiB`) frames per CPU in `ukfallocbuddy`, and elides
   local-owner TLB shootdowns while batching cross-CPU PFN runs
   (`UK_PAGING_PT_DEFER_MAX = 512`). On `8`-vCPU `pipeline` (`51 KiB` guest
   ELF), per-port `VM Exits` drop `-10.9%` (`9,381 -> 8,356` vs. `2dd16d4c`),
   `SendIpi` `-8.8%` (`5,594 -> 5,100`), and `ParkVcpu` `-14.1%` (`3,779 ->
   3,248`), with total kernel KVM exits down `-46.2% / -24.2% / -31.7%` across
   `2 / 4 / 8` vCPUs vs. baseline (`15,913 / 26,851 / 62,144 -> 8,559 / 20,348 /
   42,468`).
5. **`2 MiB` THP Initrd, `KVM_PRE_FAULT_MEMORY`, & Stage-1 `2 MiB` Block Decoding:**
   Stages `SealedKvmSmpInitrd` in a `2 MiB`-aligned `MADV_HUGEPAGE` mapping,
   pre-faults Stage-2 EPT via `KVM_PRE_FAULT_MEMORY`, and decodes `2 MiB` /
   `1 GiB` Stage-1 block leaves in O(1) inside `walk_va_spaces` and
   `virt_to_phys` during `PausedMachine` capture/move. On `2, 4, 8`-vCPU
   `python-boot` (`5` cold boots/cell), `pf_fixed` Stage-2 EPT faults drop
   `-94.3% / -93.2% / -91.0%` vs. baseline (`87,740 / 88,030 / 88,520 -> 4,990 /
   5,970 / 7,930`), cold-boot p50 drops to `288.029 / 297.629 / 308.763 ms`
   (`1.73x / 1.66x / 1.62x` vs. baseline), and `8`-vCPU in-place live move p50
   drops `-30.1%` vs. `2dd16d4c` (`152.024 -> 106.297 ms`; `-57.5%` vs. baseline
   `250.35 ms`). On `move` (`32 MiB` scratch), in-place live move p50 reaches
   `24.099 / 24.621 / 25.458 ms` (`-16.6%` to `-19.6%` vs. baseline) and cold
   restore p50 reaches `15.410 / 15.714 / 16.516 ms`.

---

## Optimized Suite Measurements (`7bbbcc7c` + `a8a3b59c` + `781c765a` + `3882accb`)

### Latency, Throughput, and Multi-vCPU Scaling

| Suite | vCPUs | Iters | min (ms) | p50 (ms) | p95 (ms) | p99 (ms) | Throughput | MiB/s | Scale vs 1v | CPUs | Digest |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---|---|
| `compute` | 1 | 8 | 99.646 | 99.927 | 100.332 | 100.332 | 431.70 Mops/s | 10.00 | 1.00x | `0x1` | `0xefde3c691f226b7d` |
| `compute` | 2 | 8 | 51.182 | 51.972 | 52.288 | 52.288 | 830.86 Mops/s | 19.25 | 1.92x | `0x3` | `0xefde3c691f226b7d` |
| `compute` | 4 | 8 | 25.905 | 26.026 | 26.336 | 26.336 | 1654.63 Mops/s | 38.34 | 3.83x | `0xf` | `0xefde3c691f226b7d` |
| `compute` | 8 | 8 | 17.179 | 17.308 | 17.459 | 17.459 | 2493.30 Mops/s | 57.77 | 5.78x | `0xff` | `0xefde3c691f226b7d` |
| `skew` | 1 | 8 | 214.445 | 214.787 | 215.450 | 215.450 | 437.66 Mops/s | 11.05 | 1.00x | `0x1` | `0x6af822981da6d9f6` |
| `skew` | 2 | 8 | 112.230 | 112.864 | 113.431 | 113.431 | 832.79 Mops/s | 21.03 | 1.90x | `0x3` | `0x6af822981da6d9f6` |
| `skew` | 4 | 8 | 57.222 | 57.419 | 58.386 | 58.386 | 1635.30 Mops/s | 41.29 | 3.74x | `0xf` | `0x6af822981da6d9f6` |
| `skew` | 8 | 8 | 32.751 | 32.990 | 33.231 | 33.231 | 2853.51 Mops/s | 72.04 | 6.52x | `0xff` | `0x6af822981da6d9f6` |
| `pipeline` | 1 | 8 | 13.042 | 13.340 | 13.815 | 13.815 | 1196.75 pipelines/s | 37.40 | 1.00x | `0x1` | `0x80805fbe82324911` |
| `pipeline` | 2 | 8 | 49.226 | 50.185 | 51.326 | 51.326 | 317.16 pipelines/s | 9.91 | 0.27x | `0x3` | `0x80805fbe82324911` |
| `pipeline` | 4 | 8 | 89.535 | 91.961 | 95.645 | 95.645 | 172.16 pipelines/s | 5.38 | 0.14x | `0xf` | `0x80805fbe82324911` |
| `pipeline` | 8 | 8 | 141.552 | 155.982 | 164.127 | 164.127 | 102.74 pipelines/s | 3.21 | 0.09x | `0xff` | `0x80805fbe82324911` |
| `hostio` | 1 | 8 | 5.698 | 5.732 | 5.775 | 5.775 | 11158.65 ops/s | 174.35 | 1.00x | `0x1` | `0x53e7bd1dbb0a6f49` |
| `hostio` | 2 | 8 | 4.788 | 4.952 | 5.490 | 5.490 | 12650.58 ops/s | 197.67 | 1.13x | `0x3` | `0x53e7bd1dbb0a6f49` |
| `hostio` | 4 | 8 | 4.074 | 4.329 | 4.598 | 4.598 | 14769.02 ops/s | 230.77 | 1.32x | `0xf` | `0x53e7bd1dbb0a6f49` |
| `hostio` | 8 | 8 | 6.907 | 8.063 | 9.052 | 9.052 | 7883.79 ops/s | 123.18 | 0.71x | `0xff` | `0x53e7bd1dbb0a6f49` |
| `net` | 1 | 8 | 4.879 | 5.151 | 5.650 | 5.650 | 12116.91 dgrams/s | 23.67 | 1.00x | `0x1` | `0x6d323ed640f25384` |
| `net` | 2 | 8 | 2.777 | 3.129 | 3.557 | 3.557 | 19848.41 dgrams/s | 38.77 | 1.64x | `0x3` | `0x6d323ed640f25384` |
| `net` | 4 | 8 | 2.379 | 2.687 | 3.677 | 3.677 | 21286.72 dgrams/s | 41.58 | 1.76x | `0xf` | `0x6d323ed640f25384` |
| `net` | 8 | 8 | 5.159 | 5.332 | 12.834 | 12.834 | 9443.79 dgrams/s | 18.44 | 0.78x | `0xff` | `0x6d323ed640f25384` |
| `idle-step` | 1 | 8 | 0.022 | 0.022 | 0.027 | 0.027 | 41523.50 steps/s | 0.00 | 1.00x | `0x1` | `0x600d5afecafe0001` |
| `idle-step` | 2 | 8 | 0.040 | 0.040 | 0.053 | 0.053 | 22640.63 steps/s | 0.00 | 0.55x | `0x1` | `0x600d5afecafe0001` |
| `idle-step` | 4 | 8 | 0.039 | 0.039 | 0.048 | 0.048 | 23539.38 steps/s | 0.00 | 0.57x | `0x1` | `0x600d5afecafe0001` |
| `idle-step` | 8 | 8 | 0.042 | 0.042 | 0.052 | 0.052 | 22231.36 steps/s | 0.00 | 0.54x | `0x1` | `0x600d5afecafe0001` |
| `move` | 2 | 24 | 23.159 | 33.837 | 42.537 | 46.979 | 30.03 moves/s | 60.07 | - | `0x3` | `0xbeddaeca547491e9` |
| `move` | 4 | 24 | 23.296 | 35.680 | 47.339 | 48.166 | 28.96 moves/s | 57.92 | - | `0xf` | `0xbeddaeca547491e9` |
| `move` | 8 | 24 | 23.105 | 36.519 | 44.767 | 44.970 | 28.23 moves/s | 56.46 | - | `0xff` | `0xbeddaeca547491e9` |
| `python-boot` | 1 | 5 | 251.515 | 253.284 | 254.220 | 254.220 | 3.76 boots/s | 0.00 | 1.00x | `0x1` | `0x000000000000006e` |
| `python-boot` | 2 | 5 | 287.439 | 288.029 | 289.669 | 289.669 | 3.39 boots/s | 0.00 | 0.90x | `0x3` | `0x000000000000006e` |
| `python-boot` | 4 | 5 | 297.007 | 297.629 | 301.065 | 301.065 | 3.25 boots/s | 0.00 | 0.87x | `0xf` | `0x000000000000006e` |
| `python-boot` | 8 | 5 | 307.532 | 308.763 | 333.203 | 333.203 | 3.11 boots/s | 0.00 | 0.83x | `0xff` | `0x000000000000006e` |

### Host Process CPU vs. KVM Hardware Exits vs. Host Steps

| Suite | vCPUs | User+Sys CPU (ms) | CPU % Wall | Host Steps | Host CBs | KVM Exits | IO Exits | Halt Exits | IRQ Exits | Sig Exits | TLB Flush | PF Fixed |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `compute` | 1 | 799.93 | 100.0% | 8 | 0 | 812 | 8 | 0 | 804 | 0 | 0 | 0 |
| `compute` | 2 | 813.35 | 195.7% | 8 | 0 | 919 | 50 | 0 | 825 | 0 | 0 | 0 |
| `compute` | 4 | 814.74 | 390.5% | 8 | 0 | 1163 | 121 | 0 | 907 | 0 | 0 | 0 |
| `compute` | 8 | 968.12 | 699.2% | 8 | 0 | 2072 | 256 | 0 | 1328 | 0 | 3 | 0 |
| `skew` | 1 | 1719.62 | 100.0% | 8 | 0 | 1732 | 8 | 0 | 1724 | 0 | 0 | 0 |
| `skew` | 2 | 1806.63 | 199.9% | 8 | 0 | 2084 | 107 | 0 | 1878 | 0 | 0 | 0 |
| `skew` | 4 | 1773.06 | 385.3% | 8 | 0 | 2836 | 235 | 0 | 2153 | 0 | 0 | 0 |
| `skew` | 8 | 2035.50 | 771.8% | 8 | 0 | 5924 | 449 | 0 | 3700 | 0 | 0 | 2 |
| `pipeline` | 1 | 107.06 | 100.1% | 8 | 0 | 884 | 8 | 0 | 108 | 0 | 1 | 0 |
| `pipeline` | 2 | 796.12 | 197.3% | 8 | 0 | 8559 | 2143 | 0 | 2552 | 0 | 0 | 2 |
| `pipeline` | 4 | 2877.98 | 387.1% | 8 | 0 | 20348 | 3687 | 0 | 6864 | 0 | 1 | 2 |
| `pipeline` | 8 | 9214.58 | 739.6% | 8 | 0 | 42468 | 8356 | 0 | 15643 | 0 | 5 | 2 |
| `hostio` | 1 | 46.09 | 100.4% | 16 | 16 | 1580 | 1560 | 0 | 20 | 0 | 0 | 0 |
| `hostio` | 2 | 78.52 | 194.0% | 16 | 16 | 2326 | 1779 | 0 | 94 | 0 | 0 | 0 |
| `hostio` | 4 | 121.97 | 351.8% | 16 | 16 | 2834 | 2023 | 0 | 147 | 0 | 0 | 0 |
| `hostio` | 8 | 400.64 | 616.9% | 16 | 16 | 4341 | 2474 | 0 | 467 | 0 | 8 | 0 |
| `net` | 1 | 52.86 | 125.1% | 1058 | 0 | 1088 | 1075 | 0 | 13 | 0 | 0 | 0 |
| `net` | 2 | 53.46 | 207.2% | 16 | 0 | 1301 | 1189 | 0 | 35 | 5 | 0 | 0 |
| `net` | 4 | 86.22 | 358.5% | 16 | 0 | 1725 | 1401 | 0 | 102 | 4 | 4 | 0 |
| `net` | 8 | 329.54 | 607.8% | 16 | 0 | 2739 | 1722 | 0 | 436 | 1 | 32 | 0 |
| `idle-step` | 1 | 0.32 | 167.1% | 8 | 0 | 8 | 8 | 0 | 0 | 0 | 0 | 0 |
| `idle-step` | 2 | 0.52 | 147.4% | 8 | 0 | 8 | 8 | 0 | 0 | 0 | 0 | 0 |
| `idle-step` | 4 | 0.57 | 167.4% | 8 | 0 | 8 | 8 | 0 | 0 | 0 | 0 | 0 |
| `idle-step` | 8 | 0.71 | 197.3% | 8 | 0 | 8 | 8 | 0 | 0 | 0 | 0 | 0 |
| `move` | 2 | 783.75 | 86.0% | 25 | 0 | 13132 | 2815 | 0 | 2800 | 0 | 96 | 2131 |
| `move` | 4 | 972.75 | 103.8% | 25 | 0 | 18046 | 2893 | 0 | 4300 | 0 | 192 | 2371 |
| `move` | 8 | 2009.26 | 190.2% | 25 | 0 | 22087 | 3291 | 0 | 6101 | 0 | 395 | 2740 |
| `python-boot` | 1 | 1273.77 | 95.7% | 5 | 0 | 26782 | 115 | 0 | 1077 | 0 | 10 | 25235 |
| `python-boot` | 2 | 1458.38 | 98.9% | 5 | 0 | 8901 | 213 | 0 | 1410 | 0 | 21 | 4990 |
| `python-boot` | 4 | 1518.51 | 98.8% | 5 | 0 | 10441 | 240 | 0 | 1453 | 0 | 44 | 5970 |
| `python-boot` | 8 | 1606.42 | 99.9% | 5 | 0 | 13587 | 293 | 0 | 1567 | 0 | 93 | 7930 |
### Work-Stealing Balance (`skew`)

| vCPUs | Baseline Hottest vCPU Share | Optimized Hottest vCPU Share | Ideal Share | Baseline vs 1v | Optimized vs 1v |
|---:|---:|---:|---:|---:|---:|
| 1 | 100% | 100% | 100.0% | 1.00x | 1.00x |
| 2 | 89% | 50% | 50.0% | 1.12x | 1.90x |
| 4 | 84% | 26% | 25.0% | 1.19x | 3.74x |
| 8 | 42% | 13% | 12.5% | 2.18x | 6.52x |

### `PausedMachine` Live Move & Cold-Boot Lifecycle Breakdown

| Suite | vCPUs | Startup (ms) | Capture p50 (ms) | Resume In-Place p50 (ms) | Restore Cold p50 (ms) | Move In-Place p50 / p99 (ms) | Meta (KiB) | Sparse Img (KiB) | Sparse Scratch (KiB) | Total (KiB) | Sparse Ratio |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `idle-step` | 1 | 10.22 | - | - | - | - | - | - | - | - | - |
| `idle-step` | 2 | 26.30 | - | - | - | - | - | - | - | - | - |
| `idle-step` | 4 | 31.78 | - | - | - | - | - | - | - | - | - |
| `idle-step` | 8 | 39.62 | - | - | - | - | - | - | - | - | - |
| `move` | 2 | 25.18 | 25.045 | 8.911 | 15.410 | 24.099 / 28.225 | 32.4 | 1120.2 | 6348.3 | 7500.9 | 4.37x (77.1% saved) |
| `move` | 4 | 31.95 | 26.110 | 9.480 | 15.714 | 24.621 / 27.059 | 56.6 | 1152.2 | 6748.3 | 7957.1 | 4.12x (75.7% saved) |
| `move` | 8 | 41.24 | 25.815 | 10.578 | 16.516 | 25.458 / 29.562 | 104.9 | 1212.3 | 7488.3 | 8805.5 | 3.72x (73.1% saved) |
| `python-boot` | 1 | 253.28 | - | - | - | - | - | - | - | - | - |
| `python-boot` | 2 | 288.03 | 120.584 | 59.365 | 66.178 | 102.169 / 102.169 | 32.4 | 1124.2 | 55156.5 | 56313.1 | 4.66x (78.5% saved) |
| `python-boot` | 4 | 297.63 | 124.821 | 58.346 | 66.259 | 103.589 / 103.589 | 56.7 | 1156.2 | 55392.5 | 56605.4 | 4.63x (78.4% saved) |
| `python-boot` | 8 | 308.76 | 123.138 | 60.747 | 67.083 | 106.297 / 106.297 | 104.9 | 1188.2 | 55788.5 | 57081.6 | 4.59x (78.2% saved) |

### Hyperlight SMP Per-Port Exit, MSI, & Dormant-AP Telemetry

| Suite | vCPUs | VM Exits | VirtqNotify | Halt | SendIpi | ParkVcpu | Kick EINTR | Scalar OUT | Signal MSIs | Coalesced IPIs | Dormant AP Epochs |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `compute` | 2 | 50 | 0 | 8 | 26 | 16 | 0 | 24 | 26 | 0 | 0 |
| `compute` | 4 | 121 | 0 | 8 | 65 | 48 | 0 | 56 | 97 | 1 | 0 |
| `compute` | 8 | 256 | 0 | 8 | 136 | 112 | 0 | 120 | 391 | 2 | 0 |
| `skew` | 2 | 107 | 0 | 8 | 82 | 17 | 0 | 25 | 82 | 0 | 0 |
| `skew` | 4 | 235 | 0 | 8 | 177 | 50 | 0 | 58 | 414 | 3 | 0 |
| `skew` | 8 | 449 | 0 | 8 | 329 | 112 | 0 | 120 | 1709 | 0 | 0 |
| `pipeline` | 2 | 2143 | 0 | 8 | 1939 | 196 | 0 | 204 | 1939 | 0 | 0 |
| `pipeline` | 4 | 3687 | 0 | 8 | 2713 | 966 | 0 | 974 | 5021 | 7 | 0 |
| `pipeline` | 8 | 8356 | 0 | 8 | 5100 | 3248 | 0 | 3256 | 9605 | 56 | 0 |
| `hostio` | 2 | 1779 | 1298 | 24 | 232 | 225 | 0 | 249 | 232 | 0 | 8 |
| `hostio` | 4 | 2023 | 1353 | 24 | 329 | 317 | 0 | 341 | 349 | 2 | 40 |
| `hostio` | 8 | 2474 | 1222 | 24 | 610 | 618 | 0 | 642 | 719 | 1 | 104 |
| `net` | 2 | 1194 | 1096 | 16 | 46 | 31 | 5 | 47 | 45 | 1 | 3 |
| `net` | 4 | 1405 | 1214 | 17 | 98 | 72 | 4 | 89 | 129 | 3 | 19 |
| `net` | 8 | 1723 | 1331 | 17 | 216 | 158 | 1 | 175 | 311 | 37 | 51 |
| `idle-step` | 2 | 8 | 0 | 8 | 0 | 0 | 0 | 8 | 0 | 0 | 8 |
| `idle-step` | 4 | 8 | 0 | 8 | 0 | 0 | 0 | 8 | 0 | 0 | 24 |
| `idle-step` | 8 | 8 | 0 | 8 | 0 | 0 | 0 | 8 | 0 | 0 | 56 |
| `move` | 2 | 2815 | 0 | 25 | 2738 | 52 | 0 | 77 | 2738 | 0 | 0 |
| `move` | 4 | 2893 | 0 | 25 | 2691 | 177 | 0 | 202 | 4215 | 0 | 0 |
| `move` | 8 | 3291 | 0 | 25 | 2838 | 428 | 0 | 453 | 4807 | 2 | 0 |
| `python-boot` | 2 | 213 | 105 | 10 | 64 | 29 | 0 | 39 | 64 | 0 | 0 |
| `python-boot` | 4 | 240 | 105 | 10 | 66 | 44 | 0 | 54 | 66 | 0 | 0 |
| `python-boot` | 8 | 293 | 105 | 10 | 73 | 70 | 0 | 80 | 73 | 0 | 20 |

---

## Baseline vs. Optimized Delta Tables

### Throughput Speedup, Latency Reduction, Exit Reduction, & CPU Savings

| Suite | vCPUs | Before p50 (ms) | After p50 (ms) | Speedup | Before Throughput | After Throughput | KVM Exits Delta | Host CPU Delta |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| `compute` | 1 | 101.223 | 99.927 | **1.01x** | 425.88 Mops/s | 431.70 Mops/s | 883 -> 812 (-8.0%) | 810.93 -> 799.93 ms (-1.4%) |
| `compute` | 2 | 52.948 | 51.972 | **1.02x** | 815.22 Mops/s | 830.86 Mops/s | 955 -> 919 (-3.8%) | 820.15 -> 813.35 ms (-0.8%) |
| `compute` | 4 | 27.656 | 26.026 | **1.06x** | 1557.21 Mops/s | 1654.63 Mops/s | 1322 -> 1163 (-12.0%) | 833.29 -> 814.74 ms (-2.2%) |
| `compute` | 8 | 19.898 | 17.308 | **1.15x** | 2160.22 Mops/s | 2493.30 Mops/s | 2512 -> 2072 (-17.5%) | 1003.42 -> 968.12 ms (-3.5%) |
| `skew` | 1 | 217.173 | 214.787 | **1.01x** | 433.02 Mops/s | 437.66 Mops/s | 1863 -> 1732 (-7.0%) | 1738.05 -> 1719.62 ms (-1.1%) |
| `skew` | 2 | 194.042 | 112.864 | **1.72x** | 483.95 Mops/s | 832.79 Mops/s | 3496 -> 2084 (-40.4%) | 3105.43 -> 1806.63 ms (-41.8%) |
| `skew` | 4 | 182.514 | 57.419 | **3.18x** | 515.14 Mops/s | 1635.30 Mops/s | 4214 -> 2836 (-32.7%) | 3121.00 -> 1773.06 ms (-43.2%) |
| `skew` | 8 | 99.046 | 32.990 | **3.00x** | 942.75 Mops/s | 2853.51 Mops/s | 7425 -> 5924 (-20.2%) | 2684.45 -> 2035.50 ms (-24.2%) |
| `pipeline` | 1 | 11.221 | 13.340 | **0.84x** | 1419.88 pipelines/s | 1196.75 pipelines/s | 878 -> 884 (+0.7%) | 90.31 -> 107.06 ms (+18.5%) |
| `pipeline` | 2 | 65.457 | 50.185 | **1.30x** | 238.56 pipelines/s | 317.16 pipelines/s | 15913 -> 8559 (-46.2%) | 938.47 -> 796.12 ms (-15.2%) |
| `pipeline` | 4 | 103.220 | 91.961 | **1.12x** | 155.16 pipelines/s | 172.16 pipelines/s | 26851 -> 20348 (-24.2%) | 2853.24 -> 2877.98 ms (+0.9%) |
| `pipeline` | 8 | 163.107 | 155.982 | **1.05x** | 97.21 pipelines/s | 102.74 pipelines/s | 62144 -> 42468 (-31.7%) | 7549.01 -> 9214.58 ms (+22.1%) |
| `hostio` | 1 | 12.097 | 5.732 | **2.11x** | 5266.24 ops/s | 11158.65 ops/s | 1593 -> 1580 (-0.8%) | 87.15 -> 46.09 ms (-47.1%) |
| `hostio` | 2 | 60.023 | 4.952 | **12.12x** | 1069.02 ops/s | 12650.58 ops/s | 13741 -> 2326 (-83.1%) | 683.95 -> 78.52 ms (-88.5%) |
| `hostio` | 4 | 65.890 | 4.329 | **15.22x** | 962.19 ops/s | 14769.02 ops/s | 23135 -> 2834 (-87.8%) | 1104.33 -> 121.97 ms (-89.0%) |
| `hostio` | 8 | 102.648 | 8.063 | **12.73x** | 625.98 ops/s | 7883.79 ops/s | 38295 -> 4341 (-88.7%) | 2673.90 -> 400.64 ms (-85.0%) |
| `net` | 1 | 6.971 | 5.151 | **1.35x** | 8914.22 dgrams/s | 12116.91 dgrams/s | 2096 -> 1088 (-48.1%) | 62.49 -> 52.86 ms (-15.4%) |
| `net` | 2 | 53.109 | 3.129 | **16.97x** | 1113.38 dgrams/s | 19848.41 dgrams/s | 10496 -> 1301 (-87.6%) | 688.07 -> 53.46 ms (-92.2%) |
| `net` | 4 | 53.806 | 2.687 | **20.03x** | 1192.09 dgrams/s | 21286.72 dgrams/s | 14722 -> 1725 (-88.3%) | 928.95 -> 86.22 ms (-90.7%) |
| `net` | 8 | 72.460 | 5.332 | **13.59x** | 862.08 dgrams/s | 9443.79 dgrams/s | 16806 -> 2739 (-83.7%) | 1832.39 -> 329.54 ms (-82.0%) |
| `idle-step` | 1 | 0.030 | 0.022 | **1.38x** | 30626.70 steps/s | 41523.50 steps/s | 16 -> 8 (-50.0%) | 0.41 -> 0.32 ms (-22.0%) |
| `idle-step` | 2 | 0.298 | 0.040 | **7.39x** | 3045.86 steps/s | 22640.63 steps/s | 56 -> 8 (-85.7%) | 4.05 -> 0.52 ms (-87.2%) |
| `idle-step` | 4 | 0.521 | 0.039 | **13.19x** | 1829.56 steps/s | 23539.38 steps/s | 137 -> 8 (-94.2%) | 9.76 -> 0.57 ms (-94.2%) |
| `idle-step` | 8 | 1.211 | 0.042 | **28.77x** | 805.16 steps/s | 22231.36 steps/s | 310 -> 8 (-97.4%) | 31.39 -> 0.71 ms (-97.7%) |
| `move` | 2 | 39.412 | 33.837 | **1.16x** | 25.92 moves/s | 30.03 moves/s | 28343 -> 13132 (-53.7%) | 1029.32 -> 783.75 ms (-23.9%) |
| `move` | 4 | 41.617 | 35.680 | **1.17x** | 24.59 moves/s | 28.96 moves/s | 31447 -> 18046 (-42.6%) | 1404.22 -> 972.75 ms (-30.7%) |
| `move` | 8 | 44.543 | 36.519 | **1.22x** | 23.96 moves/s | 28.23 moves/s | 38317 -> 22087 (-42.4%) | 2854.78 -> 2009.26 ms (-29.6%) |
| `python-boot` | 1 | 353.388 | 253.284 | **1.40x** | 2.62 boots/s | 3.76 boots/s | 88870 -> 26782 (-69.9%) | 1855.69 -> 1273.77 ms (-31.4%) |
| `python-boot` | 2 | 497.810 | 288.029 | **1.73x** | 1.95 boots/s | 3.39 boots/s | 91518 -> 8901 (-90.3%) | 2538.09 -> 1458.38 ms (-42.5%) |
| `python-boot` | 4 | 494.668 | 297.629 | **1.66x** | 1.95 boots/s | 3.25 boots/s | 91997 -> 10441 (-88.7%) | 2550.48 -> 1518.51 ms (-40.5%) |
| `python-boot` | 8 | 498.811 | 308.763 | **1.62x** | 1.94 boots/s | 3.11 boots/s | 92722 -> 13587 (-85.3%) | 2599.20 -> 1606.42 ms (-38.2%) |

### `PausedMachine` & Cold-Boot Lifecycle Deltas

| Suite | vCPUs | Startup Delta | Capture p50 Delta | Resume In-Place Delta | Restore Cold Delta | Move In-Place Delta | Sparse Payload Delta |
|---|---:|---:|---:|---:|---:|---:|---:|
| `idle-step` | 1 | 17.85 -> 10.22 ms (-42.7%) | - | - | - | - | - |
| `idle-step` | 2 | 30.98 -> 26.30 ms (-15.1%) | - | - | - | - | - |
| `idle-step` | 4 | 32.20 -> 31.78 ms (-1.3%) | - | - | - | - | - |
| `idle-step` | 8 | 34.87 -> 39.62 ms (+13.6%) | - | - | - | - | - |
| `move` | 2 | 30.00 -> 25.18 ms (-16.1%) | 29.56 -> 25.05 ms (-15.3%) | 10.03 -> 8.91 ms (-11.2%) | 16.18 -> 15.41 ms (-4.8%) | 29.26 -> 24.10 ms (-17.6%) | 7638347 -> 7680909 (+0.6%) |
| `move` | 4 | 31.79 -> 31.95 ms (+0.5%) | 30.78 -> 26.11 ms (-15.2%) | 10.89 -> 9.48 ms (-12.9%) | 17.22 -> 15.71 ms (-8.8%) | 30.62 -> 24.62 ms (-19.6%) | 8064563 -> 8148072 (+1.0%) |
| `move` | 8 | 35.71 -> 41.24 ms (+15.5%) | 31.88 -> 25.82 ms (-19.0%) | 11.83 -> 10.58 ms (-10.6%) | 18.28 -> 16.52 ms (-9.6%) | 30.54 -> 25.46 ms (-16.6%) | 8904664 -> 9016847 (+1.3%) |
| `python-boot` | 1 | 353.39 -> 253.28 ms (-28.3%) | - | - | - | - | - |
| `python-boot` | 2 | 497.81 -> 288.03 ms (-42.1%) | 193.78 -> 120.58 ms (-37.8%) | 116.21 -> 59.36 ms (-48.9%) | 214.69 -> 66.18 ms (-69.2%) | 245.65 -> 102.17 ms (-58.4%) | 50326989 -> 57664578 (+14.6%) |
| `python-boot` | 4 | 494.67 -> 297.63 ms (-39.8%) | 194.23 -> 124.82 ms (-35.7%) | 116.75 -> 58.35 ms (-50.0%) | 216.89 -> 66.26 ms (-69.5%) | 246.65 -> 103.59 ms (-58.0%) | 50589462 -> 57963928 (+14.6%) |
| `python-boot` | 8 | 498.81 -> 308.76 ms (-38.1%) | 195.41 -> 123.14 ms (-37.0%) | 117.50 -> 60.75 ms (-48.3%) | 215.37 -> 67.08 ms (-68.9%) | 250.35 -> 106.30 ms (-57.5%) | 51036163 -> 58451537 (+14.5%) |
