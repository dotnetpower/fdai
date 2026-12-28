    /* ---------------- 6. CONFIGURATION-BASELINES ---------------- */
    const BASELINES = [];
    const BL_PAGE_SIZE = 15;
    const BL_FILTER_TEXT = {
      all: ["전체", "All"],
      sec: ["보안 기준 이탈", "Security violations"],
      sre: ["운영 기준 이탈", "Operations violations"],
      neutral: ["판정 보류", "Not judged"],
      live: ["기준 일치", "Compliant"],
    };
    const BL_VIEW_TEXT = {
      drift: ["점검 결과", "Check results"],
      baseline: ["규칙별 현황", "By rule"],
      review: ["운영 기준 검토", "Operations review"],
    };
    const BL_BADGE_TONE = { sec: "sre", sre: "neutral", live: "live", neutral: "neutral" };
    let blFilter = "all", selectedBlId = "";
    let baselineCoverageFromDb = null;
    let blUnreadReason = "";
    let blUpdatedAt = "";
    let blView = "drift";
    let blSort = null;
    let blPage = 1;
    let blQuery = "";
    let blGrouped = true;
    let blColumns = null;

    const blIsRead = () => hydratedPanels.has("configuration-baselines") && !blUnreadReason;
    const blRuleName = (b) => (b.rawRuleRef ? opsRuleText(b.rawRuleRef) : b.ruleLabel || b.humanTitle || b.id);
    const blToneText = (tone) => opsPair(BL_FILTER_TEXT[tone] || BL_FILTER_TEXT.neutral);
    const blSevRank = (b) => ({ critical: 0, high: 1, medium: 2, low: 3 }[String(b.filterFacts?.severity || "").toLowerCase()] ?? 4);
    const blPlaces = (n) => opsTx(`${n.toLocaleString()}곳`, `${n.toLocaleString()} ${n === 1 ? "place" : "places"}`);

    /** The list behind the current tab: one row per rule for the rule tab, else one per check. */
    function baselineViewRows() {
      const rows = BASELINES.filter((b) => matchesOpsQuery("configuration-baselines", b));
      return blView === "baseline" ? groupBaselinesByRule(rows) : rows;
    }

    /** Security problems first, then operations, then what could not be judged, then what is fine. */
    function baselineOrder(a, b) {
      const tone = { sec: 0, sre: 1, neutral: 2, live: 3 };
      return (tone[a.tone] ?? 4) - (tone[b.tone] ?? 4) || blSevRank(a) - blSevRank(b);
    }

    function baselineVisibleRows() {
      const bq = blQuery.trim().toLowerCase();
      const rows = baselineViewRows().filter((b) => (blFilter === "all" || b.tone === blFilter)
        && (!bq || `${b.id} ${b.humanTitle || ""} ${blRuleName(b)} ${b.ver || ""} ${b.label || ""} ${b.note || ""}`.toLowerCase().includes(bq)));
      if (blSort) return rows.sort((a, b) => compareBaselineRows(a, b, blSort));
      return rows.sort((a, b) => baselineOrder(a, b) || (b.isRuleGroup ? b.countNum - a.countNum : 0));
    }

    /** One entry per rule and result, with every resource it was seen on. */
    function baselineEntries(rows) {
      if (blView === "baseline" || !blGrouped) return rows.map((b) => ({ items: [b] }));
      const groups = new Map();
      rows.forEach((b) => {
        const key = `${b.tone}|${String(b.rawRuleRef || b.ruleLabel || b.id).toLowerCase()}`;
        if (!groups.has(key)) groups.set(key, { items: [] });
        groups.get(key).items.push(b);
      });
      const all = Array.from(groups.values());
      return blSort ? all : all.sort((x, y) => baselineOrder(x.items[0], y.items[0]) || y.items.length - x.items.length);
    }

    function syncBaselineCounts() {
      const ready = blIsRead();
      const viewRows = baselineViewRows();
      const counts = Object.fromEntries(Object.keys(BL_FILTER_TEXT).map((k) => [k, k === "all" ? viewRows.length : viewRows.filter((b) => b.tone === k).length]));
      opsPaintChips("data-bl-filter", blFilter, BL_FILTER_TEXT, ready ? counts : null);
      document.querySelectorAll("[data-bl-view]").forEach((tab) => {
        const on = tab.getAttribute("data-bl-view") === blView;
        tab.classList.toggle("is-active", on);
        tab.setAttribute("aria-selected", String(on));
      });
      const heading = document.getElementById("blViewHeading");
      if (heading) heading.textContent = opsPair(BL_VIEW_TEXT[blView] || BL_VIEW_TEXT.drift);
    }

    function blShowOnly(filter) {
      blView = "drift";
      blFilter = filter;
      blPage = 1;
      opsWriteUrl({ view: null, filter });
      renderBaselines();
      document.getElementById("blListCard")?.scrollIntoView({ block: "start", behavior: "smooth" });
      window.fdaiAnnounce?.(document.getElementById("blResultSummary")?.textContent || "");
    }

    function renderBaselineFigures() {
      const host = document.getElementById("blKpiChips");
      if (!host) return;
      const cov = baselineCoverageFromDb;
      const ready = blIsRead();
      const measured = ready && (BASELINES.length > 0 || Boolean(cov));
      const of = (tone) => BASELINES.filter((b) => b.tone === tone);
      const listed = of("sec").length + of("sre").length;
      // The list can be shorter than the evaluation, so its own totals are used where they exist.
      const passed = typeof cov?.compliant_count === "number" ? cov.compliant_count : of("live").length;
      const held = typeof cov?.abstained_count === "number" ? cov.abstained_count : of("neutral").length;
      const places = (rows) => new Set(rows.map((b) => b.rawResourceRef || b.resourceLeaf)).size;
      const total = typeof cov?.outcomes_total === "number" ? cov.outcomes_total : BASELINES.length;
      const figure = (label, value, note, filter, alert) => ({
        label,
        value: !ready && !blUnreadReason ? "…" : measured ? value : undefined,
        note: measured ? note : "",
        alert: measured && alert,
        onOpen: measured && value ? () => blShowOnly(filter) : undefined,
      });
      const where = (rows, what) => (rows.length ? opsTx(`리소스 ${places(rows).toLocaleString()}개 · ${what[0]}`, `${places(rows).toLocaleString()} resources · ${what[1]}`) : opsTx("찾은 것 없음", "None found"));
      host.replaceChildren(...window.FdaiParts.figures([
        figure(blToneText("sec"), of("sec").length, where(of("sec"), ["접근, 암호화, 권한", "access, encryption, permissions"]), "sec", of("sec").length > 0),
        figure(blToneText("sre"), of("sre").length, where(of("sre"), ["태그, 로그, 백업", "tags, logs, backup"]), "sre", false),
        figure(blToneText("neutral"), held, held ? opsTx("정보가 모자라 판정하지 못함", "Not enough information to judge") : opsTx("모두 판정함", "Everything was judged"), "neutral", false),
        figure(blToneText("live"), passed, opsTx(`점검 ${total.toLocaleString()}건 중`, `Of ${total.toLocaleString()} checks`), "live", false),
      ]).childNodes);
      const note = document.getElementById("blMetaCard");
      if (!note) return;
      const violated = Number(cov?.violated_count);
      note.textContent = !measured ? "" : [
        typeof cov?.evaluated_resources === "number" ? opsTx(`리소스 ${cov.evaluated_resources.toLocaleString()}개를 규칙 ${groupBaselinesByRule(BASELINES).length.toLocaleString()}개로 점검`, `${cov.evaluated_resources.toLocaleString()} resources checked against ${groupBaselinesByRule(BASELINES).length.toLocaleString()} rules`) : "",
        blUpdatedAt ? opsTx(`최근 확인 ${blUpdatedAt}`, `Last checked ${blUpdatedAt}`) : "",
        cov?.resources_truncated ? opsTx("리소스가 많아 일부만 점검함", "Only some resources were checked because there are many") : "",
        violated > listed ? opsTx(`이탈 ${violated.toLocaleString()}건 중 ${listed.toLocaleString()}건을 목록에 표시`, `${listed.toLocaleString()} of ${violated.toLocaleString()} violations are listed`) : "",
        opsTx("FDAI는 설정을 스스로 바꾸지 않음", "FDAI does not change settings by itself"),
      ].filter(Boolean).join(" · ");
    }

    /** "Copy the evaluation" text: the rule, the result and the reason. */
    function blCopyEvaluation(cur) {
      return domEl("button", {
        type: "button",
        className: "cs-btn",
        text: opsTx("평가 내용 복사", "Copy the evaluation"),
        attrs: { "data-no-float-open": "true", "data-action-surface": "copy" },
        on: {
          click: async (ev) => {
            const btn = ev.currentTarget;
            const text = [`# ${cur.humanTitle || cur.id} (${cur.label})`, `--- 적용 규칙 (${cur.ver || "baseline"})`, String(cur.before || ""), cur.isRuleGroup ? "+++ 리소스별 판정" : "+++ 평가 결과", String(cur.after || "")].join("\n");
            try {
              await navigator.clipboard.writeText(text);
              flashBtnFeedback(btn, "복사됨 ✓", 1600);
              showToast("설정 평가 내용을 클립보드에 복사했습니다.");
            } catch (_e) {
              window.__fdaiReportDiag?.("operations", _e);
              showToast("클립보드에 복사하지 못했습니다.");
            }
          },
        },
      });
    }

    /** Drawer of one check, or of one rule over all its resources. */
    function openBaselineItem(cur, trigger) {
      const view = opsBaselineView(cur);
      const line = (m) => ({
        name: opsPlaceName(m.resourceLeaf || m.id),
        icon: m.icon,
        sub: [m.rawResourceRef ? opsTx(hRes(m.rawResourceRef), opsEnOf(hRes(m.rawResourceRef))) : "", m.outcome === "violated" ? opsReasonText(m.reasonCode) : ""].filter(Boolean).join(" · "),
        onOpen: () => openBaselineItem(m, true),
      });
      const members = cur.isRuleGroup ? cur.members : BASELINES.filter((b) => b !== cur && b.outcome === "violated" && cur.outcome === "violated" && b.rawRuleRef === cur.rawRuleRef);
      const part = (title, outcome) => {
        const rows = members.filter((m) => m.outcome === outcome);
        return rows.length ? { title, count: opsTx(`${rows.length.toLocaleString()}개`, rows.length.toLocaleString()), list: rows.map(line) } : null;
      };
      const tools = opsDrawerTools({
        id: cur.id, title: cur.humanTitle || cur.id, version: cur.ver, verdict: cur.label, drift_count: cur.count,
        observed_at: cur.timeMs ? new Date(cur.timeMs).toISOString() : cur.time, note: cur.note, before: cur.before, after: cur.after,
      }, "설정 기준 요약 데이터", `[기준선 복구] ${cur.humanTitle || cur.id} (${cur.label} · ${cur.count})`, { panel: "configuration-baselines", entityId: cur.id });
      tools.node.prepend(blCopyEvaluation(cur));
      selectedBlId = cur.id;
      clearDeepLinkNotFound("configuration-baselines");
      return window.FdaiParts.drawer.open({
        ...view,
        id: cur.id,
        sections: [
          ...(cur.isRuleGroup
            ? [part(opsTx("지키지 않는 리소스", "Resources that violate it"), "violated"), part(opsTx("판정하지 못한 리소스", "Resources that could not be judged"), "abstained"), part(opsTx("지키는 리소스", "Compliant resources"), "compliant")]
            : [part(opsTx("같은 기준을 지키지 않는 다른 리소스", "Other resources that violate this rule"), "violated")]),
          tools,
        ].filter(Boolean),
        context: {
          source_domain: "operations", source_panel: "configuration-baselines", entity_kind: "baseline",
          observed_at: cur.timeMs ? new Date(cur.timeMs).toISOString() : "", raw_reason: cur.reasonCode || cur.rawRuleRef || "",
        },
        ask: opsTx(`[설정 기준선] ${view.title} (${view.badge.text}): 이 판정의 원인과 안전하게 고치는 방법을 알려 줘.`, `[Configuration baseline] ${view.title} (${view.badge.text}): explain the cause of this result and a safe way to fix it.`),
      }, trigger);
    }

    function openBaselineEntry(entry, trigger) {
      const first = entry.items[0];
      if (entry.items.length === 1) return openBaselineItem(first, trigger);
      const rule = groupBaselinesByRule(BASELINES).find((g) => g.members.includes(first));
      return openBaselineItem(rule || first, trigger);
    }

    function baselineRow(entry) {
      const b = entry.items[0];
      const n = entry.items.length;
      const names = entry.items.map((x) => opsPlaceName(x.resourceLeaf || x.id));
      const rest = n - 2;
      let sub = names[0];
      let count = b.outcome === "violated" ? blPlaces(1) : "-";
      if (b.isRuleGroup) {
        const of = (outcome) => b.members.filter((m) => m.outcome === outcome).length;
        const held = of("abstained");
        const judged = b.members.length - held;
        sub = [judged ? opsTx(`판정한 ${judged.toLocaleString()}개 중 ${of("compliant").toLocaleString()}개가 지킴`, `${of("compliant").toLocaleString()} of ${judged.toLocaleString()} judged resources comply`) : "", held ? opsTx(`판정 보류 ${held.toLocaleString()}개`, `${held.toLocaleString()} not judged`) : ""].filter(Boolean).join(" · ");
        count = b.countNum ? blPlaces(b.countNum) : "-";
      } else if (n > 1) {
        sub = `${names.slice(0, 2).join(", ")}${rest > 0 ? opsTx(` 외 ${rest.toLocaleString()}곳`, ` and ${rest.toLocaleString()} more`) : ""}`;
        count = b.outcome === "violated" ? blPlaces(n) : "-";
      }
      const newest = entry.items.reduce((x, y) => ((y.timeMs || 0) > (x.timeMs || 0) ? y : x));
      const label = (ko, en) => ({ attrs: { "data-label": opsTx(ko, en) } });
      const id = n > 1 ? `rule:${String(b.rawRuleRef || b.id).toLowerCase().replace(/^rule:/, "")}` : b.id;
      const row = domEl("tr", { attrs: { "data-bl-id": id } },
        domEl("td", { className: "ops-cell-main" },
          domEl("div", { className: "ops-cell-res" }, mkIcon(b.icon, "ops-ico-sm", "/azure-icons/key-vault.svg"),
            domEl("div", null, domEl("strong", null, opsHighlightNode(blRuleName(b), blQuery)), domEl("small", null, opsHighlightNode(sub, blQuery))))),
        domEl("td", { ...label("기준 버전", "Version"), text: b.ver === "미수집" ? opsTx("기록 없음", "Not recorded") : b.ver }),
        domEl("td", label("판정", "Result"), window.FdaiParts.badge(blToneText(b.tone), BL_BADGE_TONE[b.tone])),
        domEl("td", { ...label("이탈", "Violations"), text: count }),
        domEl("td", { ...label("확인 시각", "Checked"), className: "ops-cell-time", text: newest.time })
      );
      return window.FdaiParts.drawer.bindRow(row, (node) => openBaselineEntry(entry, node));
    }

    /** The version column stays out of the way until a version is recorded or the reader turns it on. */
    function attachBaselineColumns() {
      const table = document.getElementById("blTable");
      const host = document.getElementById("blColPickerHost");
      if (!blColumns && table && host && typeof window.fdaiAttachColumnPicker === "function") {
        try {
          const key = "fdai_colvis_ops-baselines";
          if (localStorage.getItem(key) === null && BASELINES.every((b) => b.ver === "미수집")) localStorage.setItem(key, "[1]");
        } catch (_e) {
          window.__fdaiReportDiag?.("operations", _e);
        }
        blColumns = window.fdaiAttachColumnPicker(table, "ops-baselines", host);
      }
      blColumns?.syncCols();
    }

    function renderBaselines() {
      if (!window.FdaiParts) {
        document.addEventListener("DOMContentLoaded", renderBaselines, { once: true });
        return;
      }
      const tbody = document.getElementById("blTableBody");
      const state = document.getElementById("blState");
      const wrap = document.getElementById("blTableWrap");
      const sum = document.getElementById("blResultSummary");
      const pager = document.getElementById("blTablePager");
      if (!tbody || !state || !wrap) return;
      syncBaselineCounts();
      renderBaselineFigures();
      const search = document.getElementById("blSearchClear");
      if (search) search.hidden = !blQuery;
      const reset = document.getElementById("blResetFiltersBtn");
      if (reset) reset.hidden = blFilter === "all" && !blQuery.trim();
      const groupBtn = document.getElementById("blGroupBtn");
      if (groupBtn) {
        groupBtn.setAttribute("aria-pressed", String(blGrouped));
        groupBtn.hidden = blView === "baseline";
        document.getElementById("blColPickerHost")?.classList.toggle("is-end", groupBtn.hidden);
      }
      const blank = (node) => {
        wrap.hidden = true;
        tbody.replaceChildren();
        pager?.replaceChildren();
        state.replaceChildren(node);
        if (sum) sum.textContent = "";
      };
      if (blUnreadReason) return blank(opsUnreadState("configuration-baselines", opsTx("점검 결과를 읽지 못했습니다", "The check results could not be read")));
      if (!blIsRead()) return blank(window.FdaiParts.loading(6, opsTx("점검 결과를 읽는 중", "Reading the check results")));
      const rows = baselineVisibleRows();
      if (!rows.length) {
        return blank(BASELINES.length
          ? window.FdaiParts.state("empty", { title: opsTx("조건에 맞는 항목이 없습니다", "Nothing matches") })
          : window.FdaiParts.state("empty", { title: opsTx("아직 점검한 결과가 없습니다", "Nothing has been checked yet"), text: opsTx("모든 설정이 기준에 맞는다는 뜻이 아닙니다. 리소스를 수집하고 점검이 끝나면 결과가 나옵니다.", "This does not mean that every setting is fine. Results appear after the resources are collected and checked.") }));
      }
      state.replaceChildren();
      wrap.hidden = false;
      const entries = baselineEntries(rows);
      blPage = Math.min(Math.max(1, blPage), Math.ceil(entries.length / BL_PAGE_SIZE));
      const start = (blPage - 1) * BL_PAGE_SIZE;
      if (sum) {
        const all = baselineViewRows().length;
        const n = rows.length.toLocaleString();
        const found = blView === "baseline"
          ? opsTx(`규칙 ${n}개 · 이탈이 있는 규칙 ${rows.filter((r) => r.countNum > 0).length.toLocaleString()}개`, `${n} rules · ${rows.filter((r) => r.countNum > 0).length.toLocaleString()} with violations`)
          : rows.length === all ? opsTx(`${n}건`, `${n} checks`) : opsTx(`${all.toLocaleString()}건 중 ${n}건`, `${n} of ${all.toLocaleString()} checks`);
        sum.textContent = [found, blView !== "baseline" && blGrouped && entries.length < rows.length ? opsTx(`${entries.length.toLocaleString()}가지`, `${entries.length.toLocaleString()} kinds`) : ""].filter(Boolean).join(" · ");
      }
      tbody.replaceChildren(...entries.slice(start, start + BL_PAGE_SIZE).map(baselineRow));
      attachBaselineColumns();
      pager?.replaceChildren(...(entries.length > BL_PAGE_SIZE ? [buildTablePager(entries.length, BL_PAGE_SIZE, blPage, (next) => { blPage = next; renderBaselines(); })] : []));
    }

    document.querySelectorAll("[data-bl-filter]").forEach((chip) => chip.addEventListener("click", () => {
      blFilter = chip.getAttribute("data-bl-filter") || "all";
      blPage = 1;
      opsWriteUrl({ filter: blFilter === "all" ? null : blFilter });
      renderBaselines();
      window.fdaiAnnounce?.(document.getElementById("blResultSummary")?.textContent || "");
    }));
    document.querySelectorAll("[data-bl-view]").forEach((tab) => tab.addEventListener("click", () => {
      blView = tab.getAttribute("data-bl-view") || "drift";
      blFilter = blView === "review" ? "sre" : "all";
      blPage = 1;
      renderBaselines();
    }));
    opsArrowTabs(document.getElementById("baselineModeTabs"));
    opsArrowTabs(document.getElementById("blFilterTabs"));
    opsArrowRows(document.getElementById("blTableBody"));
    // The table shows one page, so a column sort has to order the whole list before paging.
    document.getElementById("blTable")?.addEventListener("fdai:sort", (ev) => {
      ev.preventDefault();
      blSort = ev.detail;
      blPage = 1;
      renderBaselines();
    });
    const blSearch = document.getElementById("blSearchInput");
    const blSearchDebounced = opsDebounce(() => renderBaselines(), 180);
    const blClearSearch = () => {
      if (blSearch) blSearch.value = "";
      blQuery = "";
      blPage = 1;
      renderBaselines();
    };
    blSearch?.addEventListener("input", () => { blQuery = blSearch.value || ""; blPage = 1; blSearchDebounced(); });
    blSearch?.addEventListener("keydown", (ev) => { if (ev.key === "Escape") { ev.preventDefault(); blClearSearch(); } });
    document.getElementById("blSearchClear")?.addEventListener("click", blClearSearch);
    document.getElementById("blGroupBtn")?.addEventListener("click", () => { blGrouped = !blGrouped; blPage = 1; renderBaselines(); });
    document.getElementById("blResetFiltersBtn")?.addEventListener("click", () => {
      blFilter = "all";
      if (blView === "review") blView = "drift";
      opsWriteUrl({ filter: null, view: blView === "drift" ? null : blView, q: null });
      blClearSearch();
    });
    document.getElementById("blExportCsvBtn")?.addEventListener("click", (ev) => {
      const head = [opsTx("기준 규칙", "Rule"), opsTx("리소스", "Resource"), opsTx("판정", "Result"), opsTx("이유", "Reason"), opsTx("기준 버전", "Version"), opsTx("확인 시각", "Checked")];
      const rows = baselineVisibleRows().flatMap((b) => (b.isRuleGroup ? b.members : [b]));
      opsExportTableCsv(opsCsvTable(head, rows.map((b) => [blRuleName(b), opsPlaceName(b.resourceLeaf), blToneText(b.tone), b.outcome === "violated" ? opsReasonText(b.reasonCode) : "", b.ver === "미수집" ? "" : b.ver, b.time])), "fdai-configuration-baselines.csv");
      flashBtnFeedback(ev.currentTarget, "내보냄 ✓", 1800);
      showToast("조건에 맞는 점검 결과 전체를 CSV로 내보냈습니다.");
    });
    document.getElementById("blExportJsonlBtn")?.addEventListener("click", (ev) => opsExportJsonl(baselineVisibleRows(), "fdai-configuration-baselines.jsonl", ev.currentTarget));
