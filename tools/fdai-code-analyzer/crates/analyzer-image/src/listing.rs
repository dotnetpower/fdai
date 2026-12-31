// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Reads the software list that a script printed on a virtual machine or a web app.
//!
//! The machine is not trusted: whoever took it over decides what the script prints. So the text is unpacked
//! and read only in the isolated reader, a line that no tool writes is dropped and counted, and a list
//! without its last line is refused, because a part of a list must never look complete.
//!
//! Each line has a kind and its values, separated by tabs: `deb openssl 3.0.13-0ubuntu3`.

use crate::contents::{ImageContents, KnownPackage, KnownService, KnownSystem, CONTENTS_VERSION};
use crate::extractors::{rpm_system, DistroInfo};
use crate::programs::{dotnet_runtime_package, shared_dotnet_runtime};
use crate::rpmdb::{source_version, split_source_rpm, version_with_epoch};
use crate::source::base64;
use analyzer_edb::CoverageLimit;
use analyzer_sca::osv::is_kernel_package;
use analyzer_sca::osv::windows_list::{framework_name, sql_name, windows_name};
use analyzer_sca::version::{normalize_package_name, Ecosystem};
use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;

const MAX_PACKED: usize = 32 * 1024 * 1024;
const MAX_TEXT: u64 = 64 * 1024 * 1024;
const MAX_LINES: usize = 400_000;
const MAX_LIMITS: usize = 200;
const RUNNING: &str = "entrypoint_reachable";
const IDLE: &str = "installed_unused";

fn unpack(packed: &str) -> Result<String, String> {
    if packed.len() > MAX_PACKED {
        return Err(String::from("the list exceeds the size limit"));
    }
    let packed = base64(packed.trim()).ok_or("the list is damaged")?;
    let mut text = Vec::new();
    let mut unpacker = flate2::read::GzDecoder::new(packed.as_slice()).take(MAX_TEXT + 1);
    unpacker.read_to_end(&mut text).map_err(|_| String::from("the list is damaged"))?;
    if text.len() as u64 > MAX_TEXT {
        return Err(String::from("the unpacked list exceeds the size limit"));
    }
    Ok(String::from_utf8_lossy(&text).into_owned())
}

/// Windows and Linux paths in one form, to compare them.
fn plain_path(path: &str) -> String {
    path.replace('\\', "/").to_ascii_lowercase()
}

fn folder(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(folder, _)| folder)
}

fn distro(id: &str, version: &str, name: &str) -> DistroInfo {
    let id = id.to_ascii_lowercase();
    let ecosystem = match id.as_str() {
        "alpine" => Some(Ecosystem::Alpine),
        "debian" => Some(Ecosystem::Debian),
        "ubuntu" => Some(Ecosystem::Ubuntu),
        id => rpm_system(id),
    };
    DistroInfo { id, version_id: version.to_owned(), pretty_name: name.to_owned(), ecosystem }
}

/// `spring-core-5.3.1.jar` is version 5.3.1 of `spring-core`.
fn jar_name(file: &str) -> Option<(String, String)> {
    let stem = file.rsplit(['/', '\\']).next()?;
    let stem = stem.rsplit_once('.').map_or(stem, |(stem, _)| stem);
    let at = stem.match_indices('-').map(|(at, _)| at).find(|at| stem[at + 1..].starts_with(|c: char| c.is_ascii_digit()))?;
    Some((stem[..at].to_owned(), stem[at + 1..].to_owned()))
}

/// `linux-signed-azure-6.8` holds the signed copy of `linux-azure-6.8`, which is the name in the lists.
fn unsigned(source: &str) -> String {
    match source.strip_prefix("linux-signed") {
        Some("-amd64" | "-arm64") => String::from("linux"),
        Some(kind) => format!("linux{kind}"),
        None => source.to_owned(),
    }
}

/// Numbers of a version, to find the newest of several.
fn numbers(version: &str) -> Vec<u32> {
    version.split(['.', '-']).map_while(|part| part.parse().ok()).collect()
}

/// The runtime that a program gets on this machine: the newest patch of the version that it asks for, or else
/// of the next minor version, as .NET itself chooses.
fn chosen<'a>(asked: &str, installed: impl Iterator<Item = &'a str>) -> Option<&'a str> {
    let asked = numbers(asked);
    let major = *asked.first()?;
    let fitting: Vec<_> = installed.filter(|v| numbers(v).first() == Some(&major) && numbers(v) >= asked).collect();
    let minor = fitting.iter().filter_map(|v| numbers(v).get(1).copied()).min()?;
    fitting.into_iter().filter(|v| numbers(v).get(1) == Some(&minor)).max_by_key(|v| numbers(v))
}

