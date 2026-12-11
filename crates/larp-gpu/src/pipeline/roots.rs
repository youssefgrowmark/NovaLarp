//! The order the host pipelines' root signatures are made in, kept from run
//! to run (`host::cached_root` keeps one object for each for the whole run).
//!
//! What the driver's shader cache has of a pipeline depends on the root
//! signatures alive when the pipeline is made and on the order they were
//! made in, not on the pipeline alone. Measured offline on NVIDIA 635.05
//! with 234 of the title's mesh and pixel pairs, each pipeline given its
//! blob and made one after the other, in a process of its own after one
//! that compiled them all on 12 threads (GimzzyLarp 4.5.2, `pipeline/roots.rs`):
//!
//! - a root signature made with each pipeline and released with it: 13.1 s,
//!   28 of the 234 took 50 ms or more and 20 of them 100 to 964 ms;
//! - the root signatures kept alive and made in the order of the compiling
//!   process: 1.4 to 1.7 s, none over 50 ms, whatever the order of the
//!   pipelines;
//! - the root signatures kept alive and made in the reverse order: 20.0 s,
//!   42 over 50 ms.
//!
//! Nova kept them alive already, but made them in the order the pipeline
//! workers met them, which no two runs share: a pipeline's first making from
//! its blob could be a partial compile again, at the menu or on the drawing
//! thread. So the serialized root signatures are listed on disk in the order
//! they were first made ([`FILE`] beside the pipelines' blobs: a tag, then
//! each behind its length as 4 bytes little-endian). The first ask of a run
//! makes the listed ones, in that order, before any other; what the run
//! meets new is made at once and appended.
//!
//! Ported from GimzzyLarp 4.5.2 (gimzzy, GPL-3.0-or-later).

