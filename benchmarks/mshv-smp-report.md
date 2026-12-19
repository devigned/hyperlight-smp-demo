# Linux MSHV Multi-vCPU Benchmark Report

Measured end-to-end multi-vCPU performance across `1, 2, 4, 8` vCPUs on Linux
`x86_64` Microsoft Hypervisor (`MSHV`, `/dev/mshv`), paired with
[`benchmarks/kvm-smp-report.md`](kvm-smp-report.md),
[`benchmarks/windows-whp-smp-report.md`](windows-whp-smp-report.md),
[`benchmarks/macos-hvf-smp-report.md`](macos-hvf-smp-report.md), and
[`benchmarks/cross-platform-smp-comparison.md`](cross-platform-smp-comparison.md).

## Testbed and Dependency Tuples

- **Host OS / Kernel:** `linux (mshv)` / `x86_64` (`6.18.58.mshv2-3.azl3`, Microsoft Azure Linux 3.0)
- **Processor:** `INTEL(R) XEON(R) PLATINUM 8573C` (`Azure Standard_D8ds_v5`: `4` physical cores / `8` hardware threads)
- **Compiler:** `rustc 1.100.1` (`--release --features mshv-smp`)
- **CPython Initrd (`linux/amd64`):** `python-conformance.cpio` (`71,410,688` B / `68.1 MiB`, SHA-256 `2e399c8770cc263d2bc2f7740d70eac0938bb715dfbaab50bf5c06b5cebdfa31`)

| Component | Revision / Artifact |
|---|---|
| `devigned/hyperlight-unikraft` | `c7f08785320d9fc28dee4314df007b58009cb6b8` |
| `devigned/hyperlight` | `96eced2d47ebf8904e1bcb3121536b0b4efb8407` |
| `devigned/unikraft` | `99dd4295300daddb532731d89119027178332496` |
| `devigned/app-elfloader` | `3882accb0891d2afbe7a700eb5c12d41712f961c` |
| `elfloader_hyperlight-x86_64` | `67bb310f…` (`1,109,976` B) |
| `smp_showcase_guest-x86_64` | `c20200e9…` (`74,232` B, static-PIE `#![no_std]`) |

## Architectural Properties on Linux MSHV

1. **Lazy `68 KiB` `HostSockRing` Scratch TCP Stream Rings (`SNAPSHOT_CONTRACT = 18`):**
   Connected `SOCK_STREAM` TCP sockets bind a `68 KiB` (`17`-page) scratch ring
   and stream via `SeqCst` Dekker cursors and `0xf4` PV IRQ wakeups. On
   `net-tcp` (`256 × 1,024`-byte pipelined TCP frames/iter), `c7f08785` speeds
   up `1, 2, 4, 8` vCPUs by
   **`10.16x / 3.76x / 2.30x / 1.48x`**
   relative to `ada50833` (`2.926 / 5.501 / 5.919 / 6.978 ms`),
   cutting per-port `VirtqNotify` exits **`-85.8% / -77.9% / -64.1%`**
   on `2 / 4 / 8` vCPUs (`5,487 -> 781`, `5,224 -> 1,154`, `5,080 -> 1,824`),
   `1`-vCPU `Host Steps` `-95.9%` (`4,144 -> 169`), and host CPU `-32.1%` to
   `-90.0%`.
2. **Scoped `2 MiB` Anonymous THP & `1`-vCPU `Snapshot` Preservation:**
   On `mem` (`64 MiB` `>= 8 MiB`/worker `mmap` + touch + `munmap`), `2, 4, 8`
   vCPUs speed up **`14.51x / 15.76x / 12.82x`**
   relative to `ada50833` (`1.934 / 2.098 / 3.145 ms`,
   peaking at **`30694.22 MiB/s`** at `4` vCPUs) and cut
   host CPU `-91.7%` to `-94.7%`, while `1`-vCPU stays `4 KiB` (`31.319 ms`)
   and `snapshot-restore` captures in `0.757 ms`
   and cold-restores in `3.152 ms`.
