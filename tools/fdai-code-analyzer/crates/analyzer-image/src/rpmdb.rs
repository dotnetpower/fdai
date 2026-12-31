// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Reads the package database of an RPM distribution: `rpmdb.sqlite`, the Berkeley file `Packages` of Red Hat 8
//! and older, and `Packages.db` of SUSE.
//!
//! An SQLite file with a table `Packages(hnum, blob)`, whose blob is an RPM header. This reads that one
//! table and nothing else of SQLite. The file comes from an image, so each offset is checked, each page
//! is read once, and the sizes have a limit.

use std::collections::BTreeSet;

const MAX_BLOB_BYTES: usize = 32 * 1024 * 1024;
const MAX_PACKAGES: usize = 50_000;
const MAX_FILES_PER_PACKAGE: usize = 200_000;

const TAG_NAME: u32 = 1000;
const TAG_VERSION: u32 = 1001;
const TAG_RELEASE: u32 = 1002;
const TAG_EPOCH: u32 = 1003;
const TAG_SOURCE_RPM: u32 = 1044;
const TAG_DIR_INDEXES: u32 = 1116;
const TAG_BASE_NAMES: u32 = 1117;
const TAG_DIR_NAMES: u32 = 1118;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct RpmPackage {
    pub name: String,
    /// `[epoch:]version-release`, without an epoch of zero.
    pub version: String,
    pub source_rpm: String,
    pub files: Vec<String>,
}

/// `epoch` is empty, `0` and `(none)` for a package without one.
pub(crate) fn version_with_epoch(epoch: &str, version: &str) -> String {
    match epoch.trim().parse::<u64>() {
        Ok(epoch) if epoch > 0 => format!("{epoch}:{version}"),
        _ => version.to_owned(),
    }
}

/// Name and version of `openssl-3.3.5-1.azl3.src.rpm`.
pub(crate) fn split_source_rpm(file: &str) -> Option<(&str, &str)> {
    let stem = file.trim().strip_suffix(".src.rpm")?;
    let release_at = stem.rfind('-')?;
    let version_at = stem[..release_at].rfind('-')?;
    (version_at > 0).then(|| (&stem[..version_at], &stem[version_at + 1..]))
}

/// The version of the source package. Its file name has no epoch, and a package of the same version has the same one.
pub(crate) fn source_version(package: &str, source: &str) -> String {
    match package.split_once(':') {
        Some((epoch, version)) if version == source => format!("{epoch}:{source}"),
        _ => source.to_owned(),
    }
}

/// All installed packages, or why they cannot be read. A part of them would look like a complete list.
pub(crate) fn read_packages(db: &[u8]) -> Result<Vec<RpmPackage>, &'static str> {
    let mut packages = Vec::new();
    let mut take = |header: &[u8]| {
        let package = parse_header(header).ok_or("unreadable package header")?;
        if packages.len() >= MAX_PACKAGES {
            return Err("too many packages");
        }
        // A signing key is stored like a package.
        if package.name != "gpg-pubkey" {
            packages.push(package);
        }
        Ok(())
    };
    if db.starts_with(b"RpmP") {
        slots(db, &mut take)?;
    } else if le_u32(db, 12) == Some(0x0006_1561) {
        berkeley(db, &mut take)?;
    } else {
        let reader = Sqlite::open(db).ok_or("not a known package database")?;
        let mut root = None;
        reader.for_each_row(1, &mut |row| {
            let columns = record_columns(row).ok_or("unreadable schema")?;
            let text = |i: usize| columns.get(i).map(|c| c.bytes);
            if text(0) == Some(b"table") && text(1) == Some(b"Packages") {
                root = columns.get(3).map(Column::integer);
            }
            Ok(())
        })?;
        let root = root.and_then(|page| u32::try_from(page).ok()).ok_or("no Packages table")?;
        reader.for_each_row(root, &mut |row| {
            let columns = record_columns(row).ok_or("unreadable row")?;
            take(columns.get(1).ok_or("unreadable row")?.bytes)
        })?;
    }
    // A database without any package is one that was not understood.
    if packages.is_empty() { Err("no packages found") } else { Ok(packages) }
}

fn le_u16(buf: &[u8], at: usize) -> Option<usize> {
    let bytes = buf.get(at..at.checked_add(2)?)?;
    Some(usize::from(u16::from_le_bytes(bytes.try_into().ok()?)))
}

