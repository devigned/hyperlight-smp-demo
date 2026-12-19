// SPDX-License-Identifier: Apache-2.0

//! Low-level `#![no_std]` Linux (`x86_64` and `aarch64`) startup, POSIX wrappers,
//! and `/dev/hlcall` framing.

use core::arch::asm;
use core::hint::spin_loop;
use core::ptr::{read_volatile, write_volatile};
#[cfg(target_arch = "x86_64")]
use core::sync::atomic::AtomicU32;
use core::sync::atomic::{AtomicI32, AtomicUsize, Ordering};

pub const PAGE_SIZE: usize = 4096;
pub const STACK_BYTES: usize = 16 * PAGE_SIZE;

#[cfg(target_arch = "x86_64")]
const SYS_READ: usize = 0;
#[cfg(target_arch = "x86_64")]
const SYS_WRITE: usize = 1;
#[cfg(target_arch = "x86_64")]
const SYS_CLOSE: usize = 3;
#[cfg(target_arch = "x86_64")]
const SYS_FSTAT: usize = 5;
#[cfg(target_arch = "x86_64")]
const SYS_MMAP: usize = 9;
#[cfg(target_arch = "x86_64")]
const SYS_MUNMAP: usize = 11;
#[cfg(target_arch = "x86_64")]
const SYS_IOCTL: usize = 16;
#[cfg(target_arch = "x86_64")]
const SYS_PREAD64: usize = 17;
#[cfg(target_arch = "x86_64")]
const SYS_SCHED_YIELD: usize = 24;
#[cfg(target_arch = "x86_64")]
const SYS_MADVISE: usize = 28;
#[cfg(target_arch = "x86_64")]
const SYS_NANOSLEEP: usize = 35;
#[cfg(target_arch = "x86_64")]
const SYS_SOCKET: usize = 41;
#[cfg(target_arch = "x86_64")]
const SYS_CONNECT: usize = 42;
#[cfg(target_arch = "x86_64")]
const SYS_SENDTO: usize = 44;
#[cfg(target_arch = "x86_64")]
const SYS_RECVFROM: usize = 45;
#[cfg(target_arch = "x86_64")]
const SYS_SETSOCKOPT: usize = 54;
#[cfg(target_arch = "x86_64")]
const SYS_CLONE: usize = 56;
#[cfg(target_arch = "x86_64")]
const SYS_EXECVE: usize = 59;
#[cfg(target_arch = "x86_64")]
const SYS_EXIT: usize = 60;
#[cfg(target_arch = "x86_64")]
const SYS_WAIT4: usize = 61;
#[cfg(target_arch = "x86_64")]
const SYS_ARCH_PRCTL: usize = 158;
#[cfg(target_arch = "x86_64")]
const SYS_FUTEX: usize = 202;
#[cfg(target_arch = "x86_64")]
const SYS_CLOCK_GETTIME: usize = 228;
#[cfg(target_arch = "x86_64")]
const SYS_EXIT_GROUP: usize = 231;
#[cfg(target_arch = "x86_64")]
const SYS_EPOLL_CTL: usize = 233;
#[cfg(target_arch = "x86_64")]
const SYS_OPENAT: usize = 257;
#[cfg(target_arch = "x86_64")]
const SYS_EPOLL_PWAIT: usize = 281;
#[cfg(target_arch = "x86_64")]
const SYS_EPOLL_CREATE1: usize = 291;
#[cfg(target_arch = "x86_64")]
const SYS_DUP3: usize = 292;
#[cfg(target_arch = "x86_64")]
const SYS_PIPE2: usize = 293;

#[cfg(target_arch = "aarch64")]
const SYS_EPOLL_CREATE1: usize = 20;
#[cfg(target_arch = "aarch64")]
const SYS_EPOLL_CTL: usize = 21;
#[cfg(target_arch = "aarch64")]
const SYS_EPOLL_PWAIT: usize = 22;
#[cfg(target_arch = "aarch64")]
const SYS_DUP3: usize = 24;
#[cfg(target_arch = "aarch64")]
const SYS_IOCTL: usize = 29;
#[cfg(target_arch = "aarch64")]
const SYS_OPENAT: usize = 56;
#[cfg(target_arch = "aarch64")]
const SYS_CLOSE: usize = 57;
#[cfg(target_arch = "aarch64")]
const SYS_PIPE2: usize = 59;
#[cfg(target_arch = "aarch64")]
const SYS_READ: usize = 63;
#[cfg(target_arch = "aarch64")]
const SYS_WRITE: usize = 64;
#[cfg(target_arch = "aarch64")]
const SYS_PREAD64: usize = 67;
#[cfg(target_arch = "aarch64")]
const SYS_FSTAT: usize = 80;
#[cfg(target_arch = "aarch64")]
const SYS_EXIT: usize = 93;
#[cfg(target_arch = "aarch64")]
const SYS_EXIT_GROUP: usize = 94;
#[cfg(target_arch = "aarch64")]
const SYS_FUTEX: usize = 98;
#[cfg(target_arch = "aarch64")]
const SYS_NANOSLEEP: usize = 101;
#[cfg(target_arch = "aarch64")]
const SYS_CLOCK_GETTIME: usize = 113;
#[cfg(target_arch = "aarch64")]
const SYS_SCHED_YIELD: usize = 124;
#[cfg(target_arch = "aarch64")]
const SYS_SOCKET: usize = 198;
#[cfg(target_arch = "aarch64")]
const SYS_CONNECT: usize = 203;
#[cfg(target_arch = "aarch64")]
const SYS_SENDTO: usize = 206;
#[cfg(target_arch = "aarch64")]
const SYS_RECVFROM: usize = 207;
#[cfg(target_arch = "aarch64")]
const SYS_SETSOCKOPT: usize = 208;
#[cfg(target_arch = "aarch64")]
const SYS_MUNMAP: usize = 215;
#[cfg(target_arch = "aarch64")]
const SYS_CLONE: usize = 220;
#[cfg(target_arch = "aarch64")]
const SYS_EXECVE: usize = 221;
#[cfg(target_arch = "aarch64")]
const SYS_MMAP: usize = 222;
#[cfg(target_arch = "aarch64")]
const SYS_MADVISE: usize = 233;
#[cfg(target_arch = "aarch64")]
const SYS_WAIT4: usize = 260;

