# hyperlight-smp-demo

`hyperlight-smp-demo` measures multi-vCPU scaling, concurrent host I/O, and
(on Linux KVM, Linux MSHV, and macOS Apple Silicon HVF) 1-to-1 `PausedMachine`
v3 live moves for Unikraft unikernels running on Linux `x86-64` KVM, Linux
`x86-64` MSHV (`/dev/mshv`), macOS Apple Silicon `Hypervisor.framework` (`HVF`),
and Windows `x86-64` WHP under Hyperlight.

## Synopsis

```sh
hyperlight-smp-demo [OPTIONS]

  --suite <NAME>            all|compute|skew|mem|futex|pipeline|pipeline-exec|pipeline-pipe|hostio|net|net-tcp|net-tcp-pingpong|move|snapshot-restore|idle-step|python-boot
  --cpus <LIST>             Comma-separated vCPU counts [default: 1,2,4,8]
  --iterations <N>          Timed iterations per (suite, vcpus) cell [default: 8]
  --move-iterations <N>     Live moves per vCPU count in the move suite [default: 24]
  --scratch-mb <MB>         Guest scratch memory in MiB [default: 256]
  --move-scratch-mb <MB>    Guest scratch memory in MiB for compact move suite [default: 32]
  --cpl0-kernel <PATH>      Explicit SMP elfloader ELF (overrides embedded guest)
  --up-kernel <PATH>        Explicit 1-vCPU elfloader ELF
  --python-cpio <PATH>      CPython rootfs CPIO for the python-boot suite
  --json <FILE>             Write structured SuiteReport JSON
  --markdown <FILE>         Write formatted Markdown report
  --compare <BASELINE.json> Append Before-vs-After speedup, exit, and CPU delta tables
  --candidate <AFTER.json>  Compare two saved JSON reports offline without a hypervisor
```

## Architecture

One `#![no_std]`, `#![no_main]` static-PIE Linux ELF source
(`guest/smp_showcase_guest.rs`, zero external crates) compiles to both
`x86_64-unknown-linux-musl` and `aarch64-unknown-linux-musl` and serves every
native benchmark over `/dev/hlcall`. At startup `src/cpio.rs` packs the target
architecture's binary into a deterministic `newc` (`070701`) CPIO initrd in
memory at `/usr/local/bin/smp_showcase_guest`.

- **1 vCPU:** `SandboxBuilder::from_initrd` boots the standard 1-vCPU Unikraft
  `elfloader` (`x86_64` or `arm64`) against the showcase CPIO.
- **2, 4, 8 vCPUs:** `SandboxBuilder::from_embedded_smp_elf` (or
  `SandboxBuilder::from_kernel(elf).smp_cpl0_syscalls(true)`) boots the SMP
  `elfloader` against a pre-sealed `SealedSmpInitrd` (`SealedKvmSmpInitrd` on
  Linux `x86_64` KVM, `SealedMshvSmpInitrd` on Linux `x86_64` MSHV,
  `SealedHvfSmpInitrd` on macOS Apple Silicon HVF, and `SealedWhpSmpInitrd` on
  Windows `x86_64` WHP) using the identical CPIO and guest binary, so scaling
  ratios compare identical guest instructions and problem sizes.

Every multi-vCPU cell verifies:
1. Order-independent 64-bit output digest equality across `1, 2, 4, 8` vCPUs
   (and across `x86_64` and `aarch64`).
2. Hardware CPU bitmask residency within `0..vcpus-1` (`RDTSCP` `IA32_TSC_AUX`
   on `x86_64`; `TPIDRRO_EL0` on `aarch64`).
3. Zero `-EIO` transport or filesystem errors.

## Benchmark Suites

