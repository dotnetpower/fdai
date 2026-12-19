//! On-Premises Invariant Defense Adapter for `fdai-log-win` (Mode A Offline DFIR & Mode B Live Companion).
//!
//! Bridges streaming Windows / Active Directory / Exchange / IIS / Sysmon / Multi-OS events directly
//! into the shared Zero-I/O `fdai_domain_core::invariant_defense::InvariantDefenseEngine`
//! ("1 Core x 3 Execution Planes"), propagating `corroboration.rs` clock-skew and telemetry-coverage
//! uncertainty intervals so that:
//! - Missing DC / Security EVTX coverage triggers Honest Abstention + Max-EIG PowerShell probes
//! - Genuine Golden Tickets, Token/Process Privilege Jumps, NTFS Timestomps, Log-Wipe Residuals,
//!   LOTL Campaigns, and Confounder Spoofing are caught via conservation laws and structural intent scoring
//! - Multi-host/multi-event campaigns consolidate into 1 root-cause incident + 1 surgical Min-Cut plan
//! - Wire-portable `ConservationViolationReceipt`s export cleanly for Hybrid On-Prem <-> Cloud fusion.

#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet};

use fdai_contracts::invariant_defense::{
    ClockSkewInterval, ConservationViolationReceipt, ExecutionPlane, InvariantDefenseReport,
    ProbeObservationResult,
};
use fdai_domain_core::invariant_defense::conservation::{ConfounderClaim, TelemetryEvent};
use fdai_domain_core::invariant_defense::counterfactual::EnvironmentBaseline;
use fdai_domain_core::invariant_defense::digital_twin::{DigitalTwinGraph, TwinEdge, TwinNode};
use fdai_domain_core::invariant_defense::{InvariantDefenseEngine, InvariantDefenseInput};

use crate::model::{is_private_or_loopback_ip, HostTimeCoverage, LogDomain, OnPremEvent};

/// Soft auxiliary reservoir cap for low-priority non-violation events; hard conservation violations
/// are NEVER dropped even on 10M+ event DFIR corpora (2-tier unlimited streaming).
const MAX_AUX_RESERVOIR_EVENTS: usize = 16_384;

/// 2-tier unlimited streaming accumulator inside `OnPremStreamingEngine`:
/// - Tier 1 (unbounded sketch): tracks full-corpus per-host audit/shadow/3rd-party mass, TGT 4768 & ADCS 4886/4887
///   birth lineage, cumulative actor info extraction, and EVTX/USN record monotonicity across millions of events.
/// - Tier 2 (priority-preserving reservoir): retains 100% of hard conservation violations permanently while
///   keeping bounded auxiliary signals and Closed-Loop probe observations.
#[derive(Clone, Debug)]
pub struct OnPremInvariantAccumulator {
    plane: ExecutionPlane,
    dc_hosts_lower: BTreeSet<String>,
    hard_violation_events: Vec<TelemetryEvent>,
    aux_events: Vec<TelemetryEvent>,
    benign_baseline_events: Vec<TelemetryEvent>,
    tgt_4768_seen_for_actor: BTreeSet<String>,
    adcs_cert_issued_for_actor: BTreeSet<String>,
    any_4768_in_corpus: bool,
    anti_forensic_hosts: BTreeSet<String>,
    shadow_activity_by_host: BTreeMap<String, f64>,
    audit_activity_by_host: BTreeMap<String, f64>,
    total_events_sketched: u64,
    probe_observations: Vec<ProbeObservationResult>,
    twin_nodes: BTreeMap<String, TwinNode>,
    twin_edges: BTreeMap<String, TwinEdge>,
    next_seq: usize,
}

impl Default for OnPremInvariantAccumulator {
    fn default() -> Self {
        Self::new(ExecutionPlane::OnPremOfflineDfir, &[])
    }
}