/// The source package of a Debian or Ubuntu package, which is how the vulnerability lists name it. Defender
/// names only the installed package. One that is not known here keeps its name, which is right for most.
fn source_of(package: &str) -> String {
    const SOURCES: [(&str, &str); 78] = [
        ("libssl", "openssl"), ("libc6", "glibc"), ("libc-bin", "glibc"), ("libc-dev-bin", "glibc"), ("locales", "glibc"),
        ("libsystemd", "systemd"), ("libpam-systemd", "systemd"), ("libnss-systemd", "systemd"), ("libudev", "systemd"), ("udev", "systemd"), ("systemd-", "systemd"),
        ("libgnutls", "gnutls28"), ("zlib1g", "zlib"), ("libexpat1", "expat"), ("libcurl", "curl"), ("libsqlite3", "sqlite3"),
        ("openssh-", "openssh"), ("perl-", "perl"), ("libperl5", "perl"), ("libkrb5", "krb5"), ("libgssapi-krb5", "krb5"), ("libk5crypto", "krb5"), ("krb5-", "krb5"),
        ("libxml2", "libxml2"), ("libpam", "pam"), ("bind9-", "bind9"), ("dnsutils", "bind9"), ("libglib2.0", "glib2.0"),
        ("libncurses", "ncurses"), ("libtinfo", "ncurses"), ("ncurses-", "ncurses"), ("vim-", "vim"), ("xxd", "vim"),
        ("libblkid1", "util-linux"), ("libmount1", "util-linux"), ("libuuid1", "util-linux"), ("libsmartcols1", "util-linux"), ("libfdisk1", "util-linux"), ("mount", "util-linux"), ("uuid-runtime", "util-linux"), ("bsdutils", "util-linux"), ("fdisk", "util-linux"),
        ("liblzma5", "xz-utils"), ("libbz2-1.0", "bzip2"), ("libnghttp2", "nghttp2"), ("libtiff", "tiff"), ("libfreetype", "freetype"), ("libarchive13", "libarchive"),
        ("libcap2-bin", "libcap2"), ("login", "shadow"), ("passwd", "shadow"), ("uidmap", "shadow"), ("libsasl2", "cyrus-sasl2"), ("libldap", "openldap"),
        ("gnupg", "gnupg2"), ("gpg", "gnupg2"), ("dirmngr", "gnupg2"), ("libapt-pkg", "apt"), ("apt-utils", "apt"), ("dbus-", "dbus"), ("libdbus-1", "dbus"),
        ("grub-", "grub2"), ("git-man", "git"), ("nginx-", "nginx"), ("apache2-", "apache2"), ("libpython3.10", "python3.10"), ("libpython3.12", "python3.12"), ("libpython3.14", "python3.14"),
        ("python3.10-", "python3.10"), ("python3.12-", "python3.12"), ("python3.14-", "python3.14"), ("libzstd1", "libzstd"), ("zstd", "libzstd"), ("liblz4-1", "lz4"), ("libtasn1-6", "libtasn1-6"),
        ("libgdk-pixbuf", "gdk-pixbuf"), ("libpolkit", "policykit-1"), ("polkitd", "policykit-1"),
    ];
    // `linux-image-6.8.0-1015-azure` belongs to `linux-azure`, and the one without a kind to `linux`.
    if let Some(kernel) = ["linux-image-unsigned-", "linux-image-", "linux-modules-"].iter().find_map(|start| package.strip_prefix(start)) {
        // `linux-image-generic` only pulls in the kernel and has a version of its own.
        if !kernel.starts_with(|c: char| c.is_ascii_digit()) {
            return String::from("linux-meta");
        }
        let kind = kernel.trim_start_matches(|c: char| c.is_ascii_digit() || matches!(c, '.' | '-' | '+'));
        return if kind.is_empty() || matches!(kind, "generic" | "virtual" | "amd64" | "arm64" | "cloud-amd64" | "cloud-arm64") { String::from("linux") } else { format!("linux-{kind}") };
    }
    SOURCES.iter().find(|(start, _)| package.starts_with(start)).map_or(package, |(_, source)| source).to_owned()
}

