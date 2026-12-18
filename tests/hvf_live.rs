// SPDX-License-Identifier: Apache-2.0

#![cfg(all(feature = "hvf-smp", target_os = "macos", target_arch = "aarch64"))]

use hyperlight_smp_demo::runner::{RunConfig, SuiteSelector, run_suites};

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn hvf_arm64_smp_executes_suites_and_rejects_live_move() {
    let cfg = RunConfig {
        suites: vec![
            SuiteSelector::IdleStep,
            SuiteSelector::Compute,
            SuiteSelector::Skew,
            SuiteSelector::PipelineExec,
            SuiteSelector::PipelinePipe,
            SuiteSelector::Pipeline,
        ],
        cpus: vec![1, 2],
        iterations: 1,
        move_iterations: 1,
        scratch_mb: 128,
        move_scratch_mb: 32,
        cpl0_kernel: None,
        up_kernel: None,
        python_cpio: None,
    };

    let report = run_suites(&cfg).await.expect("run HVF 1/2-vCPU smoke");
    assert_eq!(report.host_os, "macos");
    assert_eq!(report.host_arch, "aarch64");
    assert!(report.kernel_release.starts_with("Darwin "));
    assert_eq!(report.cells.len(), 12);

    let find = |suite: &str, vcpus: u32| {
        report
            .cells
            .iter()
            .find(|c| c.suite == suite && c.vcpus == vcpus)
            .unwrap_or_else(|| panic!("missing cell ({suite}, {vcpus})"))
    };

    assert_eq!(find("compute", 1).digest_hex, "0xefde3c691f226b7d");
    assert_eq!(find("compute", 2).digest_hex, "0xefde3c691f226b7d");
    assert_eq!(find("compute", 2).observed_cpu_mask_hex, "0x3");
    assert!(find("compute", 2).smp_port_stats.is_some());

    assert_eq!(find("skew", 1).digest_hex, "0x6af822981da6d9f6");
    assert_eq!(find("skew", 2).digest_hex, "0x6af822981da6d9f6");
    assert_eq!(find("skew", 2).observed_cpu_mask_hex, "0x3");

    assert_eq!(find("pipeline", 1).digest_hex, "0x80805fbe82324911");
    assert_eq!(find("pipeline", 2).digest_hex, "0x80805fbe82324911");
    assert_eq!(find("pipeline-pipe", 1).digest_hex, "0x80805fbe82324911");
    assert_eq!(find("pipeline-pipe", 2).digest_hex, "0x80805fbe82324911");
    assert_eq!(
        find("pipeline-exec", 1).digest_hex,
        find("pipeline-exec", 2).digest_hex
    );
    assert_eq!(find("pipeline-exec", 1).bandwidth_mib_s, 0.0);

    assert_eq!(find("idle-step", 2).digest_hex, "0x600d5afecafe0001");
    assert!(
        find("idle-step", 2)
            .smp_port_stats
            .expect("hvf smp_port_stats")
            .dormant_ap_epochs
            >= 1
    );

    let move_cfg = RunConfig {
        suites: vec![SuiteSelector::Move],
        cpus: vec![2],
        ..cfg
    };
    let err = run_suites(&move_cfg)
        .await
        .expect_err("explicit --suite move must fail on macOS HVF");
    assert!(
        err.to_string().contains("Linux x86-64 KVM"),
        "unexpected error: {err:#}"
    );
}
