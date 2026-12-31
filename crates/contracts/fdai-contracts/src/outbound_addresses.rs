// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The addresses outside Azure's private network that a running installation needs.
//!
//! The Console and Core test them and tell a person when a firewall blocks one. The Lifecycle Hub
//! lists the public ones for the firewall owner before the installation. Both read this list, so an
//! address that the product starts to use cannot be missing on one side.

use crate::runtime_settings;

/// When an installation uses an address.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UsedWhen {
    Always,
    /// The public lists of known vulnerabilities are read, which is the default.
    PublicFeeds,
    /// The list for packages and images is downloaded, which is the default.
    PackageList,
    /// One of these settings has a value.
    AnySet(&'static [&'static str]),
    /// The address is the value of one of these settings.
    AddressSet,
    /// The service runs in Azure Container Apps, whose identity service signs in over addresses of
    /// its region. `host` holds `{region}`.
    ContainerApps,
}

/// The default domain of the environment, set by Azure Container Apps: `<name>.<region>.azurecontainerapps.io`.
const ENVIRONMENT_DOMAIN: &str = "CONTAINER_APP_ENV_DNS_SUFFIX";
const REGION: &str = "{region}";

#[derive(Debug)]
pub struct OutboundAddress {
    pub id: &'static str,
    /// The service that calls the address, and so the one that tests it.
    pub service: &'static str,
    /// Empty when only a setting names the host.
    pub host: &'static str,
    /// Settings that hold the address. The first one with a value wins over `host`.
    pub address_settings: &'static [&'static str],
    pub used_when: UsedWhen,
    pub name_ko: &'static str,
    pub name_en: &'static str,
    /// What stops working while the address cannot be reached.
    pub effect_ko: &'static str,
    pub effect_en: &'static str,
}

pub const CONSOLE: &str = "console-web";
pub const CORE: &str = "core-control-plane";