3. **In-Hypervisor LAPIC & `CONFIG_MSHV_ROOT` Paravirtual Hypercall Policy:**
   Partitions enable `MSHV_PT_BIT_LAPIC` and expose Hyper-V hypercall MSRs for
   fast `HvCallNotifyLongSpinWait` (`0x10008`) on contended `uk_smp_lock`
   spins. On `CONFIG_MSHV_ROOT` root-scheduler kernels, `hyperlight` `96eced2d`
   intentionally sets `tb_flush_hypercalls = 0` (`CPUID.0x4000_0004:EAX` bit
   `2 == 0`) because `HvCallFlushVirtualAddress*` blocks inside `MSHV_RUN_VP`
   when peer VPs are parked in userspace (`ParkVcpu` / `ApPool`), using
   local-owner `cpumask` elision plus batched xAPIC `SYNC_VECTOR` shootdowns
   instead. On `pipeline-pipe`, `2, 4, 6, 8` vCPUs run in
   `2.822 / 2.540 / 2.515 / 2.721 ms`
   (`1.02x / 1.13x / 1.16x / 1.06x`
   vs. `1`v), while `HvCallNotifyLongSpinWait` hypercall intercepts under heavy
   `vfork` + `execve` lock contention put full `pipeline` at
   `5.550 / 19.228 / 29.902 / 28.142 ms`.
4. **Compute Scaling, `hostio`, `net`, & Dormant-AP Elision:**
   Across `4` physical Xeon cores (`8` SMT threads), `compute` scales
   `1.92x / 3.77x / 5.60x`
   (`2511.96 Mops/s` at `8`v) and `skew` scales
   `1.90x / 3.68x / 6.43x`
   (`2869.05 Mops/s` at `8`v, `50% / 26% / 13%` hottest
   share). `hostio` scales monotonically across `1, 2, 4, 8` vCPUs
   (`9.164 / 7.446 / 6.180 / 5.951 ms`,
   `1.22x / 1.45x / 1.51x`
   vs. `1`v, `10510.77 ops/s` at `8`v), `net` reaches
   `17042.29 dgrams/s` (`2.47x` at `4`v;
   `2.24x` at `8`v), and `idle-step` holds `8` VM exits
   (`0.039 ms` at `1`v; `0.043–0.045 ms` at `2, 4, 8`v).
5. **Fast Partition Creation & `SealedMshvSmpInitrd` Cold Boot:**
   Native `idle-step` VMs boot in `9.36 ms` (`1`v) and
   `11.99–15.09 ms` (`2, 4, 8`v), and the `68.1 MiB`
   CPython 3.12 initrd boots and runs its 4-thread workload in `232.68 ms`
   (`1`v) and `263.08–267.51 ms` (`2, 4, 8`v).
   Stopped-machine 2-VM `PausedMachine` live move (`--suite move`) is Linux KVM-only.

---

## Measured Suite Results (`c7f08785` + `96eced2d` + `99dd4295` + `3882accb`)

### Latency, Throughput, and Multi-vCPU Scaling

