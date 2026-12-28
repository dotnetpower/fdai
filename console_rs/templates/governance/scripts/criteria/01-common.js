    // Shared by the screens about the criteria of automation: how judgments are made, which changes are
    // standard and what a change affects. Each screen registers itself with gcScreen() and draws from its
    // last answer. An answer that could not be read is never shown as an empty one.
    /* @include: shared/rule-text.js */
    const GC_PAGE = 12;
    const gcTx = (ko, en) => (isGovEnglishLocale() ? en : ko);
    /** One entry of a word table: [Korean, English]. */
    const gcT = (pair) => (pair ? gcTx(pair[0], pair[1]) : "");
    const gcHangul = (s) => /[가-힣]/.test(String(s || ""));
    /** English of a Korean text of the catalog, or "" when there is none. */
    const gcEnglish = (ko) => {
      const en = ko ? window.fdaiV1I18n?.t?.(String(ko)) || "" : "";
      return gcHangul(en) ? "" : en;
    };
    /** Words of a dotted key, for English without a catalog entry: "compute.container-app-job". */
    const gcKeyWords = (raw) => {
      const w = String(raw || "").trim().split(".").pop().replace(/[-_]+/g, " ").trim();
      return w ? w.charAt(0).toUpperCase() + w.slice(1) : "";
    };
    const gcNamed = (ko, raw) => gcTx(ko, gcEnglish(ko) || gcKeyWords(raw));
    const gcNum = (n) => Number(n || 0).toLocaleString(gcTx("ko-KR", "en-US"));
    const gcTimes = (n) => gcTx(`${gcNum(n)}회`, `${gcNum(n)} ${Number(n) === 1 ? "time" : "times"}`);
    /** 0.04 is "under 0.1%", because a rounded 0% would say that there were none. */
    const gcPct = (part, all) => {
      if (!all) return "";
      const p = (part / all) * 100;
      if (part > 0 && p < 0.1) return gcTx("0.1% 미만", "under 0.1%");
      if (part < all && p > 99.9) return gcTx("99.9% 이상", "over 99.9%");
      return `${Number(p.toFixed(1))}%`;
    };
    const gcWhen = (raw, opts) => (raw ? govFormatTimezone(raw, opts || {}) : "");
    const gcOff = (panelId) => Boolean(window.fdaiIsPanelDisabled?.(panelId));
    /** Links of a drawer or a card, without the screens that this edition does not have. */
    const gcLinks = (...items) => items.filter((l) => l && !gcOff(l.panel)).map(({ label, href }) => ({ label, href }));

    function gcEl(tag, attrs, ...kids) {
      const { on, ...rest } = attrs || {};
      const node = mkEl(tag, rest);
      Object.entries(on || {}).forEach(([name, run]) => node.addEventListener(name, run));
      node.append(...kids.flat().filter((k) => k != null && k !== false && k !== ""));
      return node;
    }
    const gcButton = (label, run, attrs) => gcEl("button", { type: "button", className: "cs-btn", "data-no-float-open": "true", "data-action-surface": "none", ...attrs, on: { click: (ev) => run(ev.currentTarget) } }, label);
    const gcCopyAttr = { "data-action-surface": "copy" };
    const gcFileAttr = { "data-action-surface": "download" };

    /** The menu with the rarely used functions of a list: gcMore([{ id, label, run, surface }]). */
    function gcMore(items) {
      return gcEl("details", { className: "gc-more" },
        gcEl("summary", { className: "cs-btn", "aria-label": gcTx("추가 작업", "More actions"), title: gcTx("내보내기, 체크리스트", "Export, checklist") }, "⋯"),
        gcEl("div", { className: "gc-more-pop" }, items.map((it) => gcButton(it.label, (btn) => {
          it.run(btn);
          btn.closest("details").open = false;
        }, { id: it.id, className: "gc-more-item", "data-action-surface": it.surface || "none" }))));
    }
    document.addEventListener("click", (ev) => {
      document.querySelectorAll("details.gc-more[open]").forEach((d) => { if (!d.contains(ev.target)) d.open = false; });
    });
    document.addEventListener("keydown", (ev) => {
      const open = ev.key === "Escape" && document.querySelector("details.gc-more[open]");
      if (open) { open.open = false; open.querySelector("summary").focus(); }
    });

    function gcSearch({ id, label, placeholder, value, onInput }) {
      const input = gcEl("input", { type: "search", id, className: "cs-input search-input", maxlength: "200", autocomplete: "off", spellcheck: "false", placeholder, "aria-label": label, on: { input: govDebounce(() => onInput(input.value), 180) } });
      input.value = value || "";
      const lens = mkSvgEl("svg", { class: "search-ico", viewBox: "0 0 16 16", fill: "none", stroke: "currentColor", "stroke-width": "1.6", "aria-hidden": "true" });
      lens.append(mkSvgEl("circle", { cx: "7", cy: "7", r: "4.8" }), mkSvgEl("path", { d: "M10.7 10.7L14 14" }));
      return gcEl("div", { className: "search-wrap" }, lens, input);
    }
    function gcSelect({ id, label, options, value, onChange }) {
      const sel = gcEl("select", { id, className: "cs-select", "aria-label": label, on: { change: () => onChange(sel.value) } }, options.map(([v, t]) => gcEl("option", { value: v }, t)));
      sel.value = value;
      return sel;
    }
    const gcCard = (title, { count, end, cls = "" } = {}, ...body) => gcEl("section", { className: `fp-card ${cls}`.trim(), "aria-label": title },
      gcEl("div", { className: "fp-card-head" }, gcEl("h3", null, title), count ? gcEl("span", { className: "fp-count", role: "status" }, count) : null, end ? gcEl("div", { className: "gc-head-end" }, end) : null),
      gcEl("div", { className: "fp-card-body" }, body));

    /** Table whose rows open a drawer. rows: [{ id, cells: [node or text], open(node) }]; the first cell is the name. */
    function gcTable({ id, label, columns, rows }) {
      return gcEl("div", { className: "gc-rows" }, gcEl("table", { className: "cs-table", id, "aria-label": label },
        gcEl("thead", null, gcEl("tr", null, columns.map((c) => gcEl("th", { scope: "col" }, c)))),
        gcEl("tbody", null, rows.map((r) => {
          const tr = gcEl("tr", { "data-gc-id": r.id }, r.cells.map((cell, i) => gcEl("td", { "data-label": columns[i], className: i ? "" : "gc-main" }, cell)));
          return r.open ? window.FdaiParts.drawer.bindRow(tr, r.open) : tr;
        }))));
    }
    const gcIcon = (type) => (/^(inventory|observability)\./.test(type || "") ? "/azure-icons/monitor.svg" : iconForResourceType(type || "resource"));
    /** Name of a row with its Azure icon and a second line. */
    function gcNameCell(name, sub, type) {
      const icon = type ? gcIcon(type) : "";
      return gcEl("div", { className: `gc-name${icon ? "" : " is-plain"}` }, icon ? gcEl("img", { src: icon, alt: "" }) : null, gcEl("div", null, gcEl("strong", null, name), sub ? gcEl("small", null, sub) : null));
    }
    function gcPager(total, page, onPage, size = GC_PAGE) {
      const host = gcEl("div");
      if (total > size) window.fdaiRenderTablePager?.(host, { total, page, pageSize: size, itemUnit: gcTx("건", ""), onPageChange: onPage });
      return host;
    }
    const gcSlice = (rows, page, size = GC_PAGE) => rows.slice((page - 1) * size, page * size);
    const gcPageIn = (page, total, size = GC_PAGE) => Math.min(Math.max(1, page), Math.max(1, Math.ceil(total / size)));

    /** Copy and checklist buttons at the end of a drawer. */
    const gcDrawerTools = (data, label, todo, meta) => ({
      title: gcTx("남기기", "Keep"),
      node: gcEl("div", { className: "fp-toolbar" },
        gcButton(gcTx("요약 데이터 복사", "Copy summary data"), (btn) => govCopyJsonSafe(data, label, btn), gcCopyAttr),
        gcButton(gcTx("체크리스트 추가", "Add to checklist"), (btn) => govAddChecklistItem(todo, meta, btn))),
    });

    /** Closes the drawer and then runs the rest. Closing steps back in the history, which would undo an address that is set at once. */
    function gcAfterClose(run) {
      const linked = Boolean(window.FdaiUrlState?.getParam?.("item", ""));
      const open = window.FdaiParts.drawer.isOpen();
      if (open) window.FdaiParts.drawer.close();
      if (!open || !linked) { run(); return; }
      let done = false;
      const go = () => { if (!done) { done = true; window.setTimeout(run, 10); } };
      window.addEventListener("popstate", go, { once: true });
      window.setTimeout(go, 300);
    }

    /* ---- names of what was judged ---- */
    /** Judged things that the Console has no other name for. */
    const GC_KINDS = {
      "observability.log-error-burst": ["오류 로그 급증", "Burst of error logs"],
      "inventory.arg-deep": ["리소스 전체 조사", "Full resource scan"],
      "inventory.arm-fast": ["리소스 변경 조사", "Resource change scan"],
      "workflow.logic-app": ["로직 앱", "Logic app"],
      "network.private-dns-zone-link": ["프라이빗 DNS 네트워크 연결", "Private DNS network link"],
    };
    const gcTypeName = (type, ko) => {
      const key = String(type || "").trim();
      if (!key || key === "unknown") return gcTx("종류 기록 없음", "Kind not recorded");
      if (GC_KINDS[key]) return gcT(GC_KINDS[key]);
      return gcNamed(ko && gcHangul(ko) ? ko : hResourceType(key), key);
    };
    const GC_SIGNALS = [
      ["signal.drift", ["짧은 시간에 반복된 변경", "Repeated changes in a short time"]],
      ["signal.cost", ["비용 이상", "Unusual cost"]],
      ["signal.resilience", ["낮은 복원력", "Low resilience"]],
      ["signal.capacity", ["용량 부족 예상", "Expected capacity shortage"]],
      ["signal.forecast", ["용량 부족 예상", "Expected capacity shortage"]],
      ["signal.detection", ["탐지 준비 부족", "Detection is not ready"]],
      ["signal.", ["평소와 다른 신호", "Unusual signal"]],
    ];
    /** The problem that a rule or a signal names, never its id. */
    function gcProblem(ruleId) {
      const id = String(ruleId || "").trim().toLowerCase();
      if (!id) return "";
      const signal = GC_SIGNALS.find(([start]) => id.startsWith(start));
      if (signal) return gcT(signal[1]);
      if (id.startsWith("azure-policy.")) {
        const ko = AZURE_POLICY_DEF_KO[id.slice(13)];
        return (ko && gcTx(opsUnmetPolicyKo(ko), gcEnglish(opsUnmetPolicyKo(ko)))) || gcTx("Azure Policy 기준 미충족", "Azure Policy is not met");
      }
      if (id.startsWith("defender.assessment.")) {
        const words = id.slice(20).replace(/-/g, " ");
        const ko = opsPostureTitleKo(words);
        return gcTx(ko || "Defender 권장 사항 미충족", gcEnglish(ko) || `${words.charAt(0).toUpperCase()}${words.slice(1)}`);
      }
      const ko = opsRuleNameKo(id);
      if (ko) return gcTx(opsUnmetPolicyKo(ko), gcEnglish(opsUnmetPolicyKo(ko)) || `${gcKeyWords(id)} not met`);
      return window.fdaiRuleTitle?.(id) || gcTx("운영 규칙 미준수", "Operating rule not met");
    }
    const GC_METRICS = {
      cpupercentage: ["CPU 사용률", "CPU usage"], memorypercentage: ["메모리 사용률", "Memory usage"], available_memory_bytes: ["남은 메모리", "Free memory"],
      clienterrors: ["클라이언트 오류", "Client errors"], servererrors: ["서버 오류", "Server errors"], serviceapilatency: ["서비스 응답 시간", "Service response time"],
    };
    const gcReading = (metric, value) => {
      const n = Number(value);
      if (/bytes$/i.test(metric)) return n >= 1e9 ? `${(n / 1e9).toFixed(1)} GB` : `${(n / 1e6).toFixed(1)} MB`;
      return /percent/i.test(metric) ? `${n}%` : /latency$/i.test(metric) ? `${n} ms` : String(n);
    };
    /** What the check saw. A code without words here is left out, because its rule already says what it is about. */
    function gcFound(reason) {
      const raw = String(reason || "").trim();
      if (!raw || raw === "reported_by_the_cloud_provider") return raw ? gcTx("Azure가 보고한 내용입니다", "Reported by Azure") : "";
      const ko = opsReasonKo(raw);
      if (ko) return gcTx(ko, gcEnglish(ko));
      if (/^[a-z0-9_:.]+$/i.test(raw)) return "";
      const now = raw.match(/^(\w+) is (-?[\d.]+), usually (-?[\d.]+)$/);
      const soon = raw.match(/^(\w+) reaches ([\d.]+)% in (\d+) hours?$/);
      const metric = GC_METRICS[(now || soon)?.[1].toLowerCase()];
      if (now) return `${metric ? gcT(metric) : now[1]} ${gcReading(now[1], now[2])}${gcTx(`, 평소 ${gcReading(now[1], now[3])}`, `, usually ${gcReading(now[1], now[3])}`)}`;
      if (soon) return gcTx(`${metric ? metric[0] : soon[1]} ${soon[3]}시간 안에 ${soon[2]}% 예상`, `${metric ? metric[1] : soon[1]} expected to reach ${soon[2]}% in ${soon[3]} h`);
      if (/^anomaly on \S+$/.test(raw)) return gcTx("로그 오류가 평소보다 급증함", "Far more error logs than usual");
      const changes = raw.match(/^(\d+) configuration changes within one hour$/);
      if (changes) return gcTx(`한 시간에 설정이 ${changes[1]}번 바뀜`, raw);
      const cost = raw.match(/^(.+) cost ([\d.,]+) (\w+), usually ([\d.,]+)$/);
      if (cost) return gcTx(`${cost[1]} 비용 ${cost[2]} ${cost[3]} (평소 ${cost[4]})`, raw);
      const score = raw.match(/^Resilience score (\d+) of 100$/);
      if (score) return gcTx(`복원력 점수 100점 중 ${score[1]}점`, raw);
      // Records from before the redaction name the resource by its whole reference.
      return /scope-[0-9a-f]+\//.test(raw) || gcHangul(raw) !== !isGovEnglishLocale() ? "" : raw;
    }

    /* ---- screens and their data ---- */
    const gcScreens = new Map();
    /** gcScreen({ id, url(), usable(body), draw(state), restore(), openLinked(id) }): state is { data, error, busy }. */
    function gcScreen(screen) {
      screen.state = { data: null, error: null, busy: false };
      screen.panel = () => document.querySelector(`.panel-view[data-panel-id="${screen.id}"]`);
      screen.host = () => screen.panel()?.querySelector("[data-gc-host]");
      gcScreens.set(screen.id, screen);
      return screen;
    }
    const gcPartsReady = () => (window.FdaiParts ? Promise.resolve() : new Promise((done) => document.addEventListener("DOMContentLoaded", done, { once: true })));
    function gcDraw(screen) {
      if (!window.FdaiParts || !screen.host()) return;
      if (screen.openLinked && !screen.linked) {
        screen.linked = true;
        window.FdaiParts.drawer.onLink(screen.id, screen.openLinked);
      }
      screen.draw(screen.state);
      screen.panel().setAttribute("aria-busy", String(screen.state.busy && !screen.state.data));
      if (activeGovernancePanelId() === screen.id) window.FdaiParts.drawer.syncLink();
    }
    async function gcRefresh(id, force, opts) {
      const screen = gcScreens.get(id);
      const st = screen.state;
      const quiet = Boolean(opts?.fromPulse);
      await gcPartsReady();
      if (!quiet) screen.restore?.();
      const url = screen.url();
      if (!force && st.data && st.url === url) {
        updateLiveStatusBadge(id, "measured", st.source);
        gcDraw(screen);
        return;
      }
      if (st.url !== url) st.data = null;
      st.url = url;
      st.busy = true;
      if (!quiet) gcDraw(screen);
      const res = await govFetchAbortable(`criteria:${id}`, url);
      if (res?.aborted || st.url !== url) return;
      st.busy = false;
      const body = res?.ok ? res.data : null;
      const data = body && screen.usable(body);
      if (data) {
        const sig = JSON.stringify(data);
        const same = quiet && st.data && st.sig === sig;
        Object.assign(st, { data, sig, error: null, source: body.source || "", at: Date.now() });
        panelStates.set(id, "measured");
        panelSources.set(id, st.source);
        panelLastFetchedAt.set(id, st.at);
        updateLiveStatusBadge(id, "measured", st.source);
        if (same) return;
      } else {
        // A failed refresh in the background keeps what is on the screen.
        if (quiet && st.data) return;
        st.error = Object.assign(new Error("unread"), { status: Number(res?.status) || 0 });
        panelStates.set(id, "not-measured");
        updateLiveStatusBadge(id, "not-measured", "");
      }
      gcDraw(screen);
    }
    /** Shown in place of the content while there is none: a skeleton, or why it could not be read. */
    function gcWaiting(screen, st, title) {
      if (st.data) return null;
      if (!st.error) return window.FdaiParts.loading(5);
      if ([401, 403].includes(st.error.status)) return window.FdaiParts.failure(st.error, () => gcRefresh(screen.id, true));
      return window.FdaiParts.state("unavailable", {
        title,
        text: gcTx("없다는 뜻이 아닙니다. 연결을 확인한 뒤 다시 시도하세요.", "This does not mean that there are none. Check the connection and try again."),
        onRetry: () => gcRefresh(screen.id, true),
      });
    }
    const gcRedraw = () => {
      const screen = gcScreens.get(activeGovernancePanelId());
      if (screen && (screen.state.data || screen.state.error)) gcDraw(screen);
    };
    ["fdai:locale-change", "fdai:timezone-change"].forEach((name) => window.addEventListener(name, gcRedraw));
    [window, document].forEach((target) => target.addEventListener("fdai:i18n-ready", gcRedraw));
    window.addEventListener("popstate", () => window.setTimeout(() => {
      const screen = gcScreens.get(activeGovernancePanelId());
      if (screen?.state.data) gcRefresh(screen.id, false);
    }, 0));
    window.fdaiCriteria = { has: (id) => gcScreens.has(id), refresh: gcRefresh };
