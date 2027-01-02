// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Every address outside the private network that FDAI can call, for one firewall request.
//!
//! A firewall change can take days, so a person asks for everything at once before the installation.
//! [`FEATURES`] are the addresses that only a chosen feature needs. [`REQUIRED_HOSTS`] are the ones
//! that every installation needs. [`NOT_CALLED`] explains the hosts that stand in the code and are
//! never called. `cargo run -p fdai-xtask -- pre-push` compares the three lists with the code and
//! the settings, so a new address cannot be forgotten.

/// A text in Korean and English.
pub type Text = (&'static str, &'static str);

const NONE: Text = ("", "");
const HTTPS: &str = "TCP 443";

/// Something that a person can switch on, with the addresses that it needs.
#[derive(Clone, Copy, Debug)]
pub struct FirewallFeature {
    pub id: &'static str,
    /// Heading under which the installer shows it: one of [`GROUPS`].
    pub group: &'static str,
    pub name: Text,
    pub purpose: Text,
    /// Host names. `*.` stands for every name below the domain.
    pub hosts: &'static [&'static str],
    pub ports: &'static str,
    /// On without a decision of the operator.
    pub default_on: bool,
    /// The exact host is one that the customer chooses, so a request names it later.
    pub own_address: Text,
    /// How to do without the opening.
    pub alternative: Text,
    /// Whether the service has to reach the Console from outside.
    pub inbound: Text,
    /// Settings whose value is an address of this feature.
    pub settings: &'static [&'static str],
}

const BASE: FirewallFeature = FirewallFeature {
    id: "",
    group: "",
    name: NONE,
    purpose: NONE,
    hosts: &[],
    ports: HTTPS,
    default_on: false,
    own_address: NONE,
    alternative: NONE,
    inbound: NONE,
    settings: &[],
};

pub const GROUPS: &[(&str, Text)] = &[
    ("information", ("공개 정보", "Public information")),
    ("messages", ("알림과 대화", "Alerts and chat")),
    ("mail", ("메일", "Mail")),
    ("code", ("코드 저장소", "Code repositories")),
    ("documents", ("회사 문서", "Company documents")),
    ("ai", ("AI", "AI")),
    ("azure", ("Azure 추가 자료", "More Azure data")),
    ("security", ("외부 보안 정보", "External security information")),
];

