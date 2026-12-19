// SPDX-License-Identifier: Apache-2.0

//! Benchmark suite execution engine driving `hyperlight_unikraft` sandboxes across
//! `1, 2, 4, 8` vCPUs on Linux x86-64 KVM, Linux x86-64 MSHV, macOS Apple Silicon
//! `Hypervisor.framework`, and Windows x86-64 WHP, recording wall-clock, host process
//! CPU/RSS, host-step, hardware/per-port exit, and `PausedMachine` lifecycle telemetry.

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream, UdpSocket};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, bail};
use hyperlight_unikraft::{
    AppSandbox, Error, Exec, ListenPorts, Mount, NetworkPolicy, SandboxBuilder, Yield,
};

use crate::cpio::{GUEST_DRIVER_ABS_PATH, pack_showcase_initrd};
use crate::report::{BenchmarkCell, REPORT_SCHEMA_VERSION, SuiteReport};
use crate::telemetry::{
    HostStepMetrics, KvmHardwareStats, LatencyStats, LifecycleTelemetry, PausedSizeMetrics,
    ProcessCpuSample, SmpPortStats,
};

/// Embedded static-PIE guest benchmark binary (`x86_64` or `aarch64`) compiled
/// from `guest/smp_showcase_guest.rs`.
pub static EMBEDDED_SHOWCASE_GUEST_ELF: &[u8] =
    include_bytes!(concat!(env!("OUT_DIR"), "/smp_showcase_guest"));

const DEFAULT_SHOWCASE_SCRATCH_MB: usize = 256;
const DEFAULT_MOVE_SCRATCH_MB: usize = 32;
const DEFAULT_PYTHON_SCRATCH_MB: usize = 256;

/// Selectable benchmark suites (`--suite`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SuiteSelector {
    All,
    Compute,
    Skew,
    Mem,
    Futex,
    Pipeline,
    PipelineExec,
    PipelinePipe,
    HostIo,
    Net,
    NetTcp,
    NetTcpPingpong,
    Move,
    SnapshotRestore,
    IdleStep,
    PythonBoot,
}

impl SuiteSelector {
    pub fn parse(raw: &str) -> Result<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "all" => Ok(Self::All),
            "compute" => Ok(Self::Compute),
            "skew" => Ok(Self::Skew),
            "mem" | "mem-thp" | "mem_thp" => Ok(Self::Mem),
            "futex" => Ok(Self::Futex),
            "pipeline" => Ok(Self::Pipeline),
            "pipeline-exec" | "pipeline_exec" | "pipelineexec" => Ok(Self::PipelineExec),
            "pipeline-pipe" | "pipeline_pipe" | "pipelinepipe" => Ok(Self::PipelinePipe),
            "hostio" | "host-io" | "host_io" => Ok(Self::HostIo),
            "net" | "hostnet" => Ok(Self::Net),
            "net-tcp" | "net_tcp" | "nettcp" => Ok(Self::NetTcp),
            "net-tcp-pingpong" | "net_tcp_pingpong" | "nettcppingpong" => Ok(Self::NetTcpPingpong),
            "move" => Ok(Self::Move),
            "snapshot-restore" | "snapshot_restore" | "snapshotrestore" => {
                Ok(Self::SnapshotRestore)
            }
            "idle-step" | "idlestep" | "idle_step" => Ok(Self::IdleStep),
            "python-boot" | "pythonboot" | "python_boot" => Ok(Self::PythonBoot),
            other => bail!(
                "unknown --suite {other:?}; expected one of: \
                 all|compute|skew|mem|futex|pipeline|pipeline-exec|pipeline-pipe|hostio|net|net-tcp|net-tcp-pingpong|move|snapshot-restore|idle-step|python-boot"
            ),
        }
    }
    pub fn parse_list(spec: &str) -> Result<Vec<Self>> {
        let mut out = Vec::new();
        for part in spec.split(',') {
            let trimmed = part.trim();
            if trimmed.is_empty() {
                continue;
            }
            let sel = Self::parse(trimmed)?;
            if !out.contains(&sel) {
                out.push(sel);
            }
        }
        if out.is_empty() {
            bail!("--suite must specify at least one suite name");
        }
        Ok(out)
    }
}

/// Configuration for a benchmark suite invocation.
#[derive(Debug, Clone)]
pub struct RunConfig {
    pub suites: Vec<SuiteSelector>,
    pub cpus: Vec<u32>,
    pub iterations: usize,
    pub move_iterations: usize,
    pub scratch_mb: usize,
    pub move_scratch_mb: usize,
    pub cpl0_kernel: Option<PathBuf>,
    pub up_kernel: Option<PathBuf>,
    pub python_cpio: Option<PathBuf>,
}

impl Default for RunConfig {
    fn default() -> Self {
        Self {
            suites: vec![SuiteSelector::All],
            cpus: vec![1, 2, 4, 8],
            iterations: 8,
            move_iterations: 24,
            scratch_mb: DEFAULT_SHOWCASE_SCRATCH_MB,
            move_scratch_mb: DEFAULT_MOVE_SCRATCH_MB,
            cpl0_kernel: std::env::var_os("HLUK_SMP_SYSCALL_KERNEL").map(PathBuf::from),
            up_kernel: None,
            python_cpio: std::env::var_os("HLUK_SMP_SYSCALL_ROOTFS").map(PathBuf::from),
        }
    }
}

/// Parsed response line from `smp_showcase_guest`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuestReply {
    pub cmd: String,
    pub vcpus: u32,
    pub ns: u64,
    pub cycles: u64,
    pub ops: u64,
    pub bytes: u64,
    pub eio: u64,
    pub digest: u64,
    pub cpus_mask: u32,
    pub max_cpu_pct: Option<u64>,
}

impl GuestReply {
    pub fn parse(raw: &str) -> Result<Self> {
        let line = raw
            .lines()
            .map(str::trim)
            .find(|l| l.starts_with("ok "))
            .with_context(|| format!("missing `ok ...` line in guest reply {raw:?}"))?;

        let mut kv: BTreeMap<&str, &str> = BTreeMap::new();
        for tok in line.split_whitespace().skip(1) {
            if let Some((k, v)) = tok.split_once('=') {
                kv.insert(k, v);
            }
        }

        let get_u64 = |key: &str| -> Result<u64> {
            let s = kv
                .get(key)
                .copied()
                .with_context(|| format!("missing {key} in {line:?}"))?;
            s.parse::<u64>()
                .with_context(|| format!("invalid {key}={s:?} in {line:?}"))
        };
        let get_hex64 = |key: &str| -> Result<u64> {
            let s = kv
                .get(key)
                .copied()
                .with_context(|| format!("missing {key} in {line:?}"))?;
            let hex = s.strip_prefix("0x").unwrap_or(s);
            u64::from_str_radix(hex, 16)
                .with_context(|| format!("invalid hex {key}={s:?} in {line:?}"))
        };

        let cmd = kv
            .get("cmd")
            .copied()
            .with_context(|| format!("missing cmd in {line:?}"))?
            .to_owned();

        Ok(Self {
            cmd,
            vcpus: u32::try_from(get_u64("vcpus")?).context("vcpus overflow")?,
            ns: get_u64("ns")?,
            cycles: get_u64("cycles")?,
            ops: get_u64("ops")?,
            bytes: get_u64("bytes")?,
            eio: get_u64("eio")?,
            digest: get_hex64("digest")?,
            cpus_mask: u32::try_from(get_hex64("cpus")?).context("cpus mask overflow")?,
            max_cpu_pct: kv.get("max_cpu_pct").and_then(|v| v.parse::<u64>().ok()),
        })
    }

    pub fn verify_invariants(&self, expected_vcpus: u32, require_multi_vcpu: bool) -> Result<()> {
        if self.eio != 0 {
            bail!(
                "{} on {} vCPUs reported {} EIO errors",
                self.cmd,
                expected_vcpus,
                self.eio
            );
        }
        let allowed_mask = ((1u64 << expected_vcpus) - 1) as u32;
        if (self.cpus_mask & !allowed_mask) != 0 {
            bail!(
                "{} reported CPU mask 0x{:x} outside {expected_vcpus}-vCPU mask 0x{allowed_mask:x}",
                self.cmd,
                self.cpus_mask
            );
        }
        if require_multi_vcpu && expected_vcpus >= 2 && self.cpus_mask.count_ones() < 2 {
            bail!(
                "{} at {expected_vcpus} vCPUs observed only 1 CPU (mask 0x{:x})",
                self.cmd,
                self.cpus_mask
            );
        }
        Ok(())
    }
}

/// Parse a comma-separated `--cpus` argument (`1,2,4,8`) and validate supported counts.
pub fn parse_cpu_list(spec: &str) -> Result<Vec<u32>> {
    let mut out = Vec::new();
    for part in spec.split(',') {
        let trimmed = part.trim();
        if trimmed.is_empty() {
            continue;
        }
        let n: u32 = trimmed
            .parse()
            .with_context(|| format!("invalid vCPU count {trimmed:?}"))?;
        if n == 0 || n > 8 {
            bail!("vCPU count {n} is outside supported SMP showcase range 1..=8");
        }
        if !out.contains(&n) {
            out.push(n);
        }
    }
    if out.is_empty() {
        bail!("--cpus must specify at least one vCPU count (e.g. 1,2,4,8)");
    }
    Ok(out)
}