const AT_FDCWD: isize = -100;
const O_RDONLY: usize = 0;
const O_RDWR: usize = 2;
const O_CLOEXEC: usize = 0o200_0000;
pub const EINTR: isize = -4;
pub const EIO: isize = -5;
pub const EAGAIN: isize = -11;
const SIGCHLD: usize = 17;

const CLOCK_MONOTONIC: usize = 1;
const PROT_READ: usize = 1;
const PROT_WRITE: usize = 2;
const MAP_PRIVATE: usize = 0x02;
const MAP_ANONYMOUS: usize = 0x20;
const MADV_DONTNEED: usize = 4;
#[cfg(target_arch = "x86_64")]
pub const ARCH_SET_FS: usize = 0x1002;

const FUTEX_WAIT: usize = 0;
const FUTEX_WAKE: usize = 1;

const CLONE_VM: usize = 0x0000_0100;
const CLONE_FS: usize = 0x0000_0200;
const CLONE_FILES: usize = 0x0000_0400;
const CLONE_SIGHAND: usize = 0x0000_0800;
const CLONE_VFORK: usize = 0x0000_4000;
const CLONE_THREAD: usize = 0x0001_0000;
const CLONE_SYSVSEM: usize = 0x0004_0000;
const CLONE_SETTLS: usize = 0x0008_0000;
const CLONE_PARENT_SETTID: usize = 0x0010_0000;
const CLONE_CHILD_CLEARTID: usize = 0x0020_0000;

const VFORK_FLAGS: usize = CLONE_VM | CLONE_VFORK | SIGCHLD;
const THREAD_FLAGS: usize = CLONE_VM
    | CLONE_FS
    | CLONE_FILES
    | CLONE_SIGHAND
    | CLONE_THREAD
    | CLONE_SYSVSEM
    | CLONE_SETTLS
    | CLONE_PARENT_SETTID
    | CLONE_CHILD_CLEARTID;

pub const AF_INET: u16 = 2;
pub const SOCK_STREAM: usize = 1;
pub const SOCK_DGRAM: usize = 2;
const IPPROTO_TCP: usize = 6;
const TCP_NODELAY: usize = 1;
const MSG_DONTWAIT: usize = 0x40;

const EPOLL_CTL_ADD: usize = 1;
const EPOLLIN: u32 = 0x0001;
const EPOLLERR: u32 = 0x0008;
const EPOLLHUP: u32 = 0x0010;

pub const HLCALL_IOC_MAXLEN: usize = 0x8008_4801;
const HLCALL_IOC_HOSTCALL: usize = 0xc038_4803;
const HL_HOST_CALL_OK: u8 = 0;

#[cfg(target_arch = "x86_64")]
static HAS_RDTSCP: AtomicU32 = AtomicU32::new(0);

#[repr(C)]
pub struct Elf64Dyn {
    d_tag: i64,
    d_val: u64,
}

#[repr(C)]
struct Elf64Rela {
    r_offset: u64,
    r_info: u64,
    r_addend: i64,
}

#[repr(C)]
struct Timespec {
    tv_sec: i64,
    tv_nsec: i64,
}

#[repr(C)]
pub struct SockaddrIn {
    pub sin_family: u16,
    pub sin_port: u16,
    pub sin_addr: u32,
    pub sin_zero: [u8; 8],
}

#[repr(C)]
struct HlcallHostcall {
    name: *const u8,
    name_len: u64,
    args: *const u8,
    args_len: u64,
    out: *mut u8,
    out_cap: u64,
    out_len: u64,
}

#[repr(C)]
struct VforkExecArgs {
    stdin_fd: i32,
    stdout_fd: i32,
    path: *const u8,
    argv: *const *const u8,
    envp: *const *const u8,
}

#[repr(C)]
pub struct VforkFrame {
    args: VforkExecArgs,
    argv: [*const u8; 5],
    envp: [*const u8; 1],
    arg_s0: [u8; 24],
    arg_s1: [u8; 24],
}

#[inline(never)]
pub unsafe fn relocate_pie(base: usize, mut dyn_ptr: *const Elf64Dyn) {
    const DT_NULL: i64 = 0;
    const DT_RELA: i64 = 7;
    const DT_RELASZ: i64 = 8;
    const DT_RELAENT: i64 = 9;
    #[cfg(target_arch = "x86_64")]
    const R_RELATIVE: u64 = 8;
    #[cfg(target_arch = "aarch64")]
    const R_RELATIVE: u64 = 1027;

    if dyn_ptr.is_null() {
        return;
    }
    let mut rela_off = 0usize;
    let mut rela_sz = 0usize;
    let mut rela_ent = core::mem::size_of::<Elf64Rela>();
    loop {
        let d = unsafe { read_volatile(dyn_ptr) };
        if d.d_tag == DT_NULL {
            break;
        }
        match d.d_tag {
            DT_RELA => rela_off = d.d_val as usize,
            DT_RELASZ => rela_sz = d.d_val as usize,
            DT_RELAENT if d.d_val != 0 => rela_ent = d.d_val as usize,
            _ => {}
        }
        dyn_ptr = unsafe { dyn_ptr.add(1) };
    }
    if rela_sz == 0 || rela_ent < core::mem::size_of::<Elf64Rela>() {
        return;
    }
    let mut cur = base.wrapping_add(rela_off);
    let end = cur.wrapping_add(rela_sz);
    while cur < end {
        let r = unsafe { read_volatile(cur as *const Elf64Rela) };
        if (r.r_info & 0xffff_ffff) == R_RELATIVE {
            let slot = base.wrapping_add(r.r_offset as usize) as *mut usize;
            let val = (base as isize).wrapping_add(r.r_addend as isize) as usize;
            unsafe { write_volatile(slot, val) };
        }
        cur = cur.wrapping_add(rela_ent);
    }
}

