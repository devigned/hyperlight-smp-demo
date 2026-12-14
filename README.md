# hyperlight-smp-demo

`hyperlight-smp-demo` measures multi-vCPU scaling, concurrent host I/O, and
1-to-1 `PausedMachine` live moves for Unikraft unikernels running on Linux
x86-64 KVM under Hyperlight.

## Synopsis

```sh
hyperlight-smp-demo [OPTIONS]

  --suite <NAME>            all|compute|skew|pipeline|hostio|net|move|idle-step|python-boot
  --cpus <LIST>             Comma-separated vCPU counts [default: 1,2,4,8]
  --iterations <N>          Timed iterations per (suite, vcpus) cell [default: 8]
  --move-iterations <N>     Live moves per vCPU count in the move suite [default: 24]
  --scratch-mb <MB>         Guest scratch memory in MiB [default: 256]
  --move-scratch-mb <MB>    Guest scratch memory in MiB for compact move suite [default: 32]
  --cpl0-kernel <PATH>      Explicit CPL0 SMP elfloader ELF (overrides embedded guest)
  --up-kernel <PATH>        Explicit 1-vCPU elfloader ELF
  --python-cpio <PATH>      CPython rootfs CPIO for the python-boot suite
  --json <FILE>             Write structured SuiteReport JSON
  --markdown <FILE>         Write formatted Markdown report
  --compare <BASELINE.json> Append Before-vs-After speedup, exit, and CPU delta tables
  --candidate <AFTER.json>  Compare two saved JSON reports offline without /dev/kvm
```

## Architecture

One static-PIE x86-64 Linux ELF (`guest/smp_showcase_guest.rs`, `#![no_std]`,
`#![no_main]`, zero external crates) serves every native benchmark over
`/dev/hlcall`. At startup `src/cpio.rs` packs that binary into a deterministic
`newc` (`070701`) CPIO initrd in memory at `/usr/local/bin/smp_showcase_guest`.

- **1 vCPU:** `SandboxBuilder::from_initrd` boots the standard 1-vCPU Unikraft
  `elfloader` against the showcase CPIO.
- **2, 4, 8 vCPUs:** `SandboxBuilder::from_embedded_smp_cpl0` (or
  `SandboxBuilder::from_kernel(elf).smp_cpl0_syscalls(true)`) boots the unified
  CPL0 SMP `elfloader` against the identical CPIO and guest binary, so scaling
  ratios compare identical guest instructions and problem sizes.

Every multi-vCPU cell verifies:
1. Order-independent 64-bit output digest equality across `1, 2, 4, 8` vCPUs.
2. Hardware `RDTSCP` (`IA32_TSC_AUX`) CPU bitmask residency within `0..vcpus-1`.
3. Zero `-EIO` transport or filesystem errors.

## Benchmark Suites

| Suite | Guest Command | What It Measures |
|---|---|---|
| `compute` | `compute_balanced` | Strong-scaled fixed-point Q4.28 Mandelbrot tile rendering (`64` tiles, `1 MiB` shared `mmap`) across `vcpus` `CLONE_THREAD` workers. |
| `skew` | `compute_skewed` | `4 * vcpus` tasks where every 4th task is `16x` heavier. Quantifies static `uk_sched_cpu_next()` round-robin clustering against the idle-AP work-stealing ceiling. |
| `pipeline` | `proc_pipeline` | Concurrent 3-stage `emit \| transform \| verify` Unix pipelines (`vfork` + `execve` + `pipe2`) streaming `32 KiB` per pipeline across `vcpus`. |
| `hostio` | `host_io` | Concurrent per-vCPU `hostfs` `openat`/`fstat`/`pread64` (`16 KiB` chunks) across all APs paired with concurrent BSP `HLCALL_IOC_HOSTCALL` (`kv.hash`) host callbacks. |
| `net` | `host_net` | Concurrent AP `1,024`-byte UDP loopback datagram echo round-trips through `hostnet` (`NetworkPolicy::AllowAll`). |
| `move` | `move_init` + `move_epochs` | Low-latency (`~25 ms`) 1-to-1 `PausedMachine` live moves (`move_kvm_smp`, `pause_kvm_smp` + `resume_paused_kvm_smp`, `pause_kvm_smp` + `restore_paused_kvm_smp`) while mutating and verifying a live `2 MiB` multi-thread `mmap` + `MADV_DONTNEED` working set. |
| `idle-step` | `idle_noop` | Minimal `/dev/hlcall` round-trip latency and baseline VM exits per quiescent boundary step. |
| `python-boot` | CPython 3.12 initrd | Cold CPIO boot, 4-thread Python execution, live `PausedMachine` move preserving interpreter heap state, and sparse payload ratio vs `256 MiB` scratch RAM. |

