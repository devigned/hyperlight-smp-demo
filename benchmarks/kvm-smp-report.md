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
| `devigned/hyperlight-unikraft` | `91f27a00f019ec431f8bbc97c39eb4869753ffeb` | `2dd16d4cb5e9a3ec7de79e5ba0181bd6a0a5ae6f` |
| `devigned/hyperlight` | `6dac532ab75e7ca8f02220cafa52df80246d9d37` | `9641ab777b45a64fb4732898e5fbeff7325799ba` |
| `devigned/unikraft` | `d78e7f834eafe14af819455ed0d649489e8d9d5e` | `b907244aed2b6846d6cffefd0900965849505dd5` |
| `elfloader_hyperlight-x86_64` | `084f73dc…` (`978,504` B) | `0d12f4be…` (`1,019,672` B) |

## Architectural Optimizations Evaluated

1. **Persistent `ApPool` & Dormant-AP Epoch Elision:** Replaces per-step OS
   thread spawning with persistent AP workers and skips entering untimed-parked
   APs that have zero pending wake bits (`8 / 24 / 56` `Dormant AP Epochs` at
   `2 / 4 / 8` vCPUs), cutting `8`-vCPU quiescent `idle-step` latency from
   `1.211 ms` to `0.043 ms` (`28.06x`) and KVM exits from `310` to `8`
   (`-97.4%`, `1.0` exit/step).
2. **Non-Kicking Host Scratch Access, Inline `hostfs`, & Unpinned SMP `hostsock`:**
   Services `G2H` virtqueue reads/writes and host callbacks without kicking
   sibling running vCPUs via `SIGRTMIN`, cutting kernel `kvm_exits.signal_exits`
   from `18,173 -> 0` on `8`-vCPU `pipeline`, `6,212 -> 1` on `8`-vCPU `hostio`,
   and `1,187 -> 1` on `8`-vCPU `move`. Inline `hostfs` servicing (`Host Steps`
   `1,552 / 783 / 385 / 191 -> 16`) speeds up `hostio` `11.28x–14.06x` on
   `2, 4, 8` vCPUs (`13,501.80 ops/s`, `210.97 MiB/s`, `1.23x` vs. `1` vCPU at
   `4` vCPUs). Once secondary vCPUs start (`hl_smp_is_active()`), `hostsock`
   routes `sendto`/`recvfrom` directly through each vCPU's synchronous G2H lane
   with persistent datagram `POLLOUT` and optimistic fast-path `net_recvfrom`,
   collapsing `2, 4, 8`-vCPU `net` `Host Steps` to `16` (`Halt` `16–17`) and
   speeding up `net` `18.13x` at `2` vCPUs (`20,673.64 dgrams/s`, `1.76x` vs.
   `1` vCPU), `19.30x` at `4` vCPUs (`21,196.59 dgrams/s`, `41.40 MiB/s`,
   `1.81x` vs. `1` vCPU), and `13.31x` at `8` vCPUs (`11,113.36 dgrams/s`).
3. **Cooperative Idle-AP Work Stealing & Bounded Pre-`ParkVcpu` Spin:** Allows
   idle APs to steal runnable threads from sibling run queues across cooperative
   yields and spin-polls local and stealable peer queues for up to `4 µs` while
   peer CPUs are busy (`schedcoop_busy_cpus != 0`), reducing `skew` hottest-vCPU
   work share from `89% / 84% / 42%` to `50% / 26% / 13%` (matching ideal
   `50.0% / 25.0% / 12.5%`) and lifting `skew` scaling vs. `1` vCPU from
   `1.12x / 1.19x / 2.18x` to `1.89x / 3.71x / 6.48x` (`1.71x / 3.16x / 2.98x`
   wall speedup).
4. **Shared Read-Only `ramfs` Frames (`mmap_roshare`), Local-Owner Shootdown Elision, & Batched Shootdowns:**
   Caches physical frames of read-only `MAP_PRIVATE` `ramfs` slices across
   `execve` (`mmap_roshare_ops`), elides cross-CPU `ukplat_smp_sync()` when an
   address space's monotonic CPU residency mask contains only the calling CPU,
   coalesces contiguous PFN runs in `pt->sync.defer[]` (`UK_PAGING_PT_DEFER_MAX
   = 512`), and skips `:immediate:` syscall-exit yields when the local run queue
   is empty. On `2, 4, 8`-vCPU `pipeline`, `SendIpi` exits drop to
   `1,905 / 2,634 / 5,594` (`-38.8% / -32.7% / -35.6%` vs. `77671501`) and
   total kernel KVM exits fall from `15,913 / 26,851 / 62,144` to
   `8,435 / 20,158 / 43,089` (`-47.0% / -24.9% / -30.7%` vs. baseline, `1.33x /
   1.13x / 1.10x` p50 speedup).