/// Active Linux hypervisor backend (`KVM` vs `MSHV`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinuxHypervisorBackend {
    Kvm,
    Mshv,
}

/// Classify the active Linux hypervisor from `/dev/kvm`, `/dev/mshv`, and whether
/// the binary was compiled with `mshv` support (matching `hyperlight-host`'s
/// `get_available_hypervisor()` precedence).
pub const fn classify_linux_hypervisor(
    has_dev_kvm: bool,
    has_dev_mshv: bool,
    mshv_feature: bool,
) -> LinuxHypervisorBackend {
    if has_dev_mshv && (mshv_feature || !has_dev_kvm) {
        LinuxHypervisorBackend::Mshv
    } else if has_dev_kvm {
        LinuxHypervisorBackend::Kvm
    } else if mshv_feature {
        LinuxHypervisorBackend::Mshv
    } else {
        LinuxHypervisorBackend::Kvm
    }
}

#[cfg(target_os = "linux")]
fn active_linux_hypervisor() -> LinuxHypervisorBackend {
    classify_linux_hypervisor(
        Path::new("/dev/kvm").exists(),
        Path::new("/dev/mshv").exists(),
        cfg!(feature = "mshv"),
    )
}

fn supports_live_move() -> bool {
    #[cfg(all(
        feature = "smp",
        any(
            all(target_os = "linux", target_arch = "x86_64"),
            all(target_os = "macos", target_arch = "aarch64")
        )
    ))]
    {
        true
    }
    #[cfg(not(all(
        feature = "smp",
        any(
            all(target_os = "linux", target_arch = "x86_64"),
            all(target_os = "macos", target_arch = "aarch64")
        )
    )))]
    {
        false
    }
}

fn live_move_unsupported_reason() -> &'static str {
    #[cfg(target_os = "windows")]
    {
        "stopped-machine live move is not supported on Windows WHP"
    }
    #[cfg(all(
        not(feature = "smp"),
        any(
            all(target_os = "linux", target_arch = "x86_64"),
            all(target_os = "macos", target_arch = "aarch64")
        )
    ))]
    {
        "binary was built without SMP feature (`--features kvm-smp`, `mshv-smp`, or `hvf-smp`)"
    }
    #[cfg(all(
        feature = "smp",
        any(
            all(target_os = "linux", target_arch = "x86_64"),
            all(target_os = "macos", target_arch = "aarch64")
        )
    ))]
    {
        "supported"
    }
    #[cfg(not(any(
        target_os = "windows",
        all(target_os = "linux", target_arch = "x86_64"),
        all(target_os = "macos", target_arch = "aarch64")
    )))]
    {
        "unsupported host platform"
    }
}

#[cfg(all(
    feature = "smp",
    any(
        all(target_os = "linux", target_arch = "x86_64"),
        all(target_os = "macos", target_arch = "aarch64"),
        all(target_os = "windows", target_arch = "x86_64")
    )
))]
type PresealedSmpInitrd = hyperlight_unikraft::SealedSmpInitrd;

#[cfg(not(all(
    feature = "smp",
    any(
        all(target_os = "linux", target_arch = "x86_64"),
        all(target_os = "macos", target_arch = "aarch64"),
        all(target_os = "windows", target_arch = "x86_64")
    )
)))]
#[derive(Clone, Copy)]
struct PresealedSmpInitrd;

fn seal_smp_initrd_bytes(bytes: &[u8]) -> Result<PresealedSmpInitrd> {
    #[cfg(all(
        feature = "smp",
        any(
            all(target_os = "linux", target_arch = "x86_64"),
            all(target_os = "macos", target_arch = "aarch64"),
            all(target_os = "windows", target_arch = "x86_64")
        )
    ))]
    {
        hyperlight_unikraft::SealedSmpInitrd::new(bytes).context("pre-seal showcase SMP initrd")
    }
    #[cfg(not(all(
        feature = "smp",
        any(
            all(target_os = "linux", target_arch = "x86_64"),
            all(target_os = "macos", target_arch = "aarch64"),
            all(target_os = "windows", target_arch = "x86_64")
        )
    )))]
    {
        let _ = bytes;
        Ok(PresealedSmpInitrd)
    }
}

fn seal_smp_initrd_file(path: &Path) -> Result<PresealedSmpInitrd> {
    #[cfg(all(
        feature = "smp",
        any(
            all(target_os = "linux", target_arch = "x86_64"),
            all(target_os = "macos", target_arch = "aarch64"),
            all(target_os = "windows", target_arch = "x86_64")
        )
    ))]
    {
        hyperlight_unikraft::SealedSmpInitrd::from_file(path)
            .with_context(|| format!("pre-seal SMP initrd file {}", path.display()))
    }
    #[cfg(not(all(
        feature = "smp",
        any(
            all(target_os = "linux", target_arch = "x86_64"),
            all(target_os = "macos", target_arch = "aarch64"),
            all(target_os = "windows", target_arch = "x86_64")
        )
    )))]
    {
        let _ = path;
        Ok(PresealedSmpInitrd)
    }
}

/// Execute the requested benchmark suites and return the structured `SuiteReport`.
pub async fn run_suites(cfg: &RunConfig) -> Result<SuiteReport> {
    if cfg.iterations == 0 || cfg.move_iterations == 0 {
        bail!("iterations and move_iterations must both be >= 1");
    }

    let workdir = tempfile::tempdir().context("create temporary benchmark workspace")?;
    let initrd_bytes = pack_showcase_initrd(EMBEDDED_SHOWCASE_GUEST_ELF)?;
    let initrd_path = workdir.path().join("smp_showcase.cpio");
    std::fs::write(&initrd_path, &initrd_bytes).context("write showcase initrd")?;
    let sealed_showcase = seal_smp_initrd_bytes(&initrd_bytes)?;

    let hostio_dir = workdir.path().join("hostio");
    seed_hostio_directory(&hostio_dir)?;

    let mut cells = Vec::new();
    let has_suite = |target: SuiteSelector| {
        cfg.suites.contains(&SuiteSelector::All) || cfg.suites.contains(&target)
    };

    let run_compute = has_suite(SuiteSelector::Compute);
    let run_skew = has_suite(SuiteSelector::Skew);
    // Opt-in diagnostic controls (`mem`, `futex`, `pipeline-exec`,
    // `pipeline-pipe`, `net-tcp`, `net-tcp-pingpong`, `snapshot-restore`) are
    // excluded from `--suite all` so `--suite all` preserves the canonical
    // showcase set.
    let run_mem = cfg.suites.contains(&SuiteSelector::Mem);
    let run_futex = cfg.suites.contains(&SuiteSelector::Futex);
    let run_pipeline_exec = cfg.suites.contains(&SuiteSelector::PipelineExec);
    let run_pipeline_pipe = cfg.suites.contains(&SuiteSelector::PipelinePipe);
    let run_pipeline = has_suite(SuiteSelector::Pipeline);
    let run_hostio = has_suite(SuiteSelector::HostIo);
    let run_net = has_suite(SuiteSelector::Net);
    let run_net_tcp = cfg.suites.contains(&SuiteSelector::NetTcp);
    let run_net_tcp_pp = cfg.suites.contains(&SuiteSelector::NetTcpPingpong);
    // 1-to-1 `PausedMachine` v3 live move is supported across Linux x86-64
    // (KVM and MSHV) and macOS Apple Silicon HVF; on Windows WHP `--suite all`
    // skips `move`, while explicit `--suite move` surfaces `NotSupported`.
    let run_move = if supports_live_move() {
        has_suite(SuiteSelector::Move)
    } else {
        cfg.suites.contains(&SuiteSelector::Move)
    };
    let run_snap = cfg.suites.contains(&SuiteSelector::SnapshotRestore);
    let run_idle = has_suite(SuiteSelector::IdleStep);
    let run_py = cfg.suites.contains(&SuiteSelector::PythonBoot)
        || (cfg.suites.contains(&SuiteSelector::All) && cfg.python_cpio.is_some());

    if run_compute {
        cells.extend(
            run_standard_suite(
                cfg,
                &initrd_path,
                &sealed_showcase,
                "compute",
                "compute_balanced",
                |vcpus| format!("{vcpus} 64"),
                "Mops/s",
                true,
                None,
                None,
            )
            .await?,
        );
    }

    if run_skew {
        cells.extend(
            run_standard_suite(
                cfg,
                &initrd_path,
                &sealed_showcase,
                "skew",
                "compute_skewed",
                |vcpus| format!("{vcpus} 8"),
                "Mops/s",
                true,
                None,
                None,
            )
            .await?,
        );
    }

    if run_mem {
        cells.extend(
            run_standard_suite(
                cfg,
                &initrd_path,
                &sealed_showcase,
                "mem",
                "mem_thp",
                |vcpus| format!("{vcpus} 16384"),
                "pages/s",
                true,
                None,
                None,
            )
            .await?,
        );
    }

    if run_futex {
        cells.extend(
            run_standard_suite(
                cfg,
                &initrd_path,
                &sealed_showcase,
                "futex",
                "futex_synch",
                |vcpus| format!("{vcpus} 512"),
                "ops/s",
                true,
                None,
                None,
            )
            .await?,
        );
    }

    if run_pipeline_exec {
        cells.extend(
            run_standard_suite(
                cfg,
                &initrd_path,
                &sealed_showcase,
                "pipeline-exec",
                "proc_pipeline_exec",
                |vcpus| format!("{vcpus} 16"),
                "execs/s",
                true,
                None,
                None,
            )
            .await?,
        );
    }

    if run_pipeline_pipe {
        cells.extend(
            run_standard_suite(
                cfg,
                &initrd_path,
                &sealed_showcase,
                "pipeline-pipe",
                "proc_pipeline_pipe",
                |vcpus| format!("{vcpus} 16"),
                "pipelines/s",
                true,
                None,
                None,
            )
            .await?,
        );
    }

    if run_pipeline {
        cells.extend(
            run_standard_suite(
                cfg,
                &initrd_path,
                &sealed_showcase,
                "pipeline",
                "proc_pipeline",
                |vcpus| format!("{vcpus} 16"),
                "pipelines/s",
                true,
                None,
                None,
            )
            .await?,
        );
    }

    if run_hostio {
        cells.extend(
            run_standard_suite(
                cfg,
                &initrd_path,
                &sealed_showcase,
                "hostio",
                "host_io",
                |vcpus| format!("{vcpus} 64"),
                "ops/s",
                true,
                Some(&hostio_dir),
                None,
            )
            .await?,
        );
    }

    if run_net {
        let echo_peer = UdpEchoPeer::start().context("start loopback UDP echo peer")?;
        let port = echo_peer.port;
        cells.extend(
            run_standard_suite(
                cfg,
                &initrd_path,
                &sealed_showcase,
                "net",
                "host_net",
                move |vcpus| format!("{vcpus} {port} 64"),
                "dgrams/s",
                true,
                None,
                Some(port),
            )
            .await?,
        );
    }

    if run_net_tcp {
        let tcp_peer = TcpEchoPeer::start().context("start loopback TCP echo peer")?;
        let port = tcp_peer.port;
        cells.extend(
            run_standard_suite(
                cfg,
                &initrd_path,
                &sealed_showcase,
                "net-tcp",
                "host_net_tcp",
                move |vcpus| format!("{vcpus} {port} 256"),
                "frames/s",
                true,
                None,
                Some(port),
            )
            .await?,
        );
    }

    if run_net_tcp_pp {
        let tcp_peer = TcpEchoPeer::start().context("start loopback TCP ping-pong peer")?;
        let port = tcp_peer.port;
        cells.extend(
            run_standard_suite(
                cfg,
                &initrd_path,
                &sealed_showcase,
                "net-tcp-pingpong",
                "host_net_tcp_pingpong",
                move |vcpus| format!("{vcpus} {port} 256"),
                "frames/s",
                true,
                None,
                Some(port),
            )
            .await?,
        );
    }

    if run_idle {
        cells.extend(
            run_standard_suite(
                cfg,
                &initrd_path,
                &sealed_showcase,
                "idle-step",
                "idle_noop",
                |vcpus| format!("{vcpus}"),
                "steps/s",
                false,
                None,
                None,
            )
            .await?,
        );
    }

    if run_move {
        cells.extend(run_move_suite(cfg, &initrd_path, &sealed_showcase).await?);
    }

    if run_snap {
        cells.extend(run_snapshot_restore_suite(cfg, &initrd_path, &sealed_showcase).await?);
    }

    if run_py {
        let py_cpio = cfg.python_cpio.as_deref().context(
            "--suite python-boot requires --python-cpio <path> (or HLUK_SMP_SYSCALL_ROOTFS)",
        )?;
        cells.extend(run_python_boot_suite(cfg, py_cpio).await?);
    }

    let (host_os, kernel_release, cpu_model) = detect_host_identity();
    let generated_unix_s = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);

    let mut report = SuiteReport {
        schema_version: REPORT_SCHEMA_VERSION,
        generated_unix_s,
        host_os,
        host_arch: std::env::consts::ARCH.to_owned(),
        kernel_release,
        cpu_model,
        vcpus_tested: cfg.cpus.clone(),
        cells,
    };
    report.compute_scaling_factors();
    Ok(report)
}

