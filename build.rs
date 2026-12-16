// SPDX-License-Identifier: Apache-2.0

use std::env;
use std::ffi::OsString;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn resolve_rust_lld(rustc: &OsString) -> OsString {
    if let Ok(out) = Command::new(rustc).arg("--print=target-libdir").output()
        && out.status.success()
    {
        let libdir = PathBuf::from(String::from_utf8_lossy(&out.stdout).trim());
        if let Some(target_dir) = libdir.parent() {
            let bin_dir = target_dir.join("bin");
            for name in ["rust-lld", "rust-lld.exe"] {
                let candidate = bin_dir.join(name);
                if candidate.is_file() {
                    return candidate.into_os_string();
                }
            }
        }
    }
    OsString::from("rust-lld")
}

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let src = manifest_dir.join("guest/smp_showcase_guest.rs");
    let target_arch = env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_else(|_| "x86_64".to_owned());
    let guest_arch = match target_arch.as_str() {
        "aarch64" => "aarch64",
        _ => "x86_64",
    };
    let musl_target = format!("{guest_arch}-unknown-linux-musl");
    let prebuilt = manifest_dir.join(format!("guest/bin/smp_showcase_guest-{guest_arch}"));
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
    let rust_lld = resolve_rust_lld(&rustc);
    let mut linker_arg = OsString::from("linker=");
    linker_arg.push(&rust_lld);

    let manifest_raw = manifest_dir.to_string_lossy();
    let manifest_clean = manifest_raw.strip_prefix(r"\\?\").unwrap_or(&manifest_raw);
    let remap_native = format!("--remap-path-prefix={manifest_clean}=.");
    let manifest_slashes = manifest_clean.replace('\\', "/");
    let remap_slashes = (manifest_slashes != manifest_clean)
        .then(|| format!("--remap-path-prefix={manifest_slashes}=."));
    let target_arg = format!("--target={musl_target}");

    // Compile guest/smp_showcase_guest.rs directly via rust-lld when the
    // matching `*-unknown-linux-musl` target is installed so -D warnings is
    // enforced on every host OS (Linux, macOS, and Windows) without host paths.
    let mut cmd = Command::new(&rustc);
    cmd.current_dir(&manifest_dir)
        .args(["--edition=2024", "-O", "-D", "warnings"])
        .arg(&target_arg)
        .arg(&remap_native);
    if let Some(extra_remap) = &remap_slashes {
        cmd.arg(extra_remap);
    }
    let lld_out = cmd
        .arg("-C")
        .arg(&linker_arg)
        .args([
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
        let missing_cross_toolchain = stderr.contains("can't find crate for `core`")
            || stderr.contains("linker `") && stderr.contains("not found");
        if !missing_cross_toolchain {
            panic!(
                "failed to compile guest/smp_showcase_guest.rs for {musl_target}:\n{}",
                stderr.trim()
            );
        }
    }

    if prebuilt.is_file() {
        fs::copy(&prebuilt, &out_elf)
            .unwrap_or_else(|e| panic!("copy {}: {e}", prebuilt.display()));
        return;
    }

    panic!(
        "{musl_target} target is not installed and {} is absent; \
         run `rustup target add {musl_target}` or `./scripts/build-guest.sh`",
        prebuilt.display()
    );
}
