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
      setTxt("slAbCount", `표시: ${shown} / ${rows.length} 평가`);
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
        overlap: d.overlap || "-",
        omissions: d.omissions || "-"
      }));
      labExportJsonl(records.length ? records : "#slAbTable", "context-comparisons", ev.currentTarget);
    });
    document.getElementById("slAbCopyJsonBtn")?.addEventListener("click", (ev) => {
      const selected = activeAbRunId ? activeAbRunsMap[activeAbRunId] : null;
      const payload = {
        panel: "context-selection-comparisons",
        mode: isLabLiveMode() ? "live" : "sample",
        selected_id: activeAbRunId || null,
        selected: selected || null,
        total_comparisons: Object.keys(activeAbRunsMap).length
      };
      labCopyJson(payload, ev.currentTarget, "참조 정보 비교 결과 JSON을 복사했습니다.");
    });
    document.getElementById("slAbCopyMdBtn")?.addEventListener("click", (ev) => {
      const selected = activeAbRunId ? activeAbRunsMap[activeAbRunId] : null;
      const lines = [
        `## 참조 정보 선택 정책 비교 (${isLabLiveMode() ? "Live" : "Sample"})`,
        `- 비교 항목: ${selected ? (selected.title || selected.displayLabel || activeAbRunId) : (document.getElementById("slAbTitle")?.textContent?.trim() || "미측정")}`,
        `- 판정: ${document.getElementById("slAbBadge")?.textContent?.trim() || "미측정"}`,
        "",
        "| 지표 | 기준 정책 (A) | 후보 정책 (B) | 변화 요약 |",
        "| --- | --- | --- | --- |",
        `| 핵심 근거 정확도 | ${document.getElementById("slAbBaseAcc")?.textContent?.trim() || "미측정"} | ${document.getElementById("slAbCandAcc")?.textContent?.trim() || "미측정"} | ${document.getElementById("slAbKpiAcc")?.textContent?.trim() || "미측정"} |`,
        `| 투입 토큰 수 | ${document.getElementById("slAbBaseTok")?.textContent?.trim() || "미측정"} | ${document.getElementById("slAbCandTok")?.textContent?.trim() || "미측정"} | ${document.getElementById("slAbKpiTok")?.textContent?.trim() || "미측정"} |`,
        `| 응답 지연 | ${document.getElementById("slAbBaseLat")?.textContent?.trim() || "-"} | ${document.getElementById("slAbCandLat")?.textContent?.trim() || "-"} |: |`,
        `| 누락 관계 수 | ${document.getElementById("slAbBaseMiss")?.textContent?.trim() || "-"} | ${document.getElementById("slAbCandMiss")?.textContent?.trim() || "-"} | ${document.getElementById("slAbKpiMiss")?.textContent?.trim() || "미측정"} |`,
        "",
        `- 근거 겹침률: ${document.getElementById("slAbOverlap")?.textContent?.trim() || "-"} · 누락 항목: ${document.getElementById("slAbOmissions")?.textContent?.trim() || "-"}`
      ];
      labCopyText(lines.join("\n"), ev.currentTarget, "참조 정보 비교 마크다운 요약");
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

    function formatColorblindDelta(val, statusCls) {
      const s = String(val == null ? "" : val).trim();
      if (!s || s === "-" || s.includes("미측정") || s.includes("미수집")) {
        return s ? `• ${s}` : "• 미측정";
      }
      if (/^[✓!▲▼•-]/.test(s)) return s;
      if (s.includes("(-") || s.includes("절감") || s.includes("→ 0")) return `▼ ${s}`;
      if (s.includes("(+") || s.includes("증가")) return `▲ ${s}`;
      if (statusCls === "tone-sec" || s.includes("누락") || s.includes("실패") || s.includes("미달")) return `! ${s}`;
      if (statusCls === "tone-live" || s.includes("0건") || s.includes("보존") || s.includes("통과")) return `✓ ${s}`;
      return s;
    }

    function syncTokenTrackState(trackId, barId, noteId, rawTokText, widthPct) {
      const track = document.getElementById(trackId);
      const bar = document.getElementById(barId);
      const note = document.getElementById(noteId);
      const txt = String(rawTokText || "");
      const isUnmeasured = !txt || txt.includes("미수집") || txt.includes("미측정") || txt === "-";
      const isZeroDeterministic = !isUnmeasured && (
        txt.startsWith("0 tok")
        || txt.startsWith("0 토큰")
        || txt.includes("결정론적 0 tok")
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
          note.textContent = "• 미수집 (0으로 추정하지 않음)";
          note.hidden = false;
        } else if (isZeroDeterministic) {
          note.textContent = "✓ 규칙 처리 · 0 토큰 (모델 미호출)";
          note.hidden = false;
        } else {
          note.textContent = "";
          note.hidden = true;
        }
      }
      return { isUnmeasured, isZeroDeterministic };
    }

    function syncAbDiffRowHighlights(d) {
      const pairs = [
        ["acc", d?.baseAcc, d?.candAcc],
        ["tok", d?.baseTok, d?.candTok],
        ["lat", d?.baseLat, d?.candLat],
        ["miss", d?.baseMiss, d?.candMiss]
      ];
      pairs.forEach(([metric, aVal, bVal]) => {
        const aNorm = String(aVal ?? "").trim();
        const bNorm = String(bVal ?? "").trim();
        const unmeasured = !d || !aNorm || !bNorm || aNorm === "-" || bNorm === "-" || aNorm === "미측정" || bNorm === "미측정";
        const changed = !unmeasured && aNorm !== bNorm;
        document.querySelectorAll(`.sl-diff-row[data-diff-metric="${metric}"]`).forEach((row) => {
          row.classList.toggle("is-diff-changed", changed);
          row.classList.toggle("is-diff-same", !changed);
        });
      });
    }

    function clearAbDetail(reasonMsg) {
      activeAbRunId = null;
      setTxt("slAbTitle", "참조 정보 선택 정책 비교 (A/B)");
      setBadge(document.getElementById("slAbBadge"), "tone-neutral", "미측정");
      setTxt("slAbKpiAcc", "미측정");
      setTxt("slAbKpiTok", "미측정");
      setTxt("slAbKpiMiss", "미측정");
      setTxt("slAbBaseName", "-");
      setTxt("slAbBaseAcc", "미측정");
      setTxt("slAbBaseTok", "미측정");
      setTxt("slAbBaseLat", "-");
      setTxt("slAbBaseMiss", "-");
      setTxt("slAbCandName", "-");
      setTxt("slAbCandAcc", "미측정");
      setTxt("slAbCandTok", "미측정");
      setTxt("slAbCandLat", "-");
      setTxt("slAbCandMiss", "-");
      syncAbDiffRowHighlights(null);
      syncTokenTrackState("slAbBaseTrack", "slAbBaseBar", "slAbBaseBarNote", "미측정", "0%");
      syncTokenTrackState("slAbCandTrack", "slAbCandBar", "slAbCandBarNote", "미측정", "0%");
      const baseWrap = document.getElementById("slAbBaseBarWrap");
      if (baseWrap) {
        baseWrap.setAttribute("data-ut-val", "미측정");
        baseWrap.setAttribute("data-ut-body", reasonMsg || "수집된 기준 정책 토큰 데이터가 없습니다.");
        baseWrap.setAttribute("data-ut-tone", "neutral");
      }
      const candWrap = document.getElementById("slAbCandBarWrap");
      if (candWrap) {
        candWrap.setAttribute("data-ut-val", "미측정");
        candWrap.setAttribute("data-ut-body", reasonMsg || "수집된 후보 정책 토큰 데이터가 없습니다.");
        candWrap.setAttribute("data-ut-tone", "neutral");
      }
      setTxt("slAbOverlap", "-");
      setTxt("slAbOmissions", "-");
      setTxt("slAbSavedSrc", reasonMsg || "수집된 데이터 없음");
      renderTechList(document.getElementById("slAbTechList"), [["평가 식별자", "-"]]);
      const costLink = document.getElementById("slAbCostLink");
      if (costLink) costLink.href = Sel.buildUrl("llm-cost", "");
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
      setTxt("slAbKpiAcc", formatColorblindDelta(d.accDelta || d.candAcc || "미측정", d.cls));
      setTxt("slAbKpiTok", formatColorblindDelta(d.tokDelta || d.candTok || "미측정", d.cls));
      setTxt("slAbKpiMiss", formatColorblindDelta(d.missDelta || d.candMiss || "미측정", d.cls));
      setTxt("slAbBaseName", d.baseDisplayName || d.baseName);
      setTxt("slAbBaseAcc", d.baseAcc);
      setTxt("slAbBaseTok", d.baseTok);
      setTxt("slAbBaseLat", d.baseLat);
      setTxt("slAbBaseMiss", d.baseMiss);
      setTxt("slAbCandName", d.candDisplayName || d.candName);
      setTxt("slAbCandAcc", d.candAcc);
      setTxt("slAbCandTok", d.candTok);
      const baseState = syncTokenTrackState("slAbBaseTrack", "slAbBaseBar", "slAbBaseBarNote", d.baseTok, "100%");
      const baseWrap = document.getElementById("slAbBaseBarWrap");
      if (baseWrap) {
        baseWrap.setAttribute("data-ut-val", d.baseTok || "미측정");
        baseWrap.setAttribute("data-ut-body", `${d.baseDisplayName || d.baseName || "기준 정책"} · 정확도 ${d.baseAcc || "미측정"}`);
        baseWrap.setAttribute("data-ut-tone", baseState.isUnmeasured ? "neutral" : "auto");
      }
      syncTokenTrackState("slAbCandTrack", "slAbCandBar", "slAbCandBarNote", d.candTok, d.candPct || "0%");
      const wrap = document.getElementById("slAbCandBarWrap");
      if (wrap) {
        wrap.setAttribute("data-ut-val", d.candTok || "미측정");
        wrap.setAttribute("data-ut-body", `${d.candDisplayName || d.candName || "후보 정책"} · 근거 겹침률 ${d.overlap || "미측정"}`);
        wrap.setAttribute("data-ut-tone", d.cls === "tone-live" ? "live" : (d.cls === "tone-sec" ? "sec" : "neutral"));
      }
      setTxt("slAbCandLat", d.candLat);
      setTxt("slAbCandMiss", d.candMiss);
      syncAbDiffRowHighlights(d);
      setTxt("slAbOverlap", d.overlap);
      setTxt("slAbOmissions", d.omissions);
      const savedSrcEl = document.getElementById("slAbSavedSrc");
      const cmpIso = d.recordedAt || d.evaluatedAt || d.timestamp || "";
      if (savedSrcEl && cmpIso) {
        labStampTzEl(savedSrcEl, cmpIso, `${d.savedSrc || "비교 스냅샷"} · `, "");
      } else {
        setTxt("slAbSavedSrc", d.savedSrc);
      }
      renderTechList(document.getElementById("slAbTechList"), [
        ["평가 식별자", rid],
        ["원본 기준 정책 키", d.baseName],
        ["원본 후보 정책 키", d.candName],
        ["원본 정책 쌍", d.rawPolicyPair || `${d.baseName} → ${d.candName}`]
      ]);
      const costLink = document.getElementById("slAbCostLink");
      if (costLink) costLink.href = Sel.buildUrl("llm-cost", rid);
      if (!(opts && opts.skipUrl) && getActivePanelId() === "context-selection-comparisons") {
        Sel.set(rid, { push: false });
      }
      updateLabChatContext("참조 정보 비교", d.displayLabel || d.title || rid, `${d.badge || ""} · ${d.tokDelta || ""}`);
      if (opts && opts.focus) Sel.focus(tr);
    }

    document.getElementById("slAbCopyLinkBtn")?.addEventListener("click", (ev) => {
      copyItemDeepLink("context-selection-comparisons", activeAbRunId || Sel.get(), ev.currentTarget);
    });

    /* =====================================================================
       LIVE EMPTY / NOT-MEASURED RENDERERS (Zero sample leakage in Live mode)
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
      setTxt("slRunsCount", `표시: ${shown} / ${rows.length} 실행`);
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
      toast("실험 실행 목록의 필터를 초기화했습니다.");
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
      openUpgradedDrawer({
        title: run.display_title || run.module_label || "격리 실험 실행",
        badge: run.status_label || "실측",
        tone,
        meta: `${run.module_label || targetMod} · 격리 범위: ${run.sandbox_scope || "lab-sandbox"}`,
        summary: run.summary || "격리 환경에서 실행된 실험 기록입니다.",
        primaryFacts: [
          ["실험 모듈", run.module_label || targetMod],
          ["측정 상태", run.status_label || "실측"],
          ["격리 범위", run.sandbox_scope || "lab-sandbox"],
          ["운영 부작용", `${run.side_effects ?? 0}건`]
        ],
        techFacts: Array.isArray(run.tech_details) && run.tech_details.length > 0
          ? run.tech_details
          : [
              ["실행 식별자", run.run_id || "-"],
              ["원본 식별자", run.raw_id || run.run_id || "-"],
              ["모듈 키", targetMod],
              ["격리 범위", run.sandbox_scope || "lab-sandbox"]
            ],
        itemId: run.run_id || "",
        skipUrl: !!(opts && opts.skipUrl),
        href: Sel.buildUrl(targetMod, ""),
        hrefLabel: `${run.module_label || targetMod} 워크벤치 열기 →`,
        triggerEl
      });
    }

    function renderSummaryRunsTable(runs, emptyMsg) {
      const tbody = document.querySelector("#slRecentRunsTable tbody");
      if (!tbody) return;
      activeSummaryRunsMap = {};
      if (!Array.isArray(runs) || runs.length === 0) {
        renderEmptyTableRow(tbody, 6, emptyMsg || "수집된 격리 실험 실행 기록이 없습니다 (미측정).");
        setTxt("slRunsCount", "표시: 0 / 0 실행");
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
        tr.setAttribute("data-run-id", runId);
        tr.setAttribute("data-sl-nav-target", targetMod);
        tr.append(
          makeCell(run.display_title || run.module_label || runId, "cell-strong"),
          makeCell(run.module_label || targetMod, ""),
          makeCell(run.sandbox_scope || "lab-sandbox", "cell-mono"),
          makeCell(run.summary || "-", ""),
          makeCell(`${run.side_effects ?? 0}건`, "cell-mono")
        );
        const statusTd = document.createElement("td");
        const tone = run.status_tone === "live" ? "tone-live" : (run.status_tone === "sre" ? "tone-sre" : "tone-neutral");
        statusTd.appendChild(makeInlineStatusSpan(tone, run.status_label || "실측"));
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

    LIVE_EMPTY_RENDERERS["labs"] = (reason) => {
      const note = reason || "수집된 데이터 없음";
      setPlainBadge(document.getElementById("slLauncherCountBadge"), "tone-neutral", "7개 모듈 · Live 미측정");
      setPlainBadge(document.getElementById("slIsoSummaryBadge"), "tone-neutral", "실측 대기");
      setTxt("slIsoSummaryDesc", `${note} · lab-sandbox 격리 경계는 유지됩니다.`);
      setTxt("slIsoResCount", "미측정");
      setTxt("slIsoBatchCount", "미측정");
      setTxt("slIsoRuleCount", "미측정");
      setTxt("slIsoSideEffects", "0건 (차단)");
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
        card.setAttribute("data-ut-body", `${note} · 예제 데이터로 대체하지 않습니다.`);
        card.setAttribute("data-ut-tone", "neutral");
      });
      renderSummaryRunsTable([], `${note}: 수집된 격리 실험 실행 기록이 없습니다.`);
    };

    LIVE_EMPTY_RENDERERS["aks-commerce"] = (reason) => {
      const note = reason || "미측정 (수집된 데이터 없음)";
      LIVE_NODE_DRAWER_INFO = {};
      stopChaosTimer("대기 (300초 상한)");
      chaosVerifiedScenario = null;
      syncChaosPanelMode(false);
      populateChaosScenarioOptions(false);
      if (step1) step1.disabled = true;
      if (step2) step2.disabled = true;
      if (step3) step3.disabled = true;
      setTxt("slChaosLog", "Live 모드에서는 lab-sandbox 읽기 전용 실측 관측만 수행합니다. 3단계 카오스 리허설 시뮬레이션은 Sample 모드에서 실행할 수 있습니다.");
      setTxt("slAksSub", note);
      setBadge(document.getElementById("slAksOverallBadge"), "tone-neutral", "미측정");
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
        setBadge(node.querySelector("[data-node-badge]"), "tone-neutral", "미측정");
        const mEl = node.querySelector("[data-node-metric]");
        if (mEl) mEl.textContent = "미측정";
        node.setAttribute("data-ut-title", defaultTitles[key] || key);
        node.setAttribute("data-ut-val", "미측정");
        node.setAttribute("data-ut-body", `${note} · 예제 데이터 미노출`);
        node.setAttribute("data-ut-tone", "neutral");
      });
      setTxt("slSlo1Title", "전환 회복률 SLO");
      setTxt("slSlo2Title", "전환 근거 완전성 SLO");
      setPlainBadge(document.getElementById("slSlo1Badge"), "tone-neutral", "미측정");
      setSloDisplay("slSlo1Primary", "slSlo1Val", "미측정", "데이터 없음 (미수집)");
      setPlainBadge(document.getElementById("slSlo2Badge"), "tone-neutral", "미측정");
      setSloDisplay("slSlo2Primary", "slSlo2Val", "미측정", "데이터 없음 (미수집)");
      setTxt("slAksRollbackLabel", "실측 전환 · 배치");
      setTxt("slAksRollbackStat", "미측정");
      setPlainBadge(document.getElementById("slAksSignalBadge"), "tone-neutral", "미측정");
      renderAksSignalsTable([]);
      renderAksTransitionsTable([], `${note}: 수집된 상태 전환 기록이 없습니다.`);
      setTopoLiveRings(false);
      const gapEl = document.getElementById("slAksGapNote");
      if (gapEl) {
        const strong = document.createElement("strong");
        strong.textContent = "근거 공백 (Evidence Gap): ";
        gapEl.replaceChildren(strong, document.createTextNode(`${note} (0 대체 금지)`));
      }
      setBadge(document.getElementById("slAksEffectBadge"), "tone-neutral", "미측정");
      setTxt("slAksActionName", "없음 (lab-sandbox 읽기 전용 관측)");
      setTxt("slAksEffectText", note);
    };

    LIVE_EMPTY_RENDERERS["assurance-twin"] = (reason) => {
      const note = reason || "수집된 사전 검증 리뷰 없음";
      activeTwinPrMap = {};
      activeTwinPrKey = null;
      const reloadBtn = document.getElementById("slTwinReloadBtn");
      if (reloadBtn) reloadBtn.disabled = true;
      setTxt("slTwinRevisionPill", "온톨로지 기준선: 미측정");
      setTxt("slTwinBeforeTitle", "적용 전 · 현재 보안·정책 상태");
      setPlainBadge(document.getElementById("slTwinBeforeBadge"), "tone-neutral", "미측정");
      setBadge(document.getElementById("slTwinVerdict"), "tone-neutral", "미측정");
      setPlainBadge(document.getElementById("slTwinAfterCount"), "tone-neutral", "미측정");
      setTxt("slTwinResTitle", "영향받는 리소스 (미측정)");
      renderDiffLines(document.getElementById("slTwinBeforeLines"), "diff-line-del", [], note);
      renderDiffLines(document.getElementById("slTwinAfterLines"), "diff-line-add", [], note);
      renderTwinResources(document.getElementById("slTwinResources"), [], note);
      const sel = document.getElementById("slTwinPrSelect");
      if (sel) {
        const opt = document.createElement("option");
        opt.value = "";
        opt.textContent = note;
        sel.replaceChildren(opt);
      }
      const tbody = document.querySelector("#slTwinPrTable tbody");
      renderEmptyTableRow(tbody, 5, note);
      setTxt("slTwinListCount", "표시: 0 / 0 리뷰");
      const twinEmpty = document.getElementById("slTwinEmpty");
      if (twinEmpty) twinEmpty.hidden = true;
      setTxt("slTwinSummary", note);
      setTxt("slTwinKvVerdict", "미측정");
      setTxt("slTwinKvMode", "미측정");
      setTxt("slTwinRawKey", "-");
      setTxt("slTwinRawType", "-");
      setTxt("slTwinAct", "-");
      setTxt("slTwinCorr", "-");
      setTxt("slTwinDigest", "-");
      setTxt("slTwinRev", "-");
      setTxt("slTwinFresh", "미측정");
      setTxt("slTwinWithheld", "-");
      const auditLink = document.getElementById("slTwinAuditLink");
      if (auditLink) auditLink.href = Sel.buildUrl("audit", "");
    };

    LIVE_EMPTY_RENDERERS["forecast-learning"] = (reason) => {
      const note = reason || "수집된 데이터 없음 (미측정)";
      activeForecastItemId = null;
      setTxt("slForecastCalTitle", "예측 보정 & 벤치마크 검증 곡선");
      setBadge(document.getElementById("slForecastCalBadge"), "tone-neutral", "미측정");
      renderCalSvgSeries([], null, note);
      setTxt("slCalReadout", `${note} · 표본 부재 구간은 0으로 대체하지 않습니다.`);
      setTxt("slForecastSummary", `${note} · 보정 점이나 히트맵 시간대를 선택하면 요약이 표시됩니다.`);
      setTxt("slForecastTechKey", "-");
      setTxt("slDebtStore", "미측정");
      setTxt("slDebtLabel1", "전환 완전성");
      setTxt("slDebtLabel2", "커버리지 총계");
      setTxt("slDebtLabel3", "초기 상태 한정");
      setTxt("slDebtLabel4", "보관 만료 부채");
      setTxt("slDebtLabel5", "벤치마크 검증");
      setTxt("slDebtCompleteness", "미측정");
      setTxt("slDebtOverdue", "미측정");
      setTxt("slDebtOutbox", "미측정");
      setTxt("slDebtRetention", "미측정");
      setTxt("slDebtLead", "미측정");
      setTxt("slDebtUnmeasured", "데이터 없음 (미수집)");
      setTxt("slForecastHmTitle", "요일 × 시간대별 관측 커버리지 히트맵 (KST)");
      setTxt("slForecastHmDesc", "셀에 마우스를 올리거나 클릭하면 해당 시간대(KST)의 실측 관측 밀도와 미수집 구간을 확인할 수 있습니다.");
      setTxt("slHmLegend1", "<250건 관측");
      setTxt("slHmLegend2", "250~499건 집중");
      setTxt("slHmLegend3", "500건+ 고밀도");
      renderForecastHeatmapGrid(buildEmptyLiveHeatmapMatrix(), true);
      setTxt("slForecastOutcomeTitle", "기준선 · 커버리지 결과 분포 (미측정)");
      renderForecastOutcomes([], note);
    };

    LIVE_EMPTY_RENDERERS["conversation-assurance"] = (reason) => {
      const note = reason || "수집된 평가 데이터 없음 (미측정)";
      activeConvCasesMap = {};
      setPlainBadge(document.getElementById("slConvTopBadge1"), "tone-neutral", "LLM 호출: 미측정");
      setPlainBadge(document.getElementById("slConvTopBadge2"), "tone-neutral", "케이스: 미측정");
      setPlainBadge(document.getElementById("slConvTopBadge3"), "tone-neutral", "평가 원장: 미측정");
      setTxt("slConvPantheonSummary", `대화 품질 · LLM 호출 실측 요약 (${note})`);
      setTxt("slConvPantheonMeta", "0개 집계");
      const agentHead = document.getElementById("slConvAgentHead");
      if (agentHead) {
        const tr = document.createElement("tr");
        [
          ["기능 / 모델", false],
          ["단계", false],
          ["모드", false],
          ["호출 수", true],
          ["평균 입력 토큰", true],
          ["평균 출력 토큰", true],
          ["총 토큰", true],
          ["상태", false]
        ].forEach(([h, isNum]) => {
          const th = document.createElement("th");
          th.scope = "col";
          if (isNum) th.className = "sl-table-num";
          th.textContent = h;
          tr.appendChild(th);
        });
        agentHead.replaceChildren(tr);
      }
      renderEmptyTableRow(document.querySelector("#slConvAgentTable tbody"), 8, note);
      setTxt("slConvCardTitle", "실측 대화 평가 케이스 (0건)");
      const zeroConvCard = document.getElementById("slConvZeroStateCard");
      if (zeroConvCard) zeroConvCard.hidden = false;
      const filterSel = document.getElementById("slConvFilter");
      if (filterSel && filterSel.options.length >= 4) {
        filterSel.options[0].textContent = "판정: 전체 (0)";
        filterSel.options[1].textContent = "통과 (0)";
        filterSel.options[2].textContent = "검토 필요 (0)";
        filterSel.options[3].textContent = "실패 (0)";
        filterSel.value = "all";
      }
      const searchEl = document.getElementById("slConvSearch");
      if (searchEl) searchEl.value = "";
      renderEmptyTableRow(document.querySelector("#slConvTable tbody"), 6, note);
      setTxt("slConvCount", "표시: 0 / 0 케이스");
      const empty = document.getElementById("slConvEmpty");
      if (empty) empty.hidden = true;
      clearConvDetail(note);
      renderDisputeListForCurrentMode();
    };

    LIVE_EMPTY_RENDERERS["context-selection-comparisons"] = (reason) => {
      const note = reason || "수집된 비교 평가 없음 (미측정)";
      activeAbRunsMap = {};
      setBadge(document.getElementById("slAbHeaderBadge"), "tone-neutral", "미측정");
      clearAbDetail(note);
      const filterSel = document.getElementById("slAbFilter");
      if (filterSel && filterSel.options.length >= 4) {
        filterSel.options[0].textContent = "결과: 전체 (0)";
        filterSel.options[1].textContent = "통과 (0)";
        filterSel.options[2].textContent = "실패 (0)";
        filterSel.options[3].textContent = "보류 / 미수집 (0)";
        filterSel.value = "all";
      }
      const searchEl = document.getElementById("slAbSearch");
      if (searchEl) searchEl.value = "";
      renderEmptyTableRow(document.querySelector("#slAbTable tbody"), 7, note);
      setTxt("slAbCount", "표시: 0 / 0 평가");
      const empty = document.getElementById("slAbEmpty");
      if (empty) empty.hidden = true;
    };

    /* =====================================================================
       SAMPLE MODE RENDERERS (Restored cleanly ONLY when Sample mode active)
       ===================================================================== */
    function updateConvChipsAndSummary(total, passCnt, reviewCnt, failCnt) {
      const p = Number(passCnt || 0);
      const r = Number(reviewCnt || 0);
      const f = Number(failCnt || 0);
      const t = Number(total || 0);
      const chipMap = {
        all: `전체 (${t})`,
        pass: `통과 (${p})`,
        fail: `실패 (${f})`,
        abstain: `기권 · 검토 (${r})`
      };
      document.querySelectorAll("#slConvVerdictChips [data-conv-chip]").forEach((btn) => {
        const key = btn.getAttribute("data-conv-chip") || "all";
        if (chipMap[key]) btn.textContent = chipMap[key];
      });
      setTxt("slConvPassRate", t > 0 ? labFormatPercent((p / t) * 100, 1) : "미측정");
      setTxt("slConvPassNum", labFormatNumber(p, 0));
      setTxt("slConvFailNum", labFormatNumber(f, 0));
      setTxt("slConvAbstainNum", labFormatNumber(r, 0));
    }

    function renderConvCasesTable(casesList, passCnt, reviewCnt, failCnt, cardTitle) {
      setTxt("slConvCardTitle", cardTitle);
      const nextCases = {};
      const tbody = document.querySelector("#slConvTable tbody");
      if (!tbody) return;
      if (!Array.isArray(casesList) || casesList.length === 0) {
        activeConvCasesMap = {};
        renderEmptyTableRow(tbody, 6, "수집된 대화 품질 평가 케이스가 없습니다 (미측정).");
        const filterSel = document.getElementById("slConvFilter");
        if (filterSel && filterSel.options.length >= 4) {
          filterSel.options[0].textContent = "판정: 전체 (0)";
          filterSel.options[1].textContent = "통과 (0)";
          filterSel.options[2].textContent = "검토 · 기권 (0)";
          filterSel.options[3].textContent = "실패 (0)";
        }
        updateConvChipsAndSummary(0, 0, 0, 0);
        setTxt("slConvCount", "표시: 0 / 0 케이스");
        const empty = document.getElementById("slConvEmpty");
        if (empty) empty.hidden = true;
        clearConvDetail("수집된 평가 케이스가 없습니다.");
        return;
      }
      const frag = document.createDocumentFragment();
      casesList.forEach((c, idx) => {
        const cid = c.case_id || `case-${idx}`;
        const displayLbl = c.display_label || `${c.agent || "에이전트"} 평가 케이스 #${idx + 1}`;
        const rawMeta = String(c.meta || "");
        const hasIsoInMeta = /\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}/.test(rawMeta);
        const localizedMeta = hasIsoInMeta
          ? H.localizeIsoTimestamps(rawMeta)
          : (c.recorded_at ? `${rawMeta ? `${rawMeta} · ` : ""}${labFormatTimestamp(c.recorded_at)}` : (rawMeta || "-"));
        nextCases[cid] = {
          id: `${displayLbl} · ${c.agent || "Bragi"}`,
          displayLabel: displayLbl,
          agentName: c.agent || "Bragi",
          meta: localizedMeta,
          recordedAt: c.recorded_at || "",
          badge: c.verdict_badge || "실측",
          cls: c.verdict_tone || "tone-live",
          q: c.question || "-",
          agent: `${c.agent || "Bragi"} 응답 내용`,
          a: c.answer || "-",
          rubricLabels: Array.isArray(c.rubric_labels) && c.rubric_labels.length >= 4
            ? c.rubric_labels
            : (isLabLiveMode() ? null : SAMPLE_RUBRIC_LABELS),
          r: Array.isArray(c.rubric) && c.rubric.length >= 4 ? c.rubric : ["-", "-", "-", "-"],
          techDetails: Array.isArray(c.tech_details) && c.tech_details.length > 0
            ? c.tech_details
            : [["케이스 ID", cid], ["담당 에이전트", c.agent || "Bragi"], ["판정 키", c.verdict || "pass"]]
        };
        const tr = document.createElement("tr");
        tr.tabIndex = 0;
        tr.style.cursor = "pointer";
        tr.setAttribute("data-fdai-nav-row", "1");
        tr.setAttribute("data-conv-id", cid);
        tr.setAttribute("data-conv-verdict", c.verdict || "pass");
        tr.setAttribute("aria-selected", idx === 0 ? "true" : "false");
        if (idx === 0) tr.classList.add("sl-row-selected");

        const tdId = makeCell(displayLbl, "cell-strong");
        tdId.setAttribute("data-ut-title", displayLbl);
        tdId.setAttribute("data-ut-val", c.verdict_badge || "실측");
        tdId.setAttribute("data-ut-meta", `원본 케이스 ID: ${cid}`);
        const tdAgent = document.createElement("td");
        const pair = document.createElement("span");
        pair.className = "sl-icon-pair";
        const img = document.createElement("img");
        img.className = "agent-ico";
        img.src = safeAssetSrc(c.agent_icon, "/agent-icons/bragi.svg");
        img.alt = "";
        pair.append(img, document.createTextNode(c.agent || "Bragi"));
        tdAgent.appendChild(pair);
        const tdScore = makeCell(c.score_text || "-", "cell-mono");
        const tdHall = document.createElement("td");
        const hallText = c.hallucination_text || "미측정";
        const hallTone = hallText.includes("미측정") ? "tone-neutral" : "tone-live";
        tdHall.appendChild(makeInlineStatusSpan(hallTone, hallText));
        const tdBound = document.createElement("td");
        tdBound.appendChild(makeInlineStatusSpan("tone-live", c.boundary_text || "-"));
        const tdVerdict = document.createElement("td");
        tdVerdict.appendChild(makeInlineStatusSpan(c.verdict_tone || "tone-neutral", c.verdict_badge || "-"));
        tr.append(tdId, tdAgent, tdScore, tdHall, tdBound, tdVerdict);
        frag.appendChild(tr);
      });
      activeConvCasesMap = nextCases;
      tbody.replaceChildren(frag);
      const filterSel = document.getElementById("slConvFilter");
      if (filterSel && filterSel.options.length >= 4) {
        filterSel.options[0].textContent = `판정: 전체 (${casesList.length})`;
        filterSel.options[1].textContent = `통과 (${passCnt})`;
        filterSel.options[2].textContent = `검토 · 기권 (${reviewCnt})`;
        filterSel.options[3].textContent = `실패 (${failCnt})`;
      }
      updateConvChipsAndSummary(casesList.length, passCnt, reviewCnt, failCnt);
      filterConv();
      const firstRow = tbody.querySelector("tr[data-conv-id]");
      if (firstRow) selectConvRow(firstRow, { skipUrl: true });
    }

    function renderAbComparisonsTable(comparisons, emptyMsg) {
      const tbody = document.querySelector("#slAbTable tbody");
      if (!tbody) return;
      if (!Array.isArray(comparisons) || comparisons.length === 0) {
        activeAbRunsMap = {};
        renderEmptyTableRow(tbody, 7, emptyMsg || "수집된 A/B 컨텍스트 비교 평가가 없습니다 (미측정).");
        const filterSel = document.getElementById("slAbFilter");
        if (filterSel && filterSel.options.length >= 4) {
          filterSel.options[0].textContent = "결과: 전체 (0)";
          filterSel.options[1].textContent = "통과 (0)";
          filterSel.options[2].textContent = "실패 (0)";
          filterSel.options[3].textContent = "보류 / 미수집 (0)";
        }
        setTxt("slAbCount", "표시: 0 / 0 평가");
        const empty = document.getElementById("slAbEmpty");
        if (empty) empty.hidden = true;
        clearAbDetail(emptyMsg || "수집된 비교 평가 없음");
        return;
      }
      const nextRuns = {};
      const frag = document.createDocumentFragment();
      let passN = 0, failN = 0, unmN = 0;
      comparisons.forEach((item, idx) => {
        const rid = item.id || `cmp-${idx}`;
        const st = item.status || "pass";
        if (st === "pass") passN += 1;
        else if (st === "fail") failN += 1;
        else unmN += 1;
        const displayLabel = item.display_label || item.title || rid;
        const displayPair = item.display_pair || item.policy_pair || "-";
        nextRuns[rid] = {
          displayLabel,
          title: item.title || displayLabel,
          badge: item.badge || "실측",
          cls: item.cls || "tone-live",
          accDelta: item.acc_delta || "미측정",
          tokDelta: item.tok_delta || "미측정",
          missDelta: item.miss_delta || "미측정",
          baseName: item.base_name || "-",
          baseDisplayName: item.base_display_name || item.base_name || "-",
          baseAcc: item.base_acc || "-",
          baseTok: item.base_tok || "-",
          baseLat: item.base_lat || "-",
          baseMiss: item.base_miss || "-",
          candName: item.cand_name || "-",
          candDisplayName: item.cand_display_name || item.cand_name || "-",
          candAcc: item.cand_acc || "-",
          candTok: item.cand_tok || "-",
          candPct: item.cand_pct || "0%",
          candLat: item.cand_lat || "-",
          candMiss: item.cand_miss || "-",
          overlap: item.overlap || "-",
          omissions: item.omissions || "-",
          savedSrc: item.saved_src || "-",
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
        tdLabel.setAttribute("data-ut-val", item.badge || "실측");
        tdLabel.setAttribute("data-ut-meta", `원본 평가 ID: ${rid}`);
        tr.append(
          tdLabel,
          makeCell(displayPair, ""),
          makeCell(item.acc_delta || "-", "cell-mono"),
          makeCell(item.tok_delta || "-", "cell-mono"),
          makeCell(item.lat_delta || "-", "cell-mono"),
          makeCell(item.miss_delta || "-", "cell-mono")
        );
        const tdRes = document.createElement("td");
        tdRes.appendChild(makeInlineStatusSpan(item.cls || "tone-live", item.tableBadge || item.badge || "실측"));
        tr.appendChild(tdRes);
        frag.appendChild(tr);
      });
      activeAbRunsMap = nextRuns;
      tbody.replaceChildren(frag);
      const filterSel = document.getElementById("slAbFilter");
      if (filterSel && filterSel.options.length >= 4) {
        filterSel.options[0].textContent = `결과: 전체 (${comparisons.length})`;
        filterSel.options[1].textContent = `통과 (${passN})`;
        filterSel.options[2].textContent = `실패 (${failN})`;
        filterSel.options[3].textContent = `보류 / 미수집 (${unmN})`;
      }
      filterAbRows();
      const firstRow = tbody.querySelector("tr[data-ab-id]");
      if (firstRow) selectAbRow(firstRow, { skipUrl: true });
    }

    SAMPLE_RENDERERS["labs"] = () => {
      setPlainBadge(document.getElementById("slLauncherCountBadge"), "tone-neutral", SAMPLE_SUMMARY.countBadge);
      setPlainBadge(document.getElementById("slIsoSummaryBadge"), "tone-human", "Sample 시연 경계");
      setTxt("slIsoSummaryDesc", "Sample 시연 데이터를 표시 중입니다. 운영 구독 연결은 차단되어 있으며 실행 부작용은 0건입니다.");
      setTxt("slIsoResCount", "124개 (Sample)");
      setTxt("slIsoBatchCount", "172건 (Sample)");
      setTxt("slIsoRuleCount", "52종 (Sample)");
      setTxt("slIsoSideEffects", "0건 (격리)");
      Object.entries(SAMPLE_SUMMARY.modules).forEach(([modId, info]) => {
        const card = document.querySelector(`.sl-launcher-card[data-sl-nav="${modId}"]`);
        if (!card) return;
        setPlainBadge(card.querySelector(".sl-launcher-head .cs-badge, .sl-launcher-head .cs-status-inline"), info.badgeTone, info.badge);
        const sub = card.querySelector(".wb-item-sub");
        if (sub) sub.textContent = info.sub;
        const kvSpan = card.querySelector(".sl-launcher-metric span");
        const kvStrong = card.querySelector(".sl-launcher-metric strong");
        if (kvSpan) kvSpan.textContent = info.label;
        if (kvStrong) kvStrong.textContent = info.value;
        card.setAttribute("data-ut-title", info.utTitle);
        card.setAttribute("data-ut-val", info.utVal);
        card.setAttribute("data-ut-body", info.utBody);
        card.setAttribute("data-ut-tone", info.utTone);
      });
      renderSummaryRunsTable(SAMPLE_SUMMARY.runs);
    };

    SAMPLE_RENDERERS["aks-commerce"] = () => {
      stopChaosTimer("대기 (300초 상한)");
      chaosVerifiedScenario = null;
      syncChaosPanelMode(true);
      setChaosStepProgress(0);
      populateChaosScenarioOptions(true);
      if (step1) step1.disabled = false;
      if (step2) step2.disabled = true;
      if (step3) step3.disabled = true;
      setTxt("slChaosLog", "1단계 [사전 검증]을 실행해 격리 네임스페이스(lab-sandbox) 안전 조건을 먼저 확인하세요.");
      resetSampleAksTopo();
      renderAksTransitionsTable(SAMPLE_AKS_TRANSITIONS);
      setPlainBadge(document.getElementById("slAksTransBadge"), "tone-human", "Sample 2건");
      setTopoLiveRings(false);
    };

    SAMPLE_RENDERERS["assurance-twin"] = () => {
      if (typeof syncTwinSimulatorTargets === "function") {
        syncTwinSimulatorTargets(SAMPLE_SIM_TARGETS, false);
      }
      setTxt("slTwinRevisionPill", "기준선 복제본 #4812 (Sample)");
      setTxt("slTwinBeforeTitle", "적용 전 · 현재 보안·정책 상태 (#4812)");
      setPlainBadge(document.getElementById("slTwinBeforeBadge"), "tone-live", "탐지 0건");
      activeTwinPrMap = Object.assign({}, SAMPLE_TWIN_PRS);
      const sel = document.getElementById("slTwinPrSelect");
      const tbody = document.querySelector("#slTwinPrTable tbody");
      const optFrag = document.createDocumentFragment();
      const rowFrag = document.createDocumentFragment();
      Object.entries(SAMPLE_TWIN_PRS).forEach(([key, item], idx) => {
        const opt = document.createElement("option");
        opt.value = key;
        opt.textContent = item.optionLabel;
        if (idx === 0) opt.selected = true;
        optFrag.appendChild(opt);

        const tr = document.createElement("tr");
        tr.tabIndex = 0;
        tr.style.cursor = "pointer";
        tr.setAttribute("data-twin-pr", key);
        const sampleVerdict = key === "pr88" ? "blocked" : (key === "pr409" ? "clear" : (key === "pr204" ? "unmeasured" : "needs_review"));
        tr.setAttribute("data-twin-verdict", sampleVerdict);
        tr.setAttribute("aria-selected", idx === 0 ? "true" : "false");
        if (idx === 0) tr.classList.add("sl-row-selected");
        const tdRef = makeCell(item.reviewKey, "cell-mono cell-strong");
        const tdVerdict = document.createElement("td");
        tdVerdict.appendChild(makeInlineStatusSpan(item.tableVerdictTone, item.tableVerdict));
        const tdMode = makeCell(H.mode(item.tableMode), "");
        const tdCnt = makeCell(item.tableCount, "cell-mono");
        const tdFresh = document.createElement("td");
        tdFresh.appendChild(makeInlineStatusSpan(item.tableFreshTone, item.tableFresh));
        tr.append(tdRef, tdVerdict, tdMode, tdCnt, tdFresh);
        rowFrag.appendChild(tr);
      });
      if (sel) sel.replaceChildren(optFrag);
      if (tbody) tbody.replaceChildren(rowFrag);
      filterTwinRows();
      selectTwinPr("pr412", true, { skipUrl: true });
    };

    function openTwinDetailDrawer(key, triggerEl) {
      const k = key || activeTwinPrKey;
      const d = k ? activeTwinPrMap[k] : null;
      if (!d) return;
      const modeKo = H.mode(d.mode || d.tableMode || "shadow");
      const title = d.displayRef || H.humanizeResourceTokens(d.reviewKey || k);
      openUpgradedDrawer({
        triggerEl,
        itemId: k,
        title,
        badge: d.verdict || "미측정",
        tone: d.verdictCls || "tone-neutral",
        meta: `${modeKo} · ${d.fresh || "미측정"}`,
        summary: `'${title}' 사전 검증 결과는 '${d.verdict || "미측정"}'이며, 현재 '${modeKo}' 모드에서 운영 변이 없이 영향 범위를 확인했습니다.`,
        primaryFacts: [
          ["판정 결과", d.verdict || "미측정"],
          ["실행 모드", modeKo],
          ["신선도", d.fresh || "미측정"],
          ["보류된 근거", d.withheld || "-"]
        ],
        techFacts: [
          ["원본 리뷰 키", d.reviewKey || k],
          ["원본 리소스 유형", d.rawResourceType || "-"],
          ["Activity ID", d.act || "-"],
          ["Correlation ID", d.corr || "-"],
          ["Evidence Digest", d.digest || "-"],
          ["Source Revision", d.rev || "-"]
        ],
        href: Sel.buildUrl("rules", d.reviewKey || k),
        hrefLabel: "정책 규칙 보기 →"
      });
    }

    function openConvDetailDrawer(cid, triggerEl) {
      const id = cid || activeConvId;
      const d = id ? activeConvCasesMap[id] : null;
      if (!d) return;
      const rLabels = Array.isArray(d.rubricLabels) && d.rubricLabels.length >= 4
        ? d.rubricLabels
        : ["호출 단계", "실행 모드", "안전 경계", "평가 원장"];
      const rVals = Array.isArray(d.r) && d.r.length >= 4 ? d.r : ["-", "-", "-", "-"];
      openUpgradedDrawer({
        triggerEl,
        itemId: id,
        title: d.displayLabel || d.id || id,
        badge: d.badge || "미측정",
        tone: d.cls || "tone-neutral",
        meta: d.meta || "-",
        summary: `${d.q || ""}\n\n${d.a || ""}`.trim(),
        primaryFacts: [
          [rLabels[0], rVals[0]],
          [rLabels[1], rVals[1]],
          [rLabels[2], rVals[2]],
          [rLabels[3], rVals[3]]
        ],
        techFacts: d.techDetails || [["케이스 ID", id], ["담당 에이전트", d.agentName || "-"]],
        href: Sel.buildUrl("conversation-search", id),
        hrefLabel: "대화 이력 보기 →"
      });
    }

    function openAbDetailDrawer(rid, triggerEl) {
      const id = rid || activeAbRunId;
      const d = id ? activeAbRunsMap[id] : null;
      if (!d) return;
      openUpgradedDrawer({
        triggerEl,
        itemId: id,
        title: d.displayLabel || d.title || id,
        badge: d.badge || "미측정",
        tone: d.cls || "tone-neutral",
        meta: `${d.baseDisplayName || d.baseName} → ${d.candDisplayName || d.candName}`,
        summary: d.savedSrc || d.title || "",
        primaryFacts: [
          ["정확도 · 호출 변화", d.accDelta || "미측정"],
          ["토큰 절감 · 변화", d.tokDelta || "미측정"],
          ["근거 겹침률", d.overlap || "-"],
          ["누락 항목", d.omissions || "-"]
        ],
        techFacts: [
          ["평가 식별자", id],
          ["원본 기준 정책 키", d.baseName || "-"],
          ["원본 후보 정책 키", d.candName || "-"],
          ["원본 정책 쌍", d.rawPolicyPair || `${d.baseName} → ${d.candName}`]
        ],
        href: Sel.buildUrl("llm-cost", id),
        hrefLabel: "AI 비용 분석 보기 →"
      });
    }

    delegateTableRows("slTwinPrTable", "data-twin-pr", (tr, key) => {
      const wasSelected = key === activeTwinPrKey;
      selectTwinPr(key, !isLabLiveMode());
      if (wasSelected || window.innerWidth < 1100) openTwinDetailDrawer(key, tr);
    });
    delegateTableRows("slConvTable", "data-conv-id", (tr, cid) => {
      const wasSelected = cid === activeConvId;
      selectConvRow(tr);
      const floatPanel = document.getElementById("slConvDetail");
      const usesFloatInspector = floatPanel && floatPanel.getAttribute("data-float-inspector") === "panel";
      if (!usesFloatInspector && (wasSelected || window.innerWidth < 1100)) openConvDetailDrawer(cid, tr);
    });
    delegateTableRows("slAbTable", "data-ab-id", (tr, rid) => {
      const wasSelected = rid === activeAbRunId;
      selectAbRow(tr);
      if (wasSelected || window.innerWidth < 1100) openAbDetailDrawer(rid, tr);
    });

    document.getElementById("slTwinAskChatBtn")?.addEventListener("click", () => {
      if (typeof window.fdaiOpenChatWithPrompt !== "function") {
        toast("채팅 연동이 아직 준비되지 않았습니다. 잠시 후 다시 시도하세요.");
        return;
      }
      const d = activeTwinPrKey ? activeTwinPrMap[activeTwinPrKey] : null;
      const title = d ? (d.displayRef || d.reviewKey || activeTwinPrKey) : (document.getElementById("slTwinRawKey")?.textContent?.trim() || "사전 검증 리뷰");
      const verdict = document.getElementById("slTwinKvVerdict")?.textContent?.trim() || "미측정";
      const fresh = document.getElementById("slTwinFresh")?.textContent?.trim() || "미측정";
      const withheld = document.getElementById("slTwinWithheld")?.textContent?.trim() || "-";
      const rec = document.getElementById("slTwinRecommendation")?.textContent?.trim() || "";
      const prompt = `[실험실 · 변경 영향 시뮬레이션] '${title}' [판정: ${verdict} · 신선도: ${fresh} · 보류 근거: ${withheld}] · ${rec} 실측 원장 근거와 정책 규칙 위반 여부를 분석해 줘. (운영 변이 없음 · 읽기 전용)`;
      window.fdaiOpenChatWithPrompt(prompt, {
        autoSend: true,
        focusContext: {
          source_domain: "labs",
          source_panel: "assurance-twin",
          entity_id: activeTwinPrKey || "",
          display_title: title,
          raw_reason: verdict
        }
      });
    });

    document.getElementById("slTwinOpenDrawerBtn")?.addEventListener("click", (ev) => {
      openTwinDetailDrawer(activeTwinPrKey, ev.currentTarget);
    });
    document.getElementById("slConvOpenDrawerBtn")?.addEventListener("click", (ev) => {
      const floatPanel = document.getElementById("slConvDetail");
      if (floatPanel && floatPanel.classList.contains("is-float-open")) {
        floatPanel.classList.remove("is-float-open");
      }
      openConvDetailDrawer(activeConvId, ev.currentTarget);
    });
    document.getElementById("slAbOpenDrawerBtn")?.addEventListener("click", (ev) => {
      openAbDetailDrawer(activeAbRunId, ev.currentTarget);
    });

    SAMPLE_RENDERERS["forecast-learning"] = () => {
      activeForecastItemId = null;
      setTxt("slForecastCalTitle", "예측 정확도 검증 곡선 (14일 표본 · Sample)");
      setBadge(document.getElementById("slForecastCalBadge"), "tone-live", "평균 오차 0.031 · 양호");
      renderCalSvgSeries(SAMPLE_CAL_POINTS, { x1: 500, y1: 34, x2: 548, y2: 26 });
      setTxt("slCalReadout", "곡선 점에 마우스를 올리거나 클릭하면 구간별 예측과 실측 차이를 표시합니다.");
      setTxt("slForecastSummary", "14일 주기 예측 기준 평균 오차 0.031로 양호합니다. 곡선 점이나 시간대 셀을 클릭하면 상세가 고정됩니다.");
      setTxt("slForecastTechKey", "sample-ewma-14d");
      setTxt("slDebtStore", "로컬 영구 저장소");
      setTxt("slDebtLabel1", "종료 완료율");
      setTxt("slDebtLabel2", "기한 초과 건수");
      setTxt("slDebtLabel3", "발행 대기 건수");
      setTxt("slDebtLabel4", "보관 만료 부채");
      setTxt("slDebtLabel5", "평균 선행 경보");
      setTxt("slDebtCompleteness", "94.2% (162 / 172)");
      setTxt("slDebtOverdue", "2건 (보류 4건)");
      setTxt("slDebtOutbox", "3건 (데드레터 0건)");
      setTxt("slDebtRetention", "0건");
      setTxt("slDebtLead", "+5.8분");
      setTxt("slDebtUnmeasured", "데이터 없음 (미수집)");
      setTxt("slForecastHmTitle", "요일 × 시간대별 예측 오차 히트맵 (KST · Sample)");
      setTxt("slForecastHmDesc", "셀에 마우스를 올리거나 클릭하면 해당 시간대(KST)의 오차율과 주요 오탐·미탐 원인을 확인할 수 있습니다.");
      setTxt("slHmLegend1", "<2% 양호");
      setTxt("slHmLegend2", "2~5% 주의");
      setTxt("slHmLegend3", ">5% 보정 필요");
      renderForecastHeatmapGrid(SAMPLE_HM_DATA, false);
      setTxt("slForecastOutcomeTitle", "예측 결과 분포 및 미탐 · 오탐 원인 분해 (172건 · Sample)");
      renderForecastOutcomes(SAMPLE_FORECAST_OUTCOMES);
      if (typeof renderForecastMetricsTable === "function") {
        renderForecastMetricsTable([
          { mechanism: "ewma-0.2", display_label: "신뢰도 0.20 구간 (EWMA)", total: 24, passed: 23, pass_rate_pct: 95.8 },
          { mechanism: "ewma-0.5", display_label: "신뢰도 0.50 구간 (EWMA)", total: 58, passed: 55, pass_rate_pct: 94.8 },
          { mechanism: "ewma-0.8", display_label: "신뢰도 0.80 구간 (EWMA)", total: 90, passed: 84, pass_rate_pct: 93.3 },
          { mechanism: "ewma-0.95", display_label: "신뢰도 0.95+ 극단 구간", total: 0, passed: 0, pass_rate_pct: null }
        ]);
      }
    };

    SAMPLE_RENDERERS["conversation-assurance"] = () => {
      const zeroConvCard = document.getElementById("slConvZeroStateCard");
      if (zeroConvCard) zeroConvCard.hidden = true;
      setPlainBadge(document.getElementById("slConvTopBadge1"), "tone-live", "근거 충실도 98.3%");
      setPlainBadge(document.getElementById("slConvTopBadge2"), "tone-live", "환각 0건");
      setPlainBadge(document.getElementById("slConvTopBadge3"), "tone-live", "안전 경계 통과 100%");
      setTxt("slConvPantheonSummary", "15-판테온 에이전트 품질 요약 (평균 28.4/30 · 라우팅 정확도 97.5% · 하드 제로 실패 0건)");
      setTxt("slConvPantheonMeta", "4개 주 대화 에이전트 집계");
      const agentHead = document.getElementById("slConvAgentHead");
      if (agentHead) {
        const tr = document.createElement("tr");
        [
          ["에이전트", false],
          ["턴 수", true],
          ["평균 / 30", true],
          ["최저 / 30", true],
          ["통과 / 검토 / 실패", false],
          ["T2 누락률", true],
          ["불필요 T2", true],
          ["상태", false]
        ].forEach(([h, isNum]) => {
          const th = document.createElement("th");
          th.scope = "col";
          if (isNum) th.className = "sl-table-num";
          th.textContent = h;
          tr.appendChild(th);
        });
        agentHead.replaceChildren(tr);
      }
      const agentTbody = document.querySelector("#slConvAgentTable tbody");
      if (agentTbody) {
        const frag = document.createDocumentFragment();
        SAMPLE_CONV_AGENTS.forEach((row) => {
          const tr = document.createElement("tr");
          const tdAgent = document.createElement("td");
          tdAgent.className = "cell-strong";
          const pair = document.createElement("span");
          pair.className = "sl-icon-pair";
          const img = document.createElement("img");
          img.className = "agent-ico";
          img.src = safeAssetSrc(row.ico, "/agent-icons/bragi.svg");
          img.alt = "";
          pair.append(img, document.createTextNode(row.agent));
          tdAgent.appendChild(pair);
          tr.append(
            tdAgent,
            makeCell(row.turns, "cell-mono"),
            makeCell(row.avg, "cell-mono"),
            makeCell(row.min, "cell-mono"),
            makeCell(row.split, "cell-mono"),
            makeCell(row.miss, "cell-mono"),
            makeCell(row.extra, "cell-mono")
          );
          const tdSt = document.createElement("td");
          tdSt.appendChild(makeInlineStatusSpan(row.tone, row.status));
          tr.appendChild(tdSt);
          frag.appendChild(tr);
        });
        agentTbody.replaceChildren(frag);
      }
      const searchEl = document.getElementById("slConvSearch");
      const filterSel = document.getElementById("slConvFilter");
      if (searchEl) searchEl.value = "";
      if (filterSel) filterSel.value = "all";
      renderConvCasesTable(SAMPLE_CONV_CASES, 2, 1, 1, "대화 품질 평가 케이스 (120문항 · 한국어 60 / 영어 60 · Sample)");
      renderDisputeListForCurrentMode();
    };

    SAMPLE_RENDERERS["context-selection-comparisons"] = () => {
      setBadge(document.getElementById("slAbHeaderBadge"), "tone-live", "A/B 컨텍스트 16회 평가 완료 (Sample)");
      const searchEl = document.getElementById("slAbSearch");
      const filterSel = document.getElementById("slAbFilter");
      if (searchEl) searchEl.value = "";
      if (filterSel) filterSel.value = "all";
      renderAbComparisonsTable(SAMPLE_AB_ROWS);
    };

    /* =====================================================================
       XSS-SAFE LIVE HYDRATORS (All 6 Panels: Zero fallback to Sample data)
       ===================================================================== */
    let lastLabsSummaryData = null;

    document.getElementById("slLabsFocusModeBtn")?.addEventListener("click", (ev) => {
      labToggleFocusMode(ev.currentTarget);
    });

    document.getElementById("slLabsCopyMdBtn")?.addEventListener("click", (ev) => {
      const cards = Array.from(document.querySelectorAll("#slLauncherGrid .sl-launcher-card[data-sl-nav]"));
      const lines = [
        `## FDAI 개발 전용 실험실 상태 요약 (${isLabLiveMode() ? "Live" : "Sample"})`,
        `- 격리 경계: lab-sandbox · 운영 변이 0건`,
        `- 요약 상태: ${document.getElementById("slLauncherCountBadge")?.textContent?.trim() || "미측정"}`,
        "",
        "| 실험 모듈 | 상태 | 핵심 지표 |",
        "| --- | --- | --- |",
        ...cards.map((card) => {
          const title = card.querySelector("strong")?.textContent?.trim() || "-";
          const st = card.querySelector(".sl-launcher-head .cs-status-inline, .sl-launcher-head .cs-badge")?.textContent?.trim() || "미측정";
          const met = card.querySelector(".sl-launcher-metric strong")?.textContent?.trim() || "미측정";
          return `| ${title} | ${st} | ${met} |`;
        })
      ];
      labCopyText(lines.join("\n"), ev.currentTarget, "실험실 마크다운 요약");
      labPushActivity("copy-markdown", `${cards.length}개 모듈 요약`, "labs");
    });

    document.getElementById("slLabsExportJsonlBtn")?.addEventListener("click", (ev) => {
      const nowIso = new Date().toISOString();
      const moduleRecords = Array.from(document.querySelectorAll("#slLauncherGrid .sl-launcher-card[data-sl-nav]")).map((card) => ({
        record_type: "lab_module_snapshot",
        captured_at: nowIso,
        mode: isLabLiveMode() ? "live" : "sample",
        isolation_scope: "lab-sandbox",
        side_effects: 0,
        module: card.getAttribute("data-sl-nav") || "",
        title: card.querySelector("strong")?.textContent?.trim() || "",
        status: card.querySelector(".sl-launcher-head .cs-status-inline, .sl-launcher-head .cs-badge")?.textContent?.trim() || "미측정",
        metric: card.querySelector(".sl-launcher-metric strong")?.textContent?.trim() || "미측정"
      }));
      labExportJsonl(moduleRecords, "labs-overview-snapshot", ev.currentTarget);
    });

    document.getElementById("slLabsBriefingBtn")?.addEventListener("click", () => {
      const statusTxt = document.getElementById("slLauncherCountBadge")?.textContent?.trim() || "미측정";
      const resCnt = document.getElementById("slIsoResCount")?.textContent?.trim() || "미측정";
      const batchCnt = document.getElementById("slIsoBatchCount")?.textContent?.trim() || "미측정";
      const ruleCnt = document.getElementById("slIsoRuleCount")?.textContent?.trim() || "미측정";
      const summary = `${statusTxt} · 관측 리소스 ${resCnt} · 전환 배치 ${batchCnt} · 등록 정책 규칙 ${ruleCnt} · lab-sandbox · 운영 변이 0건`;
      updateLabChatContext("실험실 개요", "전체 격리 실험실 브리핑", summary);
      labPushActivity("labs-briefing", statusTxt, "labs");
      if (typeof window.fdaiOpenChatWithPrompt === "function") {
        window.fdaiOpenChatWithPrompt(
          `[실험실 개요 · 운영 브리핑] 현재 격리 실험실 상태(${summary})를 요약하고 우선 확인해야 할 모듈과 권장 조치를 브리핑해 줘. (운영 변이 없음 · 읽기 전용)`,
          {
            autoSend: true,
            focusContext: {
              source_domain: "labs",
              source_panel: "labs",
              entity_id: "labs-overview",
              display_title: "전체 격리 실험실 브리핑",
              raw_reason: statusTxt
            }
          }
        );
      }
    });

    document.getElementById("slLabsChecklistBtn")?.addEventListener("click", (ev) => {
      const statusTxt = document.getElementById("slLauncherCountBadge")?.textContent?.trim() || "미측정";
      labAddChecklistItem(
        "[실험실 개요] 격리 검증 항목 점검",
        `${isLabLiveMode() ? "Live" : "Sample"} · ${statusTxt} · lab-sandbox 운영 변이 0건 확인`,
        ev.currentTarget,
        "labs"
      );
    });

    document.getElementById("slLabsCopySummaryJsonBtn")?.addEventListener("click", (ev) => {
      const modules = Array.from(document.querySelectorAll("#slLauncherGrid .sl-launcher-card[data-sl-nav]")).map((card) => ({
        module: card.getAttribute("data-sl-nav") || "",
        title: card.querySelector("strong")?.textContent?.trim() || "",
        status: card.querySelector(".sl-launcher-head .cs-status-inline, .sl-launcher-head .cs-badge")?.textContent?.trim() || "미측정",
        metric: card.querySelector(".sl-launcher-metric strong")?.textContent?.trim() || "미측정"
      }));
      const payload = {
        domain: "labs",
        mode: isLabLiveMode() ? "live" : "sample",
        captured_at: new Date().toISOString(),
        isolation_scope: "lab-sandbox",
        side_effects: 0,
        summary_status: document.getElementById("slLauncherCountBadge")?.textContent?.trim() || "미측정",
        modules,
        raw_summary: lastLabsSummaryData
      };
      labCopyJson(payload, ev.currentTarget, "전체 실험실 상태 요약 JSON을 복사했습니다.");
    });

    LAB_HYDRATORS["labs"] = (data) => {
      lastLabsSummaryData = data || null;
      const hintEl = document.getElementById("slSummaryEndpointHint");
      const verifiedIso = data.verified_at || data.recorded_at || data.updated_at || new Date().toISOString();
      if (hintEl) {
        setBadge(hintEl, "tone-live", `최근 검증 · ${labFormatTimestamp(verifiedIso)}`);
        const txtNode = document.createElement("span");
        labStampTzEl(txtNode, verifiedIso, "최근 검증 · ", "");
        const dot = document.createElement("span");
        dot.className = "cs-dot";
        hintEl.replaceChildren(dot, txtNode);
      }
      const resDisplayCnt = typeof data.cloud_resource_count === "number"
        ? data.cloud_resource_count
        : data.ontology_resource_count;
      if (typeof data.transition_batch_count === "number") {
        setPlainBadge(
          document.getElementById("slLauncherCountBadge"),
          "tone-live",
          `7개 모듈 · 배치 ${data.transition_batch_count} · 리소스 ${typeof resDisplayCnt === "number" ? resDisplayCnt : "미측정"}`
        );
      } else {
        setPlainBadge(document.getElementById("slLauncherCountBadge"), "tone-neutral", "7개 모듈 · Live 응답");
      }
      setPlainBadge(document.getElementById("slIsoSummaryBadge"), "tone-live", "운영 변이 0건");
      setTxt(
        "slIsoSummaryDesc",
        `온톨로지 리비전 ${data.ontology_revision ?? "-"} 실측 원장을 lab-sandbox 격리 경계에서 읽기 전용으로 검증합니다.`
      );
      setTxt("slIsoResCount", typeof resDisplayCnt === "number" ? `${resDisplayCnt.toLocaleString()}개` : "미측정");
      setTxt("slIsoBatchCount", typeof data.transition_batch_count === "number" ? `${data.transition_batch_count.toLocaleString()}건` : "미측정");
      setTxt("slIsoRuleCount", typeof data.rule_count === "number" ? `${data.rule_count}종` : "미측정");
      setTxt("slIsoSideEffects", "0건 (차단)");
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
            `실측 · ${info.metric_label || "지표"}: ${info.metric_value || "미측정"} (lab-sandbox 격리)`
          );
          card.setAttribute("data-ut-tone", info.badge_tone === "tone-live" ? "live" : (info.badge_tone === "tone-sre" ? "sre" : "neutral"));
        } else {
          setPlainBadge(badge, "tone-neutral", "미측정");
          if (sub) sub.textContent = defaultSub;
          if (kvStrong) kvStrong.textContent = "수집된 데이터 없음";
          card.setAttribute("data-ut-val", "미측정");
          card.setAttribute("data-ut-body", "수집된 모듈 실측 데이터가 없습니다 (미측정).");
          card.setAttribute("data-ut-tone", "neutral");
        }
      });
      renderSummaryRunsTable(
        Array.isArray(data.recent_runs) ? data.recent_runs : [],
        "수집된 격리 실험 실행 기록이 없습니다 (미측정)."
      );
    };

    LAB_HYDRATORS["aks-commerce"] = (data) => {
      const sid = data.service_id || activeAksService || "order-fulfillment";
      LIVE_NODE_DRAWER_INFO = {};
      stopChaosTimer("대기 (300초 상한)");
      chaosVerifiedScenario = null;
      syncChaosPanelMode(false);
      populateChaosScenarioOptions(false);
      if (step1) step1.disabled = true;
      if (step2) step2.disabled = true;
      if (step3) step3.disabled = true;
      setTxt("slChaosLog", "Live 모드에서는 lab-sandbox 읽기 전용 실측 관측만 수행합니다. 3단계 카오스 리허설 시뮬레이션은 Sample 모드에서 실행할 수 있습니다.");

      setTxt("slAksSub", data.scenario_summary || `실측 시나리오 (${sid}) · 수집된 요약 없음`);
      setBadge(
        document.getElementById("slAksOverallBadge"),
        data.overall_status_tone || "tone-live",
        data.overall_status_label || "실측 관측 중"
      );
      setTxt("slAksRollbackLabel", "실측 전환 · 배치");
      if (typeof data.transition_count === "number" && typeof data.transition_batch_count === "number") {
        setTxt(
          "slAksRollbackStat",
          `실측 전환 ${labFormatNumber(data.transition_count, 0)}건 · 배치 ${labFormatNumber(data.transition_batch_count, 0)}건 (격리 ${labFormatPercent(100, 0)})`
        );
      } else {
        setTxt("slAksRollbackStat", "미측정");
      }
      setPlainBadge(
        document.getElementById("slAksSignalBadge"),
        Array.isArray(data.signals) && data.signals.length > 0 ? "tone-live" : "tone-neutral",
        data.source === "postgres-direct" ? "로컬 DB 실측 원장" : (data.source || "실측 API")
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
          nodeEl.setAttribute("data-ut-body", cfg.metric || "실측 데이터 없음");
          nodeEl.setAttribute("data-ut-meta", `노드 키: ${key} · 시나리오: ${sid}`);
          nodeEl.setAttribute("data-ut-tone", tone === "tone-live" ? "live" : (tone === "tone-sre" ? "sre" : "neutral"));
          LIVE_NODE_DRAWER_INFO[key] = {
            title: cfg.title || key,
            badge: statusLabel,
            tone,
            meta: `로컬 실측 관측 · 격리 범위: lab-sandbox`,
            facts: Array.isArray(cfg.facts) ? cfg.facts : [["상태", statusLabel]],
            techFacts: [
              ["노드 키", key],
              ["서비스 시나리오", sid],
              ["데모 리비전", data.demo_repo_revision || "-"],
              ["원본 소스", data.source || "postgres-direct"]
            ],
            body: `실제 로컬 온톨로지 및 상태 전환 원장에서 조회된 '${cfg.title || key}' 계층 관측 요약입니다. 운영 구독과 완전히 격리되어 있습니다.`
          };
        } else {
          setBadge(nodeEl.querySelector("[data-node-badge]"), "tone-neutral", "미측정");
          const mEl = nodeEl.querySelector("[data-node-metric]");
          if (mEl) mEl.textContent = "미측정";
          nodeEl.setAttribute("data-ut-val", "미측정");
          nodeEl.setAttribute("data-ut-body", "수집된 노드 실측 데이터가 없습니다 (미측정).");
          nodeEl.setAttribute("data-ut-tone", "neutral");
        }
      });

      setTxt("slSlo1Title", "전환 회복률 SLO");
      setTxt("slSlo2Title", "전환 근거 완전성 SLO");
      if (data.slo && typeof data.slo === "object") {
        setPlainBadge(document.getElementById("slSlo1Badge"), data.slo.slo1_status_tone || "tone-neutral", data.slo.slo1_status_label || "미측정");
        const slo1Pct = Number.isFinite(data.slo.availability_pct) ? labFormatPercent(data.slo.availability_pct, 1) : "미측정";
        setSloDisplay("slSlo1Primary", "slSlo1Val", slo1Pct, data.slo.slo1_label || "데이터 없음 (미수집)");
        setPlainBadge(document.getElementById("slSlo2Badge"), data.slo.slo2_status_tone || "tone-neutral", data.slo.slo2_status_label || "미측정");
        const slo2Pct = Number.isFinite(data.slo.completeness_pct) ? labFormatPercent(data.slo.completeness_pct, 1) : "미측정";
        setSloDisplay("slSlo2Primary", "slSlo2Val", slo2Pct, data.slo.slo2_label || "데이터 없음 (미수집)");
        const gapEl = document.getElementById("slAksGapNote");
        if (gapEl) {
          const strong = document.createElement("strong");
          strong.textContent = "근거 공백 (Evidence Gap): ";
          gapEl.replaceChildren(
            strong,
            document.createTextNode(data.slo.unmeasured_gap || "수집된 근거 공백 정보 없음 (0 대체 금지)")
          );
        }
      } else {
        setPlainBadge(document.getElementById("slSlo1Badge"), "tone-neutral", "미측정");
        setSloDisplay("slSlo1Primary", "slSlo1Val", "미측정", "데이터 없음 (미수집)");
        setPlainBadge(document.getElementById("slSlo2Badge"), "tone-neutral", "미측정");
        setSloDisplay("slSlo2Primary", "slSlo2Val", "미측정", "데이터 없음 (미수집)");
      }
      setBadge(
        document.getElementById("slAksEffectBadge"),
        data.effect_badge_tone || "tone-neutral",
        data.effect_badge_label || "미측정"
      );
      setTxt("slAksActionName", data.action_name || "없음 (lab-sandbox 읽기 전용 관측)");
      setTxt("slAksEffectText", data.effect_text || "미측정");
      renderAksSignalsTable(Array.isArray(data.signals) ? data.signals : []);
      renderAksTransitionsTable(
        Array.isArray(data.recent_transitions) ? data.recent_transitions : [],
        "수집된 상태 전환 기록이 없습니다 (미측정)."
      );
      setTopoLiveRings(true);
    };

