// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    function filterAbRows() {
      const q = (document.getElementById("slAbSearch")?.value || "").trim().toLowerCase();
      const st = document.getElementById("slAbFilter")?.value || "all";
      const rows = Array.from(document.querySelectorAll("#slAbTable tbody tr[data-ab-id]"));
      const matched = [];
      rows.forEach((tr) => {
        delete tr.dataset.slCapped;
        const ok = (!q || (tr.textContent || "").toLowerCase().includes(q)) && (st === "all" || tr.getAttribute("data-ab-status") === st);
        tr.hidden = !ok;
        if (ok) matched.push(tr);
      });
      const activeCnt = (q ? 1 : 0) + (st !== "all" ? 1 : 0);
      updateActiveFilterChip("slAbActiveFilterBtn", activeCnt);
      const shown = applyTableRowCap(
        matched,
        "ab",
        activeCnt > 0,
        "slAbMoreBar",
        "slAbMoreText",
        "slAbMoreBtn",
        "건"
      );
      setTxt("slAbCount", shown === rows.length ? `${rows.length}건` : `${rows.length}건 중 ${shown}건`);
      const empty = document.getElementById("slAbEmpty");
      if (empty) empty.hidden = rows.length === 0 || matched.length > 0;
      saveLabFilterState();
    }
    document.getElementById("slAbTable")?.addEventListener("sl:table-sorted", filterAbRows);
    document.getElementById("slAbMoreBtn")?.addEventListener("click", () => {
      tableExpandedState.ab = !tableExpandedState.ab;
      filterAbRows();
    });
    const debouncedFilterAb = debounce(() => {
      tableExpandedState.ab = false;
      const q = (document.getElementById("slAbSearch")?.value || "").trim();
      if (getActivePanelId() === "context-selection-comparisons") setLabUrlParams({ q: q || null });
      filterAbRows();
    }, 220);
    document.getElementById("slAbSearch")?.addEventListener("input", debouncedFilterAb);
    document.getElementById("slAbSearch")?.addEventListener("keydown", (ev) => {
      if (ev.key !== "Escape") return;
      const inp = ev.currentTarget;
      if (!inp || !inp.value) return;
      ev.preventDefault();
      inp.value = "";
      tableExpandedState.ab = false;
      if (getActivePanelId() === "context-selection-comparisons") setLabUrlParams({ q: null });
      filterAbRows();
      toast("검색어를 초기화했습니다.");
    });
    document.getElementById("slAbFilter")?.addEventListener("change", () => {
      tableExpandedState.ab = false;
      const st = document.getElementById("slAbFilter")?.value || "all";
      if (getActivePanelId() === "context-selection-comparisons") setLabUrlParams({ status: st === "all" ? null : st });
      filterAbRows();
    });
    const resetAbFilters = () => {
      clearLabSearchParam();
      const s = document.getElementById("slAbSearch"), f = document.getElementById("slAbFilter");
      if (s) s.value = "";
      if (f) f.value = "all";
      tableExpandedState.ab = false;
      if (getActivePanelId() === "context-selection-comparisons") setLabUrlParams({ status: null, q: null });
      filterAbRows();
      toast("참조 정보 비교 목록의 검색어와 필터를 초기화했습니다.");
    };
    document.getElementById("slAbResetBtn")?.addEventListener("click", resetAbFilters);
    document.getElementById("slAbActiveFilterBtn")?.addEventListener("click", resetAbFilters);
    document.getElementById("slAbCsvBtn")?.addEventListener("click", (ev) => {
      exportTableToCsv("slAbTable", "context-comparisons", ev.currentTarget);
    });
    document.getElementById("slAbJsonlBtn")?.addEventListener("click", (ev) => {
      const records = Object.entries(activeAbRunsMap || {}).map(([id, d]) => ({
        comparison_id: id,
        title: d.title || d.displayLabel || id,
        verdict: d.badge || "",
        base_policy: d.baseDisplayName || d.baseName || "",
        cand_policy: d.candDisplayName || d.candName || "",
        acc_delta: d.accDelta || "미측정",
        tok_delta: d.tokDelta || "미측정",
        miss_delta: d.missDelta || "미측정",
        calls: d.callsDelta || "미측정",
        overlap: d.overlap || "미측정",
        omissions: d.omissions || "미측정"
      }));
      labExportJsonl(records.length ? records : "#slAbTable", "context-comparisons", ev.currentTarget);
    });
    document.getElementById("slAbCopyJsonBtn")?.addEventListener("click", (ev) => {
      const selected = activeAbRunId ? activeAbRunsMap[activeAbRunId] : null;
      const payload = {
        panel: "context-selection-comparisons",
        mode: "live",
        selected_id: activeAbRunId || null,
        selected: selected || null,
        total_comparisons: Object.keys(activeAbRunsMap).length
      };
      labCopyJson(payload, ev.currentTarget, "참조 정보 비교 결과 JSON을 복사했습니다.");
    });
    document.getElementById("slAbCopyMdBtn")?.addEventListener("click", (ev) => {
      const selected = activeAbRunId ? activeAbRunsMap[activeAbRunId] : null;
      const lines = [
        `## 참조 정보 비교 (실험)`,
        `- 비교 항목: ${selected ? (selected.title || selected.displayLabel || activeAbRunId) : "미측정"}`,
        `- 판단 품질: ${selected?.badge || "미측정"}`,
        "",
        "| 지표 | 기준 방식 (A) | 비교 방식 (B) |",
        "| --- | --- | --- |",
        `| 기록 수 | ${selected?.baseCalls || "미측정"} | ${selected?.candCalls || "미측정"} |`,
        `| 평균 토큰 | ${selected?.baseTok || "미측정"} | ${selected?.candTok || "미측정"} |`,
        `| 응답 시간 | ${selected?.baseLat || "미측정"} | ${selected?.candLat || "미측정"} |`,
        `| 정확도 | ${selected?.baseAcc || "미측정"} | ${selected?.candAcc || "미측정"} |`,
        "",
        `- 근거 겹침률: ${selected?.overlap || "미측정"} · 누락 항목: ${selected?.omissions || "미측정"}`
      ];
      labCopyText(labSayLines(lines), ev.currentTarget, "참조 정보 비교 마크다운 요약");
      labPushActivity("copy-markdown", activeAbRunId || "summary", "context-selection-comparisons");
    });
    document.getElementById("slAbChecklistBtn")?.addEventListener("click", (ev) => {
      const titleTxt = document.getElementById("slAbTitle")?.textContent?.trim() || "참조 정보 비교";
      const tokTxt = document.getElementById("slAbKpiTok")?.textContent?.trim() || "미측정";
      const missTxt = document.getElementById("slAbKpiMiss")?.textContent?.trim() || "미측정";
      labAddChecklistItem(
        `[참조 비교] ${titleTxt} 개선 과제`,
        `토큰 변화: ${tokTxt} · 근거 누락: ${missTxt}`,
        ev.currentTarget,
        "context-selection-comparisons"
      );
    });

    let activeAbRunsMap = {};
    let activeAbRunId = null;


    function syncTokenTrackState(trackId, barId, noteId, rawTokText, widthPct) {
      const track = document.getElementById(trackId);
      const bar = document.getElementById(barId);
      const note = document.getElementById(noteId);
      const txt = String(rawTokText || "");
      const isUnmeasured = !txt || txt.includes("미수집") || txt.includes("미측정") || txt === "-";
      const isZeroDeterministic = !isUnmeasured && (
        txt.startsWith("0 tok")
        || txt.startsWith("0 토큰")
        || txt.includes("규칙 기반 0 tok")
        || txt.includes("규칙 처리 (0 토큰)")
        || txt.includes("0 tok (")
        || txt.includes("0 토큰 (")
      );
      if (track) {
        track.classList.toggle("cs-track-unmeasured", isUnmeasured);
        track.classList.toggle("is-deterministic", isZeroDeterministic);
      }
      if (bar) bar.style.width = isUnmeasured || isZeroDeterministic ? "0%" : (widthPct || "0%");
      if (note) {
        if (isUnmeasured) {
          note.textContent = "기록 없음";
          note.hidden = false;
        } else if (isZeroDeterministic) {
          note.textContent = "규칙으로 처리해 모델을 부르지 않았습니다.";
          note.hidden = false;
        } else {
          note.textContent = "";
          note.hidden = true;
        }
      }
      return { isUnmeasured, isZeroDeterministic };
    }

    function syncAbDiffRowHighlights(d) {
      const pairs = [["calls", d?.baseCalls, d?.candCalls], ["tok", d?.baseTok, d?.candTok], ["lat", d?.baseLat, d?.candLat]];
      pairs.forEach(([metric, a, b]) => {
        const unmeasured = [a, b].some((v) => !v || v === "-" || v === "미측정" || v === "기록 없음");
        const changed = !unmeasured && a !== b;
        document.querySelectorAll(`.sl-diff-row[data-diff-metric="${metric}"]`).forEach((row) => {
          row.classList.toggle("is-diff-changed", changed);
          row.classList.toggle("is-diff-same", !changed);
        });
      });
    }

    function fillAbPair(d, unread = "미측정") {
      [["slAbBaseName", d?.baseDisplayName], ["slAbBaseCalls", d?.baseCalls], ["slAbBaseTok", d?.baseTok], ["slAbBaseLat", d?.baseLat],
        ["slAbCandName", d?.candDisplayName], ["slAbCandCalls", d?.candCalls], ["slAbCandTok", d?.candTok], ["slAbCandLat", d?.candLat],
        ["slAbKpiTok", d?.tokDelta], ["slAbKpiAcc", d?.accDelta], ["slAbKpiMiss", d?.missDelta],
        ["slAbOverlap", d?.overlap], ["slAbOmissions", d?.omissions]].forEach(([id, value]) => setTxt(id, value || unread));
      [["Base", d ? "100%" : "0%"], ["Cand", d?.candPct || "0%"]].forEach(([side, width]) => {
        const tok = d?.[side === "Base" ? "baseTok" : "candTok"] || unread;
        const state = syncTokenTrackState(`slAb${side}Track`, `slAb${side}Bar`, `slAb${side}BarNote`, tok, width);
        const wrap = document.getElementById(`slAb${side}BarWrap`);
        if (!wrap) return;
        wrap.setAttribute("data-ut-val", tok);
        wrap.setAttribute("data-ut-tone", state.isUnmeasured ? "neutral" : "auto");
      });
      syncAbDiffRowHighlights(d);
    }

    function clearAbDetail(reasonMsg) {
      activeAbRunId = null;
      setTxt("slAbTitle", "나란히 보기");
      setBadge(document.getElementById("slAbBadge"), "tone-neutral", labUnread(reasonMsg));
      fillAbPair(null, labUnread(reasonMsg));
      setTxt("slAbSavedSrc", reasonMsg || "기록 없음");
    }

    function selectAbRow(tr, opts) {
      document.querySelectorAll("#slAbTable tbody tr").forEach((r) => {
        const on = r === tr;
        r.classList.toggle("sl-row-selected", on);
        r.classList.toggle("is-selected", on);
        r.setAttribute("aria-selected", String(on));
      });
      const rid = tr.getAttribute("data-ab-id");
      const d = rid ? activeAbRunsMap[rid] : null;
      if (!d) return;
      activeAbRunId = rid;
      setTxt("slAbTitle", d.title);
      setBadge(document.getElementById("slAbBadge"), d.cls, d.badge);
      fillAbPair(d);
      const savedSrcEl = document.getElementById("slAbSavedSrc");
      const source = [d.savedSrc, d.note].filter(Boolean).join(" · ");
      if (savedSrcEl && d.recordedAt) labStampTzEl(savedSrcEl, d.recordedAt, `${source} · `, "");
      else setTxt("slAbSavedSrc", source || "기록 없음");
      if (!(opts && opts.skipUrl) && getActivePanelId() === "context-selection-comparisons") {
        Sel.set(rid, { push: false });
      }
      updateLabChatContext("참조 정보 비교", d.displayLabel || d.title || rid, `${d.badge || ""} · ${d.tokDelta || ""}`);
      if (opts && opts.focus) Sel.focus(tr);
    }


    /* =====================================================================
       LIVE EMPTY / NOT-MEASURED RENDERERS 
       ===================================================================== */
    let activeSummaryRunsMap = {};
    let activeRunModuleFilter = "all";

    function filterSummaryRuns() {
      const rows = Array.from(document.querySelectorAll("#slRecentRunsTable tbody tr[data-run-id]"));
      const matched = [];
      rows.forEach((tr) => {
        delete tr.dataset.slCapped;
        const mod = tr.getAttribute("data-sl-nav-target") || "labs";
        const ok = activeRunModuleFilter === "all" || mod === activeRunModuleFilter;
        tr.hidden = !ok;
        if (ok) matched.push(tr);
      });
      const activeCnt = activeRunModuleFilter !== "all" ? 1 : 0;
      updateActiveFilterChip("slRunsActiveFilterBtn", activeCnt);
      const shown = applyTableRowCap(
        matched,
        "runs",
        activeCnt > 0,
        "slRunsMoreBar",
        "slRunsMoreText",
        "slRunsMoreBtn",
        "건"
      );
      setTxt("slRunsCount", shown === rows.length ? `${rows.length}건` : `${rows.length}건 중 ${shown}건`);
      const empty = document.getElementById("slRunsEmpty");
      if (empty) empty.hidden = rows.length === 0 || matched.length > 0;
      saveLabFilterState();
    }
    document.getElementById("slRecentRunsTable")?.addEventListener("sl:table-sorted", filterSummaryRuns);
    document.getElementById("slRunsMoreBtn")?.addEventListener("click", () => {
      tableExpandedState.runs = !tableExpandedState.runs;
      filterSummaryRuns();
    });

    document.querySelectorAll("#slRunsFilterGroup [data-run-filter]").forEach((chip) => {
      chip.addEventListener("click", () => {
        tableExpandedState.runs = false;
        activeRunModuleFilter = chip.getAttribute("data-run-filter") || "all";
        document.querySelectorAll("#slRunsFilterGroup [data-run-filter]").forEach((c) => {
          const on = c === chip;
          c.classList.toggle("is-active", on);
          c.setAttribute("aria-pressed", String(on));
        });
        if (getActivePanelId() === "labs") {
          setLabUrlParams({ module: activeRunModuleFilter === "all" ? null : activeRunModuleFilter });
        }
        filterSummaryRuns();
      });
    });

    const resetSummaryRunFilters = () => {
      clearLabSearchParam();
      tableExpandedState.runs = false;
      activeRunModuleFilter = "all";
      document.querySelectorAll("#slRunsFilterGroup [data-run-filter]").forEach((c) => {
        const on = c.getAttribute("data-run-filter") === "all";
        c.classList.toggle("is-active", on);
        c.setAttribute("aria-pressed", String(on));
      });
      if (getActivePanelId() === "labs") setLabUrlParams({ module: null });
      filterSummaryRuns();
      toast("기록 목록의 필터를 지웠습니다.");
    };
    document.getElementById("slRunsResetBtn")?.addEventListener("click", resetSummaryRunFilters);
    document.getElementById("slRunsActiveFilterBtn")?.addEventListener("click", resetSummaryRunFilters);
    document.getElementById("slRunsCsvBtn")?.addEventListener("click", (ev) => {
      exportTableToCsv("slRecentRunsTable", "recent-runs", ev.currentTarget);
    });

    function openSummaryRunDrawer(run, triggerEl, opts) {
      if (!run) return;
      const targetMod = LAB_IDS.has(run.module_id) ? run.module_id : "labs";
      const tone = run.status_tone === "live" ? "tone-live" : (run.status_tone === "sre" ? "tone-sre" : "tone-neutral");
      const sideCnt = Number(run.side_effects ?? 0);
      openUpgradedDrawer({
        title: run.display_title || run.module_label || "실험 기록",
        badge: run.status_label || "집계 기록",
        tone,
        meta: run.module_label || targetMod,
        summary: run.summary || "실험 화면이 읽은 기록입니다.",
        primaryFacts: [
          ["실험", run.module_label || targetMod],
          ["읽은 곳", (run.sandbox_scope || "lab-sandbox") === "lab-sandbox" ? "운영 기록 저장소 (읽기만 함)" : run.sandbox_scope],
          ["운영 변경", sideCnt === 0 ? "없음" : `${sideCnt.toLocaleString()}건`],
          ["기록 시각", run.recorded_at ? H.timestamp(run.recorded_at) : "", "지금까지의 기록을 모은 값이라 한 시각이 없습니다."]
        ],
        techFacts: [["집계 식별자", run.run_id || ""]],
        itemId: run.run_id || "",
        skipUrl: !!(opts && opts.skipUrl),
        href: Sel.buildUrl(targetMod, ""),
        hrefLabel: `${run.module_label || targetMod} 화면 열기`,
        triggerEl
      });
    }

    function renderSummaryRunsTable(runs, emptyMsg) {
      const tbody = document.querySelector("#slRecentRunsTable tbody");
      if (!tbody) return;
      activeSummaryRunsMap = {};
      if (!Array.isArray(runs) || runs.length === 0) {
        renderEmptyTableRow(tbody, 4, emptyMsg || "아직 모은 기록이 없습니다.");
        setTxt("slRunsCount", labUnread(emptyMsg) === "미측정" ? "0건" : "");
        const empty = document.getElementById("slRunsEmpty");
        if (empty) empty.hidden = true;
        return;
      }
      const frag = document.createDocumentFragment();
      runs.forEach((run, idx) => {
        const runId = run.run_id || `run-${idx}`;
        activeSummaryRunsMap[runId] = run;
        const tr = document.createElement("tr");
        tr.tabIndex = 0;
        tr.style.cursor = "pointer";
        const targetMod = LAB_IDS.has(run.module_id) ? run.module_id : "labs";
        const rawScope = run.sandbox_scope || "lab-sandbox";
        tr.setAttribute("data-run-id", runId);
        tr.setAttribute("data-sl-nav-target", targetMod);
        tr.setAttribute("data-sandbox-scope", rawScope);
        tr.append(
          makeCell(run.display_title || run.module_label || runId, "cell-strong"),
          makeCell(run.module_label || targetMod, ""),
          makeCell(run.summary || "-", "")
        );
        const statusTd = document.createElement("td");
        const tone = run.status_tone === "live" ? "tone-live" : (run.status_tone === "sre" ? "tone-sre" : "tone-neutral");
        statusTd.appendChild(makeInlineStatusSpan(tone, run.status_label || "집계 기록"));
        tr.appendChild(statusTd);
        frag.appendChild(tr);
      });
      tbody.replaceChildren(frag);
      filterSummaryRuns();
    }

    delegateTableRows("slRecentRunsTable", "data-run-id", (tr, rid) => {
      document.querySelectorAll("#slRecentRunsTable tbody tr").forEach((r) => {
        const on = r === tr;
        r.classList.toggle("sl-row-selected", on);
        r.setAttribute("aria-selected", String(on));
      });
      const run = activeSummaryRunsMap[rid];
      if (run) openSummaryRunDrawer(run, tr);
    });

    /* The figure of a value that has not arrived: still on its way, or not measured. */
    const labUnread = (reason) => (/^불러오는 중/.test(reason || "") ? "불러오는 중" : "미측정");

    LIVE_EMPTY_RENDERERS["labs"] = (reason) => {
      const note = reason || "수집된 데이터 없음";
      setPlainBadge(document.getElementById("slLauncherCountBadge"), "tone-neutral", "7개");
      const isoDescEl = document.getElementById("slIsoSummaryDesc");
      if (isoDescEl) isoDescEl.hidden = true;
      setPlainBadge(document.getElementById("slSummaryEndpointHint"), "tone-neutral", "기록 없음");
      setTxt("slIsoResCount", labUnread(reason));
      setTxt("slIsoBatchCount", labUnread(reason));
      setTxt("slIsoRuleCount", labUnread(reason));
      setTxt("slIsoSideEffects", "없음");
      Object.entries(LIVE_DEFAULT_LAUNCHER_SUBS).forEach(([modId, defaultSub]) => {
        const card = document.querySelector(`.sl-launcher-card[data-sl-nav="${modId}"]`);
        if (!card) return;
        const badge = card.querySelector(".sl-launcher-head .cs-badge, .sl-launcher-head .cs-status-inline");
        setPlainBadge(badge, "tone-neutral", "미측정");
        const sub = card.querySelector(".wb-item-sub");
        if (sub) sub.textContent = defaultSub;
        const kvStrong = card.querySelector(".sl-launcher-metric strong");
        if (kvStrong) kvStrong.textContent = note;
        card.setAttribute("data-ut-val", "미측정");
        card.setAttribute("data-ut-body", note);
        card.setAttribute("data-ut-tone", "neutral");
      });
      renderSummaryRunsTable([], note);
    };

    LIVE_EMPTY_RENDERERS["aks-commerce"] = (reason) => {
      const note = reason || "미측정 (수집된 데이터 없음)";
      LIVE_NODE_DRAWER_INFO = {};
      setTxt("slAksSub", note);
      setBadge(document.getElementById("slAksOverallBadge"), "tone-neutral", labUnread(reason));
      const defaultTitles = {
        gateway: "에지 · 로드밸런서 계층",
        orders: activeAksService === "catalog-browse" ? "카탈로그 · 컴퓨트 계층" : "컴퓨트 · AKS 워크로드",
        postgres: "데이터베이스 · 스토리지 계층",
        redis: "네트워크 · 캐시 계층"
      };
      document.querySelectorAll("[data-topo-node]").forEach((node) => {
        const key = node.getAttribute("data-topo-node") || "";
        node.classList.remove("is-warn", "is-err");
        const strong = node.querySelector("strong");
        if (strong && defaultTitles[key]) strong.textContent = defaultTitles[key];
        setBadge(node.querySelector("[data-node-badge]"), "tone-neutral", labUnread(reason));
        const mEl = node.querySelector("[data-node-metric]");
        if (mEl) mEl.textContent = labUnread(reason);
        node.setAttribute("data-ut-title", defaultTitles[key] || key);
        node.setAttribute("data-ut-val", labUnread(reason));
        node.setAttribute("data-ut-body", note);
        node.setAttribute("data-ut-tone", "neutral");
      });
      setTxt("slSlo1Title", "상태 회복 비율");
      setTxt("slSlo2Title", "변경 기록 완전성");
      setPlainBadge(document.getElementById("slSlo1Badge"), "tone-neutral", labUnread(reason));
      setSloDisplay("slSlo1Primary", "slSlo1Val", labUnread(reason), labUnread(reason) === "미측정" ? "기록 없음" : " ");
      setPlainBadge(document.getElementById("slSlo2Badge"), "tone-neutral", labUnread(reason));
      setSloDisplay("slSlo2Primary", "slSlo2Val", labUnread(reason), labUnread(reason) === "미측정" ? "기록 없음" : " ");
      setTxt("slAksRollbackLabel", "상태 변경 기록");
      setTxt("slAksRollbackStat", labUnread(reason));
      setPlainBadge(document.getElementById("slAksSignalBadge"), "tone-neutral", labUnread(reason));
      renderAksSignalsTable([]);
      renderAksTransitionsTable([], note);
      setTopoLiveRings(false);
      setTxt("slAksGapNote", note);
      setBadge(document.getElementById("slAksEffectBadge"), "tone-neutral", labUnread(reason));
      setTxt("slAksActionName", "없음");
      setTxt("slAksEffectText", note);
    };

    LIVE_EMPTY_RENDERERS["assurance-twin"] = (reason) => {
      const note = reason || "저장된 점검 결과가 없습니다.";
      activeTwinPrMap = {};
      activeTwinPrKey = null;
      const reloadBtn = document.getElementById("slTwinReloadBtn");
      if (reloadBtn) reloadBtn.disabled = true;
      setTxt("slTwinRevisionPill", "규칙으로 리소스를 점검한 기록입니다.");
      const waiting = document.querySelector("#slSimTargetSelect option[value='']");
      if (waiting) waiting.textContent = note;
      renderEmptyTableRow(document.querySelector("#slTwinPrTable tbody"), 5, note);
      setTxt("slTwinListCount", "");
      const twinEmpty = document.getElementById("slTwinEmpty");
      if (twinEmpty) twinEmpty.hidden = true;
    };

    LIVE_EMPTY_RENDERERS["forecast-learning"] = (reason) => {
      const note = reason || "저장된 기록이 없습니다.";
      activeForecastItemId = null;
      ["slDebtLead", "slDebtOverdue", "slDebtOutbox", "slDebtCompleteness", "slDebtRetention"].forEach((id) => setTxt(id, labUnread(reason)));
      ["slDebtLeadNote", "slDebtOverdueNote", "slDebtCompletenessNote", "slDebtRetentionNote"].forEach((id) => setTxt(id, ""));
      renderCalSvgSeries([], note);
      setTxt("slCalReadout", note);
      renderEmptyTableRow(document.querySelector("#slForecastMetricsTable tbody"), 6, note);
      renderForecastHeatmapGrid(buildEmptyLiveHeatmapMatrix());
      setTxt("slHmReadout", note);
      renderForecastOutcomes([], note);
    };

    LIVE_EMPTY_RENDERERS["conversation-assurance"] = (reason) => {
      const note = reason || "저장된 기록이 없습니다.";
      activeConvCasesMap = {};
      ["slConvTopBadge1", "slConvTopBadge2", "slConvTopBadge3"].forEach((id) => setTxt(id, labUnread(reason)));
      renderEmptyTableRow(document.querySelector("#slConvAgentTable tbody"), 7, note);
      updateConvSummary(0, 0, 0);
      renderEmptyTableRow(document.querySelector("#slConvTable tbody"), 4, note);
      setTxt("slConvCount", "");
      const empty = document.getElementById("slConvEmpty");
      if (empty) empty.hidden = true;
      clearConvDetail();
    };

    LIVE_EMPTY_RENDERERS["context-selection-comparisons"] = (reason) => {
      const note = reason || "비교할 기록이 없습니다";
      activeAbRunsMap = {};
      setBadge(document.getElementById("slAbHeaderBadge"), "tone-neutral", labUnread(reason));
      clearAbDetail(note);
      const filterSel = document.getElementById("slAbFilter");
      if (filterSel && filterSel.options.length >= 4) {
        filterSel.options[0].textContent = "판단 품질: 전체 (0)";
        filterSel.options[1].textContent = "통과 (0)";
        filterSel.options[2].textContent = "미달 (0)";
        filterSel.options[3].textContent = "미측정 (0)";
        filterSel.value = "all";
      }
      const searchEl = document.getElementById("slAbSearch");
      if (searchEl) searchEl.value = "";
      renderEmptyTableRow(document.querySelector("#slAbTable tbody"), 6, note);
      setTxt("slAbCount", labUnread(reason) === "미측정" ? "0건" : "");
      const empty = document.getElementById("slAbEmpty");
      if (empty) empty.hidden = true;
    };

    /** The pass rate counts scored records only. Records that wait for a score are neither passed nor failed. */
    function updateConvSummary(passCnt, reviewCnt, failCnt) {
      const p = Number(passCnt || 0);
      const r = Number(reviewCnt || 0);
      const f = Number(failCnt || 0);
      const scored = p + f;
      setTxt("slConvPassRate", scored > 0 ? labFormatPercent((p / scored) * 100, 1) : "미측정");
      setTxt("slConvPassNote", scored > 0 ? `통과 ${labFormatNumber(p, 0)}건, 실패 ${labFormatNumber(f, 0)}건` : "평가한 기록이 없습니다.");
      setTxt("slConvScoreSummary", r > 0 ? `평가 전 ${labFormatNumber(r, 0)}건` : "");
      const filterSel = document.getElementById("slConvFilter");
      if (filterSel && filterSel.options.length >= 4) {
        filterSel.options[0].textContent = `평가 결과: 전체 (${p + r + f})`;
        filterSel.options[1].textContent = `통과 (${p})`;
        filterSel.options[2].textContent = `평가 전 또는 판단 보류 (${r})`;
        filterSel.options[3].textContent = `실패 (${f})`;
      }
    }

    function renderConvCasesTable(casesList, passCnt, reviewCnt, failCnt) {
      const nextCases = {};
      const tbody = document.querySelector("#slConvTable tbody");
      if (!tbody) return;
      if (!Array.isArray(casesList) || casesList.length === 0) {
        activeConvCasesMap = {};
        renderEmptyTableRow(tbody, 4, "저장된 답변 기록이 없습니다.");
        updateConvSummary(0, 0, 0);
        setTxt("slConvCount", "");
        const empty = document.getElementById("slConvEmpty");
        if (empty) empty.hidden = true;
        clearConvDetail();
        return;
      }
      const frag = document.createDocumentFragment();
      casesList.forEach((c, idx) => {
        const cid = c.case_id || `case-${idx}`;
        const displayLbl = c.display_label || `답변 기록 #${idx + 1}`;
        const measured = (value) => (value && !/미측정|미수집|평가 전/.test(String(value)) ? String(value) : "");
        nextCases[cid] = {
          id: displayLbl,
          displayLabel: displayLbl,
          verdictKey: c.verdict || "review",
          meta: H.localizeIsoTimestamps(String(c.meta || "")),
          recordedAt: c.recorded_at || "",
          badge: c.verdict_badge || "평가 전",
          cls: c.verdict_tone || "tone-neutral",
          q: c.question || "",
          a: c.answer || "",
          score: c.score_text || "",
          hallucination: measured(c.hallucination_text),
          boundary: measured(c.boundary_text),
          rubric: (Array.isArray(c.rubric) ? c.rubric : []).map((value, i) => [
            (Array.isArray(c.rubric_labels) && c.rubric_labels[i]) || `항목 ${i + 1}`,
            value && value !== "-" ? String(value) : ""
          ]),
          techDetails: Array.isArray(c.tech_details) && c.tech_details.length > 0 ? c.tech_details : [["기록 ID", cid]]
        };
        const tr = document.createElement("tr");
        tr.tabIndex = 0;
        tr.style.cursor = "pointer";
        tr.setAttribute("data-fdai-nav-row", "1");
        tr.setAttribute("data-conv-id", cid);
        tr.setAttribute("data-conv-verdict", c.verdict || "review");
        tr.setAttribute("aria-selected", idx === 0 ? "true" : "false");
        if (idx === 0) tr.classList.add("sl-row-selected");

        const tdId = makeCell(displayLbl, "cell-strong");
        const tdTime = makeCell(c.recorded_at ? window.fdaiTime.short(c.recorded_at) : "기록 없음", c.recorded_at ? "" : "cell-muted");
        const tdScore = makeCell(c.score_text || "-", "sl-num-cell");
        const tdVerdict = document.createElement("td");
        tdVerdict.appendChild(makeInlineStatusSpan(c.verdict_tone || "tone-neutral", c.verdict_badge || "평가 전"));
        tr.append(tdId, tdTime, tdScore, tdVerdict);
        frag.appendChild(tr);
      });
      activeConvCasesMap = nextCases;
      tbody.replaceChildren(frag);
      updateConvSummary(passCnt, reviewCnt, failCnt);
      filterConv();
      const firstRow = tbody.querySelector("tr[data-conv-id]");
      if (firstRow) selectConvRow(firstRow, { skipUrl: true });
    }

    function renderAbComparisonsTable(comparisons, emptyMsg) {
      const tbody = document.querySelector("#slAbTable tbody");
      if (!tbody) return;
      if (!Array.isArray(comparisons) || comparisons.length === 0) {
        activeAbRunsMap = {};
        renderEmptyTableRow(tbody, 6, emptyMsg || "비교할 기록이 없습니다.");
        const filterSel = document.getElementById("slAbFilter");
        if (filterSel && filterSel.options.length >= 4) {
          filterSel.options[0].textContent = "판단 품질: 전체 (0)";
          filterSel.options[1].textContent = "통과 (0)";
          filterSel.options[2].textContent = "미달 (0)";
          filterSel.options[3].textContent = "미측정 (0)";
        }
        setTxt("slAbCount", "0건");
        const empty = document.getElementById("slAbEmpty");
        if (empty) empty.hidden = true;
        clearAbDetail(emptyMsg || "비교할 기록이 없습니다.");
        return;
      }
      const nextRuns = {};
      const frag = document.createDocumentFragment();
      let passN = 0, failN = 0, unmN = 0;
      comparisons.forEach((item, idx) => {
        const rid = item.id || `cmp-${idx}`;
        const st = item.status === "pass" || item.status === "fail" ? item.status : "unmeasured";
        if (st === "pass") passN += 1;
        else if (st === "fail") failN += 1;
        else unmN += 1;
        const displayLabel = item.display_label || item.title || rid;
        const displayPair = item.display_pair || item.policy_pair || "-";
        const value = (key) => item[key] || "미측정";
        nextRuns[rid] = {
          displayLabel,
          title: item.title || displayLabel,
          badge: item.badge || "판단 품질 미측정",
          cls: item.cls || "tone-neutral",
          note: item.note || "",
          callsDelta: value("calls_delta"),
          accDelta: value("acc_delta"),
          tokDelta: value("tok_delta"),
          latDelta: value("lat_delta"),
          missDelta: value("miss_delta"),
          baseName: item.base_name || "-",
          baseDisplayName: item.base_display_name || item.base_name || "기록 없음",
          baseCalls: value("base_calls"),
          baseAcc: value("base_acc"),
          baseTok: value("base_tok"),
          baseLat: value("base_lat"),
          candName: item.cand_name || "-",
          candDisplayName: item.cand_display_name || item.cand_name || "기록 없음",
          candCalls: value("cand_calls"),
          candAcc: value("cand_acc"),
          candTok: value("cand_tok"),
          candPct: item.cand_pct || "0%",
          candLat: value("cand_lat"),
          overlap: value("overlap"),
          omissions: value("omissions"),
          savedSrc: item.saved_src || "",
          recordedAt: item.recorded_at || item.evaluated_at || item.timestamp || "",
          rawPolicyPair: item.policy_pair || "-"
        };
        const tr = document.createElement("tr");
        tr.tabIndex = 0;
        tr.style.cursor = "pointer";
        tr.setAttribute("data-fdai-nav-row", "1");
        tr.setAttribute("data-ab-id", rid);
        tr.setAttribute("data-ab-status", st);
        tr.setAttribute("aria-selected", idx === 0 ? "true" : "false");
        if (idx === 0) tr.classList.add("sl-row-selected");
        const tdLabel = makeCell(displayLabel, "cell-strong");
        tdLabel.setAttribute("data-ut-title", displayLabel);
        tdLabel.setAttribute("data-ut-val", nextRuns[rid].badge);
        tdLabel.setAttribute("data-ut-meta", `원본 평가 ID: ${rid}`);
        tr.append(
          tdLabel,
          makeCell(displayPair, ""),
          makeCell(nextRuns[rid].callsDelta, "sl-num-cell"),
          makeCell(nextRuns[rid].tokDelta, "sl-num-cell"),
          makeCell(nextRuns[rid].latDelta, "sl-num-cell")
        );
        const tdRes = document.createElement("td");
        tdRes.appendChild(makeInlineStatusSpan(nextRuns[rid].cls, st === "pass" ? "통과" : (st === "fail" ? "미달" : "미측정")));
        tr.appendChild(tdRes);
        frag.appendChild(tr);
      });
      activeAbRunsMap = nextRuns;
      tbody.replaceChildren(frag);
      const filterSel = document.getElementById("slAbFilter");
      if (filterSel && filterSel.options.length >= 4) {
        filterSel.options[0].textContent = `판단 품질: 전체 (${comparisons.length})`;
        filterSel.options[1].textContent = `통과 (${passN})`;
        filterSel.options[2].textContent = `미달 (${failN})`;
        filterSel.options[3].textContent = `미측정 (${unmN})`;
      }
      filterAbRows();
      const firstRow = tbody.querySelector("tr[data-ab-id]");
      if (firstRow) selectAbRow(firstRow, { skipUrl: true });
    }

    /** "+ 정책 위반 탐지: 26건" as a label and a value. */
    function twinLineFacts(lines) {
      return (Array.isArray(lines) ? lines : []).map((line) => {
        const text = String(line).replace(/^\s*[+-]\s*/, "");
        const at = text.indexOf(": ");
        return at > 0 ? [text.slice(0, at), H.localizeIsoTimestamps(text.slice(at + 2))] : ["기록", text];
      });
    }

    function openTwinResourceDrawer(r, d, key, triggerEl) {
      openUpgradedDrawer({
        triggerEl,
        itemId: `${key}:${r.name || ""}`,
        skipUrl: true,
        title: r.name || "이름 없는 리소스",
        badge: r.sev || "",
        tone: r.cls || "tone-neutral",
        meta: "실험 · 저장된 점검 결과",
        summary: `점검 '${d.displayRef || key}'에서 확인한 대상입니다.`,
        primaryFacts: [["기록", r.sub || ""], ["점검 결과", twinVerdictKo(d)], ["찾은 항목", d.afterCount || ""]],
        nextStep: "이 대상의 연결 관계를 확인한 뒤 고칠지 결정하세요.",
        techFacts: [["점검 ID", d.reviewKey || key], ["기준 자료 번호", d.rev || ""]],
        href: Sel.buildUrl("ontology", r.name || ""),
        hrefLabel: "온톨로지 보기"
      });
    }

    function openTwinDetailDrawer(key, triggerEl, opts) {
      const k = key || activeTwinPrKey;
      const d = k ? activeTwinPrMap[k] : null;
      if (!d) return;
      const auditRef = d.corr && d.corr !== "-" && !d.corr.includes("unmeasured") ? d.corr : "";
      openUpgradedDrawer({
        triggerEl,
        itemId: k,
        skipUrl: !!(opts && opts.skipUrl),
        title: d.displayRef || H.humanizeResourceTokens(d.reviewKey || k),
        badge: twinVerdictKo(d),
        tone: d.verdictCls || "tone-neutral",
        meta: `실험 · 저장된 점검 결과 · ${twinModeLabel(d)}`,
        summary: twinSummaryText(d),
        targets: (Array.isArray(d.res) ? d.res : []).map((r) => ({
          name: r.name || "이름 없는 리소스",
          sub: r.sub || "",
          icon: safeAssetSrc(r.ico, "/azure-icons/resource-graph.svg"),
          badge: { text: r.sev || "미측정", tone: String(r.cls || "tone-neutral").replace("tone-", "") },
          onOpen: (ev) => openTwinResourceDrawer(r, d, k, (ev && ev.currentTarget) || triggerEl)
        })),
        primaryFacts: [
          ["찾은 항목", twinUnmeasured(d) ? "" : d.afterCount, "아직 평가한 기록이 없습니다."],
          ["적용 방식", twinModeLabel(d)],
          ["평가 시각", d.evaluatedAt || "", "평가 시각이 저장되지 않았습니다."],
          ["판단 보류", d.withheld && d.withheld !== "-" ? d.withheld : "", "보류한 판단이 기록되지 않았습니다."]
        ],
        sections: [
          { title: "점검 전 기준", facts: twinLineFacts(d.before), empty: "저장된 기준 기록이 없습니다." },
          { title: "점검 결과", facts: twinLineFacts(d.after), empty: "저장된 점검 기록이 없습니다." }
        ],
        nextStep: twinRecommendation(d),
        nextLinks: [{ label: "감사 기록", href: Sel.buildUrl("audit", auditRef) }],
        techFacts: [
          ["점검 ID", d.reviewKey || k],
          ["규칙 또는 자료 이름", d.rawResourceType],
          ["기준 자료 번호", d.rev || ""],
          ["활동 번호", d.act],
          ["무결성 값", d.digest]
        ],
        href: Sel.buildUrl("rules", d.reviewKey || k),
        hrefLabel: "정책 규칙 보기"
      });
    }

    function openConvDetailDrawer(cid, triggerEl, opts) {
      const id = cid || activeConvId;
      const d = id ? activeConvCasesMap[id] : null;
      if (!d) return;
      const answer = document.createElement("div");
      answer.className = "agent-prose";
      renderReadableConvProse(answer, d.a);
      const notScored = "이 항목을 평가하는 기능이 아직 없습니다.";
      openUpgradedDrawer({
        triggerEl,
        itemId: id,
        skipUrl: !!(opts && opts.skipUrl),
        title: d.displayLabel || id,
        badge: d.badge,
        tone: d.cls,
        meta: ["실험 · 저장된 기록", d.meta].filter(Boolean).join(" · "),
        summary: d.q || "저장된 답변 기록입니다.",
        primaryFacts: [
          ...d.rubric,
          ["기록 시각", d.recordedAt ? labFormatTimestamp(d.recordedAt) : ""],
          ["지어낸 내용", d.hallucination, notScored],
          ["안전 경계", d.boundary, notScored]
        ],
        sections: [
          { title: "결과", node: answer },
          disputeBox ? { title: "검토 의견 남기기", node: disputeBox } : null
        ],
        nextStep: d.verdictKey === "fail"
          ? "대화 이력에서 질문과 답을 확인하고 무엇이 잘못됐는지 의견을 남기세요."
          : "품질이 궁금하면 대화 이력에서 질문과 답을 직접 확인하세요.",
        nextLinks: [{ label: "AI 모델 설정", href: Sel.buildUrl("settings-models", "") }],
        techFacts: d.techDetails,
        href: Sel.buildUrl("conversation-search", id),
        hrefLabel: "대화 이력 보기"
      });
      syncDisputeCharCount();
      renderDisputeListForCurrentMode();
    }

    function openAbDetailDrawer(rid, triggerEl, opts) {
      const id = rid || activeAbRunId;
      const d = id ? activeAbRunsMap[id] : null;
      if (!d) return;
      const notScored = "답의 품질을 채점하는 기능이 아직 없습니다.";
      const measured = (value) => (value && value !== "미측정" ? value : "");
      openUpgradedDrawer({
        triggerEl,
        itemId: id,
        skipUrl: !!(opts && opts.skipUrl),
        title: d.displayLabel || d.title || id,
        badge: d.badge,
        tone: d.cls,
        meta: "실험 · 모델 호출 기록에서 계산한 값",
        summary: [`'${d.baseDisplayName}' 방식과 '${d.candDisplayName}' 방식의 기록을 나란히 놓았습니다.`, d.note].filter(Boolean).join(" "),
        primaryFacts: [
          ["기록 수", measured(d.callsDelta)],
          ["토큰", measured(d.tokDelta), "이 비교에는 모델 토큰 기록이 없습니다."],
          ["응답 시간", measured(d.latDelta), "이 비교에는 응답 시간 기록이 없습니다."],
          ["정확도 변화", measured(d.accDelta), notScored],
          ["누락한 관계", measured(d.missDelta), notScored],
          ["값의 출처", d.savedSrc]
        ],
        nextStep: "어느 방식이 더 나은지는 이 값만으로 정할 수 없습니다. 사용량이 궁금하면 AI 비용 분석을 확인하세요.",
        nextLinks: [{ label: "AI 모델 설정", href: Sel.buildUrl("settings-models", "") }],
        techFacts: [["비교 ID", id], ["원래 이름", d.rawPolicyPair || ""]],
        href: Sel.buildUrl("llm-cost", ""),
        hrefLabel: "AI 비용 분석 보기"
      });
    }

    delegateTableRows("slTwinPrTable", "data-twin-pr", (tr, key) => {
      selectTwinPr(key, true);
      openTwinDetailDrawer(key, tr);
    });
    delegateTableRows("slConvTable", "data-conv-id", (tr, cid) => {
      selectConvRow(tr);
      openConvDetailDrawer(cid, tr);
    });
    delegateTableRows("slAbTable", "data-ab-id", (tr, rid) => {
      selectAbRow(tr);
      openAbDetailDrawer(rid, tr);
    });


    /* =====================================================================
       XSS-SAFE LIVE HYDRATORS (all 6 panels)
       ===================================================================== */
    let lastLabsSummaryData = null;

    document.getElementById("slLabsCopyMdBtn")?.addEventListener("click", (ev) => {
      const cards = Array.from(document.querySelectorAll("#slLauncherGrid .sl-launcher-card[data-sl-nav]"));
      const lines = [
        `## 실험실 요약`,
        `- 운영에 쓰지 않는 실험 화면 모음 · 운영 변경 없음`,
        `- 구독 전체 리소스: ${document.getElementById("slIsoResCount")?.textContent?.trim() || "미측정"}`,
        "",
        "| 실험 | 값의 종류 | 상태 | 지표 |",
        "| --- | --- | --- | --- |",
        ...cards.map((card) => {
          const title = card.querySelector("strong")?.textContent?.trim() || "-";
          const st = card.querySelector(".sl-launcher-head .cs-status-inline, .sl-launcher-head .cs-badge")?.textContent?.trim() || "미측정";
          const met = card.querySelector(".sl-launcher-metric strong")?.textContent?.trim() || "미측정";
          const kind = card.querySelector(".sl-kind")?.textContent?.trim() || "실험";
          return `| ${title} | ${kind} | ${st} | ${met} |`;
        })
      ];
      labCopyText(labSayLines(lines), ev.currentTarget, "실험실 마크다운 요약");
      labPushActivity("copy-markdown", `${cards.length}개 모듈 요약`, "labs");
    });

    /* Removed raw JSONL export button from overview toolbar per plain-operator UI contract */

    document.getElementById("slLabsBriefingBtn")?.addEventListener("click", () => {
      const statusTxt = document.getElementById("slLauncherCountBadge")?.textContent?.trim() || "미측정";
      const resCnt = document.getElementById("slIsoResCount")?.textContent?.trim() || "미측정";
      const batchCnt = document.getElementById("slIsoBatchCount")?.textContent?.trim() || "미측정";
      const ruleCnt = document.getElementById("slIsoRuleCount")?.textContent?.trim() || "미측정";
      const summary = `구독 전체 리소스 ${resCnt} · 상태 변경 기록 묶음 ${batchCnt} · 등록된 정책 규칙 ${ruleCnt} · 운영 변경 없음`;
      updateLabChatContext("실험실 개요", "실험실 전체 요약", summary);
      labPushActivity("labs-briefing", statusTxt, "labs");
      if (typeof window.fdaiOpenChatWithPrompt === "function") {
        window.fdaiOpenChatWithPrompt(
          labSay(`[실험실 개요] 현재 상태(${summary})를 요약하고 먼저 볼 실험 화면을 알려 줘. 측정값과 모형 계산값을 구분해 줘.`,
            `[Labs overview] Summarise the current state (${labSay(summary)}) and say which experiment to look at first. Keep measured values and model results apart.`),
          {
            autoSend: true,
            focusContext: {
              source_domain: "labs",
              source_panel: "labs",
              entity_id: "labs-overview",
              display_title: "실험실 전체 요약",
              raw_reason: statusTxt
            }
          }
        );
      }
    });

    document.getElementById("slLabsChecklistBtn")?.addEventListener("click", (ev) => {
      const statusTxt = document.getElementById("slLauncherCountBadge")?.textContent?.trim() || "미측정";
      labAddChecklistItem(
        "[실험실 개요] 실험 화면 점검",
        `실험 화면 ${statusTxt}의 기록 확인`,
        ev.currentTarget,
        "labs"
      );
    });

    /* Removed raw summary JSON dump button from overview toolbar per plain-operator UI contract */

    LAB_HYDRATORS["labs"] = (data) => {
      lastLabsSummaryData = data || null;
      const hintEl = document.getElementById("slSummaryEndpointHint");
      const verifiedIso = data.verified_at || data.recorded_at || data.updated_at || new Date().toISOString();
      if (hintEl) {
        const txtNode = document.createElement("span");
        labStampTzEl(txtNode, verifiedIso, "집계 시각 ", "");
        hintEl.className = "cell-muted";
        hintEl.replaceChildren(txtNode);
      }
      const resDisplayCnt = typeof data.cloud_resource_count === "number"
        ? data.cloud_resource_count
        : data.ontology_resource_count;
      setPlainBadge(document.getElementById("slLauncherCountBadge"), "tone-neutral", "7개");
      const isoDescEl = document.getElementById("slIsoSummaryDesc");
      if (isoDescEl) {
        isoDescEl.hidden = false;
        isoDescEl.textContent = `리소스 목록 기준 #${data.ontology_revision ?? "-"}${typeof data.ontology_resource_count === "number" ? ` · 목록에 든 항목 ${data.ontology_resource_count.toLocaleString()}개` : ""}`;
      }
      setTxt("slIsoResCount", typeof resDisplayCnt === "number" ? `${resDisplayCnt.toLocaleString()}개` : "미측정");
      setTxt("slIsoBatchCount", typeof data.transition_batch_count === "number" ? `${data.transition_batch_count.toLocaleString()}건` : "미측정");
      setTxt("slIsoRuleCount", typeof data.rule_count === "number" ? `${data.rule_count.toLocaleString()}종` : "미측정");
      setTxt("slIsoSideEffects", "없음");
      const metricsMap = data.module_metrics && typeof data.module_metrics === "object" ? data.module_metrics : {};
      Object.entries(LIVE_DEFAULT_LAUNCHER_SUBS).forEach(([modId, defaultSub]) => {
        const card = document.querySelector(`.sl-launcher-card[data-sl-nav="${modId}"]`);
        if (!card) return;
        const info = metricsMap[modId];
        const badge = card.querySelector(".sl-launcher-head .cs-badge, .sl-launcher-head .cs-status-inline");
        const sub = card.querySelector(".wb-item-sub");
        const kvSpan = card.querySelector(".sl-launcher-metric span");
        const kvStrong = card.querySelector(".sl-launcher-metric strong");
        if (info && typeof info === "object") {
          setPlainBadge(badge, info.badge_tone || "tone-neutral", info.badge || "미측정");
          if (sub) sub.textContent = info.description || defaultSub;
          if (kvSpan && info.metric_label) kvSpan.textContent = info.metric_label;
          if (kvStrong) kvStrong.textContent = info.metric_value || "미측정";
          card.setAttribute("data-ut-val", info.badge || "미측정");
          card.setAttribute(
            "data-ut-body",
            `${info.metric_label || "지표"}: ${info.metric_value || "미측정"}`
          );
          card.setAttribute("data-ut-tone", info.badge_tone === "tone-live" ? "live" : (info.badge_tone === "tone-sre" ? "sre" : "neutral"));
        } else {
          setPlainBadge(badge, "tone-neutral", "미측정");
          if (sub) sub.textContent = defaultSub;
          if (kvStrong) kvStrong.textContent = "수집된 데이터 없음";
          card.setAttribute("data-ut-val", "미측정");
          card.setAttribute("data-ut-body", "수집된 데이터 없음");
          card.setAttribute("data-ut-tone", "neutral");
        }
      });
      renderSummaryRunsTable(
        Array.isArray(data.recent_runs) ? data.recent_runs : [],
        "아직 모은 기록이 없습니다."
      );
    };

    LAB_HYDRATORS["aks-commerce"] = (data) => {
      const sid = data.service_id || activeAksService || "order-fulfillment";
      LIVE_NODE_DRAWER_INFO = {};

      setTxt("slAksSub", data.scenario_summary || "단계를 누르면 상세 내용이 열립니다.");
      setBadge(
        document.getElementById("slAksOverallBadge"),
        data.overall_status_tone || "tone-neutral",
        data.overall_status_label || "기록 있음"
      );
      setTxt("slAksRollbackLabel", "상태 변경 기록");
      if (typeof data.transition_count === "number" && typeof data.transition_batch_count === "number") {
        setTxt(
          "slAksRollbackStat",
          `변경 ${labFormatNumber(data.transition_count, 0)}건 · 묶음 ${labFormatNumber(data.transition_batch_count, 0)}건`
        );
      } else {
        setTxt("slAksRollbackStat", "미측정");
      }
      setPlainBadge(
        document.getElementById("slAksSignalBadge"),
        Array.isArray(data.signals) && data.signals.length > 0 ? "tone-live" : "tone-neutral",
        data.source === "postgres-direct" ? "기록 저장소" : (data.source || "기록 저장소")
      );

      const nodesData = data.topology_nodes && typeof data.topology_nodes === "object" ? data.topology_nodes : {};
      document.querySelectorAll("[data-topo-node]").forEach((nodeEl) => {
        const key = nodeEl.getAttribute("data-topo-node") || "";
        const cfg = nodesData[key];
        nodeEl.classList.remove("is-warn", "is-err");
        if (cfg && typeof cfg === "object") {
          const strong = nodeEl.querySelector("strong");
          if (strong && cfg.title) strong.textContent = cfg.title;
          const mEl = nodeEl.querySelector("[data-node-metric]");
          if (mEl) mEl.textContent = cfg.metric || "미측정";
          const tone = cfg.tone || "tone-neutral";
          const statusLabel = cfg.status || "미측정";
          setBadge(nodeEl.querySelector("[data-node-badge]"), tone, statusLabel);
          nodeEl.setAttribute("data-ut-title", cfg.title || key);
          nodeEl.setAttribute("data-ut-val", statusLabel);
          nodeEl.setAttribute("data-ut-body", cfg.metric || "기록 없음");
          nodeEl.setAttribute("data-ut-tone", tone === "tone-live" ? "live" : (tone === "tone-sre" ? "sre" : "neutral"));
          LIVE_NODE_DRAWER_INFO[key] = {
            title: cfg.title || key,
            badge: statusLabel,
            tone,
            meta: "실험 · 구독 전체에서 센 값",
            // A revision or a restated environment is not something to read first.
            facts: (Array.isArray(cfg.facts) ? cfg.facts : []).filter(([k]) => !["기준 저장소 리비전", "실행 환경", "서비스 시나리오"].includes(k)),
            techFacts: [
              ["단계 이름", key],
              ["서비스 시나리오", sid],
              ["데모 리비전", data.demo_repo_revision || "-"],
              ["원본 소스", data.source || "postgres-direct"]
            ],
            body: `'${cfg.title || key}' 단계에 해당하는 종류의 리소스를 구독 전체에서 센 값입니다. 이 데모 앱만 따로 센 값이 아닙니다.`
          };
        } else {
          setBadge(nodeEl.querySelector("[data-node-badge]"), "tone-neutral", "미측정");
          const mEl = nodeEl.querySelector("[data-node-metric]");
          if (mEl) mEl.textContent = "미측정";
          nodeEl.setAttribute("data-ut-val", "미측정");
          nodeEl.setAttribute("data-ut-body", "기록 없음");
          nodeEl.setAttribute("data-ut-tone", "neutral");
        }
      });

      setTxt("slSlo1Title", "상태 회복 비율");
      setTxt("slSlo2Title", "변경 기록 완전성");
      if (data.slo && typeof data.slo === "object") {
        setPlainBadge(document.getElementById("slSlo1Badge"), data.slo.slo1_status_tone || "tone-neutral", data.slo.slo1_status_label || "미측정");
        const slo1Pct = Number.isFinite(data.slo.availability_pct) ? labFormatPercent(data.slo.availability_pct, 1) : "미측정";
        setSloDisplay("slSlo1Primary", "slSlo1Val", slo1Pct, data.slo.slo1_label || "기록 없음");
        setPlainBadge(document.getElementById("slSlo2Badge"), data.slo.slo2_status_tone || "tone-neutral", data.slo.slo2_status_label || "미측정");
        const slo2Pct = Number.isFinite(data.slo.completeness_pct) ? labFormatPercent(data.slo.completeness_pct, 1) : "미측정";
        setSloDisplay("slSlo2Primary", "slSlo2Val", slo2Pct, data.slo.slo2_label || "기록 없음");
        setTxt("slAksGapNote", String(data.slo.unmeasured_gap || "기록 없음").replace(/\s*\(0 대체 금지\)\s*/g, ""));
      } else {
        setPlainBadge(document.getElementById("slSlo1Badge"), "tone-neutral", "미측정");
        setSloDisplay("slSlo1Primary", "slSlo1Val", "미측정", "기록 없음");
        setPlainBadge(document.getElementById("slSlo2Badge"), "tone-neutral", "미측정");
        setSloDisplay("slSlo2Primary", "slSlo2Val", "미측정", "기록 없음");
      }
      setBadge(
        document.getElementById("slAksEffectBadge"),
        data.effect_badge_tone || "tone-neutral",
        data.effect_badge_label || "미측정"
      );
      setTxt("slAksActionName", data.action_name || "없음");
      setTxt("slAksEffectText", data.effect_text || "미측정");
      renderAksSignalsTable(Array.isArray(data.signals) ? data.signals : []);
      renderAksTransitionsTable(
        Array.isArray(data.recent_transitions) ? data.recent_transitions : [],
        "상태 변경 기록이 없습니다."
      );
      setTopoLiveRings(true);
    };