5. **`2 MiB` THP `SealedKvmSmpInitrd` & `KVM_PRE_FAULT_MEMORY` Stage-2 EPT Pre-Faulting:**
   Stages `SealedKvmSmpInitrd` in a `2 MiB`-aligned `MADV_HUGEPAGE` mapping and
   invokes `KVM_PRE_FAULT_MEMORY` across read-only kernel/initrd slots, disjoint
   bottom page-table and top transport scratch windows, and non-zero
   `SparsePageBlob` runs on restore. On `2, 4, 8`-vCPU `python-boot` (`5` cold
   boots/cell), `pf_fixed` Stage-2 EPT faults drop from `87,740 / 88,030 /
   88,520` (and `26,995 / 27,035 / 27,095` in `77671501`) to
   `5,015 / 5,995 / 7,955` (`-94.3% / -93.2% / -91.0%` vs. baseline; `-81.4% /
   -77.8% / -70.6%` vs. `77671501`), cutting total KVM exits `-90.3% / -88.7% /
   -85.4%` (`91,518 -> 8,875` at `2`v) and cold-boot p50 to
   `286.960 / 292.828 / 302.143 ms` (`1.73x / 1.69x / 1.65x` vs. baseline). On
   `move` (`32 MiB` scratch), `pf_fixed` drops `-85.4%` to `-86.7%` with
   `24.685 / 25.573 / 26.975 ms` in-place live move p50 (`-11.7%` to `-16.5%`
   vs. baseline) and `15.817 / 16.124 / 17.905 ms` cold restore p50.

---

## Optimized Suite Measurements (`2dd16d4c` + `9641ab77` + `b907244a`)

### Latency, Throughput, and Multi-vCPU Scaling

