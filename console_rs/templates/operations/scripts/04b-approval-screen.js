// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    /* ---------------- 5. APPROVAL REQUESTS ----------------
       Requests that change something real come first and look different from practice questions.
       The list opens a drawer, and the decision is made there. */
    let hilSortMode = "ttl";
    let hilKind = "all";
    let hilPage = 1;
    const HIL_PAGE_SIZE = 12;
    /** Questions that wait behind this list: { total, real }, or null when nobody could count them. */
    let hilWaiting = null;
    /** What the server says about the signed-in person: { can_decide, role, sign_in }, or null when not known. */
    let hilDecider = null;
    // Why the queue has no measured rows yet. An unread queue must never look like an empty one.
    // Empty while the first answer is on its way.
    let hilUnreadReason = "";
    const hilUnread = () => !hydratedPanels.has("hil-queue") && !HIL_ITEMS.length;

    const HIL_FILTER_TEXT = {
      all: ["전체", "All"], pending: ["승인 대기", "Waiting"], urgent: ["15분 내 만료", "Ends within 15 min"], done: ["만료 · 완료", "Expired or done"],
    };
    const HIL_KIND_TEXT = { all: ["모든 종류", "All kinds"], real: ["실제로 반영", "Takes effect"], practice: ["연습 질문", "Practice"] };
    const HIL_SORT_TEXT = { ttl: ["정렬: 기한 빠른 순", "Sort: deadline"], urgency: ["정렬: 심각도 높은 순", "Sort: severity"] };

    /** Time until the deadline in short words. */
    function hilTimeLeft(minutes) {
      if (minutes <= 1) return opsTx("1분 이내", "Within 1 min");
      if (minutes < 60) return opsTx(`${minutes}분 남음`, `${minutes} min left`);
      const hours = Math.floor(minutes / 60);
      if (hours < 24) return opsTx(`${hours}시간 ${minutes % 60}분 남음`, `${hours} h ${minutes % 60} min left`);
      return opsTx(`${Math.floor(hours / 24)}일 ${hours % 24}시간 남음`, `${Math.floor(hours / 24)} d ${hours % 24} h left`);
    }
    const hilDone = (it) => !it.pending || Boolean(hilDecisions[it.id]);
    const hilScoped = () => HIL_ITEMS.filter((it) => matchesSub(it.sub));
    const hilKindOf = (it) => (it.view.kindId === "practice" ? "practice" : "real");
    /** State of a request as the reader sees it, with the decision that was just recorded here. */
    function hilState(it) {
      const dec = hilDecisions[it.id];
      if (dec) return dec.kind === "approve" ? { text: opsTx("승인 기록됨", "Approval recorded"), tone: "live" } : { text: opsTx("거절 기록됨", "Rejection recorded"), tone: "sec" };
      return { text: opsTx(it.status, opsEnOf(it.status)), tone: it.pending ? "human" : it.tone };
    }

    function filteredHil() {
      const q = hilQuery.trim().toLowerCase();
      return HIL_ITEMS.filter((it) => {
        const done = hilDone(it);
        return matchesSub(it.sub)
          && (hilFilter === "all" || (hilFilter === "pending" && !done) || (hilFilter === "urgent" && !done && it.urgent) || (hilFilter === "done" && done))
          && (hilKind === "all" || hilKindOf(it) === hilKind)
          && (!q || `${it.id} ${it.rawKey} ${it.rawTarget} ${it.rawRuleId} ${it.title} ${it.view.place} ${it.view.action} ${it.sub}`.toLowerCase().includes(q))
          && matchesOpsQuery("hil-queue", it);
      }).sort((a, b) => {
        const ttl = (it) => (typeof it.ttlMin === "number" ? it.ttlMin : 9999999);
        return Number(hilDone(a)) - Number(hilDone(b))
          || (hilDone(a) ? 0 : Number(hilKindOf(a) === "practice") - Number(hilKindOf(b) === "practice"))
          || (hilSortMode === "urgency" ? a.sevRank - b.sevRank : 0)
          || ttl(a) - ttl(b);
      });
    }

    function syncHilCounts() {
      const scoped = hilScoped();
      const waiting = scoped.filter((it) => !hilDone(it));
      const urgent = waiting.filter((it) => it.urgent).length;
      const count = (n) => (hilUnread() ? NaN : n);
      opsPaintChips("data-hil-filter", hilFilter, HIL_FILTER_TEXT, { all: count(scoped.length), pending: count(waiting.length), urgent: count(urgent), done: count(scoped.length - waiting.length) });
      opsPaintChips("data-hil-kind", hilKind, HIL_KIND_TEXT, { practice: count(scoped.filter((it) => hilKindOf(it) === "practice").length), real: count(scoped.filter((it) => hilKindOf(it) === "real").length) });
      if (!hydratedPanels.has("hil-queue")) return;
      const total = typeof hilTotalCountFromDb === "number" && currentSub === "all" ? Math.max(hilTotalCountFromDb - Object.keys(hilDecisions).length, waiting.length) : waiting.length;
      setHubBadge("hubBadgeHilQueue", String(total), `승인 대기 ${total}건`);
      if (urgent > 0) {
        opsNotify(`hil-urgent:${urgent}`, "warning", "만료 임박 승인 요청 대기 중", `15분 내 만료 예정인 승인 요청이 ${urgent}건 있습니다.`, "/operations/hil-queue");
      }
    }

    /** "55건 중 12건" for the list head, with the open requests that the server did not send. */
    function hilCountText() {
      const all = hilScoped();
      const rows = filteredHil();
      const text = rows.length === all.length ? opsTx(`${all.length}건`, `${all.length}`) : opsTx(`${all.length}건 중 ${rows.length}건`, `${rows.length} of ${all.length}`);
      const loaded = all.filter((it) => it.pending).length;
      const unsent = currentSub === "all" && typeof hilTotalCountFromDb === "number" ? hilTotalCountFromDb - loaded : 0;
      return unsent > 0 ? opsTx(`${text} · 대기 ${unsent}건은 목록에 없음`, `${text} · ${unsent} waiting not listed`) : text;
    }

    function hilChoose(values) {
      if (values.filter) hilFilter = values.filter;
      if (values.kind) hilKind = values.kind;
      hilPage = 1;
      opsWriteUrl({ filter: hilFilter === "all" ? null : hilFilter, kind: hilKind === "all" ? null : hilKind });
      renderHilQueue();
    }

    /** Explains the questions that are not in the list yet. */
    function openHilWaiting(trigger) {
      const n = hilWaiting;
      return window.FdaiParts.drawer.open({
        title: opsTx("뒤에서 기다리는 질문", "Questions waiting behind the list"),
        badge: n ? { text: opsTx(`${n.total.toLocaleString()}건`, n.total.toLocaleString()), tone: n.real ? "sre" : "neutral" } : null,
        summary: [
          !n ? opsTx("기다리는 질문의 수를 불러오지 못했습니다. 없다는 뜻이 아닙니다.", "The number of waiting questions could not be read. This does not mean that there are none.")
            : n.total ? opsTx(`아직 이 목록에 없는 질문이 ${n.total.toLocaleString()}건 있습니다.`, `${n.total.toLocaleString()} questions are not in this list yet.`)
            : opsTx("기다리는 질문이 없습니다. 이 목록이 전부입니다.", "No question waits. This list has them all."),
          opsTx("FDAI는 한 번에 정해진 수만 묻습니다. 목록에서 결정하거나 기한이 지나 자리가 나면 다음 질문이 올라옵니다.", "FDAI asks only a limited number at a time. The next question appears when one here is decided or its time is over."),
        ],
        facts: n ? [
          [opsTx("실제 변경", "Real changes"), opsTx(`${n.real.toLocaleString()}건`, n.real.toLocaleString())],
          [opsTx("연습 질문", "Practice questions"), opsTx(`${(n.total - n.real).toLocaleString()}건`, (n.total - n.real).toLocaleString())],
          [opsTx("올라오는 순서", "Order"), opsTx("실제 변경이 연습보다 먼저, 그다음 심각한 순서", "Real changes before practice, then by severity")],
        ] : [],
        next: n && !n.total ? null : { text: opsTx("위에 있는 요청부터 결정하세요. 결정할수록 다음 질문이 올라옵니다.", "Decide the requests in the list first. Each decision makes room for the next question.") },
        context: { source_domain: "operations", source_panel: "hil-queue", entity_kind: "hil_approval" },
      }, trigger || true);
    }

    function renderHilFigures() {
      const host = document.getElementById("hilFigures");
      if (!host) return;
      const read = !hilUnread();
      const open = hilScoped().filter((it) => !hilDone(it));
      const real = open.filter((it) => hilKindOf(it) === "real");
      const soon = open.filter((it) => typeof it.ttlMin === "number").sort((a, b) => a.ttlMin - b.ttlMin)[0];
      const n = hilWaiting;
      const one = opsTx("건", "");
      host.replaceChildren(...window.FdaiParts.figures([
        {
          label: opsTx("실제로 반영되는 요청", "Requests that take effect"), value: read ? real.length : null, unit: one, alert: real.length > 0,
          note: !read ? "" : real.length ? opsTx("승인하면 결과가 실제로 남습니다", "An approval has a real effect") : opsTx("지금은 없습니다", "None right now"),
          onOpen: () => hilChoose({ filter: "pending", kind: "real" }),
        },
        {
          label: opsTx("연습 질문", "Practice questions"), value: read ? open.length - real.length : null, unit: one,
          note: opsTx("승인해도 리소스는 그대로입니다", "An approval changes no resource"),
          onOpen: () => hilChoose({ filter: "pending", kind: "practice" }),
        },
        {
          label: opsTx("뒤에서 기다리는 질문", "Waiting behind the list"), value: read && n ? n.total : null, unit: one, alert: Boolean(n?.real),
          note: !read ? "" : !n ? opsTx("수를 불러오지 못했습니다", "Could not be counted") : n.real ? opsTx(`실제 변경 ${n.real.toLocaleString()}건 포함`, `${n.real.toLocaleString()} real changes among them`) : n.total ? opsTx("모두 연습 질문입니다", "All are practice questions") : opsTx("이 목록이 전부입니다", "The list has them all"),
          onOpen: (node) => openHilWaiting(node),
        },
        {
          label: opsTx("가장 빠른 기한", "Next deadline"), value: soon ? hilTimeLeft(soon.ttlMin) : read ? opsTx("없음", "None") : null, alert: Boolean(soon?.urgent),
          note: soon ? soon.view.place : "",
          ...(soon ? { onOpen: (node) => openHilItem(soon, node) } : {}),
        },
      ]).children);
    }

    function hilRow(it) {
      const v = it.view;
      const done = hilDone(it);
      const state = hilState(it);
      const label = (ko, en) => ({ attrs: { "data-label": opsTx(ko, en) } });
      const why = v.rule || v.because || v.why[0];
      const row = domEl("tr", { className: done ? "is-done" : "", attrs: { "data-hil-id": it.id, title: it.rawTarget || v.place } },
        domEl("td", { className: "ops-cell-main" },
          domEl("div", { className: "ops-cell-res" }, mkIcon(safeIcon(it.icon, "/azure-icons/resource-graph.svg"), "ops-ico-sm"),
            domEl("div", null, domEl("strong", { text: v.place }), domEl("small", { text: [v.action, v.type].filter(Boolean).join(" · ") }), v.frozen && !done ? domEl("small", { className: "chg-warn", text: v.heldByWork ? opsTx("다른 사람이 작업 중 · 소유자 승인 필요", "Work in progress · needs an owner") : opsTx("동결 기간 · 소유자 승인 필요", "Freeze · needs an owner") }) : null))),
        domEl("td", label("종류", "Kind"), window.FdaiParts.badge(opsTx(...v.kind.label), v.kind.tone)),
        domEl("td", { ...label("이유", "Reason"), className: "hil-why", text: why || opsTx("기록 없음", "Not recorded") }),
        domEl("td", { ...label("심각도", "Severity"), text: v.severity || opsTx("기록 없음", "Not recorded") }),
        domEl("td", { ...label("상태", "State"), className: "ops-cell-time" },
          done || typeof it.ttlMin !== "number"
            ? mkStatusInline(state.tone, state.text, true)
            : domEl("span", { className: `ops-ttl-txt${it.urgent ? " is-urgent" : ""}`, attrs: { title: formatEventClockWithDate(it.expiresAt) }, text: hilTimeLeft(it.ttlMin) }))
      );
      return window.FdaiParts.drawer.bindRow(row, (node) => openHilItem(it, node));
    }

    function hilResetFilters() {
      hilQuery = "";
      const inp = document.getElementById("hilSearchInput");
      if (inp) inp.value = "";
      document.getElementById("hilSearchClear")?.setAttribute("hidden", "");
      if (typeof writeOpsQueryFilters === "function") writeOpsQueryFilters("hil-queue", { severity: "", status: "", scope: "", q: "" });
      hilChoose({ filter: "all", kind: "all" });
    }

    function renderHilQueue() {
      const body = document.getElementById("hilListBody");
      const state = document.getElementById("hilState");
      const wrap = document.getElementById("hilTableWrap");
      const count = document.getElementById("hilListCount");
      const pager = document.getElementById("hilPager");
      if (!body || !state || !wrap) return;
      if (!window.FdaiParts) { document.addEventListener("DOMContentLoaded", renderHilQueue, { once: true }); return; }
      const parts = window.FdaiParts;
      syncHilCounts();
      renderHilFigures();
      const sortBtn = document.getElementById("hilSortToggleBtn");
      if (sortBtn) sortBtn.textContent = opsTx(...HIL_SORT_TEXT[hilSortMode]);
      const blank = (node) => {
        wrap.hidden = true;
        body.replaceChildren();
        pager?.replaceChildren();
        state.replaceChildren(node);
        if (count) count.textContent = "";
      };
      if (hilUnread()) {
        return blank(!hilUnreadReason
          ? parts.loading(6, opsTx("승인 요청을 읽는 중", "Reading the approval requests"))
          : opsUnreadState("hil-queue", opsTx("승인 요청을 불러오지 못했습니다", "The approval requests could not be read")));
      }
      const rows = filteredHil();
      if (!rows.length) {
        if (!hilScoped().length) {
          return blank(parts.state("empty", { title: opsTx("지금은 승인 요청이 없습니다", "There is no approval request now"), text: opsTx("사람이 결정해야 할 변경이 생기면 여기에 표시합니다.", "A change that needs a person will show up here.") }));
        }
        const none = parts.state("empty", { title: opsTx("조건에 맞는 요청이 없습니다", "No request matches") });
        none.append(parts.button({ label: opsTx("필터 초기화", "Reset filters"), onClick: hilResetFilters }));
        return blank(none);
      }
      const focusId = document.activeElement?.closest?.("#hilListBody [data-hil-id]")?.getAttribute("data-hil-id");
      state.replaceChildren();
      wrap.hidden = false;
      hilPage = Math.min(Math.max(1, hilPage), Math.ceil(rows.length / HIL_PAGE_SIZE));
      const start = (hilPage - 1) * HIL_PAGE_SIZE;
      if (count) count.textContent = hilCountText();
      body.replaceChildren(...rows.slice(start, start + HIL_PAGE_SIZE).map(hilRow));
      pager?.replaceChildren(...(rows.length > HIL_PAGE_SIZE ? [buildTablePager(rows.length, HIL_PAGE_SIZE, hilPage, (next) => { hilPage = next; renderHilQueue(); })] : []));
      if (focusId) body.querySelector(`[data-hil-id="${CSS.escape(focusId)}"]`)?.focus({ preventScroll: true });
    }

    /** The page of the list that holds this request. */
    function showHilPageOf(id) {
      const at = filteredHil().findIndex((it) => it.id === id);
      if (at >= 0) hilPage = Math.floor(at / HIL_PAGE_SIZE) + 1;
    }

    function hilReport(it) {
      const v = it.view;
      const none = opsTx("기록 없음", "Not recorded");
      return [
        `[${opsTx("승인 요청 보고", "Approval request")} · ${it.id}] ${v.place} · ${v.action}`,
        "", `■ ${opsTx("요약", "Summary")}`, ...v.summary,
        `- ${opsTx("상태", "State")}: ${hilState(it).text}${!hilDone(it) && typeof it.ttlMin === "number" ? ` · ${hilTimeLeft(it.ttlMin)}` : ""}`,
        `- ${opsTx("종류", "Kind")}: ${opsTx(...v.kind.label)}`,
        "", `■ ${opsTx("내용", "Details")}`, ...v.facts.map(([k, val]) => `- ${k}: ${val || none}`),
        ...(v.why.length ? ["", `■ ${opsTx("요청한 이유", "Why it was asked")}`, ...v.why.map((s) => `- ${s}`)] : []),
        ...(v.choices.length ? ["", `■ ${opsTx("선택지 비교", "What each decision does")}`, ...v.choices.map((c) => `- ${c.name}: ${c.sub}`)] : []),
        "", `■ ${opsTx("안전장치", "Safeguards")}`, ...v.safeguards.map((s) => `- ${s.name}: ${s.sub}`),
        "", `${opsTx("주소", "Link")}: ${new URL(buildPanelItemUrl("hil-queue", it.id), location.origin).href}`,
      ].join("\n");
    }

    async function hilCopy(btn, value, name) {
      try {
        if (typeof window.fdaiCopyText === "function") await window.fdaiCopyText(value, name);
        else await navigator.clipboard.writeText(value);
        flashBtnFeedback(btn, opsTx("복사됨 ✓", "Copied ✓"), 1500);
      } catch (_err) {
        window.__fdaiReportDiag?.("operations", _err);
        showToast(opsTx("복사하지 못했습니다. 브라우저의 클립보드 권한을 확인하세요.", "Could not copy. Check the clipboard permission of the browser."));
      }
    }

    /** Why this person cannot decide and what to do about it, or null when nothing speaks against it. */
    function hilNoRole() {
      if (hilDecider?.can_decide !== false) return null;
      const role = { Contributor: ["엔지니어", "Contributor"], Reader: ["조회자", "Reader"] }[hilDecider.role];
      const link = window.fdaiIsPanelDisabled?.("settings-iam") ? null : domEl("a", { text: opsTx("내 역할 보기", "See my role"), attrs: { href: "/settings/iam", "data-action-surface": "navigate" } });
      return domEl("p", { className: "hil-warn", id: "hilNoRole" },
        domEl("strong", { text: role ? opsTx(`지금 역할은 ${role[0]}라서 결정할 수 없습니다.`, `Your role is ${role[1]}, so you cannot decide.`) : opsTx("승인할 수 있는 역할이 없습니다.", "You have no role that can approve.") }), " ",
        hilDecider.sign_in === "local"
          ? opsTx("이 컴퓨터의 콘솔은 az login 계정을 씁니다. 운영 서비스 설정에서 이 계정의 역할을 소유자로 바꿔야 합니다.", "This local Console uses the az login account. Set the role of that account to owner in the operator service.")
          : opsTx("관리자가 Entra에서 승인자나 소유자 역할을 준 뒤 다시 로그인하세요.", "Ask an administrator to give you the Approver or Owner role in Entra, then sign in again."), " ", link);
    }

    /** Reads the request again until its checks are done, as long as the drawer shows it, and then offers the approval. */
    function hilWatchChecks(cur, form, tries = 0) {
      window.setTimeout(async () => {
        if (!form.isConnected || tries > 40) return;
        if (!document.hidden && !form.contains(document.activeElement)) {
          await probeActivePanelApi("hil-queue", { force: true, fresh: true });
          const now = HIL_ITEMS.find((it) => it.id === cur.id);
          if (form.isConnected && now && !now.view.checking) return openHilItem(now, true);
        }
        hilWatchChecks(cur, form, tries + 1);
      }, tries < 10 ? 3000 : 15000);
    }

    /** The decision, kept in sight at the bottom of the drawer. The reason is optional. Nothing is sent before a second confirmation. */
    function hilDecisionForm(cur) {
      const v = cur.view;
      const practice = v.kindId === "practice";
      const missing = v.safeguards.filter((s) => s.check).map((s) => s.name);
      const noRole = hilNoRole();
      const input = domEl("textarea", { className: "chat-textarea", id: "hilReasonInput", attrs: {
        rows: "1", maxlength: "2000", "aria-label": opsTx("결정한 이유 (선택)", "Reason for the decision (optional)"),
        placeholder: opsTx("이유 (선택)", "Reason (optional)"),
      } });
      const approveBtn = domEl("button", { type: "button", className: "cs-btn cs-btn-accent", id: "hilApproveBtn", attrs: { "data-action-surface": "modal", "data-action-risk": "write" } });
      const rejectBtn = domEl("button", { type: "button", className: "cs-btn", id: "hilRejectBtn", attrs: { "data-action-surface": "modal", "data-action-risk": "write" } });
      if (noRole) [approveBtn, rejectBtn].forEach((btn) => btn.setAttribute("aria-describedby", "hilNoRole"));
      const form = domEl("form", { className: "hil-form", id: "hilDecisionSection", attrs: { "aria-label": opsTx("결정", "Decision") }, on: { submit: (ev) => ev.preventDefault() } },
        noRole || (v.checking ? null : missing.length && !practice ? domEl("p", { className: "hil-warn", text: opsTx(`기록되지 않은 안전장치가 있습니다: ${missing.join(", ")}. 먼저 확인하세요.`, `Some safeguards are not recorded: ${missing.join(", ")}. Check them first.`) }) : null),
        v.frozen && !noRole ? domEl("p", { className: "hil-warn", text: v.heldByWork ? opsTx("다른 사람이 이 리소스에서 작업하고 있습니다. 소유자가 승인하면 지금 실행되고, 승인한 사람이 기록에 남습니다. 급하지 않으면 작업이 끝난 뒤 결정하세요.", "Somebody works on this resource. If an owner approves, it runs now and the record names that person. If it can wait, decide after the work.") : opsTx("동결 기간입니다. 소유자가 승인하면 지금 실행되고, 승인한 사람이 기록에 남습니다. 급하지 않으면 동결이 끝난 뒤 결정하세요.", "A freeze is active. If an owner approves, it runs now and the record names that person. If it can wait, decide after the freeze.") }) : null,
        domEl("div", { className: "hil-form-row" }, noRole ? null : input, rejectBtn, approveBtn)
      );
      let hilDecisionInFlight = false;
      const paint = (busyKind = "") => {
        rejectBtn.disabled = Boolean(busyKind || noRole);
        approveBtn.disabled = rejectBtn.disabled || v.checking;
        approveBtn.textContent = busyKind === "approve" ? opsTx("승인 기록 중", "Recording") : practice ? opsTx("승인 (연습)", "Approve (practice)") : opsTx("승인", "Approve");
        rejectBtn.textContent = busyKind === "reject" ? opsTx("거절 기록 중", "Recording") : opsTx("거절", "Reject");
      };
      setOpsActionHint(approveBtn, "write", practice ? opsTx("연습 질문의 답을 기록합니다. 리소스는 바뀌지 않습니다.", "Records the answer to a practice question. No resource changes.") : opsTx("승인을 기록합니다. 승인된 범위의 조치가 실행될 수 있습니다.", "Records the approval. The approved action may then run."));
      setOpsActionHint(rejectBtn, "write", opsTx("거절을 기록하고 이 요청의 실행을 막습니다.", "Records the rejection and blocks this request."));
      const recordDecision = async (kind) => {
        if (hilDecisionInFlight) return;
        const reason = input.value.replace(/\s+/g, " ").trim(); // a line break is refused by the server
        if (!await confirmOpsAction({
          button: kind === "approve" ? approveBtn : rejectBtn,
          target: `${v.place} · ${v.action}`,
          impact: kind === "approve" ? `${opsTx("승인을 기록합니다.", "Records the approval.")} ${opsTx(...v.kind.say)}` : opsTx("거절을 기록하고 이 요청의 실행을 막습니다.", "Records the rejection and blocks this request."),
          reason, snapshot: () => JSON.stringify([cur.id, input.value.trim(), kind]),
        })) return paint();
        if (hilDecisionInFlight) return;
        hilDecisionInFlight = true;
        opsSetBusy(form, true);
        paint(kind);
        try {
          const live = window.fdaiV1Live;
          if (typeof live?.fetchJson !== "function") throw new Error("Live request client unavailable");
          const res = await live.fetchJson("/api/v1/operations/hil-queue/decision", {
            method: "POST",
            headers: { "Content-Type": "application/json", Accept: "application/json" },
            body: JSON.stringify({ approval_id: cur.id, decision: kind, reason }),
          });
          if (!res.ok || !res.data?.recorded) {
            showToast(opsTx(...opsDecisionRefused(res.status, res.data?.error)));
            return;
          }
          hilDecisions[cur.id] = { kind, reason };
          opsPushActivity("hil_decision", `${cur.id} ${kind === "approve" ? "승인" : "거절"}`);
          showToast(kind === "approve" ? opsTx("승인을 운영 이력에 기록했습니다.", "The approval is in the audit log.") : opsTx("거절을 운영 이력에 기록했습니다.", "The rejection is in the audit log."));
          renderHilQueue();
          if (form.isConnected) openHilItem(cur, true);
          opsPanelFetchedAt.delete("hil-queue");
          probeActivePanelApi("hil-queue", { force: true });
          probeSummaryForBadges();
        } catch (_err) {
          window.__fdaiReportDiag?.("operations", _err);
          showToast(opsTx("결정이 저장되었는지 확인하지 못했습니다. 운영 이력에서 확인하세요.", "It is not known whether the decision was stored. Check the audit log."));
        } finally {
          hilDecisionInFlight = false;
          opsSetBusy(form, false);
          paint();
        }
      };
      if (v.checking) hilWatchChecks(cur, form);
      approveBtn.addEventListener("click", () => recordDecision("approve"));
      rejectBtn.addEventListener("click", () => recordDecision("reject"));
      paint();
      return form;
    }

    function openLinkedIncident(id) {
      window.FdaiParts.drawer.closeThen(() => {
        selectedIncId = id;
        if (window.fdaiNavigatePanel) window.fdaiNavigatePanel("incidents");
        else location.hash = "tab=incidents";
        window.setTimeout(() => {
          reflectSelectedItemUrl(id);
          applyDeepLinkSelection("incidents", id);
        }, 40);
      });
    }

    /** Drawer of one request: what it is, what a decision does, the decision, and what is on record. */
    function openHilItem(cur, trigger) {
      const v = cur.view;
      const waiting = !hilDone(cur);
      const dec = hilDecisions[cur.id] ? { decision: hilDecisions[cur.id].kind, reason: hilDecisions[cur.id].reason } : waiting ? null : cur.localDecision;
      const state = hilState(cur);
      selectedHilId = cur.id;
      clearDeepLinkNotFound("hil-queue");
      const off = (id) => Boolean(window.fdaiIsPanelDisabled?.(id));
      const quiet = (label, run) => domEl("button", { type: "button", className: "cs-btn", text: label, attrs: { "data-no-float-open": "true", "data-action-surface": "copy" }, on: { click: (ev) => run(ev.currentTarget) } });
      const target = String(cur.rawTarget || v.place || "").trim();
      const said = v.summary;
      return window.FdaiParts.drawer.open({
        id: cur.id,
        part: dec ? "decided" : "",
        title: `${v.place} · ${v.action}`,
        badge: { text: opsTx(...v.kind.label), tone: v.kind.tone },
        meta: waiting && typeof cur.ttlMin === "number" ? hilTimeLeft(cur.ttlMin) : state.text,
        summary: hilDecisions[cur.id]
          ? [hilDecisions[cur.id].kind === "approve" ? opsTx("이 요청을 승인했습니다.", "You approved this request.") : opsTx("이 요청을 거절했습니다. 이 요청은 실행되지 않습니다.", "You rejected this request. It will not run.")]
          : said,
        targets: [{ name: v.place, ref: target, icon: safeIcon(cur.icon, "/azure-icons/resource-graph.svg"), sub: v.type }],
        facts: v.facts,
        sections: [
          dec && dec.decision ? { title: opsTx("기록된 결정", "Recorded decision"), facts: [
            [opsTx("결정", "Decision"), dec.decision === "approve" ? opsTx("승인", "Approved") : opsTx("거절", "Rejected")],
            [opsTx("이유", "Reason"), dec.reason, opsTx("이유를 적지 않았습니다", "No reason was given")],
            [opsTx("결정한 사람", "Decided by"), dec.actor_name || (dec.actor && hActor(dec.actor)) || (hilDecisions[cur.id] ? opsTx("나", "You") : ""), opsTx("이름이 기록되지 않았습니다", "No name was recorded")],
            [opsTx("결정 시각", "Decided at"), dec.recorded_at ? formatEventClockWithDate(dec.recorded_at) : hilDecisions[cur.id] ? opsTx("방금", "Just now") : "", opsTx("시각이 기록되지 않았습니다", "No time was recorded")],
          ] } : null,
          v.why.length ? { title: opsTx("요청한 이유", "Why it was asked"), node: domEl("ul", { className: "ov-dr-steps" }, ...v.why.map((s) => domEl("li", { text: s }))) } : { title: opsTx("요청한 이유", "Why it was asked"), empty: opsTx("이유가 기록되지 않았습니다.", "No reason was recorded.") },
          waiting ? { title: opsTx("선택지 비교", "What each decision does"), list: v.choices } : null,
          { title: opsTx("안전장치", "Safeguards"), count: opsTx(`${v.safeguards.length}개 중 ${v.safeguards.filter((s) => !s.missing).length}개 기록됨`, `${v.safeguards.filter((s) => !s.missing).length} of ${v.safeguards.length} recorded`), list: v.safeguards.map(({ name, sub, badge }) => ({ name, sub, badge })) },
          v.resources.length ? { title: opsTx("함께 만드는 리소스", "Resources it creates"), count: String(v.resources.length), list: v.resources.map((x) => ({ name: x.resource_id, sub: x.resource_kind })) } : null,
          { title: opsTx("남기기", "Keep"), node: opsToolRow(
            quiet(opsTx("결정 보고서 복사", "Copy report"), (btn) => hilCopy(btn, hilReport(cur), "승인 요청 보고서")),
            quiet(opsTx("링크 복사", "Copy link"), (btn) => hilCopy(btn, new URL(buildPanelItemUrl("hil-queue", cur.id), location.origin).href, "링크")),
            quiet(opsTx("요청 번호 복사", "Copy request ID"), (btn) => hilCopy(btn, String(cur.id), "요청 번호")),
            target ? quiet(opsTx("대상 리소스 복사", "Copy target ID"), (btn) => hilCopy(btn, target, "대상 리소스")) : null
          ) },
        ].filter(Boolean),
        foot: waiting ? hilDecisionForm(cur) : null,
        next: {
          text: waiting && v.checking ? opsTx("확인이 끝날 때까지 기다리세요. 이 화면이 스스로 바뀝니다.", "Wait until the checks are done. This page updates itself.")
            : waiting ? opsTx("바뀌는 내용과 안전장치를 확인한 뒤 아래에서 승인하거나 거절하세요.", "Check the change and the safeguards, then approve or reject it below.")
            : v.steps.length ? "" : opsTx("할 일은 없습니다.", "Nothing needs to be done."),
          steps: hilDecisions[cur.id] ? [] : v.steps,
          links: [
            cur.linkedInc && !off("incidents") ? { label: opsTx("관련 장애 열기", "Open the related incident"), onClick: () => openLinkedIncident(cur.linkedInc) } : null,
            cur.expired && v.rule && !off("configuration-baselines") ? { label: opsTx("현재 위반 상태 보기", "Open the current violation"), href: "/operations/configuration-baselines" } : null,
            cur.rawTarget && v.kindId !== "rule" && !off("ontology") ? { label: opsTx("연결 리소스 영향", "Connected resources"), href: buildPanelItemUrl("ontology", cur.rawTarget) } : null,
            off("trace") ? null : { label: opsTx("실행 추적", "Trace"), href: buildPanelItemUrl("trace", cur.rawCorrelationId || cur.id) },
            off("audit") ? null : { label: opsTx("운영 이력", "Audit log"), href: buildSafeAuditHref(cur.auditSeq ? `audit-${cur.auditSeq}` : cur.rawCorrelationId || cur.id, cur.rawTarget || cur.id) },
          ].filter(Boolean),
        },
        refs: [...v.refs, [opsTx("중복 실행 방지 키", "Idempotency key"), cur.rawIdempotencyKey]],
        context: {
          source_domain: "operations", source_panel: "hil-queue", entity_kind: "hil_approval",
          event_type: cur.rawAction, actor: String(cur.raw?.submitter_oid || ""), observed_at: String(cur.raw?.parked_at || cur.raw?.updated_at || ""), raw_reason: v.why.join(" ") || v.action,
        },
        ask: opsTx(`${v.place}에 '${v.action}' 조치를 해 달라는 승인 요청의 영향과 안전장치를 쉽게 설명해 줘.`, `Explain the impact and the safeguards of the approval request "${v.action}" on ${v.place} in simple words.`),
      }, trigger);
    }

    document.querySelectorAll("[data-hil-filter]").forEach((chip) => chip.addEventListener("click", () => hilChoose({ filter: chip.getAttribute("data-hil-filter") || "all" })));
    document.querySelectorAll("[data-hil-kind]").forEach((chip) => chip.addEventListener("click", () => hilChoose({ kind: chip.getAttribute("data-hil-kind") || "all" })));
    const hilSearch = document.getElementById("hilSearchInput");
    const hilClear = document.getElementById("hilSearchClear");
    const hilSearchDebounced = opsDebounce(() => renderHilQueue(), 220);
    hilSearch?.addEventListener("input", () => {
      hilQuery = hilSearch.value || "";
      hilPage = 1;
      if (hilClear) hilClear.hidden = !hilQuery;
      hilSearchDebounced();
    });
    hilClear?.addEventListener("click", () => {
      if (hilSearch) { hilSearch.value = ""; hilSearch.focus(); }
      hilQuery = "";
      hilPage = 1;
      hilClear.hidden = true;
      renderHilQueue();
    });
    document.getElementById("hilExportJsonlBtn")?.addEventListener("click", (ev) => {
      opsExportJsonl(filteredHil().map((it) => ({ ...it.raw, kind: it.view.kindId, state: hilState(it).text })), "fdai-hil-queue.jsonl", ev.currentTarget);
    });
    document.getElementById("hilSortToggleBtn")?.addEventListener("click", () => {
      hilSortMode = hilSortMode === "ttl" ? "urgency" : "ttl";
      hilPage = 1;
      renderHilQueue();
    });
    opsArrowRows(document.getElementById("hilListBody"));