impl OnPremInvariantAccumulator {
    #[must_use]
    pub fn new(plane: ExecutionPlane, dc_hosts: &[String]) -> Self {
        let effective_plane = match plane {
            ExecutionPlane::OnPremLiveCompanion => ExecutionPlane::OnPremLiveCompanion,
            _ => ExecutionPlane::OnPremOfflineDfir,
        };
        Self {
            plane: effective_plane,
            dc_hosts_lower: dc_hosts
                .iter()
                .map(|h| h.trim().to_ascii_lowercase())
                .filter(|h| !h.is_empty())
                .collect(),
            hard_violation_events: Vec::new(),
            aux_events: Vec::new(),
            benign_baseline_events: Vec::new(),
            tgt_4768_seen_for_actor: BTreeSet::new(),
            adcs_cert_issued_for_actor: BTreeSet::new(),
            any_4768_in_corpus: false,
            anti_forensic_hosts: BTreeSet::new(),
            shadow_activity_by_host: BTreeMap::new(),
            audit_activity_by_host: BTreeMap::new(),
            total_events_sketched: 0,
            probe_observations: Vec::new(),
            twin_nodes: BTreeMap::new(),
            twin_edges: BTreeMap::new(),
            next_seq: 0,
        }
    }

    pub fn set_plane(&mut self, plane: ExecutionPlane) {
        self.plane = match plane {
            ExecutionPlane::OnPremLiveCompanion => ExecutionPlane::OnPremLiveCompanion,
            _ => ExecutionPlane::OnPremOfflineDfir,
        };
    }

    pub fn set_probe_observations(&mut self, obs: Vec<ProbeObservationResult>) {
        self.probe_observations = obs;
    }

    #[must_use]
    pub fn total_events_sketched(&self) -> u64 {
        self.total_events_sketched
    }