pub const FEATURES: &[FirewallFeature] = &[
    FirewallFeature {
        id: "vulnerability-lists",
        group: "information",
        name: ("취약점 목록", "Vulnerability lists"),
        purpose: ("새로 공개된 취약점 조회", "Read newly published vulnerabilities"),
        hosts: &[
            "www.cisa.gov",
            "api.msrc.microsoft.com",
            "services.nvd.nist.gov",
            "osv-vulnerabilities.storage.googleapis.com",
        ],
        default_on: true,
        alternative: (
            "막혀 있어도 설치와 다른 기능은 동작하고, 새 취약점만 나타나지 않습니다. 콘솔 버전이 지원하면 Lifecycle Hub가 서명된 취약점 목록을 대신 넣을 수 있고, 그때는 열지 않아도 됩니다.",
            "While it is closed, everything else works and only new vulnerabilities do not appear. When the Console version supports it, the Lifecycle Hub brings the lists as a signed package, and this stays closed.",
        ),
        ..BASE
    },
    FirewallFeature {
        id: "azure-prices",
        group: "information",
        name: ("Azure 가격표", "Azure prices"),
        purpose: ("예상 비용 계산에 쓰는 정가 조회", "Read list prices for cost estimates"),
        hosts: &["prices.azure.com"],
        default_on: true,
        alternative: (
            "막혀 있으면 예상 비용만 계산하지 못합니다.",
            "While it is closed, only cost estimates are missing.",
        ),
        ..BASE
    },
    FirewallFeature {
        id: "slack",
        group: "messages",
        name: ("Slack", "Slack"),
        purpose: ("알림, 승인 요청, Slack에서 질문하기", "Alerts, approval requests and questions from Slack"),
        hosts: &["slack.com", "hooks.slack.com", "wss-primary.slack.com", "wss-backup.slack.com"],
        inbound: (
            "소켓 모드(Socket Mode)로 연결하면 FDAI가 Slack으로 나가기만 하므로, 외부에서 콘솔로 들어오는 연결을 열지 않습니다. 비공개 네트워크에서는 이 방식을 고르세요. HTTPS 이벤트 방식은 공개된 콘솔 주소가 있어야 합니다.",
            "With Socket Mode, FDAI only connects out to Slack, so nothing from outside has to reach the Console. Choose it on a private network. The HTTPS event mode needs a public Console address.",
        ),
        settings: &["FDAI_SLACK_OPS_WEBHOOK_URL", "FDAI_SLACK_WEBHOOK_URL"],
        ..BASE
    },
    FirewallFeature {
        id: "teams",
        group: "messages",
        name: ("Microsoft Teams", "Microsoft Teams"),
        purpose: ("Teams 채널로 알림 전송", "Send alerts to a Teams channel"),
        hosts: &["*.api.powerplatform.com", "*.logic.azure.com"],
        own_address: (
            "정확한 주소는 Teams에서 워크플로를 만들 때 정해집니다.",
            "Teams sets the exact address when you create the workflow.",
        ),
        inbound: (
            "Teams가 콘솔로 들어오지 않습니다. Teams 안의 FDAI 탭은 사용자 PC의 화면에서 열리므로 사용자 PC에서 콘솔로 가는 연결만 있으면 됩니다.",
            "Teams does not connect to the Console. The FDAI tab in Teams opens on the computer of the user, so the connection from user computers to the Console is enough.",
        ),
        settings: &["FDAI_TEAMS_OPS_ENDPOINT", "FDAI_TEAMS_WEBHOOK_URL"],
        ..BASE
    },
    FirewallFeature {
        id: "telegram",
        group: "messages",
        name: ("텔레그램", "Telegram"),
        purpose: ("알림과 텔레그램에서 질문하기", "Alerts and questions from Telegram"),
        hosts: &["api.telegram.org"],
        inbound: (
            "FDAI가 새 메시지를 가져오는 방식이라, 외부에서 들어오는 연결은 필요 없습니다.",
            "FDAI fetches new messages itself, so no connection from outside is needed.",
        ),
        ..BASE
    },
    FirewallFeature {
        id: "pagerduty",
        group: "messages",
        name: ("PagerDuty", "PagerDuty"),
        purpose: ("알림을 PagerDuty로 보내고 처리 상태 맞추기", "Send alerts to PagerDuty and keep their state the same"),
        hosts: &["events.pagerduty.com", "api.pagerduty.com", "events.eu.pagerduty.com", "api.eu.pagerduty.com"],
        own_address: (
            "미국 지역 계정은 앞의 두 주소만, 유럽 지역 계정은 eu가 들어간 두 주소만 있으면 됩니다.",
            "An account in the United States needs only the first two addresses, one in Europe only the two with eu.",
        ),
        inbound: (
            "FDAI가 PagerDuty의 상태를 직접 읽으므로, 외부에서 들어오는 연결은 필요 없습니다.",
            "FDAI reads the state at PagerDuty itself, so no connection from outside is needed.",
        ),
        ..BASE
    },
    FirewallFeature {
        id: "servicenow",
        group: "messages",
        name: ("ServiceNow", "ServiceNow"),
        purpose: ("알림마다 ServiceNow 인시던트 만들고 처리 상태 맞추기", "Create a ServiceNow incident for an alert and keep their state the same"),
        hosts: &["*.service-now.com"],
        own_address: (
            "회사의 ServiceNow 주소 하나만 있으면 됩니다. 예: 회사이름.service-now.com",
            "Only the ServiceNow address of your company is needed, such as company.service-now.com.",
        ),
        inbound: (
            "FDAI가 ServiceNow의 상태를 직접 읽으므로, 외부에서 들어오는 연결은 필요 없습니다.",
            "FDAI reads the state at ServiceNow itself, so no connection from outside is needed.",
        ),
        settings: &["FDAI_ALERT_SERVICENOW_URL"],
        ..BASE
    },
    FirewallFeature {
        id: "own-webhook",
        group: "messages",
        name: ("직접 만든 웹훅", "Your own webhook"),
        purpose: ("사내 시스템으로 알림 전송", "Send alerts to a system of your company"),
        own_address: (
            "받을 시스템의 주소를 적어 요청하세요.",
            "Name the address of the receiving system in the request.",
        ),
        settings: &["FDAI_ALERT_WEBHOOK_URL", "FDAI_EMAIL_WEBHOOK_URL"],
        ..BASE
    },
    FirewallFeature {
        id: "mail-logic-app",
        group: "mail",
        name: ("알림 메일 (Logic App)", "Alert mail (Logic App)"),
        purpose: ("설치할 때 만드는 Logic App으로 알림 메일 전송", "Send alert mail through the Logic App of the installation"),
        hosts: &["*.logic.azure.com"],
        alternative: (
            "Microsoft Graph로 보내면 기본으로 여는 주소만 쓰므로 추가로 열 주소가 없습니다.",
            "Mail through Microsoft Graph uses an address that is open anyway, so it needs no further opening.",
        ),
        ..BASE
    },
    FirewallFeature {
        id: "mail-communication-services",
        group: "mail",
        name: ("Azure Communication Services 메일", "Azure Communication Services mail"),
        purpose: ("Azure Communication Services로 메일 전송", "Send mail through Azure Communication Services"),
        hosts: &["*.communication.azure.com"],
        alternative: (
            "Microsoft Graph로 보내면 추가로 열 주소가 없습니다.",
            "Mail through Microsoft Graph needs no further opening.",
        ),
        settings: &["FDAI_ACS_EMAIL_ENDPOINT"],
        ..BASE
    },
    FirewallFeature {
        id: "mail-smtp",
        group: "mail",
        name: ("회사 메일 서버 (SMTP)", "Company mail server (SMTP)"),
        purpose: ("회사 메일 서버로 메일 전송", "Send mail through the mail server of the company"),
        ports: "TCP 587",
        own_address: (
            "메일 서버 주소를 적어 요청하세요. 587이 아닌 포트를 쓰면 포트도 바꾸세요.",
            "Name the address of the mail server in the request, and the port when it is not 587.",
        ),
        settings: &["FDAI_SMTP_HOST"],
        ..BASE
    },
    FirewallFeature {
        id: "code-github",
        group: "code",
        name: ("GitHub", "GitHub"),
        purpose: ("연결한 저장소의 문서와 코드 읽기", "Read documents and code of connected repositories"),
        hosts: &["api.github.com", "codeload.github.com"],
        own_address: (
            "사내 GitHub 서버를 쓰면 그 주소로 바꿔 요청하세요.",
            "With a GitHub server of your company, name its address instead.",
        ),
        settings: &["FDAI_REPOSITORY_GITHUB_API"],
        ..BASE
    },
    FirewallFeature {
        id: "code-gitlab",
        group: "code",
        name: ("GitLab", "GitLab"),
        purpose: ("연결한 저장소의 문서와 코드 읽기", "Read documents and code of connected repositories"),
        hosts: &["gitlab.com"],
        own_address: (
            "사내 GitLab 서버를 쓰면 그 주소로 바꿔 요청하세요.",
            "With a GitLab server of your company, name its address instead.",
        ),
        settings: &["FDAI_REPOSITORY_GITLAB_API"],
        ..BASE
    },
    FirewallFeature {
        id: "code-azure-devops",
        group: "code",
        name: ("Azure DevOps", "Azure DevOps"),
        purpose: ("연결한 저장소의 문서와 코드 읽기", "Read documents and code of connected repositories"),
        hosts: &["dev.azure.com"],
        ..BASE
    },
    FirewallFeature {
        id: "ai-models",
        group: "ai",
        name: ("다른 AI 계정 연결", "Another AI account"),
        purpose: ("공용 주소를 쓰는 Azure OpenAI 또는 AI Foundry 계정으로 AI 채팅", "AI chat with an Azure OpenAI or AI Foundry account that has a public address"),
        hosts: &["*.openai.azure.com", "*.services.ai.azure.com", "*.cognitiveservices.azure.com"],
        alternative: (
            "비공개 설치에서 새로 만드는 계정은 Private Endpoint를 쓰므로 열지 않아도 됩니다. 이미 있는 다른 계정을 연결할 때만 고르세요.",
            "The account that a private installation creates uses a private endpoint and needs no opening. Choose this only to connect another account.",
        ),
        settings: &[
            "AZURE_OPENAI_ENDPOINT",
            "FDAI_LLM_ENDPOINT",
            "FDAI_DELIBERATION_FRONTIER_ENDPOINT",
            "FDAI_DELIBERATION_CRITIC_ENDPOINT",
        ],
        ..BASE
    },
    FirewallFeature {
        id: "documents-notion",
        group: "documents",
        name: ("Notion 문서", "Notion documents"),
        purpose: ("FDAI와 공유한 Notion 페이지를 읽어 AI 채팅의 근거로 사용", "Read the Notion pages shared with FDAI as evidence for the AI chat"),
        hosts: &["api.notion.com"],
        ..BASE
    },
    FirewallFeature {
        id: "documents-confluence",
        group: "documents",
        name: ("Confluence 문서", "Confluence documents"),
        purpose: ("연결한 Confluence 스페이스의 문서 읽기", "Read the documents of a connected Confluence space"),
        hosts: &["*.atlassian.net"],
        own_address: (
            "회사의 Confluence 주소 하나만 있으면 됩니다. 예: 회사이름.atlassian.net",
            "Only the Confluence address of your company is needed, such as company.atlassian.net.",
        ),
        settings: &["FDAI_DOCUMENTS_CONFLUENCE_URL"],
        ..BASE
    },
    FirewallFeature {
        id: "documents-sharepoint",
        group: "documents",
        name: ("SharePoint 문서", "SharePoint documents"),
        purpose: ("연결한 SharePoint 사이트의 파일 읽기", "Read the files of a connected SharePoint site"),
        hosts: &["*.sharepoint.com"],
        own_address: (
            "회사의 SharePoint 주소 하나만 있으면 됩니다. 예: 회사이름.sharepoint.com",
            "Only the SharePoint address of your company is needed, such as company.sharepoint.com.",
        ),
        ..BASE
    },
    FirewallFeature {
        id: "documents-web",
        group: "documents",
        name: ("웹 페이지 문서", "Documents on web pages"),
        purpose: ("지식으로 등록한 웹 페이지 읽기", "Read the web pages that were added as knowledge"),
        own_address: (
            "등록할 웹 페이지의 주소를 적어 요청하세요.",
            "Name the address of the web page in the request.",
        ),
        ..BASE
    },
    FirewallFeature {
        id: "outside-tools",
        group: "ai",
        name: ("외부 도구 (MCP)", "Outside tools (MCP)"),
        purpose: ("Owner가 연결한 도구 서버(예: GitHub)의 도구 목록 조회", "Read the list of tools of a tool server that an Owner connected, such as GitHub"),
        hosts: &["api.githubcopilot.com"],
        own_address: (
            "GitHub 말고 다른 도구 서버를 연결하면 그 서버의 주소도 적어 주세요.",
            "When you connect a tool server other than GitHub, add its address too.",
        ),
        alternative: (
            "처음에는 꺼져 있습니다. 연결하지 않으면 열지 않아도 됩니다.",
            "It is off at first. Without a connection, no opening is needed.",
        ),
        ..BASE
    },
    FirewallFeature {
        id: "document-reading",
        group: "ai",
        name: ("Azure 문서 인식", "Azure document reading"),
        purpose: ("스캔한 문서와 이미지의 글자를 Azure AI로 읽기", "Read text in scans and pictures with Azure AI"),
        hosts: &["*.cognitiveservices.azure.com"],
        alternative: (
            "고르지 않으면 콘솔에 들어 있는 글자 인식을 쓰므로 열 주소가 없습니다.",
            "Without it, the Console uses its built-in text recognition and needs no opening.",
        ),
        settings: &["FDAI_AZURE_DOC_INTEL_ENDPOINT"],
        ..BASE
    },
    FirewallFeature {
        id: "application-insights",
        group: "azure",
        name: ("Application Insights", "Application Insights"),
        purpose: ("애플리케이션 요청과 오류 기록 조회, 전송", "Read and send request and error records of applications"),
        hosts: &[
            "api.applicationinsights.io",
            "*.in.applicationinsights.azure.com",
            "*.livediagnostics.monitor.azure.com",
        ],
        alternative: (
            "Azure Monitor Private Link Scope가 VNet에 연결되어 있으면 사설 경로로 연결됩니다.",
            "With an Azure Monitor Private Link Scope on the VNet, the connection stays private.",
        ),
        ..BASE
    },
    FirewallFeature {
        id: "flow-logs",
        group: "azure",
        name: ("네트워크 흐름 로그", "Network flow logs"),
        purpose: ("스토리지 계정에 저장된 흐름 로그 조회", "Read flow logs in a storage account"),
        hosts: &["*.blob.core.windows.net"],
        alternative: (
            "스토리지 계정의 Private Endpoint를 FDAI VNet에서 쓸 수 있으면 열지 않아도 됩니다.",
            "Not needed when the FDAI VNet can use a private endpoint of the storage account.",
        ),
        ..BASE
    },
    FirewallFeature {
        id: "other-aks-clusters",
        group: "azure",
        name: ("다른 AKS 클러스터 조회", "Other AKS clusters"),
        purpose: ("운영 중인 AKS 클러스터의 상태 조회", "Read the state of AKS clusters that you run"),
        hosts: &["*.azmk8s.io"],
        alternative: (
            "비공개 클러스터는 FDAI VNet에서 API 서버의 사설 주소로 연결되어야 합니다.",
            "For a private cluster, the FDAI VNet has to reach the private address of its API server.",
        ),
        ..BASE
    },
    FirewallFeature {
        id: "data-explorer",
        group: "azure",
        name: ("Azure Data Explorer", "Azure Data Explorer"),
        purpose: ("채팅에서 Data Explorer 클러스터의 데이터 조회", "Read data of a Data Explorer cluster in the chat"),
        hosts: &["*.kusto.windows.net"],
        alternative: (
            "막혀 있으면 이 데이터만 읽지 못합니다. 클러스터의 Private Endpoint를 FDAI VNet에서 쓸 수 있으면 열지 않아도 됩니다.",
            "While it is closed, only this data is missing. Not needed when the FDAI VNet can use a private endpoint of the cluster.",
        ),
        ..BASE
    },
    FirewallFeature {
        id: "managed-prometheus",
        group: "azure",
        name: ("AKS Prometheus 메트릭", "Prometheus metrics of AKS"),
        purpose: ("채팅에서 Azure Monitor 작업 영역의 Prometheus 메트릭 조회", "Read Prometheus metrics of an Azure Monitor workspace in the chat"),
        hosts: &["*.prometheus.monitor.azure.com"],
        alternative: (
            "막혀 있으면 이 메트릭만 읽지 못합니다. Azure Monitor 작업 영역의 Private Endpoint를 FDAI VNet에서 쓸 수 있으면 열지 않아도 됩니다.",
            "While it is closed, only these metrics are missing. Not needed when the FDAI VNet can use a private endpoint of the Azure Monitor workspace.",
        ),
        ..BASE
    },
    FirewallFeature {
        id: "image-registries",
        group: "azure",
        name: ("다른 이미지 저장소 검사", "Other image registries"),
        purpose: ("운영 중인 컨테이너 이미지의 취약점 검사", "Scan container images that you run"),
        hosts: &["*.azurecr.io"],
        own_address: (
            "Azure 밖의 이미지 저장소는 그 주소를 적어 요청하세요.",
            "Name the address of a registry outside Azure in the request.",
        ),
        settings: &["FDAI_REGISTRY_TOKEN_HOST"],
        ..BASE
    },
    FirewallFeature {
        id: "azure-alerts",
        group: "azure",
        name: ("Azure 경고 받기 (Event Hubs)", "Receive Azure alerts (Event Hubs)"),
        purpose: ("Azure Monitor 경고를 Event Hubs로 받기", "Receive Azure Monitor alerts through Event Hubs"),
        hosts: &["*.servicebus.windows.net"],
        ports: "TCP 9093",
        alternative: (
            "Event Hubs에 Private Endpoint를 만들면 열지 않아도 됩니다.",
            "Not needed with a private endpoint for Event Hubs.",
        ),
        inbound: (
            "Azure가 경고를 콘솔로 직접 보내는 웹훅은 공개된 콘솔 주소가 있어야 합니다. 비공개 설치에서는 FDAI가 가져오는 이 방식을 쓰세요.",
            "The webhook through which Azure sends alerts to the Console needs a public Console address. On a private network use this one, where FDAI fetches them.",
        ),
        settings: &["FDAI_MANDATORY_ALERT_EVENTHUB_BOOTSTRAP"],
        ..BASE
    },
    FirewallFeature {
        id: "web-app-files",
        group: "azure",
        name: ("웹앱 파일 점검", "Web app file check"),
        purpose: ("App Service에 배포된 파일의 변조 점검", "Check deployed App Service files for tampering"),
        hosts: &["*.scm.azurewebsites.net"],
        ..BASE
    },
    FirewallFeature {
        id: "attack-surface",
        group: "security",
        name: ("외부 노출 점검", "Exposure check"),
        purpose: ("회사 도메인으로 발급된 인증서와 외부에 노출된 서버 조회", "Find certificates of your domains and servers that are visible outside"),
        hosts: &["crt.sh", "search.censys.io", "api.shodan.io", "api.criminalip.io", "api.abuseipdb.com"],
        alternative: (
            "crt.sh만 열어도 인증서 조회는 됩니다. 나머지는 그 서비스의 키를 등록했을 때만 필요합니다.",
            "crt.sh alone is enough for certificates. The others are used only after you add the key of that service.",
        ),
        ..BASE
    },
    FirewallFeature {
        id: "threat-news",
        group: "security",
        name: ("위협 정보 구독", "Threat feeds"),
        purpose: ("지정한 위협 정보 주소 조회", "Read threat feeds that you choose"),
        own_address: (
            "구독할 주소를 적어 요청하세요.",
            "Name the addresses of the feeds in the request.",
        ),
        settings: &["FDAI_THREAT_INTEL_FEED_URLS"],
        ..BASE
    },
];