pub const OUTBOUND_ADDRESSES: &[OutboundAddress] = &[
    OutboundAddress {
        id: "entra-sign-in",
        service: CONSOLE,
        host: "login.microsoftonline.com",
        address_settings: &["AZURE_AUTHORITY_HOST"],
        used_when: UsedWhen::Always,
        name_ko: "로그인과 Azure 인증",
        name_en: "Sign-in and Azure authentication",
        effect_ko: "새로 로그인할 수 없고, Azure 정보를 새로 읽지 못합니다.",
        effect_en: "Nobody can sign in again, and nothing new is read from Azure.",
    },
    OutboundAddress {
        id: "azure-identity",
        service: CORE,
        host: "{region}.login.microsoft.com",
        address_settings: &[],
        used_when: UsedWhen::ContainerApps,
        name_ko: "관리 ID 로그인",
        name_en: "Sign-in of the managed identity",
        effect_ko: "FDAI가 Azure에 로그인하지 못해 자원을 읽거나 바꾸지 못합니다.",
        effect_en: "FDAI cannot sign in to Azure, so it neither reads nor changes resources.",
    },
    OutboundAddress {
        id: "azure-identity-service",
        service: CORE,
        host: "control-{region}.identity.azure.net",
        address_settings: &[],
        used_when: UsedWhen::ContainerApps,
        name_ko: "관리 ID 서비스",
        name_en: "Managed identity service",
        effect_ko: "FDAI가 Azure에 로그인하지 못해 자원을 읽거나 바꾸지 못합니다.",
        effect_en: "FDAI cannot sign in to Azure, so it neither reads nor changes resources.",
    },
    OutboundAddress {
        id: "azure-resources",
        service: CORE,
        host: "management.azure.com",
        address_settings: &["FDAI_AZURE_ARM_BASE_URL"],
        used_when: UsedWhen::Always,
        name_ko: "Azure 자원 수집과 조치",
        name_en: "Reading and changing Azure resources",
        effect_ko: "자원 목록과 상태가 갱신되지 않고, 승인한 조치를 실행하지 못합니다.",
        effect_en: "The resource list is not updated, and approved changes cannot be made.",
    },
    OutboundAddress {
        id: "azure-people",
        service: CONSOLE,
        host: "graph.microsoft.com",
        address_settings: &["FDAI_GRAPH_BASE_URL"],
        used_when: UsedWhen::Always,
        name_ko: "사람과 그룹 정보, 승인 메일",
        name_en: "People, groups and approval mail",
        effect_ko: "이름과 그룹, 로그인 기록을 읽지 못하고 승인 메일을 보내지 못합니다.",
        effect_en: "Names, groups and sign-in records cannot be read, and approval mail is not sent.",
    },
    OutboundAddress {
        id: "azure-logs",
        service: CORE,
        host: "api.loganalytics.io",
        address_settings: &["FDAI_LOG_ANALYTICS_BASE_URL"],
        used_when: UsedWhen::AnySet(&[
            "FDAI_MONITOR_WORKSPACE_ID",
            "FDAI_MONITOR_WORKSPACE_IDS",
            "FDAI_LOG_ANALYTICS_WORKSPACE_ID",
        ]),
        name_ko: "Azure 로그 조회",
        name_en: "Reading Azure logs",
        effect_ko: "로그로 찾는 이상 징후와 원인 분석이 멈춥니다.",
        effect_en: "Problems that only logs show are not found, and root causes lack log evidence.",
    },
    OutboundAddress {
        id: "ai-model",
        service: CONSOLE,
        host: "",
        address_settings: &["AZURE_OPENAI_ENDPOINT", "FDAI_LLM_ENDPOINT"],
        used_when: UsedWhen::AddressSet,
        name_ko: "AI 모델",
        name_en: "AI model",
        effect_ko: "AI 채팅과 AI가 쓰는 설명이 나오지 않습니다.",
        effect_en: "The AI chat and explanations written by AI do not work.",
    },
    OutboundAddress {
        id: "secret-store",
        service: CONSOLE,
        host: "",
        address_settings: &["FDAI_SETTINGS_KEY_VAULT_URI"],
        used_when: UsedWhen::AddressSet,
        name_ko: "비밀값 저장소",
        name_en: "Secret store",
        effect_ko: "설정 화면에서 비밀값을 저장하거나 바꾼 값을 읽지 못합니다.",
        effect_en: "Secrets cannot be saved in the settings, and changed ones are not read.",
    },
    OutboundAddress {
        id: "exploited-vulnerabilities",
        service: CONSOLE,
        host: "www.cisa.gov",
        address_settings: &[],
        used_when: UsedWhen::PublicFeeds,
        name_ko: "악용 중인 취약점 목록",
        name_en: "List of exploited vulnerabilities",
        effect_ko: "새로 악용되기 시작한 취약점이 목록에 나타나지 않습니다.",
        effect_en: "Newly exploited vulnerabilities do not appear in the list.",
    },
    OutboundAddress {
        id: "microsoft-vulnerabilities",
        service: CONSOLE,
        host: "api.msrc.microsoft.com",
        address_settings: &[],
        used_when: UsedWhen::PublicFeeds,
        name_ko: "Microsoft 보안 업데이트 목록",
        name_en: "Microsoft security updates",
        effect_ko: "새 Microsoft 보안 업데이트가 목록에 나타나지 않습니다.",
        effect_en: "New Microsoft security updates do not appear in the list.",
    },
    OutboundAddress {
        id: "gpu-vulnerabilities",
        service: CONSOLE,
        host: "services.nvd.nist.gov",
        address_settings: &[],
        used_when: UsedWhen::PublicFeeds,
        name_ko: "GPU 드라이버 취약점 목록",
        name_en: "GPU driver vulnerabilities",
        effect_ko: "새 GPU 드라이버 취약점이 목록에 나타나지 않습니다.",
        effect_en: "New GPU driver vulnerabilities do not appear in the list.",
    },
    OutboundAddress {
        id: "package-vulnerabilities",
        service: CONSOLE,
        host: "osv-vulnerabilities.storage.googleapis.com",
        address_settings: &[],
        used_when: UsedWhen::PackageList,
        name_ko: "패키지와 이미지 취약점 목록",
        name_en: "Vulnerabilities of packages and images",
        effect_ko: "코드 저장소와 컨테이너 이미지에서 새로 알려진 취약점을 찾지 못합니다.",
        effect_en: "Newly known vulnerabilities in code and container images are not found.",
    },
    OutboundAddress {
        id: "azure-prices",
        service: CORE,
        host: "prices.azure.com",
        address_settings: &[],
        used_when: UsedWhen::Always,
        name_ko: "Azure 가격표",
        name_en: "Azure price list",
        effect_ko: "변경과 Defender 요금제의 예상 비용을 계산하지 못합니다.",
        effect_en: "The expected cost of changes and of Defender plans cannot be calculated.",
    },
    OutboundAddress {
        id: "slack",
        service: CORE,
        host: "slack.com",
        address_settings: &[],
        used_when: UsedWhen::AnySet(&["FDAI_SLACK_BOT_TOKEN"]),
        name_ko: "Slack 연결",
        name_en: "Slack connection",
        effect_ko: "Slack으로 보내는 알림과 승인 요청이 가지 않습니다.",
        effect_en: "Alerts and approval requests do not reach Slack.",
    },
    OutboundAddress {
        id: "slack-alerts",
        service: CORE,
        host: "",
        address_settings: &["FDAI_SLACK_OPS_WEBHOOK_URL", "FDAI_SLACK_WEBHOOK_URL"],
        used_when: UsedWhen::AddressSet,
        name_ko: "Slack 알림",
        name_en: "Slack alerts",
        effect_ko: "Slack 채널로 알림이 가지 않습니다.",
        effect_en: "Alerts do not reach the Slack channel.",
    },
    OutboundAddress {
        id: "teams-alerts",
        service: CORE,
        host: "",
        address_settings: &["FDAI_TEAMS_OPS_ENDPOINT", "FDAI_TEAMS_WEBHOOK_URL"],
        used_when: UsedWhen::AddressSet,
        name_ko: "Teams 알림",
        name_en: "Teams alerts",
        effect_ko: "Teams 채널로 알림이 가지 않습니다.",
        effect_en: "Alerts do not reach the Teams channel.",
    },
    OutboundAddress {
        id: "telegram-alerts",
        service: CORE,
        host: "api.telegram.org",
        address_settings: &[],
        used_when: UsedWhen::AnySet(&["FDAI_TELEGRAM_BOT_TOKEN"]),
        name_ko: "Telegram 알림",
        name_en: "Telegram alerts",
        effect_ko: "Telegram으로 알림이 가지 않습니다.",
        effect_en: "Alerts do not reach Telegram.",
    },
    OutboundAddress {
        id: "webhook-alerts",
        service: CORE,
        host: "",
        address_settings: &["FDAI_ALERT_WEBHOOK_URL"],
        used_when: UsedWhen::AddressSet,
        name_ko: "웹훅 알림",
        name_en: "Webhook alerts",
        effect_ko: "연결해 둔 외부 시스템으로 알림이 가지 않습니다.",
        effect_en: "Alerts do not reach the connected system.",
    },
    OutboundAddress {
        id: "mail-alerts",
        service: CORE,
        host: "",
        address_settings: &["FDAI_MAIL_LOGIC_APP_URL", "FDAI_ACS_EMAIL_ENDPOINT", "FDAI_EMAIL_WEBHOOK_URL"],
        used_when: UsedWhen::AddressSet,
        name_ko: "메일 알림",
        name_en: "Mail alerts",
        effect_ko: "알림 메일을 보내지 못합니다.",
        effect_en: "Alert mail is not sent.",
    },
];

