// SPDX-License-Identifier: Apache-2.0

//! Guest benchmark workloads for `1, 2, 4, 8` vCPUs over `/dev/hlcall`.

use core::hint::spin_loop;
use core::ptr::{read_volatile, write_volatile};
use core::sync::atomic::{AtomicI32, AtomicU32, AtomicU64, AtomicUsize, Ordering};

use crate::runtime::{
    AF_INET, BufWriter, EAGAIN, EIO, PAGE_SIZE, STACK_BYTES, SockaddrIn, clock_monotonic_ns,
    close_fd, current_cpu, ensure_stack, epoll_create1_cloexec, epoll_ctl_add_in, epoll_wait_in,
    exit_process, exit_thread, fstat_len, futex_wait, futex_wake, hl_host_call, join_thread,
    madvise_dontneed, mmap_anon, munmap_anon, nanosleep_ns, open_path, parse_u64, pipe2_cloexec,
    pread_exact, rdtsc_ordered, read_exact, read_some, read_to_end, set_result, spawn_thread,
    spawn_vfork_execve, split_ws, tcp_connect, tcp_recv_dontwait, tcp_set_nodelay, tcp_socket,
    udp_recvfrom, udp_sendto, udp_socket, waitpid_exact, write_all, yield_now,
};

pub const SELF_EXE: &[u8] = b"/usr/local/bin/smp_showcase_guest\0";

const MAX_VCPUS: usize = 8;
const MAX_SKEW_TASKS: usize = 4 * MAX_VCPUS; // 32
const MAX_PIPES: usize = 4;
const MAX_PIPE_SLOTS: usize = MAX_PIPES * 3; // 12
const MAX_PERSIST_PIPES: usize = 16;
const MAX_PERSIST_SLOTS: usize = MAX_PERSIST_PIPES * 3; // 48

const TILE_SIDE: usize = 64;
const TILE_PIXELS: usize = TILE_SIDE * TILE_SIDE;
const TILE_BYTES: usize = TILE_PIXELS * 4;
const MANDEL_MAX_ITER: u32 = 192;

const PIPELINE_STREAM_BYTES: u64 = 32_768;
const HOSTIO_CHUNK_BYTES: usize = 16_384;
const HOSTNET_DGRAM_BYTES: usize = 1024;

// ── Shared deterministic mixing primitives ──────────────────────────────

#[inline(always)]
fn mix64(mut z: u64) -> u64 {
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

#[inline(always)]
fn xorshift64(state: &mut u64) -> u64 {
    let mut x = *state;
    if x == 0 {
        x = 0x9e37_79b9_7f4a_7c15;
    }
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    *state = x;
    x
}

#[inline(always)]
fn fnv1a_bytes(bytes: &[u8]) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    let mut i = 0usize;
    while i < bytes.len() {
        h ^= u64::from(bytes[i]);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
        i += 1;
    }
    h
}

/// Fixed-point Q4.28 Mandelbrot tile kernel over `64x64` pixels.
/// Writes pixel escape signatures to `out_words` (when provided) and returns
/// `(order_independent_tile_digest, total_inner_ops)`.
fn render_mandelbrot_tile(tile_id: u64, mut out_words: Option<&mut [u32]>) -> (u64, u64) {
    // Sweep across the seahorse valley `[-0.82..-0.66, 0.08..0.24]` parameterized by `tile_id`.
    let band_x = ((tile_id % 16) as i64) * 0x0018_0000;
    let band_y = (((tile_id / 16) % 16) as i64) * 0x0018_0000;
    let x0_base: i64 = -0x0d20_0000 + band_x; // ~ -0.8203 in Q4.28
    let y0_base: i64 = 0x0140_0000 + band_y; // ~ +0.0781 in Q4.28
    let step: i64 = 0x0000_9800;

    let mut tile_hash = 0xcbf2_9ce4_8422_2325u64 ^ mix64(tile_id.wrapping_add(1));
    let mut ops = 0u64;

    let mut py = 0usize;
    while py < TILE_SIDE {
        let ci = y0_base + (py as i64) * step;
        let mut px = 0usize;
        while px < TILE_SIDE {
            let cr = x0_base + (px as i64) * step;
            let mut zr: i64 = 0;
            let mut zi: i64 = 0;
            let mut iter: u32 = 0;
            while iter < MANDEL_MAX_ITER {
                let zr2 = (zr * zr) >> 28;
                let zi2 = (zi * zi) >> 28;
                if zr2 + zi2 > (4i64 << 28) {
                    break;
                }
                zi = ((zr * zi) >> 27) + ci;
                zr = zr2 - zi2 + cr;
                iter += 1;
            }
            ops += u64::from(iter) + 1;
            let orbit_sig = (((zr as u64) >> 12) ^ ((zi as u64) >> 8)) as u32;
            let word = (iter << 20) ^ (orbit_sig & 0x000f_ffff);
            if let Some(ref mut slice) = out_words {
                slice[py * TILE_SIDE + px] = word;
            }
            tile_hash ^= u64::from(word);
            tile_hash = tile_hash.wrapping_mul(0x0000_0100_0000_01b3);
            px += 1;
        }
        py += 1;
    }

    (
        mix64(tile_hash ^ tile_id.wrapping_mul(0x9e37_79b9_7f4a_7c15)),
        ops,
    )
}

fn format_ok_line(
    result_buf: &mut [u8],
    cmd: &[u8],
    vcpus: usize,
    ns: u64,
    cycles: u64,
    ops: u64,
    bytes: u64,
    eio: u64,
    digest: u64,
    cpus: u32,
    extra: Option<(&[u8], u64)>,
) -> (i32, usize) {
    let mut line = [0u8; 320];
    let mut w = BufWriter::new(&mut line);
    w.push_bytes(b"ok cmd=");
    w.push_bytes(cmd);
    w.push_bytes(b" vcpus=");
    w.push_u64(vcpus as u64);
    w.push_bytes(b" ns=");
    w.push_u64(ns);
    w.push_bytes(b" cycles=");
    w.push_u64(cycles);
    w.push_bytes(b" ops=");
    w.push_u64(ops);
    w.push_bytes(b" bytes=");
    w.push_u64(bytes);
    w.push_bytes(b" eio=");
    w.push_u64(eio);
    w.push_bytes(b" digest=0x");
    w.push_hex64(digest);
    w.push_bytes(b" cpus=0x");
    w.push_hex64(u64::from(cpus));
    if let Some((k, v)) = extra {
        w.push_bytes(b" ");
        w.push_bytes(k);
        w.push_bytes(b"=");
        w.push_u64(v);
    }
    w.push_bytes(b"\n");
    let res_len = set_result(result_buf, w.as_slice());
    (0, res_len)
}

// ── 1. compute_balanced: parallel Mandelbrot + shared-memory digest ─────

static CB_STACKS: [AtomicUsize; MAX_VCPUS] = [const { AtomicUsize::new(0) }; MAX_VCPUS];
static CB_PTIDS: [AtomicI32; MAX_VCPUS] = [const { AtomicI32::new(0) }; MAX_VCPUS];
static CB_CTIDS: [AtomicI32; MAX_VCPUS] = [const { AtomicI32::new(0) }; MAX_VCPUS];

static CB_VCPUS: AtomicUsize = AtomicUsize::new(1);
static CB_TILES: AtomicUsize = AtomicUsize::new(0);
static CB_BUF_PTR: AtomicUsize = AtomicUsize::new(0);
static CB_DIGEST: AtomicU64 = AtomicU64::new(0);
static CB_OPS: AtomicU64 = AtomicU64::new(0);
static CB_CPUS: AtomicU32 = AtomicU32::new(0);

extern "C" fn cb_worker_entry(tid: usize) -> ! {
    let vcpus = CB_VCPUS.load(Ordering::Acquire);
    let tiles = CB_TILES.load(Ordering::Acquire);
    let base_ptr = CB_BUF_PTR.load(Ordering::Acquire) as *mut u32;
    let per_worker = tiles / vcpus;
    let start_tile = tid * per_worker;
    let end_tile = if tid + 1 == vcpus {
        tiles
    } else {
        start_tile + per_worker
    };

    CB_CPUS.fetch_or(1u32 << current_cpu(vcpus), Ordering::AcqRel);

    let mut local_digest = 0u64;
    let mut local_ops = 0u64;
    let mut t = start_tile;
    while t < end_tile {
        let slice =
            unsafe { core::slice::from_raw_parts_mut(base_ptr.add(t * TILE_PIXELS), TILE_PIXELS) };
        let (d, ops) = render_mandelbrot_tile(t as u64, Some(slice));
        local_digest ^= d;
        local_ops += ops;
        t += 1;
    }

    CB_CPUS.fetch_or(1u32 << current_cpu(vcpus), Ordering::AcqRel);
    CB_DIGEST.fetch_xor(local_digest, Ordering::AcqRel);
    CB_OPS.fetch_add(local_ops, Ordering::AcqRel);
    exit_thread(0)
}

pub fn run_compute_balanced(args: &[u8], result_buf: &mut [u8]) -> (i32, usize) {
    let (a0, a1) = split_ws(args);
    let Some(vcpus_u64) = parse_u64(a0) else {
        return (10, 0);
    };
    let tiles = parse_u64(a1).unwrap_or(64) as usize;
    let vcpus = vcpus_u64 as usize;
    if !(1..=MAX_VCPUS).contains(&vcpus) || tiles == 0 || !tiles.is_multiple_of(vcpus) {
        return (11, 0);
    }

    let total_bytes = tiles * TILE_BYTES;
    let Ok(buf_ptr) = mmap_anon(total_bytes) else {
        return (12, 0);
    };

    CB_VCPUS.store(vcpus, Ordering::Release);
    CB_TILES.store(tiles, Ordering::Release);
    CB_BUF_PTR.store(buf_ptr as usize, Ordering::Release);
    CB_DIGEST.store(0, Ordering::Release);
    CB_OPS.store(0, Ordering::Release);
    CB_CPUS.store(0, Ordering::Release);

    let t0_ns = clock_monotonic_ns();
    let t0_cyc = rdtsc_ordered();

    let mut w = 0usize;
    while w < vcpus {
        if !spawn_thread(
            &CB_STACKS[w],
            &CB_PTIDS[w],
            &CB_CTIDS[w],
            cb_worker_entry,
            w,
        ) {
            let mut j = 0;
            while j < w {
                join_thread(&CB_CTIDS[j]);
                j += 1;
            }
            let _ = munmap_anon(buf_ptr, total_bytes);
            return (13, 0);
        }
        w += 1;
    }
    w = 0;
    while w < vcpus {
        join_thread(&CB_CTIDS[w]);
        w += 1;
    }

    let dt_cyc = rdtsc_ordered().saturating_sub(t0_cyc);
    let dt_ns = clock_monotonic_ns().saturating_sub(t0_ns);

    let _ = munmap_anon(buf_ptr, total_bytes);

    format_ok_line(
        result_buf,
        b"compute_balanced",
        vcpus,
        dt_ns,
        dt_cyc,
        CB_OPS.load(Ordering::Acquire),
        total_bytes as u64,
        0,
        CB_DIGEST.load(Ordering::Acquire),
        CB_CPUS.load(Ordering::Acquire),
        None,
    )
}

// ── 2. compute_skewed: 4*vcpus tasks, every 4th task 16x heavier ────────

static SK_STACKS: [AtomicUsize; MAX_SKEW_TASKS] = [const { AtomicUsize::new(0) }; MAX_SKEW_TASKS];
static SK_PTIDS: [AtomicI32; MAX_SKEW_TASKS] = [const { AtomicI32::new(0) }; MAX_SKEW_TASKS];
static SK_CTIDS: [AtomicI32; MAX_SKEW_TASKS] = [const { AtomicI32::new(0) }; MAX_SKEW_TASKS];

static SK_VCPUS: AtomicUsize = AtomicUsize::new(1);
static SK_UNIT: AtomicUsize = AtomicUsize::new(1);
static SK_DIGEST: AtomicU64 = AtomicU64::new(0);
static SK_OPS: AtomicU64 = AtomicU64::new(0);
static SK_CPUS: AtomicU32 = AtomicU32::new(0);
static SK_CPU_TILES: [AtomicU64; MAX_VCPUS] = [const { AtomicU64::new(0) }; MAX_VCPUS];

extern "C" fn sk_task_entry(task_idx: usize) -> ! {
    let vcpus = SK_VCPUS.load(Ordering::Acquire);
    let unit = SK_UNIT.load(Ordering::Acquire);
    let group = task_idx / 4;
    let rem = task_idx % 4;
    let group_base = group * 19 * unit;
    let (start_tile, count) = if rem < 3 {
        (group_base + rem * unit, unit)
    } else {
        (group_base + 3 * unit, 16 * unit)
    };

    let mut local_digest = 0u64;
    let mut local_ops = 0u64;
    let mut t = 0usize;
    while t < count {
        let cur = current_cpu(vcpus) as usize;
        SK_CPUS.fetch_or(1u32 << cur, Ordering::Relaxed);
        SK_CPU_TILES[cur].fetch_add(1, Ordering::Relaxed);

        let (d, ops) = render_mandelbrot_tile((start_tile + t) as u64, None);
        local_digest ^= d;
        local_ops += ops;
        // Periodically yield on cooperative schedcoop so co-resident light/heavy
        // tasks on the same vCPU make fair forward progress.
        if (t & 3) == 3 {
            yield_now();
        }
        t += 1;
    }

    SK_CPUS.fetch_or(1u32 << current_cpu(vcpus), Ordering::AcqRel);
    SK_DIGEST.fetch_xor(local_digest, Ordering::AcqRel);
    SK_OPS.fetch_add(local_ops, Ordering::AcqRel);
    exit_thread(0)
}

