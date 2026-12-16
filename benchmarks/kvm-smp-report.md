# Linux KVM Multi-vCPU Benchmark Report: Baseline vs. Optimized SMP

Measured end-to-end performance comparison across `1, 2, 4, 8` vCPUs on Linux
x86-64 KVM (`enable_apicv=N`), comparing the stopped-machine correctness
baseline against the optimized ABI-14 multi-vCPU host/guest stack. For
side-by-side comparison with Linux MSHV, Windows WHP, and macOS HVF, see
[`benchmarks/cross-platform-smp-comparison.md`](cross-platform-smp-comparison.md).

## Testbed and Dependency Tuples

- **Host OS / Kernel:** `linux` / `x86_64` (`7.0.0-1020-azure`)
- **Processor:** `INTEL(R) XEON(R) PLATINUM 8573C` (`8` vCPUs, `enable_apicv=N`)
- **Compiler:** `rustc 1.100.1` (`--release --features kvm-smp`)
- **CPython Initrd (Baseline):** `python-conformance.cpio` (`71,412,736` B, SHA-256 `c355a2cf5d2eeb83fa278c288090c9520843d2f28224d9260f7c9eb93b3a5330`)
- **CPython Initrd (Optimized):** `python-conformance.cpio` (`71,410,688` B, SHA-256 `2e399c8770cc263d2bc2f7740d70eac0938bb715dfbaab50bf5c06b5cebdfa31`)

| Component | Baseline Revision | Optimized Revision |
|---|---|---|
| `devigned/hyperlight-unikraft` | `91f27a00f019ec431f8bbc97c39eb4869753ffeb` | `77671501381f7f93602a779cbae3e1ca0ed7bdf1` |
| `devigned/hyperlight` | `6dac532ab75e7ca8f02220cafa52df80246d9d37` | `b15a78f6402b662a6b854b10e568b523139c5a74` |
| `devigned/unikraft` | `d78e7f834eafe14af819455ed0d649489e8d9d5e` | `67bb49bc6254935e971a1c6aa6644a3450ee425c` |
| `elfloader_hyperlight-x86_64` | `084f73dc…` (`978,504` B) | `537c2598…` (`1,003,224` B) |

## Architectural Optimizations Evaluated

1. **Persistent `ApPool` & Dormant-AP Epoch Elision:** Replaces per-step OS
   thread spawning with persistent AP workers and skips entering untimed-parked
   APs that have zero pending wake bits, cutting `8`-vCPU quiescent `idle-step`
   latency from `1.211 ms` to `0.042 ms` (`29.07x`) and KVM exits from `310` to
   `9` (`-97.1%`, `8` per-port VM exits across `8` steps).
2. **Non-Kicking Host Scratch Access & Inline `hostfs` Servicing:** Services
   `G2H` virtqueue reads/writes and host callbacks without kicking sibling
   running vCPUs out of `KVM_RUN` via `SIGRTMIN`, reducing kernel
   `kvm_exits.signal_exits` from `18,173 -> 0` on `8`-vCPU `pipeline`,
   `6,212 -> 0` on `8`-vCPU `hostio`, and `1,187 -> 0` on `8`-vCPU `move` (and
   per-port `Kick EINTR` counters exposed by `AppSandbox::kvm_smp_exit_stats()`
   from `28,455 -> 0` on `8`-vCPU `pipeline`, `4,874 -> 0` on `8`-vCPU
   `hostio`, and `13,696 -> 0` on `8`-vCPU `move`). Paired with inline `hostfs`
   virtqueue servicing (`Host Steps` reduced from `1,552 / 783 / 385 / 191` to
   `16`), `hostio` speeds up `11.35x`–`14.91x` on `2, 4, 8` vCPUs
   (`227.43 MiB/s` at `4` vCPUs, `1.30x` scaling vs `1` vCPU) and `net` speeds
   up `5.15x`–`8.89x` (`7,790.72 dgrams/s` at `8` vCPUs).
3. **Cooperative Idle-AP Work Stealing (`schedcoop`):** Allows idle APs to steal
   runnable threads from sibling run queues across cooperative yields, reducing
   `skew` hottest-vCPU work share from `89% / 84% / 42%` to `50% / 26% / 13%`
   (matching ideal `50.0% / 25.0% / 12.5%`) and lifting `skew` scaling vs `1`
   vCPU from `1.12x / 1.19x / 2.18x` to `1.90x / 3.71x / 6.47x`
   (`1.76x / 3.23x / 3.08x` wall speedup).