| Suite | vCPUs | Iters | min (ms) | p50 (ms) | p95 (ms) | p99 (ms) | Throughput | MiB/s | Scale vs 1v | CPUs | Digest |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---|---|
| `compute` | 1 | 8 | 99.377 | 99.875 | 101.722 | 101.722 | 431.47 Mops/s | 10.00 | 1.00x | `0x1` | `0xefde3c691f226b7d` |
| `compute` | 2 | 8 | 51.556 | 51.915 | 52.175 | 52.175 | 831.27 Mops/s | 19.26 | 1.93x | `0x3` | `0xefde3c691f226b7d` |
| `compute` | 4 | 8 | 26.146 | 26.202 | 26.397 | 26.397 | 1646.10 Mops/s | 38.14 | 3.82x | `0xf` | `0xefde3c691f226b7d` |
| `compute` | 8 | 8 | 16.853 | 16.999 | 17.466 | 17.466 | 2516.47 Mops/s | 58.31 | 5.83x | `0xff` | `0xefde3c691f226b7d` |
| `skew` | 1 | 8 | 215.192 | 215.439 | 216.080 | 216.080 | 436.48 Mops/s | 11.02 | 1.00x | `0x1` | `0x6af822981da6d9f6` |
| `skew` | 2 | 8 | 113.433 | 113.763 | 114.183 | 114.183 | 826.54 Mops/s | 20.87 | 1.89x | `0x3` | `0x6af822981da6d9f6` |
| `skew` | 4 | 8 | 57.725 | 57.773 | 60.229 | 60.229 | 1617.85 Mops/s | 40.85 | 3.71x | `0xf` | `0x6af822981da6d9f6` |
| `skew` | 8 | 8 | 33.114 | 33.225 | 33.365 | 33.365 | 2828.15 Mops/s | 71.40 | 6.48x | `0xff` | `0x6af822981da6d9f6` |
| `pipeline` | 1 | 8 | 13.523 | 13.782 | 13.952 | 13.952 | 1161.43 pipelines/s | 36.29 | 1.00x | `0x1` | `0x80805fbe82324911` |
| `pipeline` | 2 | 8 | 48.646 | 49.135 | 49.815 | 49.815 | 324.63 pipelines/s | 10.14 | 0.28x | `0x3` | `0x80805fbe82324911` |
| `pipeline` | 4 | 8 | 88.055 | 91.515 | 92.986 | 92.986 | 175.36 pipelines/s | 5.48 | 0.15x | `0xf` | `0x80805fbe82324911` |
| `pipeline` | 8 | 8 | 143.001 | 147.726 | 152.759 | 152.759 | 107.88 pipelines/s | 3.37 | 0.09x | `0xff` | `0x80805fbe82324911` |
| `hostio` | 1 | 8 | 5.776 | 5.798 | 5.890 | 5.890 | 11008.94 ops/s | 172.01 | 1.00x | `0x1` | `0x53e7bd1dbb0a6f49` |
| `hostio` | 2 | 8 | 5.151 | 5.320 | 5.382 | 5.382 | 12080.87 ops/s | 188.76 | 1.10x | `0x3` | `0x53e7bd1dbb0a6f49` |
| `hostio` | 4 | 8 | 4.259 | 4.687 | 5.474 | 5.474 | 13501.80 ops/s | 210.97 | 1.23x | `0xf` | `0x53e7bd1dbb0a6f49` |
| `hostio` | 8 | 8 | 8.393 | 8.817 | 11.463 | 11.463 | 6841.03 ops/s | 106.89 | 0.62x | `0xff` | `0x53e7bd1dbb0a6f49` |
| `net` | 1 | 8 | 5.031 | 5.305 | 5.742 | 5.742 | 11713.81 dgrams/s | 22.88 | 1.00x | `0x1` | `0x6d323ed640f25384` |
| `net` | 2 | 8 | 2.752 | 2.930 | 3.615 | 3.615 | 20673.64 dgrams/s | 40.38 | 1.76x | `0x3` | `0x6d323ed640f25384` |
| `net` | 4 | 8 | 2.611 | 2.788 | 3.419 | 3.419 | 21196.59 dgrams/s | 41.40 | 1.81x | `0xf` | `0x6d323ed640f25384` |
| `net` | 8 | 8 | 5.013 | 5.446 | 6.490 | 6.490 | 11113.36 dgrams/s | 21.71 | 0.95x | `0xff` | `0x6d323ed640f25384` |
| `idle-step` | 1 | 8 | 0.023 | 0.023 | 0.028 | 0.028 | 36129.29 steps/s | 0.00 | 1.00x | `0x1` | `0x600d5afecafe0001` |
| `idle-step` | 2 | 8 | 0.041 | 0.041 | 0.049 | 0.049 | 23101.62 steps/s | 0.00 | 0.64x | `0x1` | `0x600d5afecafe0001` |
| `idle-step` | 4 | 8 | 0.043 | 0.043 | 0.083 | 0.083 | 20087.18 steps/s | 0.00 | 0.56x | `0x1` | `0x600d5afecafe0001` |
| `idle-step` | 8 | 8 | 0.043 | 0.043 | 0.055 | 0.055 | 21698.03 steps/s | 0.00 | 0.60x | `0x1` | `0x600d5afecafe0001` |
| `move` | 2 | 24 | 23.675 | 35.327 | 43.091 | 43.131 | 29.59 moves/s | 59.19 | - | `0x3` | `0xbeddaeca547491e9` |
| `move` | 4 | 24 | 23.743 | 37.622 | 44.223 | 48.992 | 28.22 moves/s | 56.45 | - | `0xf` | `0xbeddaeca547491e9` |
| `move` | 8 | 24 | 25.318 | 40.238 | 49.029 | 49.952 | 26.37 moves/s | 52.73 | - | `0xff` | `0xbeddaeca547491e9` |
| `python-boot` | 1 | 5 | 257.283 | 259.172 | 259.720 | 259.720 | 3.70 boots/s | 0.00 | 1.00x | `0x1` | `0x000000000000006e` |
| `python-boot` | 2 | 5 | 286.116 | 286.960 | 294.570 | 294.570 | 3.38 boots/s | 0.00 | 0.91x | `0x3` | `0x000000000000006e` |
| `python-boot` | 4 | 5 | 290.780 | 292.828 | 293.892 | 293.892 | 3.32 boots/s | 0.00 | 0.90x | `0xf` | `0x000000000000006e` |
| `python-boot` | 8 | 5 | 299.644 | 302.143 | 334.885 | 334.885 | 3.14 boots/s | 0.00 | 0.85x | `0xff` | `0x000000000000006e` |