#[derive(Default)]
struct Listed {
    system: KnownSystem,
    limits: Vec<CoverageLimit>,
    seen: BTreeSet<(Ecosystem, String, String, String)>,
    /// Folder of each shared .NET runtime, with its name and version.
    runtimes: BTreeMap<String, (String, String, String)>,
    /// `(settings file, runtime, version)` of the programs that share a runtime.
    asks: Vec<(String, String, String)>,
    /// Folder of a loaded runtime and the service that loaded it.
    loaded: Vec<(String, String)>,
    broken: usize,
    /// Kernels that Defender for Cloud found. It does not say which one runs.
    kernels: Vec<(String, String)>,
    /// Installed programs of Windows that no list knows.
    programs: BTreeSet<String>,
}

impl Listed {
    fn limit(&mut self, code: &str, detail: String) {
        if self.limits.len() < MAX_LIMITS {
            self.limits.push(CoverageLimit { code: code.to_owned(), detail });
        }
    }

    fn add(&mut self, ecosystem: Ecosystem, name: &str, version: &str, path: &str, tier: &str) {
        let (name, version) = (name.trim(), version.trim());
        if name.is_empty() || version.is_empty() {
            self.broken += 1;
            return;
        }
        // The same library of two programs is two places to change.
        let key = (ecosystem, name.to_ascii_lowercase(), version.to_owned(), plain_path(path));
        if !self.seen.insert(key) {
            return;
        }
        let normal = normalize_package_name(ecosystem, name);
        let place = if tier.starts_with("os_") { format!("{}/", self.system.distro.id) } else { String::new() };
        let purl_name = if ecosystem == Ecosystem::Maven { name.replacen(':', "/", 1) } else { normal };
        self.system.packages.push(KnownPackage {
            ecosystem,
            name: name.to_owned(),
            version: version.to_owned(),
            path: path.to_owned(),
            license: String::new(),
            purl: format!("pkg:{}/{place}{}@{version}", ecosystem.purl_type(), purl_name.replace(' ', "%20")),
            tier: tier.to_owned(),
            source: String::new(),
            layer: 0,
            direct: true,
            used: String::new(),
            proof: Vec::new(),
            class_roots: Vec::new(),
        });
    }