fn le_u32(buf: &[u8], at: usize) -> Option<u32> {
    let bytes = buf.get(at..at.checked_add(4)?)?;
    Some(u32::from_le_bytes(bytes.try_into().ok()?))
}

/// The hash file of Berkeley DB. Each page has pairs of key and value, and a long value goes on in other pages.
fn berkeley(db: &[u8], on_header: &mut OnRow<'_>) -> Result<(), &'static str> {
    const DAMAGED: &str = "damaged database page";
    let size = le_u32(db, 20).map(|size| size as usize).filter(|size| (512..=65_536).contains(size) && size.is_power_of_two()).ok_or(DAMAGED)?;
    let page = |number: usize| db.get(number.checked_mul(size)?..number.checked_add(1)?.checked_mul(size)?);
    let long = |entry: &[u8]| -> Option<Vec<u8>> {
        let (mut next, len) = (le_u32(entry, 4)? as usize, le_u32(entry, 8)? as usize);
        let mut out = Vec::new();
        // Each step adds data, so a chain that leads back to itself ends at the length.
        while out.len() < len.min(MAX_BLOB_BYTES) && next != 0 {
            let more = page(next)?;
            let part = more.get(26..26 + le_u16(more, 22)?).filter(|part| !part.is_empty())?;
            out.extend_from_slice(part);
            next = le_u32(more, 16)? as usize;
        }
        (out.len() == len).then_some(out)
    };
    for number in 1..db.len() / size {
        let this = page(number).ok_or(DAMAGED)?;
        if !matches!(this[25], 2 | 13) {
            continue;
        }
        let count = le_u16(this, 20).ok_or(DAMAGED)?;
        let start = |i: usize| le_u16(this, 26 + 2 * i);
        for i in (1..count).step_by(2) {
            let (from, to) = (start(i).ok_or(DAMAGED)?, start(i - 1).ok_or(DAMAGED)?);
            let entry = this.get(from..).ok_or(DAMAGED)?;
            let whole;
            let header = match entry.first() {
                Some(1) => this.get(from + 1..to).ok_or(DAMAGED)?,
                Some(3) => {
                    whole = long(entry).ok_or(DAMAGED)?;
                    &whole
                }
                _ => return Err(DAMAGED),
            };
            // The record number 0 holds the next free number and not a package.
            if header.len() > 24 {
                on_header(header)?;
            }
        }
    }
    Ok(())
}

/// The file of SUSE. A table at its start has a slot for each package, with the place of its header.
fn slots(db: &[u8], on_header: &mut OnRow<'_>) -> Result<(), &'static str> {
    const DAMAGED: &str = "damaged database page";
    let end = (le_u32(db, 12).ok_or(DAMAGED)? as usize).checked_mul(4096).filter(|end| *end <= db.len()).ok_or(DAMAGED)?;
    for at in (32..end).step_by(16) {
        let (number, block) = (le_u32(db, at + 4).ok_or(DAMAGED)?, le_u32(db, at + 8).ok_or(DAMAGED)? as usize);
        if db.get(at..at + 4) != Some(b"Slot") || number == 0 || block == 0 {
            continue;
        }
        let from = block * 16;
        let len = le_u32(db, from + 12).ok_or(DAMAGED)? as usize;
        on_header(db.get(from + 16..from + 16 + len).filter(|_| len <= MAX_BLOB_BYTES).ok_or(DAMAGED)?)?;
    }
    Ok(())
}

fn be_u16(buf: &[u8], at: usize) -> Option<usize> {
    let bytes = buf.get(at..at.checked_add(2)?)?;
    Some(usize::from(u16::from_be_bytes(bytes.try_into().ok()?)))
}

fn be_u32(buf: &[u8], at: usize) -> Option<u32> {
    let bytes = buf.get(at..at.checked_add(4)?)?;
    Some(u32::from_be_bytes(bytes.try_into().ok()?))
}

/// An SQLite integer of one to nine bytes, and the place after it.
fn varint(buf: &[u8], at: usize) -> Option<(u64, usize)> {
    let mut value = 0_u64;
    for i in 0..9 {
        let byte = *buf.get(at.checked_add(i)?)?;
        if i == 8 {
            return Some(((value << 8) | u64::from(byte), at + 9));
        }
        value = (value << 7) | u64::from(byte & 0x7f);
        if byte & 0x80 == 0 {
            return Some((value, at + i + 1));
        }
    }
    None
}

struct Sqlite<'a> {
    db: &'a [u8],
    page_size: usize,
    /// Bytes of a page that hold data.
    usable: usize,
}

type OnRow<'f> = dyn FnMut(&[u8]) -> Result<(), &'static str> + 'f;

impl<'a> Sqlite<'a> {
    fn open(db: &'a [u8]) -> Option<Self> {
        if !db.starts_with(b"SQLite format 3\0") {
            return None;
        }
        let page_size = match be_u16(db, 16)? {
            1 => 65_536,
            size if size >= 512 && size.is_power_of_two() => size,
            _ => return None,
        };
        let usable = page_size.checked_sub(usize::from(*db.get(20)?)).filter(|u| *u >= 480)?;
        Some(Self { db, page_size, usable })
    }

    fn page(&self, number: u32) -> Option<&'a [u8]> {
        let start = (number as usize).checked_sub(1)?.checked_mul(self.page_size)?;
        self.db.get(start..start.checked_add(self.page_size)?)
    }

    fn for_each_row(&self, root: u32, on_row: &mut OnRow<'_>) -> Result<(), &'static str> {
        const DAMAGED: &str = "damaged database page";
        let mut seen = BTreeSet::new();
        let mut open = vec![root];
        while let Some(number) = open.pop() {
            if !seen.insert(number) {
                return Err(DAMAGED);
            }
            let page = self.page(number).ok_or(DAMAGED)?;
            let head = if number == 1 { 100 } else { 0 };
            let cells = be_u16(page, head + 3).ok_or(DAMAGED)?;
            let interior = match page[head] {
                0x05 => true,
                0x0d => false,
                _ => return Err(DAMAGED),
            };
            let pointers = head + if interior { 12 } else { 8 };
            for i in 0..cells {
                let cell = be_u16(page, pointers + 2 * i).ok_or(DAMAGED)?;
                if interior {
                    open.push(be_u32(page, cell).ok_or(DAMAGED)?);
                } else {
                    on_row(&self.payload(page, cell).ok_or(DAMAGED)?)?;
                }
            }
            if interior {
                open.push(be_u32(page, head + 8).ok_or(DAMAGED)?);
            }
        }
        Ok(())
    }

    /// The bytes of a row. A long row goes on in a chain of other pages.
    fn payload(&self, page: &[u8], cell: usize) -> Option<Vec<u8>> {
        let (len, at) = varint(page, cell)?;
        let (_row_id, at) = varint(page, at)?;
        let len = usize::try_from(len).ok().filter(|len| *len <= MAX_BLOB_BYTES)?;
        let most = self.usable - 35;
        let local = if len <= most {
            len
        } else {
            let least = (self.usable - 12) * 32 / 255 - 23;
            let fitting = least + (len - least) % (self.usable - 4);
            if fitting <= most { fitting } else { least }
        };
        let mut out = page.get(at..at.checked_add(local)?)?.to_vec();
        if local == len {
            return Some(out);
        }
        let mut next = be_u32(page, at + local)?;
        while out.len() < len {
            let more = self.page(next)?;
            let take = (len - out.len()).min(self.usable - 4);
            out.extend_from_slice(more.get(4..4 + take)?);
            next = be_u32(more, 0)?;
        }
        Some(out)
    }
}

struct Column<'a> {
    kind: u64,
    bytes: &'a [u8],
}

