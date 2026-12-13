// SPDX-License-Identifier: Apache-2.0

use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let src = manifest_dir.join("guest/smp_showcase_guest.rs");
    let prebuilt = manifest_dir.join("guest/bin/smp_showcase_guest");
    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));
    let out_elf = out_dir.join("smp_showcase_guest");

    println!("cargo:rerun-if-changed={}", src.display());
    println!(
        "cargo:rerun-if-changed={}",
        manifest_dir.join("guest/runtime.rs").display()
    );
    println!(
        "cargo:rerun-if-changed={}",
        manifest_dir.join("guest/workloads.rs").display()
    );
    println!("cargo:rerun-if-changed={}", prebuilt.display());

    let rustc = env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    let remap_arg = format!("--remap-path-prefix={}=.", manifest_dir.display());

    // Compile guest/smp_showcase_guest.rs directly via rust-lld when the
    // x86_64-unknown-linux-musl target is installed so -D warnings is enforced
    // on every host OS (macOS and Linux alike) without embedding host paths.
    let lld_out = Command::new(&rustc)
        .current_dir(&manifest_dir)
        .args([
            "--edition=2024",
            "-O",
            "-D",
            "warnings",
            "--target=x86_64-unknown-linux-musl",
        ])
        .arg(&remap_arg)
        .args([
            "-C",
            "linker=rust-lld",
            "-C",
            "link-self-contained=no",
            "-C",
            "panic=abort",
            "-C",
            "relocation-model=pie",
            "-C",
            "link-arg=-pie",
            "-C",
            "link-arg=--no-dynamic-linker",
            "-C",
            "link-arg=-z",
            "-C",
            "link-arg=norelro",
            "-C",
            "link-arg=-e_start",
            "-C",
            "strip=symbols",
            "guest/smp_showcase_guest.rs",
            "-o",
        ])
        .arg(&out_elf)
        .output();

    if let Ok(output) = lld_out {
        if output.status.success() {
            return;
        }
        let stderr = String::from_utf8_lossy(&output.stderr);
        if !stderr.contains("can't find crate for `core`") {
            panic!(
                "failed to compile guest/smp_showcase_guest.rs:\n{}",
                stderr.trim()
            );
        }
    }

    if prebuilt.is_file() {
        fs::copy(&prebuilt, &out_elf).expect("copy prebuilt guest/bin/smp_showcase_guest");
        return;
    }

    panic!(
        "x86_64-unknown-linux-musl target is not installed and {} is absent; \
         run `rustup target add x86_64-unknown-linux-musl` or `./scripts/build-guest.sh`",
        prebuilt.display()
    );
}