### Host Process CPU vs. KVM Hardware Exits vs. Host Steps

| Suite | vCPUs | User+Sys CPU (ms) | CPU % Wall | Host Steps | Host CBs | KVM Exits | IO Exits | Halt Exits | IRQ Exits | Sig Exits | TLB Flush | PF Fixed |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `compute` | 1 | 800.40 | 100.0% | 8 | 0 | 810 | 8 | 0 | 802 | 0 | 0 | 0 |
| `compute` | 2 | 808.96 | 194.8% | 8 | 0 | 908 | 48 | 0 | 824 | 0 | 1 | 0 |
| `compute` | 4 | 820.16 | 391.0% | 8 | 0 | 1168 | 121 | 0 | 910 | 0 | 0 | 0 |
| `compute` | 8 | 951.37 | 693.4% | 8 | 0 | 1874 | 246 | 0 | 1220 | 0 | 6 | 0 |
| `skew` | 1 | 1724.30 | 100.0% | 8 | 0 | 1741 | 8 | 0 | 1733 | 0 | 0 | 0 |
| `skew` | 2 | 1820.13 | 199.9% | 8 | 0 | 2139 | 110 | 0 | 1926 | 0 | 1 | 0 |
| `skew` | 4 | 1786.89 | 384.2% | 8 | 0 | 2845 | 235 | 0 | 2174 | 0 | 2 | 0 |
| `skew` | 8 | 2046.39 | 769.1% | 8 | 0 | 5907 | 453 | 0 | 3708 | 0 | 0 | 0 |
| `pipeline` | 1 | 110.24 | 100.0% | 8 | 0 | 881 | 8 | 0 | 105 | 0 | 0 | 0 |
| `pipeline` | 2 | 776.40 | 196.9% | 8 | 0 | 8435 | 2117 | 0 | 2480 | 0 | 1 | 2 |
| `pipeline` | 4 | 2829.34 | 387.6% | 8 | 0 | 20158 | 3537 | 0 | 6923 | 0 | 3 | 2 |
| `pipeline` | 8 | 8866.23 | 747.2% | 8 | 0 | 43089 | 9381 | 0 | 14696 | 0 | 7 | 2 |
| `hostio` | 1 | 46.70 | 100.4% | 16 | 16 | 1587 | 1560 | 0 | 27 | 0 | 0 | 0 |
| `hostio` | 2 | 82.69 | 195.1% | 16 | 16 | 2377 | 1767 | 0 | 153 | 2 | 0 | 0 |
| `hostio` | 4 | 134.26 | 354.1% | 16 | 16 | 3172 | 2185 | 0 | 209 | 1 | 0 | 0 |
| `hostio` | 8 | 478.90 | 639.9% | 16 | 16 | 5858 | 3191 | 0 | 546 | 1 | 5 | 0 |
| `net` | 1 | 54.65 | 125.0% | 1060 | 0 | 1088 | 1077 | 0 | 11 | 0 | 0 | 0 |
| `net` | 2 | 52.19 | 210.7% | 16 | 0 | 1313 | 1197 | 0 | 39 | 6 | 0 | 0 |
| `net` | 4 | 88.72 | 367.3% | 16 | 0 | 1731 | 1413 | 0 | 88 | 3 | 6 | 0 |
| `net` | 8 | 305.63 | 663.4% | 16 | 0 | 2764 | 1745 | 0 | 406 | 2 | 29 | 0 |
| `idle-step` | 1 | 0.37 | 167.1% | 8 | 0 | 8 | 8 | 0 | 0 | 0 | 0 | 0 |
| `idle-step` | 2 | 0.53 | 153.0% | 8 | 0 | 8 | 8 | 0 | 0 | 0 | 0 | 0 |
| `idle-step` | 4 | 0.64 | 161.5% | 8 | 0 | 9 | 8 | 0 | 1 | 0 | 0 | 0 |
| `idle-step` | 8 | 0.74 | 201.8% | 8 | 0 | 8 | 8 | 0 | 0 | 0 | 0 | 0 |
| `move` | 2 | 806.07 | 87.1% | 25 | 0 | 13504 | 2953 | 0 | 2874 | 0 | 96 | 2190 |
| `move` | 4 | 998.72 | 104.0% | 25 | 0 | 17958 | 2899 | 0 | 4264 | 0 | 192 | 2368 |
| `move` | 8 | 1612.17 | 153.2% | 25 | 0 | 21591 | 3325 | 0 | 5635 | 1 | 390 | 2776 |
| `python-boot` | 1 | 1302.70 | 96.3% | 5 | 0 | 26897 | 115 | 0 | 1086 | 0 | 10 | 25341 |
| `python-boot` | 2 | 1454.91 | 98.3% | 5 | 0 | 8875 | 205 | 0 | 1371 | 0 | 21 | 5015 |
| `python-boot` | 4 | 1486.96 | 98.8% | 5 | 0 | 10438 | 251 | 0 | 1399 | 0 | 41 | 5995 |
| `python-boot` | 8 | 1580.24 | 99.4% | 5 | 0 | 13563 | 286 | 0 | 1527 | 0 | 93 | 7955 |
### Work-Stealing Balance (`skew`)

