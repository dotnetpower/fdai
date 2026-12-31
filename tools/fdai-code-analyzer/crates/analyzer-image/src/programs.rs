// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Finds out which libraries a program file was built with, without running it.
//!
//! - **.NET:** the list inside a program that is one file, the runtime that a program brings along, and the
//!   version that a library names itself.
//! - **Java:** libraries inside libraries, also those that name no Maven coordinates.

use analyzer_sca::version::Ecosystem;
use serde_json::Value;
use std::collections::BTreeSet;

use crate::extractors::{parse_elf64_binary, ElfBinaryInfo};
use crate::zip;

/// SHA-256 of `.net core bundle`: the .NET host looks for this mark to find the files inside itself.
const BUNDLE_MARK: [u8; 32] = [
    0x8b, 0x12, 0x02, 0xb9, 0x6a, 0x61, 0x20, 0x38, 0x72, 0x7b, 0x93, 0x02, 0x14, 0xd7, 0xa0, 0x32, 0x13, 0xf5, 0xb9, 0xe6,
    0xef, 0xae, 0x33, 0x18, 0xee, 0x3b, 0x2d, 0xce, 0x24, 0xb3, 0x6a, 0xae,
];
const MAX_LIST_BYTES: usize = 32 * 1024 * 1024;
const MAX_LIBRARY_BYTES: usize = 32 * 1024 * 1024;
const MAX_JAR_DEPTH: usize = 4;
const MAX_JAR_INFLATED: usize = 1024 * 1024 * 1024;
const MAX_UNREAD: usize = 20;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FoundPackage {
    pub ecosystem: Ecosystem,
    pub name: String,
    pub version: String,
    /// The place inside the file, such as `!/BOOT-INF/lib/a.jar`. Empty for the file itself.
    pub inside: String,
    pub tier: &'static str,
    /// Folders of the classes of a Java library that names no group.
    pub class_roots: Vec<String>,
}

/// What one program or library file says about itself.
#[derive(Clone, Debug, Default)]
pub struct FileFacts {
    pub elf: Option<ElfBinaryInfo>,
    pub packages: Vec<FoundPackage>,
    /// The commit of the source, when the compiler wrote it down.
    pub revision: Option<String>,
    /// Parts that could not be identified, with the reason.
    pub unread: Vec<String>,
}

fn has_ending(path: &str, endings: &[&str]) -> bool {
    let low = path.to_ascii_lowercase();
    endings.iter().any(|ending| low.ends_with(ending))
}

fn is_java(path: &str) -> bool {
    has_ending(path, &[".jar", ".war", ".ear"])
}

/// Whether a file with this start is a program or a library that [`facts`] can read.
#[must_use]
pub fn is_program(path: &str, start: &[u8]) -> bool {
    start.starts_with(b"\x7fELF")
        || (start.starts_with(b"MZ") && has_ending(path, &[".dll", ".exe"]))
        || (is_java(path) && start.starts_with(b"PK"))
        || (is_java(path) && start.starts_with(b"#!"))
}

/// Reads the facts of a program file. `None` when it is none.
#[must_use]
pub fn facts(path: &str, layer_index: usize, data: &[u8]) -> Option<FileFacts> {
    let mut found = FileFacts::default();
    if is_java(path) {
        let mut budget = MAX_JAR_INFLATED;
        java_archive(data, path, "", 0, &mut budget, &mut found);
    } else if data.starts_with(b"\x7fELF") {
        found.elf = parse_elf64_binary(path, layer_index, data);
        found.revision = go_revision(data);
        dotnet_program(path, data, &mut found);
    } else if data.starts_with(b"MZ") {
        dotnet_program(path, data, &mut found);
        go_program(data, &mut found);
        if found.packages.is_empty() {
            found.packages.extend(dotnet_library(path, data));
        }
        found.revision = go_revision(data).or_else(|| dotnet_revision(data));
    } else {
        return None;
    }
    found.unread.truncate(MAX_UNREAD);
    Some(found)
}