    fn line(&mut self, line: &str) -> Option<()> {
        let mut parts = line.split('\t');
        let kind = parts.next()?;
        let values: Vec<&str> = parts.collect();
        let at = |i: usize| values.get(i).copied().unwrap_or("");
        let os = self.system.distro.ecosystem;
        match kind {
            "v" => {}
            "os" => {
                self.system.distro = distro(at(0), at(1), at(3));
                let machine = match at(2).rsplit('/').next()? {
                    "x86_64" | "x64" | "amd64" => "amd64",
                    "aarch64" | "arm64" => "arm64",
                    "x86" | "i686" => "386",
                    _ => "unknown",
                };
                self.system.platform = format!("{}/{machine}", at(2).split('/').next()?);
            }
            "deb" => self.add(os.filter(|os| *os == Ecosystem::Ubuntu).unwrap_or(Ecosystem::Debian), at(0), at(1), "/var/lib/dpkg/status", "os_dpkg"),
            "apk" => self.add(Ecosystem::Alpine, at(0), at(1), "/lib/apk/db/installed", "os_apk"),
            "rpm" => {
                let os = os.unwrap_or(Ecosystem::RedHat);
                let version = at(1).split_once(':').map_or_else(|| at(1).to_owned(), |(epoch, version)| version_with_epoch(epoch, version));
                let source = split_source_rpm(at(2)).filter(|(name, _)| *name != at(0));
                if let Some((name, source)) = source {
                    self.add(os, name, &source_version(&version, source), "/var/lib/rpm", "os_rpm_source");
                }
                self.add(os, at(0), &version, "/var/lib/rpm", "os_rpm");
                if let (Some((name, _)), Some(package)) = (source, self.system.packages.last_mut().filter(|package| package.name == at(0))) {
                    package.source = name.to_owned();
                }
            }
            "net" => {
                let (name, version) = at(2).split_once('/')?;
                let (name, tier) = match at(1) {
                    "package" => (name, "app_dotnet_deps_json"),
                    "runtimepack" => (name.strip_prefix("runtimepack.").unwrap_or(name), "app_dotnet_own_runtime"),
                    _ => return None,
                };
                self.add(Ecosystem::NuGet, name, version, at(0), tier);
            }
            // The kernel that runs now, with its source package.
            "kern" => {
                let (name, path) = (unsigned(at(0)), if matches!(os, Some(Ecosystem::AzureLinux | Ecosystem::RedHat | Ecosystem::Suse)) { "/var/lib/rpm" } else { "/var/lib/dpkg/status" });
                self.system.packages.retain(|p| p.name != name && p.name != at(0));
                self.seen.retain(|(_, known, ..)| *known != name);
                self.add(os.unwrap_or(Ecosystem::Debian), &name, at(1), path, "os_kernel");
            }
            "win" => self.windows(at(0).eq_ignore_ascii_case("server"), at(1)),
            "ndp" => self.update(framework_name(at(0)), at(0), ".NET Framework"),
            "sql" => self.update(sql_name(at(1)), at(1), &format!("SQL Server {}", at(0))),
            // What an installer of Windows recorded. Only the products of the monthly updates have a list.
            "prog" => {
                const KNOWN: [&str; 6] = ["Microsoft .NET", "Microsoft ASP.NET Core", "Microsoft Windows Desktop Runtime", "Microsoft SQL Server", "Windows Azure", "Microsoft Azure"];
                if !KNOWN.iter().any(|known| at(0).starts_with(known)) && !at(0).is_empty() {
                    self.programs.insert(format!("{} {}", at(0), at(1)));
                }
            }
            // The number of a library file is mostly, but not always, the one of its package.
            "dll" => self.add(Ecosystem::NuGet, at(1), at(2).split(['+', ' ']).next()?, at(0), "app_dotnet_library"),
            "rt" => {
                let shown = format!("{}/x", at(0).replace('\\', "/"));
                let (name, version, _) = shared_dotnet_runtime(&shown)?;
                self.runtimes.insert(plain_path(at(0)), (name.to_owned(), version.to_owned(), at(0).to_owned()));
            }
            "fw" => self.asks.push((at(0).to_owned(), at(1).to_owned(), at(2).to_owned())),
            "use" => self.loaded.push((plain_path(at(1)), at(0).to_owned())),
            "go" => self.add(Ecosystem::Go, at(1), at(2).trim_start_matches('v'), at(0), if at(1) == "stdlib" { "elf_go_stdlib" } else { "elf_go_module" }),
            "npm" => self.add(Ecosystem::Npm, at(1), at(2), at(0), "app_node_modules"),
            "py" => self.add(Ecosystem::PyPi, at(1), at(2), at(0), "app_python_dist_info"),
            "gem" => self.add(Ecosystem::RubyGems, at(1), at(2), at(0), "app_ruby_gemspec"),
            "jar" => match (at(1), jar_name(at(2))) {
                ("", Some((name, version))) => self.add(Ecosystem::Maven, &name, &version, at(0), "app_java_jar_name"),
                ("", None) => self.limit("image.program_unread", format!("{}: a Java library without a version", at(0))),
                (group, _) => self.add(Ecosystem::Maven, &format!("{group}:{}", at(2)), at(3), at(0), "app_java_jar"),
            },
            "tvm" => {
                let mut fields = at(0).splitn(3, '|');
                self.known_to_defender(fields.next()?, fields.next()?, fields.next()?);
            }
            "svc" => self.system.services.push(KnownService { name: at(0).to_owned(), program: at(1).to_owned(), file: at(2).to_owned() }),
            "image" => self.limit("machine.platform_image", at(0).to_owned()),
            "cut" => match at(0) {
                "os_packages_unread" => self.limit("image.os_packages_unread", String::from("the packages of the operating system could not be read")),
                "program_unread" => self.limit("image.program_unread", at(1).to_owned()),
                "containers_inside" => self.limit("machine.containers_inside", at(1).to_owned()),
                "jars_by_name" => self.limit("machine.jars_by_name", String::from("Java libraries are named only by their files")),
                "names_from_defender" => self.limit("machine.names_from_defender", String::from("Defender for Cloud names the packages, not every library in a program")),
                "data_disks_unread" => self.limit("machine.data_disks_unread", at(1).to_owned()),
                "kernel_unread" => self.limit("machine.kernel_unlisted", at(1).to_owned()),
                "windows_updates" => self.limit("machine.windows_updates", at(1).to_owned()),
                _ => self.limit("machine.part_unread", at(0).to_owned()),
            },
            _ => return None,
        }
        Some(())
    }

    /// A Windows and its build, which says which monthly update is installed.
    fn windows(&mut self, server: bool, version: &str) {
        let parts = numbers(version);
        match parts.as_slice() {
            [major, minor, number, _] => self.add(Ecosystem::Windows, &windows_name(server, *major, *minor, *number), version, "", "os_update"),
            _ => self.limit("machine.windows_updates", version.to_owned()),
        }
    }

    /// A product of Microsoft that Windows updates serve.
    fn update(&mut self, name: Option<String>, version: &str, product: &str) {
        match name {
            Some(name) => self.add(Ecosystem::Windows, &name, version, "", "os_update"),
            None => self.limit("machine.windows_updates", format!("{product} {version}")),
        }
    }

