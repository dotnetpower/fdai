// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1


    /* ── 2. Scope Draft Builder ───────────────────────────────────────────── */
    const scopeEntries = [];
    const MAX_SCOPE_DRAFT_ENTRIES = 50;
    const RG_NAME_PATTERN = /^[a-zA-Z0-9._()-]{1,90}$/;
    function setScopeFeedback(message, isWarn) {
      const fb = document.getElementById("scopeDraftFeedback");
      if (!fb) return;
      fb.textContent = message;
      fb.style.color = isWarn ? "var(--sig-sec-text)" : "var(--sig-live-text)";
      fb.hidden = !message;
    }
    function renderScopeJson() {
      const payload = JSON.stringify({ schema: "fdai.scope-draft.v1", mode: "proposal_only", entries: scopeEntries }, null, 2);
      const pre = document.getElementById("scopeDraftJson");
      const cnt = document.getElementById("scopeDraftCount");
      const cp = document.getElementById("scopeDraftCopyBtn");
      const listEl = document.getElementById("scopeDraftPreviewList");
      if (pre) renderGovCodeHost(pre, payload, "json", "제출용 관리 범위 초안");
      if (cnt) cnt.textContent = String(scopeEntries.length);
      if (cp) cp.setAttribute("data-copy-text", payload);
      if (listEl) {
        clearEl(listEl);
        if (!scopeEntries.length) {
          const li = mkEl("li", { className: "gov-timeline-item" });
          li.appendChild(mkEl("strong", null, "아직 추가한 항목이 없습니다"));
          li.appendChild(mkEl("span", { className: "cell-muted" }, "위에서 권한과 구독, 리소스 그룹을 고른 뒤 초안에 추가하세요."));
          listEl.appendChild(li);
        } else {
          scopeEntries.forEach((it) => {
            const axisKo = it.axis === "monitoring" ? "관측 (읽기)" : "조치 (변경)";
            const stateKo = it.state === "excluded" ? "제외" : "허용";
            const li = mkEl("li", { className: "gov-timeline-item" });
            li.appendChild(mkEl("strong", null, `${axisKo} · ${stateKo}`));
            li.appendChild(mkEl("span", { className: "cell-muted" }, `${window.fdaiV1Humanize?.shortSubscription?.(it.subscription) || it.subscription || "구독 미지정"}${it.resource_group ? ` / ${it.resource_group}` : " (구독 전체)"}`));
            listEl.appendChild(li);
          });
        }
      }
    }
    document.getElementById("scopeDraftRg")?.addEventListener("input", (ev) => {
      const el = ev.currentTarget;
      const val = (el.value || "").trim();
      const bad = Boolean(val) && !RG_NAME_PATTERN.test(val);
      el.setAttribute("aria-invalid", bad ? "true" : "false");
      if (bad) setScopeFeedback("리소스 그룹 이름은 영문·숫자·._()- 만 허용되며 최대 90자입니다.", true);
      else setScopeFeedback("", false);
    });
    document.getElementById("scopeDraftAddBtn")?.addEventListener("click", () => {
      const axis = document.getElementById("scopeDraftAxis")?.value || "action";
      const state = document.getElementById("scopeDraftState")?.value || "included";
      const sub = document.getElementById("scopeDraftSub")?.value || "";
      if (!sub) {
        setScopeFeedback("구독을 먼저 선택하세요. 등록된 구독이 없으면 초안을 만들 수 없습니다.", true);
        return;
      }
      const rg = (document.getElementById("scopeDraftRg")?.value || "").trim();
      if (rg && !RG_NAME_PATTERN.test(rg)) {
        setScopeFeedback("리소스 그룹 이름은 영문·숫자·._()- 만 허용되며 최대 90자입니다.", true);
        return;
      }
      if (scopeEntries.length >= MAX_SCOPE_DRAFT_ENTRIES) {
        setScopeFeedback(`범위 초안은 최대 ${MAX_SCOPE_DRAFT_ENTRIES}건까지 추가할 수 있습니다.`, true);
        return;
      }
      const dup = scopeEntries.some((it) => it.axis === axis && it.state === state && it.subscription === sub && (it.resource_group || "") === rg);
      if (dup) {
        setScopeFeedback("동일한 구독·리소스 그룹 항목이 이미 초안에 포함되어 있습니다.", true);
        return;
      }
      scopeEntries.push({ axis, state, subscription: sub, ...(rg ? { resource_group: rg } : {}) });
      renderScopeJson();
      setScopeFeedback(`초안에 추가했습니다. 지금 ${scopeEntries.length}건입니다.`, false);
    });
    document.getElementById("scopeDraftClearBtn")?.addEventListener("click", async (ev) => {
      const epoch = governanceDataEpoch;
      const draft = JSON.stringify(scopeEntries);
      const accepted = await confirmGovernanceAction(ev.currentTarget, "로컬 범위 초안 초기화",
        `현재 작성한 ${scopeEntries.length}개 항목을 삭제합니다. 이 화면의 미저장 초안만 바뀌며 운영 범위는 변경되지 않습니다.`,
        () => epoch === governanceDataEpoch && JSON.stringify(scopeEntries) === draft);
      if (!accepted) return;
      scopeEntries.length = 0;
      renderScopeJson();
      setScopeFeedback("범위 초안이 초기화되었습니다.", false);
    });
    renderScopeJson();

    function truncateAsciiEllipsis(raw, maxLen) {
      let s = String(raw || "");
      if (isGovEnglishLocale() && s && window.fdaiV1I18n && typeof window.fdaiV1I18n.translate === "function") {
        s = window.fdaiV1I18n.translate(s);
      }
      const limit = Math.max(4, Number(maxLen || 16));
      let units = 0;
      let out = "";
      for (const ch of s) {
        const w = ch.charCodeAt(0) > 127 ? 1.75 : 1;
        if (units + w > limit) {
          return `${out.trimEnd()}…`;
        }
        out += ch;
        units += w;
      }
      return s;
    }

    let LIVE_WF_TEMPLATES = {};
    let localWorkflowDraftActive = false;
    function showWfValidation(msg) {
      const box = document.getElementById("wfValidationStatus");
      if (!box) return;
      box.textContent = msg;
      box.hidden = !msg;
    }
    function applyWfTemplate(key) {
      localWorkflowDraftActive = false;
      const pool = LIVE_WF_TEMPLATES;
      const tpl = pool[key];
      const set = (id, text) => { const el = document.getElementById(id); if (el) el.textContent = text; };
      if (!tpl) {
        set("wfActiveName", "워크플로 없음");
        renderGovCodeHost("wfYamlPreview", "# 선택된 워크플로가 없습니다.", "yaml", "워크플로 YAML 정의", "360px");
        showWfValidation("");
        return;
      }
      if (typeof window.__wfStudioLoadFromTemplate === "function") {
        window.__wfStudioLoadFromTemplate(tpl);
        const wfTitleKo = String(tpl.displayTitle || hWorkflowName(tpl.name || key || ""));
        showWfValidation(`템플릿 · ${wfTitleKo} 정의를 불러왔습니다 · 관찰 전용 유지`);
        return;
      }
      const wfName = String(tpl.name || tpl.file || key || "draft-shadow.yaml");
      const wfTitleKo = String(tpl.displayTitle || hWorkflowName(wfName));
      const n1 = String(tpl.n1 || "Heimdall 트리거");
      const n2 = String(tpl.n2 || "Forseti 정책 가드");
      const n3 = String(tpl.n3 || "Var 담당자 승인 필수");
      const n4 = String(tpl.n4 || "Shadow 잠금");
      const yamlBody = String(tpl.yaml || `name: ${wfName}\nmode: shadow`);
      set("wfActiveName", wfTitleKo);
      set("wfNode1Sub", n1);
      set("wfNode2Sub", n2);
      set("wfNode3Sub", n3);
      set("wfNode4Sub", n4);
      renderGovCodeHost("wfYamlPreview", yamlBody, "yaml", "워크플로 YAML 정의", "360px");
      const panel = document.querySelector('.panel-view[data-panel-id="workflow-builder"]');
      const dryBtn = document.getElementById("wfDryRunBtn");
      const prBtn = document.getElementById("wfPrGuideBtn");
      const stepsList = Array.isArray(tpl.steps) ? tpl.steps : [];
      const wfMode = String(tpl.mode || "shadow");
      setBadgeEl(document.getElementById("wfModeBadge"), wfMode === "shadow" ? "human" : "live", wfMode === "shadow" ? "Shadow 잠금" : wfMode, true);
      setBadgeEl(document.getElementById("wfDryRunBadge"), "neutral", "사전 검증(Dry-Run) 미측정", true);
      if (dryBtn) {
        ["data-drawer-title", "data-drawer-meta", "data-drawer-facts", "data-drawer-body"].forEach((attr) => dryBtn.removeAttribute(attr));
        dryBtn.setAttribute("data-ut-body", `${wfName}의 저장된 정의를 읽기 전용으로 확인합니다. 실제 Dry-Run이나 정책·안전장치 검증은 실행하지 않습니다.`);
      }
      if (prBtn) {
        ["data-drawer-title", "data-drawer-meta", "data-drawer-facts", "data-drawer-body"].forEach((attr) => prBtn.removeAttribute(attr));
        prBtn.setAttribute("data-ut-body", `${wfName}의 PR 검토 절차를 채팅 초안에 준비합니다. 파일 저장, PR 생성, 승인, 배포는 실행하지 않습니다.`);
      }
      if (panel) {
        const tree = panel.querySelector(".graph-tree");
        if (tree) {
          clearEl(tree);
          tree.appendChild(mkEl("div", { className: "tree-group-lbl" }, `실DB 워크플로 단계 (${stepsList.length}단계)`));
          const stages = [
            { label: `1. 트리거 (${n1})`, type: "Trigger Node", status: `mode=${wfMode}`, lineage: "Heimdall 관측 입력", note: `실DB 정의 ${wfName}의 진입 조건입니다.`, dot: "var(--sig-live)" },
            { label: `2. Forseti 가드 (${n2})`, type: "Policy Guard Node", status: "정책·영향 범위 검증", lineage: "Rego 정책 + 영향 범위 검증", note: tpl.antiScope || "고위험 변경은 자동 실행을 차단하고 담당자 승인 관문으로 분기합니다.", dot: "var(--sig-sre)" },
            { label: `3. Var 승인 관문`, type: "담당자 승인 관문", status: "명시적 승인 필수", lineage: "승인자 ≠ 실행자 분리", note: "운영자의 명시적 승인 없이는 4단계 실행으로 진행하지 않습니다.", dot: "var(--sig-human)" },
            { label: `4. 실행 (${n4})`, type: "Action Node", status: wfMode, lineage: stepsList.join(" → ") || "Shadow 잠금", note: "자동화 적용 심사 통과 전까지 Shadow 모드로 잠금 유지됩니다.", dot: "var(--sig-auto)" },
            { label: "5. Vidar · Saga 검증", type: "Verification + Audit", status: "독립 관측 · 감사 봉인", lineage: "실행 후 독립 지표 확인", note: "API 성공 응답이 아닌 독립 관측으로 효과를 검증하고 운영 이력에 기록합니다.", dot: "var(--sig-live)" }
          ];
          stages.forEach((st, sIdx) => {
            const b = mkEl("button", {
              type: "button",
              className: `tree-node-btn${sIdx === 1 ? " is-active" : ""}`,
              "data-ut-tip": `${st.label} · ${st.status}`,
              "data-gnode-name": st.label,
              "data-gnode-type": st.type,
              "data-gnode-status": st.status,
              "data-gnode-lineage": st.lineage,
              "data-gnode-note": st.note
            });
            b.appendChild(mkEl("span", null, st.label));
            b.appendChild(mkEl("span", { className: "cs-dot", style: `background:${st.dot}` }));
            tree.appendChild(b);
          });
        }
        const setF = (sel, v) => { const el = panel.querySelector(sel); if (el) el.textContent = String(v); };
        setF("[data-ginsp-name]", `2. 정책·위험 가드 (${tpl.displayTitle || wfName})`);
        setF("[data-ginsp-type]", `자동화 워크플로 · ${hMode(tpl.origin || "upstream")}`);
        setF("[data-ginsp-status]", `${hMode(wfMode)} · ${stepsList.length}단계`);
        setF("[data-ginsp-lineage]", stepsList.map((s) => hAction(s)).join(" → ") || "관찰 전용 (Shadow)");
        setF("[data-ginsp-note]", tpl.antiScope || "모든 신규 및 실제 적용 전 워크플로는 관찰 전용(Shadow) 모드로 잠금 유지되며 담당자 승인 없이는 실행되지 않습니다.");
        const wfNoteCard = panel.querySelector("[data-ginsp-note]")?.closest(".insp-card");
        renderInspectorTechDetails(wfNoteCard, [
          ["워크플로 파일", wfName],
          ["정의 ID", tpl.definitionId || ""],
          ["원본 모드", wfMode],
          ["원본 소유자", tpl.owner || "system"],
          ["원본 단계 키", stepsList.join(", ")]
        ], "wfTechDetails");
      }
      showWfValidation(`템플릿 · ${wfTitleKo} 정의 조회 · 실행·승인·모의 실행 미검증`);
    }
    (function wireWorkflowNodeDeepLinks() {
      const wfPanel = document.querySelector('.panel-view[data-panel-id="workflow-builder"]');
      if (!wfPanel || wfPanel.dataset.wfSvgWired) return;
      wfPanel.dataset.wfSvgWired = "1";
      const handleWfNodePick = (nodeEl) => {
        if (!nodeEl) return;
        // 3-way sync: SVG DAG node <-> Left stage tree <-> Right inspector (R067)
        const stageIdx = nodeEl.getAttribute("data-wf-stage");
        const svgNodes = Array.from(wfPanel.querySelectorAll("svg g.graph-node"));
        const treeBtns = Array.from(wfPanel.querySelectorAll(".graph-tree .tree-node-btn"));
        const resolvedIdx = stageIdx != null
          ? Number(stageIdx)
          : (treeBtns.indexOf(nodeEl) >= 0 ? treeBtns.indexOf(nodeEl) : svgNodes.indexOf(nodeEl));
        if (resolvedIdx >= 0) {
          svgNodes.forEach((g, i) => g.classList.toggle("is-selected", i === resolvedIdx));
          treeBtns.forEach((b, i) => b.classList.toggle("is-active", i === resolvedIdx));
        }
        const name = nodeEl.getAttribute("data-gnode-name") || "워크플로 단계";
        const type = nodeEl.getAttribute("data-gnode-type") || "단계 노드";
        const status = nodeEl.getAttribute("data-gnode-status") || "Shadow 잠금";
        const lineage = nodeEl.getAttribute("data-gnode-lineage") || "5단계 순차 관문";
        const note = nodeEl.getAttribute("data-gnode-note") || "모의 검증(Shadow) 범위에서 정책·승인 경계를 검증합니다.";
        const curWfKey = document.getElementById("wfTemplateSelect")?.value || "default";
        const nodeSlug = name.replace(/[^a-zA-Z0-9가-힣]+/g, "-").replace(/^-|-$/g, "").slice(0, 32) || "node";
        if (activeGovernancePanelId() === "workflow-builder") {
          selSetItem(`wf:${curWfKey}:${nodeSlug}`);
        }
        const setF = (sel, v) => { const el = wfPanel.querySelector(sel); if (el) el.textContent = hCleanParens(String(v)); };
        setF("[data-ginsp-name]", name);
        setF("[data-ginsp-type]", type);
        setF("[data-ginsp-status]", status);
        setF("[data-ginsp-lineage]", lineage);
        setF("[data-ginsp-note]", `${note} (안전장치: 중지 조건 · 롤백 · 영향 범위 · 드라이런 · 잠금 · 멱등키 · 2단계 감사 적용)`);
        const noteCard = wfPanel.querySelector("[data-ginsp-note]")?.closest(".insp-card");
        const yamlTxt = getGovernanceCodeSource(document.getElementById("wfYamlPreview"));
        renderInspectorTechDetails(noteCard, [
          ["워크플로 키", curWfKey],
          ["노드 식별자", nodeSlug],
          ["YAML 미리보기", yamlTxt.slice(0, 180)]
        ], "wfNodeTechDetails");
        shimmerBorder(wfPanel.querySelector("aside.wb-col-inspector .insp-card"), 900);
      };
      wfPanel.addEventListener("click", (e) => {
        if (!(e.target instanceof Element)) return;
        const gNode = e.target.closest("svg g.graph-node, .graph-tree .tree-node-btn");
        if (!gNode) return;
        // Delegate interactive Workflow Builder Studio nodes/tree items to 10c-workflow-studio.js (single source of truth)
        if (gNode.hasAttribute("data-wf-step-idx") || gNode.closest("#wfStepTreeList")) return;
        handleWfNodePick(gNode);
      });
    })();
    let wfLastSelectedTemplateKey = document.getElementById("wfTemplateSelect")?.value || "pg-pool";
    document.getElementById("wfTemplateSelect")?.addEventListener("change", async (e) => {
      const sel = e.target;
      const val = sel.value;
      if (val === "local-draft") {
        wfLastSelectedTemplateKey = val;
        return;
      }
      if (localWorkflowDraftActive && typeof window.__wfStudioConfirmSwitch === "function") {
        const proceed = await window.__wfStudioConfirmSwitch(sel, val, wfLastSelectedTemplateKey);
        if (!proceed) {
          sel.value = wfLastSelectedTemplateKey;
          return;
        }
        localWorkflowDraftActive = false;
      }
      wfLastSelectedTemplateKey = val;
      applyWfTemplate(val);
      if (val && activeGovernancePanelId() === "workflow-builder") selSetItem(val);
    });
    document.getElementById("wfDryRunBtn")?.addEventListener("click", () => {
      if (typeof window.__wfStudioValidate === "function") {
        window.__wfStudioValidate();
        return;
      }
      const yaml = document.getElementById("wfYamlPreview");
      if (!yaml || !getGovernanceCodeSource(yaml).trim()) {
        showWfValidation("선택된 정의가 없습니다. 먼저 워크플로 또는 로컬 초안을 선택하세요.");
        return;
      }
      yaml.hidden = false;
      enhanceGovernanceCode(yaml);
      setBadgeEl(document.getElementById("wfDryRunBadge"), "neutral", "사전 검증(Dry-Run) 미측정", true);
      showWfValidation("정의 원문을 읽기 전용으로 표시했습니다. Dry-Run·정책·롤백·7대 안전장치 검증은 실행하지 않았으며 통과 증거가 아닙니다.");
    });
    document.getElementById("wfNewDraftBtn")?.addEventListener("click", async (ev) => {
      const epoch = governanceDataEpoch;
      const yamlEl = document.getElementById("wfYamlPreview");
      const previous = getGovernanceCodeSource(yamlEl);
      const accepted = await confirmGovernanceAction(ev.currentTarget, "새 로컬 Shadow 초안 만들기",
        "현재 편집 내용을 새 Shadow 초안으로 초기화합니다. 운영 워크플로와 저장소 파일은 변경하지 않습니다.",
        () => epoch === governanceDataEpoch && getGovernanceCodeSource(yamlEl) === previous);
      if (!accepted) return;
      if (typeof window.__wfStudioNewBlankDraft === "function") {
        window.__wfStudioNewBlankDraft();
        const select = document.getElementById("wfTemplateSelect");
        if (select) {
          if (!select.querySelector('option[value="local-draft"]')) select.appendChild(mkEl("option", { value: "local-draft" }, "새 Shadow 초안 (미저장)"));
          select.value = "local-draft";
        }
        showWfValidation("새 Shadow 초안을 생성했습니다. 좌측에서 단계를 추가·편집하고 '초안 저장 (Shadow)'으로 원장에 기록할 수 있습니다.");
        return;
      }
      localWorkflowDraftActive = true;
      const nameEl = document.getElementById("wfActiveName");
      if (nameEl) nameEl.textContent = "draft-untitled-shadow.yaml";
      if (yamlEl) {
        yamlEl.textContent = "name: draft-untitled-shadow\nmode: shadow # 모의 검증(Shadow) 잠금\ntrigger: <조건을 선택하거나 AI 편집 보조로 작성하세요>\nsteps: [Heimdall.detect -> Forseti.guard -> Var.require_human -> Thor.execute -> Vidar.verify]";
        yamlEl.hidden = false;
        enhanceGovernanceCode(yamlEl);
      }
      const select = document.getElementById("wfTemplateSelect");
      if (select) {
        if (!select.querySelector('option[value="local-draft"]')) select.appendChild(mkEl("option", { value: "local-draft" }, "로컬 초안 (미저장)"));
        select.value = "local-draft";
      }
      const panel = document.querySelector('.panel-view[data-panel-id="workflow-builder"]');
      const graph = panel?.querySelector(".graph-canvas");
      if (graph) graph.hidden = true;
      const tree = panel?.querySelector(".graph-tree");
      if (tree) tree.replaceChildren(mkEl("p", { className: "cell-muted" }, "로컬 초안은 아직 실행 그래프로 검증되지 않았습니다."));
      panel?.querySelectorAll("[data-ginsp-name], [data-ginsp-type], [data-ginsp-status], [data-ginsp-lineage], [data-ginsp-note]").forEach((el) => { el.textContent = "로컬 미저장 초안 · 정책 검증 및 승인 전 · 운영 상태 변경 없음"; });
      setBadgeEl(document.getElementById("wfModeBadge"), "neutral", "로컬 Shadow 초안 (미저장)", true);
      setBadgeEl(document.getElementById("wfDryRunBadge"), "neutral", "사전 검증(Dry-Run) 미측정", true);
      showWfValidation("로컬 초안을 만들었습니다. 파일 저장·PR 생성·배포는 실행하지 않았으며 Shadow 설정도 아직 승인·검증되지 않았습니다.");
    });
    document.getElementById("wfPrGuideBtn")?.addEventListener("click", () => {
      openGovernanceChatDraft(`현재 워크플로의 검토 PR 절차를 설명해 주세요.\n${getGovernanceCodeSource(document.getElementById("wfYamlPreview"))}\n파일 저장, PR 생성, 승인, 배포는 실행하지 마세요.`, "wfValidationStatus");
    });

    /* ── 7. Documents 3-Pane Live Markdown/OCR Preview ────────────────────── */
    const DOCS = [];
    let activeDocCol = "all";
    let selectedDocId = "";
    let docsLiveStatusText = "";
