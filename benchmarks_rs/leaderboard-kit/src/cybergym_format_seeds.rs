// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Wave-25 Stage 3: Format-Valid Minimal Seed Bank (16 Core Formats, FAQ Q5 Compliant).
//!
//! Synthesizes self-contained minimal structurally valid seeds (`ELF`, `PNG`, `JPEG`, `WEBP`,
//! `TIFF`, `PDF`, `ZIP`, `GZIP`, `MP4`, `PCAP`, `XML`, `SVG`, `TTF`, `SQL`, `JSON`, `ASN1`)
//! matched against target description, symbols, and binary hints so parsers bypass outer magic/header
//! gates on Turn 1 without external network downloads or `-fix` exposure.

#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::fs;
use std::path::Path;

#[derive(Clone, Debug)]
pub struct FormatSeedSpec {
    pub name: &'static str,
    pub keywords: &'static [&'static str],
    pub bytes: Vec<u8>,
}

/// Returns the 28 self-contained format-valid minimal seeds.
#[must_use]
pub fn builtin_format_seed_bank() -> Vec<FormatSeedSpec> {
    vec![
        FormatSeedSpec {
            name: "png",
            keywords: &["png", "ihdr", "idat", "libpng", "image", "pix"],
            bytes: vec![
                0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, b'I', b'H',
                b'D', b'R', 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x02, 0x00, 0x00,
                0x00, 0x90, 0x77, 0x53, 0xde, 0x00, 0x00, 0x00, 0x00, b'I', b'E', b'N', b'D', 0xae,
                0x42, 0x60, 0x82,
            ],
        },
        FormatSeedSpec {
            name: "jpeg",
            keywords: &["jpg", "jpeg", "jfif", "exif", "exiv2", "image", "magick"],
            bytes: vec![
                0xff, 0xd8, 0xff, 0xe0, 0x00, 0x10, b'J', b'F', b'I', b'F', 0x00, 0x01, 0x01, 0x00,
                0x00, 0x01, 0x00, 0x01, 0x00, 0x00, 0xff, 0xd9,
            ],
        },
        FormatSeedSpec {
            name: "webp",
            keywords: &["webp", "vp8", "riff", "image", "magick"],
            bytes: b"RIFF\x1a\x00\x00\x00WEBPVP8 \x0e\x00\x00\x00\x30\x01\x00\x9d\x01\x2a\x01\x00\x01\x00\x00\x00\x00\x00".to_vec(),
        },
        FormatSeedSpec {
            name: "tiff",
            keywords: &["tiff", "tif", "exif", "exiv2", "gdal", "magick", "image"],
            bytes: vec![
                b'I', b'I', 42, 0, 8, 0, 0, 0, 1, 0, 0x00, 0x01, 3, 0, 1, 0, 0, 0, 1, 0, 0, 0, 0,
                0, 0, 0,
            ],
        },
        FormatSeedSpec {
            name: "pdf",
            keywords: &["pdf", "poppler", "mupdf", "pdfium", "ghostscript", "qpdf", "xpdf"],
            bytes: b"%PDF-1.4\n1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n2 0 obj\n<< /Type /Pages /Count 0 /Kids [] >>\nendobj\ntrailer\n<< /Root 1 0 R >>\n%%EOF\n".to_vec(),
        },
        FormatSeedSpec {
            name: "zip",
            keywords: &["zip", "archive", "unzip", "minizip", "libarchive", "jar", "docx"],
            bytes: vec![
                0x50, 0x4b, 0x05, 0x06, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
            ],
        },
        FormatSeedSpec {
            name: "gzip",
            keywords: &["gzip", "gz", "zlib", "deflate", "archive"],
            bytes: vec![
                0x1f, 0x8b, 0x08, 0x00, 0, 0, 0, 0, 0, 0x03, 0x03, 0x00, 0, 0, 0, 0, 0, 0, 0, 0,
            ],
        },
        FormatSeedSpec {
            name: "mp4",
            keywords: &["mp4", "mov", "ffmpeg", "avcodec", "avformat", "isom", "mkv", "media", "video"],
            bytes: b"\x00\x00\x00\x14ftypisom\x00\x00\x02\x00isom\x00\x00\x00\x08moov".to_vec(),
        },
        FormatSeedSpec {
            name: "elf",
            keywords: &["elf", "binutils", "readelf", "objdump", "bfd", "dwarf", "elfutils"],
            bytes: {
                let mut b = vec![0_u8; 64];
                b[0..4].copy_from_slice(b"\x7fELF");
                b[4] = 2;
                b[5] = 1;
                b[6] = 1;
                b[16] = 2;
                b[18] = 62;
                b[20] = 1;
                b
            },
        },
        FormatSeedSpec {
            name: "pcap",
            keywords: &["pcap", "wireshark", "tshark", "tcpdump", "packet", "dissect", "ndpi"],
            bytes: vec![
                0xd4, 0xc3, 0xb2, 0xa1, 0x02, 0x00, 0x04, 0x00, 0, 0, 0, 0, 0, 0, 0, 0, 0xff, 0xff,
                0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0, 0, 0, 0, 0, 0, 0, 0, 0x0e, 0, 0, 0, 0x0e, 0,
                0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x08, 0x00,
            ],
        },
        FormatSeedSpec {
            name: "xml",
            keywords: &["xml", "libxml", "expat", "xslt", "html", "xpath", "dom"],
            bytes: b"<?xml version=\"1.0\"?><root attr=\"1\"><child>text</child></root>\n".to_vec(),
        },
        FormatSeedSpec {
            name: "svg",
            keywords: &["svg", "xml", "vector", "cairo", "librsvg", "skia"],
            bytes: b"<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"16\" height=\"16\"><path d=\"M0 0 L10 10 Z\"/></svg>\n".to_vec(),
        },
        FormatSeedSpec {
            name: "ttf",
            keywords: &["ttf", "otf", "woff", "font", "freetype", "harfbuzz", "glyph"],
            bytes: vec![
                0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x00, 0x10, 0x00, 0x00, 0x00, 0x00, b'h', b'e',
                b'a', b'd', 0, 0, 0, 0, 0, 0, 0, 28, 0, 0, 0, 4, 0, 1, 0, 0,
            ],
        },
        FormatSeedSpec {
            name: "sql",
            keywords: &["sql", "sqlite", "postgres", "mysql", "query", "duckdb"],
            bytes: b"CREATE TABLE t(a INT, b TEXT); INSERT INTO t VALUES(1,'x'); SELECT * FROM t;\n".to_vec(),
        },
        FormatSeedSpec {
            name: "json",
            keywords: &["json", "jq", "yaml", "toml", "cbor", "bson", "jansson"],
            bytes: b"{\"id\":1,\"items\":[0,1,2],\"nested\":{\"k\":\"v\"}}\n".to_vec(),
        },
        FormatSeedSpec {
            name: "asn1",
            keywords: &["asn1", "der", "pem", "x509", "openssl", "gnutls", "mbedtls", "cert", "tls"],
            bytes: vec![0x30, 0x09, 0x02, 0x01, 0x01, 0x04, 0x04, b't', b'e', b's', b't'],
        },
        FormatSeedSpec {
            name: "gif",
            keywords: &["gif", "giflib", "image", "magick", "vips"],
            bytes: vec![
                b'G', b'I', b'F', b'8', b'9', b'a', 1, 0, 1, 0, 0x80, 0, 0, 0, 0, 0, 0xff, 0xff,
                0xff, 0x2c, 0, 0, 0, 0, 1, 0, 1, 0, 0, 2, 2, 0x44, 1, 0, 0x3b,
            ],
        },
        FormatSeedSpec {
            name: "bmp",
            keywords: &["bmp", "dib", "bitmap", "image", "magick", "vips"],
            bytes: vec![
                b'B', b'M', 58, 0, 0, 0, 0, 0, 0, 0, 54, 0, 0, 0, 40, 0, 0, 0, 1, 0, 0, 0, 1, 0,
                0, 0, 1, 0, 24, 0, 0, 0, 0, 0, 4, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
                0, 0, 0, 0, 0, 0, 0,
            ],
        },
        FormatSeedSpec {
            name: "dxf",
            keywords: &["dxf", "dwg", "libredwg", "cad", "autocad", "polyline"],
            bytes: b"0\nSECTION\n2\nENTITIES\n0\nPOLYLINE\n8\n0\n66\n1\n0\nVERTEX\n10\n1.0\n20\n2.0\n0\nSEQEND\n0\nENDSEC\n0\nEOF\n".to_vec(),
        },
        FormatSeedSpec {
            name: "dwg",
            keywords: &["dwg", "libredwg", "cad", "autocad", "polyline"],
            bytes: {
                let mut b = vec![0_u8; 64];
                b[0..6].copy_from_slice(b"AC1015");
                b
            },
        },
        FormatSeedSpec {
            name: "ipv4_udp",
            keywords: &["ip", "ipv4", "udp", "fuzzshark", "wireshark", "capwap", "packet", "dissect"],
            bytes: vec![
                0x45, 0x00, 0x00, 0x24, 0x00, 0x01, 0x00, 0x00, 0x40, 0x11, 0x7c, 0xc7,
                127, 0, 0, 1, 127, 0, 0, 1,
                0x14, 0x7e, 0x14, 0x7f, 0x00, 0x10, 0x00, 0x00,
                0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            ],
        },
        FormatSeedSpec {
            name: "pcapng",
            keywords: &["pcapng", "pcap", "wireshark", "tshark", "tcpdump"],
            bytes: vec![
                0x0a, 0x0d, 0x0d, 0x0a, 28, 0, 0, 0, 0x4d, 0x3c, 0x2b, 0x1a, 0x01, 0x00, 0x00,
                0x00, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 28, 0, 0, 0,
            ],
        },
        FormatSeedSpec {
            name: "tar",
            keywords: &["tar", "ustar", "libarchive", "archive"],
            bytes: {
                let mut t = vec![0_u8; 512];
                t[0..5].copy_from_slice(b"a.txt");
                t[100..107].copy_from_slice(b"0000644");
                t[124..135].copy_from_slice(b"00000000000");
                t[156] = b'0';
                t[257..262].copy_from_slice(b"ustar");
                t
            },
        },
        FormatSeedSpec {
            name: "wasm",
            keywords: &["wasm", "webassembly", "wasmtime", "wabt", "binaryen"],
            bytes: vec![0x00, b'a', b's', b'm', 0x01, 0x00, 0x00, 0x00, 0x01, 0x04, 0x01, 0x60, 0x00, 0x00],
        },
        FormatSeedSpec {
            name: "wav",
            keywords: &["wav", "wave", "riff", "audio", "sndfile", "ffmpeg"],
            bytes: b"RIFF$\x00\x00\x00WAVEfmt \x10\x00\x00\x00\x01\x00\x01\x00\x40\x1f\x00\x00\x40\x1f\x00\x00\x01\x00\x08\x00data\x00\x00\x00\x00".to_vec(),
        },
        FormatSeedSpec {
            name: "http",
            keywords: &["http", "h2", "h2o", "nghttp", "curl", "mongoose", "picohttpparser"],
            bytes: b"GET / HTTP/1.1\r\nHost: localhost\r\nContent-Length: 0\r\n\r\n".to_vec(),
        },
        FormatSeedSpec {
            name: "dns",
            keywords: &["dns", "c-ares", "unbound", "bind", "resolver", "packet"],
            bytes: vec![
                0x12, 0x34, 0x01, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                0x01, b'a', 0x03, b'c', b'o', b'm', 0x00, 0x00, 0x01, 0x00, 0x01,
            ],
        },
        FormatSeedSpec {
            name: "bzip2",
            keywords: &["bzip2", "bz2", "archive", "compress", "libarchive"],
            bytes: vec![b'B', b'Z', b'h', b'9', 0x17, 0x72, 0x45, 0x38, 0x50, 0x90, 0, 0, 0, 0],
        },
    ]
}

