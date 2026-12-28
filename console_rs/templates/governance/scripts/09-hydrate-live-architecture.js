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
      setBadgeEl(summaryBadge, "live", `PE ${peCnt} · VNet ${vnetCnt} · Subnet ${snetCnt} · NSG ${nsgCnt}`, true);
      if (summaryBadge) {
        summaryBadge.setAttribute("data-ut-tip", `Private Endpoint ${peCnt}개 · VNet ${vnetCnt}개 · Subnet ${snetCnt}개 · NSG ${nsgCnt}개${snapTs}`);
      }
      const footEl = document.getElementById("archFootSummary");
      if (footEl) {
        footEl.textContent = `실측 토폴로지: 경계 ${containers.length}개 · 리소스 ${nodes.length}개 · 연결 ${edges.length}개${snapTs}`;
      }

      // 1. Update #archScopeSelect from payload.views preserving active selection
      const scopeSel = document.getElementById("archScopeSelect");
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
        selectArchNode(selectedArchNodeId, { updateUrl: false, openInspector: isFreshDeepLink, scrollCanvas: isFreshDeepLink, highlightFocus: Boolean(resolvedUrlId), focusContainerId: payload.focused_container_id || "" });
      }
    }

    function hydrateLiveBlastRadius(payload) {
      if (!payload || !payload.target) return;
      lastBlastPayload = payload;
      const h1 = Number(payload.hop_1 || 0);
      const h2 = Number(payload.hop_2 || 0);
      const h3 = Number(payload.hop_3 || 0);
      const total = Number(payload.total_affected ?? (h1 + h2 + h3));
      const rc = String(payload.risk_class || "A2");
      const targetName = String(payload.target);
      const targetType = String(payload.target_type || "Resource");
      const targetTypeKo = hResourceType(targetType);

      const affList = Array.isArray(payload.affected_resources) ? payload.affected_resources : (Array.isArray(payload.affected) ? payload.affected : []);
      const h1Names = affList.filter((a) => Number(a.hop || 1) === 1).slice(0, 3).map((a) => a.name || a.display_name || shortRefName(a.id)).filter(Boolean).join(" · ") || "없음";
      const h2Names = affList.filter((a) => Number(a.hop || 1) === 2).slice(0, 3).map((a) => a.name || a.display_name || shortRefName(a.id)).filter(Boolean).join(" · ") || "없음";
      const blastOntoHref = payload.target_id ? selBuildUrl("ontology", payload.target_id) : "/governance/ontology";
      const blastArchHref = payload.target_id ? selBuildUrl("architecture", payload.target_id) : "/governance/architecture";
      const riskLabel = govRiskKo(rc);
      const riskReqTxt = (rc === "A3" || rc === "A4") ? "담당자 명시 승인 + 7대 안전장치 필수" : "사전 검증(Dry-Run) 및 변경 정책 확인";

      setPanelStatPillMeta(
        "blast-radius", 0,
        truncateAsciiEllipsis(targetName, 26),
        "변경 영향 분석 · 1~3단계 의존성 시뮬레이션",
        `시뮬레이션 대상|${targetName};리소스 유형|${targetTypeKo};전체 파급 합계|${total.toLocaleString("ko-KR")}개 (1단계 ${h1} · 2단계 ${h2} · 3단계 ${h3});예상 위험 등급|${riskLabel};주요 직접 연결|${h1Names}`,
        `'${targetName}'(${targetTypeKo}) 변경 시 연결 관계 기준 1~3단계 안에서 ${total.toLocaleString("ko-KR")}개 리소스가 영향을 받을 수 있습니다. 조회 전용 분석이라 실제로 변경하지 않습니다.`,
        `대상 리소스 ID|${payload.target_id || targetName}`,
        { href: blastOntoHref, hrefLabel: "대상 리소스 온톨로지 열기", badge: `위험 ${riskLabel}`, tone: rc === "A3" || rc === "A4" ? "sec" : "sre" }
      );
      setPanelStatPillMeta(
        "blast-radius", 1,
        `${h1.toLocaleString("ko-KR")}개`,
        "변경 영향 분석 · 1단계 직접 영향",
        `직접 영향 (1단계)|${h1.toLocaleString("ko-KR")}개;대상 리소스|${targetName};주요 직접 영향 리소스|${h1Names};예상 위험 등급|${riskLabel};권장 선행 조치|변경 전 대상 서비스 헬스 체크 및 롤백 준비`,
        `'${targetName}'과 직접 연결된 ${h1.toLocaleString("ko-KR")}개 리소스입니다. 변경 시 가장 먼저 장애나 지연이 전파되므로 중지 조건과 롤백 절차를 우선 확인하세요.`,
        null,
        { href: blastArchHref, hrefLabel: "시스템 구성도에서 확인", badge: h1 > 0 ? "즉시 영향" : "영향 없음", tone: h1 > 0 ? "sre" : "live" }
      );
      setPanelStatPillMeta(
        "blast-radius", 2,
        `${h2.toLocaleString("ko-KR")}개`,
        "변경 영향 분석 · 2단계 간접 영향",
        `간접 영향 (2단계)|${h2.toLocaleString("ko-KR")}개;3단계 추가 영향|${h3.toLocaleString("ko-KR")}개;누적 파급 합계|${total.toLocaleString("ko-KR")}개;주요 간접 영향 리소스|${h2Names}`,
        `1단계 리소스를 거쳐 2차로 연결된 ${h2.toLocaleString("ko-KR")}개 리소스(3단계 포함 총 ${total.toLocaleString("ko-KR")}개)입니다. 작업 중 연쇄 지연·알림 폭주 여부를 함께 관찰하세요.`,
        null,
        { href: "/governance/change-policies", hrefLabel: "변경 승인 정책 확인", badge: `누적 ${total}개`, tone: "human" }
      );
      setPanelStatPillMeta(
        "blast-radius", 3,
        riskLabel,
        "변경 영향 분석 · 위험 등급 · 안전장치",
        `예상 위험 등급|${riskLabel};승인 요건|${riskReqTxt};총 영향 리소스|${total.toLocaleString("ko-KR")}개 (1단계 ${h1} · 2단계 ${h2} · 3단계 ${h3});필수 안전장치|중지 조건 · 롤백 · 사전 점검 · 잠금 · 멱등키`,
        `파급 반경(${total.toLocaleString("ko-KR")}개)과 연결 중요도를 바탕으로 산출된 위험 등급입니다. 실제 변경 시 7대 안전장치와 승인 절차를 반드시 통과해야 합니다.`,
        null,
        { href: "/operations/hil-queue", hrefLabel: "승인 대기열 열기", badge: rc === "A3" || rc === "A4" ? "승인 필수" : "사전 점검", tone: rc === "A3" || rc === "A4" ? "sec" : "sre" }
      );

      const panel = document.querySelector('.panel-view[data-panel-id="blast-radius"]');
      if (!panel) return;
      panel.setAttribute("data-active-target", targetName);
      setBadgeEl(document.getElementById("blastToolbarBadge"), rc === "A3" || rc === "A4" ? "human" : "sre", `위험 ${riskLabel} · 총 ${total.toLocaleString("ko-KR")}개 영향 · 조회 전용`, true);
      const footEl = document.getElementById("blastCanvasFoot");
      if (footEl) footEl.textContent = "7대 안전장치: 중지 조건 · 검증된 롤백 · 영향 반경 한도 · 사전 점검 · 잠금 · 멱등키 · 2단계 운영 기록";

      const b1 = panel.querySelector('[data-hop-btn="1"]');
      const b2 = panel.querySelector('[data-hop-btn="2"]');
      const b3 = panel.querySelector('[data-hop-btn="3"]');
      if (b1) b1.textContent = `1단계 직접 영향 (${h1.toLocaleString("ko-KR")})`;
      if (b2) b2.textContent = `2단계 간접 영향 (${h2.toLocaleString("ko-KR")})`;
      if (b3) b3.textContent = `3단계 전체 영향 (${total.toLocaleString("ko-KR")})`;

      const runBlastTargetSimulation = async (tid) => {
        if (!tid) return;
        if (activeGovernancePanelId() === "blast-radius") selSetItem(tid);
        const seq = ++blastTargetSeq;
        const resp = await govFetchAbortable("blast:target", `/api/v1/governance/blast-radius?target=${encodeURIComponent(tid)}&hop=3`);
        if (seq !== blastTargetSeq || resp?.aborted) return;
        if (resp && resp.ok && resp.data && resp.data.data) {
          hydrateLiveBlastRadius(resp.data.data);
        }
      };
      window.__govRunBlastTargetSimulation = runBlastTargetSimulation;

      const tree = panel.querySelector(".graph-tree");
      const listHost = document.getElementById("blastTargetListHost") || tree;
      const rawCands = Array.isArray(payload.candidates) ? payload.candidates : [];
      const activeTargetIdStr = String(payload.target_id || "");
      const cands = activeTargetIdStr && !rawCands.some((c) => String(c.id || "") === activeTargetIdStr)
        ? [{
            id: activeTargetIdStr,
            name: targetName,
            resource_type: targetType,
            icon: payload.target_icon || "",
            degree: h1
          }, ...rawCands]
        : rawCands;
      window.__govBlastLastCandidates = cands;
      window.__govBlastLastTargetId = activeTargetIdStr;
      window.__govBlastLastTargetName = targetName;

      const resolveBlastIcon = (rt, nm, backendIcon) => {
        const raw = String(backendIcon || "").trim();
        if (raw.startsWith("/azure-icons/") && !raw.includes("..")) return raw;
        return typeof window.fdaiResolveAzureIcon === "function"
          ? window.fdaiResolveAzureIcon(rt, nm)
          : safeAssetPath(iconForResourceType(rt));
      };

      const renderBlastTargetItems = (items) => {
        if (!listHost) return;
        clearEl(listHost);
        listHost.appendChild(mkEl("div", { className: "tree-group-lbl" }, `주요 연결 리소스 (${items.length}건)`));
        if (!items.length) {
          listHost.appendChild(mkEl("div", { className: "cell-muted", style: "padding:8px 6px;font-size:12px" }, "시뮬레이션 후보 없음"));
          return;
        }
        const candHost = mkEl("div", { className: "tree-group-items" });
        const initialCap = 8;
        let candExpanded = false;
        const paintRows = () => {
          clearEl(candHost);
          const visible = candExpanded || items.length <= initialCap ? items : items.slice(0, initialCap);
          visible.forEach((c) => {
            const rawId = String(c.id || "");
            const nm = String(c.display_name || c.name || shortRefName(rawId));
            const displayNm = /^ME-MngEnv|^scope-[0-9a-f]{10,}|^[0-9a-f]{8}-[0-9a-f]{4}-/i.test(nm) ? hShortSub(nm) : nm;
            const rtRaw = String(c.resource_type || c.object_type || "Resource");
            const rtKo = hResourceType(rtRaw);
            const rgHint = String(c.resource_group || (rawId.match(/\/(?:resource-group|resourcegroups)\/([^/]+)/i) || [])[1] || "");
            const isSel = rawId === window.__govBlastLastTargetId || nm === window.__govBlastLastTargetName;
            const subHint = `${rtKo}${c.degree != null ? ` · 직접 영향 ${c.degree}` : (rgHint ? ` · ${rgHint}` : "")}`;
            const fullTip = [nm, rtKo, rgHint, c.degree != null ? `직접 영향 ${c.degree}건` : "", rawId].filter(Boolean).join(" · ");
            const btn = mkEl("button", {
              type: "button",
              className: `tree-node-btn${isSel ? " is-active" : ""}`,
              "aria-pressed": String(isSel),
              "data-ut-tip": fullTip,
              "data-blast-target-id": rawId,
              "data-gnode-name": displayNm,
              "data-gnode-type": rtKo,
              "data-gnode-status": c.degree != null ? `직접 영향 ${c.degree}건` : "확인된 리소스",
              "data-gnode-lineage": `${displayNm} 중심 1~3단계 탐색`,
              "data-gnode-note": `${displayNm} (${rtKo}) 중심 변경 영향 시뮬레이션`
            });
            const rowWrap = mkEl("span", { className: "blast-tree-item-row" });
            rowWrap.appendChild(mkEl("img", { className: "blast-tree-item-ico", src: resolveBlastIcon(rtRaw, nm, c.icon), width: "18", height: "18", alt: "" }));
            const bodyWrap = mkEl("span", { className: "blast-tree-item-body" });
            bodyWrap.appendChild(mkEl("span", { className: "blast-tree-item-name", title: nm, "data-ut-tip": fullTip }, displayNm));
            bodyWrap.appendChild(mkEl("span", { className: "blast-tree-item-sub", title: subHint, "data-ut-tip": fullTip }, subHint));
            rowWrap.appendChild(bodyWrap);
            btn.appendChild(rowWrap);
            btn.appendChild(mkEl("span", { className: "cs-dot", style: "background:var(--sig-sre);flex:0 0 auto" }));
            btn.addEventListener("click", async (e) => {
              e.stopPropagation();
              const tid = btn.getAttribute("data-blast-target-id");
              listHost.querySelectorAll("[data-blast-target-id]").forEach((b) => {
                const on = b === btn;
                b.classList.toggle("is-active", on);
                b.setAttribute("aria-pressed", String(on));
              });
              await runBlastTargetSimulation(tid);
            });
            candHost.appendChild(btn);
          });
          if (items.length > initialCap) {
            const moreBtn = mkEl("button", {
              type: "button",
              className: "tree-node-btn",
              style: "justify-content:center;color:var(--cs-text-soft);font-size:12px"
            }, candExpanded ? "접기" : `+${items.length - initialCap}건 더보기`);
            moreBtn.addEventListener("click", () => {
              candExpanded = !candExpanded;
              paintRows();
            });
            candHost.appendChild(moreBtn);
          }
        };
        paintRows();
        listHost.appendChild(candHost);
      };
      window.__govRenderBlastTargetItems = renderBlastTargetItems;
      renderBlastTargetItems(cands);

      const targetSearchInp = document.getElementById("blastTargetSearch");
      const targetSearchMeta = document.getElementById("blastTargetSearchMeta");
      if (targetSearchMeta) targetSearchMeta.hidden = true;
      if (targetSearchInp && typeof window.fdaiMountResourceAutocomplete === "function" && targetSearchInp.dataset.csAcMountKind !== "custom") {
        const toAcItem = (c) => {
          const rawId = String(c.id || "");
          const nm = String(c.display_name || c.name || shortRefName(rawId));
          const rtRaw = String(c.rawType || c.resource_type || c.object_type || "Resource");
          const rg = String(c.resourceGroup || c.resource_group || c.rg || (rawId.match(/\/(?:resource-group|resourcegroups)\/([^/]+)/i) || [])[1] || "");
          const subRaw = String(c.subHint || c.subscription || (rawId.match(/^(scope-[^/]+)/i) || [])[1] || (rawId.match(/\/subscriptions\/([^/]+)/i) || [])[1] || "");
          const subHint = [subRaw && subRaw !== "global" ? hShortSub(subRaw) : "", c.degree != null ? `직접 영향 ${c.degree}` : ""].filter(Boolean).join(" · ");
          return {
            id: rawId,
            name: nm,
            rawType: rtRaw,
            typeLabel: hResourceType(rtRaw),
            resourceGroup: rg,
            subHint,
            icon: resolveBlastIcon(rtRaw, nm, c.icon),
            degree: c.degree ?? null
          };
        };
        const nonBlastTargetTypes = new Set([
          "resourcetype", "resourceclass", "property", "change", "causalhypothesis",
          "costobservation", "benchmarkvalidation", "diagnosticmechanism", "frameworkcontrol",
          "policyartifact", "rule", "framework", "controlobjective", "ruleobjectivebinding",
          "signaltype", "actiontype", "reviewcase", "reviewcheck", "evidenceartifact",
          "auditevent", "conversation", "conversationturn"
        ]);
        const isBlastResourceItem = (it) => {
          const ot = String(it?.object_type || "").trim().toLowerCase();
          const rt = String(it?.rawType || it?.resource_type || "").trim().toLowerCase();
          const lbl = String(it?.typeLabel || "").trim().toLowerCase();
          return !nonBlastTargetTypes.has(ot) && !nonBlastTargetTypes.has(rt) && !nonBlastTargetTypes.has(lbl);
        };
        window.fdaiMountResourceAutocomplete({
          input: targetSearchInp,
          emptyText: "일치하는 실측 리소스가 없습니다.",
          fetchSync: (q) => {
            const trimmed = String(q || "").trim();
            const baseCands = Array.isArray(window.__govBlastLastCandidates) ? window.__govBlastLastCandidates : [];
            if (!trimmed) return { items: baseCands.map(toAcItem), notMeasured: false, needsRemote: false };
            if (typeof window.fdaiSearchAutocompleteSync !== "function") return null;
            const syncRes = window.fdaiSearchAutocompleteSync(trimmed, { limit: 16 });
            if (!syncRes) return null;
            const items = syncRes.notMeasured
              ? []
              : (Array.isArray(syncRes.items) ? syncRes.items : []).filter(isBlastResourceItem).map(toAcItem);
            return { heading: syncRes.heading, items, notMeasured: Boolean(syncRes.notMeasured), needsRemote: Boolean(syncRes.needsRemote) };
          },
          fetchItems: async (q, fetchOpts) => {
            const trimmed = String(q || "").trim();
            const baseCands = Array.isArray(window.__govBlastLastCandidates) ? window.__govBlastLastCandidates : [];
            if (!trimmed) {
              return baseCands.map(toAcItem);
            }
            const normQ = typeof window.fdaiNormalizeResourceSearchQuery === "function"
              ? window.fdaiNormalizeResourceSearchQuery(trimmed)
              : trimmed;
            if (typeof window.fdaiFetchAutocompleteResources === "function") {
              const acRes = await window.fdaiFetchAutocompleteResources(trimmed, { limit: 16, signal: fetchOpts?.signal });
              const acItems = Array.isArray(acRes?.items) ? acRes.items.filter(isBlastResourceItem).map(toAcItem) : [];
              if (acItems.length > 0 || acRes?.notMeasured) {
                return {
                  heading: acRes?.heading || "",
                  items: acItems,
                  notMeasured: Boolean(acRes?.notMeasured)
                };
              }
            }
            const res = await govFetchAbortable(
              "blast:target-search",
              `/api/v1/governance/ontology/instances?search=${encodeURIComponent(normQ)}&limit=16`
            );
            if (res?.aborted) {
              const err = new Error("Aborted");
              err.name = "AbortError";
              throw err;
            }
            const d = res?.data?.data;
            const apiItems = Array.isArray(d?.resources)
              ? d.resources
              : (Array.isArray(d?.items) ? d.items : []);
            return apiItems.filter(isBlastResourceItem).map(toAcItem);
          },
          onSelect: async (it) => {
            if (!it || !it.id) return;
            const pickedName = String(it.name || shortRefName(it.id));
            targetSearchInp.value = pickedName;
            const clearElBtn = targetSearchInp.parentElement?.querySelector(".cs-ac-clear");
            if (clearElBtn) clearElBtn.hidden = !pickedName;
            await runBlastTargetSimulation(it.id);
          },
          onClear: () => {
            if (targetSearchMeta) targetSearchMeta.hidden = true;
          }
        });
      }

      const getBlastInspectorAside = () => document.getElementById("blastDetailInspector")
        || panel.querySelector("aside.wb-col-inspector")
        || document.querySelector('body > aside.wb-col-inspector[data-blast-inspector="1"]')
        || document.querySelector("body > aside.wb-col-inspector.is-float-open");
      const openBlastInspector = (triggerEl) => {
        const aside = getBlastInspectorAside();
        if (!aside) return;
        if (typeof window.fdaiOpenInlineInspector === "function") {
          window.fdaiOpenInlineInspector(aside, triggerEl || null);
        } else {
          const inspTrigger = panel.querySelector("[data-float-open-inspector]");
          if (inspTrigger && !aside.classList.contains("is-float-open")) {
            inspTrigger.click();
          } else {
            aside.classList.add("is-float-open");
            aside.hidden = false;
          }
        }
      };
      const parseBlastScopeFromId = (idStr, fallbackLoc) => {
        const raw = String(idStr || "");
        const rg = (raw.match(/\/(?:resource-group|resourcegroups)\/([^/]+)/i) || [])[1] || "";
        const subRaw = (raw.match(/^(scope-[^/]+)/i) || [])[1] || (raw.match(/\/subscriptions\/([^/]+)/i) || [])[1] || "";
        const known = (Array.isArray(payload.candidates) ? payload.candidates : []).find((c) => String(c?.id || "").toLowerCase() === subRaw.toLowerCase());
        const sub = known?.name ? String(known.name) : (/^scope-|^[0-9a-f]{8}-/i.test(subRaw) ? "" : subRaw);
        const isRgItself = /\/(?:resource-group|resourcegroups)\/[^/]+$/i.test(raw);
        const parts = [];
        if (rg && !isRgItself) parts.push(rg);
        if (sub) parts.push(sub);
        if (!parts.length && fallbackLoc) parts.push(String(fallbackLoc));
        return parts.join(" · ");
      };

      const rawBreakdown = Array.isArray(payload.type_breakdown) ? payload.type_breakdown : [];
      const SAFEGUARD_ITEMS = [
        "중지 조건 · 이상 지표 임계 초과 시 자동 중단",
        "검증된 롤백 · 사전 테스트된 원복 절차 확인",
        "영향 반경 한도 · 1~3단계 파급 상한 검증",
        "사전 점검 · 실행 전 안전성 확인 필수",
        "논리적 대상 잠금 · 동시 변경 충돌 차단",
        "안정적 멱등키 · 중복 실행 방지 보장",
        "2단계 운영 기록 · 조회 전용 사전 분석(실행 권한 없음)"
      ];

      const setBlastInspectorFields = (info) => {
        const inspScope = getBlastInspectorAside() || panel;
        const setF = (sel, v, tip) => {
          const el = inspScope.querySelector(sel) || panel.querySelector(sel);
          if (el && v != null) {
            el.textContent = String(v);
            if (tip) {
              el.setAttribute("data-ut-tip", tip);
              el.setAttribute("title", tip);
            }
          }
        };
        const scopeText = info.scopeLabel || parseBlastScopeFromId(info.resId || payload.target_id, payload.target_location);
        const fullDetailTip = [info.name, info.type, scopeText, info.resId || payload.target_id].filter(Boolean).join(" · ");
        const isTarget = !info.resimTargetId;
        const affAll = Array.isArray(window.__govBlastAffectedAll) && window.__govBlastTargetName === targetName ? window.__govBlastAffectedAll : affList;
        const selfRow = affAll.find((a) => String(a.id || "") === String(info.resId || ""));
        const children = isTarget ? [] : affAll.filter((a) => a.parent_id && String(a.parent_id) === String(info.resId || ""));
        const hopLabel = isTarget ? "변경 대상" : `${Number(info.hop || 1)}단계${info.status ? ` · ${info.status}` : ""}`;
        setGovInspectorTitle(getBlastInspectorAside(), info.name);
        setGovInspectorSummary(getBlastInspectorAside(), govBlastSummaryKo({
          isTarget,
          hop: info.hop,
          total,
          direct: h1,
          parent: selfRow?.parent_name || "",
          children: children.length,
          needsApproval: rc === "A3" || rc === "A4"
        }));
        setF("[data-ginsp-type]", info.type, fullDetailTip);
        setF("#blastInspStatusKey", isTarget ? "역할" : "연결 단계");
        setF("[data-ginsp-status]", hopLabel, fullDetailTip);
        setF("#blastInspRisk", riskLabel);
        setF("[data-ginsp-lineage]", info.lineage, fullDetailTip);
        setF("[data-ginsp-note]", info.note);
        setF("#blastInspScope", scopeText, fullDetailTip);
        const pathRow = inspScope.querySelector("#blastInspPathRow");
        if (pathRow) pathRow.style.display = isTarget ? "none" : "";
        const scopeRow = inspScope.querySelector("#blastInspScopeRow");
        if (scopeRow) scopeRow.style.display = scopeText && scopeText !== info.name ? "" : "none";

        const hopBox = inspScope.querySelector("#blastInspHopBadges") || document.getElementById("blastInspHopBadges");
        if (hopBox) {
          clearEl(hopBox);
          [
            { label: `1단계 ${h1.toLocaleString("ko-KR")}건`, dot: "var(--sig-sre)" },
            { label: `2단계 ${h2.toLocaleString("ko-KR")}건`, dot: "var(--sig-auto)" },
            { label: `3단계 ${h3.toLocaleString("ko-KR")}건`, dot: "var(--cs-text-soft)" }
          ].forEach((b) => {
            const chip = mkEl("span", { className: "blast-insp-chip" });
            chip.appendChild(mkEl("span", { className: "cs-dot", style: `background:${b.dot}` }));
            chip.appendChild(document.createTextNode(b.label));
            hopBox.appendChild(chip);
          });
        }
        const brkBox = inspScope.querySelector("#blastInspTypeBreakdown") || document.getElementById("blastInspTypeBreakdown");
        if (brkBox) {
          const agg = new Map();
          const curAff = Array.isArray(window.__govBlastAffectedAll) ? window.__govBlastAffectedAll : [];
          if (rawBreakdown.length) {
            rawBreakdown.forEach((b) => {
              const rawRt = String(b.resource_type || "Resource");
              const k = hResourceType(rawRt);
              const prev = agg.get(k) || { cnt: 0, rawRt };
              agg.set(k, { cnt: prev.cnt + Number(b.count || 0), rawRt: prev.rawRt || rawRt });
            });
          } else {
            curAff.forEach((a) => {
              const rawRt = String(a.resource_type || "Resource");
              const k = hResourceType(rawRt);
              const prev = agg.get(k) || { cnt: 0, rawRt };
              agg.set(k, { cnt: prev.cnt + 1, rawRt: prev.rawRt || rawRt });
            });
          }
          const allTypes = Array.from(agg.entries()).sort((a, b) => b[1].cnt - a[1].cnt);
          let brkExpanded = false;
          const TOP_TYPES_CAP = 8;
          const renderTypeChips = () => {
            clearEl(brkBox);
            if (!allTypes.length) {
              brkBox.appendChild(mkEl("span", { className: "cell-muted", style: "font-size:12px" }, "영향 유형 분포 미측정"));
              return;
            }
            const maxShown = brkExpanded ? allTypes.length : Math.min(allTypes.length, TOP_TYPES_CAP);
            for (let idx = 0; idx < maxShown; idx += 1) {
              const [lbl, meta] = allTypes[idx];
              const chipTip = `${lbl} (${meta.rawRt}) · ${meta.cnt.toLocaleString("ko-KR")}건`;
              const chip = mkEl("span", { className: "blast-insp-chip", title: chipTip, "data-ut-tip": chipTip });
              chip.appendChild(mkEl("img", { className: "blast-insp-chip-ico", src: resolveBlastIcon(meta.rawRt, lbl), width: "16", height: "16", alt: "" }));
              chip.appendChild(document.createTextNode(`${lbl} ${meta.cnt.toLocaleString("ko-KR")}`));
              brkBox.appendChild(chip);
            }
            if (allTypes.length > TOP_TYPES_CAP) {
              const restCnt = allTypes.length - TOP_TYPES_CAP;
              const tBtn = mkEl("button", { type: "button", className: "blast-insp-toggle-btn" }, brkExpanded ? "유형 접기" : `+${restCnt}개 유형 더보기`);
              tBtn.addEventListener("click", (ev) => {
                ev.stopPropagation();
                brkExpanded = !brkExpanded;
                renderTypeChips();
              });
              brkBox.appendChild(tBtn);
            }
          };
          renderTypeChips();
        }

        const relBox = inspScope.querySelector("#blastInspRelatedList") || document.getElementById("blastInspRelatedList");
        if (relBox) {
          clearEl(relBox);
          const curAff = Array.isArray(window.__govBlastAffectedAll) ? window.__govBlastAffectedAll : [];
          const focusHop = Number(info.hop || 1);
          const selfId = String(info.resId || "");
          const sameHop = curAff.filter((a) => Number(a.hop || 1) === (isTarget ? 1 : focusHop) && String(a.id || "") !== selfId);
          const relPool = children.length ? children : (sameHop.length ? sameHop : curAff.filter((a) => String(a.id || "") !== selfId));
          setF("#blastInspRelatedTitle", children.length ? "이 리소스를 거쳐 영향받는 리소스" : (isTarget ? "바로 연결된 리소스" : "같은 단계의 다른 리소스"));
          const relLimit = 5;
          if (!relPool.length) {
            relBox.appendChild(mkEl("span", { className: "cell-muted", style: "font-size:12px" }, "연관 실측 리소스가 없습니다."));
          } else {
            for (let i = 0; i < relPool.length && i < relLimit; i += 1) {
              const rel = relPool[i];
              const rId = String(rel.id || "");
              const rNm = String(rel.display_name || rel.name || shortRefName(rId));
              const rHp = Number(rel.hop || 1);
              const rRtRaw = String(rel.resource_type || "Resource");
              const rRtKo = hResourceType(rRtRaw);
              const rLtKo = hLinkType(rel.link_type || "linked");
              const rScope = parseBlastScopeFromId(rId, payload.target_location);
              const rTip = [rNm, rRtKo, `${rHp}단계 (${rLtKo})`, rScope, rId].filter(Boolean).join(" · ");
              const rBtn = mkEl("button", { type: "button", className: "blast-insp-rel-btn", title: rTip, "data-ut-tip": rTip });
              const rLeft = mkEl("span", { className: "blast-tree-item-row" });
              rLeft.appendChild(mkEl("img", { className: "blast-insp-chip-ico", src: resolveBlastIcon(rRtRaw, rNm, rel.icon), width: "16", height: "16", alt: "" }));
              rLeft.appendChild(mkEl("span", { className: "blast-insp-rel-name", "data-ut-tip": rTip }, rNm));
              rBtn.appendChild(rLeft);
              rBtn.appendChild(mkEl("span", { className: "cell-muted", style: "flex-shrink:0" }, `${rHp}단계 · ${rLtKo} →`));
              rBtn.addEventListener("click", (ev) => {
                ev.stopPropagation();
                applyBlastHopSelection(rHp);
                if (typeof window.__govRenderBlastSvg === "function") window.__govRenderBlastSvg(rHp, rId);
                setBlastInspectorFields({
                  resId: rId,
                  resimTargetId: rId,
                  hop: rHp,
                  name: rNm,
                  type: rRtKo,
                  status: rLtKo,
                  lineage: `${targetName} → ${rNm}`,
                  scopeLabel: rScope,
                  note: "",
                  techRows: [["원본 리소스 ID", rId]]
                });
                if (activeGovernancePanelId() === "blast-radius") selSetItem(`blast-aff:${rId}`);
              });
              relBox.appendChild(rBtn);
            }
            // The server names some resources of each step and counts all of them.
            const stepTotal = [h1, h2, h3][(isTarget ? 1 : focusHop) - 1] || 0;
            const relTotal = relPool === sameHop ? Math.max(relPool.length, stepTotal - (isTarget ? 0 : 1)) : relPool.length;
            if (relTotal > relLimit) {
              const atLeast = relPool !== sameHop && payload.affected_resources_truncated ? " 이상" : "";
              const moreNote = mkEl("span", { className: "cell-muted", style: "font-size:12px" }, `외 ${(relTotal - relLimit).toLocaleString("ko-KR")}건${atLeast}`);
              relBox.appendChild(moreNote);
            }
          }
        }

        const sgBox = inspScope.querySelector("#blastInspSafeguardList") || document.getElementById("blastInspSafeguardList");
        if (sgBox && !sgBox.childElementCount) {
          SAFEGUARD_ITEMS.forEach((txt) => {
            const row = mkEl("div", { className: "blast-insp-safeguard-item" });
            row.appendChild(mkEl("span", { className: "cs-dot", style: "background:var(--sig-live)" }));
            row.appendChild(mkEl("span", null, txt));
            sgBox.appendChild(row);
          });
        }

        const resimBtn = inspScope.querySelector("#blastResimTargetBtn") || document.getElementById("blastResimTargetBtn");
        if (resimBtn) {
          const canResim = Boolean(info.resimTargetId && info.resimTargetId !== payload.target_id);
          resimBtn.hidden = !canResim;
          if (resimBtn.__blastResimHandler) resimBtn.removeEventListener("click", resimBtn.__blastResimHandler);
          if (canResim) {
            resimBtn.__blastResimHandler = (ev) => {
              ev.stopPropagation();
              runBlastTargetSimulation(info.resimTargetId);
            };
            resimBtn.addEventListener("click", resimBtn.__blastResimHandler);
          }
        }
        const askBtn = inspScope.querySelector("#blastAskChatBtn") || document.getElementById("blastAskChatBtn");
        if (askBtn) {
          if (askBtn.__blastAskHandler) askBtn.removeEventListener("click", askBtn.__blastAskHandler);
          askBtn.__blastAskHandler = (ev) => {
            ev.stopPropagation();
            const prompt = `[거버넌스 · 변경 영향 분석] '${info.name}' (${info.type}, ${hopLabel}, 위험 등급 ${riskLabel}, 경로: ${info.lineage}) 변경 시 실제 파급 리소스(1단계 ${h1}건, 2단계 ${h2}건, 3단계 ${h3}건)와 7대 안전장치 사전 점검 항목을 분석해 주세요.`;
            const focusContext = {
              domain: "governance",
              panel: "blast-radius",
              entity_id: info.resId || payload.target_id || targetName,
              entity_name: info.name,
              target_name: targetName,
              risk_class: rc,
              hop_1: h1,
              hop_2: h2,
              hop_3: h3
            };
            if (typeof window.fdaiAskChatWithContext === "function") {
              window.fdaiAskChatWithContext(prompt, focusContext);
            } else {
              document.getElementById("fdaiChatTrigger")?.click();
            }
          };
          askBtn.addEventListener("click", askBtn.__blastAskHandler);
        }
        const ontoLink = inspScope.querySelector("#blastOntoLink") || document.getElementById("blastOntoLink");
        if (ontoLink && (info.resId || payload.target_id)) {
          ontoLink.setAttribute("href", selBuildUrl("ontology", info.resId || payload.target_id));
        }
        const archLinkEl = inspScope.querySelector("#blastArchLink") || document.getElementById("blastArchLink");
        if (archLinkEl && (info.resId || payload.target_id)) {
          archLinkEl.setAttribute("href", selBuildUrl("architecture", info.resId || payload.target_id));
        }

        if (Array.isArray(info.techRows) && info.techRows.length) {
          const noteCard = (inspScope.querySelector("[data-ginsp-note]") || panel.querySelector("[data-ginsp-note]"))?.closest(".insp-card");
          renderInspectorTechDetails(noteCard, info.techRows, "blastTechDetails");
        }
        shimmerBorder(inspScope.querySelector(".insp-card"), 900);
      };
      window.__govOpenBlastInspector = openBlastInspector;
      window.__govSetBlastInspectorFields = setBlastInspectorFields;

      const rawAffected = Array.isArray(payload.affected_resources) ? payload.affected_resources : [];
      const nonResTypes = new Set(["resourcetype", "resourceclass", "property", "change", "causalhypothesis", "costobservation", "benchmarkvalidation", "diagnosticmechanism", "frameworkcontrol", "policyartifact", "rule", "framework", "controlobjective", "ruleobjectivebinding", "signaltype", "actiontype", "reviewcase", "reviewcheck", "evidenceartifact", "auditevent"]);
      const nonResLinks = new Set(["resource_classified_as", "change_targets_resource", "evidence_refutes_hypothesis", "evidence_supports_hypothesis", "hypothesis_explains_finding", "hypothesis_claims_change", "cost_observation_targets_resource"]);
      const affected = rawAffected.filter((a) => {
        const ot = String(a?.object_type || "").trim().toLowerCase();
        const rt = String(a?.resource_type || "").trim().toLowerCase();
        const lt = String(a?.link_type || "").trim().toLowerCase();
        return !nonResTypes.has(ot) && !nonResTypes.has(rt) && !nonResLinks.has(lt);
      });
      const svg = panel.querySelector("svg.graph-canvas-svg");
      const hop1All = affected.filter((a) => Number(a.hop || 1) === 1);
      const hop2All = affected.filter((a) => Number(a.hop || 1) === 2);
      const hop3All = affected.filter((a) => Number(a.hop || 1) >= 3);
      const affById = new Map();
      affected.forEach((a) => {
        if (a && a.id) affById.set(String(a.id), a);
      });
      const targetIdKey = String(payload.target_id || targetName);
      const childrenByParent = new Map();
      affected.forEach((a) => {
        const pid = String(a?.parent_id || (Number(a?.hop || 1) === 1 ? targetIdKey : ""));
        if (!pid) return;
        if (!childrenByParent.has(pid)) childrenByParent.set(pid, []);
        childrenByParent.get(pid).push(a);
      });
      const buildBlastPath = (aff) => {
        if (!aff) return targetName;
        const parts = [];
        const seen = new Set();
        let cur = aff;
        while (cur && parts.length < 4) {
          const cid = String(cur.id || "");
          if (cid && seen.has(cid)) break;
          if (cid) seen.add(cid);
          parts.unshift(String(cur.display_name || cur.name || shortRefName(cid)));
          const pid = String(cur.parent_id || "");
          if (!pid || pid === targetIdKey) break;
          const pNode = affById.get(pid);
          if (pNode) {
            cur = pNode;
          } else {
            if (cur.parent_name) parts.unshift(String(cur.parent_name));
            break;
          }
        }
        parts.unshift(targetName);
        return parts.join(" → ");
      };

      const renderBlastConcentricSvg = (selectedHop, selectedResId) => {
        if (!svg) return;
        const curHop = [1, 2, 3].includes(Number(selectedHop)) ? Number(selectedHop) : 1;
        clearEl(svg);
        svg.setAttribute("viewBox", "0 0 960 460");
        svg.setAttribute("preserveAspectRatio", "xMidYMid meet");

        const ringsLayer = mkSvgEl("g", { class: "cs-graph-layer-rings" });
        const edgesLayer = mkSvgEl("g", { class: "cs-graph-layer-edges" });
        const nodesLayer = mkSvgEl("g", { class: "cs-graph-layer-nodes" });

        // Solid concentric rings (zero stroke-dasharray, Calm Slate opacity gradation)
        ringsLayer.appendChild(mkSvgEl("circle", {
          cx: "480", cy: "230", r: "212",
          fill: "var(--cs-shade)", "fill-opacity": curHop >= 3 ? "0.18" : "0.08",
          stroke: "var(--cs-hairline)", "stroke-width": curHop >= 3 ? "1.3" : "1",
          "stroke-opacity": curHop >= 3 ? "0.95" : "0.35",
          "data-hop-ring": "3"
        }));
        ringsLayer.appendChild(mkSvgEl("circle", {
          cx: "480", cy: "230", r: "148",
          fill: "var(--sig-auto)", "fill-opacity": curHop >= 2 ? "0.04" : "0.015",
          stroke: "var(--sig-auto)", "stroke-width": curHop >= 2 ? "1.25" : "1",
          "stroke-opacity": curHop >= 2 ? "0.55" : "0.22",
          "data-hop-ring": "2"
        }));
        ringsLayer.appendChild(mkSvgEl("circle", {
          cx: "480", cy: "230", r: "86",
          fill: "var(--sig-sre)", "fill-opacity": "0.055",
          stroke: "var(--sig-sre)", "stroke-width": "1.35", "stroke-opacity": "0.62",
          "data-hop-ring": "1"
        }));
        ringsLayer.appendChild(mkSvgEl("text", { x: "480", y: "32", "text-anchor": "middle", "font-size": "12", "font-weight": curHop >= 3 ? "600" : "500", fill: "var(--cs-text-soft)", "data-hop-ring": "3" }, `3단계 확장 영향 (${h3.toLocaleString("ko-KR")}개)`));
        ringsLayer.appendChild(mkSvgEl("text", { x: "480", y: "96", "text-anchor": "middle", "font-size": "12", "font-weight": curHop >= 2 ? "600" : "500", fill: curHop >= 2 ? "var(--cs-text)" : "var(--cs-text-soft)", "data-hop-ring": "2" }, `2단계 간접 영향 (${h2.toLocaleString("ko-KR")}개)`));
        ringsLayer.appendChild(mkSvgEl("text", { x: "480", y: "158", "text-anchor": "middle", "font-size": "12", "font-weight": "600", fill: "var(--sig-sre-text)", "data-hop-ring": "1" }, `1단계 직접 영향 (${h1.toLocaleString("ko-KR")}개)`));

        // Coherent parent-child slot assignment so every 2-hop edge connects to its true 1-hop parent
        // and every 3-hop edge connects to its true 2-hop parent without crossing unrelated cards.
        const h1Slots = curHop === 1
          ? [
              { x: 196, y: 66, q: "TL" },  { x: 592, y: 66, q: "TR" },
              { x: 196, y: 134, q: "TL" }, { x: 592, y: 134, q: "TR" },
              { x: 196, y: 278, q: "BL" }, { x: 592, y: 278, q: "BR" },
              { x: 196, y: 346, q: "BL" }, { x: 592, y: 346, q: "BR" }
            ]
          : [
              { x: 196, y: 134, q: "TL" }, { x: 592, y: 134, q: "TR" },
              { x: 196, y: 278, q: "BL" }, { x: 592, y: 278, q: "BR" }
            ];
        const h2SlotsByQ = {
          TL: [{ x: 196, y: 66, q: "TL" }, ...(curHop === 2 ? [{ x: 10, y: 134, q: "TL" }] : [])],
          TR: [{ x: 592, y: 66, q: "TR" }, ...(curHop === 2 ? [{ x: 778, y: 134, q: "TR" }] : [])],
          BL: [{ x: 196, y: 346, q: "BL" }, ...(curHop === 2 ? [{ x: 10, y: 278, q: "BL" }] : [])],
          BR: [{ x: 592, y: 346, q: "BR" }, ...(curHop === 2 ? [{ x: 778, y: 278, q: "BR" }] : [])]
        };
        const h3SlotsByQ = {
          TL: [{ x: 10, y: 134, q: "TL" }],
          TR: [{ x: 778, y: 134, q: "TR" }],
          BL: [{ x: 10, y: 278, q: "BL" }],
          BR: [{ x: 778, y: 278, q: "BR" }]
        };

        const pickedH1 = [];
        const pickedH1Ids = new Set();
        const pushH1 = (node) => {
          if (!node || !node.id || pickedH1Ids.has(String(node.id)) || pickedH1.length >= h1Slots.length) return;
          pickedH1Ids.add(String(node.id));
          pickedH1.push(node);
        };
        // Keep selected node's ancestor chain visible when user selects a 2-hop or 3-hop item
        if (selectedResId && affById.has(selectedResId)) {
          const selNode = affById.get(selectedResId);
          const selHop = Number(selNode.hop || 1);
          if (selHop === 1) pushH1(selNode);
          else if (selHop === 2 && selNode.parent_id && affById.has(String(selNode.parent_id))) pushH1(affById.get(String(selNode.parent_id)));
          else if (selHop >= 3 && selNode.parent_id && affById.has(String(selNode.parent_id))) {
            const p2 = affById.get(String(selNode.parent_id));
            if (p2?.parent_id && affById.has(String(p2.parent_id))) pushH1(affById.get(String(p2.parent_id)));
          }
        }
        // When showing hop >= 2, prioritize Hop-1 nodes that actually parent Hop-2/Hop-3 descendants
        if (curHop >= 2) {
          const h1WithH3 = [];
          const h1WithH2 = [];
          const h1Leaf = [];
          hop1All.forEach((n) => {
            const kids2 = (childrenByParent.get(String(n.id)) || []).filter((k) => Number(k.hop) === 2);
            const hasH3 = curHop >= 3 && kids2.some((k2) => (childrenByParent.get(String(k2.id)) || []).some((k3) => Number(k3.hop) >= 3));
            if (hasH3) h1WithH3.push(n);
            else if (kids2.length > 0) h1WithH2.push(n);
            else h1Leaf.push(n);
          });
          h1WithH3.forEach(pushH1);
          h1WithH2.forEach(pushH1);
          h1Leaf.forEach(pushH1);
        } else {
          hop1All.forEach(pushH1);
        }

        const placements = [];
        const placedById = new Map();
        const placedByHop = { 1: 0, 2: 0, 3: 0 };

        pickedH1.forEach((aff, i) => {
          const sl = h1Slots[i];
          if (!sl) return;
          const entry = { aff, x: sl.x, y: sl.y, q: sl.q, hop: 1 };
          placements.push(entry);
          placedById.set(String(aff.id), entry);
          placedByHop[1] += 1;
        });

        // Place Hop-2 nodes adjacent to their actual displayed Hop-1 parent
        if (curHop >= 2 && hop2All.length > 0) {
          const freeH2 = {
            TL: h2SlotsByQ.TL.slice(),
            TR: h2SlotsByQ.TR.slice(),
            BL: h2SlotsByQ.BL.slice(),
            BR: h2SlotsByQ.BR.slice()
          };
          const h2Cap = curHop === 2 ? 6 : 4;
          const placedH2Ids = new Set();
          const takeH2Slot = (prefQ) => {
            if (prefQ && freeH2[prefQ] && freeH2[prefQ].length) return freeH2[prefQ].shift();
            const sameSide = prefQ === "TL" ? ["BL", "TR", "BR"]
              : prefQ === "BL" ? ["TL", "BR", "TR"]
              : prefQ === "TR" ? ["BR", "TL", "BL"]
              : ["TR", "BL", "TL"];
            for (let i = 0; i < sameSide.length; i += 1) {
              if (freeH2[sameSide[i]].length) return freeH2[sameSide[i]].shift();
            }
            return null;
          };
          const h2Ordered = [];
          const pushH2Cand = (n) => {
            if (!n || !n.id || placedH2Ids.has(String(n.id))) return;
            placedH2Ids.add(String(n.id));
            h2Ordered.push(n);
          };
          if (selectedResId && affById.has(selectedResId)) {
            const selNode = affById.get(selectedResId);
            if (Number(selNode.hop) === 2) pushH2Cand(selNode);
            else if (Number(selNode.hop) >= 3 && selNode.parent_id && affById.has(String(selNode.parent_id))) {
              pushH2Cand(affById.get(String(selNode.parent_id)));
            }
          }
          // Prefer Hop-2 nodes whose Hop-1 parent is displayed (and that have Hop-3 children when curHop===3)
          const h2LinkedH3 = [];
          const h2Linked = [];
          const h2Other = [];
          hop2All.forEach((n) => {
            const parentPlaced = placedById.has(String(n.parent_id || ""));
            const hasH3 = curHop >= 3 && (childrenByParent.get(String(n.id)) || []).some((k) => Number(k.hop) >= 3);
            if (parentPlaced && hasH3) h2LinkedH3.push(n);
            else if (parentPlaced) h2Linked.push(n);
            else h2Other.push(n);
          });
          h2LinkedH3.forEach(pushH2Cand);
          h2Linked.forEach(pushH2Cand);
          h2Other.forEach(pushH2Cand);

          for (let i = 0; i < h2Ordered.length && placedByHop[2] < h2Cap; i += 1) {
            const aff = h2Ordered[i];
            const parentPl = placedById.get(String(aff.parent_id || ""));
            const sl = takeH2Slot(parentPl?.q || null);
            if (!sl) break;
            const entry = { aff, x: sl.x, y: sl.y, q: sl.q, hop: 2 };
            placements.push(entry);
            placedById.set(String(aff.id), entry);
            placedByHop[2] += 1;
          }
        }

        // Place Hop-3 nodes adjacent to their actual displayed Hop-2 parent
        if (curHop >= 3 && hop3All.length > 0) {
          const freeH3 = {
            TL: h3SlotsByQ.TL.slice(),
            TR: h3SlotsByQ.TR.slice(),
            BL: h3SlotsByQ.BL.slice(),
            BR: h3SlotsByQ.BR.slice()
          };
          const placedH3Ids = new Set();
          const takeH3Slot = (prefQ) => {
            if (prefQ && freeH3[prefQ] && freeH3[prefQ].length) return freeH3[prefQ].shift();
            const sameSide = prefQ === "TL" ? ["BL", "TR", "BR"]
              : prefQ === "BL" ? ["TL", "BR", "TR"]
              : prefQ === "TR" ? ["BR", "TL", "BL"]
              : ["TR", "BL", "TL"];
            for (let i = 0; i < sameSide.length; i += 1) {
              if (freeH3[sameSide[i]].length) return freeH3[sameSide[i]].shift();
            }
            return null;
          };
          const h3Ordered = [];
          const pushH3Cand = (n) => {
            if (!n || !n.id || placedH3Ids.has(String(n.id))) return;
            placedH3Ids.add(String(n.id));
            h3Ordered.push(n);
          };
          if (selectedResId && affById.has(selectedResId) && Number(affById.get(selectedResId).hop) >= 3) {
            pushH3Cand(affById.get(selectedResId));
          }
          hop3All.filter((n) => placedById.has(String(n.parent_id || ""))).forEach(pushH3Cand);
          hop3All.filter((n) => !placedById.has(String(n.parent_id || ""))).forEach(pushH3Cand);

          for (let i = 0; i < h3Ordered.length && placedByHop[3] < 4; i += 1) {
            const aff = h3Ordered[i];
            const parentPl = placedById.get(String(aff.parent_id || ""));
            const sl = takeH3Slot(parentPl?.q || null);
            if (!sl) break;
            const entry = { aff, x: sl.x, y: sl.y, q: sl.q, hop: 3 };
            placements.push(entry);
            placedById.set(String(aff.id), entry);
            placedByHop[3] += 1;
          }
        }

        const buildEdgePath = (childPl, parentPl) => {
          const cx = childPl.x;
          const cy = childPl.y;
          const childMidY = cy + 24;
          const childIsLeft = cx < 480;
          if (!parentPl) {
            // Center -> Hop-1 card
            const sx = childIsLeft ? 394 : 566;
            const sy = 230;
            const ex = childIsLeft ? cx + 172 : cx;
            const ey = childMidY;
            const mx = Math.round((sx + ex) / 2);
            return `M${sx} ${sy} C${mx} ${sy} ${mx} ${ey} ${ex} ${ey}`;
          }
          const px = parentPl.x;
          const py = parentPl.y;
          const parentMidY = py + 24;
          // Vertically stacked cards in the same column (e.g. H1-TL -> H2-TL or H1-BL -> H2-BL)
          if (px === cx) {
            const anchorX = px + 86;
            const sy = cy < py ? py : py + 48;
            const ey = cy < py ? cy + 48 : cy;
            return `M${anchorX} ${sy} L${anchorX} ${ey}`;
          }
          // Horizontally adjacent cards (e.g. H2-TL -> H3-TL or H1-TL -> H2 outer)
          const goingLeft = cx < px;
          const sx = goingLeft ? px : px + 172;
          const ex = goingLeft ? cx + 172 : cx;
          const sy = parentMidY;
          const ey = childMidY;
          const dx = Math.abs(ex - sx);
          if (dx >= 12) {
            const mx = Math.round((sx + ex) / 2);
            return `M${sx} ${sy} C${mx} ${sy} ${mx} ${ey} ${ex} ${ey}`;
          }
          // Outer gutter routing when parent and child share a side in different rows
          const gutterX = goingLeft ? Math.min(px, cx) - 10 : Math.max(px, cx) + 182;
          return `M${sx} ${sy} C${gutterX} ${sy} ${gutterX} ${ey} ${ex} ${ey}`;
        };

        placements.forEach((pl) => {
          const aff = pl.aff;
          const sl = pl;
          const nm = String(aff.display_name || aff.name || shortRefName(aff.id));
          const rt = String(aff.resource_type || "Resource");
          const rtKo = hResourceType(rt);
          const ltKo = hLinkType(aff.link_type || "linked");
          const hp = Number(aff.hop || pl.hop);
          const resId = String(aff.id || nm);
          const affKey = `blast-aff:${resId}`;
          const parentId = String(aff.parent_id || (hp === 1 ? targetIdKey : ""));
          const parentPl = hp === 1 ? null : (placedById.get(parentId) || null);
          const parentName = hp === 1
            ? targetName
            : String(aff.parent_name || (parentPl ? (parentPl.aff.display_name || parentPl.aff.name) : "") || shortRefName(parentId));
          const lineagePath = buildBlastPath(aff);
          const edgeStroke = hp === 1 ? "var(--sig-sre)" : (hp === 2 ? "var(--sig-auto)" : "var(--cs-text-soft)");
          const edgeOpacity = hp === 1 ? "0.78" : (hp === 2 ? "0.62" : "0.48");

          const eg = mkSvgEl("g", {
            class: "svg-edge-group",
            "pointer-events": "none",
            "data-hop-ring": String(hp),
            "data-edge-src": parentName || targetName,
            "data-edge-dst": `${nm} (${hp}단계)`,
            "data-edge-link": String(aff.link_type || "")
          });
          if (hp === 1 || parentPl) {
            eg.appendChild(mkSvgEl("path", {
              d: buildEdgePath(pl, parentPl),
              fill: "none",
              stroke: edgeStroke,
              "stroke-width": hp === 1 ? "1.35" : "1.15",
              "stroke-opacity": edgeOpacity
            }));
          } else {
            // If this node's parent was not among the top displayed slots, connect from the previous hop ring
            // perimeter instead of falsely drawing a line from the center target node.
            const ringR = hp === 2 ? 86 : 148;
            const isLeft = sl.x < 480;
            const ex = isLeft ? sl.x + 172 : sl.x;
            const ey = sl.y + 24;
            const ang = Math.atan2(ey - 230, ex - 480);
            const sx = Math.round(480 + Math.cos(ang) * ringR);
            const sy = Math.round(230 + Math.sin(ang) * ringR);
            eg.appendChild(mkSvgEl("path", {
              d: `M${sx} ${sy} L${ex} ${ey}`,
              fill: "none",
              stroke: edgeStroke,
              "stroke-width": "1.1",
              "stroke-opacity": "0.42"
            }));
          }
          edgesLayer.appendChild(eg);

          const isSelected = Boolean(selectedResId && selectedResId === resId);
          const ng = mkSvgEl("g", {
            class: `graph-node${isSelected ? " is-selected" : ""}`,
            tabindex: "0",
            role: "button",
            style: "cursor:pointer",
            "aria-label": `${nm} · ${hp}단계 파급`,
            "data-ut-tip": `${nm} · ${rtKo} · ${hp}단계 (${ltKo}) · 경로: ${lineagePath} · ${resId}`,
            "data-resource-id": resId,
            "data-hop-ring": String(hp),
            "data-gnode-name": nm,
            "data-gnode-type": `${hp}단계 파급 · ${rtKo}`,
            "data-gnode-status": ltKo,
            "data-gnode-lineage": lineagePath,
            "data-gnode-note": `조회 전용 시뮬레이션입니다. '${lineagePath}' 경로의 '${ltKo}' 관계를 통해 ${hp}단계 범위에서 영향을 받는 ${rtKo} 리소스이며, 7대 안전장치 및 사전 승인 검증 대상입니다.`
          });
          ng.appendChild(mkSvgEl("title", null, `${nm} · ${rtKo} · ${hp}단계 (${ltKo}) · ${lineagePath}`));
          ng.appendChild(mkSvgEl("rect", { class: "node-hit-area", x: String(sl.x), y: String(sl.y), width: "172", height: "48", rx: "6", fill: "transparent", "pointer-events": "all" }));
          ng.appendChild(mkSvgEl("rect", { x: String(sl.x), y: String(sl.y), width: "172", height: "48", rx: "6", fill: "var(--cs-surface, var(--cs-card))", stroke: isSelected ? "var(--sig-live)" : "var(--cs-hairline)", "stroke-width": isSelected ? "2" : "1" }));
          ng.appendChild(mkSvgEl("circle", { cx: String(sl.x + 160), cy: String(sl.y + 11), r: "3", fill: edgeStroke }));
          ng.appendChild(mkSvgEl("image", { href: resolveBlastIcon(rt, nm, aff.icon), x: String(sl.x + 10), y: String(sl.y + 12), width: "24", height: "24" }));
          ng.appendChild(mkSvgEl("text", { x: String(sl.x + 40), y: String(sl.y + 22), "font-size": "12", "font-weight": "700", fill: "var(--cs-text)" }, truncateAsciiEllipsis(nm, 15)));
          ng.appendChild(mkSvgEl("text", { x: String(sl.x + 40), y: String(sl.y + 39), "font-size": "12", fill: hp === 1 ? "var(--sig-sre-text)" : "var(--cs-text-soft)" }, truncateAsciiEllipsis(`${hp}단계 · ${ltKo}`, 17)));

          const activateNode = (ev) => {
            ev?.stopPropagation?.();
            const nowHop = Number(panel.getAttribute("data-active-hop") || curHop);
            if (hp > nowHop) {
              applyBlastHopSelection(hp);
              if (!applyingGovernanceUrlState && window.FdaiUrlState && activeGovernancePanelId() === "blast-radius") {
                window.FdaiUrlState.set({ hop: hp === 1 ? null : String(hp) }, { push: true });
              }
              renderBlastConcentricSvg(hp, resId);
            } else {
              svg.querySelectorAll("g.graph-node").forEach((el) => el.classList.toggle("is-selected", el === ng));
            }
            setBlastInspectorFields({
              resId,
              resimTargetId: resId,
              hop: hp,
              name: nm,
              type: rtKo,
              status: ltKo,
              lineage: lineagePath,
              scopeLabel: parseBlastScopeFromId(resId, payload.target_location),
              note: "",
              techRows: [["원본 리소스 ID", resId]]
            });
            openBlastInspector(ng);
            if (activeGovernancePanelId() === "blast-radius") selSetItem(affKey);
            const tblRow = document.querySelector(`#tbl-blast-affected tbody tr[data-blast-aff-item="${CSS.escape(affKey)}"]`);
            if (tblRow) {
              tblRow.closest("tbody")?.querySelectorAll("tr").forEach((r) => r.classList.toggle("is-selected", r === tblRow));
            }
          };
          ng.addEventListener("click", activateNode);
          ng.addEventListener("keydown", (ev) => {
            if (ev.key === "Enter" || ev.key === " ") {
              ev.preventDefault();
              activateNode(ev);
            }
          });
          nodesLayer.appendChild(ng);
        });

        // Remaining count "+N개 더 보기" pills synced to bottom #tbl-blast-affected table
        const remCounts = [
          { hop: 1, rem: Math.max(0, h1 - placedByHop[1]), cx: 220 },
          ...(curHop >= 2 ? [{ hop: 2, rem: Math.max(0, h2 - placedByHop[2]), cx: 480 }] : []),
          ...(curHop >= 3 ? [{ hop: 3, rem: Math.max(0, h3 - placedByHop[3]), cx: 740 }] : [])
        ].filter((x) => x.rem > 0);
        remCounts.forEach((rcItem) => {
          const pillW = 166;
          const px = rcItem.cx - pillW / 2;
          const py = 414;
          const pg = mkSvgEl("g", {
            class: "blast-more-pill",
            tabindex: "0",
            role: "button",
            style: "cursor:pointer",
            "data-hop-ring": String(rcItem.hop),
            "aria-label": `${rcItem.hop}단계 잔여 영향 리소스 ${rcItem.rem}개 목록으로 이동`
          });
          pg.appendChild(mkSvgEl("rect", {
            x: String(px), y: String(py), width: String(pillW), height: "26", rx: "13",
            fill: "var(--cs-surface, var(--cs-card))", stroke: "var(--cs-hairline)", "stroke-width": "1"
          }));
          pg.appendChild(mkSvgEl("text", {
            x: String(rcItem.cx), y: String(py + 17), "text-anchor": "middle",
            "font-size": "12", "font-weight": "600", fill: "var(--cs-text-soft)"
          }, `${rcItem.hop}단계 +${rcItem.rem.toLocaleString("ko-KR")}개 더 보기`));
          const jumpToTable = (ev) => {
            ev?.stopPropagation?.();
            applyBlastHopSelection(rcItem.hop);
            const hf = document.getElementById("blastAffHopFilter");
            if (hf) hf.value = String(rcItem.hop);
            window.__govBlastVisibleLimit = 40;
            if (typeof window.__govRenderBlastAffectedRows === "function") window.__govRenderBlastAffectedRows();
            document.getElementById("tbl-blast-affected")?.scrollIntoView({ behavior: "smooth", block: "start" });
          };
          pg.addEventListener("click", jumpToTable);
          pg.addEventListener("keydown", (ev) => {
            if (ev.key === "Enter" || ev.key === " ") {
              ev.preventDefault();
              jumpToTable(ev);
            }
          });
          nodesLayer.appendChild(pg);
        });

        const centerSelected = !selectedResId || selectedResId === String(payload.target_id || targetName);
        const cg = mkSvgEl("g", {
          class: `graph-node${centerSelected ? " is-selected" : ""}`,
          tabindex: "0",
          role: "button",
          style: "cursor:pointer",
          "aria-label": `${targetName} · ${targetTypeKo}`,
          "data-ut-tip": `${targetName} · ${targetTypeKo} · ${rc} (1단계 ${h1} · 2단계 ${h2} · 3단계 ${h3})`,
          "data-resource-id": String(payload.target_id || targetName),
          "data-gnode-name": targetName,
          "data-gnode-type": `변경 중심 대상 (${targetTypeKo})`,
          "data-gnode-status": `1단계 ${h1} · 2단계 ${h2} · 3단계 ${h3} · ${rc}`,
          "data-gnode-lineage": `${targetName} 기준 1~3단계 실측 (${total.toLocaleString("ko-KR")}개)`,
          "data-gnode-note": `조회 전용 시뮬레이션입니다. ${targetTypeKo} '${targetName}' 변경 전 7대 안전장치(중지 조건·검증된 롤백·영향 반경 한도·드라이런·잠금·멱등키·2단계 감사) 및 담당자 승인 검증이 필수입니다.`
        });
        cg.appendChild(mkSvgEl("title", null, `${targetName} · ${targetTypeKo} (${rc})`));
        cg.appendChild(mkSvgEl("rect", { class: "node-hit-area", x: "394", y: "198", width: "172", height: "64", rx: "6", fill: "transparent", "pointer-events": "all" }));
        cg.appendChild(mkSvgEl("rect", { x: "394", y: "198", width: "172", height: "64", rx: "6", fill: "var(--cs-surface, var(--cs-card))", stroke: "var(--sig-live)", "stroke-width": centerSelected ? "2" : "1.5" }));
        cg.appendChild(mkSvgEl("circle", { cx: "554", cy: "210", r: "3.5", fill: "var(--sig-human)" }));
        cg.appendChild(mkSvgEl("image", { href: resolveBlastIcon(targetType, targetName, payload.target_icon), x: "404", y: "214", width: "30", height: "30" }));
        cg.appendChild(mkSvgEl("text", { x: "442", y: "226", "font-size": "12.5", "font-weight": "700", fill: "var(--cs-text)" }, truncateAsciiEllipsis(targetName, 15)));
        cg.appendChild(mkSvgEl("text", { x: "442", y: "246", "font-size": "12", fill: "var(--sig-human-text)" }, `${rc} · 영향 ${total.toLocaleString("ko-KR")}건`));
        const activateCenter = (ev) => {
          ev?.stopPropagation?.();
          svg.querySelectorAll("g.graph-node").forEach((el) => el.classList.toggle("is-selected", el === cg));
          setBlastInspectorFields({
            resId: payload.target_id || targetName,
            resimTargetId: null,
            hop: curHop,
            name: targetName,
            type: targetTypeKo,
            status: "",
            lineage: targetName,
            scopeLabel: parseBlastScopeFromId(payload.target_id, payload.target_location),
            note: "",
            techRows: [["원본 대상 ID", payload.target_id || targetName]]
          });
          openBlastInspector(cg);
          if (activeGovernancePanelId() === "blast-radius" && payload.target_id) selSetItem(payload.target_id);
        };
        cg.addEventListener("click", activateCenter);
        cg.addEventListener("keydown", (ev) => {
          if (ev.key === "Enter" || ev.key === " ") {
            ev.preventDefault();
            activateCenter(ev);
          }
        });
        nodesLayer.appendChild(cg);
        svg.append(ringsLayer, edgesLayer, nodesLayer);
        window.fdaiEnforceSvgEdgeBehindNode?.(panel);
      };
      window.__govRenderBlastSvg = renderBlastConcentricSvg;
      const initialActiveHop = Number(panel.getAttribute("data-active-hop") || panel.querySelector("[data-hop-btn].is-active")?.getAttribute("data-hop-btn") || "1");
      renderBlastConcentricSvg(initialActiveHop, null);

      const tbody = document.querySelector("#tbl-blast-affected tbody");
      const activeHopBtn = panel.querySelector("[data-hop-btn].is-active");
      const activeHop = Number(activeHopBtn?.getAttribute("data-hop-btn") || "1");
      window.__govBlastAffectedAll = affected;
      window.__govBlastTargetName = targetName;
      window.__govBlastVisibleLimit = 12;
      const renderBlastAffectedRows = () => {
        if (!tbody) return;
        const curHop = Number(panel.getAttribute("data-active-hop") || activeHop || 1);
        const hopSub = document.getElementById("blastAffHopFilter")?.value || "all";
        const highImpactBtn = document.getElementById("blastHighImpactChip");
        const highImpactOnly = Boolean(highImpactBtn && highImpactBtn.getAttribute("aria-pressed") === "true");
        const qVal = (document.getElementById("blastAffSearch")?.value || "").trim().toLowerCase();
        const isHighImpactAff = (aff) => {
          const hp = Number(aff.hop || 1);
          if (hp === 1) return true;
          const lt = String(aff.link_type || "").toLowerCase();
          const rt = String(aff.resource_type || "").toLowerCase();
          return /(depends_on|routes_to|peered_with)/.test(lt)
            || /(kubernetes|managedclusters|postgres|sql|keyvault|key-vault|gateway|firewall|vnet|subnet|storage)/.test(rt);
        };
        const chips = [];
        if (qVal) chips.push({ label: `검색: ${qVal}`, onRemove: () => { const i = document.getElementById("blastAffSearch"); if (i) i.value = ""; renderBlastAffectedRows(); } });
        if (hopSub !== "all") chips.push({ label: `${hopSub}단계만`, onRemove: () => { const s = document.getElementById("blastAffHopFilter"); if (s) s.value = "all"; renderBlastAffectedRows(); } });
        if (highImpactOnly) chips.push({ label: "고영향 리소스만", onRemove: () => { if (highImpactBtn) { highImpactBtn.setAttribute("aria-pressed", "false"); highImpactBtn.classList.remove("is-active"); } if (window.FdaiUrlState && activeGovernancePanelId() === "blast-radius") window.FdaiUrlState.set({ high_impact: null }); renderBlastAffectedRows(); } });
        renderActiveFilterBar("blastActiveFilters", chips, () => {
          const i = document.getElementById("blastAffSearch"); if (i) i.value = "";
          const s = document.getElementById("blastAffHopFilter"); if (s) s.value = "all";
          if (highImpactBtn) { highImpactBtn.setAttribute("aria-pressed", "false"); highImpactBtn.classList.remove("is-active"); }
          if (window.FdaiUrlState && activeGovernancePanelId() === "blast-radius") window.FdaiUrlState.set({ q: null, aff_hop: null, high_impact: null });
          renderBlastAffectedRows();
        });
        const filtered = affected.filter((aff) => {
          const hp = Number(aff.hop || 1);
          if (hp > curHop) return false;
          if (hopSub !== "all" && String(hp) !== hopSub) return false;
          if (highImpactOnly && !isHighImpactAff(aff)) return false;
          if (qVal) {
            const nm = String(aff.display_name || aff.name || aff.id || "");
            const rt = hResourceType(aff.resource_type || "Resource");
            const lt = hLinkType(aff.link_type || "linked");
            if (!`${nm} ${rt} ${lt}`.toLowerCase().includes(qVal)) return false;
          }
          return true;
        });
        clearEl(tbody);
        const blastFilterSig = `${qVal}|${curHop}|${hopSub}|${highImpactOnly ? 1 : 0}|${filtered.length}`;
        if (window.__govBlastLastSig !== blastFilterSig) {
          window.__govBlastLastSig = blastFilterSig;
          window.__govBlastPage = 1;
        }
        const blastPageSize = Number(window.__govBlastPageSize || 25);
        const blastTotalPages = Math.max(1, Math.ceil(filtered.length / blastPageSize));
        const blastPage = Math.max(1, Math.min(blastTotalPages, Number(window.__govBlastPage || 1)));
        window.__govBlastPage = blastPage;
        const blastStart = (blastPage - 1) * blastPageSize;
        const pageSlice = filtered.slice(blastStart, blastStart + blastPageSize);
        if (pageSlice.length > 0) {
          const frag = document.createDocumentFragment();
          pageSlice.forEach((aff) => {
            const hp = Number(aff.hop || 1);
            const nm = String(aff.display_name || aff.name || shortRefName(aff.id));
            const rt = String(aff.resource_type || "Resource");
            const rtKo = hResourceType(rt);
            const ltKo = hLinkType(aff.link_type || "linked");
            const tone = hp === 1 ? "sre" : (hp === 2 ? "human" : "neutral");
            const affKey = `blast-aff:${aff.id || nm}`;
            const tr = mkEl("tr", {
              className: "gov-rule-row",
              tabindex: "0",
              "data-blast-hop": String(hp),
              "data-blast-aff-item": affKey
            });
            const td1 = mkEl("td", { className: "cell-strong" });
            const wrap = mkEl("span", { className: "gov-res-cell" });
            wrap.appendChild(mkEl("img", { src: resolveBlastIcon(rt, nm, aff.icon), width: "16", height: "16", alt: "" }));
            const nmSpan = mkEl("span");
            govHighlightInto(nmSpan, nm, qVal);
            wrap.appendChild(nmSpan);
            td1.appendChild(wrap);
            tr.appendChild(td1);
            const td2 = mkEl("td", { "data-sort-val": String(hp) });
            td2.appendChild(mkStatusInline(tone, `${hp}단계`));
            tr.appendChild(td2);
            const viaParentName = hp > 1 && aff.parent_name ? String(aff.parent_name) : "";
            const relCellTxt = viaParentName ? `${ltKo} (${viaParentName})` : ltKo;
            tr.appendChild(mkEl("td", { className: "cell-muted" }, relCellTxt));
            const td4 = mkEl("td");
            td4.appendChild(mkStatusInline("live", "검증됨"));
            tr.appendChild(td4);
            const rowLineage = buildBlastPath(aff);
            tr.appendChild(mkEl("td", { className: "cell-muted", title: rowLineage }, `${rtKo} · ${relCellTxt}`));
            const openRowInspector = () => {
              tbody.querySelectorAll("tr").forEach((r) => r.classList.toggle("is-selected", r === tr));
              const matchSvg = panel.querySelector(`svg.graph-canvas-svg g.graph-node[data-resource-id="${CSS.escape(String(aff.id || nm))}"]`);
              if (matchSvg) {
                panel.querySelectorAll("svg.graph-canvas-svg g.graph-node").forEach((el) => el.classList.toggle("is-selected", el === matchSvg));
              }
              setBlastInspectorFields({
                resId: String(aff.id || nm),
                resimTargetId: String(aff.id || ""),
                hop: hp,
                name: nm,
                type: rtKo,
                status: ltKo,
                lineage: rowLineage,
                scopeLabel: parseBlastScopeFromId(aff.id, payload.target_location),
                note: "",
                techRows: [["원본 리소스 ID", aff.id || ""]]
              });
              if (activeGovernancePanelId() === "blast-radius") selSetItem(affKey);
              openBlastInspector(tr);
            };
            govRowActionMap.set(tr, openRowInspector);
            frag.appendChild(tr);
          });
          tbody.appendChild(frag);
          bindDelegatedTableRowClicks(tbody);
        } else {
          const tr = mkEl("tr", { "data-blast-hop": "1" });
          const hasFilter = Boolean(qVal || hopSub !== "all");
          tr.appendChild(mkFilterEmptyTd(
            5,
            hasFilter
              ? `선택 대상(${targetName})의 현재 필터 조건에 일치하는 파급 리소스가 없습니다.`
              : `선택 대상(${targetName})에서 관측된 직접·간접 파급 리소스가 없습니다.`,
            hasFilter ? () => {
              const si = document.getElementById("blastAffSearch"); if (si) si.value = "";
              const hs = document.getElementById("blastAffHopFilter"); if (hs) hs.value = "all";
              window.__govBlastVisibleLimit = 20;
              renderBlastAffectedRows();
            } : null,
            "필터 초기화"
          ));
          tbody.appendChild(tr);
        }
        const pager = document.getElementById("blastAffPager");
        if (pager && typeof window.fdaiRenderTablePager === "function") {
          window.fdaiRenderTablePager(pager, {
            total: filtered.length,
            page: blastPage,
            pageSize: blastPageSize,
            pageSizes: [25, 50, 100],
            itemUnit: "개 리소스",
            sticky: true,
            hideWhenSinglePage: true,
            ariaLabel: "파급 리소스 목록 페이지 이동",
            scrollTarget: "#tbl-blast-affected",
            onPageChange: (nextPage) => {
              window.__govBlastPage = nextPage;
              renderBlastAffectedRows();
            },
            onPageSizeChange: (nextSize) => {
              window.__govBlastPageSize = nextSize;
              window.__govBlastPage = 1;
              renderBlastAffectedRows();
            }
          });
        }
      };
      window.__govRenderBlastAffectedRows = renderBlastAffectedRows;
      govAttachColumnPicker("tbl-blast-affected", "blastColPickerHost", "fdai:gov:cols:blast");
      if (!panel.dataset.blastFiltersWired) {
        panel.dataset.blastFiltersWired = "1";
        document.getElementById("blastAffSearch")?.addEventListener("input", govDebounce(() => { window.__govBlastVisibleLimit = 12; if (window.__govRenderBlastAffectedRows) window.__govRenderBlastAffectedRows(); }, 220));
        document.getElementById("blastAffHopFilter")?.addEventListener("change", () => {
          window.__govBlastVisibleLimit = 12;
          const hv = document.getElementById("blastAffHopFilter")?.value || "all";
          if (!applyingGovernanceUrlState && window.FdaiUrlState && activeGovernancePanelId() === "blast-radius") {
            window.FdaiUrlState.set({ aff_hop: hv === "all" ? null : hv });
          }
          if (window.__govRenderBlastAffectedRows) window.__govRenderBlastAffectedRows();
        });
        document.getElementById("blastHighImpactChip")?.addEventListener("click", (ev) => {
          const btn = ev.currentTarget;
          if (!(btn instanceof Element)) return;
          const next = btn.getAttribute("aria-pressed") !== "true";
          btn.setAttribute("aria-pressed", String(next));
          btn.classList.toggle("is-active", next);
          window.__govBlastVisibleLimit = 12;
          if (!applyingGovernanceUrlState && window.FdaiUrlState && activeGovernancePanelId() === "blast-radius") {
            window.FdaiUrlState.set({ high_impact: next ? "1" : null }, { push: true });
          }
          if (window.__govRenderBlastAffectedRows) window.__govRenderBlastAffectedRows();
        });
        panel.addEventListener("click", (ev) => {
          if (ev.target instanceof Element && ev.target.closest("[data-hop-btn]")) {
            window.setTimeout(() => { if (window.__govRenderBlastAffectedRows) window.__govRenderBlastAffectedRows(); }, 0);
          }
        });
        const hopGroup = panel.querySelector('[role="group"][aria-label="영향 반경 깊이"]');
        hopGroup?.addEventListener("keydown", (ev) => {
          if (!["ArrowLeft", "ArrowRight", "Home", "End"].includes(ev.key)) return;
          const btns = Array.from(hopGroup.querySelectorAll("[data-hop-btn]"));
          const idx = btns.indexOf(document.activeElement);
          if (idx < 0 || !btns.length) return;
          ev.preventDefault();
          let nextIdx = idx;
          if (ev.key === "ArrowRight") nextIdx = (idx + 1) % btns.length;
          else if (ev.key === "ArrowLeft") nextIdx = (idx - 1 + btns.length) % btns.length;
          else if (ev.key === "Home") nextIdx = 0;
          else if (ev.key === "End") nextIdx = btns.length - 1;
          btns[nextIdx]?.focus();
          btns[nextIdx]?.click();
        });
        document.getElementById("blastChecklistBtn")?.addEventListener("click", (ev) => {
          const allAff = Array.isArray(window.__govBlastAffectedAll) ? window.__govBlastAffectedAll : [];
          const curHop = Number(panel.getAttribute("data-active-hop") || 1);
          const inHopCnt = allAff.filter((a) => Number(a.hop || 1) <= curHop).length;
          govAddChecklistItem(
            `[고영향 변경 검토] ${window.__govBlastTargetName || "대상"} · ${curHop}단계 파급 ${govFormatNumber(inHopCnt)}건 사전 승인 및 롤백 점검`,
            { target: window.__govBlastTargetName || "", hop: curHop, affected_count: inHopCnt },
            ev.currentTarget
          );
        });
        document.getElementById("blastCopyJsonBtn")?.addEventListener("click", (ev) => {
          const allAff = Array.isArray(window.__govBlastAffectedAll) ? window.__govBlastAffectedAll : [];
          const curHop = Number(panel.getAttribute("data-active-hop") || 1);
          govCopyJsonSafe({
            target: window.__govBlastTargetName || "",
            active_hop: curHop,
            affected_count: allAff.filter((a) => Number(a.hop || 1) <= curHop).length,
            total_measured_affected: allAff.length,
            high_impact_filter: document.getElementById("blastHighImpactChip")?.getAttribute("aria-pressed") === "true",
            affected_sample: allAff.filter((a) => Number(a.hop || 1) <= curHop).slice(0, 30).map((a) => ({
              id: a.id,
              name: a.display_name || a.name,
              hop: a.hop,
              resource_type: a.resource_type,
              link_type: a.link_type
            }))
          }, "변경 영향도 분석 JSON", ev.currentTarget);
        });
        document.getElementById("blastExportJsonlBtn")?.addEventListener("click", (ev) => {
          const allAff = Array.isArray(window.__govBlastAffectedAll) ? window.__govBlastAffectedAll : [];
          const curHop = Number(panel.getAttribute("data-active-hop") || 1);
          const recs = allAff
            .filter((a) => Number(a.hop || 1) <= curHop)
            .map((a) => ({
              target: window.__govBlastTargetName || "",
              id: a.id || "",
              name: a.display_name || a.name || "",
              hop: Number(a.hop || 1),
              resource_type: a.resource_type || "Resource",
              link_type: a.link_type || "linked"
            }));
          govExportJsonlSafe(recs, `governance-blast-radius-hop${curHop}.jsonl`, ev.currentTarget);
        });
      }
      renderBlastAffectedRows();

      if ((rc === "A3" || rc === "A4" || total >= 8) && window.__govBlastNotifiedTarget !== `${targetName}:${rc}:${total}`) {
        window.__govBlastNotifiedTarget = `${targetName}:${rc}:${total}`;
        govNotifySafe({
          domain: "governance",
          panel: "blast-radius",
          severity: rc === "A4" ? "critical" : "high",
          title: `고위험 변경 영향 감지 · ${targetName}`,
          message: `${rc} 등급 · 1~3단계 연결 리소스 ${total.toLocaleString("ko-KR")}건 감지 (담당자 승인 및 7대 안전장치 필수)`,
          href: selBuildUrl("blast-radius", payload.target_id || targetName)
        });
      }

      const blastAnalyzedAt = hTimestamp(payload.evaluated_at || payload.updated_at || Date.now());
      const blastFoot = document.getElementById("blastCanvasFoot");
      if (blastFoot) {
        blastFoot.textContent = `7대 안전장치 적용 · 분석 기준 시각: ${blastAnalyzedAt}`;
      }
      setBlastInspectorFields({
        resId: payload.target_id || targetName,
        resimTargetId: null,
        hop: activeHop,
        name: targetName,
        type: targetTypeKo,
        status: "",
        lineage: targetName,
        scopeLabel: parseBlastScopeFromId(payload.target_id, payload.target_location),
        note: "",
        techRows: [["원본 대상 ID", payload.target_id || targetName]]
      });
      const archLink = panel.querySelector('a[href*="/governance/architecture"]');
      if (archLink && payload.target_id) archLink.setAttribute("href", selBuildUrl("architecture", payload.target_id));
      const hilLink = panel.querySelector('a[href="/operations/hil-queue"] span');
      if (hilLink) hilLink.textContent = "관련 승인 대기열 보기";
      applyBlastHopSelection(activeHop);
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
        sel.appendChild(mkEl("option", { value: "" }, "등록된 워크플로 정의 없음"));
        applyWfTemplate("");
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

