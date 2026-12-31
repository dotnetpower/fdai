// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    /* ---------------- INCIDENT SCREEN: list, chosen incident and its drawers ---------------- */
    // The server sent only the newest incidents, so the counts are not of all of them.
    let incidentListIsPartial = false;
    let incUnreadReason = "";
    let incListShown = 30;
    const INC_FILTERS = {
      all: ["전체", "All"], unresolved: ["미해결", "Open"], human: ["승인 대기", "Waiting for approval"],
      sre: ["대응 중", "In progress"], live: ["해결", "Resolved"],
    };
    const INC_SEVERITY = { critical: ["긴급", "Critical"], high: ["높음", "High"], medium: ["보통", "Medium"], low: ["낮음", "Low"] };
    const INC_STATES = {
      review: ["조치 검토", "Reviewing the fix"], investigating: ["조사 중", "Investigating"], responding: ["대응 진행 중", "Responding"],
      verifying: ["효과 확인 중", "Verifying"], resolved: ["해결됨", "Resolved"],
    };

    function nowClockStr() {
      const d = new Date();
      return [d.getHours(), d.getMinutes(), d.getSeconds()].map((n) => String(n).padStart(2, "0")).join(":");
    }
    const incOpen = (it) => it.tone !== "live";
    const incCount = (n) => opsTx(`${n.toLocaleString("ko-KR")}건`, n.toLocaleString("en-US"));
    const incSevText = (it) => opsTx(...(INC_SEVERITY[it.sevKey] || ["등급 없음", "Not rated"]));

    /** "3시간 12분" for a length of time, or "" when it is not known. */
    function incSpan(ms) {
      if (!Number.isFinite(ms) || ms < 0) return "";
      const min = Math.round(ms / 60000);
      if (min < 1) return opsTx("1분 안", "under 1 min");
      const [d, h, m] = [Math.floor(min / 1440), Math.floor((min % 1440) / 60), min % 60];
      const parts = d ? [[d, "일", "d"], [h, "시간", "h"]] : [[h, "시간", "h"], [m, "분", "min"]];
      const some = parts.filter(([n]) => n);
      return opsTx(some.map(([n, ko]) => `${n}${ko}`).join(" "), some.map(([n, , en]) => `${n} ${en}`).join(" "));
    }

    function incInFilter(it, key) {
      return key === "all" || (key === "unresolved" ? incOpen(it) : key === "sre" ? incOpen(it) && it.tone !== "human" : it.tone === key);
    }

    function syncIncidentCounts() {
      const liteOps = isLiteOpsMode();
      const scoped = INCIDENTS.filter((it) => matchesSub(it.sub));
      const paint = (btn, text, count, on) => {
        btn.replaceChildren(text, domEl("span", { text: count.toLocaleString() }));
        btn.setAttribute("aria-pressed", String(on));
      };
      document.querySelectorAll("[data-inc-filter]").forEach((btn) => {
        const key = btn.getAttribute("data-inc-filter") || "all";
        if (key === "human") btn.hidden = liteOps;
        const words = key === "all" && incidentListIsPartial ? ["최근", "Newest"] : INC_FILTERS[key];
        paint(btn, opsTx(...words), scoped.filter((it) => incInFilter(it, key)).length, incFilter === key);
      });
      document.querySelectorAll("[data-inc-sev]").forEach((btn) => {
        const key = btn.getAttribute("data-inc-sev") || "all";
        paint(btn, opsTx(...(INC_SEVERITY[key] || ["모든 심각도", "Any severity"])), scoped.filter((it) => key === "all" || it.sevKey === key).length, incSevFilter === key);
      });
      const openCnt = scoped.filter(incOpen).length;
      if (hydratedPanels.has("incidents")) setHubBadge("hubBadgeIncidents", String(openCnt), `진행 중 ${openCnt}건`);
    }

    function incidentSevRank(it) {
      return Number.isFinite(it.sevRank) ? it.sevRank : { critical: 1, high: 2, medium: 3 }[it.sevKey] || 4;
    }

    function filteredIncidents() {
      const q = incQuery.trim().toLowerCase();
      const matched = INCIDENTS.filter((it) => matchesSub(it.sub) && incInFilter(it, incFilter)
        && (incSevFilter === "all" || it.sevKey === incSevFilter)
        && (!q || [it.id, it.canonicalId, it.correlationId, it.rawTitle, it.openedTitle, it.title, it.summary, it.sub, it.rawResource, it.resource, it.affectedText, it.ruleId, it.ruleLabelKo, it.owner, it.linkedHil, it.status, it.agents.join(" "), it.severity, it.sevCode].join(" ").toLowerCase().includes(q))
        && matchesOpsQuery("incidents", it));
      const newest = (a, b) => (Number(b.openedMs) || 0) - (Number(a.openedMs) || 0);
      const openFirst = (a, b) => Number(incOpen(b)) - Number(incOpen(a));
      const worst = (a, b) => incidentSevRank(a) - incidentSevRank(b);
      const widest = (a, b) => (Number(b.resourceCount) || 1) - (Number(a.resourceCount) || 1);
      const order = { open: [openFirst, (a, b) => (incOpen(a) ? worst(a, b) : 0), newest], severity: [openFirst, worst, newest], impact: [widest, worst, newest], recent: [newest] }[incSortMode] || [newest];
      return matched.sort((a, b) => order.reduce((res, by) => res || by(a, b), 0));
    }

    /** Puts the filters back and shows everything. */
    function resetIncidentFilters() {
      incFilter = "all";
      incSevFilter = "all";
      incQuery = "";
      const input = document.getElementById("incSearchInput");
      if (input) input.value = "";
      document.getElementById("incSearchClear")?.setAttribute("hidden", "");
      writeOpsQueryFilters("incidents", { filter: "", severity: "", status: "", scope: "", q: "" });
      window.fdaiAnnounce?.(opsTx(`장애 ${filteredIncidents().length}건을 모두 보여 줍니다`, `Showing all ${filteredIncidents().length} incidents`));
    }

    function selectIncident(id) {
      selectedIncId = id;
      incTimelineFilter = "all";
      clearDeepLinkNotFound("incidents");
      reflectSelectedItemUrl(id);
      renderIncidents();
      // On a narrow screen the detail is below the list, so it is brought into view.
      if (window.matchMedia("(max-width: 900px)").matches) document.getElementById("incCenterPane")?.scrollIntoView({ block: "start", behavior: "smooth" });
    }

    /** "예외 1월 30일까지" while an exception is in effect, and whether the alerts still come. */
    function incExceptionLine(it) {
      const ex = it.exemption;
      if (!ex || (ex.until && ex.until * 1000 <= Date.now())) return "";
      const end = ex.until ? aqClock(ex.until * 1000).day : "";
      return end ? opsTx(`예외 ${end}까지`, `Exception until ${end}`) : opsTx(`예외 ${ex.ttl_days || 30}일`, `Exception for ${ex.ttl_days || 30} days`);
    }

    /** What an exception does with the alerts, in one sentence. */
    function incExceptionAlerts(ex) {
      if (ex.alerts === "muted") return opsTx("이 문제의 알림을 보내지 않습니다. 더 심각해지거나 다른 문제가 생기면 알립니다.", "Alerts about this problem are not sent. A worse or another problem is still told.");
      if (ex.alerts === "unknown") return opsTx("알림이 꺼졌는지 확인하지 못했습니다.", "It could not be checked whether its alerts are muted.");
      return opsTx("기록만 남아 있고 알림은 계속 보냅니다.", "It is only a record. Alerts are still sent.");
    }

    /** Why the alerts still come after an exception was recorded. */
    const INC_EXCEPTION_WHY = {
      no_alert: ["이 장애에서 보낸 알림이 없어 끌 것이 없습니다.", "This incident has sent no alert, so there is nothing to mute."],
      production: ["운영 태그가 있는 리소스라 알림은 계속 보냅니다.", "The resource is tagged as production, so its alerts are still sent."],
      must_be_told: ["긴급하거나 꼭 알려야 하는 종류라 알림은 계속 보냅니다.", "It is critical or of a kind that must be told, so its alerts are still sent."],
      too_many_mutes: ["꺼 둔 예외가 500개라 알림은 계속 보냅니다. 끝난 예외를 먼저 정리하세요.", "500 exceptions are on already, so its alerts are still sent. End some of them first."],
    };
    const incExceptionWhy = (why) => opsTx(...(INC_EXCEPTION_WHY[why] || ["알림을 끄지 못해 계속 보냅니다. 콘솔의 쓰기 설정과 데이터베이스 연결을 확인하세요.", "Its alerts could not be muted and are still sent. Check whether this Console may write to the database."]));

    /** What to say after an exception was recorded. `alerts` is the answer of the server. */
    function incExceptionSaid(alerts) {
      if (!alerts?.muted) return opsTx(`예외를 기록했습니다. ${incExceptionWhy(alerts?.why)}`, `The exception is recorded. ${incExceptionWhy(alerts?.why)}`);
      const end = aqClock(alerts.until * 1000);
      const rest = alerts.told ? opsTx(` 꼭 알려야 하는 ${alerts.told}건은 계속 보냅니다.`, ` ${alerts.told} that must be told are still sent.`) : "";
      return opsTx(`${end.day} ${end.time}까지 이 문제의 알림을 보내지 않습니다.${rest}`, `Alerts about this problem are not sent until ${end.day} ${end.time}.${rest}`);
    }

    /** Text pair of what was asked for, the target and the state, for the second line of a row. */
    function incSubLine(it) {
      const target = opsIncidentTarget(it);
      return [target.name, incOpen(it) ? it.status : "", it.owner, incExceptionLine(it), it.linkedHil && !isLiteOpsMode() ? it.linkedHil : ""].filter(Boolean).join(" · ");
    }
    const incBadge = (it) => (incOpen(it) ? { text: incSevText(it), tone: { critical: "critical", high: "sre" }[it.sevKey] || "neutral" } : { text: it.status, tone: it.isReclassified ? "neutral" : "live" });

    /** Opens the list behind one figure. */
    function openIncidentFigure(kind, trigger) {
      const scoped = INCIDENTS.filter((it) => matchesSub(it.sub));
      const open = scoped.filter(incOpen);
      const done = scoped.filter((it) => !incOpen(it));
      const spans = done.filter((it) => it.closedMs && it.openedMs).map((it) => it.closedMs - it.openedMs).sort((a, b) => a - b);
      const view = {
        open: { title: opsTx("미해결 장애", "Open incidents"), rows: open, say: opsTx("아직 끝나지 않은 장애입니다. 심각한 것부터 확인하세요.", "These incidents are not over yet. Start with the most serious one.") },
        urgent: { title: opsTx("먼저 볼 장애", "Look at these first"), rows: open.filter((it) => incidentSevRank(it) <= 2), say: opsTx("미해결 장애 가운데 심각도가 긴급이나 높음인 것입니다.", "Open incidents rated critical or high.") },
        owner: { title: opsTx("담당자가 없는 장애", "Incidents without an owner"), rows: open.filter((it) => !it.owner), say: opsTx("맡은 사람이 정해지지 않은 미해결 장애입니다.", "Nobody is named for these open incidents.") },
        done: { title: opsTx("해결된 장애", "Resolved incidents"), rows: done, say: opsTx("끝난 것으로 기록된 장애입니다.", "Incidents recorded as over.") },
      }[kind];
      view.rows.sort((a, b) => incidentSevRank(a) - incidentSevRank(b) || b.openedMs - a.openedMs);
      window.FdaiParts.drawer.open({
        title: view.title,
        badge: { text: incCount(view.rows.length), tone: kind === "done" ? "live" : view.rows.length ? "sre" : "neutral" },
        summary: view.say,
        facts: kind === "done"
          ? [
              [opsTx("보통 걸린 시간", "Usual time"), spans.length ? incSpan(spans[Math.floor(spans.length / 2)]) : "", opsTx("끝난 시각이 남아 있지 않습니다", "No end time was recorded")],
              [opsTx("가장 오래 걸린 시간", "Longest"), spans.length ? incSpan(spans[spans.length - 1]) : "", opsTx("끝난 시각이 남아 있지 않습니다", "No end time was recorded")],
            ]
          : Object.keys(INC_SEVERITY).map((key) => [opsTx(...INC_SEVERITY[key]), incCount(view.rows.filter((it) => it.sevKey === key).length)]),
        sections: [{
          title: opsTx("장애 목록", "Incidents"),
          list: view.rows.map((it) => ({ name: it.title, sub: [incSubLine(it), it.shortTime].filter(Boolean).join(" · "), badge: incBadge(it), onOpen: () => window.FdaiParts.drawer.closeThen(() => { resetIncidentFilters(); selectIncident(it.id); }) })),
          empty: opsTx("해당하는 장애가 없습니다.", "No incident here."),
        }],
        next: view.rows.length && kind !== "done" ? { text: kind === "owner" ? opsTx("장애를 고른 뒤 '상태, 담당자, 예외'에서 담당자를 정하세요.", "Choose an incident and name an owner under \"State, owner, exception\".") : opsTx("맨 위 장애부터 열어 원인과 조치 방법을 확인하세요.", "Open the first incident and check its cause and what to do.") } : null,
      }, trigger);
    }

    function renderIncidentFigures() {
      const host = document.getElementById("incFigures");
      if (!host) return;
      const ready = hydratedPanels.has("incidents") && !incUnreadReason;
      const scoped = INCIDENTS.filter((it) => matchesSub(it.sub));
      const open = scoped.filter(incOpen);
      const urgent = open.filter((it) => incidentSevRank(it) <= 2).length;
      const alone = open.filter((it) => !it.owner).length;
      const oldest = Math.min(...open.map((it) => it.openedMs).filter(Boolean));
      const part = incidentListIsPartial ? opsTx(`최근 ${scoped.length}건 기준`, `Of the newest ${scoped.length}`) : "";
      const figure = (kind, label, value, note, alert) => ({ label, value: ready ? value : incUnreadReason ? undefined : "…", note: ready ? note : "", alert: ready && alert, onOpen: ready ? (node) => openIncidentFigure(kind, node) : undefined });
      host.replaceChildren(...window.FdaiParts.figures([
        figure("open", opsTx("미해결", "Open"), open.length, part || (Number.isFinite(oldest) ? opsTx(`가장 오래된 것 ${incSpan(Date.now() - oldest)}째`, `Oldest: ${incSpan(Date.now() - oldest)}`) : opsTx("진행 중인 장애 없음", "Nothing in progress")), false),
        figure("urgent", opsTx("긴급·높음", "Critical and high"), urgent, urgent ? opsTx("먼저 확인하세요", "Look at these first") : opsTx("급한 장애 없음", "Nothing urgent"), urgent > 0),
        figure("owner", opsTx("담당자 없음", "No owner"), alone, alone ? opsTx("맡을 사람을 정하세요", "Name an owner") : open.length ? opsTx("모두 담당자 있음", "All have an owner") : opsTx("진행 중인 장애 없음", "Nothing in progress"), false),
        figure("done", opsTx("해결", "Resolved"), scoped.length - open.length, part || opsTx("끝난 것으로 기록됨", "Recorded as over"), false),
      ]).childNodes);
    }

    function renderIncidentList(rows) {
      const parts = window.FdaiParts;
      const listEl = document.getElementById("incListBody");
      const focusId = listEl.contains(document.activeElement) ? document.activeElement.closest("[data-inc-id]")?.getAttribute("data-inc-id") : "";
      const visible = new Set(rows.map((r) => r.id));
      Array.from(incBulkSelected).forEach((id) => { if (!visible.has(id)) incBulkSelected.delete(id); });
      const bar = document.getElementById("incBulkBar");
      const all = document.getElementById("incBulkAllChk");
      if (bar) bar.hidden = incBulkSelected.size === 0;
      const picked = document.getElementById("incBulkCount");
      if (picked) picked.textContent = opsTx(`${incBulkSelected.size}건 선택`, `${incBulkSelected.size} selected`);
      if (all) {
        all.checked = rows.length > 0 && incBulkSelected.size === rows.length;
        all.indeterminate = incBulkSelected.size > 0 && incBulkSelected.size < rows.length;
      }
      if (!rows.length) {
        listEl.replaceChildren(INCIDENTS.length
          ? parts.state("empty", { title: opsTx("조건에 맞는 장애가 없습니다", "No incident matches") })
          : parts.state("empty", { title: opsTx("기록된 장애가 없습니다", "No incident on record") }));
        if (INCIDENTS.length) {
          const reset = parts.button({ label: opsTx("전체 보기", "Show all"), onClick: resetIncidentFilters });
          reset.id = "incResetAll";
          listEl.append(reset);
        }
        return;
      }
      incListShown = Math.max(incListShown, rows.findIndex((r) => r.id === selectedIncId) + 1);
      const nodes = rows.slice(0, incListShown).map((it) => {
        const chosen = it.id === selectedIncId;
        const mark = incBadge(it);
        const row = parts.row({ badge: parts.badge(mark.text, mark.tone), title: it.title, sub: incSubLine(it), end: it.shortTime || it.time, onOpen: () => selectIncident(it.id) });
        row.classList.toggle("is-active", chosen);
        row.setAttribute("data-inc-id", it.id);
        row.setAttribute("data-fdai-nav-row", "1");
        row.setAttribute("data-action-surface", "none");
        row.setAttribute("aria-current", String(chosen));
        const box = domEl("input", {
          type: "checkbox",
          className: "ops-inc-bulk-chk",
          attrs: { "aria-label": opsTx(`${it.id} 고르기`, `Select ${it.id}`), "data-no-float-open": "true" },
          on: { change: (ev) => { if (ev.currentTarget.checked) incBulkSelected.add(it.id); else incBulkSelected.delete(it.id); renderIncidents(); } },
        });
        box.checked = incBulkSelected.has(it.id);
        return domEl("li", { className: `inc-item${chosen ? " is-chosen" : ""}` }, domEl("label", { className: "inc-pick" }, box), row);
      });
      listEl.replaceChildren(domEl("ul", { className: "fp-list" }, ...nodes));
      if (rows.length > incListShown) {
        listEl.append(parts.button({ label: opsTx(`나머지 ${rows.length - incListShown}건 보기`, `Show the other ${rows.length - incListShown}`), onClick: () => { incListShown = rows.length; renderIncidents(); } }));
      }
      if (focusId) listEl.querySelector(`[data-inc-id="${CSS.escape(focusId)}"]`)?.focus({ preventScroll: true });
    }

    function renderIncidents() {
      const parts = window.FdaiParts;
      if (!document.getElementById("incListBody")) return;
      if (!parts) { document.addEventListener("DOMContentLoaded", renderIncidents, { once: true }); return; }
      const listEl = document.getElementById("incListBody");
      const stateEl = document.getElementById("incState");
      const bodyEl = document.getElementById("incBody");
      const countEl = document.getElementById("incListCount");
      syncIncidentCounts();
      renderIncidentFigures();
      const none = (list, detail) => {
        listEl.replaceChildren(list);
        stateEl.replaceChildren(detail);
        stateEl.hidden = false;
        bodyEl.hidden = true;
      };
      if (incUnreadReason && !INCIDENTS.length) {
        if (countEl) countEl.textContent = "";
        none(
          parts.state("unavailable", { title: opsTx("목록을 불러오지 못했습니다", "The list could not be loaded") }),
          parts.state("error", {
            title: opsTx("장애 기록을 불러오지 못했습니다", "The incidents could not be loaded"),
            text: opsTx("장애가 없다는 뜻이 아닙니다. 연결을 확인한 뒤 다시 시도하세요.", "This does not mean that there are none. Check the connection and try again."),
            onRetry: () => { opsPanelFetchedAt.delete("incidents"); return probeActivePanelApi("incidents", { force: true }); },
          })
        );
        return;
      }
      if (!hydratedPanels.has("incidents") && !INCIDENTS.length) {
        if (countEl) countEl.textContent = "";
        none(parts.loading(6), parts.loading(5));
        return;
      }
      const rows = filteredIncidents();
      if (countEl) countEl.textContent = rows.length === INCIDENTS.length ? incCount(rows.length) : opsTx(`${INCIDENTS.length}건 중 ${rows.length}건`, `${rows.length} of ${INCIDENTS.length}`);
      if (rows.length && !rows.some((r) => r.id === selectedIncId)) selectedIncId = rows[0].id;
      // A filter that hides the linked incident shows another one, so the address must name that one.
      if (rows.length && activePanelId() === "incidents" && isHiddenLinkedIncident(window.fdaiV1Selection?.getSelectedItem?.(), INCIDENTS, rows)) reflectSelectedItemUrl(selectedIncId);
      renderIncidentList(rows);
      const cur = rows.find((r) => r.id === selectedIncId);
      if (!cur) {
        stateEl.replaceChildren(INCIDENTS.length
          ? parts.state("empty", { title: opsTx("고른 장애가 없습니다", "No incident chosen"), text: opsTx("왼쪽에서 조건을 바꾸거나 전체 보기를 누르세요.", "Change the filters on the left or show all.") })
          : parts.state("empty", { title: opsTx("지금은 장애가 없습니다", "There is no incident now"), text: opsTx("새 장애를 찾으면 여기에 표시합니다. 직접 등록할 수도 있습니다.", "A new incident will show up here. You can also register one yourself.") }));
        stateEl.hidden = false;
        bodyEl.hidden = true;
        return;
      }
      stateEl.hidden = true;
      bodyEl.hidden = false;
      renderIncidentCase(cur, bodyEl);
    }

    /** What the screen offers for one incident: plan, texts and which actions make sense. */
    function incidentContext(cur) {
      const liteOps = isLiteOpsMode();
      const plan = opsPlanForEdition(buildIncidentRemediationPlan(cur), liteOps);
      // Lite has no approval queue: a stored approval link must not surface approval controls.
      const linkedApproval = liteOps ? null : cur.linkedHil;
      return {
        liteOps, plan, linkedApproval,
        // A record that became a finding is closed, but its violation still needs a fix.
        done: !cur.isReclassified && cur.tone === "live",
        guide: plan.inspectOnly ? opsInspectOnlyTexts(cur, liteOps) : cur,
        // Only what the executor can do on this resource can be asked for.
        askable: liteOps || linkedApproval ? [] : (cur.executableActions || []).filter((action) => OPS_ACTION_NAMES[action]),
      };
    }

    function incidentLinks(cur) {
      const off = (id) => Boolean(window.fdaiIsPanelDisabled?.(id));
      const about = cur.correlationId || cur.id;
      return [
        off("rca") ? null : { label: opsTx("원인 분석 보기", "Open the cause analysis"), href: buildPanelItemUrl("rca", about) },
        off("trace") ? null : { label: opsTx("처리 단계 보기", "Open the trace"), href: buildPanelItemUrl("trace", about) },
        off("audit") ? null : { label: opsTx("감사 기록 보기", "Open audit records"), href: buildSafeAuditHref(cur.lastSeq ? `audit-${cur.lastSeq}` : about, cur.rawResource || cur.id) },
        off("ontology") ? null : { label: opsTx("연결된 리소스 보기", "Open connected resources"), href: buildPanelItemUrl("ontology", cur.rawResource || cur.id) },
      ].filter(Boolean);
    }

    function openApprovalOf(id) {
      window.FdaiParts.drawer.closeThen(() => {
        selectedHilId = id;
        renderHilQueue();
        if (window.fdaiNavigatePanel) window.fdaiNavigatePanel("hil-queue");
        else location.hash = "tab=hil-queue";
        window.setTimeout(() => {
          reflectSelectedItemUrl(id);
          applyDeepLinkSelection("hil-queue", id);
        }, 40);
      });
    }

    let incDrawerPart = "";
    /** Everything opened for one incident shares its id, so another part of it has to start at its top. */
    function openIncidentPart(view, trigger) {
      const part = [view.id, view.title, view.context.observed_at].join("|");
      if (part !== incDrawerPart) document.querySelector("#fdaiDrawerPanel .drawer-body")?.scrollTo(0, 0);
      incDrawerPart = part;
      return window.FdaiParts.drawer.open(view, trigger);
    }

    /** Drawer with everything about the chosen incident on one page. */
    function openIncidentDrawer(cur, trigger) {
      const ctx = incidentContext(cur);
      const links = incidentLinks(cur);
      if (ctx.linkedApproval) links.unshift({ label: opsTx("연결된 승인 요청 열기", "Open the linked approval request"), onClick: () => openApprovalOf(ctx.linkedApproval) });
      const view = opsIncidentView(cur, { plan: ctx.plan, links });
      const acts = opsIncidentActs(cur.openedSummary);
      if (acts) view.sections = [{ title: opsTx("확인된 행동", "What was done"), list: acts.list.map((act) => ({ name: act.name, sub: act.place, onOpen: () => openIncidentAct(cur, act, acts.actor) })) }, ...view.sections];
      openIncidentPart({
        ...view,
        id: cur.id,
        flow: (cur.timeline || []).slice(-8).map((ev, i, all) => ({ title: ev.title, text: ev.actor, time: ev.time, current: i === all.length - 1 && incOpen(cur) })),
        context: { entity_kind: "incident", observed_at: cur.openedMs ? new Date(cur.openedMs).toISOString() : "", raw_reason: cur.openedSummary || cur.title },
        ask: opsTx(`장애 ${cur.id} (${cur.title})의 원인 근거와 권장 대응 절차를 쉽게 요약해 줘.`, `Explain incident ${cur.id} (${cur.title}) in simple words: the evidence for its cause and what to do.`),
      }, trigger || true);
    }

    /** Drawer of one recorded action of an account, such as a role that it assigned. */
    function openIncidentAct(cur, act, actor) {
      openIncidentPart({
        id: cur.id,
        title: act.name,
        badge: { text: act.stage, tone: "sec" },
        meta: cur.title,
        summary: opsTx(`${actor} 계정이 한 일입니다.`, `The account ${actor} did this.`),
        targets: [{ name: act.place || opsTx("이름 없음", "Unnamed"), type: act.type, ref: act.resource, sub: act.group }],
        facts: [
          [opsTx("한 계정", "Account"), actor],
          [opsTx("확인한 때", "Found at"), opsWhen(cur.openedMs, cur.time)],
          [opsTx("행동 시각", "Time of the action"), "", opsTx("장애 기록에는 각 행동의 시각이 없습니다", "The incident does not hold the time of each action")],
        ],
        next: { text: opsTx("이 계정의 주인에게 직접 한 일인지 물어보세요. 아니라면 계정의 권한부터 거두세요.", "Ask the owner of the account whether they did this. If not, remove its access first."), links: incidentLinks(cur) },
        refs: [[opsTx("Azure 작업 이름", "Azure operation"), act.operation], [opsTx("대상 리소스 ID", "Resource ID"), act.resource], [opsTx("장애 번호", "Incident number"), cur.id]],
        context: { entity_kind: "incident", event_type: act.operation, actor, observed_at: "", raw_reason: [act.name, act.place].filter(Boolean).join(" · ") },
        ask: opsTx(`장애 ${cur.id}에서 '${act.name}' 행동이 왜 위험한지, 무엇을 확인해야 하는지 알려 줘.`, `For incident ${cur.id}, explain why the action "${act.name}" is risky and what to check.`),
      }, true);
    }

    /** Drawer of one entry of the record of this incident. */
    function openIncidentEvent(cur, ev, trigger) {
      const target = opsIncidentTarget(cur);
      openIncidentPart({
        id: cur.id,
        title: ev.title,
        badge: { text: ev.catLabel || opsTx("기록", "Record"), tone: ev.tone === "live" ? "live" : ev.tone === "human" ? "human" : "neutral" },
        meta: cur.title,
        summary: ev.detail && ev.detail !== ev.title ? ev.detail : opsTx("이 기록에는 더 자세한 설명이 없습니다.", "This record holds no further description."),
        targets: target.name ? [target] : [],
        facts: [
          [opsTx("기록 시각", "Recorded at"), ev.time],
          [opsTx("기록한 쪽", "Recorded by"), ev.actor],
          [opsTx("기록된 상태", "Recorded state"), ev.state, opsTx("이 기록에는 상태가 없습니다", "This record holds no state")],
          [opsTx("실행 방식", "Mode"), ev.mode, opsTx("사람이 남긴 기록입니다", "A person made this record")],
        ],
        flow: (cur.timeline || []).slice(-8).map((x) => ({ title: x.title, text: x.actor, time: x.time, current: x === ev })),
        next: { text: incidentSteps(cur, incidentContext(cur))[0], links: incidentLinks(cur) },
        refs: [[opsTx("장애 번호", "Incident number"), cur.id], [opsTx("감사 기록 번호", "Audit record"), ev.seq ? `#${ev.seq}` : ""], [opsTx("관련 기록", "Related record"), String(ev.artifact || "").replace(/^(?:correlation_id|key)=/, "")]],
        context: { entity_kind: "incident", audit_seq: ev.seq, event_type: ev.kind, actor: ev.actor, observed_at: ev.at ? new Date(ev.at).toISOString() : "", raw_reason: ev.detail || ev.title },
        ask: opsTx(`장애 ${cur.id}의 '${ev.title}' 기록이 무슨 뜻인지 설명해 줘.`, `Explain what the record "${ev.title}" of incident ${cur.id} means.`),
      }, trigger);
    }

    /** What to do now, most important first. */
    function incidentSteps(cur, ctx) {
      const words = incidentWords(cur.openedTitle);
      if (ctx.done) {
        const end = opsTx(...(OPS_INCIDENT_ENDINGS[cur.ending] || OPS_INCIDENT_ENDINGS.unknown).next);
        return cur.ending === "provider" ? [opsTx("멈춘 동안 실패한 작업이 있으면 다시 실행하세요.", "Rerun any work that failed while it was down."), end] : [end];
      }
      if (ctx.linkedApproval) return [opsTx("연결된 승인 요청에서 진행할지 결정하세요.", "Decide on the linked approval request.")];
      return opsIncidentView(cur, { plan: ctx.plan, links: [], words }).next.steps;
    }

    function incidentReport(cur, ctx) {
      const target = opsIncidentTarget(cur);
      const none = opsTx("기록 없음", "No record");
      const open = opsIncidentView(cur, { plan: ctx.plan, links: [] });
      return [
        `[${ctx.done ? opsTx("사후 보고", "Follow-up report") : opsTx("상황 보고", "Status report")} · ${cur.id}] ${cur.title}`,
        "", `■ ${opsTx("요약", "Summary")}`, ...open.summary.filter(Boolean),
        "", `■ ${opsTx("확인된 사실", "Facts")}`,
        ...open.facts.filter(Boolean).map(([k, v]) => `- ${k}: ${v || none}`),
        `- ${opsTx("대상", "Affected")}: ${[target.name, target.sub].filter(Boolean).join(" · ") || none}`,
        ...(cur.metrics || []).map((m) => `- ${m.label}: ${m.val} (${m.th})`),
        "", `■ ${opsTx("원인", "Cause")}`, `- ${cur.causeAnalyzed ? cur.hypothesis : opsTx("원인을 분석한 기록이 없습니다.", "No cause analysis is on record.")}`,
        "", `■ ${opsTx("확인 목록", "Checklist")}`, ...(ctx.guide.checklist || []).map((c) => `- [${c.done ? "x" : " "}] ${opsTx(c.label, opsEnOf(c.label))}`),
        "", `■ ${opsTx("지금 할 일", "What to do now")}`, ...incidentSteps(cur, ctx).map((s) => `- ${s}`),
      ].join("\n");
    }

/* @include: operations/scripts/03c-incident-case.js */