#[allow(clippy::too_many_arguments)]
async fn run_standard_suite(
    cfg: &RunConfig,
    initrd_path: &Path,
    sealed_smp: &PresealedSmpInitrd,
    suite_name: &str,
    guest_verb: &str,
    make_input: impl Fn(u32) -> String,
    unit: &str,
    require_multi_vcpu: bool,
    hostio_dir: Option<&Path>,
    enable_net: Option<u16>,
) -> Result<Vec<BenchmarkCell>> {
    let mut cells = Vec::with_capacity(cfg.cpus.len());
    let mut expected_digest: Option<u64> = None;

    for &vcpus in &cfg.cpus {
        let cb_counter = Arc::new(AtomicU64::new(0));
        let boot_t0 = Instant::now();
        let mut sb = make_showcase_builder(
            cfg,
            initrd_path,
            sealed_smp,
            vcpus,
            cfg.scratch_mb,
            Some(GUEST_DRIVER_ABS_PATH),
            hostio_dir,
            enable_net.is_some(),
            Some(cb_counter.clone()),
        )?
        .boot()
        .with_context(|| format!("boot {suite_name} sandbox with {vcpus} vCPU(s)"))?;
        let startup_ms = boot_t0.elapsed().as_secs_f64() * 1_000.0;

        let input = make_input(vcpus);

        // Warm-up dispatch outside timed window.
        let (warm_raw, _) = drive_guest_call(&mut sb, guest_verb, &input).await?;
        let warm_reply = GuestReply::parse(&warm_raw)?;
        warm_reply.verify_invariants(vcpus, require_multi_vcpu)?;
        if enable_net.is_some() {
            let _ = quiesce_external_resources(&mut sb, None).await?;
        }
        cb_counter.store(0, Ordering::Release);

        let mut samples_ns = Vec::with_capacity(cfg.iterations);
        let mut guest_ns_sum = 0u128;
        let mut total_ops = 0u128;
        let mut total_bytes = 0u128;
        let mut step_turns = 0u64;
        let mut cumulative_cpus = warm_reply.cpus_mask;
        let mut last_digest = warm_reply.digest;
        let mut skew_pct = warm_reply.max_cpu_pct;

        let cpu_before = ProcessCpuSample::capture();
        let kvm_before = KvmHardwareStats::capture_current_process();
        let smp_before = capture_smp_port_stats(&sb);
        let batch_t0 = Instant::now();

        for _ in 0..cfg.iterations {
            let iter_t0 = Instant::now();
            let (raw, steps) = drive_guest_call(&mut sb, guest_verb, &input).await?;
            let iter_ns = iter_t0.elapsed().as_nanos() as u64;
            step_turns += steps;
            if enable_net.is_some() {
                step_turns += quiesce_external_resources(&mut sb, None).await?;
            }

            let reply = GuestReply::parse(&raw)?;
            reply.verify_invariants(vcpus, require_multi_vcpu)?;
            if let Some(want) = expected_digest {
                if reply.digest != want {
                    bail!(
                        "deterministic digest mismatch in {suite_name} at {vcpus} vCPUs: \
                         got 0x{:016x}, expected 0x{want:016x}",
                        reply.digest
                    );
                }
            } else {
                expected_digest = Some(reply.digest);
            }

            samples_ns.push(iter_ns);
            guest_ns_sum += u128::from(reply.ns);
            total_ops += u128::from(reply.ops);
            total_bytes += u128::from(reply.bytes);
            cumulative_cpus |= reply.cpus_mask;
            last_digest = reply.digest;
            if reply.max_cpu_pct.is_some() {
                skew_pct = reply.max_cpu_pct;
            }
        }

        let batch_wall_s = batch_t0.elapsed().as_secs_f64().max(1e-9);
        let batch_wall_ms = batch_wall_s * 1_000.0;
        let kvm_after = KvmHardwareStats::capture_current_process();
        let smp_after = capture_smp_port_stats(&sb);
        let cpu_after = ProcessCpuSample::capture();

        let wall_latency = LatencyStats::from_nanos(&samples_ns);
        let guest_mean_ms = (guest_ns_sum as f64) / (cfg.iterations as f64) / 1_000_000.0;
        let throughput_value = if unit == "Mops/s" {
            (total_ops as f64) / batch_wall_s / 1_000_000.0
        } else {
            (total_ops as f64) / batch_wall_s
        };
        let bandwidth_mib_s = (total_bytes as f64) / (1024.0 * 1024.0) / batch_wall_s;

        cells.push(BenchmarkCell {
            suite: suite_name.to_owned(),
            vcpus,
            iterations: cfg.iterations,
            wall_latency,
            guest_mean_ms,
            throughput_value,
            throughput_unit: unit.to_owned(),
            bandwidth_mib_s,
            scaling_vs_1vcpu: None,
            digest_hex: format!("0x{last_digest:016x}"),
            observed_cpu_mask_hex: format!("0x{cumulative_cpus:x}"),
            eio_errors: 0,
            skew_max_cpu_pct: skew_pct,
            process_cpu: cpu_after.delta_since(cpu_before, batch_wall_ms, vcpus),
            host_steps: HostStepMetrics {
                calls_dispatched: cfg.iterations as u64,
                step_turns,
                host_callbacks: cb_counter.load(Ordering::Acquire),
            },
            kvm_exits: kvm_after.delta_since(kvm_before),
            smp_port_stats: smp_after.zip(smp_before).map(|(a, b)| a.delta_since(b)),
            lifecycle: (suite_name == "idle-step").then_some(LifecycleTelemetry {
                startup_ms,
                ..Default::default()
            }),
        });
    }

    Ok(cells)
}

