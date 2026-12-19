// SPDX-License-Identifier: Apache-2.0

#![cfg(all(feature = "hvf-smp", target_os = "macos", target_arch = "aarch64"))]

use hyperlight_smp_demo::runner::{RunConfig, SuiteSelector, run_suites};

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn hvf_arm64_smp_executes_suites_and_live_move() {
    let cfg = RunConfig {
        suites: vec![
            SuiteSelector::IdleStep,
            SuiteSelector::Compute,
            SuiteSelector::Skew,
            SuiteSelector::Mem,
            SuiteSelector::Futex,
            SuiteSelector::PipelineExec,
            SuiteSelector::PipelinePipe,
            SuiteSelector::Pipeline,
            SuiteSelector::Net,
            SuiteSelector::NetTcp,
            SuiteSelector::NetTcpPingpong,
            SuiteSelector::Move,
            SuiteSelector::SnapshotRestore,
        ],
        cpus: vec![1, 2],
        iterations: 2,
        move_iterations: 3,
        scratch_mb: 256,
        move_scratch_mb: 32,
        cpl0_kernel: None,
        up_kernel: None,
        python_cpio: None,
    };

    let report = run_suites(&cfg).await.expect("run HVF 1/2-vCPU smoke");
    assert_eq!(report.host_os, "macos");
    assert_eq!(report.host_arch, "aarch64");
    assert!(report.kernel_release.starts_with("Darwin "));
    assert_eq!(report.cells.len(), 24);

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

    assert_eq!(find("mem", 1).digest_hex, "0xb63c5240547d06cc");
    assert_eq!(find("mem", 2).digest_hex, "0xb63c5240547d06cc");
    assert_eq!(find("mem", 2).observed_cpu_mask_hex, "0x3");

    assert_eq!(find("futex", 1).digest_hex, "0x15cae58d05e95fde");
    assert_eq!(find("futex", 2).digest_hex, "0x15cae58d05e95fde");
    assert_eq!(find("futex", 2).observed_cpu_mask_hex, "0x3");

    assert_eq!(find("net", 1).digest_hex, "0x6d323ed640f25384");
    assert_eq!(find("net", 2).digest_hex, "0x6d323ed640f25384");
    assert_eq!(find("net", 2).observed_cpu_mask_hex, "0x3");

    assert_eq!(find("net-tcp", 1).digest_hex, "0x5c7811fa3f1f9a43");
    assert_eq!(find("net-tcp", 2).digest_hex, "0x5c7811fa3f1f9a43");
    assert_eq!(find("net-tcp", 2).observed_cpu_mask_hex, "0x3");

    assert_eq!(find("net-tcp-pingpong", 1).digest_hex, "0x5c7811fa3f1f9a43");
    assert_eq!(find("net-tcp-pingpong", 2).digest_hex, "0x5c7811fa3f1f9a43");
    assert_eq!(find("net-tcp-pingpong", 2).observed_cpu_mask_hex, "0x3");

    assert_eq!(find("move", 2).digest_hex, "0xd8de2a45a4f0bbb7");
    assert_eq!(find("move", 2).observed_cpu_mask_hex, "0x3");
    let move_lc = find("move", 2).lifecycle.as_ref().expect("hvf move lc");
    assert!(move_lc.move_inplace_ms.is_some());
    assert!(move_lc.capture_ms.is_some());
    assert!(move_lc.resume_inplace_ms.is_some());
    assert!(move_lc.restore_cold_ms.is_some());
    assert!(move_lc.serialized_sizes.is_some());

    assert_eq!(find("snapshot-restore", 1).digest_hex, "0x600d5afecafe0001");
    assert!(
        find("snapshot-restore", 1)
            .lifecycle
            .as_ref()
            .and_then(|lc| lc.restore_cold_ms.as_ref())
            .is_some()
    );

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
}
