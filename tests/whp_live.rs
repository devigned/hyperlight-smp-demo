// SPDX-License-Identifier: Apache-2.0

#![cfg(all(feature = "whp-smp", target_os = "windows", target_arch = "x86_64"))]

use hyperlight_smp_demo::runner::{RunConfig, SuiteSelector, run_suites};

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn whp_x86_64_smp_executes_suites_and_rejects_live_move() {
    let cfg = RunConfig {
        suites: vec![
            SuiteSelector::IdleStep,
            SuiteSelector::Compute,
            SuiteSelector::Skew,
            SuiteSelector::Mem,
            SuiteSelector::Futex,
            SuiteSelector::HostIo,
            SuiteSelector::Net,
            SuiteSelector::NetTcp,
            SuiteSelector::NetTcpPingpong,
            SuiteSelector::SnapshotRestore,
        ],
        cpus: vec![1, 2],
        iterations: 2,
        move_iterations: 1,
        scratch_mb: 256,
        move_scratch_mb: 32,
        cpl0_kernel: None,
        up_kernel: None,
        python_cpio: None,
    };

    let report = run_suites(&cfg).await.expect("run WHP 1/2-vCPU smoke");
    assert_eq!(report.host_os, "windows (whp)");
    assert_eq!(report.host_arch, "x86_64");
    assert!(
        report.kernel_release.starts_with("Windows "),
        "unexpected kernel_release={:?}",
        report.kernel_release
    );
    assert_eq!(report.cells.len(), 19);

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
    // On Hyper-V WHP, `GetProcessTimes` counts root-partition CPU ticks (excluding
    // uninterrupted child-partition VP execution inside `HvCallDispatchVp`), while
    // `K32GetProcessMemoryInfo` always reports non-zero peak working set.
    assert!(find("compute", 2).process_cpu.total_cpu_ms >= 0.0);
    assert!(
        find("compute", 2).process_cpu.max_rss_kb > 0,
        "expected non-zero PeakWorkingSetSize RSS telemetry on Windows"
    );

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

    assert_eq!(find("snapshot-restore", 1).digest_hex, "0x600d5afecafe0001");

    assert_eq!(find("hostio", 1).digest_hex, "0x53e7bd1dbb0a6f49");
    assert_eq!(find("hostio", 2).digest_hex, "0x53e7bd1dbb0a6f49");
    assert_eq!(find("hostio", 2).observed_cpu_mask_hex, "0x3");
    assert_eq!(find("hostio", 2).eio_errors, 0);

    assert_eq!(find("idle-step", 2).digest_hex, "0x600d5afecafe0001");
    assert!(
        find("idle-step", 2)
            .smp_port_stats
            .expect("whp smp_port_stats")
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
        .expect_err("explicit --suite move must fail on Windows WHP");
    assert!(
        err.to_string().contains("Windows WHP"),
        "unexpected error: {err:#}"
    );
}
