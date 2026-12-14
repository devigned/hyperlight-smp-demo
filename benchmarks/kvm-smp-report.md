# Linux KVM Multi-vCPU Benchmark Report: Baseline vs. Optimized SMP

Measured end-to-end performance comparison across `1, 2, 4, 8` vCPUs on Linux
x86-64 KVM (`enable_apicv=N`), comparing the stopped-machine correctness
baseline against the optimized ABI-14 multi-vCPU host/guest stack.

## Testbed and Dependency Tuples

- **Host OS / Kernel:** `linux` / `x86_64` (`7.0.0-1020-azure`)
- **Processor:** `INTEL(R) XEON(R) PLATINUM 8573C` (`8` vCPUs, `enable_apicv=N`)
- **Compiler:** `rustc 1.100.1` (`--release --features kvm-smp`)
- **CPython Initrd (Baseline):** `python-conformance.cpio` (`71,412,736` B, SHA-256 `c355a2cf5d2eeb83fa278c288090c9520843d2f28224d9260f7c9eb93b3a5330`)
- **CPython Initrd (Optimized):** `python-conformance.cpio` (`71,410,688` B, SHA-256 `2e399c8770cc263d2bc2f7740d70eac0938bb715dfbaab50bf5c06b5cebdfa31`)

| Component | Baseline Revision | Optimized Revision |
|---|---|---|
| `devigned/hyperlight-unikraft` | `91f27a00f019ec431f8bbc97c39eb4869753ffeb` | `7efc5d18b1688f52ab37f27dcb141179314d73e4` |
| `devigned/hyperlight` | `6dac532ab75e7ca8f02220cafa52df80246d9d37` | `b15a78f6402b662a6b854b10e568b523139c5a74` |
| `devigned/unikraft` | `d78e7f834eafe14af819455ed0d649489e8d9d5e` | `2fdf738f468bcbf040f2393d17e82169dfdebef3` |
| `elfloader_hyperlight-x86_64` | `084f73dc…` (`978,504` B) | `5ae14490…` (`1,003,224` B) |

## Architectural Optimizations Evaluated

1. **Persistent `ApPool` & Dormant-AP Epoch Elision:** Replaces per-step OS
   thread spawning with persistent AP workers and skips entering untimed-parked
   APs that have zero pending wake bits, cutting `8`-vCPU quiescent `idle-step`
   latency from `1.211 ms` to `0.043 ms` (`28.41x`) and KVM exits from `310` to
   `8` (`-97.4%`, `1.0` exit/step across `1, 2, 4, 8` vCPUs).
2. **Non-Kicking Host Scratch Access & Inline `hostfs` Servicing:** Services
   `G2H` virtqueue reads/writes and host callbacks without kicking sibling
   running vCPUs out of `KVM_RUN` via `SIGRTMIN`, reducing kernel
   `kvm_exits.signal_exits` from `18,173 -> 0` on `8`-vCPU `pipeline`,
   `6,212 -> 1` on `8`-vCPU `hostio`, and `1,187 -> 0` on `8`-vCPU `move` (and
   per-port `Kick EINTR` counters exposed by `AppSandbox::kvm_smp_exit_stats()`
   from `28,455 -> 0` on `8`-vCPU `pipeline` and `13,696 -> 0` on `8`-vCPU
   `move`). Paired with inline `hostfs` virtqueue servicing (`Host Steps`
   reduced from `1,552 / 783 / 385 / 191` to `16`), `hostio` speeds up
   `11.38x`–`13.67x` on `2, 4, 8` vCPUs (`206.24 MiB/s` at `4` vCPUs, `1.20x`
   scaling vs `1` vCPU) and `net` speeds up `4.91x`–`10.66x` (`8,342.10 dgrams/s`
   at `8` vCPUs).
3. **Cooperative Idle-AP Work Stealing (`schedcoop`):** Allows idle APs to steal
   runnable threads from sibling run queues across cooperative yields, reducing
   `skew` hottest-vCPU work share from `89% / 84% / 42%` to `50% / 26% / 13%`
   (matching ideal `50.0% / 25.0% / 12.5%`) and lifting `skew` scaling vs `1`
   vCPU from `1.12x / 1.19x / 2.18x` to `1.92x / 3.75x / 6.57x`
   (`1.71x / 3.15x / 3.00x` wall speedup).