| vCPUs | Baseline Hottest vCPU Share | Optimized Hottest vCPU Share | Ideal Share | Baseline vs 1v | Optimized vs 1v |
|---:|---:|---:|---:|---:|---:|
| 1 | 100% | 100% | 100.0% | 1.00x | 1.00x |
| 2 | 89% | 50% | 50.0% | 1.12x | 1.89x |
| 4 | 84% | 26% | 25.0% | 1.19x | 3.71x |
| 8 | 42% | 13% | 12.5% | 2.18x | 6.48x |

### `PausedMachine` Live Move & Cold-Boot Lifecycle Breakdown

| Suite | vCPUs | Startup (ms) | Capture p50 (ms) | Resume In-Place p50 (ms) | Restore Cold p50 (ms) | Move In-Place p50 / p99 (ms) | Meta (KiB) | Sparse Img (KiB) | Sparse Scratch (KiB) | Total (KiB) | Sparse Ratio |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `idle-step` | 1 | 10.44 | - | - | - | - | - | - | - | - | - |
| `idle-step` | 2 | 26.75 | - | - | - | - | - | - | - | - | - |
| `idle-step` | 4 | 31.91 | - | - | - | - | - | - | - | - | - |
| `idle-step` | 8 | 42.94 | - | - | - | - | - | - | - | - | - |
| `move` | 2 | 25.47 | 25.834 | 9.354 | 15.817 | 24.685 / 28.136 | 32.4 | 1108.2 | 6416.3 | 7556.9 | 4.34x (76.9% saved) |
| `move` | 4 | 29.15 | 27.601 | 9.940 | 16.124 | 25.573 / 26.827 | 56.5 | 1140.2 | 6784.3 | 7981.1 | 4.11x (75.6% saved) |
| `move` | 8 | 41.79 | 28.656 | 11.487 | 17.905 | 26.975 / 30.297 | 104.9 | 1200.3 | 7500.3 | 8805.5 | 3.72x (73.1% saved) |
| `python-boot` | 1 | 259.17 | - | - | - | - | - | - | - | - | - |
| `python-boot` | 2 | 286.96 | 124.803 | 60.182 | 67.305 | 111.540 / 111.540 | 32.4 | 1108.2 | 55440.4 | 56581.0 | 4.63x (78.4% saved) |
| `python-boot` | 4 | 292.83 | 122.863 | 60.128 | 66.590 | 109.423 / 109.423 | 56.7 | 1140.2 | 55604.4 | 56801.3 | 4.62x (78.3% saved) |
| `python-boot` | 8 | 302.14 | 122.998 | 60.870 | 66.978 | 152.024 / 152.024 | 104.9 | 1172.2 | 55980.4 | 57257.5 | 4.58x (78.2% saved) |

### Hyperlight SMP Per-Port Exit, MSI, & Dormant-AP Telemetry

