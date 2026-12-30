// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Reads a ZIP archive, such as a Java library, through its table of contents.
//!
//! The table names every file, also when the local header leaves the size out. Nothing is written to a
//! disk, so the name of an entry is only text here and never a path.

const MAX_ENTRIES: usize = 65_535;
const END_BYTES: usize = 22;
const MAX_RATIO: usize = 200;

#[derive(Debug, Clone)]
pub(crate) struct ZipEntry {
    pub name: String,
    pub size: usize,
    method: u16,
    packed: usize,
    at: usize,
}

fn u16_at(data: &[u8], at: usize) -> Option<usize> {
    data.get(at..at + 2).map(|b| usize::from(u16::from_le_bytes([b[0], b[1]])))
}

fn u32_at(data: &[u8], at: usize) -> Option<usize> {
    data.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize)
}

/// Every file of the archive. `None` when the table of contents is missing or damaged.
pub(crate) fn entries(data: &[u8]) -> Option<Vec<ZipEntry>> {
    let newest = data.len().checked_sub(END_BYTES)?;
    let oldest = newest.saturating_sub(65_535);
    let end = (oldest..=newest).rev().find(|at| data[*at..].starts_with(b"PK\x05\x06"))?;
    let count = u16_at(data, end + 10)?.min(MAX_ENTRIES);
    let (table_size, table_at) = (u32_at(data, end + 12)?, u32_at(data, end + 16)?);
    // A program in front of the archive, as Spring Boot writes it, moves all positions.
    let moved = end.checked_sub(table_size)?.checked_sub(table_at)?;
    let mut at = table_at + moved;
    let mut found = Vec::with_capacity(count);
    for _ in 0..count {
        if !data.get(at..)?.starts_with(b"PK\x01\x02") {
            return None;
        }
        let (name, extra, comment) = (u16_at(data, at + 28)?, u16_at(data, at + 30)?, u16_at(data, at + 32)?);
        let text = data.get(at + 46..at + 46 + name)?;
        found.push(ZipEntry {
            name: String::from_utf8_lossy(text).into_owned(),
            method: u16_at(data, at + 10)? as u16,
            packed: u32_at(data, at + 20)?,
            size: u32_at(data, at + 24)?,
            at: u32_at(data, at + 42)?.checked_add(moved)?,
        });
        at += 46 + name + extra + comment;
    }
    Some(found)
}

/// The content of one entry, or `None` when it is larger than `max`, encrypted, damaged, or a bomb.
pub(crate) fn read(data: &[u8], entry: &ZipEntry, max: usize) -> Option<Vec<u8>> {
    if entry.size > max || !data.get(entry.at..)?.starts_with(b"PK\x03\x04") || u16_at(data, entry.at + 6)? & 1 != 0 {
        return None;
    }
    let start = entry.at + 30 + u16_at(data, entry.at + 26)? + u16_at(data, entry.at + 28)?;
    let packed = data.get(start..start.checked_add(entry.packed)?)?;
    match entry.method {
        0 => Some(packed.to_vec()),
        8 if entry.size <= packed.len().max(64).saturating_mul(MAX_RATIO) => {
            miniz_oxide::inflate::decompress_to_vec_with_limit(packed, entry.size).ok()
        }
        _ => None,
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// An archive with packed entries, whose local headers leave the sizes out as `jar` writes them.
    pub(crate) fn archive(files: &[(&str, &[u8])]) -> Vec<u8> {
        let (mut out, mut table) = (Vec::new(), Vec::new());
        for (name, body) in files {
            let packed = miniz_oxide::deflate::compress_to_vec(body, 6);
            let at = out.len() as u32;
            out.extend(b"PK\x03\x04\x14\0\x08\0\x08\0");
            out.extend([0; 16]);
            out.extend((name.len() as u16).to_le_bytes());
            out.extend([0; 2]);
            out.extend(name.as_bytes());
            out.extend(&packed);
            table.extend(b"PK\x01\x02\x14\0\x14\0\x08\0\x08\0");
            table.extend([0; 8]);
            table.extend((packed.len() as u32).to_le_bytes());
            table.extend((body.len() as u32).to_le_bytes());
            table.extend((name.len() as u16).to_le_bytes());
            table.extend([0; 12]);
            table.extend(at.to_le_bytes());
            table.extend(name.as_bytes());
        }
        let at = out.len() as u32;
        out.extend(&table);
        out.extend(b"PK\x05\x06\0\0\0\0");
        out.extend((files.len() as u16).to_le_bytes());
        out.extend((files.len() as u16).to_le_bytes());
        out.extend((table.len() as u32).to_le_bytes());
        out.extend(at.to_le_bytes());
        out.extend([0; 2]);
        out
    }

    #[test]
    fn entries_are_read_without_local_sizes_and_behind_a_start_script() {
        let mut data = b"#!/bin/sh\n".to_vec();
        data.extend(archive(&[("../../etc/passwd", b"text"), ("b", b"more")]));
        let found = entries(&data).unwrap_or_default();
        assert_eq!(found.len(), 2);
        assert_eq!(read(&data, &found[0], 100).as_deref(), Some(&b"text"[..]));
        assert_eq!(read(&data, &found[1], 3), None, "larger than allowed");
    }

    #[test]
    fn a_bomb_and_a_damaged_table_are_refused() {
        let data = archive(&[("zeros", &vec![0; 4_000_000])]);
        let found = entries(&data).unwrap_or_default();
        assert_eq!(read(&data, &found[0], usize::MAX), None);
        assert!(entries(&data[..data.len() / 2]).is_none());
        assert!(entries(b"PK").is_none());
    }
}
