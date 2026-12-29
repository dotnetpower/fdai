    /* ── 9b. Ontology 5-View Engine (Instance, Knowledge, Lineage, Schema, Semantic) */
    function isGovChangeRecord(node) { return /^(arm\.resourcechange\.|inventory\.delta$)/i.test(String(node?.resource_type || "")); }

    /** Name of the subscription a resource is in. The row is hidden for what is in no subscription. */
    function setGovInspectorSubscription(scope, ref) {
      const el = scope?.querySelector("[data-ginsp-sub]");
      if (!el) return;
      const name = ref ? window.FdaiParts?.where?.subscription(ref) || "" : "";
      el.textContent = name;
      el.closest(".insp-kv").hidden = !name;
    }

    function getOntologyInspectorAside() {
      const byId = document.getElementById("ontoDetailInspector");
      if (byId) return byId;
      const panel = document.querySelector('.panel-view[data-panel-id="ontology"]');
      return panel?.querySelector('[data-onto-grid] aside.wb-col-inspector')
        || document.querySelector('body > aside.wb-col-inspector[data-onto-inspector="1"]')
        || document.querySelector('body > aside.wb-col-inspector.is-float-open');
    }

    function syncOntologyInspectorSummary(info) {
      if (!info) return;
      const inspScope = getOntologyInspectorAside()
        || document.querySelector('.panel-view[data-panel-id="ontology"] [data-onto-grid]');
      if (!inspScope) return;
      const setF = (sel, val) => {
        const el = inspScope.querySelector(sel);
        if (el && val != null && String(val).trim() !== "") el.textContent = String(val);
      };
      setGovInspectorTitle(inspScope, info.name);
      setGovInspectorSummary(inspScope, info.note);
      const setKey = (id, val) => { const el = inspScope.querySelector(`#${id}`); if (el && val) el.textContent = val; };
      setKey("ontoInspTypeKey", info.typeKey || "분류");
      setKey("ontoInspStatusKey", info.statusKey || "정의 버전");
      setKey("ontoInspLineageKey", info.lineageKey || "연결");
      setF("[data-ginsp-type]", info.type);
      setF("[data-ginsp-status]", info.status);
      setF("[data-ginsp-lineage]", info.lineage);
      setGovInspectorSubscription(inspScope, "");
      // A concept has no state, rule results or history of its own, so those tabs stay closed.
      const tabsCard = inspScope.querySelector(".onto-insp-tabs-card");
      if (tabsCard) tabsCard.style.display = "none";
      const oldTech = inspScope.querySelector("#ontoInstTechDetails");
      if (oldTech) oldTech.remove();
      renderInspectorTechDetails(inspScope.querySelector("[data-ginsp-type]")?.closest(".insp-card"), info.techRows, "ontoInstTechDetails");
      if (info.clearSecondaryTabs !== false) {
        ["#ontoInspGovBody", "#ontoInspHistoryBody", "#ontoInspActionsBody"].forEach((sel) => {
          const box = inspScope.querySelector(sel);
          if (box) {
            clearEl(box);
            box.appendChild(mkEl("div", { className: "cell-muted", style: "font-size:12px;padding:6px 2px" }, "표준 온톨로지 개념 요약 뷰입니다. 개별 리소스 인스턴스를 선택하면 상세 관측 항목이 표시됩니다."));
          }
        });
      }
    }

    function updateOntologyInspectorForNode(nodeObj, opts) {
      const panel = document.querySelector('.panel-view[data-panel-id="ontology"]');
      const ontoGrid = panel?.querySelector("[data-onto-grid]");
      const inspAside = getOntologyInspectorAside();
      const inspScope = inspAside || ontoGrid;
      if (!inspScope || !nodeObj) return;
      window.__ontoSelectedNodeObj = nodeObj;

      const ontoNeighborsBtn = inspScope.querySelector("#ontoExportNeighborsCsvBtn");
      if (ontoNeighborsBtn && !ontoNeighborsBtn.dataset.ontoCsvWired) {
        ontoNeighborsBtn.dataset.ontoCsvWired = "1";
        ontoNeighborsBtn.addEventListener("click", () => {
          const st = window.__onto3ZoneState || null;
          const center = st?.center || window.__ontoSelectedNodeObj || {};
          const rows = [["방향", "중심 리소스", "이웃 리소스", "리소스 유형", "관계 유형", "위치"]];
          const cName = String(center.display_name || center.name || shortRefName(center.id || ""));
          (Array.isArray(st?.incoming) ? st.incoming : []).forEach((n) => {
            rows.push(["유입", cName, String(n.display_name || n.name || shortRefName(n.id)), hResourceType(n.resource_type || n.object_type || "Resource"), hLinkType(n.link_type || n.relation || "linked"), String(n.location || "global")]);
          });
          (Array.isArray(st?.outgoing) ? st.outgoing : []).forEach((n) => {
            rows.push(["유출", cName, String(n.display_name || n.name || shortRefName(n.id)), hResourceType(n.resource_type || n.object_type || "Resource"), hLinkType(n.link_type || n.relation || "linked"), String(n.location || "global")]);
          });
          if (rows.length === 1) {
            rows.push(["선택 노드", cName, "-", hResourceType(center.resource_type || center.object_type || "Resource"), "이웃 미수집", String(center.location || "global")]);
          }
          govExportRowsCsv(rows, `ontology-neighbors-${cName || "node"}.csv`, ontoNeighborsBtn);
        });
      }
      const ontoCopyJsonBtn = inspScope.querySelector("#ontoCopyNodeJsonBtn");
      if (ontoCopyJsonBtn && !ontoCopyJsonBtn.dataset.ontoJsonWired) {
        ontoCopyJsonBtn.dataset.ontoJsonWired = "1";
        ontoCopyJsonBtn.addEventListener("click", () => {
          const cur = window.__ontoSelectedNodeObj || {};
          const exp = window.__ontoExploreLatest || null;
          govCopyJsonSafe({
            id: cur.id || "",
            name: cur.display_name || cur.name || "",
            resource_type: cur.resource_type || cur.object_type || "",
            location: cur.location || "global",
            resource_group: cur.resource_group || "",
            status: cur.operational_state || cur.status || "",
            revision: cur.revision ?? 1,
            governance_context: exp?.governance_context || null,
            incoming_count: Array.isArray(window.__onto3ZoneState?.incoming) ? window.__onto3ZoneState.incoming.length : null,
            outgoing_count: Array.isArray(window.__onto3ZoneState?.outgoing) ? window.__onto3ZoneState.outgoing.length : null
          }, "온톨로지 노드 상세 JSON", ontoCopyJsonBtn);
        });
      }
      const ontoJsonlBtn = inspScope.querySelector("#ontoExportJsonlBtn");
      if (ontoJsonlBtn && !ontoJsonlBtn.dataset.ontoJsonlWired) {
        ontoJsonlBtn.dataset.ontoJsonlWired = "1";
        ontoJsonlBtn.addEventListener("click", () => {
          const st = window.__onto3ZoneState || null;
          const center = st?.center || window.__ontoSelectedNodeObj || {};
          const cId = String(center.id || "");
          const recs = [{
            kind: "center_node",
            id: cId,
            name: center.display_name || center.name || shortRefName(cId),
            resource_type: center.resource_type || center.object_type || "",
            location: center.location || "global",
            status: center.operational_state || center.status || ""
          }];
          (Array.isArray(st?.incoming) ? st.incoming : []).forEach((n) => {
            recs.push({ kind: "incoming_relation", center_id: cId, id: n.id, name: n.display_name || n.name, resource_type: n.resource_type || n.object_type, relation: n.link_type || n.relation || "linked" });
          });
          (Array.isArray(st?.outgoing) ? st.outgoing : []).forEach((n) => {
            recs.push({ kind: "outgoing_relation", center_id: cId, id: n.id, name: n.display_name || n.name, resource_type: n.resource_type || n.object_type, relation: n.link_type || n.relation || "linked" });
          });
          govExportJsonlSafe(recs, `ontology-snapshot-${shortRefName(cId || "node")}.jsonl`, ontoJsonlBtn);
        });
      }
      const ontoBriefBtn = inspScope.querySelector("#ontoCopyBriefBtn");
      if (ontoBriefBtn && !ontoBriefBtn.dataset.ontoBriefWired) {
        ontoBriefBtn.dataset.ontoBriefWired = "1";
        ontoBriefBtn.addEventListener("click", () => {
          const st = window.__onto3ZoneState || null;
          const cur = window.__ontoSelectedNodeObj || st?.center || {};
          const exp = window.__ontoExploreLatest || null;
          const inCnt = Array.isArray(st?.incoming) ? st.incoming.length : null;
          const outCnt = Array.isArray(st?.outgoing) ? st.outgoing.length : null;
          const govCtx = exp?.governance_context || null;
          const md = [
            `## 온톨로지 노드 브리핑 · ${cur.display_name || cur.name || shortRefName(cur.id || "미선택")}`,
            `- 유형: ${hResourceType(cur.resource_type || cur.object_type || "Resource")} (${cur.location || "global"})`,
            `- 상태: ${cur.operational_state || cur.status || "미측정"}`,
            `- 관계: 유입 ${inCnt != null ? `${inCnt}건` : "미측정"} · 유출 ${outCnt != null ? `${outCnt}건` : "미측정"}`,
            govCtx && govCtx.evaluated
              ? `- 규칙 평가: 위반 ${govCtx.violated_count || 0}건 · 준수 ${govCtx.compliant_count || 0}건 · 보류 ${govCtx.abstained_count || 0}건`
              : "- 규칙 평가: 미측정",
            `- 경계: 의미 검증 전용 (실행 권한 부여 없음)`
          ].join("\n");
          govCopyMarkdownSafe(md, "온톨로지 현재 뷰 브리핑", ontoBriefBtn);
        });
      }
      const ontoChkBtn = inspScope.querySelector("#ontoChecklistBtn");
      if (ontoChkBtn && !ontoChkBtn.dataset.ontoChkWired) {
        ontoChkBtn.dataset.ontoChkWired = "1";
        ontoChkBtn.addEventListener("click", () => {
          const cur = window.__ontoSelectedNodeObj || window.__onto3ZoneState?.center || {};
          const nmTxt = cur.display_name || cur.name || shortRefName(cur.id || "리소스");
          const exp = window.__ontoExploreLatest || null;
          const vCnt = exp?.governance_context?.evaluated ? Number(exp.governance_context.violated_count || 0) : null;
          govAddChecklistItem(
            `[온톨로지 이상 점검] ${nmTxt} (${cur.operational_state || cur.status || "상태 확인"}${vCnt ? ` · 규칙 위반 ${vCnt}건` : ""})`,
            { node_id: cur.id || "", resource_type: cur.resource_type || "", violated_count: vCnt },
            ontoChkBtn
          );
        });
      }

      const rtRaw = String(nodeObj.resource_type || nodeObj.object_type || "Resource");
      const nm = hDisplayName(nodeObj.display_name || nodeObj.name || shortRefName(nodeObj.id), rtRaw);
      const rtKo = nodeObj.resource_type_ko || hResourceType(rtRaw);
      const rawIdStr = String(nodeObj.id || "");
      const rgFromId = (rawIdStr.match(/\/(?:resource-group|resourcegroups)\/([^/]+)/i) || [])[1] || "";
      const subFromId = (rawIdStr.match(/^(scope-[^/]+)|\/subscriptions\/([^/]+)/i) || [])[1] || (rawIdStr.match(/\/subscriptions\/([^/]+)/i) || [])[1] || "";
      const rg = String(nodeObj.resource_group || rgFromId || "");
      const sub = String(nodeObj.subscription || subFromId || "");
      const loc = String(nodeObj.location || "");
      const rev = nodeObj.revision ?? 1;
      const isCenter = Boolean(opts && opts.isCenter);
      const exploreNow = opts?.exploreData || window.__ontoExploreLatest || null;
      const ownExplore = exploreNow?.root?.id && exploreNow.root.id === nodeObj.id ? exploreNow : null;
      const recNow = ownExplore?.recorded_state || null;
      const zoneNow = isCenter && window.__onto3ZoneState?.center?.id === nodeObj.id ? window.__onto3ZoneState : null;
      const relKoNow = !isCenter && nodeObj.link_type ? hLinkType(nodeObj.link_type) : "";

      const setF = (sel, v) => { const el = inspScope.querySelector(sel); if (el) el.textContent = String(v); };
      setGovInspectorTitle(inspScope, nm);
      // A change is a fact of the past: it has no current state and does not go out of date.
      const isChange = isGovChangeRecord(nodeObj);
      setGovInspectorSummary(inspScope, isChange ? "연결된 리소스에 있었던 변경의 기록입니다." : govOntoSummaryKo({
        state: govStateKo(recNow?.operational?.value || nodeObj.operational_state) || govStateKo(recNow?.provisioning?.value || nodeObj.provisioning_state || nodeObj.status),
        incoming: zoneNow ? zoneNow.incoming.length : null,
        outgoing: zoneNow ? zoneNow.outgoing.length : null,
        relation: relKoNow,
        center: hDisplayName(window.__onto3ZoneState?.center?.display_name || window.__onto3ZoneState?.center?.name || "", String(window.__onto3ZoneState?.center?.resource_type || "Resource")),
        violated: ownExplore?.governance_context?.evaluated ? ownExplore.governance_context.violated_count : null,
        stale: recNow?.stale,
        ago: govAgoKo(recNow?.freshness_seconds)
      }) || `${rtKo} 리소스입니다. 상태와 연결 정보는 아직 수집되지 않았습니다.`);
      const setKey = (id, val) => { const el = inspScope.querySelector(`#${id}`); if (el) el.textContent = val; };
      setKey("ontoInspTypeKey", "리소스 유형");
      setKey("ontoInspStatusKey", "위치");
      setKey("ontoInspLineageKey", "리소스 그룹");
      setGovInspectorSubscription(inspScope, nodeObj.id || nodeObj.subscription);
      setF("[data-ginsp-type]", rtKo);
      setF("[data-ginsp-status]", loc === "global" ? "지역 구분 없음" : (loc || "기록 없음"));
      setF("[data-ginsp-lineage]", /^(?:scope-|[0-9a-f]{8}-)/i.test(rg) || !rg ? "기록 없음" : rg);
      const tabsCard = inspScope.querySelector(".onto-insp-tabs-card");
      if (tabsCard) tabsCard.style.display = "";
      inspScope.querySelector("#ontoInstTechDetails")?.remove();
      const noteCard = inspScope.querySelector("[data-ginsp-note]")?.closest(".insp-card");
      renderInspectorTechDetails(noteCard, [
        ["원본 리소스 ID", nodeObj.id || nm]
      ], "ontoInstTechDetails");
      const tlTitle = document.getElementById("ontoInstTimelineTitle");
      if (tlTitle && (nodeObj.updated_at || nodeObj.last_seen)) {
        tlTitle.textContent = `최근 기록 (기준 시각: ${hTimestamp(nodeObj.updated_at || nodeObj.last_seen)})`;
      }
      renderOntologyInspectorTabs(nodeObj, opts?.exploreData || window.__ontoExploreLatest || null, isCenter);

      // Add/update "이 리소스를 가운데에 놓고 보기" button when selecting a side neighbor node
      const drillCard = inspScope.querySelector('a[href*="/governance/architecture"]')?.closest(".insp-card");
      if (drillCard) {
        let pivotBtn = drillCard.querySelector("#ontoPivotCenterBtn");
        if (!isCenter && nodeObj.id) {
          if (!pivotBtn) {
            pivotBtn = mkEl("button", { type: "button", className: "insp-action-item", id: "ontoPivotCenterBtn" });
            pivotBtn.appendChild(mkEl("span", null, "이 리소스를 가운데에 놓고 보기"));
            pivotBtn.appendChild(mkEl("span", null, "→"));
            drillCard.insertBefore(pivotBtn, drillCard.children[1] || null);
          }
          if (pivotBtn.__fdaiClickHandler) pivotBtn.removeEventListener("click", pivotBtn.__fdaiClickHandler);
          pivotBtn.__fdaiClickHandler = () => {
            if (activeGovernancePanelId() === "ontology") selSetItem(nodeObj.id);
            loadLiveOntologyExplore(nodeObj.id);
          };
          pivotBtn.addEventListener("click", pivotBtn.__fdaiClickHandler);
          pivotBtn.hidden = false;
        } else if (pivotBtn) {
          pivotBtn.hidden = true;
        }
      }

      const archLink = inspScope.querySelector('a[href*="/governance/architecture"]');
      if (archLink && nodeObj.id) archLink.setAttribute("href", selBuildUrl("architecture", nodeObj.id));
      const blastLink = inspScope.querySelector('a[href*="/governance/blast-radius"]');
      if (blastLink && nodeObj.id) blastLink.setAttribute("href", selBuildUrl("blast-radius", nodeObj.id));

      shimmerBorder(inspScope.querySelector(".insp-card"), 900);
    }

    function statusDotColorForNode(it, govCtx, recState) {
      if (govCtx && Number(govCtx.violated_count || 0) > 0) return "var(--sig-sec)";
      const op = String(it?.operational_state || recState?.operational?.value || "").toLowerCase();
      const av = String(it?.availability_state || recState?.availability?.value || "").toLowerCase();
      const pr = String(it?.provisioning_state || it?.status || recState?.provisioning?.value || "").toLowerCase();
      const primary = op || (av && av !== "unknown" ? av : "") || pr;
      if (/(fail|error|unhealthy|degraded|violated|critical|unavailable)/.test(primary)) return "var(--sig-sec)";
      if (/(stopped|deallocat|warn|pending|abstain|updating)/.test(primary)) return "var(--sig-human)";
      if (recState && recState.stale) return "var(--sig-sre)";
      if (/(running|succeeded|healthy|available|ok|active|compliant)/.test(primary)) return "var(--sig-live)";
      if (govCtx && govCtx.evaluated && Number(govCtx.compliant_count || 0) > 0) return "var(--sig-live)";
      return "var(--cs-text-soft)";
    }

    function activateOntoInspTab(tabKey) {
      const aside = getOntologyInspectorAside();
      if (!aside) return;
      const key = String(tabKey || "state");
      aside.querySelectorAll("[data-onto-insp-tab]").forEach((b) => {
        const on = b.getAttribute("data-onto-insp-tab") === key;
        b.classList.toggle("is-active", on);
        b.setAttribute("aria-selected", String(on));
      });
      aside.querySelectorAll("[data-onto-insp-pane]").forEach((p) => {
        p.hidden = p.getAttribute("data-onto-insp-pane") !== key;
      });
      if (!applyingGovernanceUrlState && window.FdaiUrlState && activeGovernancePanelId() === "ontology") {
        window.FdaiUrlState.set({ insp_tab: key === "state" ? null : key });
      }
    }

    function renderOntologyInspectorTabs(nodeObj, exploreData, isCenter) {
      const aside = getOntologyInspectorAside();
      if (!aside) return;
      if (!aside.dataset.ontoTabsWired) {
        aside.dataset.ontoTabsWired = "1";
        const tabBtns = Array.from(aside.querySelectorAll("[data-onto-insp-tab]"));
        tabBtns.forEach((btn, idx) => {
          btn.addEventListener("click", () => {
            activateOntoInspTab(btn.getAttribute("data-onto-insp-tab") || "state");
          });
          btn.addEventListener("keydown", (ev) => {
            if (!["ArrowRight", "ArrowLeft", "Home", "End"].includes(ev.key)) return;
            ev.preventDefault();
            let nextIdx = idx;
            if (ev.key === "ArrowRight") nextIdx = (idx + 1) % tabBtns.length;
            else if (ev.key === "ArrowLeft") nextIdx = (idx - 1 + tabBtns.length) % tabBtns.length;
            else if (ev.key === "Home") nextIdx = 0;
            else if (ev.key === "End") nextIdx = tabBtns.length - 1;
            const target = tabBtns[nextIdx];
            if (target) {
              activateOntoInspTab(target.getAttribute("data-onto-insp-tab") || "state");
              target.focus();
            }
          });
        });
      }
      const isEn = isGovEnglishLocale();
      const isSameRoot = isCenter || (exploreData?.root?.id && nodeObj?.id === exploreData.root.id);
      const rec = isSameRoot ? (exploreData?.recorded_state || null) : null;
      const keyProps = isSameRoot && Array.isArray(exploreData?.key_properties) ? exploreData.key_properties : [];
      const govCtx = isSameRoot ? (exploreData?.governance_context || null) : null;
      const acts = isSameRoot && Array.isArray(exploreData?.applicable_actions) ? exploreData.applicable_actions : [];
      const recentAct = isSameRoot && Array.isArray(exploreData?.recent_activity) ? exploreData.recent_activity : [];

      const mkRow = (label, val, tone) => {
        const r = mkEl("div", { className: "onto-insp-row" });
        r.appendChild(mkEl("span", { className: "cell-muted" }, label));
        if (tone) {
          r.appendChild(mkStatusInline(tone, String(val)));
        } else {
          r.appendChild(mkEl("strong", { style: "text-align:right;word-break:break-all" }, String(val)));
        }
        return r;
      };

      // Tab 1: State & Properties (3-Axis Recorded State + Freshness + Key Properties)
      const stBody = document.getElementById("ontoInspStateBody");
      if (stBody) {
        clearEl(stBody);
        const opVal = rec?.operational?.value || nodeObj?.operational_state || null;
        const avVal = rec?.availability?.value || nodeObj?.availability_state || null;
        const prVal = rec?.provisioning?.value || nodeObj?.provisioning_state || nodeObj?.status || null;
        const isChange = isGovChangeRecord(nodeObj);
        const stateTone = (v) => {
          if (!v) return "neutral";
          const low = String(v).toLowerCase();
          if (/(fail|error|unhealthy|degraded|unavailable)/.test(low)) return "sec";
          if (/(stopped|deallocat|warn|pending|updating)/.test(low)) return "human";
          if (low === "unknown") return "neutral";
          return "live";
        };
        (isChange ? [] : [["실행 상태", opVal], ["가용성", avVal], ["배포 상태", prVal]]).forEach(([label, val]) => {
          const word = govStateKo(val);
          if (word) stBody.appendChild(mkRow(label, word, stateTone(val)));
        });
        if (rec) {
          const old = rec.stale && !isChange;
          stBody.appendChild(mkRow(isChange ? "기록한 때" : "마지막 확인", `${govAgoKo(rec.freshness_seconds) || "미측정"}${old ? " · 오래된 값" : ""}`, isChange ? null : old ? "sre" : "live"));
          stBody.appendChild(mkRow("수집한 곳", hActor(rec.source_identity || "fdai.pantheon.huginn")));
        }
        if (keyProps.length) {
          keyProps.forEach((kp) => {
            stBody.appendChild(mkRow(isEn ? (kp.key_en || kp.key_ko) : kp.key_ko, kp.value, kp.tone && kp.tone !== "neutral" ? kp.tone : null));
          });
        }
        const z3 = isSameRoot ? window.__onto3ZoneState : null;
        if (z3 && (z3.incoming?.length || z3.outgoing?.length)) {
          const nbSec = mkEl("div", { className: "onto-insp-rule-section", style: "margin-top:8px" });
          nbSec.appendChild(mkEl("div", { className: "onto-insp-subhead" }, isEn
            ? `Direct Neighbors (${z3.incoming.length} in · ${z3.outgoing.length} out)`
            : `직접 연결된 리소스 (들어옴 ${z3.incoming.length} · 나감 ${z3.outgoing.length})`));
          const chipWrap = mkEl("div", { className: "gov-chip-wrap" });
          const neighbors = [
            ...z3.incoming.slice(0, 3).map((n) => ({ n, dir: "◀" })),
            ...z3.outgoing.slice(0, 3).map((n) => ({ n, dir: "▶" }))
          ];
          neighbors.forEach(({ n, dir }) => {
            const lbl = String(n.display_name || n.name || shortRefName(n.id));
            const b = mkEl("button", { type: "button", className: "gov-chip-btn", title: `${lbl} (${hLinkType(n.link_type || "linked")})` }, `${dir} ${truncateAsciiEllipsis(lbl, 34)}`);
            b.addEventListener("click", () => {
              if (n.id && typeof loadLiveOntologyExplore === "function") {
                selSetItem(n.id);
                loadLiveOntologyExplore(n.id);
              }
            });
            chipWrap.appendChild(b);
          });
          nbSec.appendChild(chipWrap);
          stBody.appendChild(nbSec);
        }
        if (!keyProps.length && !isSameRoot) {
          stBody.appendChild(mkEl("p", { className: "cell-muted", style: "font-size:12px;margin:4px 0 0" }, isEn ? "Click 'Explore from this resource' to load full properties, rules, and actions." : "속성, 규칙, 조치를 모두 보려면 '이 리소스를 가운데에 놓고 보기'를 누르세요."));
        }
      }

      const mkEmptyNote = (dotColor, msg) => {
        const box = mkEl("div", { className: "onto-insp-empty-note" });
        box.appendChild(mkEl("span", { className: "cs-dot", style: `background:${dotColor}` }));
        box.appendChild(mkEl("span", null, msg));
        return box;
      };

      // Tab 2: Governance & Security Context
      const govBody = document.getElementById("ontoInspGovBody");
      if (govBody) {
        clearEl(govBody);
        if (govCtx && govCtx.evaluated) {
          const vCnt = Number(govCtx.violated_count || 0);
          const cCnt = Number(govCtx.compliant_count || 0);
          const aCnt = Number(govCtx.abstained_count || 0);
          const fmtCnt = (n) => (isEn ? String(n) : `${n}건`);
          const strip = mkEl("div", { className: "onto-insp-gov-strip", role: "group", "aria-label": isEn ? "Rule evaluation summary" : "규칙 평가 요약" });
          const mkStatCell = (label, count, dotColor, stateCls) => {
            const cell = mkEl("div", { className: `onto-insp-gov-cell${stateCls ? ` ${stateCls}` : ""}` });
            const lbl = mkEl("span", { className: "onto-insp-gov-label" });
            lbl.appendChild(mkEl("span", { className: "cs-dot", style: `background:${dotColor}` }));
            lbl.appendChild(mkEl("span", null, label));
            cell.appendChild(lbl);
            cell.appendChild(mkEl("strong", { className: "onto-insp-gov-val" }, fmtCnt(count)));
            return cell;
          };
          strip.appendChild(mkStatCell(
            isEn ? "Violations" : "규칙 위반",
            vCnt,
            vCnt > 0 ? "var(--sig-sec)" : "var(--cs-text-soft)",
            vCnt > 0 ? "is-alert" : ""
          ));
          strip.appendChild(mkStatCell(
            isEn ? "Compliant" : "기준 준수",
            cCnt,
            cCnt > 0 ? "var(--sig-live)" : "var(--cs-text-soft)",
            cCnt > 0 ? "is-ok" : ""
          ));
          strip.appendChild(mkStatCell(
            isEn ? "Pending" : "판단 보류",
            aCnt,
            aCnt > 0 ? "var(--sig-sre)" : "var(--cs-text-soft)",
            aCnt > 0 ? "is-warn" : ""
          ));
          govBody.appendChild(strip);

          const vRules = Array.isArray(govCtx.violated_rules) ? govCtx.violated_rules : [];
          if (vRules.length) {
            const sec = mkEl("div", { className: "onto-insp-rule-section" });
            const sh = mkEl("div", { className: "onto-insp-subhead" });
            sh.appendChild(mkEl("span", null, isEn ? "Violated Rules" : "위반 탐지 규칙"));
            const cntTxt = govCtx.rules_truncated && vCnt > vRules.length
              ? (isEn ? `${vRules.length} of ${vCnt}` : `${vRules.length} / ${vCnt}건`)
              : fmtCnt(vRules.length);
            sh.appendChild(mkEl("span", { className: "onto-insp-subhead-count" }, cntTxt));
            sec.appendChild(sh);

            const list = mkEl("div", { className: "onto-insp-rule-list" });
            vRules.forEach((rawRid) => {
              const rid = String(rawRid || "").trim();
              if (!rid) return;
              const ruleTitle = window.fdaiRuleTitle?.(rid) || "";
              const item = mkEl("a", {
                href: `/governance/rules?item=${encodeURIComponent(rid)}`,
                className: "onto-insp-rule-item",
                title: isEn ? `Open rule ${rid}` : `규칙 상세 보기: ${rid}`
              });
              const mainCol = mkEl("div", { className: "onto-insp-rule-main" });
              if (ruleTitle) {
                const head = mkEl("div", { className: "onto-insp-rule-head" });
                head.appendChild(mkEl("span", { className: "cs-dot", style: "background:var(--sig-sec)" }));
                head.appendChild(mkEl("span", { className: "onto-insp-rule-title" }, ruleTitle));
                mainCol.appendChild(head);
              } else {
                const head = mkEl("div", { className: "onto-insp-rule-head" });
                head.appendChild(mkEl("span", { className: "cs-dot", style: "background:var(--sig-sec)" }));
                head.appendChild(mkEl("span", { className: "onto-insp-rule-id-text" }, rid));
                mainCol.appendChild(head);
              }
              item.appendChild(mainCol);
              item.appendChild(mkEl("span", { className: "onto-insp-rule-arrow", "aria-hidden": "true" }, "→"));
              list.appendChild(item);
            });
            sec.appendChild(list);
            govBody.appendChild(sec);
          } else if (vCnt === 0) {
            govBody.appendChild(mkEmptyNote(
              "var(--sig-live)",
              isEn ? "No rule violations detected for this resource." : "탐지된 규칙 위반이 없습니다. 평가된 항목이 모두 기준을 충족합니다."
            ));
          }
        } else {
          govBody.appendChild(mkEmptyNote(
            "var(--cs-text-soft)",
            isEn ? "No rule evaluations recorded yet for this resource (unmeasured items are never substituted with 0)." : "이 리소스를 점검한 규칙 결과가 아직 없습니다. 위반이 없다는 뜻은 아닙니다."
          ));
        }
      }

      // Tab 3: Observation & Change History (inventory_observation_journal)
      const histBody = document.getElementById("ontoInspHistoryBody");
      if (histBody) {
        clearEl(histBody);
        if (recentAct.length) {
          recentAct.slice(0, 12).forEach((ev) => {
            const card = mkEl("div", { className: "onto-insp-action-card" });
            const top = mkEl("div", { style: "display:flex;justify-content:space-between;align-items:baseline;gap:8px" });
            top.appendChild(mkEl("strong", null, hMode(ev.mutation_kind || "observed")));
            top.appendChild(mkEl("span", { className: "cell-muted", style: "font-size:12px;font-variant-numeric:tabular-nums" }, hTimestamp(ev.observed_at || "")));
            card.appendChild(top);
            card.appendChild(mkEl("span", { className: "onto-insp-action-meta" }, `${hActor(ev.source_identity || "fdai.delivery.inventory_delta")}`));
            histBody.appendChild(card);
          });
        } else {
          histBody.appendChild(mkEmptyNote(
            "var(--cs-text-soft)",
            isEn ? "No recent observation journal entries recorded for this instance." : "최근에 기록된 변경이 없습니다."
          ));
        }
      }

      // Tab 4: Applicable ActionTypes & Safeguard Boundary (execution_authority = false)
      const actBody = document.getElementById("ontoInspActionsBody");
      if (actBody) {
        clearEl(actBody);
        actBody.appendChild(mkEl("p", { className: "onto-insp-summary-box" }, isEn ? "Ontology validates meaning only (no execution authority). Changes require 7 safeguards and approval." : "이 화면에서는 실행되지 않습니다. 아래 조치를 하려면 안전장치 확인과 담당자 승인을 거쳐야 합니다."));
        if (acts.length) {
          acts.forEach((a) => {
            const card = mkEl("div", { className: "onto-insp-action-card" });
            const top = mkEl("div", { style: "display:flex;justify-content:space-between;align-items:center;gap:8px" });
            top.appendChild(mkEl("strong", null, String(a.title_ko || a.action_type || "")));
            top.appendChild(mkStatusInline(a.risk_class === "A3" ? "human" : "neutral", `위험 ${govRiskKo(a.risk_class)} · ${hMode(a.mode || "Shadow")}`));
            card.appendChild(top);
            actBody.appendChild(card);
          });
          renderInspectorTechDetails(actBody, acts.map((a, i) => [`조치 ID ${i + 1}`, a.action_type]), "ontoInstActionTech");
        } else {
          actBody.appendChild(mkEmptyNote(
            "var(--cs-text-soft)",
            isEn ? "Select a center resource to view applicable catalog ActionTypes." : "이 리소스에 할 수 있는 조치가 아직 확인되지 않았습니다."
          ));
        }
      }
    }

    let lastOnto3ZoneSig = "";
    const ONTO_3ZONE_DEFAULT_LIMIT = 12;
    function renderOntology3ZoneSvg(centerItem, incoming, outgoing, totalNodes, totalLinks, opts) {
      const panel = document.querySelector('.panel-view[data-panel-id="ontology"]');
      const instPane = panel?.querySelector('[data-graph-view-pane="instance"]');
      const svg = instPane?.querySelector("svg.graph-canvas-svg");
      if (!svg) return;
      const o = opts && typeof opts === "object" ? opts : {};
      const sortNeighbors = (arr) => (typeof prioritizeOntologyNeighbors === "function"
        ? prioritizeOntologyNeighbors(arr, centerItem)
        : arr);
      const cleanIn = sortNeighbors((incoming || []).filter((n) => n && n.id && (!centerItem || n.id !== centerItem.id)));
      const cleanOut = sortNeighbors((outgoing || []).filter((n) => n && n.id && (!centerItem || n.id !== centerItem.id)));
      const prevSt = window.__onto3ZoneState || null;
      const sameCenter = Boolean(prevSt && prevSt.center?.id === centerItem?.id && !o.resetLimits);
      const inLimit = o.inLimit || (sameCenter ? prevSt.inLimit : ONTO_3ZONE_DEFAULT_LIMIT);
      const outLimit = o.outLimit || (sameCenter ? prevSt.outLimit : ONTO_3ZONE_DEFAULT_LIMIT);
      const relFilter = o.relFilter !== undefined ? String(o.relFilter || "all") : (sameCenter ? (prevSt.relFilter || "all") : "all");
      const isTruncated = o.truncated !== undefined ? Boolean(o.truncated) : Boolean(sameCenter && prevSt.truncated);
      window.__onto3ZoneState = {
        center: centerItem,
        incoming: cleanIn,
        outgoing: cleanOut,
        totalNodes,
        totalLinks,
        truncated: isTruncated,
        inLimit,
        outLimit,
        relFilter
      };
      const matchesRelFilter = (item) => {
        if (relFilter === "all") return true;
        const rels = Array.isArray(item._rels) && item._rels.length ? item._rels : [String(item.link_type || "linked")];
        return rels.some((r) => String(r) === relFilter);
      };
      const filteredIn = cleanIn.filter(matchesRelFilter);
      const filteredOut = cleanOut.filter(matchesRelFilter);
      const pickSlice = (arr, lim) => (lim < arr.length && typeof selectDiverseTopNeighbors === "function"
        ? selectDiverseTopNeighbors(arr, lim, centerItem)
        : arr.slice(0, lim));
      const inSlice = pickSlice(filteredIn, inLimit);
      const outSlice = pickSlice(filteredOut, outLimit);
      const sig = `${centerItem?.id || "none"}|rf=${relFilter}|${inSlice.length}/${filteredIn.length}:${inSlice.map((x) => x.id).join(",")}|${outSlice.length}/${filteredOut.length}:${outSlice.map((x) => x.id).join(",")}|${(window.__ontoCenterHist || []).length}`;
      if (sig === lastOnto3ZoneSig && svg.childElementCount > 1) return;
      lastOnto3ZoneSig = sig;
      clearEl(svg);
      const sideRows = Math.max(inSlice.length, outSlice.length, 1);
      const estimateSvgTextPx = (str, px) => {
        let total = 0;
        for (const ch of String(str || "")) {
          total += ch.charCodeAt(0) > 127 ? px * 1.02 : px * 0.62;
        }
        return Math.ceil(total);
      };
      const labelForItem = (it) => {
        const rt = String(it?.resource_type || it?.object_type || "Resource");
        return hDisplayName(it?.display_name || it?.name || shortRefName(it?.id), rt);
      };
      const maxLabelPx = (arr, px) => arr.reduce((mx, it) => Math.max(mx, estimateSvgTextPx(labelForItem(it), px)), 0);
      const leftW = Math.max(380, Math.min(620, maxLabelPx(inSlice, 12.5) + 88));
      const rightW = Math.max(380, Math.min(620, maxLabelPx(outSlice, 12.5) + 88));
      const centerTitlePx = centerItem ? estimateSvgTextPx(labelForItem(centerItem), 14) : 0;
      const centerRgPx = centerItem?.resource_group
        ? estimateSvgTextPx(`리소스 그룹: ${centerItem.resource_group}`, 12)
        : 0;
      const centerW = Math.max(420, Math.min(620, Math.max(centerTitlePx, centerRgPx) + 92));
      const edgeGap = 150;
      const leftX = 20;
      const centerX = leftX + leftW + edgeGap;
      const rightX = centerX + centerW + edgeGap;
      const svgW = Math.max(1520, rightX + rightW + 20);
      const rowStep = 90;
      const svgH = Math.max(400, 36 + sideRows * rowStep + 28);
      svg.setAttribute("viewBox", `0 0 ${svgW} ${svgH}`);
      svg.removeAttribute("width");
      svg.removeAttribute("height");
      svg.style.width = "100%";
      svg.style.minWidth = "0";
      svg.style.maxWidth = "100%";
      svg.style.height = "auto";
      svg.style.aspectRatio = `${svgW} / ${svgH}`;
      svg.style.maxHeight = "none";

      // Exploration Breadcrumb trail (#ontoInstBreadcrumb)
      const bcEl = document.getElementById("ontoInstBreadcrumb");
      if (bcEl) {
        clearEl(bcEl);
        const hist = Array.isArray(window.__ontoCenterHist) ? window.__ontoCenterHist : [];
        if (centerItem && centerItem.id && hist.length) {
          bcEl.appendChild(mkEl("span", { className: "cell-muted", style: "font-weight:600" }, "지나온 리소스:"));
          hist.forEach((h, hIdx) => {
            const b = mkEl("button", { type: "button", className: "gov-chip-btn", "data-no-float-open": "1" }, String(h.name || shortRefName(h.id)));
            b.addEventListener("click", (ev) => {
              ev.stopPropagation();
              window.__ontoCenterHist = hist.slice(0, hIdx);
              if (h.id) {
                selSetItem(h.id);
                loadLiveOntologyExplore(h.id);
              }
            });
            bcEl.appendChild(b);
            bcEl.appendChild(mkEl("span", { className: "cell-muted" }, "→"));
          });
          bcEl.appendChild(mkEl("strong", { style: "color:var(--cs-text)" }, String(centerItem.display_name || centerItem.name || shortRefName(centerItem.id))));
          bcEl.hidden = false;
        } else {
          bcEl.hidden = true;
        }
      }

      // Relationship-Type Filter Chips (#ontoInstRelChips)
      const relChipsEl = document.getElementById("ontoInstRelChips");
      if (relChipsEl) {
        clearEl(relChipsEl);
        const relCounts = new Map();
        [...cleanIn, ...cleanOut].forEach((item) => {
          const rels = Array.isArray(item._rels) && item._rels.length ? item._rels : [String(item.link_type || "linked")];
          rels.forEach((r) => relCounts.set(r, (relCounts.get(r) || 0) + 1));
        });
        if (relCounts.size > 0) {
          relChipsEl.appendChild(mkEl("span", { className: "cell-muted", style: "font-weight:600" }, "관계:"));
          const makeRelChip = (key, label, cnt) => {
            const active = relFilter === key;
            const b = mkEl("button", {
              type: "button",
              className: active ? "cs-btn cs-btn-sm cs-btn-accent" : "gov-chip-btn",
              "data-no-float-open": "1",
              "aria-pressed": String(active),
              style: "padding:2px 8px;min-height:24px;font-size:12px"
            }, `${label} (${cnt})`);
            b.addEventListener("click", (ev) => {
              ev.stopPropagation();
              renderOntology3ZoneSvg(centerItem, cleanIn, cleanOut, totalNodes, totalLinks, {
                relFilter: key,
                inLimit: ONTO_3ZONE_DEFAULT_LIMIT,
                outLimit: ONTO_3ZONE_DEFAULT_LIMIT,
                truncated: isTruncated
              });
            });
            return b;
          };
          relChipsEl.appendChild(makeRelChip("all", "전체", cleanIn.length + cleanOut.length));
          Array.from(relCounts.entries())
            .sort((a, b) => b[1] - a[1])
            .slice(0, 8)
            .forEach(([rk, cnt]) => relChipsEl.appendChild(makeRelChip(rk, hLinkType(rk), cnt)));
          relChipsEl.hidden = false;
        } else {
          relChipsEl.hidden = true;
        }
      }

      const head = document.getElementById("ontoInst3ZoneHead");
      if (head) {
        clearEl(head);
        const makeZoneHeader = (label, shown, total, onExpand) => {
          const wrap = mkEl("span", { style: "display:inline-flex;align-items:center;gap:6px;flex-wrap:wrap" });
          const countText = shown < total ? `${shown} / ${total}건` : `${total}건`;
          wrap.appendChild(document.createTextNode(`${label} (${countText})`));
          if (shown < total && typeof onExpand === "function") {
            const isEn = typeof isGovEnglishLocale === "function" && isGovEnglishLocale();
            const btn = mkEl("button", { type: "button", className: "cs-btn cs-btn-sm", "data-no-float-open": "1", style: "padding:1px 7px;min-height:22px;font-size:12px" }, `전체 ${total}건 보기`);
            btn.addEventListener("click", (ev) => { ev.stopPropagation(); onExpand(); });
            wrap.appendChild(btn);
            wrap.appendChild(mkEl("span", {
              className: "cell-muted",
              style: "font-size:12px",
              title: isEn
                ? "Core workload and network resource types are shown first. Click View All to include ancillary and RBAC resources."
                : "핵심 워크로드·네트워크 리소스 유형을 우선 표시합니다. 전체 보기를 누르면 부속·권한 리소스까지 모두 표시됩니다."
            }, isEn ? "Core types first" : "중요한 유형부터"));
          } else if (total > ONTO_3ZONE_DEFAULT_LIMIT && shown >= total && typeof onExpand === "function") {
            const btn = mkEl("button", { type: "button", className: "cs-btn cs-btn-sm", "data-no-float-open": "1", style: "padding:1px 7px;min-height:22px;font-size:12px" }, `${ONTO_3ZONE_DEFAULT_LIMIT}건으로 접기`);
            btn.addEventListener("click", (ev) => { ev.stopPropagation(); onExpand(true); });
            wrap.appendChild(btn);
          }
          return wrap;
        };
        head.appendChild(makeZoneHeader("들어오는 연결", inSlice.length, filteredIn.length, (collapse) => {
          renderOntology3ZoneSvg(centerItem, cleanIn, cleanOut, totalNodes, totalLinks, {
            inLimit: collapse ? ONTO_3ZONE_DEFAULT_LIMIT : filteredIn.length,
            outLimit,
            relFilter,
            truncated: isTruncated
          });
        }));
        const centerFullLabel = centerItem ? `가운데 리소스 · ${labelForItem(centerItem)}` : "가운데 리소스 없음";
        head.appendChild(mkEl("span", { className: "is-center", title: centerFullLabel }, centerFullLabel));
        head.appendChild(makeZoneHeader("나가는 연결", outSlice.length, filteredOut.length, (collapse) => {
          renderOntology3ZoneSvg(centerItem, cleanIn, cleanOut, totalNodes, totalLinks, {
            inLimit,
            outLimit: collapse ? ONTO_3ZONE_DEFAULT_LIMIT : filteredOut.length,
            relFilter,
            truncated: isTruncated
          });
        }));
      }
      // Sync left instance tree highlight & center header with the ACTUAL rendered center node
      if (centerItem && centerItem.id) {
        const instTree = panel?.querySelector('[data-onto-grid] [data-tree-mode="instance"]');
        if (instTree) {
          const allBtns = Array.from(instTree.querySelectorAll(".tree-node-btn[data-gnode-id]"));
          let matched = false;
          allBtns.forEach((b) => {
            const on = b.getAttribute("data-gnode-id") === String(centerItem.id);
            b.classList.toggle("is-active", on);
            b.setAttribute("aria-pressed", String(on));
            if (on) matched = true;
          });
          if (!matched && allBtns.length) {
            const firstBtn = allBtns[0];
            const cNm = String(centerItem.display_name || centerItem.name || shortRefName(centerItem.id));
            const cRt = String(centerItem.resource_type || centerItem.object_type || "Resource");
            firstBtn.setAttribute("data-gnode-id", String(centerItem.id));
            firstBtn.setAttribute("data-gnode-name", cNm);
            firstBtn.setAttribute("data-gnode-type", hResourceType(cRt));
            firstBtn.classList.add("is-active");
            firstBtn.setAttribute("aria-pressed", "true");
            const imgEl = firstBtn.querySelector("img");
            if (imgEl) imgEl.setAttribute("src", safeAssetPath(iconForResourceType(cRt)));
            const spanWrap = firstBtn.querySelector("span");
            if (spanWrap) {
              const txtNode = Array.from(spanWrap.childNodes).find((nd) => nd.nodeType === 3);
              if (txtNode) txtNode.textContent = cNm;
            }
          }
        }
      }

      if (!centerItem) {
        svg.appendChild(mkSvgEl("text", { x: "580", y: "190", "text-anchor": "middle", "font-size": "13", fill: "var(--cs-text-soft)" }, "아직 읽은 리소스가 없습니다."));
        const noneSum = document.getElementById("ontoInstCoverageSummary");
        if (noneSum) noneSum.textContent = "표시할 연결이 없습니다";
        setBadgeEl(document.getElementById("ontoInstCoverageBadge"), "neutral", "0건", true);
        return;
      }

      const defs = mkSvgEl("defs");
      [
        ["inst-arr-live", "var(--sig-live)"],
        ["inst-arr-sre", "var(--sig-sre)"],
        ["inst-arr-sec", "var(--sig-sec)"],
        ["inst-arr-auto", "var(--sig-auto)"]
      ].forEach(([id, fill]) => {
        const m = mkSvgEl("marker", { id, markerUnits: "userSpaceOnUse", markerWidth: "10", markerHeight: "10", refX: "1.2", refY: "5", orient: "auto" });
        m.appendChild(mkSvgEl("path", { d: "M0 1.4 L8.6 5 L0 8.6 L1.6 5 Z", fill }));
        defs.appendChild(m);
      });
      svg.appendChild(defs);

      const cName = String(centerItem.display_name || centerItem.name || shortRefName(centerItem.id));
      const cType = String(centerItem.resource_type || centerItem.object_type || "Resource");
      const cTypeKo = hResourceType(cType);
      const cLoc = String(centerItem.location || "");
      const backCenterBtn = document.getElementById("ontoInstBackCenter");
      const resetRootBtn = document.getElementById("ontoInstResetRoot");
      if (backCenterBtn) {
        const hist = Array.isArray(window.__ontoCenterHist) ? window.__ontoCenterHist : [];
        if (hist.length > 0) {
          const prev = hist[hist.length - 1];
          backCenterBtn.textContent = "← 이전 리소스";
          backCenterBtn.setAttribute("data-ut-tip", String(prev.name || shortRefName(prev.id)));
          backCenterBtn.hidden = false;
        } else {
          backCenterBtn.hidden = true;
        }
      }
      if (resetRootBtn && Array.isArray(window.__ontoCenterHist) && window.__ontoCenterHist.length > 0) {
        resetRootBtn.hidden = false;
      }
      const sideH = 74;
      const centerH = 168;
      const centerY = Math.max(36, Math.min(220, Math.round((svgH - centerH) / 2)));
      const centerMidY = centerY + Math.round(centerH / 2);

      const edgeKindFor = (lt) => {
        const s = String(lt || "").toLowerCase();
        if (s.includes("auth") || s.includes("secret") || s.includes("rbac") || s.includes("policy") || s.includes("sec")) return "access";
        if (s.includes("contain") || s.includes("host") || s.includes("class") || s.includes("log")) return "runtime";
        if (s.includes("depend") || s.includes("bind") || s.includes("ref")) return "depends";
        return "traffic";
      };
      const edgeStrokeFor = (k) => k === "access" ? "var(--sig-sec)" : (k === "depends" ? "var(--sig-sre)" : (k === "runtime" ? "var(--sig-auto)" : "var(--sig-live)"));
      const edgeMarkerFor = (k) => k === "access" ? "inst-arr-sec" : (k === "depends" ? "inst-arr-sre" : (k === "runtime" ? "inst-arr-auto" : "inst-arr-live"));

      const inStartY = Math.max(24, Math.round(centerMidY - (inSlice.length * rowStep - 16) / 2));
      const outStartY = Math.max(24, Math.round(centerMidY - (outSlice.length * rowStep - 16) / 2));

      // 1. Draw directed resource-to-resource edges first with vertical anti-overlap label placement
      const placedInLabelY = [];
      const placedOutLabelY = [];
      const resolveLabelY = (rawY, placedList) => {
        let y = rawY;
        for (let tries = 0; tries < 8; tries += 1) {
          if (!placedList.some((py) => Math.abs(py - y) < 24)) break;
          y += (tries % 2 === 0 ? 1 : -1) * 24 * Math.ceil((tries + 1) / 2);
        }
        placedList.push(y);
        return y;
      };
      inSlice.forEach((it, idx) => {
        const ny = inStartY + idx * rowStep + Math.round(sideH / 2);
        const kind = edgeKindFor(it.link_type);
        const eg = mkSvgEl("g", { class: "svg-edge-group", "pointer-events": "none", "data-edge-kind": kind, "data-edge-src": String(it.name || shortRefName(it.id)), "data-edge-dst": cName });
        eg.appendChild(mkSvgEl("path", {
          d: `M${leftX + leftW} ${ny} C${leftX + leftW + 58} ${ny}, ${centerX - 66} ${centerMidY}, ${centerX - 8} ${centerMidY}`,
          fill: "none",
          stroke: edgeStrokeFor(kind),
          "stroke-width": "1.35",
          "stroke-opacity": "0.82",
          "marker-end": `url(#${edgeMarkerFor(kind)})`
        }));
        const lbl = truncateAsciiEllipsis(hLinkType(it.link_type || "linked"), 14);
        const mx = Math.round((leftX + leftW + centerX) / 2);
        const my = resolveLabelY(Math.round((ny * 0.65) + (centerMidY * 0.35)), placedInLabelY);
        eg.appendChild(mkSvgEl("rect", { x: String(mx - 58), y: String(my - 10), width: "116", height: "20", rx: "3", class: "svg-edge-lbl-bg" }));
        eg.appendChild(mkSvgEl("text", { x: String(mx), y: String(my + 4), "text-anchor": "middle", class: "svg-edge-lbl-txt" }, lbl));
        svg.appendChild(eg);
      });

      outSlice.forEach((it, idx) => {
        const ny = outStartY + idx * rowStep + Math.round(sideH / 2);
        const kind = edgeKindFor(it.link_type);
        const eg = mkSvgEl("g", { class: "svg-edge-group", "pointer-events": "none", "data-edge-kind": kind, "data-edge-src": cName, "data-edge-dst": String(it.name || shortRefName(it.id)) });
        eg.appendChild(mkSvgEl("path", {
          d: `M${centerX + centerW} ${centerMidY} C${centerX + centerW + 58} ${centerMidY}, ${rightX - 66} ${ny}, ${rightX - 8} ${ny}`,
          fill: "none",
          stroke: edgeStrokeFor(kind),
          "stroke-width": "1.35",
          "stroke-opacity": "0.82",
          "marker-end": `url(#${edgeMarkerFor(kind)})`
        }));
        const lbl = truncateAsciiEllipsis(hLinkType(it.link_type || "linked"), 14);
        const mx = Math.round((centerX + centerW + rightX) / 2);
        const my = resolveLabelY(Math.round((ny * 0.65) + (centerMidY * 0.35)), placedOutLabelY);
        eg.appendChild(mkSvgEl("rect", { x: String(mx - 58), y: String(my - 10), width: "116", height: "20", rx: "3", class: "svg-edge-lbl-bg" }));
        eg.appendChild(mkSvgEl("text", { x: String(mx), y: String(my + 4), "text-anchor": "middle", class: "svg-edge-lbl-txt" }, lbl));
        svg.appendChild(eg);
      });

      const selectIndividualSvgNode = (targetG, nodeObj, opts) => {
        const nodeKey = String(nodeObj.id || nodeObj.name || "");
        liveOntologySelectedNodeId = nodeKey;
        svg.querySelectorAll("g.graph-node").forEach((el) => {
          const on = el === targetG;
          el.classList.toggle("is-selected", on);
          const bgRect = el.querySelector("rect.onto-card-bg");
          if (bgRect) {
            bgRect.setAttribute("stroke", on ? "var(--sig-live)" : "var(--cs-hairline)");
            bgRect.setAttribute("stroke-width", on ? "1.8" : "1");
          }
        });
        updateOntologyInspectorForNode(nodeObj, opts);
        if (nodeKey) {
          selSetItem(nodeKey);
        }
      };

      // 2. Draw each Incoming & Outgoing resource as an independent selectable node card (or honest empty text)
      let cardClipSeq = 0;
      const fitSvgText = (raw, px, maxPx, bold, middle) => {
        const s = String(raw || "");
        const widthOf = (txt) => {
          let tot = 0;
          for (const ch of txt) tot += ch.charCodeAt(0) > 127 ? px * 1.04 : px * (bold ? 0.67 : 0.60);
          return tot;
        };
        if (widthOf(s) <= maxPx || s.length <= 8) return s;
        if (middle && s.length > 18) {
          const tailLen = Math.min(10, Math.max(6, Math.floor(s.length * 0.2)));
          const tail = s.slice(-tailLen);
          let headLen = s.length - tailLen - 3;
          while (headLen > 6 && widthOf(`${s.slice(0, headLen)}...${tail}`) > maxPx) headLen -= 1;
          return `${s.slice(0, Math.max(6, headLen))}...${tail}`;
        }
        let cut = s.length - 1;
        while (cut > 4 && widthOf(`${s.slice(0, cut)}...`) > maxPx) cut -= 1;
        return `${s.slice(0, Math.max(4, cut))}...`;
      };
      const drawResourceCard = (it, x, y, w, h, roleLabel, isCenter) => {
        const rt = String(it.resource_type || it.object_type || "Resource");
        const nm = hDisplayName(it.display_name || it.name || shortRefName(it.id), rt);
        const rtKo = it.resource_type_ko || hResourceType(rt);
        const loc = String(it.location || "");
        // A change record has no place, only a time.
        const when = it.object_type === "Change" && it.updated_at ? hTimestamp(it.updated_at) : "";
        const typeLine = when ? `${rtKo} · ${when}` : (loc && loc !== "global" ? `${rtKo} · ${loc}` : rtKo);
        const linkKo = it.link_type ? hLinkType(it.link_type) : "";
        const relSummary = isCenter
          ? `들어오는 연결 ${inSlice.length}건 · 나가는 연결 ${outSlice.length}건${it.resource_group ? ` · ${it.resource_group}` : ""}`
          : `${roleLabel} · ${linkKo || "연결 관계"} ↔ ${cName}`;
        const rid = String(it.id || nm);
        const cardAttrs = {
          class: `graph-node${isCenter ? " is-selected" : ""}`,
          tabindex: "0",
          role: "button",
          "aria-label": `${nm} · ${rtKo}`,
          "data-ut-tip": isCenter
            ? `${nm} · ${typeLine} · 누르면 상세 정보를 엽니다`
            : `${nm} · ${typeLine} · 누르면 이 리소스를 가운데에 놓고 상세 정보를 엽니다`,
          style: "cursor:pointer",
          "data-resource-id": rid,
          "data-res-id": rid,
          "data-gnode-id": rid,
          "data-gnode-name": nm,
          "data-gnode-type": rtKo,
          "data-gnode-status": loc,
          "data-gnode-lineage": String(it.resource_group || "-"),
          "data-gnode-note": `${nm} · ${rtKo} · ${relSummary}`
        };
        if (!isCenter) cardAttrs["data-no-float-open"] = "1";
        const g = mkSvgEl("g", cardAttrs);
        g.appendChild(mkSvgEl("title", null, `${nm} · ${typeLine}`));
        g.appendChild(mkSvgEl("rect", { class: "node-hit-area", x: String(x), y: String(y), width: String(w), height: String(h), rx: "6", fill: "transparent", "pointer-events": "all" }));
        g.appendChild(mkSvgEl("rect", { class: "onto-card-bg", x: String(x), y: String(y), width: String(w), height: String(h), rx: "6", fill: "var(--cs-card)", stroke: isCenter ? "var(--sig-live)" : "var(--cs-hairline)", "stroke-width": isCenter ? "1.8" : "1" }));
        const expData = o.exploreData || window.__ontoExploreLatest || null;
        const expMatchesCenter = Boolean(isCenter && expData && expData?.root?.id === it.id);
        const govCtx = expMatchesCenter ? (expData.governance_context || null) : null;
        const recState = expMatchesCenter ? (expData.recorded_state || null) : null;
        const dotFill = statusDotColorForNode(it, govCtx, recState);
        g.appendChild(mkSvgEl("circle", { cx: String(x + w - 14), cy: String(y + 15), r: "4", fill: dotFill }));
        const icoSize = isCenter ? 32 : 26;
        g.appendChild(mkSvgEl("image", { href: safeAssetPath(iconForResourceType(rt)), x: String(x + 14), y: String(y + (isCenter ? 18 : Math.round((h - icoSize) / 2))), width: String(icoSize), height: String(icoSize) }));
        const txtX = x + 14 + icoSize + 10;
        const maxTxtW = Math.max(80, w - (txtX - x) - 26);
        const clipId = `onto-card-clip-${++cardClipSeq}`;
        const cp = mkSvgEl("clipPath", { id: clipId });
        cp.appendChild(mkSvgEl("rect", { x: String(txtX - 2), y: String(y + 6), width: String(maxTxtW + 4), height: String(h - 12) }));
        defs.appendChild(cp);
        const txtGrp = mkSvgEl("g", { "clip-path": `url(#${clipId})` });
        const titleFs = isCenter ? 14 : 12.5;
        txtGrp.appendChild(mkSvgEl("text", { x: String(txtX), y: String(y + (isCenter ? 32 : 31)), "font-size": String(titleFs), "font-weight": "700", fill: "var(--cs-text)" }, fitSvgText(nm, titleFs, maxTxtW, true, true)));
        txtGrp.appendChild(mkSvgEl("text", { x: String(txtX), y: String(y + (isCenter ? 53 : 53)), "font-size": "12", fill: "var(--cs-text-soft)" }, fitSvgText(typeLine, 12, maxTxtW, false, false)));
        if (isCenter && it.resource_group) {
          const rgPrefix = isGovEnglishLocale() ? "RG: " : "리소스 그룹: ";
          txtGrp.appendChild(mkSvgEl("text", { x: String(txtX), y: String(y + 73), "font-size": "12", fill: "var(--cs-text-soft)" }, fitSvgText(`${rgPrefix}${it.resource_group}`, 12, maxTxtW, false, false)));
        }
        g.appendChild(txtGrp);
        if (isCenter) {
          const centerIsEn = isGovEnglishLocale();
          // Tier 3: 5-Perspective Interactive Micro-Summary Chips (State / Rules / Key Property / Actions)
          g.appendChild(mkSvgEl("line", { x1: String(x + 14), y1: String(y + 92), x2: String(x + w - 14), y2: String(y + 92), stroke: "var(--cs-hairline-soft)", "stroke-width": "1" }));
          const chips = [];
          const opVal = recState?.operational?.value || it.operational_state || null;
          const avVal = recState?.availability?.value || it.availability_state || null;
          const prVal = recState?.provisioning?.value || it.provisioning_state || it.status || null;
          const avUsable = avVal && String(avVal).toLowerCase() !== "unknown" ? avVal : null;
          const stateChipVal = opVal || avUsable || prVal || null;
          const stateChipPrefix = opVal
            ? (centerIsEn ? "Op: " : "운영: ")
            : (avUsable ? (centerIsEn ? "Avail: " : "가용: ") : (centerIsEn ? "Prov: " : "구성: "));
          const stLow = String(stateChipVal || "").toLowerCase();
          const stateChipColor = !stateChipVal
            ? "var(--cs-text-soft)"
            : (/(fail|error|unhealthy|degraded|unavailable)/.test(stLow)
              ? "var(--sig-sec-text)"
              : (/(stopped|deallocat|warn|pending|updating)/.test(stLow) ? "var(--sig-human-text)" : "var(--sig-live-text)"));
          const stateChipDisp = centerIsEn ? stateChipVal : ({ succeeded: "정상", running: "실행 중", active: "활성", healthy: "정상", ready: "준비됨", stopped: "중지됨", deallocated: "할당 해제", failed: "실패", degraded: "성능 저하", updating: "갱신 중" }[stLow] || stateChipVal);
          chips.push({
            label: stateChipDisp ? `${stateChipPrefix}${stateChipDisp}` : (centerIsEn ? "State: no record" : "상태: 기록 없음"),
            color: stateChipColor,
            tab: "state"
          });
          if (govCtx && govCtx.evaluated) {
            const vCnt = Number(govCtx.violated_count || 0);
            chips.push({
              label: vCnt > 0
                ? (centerIsEn ? `${vCnt} Rule Violations` : `규칙 위반 ${vCnt}건`)
                : (centerIsEn ? `${govCtx.compliant_count || 0} Compliant` : `규칙 준수 ${govCtx.compliant_count || 0}건`),
              color: vCnt > 0 ? "var(--sig-sec-text)" : "var(--sig-live-text)",
              tab: "governance"
            });
          } else {
            chips.push({ label: centerIsEn ? "Rules: not checked" : "규칙: 점검 기록 없음", color: "var(--cs-text-soft)", tab: "governance" });
          }
          const kp0 = expMatchesCenter && Array.isArray(expData?.key_properties) ? expData.key_properties[0] : null;
          if (kp0) {
            const kLbl = centerIsEn ? (kp0.key_en || kp0.key_ko) : kp0.key_ko;
            chips.push({
              label: truncateAsciiEllipsis(`${kLbl}: ${kp0.value}`, 24),
              color: kp0.tone === "sec" ? "var(--sig-sec-text)" : (kp0.tone === "live" ? "var(--sig-live-text)" : "var(--cs-text)"),
              tab: "state"
            });
          }
          const actCnt = expMatchesCenter && Array.isArray(expData?.applicable_actions) ? expData.applicable_actions.length : 0;
          if (actCnt > 0) {
            chips.push({ label: centerIsEn ? `${actCnt} possible action(s)` : `할 수 있는 조치 ${actCnt}개`, color: "var(--cs-text-soft)", tab: "actions" });
          }
          const chipW = Math.floor((w - 36) / 2);
          chips.slice(0, 4).forEach((ch, cIdx) => {
            const col = cIdx % 2;
            const row = Math.floor(cIdx / 2);
            const cx = x + 14 + col * (chipW + 8);
            const cy = y + 102 + row * 28;
            const cg = mkSvgEl("g", { style: "cursor:pointer", role: "button", tabindex: "0", "aria-label": ch.label });
            cg.appendChild(mkSvgEl("rect", { x: String(cx), y: String(cy), width: String(chipW), height: "22", rx: "3", fill: "var(--cs-bg)", stroke: "var(--cs-hairline-soft)", "stroke-width": "1" }));
            cg.appendChild(mkSvgEl("text", { x: String(cx + 8), y: String(cy + 15), "font-size": "12", "font-weight": "600", fill: ch.color }, truncateAsciiEllipsis(ch.label, Math.max(22, Math.floor(chipW / 8.5)))));
            const onChipPick = (ev) => {
              ev?.stopPropagation?.();
              activateOntoInspTab(ch.tab || "state");
              const aside = getOntologyInspectorAside();
              if (aside && typeof window.fdaiOpenInlineInspector === "function") {
                window.fdaiOpenInlineInspector(aside, g);
              }
            };
            cg.addEventListener("click", onChipPick);
            cg.addEventListener("keydown", (ev) => { if (ev.key === "Enter" || ev.key === " ") { ev.preventDefault(); onChipPick(ev); } });
            g.appendChild(cg);
          });
        }

        const handleSelect = () => {
          selectIndividualSvgNode(g, it, { roleLabel, relSummary, isCenter });
          // Clicking any node opens the right detail sidebar AND (for neighbor nodes) re-centers the 3-Zone relationship graph on that node.
          const aside = getOntologyInspectorAside();
          if (aside && typeof window.fdaiOpenInlineInspector === "function") {
            window.fdaiOpenInlineInspector(aside, g);
          }
          if (!isCenter && it.id && typeof loadLiveOntologyExplore === "function") {
            if (!Array.isArray(window.__ontoCenterHist)) window.__ontoCenterHist = [];
            if (centerItem?.id && centerItem.id !== it.id) {
              const existingHistIdx = window.__ontoCenterHist.findIndex((h) => h && h.id === it.id);
              if (existingHistIdx >= 0) {
                window.__ontoCenterHist = window.__ontoCenterHist.slice(0, existingHistIdx);
              } else {
                const lastHist = window.__ontoCenterHist[window.__ontoCenterHist.length - 1];
                if (!lastHist || lastHist.id !== centerItem.id) {
                  window.__ontoCenterHist.push({ id: centerItem.id, name: cName });
                }
                if (window.__ontoCenterHist.length > 12) window.__ontoCenterHist.shift();
              }
            }
            loadLiveOntologyExplore(it.id);
          }
        };
        g.addEventListener("click", handleSelect);
        g.addEventListener("keydown", (ev) => {
          if (ev.key === "Enter" || ev.key === " ") {
            ev.preventDefault();
            handleSelect();
          }
        });
        if (!isCenter) {
          g.addEventListener("dblclick", (ev) => {
            ev.stopPropagation();
            if (it.id) {
              selSetItem(it.id);
              loadLiveOntologyExplore(it.id);
            }
          });
        }
        svg.appendChild(g);
        return g;
      };

      const drawEmptyZoneCard = (x, y, w, titleTxt, subTxt) => {
        const eg = mkSvgEl("g", { class: "onto-empty-zone", "pointer-events": "none" });
        eg.appendChild(mkSvgEl("rect", { x: String(x), y: String(y - 30), width: String(w), height: "60", rx: "8", fill: "var(--cs-bg)", stroke: "var(--cs-hairline-soft)", "stroke-width": "1" }));
        eg.appendChild(mkSvgEl("text", { x: String(x + w / 2), y: String(y - 4), "text-anchor": "middle", "font-size": "12.5", "font-weight": "600", fill: "var(--cs-text-soft)" }, titleTxt));
        eg.appendChild(mkSvgEl("text", { x: String(x + w / 2), y: String(y + 16), "text-anchor": "middle", "font-size": "12", fill: "var(--cs-text-soft)" }, subTxt));
        svg.appendChild(eg);
      };

      if (inSlice.length > 0) {
        inSlice.forEach((it, idx) => drawResourceCard(it, leftX, inStartY + idx * rowStep, leftW, sideH, "들어오는 연결", false));
      } else {
        drawEmptyZoneCard(leftX, centerMidY, leftW, "들어오는 연결 없음", "이 리소스에 연결된 다른 리소스가 없습니다");
      }

      // Single crisp standalone center resource card with 5-perspective 3-tier summary
      drawResourceCard(centerItem, centerX, centerY, centerW, centerH, "가운데 리소스", true);

      if (outSlice.length > 0) {
        outSlice.forEach((it, idx) => drawResourceCard(it, rightX, outStartY + idx * rowStep, rightW, sideH, "나가는 연결", false));
      } else {
        drawEmptyZoneCard(rightX, centerMidY, rightW, "나가는 연결 없음", "이 리소스가 연결한 다른 리소스가 없습니다");
      }

      const covSum = document.getElementById("ontoInstCoverageSummary");
      const effNodes = liveOntologyTotalRes != null ? liveOntologyTotalRes : (totalNodes != null ? totalNodes : liveOntologyItems.length);
      const effLinks = liveOntologyLinkCnt != null ? liveOntologyLinkCnt : totalLinks;
      if (covSum) {
        clearEl(covSum);
        covSum.appendChild(mkEl("strong", null, "표시한 연결"));
        const totalRel = cleanIn.length + cleanOut.length;
        const shownRel = inSlice.length + outSlice.length;
        const relLabel = shownRel < totalRel
          ? `${totalRel}건 중 ${shownRel}건`
          : `${totalRel}건 모두`;
        covSum.appendChild(document.createTextNode(` · ${relLabel}`));
      }
      setBadgeEl(document.getElementById("ontoInstCoverageBadge"), isTruncated ? "sre" : "live", isTruncated ? "일부만 읽음" : "빠짐없이 읽음", true);
      const covDet = document.getElementById("ontoInstCoverageDetail");
      if (covDet) {
        covDet.textContent = [
          `${cName} (${cTypeKo}${cLoc && cLoc !== "global" ? ` · ${cLoc}` : ""})에 들어오는 연결 ${cleanIn.length}건, 나가는 연결 ${cleanOut.length}건입니다.`,
          isTruncated ? "연결이 많아 중요한 유형부터 150건까지만 읽었습니다." : "",
          `전체 기록은 ${effNodes != null ? Number(effNodes).toLocaleString("ko-KR") : "-"}건, 관계는 ${effLinks != null ? Number(effLinks).toLocaleString("ko-KR") : "-"}건입니다.`,
          "리소스를 누르면 그 리소스가 가운데로 옵니다."
        ].filter(Boolean).join(" ");
      }

      liveOntologySelectedNodeId = String(centerItem.id || cName);
      window.fdaiEnforceSvgEdgeBehindNode?.(svg);
      updateOntologyInspectorForNode(centerItem, {
        roleLabel: "가운데 리소스",
        relSummary: `들어오는 연결 ${cleanIn.length}건 · 나가는 연결 ${cleanOut.length}건${centerItem.resource_group ? ` · ${centerItem.resource_group}` : ""}`,
        isCenter: true
      });
    }

    let ontoExploreSeq = 0;
