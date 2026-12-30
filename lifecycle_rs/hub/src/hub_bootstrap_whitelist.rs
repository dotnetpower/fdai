//! Deterministic pre-deploy and post-deploy Azure network, Private Endpoint, DNS,
//! and firewall whitelist manifest builder for Lifecycle Hub `/setup`.
//!
//! Produces a single source of truth across ACA, AKS, Managed/Self-hosted PostgreSQL,
//! `public` / `private-backends` / `full-private` network profiles, and Always-on
//! Lifecycle Hub deployments so operators can review and export firewall/whitelist
//! rules for enterprise network teams without leaking secrets.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::hub_bootstrap_cloud::{cached_cloud_endpoints, CloudEndpoints};
use crate::hub_bootstrap_egress::EgressProfile;
use crate::hub_bootstrap_naming::PlannedResourceName;
use crate::hub_bootstrap_observe::ObserveProfile;

/// Observed network metadata emitted by `deploy-console-azure.sh` or
/// `deploy-lifecycle-hub-azure.sh` on completion (strictly non-secret).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NetworkActuals {
    #[serde(default)]
    pub console_fqdn: Option<String>,
    #[serde(default)]
    pub hub_fqdn: Option<String>,
    #[serde(default)]
    pub aca_default_domain: Option<String>,
    #[serde(default)]
    pub aca_static_ip: Option<String>,
    #[serde(default)]
    pub aca_outbound_ips: Vec<String>,
    #[serde(default)]
    pub aks_fqdn: Option<String>,
    #[serde(default)]
    pub aks_private_fqdn: Option<String>,
    #[serde(default)]
    pub aks_outbound_ips: Vec<String>,
    #[serde(default)]
    pub aks_console_lb_ip: Option<String>,
    #[serde(default)]
    pub vnet_cidr: Option<String>,
    #[serde(default)]
    pub subnet_cidrs: BTreeMap<String, String>,
    #[serde(default)]
    pub storage_type: Option<String>,
    #[serde(default)]
    pub private_endpoints: BTreeMap<String, PeActual>,
    #[serde(default)]
    pub owner_role_handoff: Option<OwnerRoleHandoff>,
    /// Command that links the private Console zone to the hub VNet, when the deployer could not.
    #[serde(default)]
    pub hub_dns_link_cli: Option<String>,
    /// Commands that give the identities of FDAI the roles that the deployer could not give.
    #[serde(default)]
    pub pending_access_cli: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OwnerRoleHandoff {
    #[serde(default)]
    pub assigned: bool,
    /// The deployer had no Microsoft Graph access, so nobody can sign in before `grant_cli` runs.
    #[serde(default)]
    pub app_setup_required: bool,
    /// The Console still needs its sign-in app or client secret, so the run has to be continued once
    /// after `grant_cli`.
    #[serde(default)]
    pub continue_required: bool,
    #[serde(default)]
    pub entra_app_id: Option<String>,
    #[serde(default)]
    pub entra_app_name: Option<String>,
    #[serde(default)]
    pub service_principal_id: Option<String>,
    #[serde(default)]
    pub owner_role_id: Option<String>,
    #[serde(default)]
    pub assigned_principal_id: Option<String>,
    #[serde(default)]
    pub grant_cli: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PeActual {
    #[serde(default)]
    pub ips: Vec<String>,
    #[serde(default)]
    pub fqdns: Vec<String>,
}

/// Parse `FDAI_NETWORK_ACTUALS_JSON={...}` marker emitted by Azure deploy scripts.
#[must_use]
pub fn extract_network_actuals(output: &str) -> Option<NetworkActuals> {
    const PREFIX: &str = "FDAI_NETWORK_ACTUALS_JSON=";
    for line in output.lines().rev() {
        let trimmed = line.trim();
        if let Some(raw_json) = trimmed.strip_prefix(PREFIX) {
            if let Ok(parsed) = serde_json::from_str::<NetworkActuals>(raw_json.trim()) {
                return Some(parsed);
            }
        }
    }
    None
}

pub struct NetworkWhitelistInput<'a> {
    pub install_target: &'a str,
    pub runtime_platform: &'a str,
    pub database_placement: &'a str,
    pub region: &'a str,
    pub resource_group: &'a str,
    pub network_access_mode: &'a str,
    pub private_dns_mode: &'a str,
    pub private_dns_rg: Option<&'a str>,
    pub vnet_name: Option<&'a str>,
    pub vnet_cidr: Option<&'a str>,
    pub console_allowed_cidrs: Option<&'a str>,
    pub egress: &'a EgressProfile,
    pub edition: &'a str,
    /// Upper bound of what FDAI can read. It is not the scope that FDAI observes.
    pub observe: &'a ObserveProfile,
    pub release_hub_url: &'a str,
    pub hub_app_name: Option<&'a str>,
    pub planned_resources: &'a [PlannedResourceName],
    pub actuals: Option<&'a NetworkActuals>,
}

/// Planned names by resource key, for the architecture diagram.
fn resource_names(input: &NetworkWhitelistInput<'_>) -> Value {
    let mut names: serde_json::Map<String, Value> =
        input.planned_resources.iter().map(|r| (r.key.clone(), json!(r.name))).collect();
    names.insert(String::from("hub_app"), json!(input.hub_app_name));
    Value::Object(names)
}

#[derive(Clone, Debug, Default)]
struct DerivedSubnets {
    vnet_cidr_display: String,
    vnet_cidr_resolved: bool,
    aca_subnet_cidr: String,
    aks_subnet_cidr: String,
    pe_subnet_cidr: String,
}

fn parse_ipv4_cidr(raw: &str) -> Option<(u32, u8)> {
    let (ip_str, pref_str) = raw.trim().split_once('/')?;
    let prefix: u8 = pref_str.parse().ok()?;
    if !(16..=25).contains(&prefix) {
        return None;
    }
    let parts: Vec<u32> = ip_str
        .split('.')
        .map(|p| p.parse::<u32>().ok())
        .collect::<Option<Vec<_>>>()?;
    if parts.len() != 4 || parts.iter().any(|&o| o > 255) {
        return None;
    }
    let val = (parts[0] << 24) | (parts[1] << 16) | (parts[2] << 8) | parts[3];
    let mask = (!0u32).checked_shl(32 - u32::from(prefix)).unwrap_or(0);
    if (val & mask) != val {
        return None;
    }
    Some((val, prefix))
}

fn format_ipv4(val: u32) -> String {
    format!(
        "{}.{}.{}.{}",
        (val >> 24) & 0xff,
        (val >> 16) & 0xff,
        (val >> 8) & 0xff,
        val & 0xff
    )
}

fn derive_subnets(
    vnet_cidr: Option<&str>,
    is_aca: bool,
    actuals: Option<&NetworkActuals>,
) -> DerivedSubnets {
    let effective_cidr = actuals
        .and_then(|a| a.vnet_cidr.as_deref())
        .or(vnet_cidr)
        .map(str::trim)
        .filter(|s| !s.is_empty());

    if let Some(raw) = effective_cidr {
        if let Some((base, prefix)) = parse_ipv4_cidr(raw) {
            let aca = actuals
                .and_then(|a| a.subnet_cidrs.get("subnet_aca").cloned())
                .unwrap_or_else(|| format!("{}/26", format_ipv4(base)));
            let aks = actuals
                .and_then(|a| a.subnet_cidrs.get("subnet_aks").cloned())
                .unwrap_or_else(|| {
                    if prefix <= 24 {
                        format!("{}/25", format_ipv4(base))
                    } else {
                        raw.to_string()
                    }
                });
            let pe = actuals
                .and_then(|a| a.subnet_cidrs.get("subnet_pe").cloned())
                .unwrap_or_else(|| {
                    if is_aca {
                        format!("{}/26", format_ipv4(base.saturating_add(64)))
                    } else if prefix <= 24 {
                        format!("{}/26", format_ipv4(base.saturating_add(128)))
                    } else {
                        String::from("N/A (/25 VNet)")
                    }
                });
            return DerivedSubnets {
                vnet_cidr_display: raw.to_string(),
                vnet_cidr_resolved: true,
                aca_subnet_cidr: aca,
                aks_subnet_cidr: aks,
                pe_subnet_cidr: pe,
            };
        }
    }

    DerivedSubnets {
        vnet_cidr_display: String::from("auto /24 (selected at deploy)"),
        vnet_cidr_resolved: false,
        aca_subnet_cidr: String::from("<VNet>/26 (.0-.63)"),
        aks_subnet_cidr: String::from("<VNet>/25 (.0-.127)"),
        pe_subnet_cidr: if is_aca {
            String::from("<VNet+64>/26 (.64-.127)")
        } else {
            String::from("<VNet+128>/26 (.128-.191)")
        },
    }
}

pub(crate) fn find_planned<'a>(rows: &'a [PlannedResourceName], key: &str) -> Option<&'a str> {
    rows.iter()
        .find(|r| r.key == key)
        .map(|r| r.name.as_str())
}