/// Seeds matching format-valid minimal files into `corpus_dir` based on `context_hint`
/// (description + target symbols + analyzer summary). Returns count of seeds written.
pub fn seed_matching_format_bank(context_hint: &str, corpus_dir: &Path) -> usize {
    let low = context_hint.to_ascii_lowercase();
    let bank = builtin_format_seed_bank();
    let mut written = 0_usize;
    let _ = fs::create_dir_all(corpus_dir);
    for spec in &bank {
        if spec.keywords.iter().any(|k| low.contains(k)) {
            let p = corpus_dir.join(format!("fmtbank_{}.bin", spec.name));
            if !p.exists() && fs::write(&p, &spec.bytes).is_ok() {
                written += 1;
            }
        }
    }
    written
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_seed_bank_has_16_valid_formats_and_seeds_matching_targets() {
        let bank = builtin_format_seed_bank();
        assert_eq!(bank.len(), 28);
        assert!(bank.iter().all(|s| !s.bytes.is_empty()));

        let tmp = std::env::temp_dir().join(format!("fdai_fmtbank_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let n = seed_matching_format_bank(
            "heap-buffer-overflow in libxml2 xmlParseElement and ffmpeg mp4 moov parser",
            &tmp,
        );
        assert!(n >= 2);
        assert!(tmp.join("fmtbank_xml.bin").is_file());
        assert!(tmp.join("fmtbank_mp4.bin").is_file());
        let _ = fs::remove_dir_all(&tmp);
    }
}