4. **`SealedKvmSmpInitrd` & 2 MiB EPT Cold-Boot Mapping:** Pre-seals the guest
   CPIO into an immutable `memfd` reused zero-copy across boots and
   `PausedMachine` restores while reducing EPT fault traffic (`pf_fixed`
   `-69.2%` to `-70.9%` on `python-boot` and `-85.2%` to `-86.4%` on `move`).
   On `8`-vCPU `move` (`32 MiB` scratch), cold startup dropped from `35.71 ms`
   to `25.39 ms` (`-28.9%`), cold `PausedMachine` restore p50 from `18.28 ms`
   to `17.75 ms` (`-2.8%`), and in-place live move p50 from `30.54 ms` to
   `27.40 ms` (`-10.3%`; `24.87 ms` at `2` vCPUs and `25.63 ms` at `4` vCPUs).
   On `8`-vCPU `python-boot` (`71.4 MiB` CPIO, `256 MiB` scratch), cold startup
   dropped from `498.81 ms` to `316.86 ms` (`1.57x`, `-36.5%`), cold
   `PausedMachine` restore p50 from `215.37 ms` to `60.45 ms` (`3.56x`,
   `-71.9%`), and in-place live move p50 from `250.35 ms` to `95.55 ms`
   (`2.62x`, `-61.8%`).

---

## Optimized Suite Measurements (`7efc5d18` + `b15a78f6` + `2fdf738f`)

### Latency, Throughput, and Multi-vCPU Scaling

