// SPDX-License-Identifier: Apache-2.0

//! Zero-intrusion Linux KVM hardware-exit telemetry (`/proc/self/fd` + `KVM_GET_STATS_FD`),
//! cross-platform host process CPU & RSS accounting (`getrusage` on Unix; `GetProcessTimes` +
//! `K32GetProcessMemoryInfo` on Windows), latency distribution summaries, and
//! `PausedMachine` sparse serialization size metrics.

use std::collections::BTreeMap;

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

/// Linux `_IO(KVMIO, 0xce)` (`0xaece`) returning an anonymous binary stats fd
/// for an open `kvm-vm` or `kvm-vcpu` descriptor.
pub const KVM_GET_STATS_FD: libc::c_ulong = 0xaece;

const KVM_STATS_HEADER_LEN: usize = 24;
const KVM_STATS_DESC_FIXED_LEN: usize = 16;
const KVM_STATS_TYPE_MASK: u32 = 0x0000_000f;
const KVM_STATS_TYPE_CUMULATIVE: u32 = 0x0;

/// Distribution summary (in milliseconds) across benchmark iterations.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct LatencyStats {
    pub samples: usize,
    pub min_ms: f64,
    pub p50_ms: f64,
    pub p95_ms: f64,
    pub p99_ms: f64,
    pub max_ms: f64,
    pub mean_ms: f64,
}

impl LatencyStats {
    /// Compute min/p50/p95/p99/max/mean from nanosecond samples.
    pub fn from_nanos(samples_ns: &[u64]) -> Self {
        if samples_ns.is_empty() {
            return Self::default();
        }
        let mut sorted = samples_ns.to_vec();
        sorted.sort_unstable();
        let n = sorted.len();
        let sum_ns: u128 = sorted.iter().map(|&v| u128::from(v)).sum();
        let to_ms = |ns: u64| (ns as f64) / 1_000_000.0;
        Self {
            samples: n,
            min_ms: to_ms(sorted[0]),
            p50_ms: to_ms(percentile_sorted(&sorted, 50)),
            p95_ms: to_ms(percentile_sorted(&sorted, 95)),
            p99_ms: to_ms(percentile_sorted(&sorted, 99)),
            max_ms: to_ms(sorted[n - 1]),
            mean_ms: (sum_ns as f64) / (n as f64) / 1_000_000.0,
        }
    }
}

fn percentile_sorted(sorted: &[u64], pct: usize) -> u64 {
    debug_assert!(!sorted.is_empty());
    let n = sorted.len();
    // Nearest-rank index: ceil(pct / 100 * n) - 1, clamped to 0..n-1.
    let rank = (pct * n).div_ceil(100).saturating_sub(1);
    sorted[rank.min(n - 1)]
}

/// Convert a Win32 `FILETIME` (`100 ns` ticks split across `low` and `high`) to milliseconds.
#[inline]
pub fn filetime_100ns_to_ms(low: u32, high: u32) -> f64 {
    let ticks_100ns = (u64::from(high) << 32) | u64::from(low);
    (ticks_100ns as f64) / 10_000.0
}

#[cfg(windows)]
mod win32_proc {
    use core::ffi::c_void;

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    pub(super) struct FileTime {
        pub dw_low_date_time: u32,
        pub dw_high_date_time: u32,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    pub(super) struct ProcessMemoryCounters {
        pub cb: u32,
        pub page_fault_count: u32,
        pub peak_working_set_size: usize,
        pub working_set_size: usize,
        pub quota_peak_paged_pool_usage: usize,
        pub quota_paged_pool_usage: usize,
        pub quota_peak_non_paged_pool_usage: usize,
        pub quota_non_paged_pool_usage: usize,
        pub pagefile_usage: usize,
        pub peak_pagefile_usage: usize,
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        pub(super) fn GetCurrentProcess() -> *mut c_void;
        pub(super) fn GetProcessTimes(
            h_process: *mut c_void,
            lp_creation_time: *mut FileTime,
            lp_exit_time: *mut FileTime,
            lp_kernel_time: *mut FileTime,
            lp_user_time: *mut FileTime,
        ) -> i32;
        pub(super) fn K32GetProcessMemoryInfo(
            process: *mut c_void,
            ppsmem_counters: *mut ProcessMemoryCounters,
            cb: u32,
        ) -> i32;
    }
}

/// Snapshot of host process CPU and peak resident memory usage.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct ProcessCpuSample {
    pub user_cpu_ms: f64,
    pub sys_cpu_ms: f64,
    pub max_rss_kb: u64,
}