    /// A line of the software inventory of Defender for Cloud: `ubuntu`, `openssl_for_linux`, `3.0.2`.
    fn known_to_defender(&mut self, vendor: &str, name: &str, version: &str) {
        const DOTNET: [(&str, &str); 6] = [
            ("aspnetcore-runtime-", "Microsoft.AspNetCore.App"),
            ("dotnet-runtime-", "Microsoft.NETCore.App"),
            ("asp.net_core", "Microsoft.AspNetCore.App"),
            (".net_core", "Microsoft.NETCore.App"),
            ("dotnet_core", "Microsoft.NETCore.App"),
            (".net", "Microsoft.NETCore.App"),
        ];
        // `windows_server_2022`, `windows_11`.
        if vendor == "microsoft" && name.starts_with("windows_") && numbers(version).len() == 4 {
            self.windows(name.starts_with("windows_server"), version);
            return;
        }
        let linux = name.strip_suffix("_for_linux");
        let plain = linux.unwrap_or(name);
        let runtime = DOTNET.iter().find(|(start, _)| if start.ends_with('-') { linux.is_some() && plain.starts_with(start) } else { linux.is_none() && plain == *start });
        // `8.0.1-1` and `8.0.1.0` are both the runtime 8.0.1, and `.net 4.8` is the older framework.
        let number: Vec<String> = numbers(version.split(['-', '~', '+']).next().unwrap_or("")).iter().take(3).map(u32::to_string).collect();
        if let Some((_, runtime)) = runtime.filter(|_| number.len() == 3 && number[0].parse().is_ok_and(|major: u32| major >= 5 || (major >= 2 && plain != ".net"))) {
            let platform = if self.system.platform.is_empty() { String::from(if linux.is_some() { "linux/amd64" } else { "windows/amd64" }) } else { self.system.platform.clone() };
            let version = number.join(".");
            self.add(Ecosystem::NuGet, &dotnet_runtime_package(runtime, &version, &platform, false), &version, plain, "app_dotnet_shared_runtime");
        }
        let Some(plain) = linux else { return };
        match self.system.distro.ecosystem {
            // Another vendor of the machine has no list for its own packages.
            Some(os @ (Ecosystem::Ubuntu | Ecosystem::Debian)) if vendor.eq_ignore_ascii_case(&self.system.distro.id) => {
                let source = source_of(plain);
                if source != "linux-meta" && is_kernel_package(&source) && os == Ecosystem::Ubuntu {
                    self.kernels.push((source, version.to_owned()));
                    return;
                }
                self.add(os, &source, version, "/var/lib/dpkg/status", "os_dpkg");
            }
            Some(os @ (Ecosystem::RedHat | Ecosystem::Suse | Ecosystem::AzureLinux)) => self.add(os, plain, version, "/var/lib/rpm", "os_rpm"),
            _ => {}
        }
    }

    /// Adds the shared runtimes, with the services and programs that use each one.
    fn finish_runtimes(&mut self) {
        let platform = self.system.platform.clone();
        let musl = self.system.distro.ecosystem == Some(Ecosystem::Alpine);
        let mut users: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        for (folder, service) in &self.loaded {
            if self.runtimes.contains_key(folder) {
                users.entry(folder.clone()).or_default().insert(service.clone());
            }
        }
        // A program that brings its own runtime names it in the same settings.
        let own: BTreeSet<String> = self.system.packages.iter().filter(|p| p.tier == "app_dotnet_own_runtime").map(|p| folder(&plain_path(&p.path)).to_owned()).collect();
        let mut open = BTreeSet::new();
        for (program, name, asked) in std::mem::take(&mut self.asks) {
            // The settings of a runtime itself are no program.
            if plain_path(&program).contains("/shared/microsoft.") || own.contains(folder(&plain_path(&program))) {
                continue;
            }
            let installed = || self.runtimes.iter().filter(|(_, (runtime, ..))| runtime.eq_ignore_ascii_case(&name));
            match chosen(&asked, installed().map(|(_, (_, version, _))| version.as_str())) {
                Some(version) => {
                    // The 32-bit copy of Windows is the unusual one.
                    let place = installed().filter(|(_, (_, v, _))| v == version).min_by_key(|(place, _)| place.contains("(x86)")).map(|(place, _)| place.clone());
                    let by = self.service_in(folder(&plain_path(&program))).unwrap_or(program);
                    users.entry(place.unwrap_or_default()).or_default().insert(by);
                }
                None => {
                    open.insert(format!("{name} {asked}"));
                }
            }
        }
        for missing in open {
            self.limit("machine.platform_runtime", missing);
        }
        // The platform of a web app offers many runtimes. Only the one that the application gets counts.
        let platform_app = self.system.distro.id.is_empty();
        if platform_app {
            self.system.packages.retain(|package| !plain_path(&package.path).contains("/shared/microsoft."));
        }
        for (place, (name, version, shown)) in std::mem::take(&mut self.runtimes) {
            if platform_app && !users.contains_key(&place) {
                continue;
            }
            self.add(Ecosystem::NuGet, &dotnet_runtime_package(&name, &version, &platform, musl), &version, &shown, "app_dotnet_shared_runtime");
            if let Some(package) = self.system.packages.last_mut() {
                let by = users.remove(&place).unwrap_or_default();
                package.used = String::from(if by.is_empty() { IDLE } else { RUNNING });
                package.proof = by.into_iter().collect();
            }
        }
    }

