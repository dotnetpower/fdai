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