pub fn run_compute_skewed(args: &[u8], result_buf: &mut [u8]) -> (i32, usize) {
    let (a0, a1) = split_ws(args);
    let Some(vcpus_u64) = parse_u64(a0) else {
        return (20, 0);
    };
    let base_units = parse_u64(a1).unwrap_or(8) as usize;
    let vcpus = vcpus_u64 as usize;
    if !(1..=MAX_VCPUS).contains(&vcpus) || base_units == 0 || !base_units.is_multiple_of(vcpus) {
        return (21, 0);
    }

    let unit = base_units / vcpus;
    let total_tasks = 4 * vcpus;
    let total_tiles = (19 * base_units) as u64;

    SK_VCPUS.store(vcpus, Ordering::Release);
    SK_UNIT.store(unit, Ordering::Release);
    SK_DIGEST.store(0, Ordering::Release);
    SK_OPS.store(0, Ordering::Release);
    SK_CPUS.store(0, Ordering::Release);
    let mut c = 0usize;
    while c < MAX_VCPUS {
        SK_CPU_TILES[c].store(0, Ordering::Release);
        c += 1;
    }

    let t0_ns = clock_monotonic_ns();
    let t0_cyc = rdtsc_ordered();

    let mut idx = 0usize;
    while idx < total_tasks {
        if !spawn_thread(
            &SK_STACKS[idx],
            &SK_PTIDS[idx],
            &SK_CTIDS[idx],
            sk_task_entry,
            idx,
        ) {
            let mut j = 0;
            while j < idx {
                join_thread(&SK_CTIDS[j]);
                j += 1;
            }
            return (22, 0);
        }
        idx += 1;
    }
    idx = 0;
    while idx < total_tasks {
        join_thread(&SK_CTIDS[idx]);
        idx += 1;
    }

    let dt_cyc = rdtsc_ordered().saturating_sub(t0_cyc);
    let dt_ns = clock_monotonic_ns().saturating_sub(t0_ns);

    let mut max_cpu_tiles = 0u64;
    c = 0;
    while c < vcpus {
        let got = SK_CPU_TILES[c].load(Ordering::Acquire);
        if got > max_cpu_tiles {
            max_cpu_tiles = got;
        }
        c += 1;
    }
    let max_cpu_pct = (max_cpu_tiles * 100) / total_tiles.max(1);

    format_ok_line(
        result_buf,
        b"compute_skewed",
        vcpus,
        dt_ns,
        dt_cyc,
        SK_OPS.load(Ordering::Acquire),
        total_tiles * (TILE_BYTES as u64),
        0,
        SK_DIGEST.load(Ordering::Acquire),
        SK_CPUS.load(Ordering::Acquire),
        Some((b"max_cpu_pct", max_cpu_pct)),
    )
}

// ── 3. proc_pipeline: lock-free concurrent vfork+execve 3-stage pipes ───

static PP_STACKS: [AtomicUsize; MAX_PIPE_SLOTS] = [const { AtomicUsize::new(0) }; MAX_PIPE_SLOTS];
static PP_VFORK_STACKS: [AtomicUsize; MAX_PIPE_SLOTS] =
    [const { AtomicUsize::new(0) }; MAX_PIPE_SLOTS];
static PP_PTIDS: [AtomicI32; MAX_PIPE_SLOTS] = [const { AtomicI32::new(0) }; MAX_PIPE_SLOTS];
static PP_CTIDS: [AtomicI32; MAX_PIPE_SLOTS] = [const { AtomicI32::new(0) }; MAX_PIPE_SLOTS];
static PP_KIND: [AtomicU32; MAX_PIPE_SLOTS] = [const { AtomicU32::new(0) }; MAX_PIPE_SLOTS];
static PP_STDIN: [AtomicI32; MAX_PIPE_SLOTS] = [const { AtomicI32::new(-1) }; MAX_PIPE_SLOTS];
static PP_STDOUT: [AtomicI32; MAX_PIPE_SLOTS] = [const { AtomicI32::new(-1) }; MAX_PIPE_SLOTS];
static PP_SEED: [AtomicU64; MAX_PIPE_SLOTS] = [const { AtomicU64::new(0) }; MAX_PIPE_SLOTS];
static PP_VCPUS: AtomicUsize = AtomicUsize::new(1);
static PP_CPUS: AtomicU32 = AtomicU32::new(0);
static PP_ERR: AtomicU64 = AtomicU64::new(0);

#[inline(always)]
fn transform_byte(b: u8, seed: u64, idx: u64) -> u8 {
    b.rotate_left(3) ^ ((seed as u8).wrapping_add((idx & 0xff) as u8))
}

fn expected_pipeline_fnv(seed: u64, nbytes: u64) -> u64 {
    let mut rng = seed;
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    let mut idx = 0u64;
    while idx < nbytes {
        let word = xorshift64(&mut rng).to_le_bytes();
        let mut k = 0usize;
        while k < 8 && idx < nbytes {
            let b = transform_byte(word[k], seed, idx);
            hash ^= u64::from(b);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
            idx += 1;
            k += 1;
        }
    }
    hash
}

pub fn run_stage_emit_child(seed: u64, nbytes: u64) -> ! {
    let cpu_mask = 1u32 << current_cpu(MAX_VCPUS);
    if !write_all(1, &cpu_mask.to_le_bytes()) {
        exit_process(50);
    }
    let mut rng = seed;
    let mut chunk = [0u8; 512];
    let mut sent = 0u64;
    while sent < nbytes {
        let want = ((nbytes - sent) as usize).min(chunk.len());
        let mut pos = 0usize;
        while pos < want {
            let word = xorshift64(&mut rng).to_le_bytes();
            let take = (want - pos).min(8);
            chunk[pos..pos + take].copy_from_slice(&word[..take]);
            pos += take;
        }
        if !write_all(1, &chunk[..want]) {
            exit_process(51);
        }
        sent += want as u64;
    }
    exit_process(0)
}

pub fn run_stage_transform_child(seed: u64) -> ! {
    let mut hdr = [0u8; 4];
    if !read_exact(0, &mut hdr) {
        exit_process(52);
    }
    let cpu_mask = u32::from_le_bytes(hdr) | (1u32 << current_cpu(MAX_VCPUS));
    if !write_all(1, &cpu_mask.to_le_bytes()) {
        exit_process(53);
    }
    let mut chunk = [0u8; 512];
    let mut idx = 0u64;
    loop {
        let n = read_some(0, &mut chunk);
        if n < 0 {
            exit_process(52);
        }
        if n == 0 {
            break;
        }
        let n = n as usize;
        let mut i = 0usize;
        while i < n {
            chunk[i] = transform_byte(chunk[i], seed, idx);
            idx += 1;
            i += 1;
        }
        if !write_all(1, &chunk[..n]) {
            exit_process(53);
        }
    }
    exit_process(0)
}

pub fn run_stage_verify_child() -> ! {
    let mut hdr = [0u8; 4];
    if !read_exact(0, &mut hdr) {
        exit_process(54);
    }
    let mut cpu_mask = u32::from_le_bytes(hdr) | (1u32 << current_cpu(MAX_VCPUS));
    let mut chunk = [0u8; 512];
    let mut total_bytes = 0u64;
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    loop {
        let n = read_some(0, &mut chunk);
        if n < 0 {
            exit_process(54);
        }
        if n == 0 {
            break;
        }
        let n = n as usize;
        let mut i = 0usize;
        while i < n {
            hash ^= u64::from(chunk[i]);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
            i += 1;
        }
        total_bytes += n as u64;
    }
    cpu_mask |= 1u32 << current_cpu(MAX_VCPUS);
    let mut out = [0u8; 20];
    out[0..8].copy_from_slice(&total_bytes.to_le_bytes());
    out[8..16].copy_from_slice(&hash.to_le_bytes());
    out[16..20].copy_from_slice(&cpu_mask.to_le_bytes());
    if !write_all(1, &out) {
        exit_process(55);
    }
    exit_process(0)
}

extern "C" fn pp_launcher_entry(slot: usize) -> ! {
    let vcpus = PP_VCPUS.load(Ordering::Acquire);
    PP_CPUS.fetch_or(1u32 << current_cpu(vcpus), Ordering::AcqRel);

    let kind = PP_KIND[slot].load(Ordering::Acquire);
    let stdin_fd = PP_STDIN[slot].swap(-1, Ordering::AcqRel);
    let stdout_fd = PP_STDOUT[slot].swap(-1, Ordering::AcqRel);
    let seed = PP_SEED[slot].load(Ordering::Acquire);

    let spawned = match kind {
        0 => spawn_vfork_execve(
            &PP_VFORK_STACKS[slot],
            SELF_EXE,
            stdin_fd,
            stdout_fd,
            b"--stage-emit\0",
            Some(seed),
            Some(PIPELINE_STREAM_BYTES),
        ),
        1 => spawn_vfork_execve(
            &PP_VFORK_STACKS[slot],
            SELF_EXE,
            stdin_fd,
            stdout_fd,
            b"--stage-transform\0",
            Some(seed),
            None,
        ),
        _ => spawn_vfork_execve(
            &PP_VFORK_STACKS[slot],
            SELF_EXE,
            stdin_fd,
            stdout_fd,
            b"--stage-verify\0",
            None,
            None,
        ),
    };

    if stdin_fd >= 0 {
        let _ = close_fd(stdin_fd as usize);
    }
    if stdout_fd >= 0 {
        let _ = close_fd(stdout_fd as usize);
    }

    match spawned {
        Ok(pid) => match waitpid_exact(pid) {
            Ok(0) => {}
            Ok(code) => {
                let _ = PP_ERR.compare_exchange(
                    0,
                    0x8100 | (code as u64),
                    Ordering::AcqRel,
                    Ordering::Acquire,
                );
            }
            Err(err) => {
                let _ = PP_ERR.compare_exchange(
                    0,
                    0x8200 | (err as u64),
                    Ordering::AcqRel,
                    Ordering::Acquire,
                );
            }
        },
        Err(err) => {
            let _ = PP_ERR.compare_exchange(
                0,
                0x8000 | (err as u64),
                Ordering::AcqRel,
                Ordering::Acquire,
            );
        }
    }

    PP_CPUS.fetch_or(1u32 << current_cpu(vcpus), Ordering::AcqRel);
    exit_thread(0)
}

fn close_unclaimed_pp_fds(count: usize) {
    let mut s = 0usize;
    while s < count {
        let infd = PP_STDIN[s].swap(-1, Ordering::AcqRel);
        if infd >= 0 {
            let _ = close_fd(infd as usize);
        }
        let outfd = PP_STDOUT[s].swap(-1, Ordering::AcqRel);
        if outfd >= 0 {
            let _ = close_fd(outfd as usize);
        }
        s += 1;
    }
}

