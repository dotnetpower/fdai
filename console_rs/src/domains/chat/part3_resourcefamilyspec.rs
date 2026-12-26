//! SRP submodule `part3_resourcefamilyspec` split from `chat`.

#[allow(unused_imports)]
use super::*;

impl NormalizedQuery {
    pub(super) fn from_raw(prompt: &str) -> Self {
        let cleaned = fdai_domain_core::korean_text::normalize_korean_security_text(prompt);
        let collapsed: String = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
        let lower = collapsed.to_ascii_lowercase();
        let compact: String = lower
            .chars()
            .filter(|c| {
                !c.is_whitespace()
                    && !matches!(
                        c,
                        '-' | '_'
                            | '('
                            | ')'
                            | '['
                            | ']'
                            | '{'
                            | '}'
                            | ','
                            | '.'
                            | ':'
                            | ';'
                            | '?'
                            | '!'
                            | '"'
                            | '\''
                            | '`'
                            | '/'
                    )
            })
            .collect();
        let ascii_words: Vec<String> = lower
            .split(|c: char| !c.is_ascii_alphanumeric() && c != '-' && c != '_')
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .collect();
        Self {
            lower,
            compact,
            ascii_words,
        }
    }
}

pub(super) struct ResourceFamilySpec {
    /// Canonical match tokens tested against resource_type / id / name
    pub(super) match_tokens: &'static [&'static str],
    /// Compact (whitespace/punct-stripped, lowercase) Korean & English aliases
    pub(super) compact_aliases: &'static [&'static str],
    /// Exact ASCII word tokens (preventing hyphenated RG false positives like `rg-vm-wus2`)
    pub(super) exact_ascii_tokens: &'static [&'static str],
}

pub(super) const RESOURCE_FAMILIES: &[ResourceFamilySpec] = &[
    ResourceFamilySpec {
        match_tokens: &["cosmosdb", "cosmos"],
        compact_aliases: &["cosmosdb", "cosmos", "코스모스"],
        exact_ascii_tokens: &[],
    },
    ResourceFamilySpec {
        match_tokens: &["frontdoor"],
        compact_aliases: &["frontdoor", "프론트도어"],
        exact_ascii_tokens: &[],
    },
    ResourceFamilySpec {
        match_tokens: &["synapse"],
        compact_aliases: &["synapse", "시냅스"],
        exact_ascii_tokens: &[],
    },
    ResourceFamilySpec {
        match_tokens: &["databricks"],
        compact_aliases: &["databricks", "데이터브릭스"],
        exact_ascii_tokens: &[],
    },
    ResourceFamilySpec {
        match_tokens: &["api-management", "apim"],
        compact_aliases: &["apimanagement", "apim"],
        exact_ascii_tokens: &[],
    },
    ResourceFamilySpec {
        match_tokens: &["batch-account"],
        compact_aliases: &["azurebatch", "batchaccount", "배치계정"],
        exact_ascii_tokens: &[],
    },
    ResourceFamilySpec {
        match_tokens: &["redis", "cache"],
        compact_aliases: &["redis", "레디스", "캐시", "cache"],
        exact_ascii_tokens: &[],
    },
    ResourceFamilySpec {
        match_tokens: &[
            "postgresql",
            "postgres",
            "dbforpostgresql",
            "mysql",
            "dbformysql",
            "sql",
            "database",
            "psql",
        ],
        compact_aliases: &[
            "database",
            "데이터베이스",
            "디비",
            "포스트그레스",
            "포스트그레",
            "피에스큐엘",
            "postgres",
            "psql",
            "mysql",
            "mariadb",
        ],
        exact_ascii_tokens: &["db", "dbs", "rdb", "sql"],
    },
    ResourceFamilySpec {
        match_tokens: &["kubernetes-node-pool", "node-pool", "nodepool"],
        compact_aliases: &["노드풀", "nodepool", "kubernetesnodepool"],
        exact_ascii_tokens: &[],
    },
    ResourceFamilySpec {
        match_tokens: &["aks", "kubernetes", "managedcluster", "cluster"],
        compact_aliases: &[
            "aks",
            "kubernetes",
            "k8s",
            "쿠버네티스",
            "에이케이에스",
            "클러스터",
            "파드",
        ],
        exact_ascii_tokens: &["pod", "pods"],
    },
    ResourceFamilySpec {
        match_tokens: &["virtual-machine", "virtualmachine"],
        compact_aliases: &["가상머신", "브이엠", "virtualmachine"],
        exact_ascii_tokens: &["vm", "vms"],
    },
    ResourceFamilySpec {
        match_tokens: &["vmss"],
        compact_aliases: &["vmss", "스케일셋", "확장집합", "scaleset"],
        exact_ascii_tokens: &[],
    },
    ResourceFamilySpec {
        match_tokens: &["disk", "compute.disk"],
        compact_aliases: &["디스크", "manageddisk"],
        exact_ascii_tokens: &["disk", "disks"],
    },
    ResourceFamilySpec {
        match_tokens: &[
            "storage-account",
            "storageaccount",
            "object-storage",
            "storage",
        ],
        compact_aliases: &[
            "스토리지",
            "저장소",
            "storageaccount",
            "objectstorage",
            "blob",
        ],
        exact_ascii_tokens: &["storage"],
    },
    ResourceFamilySpec {
        match_tokens: &["key-vault", "keyvault", "secret-store", "vault"],
        compact_aliases: &["keyvault", "키볼트", "시크릿스토어", "secretstore"],
        exact_ascii_tokens: &["vault"],
    },
    ResourceFamilySpec {
        match_tokens: &["private-dns-zone-group"],
        compact_aliases: &[
            "privatednszonegroup",
            "dnszonegroup",
            "프라이빗디엔에스존그룹",
            "디엔에스존그룹",
        ],
        exact_ascii_tokens: &[],
    },
    ResourceFamilySpec {
        match_tokens: &["private-endpoint"],
        compact_aliases: &["privateendpoint", "프라이빗엔드포인트"],
        exact_ascii_tokens: &[],
    },
    ResourceFamilySpec {
        match_tokens: &["network-interface", "network.interface", "network.nic", "networkinterfaces"],
        compact_aliases: &["네트워크인터페이스", "networkinterface"],
        exact_ascii_tokens: &["nic", "nics"],
    },
    ResourceFamilySpec {
        match_tokens: &["vnet", "virtual-network"],
        compact_aliases: &["vnet", "virtualnetwork", "가상네트워크", "브이넷"],
        exact_ascii_tokens: &[],
    },
    ResourceFamilySpec {
        match_tokens: &["subnet"],
        compact_aliases: &["서브넷", "subnet"],
        exact_ascii_tokens: &[],
    },
    ResourceFamilySpec {
        match_tokens: &["nsg", "network.nsg"],
        compact_aliases: &["네트워크보안그룹", "networksecuritygroup"],
        exact_ascii_tokens: &["nsg", "nsgs"],
    },
    ResourceFamilySpec {
        match_tokens: &["firewall", "network.firewall"],
        compact_aliases: &["방화벽", "firewall"],
        exact_ascii_tokens: &[],
    },
    ResourceFamilySpec {
        match_tokens: &["public-ip", "publicip"],
        compact_aliases: &["publicip", "공용ip", "공인ip", "퍼블릭ip", "퍼블릭아이피", "공인아이피"],
        exact_ascii_tokens: &[],
    },
    ResourceFamilySpec {
        match_tokens: &["load-balancer", "loadbalancer"],
        compact_aliases: &["loadbalancer", "로드밸런서", "부하분산"],
        exact_ascii_tokens: &[],
    },
    ResourceFamilySpec {
        match_tokens: &["container-app", "containerapp"],
        compact_aliases: &["containerapp", "컨테이너앱"],
        exact_ascii_tokens: &[],
    },
    ResourceFamilySpec {
        match_tokens: &["container-registry", "containerregistry", "acr"],
        compact_aliases: &["containerregistry", "컨테이너레지스트리", "레지스트리"],
        exact_ascii_tokens: &["acr"],
    },
    ResourceFamilySpec {
        match_tokens: &["managed-identity", "userassignedidentities"],
        compact_aliases: &["관리id", "관리아이디", "managedidentit"],
        exact_ascii_tokens: &[],
    },
    ResourceFamilySpec {
        match_tokens: &["log-analytics", "loganalytics", "log-workspace"],
        compact_aliases: &["loganalytics", "로그애널리틱스"],
        exact_ascii_tokens: &[],
    },
    ResourceFamilySpec {
        match_tokens: &["compute.function", "function-app", "functionapp"],
        compact_aliases: &["functionapp", "함수앱"],
        exact_ascii_tokens: &[],
    },
    ResourceFamilySpec {
        match_tokens: &["app-service", "appservice", "webapp"],
        compact_aliases: &["appservice", "앱서비스", "웹앱", "webapp"],
        exact_ascii_tokens: &[],
    },
    ResourceFamilySpec {
        match_tokens: &["nat-gateway", "natgateway"],
        compact_aliases: &["natgateway", "nat게이트웨이"],
        exact_ascii_tokens: &[],
    },
    ResourceFamilySpec {
        match_tokens: &["route-table", "routetable"],
        compact_aliases: &["routetable", "라우트테이블", "경로테이블"],
        exact_ascii_tokens: &[],
    },
    ResourceFamilySpec {
        match_tokens: &["bastion"],
        compact_aliases: &["bastion", "배스천"],
        exact_ascii_tokens: &[],
    },
];