async fn run_move_suite(
    cfg: &RunConfig,
    initrd_path: &Path,
    sealed_smp: &PresealedSmpInitrd,
) -> Result<Vec<BenchmarkCell>> {
    if !supports_live_move() {
        bail!(
            "1-to-1 PausedMachine live move (`--suite move`) requires Linux x86-64 KVM/MSHV or macOS Apple Silicon HVF ({})",
            live_move_unsupported_reason()
        );
    }
    let smp_cpus: Vec<u32> = cfg.cpus.iter().copied().filter(|&n| n >= 2).collect();
    let mut cells = Vec::with_capacity(smp_cpus.len());

    for vcpus in smp_cpus {
        let move_scratch_mb = cfg.move_scratch_mb;
        let make_builder = || -> Result<SandboxBuilder> {
            make_showcase_builder(
                cfg,
                initrd_path,
                sealed_smp,
                vcpus,
                move_scratch_mb,
                Some(GUEST_DRIVER_ABS_PATH),
                None,
                false,
                None,
            )
        };

        let boot_t0 = Instant::now();
        let mut sb = make_builder()?
            .boot()
            .with_context(|| format!("boot live-move sandbox ({vcpus} vCPUs)"))?;
        let startup_ms = boot_t0.elapsed().as_secs_f64() * 1_000.0;

        // Verify 1-to-N clone snapshots are deterministically refused on SMP.
        match sb.snapshot() {
            Err(Error::Vcpus { requested, .. }) if requested == vcpus => {}
            Err(e) => bail!("expected Error::Vcpus({vcpus}) on SMP snapshot(), got {e}"),
            Ok(_) => bail!("SMP snapshot() unexpectedly succeeded at {vcpus} vCPUs"),
        }

        // Establish a 2 MiB (`512` pages) multi-thread working set across all `vcpus`.
        let (init_raw, _) = drive_guest_call(&mut sb, "move_init", &format!("{vcpus} 512")).await?;
        let init_reply = GuestReply::parse(&init_raw)?;
        init_reply.verify_invariants(vcpus, true)?;

        let moves = cfg.move_iterations;
        let mut move_inplace_ns = Vec::new();
        let mut capture_ns = Vec::new();
        let mut resume_inplace_ns = Vec::new();
        let mut restore_cold_ns = Vec::new();
        let mut all_move_ns = Vec::with_capacity(moves);

        let mut kvm_accum = KvmHardwareStats::default();
        let mut smp_accum = SmpPortStats::default();
        let mut has_smp_stats = false;
        let mut step_turns = 1u64;
        let cpu_before = ProcessCpuSample::capture();
        let batch_t0 = Instant::now();

        let kvm_pre_submit = KvmHardwareStats::capture_current_process();
        let smp_pre_submit = capture_smp_port_stats(&sb);
        sb.submit(Exec::Call {
            function: "move_epochs".to_owned(),
            input: format!("{moves}"),
        })?;
        kvm_accum
            .add_assign(KvmHardwareStats::capture_current_process().delta_since(kvm_pre_submit));
        if let (Some(after), Some(before)) = (capture_smp_port_stats(&sb), smp_pre_submit) {
            smp_accum.add_assign(after.delta_since(before));
            has_smp_stats = true;
        }

        let mut finished = false;
        for move_idx in 1..=moves {
            step_turns += quiesce_external_resources(&mut sb, Some(&mut kvm_accum)).await?;

            let move_t0 = Instant::now();
            match move_idx % 3 {
                1 => {
                    sb.move_smp()?;
                    let dt = move_t0.elapsed().as_nanos() as u64;
                    move_inplace_ns.push(dt);
                    all_move_ns.push(dt);
                }
                2 => {
                    let t_cap = Instant::now();
                    let paused = sb.pause_smp()?;
                    let cap_dt = t_cap.elapsed().as_nanos() as u64;
                    capture_ns.push(cap_dt);

                    let t_res = Instant::now();
                    sb.resume_paused_smp(paused)?;
                    let res_dt = t_res.elapsed().as_nanos() as u64;
                    resume_inplace_ns.push(res_dt);
                    all_move_ns.push(cap_dt + res_dt);
                }
                _ => {
                    let t_cap = Instant::now();
                    let paused = sb.pause_smp()?;
                    let cap_dt = t_cap.elapsed().as_nanos() as u64;
                    capture_ns.push(cap_dt);

                    let t_rst = Instant::now();
                    sb = make_builder()?.restore_paused_smp(paused)?;
                    let rst_dt = t_rst.elapsed().as_nanos() as u64;
                    restore_cold_ns.push(rst_dt);
                    all_move_ns.push(cap_dt + rst_dt);
                }
            }

            let kvm_pre_step = KvmHardwareStats::capture_current_process();
            let smp_pre_step = capture_smp_port_stats(&sb);
            match sb.step().await? {
                Yield::Blocked { .. } => step_turns += 1,
                Yield::CallDone => {
                    step_turns += 1;
                    finished = true;
                    if move_idx != moves {
                        bail!("move_epochs finished early at move {move_idx}/{moves}");
                    }
                    kvm_accum.add_assign(
                        KvmHardwareStats::capture_current_process().delta_since(kvm_pre_step),
                    );
                    if let (Some(after), Some(before)) = (capture_smp_port_stats(&sb), smp_pre_step)
                    {
                        smp_accum.add_assign(after.delta_since(before));
                        has_smp_stats = true;
                    }
                    break;
                }
                other => bail!("unexpected yield at move {move_idx}/{moves}: {other:?}"),
            }
            kvm_accum
                .add_assign(KvmHardwareStats::capture_current_process().delta_since(kvm_pre_step));
            if let (Some(after), Some(before)) = (capture_smp_port_stats(&sb), smp_pre_step) {
                smp_accum.add_assign(after.delta_since(before));
                has_smp_stats = true;
            }
        }

        while !finished {
            let kvm_pre_step = KvmHardwareStats::capture_current_process();
            let smp_pre_step = capture_smp_port_stats(&sb);
            match sb.step().await? {
                Yield::Blocked { .. } => step_turns += 1,
                Yield::CallDone => {
                    step_turns += 1;
                    finished = true;
                }
                other => bail!("unexpected terminal move_epochs yield: {other:?}"),
            }
            kvm_accum
                .add_assign(KvmHardwareStats::capture_current_process().delta_since(kvm_pre_step));
            if let (Some(after), Some(before)) = (capture_smp_port_stats(&sb), smp_pre_step) {
                smp_accum.add_assign(after.delta_since(before));
                has_smp_stats = true;
            }
        }

        let batch_wall_ms = batch_t0.elapsed().as_secs_f64() * 1_000.0;
        let cpu_after = ProcessCpuSample::capture();

        let res_bytes = sb.take_result().unwrap_or_default();
        let res_text = String::from_utf8(res_bytes).context("move_epochs UTF-8 result")?;
        let reply = GuestReply::parse(&res_text)?;
        reply.verify_invariants(vcpus, true)?;

        // Measure `PausedMachine::serialized_byte_sizes()` while the 2 MiB working set is still live.
        let _ = quiesce_external_resources(&mut sb, None).await?;
        let paused_final = sb.pause_smp()?;
        let raw_sizes = paused_final
            .serialized_byte_sizes()
            .context("PausedMachine::serialized_byte_sizes")?;
        let size_metrics = PausedSizeMetrics::from_tuple(raw_sizes, move_scratch_mb);

        let wall_latency = LatencyStats::from_nanos(&all_move_ns);
        let total_move_s: f64 = all_move_ns
            .iter()
            .map(|&n| (n as f64) / 1e9)
            .sum::<f64>()
            .max(1e-9);
        let moves_per_s = (moves as f64) / total_move_s;

        cells.push(BenchmarkCell {
            suite: "move".to_owned(),
            vcpus,
            iterations: moves,
            wall_latency,
            guest_mean_ms: (reply.ns as f64) / 1_000_000.0 / (moves as f64),
            throughput_value: moves_per_s,
            throughput_unit: "moves/s".to_owned(),
            bandwidth_mib_s: (reply.bytes as f64) / (1024.0 * 1024.0) / total_move_s,
            scaling_vs_1vcpu: None,
            digest_hex: format!("0x{:016x}", reply.digest),
            observed_cpu_mask_hex: format!("0x{:x}", reply.cpus_mask),
            eio_errors: 0,
            skew_max_cpu_pct: None,
            process_cpu: cpu_after.delta_since(cpu_before, batch_wall_ms, vcpus),
            host_steps: HostStepMetrics {
                calls_dispatched: 1,
                step_turns,
                host_callbacks: 0,
            },
            kvm_exits: kvm_accum,
            smp_port_stats: has_smp_stats.then_some(smp_accum),
            lifecycle: Some(LifecycleTelemetry {
                startup_ms,
                capture_ms: (!capture_ns.is_empty()).then(|| LatencyStats::from_nanos(&capture_ns)),
                resume_inplace_ms: (!resume_inplace_ns.is_empty())
                    .then(|| LatencyStats::from_nanos(&resume_inplace_ns)),
                restore_cold_ms: (!restore_cold_ns.is_empty())
                    .then(|| LatencyStats::from_nanos(&restore_cold_ns)),
                move_inplace_ms: (!move_inplace_ns.is_empty())
                    .then(|| LatencyStats::from_nanos(&move_inplace_ns)),
                serialized_sizes: Some(size_metrics),
            }),
        });
    }

    Ok(cells)
}

