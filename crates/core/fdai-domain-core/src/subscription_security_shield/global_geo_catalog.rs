// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Pure-Rust, zero-I/O, zero-external-dependency Global Multi-CSP & Country Geo Catalog.
//!
//! Designed for air-gapped and multi-cloud FDAI deployments so Threat Detection Map and
//! security telemetry can represent ANY cloud provider region (Azure, AWS, GCP, OCI,
//! Alibaba Cloud, Tencent Cloud, Huawei Cloud, Yandex Cloud, Korean sovereign clouds,
//! On-Premises datacenters) AND any global ISO-3166 country (including China, Russia,
//! North Korea, Iran, Ukraine, US, EU, APAC, LATAM, MEA) without external geocoding APIs.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlobalGeoLocation {
    pub code: &'static str,
    pub display_name: &'static str,
    pub provider: &'static str,
    pub country_code: &'static str,
    pub lon: f64,
    pub lat: f64,
}

const fn loc(
    code: &'static str,
    display_name: &'static str,
    provider: &'static str,
    country_code: &'static str,
    lon: f64,
    lat: f64,
) -> GlobalGeoLocation {
    GlobalGeoLocation {
        code,
        display_name,
        provider,
        country_code,
        lon,
        lat,
    }
}

/// Normalizes an ASCII identifier to lowercase alphanumeric for flexible matching
/// (e.g. `"Korea Central"`, `"ap-northeast-2"`, `"cn_beijing"` -> `"koreacentral"`, `"apnortheast2"`, `"cnbeijing"`).
fn normalize_ascii_key(raw: &str) -> String {
    raw.trim()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

/// Strips optional explicit provider prefixes such as `"aws:"`, `"gcp:"`, `"azure:"`,
/// `"oci:"`, `"alibaba:"`, `"huawei:"`, `"tencent:"`, `"yandex:"`, `"country:"`, `"onprem:"`.
fn split_explicit_provider(raw: &str) -> (Option<&str>, &str) {
    let trimmed = raw.trim();
    if let Some((prefix, rest)) = trimmed.split_once(':') {
        let p = prefix.trim();
        let r = rest.trim();
        if !p.is_empty() && !r.is_empty() {
            return (Some(p), r);
        }
    }
    (None, trimmed)
}

/// Resolves an Azure, AWS, GCP, OCI, Alibaba, Tencent, Huawei, Yandex, Korean CSP,
/// On-Premises region, OR any global ISO-3166 country code/name (English or Korean)
/// into deterministic coordinates with provider & country attribution.
#[must_use]
pub fn resolve_csp_or_country_geo(raw: &str) -> GlobalGeoLocation {
    let (explicit_provider, target) = split_explicit_provider(raw);
    if let Some(country) = lookup_korean_country_or_city(target) {
        return apply_explicit_provider(country, explicit_provider);
    }

    let norm = normalize_ascii_key(target);
    if let Some(found) = lookup_multi_csp_region(&norm) {
        return apply_explicit_provider(found, explicit_provider);
    }
    if let Some(found) = lookup_country_or_city(&norm) {
        return apply_explicit_provider(found, explicit_provider);
    }

    let fallback = loc("GLB", "Global / Control Plane", "Global", "GLB", 0.0, 22.0);
    apply_explicit_provider(fallback, explicit_provider)
}

fn apply_explicit_provider(
    mut geo: GlobalGeoLocation,
    explicit_provider: Option<&str>,
) -> GlobalGeoLocation {
    if let Some(p) = explicit_provider {
        geo.provider = match p.to_ascii_lowercase().as_str() {
            "azure" | "az" => "Azure",
            "aws" | "amazon" => "AWS",
            "gcp" | "google" => "GCP",
            "oci" | "oracle" => "OCI",
            "alibaba" | "aliyun" => "Alibaba",
            "tencent" | "qcloud" => "Tencent",
            "huawei" | "huaweicloud" => "Huawei",
            "yandex" | "yc" => "Yandex",
            "ncp" | "naver" | "nhn" | "kt" => "Korea CSP",
            "onprem" | "on-prem" | "idc" | "airgap" | "private" => "On-Prem",
            "country" | "geo" | "origin" => "Country",
            _ => geo.provider,
        };
    }
    geo
}

fn lookup_korean_country_or_city(raw: &str) -> Option<GlobalGeoLocation> {
    let t = raw.trim();
    match t {
        "중국" | "베이징" | "상하이" => Some(loc("CN", "China (Beijing)", "Country", "CN", 116.40, 39.90)),
        "러시아" | "모스크바" => Some(loc("RU", "Russia (Moscow)", "Country", "RU", 37.62, 55.75)),
        "북한" | "평양" => Some(loc("KP", "North Korea (Pyongyang)", "Country", "KP", 125.76, 39.03)),
        "이란" | "테헤란" => Some(loc("IR", "Iran (Tehran)", "Country", "IR", 51.39, 35.69)),
        "한국" | "대한민국" | "서울" => Some(loc("KR", "South Korea (Seoul)", "Country", "KR", 126.98, 37.57)),
        "미국" => Some(loc("US", "United States", "Country", "US", -98.58, 39.83)),
        "일본" | "도쿄" => Some(loc("JP", "Japan (Tokyo)", "Country", "JP", 139.69, 35.69)),
        "독일" | "프랑크푸르트" => Some(loc("DE", "Germany (Frankfurt)", "Country", "DE", 8.68, 50.11)),
        "영국" | "런던" => Some(loc("GB", "United Kingdom (London)", "Country", "GB", -0.13, 51.51)),
        "네덜란드" | "암스테르담" => Some(loc("NL", "Netherlands (Amsterdam)", "Country", "NL", 4.90, 52.37)),
        "프랑스" | "파리" => Some(loc("FR", "France (Paris)", "Country", "FR", 2.35, 48.86)),
        "우크라이나" | "키이우" => Some(loc("UA", "Ukraine (Kyiv)", "Country", "UA", 30.52, 50.45)),
        "벨라루스" => Some(loc("BY", "Belarus (Minsk)", "Country", "BY", 27.56, 53.90)),
        "싱가포르" => Some(loc("SG", "Singapore", "Country", "SG", 103.82, 1.35)),
        "인도" => Some(loc("IN", "India (Mumbai)", "Country", "IN", 72.88, 19.08)),
        "브라질" => Some(loc("BR", "Brazil (Sao Paulo)", "Country", "BR", -46.63, -23.55)),
        "호주" | "시드니" => Some(loc("AU", "Australia (Sydney)", "Country", "AU", 151.21, -33.87)),
        "대만" | "타이베이" => Some(loc("TW", "Taiwan (Taipei)", "Country", "TW", 121.56, 25.03)),
        "홍콩" => Some(loc("HK", "Hong Kong", "Country", "HK", 114.17, 22.32)),
        "베트남" => Some(loc("VN", "Vietnam (Hanoi)", "Country", "VN", 105.85, 21.03)),
        "캐나다" => Some(loc("CA", "Canada (Toronto)", "Country", "CA", -79.38, 43.65)),
        "이스라엘" => Some(loc("IL", "Israel (Tel Aviv)", "Country", "IL", 34.78, 32.08)),
        "튀르키예" | "터키" => Some(loc("TR", "Turkey (Istanbul)", "Country", "TR", 28.98, 41.01)),
        "남아프리카공화국" | "남아공" => Some(loc("ZA", "South Africa (Johannesburg)", "Country", "ZA", 28.05, -26.20)),
        "아랍에미리트" | "두바이" => Some(loc("AE", "UAE (Dubai)", "Country", "AE", 55.27, 25.20)),
        "인도네시아" => Some(loc("ID", "Indonesia (Jakarta)", "Country", "ID", 106.85, -6.21)),
        "태국" => Some(loc("TH", "Thailand (Bangkok)", "Country", "TH", 100.50, 13.76)),
        _ => None,
    }
}

fn lookup_multi_csp_region(norm: &str) -> Option<GlobalGeoLocation> {
    match norm {
        // --- Microsoft Azure (Global, China, US Gov) ---
        "koreacentral" | "krc" => Some(loc("KRC", "Korea Central (Seoul)", "Azure", "KR", 126.98, 37.57)),
        "koreasouth" | "krs" => Some(loc("KRS", "Korea South (Busan)", "Azure", "KR", 129.08, 35.18)),
        "westus3" | "wus3" => Some(loc("WUS3", "West US 3 (Phoenix)", "Azure", "US", -112.07, 33.45)),
        "westus2" | "wus2" => Some(loc("WUS2", "West US 2 (Washington)", "Azure", "US", -119.85, 47.23)),
        "westus" | "wus" => Some(loc("WUS", "West US (California)", "Azure", "US", -122.42, 37.77)),
        "eastus" | "eus" | "use" => Some(loc("EUS", "East US (Virginia)", "Azure", "US", -77.49, 39.04)),
        "eastus2" | "eus2" => Some(loc("EUS2", "East US 2 (Virginia)", "Azure", "US", -78.39, 36.67)),
        "centralus" | "cus" => Some(loc("CUS", "Central US (Iowa)", "Azure", "US", -93.62, 41.59)),
        "southcentralus" => Some(loc("SCUS", "South Central US (Texas)", "Azure", "US", -98.49, 29.42)),
        "northcentralus" => Some(loc("NCUS", "North Central US (Illinois)", "Azure", "US", -87.63, 41.88)),
        "usgovvirginia" => Some(loc("USGV", "US Gov Virginia", "Azure", "US", -77.49, 38.90)),
        "usgovtexas" => Some(loc("USGT", "US Gov Texas", "Azure", "US", -98.49, 29.50)),
        "canadacentral" => Some(loc("CAC", "Canada Central (Toronto)", "Azure", "CA", -79.38, 43.65)),
        "westeurope" | "euw" => Some(loc("EUW", "West Europe (Amsterdam)", "Azure", "NL", 4.90, 52.37)),
        "northeurope" | "eun" => Some(loc("EUN", "North Europe (Ireland)", "Azure", "IE", -6.26, 53.35)),
        "uksouth" | "uks" => Some(loc("UKS", "UK South (London)", "Azure", "GB", -0.13, 51.51)),
        "germanywestcentral" => Some(loc("DEWC", "Germany West Central (Frankfurt)", "Azure", "DE", 8.68, 50.11)),
        "francecentral" => Some(loc("FRC", "France Central (Paris)", "Azure", "FR", 2.35, 48.86)),
        "swedencentral" => Some(loc("SEC", "Sweden Central (Gavle)", "Azure", "SE", 17.14, 60.67)),
        "switzerlandnorth" => Some(loc("CHN", "Switzerland North (Zurich)", "Azure", "CH", 8.54, 47.37)),
        "polandcentral" => Some(loc("PLC", "Poland Central (Warsaw)", "Azure", "PL", 21.01, 52.23)),
        "italynorth" => Some(loc("ITN", "Italy North (Milan)", "Azure", "IT", 9.19, 45.46)),
        "spaincentral" => Some(loc("ESC", "Spain Central (Madrid)", "Azure", "ES", -3.70, 40.42)),
        "israelcentral" => Some(loc("ILC", "Israel Central (Tel Aviv)", "Azure", "IL", 34.78, 32.08)),
        "japaneast" | "jpe" => Some(loc("JPE", "Japan East (Tokyo)", "Azure", "JP", 139.69, 35.69)),
        "japanwest" | "jpw" => Some(loc("JPW", "Japan West (Osaka)", "Azure", "JP", 135.50, 34.69)),
        "eastasia" | "ea" => Some(loc("EA", "East Asia (Hong Kong)", "Azure", "HK", 114.17, 22.32)),
        "southeastasia" | "sea" => Some(loc("SEA", "Southeast Asia (Singapore)", "Azure", "SG", 103.82, 1.35)),
        "chinaeast" | "chinaeast2" | "chinaeast3" => Some(loc("CNE", "China East (Shanghai)", "Azure", "CN", 121.47, 31.23)),
        "chinanorth" | "chinanorth2" | "chinanorth3" => Some(loc("CNN", "China North (Beijing)", "Azure", "CN", 116.40, 39.90)),
        "australiaeast" | "aue" => Some(loc("AUE", "Australia East (Sydney)", "Azure", "AU", 151.21, -33.87)),
        "australiasoutheast" => Some(loc("AUSE", "Australia Southeast (Melbourne)", "Azure", "AU", 144.96, -37.81)),
        "brazilsouth" => Some(loc("BRS", "Brazil South (Sao Paulo)", "Azure", "BR", -46.63, -23.55)),
        "centralindia" => Some(loc("INC", "Central India (Pune)", "Azure", "IN", 73.86, 18.52)),
        "uaenorth" => Some(loc("UAEN", "UAE North (Dubai)", "Azure", "AE", 55.27, 25.20)),
        "qatarcentral" => Some(loc("QAC", "Qatar Central (Doha)", "Azure", "QA", 51.53, 25.29)),
        "southafricanorth" => Some(loc("ZAN", "South Africa North (Johannesburg)", "Azure", "ZA", 28.05, -26.20)),

        // --- Amazon Web Services (AWS) ---
        "useast1" => Some(loc("AWS-USE1", "AWS US East (N. Virginia)", "AWS", "US", -77.49, 39.04)),
        "useast2" => Some(loc("AWS-USE2", "AWS US East (Ohio)", "AWS", "US", -82.99, 39.96)),
        "uswest1" => Some(loc("AWS-USW1", "AWS US West (N. California)", "AWS", "US", -121.89, 37.34)),
        "uswest2" => Some(loc("AWS-USW2", "AWS US West (Oregon)", "AWS", "US", -119.85, 45.84)),
        "apnortheast2" => Some(loc("AWS-ICN", "AWS Asia Pacific (Seoul)", "AWS", "KR", 126.98, 37.57)),
        "apnortheast1" => Some(loc("AWS-NRT", "AWS Asia Pacific (Tokyo)", "AWS", "JP", 139.69, 35.69)),
        "apnortheast3" => Some(loc("AWS-KIX", "AWS Asia Pacific (Osaka)", "AWS", "JP", 135.50, 34.69)),
        "apsoutheast1" => Some(loc("AWS-SIN", "AWS Asia Pacific (Singapore)", "AWS", "SG", 103.82, 1.35)),
        "apsoutheast2" => Some(loc("AWS-SYD", "AWS Asia Pacific (Sydney)", "AWS", "AU", 151.21, -33.87)),
        "apsoutheast3" => Some(loc("AWS-CGK", "AWS Asia Pacific (Jakarta)", "AWS", "ID", 106.85, -6.21)),
        "apeast1" => Some(loc("AWS-HKG", "AWS Asia Pacific (Hong Kong)", "AWS", "HK", 114.17, 22.32)),
        "apsouth1" => Some(loc("AWS-BOM", "AWS Asia Pacific (Mumbai)", "AWS", "IN", 72.88, 19.08)),
        "euwest1" => Some(loc("AWS-DUB", "AWS Europe (Ireland)", "AWS", "IE", -6.26, 53.35)),
        "euwest2" => Some(loc("AWS-LHR", "AWS Europe (London)", "AWS", "GB", -0.13, 51.51)),
        "euwest3" => Some(loc("AWS-CDG", "AWS Europe (Paris)", "AWS", "FR", 2.35, 48.86)),
        "eucentral1" => Some(loc("AWS-FRA", "AWS Europe (Frankfurt)", "AWS", "DE", 8.68, 50.11)),
        "eucentral2" => Some(loc("AWS-ZRH", "AWS Europe (Zurich)", "AWS", "CH", 8.54, 47.37)),
        "eunorth1" => Some(loc("AWS-ARN", "AWS Europe (Stockholm)", "AWS", "SE", 18.07, 59.33)),
        "eusouth1" => Some(loc("AWS-MXP", "AWS Europe (Milan)", "AWS", "IT", 9.19, 45.46)),
        "cacentral1" => Some(loc("AWS-YUL", "AWS Canada (Central)", "AWS", "CA", -73.57, 45.50)),
        "saeast1" => Some(loc("AWS-GRU", "AWS South America (Sao Paulo)", "AWS", "BR", -46.63, -23.55)),
        "mecentral1" => Some(loc("AWS-DXB", "AWS Middle East (UAE)", "AWS", "AE", 55.27, 25.20)),
        "mesouth1" => Some(loc("AWS-BAH", "AWS Middle East (Bahrain)", "AWS", "BH", 50.56, 26.07)),
        "ilcentral1" => Some(loc("AWS-TLV", "AWS Israel (Tel Aviv)", "AWS", "IL", 34.78, 32.08)),
        "afsouth1" => Some(loc("AWS-CPT", "AWS Africa (Cape Town)", "AWS", "ZA", 18.42, -33.92)),
        "cnnorth1" => Some(loc("AWS-BJS", "AWS China (Beijing)", "AWS", "CN", 116.40, 39.90)),
        "cnnorthwest1" => Some(loc("AWS-ZHY", "AWS China (Ningxia)", "AWS", "CN", 106.23, 38.49)),

        // --- Google Cloud Platform (GCP) ---
        "asianortheast3" => Some(loc("GCP-ICN", "GCP Seoul (asia-northeast3)", "GCP", "KR", 126.98, 37.57)),
        "asianortheast1" => Some(loc("GCP-NRT", "GCP Tokyo (asia-northeast1)", "GCP", "JP", 139.69, 35.69)),
        "asianortheast2" => Some(loc("GCP-KIX", "GCP Osaka (asia-northeast2)", "GCP", "JP", 135.50, 34.69)),
        "asiasoutheast1" => Some(loc("GCP-SIN", "GCP Singapore (asia-southeast1)", "GCP", "SG", 103.82, 1.35)),
        "asiasoutheast2" => Some(loc("GCP-CGK", "GCP Jakarta (asia-southeast2)", "GCP", "ID", 106.85, -6.21)),
        "asiaeast1" => Some(loc("GCP-TPE", "GCP Taiwan (asia-east1)", "GCP", "TW", 121.56, 25.03)),
        "asiaeast2" => Some(loc("GCP-HKG", "GCP Hong Kong (asia-east2)", "GCP", "HK", 114.17, 22.32)),
        "asiasouth1" => Some(loc("GCP-BOM", "GCP Mumbai (asia-south1)", "GCP", "IN", 72.88, 19.08)),
        "uscentral1" => Some(loc("GCP-USC1", "GCP Iowa (us-central1)", "GCP", "US", -93.62, 41.59)),
        "useast4" => Some(loc("GCP-USE4", "GCP N. Virginia (us-east4)", "GCP", "US", -77.49, 39.04)),
        "europewest1" => Some(loc("GCP-EUW1", "GCP Belgium (europe-west1)", "GCP", "BE", 4.35, 50.85)),
        "europewest2" => Some(loc("GCP-LHR", "GCP London (europe-west2)", "GCP", "GB", -0.13, 51.51)),
        "europewest3" => Some(loc("GCP-FRA", "GCP Frankfurt (europe-west3)", "GCP", "DE", 8.68, 50.11)),
        "europewest4" => Some(loc("GCP-AMS", "GCP Netherlands (europe-west4)", "GCP", "NL", 4.90, 52.37)),
        "europenorth1" => Some(loc("GCP-HEL", "GCP Finland (europe-north1)", "GCP", "FI", 24.94, 60.17)),
        "australiasoutheast1" => Some(loc("GCP-SYD", "GCP Sydney (australia-southeast1)", "GCP", "AU", 151.21, -33.87)),
        "southamericaeast1" => Some(loc("GCP-GRU", "GCP Sao Paulo (southamerica-east1)", "GCP", "BR", -46.63, -23.55)),
        "mewest1" => Some(loc("GCP-TLV", "GCP Tel Aviv (me-west1)", "GCP", "IL", 34.78, 32.08)),

        // --- Oracle Cloud Infrastructure (OCI) ---
        "apseoul1" => Some(loc("OCI-ICN", "OCI Seoul (ap-seoul-1)", "OCI", "KR", 126.98, 37.57)),
        "apchuncheon1" => Some(loc("OCI-YNY", "OCI Chuncheon (ap-chuncheon-1)", "OCI", "KR", 127.73, 37.88)),
        "aptokyo1" => Some(loc("OCI-NRT", "OCI Tokyo (ap-tokyo-1)", "OCI", "JP", 139.69, 35.69)),
        "apsydney1" => Some(loc("OCI-SYD", "OCI Sydney (ap-sydney-1)", "OCI", "AU", 151.21, -33.87)),
        "apsingapore1" => Some(loc("OCI-SIN", "OCI Singapore (ap-singapore-1)", "OCI", "SG", 103.82, 1.35)),
        "usashburn1" => Some(loc("OCI-IAD", "OCI Ashburn (us-ashburn-1)", "OCI", "US", -77.49, 39.04)),
        "usphoenix1" => Some(loc("OCI-PHX", "OCI Phoenix (us-phoenix-1)", "OCI", "US", -112.07, 33.45)),
        "eufrankfurt1" => Some(loc("OCI-FRA", "OCI Frankfurt (eu-frankfurt-1)", "OCI", "DE", 8.68, 50.11)),
        "uklondon1" => Some(loc("OCI-LHR", "OCI London (uk-london-1)", "OCI", "GB", -0.13, 51.51)),
        "sasaopaulo1" => Some(loc("OCI-GRU", "OCI Sao Paulo (sa-saopaulo-1)", "OCI", "BR", -46.63, -23.55)),

        // --- Alibaba Cloud / Tencent Cloud / Huawei Cloud (China & APAC) ---
        "cnbeijing" | "apbeijing" | "cnnorth4" => Some(loc("CN-BJS", "China Cloud (Beijing)", "Alibaba/CN", "CN", 116.40, 39.90)),
        "cnshanghai" | "apshanghai" | "cneast3" => Some(loc("CN-SHA", "China Cloud (Shanghai)", "Alibaba/CN", "CN", 121.47, 31.23)),
        "cnhangzhou" => Some(loc("CN-HGH", "Alibaba Cloud (Hangzhou)", "Alibaba", "CN", 120.15, 30.27)),
        "cnshenzhen" | "cnguangzhou" | "apguangzhou" | "cnsouth1" => Some(loc("CN-SZX", "China Cloud (Shenzhen)", "Alibaba/CN", "CN", 114.06, 22.54)),
        "cnchengdu" => Some(loc("CN-CTU", "Alibaba Cloud (Chengdu)", "Alibaba", "CN", 104.07, 30.67)),
        "cnhongkong" | "aphongkong" => Some(loc("CN-HKG", "China Cloud (Hong Kong)", "Alibaba/CN", "HK", 114.17, 22.32)),

        // --- Yandex Cloud / Russian CSPs ---
        "rucentral1" | "rucentral1a" | "rucentral1b" | "rumoscow" | "runorthwest2" => {
            Some(loc("RU-MOW", "Russia Cloud (Moscow)", "Yandex/RU", "RU", 37.62, 55.75))
        }
        "ruspb" => Some(loc("RU-LED", "Russia Cloud (St. Petersburg)", "Yandex/RU", "RU", 30.34, 59.93)),

        // --- Korean Sovereign CSPs (Naver / NHN / KT) & Air-Gapped On-Prem ---
        "kr1" | "kr2" | "krcentral" | "krpangyo" | "krpyeongchon" => {
            Some(loc("KR-CSP", "Korea Cloud (Seoul/Pangyo)", "Korea CSP", "KR", 127.11, 37.39))
        }
        "onpremkr" | "idcseoul" | "dcseoul" => Some(loc("IDC-KR", "On-Prem IDC (Seoul)", "On-Prem", "KR", 126.98, 37.57)),
        "onpremus" => Some(loc("IDC-US", "On-Prem IDC (US)", "On-Prem", "US", -98.58, 39.83)),
        "onpremeu" => Some(loc("IDC-EU", "On-Prem IDC (Europe)", "On-Prem", "DE", 8.68, 50.11)),
        "onpremcn" => Some(loc("IDC-CN", "On-Prem IDC (China)", "On-Prem", "CN", 116.40, 39.90)),
        "onpremru" => Some(loc("IDC-RU", "On-Prem IDC (Russia)", "On-Prem", "RU", 37.62, 55.75)),
        "onpremjp" => Some(loc("IDC-JP", "On-Prem IDC (Tokyo)", "On-Prem", "JP", 139.69, 35.69)),
        "onprem" | "airgap" | "airgapped" | "local" => Some(loc("ONPREM", "On-Premises / Air-Gapped", "On-Prem", "KR", 126.98, 37.57)),
        _ => None,
    }
}

fn lookup_country_or_city(norm: &str) -> Option<GlobalGeoLocation> {
    match norm {
        // East & Southeast Asia
        "cn" | "chn" | "china" | "beijing" | "shanghai" | "shenzhen" => Some(loc("CN", "China (Beijing)", "Country", "CN", 116.40, 39.90)),
        "kr" | "kor" | "korea" | "southkorea" | "seoul" => Some(loc("KR", "South Korea (Seoul)", "Country", "KR", 126.98, 37.57)),
        "kp" | "prk" | "northkorea" | "pyongyang" => Some(loc("KP", "North Korea (Pyongyang)", "Country", "KP", 125.76, 39.03)),
        "jp" | "jpn" | "japan" | "tokyo" => Some(loc("JP", "Japan (Tokyo)", "Country", "JP", 139.69, 35.69)),
        "tw" | "twn" | "taiwan" | "taipei" => Some(loc("TW", "Taiwan (Taipei)", "Country", "TW", 121.56, 25.03)),
        "hk" | "hkg" | "hongkong" => Some(loc("HK", "Hong Kong", "Country", "HK", 114.17, 22.32)),
        "sg" | "sgp" | "singapore" => Some(loc("SG", "Singapore", "Country", "SG", 103.82, 1.35)),
        "vn" | "vnm" | "vietnam" | "hanoi" => Some(loc("VN", "Vietnam (Hanoi)", "Country", "VN", 105.85, 21.03)),
        "th" | "tha" | "thailand" | "bangkok" => Some(loc("TH", "Thailand (Bangkok)", "Country", "TH", 100.50, 13.76)),
        "id" | "idn" | "indonesia" | "jakarta" => Some(loc("ID", "Indonesia (Jakarta)", "Country", "ID", 106.85, -6.21)),
        "my" | "mys" | "malaysia" | "kualalumpur" => Some(loc("MY", "Malaysia (Kuala Lumpur)", "Country", "MY", 101.69, 3.139)),
        "ph" | "phl" | "philippines" | "manila" => Some(loc("PH", "Philippines (Manila)", "Country", "PH", 120.98, 14.60)),
        // South & Central Asia + Oceania
        "in" | "ind" | "india" | "mumbai" | "delhi" => Some(loc("IN", "India (Mumbai)", "Country", "IN", 72.88, 19.08)),
        "pk" | "pak" | "pakistan" => Some(loc("PK", "Pakistan (Islamabad)", "Country", "PK", 73.05, 33.68)),
        "bd" | "bgd" | "bangladesh" => Some(loc("BD", "Bangladesh (Dhaka)", "Country", "BD", 90.41, 23.81)),
        "kz" | "kaz" | "kazakhstan" => Some(loc("KZ", "Kazakhstan (Astana)", "Country", "KZ", 71.43, 51.17)),
        "au" | "aus" | "australia" | "sydney" => Some(loc("AU", "Australia (Sydney)", "Country", "AU", 151.21, -33.87)),
        "nz" | "nzl" | "newzealand" | "auckland" => Some(loc("NZ", "New Zealand (Auckland)", "Country", "NZ", 174.76, -36.85)),
        // Russia & Eastern Europe
        "ru" | "rus" | "russia" | "moscow" | "saintpetersburg" => Some(loc("RU", "Russia (Moscow)", "Country", "RU", 37.62, 55.75)),
        "ua" | "ukr" | "ukraine" | "kyiv" => Some(loc("UA", "Ukraine (Kyiv)", "Country", "UA", 30.52, 50.45)),
        "by" | "blr" | "belarus" | "minsk" => Some(loc("BY", "Belarus (Minsk)", "Country", "BY", 27.56, 53.90)),
        "pl" | "pol" | "poland" | "warsaw" => Some(loc("PL", "Poland (Warsaw)", "Country", "PL", 21.01, 52.23)),
        "cz" | "cze" | "czechia" | "prague" => Some(loc("CZ", "Czechia (Prague)", "Country", "CZ", 14.44, 50.08)),
        "ro" | "rou" | "romania" | "bucharest" => Some(loc("RO", "Romania (Bucharest)", "Country", "RO", 26.10, 44.43)),
        "bg" | "bgr" | "bulgaria" | "sofia" => Some(loc("BG", "Bulgaria (Sofia)", "Country", "BG", 23.32, 42.70)),
        // Western & Northern Europe
        "de" | "deu" | "germany" | "frankfurt" | "berlin" => Some(loc("DE", "Germany (Frankfurt)", "Country", "DE", 8.68, 50.11)),
        "gb" | "gbr" | "uk" | "unitedkingdom" | "london" => Some(loc("GB", "United Kingdom (London)", "Country", "GB", -0.13, 51.51)),
        "fr" | "fra" | "france" | "paris" => Some(loc("FR", "France (Paris)", "Country", "FR", 2.35, 48.86)),
        "nl" | "nld" | "netherlands" | "amsterdam" => Some(loc("NL", "Netherlands (Amsterdam)", "Country", "NL", 4.90, 52.37)),
        "ie" | "irl" | "ireland" | "dublin" => Some(loc("IE", "Ireland (Dublin)", "Country", "IE", -6.26, 53.35)),
        "be" | "bel" | "belgium" | "brussels" => Some(loc("BE", "Belgium (Brussels)", "Country", "BE", 4.35, 50.85)),
        "ch" | "che" | "switzerland" | "zurich" => Some(loc("CH", "Switzerland (Zurich)", "Country", "CH", 8.54, 47.37)),
        "at" | "aut" | "austria" | "vienna" => Some(loc("AT", "Austria (Vienna)", "Country", "AT", 16.37, 48.21)),
        "it" | "ita" | "italy" | "milan" | "rome" => Some(loc("IT", "Italy (Milan)", "Country", "IT", 9.19, 45.46)),
        "es" | "esp" | "spain" | "madrid" => Some(loc("ES", "Spain (Madrid)", "Country", "ES", -3.70, 40.42)),
        "pt" | "prt" | "portugal" | "lisbon" => Some(loc("PT", "Portugal (Lisbon)", "Country", "PT", -9.14, 38.72)),
        "se" | "swe" | "sweden" | "stockholm" => Some(loc("SE", "Sweden (Stockholm)", "Country", "SE", 18.07, 59.33)),
        "fi" | "fin" | "finland" | "helsinki" => Some(loc("FI", "Finland (Helsinki)", "Country", "FI", 24.94, 60.17)),
        "no" | "nor" | "norway" | "oslo" => Some(loc("NO", "Norway (Oslo)", "Country", "NO", 10.75, 59.91)),
        "dk" | "dnk" | "denmark" | "copenhagen" => Some(loc("DK", "Denmark (Copenhagen)", "Country", "DK", 12.57, 55.68)),
        // Middle East & Africa
        "ir" | "irn" | "iran" | "tehran" => Some(loc("IR", "Iran (Tehran)", "Country", "IR", 51.39, 35.69)),
        "tr" | "tur" | "turkey" | "turkiye" | "istanbul" => Some(loc("TR", "Turkey (Istanbul)", "Country", "TR", 28.98, 41.01)),
        "il" | "isr" | "israel" | "telaviv" => Some(loc("IL", "Israel (Tel Aviv)", "Country", "IL", 34.78, 32.08)),
        "ae" | "are" | "uae" | "dubai" => Some(loc("AE", "UAE (Dubai)", "Country", "AE", 55.27, 25.20)),
        "sa" | "sau" | "saudiarabia" | "riyadh" => Some(loc("SA", "Saudi Arabia (Riyadh)", "Country", "SA", 46.68, 24.71)),
        "qa" | "qat" | "qatar" | "doha" => Some(loc("QA", "Qatar (Doha)", "Country", "QA", 51.53, 25.29)),
        "eg" | "egy" | "egypt" | "cairo" => Some(loc("EG", "Egypt (Cairo)", "Country", "EG", 31.24, 30.04)),
        "za" | "zaf" | "southafrica" | "johannesburg" => Some(loc("ZA", "South Africa (Johannesburg)", "Country", "ZA", 28.05, -26.20)),
        "ng" | "nga" | "nigeria" | "lagos" => Some(loc("NG", "Nigeria (Lagos)", "Country", "NG", 3.38, 6.52)),
        "ke" | "ken" | "kenya" | "nairobi" => Some(loc("KE", "Kenya (Nairobi)", "Country", "KE", 36.82, -1.29)),
        // Americas
        "us" | "usa" | "unitedstates" | "america" => Some(loc("US", "United States", "Country", "US", -98.58, 39.83)),
        "ca" | "can" | "canada" | "toronto" => Some(loc("CA", "Canada (Toronto)", "Country", "CA", -79.38, 43.65)),
        "mx" | "mex" | "mexico" | "mexicocity" => Some(loc("MX", "Mexico (Mexico City)", "Country", "MX", -99.13, 19.43)),
        "br" | "bra" | "brazil" | "saopaulo" => Some(loc("BR", "Brazil (Sao Paulo)", "Country", "BR", -46.63, -23.55)),
        "ar" | "arg" | "argentina" | "buenosaires" => Some(loc("AR", "Argentina (Buenos Aires)", "Country", "AR", -58.38, -34.60)),
        "cl" | "chl" | "chile" | "santiago" => Some(loc("CL", "Chile (Santiago)", "Country", "CL", -70.67, -33.45)),
        "co" | "col" | "colombia" | "bogota" => Some(loc("CO", "Colombia (Bogota)", "Country", "CO", -74.07, 4.71)),
        "pe" | "per" | "peru" | "lima" => Some(loc("PE", "Peru (Lima)", "Country", "PE", -77.04, -12.05)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_azure_aws_gcp_oci_china_russia_and_onprem_regions() {
        let az = resolve_csp_or_country_geo("koreacentral");
        assert_eq!(az.provider, "Azure");
        assert_eq!(az.country_code, "KR");

        let aws = resolve_csp_or_country_geo("ap-northeast-2");
        assert_eq!(aws.provider, "AWS");
        assert_eq!(aws.country_code, "KR");

        let gcp = resolve_csp_or_country_geo("asia-northeast3");
        assert_eq!(gcp.provider, "GCP");
        assert_eq!(gcp.country_code, "KR");

        let oci = resolve_csp_or_country_geo("eu-frankfurt-1");
        assert_eq!(oci.provider, "OCI");
        assert_eq!(oci.country_code, "DE");

        let ali = resolve_csp_or_country_geo("cn-beijing");
        assert_eq!(ali.country_code, "CN");
        assert!((ali.lon - 116.40).abs() < 0.2);

        let yandex = resolve_csp_or_country_geo("ru-central1");
        assert_eq!(yandex.country_code, "RU");
        assert!((yandex.lon - 37.62).abs() < 0.2);

        let onprem = resolve_csp_or_country_geo("onprem-kr");
        assert_eq!(onprem.provider, "On-Prem");
        assert_eq!(onprem.country_code, "KR");
    }

    #[test]
    fn resolves_iso_country_codes_english_and_korean_names_including_cn_ru_kp_ir() {
        let cn = resolve_csp_or_country_geo("CN");
        assert_eq!(cn.country_code, "CN");
        assert_eq!(resolve_csp_or_country_geo("중국").country_code, "CN");

        let ru = resolve_csp_or_country_geo("Russia");
        assert_eq!(ru.country_code, "RU");
        assert_eq!(resolve_csp_or_country_geo("러시아").country_code, "RU");

        assert_eq!(resolve_csp_or_country_geo("KP").country_code, "KP");
        assert_eq!(resolve_csp_or_country_geo("북한").country_code, "KP");
        assert_eq!(resolve_csp_or_country_geo("IR").country_code, "IR");
        assert_eq!(resolve_csp_or_country_geo("이란").country_code, "IR");
        assert_eq!(resolve_csp_or_country_geo("aws:CN").provider, "AWS");
        assert_eq!(resolve_csp_or_country_geo("aws:CN").country_code, "CN");
    }
}
