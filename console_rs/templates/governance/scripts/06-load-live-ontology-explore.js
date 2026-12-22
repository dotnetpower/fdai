    function isPassiveOntologyContainer(rtRaw) {
      const low = String(rtRaw || "").toLowerCase();
      return low.includes("resourcegroup")
        || low.includes("resource-group")
        || low === "subscription"
        || low.includes("/subscriptions")
        || low.includes("roleassignment")
        || low.includes("role-assignment");
    }

    const ONTO_PRIORITY_TIER4 = new Set([
      "authorization.role-assignment",
      "roleassignment",
      "inventory.delta"
    ]);
    const ONTO_PRIORITY_TIER3 = new Set([
      "disk",
      "network.interface",
      "network.public-ip",
      "network.private-dns-zone-link",
      "network.private-dns-zone-group",
      "compute.vm-extension",
      "compute.vm-run-command",
      "compute.vm-shutdown-schedule",
      "compute.image",
      "compute.gallery-image",
      "compute.gallery-image-version",
      "compute.image-gallery"
    ]);
    const ONTO_PRIORITY_TIER0 = new Set([
      "kubernetes-cluster",
      "kubernetes-node-pool",
      "compute.vm",
      "compute.vm-scale-set",
      "compute.container-app",
      "compute.container-app-environment",
      "compute.container-app-job",
      "compute.function",
      "app-service-plan",
      "static-web-app",
      "workflow.logic-app",
      "postgresql-server",
      "object-storage",
      "event-hub",
      "event-grid-topic",
      "container-registry",
      "ai-project",
      "llm-endpoint",
      "llm-model-deployment",
      "managed-sre-agent",
      "secret-store",
      "api-gateway",
      "network.load-balancer",
      "network.firewall",
      "communication-service",
      "email-service",
      "email-domain",
      "microsoft.codesigning/codesigningaccounts"
    ]);
    const ONTO_PRIORITY_TIER1 = new Set([
      "network.vnet",
      "network.subnet",
      "network.nsg",
      "network.firewall-policy",
      "network.nat-gateway",
      "network.bastion-host",
      "network.private-endpoint",
      "network.route-table",
      "network.dns-zone",
      "network.private-dns-zone",
      "network.registered-domain",
      "log-workspace",
      "application-insights",
      "anomaly-alert-rule",
      "action-group",
      "data-collection-rule",
      "observability.network-monitor"
    ]);

    function isSubscriptionCenter(centerItem) {
      if (!centerItem) return false;
      if (centerItem === true || centerItem.centerIsSubscription === true) return true;
      const rt = String(centerItem.resource_type || centerItem.object_type || "").trim().toLowerCase();
      if (rt === "subscription" || rt.endsWith("/subscriptions")) return true;
      const cid = String(centerItem.id || "").trim().toLowerCase();
      return cid.startsWith("scope-") && !cid.includes("/");
    }

    function workloadHubPriority(rtRaw, ctx) {
      const low = String(rtRaw || "").trim().toLowerCase();
      if (
        ONTO_PRIORITY_TIER4.has(low)
        || low.startsWith("arm.resourcechange.")
        || low.includes("role-assignment")
        || low.includes("roleassignment")
      ) return 4;
      if (
        ONTO_PRIORITY_TIER3.has(low)
        || /(microsoft\.compute\/disks|networkinterfaces|publicipaddresses|virtualnetworklinks|privatednszonegroups|virtualmachines\/extensions)/.test(low)
      ) return 3;
      if (
        isSubscriptionCenter(ctx)
        && (low === "resource-group" || low === "resourcegroup" || low.endsWith("/resourcegroups"))
      ) return 0;
      if (
        ONTO_PRIORITY_TIER0.has(low)
        || /(virtualmachines|managedclusters|storageaccounts|keyvault|dbforpostgresql|sql|cosmos|redis|applicationgateways|apimanagement|frontdoor)/.test(low)
      ) return 0;
      if (
        ONTO_PRIORITY_TIER1.has(low)
        || /(virtualnetworks|subnets|networksecuritygroups|firewallpolicies|natgateways|bastionhosts|privateendpoints|routetables|dnszones|privatednszones|operationalinsights|insights\/components|metricalerts|actiongroups|datacollectionrules)/.test(low)
      ) return 1;
      return 2;
    }

    function ontologyLinkPriority(linkTypeRaw, centerIsSub) {
      const lt = String(linkTypeRaw || "").trim().toLowerCase();
      if (centerIsSub) {
        if (lt === "contains") return 0;
        if (lt === "attached_to") return 1;
        if (lt === "depends_on") return 2;
        if (lt === "peered_with") return 3;
        if (lt === "routes_to") return 4;
        if (lt === "authorization_targets") return 9;
        return 5;
      }
      if (lt === "attached_to") return 0;
      if (lt === "depends_on") return 1;
      if (lt === "peered_with") return 2;
      if (lt === "routes_to") return 3;
      if (lt === "contains") return 4;
      if (lt === "authorization_targets") return 9;
      return 5;
    }

    function prioritizeOntologyNeighbors(items, centerItem) {
      const list = Array.isArray(items) ? items.slice() : [];
      if (list.length <= 1) return list;
      const centerIsSub = isSubscriptionCenter(centerItem);
      const itemLinkPrio = (it) => {
        const rels = Array.isArray(it?._rels) && it._rels.length
          ? it._rels
          : [it?.link_type || it?.rel || ""];
        return rels.reduce((best, r) => Math.min(best, ontologyLinkPriority(r, centerIsSub)), 99);
      };
      const itemName = (it) => String(it?.display_name || it?.name || it?.other || it?.id || "").toLowerCase();
      return list.sort((a, b) => {
        const pa = workloadHubPriority(a?.resource_type || a?.object_type || a?.other, centerItem);
        const pb = workloadHubPriority(b?.resource_type || b?.object_type || b?.other, centerItem);
        if (pa !== pb) return pa - pb;
        const la = itemLinkPrio(a);
        const lb = itemLinkPrio(b);
        if (la !== lb) return la - lb;
        return itemName(a).localeCompare(itemName(b));
      });
    }

    function selectDiverseTopNeighbors(sortedItems, limit, centerItem) {
      const list = Array.isArray(sortedItems) ? sortedItems : [];
      const cap = Math.max(0, Number(limit || 0));
      if (!cap || list.length <= cap) return list.slice(0, cap || list.length);
      const pickedIdx = new Set();
      const seenTypes = new Set();
      for (let i = 0; i < list.length && pickedIdx.size < cap; i++) {
        const it = list[i];
        const rtRaw = it?.resource_type || it?.object_type || it?.other || "";
        const prio = workloadHubPriority(rtRaw, centerItem);
        if (prio > 1) continue;
        const typeKey = String(rtRaw || "unknown").trim().toLowerCase();
        if (!seenTypes.has(typeKey)) {
          seenTypes.add(typeKey);
          pickedIdx.add(i);
        }
      }
      const nameTypeCounts = new Map();
      const ntKey = (it) => `${String(it?.display_name || it?.name || "").trim().toLowerCase()}|${String(it?.resource_type || it?.object_type || "").trim().toLowerCase()}`;
      pickedIdx.forEach((idx) => { const k = ntKey(list[idx]); nameTypeCounts.set(k, (nameTypeCounts.get(k) || 0) + 1); });
      for (let i = 0; i < list.length && pickedIdx.size < cap; i++) {
        if (pickedIdx.has(i)) continue;
        const k = ntKey(list[i]);
        if ((nameTypeCounts.get(k) || 0) >= 2) continue;
        pickedIdx.add(i);
        nameTypeCounts.set(k, (nameTypeCounts.get(k) || 0) + 1);
      }
      for (let i = 0; i < list.length && pickedIdx.size < cap; i++) {
        if (!pickedIdx.has(i)) pickedIdx.add(i);
      }
      return Array.from(pickedIdx).sort((a, b) => a - b).map((idx) => list[idx]);
    }

    function syncOntoInstHubSelector(suggestedHubs, currentCenter) {
      const sel = document.getElementById("ontoInstHubSelect");
      if (!sel) return;
      const isEn = isGovEnglishLocale();
      let hubs = Array.isArray(suggestedHubs) && suggestedHubs.length ? suggestedHubs.slice() : [];
      if (!hubs.length && Array.isArray(liveOntologyItems) && liveOntologyItems.length) {
        const sorted = liveOntologyItems
          .filter((it) => it && it.id && !String(it.resource_type || "").toLowerCase().includes("roleassignment"))
          .slice()
          .sort((a, b) => workloadHubPriority(a.resource_type || a.object_type) - workloadHubPriority(b.resource_type || b.object_type));
        hubs = sorted.slice(0, 18).map((it) => {
          const rt = String(it.resource_type || it.object_type || "Resource");
          return {
            id: String(it.id),
            name: String(it.display_name || it.name || shortRefName(it.id)),
            resource_type: rt,
            resource_type_ko: hResourceType(rt),
            resource_group: String(it.resource_group || ""),
            link_count: null,
            is_container: isPassiveOntologyContainer(rt)
          };
        });
      }
      if (!hubs.length) {
        sel.hidden = true;
        return;
      }
      const workloads = hubs.filter((h) => !h.is_container).slice(0, 10);
      const containers = hubs.filter((h) => h.is_container).slice(0, 8);
      clearEl(sel);
      if (currentCenter && currentCenter.id && !hubs.some((h) => h.id === currentCenter.id)) {
        const curName = String(currentCenter.display_name || currentCenter.name || shortRefName(currentCenter.id));
        const curRt = hResourceType(currentCenter.resource_type || currentCenter.object_type || "");
        const opt = mkEl("option", { value: String(currentCenter.id) }, `${curName} (${curRt})`);
        opt.selected = true;
        sel.appendChild(opt);
      }
      if (workloads.length) {
        const grp = mkEl("optgroup", { label: isEn ? "Core Workload Hubs" : "핵심 워크로드 허브" });
        const wlNameCounts = new Map();
        workloads.forEach((h) => {
          const baseName = String(h.name || shortRefName(h.id));
          wlNameCounts.set(baseName, (wlNameCounts.get(baseName) || 0) + 1);
        });
        workloads.forEach((h) => {
          const baseName = String(h.name || shortRefName(h.id));
          const dupTag = (wlNameCounts.get(baseName) || 0) > 1
            ? ` · ${h.resource_group || String(h.id).slice(-6)}`
            : "";
          const lk = typeof h.link_count === "number" ? ` · ${h.link_count}` : "";
          const opt = mkEl("option", { value: String(h.id) }, `${baseName}${dupTag} (${h.resource_type_ko || hResourceType(h.resource_type)}${lk})`);
          if (currentCenter && currentCenter.id === h.id) opt.selected = true;
          grp.appendChild(opt);
        });
        sel.appendChild(grp);
      }
      if (containers.length) {
        const grp = mkEl("optgroup", { label: isEn ? "Resource Group Scopes" : "리소스 그룹 경계" });
        containers.forEach((h) => {
          const lk = typeof h.link_count === "number" ? ` · ${h.link_count}` : "";
          const opt = mkEl("option", { value: String(h.id) }, `${h.name || shortRefName(h.id)} (${isEn ? "RG" : "리소스 그룹"}${lk})`);
          if (currentCenter && currentCenter.id === h.id) opt.selected = true;
          grp.appendChild(opt);
        });
        sel.appendChild(grp);
      }
      sel.hidden = false;
      if (!sel.dataset.ontoHubWired) {
        sel.dataset.ontoHubWired = "1";
        sel.addEventListener("change", () => {
          const nextId = sel.value;
          if (!nextId) return;
          if (activeGovernancePanelId() === "ontology") selSetItem(nextId);
          loadLiveOntologyExplore(nextId);
        });
      }
    }

    const ontoAutoRecenterTried = new Set();
    async function loadLiveOntologyExplore(rootId) {
      if (!isGovernanceLiveMode()) return;
      const seq = ++ontoExploreSeq;
      const instPane = document.querySelector('.panel-view[data-panel-id="ontology"] [data-graph-view-pane="instance"]');
      if (instPane) instPane.setAttribute("aria-busy", "true");
      const url = rootId
        ? `/api/v1/governance/ontology/instances/explore?root=${encodeURIComponent(rootId)}&depth=1&limit=150`
        : "/api/v1/governance/ontology/instances/explore?depth=1&limit=150";
      try {
        const res = await govFetchAbortable("onto:explore", url);
        if (seq !== ontoExploreSeq || res?.aborted || !isGovernanceLiveMode()) return;
        if (!res || !res.ok || !res.data || !res.data.data) {
          const errMsg = `온톨로지 중심 노드 탐색 응답 오류 (HTTP ${res?.status || "연결 오류"})`;
          const svgEl = instPane?.querySelector("svg.graph-canvas-svg");
          if (svgEl && svgEl.children.length <= 1) {
            clearEl(svgEl);
            svgEl.appendChild(mkSvgEl("text", { x: "580", y: "235", "text-anchor": "middle", "font-size": "13", fill: "var(--sig-sec-text)" }, errMsg));
          }
          setGovPanelInlineNotice(
            "ontology",
            "error",
            "온톨로지 중심 노드 탐색 응답을 불러오지 못했습니다",
            `응답 코드: ${res?.status || "연결 오류"} · 잠시 후 다시 시도하세요.`,
            { onRetry: () => loadLiveOntologyExplore(rootId) }
          );
          return;
        }
        setGovPanelInlineNotice("ontology", "clear");
        const d = res.data.data;
        const nodes = Array.isArray(d.nodes) ? d.nodes : [];
        const edges = Array.isArray(d.edges) ? d.edges : [];
        const byId = new Map();
        nodes.forEach((n) => { if (n && n.id) byId.set(n.id, n); });
        const rootObj = d.root && typeof d.root === "object" ? d.root : null;
        const rootKey = rootObj && rootObj.id ? String(rootObj.id) : String(d.root || rootId || "");
        if (nodes.length === 0 && !rootObj && rootId && !ontoAutoRecenterTried.has(rootId)) {
          ontoAutoRecenterTried.add(rootId);
          loadLiveOntologyExplore("");
          return;
        }
        const rawCenter = (rootKey && byId.get(rootKey))
          || rootObj
          || (rootId && liveOntologyItems.find((x) => x.id === rootId))
          || nodes[0]
          || liveOntologyItems[0];
        if (!rawCenter) return;
        const knownCenter = liveOntologyItems.find((x) => x && x.id === rawCenter.id);
        const center = knownCenter ? Object.assign({}, knownCenter, rawCenter) : rawCenter;
        // If initial auto-selection (no explicit rootId) landed on a passive container (e.g. ResourceGroup),
        // prefer the highest-priority core workload hub automatically so operators see live workload topology first.
        if (!rootId && isPassiveOntologyContainer(center.resource_type || center.object_type) && !ontoAutoRecenterTried.has(center.id)) {
          const suggestedWorkload = Array.isArray(d.suggested_hubs)
            ? d.suggested_hubs.find((h) => h && h.id && !h.is_container)
            : null;
          const fallbackWorkload = suggestedWorkload || (Array.isArray(liveOntologyItems)
            ? liveOntologyItems
                .filter((it) => it && it.id && !isPassiveOntologyContainer(it.resource_type || it.object_type))
                .slice()
                .sort((a, b) => workloadHubPriority(a.resource_type || a.object_type) - workloadHubPriority(b.resource_type || b.object_type))[0]
            : null);
          if (fallbackWorkload && fallbackWorkload.id && fallbackWorkload.id !== center.id && !ontoAutoRecenterTried.has(fallbackWorkload.id)) {
            ontoAutoRecenterTried.add(center.id);
            ontoAutoRecenterTried.add(fallbackWorkload.id);
            loadLiveOntologyExplore(fallbackWorkload.id);
            return;
          }
        }
        const overlayTop = instPane?.querySelector(".onto-inst-overlay-top");
        let fbNotice = document.getElementById("ontoInstFallbackNotice");
        if (d.root_not_found && d.requested_root && overlayTop) {
          if (!fbNotice) {
            fbNotice = mkEl("div", { id: "ontoInstFallbackNotice", className: "onto-inst-fallback-notice", role: "status" });
            overlayTop.insertBefore(fbNotice, overlayTop.firstChild);
          }
          clearEl(fbNotice);
          const isEn = isGovEnglishLocale();
          const reqShort = shortRefName(String(d.requested_root));
          const resolvedNm = String(center.display_name || center.name || shortRefName(center.id));
          const isAnc = d.root_selection_reason === "resolved_to_ancestor";
          fbNotice.appendChild(mkEl("span", { className: "cs-dot", style: "background:var(--sig-auto);flex:0 0 auto" }));
          fbNotice.appendChild(mkEl(
            "span",
            { style: "min-width:0;overflow-wrap:anywhere" },
            isEn
              ? `Requested resource (${reqShort}) is no longer in the active ontology ledger; showing relationships for ${isAnc ? "parent resource group" : "connected workload hub"} (${resolvedNm}).`
              : `요청한 리소스(${reqShort})가 현재 활성 온톨로지 원장에 없어(종료·만료된 리소스) ${isAnc ? "상위 리소스 그룹" : "연결된 핵심 워크로드"}(${resolvedNm})의 관계도를 표시합니다.`
          ));
          fbNotice.hidden = false;
        } else if (fbNotice) {
          fbNotice.hidden = true;
        }
        syncOntoInstHubSelector(d.suggested_hubs, center);
        const incoming = [];
        const outgoing = [];
        const inMap = new Map();
        const outMap = new Map();
        edges.forEach((e) => {
          const srcId = String(e?.source || e?.from_id || e?.from || "");
          const dstId = String(e?.target || e?.to_id || e?.to || "");
          const relName = String(e?.link_type || e?.name || e?.kind || "linked");
          if (dstId === center.id && srcId && srcId !== center.id) {
            const existing = inMap.get(srcId);
            if (existing) {
              if (!existing._rels.includes(relName)) {
                existing._rels.push(relName);
                existing.link_type = existing._rels.join(" · ");
              }
            } else {
              const n = byId.get(srcId) || liveOntologyItems.find((x) => x && x.id === srcId) || { id: srcId, name: shortRefName(srcId) };
              const entry = { ...n, link_type: relName, _rels: [relName] };
              inMap.set(srcId, entry);
              incoming.push(entry);
            }
          } else if (srcId === center.id && dstId && dstId !== center.id) {
            const existing = outMap.get(dstId);
            if (existing) {
              if (!existing._rels.includes(relName)) {
                existing._rels.push(relName);
                existing.link_type = existing._rels.join(" · ");
              }
            } else {
              const n = byId.get(dstId) || liveOntologyItems.find((x) => x && x.id === dstId) || { id: dstId, name: shortRefName(dstId) };
              const entry = { ...n, link_type: relName, _rels: [relName] };
              outMap.set(dstId, entry);
              outgoing.push(entry);
            }
          }
        });
        const isTruncated = d.complete === false || Boolean(d.truncation_reason);
        window.__ontoExploreLatest = {
          root: d.root || center,
          key_properties: Array.isArray(d.key_properties) ? d.key_properties : [],
          recorded_state: d.recorded_state || null,
          governance_context: d.governance_context || null,
          applicable_actions: Array.isArray(d.applicable_actions) ? d.applicable_actions : [],
          recent_activity: Array.isArray(d.recent_activity) ? d.recent_activity : []
        };
        renderOntology3ZoneSvg(center, incoming, outgoing, liveOntologyTotalRes, liveOntologyLinkCnt, {
          truncated: isTruncated,
          resetLimits: true,
          exploreData: window.__ontoExploreLatest
        });
        updateOntologyInspectorForNode(center, {
          roleLabel: "중심 리소스",
          isCenter: true,
          exploreData: window.__ontoExploreLatest
        });
        shimmerBg(document.getElementById("ontoInstCoverage"), 900);
      } finally {
        if (instPane && seq === ontoExploreSeq) instPane.setAttribute("aria-busy", "false");
      }
    }

    function humanizeSchemaTypeKo(rawName) {
      const s = String(rawName || "").trim();
      const map = {
        Resource: "클라우드 리소스",
        ResourceType: "리소스 유형",
        ResourceClass: "리소스 분류",
        Property: "리소스 속성",
        ActionType: "조치 유형",
        Framework: "보안·운영 프레임워크",
        FrameworkControl: "프레임워크 통제 기준",
        ControlObjective: "통제 목표",
        Rule: "탐지 운영 규칙",
        RuleObjectiveBinding: "규칙-목표 매핑",
        PolicyArtifact: "정책 기준 자료",
        BenchmarkValidation: "벤치마크 검증",
        DiagnosticMechanism: "진단 메커니즘",
        SignalType: "관측 신호 유형",
        Incident: "장애 인시던트",
        Alert: "모니터링 알림",
        AlertRule: "알림 규칙",
        ChangeRecord: "변경 이력",
        Deployment: "배포 레코드",
        ApprovalRequest: "승인 요청",
        AccessGrant: "접근 권한 부여",
        PromotionGate: "승격 게이트",
        Workflow: "자동화 워크플로",
        Agent: "판테온 에이전트",
        ReviewCase: "검토 케이스",
        ReviewCheck: "검토 점검",
        Scope: "관리 범위",
        Subscription: "클라우드 구독",
        ResourceGroup: "리소스 그룹",
        Vulnerability: "보안 취약점",
        Finding: "탐지 결과",
        Evidence: "감사 증거",
        AuditRecord: "운영 이력 레코드",
        SLO: "서비스 수준 목표",
        CostItem: "비용 항목",
        CapacityForecast: "용량 예측",
        CapacityGraduationRecommendation: "용량 승격 권고",
        Change: "변경 작업",
        CostAnomaly: "비용 이상 징후",
        CostObservation: "비용 관측",
        ConfigurationDriftCheck: "구성 드리프트 점검",
        ConfigurationDriftEvidence: "구성 드리프트 근거",
        ConfigurationDriftFinding: "구성 드리프트 탐지",
        ConfigurationDrift: "구성 드리프트",
        DiagnosticFinding: "진단 탐지 결과",
        DiagnosticEvidence: "진단 근거",
        Observation: "관측 기록",
        ObservedOutcome: "관측된 실행 결과",
        Process: "운영 프로세스",
        Principal: "보안 주체",
        Workload: "운영 워크로드",
        BusinessCapability: "비즈니스 역량",
        BusinessService: "비즈니스 서비스",
        Ownership: "소유권 · 책임 매핑",
        Conversation: "운영 대화 세션",
        ConversationPolicy: "대화 정책",
        Environment: "운영 환경",
        EquivalenceValidationReceipt: "동등성 검증 영수증",
        ExecutionProfile: "실행 프로필",
        ExpectedEffect: "예상 효과",
        Experiment: "검증 실험",
        Forecast: "운영 예측",
        HandoffEscalation: "인계 · 에스컬레이션",
        Issue: "운영 이슈",
        Pattern: "운영 패턴",
        ProspectiveLineage: "예상 데이터 계통",
        ProviderPermissionSet: "공급자 권한 집합",
        PythonTask: "분석 태스크",
        RecoveryObjective: "복구 목표",
        SizingRecommendation: "적정 규모 권고",
        Turn: "대화 턴",
        UserMemoryFact: "운영 기억 항목",
        UserPreference: "운영자 선호 설정",
        ImpactEnvelope: "영향 반경 범위",
        ServiceObjective: "서비스 수준 목표",
        CostObjective: "비용 목표",
        Budget: "예산 한도",
        Decision: "운영 의사결정",
        DecisionCase: "의사결정 케이스",
        EvidenceArtifact: "운영 증적 자료",
        EvidenceConflict: "증거 충돌 기록",
        CausalHypothesis: "원인 가설",
        RecoveryPlan: "복구 계획",
        ChangeWindow: "변경 허용 창",
        ChangeSummary: "변경 요약",
        ActionOption: "조치 후보안",
        ActionRun: "조치 실행 이력",
        BriefingRun: "브리핑 실행",
        BriefingSubscription: "브리핑 구독",
        WorkflowDefinition: "워크플로 정의",
        WorkflowBinding: "워크플로 바인딩",
        Signal: "관측 신호",
        Approval: "승인 기록",
        SecurityEvent: "보안 이벤트",
        PolicyArtifact: "정책 기준 자료",
        ControlObjective: "통제 목표",
        RuleCandidate: "규칙 후보",
        PostTurnReview: "응답 사후 검토",
        AuthorizationOutcome: "인가 판정 결과",
        AuthorizationRequest: "인가 요청",
        AuthorizationRequirement: "인가 요구사항",
        AuthorizationPolicy: "인가 정책",
        AuthorizationPolicyAssignment: "인가 정책 할당",
        AuthorizationDecision: "인가 결정",
        AuthorizationCapability: "권한 실행 역량",
        AuthorizationObservation: "권한 관측 기록",
        AuthorizationGrant: "권한 승인",
        AuthorizationBoundary: "권한 경계",
        ArchitectureConstraint: "아키텍처 제약 조건",
        AccessGrantRequest: "접근 권한 요청",
        ConfigurationBaseline: "구성 기준선",
        ConfigurationDiff: "구성 변경 차이",
        DiagnosticMechanism: "진단 메커니즘",
        BenchmarkValidation: "벤치마크 검증",
        RuleObjectiveBinding: "규칙-목표 매핑",
        PythonTaskRun: "분석 태스크 실행",
        VmTaskRun: "가상 머신 작업 실행",
        ScopeDraft: "관리 범위 초안",
        SecurityAdvisory: "보안 권고"
      };
      if (map[s]) return map[s];
      if (window.fdaiV1Humanize && typeof window.fdaiV1Humanize.objectType === "function") {
        const res = window.fdaiV1Humanize.objectType(s);
        if (res && res !== s) return res;
      }
      const low = s.toLowerCase();
      if (low.includes("vuln") || low.includes("cve") || low.includes("security")) return `보안 · ${s}`;
      if (low.includes("incident") || low.includes("rca") || low.includes("fault")) return `장애/RCA · ${s}`;
      if (low.includes("alert") || low.includes("metric") || low.includes("signal") || low.includes("telemetry") || low.includes("diag")) return `관측 · ${s}`;
      if (low.includes("rule") || low.includes("policy") || low.includes("control") || low.includes("framework") || low.includes("gate") || low.includes("approval")) return `거버넌스 · ${s}`;
      if (low.includes("action") || low.includes("workflow") || low.includes("remediat") || low.includes("agent") || low.includes("task")) return `실행 · ${s}`;
      return s;
    }

    function iconForSchemaType(rawName) {
      const low = String(rawName || "").toLowerCase();
      // 1. Kubernetes / Compute / Infrastructure specific icons
      if (low.includes("kubernetes") || low.includes("aks") || low.includes("nodepool") || low.includes("node_pool") || low.includes("pod") || low.includes("cluster")) return "/azure-icons/kubernetes-services.svg";
      if (low.includes("vmss") || low.includes("scaleset") || low.includes("scale_set")) return "/azure-icons/vm-scale-sets.svg";
      if (low.includes("virtualmachine") || low.includes("virtual_machine") || low.includes("vm_job") || low.includes("vmjob") || low.includes("compute")) return "/azure-icons/virtual-machine.svg";
      if (low.includes("container") || low.includes("workload")) return "/azure-icons/container-apps.svg";
      if (low.includes("postgres")) return "/azure-icons/postgresql.svg";
      if (low.includes("cosmos")) return "/azure-icons/cosmos-db.svg";
      if (low.includes("mysql")) return "/azure-icons/mysql-server.svg";
      if (low.includes("sql") || low.includes("database") || low.includes("db")) return "/azure-icons/sql-database.svg";
      if (low.includes("redis") || low.includes("cache")) return "/azure-icons/cache-redis.svg";
      if (low.includes("snapshot")) return "/azure-icons/disk-snapshots.svg";
      if (low.includes("storage") || low.includes("blob") || low.includes("disk")) return "/azure-icons/storage-account.svg";
      // 2. Network & Security & Identity
      if (low.includes("waf") || low.includes("shield") || low.includes("guard") || low.includes("defense")) return "/azure-icons/waf-policy.svg";
      if (low.includes("firewall")) return "/azure-icons/firewall.svg";
      if (low.includes("privateendpoint") || low.includes("private_endpoint")) return "/azure-icons/private-endpoint.svg";
      if (low.includes("nsg") || low.includes("securitygroup")) return "/azure-icons/network-security-group.svg";
      if (low.includes("network") || low.includes("vnet") || low.includes("subnet") || low.includes("gateway") || low.includes("route") || low.includes("endpoint") || low.includes("dns")) return "/azure-icons/virtual-network.svg";
      if (low.includes("vuln") || low.includes("cve") || low.includes("secret") || low.includes("vault") || low.includes("key") || low.includes("encrypt")) return "/azure-icons/key-vault.svg";
      if (low.includes("identity") || low.includes("auth") || low.includes("rbac") || low.includes("role") || low.includes("permission") || low.includes("principal") || low.includes("access") || low.includes("sec")) return "/azure-icons/managed-identity.svg";
      if (low.includes("user") || low.includes("steward") || low.includes("operator") || low.includes("owner") || low.includes("preference") || low.includes("memory") || low.includes("team")) return "/azure-icons/users.svg";
      // 3. Cost, Capacity, Forecast, Sizing
      if (low.includes("cost") || low.includes("budget") || low.includes("spend") || low.includes("billing") || low.includes("finops") || low.includes("capacity") || low.includes("forecast") || low.includes("sizing")) return "/azure-icons/managed-grafana.svg";
      // 4. Incidents, Alerts, Drift, Findings, Issues
      if (low.includes("alert") || low.includes("incident") || low.includes("anomaly") || low.includes("drift") || low.includes("finding") || low.includes("issue") || low.includes("failure") || low.includes("outage") || low.includes("conflict") || low.includes("escalation")) return "/azure-icons/alerts.svg";
      // 5. Observation, Telemetry, Metrics, Audit, Evidence
      if (low.includes("observ") || low.includes("signal") || low.includes("metric") || low.includes("diag") || low.includes("monitor") || low.includes("log") || low.includes("telemetry") || low.includes("slo") || low.includes("benchmark") || low.includes("audit") || low.includes("evidence") || low.includes("receipt")) return "/azure-icons/monitor.svg";
      // 6. AI, Agents, Reasoning, RCA, Briefing, Experiments
      if (low.includes("agent") || low.includes("pantheon")) return "/azure-icons/azure-openai.svg";
      if (low.includes("rca") || low.includes("hypothes") || low.includes("causal") || low.includes("experiment") || low.includes("briefing") || low.includes("turn") || low.includes("conversation") || low.includes("semantic")) return "/azure-icons/ai-foundry.svg";
      // 7. Workflows, Actions, Changes, Plans, Recovery, Execution
      if (low.includes("action") || low.includes("workflow") || low.includes("remediat") || low.includes("deploy") || low.includes("task") || low.includes("change") || low.includes("recovery") || low.includes("rollback") || low.includes("plan") || low.includes("execution") || low.includes("binding") || low.includes("run") || low.includes("window")) return "/azure-icons/logic-apps.svg";
      // 8. Governance, Rules, Policies, Controls, Frameworks, Decisions, Approvals
      if (low.includes("rule") || low.includes("policy") || low.includes("control") || low.includes("framework") || low.includes("gate") || low.includes("approval") || low.includes("review") || low.includes("decision") || low.includes("baseline") || low.includes("constraint") || low.includes("exemption") || low.includes("handoff") || low.includes("compliance") || low.includes("capability")) return "/azure-icons/data-collection-rules.svg";
      // 9. Subscriptions, Environments, Scopes, Ontology Resources/Graph
      if (low.includes("subscription") || low.includes("tenant") || low.includes("environment") || low.includes("scope")) return "/azure-icons/subscriptions.svg";
      if (low.includes("resource") || low.includes("topology") || low.includes("graph") || low.includes("lineage") || low.includes("relation") || low.includes("property") || low.includes("classif") || low.includes("pattern") || low.includes("equivalence") || low.includes("prospective")) return "/azure-icons/resource-graph.svg";
      if (low.includes("event") || low.includes("queue") || low.includes("bus") || low.includes("topic")) return "/azure-icons/event-grid-topics.svg";
      return "/azure-icons/resource-groups.svg";
    }

    function classifySchemaCluster(rawName) {
      const low = String(rawName || "").toLowerCase();
      if (low.includes("vuln") || low.includes("sec") || low.includes("cve") || low.includes("access") || low.includes("auth") || low.includes("secret") || low.includes("identity") || low.includes("rbac")) {
        return { key: "security", label: "② 보안 · 취약점 · 접근 통제", color: "#dc2626" };
      }
      if (low.includes("rule") || low.includes("policy") || low.includes("control") || low.includes("framework") || low.includes("gate") || low.includes("approval") || low.includes("audit") || low.includes("scope") || low.includes("exemption") || low.includes("review")) {
        return { key: "governance", label: "③ 거버넌스 · 정책 · 승인", color: "#7c3aed" };
      }
      if (low.includes("alert") || low.includes("signal") || low.includes("metric") || low.includes("diag") || low.includes("observ") || low.includes("telemetry") || low.includes("benchmark") || low.includes("slo") || low.includes("log")) {
        return { key: "observe", label: "④ 관측 · 알림 · 진단", color: "#0284c7" };
      }
      if (low.includes("incident") || low.includes("rca") || low.includes("finding") || low.includes("hypothes") || low.includes("evidence") || low.includes("drift") || low.includes("failure")) {
        return { key: "incident", label: "⑤ 장애 · 원인분석 · 증거", color: "#d97706" };
      }
      if (low.includes("action") || low.includes("workflow") || low.includes("remediat") || low.includes("agent") || low.includes("change") || low.includes("deploy") || low.includes("run") || low.includes("task") || low.includes("plan")) {
        return { key: "execution", label: "⑥ 자율 실행 · 조치 · 에이전트", color: "#059669" };
      }
      return { key: "infra", label: "① 클라우드 인프라 · 리소스", color: "#2563eb" };
    }

    let lastOntoKgSig = "";
    let liveKgFocusMode = "all";
    function renderLiveOntologyKnowledgeGraph(graphData) {
      const svg = document.getElementById("fdaiOntologyKgLiveSvg");
      const kgCanvas = document.getElementById("fdaiOntologyKgCanvas");
      if (!svg) return;
      if (kgCanvas) kgCanvas.hidden = true;
      svg.hidden = false;
      if (!graphData || !Array.isArray(graphData.nodes) || !graphData.nodes.length) {
        lastOntoKgSig = "";
        clearEl(svg);
        svg.appendChild(mkSvgEl("text", { x: "640", y: "320", "text-anchor": "middle", "font-size": "13", fill: "var(--cs-text-soft)" }, "수집된 온톨로지 스키마 그래프가 없습니다."));
        return;
      }

      const rawNodes = graphData.nodes.slice(0, 200);
      const rawEdges = Array.isArray(graphData.edges) ? graphData.edges : [];
      const nodeIds = new Set(rawNodes.map((n) => String(n.id || n.name)));
      const activeFilters = new Set();
      document.querySelectorAll('.panel-view[data-panel-id="ontology"] [data-kg-edge-filter]').forEach((cb) => {
        if (cb.checked) activeFilters.add(cb.getAttribute("data-kg-edge-filter") || "");
      });
      const kgSig = `${liveKgFocusMode}|${rawNodes.length}|${rawEdges.length}|${liveKgSelectedId || ""}|${liveKgZoom}|${Array.from(activeFilters).sort().join(",")}`;
      if (kgSig === lastOntoKgSig && svg.childElementCount > 1) return;
      lastOntoKgSig = kgSig;
      clearEl(svg);

      const focusBtn = document.getElementById("fdaiOntologyKgFocusToggle");
      if (focusBtn) {
        const isEgo = liveKgFocusMode === "ego";
        focusBtn.setAttribute("aria-pressed", String(isEgo));
        focusBtn.textContent = isEgo ? `전체 맵 보기 (${rawNodes.length})` : "선택 중심 포커스";
      }

      const edgeSrc = (e) => String(e?.source || e?.from_type || e?.from_id || "");
      const edgeDst = (e) => String(e?.target || e?.to_type || e?.to_id || "");
      const edgeRel = (e) => String(e?.link_type || e?.name || e?.kind || "links");

      let selfLoopCnt = 0;
      const visibleEdges = rawEdges.filter((e) => {
        const s = edgeSrc(e);
        const t = edgeDst(e);
        if (!nodeIds.has(s) || !nodeIds.has(t)) return false;
        if (s === t) { selfLoopCnt += 1; return false; }
        const ek = String(e.kind || "link_type").toLowerCase();
        if (activeFilters.size > 0 && !activeFilters.has(ek) && !activeFilters.has("link_type")) return false;
        return true;
      });

      const degMap = new Map();
      const adjMap = new Map();
      rawNodes.forEach((n) => {
        const nid = String(n.id || n.name);
        degMap.set(nid, 0);
        adjMap.set(nid, []);
      });
      visibleEdges.forEach((e) => {
        const s = edgeSrc(e), t = edgeDst(e);
        const rel = edgeRel(e);
        degMap.set(s, (degMap.get(s) || 0) + 1);
        degMap.set(t, (degMap.get(t) || 0) + 1);
        adjMap.get(s)?.push({ other: t, rel, dir: "out" });
        adjMap.get(t)?.push({ other: s, rel, dir: "in" });
      });

      // Group ObjectTypes into 6 clean visual Domain Clusters (3 cols x 2 rows)
      const clusterOrder = ["infra", "security", "governance", "observe", "incident", "execution"];
      const clusterMap = new Map();
      rawNodes.forEach((n) => {
        const nid = String(n.id || n.name);
        const cl = classifySchemaCluster(nid);
        if (!clusterMap.has(cl.key)) clusterMap.set(cl.key, { meta: cl, items: [] });
        clusterMap.get(cl.key).items.push(n);
      });
      clusterMap.forEach((entry) => {
        entry.items.sort((a, b) => (degMap.get(String(b.id || b.name)) || 0) - (degMap.get(String(a.id || a.name)) || 0));
      });

      const activeClusters = clusterOrder.filter((k) => clusterMap.has(k)).map((k) => clusterMap.get(k));
      const cCols = 3;
      const cPad = 18;
      const cardW = 162;
      const cardH = 42;
      const innerCols = 3;
      const clusterW = innerCols * (cardW + 8) + 24;
      const maxRowsTop = Math.max(1, ...activeClusters.slice(0, 3).map((c) => Math.ceil(c.items.length / innerCols)));
      const maxRowsBot = Math.max(1, ...activeClusters.slice(3, 6).map((c) => Math.ceil(c.items.length / innerCols)));
      const row0H = 48 + maxRowsTop * (cardH + 7) + 14;
      const row1H = 48 + maxRowsBot * (cardH + 7) + 14;
      const W = cPad * 2 + cCols * clusterW + (cCols - 1) * 20;
      const H = cPad * 2 + row0H + (activeClusters.length > 3 ? (20 + row1H) : 0);
      svg.setAttribute("viewBox", `0 0 ${Math.round(W / liveKgZoom)} ${Math.round(H / liveKgZoom)}`);
      svg.style.width = "100%";
      if (liveKgZoom <= 1.01) {
        svg.style.height = "100%";
        svg.style.maxHeight = "100%";
        svg.style.minHeight = "440px";
        svg.style.aspectRatio = "auto";
      } else {
        svg.style.height = "auto";
        svg.style.maxHeight = "none";
        svg.style.minHeight = "520px";
        svg.style.aspectRatio = `${Math.round(W)} / ${Math.round(H)}`;
      }

      const pos = new Map();
      const clusterRects = [];
      activeClusters.forEach((cl, ci) => {
        const cc = ci % cCols;
        const cr = Math.floor(ci / cCols);
        const cx = cPad + cc * (clusterW + 24);
        const cy = cPad + (cr === 0 ? 0 : row0H + 24);
        const ch = cr === 0 ? row0H : row1H;
        clusterRects.push({ cl, x: cx, y: cy, w: clusterW, h: ch });
        cl.items.forEach((n, ni) => {
          const nid = String(n.id || n.name);
          const ic = ni % innerCols;
          const ir = Math.floor(ni / innerCols);
          const nx = cx + 12 + ic * (cardW + 8) + cardW / 2;
          const ny = cy + 44 + ir * (cardH + 7) + cardH / 2;
          pos.set(nid, { x: nx, y: ny, w: cardW, h: cardH, node: n, cluster: cl.meta });
        });
      });

      if (!liveKgSelectedId || !pos.has(liveKgSelectedId)) {
        liveKgSelectedId = pos.has("Resource") ? "Resource" : (Array.from(pos.keys())[0] || "");
      }
      const connectedIds = new Set([liveKgSelectedId]);
      (adjMap.get(liveKgSelectedId) || []).forEach((r) => connectedIds.add(r.other));

      // 0. Directional arrowhead marker for highlighted Knowledge Graph edges (R064)
      svg.setAttribute("preserveAspectRatio", "xMidYMid meet");
      const kgDefs = mkSvgEl("defs");
      const kgArr = mkSvgEl("marker", { id: "kg-arr-live", markerUnits: "userSpaceOnUse", markerWidth: "9", markerHeight: "9", refX: "7.5", refY: "4.5", orient: "auto" });
      kgArr.appendChild(mkSvgEl("path", { d: "M0 1 L8 4.5 L0 8 L1.8 4.5 Z", fill: "var(--sig-live)" }));
      kgDefs.appendChild(kgArr);
      svg.appendChild(kgDefs);

      if (liveKgFocusMode === "ego" && pos.has(liveKgSelectedId)) {
        const egoRels = adjMap.get(liveKgSelectedId) || [];
        const egoIn = egoRels.filter((r) => r.dir === "in");
        const egoOut = egoRels.filter((r) => r.dir === "out");
        const egoRows = Math.max(egoIn.length, egoOut.length, 2);
        const egoW = 1120;
        const egoH = Math.max(440, 72 + egoRows * 74 + 32);
        svg.setAttribute("viewBox", `0 0 ${Math.round(egoW / liveKgZoom)} ${Math.round(egoH / liveKgZoom)}`);
        svg.style.width = "100%";
        svg.style.height = "auto";
        svg.style.minHeight = "440px";
        svg.style.aspectRatio = `${egoW} / ${egoH}`;
        svg.style.maxHeight = "none";

        const cx = 420, cw = 280, ch = 104;
        const cy = Math.round((egoH - ch) / 2);
        const cMidY = cy + Math.round(ch / 2);
        svg.appendChild(mkSvgEl("text", { x: "30", y: "28", "font-size": "12", "font-weight": "700", fill: "var(--cs-text-soft)" }, `◀ 유입 대상 유형 (${egoIn.length}건)`));
        svg.appendChild(mkSvgEl("text", { x: "560", y: "28", "text-anchor": "middle", "font-size": "12", "font-weight": "700", fill: "var(--sig-live-text)" }, `선택 중심 포커스 (1단계) · 이웃 클릭 시 중심 이동 · 중심 클릭 시 상세`));
        svg.appendChild(mkSvgEl("text", { x: "830", y: "28", "font-size": "12", "font-weight": "700", fill: "var(--cs-text-soft)" }, `유출 대상 유형 (${egoOut.length}건) ▶`));

        const inY0 = Math.max(48, Math.round((egoH - (egoIn.length * 74 - 14)) / 2));
        const outY0 = Math.max(48, Math.round((egoH - (egoOut.length * 74 - 14)) / 2));

        egoIn.forEach((r, idx) => {
          const ny = inY0 + idx * 74 + 28;
          svg.appendChild(mkSvgEl("path", {
            d: `M270 ${ny} C330 ${ny}, 365 ${cMidY}, ${cx - 6} ${cMidY}`,
            fill: "none", stroke: "var(--sig-live)", "stroke-width": "1.6", "stroke-opacity": "0.85",
            "marker-end": "url(#kg-arr-live)", "pointer-events": "none"
          }));
          const mx = 342, my = Math.round(ny * 0.68 + cMidY * 0.32);
          svg.appendChild(mkSvgEl("rect", { x: String(mx - 48), y: String(my - 10), width: "96", height: "20", rx: "4", class: "svg-edge-lbl-bg", "pointer-events": "none" }));
          svg.appendChild(mkSvgEl("text", { x: String(mx), y: String(my + 4), "text-anchor": "middle", class: "svg-edge-lbl-txt", "pointer-events": "none" }, truncateAsciiEllipsis(hLinkType(r.rel), 12)));
        });

        egoOut.forEach((r, idx) => {
          const ny = outY0 + idx * 74 + 28;
          svg.appendChild(mkSvgEl("path", {
            d: `M${cx + cw} ${cMidY} C755 ${cMidY}, 790 ${ny}, 844 ${ny}`,
            fill: "none", stroke: "var(--sig-live)", "stroke-width": "1.6", "stroke-opacity": "0.85",
            "marker-end": "url(#kg-arr-live)", "pointer-events": "none"
          }));
          const mx = 778, my = Math.round(ny * 0.68 + cMidY * 0.32);
          svg.appendChild(mkSvgEl("rect", { x: String(mx - 48), y: String(my - 10), width: "96", height: "20", rx: "4", class: "svg-edge-lbl-bg", "pointer-events": "none" }));
          svg.appendChild(mkSvgEl("text", { x: String(mx), y: String(my + 4), "text-anchor": "middle", class: "svg-edge-lbl-txt", "pointer-events": "none" }, truncateAsciiEllipsis(hLinkType(r.rel), 12)));
        });

        const drawEgoCard = (nid, x, y, w, h, relTxt, isCenter) => {
          const cl = classifySchemaCluster(nid);
          const koName = humanizeSchemaTypeKo(nid);
          const deg = degMap.get(nid) || 0;
          const attrs = {
            class: `graph-node${isCenter ? " is-selected" : ""}`,
            tabindex: "0",
            role: "button",
            "aria-label": `${koName} (${nid})`,
            "data-ut-tip": isCenter ? `${koName} (${nid}) · 클릭해 상세 인스펙터 열기` : `${koName} (${nid}) · 클릭해 이 노드 중심으로 이동`,
            style: "cursor:pointer",
            "data-resource-id": nid,
            "data-kg-live-node": nid
          };
          if (!isCenter) attrs["data-no-float-open"] = "1";
          const g = mkSvgEl("g", attrs);
          g.appendChild(mkSvgEl("rect", { class: "node-hit-area", x: String(x), y: String(y), width: String(w), height: String(h), rx: "8", fill: "transparent", "pointer-events": "all" }));
          g.appendChild(mkSvgEl("rect", { x: String(x), y: String(y), width: String(w), height: String(h), rx: "8", fill: "var(--cs-card)", stroke: isCenter ? "var(--sig-live)" : "var(--cs-hairline)", "stroke-width": isCenter ? "2" : "1" }));
          g.appendChild(mkSvgEl("circle", { cx: String(x + w - 12), cy: String(y + 13), r: "4", fill: cl.color }));
          const icoSz = isCenter ? 26 : 20;
          g.appendChild(mkSvgEl("image", { href: safeAssetPath(iconForSchemaType(nid)), x: String(x + 12), y: String(y + Math.round((h - icoSz) / 2)), width: String(icoSz), height: String(icoSz) }));
          const tx = x + 12 + icoSz + 10;
          g.appendChild(mkSvgEl("text", { x: String(tx), y: String(y + (isCenter ? 36 : 24)), "font-size": isCenter ? "14" : "12.5", "font-weight": "700", fill: "var(--cs-text)" }, truncateAsciiEllipsis(koName, isCenter ? 19 : 16)));
          g.appendChild(mkSvgEl("text", { x: String(tx), y: String(y + (isCenter ? 58 : 44)), "font-size": "12", fill: "var(--cs-text-soft)" }, truncateAsciiEllipsis(isCenter ? `${cl.label} · ${deg}개 연결` : hLinkType(relTxt), isCenter ? 24 : 20)));
          if (isCenter) {
            g.appendChild(mkSvgEl("text", { x: String(tx), y: String(y + 82), "font-size": "12", "font-weight": "600", fill: "var(--sig-live-text)" }, `유입 ${egoIn.length}건 · 유출 ${egoOut.length}건 · 클릭 시 상세`));
          }
          const onEgoPick = (ev) => {
            ev?.stopPropagation?.();
            const getKgAside = () => document.getElementById("ontoKgDetailInspector")
              || document.querySelector('body > aside.wb-col-inspector[data-kg-inspector="1"]')
              || document.querySelector('.panel-view[data-panel-id="ontology"] [data-graph-view-pane="knowledge"] [data-float-inspector="panel"], .panel-view[data-panel-id="ontology"] [data-graph-view-pane="knowledge"] aside.wb-col-inspector, body > aside.wb-col-inspector.is-float-open');
            const openKgAside = () => {
              const kgAside = getKgAside();
              if (kgAside && typeof window.fdaiOpenInlineInspector === "function") window.fdaiOpenInlineInspector(kgAside, g);
              else if (kgAside) { kgAside.classList.add("is-float-open"); kgAside.hidden = false; }
            };
            const updateKgFields = (titleTxt, kindTxt, commTxt, degTxt, techExtra) => {
              const kgAside = getKgAside() || document;
              const setId = (elId, val) => {
                const el = kgAside.querySelector(`#${elId}`) || document.getElementById(elId);
                if (el) el.textContent = String(val);
              };
              setId("ontoKgInspName", titleTxt);
              setId("ontoKgInspKind", kindTxt);
              setId("ontoKgInspComm", commTxt);
              setId("ontoKgInspDeg", degTxt);
              const kgCard = (kgAside.querySelector("#ontoKgInspName") || document.getElementById("ontoKgInspName"))?.closest(".insp-card");
              renderInspectorTechDetails(kgCard, techExtra, "ontoKgTechDetails");
            };
            if (isCenter) {
              updateKgFields(
                `${koName} · 중심 개념`,
                cl.label,
                `중심 포커스 · 유입 ${egoIn.length}건 · 유출 ${egoOut.length}건`,
                `직접 연결 ${deg}개 (유입 ${egoIn.length} · 유출 ${egoOut.length})`,
                [["원본 ObjectType", nid]]
              );
              openKgAside();
              return;
            }
            const relKo = hLinkType(relTxt);
            liveKgSelectedId = nid;
            if (activeGovernancePanelId() === "ontology") selSetItem(`kg:${nid}`);
            renderLiveOntologyKnowledgeGraph(graphData);
            updateKgFields(
              `${koName} (${relKo})`,
              `${cl.label} · ${relKo}`,
              `선택 경로: ${relKo} → ${koName}`,
              `${deg}개 연결 · '${relKo}' 관계 탐색`,
              [
                ["원본 ObjectType", nid],
                ["선택 관계", `${relKo} (${relTxt})`],
                ["클러스터 도메인", cl.label],
                ["설명", String((pos.get(nid)?.node || {}).description || "표준 운영 온톨로지 객체 정의")]
              ]
            );
            openKgAside();
          };
          g.addEventListener("click", onEgoPick);
          g.addEventListener("keydown", (ev) => { if (ev.key === "Enter" || ev.key === " ") { ev.preventDefault(); onEgoPick(ev); } });
          svg.appendChild(g);
        };

        egoIn.forEach((r, idx) => drawEgoCard(r.other, 26, inY0 + idx * 74, 244, 58, r.rel, false));
        drawEgoCard(liveKgSelectedId, cx, cy, cw, ch, "", true);
        egoOut.forEach((r, idx) => drawEgoCard(r.other, 850, outY0 + idx * 74, 244, 58, r.rel, false));
      } else {

      // 1. Draw soft cluster containers first with subtle dimming for non-connected clusters (all nodes rendered)
      clusterRects.forEach(({ cl, x, y, w, h }) => {
        const hasActiveMember = cl.items.some((n) => connectedIds.has(String(n.id || n.name)));
        const cg = mkSvgEl("g", {
          class: "kg-cluster-hull",
          "data-kg-cluster": cl.meta.key,
          style: `opacity:${hasActiveMember ? "1" : "0.52"}`
        });
        cg.appendChild(mkSvgEl("rect", {
          x: String(x), y: String(y), width: String(w), height: String(h), rx: "12",
          fill: "var(--cs-bg)", stroke: "var(--cs-hairline-soft)", "stroke-width": "1"
        }));
        cg.appendChild(mkSvgEl("circle", { cx: String(x + 18), cy: String(y + 22), r: "4.5", fill: cl.meta.color }));
        cg.appendChild(mkSvgEl("text", { x: String(x + 30), y: String(y + 26), "font-size": "13", "font-weight": "700", fill: "var(--cs-text)" }, cl.meta.label));
        cg.appendChild(mkSvgEl("text", { x: String(x + w - 14), y: String(y + 26), "text-anchor": "end", "font-size": "12", "font-weight": "600", fill: "var(--cs-text-soft)" }, `${cl.items.length}타입`));
        svg.appendChild(cg);
      });

      // 2. Draw curved Bézier edges (directional arrowheads clipped cleanly to target card edge)
      visibleEdges.forEach((e) => {
        const s = edgeSrc(e), t = edgeDst(e);
        const sp = pos.get(s), dp = pos.get(t);
        if (!sp || !dp) return;
        const hi = s === liveKgSelectedId || t === liveKgSelectedId;
        const mx = (sp.x + dp.x) / 2;
        const my = (sp.y + dp.y) / 2 - (Math.abs(sp.x - dp.x) > 120 ? 28 : 12);
        let ex = dp.x;
        let ey = dp.y;
        if (hi) {
          const dx = dp.x - mx;
          const dy = dp.y - my;
          const tx = Math.abs(dx) > 0.001 ? (dp.w / 2 + 4) / Math.abs(dx) : Infinity;
          const ty = Math.abs(dy) > 0.001 ? (dp.h / 2 + 4) / Math.abs(dy) : Infinity;
          const frac = Math.min(tx, ty, 0.82);
          if (Number.isFinite(frac) && frac > 0) {
            ex = dp.x - dx * frac;
            ey = dp.y - dy * frac;
          }
        }
        const pAttrs = {
          d: `M${Math.round(sp.x)} ${Math.round(sp.y)} Q${Math.round(mx)} ${Math.round(my)}, ${Math.round(ex)} ${Math.round(ey)}`,
          fill: "none",
          stroke: hi ? "var(--sig-live)" : "var(--cs-hairline)",
          "stroke-width": hi ? "1.9" : "0.9",
          "stroke-opacity": hi ? "0.92" : "0.22",
          "pointer-events": "none"
        };
        if (hi) pAttrs["marker-end"] = "url(#kg-arr-live)";
        svg.appendChild(mkSvgEl("path", pAttrs));
      });

      // 3. Draw unified Ontology card+icon nodes inside each cluster
      pos.forEach((p, nid) => {
        const isSel = nid === liveKgSelectedId;
        const isConn = connectedIds.has(nid);
        const koName = humanizeSchemaTypeKo(nid);
        const deg = degMap.get(nid) || 0;
        const g = mkSvgEl("g", {
          class: `graph-node${isSel ? " is-selected" : ""}`,
          tabindex: "0",
          role: "button",
          "data-no-float-open": "1",
          "aria-label": `${koName} (${nid})`,
          "data-ut-tip": `${koName} (${nid}) · ${p.cluster.label} · ${deg}개 연결 · 클릭해 1-Hop 관계 포커스`,
          style: `cursor:pointer;opacity:${isConn ? "1" : "0.52"}`,
          "data-resource-id": nid,
          "data-kg-live-node": nid
        });
        g.appendChild(mkSvgEl("title", null, `${koName} (${nid}) · ${p.cluster.label}`));
        const rx = Math.round(p.x - p.w / 2);
        const ry = Math.round(p.y - p.h / 2);
        g.appendChild(mkSvgEl("rect", { class: "node-hit-area", x: String(rx), y: String(ry), width: String(p.w), height: String(p.h), rx: "7", fill: "transparent", "pointer-events": "all" }));
        g.appendChild(mkSvgEl("rect", {
          x: String(rx), y: String(ry), width: String(p.w), height: String(p.h), rx: "7",
          fill: "var(--cs-card)",
          stroke: isSel ? "var(--sig-live)" : "var(--cs-hairline)",
          "stroke-width": isSel ? "2" : "1"
        }));
        g.appendChild(mkSvgEl("image", { href: safeAssetPath(iconForSchemaType(nid)), x: String(rx + 8), y: String(ry + 12), width: "18", height: "18" }));
        g.appendChild(mkSvgEl("text", { x: String(rx + 32), y: String(ry + 19), "font-size": "12", "font-weight": isSel ? "700" : "600", fill: "var(--cs-text)" }, truncateAsciiEllipsis(koName, 14)));
        g.appendChild(mkSvgEl("text", { x: String(rx + 32), y: String(ry + 35), "font-size": "12", fill: "var(--cs-text-soft)" }, truncateAsciiEllipsis(deg ? `연결 ${deg}건` : p.cluster.label.replace(/^[^가-힣]+/, ""), 15)));
        g.appendChild(mkSvgEl("circle", { cx: String(rx + p.w - 9), cy: String(ry + 10), r: "3", fill: p.cluster.color }));
        const onPick = (ev) => {
          ev?.stopPropagation?.();
          liveKgSelectedId = nid;
          liveKgFocusMode = "ego";
          if (activeGovernancePanelId() === "ontology") selSetItem(`kg:${nid}`);
          renderLiveOntologyKnowledgeGraph(graphData);
          const kgAside = document.querySelector('.panel-view[data-panel-id="ontology"] [data-graph-view-pane="knowledge"] [data-float-inspector="panel"], .panel-view[data-panel-id="ontology"] [data-graph-view-pane="knowledge"] aside.wb-col-inspector, body > aside.wb-col-inspector.is-float-open');
          if (kgAside && typeof window.fdaiOpenInlineInspector === "function") window.fdaiOpenInlineInspector(kgAside, g);
        };
        g.addEventListener("click", onPick);
        g.addEventListener("keydown", (ev) => { if (ev.key === "Enter" || ev.key === " ") { ev.preventDefault(); onPick(ev); } });
        svg.appendChild(g);
      });
      }

      const sel = pos.get(liveKgSelectedId)?.node || rawNodes[0];
      const selId = String(sel.id || liveKgSelectedId || "-");
      const selCl = classifySchemaCluster(selId);
      const setT = (id, v) => { const el = document.getElementById(id); if (el) el.textContent = String(v); };
      setT("ontoKgInspName", humanizeSchemaTypeKo(selId));
      setT("ontoKgInspKind", selCl.label);
      setT("ontoKgInspComm", `표준 스키마 · ${graphData.object_type_count ?? rawNodes.length}개 개념 유형`);
      setT("ontoKgInspDeg", `${degMap.get(liveKgSelectedId) || 0}개 연결`);
      const kgCard = document.getElementById("ontoKgInspName")?.closest(".insp-card");
      renderInspectorTechDetails(kgCard, [["원본 ObjectType", selId]], "ontoKgTechDetails");
      const relBox = document.getElementById("ontoKgInspRels");
      if (relBox) {
        clearEl(relBox);
        const jumpSchemaBtn = mkEl("button", { type: "button", className: "cs-btn cs-btn-sm cs-btn-accent", style: "margin-bottom:6px;width:100%" }, "이 타입의 1-Hop 스키마 보기 →");
        jumpSchemaBtn.addEventListener("click", () => {
          liveSchemaCenterId = selId;
          document.querySelector('.panel-view[data-panel-id="ontology"] [data-graph-view-btn="schema"]')?.click();
          if (liveOntologyGraphData) renderLiveOntologySchemaSvg(liveOntologyGraphData);
        });
        relBox.appendChild(jumpSchemaBtn);
        const rels = prioritizeOntologyNeighbors(
          (adjMap.get(liveKgSelectedId) || []).map((r) => ({
            ...r,
            object_type: r.other,
            link_type: r.rel,
            name: humanizeSchemaTypeKo(r.other)
          })),
          { id: selId, object_type: selId }
        ).slice(0, 12);
        if (!rels.length) {
          relBox.appendChild(mkEl("span", { className: "cell-muted", style: "font-size:12px" }, "직접 연결된 스키마 링크가 없습니다."));
        } else {
          rels.forEach((r) => {
            const btn = mkEl("button", { type: "button", className: "gov-chip-btn" }, `${hLinkType(r.rel)} → ${truncateAsciiEllipsis(humanizeSchemaTypeKo(r.other), 16)}`);
            btn.addEventListener("click", () => {
              liveKgSelectedId = r.other;
              if (activeGovernancePanelId() === "ontology") selSetItem(`kg:${r.other}`);
              renderLiveOntologyKnowledgeGraph(graphData);
            });
            relBox.appendChild(btn);
          });
        }
      }
      const otCount = graphData.object_type_count ?? rawNodes.length;
      const ltCount = graphData.link_type_count ?? visibleEdges.length;
      const hint = document.getElementById("ontoKgOverlayHint");
      if (hint) {
        const selfSuffix = selfLoopCnt > 0 ? ` + 자기관계 ${selfLoopCnt}` : "";
        hint.textContent = `6대 도메인 클러스터 · 대상 유형 ${otCount} (전체 ${rawNodes.length}표시) · 관계 유형 ${ltCount} (연결선 ${visibleEdges.length}${selfSuffix}) (노드 클릭 시 연결 관계 강조)`;
      }
      const integBadge = document.getElementById("govOntologyIntegrityBadge");
      if (integBadge && /동기화 중|연결 대기/.test(integBadge.textContent || "")) {
        const resSuffix = liveOntologyTotalRes != null ? ` · ${Number(liveOntologyTotalRes).toLocaleString("ko-KR")}인스턴스` : "";
        setBadgeEl(
          integBadge,
          "live",
          `대상 유형 ${otCount} · 관계 유형 ${ltCount}${resSuffix} · 의미 검증 전용`,
          true
        );
      }
      window.fdaiEnforceSvgEdgeBehindNode?.(svg);
    }

    function renderLiveOntologySchemaSvg(graphData) {
      const pane = document.querySelector('.panel-view[data-panel-id="ontology"] [data-graph-view-pane="schema"]');
      const svg = pane?.querySelector("svg.graph-canvas-svg");
      if (!pane || !svg) return;
      if (!graphData || !Array.isArray(graphData.nodes) || !graphData.nodes.length) {
        lastOntoSchemaSig = "";
        clearEl(svg);
        svg.setAttribute("viewBox", "0 0 1120 440");
        svg.appendChild(mkSvgEl("text", { x: "560", y: "220", "text-anchor": "middle", "font-size": "13", fill: "var(--cs-text-soft)" }, "미측정 · 온톨로지 스키마 정의를 불러올 수 없습니다."));
        return;
      }
      const schSig = `${liveSchemaCenterId}|${liveSchemaHistory.length}|${graphData.nodes.length}|${(graphData.edges || []).length}`;
      if (schSig === lastOntoSchemaSig && svg.childElementCount > 1) return;
      lastOntoSchemaSig = schSig;
      clearEl(svg);

      const nodesById = new Map();
      graphData.nodes.forEach((n) => nodesById.set(String(n.id || n.name), n));
      const edges = Array.isArray(graphData.edges) ? graphData.edges : [];
      const inByNode = new Map();
      const outByNode = new Map();
      edges.forEach((e) => {
        const s = String(e?.source || e?.from_type || e?.from_id || "");
        const t = String(e?.target || e?.to_type || e?.to_id || "");
        if (!s || !t || s === t) return;
        const rel = String(e?.link_type || e?.name || e?.kind || "related_to");
        if (!outByNode.has(s)) outByNode.set(s, []);
        if (!inByNode.has(t)) inByNode.set(t, []);
        outByNode.get(s).push({ id: t, rel });
        inByNode.get(t).push({ id: s, rel });
      });

      const allIds = Array.from(nodesById.keys()).sort((a, b) => {
        const da = (inByNode.get(a)?.length || 0) + (outByNode.get(a)?.length || 0);
        const db = (inByNode.get(b)?.length || 0) + (outByNode.get(b)?.length || 0);
        return db - da || a.localeCompare(b);
      });
      if (!nodesById.has(liveSchemaCenterId)) {
        liveSchemaCenterId = nodesById.has("Resource") ? "Resource" : allIds[0];
      }

      // Interactive top Schema Selector Bar (created once, updated cleanly)
      let bar = pane.querySelector("#ontoSchemaControlBar");
      if (!bar) {
        bar = mkEl("div", {
          id: "ontoSchemaControlBar",
          style: "display:flex;flex-wrap:wrap;align-items:center;justify-content:space-between;gap:8px;padding:6px 14px;border-bottom:1px solid var(--cs-hairline-soft);background:var(--cs-card);width:100%;flex:0 0 auto"
        });
        pane.prepend(bar);
      }
      clearEl(bar);
      const leftBar = mkEl("div", { className: "toolbar-inline" });
      if (liveSchemaHistory.length) {
        const prevId = liveSchemaHistory[liveSchemaHistory.length - 1];
        const backBtn = mkEl("button", { type: "button", className: "cs-btn cs-btn-sm" }, `← 이전 (${humanizeSchemaTypeKo(prevId)})`);
        backBtn.addEventListener("click", () => {
          liveSchemaCenterId = liveSchemaHistory.pop();
          renderLiveOntologySchemaSvg(graphData);
        });
        leftBar.appendChild(backBtn);
      }
      const selEl = mkEl("select", { className: "cs-select", id: "ontoSchemaTypeSel", "aria-label": "중심 개념 유형 선택", style: "height:32px;min-width:240px;font-size:12.5px" });
      allIds.forEach((id) => {
        const deg = (inByNode.get(id)?.length || 0) + (outByNode.get(id)?.length || 0);
        const opt = mkEl("option", { value: id, title: id }, `${humanizeSchemaTypeKo(id)} (${deg}개 관계)`);
        if (id === liveSchemaCenterId) opt.selected = true;
        selEl.appendChild(opt);
      });
      selEl.addEventListener("change", (e) => {
        if (e.target.value && e.target.value !== liveSchemaCenterId) {
          liveSchemaHistory.push(liveSchemaCenterId);
          liveSchemaCenterId = e.target.value;
          renderLiveOntologySchemaSvg(graphData);
        }
      });
      leftBar.appendChild(selEl);
      bar.appendChild(leftBar);

      const quickBar = mkEl("div", { className: "toolbar-inline" });
      ["Resource", "ActionType", "FrameworkControl", "Rule", "Incident", "PromotionGate"].filter((id) => nodesById.has(id)).forEach((qid) => {
        const qBtn = mkEl("button", { type: "button", className: `cs-btn cs-btn-sm${qid === liveSchemaCenterId ? " cs-btn-accent" : ""}` }, humanizeSchemaTypeKo(qid));
        qBtn.addEventListener("click", () => {
          if (qid !== liveSchemaCenterId) {
            liveSchemaHistory.push(liveSchemaCenterId);
            liveSchemaCenterId = qid;
            renderLiveOntologySchemaSvg(graphData);
          }
        });
        quickBar.appendChild(qBtn);
      });
      const openSchemaInspBtn = mkEl("button", { type: "button", className: "cs-btn cs-btn-sm", id: "ontoSchemaOpenInspBtn", "data-action-surface": "sidebar" }, "선택 유형 상세");
      const syncSchemaTypeToInspector = (typeId, relLabel) => {
        const tNode = nodesById.get(typeId) || { id: typeId };
        const tCl = classifySchemaCluster(typeId);
        const tKo = humanizeSchemaTypeKo(typeId);
        const inCnt = inByNode.get(typeId)?.length || 0;
        const outCnt = outByNode.get(typeId)?.length || 0;
        if (typeof syncOntologyInspectorSummary === "function") {
          syncOntologyInspectorSummary({
            name: `${tKo} (${typeId})`,
            type: tCl.label,
            status: `버전 v${tNode.version || "1.0.0"} · 유입 ${inCnt} / 유출 ${outCnt}`,
            lineage: relLabel ? `${hLinkType(relLabel)} → ${tKo} (${typeId})` : `${tKo} (${typeId}) 중심 1단계 관계`,
            note: String(tNode.description || `${tKo} (${typeId}) 표준 온톨로지 개념 유형입니다. 유입 ${inCnt}건 · 유출 ${outCnt}건의 허용 관계가 정의되어 있습니다.`),
            kvRows: [
              ["개념 유형", tKo],
              ["표준 식별자", typeId],
              ["소속 도메인", tCl.label],
              ["직접 관계", `유입 ${inCnt}건 · 유출 ${outCnt}건`]
            ]
          });
        }
      };
      openSchemaInspBtn.addEventListener("click", (ev) => {
        ev.stopPropagation();
        syncSchemaTypeToInspector(liveSchemaCenterId, "");
        const aside = (typeof getOntologyInspectorAside === "function" ? getOntologyInspectorAside() : null)
          || document.querySelector('.panel-view[data-panel-id="ontology"] [data-onto-grid] [data-float-inspector="panel"], .panel-view[data-panel-id="ontology"] [data-onto-grid] aside.wb-col-inspector, body > aside.wb-col-inspector.is-float-open');
        if (aside && typeof window.fdaiOpenInlineInspector === "function") {
          window.fdaiOpenInlineInspector(aside, openSchemaInspBtn);
        }
      });
      quickBar.appendChild(openSchemaInspBtn);
      bar.appendChild(quickBar);

      const centerNode = nodesById.get(liveSchemaCenterId) || { id: liveSchemaCenterId, label: liveSchemaCenterId };
      const allIncoming = inByNode.get(liveSchemaCenterId) || [];
      const allOutgoing = outByNode.get(liveSchemaCenterId) || [];
      const SCHEMA_DEFAULT_LIMIT = 24;
      const liveSchemaShowAll = Boolean(window.__ontoSchemaShowAll && window.__ontoSchemaShowAll[liveSchemaCenterId]);
      const incoming = liveSchemaShowAll ? allIncoming : allIncoming.slice(0, SCHEMA_DEFAULT_LIMIT);
      const outgoing = liveSchemaShowAll ? allOutgoing : allOutgoing.slice(0, SCHEMA_DEFAULT_LIMIT);
      if (allIncoming.length > SCHEMA_DEFAULT_LIMIT || allOutgoing.length > SCHEMA_DEFAULT_LIMIT) {
        const expBtn = mkEl("button", { type: "button", className: "cs-btn cs-btn-sm", id: "ontoSchemaExpandBtn", "data-no-float-open": "1" }, liveSchemaShowAll ? `${SCHEMA_DEFAULT_LIMIT}건으로 접기` : `전체 관계 보기 (${allIncoming.length + allOutgoing.length})`);
        expBtn.addEventListener("click", (ev) => {
          ev.stopPropagation();
          if (!window.__ontoSchemaShowAll) window.__ontoSchemaShowAll = {};
          window.__ontoSchemaShowAll[liveSchemaCenterId] = !liveSchemaShowAll;
          lastOntoSchemaSig = "";
          renderLiveOntologySchemaSvg(graphData);
        });
        quickBar.appendChild(expBtn);
      }
      const maxRows = Math.max(incoming.length, outgoing.length, 3);
      const svgH = Math.max(420, maxRows * 78 + 80);
      svg.setAttribute("viewBox", `0 0 1120 ${svgH}`);
      svg.style.width = "100%";
      svg.style.minWidth = "0";
      svg.style.maxWidth = "100%";
      svg.style.height = "auto";
      svg.style.aspectRatio = `1120 / ${svgH}`;

      const defs = mkSvgEl("defs");
      const mLive = mkSvgEl("marker", { id: "sch-arr-live", markerUnits: "userSpaceOnUse", markerWidth: "10", markerHeight: "10", refX: "1.5", refY: "5", orient: "auto" });
      mLive.appendChild(mkSvgEl("path", { d: "M0 1.4 L8.6 5 L0 8.6 L1.8 5 Z", fill: "var(--sig-live)" }));
      defs.appendChild(mLive);
      svg.appendChild(defs);

      const cx = 412, cw = 296, ch = 124;
      const cy = Math.max(52, Math.min(200, Math.round((svgH - ch) / 2)));
      const cMidY = cy + Math.round(ch / 2);

      // Column headers
      const inHdr = allIncoming.length > incoming.length ? `◀ 유입 개념 유형 (${incoming.length}/${allIncoming.length}건)` : `◀ 유입 개념 유형 (${allIncoming.length}건)`;
      const outHdr = allOutgoing.length > outgoing.length ? `유출 개념 유형 (${outgoing.length}/${allOutgoing.length}건) ▶` : `유출 개념 유형 (${allOutgoing.length}건) ▶`;
      svg.appendChild(mkSvgEl("text", { x: "30", y: "26", "font-size": "12", "font-weight": "700", fill: "var(--cs-text-soft)" }, inHdr));
      svg.appendChild(mkSvgEl("text", { x: "560", y: "26", "text-anchor": "middle", "font-size": "12", "font-weight": "700", fill: "var(--sig-live-text)" }, "선택 중심 운영 개념 · 클릭하여 직접 관계 탐색"));
      svg.appendChild(mkSvgEl("text", { x: "820", y: "26", "font-size": "12", "font-weight": "700", fill: "var(--cs-text-soft)" }, outHdr));

      const inStartY = Math.max(44, Math.round(cMidY - (incoming.length * 76 - 12) / 2));
      const outStartY = Math.max(44, Math.round(cMidY - (outgoing.length * 76 - 12) / 2));

      const drawSchemaCard = (id, x, y, w, h, relLabel, isCenter) => {
        const node = nodesById.get(id) || { id };
        const cl = classifySchemaCluster(id);
        const koTitle = humanizeSchemaTypeKo(id);
        const schAttrs = {
          class: `graph-node${isCenter ? " is-selected" : ""}`,
          tabindex: "0",
          role: "button",
          style: "cursor:pointer",
          "aria-label": `${koTitle} (${id})`,
          "data-ut-tip": `${koTitle} (${id}) · ${cl.label} · 유입 ${inByNode.get(id)?.length || 0} / 유출 ${outByNode.get(id)?.length || 0}`,
          "data-schema-type": id,
          "data-gnode-name": `${koTitle} (${id})`,
          "data-gnode-type": cl.label,
          "data-gnode-status": `버전 v${node.version || "1.0.0"} · 유입 ${inByNode.get(id)?.length || 0} / 유출 ${outByNode.get(id)?.length || 0}`,
          "data-gnode-lineage": relLabel ? `${hLinkType(relLabel)} → ${koTitle} (${id})` : `${koTitle} (${id}) 중심 1단계 관계`,
          "data-gnode-note": String(node.description || `${koTitle} (${id}) 표준 온톨로지 개념 유형입니다.`)
        };
        if (!isCenter) schAttrs["data-no-float-open"] = "1";
        const g = mkSvgEl("g", schAttrs);
        g.appendChild(mkSvgEl("title", null, `${koTitle} (${id}) · ${cl.label}`));
        g.appendChild(mkSvgEl("rect", { class: "node-hit-area", x: String(x), y: String(y), width: String(w), height: String(h), rx: "8", fill: "transparent", "pointer-events": "all" }));
        g.appendChild(mkSvgEl("rect", { x: String(x), y: String(y), width: String(w), height: String(h), rx: "8", fill: "var(--cs-card)", stroke: isCenter ? "var(--sig-live)" : "var(--cs-hairline)", "stroke-width": isCenter ? "2" : "1" }));
        g.appendChild(mkSvgEl("circle", { cx: String(x + w - 12), cy: String(y + 13), r: "4", fill: cl.color }));
        const icoSz = isCenter ? 28 : 22;
        g.appendChild(mkSvgEl("image", { href: safeAssetPath(iconForSchemaType(id)), x: String(x + 12), y: String(y + (isCenter ? 18 : Math.round((h - icoSz) / 2))), width: String(icoSz), height: String(icoSz) }));
        const tx = x + 12 + icoSz + 10;
        g.appendChild(mkSvgEl("text", { x: String(tx), y: String(y + (isCenter ? 32 : 25)), "font-size": isCenter ? "14" : "12.5", "font-weight": "700", fill: "var(--cs-text)" }, truncateAsciiEllipsis(koTitle, isCenter ? 20 : 18)));
        g.appendChild(mkSvgEl("text", { x: String(tx), y: String(y + (isCenter ? 52 : 45)), "font-size": "12", fill: "var(--cs-text-soft)" }, truncateAsciiEllipsis(isCenter ? cl.label : (relLabel ? hLinkType(relLabel) : cl.label.replace(/^[^가-힣]+/, "")), isCenter ? 24 : 20)));
        if (isCenter) {
          const koDescMap = {
            Resource: "거버넌스·관측·변경 영향의 핵심 대상 클라우드 리소스",
            ResourceType: "클라우드 공급자 표준 리소스 유형 분류",
            Rule: "결정론적 탐지 및 기준선 평가 운영 규칙",
            ActionType: "승격 게이트와 7대 안전장치가 적용되는 자율 조치 유형",
            FrameworkControl: "보안·신뢰성·클라우드 도입 표준 통제 기준 항목",
            Incident: "관측 이상·영향 범위·원인 분석을 연결하는 장애 사건",
            PromotionGate: "모의 검증에서 자동 적용으로 전환하는 승격 심사 및 즉시 회수 관문"
          };
          const descKo = koDescMap[id] || `${koTitle} · ${cl.label} 핵심 온톨로지 객체`;
          g.appendChild(mkSvgEl("text", { x: String(x + 14), y: String(y + 82), "font-size": "12", fill: "var(--cs-text-soft)" }, truncateAsciiEllipsis(descKo, 36)));
          const instStr = id === "Resource" ? `실측 인스턴스 ${Number(liveOntologyTotalRes || graphData.instance_count || 0).toLocaleString("ko-KR")}개` : `유입 ${incoming.length} · 유출 ${outgoing.length} · v${node.version || "1.0.0"}`;
          g.appendChild(mkSvgEl("text", { x: String(x + 14), y: String(y + 106), "font-size": "12", "font-weight": "600", fill: "var(--sig-live-text)" }, instStr));
        }
        const onPickCard = (ev) => {
          ev?.stopPropagation?.();
          if (!isCenter) {
            liveSchemaHistory.push(liveSchemaCenterId);
            liveSchemaCenterId = id;
            renderLiveOntologySchemaSvg(graphData);
          }
          syncSchemaTypeToInspector(id, relLabel);
          const aside = (typeof getOntologyInspectorAside === "function" ? getOntologyInspectorAside() : null)
            || document.querySelector('.panel-view[data-panel-id="ontology"] [data-onto-grid] [data-float-inspector="panel"], .panel-view[data-panel-id="ontology"] [data-onto-grid] aside.wb-col-inspector, body > aside.wb-col-inspector.is-float-open');
          if (aside && typeof window.fdaiOpenInlineInspector === "function") {
            window.fdaiOpenInlineInspector(aside, isCenter ? g : null);
          }
        };
        g.addEventListener("click", onPickCard);
        g.addEventListener("keydown", (ev) => { if (ev.key === "Enter" || ev.key === " ") { ev.preventDefault(); onPickCard(ev); } });
        nodesLayer.appendChild(g);
      };

      const edgesLayer = mkSvgEl("g", { class: "cs-graph-layer-edges" });
      const nodesLayer = mkSvgEl("g", { class: "cs-graph-layer-nodes" });

      incoming.forEach((it, i) => {
        const y = inStartY + i * 76;
        const ny = y + 32;
        const eg = mkSvgEl("g", { class: "svg-edge-group", "pointer-events": "none" });
        eg.appendChild(mkSvgEl("path", { d: `M296 ${ny} C346 ${ny}, 364 ${cMidY}, ${cx - 8} ${cMidY}`, fill: "none", stroke: "var(--sig-live)", "stroke-width": "1.5", "stroke-opacity": "0.8", "marker-end": "url(#sch-arr-live)" }));
        const mx = 354, my = Math.round((ny + cMidY) / 2);
        eg.appendChild(mkSvgEl("rect", { x: String(mx - 54), y: String(my - 10), width: "108", height: "20", rx: "4", class: "svg-edge-lbl-bg" }));
        eg.appendChild(mkSvgEl("text", { x: String(mx), y: String(my + 4), "text-anchor": "middle", class: "svg-edge-lbl-txt" }, truncateAsciiEllipsis(hLinkType(it.rel), 13)));
        edgesLayer.appendChild(eg);
        drawSchemaCard(it.id, 28, y, 268, 64, it.rel, false);
      });
      if (!incoming.length) {
        nodesLayer.appendChild(mkSvgEl("text", { x: "160", y: String(cMidY), "text-anchor": "middle", "font-size": "12.5", fill: "var(--cs-text-soft)" }, "유입 스키마 관계 없음"));
      }

      outgoing.forEach((it, i) => {
        const y = outStartY + i * 76;
        const ny = y + 32;
        const eg = mkSvgEl("g", { class: "svg-edge-group", "pointer-events": "none" });
        eg.appendChild(mkSvgEl("path", { d: `M${cx + cw} ${cMidY} C754 ${cMidY}, 772 ${ny}, 816 ${ny}`, fill: "none", stroke: "var(--sig-live)", "stroke-width": "1.5", "stroke-opacity": "0.8", "marker-end": "url(#sch-arr-live)" }));
        const mx = 762, my = Math.round((ny + cMidY) / 2);
        eg.appendChild(mkSvgEl("rect", { x: String(mx - 54), y: String(my - 10), width: "108", height: "20", rx: "4", class: "svg-edge-lbl-bg" }));
        eg.appendChild(mkSvgEl("text", { x: String(mx), y: String(my + 4), "text-anchor": "middle", class: "svg-edge-lbl-txt" }, truncateAsciiEllipsis(hLinkType(it.rel), 13)));
        edgesLayer.appendChild(eg);
        drawSchemaCard(it.id, 824, y, 268, 64, it.rel, false);
      });
      if (!outgoing.length) {
        nodesLayer.appendChild(mkSvgEl("text", { x: "958", y: String(cMidY), "text-anchor": "middle", "font-size": "12.5", fill: "var(--cs-text-soft)" }, "유출 스키마 관계 없음"));
      }

      drawSchemaCard(liveSchemaCenterId, cx, cy, cw, ch, "", true);
      svg.append(edgesLayer, nodesLayer);
      window.fdaiEnforceSvgEdgeBehindNode?.(svg);
      syncSchemaTypeToInspector(liveSchemaCenterId, "");
    }

    (function wirePortaledOntologyGraphSelectBridge() {
      const ontoWb = document.querySelector('.panel-view[data-panel-id="ontology"] [data-graph-wb]');
      if (!ontoWb || ontoWb.dataset.ontoPortalSelectWired === "1") return;
      ontoWb.dataset.ontoPortalSelectWired = "1";
      ontoWb.addEventListener("fdai:graph-node-select", (ev) => {
        const el = ev?.detail?.element;
        if (!(el instanceof Element)) return;
        const nm = el.getAttribute("data-gnode-name");
        if (!nm || typeof syncOntologyInspectorSummary !== "function") return;
        const aside = typeof getOntologyInspectorAside === "function" ? getOntologyInspectorAside() : null;
        if (!aside || ontoWb.contains(aside)) return;
        syncOntologyInspectorSummary({
          name: nm,
          type: el.getAttribute("data-gnode-type") || "온톨로지 항목",
          status: el.getAttribute("data-gnode-status") || "관측됨",
          lineage: el.getAttribute("data-gnode-lineage") || nm,
          note: el.getAttribute("data-gnode-note") || `${nm} 온톨로지 항목입니다.`,
          clearSecondaryTabs: false
        });
      });
    })();

    function renderLiveOntologySemanticTriples(graphData) {
      const semPane = document.querySelector('.panel-view[data-panel-id="ontology"] [data-graph-view-pane="semantic"] .semantic-bands');
      if (!semPane || !graphData) return;
      let tripleWrap = semPane.querySelector("#ontoSemanticTripleExplorer");
      if (!tripleWrap) {
        tripleWrap = mkEl("div", { id: "ontoSemanticTripleExplorer", className: "semantic-band", style: "grid-column:1 / -1;margin-top:8px" });
        semPane.appendChild(tripleWrap);
      }
      clearEl(tripleWrap);
      const edges = Array.isArray(graphData.edges) ? graphData.edges : [];
      const head = mkEl("div", { className: "semantic-band-head" });
      head.appendChild(mkEl("span", {}, `5. 개념 간 허용 관계 목록 (주어 → 관계 → 대상 · ${edges.length}건)`));
      const inp = mkEl("input", { type: "search", className: "cs-input", placeholder: "개념 또는 관계 검색 (예: 리소스, 정책, 승인)...", "aria-label": "허용 관계 검색", style: "height:30px;width:240px;font-size:12px" });
      head.appendChild(inp);
      tripleWrap.appendChild(head);

      const list = mkEl("div", { style: "display:grid;grid-template-columns:repeat(auto-fill,minmax(340px,1fr));gap:8px;margin-top:8px" });
      tripleWrap.appendChild(list);

      let ontoSemanticShowAll = false;
      const SEM_TRIPLE_DEFAULT_LIMIT = 24;
      const renderRows = (q) => {
        clearEl(list);
        const low = String(q || "").trim().toLowerCase();
        const allMatched = edges.filter((e) => {
          const sId = String(e?.source || e?.from_type || e?.from_id || "");
          const tId = String(e?.target || e?.to_type || e?.to_id || "");
          const rId = String(e?.link_type || e?.name || e?.kind || "related_to");
          const sKo = humanizeSchemaTypeKo(sId);
          const tKo = humanizeSchemaTypeKo(tId);
          const rKo = hLinkType(rId);
          if (!low) return true;
          return `${sKo} ${sId} ${rKo} ${rId} ${tKo} ${tId}`.toLowerCase().includes(low);
        });
        const visible = ontoSemanticShowAll ? allMatched : allMatched.slice(0, SEM_TRIPLE_DEFAULT_LIMIT);
        if (!visible.length) {
          list.appendChild(mkEl("span", { className: "cell-muted", style: "font-size:12.5px" }, "일치하는 시맨틱 관계가 없습니다."));
          return;
        }
        visible.forEach((e) => {
          const sId = String(e?.source || e?.from_type || e?.from_id || "");
          const tId = String(e?.target || e?.to_type || e?.to_id || "");
          const rId = String(e?.link_type || e?.name || e?.kind || "관계");
          const sKo = humanizeSchemaTypeKo(sId);
          const rKo = hLinkType(rId);
          const tKo = humanizeSchemaTypeKo(tId);
          const tripleTitle = `${sKo} · ${rKo} → ${tKo}`;
          const card = mkEl("button", {
            type: "button",
            className: "gov-sec-card gov-rule-row onto-triple-card",
            "data-no-float-open": "1",
            "data-gnode-name": tripleTitle,
            "data-gnode-type": `허용 관계 · ${rKo}`,
            "data-gnode-status": `${sKo} → ${tKo}`,
            "data-gnode-lineage": `${sId} -> ${rId} -> ${tId}`,
            "data-gnode-note": String(e?.description || `${sKo} 개념이 '${rKo}' 관계를 통해 ${tKo} 개념과 연결됩니다.`),
            title: tripleTitle
          });
          const sSpan = mkEl("span", { style: "display:inline-flex;align-items:center;gap:6px;font-weight:600;font-size:12.5px;color:var(--cs-text)" });
          sSpan.appendChild(mkEl("img", { src: safeAssetPath(iconForSchemaType(sId)), width: "16", height: "16", alt: "" }));
          sSpan.appendChild(document.createTextNode(sKo));
          const rBadge = mkEl("span", { className: "cs-badge tone-neutral", style: "flex-shrink:0" }, `${rKo} →`);
          const tSpan = mkEl("span", { style: "font-weight:600;font-size:12.5px;color:var(--sig-live-text)" }, tKo);
          card.appendChild(sSpan);
          card.appendChild(rBadge);
          card.appendChild(tSpan);
          card.addEventListener("click", (ev) => {
            ev?.stopPropagation?.();
            list.querySelectorAll(".gov-rule-row").forEach((b) => b.classList.toggle("is-active", b === card));
            liveSchemaCenterId = sId || "Resource";
            document.querySelector('.panel-view[data-panel-id="ontology"] [data-graph-view-btn="schema"]')?.click();
            renderLiveOntologySchemaSvg(graphData);
            if (typeof syncOntologyInspectorSummary === "function") {
              syncOntologyInspectorSummary({
                name: `${sKo} (${sId}) · ${rKo} → ${tKo}`,
                type: `시맨틱 관계 · ${rKo}`,
                status: `${sKo} → ${tKo}`,
                lineage: `${sKo} (${sId}) → ${rKo} → ${tKo} (${tId})`,
                note: String(e?.description || `${sKo} (${sId}) 개념이 '${rKo}' 관계를 통해 ${tKo} (${tId}) 개념과 연결됩니다.`),
                kvRows: [
                  ["주어 개념", `${sKo} (${sId})`],
                  ["관계 유형", `${rKo} (${rId})`],
                  ["목적어 개념", `${tKo} (${tId})`]
                ]
              });
            }
            const aside = (typeof getOntologyInspectorAside === "function" ? getOntologyInspectorAside() : null)
              || document.querySelector('.panel-view[data-panel-id="ontology"] [data-onto-grid] [data-float-inspector="panel"], .panel-view[data-panel-id="ontology"] [data-onto-grid] aside.wb-col-inspector, body > aside.wb-col-inspector.is-float-open');
            if (aside && typeof window.fdaiOpenInlineInspector === "function") {
              window.fdaiOpenInlineInspector(aside, card);
            }
          });
          list.appendChild(card);
        });
        if (allMatched.length > SEM_TRIPLE_DEFAULT_LIMIT) {
          const toggleWrap = mkEl("div", { style: "grid-column:1 / -1;display:flex;justify-content:center;padding-top:6px" });
          const toggleBtn = mkEl("button", {
            type: "button",
            className: "cs-btn cs-btn-sm",
            id: "ontoSemanticShowAllBtn",
            "data-no-float-open": "1"
          }, ontoSemanticShowAll ? `${SEM_TRIPLE_DEFAULT_LIMIT}건으로 접기` : `전체 ${allMatched.length}건 보기`);
          toggleBtn.addEventListener("click", () => {
            ontoSemanticShowAll = !ontoSemanticShowAll;
            renderRows(inp.value);
          });
          toggleWrap.appendChild(toggleBtn);
          list.appendChild(toggleWrap);
        }
      };
      inp.addEventListener("input", govDebounce(() => renderRows(inp.value), 220));
      renderRows("");
    }

    async function probeLiveOntologyGraph(targetTab) {
      if (!isGovernanceLiveMode()) return;
      if (!liveOntologyGraphData) {
        const res = await govFetchAbortable("onto:graph", "/api/v1/governance/ontology/graph");
        if (res?.aborted || !isGovernanceLiveMode()) return;
        if (!res || !res.ok || !res.data || res.data.measurement_state !== "measured" || !res.data.data) {
          liveOntologyGraphData = null;
          if (!targetTab || targetTab === "knowledge") renderLiveOntologyKnowledgeGraph(null);
          if (!targetTab || targetTab === "schema") renderLiveOntologySchemaSvg(null);
          return;
        }
        liveOntologyGraphData = res.data.data;
      }
      const activeTab = targetTab || document.querySelector('.panel-view[data-panel-id="ontology"]')?.getAttribute("data-active-graph-view") || "instance";
      if (activeTab === "knowledge") renderLiveOntologyKnowledgeGraph(liveOntologyGraphData);
      else if (activeTab === "schema") renderLiveOntologySchemaSvg(liveOntologyGraphData);
      else if (activeTab === "semantic") renderLiveOntologySemanticTriples(liveOntologyGraphData);
    }

    async function ensureOntologyTabHydrated(tabKey) {
      if (!isGovernanceLiveMode()) return;
      const pane = document.querySelector(`.panel-view[data-panel-id="ontology"] [data-graph-view-pane="${tabKey}"]`);
      if (pane) pane.setAttribute("aria-busy", "true");
      try {
        if (tabKey === "knowledge" || tabKey === "schema" || tabKey === "semantic") {
          await probeLiveOntologyGraph(tabKey);
        } else if (tabKey === "lineage") {
          if (!liveLineagePayload) await probeLiveLineageSummary();
          if (typeof loadLiveLineageGraph === "function") {
            await loadLiveLineageGraph(linGraphState.mode || "full", false);
          }
        }
      } finally {
        if (pane) pane.setAttribute("aria-busy", "false");
      }
    }

    function renderLineageInspectorTab() {
      const body = document.getElementById("linInspBody");
      if (!body) return;
      clearEl(body);
      const data = liveLineageTargetDetail || liveLineagePayload;
      if (!data) {
        body.appendChild(mkEl("p", { className: "insp-summary" }, "수집된 계통 데이터가 없습니다."));
        return;
      }
      const obs = Array.isArray(data.observations) ? data.observations : [];
      const snaps = Array.isArray(data.snapshots) ? data.snapshots : [];
      const auds = Array.isArray(data.audit_events) ? data.audit_events : [];

      if (liveLineageActiveTab === "transform") {
        const sumCard = mkEl("div", { className: "drawer-summary-card", style: "margin-bottom:8px" });
        sumCard.textContent = `실측 관측 ${Number(data.observation_count || obs.length).toLocaleString("ko-KR")}건 · 스냅샷 ${Number(data.snapshot_count || snaps.length)}건 · 감사 기록 ${Number(data.audit_event_total || auds.length).toLocaleString("ko-KR")}건이 원장에서 검증되었습니다.`;
        body.appendChild(sumCard);
        if (!snaps.length && !obs.length) {
          body.appendChild(mkEl("p", { className: "insp-summary" }, "표시할 스냅샷/변환 기록이 없습니다."));
        } else {
          snaps.slice(0, 4).forEach((s) => {
            const it = mkEl("div", { className: "lin-tl-item" });
            const hd = mkEl("div", { className: "lin-tl-head" });
            hd.appendChild(mkEl("span", { className: "cs-badge tone-live" }, hMode(s.status || "active")));
            hd.appendChild(mkEl("span", { className: "cell-muted" }, hTimestamp(s.completed_at)));
            it.appendChild(hd);
            it.appendChild(mkEl("strong", null, `인벤토리 스냅샷 (리소스 ${s.resource_count ?? "-"} · 링크 ${s.link_count ?? "-"})`));
            it.appendChild(mkEl("span", { className: "cell-mono", style: "font-size:12px;color:var(--cs-text-soft)" }, `${String(s.source || "arg")} · ${String(s.id || "-")}`));
            body.appendChild(it);
          });
        }
      } else if (liveLineageActiveTab === "history") {
        if (!obs.length) {
          body.appendChild(mkEl("p", { className: "insp-summary" }, "기록된 관측 상태 이력이 없습니다."));
        } else {
          obs.slice(0, 10).forEach((o) => {
            const it = mkEl("div", { className: "lin-tl-item" });
            const hd = mkEl("div", { className: "lin-tl-head" });
            hd.appendChild(mkEl("span", { className: "cs-badge tone-live" }, hMode(o.mutation_kind || "upsert")));
            hd.appendChild(mkEl("span", { className: "cell-muted" }, hTimestamp(o.observed_at)));
            it.appendChild(hd);
            it.appendChild(mkEl("strong", null, `${shortRefName(o.subject_ref)} (${hResourceType(o.subject_type || "Resource")})`));
            it.appendChild(mkEl("span", { style: "color:var(--cs-text-soft)" }, `${hActor(o.source_identity || "fdai.delivery.inventory_delta")} · #${o.watermark ?? "-"}`));
            body.appendChild(it);
          });
        }
      } else if (liveLineageActiveTab === "events") {
        if (!obs.length) {
          body.appendChild(mkEl("p", { className: "insp-summary" }, "기록된 관측 이벤트가 없습니다."));
        } else {
          obs.slice(0, 8).forEach((o) => {
            const it = mkEl("div", { className: "lin-tl-item" });
            it.appendChild(mkEl("strong", null, `${hMode(o.mutation_kind || "upsert")} · ${shortRefName(o.subject_ref)}`));
            it.appendChild(mkEl("span", { style: "color:var(--cs-text-soft)" }, `${hResourceType(o.subject_type)} · ${hTimestamp(o.observed_at)} · #${o.watermark ?? "-"}`));
            body.appendChild(it);
          });
        }
      } else {
        if (!auds.length) {
          body.appendChild(mkEl("p", { className: "insp-summary" }, "기록된 Saga 운영 이력 레코드가 없습니다."));
        } else {
          auds.slice(0, 10).forEach((a) => {
            const it = mkEl("div", { className: "lin-tl-item" });
            const hd = mkEl("div", { className: "lin-tl-head" });
            hd.appendChild(mkEl("span", { className: "cs-badge tone-human" }, hMode(a.mode || "shadow")));
            hd.appendChild(mkEl("span", { className: "cell-muted" }, hTimestamp(a.created_at)));
            it.appendChild(hd);
            it.appendChild(mkEl("strong", null, hAction(a.action_kind || "audit_event")));
            it.appendChild(mkEl("span", { style: "color:var(--cs-text-soft)" }, `${hActor(a.actor || "system")} · #${a.seq ?? "-"}`));
            body.appendChild(it);
          });
        }
      }
    }

    function renderLineageExplorerList(items, totalRes, linkCnt, isSample) {
      const linList = document.getElementById("linInstanceList");
      const linCntEl = document.getElementById("linInstanceCount");
      const q = (document.getElementById("linResSearch")?.value || "").trim().toLowerCase();
      const tFilter = (document.getElementById("linTypeFilter")?.value || "all").toLowerCase();
      const filtered = (items || []).filter((it) => {
        const hay = `${it.name || ""} ${it.id || ""} ${it.resource_type || ""} ${it.subscription || ""} ${it.resource_group || ""}`.toLowerCase();
        if (q && !hay.includes(q)) return false;
        if (tFilter !== "all" && !hay.includes(tFilter.replace(/-/g, " ")) && !hay.includes(tFilter)) return false;
        return true;
      });
      if (linCntEl) {
        const tot = totalRes != null ? Number(totalRes) : filtered.length;
        linCntEl.textContent = `${filtered.length.toLocaleString("ko-KR")} / ${tot.toLocaleString("ko-KR")}개`;
      }
      if (!linList) return;
      clearEl(linList);
      const frag = document.createDocumentFragment();
      const allRow = mkEl("div", { className: "lin-vrow" });
      const allBtn = mkEl("button", {
        type: "button",
        className: `lin-inst-btn${liveLineageSelectedId === "__all__" ? " is-active" : ""}`,
        role: "option",
        "aria-selected": String(liveLineageSelectedId === "__all__"),
        "data-lin-live-pick": "__all__"
      });
      allBtn.appendChild(mkEl("img", { src: "/azure-icons/resource-groups.svg", alt: "", "aria-hidden": "true" }));
      const allWrap = mkEl("span", { style: "display:grid;min-width:0" });
      allWrap.appendChild(mkEl("span", { className: "lin-inst-name" }, `전체 ${Number(totalRes ?? items.length).toLocaleString("ko-KR")}개 통합 계통`));
      allWrap.appendChild(mkEl("span", { className: "lin-inst-sub" }, isSample ? "표본 계통 데이터" : `실시간 원장 · 링크 ${linkCnt != null ? Number(linkCnt).toLocaleString("ko-KR") : "-"}건`));
      allBtn.appendChild(allWrap);
      allBtn.appendChild(mkEl("span", { className: "cs-dot", style: "background:var(--sig-live)" }));
      allRow.appendChild(allBtn);
      frag.appendChild(allRow);

      filtered.slice(0, 60).forEach((it) => {
        const nm = String(it.display_name || it.name || shortRefName(it.id));
        const rt = String(it.resource_type || it.object_type || "Resource");
        const sub = String(it.subscription || "-");
        const rid = String(it.id || nm);
        const row = mkEl("div", { className: "lin-vrow" });
        const btn = mkEl("button", {
          type: "button",
          className: `lin-inst-btn${liveLineageSelectedId === rid ? " is-active" : ""}`,
          role: "option",
          "aria-selected": String(liveLineageSelectedId === rid),
          "data-lin-live-pick": rid,
          "data-lin-live-name": nm,
          "data-lin-live-type": rt,
          "data-lin-live-sub": sub
        });
        btn.appendChild(mkEl("img", { src: safeAssetPath(iconForResourceType(rt)), alt: "", "aria-hidden": "true" }));
        const wrap = mkEl("span", { style: "display:grid;min-width:0" });
        wrap.appendChild(mkEl("span", { className: "lin-inst-name" }, nm));
        wrap.appendChild(mkEl("span", { className: "lin-inst-sub" }, `${hResourceType(rt)} · ${sub}`));
        btn.appendChild(wrap);
        btn.appendChild(mkEl("span", { className: "cs-dot", style: "background:var(--sig-live)" }));
        row.appendChild(btn);
        frag.appendChild(row);
      });
      linList.appendChild(frag);
    }

    const SAMPLE_LINEAGE_ITEMS = [
      { id: "prod-aks-02", name: "prod-aks-02", resource_type: "kubernetes-cluster", subscription: "prod-core-kr", resource_group: "rg-orders-prod", operational_state: "stopped" },
      { id: "pg-orders-kr", name: "pg-orders-kr", resource_type: "postgresql-flexible", subscription: "prod-core-kr", resource_group: "rg-orders-prod", operational_state: "연결 풀 92%" },
      { id: "kv-prod-kr", name: "kv-prod-kr", resource_type: "key-vault", subscription: "sec-shared-hub", resource_group: "rg-sec-vault", operational_state: "임시 예외 2건 만료" },
      { id: "kr-central-redis", name: "kr-central-redis", resource_type: "cache-redis", subscription: "prod-core-kr", resource_group: "rg-orders-prod", operational_state: "정상 (자동 회복)" }
    ];
    const SAMPLE_LINEAGE_DATA = {
      observation_count: 14,
      snapshot_count: 3,
      ontology_resource_count: 2213,
      audit_event_total: 86641,
      snapshots: [{ id: "snap-sample-4812", source: "arg-sample", status: "active", resource_count: 2213, link_count: 6842, completed_at: "2026-11-25T14:02:19Z" }],
      observations: [
        { watermark: 4812, mutation_kind: "state_change", subject_ref: "prod-core-kr/rg-orders-prod/prod-aks-02", subject_type: "kubernetes-cluster", source_identity: "azure-activity-log", observed_at: "2026-11-25T14:02:11Z" },
        { watermark: 4811, mutation_kind: "upsert", subject_ref: "prod-core-kr/rg-orders-prod/pg-orders-kr", subject_type: "postgresql-flexible", source_identity: "azure-monitor", observed_at: "2026-11-25T14:01:40Z" }
      ],
      audit_events: [
        { seq: 86712, action_kind: "ontology.state_transition", actor: "Muninn", mode: "shadow", created_at: "2026-11-25T14:02:28Z" }
      ]
    };

    (function bindModeAwareOntologyControls() {
      const inp = document.getElementById("ontoInstSearch");
      const resetBtn = document.getElementById("ontoInstResetRoot");
      const countEl = document.getElementById("ontoInstSearchCount");
      const backBtn = document.getElementById("ontoInstBackCenter");
      if (inp) {
        const toOntoAcItem = (it) => {
          const rawId = String(it?.id || "");
          const nm = String(it?.display_name || it?.name || shortRefName(rawId));
          const rtRaw = String(it?.rawType || it?.resource_type || it?.object_type || "Resource");
          const rg = String(it?.resourceGroup || it?.resource_group || (rawId.match(/\/(?:resource-group|resourcegroups)\/([^/]+)/i) || [])[1] || "");
          const subRaw = String(it?.subHint || it?.subscription || (rawId.match(/^(scope-[^/]+)/i) || [])[1] || "");
          const iconSrc = it?.icon || (typeof window.fdaiResolveAzureIcon === "function"
            ? window.fdaiResolveAzureIcon(rtRaw, nm)
            : safeAssetPath(iconForResourceType(rtRaw)));
          return {
            id: rawId || nm,
            name: nm,
            rawType: rtRaw,
            typeLabel: it?.typeLabel || hResourceType(rtRaw),
            resourceGroup: rg,
            subHint: subRaw && subRaw !== rg ? subRaw : String(it?.location || ""),
            icon: iconSrc
          };
        };

        const collectSampleOntoItems = (q) => {
          const panel = document.querySelector('.panel-view[data-panel-id="ontology"]');
          const sampleNodes = Array.from(panel?.querySelectorAll('[data-graph-view-pane="instance"] g.graph-node[data-gnode-name]') || []).map((g) => ({
            id: g.getAttribute("data-gnode-id") || g.getAttribute("data-gnode-name"),
            name: g.getAttribute("data-gnode-name") || "",
            resource_type: g.getAttribute("data-gnode-type") || "Resource",
            subscription: "sample"
          }));
          const qLow = String(q || "").trim().toLowerCase();
          const hits = !qLow
            ? sampleNodes
            : sampleNodes.filter((n) => `${n.name} ${n.resource_type}`.toLowerCase().includes(qLow));
          if (countEl) {
            if (qLow) { countEl.textContent = `검색 ${hits.length}건`; countEl.hidden = false; }
            else countEl.hidden = true;
          }
          return hits.map(toOntoAcItem);
        };

        const mountOntoInstAc = () => {
          if (inp.dataset.csAcMountKind === "custom" || typeof window.fdaiMountResourceAutocomplete !== "function") return false;
          window.fdaiMountResourceAutocomplete({
            input: inp,
            emptyText: "일치하는 실측 온톨로지 리소스가 없습니다.",
            fetchSync: (rawQ) => {
              const q = String(rawQ || "").trim();
              if (!isGovernanceLiveMode()) {
                return { items: collectSampleOntoItems(q), notMeasured: false, needsRemote: false };
              }
              if (typeof window.fdaiSearchAutocompleteSync === "function") {
                const syncRes = window.fdaiSearchAutocompleteSync(q, { limit: 20 });
                if (syncRes) {
                  const items = syncRes.notMeasured
                    ? []
                    : (Array.isArray(syncRes.items) ? syncRes.items.map(toOntoAcItem) : []);
                  if (countEl) {
                    if (q) { countEl.textContent = `운영 검색 ${items.length}건`; countEl.hidden = false; }
                    else countEl.hidden = true;
                  }
                  return {
                    heading: syncRes.heading,
                    items,
                    notMeasured: Boolean(syncRes.notMeasured),
                    needsRemote: Boolean(syncRes.needsRemote)
                  };
                }
              }
              if (!q && Array.isArray(liveOntologyItems) && liveOntologyItems.length) {
                if (countEl) countEl.hidden = true;
                return {
                  items: liveOntologyItems.slice(0, 16).map(toOntoAcItem),
                  notMeasured: false,
                  needsRemote: false
                };
              }
              return null;
            },
            fetchItems: async (rawQ) => {
              const q = String(rawQ || "").trim();
              if (!isGovernanceLiveMode()) return collectSampleOntoItems(q);
              const seq = ++ontoSearchSeq;
              const url = q
                ? `/api/v1/governance/ontology/instances?search=${encodeURIComponent(q)}&limit=20`
                : "/api/v1/governance/ontology/instances?limit=16";
              const res = await govFetchAbortable("onto:search", url);
              if (res?.aborted) {
                const err = new Error("Aborted");
                err.name = "AbortError";
                throw err;
              }
              if (seq !== ontoSearchSeq || !isGovernanceLiveMode()) return [];
              const d = res && res.ok && res.data && res.data.data ? res.data.data : null;
              const found = d && Array.isArray(d.resources) ? d.resources : (d && Array.isArray(d.items) ? d.items : []);
              if (countEl) {
                if (q) { countEl.textContent = `운영 검색 ${found.length}건`; countEl.hidden = false; }
                else countEl.hidden = true;
              }
              return found.map(toOntoAcItem);
            },
            onSelect: (it) => {
              if (!it) return;
              const nm = String(it.name || shortRefName(it.id));
              inp.value = nm;
              if (resetBtn) resetBtn.hidden = false;
              if (isGovernanceLiveMode()) {
                const prevRoot = window.__ontoExploreLatest?.root;
                if (prevRoot?.id && it.id && prevRoot.id !== it.id) {
                  window.__ontoCenterHist = Array.isArray(window.__ontoCenterHist) ? window.__ontoCenterHist : [];
                  window.__ontoCenterHist.push({ id: prevRoot.id, name: prevRoot.display_name || prevRoot.name || shortRefName(prevRoot.id) });
                  if (backBtn) backBtn.hidden = false;
                }
                if (activeGovernancePanelId() === "ontology" && it.id) selSetItem(it.id);
                loadLiveOntologyExplore(it.id);
              } else {
                const panel = document.querySelector('.panel-view[data-panel-id="ontology"]');
                const match = panel?.querySelector(`[data-graph-view-pane="instance"] g.graph-node[data-gnode-name="${CSS.escape(nm)}"]`);
                if (match) match.dispatchEvent(new MouseEvent("click", { bubbles: true }));
              }
            },
            onClear: () => {
              if (countEl) countEl.hidden = true;
            }
          });
          return true;
        };

        if (!mountOntoInstAc()) {
          document.addEventListener("DOMContentLoaded", () => mountOntoInstAc(), { once: true });
          window.addEventListener("fdai:panelchange", () => mountOntoInstAc());
          inp.addEventListener("focus", () => {
            if (mountOntoInstAc()) inp.dispatchEvent(new Event("focus"));
          }, { once: true });
        }

        backBtn?.addEventListener("click", () => {
          const hist = Array.isArray(window.__ontoCenterHist) ? window.__ontoCenterHist : [];
          const prev = hist.pop();
          if (prev && prev.id && isGovernanceLiveMode()) {
            selSetItem(prev.id);
            loadLiveOntologyExplore(prev.id);
          }
          if (!hist.length && backBtn) backBtn.hidden = true;
        });
        resetBtn?.addEventListener("click", () => {
          inp.value = "";
          window.fdaiCloseAllResourceAutocompletes?.();
          resetBtn.hidden = true;
          if (backBtn) backBtn.hidden = true;
          window.__ontoCenterHist = [];
          if (countEl) countEl.hidden = true;
          if (isGovernanceLiveMode() && liveOntologyItems.length) {
            loadLiveOntologyExplore(liveOntologyItems[0].id);
          }
        });
      }

      document.getElementById("fdaiOntologyKgFind")?.addEventListener("click", () => {
        if (!isGovernanceLiveMode() || !liveOntologyGraphData) return;
        const q = (document.getElementById("fdaiOntologyKgSearch")?.value || "").trim().toLowerCase();
        if (!q) return;
        const hit = (liveOntologyGraphData.nodes || []).find((n) => `${n.label || ""} ${n.name || ""} ${n.id || ""}`.toLowerCase().includes(q));
        if (hit) {
          liveKgSelectedId = String(hit.id || hit.name);
          liveKgFocusMode = "ego";
          renderLiveOntologyKnowledgeGraph(liveOntologyGraphData);
        }
      });
      document.getElementById("fdaiOntologyKgFocusToggle")?.addEventListener("click", () => {
        if (!isGovernanceLiveMode() || !liveOntologyGraphData) return;
        liveKgFocusMode = liveKgFocusMode === "ego" ? "all" : "ego";
        if (!applyingGovernanceUrlState && window.FdaiUrlState && activeGovernancePanelId() === "ontology") {
          window.FdaiUrlState.set({ kg_focus: liveKgFocusMode === "ego" ? "ego" : null });
        }
        renderLiveOntologyKnowledgeGraph(liveOntologyGraphData);
      });
      document.getElementById("fdaiOntologyKgOpenInsp")?.addEventListener("click", (ev) => {
        ev.stopPropagation();
        const kgAside = document.querySelector('.panel-view[data-panel-id="ontology"] [data-graph-view-pane="knowledge"] [data-float-inspector="panel"], .panel-view[data-panel-id="ontology"] [data-graph-view-pane="knowledge"] aside.wb-col-inspector');
        if (kgAside && typeof window.fdaiOpenInlineInspector === "function") {
          window.fdaiOpenInlineInspector(kgAside, ev.currentTarget);
        }
      });
      document.getElementById("fdaiOntologyKgZoomIn")?.addEventListener("click", () => {
        if (!isGovernanceLiveMode() || !liveOntologyGraphData) return;
        liveKgZoom = Math.min(2.2, liveKgZoom * 1.18);
        renderLiveOntologyKnowledgeGraph(liveOntologyGraphData);
      });
      document.getElementById("fdaiOntologyKgZoomOut")?.addEventListener("click", () => {
        if (!isGovernanceLiveMode() || !liveOntologyGraphData) return;
        liveKgZoom = Math.max(0.55, liveKgZoom / 1.18);
        renderLiveOntologyKnowledgeGraph(liveOntologyGraphData);
      });
      document.getElementById("fdaiOntologyKgFit")?.addEventListener("click", () => {
        if (!isGovernanceLiveMode() || !liveOntologyGraphData) return;
        liveKgZoom = 1;
        renderLiveOntologyKnowledgeGraph(liveOntologyGraphData);
      });
      // Semantic Map unified zoom HUD (- / 맞춤 / +) & full-canvas Ctrl+Scroll zoom hint
      const semStage = document.querySelector('.panel-view[data-panel-id="ontology"] [data-graph-view-pane="semantic"]');
      const semTarget = document.getElementById("ontoSemanticZoomTarget");
      if (semStage && semTarget && !semStage.dataset.semZoomWired) {
        semStage.dataset.semZoomWired = "1";
        let semZoom = 1;
        const applySemZoom = (z) => {
          semZoom = Math.max(0.7, Math.min(1.6, +z.toFixed(2)));
          semTarget.style.transformOrigin = "0 0";
          semTarget.style.transform = Math.abs(semZoom - 1) < 0.01 ? "" : `scale(${semZoom})`;
          semTarget.style.width = Math.abs(semZoom - 1) < 0.01 ? "" : `${(100 / semZoom).toFixed(2)}%`;
        };
        document.getElementById("ontoSemanticZoomIn")?.addEventListener("click", () => applySemZoom(semZoom + 0.12));
        document.getElementById("ontoSemanticZoomOut")?.addEventListener("click", () => applySemZoom(semZoom - 0.12));
        document.getElementById("ontoSemanticZoomFit")?.addEventListener("click", () => applySemZoom(1));
        semStage.addEventListener("wheel", (e) => {
          if (!(e.ctrlKey || e.metaKey)) {
            if (typeof window.fdaiShowCanvasZoomHint === "function") {
              window.fdaiShowCanvasZoomHint(semStage);
            }
            return;
          }
          e.preventDefault();
          if (typeof window.fdaiHideCanvasZoomHint === "function") {
            window.fdaiHideCanvasZoomHint(semStage);
          }
          applySemZoom(semZoom + (e.deltaY < 0 ? 0.1 : -0.1));
        }, { passive: false });
      }
      document.querySelectorAll('.panel-view[data-panel-id="ontology"] [data-kg-edge-filter]').forEach((cb) => {
        cb.addEventListener("change", () => {
          if (isGovernanceLiveMode() && liveOntologyGraphData) {
            renderLiveOntologyKnowledgeGraph(liveOntologyGraphData);
          }
        });
      });

      const linList = document.getElementById("linInstanceList");
      linList?.addEventListener("click", async (e) => {
        if (!(e.target instanceof Element)) return;
        const btn = e.target.closest("[data-lin-live-pick]");
        if (!btn) return;
        const rid = btn.getAttribute("data-lin-live-pick") || "__all__";
        liveLineageSelectedId = rid;
        linList.querySelectorAll(".lin-inst-btn").forEach((b) => {
          const on = b === btn;
          b.classList.toggle("is-active", on);
          b.setAttribute("aria-selected", String(on));
        });
        const lt = document.getElementById("linInspTitle");
        const ls = document.getElementById("linInspSub");
        const lb = document.getElementById("linInspBadge");
        const activeBadge = document.getElementById("linActiveTargetBadge");
        if (rid === "__all__") {
          liveLineageTargetDetail = null;
          const tot = isGovernanceLiveMode() ? liveOntologyTotalRes : 2213;
          if (lt) lt.textContent = `전체 ${tot != null ? Number(tot).toLocaleString("ko-KR") : "-"}개 온톨로지 통합 계통`;
          if (ls) ls.textContent = isGovernanceLiveMode() ? "실시간 통합 관측 계통" : "표본 통합 계통";
          setBadgeEl(lb, "live", isGovernanceLiveMode() ? "실제 운영 DB" : "Sample", true);
          setBadgeEl(activeBadge, "live", `전체 ${tot != null ? Number(tot).toLocaleString("ko-KR") : "-"}개 리소스`, true);
          renderLineageInspectorTab();
          return;
        }
        const nm = btn.getAttribute("data-lin-live-name") || rid;
        const rt = btn.getAttribute("data-lin-live-type") || "Resource";
        const sub = btn.getAttribute("data-lin-live-sub") || "-";
        if (lt) lt.textContent = nm;
        if (ls) ls.textContent = `${hResourceType(rt)} · ${sub}`;
        if (activeGovernancePanelId() === "ontology") selSetItem(`lin:${rid}`);
        setBadgeEl(lb, "live", isGovernanceLiveMode() ? "PG 실측" : "Sample", true);
        setBadgeEl(activeBadge, "live", truncateAsciiEllipsis(nm, 26), true);
        if (!isGovernanceLiveMode()) {
          liveLineageTargetDetail = SAMPLE_LINEAGE_DATA;
          renderLineageInspectorTab();
          return;
        }
        const seq = ++linTargetSeq;
        const resp = await govFetchAbortable("onto:lineage-target", `/api/v1/governance/ontology/lineage?resource_id=${encodeURIComponent(rid)}&include_audit=true`);
        if (seq !== linTargetSeq || resp?.aborted || !isGovernanceLiveMode()) return;
        if (resp && resp.ok && resp.data && resp.data.data) {
          liveLineageTargetDetail = resp.data.data;
          renderLineageInspectorTab();
        }
      });
      document.getElementById("linShowAllFleetBtn")?.addEventListener("click", () => {
        const firstAll = document.querySelector('#linInstanceList [data-lin-live-pick="__all__"]');
        if (firstAll) firstAll.click();
      });
      ["linResSearch", "linTypeFilter", "linStatusFilter"].forEach((id) => {
        const el = document.getElementById(id);
        const rerender = () => {
          if (isGovernanceLiveMode()) {
            if (typeof linGraphState !== "undefined" && Array.isArray(linGraphState.nodes) && linGraphState.nodes.length > 0) return;
            renderLineageExplorerList(liveOntologyItems, liveOntologyTotalRes, liveOntologyLinkCnt, false);
          } else {
            renderLineageExplorerList(SAMPLE_LINEAGE_ITEMS, 2213, 6842, true);
          }
        };
        el?.addEventListener("input", rerender);
        el?.addEventListener("change", rerender);
      });
      document.querySelectorAll(".lin-tab-btn[data-lin-tab]").forEach((btn) => {
        btn.addEventListener("click", () => {
          liveLineageActiveTab = btn.getAttribute("data-lin-tab") || "transform";
          document.querySelectorAll(".lin-tab-btn[data-lin-tab]").forEach((b) => {
            const on = b === btn;
            b.classList.toggle("is-active", on);
            b.setAttribute("aria-selected", String(on));
          });
          if (!applyingGovernanceUrlState && window.FdaiUrlState && activeGovernancePanelId() === "ontology") {
            window.FdaiUrlState.set({ lin_tab: liveLineageActiveTab === "transform" ? null : liveLineageActiveTab });
          }
          renderLineageInspectorTab();
        });
      });
      document.getElementById("linJumpInstance")?.addEventListener("click", () => {
        document.querySelector('.panel-view[data-panel-id="ontology"] [data-graph-view-btn="instance"]')?.click();
      });
    })();