impl ProcessCpuSample {
    /// Sample current process user CPU, kernel CPU, and peak resident set size.
    pub fn capture() -> Self {
        #[cfg(unix)]
        {
            let mut ru = unsafe { std::mem::zeroed::<libc::rusage>() };
            let rc = unsafe { libc::getrusage(libc::RUSAGE_SELF, &mut ru) };
            if rc == 0 {
                let user_cpu_ms =
                    (ru.ru_utime.tv_sec as f64) * 1_000.0 + (ru.ru_utime.tv_usec as f64) / 1_000.0;
                let sys_cpu_ms =
                    (ru.ru_stime.tv_sec as f64) * 1_000.0 + (ru.ru_stime.tv_usec as f64) / 1_000.0;
                // macOS reports `ru_maxrss` in bytes; Linux reports KiB.
                #[cfg(target_os = "macos")]
                let max_rss_kb = (ru.ru_maxrss.max(0) as u64) / 1024;
                #[cfg(not(target_os = "macos"))]
                let max_rss_kb = ru.ru_maxrss.max(0) as u64;
                return Self {
                    user_cpu_ms,
                    sys_cpu_ms,
                    max_rss_kb,
                };
            }
        }
        #[cfg(windows)]
        {
            let proc_handle = unsafe { win32_proc::GetCurrentProcess() };
            let mut creation = win32_proc::FileTime::default();
            let mut exit = win32_proc::FileTime::default();
            let mut kernel = win32_proc::FileTime::default();
            let mut user = win32_proc::FileTime::default();
            let times_ok = unsafe {
                win32_proc::GetProcessTimes(
                    proc_handle,
                    &raw mut creation,
                    &raw mut exit,
                    &raw mut kernel,
                    &raw mut user,
                )
            };

            let mut mem = win32_proc::ProcessMemoryCounters {
                cb: core::mem::size_of::<win32_proc::ProcessMemoryCounters>() as u32,
                ..Default::default()
            };
            let mem_ok =
                unsafe { win32_proc::K32GetProcessMemoryInfo(proc_handle, &raw mut mem, mem.cb) };

            if times_ok != 0 || mem_ok != 0 {
                return Self {
                    user_cpu_ms: if times_ok != 0 {
                        filetime_100ns_to_ms(user.dw_low_date_time, user.dw_high_date_time)
                    } else {
                        0.0
                    },
                    sys_cpu_ms: if times_ok != 0 {
                        filetime_100ns_to_ms(kernel.dw_low_date_time, kernel.dw_high_date_time)
                    } else {
                        0.0
                    },
                    max_rss_kb: if mem_ok != 0 {
                        (mem.peak_working_set_size as u64) / 1024
                    } else {
                        0
                    },
                };
            }
        }
        Self::default()
    }

    pub fn delta_since(self, earlier: Self, wall_ms: f64, vcpus: u32) -> ProcessCpuMetrics {
        let user_cpu_ms = (self.user_cpu_ms - earlier.user_cpu_ms).max(0.0);
        let sys_cpu_ms = (self.sys_cpu_ms - earlier.sys_cpu_ms).max(0.0);
        let total_cpu_ms = user_cpu_ms + sys_cpu_ms;
        let cpu_pct_of_wall = if wall_ms > 0.0 {
            (total_cpu_ms / wall_ms) * 100.0
        } else {
            0.0
        };
        let cpu_pct_per_vcpu = cpu_pct_of_wall / (vcpus.max(1) as f64);
        ProcessCpuMetrics {
            user_cpu_ms,
            sys_cpu_ms,
            total_cpu_ms,
            cpu_pct_of_wall,
            cpu_pct_per_vcpu,
            max_rss_kb: self.max_rss_kb,
        }
    }
}

/// Host process CPU usage metrics recorded separately from wall-clock latency.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct ProcessCpuMetrics {
    pub user_cpu_ms: f64,
    pub sys_cpu_ms: f64,
    pub total_cpu_ms: f64,
    /// Aggregate host CPU utilization (`100% * total_cpu_ms / wall_ms`; up to `N * 100%` on `N` vCPUs).
    pub cpu_pct_of_wall: f64,
    /// Per-vCPU host CPU utilization (`cpu_pct_of_wall / vcpus`).
    pub cpu_pct_per_vcpu: f64,
    pub max_rss_kb: u64,
}