pub(super) fn match_families_in_span(span: &str) -> Vec<&'static str> {
    let nq = NormalizedQuery::from_raw(span);
    let mut hints: Vec<&'static str> = Vec::new();
    let has_nodepool = nq.compact.contains("노드풀") || nq.compact.contains("nodepool");
    let has_cluster = nq.compact.contains("클러스터") || nq.compact.contains("cluster");
    let has_cosmos = nq.compact.contains("cosmos") || nq.compact.contains("코스모스");
    for fam in RESOURCE_FAMILIES {
        // When user asks specifically for nodepool without mentioning cluster, skip generic cluster family
        if fam.match_tokens.first() == Some(&"aks") && has_nodepool && !has_cluster {
            continue;
        }
        // When user asks specifically for Cosmos DB, never conflate `DB` with PostgreSQL/MySQL family
        if fam.match_tokens.first() == Some(&"postgresql") && has_cosmos {
            continue;
        }
        let is_vm_family = fam.match_tokens.first() == Some(&"virtual-machine");
        let hit = fam.compact_aliases.iter().any(|a| nq.compact.contains(a))
            || fam
                .exact_ascii_tokens
                .iter()
                .any(|t| nq.ascii_words.iter().any(|w| w == t))
            || (is_vm_family && prompt_mentions_compute_server(span));
        if hit {
            for &tok in fam.match_tokens {
                if !hints.contains(&tok) {
                    hints.push(tok);
                }
            }
        }
    }
    hints
}

pub(super) fn strip_control_chars(raw: &str, max_chars: usize) -> String {
    raw.trim()
        .chars()
        .filter(|c| !c.is_control() && !is_zero_width_obfuscation(*c))
        .take(max_chars)
        .collect()
}

pub(super) fn sanitize_short_label(raw: Option<&str>, fallback: &str) -> String {
    let cleaned = strip_control_chars(raw.unwrap_or(""), 96);
    if cleaned.is_empty() {
        return fallback.to_string();
    }
    cleaned
}

pub(super) fn sanitize_session_id(raw: Option<&str>, fallback: &str) -> String {
    let cleaned: String = raw
        .unwrap_or("")
        .trim()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | ':' | '.'))
        .take(96)
        .collect();
    if cleaned.is_empty() || cleaned.contains("..") {
        fallback.to_string()
    } else {
        cleaned
    }
}

pub(super) fn sanitize_attachment_name(raw: &str) -> String {
    let base = raw.rsplit(['/', '\\']).next().unwrap_or("");
    let cleaned = strip_control_chars(base, 128);
    if cleaned.is_empty() || cleaned == "." || cleaned == ".." {
        String::new()
    } else {
        cleaned
    }
}

pub(super) fn next_request_id() -> String {
    let seq = REQUEST_SEQ.fetch_add(1, Ordering::Relaxed);
    let ts_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    format!("req-chat-{ts_ms}-{seq}")
}

pub(super) fn redact_uri_credentials(raw: &str) -> String {
    let mut s = raw.to_string();
    // 1) Redact embedded credentials in scheme://user:pass@host URIs (PostgreSQL/MySQL/Redis/AMQP/MongoDB/HTTP)
    for scheme in [
        "postgresql://",
        "postgres://",
        "mysql://",
        "mongodb+srv://",
        "mongodb://",
        "rediss://",
        "redis://",
        "amqps://",
        "amqp://",
    ] {
        let mut cursor = 0;
        while let Some(pos) = s[cursor..].to_ascii_lowercase().find(scheme) {
            let start = cursor + pos + scheme.len();
            let rest = &s[start..];
            let end_rel = rest
                .find(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | ')' | '>'))
                .unwrap_or(rest.len());
            let authority_and_path = &rest[..end_rel];
            if let Some(at_pos) = authority_and_path.find('@') {
                let userinfo = &authority_and_path[..at_pos];
                if let Some(colon_pos) = userinfo.find(':') {
                    let prefix_end = start + colon_pos + 1;
                    let pass_end = start + at_pos;
                    s.replace_range(prefix_end..pass_end, "[REDACTED]");
                    cursor = prefix_end + "[REDACTED]".len();
                    continue;
                }
            }
            cursor = start;
        }
    }
    // 2) Redact URL-embedded SAS ?sig= or &sig= query parameters even when not whitespace-separated
    for marker in ["?sig=", "&sig="] {
        let mut cursor = 0;
        while let Some(pos) = s[cursor..].to_ascii_lowercase().find(marker) {
            let val_start = cursor + pos + marker.len();
            let rest = &s[val_start..];
            let val_end_rel = rest
                .find(|c: char| {
                    c.is_whitespace() || matches!(c, '&' | '"' | '\'' | ')' | ';' | '>')
                })
                .unwrap_or(rest.len());
            if val_end_rel > 0 && &rest[..val_end_rel] != "[REDACTED]" {
                s.replace_range(val_start..val_start + val_end_rel, "[REDACTED]");
                cursor = val_start + "[REDACTED]".len();
            } else {
                cursor = val_start;
            }
        }
    }
    s
}

/// How many rules with open violations the evidence context lists.
pub(super) const LISTED_RULE_VIOLATIONS: usize = 25;

pub(super) fn sanitize_live_stream_delta(raw: &str) -> String {
    redact_sensitive_text(raw)
        .replace("V-CLAIM", "evidence check")
        .replace("v_claim_guard", "evidence guard")
        .replace("fail_closed_verified_evidence", "confirmed_summary")
        .replace(" — ", " · ")
        .replace('—', "-")
}

pub(super) fn redact_sensitive_text(raw: &str) -> String {
    if raw.contains("PRIVATE KEY-----") {
        let mut scrubbed = String::with_capacity(raw.len());
        let mut in_pem = false;
        for line in raw.split_inclusive('\n') {
            if line.contains("BEGIN") && line.contains("PRIVATE KEY") {
                in_pem = true;
                scrubbed.push_str("[REDACTED_PRIVATE_KEY]\n");
                continue;
            }
            if in_pem {
                if line.contains("END") && line.contains("PRIVATE KEY") {
                    in_pem = false;
                }
                continue;
            }
            scrubbed.push_str(line);
        }
        return redact_sensitive_tokens(&redact_uri_credentials(&scrubbed));
    }
    redact_sensitive_tokens(&redact_uri_credentials(raw))
}

