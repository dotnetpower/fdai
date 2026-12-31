// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Reads the advisory archives of OSV.dev.
//!
//! The Ubuntu archive has 1 GB and unpacks to 10 GB, and a Console container has 2 GiB of memory. So
//! only the table of contents and one entry are in memory at a time.

use std::fs;
use std::io::{BufWriter, Read as _, Seek as _, SeekFrom, Write as _};
use std::path::Path;

use super::ubuntu_list::Useful;
use super::MAX_SINGLE_ENTRY_BYTES;

const MAX_ZIP_FILE_BYTES: u64 = 4 * 1024 * 1024 * 1024;
const MAX_CONTENTS_BYTES: u64 = 128 * 1024 * 1024;
const MAX_TOTAL_INFLATED_BYTES: u64 = 24 * 1024 * 1024 * 1024;
const MAX_COMPRESSION_RATIO: usize = 100;
const MAX_ZIP_ENTRIES: usize = 500_000;

fn u16_le(buf: &[u8], off: usize) -> Option<u16> {
    let bytes = buf.get(off..off.checked_add(2)?)?;
    Some(u16::from_le_bytes(bytes.try_into().ok()?))
}

fn u32_le(buf: &[u8], off: usize) -> Option<u32> {
    let bytes = buf.get(off..off.checked_add(4)?)?;
    Some(u32::from_le_bytes(bytes.try_into().ok()?))
}

fn u64_le(buf: &[u8], off: usize) -> Option<u64> {
    let bytes = buf.get(off..off.checked_add(8)?)?;
    Some(u64::from_le_bytes(bytes.try_into().ok()?))
}

fn read_at(file: &mut fs::File, offset: u64, len: usize) -> Option<Vec<u8>> {
    let mut buf = vec![0_u8; len];
    file.seek(SeekFrom::Start(offset)).ok()?;
    file.read_exact(&mut buf).ok()?;
    Some(buf)
}

/// Unpacked size, packed size, and place of an entry. A value that does not fit in 32 bits is in the
/// ZIP64 field (`0x0001`) of `extra`.
fn entry_fields(extra: &[u8], sizes_and_place: [u32; 3]) -> [u64; 3] {
    let mut out = sizes_and_place.map(u64::from);
    let mut pos = 0_usize;
    while let (Some(id), Some(len)) = (u16_le(extra, pos), u16_le(extra, pos + 2)) {
        let body = pos + 4;
        if id == 0x0001 {
            let mut off = body;
            for (value, short) in out.iter_mut().zip(sizes_and_place) {
                if short == u32::MAX {
                    if let Some(long) = u64_le(extra, off) {
                        *value = long;
                    }
                    off += 8;
                }
            }
            break;
        }
        pos = body + usize::from(len);
    }
    out
}

/// Number of entries, and place and length of the table of contents.
fn find_contents(file: &mut fs::File, file_len: u64) -> Result<(u64, u64, u64), String> {
    let tail_len = file_len.min(65_557 + 20);
    let tail_at = file_len - tail_len;
    let tail = read_at(file, tail_at, tail_len as usize).ok_or("zip_read_failed")?;
    let end = (0..=tail.len().saturating_sub(22))
        .rev()
        .find(|pos| u32_le(&tail, *pos) == Some(0x0605_4b50))
        .ok_or("zip_eocd_not_found")?;
    let mut entries = u64::from(u16_le(&tail, end + 10).unwrap_or(0));
    let mut place = u64::from(u32_le(&tail, end + 16).unwrap_or(0));
    let mut contents_end = tail_at + end as u64;

    // A large archive points to a second end record with 64-bit values.
    if (entries == 0xFFFF || place == u64::from(u32::MAX)) && end >= 20 {
        let locator = end - 20;
        if u32_le(&tail, locator) == Some(0x0706_4b50) {
            let long_end = u64_le(&tail, locator + 8).unwrap_or(0);
            if let Some(record) = read_at(file, long_end, 56) {
                if u32_le(&record, 0) == Some(0x0606_4b50) {
                    entries = u64_le(&record, 32).unwrap_or(0);
                    place = u64_le(&record, 48).unwrap_or(0);
                    contents_end = long_end;
                }
            }
        }
    }
    let len = contents_end.checked_sub(place).ok_or("zip_contents_misplaced")?;
    if len > MAX_CONTENTS_BYTES {
        return Err(format!("zip contents exceed max size ({len} bytes)"));
    }
    Ok((entries, place, len))
}