| Suite | Guest Command | What It Measures |
|---|---|---|
| `compute` | `compute_balanced` | Strong-scaled fixed-point Q4.28 Mandelbrot tile rendering (`64` tiles, `1 MiB` shared `mmap`) across `vcpus` `CLONE_THREAD` workers. |
| `skew` | `compute_skewed` | `4 * vcpus` tasks where every 4th task is `16x` heavier. Quantifies cooperative idle-AP work stealing against static round-robin placement. |
| `mem` | `mem_thp` | Opt-in diagnostic control (excluded from `--suite all`): concurrent `64 MiB` (`>= 8 MiB`/worker) anonymous `mmap` + per-page stamp/verify + `munmap` across `vcpus` (`2 MiB` SMP THP vs. `4 KiB`). |
| `futex` | `futex_synch` | Opt-in diagnostic control (excluded from `--suite all`): `512` `64`-byte cacheline-aligned `FUTEX_WAIT`/`FUTEX_WAKE` baton handoffs across `vcpus`. |
| `pipeline` | `proc_pipeline` | Concurrent 3-stage `emit \| transform \| verify` Unix pipelines (`vfork` + `execve` + `pipe2`) streaming `32 KiB` per pipeline across `vcpus`. |
| `pipeline-exec` | `proc_pipeline_exec` | Opt-in diagnostic control (excluded from `--suite all`): `48` `vfork` + `execve` + `exit` cycles with the same wave width as `pipeline` and zero pipe data transfer. |
| `pipeline-pipe` | `proc_pipeline_pipe` | Opt-in diagnostic control (excluded from `--suite all`): `16` persistent 3-stage pipelines streaming `32 KiB` per pipeline with zero `vfork`/`execve` inside the timed window. |
| `hostio` | `host_io` | Concurrent per-vCPU `hostfs` `openat`/`fstat`/`pread64` (`16 KiB` chunks) across all APs paired with concurrent BSP `HLCALL_IOC_HOSTCALL` (`kv.hash`) host callbacks. |
| `net` | `host_net` | Concurrent AP `1,024`-byte UDP loopback datagram echo round-trips through `hostnet` (`NetworkPolicy::AllowAll`). |
| `net-tcp` | `host_net_tcp` | Opt-in diagnostic control (excluded from `--suite all`): concurrent `SOCK_STREAM` TCP loopback stream echo (`256 × 1,024`-byte pipelined frames in `16`-frame bursts) exercising `68 KiB` `HostSockRing` scratch stream rings. |
| `net-tcp-pingpong` | `host_net_tcp_pingpong` | Opt-in diagnostic control (excluded from `--suite all`): `256` sequential `1,024`-byte request-response `SOCK_STREAM` TCP loopback turns across `vcpus` exercising `100 µs` hot-poll `HostSockRing` + `15 µs` `epoll_wait` spin. |
| `move` | `move_init` + `move_epochs` | Linux `x86-64` KVM/MSHV and macOS Apple Silicon HVF: 1-to-1 `PausedMachine` v3 live moves (`move_smp`, `pause_smp` + `resume_paused_smp`, `pause_smp` + `restore_paused_smp`) over a live `2 MiB` multi-thread `mmap` + `MADV_DONTNEED` working set. Skipped by `--suite all` on Windows WHP (`NotSupported`). |
| `snapshot-restore` | `idle_noop` | Opt-in diagnostic control (excluded from `--suite all`): `1`-vCPU `AppSandbox::snapshot` capture, in-place `restore`, and cold `SandboxBuilder::from_snapshot` boot (plus SMP `snapshot` refusal verification). |
| `idle-step` | `idle_noop` | Minimal `/dev/hlcall` round-trip latency and baseline VM exits per quiescent boundary step. |
| `python-boot` | CPython 3.12 initrd | Cold CPIO boot and 4-thread Python execution across `1, 2, 4, 8` vCPUs (plus live `PausedMachine` v3 move and sparse payload ratio on Linux `x86-64` KVM/MSHV and macOS Apple Silicon HVF). |

## Telemetry Methodology

Each cell records orthogonal host and hypervisor counters without `LD_PRELOAD`
or guest instrumentation overhead:

1. **Wall-clock latency & throughput:** `min`, `p50`, `p95`, `p99`, `max`, and
   `mean` milliseconds across timed iterations (`Instant`), alongside guest
   monotonic nanoseconds (`clock_gettime(CLOCK_MONOTONIC)`).
2. **Host process CPU time & RSS:** `getrusage(RUSAGE_SELF)` (`ru_utime +
   ru_stime`, `ru_maxrss`) on Unix and `GetProcessTimes` +
   `K32GetProcessMemoryInfo` (`PeakWorkingSetSize`) on Windows, reported
   separately from wall time (`total_cpu_ms`, `% of wall`, and RSS).
3. **Host driving steps:** `AppSandbox::submit` dispatches, `AppSandbox::step`
   turns, and registered host-function invocations.
4. **Per-port SMP exit telemetry (`AppSandbox::smp_exit_stats`):** `VM Exits`,
   `VirtqNotify`, `Halt`, `SendIpi`, `ParkVcpu`, `Kick EINTR`, `Scalar OUT`,
   `Signal MSIs` / `Signal SGIs`, `Coalesced IPIs`, and `Dormant AP Epochs`
   across Linux KVM, Linux MSHV, macOS HVF, and Windows WHP.
5. **Linux KVM kernel binary stats (`src/telemetry.rs`):** on Linux, scans
   `/proc/self/fd` while a VM is live, locates `anon_inode:kvm-vm` and
   `anon_inode:kvm-vcpu:*` descriptors, invokes `ioctl(fd, KVM_GET_STATS_FD, 0)`
   (`0xaece`), and decodes `kvm_stats_header` + `kvm_stats_desc` (`exits`,
   `io_exits`, `mmio_exits`, `irq_exits`, `signal_exits`, `tlb_flush`,
   `halt_exits`, `irq_injections`, `pf_fixed`, `remote_tlb_flush`).