| Suite | vCPUs | Iters | min (ms) | p50 (ms) | p95 (ms) | p99 (ms) | Throughput | MiB/s | Scale vs 1v | CPUs | Digest |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---|---|
| `compute` | 1 | 8 | 96.034 | 96.133 | 96.609 | 96.609 | 448.53 Mops/s | 10.39 | 1.00x | `0x1` | `0xefde3c691f226b7d` |
| `compute` | 2 | 8 | 49.885 | 49.986 | 50.121 | 50.121 | 862.93 Mops/s | 20.00 | 1.92x | `0x3` | `0xefde3c691f226b7d` |
| `compute` | 4 | 8 | 25.438 | 25.483 | 25.603 | 25.603 | 1691.52 Mops/s | 39.20 | 3.77x | `0xf` | `0xefde3c691f226b7d` |
| `compute` | 8 | 8 | 16.778 | 16.854 | 19.078 | 19.078 | 2511.96 Mops/s | 58.21 | 5.60x | `0xff` | `0xefde3c691f226b7d` |
| `skew` | 1 | 8 | 210.271 | 210.639 | 211.096 | 211.096 | 446.42 Mops/s | 11.27 | 1.00x | `0x1` | `0x6af822981da6d9f6` |
| `skew` | 2 | 8 | 110.788 | 110.946 | 111.383 | 111.383 | 847.25 Mops/s | 21.39 | 1.90x | `0x3` | `0x6af822981da6d9f6` |
| `skew` | 4 | 8 | 56.849 | 56.983 | 58.415 | 58.415 | 1642.86 Mops/s | 41.48 | 3.68x | `0xf` | `0x6af822981da6d9f6` |
| `skew` | 8 | 8 | 32.636 | 32.770 | 32.872 | 32.872 | 2869.05 Mops/s | 72.44 | 6.43x | `0xff` | `0x6af822981da6d9f6` |
| `pipeline` | 1 | 8 | 5.512 | 5.550 | 5.637 | 5.637 | 2870.37 pipelines/s | 89.70 | 1.00x | `0x1` | `0x80805fbe82324911` |
| `pipeline` | 2 | 8 | 17.689 | 19.228 | 22.709 | 22.709 | 805.31 pipelines/s | 25.17 | 0.28x | `0x3` | `0x80805fbe82324911` |
| `pipeline` | 4 | 8 | 28.574 | 29.902 | 31.926 | 31.926 | 531.30 pipelines/s | 16.60 | 0.19x | `0xf` | `0x80805fbe82324911` |
| `pipeline` | 8 | 8 | 26.022 | 28.142 | 31.355 | 31.355 | 562.61 pipelines/s | 17.58 | 0.20x | `0xff` | `0x80805fbe82324911` |
| `hostio` | 1 | 8 | 9.106 | 9.164 | 9.284 | 9.284 | 6974.51 ops/s | 108.98 | 1.00x | `0x1` | `0x53e7bd1dbb0a6f49` |
| `hostio` | 2 | 8 | 7.358 | 7.446 | 7.759 | 7.759 | 8534.91 ops/s | 133.36 | 1.22x | `0x3` | `0x53e7bd1dbb0a6f49` |
| `hostio` | 4 | 8 | 5.756 | 6.180 | 6.912 | 6.912 | 10145.63 ops/s | 158.53 | 1.45x | `0xf` | `0x53e7bd1dbb0a6f49` |
| `hostio` | 8 | 8 | 5.529 | 5.951 | 6.917 | 6.917 | 10510.77 ops/s | 164.23 | 1.51x | `0xff` | `0x53e7bd1dbb0a6f49` |
| `net` | 1 | 8 | 8.297 | 9.315 | 9.585 | 9.585 | 6890.28 dgrams/s | 13.46 | 1.00x | `0x1` | `0x6d323ed640f25384` |
| `net` | 2 | 8 | 3.706 | 4.049 | 6.829 | 6.829 | 14196.28 dgrams/s | 27.73 | 2.06x | `0x3` | `0x6d323ed640f25384` |
| `net` | 4 | 8 | 2.679 | 2.979 | 8.590 | 8.590 | 17042.29 dgrams/s | 33.29 | 2.47x | `0xf` | `0x6d323ed640f25384` |
| `net` | 8 | 8 | 3.082 | 4.047 | 4.933 | 4.933 | 15404.95 dgrams/s | 30.09 | 2.24x | `0xff` | `0x6d323ed640f25384` |
| `idle-step` | 1 | 8 | 0.039 | 0.039 | 0.043 | 0.043 | 24341.93 steps/s | 0.00 | 1.00x | `0x1` | `0x600d5afecafe0001` |
| `idle-step` | 2 | 8 | 0.043 | 0.043 | 0.048 | 0.048 | 22190.48 steps/s | 0.00 | 0.91x | `0x1` | `0x600d5afecafe0001` |
| `idle-step` | 4 | 8 | 0.044 | 0.044 | 0.049 | 0.049 | 21861.39 steps/s | 0.00 | 0.90x | `0x1` | `0x600d5afecafe0001` |
| `idle-step` | 8 | 8 | 0.038 | 0.045 | 0.051 | 0.051 | 21436.46 steps/s | 0.00 | 0.88x | `0x1` | `0x600d5afecafe0001` |
| `python-boot` | 1 | 5 | 232.170 | 232.679 | 242.680 | 242.680 | 4.21 boots/s | 0.00 | 1.00x | `0x1` | `0x000000000000006e` |
| `python-boot` | 2 | 5 | 262.818 | 263.083 | 263.993 | 263.993 | 3.76 boots/s | 0.00 | 0.89x | `0x3` | `0x000000000000006e` |
| `python-boot` | 4 | 5 | 264.105 | 265.413 | 266.038 | 266.038 | 3.73 boots/s | 0.00 | 0.89x | `0xf` | `0x000000000000006e` |
| `python-boot` | 8 | 5 | 267.296 | 267.512 | 268.121 | 268.121 | 3.68 boots/s | 0.00 | 0.87x | `0xff` | `0x000000000000006e` |

### Host Process CPU & Host Driving Steps