#[cfg(target_arch = "x86_64")]
pub fn probe_cpu_features() {
    let max_ext: u32;
    unsafe {
        asm!(
            "push rbx",
            "mov eax, 0x80000000",
            "cpuid",
            "pop rbx",
            lateout("eax") max_ext,
            out("ecx") _,
            out("edx") _,
            options(preserves_flags),
        );
    }
    if max_ext >= 0x8000_0001 {
        let edx: u32;
        unsafe {
            asm!(
                "push rbx",
                "mov eax, 0x80000001",
                "cpuid",
                "pop rbx",
                out("eax") _,
                out("ecx") _,
                lateout("edx") edx,
                options(preserves_flags),
            );
        }
        if (edx & (1 << 27)) != 0 {
            HAS_RDTSCP.store(1, Ordering::Release);
        }
    }
}

#[cfg(target_arch = "aarch64")]
pub fn probe_cpu_features() {}

#[cfg(target_arch = "x86_64")]
#[inline(always)]
pub fn current_cpu(configured_vcpus: usize) -> u32 {
    if configured_vcpus <= 1 || HAS_RDTSCP.load(Ordering::Relaxed) == 0 {
        return 0;
    }
    let aux: u32;
    unsafe {
        asm!(
            "rdtscp",
            out("eax") _,
            out("edx") _,
            out("ecx") aux,
            options(nomem, nostack, preserves_flags),
        );
    }
    (aux & 0xff).min((configured_vcpus - 1) as u32)
}

#[cfg(target_arch = "aarch64")]
#[inline(always)]
pub fn current_cpu(configured_vcpus: usize) -> u32 {
    if configured_vcpus <= 1 {
        return 0;
    }
    let id: u64;
    unsafe {
        asm!(
            "mrs {id}, tpidrro_el0",
            id = out(reg) id,
            options(nomem, nostack, preserves_flags),
        );
    }
    ((id as u32) & 0xff).min((configured_vcpus - 1) as u32)
}

#[cfg(target_arch = "x86_64")]
#[inline(always)]
pub fn rdtsc_ordered() -> u64 {
    let lo: u32;
    let hi: u32;
    unsafe {
        asm!(
            "lfence",
            "rdtsc",
            out("eax") lo,
            out("edx") hi,
            options(nomem, nostack, preserves_flags),
        );
    }
    (u64::from(hi) << 32) | u64::from(lo)
}

#[cfg(target_arch = "aarch64")]
#[inline(always)]
pub fn rdtsc_ordered() -> u64 {
    let cnt: u64;
    unsafe {
        asm!(
            "isb",
            "mrs {cnt}, cntvct_el0",
            cnt = out(reg) cnt,
            options(nomem, nostack, preserves_flags),
        );
    }
    cnt
}

#[cfg(target_arch = "x86_64")]
#[inline(always)]
unsafe fn sc0(nr: usize) -> isize {
    let ret: isize;
    unsafe {
        asm!(
            "syscall",
            inlateout("rax") nr => ret,
            out("rcx") _,
            out("r11") _,
            options(nostack),
        );
    }
    ret
}

#[cfg(target_arch = "x86_64")]
#[inline(always)]
unsafe fn sc1(nr: usize, a0: usize) -> isize {
    let ret: isize;
    unsafe {
        asm!(
            "syscall",
            inlateout("rax") nr => ret,
            in("rdi") a0,
            out("rcx") _,
            out("r11") _,
            options(nostack),
        );
    }
    ret
}

#[cfg(target_arch = "x86_64")]
#[inline(always)]
unsafe fn sc2(nr: usize, a0: usize, a1: usize) -> isize {
    let ret: isize;
    unsafe {
        asm!(
            "syscall",
            inlateout("rax") nr => ret,
            in("rdi") a0,
            in("rsi") a1,
            out("rcx") _,
            out("r11") _,
            options(nostack),
        );
    }
    ret
}

#[cfg(target_arch = "x86_64")]
#[inline(always)]
unsafe fn sc3(nr: usize, a0: usize, a1: usize, a2: usize) -> isize {
    let ret: isize;
    unsafe {
        asm!(
            "syscall",
            inlateout("rax") nr => ret,
            in("rdi") a0,
            in("rsi") a1,
            in("rdx") a2,
            out("rcx") _,
            out("r11") _,
            options(nostack),
        );
    }
    ret
}

#[cfg(target_arch = "x86_64")]
#[inline(always)]
unsafe fn sc4(nr: usize, a0: usize, a1: usize, a2: usize, a3: usize) -> isize {
    let ret: isize;
    unsafe {
        asm!(
            "syscall",
            inlateout("rax") nr => ret,
            in("rdi") a0,
            in("rsi") a1,
            in("rdx") a2,
            in("r10") a3,
            out("rcx") _,
            out("r11") _,
            options(nostack),
        );
    }
    ret
}

#[cfg(target_arch = "x86_64")]
#[inline(always)]
unsafe fn sc6(
    nr: usize,
    a0: usize,
    a1: usize,
    a2: usize,
    a3: usize,
    a4: usize,
    a5: usize,
) -> isize {
    let ret: isize;
    unsafe {
        asm!(
            "syscall",
            inlateout("rax") nr => ret,
            in("rdi") a0,
            in("rsi") a1,
            in("rdx") a2,
            in("r10") a3,
            in("r8") a4,
            in("r9") a5,
            out("rcx") _,
            out("r11") _,
            options(nostack),
        );
    }
    ret
}

#[cfg(target_arch = "aarch64")]
#[inline(always)]
unsafe fn sc0(nr: usize) -> isize {
    let ret: isize;
    unsafe {
        asm!(
            "svc #0",
            in("x8") nr,
            lateout("x0") ret,
            options(nostack),
        );
    }
    ret
}

#[cfg(target_arch = "aarch64")]
#[inline(always)]
unsafe fn sc1(nr: usize, a0: usize) -> isize {
    let ret: isize;
    unsafe {
        asm!(
            "svc #0",
            in("x8") nr,
            inlateout("x0") a0 => ret,
            options(nostack),
        );
    }
    ret
}