    /// The running service whose program lies in this folder or above it.
    fn service_in(&self, place: &str) -> Option<String> {
        let inside = |file: &str| {
            let home = plain_path(file);
            let home = folder(&home);
            // The folder of a system program says nothing about the application.
            home.matches('/').count() > 1 && !home.starts_with("/usr/bin") && !home.contains("/windows/") && !home.contains("/program files/dotnet")
                && (place == home || place.starts_with(&format!("{home}/")))
        };
        let service = self.system.services.iter().find(|s| if s.file.is_empty() { inside(&s.program) } else { inside(&s.file) })?;
        Some(service.name.clone())
    }

    fn finish(mut self) -> ImageContents {
        // A machine starts its newest kernel, unless it waits for a restart.
        if let Some((name, version)) = std::mem::take(&mut self.kernels).into_iter().max_by_key(|(_, version)| numbers(version)) {
            self.add(Ecosystem::Ubuntu, &name, &version, "/var/lib/dpkg/status", "os_kernel");
        }
        self.finish_runtimes();
        for at in 0..self.system.packages.len() {
            let package = &self.system.packages[at];
            if package.tier.starts_with("os_") || package.tier == "app_dotnet_shared_runtime" {
                continue;
            }
            if let Some(service) = self.service_in(folder(&plain_path(&package.path))) {
                self.system.packages[at].used = RUNNING.to_owned();
                self.system.packages[at].proof = vec![service];
            }
        }
        if !self.programs.is_empty() {
            let names: Vec<String> = std::mem::take(&mut self.programs).into_iter().take(100).collect();
            self.limit("machine.programs_uncompared", names.join(", "));
        }
        if self.broken > 0 {
            let broken = self.broken;
            self.limit("image.package_name_refused", format!("{broken} lines of the list name no software"));
        }
        ImageContents {
            schema_version: CONTENTS_VERSION,
            source_kind: String::from("machine"),
            systems: vec![self.system],
            coverage_limits: self.limits,
            ..ImageContents::default()
        }
    }
}

