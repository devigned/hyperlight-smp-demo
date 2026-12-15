// SPDX-License-Identifier: Apache-2.0

//! Pure-Rust SVR4 `newc` (`070701`) CPIO archive writer and inspector.
//!
//! Packs the self-contained x86-64 or aarch64 static-PIE guest benchmark binary
//! into an in-memory initrd image without invoking external `cpio` tools.

use anyhow::{Context, Result, bail};

const NEWC_MAGIC: &[u8; 6] = b"070701";
const NEWC_HEADER_LEN: usize = 110;
const TRAILER_NAME: &str = "TRAILER!!!";

const S_IFDIR: u32 = 0o040_000;
const S_IFREG: u32 = 0o100_000;
const S_IFLNK: u32 = 0o120_000;

/// Guest-internal path where the showcase driver binary resides.
pub const GUEST_DRIVER_REL_PATH: &str = "usr/local/bin/smp_showcase_guest";
/// Absolute guest path passed to `SandboxBuilder::entry`.
pub const GUEST_DRIVER_ABS_PATH: &str = "/usr/local/bin/smp_showcase_guest";

/// Low SMP read-only initrd window ceiling (`17,547,264` bytes).
pub const SMP_INITRD_LOW_MAX_BYTES: usize = 0x010b_c000;
/// High SMP read-only initrd window ceiling (`268,435,456` bytes, `256 MiB`).
pub const SMP_INITRD_HIGH_MAX_BYTES: usize = 0x1000_0000;

/// Parsed metadata for one entry inside a `newc` CPIO archive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CpioEntryMeta {
    pub ino: u32,
    pub mode: u32,
    pub nlink: u32,
    pub name: String,
    pub data_offset: usize,
    pub data_len: usize,
}

/// Builder for deterministic `newc` (`070701`) CPIO archives in memory.
pub struct CpioBuilder {
    buf: Vec<u8>,
    next_ino: u32,
}

impl Default for CpioBuilder {
    fn default() -> Self {
        Self::new()
    }
}

impl CpioBuilder {
    /// Start a new archive with a root `.` directory entry.
    pub fn new() -> Self {
        let mut b = Self {
            buf: Vec::with_capacity(64 * 1024),
            next_ino: 1,
        };
        b.add_dir(".", 0o755);
        b
    }

    /// Reserve capacity for an expected archive byte size.
    pub fn with_capacity(cap: usize) -> Self {
        let mut b = Self {
            buf: Vec::with_capacity(cap),
            next_ino: 1,
        };
        b.add_dir(".", 0o755);
        b
    }

    /// Add a directory entry (`mode` specifies permission bits, e.g. `0o755`).
    pub fn add_dir(&mut self, name: &str, perms: u32) -> &mut Self {
        let clean = normalize_entry_name(name);
        let ino = self.alloc_ino();
        self.write_raw_entry(ino, S_IFDIR | (perms & 0o7777), 2, clean, &[]);
        self
    }

    /// Add a regular file entry (`perms` e.g. `0o755` or `0o644`).
    pub fn add_file(&mut self, name: &str, perms: u32, data: &[u8]) -> &mut Self {
        let clean = normalize_entry_name(name);
        assert!(
            u32::try_from(data.len()).is_ok(),
            "CPIO entry {clean:?} exceeds 4 GiB newc limit"
        );
        let ino = self.alloc_ino();
        self.write_raw_entry(ino, S_IFREG | (perms & 0o7777), 1, clean, data);
        self
    }

    /// Add a symbolic link entry.
    pub fn add_symlink(&mut self, name: &str, target: &str) -> &mut Self {
        let clean = normalize_entry_name(name);
        let ino = self.alloc_ino();
        self.write_raw_entry(ino, S_IFLNK | 0o777, 1, clean, target.as_bytes());
        self
    }

    /// Emit `TRAILER!!!` and return the completed archive bytes.
    pub fn finish(mut self) -> Vec<u8> {
        self.write_raw_entry(0, 0, 1, TRAILER_NAME, &[]);
        self.buf
    }

    fn alloc_ino(&mut self) -> u32 {
        let ino = self.next_ino;
        self.next_ino = self.next_ino.checked_add(1).expect("CPIO inode overflow");
        ino
    }