/// Settings that stop every download of public vulnerability data.
const DOWNLOADS_OFF: [&str; 2] = ["FDAI_AIRGAPPED_MODE", "FDAI_DISABLE_PUBLIC_THREAT_FEEDS"];

/// Whether the installation forbids downloads of public vulnerability data, also those that a person starts.
#[must_use]
pub fn public_downloads_off() -> bool {
    DOWNLOADS_OFF.iter().any(|name| {
        runtime_settings::var(name)
            .is_ok_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
    })
}

/// Host and port of an address setting. Path and query stay out, because a webhook address holds
/// its secret there.
#[must_use]
pub fn host_and_port(address: &str) -> Option<(String, u16)> {
    let address = address.trim();
    let rest = match address.split_once("://") {
        Some((scheme, rest)) if scheme.eq_ignore_ascii_case("https") => rest,
        Some(_) => return None,
        None => address,
    };
    let authority = rest.split(['/', '?', '#']).next()?.rsplit('@').next()?;
    let (host, port) = match authority.rsplit_once(':') {
        Some((host, port)) => (host, port.parse().ok()?),
        None => (authority, 443),
    };
    let valid = !host.is_empty()
        && host.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-'));
    valid.then(|| (host.to_ascii_lowercase(), port))
}

/// The region in the default domain of a Container Apps environment. Newer ones add a number, as in
/// `koreacentral-01`.
fn region_of(domain: &str) -> Option<String> {
    let region = domain.trim().trim_end_matches('.').strip_suffix(".azurecontainerapps.io")?.rsplit('.').next()?;
    let region = region.split('-').next()?;
    let valid = !region.is_empty() && region.bytes().all(|b| b.is_ascii_alphanumeric());
    valid.then(|| region.to_ascii_lowercase())
}