    /// Observe a single normalized `OnPremEvent` during unbounded streaming ingestion.
    pub fn observe_event(&mut self, ev: &OnPremEvent, is_allowlisted_trusted: bool) {
        self.total_events_sketched = self.total_events_sketched.saturating_add(1);
        let host = if ev.computer.trim().is_empty() {
            String::from("unknown-host")
        } else {
            ev.computer.trim().to_string()
        };
        let host_low = host.to_ascii_lowercase();
        let actor = ev.effective_actor().trim().to_string();
        let actor_low = actor.to_ascii_lowercase();
        let domain = ev.domain.unwrap_or(LogDomain::GenericOnPrem);
        let eid = ev.event_id;

        // Track shadow vs primary Security audit counts per host for Law 4 residual detection.
        match domain {
            LogDomain::WindowsEvent | LogDomain::ActiveDirectory => {
                *self.audit_activity_by_host.entry(host.clone()).or_insert(0.0) += 1.0;
            }
            LogDomain::IisW3c
            | LogDomain::ExchangeServer
            | LogDomain::EdgeNetworkVpn
            | LogDomain::HttpErr => {
                let bytes_unit = ((ev.sc_bytes.unwrap_or(0) + ev.cs_bytes.unwrap_or(0)) as f64
                    / (1024.0 * 1024.0))
                    .max(1.0);
                *self
                    .shadow_activity_by_host
                    .entry(host.clone())
                    .or_insert(0.0) += bytes_unit;
            }
            _ => {}
        }

        let is_dc = self.dc_hosts_lower.contains(&host_low)
            || host_low.starts_with("dc")
            || host_low.contains("-dc")
            || matches!(eid, Some(4768 | 4769 | 4771 | 4662));

        // Update Digital Twin graph (bounded <= 256 nodes / 512 edges).
        if self.twin_nodes.len() < 256 {
            let is_entry = matches!(
                domain,
                LogDomain::IisW3c | LogDomain::ExchangeServer | LogDomain::EdgeNetworkVpn
            ) || (!ev.source_ip.is_empty() && !is_private_or_loopback_ip(&ev.source_ip));
            self.twin_nodes.entry(host.clone()).or_insert_with(|| TwinNode {
                id: host.clone(),
                kind: if is_dc {
                    String::from("domain_controller")
                } else {
                    String::from(domain.as_str())
                },
                privilege_tier: if is_dc { 4 } else { 2 },
                is_entry_surface: is_entry && !is_dc,
                is_crown_jewel: is_dc,
            });
            if !actor.is_empty() && actor != "-" && self.twin_nodes.len() < 256 {
                self.twin_nodes.entry(actor.clone()).or_insert_with(|| TwinNode {
                    id: actor.clone(),
                    kind: String::from("onprem_account"),
                    privilege_tier: if is_high_priv_account(&actor_low) { 4 } else { 1 },
                    is_entry_surface: is_entry,
                    is_crown_jewel: false,
                });
            }
        }
        if !actor.is_empty() && actor != "-" && actor != host && self.twin_edges.len() < 512 {
            let edge_key = format!("e:{actor}->{host}");
            self.twin_edges.entry(edge_key.clone()).or_insert_with(|| TwinEdge {
                edge_id: edge_key,
                from: actor.clone(),
                to: host.clone(),
                relation: if is_dc {
                    String::from("dc_auth_or_replication")
                } else {
                    String::from("host_access")
                },
                business_impact_01: if is_dc { 0.15 } else { 0.10 },
                is_monitored: matches!(domain, LogDomain::WindowsEvent | LogDomain::ActiveDirectory),
            });
        }

        // ADCS Certificate Request / Issuance tracking (4886 / 4887 -> ESC1/PKINIT chain)
        if matches!(eid, Some(4886 | 4887)) && !actor_low.is_empty() {
            self.adcs_cert_issued_for_actor.insert(actor_low.clone());
        }

        // Kerberos TGT 4768 tracking (Law 1B + PKINIT / RC4 downgrade check)
        if eid == Some(4768) {
            self.any_4768_in_corpus = true;
            if !actor_low.is_empty() {
                self.tgt_4768_seen_for_actor.insert(actor_low.clone());
            }
            let rc4_or_pac = is_kerberos_rc4_or_pac_anomaly(ev);
            let adcs_san_impersonation = ev
                .field_ci("CertIssuerName")
                .is_some_and(|v| !v.trim().is_empty())
                && is_high_priv_account(&actor_low)
                && self.adcs_cert_issued_for_actor.contains(&actor_low);
            self.next_seq += 1;
            let tgt_ev = TelemetryEvent {
                event_id: format!("op-{:06}", self.next_seq),
                plane: self.plane,
                tenant_or_domain: ev
                    .field_ci("TargetDomainName")
                    .unwrap_or("onprem.local")
                    .to_string(),
                host_or_resource_id: host,
                actor_principal: actor,
                target_entity: String::from("krbtgt"),
                action_kind: if adcs_san_impersonation {
                    String::from("adcs_pkinit_esc1_tgt_4768")
                } else {
                    String::from("kerberos_tgt_4768")
                },
                event_time_ms: ev.timestamp_ms,
                knowledge_time_ms: ev.timestamp_ms,
                privilege_level: if adcs_san_impersonation { 4 } else { 1 },
                parent_privilege_level: Some(1),
                has_verified_grant_or_elevation: !adcs_san_impersonation,
                prior_birth_token_present: true,
                sequence_record_id: extract_sequence_record_id(ev),
                kerberos_pac_invalid_or_rc4_downgrade: rc4_or_pac,
                ..Default::default()
            };
            if rc4_or_pac || adcs_san_impersonation {
                self.hard_violation_events.push(tgt_ev);
            } else if self.aux_events.len() < MAX_AUX_RESERVOIR_EVENTS {
                self.aux_events.push(tgt_ev);
            }
            return;
        }

        let cmd_low = ev.command_line.to_ascii_lowercase();
        let proc_low = ev.process_name.to_ascii_lowercase();
        let parent_low = ev.parent_process.to_ascii_lowercase();

        // Check each conservation / deep forensic signal condition
        let is_tgs_or_krb_logon = eid == Some(4769)
            || (eid == Some(4624) && ev.auth_package.to_ascii_lowercase().contains("kerberos"));
        let is_krb_rc4_or_pac = is_tgs_or_krb_logon && is_kerberos_rc4_or_pac_anomaly(ev);
        // Event ids 1102/4719 belong to the Security log and 104 to the System log; other channels
        // reuse those numbers for unrelated events (RDP time-zone bias is also event 104).
        let channel_low = ev.channel.to_ascii_lowercase();
        let provider_low = ev.provider.to_ascii_lowercase();
        let security_log = channel_low.is_empty() || channel_low == "security";
        // A SYSTEM-identity 4719 is a policy refresh or reset, which the detector reports as a
        // review item; only a named account weakening auditing is treated as anti-forensics.
        let system_identity = ev
            .field_ci("SubjectUserSid")
            .is_some_and(|sid| sid.trim().eq_ignore_ascii_case("S-1-5-18"))
            || is_system_machine_account(&actor_low);
        let log_cleared = match eid {
            Some(1102) => security_log,
            Some(4719) => security_log && !system_identity,
            Some(104) => {
                (channel_low.is_empty() || channel_low == "system")
                    && (provider_low.is_empty() || provider_low.contains("eventlog"))
            }
            _ => false,
        };
        let is_anti_forensics = log_cleared
            || cmd_low.contains("wevtutil")
            || cmd_low.contains("vssadmin") && cmd_low.contains("delete")
            || cmd_low.contains("wbadmin") && cmd_low.contains("delete")
            || cmd_low.contains("amsi") && cmd_low.contains("bypass")
            || cmd_low.contains("etw") && cmd_low.contains("patch");
        if is_anti_forensics {
            self.anti_forensic_hosts.insert(host.clone());
        }

        let is_priv_jump = (matches!(eid, Some(4688 | 1))
            && is_web_or_office_parent(&parent_low)
            && is_shell_or_lolbin(&proc_low, &cmd_low))
            // A special-privileges logon (4672) is the normal token of every administrator, so only
            // an identity that must never hold debug rights counts as a jump.
            || (eid == Some(4672)
                && !is_allowlisted_trusted
                && (actor_low.rsplit('\\').next() == Some("iusr") || actor_low.contains("apppool\\"))
                && ev
                    .field_ci("PrivilegeList")
                    .is_some_and(|p| p.contains("SeDebugPrivilege")));

        let secondary_ts = extract_secondary_artifact_ts_ms(ev);
        let is_timestomp_candidate = eid == Some(2) || secondary_ts.is_some();
        let seq_record_id = extract_sequence_record_id(ev);
        let canary_token_id = ev
            .field_ci("CanaryTokenId")
            .or_else(|| ev.field_ci("HoneyTokenId"))
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from);

