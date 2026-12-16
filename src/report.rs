// SPDX-License-Identifier: Apache-2.0

//! Structured JSON/Markdown benchmark report model and `--compare` delta formatter.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use serde::{Deserialize, Serialize};

use crate::telemetry::{
    HostStepMetrics, KvmHardwareStats, LatencyStats, LifecycleTelemetry, ProcessCpuMetrics,
    SmpPortStats,
};

pub const REPORT_SCHEMA_VERSION: u32 = 1;

/// Complete output of a showcase benchmark run.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SuiteReport {
    pub schema_version: u32,
    pub generated_unix_s: u64,
    pub host_os: String,
    pub host_arch: String,
    pub kernel_release: String,
    pub cpu_model: String,
    pub vcpus_tested: Vec<u32>,
    pub cells: Vec<BenchmarkCell>,
}

/// Metrics recorded for one `(suite, vcpus)` benchmark cell.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BenchmarkCell {
    pub suite: String,
    pub vcpus: u32,
    pub iterations: usize,
    pub wall_latency: LatencyStats,
    pub guest_mean_ms: f64,
    pub throughput_value: f64,
    pub throughput_unit: String,
    pub bandwidth_mib_s: f64,
    pub scaling_vs_1vcpu: Option<f64>,
    pub digest_hex: String,
    pub observed_cpu_mask_hex: String,
    pub eio_errors: u64,
    pub skew_max_cpu_pct: Option<u64>,
    pub process_cpu: ProcessCpuMetrics,
    pub host_steps: HostStepMetrics,
    pub kvm_exits: KvmHardwareStats,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub smp_port_stats: Option<SmpPortStats>,
    pub lifecycle: Option<LifecycleTelemetry>,
}

impl SuiteReport {
    /// Populate `scaling_vs_1vcpu` across every suite that includes a `vcpus == 1` baseline cell.
    pub fn compute_scaling_factors(&mut self) {
        let mut base_tp: BTreeMap<String, (u32, f64)> = BTreeMap::new();
        for cell in &self.cells {
            if cell.throughput_value <= 0.0 {
                continue;
            }
            match base_tp.get(&cell.suite) {
                Some(&(prev_v, _)) if prev_v <= cell.vcpus => {}
                _ => {
                    base_tp.insert(cell.suite.clone(), (cell.vcpus, cell.throughput_value));
                }
            }
        }

        for cell in &mut self.cells {
            if let Some(&(base_vcpus, base_val)) = base_tp.get(&cell.suite)
                && base_vcpus == 1
                && base_val > 0.0
            {
                cell.scaling_vs_1vcpu = Some(cell.throughput_value / base_val);
            }
        }
    }
}

