// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    /* ---------------- MANDATORY MONITORING READINESS (what works, and why the rest do not) ---------------- */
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
        ["setup", () => tr("설정 필요", "Needs setup"), (c) => mm.needsSetup(c.operational_state)],
        ["checking", () => tr("확인 중", "Checking"), (c) => c.operational_state === "first_check"],
        ["stopped", () => tr("미동작", "Not running"), (c) => mm.isStopped(c.operational_state)],
      ];

      function controlLink(id) {
        return el("a", { cls: "mm-mono", href: mm.definitionHref(id), text: mm.shortId(id) });
      }

      function controlLinks(ids) {
        const list = el("ul", { cls: "mm-controls" }, ids.map((id) => el("li", null, controlLink(id))));
        if (ids.length <= 8) return list;
        return el("details", null, el("summary", { text: tr(`관련 통제 ${ids.length}개 보기`, `Show ${ids.length} controls`) }), list);
      }

      function causeItem(cause, isNote, stateById = new Map()) {
        const ids = Array.isArray(cause.controls) ? cause.controls : [];
        const counts = isNote ? { setup: 0, stopped: 0 } : mm.causeCounts(ids, stateById);
        const tone = cause.severity === "blocker" ? "sec" : "sre";
        return el(
          "li",
          null,
          el(
            "div",
            { cls: "mm-row" },
            el("h4", { text: pick(cause, "title") }),
            counts.stopped ? mm.badge(tone, tr(`${counts.stopped}개 미동작`, `${counts.stopped} not running`)) : null,
            counts.setup ? mm.badge(tone, tr(`${counts.setup}개 설정 필요`, `${counts.setup} need setup`)) : null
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
            el("td", { text: mm.evaluationMeta(c.evaluation_status)[1] })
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
        const stateById = new Map((data.controls || []).map((c) => [c.control_id, c.operational_state]));
        const checking = [...stateById.values()].filter((state) => state === "first_check").length;
        return [
          checking ? el("p", { cls: "mm-muted", role: "status", text: tr(`관제 서비스가 방금 다시 시작해 ${checking}개를 아직 확인하고 있습니다. 보통 몇 분 안에 끝납니다.`, `The monitoring service has just started and is still checking ${checking} controls. This usually takes a few minutes.`) }) : null,
          data.live_observer_connected || checking ? null : el("p", { cls: "mm-muted", text: tr("관제 서비스는 응답했지만 로그 수집기가 연결되지 않았습니다.", "The monitoring service answered, but its log collector is not connected.") }),
          el("dl", { cls: "mm-tiers" }, tiers.map(tierBlock)),
          causes.length
            ? el(
              "section",
              { "aria-labelledby": "mandatoryCausesTitle" },
              el("h4", { id: "mandatoryCausesTitle", text: tr("나머지의 이유와 조치", "Why the rest need attention") }),
              el("p", { cls: "mm-muted", text: tr("영향이 큰 순서입니다. 한 통제에 이유가 둘 이상일 수 있습니다.", "Largest impact first. A control can have more than one cause.") }),
              el("ol", { cls: "mm-list" }, causes.map((c) => causeItem(c, false, stateById)))
            )
            : checking ? null : el("p", { text: tr("조치가 필요한 통제가 없습니다.", "No control needs attention.") }),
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
        $("mandatoryReadinessDesc").textContent = tr("동작하는 통제 수, 나머지의 이유와 고칠 곳을 보여 줍니다. '설정 필요'는 점검은 동작하지만 허용 목록이나 기준값이 비어 있어 정상 작업도 탐지될 수 있는 상태입니다.", "How many controls work, why the rest do not, and where to fix it. \"Needs setup\" means the check runs, but its allowlist or baseline is empty, so normal work can be reported too.");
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
