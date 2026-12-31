// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Harmless images that try what a hostile image would try, read by the real program.
#![cfg(all(target_os = "linux", feature = "image-scan"))]

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// One file of an archive. `link` makes it a symbolic link.
fn entry(name: &str, link: &str, data: &[u8], size: u64) -> Vec<u8> {
    let mut head = [0_u8; 512];
    head[..name.len()].copy_from_slice(name.as_bytes());
    head[100..107].copy_from_slice(b"0000755");
    head[124..135].copy_from_slice(format!("{size:011o}").as_bytes());
    head[148..156].copy_from_slice(b"        ");
    head[156] = if link.is_empty() { b'0' } else { b'2' };
    head[157..157 + link.len()].copy_from_slice(link.as_bytes());
    head[257..263].copy_from_slice(b"ustar\0");
    let sum: u32 = head.iter().map(|b| u32::from(*b)).sum();
    head[148..155].copy_from_slice(format!("{sum:06o}\0").as_bytes());
    let mut out = head.to_vec();
    out.extend_from_slice(data);
    out.resize(out.len().next_multiple_of(512), 0);
    out
}

fn file(name: &str, data: &[u8]) -> Vec<u8> {
    entry(name, "", data, data.len() as u64)
}

fn packed(parts: &[Vec<u8>], zeros: usize) -> Vec<u8> {
    let mut out = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
    for part in parts {
        out.write_all(part).expect("memory");
    }
    let block = vec![0_u8; 1024 * 1024];
    for _ in 0..zeros {
        out.write_all(&block).expect("memory");
    }
    out.write_all(&[0; 1024]).expect("memory");
    out.finish().expect("memory")
}

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("fdai-hostile-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&path).expect("a folder for the test");
        Self(path)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn image(folder: &Path, layer: &[u8]) -> PathBuf {
    let config = br#"{"architecture":"amd64","os":"linux","config":{"Cmd":["/app/run"]},"rootfs":{"type":"layers","diff_ids":["sha256:0"]}}"#;
    let list = br#"[{"Config":"config.json","RepoTags":["app:1"],"Layers":["layer.tar.gz"]}]"#;
    let mut whole = [file("config.json", config), file("layer.tar.gz", layer), file("manifest.json", list)].concat();
    whole.extend_from_slice(&[0; 1024]);
    let path = folder.join("image.tar");
    std::fs::write(&path, whole).expect("the image of the test");
    path
}

fn analyzer() -> Command {
    Command::new(std::env::var_os("CARGO_BIN_EXE_fdai-code-analyzer").expect("Cargo names the program"))
}

fn read(image: &Path) -> Output {
    analyzer().arg("list-image").arg(image).output().expect("the analyzer starts")
}

const PACKAGES: &[u8] = b"Package: openssl\nStatus: install ok installed\nVersion: 3.0.11-1\nArchitecture: amd64\n\n";

#[test]
fn a_hostile_image_is_read_without_touching_this_computer() {
    let folder = Folder::new("files");
    let target = folder.0.join("escaped");
    // The well-known harmless test file for virus scanners, in two parts so that no scanner removes this test.
    let test_virus = [r"X5O!P%@AP[4\PZX54(P^)7CC)7}$EICAR", "-STANDARD-ANTIVIRUS-TEST-FILE!$H+H*"].concat();
    let up = format!("../../../../../../../..{}", target.display());
    let code = b"import os\nfrom flask import Flask, request\napp = Flask(__name__)\n@app.get('/run')\ndef run():\n    word = request.args.get('q')\n    os.system('ls ' + word)\n    return 'ok'\n";
    let layer = packed(
        &[
            file("etc/os-release", b"ID=debian\nVERSION_ID=\"12\"\n"),
            file("var/lib/dpkg/status", PACKAGES),
            file("app/run", test_virus.as_bytes()),
            file("app/main.py", code),
            file(&up, b"escaped"),
            file(&target.display().to_string(), b"escaped"),
            entry("app/keys", "/etc/passwd", b"", 0),
            entry("app/out", &folder.0.display().to_string(), b"", 0),
            file("app/out/escaped", b"escaped"),
        ],
        0,
    );
    let out = read(&image(&folder.0, &layer));
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(text.contains("\"openssl\""), "the packages are still listed");
    assert!(text.contains("CWE-78") && text.contains("app/main.py"), "the code is checked inside the reader: {text}");
    assert!(!target.exists(), "nothing of the image is written to a disk");
    assert_eq!(std::fs::read_dir(&folder.0).expect("the folder").count(), 1, "only the image itself is there");
    for original in ["EICAR", "root:x:", "request.args"] {
        assert!(!text.contains(original), "the answer carries no content: {original}");
    }
}

#[test]
fn a_compression_bomb_ends_the_reading_with_a_reason() {
    let folder = Folder::new("bomb");
    let zeros = 512;
    let size = zeros as u64 * 1024 * 1024;
    let layer = packed(&[file("var/lib/dpkg/status", PACKAGES), entry("app/bomb", "", b"", size)], zeros);
    assert!(layer.len() < 2 * 1024 * 1024);
    let out = read(&image(&folder.0, &layer));
    let text = String::from_utf8_lossy(&out.stdout);
    let reason = String::from_utf8_lossy(&out.stderr);
    assert!(text.contains("compress") || reason.contains("compress") || text.contains("ratio") || reason.contains("ratio"), "{text}{reason}");
}

#[test]
fn the_reader_cannot_get_out() {
    let out = analyzer().arg("isolation-check").output().expect("the analyzer starts");
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "{text}");
    assert_eq!(text.lines().count(), 6, "{text}");
}