#[cfg(target_arch = "aarch64")]
#[inline(always)]
unsafe fn sc2(nr: usize, a0: usize, a1: usize) -> isize {
    let ret: isize;
    unsafe {
        asm!(
            "svc #0",
            in("x8") nr,
            inlateout("x0") a0 => ret,
            in("x1") a1,
            options(nostack),
        );
    }
    ret
}

#[cfg(target_arch = "aarch64")]
#[inline(always)]
unsafe fn sc3(nr: usize, a0: usize, a1: usize, a2: usize) -> isize {
    let ret: isize;
    unsafe {
        asm!(
            "svc #0",
            in("x8") nr,
            inlateout("x0") a0 => ret,
            in("x1") a1,
            in("x2") a2,
            options(nostack),
        );
    }
    ret
}

#[cfg(target_arch = "aarch64")]
#[inline(always)]
unsafe fn sc4(nr: usize, a0: usize, a1: usize, a2: usize, a3: usize) -> isize {
    let ret: isize;
    unsafe {
        asm!(
            "svc #0",
            in("x8") nr,
            inlateout("x0") a0 => ret,
            in("x1") a1,
            in("x2") a2,
            in("x3") a3,
            options(nostack),
        );
    }
    ret
}

#[cfg(target_arch = "aarch64")]
#[inline(always)]
unsafe fn sc6(
    nr: usize,
    a0: usize,
    a1: usize,
    a2: usize,
    a3: usize,
    a4: usize,
    a5: usize,
) -> isize {
    let ret: isize;
    unsafe {
        asm!(
            "svc #0",
            in("x8") nr,
            inlateout("x0") a0 => ret,
            in("x1") a1,
            in("x2") a2,
            in("x3") a3,
            in("x4") a4,
            in("x5") a5,
            options(nostack),
        );
    }
    ret
}

#[cfg(target_arch = "x86_64")]
pub fn set_tls_tp(tp: usize) -> bool {
    unsafe { sc2(SYS_ARCH_PRCTL, ARCH_SET_FS, tp) >= 0 }
}

#[cfg(target_arch = "aarch64")]
pub fn set_tls_tp(tp: usize) -> bool {
    unsafe {
        asm!(
            "msr tpidr_el0, {tp}",
            tp = in(reg) tp,
            options(nomem, nostack, preserves_flags),
        );
    }
    true
}

pub fn exit_thread(code: i32) -> ! {
    unsafe {
        let _ = sc1(SYS_EXIT, code as usize);
    }
    loop {
        spin_loop();
    }
}

pub fn exit_process(code: i32) -> ! {
    unsafe {
        let _ = sc1(SYS_EXIT_GROUP, code as usize);
    }
    loop {
        spin_loop();
    }
}

pub fn yield_now() {
    unsafe {
        let _ = sc0(SYS_SCHED_YIELD);
    }
}

pub fn clock_monotonic_ns() -> u64 {
    let mut ts = Timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    let rc = unsafe { sc2(SYS_CLOCK_GETTIME, CLOCK_MONOTONIC, (&raw mut ts) as usize) };
    if rc < 0 {
        0
    } else {
        (ts.tv_sec as u64)
            .saturating_mul(1_000_000_000)
            .saturating_add(ts.tv_nsec as u64)
    }
}

pub fn nanosleep_ns(ns: i64) {
    let req = Timespec {
        tv_sec: ns / 1_000_000_000,
        tv_nsec: ns % 1_000_000_000,
    };
    unsafe {
        let _ = sc2(SYS_NANOSLEEP, (&raw const req) as usize, 0);
    }
}

pub fn mmap_anon(len: usize) -> Result<*mut u8, i32> {
    let rc = unsafe {
        sc6(
            SYS_MMAP,
            0,
            len,
            PROT_READ | PROT_WRITE,
            MAP_PRIVATE | MAP_ANONYMOUS,
            usize::MAX,
            0,
        )
    };
    if (-4095..0).contains(&rc) {
        Err((-rc) as i32)
    } else {
        Ok(rc as usize as *mut u8)
    }
}

pub fn munmap_anon(ptr: *mut u8, len: usize) -> Result<(), i32> {
    let rc = unsafe { sc2(SYS_MUNMAP, ptr as usize, len) };
    if rc < 0 { Err((-rc) as i32) } else { Ok(()) }
}

pub fn madvise_dontneed(ptr: *mut u8, len: usize) -> Result<(), i32> {
    let rc = unsafe { sc3(SYS_MADVISE, ptr as usize, len, MADV_DONTNEED) };
    if rc < 0 { Err((-rc) as i32) } else { Ok(()) }
}

pub fn futex_wait(word: &AtomicI32, expected: i32) {
    loop {
        if word.load(Ordering::Acquire) != expected {
            return;
        }
        let rc = unsafe {
            sc4(
                SYS_FUTEX,
                (word as *const AtomicI32) as usize,
                FUTEX_WAIT,
                expected as u32 as usize,
                0,
            )
        };
        if rc == 0 || rc == EAGAIN || rc != EINTR {
            return;
        }
    }
}

pub fn futex_wake(word: &AtomicI32, count: i32) {
    unsafe {
        let _ = sc3(
            SYS_FUTEX,
            (word as *const AtomicI32) as usize,
            FUTEX_WAKE,
            count as usize,
        );
    }
}

pub fn open_path(c_path: &[u8], rdwr: bool) -> Result<usize, isize> {
    let flags = if rdwr { O_RDWR } else { O_RDONLY } | O_CLOEXEC;
    let rc = unsafe {
        sc4(
            SYS_OPENAT,
            AT_FDCWD as usize,
            c_path.as_ptr() as usize,
            flags,
            0,
        )
    };
    if rc < 0 { Err(rc) } else { Ok(rc as usize) }
}

pub fn close_fd(fd: usize) -> isize {
    unsafe { sc1(SYS_CLOSE, fd) }
}