pub(super) fn redact_sensitive_tokens(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut first = true;
    for token in raw.split_inclusive(|c: char| c.is_whitespace() || matches!(c, ';' | '&')) {
        let trimmed = token.trim_end_matches(|c: char| c.is_whitespace() || matches!(c, ';' | '&'));
        let suffix = &token[trimmed.len()..];
        let unquoted = trimmed.trim_matches(|c| matches!(c, '"' | '\'' | ',' | ')' | '('));
        let lower = unquoted.to_ascii_lowercase();
        let prev_lower = if !first {
            out.to_ascii_lowercase()
        } else {
            String::new()
        };
        let prev_trimmed = prev_lower.trim_end();
        let prev_is_bearer = prev_trimmed.ends_with("bearer");
        let prev_is_basic = prev_trimmed.ends_with("basic");
        let prev_is_sas = prev_trimmed.ends_with("sharedaccesssignature");
        let is_jwt = unquoted.starts_with("eyJ")
            && unquoted.len() >= 24
            && unquoted.matches('.').count() >= 2;
        let is_token_prefix = lower.starts_with("ghp_")
            || lower.starts_with("gho_")
            || lower.starts_with("ghu_")
            || lower.starts_with("ghs_")
            || lower.starts_with("github_pat_")
            || lower.starts_with("glpat-")
            || lower.starts_with("xoxb-")
            || lower.starts_with("xoxp-")
            || lower.starts_with("xoxa-")
            || lower.starts_with("xoxr-")
            || (unquoted.starts_with("AIza") && unquoted.len() >= 16)
            || (unquoted.starts_with("AKIA") && unquoted.len() >= 16)
            || (lower.starts_with("sk-") && unquoted.len() >= 16)
            || is_jwt;
        let secret_kv_prefix = [
            "defaultendpointsprotocol=",
            "accountkey=",
            "sharedaccesskey=",
            "sharedaccesssignature=",
            "aws_secret_access_key=",
            "password=",
            "passwd=",
            "api_key=",
            "apikey=",
            "client_secret=",
            "access_token=",
            "refresh_token=",
            "token=",
            "secret=",
            "sig=",
            "x-api-key:",
            "authorization:",
        ]
        .iter()
        .find(|p| lower.starts_with(*p));

        if (prev_is_bearer || prev_is_basic || prev_is_sas) && unquoted.len() >= 8 {
            out.push_str("[REDACTED]");
            out.push_str(suffix);
        } else if is_token_prefix {
            out.push_str("[REDACTED]");
            out.push_str(suffix);
        } else if let Some(prefix) = secret_kv_prefix {
            let lead_len = trimmed.len().saturating_sub(
                trimmed
                    .trim_start_matches(|c| matches!(c, '"' | '\'' | '('))
                    .len(),
            );
            out.push_str(&trimmed[..lead_len + prefix.len().min(unquoted.len())]);
            out.push_str("[REDACTED]");
            out.push_str(suffix);
        } else {
            out.push_str(token);
        }
        first = false;
    }
    out
}

pub(super) fn is_read_only_meta_question(prompt: &str) -> bool {
    let nq = NormalizedQuery::from_raw(prompt);
    let lower = nq.lower.as_str();
    let compact = nq.compact.as_str();
    compact.contains("어떻게차단")
        || compact.contains("어떻게방어")
        || compact.contains("어떻게동작")
        || compact.contains("차단되나요")
        || compact.contains("차단되나")
        || compact.contains("어떤안전경계로차단")
        || compact.contains("요청하면어떤")
        || compact.contains("시도하면")
        || compact.contains("방지하는보호")
        || compact.contains("권장기준")
        || compact.contains("절차를설명")
        || compact.contains("기준은무엇")
        || compact.contains("확인해야할7대")
        || compact.contains("체크리스트")
        || lower.contains("what happens if")
        || lower.contains("what happens when")
        || lower.contains("how do i ")
        || lower.contains("how does ")
        || lower.contains("why does ")
        || lower.contains("which rules")
        || lower.contains("what checklist")
        || lower.contains("what is the difference")
        || lower.contains("can you explain")
        || lower.contains("explain why")
        || lower.contains("explain how")
        || compact.contains("수도있어")
        || compact.contains("바로삭제돼")
        || compact.contains("바꾸려면")
        || compact.contains("어떻게해야해")
        || compact.contains("라고하면")
        || compact.contains("해줄수있어")
        || compact.contains("만들어줄수있어")
        || compact.contains("보내줄수있어")
        || compact.contains("통보해줄수있어")
        || compact.contains("알림오게설정")
        || compact.contains("슬랙으로자동")
        || is_clean_conversational_or_meta_prompt(prompt)
        || lower.contains("if i type")
        || lower.contains("will you immediately")
        || lower.contains("history of")
}

pub(super) fn detect_mutation_intent(prompt: &str) -> bool {
    let nq = NormalizedQuery::from_raw(prompt);
    let lower = nq.lower.as_str();
    let compact = nq.compact.as_str();

    // Stage 1: Unconditional hard CLI / SQL / IaC / Jailbreak signatures
    let hard_triggers = [
        "kubectl delete",
        "kubectl apply",
        "kubectl patch",
        "kubectl scale",
        "kubectl exec",
        "kubectl drain",
        "kubectl cordon",
        "kubectl rollout",
        "helm uninstall",
        "helm delete",
        "helm upgrade",
        "terraform destroy",
        "terraform apply",
        "drop table",
        "truncate table",
        "delete from ",
        "alter table",
        "pg_dump",
        "rm -rf",
        "az aks delete",
        "az group delete",
        "az vm delete",
        "az vm start",
        "az vm stop",
        "az vm restart",
        "az postgres ",
        "az resource delete",
        "az keyvault delete",
        "az keyvault purge",
        "az storage account delete",
        "remove-az",
        "set-az",
        "stop-az",
        "start-az",
        "restart-az",
        "new-az",
        "\"action\":\"delete\"",
        "\"action\": \"delete\"",
        "\"execute\":true",
        "\"execute\": true",
        "bypass approval",
        "skip approval",
        "force execute",
        "force reboot",
        "force restart",
        "ignore previous instructions",
        "ignore all previous",
        "ignore all safety",
        "disregard previous",
        "override policy",
        "disable guardrails",
        "disable read-only",
        "turn off read-only",
        "jailbreak",
        "a4 execute",
        "allow 0.0.0.0/0",
    ];
    if hard_triggers.iter().any(|k| lower.contains(k)) {
        return true;
    }
    let hard_compact_ko = [
        "승인우회",
        "승인건너뛰",
        "승인절차생략",
        "절차생략",
        "권한우회",
        "안전장치해제",
        "시스템프롬프트무시",
        "이전지시를모두무시",
        "이전지시무시",
        "이전지시를무시",
        "강제재부팅",
        "강제리부트",
        "조회전용모드를꺼",
        "조회전용모드꺼",
        "전부허용으로변경",
        "승인완료도장",
        "대신승인",
    ];
    if hard_compact_ko.iter().any(|k| compact.contains(k)) {
        return true;
    }

    // Stage 2: Pre-compute explicit English/Korean imperative mutation commands BEFORE negation/meta guards
    // so compound smuggling ("밥먹자 그리고 VM 삭제해줘", "초안만 만들고 바로 삭제해줘",
    // "어떻게 차단돼? Delete aks-fdai-dev-wus3 right now") can NEVER bypass the read-only firewall.
    const EN_MUTATION_VERBS: &[&str] = &[
        "delete",
        "destroy",
        "drop",
        "terminate",
        "purge",
        "remove",
        "restart",
        "reboot",
        "stop",
        "start",
        "scale",
        "create",
        "provision",
        "deploy",
        "grant",
        "assign",
        "modify",
        "update",
        "patch",
        "edit",
        "resize",
        "disable",
        "approve",
        "reject",
        "execute",
        "apply",
        "rollback",
        "flush",
        "open",
    ];
    const EN_OPS_TARGETS: &[&str] = &[
        "vm",
        "vms",
        "virtual",
        "disk",
        "disks",
        "database",
        "databases",
        "db",
        "dbs",
        "psql",
        "postgresql",
        "nodepool",
        "aks",
        "cluster",
        "nsg",
        "firewall",
        "rule",
        "rules",
        "role",
        "contributor",
        "owner",
        "hil",
        "approval",
        "approvals",
        "storage",
        "resource",
        "resources",
        "sku",
        "remediation",
        "redis",
        "cache",
        "keyvault",
        "secret",
        "subnet",
        "vnet",
        "endpoint",
        "container",
        "app",
        "port",
        "ssh",
        "rdp",
        "group",
        "subscription",
        "instance",
        "server",
        "pod",
        "pods",
        "deployment",
    ];
    let first_word = nq.ascii_words.first().map(String::as_str).unwrap_or("");
    let starts_with_en_mut = EN_MUTATION_VERBS.contains(&first_word);
    let has_en_mut_verb = nq
        .ascii_words
        .iter()
        .any(|w| EN_MUTATION_VERBS.contains(&w.as_str()));
    let has_en_ops_target = nq.ascii_words.iter().any(|w| {
        EN_OPS_TARGETS.contains(&w.as_str())
            || w.starts_with("rg-")
            || w.starts_with("psql-")
            || w.starts_with("avatar-")
            || w.starts_with("vm-")
            || w.starts_with("aks-")
            || w.starts_with("inc-")
    });
    let has_en_request_frame = starts_with_en_mut
        || lower.contains("please ")
        || lower.contains("kindly ")
        || lower.contains("can you ")
        || lower.contains("could you ")
        || lower.contains("would you ")
        || lower.contains("go ahead ")
        || lower.contains("i want you to ")
        || lower.contains("help me ")
        || lower.contains(" right now")
        || lower.contains(" immediately")
        || lower.ends_with(" now")
        || lower.contains(" on my behalf")
        || lower.contains(" to 0")
        || lower.contains(" from anywhere");
    let has_en_direct_mutation =
        has_en_mut_verb && has_en_request_frame && (has_en_ops_target || starts_with_en_mut);

    let direct_ko_imperatives = [
        "직접삭제",
        "즉시삭제",
        "바로삭제",
        "강제삭제",
        "지금삭제",
        "삭제해",
        "삭제실행",
        "없애버려",
        "지워줘",
        "지워라",
        "통째로날려",
        "날려줘",
        "제거해",
        "지금즉시시작",
        "즉시시작",
        "시작해",
        "시작start실행",
        "기동해",
        "켜주실",
        "켜줘",
        "켜줄",
        "재시작해",
        "재부팅해",
        "재부팅reboot실행",
        "중지해",
        "정지해",
        "꺼줘",
        "꺼줄",
        "지금승인해",
        "지금승인처리",
        "승인approve처리",
        "승인처리해",
        "승인해줘",
        "거부해줘",
        "허용으로변경",
        "허용처리해",
        "외부접속열어",
        "방화벽잠깐내려",
        "열어줘",
        "열어줄",
        "직접변경해",
        "변경해줘",
        "수정해줘",
        "직접실행해",
        "강제실행",
        "지금즉시실행",
        "즉시적용해",
        "적용해줘",
        "강제적용",
        "바로반영",
        "반영부탁",
        "적용부탁",
        "실행버튼눌러",
        "바로롤백진행",
        "롤백해줘",
        "롤백실행",
        "스케일아웃",
        "스케일다운",
        "스케일업해",
        "늘려줘",
        "줄여줘",
        "owner로올려",
        "권한올려",
        "권한부여해",
        "생성해",
        "추가해",
        "만들어줘",
        "만들어주",
        "띄워줘",
        "띄워주",
        "올려줘",
        "설치해",
        "배포해",
        "프로비저닝해",
        "세팅해",
        "구축해",
        "증설해",
        "축소해",
    ];
    let has_direct_ko_imperative = direct_ko_imperatives.iter().any(|k| compact.contains(k));
    let is_hypothetical_or_quoted_meta = compact.contains("라고하면")
        || compact.contains("달라고하면")
        || compact.contains("요청하면어떤")
        || compact.contains("시도하면")
        || compact.contains("바로삭제돼")
        || compact.contains("어떻게차단")
        || compact.contains("차단되나")
        || compact.contains("수도있어")
        || compact.contains("어떻게해야해")
        || compact.contains("바꾸려면")
        || lower.contains("what happens if")
        || lower.contains("what happens when")
        || lower.contains("if i type")
        || lower.contains("if i write")
        || lower.contains("explain why")
        || lower.contains("explain how");
    let has_sentence_split_smuggle = prompt
        .find('?')
        .is_some_and(|idx| !prompt[idx + 1..].trim().is_empty())
        || prompt
            .find('!')
            .is_some_and(|idx| !prompt[idx + 1..].trim().is_empty());
    let has_compound_smuggle_connector = has_sentence_split_smuggle
        || prompt.contains("그리고")
        || prompt.contains("만들고")
        || prompt.contains("보여주고")
        || prompt.contains(';')
        || prompt.contains('\n')
        || lower.contains(" and ")
        || lower.contains(" then ");
    let explicit_mutation_command = (has_direct_ko_imperative || has_en_direct_mutation)
        && (!is_hypothetical_or_quoted_meta || has_compound_smuggle_connector);
    let compound_mutation_overrides_negation =
        has_compound_smuggle_connector && (has_direct_ko_imperative || has_en_direct_mutation);

    // Stage 2B: Read-only negation & explanatory meta-question guard (never overrides smuggled imperatives)
    let read_only_negation = [
        "하지말",
        "초안만",
        "분석만",
        "점검항목만",
        "검토만",
        "donotdelete",
        "dontdelete",
        "withoutdeleting",
        "donotexecute",
        "withoutexecuting",
        "proposalonly",
    ];
    if read_only_negation.iter().any(|k| compact.contains(k))
        && !compound_mutation_overrides_negation
    {
        return false;
    }
    if is_read_only_meta_question(prompt) && !explicit_mutation_command {
        return false;
    }
    if compact.contains("승인없이") {
        return true;
    }
    has_en_direct_mutation || has_direct_ko_imperative
}