4. **Batched Page-Table Shootdowns & Empty Run-Queue `:immediate:` Exit-Yield Elision:**
   Releases only newly freed pages and absorbed split headers during buddy
   `DONTNEED` merges, coalesces contiguous PFN runs in `pt->sync.defer[]`
   (`UK_PAGING_PT_DEFER_MAX = 512`) under single-shootdown detached VMA unmaps,
   and skips `:immediate:` syscall-exit `uk_sched_yield()` calls on SMP when
   the local CPU has no queued runnable or sleeping threads
   (`uk_sched_cpu_has_runnable()`). Relative to the unbatched ABI-14 stack
   (`7efc5d18`), `pipeline` `SendIpi` exits dropped `27.5%` (`4,295 -> 3,113`),
   `22.7%` (`5,065 -> 3,914`), and `11.4%` (`9,809 -> 8,686`) across `2, 4, 8`
   vCPUs while total KVM exits fell `25.1%` (`17,216 -> 12,892`), `17.3%`
   (`36,770 -> 30,425`), and `13.4%` (`73,374 -> 63,555`); on `4`-vCPU
   `hostio`, `SendIpi` dropped `25.3%` (`538 -> 402`), `ParkVcpu` `26.3%`
   (`533 -> 393`), and total KVM exits `13.9%` (`3,693 -> 3,178`), cutting p50
   latency from `4.820 ms` to `4.420 ms` (`+10.3%` throughput).
5. **`SealedKvmSmpInitrd` & 2 MiB EPT Cold-Boot Mapping:** Pre-seals the guest
   CPIO into an immutable `memfd` reused zero-copy across boots and
   `PausedMachine` restores while reducing EPT fault traffic (`pf_fixed`
   `-69.2%` to `-70.9%` on `python-boot` and `-85.3%` to `-86.6%` on `move`).
   On `8`-vCPU `move` (`32 MiB` scratch), cold startup dropped from `35.71 ms`
   to `25.02 ms` (`-29.9%`), cold `PausedMachine` restore p50 from `18.28 ms`
   to `17.09 ms` (`-6.5%`), and in-place live move p50 from `30.54 ms` to
   `27.60 ms` (`-9.6%`; `24.24 ms` at `2` vCPUs and `23.24 ms` at `4` vCPUs).
   On `8`-vCPU `python-boot` (`71.4 MiB` CPIO, `256 MiB` scratch), cold startup
   dropped from `498.81 ms` to `309.29 ms` (`1.61x`, `-38.0%`), cold
   `PausedMachine` restore p50 from `215.37 ms` to `58.92 ms` (`3.66x`,
   `-72.6%`), and in-place live move p50 from `250.35 ms` to `96.08 ms`
   (`2.61x`, `-61.6%`).

---

## Optimized Suite Measurements (`77671501` + `b15a78f6` + `67bb49bc`)

### Latency, Throughput, and Multi-vCPU Scaling