pub fn fstat_len(fd: usize) -> Result<u64, isize> {
    #[repr(C, align(16))]
    struct StatBuf([u8; 160]);
    let mut st = StatBuf([0u8; 160]);
    let rc = unsafe { sc2(SYS_FSTAT, fd, st.0.as_mut_ptr() as usize) };
    if rc < 0 {
        return Err(rc);
    }
    // Linux `x86_64` and `aarch64` `struct stat`: `st_size` is an `i64` at byte offset 48.
    let size = i64::from_le_bytes([
        st.0[48], st.0[49], st.0[50], st.0[51], st.0[52], st.0[53], st.0[54], st.0[55],
    ]);
    Ok(size.max(0) as u64)
}

pub fn ioctl_u64(fd: usize, req: usize, val: &mut u64) -> isize {
    unsafe { sc3(SYS_IOCTL, fd, req, (val as *mut u64) as usize) }
}

pub fn read_some(fd: usize, buf: &mut [u8]) -> isize {
    loop {
        let rc = unsafe { sc3(SYS_READ, fd, buf.as_mut_ptr() as usize, buf.len()) };
        if rc != EINTR {
            return rc;
        }
    }
}

pub fn read_exact(fd: usize, mut buf: &mut [u8]) -> bool {
    while !buf.is_empty() {
        let rc = read_some(fd, buf);
        if rc <= 0 {
            return false;
        }
        buf = &mut buf[rc as usize..];
    }
    true
}

pub fn read_to_end(fd: usize, out: &mut [u8]) -> Result<usize, isize> {
    let mut total = 0usize;
    while total < out.len() {
        let rc = read_some(fd, &mut out[total..]);
        if rc < 0 {
            return Err(rc);
        }
        if rc == 0 {
            break;
        }
        total += rc as usize;
    }
    Ok(total)
}

pub fn pread_exact(fd: usize, mut buf: &mut [u8], mut offset: u64) -> Result<usize, isize> {
    let mut total = 0usize;
    while !buf.is_empty() {
        let rc = unsafe {
            sc4(
                SYS_PREAD64,
                fd,
                buf.as_mut_ptr() as usize,
                buf.len(),
                offset as usize,
            )
        };
        if rc == EINTR {
            continue;
        }
        if rc < 0 {
            return Err(rc);
        }
        if rc == 0 {
            break;
        }
        let n = rc as usize;
        total += n;
        offset += n as u64;
        buf = &mut buf[n..];
    }
    Ok(total)
}

pub fn write_all(fd: usize, mut buf: &[u8]) -> bool {
    while !buf.is_empty() {
        let rc = unsafe { sc3(SYS_WRITE, fd, buf.as_ptr() as usize, buf.len()) };
        if rc == EINTR {
            continue;
        }
        if rc <= 0 {
            return false;
        }
        buf = &buf[rc as usize..];
    }
    true
}

pub fn pipe2_cloexec(fds: &mut [i32; 2]) -> isize {
    unsafe { sc2(SYS_PIPE2, fds.as_mut_ptr() as usize, O_CLOEXEC) }
}

pub fn tcp_socket() -> Result<usize, isize> {
    let rc = unsafe { sc3(SYS_SOCKET, AF_INET as usize, SOCK_STREAM, 0) };
    if rc < 0 { Err(rc) } else { Ok(rc as usize) }
}

pub fn tcp_set_nodelay(fd: usize) -> Result<(), isize> {
    let one: i32 = 1;
    let rc = unsafe {
        sc6(
            SYS_SETSOCKOPT,
            fd,
            IPPROTO_TCP,
            TCP_NODELAY,
            (&one as *const i32) as usize,
            core::mem::size_of::<i32>(),
            0,
        )
    };
    if rc < 0 { Err(rc) } else { Ok(()) }
}

pub fn tcp_connect(fd: usize, addr: &SockaddrIn) -> Result<(), isize> {
    loop {
        let rc = unsafe {
            sc3(
                SYS_CONNECT,
                fd,
                (addr as *const SockaddrIn) as usize,
                core::mem::size_of::<SockaddrIn>(),
            )
        };
        if rc == EINTR {
            continue;
        }
        if rc < 0 {
            return Err(rc);
        }
        return Ok(());
    }
}

#[cfg(target_arch = "x86_64")]
#[repr(C, packed)]
struct EpollEvent {
    events: u32,
    data: u64,
}

#[cfg(target_arch = "aarch64")]
#[repr(C)]
struct EpollEvent {
    events: u32,
    _pad: u32,
    data: u64,
}

pub fn tcp_recv_dontwait(fd: usize, buf: &mut [u8]) -> Result<usize, isize> {
    loop {
        let rc = unsafe {
            sc6(
                SYS_RECVFROM,
                fd,
                buf.as_mut_ptr() as usize,
                buf.len(),
                MSG_DONTWAIT,
                0,
                0,
            )
        };
        if rc == EINTR {
            continue;
        }
        if rc < 0 {
            return Err(rc);
        }
        return Ok(rc as usize);
    }
}

pub fn epoll_create1_cloexec() -> Result<usize, isize> {
    let rc = unsafe { sc1(SYS_EPOLL_CREATE1, O_CLOEXEC) };
    if rc < 0 { Err(rc) } else { Ok(rc as usize) }
}

pub fn epoll_ctl_add_in(epfd: usize, fd: usize) -> Result<(), isize> {
    #[cfg(target_arch = "x86_64")]
    let mut ev = EpollEvent {
        events: EPOLLIN | EPOLLERR | EPOLLHUP,
        data: fd as u64,
    };
    #[cfg(target_arch = "aarch64")]
    let mut ev = EpollEvent {
        events: EPOLLIN | EPOLLERR | EPOLLHUP,
        _pad: 0,
        data: fd as u64,
    };
    let rc = unsafe {
        sc4(
            SYS_EPOLL_CTL,
            epfd,
            EPOLL_CTL_ADD,
            fd,
            (&raw mut ev) as usize,
        )
    };
    if rc < 0 { Err(rc) } else { Ok(()) }
}

