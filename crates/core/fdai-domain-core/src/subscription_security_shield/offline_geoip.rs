// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Pure-Rust, zero-I/O, zero-external-dependency Offline GeoIP & Network Classifier.
//!
//! Designed specifically for air-gapped / closed-network FDAI deployments:
//! - Never invokes external HTTP/DNS APIs or third-party binary databases.
//! - Accurately separates RFC 1918 / CGNAT / Loopback / Link-Local IMDS (`Internal`) and
//!   RFC 5737 documentation ranges (`Documentation`) so internal lateral movement is never
//!   misattributed to a foreign country.
//! - Resolves public IPv4 (and IPv6-mapped IPv4 `::ffff:a.b.c.d`) against an embedded
//!   IANA/RIR prefix table (ARIN, RIPE NCC, APNIC, LACNIC, AFRINIC + major country/cloud blocks)
//!   with longest-prefix-match support for optional operator-supplied local overrides.

/// Pure-Rust zero-dependency IPv4 octet parser (no `std::net` inside hexagonal domain core).
fn parse_ipv4_octets(s: &str) -> Option<[u8; 4]> {
    let mut parts = s.split('.');
    let mut octets = [0_u8; 4];
    for slot in &mut octets {
        let tok = parts.next()?;
        if tok.is_empty() || (tok.len() > 1 && tok.starts_with('0')) {
            return None;
        }
        *slot = tok.parse::<u8>().ok()?;
    }
    if parts.next().is_some() {
        return None;
    }
    Some(octets)
}

#[inline]
const fn octets_to_u32(o: [u8; 4]) -> u32 {
    ipv4_u32(o[0], o[1], o[2], o[3])
}

#[inline]
fn format_ipv4_octets(o: [u8; 4]) -> String {
    format!("{}.{}.{}.{}", o[0], o[1], o[2], o[3])
}

#[inline]
const fn is_loopback_octets(o: [u8; 4]) -> bool {
    o[0] == 127
}

#[inline]
const fn is_link_local_octets(o: [u8; 4]) -> bool {
    o[0] == 169 && o[1] == 254
}