| Suite | vCPUs | User+Sys CPU (ms) | CPU % Wall | Host Steps | Host CBs | Max RSS (KiB) |
|---|---:|---:|---:|---:|---:|---:|
| `compute` | 1 | 769.88 | 100.0% | 8 | 0 | 33016 |
| `compute` | 2 | 778.59 | 194.6% | 8 | 0 | 37808 |
| `compute` | 4 | 782.35 | 383.3% | 8 | 0 | 39016 |
| `compute` | 8 | 895.01 | 651.2% | 8 | 0 | 41092 |
| `skew` | 1 | 1685.85 | 100.0% | 8 | 0 | 41092 |
| `skew` | 2 | 1700.81 | 191.5% | 8 | 0 | 41092 |
| `skew` | 4 | 1721.74 | 375.9% | 8 | 0 | 41092 |
| `skew` | 8 | 1974.92 | 752.9% | 8 | 0 | 45880 |
| `pipeline` | 1 | 44.74 | 100.3% | 8 | 0 | 45880 |
| `pipeline` | 2 | 308.75 | 194.3% | 8 | 0 | 45880 |
| `pipeline` | 4 | 886.20 | 367.8% | 8 | 0 | 45880 |
| `pipeline` | 8 | 1169.33 | 514.0% | 8 | 0 | 45880 |
| `hostio` | 1 | 73.54 | 100.2% | 16 | 16 | 45880 |
| `hostio` | 2 | 104.47 | 174.2% | 8 | 16 | 45880 |
| `hostio` | 4 | 131.56 | 260.7% | 8 | 16 | 45880 |
| `hostio` | 8 | 195.72 | 401.8% | 8 | 16 | 45880 |
| `net` | 1 | 86.84 | 116.9% | 1056 | 0 | 45880 |
| `net` | 2 | 66.08 | 183.2% | 8 | 0 | 45880 |
| `net` | 4 | 79.58 | 264.9% | 8 | 0 | 45880 |
| `net` | 8 | 116.22 | 349.7% | 8 | 0 | 45880 |
| `idle-step` | 1 | 0.41 | 124.1% | 8 | 0 | 45880 |
| `idle-step` | 2 | 0.45 | 125.9% | 8 | 0 | 45880 |
| `idle-step` | 4 | 0.47 | 128.2% | 8 | 0 | 45880 |
| `idle-step` | 8 | 0.49 | 132.1% | 8 | 0 | 45880 |
| `python-boot` | 1 | 1187.50 | 100.0% | 5 | 0 | 470688 |
| `python-boot` | 2 | 1335.74 | 100.5% | 5 | 0 | 483100 |
| `python-boot` | 4 | 1350.23 | 100.7% | 5 | 0 | 483124 |
| `python-boot` | 8 | 1373.00 | 101.0% | 5 | 0 | 485172 |

### Work-Stealing Balance (`skew`)

| vCPUs | Hottest vCPU Work Share | Ideal Balanced Share | Speedup vs 1v | Ideal Work-Stealing Ceiling |
|---:|---:|---:|---:|---:|
| 1 | 100% | 100.0% | 1.00x | 1.00x |
| 2 | 50% | 50.0% | 1.90x | 2.00x |
| 4 | 26% | 25.0% | 3.68x | 4.00x |
| 8 | 13% | 12.5% | 6.43x | 8.00x |

### Cold-Boot Startup Latency

| Suite | vCPUs | Startup (ms) |
|---|---:|---:|
| `idle-step` | 1 | 9.36 |
| `idle-step` | 2 | 11.99 |
| `idle-step` | 4 | 13.26 |
| `idle-step` | 8 | 15.09 |
| `python-boot` | 1 | 232.68 |
| `python-boot` | 2 | 263.08 |
| `python-boot` | 4 | 265.41 |
| `python-boot` | 8 | 267.51 |

### Hyperlight MSHV SMP Per-Port Exit, Interrupt, & Dormant-AP Telemetry

