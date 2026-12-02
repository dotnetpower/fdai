    function hydrateLiveArchitecture(payload, opts) {
      const isSample = Boolean(opts && opts.isSample);
      if (!isSample && !isGovernanceLiveMode()) return;
      if (!payload || typeof payload.total_resources !== "number") return;
      const nodes = Array.isArray(payload.nodes) ? payload.nodes : (Array.isArray(payload.top_resources) ? payload.top_resources : []);
      const edges = Array.isArray(payload.edges) ? payload.edges : (Array.isArray(payload.sample_links) ? payload.sample_links : []);
      const containers = Array.isArray(payload.containers) ? payload.containers : [];
      const views = Array.isArray(payload.views) ? payload.views : [];
      const sum = payload.summary || {};
      const snap = payload.active_snapshot || {};
      const primaryLoc = payload.locations?.[0]?.location || "미측정";
      const sig = `${isSample ? "S" : "L"}:${payload.active_scope || "all"}:${payload.total_resources}:${payload.total_links || 0}:${snap.id || ""}:${nodes.length}:${edges.length}`;
      const skipSvgRebuild = !isSample && sig === lastArchSignature && archNodesById.size > 0;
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

      setPanelStatPillMeta("architecture", 0, `${Number(payload.total_resources).toLocaleString("ko-KR")}개`, "도메인: governance · PostgreSQL 실측 리소스", `항목|관측 리소스;현재 값|${payload.total_resources}개;스냅샷|${snap.id || "active"}`, "PostgreSQL ontology_resource 테이블에서 실측된 리소스 수입니다.");
      setPanelStatPillMeta("architecture", 1, `${Number(payload.total_links || 0).toLocaleString("ko-KR")}개`, "도메인: governance · 온톨로지 링크", `항목|검증된 링크;현재 값|${payload.total_links || 0}개;표시 엣지|${edges.length}개`, "PostgreSQL ontology_link에 기록된 실측 관계 수입니다.");
      setPanelStatPillMeta("architecture", 2, `${Number(payload.resource_group_count || 0)}개`, "도메인: governance · 관측 리소스 그룹", `항목|리소스 그룹;현재 값|${payload.resource_group_count || 0}개;지역|${primaryLoc}`, "PostgreSQL 인벤토리에서 관측된 리소스 그룹 수입니다.");
      setPanelStatPillMeta("architecture", 3, `PE ${peCnt} · VNet ${vnetCnt}`, "도메인: governance · 실측 네트워크 경계", `VNet|${vnetCnt}개;Subnet|${snetCnt}개;Private Endpoint|${peCnt}개;NSG|${nsgCnt}개`, "실측 VNet, Subnet, Private Endpoint, NSG 수입니다.");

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

      // 2. Determine selectedArchNodeId WITHOUT resetting user's active selection on live-pulse
      const urlNode = selGetItem() || (window.FdaiUrlState ? window.FdaiUrlState.getParam("node", "") : "");
      if (selectedArchNodeId && archNodesById.has(selectedArchNodeId)) {
        // Keep current selection across live-pulse refresh!
      } else if (urlNode && archNodesById.has(urlNode)) {
        selectedArchNodeId = urlNode;
      } else if (nodes.length > 0) {
        selectedArchNodeId = nodes[0].id;
      } else {
        selectedArchNodeId = null;
      }

      // 3. Render dynamic SVG & real resource tree (skip rebuild if unchanged to prevent pulse jitter)
      if (!skipSvgRebuild) {
        const scrollEl = document.getElementById("archSvgScrollInner") || document.getElementById("archSvgStage");
        const prevScrollL = scrollEl ? scrollEl.scrollLeft : 0;
        const prevScrollT = scrollEl ? scrollEl.scrollTop : 0;
        renderArchitectureDynamicSvg(payload);
        if (scrollEl) { scrollEl.scrollLeft = prevScrollL; scrollEl.scrollTop = prevScrollT; }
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
          nodes.forEach((n) => {
            selEl.appendChild(mkEl("option", { value: String(n.id || "") }, `${truncateAsciiEllipsis(n.display_name || n.name, 30)} · ${hResourceType(n.resource_type)}`));
          });
        };
        populateSel(srcSel);
        populateSel(dstSel);
        srcSel.value = prevSrc;
        dstSel.value = prevDst;
        updateArchPath(false);
      }

      // 5. Sync inspector to preserved selectedArchNodeId
      if (selectedArchNodeId && archNodesById.has(selectedArchNodeId)) {
        selectArchNode(selectedArchNodeId, { updateUrl: false });
      }
    }

    function hydrateLiveBlastRadius(payload) {
      if (!isGovernanceLiveMode() || !payload || !payload.target) return;
      lastBlastPayload = payload;
      const h1 = Number(payload.hop_1 || 0);
      const h2 = Number(payload.hop_2 || 0);
      const h3 = Number(payload.hop_3 || 0);
      const total = Number(payload.total_affected ?? (h1 + h2 + h3));
      const rc = String(payload.risk_class || "A2");
      const targetName = String(payload.target);
      const targetType = String(payload.target_type || "Resource");
      const targetTypeKo = hResourceType(targetType);

      setPanelStatPillMeta("blast-radius", 0, truncateAsciiEllipsis(targetName, 26), "도메인: 거버넌스 · 실측 영향 분석", `항목|시뮬레이션 대상;현재 값|${targetName};유형|${targetTypeKo};방식|온톨로지 1~3홉 탐색`, "온톨로지 의존성 그래프 기반 1~3홉 변경 영향 반경 실측 결과입니다.", `원본 대상 ID|${payload.target_id || targetName};원본 리소스 유형|${targetType}`);
      setPanelStatPillMeta("blast-radius", 1, `${h1.toLocaleString("ko-KR")}개`, "도메인: 거버넌스 · 1-Hop 직접 영향", `항목|직접 영향 (1홉);현재 값|${h1}개;대상|${targetName}`, "대상 리소스와 1홉으로 직접 연결된 실측 온톨로지 리소스 수입니다.");
      setPanelStatPillMeta("blast-radius", 2, `${h2.toLocaleString("ko-KR")}개`, "도메인: 거버넌스 · 2-Hop 간접 영향", `항목|간접 영향 (2홉);현재 값|${h2}개;3홉 포함|${total}개`, "2홉 간접 의존 관계에 있는 실측 온톨로지 리소스 수입니다.");
      setPanelStatPillMeta("blast-radius", 3, `${rc} (실측)`, "도메인: 거버넌스 · 7대 안전장치 적용", `항목|예상 위험 등급;현재 값|${rc};영향 합계|${total}개`, "파급 범위 실측 결과에 따른 예상 위험 등급입니다.");

      const panel = document.querySelector('.panel-view[data-panel-id="blast-radius"]');
      if (!panel) return;
      panel.setAttribute("data-active-target", targetName);
      setBadgeEl(document.getElementById("blastToolbarBadge"), rc === "A3" ? "human" : "sre", `${rc} · 1-Hop ${h1} · 2-Hop ${h2} · 3-Hop ${h3} · 조회 전용 시뮬레이션`, true);
      const footEl = document.getElementById("blastCanvasFoot");
      if (footEl) footEl.textContent = "7대 안전장치: 중지 조건 · 검증된 롤백 · 영향 반경 한도 · 드라이런 · 잠금 · 멱등키 · 2단계 감사";

      const b1 = panel.querySelector('[data-hop-btn="1"]');
      const b2 = panel.querySelector('[data-hop-btn="2"]');
      const b3 = panel.querySelector('[data-hop-btn="3"]');
      if (b1) b1.textContent = `1단계 직접 영향 (${h1.toLocaleString("ko-KR")})`;
      if (b2) b2.textContent = `2단계 간접 영향 (${h2.toLocaleString("ko-KR")})`;
      if (b3) b3.textContent = `3단계 전체 영향 (${total.toLocaleString("ko-KR")})`;

      const tree = panel.querySelector(".graph-tree");
      const cands = Array.isArray(payload.candidates) ? payload.candidates : [];
      if (tree) {
        clearEl(tree);
        if (!cands.length) {
          tree.appendChild(mkEl("div", { className: "tree-group-lbl" }, "시뮬레이션 후보 없음"));
        } else {
          tree.appendChild(mkEl("div", { className: "tree-group-lbl" }, `시뮬레이션 대상 (실DB 상위 연결 ${cands.length}건)`));
          const candHost = mkEl("div", { className: "tree-group-items" });
          const initialCandCap = 8;
          let candExpanded = false;
          const renderCandList = () => {
            clearEl(candHost);
            const visibleCands = candExpanded || cands.length <= initialCandCap ? cands : cands.slice(0, initialCandCap);
            visibleCands.forEach((c) => {
              const nm = String(c.name || shortRefName(c.id));
              const displayNm = /^ME-MngEnv|^scope-[0-9a-f]{10,}|^[0-9a-f]{8}-[0-9a-f]{4}-/i.test(nm) ? hShortSub(nm) : nm;
              const isSel = c.id === payload.target_id || nm === targetName;
              const btn = mkEl("button", {
                type: "button",
                className: `tree-node-btn${isSel ? " is-active" : ""}`,
                "aria-pressed": String(isSel),
                "data-ut-tip": `${nm} · ${hResourceType(c.resource_type || "Resource")} · 연결 차수 ${c.degree ?? 0}`,
                "data-blast-target-id": String(c.id || ""),
                "data-gnode-name": displayNm,
                "data-gnode-type": hResourceType(c.resource_type || "Resource"),
                "data-gnode-status": `연결 차수 ${c.degree ?? 0}`,
                "data-gnode-lineage": `${displayNm} 중심 1~3단계 탐색`,
                "data-gnode-note": `${displayNm} (${hResourceType(c.resource_type || "Resource")}) · 실측 연결 차수 ${c.degree ?? 0}`
              });
              btn.appendChild(mkEl("span", null, truncateAsciiEllipsis(displayNm, 22)));
              btn.appendChild(mkEl("span", { className: "cs-dot", style: "background:var(--sig-sre)" }));
              btn.addEventListener("click", async (e) => {
                e.stopPropagation();
                if (!isGovernanceLiveMode()) return;
                const tid = btn.getAttribute("data-blast-target-id");
                if (tid && activeGovernancePanelId() === "blast-radius") selSetItem(tid);
                tree.querySelectorAll("[data-blast-target-id]").forEach((b) => {
                  const on = b === btn;
                  b.classList.toggle("is-active", on);
                  b.setAttribute("aria-pressed", String(on));
                });
                if (!tid) return;
                const seq = ++blastTargetSeq;
                const resp = await govFetchAbortable("blast:target", `/api/v4/governance/blast-radius?target=${encodeURIComponent(tid)}&hop=3`);
                if (seq !== blastTargetSeq || resp?.aborted || !isGovernanceLiveMode()) return;
                if (resp && resp.ok && resp.data && resp.data.data) {
                  hydrateLiveBlastRadius(resp.data.data);
                }
              });
              candHost.appendChild(btn);
            });
            if (cands.length > initialCandCap) {
              const moreBtn = mkEl("button", {
                type: "button",
                className: "tree-node-btn",
                style: "justify-content:center;color:var(--cs-text-soft);font-size:12px"
              }, candExpanded ? "접기" : `+${cands.length - initialCandCap}건 더보기`);
              moreBtn.addEventListener("click", () => {
                candExpanded = !candExpanded;
                renderCandList();
              });
              candHost.appendChild(moreBtn);
            }
          };
          renderCandList();
          tree.appendChild(candHost);
        }
      }

      const affected = Array.isArray(payload.affected_resources) ? payload.affected_resources : [];
      const svg = panel.querySelector("svg.graph-canvas-svg");
      if (svg) {
        clearEl(svg);
        svg.setAttribute("viewBox", "0 0 760 340");
        svg.setAttribute("preserveAspectRatio", "xMidYMid meet");
        svg.appendChild(mkSvgEl("circle", { cx: "380", cy: "170", r: "148", fill: "var(--cs-shade)", "fill-opacity": "0.24", stroke: "var(--cs-hairline)", "stroke-dasharray": "5 4", "data-hop-ring": "2" }));
        svg.appendChild(mkSvgEl("circle", { cx: "380", cy: "170", r: "92", fill: "var(--sig-sre)", "fill-opacity": "0.045", stroke: "var(--sig-sre)", "stroke-opacity": "0.55", "stroke-dasharray": "4 3", "data-hop-ring": "1" }));
        svg.appendChild(mkSvgEl("text", { x: "380", y: "34", "text-anchor": "middle", "font-size": "12", fill: "var(--cs-text-soft)", "data-hop-ring": "2" }, `○ 2단계 간접 영향 (${h2.toLocaleString("ko-KR")}개)`));
        svg.appendChild(mkSvgEl("text", { x: "380", y: "90", "text-anchor": "middle", "font-size": "12", "font-weight": "600", fill: "var(--sig-sre-text)", "data-hop-ring": "1" }, `● 1단계 직접 영향 (${h1.toLocaleString("ko-KR")}개)`));

        const hop1List = affected.filter((a) => Number(a.hop || 1) === 1).slice(0, 2);
        const hop2List = affected.filter((a) => Number(a.hop || 1) >= 2).slice(0, 2);
        const slotDefs = [
          { aff: hop1List[0], hop: 1, x: 86, y: 92, lx: 210, ly: 118, stroke: "var(--sig-sre)", dash: null },
          { aff: hop1List[1], hop: 1, x: 510, y: 92, lx: 550, ly: 118, stroke: "var(--sig-sre)", dash: null },
          { aff: hop2List[0], hop: 2, x: 86, y: 206, lx: 210, ly: 232, stroke: "var(--sig-auto)", dash: "4 3" },
          { aff: hop2List[1], hop: 2, x: 510, y: 206, lx: 550, ly: 232, stroke: "var(--sig-auto)", dash: "4 3" }
        ];
        slotDefs.forEach((sl) => {
          if (!sl.aff) return;
          const nm = String(sl.aff.display_name || sl.aff.name || shortRefName(sl.aff.id));
          const rt = String(sl.aff.resource_type || "Resource");
          const hp = Number(sl.aff.hop || sl.hop);
          const eg = mkSvgEl("g", { class: "svg-edge-group", "data-hop-ring": String(sl.hop), "data-edge-src": targetName, "data-edge-dst": `${nm} (${hp}-Hop)` });
          eg.appendChild(mkSvgEl("line", { x1: "380", y1: "170", x2: String(sl.lx), y2: String(sl.ly), stroke: sl.stroke, "stroke-width": "1.2", "stroke-opacity": "0.78", "stroke-dasharray": sl.dash }));
          svg.appendChild(eg);

          const ng = mkSvgEl("g", {
            class: "graph-node",
            tabindex: "0",
            role: "button",
            style: "cursor:pointer",
            "aria-label": `${nm} · ${hp}-Hop 파급`,
            "data-ut-tip": `${nm} · ${hResourceType(rt)} · ${hp}-Hop (${hLinkType(sl.aff.link_type || "linked")})`,
            "data-resource-id": String(sl.aff.id || nm),
            "data-hop-ring": String(sl.hop),
            "data-gnode-name": `${nm} (${hp}-Hop)`,
            "data-gnode-type": hResourceType(rt),
            "data-gnode-status": hLinkType(sl.aff.link_type || "linked"),
            "data-gnode-lineage": `${targetName} → ${nm}`,
            "data-gnode-note": `${hp}-Hop 파급 리소스(${hResourceType(rt)})로 '${hLinkType(sl.aff.link_type || "linked")}' 관계로 연결되어 있습니다.`
          });
          ng.appendChild(mkSvgEl("title", null, `${nm} · ${hResourceType(rt)} · ${hp}-Hop`));
          ng.appendChild(mkSvgEl("rect", { class: "node-hit-area", x: String(sl.x), y: String(sl.y), width: "164", height: "52", rx: "5", fill: "transparent", "pointer-events": "all" }));
          ng.appendChild(mkSvgEl("rect", { x: String(sl.x), y: String(sl.y), width: "164", height: "52", rx: "5", fill: "var(--cs-card)", stroke: "var(--cs-hairline)", "stroke-width": "1" }));
          ng.appendChild(mkSvgEl("image", { href: safeAssetPath(iconForResourceType(rt)), x: String(sl.x + 10), y: String(sl.y + 13), width: "26", height: "26" }));
          ng.appendChild(mkSvgEl("text", { x: String(sl.x + 42), y: String(sl.y + 25), "font-size": "12", "font-weight": "700", fill: "var(--cs-text)" }, truncateAsciiEllipsis(nm, 15)));
          ng.appendChild(mkSvgEl("text", { x: String(sl.x + 42), y: String(sl.y + 43), "font-size": "12", fill: sl.hop === 1 ? "var(--sig-sre-text)" : "var(--cs-text-soft)" }, truncateAsciiEllipsis(`${hp}-Hop · ${hLinkType(sl.aff.link_type || "linked")}`, 17)));
          ng.addEventListener("click", () => {
            svg.querySelectorAll("g.graph-node").forEach((el) => el.classList.toggle("is-selected", el === ng));
            const setF = (sel, v) => { const el = panel.querySelector(sel); if (el) el.textContent = String(v); };
            setF("[data-ginsp-name]", nm);
            setF("[data-ginsp-type]", `${hp}단계 파급 · ${hResourceType(rt)}`);
            setF("[data-ginsp-status]", hLinkType(sl.aff.link_type || "linked"));
            setF("[data-ginsp-lineage]", `${targetName} → ${nm}`);
            setF("[data-ginsp-note]", `'${targetName}' 변경 시 '${hLinkType(sl.aff.link_type || "linked")}' 관계를 통해 ${hp}단계 범위에서 영향을 받는 ${hResourceType(rt)} 리소스입니다.`);
            const affKey = `blast-aff:${sl.aff.id || nm}`;
            selSetItem(affKey);
            // 3-way sync: highlight matching row in bottom #tbl-blast-affected table (R067)
            const tblRow = document.querySelector(`#tbl-blast-affected tbody tr[data-blast-aff-item="${CSS.escape(affKey)}"]`);
            if (tblRow) {
              tblRow.closest("tbody")?.querySelectorAll("tr").forEach((r) => r.classList.toggle("is-selected", r === tblRow));
            }
            shimmerBorder(panel.querySelector("aside.wb-col-inspector .insp-card"), 900);
          });
          svg.appendChild(ng);
        });

        const cg = mkSvgEl("g", {
          class: "graph-node is-selected",
          tabindex: "0",
          role: "button",
          style: "cursor:pointer",
          "aria-label": `${targetName} · ${targetTypeKo}`,
          "data-ut-tip": `${targetName} · ${targetTypeKo} · ${rc} (1-Hop ${h1} · 2-Hop ${h2} · 3-Hop ${h3})`,
          "data-resource-id": String(payload.target_id || targetName),
          "data-gnode-name": targetName,
          "data-gnode-type": `변경 중심 대상 (${targetTypeKo})`,
          "data-gnode-status": `1-Hop ${h1} · 2-Hop ${h2} · 3-Hop ${h3} · ${rc}`,
          "data-gnode-lineage": `${targetName} 기준 1~3홉 실측`,
          "data-gnode-note": `${targetTypeKo} '${targetName}' 변경 시 1~3홉 파급 영향 분석 대상입니다.`
        });
        cg.appendChild(mkSvgEl("title", null, `${targetName} · ${targetTypeKo} (${rc})`));
        cg.appendChild(mkSvgEl("rect", { class: "node-hit-area", x: "296", y: "138", width: "168", height: "64", rx: "5", fill: "transparent", "pointer-events": "all" }));
        cg.appendChild(mkSvgEl("rect", { x: "296", y: "138", width: "168", height: "64", rx: "5", fill: "var(--cs-card)", stroke: "var(--sig-live)", "stroke-width": "1.5" }));
        cg.appendChild(mkSvgEl("circle", { cx: "452", cy: "150", r: "3.5", fill: "var(--sig-human)" }));
        cg.appendChild(mkSvgEl("image", { href: safeAssetPath(iconForResourceType(targetType)), x: "306", y: "154", width: "30", height: "30" }));
        cg.appendChild(mkSvgEl("text", { x: "344", y: "166", "font-size": "12.5", "font-weight": "700", fill: "var(--cs-text)" }, truncateAsciiEllipsis(targetName, 16)));
        cg.appendChild(mkSvgEl("text", { x: "344", y: "186", "font-size": "12", fill: "var(--sig-human-text)" }, `${rc} · 영향 ${total.toLocaleString("ko-KR")}건`));
        cg.addEventListener("click", (ev) => {
          ev.stopPropagation();
          svg.querySelectorAll("g.graph-node").forEach((el) => el.classList.toggle("is-selected", el === cg));
          if (activeGovernancePanelId() === "blast-radius" && payload.target_id) selSetItem(payload.target_id);
        });
        svg.appendChild(cg);
      }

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
        if (hopSub !== "all") chips.push({ label: `${hopSub}-Hop만`, onRemove: () => { const s = document.getElementById("blastAffHopFilter"); if (s) s.value = "all"; renderBlastAffectedRows(); } });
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
        const limit = window.__govBlastVisibleLimit || 20;
        const pageSlice = filtered.slice(0, limit);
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
            wrap.appendChild(mkEl("img", { src: safeAssetPath(iconForResourceType(rt)), width: "16", height: "16", alt: "" }));
            const nmSpan = mkEl("span");
            govHighlightInto(nmSpan, nm, qVal);
            wrap.appendChild(nmSpan);
            td1.appendChild(wrap);
            tr.appendChild(td1);
            const td2 = mkEl("td", { "data-sort-val": String(hp) });
            td2.appendChild(mkStatusInline(tone, `${hp}-Hop`));
            tr.appendChild(td2);
            tr.appendChild(mkEl("td", { className: "cell-muted" }, ltKo));
            const td4 = mkEl("td");
            td4.appendChild(mkStatusInline("live", "검증됨"));
            tr.appendChild(td4);
            tr.appendChild(mkEl("td", { className: "cell-muted" }, `${rtKo} · ${ltKo}`));
            const openRowInspector = () => {
              tbody.querySelectorAll("tr").forEach((r) => r.classList.toggle("is-selected", r === tr));
              // 3-way sync: highlight matching SVG node when clicking bottom affected row (R067)
              const matchSvg = panel.querySelector(`svg.graph-canvas-svg g.graph-node[data-resource-id="${CSS.escape(String(aff.id || nm))}"]`);
              if (matchSvg) {
                panel.querySelectorAll("svg.graph-canvas-svg g.graph-node").forEach((el) => el.classList.toggle("is-selected", el === matchSvg));
              }
              const setF = (sel, v) => { const el = panel.querySelector(sel); if (el) el.textContent = String(v); };
              setF("[data-ginsp-name]", nm);
              setF("[data-ginsp-type]", `${hp}-Hop 파급 · ${rtKo}`);
              setF("[data-ginsp-status]", ltKo);
              setF("[data-ginsp-lineage]", `${targetName} → ${nm}`);
              setF("[data-ginsp-note]", `'${targetName}' 변경 시 '${ltKo}' 관계를 통해 ${hp}-Hop 범위에서 영향을 받는 ${rtKo} 리소스입니다.`);
              const noteCard = panel.querySelector("[data-ginsp-note]")?.closest(".insp-card");
              renderInspectorTechDetails(noteCard, [
                ["원본 리소스 ID", aff.id || "—"],
                ["원본 리소스 유형", rt],
                ["원본 관계 키", aff.link_type || "linked"]
              ], "blastTechDetails");
              if (activeGovernancePanelId() === "blast-radius") selSetItem(affKey);
              const inspTrigger = panel.querySelector("[data-float-open-inspector]");
              if (inspTrigger && !document.querySelector('[data-panel-id="blast-radius"] [data-float-inspector="panel"].is-float-open')) {
                inspTrigger.click();
              }
              shimmerBorder(panel.querySelector("aside.wb-col-inspector .insp-card"), 900);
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
        if (pager) {
          clearEl(pager);
          if (filtered.length > pageSlice.length) {
            pager.appendChild(mkEl("span", null, `표시 ${pageSlice.length} / 실측 전체 ${filtered.length}개 리소스`));
            const moreBtn = mkEl("button", { type: "button", className: "cs-btn cs-btn-sm" }, `+20개 더 보기 (남은 ${filtered.length - pageSlice.length}개)`);
            moreBtn.addEventListener("click", () => {
              window.__govBlastVisibleLimit = (window.__govBlastVisibleLimit || 20) + 20;
              renderBlastAffectedRows();
            });
            pager.appendChild(moreBtn);
            pager.hidden = false;
          } else {
            pager.hidden = true;
          }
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
            `[고영향 변경 검토] ${window.__govBlastTargetName || "대상"} · ${curHop}-Hop 파급 ${govFormatNumber(inHopCnt)}건 사전 승인 및 롤백 점검`,
            { target: window.__govBlastTargetName || "", hop: curHop, affected_count: inHopCnt },
            ev.currentTarget
          );
        });
        document.getElementById("blastScratchpadBtn")?.addEventListener("click", (ev) => {
          const allAff = Array.isArray(window.__govBlastAffectedAll) ? window.__govBlastAffectedAll : [];
          const curHop = Number(panel.getAttribute("data-active-hop") || 1);
          const inHop = allAff.filter((a) => Number(a.hop || 1) <= curHop);
          const md = [
            `- 시뮬레이션 대상: ${window.__govBlastTargetName || "미선택"}`,
            `- 선택 반경: ${curHop}-Hop (표시 ${govFormatNumber(inHop.length)}건 / 전체 ${govFormatNumber(allAff.length)}건)`,
            `- 상태 배지: ${document.getElementById("blastToolbarBadge")?.textContent || "-"}`,
            ...inHop.slice(0, 12).map((a) => `  - [${a.hop || 1}-Hop] ${a.display_name || a.name || a.id} (${hLinkType(a.link_type || "linked")})`)
          ].join("\n");
          govAppendScratchpad(`변경 영향 분석 · ${window.__govBlastTargetName || "대상"}`, md, ev.currentTarget);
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
          message: `${rc} 등급 · 1~3홉 연결 리소스 ${total.toLocaleString("ko-KR")}건 감지 (담당자 승인 및 7대 안전장치 필수)`,
          href: selBuildUrl("blast-radius", payload.target_id || targetName)
        });
      }

      const setField = (sel, val) => { const el = panel.querySelector(sel); if (el) el.textContent = String(val); };
      const blastAnalyzedAt = hTimestamp(payload.evaluated_at || payload.updated_at || Date.now());
      const blastFoot = document.getElementById("blastCanvasFoot");
      if (blastFoot) {
        blastFoot.textContent = `7대 안전장치 적용 · 분석 기준 시각: ${blastAnalyzedAt}`;
      }
      setField("[data-ginsp-name]", targetName);
      setField("[data-ginsp-type]", `${rc} · ${targetTypeKo}`);
      setField("[data-ginsp-lineage]", `총 ${total.toLocaleString("ko-KR")}개 연결 리소스 실측`);
      setField("[data-ginsp-note]", `${targetName}(${targetTypeKo}) 변경 전 7대 안전장치(중지 조건·검증된 롤백·영향 반경·드라이런·잠금·멱등키·2단계 감사)와 담당자 승인 대기열 검증이 필수입니다.`);
      const blastNoteCard = panel.querySelector("[data-ginsp-note]")?.closest(".insp-card");
      renderInspectorTechDetails(blastNoteCard, [
        ["원본 대상 ID", payload.target_id || targetName],
        ["원본 리소스 유형", targetType],
        ["위험 등급", rc]
      ], "blastTechDetails");
      const archLink = panel.querySelector('a[href*="/governance/architecture"]');
      if (archLink && payload.target_id) archLink.setAttribute("href", selBuildUrl("architecture", payload.target_id));
      const hilLink = panel.querySelector('a[href="/operations/hil-queue"] span');
      if (hilLink) hilLink.textContent = "관련 승인 대기열 보기";
      applyBlastHopSelection(activeHop);
    }

    function hydrateLivePromotionGates(payload) {
      if (!isGovernanceLiveMode() || !payload) return;
      const rows = Array.isArray(payload.rows) ? payload.rows : [];
      const readyCnt = Number(payload.ready_count ?? rows.filter((r) => r.ready).length);
      const blockedCnt = Number(payload.blocked_count ?? Math.max(0, rows.length - readyCnt));
      const escCnt = rows.reduce((acc, r) => acc + Number(r.policy_escapes || 0), 0);
      const recallCnt = typeof payload.recall_count === "number" ? payload.recall_count : null;

      setPanelStatPillMeta(
        "promotion-gates", 0,
        rows.length ? `${readyCnt} / ${rows.length}` : "0 / 0",
        "도메인: governance · PostgreSQL promotion-gate.list 실측",
        `항목|승격 준비 완료;현재 값|${readyCnt} / ${rows.length};관찰 윈도우|${payload.window_days || 14}일`,
        "모의 검증(Shadow) 4대 증거 요건을 모두 충족한 실측 ActionType 수입니다."
      );
      setPanelStatPillMeta(
        "promotion-gates", 1,
        `${blockedCnt}건`,
        "도메인: governance · 요건 미충족 Shadow 유지",
        `항목|차단된 게이트;현재 값|${blockedCnt}건;전체 대상|${rows.length}건`,
        "표본·관찰 일수·검토 판정 등 4대 증거가 미충족되어 모의 검증(Shadow)에 유지된 실측 항목 수입니다."
      );
      setPanelStatPillMeta(
        "promotion-gates", 2,
        `${escCnt}건`,
        "도메인: governance · 정책 위반 불변식 실측",
        `항목|정책 위반;현재 값|${escCnt}건;허용치|0건`,
        "전체 승격 심사 대상에서 관측된 정책 위반(policy_escapes) 합계입니다."
      );
      setPanelStatPillMeta(
        "promotion-gates", 3,
        recallCnt != null ? `${recallCnt}건` : "미측정",
        "도메인: governance · 즉시 회수(Recall) 우선 규칙",
        `항목|즉시 회수(Recall);현재 값|${recallCnt != null ? `${recallCnt}건` : "미측정"};규칙|Override보다 Recall 우선`,
        recallCnt != null ? "현재 활성 상태인 즉시 회수(Recall) 강등 건수입니다." : "즉시 회수(Recall) 전용 집계 필드가 없어 0으로 대체하지 않고 미측정으로 표시합니다."
      );

      const allFilterBtn = document.querySelector('[data-promo-filter="all"]');
      if (allFilterBtn) allFilterBtn.textContent = `전체 (${rows.length})`;
      const listEl = document.getElementById("govPromoList");
      if (listEl) {
        Object.keys(PROMOS).forEach((k) => { delete PROMOS[k]; });
        const winDays = Number(payload.window_days || 14);
        const normalizedRows = rows.map((row, idx) => {
          const pid = String(row.action_type_name || `gate-${idx}`);
          const pidKo = hPromoTitle(hAction(pid));
          const ready = Boolean(row.ready);
          const stateKey = ready ? "ready" : "blocked";
          const badgeText = ready ? "승격 가능" : "조건 미달";
          const tone = ready ? "live" : "sre";
          const gaps = Array.isArray(row.gaps) ? row.gaps : [];
          const gapsKo = gaps.map((g) => hGap(g));
          const samplesRaw = row.sample_count;
          const daysRaw = row.shadow_days_elapsed;
          const samples = (typeof samplesRaw === "number" && Number.isFinite(samplesRaw)) ? samplesRaw : null;
          const daysNum = (typeof daysRaw === "number" && Number.isFinite(daysRaw)) ? daysRaw : null;
          const days = daysNum == null ? "미측정" : (daysNum === 0 ? "0" : daysNum.toFixed(1));
          const pctProg = daysNum == null ? 0 : Math.min(100, Math.round((daysNum / Math.max(1, winDays)) * 100));
          const accRaw = row.accuracy;
          const acc = (typeof accRaw === "number" && Number.isFinite(accRaw)) ? Math.round(accRaw * 100) : null;
          const esc = (typeof row.policy_escapes === "number" && Number.isFinite(row.policy_escapes)) ? row.policy_escapes : null;
          const isUnmeasuredRow = (daysNum == null && samples == null) || (daysNum === 0 && (samples == null || samples === 0));
          const progLabel = (daysNum == null && samples == null)
            ? `관찰 미측정 · 최소 ${winDays}일`
            : ((daysNum === 0 && (!samples || samples === 0))
              ? `관찰 시작 전 · 최소 ${winDays}일`
              : `관찰 ${days}/${winDays}일 · 검토 ${samples == null ? "미측정" : `${samples}건`}`);
          const accLabel = (samples == null || samples === 0 || acc == null) ? "동의율 미측정" : `동의율 ${acc}%`;
          const escLabel = esc == null ? "미측정" : `${esc}건 · ${esc === 0 ? "통과" : "차단"}`;
          PROMOS[pid] = {
            name: `${pidKo} · 4대 증거 체크리스트`,
            badge: badgeText,
            tone,
            checks: [
              ["1. 정책 위반 0건 (불변 규칙)", escLabel, esc == null ? "neutral" : (esc === 0 ? "live" : "sec")],
              ["2. 운영자 동의율 · 리뷰 표본", `${accLabel} (${samples == null ? "미측정" : `${samples}건`})`, (samples || 0) >= 20 ? "live" : "sre"],
              ["3. 관찰 전용 기간", daysNum == null ? `미측정 / 최소 ${winDays}일` : `${days}일 / 최소 ${winDays}일`, (daysNum || 0) >= 7 ? "live" : "sre"],
              ["4. 미충족 사유", gapsKo.length ? gapsKo.slice(0, 2).join(", ") : "없음 · 승격 가능", gapsKo.length ? "sre" : "live"]
            ],
            recallNote: ready
              ? "4대 요건을 모두 충족해 승격 검토 PR을 제출할 수 있습니다. 이상 징후 시 즉시 회수가 최우선 작동합니다."
              : `미충족 조건(${gapsKo.join(", ") || "관찰 표본 부족"})으로 관찰 전용 상태에 안전하게 유지됩니다.`,
            techRows: [
              ["조치 유형 키", pid],
              ["원본 미충족 사유", gaps.join(" | ") || "없음"]
            ]
          };
          return { pid, pidKo, ready, stateKey, badgeText, tone, gapsKo, samples: samples || 0, samplesRaw: samples, days, daysRaw: daysNum, progLabel, accLabel, pctProg, acc, esc: esc || 0, isUnmeasuredRow };
        });

        const verdictBar = document.getElementById("govPromoVerdictBar");
        if (verdictBar) {
          clearEl(verdictBar);
          const syncTs = hTimestamp(payload.updated_at || Date.now());
          if (!rows.length) {
            verdictBar.hidden = true;
          } else if (readyCnt > 0) {
            verdictBar.appendChild(mkStatusInline("live", `✓ 승격 가능 ${readyCnt}건 · 정책 위반 ${escCnt}건: 검토 PR 제출 가능`));
            verdictBar.appendChild(mkEl("span", { className: "cell-muted", style: "font-size:12px" }, `기준 ${syncTs}`));
            verdictBar.hidden = false;
          } else {
            verdictBar.appendChild(mkStatusInline("sre", `◐ 전체 ${rows.length}건 관찰 기간·표본 미달로 안전하게 관찰 전용 유지 중 · 정책 위반 ${escCnt}건`));
            const rightAct = mkEl("span", { style: "display:inline-flex;align-items:center;gap:8px;flex-wrap:wrap" });
            rightAct.appendChild(mkEl("span", { className: "cell-muted", style: "font-size:12px" }, `기준 ${syncTs}`));
            rightAct.appendChild(mkEl("a", { className: "cs-btn cs-btn-sm", href: "/operations/hil-queue" }, "승인 큐에서 표본 검토 →"));
            verdictBar.appendChild(rightAct);
            verdictBar.hidden = false;
          }
        }
        window.__govPromoLimit = 12;
        const renderPromoRows = () => {
          clearEl(listEl);
          const activeFilterBtn = document.querySelector('[data-promo-filter].is-active');
          const fState = activeFilterBtn?.getAttribute("data-promo-filter") || "all";
          const qVal = (document.getElementById("govPromoSearch")?.value || "").trim().toLowerCase();
          {
            const pChips = [];
            if (fState !== "all") pChips.push({ label: `상태: ${fState}`, onRemove: () => { document.querySelector('[data-promo-filter="all"]')?.click(); } });
            if (qVal) pChips.push({ label: `검색: ${qVal}`, onRemove: () => { const i = document.getElementById("govPromoSearch"); if (i) i.value = ""; window.__govPromoLimit = 12; renderPromoRows(); } });
            renderActiveFilterBar("govPromoActiveFilters", pChips, () => {
              const i = document.getElementById("govPromoSearch"); if (i) i.value = "";
              window.__govPromoLimit = 12;
              document.querySelector('[data-promo-filter="all"]')?.click();
            });
          }
          const filtered = normalizedRows.filter((r) => {
            if (fState !== "all" && r.stateKey !== fState) return false;
            if (qVal && !`${r.pidKo} ${r.pid} ${r.gapsKo.join(" ")}`.toLowerCase().includes(qVal)) return false;
            return true;
          });
          const metaEl = document.getElementById("govPromoResultMeta");
          if (metaEl) {
            clearEl(metaEl);
            metaEl.appendChild(mkStatusInline(filtered.length ? "live" : "neutral", `표시 ${Math.min(filtered.length, window.__govPromoLimit)} / 실측 전체 ${rows.length}건`));
          }
          if (!filtered.length) {
            window.fdaiAnnounce?.(rows.length ? "조건에 일치하는 승격 심사 대상이 없습니다." : "수집된 승격 심사 대상이 없습니다.");
            const emptyBox = mkEl("div", { className: "cs-empty-state fdai-empty-elegant" });
            emptyBox.appendChild(mkEl("div", { className: "cs-empty-state-title" }, rows.length ? "조건에 일치하는 승격 심사 대상이 없습니다" : "수집된 승격 심사 대상이 없습니다"));
            emptyBox.appendChild(mkEl("p", { className: "cs-empty-state-desc" }, rows.length
              ? "상태 필터나 검색어를 초기화하면 전체 관찰 대상 목록을 다시 볼 수 있습니다."
              : "새로운 자동화 규칙이 관찰 전용(Shadow)으로 등록되면 14일 관찰·표본 집계가 이곳에 표시됩니다."));
            const actBar = mkEl("div", { className: "cs-empty-state-actions" });
            if (rows.length) {
              const resetBtn = mkEl("button", { type: "button", className: "cs-btn cs-btn-sm cs-btn-accent" }, "필터 초기화");
              resetBtn.addEventListener("click", () => {
                const i = document.getElementById("govPromoSearch"); if (i) i.value = "";
                window.__govPromoLimit = 12;
                if (window.FdaiUrlState && activeGovernancePanelId() === "promotion-gates") {
                  window.FdaiUrlState.set({ q: null, state: null });
                }
                window.fdaiAnnounce?.("승격 심사 필터가 초기화되었습니다.");
                document.querySelector('[data-promo-filter="all"]')?.click();
              });
              actBar.appendChild(resetBtn);
            } else {
              const ruleJump = mkEl("button", { type: "button", className: "cs-btn cs-btn-sm cs-btn-accent", "data-jump-panel": "rules" }, "규칙 관리로 이동 →");
              const retryBtn = mkEl("button", { type: "button", className: "cs-btn cs-btn-sm" }, "다시 조회");
              retryBtn.addEventListener("click", () => probeGovernanceApi("promotion-gates", true));
              actBar.appendChild(ruleJump);
              actBar.appendChild(retryBtn);
            }
            emptyBox.appendChild(actBar);
            listEl.appendChild(emptyBox);
            const pager = document.getElementById("govPromoPager");
            if (pager) pager.hidden = true;
            if (!rows.length) {
              const n = document.getElementById("promoDetailName");
              if (n) n.textContent = "선택된 승격 심사 대상 없음";
              setBadgeEl(document.getElementById("promoDetailBadge"), "neutral", "데이터 없음", true);
              clearEl(document.getElementById("promoChecklist"));
            }
            return;
          }
          const slice = filtered.slice(0, window.__govPromoLimit);
          const frag = document.createDocumentFragment();
          slice.forEach((r, idx) => {
            const btn = mkEl("button", {
              type: "button",
              className: `gov-promo-row${idx === 0 ? " is-active" : ""}`,
              "data-fdai-nav-row": "1",
              "data-promo-id": r.pid,
              "data-promo-state": r.stateKey
            });
            const col1 = mkEl("span", { className: "gov-res-cell", style: "min-width:0" });
            col1.appendChild(mkEl("img", { src: safeAssetPath(iconForResourceType(r.pid)), width: "16", height: "16", alt: "" }));
            col1.appendChild(mkEl("strong", { style: "overflow:hidden;text-overflow:ellipsis;white-space:nowrap" }, r.pidKo));
            btn.appendChild(col1);

            const prog = mkEl("span", {
              className: "gov-promo-prog",
              "data-ut-tip": `관찰 ${r.days}일 / 최소 ${winDays}일 · 검토 표본 ${r.samples}건 · 정책 위반 ${r.esc}건`
            });
            prog.appendChild(mkEl("span", null, r.progLabel));
            const isUnmeasuredProg = r.pctProg === 0 && r.samples === 0;
            const pbar = mkEl("span", { className: `gov-promo-prog-bar${isUnmeasuredProg ? " cs-track-unmeasured" : ""}` });
            pbar.appendChild(mkEl("span", { className: "gov-promo-prog-fill", style: `width:${r.pctProg}%` }));
            prog.appendChild(pbar);
            btn.appendChild(prog);

            btn.appendChild(mkEl("span", { className: "cell-muted", style: "font-size:12px;overflow:hidden;text-overflow:ellipsis;white-space:nowrap" }, r.gapsKo.length ? r.gapsKo[0] : `${r.accLabel} · 위반 0건`));
            btn.appendChild(mkStatusInline(r.tone, `${r.ready ? "✓ " : "◐ "}${r.badgeText}`));
            frag.appendChild(btn);
          });
          listEl.appendChild(frag);
          renderPromoDetail(slice[0].pid);

          const pager = document.getElementById("govPromoPager");
          if (pager) {
            clearEl(pager);
            if (filtered.length > slice.length) {
              pager.appendChild(mkEl("span", null, `표시 ${slice.length} / ${filtered.length}개 승격 후보`));
              const moreBtn = mkEl("button", { type: "button", className: "cs-btn cs-btn-sm" }, `+20건 더 보기 (남은 ${filtered.length - slice.length}건)`);
              moreBtn.addEventListener("click", () => {
                window.__govPromoLimit += 20;
                renderPromoRows();
              });
              pager.appendChild(moreBtn);
              pager.hidden = false;
            } else {
              pager.hidden = true;
            }
          }
        };
        window.__govRenderPromoRows = renderPromoRows;
        const promoWb = document.getElementById("govPromotionWorkbench");
        if (promoWb && !promoWb.dataset.promoSearchWired) {
          promoWb.dataset.promoSearchWired = "1";
          document.getElementById("govPromoSearch")?.addEventListener("input", govDebounce(() => {
            window.__govPromoLimit = 12;
            const qv = (document.getElementById("govPromoSearch")?.value || "").trim();
            if (!applyingGovernanceUrlState && window.FdaiUrlState && activeGovernancePanelId() === "promotion-gates") {
              window.FdaiUrlState.set({ q: qv || null });
            }
            if (window.__govRenderPromoRows) window.__govRenderPromoRows();
          }, 220));
          document.getElementById("govPromoResetBtn")?.addEventListener("click", () => {
            const inp = document.getElementById("govPromoSearch");
            if (inp) inp.value = "";
            const allBtn = document.querySelector('#govPromotionWorkbench [data-promo-filter="all"]');
            if (allBtn) allBtn.click();
            if (window.FdaiUrlState && activeGovernancePanelId() === "promotion-gates") {
              window.FdaiUrlState.set({ q: null, gate_state: null }, { push: true });
            }
            if (window.__govRenderPromoRows) window.__govRenderPromoRows();
          });
          document.getElementById("promoExportJsonlBtn")?.addEventListener("click", (ev) => {
            const recs = Object.keys(PROMOS || {}).map((k) => {
              const p = PROMOS[k] || {};
              return {
                candidate_id: k,
                name: p.name || k,
                state: p.state || "",
                badge: p.badge || "",
                recall_note: p.recallNote || ""
              };
            });
            govExportJsonlSafe(recs, "governance-promotion-gates.jsonl", ev.currentTarget);
          });
          document.getElementById("promoCopyMdBtn")?.addEventListener("click", (ev) => {
            const title = document.getElementById("promoDetailName")?.textContent || "승격 심사";
            const status = document.getElementById("promoDetailBadge")?.textContent || "-";
            const checks = Array.from(document.querySelectorAll("#promoChecklist li")).map((li) => `- ${(li.textContent || "").trim()}`);
            const recallNote = document.getElementById("promoRecallNote")?.textContent || "";
            const md = [`## ${title}`, `- 상태: ${status}`, ...checks, recallNote ? `- 회수 정책: ${recallNote}` : ""].filter(Boolean).join("\n");
            govCopyMarkdownSafe(md, "게이트 심사 마크다운 요약", ev.currentTarget);
          });
          document.getElementById("promoCopySummaryBtn")?.addEventListener("click", (ev) => {
            const activeCard = document.querySelector("#govPromoList .is-active");
            const activeId = activeCard?.getAttribute("data-promo-id") || "";
            const checks = Array.from(document.querySelectorAll("#promoChecklist li")).map((li) => (li.textContent || "").trim());
            govCopyJsonSafe({
              candidate_id: activeId,
              title: document.getElementById("promoDetailName")?.textContent || "",
              status: document.getElementById("promoDetailBadge")?.textContent || "",
              checklist: checks,
              recall_policy: document.getElementById("promoRecallNote")?.textContent || ""
            }, "게이트 심사 요약 JSON", ev.currentTarget);
          });
          document.getElementById("promoChecklistBtn")?.addEventListener("click", (ev) => {
            const title = document.getElementById("promoDetailName")?.textContent || "승격 심사 보류 항목";
            const status = document.getElementById("promoDetailBadge")?.textContent || "-";
            govAddChecklistItem(
              `[승격 심사 보류 점검] ${title} (${status})`,
              { status },
              ev.currentTarget
            );
          });
          promoWb.addEventListener("click", (ev) => {
            if (ev.target instanceof Element && ev.target.closest("[data-promo-filter]")) {
              window.setTimeout(() => { window.__govPromoLimit = 20; if (window.__govRenderPromoRows) window.__govRenderPromoRows(); }, 0);
            }
          });
        }
        renderPromoRows();
      }

      const histEl = document.getElementById("promoAuditHistory");
      if (histEl) {
        clearEl(histEl);
        const hist = Array.isArray(payload.audit_history) ? payload.audit_history : [];
        if (hist.length > 0) {
          hist.forEach((h) => {
            const li = mkEl("li", { className: "gov-timeline-item" });
            const kstTime = (h.created_at ? hTimestamp(h.created_at) : "") || h.time || "—";
            li.appendChild(mkEl("strong", null, `${kstTime} · ${hAction(h.target || h.action_kind || "promotion")}`));
            li.appendChild(mkEl("span", { className: "cell-muted" }, `${hAction(h.action_kind || "audit")} · ${hActor(h.actor || "system")}${h.detail ? ` · ${h.detail}` : ""}`));
            histEl.appendChild(li);
          });
        } else {
          const li = mkEl("li", { className: "gov-timeline-item" });
          li.appendChild(mkEl("strong", null, "기록된 승격 · 강등 감사 이력 없음"));
          li.appendChild(mkEl("span", { className: "cell-muted" }, "PostgreSQL audit_log에 승격/회수/강등 이벤트가 기록되면 여기에 표시됩니다."));
          histEl.appendChild(li);
        }
      }
    }

    function hydrateLiveWorkflows(payload) {
      if (!isGovernanceLiveMode() || !payload) return;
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
          `mode: ${wfMode} # PostgreSQL workflow_definition 실DB 로드`,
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
      if (!isGovernanceLiveMode() || !payload) return;
      const ck = payload.cloud_knowledge || {};
      const ps = payload.provider_states || {};
      const docCnt = typeof ck.catalog_documents === "number" ? ck.catalog_documents : null;
      const fwCnt = typeof ck.framework_projection_count === "number" ? ck.framework_projection_count : null;
      const chunkCnt = typeof ck.knowledge_chunks === "number" ? ck.knowledge_chunks : null;
      const connectedCnt = ["documents", "github", "gitlab", "azure_devops"].filter((k) => ps[k] === "measured").length;
      const ghSources = Array.isArray(payload.github_sources?.sources) ? payload.github_sources.sources : [];
      const ghCount = Number(payload.github_sources?.source_count || ghSources.length || 0);

      // 1. Knowledge overview stat pills (aligned with exact pill labels!)
      setPanelStatPillMeta(
        "knowledge", 0,
        `${connectedCnt} / 4`,
        "도메인: governance · PostgreSQL 실측 커넥터 상태",
        `항목|활성 지식 원본;현재 값|${connectedCnt} / 4;운영 문서|${ps.documents || "미확인"};GitHub|${ps.github || "not-connected"};GitLab|${ps.gitlab || "not-connected"};Azure DevOps|${ps.azure_devops || "not-connected"}`,
        "PostgreSQL 실측 기준 연결된 지식 원본 수입니다. 미연결 커넥터는 0으로 대체하지 않고 별도 표기합니다."
      );
      setPanelStatPillMeta(
        "knowledge", 1,
        docCnt != null ? `${Number(docCnt).toLocaleString("ko-KR")}건` : "미측정",
        "도메인: governance · catalog_search_generation_document 실측",
        `항목|색인된 카탈로그 문서;현재 값|${docCnt != null ? `${docCnt}건` : "미측정"};프레임워크 프로젝션|${fwCnt != null ? `${fwCnt}종` : "미측정"};청크|${chunkCnt != null && chunkCnt > 0 ? `${chunkCnt}개` : "미측정"}`,
        "PostgreSQL catalog_search_generation_document 테이블에서 실측된 색인 문서 수입니다."
      );
      setPanelStatPillMeta(
        "knowledge", 2,
        "미측정",
        "도메인: governance · 24h 인용 집계 미수집",
        "항목|24h 근거 인용;현재 값|미측정;규칙|미수집 시 0 대체 금지",
        "최근 24시간 답변 인용 횟수 메트릭이 현재 DB에 수집되지 않아 미측정으로 표시합니다."
      );
      setPanelStatPillMeta(
        "knowledge", 3,
        "미측정",
        "도메인: governance · 문서 신선도 경보 미수집",
        "항목|오래된 문서;현재 값|미측정;규칙|미수집 시 0 대체 금지",
        "90일 이상 미갱신 문서 경보 집계가 현재 DB에 수집되지 않아 미측정으로 표시합니다."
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
          docCard.classList.toggle("is-unconnected", ps.documents !== "measured");
          setSourceStatus(docCard, ps.documents === "measured" ? "live" : "neutral", docCnt != null ? `${docCnt}건 색인됨` : "미측정");
          const metaSpan = docCard.querySelector(".wb-item-meta span");
          if (metaSpan) {
            metaSpan.textContent = `프레임워크 기준 ${fwCnt ?? "—"}종 · 24h 인용 미측정`;
          }
        }
        const updateConnCard = (panelKey, stateVal, countVal) => {
          const card = kPanel.querySelector(`[data-jump-panel="${panelKey}"]`);
          if (!card) return;
          const connected = stateVal === "measured";
          const hasCount = typeof countVal === "number" && Number.isFinite(countVal);
          card.classList.toggle("is-unconnected", !connected);
          setSourceStatus(card, connected ? "live" : "auto", connected ? (hasCount ? `${countVal}개 저장소` : "연결됨 · 미측정") : "미연결 · 미측정");
          const metaSpan = card.querySelector(".wb-item-meta span");
          if (metaSpan) metaSpan.textContent = connected ? (hasCount ? `등록 저장소 ${countVal}건` : "등록 저장소 미측정") : "동기화 상태: 미측정 (0 대체 금지)";
        };
        updateConnCard("github", ps.github, typeof payload.github_sources?.source_count === "number" ? payload.github_sources.source_count : (ghSources.length ? ghCount : null));
        updateConnCard("gitlab", ps.gitlab, typeof payload.gitlab_sources?.source_count === "number" ? payload.gitlab_sources.source_count : null);
        updateConnCard("azure-devops", ps.azure_devops, typeof payload.azure_devops_sources?.source_count === "number" ? payload.azure_devops_sources.source_count : null);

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
              const titleTxt = hInlineMachineText(it.title || hRuleKey(it.rule_id) || "—");
              const rtypeKo = hResourceType(it.resource_type || "azure-resource");
              const kindKo = it.document_kind === "rule" ? "운영 문서" : (it.document_kind || "지식 문서");
              if (srcFilter !== "all" && !kindKo.includes(srcFilter)) return false;
              if (qVal && !`${titleTxt} ${rtypeKo} ${it.rule_id || ""} ${kindKo}`.toLowerCase().includes(qVal)) return false;
              return true;
            });
            if (filtered.length > 0) {
              const frag = document.createDocumentFragment();
              filtered.forEach((it) => {
                const titleTxt = hInlineMachineText(it.title || hRuleKey(it.rule_id) || "—");
                const rtypeKo = hResourceType(it.resource_type || "azure-resource");
                const ruleKo = it.rule_id ? hRuleKey(it.rule_id) : "";
                const kindKo = it.document_kind === "rule" ? "운영 문서" : (it.document_kind || "지식 문서");
                const itemKey = String(it.id || `knowledge:${it.rule_id || it.ordinal || titleTxt}`);
                const drawerMeta = `도메인: 거버넌스 · ${kindKo} · ${rtypeKo}`;
                const drawerFacts = `문서 유형|${kindKo};컬렉션|${it.collection_label || hCollection(it.collection)};대상 리소스|${rtypeKo};심각도|${hMode(it.severity || "medium")};색인 상태|실DB 색인됨`;
                const drawerBody = it.excerpt
                  ? `${titleTxt}\n\n${hInlineMachineText(it.excerpt).slice(0, 320)}`
                  : `'${titleTxt}'은 ${rtypeKo} 관련 ${kindKo}로 지식 검색 카탈로그에 색인되어 있습니다.`;
                const drawerTech = `문서 ID|${itemKey};규칙 키|${it.rule_id || "—"};원본 제목|${it.raw_title || it.title || "—"};원본 리소스 유형|${it.resource_type || "—"}`;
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
                tr.appendChild(mkEl("td", { className: "cell-muted" }, kindKo));
                const kTimeTd = mkEl("td", { className: "cell-mono" });
                if (typeof mkGovRelTime === "function" && (it.updated_at || it.indexed_at)) {
                  kTimeTd.appendChild(mkGovRelTime(it.updated_at || it.indexed_at));
                } else {
                  kTimeTd.textContent = "미측정";
                }
                tr.appendChild(kTimeTd);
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
                      meta: drawerMeta,
                      facts: drawerFacts,
                      body: drawerBody,
                      tech: drawerTech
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
            if (isGovernanceLiveMode()) renderKnowledgeRows();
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
        setPanelStatPillMeta("github", 0, "미연결", "도메인: governance · GitHub 소스 미등록", "항목|연결 상태;현재 값|미연결;원천|document_knowledge_source (0건)", "PostgreSQL document_knowledge_source에 등록된 GitHub 저장소가 없습니다.");
        setPanelStatPillMeta("github", 1, "—", "도메인: governance · 미수집 (0 대체 금지)", "항목|색인 파일;현재 값|— (미수집);규칙|미연결 시 0 대체 금지", "미연결 상태에서는 임의로 0으로 표기하지 않고 데이터 없음(—)으로 표시합니다.");
        setPanelStatPillMeta("github", 2, "—", "도메인: governance · 이력 없음", "항목|런북 인용;현재 값|— (이력 없음)", "GitHub 저장소 연동 후 런북 인용 이력이 기록됩니다.");
        setPanelStatPillMeta("github", 3, "조회 전용", "도메인: governance · 읽기 전용 토큰 정책", "항목|쓰기 권한;현재 값|차단 (조회 전용)", "외부 저장소 지식 커넥터는 읽기 전용으로만 동작합니다.");
        if (gPanel) {
          const listHead = gPanel.querySelector(".wb-list-head strong");
          if (listHead) listHead.textContent = "연결된 GitHub 저장소 (미연결)";
          const listBody = gPanel.querySelector(".wb-list-body");
          if (listBody) {
            clearEl(listBody);
            const card = mkEl("div", { className: "insp-card", style: "margin:8px" });
            card.appendChild(mkEl("div", { className: "insp-title" }, "GitHub 지식 소스 미연결"));
            card.appendChild(mkEl("p", { className: "insp-summary" }, "PostgreSQL document_knowledge_source 테이블에 등록된 GitHub 저장소가 없습니다. 설정 > 외부 연동에서 읽기 전용 GitHub App을 연결하면 런북과 기준선 동기화가 시작됩니다."));
            listBody.appendChild(card);
          }
          const dTitle = gPanel.querySelector("[data-wb-detail-title]");
          if (dTitle) dTitle.textContent = "GitHub 지식 소스 미연결 상태";
          const dSub = gPanel.querySelector("[data-wb-detail-sub]");
          if (dSub) dSub.textContent = "PostgreSQL 실DB 조회 기준 등록된 저장소 없음 · 0 대체 금지";
          setBadgeEl(gPanel.querySelector("[data-wb-detail-badge]"), "neutral", "미연결 (설정 필요)", true);
          const copyBtn = document.getElementById("githubCopyShaBtn");
          if (copyBtn) { copyBtn.setAttribute("data-copy-text", ""); copyBtn.hidden = true; }
          const dBody = gPanel.querySelector("[data-wb-detail-body]");
          if (dBody) dBody.textContent = "외부 GitHub 저장소가 아직 연결되지 않았습니다. 연결 완료 시 커밋 SHA와 README 다이제스트가 자동으로 검증·표시됩니다.";
          const tl = gPanel.querySelector(".gov-timeline-list");
          if (tl) {
            clearEl(tl);
            const li = mkEl("li", { className: "gov-timeline-item" });
            li.appendChild(mkEl("strong", null, "연결된 런북 파일 없음 (미연결)"));
            li.appendChild(mkEl("span", { className: "cell-muted" }, "설정 > 외부 연동에서 읽기 전용 저장소를 등록하세요."));
            tl.appendChild(li);
          }
          const digEl = document.getElementById("githubReadmeDigest");
          if (digEl) digEl.textContent = "미수집 (—)";
          const maskEl = document.getElementById("githubMaskingStatus");
          if (maskEl) maskEl.textContent = "미연결 (연동 시 적용)";
        }
      } else {
        setPanelStatPillMeta("github", 0, `${ghCount.toLocaleString("ko-KR")}개`, "도메인: governance · PostgreSQL 실측 GitHub 소스", `항목|동기화 저장소;현재 값|${ghCount}개`, "PostgreSQL document_knowledge_source에 등록된 GitHub 저장소 수입니다.");
        setPanelStatPillMeta("github", 1, "미측정", "도메인: governance · 파일 수 미집계", "항목|색인 파일;현재 값|미측정", "저장소별 색인 파일 수는 별도 집계 전까지 미측정으로 표시합니다.");
        setPanelStatPillMeta("github", 2, "미측정", "도메인: governance · 인용 수 미집계", "항목|24h 런북 인용;현재 값|미측정", "최근 24시간 런북 인용 횟수는 별도 집계 전까지 미측정으로 표시합니다.");
        setPanelStatPillMeta("github", 3, "조회 전용", "도메인: governance · 읽기 전용 토큰 정책", "항목|직접 쓰기 권한;현재 값|차단", "지식 커넥터는 읽기 전용으로만 동작합니다.");
        if (gPanel && ghSources.length > 0) {
          const listHead = gPanel.querySelector(".wb-list-head strong");
          if (listHead) listHead.textContent = `연결된 GitHub 저장소 (${ghSources.length})`;
          const listBody = gPanel.querySelector(".wb-list-body");
          if (listBody) {
            clearEl(listBody);
            ghSources.forEach((s, idx) => {
              const repoName = String(s.repository || s.source_id || `source-${idx}`);
              const sha = String(s.commit_sha || "");
              const digest = String(s.registry_digest || "미수집 (—)");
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
        setPanelStatPillMeta(pid, 0, connected ? "연결됨" : "미연결", `도메인: governance · PostgreSQL 실DB 확인`, `항목|연결 상태;현재 값|${connected ? "연결됨" : "미연결"}`, `${label} 연동 실측 상태입니다.`);
        setPanelStatPillMeta(pid, 1, connected ? `${cnt}개` : "—", `도메인: governance · ${connected ? "실측 등록 수" : "미수집 (0 대체 금지)"}`, `항목|연결 프로젝트;현재 값|${connected ? `${cnt}개` : "— (미수집)"}`, "미연결 시 0으로 대체하지 않고 데이터 없음(—)으로 표기합니다.");
        setPanelStatPillMeta(pid, 2, "—", "도메인: governance · 이력 미수집", "항목|최근 동기화;현재 값|— (이력 없음)", "동기화 완료 시 최초 관측 이력이 기록됩니다.");
        setPanelStatPillMeta(pid, 3, "조회 전용", "도메인: governance · 최소 권한 읽기 전용", "항목|권한 모델;현재 값|조회 전용", "읽기 전용 권한만 허용합니다.");
        const cardBadge = document.querySelector(`.panel-view[data-panel-id="${pid}"] section.surface-card .card-head .cs-badge`);
        setBadgeEl(cardBadge, connected ? "live" : "neutral", connected ? `연결됨 · ${cnt}개 프로젝트` : "미연결 · 데이터 없음 (미수집)", true);
      };
      updateExternalConnectorPanel("gitlab", "GitLab", ps.gitlab, payload.gitlab_sources);
      updateExternalConnectorPanel("azure-devops", "Azure DevOps", ps.azure_devops, payload.azure_devops_sources);
    }

    function hydrateLiveDocuments(payload) {
      if (!isGovernanceLiveMode() || !payload) return;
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
            extract: `블록/Markdown 증류 (${chunks}청크 · 인과 ${dist.causal_edge_count || 0}건)`,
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
          name: hInlineMachineText(d.title || hRuleKey(ruleRaw) || `document-${idx}`),
          version: `${kindKo} · ${hCategory(d.category)}`,
          collection: col,
          chunksCount: chunks,
          cites24h: null,
          scanLabel: "운영 원장 색인",
          status: "색인 완료",
          tone: "live",
          hash: d.content_hash ? `sha256:${String(d.content_hash).slice(0, 16)}` : "",
          extract: `카탈로그 문서 검색 색인 (${chunks}청크)`,
          onto: [hResourceType(rtypeRaw), ruleRaw ? hRuleKey(ruleRaw) : "운영 규칙"],
          rawOnto: [rtypeRaw, ruleRaw].filter(Boolean),
          chunks: [
            {
              loc: `${ruleRaw ? hRuleKey(ruleRaw) : "운영 규칙"} · ${hCategory(d.category)} (${hMode(d.severity || "medium")})`,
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
      setPanelStatPillMeta("documents", 0, `${totalDocs.toLocaleString("ko-KR")}건`, "도메인: governance · PostgreSQL 카탈로그 실측", `항목|보관 문서;현재 값|${totalDocs.toLocaleString("ko-KR")}건;사용자 문서|${Number(payload.user_documents_count || 0)}건`, "PostgreSQL 운영 문서 및 카탈로그 실측 합계입니다.");
      setPanelStatPillMeta("documents", 1, `${totalChunks.toLocaleString("ko-KR")}개`, "도메인: governance · 색인 청크 합계", `항목|근거 청크;현재 값|${totalChunks.toLocaleString("ko-KR")}개`, "실측 로드된 문서의 색인 청크 합계입니다.");
      setPanelStatPillMeta("documents", 2, activeEdges != null ? `${Number(activeEdges).toLocaleString("ko-KR")}건` : "미측정", "도메인: governance · 활성 문서 인과 증류", `항목|증류 인과 엣지;현재 값|${activeEdges != null ? `${activeEdges}건` : "미측정"};증류 엔티티|${activeEnts != null ? `${activeEnts}개` : "미측정"}`, "활성 운영 문서에서 증류된 온톨로지 인과 관계 수입니다(실행 권한 없음).");
      setPanelStatPillMeta("documents", 3, "미측정", "도메인: governance · 악성코드 격리 집계 미수집", "항목|격리된 파일;현재 값|미측정;규칙|미수집 시 0 대체 금지", "업로드 파일 ClamAV 격리 카운터는 별도 수집 전까지 미측정으로 표시합니다.");

      document.querySelectorAll("#govDocWorkbench [data-doc-col]").forEach((btn) => {
        const key = btn.getAttribute("data-doc-col") || "all";
        const cntEl = btn.querySelector(".gov-rail-count");
        if (cntEl && Object.prototype.hasOwnProperty.call(colCounts, key)) {
          cntEl.textContent = String(colCounts[key]);
        }
      });
      renderDocsTable();
    }

    /* ── 9c. Live Neutral / Not-Measured Engine & Sample Snapshot Restoration ── */
    function setNeutralStatPills(panelId, valLabel, metaLabel, bodyLabel) {
      const panel = document.querySelector(`.panel-view[data-panel-id="${panelId}"]`);
      if (!panel) return;
      const pills = panel.querySelectorAll(".stat-strip .stat-pill");
      pills.forEach((pill, idx) => {
        const k = pill.querySelector(".stat-pill-k")?.textContent || "항목";
        setPanelStatPillMeta(
          panelId,
          idx,
          valLabel,
          metaLabel,
          `항목|${k};상태|${valLabel};규칙|미수집 시 0 대체 금지`,
          bodyLabel
        );
      });
    }