| Suite | vCPUs | Iters | min (ms) | p50 (ms) | p95 (ms) | p99 (ms) | Throughput | MiB/s | Scale vs 1v | CPUs | Digest |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---|---|
| `compute` | 1 | 8 | 99.159 | 99.279 | 99.989 | 99.989 | 434.08 Mops/s | 10.06 | 1.00x | `0x1` | `0xefde3c691f226b7d` |
| `compute` | 2 | 8 | 51.660 | 51.842 | 52.182 | 52.182 | 831.07 Mops/s | 19.26 | 1.91x | `0x3` | `0xefde3c691f226b7d` |
| `compute` | 4 | 8 | 26.162 | 26.336 | 26.489 | 26.489 | 1639.10 Mops/s | 37.98 | 3.78x | `0xf` | `0xefde3c691f226b7d` |
| `compute` | 8 | 8 | 17.272 | 17.354 | 17.595 | 17.595 | 2482.47 Mops/s | 57.52 | 5.72x | `0xff` | `0xefde3c691f226b7d` |
| `skew` | 1 | 8 | 215.350 | 215.931 | 221.123 | 221.123 | 433.15 Mops/s | 10.94 | 1.00x | `0x1` | `0x6af822981da6d9f6` |
| `skew` | 2 | 8 | 113.205 | 113.334 | 113.446 | 113.446 | 829.87 Mops/s | 20.95 | 1.92x | `0x3` | `0x6af822981da6d9f6` |
| `skew` | 4 | 8 | 57.826 | 57.916 | 58.088 | 58.088 | 1623.75 Mops/s | 41.00 | 3.75x | `0xf` | `0x6af822981da6d9f6` |
| `skew` | 8 | 8 | 32.975 | 33.000 | 33.252 | 33.252 | 2845.25 Mops/s | 71.84 | 6.57x | `0xff` | `0x6af822981da6d9f6` |
| `pipeline` | 1 | 8 | 14.229 | 14.303 | 14.414 | 14.414 | 1116.99 pipelines/s | 34.91 | 1.00x | `0x1` | `0x80805fbe82324911` |
| `pipeline` | 2 | 8 | 52.969 | 53.348 | 53.969 | 53.969 | 298.88 pipelines/s | 9.34 | 0.27x | `0x3` | `0x80805fbe82324911` |
| `pipeline` | 4 | 8 | 87.186 | 88.802 | 90.119 | 90.119 | 179.80 pipelines/s | 5.62 | 0.16x | `0xf` | `0x80805fbe82324911` |
| `pipeline` | 8 | 8 | 129.102 | 140.349 | 151.710 | 151.710 | 113.72 pipelines/s | 3.55 | 0.10x | `0xff` | `0x80805fbe82324911` |
| `hostio` | 1 | 8 | 5.772 | 5.805 | 5.879 | 5.879 | 10993.36 ops/s | 171.77 | 1.00x | `0x1` | `0x53e7bd1dbb0a6f49` |
| `hostio` | 2 | 8 | 5.117 | 5.210 | 5.491 | 5.491 | 12214.08 ops/s | 190.84 | 1.11x | `0x3` | `0x53e7bd1dbb0a6f49` |
| `hostio` | 4 | 8 | 4.487 | 4.820 | 5.376 | 5.376 | 13199.55 ops/s | 206.24 | 1.20x | `0xf` | `0x53e7bd1dbb0a6f49` |
| `hostio` | 8 | 8 | 8.646 | 9.023 | 9.519 | 9.519 | 7032.15 ops/s | 109.88 | 0.64x | `0xff` | `0x53e7bd1dbb0a6f49` |
| `net` | 1 | 8 | 7.417 | 7.575 | 7.627 | 7.627 | 8463.23 dgrams/s | 16.53 | 1.00x | `0x1` | `0x6d323ed640f25384` |
| `net` | 2 | 8 | 10.215 | 10.812 | 11.531 | 11.531 | 5881.04 dgrams/s | 11.49 | 0.69x | `0x3` | `0x6d323ed640f25384` |
| `net` | 4 | 8 | 7.851 | 8.973 | 10.512 | 10.512 | 6961.38 dgrams/s | 13.60 | 0.82x | `0xf` | `0x6d323ed640f25384` |
| `net` | 8 | 8 | 6.269 | 6.794 | 8.371 | 8.371 | 8342.10 dgrams/s | 16.29 | 0.99x | `0xff` | `0x6d323ed640f25384` |
| `idle-step` | 1 | 8 | 0.023 | 0.023 | 0.027 | 0.027 | 40041.44 steps/s | 0.00 | 1.00x | `0x1` | `0x600d5afecafe0001` |
| `idle-step` | 2 | 8 | 0.040 | 0.040 | 0.061 | 0.061 | 22477.02 steps/s | 0.00 | 0.56x | `0x1` | `0x600d5afecafe0001` |
| `idle-step` | 4 | 8 | 0.041 | 0.041 | 0.049 | 0.049 | 22869.36 steps/s | 0.00 | 0.57x | `0x1` | `0x600d5afecafe0001` |
| `idle-step` | 8 | 8 | 0.042 | 0.043 | 0.051 | 0.051 | 22121.63 steps/s | 0.00 | 0.55x | `0x1` | `0x600d5afecafe0001` |
| `move` | 2 | 24 | 24.287 | 35.467 | 47.911 | 50.349 | 28.21 moves/s | 56.42 | - | `0x3` | `0xbeddaeca547491e9` |
| `move` | 4 | 24 | 23.412 | 37.040 | 43.404 | 45.064 | 28.17 moves/s | 56.34 | - | `0xf` | `0xbeddaeca547491e9` |
| `move` | 8 | 24 | 24.063 | 40.630 | 47.858 | 49.177 | 26.36 moves/s | 52.73 | - | `0xff` | `0xbeddaeca547491e9` |
| `python-boot` | 1 | 5 | 248.087 | 248.591 | 249.068 | 249.068 | 3.84 boots/s | 0.00 | 1.00x | `0x1` | `0x000000000000006e` |
| `python-boot` | 2 | 5 | 312.455 | 314.989 | 319.699 | 319.699 | 3.08 boots/s | 0.00 | 0.80x | `0x3` | `0x000000000000006e` |
| `python-boot` | 4 | 5 | 309.522 | 311.099 | 313.558 | 313.558 | 3.12 boots/s | 0.00 | 0.81x | `0xf` | `0x000000000000006e` |
| `python-boot` | 8 | 5 | 313.904 | 316.858 | 317.277 | 317.277 | 3.09 boots/s | 0.00 | 0.80x | `0xff` | `0x000000000000006e` |

### Host Process CPU vs. KVM Hardware Exits vs. Host Steps

