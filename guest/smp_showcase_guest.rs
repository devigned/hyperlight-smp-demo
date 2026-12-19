// SPDX-License-Identifier: Apache-2.0

//! Self-contained `#![no_std]` `#![no_main]` static-PIE Linux (`x86_64` and `aarch64`)
//! guest benchmark driver for the Hyperlight + Unikraft multi-vCPU showcase.

#![no_std]
#![no_main]

mod runtime;
mod workloads;

use core::arch::{asm, global_asm};
use core::panic::PanicInfo;
use core::ptr::{read_volatile, write_volatile};

use crate::runtime::{
    Elf64Dyn, HLCALL_IOC_MAXLEN, cstr_bytes, exit_process, fc_extract, ioctl_u64, mmap_anon,
    open_path, parse_u64, probe_cpu_features, read_some, relocate_pie, set_tls_tp, split_ws,
    write_all,
};

#[cfg(target_arch = "x86_64")]
global_asm!(
    ".global _start",
    ".weak _DYNAMIC",
    ".hidden _DYNAMIC",
    "_start:",
    "xor ebp, ebp",
    "mov rdx, rsp",
    "and rsp, -16",
    "lea rdi, [rip + __ehdr_start]",
    "lea rsi, [rip + _DYNAMIC]",
    "call {entry}",
    "ud2",
    entry = sym guest_entry,
);

#[cfg(target_arch = "aarch64")]
global_asm!(
    ".global _start",
    ".weak _DYNAMIC",
    ".hidden _DYNAMIC",
    "_start:",
    "mov x29, #0",
    "mov x30, #0",
    "mov x9, sp",
    "and sp, x9, #-16",
    "mov x2, x9",
    "adrp x0, __ehdr_start",
    "add x0, x0, :lo12:__ehdr_start",
    "adrp x1, _DYNAMIC",
    "add x1, x1, :lo12:_DYNAMIC",
    "bl {entry}",
    "brk #1",
    entry = sym guest_entry,
);

#[panic_handler]
fn on_panic(_info: &PanicInfo<'_>) -> ! {
    exit_process(99)
}