| Suite | vCPUs | VM Exits | VirtqNotify | Halt | SendIpi | ParkVcpu | Kick EINTR | Scalar OUT | Signal MSIs | Coalesced IPIs | Dormant AP Epochs |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `compute` | 2 | 68 | 0 | 8 | 38 | 22 | 0 | 0 | 37 | 1 | 0 |
| `compute` | 4 | 136 | 0 | 8 | 72 | 56 | 0 | 0 | 96 | 0 | 0 |
| `compute` | 8 | 278 | 0 | 8 | 143 | 127 | 0 | 0 | 312 | 1 | 0 |
| `skew` | 2 | 118 | 0 | 8 | 83 | 27 | 5 | 0 | 83 | 0 | 0 |
| `skew` | 4 | 283 | 0 | 8 | 193 | 82 | 0 | 0 | 425 | 0 | 0 |
| `skew` | 8 | 521 | 0 | 8 | 362 | 151 | 0 | 0 | 1724 | 0 | 0 |
| `pipeline` | 2 | 1454 | 0 | 8 | 1236 | 210 | 1 | 0 | 1236 | 0 | 0 |
| `pipeline` | 4 | 2470 | 0 | 8 | 1842 | 620 | 0 | 0 | 2729 | 34 | 0 |
| `pipeline` | 8 | 5866 | 0 | 8 | 3387 | 2471 | 0 | 0 | 4942 | 100 | 0 |
| `hostio` | 2 | 1893 | 1307 | 16 | 285 | 285 | 0 | 0 | 285 | 0 | 8 |
| `hostio` | 4 | 2359 | 1462 | 16 | 443 | 438 | 0 | 0 | 443 | 1 | 23 |
| `hostio` | 8 | 2693 | 1331 | 16 | 676 | 670 | 0 | 0 | 692 | 2 | 54 |
| `net` | 2 | 1263 | 1224 | 8 | 16 | 15 | 0 | 0 | 16 | 0 | 0 |
| `net` | 4 | 1405 | 1315 | 9 | 42 | 39 | 0 | 0 | 47 | 0 | 0 |
| `net` | 8 | 1791 | 1453 | 8 | 171 | 159 | 0 | 0 | 178 | 0 | 0 |
| `idle-step` | 2 | 8 | 0 | 8 | 0 | 0 | 0 | 0 | 0 | 0 | 8 |
| `idle-step` | 4 | 8 | 0 | 8 | 0 | 0 | 0 | 0 | 0 | 0 | 24 |
| `idle-step` | 8 | 8 | 0 | 8 | 0 | 0 | 0 | 0 | 0 | 0 | 56 |
| `python-boot` | 2 | 279 | 105 | 10 | 95 | 64 | 0 | 0 | 95 | 0 | 0 |
| `python-boot` | 4 | 325 | 105 | 10 | 105 | 90 | 0 | 0 | 105 | 0 | 0 |
| `python-boot` | 8 | 354 | 105 | 10 | 99 | 105 | 0 | 0 | 99 | 0 | 20 |

### Split-`pipeline` Attribution (`pipeline-exec` vs. `pipeline-pipe` vs. `pipeline`)

| Suite | vCPUs | p50 (ms) | Throughput | Scale vs 1v | User+Sys CPU (ms) | Port VM Exits | SendIpi | ParkVcpu | Signal MSIs | Digest |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---|
| `pipeline-exec` | 1 | 2.008 | 23538.69 execs/s | 1.00x | 16.43 | - | - | - | - | `0xbf7379622a8ac5ed` |
| `pipeline-exec` | 2 | 11.960 | 3967.87 execs/s | 0.17x | 190.89 | 866 | 665 | 193 | 665 | `0xbf7379622a8ac5ed` |
| `pipeline-exec` | 4 | 23.671 | 2008.35 execs/s | 0.09x | 713.27 | 1842 | 1306 | 528 | 1810 | `0xbf7379622a8ac5ed` |
| `pipeline-exec` | 6 | 19.885 | 2375.38 execs/s | 0.10x | 810.32 | 3230 | 1970 | 1252 | 2726 | `0xbf7379622a8ac5ed` |
| `pipeline-exec` | 8 | 18.575 | 2537.77 execs/s | 0.11x | 831.12 | 3985 | 2165 | 1812 | 2886 | `0xbf7379622a8ac5ed` |
| `pipeline-pipe` | 1 | 2.913 | 5490.48 pipelines/s | 1.00x | 23.45 | - | - | - | - | `0x80805fbe82324911` |
| `pipeline-pipe` | 2 | 2.822 | 5616.30 pipelines/s | 1.02x | 39.45 | 268 | 131 | 129 | 131 | `0x80805fbe82324911` |
| `pipeline-pipe` | 4 | 2.540 | 6218.31 pipelines/s | 1.13x | 54.65 | 363 | 225 | 130 | 183 | `0x80805fbe82324911` |
| `pipeline-pipe` | 6 | 2.515 | 6376.24 pipelines/s | 1.16x | 68.25 | 589 | 337 | 244 | 299 | `0x80805fbe82324911` |
| `pipeline-pipe` | 8 | 2.721 | 5802.61 pipelines/s | 1.06x | 87.45 | 764 | 412 | 344 | 378 | `0x80805fbe82324911` |
| `pipeline` | 1 | 5.581 | 2862.09 pipelines/s | 1.00x | 44.85 | - | - | - | - | `0x80805fbe82324911` |
| `pipeline` | 2 | 19.981 | 775.00 pipelines/s | 0.27x | 321.30 | 1429 | 1209 | 212 | 1209 | `0x80805fbe82324911` |
| `pipeline` | 4 | 29.918 | 536.57 pipelines/s | 0.19x | 868.59 | 2515 | 1900 | 607 | 2766 | `0x80805fbe82324911` |
| `pipeline` | 6 | 29.656 | 532.57 pipelines/s | 0.19x | 1130.00 | 4760 | 3036 | 1716 | 4457 | `0x80805fbe82324911` |
| `pipeline` | 8 | 28.423 | 539.68 pipelines/s | 0.19x | 1204.13 | 5792 | 3286 | 2498 | 4795 | `0x80805fbe82324911` |

