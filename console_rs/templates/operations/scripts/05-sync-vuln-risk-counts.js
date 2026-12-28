/* @include: operations/scripts/05b-risk-screen.js */
    document.getElementById("blExportCsvBtn")?.addEventListener("click", (ev) => {
      const tbl = document.getElementById("blTable");
      if (tbl) {
        opsExportTableCsv(tbl, "fdai-configuration-baselines.csv");
        flashBtnFeedback(ev.currentTarget, "내보냄 ✓", 1800);
        showToast("현재 표시된 설정 기준선 목록을 CSV로 내보냈습니다.");
      }
    });
    document.getElementById("blExportJsonlBtn")?.addEventListener("click", (ev) => {
      opsExportJsonl(baselineVisibleRows(), "fdai-configuration-baselines.jsonl", ev.currentTarget);
    });
    /* deferred via registerPanelRenderer("vulnerability-risk") (Wave 4 R040) */

    /* ---------------- 6. CONFIGURATION-BASELINES ---------------- */
    const BASELINES = [];
    let blFilter = "all", selectedBlId = "";
    let baselineCoverageFromDb = null;
    let blView = "drift";
    let blSort = null;
    /** The list behind the current tab: one row per rule for the baselines tab, else one per check. */
    function baselineViewRows() {
      const rows = BASELINES.filter((b) => matchesOpsQuery("configuration-baselines", b));
      return blView === "baseline" ? groupBaselinesByRule(rows) : rows;
    }
    function baselineVisibleRows() {
      const bq = blQuery.trim().toLowerCase();
      const rows = baselineViewRows().filter((b) => (blFilter === "all" || b.tone === blFilter)
        && (!bq || `${b.id} ${b.humanTitle || ""} ${b.ver || ""} ${b.label || ""} ${b.note || ""}`.toLowerCase().includes(bq)));
      return blSort ? rows.sort((a, b) => compareBaselineRows(a, b, blSort)) : rows;
    }
    function syncBaselineCounts() {
      const viewRows = baselineViewRows();
      const counts = {
        all: viewRows.length,
        sec: viewRows.filter((b) => b.tone === "sec").length,
        sre: viewRows.filter((b) => b.tone === "sre").length,
        live: viewRows.filter((b) => b.tone === "live").length,
      };
      document.querySelectorAll("[data-bl-filter]").forEach((b) => {
        const k = b.getAttribute("data-bl-filter") || "all";
        const badge = b.querySelector(".tab-count, .cs-badge");
        if (badge && Object.prototype.hasOwnProperty.call(counts, k)) {
          badge.textContent = String(counts[k]);
        }
      });
      const driftTab = document.querySelector('[data-bl-view="drift"]');
      if (driftTab) {
        const driftCnt = baselineCoverageFromDb && typeof baselineCoverageFromDb.violated_count === "number"
          ? baselineCoverageFromDb.violated_count
          : BASELINES.filter((b) => b.tone === "sec" || b.tone === "sre").length;
        driftTab.textContent = `기준 평가 (이탈 ${driftCnt})`;
      }
      const baseTab = document.querySelector('[data-bl-view="baseline"]');
      if (baseTab) {
        baseTab.textContent = hydratedPanels.has("configuration-baselines")
          ? `활성 기준선 (규칙 ${groupBaselinesByRule(BASELINES).length}개)`
          : "활성 기준선";
      }
      const heading = document.getElementById("blViewHeading");
      if (heading && (hydratedPanels.has("configuration-baselines"))) {
        const days = baselineCoverageFromDb?.window_days;
        const evalHeading = baselineCoverageFromDb ? `설정 기준 평가${days ? ` (최근 ${days}일)` : ""}` : "설정 기준 평가 (커버리지 미측정)";
        heading.textContent = { baseline: "규칙별 기준선 평가", review: "운영 기준 이탈 검토 목록" }[blView] || evalHeading;
      }
    }
    function renderBaselineInspector(cur) {
      const insp = document.getElementById("blInspectorPane");
      if (!insp) return;
      if (!cur) {
        const isLiveLoading = !hydratedPanels.has("configuration-baselines");
        replaceInspectorBody(
          insp,
          domEl(
            "div",
            { className: "insp-card" },
            domEl("div", { className: "insp-title", text: isLiveLoading ? "실측 기준선 드리프트 조회 중" : "기준선 상태 요약" }),
            domEl("p", {
              className: "insp-summary",
              text: isLiveLoading
                ? "최신 설정 기준 평가 원장을 불러오는 중입니다..."
                : "현재 실측된 기준선 이탈(Drift) 항목이 없습니다. 조회 전용 경계가 유지되며 미수집 항목은 0건으로 대체하지 않습니다.",
            })
          )
        );
        return;
      }
      // Live checks store a verdict and a reason, not the expected and actual setting values.
      const beforeTitle = cur.valuesCollected === false ? "적용 규칙" : "기준 설정";
      const afterTitle = cur.isRuleGroup ? "리소스별 판정" : (cur.valuesCollected === false ? "평가 결과" : "현재 상태");
      const copyDiffBtn = domEl("button", {
        type: "button",
        className: "cs-btn cs-btn-sm",
        text: cur.valuesCollected === false ? "평가 내용 복사" : "비교 내용 복사",
        attrs: { "data-no-float-open": "true", "data-action-surface": "copy" },
        on: {
          click: async (ev) => {
            const diffText = [
              `# ${cur.humanTitle || cur.id} (${cur.label})`,
              `--- ${beforeTitle} (${cur.ver || "baseline"})`,
              String(cur.before || ""),
              `+++ ${afterTitle}`,
              String(cur.after || ""),
            ].join("\n");
            try {
              if (navigator.clipboard && navigator.clipboard.writeText) {
                await navigator.clipboard.writeText(diffText);
              }
              flashBtnFeedback(ev.currentTarget, "복사됨 ✓", 1600);
              showToast(cur.valuesCollected === false ? "설정 평가 내용을 클립보드에 복사했습니다." : "설정 비교 내용을 클립보드에 복사했습니다.");
            } catch (_e) {
              window.__fdaiReportDiag?.("operations", _e);
            }
          },
        },
      });
      const copyBaselineJsonBtn = domEl("button", {
        type: "button",
        className: "cs-btn cs-btn-sm",
        text: "요약 데이터 복사",
        attrs: { "data-no-float-open": "true", "data-action-surface": "copy" },
        on: {
          click: (ev) => opsCopyJson({
            id: cur.id,
            title: cur.humanTitle || cur.id,
            version: cur.ver,
            verdict: cur.label,
            drift_count: cur.count,
            observed_at: cur.timeMs ? new Date(cur.timeMs).toISOString() : cur.time,
            note: cur.note,
            before: cur.before,
            after: cur.after,
          }, "설정 기준 요약 데이터", ev.currentTarget),
        },
      });
      const chkBaselineBtn = domEl("button", {
        type: "button",
        className: "cs-btn cs-btn-sm",
        text: "체크리스트 추가",
        attrs: { "data-no-float-open": "true", "data-action-surface": "none" },
        on: {
          click: (ev) => opsAddChecklist(
            `[기준선 복구] ${cur.humanTitle || cur.id} (${cur.label} · ${cur.count})`,
            { panel: "configuration-baselines", entityId: cur.id },
            ev.currentTarget
          ),
        },
      });
      replaceInspectorBody(insp, ...opsBaselineBody(cur, [
        copyDiffBtn,
        copyBaselineJsonBtn,
        chkBaselineBtn,
        cur.isRuleGroup ? null : mkCopyLinkBtn("configuration-baselines", cur.id),
      ]));
    }
    let blPage = 1;
    let blQuery = "";
    const BL_PAGE_SIZE = 15;
    function renderBaselines() {
      syncBaselineCounts();
      opsAttachColumnPicker(document.getElementById("blTable"), document.getElementById("blColPickerHost"), "ops-baselines");
      const tbody = document.getElementById("blTableBody");
      const insp = document.getElementById("blInspectorPane");
      const pagerHost = document.getElementById("blTablePager");
      if (!tbody || !insp) return;
      if (!hydratedPanels.has("configuration-baselines")) {
        if (pagerHost) pagerHost.replaceChildren();
        tbody.replaceChildren(
          domEl(
            "tr",
            null,
            domEl(
              "td",
              { attrs: { colspan: "5" } },
              domEl("div", { className: "cs-empty-state ops-wb-empty fdai-empty-elegant" }, domEl("span", { text: "실측 기준선 드리프트 조회 중..." }))
            )
          )
        );
        renderBaselineInspector(null);
        return;
      }
      const bq = blQuery.trim().toLowerCase();
      const blSummaryEl = document.getElementById("blActiveFilterSummary");
      if (blSummaryEl) {
        const filterLbl = { all: "전체", sec: "보안 이탈", sre: "운영 이탈", live: "기준 일치" }[blFilter] || blFilter;
        blSummaryEl.textContent = bq ? `필터: ${filterLbl} · 검색 '${blQuery.trim()}'` : `필터: ${filterLbl}`;
      }
      const rows = baselineVisibleRows();
      if (!rows.length) {
        if (pagerHost) pagerHost.replaceChildren();
        tbody.replaceChildren(
          domEl(
            "tr",
            null,
            domEl(
              "td",
              { attrs: { colspan: "5" } },
              domEl("div", { className: "cs-empty-state ops-wb-empty fdai-empty-elegant" }, domEl("span", { text: "최근 7일 범위 또는 선택한 조건에 해당하는 기준선 이탈 항목이 없습니다." }))
            )
          )
        );
        renderBaselineInspector(null);
        return;
      }
      const totalPages = Math.max(1, Math.ceil(rows.length / BL_PAGE_SIZE));
      if (blPage > totalPages) blPage = totalPages;
      if (blPage < 1) blPage = 1;
      const pageRows = rows.slice((blPage - 1) * BL_PAGE_SIZE, blPage * BL_PAGE_SIZE);
      if (!rows.some((r) => r.id === selectedBlId)) selectedBlId = pageRows[0].id;
      const frag = document.createDocumentFragment();
      pageRows.forEach((b) => {
        const isActive = b.id === selectedBlId;
        const selectBl = (triggerEl) => {
          selectedBlId = b.id;
          tbody.querySelectorAll("tr[data-bl-id]").forEach((r) => {
            const on = r.getAttribute("data-bl-id") === b.id;
            r.classList.toggle("row-active", on);
            r.setAttribute("aria-selected", String(on));
          });
          renderBaselineInspector(b);
          clearDeepLinkNotFound("configuration-baselines");
          if (!b.isRuleGroup) reflectSelectedItemUrl(b.id);
          openInlineInspectorPane(insp, triggerEl, { userGesture: true });
        };
        frag.appendChild(
          domEl(
            "tr",
            {
              className: isActive ? "row-active" : "",
              style: "cursor:pointer",
              attrs: { "data-bl-id": b.id, tabindex: "0", "aria-selected": String(isActive) },
              on: {
                click: (e) => {
                  e.stopPropagation();
                  selectBl(e.currentTarget);
                },
                keydown: (e) => {
                  if (e.key === "Enter" || e.key === " ") {
                    e.preventDefault();
                    e.stopPropagation();
                    selectBl(e.currentTarget);
                  } else if (e.key === "ArrowDown" || e.key === "ArrowUp") {
                    e.preventDefault();
                    e.stopPropagation();
                    const trs = Array.from(tbody.querySelectorAll("tr[data-bl-id]"));
                    const idx = trs.indexOf(e.currentTarget);
                    if (idx >= 0 && trs.length) {
                      const nextTr = trs[(idx + (e.key === "ArrowDown" ? 1 : -1) + trs.length) % trs.length];
                      nextTr.focus();
                      nextTr.click();
                    }
                  }
                },
              },
            },
            domEl(
              "td",
              null,
              domEl("div", { className: "ops-inline-flex" }, mkIcon(b.icon, "ops-ico-sm", "/azure-icons/key-vault.svg"), domEl("strong", { attrs: { title: b.humanTitle || b.id } }, opsHighlightNode(b.ruleLabel || b.humanTitle || b.id, blQuery))),
              b.resourceLeaf ? domEl("div", { className: "ops-muted ops-mono", style: "font-size:12px;margin-top:2px", attrs: { title: b.rawResourceRef || b.resourceLeaf } }, opsHighlightNode(b.resourceLeaf, blQuery)) : null
            ),
            domEl("td", { className: "ops-mono", text: b.ver }),
            domEl("td", null, mkStatusInline(b.tone, b.label, true)),
            domEl("td", { text: b.count }),
            domEl("td", { className: "ops-mono", text: b.time })
          )
        );
      });
      tbody.replaceChildren(frag);
      if (pagerHost) {
        if (rows.length > BL_PAGE_SIZE) {
          pagerHost.replaceChildren(
            buildTablePager(rows.length, BL_PAGE_SIZE, blPage, (np) => {
              blPage = np;
              renderBaselines();
            })
          );
        } else {
          pagerHost.replaceChildren();
        }
      }
      const cur = rows.find((r) => r.id === selectedBlId) || pageRows[0];
      renderBaselineInspector(cur);
    }
    document.querySelectorAll("[data-bl-filter]").forEach((b) => b.addEventListener("click", (ev) => {
      ev.stopPropagation();
      blFilter = b.getAttribute("data-bl-filter") || "all";
      blPage = 1;
      document.querySelectorAll("[data-bl-filter]").forEach((x) => x.classList.toggle("is-active", x === b));
      if (window.FdaiUrlState && typeof window.FdaiUrlState.set === "function") {
        window.FdaiUrlState.set({ filter: blFilter === "all" ? null : blFilter });
      } else if (typeof window.fdaiOpsUrlSet === "function") {
        window.fdaiOpsUrlSet({ filter: blFilter === "all" ? null : blFilter });
      }
      renderBaselines();
    }));
    const blSearchInp = document.getElementById("blSearchInput");
    const blSearchDebounced = opsDebounce(() => renderBaselines(), 180);
    blSearchInp?.addEventListener("input", () => {
      blQuery = blSearchInp.value || "";
      blPage = 1;
      blSearchDebounced();
    });
    blSearchInp?.addEventListener("keydown", (e) => {
      if (e.key === "Escape") {
        e.preventDefault();
        blSearchInp.value = "";
        blQuery = "";
        blPage = 1;
        renderBaselines();
      }
    });
    document.querySelectorAll("[data-bl-view]").forEach((b) => b.addEventListener("click", (ev) => {
      ev.stopPropagation();
      const v = b.getAttribute("data-bl-view");
      blView = v || "drift";
      document.querySelectorAll("[data-bl-view]").forEach((x) => { const on = x === b; x.classList.toggle("is-active", on); x.setAttribute("aria-selected", String(on)); });
      const nextFilter = v === "review" ? "sre" : "all";
      blFilter = nextFilter;
      blPage = 1;
      document.querySelectorAll("[data-bl-filter]").forEach((x) => x.classList.toggle("is-active", (x.getAttribute("data-bl-filter") || "all") === nextFilter));
      renderBaselines();
    }));
    // The table shows one page, so a column sort has to order the whole list before paging.
    document.getElementById("blTable")?.addEventListener("fdai:sort", (ev) => {
      ev.preventDefault();
      blSort = ev.detail;
      blPage = 1;
      renderBaselines();
    });
    /* deferred via registerPanelRenderer("configuration-baselines") (Wave 4 R040) */

    /* ---------------- 7. ALERT-QUALITY PROPOSAL FORM ---------------- */
    let aqViewMode = "core";
    let aqViewChosen = false;
    const AQ_AXIS_HINTS = {
      evaluation: {
        hint: "예: 15분 내 5회 이상 재시작 시 알림 (또는 임계치 180ms)",
        placeholder: "예: 15분 내 5회 이상 재시작 시 알림",
      },
      routing: {
        hint: "예: oncall-sre-primary (알림을 받을 담당 팀 또는 채널)",
        placeholder: "예: oncall-sre-primary",
      },
      suppression: {
        hint: "예: 15m, 30m 또는 야간 억제 창 02:00-04:00",
        placeholder: "예: 15m 또는 02:00-04:00",
      },
    };
    function syncAqViewChips(coreCnt, sigCnt) {
      const totalCnt = (coreCnt || 0) + (sigCnt || 0);
      const coreBtn = document.getElementById("aqViewCoreBtn");
      const sigBtn = document.getElementById("aqViewSignalsBtn");
      const allBtn = document.getElementById("aqViewAllBtn");
      if (coreBtn) coreBtn.textContent = typeof coreCnt === "number" ? `핵심 알림 규칙만 (${coreCnt})` : "핵심 알림 규칙만";
      if (sigBtn) sigBtn.textContent = typeof sigCnt === "number" ? `분석기 세부 신호 (${sigCnt})` : "분석기 세부 신호";
      if (allBtn) allBtn.textContent = typeof coreCnt === "number" ? `전체 보기 (${totalCnt})` : "전체 보기";
      document.querySelectorAll("[data-aq-view]").forEach((btn) => {
        const on = (btn.getAttribute("data-aq-view") || "core") === aqViewMode;
        btn.classList.toggle("is-active", on);
        btn.setAttribute("aria-pressed", String(on));
      });
    }
    document.querySelectorAll("[data-aq-view]").forEach((btn) => {
      btn.addEventListener("click", () => {
        aqViewMode = btn.getAttribute("data-aq-view") || "core";
        aqViewChosen = true;
        syncAqViewChips();
        if (opsAlertQualityData) {
          hydrateAlertQualityPanel(opsAlertQualityData);
        }
      });
    });
    function updateAqPreview() {
      const rule = document.getElementById("aqRuleSelect")?.value || "";
      const axis = document.getElementById("aqAxisSelect")?.value || "evaluation";
      const valInput = document.getElementById("aqValueInput");
      const val = valInput?.value || "";
      const axisMeta = AQ_AXIS_HINTS[axis] || AQ_AXIS_HINTS.evaluation;
      const hintEl = document.getElementById("aqAxisHint");
      if (hintEl) hintEl.textContent = axisMeta.hint;
      if (valInput) valInput.setAttribute("placeholder", axisMeta.placeholder);
      const box = document.getElementById("aqPreviewBox");
      if (box) {
        if (!rule) {
          box.replaceChildren(
            domEl("strong", { text: `제안 미리보기 (${axis})` }),
            domEl("div", { className: "ops-muted", text: "선택 가능한 실측 규칙이 없습니다." })
          );
        } else {
          const ruleLabel = hRule(rule);
          const axisMap = { evaluation: "평가 임계·주기", routing: "수신 그룹 라우팅", suppression: "억제 규칙" };
          box.replaceChildren(
            domEl("strong", { text: `제안 미리보기 (${axisMap[axis] || axis})` }),
            domEl("div", { className: "diff-line-del", text: `- ${ruleLabel} (기존 기준 유지)` }),
            domEl("div", { className: "diff-line-add", text: `+ ${ruleLabel} → ${val || "(값 입력 필요)"} (관찰 전용 검토 초안)` })
          );
        }
      }
    }
    document.querySelectorAll("[data-aq-pick]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const [rule, axis, val] = (btn.getAttribute("data-aq-pick") || "").split("|");
        const rEl = document.getElementById("aqRuleSelect");
        const aEl = document.getElementById("aqAxisSelect");
        const vEl = document.getElementById("aqValueInput");
        if (rEl && rule) rEl.value = rule;
        if (aEl && axis) aEl.value = axis;
        if (vEl && val) vEl.value = val;
        updateAqPreview();
        showToast(`${hRule(rule)} 항목을 개선 제안 폼에 불러왔습니다.`);
      });
    });
    ["aqRuleSelect", "aqAxisSelect", "aqValueInput"].forEach((id) => {
      const el = document.getElementById(id);
      el?.addEventListener("input", updateAqPreview);
      el?.addEventListener("change", updateAqPreview);
    });
    document.getElementById("aqProposalForm")?.addEventListener("submit", (e) => {
      e.preventDefault();
      const ruleVal = (document.getElementById("aqRuleSelect")?.value || "").trim();
      const propVal = (document.getElementById("aqValueInput")?.value || "").trim();
      if (!ruleVal) {
        showToast("대상 규칙을 먼저 선택해 주세요.");
        return;
      }
      if (!propVal) {
        showToast("제안 값(임계치·수신 그룹·억제 시간)을 입력해 주세요.");
        document.getElementById("aqValueInput")?.focus();
        return;
      }
      if (!document.getElementById("aqPrecheck")?.checked) {
        showToast("사전 준비된 처리 규칙 확인 체크박스를 선택해 주세요.");
        return;
      }
      const submitBtn = e.currentTarget?.querySelector('button[type="submit"]');
      const axis = document.getElementById("aqAxisSelect")?.value || "evaluation";
      if (!openChatWithPrompt(`${ruleVal} 규칙의 ${axis} 개선안(${propVal})을 모의 검증 초안으로 검토해 줘. 실제 규칙을 변경하거나 큐에 등록하지 마.`)) return;
      flashBtnFeedback(submitBtn, "초안 검토", 1800);
      showToast("개선안 초안을 채팅에서 검토하세요. 규칙 변경·초안 저장·큐 등록은 수행하지 않았습니다.");
    });

    /* ---------------- 8. DETECTION-READINESS COVERAGE MATRIX ---------------- */
    const DET_ROWS = [];
    let detSel = { row: 0, col: "" };
    let detQuery = "";
    // What the API reports per source. It has no per-signal coverage, so no column claims one.
    const DET_LIVE_COLS = ["수집 상태", "수집 범위", "최신 기록", "담당", "제한 사항"];
    let DET_COLS = DET_LIVE_COLS;
    function renderDetectionMatrix() {
      DET_COLS = DET_LIVE_COLS;
      document.querySelectorAll("#detMatrixTable thead th[data-det-col]").forEach((th, i) => { th.textContent = DET_COLS[i]; });
      if (!DET_COLS.includes(detSel.col)) detSel.col = DET_COLS[0];
      const body = document.getElementById("detMatrixBody");
      const pane = document.getElementById("detDetailPane");
      if (!body || !pane) return;
      if (!DET_ROWS.length) {
        body.replaceChildren(
          domEl("tr", null, domEl("td", { attrs: { colspan: "7" }, style: "text-align:center;padding:18px;color:var(--cs-text-soft)", text: "수집된 탐지 커버리지 매트릭스 레코드가 없습니다 (미측정)." }))
        );
        replaceInspectorBody(
          pane,
          mkEmptyBox(
            "탐지 커버리지 데이터 없음 (미측정)",
            "상태 전이 커버리지 원장 또는 관측 캠페인 소스가 아직 수집되지 않았습니다. 미수집 항목은 0% 또는 정상으로 대체하지 않습니다."
          )
        );
        return;
      }
      const dq = detQuery.trim().toLowerCase();
      const visibleEntries = DET_ROWS.map((r, ri) => ({ r, ri })).filter(({ r }) => {
        if (!dq) return true;
        const cellTxt = (r.cells || []).map(([lbl]) => lbl).join(" ");
        return `${r.type || ""} ${r.rawId || ""} ${r.detail || ""} ${r.rawLimitation || ""} ${cellTxt}`.toLowerCase().includes(dq);
      });
      if (!visibleEntries.length) {
        body.replaceChildren(
          domEl("tr", null, domEl("td", { attrs: { colspan: "7" }, style: "text-align:center;padding:18px;color:var(--cs-text-soft)", text: "검색 조건에 일치하는 탐지 커버리지 항목이 없습니다." }))
        );
        return;
      }
      const frag = document.createDocumentFragment();
      visibleEntries.forEach(({ r, ri }) => {
        const hasPct = typeof r.pct === "number" && Number.isFinite(r.pct);
        const pct = hasPct ? Math.max(0, Math.min(100, r.pct)) : null;
        const isRowActive = detSel.row === ri;
        const selectDetRow = (colOverride) => {
          const nextCol = colOverride || detSel.col || DET_COLS[0];
          detSel = { row: ri, col: nextCol };
          clearDeepLinkNotFound("detection-readiness");
          reflectSelectedItemUrl(r.rawId || r.type);
          renderDetectionMatrix();
          const freshTrigger = colOverride
            ? body.querySelector(`.ops-matrix-btn[data-det-r="${ri}"][data-det-c="${CSS.escape(nextCol)}"]`)
            : body.querySelector(`tr[data-det-row-idx="${ri}"]`);
          openInlineInspectorPane(pane, freshTrigger || body.querySelector(`tr[data-det-row-idx="${ri}"]`), { userGesture: true });
        };
        const tr = domEl("tr", {
          className: isRowActive ? "row-active" : "",
          style: "cursor:pointer",
          attrs: {
            "data-det-row-id": r.rawId || r.type,
            "data-det-row-idx": String(ri),
            tabindex: "0",
            "aria-selected": String(isRowActive),
          },
          on: {
            click: (e) => {
              if (e.target instanceof Element && e.target.closest(".ops-matrix-btn")) return;
              selectDetRow(null);
            },
            keydown: (e) => {
              if (e.target === e.currentTarget && (e.key === "Enter" || e.key === " ")) {
                e.preventDefault();
                selectDetRow(null);
              }
            },
          },
        });
        tr.appendChild(domEl("td", null, domEl("span", { className: "ops-inline-flex" }, mkIcon(r.icon, "ops-ico-sm"), domEl("strong", { text: r.type }))));
        (r.cells || []).forEach(([lbl, tone], ci) => {
          const st = safeTone(tone);
          const colName = DET_COLS[ci] || "";
          // In live data "없음" under the limitation column is a known good value, not missing data.
          const isUnm = st === "neutral" || (st !== "live" && /미측정|미수집|공백|누락|없음/.test(String(lbl || "")));
          const sym = isUnm ? "○" : (st === "live" ? "✓" : st === "sec" ? "×" : "!");
          const btn = domEl(
            "div",
            {
              className: `ops-matrix-btn${isUnm ? " is-unmeasured" : ""}${detSel.row === ri && detSel.col === colName ? " is-active" : ""}`,
              attrs: {
                role: "gridcell",
                tabindex: detSel.row === ri && detSel.col === colName ? "0" : "-1",
                "data-det-r": String(ri),
                "data-det-c": colName,
                "data-ut-title": `${r.type} · ${colName}`,
                "data-ut-val": `${sym} ${lbl}`,
                "data-ut-meta": hasPct ? `전체 평가율 ${pct}% (${r.count})` : `상태: ${r.count || "미측정 (0%와 구분)"}`,
                "data-ut-tone": isUnm ? "neutral" : st,
              },
              on: {
                click: (e) => {
                  e.stopPropagation();
                  selectDetRow(colName || DET_COLS[0]);
                },
                keydown: (e) => {
                  if (e.key === "Enter" || e.key === " ") {
                    e.preventDefault();
                    e.stopPropagation();
                    selectDetRow(colName || DET_COLS[0]);
                  }
                },
              },
            },
            domEl("span", { className: "ops-matrix-sym", style: `color:var(--sig-${isUnm ? "auto" : st})`, text: sym }),
            lbl
          );
          tr.appendChild(domEl("td", null, btn));
        });
        tr.appendChild(
          domEl(
            "td",
            null,
            hasPct
              ? domEl(
                  "div",
                  { className: "ops-inline-flex" },
                  domEl("div", { className: "ops-meter-track", style: "width:68px" }, domEl("div", { className: `ops-meter-fill ${pct < 70 ? "is-sec" : pct < 95 ? "is-sre" : ""}`, style: `width:${pct}%` })),
                  domEl("span", { className: "ops-mono", text: `${pct}%` })
                )
              : domEl(
                  "div",
                  { className: "ops-inline-flex", attrs: { "data-ut-title": `${r.type} · 평가율 미측정`, "data-ut-val": r.pctNote ? "미측정 (0% 아님)" : "미수집 (0% 아님)", "data-ut-meta": r.pctNote || "관측 소스가 연결되지 않아 0%로 대체하지 않았습니다.", "data-ut-tone": "neutral" } },
                  domEl("div", { className: "ops-meter-track cs-track-unmeasured", style: "width:68px" }),
                  domEl("span", { className: "ops-muted", text: r.pctLabel || "미수집" })
                )
          )
        );
        frag.appendChild(tr);
      });
      body.replaceChildren(frag);
      const cur = DET_ROWS[detSel.row] || DET_ROWS[0];
      if (!cur) return;
      replaceInspectorBody(pane, ...opsDetectionBody(cur));
    }
    /* 15-trend Fleet Threat Coverage Matrix hydrated in 12-threat-coverage-matrix.js (SRP split) */
    const detSearch = document.getElementById("detSearchInput");
    const detClear = document.getElementById("detSearchClear");
    const detSearchDebounced = opsDebounce(() => renderDetectionMatrix(), 180);
    detSearch?.addEventListener("input", () => {
      detQuery = detSearch.value || "";
      if (detClear) detClear.hidden = !detQuery;
      detSearchDebounced();
    });
    detClear?.addEventListener("click", () => {
      if (detSearch) detSearch.value = "";
      detQuery = "";
      if (detClear) detClear.hidden = true;
      renderDetectionMatrix();
    });
    document.getElementById("detResetFilter")?.addEventListener("click", () => {
      detQuery = "";
      if (detSearch) detSearch.value = "";
      if (detClear) detClear.hidden = true;
      detSel = { row: 0, col: "메트릭" };
      renderDetectionMatrix();
    });
    /* deferred via registerPanelRenderer("detection-readiness") (Wave 4 R040) */

    /* ---------------- 9. CONVERSATION-DELIVERY ---------------- */
    const DELIV_ROWS = [];
    let delivCh = "all";
    function syncDeliveryCounts() {
      const total = DELIV_ROWS.length;
      document.querySelectorAll("[data-deliv-ch]").forEach((btn) => {
        const ch = btn.getAttribute("data-deliv-ch") || "all";
        const cnt = ch === "all"
          ? total
          : DELIV_ROWS.filter((r) => String(r.ch || "").toLowerCase() === ch.toLowerCase()).length;
        btn.textContent = ch === "all" ? `전체 채널 (${cnt})` : `${ch} (${cnt})`;
        const on = ch.toLowerCase() === delivCh.toLowerCase();
        btn.classList.toggle("is-active", on);
        btn.setAttribute("aria-pressed", String(on));
      });
    }
    function renderDelivery() {
      syncDeliveryCounts();
      const tbody = document.getElementById("delivTableBody");
      if (!tbody) return;
      const rows = DELIV_ROWS.filter((r) => delivCh === "all" || String(r.ch || "").toLowerCase() === delivCh.toLowerCase());
      const sumEl = document.getElementById("delivFilterSummary");
      if (sumEl) {
        const chLabel = delivCh === "all" ? "전체 채널" : delivCh;
        sumEl.textContent = `표시 ${rows.length} / 전체 ${DELIV_ROWS.length}건 · 선택 채널: ${chLabel}`;
      }
      if (!rows.length) {
        const msg = !DELIV_ROWS.length
          ? "수집된 알림 전송 이력이 없습니다 (미측정 또는 0건)."
          : `선택한 채널(${delivCh})에 전송 이력이 없습니다.`;
        tbody.replaceChildren(
          domEl("tr", null, domEl("td", { attrs: { colspan: "6" }, style: "text-align:center;padding:18px;color:var(--cs-text-soft)", text: msg }))
        );
        return;
      }
      const frag = document.createDocumentFragment();
      rows.forEach((r) => {
        frag.appendChild(
          domEl(
            "tr",
            {
              style: "cursor:pointer",
              attrs: { "data-deliv-id": r.id },
              on: {
                click: () => {
                  clearDeepLinkNotFound("conversation-delivery");
                  openDetailDrawer(
                    `${r.ch} 채널 알림 전송 · ${r.status}`,
                    `전송 시각 ${r.time} · 채널 ${r.ch}`,
                    [
                      ["연계 항목", r.ref],
                      ["완료/지연", r.latency],
                    ],
                    `${r.ch} 채널 알림 전송 결과(${r.status})입니다.`,
                    {
                      itemId: r.id,
                      badgeText: r.status,
                      badgeTone: r.tone,
                      techFacts: [["전송 ID", r.id]],
                      footerLinks: [{ label: "대화 검색에서 보기 →", href: buildPanelItemUrl("conversation-search", r.rawConversationId || r.id) }],
                    }
                  );
                },
              },
            },
            domEl("td", { className: "ops-mono" }, domEl("strong", { text: r.id })),
            domEl("td", null, domEl("span", { className: "ops-muted", text: r.ch })),
            domEl("td", { text: r.ref }),
            domEl("td", null, mkStatusInline(r.tone, r.status, true)),
            domEl("td", { className: "ops-mono", text: r.latency }),
            domEl("td", { className: "ops-mono", text: r.time })
          )
        );
      });
      tbody.replaceChildren(frag);
    }
    let delivFilterSeq = 0;
    document.querySelectorAll("[data-deliv-ch]").forEach((b) => b.addEventListener("click", () => {
      delivCh = b.getAttribute("data-deliv-ch") || "all";
      delivFilterSeq += 1;
      renderDelivery();
      const sumEl = document.getElementById("delivFilterSummary");
      if (sumEl) sumEl.setAttribute("data-filter-seq", String(delivFilterSeq));
      const cnt = DELIV_ROWS.filter((r) => delivCh === "all" || String(r.ch || "").toLowerCase() === delivCh.toLowerCase()).length;
      showToast(delivCh === "all" ? `전체 채널 전송 이력 ${cnt}건 표시` : `${delivCh} 채널 필터 적용 (${cnt}건)`);
    }));
    /* deferred via registerPanelRenderer("conversation-delivery") (Wave 4 R040) */

    /* ---------------- 10. WORKFLOW-APPS KANBAN ---------------- */
    const WF_CARDS = [];
    let wfMode = "all";
    let wfViewMode = "board";
    let wfQuery = "";
    let wfStageFilter = "all";
    let wfPage = 1;
    const WF_PAGE_SIZE = 9;
    function filteredWfCards() {
      const q = wfQuery.trim().toLowerCase();
      return WF_CARDS.filter((c) => {
        const isFailedWf = c.tone === "sec" || c.tone === "sre" || /실패|오류|차단|지연|fail|error|warn/i.test(`${c.status || ""} ${c.desc || ""}`);
        const mOk = wfMode === "all" || (wfMode === "failed" ? isFailedWf : c.mode === wfMode);
        const qOk = !q || `${c.title} ${c.rawSlug || ""} ${c.id || ""} ${c.meta || ""} ${c.status || ""}`.toLowerCase().includes(q);
        return mOk && qOk;
      });
    }
    function syncWfSummary() {
      const filtered = filteredWfCards();
      const enforceCnt = WF_CARDS.filter((c) => c.mode === "enforce").length;
      const shadowCnt = WF_CARDS.filter((c) => c.mode === "shadow").length;
      const failedCnt = WF_CARDS.filter((c) => c.tone === "sec" || c.tone === "sre" || /실패|오류|차단|지연|fail|error|warn/i.test(`${c.status || ""} ${c.desc || ""}`)).length;
      document.querySelectorAll("[data-wf-mode]").forEach((btn) => {
        const m = btn.getAttribute("data-wf-mode") || "all";
        if (m === "all") btn.textContent = `전체 (${WF_CARDS.length})`;
        else if (m === "enforce") btn.textContent = `실제 적용 (${enforceCnt})`;
        else if (m === "shadow") btn.textContent = `감시 전용 (${shadowCnt})`;
        else if (m === "failed") btn.textContent = `실패 · 주의 (${failedCnt})`;
        const on = m === wfMode;
        btn.classList.toggle("is-active", on);
        btn.setAttribute("aria-pressed", String(on));
      });
      const sumEl = document.getElementById("wfFilterSummary");
      if (sumEl) {
        const modeLbl = wfMode === "all" ? "전체" : (wfMode === "enforce" ? "실제 적용" : (wfMode === "failed" ? "실패 · 주의" : "관찰 전용"));
        const viewLbl = wfViewMode === "schedule" ? "스케줄 타임라인" : "단계 보드";
        sumEl.textContent = `표시 ${filtered.length} / 전체 ${WF_CARDS.length}건 · 모드: ${modeLbl} · 보기: ${viewLbl}`;
      }
      const boardShell = document.getElementById("wfBoardShell");
      const sched = document.getElementById("wfSchedulePane");
      if (boardShell) boardShell.hidden = wfViewMode !== "board";
      if (sched) sched.hidden = wfViewMode !== "schedule";
      document.querySelectorAll('[data-panel-id="workflow-apps"] [data-mode-switch-btn]').forEach((b) => {
        const on = (b.getAttribute("data-mode-switch-btn") || "board") === wfViewMode;
        b.classList.toggle("is-active", on);
        b.setAttribute("aria-pressed", String(on));
      });
    }
    function makeWfCardButton(c) {
      const wfId = c.id || c.title;
      const displayTitle = c.humanTitle || c.title;
      const slugSub = c.meta;
      return domEl(
        "button",
        {
          type: "button",
          className: "kanban-card",
          attrs: { "data-wf-id": wfId },
          on: {
            click: () => {
              clearDeepLinkNotFound("workflow-apps");
              openDetailDrawer(
                displayTitle,
                c.col,
                [
                  [opsTx("설정된 모드", "Set mode"), c.mode === "enforce" ? opsTx("실제 적용", "Applies changes") : opsTx("감시 전용", "Observe only")],
                  [opsTx("출처", "Origin"), c.meta],
                  c.version ? [opsTx("버전", "Version"), c.version] : null,
                  c.createdMs ? [opsTx("등록 시각", "Registered at"), formatEventClockWithDate(c.createdMs)] : null,
                  c.runs ? [opsTx("최근 실행", "Recent runs"), c.runs.length ? opsTx(`${c.runs.length}건`, String(c.runs.length)) : opsTx("실행 기록 없음", "No run recorded")] : null,
                ].filter(Boolean),
                opsWorkflowText(c),
                {
                  itemId: wfId,
                  badgeText: "실행하지 않음",
                  badgeTone: "neutral",
                  techFacts: [["워크플로 ID", wfId]],
                  footerLinks: c.runs?.length
                    ? [{ label: opsTx("실행 기록 보기 →", "Open runs →"), href: buildPanelItemUrl("processes", c.runs[0].process_id) }]
                    : [],
                }
              );
            },
          },
        },
        domEl("strong", { text: displayTitle }),
        domEl("span", { className: "wb-item-sub", text: slugSub }),
        mkStatusInline(c.tone, hCleanParens(c.status), true)
      );
    }
    function resetWfFilters() {
      wfMode = "all";
      wfStageFilter = "all";
      wfQuery = "";
      wfPage = 1;
      const wfInp = document.getElementById("wfSearchInput");
      if (wfInp) wfInp.value = "";
      document.querySelectorAll("[data-wf-mode]").forEach((x) => x.classList.toggle("is-active", x.getAttribute("data-wf-mode") === "all"));
      renderWfKanban();
      renderWfSchedule();
      showToast("워크플로 필터를 초기화했습니다.");
    }
    function renderWfSchedule() {
      const sched = document.getElementById("wfSchedulePane");
      if (!sched) return;
      const items = filteredWfCards();
      if (!items.length) {
        const msg = !WF_CARDS.length
          ? "수집된 자동화 워크플로 일정이 없습니다 (미측정 또는 0건)."
          : "선택한 조건에 해당하는 워크플로가 없습니다.";
        const resetBtn = WF_CARDS.length
          ? domEl("button", { type: "button", className: "cs-btn cs-btn-sm", text: "필터 초기화", attrs: { "data-no-float-open": "true" }, on: { click: resetWfFilters } })
          : null;
        sched.replaceChildren(domEl("div", { className: "cs-empty-state ops-wb-empty fdai-empty-elegant" }, domEl("span", { text: msg }), resetBtn));
        return;
      }
      const frag = document.createDocumentFragment();
      items.forEach((c) => {
        const wfId = c.id || c.title;
        const displayTitle = c.humanTitle || c.title;
        frag.appendChild(
          domEl(
            "div",
            { className: "ops-timeline-lane", attrs: { "data-wf-sched-id": wfId } },
            domEl("strong", { text: displayTitle }),
            domEl(
              "div",
              { className: "ops-timeline-slots", style: "grid-template-columns:repeat(4,minmax(0,1fr))" },
              domEl("button", {
                type: "button",
                className: "ops-slot-pill",
                text: c.col,
                on: { click: () => makeWfCardButton(c).click() },
              }),
              domEl("span", { className: "ops-slot-pill", text: hCleanParens(c.status) }),
              domEl("span", { className: "ops-slot-pill", text: c.meta }),
              domEl("span", { className: "ops-slot-pill is-future", text: c.mode === "enforce" ? "실제 적용" : "관찰 전용" })
            )
          )
        );
      });
      sched.replaceChildren(frag);
    }
    function renderWfKanban() {
      syncWfSummary();
      const board = document.getElementById("wfKanbanBoard");
      const kpiBar = document.getElementById("wfStageKpiBar");
      const pagerHost = document.getElementById("wfBoardPager");
      if (!board) return;
      const cols = ["대기 · 계획", "실행 중", "승인 요청 대기", "검증 완료"];
      const filtered = filteredWfCards();
      const colCounts = cols.map((col) => filtered.filter((c) => c.col === col).length);
      const nonEmptyCols = colCounts.filter((n) => n > 0).length;
      const maxColCount = Math.max(0, ...colCounts);
      const useAdaptiveGrid = filtered.length > 0 && nonEmptyCols <= 1 && maxColCount >= 6;

      if (useAdaptiveGrid) {
        if (kpiBar) {
          kpiBar.hidden = false;
          kpiBar.replaceChildren(
            ...cols.map((col, idx) => {
              const cnt = colCounts[idx];
              const active = wfStageFilter === col || (wfStageFilter === "all" && cnt > 0);
              return domEl(
                "button",
                {
                  type: "button",
                  className: `ops-wf-kpi-btn${active ? " is-active" : ""}`,
                  attrs: { "aria-pressed": String(active) },
                  on: {
                    click: () => {
                      wfStageFilter = wfStageFilter === col ? "all" : col;
                      wfPage = 1;
                      renderWfKanban();
                    },
                  },
                },
                domEl("span", { text: col }),
                domEl("span", { className: `cs-badge tone-${cnt > 0 ? "live" : "neutral"}`, text: `${cnt}건` })
              );
            })
          );
        }
        const stageItems = wfStageFilter === "all" ? filtered : filtered.filter((c) => c.col === wfStageFilter);
        const totalPages = Math.max(1, Math.ceil(stageItems.length / WF_PAGE_SIZE));
        if (wfPage > totalPages) wfPage = totalPages;
        if (wfPage < 1) wfPage = 1;
        const pageRows = stageItems.slice((wfPage - 1) * WF_PAGE_SIZE, wfPage * WF_PAGE_SIZE);
        board.className = "ops-wf-adaptive-grid";
        if (!pageRows.length) {
          const resetBtn = WF_CARDS.length
            ? domEl("button", { type: "button", className: "cs-btn cs-btn-sm", text: "필터 초기화", attrs: { "data-no-float-open": "true" }, on: { click: resetWfFilters } })
            : null;
          board.replaceChildren(domEl("div", { className: "cs-empty-state ops-wb-empty", style: "grid-column:1/-1" }, domEl("span", { text: "선택한 단계·검색 조건에 해당하는 워크플로가 없습니다." }), resetBtn));
        } else {
          board.replaceChildren(...pageRows.map((c) => makeWfCardButton(c)));
        }
        if (pagerHost) {
          if (stageItems.length > WF_PAGE_SIZE) {
            pagerHost.replaceChildren(
              buildTablePager(stageItems.length, WF_PAGE_SIZE, wfPage, (np) => {
                wfPage = np;
                renderWfKanban();
              })
            );
          } else {
            pagerHost.replaceChildren();
          }
        }
        renderWfSchedule();
        return;
      }

      if (kpiBar) kpiBar.hidden = true;
      if (pagerHost) pagerHost.replaceChildren();
      board.className = "kanban-board";
      const frag = document.createDocumentFragment();
      cols.forEach((col) => {
        const items = filtered.filter((c) => c.col === col);
        const colEl = domEl(
          "div",
          { className: "kanban-col" },
          domEl("div", { className: "kanban-col-head" }, domEl("span", { text: col }), domEl("span", { className: "tab-count", text: String(items.length) }))
        );
        if (!items.length) {
          colEl.appendChild(domEl("span", { className: "ops-muted", style: "padding:8px", text: "해당 모드 항목 없음" }));
        } else {
          items.forEach((c) => colEl.appendChild(makeWfCardButton(c)));
        }
        frag.appendChild(colEl);
      });
      board.replaceChildren(frag);
      renderWfSchedule();
    }
    const wfSearch = document.getElementById("wfSearchInput");
    const wfClear = document.getElementById("wfSearchClear");
    const wfSearchDebounced = opsDebounce(() => renderWfKanban(), 220);
    wfSearch?.addEventListener("input", () => { wfQuery = wfSearch.value || ""; wfPage = 1; if (wfClear) wfClear.hidden = !wfQuery; wfSearchDebounced(); });
    wfSearch?.addEventListener("keydown", (e) => {
      if (e.key === "Escape") {
        e.preventDefault();
        wfSearch.value = "";
        wfQuery = "";
        wfPage = 1;
        if (wfClear) wfClear.hidden = true;
        renderWfKanban();
      }
    });
    wfClear?.addEventListener("click", () => { if (wfSearch) wfSearch.value = ""; wfQuery = ""; wfPage = 1; wfClear.hidden = true; renderWfKanban(); });
    document.getElementById("wfExportJsonlBtn")?.addEventListener("click", (ev) => {
      opsExportJsonl(filteredWfCards(), "fdai-workflow-apps.jsonl", ev.currentTarget);
    });
    let wfActionSeq = 0;
    document.querySelectorAll("[data-wf-mode]").forEach((b) => b.addEventListener("click", () => {
      wfMode = b.getAttribute("data-wf-mode") || "all";
      wfPage = 1;
      wfActionSeq += 1;
      renderWfKanban();
      const sumEl = document.getElementById("wfFilterSummary");
      if (sumEl) sumEl.setAttribute("data-action-seq", String(wfActionSeq));
      const cnt = filteredWfCards().length;
      showToast(`자동화 실행 필터 적용: ${b.textContent || wfMode} (${cnt}건)`);
    }));
    document.querySelectorAll('[data-panel-id="workflow-apps"] [data-mode-switch-btn]').forEach((b) => b.addEventListener("click", () => {
      wfViewMode = b.getAttribute("data-mode-switch-btn") || "board";
      wfActionSeq += 1;
      renderWfKanban();
      const sumEl = document.getElementById("wfFilterSummary");
      if (sumEl) sumEl.setAttribute("data-action-seq", String(wfActionSeq));
      showToast(wfViewMode === "schedule" ? `스케줄 타임라인 보기 (${WF_CARDS.length}건)` : `칸반 단계 보드 보기 (${WF_CARDS.length}건)`);
    }));
    /* deferred via registerPanelRenderer("workflow-apps") (Wave 4 R040) */

    /* ---------------- 11. AUTOMATION-BLUEPRINTS ---------------- */
    const BLUEPRINTS = [];
    function renderBlueprints() {
      const grid = document.getElementById("bpCardGrid");
      if (!grid) return;
      const q = (document.getElementById("bpSearchInput")?.value || "").trim().toLowerCase();
      const st = document.getElementById("bpStateFilter")?.value || "all";
      const rows = BLUEPRINTS.filter((b) => (st === "all" || b.state === st) && (!q || `${b.id} ${b.title} ${b.scope} ${b.tools}`.toLowerCase().includes(q)));
      if (!rows.length) {
        const msg = !BLUEPRINTS.length
          ? "수집된 자동화 템플릿이 없습니다 (미측정 또는 0건)."
          : "조건에 일치하는 자동화 템플릿이 없습니다.";
        grid.replaceChildren(domEl("div", { className: "ops-wb-empty", style: "grid-column:1/-1", text: msg }));
        return;
      }
      const frag = document.createDocumentFragment();
      rows.forEach((bp) => {
        frag.appendChild(
          domEl(
            "article",
            { className: "surface-card", attrs: { "data-bp-id": bp.id } },
            domEl("div", { className: "ops-tile-head" }, domEl("span", { className: "ops-muted", text: bp.mode }), mkBadge(bp.tone, bp.stateLabel, true)),
            domEl("strong", { style: "font-size:14px", text: bp.title }),
            mkKv("적용 범위", bp.scope, { mono: true }),
            mkKv("격리 프로필", bp.iso, { mono: true }),
            mkKv("허용 도구", bp.tools, { mono: true }),
            mkKv("추정 비용 · 모드", `${bp.cost} · ${bp.mode}`),
            domEl("button", {
              type: "button",
              className: "cs-btn cs-btn-sm",
              attrs: { "data-action-surface": "sidebar" },
              text: "상세 · 격리 정책 확인",
              on: {
                click: () => {
                  clearDeepLinkNotFound("automation-blueprints");
                  openDetailDrawer(
                    bp.title,
                    `상태: ${bp.stateLabel} · ${bp.mode}`,
                    [["적용 범위", bp.scope], ["격리 프로필", bp.iso], ["허용 도구", bp.tools], ["추정 비용", bp.cost]],
                    "자동화 템플릿 후보의 격리 프로필과 허용 도구 경계입니다. 신규 템플릿은 기본 감시 전용 (Shadow) 모드로 시작합니다.",
                    {
                      itemId: bp.id,
                      badgeText: bp.stateLabel,
                      badgeTone: bp.tone,
                      techFacts: [["템플릿 ID", bp.id]],
                      footerLinks: [{ label: "승격 게이트 확인 →", href: buildPanelItemUrl("promotion-gates", bp.id) }],
                    }
                  );
                },
              },
            })
          )
        );
      });
      grid.replaceChildren(frag);
    }
    document.getElementById("bpSearchInput")?.addEventListener("input", opsDebounce(() => renderBlueprints(), 220));
    document.getElementById("bpStateFilter")?.addEventListener("change", renderBlueprints);
    /* deferred via registerPanelRenderer("automation-blueprints") (Wave 4 R040) */

    /* ---------------- 12. PROCESSES (EXECUTION DAG + ROOMS) ---------------- */
    const PROCESSES = {};
    let selectedProcId = "";
    let procQuery = "";
    let lastProcDagSig = "";
    let selectedProcStepIdx = -1;
    function renderProcesses() {
      const selEl = document.getElementById("procSelector");
      const dag = document.getElementById("procDagStrip");
      const rooms = document.getElementById("procRoomsGrid");
      const meta = document.getElementById("procMetaPane");
      const allIds = Object.keys(PROCESSES);
      const pq = procQuery.trim().toLowerCase();
      const ids = pq
        ? allIds.filter((id) => {
            const it = PROCESSES[id] || {};
            return `${id} ${it.humanTitle || ""} ${it.title || ""} ${it.target || ""} ${it.workflow || ""} ${it.status || ""}`.toLowerCase().includes(pq);
          })
        : allIds;
      const nextSig = `${pq}|${selectedProcId}|${selectedProcStepIdx}|${ids.map((id) => `${id}:${PROCESSES[id]?.status}:${PROCESSES[id]?.revision}`).join(",")}`;
      if (nextSig === lastProcDagSig && dag && dag.childElementCount > 0) return;
      lastProcDagSig = nextSig;
      if (!allIds.length) {
        if (selEl) selEl.replaceChildren(domEl("span", { className: "ops-muted", text: "실행 중인 프로세스 없음" }));
        if (dag) dag.replaceChildren(mkEmptyBox("실행 중인 작업 없음", "운영 이력에 기록된 활성·최근 실행 작업이 없습니다."));
        if (rooms) rooms.replaceChildren();
        if (meta) replaceInspectorBody(meta, mkEmptyBox("선택된 프로세스 없음", "실행 인스턴스가 기록되면 대상 리소스, 워크플로 버전 및 저널 리비전이 표시됩니다."));
        return;
      }
      if (!ids.length) {
        if (selEl) selEl.replaceChildren(domEl("span", { className: "ops-muted", text: "검색 결과 없음" }));
        return;
      }
      if (!PROCESSES[selectedProcId] || !ids.includes(selectedProcId)) selectedProcId = ids[0];
      if (selEl) {
        selEl.replaceChildren(
          ...ids.map((id) => {
            const item = PROCESSES[id];
            return domEl("button", {
              type: "button",
              className: `wb-chip ${id === selectedProcId ? "is-active" : ""}`,
              text: item.chipLabel || `${id} (${item.status})`,
              attrs: { "data-proc-id": id },
              on: {
                click: (e) => {
                  selectedProcId = id;
                  selectedProcStepIdx = -1;
                  clearDeepLinkNotFound("processes");
                  reflectSelectedItemUrl(id);
                  renderProcesses();
                  openInlineInspectorPane(meta, e.currentTarget);
                },
              },
            });
          })
        );
      }
      const p = PROCESSES[selectedProcId];
      if (!p || !dag || !rooms || !meta) return;
      const steps = p.steps || [];
      dag.replaceChildren(
        ...steps.map(([name, sub, tone], idx) => {
          const st = safeTone(tone);
          const sym = st === "live" ? "✓" : st === "sec" ? "×" : (st === "sre" || st === "human") ? "●" : "○";
          const isSel = selectedProcStepIdx === idx;
          return domEl(
            "div",
            {
              className: `ops-dag-node ${st === "human" || st === "sre" ? "is-active" : ""}${isSel ? " is-selected" : ""}`,
              attrs: {
                role: "button",
                tabindex: "0",
                "data-proc-step": String(idx),
                "data-ut-title": `${idx + 1}/${steps.length}단계 · ${name}`,
                "data-ut-val": `${sym} ${sub}`,
                "data-ut-meta": `${p.humanTitle || p.title} · 워크플로 ${p.workflow}`,
                "data-ut-tone": st,
              },
              on: {
                click: (e) => {
                  selectedProcStepIdx = idx;
                  renderProcesses();
                  openInlineInspectorPane(meta, e.currentTarget);
                },
                keydown: (e) => {
                  if (e.key === "Enter" || e.key === " ") {
                    e.preventDefault();
                    e.currentTarget.click();
                  }
                },
              },
            },
            domEl(
              "div",
              { className: "ops-dag-head" },
              domEl("span", { className: "ops-dag-step-idx", text: `${idx + 1}/${steps.length}` }),
              domEl("span", { className: "ops-matrix-sym", style: `color:var(--sig-${st === "neutral" ? "auto" : st})`, text: sym })
            ),
            domEl("strong", { text: name }),
            mkStatusInline(st, sub, false)
          );
        })
      );
      const selStep = selectedProcStepIdx >= 0 ? steps[selectedProcStepIdx] : null;
      const candRows = (p.candidates || []).length
        ? (p.candidates || []).map(([cid, act, disp, tone]) => mkKv(`${cid} (${act})`, mkBadge(tone, disp, false)))
        : [domEl("span", { className: "ops-muted", text: "기록된 이벤트/후보 없음" })];
      rooms.replaceChildren(
        domEl(
          "div",
          { className: "diff-box" },
          domEl("strong", { text: "조사 단계 (Mimir)" }),
          mkKv("조사 현황", p.rounds),
          mkKv(p.queriesLabel || "확인 항목", p.queries),
          mkKv(p.costLabel || "리비전 · 예산", p.cost)
        ),
        domEl("div", { className: "diff-box" }, domEl("strong", { text: "계획 단계 (후보 비교)" }), ...candRows)
      );
      const tools = [
          domEl("button", {
            type: "button",
            className: "cs-btn cs-btn-sm",
            text: "요약 데이터 복사",
            attrs: { "data-no-float-open": "true", "data-action-surface": "copy" },
            on: {
              click: (ev) => opsCopyJson({
                process_id: selectedProcId,
                title: p.humanTitle || p.title,
                status: p.status,
                target: p.target,
                workflow: p.rawWorkflow || p.workflow,
                rounds: p.rounds,
                queries: p.queries,
                cost: p.cost,
                revision: p.revision,
                steps: p.steps || [],
              }, "작업 실행 요약 데이터", ev.currentTarget),
            },
          }),
          domEl("button", {
            type: "button",
            className: "cs-btn cs-btn-sm",
            text: "체크리스트 추가",
            attrs: { "data-no-float-open": "true" },
            on: {
              click: (ev) => opsAddChecklist(
                `[프로세스 ${selectedProcId}] ${p.humanTitle || p.title} (${p.status})`,
                { panel: "processes", entityId: selectedProcId },
                ev.currentTarget
              ),
            },
          }),
      ];
      const stepText = selStep
        ? `${selectedProcStepIdx + 1}/${steps.length} · ${opsTx(selStep[0], opsEnOf(selStep[0]))} · ${opsTx(selStep[1], opsEnOf(selStep[1]))}`
        : "";
      replaceInspectorBody(meta, ...opsProcessBody({ ...p, tools }, selectedProcId, selStep, stepText));
    }
    const procSearch = document.getElementById("procSearchInput");
    const procClear = document.getElementById("procSearchClear");
    const procSearchDebounced = opsDebounce(() => { lastProcDagSig = ""; renderProcesses(); }, 180);
    procSearch?.addEventListener("input", () => {
      procQuery = procSearch.value || "";
      if (procClear) procClear.hidden = !procQuery;
      procSearchDebounced();
    });
    procClear?.addEventListener("click", () => {
      if (procSearch) procSearch.value = "";
      procQuery = "";
      if (procClear) procClear.hidden = true;
      lastProcDagSig = "";
      renderProcesses();
    });
    document.querySelectorAll("[data-proc-id]").forEach((b) => b.addEventListener("click", () => {
      selectedProcId = b.getAttribute("data-proc-id") || "";
      document.querySelectorAll("[data-proc-id]").forEach((x) => x.classList.toggle("is-active", x === b));
      renderProcesses();
    }));