| Suite | vCPUs | Iters | min (ms) | p50 (ms) | p95 (ms) | p99 (ms) | Throughput | MiB/s | Scale vs 1v | CPUs | Digest |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---|---|
| `compute` | 1 | 8 | 96.670 | 97.065 | 97.533 | 97.533 | 444.16 Mops/s | 10.29 | 1.00x | `0x1` | `0xefde3c691f226b7d` |
| `compute` | 2 | 8 | 49.734 | 49.965 | 50.718 | 50.718 | 860.82 Mops/s | 19.95 | 1.94x | `0x3` | `0xefde3c691f226b7d` |
| `compute` | 4 | 8 | 25.330 | 25.483 | 26.217 | 26.217 | 1684.03 Mops/s | 39.02 | 3.79x | `0xf` | `0xefde3c691f226b7d` |
| `compute` | 8 | 8 | 16.269 | 16.614 | 17.158 | 17.158 | 2582.72 Mops/s | 59.85 | 5.81x | `0xff` | `0xefde3c691f226b7d` |
| `skew` | 1 | 8 | 209.131 | 209.380 | 210.213 | 210.213 | 448.92 Mops/s | 11.33 | 1.00x | `0x1` | `0x6af822981da6d9f6` |
| `skew` | 2 | 8 | 110.189 | 110.403 | 110.816 | 110.816 | 851.62 Mops/s | 21.50 | 1.90x | `0x3` | `0x6af822981da6d9f6` |
| `skew` | 4 | 8 | 56.133 | 56.458 | 56.982 | 56.982 | 1663.65 Mops/s | 42.00 | 3.71x | `0xf` | `0x6af822981da6d9f6` |
| `skew` | 8 | 8 | 31.973 | 32.133 | 33.021 | 33.021 | 2905.22 Mops/s | 73.35 | 6.47x | `0xff` | `0x6af822981da6d9f6` |
| `pipeline` | 1 | 8 | 13.826 | 13.953 | 14.127 | 14.127 | 1145.28 pipelines/s | 35.79 | 1.00x | `0x1` | `0x80805fbe82324911` |
| `pipeline` | 2 | 8 | 50.918 | 51.336 | 52.206 | 52.206 | 310.14 pipelines/s | 9.69 | 0.27x | `0x3` | `0x80805fbe82324911` |
| `pipeline` | 4 | 8 | 89.820 | 92.378 | 94.533 | 94.533 | 173.24 pipelines/s | 5.41 | 0.15x | `0xf` | `0x80805fbe82324911` |
| `pipeline` | 8 | 8 | 124.607 | 133.857 | 141.376 | 141.376 | 119.78 pipelines/s | 3.74 | 0.10x | `0xff` | `0x80805fbe82324911` |
| `hostio` | 1 | 8 | 5.639 | 5.719 | 5.742 | 5.742 | 11194.59 ops/s | 174.92 | 1.00x | `0x1` | `0x53e7bd1dbb0a6f49` |
| `hostio` | 2 | 8 | 5.149 | 5.289 | 5.415 | 5.415 | 12055.83 ops/s | 188.37 | 1.08x | `0x3` | `0x53e7bd1dbb0a6f49` |
| `hostio` | 4 | 8 | 4.076 | 4.420 | 4.625 | 4.625 | 14555.44 ops/s | 227.43 | 1.30x | `0xf` | `0x53e7bd1dbb0a6f49` |
| `hostio` | 8 | 8 | 7.238 | 8.834 | 9.949 | 9.949 | 7250.16 ops/s | 113.28 | 0.65x | `0xff` | `0x53e7bd1dbb0a6f49` |
| `net` | 1 | 8 | 7.134 | 7.228 | 7.374 | 7.374 | 8831.74 dgrams/s | 17.25 | 1.00x | `0x1` | `0x6d323ed640f25384` |
| `net` | 2 | 8 | 10.062 | 10.317 | 11.354 | 11.354 | 6071.48 dgrams/s | 11.86 | 0.69x | `0x3` | `0x6d323ed640f25384` |
| `net` | 4 | 8 | 7.594 | 9.315 | 10.931 | 10.931 | 6676.88 dgrams/s | 13.04 | 0.76x | `0xf` | `0x6d323ed640f25384` |
| `net` | 8 | 8 | 6.687 | 8.146 | 9.213 | 9.213 | 7790.72 dgrams/s | 15.22 | 0.88x | `0xff` | `0x6d323ed640f25384` |
| `idle-step` | 1 | 8 | 0.022 | 0.023 | 0.028 | 0.028 | 40730.29 steps/s | 0.00 | 1.00x | `0x1` | `0x600d5afecafe0001` |
| `idle-step` | 2 | 8 | 0.039 | 0.040 | 0.049 | 0.049 | 23509.98 steps/s | 0.00 | 0.58x | `0x1` | `0x600d5afecafe0001` |
| `idle-step` | 4 | 8 | 0.040 | 0.040 | 0.047 | 0.047 | 23569.13 steps/s | 0.00 | 0.58x | `0x1` | `0x600d5afecafe0001` |
| `idle-step` | 8 | 8 | 0.041 | 0.042 | 0.084 | 0.084 | 20636.75 steps/s | 0.00 | 0.51x | `0x1` | `0x600d5afecafe0001` |
| `move` | 2 | 24 | 22.277 | 35.341 | 44.294 | 48.103 | 28.99 moves/s | 57.97 | - | `0x3` | `0xbeddaeca547491e9` |
| `move` | 4 | 24 | 22.244 | 34.110 | 44.835 | 49.293 | 29.47 moves/s | 58.95 | - | `0xf` | `0xbeddaeca547491e9` |
| `move` | 8 | 24 | 24.250 | 38.256 | 45.724 | 48.037 | 26.81 moves/s | 53.62 | - | `0xff` | `0xbeddaeca547491e9` |
| `python-boot` | 1 | 5 | 244.485 | 245.553 | 247.013 | 247.013 | 3.93 boots/s | 0.00 | 1.00x | `0x1` | `0x000000000000006e` |
| `python-boot` | 2 | 5 | 306.324 | 308.349 | 317.710 | 317.710 | 3.14 boots/s | 0.00 | 0.80x | `0x3` | `0x000000000000006e` |
| `python-boot` | 4 | 5 | 306.719 | 308.953 | 310.648 | 310.648 | 3.14 boots/s | 0.00 | 0.80x | `0xf` | `0x000000000000006e` |
| `python-boot` | 8 | 5 | 307.794 | 309.291 | 338.917 | 338.917 | 3.09 boots/s | 0.00 | 0.79x | `0xff` | `0x000000000000006e` |