fn extract_host_from_url(url: &str) -> String {
    let trimmed = url.trim();
    let no_scheme = trimmed
        .strip_prefix("https://")
        .or_else(|| trimmed.strip_prefix("http://"))
        .unwrap_or(trimmed);
    let authority = no_scheme
        .split(['/', '?', '#'])
        .next()
        .unwrap_or(no_scheme);
    let host_port = authority.rsplit('@').next().unwrap_or(authority);
    if let Some(rest) = host_port.strip_prefix('[') {
        return rest.split(']').next().unwrap_or(rest).to_string();
    }
    host_port.split(':').next().unwrap_or(host_port).to_string()
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn rule_row(
    id: &str,
    direction: &str,
    source_group: &str,
    source: &str,
    source_ko: &str,
    target_resource: &str,
    purpose: &str,
    purpose_ko: &str,
    fqdns: Vec<String>,
    ip_or_cidr: &str,
    service_tag: &str,
    protocol_ports: &str,
    lifecycle: &str,
    resolution: &str,
    notes: &str,
    notes_ko: &str,
) -> Value {
    json!({
        "id": id,
        "direction": direction,
        "source_group": source_group,
        "source": source,
        "source_ko": source_ko,
        "target_resource": target_resource,
        "purpose": purpose,
        "purpose_ko": purpose_ko,
        "fqdns": fqdns,
        "ip_or_cidr": ip_or_cidr,
        "service_tag": service_tag,
        "protocol_ports": protocol_ports,
        "lifecycle": lifecycle,
        "resolution": resolution,
        "notes": notes,
        "notes_ko": notes_ko,
    })
}

/// Build the complete pre-deploy or post-deploy network & firewall whitelist manifest.
#[must_use]
pub fn build_network_whitelist_manifest(input: &NetworkWhitelistInput<'_>) -> Value {
    build_network_whitelist_manifest_for_cloud(input, &cached_cloud_endpoints())
}

/// Build the complete pre-deploy or post-deploy network & firewall whitelist manifest for an explicit Azure cloud.
#[must_use]
pub fn build_network_whitelist_manifest_for_cloud(
    input: &NetworkWhitelistInput<'_>,
    cloud: &CloudEndpoints,
) -> Value {
    let arm_host = cloud.arm_host();
    let graph_host = cloud.graph_host();
    let aad_host = cloud.active_directory_host();
    let is_hub_target = input.install_target == "lifecycle-hub";
    let is_aca = is_hub_target || input.runtime_platform == "container-apps";
    let is_self_pg = input.database_placement != "postgres-flex";
    let is_private_backends = input.network_access_mode == "private-backends";
    let is_full_private = input.network_access_mode == "full-private";
    let is_private = is_private_backends || is_full_private;
    // Ingress is internal for every new private installation. `full-private` also closes the AKS
    // API server, so only the API rules below test `is_full_private` alone.
    let is_internal = input.egress.internal_ingress(input.network_access_mode);
    let stage = if input.actuals.is_some() {
        "post-deploy"
    } else {
        "pre-deploy"
    };
    let release_hub_host = extract_host_from_url(input.release_hub_url);
    let dns_rg = if input.private_dns_mode == "existing" {
        input
            .private_dns_rg
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("(existing central DNS RG)")
    } else {
        input.resource_group
    };

    let subnets = derive_subnets(input.vnet_cidr, is_aca, input.actuals);
    let vnet_name = input
        .vnet_name
        .filter(|s| !s.trim().is_empty())
        .or_else(|| find_planned(input.planned_resources, "vnet"))
        .unwrap_or("auto");
    let acr_name = find_planned(input.planned_resources, "acr").unwrap_or("crfdaiconsole");
    let sa_name = find_planned(input.planned_resources, "storage_account").unwrap_or("stfdaipg");
    let pg_name = find_planned(input.planned_resources, "postgres").unwrap_or("psql-fdai-console");
    let ca_console = find_planned(input.planned_resources, "ca_console").unwrap_or("ca-fdai-console-v1");
    let ca_operator = find_planned(input.planned_resources, "ca_operator").unwrap_or("ca-fdai-operator-api");
    let ca_core = find_planned(input.planned_resources, "ca_core").unwrap_or("ca-fdai-core");
    let ca_postgres = find_planned(input.planned_resources, "ca_postgres").unwrap_or("ca-fdai-postgres");
    let aks_cluster = find_planned(input.planned_resources, "aks_cluster").unwrap_or("aks-fdai-console");
    let subnet_aca = find_planned(input.planned_resources, "subnet_aca").unwrap_or("snet-fdai-aca");
    let subnet_pe = find_planned(input.planned_resources, "subnet_pe").unwrap_or("snet-fdai-pe");
    let subnet_aks = find_planned(input.planned_resources, "subnet_aks").unwrap_or("snet-fdai-aks");
    let hub_app = input.hub_app_name.unwrap_or("ca-fdai-lifecycle-hub");

    let mut private_endpoints: Vec<Value> = Vec::new();
    let mut rules: Vec<Value> = Vec::new();
    let mut resource_endpoints: BTreeMap<String, Value> = BTreeMap::new();
    let mut dns_notes: Vec<Value> = Vec::new();

    if is_hub_target {
        // Always-on Lifecycle Hub (ACA) — supports public, private-backends, and full-private.
        let hub_fqdn = input
            .actuals
            .and_then(|a| a.hub_fqdn.clone())
            .unwrap_or_else(|| format!("{hub_app}.<random>.{}.azurecontainerapps.io", input.region));
        let hub_res = if input.actuals.and_then(|a| a.hub_fqdn.as_ref()).is_some() {
            "observed"
        } else {
            "dynamic-at-deploy"
        };
        let hub_ip = input
            .actuals
            .and_then(|a| a.aca_static_ip.as_deref())
            .unwrap_or(if is_internal {
                "ACA Internal VNet ILB Static IP"
            } else {
                "Azure Managed ACA Ingress IP"
            });
        let hub_inbound_src_tag = if is_internal {
            "VirtualNetwork / Corporate VPN / Bastion"
        } else {
            input
                .console_allowed_cidrs
                .filter(|s| !s.trim().is_empty())
                .unwrap_or("Internet / Corporate IP")
        };
        rules.push(rule_row(
            "hub-inbound-https",
            "inbound",
            "operator",
            if is_internal {
                "Corporate VNet / VPN / Bastion operator browser"
            } else {
                "Operator browser / corporate network"
            },
            if is_internal {
                "사내 VNet / VPN / Bastion 운영자 브라우저"
            } else {
                "운영자 브라우저 / 사내망"
            },
            hub_app,
            "Lifecycle Hub HTTPS UI & API",
            "상시 Lifecycle Hub HTTPS 접속",
            vec![hub_fqdn.clone()],
            hub_ip,
            hub_inbound_src_tag,
            "TCP 443 -> 8080",
            "always-on",
            hub_res,
            if is_internal {
                "Internal ACA load balancer: reachable only inside VNet / peered VPN; Private DNS Zone for ACA defaultDomain required."
            } else {
                "Deploy starts fail-closed until Entra Operator Auth is bound in Phase 2."
            },
            if is_internal {
                "ACA 내부 부하 분산 장치(ILB): VNet/VPN 내부에서만 접근 가능하며 ACA 기본 도메인 Private DNS Zone이 필요합니다."
            } else {
                "2단계 Entra 운영자 인증 연결 전까지 안전 잠금(fail-closed) 대기 상태입니다."
            },
        ));
        if is_self_pg {
            rules.push(rule_row(
                "hub-storage-files",
                if is_private { "internal" } else { "outbound" },
                if is_private { "runtime-internal" } else { "runtime-outbound" },
                hub_app,
                "상시 Lifecycle Hub (ACA)",
                "Azure Files (/state)",
                "Durable Hub state volume mount",
                "상시 Hub 상태 파일 스토리지 마운트 (/state)",
                vec![String::from("<storage-account>.file.core.windows.net")],
                if is_private { &subnets.pe_subnet_cidr } else { "Azure Storage region range" },
                if is_private { "Private Endpoint (VirtualNetwork)" } else { "Storage" },
                "TCP 445 (SMB)",
                "always-on",
                "dynamic-at-deploy",
                if is_private {
                    "Bound via Storage File Private Endpoint (privatelink.file.core.windows.net); public network access disabled."
                } else {
                    "Public ACA + Azure Files mount (switch to private-backends/full-private to bind Storage Private Endpoint)."
                },
                if is_private {
                    "Storage File Private Endpoint(privatelink.file.core.windows.net)로 연동되며 공용 네트워크 접근이 차단됩니다."
                } else {
                    "Public ACA + Azure Files 구성입니다(Private Endpoint 연동 시 private-backends 또는 full-private 선택)."
                },
            ));
            if is_private {
                private_endpoints.push(json!({
                    "key": "pe_file",
                    "target_service": "Azure Files (Hub /state)",
                    "group_id": "file",
                    "dns_zone": "privatelink.file.core.windows.net",
                    "subnet": subnet_pe,
                    "subnet_cidr": subnets.pe_subnet_cidr,
                    "dns_rg": dns_rg,
                }));
            }
        } else {
            rules.push(rule_row(
                "hub-managed-pg",
                if is_private { "internal" } else { "outbound" },
                if is_private { "runtime-internal" } else { "runtime-outbound" },
                hub_app,
                "상시 Lifecycle Hub (ACA)",
                "Managed PostgreSQL Flexible Server",
                "Hub PostgreSQL state store",
                "상시 Hub 관리형 PostgreSQL 연결",
                vec![String::from("<pg-server>.postgres.database.azure.com")],
                if is_private { &subnets.pe_subnet_cidr } else { "Azure PostgreSQL region range" },
                if is_private { "Private Endpoint (VirtualNetwork)" } else { "Sql / AzureCloud" },
                "TCP 5432 (TLS)",
                "always-on",
                "dynamic-at-deploy",
                if is_private {
                    "Bound via PostgreSQL Private Endpoint (privatelink.postgres.database.azure.com) with TLS (sslmode=require) and public-access=None."
                } else {
                    "TLS (sslmode=require) enforced."
                },
                if is_private {
                    "PostgreSQL Private Endpoint(privatelink.postgres.database.azure.com) 및 TLS(sslmode=require)로 연결되며 공용 접근이 차단됩니다."
                } else {
                    "TLS(sslmode=require) 연결이 강제됩니다."
                },
            ));
            if is_private {
                private_endpoints.push(json!({
                    "key": "pe_postgres",
                    "target_service": "Managed PostgreSQL Flexible Server (Hub)",
                    "group_id": "postgresqlServer",
                    "dns_zone": "privatelink.postgres.database.azure.com",
                    "subnet": subnet_pe,
                    "subnet_cidr": subnets.pe_subnet_cidr,
                    "dns_rg": dns_rg,
                }));
            }
        }
        if is_private {
            private_endpoints.push(json!({
                "key": "pe_acr",
                "target_service": "Azure Container Registry (Hub, when building from source)",
                "group_id": "registry",
                "dns_zone": "privatelink.azurecr.io",
                "subnet": subnet_pe,
                "subnet_cidr": subnets.pe_subnet_cidr,
                "dns_rg": dns_rg,
            }));
            dns_notes.push(json!({
                "en": format!("Private DNS Zones (privatelink.file.core.windows.net / privatelink.postgres.database.azure.com / privatelink.azurecr.io) are linked to Hub VNet '{vnet_name}' (DNS RG: {dns_rg})."),
                "ko": format!("Private DNS Zone(privatelink.file.core.windows.net / privatelink.postgres.database.azure.com / privatelink.azurecr.io)이 상시 Hub VNet '{vnet_name}'에 연결됩니다(DNS RG: {dns_rg})."),
            }));
            if is_internal {
                dns_notes.push(json!({
                    "en": format!("The internal Hub creates or updates the ACA environment defaultDomain Private DNS Zone (* and @ -> ACA ILB static IP) in DNS RG '{dns_rg}'."),
                    "ko": format!("내부 전용 상시 Hub는 ACA 기본 도메인 Private DNS Zone(* 및 @ -> ACA ILB 사설 IP)을 DNS RG '{dns_rg}'에 등록합니다."),
                }));
            }
        } else {
            dns_notes.push(json!({
                "en": "Always-on Lifecycle Hub is configured in Public ACA mode (switch to private-backends or full-private for VNet + Private Endpoints).",
                "ko": "상시 Lifecycle Hub가 Public ACA 모드로 설정되었습니다(VNet/Private Endpoint 구성 시 private-backends 또는 full-private 선택).",
            }));
        }
        rules.push(rule_row(
            "hub-release-hub",
            "outbound",
            "runtime-outbound",
            hub_app,
            "상시 Lifecycle Hub (ACA)",
            "Release Hub",
            "Signed catalog & release manifest pull",
            "서명된 Release Hub 카탈로그·릴리스 조회",
            vec![release_hub_host.clone()],
            "Public HTTPS",
            "Internet",
            "TCP 443",
            "always-on",
            "deterministic",
            "Pull-only signed catalog synchronization.",
            "서명된 카탈로그 Pull 동기화 전용입니다.",
        ));
        rules.push(rule_row(
            "hub-entra-auth",
            "outbound",
            "runtime-outbound",
            hub_app,
            "상시 Lifecycle Hub (ACA)",
            "Microsoft Entra ID",
            "Operator OIDC sign-in & JWKS validation",
            "운영자 Entra OIDC 로그인 및 JWKS 토큰 검증",
            vec![
                String::from(aad_host),
                String::from(graph_host),
            ],
            "Azure Entra global IPs",
            "AzureActiveDirectory",
            "TCP 443",
            "always-on",
            "deterministic",
            "Required once Phase 2 Entra operator auth is bound.",
            "2단계 Entra 운영자 인증 활성화 시 필수입니다.",
        ));
        rules.push(rule_row(
            "hub-deploy-host",
            "outbound",
            "deploy-host",
            "Deploy host (fdai-hub / Jumpbox)",
            "배포 호스트 (fdai-hub / Jumpbox)",
            "Azure ARM & Release Hub",
            "Provision ACA, ACR, Storage/PG, Private Endpoints and verify readiness",
            "ACA·ACR·스토리지/PG·Private Endpoint 프로비저닝 및 준비 상태 검증",
            vec![
                String::from(arm_host),
                String::from(aad_host),
                release_hub_host.clone(),
            ],
            "Azure Control Plane",
            "AzureResourceManager",
            "TCP 443",
            "deploy-only",
            "deterministic",
            "Only needed during initial deploy or Phase 2 Entra binding.",
            "초기 배포 및 2단계 Entra 바인딩 시점에만 필요합니다.",
        ));

        rules.extend(crate::hub_bootstrap_egress::egress_rules(input, cloud, &release_hub_host));

        let hub_subnet_plan = if is_private {
            json!({
                "vnet_enabled": true,
                "vnet_name": vnet_name,
                "vnet_cidr": subnets.vnet_cidr_display,
                "subnets": [
                    { "key": "subnet_aca", "name": subnet_aca, "cidr": subnets.aca_subnet_cidr, "purpose": "ACA Infrastructure" },
                    { "key": "subnet_pe", "name": subnet_pe, "cidr": subnets.pe_subnet_cidr, "purpose": "Private Endpoints" },
                ],
                "aks_overlay": null,
            })
        } else {
            json!({
                "vnet_enabled": false,
                "vnet_name": null,
                "vnet_cidr": null,
                "subnets": [],
                "aks_overlay": null,
            })
        };

        return json!({
            "schema_version": "fdai.network-whitelist.v1",
            "stage": stage,
            "install_target": input.install_target,
            "runtime_platform": "container-apps",
            "database_placement": input.database_placement,
            "region": input.region,
            "resource_group": input.resource_group,
            "network_access_mode": input.network_access_mode,
            "private_dns_mode": if is_private { input.private_dns_mode } else { "none" },
            "private_dns_rg": if is_private { Some(dns_rg) } else { None::<&str> },
            "resource_names": resource_names(input),
            "console_ingress": if is_internal { "internal" } else { "public" },
            "egress": crate::hub_bootstrap_egress::egress_summary(input.egress, input.network_access_mode),
            "subnet_plan": hub_subnet_plan,
            "private_endpoints": private_endpoints,
            "rules": rules,
            "resource_endpoints": resource_endpoints,
            "dns_notes": dns_notes,
        });
    }

    // =========================================================================
    // Console Deployment (ACA or AKS x Self-hosted or Managed PG x 3 Net modes)
    // =========================================================================
    let vnet_enabled = !is_aca || is_self_pg || is_private || input.vnet_name.is_some() || input.vnet_cidr.is_some();
    let app_source_en = if is_aca {
        format!("ACA subnet ({subnet_aca}: {})", subnets.aca_subnet_cidr)
    } else {
        format!("AKS nodes ({subnet_aks}: {}) & Pods (10.44.0.0/16)", subnets.aks_subnet_cidr)
    };
    let app_source_ko = if is_aca {
        format!("ACA 서브넷 ({subnet_aca}: {})", subnets.aca_subnet_cidr)
    } else {
        format!("AKS 노드 ({subnet_aks}: {}) · Pod (10.44.0.0/16)", subnets.aks_subnet_cidr)
    };

    // 1. Subnet plan
    let mut subnet_rows = Vec::new();
    if vnet_enabled {
        if is_aca {
            subnet_rows.push(json!({
                "key": "subnet_aca",
                "name": subnet_aca,
                "cidr": subnets.aca_subnet_cidr,
                "purpose": "ACA Environment (delegated Microsoft.App/environments)",
                "purpose_ko": "ACA 인프라 전용 (Microsoft.App/environments 위임)",
            }));
            if is_self_pg || is_private {
                subnet_rows.push(json!({
                    "key": "subnet_pe",
                    "name": subnet_pe,
                    "cidr": subnets.pe_subnet_cidr,
                    "purpose": "Private Endpoints (Azure Files / ACR / Key Vault / PostgreSQL NIC IPs)",
                    "purpose_ko": "Private Endpoint 전용 (Files · ACR · Key Vault · PostgreSQL 사설 IP)",
                }));
            }
        } else {
            subnet_rows.push(json!({
                "key": "subnet_aks",
                "name": subnet_aks,
                "cidr": subnets.aks_subnet_cidr,
                "purpose": "AKS worker nodes (Azure CNI Overlay + Cilium)",
                "purpose_ko": "AKS 워커 노드 전용 (Azure CNI Overlay + Cilium)",
            }));
            if is_private {
                subnet_rows.push(json!({
                    "key": "subnet_pe",
                    "name": subnet_pe,
                    "cidr": subnets.pe_subnet_cidr,
                    "purpose": "Private Endpoints (ACR / Key Vault / PostgreSQL NIC IPs)",
                    "purpose_ko": "Private Endpoint 전용 (ACR · Key Vault · PostgreSQL 사설 IP)",
                }));
            }
        }
    }

    // 2. Private Endpoints & Private DNS inventory
    let storage_type = input
        .actuals
        .and_then(|a| a.storage_type.as_deref())
        .unwrap_or("NfsAzureFile");
    let has_pe_file = is_aca && is_self_pg;
    if has_pe_file {
        let pe_name = find_planned(input.planned_resources, "pe_file").unwrap_or("pe-fdai-pg-file");
        let psc_name = find_planned(input.planned_resources, "pe_file_psc").unwrap_or("psc-fdai-pg-file");
        let dns_link = find_planned(input.planned_resources, "private_dns_link").unwrap_or("link-fdai-file");
        let sa_fqdn = format!("{sa_name}.file.core.windows.net");
        let pe_act = input.actuals.and_then(|a| a.private_endpoints.get("pe_file"));
        let assigned_ips = pe_act.map(|p| p.ips.clone()).unwrap_or_default();
        let port_str = if storage_type == "AzureFile" {
            "TCP 445 (SMB)"
        } else {
            "TCP 2049 (NFS)"
        };
        let ip_disp = if !assigned_ips.is_empty() {
            assigned_ips.join(", ")
        } else {
            format!("{} (1 private IP)", subnets.pe_subnet_cidr)
        };
        private_endpoints.push(json!({
            "key": "pe_file",
            "kind": "private-endpoint",
            "pe_name": pe_name,
            "psc_name": psc_name,
            "target_resource": sa_name,
            "target_type": "Azure Files (PostgreSQL volume)",
            "target_type_ko": "Azure Files (PostgreSQL 영구 볼륨)",
            "group_id": "file",
            "subnet_name": subnet_pe,
            "subnet_cidr": subnets.pe_subnet_cidr,
            "ip_count": 1,
            "assigned_ips": assigned_ips,
            "dns_zone": "privatelink.file.core.windows.net",
            "dns_rg": dns_rg,
            "dns_link_name": dns_link,
            "fqdns": [sa_fqdn.clone()],
            "ports": port_str,
            "public_access_disabled": true,
        }));
        rules.push(rule_row(
            "pe-azure-files",
            "internal",
            "runtime-pe",
            &app_source_en,
            &app_source_ko,
            &format!("{pe_name} -> {sa_name}"),
            "Self-hosted PostgreSQL persistent volume over Private Endpoint",
            "자체 호스팅 PostgreSQL 영구 스토리지 PE 마운트",
            vec![sa_fqdn.clone()],
            &ip_disp,
            "VirtualNetwork",
            port_str,
            "always-on",
            if pe_act.is_some() { "observed" } else { "dynamic-at-deploy" },
            "Default NfsAzureFile requires TCP 2049 (not 445). SMB fallback uses TCP 445.",
            "기본 NfsAzureFile은 TCP 2049(NFS)가 필수입니다(445만 열면 실패). SMB fallback 시 TCP 445 사용.",
        ));
        resource_endpoints.insert(
            String::from("storage_account"),
            json!({ "fqdn": sa_fqdn, "ports": port_str, "via_pe": true }),
        );
        resource_endpoints.insert(
            String::from("pe_file"),
            json!({ "fqdn": "privatelink.file.core.windows.net", "ports": port_str, "via_pe": true }),
        );
    }

    let acr_fqdn = format!("{acr_name}.azurecr.io");
    let acr_data_fqdn = format!("{acr_name}.{}.data.azurecr.io", input.region);
    if is_private {
        let pe_name = find_planned(input.planned_resources, "pe_acr").unwrap_or("pe-fdai-acr");
        let psc_name = find_planned(input.planned_resources, "pe_acr_psc").unwrap_or("psc-fdai-acr");
        let dns_link = find_planned(input.planned_resources, "dns_link_acr").unwrap_or("link-fdai-acr");
        let pe_act = input.actuals.and_then(|a| a.private_endpoints.get("pe_acr"));
        let assigned_ips = pe_act.map(|p| p.ips.clone()).unwrap_or_default();
        let ip_disp = if !assigned_ips.is_empty() {
            assigned_ips.join(", ")
        } else {
            format!("{} (2 private IPs: API + data)", subnets.pe_subnet_cidr)
        };
        private_endpoints.push(json!({
            "key": "pe_acr",
            "kind": "private-endpoint",
            "pe_name": pe_name,
            "psc_name": psc_name,
            "target_resource": acr_name,
            "target_type": "Azure Container Registry (ACR)",
            "target_type_ko": "컨테이너 레지스트리 (ACR)",
            "group_id": "registry",
            "subnet_name": subnet_pe,
            "subnet_cidr": subnets.pe_subnet_cidr,
            "ip_count": 2,
            "assigned_ips": assigned_ips,
            "dns_zone": "privatelink.azurecr.io",
            "dns_rg": dns_rg,
            "dns_link_name": dns_link,
            "fqdns": [acr_fqdn.clone(), acr_data_fqdn.clone()],
            "ports": "TCP 443",
            "public_access_disabled": true,
        }));
        rules.push(rule_row(
            "pe-acr-pull",
            "internal",
            "runtime-pe",
            &app_source_en,
            &app_source_ko,
            &format!("{pe_name} -> {acr_name}"),
            "Private container image pull (API + regional data endpoint)",
            "ACR 프라이빗 이미지 Pull (API + 리전 데이터 엔드포인트 2개 IP)",
            vec![acr_fqdn.clone(), acr_data_fqdn.clone()],
            &ip_disp,
            "VirtualNetwork",
            "TCP 443",
            "always-on",
            if pe_act.is_some() { "observed" } else { "dynamic-at-deploy" },
            "ACR PE allocates 2 private IPs (login API + *.data.azurecr.io). Public access is disabled.",
            "ACR PE는 로그인 API와 *.data.azurecr.io용 사설 IP 2개를 할당하며 Public 접근은 차단됩니다.",
        ));
        resource_endpoints.insert(
            String::from("pe_acr"),
            json!({ "fqdn": "privatelink.azurecr.io", "ports": "TCP 443 (2 IPs)", "via_pe": true }),
        );
    } else {
        rules.push(rule_row(
            "acr-public-pull",
            "outbound",
            "runtime-outbound",
            &app_source_en,
            &app_source_ko,
            acr_name,
            "Container image pull from target ACR",
            "대상 ACR에서 컨테이너 이미지 Pull",
            vec![acr_fqdn.clone(), acr_data_fqdn.clone()],
            "Azure ACR regional IPs",
            "AzureContainerRegistry",
            "TCP 443",
            "always-on",
            "deterministic",
            "Both login server and *.data.azurecr.io must be reachable for layer pulls.",
            "이미지 레이어 Pull을 위해 로그인 서버와 *.data.azurecr.io 모두 허용해야 합니다.",
        ));
    }
    resource_endpoints.insert(
        String::from("acr"),
        json!({ "fqdn": acr_fqdn, "ports": "TCP 443", "via_pe": is_private }),
    );

    // Key Vault holds the application secrets in every network mode.
    let kv_name = find_planned(input.planned_resources, "key_vault").unwrap_or("kv-fdai");
    let kv_fqdn = format!("{kv_name}.vault.azure.net");
    if is_private {
        let pe_name = find_planned(input.planned_resources, "pe_key_vault").unwrap_or("pep-fdai-kv");
        let psc_name = find_planned(input.planned_resources, "pe_key_vault_psc").unwrap_or("psc-fdai-kv");
        let dns_link = find_planned(input.planned_resources, "dns_link_key_vault").unwrap_or("link-fdai-kv");
        let pe_act = input.actuals.and_then(|a| a.private_endpoints.get("pe_key_vault"));
        let assigned_ips = pe_act.map(|p| p.ips.clone()).unwrap_or_default();
        let ip_disp = if !assigned_ips.is_empty() {
            assigned_ips.join(", ")
        } else {
            format!("{} (1 private IP)", subnets.pe_subnet_cidr)
        };
        private_endpoints.push(json!({
            "key": "pe_key_vault",
            "kind": "private-endpoint",
            "pe_name": pe_name,
            "psc_name": psc_name,
            "target_resource": kv_name,
            "target_type": "Azure Key Vault (application secrets)",
            "target_type_ko": "Azure Key Vault (애플리케이션 시크릿)",
            "group_id": "vault",
            "subnet_name": subnet_pe,
            "subnet_cidr": subnets.pe_subnet_cidr,
            "ip_count": 1,
            "assigned_ips": assigned_ips,
            "dns_zone": "privatelink.vaultcore.azure.net",
            "dns_rg": dns_rg,
            "dns_link_name": dns_link,
            "fqdns": [kv_fqdn.clone()],
            "ports": "TCP 443",
            "public_access_disabled": true,
        }));
        rules.push(rule_row(
            "pe-key-vault",
            "internal",
            "runtime-pe",
            &app_source_en,
            &app_source_ko,
            &format!("{pe_name} -> {kv_name}"),
            "Application secrets read by managed identity over Private Endpoint",
            "관리 ID로 애플리케이션 시크릿 조회 (Private Endpoint 경유)",
            vec![kv_fqdn.clone()],
            &ip_disp,
            "VirtualNetwork",
            "TCP 443",
            "always-on",
            if pe_act.is_some() { "observed" } else { "dynamic-at-deploy" },
            "Public access is disabled. Each identity can read only the secrets assigned to it (Key Vault Secrets User per secret).",
            "Public 접근은 차단됩니다. 각 관리 ID는 자신에게 할당된 시크릿만 읽습니다(시크릿별 Key Vault Secrets User).",
        ));
        resource_endpoints.insert(
            String::from("pe_key_vault"),
            json!({ "fqdn": "privatelink.vaultcore.azure.net", "ports": "TCP 443", "via_pe": true }),
        );
    } else {
        rules.push(rule_row(
            "key-vault-public",
            "outbound",
            "runtime-outbound",
            &app_source_en,
            &app_source_ko,
            kv_name,
            "Application secrets read by managed identity",
            "관리 ID로 애플리케이션 시크릿 조회",
            vec![kv_fqdn.clone()],
            "Azure Key Vault regional IPs",
            "AzureKeyVault",
            "TCP 443",
            "always-on",
            "deterministic",
            "Public mode uses the public vault endpoint. Azure RBAC limits each identity to its own secrets.",
            "Public 모드는 공용 자격 증명 모음 주소를 사용합니다. Azure RBAC로 각 관리 ID가 자신의 시크릿만 읽습니다.",
        ));
    }
    resource_endpoints.insert(
        String::from("key_vault"),
        json!({ "fqdn": kv_fqdn, "ports": "TCP 443", "via_pe": is_private }),
    );

    if !is_self_pg {
        let pg_fqdn = format!("{pg_name}.postgres.database.azure.com");
        if is_private {
            let pe_name = find_planned(input.planned_resources, "pe_postgres").unwrap_or("pe-fdai-pg");
            let psc_name = find_planned(input.planned_resources, "pe_postgres_psc").unwrap_or("psc-fdai-pg");
            let dns_link = find_planned(input.planned_resources, "dns_link_postgres").unwrap_or("link-fdai-pg");
            let pe_act = input.actuals.and_then(|a| a.private_endpoints.get("pe_postgres"));
            let assigned_ips = pe_act.map(|p| p.ips.clone()).unwrap_or_default();
            let ip_disp = if !assigned_ips.is_empty() {
                assigned_ips.join(", ")
            } else {
                format!("{} (1 private IP)", subnets.pe_subnet_cidr)
            };
            private_endpoints.push(json!({
                "key": "pe_postgres",
                "kind": "private-endpoint",
                "pe_name": pe_name,
                "psc_name": psc_name,
                "target_resource": pg_name,
                "target_type": "PostgreSQL Flexible Server",
                "target_type_ko": "관리형 PostgreSQL Flexible Server",
                "group_id": "postgresqlServer",
                "subnet_name": subnet_pe,
                "subnet_cidr": subnets.pe_subnet_cidr,
                "ip_count": 1,
                "assigned_ips": assigned_ips,
                "dns_zone": "privatelink.postgres.database.azure.com",
                "dns_rg": dns_rg,
                "dns_link_name": dns_link,
                "fqdns": [pg_fqdn.clone()],
                "ports": "TCP 5432 (TLS)",
                "public_access_disabled": true,
            }));
            rules.push(rule_row(
                "pe-managed-pg",
                "internal",
                "runtime-pe",
                &app_source_en,
                &app_source_ko,
                &format!("{pe_name} -> {pg_name}"),
                "Managed PostgreSQL over Private Endpoint (apps + in-VNet migration job)",
                "관리형 PostgreSQL PE 연결 (앱 + VNet 내부 마이그레이션 Job)",
                vec![pg_fqdn.clone()],
                &ip_disp,
                "VirtualNetwork",
                "TCP 5432 (TLS)",
                "always-on",
                if pe_act.is_some() { "observed" } else { "dynamic-at-deploy" },
                "Public access disabled; schema migration runs inside the VNet (no host port 5432 needed).",
                "Public 접근 차단됨 · 스키마 마이그레이션도 VNet 내부 Job으로 실행됩니다(배포 호스트 5432 불필요).",
            ));
            resource_endpoints.insert(
                String::from("pe_postgres"),
                json!({ "fqdn": "privatelink.postgres.database.azure.com", "ports": "TCP 5432", "via_pe": true }),
            );
        } else {
            rules.push(rule_row(
                "managed-pg-public-runtime",
                "outbound",
                "runtime-outbound",
                &app_source_en,
                &app_source_ko,
                pg_name,
                "Managed PostgreSQL Flexible Server (TLS required)",
                "관리형 PostgreSQL Flexible Server 연결 (TLS 필수)",
                vec![pg_fqdn.clone()],
                "Azure PostgreSQL regional IPs",
                "Sql / AzureCloud",
                "TCP 5432 (TLS)",
                "always-on",
                "deterministic",
                "Public mode allows Azure services firewall rule; switch to Private Backends to block public 5432.",
                "Public 모드입니다. 5432 공개 차단이 필요하면 Private Backends 또는 Full Private를 선택하세요.",
            ));
            rules.push(rule_row(
                "managed-pg-deploy-host",
                "outbound",
                "deploy-host",
                "Deploy host (fdai-hub / Jumpbox)",
                "배포 호스트 (fdai-hub / Jumpbox)",
                pg_name,
                "Public Managed PG temporary firewall IP check + psql migrations",
                "Public 관리형 PG 임시 방화벽 등록(ipify) 및 psql 마이그레이션",
                vec![pg_fqdn.clone(), String::from("api.ipify.org")],
                "Public HTTPS + PG 5432",
                "Internet",
                "TCP 443, TCP 5432",
                "deploy-only",
                "deterministic",
                "api.ipify.org is queried only in Public Managed PG mode to add a temporary firewall rule.",
                "Public 관리형 PG 모드에서만 임시 방화벽용 공인 IP 조회(api.ipify.org)와 psql 5432가 필요합니다.",
            ));
        }
        resource_endpoints.insert(
            String::from("postgres"),
            json!({ "fqdn": pg_fqdn, "ports": "TCP 5432 (TLS)", "via_pe": is_private }),
        );
    }

    // 3. Inbound (Operator -> Console) + Full-private ingress private DNS
    if is_aca {
        let console_fqdn = input
            .actuals
            .and_then(|a| a.console_fqdn.clone())
            .unwrap_or_else(|| format!("{ca_console}.<random>.{}.azurecontainerapps.io", input.region));
        let console_res = if input.actuals.and_then(|a| a.console_fqdn.as_ref()).is_some() {
            "observed"
        } else {
            "dynamic-at-deploy"
        };
        let inbound_src_en = if is_internal {
            String::from("Corporate VPN / ExpressRoute / Peered VNet")
        } else if is_private_backends {
            input
                .console_allowed_cidrs
                .filter(|s| !s.trim().is_empty())
                .map(|c| format!("Allowed operator CIDRs ({c})"))
                .unwrap_or_else(|| String::from("Operator browser (HTTPS; optional IP restriction)"))
        } else {
            String::from("Operator browser / corporate network")
        };
        let inbound_src_ko = if is_internal {
            String::from("사내 VPN / ExpressRoute / 피어링 VNet")
        } else if is_private_backends {
            input
                .console_allowed_cidrs
                .filter(|s| !s.trim().is_empty())
                .map(|c| format!("허용된 운영자 CIDR ({c})"))
                .unwrap_or_else(|| String::from("운영자 브라우저 (HTTPS · IP 제한 선택 가능)"))
        } else {
            String::from("운영자 브라우저 / 사내망")
        };
        let inbound_ip = if is_internal {
            input
                .actuals
                .and_then(|a| a.aca_static_ip.clone())
                .unwrap_or_else(|| format!("{} (ACA internal staticIp)", subnets.aca_subnet_cidr))
        } else {
            input
                .actuals
                .and_then(|a| a.aca_static_ip.clone())
                .unwrap_or_else(|| String::from("ACA external ingress IP (assigned at deploy)"))
        };
        if is_internal {
            let env_domain = input
                .actuals
                .and_then(|a| a.aca_default_domain.clone())
                .unwrap_or_else(|| format!("<random>.{}.azurecontainerapps.io", input.region));
            let static_ips = input
                .actuals
                .and_then(|a| a.aca_static_ip.clone())
                .map(|ip| vec![ip])
                .unwrap_or_default();
            private_endpoints.push(json!({
                "key": "aca_private_ingress",
                "kind": "private-ingress",
                "pe_name": format!("{}-ilb", find_planned(input.planned_resources, "aca_env").unwrap_or("cae-fdai")),
                "psc_name": "internal-load-balancer",
                "target_resource": ca_console,
                "target_type": "ACA Internal Ingress",
                "target_type_ko": "ACA 내부 전용 Ingress",
                "group_id": "managedEnvironments",
                "subnet_name": subnet_aca,
                "subnet_cidr": subnets.aca_subnet_cidr,
                "ip_count": 1,
                "assigned_ips": static_ips,
                "dns_zone": env_domain,
                "dns_rg": dns_rg,
                "dns_link_name": format!("link-{vnet_name}-aca"),
                "fqdns": [console_fqdn.clone()],
                "ports": "TCP 443 -> 5290",
                "public_access_disabled": true,
            }));
        }
        rules.push(rule_row(
            "console-inbound-https",
            "inbound",
            "operator",
            &inbound_src_en,
            &inbound_src_ko,
            ca_console,
            "FDAI Console HTTPS web UI & API (Easy Auth OIDC)",
            "FDAI Console HTTPS 웹 접속 및 API (Entra Easy Auth)",
            vec![
                console_fqdn.clone(),
                format!("*.{}.azurecontainerapps.io", input.region),
            ],
            &inbound_ip,
            if is_internal { "VirtualNetwork" } else { "Internet / Corporate IP" },
            "TCP 443 -> 5290",
            "always-on",
            console_res,
            if is_internal {
                "Internal-only ACA environment; reachable only over VNet/VPN/ExpressRoute."
            } else {
                "Exact ACA domain suffix is assigned by Azure on environment creation."
            },
            if is_internal {
                "내부 전용 ACA 환경입니다. VNet/VPN/ExpressRoute를 통해서만 접속 가능합니다."
            } else {
                "ACA 랜덤 도메인 접미사는 환경 생성 시 Azure가 발급하며 4단계에서 확정됩니다."
            },
        ));
        resource_endpoints.insert(
            String::from("ca_console"),
            json!({ "fqdn": console_fqdn, "ports": "TCP 443 -> 5290", "via_pe": is_internal }),
        );

        // ACA East-West internal apps
        rules.push(rule_row(
            "aca-internal-east-west",
            "internal",
            "runtime-internal",
            &format!("{ca_console} / {ca_operator}"),
            &format!("{ca_console} / {ca_operator}"),
            &format!("{ca_operator}, {ca_core}"),
            "Internal ACA Envoy service-to-service HTTPS calls",
            "ACA 내부 서비스 간 HTTPS 통신 (Envoy 내부 TLS 경유)",
            vec![
                format!("https://{ca_operator}.internal.<aca-default-domain> (target :8010)"),
                format!("https://{ca_core}.internal.<aca-default-domain> (target :8014)"),
            ],
            &subnets.aca_subnet_cidr,
            "VirtualNetwork",
            "TCP 443 -> 8010, TCP 443 -> 8014 (TLS)",
            "always-on",
            "deterministic",
            "Internal-only ACA HTTPS ingress; never exposed publicly.",
            "ACA 내부 전용 HTTPS Ingress이며 외부로 노출되지 않습니다.",
        ));
        resource_endpoints.insert(
            String::from("ca_operator"),
            json!({ "fqdn": format!("https://{ca_operator}.internal.<aca-default-domain>"), "ports": "TCP 443 -> 8010", "via_pe": false }),
        );
        resource_endpoints.insert(
            String::from("ca_core"),
            json!({ "fqdn": format!("https://{ca_core}.internal.<aca-default-domain>"), "ports": "TCP 443 -> 8014", "via_pe": false }),
        );

        if is_self_pg {
            rules.push(rule_row(
                "aca-internal-postgres",
                "internal",
                "runtime-internal",
                &format!("{ca_console}, {ca_operator}, {ca_core}, migrator"),
                &format!("{ca_console}, {ca_operator}, {ca_core}, 마이그레이션 Job"),
                ca_postgres,
                "Self-hosted PostgreSQL 16 (pgvector) internal TCP ingress",
                "자체 호스팅 PostgreSQL 16 (pgvector) 내부 TCP 통신",
                vec![format!("{ca_postgres}:5432")],
                &subnets.aca_subnet_cidr,
                "VirtualNetwork",
                "TCP 5432",
                "always-on",
                "deterministic",
                "Internal TCP ingress inside ACA environment only.",
                "ACA 환경 내부 전용 TCP 통신입니다.",
            ));
            resource_endpoints.insert(
                String::from("ca_postgres"),
                json!({ "fqdn": format!("{ca_postgres} (internal TCP)"), "ports": "TCP 5432", "via_pe": false }),
            );
        }
    } else {
        // AKS Inbound + Internal + Private Cluster API
        let console_lb = input
            .actuals
            .and_then(|a| a.aks_console_lb_ip.as_deref())
            .unwrap_or("ClusterIP (expose via HTTPS Ingress / AppGW)");
        let aks_api_fqdn = input
            .actuals
            .and_then(|a| {
                if is_full_private {
                    a.aks_private_fqdn.clone().or_else(|| a.aks_fqdn.clone())
                } else {
                    a.aks_fqdn.clone()
                }
            })
            .unwrap_or_else(|| {
                if is_full_private {
                    format!("{aks_cluster}-<random>.privatelink.{}.azmk8s.io", input.region)
                } else {
                    format!("{aks_cluster}-<random>.hcp.{}.azmk8s.io", input.region)
                }
            });
        if is_full_private {
            private_endpoints.push(json!({
                "key": "aks_private_api",
                "kind": "private-cluster",
                "pe_name": format!("{aks_cluster}-apiserver-pe"),
                "psc_name": "aks-private-cluster",
                "target_resource": aks_cluster,
                "target_type": "AKS Private API Server",
                "target_type_ko": "AKS 프라이빗 API 서버",
                "group_id": "management",
                "subnet_name": subnet_aks,
                "subnet_cidr": subnets.aks_subnet_cidr,
                "ip_count": 1,
                "assigned_ips": [],
                "dns_zone": format!("privatelink.{}.azmk8s.io", input.region),
                "dns_rg": "AKS managed node RG",
                "dns_link_name": "AKS auto-managed",
                "fqdns": [aks_api_fqdn.clone()],
                "ports": "TCP 443",
                "public_access_disabled": true,
            }));
        }
        rules.push(rule_row(
            "aks-console-inbound",
            "inbound",
            "operator",
            if is_internal { "Corporate VPN / Internal Ingress" } else { "Operator browser via HTTPS Ingress / AppGW" },
            if is_internal { "사내 VPN / 내부 HTTPS Ingress" } else { "운영자 브라우저 (HTTPS Ingress / AppGW 경유)" },
            "fdai-console-v1 (k8s Service)",
            "FDAI Console web UI & API behind HTTPS Ingress",
            "FDAI Console 웹/API 접속 (HTTPS Ingress 뒤 Service 80 -> 5290)",
            vec![String::from("fdai-console-v1.fdai.svc.cluster.local")],
            console_lb,
            if is_internal { "VirtualNetwork" } else { "Internet / Corporate IP" },
            "TCP 443 (Ingress) -> 80 -> 5290",
            "always-on",
            if input.actuals.and_then(|a| a.aks_console_lb_ip.as_ref()).is_some() { "observed" } else { "dynamic-at-deploy" },
            "Default AKS service is ClusterIP (port 80 -> 5290); front with HTTPS Ingress + Entra OIDC.",
            "기본 AKS Service는 ClusterIP(80->5290)입니다. 운영 노출 시 HTTPS Ingress + Entra OIDC를 앞단에 연결하세요.",
        ));
        rules.push(rule_row(
            "aks-internal-services",
            "internal",
            "runtime-internal",
            "AKS Pods (10.44.0.0/16)",
            "AKS Pod 대역 (10.44.0.0/16)",
            "fdai-operator, fdai-core, fdai-postgres (ClusterIP)",
            "In-cluster service traffic governed by Cilium NetworkPolicy",
            "클러스터 내부 서비스 통신 (Cilium NetworkPolicy 적용)",
            vec![
                String::from("fdai-operator-service.fdai.svc.cluster.local"),
                String::from("fdai-core-control-plane.fdai.svc.cluster.local"),
                if is_self_pg {
                    String::from("fdai-postgres.fdai.svc.cluster.local")
                } else {
                    String::from("kube-dns.kube-system.svc.cluster.local")
                },
            ],
            "Service 10.43.0.0/24 · Pod 10.44.0.0/16",
            "VirtualNetwork",
            if is_self_pg {
                "TCP 8010, TCP 8014, TCP 5432, UDP/TCP 53"
            } else {
                "TCP 8010, TCP 8014, UDP/TCP 53"
            },
            "always-on",
            "deterministic",
            "AKS self-hosted PG uses 32Gi Managed Disk PVC (no Azure Files PE / port 2049/445).",
            "AKS 자체 호스팅 PG는 Managed Disk PVC를 사용하므로 Azure Files PE(2049/445)가 필요 없습니다.",
        ));
        rules.push(rule_row(
            "aks-deploy-api-server",
            "outbound",
            "deploy-host",
            "Deploy host (fdai-hub / kubectl)",
            "배포 호스트 (fdai-hub / kubectl)",
            aks_cluster,
            "kubectl workload deploy & self-hosted PG migration exec",
            "kubectl 워크로드 배포 및 자체 호스팅 PG 마이그레이션 실행",
            vec![aks_api_fqdn.clone()],
            if is_full_private { "Private AKS API IP" } else { "AKS API Public IP" },
            if is_full_private { "VirtualNetwork" } else { "AzureCloud" },
            "TCP 443",
            "deploy-only",
            if input.actuals.and_then(|a| a.aks_fqdn.as_ref()).is_some() { "observed" } else { "dynamic-at-deploy" },
            if is_full_private {
                "Private cluster requires kubectl host inside VNet/VPN/Bastion."
            } else {
                "Required during deploy and upgrades via kubectl."
            },
            if is_full_private {
                "프라이빗 클러스터는 VNet/VPN/Bastion 내부 배포 호스트에서 443 접근이 필요합니다."
            } else {
                "배포 및 업그레이드 시 kubectl 실행에 필요합니다."
            },
        ));
        rules.push(rule_row(
            "aks-node-control-plane-tunnel",
            "outbound",
            "runtime-platform",
            &app_source_en,
            &app_source_ko,
            "AKS Control Plane (Konnectivity / Tunnel)",
            "Mandatory AKS node-to-control-plane tunnel & OIDC/NTP",
            "AKS 노드 ↔ 컨트롤 플레인 필수 터널 · Workload Identity OIDC · NTP",
            vec![
                format!("*.hcp.{}.azmk8s.io", input.region),
                String::from("*.oic.prod-aks.azure.com"),
            ],
            "Azure AKS Control Plane",
            "AzureCloud",
            "TCP 443, TCP 9000, UDP 1194, UDP 123 (NTP)",
            "always-on",
            "deterministic",
            "Microsoft mandatory AKS egress ports (Konnectivity/OpenVPN tunnel & node time sync).",
            "Microsoft 공식 AKS 필수 아웃바운드 포트입니다(Konnectivity/OpenVPN 터널 및 시간 동기화).",
        ));
        rules.push(rule_row(
            "aks-node-os-images",
            "outbound",
            "runtime-platform",
            &app_source_en,
            &app_source_ko,
            "MCR & AKS Node Packages",
            "AKS system container images & node security packages",
            "AKS 시스템 컨테이너 이미지(MCR) 및 노드 보안 패키지",
            vec![
                String::from("mcr.microsoft.com"),
                String::from("*.data.mcr.microsoft.com"),
                String::from("acs-mirror.azureedge.net"),
                String::from("packages.microsoft.com"),
                String::from("packages.aks.azure.com"),
                String::from("azure.archive.ubuntu.com"),
                String::from("security.ubuntu.com"),
            ],
            "Microsoft CDN / Azure Cloud",
            "MicrosoftContainerRegistry",
            "TCP 443, TCP 80",
            "always-on",
            "deterministic",
            "Required for AKS node bootstrap, Cilium/CoreDNS images, and OS security updates.",
            "AKS 노드 부트스트랩, Cilium/CoreDNS 이미지 및 OS 보안 업데이트에 필수입니다.",
        ));
        resource_endpoints.insert(
            String::from("aks_cluster"),
            json!({ "fqdn": aks_api_fqdn, "ports": "TCP 443 / 9000 / UDP 1194", "via_pe": is_full_private }),
        );
    }

    // 4. Azure Platform Special IPs (NEVER block!)
    rules.push(rule_row(
        "azure-platform-special-ips",
        "internal",
        "runtime-platform",
        &app_source_en,
        &app_source_ko,
        "Azure Wireserver / DNS & IMDS",
        "Azure internal DNS resolution, health probes, and Managed Identity tokens",
        "Azure 내부 DNS 해석, 플랫폼 헬스 프로브, 관리 ID(UAMI) 토큰 발급",
        vec![String::from("168.63.129.16 (DNS/Wireserver)"), String::from("169.254.169.254 (IMDS)")],
        "168.63.129.16/32, 169.254.169.254/32",
        "AzurePlatformDNS / AzurePlatformIMDS",
        "UDP/TCP 53, TCP 80",
        "always-on",
        "deterministic",
        "CRITICAL: Never block 168.63.129.16 or 169.254.169.254; blocking breaks Private DNS and UAMI auth.",
        "필수 예외(절대 차단 금지): 차단 시 Private DNS 해석과 관리 ID(UAMI) 토큰 발급이 전면 실패합니다.",
    ));

    // 5. Runtime Outbound: Entra ID, ARM, Monitor/Log Analytics, MCR (for ACA)
    // Managed identity tokens and Key Vault references need more than the sign-in host. The
    // names below exist only in the public cloud.
    let mut entra_fqdns = vec![
        String::from(aad_host),
        String::from(graph_host),
        String::from("sts.windows.net"),
    ];
    if aad_host == "login.microsoftonline.com" {
        entra_fqdns.extend(
            ["login.microsoft.com", "*.login.microsoftonline.com", "*.login.microsoft.com", "*.identity.azure.net"]
                .map(String::from),
        );
    }
    rules.push(rule_row(
        "runtime-entra-oidc",
        "outbound",
        "runtime-outbound",
        &format!("Operator browser & {app_source_en}"),
        &format!("운영자 브라우저 및 {app_source_ko}"),
        "Microsoft Entra ID",
        "Easy Auth OIDC login, managed identity tokens, and JWKS validation",
        "Entra Easy Auth OIDC 로그인, 관리 ID 토큰 발급 및 JWKS 서명 검증",
        entra_fqdns,
        "Microsoft Entra global IPs",
        "AzureActiveDirectory",
        "TCP 443",
        "always-on",
        "deterministic",
        "Required for browser sign-in redirects and backend JWT verification.",
        "브라우저 로그인 리다이렉트 및 백엔드 JWT 토큰 검증에 상시 필요합니다.",
    ));
    rules.push(rule_row(
        "runtime-arm-monitor",
        "outbound",
        "runtime-outbound",
        &app_source_en,
        &app_source_ko,
        "Azure ARM & Monitor / Log Analytics",
        "Live Azure inventory/metrics observation and container telemetry",
        "라이브 Azure 리소스 관측(ARM), KQL 조회 및 컨테이너 로그·메트릭 전송",
        vec![
            String::from(arm_host),
            String::from("api.loganalytics.io"),
            String::from("*.ods.opinsights.azure.com"),
            String::from("*.oms.opinsights.azure.com"),
            String::from("*.monitoring.azure.com"),
            String::from("*.ingest.monitor.azure.com"),
        ],
        "Azure Cloud IPs",
        "AzureResourceManager, AzureMonitor",
        "TCP 443",
        "always-on",
        "deterministic",
        "Used by FDAI Console/Core UAMIs for read-only Azure observation and Log Analytics ingestion.",
        "Console/Core 관리 ID의 읽기 전용 Azure 관측 및 Log Analytics 로그 수집에 사용됩니다.",
    ));
    if vnet_enabled {
        rules.push(rule_row(
            "runtime-ampls-private-link",
            "outbound",
            "runtime-outbound",
            &app_source_en,
            &app_source_ko,
            "Azure Monitor Private Link Scope (AMPLS) & Custom DNS Forwarders",
            "Private-only Log Analytics / Monitor query & ingestion via AMPLS Private Endpoints",
            "Public Network Access 차단 Log Analytics/Monitor 워크스페이스 사설 조회(AMPLS) 및 사내 DNS 조건부 포워더",
            vec![
                String::from("privatelink.monitor.azure.com"),
                String::from("privatelink.oms.opinsights.azure.com"),
                String::from("privatelink.ods.opinsights.azure.com"),
                String::from("privatelink.agentsvc.azure-automation.net"),
            ],
            "Private Endpoint Subnet / Custom DNS -> 168.63.129.16",
            "AzureMonitor (PrivateLink)",
            "TCP 443, UDP/TCP 53",
            "optional",
            "deterministic",
            "Required when customer Log Analytics workspaces enforce publicNetworkAccessForQuery=Disabled. If VNet uses custom DNS servers, add conditional forwarders for privatelink.* zones to 168.63.129.16 (Azure DNS Private Resolver).",
            "고객 Log Analytics 워크스페이스가 publicNetworkAccessForQuery=Disabled 정책일 때 필수입니다. VNet에 사내 커스텀 DNS가 설정되어 있으면 privatelink.* 영역을 Azure DNS Private Resolver(168.63.129.16)로 조건부 포워딩해야 합니다.",
        ));
        if input.egress.configured_mode().is_none() {
            rules.push(rule_row(
                "optional-nat-gateway-fixed-egress",
                "outbound",
                "runtime-outbound",
                &app_source_en,
                &app_source_ko,
                "Azure NAT Gateway (Fixed Outbound IP for Conditional Access)",
                "Deterministic static egress IP when Entra Workload Identity Conditional Access enforces IP allowlists",
                "Entra Workload Identity 조건부 액세스(IP 제한) 정책 환경에서 고정 Outbound IP 제공",
                vec![String::from(aad_host), String::from(arm_host)],
                "Customer NAT Gateway Public IP (/32)",
                "AzureActiveDirectory, AzureResourceManager",
                "TCP 443",
                "optional",
                "dynamic-at-deploy",
                "Recommended when tenant enforces IP-based Conditional Access for Managed Identities; ACA dynamic egress IPs may otherwise be blocked.",
                "테넌트에 관리 ID 대상 IP 기반 조건부 액세스가 설정된 경우 권장합니다(미적용 시 ACA 동적 아웃바운드 IP가 차단될 수 있음).",
            ));
        }
    }
    if is_aca {
        rules.push(rule_row(
            "aca-platform-mcr",
            "outbound",
            "runtime-platform",
            &app_source_en,
            &app_source_ko,
            "ACA Platform MCR & Storage",
            "ACA runtime sidecars and platform blob endpoints",
            "ACA 런타임 사이드카 이미지(MCR) 및 플랫폼 Blob 엔드포인트",
            vec![
                String::from("mcr.microsoft.com"),
                String::from("*.data.mcr.microsoft.com"),
                String::from("*.blob.core.windows.net"),
            ],
            "Microsoft Cloud IPs",
            "MicrosoftContainerRegistry, Storage",
            "TCP 443",
            "always-on",
            "deterministic",
            "Microsoft required ACA egress for managed environment operation.",
            "Microsoft 공식 ACA 환경 운영 필수 아웃바운드입니다.",
        ));
    }

    // 6. Deploy Host (deploy-only!)
    rules.push(rule_row(
        "deploy-host-arm-entra",
        "outbound",
        "deploy-host",
        "Deploy host (fdai-hub / Jumpbox)",
        "배포 호스트 (fdai-hub / Jumpbox)",
        "Azure ARM & Entra Graph",
        "Provision Azure resources, RBAC, and Entra App registration",
        "Azure 리소스 생성, RBAC 할당 및 Entra 앱 등록",
        vec![
            String::from(arm_host),
            String::from(aad_host),
            String::from(graph_host),
        ],
        "Azure Control Plane",
        "AzureResourceManager, AzureActiveDirectory",
        "TCP 443",
        "deploy-only",
        "deterministic",
        "Required on the operator workstation/Jumpbox only during deployment.",
        "배포를 실행하는 Jumpbox/로컬 PC에서 배포 시점에만 필요합니다.",
    ));
    rules.push(rule_row(
        "deploy-host-release-hub",
        "outbound",
        "deploy-host",
        "Deploy host & Azure ACR import",
        "배포 호스트 및 Azure ACR Import",
        "FDAI Release Hub & Source Registry",
        "Fetch signed catalog, verify Ed25519 manifests, and import signed images",
        "서명된 Release Hub 카탈로그·매니페스트 검증 및 이미지 Import",
        vec![
            release_hub_host.clone(),
            String::from("crfdairh2610release.azurecr.io"),
            String::from("crfdairh2610release.koreacentral.data.azurecr.io"),
            String::from("*.blob.core.windows.net"),
        ],
        "Release Hub HTTPS + Source ACR",
        "AzureContainerRegistry, Internet",
        "TCP 443",
        "deploy-only",
        "deterministic",
        "Required during install and release upgrades; can be restricted afterward if offline.",
        "설치 및 버전 업그레이드 시점에 필요하며, 오프라인 운영 시 이후 차단 가능합니다.",
    ));
    if is_self_pg {
        rules.push(rule_row(
            "deploy-pgvector-fallback",
            "outbound",
            "deploy-host",
            "Azure ACR import (fallback only)",
            "Azure ACR Import (미러 부재 시 Fallback)",
            "Docker Hub (pgvector/pgvector:pg16)",
            "Fallback pgvector base image import if absent from Release Hub ACR",
            "Release Hub ACR에 pgvector 미러가 없을 때만 사용하는 예비 Import",
            vec![
                String::from("registry-1.docker.io"),
                String::from("auth.docker.io"),
                String::from("production.cloudflare.docker.com"),
            ],
            "Docker Hub CDN",
            "Internet",
            "TCP 443",
            "optional",
            "deterministic",
            "Not required when fdai-pgvector:pg16 is mirrored in the Release Hub ACR.",
            "Release Hub ACR에 fdai-pgvector:pg16이 미러링되어 있으면 오픈하지 않아도 됩니다.",
        ));
    }
    crate::hub_bootstrap_ai_model::push_network_rows(
        input,
        (subnet_pe, &subnets.pe_subnet_cidr),
        dns_rg,
        (&app_source_en, &app_source_ko),
        &mut private_endpoints,
        &mut rules,
    );
    rules.push(rule_row(
        "optional-ai-provider",
        "outbound",
        "runtime-outbound",
        &app_source_en,
        &app_source_ko,
        "Azure OpenAI / AI Foundry",
        "AI chat and model calls to an account with a public endpoint",
        "공용 엔드포인트가 있는 계정으로 AI 채팅과 모델 호출",
        vec![
            String::from("<account>.openai.azure.com"),
            String::from("<project>.services.ai.azure.com"),
        ],
        "Azure Cognitive Services (or PE)",
        "CognitiveServicesManagement",
        "TCP 443",
        "optional",
        "dynamic-at-deploy",
        "Not needed in private modes for the account that the installation creates. Open it only for another account.",
        "비공개 방식에서 설치하면서 만든 계정에는 필요 없습니다. 다른 계정을 쓸 때만 여세요.",
    ));
    rules.push(rule_row(
        "runtime-app-insights-ingestion",
        "outbound",
        "runtime-outbound",
        &app_source_en,
        &app_source_ko,
        "Azure Monitor Application Insights",
        "Optional application telemetry & request traces ingestion",
        "선택 Application Insights 원격 분석 및 트레이스 수집",
        vec![
            String::from("*.in.applicationinsights.azure.com"),
            String::from("*.livediagnostics.monitor.azure.com"),
        ],
        "Azure Monitor / AMPLS Private Endpoint",
        "AzureMonitor",
        "TCP 443",
        "optional",
        "deterministic",
        "Routes privately when Azure Monitor Private Link Scope (AMPLS) is linked to this VNet.",
        "VNet에 Azure Monitor Private Link Scope(AMPLS)가 연결되어 있으면 사설 경로로 전송됩니다.",
    ));
    rules.extend(crate::hub_bootstrap_public_information::rules(&app_source_en, &app_source_ko));
    rules.push(rule_row(
        "optional-lifecycle-agent-hub",
        "outbound",
        "runtime-outbound",
        &app_source_en,
        &app_source_ko,
        "FDAI Lifecycle Hub (Optional --with-lifecycle-agent)",
        "Signed release plan polling & edition readback from spoke Lifecycle Agent",
        "Spoke Lifecycle Agent의 서명 릴리스 플랜 조회 및 설치 상태 보고",
        vec![release_hub_host.clone()],
        "Lifecycle Hub HTTPS (or Private ILB)",
        "VirtualNetwork / Internet",
        "TCP 443",
        "optional",
        "dynamic-at-deploy",
        "Only needed when --with-lifecycle-agent is enabled on this spoke.",
        "--with-lifecycle-agent 옵션을 활성화한 Spoke 배포에서만 필요합니다.",
    ));

    rules.extend(crate::hub_bootstrap_egress::egress_rules(input, cloud, &release_hub_host));

    // Fill resource_endpoints hints for remaining resources
    if vnet_enabled {
        resource_endpoints.insert(
            String::from("vnet"),
            json!({ "fqdn": subnets.vnet_cidr_display, "ports": "VNet CIDR", "via_pe": false }),
        );
        if is_aca {
            resource_endpoints.insert(
                String::from("subnet_aca"),
                json!({ "fqdn": subnets.aca_subnet_cidr, "ports": "ACA Apps / ILB", "via_pe": false }),
            );
        } else {
            resource_endpoints.insert(
                String::from("subnet_aks"),
                json!({ "fqdn": subnets.aks_subnet_cidr, "ports": "AKS Nodes", "via_pe": false }),
            );
        }
        if is_self_pg || is_private {
            resource_endpoints.insert(
                String::from("subnet_pe"),
                json!({ "fqdn": subnets.pe_subnet_cidr, "ports": "PE NIC IPs", "via_pe": true }),
            );
        }
    }
    resource_endpoints.insert(
        String::from("log_analytics"),
        json!({ "fqdn": "*.ods.opinsights.azure.com", "ports": "TCP 443", "via_pe": false }),
    );
    if is_aca {
        let env_dom = input
            .actuals
            .and_then(|a| a.aca_default_domain.clone())
            .unwrap_or_else(|| format!("*.{}.azurecontainerapps.io", input.region));
        resource_endpoints.insert(
            String::from("aca_env"),
            json!({ "fqdn": env_dom, "ports": if is_internal { "Internal ILB 443" } else { "HTTPS 443" }, "via_pe": is_internal }),
        );
    }

    // DNS notes
    if !private_endpoints.is_empty() {
        dns_notes.push(json!({
            "en": format!(
                "Custom DNS servers on VNet '{vnet_name}' must forward privatelink.* zones to Azure Private DNS Resolver or 168.63.129.16 (DNS RG: {dns_rg})."
            ),
            "ko": format!(
                "VNet '{vnet_name}'에서 사내 Custom DNS를 사용 중이라면 위 privatelink.* 영역을 Azure Private DNS Resolver 또는 168.63.129.16으로 조건부 전달자(Conditional Forwarder) 등록해야 PE 사설 IP로 해석됩니다 (DNS RG: {dns_rg})."
            ),
        }));
    }
    if !is_aca {
        dns_notes.push(json!({
            "en": "AKS uses Azure CNI Overlay (Service CIDR 10.43.0.0/24, Pod CIDR 10.44.0.0/16). Confirm these ranges do not conflict with corporate VPN/on-prem routing.",
            "ko": "AKS는 Azure CNI Overlay(Service CIDR 10.43.0.0/24, Pod CIDR 10.44.0.0/16)를 사용합니다. 사내 VPN·온프레미스 대역과 충돌하지 않는지 확인하세요.",
        }));
    }
    if stage == "pre-deploy" {
        dns_notes.push(json!({
            "en": "Dynamic Azure values (ACA random domain suffix, staticIp, and individual PE NIC IPs) are finalized automatically in Step 4 immediately after deployment.",
            "ko": "Azure가 배포 시점에 발급하는 동적 값(ACA 랜덤 도메인, staticIp, 개별 PE 사설 IP)은 배포 완료 직후 4단계에서 실제 할당값으로 자동 확정됩니다.",
        }));
    }

    let mut read_access = json!({});
    input.observe.insert_into(&mut read_access);
    json!({
        "schema_version": "fdai.network-whitelist.v1",
        "stage": stage,
        "install_target": input.install_target,
        "runtime_platform": input.runtime_platform,
        "database_placement": input.database_placement,
        "region": input.region,
        "resource_group": input.resource_group,
        "network_access_mode": input.network_access_mode,
        "private_dns_mode": input.private_dns_mode,
        "private_dns_rg": if is_private || has_pe_file { Some(dns_rg) } else { None },
        "console_allowed_cidrs": input.console_allowed_cidrs,
        "resource_names": resource_names(input),
        "console_ingress": if is_internal { "internal" } else { "public" },
        "egress": crate::hub_bootstrap_egress::egress_summary(input.egress, input.network_access_mode),
        "edition": input.edition,
        "read_access": read_access,
        "subnet_plan": {
            "vnet_enabled": vnet_enabled,
            "vnet_name": if vnet_enabled { Some(vnet_name) } else { None },
            "vnet_cidr": if vnet_enabled { Some(subnets.vnet_cidr_display) } else { None },
            "vnet_cidr_resolved": subnets.vnet_cidr_resolved,
            "subnets": subnet_rows,
            "aks_overlay": if !is_aca {
                Some(json!({
                    "service_cidr": "10.43.0.0/24",
                    "dns_service_ip": "10.43.0.10",
                    "pod_cidr": "10.44.0.0/16",
                    "network_dataplane": "cilium",
                }))
            } else {
                None
            },
        },
        "private_endpoints": private_endpoints,
        "rules": rules,
        "resource_endpoints": resource_endpoints,
        "dns_notes": dns_notes,
        "actuals_present": input.actuals.is_some(),
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
pub(crate) mod tests {
    use super::*;
    use crate::hub_bootstrap::validate_bootstrap_matrix;
    use crate::hub_bootstrap_naming::{resolve_planned_resources_with_network, NamingConvention};

    pub(crate) fn make_manifest(
        target: &str,
        rt: &str,
        db: &str,
        net_mode: &str,
        cidr: Option<&str>,
        actuals: Option<&NetworkActuals>,
    ) -> Value {
        make_manifest_with_egress(target, rt, db, net_mode, cidr, actuals, &EgressProfile::default())
    }

    fn make_manifest_with_egress(
        target: &str,
        rt: &str,
        db: &str,
        net_mode: &str,
        cidr: Option<&str>,
        actuals: Option<&NetworkActuals>,
        egress: &EgressProfile,
    ) -> Value {
        let sel = validate_bootstrap_matrix(rt, db, "production", "koreacentral").unwrap();
        let naming = NamingConvention {
            mode: String::from("custom"),
            org_code: String::from("contoso"),
            system_code: String::from("fdai"),
            env_code: String::from("prd"),
            ..NamingConvention::default()
        };
        let planned = resolve_planned_resources_with_network(
            &sel,
            Some("00000000-0000-0000-0000-00000000a060"),
            None,
            None,
            cidr,
            net_mode,
            &naming,
        );
        build_network_whitelist_manifest(&NetworkWhitelistInput {
            install_target: target,
            runtime_platform: rt,
            database_placement: db,
            region: "koreacentral",
            resource_group: "contoso-fdai-rg-prd",
            network_access_mode: net_mode,
            private_dns_mode: "auto",
            private_dns_rg: None,
            vnet_name: Some("contoso-fdai-vnet-prd"),
            vnet_cidr: cidr,
            console_allowed_cidrs: egress.accepts_allowed_cidrs(net_mode).then_some("203.0.113.0/24"),
            egress,
            edition: "lite-observe-alert",
            observe: &ObserveProfile::default(),
            release_hub_url: "https://hub.msfdai.com",
            hub_app_name: Some("ca-fdai-hub-krc"),
            planned_resources: &planned,
            actuals,
        })
    }

    #[test]
    fn aca_self_hosted_full_private_includes_file_acr_and_ilb_pes_and_subnets() {
        let m = make_manifest("console", "container-apps", "postgres-aca", "full-private", Some("10.20.0.0/24"), None);
        assert_eq!(m["stage"], "pre-deploy");
        assert_eq!(m["subnet_plan"]["vnet_cidr"], "10.20.0.0/24");
        let subnets = m["subnet_plan"]["subnets"].as_array().unwrap();
        assert_eq!(subnets[0]["cidr"], "10.20.0.0/26");
        assert_eq!(subnets[1]["cidr"], "10.20.0.64/26");

        let pes = m["private_endpoints"].as_array().unwrap();
        let pe_keys: Vec<&str> = pes.iter().filter_map(|p| p["key"].as_str()).collect();
        assert!(pe_keys.contains(&"pe_file"));
        assert!(pe_keys.contains(&"pe_acr"));
        assert!(pe_keys.contains(&"aca_private_ingress"));
        let pe_acr = pes.iter().find(|p| p["key"] == "pe_acr").unwrap();
        assert_eq!(pe_acr["ip_count"], 2);
        assert_eq!(pe_acr["fqdns"].as_array().unwrap().len(), 2);
        let pe_file = pes.iter().find(|p| p["key"] == "pe_file").unwrap();
        assert_eq!(pe_file["ports"], "TCP 2049 (NFS)");

        let rules = m["rules"].as_array().unwrap();
        assert!(rules.iter().any(|r| r["id"] == "azure-platform-special-ips"));
        assert!(rules.iter().any(|r| r["id"] == "runtime-ampls-private-link"));
        assert!(rules.iter().any(|r| r["id"] == "optional-nat-gateway-fixed-egress"));
        assert!(!rules.iter().any(|r| r["id"] == "aks-node-control-plane-tunnel"));
        assert!(!rules.iter().any(|r| r["id"] == "managed-pg-deploy-host"));
    }

    #[test]
    fn key_vault_is_planned_for_every_runtime_and_network_mode() {
        for (rt, db) in [("container-apps", "postgres-aca"), ("aks", "postgres-aks"), ("aks", "postgres-flex")] {
            for mode in ["public", "private-backends", "full-private"] {
                let m = make_manifest("console", rt, db, mode, None, None);
                assert_eq!(m["resource_names"]["key_vault"], "contoso-fdai-kv-prd");
                assert_eq!(m["edition"], "lite-observe-alert");
                assert_eq!(m["read_access"]["observe_scope"], "management-group");
                let endpoint = m["private_endpoints"].as_array().unwrap().iter().find(|p| p["key"] == "pe_key_vault");
                let rules = m["rules"].as_array().unwrap();
                let rule = |id: &str| rules.iter().find(|r| r["id"] == id);
                if mode == "public" {
                    assert!(endpoint.is_none() && rule("pe-key-vault").is_none());
                    assert_eq!(rule("key-vault-public").unwrap()["service_tag"], "AzureKeyVault");
                } else {
                    let endpoint = endpoint.unwrap();
                    assert_eq!(endpoint["pe_name"], "contoso-fdai-pep-kv-prd");
                    assert_eq!(endpoint["group_id"], "vault");
                    assert_eq!(endpoint["dns_zone"], "privatelink.vaultcore.azure.net");
                    assert_eq!(endpoint["fqdns"], json!(["contoso-fdai-kv-prd.vault.azure.net"]));
                    assert!(rule("pe-key-vault").is_some() && rule("key-vault-public").is_none());
                }
                let entra = rule("runtime-entra-oidc").unwrap()["fqdns"].to_string();
                for host in ["login.microsoft.com", "*.login.microsoft.com", "*.identity.azure.net"] {
                    assert!(entra.contains(&format!("\"{host}\"")), "missing {host}");
                }
            }
        }
    }

    #[test]
    fn aks_managed_private_backends_includes_overlay_cidr_tunnel_and_acr_pg_pes_without_pe_file() {
        let m = make_manifest("console", "aks", "postgres-flex", "private-backends", Some("10.30.0.0/24"), None);
        let subnets = m["subnet_plan"]["subnets"].as_array().unwrap();
        assert_eq!(subnets[0]["cidr"], "10.30.0.0/25");
        assert_eq!(subnets[1]["cidr"], "10.30.0.128/26");
        assert_eq!(m["subnet_plan"]["aks_overlay"]["service_cidr"], "10.43.0.0/24");
        assert_eq!(m["subnet_plan"]["aks_overlay"]["pod_cidr"], "10.44.0.0/16");

        let pes = m["private_endpoints"].as_array().unwrap();
        let pe_keys: Vec<&str> = pes.iter().filter_map(|p| p["key"].as_str()).collect();
        assert!(!pe_keys.contains(&"pe_file"));
        assert!(pe_keys.contains(&"pe_acr"));
        assert!(pe_keys.contains(&"pe_postgres"));

        let rules = m["rules"].as_array().unwrap();
        assert!(rules.iter().any(|r| r["id"] == "aks-node-control-plane-tunnel"));
        assert!(rules.iter().any(|r| r["id"] == "pe-managed-pg"));
        assert!(!rules.iter().any(|r| r["id"] == "managed-pg-deploy-host"));
    }

    #[test]
    fn post_deploy_actuals_merge_resolves_observed_ips_and_fqdns() {
        let raw_out = r#"some log
FDAI_NETWORK_ACTUALS_JSON={"console_fqdn":"contoso-fdai-ca-con.salmon-1234.koreacentral.azurecontainerapps.io","aca_static_ip":"10.20.0.12","vnet_cidr":"10.20.0.0/24","private_endpoints":{"pe_acr":{"ips":["10.20.0.68","10.20.0.69"],"fqdns":["contosofdaiprdacr.azurecr.io","contosofdaiprdacr.koreacentral.data.azurecr.io"]},"pe_key_vault":{"ips":["10.20.0.70"],"fqdns":["contoso-fdai-kv-prd.vault.azure.net"]}}}
READY"#;
        let actuals = extract_network_actuals(raw_out).expect("actuals parsed");
        let m = make_manifest("console", "container-apps", "postgres-aca", "full-private", Some("10.20.0.0/24"), Some(&actuals));
        assert_eq!(m["stage"], "post-deploy");
        assert_eq!(m["actuals_present"], true);
        let inbound = m["rules"].as_array().unwrap().iter().find(|r| r["id"] == "console-inbound-https").unwrap();
        assert_eq!(inbound["resolution"], "observed");
        assert_eq!(inbound["ip_or_cidr"], "10.20.0.12");
        assert_eq!(inbound["fqdns"][0], "contoso-fdai-ca-con.salmon-1234.koreacentral.azurecontainerapps.io");
        let pe_acr = m["private_endpoints"].as_array().unwrap().iter().find(|p| p["key"] == "pe_acr").unwrap();
        assert_eq!(pe_acr["assigned_ips"], json!(["10.20.0.68", "10.20.0.69"]));
        let pe_kv = m["private_endpoints"].as_array().unwrap().iter().find(|p| p["key"] == "pe_key_vault").unwrap();
        assert_eq!(pe_kv["assigned_ips"], json!(["10.20.0.70"]));
    }

    #[test]
    fn lifecycle_hub_target_manifest_is_accurate_and_secret_free() {
        let m = make_manifest("lifecycle-hub", "container-apps", "postgres-aca", "public", None, None);
        assert_eq!(m["install_target"], "lifecycle-hub");
        assert_eq!(m["subnet_plan"]["vnet_enabled"], false);
        let s = serde_json::to_string(&m).unwrap();
        assert!(!s.contains("password"));
        assert!(!s.contains("secret"));

        let m_priv = make_manifest("lifecycle-hub", "container-apps", "postgres-flex", "full-private", None, None);
        assert_eq!(m_priv["network_access_mode"], "full-private");
        assert_eq!(m_priv["subnet_plan"]["vnet_enabled"], true);
        let pe_keys: Vec<&str> = m_priv["private_endpoints"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|p| p["key"].as_str())
            .collect();
        assert!(pe_keys.contains(&"pe_postgres"));
        assert!(pe_keys.contains(&"pe_acr"));
    }

    #[test]
    fn sovereign_cloud_endpoints_override_public_arm_graph_and_aad_hosts() {
        let cn = crate::hub_bootstrap_cloud::parse_cloud_show(&json!({
            "name": "AzureChinaCloud",
            "endpoints": {
                "resourceManager": "https://management.chinacloudapi.cn/",
                "microsoftGraphResourceId": "https://microsoftgraph.chinacloudapi.cn/",
                "activeDirectory": "https://login.partner.microsoftonline.cn/"
            }
        }));
        let sel = validate_bootstrap_matrix("container-apps", "postgres-aca", "production", "koreacentral").unwrap();
        let naming = NamingConvention::default();
        let planned = resolve_planned_resources_with_network(
            &sel,
            Some("00000000-0000-0000-0000-00000000a060"),
            None,
            None,
            None,
            "private-backends",
            &naming,
        );
        for target in ["console", "lifecycle-hub"] {
            let m = build_network_whitelist_manifest_for_cloud(
                &NetworkWhitelistInput {
                    install_target: target,
                    runtime_platform: "container-apps",
                    database_placement: "postgres-aca",
                    region: "koreacentral",
                    resource_group: "rg-fdai-cn",
                    network_access_mode: "private-backends",
                    private_dns_mode: "auto",
                    private_dns_rg: None,
                    vnet_name: Some("vnet-fdai-cn"),
                    vnet_cidr: None,
                    console_allowed_cidrs: None,
                    egress: &EgressProfile::default(),
                    edition: "lite-observe-alert",
                    observe: &ObserveProfile::default(),
                    release_hub_url: "https://hub.msfdai.com",
                    hub_app_name: Some("ca-fdai-hub-cn"),
                    planned_resources: &planned,
                    actuals: None,
                },
                &cn,
            );
            let body = serde_json::to_string(&m).unwrap();
            assert!(body.contains("management.chinacloudapi.cn"), "missing sovereign ARM host for {target}");
            assert!(body.contains("microsoftgraph.chinacloudapi.cn"), "missing sovereign Graph host for {target}");
            assert!(body.contains("login.partner.microsoftonline.cn"), "missing sovereign AAD host for {target}");
            assert!(!body.contains("management.azure.com"), "public ARM host leaked for {target}");
            assert!(!body.contains("graph.microsoft.com"), "public Graph host leaked for {target}");
            assert!(!body.contains("login.microsoftonline.com"), "public AAD host leaked for {target}");
        }
    }
}