use std::collections::HashMap;
use std::io::{Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use windows::Win32::Graphics::Direct3D12::{ID3D12Device, ID3D12RootSignature};

/// The list's file, in the pipelines' cache folder (`super::blobs::dir`).
const FILE: &str = "root-signatures.bin";
/// What the file begins with; a file without it is started anew.
const TAG: &[u8; 8] = b"NOVROOT1";
/// A list longer than this (root signatures of older builds piling up) is
/// started anew: one run then makes its pipelines' first making in a new
/// order, as before this list.
const MOST_BYTES: usize = 16 << 20;

/// Only the first device a run asks with reads and writes the list (the
/// host makes one device for the run, `crate::host::host`; a test's second
/// device gets none).
static TAKEN: AtomicBool = AtomicBool::new(false);

/// The list's file, open at its end for what this run adds.
pub(super) struct List {
    file: Option<std::fs::File>,
}

impl List {
    /// Appends a root signature this run made new. On a failed write the
    /// list stops for the run: the next run makes this run's new ones in
    /// the order it meets them.
    pub(super) fn append(&mut self, bytes: &[u8]) {
        let Some(file) = self.file.as_mut() else { return };
        let Ok(len) = u32::try_from(bytes.len()) else { return };
        let mut record = Vec::with_capacity(4 + bytes.len());
        record.extend_from_slice(&len.to_le_bytes());
        record.extend_from_slice(bytes);
        if let Err(e) = file.write_all(&record) {
            tracing::warn!(
                error = %e,
                "host root signatures: the list is not written; the next run makes this run's new ones in another order"
            );
            self.file = None;
        }
    }
}

/// The listed root signatures, made on `device` in the list's order, and the
/// list, open at its end (its file cut back to its last whole entry: a kill
/// can leave half of one). Nothing is listed for a second device, or
/// without a cache folder.
pub(super) fn listed(device: &ID3D12Device) -> (Vec<(Vec<u8>, ID3D12RootSignature)>, List) {
    let none = || (Vec::new(), List { file: None });
    let Some(dir) = super::blobs::dir() else { return none() };
    if TAKEN.swap(true, Ordering::Relaxed) {
        return none();
    }
    let path = dir.join(FILE);
    let bytes = std::fs::read(&path).unwrap_or_default();
    let (entries, whole) = if bytes.len() > MOST_BYTES { (Vec::new(), 0) } else { parse(&bytes) };
    let mut made = Vec::with_capacity(entries.len());
    let mut refused = 0u32;
    for root in entries {
        // SAFETY: a serialized root signature a run wrote whole; the runtime
        // checks it, and one it refuses is left out.
        match unsafe { device.CreateRootSignature::<ID3D12RootSignature>(0, root) } {
            Ok(r) => made.push((root.to_vec(), r)),
            Err(_) => refused += 1,
        }
    }
    let file = open(&path, whole);
    if let Err(e) = &file {
        tracing::warn!(
            error = %e,
            path = %path.display(),
            "host root signatures: the list cannot be written; the next run makes this run's in another order"
        );
    }
    tracing::info!(
        listed = made.len(),
        refused,
        "host root signatures: those of earlier runs made again first, in the order they were first made (the \
         driver's shader cache keeps a pipeline by them); the run keeps each and lists what it meets new"
    );
    (made, List { file: file.ok() })
}

/// The whole entries of a list's bytes, and the length of the part they make
/// up with the tag (0: no tag, the file is started anew).
fn parse(bytes: &[u8]) -> (Vec<&[u8]>, usize) {
    let Some(mut rest) = bytes.strip_prefix(TAG) else { return (Vec::new(), 0) };
    let mut whole = TAG.len();
    let mut entries = Vec::new();
    while let Some((len, after)) = rest.split_first_chunk::<4>() {
        let len = u32::from_le_bytes(*len) as usize;
        let Some((root, after)) = after.split_at_checked(len) else { break };
        if len == 0 {
            break;
        }
        entries.push(root);
        whole += 4 + len;
        rest = after;
    }
    (entries, whole)
}

/// The list's file at `path`, cut to `whole` bytes and open at its end; the
/// tag written first when nothing of it is kept.
fn open(path: &Path, whole: usize) -> std::io::Result<std::fs::File> {
    let mut file = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(path)?;
    file.set_len(whole as u64)?;
    file.seek(SeekFrom::End(0))?;
    if whole == 0 {
        file.write_all(TAG)?;
    }
    Ok(file)
}

/// The root signatures of a device, by their serialized bytes, as `host::cached_root` keeps
/// them, with the device's list.
pub(super) struct DeviceRoots<R> {
    pub(super) made: HashMap<Vec<u8>, R>,
    pub(super) list: List,
}

#[cfg(test)]
mod tests {
    use super::{TAG, parse};

    fn list(entries: &[&[u8]]) -> Vec<u8> {
        let mut out = TAG.to_vec();
        for e in entries {
            out.extend_from_slice(&(e.len() as u32).to_le_bytes());
            out.extend_from_slice(e);
        }
        out
    }

    #[test]
    fn whole_entries_are_read_in_order() {
        let bytes = list(&[b"first", b"second root", b"3"]);
        let (entries, whole) = parse(&bytes);
        assert_eq!(entries, [&b"first"[..], &b"second root"[..], &b"3"[..]]);
        assert_eq!(whole, bytes.len());
    }

    #[test]
    fn a_half_written_last_entry_is_cut_off() {
        let mut bytes = list(&[b"first", b"second"]);
        let kept = bytes.len();
        bytes.extend_from_slice(&100u32.to_le_bytes());
        bytes.extend_from_slice(b"only part of it");
        let (entries, whole) = parse(&bytes);
        assert_eq!(entries.len(), 2);
        assert_eq!(whole, kept);
        // and a length cut short
        let (entries, whole) = parse(&bytes[..kept + 2]);
        assert_eq!(entries.len(), 2);
        assert_eq!(whole, kept);
    }

    #[test]
    fn another_tag_or_none_starts_anew() {
        assert_eq!(parse(b"").1, 0);
        assert_eq!(parse(b"VICROOT1\x01\0\0\0x").1, 0);
        assert!(parse(b"NOVROOT").0.is_empty());
        assert_eq!(parse(TAG), (Vec::new(), TAG.len()));
    }
}