/// Render a `SuiteReport` as a concise Unix-style Markdown document.
pub fn format_markdown_report(report: &SuiteReport) -> String {
    let mut out = String::with_capacity(8192);
    let host_lower = report.host_os.to_ascii_lowercase();
    let is_macos = host_lower.starts_with("macos");
    let is_windows = host_lower.starts_with("windows");
    let is_mshv = host_lower.contains("mshv");
    let any_kvm_exits = report.cells.iter().any(|c| c.kvm_exits.available);

    if is_macos {
        let _ = writeln!(out, "# Hyperlight macOS HVF SMP Benchmark Report\n");
    } else if is_windows {
        let _ = writeln!(out, "# Hyperlight Windows WHP SMP Benchmark Report\n");
    } else if is_mshv {
        let _ = writeln!(out, "# Hyperlight Linux MSHV SMP Benchmark Report\n");
    } else {
        let _ = writeln!(out, "# Hyperlight KVM SMP Benchmark Report\n");
    }
    let _ = writeln!(
        out,
        "- **Host:** `{}` / `{}` (`{}`)",
        report.host_os, report.host_arch, report.kernel_release
    );
    let _ = writeln!(out, "- **CPU:** {}", report.cpu_model);
    let _ = writeln!(
        out,
        "- **vCPUs tested:** `{}`\n",
        report
            .vcpus_tested
            .iter()
            .map(u32::to_string)
            .collect::<Vec<_>>()
            .join(", ")
    );

    let _ = writeln!(out, "## Latency, Throughput, and Multi-vCPU Scaling\n");
    let _ = writeln!(
        out,
        "| Suite | vCPUs | Iters | min (ms) | p50 (ms) | p95 (ms) | p99 (ms) | Throughput | MiB/s | Scale vs 1v | CPUs | Digest |"
    );
    let _ = writeln!(
        out,
        "|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---|---|"
    );
    for c in &report.cells {
        let scale = c
            .scaling_vs_1vcpu
            .map(|s| format!("{s:.2}x"))
            .unwrap_or_else(|| "-".to_owned());
        let _ = writeln!(
            out,
            "| `{}` | {} | {} | {:.3} | {:.3} | {:.3} | {:.3} | {:.2} {} | {:.2} | {} | `{}` | `{}` |",
            c.suite,
            c.vcpus,
            c.iterations,
            c.wall_latency.min_ms,
            c.wall_latency.p50_ms,
            c.wall_latency.p95_ms,
            c.wall_latency.p99_ms,
            c.throughput_value,
            c.throughput_unit,
            c.bandwidth_mib_s,
            scale,
            c.observed_cpu_mask_hex,
            c.digest_hex,
        );
    }

    if any_kvm_exits {
        let _ = writeln!(
            out,
            "\n## Host Process CPU vs. KVM Hardware Exits vs. Host Steps\n"
        );
        let _ = writeln!(
            out,
            "| Suite | vCPUs | User+Sys CPU (ms) | CPU % Wall | Host Steps | Host CBs | KVM Exits | IO Exits | Halt Exits | IRQ Exits | Sig Exits | TLB Flush | PF Fixed |"
        );
        let _ = writeln!(
            out,
            "|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|"
        );
        for c in &report.cells {
            if c.kvm_exits.available {
                let _ = writeln!(
                    out,
                    "| `{}` | {} | {:.2} | {:.1}% | {} | {} | {} | {} | {} | {} | {} | {} | {} |",
                    c.suite,
                    c.vcpus,
                    c.process_cpu.total_cpu_ms,
                    c.process_cpu.cpu_pct_of_wall,
                    c.host_steps.step_turns,
                    c.host_steps.host_callbacks,
                    c.kvm_exits.exits,
                    c.kvm_exits.io_exits,
                    c.kvm_exits.halt_exits,
                    c.kvm_exits.irq_exits,
                    c.kvm_exits.signal_exits,
                    c.kvm_exits.tlb_flush,
                    c.kvm_exits.pf_fixed,
                );
            } else {
                let _ = writeln!(
                    out,
                    "| `{}` | {} | {:.2} | {:.1}% | {} | {} | n/a | n/a | n/a | n/a | n/a | n/a | n/a |",
                    c.suite,
                    c.vcpus,
                    c.process_cpu.total_cpu_ms,
                    c.process_cpu.cpu_pct_of_wall,
                    c.host_steps.step_turns,
                    c.host_steps.host_callbacks,
                );
            }
        }
    } else {
        let _ = writeln!(out, "\n## Host Process CPU & Host Driving Steps\n");
        let _ = writeln!(
            out,
            "| Suite | vCPUs | User+Sys CPU (ms) | CPU % Wall | Host Steps | Host CBs | Max RSS (KiB) |"
        );
        let _ = writeln!(out, "|---|---:|---:|---:|---:|---:|---:|");
        for c in &report.cells {
            let _ = writeln!(
                out,
                "| `{}` | {} | {:.2} | {:.1}% | {} | {} | {} |",
                c.suite,
                c.vcpus,
                c.process_cpu.total_cpu_ms,
                c.process_cpu.cpu_pct_of_wall,
                c.host_steps.step_turns,
                c.host_steps.host_callbacks,
                c.process_cpu.max_rss_kb,
            );
        }
    }

    let skew_cells: Vec<&BenchmarkCell> = report
        .cells
        .iter()
        .filter(|c| c.skew_max_cpu_pct.is_some())
        .collect();
    if !skew_cells.is_empty() {
        let _ = writeln!(
            out,
            "\n## Static Placement vs. Idle-AP Work-Stealing Probe (`skew`)\n"
        );
        let _ = writeln!(
            out,
            "| vCPUs | Hottest vCPU Work Share | Ideal Balanced Share | Speedup vs 1v | Ideal Work-Stealing Ceiling |"
        );
        let _ = writeln!(out, "|---:|---:|---:|---:|---:|");
        for c in skew_cells {
            let hot_pct = c.skew_max_cpu_pct.unwrap_or(100);
            let ideal_pct = 100.0 / (c.vcpus.max(1) as f64);
            let static_scale = c
                .scaling_vs_1vcpu
                .map(|s| format!("{s:.2}x"))
                .unwrap_or_else(|| "-".to_owned());
            // Each heavy task is 16/19 of one group's work (`16 / (19 * vcpus)` of total work).
            let single_heavy_pct = (16.0 / (19.0 * (c.vcpus.max(1) as f64))) * 100.0;
            let steal_bound_pct = ideal_pct.max(single_heavy_pct);
            let steal_ceiling = 100.0 / steal_bound_pct;
            let _ = writeln!(
                out,
                "| {} | {}% | {:.1}% | {} | {:.2}x |",
                c.vcpus, hot_pct, ideal_pct, static_scale, steal_ceiling
            );
        }
    }

    let lifecycle_cells: Vec<&BenchmarkCell> = report
        .cells
        .iter()
        .filter(|c| c.lifecycle.is_some())
        .collect();
    if !lifecycle_cells.is_empty() {
        let any_move_lc = lifecycle_cells.iter().any(|c| {
            c.lifecycle.as_ref().is_some_and(|lc| {
                lc.capture_ms.is_some()
                    || lc.move_inplace_ms.is_some()
                    || lc.serialized_sizes.is_some()
            })
        });
        if any_move_lc {
            let _ = writeln!(
                out,
                "\n## `PausedMachine` Live Move & Cold-Boot Lifecycle Breakdown\n"
            );
            let _ = writeln!(
                out,
                "| Suite | vCPUs | Startup (ms) | Capture p50 (ms) | Resume In-Place p50 (ms) | Restore Cold p50 (ms) | Move In-Place p50 / p99 (ms) | Meta (KiB) | Sparse Img (KiB) | Sparse Scratch (KiB) | Total (KiB) | Sparse Ratio |"
            );
            let _ = writeln!(
                out,
                "|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|"
            );
            for c in lifecycle_cells {
                let lc = c.lifecycle.as_ref().unwrap();
                let fmt_p50 = |s: &Option<LatencyStats>| {
                    s.as_ref()
                        .map(|v| format!("{:.3}", v.p50_ms))
                        .unwrap_or_else(|| "-".to_owned())
                };
                let move_pair = lc
                    .move_inplace_ms
                    .as_ref()
                    .map(|v| format!("{:.3} / {:.3}", v.p50_ms, v.p99_ms))
                    .unwrap_or_else(|| "-".to_owned());
                if let Some(sz) = lc.serialized_sizes {
                    let _ = writeln!(
                        out,
                        "| `{}` | {} | {:.2} | {} | {} | {} | {} | {:.1} | {:.1} | {:.1} | {:.1} | {:.2}x ({:.1}% saved) |",
                        c.suite,
                        c.vcpus,
                        lc.startup_ms,
                        fmt_p50(&lc.capture_ms),
                        fmt_p50(&lc.resume_inplace_ms),
                        fmt_p50(&lc.restore_cold_ms),
                        move_pair,
                        (sz.meta_bytes as f64) / 1024.0,
                        (sz.sparse_image_bytes as f64) / 1024.0,
                        (sz.sparse_scratch_bytes as f64) / 1024.0,
                        (sz.total_bytes as f64) / 1024.0,
                        sz.compression_ratio,
                        sz.savings_pct,
                    );
                } else {
                    let _ = writeln!(
                        out,
                        "| `{}` | {} | {:.2} | {} | {} | {} | {} | - | - | - | - | - |",
                        c.suite,
                        c.vcpus,
                        lc.startup_ms,
                        fmt_p50(&lc.capture_ms),
                        fmt_p50(&lc.resume_inplace_ms),
                        fmt_p50(&lc.restore_cold_ms),
                        move_pair,
                    );
                }
            }
        } else {
            let _ = writeln!(out, "\n## Cold-Boot Startup Latency\n");
            let _ = writeln!(out, "| Suite | vCPUs | Startup (ms) |");
            let _ = writeln!(out, "|---|---:|---:|");
            for c in lifecycle_cells {
                let lc = c.lifecycle.as_ref().unwrap();
                let _ = writeln!(
                    out,
                    "| `{}` | {} | {:.2} |",
                    c.suite, c.vcpus, lc.startup_ms
                );
            }
        }
    }

    let smp_cells: Vec<&BenchmarkCell> = report
        .cells
        .iter()
        .filter(|c| c.smp_port_stats.is_some())
        .collect();
    if !smp_cells.is_empty() {
        let sig_col = if is_macos {
            let _ = writeln!(
                out,
                "\n## Hyperlight HVF SMP Per-Port Exit, SGI, & Dormant-AP Telemetry\n"
            );
            "Signal SGIs"
        } else if is_windows {
            let _ = writeln!(
                out,
                "\n## Hyperlight WHP SMP Per-Port Exit, Interrupt, & Dormant-AP Telemetry\n"
            );
            "Signal MSIs"
        } else if is_mshv {
            let _ = writeln!(
                out,
                "\n## Hyperlight MSHV SMP Per-Port Exit, Interrupt, & Dormant-AP Telemetry\n"
            );
            "Signal MSIs"
        } else {
            let _ = writeln!(
                out,
                "\n## Hyperlight SMP Per-Port Exit, MSI, & Dormant-AP Telemetry\n"
            );
            "Signal MSIs"
        };
        let _ = writeln!(
            out,
            "| Suite | vCPUs | VM Exits | VirtqNotify | Halt | SendIpi | ParkVcpu | Kick EINTR | Scalar OUT | {sig_col} | Coalesced IPIs | Dormant AP Epochs |"
        );
        let _ = writeln!(
            out,
            "|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|"
        );
        for c in smp_cells {
            let s = c.smp_port_stats.unwrap();
            let _ = writeln!(
                out,
                "| `{}` | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} |",
                c.suite,
                c.vcpus,
                s.vm_exits,
                s.virtq_notify_exits,
                s.halt_exits,
                s.send_ipi_exits,
                s.park_vcpu_exits,
                s.kick_eintr_exits,
                s.scalar_out_retirements,
                s.signal_msis,
                s.coalesced_ipis,
                s.dormant_ap_epochs,
            );
        }
    }

    out
}