### Opt-In Diagnostic Suites (`mem`, `futex`, `net-tcp`, `snapshot-restore`: `ada50833` vs. `c7f08785`)

| Suite | vCPUs | Before p50 (ms) | After p50 (ms) | Speedup | After Throughput | After MiB/s | Host Steps (`Before -> After`) | VirtqNotify (`Before -> After`) | Port VM Exits (`ada50833 -> c7f08785`) | Digest |
|---|---:|---:|---:|---:|---:|---:|---|---|---|---|
| `mem` | 1 | 31.574 | 31.319 | **1.01x** | 522986.65 pages/s | 2042.92 | 8 -> 8 | - | - | `0xb63c5240547d06cc` |
| `mem` | 2 | 28.059 | 1.934 | **14.51x** | 6801801.12 pages/s | 26569.54 | 8 -> 8 | - | 57 -> 54 (-5.3%) | `0xb63c5240547d06cc` |
| `mem` | 4 | 33.057 | 2.098 | **15.76x** | 7857720.30 pages/s | 30694.22 | 8 -> 8 | - | 185 -> 166 (-10.3%) | `0xb63c5240547d06cc` |
| `mem` | 8 | 40.311 | 3.145 | **12.82x** | 4769839.04 pages/s | 18632.18 | 8 -> 8 | - | 357 -> 345 (-3.4%) | `0xb63c5240547d06cc` |
| `futex` | 1 | 0.126 | 0.127 | **0.99x** | 3981979.99 ops/s | 0.00 | 8 -> 8 | - | - | `0x15cae58d05e95fde` |
| `futex` | 2 | 2.369 | 3.004 | **0.79x** | 142847.11 ops/s | 0.00 | 8 -> 8 | - | 552 -> 671 (+21.6%) | `0x15cae58d05e95fde` |
| `futex` | 4 | 48.220 | 46.705 | **1.03x** | 11059.06 ops/s | 0.00 | 8 -> 8 | - | 13420 -> 13601 (+1.3%) | `0x15cae58d05e95fde` |
| `futex` | 8 | 50.989 | 51.494 | **0.99x** | 10028.03 ops/s | 0.00 | 8 -> 8 | - | 14884 -> 14852 (-0.2%) | `0x15cae58d05e95fde` |
| `net-tcp` | 1 | 29.717 | 2.926 | **10.16x** | 86937.28 frames/s | 169.80 | 4144 -> 169 | - | - | `0x5c7811fa3f1f9a43` |
| `net-tcp` | 2 | 20.660 | 5.501 | **3.76x** | 42233.00 frames/s | 82.49 | 8 -> 34 | 5487 -> 781 (-85.8%) | 5543 -> 1085 (-80.4%) | `0x5c7811fa3f1f9a43` |
| `net-tcp` | 4 | 13.592 | 5.919 | **2.30x** | 41995.90 frames/s | 82.02 | 8 -> 30 | 5224 -> 1154 (-77.9%) | 5372 -> 1523 (-71.6%) | `0x5c7811fa3f1f9a43` |
| `net-tcp` | 8 | 10.359 | 6.978 | **1.48x** | 34971.18 frames/s | 68.30 | 8 -> 15 | 5080 -> 1824 (-64.1%) | 5461 -> 2361 (-56.8%) | `0x5c7811fa3f1f9a43` |
| `snapshot-restore` | 1 | 3.173 | 3.181 | **1.00x** | 242.29 restores/s | 0.00 | 8 -> 8 | - | - | `0x600d5afecafe0001` |