/// The software in a packed list. An error when the list is damaged or not complete.
pub fn read_listing(packed: &str) -> Result<ImageContents, String> {
    let text = unpack(packed)?;
    let mut listed = Listed::default();
    let (mut started, mut ended) = (false, false);
    for (count, line) in text.lines().map(|line| line.trim_end_matches('\r')).enumerate() {
        if count >= MAX_LINES {
            return Err(String::from("the list exceeds the size limit"));
        }
        started |= line.starts_with("v\t1");
        ended = line == "end" || (ended && line.is_empty());
        if !ended && !line.is_empty() && listed.line(line).is_none() {
            listed.broken += 1;
        }
    }
    if !started || !ended {
        return Err(String::from("the list is not complete"));
    }
    Ok(listed.finish())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn pack(text: &str) -> String {
        let mut packer = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        packer.write_all(text.as_bytes()).unwrap();
        let table = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let bytes = packer.finish().unwrap();
        bytes.chunks(3).flat_map(|c| {
            let n = c.iter().fold(0_u32, |n, b| n << 8 | u32::from(*b)) << (8 * (3 - c.len()));
            (0..=c.len()).map(move |i| table[(n >> (18 - 6 * i) & 63) as usize] as char)
        }).collect()
    }

    fn read(lines: &[&str]) -> ImageContents {
        read_listing(&pack(&format!("v\t1\n{}\nend\n", lines.join("\n")))).unwrap()
    }

    fn find<'a>(contents: &'a ImageContents, name: &str, version: &str) -> &'a KnownPackage {
        contents.systems[0].packages.iter().find(|p| p.name == name && p.version == version).unwrap()
    }

    #[test]
    fn a_web_app_answers_only_for_the_runtime_that_it_gets() {
        let found = read(&[
            "os\t\t\twindows/x64\t",
            "net\tC:\\home\\site\\wwwroot\\shop.deps.json\tpackage\tNewtonsoft.Json/12.0.1",
            "net\tC:\\Program Files\\dotnet\\shared\\Microsoft.AspNetCore.All\\2.2.14\\Microsoft.AspNetCore.All.deps.json\tpackage\tLibuv/1.10.0",
            "fw\tC:\\home\\site\\wwwroot\\shop.runtimeconfig.json\tMicrosoft.AspNetCore.App\t8.0.1",
            "rt\tC:\\Program Files\\dotnet\\shared\\Microsoft.AspNetCore.App\\8.0.34",
            "rt\tC:\\Program Files\\dotnet\\shared\\Microsoft.AspNetCore.App\\2.2.14",
        ]);
        let names: Vec<_> = found.systems[0].packages.iter().map(|p| format!("{} {}", p.name, p.version)).collect();
        assert_eq!(names, ["Newtonsoft.Json 12.0.1", "Microsoft.AspNetCore.App.Runtime.win-x64 8.0.34"]);
    }

    #[test]
    fn the_services_that_use_a_shared_dotnet_runtime_are_named() {
        let contents = read(&[
            "os\tubuntu\t24.04\tlinux/x86_64\tUbuntu",
            "svc\tshop.service\t/usr/share/dotnet/dotnet\t/opt/shop/shop.dll",
            "use\tshop.service\t/usr/share/dotnet/shared/Microsoft.AspNetCore.App/8.0.1",
            "rt\t/usr/share/dotnet/shared/Microsoft.AspNetCore.App/8.0.1",
            "rt\t/usr/share/dotnet/shared/Microsoft.AspNetCore.App/6.0.2",
            "net\t/opt/shop/shop.deps.json\tpackage\tNewtonsoft.Json/12.0.1",
            "deb\topenssl\t3.0.13-0ubuntu3",
        ]);
        let used = find(&contents, "Microsoft.AspNetCore.App.Runtime.linux-x64", "8.0.1");
        assert_eq!((used.used.as_str(), used.proof.as_slice()), (RUNNING, &[String::from("shop.service")][..]));
        assert_eq!(find(&contents, "Microsoft.AspNetCore.App.Runtime.linux-x64", "6.0.2").used, IDLE);
        assert_eq!(find(&contents, "Newtonsoft.Json", "12.0.1").proof, ["shop.service"]);
        let system = find(&contents, "openssl", "3.0.13-0ubuntu3");
        assert_eq!((system.ecosystem, system.purl.as_str()), (Ecosystem::Ubuntu, "pkg:deb/ubuntu/openssl@3.0.13-0ubuntu3"));
        assert_eq!(contents.systems[0].platform, "linux/amd64");
        assert!(contents.coverage_limits.is_empty(), "{:?}", contents.coverage_limits);
    }

    #[test]
    fn a_program_gets_the_newest_patch_that_is_installed() {
        let runtime = r"rt	C:\Program Files\dotnet\shared\Microsoft.AspNetCore.App\";
        let contents = read(&[
            "os\twindows\t10.0.20348\twindows/x64\tWindows Server 2022",
            &format!("{runtime}8.0.1"),
            &format!("{runtime}8.0.11"),
            &format!("{runtime}9.0.0"),
            "fw\tC:\\inetpub\\shop\\shop.runtimeconfig.json\tMicrosoft.AspNetCore.App\t8.0.0",
            "fw\tC:\\inetpub\\old\\old.runtimeconfig.json\tMicrosoft.AspNetCore.App\t6.0.0",
        ]);
        let name = "Microsoft.AspNetCore.App.Runtime.win-x64";
        assert_eq!(find(&contents, name, "8.0.11").proof, [r"C:\inetpub\shop\shop.runtimeconfig.json"]);
        assert_eq!(find(&contents, name, "8.0.1").used, IDLE);
        assert_eq!(contents.coverage_limits[0].detail, "Microsoft.AspNetCore.App 6.0.0", "nobody knows what runs it");
        assert_eq!(chosen("8.0.0", ["8.1.3", "8.2.0"].into_iter()), Some("8.1.3"));
    }

    #[test]
    fn the_inventory_of_defender_names_the_packages_as_the_lists_do() {
        let found = read(&["os\tubuntu\t24.04\tlinux/x64\tUbuntu 24.04", "tvm\tubuntu|libssl3t64_for_linux|3.0.13-0ubuntu3.5",
            "tvm\tubuntu|linux-image-6.8.0-1015-azure_for_linux|6.8.0-1015.17", "tvm\tubuntu|jq_for_linux|1.7.1-3build1",
            "tvm\tubuntu|linux-image-generic_for_linux|6.8.0-50.51",
            "tvm\tmicrosoft|aspnetcore-runtime-8.0_for_linux|8.0.1-1", "cut\tnames_from_defender"]);
        assert_eq!(find(&found, "openssl", "3.0.13-0ubuntu3.5").ecosystem, Ecosystem::Ubuntu);
        find(&found, "linux-azure", "6.8.0-1015.17");
        find(&found, "jq", "1.7.1-3build1");
        find(&found, "linux-meta", "6.8.0-50.51");
        assert_eq!(find(&found, "linux-azure", "6.8.0-1015.17").tier, "os_kernel");
        find(&found, "Microsoft.AspNetCore.App.Runtime.linux-x64", "8.0.1");
        assert_eq!((found.systems[0].packages.len(), found.coverage_limits.len()), (5, 1));
        let windows = read(&["os\twindows\t\twindows/x64\t", "tvm\tmicrosoft|asp.net_core|8.0.1.0", "tvm\tmicrosoft|.net|4.8.1.0", "tvm\tgoogle|chrome|140.0.1.2", "tvm\tmicrosoft|windows_server_2022|10.0.20348.4529"]);
        find(&windows, "Microsoft.AspNetCore.App.Runtime.win-x64", "8.0.1");
        find(&windows, "Windows Server 2022", "10.0.20348.4529");
        assert_eq!(windows.systems[0].packages.len(), 2);
    }

    #[test]
    fn the_updates_of_windows_and_the_running_kernel_are_named_as_the_lists_do() {
        let found = read(&["os\twindows\t10.0.20348.3207\twindows/x64\tMicrosoft Windows Server 2022", "win\tServer\t10.0.20348.3207",
            "ndp\t4.8.4772.0", "ndp\t2.0.50727.9068", "sql\tMSSQLSERVER\t16.0.4175.1", "sql\tOLD\t10.50.6000.34", "prog\tMicrosoft Edge\t142.0.1", "prog\tMicrosoft SQL Server 2022 (64-bit)\t"]);
        let found = found.validated().unwrap();
        let names: Vec<_> = found.systems[0].packages.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["Windows Server 2022", ".NET Framework 4.8", ".NET Framework 3.5", "SQL Server 2022"]);
        let limits: Vec<_> = found.coverage_limits.iter().map(|l| (l.code.as_str(), l.detail.as_str())).collect();
        assert_eq!(limits, [("machine.windows_updates", "SQL Server OLD 10.50.6000.34"), ("machine.programs_uncompared", "Microsoft Edge 142.0.1")]);
        let ubuntu = read(&["os\tubuntu\t24.04\tlinux/x86_64\tUbuntu", "deb\tlinux-signed-azure\t6.8.0-1020.22", "deb\tlinux-azure\t6.8.0-1015.17", "kern\tlinux-signed-azure\t6.8.0-1015.17"]);
        assert_eq!(find(&ubuntu, "linux-azure", "6.8.0-1015.17").tier, "os_kernel");
        assert_eq!(ubuntu.systems[0].packages.len(), 1);
    }

    #[test]
    fn a_list_that_is_cut_or_damaged_is_refused_and_a_strange_line_is_counted() {
        assert!(read_listing(&pack("v\t1\ndeb\ta\t1\n")).is_err());
        assert!(read_listing("not a list").is_err());
        let bomb = "0".repeat(70 * 1024 * 1024);
        assert!(read_listing(&pack(&bomb)).unwrap_err().contains("limit"));
        let contents = read(&["what\tis\tthis", "npm\t/a/node_modules/b/package.json\t\t"]);
        assert!(contents.coverage_limits[0].detail.starts_with("2 lines"));
    }

    #[test]
    fn java_libraries_are_named_by_their_records_or_their_file() {
        let contents = read(&["jar\t/opt/a.jar!/BOOT-INF/lib/log4j-core-2.14.1.jar\torg.apache.logging.log4j\tlog4j-core\t2.14.1", "jar\t/opt/lib/spring-core-5.3.1.jar\t\tspring-core-5.3.1.jar\t"]);
        assert_eq!(find(&contents, "org.apache.logging.log4j:log4j-core", "2.14.1").purl, "pkg:maven/org.apache.logging.log4j/log4j-core@2.14.1");
        assert_eq!(find(&contents, "spring-core", "5.3.1").tier, "app_java_jar_name");
    }
}