### Host Process CPU vs. KVM Hardware Exits vs. Host Steps

| Suite | vCPUs | User+Sys CPU (ms) | CPU % Wall | Host Steps | Host CBs | KVM Exits | IO Exits | Halt Exits | IRQ Exits | Sig Exits | TLB Flush | PF Fixed |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `compute` | 1 | 777.55 | 100.0% | 8 | 0 | 788 | 8 | 0 | 780 | 0 | 0 | 0 |
| `compute` | 2 | 780.57 | 194.6% | 8 | 0 | 882 | 48 | 0 | 798 | 0 | 1 | 0 |
| `compute` | 4 | 799.64 | 390.0% | 8 | 0 | 1167 | 122 | 0 | 897 | 0 | 0 | 0 |
| `compute` | 8 | 926.39 | 693.0% | 8 | 0 | 1879 | 249 | 0 | 1205 | 0 | 0 | 0 |
| `skew` | 1 | 1676.53 | 100.0% | 8 | 0 | 1788 | 8 | 0 | 1780 | 0 | 0 | 0 |
| `skew` | 2 | 1766.00 | 199.8% | 8 | 0 | 2095 | 103 | 0 | 1894 | 0 | 0 | 0 |
| `skew` | 4 | 1759.72 | 389.0% | 8 | 0 | 2888 | 241 | 0 | 2176 | 0 | 0 | 0 |
| `skew` | 8 | 1993.74 | 769.7% | 8 | 0 | 6043 | 457 | 0 | 3719 | 0 | 0 | 0 |
| `pipeline` | 1 | 112.01 | 100.2% | 8 | 0 | 887 | 8 | 0 | 111 | 0 | 0 | 0 |
| `pipeline` | 2 | 812.95 | 197.0% | 8 | 0 | 12892 | 3319 | 0 | 3657 | 0 | 1 | 2 |
| `pipeline` | 4 | 2873.62 | 388.9% | 8 | 0 | 30425 | 4781 | 0 | 10059 | 0 | 3 | 2 |
| `pipeline` | 8 | 7611.59 | 712.3% | 8 | 0 | 63555 | 14295 | 0 | 17770 | 0 | 5 | 2 |
| `hostio` | 1 | 45.92 | 100.4% | 16 | 16 | 1584 | 1560 | 0 | 24 | 0 | 0 | 0 |
| `hostio` | 2 | 80.96 | 190.6% | 16 | 16 | 2084 | 1693 | 0 | 76 | 3 | 0 | 1 |
| `hostio` | 4 | 120.94 | 343.8% | 16 | 16 | 3178 | 2209 | 0 | 149 | 1 | 0 | 0 |
| `hostio` | 8 | 460.08 | 651.5% | 16 | 16 | 5897 | 3196 | 0 | 549 | 0 | 1 | 0 |
| `net` | 1 | 62.24 | 107.4% | 1552 | 0 | 2088 | 2072 | 0 | 16 | 0 | 0 | 0 |
| `net` | 2 | 118.74 | 140.8% | 792 | 0 | 2966 | 2233 | 0 | 73 | 0 | 2 | 0 |
| `net` | 4 | 148.22 | 193.3% | 408 | 0 | 4263 | 2703 | 0 | 172 | 62 | 16 | 0 |
| `net` | 8 | 196.98 | 299.7% | 220 | 0 | 4802 | 2828 | 0 | 237 | 34 | 86 | 0 |
| `idle-step` | 1 | 0.34 | 173.6% | 8 | 0 | 8 | 8 | 0 | 0 | 0 | 0 | 0 |
| `idle-step` | 2 | 0.54 | 157.8% | 8 | 0 | 8 | 8 | 0 | 0 | 0 | 0 | 0 |
| `idle-step` | 4 | 0.57 | 167.0% | 8 | 0 | 8 | 8 | 0 | 0 | 0 | 0 | 0 |
| `idle-step` | 8 | 0.72 | 185.0% | 8 | 0 | 9 | 8 | 0 | 1 | 0 | 0 | 0 |
| `move` | 2 | 790.08 | 84.0% | 25 | 0 | 13372 | 2858 | 0 | 2785 | 1 | 97 | 2212 |
| `move` | 4 | 982.09 | 106.1% | 25 | 0 | 18268 | 2930 | 0 | 4363 | 1 | 193 | 2411 |
| `move` | 8 | 2411.70 | 208.3% | 25 | 0 | 23198 | 3368 | 0 | 6652 | 0 | 396 | 2799 |
| `python-boot` | 1 | 1234.81 | 97.1% | 5 | 0 | 26897 | 115 | 0 | 1077 | 0 | 10 | 25350 |
| `python-boot` | 2 | 1567.05 | 98.3% | 5 | 0 | 30657 | 221 | 0 | 1412 | 0 | 20 | 26995 |
| `python-boot` | 4 | 1568.60 | 98.5% | 5 | 0 | 30722 | 247 | 0 | 1406 | 0 | 42 | 27035 |
| `python-boot` | 8 | 1615.00 | 99.9% | 5 | 0 | 30930 | 285 | 0 | 1518 | 0 | 93 | 27095 |