pub fn run_proc_pipeline(args: &[u8], result_buf: &mut [u8]) -> (i32, usize) {
    let (a0, a1) = split_ws(args);
    let Some(vcpus_u64) = parse_u64(a0) else {
        return (30, 0);
    };
    let total_pipes = parse_u64(a1).unwrap_or(16) as usize;
    let vcpus = vcpus_u64 as usize;
    if !(1..=MAX_VCPUS).contains(&vcpus) || total_pipes == 0 {
        return (31, 0);
    }

    let max_wave_pipes = vcpus.min(MAX_PIPES);
    PP_VCPUS.store(vcpus, Ordering::Release);
    PP_CPUS.store(0, Ordering::Release);
    PP_ERR.store(0, Ordering::Release);

    let mut digest_xor = 0u64;
    let mut cpu_mask = 0u32;

    let t0_ns = clock_monotonic_ns();
    let t0_cyc = rdtsc_ordered();

    let mut base_pipe = 0usize;
    while base_pipe < total_pipes {
        let pipes_per_wave = (total_pipes - base_pipe).min(max_wave_pipes);
        let mut out_readers = [-1i32; MAX_PIPES];
        let mut seeds = [0u64; MAX_PIPES];
        let slots = pipes_per_wave * 3;

        let mut p = 0usize;
        while p < pipes_per_wave {
            let mut p_ab = [-1i32; 2];
            let mut p_bc = [-1i32; 2];
            let mut p_out = [-1i32; 2];
            if pipe2_cloexec(&mut p_ab) < 0
                || pipe2_cloexec(&mut p_bc) < 0
                || pipe2_cloexec(&mut p_out) < 0
            {
                close_unclaimed_pp_fds(p * 3);
                let mut r = 0;
                while r < p {
                    if out_readers[r] >= 0 {
                        let _ = close_fd(out_readers[r] as usize);
                    }
                    r += 1;
                }
                return (32, 0);
            }

            let seed = ((base_pipe + p + 1) as u64).wrapping_mul(0x517c_c1b7_2722_0a95);
            seeds[p] = seed;
            out_readers[p] = p_out[0];

            let s0 = p * 3;
            let s1 = s0 + 1;
            let s2 = s0 + 2;

            PP_KIND[s0].store(0, Ordering::Release);
            PP_STDIN[s0].store(-1, Ordering::Release);
            PP_STDOUT[s0].store(p_ab[1], Ordering::Release);
            PP_SEED[s0].store(seed, Ordering::Release);

            PP_KIND[s1].store(1, Ordering::Release);
            PP_STDIN[s1].store(p_ab[0], Ordering::Release);
            PP_STDOUT[s1].store(p_bc[1], Ordering::Release);
            PP_SEED[s1].store(seed, Ordering::Release);

            PP_KIND[s2].store(2, Ordering::Release);
            PP_STDIN[s2].store(p_bc[0], Ordering::Release);
            PP_STDOUT[s2].store(p_out[1], Ordering::Release);
            PP_SEED[s2].store(seed, Ordering::Release);

            p += 1;
        }

        let mut s = 0usize;
        while s < slots {
            if !spawn_thread(
                &PP_STACKS[s],
                &PP_PTIDS[s],
                &PP_CTIDS[s],
                pp_launcher_entry,
                s,
            ) {
                close_unclaimed_pp_fds(slots);
                let mut j = 0;
                while j < s {
                    join_thread(&PP_CTIDS[j]);
                    j += 1;
                }
                let mut r = 0;
                while r < pipes_per_wave {
                    if out_readers[r] >= 0 {
                        let _ = close_fd(out_readers[r] as usize);
                    }
                    r += 1;
                }
                return (33, 0);
            }
            s += 1;
        }

        p = 0;
        let mut wave_failed = false;
        while p < pipes_per_wave {
            let mut summary = [0u8; 20];
            let ok = read_to_end(out_readers[p] as usize, &mut summary).ok() == Some(20);
            let _ = close_fd(out_readers[p] as usize);
            if ok {
                let got_bytes = u64::from_le_bytes([
                    summary[0], summary[1], summary[2], summary[3], summary[4], summary[5],
                    summary[6], summary[7],
                ]);
                let got_fnv = u64::from_le_bytes([
                    summary[8],
                    summary[9],
                    summary[10],
                    summary[11],
                    summary[12],
                    summary[13],
                    summary[14],
                    summary[15],
                ]);
                let got_cpus =
                    u32::from_le_bytes([summary[16], summary[17], summary[18], summary[19]]);
                let want_fnv = expected_pipeline_fnv(seeds[p], PIPELINE_STREAM_BYTES);
                if got_bytes != PIPELINE_STREAM_BYTES || got_fnv != want_fnv {
                    wave_failed = true;
                } else {
                    digest_xor ^= mix64(got_fnv ^ seeds[p]);
                    cpu_mask |= if vcpus == 1 { 1 } else { got_cpus };
                }
            } else {
                wave_failed = true;
            }
            p += 1;
        }

        s = 0;
        while s < slots {
            join_thread(&PP_CTIDS[s]);
            s += 1;
        }

        if wave_failed || PP_ERR.load(Ordering::Acquire) != 0 {
            return (34, 0);
        }
        base_pipe += pipes_per_wave;
    }

    let dt_cyc = rdtsc_ordered().saturating_sub(t0_cyc);
    let dt_ns = clock_monotonic_ns().saturating_sub(t0_ns);
    cpu_mask |= PP_CPUS.load(Ordering::Acquire);

    format_ok_line(
        result_buf,
        b"proc_pipeline",
        vcpus,
        dt_ns,
        dt_cyc,
        total_pipes as u64,
        (total_pipes as u64) * PIPELINE_STREAM_BYTES,
        0,
        digest_xor,
        cpu_mask,
        None,
    )
}

// ── 3b. proc_pipeline_exec: 48 vfork+execve+exit cycles, zero pipe I/O ──

static PE_DIGEST: AtomicU64 = AtomicU64::new(0);

pub fn run_stage_noop_child(seed: u64) -> ! {
    let cpu = current_cpu(MAX_VCPUS) & 0x7;
    let tag = (mix64(seed) & 0x7) as u32;
    exit_process(192 + ((tag << 3) | cpu) as i32)
}

extern "C" fn pe_launcher_entry(slot: usize) -> ! {
    let vcpus = PP_VCPUS.load(Ordering::Acquire);
    PP_CPUS.fetch_or(1u32 << current_cpu(vcpus), Ordering::AcqRel);

    let stage_seed = PP_SEED[slot].load(Ordering::Acquire);
    let want_tag = (mix64(stage_seed) & 0x7) as i32;

    match spawn_vfork_execve(
        &PP_VFORK_STACKS[slot],
        SELF_EXE,
        -1,
        -1,
        b"--stage-noop\0",
        Some(stage_seed),
        None,
    ) {
        Ok(pid) => match waitpid_exact(pid) {
            Ok(code) if (192..=255).contains(&code) && (((code - 192) >> 3) & 0x7) == want_tag => {
                let child_cpu = ((code - 192) & 0x7) as u32;
                if vcpus > 1 {
                    PP_CPUS.fetch_or(1u32 << child_cpu, Ordering::AcqRel);
                }
                PE_DIGEST.fetch_xor(
                    mix64(stage_seed ^ 0xecec_5eed_0000_0048),
                    Ordering::AcqRel,
                );
            }
            Ok(code) => {
                let _ = PP_ERR.compare_exchange(
                    0,
                    0x8300 | (code as u64),
                    Ordering::AcqRel,
                    Ordering::Acquire,
                );
            }
            Err(err) => {
                let _ = PP_ERR.compare_exchange(
                    0,
                    0x8400 | (err as u64),
                    Ordering::AcqRel,
                    Ordering::Acquire,
                );
            }
        },
        Err(err) => {
            let _ = PP_ERR.compare_exchange(
                0,
                0x8500 | (err as u64),
                Ordering::AcqRel,
                Ordering::Acquire,
            );
        }
    }

    PP_CPUS.fetch_or(1u32 << current_cpu(vcpus), Ordering::AcqRel);
    exit_thread(0)
}

pub fn run_proc_pipeline_exec(args: &[u8], result_buf: &mut [u8]) -> (i32, usize) {
    let (a0, a1) = split_ws(args);
    let Some(vcpus_u64) = parse_u64(a0) else {
        return (30, 0);
    };
    let total_pipes = parse_u64(a1).unwrap_or(16) as usize;
    let vcpus = vcpus_u64 as usize;
    if !(1..=MAX_VCPUS).contains(&vcpus) || total_pipes == 0 {
        return (31, 0);
    }

    let max_wave_pipes = vcpus.min(MAX_PIPES);
    PP_VCPUS.store(vcpus, Ordering::Release);
    PP_CPUS.store(0, Ordering::Release);
    PP_ERR.store(0, Ordering::Release);
    PE_DIGEST.store(0, Ordering::Release);

    let t0_ns = clock_monotonic_ns();
    let t0_cyc = rdtsc_ordered();

    let mut base_pipe = 0usize;
    while base_pipe < total_pipes {
        let pipes_per_wave = (total_pipes - base_pipe).min(max_wave_pipes);
        let slots = pipes_per_wave * 3;

        let mut p = 0usize;
        while p < pipes_per_wave {
            let pipe_seed = ((base_pipe + p + 1) as u64).wrapping_mul(0x517c_c1b7_2722_0a95);
            let mut k = 0usize;
            while k < 3 {
                let stage_seed =
                    mix64(pipe_seed ^ ((k as u64 + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15)));
                PP_SEED[p * 3 + k].store(stage_seed, Ordering::Release);
                k += 1;
            }
            p += 1;
        }

        let mut s = 0usize;
        while s < slots {
            if !spawn_thread(
                &PP_STACKS[s],
                &PP_PTIDS[s],
                &PP_CTIDS[s],
                pe_launcher_entry,
                s,
            ) {
                let mut j = 0;
                while j < s {
                    join_thread(&PP_CTIDS[j]);
                    j += 1;
                }
                return (35, 0);
            }
            s += 1;
        }

        s = 0;
        while s < slots {
            join_thread(&PP_CTIDS[s]);
            s += 1;
        }

        if PP_ERR.load(Ordering::Acquire) != 0 {
            return (36, 0);
        }
        base_pipe += pipes_per_wave;
    }

    let dt_cyc = rdtsc_ordered().saturating_sub(t0_cyc);
    let dt_ns = clock_monotonic_ns().saturating_sub(t0_ns);
    let total_execs = (total_pipes * 3) as u64;

    format_ok_line(
        result_buf,
        b"proc_pipeline_exec",
        vcpus,
        dt_ns,
        dt_cyc,
        total_execs,
        0,
        0,
        PE_DIGEST.load(Ordering::Acquire),
        PP_CPUS.load(Ordering::Acquire),
        None,
    )
}

// ── 3c. proc_pipeline_pipe: 16 persistent 3-stage pipelines, zero vfork/execve in timed window ──

static PPIPE_ACTIVE_PIPES: AtomicUsize = AtomicUsize::new(0);
static PPIPE_ACTIVE_VCPUS: AtomicUsize = AtomicUsize::new(0);
static PPIPE_CMD_WR: [AtomicI32; MAX_PERSIST_PIPES] =
    [const { AtomicI32::new(-1) }; MAX_PERSIST_PIPES];
static PPIPE_OUT_RD: [AtomicI32; MAX_PERSIST_PIPES] =
    [const { AtomicI32::new(-1) }; MAX_PERSIST_PIPES];
static PPIPE_PIDS: [AtomicI32; MAX_PERSIST_SLOTS] =
    [const { AtomicI32::new(0) }; MAX_PERSIST_SLOTS];

pub fn run_stage_emit_loop_child() -> ! {
    let mut cmd = [0u8; 16];
    let mut chunk = [0u8; 512];
    loop {
        if !read_exact(0, &mut cmd) {
            exit_process(0);
        }
        let seed = u64::from_le_bytes([
            cmd[0], cmd[1], cmd[2], cmd[3], cmd[4], cmd[5], cmd[6], cmd[7],
        ]);
        let nbytes = u64::from_le_bytes([
            cmd[8], cmd[9], cmd[10], cmd[11], cmd[12], cmd[13], cmd[14], cmd[15],
        ]);
        let cpu_mask = 1u32 << current_cpu(MAX_VCPUS);
        let mut hdr = [0u8; 20];
        hdr[0..8].copy_from_slice(&seed.to_le_bytes());
        hdr[8..16].copy_from_slice(&nbytes.to_le_bytes());
        hdr[16..20].copy_from_slice(&cpu_mask.to_le_bytes());
        if !write_all(1, &hdr) {
            exit_process(50);
        }
        let mut rng = seed;
        let mut sent = 0u64;
        while sent < nbytes {
            let want = ((nbytes - sent) as usize).min(chunk.len());
            let mut pos = 0usize;
            while pos < want {
                let word = xorshift64(&mut rng).to_le_bytes();
                let take = (want - pos).min(8);
                chunk[pos..pos + take].copy_from_slice(&word[..take]);
                pos += take;
            }
            if !write_all(1, &chunk[..want]) {
                exit_process(51);
            }
            sent += want as u64;
        }
    }
}

pub fn run_stage_transform_loop_child() -> ! {
    let mut hdr_in = [0u8; 20];
    let mut chunk = [0u8; 512];
    loop {
        if !read_exact(0, &mut hdr_in) {
            exit_process(0);
        }
        let seed = u64::from_le_bytes([
            hdr_in[0], hdr_in[1], hdr_in[2], hdr_in[3], hdr_in[4], hdr_in[5], hdr_in[6], hdr_in[7],
        ]);
        let nbytes = u64::from_le_bytes([
            hdr_in[8], hdr_in[9], hdr_in[10], hdr_in[11], hdr_in[12], hdr_in[13], hdr_in[14],
            hdr_in[15],
        ]);
        let prev_cpus = u32::from_le_bytes([hdr_in[16], hdr_in[17], hdr_in[18], hdr_in[19]]);
        let cpu_mask = prev_cpus | (1u32 << current_cpu(MAX_VCPUS));
        let mut hdr_out = [0u8; 12];
        hdr_out[0..8].copy_from_slice(&nbytes.to_le_bytes());
        hdr_out[8..12].copy_from_slice(&cpu_mask.to_le_bytes());
        if !write_all(1, &hdr_out) {
            exit_process(53);
        }
        let mut idx = 0u64;
        while idx < nbytes {
            let want = ((nbytes - idx) as usize).min(chunk.len());
            let n = read_some(0, &mut chunk[..want]);
            if n <= 0 {
                exit_process(52);
            }
            let n = n as usize;
            let mut i = 0usize;
            while i < n {
                chunk[i] = transform_byte(chunk[i], seed, idx);
                idx += 1;
                i += 1;
            }
            if !write_all(1, &chunk[..n]) {
                exit_process(53);
            }
        }
    }
}

pub fn run_stage_verify_loop_child() -> ! {
    let mut hdr_in = [0u8; 12];
    let mut chunk = [0u8; 512];
    loop {
        if !read_exact(0, &mut hdr_in) {
            exit_process(0);
        }
        let nbytes = u64::from_le_bytes([
            hdr_in[0], hdr_in[1], hdr_in[2], hdr_in[3], hdr_in[4], hdr_in[5], hdr_in[6], hdr_in[7],
        ]);
        let prev_cpus = u32::from_le_bytes([hdr_in[8], hdr_in[9], hdr_in[10], hdr_in[11]]);
        let mut cpu_mask = prev_cpus | (1u32 << current_cpu(MAX_VCPUS));
        let mut total_bytes = 0u64;
        let mut hash = 0xcbf2_9ce4_8422_2325u64;
        while total_bytes < nbytes {
            let want = ((nbytes - total_bytes) as usize).min(chunk.len());
            let n = read_some(0, &mut chunk[..want]);
            if n <= 0 {
                exit_process(54);
            }
            let n = n as usize;
            let mut i = 0usize;
            while i < n {
                hash ^= u64::from(chunk[i]);
                hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
                i += 1;
            }
            total_bytes += n as u64;
        }
        cpu_mask |= 1u32 << current_cpu(MAX_VCPUS);
        let mut out = [0u8; 20];
        out[0..8].copy_from_slice(&total_bytes.to_le_bytes());
        out[8..16].copy_from_slice(&hash.to_le_bytes());
        out[16..20].copy_from_slice(&cpu_mask.to_le_bytes());
        if !write_all(1, &out) {
            exit_process(55);
        }
    }
}