        let lotl_tokens = extract_lotl_tokens(&proc_low, &cmd_low, &ev.target_object, eid);

        let bytes_transferred = ev.sc_bytes.unwrap_or(0) + ev.cs_bytes.unwrap_or(0);
        let is_external_secret_egress = !ev.source_ip.is_empty()
            && !is_private_or_loopback_ip(&ev.source_ip)
            && (cmd_low.contains("ntds")
                || cmd_low.contains("lsass")
                || cmd_low.contains("rclone")
                || ev.http_uri.to_ascii_lowercase().contains("ntds")
                || ev.http_uri.to_ascii_lowercase().contains(".zip")
                    && ev.sc_bytes.unwrap_or(0) > 50 * 1024 * 1024);

        let info_bits_extracted = if is_external_secret_egress {
            ((bytes_transferred as f64) / 1024.0).clamp(64.0, 2048.0)
        } else if bytes_transferred > 10 * 1024 * 1024 && !is_allowlisted_trusted {
            ((bytes_transferred as f64) / (1024.0 * 1024.0)) * 4.0
        } else {
            0.0
        };

        let is_hard_violation = is_krb_rc4_or_pac
            || is_anti_forensics
            || is_priv_jump
            || is_timestomp_candidate
            || is_external_secret_egress
            || canary_token_id.is_some()
            || (is_tgs_or_krb_logon && !self.tgt_4768_seen_for_actor.contains(&actor_low));

        let is_signal = is_hard_violation
            || is_tgs_or_krb_logon
            || !lotl_tokens.is_empty()
            || info_bits_extracted > 0.0
            || seq_record_id.is_some();

        if !is_signal {
            if self.benign_baseline_events.len() < 1024 && !actor.is_empty() {
                self.benign_baseline_events.push(TelemetryEvent {
                    event_id: format!("base-{}", self.benign_baseline_events.len()),
                    plane: self.plane,
                    host_or_resource_id: host,
                    actor_principal: actor,
                    target_entity: if ev.target_object.is_empty() {
                        String::from("local")
                    } else {
                        ev.target_object.clone()
                    },
                    action_kind: String::from("routine_ops"),
                    event_time_ms: ev.timestamp_ms,
                    privilege_level: 1,
                    parent_privilege_level: Some(1),
                    ..Default::default()
                });
            }
            return;
        }

        // Priority-preserving 2-tier reservoir: NEVER drop hard violations!
        if !is_hard_violation && self.aux_events.len() >= MAX_AUX_RESERVOIR_EVENTS {
            return;
        }
        self.next_seq += 1;

        let mut pivot_keys = Vec::new();
        if let Some(sid) = ev.field_ci("SubjectUserSid").or_else(|| ev.field_ci("TargetUserSid")) {
            if !sid.trim().is_empty() && sid != "-" {
                pivot_keys.push(format!("sid:{}", sid.trim()));
            }
        }
        if let Some(upn) = ev.field_ci("UserPrincipalName") {
            if !upn.trim().is_empty() {
                pivot_keys.push(format!("upn:{}", upn.trim()));
            }
        } else if actor.contains('@') {
            pivot_keys.push(format!("upn:{actor}"));
        }
        if !ev.source_ip.is_empty() && ev.source_ip != "-" {
            pivot_keys.push(format!("ip:{}", ev.source_ip));
        }

