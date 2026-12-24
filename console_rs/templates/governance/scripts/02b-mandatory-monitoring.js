    /* ---------------- MANDATORY MONITORING DEFINITIONS (Rules > 필수 관제) ---------------- */
    // Separate from the detection-rule table and from the "필수 잠금" severity lock: this view has its
    // own data, count and URL parameter (`control`), and never touches rule totals or paging.
    window.__govMandatoryMonitoring = (() => {
      const mm = window.fdaiMandatoryMonitoring;
      const { el, tr, pick } = mm;
      const $ = (id) => document.getElementById(id);
      const CATALOG_URL = "/api/v1/governance/mandatory-controls";
      let catalog = null;
      let catalogFailed = false;
      let readiness = null;
      let tier = "all";
      let stoppedOnly = false;
      let query = "";
      let openId = "";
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
        if (!readiness?.live) return null;
        return (readiness.data.controls || []).find((c) => c.control_id === id) || null;
      }
      function stateBadge(id) {
        if (!readiness) return mm.badge("neutral", tr("상태 확인 중", "Checking state"));
        const live = liveControl(id);
        if (!live) return mm.badge("neutral", tr("실시간 상태 알 수 없음", "Live state unknown"));
        return mm.badge(...mm.stateMeta(live.operational_state));
      }
      function priorityLabel(p) {
        return p === "high" ? tr("높음", "High") : p === "medium" ? tr("보통", "Medium") : String(p || "-");
      }
      function rolloutLabel(mode) {
        if (mode === "shadow") return tr("관찰 전용 (제목에 [shadow] 표시와 함께 알림)", "Observe only (alerts carry a [shadow] tag)");
        if (mode === "active") return tr("정식 적용", "Active");
        return String(mode || "-");
      }

      function valueList(values, mono) {
        if (!values?.length) return el("span", { cls: "mm-muted", text: tr("없음", "None") });
        return el("ul", null, values.map((v) => el("li", { cls: mono ? "mm-mono" : null, text: v })));
      }
      function mitreLinks(ids) {
        if (!ids?.length) return valueList([]);
        return el("ul", { cls: "mm-controls" }, ids.map((id) => el("li", null, el("a", {
          cls: "mm-mono",
          href: `https://attack.mitre.org/techniques/${id.split(".").map(encodeURIComponent).join("/")}/`,
          target: "_blank",
          rel: "noopener noreferrer",
          text: id,
        }))));
      }

      /** A setting fixed in this control's own policy: show the key here instead of a self link. */
      function guidance(entry) {
        const pointsHere = String(entry.fix?.href || "").startsWith(mm.DEFINITIONS_HREF);
        return el(
          "li",
          null,
          el("strong", { text: pick(entry, "title") }),
          el("p", { cls: "mm-muted", text: pick(entry, "summary") }),
          pointsHere
            ? el(
              "div",
              { cls: "mm-instruction" },
              el("p", { text: pick(entry, "remediation") }),
              entry.policy_key ? mm.codeBlock(entry.policy_key) : null
            )
            : mm.fixNode(entry.fix)
        );
      }
      function guidanceSection(id) {
        if (!readiness?.live) return null;
        const { causes = [], notes = [] } = readiness.data.console_summary;
        const has = (e) => (e.controls || []).includes(id);
        const stopping = causes.filter(has);
        const related = notes.filter(has);
        return el(
          "div",
          { cls: "mm-stack" },
          stopping.length ? el("h5", { text: tr("지금 멈춘 이유", "What is stopping it now") }) : null,
          stopping.length ? el("ul", { cls: "mm-list" }, stopping.map(guidance)) : null,
          related.length
            ? el("details", null, el("summary", { text: tr(`함께 확인할 설정 ${related.length}건`, `${related.length} related settings`) }), el("ul", { cls: "mm-list" }, related.map(guidance)))
            : null
        );
      }

      function definitionBody(c) {
        const facts = [
          [tr("감지 조건", "Criteria"), el("span", { text: pick(c, "criteria") })],
          [tr("감시하는 작업", "Watched operations"), valueList(c.azure_operations, true)],
          [tr("데이터 원천", "Data sources"), valueList(c.data_sources)],
          [tr("적용 방식(기본값)", "Rollout (default)"), el("span", { text: rolloutLabel(c.rollout_mode) })],
          ["MITRE ATT&CK", mitreLinks(c.mitre_techniques)],
          [tr("관련 탐지(DET)", "Related detections (DET)"), valueList(c.existing_det_refs, true)],
        ];
        return [
          el("dl", { cls: "mm-facts" }, facts.flatMap(([k, v]) => [el("dt", { text: k }), el("dd", null, v)])),
          guidanceSection(c.id),
        ].filter(Boolean);
      }

      function toggle(id) {
        openId = openId === id ? "" : id;
        syncUrl();
        renderList();
        $(`mandatory-toggle-${id}`)?.focus();
      }
      function row(c) {
        const open = c.id === openId;
        const bodyId = `mandatory-body-${c.id}`;
        return el(
          "li",
          { cls: "mm-def", id: `mandatory-control-${c.id}` },
          el(
            "button",
            {
              type: "button", cls: "mm-def-toggle", id: `mandatory-toggle-${c.id}`,
              "aria-expanded": String(open), "aria-controls": open ? bodyId : null,
              "data-action-surface": "none", on: { click: () => toggle(c.id) },
            },
            el("span", { cls: "mm-mono", text: mm.shortId(c.id) }),
            el("span", { cls: "mm-def-title", text: pick(c, "title") }),
            el("span", { cls: "mm-muted", text: `${tr("우선순위", "Priority")} ${priorityLabel(c.priority)}` }),
            stateBadge(c.id)
          ),
          open ? el("div", { cls: "mm-def-body mm-stack", id: bodyId, role: "region", "aria-labelledby": `mandatory-toggle-${c.id}` }, definitionBody(c)) : null
        );
      }

      function matches(c) {
        if (tier !== "all" && c.tier !== tier) return false;
        if (stoppedOnly && readiness?.live && mm.isWorking(liveControl(c.id)?.operational_state)) return false;
        if (!query) return true;
        const hay = [c.id, c.title_ko, c.title_en, ...c.azure_operations, ...c.data_sources, ...c.mitre_techniques, ...c.existing_det_refs];
        return hay.join(" ").toLowerCase().includes(query);
      }
      function tierCount(key) {
        if (!catalog) return null;
        return key === "all" ? catalog.total : catalog.tiers[key];
      }
      function setTier(key) {
        tier = key;
        render();
      }

      function renderList() {
        const host = $("govMandatoryList");
        if (catalogFailed) {
          host.replaceChildren(mm.notice(tr("정의를 불러오지 못했습니다", "Could not load the definitions"), mm.unavailableText(""), () => load(true)));
          return;
        }
        if (!catalog) {
          host.replaceChildren(el("p", { cls: "mm-muted", text: tr("정의를 불러오는 중", "Loading definitions") }));
          return;
        }
        const shown = catalog.controls.filter(matches);
        $("govMandatoryCount").textContent = tr(`${shown.length}개 표시`, `${shown.length} shown`);
        const groups = ["core", "extended"].map((key) => [key, shown.filter((c) => c.tier === key)]).filter(([, list]) => list.length);
        const focusedId = host.contains(document.activeElement) ? document.activeElement.id : "";
        host.replaceChildren(...(groups.length
          ? groups.map(([key, list]) => el(
            "section",
            { "aria-labelledby": `mandatory-group-${key}` },
            el("h4", { id: `mandatory-group-${key}`, text: `${mm.tierLabel(key)} ${list.length}` }),
            el("ul", { cls: "mm-list" }, list.map(row))
          ))
          : [el("p", { cls: "mm-muted", text: tr("조건에 맞는 항목이 없습니다.", "No definition matches.") })]));
        if (focusedId) $(focusedId)?.focus({ preventScroll: true });
      }

      function renderToolbar() {
        const chip = (label, on, onClick, key) => el("button", {
          type: "button", cls: `cs-quick-chip${on ? " is-active" : ""}`, "aria-pressed": String(on),
          "data-mm-chip": key, "data-action-surface": "none", text: label, on: { click: onClick },
        });
        const focused = document.activeElement?.getAttribute?.("data-mm-chip");
        const chips = ["all", "core", "extended"].map((key) => chip(
          `${key === "all" ? tr("전체", "All") : mm.tierLabel(key)} ${tierCount(key) ?? ""}`.trim(),
          tier === key, () => setTier(key), key
        ));
        if (readiness?.live) {
          chips.push(chip(tr("멈춘 항목만", "Not working only"), stoppedOnly, () => {
            stoppedOnly = !stoppedOnly;
            render();
          }, "stopped"));
        }
        const host = $("govMandatoryChips");
        host.replaceChildren(...chips);
        if (focused) host.querySelector(`[data-mm-chip="${focused}"]`)?.focus();
        host.setAttribute("aria-label", tr("필수 관제 구분", "Mandatory monitoring tier"));
        const search = $("govMandatorySearch");
        search.placeholder = tr("ID, 이름, 작업, MITRE, DET 검색", "Search ID, title, operation, MITRE, DET");
        search.setAttribute("aria-label", search.placeholder);
      }

      function renderLive() {
        const host = $("govMandatoryLive");
        if (!readiness || readiness.live) {
          host.replaceChildren();
          return;
        }
        host.replaceChildren(mm.notice(
          tr("실시간 상태 없이 정의만 표시합니다", "Definitions only, without live state"),
          mm.unavailableText(readiness.reason),
          () => load(true)
        ));
      }

      function render() {
        if (!$("govMandatoryPane")) return;
        $("govMandatoryTitle").textContent = tr("필수 관제", "Mandatory monitoring");
        $("govMandatoryDesc").textContent = tr(
          "FDAI가 항상 감시하는 Azure 보안 이벤트의 정의입니다. 규칙을 끄지 못하게 하는 '필수 잠금'과는 다른 목록입니다.",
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
        renderToolbar();
        renderList();
        if (activeRail === "mandatory-monitoring") window.fdaiRefreshGovRulesSideRail?.();
      }

      function focusOpen() {
        if (!openId || !catalog) return;
        const target = $(`mandatory-toggle-${openId}`);
        if (!target) return;
        target.scrollIntoView({ block: "center" });
        target.focus({ preventScroll: true });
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
            focusOpen();
          }
          await pending;
        })();
        try {
          await loading;
        } finally {
          loading = null;
        }
      }

      function openFromUrl() {
        const wanted = urlControl();
        if (wanted === openId) return;
        openId = wanted;
        if (openId) {
          // A deep link must never land on a row the current filter hides.
          tier = "all";
          stoppedOnly = false;
          query = "";
          $("govMandatorySearch").value = "";
        }
        render();
        focusOpen();
      }

      function show() {
        openFromUrl();
        render();
        load(true);
      }

      function railItems() {
        return ["all", "core", "extended"].map((key) => ({
          label: key === "all" ? tr("전체 정의", "All definitions") : tr(`${mm.tierLabel(key)} 통제`, `${mm.tierLabel(key)} controls`),
          count: tierCount(key) ?? "-",
          active: tier === key,
          select: () => setTier(key),
        }));
      }

      mm.onReady(() => {
        if (!$("govMandatoryPane")) return;
        $("govMandatorySearch").addEventListener("input", (ev) => {
          query = ev.target.value.trim().toLowerCase();
          renderList();
        });
        window.addEventListener("fdai:locale-change", render);
        window.addEventListener("popstate", () => {
          if (activeRail === "mandatory-monitoring") openFromUrl();
        });
        render();
      });

      return { show, railItems };
    })();