/// Hardware KVM exit and MMU/IRQ counters read via `KVM_GET_STATS_FD` (`0xaece`).
/// Kept strictly separate from host-side `AppSandbox::step` and callback counts.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct KvmHardwareStats {
    pub available: bool,
    pub vm_fds: u32,
    pub vcpu_fds: u32,
    pub exits: u64,
    pub io_exits: u64,
    pub mmio_exits: u64,
    pub irq_exits: u64,
    pub signal_exits: u64,
    pub tlb_flush: u64,
    pub halt_exits: u64,
    pub irq_injections: u64,
    pub pf_fixed: u64,
    pub remote_tlb_flush: u64,
}

impl KvmHardwareStats {
    /// Subtract an earlier snapshot taken on the same live KVM VM/vCPU descriptors.
    pub fn delta_since(self, earlier: Self) -> Self {
        if !self.available {
            return Self::default();
        }
        Self {
            available: true,
            vm_fds: self.vm_fds,
            vcpu_fds: self.vcpu_fds,
            exits: self.exits.saturating_sub(earlier.exits),
            io_exits: self.io_exits.saturating_sub(earlier.io_exits),
            mmio_exits: self.mmio_exits.saturating_sub(earlier.mmio_exits),
            irq_exits: self.irq_exits.saturating_sub(earlier.irq_exits),
            signal_exits: self.signal_exits.saturating_sub(earlier.signal_exits),
            tlb_flush: self.tlb_flush.saturating_sub(earlier.tlb_flush),
            halt_exits: self.halt_exits.saturating_sub(earlier.halt_exits),
            irq_injections: self.irq_injections.saturating_sub(earlier.irq_injections),
            pf_fixed: self.pf_fixed.saturating_sub(earlier.pf_fixed),
            remote_tlb_flush: self
                .remote_tlb_flush
                .saturating_sub(earlier.remote_tlb_flush),
        }
    }

    /// Accumulate deltas across multiple benchmark iterations or recreated VMs.
    pub fn add_assign(&mut self, rhs: Self) {
        self.available |= rhs.available;
        self.vm_fds = self.vm_fds.max(rhs.vm_fds);
        self.vcpu_fds = self.vcpu_fds.max(rhs.vcpu_fds);
        self.exits = self.exits.saturating_add(rhs.exits);
        self.io_exits = self.io_exits.saturating_add(rhs.io_exits);
        self.mmio_exits = self.mmio_exits.saturating_add(rhs.mmio_exits);
        self.irq_exits = self.irq_exits.saturating_add(rhs.irq_exits);
        self.signal_exits = self.signal_exits.saturating_add(rhs.signal_exits);
        self.tlb_flush = self.tlb_flush.saturating_add(rhs.tlb_flush);
        self.halt_exits = self.halt_exits.saturating_add(rhs.halt_exits);
        self.irq_injections = self.irq_injections.saturating_add(rhs.irq_injections);
        self.pf_fixed = self.pf_fixed.saturating_add(rhs.pf_fixed);
        self.remote_tlb_flush = self.remote_tlb_flush.saturating_add(rhs.remote_tlb_flush);
    }

    /// Fold parsed KVM stat counter entries into this hardware exit summary.
    pub fn accumulate_map(&mut self, map: &BTreeMap<String, u64>) {
        let get = |k: &str| map.get(k).copied().unwrap_or(0);
        self.exits = self.exits.saturating_add(get("exits"));
        self.io_exits = self.io_exits.saturating_add(get("io_exits"));
        self.mmio_exits = self.mmio_exits.saturating_add(get("mmio_exits"));
        self.irq_exits = self.irq_exits.saturating_add(get("irq_exits"));
        self.signal_exits = self.signal_exits.saturating_add(get("signal_exits"));
        self.tlb_flush = self.tlb_flush.saturating_add(get("tlb_flush"));
        self.halt_exits = self.halt_exits.saturating_add(get("halt_exits"));
        self.irq_injections = self.irq_injections.saturating_add(get("irq_injections"));
        self.pf_fixed = self.pf_fixed.saturating_add(get("pf_fixed"));
        self.remote_tlb_flush = self
            .remote_tlb_flush
            .saturating_add(get("remote_tlb_flush"));
    }

    /// Inspect `/proc/self/fd` for open `anon_inode:kvm-vm` and `anon_inode:kvm-vcpu*`
    /// descriptors and read their kernel binary stats schemas via `KVM_GET_STATS_FD`.
    pub fn capture_current_process() -> Self {
        #[cfg(target_os = "linux")]
        {
            capture_linux_kvm_stats().unwrap_or_default()
        }
        #[cfg(not(target_os = "linux"))]
        {
            Self::default()
        }
    }
}