impl OutboundAddress {
    /// What a firewall has to allow for `host`. An address of a region stands for its whole domain,
    /// because Azure moves a sign-in between addresses there.
    #[must_use]
    pub fn firewall_name(&self, host: &str) -> String {
        match self.host.split_once(REGION).and_then(|_| host.split_once('.')) {
            Some((_, domain)) => format!("*.{domain}"),
            None => host.to_string(),
        }
    }

    /// The host and port that this process has to reach, or `None` while the function is not used.
    #[must_use]
    pub fn target(&self) -> Option<(String, u16)> {
        self.target_with(|name| {
            runtime_settings::var(name).ok().filter(|value| !value.trim().is_empty())
        })
    }

    fn target_with(&self, setting: impl Fn(&str) -> Option<String>) -> Option<(String, u16)> {
        let is_on = |name: &str| {
            setting(name).is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
        };
        let is_off = |name: &str| {
            setting(name).is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "false"))
        };
        let used = match self.used_when {
            UsedWhen::Always | UsedWhen::AddressSet | UsedWhen::ContainerApps => true,
            UsedWhen::PublicFeeds => !is_off("FDAI_LIVE_CVE_FEED_SYNC") && !DOWNLOADS_OFF.iter().any(|name| is_on(name)),
            UsedWhen::PackageList => !is_off("FDAI_OSV_REFRESH") && !DOWNLOADS_OFF.iter().any(|name| is_on(name)),
            UsedWhen::AnySet(names) => names.iter().any(|name| setting(name).is_some()),
        };
        if !used {
            return None;
        }
        if self.used_when == UsedWhen::ContainerApps {
            return Some((self.host.replace(REGION, &region_of(&setting(ENVIRONMENT_DOMAIN)?)?), 443));
        }
        self.address_settings
            .iter()
            .find_map(|name| host_and_port(&setting(name)?))
            .or_else(|| (!self.host.is_empty()).then(|| (self.host.to_string(), 443)))
    }
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;

    fn address(id: &str) -> &'static OutboundAddress {
        OUTBOUND_ADDRESSES.iter().find(|a| a.id == id).expect("address")
    }

    #[test]
    fn every_address_is_named_once_and_can_be_found() {
        for a in OUTBOUND_ADDRESSES {
            assert_eq!(OUTBOUND_ADDRESSES.iter().filter(|b| b.id == a.id).count(), 1, "{}", a.id);
            assert_eq!(a.host.is_empty(), a.used_when == UsedWhen::AddressSet, "{}", a.id);
            for name in a.address_settings {
                assert!(runtime_settings::catalog().get(name).is_some(), "{name}");
            }
        }
    }

    #[test]
    fn a_webhook_address_gives_only_its_host() {
        assert_eq!(
            host_and_port("https://Prod-1.logic.azure.com:443/workflows/x?sig=secret"),
            Some((String::from("prod-1.logic.azure.com"), 443))
        );
        assert_eq!(host_and_port("https://user:pw@example.com:8443"), Some((String::from("example.com"), 8443)));
        assert_eq!(host_and_port("login.microsoftonline.us"), Some((String::from("login.microsoftonline.us"), 443)));
        for bad in ["", "http://example.com", "https://", "https://a b/", "https://example.com:x"] {
            assert_eq!(host_and_port(bad), None, "{bad}");
        }
    }

    #[test]
    fn the_sign_in_addresses_follow_the_region_of_the_environment() {
        let target = |id: &str, domain: &'static str| {
            address(id).target_with(|name| (name == ENVIRONMENT_DOMAIN).then(|| String::from(domain))).map(|(host, _)| host)
        };
        let login = |domain| target("azure-identity", domain);
        assert_eq!(login("calm-sea-1a2b.koreacentral.azurecontainerapps.io").as_deref(), Some("koreacentral.login.microsoft.com"));
        assert_eq!(login("calm-sea-1a2b.eastus2-01.azurecontainerapps.io").as_deref(), Some("eastus2.login.microsoft.com"));
        assert_eq!(login("apps.example.com"), None);
        assert_eq!(login(".azurecontainerapps.io"), None);
        assert_eq!(address("azure-identity").target_with(|_| None), None);
        let service = target("azure-identity-service", "x.eastus2.azurecontainerapps.io").expect("host");
        assert_eq!(service, "control-eastus2.identity.azure.net");
        assert_eq!(address("azure-identity-service").firewall_name(&service), "*.identity.azure.net");
        assert_eq!(address("azure-identity").firewall_name("eastus2.login.microsoft.com"), "*.login.microsoft.com");
        assert_eq!(address("azure-resources").firewall_name("management.azure.com"), "management.azure.com");
    }

    #[test]
    fn an_address_that_the_installation_does_not_use_is_not_tested() {
        let none = |_: &str| None;
        assert_eq!(address("ai-model").target_with(none), None);
        assert_eq!(address("azure-logs").target_with(none), None);
        assert!(address("azure-resources").target_with(none).is_some());
        assert!(address("exploited-vulnerabilities").target_with(none).is_some());

        let set = |name: &str| match name {
            "FDAI_AIRGAPPED_MODE" => Some(String::from("true")),
            "FDAI_LLM_ENDPOINT" => Some(String::from("https://model.example.com/openai")),
            "FDAI_MONITOR_WORKSPACE_ID" => Some(String::from("workspace")),
            _ => None,
        };
        assert_eq!(address("exploited-vulnerabilities").target_with(set), None);
        assert_eq!(address("package-vulnerabilities").target_with(set), None);
        let own_switch = |name: &str| (name == "FDAI_OSV_REFRESH").then(|| String::from("false"));
        assert_eq!(address("package-vulnerabilities").target_with(own_switch), None);
        assert!(address("exploited-vulnerabilities").target_with(own_switch).is_some());
        assert_eq!(address("ai-model").target_with(set), Some((String::from("model.example.com"), 443)));
        assert_eq!(address("azure-logs").target_with(set), Some((String::from("api.loganalytics.io"), 443)));
    }
}
