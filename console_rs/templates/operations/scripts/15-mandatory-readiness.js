    /* ---------------- MANDATORY MONITORING READINESS (what works, what stops the rest) ---------------- */
    (() => {
      const mm = window.fdaiMandatoryMonitoring;
      const { el, tr, pick } = mm;
      const $ = (id) => document.getElementById(id);
      let current = null;
      let filter = "all";
      let requestSeq = 0;
      const openFromHash = mm.linkedCard("mandatoryReadinessCard");

      const FILTERS = [
        ["all", () => tr("전체", "All"), () => true],
        ["core", () => mm.tierLabel("core"), (c) => c.tier !== "extended"],
        ["extended", () => mm.tierLabel("extended"), (c) => c.tier === "extended"],
        ["working", () => tr("동작", "Working"), (c) => mm.isWorking(c.operational_state)],
        ["stopped", () => tr("멈춤", "Not working"), (c) => !mm.isWorking(c.operational_state)],
      ];

      function controlLink(id) {
        return el("a", { cls: "mm-mono", href: mm.definitionHref(id), text: mm.shortId(id) });
      }

      function controlLinks(ids) {
        const list = el("ul", { cls: "mm-controls" }, ids.map((id) => el("li", null, controlLink(id))));
        if (ids.length <= 8) return list;
        return el("details", null, el("summary", { text: tr(`관련 통제 ${ids.length}개 보기`, `Show ${ids.length} controls`) }), list);
      }

      function causeItem(cause, isNote) {
        const ids = Array.isArray(cause.controls) ? cause.controls : [];
        return el(
          "li",
          null,
          el(
            "div",
            { cls: "mm-row" },
            el("h4", { text: pick(cause, "title") }),
            isNote || !ids.length ? null : mm.badge(cause.severity === "blocker" ? "sec" : "sre", tr(`${ids.length}개 멈춤`, `Stops ${ids.length}`))
          ),
          el("p", { cls: "mm-muted", text: pick(cause, "summary") }),
          mm.fixNode(cause.fix),
          ids.length ? controlLinks(ids) : null
        );
      }

      function tierBlock(tier) {
        const conditions = Number(tier.with_conditions) || 0;
        return el(
          "div",
          null,
          el("dt", { text: tr(`${mm.tierLabel(tier.tier)} 통제`, `${mm.tierLabel(tier.tier)} controls`) }),
          el("dd", null, el("strong", { text: tier.working }), tr(` / ${tier.registered}개 동작`, ` of ${tier.registered} working`)),
          conditions ? el("dd", { cls: "mm-muted", text: tr(`이 중 ${conditions}개는 선행 조건 확인 필요`, `${conditions} of them depend on a prerequisite`) }) : null
        );
      }

      function evaluationLabel(status) {
        switch (String(status || "")) {
          case "violated":
            return tr("위반 탐지", "Violation found");
          case "compliant":
            return tr("위반 없음", "No violation");
          case "abstained":
            return tr("판단 보류", "Undecided");
          default:
            return tr("결과 없음", "No result");
        }
      }

      function controlsTable(controls) {
        const body = el("tbody");
        const chips = el("div", { cls: "mm-row", role: "group", "aria-label": tr("통제 필터", "Filter controls") });
        function draw() {
          const match = (FILTERS.find(([key]) => key === filter) || FILTERS[0])[2];
          const rows = controls.filter(match);
          chips.replaceChildren(...FILTERS.map(([key, label, test]) => el("button", {
            type: "button",
            cls: `cs-quick-chip${key === filter ? " is-active" : ""}`,
            "aria-pressed": String(key === filter),
            "data-mm-filter": key,
            "data-action-surface": "none",
            text: `${label()} ${controls.filter(test).length}`,
            on: {
              click: () => {
                filter = key;
                draw();
                chips.querySelector(`[data-mm-filter="${key}"]`)?.focus();
              },
            },
          })));
          body.replaceChildren(...rows.map((c) => el(
            "tr",
            null,
            el("td", null, controlLink(c.control_id)),
            el("td", { text: mm.tierLabel(c.tier) }),
            el("td", null, mm.badge(...mm.stateMeta(c.operational_state))),
            el("td", { text: evaluationLabel(c.evaluation_status) })
          )));
          if (!rows.length) {
            body.replaceChildren(el("tr", null, el("td", { colspan: "4", cls: "mm-muted", text: tr("해당하는 통제가 없습니다.", "No matching controls.") })));
          }
        }
        draw();
        const heads = [tr("통제", "Control"), tr("구분", "Tier"), tr("상태", "State"), tr("최근 평가", "Last evaluation")];
        return el(
          "details",
          null,
          el("summary", { text: tr(`전체 통제 ${controls.length}개`, `All ${controls.length} controls`) }),
          el(
            "div",
            { cls: "mm-stack" },
            chips,
            el("div", { cls: "table-wrap" }, el(
              "table",
              { cls: "ops-matrix-table", id: "mandatoryReadinessTable", "aria-label": tr("필수 관제 통제 상태", "Mandatory control states") },
              el("thead", null, el("tr", null, heads.map((h) => el("th", { scope: "col", text: h })))),
              body
            ))
          )
        );
      }

      function liveView(data) {
        const { tiers = [], causes = [], notes = [] } = data.console_summary;
        return [
          data.live_observer_connected ? null : el("p", { cls: "mm-muted", text: tr("관제 서비스는 응답했지만 로그 수집기가 연결되지 않았습니다.", "The monitoring service answered, but its log collector is not connected.") }),
          el("dl", { cls: "mm-tiers" }, tiers.map(tierBlock)),
          causes.length
            ? el(
              "section",
              { "aria-labelledby": "mandatoryCausesTitle" },
              el("h4", { id: "mandatoryCausesTitle", text: tr("멈춘 이유와 조치", "What is stopping the rest") }),
              el("p", { cls: "mm-muted", text: tr("영향이 큰 순서입니다. 한 통제에 이유가 둘 이상일 수 있습니다.", "Largest impact first. A control can have more than one cause.") }),
              el("ol", { cls: "mm-list" }, causes.map((c) => causeItem(c, false)))
            )
            : el("p", { text: tr("멈춘 통제가 없습니다.", "No control is stopped.") }),
          controlsTable(Array.isArray(data.controls) ? data.controls : []),
          notes.length
            ? el(
              "details",
              null,
              el("summary", { text: tr(`지금은 막지 않는 확인 사항 ${notes.length}건`, `${notes.length} other items to check`) }),
              el("ul", { cls: "mm-list" }, notes.map((n) => causeItem(n, true)))
            )
            : null,
        ].filter(Boolean);
      }

      function offlineView(reason) {
        return [
          mm.notice(
            tr("실시간 상태가 아닙니다", "This is not live"),
            `${mm.unavailableText(reason)} ${tr("그래서 동작 여부를 표시하지 않습니다.", "No working or stopped state is shown.")}`,
            hydrate
          ),
          el("a", { href: mm.DEFINITIONS_HREF, text: tr("규칙에서 필수 관제 정의 보기", "See the definitions in Rules") }),
        ];
      }

      function render() {
        $("mandatoryReadinessTitle").textContent = tr("필수 관제 준비 상태", "Mandatory monitoring readiness");
        $("mandatoryReadinessDesc").textContent = tr("동작하는 통제 수와 나머지가 멈춘 이유, 고칠 곳을 보여 줍니다.", "How many controls work, what stops the rest, and where to fix it.");
        $("mandatoryReadinessRefresh").textContent = tr("새로고침", "Refresh");
        const body = $("mandatoryReadinessBody");
        const retryHadFocus = document.activeElement?.hasAttribute?.("data-mm-retry");
        if (!current) {
          body.replaceChildren(el("p", { cls: "mm-muted", role: "status", text: tr("준비 상태를 불러오는 중", "Loading readiness") }));
        } else {
          body.replaceChildren(...(current.live ? liveView(current.data) : offlineView(current.reason)));
        }
        if (retryHadFocus) (body.querySelector("[data-mm-retry]") || $("mandatoryReadinessRefresh")).focus();
      }

      async function hydrate() {
        const seq = (requestSeq += 1);
        const card = $("mandatoryReadinessCard");
        card.setAttribute("aria-busy", "true");
        const next = await mm.loadReadiness();
        if (seq !== requestSeq) return;
        current = next;
        card.removeAttribute("aria-busy");
        render();
      }

      mm.onReady(() => {
        if (!$("mandatoryReadinessCard")) return;
        $("mandatoryReadinessRefresh").addEventListener("click", hydrate);
        window.addEventListener("fdai:locale-change", render);
        window.addEventListener("fdai:panelchange", (ev) => {
          if (ev?.detail?.panelId === "detection-readiness") hydrate().then(openFromHash);
        });
        window.addEventListener("hashchange", openFromHash);
        render();
        hydrate().then(openFromHash);
      });
    })();
