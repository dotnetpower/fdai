// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Unpacks the layers of an image while they arrive, with a limit for everything that can grow.
//!
//! A layer is never held as a whole: only the files that matter stay in memory, and a program keeps nothing
//! but its facts. So a large image needs little memory, and a bomb ends at a limit instead of the memory.

use analyzer_edb::CoverageLimit;
use std::cell::Cell;
use std::io::{self, BufRead, BufReader, Read};
use std::rc::Rc;

use crate::loader::{
    normalize_tar_path, parse_pax_headers, parse_tar_octal, should_retain_layer_file_content, trim_tar_str, ExtractedLayer,
    TarEntry, MAX_COMPRESSION_RATIO, MAX_LAYER_INFLATED_BYTES, MAX_RETAINED_BYTES, MAX_SINGLE_FILE_BYTES, MAX_TAR_ENTRIES,
    MAX_TOTAL_INFLATED_BYTES,
};
use crate::programs;

const MAX_HEADER_BYTES: usize = 1024 * 1024;
/// Small layers may pack very well, for example empty log files.
const RATIO_COUNTS_FROM: u64 = 32 * 1024 * 1024;
const MAX_LISTED_LARGE_FILES: usize = 10;

/// What one image may still use.
pub(crate) struct Budget {
    pub inflated: u64,
    pub retained: usize,
}

impl Default for Budget {
    fn default() -> Self {
        Self { inflated: MAX_TOTAL_INFLATED_BYTES, retained: MAX_RETAINED_BYTES }
    }
}

struct Counted<R> {
    inner: R,
    count: Rc<Cell<u64>>,
}

impl<R: Read> Read for Counted<R> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        let read = self.inner.read(out)?;
        self.count.set(self.count.get() + read as u64);
        Ok(read)
    }
}

/// Stops when the content grows over its limit or grows much more than any real file does.
struct Bounded<R> {
    inner: R,
    packed: Rc<Cell<u64>>,
    inflated: Rc<Cell<u64>>,
    limit: u64,
}

impl<R: Read> Read for Bounded<R> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        let read = self.inner.read(out)?;
        let inflated = self.inflated.get() + read as u64;
        self.inflated.set(inflated);
        if inflated > self.limit {
            return Err(io::Error::other(format!("more than {} MB unpacked", self.limit / 1024 / 1024)));
        }
        if inflated > RATIO_COUNTS_FROM && inflated > self.packed.get().saturating_mul(MAX_COMPRESSION_RATIO as u64) {
            return Err(io::Error::other("the content grows like a compression bomb"));
        }
        Ok(read)
    }
}

/// All frames of a Zstandard stream. Some build tools write one frame for each file.
struct ZstdFrames<R: BufRead> {
    decoder: Option<ruzstd::decoding::StreamingDecoder<R, ruzstd::decoding::FrameDecoder>>,
}

fn is_skipped_frame(start: &[u8]) -> bool {
    start.len() == 4 && start[0] & 0xf0 == 0x50 && start[1..] == [0x2a, 0x4d, 0x18]
}

impl<R: BufRead> ZstdFrames<R> {
    fn next(mut source: R) -> io::Result<Option<ruzstd::decoding::StreamingDecoder<R, ruzstd::decoding::FrameDecoder>>> {
        loop {
            let mut start = [0; 4];
            if source.fill_buf()?.is_empty() {
                return Ok(None);
            }
            // Every frame starts with four bytes that say what it is.
            let ready = source.fill_buf()?;
            if ready.len() >= 4 && !is_skipped_frame(&ready[..4]) {
                let decoder = ruzstd::decoding::StreamingDecoder::new(source).map_err(|e| io::Error::other(e.to_string()))?;
                return Ok(Some(decoder));
            }
            source.read_exact(&mut start)?;
            if !is_skipped_frame(&start) {
                return Err(io::Error::other("a damaged Zstandard frame"));
            }
            let mut size = [0; 4];
            source.read_exact(&mut size)?;
            io::copy(&mut source.by_ref().take(u64::from(u32::from_le_bytes(size))), &mut io::sink())?;
        }
    }
}

impl<R: BufRead> Read for ZstdFrames<R> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        while let Some(decoder) = self.decoder.as_mut() {
            let read = decoder.read(out)?;
            if read > 0 || out.is_empty() {
                return Ok(read);
            }
            if let Some(decoder) = self.decoder.take() {
                self.decoder = Self::next(decoder.into_inner())?;
            }
        }
        Ok(0)
    }
}

/// The unpacked content of a layer, whichever way it is packed.
fn unpacked<'a>(source: impl Read + 'a) -> io::Result<Box<dyn Read + 'a>> {
    let mut source = BufReader::with_capacity(256 * 1024, source);
    let start = source.fill_buf()?;
    Ok(if start.starts_with(&[0x1f, 0x8b]) {
        Box::new(flate2::bufread::MultiGzDecoder::new(source))
    } else if start.starts_with(&[0x28, 0xb5, 0x2f, 0xfd]) || is_skipped_frame(start.get(..4).unwrap_or_default()) {
        Box::new(ZstdFrames { decoder: ZstdFrames::next(source)? })
    } else {
        Box::new(source)
    })
}