        let confounder_claim = if is_allowlisted_trusted {
            Some(ConfounderClaim {
                label: String::from("enterprise_allowlist_verified"),
                ticket_or_attestation_id: Some(String::from("ALLOWLIST-CORROBORATED")),
                out_of_band_corroborated: true,
            })
        } else if ev.field_ci("ChangeWindowClaim").is_some() {
            let attested = ev
                .field_ci("OutOfBandAttested")
                .is_some_and(|v| v.eq_ignore_ascii_case("true"));
            Some(ConfounderClaim {
                label: ev
                    .field_ci("ChangeWindowClaim")
                    .unwrap_or("maintenance")
                    .to_string(),
                ticket_or_attestation_id: ev.field_ci("ChangeTicketId").map(String::from),
                out_of_band_corroborated: attested,
            })
        } else {
            None
        };

        let prior_birth = if is_tgs_or_krb_logon {
            self.tgt_4768_seen_for_actor.contains(&actor_low)
        } else {
            true
        };

        let action_kind = if is_tgs_or_krb_logon {
            String::from("kerberos_tgs_4769")
        } else if is_anti_forensics {
            format!("anti_forensics_{}", eid.unwrap_or(0))
        } else if is_timestomp_candidate {
            String::from("file_timestomp_ntfs")
        } else if is_priv_jump {
            String::from("process_token_elevation_jump")
        } else if is_external_secret_egress {
            String::from("secret_export")
        } else {
            lotl_tokens
                .first()
                .cloned()
                .unwrap_or_else(|| String::from("onprem_signal"))
        };

        let target_entity = if !ev.target_object.trim().is_empty() {
            ev.target_object.trim().to_string()
        } else if !ev.http_uri.trim().is_empty() {
            ev.http_uri.trim().to_string()
        } else if !ev.source_ip.trim().is_empty() && !is_private_or_loopback_ip(&ev.source_ip) {
            ev.source_ip.trim().to_string()
        } else {
            host.clone()
        };

        let third_party_units = self.shadow_activity_by_host.get(&host).copied().filter(|&v| v > 1.0);
        let physical_units = if is_anti_forensics {
            third_party_units.unwrap_or(0.0).max(10.0)
        } else if is_external_secret_egress {
            ((bytes_transferred as f64) / (1024.0 * 1024.0)).max(50.0)
        } else {
            0.0
        };
        let logged_units = 0.0;

