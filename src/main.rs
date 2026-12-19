// SPDX-License-Identifier: Apache-2.0

use std::fs;
use std::path::PathBuf;

use anyhow::{Context, Result};
use clap::Parser;
use hyperlight_smp_demo::report::{SuiteReport, format_comparison_report, format_markdown_report};
use hyperlight_smp_demo::runner::{RunConfig, SuiteSelector, parse_cpu_list, run_suites};

#[derive(Debug, Parser)]
#[command(
    name = "hyperlight-smp-demo",
    version,
    about = "Cross-hypervisor (Linux KVM/MSHV, macOS HVF, Windows WHP) multi-vCPU showcase and benchmark suite for Hyperlight + Unikraft"
)]
struct Cli {
    /// Benchmark suite(s), comma-separated: all|compute|skew|mem|futex|pipeline|pipeline-exec|pipeline-pipe|hostio|net|net-tcp|net-tcp-pingpong|move|snapshot-restore|idle-step|python-boot
    #[arg(long, default_value = "all")]
    suite: String,

    /// Comma-separated vCPU counts to evaluate (e.g. 1,2,4,8)
    #[arg(long, default_value = "1,2,4,8")]
    cpus: String,

    /// Timed iterations per (suite, vcpus) cell
    #[arg(long, default_value_t = 8)]
    iterations: usize,

    /// Live PausedMachine move iterations per vCPU count in the `move` suite
    #[arg(long, default_value_t = 24)]
    move_iterations: usize,

    /// Guest scratch memory in MiB for multi-thread/process showcase suites
    #[arg(long, default_value_t = 256)]
    scratch_mb: usize,

    /// Guest scratch memory in MiB for the compact native `move` suite
    #[arg(long, default_value_t = 32)]
    move_scratch_mb: usize,

    /// Optional explicit SMP Unikraft elfloader ELF for 2..=8 vCPUs
    #[arg(long, env = "HLUK_SMP_SYSCALL_KERNEL")]
    cpl0_kernel: Option<PathBuf>,

    /// Optional explicit Unikraft elfloader ELF for 1-vCPU baseline cells
    #[arg(long)]
    up_kernel: Option<PathBuf>,

    /// Optional CPython CPIO rootfs image for the `python-boot` benchmark
    #[arg(long, env = "HLUK_SMP_SYSCALL_ROOTFS")]
    python_cpio: Option<PathBuf>,

    /// Write structured SuiteReport JSON to this path
    #[arg(long)]
    json: Option<PathBuf>,

    /// Write formatted Markdown report to this path
    #[arg(long)]
    markdown: Option<PathBuf>,

    /// Compare results against a saved baseline JSON report
    #[arg(long)]
    compare: Option<PathBuf>,

    /// Optional saved candidate JSON report for offline `--compare` without running VMs
    #[arg(long)]
    candidate: Option<PathBuf>,
}

#[tokio::main(flavor = "multi_thread")]
async fn main() -> Result<()> {
    let cli = Cli::parse();

    let report = if let Some(candidate_path) = &cli.candidate {
        let raw = fs::read_to_string(candidate_path)
            .with_context(|| format!("read candidate report {}", candidate_path.display()))?;
        let mut parsed: SuiteReport = serde_json::from_str(&raw)
            .with_context(|| format!("parse candidate JSON {}", candidate_path.display()))?;
        parsed.compute_scaling_factors();
        parsed
    } else {
        let cfg = RunConfig {
            suites: SuiteSelector::parse_list(&cli.suite)?,
            cpus: parse_cpu_list(&cli.cpus)?,
            iterations: cli.iterations,
            move_iterations: cli.move_iterations,
            scratch_mb: cli.scratch_mb,
            move_scratch_mb: cli.move_scratch_mb,
            cpl0_kernel: cli.cpl0_kernel,
            up_kernel: cli.up_kernel,
            python_cpio: cli.python_cpio,
        };
        run_suites(&cfg).await?
    };

    if let Some(json_path) = &cli.json {
        if let Some(parent) = json_path.parent().filter(|p| !p.as_os_str().is_empty()) {
            fs::create_dir_all(parent)
                .with_context(|| format!("create directory {}", parent.display()))?;
        }
        let encoded = serde_json::to_string_pretty(&report).context("serialize SuiteReport")?;
        fs::write(json_path, format!("{encoded}\n"))
            .with_context(|| format!("write JSON report {}", json_path.display()))?;
    }

    let mut markdown = format_markdown_report(&report);
    if let Some(base_path) = &cli.compare {
        let base_raw = fs::read_to_string(base_path)
            .with_context(|| format!("read baseline report {}", base_path.display()))?;
        let mut baseline: SuiteReport = serde_json::from_str(&base_raw)
            .with_context(|| format!("parse baseline JSON {}", base_path.display()))?;
        baseline.compute_scaling_factors();
        markdown.push('\n');
        markdown.push_str(&format_comparison_report(&baseline, &report));
    }

    if let Some(md_path) = &cli.markdown {
        if let Some(parent) = md_path.parent().filter(|p| !p.as_os_str().is_empty()) {
            fs::create_dir_all(parent)
                .with_context(|| format!("create directory {}", parent.display()))?;
        }
        fs::write(md_path, &markdown)
            .with_context(|| format!("write Markdown report {}", md_path.display()))?;
    }

    print!("{markdown}");
    Ok(())
}