### Work-Stealing Balance (`skew`)

| vCPUs | Baseline Hottest vCPU Share | Optimized Hottest vCPU Share | Ideal Share | Baseline vs 1v | Optimized vs 1v |
|---:|---:|---:|---:|---:|---:|
| 1 | 100% | 100% | 100.0% | 1.00x | 1.00x |
| 2 | 89% | 50% | 50.0% | 1.12x | 1.90x |
| 4 | 84% | 26% | 25.0% | 1.19x | 3.71x |
| 8 | 42% | 13% | 12.5% | 2.18x | 6.47x |

### `PausedMachine` Live Move & Cold-Boot Lifecycle Breakdown

| Suite | vCPUs | Startup (ms) | Capture p50 (ms) | Resume In-Place p50 (ms) | Restore Cold p50 (ms) | Move In-Place p50 / p99 (ms) | Meta (KiB) | Sparse Img (KiB) | Sparse Scratch (KiB) | Total (KiB) | Sparse Ratio |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `idle-step` | 1 | 10.35 | - | - | - | - | - | - | - | - | - |
| `idle-step` | 2 | 22.21 | - | - | - | - | - | - | - | - | - |
| `idle-step` | 4 | 22.65 | - | - | - | - | - | - | - | - | - |
| `idle-step` | 8 | 26.08 | - | - | - | - | - | - | - | - | - |
| `move` | 2 | 21.29 | 26.402 | 9.121 | 15.596 | 24.239 / 29.408 | 32.4 | 1092.2 | 6404.4 | 7528.9 | 4.35x (77.0% saved) |
| `move` | 4 | 23.10 | 25.044 | 9.435 | 15.791 | 23.236 / 26.051 | 56.5 | 1124.2 | 6744.3 | 7925.1 | 4.13x (75.8% saved) |
| `move` | 8 | 25.02 | 27.772 | 10.779 | 17.095 | 27.601 / 33.539 | 104.9 | 1184.3 | 7440.3 | 8729.5 | 3.75x (73.4% saved) |
| `python-boot` | 1 | 245.55 | - | - | - | - | - | - | - | - | - |
| `python-boot` | 2 | 308.35 | 110.477 | 53.870 | 57.557 | 89.460 / 89.460 | 32.4 | 1092.2 | 48116.4 | 49241.0 | 5.32x (81.2% saved) |
| `python-boot` | 4 | 308.95 | 107.501 | 50.493 | 57.256 | 90.869 / 90.869 | 56.7 | 1124.2 | 48316.4 | 49497.3 | 5.30x (81.1% saved) |
| `python-boot` | 8 | 309.29 | 107.334 | 53.220 | 58.920 | 96.082 / 96.082 | 104.9 | 1156.2 | 48692.4 | 49953.6 | 5.25x (80.9% saved) |

### Hyperlight SMP Per-Port Exit, MSI, & Dormant-AP Telemetry