        let session_luid = ev
            .field_ci("TargetLogonId")
            .or_else(|| ev.field_ci("SubjectLogonId"))
            .or_else(|| ev.field_ci("ProcessGuid"))
            .map(str::trim)
            .filter(|s| !s.is_empty() && *s != "0x0" && *s != "-")
            .map(String::from);
        let proc_hash = ev
            .field_ci("Hashes")
            .or_else(|| ev.field_ci("Sha256"))
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from);
        let is_hub = is_system_machine_account(&actor_low);

        let tel = TelemetryEvent {
            event_id: format!("op-{:06}", self.next_seq),
            plane: self.plane,
            tenant_or_domain: ev
                .field_ci("TargetDomainName")
                .or_else(|| ev.field_ci("SubjectDomainName"))
                .unwrap_or("onprem.local")
                .to_string(),
            host_or_resource_id: host,
            actor_principal: if actor.is_empty() {
                String::from("unknown")
            } else {
                actor
            },
            target_entity,
            action_kind,
            event_time_ms: ev.timestamp_ms,
            knowledge_time_ms: ev.timestamp_ms,
            privilege_level: if is_priv_jump { 4 } else { 1 },
            parent_privilege_level: Some(1),
            has_verified_grant_or_elevation: !(is_priv_jump || is_external_secret_egress),
            taint_sensitivity: if is_external_secret_egress { 3 } else { 0 },
            destination_trust: if is_external_secret_egress { 0 } else { 2 },
            prior_birth_token_present: prior_birth,
            secondary_timestamp_ms: secondary_ts,
            physical_activity_units: physical_units,
            audit_logged_units: logged_units,
            anti_forensics_signal: is_anti_forensics,
            confounder_claim,
            pivot_keys,
            causal_parent_ids: Vec::new(),
            command_or_api_tokens: lotl_tokens,
            in_change_window: ev.field_ci("ChangeWindowClaim").is_some(),
            scoped_lease_id: ev.field_ci("ScopedLeaseId").map(String::from),
            capability_delta_bits: ev
                .field_ci("CapabilityDeltaBits")
                .and_then(|v| v.parse::<u32>().ok())
                .unwrap_or(0),
            information_bits_extracted: info_bits_extracted,
            third_party_observer_units: if is_anti_forensics { third_party_units } else { None },
            sequence_record_id: seq_record_id,
            canary_token_id,
            session_or_luid_id: session_luid,
            process_or_object_hash: proc_hash,
            is_shared_hub_entity: is_hub,
            kerberos_pac_invalid_or_rc4_downgrade: is_krb_rc4_or_pac,
        };

        if is_hard_violation {
            self.hard_violation_events.push(tel);
        } else {
            self.aux_events.push(tel);
        }
    }

    /// Run the shared Zero-I/O `InvariantDefenseEngine` with clock-skew & coverage propagation
    /// from `corroboration.rs`'s `HostTimeCoverage`.
    #[must_use]
    pub fn finalize(
        self,
        host_time_coverage: &[HostTimeCoverage],
        global_anti_forensics: bool,
    ) -> InvariantDefenseReport {
        let mut skew_map: BTreeMap<String, ClockSkewInterval> = BTreeMap::new();

        for htc in host_time_coverage {
            let warn_low = htc.clock_skew_warning.to_ascii_lowercase();
            let skew_radius_ms = if warn_low.contains("future timestamp") {
                600_000 // 10m conservative skew guard
            } else if warn_low.contains("24h drift") {
                3_600_000 // 1h conservative skew guard
            } else {
                2_000 // standard NTP tolerance
            };

            let host_af = global_anti_forensics || self.anti_forensic_hosts.contains(&htc.host);
            let coverage_ratio = if self.any_4768_in_corpus {
                0.96
            } else if htc.domains.iter().any(|d| d.contains("Active Directory") || d.contains("Windows")) {
                // Security/AD logs exist but NO 4768 TGTs were collected in this bundle ->
                // mark partial Kerberos coverage so missing-TGT triggers Honest Abstention (0% FP)
                // unless anti-forensics was observed!
                0.45
            } else {
                0.35
            };

            skew_map.insert(
                htc.host.clone(),
                ClockSkewInterval {
                    host_or_plane: htc.host.clone(),
                    skew_lower_bound_ms: -skew_radius_ms,
                    skew_upper_bound_ms: skew_radius_ms,
                    coverage_ratio_01: coverage_ratio,
                    anti_forensics_observed: host_af,
                },
            );
        }

        let baseline = EnvironmentBaseline::mine_from_benign_events(&self.benign_baseline_events);
        let twin_graph = DigitalTwinGraph {
            nodes: self.twin_nodes.into_values().collect(),
            edges: self.twin_edges.into_values().collect(),
            hyper_edges: Vec::new(),
        };

        let mut merged_events = self.hard_violation_events;
        merged_events.extend(self.aux_events);

        let mut input = InvariantDefenseInput::new(self.plane, merged_events);
        input.skew_map = skew_map;
        input.baseline = baseline;
        input.twin_graph = twin_graph;
        input.probe_observations = self.probe_observations;

        InvariantDefenseEngine::evaluate(&input)
    }
}

fn is_kerberos_rc4_or_pac_anomaly(ev: &OnPremEvent) -> bool {
    let enc_rc4 = ev.field_ci("TicketEncryptionType").is_some_and(|v| {
        let low = v.trim().to_ascii_lowercase();
        low == "0x17" || low == "23" || low.contains("rc4")
    });
    let pac_invalid = ev
        .field_ci("PacSignatureInvalid")
        .or_else(|| ev.field_ci("KerberosPacInvalid"))
        .is_some_and(|v| v.eq_ignore_ascii_case("true") || v == "1");
    enc_rc4 || pac_invalid
}

fn extract_sequence_record_id(ev: &OnPremEvent) -> Option<u64> {
    ev.field_ci("EventRecordID")
        .or_else(|| ev.field_ci("RecordNumber"))
        .or_else(|| ev.field_ci("Usn"))
        .and_then(|v| v.trim().parse::<u64>().ok())
}