| Suite | vCPUs | VM Exits | VirtqNotify | Halt | SendIpi | ParkVcpu | Kick EINTR | Scalar OUT | Signal MSIs | Coalesced IPIs | Dormant AP Epochs |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `compute` | 2 | 48 | 0 | 8 | 24 | 16 | 0 | 24 | 24 | 0 | 0 |
| `compute` | 4 | 121 | 0 | 8 | 65 | 48 | 0 | 56 | 100 | 0 | 0 |
| `compute` | 8 | 246 | 0 | 8 | 125 | 113 | 0 | 121 | 321 | 0 | 0 |
| `skew` | 2 | 110 | 0 | 8 | 83 | 19 | 0 | 27 | 83 | 0 | 0 |
| `skew` | 4 | 235 | 0 | 8 | 173 | 54 | 0 | 62 | 394 | 2 | 0 |
| `skew` | 8 | 453 | 0 | 8 | 327 | 118 | 0 | 126 | 1667 | 0 | 0 |
| `pipeline` | 2 | 2117 | 0 | 8 | 1905 | 204 | 0 | 212 | 1905 | 0 | 0 |
| `pipeline` | 4 | 3537 | 0 | 8 | 2634 | 895 | 0 | 903 | 4993 | 6 | 0 |
| `pipeline` | 8 | 9381 | 0 | 8 | 5594 | 3779 | 0 | 3787 | 9837 | 57 | 0 |
| `hostio` | 2 | 1769 | 1288 | 24 | 234 | 221 | 2 | 245 | 234 | 0 | 3 |
| `hostio` | 4 | 2186 | 1397 | 24 | 392 | 372 | 1 | 396 | 418 | 0 | 40 |
| `hostio` | 8 | 3192 | 1179 | 24 | 981 | 1007 | 1 | 1031 | 1089 | 2 | 102 |
| `net` | 2 | 1203 | 1111 | 17 | 43 | 26 | 6 | 43 | 43 | 0 | 2 |
| `net` | 4 | 1416 | 1233 | 16 | 92 | 72 | 3 | 88 | 125 | 0 | 19 |
| `net` | 8 | 1747 | 1360 | 16 | 196 | 173 | 2 | 189 | 331 | 4 | 51 |
| `idle-step` | 2 | 8 | 0 | 8 | 0 | 0 | 0 | 8 | 0 | 0 | 8 |
| `idle-step` | 4 | 8 | 0 | 8 | 0 | 0 | 0 | 8 | 0 | 0 | 24 |
| `idle-step` | 8 | 8 | 0 | 8 | 0 | 0 | 0 | 8 | 0 | 0 | 56 |
| `move` | 2 | 2953 | 0 | 25 | 2846 | 82 | 0 | 107 | 2845 | 1 | 0 |
| `move` | 4 | 2899 | 0 | 25 | 2675 | 199 | 0 | 224 | 4202 | 1 | 0 |
| `move` | 8 | 3326 | 0 | 25 | 2880 | 420 | 1 | 445 | 4853 | 2 | 0 |
| `python-boot` | 2 | 205 | 105 | 10 | 60 | 25 | 0 | 35 | 60 | 0 | 0 |
| `python-boot` | 4 | 251 | 105 | 10 | 73 | 48 | 0 | 58 | 73 | 0 | 0 |
| `python-boot` | 8 | 286 | 105 | 10 | 69 | 67 | 0 | 77 | 69 | 0 | 20 |

---

## Baseline vs. Optimized Delta Tables

### Throughput Speedup, Latency Reduction, Exit Reduction, & CPU Savings