/// Host-side driving counters tracked separately from KVM hardware exits.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostStepMetrics {
    pub calls_dispatched: u64,
    pub step_turns: u64,
    pub host_callbacks: u64,
}

/// Per-port Hyperlight SMP exit, MSI/SGI, IPI-coalescing, and dormant-AP counters
/// read from `AppSandbox::smp_exit_stats()` outside timed intervals.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SmpPortStats {
    pub host_calls: u64,
    pub vm_exits: u64,
    pub virtq_notify_exits: u64,
    pub halt_exits: u64,
    pub start_vcpu_exits: u64,
    pub send_ipi_exits: u64,
    pub park_vcpu_exits: u64,
    pub kick_eintr_exits: u64,
    pub scalar_out_retirements: u64,
    pub signal_msis: u64,
    pub coalesced_ipis: u64,
    pub dormant_ap_epochs: u64,
}

impl From<hyperlight_unikraft::KvmSmpExitStats> for SmpPortStats {
    fn from(s: hyperlight_unikraft::KvmSmpExitStats) -> Self {
        Self {
            host_calls: s.host_calls,
            vm_exits: s.vm_exits,
            virtq_notify_exits: s.virtq_notify_exits,
            halt_exits: s.halt_exits,
            start_vcpu_exits: s.start_vcpu_exits,
            send_ipi_exits: s.send_ipi_exits,
            park_vcpu_exits: s.park_vcpu_exits,
            kick_eintr_exits: s.kick_eintr_exits,
            scalar_out_retirements: s.scalar_out_retirements,
            signal_msis: s.signal_msis,
            coalesced_ipis: s.coalesced_ipis,
            dormant_ap_epochs: s.dormant_ap_epochs,
        }
    }
}

impl SmpPortStats {
    pub fn delta_since(self, earlier: Self) -> Self {
        Self {
            host_calls: self.host_calls.saturating_sub(earlier.host_calls),
            vm_exits: self.vm_exits.saturating_sub(earlier.vm_exits),
            virtq_notify_exits: self
                .virtq_notify_exits
                .saturating_sub(earlier.virtq_notify_exits),
            halt_exits: self.halt_exits.saturating_sub(earlier.halt_exits),
            start_vcpu_exits: self
                .start_vcpu_exits
                .saturating_sub(earlier.start_vcpu_exits),
            send_ipi_exits: self.send_ipi_exits.saturating_sub(earlier.send_ipi_exits),
            park_vcpu_exits: self.park_vcpu_exits.saturating_sub(earlier.park_vcpu_exits),
            kick_eintr_exits: self
                .kick_eintr_exits
                .saturating_sub(earlier.kick_eintr_exits),
            scalar_out_retirements: self
                .scalar_out_retirements
                .saturating_sub(earlier.scalar_out_retirements),
            signal_msis: self.signal_msis.saturating_sub(earlier.signal_msis),
            coalesced_ipis: self.coalesced_ipis.saturating_sub(earlier.coalesced_ipis),
            dormant_ap_epochs: self
                .dormant_ap_epochs
                .saturating_sub(earlier.dormant_ap_epochs),
        }
    }

    pub fn add_assign(&mut self, rhs: Self) {
        self.host_calls = self.host_calls.saturating_add(rhs.host_calls);
        self.vm_exits = self.vm_exits.saturating_add(rhs.vm_exits);
        self.virtq_notify_exits = self
            .virtq_notify_exits
            .saturating_add(rhs.virtq_notify_exits);
        self.halt_exits = self.halt_exits.saturating_add(rhs.halt_exits);
        self.start_vcpu_exits = self.start_vcpu_exits.saturating_add(rhs.start_vcpu_exits);
        self.send_ipi_exits = self.send_ipi_exits.saturating_add(rhs.send_ipi_exits);
        self.park_vcpu_exits = self.park_vcpu_exits.saturating_add(rhs.park_vcpu_exits);
        self.kick_eintr_exits = self.kick_eintr_exits.saturating_add(rhs.kick_eintr_exits);
        self.scalar_out_retirements = self
            .scalar_out_retirements
            .saturating_add(rhs.scalar_out_retirements);
        self.signal_msis = self.signal_msis.saturating_add(rhs.signal_msis);
        self.coalesced_ipis = self.coalesced_ipis.saturating_add(rhs.coalesced_ipis);
        self.dormant_ap_epochs = self.dormant_ap_epochs.saturating_add(rhs.dormant_ap_epochs);
    }
}

