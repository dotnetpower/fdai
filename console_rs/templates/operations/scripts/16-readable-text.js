    /* ---------------- READABLE NAMES FOR RULES, REASONS, STATES AND ALERTS ---------------- */
    // <fdai-ops-readable-text>
    /** `[ko, en]`. English is registered with the i18n engine below. */
    const OPS_RULE_TEXT = {
      "cache.zone-redundant": ["캐시 가용성 영역 이중화 기준", "Cache zone redundancy"],
      "compute.vm-scale-set.zone-redundancy": ["가상 머신 확장 집합(VMSS) 가용성 영역 이중화 기준", "VM scale set zone redundancy"],
      "compute.vm.environment-tag.required": ["가상 머신 필수 environment 태그 기준", "VM required environment tag"],
      "compute.vm.managed-identity.assigned": ["가상 머신 관리 ID 할당 기준", "VM managed identity"],
      "disk.snapshot-policy.required": ["디스크 스냅샷 정책 필수 기준", "Disk snapshot policy"],
      "kubernetes-cluster.diagnostic-settings-required": ["AKS 진단 설정 필수 기준", "AKS diagnostic settings"],
      "kubernetes-cluster.network-policy": ["AKS 네트워크 정책 기준", "AKS network policy"],
      "kubernetes-cluster.private-cluster": ["AKS 비공개 클러스터 구성 기준", "AKS private cluster"],
      "kubernetes-cluster.rbac-enabled": ["AKS RBAC 활성화 기준", "AKS RBAC enabled"],
      "kubernetes-node-pool.multi-zone": ["AKS 노드 풀 다중 영역 기준", "AKS node pool multi-zone"],
      "llm-endpoint.t2-proposer-unavailable": ["AI 모델 엔드포인트 가용성 기준", "AI model endpoint availability"],
      "managed-identity.role-assignment.no-privileged-subscription-scope": ["관리 ID 구독 단위 고권한 금지 기준", "No privileged subscription role for managed identities"],
      "managed-identity.role-assignment.no-wildcard-action": ["관리 ID 와일드카드 권한 금지 기준", "No wildcard actions for managed identities"],
      "network.nsg.no-inbound-any-rdp": ["NSG RDP 포트 전체 개방 금지 기준", "NSG: no RDP open to any source"],
      "network.nsg.no-inbound-any-ssh": ["NSG SSH 포트 전체 개방 금지 기준", "NSG: no SSH open to any source"],
      "network.nsg.no-internet-inbound-rdp": ["NSG 인터넷 RDP 접속 차단 기준", "NSG: no RDP from the internet"],
      "network.nsg.no-internet-inbound-ssh": ["NSG 인터넷 SSH 접속 차단 기준", "NSG: no SSH from the internet"],
      "network.vnet.ddos-plan.required": ["가상 네트워크 DDoS 보호 플랜 기준", "Virtual network DDoS plan"],
      "object-storage.cost-center-tag.required": ["스토리지 필수 비용부서(cost_center) 태그 기준", "Storage required cost_center tag"],
      "object-storage.diagnostic-settings-required": ["스토리지 진단 설정 필수 기준", "Storage diagnostic settings"],
      "object-storage.encryption-at-rest.required": ["스토리지 저장 데이터 암호화 기준", "Storage encryption at rest"],
      "object-storage.https-only.required": ["스토리지 HTTPS 전용 전송 기준", "Storage HTTPS-only transfer"],
      "object-storage.min-tls-version": ["스토리지 최소 TLS 버전 기준", "Storage minimum TLS version"],
      "object-storage.owner-tag.required": ["스토리지 필수 소유자(owner) 태그 기준", "Storage required owner tag"],
      "object-storage.private-endpoint.required": ["스토리지 프라이빗 엔드포인트 필수 기준", "Storage private endpoint"],
      "object-storage.public-access.deny": ["스토리지 공용 접근 차단 기준", "Storage public access denied"],
      "object-storage.shared-key-access.disabled": ["스토리지 공유 키 접근 차단 기준", "Storage shared key access disabled"],
      "object-storage.soft-delete-blob": ["스토리지 Blob 소프트 삭제 기준", "Storage blob soft delete"],
      "object-storage.versioning-enabled": ["스토리지 Blob 버전 관리 기준", "Storage blob versioning"],
      "ops.change-summary": ["운영 변경 요약 기준", "Operations change summary"],
      "postgresql-server.diagnostic-settings-required": ["PostgreSQL 진단 설정 필수 기준", "PostgreSQL diagnostic settings"],
      "postgresql-server.direct-query-tool-access": ["PostgreSQL 쿼리 도구 직접 접속 기준", "PostgreSQL direct query tool access"],
      "postgresql-server.encryption-at-rest": ["PostgreSQL 저장 데이터 암호화 기준", "PostgreSQL encryption at rest"],
      "postgresql-server.high-availability": ["PostgreSQL 고가용성(HA) 기준", "PostgreSQL high availability"],
      "postgresql-server.point-in-time-restore": ["PostgreSQL 특정 시점 복원 기준", "PostgreSQL point-in-time restore"],
      "postgresql-server.ssl-enforcement": ["PostgreSQL SSL 연결 강제 기준", "PostgreSQL SSL enforcement"],
      "resource-group.cost-center-tag.required": ["리소스 그룹 필수 비용부서(cost_center) 태그 기준", "Resource group required cost_center tag"],
      "resource-group.environment-tag.required": ["리소스 그룹 필수 environment 태그 기준", "Resource group required environment tag"],
      "resource-group.owner-tag.required": ["리소스 그룹 필수 소유자(owner) 태그 기준", "Resource group required owner tag"],
      "resource-group.role-assignment.owner-count-within-limit": ["리소스 그룹 소유자 수 제한 기준", "Resource group owner count limit"],
      "secret-store.diagnostic-settings-required": ["Key Vault 진단 설정 기준", "Key Vault diagnostic settings"],
      "secret-store.public-network-access.disabled": ["Key Vault 공용 네트워크 접근 차단 기준", "Key Vault public network access disabled"],
      "secret-store.purge-protection.enabled": ["Key Vault 영구 삭제 보호 기준", "Key Vault purge protection"],
      "secret-store.rbac-authorization.enabled": ["Key Vault RBAC 권한 부여 기준", "Key Vault RBAC authorization"],
      "secret-store.rotation-overdue": ["Key Vault 비밀 교체 주기 기준", "Key Vault secret rotation"],
      "secret-store.soft-delete.enabled": ["Key Vault 소프트 삭제 기준", "Key Vault soft delete"],
      "sql-database.audit-enabled": ["SQL 데이터베이스 감사 활성화 기준", "SQL database auditing"],
      "sql-database.diagnostic-settings-required": ["SQL 데이터베이스 진단 설정 필수 기준", "SQL database diagnostic settings"],
      "sql-database.geo-redundant-backup": ["SQL 데이터베이스 지역 중복 백업 기준", "SQL database geo-redundant backup"],
      "sql-database.tde-required": ["SQL 데이터베이스 투명한 데이터 암호화(TDE) 기준", "SQL database transparent data encryption"],
      "sql-database.zone-redundant": ["SQL 데이터베이스 영역 이중화 기준", "SQL database zone redundancy"],
      "subscription.role-assignment.no-guest-privileged": ["구독 게스트 고권한 금지 기준", "No privileged subscription role for guests"],
      "subscription.role-assignment.no-standing-privileged-access": ["구독 상시 고권한 금지 기준", "No standing privileged subscription access"],
    };
    const OPS_REASON_TEXT = {
      no_diagnostic_settings: ["진단 설정 없음", "No diagnostic settings"],
      no_private_endpoint: ["프라이빗 엔드포인트 없음", "No private endpoint"],
      https_only_disabled: ["HTTPS 전용 전송이 꺼져 있음", "HTTPS-only transfer is off"],
      public_access_enabled: ["공용 접근 허용됨", "Public access is allowed"],
      public_network_access_enabled: ["공용 네트워크 접근 허용됨", "Public network access is allowed"],
      shared_key_access_enabled: ["공유 키 접근 허용됨", "Shared key access is allowed"],
      purge_protection_disabled: ["영구 삭제 보호가 꺼져 있음", "Purge protection is off"],
      soft_delete_disabled: ["소프트 삭제가 꺼져 있음", "Soft delete is off"],
      blob_soft_delete_disabled: ["Blob 소프트 삭제가 꺼져 있음", "Blob soft delete is off"],
      blob_versioning_disabled: ["Blob 버전 관리가 꺼져 있음", "Blob versioning is off"],
      azure_rbac_disabled: ["Azure RBAC 권한 부여가 꺼져 있음", "Azure RBAC authorization is off"],
      rbac_authorization_disabled: ["RBAC 권한 부여가 꺼져 있음", "RBAC authorization is off"],
      ha_not_zone_redundant: ["영역 이중화 고가용성이 아님", "High availability is not zone-redundant"],
      cache_single_zone: ["단일 영역 캐시", "Cache is in a single zone"],
      single_zone_scale_set: ["단일 영역 확장 집합", "Scale set is in a single zone"],
      single_zone_node_pool: ["단일 영역 노드 풀", "Node pool is in a single zone"],
      sql_not_zone_redundant: ["영역 이중화가 아님", "Not zone-redundant"],
      geo_redundant_backup_disabled: ["지역 중복 백업이 꺼져 있음", "Geo-redundant backup is off"],
      backup_retention_below_min: ["백업 보존 기간이 최소 기준보다 짧음", "Backup retention is below the minimum"],
      encryption_at_rest_disabled: ["저장 데이터 암호화가 꺼져 있음", "Encryption at rest is off"],
      infrastructure_encryption_disabled: ["인프라 암호화가 꺼져 있음", "Infrastructure encryption is off"],
      tde_disabled: ["투명한 데이터 암호화(TDE)가 꺼져 있음", "Transparent data encryption is off"],
      ssl_enforcement_disabled: ["SSL 연결 강제가 꺼져 있음", "SSL enforcement is off"],
      audit_disabled: ["감사가 꺼져 있음", "Auditing is off"],
      api_server_public: ["API 서버가 공용으로 열려 있음", "API server is public"],
      no_network_policy: ["네트워크 정책 없음", "No network policy"],
      no_managed_identity: ["관리 ID 없음", "No managed identity"],
      no_snapshot_policy: ["스냅샷 정책 없음", "No snapshot policy"],
      no_ddos_plan: ["DDoS 보호 플랜 없음", "No DDoS protection plan"],
      inbound_rdp_any: ["모든 출발지에 RDP 포트가 열려 있음", "RDP is open to any source"],
      inbound_ssh_any: ["모든 출발지에 SSH 포트가 열려 있음", "SSH is open to any source"],
      inbound_rdp_internet: ["인터넷에 RDP 포트가 열려 있음", "RDP is open to the internet"],
      inbound_ssh_internet: ["인터넷에 SSH 포트가 열려 있음", "SSH is open to the internet"],
      secret_age_over_threshold: ["비밀 교체 주기를 넘김", "Secret is past its rotation period"],
      standing_privileged_subscription_access: ["구독에 상시 고권한이 있음", "Standing privileged subscription access"],
      guest_principal_privileged_at_subscription_scope: ["게스트가 구독 고권한을 가짐", "A guest has a privileged subscription role"],
      resource_group_owner_count_exceeds_limit: ["소유자 수가 제한을 넘김", "Owner count exceeds the limit"],
      workload_identity_role_grants_wildcard_action: ["관리 ID에 와일드카드 권한이 있음", "The managed identity has wildcard actions"],
      workload_identity_privileged_at_subscription_scope: ["관리 ID가 구독 고권한을 가짐", "The managed identity is privileged at subscription scope"],
    };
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

    const opsKo = (table, key) => (Object.prototype.hasOwnProperty.call(table, key) ? table[key][0] : "");

    /** Name of a catalog rule, or "" when the id is not a known rule. */
    function opsRuleNameKo(raw) {
      const id = String(raw || "").trim().toLowerCase().replace(/^(?:rule:|analyzer:)/, "");
      return opsKo(OPS_RULE_TEXT, id);
    }

    /** What the check found, or "" when the stored code is unknown. */
    function opsReasonKo(raw) {
      const code = String(raw || "").trim();
      const tag = code.match(/^missing_required_tag:\s*(.+)$/i);
      if (tag) return `필수 태그 ${tag[1]} 없음`;
      const tls = code.match(/^min_tls_below:\s*(.+)$/i);
      if (tls) return `최소 TLS 버전이 ${tls[1]}보다 낮음`;
      return opsKo(OPS_REASON_TEXT, code.toLowerCase());
    }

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
      return name ? `${name} 미준수${leaf}` : "";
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

    /** `compliant_count` counts resources for the finding-based source and passed checks otherwise. */
    function baselineCompliantText(cov) {
      const n = Number(cov?.compliant_count);
      if (!Number.isFinite(n)) return "준수 미측정";
      return cov.source_basis === "ontology_finding_and_7d_config_drift"
        ? `이탈 없는 리소스 ${n.toLocaleString()}개`
        : `통과한 검사 ${n.toLocaleString()}건`;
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
      const text = (r) => ({ id: `${r.ruleLabel || r.humanTitle || r.id} ${r.resourceLeaf || ""}`, ver: r.ver, status: r.label }[sort.key]);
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
    /** Headline of a breached policy: "... 준수 미준수" would say both. */
    function opsUnmetPolicyKo(name) {
      return `${String(name || "").replace(/\s*준수$/, "")} 미준수`;
    }

    /** Policy display name inside a stored incident title, or "" when the title only has an id. */
    function opsPolicyNameFromTitle(raw) {
      const m = String(raw || "").match(/^Azure Policy NonCompliant:\s*(.+?)(?:\s*\(\d+\s+resources?\))?\s*$/i);
      return m && !/^[0-9a-f]{8}-[0-9a-f-]{27}$/i.test(m[1]) ? m[1] : "";
    }

    /** A stored name that is a hash: no Azure resource can be found by it. */
    function isHashedResourceName(leaf) {
      return /^(?:scope-[0-9a-f]{6,}|[0-9a-f]{16,})$/i.test(String(leaf || "").trim());
    }

    /**
     * Lite has no approval queue and never changes a resource. A plan with only read-only checks
     * must not promise a fix or an automatic rollback there.
     */
    function opsPlanForLite(plan) {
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
    function opsInspectOnlyTexts(cur) {
      return {
        checklist: (cur.checklist || []).filter((c) => !/^권장 조치안/.test(c.label)),
        phases: (cur.phases || []).map((p) => (p.who === "CLI · Terraform 준비됨" ? { ...p, who: "조회 명령만 제공" } : p)),
        limitation: "Lite 관찰 전용 모드입니다. 이 장애에는 조치 명령이 없고 조회 명령만 제공합니다.",
        recommendedAction: "조회 명령으로 현재 설정을 확인하고 직접 조치한 뒤 '상태 재검증'으로 해소를 확인하세요.",
      };
    }

    /** Whether the link still names a listed incident that the current filters hide. */
    function isHiddenLinkedIncident(urlItem, all, shown) {
      const want = String(urlItem || "").trim();
      const names = (it) => [it.id, it.canonicalId, it.correlationId].some((v) => Boolean(v) && String(v) === want);
      return Boolean(want) && all.some(names) && !shown.some(names);
    }
    // </fdai-ops-incident-plan>

    (() => {
      const catalog = {};
      [OPS_RULE_TEXT, OPS_REASON_TEXT, OPS_INCIDENT_STATE_TEXT, OPS_ALERT_KIND_TEXT, OPS_ALERT_SOURCE_TEXT].forEach((table) => {
        Object.values(table).forEach(([ko, en]) => { catalog[ko] = en; });
      });
      Object.values(OPS_RULE_TEXT).forEach(([ko, en]) => { catalog[`${ko} 미준수`] = `${en} not met`; });
      const rules = [
        [/^필수 태그 (.+) 없음$/, (_, tag) => `Required tag ${tag} is missing`],
        [/^최소 TLS 버전이 (.+)보다 낮음$/, (_, ver) => `Minimum TLS version is below ${ver}`],
        [/^([^가-힣]+) 미준수$/, (_, name) => `${name} not met`],
        [/^([^가-힣]+) · 해결됨$/, (_, name) => `${name} · Resolved`],
      ];
      if (typeof window.fdaiV1I18n?.registerCatalog === "function") window.fdaiV1I18n.registerCatalog(catalog);
      else (window.__FDAI_I18N_DOMAIN_CATALOGS__ = window.__FDAI_I18N_DOMAIN_CATALOGS__ || []).push(catalog);
      if (typeof window.fdaiV1I18n?.registerRules === "function") window.fdaiV1I18n.registerRules(rules);
      else (window.__FDAI_I18N_DOMAIN_RULES__ = window.__FDAI_I18N_DOMAIN_RULES__ || []).push(rules);
    })();