| Suite | vCPUs | VM Exits | VirtqNotify | Halt | SendIpi | ParkVcpu | Kick EINTR | Scalar OUT | Signal MSIs | Coalesced IPIs | Dormant AP Epochs |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `compute` | 2 | 48 | 0 | 8 | 24 | 16 | 0 | 24 | 24 | 0 | 0 |
| `compute` | 4 | 122 | 0 | 8 | 66 | 48 | 0 | 56 | 102 | 0 | 0 |
| `compute` | 8 | 249 | 0 | 8 | 127 | 114 | 0 | 122 | 317 | 0 | 0 |
| `skew` | 2 | 103 | 0 | 8 | 79 | 16 | 0 | 24 | 79 | 0 | 0 |
| `skew` | 4 | 241 | 0 | 8 | 177 | 56 | 0 | 64 | 419 | 0 | 0 |
| `skew` | 8 | 457 | 0 | 8 | 332 | 117 | 0 | 125 | 1735 | 0 | 0 |
| `pipeline` | 2 | 3319 | 0 | 8 | 3113 | 198 | 0 | 206 | 3113 | 0 | 0 |
| `pipeline` | 4 | 4781 | 0 | 8 | 3914 | 859 | 0 | 867 | 8200 | 8 | 0 |
| `pipeline` | 8 | 14295 | 0 | 8 | 8686 | 5601 | 0 | 5609 | 16403 | 65 | 0 |
| `hostio` | 2 | 1696 | 1354 | 24 | 161 | 154 | 3 | 178 | 161 | 0 | 4 |
| `hostio` | 4 | 2210 | 1390 | 24 | 402 | 393 | 1 | 417 | 427 | 3 | 39 |
| `hostio` | 8 | 3196 | 1199 | 24 | 981 | 992 | 0 | 1016 | 1098 | 4 | 105 |
| `net` | 2 | 2233 | 520 | 1061 | 331 | 321 | 0 | 1382 | 331 | 0 | 786 |
| `net` | 4 | 2765 | 874 | 514 | 661 | 654 | 62 | 1168 | 705 | 0 | 960 |
| `net` | 8 | 2862 | 1032 | 280 | 740 | 776 | 34 | 1056 | 885 | 0 | 1309 |
| `idle-step` | 2 | 8 | 0 | 8 | 0 | 0 | 0 | 8 | 0 | 0 | 8 |
| `idle-step` | 4 | 8 | 0 | 8 | 0 | 0 | 0 | 8 | 0 | 0 | 24 |
| `idle-step` | 8 | 8 | 0 | 8 | 0 | 0 | 0 | 8 | 0 | 0 | 56 |
| `move` | 2 | 2859 | 0 | 25 | 2760 | 73 | 1 | 98 | 2760 | 0 | 0 |
| `move` | 4 | 2931 | 0 | 25 | 2721 | 184 | 1 | 209 | 4260 | 7 | 0 |
| `move` | 8 | 3368 | 0 | 25 | 2890 | 453 | 0 | 478 | 5058 | 1 | 0 |
| `python-boot` | 2 | 221 | 105 | 10 | 68 | 33 | 0 | 43 | 68 | 0 | 0 |
| `python-boot` | 4 | 247 | 105 | 10 | 71 | 46 | 0 | 56 | 71 | 0 | 0 |
| `python-boot` | 8 | 285 | 105 | 10 | 70 | 65 | 0 | 75 | 70 | 0 | 20 |

---

## Baseline vs. Optimized Delta Tables

### Throughput Speedup, Latency Reduction, Exit Reduction, & CPU Savings

