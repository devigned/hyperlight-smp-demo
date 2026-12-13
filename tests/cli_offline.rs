// SPDX-License-Identifier: Apache-2.0

use std::process::Command;

use hyperlight_smp_demo::report::{BenchmarkCell, REPORT_SCHEMA_VERSION, SuiteReport};
use hyperlight_smp_demo::telemetry::{
    HostStepMetrics, KvmHardwareStats, LatencyStats, LifecycleTelemetry, PausedSizeMetrics,
    ProcessCpuMetrics,
};

fn make_synthetic_report(
    p50_compute_4v: f64,
    p50_skew_4v: f64,
    move_p50_ms: f64,
    exits: u64,
) -> SuiteReport {
    let mut r = SuiteReport {
        schema_version: REPORT_SCHEMA_VERSION,
        generated_unix_s: 1_700_000_100,
        host_os: "linux".to_owned(),
        host_arch: "x86_64".to_owned(),
        kernel_release: "6.8.0-kvm".to_owned(),
        cpu_model: "Synthetic KVM Host".to_owned(),
        vcpus_tested: vec![1, 4],
        cells: vec![
            BenchmarkCell {
                suite: "compute".to_owned(),
                vcpus: 1,
                iterations: 8,
                wall_latency: LatencyStats::from_nanos(&[40_000_000; 8]),
                guest_mean_ms: 39.8,
                throughput_value: 250.0,
                throughput_unit: "Mops/s".to_owned(),
                bandwidth_mib_s: 25.0,
                scaling_vs_1vcpu: None,
                digest_hex: "0xabcdef0123456789".to_owned(),
                observed_cpu_mask_hex: "0x1".to_owned(),
                eio_errors: 0,
                skew_max_cpu_pct: None,
                process_cpu: ProcessCpuMetrics {
                    user_cpu_ms: 318.0,
                    sys_cpu_ms: 2.0,
                    total_cpu_ms: 320.0,
                    cpu_pct_of_wall: 99.5,
                    cpu_pct_per_vcpu: 99.5,
                    max_rss_kb: 48_000,
                },
                host_steps: HostStepMetrics {
                    calls_dispatched: 8,
                    step_turns: 8,
                    host_callbacks: 0,
                },
                kvm_exits: KvmHardwareStats {
                    available: true,
                    vm_fds: 1,
                    vcpu_fds: 1,
                    exits: 64,
                    io_exits: 48,
                    halt_exits: 8,
                    ..Default::default()
                },
                smp_port_stats: None,
                lifecycle: None,
            },
            BenchmarkCell {
                suite: "compute".to_owned(),
                vcpus: 4,
                iterations: 8,
                wall_latency: LatencyStats::from_nanos(&[(p50_compute_4v * 1_000_000.0) as u64; 8]),
                guest_mean_ms: p50_compute_4v * 0.98,
                throughput_value: 10_000.0 / p50_compute_4v,
                throughput_unit: "Mops/s".to_owned(),
                bandwidth_mib_s: 1_000.0 / p50_compute_4v,
                scaling_vs_1vcpu: None,
                digest_hex: "0xabcdef0123456789".to_owned(),
                observed_cpu_mask_hex: "0xf".to_owned(),
                eio_errors: 0,
                skew_max_cpu_pct: None,
                process_cpu: ProcessCpuMetrics {
                    user_cpu_ms: p50_compute_4v * 4.0 * 8.0,
                    sys_cpu_ms: 3.0,
                    total_cpu_ms: p50_compute_4v * 32.0 + 3.0,
                    cpu_pct_of_wall: 392.0,
                    cpu_pct_per_vcpu: 98.0,
                    max_rss_kb: 56_000,
                },
                host_steps: HostStepMetrics {
                    calls_dispatched: 8,
                    step_turns: 8,
                    host_callbacks: 0,
                },
                kvm_exits: KvmHardwareStats {
                    available: true,
                    vm_fds: 1,
                    vcpu_fds: 4,
                    exits,
                    io_exits: exits / 2,
                    halt_exits: 32,
                    ..Default::default()
                },
                smp_port_stats: None,
                lifecycle: None,
            },
            BenchmarkCell {
                suite: "skew".to_owned(),
                vcpus: 4,
                iterations: 8,
                wall_latency: LatencyStats::from_nanos(&[(p50_skew_4v * 1_000_000.0) as u64; 8]),
                guest_mean_ms: p50_skew_4v,
                throughput_value: 9_000.0 / p50_skew_4v,
                throughput_unit: "Mops/s".to_owned(),
                bandwidth_mib_s: 900.0 / p50_skew_4v,
                scaling_vs_1vcpu: None,
                digest_hex: "0x9988776655443322".to_owned(),
                observed_cpu_mask_hex: "0xf".to_owned(),
                eio_errors: 0,
                skew_max_cpu_pct: Some(84),
                process_cpu: ProcessCpuMetrics::default(),
                host_steps: HostStepMetrics::default(),
                kvm_exits: KvmHardwareStats {
                    available: true,
                    vm_fds: 1,
                    vcpu_fds: 4,
                    exits,
                    ..Default::default()
                },
                smp_port_stats: None,
                lifecycle: None,
            },
            BenchmarkCell {
                suite: "move".to_owned(),
                vcpus: 4,
                iterations: 24,
                wall_latency: LatencyStats::from_nanos(&[(move_p50_ms * 1_000_000.0) as u64; 24]),
                guest_mean_ms: 0.4,
                throughput_value: 1_000.0 / move_p50_ms,
                throughput_unit: "moves/s".to_owned(),
                bandwidth_mib_s: 2_000.0 / move_p50_ms,
                scaling_vs_1vcpu: None,
                digest_hex: "0x55aa55aa55aa55aa".to_owned(),
                observed_cpu_mask_hex: "0xf".to_owned(),
                eio_errors: 0,
                skew_max_cpu_pct: None,
                process_cpu: ProcessCpuMetrics::default(),
                host_steps: HostStepMetrics {
                    calls_dispatched: 1,
                    step_turns: 25,
                    host_callbacks: 0,
                },
                kvm_exits: KvmHardwareStats {
                    available: true,
                    vm_fds: 1,
                    vcpu_fds: 4,
                    exits: 140,
                    ..Default::default()
                },
                smp_port_stats: None,
                lifecycle: Some(LifecycleTelemetry {
                    startup_ms: 12.5,
                    capture_ms: Some(LatencyStats::from_nanos(&[1_800_000; 8])),
                    resume_inplace_ms: Some(LatencyStats::from_nanos(&[1_500_000; 8])),
                    restore_cold_ms: Some(LatencyStats::from_nanos(&[4_100_000; 8])),
                    move_inplace_ms: Some(LatencyStats::from_nanos(
                        &[(move_p50_ms * 1_000_000.0) as u64; 8],
                    )),
                    serialized_sizes: Some(PausedSizeMetrics::from_tuple(
                        (3_800, 360_000, 2_097_152),
                        32,
                    )),
                }),
            },
        ],
    };
    r.compute_scaling_factors();
    r
}