#[inline]
const fn is_private_octets(o: [u8; 4]) -> bool {
    o[0] == 10
        || (o[0] == 172 && o[1] >= 16 && o[1] <= 31)
        || (o[0] == 192 && o[1] == 168)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IpNetworkClass {
    PublicInternet,
    InternalVnet,
    Loopback,
    LinkLocalImds,
    DocumentationSample,
    Unparseable,
}

impl IpNetworkClass {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::PublicInternet => "public_internet",
            Self::InternalVnet => "internal_vnet",
            Self::Loopback => "loopback",
            Self::LinkLocalImds => "link_local_imds",
            Self::DocumentationSample => "documentation_sample",
            Self::Unparseable => "unparseable",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct GeoPrefixOverride {
    pub network: u32,
    pub prefix_len: u8,
    pub country_code: String,
    pub country_name: String,
    pub rir: String,
    pub lon: f64,
    pub lat: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct OfflineGeoResolution {
    pub normalized_ip: String,
    pub network_class: IpNetworkClass,
    pub country_code: Option<String>,
    pub country_name: Option<String>,
    pub rir: Option<String>,
    pub lon: Option<f64>,
    pub lat: Option<f64>,
    pub precision: &'static str,
}

#[derive(Clone, Copy)]
struct StaticPrefix {
    prefix: u32,
    len: u8,
    code: &'static str,
    name: &'static str,
    rir: &'static str,
    lon: f64,
    lat: f64,
}

const fn ipv4_u32(a: u8, b: u8, c: u8, d: u8) -> u32 {
    ((a as u32) << 24) | ((b as u32) << 16) | ((c as u32) << 8) | (d as u32)
}

const fn mask_for(prefix_len: u8) -> u32 {
    if prefix_len == 0 {
        0
    } else if prefix_len >= 32 {
        u32::MAX
    } else {
        u32::MAX << (32 - prefix_len)
    }
}

/// Embedded IANA / RIR / Major Country & Cloud Public IPv4 Allocation Table.
/// Evaluated by longest-prefix match so specific country blocks override broad /8 RIR blocks.
const EMBEDDED_PREFIXES: &[StaticPrefix] = &[
    // --- Major specific /8 and /16 allocations (Korea, Japan, Germany, UK, Netherlands, Brazil, India, Australia, Singapore, China, Russia, US) ---
    StaticPrefix { prefix: ipv4_u32(1, 208, 0, 0), len: 12, code: "KR", name: "South Korea (APNIC)", rir: "APNIC", lon: 126.98, lat: 37.57 },
    StaticPrefix { prefix: ipv4_u32(14, 32, 0, 0), len: 11, code: "KR", name: "South Korea (APNIC)", rir: "APNIC", lon: 126.98, lat: 37.57 },
    StaticPrefix { prefix: ipv4_u32(27, 0, 0, 0), len: 8, code: "AP", name: "Asia-Pacific (APNIC)", rir: "APNIC", lon: 114.17, lat: 22.32 },
    StaticPrefix { prefix: ipv4_u32(36, 0, 0, 0), len: 8, code: "CN", name: "East Asia / CN (APNIC)", rir: "APNIC", lon: 116.40, lat: 39.90 },
    StaticPrefix { prefix: ipv4_u32(39, 112, 0, 0), len: 12, code: "KR", name: "South Korea (APNIC)", rir: "APNIC", lon: 126.98, lat: 37.57 },
    StaticPrefix { prefix: ipv4_u32(42, 0, 0, 0), len: 8, code: "AP", name: "Asia-Pacific (APNIC)", rir: "APNIC", lon: 103.82, lat: 1.35 },
    StaticPrefix { prefix: ipv4_u32(43, 0, 0, 0), len: 8, code: "JP", name: "Japan (APNIC)", rir: "APNIC", lon: 139.69, lat: 35.69 },
    StaticPrefix { prefix: ipv4_u32(49, 0, 0, 0), len: 8, code: "IN", name: "India / South Asia (APNIC)", rir: "APNIC", lon: 77.21, lat: 28.61 },
    StaticPrefix { prefix: ipv4_u32(58, 0, 0, 0), len: 8, code: "CN", name: "East Asia / CN (APNIC)", rir: "APNIC", lon: 116.40, lat: 39.90 },
    StaticPrefix { prefix: ipv4_u32(59, 0, 0, 0), len: 8, code: "KR", name: "East Asia / KR-JP (APNIC)", rir: "APNIC", lon: 126.98, lat: 37.57 },
    StaticPrefix { prefix: ipv4_u32(60, 0, 0, 0), len: 8, code: "JP", name: "Japan / East Asia (APNIC)", rir: "APNIC", lon: 139.69, lat: 35.69 },
    StaticPrefix { prefix: ipv4_u32(61, 0, 0, 0), len: 8, code: "AU", name: "Asia-Pacific / AU (APNIC)", rir: "APNIC", lon: 151.21, lat: -33.87 },
    StaticPrefix { prefix: ipv4_u32(101, 0, 0, 0), len: 8, code: "AU", name: "Australia / APNIC", rir: "APNIC", lon: 151.21, lat: -33.87 },
    StaticPrefix { prefix: ipv4_u32(103, 0, 0, 0), len: 8, code: "SG", name: "Southeast Asia / SG (APNIC)", rir: "APNIC", lon: 103.82, lat: 1.35 },
    StaticPrefix { prefix: ipv4_u32(106, 0, 0, 0), len: 8, code: "IN", name: "India / APNIC", rir: "APNIC", lon: 77.21, lat: 28.61 },
    StaticPrefix { prefix: ipv4_u32(110, 0, 0, 0), len: 7, code: "CN", name: "East Asia / CN (APNIC)", rir: "APNIC", lon: 116.40, lat: 39.90 },
    StaticPrefix { prefix: ipv4_u32(112, 0, 0, 0), len: 6, code: "CN", name: "East Asia / CN (APNIC)", rir: "APNIC", lon: 116.40, lat: 39.90 },
    StaticPrefix { prefix: ipv4_u32(116, 0, 0, 0), len: 6, code: "AP", name: "Asia-Pacific (APNIC)", rir: "APNIC", lon: 114.17, lat: 22.32 },
    StaticPrefix { prefix: ipv4_u32(120, 0, 0, 0), len: 6, code: "CN", name: "East Asia / CN (APNIC)", rir: "APNIC", lon: 116.40, lat: 39.90 },
    StaticPrefix { prefix: ipv4_u32(124, 0, 0, 0), len: 7, code: "JP", name: "Japan / East Asia (APNIC)", rir: "APNIC", lon: 139.69, lat: 35.69 },
    StaticPrefix { prefix: ipv4_u32(126, 0, 0, 0), len: 8, code: "JP", name: "Japan (APNIC)", rir: "APNIC", lon: 139.69, lat: 35.69 },
    StaticPrefix { prefix: ipv4_u32(175, 0, 0, 0), len: 8, code: "KR", name: "South Korea / APNIC", rir: "APNIC", lon: 126.98, lat: 37.57 },
    StaticPrefix { prefix: ipv4_u32(180, 0, 0, 0), len: 8, code: "JP", name: "Japan / APNIC", rir: "APNIC", lon: 139.69, lat: 35.69 },
    StaticPrefix { prefix: ipv4_u32(182, 0, 0, 0), len: 7, code: "AP", name: "Asia-Pacific (APNIC)", rir: "APNIC", lon: 103.82, lat: 1.35 },
    StaticPrefix { prefix: ipv4_u32(202, 0, 0, 0), len: 7, code: "AP", name: "Asia-Pacific (APNIC)", rir: "APNIC", lon: 126.98, lat: 37.57 },
    StaticPrefix { prefix: ipv4_u32(210, 0, 0, 0), len: 7, code: "KR", name: "East Asia / KR-JP (APNIC)", rir: "APNIC", lon: 126.98, lat: 37.57 },
    StaticPrefix { prefix: ipv4_u32(218, 0, 0, 0), len: 6, code: "CN", name: "East Asia / CN (APNIC)", rir: "APNIC", lon: 116.40, lat: 39.90 },
    StaticPrefix { prefix: ipv4_u32(222, 0, 0, 0), len: 7, code: "CN", name: "East Asia / CN (APNIC)", rir: "APNIC", lon: 116.40, lat: 39.90 },
    // --- High-precision country prefixes (KP, IR, UA, BY, TW, HK, VN, TR, IL, AE, CN, RU) ---
    StaticPrefix { prefix: ipv4_u32(175, 45, 176, 0), len: 22, code: "KP", name: "North Korea (APNIC)", rir: "APNIC", lon: 125.76, lat: 39.03 },
    StaticPrefix { prefix: ipv4_u32(5, 160, 0, 0), len: 11, code: "IR", name: "Iran (RIPE)", rir: "RIPE", lon: 51.39, lat: 35.69 },
    StaticPrefix { prefix: ipv4_u32(2, 176, 0, 0), len: 12, code: "IR", name: "Iran (RIPE)", rir: "RIPE", lon: 51.39, lat: 35.69 },
    StaticPrefix { prefix: ipv4_u32(91, 200, 0, 0), len: 14, code: "UA", name: "Ukraine (RIPE)", rir: "RIPE", lon: 30.52, lat: 50.45 },
    StaticPrefix { prefix: ipv4_u32(178, 120, 0, 0), len: 13, code: "BY", name: "Belarus (RIPE)", rir: "RIPE", lon: 27.56, lat: 53.90 },
    StaticPrefix { prefix: ipv4_u32(1, 160, 0, 0), len: 12, code: "TW", name: "Taiwan (APNIC)", rir: "APNIC", lon: 121.56, lat: 25.03 },
    StaticPrefix { prefix: ipv4_u32(113, 160, 0, 0), len: 11, code: "VN", name: "Vietnam (APNIC)", rir: "APNIC", lon: 105.85, lat: 21.03 },
    StaticPrefix { prefix: ipv4_u32(85, 96, 0, 0), len: 12, code: "TR", name: "Turkey (RIPE)", rir: "RIPE", lon: 28.98, lat: 41.01 },
    StaticPrefix { prefix: ipv4_u32(82, 80, 0, 0), len: 15, code: "IL", name: "Israel (RIPE)", rir: "RIPE", lon: 34.78, lat: 32.08 },
    StaticPrefix { prefix: ipv4_u32(94, 200, 0, 0), len: 13, code: "AE", name: "UAE (RIPE)", rir: "RIPE", lon: 55.27, lat: 25.20 },
    StaticPrefix { prefix: ipv4_u32(47, 92, 0, 0), len: 14, code: "CN", name: "China (Alibaba / APNIC)", rir: "APNIC", lon: 116.40, lat: 39.90 },
    StaticPrefix { prefix: ipv4_u32(101, 224, 0, 0), len: 12, code: "CN", name: "China (Shanghai / APNIC)", rir: "APNIC", lon: 121.47, lat: 31.23 },
    StaticPrefix { prefix: ipv4_u32(5, 188, 0, 0), len: 14, code: "RU", name: "Russia (Moscow / RIPE)", rir: "RIPE", lon: 37.62, lat: 55.75 },
    StaticPrefix { prefix: ipv4_u32(95, 161, 0, 0), len: 16, code: "RU", name: "Russia (St. Petersburg / RIPE)", rir: "RIPE", lon: 30.34, lat: 59.93 },
    // --- Europe / Russia (RIPE NCC) ---
    StaticPrefix { prefix: ipv4_u32(2, 0, 0, 0), len: 8, code: "FR", name: "France (RIPE)", rir: "RIPE", lon: 2.35, lat: 48.86 },
    StaticPrefix { prefix: ipv4_u32(5, 0, 0, 0), len: 8, code: "RU", name: "Russia (RIPE)", rir: "RIPE", lon: 37.62, lat: 55.75 },
    StaticPrefix { prefix: ipv4_u32(31, 0, 0, 0), len: 8, code: "NL", name: "Netherlands (RIPE)", rir: "RIPE", lon: 4.90, lat: 52.37 },
    StaticPrefix { prefix: ipv4_u32(37, 0, 0, 0), len: 8, code: "RU", name: "Russia (RIPE)", rir: "RIPE", lon: 37.62, lat: 55.75 },
    StaticPrefix { prefix: ipv4_u32(46, 0, 0, 0), len: 8, code: "DE", name: "Central Europe / DE (RIPE)", rir: "RIPE", lon: 10.45, lat: 51.16 },
    StaticPrefix { prefix: ipv4_u32(62, 0, 0, 0), len: 8, code: "DE", name: "Europe / DE (RIPE)", rir: "RIPE", lon: 10.45, lat: 51.16 },
    StaticPrefix { prefix: ipv4_u32(77, 0, 0, 0), len: 6, code: "DE", name: "Europe (RIPE)", rir: "RIPE", lon: 10.45, lat: 51.16 },
    StaticPrefix { prefix: ipv4_u32(80, 0, 0, 0), len: 5, code: "GB", name: "Western Europe / UK (RIPE)", rir: "RIPE", lon: -0.13, lat: 51.51 },
    StaticPrefix { prefix: ipv4_u32(88, 0, 0, 0), len: 6, code: "DE", name: "Europe (RIPE)", rir: "RIPE", lon: 10.45, lat: 51.16 },
    StaticPrefix { prefix: ipv4_u32(92, 0, 0, 0), len: 6, code: "EU", name: "Europe (RIPE)", rir: "RIPE", lon: 8.68, lat: 50.11 },
    StaticPrefix { prefix: ipv4_u32(145, 0, 0, 0), len: 8, code: "NL", name: "Netherlands (RIPE)", rir: "RIPE", lon: 4.90, lat: 52.37 },
    StaticPrefix { prefix: ipv4_u32(176, 0, 0, 0), len: 7, code: "RU", name: "Eastern Europe (RIPE)", rir: "RIPE", lon: 37.62, lat: 55.75 },
    StaticPrefix { prefix: ipv4_u32(178, 0, 0, 0), len: 8, code: "DE", name: "Central Europe / DE (RIPE)", rir: "RIPE", lon: 10.45, lat: 51.16 },
    StaticPrefix { prefix: ipv4_u32(185, 0, 0, 0), len: 8, code: "NL", name: "Europe / NL (RIPE)", rir: "RIPE", lon: 4.90, lat: 52.37 },
    StaticPrefix { prefix: ipv4_u32(188, 0, 0, 0), len: 8, code: "DE", name: "Europe / DE (RIPE)", rir: "RIPE", lon: 10.45, lat: 51.16 },
    StaticPrefix { prefix: ipv4_u32(193, 0, 0, 0), len: 7, code: "NL", name: "Europe (RIPE)", rir: "RIPE", lon: 4.90, lat: 52.37 },
    StaticPrefix { prefix: ipv4_u32(195, 0, 0, 0), len: 8, code: "EU", name: "Europe (RIPE)", rir: "RIPE", lon: 8.68, lat: 50.11 },
    StaticPrefix { prefix: ipv4_u32(212, 0, 0, 0), len: 7, code: "GB", name: "Western Europe (RIPE)", rir: "RIPE", lon: -0.13, lat: 51.51 },
    // --- Latin America (LACNIC) ---
    StaticPrefix { prefix: ipv4_u32(177, 0, 0, 0), len: 8, code: "BR", name: "Brazil (LACNIC)", rir: "LACNIC", lon: -46.63, lat: -23.55 },
    StaticPrefix { prefix: ipv4_u32(179, 0, 0, 0), len: 8, code: "BR", name: "South America / BR (LACNIC)", rir: "LACNIC", lon: -46.63, lat: -23.55 },
    StaticPrefix { prefix: ipv4_u32(181, 0, 0, 0), len: 8, code: "AR", name: "Latin America (LACNIC)", rir: "LACNIC", lon: -58.38, lat: -34.60 },
    StaticPrefix { prefix: ipv4_u32(186, 0, 0, 0), len: 7, code: "BR", name: "Latin America (LACNIC)", rir: "LACNIC", lon: -46.63, lat: -23.55 },
    StaticPrefix { prefix: ipv4_u32(189, 0, 0, 0), len: 8, code: "MX", name: "Mexico / Brazil (LACNIC)", rir: "LACNIC", lon: -99.13, lat: 19.43 },
    StaticPrefix { prefix: ipv4_u32(190, 0, 0, 0), len: 7, code: "BR", name: "Latin America (LACNIC)", rir: "LACNIC", lon: -58.38, lat: -34.60 },
    StaticPrefix { prefix: ipv4_u32(200, 0, 0, 0), len: 7, code: "BR", name: "Latin America (LACNIC)", rir: "LACNIC", lon: -46.63, lat: -23.55 },
    // --- Africa (AFRINIC) ---
    StaticPrefix { prefix: ipv4_u32(41, 0, 0, 0), len: 8, code: "ZA", name: "South Africa (AFRINIC)", rir: "AFRINIC", lon: 28.05, lat: -26.20 },
    StaticPrefix { prefix: ipv4_u32(102, 0, 0, 0), len: 8, code: "ZA", name: "Africa (AFRINIC)", rir: "AFRINIC", lon: 28.05, lat: -26.20 },
    StaticPrefix { prefix: ipv4_u32(105, 0, 0, 0), len: 8, code: "ZA", name: "Africa (AFRINIC)", rir: "AFRINIC", lon: 28.05, lat: -26.20 },
    StaticPrefix { prefix: ipv4_u32(154, 0, 0, 0), len: 8, code: "ZA", name: "Africa (AFRINIC)", rir: "AFRINIC", lon: 28.05, lat: -26.20 },
    StaticPrefix { prefix: ipv4_u32(196, 0, 0, 0), len: 7, code: "ZA", name: "Africa (AFRINIC)", rir: "AFRINIC", lon: 28.05, lat: -26.20 },
    // --- North America / Global Cloud (ARIN) ---
    StaticPrefix { prefix: ipv4_u32(3, 0, 0, 0), len: 8, code: "US", name: "United States (ARIN)", rir: "ARIN", lon: -77.49, lat: 39.04 },
    StaticPrefix { prefix: ipv4_u32(4, 0, 0, 0), len: 8, code: "US", name: "United States (ARIN)", rir: "ARIN", lon: -98.50, lat: 39.80 },
    StaticPrefix { prefix: ipv4_u32(8, 0, 0, 0), len: 8, code: "US", name: "United States (ARIN)", rir: "ARIN", lon: -122.08, lat: 37.39 },
    StaticPrefix { prefix: ipv4_u32(13, 0, 0, 0), len: 8, code: "US", name: "United States (ARIN)", rir: "ARIN", lon: -122.33, lat: 47.61 },
    StaticPrefix { prefix: ipv4_u32(15, 0, 0, 0), len: 8, code: "US", name: "United States (ARIN)", rir: "ARIN", lon: -98.50, lat: 39.80 },
    StaticPrefix { prefix: ipv4_u32(18, 0, 0, 0), len: 8, code: "US", name: "United States (ARIN)", rir: "ARIN", lon: -71.09, lat: 42.36 },
    StaticPrefix { prefix: ipv4_u32(20, 0, 0, 0), len: 8, code: "US", name: "United States (ARIN)", rir: "ARIN", lon: -122.12, lat: 47.67 },
    StaticPrefix { prefix: ipv4_u32(23, 0, 0, 0), len: 8, code: "US", name: "United States (ARIN)", rir: "ARIN", lon: -98.50, lat: 39.80 },
    StaticPrefix { prefix: ipv4_u32(24, 0, 0, 0), len: 8, code: "US", name: "North America (ARIN)", rir: "ARIN", lon: -98.50, lat: 39.80 },
    StaticPrefix { prefix: ipv4_u32(34, 0, 0, 0), len: 7, code: "US", name: "United States (ARIN)", rir: "ARIN", lon: -93.62, lat: 41.59 },
    StaticPrefix { prefix: ipv4_u32(40, 0, 0, 0), len: 8, code: "US", name: "United States (ARIN)", rir: "ARIN", lon: -77.49, lat: 39.04 },
    StaticPrefix { prefix: ipv4_u32(44, 0, 0, 0), len: 7, code: "US", name: "United States (ARIN)", rir: "ARIN", lon: -98.50, lat: 39.80 },
    StaticPrefix { prefix: ipv4_u32(50, 0, 0, 0), len: 7, code: "US", name: "United States (ARIN)", rir: "ARIN", lon: -98.50, lat: 39.80 },
    StaticPrefix { prefix: ipv4_u32(52, 0, 0, 0), len: 6, code: "US", name: "United States (ARIN)", rir: "ARIN", lon: -77.49, lat: 39.04 },
    StaticPrefix { prefix: ipv4_u32(63, 0, 0, 0), len: 8, code: "US", name: "United States (ARIN)", rir: "ARIN", lon: -98.50, lat: 39.80 },
    StaticPrefix { prefix: ipv4_u32(64, 0, 0, 0), len: 5, code: "US", name: "North America (ARIN)", rir: "ARIN", lon: -98.50, lat: 39.80 },
    StaticPrefix { prefix: ipv4_u32(72, 0, 0, 0), len: 6, code: "US", name: "United States (ARIN)", rir: "ARIN", lon: -98.50, lat: 39.80 },
    StaticPrefix { prefix: ipv4_u32(96, 0, 0, 0), len: 6, code: "US", name: "United States (ARIN)", rir: "ARIN", lon: -98.50, lat: 39.80 },
    StaticPrefix { prefix: ipv4_u32(104, 0, 0, 0), len: 8, code: "US", name: "United States (ARIN)", rir: "ARIN", lon: -122.39, lat: 37.78 },
    StaticPrefix { prefix: ipv4_u32(107, 0, 0, 0), len: 7, code: "US", name: "United States (ARIN)", rir: "ARIN", lon: -98.50, lat: 39.80 },
    StaticPrefix { prefix: ipv4_u32(128, 0, 0, 0), len: 5, code: "US", name: "North America (ARIN)", rir: "ARIN", lon: -98.50, lat: 39.80 },
    StaticPrefix { prefix: ipv4_u32(142, 0, 0, 0), len: 8, code: "CA", name: "Canada / US (ARIN)", rir: "ARIN", lon: -79.38, lat: 43.65 },
    StaticPrefix { prefix: ipv4_u32(162, 0, 0, 0), len: 8, code: "US", name: "United States (ARIN)", rir: "ARIN", lon: -98.50, lat: 39.80 },
    StaticPrefix { prefix: ipv4_u32(172, 64, 0, 0), len: 13, code: "US", name: "United States (ARIN)", rir: "ARIN", lon: -122.39, lat: 37.78 },
    StaticPrefix { prefix: ipv4_u32(198, 0, 0, 0), len: 7, code: "US", name: "North America (ARIN)", rir: "ARIN", lon: -98.50, lat: 39.80 },
    StaticPrefix { prefix: ipv4_u32(204, 0, 0, 0), len: 6, code: "US", name: "United States (ARIN)", rir: "ARIN", lon: -98.50, lat: 39.80 },
    StaticPrefix { prefix: ipv4_u32(208, 0, 0, 0), len: 7, code: "US", name: "United States (ARIN)", rir: "ARIN", lon: -98.50, lat: 39.80 },
];

/// Parses an operator-supplied air-gapped CSV override table (`cidr,code,name,rir,lon,lat`).
#[must_use]
pub fn parse_offline_geoip_csv(csv_text: &str) -> Vec<GeoPrefixOverride> {
    let mut out = Vec::new();
    for line in csv_text.lines().take(65_536) {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with("cidr,") {
            continue;
        }
        let cols: Vec<&str> = trimmed.split(',').map(str::trim).collect();
        if cols.len() < 6 {
            continue;
        }
        let Some((ip_s, len_s)) = cols[0].split_once('/') else {
            continue;
        };
        let (Some(ip), Ok(prefix_len), Ok(lon), Ok(lat)) = (
            parse_ipv4_octets(ip_s),
            len_s.parse::<u8>(),
            cols[4].parse::<f64>(),
            cols[5].parse::<f64>(),
        ) else {
            continue;
        };
        if prefix_len > 32 || !(-180.0..=180.0).contains(&lon) || !(-90.0..=90.0).contains(&lat) {
            continue;
        }
        let mask = mask_for(prefix_len);
        out.push(GeoPrefixOverride {
            network: octets_to_u32(ip) & mask,
            prefix_len,
            country_code: cols[1].to_ascii_uppercase(),
            country_name: cols[2].to_string(),
            rir: cols[3].to_ascii_uppercase(),
            lon,
            lat,
        });
    }
    out
}

fn parse_ipv4_flexible(raw: &str) -> Option<[u8; 4]> {
    let trimmed = raw.trim();
    // Strip optional bracketed IPv6 host `[::ffff:a.b.c.d]:port` or `[::ffff:a.b.c.d]`
    let unwrapped = if let Some(rest) = trimmed.strip_prefix('[') {
        rest.split(']').next().unwrap_or(rest)
    } else {
        trimmed
    };
    if let Some(v4) = parse_ipv4_octets(unwrapped) {
        return Some(v4);
    }
    let low = unwrapped.to_ascii_lowercase();
    if let Some(mapped) = low
        .strip_prefix("::ffff:")
        .or_else(|| low.strip_prefix("0:0:0:0:0:ffff:"))
        .or_else(|| low.strip_prefix("0000:0000:0000:0000:0000:ffff:"))
    {
        if let Some(v4) = parse_ipv4_octets(mapped) {
            return Some(v4);
        }
    }
    // Handle `ip:port` strings such as `198.51.100.42:54321`
    if let Some((host, port)) = unwrapped.rsplit_once(':') {
        if !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()) {
            if let Some(v4) = parse_ipv4_octets(host) {
                return Some(v4);
            }
        }
    }
    None
}

fn is_rfc5737_doc(o: [u8; 4]) -> bool {
    (o[0] == 192 && o[1] == 0 && o[2] == 2)
        || (o[0] == 198 && o[1] == 51 && o[2] == 100)
        || (o[0] == 203 && o[1] == 0 && o[2] == 113)
}

fn is_cgnat(o: [u8; 4]) -> bool {
    o[0] == 100 && (64..=127).contains(&o[1])
}

/// Resolves an IP string completely offline using embedded IANA/RIR prefixes.
#[must_use]
pub fn resolve_ip_offline(raw_ip: &str) -> OfflineGeoResolution {
    resolve_ip_offline_with_overrides(raw_ip, &[])
}

/// Resolves an IP string completely offline, checking operator-supplied overrides first
/// by longest-prefix match, then falling back to the embedded IANA/RIR prefix table.
#[must_use]
pub fn resolve_ip_offline_with_overrides(
    raw_ip: &str,
    overrides: &[GeoPrefixOverride],
) -> OfflineGeoResolution {
    let Some(v4) = parse_ipv4_flexible(raw_ip) else {
        return OfflineGeoResolution {
            normalized_ip: raw_ip.trim().to_string(),
            network_class: IpNetworkClass::Unparseable,
            country_code: None,
            country_name: None,
            rir: None,
            lon: None,
            lat: None,
            precision: "unparseable",
        };
    };

    let norm = format_ipv4_octets(v4);
    if is_loopback_octets(v4) {
        return OfflineGeoResolution {
            normalized_ip: norm,
            network_class: IpNetworkClass::Loopback,
            country_code: Some(String::from("LOCAL")),
            country_name: Some(String::from("Loopback Host")),
            rir: Some(String::from("INTERNAL")),
            lon: None,
            lat: None,
            precision: "internal_vnet",
        };
    }
    if is_link_local_octets(v4) {
        return OfflineGeoResolution {
            normalized_ip: norm,
            network_class: IpNetworkClass::LinkLocalImds,
            country_code: Some(String::from("IMDS")),
            country_name: Some(String::from("Link-Local / Azure IMDS")),
            rir: Some(String::from("INTERNAL")),
            lon: None,
            lat: None,
            precision: "internal_vnet",
        };
    }
    if is_private_octets(v4) || is_cgnat(v4) {
        return OfflineGeoResolution {
            normalized_ip: norm,
            network_class: IpNetworkClass::InternalVnet,
            country_code: Some(String::from("VNET")),
            country_name: Some(String::from("Private VNet / RFC1918")),
            rir: Some(String::from("INTERNAL")),
            lon: None,
            lat: None,
            precision: "internal_vnet",
        };
    }
    if is_rfc5737_doc(v4) {
        // Deterministic test-doc mapping for air-gapped verification without external lookups
        let (code, name, lon, lat) = match v4[0] {
            192 => ("NL", "RFC 5737 TEST-NET-1 (Simulation)", 4.90, 52.37),
            198 => ("DE", "RFC 5737 TEST-NET-2 (Simulation)", 10.45, 51.16),
            _ => ("JP", "RFC 5737 TEST-NET-3 (Simulation)", 139.69, 35.69),
        };
        return OfflineGeoResolution {
            normalized_ip: norm,
            network_class: IpNetworkClass::DocumentationSample,
            country_code: Some(String::from(code)),
            country_name: Some(String::from(name)),
            rir: Some(String::from("RFC5737")),
            lon: Some(lon),
            lat: Some(lat),
            precision: "rfc5737_doc",
        };
    }

    let ip_u32 = octets_to_u32(v4);

    // 1. Longest-prefix match in operator-provided air-gapped override table
    let mut best_override: Option<&GeoPrefixOverride> = None;
    for ov in overrides {
        let mask = mask_for(ov.prefix_len);
        if (ip_u32 & mask) == (ov.network & mask)
            && best_override.is_none_or(|prev| ov.prefix_len > prev.prefix_len)
        {
            best_override = Some(ov);
        }
    }
    if let Some(ov) = best_override {
        return OfflineGeoResolution {
            normalized_ip: norm,
            network_class: IpNetworkClass::PublicInternet,
            country_code: Some(ov.country_code.clone()),
            country_name: Some(ov.country_name.clone()),
            rir: Some(ov.rir.clone()),
            lon: Some(ov.lon),
            lat: Some(ov.lat),
            precision: "override_db",
        };
    }

    // 2. Longest-prefix match in embedded IANA / RIR table
    let mut best_static: Option<&StaticPrefix> = None;
    for entry in EMBEDDED_PREFIXES {
        let mask = mask_for(entry.len);
        if (ip_u32 & mask) == (entry.prefix & mask)
            && best_static.is_none_or(|prev| entry.len > prev.len)
        {
            best_static = Some(entry);
        }
    }
    if let Some(st) = best_static {
        return OfflineGeoResolution {
            normalized_ip: norm,
            network_class: IpNetworkClass::PublicInternet,
            country_code: Some(String::from(st.code)),
            country_name: Some(String::from(st.name)),
            rir: Some(String::from(st.rir)),
            lon: Some(st.lon),
            lat: Some(st.lat),
            precision: "rir_prefix",
        };
    }

    // Fallback for remaining public space (IANA global unicast)
    OfflineGeoResolution {
        normalized_ip: norm,
        network_class: IpNetworkClass::PublicInternet,
        country_code: Some(String::from("EXT")),
        country_name: Some(String::from("External Internet (Unmapped RIR)")),
        rir: Some(String::from("IANA")),
        lon: Some(0.0),
        lat: Some(25.0),
        precision: "iana_fallback",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offline_geoip_separates_internal_imds_doc_and_public_rir_ranges() {
        let priv_res = resolve_ip_offline("10.240.0.15:443");
        assert_eq!(priv_res.network_class, IpNetworkClass::InternalVnet);
        assert!(priv_res.lon.is_none());

        let imds = resolve_ip_offline("169.254.169.254");
        assert_eq!(imds.network_class, IpNetworkClass::LinkLocalImds);
        assert_eq!(imds.country_code.as_deref(), Some("IMDS"));

        let doc = resolve_ip_offline("198.51.100.42");
        assert_eq!(doc.network_class, IpNetworkClass::DocumentationSample);
        assert_eq!(doc.country_code.as_deref(), Some("DE"));

        let kr = resolve_ip_offline("14.35.12.8");
        assert_eq!(kr.network_class, IpNetworkClass::PublicInternet);
        assert_eq!(kr.country_code.as_deref(), Some("KR"));
        assert!(kr.lon.is_some() && kr.lat.is_some());

        let de = resolve_ip_offline("::ffff:46.101.20.30");
        assert_eq!(de.network_class, IpNetworkClass::PublicInternet);
        assert_eq!(de.country_code.as_deref(), Some("DE"));

        let us = resolve_ip_offline("20.41.100.5");
        assert_eq!(us.country_code.as_deref(), Some("US"));
    }

    #[test]
    fn offline_geoip_csv_override_takes_longest_prefix_precedence() {
        let csv = "# air-gapped enterprise geoip override\ncidr,code,name,rir,lon,lat\n20.41.100.0/24,KR,Seoul Custom Edge,APNIC,126.98,37.57\n";
        let overrides = parse_offline_geoip_csv(csv);
        assert_eq!(overrides.len(), 1);
        let res = resolve_ip_offline_with_overrides("20.41.100.5", &overrides);
        assert_eq!(res.precision, "override_db");
        assert_eq!(res.country_code.as_deref(), Some("KR"));
        assert!((res.lon.unwrap_or(0.0) - 126.98).abs() < 0.01);
    }
}