/// Extract all verified `ConservationViolationReceipt`s from a report for export to Cloud FDAI
/// (`--export-invariant-receipts`) for Hybrid On-Prem <-> Cloud kill-chain fusion.
#[must_use]
pub fn collect_exportable_conservation_receipts(
    report: &InvariantDefenseReport,
) -> Vec<ConservationViolationReceipt> {
    report
        .consolidated_incidents
        .iter()
        .flat_map(|inc| inc.conservation_receipts.iter().cloned())
        .filter(ConservationViolationReceipt::invariants_hold)
        .collect()
}

fn is_high_priv_account(actor_low: &str) -> bool {
    actor_low.contains("admin") || actor_low.contains("system") || actor_low.contains("krbtgt")
}

fn is_system_machine_account(actor_low: &str) -> bool {
    // Domain-qualified built-ins (`NT AUTHORITY\NETWORK SERVICE`) and per-service or per-session
    // virtual accounts always hold the impersonation and debug rights this check looks for.
    let name = actor_low.rsplit('\\').next().unwrap_or(actor_low);
    actor_low.is_empty()
        || matches!(name, "system" | "local service" | "network service")
        || actor_low.starts_with("nt service\\")
        || actor_low.contains("apppool\\")
        || name.starts_with("dwm-")
        || name.starts_with("umfd-")
        || actor_low.ends_with('$')
}

fn is_web_or_office_parent(parent_low: &str) -> bool {
    [
        "w3wp.exe",
        "httpd",
        "nginx",
        "tomcat",
        "sqlservr.exe",
        "winword.exe",
        "excel.exe",
        "outlook.exe",
        "msedgewebview2",
    ]
    .iter()
    .any(|p| parent_low.contains(p))
}

fn is_shell_or_lolbin(proc_low: &str, cmd_low: &str) -> bool {
    let joined = format!("{proc_low} {cmd_low}");
    [
        "cmd.exe",
        "powershell",
        "pwsh",
        "mshta",
        "rundll32",
        "certutil",
        "vssadmin",
        "wmic",
        "ntdsutil",
        "procdump",
        "bitsadmin",
    ]
    .iter()
    .any(|k| joined.contains(k))
}

fn extract_secondary_artifact_ts_ms(ev: &OnPremEvent) -> Option<i64> {
    for key in [
        "fn_timestamp_ms",
        "usn_timestamp_ms",
        "prefetch_timestamp_ms",
        "PreviousCreationUtcTimeMs",
    ] {
        if let Some(raw) = ev.field_ci(key) {
            if let Ok(v) = raw.trim().parse::<i64>() {
                if v > 0 {
                    return Some(v);
                }
            }
        }
    }
    None
}