fn teardown_persistent_pipelines() {
    let mut p = 0usize;
    while p < MAX_PERSIST_PIPES {
        let cmd_fd = PPIPE_CMD_WR[p].swap(-1, Ordering::AcqRel);
        if cmd_fd >= 0 {
            let _ = close_fd(cmd_fd as usize);
        }
        let out_fd = PPIPE_OUT_RD[p].swap(-1, Ordering::AcqRel);
        if out_fd >= 0 {
            let _ = close_fd(out_fd as usize);
        }
        p += 1;
    }
    let mut s = 0usize;
    while s < MAX_PERSIST_SLOTS {
        let pid = PPIPE_PIDS[s].swap(0, Ordering::AcqRel);
        if pid > 0 {
            let _ = waitpid_exact(pid);
        }
        s += 1;
    }
    PPIPE_ACTIVE_PIPES.store(0, Ordering::Release);
    PPIPE_ACTIVE_VCPUS.store(0, Ordering::Release);
}

fn ensure_persistent_pipelines(vcpus: usize, total_pipes: usize) -> bool {
    if PPIPE_ACTIVE_PIPES.load(Ordering::Acquire) == total_pipes
        && PPIPE_ACTIVE_VCPUS.load(Ordering::Acquire) == vcpus
    {
        return true;
    }
    teardown_persistent_pipelines();

    let mut p = 0usize;
    while p < total_pipes {
        let mut p_cmd = [-1i32; 2];
        let mut p_ab = [-1i32; 2];
        let mut p_bc = [-1i32; 2];
        let mut p_out = [-1i32; 2];
        if pipe2_cloexec(&mut p_cmd) < 0
            || pipe2_cloexec(&mut p_ab) < 0
            || pipe2_cloexec(&mut p_bc) < 0
            || pipe2_cloexec(&mut p_out) < 0
        {
            for fd in [
                p_cmd[0], p_cmd[1], p_ab[0], p_ab[1], p_bc[0], p_bc[1], p_out[0], p_out[1],
            ] {
                if fd >= 0 {
                    let _ = close_fd(fd as usize);
                }
            }
            teardown_persistent_pipelines();
            return false;
        }

        let r0 = spawn_vfork_execve(
            &PP_VFORK_STACKS[0],
            SELF_EXE,
            p_cmd[0],
            p_ab[1],
            b"--stage-emit-loop\0",
            None,
            None,
        );
        if let Ok(pid0) = r0 {
            PPIPE_PIDS[p * 3].store(pid0, Ordering::Release);
        }
        let r1 = if r0.is_ok() {
            spawn_vfork_execve(
                &PP_VFORK_STACKS[0],
                SELF_EXE,
                p_ab[0],
                p_bc[1],
                b"--stage-transform-loop\0",
                None,
                None,
            )
        } else {
            Err(1)
        };
        if let Ok(pid1) = r1 {
            PPIPE_PIDS[p * 3 + 1].store(pid1, Ordering::Release);
        }
        let r2 = if r1.is_ok() {
            spawn_vfork_execve(
                &PP_VFORK_STACKS[0],
                SELF_EXE,
                p_bc[0],
                p_out[1],
                b"--stage-verify-loop\0",
                None,
                None,
            )
        } else {
            Err(1)
        };
        if let Ok(pid2) = r2 {
            PPIPE_PIDS[p * 3 + 2].store(pid2, Ordering::Release);
        }

        let _ = close_fd(p_cmd[0] as usize);
        let _ = close_fd(p_ab[0] as usize);
        let _ = close_fd(p_ab[1] as usize);
        let _ = close_fd(p_bc[0] as usize);
        let _ = close_fd(p_bc[1] as usize);
        let _ = close_fd(p_out[1] as usize);

        PPIPE_CMD_WR[p].store(p_cmd[1], Ordering::Release);
        PPIPE_OUT_RD[p].store(p_out[0], Ordering::Release);

        if r2.is_err() {
            teardown_persistent_pipelines();
            return false;
        }
        p += 1;
    }

    PPIPE_ACTIVE_PIPES.store(total_pipes, Ordering::Release);
    PPIPE_ACTIVE_VCPUS.store(vcpus, Ordering::Release);
    true
}

pub fn run_proc_pipeline_pipe(args: &[u8], result_buf: &mut [u8]) -> (i32, usize) {
    let (a0, a1) = split_ws(args);
    let Some(vcpus_u64) = parse_u64(a0) else {
        return (30, 0);
    };
    let total_pipes = parse_u64(a1).unwrap_or(16) as usize;
    let vcpus = vcpus_u64 as usize;
    if !(1..=MAX_VCPUS).contains(&vcpus) || total_pipes == 0 || total_pipes > MAX_PERSIST_PIPES {
        return (31, 0);
    }

    if !ensure_persistent_pipelines(vcpus, total_pipes) {
        return (37, 0);
    }

    let max_wave_pipes = vcpus.min(MAX_PIPES);
    let mut digest_xor = 0u64;
    let mut cpu_mask = 1u32 << current_cpu(vcpus);

    let t0_ns = clock_monotonic_ns();
    let t0_cyc = rdtsc_ordered();

    let mut base_pipe = 0usize;
    while base_pipe < total_pipes {
        let pipes_per_wave = (total_pipes - base_pipe).min(max_wave_pipes);
        let mut seeds = [0u64; MAX_PIPES];

        let mut p = 0usize;
        while p < pipes_per_wave {
            let pipe_idx = base_pipe + p;
            let seed = ((pipe_idx + 1) as u64).wrapping_mul(0x517c_c1b7_2722_0a95);
            seeds[p] = seed;
            let cmd_fd = PPIPE_CMD_WR[pipe_idx].load(Ordering::Acquire);
            let mut req = [0u8; 16];
            req[0..8].copy_from_slice(&seed.to_le_bytes());
            req[8..16].copy_from_slice(&PIPELINE_STREAM_BYTES.to_le_bytes());
            if cmd_fd < 0 || !write_all(cmd_fd as usize, &req) {
                teardown_persistent_pipelines();
                return (38, 0);
            }
            p += 1;
        }

        p = 0;
        let mut wave_failed = false;
        while p < pipes_per_wave {
            let pipe_idx = base_pipe + p;
            let out_fd = PPIPE_OUT_RD[pipe_idx].load(Ordering::Acquire);
            let mut summary = [0u8; 20];
            if out_fd >= 0 && read_exact(out_fd as usize, &mut summary) {
                let got_bytes = u64::from_le_bytes([
                    summary[0], summary[1], summary[2], summary[3], summary[4], summary[5],
                    summary[6], summary[7],
                ]);
                let got_fnv = u64::from_le_bytes([
                    summary[8],
                    summary[9],
                    summary[10],
                    summary[11],
                    summary[12],
                    summary[13],
                    summary[14],
                    summary[15],
                ]);
                let got_cpus =
                    u32::from_le_bytes([summary[16], summary[17], summary[18], summary[19]]);
                let want_fnv = expected_pipeline_fnv(seeds[p], PIPELINE_STREAM_BYTES);
                if got_bytes != PIPELINE_STREAM_BYTES || got_fnv != want_fnv {
                    wave_failed = true;
                } else {
                    digest_xor ^= mix64(got_fnv ^ seeds[p]);
                    cpu_mask |= if vcpus == 1 { 1 } else { got_cpus };
                }
            } else {
                wave_failed = true;
            }
            p += 1;
        }

        if wave_failed {
            teardown_persistent_pipelines();
            return (39, 0);
        }
        base_pipe += pipes_per_wave;
    }

    let dt_cyc = rdtsc_ordered().saturating_sub(t0_cyc);
    let dt_ns = clock_monotonic_ns().saturating_sub(t0_ns);
    cpu_mask |= 1u32 << current_cpu(vcpus);

    format_ok_line(
        result_buf,
        b"proc_pipeline_pipe",
        vcpus,
        dt_ns,
        dt_cyc,
        total_pipes as u64,
        (total_pipes as u64) * PIPELINE_STREAM_BYTES,
        0,
        digest_xor,
        cpu_mask,
        None,
    )
}

// ── 4. host_io: concurrent per-vCPU hostfs pread/fstat + BSP HLCALL_IOC_HOSTCALL ──

const MAX_HIO_OPS: usize = 256;

const SHARD_PATHS: [&[u8]; 8] = [
    b"/mnt/hostio/shard_0.bin\0",
    b"/mnt/hostio/shard_1.bin\0",
    b"/mnt/hostio/shard_2.bin\0",
    b"/mnt/hostio/shard_3.bin\0",
    b"/mnt/hostio/shard_4.bin\0",
    b"/mnt/hostio/shard_5.bin\0",
    b"/mnt/hostio/shard_6.bin\0",
    b"/mnt/hostio/shard_7.bin\0",
];

static HIO_STACKS: [AtomicUsize; MAX_VCPUS] = [const { AtomicUsize::new(0) }; MAX_VCPUS];
static HIO_BUFS: [AtomicUsize; MAX_VCPUS] = [const { AtomicUsize::new(0) }; MAX_VCPUS];
static HIO_PTIDS: [AtomicI32; MAX_VCPUS] = [const { AtomicI32::new(0) }; MAX_VCPUS];
static HIO_CTIDS: [AtomicI32; MAX_VCPUS] = [const { AtomicI32::new(0) }; MAX_VCPUS];
static HIO_HASHES: [AtomicU64; MAX_HIO_OPS] = [const { AtomicU64::new(0) }; MAX_HIO_OPS];

static HIO_VCPUS: AtomicUsize = AtomicUsize::new(1);
static HIO_TOTAL_OPS: AtomicUsize = AtomicUsize::new(0);
static HIO_BYTES: AtomicU64 = AtomicU64::new(0);
static HIO_EIO: AtomicU64 = AtomicU64::new(0);
static HIO_ERR: AtomicU64 = AtomicU64::new(0);
static HIO_CPUS: AtomicU32 = AtomicU32::new(0);

extern "C" fn hio_worker_entry(tid: usize) -> ! {
    let vcpus = HIO_VCPUS.load(Ordering::Acquire);
    let total_ops = HIO_TOTAL_OPS.load(Ordering::Acquire);
    let buf_ptr = HIO_BUFS[tid].load(Ordering::Acquire) as *mut u8;
    let read_buf = unsafe { core::slice::from_raw_parts_mut(buf_ptr, HOSTIO_CHUNK_BYTES) };

    let per = total_ops / vcpus;
    let start = tid * per;
    let end = start + per;

    HIO_CPUS.fetch_or(1u32 << current_cpu(vcpus), Ordering::AcqRel);

    let mut local_bytes = 0u64;
    let mut op = start;
    while op < end {
        let shard = op & 7;
        let offset = (((op >> 3) & 3) * HOSTIO_CHUNK_BYTES) as u64;
        match open_path(SHARD_PATHS[shard], false) {
            Ok(fd) => {
                match fstat_len(fd) {
                    Ok(sz) if sz >= offset + (HOSTIO_CHUNK_BYTES as u64) => {}
                    Err(rc) => {
                        if rc == EIO {
                            HIO_EIO.fetch_add(1, Ordering::AcqRel);
                        }
                        HIO_ERR.store(1, Ordering::Release);
                        let _ = close_fd(fd);
                        break;
                    }
                    _ => {
                        HIO_ERR.store(2, Ordering::Release);
                        let _ = close_fd(fd);
                        break;
                    }
                }
                match pread_exact(fd, read_buf, offset) {
                    Ok(HOSTIO_CHUNK_BYTES) => {
                        local_bytes += HOSTIO_CHUNK_BYTES as u64;
                    }
                    Err(rc) => {
                        if rc == EIO {
                            HIO_EIO.fetch_add(1, Ordering::AcqRel);
                        }
                        HIO_ERR.store(3, Ordering::Release);
                        let _ = close_fd(fd);
                        break;
                    }
                    _ => {
                        HIO_ERR.store(4, Ordering::Release);
                        let _ = close_fd(fd);
                        break;
                    }
                }
                let _ = close_fd(fd);
            }
            Err(rc) => {
                if rc == EIO {
                    HIO_EIO.fetch_add(1, Ordering::AcqRel);
                }
                HIO_ERR.store(5, Ordering::Release);
                break;
            }
        }

        HIO_HASHES[op].store(fnv1a_bytes(read_buf), Ordering::Release);
        op += 1;
    }

    HIO_CPUS.fetch_or(1u32 << current_cpu(vcpus), Ordering::AcqRel);
    HIO_BYTES.fetch_add(local_bytes, Ordering::AcqRel);
    exit_thread(0)
}