async fn run_python_boot_suite(cfg: &RunConfig, py_cpio: &Path) -> Result<Vec<BenchmarkCell>> {
    if !py_cpio.is_file() {
        bail!("--python-cpio file does not exist: {}", py_cpio.display());
    }
    let boot_iters = cfg.iterations.clamp(1, 5);
    let py_entry = hyperlight_unikraft::driver_entry(py_cpio).with_context(|| {
        format!(
            "detect Hyperlight driver entrypoint in --python-cpio {}",
            py_cpio.display()
        )
    })?;
    let live_move = supports_live_move();
    let sealed_py = seal_smp_initrd_file(py_cpio)?;
    let mut cells = Vec::with_capacity(cfg.cpus.len());

    for &vcpus in &cfg.cpus {
        let make_py_builder = || -> Result<SandboxBuilder> {
            make_showcase_builder(
                cfg,
                py_cpio,
                &sealed_py,
                vcpus,
                DEFAULT_PYTHON_SCRATCH_MB,
                Some(py_entry.as_str()),
                None,
                false,
                None,
            )
        };

        let mut boot_ns = Vec::with_capacity(boot_iters);
        let mut kvm_accum = KvmHardwareStats::default();
        let mut smp_accum = SmpPortStats::default();
        let mut has_smp_stats = false;
        let mut step_turns = 0u64;
        let cpu_before = ProcessCpuSample::capture();
        let batch_t0 = Instant::now();

        let mut last_sb: Option<AppSandbox> = None;
        for iter in 0..boot_iters {
            let t0 = Instant::now();
            let mut sb = make_py_builder()?
                .boot()
                .with_context(|| format!("boot CPython initrd at {vcpus} vCPU(s)"))?;
            sb.run(
                "import threading; out=[0]*4; \
                 ts=[threading.Thread(target=lambda i=i: out.__setitem__(i, (i+1)*11)) for i in range(4)]; \
                 [t.start() for t in ts]; [t.join() for t in ts]; state=sum(out); print('py-ok', state)",
            )
            .await?;
            let dt_ns = t0.elapsed().as_nanos() as u64;
            let out = sb.drain_output();
            if !out.contains("py-ok 110") {
                bail!("unexpected Python boot output at {vcpus} vCPUs: {out:?}");
            }
            boot_ns.push(dt_ns);
            step_turns += 1;
            kvm_accum.add_assign(KvmHardwareStats::capture_current_process());
            if let Some(smp_st) = capture_smp_port_stats(&sb) {
                smp_accum.add_assign(smp_st);
                has_smp_stats = true;
            }
            if live_move && iter + 1 == boot_iters && vcpus >= 2 {
                last_sb = Some(sb);
            } else {
                drop(sb);
            }
        }

        let batch_wall_s = batch_t0.elapsed().as_secs_f64().max(1e-9);
        let cpu_after = ProcessCpuSample::capture();

        let mut capture_ns = Vec::new();
        let mut resume_ns = Vec::new();
        let mut restore_ns = Vec::new();
        let mut move_ns = Vec::new();
        let mut size_metrics = None;

        if live_move
            && vcpus >= 2
            && let Some(mut sb) = last_sb.take()
        {
            let _ = quiesce_external_resources(&mut sb, None).await?;
            let t_mv = Instant::now();
            sb.move_smp()?;
            move_ns.push(t_mv.elapsed().as_nanos() as u64);

            let t_cap1 = Instant::now();
            let p1 = sb.pause_smp()?;
            capture_ns.push(t_cap1.elapsed().as_nanos() as u64);
            let t_res = Instant::now();
            sb.resume_paused_smp(p1)?;
            resume_ns.push(t_res.elapsed().as_nanos() as u64);

            let t_cap2 = Instant::now();
            let p2 = sb.pause_smp()?;
            capture_ns.push(t_cap2.elapsed().as_nanos() as u64);
            let t_rst = Instant::now();
            sb = make_py_builder()?.restore_paused_smp(p2)?;
            restore_ns.push(t_rst.elapsed().as_nanos() as u64);

            sb.run("print('py-moved', state + 1)").await?;
            let moved_out = sb.drain_output();
            if !moved_out.contains("py-moved 111") {
                bail!("Python state lost across live move: {moved_out:?}");
            }

            let _ = quiesce_external_resources(&mut sb, None).await?;
            let p_sz = sb.pause_smp()?;
            let raw_sz = p_sz
                .serialized_byte_sizes()
                .context("Python PausedMachine::serialized_byte_sizes")?;
            size_metrics = Some(PausedSizeMetrics::from_tuple(
                raw_sz,
                DEFAULT_PYTHON_SCRATCH_MB,
            ));
        }

        let wall_latency = LatencyStats::from_nanos(&boot_ns);

        cells.push(BenchmarkCell {
            suite: "python-boot".to_owned(),
            vcpus,
            iterations: boot_iters,
            wall_latency,
            guest_mean_ms: wall_latency.mean_ms,
            throughput_value: (boot_iters as f64) / batch_wall_s,
            throughput_unit: "boots/s".to_owned(),
            bandwidth_mib_s: 0.0,
            scaling_vs_1vcpu: None,
            digest_hex: "0x000000000000006e".to_owned(),
            observed_cpu_mask_hex: format!("0x{:x}", (1u64 << vcpus) - 1),
            eio_errors: 0,
            skew_max_cpu_pct: None,
            process_cpu: cpu_after.delta_since(cpu_before, batch_wall_s * 1_000.0, vcpus),
            host_steps: HostStepMetrics {
                calls_dispatched: boot_iters as u64,
                step_turns,
                host_callbacks: 0,
            },
            kvm_exits: kvm_accum,
            smp_port_stats: has_smp_stats.then_some(smp_accum),
            lifecycle: Some(LifecycleTelemetry {
                startup_ms: wall_latency.p50_ms,
                capture_ms: (!capture_ns.is_empty()).then(|| LatencyStats::from_nanos(&capture_ns)),
                resume_inplace_ms: (!resume_ns.is_empty())
                    .then(|| LatencyStats::from_nanos(&resume_ns)),
                restore_cold_ms: (!restore_ns.is_empty())
                    .then(|| LatencyStats::from_nanos(&restore_ns)),
                move_inplace_ms: (!move_ns.is_empty()).then(|| LatencyStats::from_nanos(&move_ns)),
                serialized_sizes: size_metrics,
            }),
        });
    }

    Ok(cells)
}

#[allow(clippy::too_many_arguments)]
fn make_showcase_builder(
    cfg: &RunConfig,
    initrd_path: &Path,
    sealed_smp: &PresealedSmpInitrd,
    vcpus: u32,
    scratch_mb: usize,
    explicit_entry: Option<&str>,
    hostio_dir: Option<&Path>,
    enable_net: bool,
    cb_counter: Option<Arc<AtomicU64>>,
) -> Result<SandboxBuilder> {
    #[cfg(target_os = "linux")]
    if !cfg!(feature = "mshv") && Path::new("/dev/mshv").exists() && !Path::new("/dev/kvm").exists()
    {
        bail!(
            "detected `/dev/mshv` without `/dev/kvm`, but this binary was built without `mshv` \
             support; rebuild with `--features mshv-smp`"
        );
    }

    let mut builder = if vcpus == 1 {
        match &cfg.up_kernel {
            Some(k) => SandboxBuilder::from_kernel(k).initrd(initrd_path),
            None => SandboxBuilder::from_initrd(initrd_path),
        }
    } else {
        make_smp_builder(cfg.cpl0_kernel.as_deref(), initrd_path, sealed_smp, vcpus)?
    };

    builder = builder.scratch_mb(scratch_mb).echo_output(false);
    if let Some(entry) = explicit_entry {
        builder = builder.entry(entry);
    }
    if let Some(dir) = hostio_dir {
        builder = builder.mount(Mount::ro(dir, "/mnt/hostio"));
    }
    if enable_net {
        builder = builder
            .network(NetworkPolicy::AllowAll)
            .listen_ports(ListenPorts::all());
    }
    if let Some(counter) = cb_counter {
        builder = builder.host_function("kv.hash", move |arg| {
            counter.fetch_add(1, Ordering::AcqRel);
            let mut h = 0xcbf2_9ce4_8422_2325u64;
            for b in arg.as_bytes() {
                h ^= u64::from(*b);
                h = h.wrapping_mul(0x0000_0100_0000_01b3);
            }
            Ok(format!("{h:016x}"))
        });
    }

    Ok(builder)
}