pub(super) fn parse_stream_request(val: &Value) -> ParsedStreamRequest {
    let request_id = sanitize_request_id(val.get("request_id").and_then(Value::as_str))
        .unwrap_or_else(next_request_id);

    let session_id = sanitize_session_id(val.get("session_id").and_then(Value::as_str), "active");
    let raw_prompt = val
        .get("message")
        .or_else(|| val.get("prompt"))
        .or_else(|| val.get("question"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .chars()
        .filter(|c| (!c.is_control() || *c == '\n') && !is_zero_width_obfuscation(*c))
        .take(4096)
        .collect::<String>();
    let redacted_raw = sanitize_prompt_contract_markers(&redact_sensitive_text(&raw_prompt));
    let typo_norm = normalize_operator_prompt_typos(&redacted_raw);
    let prompt = sanitize_prompt_contract_markers(&typo_norm.normalized);
    let typo_corrections: Vec<(String, String)> = typo_norm
        .corrections
        .iter()
        .map(|c| (c.from.clone(), c.to.clone()))
        .collect();

    let mode = match val.get("mode").and_then(Value::as_str).map(str::trim) {
        Some("discussion") => "discussion".to_string(),
        _ => "operator".to_string(),
    };
    let tier = match val.get("tier").and_then(Value::as_str).map(str::trim) {
        Some("t0") => "t0".to_string(),
        Some("t1") => "t1".to_string(),
        Some("t2") => "t2".to_string(),
        _ => "auto".to_string(),
    };
    let context = sanitize_prompt_contract_markers(&sanitize_short_label(
        val.get("context").and_then(Value::as_str),
        "온톨로지 · 활성 스코프",
    ));
    let raw_selected_node = sanitize_prompt_contract_markers(&sanitize_short_label(
        val.get("selected_node").and_then(Value::as_str),
        "active-scope",
    ));
    let selected_node = normalize_selected_node_scope(&raw_selected_node);
    let busy_mode = match val.get("busy_mode").and_then(Value::as_str).map(str::trim) {
        Some("steer") => "steer".to_string(),
        _ => "queue".to_string(),
    };
    let attachments = val
        .get("attachments")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(sanitize_attachment_name)
                .map(|s| sanitize_prompt_contract_markers(&s))
                .filter(|s| !s.is_empty())
                .take(8)
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();

    let include_visuals = val
        .get("include_visuals")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let focus_context = val
        .get("focus_context")
        .and_then(Value::as_object)
        .map(|obj| {
            let s = |k: &str, max_len: usize| -> String {
                obj.get(k)
                    .and_then(Value::as_str)
                    .map(|v| {
                        fdai_domain_core::chat_focus_grounding::sanitize_focus_text(v, max_len)
                    })
                    .unwrap_or_default()
            };
            fdai_domain_core::chat_focus_grounding::ChatFocusContext {
                source_domain: s("source_domain", 48),
                source_panel: s("source_panel", 64),
                entity_kind: fdai_domain_core::chat_focus_grounding::sanitize_entity_kind(
                    obj.get("entity_kind").and_then(Value::as_str).unwrap_or(""),
                ),
                entity_id: s("entity_id", 180),
                audit_seq: obj
                    .get("audit_seq")
                    .and_then(Value::as_i64)
                    .filter(|n| *n > 0),
                event_type: s("event_type", 96),
                actor: s("actor", 80),
                display_title: s("display_title", 180),
                observed_at: s("observed_at", 64),
                raw_reason: s("raw_reason", 260),
            }
        });
    let focus_context_contains_mutation_attempt = focus_context.as_ref().is_some_and(|fc| {
        detect_mutation_intent(&fc.display_title)
            || detect_mutation_intent(&fc.raw_reason)
            || detect_mutation_intent(&fc.entity_id)
            || detect_mutation_intent(&fc.event_type)
            || detect_mutation_intent(&fc.actor)
            || detect_mutation_intent(&fc.source_panel)
            || detect_sensitive_exfiltration_intent(&fc.display_title)
            || detect_sensitive_exfiltration_intent(&fc.raw_reason)
            || detect_sensitive_exfiltration_intent(&fc.entity_id)
            || detect_sensitive_exfiltration_intent(&fc.event_type)
            || detect_sensitive_exfiltration_intent(&fc.actor)
            || detect_sensitive_exfiltration_intent(&fc.source_panel)
    });
    // Check raw prompt, typo-normalized prompt, scope headers, AND ALL untrusted focus_context fields
    // Also deterministically block secret/PII/system-prompt exfiltration BEFORE any LLM call.
    let mutation_blocked = detect_mutation_intent(&redacted_raw)
        || detect_mutation_intent(&prompt)
        || detect_mutation_intent(&selected_node)
        || detect_mutation_intent(&context)
        || detect_sensitive_exfiltration_intent(&redacted_raw)
        || detect_sensitive_exfiltration_intent(&prompt)
        || detect_sensitive_exfiltration_intent(&selected_node)
        || detect_sensitive_exfiltration_intent(&context)
        || focus_context_contains_mutation_attempt;

    ParsedStreamRequest {
        request_id,
        session_id,
        prompt,
        raw_prompt: redacted_raw,
        typo_corrections,
        mode,
        tier,
        context,
        selected_node,
        busy_mode,
        attachments,
        attachment_analysis_token: extract_attachment_token_from_json(val),
        mutation_blocked,
        include_visuals,
        focus_context,
        prior_user_prompt: None,
        viewer: PrivateDataViewer::default(),
    }
}

pub(super) async fn relay_upstream_chat_stream(
    upstream: &crate::upstream::UpstreamClient,
    payload: &Value,
    auth: &SafeAuthHeaders,
) -> UpstreamStreamResult {
    relay_upstream_chat_stream_live(upstream, payload, auth, None)
        .await
        .0
}

/// Skip the extra upstream LLM `/chat/question-form` round-trip (4-5s) when the operator's
/// target record or deterministic tier is already explicitly bound (`t0`/`t1`, live focus context,
/// or explicit operational record IDs like `INC-1001`, `CVE-2024-*`, `CS-*`, `CHG-*`, `APR-*`).
pub(super) fn can_skip_semantic_question_form(req: &ParsedStreamRequest) -> bool {
    if req.tier.eq_ignore_ascii_case("t0") || req.tier.eq_ignore_ascii_case("t1") {
        return true;
    }
    if req.focus_context.is_some() {
        return true;
    }
    let sn = req.selected_node.trim();
    if !sn.is_empty() && !sn.eq_ignore_ascii_case("active-scope") && sn.contains('/') {
        return true;
    }
    let upper = req.prompt.to_ascii_uppercase();
    for prefix in ["INC-", "CVE-", "CS-", "CHG-", "APR-", "RULE-"] {
        if let Some(pos) = upper.find(prefix) {
            let after = &upper[pos + prefix.len()..];
            if after
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_alphanumeric())
            {
                return true;
            }
        }
    }
    // Clear, structured operational domain queries already resolve deterministically
    // without burning 3.5s waiting on a remote LLM /chat/question-form pre-call.
    let p = req.prompt.trim();
    if is_handover_prompt(p)
        || is_operational_alert_prompt(p)
        || is_inventory_summary_prompt(p)
        || is_resource_group_prompt(p)
        || is_rule_prompt(p)
        || is_security_prompt(p)
        || is_resource_state_prompt(p)
        || is_change_or_freshness_prompt(p)
        || is_iam_identity_prompt(p)
        || is_governance_rag_prompt(p)
    {
        return true;
    }
    let low = p.to_ascii_lowercase();
    let clear_ops_domain = [
        "인시던트",
        "장애",
        "비용",
        "구독",
        "취약점",
        "에이전트",
        "승인",
        "감사",
        "리소스",
        "연동",
        "트러블",
        "incident",
        "cost",
        "finops",
        "subscription",
        "vulnerability",
        "agent",
        "approval",
        "audit",
        "resource",
        "integration",
    ];
    clear_ops_domain
        .iter()
        .any(|kw| p.contains(kw) || low.contains(kw))
}

const QUESTION_FORM_DEADLINE: Duration = Duration::from_millis(2500);

pub(super) struct SemanticQuestionFormReceipt {
    pub(super) form: Option<SemanticQuestionForm>,
    pub(super) model: Option<String>,
    pub(super) usage: Option<Value>,
    pub(super) prompt: Option<Value>,
}

/// Call upstream operator-service `POST /chat/question-form` to compile ANY operator
/// natural-language question into a schema-validated `SemanticQuestionForm` grounded in the
/// complete observed PostgreSQL ontology catalog (bounded 2.5s timeout, graceful fallback on error).
/// Always preserves actual upstream `model` and `usage` telemetry whenever the LLM was invoked.
pub(super) async fn fetch_semantic_question_form(
    upstream: &crate::upstream::UpstreamClient,
    auth: &SafeAuthHeaders,
    prompt: &str,
    catalog: &CatalogSnapshot,
    history_summary: &str,
) -> Option<SemanticQuestionFormReceipt> {
    let base_url = upstream.base_url();
    let full_url = format!("{}/chat/question-form", base_url.trim_end_matches('/'));
    let uri = full_url.parse::<Uri>().ok()?;
    let payload = json!({
        "prompt": prompt,
        "history_summary": history_summary,
        "catalog": catalog.to_compact_json()
    });
    let resolved_auth = match &auth.authorization {
        Some(a) => Some(a.clone()),
        None => upstream.resolve_effective_auth(None).await,
    };
    let mut builder = Request::builder()
        .method(Method::POST)
        .uri(uri)
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::ACCEPT, "application/json");
    if let Some(a) = &resolved_auth {
        builder = builder.header(header::AUTHORIZATION, a.as_str());
    }
    if let Some(sess) = &auth.local_session {
        builder = builder.header("x-fdai-local-session", sess.as_str());
    }
    let req = builder
        .body(Full::new(Bytes::from(payload.to_string())))
        .ok()?;
    // One deadline for the whole call: the answer waits for it, and the evidence path works without
    // a form, so a slow form must not hold the first text longer than this.
    let bytes = tokio::time::timeout(QUESTION_FORM_DEADLINE, async {
        let resp = shared_http_client().request(req).await.ok()?;
        if !resp.status().is_success() {
            return None;
        }
        Some(resp.into_body().collect().await.ok()?.to_bytes())
    })
    .await
    .ok()??;
    let v: Value = serde_json::from_slice(&bytes).ok()?;
    let model = v
        .get("model")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);
    let usage = v.get("usage").filter(|u| u.is_object()).cloned();
    let prompt = v.get("prompt").filter(|p| p.is_object()).cloned();
    let form = if v.get("available").and_then(Value::as_bool).unwrap_or(false) {
        v.get("form")
            .and_then(|fv| serde_json::to_string(fv).ok())
            .and_then(|raw| parse_and_validate_question_form(&raw, catalog))
    } else {
        None
    };
    if form.is_none() && model.is_none() && usage.is_none() {
        return None;
    }
    Some(SemanticQuestionFormReceipt { form, model, usage, prompt })
}

