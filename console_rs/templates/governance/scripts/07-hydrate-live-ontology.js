    (function bindOntologyKgAutocomplete() {
      const kgInp = document.getElementById("fdaiOntologyKgSearch");
      if (!kgInp) return;
      const collectKgAcItems = (rawQ) => {
        const q = String(rawQ || "").trim().toLowerCase();
        const isLive = isGovernanceLiveMode();
        const sourceNodes = isLive && Array.isArray(liveOntologyGraphData?.nodes)
          ? liveOntologyGraphData.nodes
          : Array.from(document.querySelectorAll("#fdaiOntologyKgDatalist option")).map((o) => ({
            id: o.value,
            label: o.value,
            name: o.value,
            kind: "concept"
          }));
        const matched = sourceNodes.filter((n) => {
          const nid = String(n?.id || n?.name || "");
          const lbl = String(n?.label || n?.name || nid);
          const ko = typeof humanizeSchemaTypeKo === "function" ? humanizeSchemaTypeKo(lbl) : lbl;
          if (!q) return true;
          return `${nid} ${lbl} ${ko} ${n?.domain || ""} ${n?.kind || ""}`.toLowerCase().includes(q);
        }).slice(0, 20);
        const items = matched.map((n) => {
          const nid = String(n?.id || n?.name || "");
          const lbl = String(n?.label || n?.name || nid);
          const ko = typeof humanizeSchemaTypeKo === "function" ? humanizeSchemaTypeKo(lbl) : lbl;
          return {
            id: nid,
            name: lbl,
            rawType: String(n?.kind || "ontology"),
            typeLabel: ko !== lbl ? ko : String(n?.domain || "운영 개념"),
            resourceGroup: String(n?.domain || ""),
            subHint: nid !== lbl ? nid : "",
            icon: typeof iconForSchemaType === "function" ? safeAssetPath(iconForSchemaType(lbl)) : "/azure-icons/resource-graph.svg"
          };
        });
        return {
          heading: q ? `온톨로지 개념 검색 (${items.length}건)` : `온톨로지 개념 (${items.length}건)`,
          items,
          notMeasured: false,
          needsRemote: false
        };
      };
      const mountKgAc = () => {
        if (kgInp.dataset.csAcMountKind === "custom" || typeof window.fdaiMountResourceAutocomplete !== "function") return false;
        window.fdaiMountResourceAutocomplete({
          input: kgInp,
          emptyText: "일치하는 온톨로지 개념 노드가 없습니다.",
          fetchSync: (rawQ) => collectKgAcItems(rawQ),
          fetchItems: async (rawQ) => collectKgAcItems(rawQ),
          onSelect: (it) => {
            if (!it) return;
            kgInp.value = String(it.name || it.id || "");
            if (isGovernanceLiveMode() && liveOntologyGraphData) {
              liveKgSelectedId = String(it.id || it.name);
              liveKgFocusMode = "ego";
              renderLiveOntologyKnowledgeGraph(liveOntologyGraphData);
            } else {
              document.getElementById("fdaiOntologyKgFind")?.click();
            }
          }
        });
        return true;
      };
      if (!mountKgAc()) {
        document.addEventListener("DOMContentLoaded", () => mountKgAc(), { once: true });
        window.addEventListener("fdai:panelchange", () => mountKgAc());
        kgInp.addEventListener("focus", () => {
          if (mountKgAc()) kgInp.dispatchEvent(new Event("focus"));
        }, { once: true });
      }
    })();

    function hydrateLiveOntology(payload) {
      if (!isGovernanceLiveMode() || !payload) return;
      const totalRes = payload.total_count ?? payload.total;
      const linkCnt = payload.link_count;
      const otCnt = payload.object_type_count;
      liveOntologyTotalRes = typeof totalRes === "number" ? totalRes : null;
      liveOntologyLinkCnt = typeof linkCnt === "number" ? linkCnt : null;
      const items = Array.isArray(payload.items) ? payload.items : (Array.isArray(payload.resources) ? payload.resources : []);
      liveOntologyItems = items;

      const sampleTypes = [...new Set(items.map((it) => hResourceType(it.resource_type || it.object_type || "")).filter(Boolean))].slice(0, 3);
      const topTypeTxt = sampleTypes.length ? sampleTypes.join(" · ") : "집계 중";
      const totalResTxt = typeof totalRes === "number" ? `${Number(totalRes).toLocaleString("ko-KR")}개` : "미측정";
      const linkCntTxt = typeof linkCnt === "number" ? `${Number(linkCnt).toLocaleString("ko-KR")}개` : "미측정";
      const otCntTxt = typeof otCnt === "number" ? `${Number(otCnt).toLocaleString("ko-KR")}종` : "미측정";

      setPanelStatPillMeta(
        "ontology", 0,
        totalResTxt,
        `운영 온톨로지 · 표준 유형 ${otCntTxt}`,
        `전체 인스턴스|${totalResTxt};표준 대상 유형|${otCntTxt};검증된 관계|${linkCntTxt};주요 리소스 유형|${topTypeTxt};권한 경계|의미·관계 검증 전용`,
        typeof totalRes === "number"
          ? `활성 운영 온톨로지에 등록된 전체 인스턴스 ${totalResTxt}와 ${otCntTxt}의 표준 대상 유형 현황입니다. 시스템 구성도에서 계층 배치와 연결 경로를 확인할 수 있습니다.`
          : "온톨로지 인스턴스 수를 집계하지 못해 미측정으로 표시합니다.",
        null,
        { href: "/governance/architecture", hrefLabel: "시스템 구성도에서 보기", badge: typeof totalRes === "number" ? "동기화됨" : "미측정", tone: typeof totalRes === "number" ? "live" : "neutral" }
      );
      setPanelStatPillMeta(
        "ontology", 1,
        linkCntTxt,
        "운영 온톨로지 · 검증된 의존성 관계",
        `검증된 관계|${linkCntTxt};전체 인스턴스|${totalResTxt};표준 대상 유형|${otCntTxt};활용 범위|장애 원인 추적 · 1~3홉 변경 영향 분석`,
        typeof linkCnt === "number"
          ? `리소스 소속, 네트워크 연결, 보안 정책 바인딩을 포함해 검증된 ${linkCntTxt}의 방향성 관계 링크가 실시간 유지되고 있습니다.`
          : "온톨로지 관계 링크 수를 집계하지 못해 미측정으로 표시합니다.",
        null,
        { href: "/governance/blast-radius", hrefLabel: "변경 영향 분석 열기", badge: typeof linkCnt === "number" ? "관계 검증됨" : "미측정", tone: typeof linkCnt === "number" ? "live" : "neutral" }
      );
      setPanelStatPillMeta(
        "ontology", 2,
        typeof otCnt === "number" ? `${Number(otCnt).toLocaleString("ko-KR")}종` : "미측정",
        "운영 온톨로지 · 표준 스키마 유형",
        `표준 대상 유형|${otCntTxt};전체 인스턴스|${totalResTxt};주요 관측 유형|${topTypeTxt};역할|리소스·규칙·통제 기준 정규화`,
        "운영 온톨로지 릴리스에 등록된 표준 대상 유형 수입니다. 각 유형은 리소스 상태와 규칙 평가를 일관된 구조로 연결합니다.",
        null,
        { href: "/governance/architecture", hrefLabel: "토폴로지 연결 상태 보기", badge: typeof otCnt === "number" ? "표준 스키마" : "미측정", tone: typeof otCnt === "number" ? "live" : "neutral" }
      );
      setPanelStatPillMeta(
        "ontology", 3,
        "없음",
        "운영 온톨로지 · 의미 검증 전용 원칙",
        `실행 권한 부여|없음 (절대 금지);온톨로지 역할|엔티티 의미·상태·관계 검증;변경 승인 경로|담당자 명시 승인 + 7대 안전장치;관측 인스턴스|${totalResTxt}`,
        "온톨로지는 리소스 의미와 의존 관계만 검증하며, 어떤 경우에도 리소스 변경이나 실행 권한을 직접 부여하지 않습니다.",
        null,
        { href: "/governance/scope", hrefLabel: "관리 대상 범위 확인", badge: "권한 없음", tone: "auto" }
      );
      if (typeof totalRes === "number") {
        const integBadge = document.getElementById("govOntologyIntegrityBadge");
        if (integBadge) {
          const otLabel = typeof otCnt === "number" ? `대상 유형 ${otCnt} · ` : "";
          setBadgeEl(
            integBadge,
            "live",
            `${otLabel}${Number(totalRes).toLocaleString("ko-KR")}개`,
            true
          );
        }
      }

      const allBtn = document.getElementById("linShowAllFleetBtn");
      if (allBtn) allBtn.textContent = typeof totalRes === "number" ? `전체 ${Number(totalRes).toLocaleString("ko-KR")}개 통합` : "전체 통합 계통";
      setBadgeEl(document.getElementById("linActiveTargetBadge"), "live", typeof totalRes === "number" ? `전체 ${Number(totalRes).toLocaleString("ko-KR")}개 리소스` : "실측 대기", true);
      const linTitle = document.getElementById("linInspTitle");
      if (linTitle) linTitle.textContent = typeof totalRes === "number" ? `전체 ${Number(totalRes).toLocaleString("ko-KR")}개 Azure 온톨로지 통합 계통` : "온톨로지 통합 계통";
      const linSub = document.getElementById("linInspSub");
      if (linSub) linSub.textContent = `실제 운영 기준 · ${typeof totalRes === "number" ? Number(totalRes).toLocaleString("ko-KR") : "-"}건 인스턴스 · ${typeof linkCnt === "number" ? Number(linkCnt).toLocaleString("ko-KR") : "-"}건 관계`;
      setBadgeEl(document.getElementById("linInspBadge"), "live", "실제 운영 데이터", true);

      const panel = document.querySelector('.panel-view[data-panel-id="ontology"]');
      const ontoGrid = panel?.querySelector("[data-onto-grid]");
      if (!panel) return;

      const footSpan = panel.querySelector(".graph-canvas-foot span");
      if (footSpan) footSpan.textContent = "실제 운영 데이터 기준 · 의미 검증 전용 (실행 권한 부여 없음)";

      const scopes = items.map((it) => it.subscription).filter((s) => s && s !== "Azure");
      if (scopes.length) updateHeaderSubFilterFromScopes(scopes);

      if (ontoGrid) {
        const instTree = ontoGrid.querySelector('[data-tree-mode="instance"]');
        if (instTree) {
          clearEl(instTree);
          if (!items.length) {
            instTree.appendChild(mkEl("div", { className: "tree-group-lbl" }, "수집된 리소스 없음"));
          } else {
            const isCont = (it) => typeof isPassiveOntologyContainer === "function"
              && isPassiveOntologyContainer(it.resource_type || it.object_type);
            const sortedWorkloads = items
              .filter((it) => !isCont(it))
              .slice()
              .sort((a, b) => (typeof workloadHubPriority === "function"
                ? workloadHubPriority(a.resource_type || a.object_type) - workloadHubPriority(b.resource_type || b.object_type)
                : 0));
            const sortedContainers = items.filter((it) => isCont(it));
            const primary = sortedWorkloads[0] || items[0];
            const allNeighbors = (sortedWorkloads.length > 1 ? sortedWorkloads.slice(1) : items.slice(1));
            const makeTreeBtn = (it, active) => {
              const name = String(it.display_name || it.name || shortRefName(it.id));
              const rtype = String(it.resource_type || it.object_type || "Resource");
              const sub = String(it.subscription || "-");
              const rg = String(it.resource_group || "");
              const st = String(it.operational_state || "관측됨");
              const btn = mkEl("button", {
                type: "button",
                className: `tree-node-btn${active ? " is-active" : ""}`,
                "data-no-float-open": "1",
                "data-ut-tip": `${name} · ${hResourceType(rtype)} (${sub}${rg ? ` / ${rg}` : ""}) · 클릭해 이 리소스 중심 관계 탐색`,
                "data-gnode-id": String(it.id || name),
                "data-gnode-name": name,
                "data-gnode-type": rtype,
                "data-gnode-status": `${st} · Rev #${it.revision ?? 1}`,
                "data-gnode-lineage": `${sub}${rg ? ` / ${rg}` : ""} → ${name}`,
                "data-gnode-note": `실측 온톨로지 리소스 (${it.id || name} · ${it.location || "global"})`
              });
              const wrap = mkEl("span", { style: "display:inline-flex;align-items:flex-start;gap:6px;text-align:left;min-width:0;overflow-wrap:anywhere" });
              wrap.appendChild(mkEl("img", { src: safeAssetPath(iconForResourceType(rtype)), width: "16", height: "16", alt: "", style: "flex:0 0 auto;margin-top:2px" }));
              wrap.appendChild(document.createTextNode(name));
              btn.appendChild(wrap);
              btn.appendChild(mkEl("span", { className: "cs-dot", style: "background:var(--sig-live)" }));
              btn.addEventListener("click", () => {
                instTree.querySelectorAll(".tree-node-btn").forEach((b) => b.classList.toggle("is-active", b === btn));
                if (typeof updateOntologyInspectorForNode === "function") {
                  updateOntologyInspectorForNode(it, {
                    roleLabel: "선택 리소스",
                    isCenter: true,
                    relSummary: `${sub}${rg ? ` / ${rg}` : ""} → ${name}`
                  });
                }
                if (isGovernanceLiveMode() && it.id) {
                  if (activeGovernancePanelId() === "ontology") selSetItem(it.id);
                  loadLiveOntologyExplore(it.id);
                }
              });
              return btn;
            };
            instTree.appendChild(mkEl("div", { className: "tree-group-lbl" }, "핵심 워크로드 중심 (자동 선정)"));
            instTree.appendChild(makeTreeBtn(primary, true));
            const appendExpandableTreeGroup = (label, groupItems, initialCap) => {
              if (!groupItems.length) return;
              instTree.appendChild(mkEl("div", { className: "tree-group-lbl" }, `${label} (${groupItems.length}건)`));
              const body = mkEl("div", { className: "tree-group-items" });
              let expanded = false;
              const renderGroup = () => {
                clearEl(body);
                const visible = expanded || groupItems.length <= initialCap
                  ? groupItems
                  : groupItems.slice(0, initialCap);
                visible.forEach((it) => body.appendChild(makeTreeBtn(it, false)));
                if (groupItems.length > initialCap) {
                  const remaining = groupItems.length - initialCap;
                  const toggleBtn = mkEl("button", {
                    type: "button",
                    className: "tree-node-btn",
                    "data-no-float-open": "1",
                    style: "justify-content:center;color:var(--cs-text-soft);font-size:12px"
                  }, expanded ? "접기" : `+${remaining}개 더보기`);
                  toggleBtn.addEventListener("click", () => {
                    expanded = !expanded;
                    renderGroup();
                  });
                  body.appendChild(toggleBtn);
                }
              };
              renderGroup();
              instTree.appendChild(body);
            };
            appendExpandableTreeGroup("핵심 워크로드 · 관측 리소스", allNeighbors, 8);
            appendExpandableTreeGroup("리소스 그룹 · 범위 경계", sortedContainers, 8);
          }
        }
        const linTree = ontoGrid.querySelector('[data-tree-mode="lineage"]');
        if (linTree) {
          clearEl(linTree);
          linTree.appendChild(mkEl("div", { className: "tree-group-lbl" }, "원천 데이터 · 실시간 원장"));
          const addLinBtn = (label, type, status, lineage, note, dot, active) => {
            const b = mkEl("button", {
              type: "button",
              className: `tree-node-btn${active ? " is-active" : ""}`,
              "data-gnode-name": label,
              "data-gnode-type": type,
              "data-gnode-status": status,
              "data-gnode-lineage": lineage,
              "data-gnode-note": note
            });
            b.appendChild(mkEl("span", null, label));
            b.appendChild(mkEl("span", { className: "cs-dot", style: `background:${dot}` }));
            linTree.appendChild(b);
          };
          addLinBtn("관측 수집 저널", "실측 관측 저널", "실측 저장소 연결", "Huginn 수집 → 온톨로지 리소스", "실시간 관측 수집 저널에서 최신 리소스 이벤트를 적재합니다.", "var(--sig-live)", false);
          addLinBtn("인벤토리 스냅샷", "수집 스냅샷", "활성 스냅샷 검증됨", "ARG/ARM 스냅샷 → 온톨로지 반영", "활성 인벤토리 스냅샷 기준으로 리소스 정합성이 유지됩니다.", "var(--sig-live)", false);
          linTree.appendChild(mkEl("div", { className: "tree-group-lbl" }, "온톨로지 · 운영 이력"));
          addLinBtn(`온톨로지 리소스 (${totalRes != null ? Number(totalRes).toLocaleString("ko-KR") : items.length}건)`, "온톨로지 인스턴스", "실측 동기화 완료", `리소스 ↔ 검증 관계 (${linkCnt != null ? Number(linkCnt).toLocaleString("ko-KR") : "-"}건)`, "실측 온톨로지 리소스 및 검증 관계 그래프입니다.", "var(--sig-live)", true);
          addLinBtn("변경 불가 운영 이력", "변경 불가 운영 이력", "기록 위변조 점검 완료", "제어 루프 → 변경 불가 운영 이력", "기록 위변조 점검이 검증된 변경 불가 운영 이력과 연결되어 있습니다.", "var(--sig-human)", false);
        }
        bindLiveGraphTreeClicks(ontoGrid);
      }

      if (items.length > 0) {
        const deepItem = activeGovernancePanelId() === "ontology" ? selGetItem() : "";
        const activeCenterId = window.__onto3ZoneState?.center?.id || "";
        const initialRoot = (deepItem && !deepItem.startsWith("kg:") && !deepItem.startsWith("lin:") && !deepItem.startsWith("schema:"))
          ? deepItem
          : activeCenterId;
        loadLiveOntologyExplore(initialRoot);
      } else {
        renderOntology3ZoneSvg(null, [], [], 0, 0);
      }

      if (!linGraphState.nodes.length) {
        renderLineageExplorerList(items, totalRes, linkCnt, false);
      }
    }

    async function probeLiveOntologyStates() {
      if (!isGovernanceLiveMode()) return;
      const live = window.fdaiV1Live;
      if (!live || typeof live.fetchJson !== "function") return;
      const res = await live.fetchJson("/api/v1/governance/ontology/instances/states");
      if (!isGovernanceLiveMode()) return;
      if (!res || !res.ok || !res.data || res.data.measurement_state !== "measured" || !res.data.data) return;
      const st = res.data.data;
      const ot = Number(st.object_type_count ?? liveOntologyGraphData?.object_type_count ?? 0);
      const lt = Number(st.link_type_count ?? liveOntologyGraphData?.link_type_count ?? 0);
      const totRes = Number(st.total_resources ?? st.total_count ?? liveOntologyTotalRes ?? 0);
      const totLnk = Number(st.total_links ?? st.link_count ?? liveOntologyLinkCnt ?? 0);
      if (totRes > 0) liveOntologyTotalRes = totRes;
      if (totLnk > 0) liveOntologyLinkCnt = totLnk;
      if (window.__onto3ZoneState?.center && typeof renderOntology3ZoneSvg === "function") {
        const s3 = window.__onto3ZoneState;
        lastOnto3ZoneSig = "";
        renderOntology3ZoneSvg(s3.center, s3.incoming, s3.outgoing, liveOntologyTotalRes, liveOntologyLinkCnt, {
          inLimit: s3.inLimit,
          outLimit: s3.outLimit,
          truncated: s3.truncated
        });
      }
      if (totRes > 0) liveOntologyTotalRes = totRes;
      if (totLnk > 0) {
        liveOntologyLinkCnt = totLnk;
        const covEl = document.getElementById("ontoInstCoverage");
        if (covEl && /[-\u2014]링크/.test(covEl.textContent || "")) {
          covEl.textContent = covEl.textContent.replace(/[-\u2014]링크/, `${totLnk.toLocaleString("ko-KR")}링크`);
        }
      }
      const conn = Number(st.connected_count || 0);
      const iso = Number(st.isolated_count || 0);
      const pct = Number(st.connectivity_pct || 0);
      const dangling = Number(st.dangling_links || 0);
      const dup = Number(st.duplicate_links || 0);
      const azTot = Number(st.azure_resource_total || 0);
      const azConn = Number(st.azure_resource_connected || 0);
      const azIso = Number(st.azure_resource_isolated != null ? st.azure_resource_isolated : Math.max(0, azTot - azConn));
      const isoByTypePreview = (Array.isArray(st.isolated_by_type) ? st.isolated_by_type : [])
        .slice(0, 4)
        .map((t) => `${hResourceType(t.object_type)} ${Number(t.count || 0).toLocaleString("ko-KR")}건`)
        .join(" · ");

      const integBadge = document.getElementById("govOntologyIntegrityBadge");
      setBadgeEl(
        integBadge,
        dangling === 0 && dup === 0 ? "live" : "sre",
        `대상 유형 ${ot} · ${totRes.toLocaleString("ko-KR")}개 · 연결 ${pct}%`,
        true
      );
      if (integBadge) {
        integBadge.setAttribute(
          "data-ut-tip",
          `대상 유형 ${ot} · 관계 유형 ${lt} · ${totRes.toLocaleString("ko-KR")} 인스턴스 · ${totLnk.toLocaleString("ko-KR")} 링크 · 깨진 링크 ${dangling}건 · 연결률 ${pct}% (의미 검증 전용 · 권한 부여 없음)`
        );
      }
      const byTypePreview = (Array.isArray(st.by_object_type) ? st.by_object_type : [])
        .slice()
        .sort((a, b) => Number(b.count || 0) - Number(a.count || 0))
        .slice(0, 3)
        .map((t) => `${hResourceType(t.object_type)} ${Number(t.count || 0).toLocaleString("ko-KR")}건`)
        .join(" · ") || "집계 중";
      const azConnPct = azTot > 0 ? `${((azConn * 100) / azTot).toFixed(1)}%` : "미측정";
      const integStatusTxt = dangling === 0 && dup === 0 ? "무결성 정상 (결함 0건)" : `점검 필요 (깨진 링크 ${dangling}건 · 중복 ${dup}건)`;

      setPanelStatPillMeta(
        "ontology", 0,
        `${totRes.toLocaleString("ko-KR")}개`,
        `운영 온톨로지 · 표준 유형 ${ot}종 스냅샷`,
        `전체 인스턴스|${totRes.toLocaleString("ko-KR")}개;Azure 클라우드 리소스|${azTot.toLocaleString("ko-KR")}건;표준 대상 유형|${ot}종;상위 객체 유형|${byTypePreview};연결 인스턴스|${conn.toLocaleString("ko-KR")}건 (${pct}%)`,
        `활성 운영 온톨로지에 총 ${totRes.toLocaleString("ko-KR")}개 인스턴스(Azure 리소스 ${azTot.toLocaleString("ko-KR")}건 포함)가 ${ot}개 표준 유형으로 정규화되어 있습니다.`,
        null,
        { href: "/governance/architecture", hrefLabel: "시스템 구성도에서 보기", badge: `${ot}종 유형`, tone: "live" }
      );
      setPanelStatPillMeta(
        "ontology", 1,
        `${totLnk.toLocaleString("ko-KR")}개`,
        `운영 온톨로지 · 관계 유형 ${lt}종 무결성 검증`,
        `검증된 관계 링크|${totLnk.toLocaleString("ko-KR")}개;관계 유형|${lt}종;깨진 링크|${dangling}건;중복 링크|${dup}건;무결성 판정|${integStatusTxt}`,
        `총 ${totLnk.toLocaleString("ko-KR")}개의 방향성 관계 링크(${lt}종 유형)가 상시 무결성 검증 중이며, 현재 상태는 ${integStatusTxt}입니다.`,
        null,
        { href: "/governance/blast-radius", hrefLabel: "변경 영향 분석 열기", badge: dangling === 0 && dup === 0 ? "무결성 정상" : `점검 ${dangling + dup}건`, tone: dangling === 0 && dup === 0 ? "live" : "sre" }
      );
      setPanelStatPillMeta(
        "ontology", 2,
        `${pct}%`,
        `운영 온톨로지 · 연결률 ${conn.toLocaleString("ko-KR")} / ${totRes.toLocaleString("ko-KR")}`,
        `전체 연결률|${pct}% (${conn.toLocaleString("ko-KR")}건 연결);Azure 리소스 연결|${azConn.toLocaleString("ko-KR")} / ${azTot.toLocaleString("ko-KR")}건 (${azConnPct} · 고립 ${azIso.toLocaleString("ko-KR")}건);이력·카탈로그 미연결|${iso.toLocaleString("ko-KR")}건${isoByTypePreview ? ` (${isoByTypePreview})` : ""};상위 객체 유형|${byTypePreview}`,
        azIso === 0 && iso > 0
          ? `활성 Azure 클라우드 리소스 ${azTot.toLocaleString("ko-KR")}건은 100% 연결(고립 0건)되어 있으며, 미연결 ${iso.toLocaleString("ko-KR")}건은 삭제 리소스 이력·정적 카탈로그 노드(${isoByTypePreview || "비-리소스 메타"})입니다.`
          : `전체 온톨로지 인스턴스의 ${pct}%가 다른 엔티티와 검증된 링크로 연결되어 있으며, Azure 클라우드 리소스는 ${azConn.toLocaleString("ko-KR")}/${azTot.toLocaleString("ko-KR")}건(${azConnPct}) 연결 상태입니다.`,
        null,
        {
          href: "/governance/architecture",
          hrefLabel: "토폴로지 연결 상태 보기",
          badge: azIso === 0 ? "Azure 고립 0건" : `Azure 고립 ${azIso}건`,
          tone: azIso === 0 ? "live" : "sre"
        }
      );
      setPanelStatPillMeta(
        "ontology", 3,
        "없음",
        "운영 온톨로지 · 의미 검증 전용 원칙",
        `실행 권한 부여|없음 (절대 금지);온톨로지 역할|의미·상태·관계 정합성 검증;변경 승인 경로|담당자 명시 승인 + 7대 안전장치;관리 대상 인스턴스|${totRes.toLocaleString("ko-KR")}개`,
        "온톨로지는 리소스 의미와 의존 관계만 검증하며, 어떤 경우에도 리소스 변경이나 실행 권한을 직접 부여하지 않습니다.",
        null,
        { href: "/governance/scope", hrefLabel: "관리 대상 범위 확인", badge: "권한 없음", tone: "auto" }
      );

      const byType = Array.isArray(st.by_object_type) ? st.by_object_type : [];
      const semPane = document.querySelector('.panel-view[data-panel-id="ontology"] [data-graph-view-pane="semantic"] .semantic-bands');
      if (semPane && byType.length) {
        const infraKeys = new Set(["Resource", "ResourceType", "ResourceClass", "Property", "Change"]);
        const govKeys = new Set(["FrameworkControl", "Rule", "PolicyArtifact", "Framework", "ControlObjective", "RuleObjectiveBinding"]);
        const obsKeys = new Set(["BenchmarkValidation", "DiagnosticMechanism", "SignalType", "CostObservation", "CausalHypothesis"]);
        const autoKeys = new Set(["ActionType", "ReviewCase", "ReviewCheck"]);
        const infraTypes = byType.filter((t) => infraKeys.has(t.object_type));
        const govTypes = byType.filter((t) => govKeys.has(t.object_type));
        const obsTypes = byType.filter((t) => obsKeys.has(t.object_type));
        const knownKeys = new Set([...infraKeys, ...govKeys, ...obsKeys, ...autoKeys]);
        const autoTypes = byType.filter((t) => autoKeys.has(t.object_type) || !knownKeys.has(t.object_type));
        const sumCnt = (arr) => arr.reduce((acc, t) => acc + Number(t.count || 0), 0);
        const graphEdgeCnt = Array.isArray(liveOntologyGraphData?.edges) ? liveOntologyGraphData.edges.length : lt;
        semPane.setAttribute("data-states-loaded", "1");
        clearEl(semPane);
        const addBand = (title, meta, arr, tone, extraPills) => {
          const band = mkEl("div", { className: "semantic-band" });
          const head = mkEl("div", { className: "semantic-band-head" });
          head.appendChild(mkEl("span", null, title));
          head.appendChild(mkEl("span", null, meta));
          band.appendChild(head);
          const pills = mkEl("div", { className: "semantic-pills" });
          arr.forEach((t) => {
            const pBtn = mkEl("button", { type: "button", className: `cs-badge tone-${tone}`, "data-no-float-open": "1", style: "cursor:pointer;display:inline-flex;align-items:center;gap:5px" });
            pBtn.appendChild(mkEl("img", { src: safeAssetPath(iconForSchemaType(t.object_type)), width: "14", height: "14", alt: "" }));
            pBtn.appendChild(document.createTextNode(`${humanizeSchemaTypeKo(t.object_type)} (${Number(t.count || 0).toLocaleString("ko-KR")})`));
            pBtn.addEventListener("click", () => {
              liveSchemaCenterId = String(t.object_type || "Resource");
              document.querySelector('.panel-view[data-panel-id="ontology"] [data-graph-view-btn="schema"]')?.click();
              if (liveOntologyGraphData) renderLiveOntologySchemaSvg(liveOntologyGraphData);
            });
            pills.appendChild(pBtn);
          });
          (extraPills || []).forEach(([txt, et]) => {
            pills.appendChild(mkEl("span", { className: `cs-badge tone-${et}` }, txt));
          });
          band.appendChild(pills);
          semPane.appendChild(band);
        };
        addBand("1. 인프라 · 변경 리소스 계층", `${infraTypes.length}종 · ${sumCnt(infraTypes).toLocaleString("ko-KR")}건`, infraTypes, "live");
        addBand("2. 거버넌스 · 규칙 · 프레임워크 계층", `${govTypes.length}종 · ${sumCnt(govTypes).toLocaleString("ko-KR")}건`, govTypes, "neutral");
        addBand("3. 관측 · 진단 · 분석 계층", `${obsTypes.length}종 · ${sumCnt(obsTypes).toLocaleString("ko-KR")}건`, obsTypes, "sre");
        addBand("4. 자동화 조치 · 검토 · 무결성 요약", `연결률 ${pct}% · 깨진 링크 ${dangling}건`, autoTypes, "human", [
          [`허용 관계 (${graphEdgeCnt}건)`, "live"],
          [`검증된 연결 (${totLnk.toLocaleString("ko-KR")}건)`, "live"]
        ]);
        const semContainer = semPane.closest('[data-graph-view-pane="semantic"]');
        const quickBands = semContainer ? Array.from(semContainer.querySelectorAll(".semantic-flow-strip > .semantic-flow-step, .semantic-layer-strip button, .semantic-quick-bands button, .layer-flow-strip > *")) : [];
        const liveQuickLabels = [
          ["1. 인프라 · 변경 리소스", `${infraTypes.length}종 · ${sumCnt(infraTypes).toLocaleString("ko-KR")}건`],
          ["2. 거버넌스 · 규칙 · 정책", `${govTypes.length}종 · ${sumCnt(govTypes).toLocaleString("ko-KR")}건`],
          ["3. 관측 · 진단 · 분석", `${obsTypes.length}종 · ${sumCnt(obsTypes).toLocaleString("ko-KR")}건`],
          ["4. 자동화 조치 · 검토", `${autoTypes.length}종 · 허용 관계 ${graphEdgeCnt}건`]
        ];
        quickBands.slice(0, 4).forEach((el, idx) => {
          const [t0, t1] = liveQuickLabels[idx];
          const first = el.querySelector("strong, .layer-title, span:first-child");
          const sub = el.querySelector(".layer-meta, span:last-child");
          if (first && sub && first !== sub) {
            first.textContent = t0;
            sub.textContent = t1;
          }
        });
      }
    }

    async function probeLiveLineageSummary() {
      if (!isGovernanceLiveMode()) return;
      const live = window.fdaiV1Live;
      if (!live || typeof live.fetchJson !== "function") return;
      const res = await live.fetchJson("/api/v1/governance/ontology/lineage?include_audit=true");
      if (!isGovernanceLiveMode()) return;
      if (!res || !res.ok || !res.data || res.data.measurement_state !== "measured") return;
      const d = res.data.data || {};
      liveLineagePayload = d;
      const meta = document.getElementById("linSourceModeMeta");
      if (meta && typeof d.observation_count === "number") {
        meta.textContent = `실제 운영 기준 · 관측 ${Number(d.observation_count).toLocaleString("ko-KR")}건 · 스냅샷 ${Number(d.snapshot_count || 0)}건`;
      }
      renderLineageInspectorTab();
      const activeOntoTab = document.querySelector('.panel-view[data-panel-id="ontology"]')?.getAttribute("data-active-graph-view") || "instance";
      if (activeOntoTab === "lineage" && typeof loadLiveLineageGraph === "function") {
        loadLiveLineageGraph(linGraphState.mode || "full", false);
      }

      const obs = Array.isArray(d.observations) ? d.observations : [];
      const tlTitle = document.getElementById("ontoInstTimelineTitle");
      if (tlTitle) {
        const latestAt = obs[0]?.observed_at ? hTimestamp(obs[0].observed_at) : "실시간 원장 기준";
        tlTitle.textContent = `시간별 상태 · 감사 타임라인 (최신 관측: ${latestAt})`;
      }
      const tlEvents = document.querySelector('.panel-view[data-panel-id="ontology"] .inst-tl-events');
      if (tlEvents) {
        clearEl(tlEvents);
        if (obs.length > 0) {
          obs.slice(0, 4).forEach((o) => {
            const shortSubj = shortRefName(o.subject_ref);
            const timePart = hTimestamp(o.observed_at);
            const mutKo = hMode(o.mutation_kind || "upsert");
            const typeKo = hResourceType(o.subject_type || "Resource");
            const actorKo = hActor(o.source_identity || "fdai.delivery.inventory_delta");
            const chip = mkEl("button", {
              type: "button",
              className: "signal-chip",
              "data-drawer-title": `${shortSubj} · ${mutKo}`,
              "data-drawer-meta": `${actorKo} · ${timePart}`,
              "data-drawer-facts": `대상 리소스|${shortSubj};리소스 유형|${typeKo};변동 유형|${mutKo};관측 시각|${timePart}`,
              "data-drawer-body": `${actorKo}가 ${typeKo} '${shortSubj}'의 '${mutKo}' 변동을 관측 저널에 기록했습니다.`,
              "data-drawer-tech": `원본 대상 경로|${o.subject_ref || "-"};원본 리소스 유형|${o.subject_type || "-"};원본 변동 키|${o.mutation_kind || "-"};관측 워터마크|#${o.watermark ?? "-"};원본 수집기|${o.source_identity || "-"}`
            }, `${truncateAsciiEllipsis(shortSubj, 18)} (${mutKo})`);
            tlEvents.appendChild(chip);
          });
        } else {
          tlEvents.appendChild(mkEl("span", { className: "cell-muted", style: "font-size:12px" }, "수집된 최근 관측 이벤트가 없습니다."));
        }
      }
    }

    /* ── 9c-webgl. Single-Canvas Pure WebGL2 (+ 2D Fallback) 3-Level Continuous Semantic Zoom Lineage ── */
    const LIN_STAGE_COLORS = [
      [0.055, 0.647, 0.914], // 0: source (#0ea5e9)
      [0.388, 0.400, 0.945], // 1: snapshot (#6366f1)
      [0.545, 0.361, 0.965], // 2: domain/type (#8b5cf6)
      [0.063, 0.725, 0.506], // 3: resource (#10b981)
      [0.961, 0.620, 0.043]  // 4: audit (#f59e0b)
    ];

    function smoothstep01(edge0, edge1, x) {
      const t = Math.max(0, Math.min(1, (x - edge0) / Math.max(1e-6, edge1 - edge0)));
      return t * t * (3 - 2 * t);
    }

    function currentLineageLodInfo(z) {
      const l2Alpha = smoothstep01(1.30, 1.75, z);
      const l3Alpha = smoothstep01(2.35, 2.95, z);
      const activeLod = z >= 2.55 ? 3 : (z >= 1.45 ? 2 : 1);
      const label = activeLod === 1 ? "L1 개념 조망" : (activeLod === 2 ? "L2 유형 확장" : "L3 상세 인스턴스");
      return { activeLod, label, l2Alpha, l3Alpha };
    }

    function compileWebGlShader(gl, type, srcCode) {
      const sh = gl.createShader(type);
      if (!sh) return null;
      gl.shaderSource(sh, srcCode);
      gl.compileShader(sh);
      if (!gl.getShaderParameter(sh, gl.COMPILE_STATUS)) {
        gl.deleteShader(sh);
        return null;
      }
      return sh;
    }

    function createWebGlProgram(gl, vsSrc, fsSrc) {
      const vs = compileWebGlShader(gl, gl.VERTEX_SHADER, vsSrc);
      const fs = compileWebGlShader(gl, gl.FRAGMENT_SHADER, fsSrc);
      if (!vs || !fs) return null;
      const prog = gl.createProgram();
      if (!prog) return null;
      gl.attachShader(prog, vs);
      gl.attachShader(prog, fs);
      gl.linkProgram(prog);
      if (!gl.getProgramParameter(prog, gl.LINK_STATUS)) {
        gl.deleteProgram(prog);
        return null;
      }
      return prog;
    }

    function initLineageRenderer() {
      if (linGraphState.backend !== "uninitialized") return;
      const canvas = document.getElementById("linWebglCanvas");
      if (!canvas) return;
      let gl = null;
      try {
        gl = canvas.getContext("webgl2", { antialias: true, alpha: true, powerPreference: "high-performance" });
      } catch (_e) { gl = null; }
      if (gl) {
        const edgeVs = `#version 300 es
          precision highp float;
          in vec2 aPos;
          in vec4 aColor;
          uniform vec2 uCam;
          uniform float uZoom;
          out vec4 vColor;
          void main() {
            vec2 p = (aPos - uCam) * uZoom * 2.0;
            gl_Position = vec4(p.x, -p.y, 0.0, 1.0);
            vColor = aColor;
          }`;
        const edgeFs = `#version 300 es
          precision mediump float;
          in vec4 vColor;
          out vec4 outColor;
          void main() { outColor = vColor; }`;
        const nodeVs = `#version 300 es
          precision highp float;
          in vec2 aPos;
          in float aSize;
          in vec4 aColor;
          uniform vec2 uCam;
          uniform float uZoom;
          uniform float uDpr;
          out vec4 vColor;
          void main() {
            vec2 p = (aPos - uCam) * uZoom * 2.0;
            gl_Position = vec4(p.x, -p.y, 0.0, 1.0);
            gl_PointSize = clamp(aSize * uDpr, 3.0 * uDpr, 44.0 * uDpr);
            vColor = aColor;
          }`;
        const nodeFs = `#version 300 es
          precision mediump float;
          in vec4 vColor;
          out vec4 outColor;
          void main() {
            vec2 c = gl_PointCoord - vec2(0.5);
            float d = length(c);
            if (d > 0.5) discard;
            float aa = smoothstep(0.5, 0.42, d);
            float ring = smoothstep(0.35, 0.44, d);
            vec3 col = mix(vColor.rgb, vColor.rgb * 0.68, ring * 0.45);
            outColor = vec4(col, vColor.a * aa);
          }`;
        const ep = createWebGlProgram(gl, edgeVs, edgeFs);
        const np = createWebGlProgram(gl, nodeVs, nodeFs);
        if (ep && np) {
          linGraphState.gl = gl;
          linGraphState.glEdgeProg = ep;
          linGraphState.glNodeProg = np;
          linGraphState.glEdgeBuf = gl.createBuffer();
          linGraphState.glNodeBuf = gl.createBuffer();
          linGraphState.backend = "webgl2";
          return;
        }
      }
      linGraphState.ctx2d = canvas.getContext("2d");
      linGraphState.backend = "canvas2d";
    }

    function linWorldToScreen(wx, wy, w, h) {
      return [
        ((wx - linGraphState.camX) * linGraphState.zoom + 0.5) * w,
        ((wy - linGraphState.camY) * linGraphState.zoom + 0.5) * h
      ];
    }

    function linScreenToWorld(sx, sy, w, h) {
      return [
        ((sx / Math.max(1, w)) - 0.5) / linGraphState.zoom + linGraphState.camX,
        ((sy / Math.max(1, h)) - 0.5) / linGraphState.zoom + linGraphState.camY
      ];
    }

    function govPrefersReducedMotion() {
      if (document.documentElement.getAttribute("data-reduced-motion") === "true") return true;
      try {
        return Boolean(window.matchMedia && window.matchMedia("(prefers-reduced-motion: reduce)").matches);
      } catch (_e) {
        return false;
      }
    }

    function getGovCanvasThemePalette() {
      const cs = window.getComputedStyle ? window.getComputedStyle(document.documentElement) : null;
      const isDark = document.documentElement.getAttribute("data-theme") === "dark";
      const readVar = (name, fb) => {
        const v = cs ? cs.getPropertyValue(name).trim() : "";
        return v || fb;
      };
      return {
        isDark,
        cardBg: readVar("--cs-card", isDark ? "#111827" : "#ffffff"),
        text: readVar("--cs-text", isDark ? "#f8fafc" : "#0f172a"),
        textSoft: readVar("--cs-text-soft", isDark ? "#94a3b8" : "#64748b"),
        hairline: readVar("--cs-hairline", isDark ? "rgba(148,163,184,0.28)" : "rgba(15,23,42,0.16)"),
        accent: readVar("--sig-live", "#0ea5e9")
      };
    }

    function animateLineageCamera(targetX, targetY, targetZoom, durationMs) {
      if (linGraphState.animRaf) window.cancelAnimationFrame(linGraphState.animRaf);
      if (govPrefersReducedMotion()) {
        linGraphState.camX = targetX;
        linGraphState.camY = targetY;
        linGraphState.zoom = targetZoom;
        linGraphState.animRaf = 0;
        renderLineageWebGlFrame();
        return;
      }
      const x0 = linGraphState.camX;
      const y0 = linGraphState.camY;
      const z0 = linGraphState.zoom;
      const tStart = performance.now();
      const dur = Math.max(120, durationMs || 300);
      const step = (now) => {
        const u = Math.min(1, (now - tStart) / dur);
        const ease = 1 - Math.pow(1 - u, 3);
        linGraphState.camX = x0 + (targetX - x0) * ease;
        linGraphState.camY = y0 + (targetY - y0) * ease;
        linGraphState.zoom = z0 + (targetZoom - z0) * ease;
        renderLineageWebGlFrame();
        if (u < 1) {
          linGraphState.animRaf = window.requestAnimationFrame(step);
        } else {
          linGraphState.animRaf = 0;
        }
      };
      linGraphState.animRaf = window.requestAnimationFrame(step);
    }

    const linIconImgCache = new Map();
    function getLineageIconPath(n) {
      const t = (linGraphState.types[n.typeIdx] || "").toLowerCase();
      const id = String(n.id || "").toLowerCase();
      if (n.stage === 0) return "/azure-icons/monitor.svg";
      if (n.stage === 1) return "/azure-icons/storage-account.svg";
      if (n.stage === 4) return "/azure-icons/managed-identity.svg";
      if (id.includes("dom-compute") || t.includes("aks") || t.includes("컨테이너") || t.includes("가상 머신") || t.includes("컴퓨팅")) return "/azure-icons/kubernetes-services.svg";
      if (id.includes("dom-network") || t.includes("네트워크") || t.includes("nsg") || t.includes("게이트웨이") || t.includes("밸런서") || t.includes("엔드포인트") || t.includes("ip")) return "/azure-icons/virtual-network.svg";
      if (id.includes("dom-data") || t.includes("데이터") || t.includes("스토리지") || t.includes("디스크")) return "/azure-icons/postgresql.svg";
      if (id.includes("dom-iam") || t.includes("rbac") || t.includes("관리 id") || t.includes("권한") || t.includes("키 자격")) return "/azure-icons/key-vault.svg";
      if (id.includes("dom-observe") || t.includes("관측") || t.includes("알림") || t.includes("로그")) return "/azure-icons/monitor.svg";
      if (id.includes("dom-catalog") || t.includes("거버넌스") || t.includes("조치") || t.includes("정책") || t.includes("통제")) return "/azure-icons/managed-identity.svg";
      return "/azure-icons/resource-groups.svg";
    }
    function getLineageIconImg(n) {
      const srcPath = safeAssetPath(getLineageIconPath(n));
      if (!srcPath) return null;
      let entry = linIconImgCache.get(srcPath);
      if (!entry) {
        const img = new Image();
        entry = { img, loaded: false };
        img.onload = () => { entry.loaded = true; scheduleLineageRender(); };
        img.src = srcPath;
        linIconImgCache.set(srcPath, entry);
      }
      return entry.loaded ? entry.img : null;
    }

    function flashLineageWheelToast() {
      const host = document.getElementById("linWebglHost");
      if (!host) return;
      if (typeof window.fdaiShowCanvasZoomHint === "function") {
        window.fdaiShowCanvasZoomHint(host);
      }
    }

    function computeLineageHighlightSet() {
      linGraphState.highlightNodes.clear();
      linGraphState.highlightEdges.clear();
      const sel = linGraphState.selectedIdx;
      if (sel < 0 || sel >= linGraphState.nodes.length) return;
      linGraphState.highlightNodes.add(sel);

      if (linGraphState.showAncestors) {
        const q = [sel];
        const vis = new Set([sel]);
        while (q.length) {
          const cur = q.shift();
          for (const eRef of (linGraphState.inAdj[cur] || [])) {
            linGraphState.highlightEdges.add(eRef.edgeIdx);
            if (!vis.has(eRef.nodeIdx)) {
              vis.add(eRef.nodeIdx);
              linGraphState.highlightNodes.add(eRef.nodeIdx);
              q.push(eRef.nodeIdx);
            }
          }
        }
      }
      if (linGraphState.showDescendants) {
        const q = [sel];
        const vis = new Set([sel]);
        while (q.length) {
          const cur = q.shift();
          for (const eRef of (linGraphState.outAdj[cur] || [])) {
            linGraphState.highlightEdges.add(eRef.edgeIdx);
            if (!vis.has(eRef.nodeIdx)) {
              vis.add(eRef.nodeIdx);
              linGraphState.highlightNodes.add(eRef.nodeIdx);
              q.push(eRef.nodeIdx);
            }
          }
        }
      }
    }

    function nodeLodAlpha(n, lodInfo, hasSel) {
      if (hasSel && linGraphState.highlightNodes.has(n.idx)) return 1.0;
      if (linGraphState.searchMatches.has(n.idx)) return 1.0;
      if (n.lod === 1) {
        // Keep stage 0/1 always crisp; soften L1 domain/audit hubs slightly when deeply zoomed into L2/L3
        if (n.stage === 2 || n.stage === 4) {
          return 1.0 - 0.55 * lodInfo.l2Alpha;
        }
        return 1.0;
      }
      if (n.lod === 2) return lodInfo.l2Alpha;
      return lodInfo.l3Alpha;
    }

    function scheduleLineageRender() {
      if (document.hidden || linGraphState.rafPending) return;
      linGraphState.rafPending = true;
      window.requestAnimationFrame(() => {
        linGraphState.rafPending = false;
        if (!document.hidden) renderLineageWebGlFrame();
      });
    }

    function syncLineageLodButtons(activeLod) {
      document.querySelectorAll("[data-lin-lod]").forEach((btn) => {
        const on = Number(btn.getAttribute("data-lin-lod")) === activeLod;
        btn.classList.toggle("is-active", on);
        btn.setAttribute("aria-pressed", on ? "true" : "false");
      });
    }

    function renderLineageWebGlFrame() {
      const host = document.getElementById("linWebglHost");
      const canvas = document.getElementById("linWebglCanvas");
      const labelCanvas = document.getElementById("linLabelCanvas");
      if (!host || host.hidden || !canvas || !labelCanvas || !linGraphState.nodes.length) return;

      initLineageRenderer();
      const t0 = performance.now();
      const rect = host.getBoundingClientRect();
      const cssW = Math.max(320, host.clientWidth || Math.round(rect.width || 960));
      const cssH = Math.max(400, host.clientHeight || Math.round(rect.height || 580));
      const dpr = Math.min(window.devicePixelRatio || 1, 2);
      const pxW = Math.round(cssW * dpr);
      const pxH = Math.round(cssH * dpr);
      if (canvas.width !== pxW || canvas.height !== pxH) {
        canvas.width = pxW;
        canvas.height = pxH;
      }
      if (labelCanvas.width !== pxW || labelCanvas.height !== pxH) {
        labelCanvas.width = pxW;
        labelCanvas.height = pxH;
      }

      const nodes = linGraphState.nodes;
      const edges = linGraphState.edges;
      const lodInfo = currentLineageLodInfo(linGraphState.zoom);
      syncLineageLodButtons(lodInfo.activeLod);
      const hasSel = linGraphState.selectedIdx >= 0;
      const hasSearch = linGraphState.searchMatches.size > 0;
      const hiNodes = linGraphState.highlightNodes;
      const hiEdges = linGraphState.highlightEdges;
      const isDark = document.documentElement.getAttribute("data-theme") === "dark";

      // Compute visible world bounds for viewport culling (keeps L3 super fast!)
      const [wMinX, wMinY] = linScreenToWorld(-40, -40, cssW, cssH);
      const [wMaxX, wMaxY] = linScreenToWorld(cssW + 40, cssH + 40, cssW, cssH);

      const linCardDims = (n) => {
        if (n.lod === 1) {
          if (n.stage <= 1) {
            const w = Math.min(244, Math.max(176, Math.round(cssW * 0.162 * Math.min(1.4, linGraphState.zoom))));
            return { w, h: 54 };
          }
          return { w: 228, h: 54 };
        }
        if (n.lod === 2) return { w: 238, h: 46 };
        return { w: 256, h: 46 };
      };
      const linCardHalfWidth = (n) => Math.round(linCardDims(n).w / 2);
      const linCardHalfHeight = (n) => Math.round(linCardDims(n).h / 2);
      const fitCanvasText = (ctx2, text, maxPx) => {
        let s = String(text || "");
        if (isGovEnglishLocale() && s && window.fdaiV1I18n && typeof window.fdaiV1I18n.translate === "function") {
          s = window.fdaiV1I18n.translate(s);
        }
        if (!s || !ctx2 || maxPx <= 16) return s;
        if (ctx2.measureText(s).width <= maxPx) return s;
        let lo = 1;
        let hi = s.length;
        while (lo < hi) {
          const mid = (lo + hi + 1) >> 1;
          if (ctx2.measureText(`${s.slice(0, mid)}…`).width <= maxPx) lo = mid;
          else hi = mid - 1;
        }
        return `${s.slice(0, lo)}…`;
      };

      // Compute deterministic, pan-invariant non-overlapping card set in world space so dragging NEVER shifts or pops cards!
      const getLineageStableCardSet = () => {
        const targetLod = lodInfo.activeLod;
        const zKey = Math.round(linGraphState.zoom * 100);
        const sKey = linGraphState.searchMatches.size > 0 ? Array.from(linGraphState.searchMatches).slice(0, 8).join(",") : "";
        const cacheKey = `${nodes.length}|${targetLod}|${zKey}|${cssW}x${cssH}|${linGraphState.selectedIdx}|${linGraphState.showAncestors ? 1 : 0}|${linGraphState.showDescendants ? 1 : 0}|${sKey}`;
        if (linGraphState.layoutCacheKey === cacheKey) {
          return linGraphState.layoutCardIndices;
        }
        const chosen = [];
        const chosenSet = new Set();
        const worldOcc = [];
        const invW = 1 / Math.max(1, cssW * linGraphState.zoom);
        const invH = 1 / Math.max(1, cssH * linGraphState.zoom);
        const tryAccept = (idx, force) => {
          if (idx < 0 || idx >= nodes.length || chosenSet.has(idx)) return false;
          const n = nodes[idx];
          const dim = linCardDims(n);
          const hw = (dim.w * 0.5 + 4) * invW;
          const hh = (dim.h * 0.5 + 4) * invH;
          const x0 = n.x - hw, x1 = n.x + hw, y0 = n.y - hh, y1 = n.y + hh;
          if (!force) {
            for (let k = 0; k < worldOcc.length; k += 1) {
              const o = worldOcc[k];
              if (x0 < o[2] && x1 > o[0] && y0 < o[3] && y1 > o[1]) return false;
            }
          }
          worldOcc.push([x0, y0, x1, y1]);
          chosenSet.add(idx);
          chosen.push(idx);
          return true;
        };

        if (linGraphState.selectedIdx >= 0) tryAccept(linGraphState.selectedIdx, true);
        for (const mIdx of linGraphState.searchMatches) {
          if (chosen.length >= 24) break;
          tryAccept(mIdx, false);
        }
        if (targetLod === 1) {
          for (let i = 0; i < nodes.length; i += 1) {
            const n = nodes[i];
            if (n.lod !== 1) continue;
            if (hasSel && !hiNodes.has(i)) continue;
            tryAccept(i, true);
          }
        } else {
          if (hasSel) {
            // Direct 1-hop upstream/downstream neighbors of selected node get first card priority
            for (const eRef of (linGraphState.inAdj[linGraphState.selectedIdx] || [])) {
              tryAccept(eRef.nodeIdx, false);
            }
            for (const eRef of (linGraphState.outAdj[linGraphState.selectedIdx] || [])) {
              tryAccept(eRef.nodeIdx, false);
            }
            for (const hiIdx of hiNodes) {
              tryAccept(hiIdx, hiIdx === linGraphState.selectedIdx);
            }
          }
          const cap = targetLod === 3 ? 260 : 140;
          // Prioritize active LOD cards first (L2 types at LOD 2, L3 instances at LOD 3) so zoomed-in levels never get crowded out by faded L1 hubs.
          for (let pass = 0; pass < 2 && chosen.length < cap; pass += 1) {
            for (let i = 0; i < nodes.length && chosen.length < cap; i += 1) {
              const n = nodes[i];
              if (hasSel && !hiNodes.has(i)) continue;
              if (targetLod === 2 && n.lod === 3) continue;
              if (targetLod === 3 && n.lod === 2 && !hasSel) continue;
              if (pass === 0 && n.lod !== targetLod) continue;
              if (pass === 1 && n.lod === targetLod) continue;
              const a = nodeLodAlpha(n, lodInfo, hasSel);
              if (a < 0.25) continue;
              tryAccept(i, false);
            }
          }
        }
        linGraphState.layoutCacheKey = cacheKey;
        linGraphState.layoutCardIndices = chosen;
        return chosen;
      };

      const stableCards = getLineageStableCardSet();
      const cardSet = new Set(stableCards);
      // Never conjure an inactive/culled node into cardSet on hover - clear stale hover if outside active cards.
      if (linGraphState.hoveredIdx >= 0 && !cardSet.has(linGraphState.hoveredIdx)) {
        linGraphState.hoveredIdx = -1;
      }

      let visibleNodeCount = 0;
      let visibleEdgeCount = 0;

      if (linGraphState.backend === "webgl2" && linGraphState.gl) {
        const gl = linGraphState.gl;
        gl.viewport(0, 0, pxW, pxH);
        gl.clearColor(0, 0, 0, 0);
        gl.clear(gl.COLOR_BUFFER_BIT);
        gl.enable(gl.BLEND);
        gl.blendFunc(gl.SRC_ALPHA, gl.ONE_MINUS_SRC_ALPHA);

        // 1. Build smooth Bézier polylines for L1/L2 edges + straight lines for L3 viewport edges
        const edgeVerts = [];
        for (let i = 0; i < edges.length; i += 1) {
          const e = edges[i];
          const eLod = Number(e[3] || 1);
          const isHi = hiEdges.has(i);
          let lodA = eLod === 1 ? (1.0 - 0.55 * lodInfo.l2Alpha) : (eLod === 2 ? lodInfo.l2Alpha : lodInfo.l3Alpha);
          if (isHi) lodA = 1.0;
          if (lodA < 0.03) continue;

          const a = nodes[e[0]];
          const b = nodes[e[1]];
          if (!a || !b) continue;
          if (eLod === 2 && lodInfo.activeLod === 3 && !isHi) continue;
          // Bind edges strictly to rendered cards so zoomed-in views never show lines ending in empty space.
          if (!cardSet.has(a.idx) || !cardSet.has(b.idx)) continue;
          if ((a.x < wMinX && b.x < wMinX) || (a.x > wMaxX && b.x > wMaxX) || (a.y < wMinY && b.y < wMinY) || (a.y > wMaxY && b.y > wMaxY)) {
            continue;
          }
          visibleEdgeCount += 1;

          const baseAlpha = eLod === 1 ? 0.46 : (eLod === 2 ? 0.28 : 0.16);
          let alpha = hasSel ? (isHi ? 0.90 : 0.03) : (baseAlpha * lodA);
          let r = isDark ? 0.56 : 0.38;
          let g = isDark ? 0.64 : 0.46;
          let bl = isDark ? 0.76 : 0.58;
          if (isHi) {
            r = 0.055; g = 0.647; bl = 0.914;
          } else if (eLod === 1) {
            const sc = LIN_STAGE_COLORS[a.stage] || LIN_STAGE_COLORS[2];
            r = sc[0]; g = sc[1]; bl = sc[2];
          }

          if (eLod <= 2 || isHi) {
            // Smooth 10-segment cubic Bézier curve for concept & type flows
            const segs = 10;
            const dx = (b.x - a.x) * 0.45;
            const c1x = a.x + dx, c1y = a.y;
            const c2x = b.x - dx, c2y = b.y;
            let px = a.x, py = a.y;
            for (let s = 1; s <= segs; s += 1) {
              const t = s / segs;
              const mt = 1 - t;
              const nx = mt * mt * mt * a.x + 3 * mt * mt * t * c1x + 3 * mt * t * t * c2x + t * t * t * b.x;
              const ny = mt * mt * mt * a.y + 3 * mt * mt * t * c1y + 3 * mt * t * t * c2y + t * t * t * b.y;
              edgeVerts.push(px, py, r, g, bl, alpha, nx, ny, r, g, bl, alpha);
              px = nx; py = ny;
            }
          } else {
            edgeVerts.push(a.x, a.y, r, g, bl, alpha, b.x, b.y, r, g, bl, alpha);
          }
        }
        if (edgeVerts.length) {
          const edgeArr = new Float32Array(edgeVerts);
          gl.useProgram(linGraphState.glEdgeProg);
          gl.bindBuffer(gl.ARRAY_BUFFER, linGraphState.glEdgeBuf);
          gl.bufferData(gl.ARRAY_BUFFER, edgeArr, gl.DYNAMIC_DRAW);
          const ePosLoc = gl.getAttribLocation(linGraphState.glEdgeProg, "aPos");
          const eColLoc = gl.getAttribLocation(linGraphState.glEdgeProg, "aColor");
          gl.enableVertexAttribArray(ePosLoc);
          gl.vertexAttribPointer(ePosLoc, 2, gl.FLOAT, false, 24, 0);
          gl.enableVertexAttribArray(eColLoc);
          gl.vertexAttribPointer(eColLoc, 4, gl.FLOAT, false, 24, 8);
          gl.uniform2f(gl.getUniformLocation(linGraphState.glEdgeProg, "uCam"), linGraphState.camX, linGraphState.camY);
          gl.uniform1f(gl.getUniformLocation(linGraphState.glEdgeProg, "uZoom"), linGraphState.zoom);
          gl.drawArrays(gl.LINES, 0, edgeArr.length / 6);
        }

        // 2. Build visible LOD nodes (single GPU draw call; skip nodes rendered as ontology cards so no dot bleeds through)
        const nodeVerts = [];
        for (let i = 0; i < nodes.length; i += 1) {
          const n = nodes[i];
          if (lodInfo.activeLod === 2 && n.lod === 3) continue;
          if (lodInfo.activeLod === 3 && n.lod === 2 && !hasSel) continue;
          if (hasSel && !hiNodes.has(i)) continue;
          const lodA = nodeLodAlpha(n, lodInfo, hasSel);
          if (lodA < 0.04) continue;
          if (n.x < wMinX || n.x > wMaxX || n.y < wMinY || n.y > wMaxY) continue;
          visibleNodeCount += 1;
          if (cardSet.has(i)) continue;

          const baseCol = LIN_STAGE_COLORS[n.stage] || LIN_STAGE_COLORS[3];
          const isSel = i === linGraphState.selectedIdx;
          const isHov = i === linGraphState.hoveredIdx;
          const isHi = hiNodes.has(i);
          const isMatch = linGraphState.searchMatches.has(i);

          let sz = n.lod === 1
            ? 8.0
            : (n.lod === 2 ? 5.5 : 3.8);
          let r = baseCol[0], g = baseCol[1], bl = baseCol[2];
          let alpha = (n.lod === 3 ? 0.34 : 0.48) * lodA;
          if (hasSel && !isHi) alpha *= 0.14;
          if (hasSearch && !isMatch && !isSel) alpha *= 0.22;
          if (isSel) { r = 0.055; g = 0.647; bl = 0.914; alpha = 0.85; }
          else if (isMatch) { r = 0.961; g = 0.620; bl = 0.043; alpha = 0.85; }

          nodeVerts.push(n.x, n.y, sz, r, g, bl, alpha);
        }
        if (nodeVerts.length) {
          const nodeArr = new Float32Array(nodeVerts);
          gl.useProgram(linGraphState.glNodeProg);
          gl.bindBuffer(gl.ARRAY_BUFFER, linGraphState.glNodeBuf);
          gl.bufferData(gl.ARRAY_BUFFER, nodeArr, gl.DYNAMIC_DRAW);
          const nPosLoc = gl.getAttribLocation(linGraphState.glNodeProg, "aPos");
          const nSzLoc = gl.getAttribLocation(linGraphState.glNodeProg, "aSize");
          const nColLoc = gl.getAttribLocation(linGraphState.glNodeProg, "aColor");
          gl.enableVertexAttribArray(nPosLoc);
          gl.vertexAttribPointer(nPosLoc, 2, gl.FLOAT, false, 28, 0);
          gl.enableVertexAttribArray(nSzLoc);
          gl.vertexAttribPointer(nSzLoc, 1, gl.FLOAT, false, 28, 8);
          gl.enableVertexAttribArray(nColLoc);
          gl.vertexAttribPointer(nColLoc, 4, gl.FLOAT, false, 28, 12);
          gl.uniform2f(gl.getUniformLocation(linGraphState.glNodeProg, "uCam"), linGraphState.camX, linGraphState.camY);
          gl.uniform1f(gl.getUniformLocation(linGraphState.glNodeProg, "uZoom"), linGraphState.zoom);
          gl.uniform1f(gl.getUniformLocation(linGraphState.glNodeProg, "uDpr"), dpr);
          gl.drawArrays(gl.POINTS, 0, nodeArr.length / 7);
        }
      } else if (linGraphState.ctx2d) {
        // Automatic 2D Canvas viewport-culled fallback with smooth Bézier curves
        const ctx = linGraphState.ctx2d;
        ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
        ctx.clearRect(0, 0, cssW, cssH);
        ctx.lineWidth = 1.25;
        for (let i = 0; i < edges.length; i += 1) {
          const e = edges[i];
          const eLod = Number(e[3] || 1);
          const isHi = hiEdges.has(i);
          let lodA = eLod === 1 ? (1.0 - 0.55 * lodInfo.l2Alpha) : (eLod === 2 ? lodInfo.l2Alpha : lodInfo.l3Alpha);
          if (isHi) lodA = 1.0;
          if (lodA < 0.04) continue;
          const a = nodes[e[0]], b = nodes[e[1]];
          if (!a || !b) continue;
          if (eLod === 2 && lodInfo.activeLod === 3 && !isHi) continue;
          if (!cardSet.has(a.idx) || !cardSet.has(b.idx)) continue;
          const [ax, ay] = linWorldToScreen(a.x, a.y, cssW, cssH);
          const [bx, by] = linWorldToScreen(b.x, b.y, cssW, cssH);
          if ((ax < -30 && bx < -30) || (ax > cssW + 30 && bx > cssW + 30) || (ay < -30 && by < -30) || (ay > cssH + 30 && by > cssH + 30)) continue;
          visibleEdgeCount += 1;
          const alpha = hasSel ? (isHi ? 0.88 : 0.04) : ((eLod === 1 ? 0.34 : 0.20) * lodA);
          ctx.strokeStyle = isHi ? `rgba(14,165,233,${alpha})` : `rgba(100,116,139,${alpha})`;
          ctx.beginPath();
          ctx.moveTo(ax, ay);
          if (eLod <= 2 || isHi) {
            const dx = (bx - ax) * 0.45;
            ctx.bezierCurveTo(ax + dx, ay, bx - dx, by, bx, by);
          } else {
            ctx.lineTo(bx, by);
          }
          ctx.stroke();
        }
        for (let i = 0; i < nodes.length; i += 1) {
          const n = nodes[i];
          if (lodInfo.activeLod === 2 && n.lod === 3) continue;
          if (lodInfo.activeLod === 3 && n.lod === 2 && !hasSel) continue;
          if (hasSel && !hiNodes.has(i)) continue;
          const lodA = nodeLodAlpha(n, lodInfo, hasSel);
          if (lodA < 0.04) continue;
          const [sx, sy] = linWorldToScreen(n.x, n.y, cssW, cssH);
          if (sx < -24 || sx > cssW + 24 || sy < -24 || sy > cssH + 24) continue;
          visibleNodeCount += 1;
          if (cardSet.has(i)) continue;
          const baseCol = LIN_STAGE_COLORS[n.stage] || LIN_STAGE_COLORS[3];
          const isSel = i === linGraphState.selectedIdx;
          const isMatch = linGraphState.searchMatches.has(i);
          const rad = n.lod === 1 ? 10 : (n.lod === 2 ? 6.5 : 3.5);
          let alpha = 0.94 * lodA;
          if (hasSel && !hiNodes.has(i)) alpha *= 0.14;
          const rgb = isSel ? [239, 68, 68] : (isMatch ? [245, 158, 11] : [Math.round(baseCol[0] * 255), Math.round(baseCol[1] * 255), Math.round(baseCol[2] * 255)]);
          ctx.fillStyle = `rgba(${rgb[0]},${rgb[1]},${rgb[2]},${alpha})`;
          ctx.beginPath();
          ctx.arc(sx, sy, rad, 0, Math.PI * 2);
          ctx.fill();
        }
      }

      // 3. Unified Ontology Card+Icon Layer (L1, L2 & L3 all share identical world-anchored ontology card design - zero edge clamping on drag!)
      const lctx = labelCanvas.getContext("2d");
      if (lctx) {
        lctx.setTransform(dpr, 0, 0, dpr, 0, 0);
        lctx.clearRect(0, 0, cssW, cssH);

        // Draw crisp directional flow arrows on L1/L2/L3 cubic Bézier paths cleanly meeting card borders!
        const arrowLimit = lodInfo.activeLod === 3 ? 220 : 120;
        let arrowDrawn = 0;
        for (let i = 0; i < edges.length && arrowDrawn < arrowLimit; i += 1) {
          const e = edges[i];
          const eLod = Number(e[3] || 1);
          const isHi = hiEdges.has(i);
          if (eLod === 3 && !isHi && lodInfo.activeLod < 3) continue;
          if (eLod === 2 && lodInfo.activeLod === 3 && !isHi) continue;
          let lodA = eLod === 1 ? (1.0 - 0.55 * lodInfo.l2Alpha) : (eLod === 2 ? lodInfo.l2Alpha : lodInfo.l3Alpha);
          if (isHi) lodA = 1.0;
          if (lodA < 0.20) continue;
          const a = nodes[e[0]], b = nodes[e[1]];
          if (!a || !b) continue;
          // Strict endpoint-binding invariant: never draw a curve or arrowhead unless BOTH endpoints are rendered cards!
          if (!cardSet.has(a.idx) || !cardSet.has(b.idx)) continue;
          const [ax, ay] = linWorldToScreen(a.x, a.y, cssW, cssH);
          const [bx, by] = linWorldToScreen(b.x, b.y, cssW, cssH);
          if ((ax < -280 && bx < -280) || (ax > cssW + 280 && bx > cssW + 280) || (ay < -140 && by < -140) || (ay > cssH + 140 && by > cssH + 140)) continue;
          const aOff = linCardHalfWidth(a);
          const bOff = linCardHalfWidth(b) + 2;
          const horizClear = Math.abs(bx - ax) >= aOff + bOff + 10;
          const alpha = hasSel ? (isHi ? 0.92 : 0.06) : ((eLod === 1 ? 0.52 : (eLod === 2 ? 0.34 : 0.36)) * lodA);
          const strokeCol = isHi
            ? `rgba(14, 165, 233, ${alpha})`
            : (isDark ? `rgba(148, 163, 184, ${alpha})` : `rgba(71, 85, 105, ${alpha})`);
          if (horizClear) {
            const dir = bx >= ax ? 1 : -1;
            const sx0 = ax + dir * aOff;
            const ex0 = bx - dir * bOff;
            const dx = (ex0 - sx0) * 0.45;
            lctx.save();
            lctx.strokeStyle = strokeCol;
            lctx.fillStyle = strokeCol;
            lctx.lineWidth = isHi ? 2.2 : (eLod === 1 ? 1.55 : 1.15);
            lctx.beginPath();
            lctx.moveTo(sx0, ay);
            lctx.bezierCurveTo(sx0 + dx, ay, ex0 - dx, by, ex0, by);
            lctx.stroke();
            lctx.beginPath();
            lctx.moveTo(ex0, by);
            lctx.lineTo(ex0 - dir * 7, by - 3.6);
            lctx.lineTo(ex0 - dir * 7, by + 3.6);
            lctx.closePath();
            lctx.fill();
            lctx.restore();
            arrowDrawn += 1;
          } else {
            // Avoid piling vertical arrows across stacked same-stage L1 hubs or across distant non-adjacent cards.
            if (a.lod === 1 && b.lod === 1 && a.stage === b.stage) continue;
            const aHalfH = linCardHalfHeight(a);
            const bHalfH = linCardHalfHeight(b) + 2;
            const vGap = Math.abs(by - ay);
            if (vGap < aHalfH + bHalfH + 8 || vGap > 140) continue;
            const vDir = by >= ay ? 1 : -1;
            const sy0 = ay + vDir * aHalfH;
            const ey0 = by - vDir * bHalfH;
            const dy = (ey0 - sy0) * 0.45;
            lctx.save();
            lctx.strokeStyle = strokeCol;
            lctx.fillStyle = strokeCol;
            lctx.lineWidth = isHi ? 2.2 : (eLod === 1 ? 1.55 : 1.15);
            lctx.beginPath();
            lctx.moveTo(ax, sy0);
            lctx.bezierCurveTo(ax, sy0 + dy, bx, ey0 - dy, bx, ey0);
            lctx.stroke();
            lctx.beginPath();
            lctx.moveTo(bx, ey0);
            lctx.lineTo(bx - 3.6, ey0 - vDir * 7);
            lctx.lineTo(bx + 3.6, ey0 - vDir * 7);
            lctx.closePath();
            lctx.fill();
            lctx.restore();
            arrowDrawn += 1;
          }
        }

        const themePal = getGovCanvasThemePalette();
        // When zoomed into L2/L3, draw subtle neutral dashed parent-group envelopes behind sibling cards so split lineage stays predictable.
        if (lodInfo.activeLod >= 2) {
          const groupBoxes = new Map();
          for (let k = 0; k < stableCards.length; k += 1) {
            const cNode = nodes[stableCards[k]];
            if (!cNode || cNode.lod !== lodInfo.activeLod || cNode.parentIdx < 0) continue;
            const [csx, csy] = linWorldToScreen(cNode.x, cNode.y, cssW, cssH);
            const cDim = linCardDims(cNode);
            const x0 = Math.round(csx - cDim.w / 2);
            const y0 = Math.round(csy - cDim.h / 2);
            const x1 = x0 + cDim.w;
            const y1 = y0 + cDim.h;
            if (x1 < -12 || x0 > cssW + 12 || y1 < -12 || y0 > cssH + 12) continue;
            let gb = groupBoxes.get(cNode.parentIdx);
            if (!gb) {
              gb = { minX: x0, minY: y0, maxX: x1, maxY: y1, visibleCount: 0 };
              groupBoxes.set(cNode.parentIdx, gb);
            }
            gb.minX = Math.min(gb.minX, x0);
            gb.minY = Math.min(gb.minY, y0);
            gb.maxX = Math.max(gb.maxX, x1);
            gb.maxY = Math.max(gb.maxY, y1);
            gb.visibleCount += 1;
          }
          const drawnEnvelopes = [];
          for (const [pIdx, gb] of groupBoxes.entries()) {
            const pNode = nodes[pIdx];
            if (!pNode || gb.visibleCount < 2) continue;
            const gx = gb.minX - 12;
            const gy = gb.minY - 26;
            const gw = (gb.maxX - gb.minX) + 24;
            const gh = (gb.maxY - gb.minY) + 36;
            if (gw > cssW * 0.86 && gh > cssH * 0.86) continue;
            const overlapsHeavy = drawnEnvelopes.some((o) => {
              const ix = Math.max(0, Math.min(gx + gw, o.x + o.w) - Math.max(gx, o.x));
              const iy = Math.max(0, Math.min(gy + gh, o.y + o.h) - Math.max(gy, o.y));
              return ix * iy > Math.min(gw * gh, o.w * o.h) * 0.35;
            });
            if (overlapsHeavy) continue;
            drawnEnvelopes.push({ x: gx, y: gy, w: gw, h: gh });
            const totalKids = (linGraphState.childrenByParent.get(pIdx) || []).length;
            lctx.save();
            lctx.fillStyle = isDark ? "rgba(148, 163, 184, 0.05)" : "rgba(15, 23, 42, 0.025)";
            lctx.strokeStyle = isDark ? "rgba(148, 163, 184, 0.28)" : "rgba(100, 116, 139, 0.26)";
            lctx.lineWidth = 1;
            lctx.setLineDash([4, 4]);
            lctx.beginPath();
            lctx.roundRect ? lctx.roundRect(gx, gy, gw, gh, 9) : lctx.rect(gx, gy, gw, gh);
            lctx.fill();
            lctx.stroke();
            lctx.setLineDash([]);
            lctx.font = '600 12px -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif';
            lctx.fillStyle = themePal.textSoft;
            lctx.textBaseline = "middle";
            const envLbl = fitCanvasText(lctx, `${pNode.label} · 분할 ${gb.visibleCount}/${totalKids}`, Math.max(80, gw - 20));
            const lblW = Math.ceil(lctx.measureText(envLbl).width);
            let lblX = gx + 10;
            let lblY = gy + 13;
            const hitsAnyCard = (rx0, ry0, rx1, ry1) => {
              if (rx1 > cssW - 345 && ry0 < 58) return true;
              for (let m = 0; m < stableCards.length; m += 1) {
                const cn = nodes[stableCards[m]];
                if (!cn || cn.parentIdx === pIdx) continue;
                const [msx, msy] = linWorldToScreen(cn.x, cn.y, cssW, cssH);
                const md = linCardDims(cn);
                const cx0 = msx - md.w / 2 - 4, cy0 = msy - md.h / 2 - 4;
                const cx1 = msx + md.w / 2 + 8, cy1 = msy + md.h / 2 + 8;
                if (rx0 < cx1 && rx1 > cx0 && ry0 < cy1 && ry1 > cy0) return true;
              }
              return false;
            };
            if (hitsAnyCard(lblX, gy, lblX + lblW, gy + 24)) {
              const rightX = gx + gw - lblW - 10;
              if (rightX >= gx + 10 && !hitsAnyCard(rightX, gy, rightX + lblW, gy + 24)) {
                lblX = rightX;
              } else if (gx + gw + 10 + lblW < cssW - 12 && !hitsAnyCard(gx + gw + 8, gy + 8, gx + gw + 10 + lblW, gy + 28)) {
                lblX = gx + gw + 10;
                lblY = gy + 18;
              } else {
                lblY = gy + gh + 12;
              }
            }
            lctx.fillText(envLbl, lblX, lblY);
            lctx.restore();
          }
        }

        linGraphState.renderedCards = [];
        const drawOntologyStyleCard = (n, alphaMult) => {
          const [sx, sy] = linWorldToScreen(n.x, n.y, cssW, cssH);
          const dim = linCardDims(n);
          const boxW = dim.w;
          const boxH = dim.h;
          // Pure world-anchored screen position (NO viewport clamping or side-flipping so cards move 1:1 with edges during drag!)
          const bx = Math.round(sx - boxW / 2);
          const by = Math.round(sy - boxH / 2);
          if (bx + boxW < -12 || bx > cssW + 12 || by + boxH < -12 || by > cssH + 12) return false;

          const isL1 = n.lod === 1;
          const isL2 = n.lod === 2;
          const isSel = n.idx === linGraphState.selectedIdx;
          const isHov = n.idx === linGraphState.hoveredIdx;
          const childKids = linGraphState.childrenByParent.get(n.idx) || [];
          const childCount = childKids.length;
          const isExpandableGroup = childCount > 0;
          const baseCol = LIN_STAGE_COLORS[n.stage] || LIN_STAGE_COLORS[3];
          const dotRgb = `rgb(${Math.round(baseCol[0] * 255)},${Math.round(baseCol[1] * 255)},${Math.round(baseCol[2] * 255)})`;

          linGraphState.renderedCards.push({ idx: n.idx, x0: bx, y0: by, x1: bx + boxW, y1: by + boxH });

          lctx.save();
          const cardAlpha = Math.max(0.18, Math.min(1, alphaMult));

          // Stacked-deck silhouette on expandable parent cards (L1/L2) so zoom-split behavior is immediately anticipated.
          if (isExpandableGroup) {
            const nearSplit = (isL1 && linGraphState.zoom > 1.25) || (isL2 && linGraphState.zoom > 2.35);
            const step = nearSplit ? 4 : 3;
            const layers = childCount >= 4 ? 2 : 1;
            for (let ly = layers; ly >= 1; ly -= 1) {
              const off = ly * step;
              lctx.save();
              lctx.globalAlpha = cardAlpha * (ly === 2 ? 0.55 : 0.78);
              lctx.fillStyle = themePal.cardBg;
              lctx.strokeStyle = themePal.hairline;
              lctx.lineWidth = 1;
              lctx.beginPath();
              lctx.roundRect ? lctx.roundRect(bx + off, by + off, boxW, boxH, 7) : lctx.rect(bx + off, by + off, boxW, boxH);
              lctx.fill();
              lctx.stroke();
              lctx.restore();
            }
          }

          lctx.globalAlpha = cardAlpha;
          lctx.fillStyle = themePal.cardBg;
          lctx.strokeStyle = (isSel || isHov) ? themePal.accent : themePal.hairline;
          lctx.lineWidth = (isSel || isHov) ? 1.8 : 1;
          lctx.beginPath();
          lctx.roundRect ? lctx.roundRect(bx, by, boxW, boxH, 7) : lctx.rect(bx, by, boxW, boxH);
          lctx.fill();
          lctx.stroke();

          // Consistent status/stage dot top-right across L1, L2 & L3 (matching Ontology Instance card!)
          lctx.fillStyle = dotRgb;
          lctx.beginPath();
          lctx.arc(bx + boxW - 10, by + 10, 3.5, 0, Math.PI * 2);
          lctx.fill();

          // Consistent official Azure/Domain SVG icon on left across L1, L2 & L3
          const icoSz = isL1 ? 22 : 18;
          const img = getLineageIconImg(n);
          if (img) {
            lctx.drawImage(img, bx + 9, by + Math.round((boxH - icoSz) / 2), icoSz, icoSz);
          } else {
            lctx.fillStyle = dotRgb;
            lctx.beginPath();
            lctx.arc(bx + 9 + icoSz / 2, by + boxH / 2, icoSz / 3, 0, Math.PI * 2);
            lctx.fill();
          }

          const tx = bx + 9 + icoSz + 8;
          const maxTextW = Math.max(60, boxW - (9 + icoSz + 8 + 18));
          lctx.fillStyle = themePal.text;
          lctx.font = isL1
            ? '700 12.5px -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif'
            : '600 12px -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif';
          lctx.textBaseline = "middle";
          lctx.fillText(fitCanvasText(lctx, n.label, maxTextW), tx, by + (isL1 ? 19 : 16));

          // Compact neutral split-preview pill on bottom-right of expandable cards (⊞ N유형 / ⊞ N개)
          let pillReserve = 0;
          if (isExpandableGroup) {
            const unit = isL1 ? (n.stage === 4 ? "항목" : "유형") : "개";
            const pillTxt = `⊞ ${childCount}${unit}`;
            lctx.font = '600 12px -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif';
            const tw = Math.ceil(lctx.measureText(pillTxt).width);
            const pw = tw + 12;
            const ph = 18;
            const px = bx + boxW - pw - 8;
            const py = by + (isL1 ? 30 : 23);
            lctx.save();
            lctx.fillStyle = isDark ? "rgba(148, 163, 184, 0.14)" : "rgba(15, 23, 42, 0.05)";
            lctx.strokeStyle = themePal.hairline;
            lctx.lineWidth = 1;
            lctx.beginPath();
            lctx.roundRect ? lctx.roundRect(px, py, pw, ph, 9) : lctx.rect(px, py, pw, ph);
            lctx.fill();
            lctx.stroke();
            lctx.fillStyle = themePal.textSoft;
            lctx.textBaseline = "middle";
            lctx.fillText(pillTxt, px + 6, py + ph / 2);
            lctx.restore();
            pillReserve = pw + 8;
          }

          const typeTxt = linGraphState.types[n.typeIdx] || "";
          const subRaw = isExpandableGroup
            ? `${Number(n.count).toLocaleString("ko-KR")}건`
            : (n.count > 1
              ? `${Number(n.count).toLocaleString("ko-KR")}건 · ${typeTxt}`
              : (n.rg ? `${typeTxt} · ${n.rg}` : typeTxt));
          lctx.fillStyle = themePal.textSoft;
          lctx.font = '500 12px -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif';
          lctx.fillText(fitCanvasText(lctx, subRaw, Math.max(44, maxTextW - pillReserve)), tx, by + (isL1 ? 39 : 32));
          lctx.restore();
          return true;
        };

        for (let k = stableCards.length - 1; k >= 0; k -= 1) {
          const idx = stableCards[k];
          if (idx === linGraphState.selectedIdx || idx === linGraphState.hoveredIdx) continue;
          const n = nodes[idx];
          if (n) drawOntologyStyleCard(n, nodeLodAlpha(n, lodInfo, hasSel));
        }
        if (linGraphState.hoveredIdx >= 0 && linGraphState.hoveredIdx !== linGraphState.selectedIdx) {
          const hn = nodes[linGraphState.hoveredIdx];
          if (hn) drawOntologyStyleCard(hn, 1.0);
        }
        if (linGraphState.selectedIdx >= 0) {
          const sn = nodes[linGraphState.selectedIdx];
          if (sn) drawOntologyStyleCard(sn, 1.0);
        }
      }

      linGraphState.lastRenderMs = Math.max(0.1, performance.now() - t0);
      const badge = document.getElementById("linWebglStatsBadge");
      if (badge) {
        const pct = Math.round(linGraphState.zoom * 100);
        setBadgeEl(
          badge,
          "live",
          `${lodInfo.label} · ${pct}% · 표시 ${visibleNodeCount.toLocaleString("ko-KR")} / ${nodes.length.toLocaleString("ko-KR")}개 노드`,
          true
        );
      }
    }

    function pickLineageNodeAt(sx, sy, _w, _h) {
      // Strictly hit-test only active cards rendered in the current frame so hidden/culled/inactive LOD nodes never capture cursor focus.
      const cards = linGraphState.renderedCards || [];
      const hasSel = linGraphState.selectedIdx >= 0;
      const hiNodes = linGraphState.highlightNodes;
      for (let i = cards.length - 1; i >= 0; i -= 1) {
        const c = cards[i];
        if (hasSel && !hiNodes.has(c.idx)) continue;
        if (sx >= c.x0 && sx <= c.x1 && sy >= c.y0 && sy <= c.y1) return c.idx;
      }
      return -1;
    }