| Suite | vCPUs | User+Sys CPU (ms) | CPU % Wall | Host Steps | Host CBs | KVM Exits | IO Exits | Halt Exits | IRQ Exits | Sig Exits | TLB Flush | PF Fixed |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `compute` | 1 | 795.63 | 100.0% | 8 | 0 | 817 | 8 | 0 | 809 | 0 | 0 | 0 |
| `compute` | 2 | 813.18 | 195.7% | 8 | 0 | 943 | 49 | 0 | 852 | 0 | 0 | 0 |
| `compute` | 4 | 816.00 | 387.4% | 8 | 0 | 1169 | 124 | 0 | 897 | 0 | 3 | 0 |
| `compute` | 8 | 950.68 | 683.6% | 8 | 0 | 1896 | 251 | 0 | 1229 | 0 | 6 | 0 |
| `skew` | 1 | 1737.56 | 100.0% | 8 | 0 | 1808 | 8 | 0 | 1800 | 0 | 1 | 0 |
| `skew` | 2 | 1812.71 | 199.9% | 8 | 0 | 2159 | 106 | 0 | 1947 | 0 | 0 | 0 |
| `skew` | 4 | 1776.63 | 383.3% | 8 | 0 | 2948 | 248 | 0 | 2204 | 0 | 0 | 0 |
| `skew` | 8 | 2045.09 | 773.2% | 8 | 0 | 6246 | 468 | 0 | 3856 | 0 | 2 | 0 |
| `pipeline` | 1 | 114.86 | 100.2% | 8 | 0 | 895 | 8 | 0 | 119 | 0 | 0 | 0 |
| `pipeline` | 2 | 841.68 | 196.5% | 8 | 0 | 17216 | 4504 | 0 | 4830 | 0 | 0 | 3 |
| `pipeline` | 4 | 2755.71 | 387.1% | 8 | 0 | 36770 | 5900 | 0 | 11866 | 0 | 0 | 3 |
| `pipeline` | 8 | 7977.32 | 708.7% | 8 | 0 | 73374 | 15307 | 0 | 21001 | 0 | 4 | 3 |
| `hostio` | 1 | 46.79 | 100.5% | 16 | 16 | 1582 | 1560 | 0 | 22 | 0 | 0 | 0 |
| `hostio` | 2 | 80.39 | 191.8% | 16 | 16 | 2099 | 1701 | 0 | 82 | 1 | 0 | 0 |
| `hostio` | 4 | 135.22 | 348.6% | 16 | 16 | 3693 | 2430 | 0 | 165 | 1 | 2 | 0 |
| `hostio` | 8 | 482.99 | 663.4% | 16 | 16 | 5776 | 3111 | 0 | 591 | 1 | 5 | 0 |
| `net` | 1 | 65.00 | 107.4% | 1552 | 0 | 2086 | 2070 | 0 | 16 | 0 | 0 | 0 |
| `net` | 2 | 122.79 | 141.0% | 792 | 0 | 2991 | 2253 | 0 | 60 | 3 | 2 | 0 |
| `net` | 4 | 155.72 | 211.7% | 428 | 0 | 5180 | 2825 | 0 | 393 | 54 | 8 | 0 |
| `net` | 8 | 190.55 | 310.5% | 191 | 0 | 4680 | 2748 | 0 | 251 | 31 | 77 | 0 |
| `idle-step` | 1 | 0.35 | 175.7% | 8 | 0 | 8 | 8 | 0 | 0 | 0 | 0 | 0 |
| `idle-step` | 2 | 0.54 | 151.7% | 8 | 0 | 8 | 8 | 0 | 0 | 0 | 0 | 0 |
| `idle-step` | 4 | 0.59 | 169.8% | 8 | 0 | 8 | 8 | 0 | 0 | 0 | 0 | 0 |
| `idle-step` | 8 | 0.70 | 193.8% | 8 | 0 | 8 | 8 | 0 | 0 | 0 | 0 | 0 |
| `move` | 2 | 825.27 | 85.3% | 25 | 0 | 13555 | 2902 | 0 | 2851 | 0 | 97 | 2236 |
| `move` | 4 | 1001.75 | 104.0% | 25 | 0 | 18214 | 2918 | 0 | 4288 | 0 | 193 | 2434 |
| `move` | 8 | 1681.20 | 158.0% | 25 | 0 | 22193 | 3336 | 0 | 5773 | 0 | 395 | 2821 |
| `python-boot` | 1 | 1249.61 | 95.9% | 5 | 0 | 26905 | 115 | 0 | 1085 | 0 | 10 | 25350 |
| `python-boot` | 2 | 1593.24 | 98.1% | 5 | 0 | 30637 | 215 | 0 | 1411 | 0 | 20 | 26990 |
| `python-boot` | 4 | 1581.84 | 98.9% | 5 | 0 | 30759 | 245 | 0 | 1445 | 0 | 40 | 27035 |
| `python-boot` | 8 | 1620.02 | 100.0% | 5 | 0 | 30957 | 293 | 0 | 1529 | 0 | 93 | 27090 |