pub fn epoll_wait_in(epfd: usize, timeout_ms: isize) -> Result<(), isize> {
    #[cfg(target_arch = "x86_64")]
    let mut ev = EpollEvent { events: 0, data: 0 };
    #[cfg(target_arch = "aarch64")]
    let mut ev = EpollEvent {
        events: 0,
        _pad: 0,
        data: 0,
    };
    loop {
        let rc = unsafe {
            sc6(
                SYS_EPOLL_PWAIT,
                epfd,
                (&raw mut ev) as usize,
                1,
                timeout_ms as usize,
                0,
                8,
            )
        };
        if rc == EINTR {
            continue;
        }
        if rc <= 0 {
            return Err(if rc == 0 { EAGAIN } else { rc });
        }
        return Ok(());
    }
}

pub fn udp_socket() -> Result<usize, isize> {
    let rc = unsafe { sc3(SYS_SOCKET, AF_INET as usize, SOCK_DGRAM, 0) };
    if rc < 0 { Err(rc) } else { Ok(rc as usize) }
}

pub fn udp_sendto(fd: usize, buf: &[u8], addr: &SockaddrIn) -> Result<usize, isize> {
    loop {
        let rc = unsafe {
            sc6(
                SYS_SENDTO,
                fd,
                buf.as_ptr() as usize,
                buf.len(),
                0,
                (addr as *const SockaddrIn) as usize,
                core::mem::size_of::<SockaddrIn>(),
            )
        };
        if rc == EINTR {
            continue;
        }
        if rc < 0 {
            return Err(rc);
        }
        return Ok(rc as usize);
    }
}

pub fn udp_recvfrom(fd: usize, buf: &mut [u8]) -> Result<usize, isize> {
    loop {
        let rc = unsafe {
            sc6(
                SYS_RECVFROM,
                fd,
                buf.as_mut_ptr() as usize,
                buf.len(),
                0,
                0,
                0,
            )
        };
        if rc == EINTR {
            continue;
        }
        if rc < 0 {
            return Err(rc);
        }
        return Ok(rc as usize);
    }
}

pub fn waitpid_exact(pid: i32) -> Result<i32, i32> {
    let mut status = 0i32;
    loop {
        let rc = unsafe { sc4(SYS_WAIT4, pid as usize, (&raw mut status) as usize, 0, 0) };
        if rc == EINTR {
            continue;
        }
        if rc < 0 {
            return Err((-rc) as i32);
        }
        if (status & 0x7f) != 0 {
            return Err(200 + (status & 0x7f));
        }
        return Ok((status >> 8) & 0xff);
    }
}

pub fn ensure_stack(slot: &AtomicUsize, bytes: usize) -> usize {
    let mut base = slot.load(Ordering::Acquire);
    if base == 0 {
        let Ok(ptr) = mmap_anon(bytes + PAGE_SIZE) else {
            return 0;
        };
        base = ptr as usize;
        slot.store(base, Ordering::Release);
    }
    base
}

pub fn spawn_thread(
    stack_slot: &AtomicUsize,
    parent_tid: &AtomicI32,
    child_tid: &AtomicI32,
    entry: extern "C" fn(usize) -> !,
    arg: usize,
) -> bool {
    let base = ensure_stack(stack_slot, STACK_BYTES);
    if base == 0 {
        return false;
    }
    let stack_top = base + STACK_BYTES;
    // Place the TCB 64 bytes into the dedicated page above `stack_top` so both
    // x86-64 Variant II (`[tp]`) and AArch64 Variant I (`[tp..tp+16]`) have
    // clean zeroed padding disjoint from `[stack_top - 16 .. stack_top]`.
    let tcb_addr = stack_top + 64;
    unsafe {
        write_volatile(tcb_addr as *mut usize, tcb_addr);
        write_volatile((stack_top - 16) as *mut usize, arg);
        write_volatile((stack_top - 8) as *mut usize, entry as usize);
    }
    child_tid.store(1, Ordering::Release);
    #[cfg(target_arch = "x86_64")]
    let ret: isize = unsafe {
        let r: isize;
        asm!(
            "syscall",
            "test rax, rax",
            "jnz 2f",
            "xor ebp, ebp",
            "pop rdi",
            "pop rax",
            "call rax",
            "ud2",
            "2:",
            inlateout("rax") SYS_CLONE => r,
            in("rdi") THREAD_FLAGS,
            in("rsi") stack_top - 16,
            in("rdx") (parent_tid as *const AtomicI32) as usize,
            in("r10") (child_tid as *const AtomicI32) as usize,
            in("r8") tcb_addr,
            out("rcx") _,
            out("r11") _,
            options(nostack),
        );
        r
    };
    #[cfg(target_arch = "aarch64")]
    let ret: isize = unsafe {
        // Linux aarch64 `clone(flags, sp, parent_tid, tlsp, child_tid)` swaps
        // `tlsp` (`x3`) and `child_tid` (`x4`) relative to x86-64, and requires
        // `sp` (`x1`) to remain 16-byte aligned across child startup.
        let r: isize;
        asm!(
            "svc #0",
            "cbnz x0, 2f",
            "ldp x0, x9, [sp], #16",
            "mov x29, #0",
            "mov x30, #0",
            "blr x9",
            "brk #1",
            "2:",
            in("x8") SYS_CLONE,
            inlateout("x0") THREAD_FLAGS => r,
            in("x1") stack_top - 16,
            in("x2") (parent_tid as *const AtomicI32) as usize,
            in("x3") tcb_addr,
            in("x4") (child_tid as *const AtomicI32) as usize,
            options(nostack),
        );
        r
    };
    ret > 0
}

pub fn join_thread(child_tid: &AtomicI32) {
    loop {
        let cur = child_tid.load(Ordering::Acquire);
        if cur == 0 {
            break;
        }
        futex_wait(child_tid, cur);
    }
}