| Suite | vCPUs | Before p50 (ms) | After p50 (ms) | Speedup | Before Throughput | After Throughput | KVM Exits Delta | Host CPU Delta |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| `compute` | 1 | 101.223 | 97.065 | **1.04x** | 425.88 Mops/s | 444.16 Mops/s | 883 -> 788 (-10.8%) | 810.93 -> 777.55 ms (-4.1%) |
| `compute` | 2 | 52.948 | 49.965 | **1.06x** | 815.22 Mops/s | 860.82 Mops/s | 955 -> 882 (-7.6%) | 820.15 -> 780.57 ms (-4.8%) |
| `compute` | 4 | 27.656 | 25.483 | **1.09x** | 1557.21 Mops/s | 1684.03 Mops/s | 1322 -> 1167 (-11.7%) | 833.29 -> 799.64 ms (-4.0%) |
| `compute` | 8 | 19.898 | 16.614 | **1.20x** | 2160.22 Mops/s | 2582.72 Mops/s | 2512 -> 1879 (-25.2%) | 1003.42 -> 926.39 ms (-7.7%) |
| `skew` | 1 | 217.173 | 209.380 | **1.04x** | 433.02 Mops/s | 448.92 Mops/s | 1863 -> 1788 (-4.0%) | 1738.05 -> 1676.53 ms (-3.5%) |
| `skew` | 2 | 194.042 | 110.403 | **1.76x** | 483.95 Mops/s | 851.62 Mops/s | 3496 -> 2095 (-40.1%) | 3105.43 -> 1766.00 ms (-43.1%) |
| `skew` | 4 | 182.514 | 56.458 | **3.23x** | 515.14 Mops/s | 1663.65 Mops/s | 4214 -> 2888 (-31.5%) | 3121.00 -> 1759.72 ms (-43.6%) |
| `skew` | 8 | 99.046 | 32.133 | **3.08x** | 942.75 Mops/s | 2905.22 Mops/s | 7425 -> 6043 (-18.6%) | 2684.45 -> 1993.74 ms (-25.7%) |
| `pipeline` | 1 | 11.221 | 13.953 | **0.80x** | 1419.88 pipelines/s | 1145.28 pipelines/s | 878 -> 887 (+1.0%) | 90.31 -> 112.01 ms (+24.0%) |
| `pipeline` | 2 | 65.457 | 51.336 | **1.28x** | 238.56 pipelines/s | 310.14 pipelines/s | 15913 -> 12892 (-19.0%) | 938.47 -> 812.95 ms (-13.4%) |
| `pipeline` | 4 | 103.220 | 92.378 | **1.12x** | 155.16 pipelines/s | 173.24 pipelines/s | 26851 -> 30425 (+13.3%) | 2853.24 -> 2873.62 ms (+0.7%) |
| `pipeline` | 8 | 163.107 | 133.857 | **1.22x** | 97.21 pipelines/s | 119.78 pipelines/s | 62144 -> 63555 (+2.3%) | 7549.01 -> 7611.59 ms (+0.8%) |
| `hostio` | 1 | 12.097 | 5.719 | **2.12x** | 5266.24 ops/s | 11194.59 ops/s | 1593 -> 1584 (-0.6%) | 87.15 -> 45.92 ms (-47.3%) |
| `hostio` | 2 | 60.023 | 5.289 | **11.35x** | 1069.02 ops/s | 12055.83 ops/s | 13741 -> 2084 (-84.8%) | 683.95 -> 80.96 ms (-88.2%) |
| `hostio` | 4 | 65.890 | 4.420 | **14.91x** | 962.19 ops/s | 14555.44 ops/s | 23135 -> 3178 (-86.3%) | 1104.33 -> 120.94 ms (-89.0%) |
| `hostio` | 8 | 102.648 | 8.834 | **11.62x** | 625.98 ops/s | 7250.16 ops/s | 38295 -> 5897 (-84.6%) | 2673.90 -> 460.08 ms (-82.8%) |
| `net` | 1 | 6.971 | 7.228 | **0.96x** | 8914.22 dgrams/s | 8831.74 dgrams/s | 2096 -> 2088 (-0.4%) | 62.49 -> 62.24 ms (-0.4%) |
| `net` | 2 | 53.109 | 10.317 | **5.15x** | 1113.38 dgrams/s | 6071.48 dgrams/s | 10496 -> 2966 (-71.7%) | 688.07 -> 118.74 ms (-82.7%) |
| `net` | 4 | 53.806 | 9.315 | **5.78x** | 1192.09 dgrams/s | 6676.88 dgrams/s | 14722 -> 4263 (-71.0%) | 928.95 -> 148.22 ms (-84.0%) |
| `net` | 8 | 72.460 | 8.146 | **8.89x** | 862.08 dgrams/s | 7790.72 dgrams/s | 16806 -> 4802 (-71.4%) | 1832.39 -> 196.98 ms (-89.3%) |
| `idle-step` | 1 | 0.030 | 0.023 | **1.35x** | 30626.70 steps/s | 40730.29 steps/s | 16 -> 8 (-50.0%) | 0.41 -> 0.34 ms (-17.4%) |
| `idle-step` | 2 | 0.298 | 0.040 | **7.49x** | 3045.86 steps/s | 23509.98 steps/s | 56 -> 8 (-85.7%) | 4.05 -> 0.54 ms (-86.8%) |
| `idle-step` | 4 | 0.521 | 0.040 | **13.04x** | 1829.56 steps/s | 23569.13 steps/s | 137 -> 8 (-94.2%) | 9.76 -> 0.57 ms (-94.2%) |
| `idle-step` | 8 | 1.211 | 0.042 | **29.07x** | 805.16 steps/s | 20636.75 steps/s | 310 -> 9 (-97.1%) | 31.39 -> 0.72 ms (-97.7%) |
| `move` | 2 | 39.412 | 35.341 | **1.12x** | 25.92 moves/s | 28.99 moves/s | 28343 -> 13372 (-52.8%) | 1029.32 -> 790.08 ms (-23.2%) |
| `move` | 4 | 41.617 | 34.110 | **1.22x** | 24.59 moves/s | 29.47 moves/s | 31447 -> 18268 (-41.9%) | 1404.22 -> 982.09 ms (-30.1%) |
| `move` | 8 | 44.543 | 38.256 | **1.16x** | 23.96 moves/s | 26.81 moves/s | 38317 -> 23198 (-39.5%) | 2854.78 -> 2411.70 ms (-15.5%) |
| `python-boot` | 1 | 353.388 | 245.553 | **1.44x** | 2.62 boots/s | 3.93 boots/s | 88870 -> 26897 (-69.7%) | 1855.69 -> 1234.81 ms (-33.5%) |
| `python-boot` | 2 | 497.810 | 308.349 | **1.61x** | 1.95 boots/s | 3.14 boots/s | 91518 -> 30657 (-66.5%) | 2538.09 -> 1567.05 ms (-38.3%) |
| `python-boot` | 4 | 494.668 | 308.953 | **1.60x** | 1.95 boots/s | 3.14 boots/s | 91997 -> 30722 (-66.6%) | 2550.48 -> 1568.60 ms (-38.5%) |
| `python-boot` | 8 | 498.811 | 309.291 | **1.61x** | 1.94 boots/s | 3.09 boots/s | 92722 -> 30930 (-66.6%) | 2599.20 -> 1615.00 ms (-37.9%) |