| Suite | vCPUs | Before p50 (ms) | After p50 (ms) | Speedup | Before Throughput | After Throughput | KVM Exits Delta | Host CPU Delta |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| `compute` | 1 | 101.223 | 99.875 | **1.01x** | 425.88 Mops/s | 431.47 Mops/s | 883 -> 810 (-8.3%) | 810.93 -> 800.40 ms (-1.3%) |
| `compute` | 2 | 52.948 | 51.915 | **1.02x** | 815.22 Mops/s | 831.27 Mops/s | 955 -> 908 (-4.9%) | 820.15 -> 808.96 ms (-1.4%) |
| `compute` | 4 | 27.656 | 26.202 | **1.06x** | 1557.21 Mops/s | 1646.10 Mops/s | 1322 -> 1168 (-11.6%) | 833.29 -> 820.16 ms (-1.6%) |
| `compute` | 8 | 19.898 | 16.999 | **1.17x** | 2160.22 Mops/s | 2516.47 Mops/s | 2512 -> 1874 (-25.4%) | 1003.42 -> 951.37 ms (-5.2%) |
| `skew` | 1 | 217.173 | 215.439 | **1.01x** | 433.02 Mops/s | 436.48 Mops/s | 1863 -> 1741 (-6.5%) | 1738.05 -> 1724.30 ms (-0.8%) |
| `skew` | 2 | 194.042 | 113.763 | **1.71x** | 483.95 Mops/s | 826.54 Mops/s | 3496 -> 2139 (-38.8%) | 3105.43 -> 1820.13 ms (-41.4%) |
| `skew` | 4 | 182.514 | 57.773 | **3.16x** | 515.14 Mops/s | 1617.85 Mops/s | 4214 -> 2845 (-32.5%) | 3121.00 -> 1786.89 ms (-42.7%) |
| `skew` | 8 | 99.046 | 33.225 | **2.98x** | 942.75 Mops/s | 2828.15 Mops/s | 7425 -> 5907 (-20.4%) | 2684.45 -> 2046.39 ms (-23.8%) |
| `pipeline` | 1 | 11.221 | 13.782 | **0.81x** | 1419.88 pipelines/s | 1161.43 pipelines/s | 878 -> 881 (+0.3%) | 90.31 -> 110.24 ms (+22.1%) |
| `pipeline` | 2 | 65.457 | 49.135 | **1.33x** | 238.56 pipelines/s | 324.63 pipelines/s | 15913 -> 8435 (-47.0%) | 938.47 -> 776.40 ms (-17.3%) |
| `pipeline` | 4 | 103.220 | 91.515 | **1.13x** | 155.16 pipelines/s | 175.36 pipelines/s | 26851 -> 20158 (-24.9%) | 2853.24 -> 2829.34 ms (-0.8%) |
| `pipeline` | 8 | 163.107 | 147.726 | **1.10x** | 97.21 pipelines/s | 107.88 pipelines/s | 62144 -> 43089 (-30.7%) | 7549.01 -> 8866.23 ms (+17.4%) |
| `hostio` | 1 | 12.097 | 5.798 | **2.09x** | 5266.24 ops/s | 11008.94 ops/s | 1593 -> 1587 (-0.4%) | 87.15 -> 46.70 ms (-46.4%) |
| `hostio` | 2 | 60.023 | 5.320 | **11.28x** | 1069.02 ops/s | 12080.87 ops/s | 13741 -> 2377 (-82.7%) | 683.95 -> 82.69 ms (-87.9%) |
| `hostio` | 4 | 65.890 | 4.687 | **14.06x** | 962.19 ops/s | 13501.80 ops/s | 23135 -> 3172 (-86.3%) | 1104.33 -> 134.26 ms (-87.8%) |
| `hostio` | 8 | 102.648 | 8.817 | **11.64x** | 625.98 ops/s | 6841.03 ops/s | 38295 -> 5858 (-84.7%) | 2673.90 -> 478.90 ms (-82.1%) |
| `net` | 1 | 6.971 | 5.305 | **1.31x** | 8914.22 dgrams/s | 11713.81 dgrams/s | 2096 -> 1088 (-48.1%) | 62.49 -> 54.65 ms (-12.5%) |
| `net` | 2 | 53.109 | 2.930 | **18.13x** | 1113.38 dgrams/s | 20673.64 dgrams/s | 10496 -> 1313 (-87.5%) | 688.07 -> 52.19 ms (-92.4%) |
| `net` | 4 | 53.806 | 2.788 | **19.30x** | 1192.09 dgrams/s | 21196.59 dgrams/s | 14722 -> 1731 (-88.2%) | 928.95 -> 88.72 ms (-90.5%) |
| `net` | 8 | 72.460 | 5.446 | **13.31x** | 862.08 dgrams/s | 11113.36 dgrams/s | 16806 -> 2764 (-83.6%) | 1832.39 -> 305.63 ms (-83.3%) |
| `idle-step` | 1 | 0.030 | 0.023 | **1.33x** | 30626.70 steps/s | 36129.29 steps/s | 16 -> 8 (-50.0%) | 0.41 -> 0.37 ms (-10.4%) |
| `idle-step` | 2 | 0.298 | 0.041 | **7.31x** | 3045.86 steps/s | 23101.62 steps/s | 56 -> 8 (-85.7%) | 4.05 -> 0.53 ms (-86.9%) |
| `idle-step` | 4 | 0.521 | 0.043 | **12.07x** | 1829.56 steps/s | 20087.18 steps/s | 137 -> 9 (-93.4%) | 9.76 -> 0.64 ms (-93.4%) |
| `idle-step` | 8 | 1.211 | 0.043 | **28.06x** | 805.16 steps/s | 21698.03 steps/s | 310 -> 8 (-97.4%) | 31.39 -> 0.74 ms (-97.6%) |
| `move` | 2 | 39.412 | 35.327 | **1.12x** | 25.92 moves/s | 29.59 moves/s | 28343 -> 13504 (-52.4%) | 1029.32 -> 806.07 ms (-21.7%) |
| `move` | 4 | 41.617 | 37.622 | **1.11x** | 24.59 moves/s | 28.22 moves/s | 31447 -> 17958 (-42.9%) | 1404.22 -> 998.72 ms (-28.9%) |
| `move` | 8 | 44.543 | 40.238 | **1.11x** | 23.96 moves/s | 26.37 moves/s | 38317 -> 21591 (-43.7%) | 2854.78 -> 1612.17 ms (-43.5%) |
| `python-boot` | 1 | 353.388 | 259.172 | **1.36x** | 2.62 boots/s | 3.70 boots/s | 88870 -> 26897 (-69.7%) | 1855.69 -> 1302.70 ms (-29.8%) |
| `python-boot` | 2 | 497.810 | 286.960 | **1.73x** | 1.95 boots/s | 3.38 boots/s | 91518 -> 8875 (-90.3%) | 2538.09 -> 1454.91 ms (-42.7%) |
| `python-boot` | 4 | 494.668 | 292.828 | **1.69x** | 1.95 boots/s | 3.32 boots/s | 91997 -> 10438 (-88.7%) | 2550.48 -> 1486.96 ms (-41.7%) |
| `python-boot` | 8 | 498.811 | 302.143 | **1.65x** | 1.94 boots/s | 3.14 boots/s | 92722 -> 13563 (-85.4%) | 2599.20 -> 1580.24 ms (-39.2%) |