extern "C" fn vfork_child_trampoline(args: *const VforkExecArgs) -> ! {
    let a = unsafe { &*args };
    if a.stdin_fd >= 0 && a.stdin_fd != 0 && unsafe { sc3(SYS_DUP3, a.stdin_fd as usize, 0, 0) } < 0
    {
        exit_thread(121);
    }
    if a.stdout_fd >= 0
        && a.stdout_fd != 1
        && unsafe { sc3(SYS_DUP3, a.stdout_fd as usize, 1, 0) } < 0
    {
        exit_thread(122);
    }
    let rc = unsafe {
        sc3(
            SYS_EXECVE,
            a.path as usize,
            a.argv as usize,
            a.envp as usize,
        )
    };
    let code = if rc < 0 {
        ((-rc) as i32).clamp(1, 120)
    } else {
        127
    };
    exit_thread(code)
}

pub fn spawn_vfork_execve(
    vfork_stack_slot: &AtomicUsize,
    self_exe: &'static [u8],
    stdin_fd: i32,
    stdout_fd: i32,
    flag: &'static [u8],
    num0: Option<u64>,
    num1: Option<u64>,
) -> Result<i32, i32> {
    let vfork_bytes = 4 * PAGE_SIZE;
    let base = ensure_stack(vfork_stack_slot, vfork_bytes);
    if base == 0 {
        return Err(12);
    }
    let stack_top = base + vfork_bytes;
    let frame_addr = (stack_top - core::mem::size_of::<VforkFrame>() - 64) & !15;
    let child_sp = frame_addr - 16;
    let frame_ptr = frame_addr as *mut VforkFrame;

    unsafe {
        let mut s0 = [0u8; 24];
        let mut s1 = [0u8; 24];
        if let Some(v0) = num0 {
            format_u64_cstr(v0, &mut s0);
        }
        if let Some(v1) = num1 {
            format_u64_cstr(v1, &mut s1);
        }
        write_volatile(&raw mut (*frame_ptr).arg_s0, s0);
        write_volatile(&raw mut (*frame_ptr).arg_s1, s1);
        write_volatile(&raw mut (*frame_ptr).envp, [core::ptr::null()]);

        let mut argv: [*const u8; 5] = [core::ptr::null(); 5];
        argv[0] = self_exe.as_ptr();
        argv[1] = flag.as_ptr();
        let mut idx = 2usize;
        if num0.is_some() {
            argv[idx] = (&raw const (*frame_ptr).arg_s0).cast::<u8>();
            idx += 1;
        }
        if num1.is_some() {
            argv[idx] = (&raw const (*frame_ptr).arg_s1).cast::<u8>();
        }
        write_volatile(&raw mut (*frame_ptr).argv, argv);
        write_volatile(
            &raw mut (*frame_ptr).args,
            VforkExecArgs {
                stdin_fd,
                stdout_fd,
                path: self_exe.as_ptr(),
                argv: (&raw const (*frame_ptr).argv).cast::<*const u8>(),
                envp: (&raw const (*frame_ptr).envp).cast::<*const u8>(),
            },
        );
        write_volatile(
            child_sp as *mut usize,
            (&raw const (*frame_ptr).args) as usize,
        );
        let child_fn: extern "C" fn(*const VforkExecArgs) -> ! = vfork_child_trampoline;
        write_volatile((child_sp + 8) as *mut usize, child_fn as usize);
    }

    let mut retries = 0u32;
    let ret = loop {
        #[cfg(target_arch = "x86_64")]
        let r: isize = unsafe {
            let out_r: isize;
            asm!(
                "syscall",
                "test rax, rax",
                "jnz 2f",
                "xor ebp, ebp",
                "pop rdi",
                "pop rax",
                "call rax",
                "ud2",
                "2:",
                inlateout("rax") SYS_CLONE => out_r,
                in("rdi") VFORK_FLAGS,
                in("rsi") child_sp,
                in("rdx") 0usize,
                in("r10") 0usize,
                in("r8") 0usize,
                out("rcx") _,
                out("r11") _,
                options(nostack),
            );
            out_r
        };
        #[cfg(target_arch = "aarch64")]
        let r: isize = unsafe {
            let out_r: isize;
            asm!(
                "svc #0",
                "cbnz x0, 2f",
                "ldp x0, x9, [sp], #16",
                "mov x29, #0",
                "mov x30, #0",
                "blr x9",
                "brk #1",
                "2:",
                in("x8") SYS_CLONE,
                inlateout("x0") VFORK_FLAGS => out_r,
                in("x1") child_sp,
                in("x2") 0usize,
                in("x3") 0usize,
                in("x4") 0usize,
                options(nostack),
            );
            out_r
        };
        if r == EAGAIN && retries < 20_000 {
            retries += 1;
            yield_now();
            continue;
        }
        break r;
    };
    if ret <= 0 {
        Err((-ret) as i32)
    } else {
        Ok(ret as i32)
    }
}

pub fn hl_host_call<'a>(
    hlcall_fd: usize,
    name: &[u8],
    args: &[u8],
    reply_buf: &'a mut [u8],
) -> Result<&'a [u8], isize> {
    let mut hc = HlcallHostcall {
        name: name.as_ptr(),
        name_len: name.len() as u64,
        args: args.as_ptr(),
        args_len: args.len() as u64,
        out: reply_buf.as_mut_ptr(),
        out_cap: reply_buf.len() as u64,
        out_len: 0,
    };
    let rc = unsafe {
        sc3(
            SYS_IOCTL,
            hlcall_fd,
            HLCALL_IOC_HOSTCALL,
            (&raw mut hc) as usize,
        )
    };
    if rc < 0 {
        return Err(rc);
    }
    let n = hc.out_len as usize;
    if n < 1 || n > reply_buf.len() {
        return Err(-71);
    }
    if reply_buf[0] == HL_HOST_CALL_OK {
        Ok(&reply_buf[1..n])
    } else {
        Err(-1)
    }
}

pub fn set_result(result_buf: &mut [u8], payload: &[u8]) -> usize {
    let max_payload = result_buf.len().saturating_sub(4);
    let len = payload.len().min(max_payload);
    result_buf[0..4].copy_from_slice(&0i32.to_le_bytes());
    result_buf[4..4 + len].copy_from_slice(&payload[..len]);
    4 + len
}

// ── Postcard FunctionCall parser & text helpers ─────────────────────────