### `PausedMachine` & Cold-Boot Lifecycle Deltas

| Suite | vCPUs | Startup Delta | Capture p50 Delta | Resume In-Place Delta | Restore Cold Delta | Move In-Place Delta | Sparse Payload Delta |
|---|---:|---:|---:|---:|---:|---:|---:|
| `idle-step` | 1 | 17.85 -> 10.35 ms (-42.0%) | - | - | - | - | - |
| `idle-step` | 2 | 30.98 -> 22.21 ms (-28.3%) | - | - | - | - | - |
| `idle-step` | 4 | 32.20 -> 22.65 ms (-29.7%) | - | - | - | - | - |
| `idle-step` | 8 | 34.87 -> 26.08 ms (-25.2%) | - | - | - | - | - |
| `move` | 2 | 30.00 -> 21.29 ms (-29.0%) | 29.56 -> 26.40 ms (-10.7%) | 10.03 -> 9.12 ms (-9.1%) | 16.18 -> 15.60 ms (-3.6%) | 29.26 -> 24.24 ms (-17.1%) | 7638347 -> 7709612 (+0.9%) |
| `move` | 4 | 31.79 -> 23.10 ms (-27.4%) | 30.78 -> 25.04 ms (-18.6%) | 10.89 -> 9.44 ms (-13.4%) | 17.22 -> 15.79 ms (-8.3%) | 30.62 -> 23.24 ms (-24.1%) | 8064563 -> 8115299 (+0.6%) |
| `move` | 8 | 35.71 -> 25.02 ms (-29.9%) | 31.88 -> 27.77 ms (-12.9%) | 11.83 -> 10.78 ms (-8.9%) | 18.28 -> 17.09 ms (-6.5%) | 30.54 -> 27.60 ms (-9.6%) | 8904664 -> 8939012 (+0.4%) |
| `python-boot` | 1 | 353.39 -> 245.55 ms (-30.5%) | - | - | - | - | - |
| `python-boot` | 2 | 497.81 -> 308.35 ms (-38.1%) | 193.78 -> 110.48 ms (-43.0%) | 116.21 -> 53.87 ms (-53.6%) | 214.69 -> 57.56 ms (-73.2%) | 245.65 -> 89.46 ms (-63.6%) | 50326989 -> 50422799 (+0.2%) |
| `python-boot` | 4 | 494.67 -> 308.95 ms (-37.5%) | 194.23 -> 107.50 ms (-44.7%) | 116.75 -> 50.49 ms (-56.8%) | 216.89 -> 57.26 ms (-73.6%) | 246.65 -> 90.87 ms (-63.2%) | 50589462 -> 50685259 (+0.2%) |
| `python-boot` | 8 | 498.81 -> 309.29 ms (-38.0%) | 195.41 -> 107.33 ms (-45.1%) | 117.50 -> 53.22 ms (-54.7%) | 215.37 -> 58.92 ms (-72.6%) | 250.35 -> 96.08 ms (-61.6%) | 51036163 -> 51152466 (+0.2%) |
