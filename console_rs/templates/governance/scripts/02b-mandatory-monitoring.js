    /* ---------------- MANDATORY MONITORING DEFINITIONS (Rules > 필수 관제) ---------------- */
    // Separate from the detection-rule table and from the "필수 잠금" severity lock: this view has its
    // own data, count and URL parameter (`control`), and never touches rule totals or paging.
    // It uses the summary, filter bar, table and right drawer of the other rules tabs.
    window.__govMandatoryMonitoring = (() => {
      const mm = window.fdaiMandatoryMonitoring;
      const { el, tr, pick } = mm;
      const $ = (id) => document.getElementById(id);
      const CATALOG_URL = "/api/v1/governance/mandatory-controls";
      const TIERS = ["core", "extended"];
      const SECTIONS = ["activity_log", "periodic_query", "extended"];
      const PRIORITIES = ["high", "medium"];
      const STATES = [
        "active", "active_with_caveats", "warming_up", "needs_policy_configuration",
        "degraded_telemetry_silence", "disabled_by_policy", "unobserved",
      ];
      const BAR_CLASS = { live: "is-compliant", sre: "is-pending", sec: "is-violated", neutral: "is-inactive" };
      const TONE_PILL = { sre: "is-pending", sec: "is-alert", neutral: "is-muted" };
      // Official MITRE ATT&CK names. An id that is not listed is shown on its own.
      const MITRE_NAMES = {
        "T1041": "Exfiltration Over C2 Channel", "T1048": "Exfiltration Over Alternative Protocol",
        "T1053": "Scheduled Task/Job", "T1059": "Command and Scripting Interpreter", "T1070": "Indicator Removal",
        "T1071": "Application Layer Protocol", "T1078": "Valid Accounts", "T1078.004": "Cloud Accounts",
        "T1098": "Account Manipulation", "T1098.001": "Additional Cloud Credentials", "T1098.003": "Additional Cloud Roles",
        "T1110": "Brute Force", "T1190": "Exploit Public-Facing Application", "T1199": "Trusted Relationship",
        "T1484.002": "Trust Modification", "T1485": "Data Destruction", "T1490": "Inhibit System Recovery",
        "T1496": "Resource Hijacking", "T1505.003": "Web Shell", "T1530": "Data from Cloud Storage",
        "T1537": "Transfer Data to Cloud Account", "T1550.001": "Application Access Token",
        "T1552": "Unsecured Credentials", "T1552.001": "Credentials In Files", "T1552.007": "Container API",
        "T1556": "Modify Authentication Process", "T1556.006": "Multi-Factor Authentication", "T1562": "Impair Defenses",
        "T1562.001": "Disable or Modify Tools", "T1562.004": "Disable or Modify System Firewall",
        "T1562.007": "Disable or Modify Cloud Firewall", "T1562.008": "Disable or Modify Cloud Logs",
        "T1578": "Modify Cloud Compute Infrastructure", "T1578.002": "Create Cloud Instance",
        "T1609": "Container Administration Command",
      };
      const NO_FILTERS = { tier: "all", section: "all", state: "all", priority: "all", query: "" };
      const rows = new Map();
      let filters = { ...NO_FILTERS };
      let catalog = null;
      let catalogFailed = false;
      let readiness = null;
      let openId = "";
      let collapsed = false;
      let loading = null;

      function urlControl() {
        const raw = (new URLSearchParams(location.search || "").get("control") || "").trim().toLowerCase();
        return /^[a-z0-9.-]{1,64}$/.test(raw) ? raw : "";
      }
      function syncUrl() {
        if (!window.FdaiUrlState || activeGovernancePanelId() !== "rules" || applyingGovernanceUrlState) return;
        applyingGovernanceUrlState = true;
        try {
          window.FdaiUrlState.set({ control: openId || null });
        } finally {
          applyingGovernanceUrlState = false;
        }
      }

      function liveControl(id) {
        return readiness?.live ? (readiness.data.controls || []).find((c) => c.control_id === id) || null : null;
      }
      /** One of STATES for a live answer, otherwise "" (never guess a state). */
      function stateOf(id) {
        if (!readiness?.live) return "";
        const live = liveControl(id);
        return STATES.includes(live?.operational_state) ? live.operational_state : "unobserved";
      }
      function stateLabel(id) {
        if (!readiness) return ["neutral", tr("상태 확인 중", "Checking state")];
        const state = stateOf(id);
        return state ? mm.stateMeta(state) : ["neutral", tr("실시간 상태 알 수 없음", "Live state unknown")];
      }
      function sectionLabel(key) {
        if (key === "activity_log") return tr("활동 로그", "Activity log");
        if (key === "periodic_query") return tr("주기 실행·쿼리", "Scheduled queries");
        if (key === "extended") return tr("ID·네트워크·비용·Defender", "Identity, network, cost, Defender");
        return String(key || "-");
      }
      function priorityLabel(p) {
        return p === "high" ? tr("높음", "High") : p === "medium" ? tr("보통", "Medium") : String(p || "-");
      }
      function rolloutLabel(mode) {
        if (mode === "shadow") return tr("관찰 전용", "Observe only");
        if (mode === "active") return tr("정식 적용", "Active");
        return String(mode || "-");
      }
      /** What a state means for the operator, in one sentence. */
      function stateText(state) {
        switch (state) {
          case "active":
            return tr("필요한 로그와 설정이 모두 준비되어 정상적으로 지켜보고 있습니다.", "The logs and settings it needs are in place, so it is watching normally.");
          case "active_with_caveats":
            return tr("정상적으로 지켜보고 있습니다. 다만 아래 설정에 따라 살펴보는 범위나 정확도가 달라질 수 있습니다.", "It is watching. The settings below can change its coverage or accuracy.");
          case "warming_up":
            return tr("평소와 비교할 자료를 모으고 있습니다. 자료가 충분히 모일 때까지는 일부 이상 징후를 찾지 못할 수 있습니다.", "It is collecting the data it compares against. Some detections are limited until then.");
          case "needs_policy_configuration":
            return tr("정책에 필요한 값이 아직 비어 있습니다. 아래 값을 채워 주시면 제대로 동작합니다.", "A value it needs is missing from the policy. Fill in the value below to make it work properly.");
          case "degraded_telemetry_silence":
            return tr("필요한 로그가 들어오지 않고 있어, 지금은 이런 일이 생겨도 놓칠 수 있습니다.", "The logs it needs are not arriving, so this event can be missed right now.");
          case "disabled_by_policy":
            return tr("정책에서 꺼 두어 지금은 지켜보지 않고 있습니다.", "It is turned off in the policy, so nothing is watched.");
          default:
            return tr("아직 들어온 자료가 없어 잘 동작하는지 확인하지 못했습니다.", "No data has been collected yet, so it is not known whether it works.");
        }
      }
      function stateFilterLabel(key) {
        return key === "not_working" ? tr("동작하지 않는 항목", "Not working") : mm.stateMeta(key)[1];
      }

      /* ---- Filters ---- */
      function matches(c) {
        const { tier, section, state, priority, query } = filters;
        if (tier !== "all" && c.tier !== tier) return false;
        if (section !== "all" && c.section !== section) return false;
        if (priority !== "all" && c.priority !== priority) return false;
        if (readiness?.live && state !== "all") {
          const current = stateOf(c.id);
          if (state === "not_working" ? !mm.isStopped(current) : current !== state) return false;
        }
        if (!query) return true;
        const hay = [c.id, c.title_ko, c.title_en, ...c.azure_operations, ...c.data_sources, ...c.mitre_techniques, ...c.existing_det_refs];
        return hay.join(" ").toLowerCase().includes(query.toLowerCase());
      }
      function setFilters(patch) {
        filters = { ...filters, ...patch };
        render();
      }
      const toggleFilter = (key, value) => setFilters({ [key]: filters[key] === value ? "all" : value });
      function resetFilters() {
        filters = { ...NO_FILTERS };
      }
      function countBy(test) {
        return catalog ? catalog.controls.filter(test).length : 0;
      }
      /** Live states that occur now, in a fixed order, with their counts. */
      function stateCounts() {
        if (!readiness?.live || !catalog) return [];
        return STATES.map((key) => [key, countBy((c) => stateOf(c.id) === key)]).filter(([, count]) => count);
      }

      function renderFilterBar() {
        const fill = (id, name, key, options) => {
          const select = $(id);
          const labels = [["all", tr(`${name}: 전체`, `${name}: All`)], ...options];
          const signature = JSON.stringify(labels);
          if (select.dataset.mmOptions !== signature) {
            select.dataset.mmOptions = signature;
            select.replaceChildren(...labels.map(([value, text]) => el("option", { value, text })));
          }
          select.setAttribute("aria-label", tr(`${name} 필터`, `${name} filter`));
          select.value = filters[key];
        };
        fill("govMandatoryTierFilter", tr("구분", "Tier"), "tier", TIERS.map((k) => [k, mm.tierLabel(k)]));
        fill("govMandatorySectionFilter", tr("감시 영역", "Area"), "section", SECTIONS.map((k) => [k, sectionLabel(k)]));
        fill("govMandatoryPriorityFilter", tr("우선순위", "Priority"), "priority", PRIORITIES.map((k) => [k, priorityLabel(k)]));
        fill("govMandatoryStateFilter", tr("운영 상태", "State"), "state", ["not_working", ...STATES].map((k) => [k, stateFilterLabel(k)]));
        $("govMandatoryStateFilter").hidden = !readiness?.live;
        const search = $("govMandatorySearch");
        search.placeholder = tr("ID, 이름, 작업, MITRE, DET 검색", "Search ID, title, operation, MITRE, DET");
        search.setAttribute("aria-label", search.placeholder);
        if (search.value.trim() !== filters.query) search.value = filters.query;
        $("govMandatorySummaryText").replaceChildren(...(catalog
          ? [["전체", "All", catalog.total], ["기본", "Core", catalog.tiers.core], ["확장", "Extended", catalog.tiers.extended]]
            .flatMap(([ko, en, count], i) => [i ? " · " : "", `${tr(ko, en)} `, el("strong", { text: count })])
          : []));
      }

      function renderActiveFilters() {
        const host = $("govMandatoryActiveFilters");
        const clear = (patch) => () => {
          setFilters(patch);
          $("govMandatorySearch").focus({ preventScroll: true });
        };
        const chips = [
          ["tier", tr("구분", "Tier"), mm.tierLabel],
          ["section", tr("감시 영역", "Area"), sectionLabel],
          ["state", tr("운영 상태", "State"), stateFilterLabel],
          ["priority", tr("우선순위", "Priority"), priorityLabel],
        ].filter(([key]) => filters[key] !== "all" && (key !== "state" || readiness?.live))
          .map(([key, name, label]) => [`${name}: ${label(filters[key])}`, { [key]: "all" }]);
        if (filters.query) chips.push([tr(`검색: ${filters.query}`, `Search: ${filters.query}`), { query: "" }]);
        host.hidden = !chips.length;
        host.replaceChildren(...(chips.length ? [
          el("span", { cls: "cell-muted", text: tr("적용 필터:", "Filters:") }),
          ...chips.map(([text, patch]) => el("button", {
            type: "button", cls: "cs-filter-pill", "data-action-surface": "none", text: `${text} ×`,
            title: tr("클릭하여 필터 해제", "Click to remove this filter"), on: { click: clear(patch) },
          })),
          el("button", {
            type: "button", cls: "cs-btn cs-btn-sm mm-clear",
            "data-action-surface": "none", text: tr("전체 초기화", "Clear all"), on: { click: clear(NO_FILTERS) },
          }),
        ] : []));
      }

      /* ---- Summary ---- */
      function bar(key, value, label, count, cls) {
        const active = filters[key] === value;
        const fill = el("span", { cls: `cs-bar-fill ${cls}` });
        fill.style.width = `${((count / Math.max(1, catalog.total)) * 100).toFixed(1)}%`;
        return el(
          "button",
          {
            type: "button", cls: `cs-bar-btn${active ? " is-active" : ""}`, "aria-pressed": String(active),
            "data-mm-bar": `${key}:${value}`, "data-action-surface": "none", on: { click: () => toggleFilter(key, value) },
          },
          el("span", { cls: "cs-bar-label", title: label, text: label }),
          el("span", { cls: "cs-bar-track" }, fill),
          el("span", { cls: "cs-bar-num", text: count })
        );
      }
      const bars = (key, values, label) => values.map((v) => bar(key, v, label(v), countBy((c) => c[key] === v), "is-compliant"));
      function column(title, ...body) {
        return el("div", { cls: "gov-vsum-col" }, el("div", { cls: "gov-vsum-col-title", text: title }), ...body);
      }
      const summaryText = (text) => el("div", { cls: "gov-vsum-kv-list mm-muted", text });
      function stateColumn() {
        return column(
          tr("1. 운영 상태 분포 (클릭 필터)", "1. By State (Click)"),
          readiness
            ? el("div", { cls: "cs-bar-list" }, stateCounts().map(([key, count]) => {
              const [tone, label] = mm.stateMeta(key);
              return bar("state", key, label, count, BAR_CLASS[tone] || BAR_CLASS.neutral);
            }))
            : summaryText(tr("상태 확인 중", "Checking state"))
        );
      }
      function causeColumn() {
        const title = tr("3. 먼저 확인할 원인", "3. Causes to Fix First");
        if (!readiness) return column(title, summaryText(tr("상태 확인 중", "Checking state")));
        const causes = readiness.data.console_summary.causes || [];
        if (!causes.length) return column(title, summaryText(tr("지금 확인할 원인이 없습니다.", "Nothing is stopping a control.")));
        return column(title, el("div", { cls: "gov-vsum-kv-list" }, causes.slice(0, 5).map((cause) => {
          const count = (cause.controls || []).length;
          return el("div", { cls: "gov-vsum-kv" }, el("span", { text: pick(cause, "title") }), el("strong", { text: tr(`통제 ${count}건`, `${count} controls`) }));
        })));
      }
      function renderSummary() {
        const host = $("govMandatoryVisualSummary");
        host.hidden = !catalog;
        if (!catalog) return;
        const focused = host.contains(document.activeElement) ? document.activeElement.dataset.mmBar : "";
        const withState = !readiness || readiness.live;
        const states = stateCounts();
        const totalOf = (test) => states.reduce((sum, [key, count]) => sum + (test(key) ? count : 0), 0);
        const working = totalOf(mm.isWorking);
        const setup = totalOf(mm.needsSetup);
        const stopped = totalOf(mm.isStopped);
        const tierBars = bars("tier", TIERS, mm.tierLabel);
        const sectionBars = bars("section", SECTIONS, sectionLabel);
        const toggle = el("button", {
          type: "button", cls: "cs-btn cs-btn-sm", "data-mm-bar": "toggle", "data-action-surface": "none", "aria-expanded": String(!collapsed),
          text: collapsed ? tr("요약 펼치기 ▾", "Expand Summary ▾") : tr("요약 접기 ▴", "Collapse Summary ▴"),
          on: {
            click: () => {
              collapsed = !collapsed;
              renderSummary();
            },
          },
        });
        host.setAttribute("aria-label", tr("필수 관제 분포 요약", "Mandatory monitoring summary"));
        host.setAttribute("data-collapsed", String(collapsed));
        host.replaceChildren(
          el(
            "div",
            { cls: "gov-visual-summary-head" },
            el(
              "div",
              { cls: "gov-visual-summary-meta" },
              el("strong", { text: tr("필수 관제 분포 요약", "Mandatory Monitoring Summary") }),
              el("span", { text: tr(`정의 ${catalog.total}건`, `${catalog.total} definitions`) }),
              readiness?.live ? el("span", { text: tr(`동작 ${working}건`, `Working ${working}`) }) : null,
              readiness?.live && setup ? el("span", { text: tr(`설정 필요 ${setup}건`, `Needs setup ${setup}`) }) : null,
              readiness?.live && stopped ? el("span", { cls: "mm-stopped", text: tr(`동작하지 않음 ${stopped}건`, `Not working ${stopped}`) }) : null
            ),
            toggle
          ),
          el("div", { cls: "gov-visual-summary-grid" }, withState
            ? [
              stateColumn(),
              column(tr("2. 구분 · 감시 영역 (클릭 필터)", "2. By Tier and Area (Click)"), el("div", { cls: "cs-bar-list" }, tierBars, sectionBars)),
              causeColumn(),
            ]
            : [
              column(tr("1. 구분 (클릭 필터)", "1. By Tier (Click)"), el("div", { cls: "cs-bar-list" }, tierBars)),
              column(tr("2. 감시 영역 (클릭 필터)", "2. By Area (Click)"), el("div", { cls: "cs-bar-list" }, sectionBars)),
              column(tr("3. 우선순위 (클릭 필터)", "3. By Priority (Click)"), el("div", { cls: "cs-bar-list" }, bars("priority", PRIORITIES, priorityLabel))),
            ])
        );
        if (focused) host.querySelector(`[data-mm-bar="${focused}"]`)?.focus({ preventScroll: true });
      }

      /* ---- Table ---- */
      function select(id) {
        openId = id;
        syncUrl();
        renderSelection();
      }
      /** Rows are kept between renders so the drawer can return focus to the row that opened it. */
      function rowFor(c) {
        let row = rows.get(c.id);
        if (!row) {
          row = el(
            "tr",
            {
              cls: "gov-rule-row", id: `mandatory-row-${c.id}`, "data-mm-control": c.id, "data-fdai-nav-row": "1", tabindex: "0",
              on: {
                click: () => select(c.id),
                keydown: (ev) => {
                  if (ev.key !== "Enter" && ev.key !== " ") return;
                  ev.preventDefault();
                  row.click();
                },
              },
            },
            el("td", null, el("span", { cls: "gov-rule-title", text: pick(c, "title") }), el("span", { cls: "gov-rule-id", text: mm.shortId(c.id) })),
            el("td", { cls: "cell-muted", text: mm.tierLabel(c.tier) }),
            el("td", { cls: "cell-muted", text: sectionLabel(c.section) }),
            el("td", null, mkStatusInline(c.priority === "high" ? "sre" : "neutral", priorityLabel(c.priority))),
            el("td", { "data-mm-state": true }),
            el("td", { cls: "cell-muted", text: rolloutLabel(c.rollout_mode) }),
            el("td", { cls: "cell-mono", text: c.existing_det_refs.join(", ") || "-" })
          );
          rows.set(c.id, row);
        }
        row.querySelector("[data-mm-state]").replaceChildren(mkStatusInline(...stateLabel(c.id)));
        return row;
      }
      function messageRow(content) {
        return el("tr", null, el("td", { colspan: "7", cls: "mm-empty" }, content));
      }
      function renderTable() {
        const heads = {
          title: tr("통제 이름 · ID", "Control · ID"), tier: tr("구분", "Tier"), section: tr("감시 영역", "Area"),
          priority: tr("우선순위", "Priority"), state: tr("운영 상태", "State"), mode: tr("모드", "Mode"),
          det: tr("관련 탐지(DET)", "Detections (DET)"),
        };
        const table = $("tbl-mandatory-controls");
        table.setAttribute("aria-label", tr("필수 관제 정의 목록", "Mandatory monitoring definitions"));
        table.querySelectorAll("[data-mm-col]").forEach((th) => { th.textContent = heads[th.dataset.mmCol]; });
        const body = $("govMandatoryTbody");
        const count = $("govMandatoryCount");
        count.hidden = !catalog;
        if (!catalog) {
          body.replaceChildren(messageRow(catalogFailed
            ? mm.notice(tr("정의를 불러오지 못했습니다", "Could not load the definitions"), mm.unavailableText(""), () => load(true))
            : tr("정의를 불러오는 중", "Loading definitions")));
          return;
        }
        const shown = catalog.controls.filter(matches);
        count.textContent = tr(`정의 ${shown.length}건 표시`, `${shown.length} shown`);
        const next = shown.length ? shown.map(rowFor) : [messageRow(tr("조건에 맞는 항목이 없습니다.", "No definition matches."))];
        // Moving a row drops its focus, so the list is only touched when it really changes.
        if (next.length !== body.children.length || next.some((row, i) => row !== body.children[i])) {
          const focused = body.contains(document.activeElement) ? document.activeElement : null;
          body.replaceChildren(...next);
          if (focused?.isConnected) focused.focus({ preventScroll: true });
        }
      }

      /* ---- Drawer ---- */
      function valueList(values, mono) {
        if (!values?.length) return el("span", { cls: "mm-muted", text: tr("없음", "None") });
        return el("ul", { cls: "mm-values" }, values.map((v) => el("li", { cls: mono ? "cell-mono" : null, text: v })));
      }
      function mitreLinks(ids) {
        if (!ids?.length) return valueList([]);
        return el("ul", { cls: "mm-values" }, ids.map((id) => el("li", null, el("a", {
          href: `https://attack.mitre.org/techniques/${id.split(".").map(encodeURIComponent).join("/")}/`,
          target: "_blank",
          rel: "noopener noreferrer",
          "data-action-surface": "external",
          text: MITRE_NAMES[id] ? `${id} · ${MITRE_NAMES[id]}` : id,
        }))));
      }
      /** Each detection by name, linked to the detection rule that carries it. */
      function detectionLinks(c) {
        if (!c.detections?.length) return valueList(c.existing_det_refs, true);
        return el("ul", { cls: "mm-values" }, c.detections.map((d) => el("li", null, el("a", {
          href: `/governance/rules?framework=rules-all&item=${encodeURIComponent(d.rule_id)}`,
          "data-action-surface": "navigate",
          text: `${d.id} · ${pick(d, "title")}`,
        }))));
      }
      const card = (title, ...body) => el("div", { cls: "insp-card" }, el("div", { cls: "insp-title", text: title }), ...body);
      const wideFact = (name, node) => el("div", { cls: "insp-kv-wrap" }, el("span", { text: name }), node);
      /** Service text marks names with backticks. Show those as code. */
      function richText(text, cls) {
        return el("p", { cls }, String(text).split("`").map((part, i) => (i % 2 ? el("code", { cls: "cell-mono", text: part }) : part)));
      }

      /** The next action of a cause. A setting of this control's own policy shows its key, not a self link. */
      function fixFor(entry) {
        const pointsHere = String(entry.fix?.href || "").startsWith(mm.DEFINITIONS_HREF);
        if (!pointsHere) return entry.fix?.kind === "none" ? null : mm.fixNode(entry.fix);
        const remediation = pick(entry, "remediation");
        return el(
          "div",
          { cls: "mm-instruction" },
          remediation ? richText(remediation) : null,
          ...String(entry.policy_key || "").split(",").filter(Boolean).map((key) => mm.codeBlock(key))
        );
      }
      function stateNodes(c) {
        if (!readiness?.live) {
          return [el("p", { cls: "mm-muted", text: readiness ? mm.unavailableText(readiness.reason) : tr("상태 확인 중", "Checking state") })];
        }
        const { causes = [], notes = [] } = readiness.data.console_summary;
        const has = (e) => (e.controls || []).includes(c.id);
        const stopping = causes.filter(has);
        const related = notes.filter(has);
        const out = [
          el("p", { cls: "insp-summary", text: stateText(stateOf(c.id)) }),
          el(
            "div",
            { cls: "insp-kv" },
            el("span", { text: tr("최근 평가", "Last evaluation") }),
            el("strong", null, mkStatusInline(...mm.evaluationMeta(liveControl(c.id)?.evaluation_status)))
          ),
        ];
        if (stopping.length) {
          out.push(
            el("h5", { text: tr(`먼저 조치해 주세요 (${stopping.length}건)`, `Fix first: ${stopping.length}`) }),
            el("ul", { cls: "mm-list" }, stopping.map((e) => el(
              "li",
              null,
              el("strong", { text: pick(e, "title") }),
              richText(pick(e, "summary"), "mm-muted"),
              fixFor(e)
            )))
          );
        }
        if (related.length) {
          out.push(
            el("h5", { text: tr(`함께 살펴볼 설정 (${related.length}건)`, `Related settings: ${related.length}`) }),
            el("div", { cls: "mm-notes" }, related.map((e) => el(
              "details",
              null,
              el("summary", { text: pick(e, "title") }),
              el("div", { cls: "mm-stack" }, richText(pick(e, "summary"), "mm-muted"), fixFor(e))
            )))
          );
        }
        return out;
      }

      /** The shell wires only the chat buttons that exist at page load, so this one opens the chat
          itself. The question is a draft; the operator sends it. */
      function askChat(c) {
        const title = pick(c, "title");
        const causes = (readiness?.live ? readiness.data.console_summary.causes || [] : [])
          .filter((e) => (e.controls || []).includes(c.id)).map((e) => pick(e, "title"));
        const state = stateLabel(c.id)[1];
        window.fdaiOpenChatWithPrompt?.(
          tr(
            `필수 관제 '${title}'(${c.id})의 현재 상태는 '${state}'입니다.${causes.length ? ` 확인된 원인: ${causes.join(", ")}.` : ""} 이 상태의 의미와 필요한 조치를 알려 주세요.`,
            `Mandatory monitoring '${title}' (${c.id}) is currently '${state}'.${causes.length ? ` Known causes: ${causes.join(", ")}.` : ""} Explain what this means and what to do next.`
          ),
          {
            focusContext: {
              source_domain: "governance",
              source_panel: "rules",
              entity_kind: "policy_evaluation",
              entity_id: c.id,
              display_title: title,
              raw_reason: [state, ...causes].join(" · "),
            },
          }
        );
      }

      /** The rules tabs share one drawer. Its other content comes back when this view is left. */
      function setDrawerView(on) {
        const aside = $("govRuleInspector");
        if (!aside) return;
        if (!on) {
          aside.removeAttribute("data-insp-view");
          aside.removeAttribute("aria-labelledby");
          return;
        }
        aside.setAttribute("data-insp-view", "mandatory");
        let title = $("govMandatoryDrawerTitle");
        const shellTitle = aside.querySelector(":scope > .cs-float-inline-head .cs-float-inline-title");
        if (!title && shellTitle) {
          title = el("span", { cls: "cs-float-inline-title mm-drawer-title", id: "govMandatoryDrawerTitle", "data-i18n-skip": true });
          shellTitle.after(title);
        }
        if (!title) return;
        title.textContent = tr("필수 관제 상세 정보", "Mandatory monitoring definition");
        aside.setAttribute("aria-labelledby", title.id);
      }
      /** The chosen control, or the first visible one, like the first row of the other tabs. */
      function currentControl() {
        if (!catalog) return null;
        return catalog.controls.find((c) => c.id === openId) || catalog.controls.find(matches) || null;
      }
      function renderSelection() {
        const c = currentControl();
        rows.forEach((row, id) => row.classList.toggle("is-selected", id === c?.id));
        if (activeRail !== "mandatory-monitoring") return;
        setDrawerView(true);
        const host = $("govMandatoryInspector");
        if (!c) {
          host.replaceChildren(el("p", { cls: "mm-muted", text: tr("표시할 정의가 없습니다.", "No definition to show.") }));
          return;
        }
        const otherTitle = mm.isEn() ? "" : c.title_en;
        const prerequisites = liveControl(c.id)?.[mm.isEn() ? "external_prerequisites_en" : "external_prerequisites_ko"] || [];
        host.replaceChildren(
          el(
            "div",
            { cls: "card-head" },
            el(
              "div",
              null,
              el("span", { cls: "gov-rule-id", text: mm.shortId(c.id) }),
              el("h3", { cls: "card-title", id: "govMandatoryInspTitle", text: pick(c, "title") }),
              otherTitle ? el("div", { cls: "cell-muted mm-subtitle", text: otherTitle }) : null
            ),
            el("div", { cls: "toolbar-inline" }, mm.copyButton(c.id, tr("ID 복사", "Copy ID")))
          ),
          el(
            "div",
            { cls: "gov-chip-wrap" },
            mkStatusInline(...stateLabel(c.id)),
            el("span", {
              cls: "cell-muted mm-subtitle",
              text: [`${mm.tierLabel(c.tier)} ${tr("통제", "control")}`, sectionLabel(c.section), `${tr("우선순위", "Priority")} ${priorityLabel(c.priority)}`].join(" · "),
            })
          ),
          card(tr("1. 지금 상태와 필요한 조치", "1. Current state and next step"), ...stateNodes(c)),
          card(
            tr("2. 이럴 때 알려 드립니다", "2. When it alerts"),
            el("p", { cls: "insp-summary", text: pick(c, "criteria") }),
            el("p", {
              cls: "mm-muted",
              text: c.rollout_mode === "shadow"
                ? tr("기본값은 관찰 전용 모드입니다. 알림은 그대로 보내 드리며, 제목에 [shadow]가 함께 표시됩니다.", "Mode: observe only. Alerts are still sent, with a [shadow] tag in the title.")
                : tr(`기본값은 ${rolloutLabel(c.rollout_mode)} 모드입니다.`, `Mode: ${rolloutLabel(c.rollout_mode)}`),
            })
          ),
          card(
            tr("3. 이런 정보를 살펴봅니다", "3. What it watches"),
            c.azure_operations.length
              ? wideFact(tr(`살펴보는 Azure 작업 (${c.azure_operations.length}개)`, `Azure operations: ${c.azure_operations.length}`), valueList(c.azure_operations, true))
              : el("p", { cls: "insp-summary", text: tr("특정 Azure 작업 하나만 보지 않고, 아래 로그와 측정값의 내용을 살펴봅니다.", "It judges by the content of the logs and metrics below, not by a specific Azure operation.") }),
            wideFact(tr("사용하는 데이터", "Data sources"), valueList(c.data_sources)),
            prerequisites.length ? wideFact(tr("미리 준비할 사항", "What must be in place"), valueList(prerequisites)) : null
          ),
          card(
            tr("4. 함께 보면 좋은 규칙과 공격 기법", "4. Linked rules and attack techniques"),
            wideFact(tr("탐지 규칙", "Detection rules"), detectionLinks(c)),
            wideFact("MITRE ATT&CK", mitreLinks(c.mitre_techniques))
          ),
          card(
            tr("5. 더 알아보기", "5. Next actions"),
            el(
              "div",
              { cls: "mm-stack" },
              el("button", { type: "button", cls: "insp-action-item", "data-open-chat-context": true, "data-action-surface": "chat", on: { click: () => askChat(c) } }, el("span", { text: tr("이 통제에 대해 AI 채팅으로 물어보기", "Ask the AI chat about this control") })),
              el("a", { cls: "insp-action-item", href: "/operations/detection-readiness#mandatoryReadinessCard", "data-action-surface": "navigate" }, el("span", { text: tr("전체 통제의 준비 상태 살펴보기", "View readiness of all controls") }))
            )
          )
        );
      }
      /** What the chat should talk about: only a control the operator opened. */
      function selection() {
        const c = openId && catalog?.controls.find((x) => x.id === openId);
        return c ? { id: c.id, title: pick(c, "title") } : null;
      }

      function renderLive() {
        const host = $("govMandatoryLive");
        if (!readiness || readiness.live) {
          host.replaceChildren();
          return;
        }
        host.replaceChildren(mm.notice(
          tr("지금은 실시간 상태 없이 목록만 보여 드립니다", "Definitions only, without live state"),
          mm.unavailableText(readiness.reason),
          () => load(true)
        ));
      }

      function render() {
        if (!$("govMandatoryPane")) return;
        $("govMandatoryTitle").textContent = tr("필수 관제", "Mandatory monitoring");
        $("govMandatoryDesc").textContent = tr(
          "FDAI가 항상 지켜보는 Azure 보안 이벤트 목록입니다. 규칙을 끌 수 없게 하는 '필수 잠금'과는 다른 목록입니다.",
          "Definitions of the Azure security events FDAI always watches. This list is separate from the \"Mandatory Lock\" on rules."
        );
        $("govMandatoryReadinessLink").textContent = tr("탐지 준비 상태 보기", "View detection readiness");
        $("govTabLabelMandatory").textContent = tr("필수 관제", "Mandatory monitoring");
        $("govRulesSectionTabs").setAttribute("aria-label", tr("운영 규칙 영역", "Rules sections"));
        const tab = $("govTabCountMandatory");
        if (tab && catalog) {
          tab.textContent = String(catalog.total);
          tab.hidden = false;
        }
        renderLive();
        renderSummary();
        renderFilterBar();
        renderActiveFilters();
        renderTable();
        renderSelection();
        if (activeRail === "mandatory-monitoring") window.fdaiRefreshGovRulesSideRail?.();
      }

      /** Shows the control a link names: its row in view and its detail in the drawer. */
      function revealOpen() {
        const row = openId && rows.get(openId);
        if (!row?.isConnected) return;
        row.scrollIntoView({ block: "center" });
        row.focus({ preventScroll: true });
        window.fdaiOpenInlineInspector?.($("govRuleInspector"), row, { source: "deeplink" });
      }

      async function load(force) {
        if (loading) return loading;
        if (force) {
          readiness = null;
          render();
        }
        loading = (async () => {
          const pending = mm.loadReadiness().then((r) => {
            readiness = r;
            render();
          });
          if (!catalog) {
            try {
              catalog = await mm.getJson(CATALOG_URL);
              catalogFailed = false;
            } catch (_e) {
              catalogFailed = true;
            }
            render();
            revealOpen();
          }
          await pending;
        })();
        try {
          await loading;
        } finally {
          loading = null;
        }
      }

      /** Loads only the definitions, so the count is known before this view opens. */
      async function loadCount() {
        if (catalog || loading) return;
        try {
          catalog = await mm.getJson(CATALOG_URL);
        } catch (_e) {
          return;
        }
        render();
        window.fdaiRefreshGovRulesSideRail?.();
      }

      function openFromUrl() {
        const wanted = urlControl();
        if (wanted === openId) return;
        openId = wanted;
        // A deep link must never land on a row the current filter hides.
        if (openId) resetFilters();
        render();
        if (openId) revealOpen();
        else if ($("govRuleInspector")?.classList.contains("is-float-open")) window.fdaiCloseFloatingDrawer?.(true);
      }

      function show() {
        openFromUrl();
        load(true);
      }
      function hide() {
        setDrawerView(false);
      }

      /** Left menu: what needs attention first, then where the controls look, then their tier. */
      function railGroups() {
        const none = Object.keys(NO_FILTERS).every((key) => filters[key] === NO_FILTERS[key]);
        const item = (key, value, label, count, tone) => ({ label, count, tone, active: filters[key] === value, select: () => toggleFilter(key, value) });
        const counted = (key, value) => (catalog ? countBy((c) => c[key] === value) : "-");
        const states = stateCounts();
        const stopped = states.reduce((sum, [key, count]) => sum + (mm.isStopped(key) ? count : 0), 0);
        return [
          {
            title: tr("운영 상태별", "By State"),
            items: [
              { label: tr("전체 정의", "All definitions"), count: catalog?.total ?? "-", active: none, select: () => setFilters(NO_FILTERS) },
              ...(stopped ? [item("state", "not_working", stateFilterLabel("not_working"), stopped, "is-alert")] : []),
              ...states.map(([k, count]) => item("state", k, stateFilterLabel(k), count, TONE_PILL[mm.stateMeta(k)[0]])),
            ],
          },
          { title: tr("감시 영역별", "By Area"), items: SECTIONS.map((k) => item("section", k, sectionLabel(k), counted("section", k))) },
          {
            title: tr("구분별", "By Tier"),
            items: TIERS.map((k) => item("tier", k, tr(`${mm.tierLabel(k)} 통제`, `${mm.tierLabel(k)} controls`), counted("tier", k))),
          },
        ];
      }
      function railNote() {
        if (!readiness) return tr("관제 서비스에서 운영 상태를 확인하고 있습니다.", "Checking the state with the monitoring service.");
        return readiness.live
          ? tr("운영 상태는 관제 서비스에서 방금 받아 온 값입니다.", "States are what the monitoring service reported just now.")
          : tr("관제 서비스가 응답하지 않아 지금은 운영 상태별 건수를 보여 드리지 못합니다.", "The monitoring service did not answer, so counts by state are not shown.");
      }

      mm.onReady(() => {
        if (!$("govMandatoryPane")) return;
        Object.entries({ govMandatoryTierFilter: "tier", govMandatorySectionFilter: "section", govMandatoryStateFilter: "state", govMandatoryPriorityFilter: "priority" })
          .forEach(([id, key]) => $(id).addEventListener("change", (ev) => setFilters({ [key]: ev.target.value })));
        $("govMandatorySearch").addEventListener("input", (ev) => setFilters({ query: ev.target.value.trim() }));
        window.addEventListener("fdai:locale-change", () => {
          rows.clear();
          render();
        });
        window.addEventListener("popstate", () => {
          if (activeRail === "mandatory-monitoring") openFromUrl();
        });
        render();
      });

      return { show, hide, loadCount, resetFilters, railGroups, railNote, selection };
    })();