For `move` and multi-vCPU `python-boot` (on Linux KVM, Linux MSHV, and macOS
HVF), `LifecycleTelemetry` records `startup_ms`, `capture_ms`,
`resume_inplace_ms`, `restore_cold_ms`, `move_inplace_ms`, and
`PausedMachine::serialized_byte_sizes()`.

## Building and Running

Rebuild both static-PIE guest ELFs (`guest/bin/smp_showcase_guest-x86_64` and
`guest/bin/smp_showcase_guest-aarch64`):

```sh
./scripts/build-guest.sh
```

Run offline unit and CLI tests (Linux, macOS, or Windows, no hypervisor required):

```sh
cargo test
```

Build and run the macOS Apple Silicon `Hypervisor.framework` suite (`cargo test`
and `cargo run` sign binaries automatically via `.cargo/config.toml`; sign a
standalone release binary once with `codesign`):

```sh
HLUK_SMP_ARM64_ELF=/path/to/elfloader_hyperlight-arm64 \
  cargo build --release --features hvf-smp
codesign -f -s - --entitlements scripts/macos-entitlements.plist \
  target/release/hyperlight-smp-demo

./target/release/hyperlight-smp-demo \
  --suite all \
  --cpus 1,2,4,8 \
  --json artifacts/hvf-arm64.json \
  --markdown artifacts/hvf-arm64.md
```

Build and run the full Linux `x86-64` KVM SMP suite (`enable_apicv=N`):

```sh
HLUK_SMP_CPL0_ELF=/path/to/elfloader_hyperlight-x86_64 \
  cargo build --release --features kvm-smp

./target/release/hyperlight-smp-demo \
  --suite all \
  --cpus 1,2,4,8 \
  --json artifacts/baseline.json \
  --markdown artifacts/baseline.md
```

Build and run on Linux `x86-64` MSHV (`/dev/mshv`):

```sh
HLUK_SMP_CPL0_ELF=/path/to/elfloader_hyperlight-x86_64 \
  cargo build --release --features mshv-smp

./target/release/hyperlight-smp-demo \
  --suite all \
  --cpus 1,2,4,8 \
  --json artifacts/mshv-x86_64.json \
  --markdown artifacts/mshv-x86_64.md
```

Build and run on Windows `x86-64` WHP:

```powershell
$env:HLUK_SMP_CPL0_ELF = "C:\path\to\elfloader_hyperlight-x86_64"
cargo build --release --features whp-smp

.\target\release\hyperlight-smp-demo.exe `
  --suite all `
  --cpus 1,2,4,8 `
  --json artifacts\whp-x86_64.json `
  --markdown artifacts\whp-x86_64.md
```

Compare a candidate run against a saved baseline:

```sh
./target/release/hyperlight-smp-demo \
  --suite all \
  --cpus 1,2,4,8 \
  --compare artifacts/baseline.json \
  --json artifacts/after.json \
  --markdown artifacts/comparison.md
```

## Measured Results

- **Cross-Platform Hypervisor Comparison (`KVM`, `MSHV`, `WHP`, `HVF`):**
  [`benchmarks/cross-platform-smp-comparison.md`](benchmarks/cross-platform-smp-comparison.md)
- **Linux `x86-64` KVM (`1, 2, 4, 8` vCPUs, 31 cells):**
  [`benchmarks/kvm-smp-report.md`](benchmarks/kvm-smp-report.md)
- **Linux `x86-64` MSHV (`1, 2, 4, 8` vCPUs, 31 cells):**
  [`benchmarks/mshv-smp-report.md`](benchmarks/mshv-smp-report.md)
- **Windows `x86-64` WHP (`1, 2, 4, 8` vCPUs, 28 cells):**
  [`benchmarks/windows-whp-smp-report.md`](benchmarks/windows-whp-smp-report.md)
- **macOS Apple Silicon `Hypervisor.framework` (`1, 2, 4, 8` vCPUs, 31 cells):**
  [`benchmarks/macos-hvf-smp-report.md`](benchmarks/macos-hvf-smp-report.md)

## Dependencies

Pinned upstream revisions:
- `devigned/hyperlight-unikraft` (`df4029f7fc1a5b82e71cc50170c0f9ab00b51e48`, `v0.22.1`)
- `devigned/hyperlight` (`b278174ddeb97ea83becc3b7becf66a56c80e153`)
- `devigned/unikraft` (`7037d6200ce44635edc9ff0ecd72dde2c418881b`; `0`-byte source diff vs. `eafcc05e231ed816bf3d6ba9ee529d294e5714d7`)
- `devigned/app-elfloader` (`9aa48144ef31366d1b87a0b5c29acc6404466dc0`; `0`-byte source diff vs. `3882accb0891d2afbe7a700eb5c12d41712f961c`)
- Deterministic `v0.22.1` SMP `elfloader` kernels: `x86_64` `76e041cb…` (`1,126,360` B), `arm64` `093302d5…` (`1,286,368` B)