/// `PausedMachine::serialized_byte_sizes()` breakdown and compression ratio vs dense RAM.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct PausedSizeMetrics {
    pub meta_bytes: usize,
    pub sparse_image_bytes: usize,
    pub sparse_scratch_bytes: usize,
    pub total_bytes: usize,
    pub dense_ram_bytes: usize,
    /// `dense_ram_bytes / total_bytes` (`> 1.0` means sparse representation is smaller).
    pub compression_ratio: f64,
    /// Percentage of dense guest RAM elided (`100 * (1 - total / dense)`).
    pub savings_pct: f64,
}

impl PausedSizeMetrics {
    pub fn from_tuple(
        (meta_bytes, sparse_image_bytes, sparse_scratch_bytes): (usize, usize, usize),
        scratch_mb: usize,
    ) -> Self {
        let total_bytes = meta_bytes
            .saturating_add(sparse_image_bytes)
            .saturating_add(sparse_scratch_bytes);
        let dense_ram_bytes = scratch_mb.saturating_mul(1024 * 1024);
        let compression_ratio = if total_bytes > 0 {
            (dense_ram_bytes as f64) / (total_bytes as f64)
        } else {
            0.0
        };
        let savings_pct = if dense_ram_bytes > 0 && total_bytes <= dense_ram_bytes {
            (1.0 - (total_bytes as f64) / (dense_ram_bytes as f64)) * 100.0
        } else {
            0.0
        };
        Self {
            meta_bytes,
            sparse_image_bytes,
            sparse_scratch_bytes,
            total_bytes,
            dense_ram_bytes,
            compression_ratio,
            savings_pct,
        }
    }
}

/// Separate phase breakdown for `PausedMachine` live moves and CPIO cold boots.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct LifecycleTelemetry {
    pub startup_ms: f64,
    pub capture_ms: Option<LatencyStats>,
    pub resume_inplace_ms: Option<LatencyStats>,
    pub restore_cold_ms: Option<LatencyStats>,
    pub move_inplace_ms: Option<LatencyStats>,
    pub serialized_sizes: Option<PausedSizeMetrics>,
}

/// Parsed Linux `struct kvm_stats_header`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KvmStatsHeader {
    pub flags: u32,
    pub name_size: u32,
    pub num_desc: u32,
    pub id_offset: u32,
    pub desc_offset: u32,
    pub data_offset: u32,
}

impl KvmStatsHeader {
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        if bytes.len() < KVM_STATS_HEADER_LEN {
            bail!(
                "kvm_stats_header requires {KVM_STATS_HEADER_LEN} bytes, got {}",
                bytes.len()
            );
        }
        let u32_at = |off: usize| -> u32 {
            u32::from_ne_bytes([bytes[off], bytes[off + 1], bytes[off + 2], bytes[off + 3]])
        };
        let hdr = Self {
            flags: u32_at(0),
            name_size: u32_at(4),
            num_desc: u32_at(8),
            id_offset: u32_at(12),
            desc_offset: u32_at(16),
            data_offset: u32_at(20),
        };
        if hdr.name_size == 0 || hdr.name_size > 256 {
            bail!("invalid kvm_stats_header.name_size={}", hdr.name_size);
        }
        if hdr.num_desc > 4096 {
            bail!("excessive kvm_stats_header.num_desc={}", hdr.num_desc);
        }
        Ok(hdr)
    }

    pub const fn desc_stride(self) -> usize {
        KVM_STATS_DESC_FIXED_LEN + (self.name_size as usize)
    }

    pub const fn desc_total_bytes(self) -> usize {
        (self.num_desc as usize) * self.desc_stride()
    }
}