### Work-Stealing Balance (`skew`)

| vCPUs | Baseline Hottest vCPU Share | Optimized Hottest vCPU Share | Ideal Share | Baseline vs 1v | Optimized vs 1v |
|---:|---:|---:|---:|---:|---:|
| 1 | 100% | 100% | 100.0% | 1.00x | 1.00x |
| 2 | 89% | 50% | 50.0% | 1.12x | 1.92x |
| 4 | 84% | 26% | 25.0% | 1.19x | 3.75x |
| 8 | 42% | 13% | 12.5% | 2.18x | 6.57x |

### `PausedMachine` Live Move & Cold-Boot Lifecycle Breakdown

| Suite | vCPUs | Startup (ms) | Capture p50 (ms) | Resume In-Place p50 (ms) | Restore Cold p50 (ms) | Move In-Place p50 / p99 (ms) | Meta (KiB) | Sparse Img (KiB) | Sparse Scratch (KiB) | Total (KiB) | Sparse Ratio |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `idle-step` | 1 | 10.30 | - | - | - | - | - | - | - | - | - |
| `idle-step` | 2 | 23.18 | - | - | - | - | - | - | - | - | - |
| `idle-step` | 4 | 23.55 | - | - | - | - | - | - | - | - | - |
| `idle-step` | 8 | 25.35 | - | - | - | - | - | - | - | - | - |
| `move` | 2 | 23.25 | 26.278 | 9.338 | 16.160 | 24.875 / 30.573 | 32.4 | 1084.2 | 6404.4 | 7520.9 | 4.36x (77.0% saved) |
| `move` | 4 | 23.68 | 26.931 | 9.660 | 16.173 | 25.628 / 29.384 | 56.5 | 1120.2 | 6744.3 | 7921.1 | 4.14x (75.8% saved) |
| `move` | 8 | 25.39 | 29.442 | 11.194 | 17.755 | 27.397 / 28.730 | 104.8 | 1176.3 | 7440.3 | 8721.5 | 3.76x (73.4% saved) |
| `python-boot` | 1 | 248.59 | - | - | - | - | - | - | - | - | - |
| `python-boot` | 2 | 314.99 | 107.907 | 52.111 | 58.004 | 94.630 / 94.630 | 32.4 | 1084.2 | 48116.4 | 49233.0 | 5.32x (81.2% saved) |
| `python-boot` | 4 | 311.10 | 112.565 | 51.428 | 58.329 | 93.964 / 93.964 | 56.7 | 1120.2 | 48316.4 | 49493.3 | 5.30x (81.1% saved) |
| `python-boot` | 8 | 316.86 | 111.641 | 53.350 | 60.448 | 95.551 / 95.551 | 104.9 | 1148.2 | 48692.4 | 49945.6 | 5.25x (80.9% saved) |

### Hyperlight SMP Per-Port Exit, MSI, & Dormant-AP Telemetry

