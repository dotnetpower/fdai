    function hydrateLiveArchitecture(payload) {
      if (!payload || typeof payload.total_resources !== "number") return;
      const nodes = Array.isArray(payload.nodes) ? payload.nodes : (Array.isArray(payload.top_resources) ? payload.top_resources : []);
      const edges = Array.isArray(payload.edges) ? payload.edges : (Array.isArray(payload.sample_links) ? payload.sample_links : []);
      const containers = Array.isArray(payload.containers) ? payload.containers : [];
      const views = Array.isArray(payload.views) ? payload.views : [];
      const sum = payload.summary || {};
      const snap = payload.active_snapshot || {};
      const primaryLoc = payload.locations?.[0]?.location || "미측정";
      const sig = `${payload.active_scope || "all"}:${payload.total_resources}:${payload.total_links || 0}:${snap.id || ""}:${nodes.length}:${edges.length}`;
      const skipSvgRebuild = sig === lastArchSignature && archNodesById.size > 0;
      lastArchSignature = sig;

      archCurrentNodes = nodes;
      archCurrentEdges = edges;
      archLastContainers = containers;
      archNodesById = new Map();
      nodes.forEach((n) => {
        if (n && n.id) archNodesById.set(n.id, n);
      });
      if (payload.active_scope) archCurrentScope = String(payload.active_scope);

      const vnetCnt = Number(sum.vnet_count ?? 0);
      const snetCnt = Number(sum.subnet_count ?? 0);
      const peCnt = Number(sum.private_endpoint_count ?? 0);
      const nsgCnt = Number(sum.nsg_count ?? 0);

      const topArchTypes = Object.entries(nodes.reduce((acc, n) => {
        const k = hResourceType(n.resource_type || "Resource");
        acc[k] = (acc[k] || 0) + 1;
        return acc;
      }, {})).sort((a, b) => b[1] - a[1]).slice(0, 3).map(([k, v]) => `${k} ${v}개`).join(" · ") || "집계 중";
      const topRgList = containers.filter((c) => c && c.name).slice(0, 3)
        .map((c) => `${c.name}${typeof c.node_count === "number" ? ` (${c.node_count})` : ""}`).join(" · ") || "집계 중";
      const locList = (Array.isArray(payload.locations) ? payload.locations : []).slice(0, 3)
        .map((l) => `${l.location || "-"}${typeof l.count === "number" ? ` (${l.count})` : ""}`).join(" · ") || primaryLoc;
      const archSnapTs = snap.completed_at ? hTimestamp(snap.completed_at) : "최신 스냅샷";

      setPanelStatPillMeta(
        "architecture", 0,
        `${Number(payload.total_resources).toLocaleString("ko-KR")}개`,
        "시스템 구성도 · 활성 스냅샷 리소스 집계",
        `전체 관측 리소스|${Number(payload.total_resources).toLocaleString("ko-KR")}개;현재 토폴로지 표시|${nodes.length}개 (경계 ${containers.length}개);상위 리소스 유형|${topArchTypes};주요 배포 지역|${locList};기준 시각|${archSnapTs}`,
        `활성 스냅샷에서 총 ${Number(payload.total_resources).toLocaleString("ko-KR")}개의 클라우드 리소스를 관측했으며, 현재 구성도 뷰에 ${nodes.length}개 노드와 ${containers.length}개 경계를 배치했습니다.`,
        null,
        { href: "/governance/ontology", hrefLabel: "온톨로지 상세 탐색", badge: `${containers.length}개 경계`, tone: "live" }
      );
      setPanelStatPillMeta(
        "architecture", 1,
        `${Number(payload.total_links || 0).toLocaleString("ko-KR")}개`,
        "시스템 구성도 · 검증된 의존성 연결",
        `전체 검증 링크|${Number(payload.total_links || 0).toLocaleString("ko-KR")}개;현재 표시 엣지|${edges.length}개;선택 스코프|${payload.active_scope || "전체"};활용 용도|장애 전파 경로 · 1~3홉 영향 분석;기준 시각|${archSnapTs}`,
        `리소스 소속, 네트워크 연결, 보안 정책 바인딩을 포함해 ${Number(payload.total_links || 0).toLocaleString("ko-KR")}개의 검증된 관계 링크가 연결되어 있습니다.`,
        null,
        { href: "/governance/blast-radius", hrefLabel: "변경 영향 분석 열기", badge: `표시 ${edges.length}개`, tone: "live" }
      );
      setPanelStatPillMeta(
        "architecture", 2,
        `${Number(payload.resource_group_count || 0)}개`,
        "시스템 구성도 · 리소스 그룹 분포",
        `관측 리소스 그룹|${Number(payload.resource_group_count || 0)}개;주요 리소스 그룹|${topRgList};주요 배포 지역|${locList};현재 스코프|${payload.active_scope || "전체"}`,
        `인벤토리에서 관측된 ${Number(payload.resource_group_count || 0)}개 리소스 그룹의 배포 분포입니다. 상단 스코프 선택기로 특정 리소스 그룹에 집중할 수 있습니다.`,
        null,
        { href: "/governance/scope", hrefLabel: "관리 대상 범위 확인", badge: primaryLoc, tone: "live" }
      );
      setPanelStatPillMeta(
        "architecture", 3,
        `PE ${peCnt} · VNet ${vnetCnt}`,
        "시스템 구성도 · 네트워크 격리 경계",
        `가상 네트워크 (VNet)|${vnetCnt}개;서브넷 (Subnet)|${snetCnt}개;프라이빗 엔드포인트 (PE)|${peCnt}개;네트워크 보안 그룹 (NSG)|${nsgCnt}개;점검 초점|외부 노출 경로 차단 및 사설 통신 격리`,
        `현재 관측 범위 내 VNet ${vnetCnt}개, Subnet ${snetCnt}개, Private Endpoint ${peCnt}개, NSG ${nsgCnt}개로 구성된 네트워크 경계 현황입니다.`,
        null,
        { href: "/governance/rules", hrefLabel: "네트워크 보안 규칙 확인", badge: peCnt > 0 ? "사설 연결 활성" : "경계 확인", tone: "live" }
      );

      const summaryBadge = document.getElementById("archSummaryBadge");
      const snapTs = snap.completed_at ? ` · 기준 ${hTimestamp(snap.completed_at)}` : "";
      setBadgeEl(summaryBadge, "neutral", nodes.length < payload.total_resources ? `${Number(payload.total_resources).toLocaleString("ko-KR")}개 중 ${nodes.length}개 표시` : `리소스 ${nodes.length}개 모두 표시`, false);
      if (summaryBadge) {
        summaryBadge.setAttribute("data-ut-tip", `Private Endpoint ${peCnt}개 · VNet ${vnetCnt}개 · Subnet ${snetCnt}개 · NSG ${nsgCnt}개${snapTs}`);
      }
      const footEl = document.getElementById("archFootSummary");
      if (footEl) {
        const all = Number(payload.total_resources).toLocaleString("ko-KR");
        footEl.textContent = nodes.length < payload.total_resources
          ? `전체 ${all}개 중 주요 리소스 ${nodes.length}개를 그렸습니다. 다른 리소스는 검색하거나 범위를 고르면 보입니다.`
          : `리소스 ${nodes.length}개와 연결 ${edges.length}개를 모두 그렸습니다.`;
      }

      // 1. Update #archScopeSelect from payload.views preserving active selection
      const scopeSel = document.getElementById("archScopeSelect");
      if (scopeSel && !views.length) {
        clearEl(scopeSel);
        scopeSel.appendChild(mkEl("option", { value: "all" }, "읽은 리소스 없음"));
      }
      if (scopeSel && views.length) {
        clearEl(scopeSel);
        views.forEach((v) => {
          const opt = mkEl("option", { value: String(v.id || "") }, String(v.label || v.id || ""));
          if (v.id === archCurrentScope) opt.selected = true;
          scopeSel.appendChild(opt);
        });
        scopeSel.value = archCurrentScope;
      }

      const urlNode = selGetItem() || (window.FdaiUrlState ? window.FdaiUrlState.getParam("node", "") : "");
      const urlView = window.FdaiUrlState ? window.FdaiUrlState.getParam("view", "") : "";
      if (typeof switchArchViewMode === "function") {
        if (urlView === "netpath") switchArchViewMode("netpath", false);
        else if (urlView === "topology" || urlView === "topo") switchArchViewMode("topo", false);
      }
      const resolvedUrlId = urlNode && typeof resolveArchTargetNodeId === "function"
        ? resolveArchTargetNodeId(urlNode, payload)
        : (urlNode && archNodesById.has(urlNode) ? urlNode : "");
      const deepLinkKey = urlNode ? `${payload.active_scope || "all"}|${urlNode}` : "";
      const isFreshDeepLink = Boolean(resolvedUrlId && deepLinkKey && activeGovernancePanelId() === "architecture" && window.__archLastDeepLinkedKey !== deepLinkKey);
      if (isFreshDeepLink) selectedArchNodeId = resolvedUrlId;
      else if (selectedArchNodeId && archNodesById.has(selectedArchNodeId)) { /* preserve live-pulse selection */ }
      else if (resolvedUrlId) selectedArchNodeId = resolvedUrlId;
      else selectedArchNodeId = nodes.length > 0 ? nodes[0].id : null;

      // 3. Render dynamic SVG & real resource tree (skip rebuild if unchanged to prevent pulse jitter)
      if (!skipSvgRebuild) {
        const scrollEl = document.getElementById("archSvgScrollInner") || document.getElementById("archSvgStage");
        const prevScrollL = scrollEl ? scrollEl.scrollLeft : 0;
        const prevScrollT = scrollEl ? scrollEl.scrollTop : 0;
        renderArchitectureDynamicSvg(payload);
        if (scrollEl && !isFreshDeepLink) { scrollEl.scrollLeft = prevScrollL; scrollEl.scrollTop = prevScrollT; }
        const searchQ = document.getElementById("archResSearch")?.value || "";
        renderArchitectureTree(nodes, containers, searchQ);
      }

      // 4. Populate real Source/Target selects for Network Path BFS
      const srcSel = document.getElementById("archPathSrc");
      const dstSel = document.getElementById("archPathDst");
      if (srcSel && dstSel && nodes.length) {
        const urlSrc = window.FdaiUrlState ? window.FdaiUrlState.getParam("src", "") : "";
        const urlDst = window.FdaiUrlState ? window.FdaiUrlState.getParam("dst", "") : "";
        const prevSrc = srcSel.value && archNodesById.has(srcSel.value) ? srcSel.value : (urlSrc && archNodesById.has(urlSrc) ? urlSrc : (edges[0]?.source || nodes[0].id));
        const prevDst = dstSel.value && archNodesById.has(dstSel.value) ? dstSel.value : (urlDst && archNodesById.has(urlDst) ? urlDst : (edges[0]?.target || (nodes[1] ? nodes[1].id : nodes[0].id)));
        const populateSel = (selEl) => {
          clearEl(selEl);
          const lblFreq = new Map();
          nodes.forEach((n) => {
            const base = `${truncateAsciiEllipsis(n.display_name || n.name, 30)} · ${hResourceType(n.resource_type)}`;
            lblFreq.set(base, (lblFreq.get(base) || 0) + 1);
          });
          nodes.forEach((n, idx) => {
            const base = `${truncateAsciiEllipsis(n.display_name || n.name, 30)} · ${hResourceType(n.resource_type)}`;
            const text = (lblFreq.get(base) || 0) > 1
              ? `${base} [${truncateAsciiEllipsis(n.resource_group || shortRefName(n.id) || `#${idx + 1}`, 18)}]`
              : base;
            selEl.appendChild(mkEl("option", { value: String(n.id || "") }, text));
          });
        };
        populateSel(srcSel);
        populateSel(dstSel);
        srcSel.value = prevSrc;
        dstSel.value = prevDst;
        updateArchPath(false);
      }

      if (selectedArchNodeId && archNodesById.has(selectedArchNodeId)) {
        if (isFreshDeepLink) window.__archLastDeepLinkedKey = deepLinkKey;
        selectArchNode(selectedArchNodeId, { updateUrl: false, openInspector: isFreshDeepLink && !govDrawerIsMarkedClosed(), scrollCanvas: isFreshDeepLink, highlightFocus: Boolean(resolvedUrlId), focusContainerId: payload.focused_container_id || "" });
      }
    }

    function hydrateLiveWorkflows(payload) {
      if (!payload) return;
      if (localWorkflowDraftActive) return;
      const list = Array.isArray(payload.workflows) ? payload.workflows : (Array.isArray(payload.items) ? payload.items : []);
      const sel = document.getElementById("wfTemplateSelect");
      LIVE_WF_TEMPLATES = {};
      if (!sel) return;
      clearEl(sel);
      if (!list.length) {
        sel.appendChild(mkEl("option", { value: "" }, "등록된 자동화 없음"));
        applyWfTemplate("");
        const none = "등록된 자동화가 없습니다. 왼쪽에서 단계를 추가해 새로 만드세요.";
        const stepList = document.getElementById("wfStepTreeList");
        if (stepList) { clearEl(stepList); stepList.appendChild(mkEl("div", { className: "tree-group-lbl" }, "단계 없음")); }
        const wfSvg = document.getElementById("wfDynamicSvg");
        if (wfSvg) {
          clearEl(wfSvg);
          wfSvg.appendChild(mkSvgEl("text", { x: "480", y: "110", "text-anchor": "middle", "font-size": "13", fill: "var(--cs-text-soft)" }, none));
        }
        return;
      }
      const wfStudioActiveSelection = typeof window.__wfStudioGetActiveSelection === "function"
        ? window.__wfStudioGetActiveSelection()
        : null;
      const preferredDraftId = String(wfStudioActiveSelection?.draftId || "").trim();
      const preferredName = String(wfStudioActiveSelection?.name || "").trim();
      let matchedKey = "";
      list.forEach((wf, idx) => {
        const wfName = String(wf.workflow_name || wf.name || wf.definition_id || `workflow-${idx + 1}`).trim();
        const wfVer = String(wf.workflow_version || "1.0.0").trim();
        const wfMode = String(wf.lifecycle || "shadow").trim();
        const key = `db:${wfName}:${idx}`;
        const steps = Array.isArray(wf.step_ids) ? wf.step_ids.filter(Boolean) : [];
        const fileName = `${wfName}.v${wfVer}.yaml`;
        const antiScope = wf.workflow_document && typeof wf.workflow_document.anti_scope === "string"
          ? wf.workflow_document.anti_scope
          : "";
        const yamlText = [
          `name: ${wfName}`,
          `version: ${wfVer}`,
          `mode: ${wfMode} # 운영 카탈로그 정의 로드`,
          `origin: ${wf.origin || "upstream"}`,
          `owner: ${wf.owner_ref || "system"}`,
          `steps: [${steps.join(", ")}]`,
          `guard: Forseti.evaluate_policy(max_policy_escapes=0)`,
          `approval: Var.require_human(no_self_approval=true)`
        ].join("\n");
        const wfTitleKo = hWorkflowName(wfName);
        const modeShort = wfMode.toLowerCase() === "shadow" ? "관찰 전용" : hCleanParens(hMode(wfMode));
        const defId = String(wf.definition_id || "");
        const draftId = String(wf.draft_id || "");
        LIVE_WF_TEMPLATES[key] = {
          name: fileName,
          rawName: wfName,
          version: wfVer,
          revision: Number(wf.revision || 0),
          file: fileName,
          displayTitle: wfTitleKo,
          definitionId: defId,
          draftId,
          mode: wfMode,
          origin: wf.origin || "upstream",
          owner: wf.owner_ref || "system",
          steps,
          workflowDocument: wf.workflow_document || null,
          staticValidation: wf.static_validation || null,
          antiScope,
          n1: steps[0] ? hAction(steps[0]) : "Heimdall 트리거",
          n2: `정책 가드 · ${modeShort}`,
          n3: "운영자 승인 필수",
          n4: `${steps.length ? hAction(steps[steps.length - 1]) : "격리 실행"}`,
          yaml: yamlText,
          msg: hCleanParens(`실DB 워크플로 · ${wfTitleKo} · ${steps.length}단계 · ${modeShort} 로드 완료 · 3단계 담당자 승인 관문 필수`)
        };
        if (!matchedKey && preferredDraftId && (draftId === preferredDraftId || defId === preferredDraftId)) {
          matchedKey = key;
        } else if (!matchedKey && preferredName && wfName === preferredName) {
          matchedKey = key;
        }
        const draftPrefix = wf.origin === "operator-draft" ? "[내 초안] " : "";
        sel.appendChild(mkEl("option", { value: key }, hCleanParens(`${draftPrefix}${wfTitleKo} · ${modeShort} · ${steps.length}단계`)));
      });
      const urlItem = window.FdaiUrlState ? String(window.FdaiUrlState.get().item || "").trim() : "";
      const urlStepRaw = window.FdaiUrlState ? window.FdaiUrlState.get().step : null;
      const firstKey = (urlItem && LIVE_WF_TEMPLATES[urlItem])
        ? urlItem
        : (Object.keys(LIVE_WF_TEMPLATES).find((k) => urlItem && (LIVE_WF_TEMPLATES[k].draftId === urlItem || LIVE_WF_TEMPLATES[k].definitionId === urlItem || LIVE_WF_TEMPLATES[k].rawName === urlItem))
          || matchedKey
          || Object.keys(LIVE_WF_TEMPLATES)[0]);
      sel.value = firstKey;
      applyWfTemplate(firstKey);
      if (urlStepRaw != null && urlStepRaw !== "" && typeof window.__wfStudioApplyStepFromUrl === "function") {
        window.__wfStudioApplyStepFromUrl(Number(urlStepRaw));
      }
    }

    function hydrateLiveKnowledge(payload) {
      if (!payload) return;
      const ck = payload.cloud_knowledge || {};
      const ps = payload.provider_states || {};
      const docCnt = typeof ck.catalog_documents === "number" ? ck.catalog_documents : null;
      const fwCnt = typeof ck.framework_projection_count === "number" ? ck.framework_projection_count : null;
      const chunkCnt = typeof ck.knowledge_chunks === "number" ? ck.knowledge_chunks : null;
      const ghSources = Array.isArray(payload.github_sources?.sources) ? payload.github_sources.sources : [];
      const ghCount = Number(payload.github_sources?.source_count || ghSources.length || 0);
      const glCount = Number(payload.gitlab_sources?.source_count || (Array.isArray(payload.gitlab_sources?.sources) ? payload.gitlab_sources.sources.length : 0) || 0);
      const adoCount = Number(payload.azure_devops_sources?.source_count || (Array.isArray(payload.azure_devops_sources?.sources) ? payload.azure_devops_sources.sources.length : 0) || 0);
      const ghConnected = ps.github === "measured" && (payload.github_sources?.connected === true || ghCount > 0);
      const glConnected = ps.gitlab === "measured" && (payload.gitlab_sources?.connected === true || glCount > 0);
      const adoConnected = ps.azure_devops === "measured" && (payload.azure_devops_sources?.connected === true || adoCount > 0);
      const docsConnected = ps.documents === "measured" && (docCnt == null || docCnt > 0);
      const connectedCnt = [docsConnected, ghConnected, glConnected, adoConnected].filter(Boolean).length;

      const connStateKo = (on) => (on ? "연결됨" : "미연결");
      const docStatusKo = docsConnected
        ? (docCnt != null ? `연결됨 (${Number(docCnt).toLocaleString("ko-KR")}건)` : "연결됨")
        : "미연결";
      const ghStatusKo = ghConnected ? `연결됨 (${ghCount}개 저장소)` : "미연결";

      // 1. Knowledge overview stat pills (aligned with exact pill labels!)
      setPanelStatPillMeta(
        "knowledge", 0,
        `${connectedCnt} / 4`,
        "지식 관리 · 연동 지식 소스 현황",
        `운영 문서|${docStatusKo};GitHub|${ghStatusKo};GitLab|${connStateKo(glConnected)};Azure DevOps|${connStateKo(adoConnected)}`,
        connectedCnt >= 4
          ? "지식을 가져올 수 있는 4곳이 모두 연결되어 있습니다."
          : `지식을 가져올 수 있는 4곳 중 ${connectedCnt}곳이 연결되어 있습니다. 나머지는 외부 연동 설정에서 읽기 전용으로 연결할 수 있습니다.`,
        null,
        { href: "/settings/integrations", hrefLabel: "외부 연동 설정 열기", badge: `${connectedCnt} / 4 활성`, tone: connectedCnt > 0 ? "live" : "neutral" }
      );
      setPanelStatPillMeta(
        "knowledge", 1,
        docCnt != null ? `${Number(docCnt).toLocaleString("ko-KR")}건` : "미측정",
        "지식 관리 · 검색 색인 문서 집계",
        `색인 문서|${docCnt != null ? `${Number(docCnt).toLocaleString("ko-KR")}건` : "미측정"};프레임워크 기준|${fwCnt != null ? `${fwCnt}종` : "미측정"}${chunkCnt != null ? `;직접 올린 자료 단락|${Number(chunkCnt).toLocaleString("ko-KR")}개` : ""}`,
        docCnt != null
          ? `운영 문서 ${Number(docCnt).toLocaleString("ko-KR")}건을 검색할 수 있습니다. 질문에 답할 때 이 문서들을 근거로 씁니다.`
          : "검색할 수 있는 문서 수가 아직 집계되지 않았습니다.",
        null,
        { href: "/governance/documents", hrefLabel: "운영 문서 라이브러리 열기", badge: docCnt != null ? "색인 활성" : "미측정", tone: docCnt != null ? "live" : "neutral" }
      );
      setPanelStatPillMeta(
        "knowledge", 2,
        "미측정",
        "지식 관리 · 24h 답변 인용 집계",
        `최근 24시간 인용|미측정;검색 가능한 문서|${docCnt != null ? `${Number(docCnt).toLocaleString("ko-KR")}건` : "미측정"}`,
        "최근 24시간 동안 답변에 인용된 횟수는 아직 수집되지 않습니다. 검색할 수 있는 문서는 운영 문서 화면에서 볼 수 있습니다.",
        null,
        { href: "/governance/documents", hrefLabel: "운영 문서 확인", badge: "집계 대기", tone: "neutral" }
      );
      setPanelStatPillMeta(
        "knowledge", 3,
        "미측정",
        "지식 관리 · 90일 미갱신 신선도 점검",
        `오래된 문서|미측정;점검 기준|90일 넘게 고치지 않은 문서;전체 문서|${docCnt != null ? `${Number(docCnt).toLocaleString("ko-KR")}건` : "미측정"}`,
        "90일 넘게 고치지 않은 문서 수는 아직 수집되지 않습니다. 문서별 상태는 운영 문서 화면에서 확인하세요.",
        null,
        { href: "/governance/documents", hrefLabel: "문서 최신성 확인", badge: "점검 대기", tone: "neutral" }
      );

      const kPanel = document.querySelector('.panel-view[data-panel-id="knowledge"]');
      if (kPanel) {
        const setSourceStatus = (cardEl, tone, text) => {
          const st = cardEl?.querySelector("[data-source-status], .cs-badge");
          if (!st) return;
          clearEl(st);
          st.className = "cs-status-inline";
          st.appendChild(mkStatusInline(tone, text));
        };
        const docCard = kPanel.querySelector('[data-jump-panel="documents"]');
        if (docCard) {
          docCard.classList.toggle("is-unconnected", !docsConnected);
          setSourceStatus(docCard, docsConnected ? "live" : "neutral", docCnt != null ? `${docCnt}건 색인됨` : "미측정");
          const metaSpan = docCard.querySelector(".wb-item-meta span");
          if (metaSpan) {
            metaSpan.textContent = `프레임워크 기준 ${fwCnt ?? "-"}종 · 최근 24시간 인용 미측정`;
          }
        }
        const updateConnCard = (panelKey, connected, countVal) => {
          const card = kPanel.querySelector(`[data-jump-panel="${panelKey}"]`);
          if (!card) return;
          const hasCount = typeof countVal === "number" && Number.isFinite(countVal) && countVal > 0;
          card.classList.toggle("is-unconnected", !connected);
          setSourceStatus(card, connected ? "live" : "auto", connected ? (hasCount ? `${countVal}개 저장소` : "연결됨") : "미연결 · 설정 필요");
          const metaSpan = card.querySelector(".wb-item-meta span");
          if (metaSpan) metaSpan.textContent = connected ? (hasCount ? `등록 저장소 ${countVal}건` : "연결 확인됨") : "동기화 상태: 미연결";
        };
        updateConnCard("github", ghConnected, ghCount);
        updateConnCard("gitlab", glConnected, glCount);
        updateConnCard("azure-devops", adoConnected, adoCount);
        const setSide = (id, v) => { const el = document.getElementById(id); if (el) el.textContent = v; };
        setSide("knowSideDocCount", docCnt != null ? `${Number(docCnt).toLocaleString("ko-KR")}건` : "미측정");
        setSide("knowSideFwCount", fwCnt != null ? `${Number(fwCnt).toLocaleString("ko-KR")}종` : "미측정");
        setSide("knowSideGhState", ghConnected ? `연결됨 (${ghCount}개 저장소)` : "미연결");
        setSide("knowSideOtherState", (glConnected || adoConnected) ? `GitLab ${glConnected ? "연결" : "미연결"} · Azure DevOps ${adoConnected ? "연결" : "미연결"}` : "모두 미연결");

        const tbody = kPanel.querySelector("table.cs-table tbody");
        const catItems = Array.isArray(ck.recent_catalog_items) ? ck.recent_catalog_items : [];
        if (tbody) {
          const renderKnowledgeRows = () => {
            const qVal = (document.getElementById("govKnowledgeSearch")?.value || "").trim().toLowerCase();
            const srcFilter = document.getElementById("govKnowledgeSrcFilter")?.value || "all";
            {
              const kChips = [];
              if (qVal) kChips.push({ label: `검색: ${qVal}`, onRemove: () => { const i = document.getElementById("govKnowledgeSearch"); if (i) i.value = ""; renderKnowledgeRows(); } });
              if (srcFilter !== "all") kChips.push({ label: `원본: ${srcFilter}`, onRemove: () => { const s = document.getElementById("govKnowledgeSrcFilter"); if (s) s.value = "all"; renderKnowledgeRows(); } });
              renderActiveFilterBar("govKnowledgeActiveFilters", kChips, () => {
                const i = document.getElementById("govKnowledgeSearch"); if (i) i.value = "";
                const s = document.getElementById("govKnowledgeSrcFilter"); if (s) s.value = "all";
                renderKnowledgeRows();
              });
            }
            clearEl(tbody);
            const filtered = catItems.filter((it) => {
              const titleTxt = hInlineMachineText(it.title || hRuleKey(it.rule_id) || "-");
              const rtypeKo = hResourceType(it.resource_type || "azure-resource");
              const kindKo = it.document_kind === "rule" ? "운영 문서" : (it.document_kind || "지식 문서");
              if (srcFilter !== "all" && !kindKo.includes(srcFilter)) return false;
              if (qVal && !`${titleTxt} ${rtypeKo} ${it.rule_id || ""} ${kindKo}`.toLowerCase().includes(qVal)) return false;
              return true;
            });
            if (filtered.length > 0) {
              const frag = document.createDocumentFragment();
              filtered.forEach((it) => {
                const rawTitleTxt = hInlineMachineText(it.title || "");
                const rtypeKo = hResourceType(it.resource_type || "azure-resource");
                const ruleKo = it.rule_id ? hRuleKey(it.rule_id) : "";
                const hasTrailingEnSlug = /·\s*[a-z][a-z0-9\s_-]+$/i.test(rawTitleTxt);
                const titleTxt = (ruleKo && (!rawTitleTxt || hasTrailingEnSlug))
                  ? `${rtypeKo} · ${ruleKo}`
                  : (rawTitleTxt || ruleKo || "-");
                const kindKo = it.document_kind === "rule" ? "운영 기준 문서" : (it.document_kind || "지식 문서");
                const itemKey = String(it.id || `knowledge:${it.rule_id || it.ordinal || titleTxt}`);
                const parts = it.document_kind === "rule" ? govDocParts(it.excerpt) : null;
                const actionKo = parts?.action ? hAction(parts.action) : "";
                const openDocHref = selBuildUrl("documents", itemKey);
                const tr = mkEl("tr", {
                  className: "gov-rule-row",
                  tabindex: "0",
                  "data-knowledge-item": itemKey
                });
                const kTitleTd = mkEl("td", { className: "cell-strong" });
                kTitleTd.appendChild(mkEl("span", null, titleTxt));
                if (typeof mkGovCopyChip === "function") {
                  kTitleTd.appendChild(mkEl("span", { style: "margin-left:6px" }));
                  kTitleTd.appendChild(mkGovCopyChip(it.rule_id || itemKey, it.rule_id || "ID 복사"));
                }
                tr.appendChild(kTitleTd);
                tr.appendChild(mkEl("td", { className: "cell-muted", style: "white-space:nowrap" }, kindKo));
                const kCiteTd = mkEl("td", { className: "cell-num" });
                if (typeof it.citations_24h === "number" && Number.isFinite(it.citations_24h)) {
                  kCiteTd.textContent = `${Number(it.citations_24h).toLocaleString("ko-KR")}회`;
                } else {
                  kCiteTd.textContent = "미측정";
                }
                tr.appendChild(kCiteTd);
                tr.appendChild(mkEl("td", { className: "cell-muted" }, ruleKo ? `${rtypeKo} · ${ruleKo}` : rtypeKo));
                const td5 = mkEl("td");
                td5.appendChild(mkStatusInline("live", "색인 완료"));
                tr.appendChild(td5);
                const openKnowledgeDrawer = () => {
                  tbody.querySelectorAll("tr").forEach((r) => r.classList.toggle("is-selected", r === tr));
                  if (activeGovernancePanelId() === "knowledge") selSetItem(itemKey);
                  if (typeof window.fdaiOpenFloatingDrawer === "function") {
                    window.fdaiOpenFloatingDrawer({
                      title: titleTxt,
                      subtitle: kindKo,
                      badgeText: "색인 완료",
                      badgeTone: "live",
                      itemId: itemKey,
                      body: govDocSummaryKo({ resource: rtypeKo, action: actionKo }).join(" "),
                      facts: [
                        ["대상 리소스", rtypeKo],
                        ["관련 조치", actionKo],
                        // The list carries a shortened text: show the requirement only when it is complete.
                        ["규칙 원문", parts?.action ? parts.rule.replace(/`/g, "") : ""],
                        ["분류", it.category ? hCategory(it.category) : ""],
                        ["심각도", it.severity ? hSeverity(it.severity) : ""],
                        ["문서 묶음", it.collection_label || hCollection(it.collection)]
                      ].filter(([, v]) => v),
                      techFacts: [
                        ["문서 ID", itemKey],
                        ["규칙 ID", it.rule_id],
                        ["조치 ID", parts?.action]
                      ].filter(([, v]) => v),
                      footerLinks: [{ label: "문서 전체 보기", href: openDocHref }]
                    });
                  }
                };
                govRowActionMap.set(tr, openKnowledgeDrawer);
                frag.appendChild(tr);
              });
              tbody.appendChild(frag);
              bindDelegatedTableRowClicks(tbody);
            } else {
              const tr = mkEl("tr");
              tr.appendChild(mkEl("td", { colspan: "5", style: "text-align:center;color:var(--cs-text-soft);padding:16px" }, catItems.length ? "검색 · 필터 조건에 일치하는 지식 문서가 없습니다." : "PostgreSQL 카탈로그에 색인된 문서가 없습니다."));
              tbody.appendChild(tr);
            }
          };
          window.__govRenderKnowledgeRows = () => {
            renderKnowledgeRows();
          };
          if (!kPanel.dataset.knowledgeFiltersWired) {
            kPanel.dataset.knowledgeFiltersWired = "1";
            document.getElementById("govKnowledgeSearch")?.addEventListener("input", govDebounce(() => {
              const qv = (document.getElementById("govKnowledgeSearch")?.value || "").trim();
              if (!applyingGovernanceUrlState && window.FdaiUrlState && activeGovernancePanelId() === "knowledge") {
                window.FdaiUrlState.set({ q: qv || null });
              }
              window.__govRenderKnowledgeRows?.();
            }, 220));
            document.getElementById("govKnowledgeSrcFilter")?.addEventListener("change", () => {
              const sv = document.getElementById("govKnowledgeSrcFilter")?.value || "all";
              if (!applyingGovernanceUrlState && window.FdaiUrlState && activeGovernancePanelId() === "knowledge") {
                window.FdaiUrlState.set({ k_src: sv === "all" ? null : sv });
              }
              window.__govRenderKnowledgeRows?.();
            });
          }
          renderKnowledgeRows();
        }
      }

      // 2. Hydrate github panel honestly (unified .cs-connector-empty when disconnected; hide redundant empty KPI strip)
      const gPanel = document.querySelector('.panel-view[data-panel-id="github"]');
      const ghEmptyEl = document.getElementById("githubEmptyOnboarding");
      const ghWbEl = document.getElementById("githubConnectedWorkbench");
      const ghStatEl = document.getElementById("githubStatStrip");
      if (ghEmptyEl) ghEmptyEl.hidden = ghCount > 0;
      if (ghWbEl) ghWbEl.hidden = ghCount === 0;
      if (ghStatEl) ghStatEl.hidden = ghCount === 0;
      if (ps.github !== "measured" || ghCount === 0) {
        setPanelStatPillMeta(
          "github", 0, "미연결", "지식 연동 · GitHub 저장소 미등록",
          "연결 상태|미연결;등록 저장소|없음;필수 선행 작업|읽기 전용 GitHub App 연결;권한 경계|조회 전용 (직접 쓰기 차단)",
          "연결된 GitHub 저장소가 없습니다. 외부 연동 설정에서 읽기 전용 GitHub App을 등록하면 운영 런북과 기준선 동기화가 시작됩니다.",
          null,
          { href: "/settings/integrations", hrefLabel: "외부 연동 설정 열기", badge: "미연결", tone: "auto" }
        );
        setPanelStatPillMeta(
          "github", 1, "미수집", "지식 연동 · 연동 대기",
          "색인 파일|미수집;연결 상태|미연결;수집 예정 유형|런북 Markdown · Terraform/IaC 기준선;다음 단계|외부 연동에서 저장소 허용 목록 등록",
          "GitHub 저장소가 연결되면 허용 목록에 등록된 런북과 기준선 파일이 자동으로 색인됩니다.",
          null,
          { href: "/settings/integrations", hrefLabel: "GitHub 연동 설정 열기", badge: "미수집", tone: "neutral" }
        );
        setPanelStatPillMeta(
          "github", 2, "미수집", "지식 연동 · 이력 대기",
          "24h 런북 인용|이력 없음;연결 상태|미연결;출처 보존|커밋 SHA · 파일 경로 함께 제공",
          "GitHub 저장소 연동이 완료되면 장애 분석과 AI 답변에서 인용된 런북 이력이 자동으로 추적됩니다.",
          null,
          { href: "/settings/integrations", hrefLabel: "외부 연동 설정 열기", badge: "이력 없음", tone: "neutral" }
        );
        setPanelStatPillMeta(
          "github", 3, "조회 전용", "지식 연동 · 최소 권한 읽기 전용",
          "직접 쓰기 권한|차단;부여 권한|저장소 조회 전용(Read-Only);변경 제안 방식|검토 가능한 PR 초안만 생성",
          "외부 저장소 지식 커넥터는 읽기 전용으로만 동작하며 원격 저장소에 직접 커밋하거나 푸시하지 않습니다.",
          null,
          { href: "/governance/knowledge", hrefLabel: "통합 지식 관리 보기", badge: "조회 전용", tone: "live" }
        );
        if (gPanel) {
          const listHead = gPanel.querySelector(".wb-list-head strong");
          if (listHead) listHead.textContent = "연결된 GitHub 저장소 (미연결)";
          const listBody = gPanel.querySelector(".wb-list-body");
          if (listBody) {
            clearEl(listBody);
            const card = mkEl("div", { className: "insp-card", style: "margin:8px" });
            card.appendChild(mkEl("div", { className: "insp-title" }, "GitHub 지식 소스 미연결"));
            card.appendChild(mkEl("p", { className: "insp-summary" }, "등록된 GitHub 저장소가 없습니다. 설정 > 외부 연동에서 읽기 전용 GitHub App을 연결하면 런북과 기준선 동기화가 시작됩니다."));
            listBody.appendChild(card);
          }
          const dTitle = gPanel.querySelector("[data-wb-detail-title]");
          if (dTitle) dTitle.textContent = "GitHub 지식 소스 미연결 상태";
          const dSub = gPanel.querySelector("[data-wb-detail-sub]");
          if (dSub) dSub.textContent = "등록된 저장소 없음 · 외부 연동 설정 필요";
          setBadgeEl(gPanel.querySelector("[data-wb-detail-badge]"), "neutral", "미연결 (설정 필요)", true);
          const copyBtn = document.getElementById("githubCopyShaBtn");
          if (copyBtn) { copyBtn.setAttribute("data-copy-text", ""); copyBtn.hidden = true; }
          const dBody = gPanel.querySelector("[data-wb-detail-body]");
          if (dBody) dBody.textContent = "외부 GitHub 저장소가 아직 연결되지 않았습니다. 연결 완료 시 커밋 이력과 README 무결성 해시가 자동으로 검증·표시됩니다.";
          const tl = gPanel.querySelector(".gov-timeline-list");
          if (tl) {
            clearEl(tl);
            const li = mkEl("li", { className: "gov-timeline-item" });
            li.appendChild(mkEl("strong", null, "연결된 런북 파일 없음 (미연결)"));
            li.appendChild(mkEl("span", { className: "cell-muted" }, "설정 > 외부 연동에서 읽기 전용 저장소를 등록하세요."));
            tl.appendChild(li);
          }
          const digEl = document.getElementById("githubReadmeDigest");
          if (digEl) digEl.textContent = "미수집 (-)";
          const maskEl = document.getElementById("githubMaskingStatus");
          if (maskEl) maskEl.textContent = "미연결 (연동 시 적용)";
        }
      } else {
        const ghRepoNames = ghSources.slice(0, 3).map((s) => String(s.repository || s.source_id || "")).filter(Boolean).join(" · ") || `${ghCount}개 저장소`;
        setPanelStatPillMeta(
          "github", 0, `${ghCount.toLocaleString("ko-KR")}개`, "지식 연동 · GitHub 저장소 연결됨",
          `동기화 저장소|${ghCount.toLocaleString("ko-KR")}개;등록 저장소|${ghRepoNames};인증 방식|읽기 전용 GitHub App;권한 경계|직접 쓰기·푸시 차단`,
          `조직 허용 목록에 등록된 GitHub 저장소 ${ghCount.toLocaleString("ko-KR")}개를 읽기 전용으로 동기화하고 있습니다.`,
          null,
          { href: "/settings/integrations", hrefLabel: "연동 설정 관리", badge: "연결됨", tone: "live" }
        );
        setPanelStatPillMeta(
          "github", 1, "미측정", "지식 연동 · 파일 수 집계 대기",
          `색인 파일|미측정 (파일 단위 집계 대기);동기화 저장소|${ghCount.toLocaleString("ko-KR")}개;등록 저장소|${ghRepoNames}`,
          "저장소별 세부 색인 파일 수는 별도 집계가 연결되기 전까지 미측정으로 표시합니다.",
          null,
          { href: "/governance/knowledge", hrefLabel: "통합 지식 관리 보기", badge: "집계 대기", tone: "neutral" }
        );
        setPanelStatPillMeta(
          "github", 2, "미측정", "지식 연동 · 인용 추적 대기",
          `24h 런북 인용|미측정 (인용 추적 대기);동기화 저장소|${ghCount.toLocaleString("ko-KR")}개;출처 보존|커밋 SHA 및 파일 경로 기록`,
          "최근 24시간 런북 인용 횟수는 인용 집계 연동 전까지 미측정으로 표시합니다.",
          null,
          { href: "/governance/knowledge", hrefLabel: "지식 인용 현황 보기", badge: "집계 대기", tone: "neutral" }
        );
        setPanelStatPillMeta(
          "github", 3, "조회 전용", "지식 연동 · 최소 권한 읽기 전용",
          "직접 쓰기 권한|차단;부여 권한|저장소 조회 전용(Read-Only);변경 제안 방식|검토 가능한 PR 초안만 생성",
          "지식 커넥터는 읽기 전용으로만 동작하며 원격 저장소에 직접 커밋하거나 수정하지 않습니다.",
          null,
          { href: "/settings/integrations", hrefLabel: "외부 연동 설정 확인", badge: "차단됨", tone: "live" }
        );
        if (gPanel && ghSources.length > 0) {
          const listHead = gPanel.querySelector(".wb-list-head strong");
          if (listHead) listHead.textContent = `연결된 GitHub 저장소 (${ghSources.length})`;
          const listBody = gPanel.querySelector(".wb-list-body");
          if (listBody) {
            clearEl(listBody);
            ghSources.forEach((s, idx) => {
              const repoName = String(s.repository || s.source_id || `source-${idx}`);
              const sha = String(s.commit_sha || "");
              const digest = String(s.registry_digest || "미수집 (-)");
              const subTxt = `GitHub (읽기 전용) · ${s.branch || "main"}${sha ? `@${sha.slice(0, 7)}` : ""} · rev #${s.revision ?? 0}`;
              const btn = mkEl("button", {
                type: "button",
                className: `wb-item${idx === 0 ? " is-active" : ""}`,
                "data-wb-item": "",
                "data-wb-source-id": String(s.source_id || repoName),
                "data-wb-title": repoName,
                "data-wb-sub": subTxt,
                "data-wb-body": `연결된 GitHub 저장소(${repoName}) · 현재 상태: ${hMode(s.status || "observed")}`,
                "data-wb-tone": "live",
                "data-wb-status": hMode(s.status || "observed"),
                "data-wb-sha": sha,
                "data-wb-digest": digest
              });
              const top = mkEl("div", { className: "wb-item-top" });
              top.appendChild(mkEl("span", null, repoName));
              btn.appendChild(top);
              btn.appendChild(mkEl("div", { className: "wb-item-sub" }, subTxt));
              const meta = mkEl("div", { className: "wb-item-meta" });
              meta.appendChild(mkEl("span", { className: "cs-badge tone-live" }, String(s.status || "observed")));
              meta.appendChild(mkEl("span", { className: "cell-mono" }, `rev #${s.revision ?? 0}`));
              btn.appendChild(meta);
              listBody.appendChild(btn);
            });
            const firstBtn = listBody.querySelector("[data-wb-item]");
            if (firstBtn) firstBtn.click();
          }
          const tl = gPanel.querySelector(".gov-timeline-list");
          if (tl) {
            clearEl(tl);
            const li = mkEl("li", { className: "gov-timeline-item" });
            li.appendChild(mkEl("strong", null, "개별 런북 인용 이력 미측정"));
            li.appendChild(mkEl("span", { className: "cell-muted" }, "인용 추적 집계가 활성화되면 여기에 표시됩니다."));
            tl.appendChild(li);
          }
        }
      }

      // 3. Hydrate gitlab & azure-devops panels honestly
      const updateExternalConnectorPanel = (pid, label, stateVal, srcObj) => {
        const connected = stateVal === "measured";
        const cnt = Number(srcObj?.source_count || 0);
        setPanelStatPillMeta(
          pid, 0,
          connected ? "연결됨" : "미연결",
          `지식 연동 · ${label} 연결 상태`,
          `연결 상태|${connected ? "연결됨" : "미연결"};등록 프로젝트|${connected ? `${cnt}개` : "미수집"};권한 모델|조회 전용 (직접 쓰기 차단);권장 조치|${connected ? "동기화 신선도 주기 점검" : "외부 연동에서 읽기 전용 인증 등록"}`,
          connected
            ? `${label} 지식 소스가 읽기 전용으로 연결되어 ${cnt}개 프로젝트가 동기화 중입니다.`
            : `${label} 연동이 아직 설정되지 않았습니다. 외부 연동 설정에서 읽기 전용 인증을 등록하면 문서와 기준선 동기화가 시작됩니다.`,
          null,
          { href: "/settings/integrations", hrefLabel: "외부 연동 설정 열기", badge: connected ? "연결됨" : "미연결", tone: connected ? "live" : "auto" }
        );
        setPanelStatPillMeta(
          pid, 1,
          connected ? `${cnt}개` : "미수집",
          `지식 연동 · ${connected ? "등록 프로젝트 현황" : "연동 대기"}`,
          `연결 프로젝트|${connected ? `${cnt}개` : "미수집"};연결 상태|${connected ? "연결됨" : "미연결"};수집 대상|런북 · Wiki · 인프라 기준선`,
          connected
            ? `허용 목록에 등록된 ${label} 프로젝트 ${cnt}개를 읽기 전용으로 동기화 중입니다.`
            : `${label} 연결 전 상태이므로 등록 프로젝트 수를 미수집으로 표시합니다. 외부 연동 설정에서 프로젝트를 지정하세요.`,
          null,
          { href: "/settings/integrations", hrefLabel: `${label} 연동 설정 열기`, badge: connected ? `${cnt}개 등록` : "미수집", tone: connected ? "live" : "neutral" }
        );
        setPanelStatPillMeta(
          pid, 2,
          "미수집",
          "지식 연동 · 동기화 이력 대기",
          `최근 동기화|이력 없음;추적 항목|최신 커밋 해시 · 동기화 시각 · 신선도 상태;연결 상태|${connected ? "연결됨" : "미연결"}`,
          "최초 동기화가 완료되면 커밋 해시와 동기화 시각 이력이 자동으로 기록됩니다.",
          null,
          { href: "/settings/integrations", hrefLabel: "외부 연동 설정 열기", badge: "이력 없음", tone: "neutral" }
        );
        setPanelStatPillMeta(
          pid, 3,
          "조회 전용",
          "지식 연동 · 최소 권한 읽기 전용",
          "권한 모델|조회 전용 (Read-Only);쓰기·실행 권한|차단;보안 원칙|최소 권한 읽기 토큰만 허용",
          `${label} 지식 연동은 읽기 전용 권한만 사용하며 저장소 쓰기나 파이프라인 실행 권한을 요구하지 않습니다.`,
          null,
          { href: "/governance/knowledge", hrefLabel: "통합 지식 관리 보기", badge: "조회 전용", tone: "live" }
        );
        const cardBadge = document.querySelector(`.panel-view[data-panel-id="${pid}"] section.surface-card .card-head .cs-badge`);
        setBadgeEl(cardBadge, connected ? "live" : "neutral", connected ? `연결됨 · ${cnt}개 프로젝트` : "미연결 · 연동 대기", true);
      };
      updateExternalConnectorPanel("gitlab", "GitLab", ps.gitlab, payload.gitlab_sources);
      updateExternalConnectorPanel("azure-devops", "Azure DevOps", ps.azure_devops, payload.azure_devops_sources);
    }

    function hydrateLiveDocuments(payload) {
      if (!payload) return;
      const list = Array.isArray(payload.documents) ? payload.documents : (Array.isArray(payload.items) ? payload.items : []);
      docsLiveStatusText = "";
      const totalDocs = Number(payload.total ?? list.length);
      let totalChunks = 0;
      const colCounts = { all: list.length, "sre-runbooks": 0, "arch-guides": 0, handover: 0 };
      const mapped = list.map((d, idx) => {
        const isUser = d.origin === "user";
        const chunks = Number(d.chunk_count || (Array.isArray(d.chunks) ? d.chunks.length : 1) || 1);
        totalChunks += chunks;
        const col = String(d.collection || "sre-runbooks");
        if (Object.prototype.hasOwnProperty.call(colCounts, col)) colCounts[col] += 1;
        if (isUser) {
          const isActive = d.active !== false;
          const curVer = Number(d.current_version || 1);
          const dist = d.distillation || { entities: [], causal_edges: [], entity_count: 0, causal_edge_count: 0 };
          const refs = Array.isArray(d.ontology_refs) ? d.ontology_refs : [];
          return {
            id: String(d.doc_id || d.id || `udoc-${idx}`),
            origin: "user",
            editable: true,
            active: isActive,
            currentVersion: curVer,
            versions: Array.isArray(d.versions) ? d.versions : [],
            blocks: Array.isArray(d.blocks) ? d.blocks : [],
            markdown: String(d.markdown || ""),
            distillation: dist,
            originalFilename: String(d.original_filename || ""),
            sourceFormat: String(d.source_format || "blocks"),
            name: String(d.title || `document-${idx}`),
            version: `v${curVer} · ${String(d.source_format || "blocks").toUpperCase()}`,
            collection: col,
            chunksCount: chunks,
            cites24h: null,
            scanLabel: d.document_kind === "upload" ? "업로드 추출 · ClamAV 통과" : "운영자 작성 · 증류 완료",
            status: isActive ? "활성" : "비활성",
            tone: isActive ? "live" : "neutral",
            hash: d.content_hash ? `sha256:${String(d.content_hash).slice(0, 16)}` : "",
            onto: refs.length ? refs : ["운영 문서"],
            rawOnto: refs,
            chunks: Array.isArray(d.chunks) && d.chunks.length
              ? d.chunks
              : [{ loc: `v${curVer} 본문`, text: String(d.excerpt || d.markdown || "").slice(0, 480) }]
          };
        }
        const rtypeRaw = String(d.resource_type || "azure-resource");
        const ruleRaw = String(d.rule_id || "");
        const kindKo = d.document_kind === "rule" ? "운영 규칙" : String(d.document_kind || "문서");
        return {
          id: String(d.id || `pg-doc-${idx}`),
          origin: "catalog",
          editable: false,
          active: true,
          name: (isGovEnglishLocale() && String(d.raw_title || "").trim()) || hInlineMachineText(d.title || hRuleKey(ruleRaw) || `document-${idx}`),
          version: `${kindKo} · ${hCategory(d.category)}`,
          collection: col,
          chunksCount: chunks,
          cites24h: null,
          scanLabel: "운영 원장 색인",
          status: "색인 완료",
          tone: "live",
          hash: d.content_hash ? `sha256:${String(d.content_hash).slice(0, 16)}` : "",
          rawExcerpt: String(d.excerpt || ""),
          categoryLabel: hCategory(d.category),
          severityLabel: hSeverity(d.severity || "medium"),
          onto: [hResourceType(rtypeRaw), ruleRaw ? hRuleKey(ruleRaw) : "운영 규칙"],
          rawOnto: [rtypeRaw, ruleRaw].filter(Boolean),
          chunks: [
            {
              loc: `${ruleRaw ? hRuleKey(ruleRaw) : "운영 규칙"} · ${hCategory(d.category)} (${hSeverity(d.severity || "medium")})`,
              text: hInlineMachineText(d.excerpt || d.title || "색인된 카탈로그 문서 원문입니다.")
            }
          ]
        };
      });
      DOCS.length = 0;
      mapped.forEach((d) => DOCS.push(d));
      if (!DOCS.some((d) => d.id === selectedDocId)) {
        selectedDocId = DOCS.length ? DOCS[0].id : "";
      }

      const distSummary = payload.distilled_ontology_summary || {};
      const activeEdges = distSummary.active_causal_edge_count;
      const activeEnts = distSummary.active_entity_count;
      const userDocsCnt = Number(payload.user_documents_count || 0);
      const avgChunks = totalDocs > 0 ? (totalChunks / totalDocs).toFixed(1) : "0";
      const topDocTitles = DOCS.slice(0, 2).map((d) => d.name || d.title).filter(Boolean).join(" · ") || "없음";

      setPanelStatPillMeta(
        "documents", 0,
        `${totalDocs.toLocaleString("ko-KR")}건`,
        "보관 문서",
        `전체 문서|${totalDocs.toLocaleString("ko-KR")}건;직접 올린 문서|${userDocsCnt.toLocaleString("ko-KR")}건;문서 종류|런북 ${colCounts["sre-runbooks"]} · 아키텍처 ${colCounts["arch-guides"]} · 인수인계 ${colCounts.handover};대표 문서|${topDocTitles}`,
        `운영 문서 ${totalDocs.toLocaleString("ko-KR")}건을 보관 중입니다. 이 중 직접 올린 문서는 ${userDocsCnt.toLocaleString("ko-KR")}건입니다.`,
        null,
        { href: "/governance/knowledge", hrefLabel: "지식 관리 보기", badge: "색인됨", tone: "live" }
      );
      setPanelStatPillMeta(
        "documents", 1,
        `${totalChunks.toLocaleString("ko-KR")}개`,
        "검색용 문서 단락",
        `전체 단락|${totalChunks.toLocaleString("ko-KR")}개;문서당 평균|${avgChunks}개;보관 문서 수|${totalDocs.toLocaleString("ko-KR")}건`,
        totalChunks > totalDocs
          ? `문서 ${totalDocs.toLocaleString("ko-KR")}건을 단락 ${totalChunks.toLocaleString("ko-KR")}개로 나눠 검색과 답변 근거로 씁니다.`
          : `문서 ${totalDocs.toLocaleString("ko-KR")}건을 나누지 않고 한 건씩 그대로 검색과 답변 근거로 씁니다.`,
        null,
        { href: "/governance/knowledge", hrefLabel: "지식 관리 보기", badge: `평균 ${avgChunks}단락`, tone: "live" }
      );
      setPanelStatPillMeta(
        "documents", 2,
        activeEdges != null ? `${Number(activeEdges).toLocaleString("ko-KR")}건` : "미측정",
        "문서에서 찾은 인과 관계",
        `인과 관계|${activeEdges != null ? `${Number(activeEdges).toLocaleString("ko-KR")}건` : "미측정"};운영 개념|${activeEnts != null ? `${Number(activeEnts).toLocaleString("ko-KR")}개` : "미측정"};대상 문서|${totalDocs.toLocaleString("ko-KR")}건`,
        "운영 문서에서 찾아낸 원인과 결과의 관계입니다. 원인 분석에 참고만 하며, 이것만으로 조치를 실행하지 않습니다.",
        null,
        { href: "/governance/ontology", hrefLabel: "온톨로지 보기", badge: activeEdges != null ? "분석 완료" : "미측정", tone: activeEdges != null ? "human" : "neutral" }
      );
      setPanelStatPillMeta(
        "documents", 3,
        "미측정",
        "악성코드로 격리된 파일",
        `격리된 파일|미측정;보관 문서 수|${totalDocs.toLocaleString("ko-KR")}건`,
        "격리된 파일 수를 아직 수집하지 않아 알 수 없습니다. 0건이라는 뜻이 아닙니다.",
        null,
        { href: "/governance/rules", hrefLabel: "운영 규칙 보기", badge: "집계 대기", tone: "neutral" }
      );

      document.querySelectorAll("#govDocWorkbench [data-doc-col]").forEach((btn) => {
        const key = btn.getAttribute("data-doc-col") || "all";
        const cntEl = btn.querySelector(".gov-rail-count");
        if (cntEl && Object.prototype.hasOwnProperty.call(colCounts, key)) {
          cntEl.textContent = String(colCounts[key]);
        }
      });
      renderDocsTable();
    }

    /* -- 9c. Live Neutral / Not-Measured Engine -- */
    function setNeutralStatPills(panelId, valLabel, metaLabel, bodyLabel) {
      const panel = document.querySelector(`.panel-view[data-panel-id="${panelId}"]`);
      if (!panel) return;
      const pills = panel.querySelectorAll(".stat-strip .stat-pill");
      pills.forEach((pill, idx) => {
        const k = pill.querySelector(".stat-pill-k")?.textContent || "지표";
        setPanelStatPillMeta(
          panelId,
          idx,
          valLabel,
          metaLabel,
          `지표|${k};현재 상태|${valLabel};안내|실시간 집계 연결 시 자동 갱신`,
          bodyLabel,
          null,
          { badge: valLabel === "미측정" ? "연결 대기" : "불러오는 중", tone: "neutral" }
        );
      });
    }

