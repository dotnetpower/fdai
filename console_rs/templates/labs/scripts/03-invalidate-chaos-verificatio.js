    document.querySelectorAll("[data-aks-service]").forEach((btn) => {
      btn.addEventListener("click", () => {
        activeAksService = btn.getAttribute("data-aks-service") || "order-fulfillment";
        document.querySelectorAll("[data-aks-service]").forEach((b) => {
          const on = b === btn;
          b.classList.toggle("is-active", on);
          b.setAttribute("aria-pressed", String(on));
        });
        saveLabFilterState();
        if (getActivePanelId() === "aks-commerce") {
          setLabUrlParams({ service: activeAksService === "order-fulfillment" ? null : activeAksService });
        }
        if (typeof LIVE_EMPTY_RENDERERS["aks-commerce"] === "function") {
          LIVE_EMPTY_RENDERERS["aks-commerce"]("불러오는 중입니다.");
        }
        probePanelApi("aks-commerce", buildActiveLabQuery("aks-commerce"), { force: true });
      });
    });

    document.getElementById("slAksSignalCsvBtn")?.addEventListener("click", (ev) => {
      exportTableToCsv("slAksSignalTable", "aks-signals", ev.currentTarget);
    });
    document.getElementById("slAksTransCsvBtn")?.addEventListener("click", (ev) => {
      exportTableToCsv("slAksTransTable", "aks-transitions", ev.currentTarget);
    });
    document.getElementById("slAksTransJsonlBtn")?.addEventListener("click", (ev) => {
      const nodeRecords = Array.from(document.querySelectorAll("#slAksTopo [data-topo-node]")).map((el) => ({
        record_type: "aks_workload_node",
        service_scenario: activeAksService || "order-fulfillment",
        node: el.getAttribute("data-topo-node") || "",
        title: el.querySelector("strong")?.textContent?.trim() || "",
        status: el.querySelector("[data-node-badge]")?.textContent?.trim() || "미측정",
        metric: el.querySelector("[data-node-metric]")?.textContent?.trim() || "미측정"
      }));
      const transRecords = Object.values(activeAksTransitionsMap || {}).map((it) => Object.assign({ record_type: "aks_state_transition" }, it));
      labExportJsonl([...nodeRecords, ...transRecords], "aks-workloads", ev.currentTarget);
    });
    labAttachColumnPicker("slAksSignalTable", "slAksSignalColPickerBtn");
    labAttachColumnPicker("slAksTransTable", "slAksTransColPickerBtn");

    document.getElementById("slAksChecklistBtn")?.addEventListener("click", (ev) => {
      labAddChecklistItem(
        `[AKS 관측] ${activeAksService || "order-fulfillment"} 장애 대응 점검`,
        "실측 관측 결과와 대응 절차 확인",
        ev.currentTarget,
        "aks-commerce"
      );
    });

    let activeTwinPrMap = {};

    let activeTwinPrKey = null;

    // The link points at a pre-check that is not in the saved list.
    function twinIsMissing(d) {
      return /등록되지 않은|not_found/.test(String(d.verdict || ""));
    }

    function twinVerdictKo(d) {
      if (twinIsMissing(d)) return "찾을 수 없음";
      return String(d.verdict || d.tableVerdict || "미측정").replace(/\s*\([a-z_]+\)$/i, "");
    }

    /** No evaluation on record: neither a pass nor a violation. */
    function twinUnmeasured(d) {
      return d.verdictKey === "unmeasured" || /미수집|미측정|평가 기록 없음/.test(String(d.verdict || d.tableVerdict || "미측정"));
    }

    function twinModeLabel(d) {
      return H.mode(d.mode || d.tableMode || "shadow");
    }

    function twinIsShadow(d) {
      return String(d.mode || d.tableMode || "shadow").toLowerCase() === "shadow";
    }

    function twinSummaryText(d) {
      if (twinIsMissing(d)) return "이 점검 결과는 저장된 목록에 없습니다. 새 점검으로 바뀌었거나 링크가 오래되었을 수 있습니다.";
      if (twinUnmeasured(d)) return "이 항목은 아직 평가한 기록이 없습니다. 문제가 없다는 뜻이 아닙니다.";
      const effect = twinIsShadow(d)
        ? "관찰만 하는 규칙이라 운영 환경은 바꾸지 않았습니다."
        : "실제로 적용하는 규칙이라 이 결과가 배포에 반영됩니다.";
      return `저장된 점검 결과는 '${twinVerdictKo(d)}'입니다. ${effect}`;
    }

    function twinRecommendation(d) {
      if (twinIsMissing(d)) return "목록에서 다른 점검 결과를 고르세요.";
      const verdict = twinVerdictKo(d);
      if (/차단/.test(verdict)) return "위반한 규칙에 맞게 고친 뒤 다시 점검하세요.";
      if (twinUnmeasured(d)) return "이 규칙을 먼저 평가하세요. 그 전에는 통과로 보지 마세요.";
      if (/이상 없음|통과/.test(verdict)) return "이 점검에서는 찾은 항목이 없습니다. 지금 할 일은 없습니다.";
      return "찾은 항목을 확인하고 고칠지 결정하세요.";
    }


    function selectTwinPr(key, skipFetch, opts) {
      let resolvedKey = activeTwinPrMap[key] ? key : null;
      if (!resolvedKey && key) {
        const lower = String(key).toLowerCase();
        resolvedKey = Object.keys(activeTwinPrMap).find((k) => {
          const item = activeTwinPrMap[k];
          return k.toLowerCase() === lower || String(item?.reviewKey || "").toLowerCase() === lower;
        }) || null;
      }
      if (!resolvedKey) resolvedKey = Object.keys(activeTwinPrMap)[0] || null;
      const d = resolvedKey ? activeTwinPrMap[resolvedKey] : null;
      if (!d) {
        activeTwinPrKey = null;
        const reloadBtn = document.getElementById("slTwinReloadBtn");
        if (reloadBtn) reloadBtn.disabled = true;
        if (typeof LIVE_EMPTY_RENDERERS["assurance-twin"] === "function") {
          LIVE_EMPTY_RENDERERS["assurance-twin"]("저장된 점검 결과가 없습니다.");
        }
        return;
      }
      activeTwinPrKey = resolvedKey;
      const reloadBtn = document.getElementById("slTwinReloadBtn");
      if (reloadBtn) reloadBtn.disabled = reloadBtn.hasAttribute("aria-busy");
      let selectedTr = null;
      document.querySelectorAll("#slTwinPrTable tbody tr").forEach((tr) => {
        const on = tr.getAttribute("data-twin-pr") === resolvedKey;
        tr.classList.toggle("sl-row-selected", on);
        tr.classList.toggle("is-selected", on);
        tr.setAttribute("aria-selected", String(on));
        if (on) selectedTr = tr;
      });
      updateLabChatContext("변경 영향 시뮬레이션", d.displayRef || d.reviewKey || resolvedKey, d.verdict || "");
      if (!(opts && opts.skipUrl) && getActivePanelId() === "assurance-twin") {
        Sel.set(resolvedKey, { push: false });
      }
      if (opts && opts.focus && selectedTr) {
        Sel.focus(selectedTr);
      }
      if (!skipFetch && d.reviewKey) {
        probePanelApi("assurance-twin", `review=${encodeURIComponent(d.reviewKey)}`, { skipRebuild: true, skipDeepLink: true });
      }
    }

    let activeTwinVerdictFilter = "all";

    function filterTwinRows() {
      const q = (document.getElementById("slTwinSearch")?.value || "").trim().toLowerCase();
      const rows = Array.from(document.querySelectorAll("#slTwinPrTable tbody tr[data-twin-pr]"));
      const matched = [];
      rows.forEach((tr) => {
        delete tr.dataset.slCapped;
        const v = tr.getAttribute("data-twin-verdict") || "clear";
        const ok = (!q || `${tr.textContent || ""} ${tr.getAttribute("data-search-text") || ""}`.toLowerCase().includes(q))
          && (activeTwinVerdictFilter === "all" || v === activeTwinVerdictFilter);
        tr.hidden = !ok;
        if (ok) matched.push(tr);
      });
      const activeCnt = (q ? 1 : 0) + (activeTwinVerdictFilter !== "all" ? 1 : 0);
      updateActiveFilterChip("slTwinActiveFilterBtn", activeCnt);
      const shown = applyTableRowCap(
        matched,
        "twin",
        activeCnt > 0,
        "slTwinMoreBar",
        "slTwinMoreText",
        "slTwinMoreBtn",
        "건"
      );
      setTxt("slTwinListCount", rows.length ? `${rows.length}건 중 ${shown}건` : "");
      const empty = document.getElementById("slTwinEmpty");
      if (empty) empty.hidden = rows.length === 0 || matched.length > 0;
      saveLabFilterState();
    }
    document.getElementById("slTwinMoreBtn")?.addEventListener("click", () => {
      tableExpandedState.twin = !tableExpandedState.twin;
      filterTwinRows();
    });

    const debouncedFilterTwin = debounce(() => {
      tableExpandedState.twin = false;
      const q = (document.getElementById("slTwinSearch")?.value || "").trim();
      if (getActivePanelId() === "assurance-twin") setLabUrlParams({ q: q || null });
      filterTwinRows();
    }, 220);
    document.getElementById("slTwinSearch")?.addEventListener("input", debouncedFilterTwin);
    document.querySelectorAll("#slTwinFilterGroup [data-twin-filter]").forEach((chip) => {
      chip.addEventListener("click", () => {
        tableExpandedState.twin = false;
        activeTwinVerdictFilter = chip.getAttribute("data-twin-filter") || "all";
        document.querySelectorAll("#slTwinFilterGroup [data-twin-filter]").forEach((c) => {
          const on = c === chip;
          c.classList.toggle("is-active", on);
          c.setAttribute("aria-pressed", String(on));
        });
        if (getActivePanelId() === "assurance-twin") {
          setLabUrlParams({ verdict: activeTwinVerdictFilter === "all" ? null : activeTwinVerdictFilter });
        }
        filterTwinRows();
      });
    });
    const resetTwinFilters = () => {
      clearLabSearchParam();
      const s = document.getElementById("slTwinSearch");
      if (s) s.value = "";
      tableExpandedState.twin = false;
      activeTwinVerdictFilter = "all";
      document.querySelectorAll("#slTwinFilterGroup [data-twin-filter]").forEach((c) => {
        const on = c.getAttribute("data-twin-filter") === "all";
        c.classList.toggle("is-active", on);
        c.setAttribute("aria-pressed", String(on));
      });
      if (getActivePanelId() === "assurance-twin") setLabUrlParams({ verdict: null, q: null });
      filterTwinRows();
      toast("검색어와 필터를 지웠습니다.");
    };
    document.getElementById("slTwinResetBtn")?.addEventListener("click", resetTwinFilters);
    document.getElementById("slTwinActiveFilterBtn")?.addEventListener("click", resetTwinFilters);
    document.getElementById("slTwinCsvBtn")?.addEventListener("click", (ev) => {
      exportTableToCsv("slTwinPrTable", "assurance-twin", ev.currentTarget);
    });

    document.getElementById("slTwinPrTable")?.addEventListener("sl:table-sorted", filterTwinRows);

    /* --- Panel 4: Forecast Learning Calibration SVG + 84-cell 2D Keyboard Heatmap --- */
    const calSvg = document.getElementById("slCalSvg");
    const calReadout = document.getElementById("slCalReadout");
    let activeForecastItemId = null;

    function moveCalCrosshair(x, y) {
      const ch = document.getElementById("slCalCrosshair");
      const dot = document.getElementById("slCalCrosshairDot");
      if (!ch) return;
      if (x == null || Number.isNaN(Number(x))) {
        ch.setAttribute("visibility", "hidden");
        if (dot) dot.setAttribute("visibility", "hidden");
        return;
      }
      const clamped = Math.max(72, Math.min(548, Number(x)));
      ch.setAttribute("x1", String(clamped));
      ch.setAttribute("x2", String(clamped));
      ch.setAttribute("visibility", "visible");
      if (dot) {
        if (y != null && !Number.isNaN(Number(y))) {
          dot.setAttribute("cx", String(clamped));
          dot.setAttribute("cy", String(Math.max(20, Math.min(188, Number(y)))));
          dot.setAttribute("visibility", "visible");
        } else {
          dot.setAttribute("visibility", "hidden");
        }
      }
    }


    /** Opens one forecast item (a test, a time slot or a result) under its own name. */
    function openForecastDrawer(itemKey, detail, triggerEl, opts) {
      activeForecastItemId = itemKey;
      if (opts && opts.open === false) {
        updateLabChatContext("예측 모델 학습", detail.title, detail.summary);
        return;
      }
      openUpgradedDrawer({
        triggerEl,
        itemId: itemKey,
        skipUrl: !!(opts && opts.skipUrl),
        title: detail.title,
        badge: detail.badge || "",
        tone: detail.tone || "neutral",
        meta: detail.meta || "실험 · 저장된 기록",
        summary: detail.summary,
        primaryFacts: detail.rows,
        nextStep: detail.next,
        nextLinks: [{ label: "온톨로지", href: Sel.buildUrl("ontology", "") }],
        techFacts: [["항목 ID", detail.rawKey || itemKey]],
        href: Sel.buildUrl("live", ""),
        hrefLabel: "실시간 모니터링 보기"
      });
    }

    const FORECAST_TARGET_PCT = 80;

    /** Text of one benchmark group, shared by the curve point and the table row. */
    function forecastBinDetail(bin, label) {
      const total = Number(bin.total || 0);
      const base = { title: label, meta: "실험 · 준비된 시험의 결과", rawKey: bin.mechanism || "" };
      if (!(total > 0 && bin.pass_rate_pct != null)) {
        return {
          ...base,
          badge: "미측정",
          summary: "시험한 기록이 없어 통과율을 계산하지 않았습니다.",
          rows: [["시험 수", `${labFormatNumber(total, 0)}건`], ["통과율", "", "시험한 기록이 없습니다."]],
          next: "시험이 더 쌓인 뒤 다시 확인하세요."
        };
      }
      const rate = Number(bin.pass_rate_pct);
      const passed = Number(bin.passed || 0);
      const enough = rate >= FORECAST_TARGET_PCT;
      return {
        ...base,
        badge: enough ? "기준 이상" : "기준 미달",
        tone: enough ? "live" : "sre",
        summary: `이 진단 방식은 준비된 시험 ${labFormatNumber(total, 0)}건 중 ${labFormatNumber(passed, 0)}건을 통과했습니다. 미래를 예측해 맞힌 비율이 아닙니다.`,
        rows: [
          ["통과율", labFormatPercent(rate, 1)],
          ["통과하지 못한 시험", `${labFormatNumber(Math.max(0, total - passed), 0)}건`],
          ["기준", `${FORECAST_TARGET_PCT}% 이상 (이 화면에서 정한 값)`],
          ["예측이 맞은 비율", "", "예측과 실제 결과를 비교한 기록이 없습니다."]
        ],
        next: enough
          ? "지금 할 일은 없습니다."
          : "통과하지 못한 시험의 원인을 확인하기 전에는 이 방식의 판단을 그대로 믿지 마세요."
      };
    }

    function selectForecastCalPoint(circleEl, point, opts) {
      const p = circleEl && circleEl.fdaiCalPoint ? circleEl.fdaiCalPoint : point;
      if (!circleEl || !p) return;
      document.querySelectorAll("#slCalSeriesGroup circle").forEach((el) => {
        el.classList.remove("is-selected");
        el.setAttribute("aria-selected", "false");
      });
      circleEl.classList.add("is-selected");
      circleEl.setAttribute("aria-selected", "true");
      const cx = circleEl.getAttribute("cx");
      const cy = circleEl.getAttribute("cy");
      if (cx) moveCalCrosshair(cx, cy);
      const itemKey = `bin:${circleEl.getAttribute("data-cal-idx") || "0"}`;
      activeForecastItemId = itemKey;
      if (calReadout) calReadout.textContent = p.tip || "";
      openForecastDrawer(itemKey, p.detail || { title: p.utTitle || "진단 방식", summary: p.tip || "", rows: [], next: "" }, circleEl, opts);
      if (opts && opts.focus) Sel.focus(circleEl);
    }

    function renderCalSvgSeries(points, emptyText) {
      const grp = document.getElementById("slCalSeriesGroup");
      if (!grp) return;
      const frag = document.createDocumentFragment();
      if (!Array.isArray(points) || points.length === 0) {
        const guideRing = document.createElementNS(SVG_NS, "circle");
        guideRing.setAttribute("cx", "310");
        guideRing.setAttribute("cy", "104");
        guideRing.setAttribute("r", "16");
        guideRing.setAttribute("fill", "none");
        guideRing.setAttribute("stroke", "var(--cs-hairline)");
        guideRing.setAttribute("stroke-dasharray", "3 3");
        const txt = document.createElementNS(SVG_NS, "text");
        txt.setAttribute("x", "310");
        txt.setAttribute("y", "142");
        txt.setAttribute("text-anchor", "middle");
        txt.textContent = emptyText || "시험한 기록이 없습니다.";
        frag.append(guideRing, txt);
        moveCalCrosshair(null);
        grp.replaceChildren(frag);
        return;
      }

      const edgeLayer = document.createElementNS(SVG_NS, "g");
      edgeLayer.setAttribute("class", "sl-cal-edges");
      const nodeLayer = document.createElementNS(SVG_NS, "g");
      nodeLayer.setAttribute("class", "sl-cal-nodes");

      // Each point is a different diagnosis, so the points stand on their own stems and are not joined.
      points.forEach((p, idx) => {
        const stem = document.createElementNS(SVG_NS, "line");
        stem.setAttribute("x1", String(p.cx));
        stem.setAttribute("x2", String(p.cx));
        stem.setAttribute("y1", "188");
        stem.setAttribute("y2", String(p.cy));
        stem.setAttribute("stroke", p.fill || "var(--sig-live)");
        stem.setAttribute("stroke-width", "2");
        const no = document.createElementNS(SVG_NS, "text");
        no.setAttribute("x", String(p.cx));
        no.setAttribute("y", "208");
        no.setAttribute("text-anchor", "middle");
        no.textContent = String(idx + 1);
        edgeLayer.append(stem, no);
      });

      points.forEach((p, idx) => {
        const c = document.createElementNS(SVG_NS, "circle");
        c.fdaiCalPoint = p;
        c.setAttribute("cx", String(p.cx));
        c.setAttribute("cy", String(p.cy));
        c.setAttribute("r", "6");
        c.style.cursor = "pointer";
        c.setAttribute("data-cal-idx", String(idx));
        c.setAttribute("data-cal-raw", p.rawKey || `bin:${idx}`);
        if (p.unmeasured) {
          c.setAttribute("fill", "var(--cs-card)");
          c.setAttribute("stroke", "var(--cs-text-soft)");
          c.setAttribute("stroke-width", "1.8");
          c.setAttribute("stroke-dasharray", "2 2");
        } else {
          c.setAttribute("fill", p.fill || "var(--sig-live)");
          c.setAttribute("stroke", "var(--cs-card)");
          c.setAttribute("stroke-width", "1.6");
        }
        c.setAttribute("tabindex", "0");
        c.setAttribute("data-ut-title", p.utTitle || "진단 방식별 시험 통과율");
        c.setAttribute("data-ut-val", p.utVal || "미측정");
        c.setAttribute("data-ut-meta", p.utMeta || "");
        c.setAttribute("data-ut-tone", p.utTone || "neutral");
        c.setAttribute("data-cal-tip", p.tip || "");

        const showHover = () => {
          moveCalCrosshair(p.cx);
          if (calReadout) calReadout.textContent = p.tip || "";
        };
        c.addEventListener("mouseenter", showHover);
        c.addEventListener("click", () => selectForecastCalPoint(c, p));
        c.addEventListener("keydown", (ev) => {
          if (ev.key === "Enter" || ev.key === " ") {
            ev.preventDefault();
            selectForecastCalPoint(c, p);
          }
        });
        c.addEventListener("focus", () => {
          showHover();
          if (window.fdaiTip && typeof window.fdaiTip.show === "function") {
            const r = c.getBoundingClientRect();
            window.fdaiTip.show({
              title: p.utTitle || "진단 방식별 시험 통과율",
              val: p.utVal || "",
              body: p.tip || "",
              meta: p.utMeta || "",
              tone: p.utTone || "live"
            }, { x: r.left + r.width / 2, y: r.top });
          }
        });
        c.addEventListener("blur", () => {
          if (window.fdaiTip && typeof window.fdaiTip.hide === "function") window.fdaiTip.hide();
        });
        nodeLayer.appendChild(c);
      });
      frag.append(edgeLayer, nodeLayer);

      moveCalCrosshair(null);
      grp.replaceChildren(frag);
    }

    if (calSvg && calReadout) {
      let cachedCalRect = null;
      let cachedCalVbW = 580;
      let calRafId = 0;
      let pendingClientX = 0;
      const invalidateCalRect = () => { cachedCalRect = null; };
      window.addEventListener("resize", invalidateCalRect, { passive: true });
      calSvg.addEventListener("pointerenter", () => {
        cachedCalRect = calSvg.getBoundingClientRect();
        const vb = (calSvg.getAttribute("viewBox") || "0 0 580 248").trim().split(/[\s,]+/).map(Number);
        cachedCalVbW = vb[2] || 580;
      }, { passive: true });
      calSvg.addEventListener("pointermove", (e) => {
        pendingClientX = e.clientX;
        if (calRafId) return;
        calRafId = window.requestAnimationFrame(() => {
          calRafId = 0;
          const rect = cachedCalRect || (cachedCalRect = calSvg.getBoundingClientRect());
          if (!rect || rect.width < 10) return;
          const svgX = ((pendingClientX - rect.left) / rect.width) * cachedCalVbW;
          const pts = calSvg.querySelectorAll("#slCalSeriesGroup circle[data-cal-tip]");
          if (!pts.length) {
            moveCalCrosshair(null);
            return;
          }
          let nearest = pts[0];
          let minDx = Math.abs(parseFloat(pts[0].getAttribute("cx") || "0") - svgX);
          for (let i = 1; i < pts.length; i++) {
            const dx = Math.abs(parseFloat(pts[i].getAttribute("cx") || "0") - svgX);
            if (dx < minDx) { minDx = dx; nearest = pts[i]; }
          }
          moveCalCrosshair(nearest.getAttribute("cx"), nearest.getAttribute("cy"));
          calReadout.textContent = nearest.getAttribute("data-cal-tip") || "";
        });
      }, { passive: true });
      calSvg.addEventListener("pointerleave", () => {
        if (calRafId) {
          window.cancelAnimationFrame(calRafId);
          calRafId = 0;
        }
        const selected = calSvg.querySelector("#slCalSeriesGroup circle.is-selected");
        if (selected) moveCalCrosshair(selected.getAttribute("cx"), selected.getAttribute("cy"));
        else moveCalCrosshair(null);
      }, { passive: true });
    }

    const HM_DAYS = ["월", "화", "수", "목", "금", "토", "일"];
    const HM_HOURS = ["00h", "02h", "04h", "06h", "08h", "10h", "12h", "14h", "16h", "18h+", "+1h", "+2h"];
    const HM_CLASS = { 0: "hm-0", 1: "hm-1", 2: "hm-2", 3: "hm-3", 4: "hm-4", 5: "hm-fc", 6: "sl-hm-unmeasured" };
    const HM_TONE = { 0: "live", 1: "live", 2: "live", 3: "sre", 4: "sec", 5: "sre", 6: "neutral" };
    const hmGrid = document.getElementById("slForecastHeatmap");
    const hmOut = document.getElementById("slHmReadout");

    function buildEmptyLiveHeatmapMatrix() {
      return HM_DAYS.map(() => HM_HOURS.map((_, cIdx) => (
        cIdx >= 10
          ? { level: 5, total: null, incomplete: null }
          : { level: 6, total: 0, incomplete: 0 }
      )));
    }

    /** "월요일 02~04시" for a two-hour cell, "월요일 예측 구간 (+1h)" for a future one. */
    function heatmapSlotName(cell) {
      const day = HM_DAYS[Number(cell.getAttribute("data-hm-row") || "0")] || "";
      const hour = HM_HOURS[Number(cell.getAttribute("data-hm-col") || "0")] || "";
      const m = hour.match(/^(\d{2})h(\+?)$/);
      if (!m) return `${day}요일 예측 자리 (${hour})`;
      const end = m[2] ? 24 : Number(m[1]) + 2;
      return `${day}요일 ${m[1]}~${String(end).padStart(2, "0")}시`;
    }

    function heatmapCellDetail(cell) {
      const info = cell.fdaiHeatCell || {};
      const title = heatmapSlotName(cell);
      const meta = "실험 · 저장된 관측 기록 (KST)";
      if (info.level === 5) {
        return { title, meta, badge: "기록 없음", summary: "앞으로의 관측을 예측해 보여 줄 자리입니다. 예측하는 기능이 아직 없어 늘 비어 있습니다.", rows: [["예측 값", "", "예측 기능이 아직 없습니다."]], next: "지금 할 일은 없습니다." };
      }
      if (info.level === 6 || !info.total) {
        return { title, meta, badge: "기록 없음", summary: "고른 기간에 이 시간대의 관측 기록이 없습니다.", rows: [["관측 건수", "", "수집기가 이 시간에 기록하지 않았습니다."]], next: "이 시간대에 수집기가 실행됐는지 확인하세요." };
      }
      const total = Number(info.total || 0);
      const partial = Number(info.incomplete || 0);
      const full = Math.max(0, total - partial);
      return {
        title,
        meta,
        summary: partial > 0
          ? `관측 ${labFormatNumber(total, 0)}건 중 ${labFormatNumber(partial, 0)}건은 두 수집 시점의 상태만 비교했습니다. 그 사이에 무엇이 바뀌었는지는 알 수 없습니다.`
          : `관측 ${labFormatNumber(total, 0)}건을 모두 빠짐없이 확인했습니다.`,
        rows: [["관측 건수", `${labFormatNumber(total, 0)}건`], ["빠짐없이 확인", `${labFormatNumber(full, 0)}건`], ["수집 시점만 비교", `${labFormatNumber(partial, 0)}건`]],
        next: partial > 0 ? "세부 변화가 필요하면 활동 로그 수집이 켜져 있는지 확인하세요." : "지금 할 일은 없습니다."
      };
    }

    function activateHeatmapCell(cell, syncUrl, opts) {
      if (!hmGrid || !cell) return;
      hmGrid.querySelectorAll(".sl-hm-cell.is-selected").forEach((b) => {
        b.classList.remove("is-selected");
        b.setAttribute("aria-selected", "false");
        b.tabIndex = -1;
      });
      cell.classList.add("is-selected");
      cell.setAttribute("aria-selected", "true");
      cell.tabIndex = 0;
      const slotLabel = cell.getAttribute("data-hm-slot") || "";
      const cellVal = cell.getAttribute("data-hm-val") || "";
      const rIdx = cell.getAttribute("data-hm-row") || "0";
      const cIdx = cell.getAttribute("data-hm-col") || "0";
      if (hmOut) hmOut.textContent = `${slotLabel}: ${cellVal}`;
      if (syncUrl) {
        openForecastDrawer(`cell:${rIdx}-${cIdx}`, heatmapCellDetail(cell), cell, opts);
      }
    }

    if (hmGrid && !hmGrid.dataset.slDelegated) {
      hmGrid.dataset.slDelegated = "1";
      hmGrid.addEventListener("pointerover", (ev) => {
        const cell = ev.target instanceof Element ? ev.target.closest(".sl-hm-cell") : null;
        if (cell) activateHeatmapCell(cell, false);
      }, { passive: true });
      hmGrid.addEventListener("focusin", (ev) => {
        const cell = ev.target instanceof Element ? ev.target.closest(".sl-hm-cell") : null;
        if (cell) activateHeatmapCell(cell, false);
      });
      hmGrid.addEventListener("click", (ev) => {
        const cell = ev.target instanceof Element ? ev.target.closest(".sl-hm-cell") : null;
        if (cell) activateHeatmapCell(cell, true);
      });
      hmGrid.addEventListener("keydown", (ev) => {
        const cell = ev.target instanceof Element ? ev.target.closest(".sl-hm-cell") : null;
        if (!cell) return;
        const rIdx = Number(cell.getAttribute("data-hm-row") || "0");
        const cIdx = Number(cell.getAttribute("data-hm-col") || "0");
        if (ev.key === "Enter" || ev.key === " ") {
          ev.preventDefault();
          activateHeatmapCell(cell, true);
          return;
        }
        let nr = rIdx;
        let nc = cIdx;
        if (ev.key === "ArrowRight") nc = Math.min(HM_HOURS.length - 1, cIdx + 1);
        else if (ev.key === "ArrowLeft") nc = Math.max(0, cIdx - 1);
        else if (ev.key === "ArrowDown") nr = Math.min(HM_DAYS.length - 1, rIdx + 1);
        else if (ev.key === "ArrowUp") nr = Math.max(0, rIdx - 1);
        else if (ev.key === "Home") nc = 0;
        else if (ev.key === "End") nc = HM_HOURS.length - 1;
        else return;
        ev.preventDefault();
        const nextCell = hmGrid.querySelector(`.sl-hm-cell[data-hm-row="${nr}"][data-hm-col="${nc}"]`);
        if (nextCell) {
          activateHeatmapCell(nextCell, false);
          nextCell.focus();
        }
      });
    }

    function renderForecastHeatmapGrid(rowsMatrix) {
      if (!hmGrid) return;
      const matrix = Array.isArray(rowsMatrix) && rowsMatrix.length === 7
        ? rowsMatrix
        : buildEmptyLiveHeatmapMatrix();
      const frag = document.createDocumentFragment();
      const corner = document.createElement("span");
      corner.textContent = "KST";
      corner.title = "한국 표준시(KST) 기준 요일 × 2시간 구간";
      frag.appendChild(corner);
      HM_HOURS.forEach((hr) => {
        const s = document.createElement("span");
        s.textContent = hr;
        frag.appendChild(s);
      });
      let firstSelectedMsg = null;
      let hasFocusable = false;
      let firstCellRef = null;
      HM_DAYS.forEach((day, rIdx) => {
        const lbl = document.createElement("span");
        const strong = document.createElement("strong");
        strong.textContent = day;
        lbl.appendChild(strong);
        frag.appendChild(lbl);
        const rowCells = matrix[rIdx] || [];
        HM_HOURS.forEach((hr, cIdx) => {
          const rawCell = rowCells[cIdx];
          const isObj = typeof rawCell === "object" && rawCell !== null;
          const lvl = isObj ? Number(rawCell.level ?? 6) : Number(rawCell ?? 6);
          const cell = document.createElement("div");
          cell.setAttribute("role", "gridcell");
          cell.className = `sl-hm-cell ${HM_CLASS[lvl] || "sl-hm-unmeasured"}`;
          cell.tabIndex = -1;
          cell.setAttribute("aria-selected", "false");
          if (!firstCellRef) firstCellRef = cell;
          const slotLabel = `${day} ${hr}`;
          let cellBody = "기록 없음";
          let cellVal = "기록 없음";
          if (lvl === 5) {
            cellVal = "예측 자리";
            cellBody = "예측 기능이 아직 없습니다.";
          } else if (lvl !== 6 && isObj && rawCell.total) {
            cellVal = `${labFormatNumber(rawCell.total, 0)}건`;
            cellBody = rawCell.incomplete ? `이 중 ${labFormatNumber(rawCell.incomplete, 0)}건은 수집 시점만 비교` : "모두 빠짐없이 확인";
          }
          cell.fdaiHeatCell = { level: lvl, total: isObj ? rawCell.total : null, incomplete: isObj ? rawCell.incomplete : null };
          const msg = `${slotLabel}: ${cellVal}`;
          cell.setAttribute("aria-label", msg);
          cell.setAttribute("data-hm-label", msg);
          cell.setAttribute("data-hm-slot", slotLabel);
          cell.setAttribute("data-hm-val", cellVal);
          cell.setAttribute("data-hm-body", cellBody);
          cell.setAttribute("data-hm-row", String(rIdx));
          cell.setAttribute("data-hm-col", String(cIdx));
          cell.setAttribute("data-ut-title", slotLabel);
          cell.setAttribute("data-ut-val", cellVal);
          cell.setAttribute("data-ut-body", cellBody);
          cell.setAttribute("data-ut-meta", "방향키로 옮길 수 있습니다.");
          cell.setAttribute("data-ut-tone", HM_TONE[lvl] || "neutral");
          if (!firstSelectedMsg && lvl >= 1 && lvl <= 4) {
            cell.classList.add("is-selected");
            cell.setAttribute("aria-selected", "true");
            cell.tabIndex = 0;
            hasFocusable = true;
            firstSelectedMsg = msg;
          }
          frag.appendChild(cell);
        });
      });
      if (!hasFocusable && firstCellRef) {
        firstCellRef.tabIndex = 0;
      }
      hmGrid.replaceChildren(frag);
      if (hmOut) {
        hmOut.textContent = firstSelectedMsg
          ? firstSelectedMsg
          : "고른 기간에 관측 기록이 없습니다.";
      }
    }

    // The first three count rule evaluations, the others count observations, so each row names its own total.
    const FORECAST_OUTCOME_TEXT = {
      compliant: ["기준에 맞음", "평가한 리소스가 정책 기준과 맞았습니다.", "지금 할 일은 없습니다.", "평가"],
      violated: ["기준에서 벗어남", "평가한 리소스가 정책 기준과 달랐습니다.", "정책 규칙 화면에서 어떤 규칙과 리소스인지 확인하세요.", "평가"],
      abstained: ["판단 보류", "근거가 부족해 기준에 맞는지 판단하지 않았습니다.", "빠진 수집 항목을 채운 뒤 다시 평가하세요.", "평가"],
      benchmark_passed: ["진단 시험 통과", "준비된 시험에서 원인을 바르게 골랐습니다.", "지금 할 일은 없습니다.", "시험"],
      benchmark_failed: ["진단 시험 미통과", "준비된 시험에서 원인을 바르게 고르지 못했습니다.", "위 표에서 통과율이 낮은 진단 방식을 확인하세요.", "시험"],
      snapshot_interval_only: ["수집 시점만 비교", "두 수집 시점의 상태만 비교했습니다. 그 사이에 무엇이 바뀌었는지는 알 수 없습니다.", "세부 변화가 필요하면 활동 로그 수집이 켜져 있는지 확인하세요.", "관측"],
      initial_state_only: ["처음 상태만 기록", "처음 기록한 상태라 비교할 이전 상태가 없습니다.", "다음 수집 뒤에 다시 확인하세요.", "관측"]
    };

    function forecastOutcomeText(it, outKey) {
      const known = FORECAST_OUTCOME_TEXT[outKey.split(":")[0]];
      return { label: known?.[0] || it.label || outKey, summary: known?.[1] || it.note || "", next: known?.[2] || "해당 항목의 기록을 확인하세요.", of: known?.[3] || "" };
    }

    function forecastOutcomeDetail(it, outKey) {
      const text = forecastOutcomeText(it, outKey);
      const count = Number(it.count || 0);
      const pct = Number(it.pct || 0);
      return {
        title: text.label,
        rawKey: outKey,
        meta: "실험 · 저장된 평가와 관측",
        summary: text.summary,
        rows: [["건수", `${labFormatNumber(count, 0)}건`], [text.of ? `전체 ${text.of} 중 비율` : "비율", labFormatPercent(pct, 1)]],
        next: text.next
      };
    }

    function renderForecastOutcomes(items, emptyMsg) {
      const list = document.getElementById("slForecastOutcomeList");
      if (!list) return;
      if (!Array.isArray(items) || items.length === 0) {
        const note = document.createElement("div");
        note.className = "sl-unmeasured-note";
        note.textContent = emptyMsg || "저장된 결과가 없습니다.";
        list.replaceChildren(note);
        return;
      }
      const frag = document.createDocumentFragment();
      items.forEach((it, idx) => {
        const outKey = String(it.key || `out-${idx}`);
        const row = document.createElement("div");
        row.className = "sl-ratio-row is-interactive";
        row.tabIndex = 0;
        row.setAttribute("role", "button");
        row.setAttribute("data-outcome-key", outKey);
        const text = forecastOutcomeText(it, outKey);
        const strong = document.createElement("strong");
        strong.textContent = text.label;
        const track = document.createElement("div");
        track.className = "sl-ratio-track";
        const fill = document.createElement("div");
        const fillCls = it.tone === "sre" ? "is-sre" : (it.tone === "live" ? "" : "is-neutral");
        fill.className = `sl-ratio-fill ${fillCls}`.trim();
        const pctVal = Math.max(0, Math.min(100, Number(it.pct || 0)));
        fill.style.width = pctVal > 0 ? `${Math.max(2, pctVal)}%` : "0%";
        track.appendChild(fill);
        const meta = document.createElement("span");
        meta.className = "sl-num-cell";
        meta.textContent = text.of
          ? `${labFormatNumber(it.count ?? 0, 0)}건 · 전체 ${text.of}의 ${labFormatPercent(Number(it.pct || 0), 1)}`
          : `${labFormatNumber(it.count ?? 0, 0)}건`;
        const arrowWrap = document.createElement("span");
        arrowWrap.className = "sl-ratio-arrow";
        const chev = document.createElement("span");
        chev.setAttribute("aria-hidden", "true");
        chev.textContent = "›";
        arrowWrap.append(chev);
        row.append(strong, track, meta, arrowWrap);
        const pick = (opts) => {
          list.querySelectorAll(".sl-ratio-row.is-selected").forEach((r) => {
            r.classList.remove("is-selected");
          });
          row.classList.add("is-selected");
          openForecastDrawer(`out:${outKey}`, forecastOutcomeDetail(it, outKey), row, opts);
        };
        row.fdaiPick = pick;
        row.addEventListener("click", () => pick());
        bindRowKeyActivation(row, () => pick());
        frag.appendChild(row);
      });
      list.replaceChildren(frag);
    }

    /* --- Panel 5: Conversation Assurance --- */
    let activeConvId = null;
    const sessionDisputes = [];

    // The form lives in the page and is shown inside the drawer of the selected record.
    const disputeBox = document.getElementById("slDisputeBox");

    function renderDisputeListForCurrentMode() {
      const list = disputeBox?.querySelector("#slDisputeList");
      if (!list) return;
      const frag = document.createDocumentFragment();
      sessionDisputes.filter((entry) => entry.id === activeConvId).forEach((entry) => {
        const item = document.createElement("div");
        item.className = "sl-dispute-item";
        const reason = document.createElement("strong");
        reason.textContent = entry.reason;
        const body = document.createElement("span");
        body.setAttribute("data-i18n-skip", "");
        body.textContent = entry.text;
        item.append(reason, body);
        frag.appendChild(item);
      });
      list.replaceChildren(frag);
    }

    let convFailFirst = false;

    function setConvFailFirstMode(enabled, opts) {
      convFailFirst = Boolean(enabled);
      const btn = document.getElementById("slConvFailFirstBtn");
      if (btn) {
        btn.classList.toggle("is-active", convFailFirst);
        btn.setAttribute("aria-pressed", String(convFailFirst));
      }
      if (!(opts && opts.skipUrl) && getActivePanelId() === "conversation-assurance") {
        setLabUrlParams({ sort: convFailFirst ? "fail-first" : null });
      }
      if (!(opts && opts.skipFilter)) filterConv();
    }

    function applyConvFailFirstOrder() {
      const tbody = document.querySelector("#slConvTable tbody");
      if (!tbody) return;
      const rows = Array.from(tbody.querySelectorAll("tr[data-conv-id]"));
      if (rows.length < 2) return;
      rows.forEach((r, idx) => {
        if (!r.dataset.slOrigIdx) r.dataset.slOrigIdx = String(idx);
      });
      const rank = (v) => (v === "fail" ? 0 : ((v === "review" || v === "abstain") ? 1 : 2));
      rows.sort((a, b) => {
        if (convFailFirst) {
          const d = rank(a.getAttribute("data-conv-verdict") || "") - rank(b.getAttribute("data-conv-verdict") || "");
          if (d !== 0) return d;
        }
        return Number(a.dataset.slOrigIdx || 0) - Number(b.dataset.slOrigIdx || 0);
      });
      const frag = document.createDocumentFragment();
      rows.forEach((r) => frag.appendChild(r));
      tbody.replaceChildren(frag);
    }


    function filterConv() {
      const q = (document.getElementById("slConvSearch")?.value || "").trim().toLowerCase();
      const v = document.getElementById("slConvFilter")?.value || "all";
      if (convFailFirst) applyConvFailFirstOrder();
      const rows = Array.from(document.querySelectorAll("#slConvTable tbody tr[data-conv-id]"));
      const matched = [];
      rows.forEach((tr) => {
        delete tr.dataset.slCapped;
        const rowVerdict = tr.getAttribute("data-conv-verdict") || "";
        const verdictMatch = v === "all"
          || rowVerdict === v
          || ((v === "review" || v === "abstain") && (rowVerdict === "review" || rowVerdict === "abstain"));
        const ok = (!q || (tr.textContent || "").toLowerCase().includes(q)) && verdictMatch;
        tr.hidden = !ok;
        const titleCell = tr.children[0];
        if (titleCell) labHighlightText(titleCell, ok ? q : "");
        if (ok) matched.push(tr);
      });
      const activeCnt = (q ? 1 : 0) + (v !== "all" ? 1 : 0);
      updateActiveFilterChip("slConvActiveFilterBtn", activeCnt);
      const shown = applyTableRowCap(
        matched,
        "conv",
        activeCnt > 0,
        "slConvMoreBar",
        "slConvMoreText",
        "slConvMoreBtn",
        "건"
      );
      setTxt("slConvCount", rows.length ? `${rows.length}건 중 ${shown}건` : "");
      const empty = document.getElementById("slConvEmpty");
      if (empty) empty.hidden = rows.length === 0 || matched.length > 0;
      saveLabFilterState();
    }
    document.getElementById("slConvTable")?.addEventListener("sl:table-sorted", filterConv);
    document.getElementById("slConvMoreBtn")?.addEventListener("click", () => {
      tableExpandedState.conv = !tableExpandedState.conv;
      filterConv();
    });
    const debouncedFilterConv = debounce(() => {
      tableExpandedState.conv = false;
      const q = (document.getElementById("slConvSearch")?.value || "").trim();
      if (getActivePanelId() === "conversation-assurance") setLabUrlParams({ q: q || null });
      filterConv();
    }, 220);
    document.getElementById("slConvSearch")?.addEventListener("input", debouncedFilterConv);
    document.getElementById("slConvFilter")?.addEventListener("change", () => {
      tableExpandedState.conv = false;
      const v = document.getElementById("slConvFilter")?.value || "all";
      if (getActivePanelId() === "conversation-assurance") setLabUrlParams({ verdict: v === "all" ? null : v });
      filterConv();
    });
    const resetConvFilters = () => {
      clearLabSearchParam();
      const s = document.getElementById("slConvSearch"), f = document.getElementById("slConvFilter");
      if (s) s.value = "";
      if (f) f.value = "all";
      tableExpandedState.conv = false;
      if (getActivePanelId() === "conversation-assurance") setLabUrlParams({ verdict: null, q: null });
      filterConv();
      toast("검색어와 필터를 지웠습니다.");
    };
    document.getElementById("slConvFailFirstBtn")?.addEventListener("click", () => {
      setConvFailFirstMode(!convFailFirst);
      if (!convFailFirst) applyConvFailFirstOrder();
      toast(convFailFirst ? "실패한 기록을 먼저 보여 줍니다." : "원래 순서로 되돌렸습니다.");
    });
    document.getElementById("slConvResetBtn")?.addEventListener("click", resetConvFilters);
    document.getElementById("slConvActiveFilterBtn")?.addEventListener("click", resetConvFilters);
    document.getElementById("slConvCsvBtn")?.addEventListener("click", (ev) => {
      exportTableToCsv("slConvTable", "conversation-assurance", ev.currentTarget);
    });
    document.getElementById("slConvChecklistBtn")?.addEventListener("click", (ev) => {
      const cases = Object.values(activeConvCasesMap || {});
      const failed = cases.filter((c) => c.verdictKey === "fail");
      const open = cases.filter((c) => c.verdictKey === "review" || c.verdictKey === "abstain");
      const detail = failed.length > 0
        ? `실패한 기록 ${failed.length}건 확인 (${failed.slice(0, 2).map((c) => c.displayLabel || c.id).join(", ")})`
        : `평가하지 않은 기록 ${open.length}건 확인`;
      labAddChecklistItem("[대화 품질] 답변 기록 점검", detail, ev.currentTarget, "conversation-assurance");
    });
    document.getElementById("slConvPrintBtn")?.addEventListener("click", () => {
      labPrintView();
    });
    labAttachColumnPicker("slConvTable", "slConvColPickerBtn");

    let activeConvCasesMap = {};

    function renderReadableConvProse(container, rawText) {
      if (!container) return;
      const text = String(rawText || "").trim();
      if (!text) {
        const p = document.createElement("p");
        p.textContent = "저장된 내용이 없습니다.";
        container.replaceChildren(p);
        return;
      }
      const frag = document.createDocumentFragment();
      const blocks = text.split(/\n{2,}/).map((b) => b.trim()).filter(Boolean);
      const appendRichLine = (parent, lineStr) => {
        const m = lineStr.match(/^([^:\n]{2,28}:)\s+(.+)$/);
        if (m) {
          const st = document.createElement("strong");
          st.textContent = m[1];
          const bodySpan = document.createElement("span");
          if (window.fdaiCodeHighlight && typeof window.fdaiCodeHighlight.renderInlineMarkdown === "function") {
            window.fdaiCodeHighlight.renderInlineMarkdown(bodySpan, ` ${m[2]}`);
          } else {
            bodySpan.textContent = ` ${m[2]}`;
          }
          parent.append(st, bodySpan);
        } else if (window.fdaiCodeHighlight && typeof window.fdaiCodeHighlight.renderInlineMarkdown === "function") {
          window.fdaiCodeHighlight.renderInlineMarkdown(parent, lineStr);
        } else {
          parent.textContent = lineStr;
        }
      };
      blocks.forEach((block) => {
        const lines = block.split(/\n/).map((l) => l.trim()).filter(Boolean);
        const isList = lines.length > 1 && lines.every((l) => /^([-•*]|\d+\.)\s+/.test(l));
        if (isList) {
          const ul = document.createElement("ul");
          ul.className = "sl-prose-list";
          lines.forEach((l) => {
            const li = document.createElement("li");
            appendRichLine(li, l.replace(/^([-•*]|\d+\.)\s+/, ""));
            ul.appendChild(li);
          });
          frag.appendChild(ul);
          return;
        }
        const joined = lines.join(" ");
        if (joined.length > 140) {
          const sentences = joined.split(/(?<=[.!?])\s+/).filter(Boolean);
          for (let i = 0; i < sentences.length; i += 2) {
            const p = document.createElement("p");
            appendRichLine(p, sentences.slice(i, i + 2).join(" "));
            frag.appendChild(p);
          }
        } else {
          const p = document.createElement("p");
          appendRichLine(p, joined);
          frag.appendChild(p);
        }
      });
      container.replaceChildren(frag);
    }

    function clearConvDetail() {
      activeConvId = null;
    }

    function selectConvRow(tr, opts) {
      document.querySelectorAll("#slConvTable tbody tr").forEach((r) => {
        const on = r === tr;
        r.classList.toggle("sl-row-selected", on);
        r.classList.toggle("is-selected", on);
        r.setAttribute("aria-selected", String(on));
      });
      const cid = tr.getAttribute("data-conv-id");
      if (!cid || !activeConvCasesMap[cid]) return;
      activeConvId = cid;
      const d = activeConvCasesMap[cid];
      updateLabChatContext("대화 품질 점검", d.displayLabel || cid, `${d.badge || ""} · ${d.meta || ""}`);
      if (!(opts && opts.skipUrl) && getActivePanelId() === "conversation-assurance") {
        Sel.set(cid, { push: false });
      }
      syncDisputeCharCount();
      if (opts && opts.focus) Sel.focus(tr);
    }

    const disputeInp = document.getElementById("slDisputeDetail");
    const disputeSubmitBtn = document.getElementById("slDisputeSubmitBtn");
    const disputeHintEl = document.getElementById("slDisputeValidationHint");
    let disputeSubmitLocked = false;

    function syncDisputeCharCount() {
      const raw = disputeInp?.value || "";
      const trimmed = raw.trim();
      setTxt("slDisputeCharCount", `${raw.length} / 1000자`);
      let valid = true;
      let msg = "남길 수 있습니다.";
      if (!activeConvId) {
        valid = false;
        msg = "먼저 표에서 기록을 고르세요.";
      } else if (trimmed.length < 2) {
        valid = false;
        msg = "두 글자 이상 적으면 남길 수 있습니다.";
      } else if (raw.length > 1000) {
        valid = false;
        msg = "1,000자까지 적을 수 있습니다.";
      }
      if (disputeHintEl) {
        disputeHintEl.textContent = msg;
        disputeHintEl.classList.toggle("is-err", !valid && raw.length > 0);
      }
      if (disputeSubmitBtn) disputeSubmitBtn.disabled = !valid || disputeSubmitLocked;
    }
    disputeInp?.addEventListener("input", syncDisputeCharCount);

    document.getElementById("slDisputeForm")?.addEventListener("submit", (ev) => {
      ev.preventDefault();
      if (disputeSubmitLocked) return;
      if (!activeConvId) {
        syncDisputeCharCount();
        toast("먼저 표에서 기록을 고르세요.");
        return;
      }
      const reasonSel = document.getElementById("slDisputeReason");
      const text = (disputeInp?.value || "").trim();
      if (text.length < 2) { syncDisputeCharCount(); toast("두 글자 이상 적어 주세요."); return; }
      if (text.length > 1000) { syncDisputeCharCount(); toast("1,000자까지 적을 수 있습니다."); return; }
      disputeSubmitLocked = true;
      if (disputeSubmitBtn) {
        disputeSubmitBtn.disabled = true;
        disputeSubmitBtn.setAttribute("aria-busy", "true");
      }
      const reasonLabel = reasonSel?.options?.[reasonSel.selectedIndex]?.text || "근거가 빠짐";
      sessionDisputes.unshift({ id: activeConvId, reason: reasonLabel, text });
      renderDisputeListForCurrentMode();
      if (disputeInp) disputeInp.value = "";
      flashButtonMicroFeedback(disputeSubmitBtn, "남겼습니다 ✓", 1200);
      window.setTimeout(() => {
        disputeSubmitLocked = false;
        disputeSubmitBtn?.removeAttribute("aria-busy");
        syncDisputeCharCount();
      }, 1250);
      toast("의견을 이 브라우저 창에만 남겼습니다. 서버에는 저장하지 않았습니다.");
    });