/// Render a side-by-side Before (`baseline`) vs. After (`candidate`) comparison table.
pub fn format_comparison_report(baseline: &SuiteReport, candidate: &SuiteReport) -> String {
    let mut base_map: BTreeMap<(&str, u32), &BenchmarkCell> = BTreeMap::new();
    for c in &baseline.cells {
        base_map.insert((c.suite.as_str(), c.vcpus), c);
    }

    let any_kvm = baseline.cells.iter().any(|c| c.kvm_exits.available)
        && candidate.cells.iter().any(|c| c.kvm_exits.available);
    let exit_col = if any_kvm {
        "KVM Exits Delta"
    } else {
        "VM Exits Delta"
    };

    let mut out = String::with_capacity(6144);
    let _ = writeln!(out, "# Before vs. After Comparison Report\n");
    let _ = writeln!(
        out,
        "## Throughput Speedup, Latency Reduction, Exit Reduction, & CPU Savings\n"
    );
    let _ = writeln!(
        out,
        "| Suite | vCPUs | Before p50 (ms) | After p50 (ms) | Speedup | Before Throughput | After Throughput | {exit_col} | Host CPU Delta |"
    );
    let _ = writeln!(out, "|---|---:|---:|---:|---:|---:|---:|---:|---:|");

    let mut lifecycle_pairs = Vec::new();

    for after in &candidate.cells {
        let Some(&before) = base_map.get(&(after.suite.as_str(), after.vcpus)) else {
            continue;
        };
        let speedup = if after.wall_latency.p50_ms > 0.0 && before.wall_latency.p50_ms > 0.0 {
            format!(
                "{:.2}x",
                before.wall_latency.p50_ms / after.wall_latency.p50_ms
            )
        } else if before.throughput_value > 0.0 {
            format!("{:.2}x", after.throughput_value / before.throughput_value)
        } else {
            "-".to_owned()
        };

        let exit_delta = if before.kvm_exits.available && after.kvm_exits.available {
            fmt_pct_delta_u64(before.kvm_exits.exits, after.kvm_exits.exits)
        } else if let (Some(bs), Some(as_)) = (before.smp_port_stats, after.smp_port_stats) {
            fmt_pct_delta_u64(bs.vm_exits, as_.vm_exits)
        } else {
            "n/a".to_owned()
        };
        let cpu_delta = fmt_pct_delta_f64(
            before.process_cpu.total_cpu_ms,
            after.process_cpu.total_cpu_ms,
        );

        let _ = writeln!(
            out,
            "| `{}` | {} | {:.3} | {:.3} | **{}** | {:.2} {} | {:.2} {} | {} | {} |",
            after.suite,
            after.vcpus,
            before.wall_latency.p50_ms,
            after.wall_latency.p50_ms,
            speedup,
            before.throughput_value,
            before.throughput_unit,
            after.throughput_value,
            after.throughput_unit,
            exit_delta,
            cpu_delta,
        );

        if let (Some(b_lc), Some(a_lc)) = (&before.lifecycle, &after.lifecycle) {
            lifecycle_pairs.push((after.suite.as_str(), after.vcpus, b_lc, a_lc));
        }
    }

    if !lifecycle_pairs.is_empty() {
        let _ = writeln!(out, "\n## `PausedMachine` & Cold-Boot Lifecycle Deltas\n");
        let _ = writeln!(
            out,
            "| Suite | vCPUs | Startup Delta | Capture p50 Delta | Resume In-Place Delta | Restore Cold Delta | Move In-Place Delta | Sparse Payload Delta |"
        );
        let _ = writeln!(out, "|---|---:|---:|---:|---:|---:|---:|---:|");

        for (suite, vcpus, b_lc, a_lc) in lifecycle_pairs {
            let opt_delta = |b: &Option<LatencyStats>, a: &Option<LatencyStats>| match (b, a) {
                (Some(bv), Some(av)) => fmt_ms_pair_delta(bv.p50_ms, av.p50_ms),
                _ => "-".to_owned(),
            };
            let size_delta = match (b_lc.serialized_sizes, a_lc.serialized_sizes) {
                (Some(bs), Some(as_)) => {
                    fmt_pct_delta_u64(bs.total_bytes as u64, as_.total_bytes as u64)
                }
                _ => "-".to_owned(),
            };
            let _ = writeln!(
                out,
                "| `{}` | {} | {} | {} | {} | {} | {} | {} |",
                suite,
                vcpus,
                fmt_ms_pair_delta(b_lc.startup_ms, a_lc.startup_ms),
                opt_delta(&b_lc.capture_ms, &a_lc.capture_ms),
                opt_delta(&b_lc.resume_inplace_ms, &a_lc.resume_inplace_ms),
                opt_delta(&b_lc.restore_cold_ms, &a_lc.restore_cold_ms),
                opt_delta(&b_lc.move_inplace_ms, &a_lc.move_inplace_ms),
                size_delta,
            );
        }
    }

    out
}