## Telemetry Methodology

Each cell records four orthogonal classes of counters without `LD_PRELOAD` or
guest instrumentation overhead:

1. **Wall-clock latency & throughput:** `min`, `p50`, `p95`, `p99`, `max`, and
   `mean` milliseconds across timed iterations (`Instant`), alongside guest
   monotonic nanoseconds (`clock_gettime(CLOCK_MONOTONIC)`).
2. **Host process CPU time:** `getrusage(RUSAGE_SELF)` `ru_utime + ru_stime`
   reported separately from wall time (`total_cpu_ms` and `% of wall`).
3. **Host driving steps:** `AppSandbox::submit` dispatches, `AppSandbox::step`
   turns, and registered host-function invocations.
4. **KVM hardware exits:** `src/telemetry.rs` scans `/proc/self/fd` while a VM
   is live, locates `anon_inode:kvm-vm` and `anon_inode:kvm-vcpu:*` descriptors,
   invokes `ioctl(fd, KVM_GET_STATS_FD, 0)` (`0xaece`), and decodes the kernel's
   `kvm_stats_header` + `kvm_stats_desc` binary tables directly (`exits`,
   `io_exits`, `mmio_exits`, `irq_exits`, `signal_exits`, `tlb_flush`,
   `halt_exits`, `irq_injections`, `pf_fixed`, `remote_tlb_flush`).

For `move` and `python-boot`, `LifecycleTelemetry` records `startup_ms`,
`capture_ms`, `resume_inplace_ms`, `restore_cold_ms`, `move_inplace_ms`, and
`PausedMachine::serialized_byte_sizes()` (`meta_bytes`, `sparse_image_bytes`,
`sparse_scratch_bytes`, `total_bytes`, and compression ratio vs dense RAM).

## Building and Running

Rebuild the static-PIE guest ELF (`guest/bin/smp_showcase_guest`):

```sh
./scripts/build-guest.sh
```

Run offline unit and CLI tests (macOS or Linux, no `/dev/kvm` required):

```sh
cargo test
```

Build and run the full KVM SMP suite on Linux x86-64 (`enable_apicv=N`):

```sh
HLUK_SMP_CPL0_ELF=/path/to/elfloader_hyperlight-x86_64 \
  cargo build --release --features kvm-smp

./target/release/hyperlight-smp-demo \
  --suite all \
  --cpus 1,2,4,8 \
  --json artifacts/baseline.json \
  --markdown artifacts/baseline.md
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

Full `1, 2, 4, 8`-vCPU Linux KVM measurements comparing the stopped-machine
baseline against the optimized stack (persistent `ApPool`, dormant-AP epoch
elision, non-kicking host scratch windows with inline `hostfs` servicing,
cooperative idle-AP work stealing, batched page-table shootdowns with empty
run-queue `:immediate:` exit-yield elision, and `SealedKvmSmpInitrd`) are
recorded in [`benchmarks/kvm-smp-report.md`](benchmarks/kvm-smp-report.md).

## Dependencies

Pinned upstream revisions:
- `devigned/hyperlight-unikraft` (`77671501381f7f93602a779cbae3e1ca0ed7bdf1`)
- `devigned/hyperlight` (`b15a78f6402b662a6b854b10e568b523139c5a74`)
- `devigned/unikraft` (`67bb49bc6254935e971a1c6aa6644a3450ee425c`)