pub fn run_host_io(hlcall_fd: usize, args: &[u8], result_buf: &mut [u8]) -> (i32, usize) {
    let (a0, a1) = split_ws(args);
    let Some(vcpus_u64) = parse_u64(a0) else {
        return (40, 0);
    };
    let total_ops = parse_u64(a1).unwrap_or(64) as usize;
    let vcpus = vcpus_u64 as usize;
    if !(1..=MAX_VCPUS).contains(&vcpus)
        || total_ops == 0
        || total_ops > MAX_HIO_OPS
        || !total_ops.is_multiple_of(vcpus)
    {
        return (41, 0);
    }

    let mut w = 0usize;
    while w < vcpus {
        if HIO_BUFS[w].load(Ordering::Acquire) == 0 {
            let Ok(p) = mmap_anon(HOSTIO_CHUNK_BYTES) else {
                return (42, 0);
            };
            HIO_BUFS[w].store(p as usize, Ordering::Release);
        }
        w += 1;
    }

    let mut idx = 0usize;
    while idx < total_ops {
        HIO_HASHES[idx].store(0, Ordering::Release);
        idx += 1;
    }

    HIO_VCPUS.store(vcpus, Ordering::Release);
    HIO_TOTAL_OPS.store(total_ops, Ordering::Release);
    HIO_BYTES.store(0, Ordering::Release);
    HIO_EIO.store(0, Ordering::Release);
    HIO_ERR.store(0, Ordering::Release);
    HIO_CPUS.store(0, Ordering::Release);

    let t0_ns = clock_monotonic_ns();
    let t0_cyc = rdtsc_ordered();

    w = 0;
    while w < vcpus {
        if !spawn_thread(
            &HIO_STACKS[w],
            &HIO_PTIDS[w],
            &HIO_CTIDS[w],
            hio_worker_entry,
            w,
        ) {
            let mut j = 0;
            while j < w {
                join_thread(&HIO_CTIDS[j]);
                j += 1;
            }
            return (43, 0);
        }
        w += 1;
    }

    // `/dev/hlcall` `HLCALL_IOC_HOSTCALL` is BSP-only (`lcpu_idx == 0`); invoke
    // `kv.hash` from this BSP reader thread concurrently while all `0..vcpus-1`
    // worker threads drive synchronous `hostfs` reads across `G2H[cpu]`.
    let mut reply_buf = [0u8; 128];
    let mut inflight_key = [0u8; 32];
    let mut ikw = BufWriter::new(&mut inflight_key);
    ikw.push_bytes(b"inflight:");
    ikw.push_u64(total_ops as u64);
    let inflight_tag = match hl_host_call(hlcall_fd, b"kv.hash", ikw.as_slice(), &mut reply_buf) {
        Ok(reply) => fnv1a_bytes(reply),
        Err(rc) => {
            if rc == EIO {
                HIO_EIO.fetch_add(1, Ordering::AcqRel);
            }
            w = 0;
            while w < vcpus {
                join_thread(&HIO_CTIDS[w]);
                w += 1;
            }
            return (44, 0);
        }
    };

    w = 0;
    while w < vcpus {
        join_thread(&HIO_CTIDS[w]);
        w += 1;
    }

    if HIO_ERR.load(Ordering::Acquire) != 0 {
        return (44, 0);
    }

    let mut fs_acc = 0u64;
    idx = 0;
    while idx < total_ops {
        let chunk_hash = HIO_HASHES[idx].load(Ordering::Acquire);
        fs_acc ^= mix64(chunk_hash ^ (idx as u64));
        idx += 1;
    }

    let mut final_key = [0u8; 40];
    let mut fkw = BufWriter::new(&mut final_key);
    fkw.push_bytes(b"final:");
    fkw.push_hex64(fs_acc);
    let final_tag = match hl_host_call(hlcall_fd, b"kv.hash", fkw.as_slice(), &mut reply_buf) {
        Ok(reply) => fnv1a_bytes(reply),
        Err(rc) => {
            if rc == EIO {
                HIO_EIO.fetch_add(1, Ordering::AcqRel);
            }
            return (45, 0);
        }
    };

    let dt_cyc = rdtsc_ordered().saturating_sub(t0_cyc);
    let dt_ns = clock_monotonic_ns().saturating_sub(t0_ns);
    let digest = mix64(fs_acc ^ inflight_tag ^ final_tag);

    format_ok_line(
        result_buf,
        b"host_io",
        vcpus,
        dt_ns,
        dt_cyc,
        total_ops as u64,
        HIO_BYTES.load(Ordering::Acquire),
        HIO_EIO.load(Ordering::Acquire),
        digest,
        HIO_CPUS.load(Ordering::Acquire),
        None,
    )
}

// ── 5. host_net: concurrent AP UDP loopback datagram round-trips ────────

static HNET_STACKS: [AtomicUsize; MAX_VCPUS] = [const { AtomicUsize::new(0) }; MAX_VCPUS];
static HNET_PTIDS: [AtomicI32; MAX_VCPUS] = [const { AtomicI32::new(0) }; MAX_VCPUS];
static HNET_CTIDS: [AtomicI32; MAX_VCPUS] = [const { AtomicI32::new(0) }; MAX_VCPUS];

static HNET_VCPUS: AtomicUsize = AtomicUsize::new(1);
static HNET_PORT: AtomicU32 = AtomicU32::new(0);
static HNET_TOTAL: AtomicUsize = AtomicUsize::new(0);
static HNET_GO: AtomicU32 = AtomicU32::new(0);
static HNET_DIGEST: AtomicU64 = AtomicU64::new(0);
static HNET_BYTES: AtomicU64 = AtomicU64::new(0);
static HNET_ERRS: AtomicU64 = AtomicU64::new(0);
static HNET_CPUS: AtomicU32 = AtomicU32::new(0);

fn hnet_run_slice(tid: usize) {
    let vcpus = HNET_VCPUS.load(Ordering::Acquire);
    let port = HNET_PORT.load(Ordering::Acquire) as u16;
    let total = HNET_TOTAL.load(Ordering::Acquire);
    let per = total / vcpus;
    let start = tid * per;
    let end = start + per;

    HNET_CPUS.fetch_or(1u32 << current_cpu(vcpus), Ordering::AcqRel);

    let sock = match udp_socket() {
        Ok(fd) => fd,
        Err(_) => {
            HNET_ERRS.fetch_add(1, Ordering::AcqRel);
            return;
        }
    };

    let dest = SockaddrIn {
        sin_family: AF_INET,
        sin_port: port.to_be(),
        sin_addr: 0x7f00_0001u32.to_be(),
        sin_zero: [0u8; 8],
    };

    let mut tx = [0u8; HOSTNET_DGRAM_BYTES];
    let mut rx = [0u8; HOSTNET_DGRAM_BYTES];
    let mut local_digest = 0u64;
    let mut local_bytes = 0u64;

    let mut seq = start;
    while seq < end {
        tx[0..4].copy_from_slice(&(seq as u32).to_le_bytes());
        let mut i = 4usize;
        while i < HOSTNET_DGRAM_BYTES {
            tx[i] = ((seq * 29 + i * 17 + 11) & 0xff) as u8;
            i += 1;
        }
        if udp_sendto(sock, &tx, &dest) != Ok(HOSTNET_DGRAM_BYTES) {
            HNET_ERRS.fetch_add(1, Ordering::AcqRel);
            break;
        }
        if udp_recvfrom(sock, &mut rx) != Ok(HOSTNET_DGRAM_BYTES) || rx != tx {
            HNET_ERRS.fetch_add(1, Ordering::AcqRel);
            break;
        }
        local_bytes += (2 * HOSTNET_DGRAM_BYTES) as u64;
        local_digest ^= mix64(fnv1a_bytes(&rx) ^ (seq as u64));
        seq += 1;
    }

    let _ = close_fd(sock);
    HNET_CPUS.fetch_or(1u32 << current_cpu(vcpus), Ordering::AcqRel);
    HNET_DIGEST.fetch_xor(local_digest, Ordering::AcqRel);
    HNET_BYTES.fetch_add(local_bytes, Ordering::AcqRel);
}

extern "C" fn hnet_worker_entry(tid: usize) -> ! {
    let mut spins = 0u32;
    loop {
        let go = HNET_GO.load(Ordering::Acquire);
        if go != 0 {
            if go == 1 {
                hnet_run_slice(tid);
            }
            exit_thread(0);
        }
        spin_loop();
        spins += 1;
        if spins > 2_000_000 {
            yield_now();
            spins = 0;
        }
    }
}

pub fn run_host_net(args: &[u8], result_buf: &mut [u8]) -> (i32, usize) {
    let (a0, rest) = split_ws(args);
    let (a1, a2) = split_ws(rest);
    let (Some(vcpus_u64), Some(port_u64)) = (parse_u64(a0), parse_u64(a1)) else {
        return (50, 0);
    };
    let total = parse_u64(a2).unwrap_or(64) as usize;
    let vcpus = vcpus_u64 as usize;
    if !(1..=MAX_VCPUS).contains(&vcpus)
        || port_u64 == 0
        || port_u64 > 65_535
        || total == 0
        || !total.is_multiple_of(vcpus)
    {
        return (51, 0);
    }

    let mut w = 1usize;
    while w < vcpus {
        if ensure_stack(&HNET_STACKS[w], STACK_BYTES) == 0 {
            return (52, 0);
        }
        w += 1;
    }

    HNET_VCPUS.store(vcpus, Ordering::Release);
    HNET_PORT.store(port_u64 as u32, Ordering::Release);
    HNET_TOTAL.store(total, Ordering::Release);
    HNET_GO.store(0, Ordering::Release);
    HNET_DIGEST.store(0, Ordering::Release);
    HNET_BYTES.store(0, Ordering::Release);
    HNET_ERRS.store(0, Ordering::Release);
    HNET_CPUS.store(0, Ordering::Release);

    let t0_ns = clock_monotonic_ns();
    let t0_cyc = rdtsc_ordered();

    w = 1;
    while w < vcpus {
        if !spawn_thread(
            &HNET_STACKS[w],
            &HNET_PTIDS[w],
            &HNET_CTIDS[w],
            hnet_worker_entry,
            w,
        ) {
            HNET_GO.store(2, Ordering::Release);
            let mut j = 1;
            while j < w {
                join_thread(&HNET_CTIDS[j]);
                j += 1;
            }
            return (52, 0);
        }
        w += 1;
    }
    HNET_GO.store(1, Ordering::Release);
    hnet_run_slice(0);
    w = 1;
    while w < vcpus {
        join_thread(&HNET_CTIDS[w]);
        w += 1;
    }

    let dt_cyc = rdtsc_ordered().saturating_sub(t0_cyc);
    let dt_ns = clock_monotonic_ns().saturating_sub(t0_ns);

    if HNET_ERRS.load(Ordering::Acquire) != 0 {
        return (53, 0);
    }

    format_ok_line(
        result_buf,
        b"host_net",
        vcpus,
        dt_ns,
        dt_cyc,
        total as u64,
        HNET_BYTES.load(Ordering::Acquire),
        0,
        HNET_DIGEST.load(Ordering::Acquire),
        HNET_CPUS.load(Ordering::Acquire),
        None,
    )
}

// ── 5b. host_net_tcp: concurrent SOCK_STREAM TCP loopback stream echo (HostSockRing) ──

const TCP_FRAME_BYTES: usize = 1024;
const TCP_BATCH_FRAMES: usize = 16; // 16 x 1 KiB pipelined writes/reads per 16 KiB burst
const TCP_WORKER_SCRATCH_BYTES: usize = 2 * TCP_BATCH_FRAMES * TCP_FRAME_BYTES; // 32 KiB

static HTCP_STACKS: [AtomicUsize; MAX_VCPUS] = [const { AtomicUsize::new(0) }; MAX_VCPUS];
static HTCP_BUFS: [AtomicUsize; MAX_VCPUS] = [const { AtomicUsize::new(0) }; MAX_VCPUS];
static HTCP_PTIDS: [AtomicI32; MAX_VCPUS] = [const { AtomicI32::new(0) }; MAX_VCPUS];
static HTCP_CTIDS: [AtomicI32; MAX_VCPUS] = [const { AtomicI32::new(0) }; MAX_VCPUS];

static HTCP_VCPUS: AtomicUsize = AtomicUsize::new(1);
static HTCP_PORT: AtomicU32 = AtomicU32::new(0);
static HTCP_TOTAL: AtomicUsize = AtomicUsize::new(0);
static HTCP_GO: AtomicU32 = AtomicU32::new(0);
static HTCP_DIGEST: AtomicU64 = AtomicU64::new(0);
static HTCP_BYTES: AtomicU64 = AtomicU64::new(0);
static HTCP_ERRS: AtomicU64 = AtomicU64::new(0);
static HTCP_CPUS: AtomicU32 = AtomicU32::new(0);