fn position(data: &[u8], wanted: &[u8]) -> Option<usize> {
    let first = *wanted.first()?;
    let mut from = 0;
    while let Some(at) = data.get(from..)?.iter().position(|b| *b == first) {
        if data[from + at..].starts_with(wanted) {
            return Some(from + at);
        }
        from += at + 1;
    }
    None
}

fn u32_at(data: &[u8], at: usize) -> Option<u32> {
    data.get(at..at.checked_add(4)?).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

fn i64_at(data: &[u8], at: usize) -> Option<usize> {
    let bytes: [u8; 8] = data.get(at..at.checked_add(8)?)?.try_into().ok()?;
    usize::try_from(i64::from_le_bytes(bytes)).ok()
}

/// The package lists of a .NET program that carries its files inside itself. `None` when it carries none.
fn bundled_list(data: &[u8]) -> Option<Option<&[u8]>> {
    let mark = position(data, &BUNDLE_MARK)?;
    // The host of a program that is not one file has the mark too, with the position left at zero.
    let header = i64_at(data, mark.checked_sub(8)?).filter(|at| *at > 0)?;
    if u32_at(data, header)? < 2 {
        return Some(None);
    }
    let id_bytes = usize::from(*data.get(header + 12)?);
    let list = header + 13 + id_bytes;
    let (at, size) = (i64_at(data, list)?, i64_at(data, list + 8)?);
    let text = data.get(at..at.checked_add(size)?).filter(|_| size > 0 && size <= MAX_LIST_BYTES);
    Some(text)
}

fn dotnet_program(path: &str, data: &[u8], found: &mut FileFacts) {
    if let Some(list) = bundled_list(data) {
        match list.map(dotnet_list).filter(|packages| !packages.is_empty()) {
            Some(packages) => {
                found.packages.extend(packages.into_iter().map(|p| FoundPackage { tier: "app_dotnet_single_file", ..p }));
            }
            None => found.unread.push(format!("{path}: a .NET program in one file without a package list")),
        }
    } else if !has_ending(path, &[".dll", ".so"]) && !path.contains(".so.") && position(data, b"DotNetRuntimeDebugHeader").is_some() {
        found.unread.push(format!("{path}: a .NET program compiled to machine code names no packages"));
    }
}

/// The packages in a `*.deps.json`, together with the runtime that the program brings along.
#[must_use]
pub fn dotnet_list(text: &[u8]) -> Vec<FoundPackage> {
    let text = text.strip_prefix(b"\xef\xbb\xbf").unwrap_or(text);
    let list: Value = serde_json::from_slice(text).unwrap_or_default();
    let mut seen = BTreeSet::new();
    let libraries = list.get("libraries").and_then(Value::as_object).into_iter().flatten();
    libraries
        .filter_map(|(key, library)| {
            let (name, version) = key.split_once('/')?;
            let (name, tier) = match library.get("type")?.as_str()? {
                "package" => (name, "app_dotnet_deps_json"),
                "runtimepack" => (name.strip_prefix("runtimepack.").unwrap_or(name), "app_dotnet_own_runtime"),
                _ => return None,
            };
            let new = !name.is_empty() && !version.is_empty() && seen.insert(key.to_ascii_lowercase());
            new.then(|| FoundPackage {
                ecosystem: Ecosystem::NuGet,
                name: name.to_owned(),
                version: version.to_owned(),
                inside: String::new(),
                tier,
                class_roots: Vec::new(),
            })
        })
        .collect()
}

/// The .NET runtime that the folder of `path` holds: its name and version.
///
/// Programs without an own runtime use it from `dotnet/shared/<name>/<version>`.
#[must_use]
pub fn shared_dotnet_runtime(path: &str) -> Option<(&'static str, &str, &str)> {
    let low = path.to_ascii_lowercase();
    [
        ("microsoft.aspnetcore.app", "Microsoft.AspNetCore.App"),
        ("microsoft.netcore.app", "Microsoft.NETCore.App"),
        ("microsoft.windowsdesktop.app", "Microsoft.WindowsDesktop.App"),
    ]
    .into_iter()
    .find_map(|(folder, name)| {
        let folder = format!("shared/{folder}/");
        let at = low.find(&folder).filter(|at| *at == 0 || low.as_bytes()[at - 1] == b'/')? + folder.len();
        let (version, file) = path.get(at..)?.split_once('/')?;
        let ok = version.starts_with(|c: char| c.is_ascii_digit()) && !file.is_empty() && !file.contains('/');
        ok.then_some((name, version, &path[..at + version.len()]))
    })
}

/// The packages that the vulnerability lists use for a shared runtime on `platform`.
#[must_use]
pub fn dotnet_runtime_package(name: &str, version: &str, platform: &str, musl: bool) -> String {
    // Up to version 2 the lists name the runtime itself, later the package for each system.
    if version.starts_with("1.") || version.starts_with("2.") {
        return name.to_owned();
    }
    let (os, machine) = platform.split_once('/').unwrap_or((platform, "amd64"));
    let machine = match machine.split('/').next().unwrap_or(machine) {
        "amd64" | "x86_64" | "x64" => "x64",
        "386" | "x86" => "x86",
        "arm64" | "aarch64" => "arm64",
        "arm" => "arm",
        other => other,
    };
    let os = match (os, musl) {
        ("windows", _) => "win",
        ("darwin", _) => "osx",
        (_, true) => "linux-musl",
        _ => "linux",
    };
    format!("{name}.Runtime.{os}-{machine}")
}

/// `8.0.1+3f1b2c` names version `8.0.1`. A file version with four numbers is not the one of a package.
fn package_version(text: &str) -> Option<String> {
    let text = text.split(['+', ' ']).next()?.trim();
    let (numbers, _) = text.split_once('-').unwrap_or((text, ""));
    let parts: Vec<_> = numbers.split('.').collect();
    let plain = parts.iter().all(|p| !p.is_empty() && p.len() < 6 && p.bytes().all(|b| b.is_ascii_digit()));
    (plain && parts.len() == 3 && text.len() < 64).then(|| text.to_owned())
}

/// `1.0.0+3f1b…` names the commit since version 8 of the .NET SDK.
fn dotnet_revision(data: &[u8]) -> Option<String> {
    let text = product_version(data)?;
    text.split_once('+').map(|(_, rest)| rest.split(['.', ' ']).next().unwrap_or(rest)).filter(|r| is_commit(r)).map(str::to_owned)
}

/// Go writes `build\tvcs.revision=3f1b…` into every program that it builds in a repository.
fn go_revision(data: &[u8]) -> Option<String> {
    let mark = b"build\tvcs.revision=";
    let at = position(data, mark)? + mark.len();
    let text = std::str::from_utf8(data.get(at..at + 40)?).ok()?;
    is_commit(text).then(|| text.to_owned())
}

/// Whether `text` is a whole commit ID.
#[must_use]
pub fn is_commit(text: &str) -> bool {
    matches!(text.len(), 40 | 64) && text.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// The text `ProductVersion` in the resources of a Windows file.
fn product_version(data: &[u8]) -> Option<String> {
    let key: Vec<u8> = "ProductVersion\0".encode_utf16().flat_map(u16::to_le_bytes).collect();
    let at = position(data, &key)? + key.len();
    let units = data.get(at..(at + 256).min(data.len()))?.as_chunks::<2>().0.iter().map(|b| u16::from_le_bytes(*b));
    let text: Vec<u16> = units.skip_while(|u| *u == 0).take_while(|u| *u != 0).collect();
    Some(String::from_utf16_lossy(&text))
}

/// A managed .NET library that names its own version.
fn dotnet_library(path: &str, data: &[u8]) -> Option<FoundPackage> {
    let file = path.rsplit('/').next()?;
    let name = file.get(..file.len().checked_sub(4)?).filter(|_| has_ending(file, &[".dll"]))?;
    let pe = u32_at(data, 0x3c)? as usize;
    if data.len() > MAX_LIBRARY_BYTES || !data.get(pe..)?.starts_with(b"PE\0\0") {
        return None;
    }
    let wide = data.get(pe + 24..pe + 26)? == [0x0b, 0x02];
    // Entry 14 of the table is the .NET header. A native library has none.
    if u32_at(data, pe + 24 + if wide { 112 } else { 96 } + 14 * 8)? == 0 {
        return None;
    }
    Some(FoundPackage {
        ecosystem: Ecosystem::NuGet,
        name: name.to_owned(),
        version: package_version(&product_version(data)?)?,
        inside: String::new(),
        tier: "app_dotnet_library",
        class_roots: Vec::new(),
    })
}

/// The module list of a Go program for Windows. For Linux, the ELF reader finds it.
fn go_program(data: &[u8], found: &mut FileFacts) {
    let Some(at) = position(data, b"\xff Go buildinf:") else { return };
    let mut info = ElfBinaryInfo::default();
    let text = String::from_utf8_lossy(&data[at..(at + 256 * 1024).min(data.len())]);
    crate::extractors::parse_go_buildinfo_text(&text, &mut info);
    let own = info.go_version.iter().map(|v| (String::from("stdlib"), v.trim().trim_start_matches("go").to_owned(), "elf_go_stdlib"));
    let modules = info.go_modules.iter().map(|(name, version)| (name.clone(), version.clone(), "elf_go_buildinfo"));
    found.packages.extend(own.chain(modules).filter(|(_, version, _)| !version.is_empty()).map(|(name, version, tier)| FoundPackage {
        ecosystem: Ecosystem::Go,
        name,
        version,
        inside: String::new(),
        tier,
        class_roots: Vec::new(),
    }));
}

fn maven(name: String, version: String, inside: &str, class_roots: Vec<String>) -> FoundPackage {
    let tier = if class_roots.is_empty() { "app_java_jar" } else { "app_java_jar_name" };
    FoundPackage { ecosystem: Ecosystem::Maven, name, version, inside: inside.to_owned(), tier, class_roots }
}

/// `log4j-core-2.14.1.jar` holds `log4j-core` in version `2.14.1`.
fn jar_name(path: &str) -> (&str, Option<&str>) {
    let file = path.rsplit('/').next().unwrap_or(path);
    let stem = file.rsplit_once('.').map_or(file, |(stem, _)| stem);
    let cut = stem.match_indices('-').find(|(at, _)| stem[at + 1..].starts_with(|c: char| c.is_ascii_digit()));
    cut.map_or((stem, None), |(at, _)| (&stem[..at], Some(&stem[at + 1..])))
}

fn java_archive(data: &[u8], path: &str, inside: &str, depth: usize, budget: &mut usize, found: &mut FileFacts) {
    let shown = format!("{path}{inside}");
    let Some(entries) = zip::entries(data) else {
        found.unread.push(format!("{shown}: the archive could not be opened"));
        return;
    };
    let mut read = |entry: &zip::ZipEntry, max: usize| {
        let body = zip::read(data, entry, max.min(*budget))?;
        *budget = budget.saturating_sub(body.len());
        Some(body)
    };
    let (mut named, mut nested, mut manifest) = (Vec::new(), Vec::new(), String::new());
    let mut roots = BTreeSet::new();
    for entry in &entries {
        let name = entry.name.as_str();
        if name.ends_with(".class") {
            let folder = name.rsplit_once('/').map_or("", |(folder, _)| folder);
            if roots.len() < 64 && !folder.starts_with("META-INF") && !folder.starts_with("BOOT-INF") && !folder.is_empty() {
                roots.insert(folder.split('/').take(4).collect::<Vec<_>>().join("."));
            }
        } else if name.starts_with("META-INF/maven/") && name.ends_with("/pom.properties") {
            let text = read(entry, 128 * 1024).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
            let value = |key: &str| text.lines().find_map(|l| l.trim().strip_prefix(key)?.trim_start().strip_prefix('=')).map(|v| v.trim().to_owned());
            if let (Some(group), Some(artifact), Some(version)) = (value("groupId"), value("artifactId"), value("version")) {
                named.push((group, artifact, version));
            }
        } else if name == "META-INF/MANIFEST.MF" {
            manifest = read(entry, 1024 * 1024).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
        } else if is_java(name) {
            nested.push(entry);
        }
    }
    let header = |key: &str| manifest.lines().find_map(|l| l.strip_prefix(key)?.strip_prefix(':')).map(|v| v.trim().to_owned());
    let (artifact, version) = jar_name(&shown);
    let version = version.map(str::to_owned).or_else(|| header("Implementation-Version")).or_else(|| header("Bundle-Version"));
    let is_itself_named = named.iter().any(|(_, own, _)| own == artifact);
    let is_start_program = header("Start-Class").is_some();
    if !is_itself_named && !is_start_program && !roots.is_empty() {
        match version.filter(|v| v.starts_with(|c: char| c.is_ascii_digit())) {
            Some(version) => found.packages.push(maven(artifact.to_owned(), version, inside, roots.into_iter().collect())),
            None if named.is_empty() => found.unread.push(format!("{shown}: a Java library that names no version")),
            None => {}
        }
    }
    found.packages.extend(named.into_iter().map(|(group, artifact, version)| maven(format!("{group}:{artifact}"), version, inside, Vec::new())));
    for entry in nested {
        let place = format!("{inside}!/{}", entry.name);
        if depth >= MAX_JAR_DEPTH {
            found.unread.push(format!("{path}{place}: packed too deeply"));
        } else if let Some(body) = zip::read(data, entry, *budget) {
            *budget = budget.saturating_sub(body.len());
            java_archive(&body, path, &place, depth + 1, budget, found);
        } else {
            found.unread.push(format!("{path}{place}: too large or damaged"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::zip::tests::archive;

    const LIST: &str = r#"{"libraries": {
        "shop/1.0.0": {"type": "project"},
        "runtimepack.Microsoft.AspNetCore.App.Runtime.linux-x64/8.0.1": {"type": "runtimepack"},
        "Newtonsoft.Json/12.0.1": {"type": "package"}}}"#;

    fn names(found: &FileFacts) -> Vec<String> {
        found.packages.iter().map(|p| format!("{}@{}{}", p.name, p.version, p.inside)).collect()
    }

    fn one_file_program(start: &[u8], list: &str) -> Vec<u8> {
        let mut data = start.to_vec();
        data.resize(256, 0);
        let mark = data.len();
        data.extend([0; 8]);
        data.extend(BUNDLE_MARK);
        let list_at = data.len();
        data.extend(list.as_bytes());
        let header = data.len();
        data.extend(6_u32.to_le_bytes());
        data.extend(0_u32.to_le_bytes());
        data.extend(1_u32.to_le_bytes());
        data.push(4);
        data.extend(b"abcd");
        data.extend((list_at as i64).to_le_bytes());
        data.extend((list.len() as i64).to_le_bytes());
        data[mark..mark + 8].copy_from_slice(&(header as i64).to_le_bytes());
        data
    }

    #[test]
    fn a_dotnet_program_in_one_file_names_its_runtime_and_packages() {
        for start in [&b"\x7fELF"[..], b"MZ"] {
            let path = if start == b"MZ" { "app/shop.exe" } else { "app/shop" };
            let found = facts(path, 0, &one_file_program(start, LIST)).unwrap_or_default();
            assert_eq!(names(&found), ["Newtonsoft.Json@12.0.1", "Microsoft.AspNetCore.App.Runtime.linux-x64@8.0.1"]);
        }
        let empty = facts("app/shop", 0, &one_file_program(b"\x7fELF", "{}")).unwrap_or_default();
        assert_eq!((empty.packages.len(), empty.unread.len()), (0, 1), "a program without a list is not clean");
    }

    #[test]
    fn a_shared_runtime_folder_names_the_package_of_the_lists() {
        let path = "usr/share/dotnet/shared/Microsoft.AspNetCore.App/8.0.1/Microsoft.AspNetCore.dll";
        let (name, version, folder) = shared_dotnet_runtime(path).unwrap_or_default();
        assert_eq!((name, version), ("Microsoft.AspNetCore.App", "8.0.1"));
        assert!(folder.ends_with("App/8.0.1"));
        let package = |platform, musl| dotnet_runtime_package(name, version, platform, musl);
        assert_eq!(package("linux/amd64", false), "Microsoft.AspNetCore.App.Runtime.linux-x64");
        assert_eq!(package("linux/arm64/v8", true), "Microsoft.AspNetCore.App.Runtime.linux-musl-arm64");
        assert_eq!(package("windows/amd64", false), "Microsoft.AspNetCore.App.Runtime.win-x64");
        assert_eq!(dotnet_runtime_package(name, "2.1.30", "linux/amd64", false), "Microsoft.AspNetCore.App");
        assert!(shared_dotnet_runtime("srv/myshared/Microsoft.NETCore.App/8.0.1/a.dll").is_none());
    }

    #[test]
    fn a_dotnet_library_names_its_version() {
        let mut data = b"MZ".to_vec();
        data.resize(0x3c, 0);
        data.extend(0x40_u32.to_le_bytes());
        data.extend(b"PE\0\0");
        data.resize(0x40 + 24, 0);
        data.extend([0x0b, 0x02]);
        data.resize(0x40 + 24 + 112 + 14 * 8, 0);
        data.extend(1_u32.to_le_bytes());
        data.extend("ProductVersion\0\u{0}13.0.1+0a2e291c0d\0".encode_utf16().flat_map(u16::to_le_bytes));
        let found = facts("site/bin/Newtonsoft.Json.dll", 0, &data).unwrap_or_default();
        assert_eq!(names(&found), ["Newtonsoft.Json@13.0.1"]);
        assert_eq!(package_version("4.6.26515.06"), None);
    }

    #[test]
    fn java_libraries_inside_a_program_are_found_with_and_without_coordinates() {
        let pom = b"#made\ngroupId=org.apache.logging.log4j\nartifactId=log4j-core\nversion=2.14.1\n";
        let with = archive(&[("META-INF/maven/a/b/pom.properties", pom), ("org/apache/logging/log4j/core/A.class", b"x")]);
        let without = archive(&[("org/springframework/core/A.class", b"x")]);
        let unknown = archive(&[("com/shop/A.class", b"x")]);
        let app = archive(&[
            ("META-INF/MANIFEST.MF", b"Start-Class: shop.Main\nImplementation-Version: 1.0\n"),
            ("BOOT-INF/classes/shop/Main.class", b"x"),
            ("BOOT-INF/lib/log4j-core-2.14.1.jar", &with),
            ("BOOT-INF/lib/spring-core-5.3.17.jar", &without),
            ("BOOT-INF/lib/own.jar", &unknown),
        ]);
        let found = facts("app/app.jar", 0, &app).unwrap_or_default();
        assert_eq!(
            names(&found),
            [
                "org.apache.logging.log4j:log4j-core@2.14.1!/BOOT-INF/lib/log4j-core-2.14.1.jar",
                "spring-core@5.3.17!/BOOT-INF/lib/spring-core-5.3.17.jar",
            ]
        );
        assert_eq!(found.packages[1].class_roots, ["org.springframework.core"]);
        assert_eq!(found.unread, ["app/app.jar!/BOOT-INF/lib/own.jar: a Java library that names no version"]);
    }
}