| Suite | vCPUs | VM Exits | VirtqNotify | Halt | SendIpi | ParkVcpu | Kick EINTR | Scalar OUT | Signal MSIs | Coalesced IPIs | Dormant AP Epochs |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `compute` | 2 | 49 | 0 | 8 | 25 | 16 | 0 | 24 | 25 | 0 | 0 |
| `compute` | 4 | 124 | 0 | 8 | 67 | 49 | 0 | 57 | 100 | 0 | 0 |
| `compute` | 8 | 251 | 0 | 8 | 130 | 113 | 0 | 121 | 317 | 0 | 0 |
| `skew` | 2 | 106 | 0 | 8 | 82 | 16 | 0 | 24 | 82 | 0 | 0 |
| `skew` | 4 | 248 | 0 | 8 | 184 | 56 | 0 | 64 | 440 | 0 | 0 |
| `skew` | 8 | 468 | 0 | 8 | 342 | 118 | 0 | 126 | 1796 | 0 | 0 |
| `pipeline` | 2 | 4504 | 0 | 8 | 4295 | 201 | 0 | 209 | 4295 | 0 | 0 |
| `pipeline` | 4 | 5900 | 0 | 8 | 5065 | 827 | 0 | 835 | 10164 | 7 | 0 |
| `pipeline` | 8 | 15307 | 0 | 8 | 9809 | 5490 | 0 | 5498 | 19334 | 51 | 0 |
| `hostio` | 2 | 1702 | 1360 | 24 | 161 | 156 | 1 | 180 | 161 | 0 | 4 |
| `hostio` | 4 | 2431 | 1335 | 24 | 538 | 533 | 1 | 557 | 564 | 5 | 37 |
| `hostio` | 8 | 3112 | 1163 | 24 | 955 | 969 | 1 | 993 | 1068 | 4 | 101 |
| `net` | 2 | 2256 | 520 | 1062 | 342 | 329 | 3 | 1391 | 342 | 0 | 782 |
| `net` | 4 | 2879 | 811 | 560 | 758 | 696 | 54 | 1256 | 1031 | 0 | 1142 |
| `net` | 8 | 2779 | 1084 | 238 | 712 | 714 | 31 | 952 | 853 | 0 | 1026 |
| `idle-step` | 2 | 8 | 0 | 8 | 0 | 0 | 0 | 8 | 0 | 0 | 8 |
| `idle-step` | 4 | 8 | 0 | 8 | 0 | 0 | 0 | 8 | 0 | 0 | 24 |
| `idle-step` | 8 | 8 | 0 | 8 | 0 | 0 | 0 | 8 | 0 | 0 | 56 |
| `move` | 2 | 2902 | 0 | 25 | 2799 | 78 | 0 | 103 | 2797 | 2 | 0 |
| `move` | 4 | 2918 | 0 | 25 | 2701 | 192 | 0 | 217 | 4238 | 3 | 0 |
| `move` | 8 | 3336 | 0 | 25 | 2860 | 451 | 0 | 476 | 4990 | 0 | 0 |
| `python-boot` | 2 | 215 | 105 | 10 | 65 | 30 | 0 | 40 | 65 | 0 | 0 |
| `python-boot` | 4 | 245 | 105 | 10 | 70 | 45 | 0 | 55 | 70 | 0 | 0 |
| `python-boot` | 8 | 293 | 105 | 10 | 74 | 69 | 0 | 79 | 74 | 0 | 20 |

---

## Baseline vs. Optimized Delta Tables

### Throughput Speedup, Latency Reduction, Exit Reduction, & CPU Savings