fn htcp_run_slice(tid: usize) {
    let vcpus = HTCP_VCPUS.load(Ordering::Acquire);
    let port = HTCP_PORT.load(Ordering::Acquire) as u16;
    let total = HTCP_TOTAL.load(Ordering::Acquire);
    let per = total / vcpus;
    let start = tid * per;
    let end = start + per;

    HTCP_CPUS.fetch_or(1u32 << current_cpu(vcpus), Ordering::AcqRel);

    let buf_ptr = HTCP_BUFS[tid].load(Ordering::Acquire) as *mut u8;
    if buf_ptr.is_null() {
        HTCP_ERRS.fetch_add(1, Ordering::AcqRel);
        return;
    }
    let half = TCP_BATCH_FRAMES * TCP_FRAME_BYTES;
    let (tx_all, rx_all) = unsafe {
        (
            core::slice::from_raw_parts_mut(buf_ptr, half),
            core::slice::from_raw_parts_mut(buf_ptr.add(half), half),
        )
    };

    let sock = match tcp_socket() {
        Ok(fd) => fd,
        Err(_) => {
            HTCP_ERRS.fetch_add(1, Ordering::AcqRel);
            return;
        }
    };

    let dest = SockaddrIn {
        sin_family: AF_INET,
        sin_port: port.to_be(),
        sin_addr: 0x7f00_0001u32.to_be(),
        sin_zero: [0u8; 8],
    };

    if tcp_connect(sock, &dest).is_err() {
        let _ = close_fd(sock);
        HTCP_ERRS.fetch_add(1, Ordering::AcqRel);
        return;
    }

    let mut local_digest = 0u64;
    let mut local_bytes = 0u64;
    let mut seq = start;
    while seq < end {
        let batch = (end - seq).min(TCP_BATCH_FRAMES);
        let batch_bytes = batch * TCP_FRAME_BYTES;
        let mut write_ok = true;
        let mut b = 0usize;
        while b < batch {
            let fseq = seq + b;
            let frame = &mut tx_all[b * TCP_FRAME_BYTES..(b + 1) * TCP_FRAME_BYTES];
            frame[0..4].copy_from_slice(&(fseq as u32).to_le_bytes());
            let mut i = 4usize;
            while i < TCP_FRAME_BYTES {
                frame[i] = ((fseq * 31 + i * 13 + 7) & 0xff) as u8;
                i += 1;
            }
            if !write_all(sock, frame) {
                write_ok = false;
                break;
            }
            b += 1;
        }
        if !write_ok {
            HTCP_ERRS.fetch_add(1, Ordering::AcqRel);
            break;
        }

        let mut read_ok = true;
        b = 0;
        while b < batch {
            let rxf = &mut rx_all[b * TCP_FRAME_BYTES..(b + 1) * TCP_FRAME_BYTES];
            if !read_exact(sock, rxf) {
                read_ok = false;
                break;
            }
            b += 1;
        }
        if !read_ok || rx_all[..batch_bytes] != tx_all[..batch_bytes] {
            HTCP_ERRS.fetch_add(1, Ordering::AcqRel);
            break;
        }

        b = 0;
        while b < batch {
            let fseq = seq + b;
            let rxf = &rx_all[b * TCP_FRAME_BYTES..(b + 1) * TCP_FRAME_BYTES];
            local_digest ^= mix64(fnv1a_bytes(rxf) ^ (fseq as u64));
            b += 1;
        }
        local_bytes += (2 * batch_bytes) as u64;
        seq += batch;
    }

    let _ = close_fd(sock);
    HTCP_CPUS.fetch_or(1u32 << current_cpu(vcpus), Ordering::AcqRel);
    HTCP_DIGEST.fetch_xor(local_digest, Ordering::AcqRel);
    HTCP_BYTES.fetch_add(local_bytes, Ordering::AcqRel);
}

extern "C" fn htcp_worker_entry(tid: usize) -> ! {
    let mut spins = 0u32;
    loop {
        let go = HTCP_GO.load(Ordering::Acquire);
        if go != 0 {
            if go == 1 {
                htcp_run_slice(tid);
            }
            exit_thread(0);
        }
        spin_loop();
        spins += 1;
        if spins > 2_000_000 {
            yield_now();
            spins = 0;
        }
    }
}

pub fn run_host_net_tcp(args: &[u8], result_buf: &mut [u8]) -> (i32, usize) {
    let (a0, rest) = split_ws(args);
    let (a1, a2) = split_ws(rest);
    let (Some(vcpus_u64), Some(port_u64)) = (parse_u64(a0), parse_u64(a1)) else {
        return (54, 0);
    };
    let total = parse_u64(a2).unwrap_or(256) as usize;
    let vcpus = vcpus_u64 as usize;
    if !(1..=MAX_VCPUS).contains(&vcpus)
        || port_u64 == 0
        || port_u64 > 65_535
        || total == 0
        || !total.is_multiple_of(vcpus)
    {
        return (55, 0);
    }

    let mut w = 0usize;
    while w < vcpus {
        if HTCP_BUFS[w].load(Ordering::Acquire) == 0 {
            let Ok(p) = mmap_anon(TCP_WORKER_SCRATCH_BYTES) else {
                return (56, 0);
            };
            HTCP_BUFS[w].store(p as usize, Ordering::Release);
        }
        if w >= 1 && ensure_stack(&HTCP_STACKS[w], STACK_BYTES) == 0 {
            return (56, 0);
        }
        w += 1;
    }

    HTCP_VCPUS.store(vcpus, Ordering::Release);
    HTCP_PORT.store(port_u64 as u32, Ordering::Release);
    HTCP_TOTAL.store(total, Ordering::Release);
    HTCP_GO.store(0, Ordering::Release);
    HTCP_DIGEST.store(0, Ordering::Release);
    HTCP_BYTES.store(0, Ordering::Release);
    HTCP_ERRS.store(0, Ordering::Release);
    HTCP_CPUS.store(0, Ordering::Release);

    let t0_ns = clock_monotonic_ns();
    let t0_cyc = rdtsc_ordered();

    w = 1;
    while w < vcpus {
        if !spawn_thread(
            &HTCP_STACKS[w],
            &HTCP_PTIDS[w],
            &HTCP_CTIDS[w],
            htcp_worker_entry,
            w,
        ) {
            HTCP_GO.store(2, Ordering::Release);
            let mut j = 1;
            while j < w {
                join_thread(&HTCP_CTIDS[j]);
                j += 1;
            }
            return (57, 0);
        }
        w += 1;
    }
    HTCP_GO.store(1, Ordering::Release);
    htcp_run_slice(0);
    w = 1;
    while w < vcpus {
        join_thread(&HTCP_CTIDS[w]);
        w += 1;
    }

    let dt_cyc = rdtsc_ordered().saturating_sub(t0_cyc);
    let dt_ns = clock_monotonic_ns().saturating_sub(t0_ns);

    if HTCP_ERRS.load(Ordering::Acquire) != 0 {
        return (58, 0);
    }

    format_ok_line(
        result_buf,
        b"host_net_tcp",
        vcpus,
        dt_ns,
        dt_cyc,
        total as u64,
        HTCP_BYTES.load(Ordering::Acquire),
        0,
        HTCP_DIGEST.load(Ordering::Acquire),
        HTCP_CPUS.load(Ordering::Acquire),
        None,
    )
}

// ── 5b2. host_net_tcp_pingpong: sequential request-response SOCK_STREAM TCP echo ──

static HTCP_PP_MODE: AtomicU32 = AtomicU32::new(0);

fn htcp_pingpong_slice(tid: usize) {
    let vcpus = HTCP_VCPUS.load(Ordering::Acquire);
    let port = HTCP_PORT.load(Ordering::Acquire) as u16;
    let total = HTCP_TOTAL.load(Ordering::Acquire);
    let per = total / vcpus;
    let start = tid * per;
    let end = start + per;

    HTCP_CPUS.fetch_or(1u32 << current_cpu(vcpus), Ordering::AcqRel);

    let Ok(sock) = tcp_socket() else {
        HTCP_ERRS.fetch_add(1, Ordering::AcqRel);
        return;
    };
    let dest = SockaddrIn {
        sin_family: AF_INET,
        sin_port: port.to_be(),
        sin_addr: 0x7f00_0001u32.to_be(),
        sin_zero: [0u8; 8],
    };
    if tcp_set_nodelay(sock).is_err() || tcp_connect(sock, &dest).is_err() {
        let _ = close_fd(sock);
        HTCP_ERRS.fetch_add(1, Ordering::AcqRel);
        return;
    }

    let epfd = if vcpus > 1 {
        let Ok(fd) = epoll_create1_cloexec() else {
            let _ = close_fd(sock);
            HTCP_ERRS.fetch_add(1, Ordering::AcqRel);
            return;
        };
        if epoll_ctl_add_in(fd, sock).is_err() {
            let _ = close_fd(fd);
            let _ = close_fd(sock);
            HTCP_ERRS.fetch_add(1, Ordering::AcqRel);
            return;
        }
        Some(fd)
    } else {
        None
    };

    let mut tx = [0u8; TCP_FRAME_BYTES];
    let mut rx = [0u8; TCP_FRAME_BYTES];
    let mut local_digest = 0u64;
    let mut local_bytes = 0u64;
    let mut seq = start;
    while seq < end {
        tx[0..4].copy_from_slice(&(seq as u32).to_le_bytes());
        let mut i = 4usize;
        while i < TCP_FRAME_BYTES {
            tx[i] = ((seq * 31 + i * 13 + 7) & 0xff) as u8;
            i += 1;
        }
        if !write_all(sock, &tx) {
            HTCP_ERRS.fetch_add(1, Ordering::AcqRel);
            break;
        }

        let ok = if let Some(ep) = epfd {
            let mut got = 0usize;
            let mut frame_ok = true;
            while got < TCP_FRAME_BYTES {
                if epoll_wait_in(ep, 5_000).is_err() {
                    frame_ok = false;
                    break;
                }
                match tcp_recv_dontwait(sock, &mut rx[got..]) {
                    Ok(0) => {
                        frame_ok = false;
                        break;
                    }
                    Ok(n) => got += n,
                    Err(rc) if rc == EAGAIN => continue,
                    Err(_) => {
                        frame_ok = false;
                        break;
                    }
                }
            }
            frame_ok
        } else {
            read_exact(sock, &mut rx)
        };
        if !ok || rx != tx {
            HTCP_ERRS.fetch_add(1, Ordering::AcqRel);
            break;
        }

        local_digest ^= mix64(fnv1a_bytes(&rx) ^ (seq as u64));
        local_bytes += (2 * TCP_FRAME_BYTES) as u64;
        seq += 1;
    }

    if let Some(ep) = epfd {
        let _ = close_fd(ep);
    }
    let _ = close_fd(sock);
    HTCP_CPUS.fetch_or(1u32 << current_cpu(vcpus), Ordering::AcqRel);
    HTCP_DIGEST.fetch_xor(local_digest, Ordering::AcqRel);
    HTCP_BYTES.fetch_add(local_bytes, Ordering::AcqRel);
}

extern "C" fn htcp_pp_worker_entry(tid: usize) -> ! {
    let mut spins = 0u32;
    loop {
        let go = HTCP_PP_MODE.load(Ordering::Acquire);
        if go != 0 {
            if go == 1 {
                htcp_pingpong_slice(tid);
            }
            exit_thread(0);
        }
        spin_loop();
        spins += 1;
        if spins > 2_000_000 {
            yield_now();
            spins = 0;
        }
    }
}

pub fn run_host_net_tcp_pingpong(args: &[u8], result_buf: &mut [u8]) -> (i32, usize) {
    let (a0, rest) = split_ws(args);
    let (a1, a2) = split_ws(rest);
    let (Some(vcpus_u64), Some(port_u64)) = (parse_u64(a0), parse_u64(a1)) else {
        return (54, 0);
    };
    let total = parse_u64(a2).unwrap_or(256) as usize;
    let vcpus = vcpus_u64 as usize;
    if !(1..=MAX_VCPUS).contains(&vcpus)
        || port_u64 == 0
        || port_u64 > 65_535
        || total == 0
        || !total.is_multiple_of(vcpus)
    {
        return (55, 0);
    }

    let mut w = 1usize;
    while w < vcpus {
        if ensure_stack(&HTCP_STACKS[w], STACK_BYTES) == 0 {
            return (56, 0);
        }
        w += 1;
    }

    HTCP_VCPUS.store(vcpus, Ordering::Release);
    HTCP_PORT.store(port_u64 as u32, Ordering::Release);
    HTCP_TOTAL.store(total, Ordering::Release);
    HTCP_PP_MODE.store(0, Ordering::Release);
    HTCP_DIGEST.store(0, Ordering::Release);
    HTCP_BYTES.store(0, Ordering::Release);
    HTCP_ERRS.store(0, Ordering::Release);
    HTCP_CPUS.store(0, Ordering::Release);

    let t0_ns = clock_monotonic_ns();
    let t0_cyc = rdtsc_ordered();

    w = 1;
    while w < vcpus {
        if !spawn_thread(
            &HTCP_STACKS[w],
            &HTCP_PTIDS[w],
            &HTCP_CTIDS[w],
            htcp_pp_worker_entry,
            w,
        ) {
            HTCP_PP_MODE.store(2, Ordering::Release);
            let mut j = 1;
            while j < w {
                join_thread(&HTCP_CTIDS[j]);
                j += 1;
            }
            return (57, 0);
        }
        w += 1;
    }
    HTCP_PP_MODE.store(1, Ordering::Release);
    htcp_pingpong_slice(0);
    w = 1;
    while w < vcpus {
        join_thread(&HTCP_CTIDS[w]);
        w += 1;
    }

    let dt_cyc = rdtsc_ordered().saturating_sub(t0_cyc);
    let dt_ns = clock_monotonic_ns().saturating_sub(t0_ns);

    if HTCP_ERRS.load(Ordering::Acquire) != 0 {
        return (58, 0);
    }

    format_ok_line(
        result_buf,
        b"host_net_tcp_pingpong",
        vcpus,
        dt_ns,
        dt_cyc,
        total as u64,
        HTCP_BYTES.load(Ordering::Acquire),
        0,
        HTCP_DIGEST.load(Ordering::Acquire),
        HTCP_CPUS.load(Ordering::Acquire),
        None,
    )
}

// ── 5c. mem_thp: concurrent >= 8 MiB/worker anonymous THP fault + munmap ─