impl Column<'_> {
    fn integer(&self) -> u64 {
        match self.kind {
            9 => 1,
            1..=6 => self.bytes.iter().fold(0, |value, byte| (value << 8) | u64::from(*byte)),
            _ => 0,
        }
    }
}

fn record_columns(record: &[u8]) -> Option<Vec<Column<'_>>> {
    let (head_len, mut at) = varint(record, 0)?;
    let head_len = usize::try_from(head_len).ok()?;
    let mut body = head_len;
    let mut columns = Vec::new();
    while at < head_len {
        let (kind, next) = varint(record, at)?;
        at = next;
        let len = match kind {
            0 | 8 | 9 => 0,
            1..=4 => kind as usize,
            5 => 6,
            6 | 7 => 8,
            10 | 11 => return None,
            _ => usize::try_from((kind - 12) / 2).ok()?,
        };
        let end = body.checked_add(len)?;
        columns.push(Column { kind, bytes: record.get(body..end)? });
        body = end;
    }
    Some(columns)
}

/// Two counts, an index of `tag, type, offset, count`, and then the values.
fn parse_header(blob: &[u8]) -> Option<RpmPackage> {
    let entries = be_u32(blob, 0)? as usize;
    let store_at = entries.checked_mul(16)?.checked_add(8)?;
    let store = blob.get(store_at..)?;
    let find = |wanted: u32| -> Option<(usize, usize)> {
        (0..entries).find_map(|i| {
            let at = 8 + 16 * i;
            (be_u32(blob, at)? == wanted)
                .then(|| Some((be_u32(blob, at + 8)? as usize, be_u32(blob, at + 12)? as usize)))?
        })
    };
    let texts = |tag: u32| -> Vec<&str> {
        let Some((offset, count)) = find(tag) else {
            return Vec::new();
        };
        let rest = store.get(offset..).unwrap_or_default();
        let parts = rest.split(|b| *b == 0).take(count.min(MAX_FILES_PER_PACKAGE));
        parts.map(|part| std::str::from_utf8(part).unwrap_or("")).collect()
    };
    let text = |tag: u32| texts(tag).first().copied().unwrap_or("").to_owned();

    let (name, version, release) = (text(TAG_NAME), text(TAG_VERSION), text(TAG_RELEASE));
    if name.is_empty() || version.is_empty() {
        return None;
    }
    let epoch = find(TAG_EPOCH).and_then(|(offset, _)| be_u32(store, offset)).unwrap_or(0);
    let folders = texts(TAG_DIR_NAMES);
    let folder_of = find(TAG_DIR_INDEXES).map_or(0, |(offset, _)| offset);
    let files = texts(TAG_BASE_NAMES)
        .iter()
        .enumerate()
        .filter_map(|(i, base)| {
            let folder = folders.get(be_u32(store, folder_of + 4 * i)? as usize)?;
            Some(format!("{}{base}", folder.trim_start_matches('/')))
        })
        .collect();
    Some(RpmPackage {
        version: version_with_epoch(&epoch.to_string(), &format!("{version}-{release}")),
        name,
        source_rpm: text(TAG_SOURCE_RPM),
        files,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header(name: &str, epoch: u32, files: &[(u32, &str)], padding: usize) -> Vec<u8> {
        let mut store = Vec::new();
        let mut index = Vec::new();
        let mut add = |tag: u32, kind: u32, count: usize, bytes: &[u8]| {
            while store.len() % 4 != 0 {
                store.push(0);
            }
            for value in [tag, kind, store.len() as u32, count as u32] {
                index.extend(value.to_be_bytes());
            }
            store.extend_from_slice(bytes);
        };
        add(TAG_NAME, 6, 1, format!("{name}\0").as_bytes());
        add(TAG_VERSION, 6, 1, b"3.3.5\0");
        add(TAG_RELEASE, 6, 1, b"1.azl3\0");
        add(TAG_EPOCH, 4, 1, &epoch.to_be_bytes());
        add(TAG_SOURCE_RPM, 6, 1, b"openssl-3.3.5-1.azl3.src.rpm\0");
        let folders: Vec<u8> = files.iter().flat_map(|(folder, _)| folder.to_be_bytes()).collect();
        let bases: String = files.iter().map(|(_, base)| format!("{base}\0")).collect();
        add(TAG_DIR_INDEXES, 4, files.len(), &folders);
        add(TAG_BASE_NAMES, 8, files.len(), bases.as_bytes());
        add(TAG_DIR_NAMES, 8, 2, b"/usr/lib/\0/etc/\0");
        add(9999, 7, padding, &vec![7; padding]);
        let mut out = (index.len() as u32 / 16).to_be_bytes().to_vec();
        out.extend((store.len() as u32).to_be_bytes());
        out.extend(index);
        out.extend(store);
        out
    }

    fn put_varint(out: &mut Vec<u8>, value: usize) {
        if value >= 1 << 14 {
            out.push((value >> 14) as u8 | 0x80);
        }
        if value >= 1 << 7 {
            out.push((value >> 7) as u8 | 0x80);
        }
        out.push(value as u8 & 0x7f);
    }

    /// A row: `(null or text columns, blob or number at the end)`.
    fn row(columns: &[(usize, &[u8])]) -> Vec<u8> {
        let mut kinds = Vec::new();
        for (kind, _) in columns {
            put_varint(&mut kinds, *kind);
        }
        let mut out = vec![kinds.len() as u8 + 1];
        out.extend(kinds);
        columns.iter().for_each(|(_, bytes)| out.extend_from_slice(bytes));
        out
    }

    const PAGE: usize = 1024;

    fn leaf(head: usize, rows: &[Vec<u8>], first_overflow: u32) -> (Vec<u8>, Vec<Vec<u8>>) {
        let (mut page, mut end, mut overflow) = (vec![0_u8; PAGE], PAGE, Vec::new());
        page[head] = 0x0d;
        page[head + 4] = rows.len() as u8;
        for (i, row) in rows.iter().enumerate() {
            let mut cell = Vec::new();
            put_varint(&mut cell, row.len());
            cell.push(i as u8 + 1);
            let least = (PAGE - 12) * 32 / 255 - 23;
            let fitting = least + row.len().saturating_sub(least) % (PAGE - 4);
            let local = match row.len() {
                len if len <= PAGE - 35 => len,
                _ if fitting <= PAGE - 35 => fitting,
                _ => least,
            };
            cell.extend(&row[..local]);
            if local < row.len() {
                cell.extend((first_overflow + overflow.len() as u32).to_be_bytes());
                let chunks: Vec<_> = row[local..].chunks(PAGE - 4).collect();
                for (n, chunk) in chunks.iter().enumerate() {
                    let last = n + 1 == chunks.len();
                    let next = if last { 0 } else { first_overflow + overflow.len() as u32 + 1 };
                    let mut more = next.to_be_bytes().to_vec();
                    more.extend_from_slice(chunk);
                    more.resize(PAGE, 0);
                    overflow.push(more);
                }
            }
            end -= cell.len();
            page[end..end + cell.len()].copy_from_slice(&cell);
            page[head + 8 + 2 * i..head + 10 + 2 * i].copy_from_slice(&(end as u16).to_be_bytes());
        }
        (page, overflow)
    }

    /// Page 1 has the schema, page 2 joins the leaves 3 and 4, and the long rows go on from page 5.
    fn database(first: Vec<u8>, second: Vec<u8>) -> Vec<u8> {
        let schema = row(&[(23, b"table"), (29, b"Packages"), (29, b"Packages"), (1, &[2]), (13, b"")]);
        let (mut one, _) = leaf(100, &[schema], 0);
        one[..16].copy_from_slice(b"SQLite format 3\0");
        one[16..18].copy_from_slice(&(PAGE as u16).to_be_bytes());
        let package = |blob: Vec<u8>| row(&[(0, b""), (12 + 2 * blob.len(), &blob)]);
        let (three, more_three) = leaf(0, &[package(first)], 5);
        let (four, more_four) = leaf(0, &[package(second)], 5 + more_three.len() as u32);
        let mut two = vec![0_u8; PAGE];
        two[0] = 0x05;
        two[4] = 1;
        two[8..12].copy_from_slice(&4_u32.to_be_bytes());
        two[12..14].copy_from_slice(&1000_u16.to_be_bytes());
        two[1000..1004].copy_from_slice(&3_u32.to_be_bytes());
        [vec![one, two, three, four], more_three, more_four].concat().concat()
    }

    #[test]
    fn packages_of_several_pages_and_long_rows_are_read() {
        let db = database(
            header("openssl-libs", 0, &[(0, "libssl.so.3"), (1, "openssl.cnf")], 5_000),
            header("bind", 2, &[], 0),
        );
        let packages = read_packages(&db);
        assert!(packages.is_ok(), "{packages:?}");
        let mut packages = packages.unwrap_or_default();
        packages.sort_by(|a, b| a.name.cmp(&b.name));
        assert_eq!(packages.len(), 2);
        assert_eq!((packages[0].name.as_str(), packages[0].version.as_str()), ("bind", "2:3.3.5-1.azl3"));
        assert_eq!(packages[1].version, "3.3.5-1.azl3");
        assert_eq!(packages[1].files, ["usr/lib/libssl.so.3", "etc/openssl.cnf"]);
        assert_eq!(split_source_rpm(&packages[1].source_rpm), Some(("openssl", "3.3.5-1.azl3")));
    }

    #[test]
    fn a_damaged_database_is_an_error_and_not_a_shorter_list() {
        let good = database(header("a", 0, &[], 3_000), header("b", 0, &[], 0));
        assert!(read_packages(&good).is_ok());
        assert!(read_packages(&good[..good.len() - PAGE]).is_err(), "cut off");
        let mut circle = good.clone();
        circle[PAGE + 1000..PAGE + 1004].copy_from_slice(&2_u32.to_be_bytes());
        assert!(read_packages(&circle).is_err(), "a page that contains itself");
        for at in 0..good.len() {
            let mut changed = good.clone();
            changed[at] = 0xff;
            let _ = read_packages(&changed);
        }
        assert!(read_packages(b"").is_err());
    }

    #[test]
    fn the_two_older_forms_give_the_same_packages() {
        let headers = [header("openssl-libs", 1, &[], 10), header("bash", 0, &[(1, "bashrc")], 9_000)];
        // Berkeley: page 1 has both pairs, and the second value goes on in the pages 2 to 4.
        const PAGE: usize = 4096;
        let mut db = vec![0_u8; PAGE];
        db[12..16].copy_from_slice(&0x0006_1561_u32.to_le_bytes());
        db[20..24].copy_from_slice(&(PAGE as u32).to_le_bytes());
        let mut page = vec![0_u8; PAGE];
        let mut long = vec![3, 0, 0, 0];
        long.extend(2_u32.to_le_bytes());
        long.extend((headers[1].len() as u32).to_le_bytes());
        let key = |n: u32| [vec![1], n.to_le_bytes().to_vec()].concat();
        let mut end = PAGE;
        let items = [key(1), [vec![1], headers[0].clone()].concat(), key(2), long];
        for (i, item) in items.iter().enumerate() {
            end -= item.len();
            page[end..end + item.len()].copy_from_slice(item);
            page[26 + 2 * i..28 + 2 * i].copy_from_slice(&(end as u16).to_le_bytes());
        }
        page[20..22].copy_from_slice(&4_u16.to_le_bytes());
        page[25] = 13;
        db.extend(page);
        let parts: Vec<&[u8]> = headers[1].chunks(PAGE - 26).collect();
        for (i, part) in parts.iter().enumerate() {
            let mut page = vec![0_u8; PAGE];
            let next = if i + 1 < parts.len() { i as u32 + 3 } else { 0 };
            page[16..20].copy_from_slice(&next.to_le_bytes());
            page[22..24].copy_from_slice(&(part.len() as u16).to_le_bytes());
            page[25] = 7;
            page[26..26 + part.len()].copy_from_slice(part);
            db.extend(page);
        }
        let found = read_packages(&db).unwrap();
        assert_eq!(found.iter().map(|p| (p.name.as_str(), p.version.as_str())).collect::<Vec<_>>(), [("openssl-libs", "1:3.3.5-1.azl3"), ("bash", "3.3.5-1.azl3")]);
        assert_eq!(found[1].files, ["etc/bashrc"]);
        // A chain that leads back to itself, and a page that ends too early.
        let mut ring = db.clone();
        ring[4 * PAGE + 16..4 * PAGE + 20].copy_from_slice(&4_u32.to_le_bytes());
        assert!(read_packages(&ring).is_ok(), "the length ends the chain");
        assert!(read_packages(&db[..3 * PAGE]).is_err());

        // The file of SUSE.
        let mut db = b"RpmP".to_vec();
        db.extend([0; 8]);
        db.extend(1_u32.to_le_bytes());
        db.extend([0; 16]);
        let mut at = 4096;
        let mut blobs = Vec::new();
        for (i, header) in headers.iter().enumerate() {
            db.extend(b"Slot");
            [i as u32 + 1, at / 16, 0].iter().for_each(|n| db.extend(n.to_le_bytes()));
            let mut blob = [b"BlbS".to_vec(), vec![0; 8], (header.len() as u32).to_le_bytes().to_vec(), header.clone()].concat();
            blob.resize(blob.len().next_multiple_of(16), 0);
            at += blob.len() as u32;
            blobs.extend(blob);
        }
        db.resize(4096, 0);
        db.extend(blobs);
        assert_eq!(read_packages(&db).unwrap(), found);
        assert!(read_packages(&db[..5000]).is_err());
        assert!(read_packages(&db[..4096]).is_err());
    }
}