struct Entry<'a> {
    name: &'a str,
    /// Packing method, checksum, and both sizes, as they stand in the table of contents.
    fields: &'a [u8],
    packed: &'a [u8],
    json: &'a [u8],
}

/// Calls `on_entry(name, json_bytes)` for each `.json` entry that `wants(name)`, with guards against zip
/// bombs and path traversal. An archive that is too large is an error, because a part of a list looks
/// like a complete one.
pub(super) fn for_each_json_in_zip(
    zip_path: &Path,
    wants: impl Fn(&str) -> bool,
    on_entry: impl FnMut(&str, &[u8]),
) -> Result<usize, String> {
    for_each_json_up_to(zip_path, MAX_SINGLE_ENTRY_BYTES, wants, on_entry)
}

/// The same for an archive whose entries may have up to `max_entry` bytes.
pub(super) fn for_each_json_up_to(
    zip_path: &Path,
    max_entry: usize,
    wants: impl Fn(&str) -> bool,
    mut on_entry: impl FnMut(&str, &[u8]),
) -> Result<usize, String> {
    for_each_entry(zip_path, max_entry, wants, |entry| {
        on_entry(entry.name, entry.json);
        Ok(())
    })
}

/// Writes an archive with only the entries that `wants(name)` and `keeps(json_bytes)`.
pub(super) fn copy_entries(
    from: &Path,
    to: &Path,
    wants: impl Fn(&str) -> bool,
    useful: impl Fn(&[u8]) -> Useful,
) -> std::io::Result<()> {
    let mut out = BufWriter::new(fs::File::create(to)?);
    let (mut contents, mut place, mut count) = (Vec::new(), 0_u64, 0_u64);
    let copied = for_each_entry(from, MAX_SINGLE_ENTRY_BYTES, wants, |entry| {
        let (fields, packed) = match useful(entry.json) {
            Useful::Nothing => return Ok(()),
            Useful::All => (entry.fields.to_vec(), None),
            Useful::Part(json) => {
                let packed = miniz_oxide::deflate::compress_to_vec(&json, 6);
                // Method, the time of the entry, checksum and both sizes.
                // fdai-ignore: fdai-ql/rust-weak-crypto reason=the zip format asks for this checksum, and nothing relies on it for security
                let sizes = [crc32(&json), packed.len() as u32, json.len() as u32];
                ([&[8, 0], &entry.fields[2..6]].concat().into_iter().chain(sizes.iter().flat_map(|n| n.to_le_bytes())).collect(), Some(packed))
            }
        };
        let packed = packed.as_deref().unwrap_or(entry.packed);
        // A part of a list looks like a complete one, so a place that does not fit is an error.
        let offset = u32::try_from(place).map_err(|_| String::from("archive too large"))?;
        let name_len = (entry.name.len() as u16).to_le_bytes();
        let head = [&[20, 0, 0, 0][..], &fields, &name_len, &[0, 0]].concat();
        for part in [&0x0403_4b50_u32.to_le_bytes()[..], &head, entry.name.as_bytes(), packed] {
            out.write_all(part).map_err(|e| e.to_string())?;
            place += part.len() as u64;
        }
        contents.extend(0x0201_4b50_u32.to_le_bytes());
        contents.extend([20, 0]);
        contents.extend(head);
        contents.extend([0; 10]);
        contents.extend(offset.to_le_bytes());
        contents.extend(entry.name.as_bytes());
        count += 1;
        Ok(())
    });
    copied.map_err(std::io::Error::other)?;
    let (len, contents_end) = (contents.len() as u64, place + contents.len() as u64);
    // The long end record, the place of it, and the short one, which says to look at the long one.
    contents.extend(0x0606_4b50_u32.to_le_bytes());
    contents.extend(44_u64.to_le_bytes());
    contents.extend([45, 0, 45, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    [count, count, len, place].iter().for_each(|value| contents.extend(value.to_le_bytes()));
    contents.extend(0x0706_4b50_u32.to_le_bytes());
    contents.extend([0; 4]);
    contents.extend(contents_end.to_le_bytes());
    contents.extend(1_u32.to_le_bytes());
    contents.extend(0x0605_4b50_u32.to_le_bytes());
    contents.extend([0; 4]);
    contents.extend([0xFF; 12]);
    contents.extend([0, 0]);
    out.write_all(&contents)?;
    out.flush()
}

/// The checksum of the ZIP format.
fn crc32(bytes: &[u8]) -> u32 {
    !bytes.iter().fold(u32::MAX, |crc, byte| {
        (0..8).fold(crc ^ u32::from(*byte), |crc, _| (crc >> 1) ^ (0xEDB8_8320 & (crc & 1).wrapping_neg()))
    })
}

fn for_each_entry(
    zip_path: &Path,
    max_entry: usize,
    wants: impl Fn(&str) -> bool,
    mut on_entry: impl FnMut(Entry<'_>) -> Result<(), String>,
) -> Result<usize, String> {
    let meta = fs::symlink_metadata(zip_path)
        .map_err(|e| format!("cannot stat zip {}: {e}", zip_path.display()))?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err(format!("rejected symlink or non-file zip: {}", zip_path.display()));
    }
    if meta.len() > MAX_ZIP_FILE_BYTES {
        return Err(format!("zip exceeds max size ({} bytes)", meta.len()));
    }
    let mut file = fs::File::open(zip_path)
        .map_err(|e| format!("cannot read zip {}: {e}", zip_path.display()))?;
    let (entries, place, len) = find_contents(&mut file, meta.len())?;
    let contents = read_at(&mut file, place, len as usize).ok_or("zip_read_failed")?;

    let mut cursor = 0_usize;
    let mut processed = 0_usize;
    let mut total_inflated = 0_u64;
    for _ in 0..usize::try_from(entries).unwrap_or(usize::MAX).min(MAX_ZIP_ENTRIES) {
        let field16 = |off: usize| u16_le(&contents, cursor + off).map(usize::from);
        let field32 = |off: usize| u32_le(&contents, cursor + off);
        if field32(0) != Some(0x0201_4b50) {
            break;
        }
        let (Some(method), Some(name_len), Some(extra_len), Some(comment_len)) =
            (field16(10), field16(28), field16(30), field16(32))
        else {
            break;
        };
        let (Some(packed), Some(unpacked), Some(local)) = (field32(20), field32(24), field32(42)) else {
            break;
        };
        let name_at = cursor + 46;
        let extra_at = name_at + name_len;
        let next = extra_at + extra_len + comment_len;
        let (Some(name), Some(extra)) =
            (contents.get(name_at..extra_at), contents.get(extra_at..extra_at + extra_len))
        else {
            break;
        };
        let fields_at = cursor + 10;
        cursor = next;
        let Some(fields) = contents.get(fields_at..fields_at + 18) else {
            break;
        };

        let name = std::str::from_utf8(name).unwrap_or("");
        if !name.ends_with(".json")
            || name.contains("..")
            || name.starts_with('/')
            || name.contains('\\')
            || !wants(name)
        {
            continue;
        }
        let [unpacked, packed, local] = entry_fields(extra, [unpacked, packed, local]);
        if unpacked > max_entry as u64 || packed > max_entry as u64 {
            eprintln!("warning: {name} left out, because it is too large");
            continue;
        }
        let packed = packed as usize;
        // Reject suspicious compression ratios before inflating.
        // The large updates of SUSE repeat themselves up to 200 times.
        let ratio = if max_entry > MAX_SINGLE_ENTRY_BYTES { 10 * MAX_COMPRESSION_RATIO } else { MAX_COMPRESSION_RATIO };
        let too_dense = |size: usize| packed >= 64 && size > packed.saturating_mul(ratio);
        if too_dense(unpacked as usize) {
            eprintln!("warning: {name} left out, because it is packed too densely");
            continue;
        }
        let Some(header) = read_at(&mut file, local, 30) else {
            continue;
        };
        let (Some(0x0403_4b50), Some(name_len), Some(extra_len)) =
            (u32_le(&header, 0), u16_le(&header, 26), u16_le(&header, 28))
        else {
            continue;
        };
        let data_at = local + 30 + u64::from(name_len) + u64::from(extra_len);
        let Some(packed) = read_at(&mut file, data_at, packed) else {
            continue;
        };
        let inflated = match method {
            0 => None,
            8 => match miniz_oxide::inflate::decompress_to_vec_with_limit(&packed, max_entry) {
                Ok(inflated) if !too_dense(inflated.len()) => Some(inflated),
                _ => continue,
            },
            _ => continue,
        };
        let json = inflated.as_deref().unwrap_or(&packed);
        total_inflated += json.len() as u64;
        if total_inflated > MAX_TOTAL_INFLATED_BYTES {
            return Err(String::from("zip exceeds max unpacked size"));
        }
        on_entry(Entry { name, fields, packed: &packed, json })?;
        processed += 1;
    }
    Ok(processed)
}