fn extract_lotl_tokens(
    proc_low: &str,
    cmd_low: &str,
    target_obj: &str,
    eid: Option<u32>,
) -> Vec<String> {
    let hay = format!("{} {} {}", proc_low, cmd_low, target_obj.to_ascii_lowercase());
    let mut out = Vec::new();
    for tok in [
        "nltest",
        "bloodhound",
        "adfind",
        "procdump",
        "lsass",
        "ntds",
        "mimikatz",
        "dcsync",
        "kerberoast",
        "wevtutil",
        "vssadmin",
        "wbadmin",
        "bcdedit",
        "wmic",
        "psexec",
        "schtasks",
        "certutil",
        "rclone",
        "azcopy",
        "bitsadmin",
    ] {
        if hay.contains(tok) {
            out.push(String::from(tok));
        }
    }
    if eid == Some(1102) {
        out.push(String::from("clear_log"));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use fdai_contracts::invariant_defense::{ConservationLawKind, InvariantDecision};

    fn base_event(host: &str, actor: &str, eid: u32, ts: i64) -> OnPremEvent {
        OnPremEvent {
            timestamp_ms: ts,
            domain: Some(LogDomain::ActiveDirectory),
            channel: String::from("Security"),
            computer: String::from(host),
            event_id: Some(eid),
            actor: String::from(actor),
            ..Default::default()
        }
    }

    #[test]
    fn onprem_golden_ticket_vs_partial_coverage_abstention_verifies_decisions() {
        // Corpus A: DC01 has 4768 TGTs for normal users, so coverage is high -> forged admin 4769 without 4768 CONFIRMS
        let mut acc_high = OnPremInvariantAccumulator::new(
            ExecutionPlane::OnPremOfflineDfir,
            &[String::from("DC01")],
        );
        acc_high.observe_event(&base_event("DC01", "normal_user", 4768, 100_000), false);
        acc_high.observe_event(&base_event("DC01", "forged_admin", 4769, 105_000), false);
        let htc = vec![HostTimeCoverage {
            host: String::from("DC01"),
            total_events: 2,
            domains: vec![String::from("Active Directory")],
            min_ts_ms: Some(100_000),
            max_ts_ms: Some(105_000),
            min_ts_utc: String::from("2026-12-17T00:00:00Z"),
            max_ts_utc: String::from("2026-12-17T00:00:05Z"),
            clock_skew_warning: String::new(),
        }];
        let rep_high = acc_high.finalize(&htc, false);
        assert!(rep_high.invariants_hold());
        assert_eq!(rep_high.confirmed_attack_count, 1);
        assert_eq!(
            rep_high.consolidated_incidents[0].conservation_receipts[0].law,
            ConservationLawKind::InformationFlowNonInterference
        );

        // Corpus B: NO 4768 events collected anywhere in partial export -> Honest Abstention + Max-EIG probe
        let mut acc_partial = OnPremInvariantAccumulator::new(
            ExecutionPlane::OnPremOfflineDfir,
            &[String::from("DC01")],
        );
        acc_partial.observe_event(&base_event("DC01", "alice", 4769, 105_000), false);
        let rep_partial = acc_partial.finalize(&htc, false);
        assert!(rep_partial.invariants_hold());
        assert_eq!(rep_partial.confirmed_attack_count, 0);
        assert_eq!(rep_partial.abstained_probe_count, 1);
        assert_eq!(
            rep_partial.consolidated_incidents[0].decision,
            InvariantDecision::AbstainNeedsProbe
        );
        assert!(!rep_partial.epistemic_probe_plans.is_empty());
    }

    #[test]
    fn onprem_timestomp_priv_jump_and_log_wipe_campaign_consolidates_into_single_incident() {
        let mut acc = OnPremInvariantAccumulator::new(
            ExecutionPlane::OnPremOfflineDfir,
            &[String::from("DC01")],
        );

        // Step 1: Webshell w3wp -> powershell capability jump on WEB01
        let mut ev1 = base_event("WEB01", "svc_web", 4688, 1_760_000_000_000);
        ev1.domain = Some(LogDomain::WindowsEvent);
        ev1.parent_process = String::from("C:\\Windows\\System32\\inetsrv\\w3wp.exe");
        ev1.process_name = String::from("C:\\Windows\\System32\\WindowsPowerShell\\v1.0\\powershell.exe");
        ev1.command_line = String::from("powershell -enc nltest /dclist:corp");
        ev1.fields
            .insert(String::from("UserPrincipalName"), String::from("svc_web@corp.local"));
        acc.observe_event(&ev1, false);

        // Step 2: NTFS Timestomp on WEB01
        let mut ev2 = base_event("WEB01", "svc_web", 2, 1_750_000_000_000);
        ev2.domain = Some(LogDomain::WindowsEvent);
        ev2.fields
            .insert(String::from("fn_timestamp_ms"), String::from("1760000010000"));
        ev2.fields
            .insert(String::from("UserPrincipalName"), String::from("svc_web@corp.local"));
        acc.observe_event(&ev2, false);

        // Step 3: Event 1102 log wipe on WEB01
        let mut ev3 = base_event("WEB01", "svc_web", 1102, 1_760_000_020_000);
        ev3.domain = Some(LogDomain::WindowsEvent);
        ev3.fields
            .insert(String::from("UserPrincipalName"), String::from("svc_web@corp.local"));
        acc.observe_event(&ev3, true /* wait: test untrusted */ && false);

        let htc = vec![HostTimeCoverage {
            host: String::from("WEB01"),
            total_events: 3,
            domains: vec![String::from("Windows Event")],
            min_ts_ms: Some(1_760_000_000_000),
            max_ts_ms: Some(1_760_000_020_000),
            min_ts_utc: String::from("2026-12-17T00:00:00Z"),
            max_ts_utc: String::from("2026-12-17T00:00:20Z"),
            clock_skew_warning: String::new(),
        }];

        let rep = acc.finalize(&htc, true);
        assert!(rep.invariants_hold());
        assert_eq!(
            rep.confirmed_attack_count, 1,
            "All 3 chained events by svc_web must consolidate into 1 root-cause incident (0% Over-Alert)"
        );
        let exportable = collect_exportable_conservation_receipts(&rep);
        assert!(exportable.len() >= 2);
        assert!(exportable.iter().all(ConservationViolationReceipt::invariants_hold));
    }
}