#[cfg(all(
    feature = "smp",
    any(
        all(target_os = "linux", target_arch = "x86_64"),
        all(target_os = "macos", target_arch = "aarch64"),
        all(target_os = "windows", target_arch = "x86_64")
    )
))]
fn capture_smp_port_stats(sb: &AppSandbox) -> Option<SmpPortStats> {
    sb.smp_exit_stats().ok().map(SmpPortStats::from)
}

#[cfg(not(all(
    feature = "smp",
    any(
        all(target_os = "linux", target_arch = "x86_64"),
        all(target_os = "macos", target_arch = "aarch64"),
        all(target_os = "windows", target_arch = "x86_64")
    )
)))]
fn capture_smp_port_stats(_sb: &AppSandbox) -> Option<SmpPortStats> {
    None
}

#[cfg(all(
    feature = "smp",
    any(
        all(target_os = "linux", target_arch = "x86_64"),
        all(target_os = "macos", target_arch = "aarch64"),
        all(target_os = "windows", target_arch = "x86_64")
    )
))]
fn make_smp_builder(
    cpl0_kernel: Option<&Path>,
    _initrd_path: &Path,
    sealed_smp: &PresealedSmpInitrd,
    vcpus: u32,
) -> Result<SandboxBuilder> {
    if let Some(k) = cpl0_kernel {
        Ok(SandboxBuilder::from_kernel(k)
            .smp_cpl0_syscalls(true)
            .sealed_smp_initrd(sealed_smp.clone())
            .vcpus(vcpus))
    } else {
        smp_embedded_builder(sealed_smp.clone(), vcpus)
    }
}

#[cfg(not(all(
    feature = "smp",
    any(
        all(target_os = "linux", target_arch = "x86_64"),
        all(target_os = "macos", target_arch = "aarch64"),
        all(target_os = "windows", target_arch = "x86_64")
    )
)))]
fn make_smp_builder(
    cpl0_kernel: Option<&Path>,
    initrd_path: &Path,
    _sealed_smp: &PresealedSmpInitrd,
    vcpus: u32,
) -> Result<SandboxBuilder> {
    if let Some(k) = cpl0_kernel {
        Ok(SandboxBuilder::from_kernel(k)
            .smp_cpl0_syscalls(true)
            .initrd(initrd_path)
            .vcpus(vcpus))
    } else {
        smp_embedded_builder(vcpus)
    }
}

#[cfg(all(
    any(
        feature = "kvm-smp",
        feature = "mshv-smp",
        feature = "hvf-smp",
        feature = "whp-smp"
    ),
    any(
        all(target_os = "linux", target_arch = "x86_64"),
        all(target_os = "macos", target_arch = "aarch64"),
        all(target_os = "windows", target_arch = "x86_64")
    )
))]
fn smp_embedded_builder(sealed_smp: PresealedSmpInitrd, vcpus: u32) -> Result<SandboxBuilder> {
    Ok(SandboxBuilder::from_embedded_smp_elf()
        .sealed_smp_initrd(sealed_smp)
        .vcpus(vcpus))
}

#[cfg(all(
    feature = "smp",
    not(any(
        feature = "kvm-smp",
        feature = "mshv-smp",
        feature = "hvf-smp",
        feature = "whp-smp"
    )),
    target_os = "linux",
    target_arch = "x86_64"
))]
fn smp_embedded_builder(_sealed_smp: PresealedSmpInitrd, vcpus: u32) -> Result<SandboxBuilder> {
    if active_linux_hypervisor() == LinuxHypervisorBackend::Mshv {
        bail!(
            "{vcpus}-vCPU MSHV execution without `--cpl0-kernel <elf>` requires `--features mshv-smp`"
        )
    } else {
        bail!(
            "{vcpus}-vCPU KVM execution without `--cpl0-kernel <elf>` requires `--features kvm-smp`"
        )
    }
}

#[cfg(all(
    feature = "smp",
    not(any(
        feature = "kvm-smp",
        feature = "mshv-smp",
        feature = "hvf-smp",
        feature = "whp-smp"
    )),
    target_os = "macos",
    target_arch = "aarch64"
))]
fn smp_embedded_builder(_sealed_smp: PresealedSmpInitrd, vcpus: u32) -> Result<SandboxBuilder> {
    bail!("{vcpus}-vCPU HVF execution without `--cpl0-kernel <elf>` requires `--features hvf-smp`")
}

#[cfg(all(
    feature = "smp",
    not(any(
        feature = "kvm-smp",
        feature = "mshv-smp",
        feature = "hvf-smp",
        feature = "whp-smp"
    )),
    target_os = "windows",
    target_arch = "x86_64"
))]
fn smp_embedded_builder(_sealed_smp: PresealedSmpInitrd, vcpus: u32) -> Result<SandboxBuilder> {
    bail!("{vcpus}-vCPU WHP execution without `--cpl0-kernel <elf>` requires `--features whp-smp`")
}

#[cfg(not(all(
    feature = "smp",
    any(
        all(target_os = "linux", target_arch = "x86_64"),
        all(target_os = "macos", target_arch = "aarch64"),
        all(target_os = "windows", target_arch = "x86_64")
    )
)))]
fn smp_embedded_builder(vcpus: u32) -> Result<SandboxBuilder> {
    bail!(
        "{vcpus}-vCPU SMP execution requires `--features kvm-smp` (Linux KVM), \
         `--features mshv-smp` (Linux MSHV), `--features hvf-smp` (macOS Apple Silicon), \
         or `--features whp-smp` (Windows x86-64)"
    )
}

async fn drive_guest_call(sb: &mut AppSandbox, verb: &str, input: &str) -> Result<(String, u64)> {
    sb.submit(Exec::Call {
        function: verb.to_owned(),
        input: input.to_owned(),
    })?;
    let mut step_turns = 0u64;
    loop {
        step_turns += 1;
        match sb.step().await? {
            Yield::CallDone => {
                let bytes = sb.take_result().unwrap_or_default();
                let text = String::from_utf8(bytes).context("guest result is not UTF-8")?;
                return Ok((text, step_turns));
            }
            Yield::CallFailed { status } => {
                let out = sb.drain_output();
                let err = sb.drain_stderr();
                bail!(
                    "guest call `{verb} {input}` failed with status {status} \
                     (stdout={out:?}, stderr={err:?})"
                );
            }
            Yield::Exited { status } => {
                bail!("guest exited with status {status} during `{verb} {input}`");
            }
            Yield::Blocked { .. } => {
                tokio::task::yield_now().await;
            }
        }
    }
}

async fn quiesce_external_resources(
    sb: &mut AppSandbox,
    mut kvm_accum: Option<&mut KvmHardwareStats>,
) -> Result<u64> {
    let mut extra_steps = 0u64;
    while !sb.is_external_resources_quiesced() {
        if extra_steps >= 16 {
            bail!("external resources did not quiesce after {extra_steps} idle steps");
        }
        let pre = kvm_accum
            .as_ref()
            .map(|_| KvmHardwareStats::capture_current_process());
        match sb.step().await? {
            Yield::Blocked { .. } => {
                extra_steps += 1;
                if let (Some(acc), Some(before)) = (kvm_accum.as_deref_mut(), pre) {
                    acc.add_assign(KvmHardwareStats::capture_current_process().delta_since(before));
                }
            }
            other => bail!("unexpected yield while quiescing external resources: {other:?}"),
        }
    }
    Ok(extra_steps)
}

fn seed_hostio_directory(dir: &Path) -> Result<()> {
    std::fs::create_dir_all(dir).context("create hostio directory")?;
    let mut buf = vec![0u8; 64 * 1024];
    for shard in 0..8usize {
        for (i, b) in buf.iter_mut().enumerate() {
            *b = ((shard * 53 + i * 19 + 7) & 0xff) as u8;
        }
        std::fs::write(dir.join(format!("shard_{shard}.bin")), &buf)
            .with_context(|| format!("write shard_{shard}.bin"))?;
    }
    Ok(())
}