/// Hosts that every installation needs. The Lifecycle Hub lists them with source, reason and time.
pub const REQUIRED_HOSTS: &[&str] = &[
    "login.microsoftonline.com",
    "sts.windows.net",
    "login.microsoft.com",
    "*.login.microsoft.com",
    "*.identity.azure.net",
    "management.azure.com",
    "graph.microsoft.com",
    "api.loganalytics.io",
    "mcr.microsoft.com",
    "*.data.mcr.microsoft.com",
    "*.blob.core.windows.net",
    // Secrets of the installation itself. A private installation uses a private endpoint.
    "*.vault.azure.net",
    "hub.msfdai.com",
    // The installing computer: its public address for the database firewall, and Azure CLI extensions.
    "api.ipify.org",
    "checkip.amazonaws.com",
    "ifconfig.me",
    "aka.ms",
];

/// Hosts that stand in the code or in a setting and are never called by an installation.
pub const NOT_CALLED: &[(&str, &str)] = &[
    ("learn.microsoft.com", "link for the reader"),
    ("portal.azure.com", "link for the reader"),
    ("entra.microsoft.com", "link for the reader"),
    ("api.slack.com", "link for the reader"),
    ("www.notion.so", "link for the reader"),
    ("app.slack.com", "link for the reader"),
    ("teams.microsoft.com", "link for the reader"),
    ("teams.cloud.microsoft", "link for the reader"),
    ("*.cloud.microsoft", "Teams pages that may show the Console tab"),
    ("*.teams.microsoft.com", "Teams pages that may show the Console tab"),
    ("developer.microsoft.com", "schema name in the Teams app package"),
    ("prometheus.monitor.azure.com", "name of the metrics service in a token request, never called itself"),
    ("management.core.windows.net", "older name of Azure in a token, only compared"),
    ("msrc.microsoft.com", "link for the reader"),
    ("nvd.nist.gov", "link for the reader"),
    ("github.com", "link and source name"),
    ("microsoft.com", "schema name and sign-in link"),
    ("rustsec.org", "source name of the built-in list"),
    ("go.dev", "source name of the built-in list"),
    ("secdb.alpinelinux.org", "source name of the built-in list"),
    ("security-tracker.debian.org", "source name of the built-in list"),
    ("security.access.redhat.com", "source name of the built-in list"),
    ("ftp.suse.com", "source name of the built-in list"),
    ("www.suse.com", "license page of the built-in list"),
    ("www.cve.org", "license page of the built-in list"),
    ("creativecommons.org", "license name"),
    ("sigstore.dev", "name inside a signature"),
    ("slsa.dev", "name inside a signature"),
    ("token.actions.githubusercontent.com", "name inside a signature"),
    ("ghcr.io", "only the maintainers of FDAI copy images from it"),
    ("schema.management.azure.com", "schema name in a template"),
    ("storage.azure.com", "audience of a token, not an address"),
    ("vault.azure.net", "audience of a token, not an address"),
    ("cognitiveservices.azure.com", "audience of a token, not an address"),
    ("ossrdbms-aad.database.windows.net", "audience of a token, not an address"),
    ("communication.azure.com", "audience of a token, not an address"),
    ("graph.microsoft.us", "another Azure cloud"),
    ("management.usgovcloudapi.net", "another Azure cloud"),
    ("vault.usgovcloudapi.net", "another Azure cloud"),
    ("management.chinacloudapi.cn", "another Azure cloud"),
    ("microsoftgraph.chinacloudapi.cn", "another Azure cloud"),
    ("vault.azure.cn", "another Azure cloud"),
    ("hooks.slack-gov.com", "Slack for the government of the United States"),
];

