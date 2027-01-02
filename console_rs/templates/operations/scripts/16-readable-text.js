// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    /* ---------------- READABLE NAMES FOR RULES, REASONS, STATES AND ALERTS ---------------- */
    // <fdai-ops-readable-text>
    /** `[ko, en]`. English is registered with the i18n engine below. */
    const OPS_INCIDENT_STATE_TEXT = {
      open: ["진행 중", "In progress"],
      opened: ["진행 중", "In progress"],
      in_progress: ["진행 중", "In progress"],
      investigating: ["조사 중", "Investigating"],
      triaged: ["조사 중", "Investigating"],
      review: ["조치 검토", "Reviewing the fix"],
      responding: ["대응 진행 중", "Responding"],
      mitigating: ["대응 진행 중", "Responding"],
      mitigated: ["완화됨", "Mitigated"],
      verifying: ["효과 확인 중", "Verifying"],
      resolved: ["해결됨", "Resolved"],
      closed: ["종결됨", "Closed"],
    };
    const OPS_ALERT_KIND_TEXT = {
      two_layer_rca: ["원인 상관 분석", "Root cause correlation"],
      service_health_outage: ["Azure 서비스 장애", "Azure service outage"],
      nsg_risky_port: ["위험 포트 인터넷 개방", "Risky port open to the internet"],
      unauthorized_change: ["승인 기록 없는 변경", "Change without an approval record"],
      shield_attack_path: ["공격 경로", "Attack path"],
      resource_state_degraded: ["리소스 상태 저하", "Resource state degraded"],
      resource_health_unavailable: ["리소스 사용 불가", "Resource unavailable"],
      metric_stress_critical: ["지표 임계 초과", "Metric over threshold"],
      log_volume_growth: ["로그 양 급증", "Log volume growth"],
      log_error_burst: ["로그 오류 급증", "Log error burst"],
      fdai_installation_acts: ["FDAI 설치가 만든 리소스와 연결", "Resources set up by the FDAI installation"],
      fdai_installation_changes: ["FDAI 설치가 만들거나 바꾼 리소스", "Resources made or changed by the FDAI installation"],
      fdai_installation_downgrade: ["FDAI를 예전 버전으로 되돌림", "FDAI returned to an older version"],
      fdai_installation_update: ["FDAI 업데이트로 바뀐 리소스", "Resources changed by an FDAI update"],
      fdai_other_installation: ["이 구독에 설치되는 다른 FDAI", "Another FDAI installed in this subscription"],
      fdai_missed_alerts: ["이전 버전이 알리지 못한 작업", "Acts that an earlier version did not report"],
      fdai_installation_roles: ["FDAI 설치가 부여한 권한", "Roles given by the FDAI installation"],
      activity_threat_hit: ["의심 활동 로그", "Suspicious activity"],
      k8s_workload_anomaly: ["AKS 워크로드 이상", "AKS workload anomaly"],
      hot_calibration_drift: ["판정 보정 이탈", "Calibration change"],
      forseti_opa_violation: ["정책 위반", "Policy violation"],
      cost_anomaly_spike: ["비용 급증", "Cost spike"],
      backup_job_failure: ["백업 작업 실패", "Backup job failure"],
      capacity_running_out: ["할당량·주소·연결 포트 부족", "Quota, addresses or ports run out"],
      credential_expiring: ["인증서·비밀·키 만료", "Certificate, secret or key ends"],
      backup_vault_failed: ["백업 저장소 오류", "Backup vault problem"],
      resource_health_degraded: ["리소스 성능 저하", "Resource degraded"],
      resource_health_outage: ["Azure 리소스 장애", "Azure resource outage"],
      defender_security_alert: ["Defender 보안 경고", "Defender security alert"],
      defender_security_signal: ["Defender 보안 신호", "Defender security signal"],
      honeytoken_touched: ["미끼 자격 증명 사용", "Decoy credential used"],
      attack_stage_chain: ["공격 단계 연속 실행", "Attack stage chain"],
      agent_agent_health: ["에이전트 상태 이상", "Agent problem"],
      agent_verdict: ["에이전트 판단 요청", "Agent asks for a decision"],
      agent_issue: ["에이전트가 보고한 문제", "Problem reported by an agent"],
      cloud_security_posture_drift: ["보안 설정 이탈", "Changed security setting"],
      defender_cve_confirmed: ["확인된 취약점", "Confirmed vulnerability"],
      service_health_planned_maintenance: ["Azure 예정 점검", "Azure planned maintenance"],
      service_health_advisory: ["Azure 서비스 공지", "Azure service advisory"],
      service_health_security_advisory: ["Azure 보안 공지", "Azure security advisory"],
      service_health_billing_notice: ["Azure 청구 안내", "Azure billing notice"],
      service_health_unclassified: ["Azure 서비스 알림", "Azure service notice"],
    };

    const OPS_ALERT_SOURCE_TEXT = {
      azure_inventory_observer: ["인벤토리 수집기", "Inventory collector"],
      azure_log_observer: ["로그 수집기", "Log collector"],
      aks_outbound_connector: ["AKS 관측 커넥터", "AKS connector"],
      observation_campaign_collectors: ["관측 캠페인 수집기", "Observation campaign collectors"],
      mandatory_monitoring_observer: ["필수 관제 점검", "Mandatory monitoring"],
      ai_agent_discovery: ["AI 에이전트 탐지", "AI agent discovery"],
      pantheon_forseti_opa: ["정책 점검 (Forseti)", "Policy checks (Forseti)"],
      temporal_causal_worker: ["원인 상관 분석기", "Root cause correlation"],
      subscription_shield_gateway: ["구독 보호", "Subscription shield"],
      subscription_shield: ["구독 보호", "Subscription shield"],
      subscription_shield_watchdog: ["구독 보호", "Subscription shield"],
      threat_coverage_gateway: ["위협 감지 범위 점검", "Threat coverage check"],
      threat_intel_hot_cve: ["긴급 취약점 정보", "Urgent vulnerability feed"],
      threat_intel_hot_cve_api: ["긴급 취약점 정보", "Urgent vulnerability feed"],
      pg_direct_access_guard: ["데이터베이스 직접 접속 점검", "Direct database access check"],
      "fdai.pantheon.forseti.t0_opa": ["정책 점검 (Forseti)", "Policy checks (Forseti)"],
      agents: ["FDAI 에이전트", "FDAI agents"],
      cost_collection: ["비용 수집기", "Cost collector"],
      log_volume: ["로그 양 점검", "Log volume check"],
      observation_campaign_capacity: ["용량과 할당량 점검", "Capacity and quota check"],
      observation_campaign_expiry: ["만료 예정 점검", "Expiry check"],
      azure_activity_log: ["Azure 활동 로그", "Azure activity log"],
      azure_policy: ["Azure Policy", "Azure Policy"],
      defender_for_cloud: ["Defender for Cloud", "Defender for Cloud"],
    };

    /** Incident lifecycle state. "open" here is not a circuit breaker state. */
    function opsIncidentStateKo(raw) {
      const key = String(raw || "").trim().toLowerCase().replace(/[\s-]+/g, "_");
      return opsKo(OPS_INCIDENT_STATE_TEXT, key) || String(raw || "").trim() || "미측정";
    }

    /** Alert category, or "" when the kind is unknown. */
    function opsAlertKindKo(raw) {
      return opsKo(OPS_ALERT_KIND_TEXT, String(raw || "").trim().toLowerCase());
    }

    /** Where an alert came from, or "" when the source is unknown. */
    function opsAlertSourceKo(raw) {
      const key = String(raw || "").trim().toLowerCase();
      return key.startsWith("realtime_ingress:") ? "실시간 이벤트 수신" : opsKo(OPS_ALERT_SOURCE_TEXT, key);
    }

    /** Korean headline of a dispatched alert. The English original stays the English headline. */
    function opsAlertTitleKo(raw) {
      const s = String(raw || "").trim();
      const change = { create: "생성", update: "수정", delete: "삭제", write: "수정" };
      const forms = [
        [/^Unauthorized ARM (.+) detected$/i, (m) => `리소스 ${change[m[1].toLowerCase()] || m[1]} 감지 (승인 기록 없음)`],
        [/^Critical Azure Monitor stress on (.+)$/i, (m) => `지표 ${m[1]} 임계 초과`],
        [/^Critical OTLP metric stress on (.+)$/i, (m) => `지표 ${m[1]} 임계 초과`],
        [/^AKS workload anomaly:\s*(.+)$/i, (m) => `AKS 워크로드 이상: ${m[1]}`],
        [/^Resource (.+) entered '(.+)' state$/i, (m) => `리소스 상태 저하: ${m[2]} (${m[1]})`],
        [/^Azure ResourceHealth Unavailable \((.+)\)$/i, (m) => `Azure 리소스 사용 불가 (${m[1]})`],
        [/^Azure Service Health (?:Active Outage|\w+):\s*(?:Active - )?(.+)$/i, (m) => `${(OPS_HEALTH_TEXT[opsHealthNotice(m[0]).type] || OPS_HEALTH_TEXT.other).name[0]}: ${m[1]}`],
        [/^Daily Azure Cost Spike \(([\d.]+)x 7d baseline\)$/i, (m) => `일일 Azure 비용 급증 (7일 평균의 ${m[1]}배)`],
        [/^Recovery Vault Backup Jobs Failed \((\d+)\)$/i, (m) => `백업 작업 실패 ${m[1]}건`],
        [/^Risky port open to the internet: rule (.+)$/i, (m) => `위험 포트 인터넷 개방: ${m[1] === "without a name" ? "이름 없는 규칙" : m[1]}`],
        [/^Risky Inbound NSG Rules Open to Internet \((\d+) NSG\)$/i, (m) => `인터넷에 위험 포트를 연 NSG ${m[1]}개`],
        [/^Forseti T0 OPA Violation:\s*(.+)$/i, (m) => `정책 위반: ${opsRuleNameKo(m[1]) || m[1]}`],
        [/^HOT Calibration Drift on domain '(.+)' \((.+)\)$/i, (m) => `판정 보정 이탈: ${m[1]} (${m[2]})`],
        [/^Two-Layer RCA:\s*(.+?) -> (.+)$/i, (m) => `원인 상관 분석: ${m[1]} -> ${m[2]}`],
        [/^\[AI Agent Governance\]\s*(.+)$/i, (m) => `AI 에이전트 관리: ${m[1]}`],
        [/^Real-time (.+?) event:\s*(.+)$/i, (m) => `실시간 ${m[1]} 이벤트: ${m[2]}`],
      ];
      for (const [re, ko] of forms) {
        const m = s.match(re);
        if (m) return ko(m);
      }
      return "";
    }

    /** Shortens every subscription id in a text, so a table or a drawer does not show it in full. */
    function maskSubscriptionIds(raw) {
      return String(raw || "").replace(/(subscriptions\/)([0-9a-f]{8})-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}/gi, "$1$2...");
    }

    /**
     * Audit record id in the form the audit screen opens (`audit:138`), or "" when `raw` does not
     * name an audit record. A resource id is not an audit record id.
     */
    function normalizeAuditItemId(raw) {
      const s = String(raw || "").trim();
      const seq = s.match(/^(?:(?:audit|seq)[:-])?(\d+)$/i);
      if (seq) return `audit:${seq[1]}`;
      if (/^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i.test(s)) return s;
      return /^[0-9a-f]{64}$/i.test(s) ? s : "";
    }

    /** Title of a stored incident that names a catalog rule or an Azure Policy, or "". */
    function opsRuleTitleKo(raw, policyNamesKo = {}) {
      const s = String(raw || "").trim();
      const resolved = s.match(/^Resolved:\s*(.+)$/i);
      if (resolved) {
        const inner = resolved[1].trim();
        const closedBy = {
          "the provider reports recovery": "Azure에서 복구를 확인함",
          "a change worked": "적용한 조치로 정상화됨",
        }[inner.toLowerCase()];
        if (closedBy) return `${closedBy} · 해결됨`;
        const guid = inner.match(/^azure-policy\.([0-9a-f-]{36})$/i);
        const policy = guid
          ? policyNamesKo[guid[1].toLowerCase()] || `Azure Policy (${guid[1].slice(0, 8)}...)`
          : inner.replace(/^azure-policy\./i, "Azure Policy ").replace(/^defender\.assessment\./i, "Defender ");
        return `${opsRuleNameKo(inner) || opsRuleTitleKo(inner, policyNamesKo) || policy} · 해결됨`;
      }
      const tail = s.match(/\s*\(([^()]+)\)\s*$/);
      const leaf = tail && !/^\d+\s+resources?$/i.test(tail[1]) && !/^scope-/i.test(tail[1]) && !opsReasonKo(tail[1])
        ? ` · ${tail[1]}`
        : "";
      const policy = s.match(/^Azure Policy NonCompliant:\s*(.+)$/i);
      if (policy) {
        const name = policy[1].replace(/\s*\(\d+\s+resources?\)\s*$/i, "").replace(/\s*\(scope-[0-9a-f]+\)\s*$/i, "").trim();
        const words = typeof reportedWords === "function" ? reportedWords(name) : null;
        return /^[0-9a-f-]{36}$/i.test(name.split(/\s/)[0]) ? "" : words ? words[0] : `${name} 미준수`;
      }
      const rule = s.replace(/^Policy violation:\s*/i, "").match(/^([a-z0-9-]+(?:\.[a-z0-9-]+)+)(?=$|[\s:(])/i);
      const name = rule ? opsRuleNameKo(rule[1]) : "";
      return name ? `${opsUnmetPolicyKo(name)}${leaf}` : "";
    }
    /** The reason that a person wrote for an approval request, or "" when an agent made the request. */
    function opsPersonReason(context) {
      return context && context.origin === "incident-action-launchpad" ? String(context.reason || "").trim() : "";
    }
    /**
     * Why nobody can approve a request of a person yet, as [Korean, English], or null when it is ready.
     * The Core checks a real change first and then shows the dry run, so one approval is enough. It marks
     * a new request within seconds, and the page must not offer the approval before that.
     */
    function opsChecksNote(raw, nowMs) {
      const context = (raw && raw.approval_context) || {};
      if (context.origin !== "incident-action-launchpad" || String((raw && raw.status) || "pending").toLowerCase() !== "pending") return null;
      const checks = String(raw.checks || "");
      const isNew = !checks && nowMs - Date.parse(String(raw.parked_at || "")) < 60000;
      if (checks !== "running" && !isNew) return null;
      const why = {
        undo_not_tested: ["이런 종류의 변경을 되돌릴 수 있는지 처음 한 번 시험해야 합니다. 시험해도 되는 리소스(앱이면 그 클러스터)에 fdai-drill=allowed 태그를 붙이면 FDAI가 시험을 제안합니다.", "The undo of this kind of change has to be tested once. FDAI proposes the test when a resource that may be used for it, or the cluster of an app, has the tag fdai-drill=allowed."],
        another_change_works_on_it: ["같은 리소스에서 진행 중인 다른 변경이 끝나면 이어서 확인합니다.", "The check goes on when another change of the same resource has ended."],
        executor_not_available: ["조치를 실행하는 서비스에 연결되면 이어서 확인합니다.", "The check goes on when the service that carries out actions can be reached."],
        the_executor_needs_an_update: ["조치를 실행하는 서비스를 업데이트하면 이어서 확인합니다.", "The check goes on after an update of the service that carries out actions."],
      }[String(raw.checks_wait_for || "")];
      return why
        ? [`승인하기 전의 확인이 끝나지 않았습니다. ${why[0]}`, `A check before the approval is not done yet. ${why[1]}`]
        : ["안전장치를 확인하고 미리 실행해 보는 중입니다. 끝나면 결과를 보고 한 번만 승인하면 됩니다.", "FDAI checks the safeguards and makes a dry run. After that you see the result and approve once."];
    }
    /** Why a request still waits although somebody decided, as [Korean, English]. The Core writes the note. */
    function opsStillOpenNote(context) {
      const note = String((context && context.note) || "").trim();
      if (!note) return null;
      if (note.startsWith("Another person than the one who asked")) {
        return ["요청한 사람이 직접 승인해서 그 승인은 인정되지 않았습니다. 다른 사람이 승인해야 합니다.", "The person who asked approved it, so that approval does not count. Another person must approve."];
      }
      if (note.startsWith("Another person must approve too")) {
        return ["이미 승인한 사람이 다시 승인했습니다. 다른 사람의 승인이 더 필요합니다.", "The same person approved twice. Another person must approve too."];
      }
      if (note.startsWith("The checks before the approval")) {
        return ["확인이 끝나기 전에 승인해서 그 승인은 인정되지 않았습니다. 결과를 본 뒤 다시 결정하세요.", "The approval came before the checks were done, so it does not count. Decide again after you see the result."];
      }
      if (note.startsWith("A freeze period is active")) {
        return ["승인이 있었지만 동결 기간이라 소유자의 승인이 더 필요합니다.", "Somebody approved it, but a freeze is active, so an owner must approve too."];
      }
      if (note.startsWith("Somebody works on this resource")) {
        return ["승인이 있었지만 다른 사람이 이 리소스에서 작업하고 있어 소유자의 승인이 더 필요합니다.", "Somebody approved it, but somebody works on this resource, so an owner must approve too."];
      }
      const part = note.match(/^(\d+) of (\d+) people approved/);
      if (part) return [`${part[2]}명 중 ${part[1]}명이 승인했습니다. 다른 사람의 승인이 더 필요합니다.`, note];
      return note === "This decision is not known." ? ["기록된 결정을 알 수 없어 다시 결정해야 합니다.", "The recorded decision is not known. Decide again."] : [note, note];
    }
    /** Whether only the work of a person holds the change, and no freeze. */
    function opsHeldByWork(holds) {
      return Array.isArray(holds) && holds.length > 0 && holds.every((hold) => hold && hold.kind === "work");
    }
    /** When the last of these periods ends, as the end of a line. Work can take longer than planned. */
    function opsPeriodEnd(periods, isNow = true) {
      const end = Math.max(0, ...periods.map((period) => Number(period.until_ms) || 0));
      if (!end) return "";
      const at = formatEventClockWithDate(end);
      if (!isNow) return opsTx(` · 예정된 끝 ${at}`, ` · planned end ${at}`);
      return end < Date.now()
        ? opsTx(` · 예정된 끝(${at})이 지남`, ` · planned end ${at} has passed`)
        : opsTx(` · ${at}까지`, ` · until ${at}`);
    }
    /** The record that proves that an alert is over. */
    function opsEndedBecause(reason) {
      const known = {
        the_resource_was_deleted: ["Azure가 이 리소스의 삭제를 보고했습니다.", "Azure reported that this resource was deleted."],
        the_role_has_no_admin_rights: ["Azure 기록에서 확인한 역할은 관리자 권한이 아닙니다.", "The Azure records show that the role gives no administrator rights."],
        the_measurement_is_normal_again: ["수집기가 측정한 값이 정상으로 돌아왔습니다.", "What the collector measures is normal again."],
        the_cost_is_usual_again: ["이 서비스의 하루 비용이 평소 수준으로 돌아왔습니다.", "The daily cost of this service is usual again."],
      }[reason];
      return known ? opsPair(known) : "";
    }
    /** One row for each kind of period, `[label, titles and the end]`. */
    function opsWorkFacts(periods, workLabel, isNow = true) {
      const all = Array.isArray(periods) ? periods : [];
      return [
        [opsTx("동결 기간", "Freeze"), "freeze"],
        [opsTx("점검 기간", "Maintenance period"), "maintenance"],
        [workLabel, "work"],
      ].map(([label, kind]) => [label, all.filter((period) => (period.kind || "freeze") === kind)])
        .filter(([, list]) => list.length)
        .map(([label, list]) => [label, `${list.map((period) => period.title || period.window_id).join(", ")}${opsPeriodEnd(list, isNow)}`]);
    }
    /** Why a decision was not stored, as [Korean, English]. */
    function opsDecisionRefused(status, code) {
      if (code === "own_request") return ["본인이 요청한 변경은 직접 승인할 수 없습니다. 다른 승인자에게 부탁하세요.", "You cannot approve a change that you asked for. Ask another approver."];
      if (code === "own_restart") return ["본인이 요청한 재시작은 직접 승인할 수 없습니다. 다른 승인자에게 부탁하세요. 소유자가 운영 정책에서 본인 승인을 허용하면 직접 승인할 수 있습니다.", "You cannot approve a restart that you asked for. Ask another approver. An owner can allow it in the operations policy."];
      if (code === "freeze_needs_administrator") return ["동결 기간이라 소유자만 승인할 수 있습니다. 소유자에게 부탁하세요.", "A freeze is active, so only an owner can approve this. Ask an owner."];
      if (code === "work_needs_administrator") return ["다른 사람이 이 리소스에서 작업하고 있어 소유자만 승인할 수 있습니다. 소유자에게 부탁하거나 작업이 끝난 뒤 승인하세요.", "Somebody works on this resource, so only an owner can approve this. Ask an owner, or approve it after the work."];
      if (status === 401) return ["로그인이 끝나 결정을 기록하지 못했습니다. 다시 로그인한 뒤 시도하세요.", "The decision was not recorded, because you are signed out. Sign in and try again."];
      if (status === 403) return ["승인자나 소유자 역할이 없어 결정을 기록하지 못했습니다. 역할을 받거나 다른 승인자에게 부탁하세요.", "The decision was not recorded, because you have neither the Approver nor the Owner role. Get the role or ask another approver."];
      if (status === 409) return ["이 요청에는 이미 다른 결정이 기록되어 있습니다. 화면을 새로 고쳐 확인하세요.", "Another decision is already recorded for this request. Refresh the page to see it."];
      if (status === 429) return ["요청이 많아 결정을 기록하지 못했습니다. 잠시 후 다시 시도해 주세요.", "The decision was not recorded, because there are too many requests. Try again in a moment."];
      return ["운영 제어 서비스에 연결하지 못해 결정이 기록되지 않았습니다. 서비스를 연결한 뒤 다시 시도하세요.", "The decision was not recorded, because the operator service cannot be reached. Connect it and try again."];
    }
    /** Azure settings that a change line can name, as [Korean, English]. The technical details keep the Azure name. */
    const OPS_AZURE_SETTINGS = {
      publicNetworkAccess: ["공용 네트워크 접근", "Public network access"],
      supportsHttpsTrafficOnly: ["HTTPS 연결만 허용", "HTTPS connections only"],
      httpsOnly: ["HTTPS 연결만 허용", "HTTPS connections only"],
      allowBlobPublicAccess: ["익명 Blob 접근", "Anonymous blob access"],
      allowSharedKeyAccess: ["공유 키 접근", "Shared key access"],
      disableLocalAuth: ["키 로그인 막기", "Block sign-in with keys"],
      adminUserEnabled: ["관리자 계정", "Admin account"],
      enablePurgeProtection: ["완전 삭제 방지", "Purge protection"],
      enableRbacAuthorization: ["Azure 역할로 권한 관리", "Access by Azure roles"],
      isVersioningEnabled: ["Blob 버전 보관", "Blob versioning"],
      zoneRedundant: ["영역 중복", "Zone redundancy"],
      minimumTlsVersion: ["최소 TLS 버전", "Minimum TLS version"],
      minTlsVersion: ["최소 TLS 버전", "Minimum TLS version"],
      deleteRetentionPolicy: ["삭제한 데이터 보관", "Keeping deleted data"],
      containerDeleteRetentionPolicy: ["삭제한 컨테이너 보관", "Keeping deleted containers"],
      retentionInDays: ["로그 보관 일수", "Days that logs are kept"],
    };
    /** The value of an Azure setting as [Korean, English]. An unknown form stays as it is. */
    function opsSettingValue(value) {
      const plain = { true: ["켜짐", "on"], false: ["꺼짐", "off"], Enabled: ["켜짐", "on"], Disabled: ["꺼짐", "off"], TLS1_0: ["1.0", "1.0"], TLS1_1: ["1.1", "1.1"], TLS1_2: ["1.2", "1.2"], TLS1_3: ["1.3", "1.3"] };
      if (Object.hasOwn(plain, value)) return plain[value];
      if (/^\{.*\}$/.test(value)) {
        try {
          const { enabled, days, ...rest } = JSON.parse(value);
          if (!Object.keys(rest).length && enabled === false) return ["하지 않음", "off"];
          if (!Object.keys(rest).length && enabled === true && Number.isFinite(days)) return [`${days}일`, `${days} days`];
        } catch { /* not JSON: shown as written */ }
      }
      return [value, value];
    }
    /** A change that the Core describes as "subject from A to B", as [Korean, English]. */
    function opsChangeText(subject, from, to) {
      if (to === "restarted") return ["실행 중인 복제본을 새것으로 바꿈", "the running replicas are replaced by new ones"];
      const setting = Object.hasOwn(OPS_AZURE_SETTINGS, subject) ? OPS_AZURE_SETTINGS[subject] : null;
      if (setting) {
        const [before, after] = [opsSettingValue(from), opsSettingValue(to)];
        const none = (value, text) => (value === "nothing" || value === "none" ? "없음" : text);
        return [`${setting[0]}: ${none(from, before[0])} → ${none(to, after[0])}`, `${setting[1]}: ${before[1]} → ${after[1]}`];
      }
      const name = { "instance count": "인스턴스 수", "replica count": "복제본 수", "power state": "전원 상태", "running replicas": "실행 중인 복제본", zones: "가용성 영역", "virtual machine": "가상 머신", "web app": "웹 앱", "the revision that serves the requests": "요청을 처리하는 리비전", "the firewall rules": "WAF 규칙", "the logs": "로그", "the size of the app": "앱 크기", "the version of the app": "앱 이미지", "the standby in another zone": "다른 영역의 대기 서버", "zone redundancy": "영역 이중화", "the place of the backups": "백업을 두는 곳", "the disk": "디스크", "the role of the identity": "ID의 구독 역할", "the application gateway in front of the web servers": "웹 서버 앞의 Application Gateway" }[subject] || subject.replace(/^the security rule /, "보안 규칙 ");
      const ko = (value) => value === "nothing" || value === "none" ? "없음" : value
        .replace(/^the settings of (\S+)$/, "$1의 설정으로 만든 새 리비전")
        .replace(/^one in the new subnet (\S+), closed to the internet$/, "새 서브넷 $1에 1개, 인터넷에는 닫힌 상태")
        .replace(/^sent to the workspace (\S+), charged by amount/, "작업 영역 $1에 보냄(보낸 양만큼 요금 발생)")
        .replace(/^([\d.]+) CPU and (\S+)$/, "CPU $1, 메모리 $2").replace(/^on$/, "켜짐").replace(/^off$/, "꺼짐")
        .replace(/^one in another zone, which costs as much as the server itself$/, "다른 영역에 1대(서버 1대만큼 요금 추가)").replace(/^one in the same zone$/, "같은 영역에 1대")
        .replace(/^this region and a second one, which Azure sets up within 48 hours$/, "이 지역과 다른 지역(Azure가 48시간 안에 반영)").replace(/^this region only$/, "이 지역만")
        .replace(/^(\d+) GB that no machine uses$/, "쓰는 곳이 없는 $1 GB").replace(/^one that no machine uses$/, "쓰는 곳이 없음")
        .replace(/^deleted, with a snapshot of it kept$/, "삭제하고 스냅샷은 보관")
        .replace(/^no such rule$/, "없음").replace(/^(Allow|Deny) (Inbound|Outbound) (\S+), source (.+), destination (.+), port (.+), priority (\d+)$/, (_, act, way, protocol, source, target, port, priority) =>
          `${act === "Allow" ? "허용" : "차단"}, ${way === "Inbound" ? "들어오는 연결" : "나가는 연결"}, ${protocol}, 출발지 ${source}, 목적지 ${target}, 포트 ${port}, 우선순위 ${priority}`)
        .replace(/^not assigned$/, "없음").replace(/^(.+) on the whole subscription$/, (_, role) => `구독 전체에 ${role === "a custom or smaller role" ? "사용자 지정 역할" : role}`)
        .replace(/^sent by another setting/, "다른 설정이 보내는 중").replace(/^not sent/, "보내지 않음")
        .replace(/, audit on$/, ", 감사 켜짐").replace(/, audit off$/, ", 감사 꺼짐")
        .replace(/(CVE-[\d-]+): (no rule|a rule that is turned off|a rule that only logs|a rule that blocks)/g,
          (_, cve, rule) => `${cve} ${{ "no rule": "규칙 없음", "a rule that is turned off": "꺼진 규칙", "a rule that only logs": "기록만 하는 규칙", "a rule that blocks": "차단하는 규칙" }[rule]}`);
      return [`${name}: ${ko(from)} → ${ko(to)}`, `${subject}: ${from} → ${to}`];
    }
    /**
     * What an agent wrote into an approval request, as [Korean, English]: why it asks, and what the
     * change does. A sentence that is not known here stays as the agent wrote it.
     */
    function opsAgentNotes(context, metricName) {
      const reason = String((context && context.reason) || "").trim();
      const name = (raw) => (metricName ? metricName(raw) : raw);
      const known = [
        [/^(\S+) is ([-\d.]+), usually ([-\d.]+)$/, (m) => `${name(m[1])} 값이 ${m[2]}입니다. 평소에는 ${m[3]}입니다.`],
        [/^(.+) cost ([-\d.]+) ([A-Z]{3}), usually ([-\d.]+)$/, (m) => `${m[1]} 비용이 하루 ${m[2]} ${m[3]}입니다. 평소에는 ${m[4]} ${m[3]}입니다.`],
        [/^(\S+) stayed below ([\d.]+)% while cost rose$/, (m) => `${name(m[1])} 값이 ${m[2]}% 아래인데 비용이 늘었습니다.`],
        [/^(\S+) reaches ([\d.]+)% in (\d+) hours$/, (m) => `${name(m[1])} 값이 약 ${m[3]}시간 뒤에 ${m[2]}%가 됩니다.`],
        [/^(\S+) doubles in about (\d+) hours$/, (m) => `${name(m[1])} 값이 약 ${m[2]}시간 뒤에 두 배가 됩니다.`],
        [/^Another change waits until somebody has seen this undo work: (.+)$/, (m) => `같은 종류의 변경이 기다리고 있습니다. 되돌리기가 되는지 먼저 시험합니다. 시험 대상: ${opsChangeText(m[1], "", "")[0].split(": ")[0]}`],
        [/^(\d+) configuration changes within one hour$/, (m) => `한 시간 안에 설정이 ${m[1]}번 바뀌었습니다.`],
        [/^(\d+) security events within one hour for (.+)$/, (m) => `${m[2]}에서 한 시간 안에 보안 이벤트가 ${m[1]}건 생겼습니다.`],
      ];
      const log = opsLogReading(reason);
      const hit = log ? [reason, () => log[0]] : known.map(([form, ko]) => [reason.match(form), ko]).find(([m]) => m);
      const plain = log || hit ? null : fdaiAgentSentence(reason);
      const english = log ? log[1] : fdaiAgentSentence(reason)?.[1] || reason;
      const parts = [];
      const summary = String((context && context.summary) || "");
      const change = summary.match(/ Changes (.+?) from (.+?) to (.+?)\.(?= |$)/) || summary.match(/ The dry run shows: (.+?) from (.+?) to (.+?)\.(?= |$)/);
      if (change) parts.push(opsChangeText(change[1], change[2], change[3]));
      const cost = summary.match(/ Costs about (\d+) USD (more|less) each month at list price\./);
      if (cost) {
        parts.push([`정가 기준 월 약 ${cost[1]} USD ${cost[2] === "more" ? "증가" : "감소"}`, `about ${cost[1]} USD ${cost[2]} each month at list price`]);
      } else if (summary.includes(" The monthly cost stays the same.")) {
        parts.push(["월 비용은 그대로", "the monthly cost stays the same"]);
      } else if (summary.includes(" The change of the cost is not known.")) {
        parts.push(["비용 변화는 알 수 없음", "the change of the cost is not known"]);
      }
      return {
        reason: reason ? [hit ? hit[1](hit[0]) : plain ? plain[0] : reason, english] : null,
        effect: parts.length ? [parts.map((p) => p[0]).join(" · "), parts.map((p) => p[1]).join(" · ")] : null,
      };
    }

    /** Names of the other catalog actions. OPS_ACTION_NAMES also decides what a person may ask for, so they stay apart. */
    const OPS_OTHER_ACTION_NAMES = {
      "governance.grant-exemption": ["규칙 예외 허용", "Grant an exemption"],
      "governance.override-ceiling": ["자동 실행 한도 바꾸기", "Change the limit for automatic actions"],
      "governance.override-promote-action-type": ["조치를 실제 실행으로 바로 전환", "Let an action run for real, as an exception"],
      "governance.promote-action-type": ["조치를 실제 실행으로 전환", "Let an action run for real"],
      "governance.promote-effect-model": ["효과 예측 모델 적용", "Start using an effect model"],
      "governance.promote-typed-selection-read": ["조회 도구 선택 방식 적용", "Start using a way to select read tools"],
      "governance.reapply-rule-assignment": ["규칙 할당 다시 적용", "Apply a rule assignment again"],
      "governance.retire-rule": ["규칙 사용 끝내기", "Stop using a rule"],
      "ops.assignment-role-grant": ["역할 부여", "Grant a role"],
      "ops.assignment-role-revoke": ["역할 회수", "Remove a role"],
      "ops.drain-connection": ["부하 분산 대상에서 연결 빼기", "Drain connections from a backend"],
      "ops.flush-cache": ["캐시 비우기", "Flush the cache"],
      "ops.publish-change-summary": ["변경 요약 게시", "Publish a change summary"],
      "ops.restart-service": ["서비스 재시작", "Restart a service"],
      "ops.restore-alert-configuration": ["알림 설정 되돌리기", "Restore an alert setting"],
      "ops.rollback-kubernetes-rollout": ["AKS 앱을 이전 버전으로 되돌리기", "Return an AKS app to an earlier version"],
      "ops.rotate-cert": ["인증서 교체", "Rotate a certificate"],
      "ops.set-alert-notification-window": ["알림 받는 시간 설정", "Set when alerts are sent"],
      "ops.switch-t2-proposer-route": ["AI 제안 모델 연결 전환", "Switch the AI proposer route"],
      "ops.tune-alert-evaluation": ["알림 기준 조정", "Tune an alert condition"],
      "ops.update-alert-routing": ["알림 받는 곳 변경", "Change where alerts go"],
      "provision.aks-outbound-observer": ["비공개 AKS 관측 커넥터 배포", "Deploy the connector for a private AKS cluster"],
      "remediate.apply-preflight-toggle": ["배포 사전 점검 설정 적용", "Apply a deployment preflight setting"],
      "remediate.azure-policy-managed": ["Azure Policy 수정 작업 실행", "Run an Azure Policy remediation"],
      "remediate.block-ca-named-location": ["공격 IP를 로그인 차단 목록에 추가", "Block attacking addresses at sign-in"],
      "remediate.deploy-security-sensor": ["보안 센서 설치", "Install a security sensor"],
      "remediate.emergency-patch-workload": ["긴급 보안 패치 적용", "Apply an emergency security patch"],
      "remediate.enforce-ai-mcp-guardrail": ["AI 사용 보호 설정 적용", "Apply the protection of AI use"],
      "remediate.enforce-ca-mfa-policy": ["다단계 인증 정책 복구", "Restore the multifactor sign-in policy"],
      "remediate.enforce-edr-hardening-policy": ["단말 보호 정책 적용", "Apply the endpoint protection policy"],
      "remediate.kubernetes-network-policy": ["쿠버네티스 네트워크 정책 적용", "Apply a Kubernetes network policy"],
      "remediate.remove-rogue-app-credential": ["승인되지 않은 앱 비밀 삭제", "Remove an unapproved app credential"],
      "remediate.revoke-entra-sessions": ["침해된 계정 로그인 끊기", "Sign out a compromised account"],
      "remediate.revoke-oauth-consent": ["과도한 앱 동의 회수", "Revoke an excessive app consent"],
      "remediate.set-retention-policy": ["로그 보관 기간 바꾸기", "Change how long logs are kept"],
      "remediate.subscription-tag-add": ["구독에 태그 추가", "Add a tag to the subscription"],
      "tool.block-cicd-deployment-and-rotate-token": ["배포 파이프라인 차단 및 토큰 교체", "Block a deployment pipeline and rotate its token"],
      "tool.file-irp-followup": ["사고 후속 작업 등록", "File an incident follow-up"],
      "tool.file-security-followup": ["보안 후속 작업 등록", "File a security follow-up"],
      "tool.generate-pdf": ["PDF 보고서 만들기", "Create a PDF report"],
      "tool.mde-isolate-machine": ["Defender로 컴퓨터 격리", "Isolate a machine with Defender"],
      "tool.open-fix-pr": ["수정 PR 만들기", "Open a fix pull request"],
      "tool.open-incident-ticket": ["장애 티켓 만들기", "Open an incident ticket"],
      "tool.purview-dlp-alert": ["Purview에 정보 유출 알림 보내기", "Send a data loss alert to Purview"],
      "tool.request-release": ["배포 PR 만들기", "Open a release pull request"],
      "tool.revoke-developer-deploy-token": ["개발자 배포 토큰 회수", "Revoke a developer deploy token"],
      "tool.run-chaos-experiment": ["장애 대응 실험 실행", "Run a chaos experiment"],
      "tool.run-investigation": ["원인 조사 실행", "Run an investigation"],
      "tool.run-python-on-vm": ["가상 머신에서 Python 실행", "Run Python on a virtual machine"],
      "tool.sync-siem-incident": ["SIEM에 사고 동기화", "Sync an incident to the SIEM"],
    };

    /** What chat wrote into a request about its way back, its stop and its reach, as [Korean, English]. */
    function opsChatOrderText(text) {
      const known = {
        "추가한 규칙만 정책에서 제거": "Remove only the added rule from the policy",
        "이 배포로 만든 리소스를 모두 삭제": "Delete every resource that this deployment created",
        "되돌리기 전에 요청을 처리하던 리비전으로 복원": "Return to the revision that served the requests before",
        "선택한 리소스 1개": "One selected resource",
        "선택한 Container App 1개": "One selected container app",
        "선택한 앱 1개": "One selected app",
        "되돌리기 전 버전으로 복원": "Return to the version from before",
        "선택한 작업 영역 1개": "One selected workspace",
        "바꾸기 전의 보관 기간으로 복원": "Return to the number of days from before",
        "선택한 WAF 정책을 쓰는 모든 사이트": "Every site that uses the selected WAF policy",
        "새 게이트웨이와 서브넷. 기존 서버와 DNS는 바뀌지 않음": "A new gateway and subnet. The existing servers and the DNS do not change",
      }[text];
      if (known) return [text, known];
      const set = text.match(/^조치 유형 (\S+)에 정해진 (방식|조건)$/);
      return set ? [text, `The ${set[2] === "방식" ? "way" : "condition"} that is set for the action type ${set[1]}`] : null;
    }

    /** The way back that an action promises. The audit log says it with the same words (EV_ROLLBACK_WAYS). */
    const OPS_ROLLBACK_WAYS = {
      scripted: ["정해진 절차로 되돌리기", "Undo by a prepared procedure"],
      pr_revert: ["변경 요청(PR) 되돌리기", "Revert the pull request"],
      snapshot_restore: ["저장해 둔 상태로 복원", "Restore a snapshot"],
      pitr: ["지정한 시점으로 복원", "Restore to a point in time"],
      state_forward_only: ["되돌릴 수 없음, 새 변경으로만 고침", "Cannot be undone, only fixed by a new change"],
    };
    /** How an approved change is undone, as [Korean, English], or null when nothing was recorded. */
    function opsRollbackText(raw) {
      const ref = String(raw || "").trim();
      if (!ref) return null;
      const chat = opsChatOrderText(ref);
      if (chat) return [`기록된 방법: ${chat[0]}`, `Recorded way: ${chat[1]}`];
      return OPS_ROLLBACK_WAYS[ref.toLowerCase()] || (/^(?:rollback:|sha256:)/i.test(ref)
        ? ["되돌릴 기준이 저장되어 있음", "A state to return to is stored"]
        : [`기록된 방법: ${ref}`, `Recorded way: ${ref}`]);
    }

    /** What an approval does. Only `practice` is sure to change nothing. */
    const OPS_APPROVAL_KINDS = {
      real: { tone: "sre", label: ["실제 변경", "Real change"], say: ["승인하면 실제 리소스가 바뀝니다. 그 전에는 그대로입니다.", "An approval changes the real resource. Nothing changes before that."] },
      drill: { tone: "sre", label: ["복구 훈련", "Drill"], say: ["승인하면 리소스 하나를 실제로 바꿨다가 원래대로 되돌립니다.", "An approval changes one real resource and restores it afterwards."] },
      asked: { tone: "sre", label: ["사람이 요청", "Asked by a person"], say: ["사람이 요청한 조치입니다. 실제 실행이 허용된 조치라면 승인한 뒤 리소스가 바뀝니다.", "A person asked for this. If this action may run for real, an approval changes the resource."] },
      rule: { tone: "human", label: ["판단 기준", "Decision rule"], say: ["승인하면 FDAI가 판단하는 기준이 바뀝니다. 리소스는 바로 바뀌지 않습니다.", "An approval changes how FDAI decides. It does not change a resource by itself."] },
      manual: { tone: "human", label: ["직접 적용", "Applied by a person"], say: ["승인하면 적용할 준비가 끝납니다. 실제 적용은 사람이 합니다.", "An approval prepares the change. A person applies it."] },
      unknown: { tone: "sre", label: ["방식 기록 없음", "Mode not recorded"], say: ["실제로 바뀌는지 기록되지 않았습니다. 바뀔 수 있다고 보고 결정하세요.", "The record does not say whether this changes anything. Decide as if it does."] },
      practice: { tone: "neutral", label: ["연습", "Practice"], say: ["연습 질문입니다. 승인해도 리소스는 바뀌지 않고, 답은 FDAI가 배우는 데 쓰입니다.", "This is a practice question. An approval changes no resource; FDAI learns from the answer."] },
    };
    function opsApprovalKind(raw) {
      const ctx = (raw && raw.approval_context) || {};
      const mode = String((raw && raw.mode) || "").toLowerCase();
      if (raw && raw.action_type === "governance.retire-rule") return "rule";
      if (ctx.execution_authority === false) return "manual";
      // The Core takes the mode of such a request from the action catalog, not from this record.
      if (ctx.origin === "incident-action-launchpad") return "asked";
      if (mode === "enforce") return /^A drill:/.test(String(ctx.summary || "")) ? "drill" : "real";
      return mode === "shadow" ? "practice" : "unknown";
    }

    /** What the Core wrote about a request besides the change and its cost, as [Korean, English] pairs. */
    function opsApprovalNotes(context) {
      let rest = ` ${String((context && context.summary) || "").replace(/\s+/g, " ").trim()}`;
      const said = [];
      const take = (form, ko) => {
        const m = rest.match(form);
        if (!m) return;
        rest = rest.replace(m[0], " ");
        if (ko) said.push([ko(m), m[0].trim()]);
      };
      // The kind of the request says these already.
      take(/ Shadow mode:[^.]*\./);
      take(/ A drill: [^.]*\./);
      take(/ Changes one resource after your approval\./);
      // The change and its cost have a place of their own.
      take(/ Changes .+? from .+? to .+?\.(?= |$)/);
      take(/ Costs about \d+ USD (?:more|less) each month at list price\./);
      take(/ The monthly cost stays the same\./);
      take(/ The change of the cost is not known\./);
      take(/ Activates what the agents learned from closed cases\. It applies in shadow mode only: a person still approves each change of a real resource\./,
        () => "FDAI가 지난 처리에서 배운 기준을 적용합니다. 연습에만 쓰이고, 실제 리소스 변경은 계속 사람이 승인합니다.");
      take(/ Activates what the agents learned from settled forecasts: [^.]*\./, () => "결과가 확인된 예측에서 배운 기준을 적용합니다. 이런 예측에서 시작한 변경은 모두 사람이 결정합니다.");
      take(/ Activates what the agents learned from closed cases\./, () => "FDAI가 지난 처리에서 배운 기준을 적용합니다.");
      take(/ Runs (.+?) once\. Nothing can undo what a task did\./, (m) => `${m[1]} 작업을 한 번 실행합니다. 작업이 한 일은 되돌릴 수 없습니다.`);
      take(/ Changes ([^.]+)\./, (m) => `바뀌는 항목: ${m[1]}`);
      take(/ The dry run shows: (.+?) from (.+?) to (.+?)\.(?= |$)/, (m) => `미리 실행해 본 결과: ${opsChangeText(m[1], m[2], m[3])[0]}`);
      take(/ Nobody has seen the undo of this kind of change work yet\. Your approval accepts that, and this run is the test\./,
        () => "이런 변경을 되돌려 본 적이 아직 없습니다. 승인하면 이번 실행이 첫 시험이 됩니다.");
      take(/ FDAI asks again, because the resource or what depends on it changed after the last approval\./,
        () => "지난 승인 뒤에 리소스나 연결된 리소스가 바뀌어 다시 묻습니다.");
      take(/ FDAI asks again, because a freeze period began after the last approval\./, () => "지난 승인 뒤에 동결 기간이 시작되어 다시 묻습니다.");
      take(/ FDAI asks again, because the last approval came before this dry run\./, () => "지난 승인은 이번 사전 실행보다 먼저 한 것이라 다시 묻습니다.");
      take(/ In the measurements, this came before the problem: (.+?)\. That is a hint and no proof\./, (m) => `문제가 생기기 전에 측정값에서 먼저 보인 일: ${m[1]}. 단서일 뿐 증거는 아닙니다.`);
      take(/ FDAI fixed this on (.+?), and it came back\./, (m) => `${m[1]}에 고쳤지만 다시 생긴 문제입니다.`);
      take(/ FDAI fixed this (\d+) times, the last time on (.+?), and it came back\./, (m) => `${m[1]}번 고쳤지만 다시 생긴 문제입니다. 마지막으로 고친 때는 ${m[2]}입니다.`);
      take(/ With this rule, (\d+) of (\d+) earlier verdicts need no person in shadow mode and (\d+) are not proposed\./,
        (m) => `지난 판단 ${m[2]}건에 적용해 보면 ${m[1]}건은 연습에서 사람의 확인이 필요 없고 ${m[3]}건은 제안하지 않습니다.`);
      take(/ Another open question proposes the opposite\. Your approval withdraws that one\./, () => "반대로 제안하는 다른 질문이 열려 있습니다. 이 요청을 승인하면 그 질문은 사라집니다.");
      take(/ Nobody can undo this change, so (\d+) different people must approve\./, (m) => `되돌릴 수 없는 변경이라 서로 다른 ${m[1]}명이 승인해야 합니다.`);
      take(/ Nobody can undo this change\./, () => "되돌릴 수 없는 변경입니다.");
      // A sentence that is not known here is shown as it was written, never dropped.
      const left = rest.replace(/\s+/g, " ").trim();
      if (left) said.push([left, left]);
      return said;
    }

    /** When a running change stops, as [Korean, English], or null when nothing was recorded. */
    function opsStopText(raw) {
      const text = String((raw && typeof raw === "object" ? raw.summary : raw) || "").trim();
      if (!text) return null;
      const clauses = (s) => s
        .replace(/a high or critical anomaly on the resource/g, "리소스에 심각한 이상이 생김")
        .replace(/a serious anomaly on a dependent resource/g, "연결된 리소스에 심각한 이상이 생김")
        .replace(/a serious anomaly on the resource/g, "리소스에 심각한 이상이 생김")
        .replace(/(\d+) provider errors in a row/g, "Azure 오류가 $1번 이어짐")
        .replace(/no result after (\d+) seconds/g, "$1초 안에 결과가 없음")
        .replace(/\. Nothing measures: /g, ". 측정하지 않는 조건: ")
        .replace(/\b(error_rate_above|latency_p\w*|slo_burn\w*)\b/g, (code) => (code.startsWith("err") ? "오류율" : code.startsWith("lat") ? "응답 지연" : "서비스 목표 소진 속도"));
      const plain = (s) => s.replace(/\b(error_rate_above|latency_p\w*|slo_burn\w*)\b/g, (code) => (code.startsWith("err") ? "error rate" : code.startsWith("lat") ? "response time" : "service level burn rate"));
      const known = {
        "stops when health or service levels get worse": ["상태나 서비스 수준이 나빠지면 멈춤", "Stops when health or service levels get worse"],
        provider_api_error_streak: ["Azure 오류가 이어지면 멈춤", "Stops after repeated Azure errors"],
        dependent_resource_degraded: ["연결된 리소스가 나빠지면 멈춤", "Stops when a connected resource gets worse"],
        "observer pod fails readinessprobe or gateway rejects enrollment": ["관측기가 준비되지 않거나 게이트웨이가 등록을 거절하면 멈춤", "Stops when the observer is not ready or the gateway rejects it"],
      }[text.toLowerCase()];
      if (known || opsChatOrderText(text)) return known || opsChatOrderText(text);
      const back = text.match(/^FDAI stops and restores the resource after: (.+)$/);
      if (back) return [`멈추고 원래대로 되돌림: ${clauses(back[1])}`, `Stops and restores the resource after: ${plain(back[1])}`];
      const tell = text.match(/^FDAI stops and tells people after: (.+)\. It cannot restore the resource$/);
      if (tell) return [`멈추고 사람에게 알림(되돌리지 못함): ${clauses(tell[1])}`, `Stops and tells people, without restoring, after: ${plain(tell[1])}`];
      return [text, text];
    }

    /** How far a change reaches, as [Korean, English], or null when nobody measured it. */
    function opsImpactText(raw) {
      if (!raw || typeof raw !== "object") return null;
      const text = String(raw.summary || "").trim();
      const m = text.match(/^It affects (\d+) of at most (.+?) resources\. (.+)$/);
      if (m) {
        const deps = m[3].match(/^(more than )?(\d+) resources depend on it$/);
        const ko = deps ? `이 리소스를 쓰는 리소스 ${deps[2]}개${deps[1] ? " 이상" : ""}` : "이 리소스를 쓰는 다른 리소스 없음";
        return [`리소스 ${m[1]}개 · ${ko}`, `${m[1]} ${m[1] === "1" ? "resource" : "resources"} · ${m[3]}`];
      }
      if (/^One resource$/i.test(text)) return ["리소스 1개", "One resource"];
      if (raw.cluster) {
        const more = raw.supporting_resource_count;
        return Number.isFinite(more) ? [`클러스터 1개와 추가 리소스 ${more}개`, `1 cluster and ${more} more resources`] : ["클러스터 1개", "1 cluster"];
      }
      if (raw.scope === "resource") return raw.count == null ? ["리소스 단위 (개수 기록 없음)", "Single resources (count not recorded)"] : [`리소스 ${raw.count}개`, `${raw.count} ${Number(raw.count) === 1 ? "resource" : "resources"}`];
      if (raw.scope === "resource_group") return ["리소스 그룹 전체", "The whole resource group"];
      if (raw.scope === "subscription") return ["구독 전체", "The whole subscription"];
      return text && !/^Not known yet$/i.test(text) ? opsChatOrderText(text) || [text, text] : null;
    }
    // </fdai-ops-readable-text>

    // <fdai-ops-list-logic>
    /** A setting whose violation exposes data, identities or the network, as opposed to operations. */
    function isSecurityBaselineRule(ruleRef) {
      return new RegExp([
        "private-endpoint", "private-link", "private-cluster", "purge-protection", "managed-identity", "public-network",
        "public-access", "nsg", "firewall", "rbac", "role-assignment", "secret", "tls", "ssl", "https", "encryption",
        "tde-required", "key-vault", "shared-key", "local-auth", "anonymous", "password", "certificate", "rdp", "ssh",
        "ddos", "network-policy", "query-tool-access", "audit-enabled", "security",
      ].join("|")).test(String(ruleRef || "").toLowerCase());
    }

    /** Baseline version label. A live read has no stored version, so its placeholder id is not one. */
    function baselineVersionText(raw) {
      const id = String(raw || "").trim();
      return !id || /^(?:ontology-live|snapshot-7d-active)$/i.test(id) ? "미수집" : id.slice(0, 12);
    }

    /** The number of checks that passed. A source with violations only does not know it. */
    function baselineCompliantText(cov) {
      const n = cov?.compliant_count;
      return typeof n === "number" ? `통과한 검사 ${n.toLocaleString()}건` : "준수 미측정";
    }

    function baselineAbstainedText(cov) {
      const n = cov?.abstained_count;
      return typeof n === "number" ? `보류 ${n.toLocaleString()}건` : "보류 미측정";
    }

    /** One row per rule, with how its resources were judged. */
    function groupBaselinesByRule(rows) {
      const groups = new Map();
      rows.forEach((row) => {
        const key = String(row.rawRuleRef || row.ruleLabel || row.id).toLowerCase().replace(/^rule:/, "");
        if (!groups.has(key)) groups.set(key, []);
        groups.get(key).push(row);
      });
      const outcomeOf = (m) => m.outcome || (m.tone === "live" ? "compliant" : "violated");
      return Array.from(groups, ([key, members]) => {
        const count = (outcome) => members.filter((m) => outcomeOf(m) === outcome).length;
        const [violated, compliant] = [count("violated"), count("compliant")];
        const pending = members.length - violated - compliant;
        const first = members[0];
        const worst = members.find((m) => outcomeOf(m) === "violated") || members.find((m) => outcomeOf(m) !== "compliant") || first;
        const latest = members.reduce((a, b) => ((b.timeMs || 0) > (a.timeMs || 0) ? b : a), first);
        const split = `이탈 ${violated}건 · 일치 ${compliant}건 · 보류 ${pending}건`;
        const name = first.ruleLabel || first.humanTitle || key;
        return {
          ...first,
          id: `rule:${key}`,
          isRuleGroup: true,
          members,
          humanTitle: name,
          ruleLabel: name,
          resourceLeaf: `평가한 리소스 ${members.length}개`,
          rawResourceRef: "",
          tone: worst.tone,
          label: worst.label,
          countNum: violated,
          count: split,
          time: latest.time,
          timeMs: latest.timeMs || 0,
          before: `기준 규칙: ${name}\n기준 버전: ${first.ver}`,
          after: members.slice(0, 20).map((m) => `${m.resourceLeaf || m.id}: ${m.label}`).join("\n")
            + (members.length > 20 ? `\n외 ${members.length - 20}개` : ""),
          note: `'${name}' 기준으로 리소스 ${members.length}개를 평가했습니다 (${split}).`,
        };
      });
    }

    /** Order of two baseline rows for a table column, over the whole list and not one page. */
    function compareBaselineRows(a, b, sort) {
      const text = (r) => ({ id: `${r.ruleLabel || r.humanTitle || r.id} ${r.resourceLeaf || ""}`, status: r.label }[sort.key]);
      const number = (r) => ({ count: Number.isFinite(r.countNum) ? r.countNum : parseInt(String(r.count).replace(/\D+/g, ""), 10) || 0, time: r.timeMs || 0 }[sort.key]);
      const cmp = sort.key === "count" || sort.key === "time"
        ? number(a) - number(b) || String(a.time || "").localeCompare(String(b.time || ""))
        : String(text(a) || "").localeCompare(String(text(b) || ""), "ko");
      return sort.dir === "descending" ? -cmp : cmp;
    }

    /** Order of two risk rows for a table column. Risk and exposure go by urgency, not by label. */
    function compareVulnRiskRows(a, b, sort) {
      const rank = { sec: 0, sre: 1, human: 2, live: 3 };
      const exposure = { exposed: 0, internal: 1 };
      const at = (order, k) => (k in order ? order[k] : 9);
      const byText = (x, y) => String(x || "").localeCompare(String(y || ""), "ko");
      const cmp = {
        tier: () => at(rank, a.tone) - at(rank, b.tone) || byText(a.tierLabel, b.tierLabel),
        title: () => byText(a.humanTitle || a.title, b.humanTitle || b.title),
        exp: () => at(exposure, a.exposure) - at(exposure, b.exposure) || byText(a.expLabel, b.expLabel),
        conf: () => byText(a.confLabel, b.confLabel),
        time: () => (a.timeMs || 0) - (b.timeMs || 0) || byText(a.time, b.time),
      }[sort.key]?.() || 0;
      return sort.dir === "descending" ? -cmp : cmp;
    }

    /** Whether a scope filter names one of the row's subscriptions, scopes or resources. */
    function matchesOpsScope(wanted, values) {
      const want = String(wanted || "").trim().toLowerCase().replace(/^scope:/, "").replace(/\/+$/, "");
      if (!want) return true;
      const leafOf = (text) => text.split("/").filter(Boolean).pop() || "";
      return values.some((value) => {
        const have = String(value || "").trim().toLowerCase().replace(/^scope:/, "").replace(/\/+$/, "");
        return Boolean(have) && (have.includes(want) || (want.includes("/") && leafOf(want) === leafOf(have)));
      });
    }

    /** Filter choices that select at least one row: `[value, label]`, known values first. */
    function opsPresentFilterOptions(values, labels) {
      const present = Array.from(new Set(values.map((v) => String(v || "").trim()).filter(Boolean)));
      const known = Object.keys(labels);
      const rank = (v) => (known.includes(v) ? known.indexOf(v) : known.length);
      return present
        .sort((a, b) => rank(a) - rank(b) || a.localeCompare(b))
        .map((v) => [v, labels[v] || v]);
    }
    // </fdai-ops-list-logic>

    // <fdai-ops-incident-plan>
    /** Policy display name inside a stored incident title, or "" when the title only has an id. */
    function opsPolicyNameFromTitle(raw) {
      const m = String(raw || "").match(/^Azure Policy NonCompliant:\s*(.+?)(?:\s*\(\d+\s+resources?\))?\s*$/i);
      return m && !/^[0-9a-f]{8}-[0-9a-f-]{27}$/i.test(m[1]) ? m[1] : "";
    }

    /** A stored name that is a hash: no Azure resource can be found by it. */
    function isHashedResourceName(leaf) {
      return /^(?:scope-[0-9a-f]{6,}|[0-9a-f]{16,})$/i.test(String(leaf || "").trim());
    }

    /** Names of the changes that the executor can carry out on the resource of an incident. */
    const OPS_ACTION_NAMES = {
      "remediate.tag-add": ["태그 추가", "Add a tag"],
      "remediate.enable-purge-protection": ["영구 삭제 방지 켜기", "Turn on purge protection"],
      "remediate.enable-diagnostic-settings": ["진단 로그 켜기", "Turn on diagnostic logs"],
      "remediate.enable-zone-redundancy": ["가용성 영역 이중화 켜기", "Turn on zone redundancy"],
      "remediate.right-size-role": ["과도한 역할 권한 줄이기", "Reduce excessive role permissions"],
      "remediate.set-tls-policy": ["HTTPS와 TLS 보안 연결만 허용", "Allow only secure HTTPS and TLS connections"],
      "remediate.disable-public-access": ["공개 접근 끄기", "Turn off public access"],
      "remediate.enable-rbac": ["역할 기반 접근 켜기", "Turn on role-based access"],
      "remediate.enable-backup-protection": ["백업 보호 켜기", "Turn on backup protection"],
      "remediate.restrict-network-access": ["네트워크 접근 제한", "Restrict network access"],
      "remediate.enable-encryption": ["암호화 켜기", "Turn on encryption"],
      "remediate.enable-tde": ["데이터베이스 암호화 켜기", "Turn on database encryption"],
      "remediate.assign-identity": ["관리 ID 부여", "Assign a managed identity"],
      "ops.start-vm": ["가상 머신 시작", "Start a virtual machine"],
      "ops.restart-service": ["서비스 재시작", "Restart a service"],
      "ops.deallocate-vm": ["가상 머신 중지", "Deallocate a virtual machine"],
      "ops.scale-out": ["처리 용량 늘리기", "Scale out"],
      "ops.scale-in": ["처리 용량 줄이기", "Scale in"],
      "ops.failover-primary": ["예비 서버로 전환", "Fail over to the standby"],
      "remediate.add-waf-rule": ["WAF에 취약점 차단 규칙 추가", "Add firewall rules against a vulnerability"],
      "ops.rollback-container-app": ["이전 리비전으로 되돌리기", "Return to an earlier revision"],
      "ops.deploy-waf-gateway": ["WAF가 있는 Application Gateway 배포", "Deploy an application gateway with a firewall"],
      "remediate.enable-diagnostic-settings": ["진단 로그 켜기", "Turn on diagnostic logs"],
      "remediate.enable-zone-redundancy": ["가용성 영역 이중화 켜기", "Turn on zone redundancy"],
      "remediate.enable-purge-protection": ["영구 삭제 방지 켜기", "Turn on purge protection"],
      "remediate.right-size": ["사용량에 맞게 크기 조정", "Resize to fit the load"],
      "remediate.remove-orphan-resource": ["쓰지 않는 리소스 삭제", "Delete an unused resource"],
      "remediate.right-size-role": ["과도한 역할 권한 줄이기", "Reduce excessive role permissions"],
      "ops.upsert-network-rule": ["네트워크 규칙 추가 또는 변경", "Add or change a network rule"],
      "ops.delete-network-rule": ["네트워크 규칙 삭제", "Delete a network rule"],
    };

    /**
     * A plan with only read-only checks must not promise a fix or an automatic rollback. Lite has no
     * approval queue, so its plans also do not speak about approvals.
     */
    function opsPlanForEdition(plan, lite) {
      if (!lite && !plan.inspectOnly) return plan;
      const riskClass = String(plan.riskClass || "")
        .replace(/승인 (?:필수|권장)(?: · )?/g, "")
        .replace(/ · \)/g, ")")
        .replace(/\s*\(\s*\)/g, "")
        .trim();
      if (!plan.inspectOnly) return { ...plan, riskClass };
      return {
        ...plan,
        title: String(plan.title || "").replace(/권장 시정 조치 계획$/, "상태 확인"),
        riskClass: "조회 전용 점검",
        rollback: "해당 없음 (조회 명령만 제공)",
        stopCondition: "해당 없음 (조회 명령만 제공)",
        after: ["+ 변경 없음: 조회 결과로 현재 설정을 확인한 뒤 담당자가 직접 조치"],
      };
    }

    /** Guidance texts of an incident whose plan only has read-only checks. */
    function opsInspectOnlyTexts(cur, lite) {
      return {
        checklist: (cur.checklist || []).filter((c) => !/^권장 조치안/.test(c.label)),
        phases: (cur.phases || []).map((p) => (p.who === "CLI · Terraform 준비됨" ? { ...p, who: "조회 명령만 제공" } : p)),
        limitation: lite
          ? "Lite 관찰 전용 모드입니다. 이 장애에는 조치 명령이 없고 조회 명령만 제공합니다."
          : "이 장애에는 조치 명령이 없고 조회 명령만 제공합니다.",
        recommendedAction: "조회 명령으로 현재 설정을 확인하고 직접 조치한 뒤 '상태 다시 확인'으로 해소를 확인하세요.",
      };
    }

    /** Whether the link still names a listed incident that the current filters hide. */
    function isHiddenLinkedIncident(urlItem, all, shown) {
      const want = String(urlItem || "").trim();
      const names = (it) => [it.id, it.canonicalId, it.correlationId].some((v) => Boolean(v) && String(v) === want);
      return Boolean(want) && all.some(names) && !shown.some(names);
    }

    /**
     * How a closed incident ended: the sentence of the drawer, whether something checked the recovery, and
     * what is left to do. A closed state alone does not say that anyone approved, changed or checked anything.
     */
    const OPS_INCIDENT_ENDINGS = {
      provider: { verified: true, check: ["복구 확인", "Recovery confirmed"], by: "Azure",
        say: ["Azure에서 복구가 확인되어 종결되었습니다. FDAI가 실행한 조치 기록은 없습니다.", "Azure reported the recovery, so this incident is closed. No action by FDAI is recorded."],
        next: ["같은 장애가 반복되면 Azure 상태 기록에서 원인을 확인하세요.", "If the same incident comes back, look for the cause in the Azure health history."] },
      change: { verified: true, check: ["조치 효과 확인", "Effect of the change confirmed"], by: "운영 이력",
        say: ["적용한 조치의 효과가 확인되어 종결되었습니다.", "The applied change worked, so this incident is closed."],
        next: ["추가로 할 일이 없습니다.", "Nothing more to do."] },
      rule: { verified: true, check: ["규칙 재평가 통과", "Rule check passed again"], by: "운영 이력",
        say: ["규칙을 다시 평가한 결과 위반이 해소되어 종결되었습니다. 누가 어떻게 조치했는지는 기록되지 않았습니다.", "A new rule check found no violation, so this incident is closed. Who fixed it, and how, is not recorded."],
        next: ["추가로 할 일이 없습니다.", "Nothing more to do."] },
      person: { verified: false, check: ["담당자가 해결로 기록", "Marked as resolved by a person"], by: "운영자",
        say: ["담당자가 해결됨으로 기록해 종결되었습니다. 실제로 해결되었는지 확인한 기록은 없습니다.", "A person marked this incident as resolved. No check of the result is recorded."],
        next: ["'상태 다시 확인'으로 실제로 해결되었는지 확인하세요.", "Check the state again to confirm that it is really resolved."] },
      unknown: { verified: false, check: ["해결됨으로 기록", "Recorded as resolved"], by: "운영 이력",
        say: ["해결됨으로 기록되어 있습니다. 어떻게 해결되었는지는 기록되지 않았습니다.", "It is recorded as resolved. How it was resolved is not recorded."],
        next: ["'상태 다시 확인'으로 실제로 해결되었는지 확인하세요.", "Check the state again to confirm that it is really resolved."] },
    };

    /** Whether the present state comes from a person: their newest state record is later than the last incident event. */
    function opsStateSetByPerson(item) {
      const at = (v) => Date.parse(String(v || "")) || 0;
      const set = Math.max(0, ...(item.interventions || []).filter((iv) => iv && iv.target_status).map((iv) => at(iv.recorded_at)));
      return set > 0 && set >= Math.max(0, ...(item.history || []).map((h) => at(h?.created_at)));
    }

    /** Key of OPS_INCIDENT_ENDINGS for a closed incident, read from its last record only. */
    function opsIncidentEnding(item) {
      if (opsStateSetByPerson(item)) return "person";
      const last = (item.history || []).at(-1)?.entry || {};
      const how = String(last.title || "").match(/^Resolved: (.+)$/)?.[1] || "";
      if (last.resolved_by === "verified_change" || how === "a change worked") return "change";
      if (how === "the provider reports recovery") return "provider";
      return how || /^Compliance verified\b/.test(String(last.summary || "")) ? "rule" : "unknown";
    }

    /**
     * Steps of an incident. A step counts as done only when a record says so: `ending` is the key of
     * OPS_INCIDENT_ENDINGS, `byPerson` says that a person set the state, `approver` and `executor` are display names.
     */
    function opsIncidentPhases({ stage, lite, lead, tone, ending, linkedHil, byPerson, approver, executor }) {
      const step = (n, st, badge, tn, who) => ({ n, st, badge, tone: tn, who });
      const end = OPS_INCIDENT_ENDINGS[ending] || OPS_INCIDENT_ENDINGS.unknown;
      const none = "기록 없음";
      const verifier = "FDAI";
      const guide = "운영자 · CLI/Terraform";
      const recheck = "상태 다시 확인 · 자동 수집";
      const checked = (n) => (end.verified
        ? step(n, "done", end.check[0], "live", end.by)
        : step(n, "wait", "검증 기록 없음", "neutral", end.by));
      if (lite) {
        const [a, b, c] = ["1. 탐지·관측", "2. 조치 가이드", "3. 해소 재검증"];
        if (stage === "resolved") return [step(a, "done", "완료", "live", lead), ending === "change" ? step(b, "done", "적용 완료", "live", guide) : step(b, "wait", none, "neutral", guide), checked(c)];
        if (stage === "verifying") return [step(a, "done", "완료", "live", lead), step(b, "done", "적용 완료", "live", guide), step(c, "current", "효과 확인 중", "sre", recheck)];
        if (stage === "responding") return [step(a, "done", "완료", "live", lead), step(b, "current", "대응 진행 중", "sre", guide), step(c, "wait", "예정", "neutral", recheck)];
        if (stage === "review") return [step(a, "done", "규칙 확인", "live", lead), step(b, "current", "조치 검토", tone, "CLI · Terraform 준비됨"), step(c, "wait", "대기", "neutral", recheck)];
        return [step(a, "current", "조사 중", tone, lead), step(b, "wait", "준비 시", "neutral", guide), step(c, "wait", "예정", "neutral", recheck)];
      }
      const [a, b, c, d] = ["1. 조사", "2. 승인", "3. 대응", "4. 검증"];
      // A linked request proves that approval was asked for, not that it was given.
      const approval = step(b, "wait", linkedHil ? "요청됨" : none, "neutral", approver);
      const doer = byPerson ? "운영자" : executor;
      if (stage === "resolved") return [step(a, "done", "완료", "live", lead), approval, ending === "change" ? step(c, "done", "완료", "live", executor) : step(c, "wait", none, "neutral", executor), checked(d)];
      if (stage === "approval") return [step(a, "done", "수집됨", "live", lead), step(b, "current", "승인 대기", "human", approver), step(c, "wait", "대기", "neutral", executor), step(d, "wait", "예정", "neutral", verifier)];
      if (stage === "responding") return [step(a, "done", "수집됨", "live", lead), approval, step(c, "current", "조치 중", "sre", doer), step(d, "wait", "예정", "neutral", verifier)];
      if (stage === "verifying") return [step(a, "done", "수집됨", "live", lead), approval, step(c, "done", "완료", "live", doer), step(d, "current", "효과 확인 중", "sre", verifier)];
      if (stage === "review") return [step(a, "done", "규칙 확인", "live", lead), step("2. 조치·승인", "current", "조치 검토", tone, `권장안 준비 · ${approver}`), step(c, "wait", "대기", "neutral", executor), step(d, "wait", "예정", "neutral", verifier)];
      return [step(a, "current", "조사 중", tone, lead), step(b, "wait", "필요 시", "neutral", approver), step(c, "wait", "대기", "neutral", executor), step(d, "wait", "예정", "neutral", verifier)];
    }

    /** Checklist lines of a closed incident. */
    function opsClosedChecklist(ending, lead) {
      const end = OPS_INCIDENT_ENDINGS[ending] || OPS_INCIDENT_ENDINGS.unknown;
      return [
        { done: true, label: "장애 목록 반영 확인", owner: lead },
        { done: true, label: end.check[0], owner: end.by },
        ...(end.verified ? [] : [{ done: false, label: "해결 여부 재확인", owner: "운영자" }]),
      ];
    }
    // </fdai-ops-incident-plan>

    (() => {
      const catalog = {};
      [OPS_INCIDENT_STATE_TEXT, OPS_ALERT_KIND_TEXT, OPS_ALERT_SOURCE_TEXT].forEach((table) => {
        Object.values(table).forEach(([ko, en]) => { catalog[ko] = en; });
      });
      Object.values(OPS_INCIDENT_ENDINGS).forEach((end) => [end.check, end.say, end.next].forEach(([ko, en]) => { catalog[ko] = en; }));
      Object.assign(catalog, {
        "장애 요약": "Incident summary", "장애, 리소스 검색": "Search incident or resource",
        "키보드로 옮기기: j/k, ↑/↓, Enter": "Move with the keyboard: j/k, ↑/↓, Enter",
        "브리핑, JSONL 내보내기": "Briefing, JSONL export", "고른 장애 한꺼번에 처리": "Work on the chosen incidents together",
        "기록 없음": "No record", "검증 기록 없음": "No check recorded", "해결 여부 재확인": "Confirm that it is resolved", "조치한 뒤 문제가 사라졌는지 확인": "Check after the fix that the problem is gone", "문제가 사라졌는지 확인한 뒤 종결": "Close it once the problem is gone", "권장 조치안 준비": "Recommended fix prepared", "운영자": "Operator",
        "모두 선택": "Select all", "미해결 먼저": "Open first", "조치·승인": "Fix and approval", "해소 재검증": "Re-verify resolution", "권장안 준비": "Proposal ready",
        "긴급 (바로 대응)": "Critical (respond now)", "높음 (먼저 조사)": "High (investigate first)", "보통 (업무 시간에 처리)": "Medium (during working hours)", "낮음 (지켜보기)": "Low (keep an eye on it)",
        "해결 확인": "How it was resolved", "후속 조치": "Follow-up", "■ 3. 해결 확인 및 후속 조치": "■ 3. How It Was Resolved & Follow-Up",
      });
      const rules = [
        [/^해결 확인 \((\d+) \/ (\d+)\)$/, (_, a, b) => `How it was resolved (${a} / ${b})`],
        [/^(\S+) 현재 상태 확인$/, (_, name) => `Check the present state of ${name}`],
        [/^- 대상\((.+)\): 장애 발생 이력$/, (_, name) => `- Target (${name}): incident on record`],
        [/^\+ 기록된 상태: 해결됨$/, () => "+ Recorded state: Resolved"],
        [/^([^가-힣]+) 미준수$/, (_, name) => `${name} not met`],
        [/^([^가-힣]+) · 해결됨$/, (_, name) => `${name} · Resolved`],
      ];
      if (typeof window.fdaiV1I18n?.registerCatalog === "function") window.fdaiV1I18n.registerCatalog(catalog);
      else (window.__FDAI_I18N_DOMAIN_CATALOGS__ = window.__FDAI_I18N_DOMAIN_CATALOGS__ || []).push(catalog);
      if (typeof window.fdaiV1I18n?.registerRules === "function") window.fdaiV1I18n.registerRules(rules);
      else (window.__FDAI_I18N_DOMAIN_RULES__ = window.__FDAI_I18N_DOMAIN_RULES__ || []).push(rules);
    })();

/* @include: operations/scripts/17-detail-panels.js */