static MEM_STACKS: [AtomicUsize; MAX_VCPUS] = [const { AtomicUsize::new(0) }; MAX_VCPUS];
static MEM_PTIDS: [AtomicI32; MAX_VCPUS] = [const { AtomicI32::new(0) }; MAX_VCPUS];
static MEM_CTIDS: [AtomicI32; MAX_VCPUS] = [const { AtomicI32::new(0) }; MAX_VCPUS];

static MEM_VCPUS: AtomicUsize = AtomicUsize::new(1);
static MEM_PAGES_PER_WORKER: AtomicUsize = AtomicUsize::new(0);
static MEM_GO: AtomicU32 = AtomicU32::new(0);
static MEM_DIGEST: AtomicU64 = AtomicU64::new(0);
static MEM_ERRS: AtomicU64 = AtomicU64::new(0);
static MEM_CPUS: AtomicU32 = AtomicU32::new(0);

fn mem_run_slice(tid: usize) {
    let vcpus = MEM_VCPUS.load(Ordering::Acquire);
    let pages = MEM_PAGES_PER_WORKER.load(Ordering::Acquire);
    let len = pages * PAGE_SIZE;

    MEM_CPUS.fetch_or(1u32 << current_cpu(vcpus), Ordering::AcqRel);

    let ptr = match mmap_anon(len) {
        Ok(p) => p,
        Err(_) => {
            MEM_ERRS.fetch_add(1, Ordering::AcqRel);
            return;
        }
    };

    let mut acc = 0u64;
    let mut p = 0usize;
    while p < pages {
        let gp = tid * pages + p;
        let tag = page_stamp(7, gp);
        unsafe {
            let head = ptr.add(p * PAGE_SIZE).cast::<u64>();
            let tail = ptr.add((p + 1) * PAGE_SIZE - 8).cast::<u64>();
            write_volatile(head, tag);
            write_volatile(tail, tag.rotate_left(23));
            let gh = read_volatile(head);
            let gt = read_volatile(tail);
            if gh != tag || gt != tag.rotate_left(23) {
                MEM_ERRS.fetch_add(1, Ordering::AcqRel);
                break;
            }
        }
        acc ^= tag;
        p += 1;
    }

    if munmap_anon(ptr, len).is_err() {
        MEM_ERRS.fetch_add(1, Ordering::AcqRel);
    }

    MEM_CPUS.fetch_or(1u32 << current_cpu(vcpus), Ordering::AcqRel);
    MEM_DIGEST.fetch_xor(acc, Ordering::AcqRel);
}

extern "C" fn mem_worker_entry(tid: usize) -> ! {
    let mut spins = 0u32;
    loop {
        let go = MEM_GO.load(Ordering::Acquire);
        if go != 0 {
            if go == 1 {
                mem_run_slice(tid);
            }
            exit_thread(0);
        }
        spin_loop();
        spins += 1;
        if spins > 2_000_000 {
            yield_now();
            spins = 0;
        }
    }
}

pub fn run_mem_thp(args: &[u8], result_buf: &mut [u8]) -> (i32, usize) {
    let (a0, a1) = split_ws(args);
    let Some(vcpus_u64) = parse_u64(a0) else {
        return (80, 0);
    };
    // Default 16,384 pages = 64 MiB total (`>= 8 MiB` per worker at `1..=8` vCPUs).
    let total_pages = parse_u64(a1).unwrap_or(16_384) as usize;
    let vcpus = vcpus_u64 as usize;
    if !(1..=MAX_VCPUS).contains(&vcpus) || total_pages == 0 || !total_pages.is_multiple_of(vcpus) {
        return (81, 0);
    }

    let mut w = 1usize;
    while w < vcpus {
        if ensure_stack(&MEM_STACKS[w], STACK_BYTES) == 0 {
            return (82, 0);
        }
        w += 1;
    }

    MEM_VCPUS.store(vcpus, Ordering::Release);
    MEM_PAGES_PER_WORKER.store(total_pages / vcpus, Ordering::Release);
    MEM_GO.store(0, Ordering::Release);
    MEM_DIGEST.store(0, Ordering::Release);
    MEM_ERRS.store(0, Ordering::Release);
    MEM_CPUS.store(0, Ordering::Release);

    let t0_ns = clock_monotonic_ns();
    let t0_cyc = rdtsc_ordered();

    w = 1;
    while w < vcpus {
        if !spawn_thread(
            &MEM_STACKS[w],
            &MEM_PTIDS[w],
            &MEM_CTIDS[w],
            mem_worker_entry,
            w,
        ) {
            MEM_GO.store(2, Ordering::Release);
            let mut j = 1;
            while j < w {
                join_thread(&MEM_CTIDS[j]);
                j += 1;
            }
            return (83, 0);
        }
        w += 1;
    }
    MEM_GO.store(1, Ordering::Release);
    mem_run_slice(0);
    w = 1;
    while w < vcpus {
        join_thread(&MEM_CTIDS[w]);
        w += 1;
    }

    let dt_cyc = rdtsc_ordered().saturating_sub(t0_cyc);
    let dt_ns = clock_monotonic_ns().saturating_sub(t0_ns);

    if MEM_ERRS.load(Ordering::Acquire) != 0 {
        return (84, 0);
    }

    format_ok_line(
        result_buf,
        b"mem_thp",
        vcpus,
        dt_ns,
        dt_cyc,
        total_pages as u64,
        (total_pages * PAGE_SIZE) as u64,
        0,
        MEM_DIGEST.load(Ordering::Acquire),
        MEM_CPUS.load(Ordering::Acquire),
        None,
    )
}

// ── 5d. futex_synch: 64B-aligned futex baton ring across vCPUs ───────────

#[repr(align(64))]
struct AlignedFutex(AtomicI32);

static FTX_STACKS: [AtomicUsize; MAX_VCPUS] = [const { AtomicUsize::new(0) }; MAX_VCPUS];
static FTX_PTIDS: [AtomicI32; MAX_VCPUS] = [const { AtomicI32::new(0) }; MAX_VCPUS];
static FTX_CTIDS: [AtomicI32; MAX_VCPUS] = [const { AtomicI32::new(0) }; MAX_VCPUS];
static FTX_SLOTS: [AlignedFutex; MAX_VCPUS] =
    [const { AlignedFutex(AtomicI32::new(-1)) }; MAX_VCPUS];

static FTX_VCPUS: AtomicUsize = AtomicUsize::new(1);
static FTX_TOTAL: AtomicUsize = AtomicUsize::new(0);
static FTX_GO: AtomicU32 = AtomicU32::new(0);
static FTX_DIGEST: AtomicU64 = AtomicU64::new(0);
static FTX_CPUS: AtomicU32 = AtomicU32::new(0);

fn ftx_run_slice(tid: usize) {
    let vcpus = FTX_VCPUS.load(Ordering::Acquire);
    let total = FTX_TOTAL.load(Ordering::Acquire);

    FTX_CPUS.fetch_or(1u32 << current_cpu(vcpus), Ordering::AcqRel);

    let mut local_digest = 0u64;
    if vcpus == 1 {
        let mut step = 0usize;
        while step < total {
            FTX_SLOTS[0].0.store(step as i32, Ordering::Release);
            futex_wake(&FTX_SLOTS[0].0, 1);
            futex_wait(&FTX_SLOTS[0].0, -1);
            local_digest ^= mix64((step as u64) ^ 0xf07e_2026_0006);
            step += 1;
        }
    } else {
        let mut step = tid;
        while step < total {
            loop {
                let cur = FTX_SLOTS[tid].0.load(Ordering::Acquire);
                if cur == step as i32 {
                    break;
                }
                futex_wait(&FTX_SLOTS[tid].0, cur);
            }
            local_digest ^= mix64((step as u64) ^ 0xf07e_2026_0006);
            FTX_SLOTS[tid].0.store(-1, Ordering::Release);
            if step + 1 < total {
                let next = (tid + 1) % vcpus;
                FTX_SLOTS[next].0.store((step + 1) as i32, Ordering::Release);
                futex_wake(&FTX_SLOTS[next].0, 1);
            }
            step += vcpus;
        }
    }

    FTX_CPUS.fetch_or(1u32 << current_cpu(vcpus), Ordering::AcqRel);
    FTX_DIGEST.fetch_xor(local_digest, Ordering::AcqRel);
}

extern "C" fn ftx_worker_entry(tid: usize) -> ! {
    let mut spins = 0u32;
    loop {
        let go = FTX_GO.load(Ordering::Acquire);
        if go != 0 {
            if go == 1 {
                ftx_run_slice(tid);
            }
            exit_thread(0);
        }
        spin_loop();
        spins += 1;
        if spins > 2_000_000 {
            yield_now();
            spins = 0;
        }
    }
}

pub fn run_futex_synch(args: &[u8], result_buf: &mut [u8]) -> (i32, usize) {
    let (a0, a1) = split_ws(args);
    let Some(vcpus_u64) = parse_u64(a0) else {
        return (85, 0);
    };
    let total = parse_u64(a1).unwrap_or(512) as usize;
    let vcpus = vcpus_u64 as usize;
    if !(1..=MAX_VCPUS).contains(&vcpus) || total == 0 || !total.is_multiple_of(vcpus) {
        return (86, 0);
    }

    let mut w = 1usize;
    while w < vcpus {
        if ensure_stack(&FTX_STACKS[w], STACK_BYTES) == 0 {
            return (87, 0);
        }
        w += 1;
    }

    w = 0;
    while w < vcpus {
        FTX_SLOTS[w]
            .0
            .store(if w == 0 { 0 } else { -1 }, Ordering::Release);
        w += 1;
    }

    FTX_VCPUS.store(vcpus, Ordering::Release);
    FTX_TOTAL.store(total, Ordering::Release);
    FTX_GO.store(0, Ordering::Release);
    FTX_DIGEST.store(0, Ordering::Release);
    FTX_CPUS.store(0, Ordering::Release);

    let t0_ns = clock_monotonic_ns();
    let t0_cyc = rdtsc_ordered();

    w = 1;
    while w < vcpus {
        if !spawn_thread(
            &FTX_STACKS[w],
            &FTX_PTIDS[w],
            &FTX_CTIDS[w],
            ftx_worker_entry,
            w,
        ) {
            FTX_GO.store(2, Ordering::Release);
            let mut j = 1;
            while j < w {
                join_thread(&FTX_CTIDS[j]);
                j += 1;
            }
            return (88, 0);
        }
        w += 1;
    }
    FTX_GO.store(1, Ordering::Release);
    ftx_run_slice(0);
    w = 1;
    while w < vcpus {
        join_thread(&FTX_CTIDS[w]);
        w += 1;
    }

    let dt_cyc = rdtsc_ordered().saturating_sub(t0_cyc);
    let dt_ns = clock_monotonic_ns().saturating_sub(t0_ns);

    format_ok_line(
        result_buf,
        b"futex_synch",
        vcpus,
        dt_ns,
        dt_cyc,
        total as u64,
        0,
        0,
        FTX_DIGEST.load(Ordering::Acquire),
        FTX_CPUS.load(Ordering::Acquire),
        None,
    )
}

// ── 6. stateful_step & live-move persistent multi-MiB working set ───────

const STATEFUL_CMD_INIT: u32 = 1;
const STATEFUL_CMD_EPOCH: u32 = 2;
const STATEFUL_CMD_EXIT: u32 = 3;

static ST_STACKS: [AtomicUsize; MAX_VCPUS] = [const { AtomicUsize::new(0) }; MAX_VCPUS];
static ST_PTIDS: [AtomicI32; MAX_VCPUS] = [const { AtomicI32::new(0) }; MAX_VCPUS];
static ST_CTIDS: [AtomicI32; MAX_VCPUS] = [const { AtomicI32::new(0) }; MAX_VCPUS];
static ST_PTRS: [AtomicUsize; MAX_VCPUS] = [const { AtomicUsize::new(0) }; MAX_VCPUS];

static ST_ACTIVE_VCPUS: AtomicUsize = AtomicUsize::new(0);
static ST_PAGES_PER_WORKER: AtomicUsize = AtomicUsize::new(0);
static ST_SEQ: AtomicI32 = AtomicI32::new(0);
static ST_MODE: AtomicU32 = AtomicU32::new(0);
static ST_EPOCH: AtomicU64 = AtomicU64::new(0);
static ST_ARRIVED: AtomicUsize = AtomicUsize::new(0);
static ST_DONE: AtomicI32 = AtomicI32::new(0);
static ST_ERR: AtomicU64 = AtomicU64::new(0);
static ST_DIGEST: AtomicU64 = AtomicU64::new(0);
static ST_CPUS: AtomicU32 = AtomicU32::new(0);

#[inline(always)]
fn page_stamp(epoch: u64, global_page: usize) -> u64 {
    mix64((epoch << 32) | (global_page as u64) ^ 0x5afe_c0de_2026_0005)
}