    fn write_raw_entry(&mut self, ino: u32, mode: u32, nlink: u32, name: &str, data: &[u8]) {
        let namesize = u32::try_from(name.len() + 1).expect("CPIO name length overflow");
        let filesize = u32::try_from(data.len()).expect("CPIO file size overflow");
        let fields = [
            ino, mode, 0, // uid
            0, // gid
            nlink, 0, // mtime
            filesize, 0, // devmajor
            0, // devminor
            0, // rdevmajor
            0, // rdevminor
            namesize, 0, // check
        ];

        self.buf.extend_from_slice(NEWC_MAGIC);
        let mut hex = [0u8; 8];
        for field in fields {
            write_hex8(&mut hex, field);
            self.buf.extend_from_slice(&hex);
        }
        self.buf.extend_from_slice(name.as_bytes());
        self.buf.push(0);
        pad4(&mut self.buf);
        self.buf.extend_from_slice(data);
        pad4(&mut self.buf);
    }
}

/// Build the minimal in-memory `newc` rootfs carrying `guest_elf` at
/// `/usr/local/bin/smp_showcase_guest` plus standard mount/runtime directories.
pub fn pack_showcase_initrd(guest_elf: &[u8]) -> Result<Vec<u8>> {
    if guest_elf.len() < 64 || &guest_elf[0..4] != b"\x7fELF" {
        bail!(
            "showcase guest binary is not a valid ELF image ({} bytes)",
            guest_elf.len()
        );
    }
    let mut b = CpioBuilder::with_capacity(guest_elf.len() + 4096);
    b.add_dir("dev", 0o755)
        .add_dir("etc", 0o755)
        .add_dir("mnt", 0o755)
        .add_dir("mnt/hostio", 0o755)
        .add_dir("tmp", 0o1777)
        .add_dir("usr", 0o755)
        .add_dir("usr/local", 0o755)
        .add_dir("usr/local/bin", 0o755)
        .add_file(
            "etc/hosts",
            0o644,
            b"127.0.0.1 localhost unikraft\n::1 localhost unikraft\n",
        )
        .add_file(
            "etc/resolv.conf",
            0o644,
            b"nameserver 127.0.0.1\noptions single-request\n",
        )
        .add_file(GUEST_DRIVER_REL_PATH, 0o755, guest_elf);

    let archive = b.finish();
    if archive.is_empty() || archive.len() > SMP_INITRD_HIGH_MAX_BYTES {
        bail!(
            "showcase initrd size {} B is outside SMP window 1..={SMP_INITRD_HIGH_MAX_BYTES}",
            archive.len()
        );
    }
    Ok(archive)
}

/// Which SMP guest physical window (`0xFEF0_0000` low vs `0x1_0000_0000` high)
/// an initrd of `len` bytes maps into.
pub const fn smp_initrd_window_gpa(len: usize) -> Option<u64> {
    if len == 0 {
        None
    } else if len <= SMP_INITRD_LOW_MAX_BYTES {
        Some(0xfef0_0000)
    } else if len <= SMP_INITRD_HIGH_MAX_BYTES {
        Some(0x1_0000_0000)
    } else {
        None
    }
}