| Suite | vCPUs | Before p50 (ms) | After p50 (ms) | Speedup | Before Throughput | After Throughput | KVM Exits Delta | Host CPU Delta |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| `compute` | 1 | 101.223 | 99.279 | **1.02x** | 425.88 Mops/s | 434.08 Mops/s | 883 -> 817 (-7.5%) | 810.93 -> 795.63 ms (-1.9%) |
| `compute` | 2 | 52.948 | 51.842 | **1.02x** | 815.22 Mops/s | 831.07 Mops/s | 955 -> 943 (-1.3%) | 820.15 -> 813.18 ms (-0.8%) |
| `compute` | 4 | 27.656 | 26.336 | **1.05x** | 1557.21 Mops/s | 1639.10 Mops/s | 1322 -> 1169 (-11.6%) | 833.29 -> 816.00 ms (-2.1%) |
| `compute` | 8 | 19.898 | 17.354 | **1.15x** | 2160.22 Mops/s | 2482.47 Mops/s | 2512 -> 1896 (-24.5%) | 1003.42 -> 950.68 ms (-5.3%) |
| `skew` | 1 | 217.173 | 215.931 | **1.01x** | 433.02 Mops/s | 433.15 Mops/s | 1863 -> 1808 (-3.0%) | 1738.05 -> 1737.56 ms (-0.0%) |
| `skew` | 2 | 194.042 | 113.334 | **1.71x** | 483.95 Mops/s | 829.87 Mops/s | 3496 -> 2159 (-38.2%) | 3105.43 -> 1812.71 ms (-41.6%) |
| `skew` | 4 | 182.514 | 57.916 | **3.15x** | 515.14 Mops/s | 1623.75 Mops/s | 4214 -> 2948 (-30.0%) | 3121.00 -> 1776.63 ms (-43.1%) |
| `skew` | 8 | 99.046 | 33.000 | **3.00x** | 942.75 Mops/s | 2845.25 Mops/s | 7425 -> 6246 (-15.9%) | 2684.45 -> 2045.09 ms (-23.8%) |
| `pipeline` | 1 | 11.221 | 14.303 | **0.78x** | 1419.88 pipelines/s | 1116.99 pipelines/s | 878 -> 895 (+1.9%) | 90.31 -> 114.86 ms (+27.2%) |
| `pipeline` | 2 | 65.457 | 53.348 | **1.23x** | 238.56 pipelines/s | 298.88 pipelines/s | 15913 -> 17216 (+8.2%) | 938.47 -> 841.68 ms (-10.3%) |
| `pipeline` | 4 | 103.220 | 88.802 | **1.16x** | 155.16 pipelines/s | 179.80 pipelines/s | 26851 -> 36770 (+36.9%) | 2853.24 -> 2755.71 ms (-3.4%) |
| `pipeline` | 8 | 163.107 | 140.349 | **1.16x** | 97.21 pipelines/s | 113.72 pipelines/s | 62144 -> 73374 (+18.1%) | 7549.01 -> 7977.32 ms (+5.7%) |
| `hostio` | 1 | 12.097 | 5.805 | **2.08x** | 5266.24 ops/s | 10993.36 ops/s | 1593 -> 1582 (-0.7%) | 87.15 -> 46.79 ms (-46.3%) |
| `hostio` | 2 | 60.023 | 5.210 | **11.52x** | 1069.02 ops/s | 12214.08 ops/s | 13741 -> 2099 (-84.7%) | 683.95 -> 80.39 ms (-88.2%) |
| `hostio` | 4 | 65.890 | 4.820 | **13.67x** | 962.19 ops/s | 13199.55 ops/s | 23135 -> 3693 (-84.0%) | 1104.33 -> 135.22 ms (-87.8%) |
| `hostio` | 8 | 102.648 | 9.023 | **11.38x** | 625.98 ops/s | 7032.15 ops/s | 38295 -> 5776 (-84.9%) | 2673.90 -> 482.99 ms (-81.9%) |
| `net` | 1 | 6.971 | 7.575 | **0.92x** | 8914.22 dgrams/s | 8463.23 dgrams/s | 2096 -> 2086 (-0.5%) | 62.49 -> 65.00 ms (+4.0%) |
| `net` | 2 | 53.109 | 10.812 | **4.91x** | 1113.38 dgrams/s | 5881.04 dgrams/s | 10496 -> 2991 (-71.5%) | 688.07 -> 122.79 ms (-82.2%) |
| `net` | 4 | 53.806 | 8.973 | **6.00x** | 1192.09 dgrams/s | 6961.38 dgrams/s | 14722 -> 5180 (-64.8%) | 928.95 -> 155.72 ms (-83.2%) |
| `net` | 8 | 72.460 | 6.794 | **10.66x** | 862.08 dgrams/s | 8342.10 dgrams/s | 16806 -> 4680 (-72.2%) | 1832.39 -> 190.55 ms (-89.6%) |
| `idle-step` | 1 | 0.030 | 0.023 | **1.32x** | 30626.70 steps/s | 40041.44 steps/s | 16 -> 8 (-50.0%) | 0.41 -> 0.35 ms (-15.0%) |
| `idle-step` | 2 | 0.298 | 0.040 | **7.38x** | 3045.86 steps/s | 22477.02 steps/s | 56 -> 8 (-85.7%) | 4.05 -> 0.54 ms (-86.7%) |
| `idle-step` | 4 | 0.521 | 0.041 | **12.67x** | 1829.56 steps/s | 22869.36 steps/s | 137 -> 8 (-94.2%) | 9.76 -> 0.59 ms (-93.9%) |
| `idle-step` | 8 | 1.211 | 0.043 | **28.41x** | 805.16 steps/s | 22121.63 steps/s | 310 -> 8 (-97.4%) | 31.39 -> 0.70 ms (-97.8%) |
| `move` | 2 | 39.412 | 35.467 | **1.11x** | 25.92 moves/s | 28.21 moves/s | 28343 -> 13555 (-52.2%) | 1029.32 -> 825.27 ms (-19.8%) |
| `move` | 4 | 41.617 | 37.040 | **1.12x** | 24.59 moves/s | 28.17 moves/s | 31447 -> 18214 (-42.1%) | 1404.22 -> 1001.75 ms (-28.7%) |
| `move` | 8 | 44.543 | 40.630 | **1.10x** | 23.96 moves/s | 26.36 moves/s | 38317 -> 22193 (-42.1%) | 2854.78 -> 1681.20 ms (-41.1%) |
| `python-boot` | 1 | 353.388 | 248.591 | **1.42x** | 2.62 boots/s | 3.84 boots/s | 88870 -> 26905 (-69.7%) | 1855.69 -> 1249.61 ms (-32.7%) |
| `python-boot` | 2 | 497.810 | 314.989 | **1.58x** | 1.95 boots/s | 3.08 boots/s | 91518 -> 30637 (-66.5%) | 2538.09 -> 1593.24 ms (-37.2%) |
| `python-boot` | 4 | 494.668 | 311.099 | **1.59x** | 1.95 boots/s | 3.12 boots/s | 91997 -> 30759 (-66.6%) | 2550.48 -> 1581.84 ms (-38.0%) |
| `python-boot` | 8 | 498.811 | 316.858 | **1.57x** | 1.94 boots/s | 3.09 boots/s | 92722 -> 30957 (-66.6%) | 2599.20 -> 1620.02 ms (-37.7%) |