/// Parse `kvm_stats_desc` entries and their corresponding `u64` values from `data_bytes`.
pub fn parse_kvm_stats_regions(
    hdr: KvmStatsHeader,
    desc_bytes: &[u8],
    data_bytes: &[u8],
) -> Result<BTreeMap<String, u64>> {
    let stride = hdr.desc_stride();
    let needed_desc = hdr.desc_total_bytes();
    if desc_bytes.len() < needed_desc {
        bail!(
            "kvm_stats_desc truncated: need {needed_desc} bytes, got {}",
            desc_bytes.len()
        );
    }

    let mut out = BTreeMap::new();
    for idx in 0..(hdr.num_desc as usize) {
        let base = idx * stride;
        let d = &desc_bytes[base..base + stride];
        let flags = u32::from_ne_bytes([d[0], d[1], d[2], d[3]]);
        let _exponent = i16::from_ne_bytes([d[4], d[5]]);
        let size_u64s = u16::from_ne_bytes([d[6], d[7]]) as usize;
        let byte_offset = u32::from_ne_bytes([d[8], d[9], d[10], d[11]]) as usize;
        let _bucket_size = u32::from_ne_bytes([d[12], d[13], d[14], d[15]]);

        let raw_name = &d[KVM_STATS_DESC_FIXED_LEN..stride];
        let nul_pos = raw_name
            .iter()
            .position(|&b| b == 0)
            .unwrap_or(raw_name.len());
        let name = std::str::from_utf8(&raw_name[..nul_pos])
            .context("non-UTF8 kvm_stats_desc name")?
            .to_owned();
        if name.is_empty() || size_u64s == 0 {
            continue;
        }

        let val_bytes = size_u64s
            .checked_mul(8)
            .context("kvm_stats_desc value byte length overflow")?;
        let end = byte_offset
            .checked_add(val_bytes)
            .context("kvm_stats_desc data offset overflow")?;
        if end > data_bytes.len() {
            bail!(
                "kvm_stats data out of range for {name:?}: {end} > {}",
                data_bytes.len()
            );
        }

        // Record scalar cumulative/instant/peak counters (and sum cumulative 1-element counters).
        let stat_type = flags & KVM_STATS_TYPE_MASK;
        if size_u64s == 1 || stat_type == KVM_STATS_TYPE_CUMULATIVE {
            let mut sum = 0u64;
            for k in 0..size_u64s {
                let off = byte_offset + k * 8;
                let v = u64::from_ne_bytes([
                    data_bytes[off],
                    data_bytes[off + 1],
                    data_bytes[off + 2],
                    data_bytes[off + 3],
                    data_bytes[off + 4],
                    data_bytes[off + 5],
                    data_bytes[off + 6],
                    data_bytes[off + 7],
                ]);
                sum = sum.saturating_add(v);
            }
            out.insert(name, sum);
        }
    }

    Ok(out)
}

/// Classify a `/proc/self/fd/<n>` symlink target as KVM VM or KVM vCPU.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KvmFdKind {
    Vm,
    Vcpu,
}

pub fn classify_proc_fd_target(link_target: &str) -> Option<KvmFdKind> {
    let base = link_target.rsplit('/').next().unwrap_or(link_target);
    if base == "anon_inode:kvm-vm" || link_target.starts_with("anon_inode:kvm-vm") {
        Some(KvmFdKind::Vm)
    } else if base.starts_with("anon_inode:kvm-vcpu")
        || link_target.starts_with("anon_inode:kvm-vcpu")
    {
        Some(KvmFdKind::Vcpu)
    } else {
        None
    }
}

#[cfg(target_os = "linux")]
struct OwnedRawFd(libc::c_int);

#[cfg(target_os = "linux")]
impl Drop for OwnedRawFd {
    fn drop(&mut self) {
        if self.0 >= 0 {
            unsafe {
                let _ = libc::close(self.0);
            }
        }
    }
}

#[cfg(target_os = "linux")]
fn pread_full(fd: libc::c_int, mut buf: &mut [u8], mut offset: libc::off_t) -> Result<()> {
    while !buf.is_empty() {
        let rc = unsafe {
            libc::pread(
                fd,
                buf.as_mut_ptr().cast::<libc::c_void>(),
                buf.len(),
                offset,
            )
        };
        if rc < 0 {
            let err = std::io::Error::last_os_error();
            if err.kind() == std::io::ErrorKind::Interrupted {
                continue;
            }
            return Err(err).context("pread on KVM stats fd");
        }
        if rc == 0 {
            bail!("unexpected EOF reading KVM stats fd at offset {offset}");
        }
        let n = rc as usize;
        offset += n as libc::off_t;
        buf = &mut buf[n..];
    }
    Ok(())
}