struct UdpEchoPeer {
    port: u16,
    stop: Arc<AtomicBool>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl UdpEchoPeer {
    fn start() -> Result<Self> {
        let sock = UdpSocket::bind(("127.0.0.1", 0)).context("bind loopback UDP socket")?;
        sock.set_read_timeout(Some(Duration::from_millis(15)))
            .context("set UDP read timeout")?;
        let port = sock.local_addr()?.port();
        let stop = Arc::new(AtomicBool::new(false));
        let stop_bg = stop.clone();
        let handle = std::thread::spawn(move || {
            let mut buf = [0u8; 2048];
            while !stop_bg.load(Ordering::Acquire) {
                if let Ok((n, peer)) = sock.recv_from(&mut buf) {
                    let _ = sock.send_to(&buf[..n], peer);
                }
            }
        });
        Ok(Self {
            port,
            stop,
            handle: Some(handle),
        })
    }
}

impl Drop for UdpEchoPeer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Ok(poke) = UdpSocket::bind(("127.0.0.1", 0)) {
            let _ = poke.send_to(b"\0", ("127.0.0.1", self.port));
        }
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

struct TcpEchoPeer {
    port: u16,
    stop: Arc<AtomicBool>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl TcpEchoPeer {
    fn start() -> Result<Self> {
        let listener =
            TcpListener::bind(("127.0.0.1", 0)).context("bind loopback TCP echo listener")?;
        let port = listener.local_addr()?.port();
        let stop = Arc::new(AtomicBool::new(false));
        let stop_bg = stop.clone();
        let handle = std::thread::spawn(move || {
            let mut workers = Vec::new();
            while !stop_bg.load(Ordering::Acquire) {
                let Ok((mut stream, _)) = listener.accept() else {
                    break;
                };
                if stop_bg.load(Ordering::Acquire) {
                    break;
                }
                let _ = stream.set_nodelay(true);
                workers.push(std::thread::spawn(move || {
                    let mut buf = [0u8; 32_768];
                    loop {
                        match stream.read(&mut buf) {
                            Ok(0) | Err(_) => break,
                            Ok(n) => {
                                if stream.write_all(&buf[..n]).is_err() {
                                    break;
                                }
                            }
                        }
                    }
                }));
            }
            for w in workers {
                let _ = w.join();
            }
        });
        Ok(Self {
            port,
            stop,
            handle: Some(handle),
        })
    }
}

impl Drop for TcpEchoPeer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        let _ = TcpStream::connect(("127.0.0.1", self.port));
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

async fn run_snapshot_restore_suite(
    cfg: &RunConfig,
    initrd_path: &Path,
    sealed_smp: &PresealedSmpInitrd,
) -> Result<Vec<BenchmarkCell>> {
    // Verify SMP `snapshot()` refusal across any requested `>= 2` vCPU counts first
    // (dropping each sandbox before proceeding so macOS HVF keeps 1 VM/process).
    for &vcpus in &cfg.cpus {
        if vcpus >= 2 {
            let mut smp_sb = make_showcase_builder(
                cfg,
                initrd_path,
                sealed_smp,
                vcpus,
                cfg.move_scratch_mb,
                Some(GUEST_DRIVER_ABS_PATH),
                None,
                false,
                None,
            )?
            .boot()
            .with_context(|| format!("boot {vcpus}-vCPU sandbox for snapshot refusal check"))?;
            match smp_sb.snapshot() {
                Err(Error::Vcpus { requested, .. }) if requested == vcpus => {}
                Err(e) => bail!("expected Error::Vcpus({vcpus}) on SMP snapshot(), got {e}"),
                Ok(_) => bail!("SMP snapshot() unexpectedly succeeded at {vcpus} vCPUs"),
            }
            drop(smp_sb);
        }
    }

    let boot_t0 = Instant::now();
    let mut sb = make_showcase_builder(
        cfg,
        initrd_path,
        sealed_smp,
        1,
        cfg.move_scratch_mb,
        Some(GUEST_DRIVER_ABS_PATH),
        None,
        false,
        None,
    )?
    .boot()
    .context("boot 1-vCPU sandbox for snapshot-restore")?;
    let startup_ms = boot_t0.elapsed().as_secs_f64() * 1_000.0;

    let (warm_raw, _) = drive_guest_call(&mut sb, "idle_noop", "1").await?;
    let warm_reply = GuestReply::parse(&warm_raw)?;
    warm_reply.verify_invariants(1, false)?;

    let mut capture_ns = Vec::with_capacity(cfg.iterations.max(1));
    let mut resume_inplace_ns = Vec::with_capacity(cfg.iterations);
    let mut restore_cold_ns = Vec::with_capacity(cfg.iterations);
    let mut all_samples_ns = Vec::with_capacity(cfg.iterations);
    let mut step_turns = 0u64;
    let mut kvm_accum = KvmHardwareStats::default();

    let cap0_t0 = Instant::now();
    let mut snap = sb.snapshot().context("capture initial 1-vCPU snapshot")?;
    capture_ns.push(cap0_t0.elapsed().as_nanos() as u64);

    let cpu_before = ProcessCpuSample::capture();
    let batch_t0 = Instant::now();

    for iter_idx in 0..cfg.iterations {
        if iter_idx % 2 == 0 {
            let kvm_pre = KvmHardwareStats::capture_current_process();
            let t0 = Instant::now();
            sb.restore(snap.clone())
                .context("in-place 1-vCPU snapshot restore")?;
            let (raw, steps) = drive_guest_call(&mut sb, "idle_noop", "1").await?;
            let dt = t0.elapsed().as_nanos() as u64;
            kvm_accum.add_assign(KvmHardwareStats::capture_current_process().delta_since(kvm_pre));
            let reply = GuestReply::parse(&raw)?;
            reply.verify_invariants(1, false)?;
            step_turns += steps;
            resume_inplace_ns.push(dt);
            all_samples_ns.push(dt);

            let cap_t0 = Instant::now();
            snap = sb.snapshot().context("re-capture 1-vCPU snapshot")?;
            capture_ns.push(cap_t0.elapsed().as_nanos() as u64);
        } else {
            // Drop `sb` before booting a cold restored VM so macOS HVF keeps 1 VM/process.
            drop(sb);
            let t0 = Instant::now();
            sb = SandboxBuilder::from_snapshot(snap.clone())
                .echo_output(false)
                .boot()
                .context("cold 1-vCPU from_snapshot boot")?;
            let kvm_pre = KvmHardwareStats::capture_current_process();
            let (raw, steps) = drive_guest_call(&mut sb, "idle_noop", "1").await?;
            let dt = t0.elapsed().as_nanos() as u64;
            kvm_accum.add_assign(KvmHardwareStats::capture_current_process().delta_since(kvm_pre));
            let reply = GuestReply::parse(&raw)?;
            reply.verify_invariants(1, false)?;
            step_turns += steps;
            restore_cold_ns.push(dt);
            all_samples_ns.push(dt);
        }
    }

    let batch_wall_s = batch_t0.elapsed().as_secs_f64().max(1e-9);
    let cpu_after = ProcessCpuSample::capture();
    let wall_latency = LatencyStats::from_nanos(&all_samples_ns);

    Ok(vec![BenchmarkCell {
        suite: "snapshot-restore".to_owned(),
        vcpus: 1,
        iterations: cfg.iterations,
        wall_latency,
        guest_mean_ms: wall_latency.mean_ms,
        throughput_value: (cfg.iterations as f64) / batch_wall_s,
        throughput_unit: "restores/s".to_owned(),
        bandwidth_mib_s: 0.0,
        scaling_vs_1vcpu: Some(1.0),
        digest_hex: format!("0x{:016x}", warm_reply.digest),
        observed_cpu_mask_hex: "0x1".to_owned(),
        eio_errors: 0,
        skew_max_cpu_pct: None,
        process_cpu: cpu_after.delta_since(cpu_before, batch_wall_s * 1_000.0, 1),
        host_steps: HostStepMetrics {
            calls_dispatched: cfg.iterations as u64,
            step_turns,
            host_callbacks: 0,
        },
        kvm_exits: kvm_accum,
        smp_port_stats: None,
        lifecycle: Some(LifecycleTelemetry {
            startup_ms,
            capture_ms: Some(LatencyStats::from_nanos(&capture_ns)),
            resume_inplace_ms: (!resume_inplace_ns.is_empty())
                .then(|| LatencyStats::from_nanos(&resume_inplace_ns)),
            restore_cold_ms: (!restore_cold_ns.is_empty())
                .then(|| LatencyStats::from_nanos(&restore_cold_ns)),
            move_inplace_ms: None,
            serialized_sizes: None,
        }),
    }])
}

/// Decode a 48-byte `CPUID` (`0x8000_0002..=0x8000_0004`) processor brand string.
pub fn decode_cpuid_brand_bytes(raw: &[u8; 48]) -> Option<String> {
    let end = raw.iter().position(|&b| b == 0).unwrap_or(raw.len());
    let text = std::str::from_utf8(&raw[..end]).ok()?.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

#[cfg(all(target_arch = "x86_64", any(windows, target_os = "linux")))]
fn x86_64_cpuid_brand_string() -> Option<String> {
    let max_ext = core::arch::x86_64::__cpuid(0x8000_0000).eax;
    if max_ext < 0x8000_0004 {
        return None;
    }
    let mut raw = [0u8; 48];
    for (idx, leaf) in (0x8000_0002u32..=0x8000_0004).enumerate() {
        let r = core::arch::x86_64::__cpuid(leaf);
        let base = idx * 16;
        raw[base..base + 4].copy_from_slice(&r.eax.to_le_bytes());
        raw[base + 4..base + 8].copy_from_slice(&r.ebx.to_le_bytes());
        raw[base + 8..base + 12].copy_from_slice(&r.ecx.to_le_bytes());
        raw[base + 12..base + 16].copy_from_slice(&r.edx.to_le_bytes());
    }
    decode_cpuid_brand_bytes(&raw)
}

#[cfg(all(not(target_arch = "x86_64"), any(windows, target_os = "linux")))]
fn x86_64_cpuid_brand_string() -> Option<String> {
    None
}

#[cfg(windows)]
fn windows_os_release() -> Option<String> {
    #[repr(C)]
    struct RtlOsVersionInfoW {
        dw_os_version_info_size: u32,
        dw_major_version: u32,
        dw_minor_version: u32,
        dw_build_number: u32,
        dw_platform_id: u32,
        sz_csd_version: [u16; 128],
    }

    #[link(name = "ntdll")]
    unsafe extern "system" {
        fn RtlGetVersion(lp_version_information: *mut RtlOsVersionInfoW) -> i32;
    }

    let mut info = RtlOsVersionInfoW {
        dw_os_version_info_size: core::mem::size_of::<RtlOsVersionInfoW>() as u32,
        dw_major_version: 0,
        dw_minor_version: 0,
        dw_build_number: 0,
        dw_platform_id: 0,
        sz_csd_version: [0u16; 128],
    };
    let status = unsafe { RtlGetVersion(&raw mut info) };
    if status == 0 && info.dw_major_version > 0 {
        Some(format!(
            "Windows {}.{}.{}",
            info.dw_major_version, info.dw_minor_version, info.dw_build_number
        ))
    } else {
        None
    }
}

#[cfg(target_os = "macos")]
fn macos_sysctl_string(name: &std::ffi::CStr) -> Option<String> {
    let mut len: libc::size_t = 0;
    let rc = unsafe {
        libc::sysctlbyname(
            name.as_ptr(),
            std::ptr::null_mut(),
            &mut len,
            std::ptr::null_mut(),
            0,
        )
    };
    if rc != 0 || len == 0 || len > 1024 {
        return None;
    }
    let mut buf = vec![0u8; len];
    let rc2 = unsafe {
        libc::sysctlbyname(
            name.as_ptr(),
            buf.as_mut_ptr().cast::<libc::c_void>(),
            &mut len,
            std::ptr::null_mut(),
            0,
        )
    };
    if rc2 != 0 {
        return None;
    }
    buf.truncate(len);
    if let Some(nul) = buf.iter().position(|&b| b == 0) {
        buf.truncate(nul);
    }
    let s = String::from_utf8(buf).ok()?.trim().to_owned();
    (!s.is_empty()).then_some(s)
}

fn detect_host_identity() -> (String, String, String) {
    #[cfg(target_os = "macos")]
    {
        let kernel = macos_sysctl_string(c"kern.osrelease")
            .map(|r| format!("Darwin {r}"))
            .unwrap_or_else(|| std::env::consts::OS.to_owned());
        let cpu = macos_sysctl_string(c"machdep.cpu.brand_string")
            .unwrap_or_else(|| std::env::consts::ARCH.to_owned());
        (std::env::consts::OS.to_owned(), kernel, cpu)
    }

    #[cfg(windows)]
    {
        let kernel = windows_os_release().unwrap_or_else(|| std::env::consts::OS.to_owned());
        let cpu = x86_64_cpuid_brand_string()
            .or_else(|| {
                std::env::var("PROCESSOR_IDENTIFIER")
                    .ok()
                    .map(|s| s.trim().to_owned())
                    .filter(|s| !s.is_empty())
            })
            .unwrap_or_else(|| std::env::consts::ARCH.to_owned());
        ("windows (whp)".to_owned(), kernel, cpu)
    }

    #[cfg(target_os = "linux")]
    {
        let host_os = match active_linux_hypervisor() {
            LinuxHypervisorBackend::Kvm => "linux (kvm)".to_owned(),
            LinuxHypervisorBackend::Mshv => "linux (mshv)".to_owned(),
        };
        let kernel = std::fs::read_to_string("/proc/sys/kernel/osrelease")
            .map(|s| s.trim().to_owned())
            .unwrap_or_else(|_| std::env::consts::OS.to_owned());
        let cpu = std::fs::read_to_string("/proc/cpuinfo")
            .ok()
            .and_then(|info| {
                info.lines()
                    .find(|l| l.starts_with("model name"))
                    .and_then(|l| l.split_once(':'))
                    .map(|(_, v)| v.trim().to_owned())
            })
            .or_else(x86_64_cpuid_brand_string)
            .unwrap_or_else(|| std::env::consts::ARCH.to_owned());

        (host_os, kernel, cpu)
    }

    #[cfg(not(any(target_os = "macos", windows, target_os = "linux")))]
    {
        (
            std::env::consts::OS.to_owned(),
            std::env::consts::OS.to_owned(),
            std::env::consts::ARCH.to_owned(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cpio::scan_newc_entries;

    #[test]
    fn embedded_guest_elf_packs_into_valid_showcase_initrd() {
        assert!(EMBEDDED_SHOWCASE_GUEST_ELF.starts_with(b"\x7fELF"));
        let e_machine = u16::from_le_bytes([
            EMBEDDED_SHOWCASE_GUEST_ELF[18],
            EMBEDDED_SHOWCASE_GUEST_ELF[19],
        ]);
        if cfg!(target_arch = "aarch64") {
            assert_eq!(e_machine, 183, "expected EM_AARCH64 (183) guest ELF");
        } else {
            assert_eq!(e_machine, 62, "expected EM_X86_64 (62) guest ELF");
        }
        let initrd =
            pack_showcase_initrd(EMBEDDED_SHOWCASE_GUEST_ELF).expect("pack embedded guest");
        let entries = scan_newc_entries(&initrd).expect("scan initrd");
        assert!(
            entries
                .iter()
                .any(|e| e.name == "usr/local/bin/smp_showcase_guest" && e.data_len > 1024)
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn macos_host_identity_queries_darwin_release_and_cpu_brand() {
        let (host_os, kernel, cpu) = detect_host_identity();
        assert_eq!(host_os, "macos");
        assert!(
            kernel.starts_with("Darwin "),
            "unexpected kernel={kernel:?}"
        );
        assert!(
            !cpu.is_empty() && cpu != "aarch64",
            "unexpected cpu={cpu:?}"
        );
    }

    #[test]
    fn classifies_linux_kvm_vs_mshv_and_decodes_cpuid_brand() {
        assert_eq!(
            classify_linux_hypervisor(true, false, false),
            LinuxHypervisorBackend::Kvm
        );
        assert_eq!(
            classify_linux_hypervisor(true, false, true),
            LinuxHypervisorBackend::Kvm
        );
        assert_eq!(
            classify_linux_hypervisor(false, true, true),
            LinuxHypervisorBackend::Mshv
        );
        assert_eq!(
            classify_linux_hypervisor(false, true, false),
            LinuxHypervisorBackend::Mshv
        );
        assert_eq!(
            classify_linux_hypervisor(false, false, true),
            LinuxHypervisorBackend::Mshv
        );
        assert_eq!(
            classify_linux_hypervisor(false, false, false),
            LinuxHypervisorBackend::Kvm
        );

        let mut raw = [0u8; 48];
        let sample = b"  INTEL(R) XEON(R) PLATINUM 8573C  ";
        raw[..sample.len()].copy_from_slice(sample);
        assert_eq!(
            decode_cpuid_brand_bytes(&raw).as_deref(),
            Some("INTEL(R) XEON(R) PLATINUM 8573C")
        );
        assert_eq!(decode_cpuid_brand_bytes(&[0u8; 48]), None);
    }

    #[test]
    fn parses_guest_reply_and_enforces_invariants() {
        let raw = "ok cmd=compute_skewed vcpus=4 ns=12500000 cycles=37500000 ops=9800000 bytes=2490368 eio=0 digest=0x1122334455667788 cpus=0xf max_cpu_pct=84\n";
        let r = GuestReply::parse(raw).expect("parse reply");
        assert_eq!(r.cmd, "compute_skewed");
        assert_eq!(r.vcpus, 4);
        assert_eq!(r.digest, 0x1122_3344_5566_7788);
        assert_eq!(r.cpus_mask, 0xf);
        assert_eq!(r.max_cpu_pct, Some(84));
        r.verify_invariants(4, true).expect("valid 4-vCPU reply");

        let bad_eio = GuestReply {
            eio: 1,
            ..r.clone()
        };
        assert!(bad_eio.verify_invariants(4, true).is_err());

        let single_cpu = GuestReply {
            cpus_mask: 0x1,
            ..r
        };
        assert!(single_cpu.verify_invariants(4, true).is_err());
    }

    #[test]
    fn parses_cpu_lists_and_rejects_out_of_range_counts() {
        assert_eq!(parse_cpu_list("1,2,4,8").unwrap(), vec![1, 2, 4, 8]);
        assert_eq!(parse_cpu_list(" 2, 4 , 2 ").unwrap(), vec![2, 4]);
        assert!(parse_cpu_list("").is_err());
        assert!(parse_cpu_list("0,2").is_err());
        assert!(parse_cpu_list("2,16").is_err());
    }

    #[test]
    fn parses_comma_separated_suite_selectors() {
        assert_eq!(
            SuiteSelector::parse_list("idle-step,skew").unwrap(),
            vec![SuiteSelector::IdleStep, SuiteSelector::Skew]
        );
        assert_eq!(
            SuiteSelector::parse_list("pipeline-exec,pipeline-pipe,pipeline").unwrap(),
            vec![
                SuiteSelector::PipelineExec,
                SuiteSelector::PipelinePipe,
                SuiteSelector::Pipeline,
            ]
        );
        assert_eq!(
            SuiteSelector::parse_list("mem,futex,net-tcp,net-tcp-pingpong,snapshot-restore")
                .unwrap(),
            vec![
                SuiteSelector::Mem,
                SuiteSelector::Futex,
                SuiteSelector::NetTcp,
                SuiteSelector::NetTcpPingpong,
                SuiteSelector::SnapshotRestore,
            ]
        );
        assert_eq!(
            SuiteSelector::parse_list("all").unwrap(),
            vec![SuiteSelector::All]
        );
        assert!(SuiteSelector::parse_list("").is_err());
    }
}