/// Fills `out` as far as the source goes.
fn fill(source: &mut impl Read, out: &mut [u8]) -> io::Result<usize> {
    let mut filled = 0;
    while filled < out.len() {
        match source.read(&mut out[filled..]) {
            Ok(0) => break,
            Ok(read) => filled += read,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
    Ok(filled)
}

fn limit(code: &str, detail: String) -> CoverageLimit {
    CoverageLimit { code: code.to_owned(), detail }
}

/// Reads the files of a tar archive. With `retain_all`, every content is kept.
pub(crate) fn read_tar(
    source: &mut impl Read,
    layer_index: usize,
    retain_all: bool,
    retained: &mut usize,
    entries: &mut Vec<TarEntry>,
    limits: &mut Vec<CoverageLimit>,
) -> io::Result<()> {
    let (mut pax_path, mut pax_link, mut pax_size, mut long_name) = (None, None, None, None);
    let mut header = [0_u8; 512];
    let mut offset = 0_u64;
    let mut large = 0_usize;
    while fill(source, &mut header)? == 512 && header.iter().any(|b| *b != 0) {
        offset += 512;
        if entries.len() >= MAX_TAR_ENTRIES {
            limits.push(limit("image.tar_entries_capped", format!("tar entry scan capped at {MAX_TAR_ENTRIES} entries")));
            break;
        }
        let kind = header[156];
        let size = pax_size.take().unwrap_or_else(|| parse_tar_octal(&header[124..136]));
        let padding = (512 - size % 512) % 512;
        let mut body = source.by_ref().take(size);
        offset += size + padding;
        let is_header = matches!(kind, b'x' | b'L' | b'g' | b'K');
        let mut data = Vec::new();
        let mut entry = TarEntry { entry_type: kind, size: size as usize, ..TarEntry::default() };
        if is_header {
            body.by_ref().take(MAX_HEADER_BYTES as u64).read_to_end(&mut data)?;
        } else {
            let prefix = trim_tar_str(&header[345..500]);
            let short = trim_tar_str(&header[0..100]);
            let short = if prefix.is_empty() { short } else { format!("{prefix}/{short}") };
            let name = pax_path.take().or(long_name.take()).unwrap_or(short);
            entry.mode = parse_tar_octal(&header[100..108]) as u32;
            entry.link_target = pax_link.take().unwrap_or_else(|| trim_tar_str(&header[157..257]));
            entry.path = normalize_tar_path(&name).unwrap_or_default();
            if entry.path.is_empty() && name.contains("..") {
                limits.push(limit("image.tar_path_traversal_blocked", format!("blocked unsafe tar path: {name}")));
            }
            if matches!(kind, b'0' | 0) && !entry.path.is_empty() {
                data.resize(entry.size.min(64), 0);
                let start = fill(&mut body, &mut data)?;
                data.truncate(start);
                let is_program = !retain_all && programs::is_program(&entry.path, &data);
                let keep = retain_all || is_program || should_retain_layer_file_content(&entry.path, entry.size);
                if is_program && entry.size > MAX_SINGLE_FILE_BYTES {
                    large += 1;
                    if large <= MAX_LISTED_LARGE_FILES {
                        limits.push(limit("image.program_too_large", format!("{} was not read, because it is too large", entry.path)));
                    }
                    data.clear();
                } else if keep && !is_program && !retain_all && entry.size > *retained {
                    limits.push(limit("image.content_capped", format!("{} was not read, because the image has too much text", entry.path)));
                    data.clear();
                } else if keep {
                    data.reserve(entry.size.min(MAX_SINGLE_FILE_BYTES));
                    body.by_ref().read_to_end(&mut data)?;
                    if is_program {
                        entry.facts = programs::facts(&entry.path, layer_index, &data).map(Box::new);
                        data.clear();
                    } else if !retain_all {
                        *retained -= data.len().min(*retained);
                    }
                } else {
                    data.clear();
                }
            }
        }
        io::copy(&mut body, &mut io::sink())?;
        if body.limit() > 0 || io::copy(&mut source.by_ref().take(padding), &mut io::sink())? < padding {
            limits.push(limit("image.tar_truncated", format!("tar entry truncated at offset {offset}")));
            break;
        }
        match kind {
            b'x' => {
                let mut pax = parse_pax_headers(&data);
                pax_path = pax.remove("path");
                pax_link = pax.remove("linkpath");
                pax_size = pax.get("size").and_then(|s| s.parse().ok());
            }
            b'L' => long_name = Some(trim_tar_str(&data)),
            b'g' | b'K' => {}
            _ if entry.path.is_empty() => {}
            _ => {
                data.shrink_to_fit();
                entry.data = data;
                entries.push(entry);
            }
        }
    }
    Ok(())
}

/// Reads one layer. What could not be read is in `limits`, and never silently missing.
pub(crate) fn read_layer(
    index: usize,
    digest: String,
    created_by: String,
    source: impl Read,
    budget: &mut Budget,
    limits: &mut Vec<CoverageLimit>,
) -> ExtractedLayer {
    let (packed, inflated) = (Rc::new(Cell::new(0)), Rc::new(Cell::new(0)));
    let mut entries = Vec::new();
    let limit_bytes = budget.inflated.min(MAX_LAYER_INFLATED_BYTES);
    let done = unpacked(Counted { inner: source, count: Rc::clone(&packed) }).and_then(|inner| {
        let mut source = Bounded { inner, packed: Rc::clone(&packed), inflated: Rc::clone(&inflated), limit: limit_bytes };
        read_tar(&mut source, index, false, &mut budget.retained, &mut entries, limits)?;
        io::copy(&mut source, &mut io::sink())
    });
    if let Err(reason) = done {
        limits.push(limit("image.layer_decompress_blocked", format!("layer[{index}] {digest}: {reason}")));
    }
    budget.inflated = budget.inflated.saturating_sub(inflated.get());
    let mut layer = ExtractedLayer { index, digest, created_by, entries: Vec::new(), whiteouts: Vec::new(), opaque_dirs: Vec::new() };
    for entry in entries {
        let (folder, name) = entry.path.rsplit_once('/').unwrap_or(("", &entry.path));
        if name == ".wh..wh..opq" {
            layer.opaque_dirs.push(folder.to_owned());
        } else if let Some(deleted) = name.strip_prefix(".wh.") {
            layer.whiteouts.push(if folder.is_empty() { deleted.to_owned() } else { format!("{folder}/{deleted}") });
        } else {
            layer.entries.push(entry);
        }
    }
    layer
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::io::Write as _;

    pub(crate) fn tar(files: &[(&str, u8, &str, &[u8])]) -> Vec<u8> {
        let mut out = Vec::new();
        for (name, kind, link, body) in files {
            let mut header = [0_u8; 512];
            header[..name.len()].copy_from_slice(name.as_bytes());
            header[124..135].copy_from_slice(format!("{:011o}", body.len()).as_bytes());
            header[156] = *kind;
            header[157..157 + link.len()].copy_from_slice(link.as_bytes());
            out.extend(header);
            out.extend(*body);
            out.resize(out.len().div_ceil(512) * 512, 0);
        }
        out.resize(out.len() + 1024, 0);
        out
    }

    pub(crate) fn gzip(data: &[u8]) -> Vec<u8> {
        let mut out = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        out.write_all(data).and_then(|()| out.finish()).unwrap_or_default()
    }

    fn layer(data: &[u8]) -> (ExtractedLayer, Vec<CoverageLimit>) {
        let mut limits = Vec::new();
        let layer = read_layer(0, String::from("sha256:l"), String::new(), data, &mut Budget::default(), &mut limits);
        (layer, limits)
    }

    #[test]
    fn a_layer_reads_the_same_however_it_is_packed() {
        let plain = tar(&[("etc/os-release", b'0', "", b"ID=debian\n"), ("app/.wh.old", b'0', "", b""), ("big.bin", b'0', "", &[7; 3000])]);
        let zstd = |part: &[u8]| ruzstd::encoding::compress_to_vec(part, ruzstd::encoding::CompressionLevel::Fastest);
        let mut frames = zstd(&plain[..700]);
        frames.extend([0x50, 0x2a, 0x4d, 0x18, 3, 0, 0, 0, 1, 2, 3]);
        frames.extend(zstd(&plain[700..]));
        for data in [plain.clone(), gzip(&plain), frames] {
            let (layer, limits) = layer(&data);
            assert!(limits.is_empty(), "{limits:?}");
            assert_eq!(layer.whiteouts, ["app/old"]);
            assert_eq!(layer.entries[0].data, b"ID=debian\n");
            assert_eq!((layer.entries[1].size, layer.entries[1].data.len()), (3000, 0), "not kept");
        }
    }

    #[test]
    fn a_bomb_a_path_out_of_the_image_and_a_cut_layer_are_reported() {
        let codes = |data: &[u8]| layer(data).1.into_iter().map(|l| l.code).collect::<Vec<_>>();
        let bomb = gzip(&tar(&[("zeros", b'0', "", &vec![0; 64 * 1024 * 1024])]));
        assert_eq!(codes(&bomb), ["image.layer_decompress_blocked"]);
        let escape = tar(&[("../../etc/passwd", b'0', "", b"x"), ("link", b'2', "/etc/shadow", b"")]);
        assert_eq!(codes(&escape), ["image.tar_path_traversal_blocked"]);
        assert_eq!(layer(&escape).0.entries[0].link_target, "/etc/shadow", "a link is only text");
        assert_eq!(codes(&tar(&[("a.txt", b'0', "", &[b'a'; 2000])])[..1200]), ["image.tar_truncated"]);
        assert_eq!(codes(&gzip(&escape)[..60]), ["image.layer_decompress_blocked"]);
    }
}