extern "C" fn st_worker_entry(tid: usize) -> ! {
    let mut seen_seq = 0i32;
    loop {
        loop {
            let cur = ST_SEQ.load(Ordering::Acquire);
            if cur != seen_seq {
                seen_seq = cur;
                break;
            }
            futex_wait(&ST_SEQ, seen_seq);
        }

        let vcpus = ST_ACTIVE_VCPUS.load(Ordering::Acquire);
        let pages = ST_PAGES_PER_WORKER.load(Ordering::Acquire);
        let mode = ST_MODE.load(Ordering::Acquire);
        let epoch = ST_EPOCH.load(Ordering::Acquire);

        if mode == STATEFUL_CMD_EXIT {
            let ptr = ST_PTRS[tid].swap(0, Ordering::AcqRel) as *mut u8;
            if !ptr.is_null() {
                let _ = munmap_anon(ptr, pages * PAGE_SIZE);
            }
            exit_thread(0);
        }

        // Rendezvous across the `vcpus` dedicated worker threads (`1` per vCPU).
        ST_ARRIVED.fetch_add(1, Ordering::AcqRel);
        let mut spins = 0u32;
        while ST_ARRIVED.load(Ordering::Acquire) < vcpus {
            spin_loop();
            spins += 1;
            if spins > 2_000_000 {
                yield_now();
                spins = 0;
            }
        }

        ST_CPUS.fetch_or(1u32 << current_cpu(vcpus), Ordering::AcqRel);

        if mode == STATEFUL_CMD_INIT {
            match mmap_anon(pages * PAGE_SIZE) {
                Ok(ptr) => {
                    let mut p = 0usize;
                    let mut acc = 0u64;
                    while p < pages {
                        let gp = tid * pages + p;
                        let tag = page_stamp(0, gp);
                        unsafe {
                            let head = ptr.add(p * PAGE_SIZE).cast::<u64>();
                            let tail = ptr.add((p + 1) * PAGE_SIZE - 8).cast::<u64>();
                            write_volatile(head, tag);
                            write_volatile(tail, tag.rotate_left(19));
                        }
                        acc ^= tag;
                        p += 1;
                    }
                    ST_PTRS[tid].store(ptr as usize, Ordering::Release);
                    ST_DIGEST.fetch_xor(acc, Ordering::AcqRel);
                }
                Err(e) => {
                    ST_ERR.store(0x1000 | (e as u64), Ordering::Release);
                }
            }
        } else if mode == STATEFUL_CMD_EPOCH {
            let ptr = ST_PTRS[tid].load(Ordering::Acquire) as *mut u8;
            if ptr.is_null() {
                ST_ERR.store(0x2000 | (tid as u64), Ordering::Release);
            } else {
                let prev_epoch = epoch - 1;
                let mut p = 0usize;
                let mut acc = 0u64;
                while p < pages {
                    let gp = tid * pages + p;
                    let want = page_stamp(prev_epoch, gp);
                    let (got_h, got_t) = unsafe {
                        let head = ptr.add(p * PAGE_SIZE).cast::<u64>();
                        let tail = ptr.add((p + 1) * PAGE_SIZE - 8).cast::<u64>();
                        (read_volatile(head), read_volatile(tail))
                    };
                    if got_h != want || got_t != want.rotate_left(19) {
                        ST_ERR.store(0x2100 | (gp as u64), Ordering::Release);
                        break;
                    }
                    if ((p as u64 + epoch) & 3) == 0 {
                        if madvise_dontneed(unsafe { ptr.add(p * PAGE_SIZE) }, PAGE_SIZE).is_err() {
                            ST_ERR.store(0x2200 | (gp as u64), Ordering::Release);
                            break;
                        }
                        let zero_check =
                            unsafe { read_volatile(ptr.add(p * PAGE_SIZE).cast::<u64>()) };
                        if zero_check != 0 {
                            ST_ERR.store(0x2300 | (gp as u64), Ordering::Release);
                            break;
                        }
                    }
                    let next_tag = page_stamp(epoch, gp);
                    unsafe {
                        let head = ptr.add(p * PAGE_SIZE).cast::<u64>();
                        let tail = ptr.add((p + 1) * PAGE_SIZE - 8).cast::<u64>();
                        write_volatile(head, next_tag);
                        write_volatile(tail, next_tag.rotate_left(19));
                    }
                    acc ^= next_tag;
                    p += 1;
                }
                ST_DIGEST.fetch_xor(acc, Ordering::AcqRel);
            }
        }

        let done = ST_DONE.fetch_add(1, Ordering::AcqRel) + 1;
        if done as usize == vcpus {
            futex_wake(&ST_DONE, 1);
        }
    }
}

fn st_dispatch(mode: u32, epoch: u64, vcpus: usize) -> Result<(u64, u32), u64> {
    ST_MODE.store(mode, Ordering::Release);
    ST_EPOCH.store(epoch, Ordering::Release);
    ST_ARRIVED.store(0, Ordering::Release);
    ST_DONE.store(0, Ordering::Release);
    ST_ERR.store(0, Ordering::Release);
    ST_DIGEST.store(0, Ordering::Release);
    ST_CPUS.store(0, Ordering::Release);

    ST_SEQ.fetch_add(1, Ordering::AcqRel);
    futex_wake(&ST_SEQ, i32::MAX);

    loop {
        let done = ST_DONE.load(Ordering::Acquire);
        if done as usize >= vcpus {
            break;
        }
        futex_wait(&ST_DONE, done);
    }

    let err = ST_ERR.load(Ordering::Acquire);
    if err != 0 {
        Err(err)
    } else {
        Ok((
            ST_DIGEST.load(Ordering::Acquire),
            ST_CPUS.load(Ordering::Acquire),
        ))
    }
}

fn st_shutdown_inner() {
    let vcpus = ST_ACTIVE_VCPUS.load(Ordering::Acquire);
    if vcpus == 0 {
        return;
    }
    ST_MODE.store(STATEFUL_CMD_EXIT, Ordering::Release);
    ST_SEQ.fetch_add(1, Ordering::AcqRel);
    futex_wake(&ST_SEQ, i32::MAX);
    let mut w = 0usize;
    while w < vcpus {
        join_thread(&ST_CTIDS[w]);
        w += 1;
    }
    ST_ACTIVE_VCPUS.store(0, Ordering::Release);
}

/// Self-contained stateful working-set mutation + join (`CLONE_CHILD_CLEARTID`).
pub fn run_stateful_step(args: &[u8], result_buf: &mut [u8]) -> (i32, usize) {
    let (a0, rest) = split_ws(args);
    let (a1, a2) = split_ws(rest);
    let Some(vcpus_u64) = parse_u64(a0) else {
        return (60, 0);
    };
    let total_pages = parse_u64(a1).unwrap_or(512) as usize;
    let epochs = parse_u64(a2).unwrap_or(4);
    let vcpus = vcpus_u64 as usize;
    if !(1..=MAX_VCPUS).contains(&vcpus)
        || total_pages == 0
        || !total_pages.is_multiple_of(vcpus)
        || epochs == 0
    {
        return (61, 0);
    }

    st_shutdown_inner();
    ST_ACTIVE_VCPUS.store(vcpus, Ordering::Release);
    ST_PAGES_PER_WORKER.store(total_pages / vcpus, Ordering::Release);

    let t0_ns = clock_monotonic_ns();
    let t0_cyc = rdtsc_ordered();

    let mut w = 0usize;
    while w < vcpus {
        if !spawn_thread(
            &ST_STACKS[w],
            &ST_PTIDS[w],
            &ST_CTIDS[w],
            st_worker_entry,
            w,
        ) {
            ST_ACTIVE_VCPUS.store(w, Ordering::Release);
            st_shutdown_inner();
            return (62, 0);
        }
        w += 1;
    }

    let Ok((mut digest, mut cpus)) = st_dispatch(STATEFUL_CMD_INIT, 0, vcpus) else {
        st_shutdown_inner();
        return (63, 0);
    };
    let mut e = 1u64;
    while e <= epochs {
        match st_dispatch(STATEFUL_CMD_EPOCH, e, vcpus) {
            Ok((d, c)) => {
                digest = d;
                cpus |= c;
            }
            Err(_) => {
                st_shutdown_inner();
                return (64, 0);
            }
        }
        e += 1;
    }

    st_shutdown_inner();
    let dt_cyc = rdtsc_ordered().saturating_sub(t0_cyc);
    let dt_ns = clock_monotonic_ns().saturating_sub(t0_ns);

    format_ok_line(
        result_buf,
        b"stateful_step",
        vcpus,
        dt_ns,
        dt_cyc,
        epochs * (total_pages as u64),
        epochs * ((total_pages * PAGE_SIZE) as u64),
        0,
        digest,
        cpus,
        None,
    )
}

/// Initialize persistent worker pool + multi-MiB working set for live `PausedMachine` moves.
pub fn run_move_init(args: &[u8], result_buf: &mut [u8]) -> (i32, usize) {
    let (a0, a1) = split_ws(args);
    let Some(vcpus_u64) = parse_u64(a0) else {
        return (70, 0);
    };
    let total_pages = parse_u64(a1).unwrap_or(512) as usize;
    let vcpus = vcpus_u64 as usize;
    if !(2..=MAX_VCPUS).contains(&vcpus) || total_pages == 0 || !total_pages.is_multiple_of(vcpus) {
        return (71, 0);
    }

    st_shutdown_inner();
    ST_ACTIVE_VCPUS.store(vcpus, Ordering::Release);
    ST_PAGES_PER_WORKER.store(total_pages / vcpus, Ordering::Release);

    let t0_ns = clock_monotonic_ns();
    let t0_cyc = rdtsc_ordered();

    let mut w = 0usize;
    while w < vcpus {
        if !spawn_thread(
            &ST_STACKS[w],
            &ST_PTIDS[w],
            &ST_CTIDS[w],
            st_worker_entry,
            w,
        ) {
            ST_ACTIVE_VCPUS.store(w, Ordering::Release);
            st_shutdown_inner();
            return (72, 0);
        }
        w += 1;
    }

    let Ok((digest, cpus)) = st_dispatch(STATEFUL_CMD_INIT, 0, vcpus) else {
        st_shutdown_inner();
        return (73, 0);
    };

    let dt_cyc = rdtsc_ordered().saturating_sub(t0_cyc);
    let dt_ns = clock_monotonic_ns().saturating_sub(t0_ns);
    format_ok_line(
        result_buf,
        b"move_init",
        vcpus,
        dt_ns,
        dt_cyc,
        total_pages as u64,
        (total_pages * PAGE_SIZE) as u64,
        0,
        digest,
        cpus,
        None,
    )
}

/// Execute `moves` live-move epochs, yielding cleanly at a quiescent timer boundary
/// between epochs so the host executes `move_kvm_smp` / `pause_kvm_smp` + `resume`/`restore`.
pub fn run_move_epochs(args: &[u8], result_buf: &mut [u8]) -> (i32, usize) {
    let (a0, _) = split_ws(args);
    let Some(moves) = parse_u64(a0) else {
        return (74, 0);
    };
    let vcpus = ST_ACTIVE_VCPUS.load(Ordering::Acquire);
    let pages_per_worker = ST_PAGES_PER_WORKER.load(Ordering::Acquire);
    if vcpus < 2 || moves == 0 {
        return (75, 0);
    }

    let t0_ns = clock_monotonic_ns();
    let t0_cyc = rdtsc_ordered();

    let mut cumulative_cpus = 0u32;
    let mut last_digest = 0u64;
    let mut epoch = 1u64;
    while epoch <= moves + 1 {
        match st_dispatch(STATEFUL_CMD_EPOCH, epoch, vcpus) {
            Ok((d, c)) => {
                last_digest = d;
                cumulative_cpus |= c;
            }
            Err(_) => return (76, 0),
        }
        if epoch <= moves {
            // Park all guest threads cleanly on a 300 us timer boundary so the
            // host performs a 1-to-1 stopped-machine move between epochs.
            nanosleep_ns(300_000);
        }
        epoch += 1;
    }

    // Re-baseline stamps to epoch 0 so subsequent move_epochs invocations can run cleanly.
    let mut w = 0usize;
    while w < vcpus {
        let ptr = ST_PTRS[w].load(Ordering::Acquire) as *mut u8;
        let mut p = 0usize;
        while p < pages_per_worker {
            let gp = w * pages_per_worker + p;
            let tag = page_stamp(0, gp);
            unsafe {
                write_volatile(ptr.add(p * PAGE_SIZE).cast::<u64>(), tag);
                write_volatile(
                    ptr.add((p + 1) * PAGE_SIZE - 8).cast::<u64>(),
                    tag.rotate_left(19),
                );
            }
            p += 1;
        }
        w += 1;
    }

    let dt_cyc = rdtsc_ordered().saturating_sub(t0_cyc);
    let dt_ns = clock_monotonic_ns().saturating_sub(t0_ns);
    let total_pages = (vcpus * pages_per_worker) as u64;

    format_ok_line(
        result_buf,
        b"move_epochs",
        vcpus,
        dt_ns,
        dt_cyc,
        moves,
        moves * total_pages * (PAGE_SIZE as u64),
        0,
        last_digest,
        cumulative_cpus,
        None,
    )
}

pub fn run_move_shutdown(result_buf: &mut [u8]) -> (i32, usize) {
    let vcpus = ST_ACTIVE_VCPUS.load(Ordering::Acquire).max(1);
    st_shutdown_inner();
    format_ok_line(
        result_buf,
        b"move_shutdown",
        vcpus,
        0,
        0,
        1,
        0,
        0,
        0,
        1,
        None,
    )
}

pub fn run_idle_noop(args: &[u8], result_buf: &mut [u8]) -> (i32, usize) {
    let (a0, _) = split_ws(args);
    let vcpus = parse_u64(a0).unwrap_or(1) as usize;
    let cpu_mask = 1u32 << current_cpu(vcpus);
    format_ok_line(
        result_buf,
        b"idle_noop",
        vcpus,
        0,
        0,
        1,
        0,
        0,
        0x600d_5afe_cafe_0001,
        cpu_mask,
        None,
    )
}