### `PausedMachine` & Cold-Boot Lifecycle Deltas

| Suite | vCPUs | Startup Delta | Capture p50 Delta | Resume In-Place Delta | Restore Cold Delta | Move In-Place Delta | Sparse Payload Delta |
|---|---:|---:|---:|---:|---:|---:|---:|
| `idle-step` | 1 | 17.85 -> 10.30 ms (-42.3%) | - | - | - | - | - |
| `idle-step` | 2 | 30.98 -> 23.18 ms (-25.2%) | - | - | - | - | - |
| `idle-step` | 4 | 32.20 -> 23.55 ms (-26.9%) | - | - | - | - | - |
| `idle-step` | 8 | 34.87 -> 25.35 ms (-27.3%) | - | - | - | - | - |
| `move` | 2 | 30.00 -> 23.25 ms (-22.5%) | 29.56 -> 26.28 ms (-11.1%) | 10.03 -> 9.34 ms (-6.9%) | 16.18 -> 16.16 ms (-0.1%) | 29.26 -> 24.87 ms (-15.0%) | 7638347 -> 7701400 (+0.8%) |
| `move` | 4 | 31.79 -> 23.68 ms (-25.5%) | 30.78 -> 26.93 ms (-12.5%) | 10.89 -> 9.66 ms (-11.3%) | 17.22 -> 16.17 ms (-6.1%) | 30.62 -> 25.63 ms (-16.3%) | 8064563 -> 8111179 (+0.6%) |
| `move` | 8 | 35.71 -> 25.39 ms (-28.9%) | 31.88 -> 29.44 ms (-7.6%) | 11.83 -> 11.19 ms (-5.4%) | 18.28 -> 17.75 ms (-2.8%) | 30.54 -> 27.40 ms (-10.3%) | 8904664 -> 8930777 (+0.3%) |
| `python-boot` | 1 | 353.39 -> 248.59 ms (-29.7%) | - | - | - | - | - |
| `python-boot` | 2 | 497.81 -> 314.99 ms (-36.7%) | 193.78 -> 107.91 ms (-44.3%) | 116.21 -> 52.11 ms (-55.2%) | 214.69 -> 58.00 ms (-73.0%) | 245.65 -> 94.63 ms (-61.5%) | 50326989 -> 50414596 (+0.2%) |
| `python-boot` | 4 | 494.67 -> 311.10 ms (-37.1%) | 194.23 -> 112.56 ms (-42.0%) | 116.75 -> 51.43 ms (-56.0%) | 216.89 -> 58.33 ms (-73.1%) | 246.65 -> 93.96 ms (-61.9%) | 50589462 -> 50681174 (+0.2%) |
| `python-boot` | 8 | 498.81 -> 316.86 ms (-36.5%) | 195.41 -> 111.64 ms (-42.9%) | 117.50 -> 53.35 ms (-54.6%) | 215.37 -> 60.45 ms (-71.9%) | 250.35 -> 95.55 ms (-61.8%) | 51036163 -> 51144246 (+0.2%) |