#[cfg(target_os = "linux")]
fn read_stats_from_kvm_fd(kvm_fd: libc::c_int) -> Result<BTreeMap<String, u64>> {
    let stats_fd_raw = unsafe { libc::ioctl(kvm_fd, KVM_GET_STATS_FD as _, 0) };
    if stats_fd_raw < 0 {
        return Err(std::io::Error::last_os_error()).context("ioctl(KVM_GET_STATS_FD)");
    }
    let stats_fd = OwnedRawFd(stats_fd_raw);

    let mut hdr_buf = [0u8; KVM_STATS_HEADER_LEN];
    pread_full(stats_fd.0, &mut hdr_buf, 0)?;
    let hdr = KvmStatsHeader::decode(&hdr_buf)?;

    let mut desc_buf = vec![0u8; hdr.desc_total_bytes()];
    pread_full(stats_fd.0, &mut desc_buf, hdr.desc_offset as libc::off_t)?;

    // Determine exact data byte span needed across all descriptors.
    let stride = hdr.desc_stride();
    let mut max_data_end = 0usize;
    for idx in 0..(hdr.num_desc as usize) {
        let base = idx * stride;
        let d = &desc_buf[base..base + stride];
        let size_u64s = u16::from_ne_bytes([d[6], d[7]]) as usize;
        let byte_offset = u32::from_ne_bytes([d[8], d[9], d[10], d[11]]) as usize;
        let end = byte_offset.saturating_add(size_u64s.saturating_mul(8));
        if end > max_data_end {
            max_data_end = end;
        }
    }

    let mut data_buf = vec![0u8; max_data_end];
    if max_data_end > 0 {
        pread_full(stats_fd.0, &mut data_buf, hdr.data_offset as libc::off_t)?;
    }
    parse_kvm_stats_regions(hdr, &desc_buf, &data_buf)
}