/// Parse and validate all entries in a `newc` (`070701`) CPIO archive.
pub fn scan_newc_entries(archive: &[u8]) -> Result<Vec<CpioEntryMeta>> {
    let mut pos = 0usize;
    let mut entries = Vec::new();
    let mut saw_trailer = false;

    while pos < archive.len() {
        if pos + NEWC_HEADER_LEN > archive.len() {
            bail!("truncated CPIO header at byte offset {pos}");
        }
        let hdr = &archive[pos..pos + NEWC_HEADER_LEN];
        if &hdr[0..6] != NEWC_MAGIC {
            bail!(
                "invalid CPIO magic {:?} at byte offset {pos}",
                std::str::from_utf8(&hdr[0..6]).unwrap_or("<binary>")
            );
        }
        let ino = parse_hex8(&hdr[6..14]).context("ino")?;
        let mode = parse_hex8(&hdr[14..22]).context("mode")?;
        let nlink = parse_hex8(&hdr[38..46]).context("nlink")?;
        let filesize = parse_hex8(&hdr[54..62]).context("filesize")? as usize;
        let namesize = parse_hex8(&hdr[94..102]).context("namesize")? as usize;
        if namesize == 0 {
            bail!("zero namesize at offset {pos}");
        }

        let name_start = pos + NEWC_HEADER_LEN;
        let name_end = name_start
            .checked_add(namesize)
            .context("namesize overflow")?;
        if name_end > archive.len() {
            bail!("truncated CPIO entry name at offset {pos}");
        }
        if archive[name_end - 1] != 0 {
            bail!("unterminated CPIO entry name at offset {pos}");
        }
        let name = std::str::from_utf8(&archive[name_start..name_end - 1])
            .context("non-UTF8 CPIO entry name")?
            .to_owned();

        let data_offset = align4(name_end);
        let data_end = data_offset
            .checked_add(filesize)
            .context("filesize overflow")?;
        if data_end > archive.len() {
            bail!("truncated CPIO payload for {name:?} at offset {data_offset}");
        }

        if name == TRAILER_NAME {
            saw_trailer = true;
            break;
        }

        entries.push(CpioEntryMeta {
            ino,
            mode,
            nlink,
            name,
            data_offset,
            data_len: filesize,
        });
        pos = align4(data_end);
    }

    if !saw_trailer {
        bail!("CPIO archive missing {TRAILER_NAME} terminator");
    }
    Ok(entries)
}

fn normalize_entry_name(name: &str) -> &str {
    if name == "." {
        return ".";
    }
    let trimmed = name
        .trim_start_matches("./")
        .trim_start_matches('/')
        .trim_end_matches('/');
    assert!(!trimmed.is_empty(), "empty CPIO entry path");
    trimmed
}

#[inline]
const fn align4(n: usize) -> usize {
    (n + 3) & !3
}

#[inline]
fn pad4(buf: &mut Vec<u8>) {
    while !buf.len().is_multiple_of(4) {
        buf.push(0);
    }
}

#[inline]
fn write_hex8(out: &mut [u8; 8], mut val: u32) {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut i = 8;
    while i > 0 {
        i -= 1;
        out[i] = HEX[(val & 0xf) as usize];
        val >>= 4;
    }
}

fn parse_hex8(bytes: &[u8]) -> Result<u32> {
    let s = std::str::from_utf8(bytes).context("invalid ASCII hex")?;
    u32::from_str_radix(s, 16).with_context(|| format!("bad hex field {s:?}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn showcase_initrd_roundtrips_elf_and_fits_low_smp_window() {
        let mut fake_elf = vec![0u8; 1031];
        fake_elf[0..4].copy_from_slice(b"\x7fELF");
        for (i, b) in fake_elf[4..].iter_mut().enumerate() {
            *b = (i * 17 + 3) as u8;
        }

        let cpio = pack_showcase_initrd(&fake_elf).expect("pack initrd");
        assert_eq!(cpio.len() % 4, 0);
        assert_eq!(smp_initrd_window_gpa(cpio.len()), Some(0xfef0_0000));

        let entries = scan_newc_entries(&cpio).expect("scan initrd");
        assert_eq!(entries[0].name, ".");
        let guest = entries
            .iter()
            .find(|e| e.name == GUEST_DRIVER_REL_PATH)
            .expect("driver entry present");
        assert_eq!(guest.mode, 0o100755);
        assert_eq!(
            &cpio[guest.data_offset..guest.data_offset + guest.data_len],
            &fake_elf[..]
        );
    }

    #[test]
    fn smp_window_boundaries_match_kernel_contract() {
        assert_eq!(smp_initrd_window_gpa(0), None);
        assert_eq!(smp_initrd_window_gpa(1), Some(0xfef0_0000));
        assert_eq!(
            smp_initrd_window_gpa(SMP_INITRD_LOW_MAX_BYTES),
            Some(0xfef0_0000)
        );
        assert_eq!(
            smp_initrd_window_gpa(SMP_INITRD_LOW_MAX_BYTES + 1),
            Some(0x1_0000_0000)
        );
        assert_eq!(
            smp_initrd_window_gpa(SMP_INITRD_HIGH_MAX_BYTES),
            Some(0x1_0000_0000)
        );
        assert_eq!(smp_initrd_window_gpa(SMP_INITRD_HIGH_MAX_BYTES + 1), None);
    }
}
