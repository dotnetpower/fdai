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
      log_error_burst: ["로그 오류 급증", "Log error burst"],
      activity_threat_hit: ["의심 활동 로그", "Suspicious activity"],
      k8s_workload_anomaly: ["AKS 워크로드 이상", "AKS workload anomaly"],
      hot_calibration_drift: ["판정 보정 이탈", "Calibration drift"],
      forseti_opa_violation: ["정책 위반", "Policy violation"],
      cost_anomaly_spike: ["비용 급증", "Cost spike"],
      backup_job_failure: ["백업 작업 실패", "Backup job failure"],
      resource_health_outage: ["Azure 리소스 장애", "Azure resource outage"],
      defender_security_alert: ["Defender 보안 경고", "Defender security alert"],
      defender_security_signal: ["Defender 보안 신호", "Defender security signal"],
      honeytoken_touched: ["미끼 자격 증명 사용", "Decoy credential used"],
      attack_stage_chain: ["공격 단계 연속 실행", "Attack stage chain"],
      agent_agent_health: ["에이전트 상태 이상", "Agent problem"],
      agent_verdict: ["에이전트 판단 요청", "Agent asks for a decision"],
      agent_issue: ["에이전트가 보고한 문제", "Problem reported by an agent"],
      cloud_security_posture_drift: ["보안 설정 이탈", "Security setting drift"],
      defender_cve_confirmed: ["확인된 취약점", "Confirmed vulnerability"],
      service_health_planned_maintenance: ["Azure 예정 점검", "Azure planned maintenance"],
      service_health_advisory: ["Azure 서비스 권고", "Azure service advisory"],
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
        [/^Azure Service Health Active Outage:\s*(.+)$/i, (m) => `Azure 서비스 장애: ${m[1]}`],
        [/^Daily Azure Cost Spike \(([\d.]+)x 7d baseline\)$/i, (m) => `일일 Azure 비용 급증 (7일 평균의 ${m[1]}배)`],
        [/^Recovery Vault Backup Jobs Failed \((\d+)\)$/i, (m) => `백업 작업 실패 ${m[1]}건`],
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
        return /^[0-9a-f-]{36}$/i.test(name.split(/\s/)[0]) ? "" : `${name} 미준수`;
      }
      const rule = s.replace(/^Policy violation:\s*/i, "").match(/^([a-z0-9-]+(?:\.[a-z0-9-]+)+)(?=$|[\s:(])/i);
      const name = rule ? opsRuleNameKo(rule[1]) : "";
      return name ? `${opsUnmetPolicyKo(name)}${leaf}` : "";
    }
    /** The reason that a person wrote for an approval request, or "" when an agent made the request. */
    function opsPersonReason(context) {
      return context && context.origin === "incident-action-launchpad" ? String(context.reason || "").trim() : "";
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
      const part = note.match(/^(\d+) of (\d+) people approved/);
      if (part) return [`${part[2]}명 중 ${part[1]}명이 승인했습니다. 다른 사람의 승인이 더 필요합니다.`, note];
      return note === "This decision is not known." ? ["기록된 결정을 알 수 없어 다시 결정해야 합니다.", "The recorded decision is not known. Decide again."] : [note, note];
    }
    /** Why a decision was not stored, as [Korean, English]. */
    function opsDecisionRefused(status, code) {
      if (code === "own_request") return ["본인이 요청한 변경은 직접 승인할 수 없습니다. 다른 승인자에게 부탁하세요.", "You cannot approve a change that you asked for. Ask another approver."];
      if (status === 401) return ["로그인이 끝나 결정을 기록하지 못했습니다. 다시 로그인한 뒤 시도하세요.", "The decision was not recorded, because you are signed out. Sign in and try again."];
      if (status === 403) return ["승인자 역할이 없어 결정을 기록하지 못했습니다. 승인자나 소유자에게 부탁하세요.", "The decision was not recorded, because you do not have the Approver role. Ask an approver or an owner."];
      if (status === 409) return ["이 요청에는 이미 다른 결정이 기록되어 있습니다. 화면을 새로 고쳐 확인하세요.", "Another decision is already recorded for this request. Refresh the page to see it."];
      if (status === 429) return ["요청이 많아 결정을 기록하지 못했습니다. 잠시 뒤에 다시 시도하세요.", "The decision was not recorded, because there are too many requests. Try again in a moment."];
      return ["운영 제어 서비스에 연결하지 못해 결정이 기록되지 않았습니다. 서비스를 연결한 뒤 다시 시도하세요.", "The decision was not recorded, because the operator service cannot be reached. Connect it and try again."];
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
        [/^(\d+) configuration changes within one hour$/, (m) => `한 시간 안에 설정이 ${m[1]}번 바뀌었습니다.`],
        [/^(\d+) security events within one hour for (.+)$/, (m) => `${m[2]}에서 한 시간 안에 보안 이벤트가 ${m[1]}건 생겼습니다.`],
      ];
      const hit = known.map(([form, ko]) => [reason.match(form), ko]).find(([m]) => m);
      const parts = [];
      const summary = String((context && context.summary) || "");
      const change = summary.match(/ Changes (.+?) from (.+?) to (.+?)\.(?= |$)/);
      if (change) {
        const subject = change[1] === "instance count" ? "인스턴스 수" : change[1];
        const from = change[2] === "nothing" ? "없음" : change[2];
        parts.push([`${subject}: ${from} → ${change[3]}`, `${change[1]}: ${change[2]} → ${change[3]}`]);
      }
      const cost = summary.match(/ Costs about (\d+) USD (more|less) each month at list price\./);
      if (cost) {
        parts.push([`정가 기준 월 약 ${cost[1]} USD ${cost[2] === "more" ? "증가" : "감소"}`, `about ${cost[1]} USD ${cost[2]} each month at list price`]);
      } else if (summary.includes(" The monthly cost stays the same.")) {
        parts.push(["월 비용은 그대로", "the monthly cost stays the same"]);
      } else if (summary.includes(" The change of the cost is not known.")) {
        parts.push(["비용 변화는 알 수 없음", "the change of the cost is not known"]);
      }
      return {
        reason: reason ? [hit ? hit[1](hit[0]) : reason, reason] : null,
        effect: parts.length ? [parts.map((p) => p[0]).join(" · "), parts.map((p) => p[1]).join(" · ")] : null,
      };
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
      "remediate.set-tls-policy": ["HTTPS와 TLS 보안 연결만 허용", "Allow only secure HTTPS and TLS connections"],
      "remediate.disable-public-access": ["공개 접근 끄기", "Turn off public access"],
      "remediate.enable-rbac": ["역할 기반 접근 켜기", "Turn on role-based access"],
      "remediate.enable-backup-protection": ["백업 보호 켜기", "Turn on backup protection"],
      "remediate.restrict-network-access": ["네트워크 접근 제한", "Restrict network access"],
      "remediate.enable-encryption": ["전송 암호화 켜기", "Turn on encryption in transit"],
      "remediate.enable-tde": ["데이터베이스 암호화 켜기", "Turn on database encryption"],
      "remediate.assign-identity": ["관리 ID 부여", "Assign a managed identity"],
      "ops.start-vm": ["가상 머신 시작", "Start the virtual machine"],
      "ops.restart-service": ["서비스 재시작", "Restart the service"],
      "ops.deallocate-vm": ["가상 머신 중지", "Deallocate the virtual machine"],
      "ops.scale-out": ["처리 용량 늘리기", "Scale out"],
      "ops.scale-in": ["처리 용량 줄이기", "Scale in"],
      "ops.failover-primary": ["예비 서버로 전환", "Fail over to the standby"],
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
      const verifier = "효과 검증기 · 운영 이력";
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
        "기록 없음": "No record", "검증 기록 없음": "No check recorded", "해결 여부 재확인": "Confirm that it is resolved", "운영자": "Operator",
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