#[unsafe(no_mangle)]
pub extern "C" fn rust_eh_personality() {}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn memcpy(
    dst: *mut core::ffi::c_void,
    src: *const core::ffi::c_void,
    n: usize,
) -> *mut core::ffi::c_void {
    let d = dst.cast::<u8>();
    let s = src.cast::<u8>();
    let mut i = 0;
    while i < n {
        unsafe {
            *d.add(i) = *s.add(i);
            asm!("", options(nomem, nostack, preserves_flags));
        }
        i += 1;
    }
    dst
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn memmove(
    dst: *mut core::ffi::c_void,
    src: *const core::ffi::c_void,
    n: usize,
) -> *mut core::ffi::c_void {
    if (dst as usize) <= (src as usize) {
        unsafe { memcpy(dst, src, n) }
    } else {
        let d = dst.cast::<u8>();
        let s = src.cast::<u8>();
        let mut i = n;
        while i > 0 {
            i -= 1;
            unsafe {
                *d.add(i) = *s.add(i);
                asm!("", options(nomem, nostack, preserves_flags));
            }
        }
        dst
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn memset(
    dst: *mut core::ffi::c_void,
    val: i32,
    n: usize,
) -> *mut core::ffi::c_void {
    let d = dst.cast::<u8>();
    let byte = val as u8;
    let mut i = 0;
    while i < n {
        unsafe {
            *d.add(i) = byte;
            asm!("", options(nomem, nostack, preserves_flags));
        }
        i += 1;
    }
    dst
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn memcmp(
    a: *const core::ffi::c_void,
    b: *const core::ffi::c_void,
    n: usize,
) -> i32 {
    let pa = a.cast::<u8>();
    let pb = b.cast::<u8>();
    let mut i = 0;
    while i < n {
        let x = unsafe { *pa.add(i) };
        let y = unsafe { *pb.add(i) };
        if x != y {
            return i32::from(x) - i32::from(y);
        }
        i += 1;
    }
    0
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn bcmp(
    a: *const core::ffi::c_void,
    b: *const core::ffi::c_void,
    n: usize,
) -> i32 {
    unsafe { memcmp(a, b, n) }
}

#[cfg(target_arch = "aarch64")]
#[unsafe(no_mangle)]
pub extern "C" fn getauxval(_kind: usize) -> usize {
    0
}

fn dispatch_command(
    hlcall_fd: usize,
    verb: &[u8],
    args: &[u8],
    result_buf: &mut [u8],
) -> (i32, usize) {
    match verb {
        b"compute_balanced" => workloads::run_compute_balanced(args, result_buf),
        b"compute_skewed" => workloads::run_compute_skewed(args, result_buf),
        b"proc_pipeline" => workloads::run_proc_pipeline(args, result_buf),
        b"proc_pipeline_exec" => workloads::run_proc_pipeline_exec(args, result_buf),
        b"proc_pipeline_pipe" => workloads::run_proc_pipeline_pipe(args, result_buf),
        b"host_io" => workloads::run_host_io(hlcall_fd, args, result_buf),
        b"host_net" => workloads::run_host_net(args, result_buf),
        b"host_net_tcp" => workloads::run_host_net_tcp(args, result_buf),
        b"host_net_tcp_pingpong" => workloads::run_host_net_tcp_pingpong(args, result_buf),
        b"mem_thp" => workloads::run_mem_thp(args, result_buf),
        b"futex_synch" => workloads::run_futex_synch(args, result_buf),
        b"stateful_step" => workloads::run_stateful_step(args, result_buf),
        b"move_init" => workloads::run_move_init(args, result_buf),
        b"move_epochs" => workloads::run_move_epochs(args, result_buf),
        b"move_shutdown" => workloads::run_move_shutdown(result_buf),
        b"idle_noop" => workloads::run_idle_noop(args, result_buf),
        _ => (-1, 0),
    }
}

#[repr(align(64))]
struct EntryTcb([usize; 64]);

extern "C" fn guest_entry(base: usize, dyn_ptr: *const Elf64Dyn, orig_sp: *const usize) -> ! {
    unsafe { relocate_pie(base, dyn_ptr) };

    let mut local_tcb = EntryTcb([0usize; 64]);
    let tp = (&raw mut local_tcb.0[32]) as usize;
    unsafe { write_volatile(tp as *mut usize, tp) };
    if !set_tls_tp(tp) {
        exit_process(102);
    }

    probe_cpu_features();

    if !orig_sp.is_null() {
        let argc = unsafe { read_volatile(orig_sp) };
        if argc >= 2 {
            let argv = unsafe { orig_sp.add(1).cast::<*const u8>() };
            let flag = unsafe { cstr_bytes(*argv.add(1)) };
            if flag == b"--stage-emit" && argc >= 4 {
                let Some(seed) = parse_u64(unsafe { cstr_bytes(*argv.add(2)) }) else {
                    exit_process(58);
                };
                let Some(nbytes) = parse_u64(unsafe { cstr_bytes(*argv.add(3)) }) else {
                    exit_process(59);
                };
                workloads::run_stage_emit_child(seed, nbytes);
            }
            if flag == b"--stage-transform" && argc >= 3 {
                let Some(seed) = parse_u64(unsafe { cstr_bytes(*argv.add(2)) }) else {
                    exit_process(60);
                };
                workloads::run_stage_transform_child(seed);
            }
            if flag == b"--stage-verify" {
                workloads::run_stage_verify_child();
            }
            if flag == b"--stage-noop" && argc >= 3 {
                let Some(seed) = parse_u64(unsafe { cstr_bytes(*argv.add(2)) }) else {
                    exit_process(61);
                };
                workloads::run_stage_noop_child(seed);
            }
            if flag == b"--stage-emit-loop" {
                workloads::run_stage_emit_loop_child();
            }
            if flag == b"--stage-transform-loop" {
                workloads::run_stage_transform_loop_child();
            }
            if flag == b"--stage-verify-loop" {
                workloads::run_stage_verify_loop_child();
            }
        }
    }

    let Ok(hlcall_fd) = open_path(b"/dev/hlcall\0", true) else {
        exit_process(103);
    };

    let mut cap = 0u64;
    if ioctl_u64(hlcall_fd, HLCALL_IOC_MAXLEN, &mut cap) < 0 || cap == 0 {
        exit_process(104);
    }
    let cap_len = cap as usize;

    let Ok(call_ptr) = mmap_anon(cap_len) else {
        exit_process(105);
    };
    let Ok(result_ptr) = mmap_anon(cap_len + 16) else {
        exit_process(106);
    };
    let call_buf = unsafe { core::slice::from_raw_parts_mut(call_ptr, cap_len) };
    let result_buf = unsafe { core::slice::from_raw_parts_mut(result_ptr, cap_len + 16) };

    loop {
        let n = read_some(hlcall_fd, call_buf);
        if n <= 0 {
            if n == 0 {
                continue;
            }
            exit_process(108);
        }
        let fc = &call_buf[..n as usize];
        let Some(fn_name) = fc_extract(fc, usize::MAX) else {
            let status = -1i32;
            let _ = write_all(hlcall_fd, &status.to_le_bytes());
            continue;
        };

        let (status, result_bytes) = if fn_name == b"Call" {
            match (fc_extract(fc, 0), fc_extract(fc, 1)) {
                (Some(verb), Some(input)) => dispatch_command(hlcall_fd, verb, input, result_buf),
                _ => (-1, 0),
            }
        } else if fn_name == b"Exec" || fn_name == b"GuestExec" {
            match fc_extract(fc, 0) {
                Some(line) => {
                    let (verb, rest) = split_ws(line);
                    dispatch_command(hlcall_fd, verb, rest, result_buf)
                }
                None => (-1, 0),
            }
        } else {
            (-1, 0)
        };

        if status != 0 {
            let _ = write_all(hlcall_fd, &status.to_le_bytes());
        } else if result_bytes > 0 && !write_all(hlcall_fd, &result_buf[..result_bytes]) {
            let fail = -1i32;
            let _ = write_all(hlcall_fd, &fail.to_le_bytes());
        }
    }
}
