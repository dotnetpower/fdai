  (function () {
    "use strict";

    /* ── 0. Hoisted Cross-Module Domain State (Zero-TDZ Guarantee) ────────── */
    const panelStates = new Map();
    const panelSources = new Map();
    const govPanelProbeSeq = new Map();
    const neutralizedLivePanels = new Set();
    let governanceSelectionSeq = 0;
    let applyingGovernanceUrlState = false;
    let lastPulseSigHandled = "";
    let govPulseReceivedAt = 0;
    let bgPrehydrateStarted = false;

    const RULES_PAGE_SIZE = 20;
    let rulesLiveOffset = 0;
    let rulesLiveFilteredTotal = 0;
    let rulesHasMore = false;
    let rulesInfLoading = false;
    let rulesReqSeq = 0;
    const ruleDetailCache = new Map();
    const loadedLiveFrameworks = new Set();
    let governanceDataEpoch = 0;
    const pendingLiveFrameworks = new Map();

    let secPostureCache = null;
    let secCvePageCache = null;
    let secUnknownCache = null;
    let secCveOffset = 0;
    let secCveReqSeq = 0;
    const SEC_CVE_LIMIT_OPTIONS = [25, 50, 100];
    const SEC_CVE_DEFAULT_LIMIT = 50;
    let secCveLimit = (() => {
      try {
        const saved = Number(localStorage.getItem("fdai.gov.secCveLimit") || "");
        return SEC_CVE_LIMIT_OPTIONS.includes(saved) ? saved : SEC_CVE_DEFAULT_LIMIT;
      } catch (_e) {
        return SEC_CVE_DEFAULT_LIMIT;
      }
    })();
    let pendingSecPostureReq = null;

    let liveOntologyItems = [];
    let liveOntologyTotalRes = null;
    let liveOntologyLinkCnt = null;
    let liveOntologyGraphData = null;
    let liveLineagePayload = null;
    let liveLineageActiveTab = "transform";
    let liveLineageSelectedId = "__all__";
    let liveLineageTargetDetail = null;
    let liveKgZoom = 1;
    let liveKgSelectedId = null;
    let liveOntologySelectedNodeId = null;
    let liveSchemaCenterId = "Resource";
    const liveSchemaHistory = [];
    let lastOntoSchemaSig = "";

    const linGraphState = {
      mode: "full",
      cache: new Map(),
      data: null,
      nodes: [],
      edges: [],
      outAdj: [],
      inAdj: [],
      childrenByParent: new Map(),
      types: [],
      edgeKinds: [],
      camX: 0.5,
      camY: 0.5,
      zoom: 1.0,
      animRaf: 0,
      selectedIdx: -1,
      hoveredIdx: -1,
      highlightNodes: new Set(),
      highlightEdges: new Set(),
      searchMatches: new Set(),
      showAncestors: true,
      showDescendants: true,
      backend: "uninitialized",
      gl: null,
      glNodeProg: null,
      glEdgeProg: null,
      glNodeBuf: null,
      glEdgeBuf: null,
      ctx2d: null,
      rafPending: false,
      dragging: false,
      dragMoved: false,
      dragStartX: 0,
      dragStartY: 0,
      dragCamX: 0.5,
      dragCamY: 0.5,
      dragW: 960,
      dragH: 580,
      layoutCacheKey: "",
      layoutCardIndices: [],
      lastRenderMs: 0,
      wheelToastTimer: 0,
      wired: false,
      reqSeq: 0
    };

    let archLastContainers = [];
    let blastTargetSeq = 0;
    let ontoSearchSeq = 0;
    let linTargetSeq = 0;
    let docCausalSeq = 0;
    let docUploadSeq = 0;
    let govShieldLiveCache = null;
    let govShieldLiveInflight = false;
    let polishingGovShield = false;

    let activeDocStatusFilter = "all";
    let docEditorState = {
      open: false,
      docId: null,
      forkedFrom: null,
      mdMode: false,
      blocks: [],
      slashIdx: -1,
      slashQuery: "",
      slashSelected: 0,
      dragSrcIdx: -1
    };
    let docUploadAnalysis = null;
    let docUploadTargetId = null;
    const DOC_BLOCK_TYPES = [
      { key: "heading1", label: "제목 1 (H1)", hint: "/h1" },
      { key: "heading2", label: "제목 2 (H2)", hint: "/h2" },
      { key: "heading3", label: "제목 3 (H3)", hint: "/h3" },
      { key: "paragraph", label: "본문 문단", hint: "/p" },
      { key: "bullet", label: "글머리 목록", hint: "/list" },
      { key: "todo", label: "체크리스트", hint: "/todo" },
      { key: "callout", label: "콜아웃 메모", hint: "/callout" },
      { key: "code", label: "코드 (YAML/Rego)", hint: "/code" },
      { key: "causal_rule", label: "인과 규칙 (A → B)", hint: "/causal" },
      { key: "divider", label: "구분선", hint: "/hr" }
    ];

    function escapeHtml(value) {
      return String(value == null ? "" : value)
        .replace(/&/g, "&amp;")
        .replace(/</g, "&lt;")
        .replace(/>/g, "&gt;")
        .replace(/"/g, "&quot;")
        .replace(/'/g, "&#39;");
    }

    function safeAssetPath(value) {
      const s = String(value || "");
      return /^\/azure-icons\/[a-z0-9-]+\.svg$/.test(s) ? s : "/azure-icons/resource-groups.svg";
    }

    function deepClone(obj) {
      return JSON.parse(JSON.stringify(obj));
    }

    function clearEl(node) {
      if (!node) return;
      while (node.firstChild) node.removeChild(node.firstChild);
    }

    function mkEl(tag, attrs, text) {
      const node = document.createElement(tag);
      if (attrs && typeof attrs === "object") {
        Object.keys(attrs).forEach((k) => {
          const v = attrs[k];
          if (v == null || v === false) return;
          if (k === "className") node.className = String(v);
          else if (k === "style") node.setAttribute("style", String(v));
          else if (k === "hidden") node.hidden = Boolean(v);
          else node.setAttribute(k, String(v));
        });
      }
      if (text != null) node.textContent = String(text);
      return node;
    }

    function mkSvgEl(tag, attrs, text) {
      const node = document.createElementNS("http://www.w3.org/2000/svg", tag);
      if (attrs && typeof attrs === "object") {
        Object.keys(attrs).forEach((k) => {
          const v = attrs[k];
          if (v == null) return;
          node.setAttribute(k, String(v));
        });
      }
      if (text != null) node.textContent = String(text);
      return node;
    }

    function setBadgeEl(badgeEl, tone, label, withDot) {
      if (!badgeEl) return;
      badgeEl.className = `cs-badge tone-${tone || "neutral"}`;
      clearEl(badgeEl);
      if (withDot !== false) {
        badgeEl.appendChild(mkEl("span", { className: "cs-dot" }));
      }
      badgeEl.appendChild(document.createTextNode(String(label || "")));
    }

    /* ── Humanize & Selection / Deep-Link Helpers (bridging fdaiV1Humanize & fdaiV1Selection) ── */
    const EXTRA_RESOURCE_TYPE_KO = {
      "resource-group": "리소스 그룹",
      "subscription": "Azure 구독",
      "azure-resource": "Azure 리소스",
      "azure.resource": "Azure 리소스",
      "resourcetype": "리소스 유형",
      "current resourcetype": "전체 리소스",
      "current-resourcetype": "전체 리소스",
      "current_resourcetype": "전체 리소스",
      "current.resourcetype": "전체 리소스",
      "-current--resourcetype--": "전체 리소스",
      "all-resources": "전체 리소스",
      "azure.subscription-graph": "전체 리소스",
      "azure.subscription": "Azure 구독",
      "subscriptions": "Azure 구독",
      "frameworkcontrol": "프레임워크 통제",
      "actiontype": "자동화 조치 유형",
      "benchmarkvalidation": "벤치마크 검증",
      "diagnosticmechanism": "진단 메커니즘",
      "policyartifact": "정책 아티팩트",
      "ruleobjectivebinding": "규칙-목표 연결",
      "controlobjective": "통제 목표",
      "authorization.role-assignment": "역할 할당 (RBAC)",
      "authorization.roleassignments": "역할 할당 (RBAC)",
      "microsoft.authorization/roleassignments": "역할 할당 (RBAC)",
      "role-assignment": "역할 할당 (RBAC)",
      "role-assignments": "역할 할당 (RBAC)",
      "role_assignment": "역할 할당 (RBAC)",
      "role_assignments": "역할 할당 (RBAC)",
      "role assignment": "역할 할당 (RBAC)",
      "role assignments": "역할 할당 (RBAC)",
      "roleassignment": "역할 할당 (RBAC)",
      "roleassignments": "역할 할당 (RBAC)",
      "outboundtraffic": "아웃바운드 트래픽",
      "outbound-traffic": "아웃바운드 트래픽",
      "outbound_traffic": "아웃바운드 트래픽",
      "outbound traffic": "아웃바운드 트래픽",
      "network.outboundtraffic": "아웃바운드 트래픽",
      "licenses": "라이선스", "license": "라이선스", "azure.licenses": "라이선스",
      "private dns zone link": "프라이빗 DNS 영역 링크", "private-dns-zone-link": "프라이빗 DNS 영역 링크", "privatednszonelink": "프라이빗 DNS 영역 링크",
      "private dns zone group": "프라이빗 DNS 영역 그룹", "private-dns-zone-group": "프라이빗 DNS 영역 그룹", "privatednszonegroup": "프라이빗 DNS 영역 그룹",
      "private dns zone": "프라이빗 DNS 영역", "private-dns-zone": "프라이빗 DNS 영역", "privatednszone": "프라이빗 DNS 영역",
      "interface": "네트워크 인터페이스 (NIC)", "network interface": "네트워크 인터페이스 (NIC)", "network-interface": "네트워크 인터페이스 (NIC)",
      "data collection rule": "데이터 수집 규칙 (DCR)", "data-collection-rule": "데이터 수집 규칙 (DCR)", "datacollectionrule": "데이터 수집 규칙 (DCR)",
      "object storage": "스토리지 계정", "object-storage": "스토리지 계정", "objectstorage": "스토리지 계정",
      "event hub": "이벤트 허브", "event-hub": "이벤트 허브", "eventhub": "이벤트 허브",
      "application insights": "애플리케이션 인사이트", "application-insights": "애플리케이션 인사이트", "applicationinsights": "애플리케이션 인사이트",
      "communication service": "커뮤니케이션 서비스", "communication-service": "커뮤니케이션 서비스", "communicationservice": "커뮤니케이션 서비스",
      "container registry": "컨테이너 레지스트리 (ACR)", "container-registry": "컨테이너 레지스트리 (ACR)", "containerregistry": "컨테이너 레지스트리 (ACR)",
      "email domain": "이메일 도메인", "email-domain": "이메일 도메인", "emaildomain": "이메일 도메인",
      "email service": "이메일 서비스", "email-service": "이메일 서비스", "emailservice": "이메일 서비스",
      "nat gateway": "NAT 게이트웨이", "nat-gateway": "NAT 게이트웨이", "natgateway": "NAT 게이트웨이",
      "postgresql server": "PostgreSQL 서버", "postgresql-server": "PostgreSQL 서버", "postgres-server": "PostgreSQL 서버",
      "static web app": "정적 웹 앱", "static-web-app": "정적 웹 앱", "staticwebapp": "정적 웹 앱",
      "billing.licenses": "라이선스", "licenses": "라이선스", "azure.hybridcompute.licenses": "하이브리드 라이선스", "accounts": "계정", "account": "계정", "azure.accounts": "계정", "azure.maps.accounts": "Azure Maps 계정",
      "frontdoors": "Azure Front Door", "azure.network.frontdoors": "Azure Front Door", "frontdoorwebapplicationfirewallpolicies": "Front Door WAF 정책", "azure.network.frontdoorwebapplicationfirewallpolicies": "Front Door WAF 정책", "networkinterfaces": "네트워크 인터페이스 (NIC)", "azure.network.networkinterfaces": "네트워크 인터페이스 (NIC)",
      "vaults": "복구 서비스 자격 증명 모음", "recoveryservices": "복구 서비스 자격 증명 모음", "azure.recoveryservices.vaults": "복구 서비스 자격 증명 모음", "outboundtraffic": "아웃바운드 트래픽", "azure.datafactory.data.factories.outboundtraffic": "Data Factory 아웃바운드 트래픽", "azure.subscription-graph": "Azure 구독 그래프", "azure.resource": "전체 Azure 리소스",
      "storageaccounts": "스토리지 계정",
      "storage-accounts": "스토리지 계정",
      "storage accounts": "스토리지 계정",
      "secret-store": "키 볼트 (Key Vault)",
      "secret_store": "키 볼트 (Key Vault)",
      "secretstore": "키 볼트 (Key Vault)",
      "anomaly-alert-rule": "이상 탐지 알림 규칙",
      "api-gateway": "API 게이트웨이",
      "cache": "캐시 서비스",
      "disk": "관리 디스크",
      "compute.vm": "가상 머신 (VM)",
      "compute.vm-scale-set": "가상 머신 확장 집합 (VMSS)",
      "compute.virtual-machine": "가상 머신 (VM)",
      "compute.container-app": "컨테이너 앱",
      "compute.container-app-job": "컨테이너 앱 작업",
      "compute.kubernetes-cluster": "AKS 쿠버네티스 클러스터",
      "kubernetes-cluster": "AKS 쿠버네티스 클러스터",
      "kubernetes-node-pool": "AKS 노드 풀",
      "llm-endpoint": "AI 모델 엔드포인트",
      "managed-identity": "관리 ID",
      "network.nsg": "네트워크 보안 그룹 (NSG)",
      "network.load-balancer": "로드 밸런서",
      "network.virtual-network": "가상 네트워크 (VNet)",
      "network.private-endpoint": "비공개 엔드포인트 (PE)",
      "network.public-ip": "공용 IP 주소",
      "network.application-gateway": "애플리케이션 게이트웨이",
      "network.firewall": "Azure 방화벽",
      "network.subnet": "서브넷 (Subnet)",
      "subnet": "서브넷 (Subnet)",
      "log workspace": "로그 분석 (Log Analytics)",
      "log-workspace": "로그 분석 (Log Analytics)",
      "log analytics workspace": "로그 분석 (Log Analytics)",
      "microsoft.operationalinsights/workspaces": "로그 분석 (Log Analytics)",
      "security.key-vault": "키 볼트 (Key Vault)",
      "storage.account": "스토리지 계정",
      "database.postgresql": "PostgreSQL 데이터베이스",
      "fdai.scope-draft.v1": "관리 범위 초안"
    };
    const RULE_KEY_KO = {
      "cache.zone-redundant": "캐시 가용 영역 중복",
      "compute.vm-scale-set.zone-redundancy": "VMSS 가용 영역 중복",
      "compute.vm.environment-tag.required": "VM 환경 태그 필수",
      "compute.vm.managed-identity.assigned": "VM 관리 ID 할당",
      "disk.snapshot-policy.required": "디스크 스냅샷 필수 정책 검증",
      "kubernetes-cluster.diagnostic-settings-required": "AKS 진단 설정 필수",
      "kubernetes-cluster.network-policy": "AKS 네트워크 정책",
      "kubernetes-cluster.private-cluster": "AKS 프라이빗 클러스터",
      "kubernetes.cluster.private-cluster": "AKS 프라이빗 클러스터",
      "kubernetes-cluster.rbac-enabled": "AKS RBAC 활성화",
      "kubernetes-node-pool.multi-zone": "AKS 노드 풀 다중 영역",
      "object-storage.private-endpoint.required": "스토리지 프라이빗 엔드포인트 필수",
      "llm-endpoint.t2-proposer-unavailable": "AI 엔드포인트 가용성 점검",
      "managed-identity.role-assignment.no-privileged-subscription-scope": "관리 ID 구독 상위 권한 차단",
      "managed-identity.role-assignment.no-wildcard-action": "관리 ID 와일드카드 권한 차단",
      "network.nsg.no-inbound-any-rdp": "NSG 공용 RDP 인바운드 차단",
      "network.nsg.no-inbound-any-ssh": "NSG 공용 SSH 인바운드 차단",
      "policy.required": "필수 정책 검증"
    };
    const CATEGORY_KO = {
      "reliability": "신뢰성",
      "resilience": "복원력",
      "security": "보안",
      "compliance": "규정 준수",
      "config_drift": "변경 안전",
      "change_safety": "변경 안전",
      "cost": "비용",
      "operations": "운영",
      "governance": "거버넌스",
      "general": "일반"
    };

    function hRuleKey(raw) {
      const s = String(raw || "").trim();
      if (!s) return "운영 규칙";
      const low = s.toLowerCase();
      if (low === "*.rego" || low.endsWith("/*.rego")) return "전체 정책 규칙 (OPA Rego)";
      if (low.startsWith("policies/") && low.endsWith(".rego")) {
        const stem = s.split("/").pop().replace(/\.rego$/i, "").replace(/[-_.]+/g, " ");
        return `OPA 정책 규칙 · ${stem}`;
      }
      if (RULE_KEY_KO[low]) return RULE_KEY_KO[low];
      if (window.fdaiV1Humanize && typeof window.fdaiV1Humanize.ruleId === "function") {
        const fromShared = window.fdaiV1Humanize.ruleId(s);
        if (fromShared && fromShared !== s && !fromShared.includes(".")) return fromShared;
      }
      if (low.includes("policy.required") || low.endsWith(".required")) {
        const prefix = s.split(".")[0];
        return `${hResourceType(prefix)} 필수 정책 검증`;
      }
      if (low.includes("zone-redundan")) return "가용 영역 중복 구성";
      if (low.includes("private-cluster") || low.includes("private-endpoint")) return "비공개 네트워크 격리";
      if (low.includes("managed-identity")) return "관리 ID 보안 구성";
      if (low.includes("network-policy")) return "네트워크 정책 검증";
      if (/^[a-z0-9_.-]+$/i.test(s) && s.includes(".")) {
        const parts = s.split(".");
        const head = hResourceType(parts[0]);
        const tail = parts.slice(1).join(" ").replace(/[-_.]+/g, " ");
        return `${head} · ${tail}`;
      }
      return s;
    }

    function hCategory(raw) {
      const s = String(raw || "").trim().toLowerCase();
      return CATEGORY_KO[s] || raw || "일반";
    }

    function hInlineMachineText(raw) {
      let s = String(raw || "");
      if (!s) return "";
      const replacements = [
        [/\bcompute\.vm-scale-set\b/gi, "가상 머신 확장 집합 (VMSS)"],
        [/\bcompute\.container-app-job\b/gi, "컨테이너 앱 작업"],
        [/\bcompute\.container-app\b/gi, "컨테이너 앱"],
        [/\bcompute\.virtual-machine\b/gi, "가상 머신 (VM)"],
        [/\bcompute\.vm\b/gi, "가상 머신 (VM)"],
        [/\bnetwork\.load-balancer\b/gi, "로드 밸런서"],
        [/\bnetwork\.nsg\b/gi, "네트워크 보안 그룹 (NSG)"],
        [/\bkubernetes-node-pool\b/gi, "AKS 노드 풀"],
        [/\bkubernetes-cluster\b/gi, "AKS 쿠버네티스 클러스터"],
        [/\bremediate\.enable-zone-redundancy\b/gi, "가용 영역 중복 활성화 조치"],
        [/\bpolicy\.required\b/gi, "필수 정책 검증"]
      ];
      replacements.forEach(([re, ko]) => { s = s.replace(re, ko); });
      return s;
    }
    const LINK_TYPE_KO = {
      advances: "진행 연결", applies_to: "적용 대상", assigned_to: "할당 대상", attached_to: "연결 부착",
      attests_grant: "권한 부여 증명", authorization_targets: "인가 대상", based_on: "근거 기반", baseline_used_by_drift_check: "드리프트 기준선",
      binding_targets_rule: "규칙 바인딩", binding_validated_by: "바인딩 검증", binds_workflow_definition: "워크플로 연결", budget_implements_cost_objective: "비용 목표 구현",
      capacity_forecast_targets_resource: "용량 예측", case_evaluates_change: "변경 검토", change_bounded_by_envelope: "영향 범위 제한", change_conflicts_with_change: "변경 충돌",
      change_instantiates_process: "프로세스 실행", change_recovered_by_plan: "복구 계획 연결", change_resulted_in_outcome: "변경 결과", change_scheduled_in_window: "변경 창 예약",
      change_targets_resource: "변경 대상", conducted_by: "수행 주체", configured_by: "구성 정책", considers: "검토 고려",
      contains: "포함 관계", contains_check: "점검 포함", conversation_belongs_to: "대화 소속", cost_anomaly_derived_from: "비용 이상 근거",
      cost_observation_targets_resource: "비용 관측", delivered_by: "전달 주체", demands_capability: "역량 요구", depends_on: "의존 관계",
      derived_from_turn: "대화 턴 파생", derived_from_workflow: "워크플로 파생", detects: "탐지 연결", diagnostic_finding_affects_resource: "진단 탐지",
      diagnostic_finding_derived_from: "진단 근거", diagnostic_finding_produced_by: "진단 생성", drift_check_produces_finding: "드리프트 산출", drift_check_supported_by_evidence: "드리프트 근거",
      drift_finding_affects_resource: "드리프트 탐지", emits_to: "신호 전송", envelope_bounds_action_option: "조치 범위 제한", envelope_bounds_experiment: "실험 범위 제한",
      envelope_protects_objective: "목표 보호", escalates: "상위 인계", evaluates: "평가 대상", evidence_refutes_hypothesis: "가설 반증",
      evidence_supports_hypothesis: "가설 뒷받침", executed_as: "실행 형태", executes_task: "작업 실행", expects: "기대 효과",
      follows: "후속 진행", framework_contains_control: "통제 항목 포함", framework_control_maps_objective: "통제 목표 매핑", governs_capability: "역량 거버넌스",
      granted_by: "권한 부여 주체", has_approval: "승인 보유", has_conversation_policy: "대화 정책 적용", has_turn: "대화 턴 포함",
      hypothesis_claims_change: "변경 원인 추정", hypothesis_claims_experiment: "실험 원인 추정", hypothesis_explains_drift_finding: "드리프트 원인", hypothesis_explains_finding: "탐지 원인 설명",
      hypothesis_informs_expected_effect: "기대 효과 제시", hypothesis_precedes_hypothesis: "선행 원인 가설", implemented_by: "구현 주체", implemented_by_policy: "정책 구현",
      implements_capability: "역량 구현", instantiates_workflow: "워크플로 실행", kubernetes_backed_by: "클러스터 백엔드", kubernetes_exposes_endpoints: "엔드포인트 노출",
      kubernetes_exposes_endpoint_slice: "슬라이스 노출", kubernetes_owned_by: "컨트롤러 소유", kubernetes_scheduled_on: "노드 배치", kubernetes_selects: "파드 선택",
      mechanism_validated_by: "메커니즘 검증", memory_of: "기억 소속", objective_bound_by: "목표 제약 연결", objective_owned_by: "목표 소유 주체",
      observation_targets_resource: "관측 대상", outcome_evaluates_envelope: "영향 범위 평가", outcome_tests_hypothesis: "가설 결과 검증", owns: "소유",
      owns_workflow_binding: "바인딩 소유", peered_with: "네트워크 피어링", permits_profile: "실행 프로필 허용", precedes: "선행 단계",
      preference_of: "선호 설정 주체", produced_briefing: "브리핑 생성", produces_finding: "탐지 결과 생성", proposes: "조치 제안",
      raises: "경보 제기", received_briefing: "브리핑 수신", recovery_addresses_hypothesis: "가설 기반 복구", recovery_realized_as_process: "복구 절차 실행",
      recovery_targets_resource: "복구 대상", remediates: "자동 완화", reports_to: "상위 보고", requires_authorization: "인가 필요",
      resolved_by: "해소 주체", resource_classified_as: "유형 분류", resource_class_specializes: "하위 분류", resource_of: "소속 리소스",
      resource_type_member_of_class: "분류 소속", resulted_in: "결과 산출", routes_to: "트래픽 경로", runs_on: "실행 호스트",
      runs_review: "검토 실행", runtime_calls: "런타임 호출", satisfies_requirement: "요구사항 충족", scoped_to: "적용 범위",
      service_has_architecture_constraint: "아키텍처 제약", service_has_budget: "서비스 예산", service_has_cost_objective: "서비스 비용 목표", service_has_recovery_objective: "서비스 복구 목표",
      service_has_service_objective: "서비스 수준 목표", service_owned_by: "서비스 소유", sizing_recommendation_based_on: "규모 권고 근거", sizing_recommendation_targets_resource: "적정 규모 대상",
      subscribed_to_briefing: "브리핑 구독", summarizes: "요약 대상", supported_by: "근거 뒷받침", targets: "대상 지정",
      triggered_by: "유발 원인", workload_depends_on: "워크로드 의존", workload_owned_by: "워크로드 소유", workload_runs_on: "워크로드 실행",
      private_endpoint: "비공개 연결", reads_secret: "비밀키 접근", emits_logs: "로그 전송", linked: "연결 관계",
      authenticates: "인증 위임", hosts_subnet: "서브넷 호스팅", caches: "캐시 참조", publishes: "이벤트 발행",
      pulls_signed: "서명 이미지 참조", traffic: "트래픽 연결", governs: "정책 적용", protects: "보안 보호"
    };
    const EXTRA_MODE_KO = {
      "enforce": "자동 적용",
      "shadow": "관찰 전용",
      "advise": "권고 안내",
      "disabled": "비활성",
      "abstain": "근거 부족 보류",
      "compliant": "규칙 준수",
      "satisfied": "충족",
      "violated": "위반 탐지",
      "failed": "점검 실패",
      "unverified": "확인 필요",
      "not_applicable": "해당 없음",
      "mitigated": "완화 적용",
      "unknown": "미측정",
      "hil": "담당자 승인 요청",
      "observed": "관측됨",
      "upsert": "상태 갱신",
      "delete": "삭제 감지",
      "state_change": "상태 전환",
      "upstream": "표준 카탈로그",
      "included": "포함 (허용)",
      "excluded": "제외 (차단)",
      "subscription": "구독 단위",
      "not-connected": "미연결"
    };
    const COLLECTION_KO = {
      "sre-runbooks": "SRE 운영 런북",
      "arch-guides": "아키텍처 기준서",
      "handover": "인수인계 문서"
    };
    const ONTO_KIND_KO = {
      "object_type": "표준 객체 유형",
      "resource_type": "리소스 유형",
      "link_type": "관계 유형",
      "action_type": "자동화 조치 유형",
      "interface_type": "인터페이스 유형",
      "function_type": "함수 유형",
      "signal_type": "신호 유형",
      "agent": "운영 에이전트",
      "rule": "운영 규칙",
      "workflow": "자동화 워크플로",
      "property": "온톨로지 속성",
      "object storage": "객체 스토리지 (Blob)",
      "object-storage": "객체 스토리지 (Blob)",
      "object_storage": "객체 스토리지 (Blob)",
      "storage.object-storage": "객체 스토리지 (Blob)",
      "azure.object-storage": "객체 스토리지 (Blob)"
    };

    function isGovEnglishLocale() {
      if (window.fdaiV1I18n && typeof window.fdaiV1I18n.isEn === "function") {
        return Boolean(window.fdaiV1I18n.isEn());
      }
      const prefLang = window.fdaiV1Prefs?.get?.()?.lang;
      if (prefLang === "en" || prefLang === "ko") return prefLang === "en";
      const docLang = String(document.documentElement.lang || "ko").trim().toLowerCase();
      return docLang === "en" || docLang.startsWith("en-");
    }

    function hResourceType(raw) {
      const s = String(raw || "").trim();
      if (!s) return "관측 리소스";
      const low = s.toLowerCase();
      if (low === "database") return "데이터베이스";
      if (low === "security.canary-honeytoken" || low === "canary honeytoken") return "카나리 허니토큰 (미끼 자산)";
      if (low === "*.rego" || low.endsWith("/*.rego")) return "전체 정책 규칙 (OPA Rego)";
      if (low.startsWith("policies/") && low.endsWith(".rego")) {
        const stem = s.split("/").pop().replace(/\.rego$/i, "").replace(/[-_.]+/g, " ");
        return `OPA 정책 규칙 · ${stem}`;
      }
      if (low === "kubernetes.cluster.private-cluster" || low === "kubernetes-cluster.private-cluster") {
        return "AKS 프라이빗 클러스터";
      }
      if (low === "object-storage.private-endpoint.required") {
        return "스토리지 프라이빗 엔드포인트 필수";
      }
      if (EXTRA_RESOURCE_TYPE_KO[low]) return EXTRA_RESOURCE_TYPE_KO[low];
      const norm = low.replace(/^[-_.\s]+|[-_.\s]+$/g, "").replace(/[-_.\s]+/g, " ");
      if (EXTRA_RESOURCE_TYPE_KO[norm]) return EXTRA_RESOURCE_TYPE_KO[norm];
      const compact = norm.replace(/\s+/g, "");
      if (EXTRA_RESOURCE_TYPE_KO[compact]) return EXTRA_RESOURCE_TYPE_KO[compact];
      if (norm.includes("current resourcetype")) return "전체 리소스";
      if (compact.includes("roleassignment")) return "역할 할당 (RBAC)";
      if (compact.includes("outboundtraffic")) return "아웃바운드 트래픽";
      if (window.fdaiV1Humanize && typeof window.fdaiV1Humanize.resourceType === "function") {
        const res = window.fdaiV1Humanize.resourceType(s);
        const resLow = String(res || "").trim().toLowerCase();
        if (EXTRA_RESOURCE_TYPE_KO[resLow]) return EXTRA_RESOURCE_TYPE_KO[resLow];
        const resNorm = resLow.replace(/^[-_.\s]+|[-_.\s]+$/g, "").replace(/[-_.\s]+/g, " ");
        if (EXTRA_RESOURCE_TYPE_KO[resNorm]) return EXTRA_RESOURCE_TYPE_KO[resNorm];
        const resCompact = resNorm.replace(/\s+/g, "");
        if (EXTRA_RESOURCE_TYPE_KO[resCompact]) return EXTRA_RESOURCE_TYPE_KO[resCompact];
        return res;
      }
      return s;
    }

    // Korean names of the remediation actions the shared table does not have yet.
    const GOV_REMEDIATION_KO = {
      "enable-zone-redundancy": "가용 영역 중복 구성",
      "restrict-network-access": "네트워크 접근 제한",
      "enable-backup-protection": "백업 보호 켜기",
      "enable-encryption": "암호화 켜기",
      "enable-rbac": "역할 기반 접근 제어 켜기",
      "enable-purge-protection": "영구 삭제 방지 켜기",
      "set-tls-policy": "최소 TLS 버전 설정",
      "enable-diagnostic-settings": "진단 설정 켜기",
      "azure-policy-managed": "Azure Policy로 수정",
      "enable-tde": "데이터베이스 투명 암호화 켜기",
      "assign-identity": "관리 ID 할당",
      "rotate-secret": "비밀 값 교체",
      "disable-public-access": "공용 접근 차단",
      "enable-public-access": "공용 접근 허용",
      "remove-rogue-app-credential": "의심스러운 앱 자격 증명 제거",
      "apply-preflight-toggle": "사전 점검 설정 적용",
      "enforce-ai-mcp-guardrail": "AI·MCP 보호 정책 적용",
      "right-size": "적정 크기로 조정",
      "subscription-tag-add": "구독 필수 태그 추가",
      "deploy-security-sensor": "보안 센서 배포",
      "set-retention-policy": "보존 기간 설정",
      "emergency-patch-workload": "워크로드 긴급 패치",
      "remove-orphan-resource": "사용하지 않는 리소스 제거",
      "block-ca-named-location": "조건부 액세스로 위치 차단",
      "revoke-entra-sessions": "Entra 로그인 세션 취소",
      "enforce-edr-hardening-policy": "EDR 강화 정책 적용",
      "revoke-oauth-consent": "OAuth 동의 취소",
      "kubernetes-network-policy": "쿠버네티스 네트워크 정책 적용",
      "enforce-ca-mfa-policy": "조건부 액세스 다단계 인증 적용"
    };
    function govRemediationKo(raw) {
      const key = String(raw || "").trim().toLowerCase().replace(/^remediate\./, "");
      return Object.prototype.hasOwnProperty.call(GOV_REMEDIATION_KO, key) ? GOV_REMEDIATION_KO[key] : "";
    }

    function hAction(raw) {
      const s = String(raw || "").trim();
      if (!s) return "운영 이벤트";
      const low = s.toLowerCase();
      if (low === "measurement.control_loop.v1") return "자율 제어 루프 측정";
      if (low === "control_loop.t0_evaluate") return "T0 OPA 정책 규칙 평가";
      if (low === "control_loop.t1_evaluate") return "T1 정책·온톨로지 평가";
      if (low === "control_loop.abstain") return "근거 부족 안전 보류";
      if (low === "control_loop.compliant") return "정책 기준 준수 확인";
      if (low === "analyzer.finding.detected") return "정책·이상 항목 탐지";
      if (low === "inventory.observer.sync") return "인벤토리 동기화";
      if (low === "observation-campaign.source-transition") return "관측 캠페인 상태 전이";
      if (low.startsWith("observation_campaign.") || low.startsWith("observation-campaign.")) return "정기 관측 캠페인";
      if (low === "risk_gate.unified") return "통합 위험 게이트 평가";
      if (low === "rca.hypothesis") return "원인 분석 가설 도출";
      if (low === "process.created") return "워크플로 실행 시작";
      if (low === "process.completed") return "워크플로 실행 완료";
      if (low === "process.failed") return "워크플로 실행 실패";
      if (low === "process.waiting") return "승인 또는 후속 응답 대기";
      if (low === "step.started") return "실행 단계 시작";
      if (low === "step.completed") return "실행 단계 완료";
      if (low === "step.waiting") return "승인 또는 후속 응답 대기";
      if (low === "no_neighbour_found") return "연결된 이웃 리소스 없음 · 안전 보류";
      if (low === "governance.grant-exemption") return "거버넌스 예외 승인";
      if (low === "remediate.right-size-role") return "최소 권한 역할 조정";
      if (low.startsWith("remediate.")) {
        const known = govRemediationKo(low);
        if (known) return known;
        if (window.fdaiV1Humanize && typeof window.fdaiV1Humanize.remediationAction === "function") {
          return window.fdaiV1Humanize.remediationAction(s);
        }
        return `자동 교정 · ${s.slice(10).replace(/[-_.]+/g, " ")}`;
      }
      if (low.startsWith("governance.")) return `거버넌스 조치 · ${s.slice(11).replace(/[-_.]+/g, " ")}`;
      if (window.fdaiV1Humanize && typeof window.fdaiV1Humanize.action === "function") {
        return window.fdaiV1Humanize.action(s);
      }
      return s;
    }

    function hRemediation(raw) {
      const s = String(raw || "").trim();
      if (!s) return "정책 기준 준수";
      if (s.toLowerCase() === "tool.file-security-followup") return "보안 후속 조치 등록";
      if (s.toLowerCase() === "remediate.right-size-role") return "최소 권한 역할 조정";
      if (/^remediate\./i.test(s) && govRemediationKo(s)) return govRemediationKo(s);
      if (window.fdaiV1Humanize && typeof window.fdaiV1Humanize.remediationAction === "function") {
        return window.fdaiV1Humanize.remediationAction(s);
      }
      return hAction(s);
    }

    function hSeverity(raw) {
      if (window.fdaiV1Humanize && typeof window.fdaiV1Humanize.severity === "function") {
        return window.fdaiV1Humanize.severity(raw);
      }
      return String(raw || "미측정");
    }

    function govActiveTimezone() {
      try {
        if (window.fdaiTimezone && typeof window.fdaiTimezone.get === "function") {
          const tz = String(window.fdaiTimezone.get() || "").trim();
          if (tz) return tz;
        }
      } catch (_e) {
        window.__fdaiReportDiag?.("governance", _e);
      }
      return window.__govActiveTimezone || "KST";
    }

    function govFormatTimezone(raw, opts) {
      if (raw == null || raw === "") return "미측정";
      const o = opts && typeof opts === "object" ? opts : {};
      if (window.fdaiTimezone && typeof window.fdaiTimezone.format === "function") {
        try {
          const out = window.fdaiTimezone.format(raw, o);
          if (out != null && String(out).trim() !== "") return String(out);
        } catch (_e) {
          window.__fdaiReportDiag?.("governance", _e);
        }
      }
      const d = typeof raw === "number" ? new Date(raw) : new Date(String(raw));
      if (Number.isNaN(d.getTime())) return String(raw);
      const tz = String(o.timezone || govActiveTimezone()).toUpperCase();
      const isUtc = tz === "UTC" || tz === "GMT";
      const pad = (n) => String(n).padStart(2, "0");
      if (isUtc) {
        const tm = `${pad(d.getUTCHours())}:${pad(d.getUTCMinutes())}:${pad(d.getUTCSeconds())}`;
        if (o.timeOnly) return `${tm} UTC`;
        return `${d.getUTCFullYear()}-${pad(d.getUTCMonth() + 1)}-${pad(d.getUTCDate())} ${tm} UTC`;
      }
      const kst = new Date(d.getTime() + 9 * 3600 * 1000);
      const tm = `${pad(kst.getUTCHours())}:${pad(kst.getUTCMinutes())}:${pad(kst.getUTCSeconds())}`;
      if (o.timeOnly) return `${tm} KST`;
      return `${kst.getUTCFullYear()}-${pad(kst.getUTCMonth() + 1)}-${pad(kst.getUTCDate())} ${tm} KST`;
    }

    function hLocalClock(isoOrMs) {
      if (isoOrMs == null || isoOrMs === "") return "";
      if (window.fdaiTimezone && typeof window.fdaiTimezone.format === "function") {
        return govFormatTimezone(isoOrMs, { timeOnly: true });
      }
      if (window.__govActiveTimezone) {
        return govFormatTimezone(isoOrMs, { timeOnly: true });
      }
      if (window.fdaiV1Humanize && typeof window.fdaiV1Humanize.localClock === "function") {
        return window.fdaiV1Humanize.localClock(isoOrMs);
      }
      return govFormatTimezone(isoOrMs, { timeOnly: true });
    }

    function hDisplayName(rawName, rawType) {
      const s = String(rawName || "").trim();
      if (!s) return hResourceType(rawType);
      if (/^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i.test(s)) {
        return `${hResourceType(rawType || "authorization.role-assignment")} · ${s.slice(0, 8)}`;
      }
      return s;
    }

    const PANTHEON_ACTOR_KO = {
      odin: "Odin (오케스트레이터)",
      huginn: "Huginn (인벤토리·변경 관측)",
      muninn: "Muninn (지식·이력 기억)",
      heimdall: "Heimdall (실시간 감지·모니터링)",
      mimir: "Mimir (원인 분석·추론)",
      forseti: "Forseti (위험·정책 판단)",
      var: "Var (담당자 승인 게이트)",
      thor: "Thor (안전 조치 실행)",
      vidar: "Vidar (독립 효과 검증)",
      saga: "Saga (감사·증적 기록)",
      tyr: "Tyr (보안·권한 경계)",
      frigg: "Frigg (비용·용량 거버넌스)",
      bragi: "Bragi (대화·브리핑 서술)",
      freyja: "Freyja (SLO·신뢰성 관리)",
      loki: "Loki (카오스·복원력 검증)"
    };

    function hActor(raw) {
      const s = String(raw || "").trim();
      if (!s) return "FDAI 시스템";
      const low = s.toLowerCase();
      if (low === "system" || low === "system-policy") return "FDAI 시스템 정책";
      if (low === "fdai.delivery.inventory_delta") return "인벤토리 변경 수집기 (Huginn)";
      if (low === "fdai.core.control_loop" || low === "system:control-loop" || low === "control-loop") return "자율 제어 루프";
      if (PANTHEON_ACTOR_KO[low]) return PANTHEON_ACTOR_KO[low];

      const pantheonPrefixMatch = low.match(/^fdai\.pantheon\.([a-z0-9_-]+)/);
      if (pantheonPrefixMatch && PANTHEON_ACTOR_KO[pantheonPrefixMatch[1]]) {
        return PANTHEON_ACTOR_KO[pantheonPrefixMatch[1]];
      }
      const tokens = low.split(/[^a-z0-9]+/).filter(Boolean);
      const tokenSet = new Set(tokens);
      for (const agentKey of Object.keys(PANTHEON_ACTOR_KO)) {
        if (agentKey === "var") {
          if (tokenSet.has("var") && (tokenSet.has("pantheon") || tokenSet.has("fdai") || tokenSet.has("agent") || tokenSet.has("hil"))) {
            return PANTHEON_ACTOR_KO.var;
          }
          continue;
        }
        if (tokenSet.has(agentKey)) return PANTHEON_ACTOR_KO[agentKey];
      }
      if (low.startsWith("fdai.delivery.") || (tokenSet.has("fdai") && tokenSet.has("delivery"))) {
        if (tokenSet.has("inventory") || tokenSet.has("arg") || tokenSet.has("resourcegraph")) return "인벤토리 수집기 (Azure)";
        if (tokenSet.has("monitor") || tokenSet.has("metrics") || tokenSet.has("telemetry")) return "메트릭 수집기 (Azure Monitor)";
        if (tokenSet.has("kubernetes") || tokenSet.has("aks") || tokenSet.has("k8s")) return "쿠버네티스 수집기 (AKS)";
        if (tokenSet.has("cost") || tokenSet.has("finops") || tokenSet.has("billing")) return "비용 수집기 (FinOps)";
        if (tokenSet.has("security") || tokenSet.has("defender") || tokenSet.has("trivy") || tokenSet.has("codeql") || tokenSet.has("sast")) return "보안 스캔 수집기";
        if (tokenSet.has("activity") || tokenSet.has("audit") || tokenSet.has("log") || tokenSet.has("logs")) return "활동·감사 로그 수집기";
        if (tokenSet.has("notification") || tokenSet.has("teams") || tokenSet.has("slack") || tokenSet.has("email") || tokenSet.has("webhook")) return "알림 전송 어댑터";
        return "외부 관측 수집기 (Delivery)";
      }
      if (low.startsWith("fdai.core.") || low === "fdai.operator") {
        if (tokenSet.has("hil")) return PANTHEON_ACTOR_KO.var;
        if (tokenSet.has("rca")) return PANTHEON_ACTOR_KO.mimir;
        if (tokenSet.has("operator")) return "운영자 서비스";
        return PANTHEON_ACTOR_KO.odin;
      }
      if (window.fdaiV1Humanize && typeof window.fdaiV1Humanize.actor === "function") {
        return window.fdaiV1Humanize.actor(s);
      }
      return s;
    }

    function hMode(raw) {
      const s = String(raw || "").trim();
      if (!s) return "미측정";
      const low = s.toLowerCase();
      if (EXTRA_MODE_KO[low]) return EXTRA_MODE_KO[low];
      if (window.fdaiV1Humanize && typeof window.fdaiV1Humanize.mode === "function") {
        return window.fdaiV1Humanize.mode(s);
      }
      return s;
    }

    function hTimestamp(raw) {
      if (raw == null || raw === "") return "미측정";
      if (window.fdaiTimezone && typeof window.fdaiTimezone.format === "function") {
        return govFormatTimezone(raw);
      }
      if (window.__govActiveTimezone) {
        return govFormatTimezone(raw);
      }
      if (window.fdaiV1Humanize && typeof window.fdaiV1Humanize.timestamp === "function") {
        return window.fdaiV1Humanize.timestamp(raw);
      }
      return govFormatTimezone(raw);
    }

    function hLinkType(raw) {
      const s = String(raw || "").trim();
      if (!s) return "연결 관계";
      if (s.includes("·")) {
        const parts = s.split("·").map((p) => p.trim()).filter(Boolean).map((p) => hLinkType(p));
        const uniq = Array.from(new Set(parts));
        if (uniq.length) return uniq.join(" · ");
      }
      const low = s.toLowerCase().replace(/[\s-]+/g, "_");
      if (LINK_TYPE_KO[low]) return LINK_TYPE_KO[low];
      if (low.startsWith("depends_on")) return "의존 관계";
      const extra = {
        applies_to: "적용 대상",
        assigned_to: "할당 대상",
        capacity_forecast_for: "용량 예측",
        capacity_forecast_target: "용량 예측",
        capacity_forecast: "용량 예측",
        change_targets: "변경 대상",
        change_target: "변경 대상",
        cost_observation_for: "비용 관측",
        cost_observation_target: "비용 관측",
        cost_observation: "비용 관측",
        diagnostic_finding_for: "진단 탐지",
        diagnostic_finding_target: "진단 탐지",
        diagnostic_finding: "진단 탐지",
        drift_finding_for: "드리프트 탐지",
        drift_finding_target: "드리프트 탐지",
        drift_finding: "드리프트 탐지",
        observation_for: "관측 대상",
        observation_target: "관측 대상",
        classified_as: "유형 분류",
        governed_by: "정책 적용",
        owned_by: "소유 주체",
        triggers: "실행 트리거",
        produces: "산출물 생성",
        mitigates: "위험 완화",
        references: "참조 연결",
        linked_to: "연관 연결",
        bound_to: "바인딩 연결",
        evaluated_by: "평가 기준",
        approved_by: "승인 주체",
        executed_by: "실행 주체"
      };
      if (extra[low]) return extra[low];
      if (low.includes("capacity") && low.includes("forecast")) return "용량 예측";
      if (low.includes("change") && low.includes("target")) return "변경 대상";
      if (low.includes("cost") && low.includes("observ")) return "비용 관측";
      if (low.includes("diagnostic")) return "진단 탐지";
      if (low.includes("drift")) return "드리프트 탐지";
      if (low.includes("observ")) return "관측 대상";
      if (low.includes("appli")) return "적용 대상";
      if (low.includes("assign")) return "할당 대상";
      if (low.includes("approv")) return "승인 연결";
      if (low.includes("audit") || low.includes("evidence")) return "감사 근거";
      if (low.includes("attach")) return "연결 부착";
      if (low.includes("attest")) return "권한 증명";
      if (low.includes("based_on")) return "근거 기반";
      if (low.includes("binding")) return "바인딩 대상";
      if (low.includes("peered") || low.includes("peering")) return "VNet 피어링";
      if (low.includes("subnet_of") || low.includes("in_subnet")) return "서브넷 소속";
      if (low.includes("routes_to") || low.includes("route")) return "트래픽 라우팅";
      if (low.includes("exposes")) return "엔드포인트 노출";
      if (window.fdaiV1Humanize && typeof window.fdaiV1Humanize.linkType === "function") {
        const res = window.fdaiV1Humanize.linkType(s);
        if (res && res !== s) return res;
      }
      return s.replace(/[_-]+/g, " ");
    }

    function hCleanParens(raw) {
      const s = String(raw || "");
      if (window.fdaiV1Humanize && typeof window.fdaiV1Humanize.cleanParens === "function") {
        return window.fdaiV1Humanize.cleanParens(s);
      }
      return s.replace(/\(([^()]*\([^()]+\)[^()]*)\)/g, "$1");
    }

    function hShortSub(raw) {
      const s = String(raw || "").trim();
      if (!s) return "전체 구독";
      if (window.fdaiV1Humanize && typeof window.fdaiV1Humanize.shortSubscription === "function") {
        return window.fdaiV1Humanize.shortSubscription(s);
      }
      if (/^scope-[0-9a-f]{10,}$/i.test(s)) return `구독 범위 · ${s.slice(6, 12)}`;
      if (/^ME-MngEnv/i.test(s)) return `관리 구독 (${s.slice(-6)})`;
      if (/^[0-9a-f]{8}-[0-9a-f]{4}-/i.test(s)) return `구독 ${s.slice(0, 8)}…`;
      return s;
    }

    function hShortResId(raw) {
      const s = String(raw || "").trim();
      if (!s) return "-";
      if (window.fdaiV1Humanize && typeof window.fdaiV1Humanize.shortResourceId === "function") {
        return window.fdaiV1Humanize.shortResourceId(s);
      }
      return shortRefName(s);
    }

    function hWorkflowName(raw) {
      const s = String(raw || "").trim();
      if (!s) return "자동화 워크플로";
      if (window.fdaiV1Humanize && typeof window.fdaiV1Humanize.workflowName === "function") {
        const res = window.fdaiV1Humanize.workflowName(s);
        if (res && res !== s) return res;
      }
      const base = s.replace(/\.v\d+\.\d+\.\d+\.yaml$/i, "").replace(/\.yaml$/i, "");
      const map = {
        "alert-evaluation-change": "알림 평가 기준 변경",
        "alert-notification-window-change": "알림 통보 시간창 변경",
        "alert-routing-change": "알림 라우팅 대상 변경",
        "architecture-review": "아키텍처 정기 검토",
        "blast-radius-gated-service-change": "영향 반경 검증 기반 서비스 변경",
        "draft-pg-pool-advisory": "PostgreSQL 연결 풀 증설 초안",
        "aks-nodepool-autoscale": "AKS 노드 풀 예측 확장",
        "kv-firewall-temp-revoke": "Key Vault 임시 예외 회수"
      };
      return map[base] || base.replace(/[-_]+/g, " ");
    }

    function hPromoTitle(raw) {
      const s = String(raw || "").trim();
      if (!s) return "자동화 조치";
      return hCleanParens(
        s.replace(/override[-_\s]+promote[-_\s]+action[-_\s]+type/gi, "승격 조치 유형 강제 조정")
          .replace(/promote[-_\s]+action[-_\s]+type/gi, "조치 유형 승격")
          .replace(/demote[-_\s]+action[-_\s]+type/gi, "조치 유형 강등")
          .replace(/promote[-_\s]+effect[-_\s]+model/gi, "효과 모델 승격")
          .replace(/retire[-_\s]+rule/gi, "규칙 폐기")
          .replace(/promote[-_\s]+typed[-_\s]+selection[-_\s]+read/gi, "유형별 조회 승격")
          .replace(/reapply[-_\s]+rule[-_\s]+assignment/gi, "규칙 할당 다시 적용")
          .replace(/override[-_\s]+ceiling/gi, "예외 상한선 조정")
          .replace(/grant[-_\s]+exemption/gi, "거버넌스 예외 승인")
          .replace(/revoke[-_\s]+exemption/gi, "거버넌스 예외 회수")
          .replace(/emergency[-_\s]+freeze/gi, "긴급 동결")
      );
    }

    function mkStatusInline(tone, text) {
      const colorMap = {
        live: "var(--sig-live)",
        sec: "var(--sig-sec)",
        sre: "var(--sig-sre)",
        human: "var(--sig-human)",
        auto: "var(--sig-auto)",
        neutral: "var(--cs-text-soft)"
      };
      const wrap = mkEl("span", { className: "cs-status-inline" });
      wrap.appendChild(mkEl("span", { className: "cs-dot", style: `background:${colorMap[tone] || colorMap.neutral}` }));
      wrap.appendChild(mkEl("span", null, String(text || "")));
      return wrap;
    }

    function renderActiveFilterBar(containerId, chips, onResetAll) {
      const bar = document.getElementById(containerId);
      if (!bar) return;
      clearEl(bar);
      if (!chips || !chips.length) {
        bar.hidden = true;
        return;
      }
      bar.appendChild(mkEl("span", { className: "cell-muted" }, "적용 필터:"));
      chips.forEach((c) => {
        const pill = mkEl("button", { type: "button", className: "cs-filter-pill", title: "클릭하여 필터 해제" });
        pill.appendChild(document.createTextNode(`${c.label} ×`));
        pill.addEventListener("click", () => { if (typeof c.onRemove === "function") c.onRemove(); });
        bar.appendChild(pill);
      });
      if (typeof onResetAll === "function") {
        const clr = mkEl("button", { type: "button", className: "cs-btn cs-btn-sm", style: "height:24px;padding:0 8px;font-size:12px" }, "전체 초기화");
        clr.addEventListener("click", onResetAll);
        bar.appendChild(clr);
      }
      bar.hidden = false;
    }

    /* ── Wave 4 Performance Primitives: 220ms Debounce, AbortController Fetch, Delegated Row Activation ── */
    function govDebounce(fn, waitMs) {
      let timer = 0;
      const delay = typeof waitMs === "number" ? waitMs : 220;
      return function debounced(...args) {
        if (timer) window.clearTimeout(timer);
        timer = window.setTimeout(() => {
          timer = 0;
          fn.apply(this, args);
        }, delay);
      };
    }

    const govAbortControllers = new Map();
    const govInflightRequests = new Map();
    async function govFetchAbortable(slotKey, url) {
      if (govInflightRequests.has(slotKey)) {
        const prev = govInflightRequests.get(slotKey);
        if (prev && prev.url === url) return prev.promise;
      }
      const prevCtrl = govAbortControllers.get(slotKey);
      if (prevCtrl) {
        try { prevCtrl.abort(); } catch (_e) { window.__fdaiReportDiag?.("governance", _e); }
      }
      const ctrl = typeof AbortController === "function" ? new AbortController() : null;
      if (ctrl) govAbortControllers.set(slotKey, ctrl);
      const promise = (async () => {
        try {
          if (ctrl) {
            const resp = await fetch(url, {
              headers: { Accept: "application/json" },
              signal: ctrl.signal
            });
            const data = await resp.json().catch(() => null);
            return { ok: resp.ok, status: resp.status, data };
          }
          const live = window.fdaiV1Live;
          return live && typeof live.fetchJson === "function" ? await live.fetchJson(url) : { ok: false, status: 0, data: null };
        } catch (err) {
          if (err && err.name === "AbortError") return { ok: false, aborted: true, status: 0, data: null };
          return { ok: false, status: 0, data: null };
        } finally {
          if (govAbortControllers.get(slotKey) === ctrl) govAbortControllers.delete(slotKey);
          if (govInflightRequests.get(slotKey)?.promise === promise) govInflightRequests.delete(slotKey);
        }
      })();
      govInflightRequests.set(slotKey, { url, promise });
      return promise;
    }

    /* ── Wave 8 (R071-R080): Filter Empty CTA, Inline Error/Degraded/Stale Notice, Freshness & Volatile Reset ── */
    const panelLastFetchedAt = new Map();
    const GOV_STALE_THRESHOLD_MS = 5 * 60 * 1000;

    function mkGovCopyChip(value, label) {
      const raw = String(value || "").trim();
      const targetName = shortRefName(raw) || raw;
      const ariaName = (!label || String(label).trim() === "복사")
        ? `${targetName} 복사`
        : `${label} (${targetName}) 복사`;
      const btn = mkEl("button", {
        type: "button",
        className: "fdai-copy-chip",
        "data-copy-value": raw,
        "aria-label": ariaName
      }, String(label || raw));
      return btn;
    }

    function mkGovRelTime(isoOrText) {
      const raw = String(isoOrText || "").trim();
      const disp = raw ? (typeof hTimestamp === "function" ? hTimestamp(raw) : raw) : "미측정";
      const attrs = { "data-fdai-reltime": raw };
      if (raw && /^\d{4}-\d{2}-\d{2}/.test(raw)) attrs.datetime = raw;
      return mkEl("time", attrs, disp);
    }

    function mkFilterEmptyTd(colSpan, message, onReset, resetLabel) {
      const td = mkEl("td", { colspan: String(colSpan) });
      const box = mkEl("div", { className: "gov-filter-empty-box fdai-empty-elegant" });
      box.appendChild(mkEl("span", null, message));
      if (typeof onReset === "function") {
        const btn = mkEl("button", { type: "button", className: "cs-btn cs-btn-sm" }, resetLabel || "필터 초기화");
        btn.addEventListener("click", onReset);
        box.appendChild(btn);
      }
      td.appendChild(box);
      window.fdaiAnnounce?.(message);
      return td;
    }

    function setGovPanelInlineNotice(panelId, kind, title, detail, opts) {
      const panel = document.querySelector(`.panel-view[data-panel-id="${panelId}"]`);
      if (!panel) return;
      const existing = panel.querySelector(":scope > .gov-inline-notice");
      if (kind === "clear" || !kind) {
        if (existing) existing.remove();
        return;
      }
      const notice = existing || mkEl("div", { className: "gov-inline-notice", role: kind === "error" || kind === "degraded" ? "alert" : "status" });
      notice.setAttribute("data-notice-kind", kind);
      clearEl(notice);
      const copy = mkEl("div", { className: "gov-inline-notice-copy" });
      const tone = kind === "stale" ? "sre" : (kind === "degraded" || kind === "notfound" ? "neutral" : "sec");
      const statusWrap = mkEl("div", { style: "display:flex;align-items:center;gap:8px;flex-wrap:wrap" });
      statusWrap.appendChild(mkStatusInline(tone, kind === "stale" ? "스냅샷 갱신 권장" : (kind === "degraded" ? "원장 미연결 · 안전 대기" : (kind === "notfound" ? "대상 없음" : "API 조회 오류"))));
      statusWrap.appendChild(mkEl("strong", null, title));
      copy.appendChild(statusWrap);
      if (detail) copy.appendChild(mkEl("span", null, detail));
      notice.appendChild(copy);

      const actions = mkEl("div", { className: "toolbar-inline", style: "margin:0" });
      const retryBtn = mkEl("button", { type: "button", className: "cs-btn cs-btn-sm cs-btn-accent" }, opts?.retryLabel || "다시 시도");
      retryBtn.addEventListener("click", () => {
        if (typeof opts?.onRetry === "function") opts.onRetry();
        else probeGovernanceApi(panelId, true);
      });
      actions.appendChild(retryBtn);
      if (kind !== "stale" && kind !== "notfound" && isGovernanceLiveMode()) {
        const sampleBtn = mkEl("button", { type: "button", className: "cs-btn cs-btn-sm" }, "Sample 미리보기");
        sampleBtn.addEventListener("click", () => {
          document.querySelector('[data-data-mode="sample"]')?.click();
        });
        actions.appendChild(sampleBtn);
      }
      notice.appendChild(actions);
      if (!existing) {
        panel.insertBefore(notice, panel.firstChild);
      }
    }

    function checkGovSnapshotFreshness(panelId, payload) {
      if (!isGovernanceLiveMode()) {
        setGovPanelInlineNotice(panelId, "clear");
        return;
      }
      const fetchedAt = panelLastFetchedAt.get(panelId) || Date.now();
      const ageMs = Date.now() - fetchedAt;
      const serverStale = Boolean(payload?.stale) || (typeof payload?.snapshot_age_seconds === "number" && payload.snapshot_age_seconds > 900);
      if (serverStale || ageMs > GOV_STALE_THRESHOLD_MS) {
        const mins = serverStale && typeof payload?.snapshot_age_seconds === "number"
          ? Math.max(1, Math.round(payload.snapshot_age_seconds / 60))
          : Math.max(5, Math.round(ageMs / 60000));
        setGovPanelInlineNotice(
          panelId,
          "stale",
          `스냅샷 신선도 주의 (마지막 동기화 약 ${mins}분 전)`,
          "최신 원장 변경 사항이 아직 반영되지 않았을 수 있습니다. 수동 새로고침으로 최신 스냅샷을 불러오세요.",
          { retryLabel: "지금 새로고침" }
        );
      } else {
        const panel = document.querySelector(`.panel-view[data-panel-id="${panelId}"]`);
        const curNotice = panel?.querySelector(":scope > .gov-inline-notice");
        if (curNotice && curNotice.getAttribute("data-notice-kind") === "stale") {
          curNotice.remove();
        }
      }
    }

    const govRowActionMap = new WeakMap();
    function bindDelegatedTableRowClicks(tbody) {
      if (!tbody || tbody.dataset.govDelegatedRows) return;
      tbody.dataset.govDelegatedRows = "1";
      tbody.addEventListener("click", (ev) => {
        if (!(ev.target instanceof Element)) return;
        if (ev.target.closest("a, button, input, select")) return;
        const tr = ev.target.closest("tr");
        const fn = tr ? govRowActionMap.get(tr) : null;
        if (typeof fn === "function") fn();
      });
      tbody.addEventListener("keydown", (ev) => {
        if (ev.key !== "Enter" && ev.key !== " ") return;
        if (!(ev.target instanceof Element)) return;
        const tr = ev.target.closest("tr");
        const fn = tr ? govRowActionMap.get(tr) : null;
        if (typeof fn === "function") {
          ev.preventDefault();
          fn();
        }
      });
    }

    function hGap(raw) {
      const s = String(raw || "").trim();
      if (!s) return "조건 미충족";
      const dm = s.match(/shadow_days_elapsed=([0-9.]+)<min_shadow_days=([0-9.]+)/i);
      if (dm) return `관찰 기간 미달 (${Number(dm[1]).toFixed(1)}/${dm[2]}일)`;
      const sm = s.match(/sample_count=([0-9]+)<min_samples=([0-9]+)/i);
      if (sm) return `검토 표본 부족 (${sm[1]}/${sm[2]}건)`;
      if (/no_reviewed_verdicts/i.test(s)) return "운영자 검토 판정 없음";
      if (/policy_escape/i.test(s)) return "정책 위반 감지";
      return s;
    }

    function hCollection(raw) {
      const s = String(raw || "").trim();
      return COLLECTION_KO[s] || s || "일반 문서";
    }

    function hOntologyKind(raw) {
      const s = String(raw || "").trim();
      return ONTO_KIND_KO[s.toLowerCase()] || s || "온톨로지 항목";
    }

    function selGetItem() {
      if (window.fdaiV1Selection && typeof window.fdaiV1Selection.getSelectedItem === "function") {
        return window.fdaiV1Selection.getSelectedItem() || "";
      }
      try {
        return (new URLSearchParams(location.search || "").get("item") || "").trim();
      } catch (_e) { return ""; }
    }

    function selSetItem(itemId, opts) {
      const clean = itemId == null ? "" : String(itemId).trim();
      if (window.fdaiV1Selection && typeof window.fdaiV1Selection.setSelectedItem === "function") {
        try { window.fdaiV1Selection.setSelectedItem(clean || null, opts || {}); } catch (_e) { window.__fdaiReportDiag?.("governance", _e); }
      }
      try {
        const url = new URL(location.href);
        if ((url.searchParams.get("item") || "") !== clean) {
          if (clean) url.searchParams.set("item", clean);
          else url.searchParams.delete("item");
          history.replaceState(history.state, "", `${url.pathname}${url.search}${url.hash}`);
        }
      } catch (_e) { window.__fdaiReportDiag?.("governance", _e); }
    }

    function selBuildUrl(panelId, itemId, extra) {
      if (window.fdaiV1Selection && typeof window.fdaiV1Selection.buildItemUrl === "function") {
        return window.fdaiV1Selection.buildItemUrl(panelId, itemId, extra);
      }
      return `/governance/${encodeURIComponent(panelId)}${itemId ? `?item=${encodeURIComponent(itemId)}` : ""}`;
    }

    function selFocusEl(el) {
      if (!el) return;
      if (window.fdaiV1Selection && typeof window.fdaiV1Selection.focusItemElement === "function") {
        window.fdaiV1Selection.focusItemElement(el);
      } else {
        try { el.scrollIntoView({ block: "center", behavior: "smooth" }); } catch (_e) { window.__fdaiReportDiag?.("governance", _e); }
      }
    }

    function renderInspectorTechDetails(parentEl, rows, detailsId) {
      if (!parentEl) return;
      const existing = detailsId ? parentEl.querySelector(`#${detailsId}`) : parentEl.querySelector("details.drawer-tech-details[data-gov-tech]");
      if (existing) existing.remove();
      const valid = (rows || []).filter((pair) => Array.isArray(pair) && pair[0] && pair[1] != null && String(pair[1]).trim() !== "");
      if (!valid.length) return;
      const det = mkEl("details", { className: "drawer-tech-details", "data-gov-tech": "1", id: detailsId || null, style: "margin-top:8px" });
      const sum = mkEl("summary");
      sum.appendChild(mkEl("span", null, valid.length === 1 ? "식별자 참조" : `추적 참조 ID (${valid.length}건)`));
      sum.appendChild(mkEl("span", { className: "drawer-tech-hint" }, "펼쳐서 확인"));
      det.appendChild(sum);
      const list = mkEl("div", { className: "drawer-tech-list" });
      valid.forEach(([k, v]) => {
        const source = String(v);
        const multiline = source.includes("\n");
        const row = mkEl("div", { className: "drawer-tech-row", style: multiline ? "grid-template-columns:minmax(0,1fr);gap:8px" : null });
        row.appendChild(mkEl("span", null, k));
        const codeApi = window.FdaiCodeBlock || window.fdaiCodeHighlight;
        row.appendChild(multiline && codeApi
          ? (typeof codeApi.renderRichContent === "function"
            ? (codeApi.renderRichContent(source, { compact: true, maxHeight: "260px" }) || codeApi.createBlock(source, "", { compact: true, maxHeight: "260px" }))
            : codeApi.createBlock(source, "", { compact: true, maxHeight: "260px" }))
          : mkEl("code", { className: "cell-mono" }, source));
        list.appendChild(row);
      });
      det.appendChild(list);
      parentEl.appendChild(det);
    }

    function openStructuredDrawer(triggerEl) {
      if (!triggerEl) return;
      if (typeof window.fdaiOpenFloatingDrawer === "function") {
        window.fdaiOpenFloatingDrawer(triggerEl);
      } else {
        triggerEl.dispatchEvent(new MouseEvent("click", { bubbles: true }));
      }
    }

    function sanitizeGovJsonValue(val, depth) {
      const d = Number(depth || 0);
      if (d > 6 || val == null) return val;
      if (Array.isArray(val)) return val.slice(0, 200).map((item) => sanitizeGovJsonValue(item, d + 1));
      if (typeof val === "object") {
        const out = {};
        Object.keys(val).forEach((k) => {
          if (/(token|secret|password|authorization|api[_-]?key|credential|cookie|private[_-]?key)/i.test(k)) {
            out[k] = "[REDACTED]";
          } else {
            out[k] = sanitizeGovJsonValue(val[k], d + 1);
          }
        });
        return out;
      }
      return val;
    }

    function govCopyJsonSafe(payload, label, triggerBtn) {
      const safe = sanitizeGovJsonValue(payload, 0);
      const okFeedback = () => {
        if (triggerBtn instanceof Element) {
          const orig = triggerBtn.dataset.origLabel || triggerBtn.textContent || "";
          triggerBtn.dataset.origLabel = orig;
          triggerBtn.textContent = "JSON 복사됨 ✓";
          window.setTimeout(() => { triggerBtn.textContent = triggerBtn.dataset.origLabel || orig; }, 1800);
        }
        if (typeof window.fdaiToast === "function") {
          window.fdaiToast(`${label || "JSON"}을(를) 클립보드에 복사했습니다.`);
        }
      };
      if (typeof window.fdaiCopyJson === "function") {
        try {
          window.fdaiCopyJson(safe, label);
          okFeedback();
          return true;
        } catch (_e) {
          window.__fdaiReportDiag?.("governance", _e);
        }
      }
      try {
        const text = JSON.stringify(safe, null, 2);
        if (navigator.clipboard && typeof navigator.clipboard.writeText === "function") {
          navigator.clipboard.writeText(text).catch((err) => window.__fdaiReportDiag?.("governance", err));
          okFeedback();
          return true;
        }
        const ta = document.createElement("textarea");
        ta.value = text;
        ta.setAttribute("readonly", "");
        ta.style.position = "fixed";
        ta.style.opacity = "0";
        document.body.appendChild(ta);
        ta.select();
        const copied = typeof document.execCommand === "function" && document.execCommand("copy");
        document.body.removeChild(ta);
        if (copied) {
          okFeedback();
          return true;
        }
      } catch (_e) {
        window.__fdaiReportDiag?.("governance", _e);
      }
      return false;
    }

    function govExportRowsCsv(rows, filename, triggerBtn) {
      if (!Array.isArray(rows) || !rows.length) return false;
      const done = () => {
        if (triggerBtn instanceof Element) {
          const orig = triggerBtn.dataset.origLabel || triggerBtn.textContent || "";
          triggerBtn.dataset.origLabel = orig;
          triggerBtn.textContent = "내보냄 ✓";
          window.setTimeout(() => { triggerBtn.textContent = triggerBtn.dataset.origLabel || orig; }, 1800);
        }
      };
      if (typeof window.fdaiExportTableCsv === "function") {
        const ok = window.fdaiExportTableCsv(rows, filename);
        if (ok) done();
        return ok;
      }
      try {
        const esc = (v) => {
          const s = String(v == null ? "" : v).replace(/\r?\n/g, " ").trim();
          return /[",]/.test(s) ? `"${s.replace(/"/g, '""')}"` : s;
        };
        const csv = `\uFEFF${rows.map((r) => r.map(esc).join(",")).join("\r\n")}`;
        const blob = new Blob([csv], { type: "text/csv;charset=utf-8;" });
        const href = URL.createObjectURL(blob);
        const a = document.createElement("a");
        a.href = href;
        a.download = String(filename || "governance-export.csv").replace(/[^a-zA-Z0-9._-]/g, "_");
        document.body.appendChild(a);
        a.click();
        a.remove();
        window.setTimeout(() => URL.revokeObjectURL(href), 1500);
        done();
        return true;
      } catch (_e) {
        window.__fdaiReportDiag?.("governance", _e);
        return false;
      }
    }

    function govPushActivity(entry) {
      if (!entry) return;
      try {
        if (typeof window.fdaiPushActivity === "function") {
          window.fdaiPushActivity(entry);
        }
      } catch (_e) {
        window.__fdaiReportDiag?.("governance", _e);
      }
    }

    function govHighlightInto(el, text, query) {
      if (!el) return;
      const raw = String(text == null ? "" : text);
      const q = String(query || "").trim();
      clearEl(el);
      if (!q) {
        el.textContent = raw;
        return;
      }
      if (typeof window.fdaiHighlightText === "function") {
        try {
          const out = window.fdaiHighlightText(raw, q);
          if (out instanceof Node) {
            el.appendChild(out);
            return;
          }
          if (out && typeof out === "object" && out.nodeType) {
            el.appendChild(out);
            return;
          }
        } catch (_e) {
          window.__fdaiReportDiag?.("governance", _e);
        }
      }
      const low = raw.toLowerCase();
      const qLow = q.toLowerCase();
      let cursor = 0;
      let hit = low.indexOf(qLow, cursor);
      if (hit < 0) {
        el.textContent = raw;
        return;
      }
      const frag = document.createDocumentFragment();
      while (hit >= 0) {
        if (hit > cursor) frag.appendChild(document.createTextNode(raw.slice(cursor, hit)));
        frag.appendChild(mkEl("mark", { className: "gov-search-mark" }, raw.slice(hit, hit + q.length)));
        cursor = hit + q.length;
        hit = low.indexOf(qLow, cursor);
      }
      if (cursor < raw.length) frag.appendChild(document.createTextNode(raw.slice(cursor)));
      el.appendChild(frag);
    }

    function govAttachColumnPicker(tableId, hostId, storageKey) {
      const tbl = document.getElementById(tableId);
      const host = document.getElementById(hostId);
      if (!tbl || !host || host.dataset.govColPickerWired === "1") return;
      host.dataset.govColPickerWired = "1";
      if (typeof window.fdaiAttachColumnPicker === "function") {
        try {
          window.fdaiAttachColumnPicker(tbl, storageKey, host);
          return;
        } catch (_e) {
          window.__fdaiReportDiag?.("governance", _e);
        }
      }
      const headers = Array.from(tbl.querySelectorAll("thead th"));
      if (headers.length < 2) return;
      let hiddenCols = new Set();
      try {
        const saved = window.localStorage.getItem(storageKey);
        if (saved) hiddenCols = new Set(JSON.parse(saved));
      } catch (_e) {
        window.__fdaiReportDiag?.("governance", _e);
      }
      const applyColVis = () => {
        headers.forEach((th, idx) => { th.hidden = hiddenCols.has(idx); });
        tbl.querySelectorAll("tbody tr").forEach((tr) => {
          const tds = Array.from(tr.children);
          if (tds.length === 1 && tds[0].hasAttribute("colspan")) return;
          tds.forEach((td, idx) => { td.hidden = hiddenCols.has(idx); });
        });
      };
      const det = mkEl("details", { className: "gov-filter-popover" });
      det.appendChild(mkEl("summary", { "aria-label": "테이블 표시 컬럼 선택" }, "컬럼 ▾"));
      const menu = mkEl("div", { className: "gov-filter-popover-menu onto-kg-filters", role: "group", "aria-label": "표시 컬럼 선택" });
      headers.forEach((th, idx) => {
        const colName = (th.textContent || `열 ${idx + 1}`).trim();
        const lbl = mkEl("label");
        const cb = mkEl("input", { type: "checkbox", "aria-label": `${colName} 컬럼 표시` });
        cb.checked = !hiddenCols.has(idx);
        if (idx === 0) cb.disabled = true;
        cb.addEventListener("change", () => {
          if (cb.checked) hiddenCols.delete(idx);
          else hiddenCols.add(idx);
          try { window.localStorage.setItem(storageKey, JSON.stringify(Array.from(hiddenCols))); } catch (_e) { window.__fdaiReportDiag?.("governance", _e); }
          applyColVis();
        });
        lbl.appendChild(cb);
        lbl.appendChild(document.createTextNode(colName));
        menu.appendChild(lbl);
      });
      det.appendChild(menu);
      clearEl(host);
      host.appendChild(det);
      applyColVis();
      if (typeof MutationObserver === "function") {
        const tb = tbl.querySelector("tbody");
        if (tb) {
          const mo = new MutationObserver(() => applyColVis());
          mo.observe(tb, { childList: true });
        }
      }
    }

    function govSaveCurrentView(viewKey, defaultLabel, triggerBtn) {
      const entry = {
        key: String(viewKey || "governance"),
        label: String(defaultLabel || document.getElementById("activePanelTitle")?.textContent || "거버넌스 보기"),
        url: `${location.pathname}${location.search}`,
        savedAt: new Date().toISOString()
      };
      const done = () => {
        if (triggerBtn instanceof Element) {
          const orig = triggerBtn.dataset.origLabel || triggerBtn.textContent || "";
          triggerBtn.dataset.origLabel = orig;
          triggerBtn.textContent = "보기 저장됨 ✓";
          window.setTimeout(() => { triggerBtn.textContent = triggerBtn.dataset.origLabel || orig; }, 1800);
        }
        if (typeof window.fdaiToast === "function") {
          window.fdaiToast(`'${entry.label}' 보기를 저장했습니다.`);
        }
        govPushActivity({ domain: "governance", action: "save_view", label: entry.label, url: entry.url, timestamp: entry.savedAt });
      };
      try {
        const sv = window.fdaiSavedViews;
        if (sv && typeof sv.save === "function") {
          sv.save(entry);
          done();
          return true;
        }
        if (typeof sv === "function") {
          sv(entry);
          done();
          return true;
        }
        const raw = window.localStorage.getItem("fdai:saved-views");
        const list = raw ? JSON.parse(raw) : [];
        const next = Array.isArray(list) ? list.filter((x) => x && x.url !== entry.url) : [];
        next.unshift(entry);
        window.localStorage.setItem("fdai:saved-views", JSON.stringify(next.slice(0, 30)));
        done();
        return true;
      } catch (_e) {
        window.__fdaiReportDiag?.("governance", _e);
        return false;
      }
    }

    function govCopyMarkdownSafe(mdText, label, triggerBtn) {
      const text = String(mdText || "").trim();
      if (!text) return false;
      const done = () => {
        if (triggerBtn instanceof Element) {
          const orig = triggerBtn.dataset.origLabel || triggerBtn.textContent || "";
          triggerBtn.dataset.origLabel = orig;
          triggerBtn.textContent = "마크다운 복사됨 ✓";
          window.setTimeout(() => { triggerBtn.textContent = triggerBtn.dataset.origLabel || orig; }, 1800);
        }
        if (typeof window.fdaiToast === "function") {
          window.fdaiToast(`${label || "마크다운 요약"}을(를) 복사했습니다.`);
        }
      };
      if (typeof window.fdaiCopyMarkdown === "function") {
        try {
          window.fdaiCopyMarkdown(text, label);
          done();
          return true;
        } catch (_e) {
          window.__fdaiReportDiag?.("governance", _e);
        }
      }
      try {
        if (navigator.clipboard && typeof navigator.clipboard.writeText === "function") {
          navigator.clipboard.writeText(text).catch((err) => window.__fdaiReportDiag?.("governance", err));
          done();
          return true;
        }
      } catch (_e) {
        window.__fdaiReportDiag?.("governance", _e);
      }
      return false;
    }

    function govExportJsonlSafe(records, filename, triggerBtn) {
      const list = Array.isArray(records) ? records : [];
      if (!list.length) {
        if (typeof window.fdaiToast === "function") window.fdaiToast("내보낼 JSONL 항목이 없습니다.");
        return false;
      }
      const safeRecords = list.map((r) => sanitizeGovJsonValue(r, 0));
      const done = () => {
        if (triggerBtn instanceof Element) {
          const orig = triggerBtn.dataset.origLabel || triggerBtn.textContent || "";
          triggerBtn.dataset.origLabel = orig;
          triggerBtn.textContent = "JSONL ✓";
          window.setTimeout(() => { triggerBtn.textContent = triggerBtn.dataset.origLabel || orig; }, 1800);
        }
        if (typeof window.fdaiToast === "function") {
          window.fdaiToast(`JSONL 파일(${safeRecords.length}건)을 내보냈습니다.`);
        }
      };
      if (typeof window.fdaiExportJsonl === "function") {
        try {
          window.fdaiExportJsonl(safeRecords, filename);
          done();
          return true;
        } catch (_e) {
          window.__fdaiReportDiag?.("governance", _e);
        }
      }
      try {
        const body = `${safeRecords.map((r) => JSON.stringify(r)).join("\n")}\n`;
        const blob = new Blob([body], { type: "application/x-ndjson;charset=utf-8;" });
        const href = URL.createObjectURL(blob);
        const a = document.createElement("a");
        a.href = href;
        a.download = String(filename || "governance-export.jsonl").replace(/[^a-zA-Z0-9._-]/g, "_");
        document.body.appendChild(a);
        a.click();
        a.remove();
        window.setTimeout(() => URL.revokeObjectURL(href), 1500);
        done();
        return true;
      } catch (_e) {
        window.__fdaiReportDiag?.("governance", _e);
        return false;
      }
    }

    function govNotifySafe(payload) {
      if (!payload) return false;
      try {
        if (window.fdaiNotifications && typeof window.fdaiNotifications.push === "function") {
          window.fdaiNotifications.push(payload);
          return true;
        }
      } catch (_e) {
        window.__fdaiReportDiag?.("governance", _e);
      }
      return false;
    }

    function govFormatPercent(val, digits) {
      if (val == null || val === "" || !Number.isFinite(Number(val))) return "미측정";
      const n = Number(val);
      if (typeof window.fdaiFormatPercent === "function") {
        try {
          const out = window.fdaiFormatPercent(n, digits);
          if (out != null && String(out).trim() !== "") return String(out);
        } catch (_e) {
          window.__fdaiReportDiag?.("governance", _e);
        }
      }
      const d = typeof digits === "number" ? digits : (Math.abs(n - Math.round(n)) < 0.05 ? 0 : 1);
      return `${n.toFixed(d)}%`;
    }

    function govFormatNumber(val) {
      if (val == null || val === "" || !Number.isFinite(Number(val))) return "미측정";
      const n = Number(val);
      if (typeof window.fdaiFormatNumber === "function") {
        try {
          const out = window.fdaiFormatNumber(n);
          if (out != null && String(out).trim() !== "") return String(out);
        } catch (_e) {
          window.__fdaiReportDiag?.("governance", _e);
        }
      }
      return n.toLocaleString("ko-KR");
    }

    function govPrintView(title) {
      if (typeof window.fdaiPrintView === "function") {
        try {
          window.fdaiPrintView(title);
          return true;
        } catch (_e) {
          window.__fdaiReportDiag?.("governance", _e);
        }
      }
      try {
        window.print();
        return true;
      } catch (_e) {
        window.__fdaiReportDiag?.("governance", _e);
        return false;
      }
    }

    function govToggleFocusMode(triggerBtn) {
      const app = document.querySelector(".console-app");
      let nextOn = false;
      if (window.fdaiFocusMode && typeof window.fdaiFocusMode.toggle === "function") {
        try {
          const res = window.fdaiFocusMode.toggle();
          nextOn = typeof res === "boolean" ? res : (app?.getAttribute("data-focus-mode") === "1");
        } catch (_e) {
          window.__fdaiReportDiag?.("governance", _e);
        }
      } else if (app) {
        nextOn = app.getAttribute("data-focus-mode") !== "1";
        if (nextOn) app.setAttribute("data-focus-mode", "1");
        else app.removeAttribute("data-focus-mode");
      }
      document.querySelectorAll("[data-gov-focus-toggle]").forEach((btn) => {
        btn.setAttribute("aria-pressed", String(nextOn));
        btn.classList.toggle("is-active", nextOn);
        btn.textContent = nextOn ? "집중 모드 종료" : "집중 모드";
      });
      govPushActivity({ domain: "governance", action: nextOn ? "focus_mode_on" : "focus_mode_off" });
      return nextOn;
    }

    function govAppendScratchpad(title, mdText, triggerBtn) {
      const entryTitle = String(title || "거버넌스 스냅샷");
      const entryBody = String(mdText || "").trim();
      if (!entryBody) return false;
      const done = () => {
        if (triggerBtn instanceof Element) {
          const orig = triggerBtn.dataset.origLabel || triggerBtn.textContent || "";
          triggerBtn.dataset.origLabel = orig;
          triggerBtn.textContent = "메모장 추가됨 ✓";
          window.setTimeout(() => { triggerBtn.textContent = triggerBtn.dataset.origLabel || orig; }, 1800);
        }
        if (typeof window.fdaiToast === "function") {
          window.fdaiToast(`'${entryTitle}' 스냅샷을 메모장에 추가했습니다.`);
        }
        govPushActivity({ domain: "governance", action: "scratchpad_snapshot", title: entryTitle });
      };
      if (window.fdaiScratchpad && typeof window.fdaiScratchpad.appendSnapshot === "function") {
        try {
          window.fdaiScratchpad.appendSnapshot({ title: entryTitle, content: entryBody, domain: "governance", url: location.href });
          done();
          return true;
        } catch (_e) {
          window.__fdaiReportDiag?.("governance", _e);
        }
      }
      try {
        const key = "fdai:scratchpad:notes";
        const prev = window.localStorage.getItem(key) || "";
        const stamp = new Date().toISOString();
        const block = `\n\n### ${entryTitle} (${stamp})\n${entryBody}`;
        window.localStorage.setItem(key, `${prev}${block}`.trim());
        done();
        return true;
      } catch (_e) {
        window.__fdaiReportDiag?.("governance", _e);
        return false;
      }
    }

    function govAddChecklistItem(title, meta, triggerBtn) {
      const cleanTitle = String(title || "거버넌스 운영 점검").trim();
      const item = {
        id: `gov-chk-${Date.now().toString(36)}`,
        title: cleanTitle,
        domain: "governance",
        panel: typeof activeGovernancePanelId === "function" ? activeGovernancePanelId() : "rules",
        url: `${location.pathname}${location.search}`,
        meta: meta && typeof meta === "object" ? sanitizeGovJsonValue(meta, 0) : {},
        done: false,
        createdAt: new Date().toISOString()
      };
      const done = () => {
        if (triggerBtn instanceof Element) {
          const orig = triggerBtn.dataset.origLabel || triggerBtn.textContent || "";
          triggerBtn.dataset.origLabel = orig;
          triggerBtn.textContent = "체크리스트 추가됨 ✓";
          window.setTimeout(() => { triggerBtn.textContent = triggerBtn.dataset.origLabel || orig; }, 1800);
        }
        if (typeof window.fdaiToast === "function") {
          window.fdaiToast(`운영 체크리스트에 추가했습니다: ${cleanTitle}`);
        }
        govPushActivity({ domain: "governance", panel: item.panel, action: "checklist_add", title: cleanTitle });
      };
      if (window.fdaiRunbookChecklist && typeof window.fdaiRunbookChecklist.add === "function") {
        try {
          window.fdaiRunbookChecklist.add(item);
          done();
          return true;
        } catch (_e) {
          window.__fdaiReportDiag?.("governance", _e);
        }
      }
      try {
        const key = "fdai:runbook-checklist";
        const raw = window.localStorage.getItem(key);
        const list = raw ? JSON.parse(raw) : [];
        const next = Array.isArray(list) ? list : [];
        next.unshift(item);
        window.localStorage.setItem(key, JSON.stringify(next.slice(0, 100)));
        done();
        return true;
      } catch (_e) {
        window.__fdaiReportDiag?.("governance", _e);
        return false;
      }
    }

    let cancelGovernanceConfirmation = null;
    let governanceConfirmationSerial = 0;
    function confirmGovernanceAction(trigger, title, impact, isCurrent = () => true) {
      if (cancelGovernanceConfirmation) cancelGovernanceConfirmation();
      const panelAtRequest = activeGovernancePanelId();
      return new Promise((resolve) => {
        const host = trigger?.closest(".insp-card, .panel-view") || document.querySelector(".panel-view:not([hidden])");
        if (!host) {
          showRuleToggleToast("확인 영역을 찾을 수 없어 변경을 중단했습니다.", "sec");
          resolve(false);
          return;
        }
        const bar = mkEl("div", { className: "adv-inline-confirm", id: `gov-confirm-${++governanceConfirmationSerial}`, role: "group", "aria-label": title });
        bar.appendChild(mkEl("strong", { className: "adv-inline-confirm-head" }, title));
        bar.appendChild(mkEl("p", { style: "margin:0;font-size:12.5px;line-height:1.5" }, impact));
        const actions = mkEl("div", { className: "adv-inline-confirm-actions" });
        const confirm = mkEl("button", { type: "button", className: "cs-btn cs-btn-sm cs-btn-accent" }, "영향 확인 후 계속");
        const cancel = mkEl("button", { type: "button", className: "cs-btn cs-btn-sm" }, "취소");
        actions.append(confirm, cancel);
        bar.appendChild(actions);
        let timer = 0;
        let settled = false;
        let confirmationRow = null;
        const finish = (accepted) => {
          if (settled) return;
          settled = true;
          window.clearTimeout(timer);
          cancelGovernanceConfirmation = null;
          bar.remove();
          confirmationRow?.remove();
          if (trigger?.isConnected) trigger.focus({ preventScroll: true });
          resolve(accepted);
        };
        cancelGovernanceConfirmation = () => finish(false);
        confirm.addEventListener("click", () => {
          if (!bar.isConnected || activeGovernancePanelId() !== panelAtRequest || !isCurrent()) {
            showRuleToggleToast("대상 또는 화면 상태가 바뀌어 확인을 취소했습니다. 다시 검토하세요.", "sre");
            finish(false);
            return;
          }
          finish(true);
        });
        cancel.addEventListener("click", () => finish(false));
        bar.addEventListener("keydown", (ev) => {
          if (ev.key === "Escape") { ev.preventDefault(); finish(false); }
        });
        const row = trigger?.closest("tr");
        const toolbar = trigger?.closest(".toolbar-inline");
        if (row) {
          confirmationRow = mkEl("tr");
          const cell = mkEl("td", { colspan: String(row.children.length) });
          cell.appendChild(bar);
          confirmationRow.appendChild(cell);
          row.after(confirmationRow);
        } else if (toolbar && host.contains(toolbar)) {
          toolbar.after(bar);
        } else {
          host.appendChild(bar);
        }
        bar.scrollIntoView({ block: "nearest" });
        confirm.focus({ preventScroll: true });
        timer = window.setTimeout(() => {
          showRuleToggleToast("확인 시간이 만료되어 변경을 취소했습니다.", "neutral");
          finish(false);
        }, 60000);
      });
    }

    function openGovernanceChatDraft(prompt, feedbackId) {
      const feedback = document.getElementById(feedbackId);
      if (typeof window.fdaiOpenChatWithPrompt !== "function") {
        const message = "채팅 연결을 사용할 수 없습니다. 초안은 제출되지 않았습니다.";
        if (feedback) { feedback.textContent = message; feedback.hidden = false; }
        showRuleToggleToast(message, "sec");
        return false;
      }
      window.fdaiOpenChatWithPrompt(prompt);
      if (feedback) {
        feedback.textContent = "채팅 입력에 검토 초안을 준비했습니다. 아직 전송·제출되지 않았으며 정책과 운영 상태는 변경되지 않았습니다.";
        feedback.hidden = false;
      }
      return true;
    }

    function governanceMutationPersisted(payload) {
      const data = payload?.data;
      return payload?.measurement_state === "measured"
        && (payload.persisted === true || payload.pg_persisted === true)
        && payload.read_only_guard !== true && data?.read_only_guard !== true
        && data?.persisted !== false;
    }

    const governanceCodeSources = new WeakMap();
    let governanceHighlightUnavailableReported = false;
    function getGovernanceCodeApi() {
      const api = window.FdaiCodeBlock || window.fdaiCodeHighlight;
      return api && typeof api.createBlock === "function" ? api : null;
    }
    function getGovernanceCodeSource(el) {
      if (!el) return "";
      const code = el.querySelector(":scope > .cs-code-block pre code, :scope > code");
      return code ? code.textContent || "" : el.textContent || "";
    }
    function renderGovCodeHost(target, src, hint, title, maxHeight, extraOpts) {
      const el = typeof target === "string" ? document.getElementById(target) : target;
      if (!el) return;
      const text = String(src ?? "");
      const rawHint = hint !== undefined
        ? hint
        : (el.getAttribute("data-code-lang") || el.getAttribute("data-gov-code-lang") || (el.hasAttribute("data-yaml-preview") ? "yaml" : ""));
      const effectiveHint = rawHint === "auto" ? "" : String(rawHint || "");
      const resolvedTitle = title !== undefined
        ? title
        : (el.getAttribute("data-code-title") || (el.hasAttribute("data-yaml-preview") ? "워크플로 YAML 정의" : ""));
      const resolvedMaxHeight = maxHeight !== undefined
        ? maxHeight
        : (el.getAttribute("data-code-max-height") || (el.hasAttribute("data-gov-code-host") ? "340px" : ""));
      const wantRich = Boolean(extraOpts?.rich || el.hasAttribute("data-code-rich") || el.hasAttribute("data-code-md") || /^(rich|markdown|md)$/i.test(effectiveHint));
      const api = getGovernanceCodeApi();
      if (!api) {
        if (document.readyState !== "loading" && !governanceHighlightUnavailableReported) {
          console.warn("Governance syntax highlighting is unavailable; showing plain source.");
          governanceHighlightUnavailableReported = true;
        }
        governanceCodeSources.delete(el);
        el.textContent = text;
        return;
      }
      const signature = `${wantRich ? "R" : "C"}\u0000${effectiveHint}\u0000${resolvedTitle}\u0000${resolvedMaxHeight}\u0000${text}`;
      if (governanceCodeSources.get(el) === signature && el.querySelector(":scope > .cs-code-block pre code, :scope > .cs-md-doc")) return;
      governanceCodeSources.set(el, signature);
      const opts = Object.assign({ title: resolvedTitle }, extraOpts || {});
      if (resolvedMaxHeight) opts.maxHeight = resolvedMaxHeight;
      if (wantRich && typeof api.renderRichContent === "function") {
        const rendered = api.renderRichContent(text, Object.assign({}, opts, { lang: effectiveHint === "rich" ? "" : effectiveHint }));
        if (rendered) { el.replaceChildren(rendered); return; }
      }
      el.replaceChildren(api.createBlock(text, effectiveHint, opts));
    }
    function enhanceGovernanceCode(root) {
      const api = getGovernanceCodeApi();
      if (!api) return;
      if (typeof api.enhanceAll === "function") api.enhanceAll(root);
      const selector = "pre:not(.cs-code-pre), [data-yaml-preview], [data-gov-code-host]";
      const targets = [];
      if (root instanceof Element && root.matches(selector)) targets.push(root);
      root.querySelectorAll?.(selector).forEach((el) => targets.push(el));
      targets.forEach((el) => {
        if (el.querySelector(":scope > .cs-code-block pre code, :scope > .cs-md-doc")) {
          const existingSig = governanceCodeSources.get(el);
          if (existingSig && existingSig.endsWith(`\u0000${getGovernanceCodeSource(el)}`)) return;
        }
        const src = getGovernanceCodeSource(el);
        const rawHint = el.getAttribute("data-code-lang") || el.getAttribute("data-gov-code-lang") || (el.hasAttribute("data-yaml-preview") ? "yaml" : "");
        const effectiveHint = rawHint === "auto" ? "" : rawHint;
        const title = el.getAttribute("data-code-title") || (el.hasAttribute("data-yaml-preview") ? "워크플로 YAML 정의" : "");
        if (el.tagName === "PRE") {
          const host = mkEl("div", { className: "gov-code-host", id: el.id || null, "data-gov-code-host": "", "data-code-lang": rawHint || null, "data-code-title": title || null, style: el.getAttribute("style") || null });
          el.replaceWith(host);
          renderGovCodeHost(host, src, effectiveHint, title, "340px");
        } else {
          renderGovCodeHost(el, src, effectiveHint, title, el.getAttribute("data-code-max-height") || (el.hasAttribute("data-gov-code-host") ? "340px" : ""));
        }
      });
    }
    function wireGovernanceCodeHighlight() {
      enhanceGovernanceCode(document);
      if (document.readyState === "loading") {
        document.addEventListener("DOMContentLoaded", () => enhanceGovernanceCode(document), { once: true });
      }
      const pending = new Set();
      let scheduled = false;
      const selector = "pre:not(.cs-code-pre), [data-yaml-preview], [data-gov-code-host], [data-code-rich], [data-code-md]";
      const skipSubtreeTags = new Set(["TR", "TD", "TH", "SPAN", "OPTION", "LI", "BUTTON", "A", "INPUT", "SELECT", "STRONG", "EM", "SMALL", "IMG", "PATH", "G", "CIRCLE", "RECT", "LINE", "TEXT"]);
      const observer = new MutationObserver((records) => {
        records.forEach((record) => {
          const target = record.target instanceof Element ? record.target : record.target.parentElement;
          const codeHost = target?.closest(selector);
          if (codeHost) pending.add(codeHost);
          record.addedNodes.forEach((node) => {
            if (!(node instanceof Element)) return;
            if (node.matches(selector)) {
              pending.add(node);
              return;
            }
            if (skipSubtreeTags.has(node.tagName) || !node.firstElementChild) return;
            node.querySelectorAll(selector).forEach((el) => pending.add(el));
          });
        });
        if (!pending.size || scheduled) return;
        scheduled = true;
        window.requestAnimationFrame(() => {
          scheduled = false;
          pending.forEach((root) => { if (root.isConnected) enhanceGovernanceCode(root); });
          pending.clear();
        });
      });
      observer.observe(document.body, { childList: true, characterData: true, subtree: true });
    }

    function shimmerBorder(el, ms) {
      if (typeof govPrefersReducedMotion === "function" && govPrefersReducedMotion()) return;
      if (el && isGovernanceLiveMode() && window.fdaiV1Shimmer && typeof window.fdaiV1Shimmer.border === "function") {
        window.fdaiV1Shimmer.border(el, ms || 1100);
      }
    }
    function shimmerBg(el, ms) {
      if (typeof govPrefersReducedMotion === "function" && govPrefersReducedMotion()) return;
      if (el && isGovernanceLiveMode() && window.fdaiV1Shimmer && typeof window.fdaiV1Shimmer.bg === "function") {
        window.fdaiV1Shimmer.bg(el, ms || 1100);
      }
    }
    function shimmerPulse(el, ms) {
      if (typeof govPrefersReducedMotion === "function" && govPrefersReducedMotion()) return;
      if (el && isGovernanceLiveMode() && window.fdaiV1Shimmer && typeof window.fdaiV1Shimmer.pulse === "function") {
        window.fdaiV1Shimmer.pulse(el, ms || 1150);
      }
    }
    function shimmerStream(el, on) {
      const reduced = typeof govPrefersReducedMotion === "function" && govPrefersReducedMotion();
      if (el && window.fdaiV1Shimmer && typeof window.fdaiV1Shimmer.markStreaming === "function") {
        window.fdaiV1Shimmer.markStreaming(el, Boolean(on && !reduced && isGovernanceLiveMode()));
      }
    }

    /* Block fdai-console-shell.js mock-hardcoded search & lineage controllers before defer runs;
       governance.html provides mode-aware Live/Sample implementations below. */
    (function claimGovernanceShellHooks() {
      const ontoSearch = document.getElementById("ontoInstSearch");
      if (ontoSearch) ontoSearch.dataset.searchWired = "1";
      const archSearch = document.getElementById("archResSearch");
      if (archSearch) archSearch.dataset.searchWired = "1";
      const linSearch = document.getElementById("linResSearch");
      if (linSearch) linSearch.dataset.linWired = "1";
    })();

    /* Capture pristine static Sample DOM snapshots BEFORE any Live neutralization runs. */
    const SAMPLE_DOM_SNAPSHOTS = {};
    const SAMPLE_SUB_OPTIONS = [];
    (function captureInitialSampleDom() {
      const subSel = document.querySelector("select[data-sub-filter]");
      if (subSel) {
        Array.from(subSel.options).forEach((o) => {
          SAMPLE_SUB_OPTIONS.push({ value: o.value, text: o.textContent || "" });
        });
      }
      const snapSel = (key, selector) => {
        const node = document.querySelector(selector);
        if (node) SAMPLE_DOM_SNAPSHOTS[key] = Array.from(node.childNodes).map((c) => c.cloneNode(true));
      };
      const snapAttr = (key, selector, attrs) => {
        const node = document.querySelector(selector);
        if (!node) return;
        const bag = {};
        attrs.forEach((a) => { bag[a] = node.getAttribute(a); });
        SAMPLE_DOM_SNAPSHOTS[key] = bag;
      };
      [
        "trust-routing",
        "ontology",
        "scope",
        "blast-radius",
        "promotion-gates",
        "knowledge",
        "github",
        "gitlab",
        "azure-devops",
        "documents"
      ].forEach((pid) => {
        snapSel(`stat:${pid}`, `.panel-view[data-panel-id="${pid}"] .stat-strip`);
      });
      snapSel("trust:card", '.panel-view[data-panel-id="trust-routing"] .surface-card');
      snapSel("trust:aside", '.panel-view[data-panel-id="trust-routing"] aside.wb-col-inspector');
      snapSel("onto:badge", "#govOntologyIntegrityBadge");
      snapSel("onto:instTree", '.panel-view[data-panel-id="ontology"] [data-tree-mode="instance"]');
      snapSel("onto:linTree", '.panel-view[data-panel-id="ontology"] [data-tree-mode="lineage"]');
      snapSel("onto:schemaPane", '.panel-view[data-panel-id="ontology"] [data-graph-view-pane="schema"]');
      snapSel("onto:instCoverage", "#ontoInstCoverage");
      snapSel("onto:inst3ZoneHead", "#ontoInst3ZoneHead");
      snapSel("onto:instSvg", '.panel-view[data-panel-id="ontology"] [data-graph-view-pane="instance"] svg.graph-canvas-svg');
      snapSel("onto:instTimeline", '.panel-view[data-panel-id="ontology"] .inst-timeline');
      snapSel("onto:semantic", '.panel-view[data-panel-id="ontology"] [data-graph-view-pane="semantic"] .semantic-bands');
      snapSel("onto:foot", '.panel-view[data-panel-id="ontology"] .graph-canvas-foot');
      snapSel("onto:aside", "#ontoDetailInspector");
      snapSel("scope:tbody", '.panel-view[data-panel-id="scope"] table.cs-table tbody');
      snapSel("scope:policyBadge", "#scopePolicyBadge");
      snapSel("scope:subSel", "#scopeDraftSub");
      snapSel("blast:hopGroup", '.panel-view[data-panel-id="blast-radius"] [role="group"][aria-label="영향 반경 깊이"]');
      snapSel("blast:toolbarBadge", "#blastToolbarBadge");
      snapSel("blast:tree", "#blastTargetListHost");
      snapSel("blast:svg", '.panel-view[data-panel-id="blast-radius"] svg.graph-canvas-svg');
      snapSel("blast:foot", "#blastCanvasFoot");
      snapSel("blast:aside", '.panel-view[data-panel-id="blast-radius"] aside.wb-col-inspector');
      snapSel("promo:filters", '.panel-view[data-panel-id="promotion-gates"] [role="group"][aria-label="심사 상태 필터"]');
      snapSel("promo:list", "#govPromoList");
      snapSel("promo:history", "#promoAuditHistory");
      snapSel("wf:select", "#wfTemplateSelect");
      snapSel("wf:tree", '.panel-view[data-panel-id="workflow-builder"] .graph-tree');
      snapSel("wf:aside", '.panel-view[data-panel-id="workflow-builder"] aside.wb-col-inspector');
      snapAttr("wf:dryRunBtn", "#wfDryRunBtn", ["data-drawer-title", "data-drawer-meta", "data-drawer-facts", "data-drawer-body"]);
      snapAttr("wf:prGuideBtn", "#wfPrGuideBtn", ["data-drawer-title", "data-drawer-meta", "data-drawer-facts", "data-drawer-body"]);
      snapSel("knowledge:sourceGrid", '.panel-view[data-panel-id="knowledge"] .gov-source-grid');
      snapSel("knowledge:tbody", '.panel-view[data-panel-id="knowledge"] table.cs-table tbody');
      snapSel("github:listHead", '.panel-view[data-panel-id="github"] .wb-list-head strong');
      snapSel("github:listBody", '.panel-view[data-panel-id="github"] .wb-list-body');
      snapSel("github:centerHead", '.panel-view[data-panel-id="github"] .wb-center-head');
      snapSel("github:centerBody", '.panel-view[data-panel-id="github"] .wb-center-body');
      snapSel("gitlab:card", '.panel-view[data-panel-id="gitlab"] section.surface-card');
      snapSel("ado:card", '.panel-view[data-panel-id="azure-devops"] section.surface-card');
      snapSel("docs:rail", '.panel-view[data-panel-id="documents"] .gov-rail-group');
    })();

    function bindRowKeyboardActivation(containerId, rowSelector) {
      const el = document.getElementById(containerId);
      if (!el) return;
      el.addEventListener("keydown", (e) => {
        if (e.key !== "Enter" && e.key !== " ") return;
        const target = e.target;
        if (!(target instanceof Element)) return;
        const row = target.closest(rowSelector);
        if (!row) return;
        e.preventDefault();
        row.dispatchEvent(new MouseEvent("click", { bubbles: true }));
      });
    }