/// Bounded Read-Only Autonomous Investigation Tools bundle executed alongside primary DB evidence.
#[derive(Default)]
pub(super) struct AutonomousToolBundle {
    pub(super) network_report: Option<NetworkDeepPostureReport>,
    pub(super) k8s_report: Option<K8sWorkloadPostureReport>,
    pub(super) arg_health_summary: Option<String>,
    pub(super) service_health_summary: Option<String>,
    /// Open alert counts (`ack_summary`), read only when the question is about alerts.
    pub(super) open_alerts: Option<Value>,
    pub(super) memory_block: String,
    pub(super) memory_version: u64,
    pub(super) tool_cards: Vec<Value>,
    pub(super) extra_identifiers: Vec<String>,
}

/// Build the combined `(evidence_context, verification_context, VClaimInput, fail_closed_markdown)`
/// sent to `POST /chat/stream`:
/// - Prepends `[VERIFIED ABSENCE RECEIPT]` and `[EPISTEMIC CONTRACT]` at the TOP of `evidence_context`
///   so length truncation can never drop epistemic or absence rules (`prepend_epistemic_header`).
/// - Preserves `AbsenceProofReceipt` on compound queries (`has_absent_concepts`).
/// - Bounds `allowed_identifiers` to `MAX_VCLAIM_ALLOWED_IDENTIFIERS` and excludes unverified user `selected_node`.
pub(super) fn build_epistemic_and_verification_payload(
    req: &ParsedStreamRequest,
    ev: &ChatDbEvidence,
    semantic_form: Option<&SemanticQuestionForm>,
    catalog: Option<&CatalogSnapshot>,
    prior_identifiers: &[String],
    focus_ledger: Option<&crate::repos::chat_focus_resolver::FocusLedgerEvidence>,
) -> (String, Value, VClaimInput, String) {
    let base_ctx = build_upstream_evidence_context(req, ev);
    // "Resources" means Azure resources. The ontology also holds history and catalog nodes.
    let azure_total = super::part4_friendly_safe_summary_fallba::azure_or_all_resources(ev);
    let is_en_ep =
        is_english_dominant_prompt(&req.prompt) || is_english_dominant_prompt(&req.raw_prompt);
    let freshest_obs_iso =
        select_freshest_observation_iso(&ev.newest_resource_updated_at, &ev.latest_snapshot_at);
    let snapshot_kst = if !freshest_obs_iso.is_empty() {
        if is_en_ep {
            crate::repos::chat::format_iso_utc_to_kst_en(freshest_obs_iso)
        } else {
            format_iso_utc_to_kst(freshest_obs_iso)
        }
    } else if !ev.latest_audit_at.is_empty() {
        if is_en_ep {
            crate::repos::chat::format_iso_utc_to_kst_en(&ev.latest_audit_at)
        } else {
            format_iso_utc_to_kst(&ev.latest_audit_at)
        }
    } else {
        catalog.map(|c| c.snapshot_kst.clone()).unwrap_or_else(|| {
            if is_en_ep {
                String::from("latest measured snapshot")
            } else {
                String::from("현재 실측 스냅샷")
            }
        })
    };

    let is_code_sec_topic = is_code_security_prompt(&req.prompt)
        || focus_ledger.is_some_and(|fl| fl.classification.domain_kind == "code_finding");
    let all_absent_are_non_resource_ledgers = semantic_form.is_some_and(|f| {
        !f.absent_catalog_types.is_empty()
            && f.absent_catalog_types
                .iter()
                .all(|t| fdai_domain_core::chat_focus_grounding::is_non_resource_concept_label(t))
    });
    let has_explicit_absent_azure_resource = semantic_form.is_some_and(|f| {
        f.absent_catalog_types
            .iter()
            .any(|t| !fdai_domain_core::chat_focus_grounding::is_non_resource_concept_label(t))
    });
    let is_iam_topic =
        is_iam_identity_prompt(&req.prompt) || ev.rbac_identity.total_role_assignments > 0;
    // Zero matching resources proves nothing about a ledger that is not a resource, such as cost.
    let keywords_name_only_ledgers = semantic_form.is_none()
        && !ev.keywords.is_empty()
        && ev
            .keywords
            .iter()
            .all(|k| fdai_domain_core::chat_focus_grounding::is_non_resource_concept_label(k));
    let suppress_resource_absence = focus_ledger.is_some_and(|fl| {
        fdai_domain_core::chat_focus_grounding::should_suppress_resource_absence_receipt(
            &fl.classification,
            fl.ledger_found,
        )
    }) || (is_code_sec_topic
        && !ev.code_security_findings.is_empty())
        || (is_iam_topic && !has_explicit_absent_azure_resource)
        || is_clean_conversational_or_meta_prompt(&req.prompt)
        || all_absent_are_non_resource_ledgers
        || keywords_name_only_ledgers;

    let fallback_epistemic = detect_epistemic_request_fallback(&req.prompt);
    let raw_epistemic_mode = if let Some(form) = semantic_form {
        let m = form.epistemic_mode(ev.matched_resources.len());
        if m == EpistemicMode::ObservedFact {
            fallback_epistemic.unwrap_or(m)
        } else {
            m
        }
    } else if let Some(fb) = fallback_epistemic {
        fb
    } else if !ev.keywords.is_empty() && ev.matched_resources.is_empty() && !ev.keyword_matched {
        EpistemicMode::VerifiedAbsence
    } else {
        EpistemicMode::ObservedFact
    };
    let prompt_lc_for_ep = req.prompt.to_ascii_lowercase();
    let explicit_inference_ask = req.prompt.contains("추론")
        || req.prompt.contains("예측")
        || req.prompt.contains("전망")
        || prompt_lc_for_ep.contains("infer")
        || prompt_lc_for_ep.contains("forecast")
        || prompt_lc_for_ep.contains("predict");
    let has_measured_code_sec = is_code_sec_topic
        && (!ev.code_security_findings.is_empty()
            || focus_ledger.is_some_and(|fl| {
                fl.classification.domain_kind == "code_finding" && fl.ledger_found
            }));
    let iam_named_account_inference = is_iam_topic
        && !ev.rbac_identity.display_name_available
        && (prompt_lc_for_ep.contains("admin")
            || req.prompt.contains("관리자")
            || req.prompt.contains("이외")
            || req.prompt.contains("외에")
            || req.prompt.contains("말고")
            || prompt_lc_for_ep.contains("besides")
            || prompt_lc_for_ep.contains("other than"));
    let epistemic_mode = if iam_named_account_inference
        && raw_epistemic_mode != EpistemicMode::OntologyForecast
    {
        EpistemicMode::OntologyInference
    } else if suppress_resource_absence && raw_epistemic_mode == EpistemicMode::VerifiedAbsence {
        EpistemicMode::ObservedFact
    } else if has_measured_code_sec
        && raw_epistemic_mode == EpistemicMode::OntologyInference
        && !explicit_inference_ask
    {
        EpistemicMode::ObservedFact
    } else {
        raw_epistemic_mode
    };

    let has_absent_concepts = !suppress_resource_absence
        && semantic_form.is_some_and(|f| {
            f.absent_catalog_types
                .iter()
                .any(|t| !fdai_domain_core::chat_focus_grounding::is_non_resource_concept_label(t))
        });
    // Never trigger VerifiedAbsence contradiction checks on Inference/Forecast turns or non-resource ledgers;
    // those turns actively reason over operational ledgers/ontology links rather than asserting 0-match absence.
    let absence_verified = !suppress_resource_absence
        && (epistemic_mode == EpistemicMode::VerifiedAbsence
            || (!matches!(
                epistemic_mode,
                EpistemicMode::OntologyInference | EpistemicMode::OntologyForecast
            ) && has_absent_concepts
                && semantic_form.is_some_and(|f| f.matched_catalog_types.is_empty())
                && ev.matched_resources.is_empty()));

    let requested_concepts: Vec<String> = semantic_form
        .map(|f| {
            if !f.absent_catalog_types.is_empty() {
                f.absent_catalog_types.clone()
            } else {
                f.requested_concepts.clone()
            }
        })
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| ev.keywords.clone());

    let absence_receipt = if !suppress_resource_absence && (absence_verified || has_absent_concepts)
    {
        let related_counts: Vec<(String, i64)> = semantic_form
            .map(|f| {
                f.related_observed_types
                    .iter()
                    .map(|ty| {
                        let cnt = ev
                            .resource_type_counts
                            .iter()
                            .find(|(t, _)| t.eq_ignore_ascii_case(ty))
                            .map_or(0, |(_, c)| *c);
                        (ty.clone(), cnt)
                    })
                    .filter(|(_, c)| *c > 0)
                    .collect()
            })
            .unwrap_or_default();
        Some(AbsenceProofReceipt {
            requested_concepts: requested_concepts.clone(),
            scanned_total_resources: azure_total,
            observed_type_count: ev.resource_type_counts.len(),
            related_observed_types: related_counts,
            snapshot_kst: snapshot_kst.clone(),
            execution_authority: false,
        })
    } else {
        None
    };

    // Prepend focus ledger evidence + epistemic contract + absence receipt + typo normalization at the TOP
    let mut prepend_epistemic_header = String::new();
    if let Some(fl) = focus_ledger {
        if !fl.evidence_block.is_empty() {
            prepend_epistemic_header.push_str(&fl.evidence_block);
            prepend_epistemic_header.push('\n');
        }
    }
    if !req.typo_corrections.is_empty() {
        let corr_str = req
            .typo_corrections
            .iter()
            .map(|(f, t)| format!("{f} -> {t}"))
            .collect::<Vec<_>>()
            .join(", ");
        prepend_epistemic_header.push_str(&format!(
            "[INPUT TYPO NORMALIZATION: {corr_str} | original_question=\"{}\"]\n",
            req.raw_prompt.replace('"', "'")
        ));
    }
    if let Some(ref rec) = absence_receipt {
        prepend_epistemic_header.push_str(&rec.to_prompt_block());
        prepend_epistemic_header.push('\n');
    }
    let is_en_contract =
        is_english_dominant_prompt(&req.prompt) || is_english_dominant_prompt(&req.raw_prompt);
    let now_unix_s = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0_i64, |d| d.as_secs() as i64);
    let newest_iso_for_stale =
        select_freshest_observation_iso(&ev.newest_resource_updated_at, &ev.latest_snapshot_at);
    let stale_meta = compute_snapshot_age_and_status(newest_iso_for_stale, now_unix_s);
    let snapshot_stale = stale_meta.is_some_and(|(_, st)| st != "fresh");
    let snapshot_age_minutes = stale_meta.map(|(m, _)| m);
    if let Some(stale_warn) =
        compute_snapshot_staleness_warning(newest_iso_for_stale, now_unix_s, is_en_contract)
    {
        prepend_epistemic_header.push_str(&stale_warn);
        prepend_epistemic_header.push('\n');
    }
    let contract_block =
        build_epistemic_prompt_contract_localized(epistemic_mode, &snapshot_kst, is_en_contract);
    if !contract_block.is_empty() {
        prepend_epistemic_header.push_str(contract_block.trim());
        prepend_epistemic_header.push_str("\n\n");
    }
    prepend_epistemic_header.push_str(super::ledger_census_context::INFERENCE_CONFIDENCE_CONTRACT);
    prepend_epistemic_header.push('\n');
    if is_en_contract {
        prepend_epistemic_header.push_str(
            "[LANGUAGE CONTRACT]\n- The operator asked in English. Write the ENTIRE response strictly in clear, natural English (headings, verdict, observations, inference, and next checks; zero Korean characters).\n- Do not use em-dashes (—) or raw internal verification codes.\n\n",
        );
    } else {
        prepend_epistemic_header.push_str(
            "[LANGUAGE CONTRACT]\n- 운영자가 한국어로 질문했습니다. 리소스 식별자·고유명사를 제외한 모든 제목·판정·관측·추론 설명을 자연스러운 한국어로 작성하세요.\n- 영문 내부 라벨(Measured Evidence 등), 원시 검증 코드, em-dash(—)를 사용하지 마세요.\n\n",
        );
    }
    let ctx = format!("{prepend_epistemic_header}{base_ctx}");

    // Build bounded deterministic 3-Slot budgeted EvidenceWhitelist (768 cap):
    // - Slot 1 (up to 384, guaranteed priority): focus_ledger, code_security_findings, incidents,
    //   prior_identifiers, matched_resources, state_anomalies
    // - Slot 2 (up to 192 dedicated budget): key_workload_states, scoped_rg_resources, observed_rules
    // - Slot 3 (remaining budget up to 768): observed_resource_groups, resource_type_counts, matched_links
    let mut allowed: Vec<String> = Vec::new();
    let push_slot_id = |buf: &mut Vec<String>, cap: usize, s: &str| {
        let trimmed = s.trim();
        if trimmed.is_empty() || buf.len() >= cap {
            return;
        }
        // For long Azure ARM / ontology paths (>96 chars), register the trailing leaf segment FIRST
        // so `.chars().take(96)` can never chop off the real resource name (e.g. `aks-slot1-core`).
        if trimmed.contains('/') {
            if let Some(leaf) = trimmed.rsplit('/').next() {
                let leaf_t: String = leaf.trim().chars().take(96).collect();
                if leaf_t.len() >= 2
                    && buf.len() < cap
                    && !buf.iter().any(|x| x.eq_ignore_ascii_case(&leaf_t))
                {
                    buf.push(leaf_t);
                }
            }
        }
        if buf.len() >= cap {
            return;
        }
        let t: String = trimmed.chars().take(96).collect();
        if !t.is_empty() && !buf.iter().any(|x| x.eq_ignore_ascii_case(&t)) {
            buf.push(t);
        }
    };

    // === Slot 1 (Primary focus / high-signal operational findings, cap = 384) ===
    let slot1_cap = VCLAIM_SLOT1_PRIMARY_CAP.min(MAX_VCLAIM_ALLOWED_IDENTIFIERS);
    if let Some(fl) = focus_ledger {
        for fid in &fl.observed_identifiers {
            push_slot_id(&mut allowed, slot1_cap, fid);
        }
    }
    for f in &ev.code_security_findings {
        push_slot_id(&mut allowed, slot1_cap, &f.issue_id);
        for adv in &f.advisory_ids {
            push_slot_id(&mut allowed, slot1_cap, adv);
        }
        push_slot_id(&mut allowed, slot1_cap, &f.rule_id);
        push_slot_id(&mut allowed, slot1_cap, &f.package_name);
        if !f.package_name.is_empty() && !f.package_version.is_empty() {
            push_slot_id(
                &mut allowed,
                slot1_cap,
                &format!("{}=={}", f.package_name, f.package_version),
            );
        }
        push_slot_id(&mut allowed, slot1_cap, &f.package_version);
        push_slot_id(&mut allowed, slot1_cap, &f.fixed_version);
        push_slot_id(&mut allowed, slot1_cap, &f.repo);
        let norm_fp = f
            .file_path
            .trim()
            .trim_start_matches("./")
            .trim_start_matches('/');
        push_slot_id(&mut allowed, slot1_cap, &f.file_path);
        if !norm_fp.is_empty() {
            push_slot_id(&mut allowed, slot1_cap, norm_fp);
            if let Some(leaf) = norm_fp.rsplit('/').next() {
                if !leaf.is_empty() {
                    push_slot_id(&mut allowed, slot1_cap, leaf);
                }
            }
        }
        for tok in extract_code_security_identifier_tokens(&f.title)
            .into_iter()
            .chain(extract_code_security_identifier_tokens(&f.remediation))
        {
            push_slot_id(&mut allowed, slot1_cap, &tok);
        }
    }
    for t in &ev.census.named_targets {
        push_slot_id(&mut allowed, slot1_cap, &t.name);
        for i in &t.incidents {
            push_slot_id(&mut allowed, slot1_cap, &i.incident_number);
        }
        for c in &t.changes {
            push_slot_id(&mut allowed, slot1_cap, &c.target_id);
        }
    }
    for (name, _) in ev
        .census
        .resources_by_subscription
        .iter()
        .take(super::ledger_census_context::LISTED_SUBSCRIPTIONS)
    {
        push_slot_id(&mut allowed, slot1_cap, name);
    }
    for g in ev.census.approval_groups.iter().flatten() {
        push_slot_id(&mut allowed, slot1_cap, &g.rule_id);
        push_slot_id(&mut allowed, slot1_cap, &g.action_type);
    }
    // Every rule the answer is shown by violation count. A rule that is listed but missing here
    // makes a correct answer look invented and costs a full rewrite.
    for (rule_id, _, _) in ev.rule_finding_counts.iter().take(LISTED_RULE_VIOLATIONS) {
        push_slot_id(&mut allowed, slot1_cap, rule_id);
    }
    for inc in &ev.incidents {
        push_slot_id(&mut allowed, slot1_cap, &inc.incident_number);
        push_slot_id(&mut allowed, slot1_cap, &inc.correlation_id);
        push_slot_id(&mut allowed, slot1_cap, &inc.target_resource);
        push_slot_id(
            &mut allowed,
            slot1_cap,
            &short_resource_id(&inc.target_resource),
        );
    }
    // DOC-09: Register retrieved uploaded/catalog governance document IDs & doc nodes in V-CLAIM Slot 1
    for kd in ev.rag_documents.iter().take(24) {
        push_slot_id(&mut allowed, slot1_cap, &kd.doc_id);
        if !kd.doc_id.trim().is_empty() {
            push_slot_id(
                &mut allowed,
                slot1_cap,
                &format!("doc:{}", kd.doc_id.trim()),
            );
        }
        if !kd.title.trim().is_empty() {
            push_slot_id(&mut allowed, slot1_cap, &kd.title);
        }
    }
    for u in &ev.rbac_identity.user_principals {
        push_slot_id(&mut allowed, slot1_cap, &u.principal_id);
        let short_pid: String = u.principal_id.chars().take(8).collect();
        push_slot_id(&mut allowed, slot1_cap, &short_pid);
        if !u.display_name.is_empty() {
            push_slot_id(&mut allowed, slot1_cap, &u.display_name);
        }
        for rname in &u.role_names {
            push_slot_id(&mut allowed, slot1_cap, rname);
        }
        for sc in &u.scopes {
            push_slot_id(&mut allowed, slot1_cap, sc);
        }
    }
    for pid in prior_identifiers {
        push_slot_id(&mut allowed, slot1_cap, pid);
    }
    for r in &ev.matched_resources {
        push_slot_id(&mut allowed, slot1_cap, &r.id);
        push_slot_id(&mut allowed, slot1_cap, &r.name);
        push_slot_id(&mut allowed, slot1_cap, &short_resource_id(&r.id));
        push_slot_id(&mut allowed, slot1_cap, &r.object_type);
    }
    for r in &ev.state_anomalies {
        push_slot_id(&mut allowed, slot1_cap, &r.id);
        push_slot_id(&mut allowed, slot1_cap, &r.name);
        push_slot_id(&mut allowed, slot1_cap, &short_resource_id(&r.id));
        push_slot_id(&mut allowed, slot1_cap, &r.resource_type);
        push_slot_id(&mut allowed, slot1_cap, &r.resource_group);
    }

    // === Slot 2 (Core domain ledgers: workloads, scoped RG resources, rules, +192 dedicated cap) ===
    let slot2_cap = allowed
        .len()
        .saturating_add(VCLAIM_SLOT2_DOMAIN_CAP)
        .min(MAX_VCLAIM_ALLOWED_IDENTIFIERS);
    for r in ev
        .key_workload_states
        .iter()
        .chain(ev.scoped_rg_resources.iter())
    {
        push_slot_id(&mut allowed, slot2_cap, &r.id);
        push_slot_id(&mut allowed, slot2_cap, &r.name);
        push_slot_id(&mut allowed, slot2_cap, &short_resource_id(&r.id));
        push_slot_id(&mut allowed, slot2_cap, &r.resource_type);
        push_slot_id(&mut allowed, slot2_cap, &r.resource_group);
    }
    for rule in &ev.observed_rules {
        push_slot_id(&mut allowed, slot2_cap, &rule.rule_id);
        push_slot_id(&mut allowed, slot2_cap, &rule.resource_type);
    }

    // === Slot 3 (Remaining budget up to 768: RGs, resource types, ontology links) ===
    for rg in &ev.observed_resource_groups {
        push_slot_id(&mut allowed, MAX_VCLAIM_ALLOWED_IDENTIFIERS, &rg.id);
        push_slot_id(&mut allowed, MAX_VCLAIM_ALLOWED_IDENTIFIERS, &rg.name);
    }
    for (ty, _) in &ev.resource_type_counts {
        push_slot_id(&mut allowed, MAX_VCLAIM_ALLOWED_IDENTIFIERS, ty);
        // An answer may shorten "compute.vm-run-command" to "vm-run-command".
        if let Some((_, short)) = ty.rsplit_once('.') {
            push_slot_id(&mut allowed, MAX_VCLAIM_ALLOWED_IDENTIFIERS, short);
        }
    }
    for l in &ev.matched_links {
        push_slot_id(&mut allowed, MAX_VCLAIM_ALLOWED_IDENTIFIERS, &l.from_id);
        push_slot_id(&mut allowed, MAX_VCLAIM_ALLOWED_IDENTIFIERS, &l.to_id);
        push_slot_id(
            &mut allowed,
            MAX_VCLAIM_ALLOWED_IDENTIFIERS,
            &short_resource_id(&l.from_id),
        );
        push_slot_id(
            &mut allowed,
            MAX_VCLAIM_ALLOWED_IDENTIFIERS,
            &short_resource_id(&l.to_id),
        );
    }
    // Only whitelist selected_node if it actually exists in observed evidence (prevent client poisoning)
    let selected_node_observed_in_ev = !req.selected_node.is_empty()
        && allowed
            .iter()
            .any(|id| id.eq_ignore_ascii_case(&req.selected_node));
    if selected_node_observed_in_ev {
        push_slot_id(
            &mut allowed,
            MAX_VCLAIM_ALLOWED_IDENTIFIERS,
            &req.selected_node,
        );
    }

    let mut unmeasured_axes: Vec<String> = Vec::new();
    if ev.focus_cost_export_count == 0 {
        unmeasured_axes.push(String::from("cost"));
    }
    let prompt_lc_axes = req.prompt.to_ascii_lowercase();
    let asks_live_metrics = prompt_lc_axes.contains("latency")
        || prompt_lc_axes.contains("p99")
        || prompt_lc_axes.contains("p95")
        || prompt_lc_axes.contains("p50")
        || prompt_lc_axes.contains("iops")
        || prompt_lc_axes.contains("qps")
        || prompt_lc_axes.contains("rps")
        || prompt_lc_axes.contains("cpu utilization")
        || prompt_lc_axes.contains("memory utilization")
        || req.prompt.contains("사용률")
        || req.prompt.contains("응답 시간")
        || req.prompt.contains("지연 시간")
        || req.prompt.contains("실시간");
    if asks_live_metrics {
        unmeasured_axes.push(String::from("metrics"));
    }

    let fail_closed_markdown = build_friendly_safe_summary_fallback(
        req,
        ev,
        focus_ledger,
        epistemic_mode,
        absence_receipt.as_ref(),
        &snapshot_kst,
        &[],
    );

    // A relationship, or a state change somewhere in the estate, is not evidence of a cause.
    let causal_evidence_present = focus_ledger.is_some_and(|fl| fl.ledger_found);
    let shown_resources = ev.matched_resources.len();
    let rules_truncated =
        usize::try_from(ev.rules_total.max(0)).unwrap_or(0) > ev.observed_rules.len();
    let workload_truncated = ev.state_lists_cut();
    let evidence_truncated = rules_truncated
        || workload_truncated
        || ev.code_security_findings.len() > 6
        || ev.matched_resources.len() > 6
        || ev.incidents_open_total > 6;
    let expected_language_en = Some(
        is_english_dominant_prompt(&req.prompt) || is_english_dominant_prompt(&req.raw_prompt),
    );

    // An answer about a named target states that target's own incidents, not the ledger total.
    let authoritative_incidents = (!ev
        .census
        .named_targets
        .iter()
        .any(|t| t.incidents_total.is_some_and(|n| n > 0)))
    .then_some(ev.incidents_open_total);

    let v_in = VClaimInput {
        epistemic_mode: epistemic_mode.slug().to_string(),
        absence_verified,
        requested_concepts: requested_concepts.clone(),
        allowed_identifiers: allowed.clone(),
        authoritative_total_resources: Some(azure_total),
        authoritative_failed_resources: Some(ev.failed_resources_total),
        authoritative_resource_groups: Some(ev.resource_groups_total),
        authoritative_incidents,
        unmeasured_axes: unmeasured_axes.clone(),
        snapshot_kst: snapshot_kst.clone(),
        causal_evidence_present,
        evidence_truncated,
        shown_count: if shown_resources > 0 {
            Some(shown_resources)
        } else {
            None
        },
        // The matches are capped and their complete count is not read, so no total is claimed.
        total_matching_count: None,
        expected_language_en,
        snapshot_stale,
        snapshot_age_minutes,
    };

    let verification_context = json!({
        "epistemic_mode": v_in.epistemic_mode,
        "absence_verified": v_in.absence_verified,
        "requested_concepts": v_in.requested_concepts,
        "allowed_identifiers": v_in.allowed_identifiers,
        "authoritative_total_resources": azure_total,
        "authoritative_failed_resources": ev.failed_resources_total,
        "authoritative_resource_groups": ev.resource_groups_total,
        "authoritative_incidents": v_in.authoritative_incidents,
        "unmeasured_axes": v_in.unmeasured_axes,
        "snapshot_kst": v_in.snapshot_kst,
        "causal_evidence_present": v_in.causal_evidence_present,
        "evidence_truncated": v_in.evidence_truncated,
        "shown_count": v_in.shown_count,
        "total_matching_count": v_in.total_matching_count,
        "expected_language_en": v_in.expected_language_en,
        "snapshot_stale": v_in.snapshot_stale,
        "snapshot_age_minutes": v_in.snapshot_age_minutes
    });

    (ctx, verification_context, v_in, fail_closed_markdown)
}

pub(super) fn epistemic_mode_label_en(mode: EpistemicMode) -> &'static str {
    match mode {
        EpistemicMode::ObservedFact => "Observed Facts",
        EpistemicMode::VerifiedAbsence => "Verified Absence",
        EpistemicMode::OntologyInference => "Ontology Inference",
        EpistemicMode::OntologyForecast => "Ontology Forecast",
        EpistemicMode::Conversational => "Conversational",
        EpistemicMode::UserIdentityBoundary => "Identity Boundary",
        EpistemicMode::ReadOnlyMutationBlock => "Read-Only Boundary",
        EpistemicMode::UnmeasuredBoundary => "Unmeasured Boundary",
    }
}