struct FcReader<'a> {
    buf: &'a [u8],
    pos: usize,
    failed: bool,
}

impl<'a> FcReader<'a> {
    fn new(buf: &'a [u8]) -> Self {
        Self {
            buf,
            pos: 0,
            failed: false,
        }
    }

    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        if self.failed || n > self.buf.len().saturating_sub(self.pos) {
            self.failed = true;
            return None;
        }
        let s = &self.buf[self.pos..self.pos + n];
        self.pos += n;
        Some(s)
    }

    fn uint(&mut self, bits: u32) -> u64 {
        let mut value = 0u64;
        let mut shift = 0u32;
        while shift < bits {
            let Some(b) = self.take(1) else {
                return 0;
            };
            let byte = b[0];
            if bits - shift < 7 && byte >= (1u8 << (bits - shift)) {
                break;
            }
            value |= u64::from(byte & 0x7f) << shift;
            if (byte & 0x80) == 0 {
                return value;
            }
            shift += 7;
        }
        self.failed = true;
        0
    }

    fn string(&mut self) -> Option<&'a [u8]> {
        let n = usize::try_from(self.uint(64)).ok()?;
        self.take(n)
    }
}

pub fn fc_extract(fc: &[u8], index: usize) -> Option<&[u8]> {
    let mut r = FcReader::new(fc);
    let mut found = None;
    let mut external = 0usize;

    let name = r.string()?;
    if index == usize::MAX {
        found = Some(name);
    }
    let kind = r.take(1)?;
    if kind[0] != 0 {
        return None;
    }
    let ret_count = r.uint(32);
    if r.failed || ret_count > 32 {
        return None;
    }
    for _ in 0..ret_count {
        if r.uint(32) > 10 || r.failed {
            return None;
        }
    }
    let count = usize::try_from(r.uint(64)).ok()?;
    if r.failed || count > fc.len().saturating_sub(r.pos) {
        return None;
    }
    let mut i = 0;
    while i < count {
        match r.uint(32) {
            0 | 1 => {
                let _ = r.uint(32);
            }
            2 | 3 => {
                let _ = r.uint(64);
            }
            4 => {
                let _ = r.take(4);
            }
            5 => {
                let _ = r.take(8);
            }
            6 => {
                let s = r.string()?;
                if i == index {
                    found = Some(s);
                }
            }
            7 => {
                let b = r.take(1)?;
                if b[0] > 1 {
                    return None;
                }
            }
            8 => {
                let bytes = usize::try_from(r.uint(64)).ok()?;
                let flag = r.take(1)?;
                if flag[0] > 1 || bytes > fc.len().saturating_sub(external) {
                    return None;
                }
                external += bytes;
            }
            _ => return None,
        }
        if r.failed {
            return None;
        }
        i += 1;
    }
    if r.failed || external != fc.len().saturating_sub(r.pos) {
        return None;
    }
    found
}

pub struct BufWriter<'a> {
    buf: &'a mut [u8],
    len: usize,
}

impl<'a> BufWriter<'a> {
    pub fn new(buf: &'a mut [u8]) -> Self {
        Self { buf, len: 0 }
    }

    pub fn push_bytes(&mut self, s: &[u8]) {
        let room = self.buf.len().saturating_sub(self.len);
        let n = s.len().min(room);
        self.buf[self.len..self.len + n].copy_from_slice(&s[..n]);
        self.len += n;
    }

    pub fn push_u64(&mut self, mut n: u64) {
        if n == 0 {
            self.push_bytes(b"0");
            return;
        }
        let mut tmp = [0u8; 20];
        let mut i = tmp.len();
        while n > 0 {
            i -= 1;
            tmp[i] = b'0' + (n % 10) as u8;
            n /= 10;
        }
        self.push_bytes(&tmp[i..]);
    }

    pub fn push_hex64(&mut self, mut n: u64) {
        const HEX: &[u8; 16] = b"0123456789abcdef";
        if n == 0 {
            self.push_bytes(b"0");
            return;
        }
        let mut tmp = [0u8; 16];
        let mut i = tmp.len();
        while n > 0 {
            i -= 1;
            tmp[i] = HEX[(n & 0xf) as usize];
            n >>= 4;
        }
        self.push_bytes(&tmp[i..]);
    }

    pub fn as_slice(&self) -> &[u8] {
        &self.buf[..self.len]
    }
}

pub fn trim_ws(mut s: &[u8]) -> &[u8] {
    while let Some((&b, rest)) = s.split_first() {
        if b.is_ascii_whitespace() {
            s = rest;
        } else {
            break;
        }
    }
    while let Some((&b, rest)) = s.split_last() {
        if b.is_ascii_whitespace() {
            s = rest;
        } else {
            break;
        }
    }
    s
}

pub fn split_ws(s: &[u8]) -> (&[u8], &[u8]) {
    let s = trim_ws(s);
    let mut i = 0;
    while i < s.len() && !s[i].is_ascii_whitespace() {
        i += 1;
    }
    (&s[..i], trim_ws(&s[i..]))
}

pub fn parse_u64(s: &[u8]) -> Option<u64> {
    let s = trim_ws(s);
    if s.is_empty() {
        return None;
    }
    let mut out = 0u64;
    let mut i = 0;
    while i < s.len() {
        let b = s[i];
        if !b.is_ascii_digit() {
            return None;
        }
        out = out.checked_mul(10)?.checked_add(u64::from(b - b'0'))?;
        i += 1;
    }
    Some(out)
}

pub fn format_u64_cstr(n: u64, buf: &mut [u8; 24]) {
    let mut w = BufWriter::new(&mut buf[..23]);
    w.push_u64(n);
    let len = w.as_slice().len();
    buf[len] = 0;
}

pub unsafe fn cstr_bytes<'a>(p: *const u8) -> &'a [u8] {
    if p.is_null() {
        return &[];
    }
    let mut len = 0usize;
    while unsafe { read_volatile(p.add(len)) } != 0 {
        len += 1;
    }
    unsafe { core::slice::from_raw_parts(p, len) }
}