#[test]
fn cli_offline_compare_generates_json_and_markdown_deltas() {
    let dir = tempfile::tempdir().expect("tempdir");
    let base_path = dir.path().join("baseline.json");
    let cand_path = dir.path().join("candidate.json");
    let out_json = dir.path().join("out/report.json");
    let out_md = dir.path().join("out/report.md");

    let baseline = make_synthetic_report(11.0, 48.0, 4.4, 320);
    let candidate = make_synthetic_report(10.2, 15.0, 3.1, 210);

    std::fs::write(&base_path, serde_json::to_string_pretty(&baseline).unwrap()).unwrap();
    std::fs::write(
        &cand_path,
        serde_json::to_string_pretty(&candidate).unwrap(),
    )
    .unwrap();

    let bin = env!("CARGO_BIN_EXE_hyperlight-smp-demo");
    let output = Command::new(bin)
        .arg("--candidate")
        .arg(&cand_path)
        .arg("--compare")
        .arg(&base_path)
        .arg("--json")
        .arg(&out_json)
        .arg("--markdown")
        .arg(&out_md)
        .output()
        .expect("invoke hyperlight-smp-demo");

    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let md = std::fs::read_to_string(&out_md).expect("read generated markdown");
    assert!(md.contains("# Hyperlight KVM SMP Benchmark Report"));
    assert!(md.contains("# Before vs. After Comparison Report"));
    assert!(md.contains("**3.20x**"));
    assert!(md.contains("320 -> 210 (-34.4%)"));
    assert!(out_json.is_file());
}