/// Address settings that need no opening of their own.
pub const SETTINGS_WITHOUT_ADDRESS: &[(&str, &str)] = &[
    ("FDAI_ENROLLED_OSS_ORIGINS", "names of repositories, read through the chosen code service"),
    ("FDAI_APPROVED_REGISTRIES", "names that a rule compares, not called"),
    ("FDAI_CONSOLE_PUBLIC_URL", "address of the Console itself"),
    ("FDAI_CONSOLE_ORIGIN", "address of the Console itself"),
    ("FDAI_SLACK_OAUTH_REDIRECT_URI", "address of the Console itself"),
];

#[must_use]
pub fn feature(id: &str) -> Option<&'static FirewallFeature> {
    FEATURES.iter().find(|f| f.id == id)
}

/// True when `pattern` (`host` or `*.domain`) covers `host`.
#[must_use]
pub fn covers(pattern: &str, host: &str) -> bool {
    pattern == host || pattern.strip_prefix('*').is_some_and(|end| host.len() > end.len() && host.ends_with(end))
}

/// True when one of the lists above names `host` or a pattern for it.
#[must_use]
pub fn is_known_host(host: &str) -> bool {
    let called = FEATURES.iter().flat_map(|f| f.hosts).chain(REQUIRED_HOSTS);
    called.into_iter().any(|p| covers(p, host)) || NOT_CALLED.iter().any(|(p, _)| covers(p, host))
}