#[cfg(target_os = "linux")]
fn capture_linux_kvm_stats() -> Result<KvmHardwareStats> {
    let mut stats = KvmHardwareStats::default();
    let entries = std::fs::read_dir("/proc/self/fd").context("read_dir(/proc/self/fd)")?;
    for entry in entries.flatten() {
        let Some(fd_str) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        let Ok(fd) = fd_str.parse::<libc::c_int>() else {
            continue;
        };
        let Ok(target) = std::fs::read_link(entry.path()) else {
            continue;
        };
        let target_lossy = target.to_string_lossy();
        let Some(kind) = classify_proc_fd_target(&target_lossy) else {
            continue;
        };
        if let Ok(map) = read_stats_from_kvm_fd(fd) {
            stats.available = true;
            match kind {
                KvmFdKind::Vm => stats.vm_fds += 1,
                KvmFdKind::Vcpu => stats.vcpu_fds += 1,
            }
            stats.accumulate_map(&map);
        }
    }
    Ok(stats)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn encode_synthetic_kvm_stats(
        name_size: usize,
        items: &[(&str, u32, &[u64])],
    ) -> (KvmStatsHeader, Vec<u8>, Vec<u8>) {
        let stride = KVM_STATS_DESC_FIXED_LEN + name_size;
        let desc_offset = 64u32;
        let data_offset = desc_offset + (items.len() * stride) as u32;

        let mut hdr_bytes = [0u8; KVM_STATS_HEADER_LEN];
        hdr_bytes[0..4].copy_from_slice(&0u32.to_ne_bytes());
        hdr_bytes[4..8].copy_from_slice(&(name_size as u32).to_ne_bytes());
        hdr_bytes[8..12].copy_from_slice(&(items.len() as u32).to_ne_bytes());
        hdr_bytes[12..16].copy_from_slice(&24u32.to_ne_bytes());
        hdr_bytes[16..20].copy_from_slice(&desc_offset.to_ne_bytes());
        hdr_bytes[20..24].copy_from_slice(&data_offset.to_ne_bytes());

        let hdr = KvmStatsHeader::decode(&hdr_bytes).expect("decode synthetic header");
        let mut desc_bytes = Vec::with_capacity(items.len() * stride);
        let mut data_bytes = Vec::new();

        for &(name, flags, values) in items {
            let byte_off = data_bytes.len() as u32;
            for &v in values {
                data_bytes.extend_from_slice(&v.to_ne_bytes());
            }
            let mut d = vec![0u8; stride];
            d[0..4].copy_from_slice(&flags.to_ne_bytes());
            d[4..6].copy_from_slice(&0i16.to_ne_bytes());
            d[6..8].copy_from_slice(&(values.len() as u16).to_ne_bytes());
            d[8..12].copy_from_slice(&byte_off.to_ne_bytes());
            d[12..16].copy_from_slice(&0u32.to_ne_bytes());
            let nb = name.as_bytes();
            d[16..16 + nb.len()].copy_from_slice(nb);
            desc_bytes.extend_from_slice(&d);
        }

        (hdr, desc_bytes, data_bytes)
    }

    #[test]
    fn parses_linux_kvm_stats_binary_schema_and_computes_deltas() {
        let (hdr, desc, data) = encode_synthetic_kvm_stats(
            48,
            &[
                ("exits", KVM_STATS_TYPE_CUMULATIVE, &[1_250]),
                ("io_exits", KVM_STATS_TYPE_CUMULATIVE, &[800]),
                ("irq_exits", KVM_STATS_TYPE_CUMULATIVE, &[45]),
                ("signal_exits", KVM_STATS_TYPE_CUMULATIVE, &[12]),
                ("tlb_flush", KVM_STATS_TYPE_CUMULATIVE, &[19]),
                ("halt_exits", KVM_STATS_TYPE_CUMULATIVE, &[310]),
                ("irq_injections", KVM_STATS_TYPE_CUMULATIVE, &[64]),
                ("pf_fixed", KVM_STATS_TYPE_CUMULATIVE, &[512]),
                ("hist_ignore", 0x3, &[1, 2, 3, 4]),
            ],
        );
        let parsed = parse_kvm_stats_regions(hdr, &desc, &data).expect("parse regions");
        assert_eq!(parsed.get("exits"), Some(&1_250));
        assert_eq!(parsed.get("pf_fixed"), Some(&512));
        assert!(!parsed.contains_key("hist_ignore"));

        let mut before = KvmHardwareStats {
            available: true,
            vm_fds: 1,
            vcpu_fds: 4,
            ..Default::default()
        };
        before.accumulate_map(&parsed);

        let mut after = before;
        after.exits += 320;
        after.io_exits += 200;
        after.halt_exits += 100;
        after.tlb_flush += 8;

        let delta = after.delta_since(before);
        assert!(delta.available);
        assert_eq!(delta.exits, 320);
        assert_eq!(delta.io_exits, 200);
        assert_eq!(delta.halt_exits, 100);
        assert_eq!(delta.tlb_flush, 8);
        assert_eq!(delta.pf_fixed, 0);
    }

    #[test]
    fn classifies_anon_inode_kvm_descriptors() {
        assert_eq!(
            classify_proc_fd_target("anon_inode:kvm-vm"),
            Some(KvmFdKind::Vm)
        );
        assert_eq!(
            classify_proc_fd_target("anon_inode:kvm-vcpu:0"),
            Some(KvmFdKind::Vcpu)
        );
        assert_eq!(
            classify_proc_fd_target("anon_inode:kvm-vcpu:7"),
            Some(KvmFdKind::Vcpu)
        );
        assert_eq!(classify_proc_fd_target("anon_inode:[eventfd]"), None);
        assert_eq!(classify_proc_fd_target("/dev/kvm"), None);
    }

    #[test]
    fn latency_percentiles_and_paused_sparse_metrics_are_exact() {
        let ns: Vec<u64> = (1..=100).map(|i| i * 100_000).collect(); // 0.1 ms .. 10.0 ms
        let stats = LatencyStats::from_nanos(&ns);
        assert_eq!(stats.samples, 100);
        assert!((stats.min_ms - 0.1).abs() < 1e-9);
        assert!((stats.p50_ms - 5.0).abs() < 1e-9);
        assert!((stats.p95_ms - 9.5).abs() < 1e-9);
        assert!((stats.p99_ms - 9.9).abs() < 1e-9);
        assert!((stats.max_ms - 10.0).abs() < 1e-9);

        // 24 MiB dense scratch vs ~2.5 MiB sparse PausedMachine token.
        let pm = PausedSizeMetrics::from_tuple((4_096, 393_216, 2_097_152), 24);
        assert_eq!(pm.total_bytes, 2_494_464);
        assert_eq!(pm.dense_ram_bytes, 24 * 1024 * 1024);
        assert!(pm.compression_ratio > 10.0);
        assert!(pm.savings_pct > 90.0);
    }

    #[test]
    fn converts_win32_filetime_100ns_ticks_to_milliseconds() {
        // 10_000 ticks of 100 ns == 1.0 ms; verify 64-bit high/low word composition too.
        assert!((filetime_100ns_to_ms(10_000, 0) - 1.0).abs() < 1e-9);
        assert!((filetime_100ns_to_ms(25_000_000, 0) - 2_500.0).abs() < 1e-9);
        let expected_high_ms = ((1u64 << 32) as f64) / 10_000.0 + 0.5;
        assert!((filetime_100ns_to_ms(5_000, 1) - expected_high_ms).abs() < 1e-6);

        let sample = ProcessCpuSample::capture();
        assert!(sample.max_rss_kb > 0);
    }
}