### `PausedMachine` & Cold-Boot Lifecycle Deltas

| Suite | vCPUs | Startup Delta | Capture p50 Delta | Resume In-Place Delta | Restore Cold Delta | Move In-Place Delta | Sparse Payload Delta |
|---|---:|---:|---:|---:|---:|---:|---:|
| `idle-step` | 1 | 17.85 -> 10.44 ms (-41.5%) | - | - | - | - | - |
| `idle-step` | 2 | 30.98 -> 26.75 ms (-13.7%) | - | - | - | - | - |
| `idle-step` | 4 | 32.20 -> 31.91 ms (-0.9%) | - | - | - | - | - |
| `idle-step` | 8 | 34.87 -> 42.94 ms (+23.1%) | - | - | - | - | - |
| `move` | 2 | 30.00 -> 25.47 ms (-15.1%) | 29.56 -> 25.83 ms (-12.6%) | 10.03 -> 9.35 ms (-6.8%) | 16.18 -> 15.82 ms (-2.3%) | 29.26 -> 24.69 ms (-15.6%) | 7638347 -> 7738278 (+1.3%) |
| `move` | 4 | 31.79 -> 29.15 ms (-8.3%) | 30.78 -> 27.60 ms (-10.3%) | 10.89 -> 9.94 ms (-8.7%) | 17.22 -> 16.12 ms (-6.4%) | 30.62 -> 25.57 ms (-16.5%) | 8064563 -> 8172645 (+1.3%) |
| `move` | 8 | 35.71 -> 41.79 ms (+17.0%) | 31.88 -> 28.66 ms (-10.1%) | 11.83 -> 11.49 ms (-2.9%) | 18.28 -> 17.90 ms (-2.0%) | 30.54 -> 26.98 ms (-11.7%) | 8904664 -> 9016835 (+1.3%) |
| `python-boot` | 1 | 353.39 -> 259.17 ms (-26.7%) | - | - | - | - | - |
| `python-boot` | 2 | 497.81 -> 286.96 ms (-42.4%) | 193.78 -> 124.80 ms (-35.6%) | 116.21 -> 60.18 ms (-48.2%) | 214.69 -> 67.31 ms (-68.6%) | 245.65 -> 111.54 ms (-54.6%) | 50326989 -> 57938907 (+15.1%) |
| `python-boot` | 4 | 494.67 -> 292.83 ms (-40.8%) | 194.23 -> 122.86 ms (-36.7%) | 116.75 -> 60.13 ms (-48.5%) | 216.89 -> 66.59 ms (-69.3%) | 246.65 -> 109.42 ms (-55.6%) | 50589462 -> 58164517 (+15.0%) |
| `python-boot` | 8 | 498.81 -> 302.14 ms (-39.4%) | 195.41 -> 123.00 ms (-37.1%) | 117.50 -> 60.87 ms (-48.2%) | 215.37 -> 66.98 ms (-68.9%) | 250.35 -> 152.02 ms (-39.3%) | 51036163 -> 58631663 (+14.9%) |