fn fmt_pct_delta_u64(before: u64, after: u64) -> String {
    if before == 0 {
        return format!("{before} -> {after}");
    }
    let pct = (((after as f64) - (before as f64)) / (before as f64)) * 100.0;
    format!("{before} -> {after} ({pct:+.1}%)")
}

fn fmt_pct_delta_f64(before: f64, after: f64) -> String {
    if before <= 0.0 {
        return format!("{before:.2} -> {after:.2} ms");
    }
    let pct = ((after - before) / before) * 100.0;
    format!("{before:.2} -> {after:.2} ms ({pct:+.1}%)")
}

fn fmt_ms_pair_delta(before: f64, after: f64) -> String {
    if before <= 0.0 {
        return format!("{before:.2} -> {after:.2} ms");
    }
    let pct = ((after - before) / before) * 100.0;
    format!("{before:.2} -> {after:.2} ms ({pct:+.1}%)")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::telemetry::PausedSizeMetrics;

    fn sample_cell(suite: &str, vcpus: u32, p50_ms: f64, tp: f64, exits: u64) -> BenchmarkCell {
        BenchmarkCell {
            suite: suite.to_owned(),
            vcpus,
            iterations: 8,
            wall_latency: LatencyStats {
                samples: 8,
                min_ms: p50_ms * 0.95,
                p50_ms,
                p95_ms: p50_ms * 1.05,
                p99_ms: p50_ms * 1.08,
                max_ms: p50_ms * 1.10,
                mean_ms: p50_ms,
            },
            guest_mean_ms: p50_ms * 0.98,
            throughput_value: tp,
            throughput_unit: "Mops/s".to_owned(),
            bandwidth_mib_s: 128.0 * (vcpus as f64),
            scaling_vs_1vcpu: None,
            digest_hex: "0xdeadbeefcafebabe".to_owned(),
            observed_cpu_mask_hex: format!("0x{:x}", (1u32 << vcpus) - 1),
            eio_errors: 0,
            skew_max_cpu_pct: (suite == "skew").then_some(if vcpus == 4 { 84 } else { 100 }),
            process_cpu: ProcessCpuMetrics {
                user_cpu_ms: p50_ms * (vcpus as f64) * 8.0,
                sys_cpu_ms: 2.0,
                total_cpu_ms: p50_ms * (vcpus as f64) * 8.0 + 2.0,
                cpu_pct_of_wall: 98.5 * (vcpus as f64),
                cpu_pct_per_vcpu: 98.5,
                max_rss_kb: 65_536,
            },
            host_steps: HostStepMetrics {
                calls_dispatched: 8,
                step_turns: 8,
                host_callbacks: 0,
            },
            kvm_exits: KvmHardwareStats {
                available: true,
                vm_fds: 1,
                vcpu_fds: vcpus,
                exits,
                io_exits: exits / 2,
                halt_exits: vcpus as u64 * 8,
                ..Default::default()
            },
            smp_port_stats: None,
            lifecycle: (suite == "move").then(|| LifecycleTelemetry {
                startup_ms: 14.0,
                capture_ms: Some(LatencyStats::from_nanos(&[2_200_000])),
                resume_inplace_ms: Some(LatencyStats::from_nanos(&[1_800_000])),
                restore_cold_ms: Some(LatencyStats::from_nanos(&[4_500_000])),
                move_inplace_ms: Some(LatencyStats::from_nanos(&[3_900_000])),
                serialized_sizes: Some(PausedSizeMetrics::from_tuple(
                    (4096, 400_000, 2_097_152),
                    32,
                )),
            }),
        }
    }

    #[test]
    fn computes_scaling_and_renders_markdown_and_comparison_tables() {
        let mut before = SuiteReport {
            schema_version: REPORT_SCHEMA_VERSION,
            generated_unix_s: 1_700_000_000,
            host_os: "linux".to_owned(),
            host_arch: "x86_64".to_owned(),
            kernel_release: "6.8.0".to_owned(),
            cpu_model: "Test x86_64".to_owned(),
            vcpus_tested: vec![1, 4],
            cells: vec![
                sample_cell("compute", 1, 40.0, 250.0, 400),
                sample_cell("compute", 4, 10.5, 952.0, 480),
                sample_cell("skew", 1, 60.0, 150.0, 300),
                sample_cell("skew", 4, 50.4, 178.5, 420),
                sample_cell("move", 4, 3.9, 256.4, 120),
            ],
        };
        before.compute_scaling_factors();
        assert!((before.cells[0].scaling_vs_1vcpu.unwrap() - 1.0).abs() < 1e-6);
        assert!(before.cells[1].scaling_vs_1vcpu.unwrap() > 3.8);

        let md = format_markdown_report(&before);
        assert!(md.contains("3.81x"));
        assert!(md.contains("Static Placement vs. Idle-AP Work-Stealing Probe"));
        assert!(md.contains("`PausedMachine` Live Move"));

        let mut after = before.clone();
        // Simulate idle-AP work-stealing + CPIO optimization speedup.
        after.cells[3].wall_latency.p50_ms = 16.5;
        after.cells[3].throughput_value = 545.0;
        after.cells[3].kvm_exits.exits = 260;
        after.cells[4]
            .lifecycle
            .as_mut()
            .unwrap()
            .move_inplace_ms
            .as_mut()
            .unwrap()
            .p50_ms = 2.9;

        let cmp = format_comparison_report(&before, &after);
        assert!(cmp.contains("**3.05x**"));
        assert!(cmp.contains("420 -> 260 (-38.1%)"));
        assert!(cmp.contains("3.90 -> 2.90 ms (-25.6%)"));
    }

    #[test]
    fn renders_macos_hvf_report_and_smp_port_exit_deltas() {
        let mut cell = sample_cell("idle-step", 4, 0.05, 20_000.0, 0);
        cell.kvm_exits = KvmHardwareStats::default();
        cell.smp_port_stats = Some(SmpPortStats {
            host_calls: 8,
            vm_exits: 8,
            halt_exits: 8,
            scalar_out_retirements: 8,
            dormant_ap_epochs: 24,
            ..Default::default()
        });
        cell.lifecycle = Some(LifecycleTelemetry {
            startup_ms: 19.5,
            ..Default::default()
        });

        let base = SuiteReport {
            schema_version: REPORT_SCHEMA_VERSION,
            generated_unix_s: 1_700_000_200,
            host_os: "macos".to_owned(),
            host_arch: "aarch64".to_owned(),
            kernel_release: "Darwin 25.0.0".to_owned(),
            cpu_model: "Apple M1 Max".to_owned(),
            vcpus_tested: vec![4],
            cells: vec![cell.clone()],
        };
        let md = format_markdown_report(&base);
        assert!(md.contains("# Hyperlight macOS HVF SMP Benchmark Report"));
        assert!(md.contains("## Host Process CPU & Host Driving Steps"));
        assert!(md.contains("## Cold-Boot Startup Latency"));
        assert!(md.contains("Signal SGIs"));

        let mut cand = base.clone();
        cand.cells[0].smp_port_stats.as_mut().unwrap().vm_exits = 6;
        let cmp = format_comparison_report(&base, &cand);
        assert!(cmp.contains("VM Exits Delta"));
        assert!(cmp.contains("8 -> 6 (-25.0%)"));

        let whp = SuiteReport {
            host_os: "windows (whp)".to_owned(),
            host_arch: "x86_64".to_owned(),
            kernel_release: "Windows 10.0.26100".to_owned(),
            cpu_model: "INTEL(R) XEON(R) PLATINUM 8573C".to_owned(),
            ..base.clone()
        };
        let whp_md = format_markdown_report(&whp);
        assert!(whp_md.contains("# Hyperlight Windows WHP SMP Benchmark Report"));
        assert!(whp_md.contains("## Hyperlight WHP SMP Per-Port Exit"));

        let mshv = SuiteReport {
            host_os: "linux (mshv)".to_owned(),
            host_arch: "x86_64".to_owned(),
            kernel_release: "6.6.85.1-2.azl3".to_owned(),
            cpu_model: "INTEL(R) XEON(R) PLATINUM 8573C".to_owned(),
            ..base
        };
        let mshv_md = format_markdown_report(&mshv);
        assert!(mshv_md.contains("# Hyperlight Linux MSHV SMP Benchmark Report"));
        assert!(mshv_md.contains("## Hyperlight MSHV SMP Per-Port Exit"));
    }
}