/// True when one of the lists above explains the address setting `name`.
#[must_use]
pub fn is_known_setting(name: &str) -> bool {
    FEATURES.iter().any(|f| f.settings.contains(&name)) || SETTINGS_WITHOUT_ADDRESS.iter().any(|(s, _)| *s == name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn every_feature_can_be_requested_and_explained() {
        let groups: BTreeSet<&str> = GROUPS.iter().map(|(id, _)| *id).collect();
        let ids: BTreeSet<&str> = FEATURES.iter().map(|f| f.id).collect();
        assert_eq!(ids.len(), FEATURES.len(), "an id is used twice");
        for f in FEATURES {
            assert!(groups.contains(f.group), "{}", f.id);
            assert!(!f.hosts.is_empty() || !f.own_address.0.is_empty(), "{} names no address", f.id);
            for (ko, en) in [f.name, f.purpose, f.own_address, f.alternative, f.inbound] {
                assert_eq!(ko.is_empty(), en.is_empty(), "{} lacks one language", f.id);
                assert!(!en.chars().any(|c| ('가'..='힣').contains(&c)), "{}: {en}", f.id);
            }
            assert!(!f.name.0.is_empty() && !f.purpose.0.is_empty());
            for host in f.hosts {
                assert!(!host.contains(['/', ':', ' ']) && host.contains('.'), "{host}");
            }
        }
    }

    #[test]
    fn a_pattern_covers_only_names_below_its_domain() {
        assert!(covers("*.logic.azure.com", "prod-1.koreacentral.logic.azure.com"));
        assert!(!covers("*.logic.azure.com", "logic.azure.com"));
        assert!(!covers("*.logic.azure.com", "evil-logic.azure.com"));
        assert!(covers("slack.com", "slack.com") && !covers("slack.com", "www.slack.com"));
        assert!(is_known_host("api.telegram.org") && !is_known_host("api.new-service.test"));
        assert!(is_known_setting("FDAI_SMTP_HOST") && !is_known_setting("FDAI_NEW_ENDPOINT"));
    }

    /// The addresses that the running product tests are part of this list too.
    #[test]
    fn every_tested_address_is_named() {
        for a in crate::outbound_addresses::OUTBOUND_ADDRESSES {
            assert!(a.host.is_empty() || is_known_host(a.host), "{}", a.host);
        }
    }
}
