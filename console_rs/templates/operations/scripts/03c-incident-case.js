// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    // Folded parts that the reader opened or closed. They stay that way while the screen refreshes.
    const incFolds = new Map();
    const INC_TL_FILTERS = { all: ["전체", "All"], observe: ["탐지", "Detection"], analyze: ["분석", "Analysis"], approval: ["사람이 한 일", "By people"], execute: ["조치", "Action"], verify: ["확인", "Check"] };
    const INC_MEMO_KINDS = { guidance: ["메모", "Note"], dev_exception: ["개발 환경 예외 요청", "Request an exception for development"], close: ["개발 환경 종결 요청", "Request to close (development)"] };

    const INC_DRAFT_FIELDS = ["incInterveneReason", "incInterveneAction", "incOwnerInput", "incTriageStatusSel", "incExemptDaysSel", "incAskSelect"];

    /** The screen refreshes by itself. Returns a function that puts back what the reader had typed, and the focus. */
    function incidentDraft(id, bodyEl) {
      const same = bodyEl.dataset.incDraftOf === id;
      const first = (node) => (node.tagName === "SELECT" ? [...node.options].find((o) => o.defaultSelected)?.value ?? node.options[0]?.value : node.defaultValue);
      const typed = same ? INC_DRAFT_FIELDS.map((key) => document.getElementById(key)).filter((node) => node && node.value !== first(node)).map((node) => [node.id, node.value]) : [];
      const active = same && bodyEl.contains(document.activeElement) ? document.activeElement : null;
      const focus = active?.id || "";
      const caret = active?.tagName === "INPUT" ? active.selectionStart : null;
      bodyEl.dataset.incDraftOf = id;
      return () => {
        typed.forEach(([key, value]) => { const node = document.getElementById(key); if (node) node.value = value; });
        const node = focus && document.getElementById(focus);
        if (!node) return;
        node.focus({ preventScroll: true });
        if (caret !== null) node.setSelectionRange(caret, caret);
      };
    }

    /** The exception that is in effect, until when, and the way to end it. */
    function exceptionNow(cur, btn, onEnd) {
      const line = incExceptionLine(cur);
      if (!line) return null;
      const ex = cur.exemption;
      return domEl("div", { className: "inc-field is-exception", id: "incExceptionNow" }, domEl("span", { text: line }), domEl("p", { className: "inc-note", text: incExceptionAlerts(ex) }),
        ex.mute_id ? btn("incExceptionEndBtn", opsTx("예외 끝내기", "End the exception"), { risk: "write", onClick: (ev) => onEnd(ev?.currentTarget) }) : null);
    }

    /** Draws the chosen incident: what happened, what to do, how to fix it, and its record. */
    function renderIncidentCase(cur, bodyEl) {
      const parts = window.FdaiParts;
      const ctx = incidentContext(cur);
      const { liteOps, plan, guide, askable, linkedApproval, done } = ctx;
      const target = opsIncidentTarget(cur);
      const view = opsIncidentView(cur, { plan, links: [] });
      const acts = opsIncidentActs(cur.openedSummary);
      const links = incidentLinks(cur);
      const allTl = Array.isArray(cur.timeline) ? cur.timeline : [];
      const tlKeys = Object.keys(INC_TL_FILTERS).filter((key) => key === "all" || allTl.some((ev) => ev.category === key));
      if (!tlKeys.includes(incTimelineFilter)) incTimelineFilter = "all";
      const tl = allTl.filter((ev) => incTimelineFilter === "all" || ev.category === incTimelineFilter);
      const shareUrl = new URL(buildPanelItemUrl("incidents", cur.id), location.origin).href;

      const btn = (id, label, opts = {}) => {
        const node = parts.button({ label, onClick: () => {}, ...opts });
        if (id) node.id = id;
        node.setAttribute("data-no-float-open", "true");
        if (opts.risk) node.setAttribute("data-action-risk", opts.risk);
        return node;
      };
      const sec = (title, ...kids) => domEl("section", null, title ? domEl("h4", { text: title }) : null, ...kids);
      const fold = (key, title, open, ...kids) => {
        const box = domEl("details", { className: "cs-disclosure", attrs: { "data-inc-fold": key } }, domEl("summary", null, domEl("span", { text: title })), domEl("div", { className: "disc-body" }, ...kids));
        box.open = incFolds.has(key) ? incFolds.get(key) : open;
        box.addEventListener("toggle", () => { if (box.isConnected) incFolds.set(key, box.open); });
        return box;
      };
      const showFold = (key, focusId) => {
        incFolds.set(key, true);
        const box = bodyEl.querySelector(`[data-inc-fold="${key}"]`);
        if (!box) return;
        box.open = true;
        box.scrollIntoView({ block: "nearest", behavior: window.matchMedia("(prefers-reduced-motion: reduce)").matches ? "auto" : "smooth" });
        document.getElementById(focusId)?.focus({ preventScroll: true });
      };
      const dl = (rows, cls = "inc-facts") => domEl("dl", { className: cls }, ...rows.filter(Boolean).map(([k, v, why]) => domEl("div", null, domEl("dt", { text: k }), domEl("dd", { text: String(v ?? "").trim() || `${opsTx("기록 없음", "No record")}${why ? ` · ${why}` : ""}` }))));

      /* What happened */
      const detailBtn = btn("incOpenInspectorBtn", opsTx("한눈에 보기", "Open the summary"), { onClick: () => openIncidentDrawer(cur, detailBtn) });
      const mark = incBadge(cur);
      const head = domEl("div", { className: "fp-card-head" }, domEl("h3", { id: "incCaseTitle", text: cur.title }), domEl("span", { className: "fp-count", text: cur.id }));
      const meta = domEl("div", { className: "inc-meta" },
        parts.badge(cur.status, done ? "live" : cur.tone === "human" ? "human" : cur.isReclassified ? "neutral" : "sre"),
        incOpen(cur) ? parts.badge(opsTx(`심각도 ${incSevText(cur)}`, `Severity: ${incSevText(cur)}`), mark.tone) : null,
        target.name ? parts.resource({ name: target.name, type: target.type }) : null,
        domEl("span", { text: opsTx(`${cur.shortTime || cur.time} 시작`, `Since ${cur.shortTime || cur.time}`) }),
        cur.owner ? domEl("span", { text: opsTx(`담당 ${cur.owner}`, `Owner: ${cur.owner}`) }) : null
      );

      /* A similar incident, or a reason to think twice */
      const advisory = detectIncidentAdvisory(cur, INCIDENTS, plan);
      const caution = advisory.caution || advisory.related.length
        ? domEl("div", { className: "inc-caution", id: "incAdvisoryStrip" },
            advisory.caution ? domEl("p", { text: advisory.caution }) : null,
            advisory.caution ? btn("incAdvisoryExemptBtn", opsTx("예외로 둘지 정하기", "Decide on an exception"), { onClick: () => showFold("triage", "incExemptDaysSel") }) : null,
            advisory.related.length ? domEl("p", { text: opsTx("같은 문제로 보이는 장애가 더 있습니다.", "Other incidents look like the same problem.") }) : null,
            ...advisory.related.map((rel) => {
              const node = btn("", `${rel.id} · ${rel.title}`, { kind: "quiet", onClick: () => { if (INCIDENTS.some((x) => x.id === rel.id)) selectIncident(rel.id); } });
              node.setAttribute("data-jump-inc", rel.id);
              return node;
            }))
        : null;

      /* Steps so far. A step counts only when a record says so. */
      const STEP_WORDS = { "조사": "Investigate", "승인": "Approve", "대응": "Fix", "검증": "Check", "조치·승인": "Fix and approval", "탐지·관측": "Find", "조치 가이드": "How to fix", "해소 재검증": "Check again" };
      const stepName = (text) => opsTx(text, STEP_WORDS[text] || opsEnOf(text));
      const steps = domEl("ol", { className: "inc-steps", attrs: { "aria-label": opsTx("처리 단계", "Steps") } }, ...(guide.phases || []).map((p) => {
        const li = domEl("li", { className: `is-${p.st}` }, domEl("strong", { text: stepName(String(p.n).replace(/^\d+\.\s*/, "")) }), domEl("span", { text: p.badge }), p.st === "done" && p.who === "Azure" ? domEl("small", { text: p.who }) : null);
        if (p.st === "current") li.setAttribute("aria-current", "step");
        return li;
      }));

      /* What to do now */
      const primary = linkedApproval
        ? btn("incPrimaryCtaBtn", opsTx("승인 요청 열기", "Open the approval request"), { kind: "main", onClick: () => openApprovalOf(linkedApproval) })
        : done ? null : btn("incPrimaryCtaBtn", plan.inspectOnly ? opsTx("확인 방법 보기", "How to check") : opsTx("조치 방법 보기", "How to fix it"), { kind: "main", onClick: () => { incActionTab = "dryrun"; incFolds.set("plan", true); renderIncidents(); showFold("plan", ""); } });
      if (linkedApproval) primary.setAttribute("data-jump-hil", linkedApproval);
      const reprobeBtn = btn("incReprobeBtn", opsTx("상태 다시 확인", "Check the state again"), { hint: opsTx("이 장애의 상태와 원인 기록을 다시 읽습니다. 리소스를 바꾸지 않습니다.", "Reads the state and the cause records of this incident again. It changes no resource."), onClick: readAgain });
      const next = domEl("section", { className: "inc-next" },
        domEl("h4", { text: opsTx("지금 할 일", "What to do now") }),
        domEl("ul", null, ...incidentSteps(cur, ctx).map((text) => domEl("li", { text }))),
        domEl("div", { className: "inc-actions" }, primary, reprobeBtn,
          btn("incQuickInterveneToggle", opsTx("메모 남기기", "Write a note"), { onClick: () => showFold("memo", "incInterveneReason") }),
          btn("incTriageToggleBtn", opsTx("상태, 담당자, 예외", "State, owner, exception"), { onClick: () => showFold("triage", "incTriageStatusSel") }),
          detailBtn));

      /* What an account did, step by step */
      const actSection = acts ? sec(opsTx(`${acts.actor} 계정이 한 일`, `What the account ${acts.actor} did`), parts.list(acts.list.map((act) => ({ badge: parts.badge(act.stage, "sec"), title: act.name, sub: [act.place, act.group].filter(Boolean).join(" · "), onOpen: () => openIncidentAct(cur, act, acts.actor) })))) : null;

      /* How to fix it */
      // A plan that only reads has nothing to compare, so it opens with its commands.
      const planTab = (plan.inspectOnly && incActionTab === "dryrun") || (incActionTab === "terraform" && !plan.terraformHcl) ? "cli" : incActionTab;
      const code = planTab === "terraform" ? plan.terraformHcl : plan.cliCmd;
      const copyCode = async (ev) => {
        const node = ev.currentTarget || copyBtn;
        const ok = await copyTextWithFallback(code);
        if (ok) flashBtnFeedback(node, opsTx("복사됨", "Copied"), 1600);
        showToast(ok ? opsTx("명령을 복사했습니다.", "The commands are copied.") : opsTx("복사하지 못했습니다. 내용을 직접 선택해 복사하세요.", "Could not copy. Select the text and copy it yourself."));
      };
      const copyBtn = btn("incCopyPlanCodeBtn", planTab === "terraform" ? opsTx("Terraform 복사", "Copy the Terraform") : opsTx("명령 복사", "Copy the commands"), { onClick: () => copyCode({ currentTarget: copyBtn }) });
      const bare = (line) => String(line).replace(/^[-+]\s*/, "");
      const lines = (rows) => rows.map((line) => domEl("p", { text: opsTx(bare(line), bare(opsEnOf(line))) }));
      const tabs = parts.chips({
        label: opsTx("조치 방법 형식", "Form of the instructions"),
        items: [
          ...(plan.inspectOnly ? [] : [{ key: "dryrun", label: opsTx("바뀌는 내용", "What changes") }]),
          { key: "cli", label: "Azure CLI" }, ...(plan.terraformHcl ? [{ key: "terraform", label: "Terraform" }] : []),
        ],
        active: planTab,
        onChange: (key) => { incActionTab = key; renderIncidents(); document.querySelector("#incActionCard .fp-chip[aria-pressed='true']")?.focus({ preventScroll: true }); },
      });
      const planFold = fold("plan", plan.inspectOnly ? opsTx("확인 방법", "How to check") : opsTx("조치 방법", "How to fix it"), !done,
        domEl("div", { className: "inc-plan", id: "incActionCard" },
          domEl("p", { className: "inc-plan-title", text: plan.inspectOnly ? opsTx("지금 설정을 읽는 명령입니다. 아무것도 바꾸지 않습니다.", "These commands read the present settings. They change nothing.") : plan.title }),
          plan.inspectOnly && !plan.terraformHcl ? null : tabs,
          planTab === "dryrun"
            ? domEl("div", { className: "inc-change" },
                domEl("div", null, domEl("span", { text: opsTx("지금", "Now") }), ...lines(plan.before)),
                domEl("div", null, domEl("span", { text: opsTx("적용하면", "After the change") }), ...lines(plan.after)))
            : domEl("pre", { className: "inc-code", attrs: { tabindex: "0", "aria-label": planTab === "cli" ? "Azure CLI" : "Terraform" }, text: code }),
          plan.inspectOnly ? null : dl([
            [opsTx("종류", "Kind"), plan.riskClass],
            [opsTx("바뀌는 범위", "Reach"), plan.blastRadius],
            [opsTx("되돌리는 방법", "How to undo it"), plan.rollback],
            [opsTx("멈춰야 할 때", "When to stop"), plan.stopCondition],
          ]),
          domEl("div", { className: "inc-actions" }, planTab === "dryrun" ? null : copyBtn,
            btn("incCardEscalateBtn", opsTx("알림 채널로 보내기", "Send to the alert channels"), { risk: "write", hint: opsTx("설정된 Teams, Slack, Telegram, 메일로 이 장애를 보냅니다.", "Sends this incident to the Teams, Slack, Telegram and mail that are set up."), onClick: (ev) => runEscalate("ops-channel", ev?.currentTarget) })),
          domEl("p", { className: "inc-note", text: done || linkedApproval || askable.length
            ? opsTx("이 화면은 명령을 보여 줄 뿐 Azure를 바꾸지 않습니다.", "This screen only shows the commands. It does not change Azure.")
            : plan.inspectOnly ? opsTx("명령을 복사해 Azure CLI에서 실행하세요. 문제를 고치면 다음 자동 수집에서 반영됩니다.", "Copy the commands and run them in the Azure CLI. Once the problem is fixed, the next automatic collection picks it up.")
            : opsTx("FDAI가 대신 실행하지 않습니다. 내용을 확인하고 직접 적용하세요. 다음 자동 수집에서 결과가 반영됩니다.", "FDAI does not run this for you. Review it and apply it yourself. The next automatic collection picks up the result.") })));
      const ask = askable.length && !done
        ? domEl("section", { id: "incAskCard" },
            domEl("h4", { text: opsTx("FDAI에 조치 맡기기", "Let FDAI do it") }),
            domEl("p", { className: "inc-note", text: opsTx("다른 담당자가 승인하면 FDAI가 현재 값을 저장한 뒤 실행합니다. 관찰 모드인 조치는 결과만 기록하고 리소스를 바꾸지 않습니다.", "After another person approves, FDAI saves the present value and then runs the action. An action in observe mode only records its result.") }),
            domEl("div", { className: "inc-field" },
              domEl("select", { className: "cs-select", id: "incAskSelect", attrs: { "aria-label": opsTx("승인을 요청할 조치", "Action to request") } },
                domEl("option", { value: "", text: opsTx("조치 선택", "Choose an action") }),
                ...askable.map((action) => domEl("option", { value: action, text: opsTx(...OPS_ACTION_NAMES[action]) }))),
              btn("incCreateHilBtn", opsTx("승인 요청", "Request approval"), { kind: "main", risk: "write" })))
        : null;

      /* Record, cause and checklist */
      const tlChips = tlKeys.length > 2
        ? parts.chips({ label: opsTx("기록 거르기", "Filter the record"), items: tlKeys.map((key) => ({ key, label: opsTx(...INC_TL_FILTERS[key]), count: key === "all" ? allTl.length : allTl.filter((ev) => ev.category === key).length })), active: incTimelineFilter, onChange: (key) => { incTimelineFilter = key; renderIncidents(); } })
        : null;
      const record = domEl("section", null,
        domEl("div", { className: "inc-sec-head" }, domEl("h4", { text: opsTx("시간순 기록", "Record in order of time") }), domEl("span", { className: "fp-count", text: incCount(tl.length) }),
          allTl.some((ev) => ev.artifact) ? (() => {
            const node = btn("incTlExpandBtn", incTimelineExpandAll ? opsTx("기록 번호 숨기기", "Hide record IDs") : opsTx("기록 번호 보기", "Show record IDs"), { kind: "quiet", onClick: () => { incTimelineExpandAll = !incTimelineExpandAll; renderIncidents(); } });
            node.setAttribute("aria-pressed", String(incTimelineExpandAll));
            return node;
          })() : null),
        tlChips,
        parts.list([...tl].reverse().map((ev) => ({ title: ev.title, sub: [ev.actor, incTimelineExpandAll ? ev.artifact : ""].filter(Boolean).join(" · "), end: ev.shortTime || ev.time, onOpen: (node) => openIncidentEvent(cur, ev, node) })), { empty: opsTx("이 종류의 기록이 없습니다", "No record of this kind") }));
      const facts = sec(opsTx("확인된 사실", "Facts"), dl(view.facts));
      const cause = sec(opsTx("원인과 영향", "Cause and reach"),
        domEl("p", { className: "inc-text", text: cur.causeAnalyzed ? cur.hypothesis : opsTx("원인을 분석한 기록이 없습니다.", "No cause analysis is on record.") }),
        (cur.hops || []).length > 1
          ? domEl("p", { className: "inc-text", text: cur.hops.join(" → ") })
          : domEl("p", { className: "inc-text is-soft", text: opsTx("다른 리소스로 퍼진 기록은 없습니다.", "No spread to other resources is on record.") }));
      const checks = (guide.checklist || []).length
        ? sec(opsTx(`확인 목록 (${guide.checklist.length}개 중 ${guide.checklist.filter((c) => c.done).length}개 끝남)`, `Checklist (${guide.checklist.filter((c) => c.done).length} of ${guide.checklist.length} done)`),
            domEl("ul", { className: "inc-checks" }, ...guide.checklist.map((c) => domEl("li", { className: c.done ? "is-done" : "" }, domEl("span", { attrs: { "aria-hidden": "true" }, text: c.done ? "✓" : "○" }), domEl("span", { text: c.label }), domEl("small", { text: c.owner })))))
        : null;
      const metrics = sec(opsTx("연결된 지표", "Connected metrics"), (cur.metrics || []).length
        ? domEl("ul", { className: "inc-checks" }, ...cur.metrics.map((m) => domEl("li", null, domEl("strong", { text: String(m.val ?? "") }), domEl("span", { text: String(m.label ?? "") }), domEl("small", { text: String(m.th ?? "") }))))
        : domEl("p", { className: "inc-text is-soft", text: opsTx("이 장애에 연결된 지표가 없습니다.", "No metric is connected to this incident.") }));

      /* Changes that a person records. None of them touches a cloud resource. */
      const stateNow = done ? "resolved" : { "효과 확인 중": "verifying", "대응 진행 중": "responding", "조치 검토": "review" }[cur.status] || (cur.isReclassified ? "review" : "investigating");
      const field = (label, control, action) => domEl("div", { className: "inc-field" }, domEl("label", { attrs: { for: control.id }, text: label }), control, action);
      const select = (id, label, rows, chosen) => domEl("select", { className: "cs-select", id, attrs: { "aria-label": label } }, ...rows.map(([value, text]) => domEl("option", { value, text, attrs: value === chosen ? { selected: "selected" } : undefined })));
      const triage = fold("triage", opsTx("상태, 담당자, 예외", "State, owner, exception"), false,
        domEl("p", { className: "inc-note", text: opsTx("여기서 바꾼 내용은 기록으로 남습니다. Azure 리소스는 바뀌지 않습니다.", "Changes here are kept as a record. They do not touch any Azure resource.") }),
        field(opsTx("상태", "State"), select("incTriageStatusSel", opsTx("장애 상태 선택", "State of the incident"), Object.entries(INC_STATES).map(([k, words]) => [k, opsTx(...words)]), stateNow), btn("incApplyStatusBtn", opsTx("상태 바꾸기", "Change the state"), { risk: "write" })),
        field(opsTx("담당자", "Owner"), domEl("input", { type: "text", className: "cs-input", id: "incOwnerInput", attrs: { value: cur.owner || "", placeholder: opsTx("이름 또는 이메일", "Name or email"), maxlength: "120", "data-person-search": "label" } }), btn("incAssignOwnerBtn", opsTx("담당자 정하기", "Set the owner"), { risk: "write" })),
        field(opsTx("예외 기간", "Exception"), select("incExemptDaysSel", opsTx("예외 유효 기간", "Length of the exception"), ["7", "14", "30", "90"].map((d) => [d, opsTx(`${d}일`, `${d} days`)]), "30"), btn("incExemptTtlBtn", cur.exemption ? opsTx("기간 바꾸기", "Change the length") : opsTx("예외로 두기", "Make an exception"), { risk: "write" })),
        exceptionNow(cur, btn, endException),
        domEl("div", { className: "inc-field" }, domEl("span", { text: opsTx("보고서 공유", "Share the report") }),
          btn("incEscalateSlackBtn", "Slack", { risk: "write", hint: opsTx("보고서를 복사하고 Slack에 알렸다고 기록합니다.", "Copies the report and records that Slack was told."), onClick: (ev) => runEscalate("slack", ev?.currentTarget) }),
          btn("incEscalateTeamsBtn", "Teams", { risk: "write", hint: opsTx("보고서를 복사하고 Teams에 알렸다고 기록합니다.", "Copies the report and records that Teams was told."), onClick: (ev) => runEscalate("teams", ev?.currentTarget) })));
      const memo = fold("memo", opsTx("메모 남기기", "Write a note"), false,
        domEl("div", { className: "inc-field is-wide", id: "incInterveneDrawer" },
          select("incInterveneAction", opsTx("메모 종류", "Kind of note"), Object.entries(INC_MEMO_KINDS).map(([k, words]) => [k, opsTx(...words)]), "guidance"),
          domEl("input", { type: "text", className: "cs-input", id: "incInterveneReason", attrs: { maxlength: "2000", placeholder: opsTx("5자 이상 적어 주세요", "At least 5 characters"), "aria-label": opsTx("메모 내용", "Text of the note") } }),
          btn("incInterveneBtn", opsTx("기록하기", "Save the note"), { kind: "main", risk: "write" })),
        domEl("p", { className: "inc-note", text: opsTx("메모는 시간순 기록에 남습니다. Azure 리소스는 바뀌지 않습니다.", "The note is kept in the record. It does not touch any Azure resource.") }));

      const refs = fold("refs", opsTx("추적 정보", "References"), false, domEl("dl", { className: "inc-facts is-refs" }, ...view.refs.filter(([, v]) => v).map(([k, v]) => domEl("div", null, domEl("dt", { text: k }), domEl("dd", null, domEl("code", { text: String(v) }))))));
      const askAi = opsAskAiButton(opsTx(`장애 ${cur.id} (${cur.title})의 원인 근거와 권장 대응 절차를 쉽게 요약해 줘.`, `Explain incident ${cur.id} (${cur.title}) in simple words: the evidence for its cause and what to do.`), "incidents", cur.correlationId || cur.id);
      const copied = async (node, text, say) => {
        const ok = await copyTextWithFallback(text);
        if (ok) flashBtnFeedback(node, opsTx("복사됨", "Copied"), 1800);
        showToast(ok ? say : opsTx("복사하지 못했습니다. 브라우저의 복사 권한을 확인하세요.", "Could not copy. Check the clipboard permission of the browser."));
      };
      const reportBtn = btn("incCopyBriefBtn", opsTx("보고서 복사", "Copy the report"), { kind: "quiet", onClick: () => copied(reportBtn, incidentReport(cur, ctx), opsTx("보고서를 복사했습니다.", "The report is copied.")) });
      const linkBtn = btn("incQuickCopyLink", opsTx("링크 복사", "Copy link"), { kind: "quiet", onClick: () => { reflectSelectedItemUrl(cur.id); return copied(linkBtn, shareUrl, opsTx("이 장애의 링크를 복사했습니다.", "The link to this incident is copied.")); } });
      const dataBtn = btn("incCopyJsonBtn", opsTx("데이터 복사", "Copy as data"), { kind: "quiet", hint: "JSON", onClick: () => opsCopyJson({
        id: cur.id, canonical_id: cur.canonicalId || null, correlation_id: cur.correlationId || null, title: cur.title, severity: cur.sevKey, status: cur.status,
        subscription: cur.sub, resource: cur.rawResource || cur.resource || null, agents: cur.agents || [], summary: view.summary.filter(Boolean).join(" "),
        next_steps: incidentSteps(cur, ctx), trace_url: buildPanelItemUrl("trace", cur.correlationId || cur.id),
      }, opsTx("장애 데이터", "Incident data"), dataBtn) });
      const checkBtn = btn("incAddChecklistBtn", opsTx("체크리스트에 추가", "Add to checklist"), { kind: "quiet", onClick: () => opsAddChecklist(`[${cur.id}] ${cur.title}`, { panel: "incidents", entityId: cur.id, severity: cur.sevKey || "" }, checkBtn) });
      const tools = domEl("div", { className: "inc-tools" }, ...links.map((l) => parts.link(l.label, l.href)), domEl("span", { className: "inc-gap" }), askAi, reportBtn, linkBtn, dataBtn, checkBtn);

      const draft = incidentDraft(cur.id, bodyEl);
      bodyEl.replaceChildren(head, domEl("div", { className: "fp-card-body inc-body" },
        meta, domEl("p", { className: "inc-summary", attrs: { "aria-live": "polite" }, text: view.summary.filter(Boolean).join(" ") }), caution, steps, next, actSection, planFold, ask,
        domEl("div", { className: "inc-pair" }, record, facts), domEl("div", { className: "inc-pair" }, cause, checks), metrics, triage, memo, refs, tools));

      draft();

      /* ----- requests to the server ----- */
      const post = (path, body) => {
        if (typeof window.fdaiV1Live?.fetchJson !== "function") throw new Error("Live request client unavailable");
        return window.fdaiV1Live.fetchJson(`/api/v1/operations/incidents/${path}`, { method: "POST", headers: { "Content-Type": "application/json", Accept: "application/json" }, body });
      };
      const reload = () => {
        opsPanelFetchedAt.delete("incidents");
        probeSummaryForBadges();
        return probeActivePanelApi("incidents", { force: true });
      };
      const refused = (res) => (res.status === 404
        ? opsTx("등록된 장애를 찾지 못해 저장하지 않았습니다.", "The incident was not found, so nothing was saved.")
        : res.status === 401 || res.status === 403
        ? opsTx("권한이 없어 저장하지 못했습니다. 운영자 권한이 있는 계정으로 다시 시도하세요.", "Nothing was saved, because you do not have access. Try again with an operator account.")
        : opsTx("저장하지 못했습니다. 운영 서비스 잠시 후 다시 시도해 주세요.", "Nothing was saved. Check the connection to the operations service and try again."));

      async function readAgain() {
        try {
          const res = await post("reprobe", JSON.stringify({ correlation_id: cur.correlationId || cur.id }));
          if (!res.ok || res.data?.measurement_state !== "measured") {
            showToast(opsTx("최신 기록을 불러오지 못했습니다. 연결을 확인하세요.", "The newest records could not be read. Check the connection."));
            return;
          }
          const state = incidentStateWords(res.data.observed_state);
          const found = res.data.item?.hypothesis || res.data.item?.root_cause;
          await reload();
          showToast(found
            ? opsTx(`지금 상태는 '${state[0]}'입니다. 원인 기록이 있어 화면에 반영했습니다.`, `The state is: ${state[1]}. A cause is on record, and the screen shows it now.`)
            : opsTx(`지금 상태는 '${state[0]}'입니다. 확인된 원인은 아직 없습니다.`, `The state is: ${state[1]}. No cause is on record yet.`));
        } catch (_err) {
          showToast(opsTx("최신 기록을 불러오지 못했습니다. 연결을 확인하세요.", "The newest records could not be read. Check the connection."));
        }
      }

      async function endException(node) {
        const ex = cur.exemption;
        if (!await confirmOpsAction({ button: node, target: `${cur.id} · ${cur.title}`, impact: opsTx("예외를 지금 끝내고 이 문제의 알림을 다시 보냅니다.", "Ends the exception now. Alerts about this problem are sent again."), snapshot: () => JSON.stringify([cur.id, ex.mute_id]) })) return;
        node.disabled = true;
        const done = await aqMuteSend(`${AQ_MUTES_URL}/end`, { id: ex.mute_id });
        node.disabled = false;
        if (!done) return;
        showToast(opsTx("예외를 끝냈습니다. 이 문제의 알림을 다시 보냅니다.", "The exception is over. Alerts about this problem are sent again."));
        aqMutesRead = false;
        await reload();
      }

      const submitGovernedTriage = async (payload, node, say) => {
        if (node) node.disabled = true;
        try {
          const request = { correlation_id: cur.correlationId || cur.id, ...payload };
          const res = await post("intervention", incActionBody(request));
          if (!res.ok || !res.data?.recorded) { showToast(refused(res)); return false; }
          incActionStored(request);
          bodyEl.dataset.incDraftOf = "";
          if (res.data.dispatch_status === "queued") say = opsTx("설정된 알림 채널로 보내고 있습니다. 결과는 시간순 기록에 남습니다.", "It is being sent to the alert channels that are set up. The record below shows the result.");
          showToast(res.data.dispatch_status === "no_consumer"
            ? opsTx("요청을 기록만 했습니다. 이 요청을 처리하는 기능이 아직 없어 바뀌는 것은 없습니다.", "The request is only recorded. Nothing handles it yet, so nothing changes.")
            : typeof say === "function" ? say(res.data) : say);
          await reload();
          return true;
        } catch (_err) {
          showToast(opsTx("저장 여부를 확인하지 못했습니다. 시간순 기록에서 확인하세요.", "It is not known whether this was saved. Check the record below."));
          return false;
        } finally {
          if (node) node.disabled = false;
        }
      };

      async function runEscalate(channel, node) {
        if (channel === "ops-channel") {
          await submitGovernedTriage({ action: "escalate", channel, reason: `[${cur.id}] ${cur.title} (${target.name || cur.sub})` }, node, opsTx("요청을 기록만 했습니다. 알림 채널로 보내려면 FDAI를 업데이트하세요.", "The request is only recorded. Update FDAI to send it to the alert channels."));
          return;
        }
        await copyTextWithFallback(incidentReport(cur, ctx));
        const name = { slack: "Slack", teams: "Teams" }[channel] || opsTx("운영 채널", "the operations channel");
        await submitGovernedTriage({ action: "escalate", channel, reason: `[${cur.id}] ${cur.title} (${target.name || cur.sub}) ${name}` }, node, opsTx(`보고서를 복사했고 ${name} 공유를 기록했습니다. 채널에 붙여 넣으세요.`, `The report is copied and sharing it with ${name} is recorded. Paste it into the channel.`));
      }

      const on = (id, run) => document.getElementById(id)?.addEventListener("click", (ev) => run(ev.currentTarget));
      on("incApplyStatusBtn", async (node) => {
        const value = document.getElementById("incTriageStatusSel")?.value || "responding";
        const name = opsTx(...INC_STATES[value]);
        const reason = `운영자가 장애 상태를 '${INC_STATES[value][0]}'(으)로 전환했습니다.`;
        if (!await confirmOpsAction({ button: node, target: `${cur.id} · ${cur.title}`, impact: opsTx(`상태를 '${name}'으로 기록합니다. Azure 리소스는 바뀌지 않습니다.`, `Records the state "${name}". No Azure resource changes.`), snapshot: () => JSON.stringify([cur.id, value]) })) return;
        await submitGovernedTriage({ action: "triage_status", target_status: value, reason }, node, opsTx(`상태를 '${name}'으로 기록했습니다.`, `The state is now "${name}".`));
      });
      on("incAssignOwnerBtn", async (node) => {
        const owner = (document.getElementById("incOwnerInput")?.value || "").trim();
        if (owner.length < 2) { showToast(opsTx("담당자 이름이나 이메일을 2자 이상 적어 주세요.", "Enter a name or email of at least 2 characters.")); return; }
        await submitGovernedTriage({ action: "assign_owner", owner, reason: `장애 대응 담당자를 '${owner}'(으)로 지정했습니다.` }, node, opsTx(`담당자를 ${owner}(으)로 정했습니다.`, `The owner is now ${owner}.`));
      });
      on("incExemptTtlBtn", async (node) => {
        const ttlDays = Number(document.getElementById("incExemptDaysSel")?.value || 30);
        const reason = `운영자 검토 결과 ${ttlDays}일간 기한부 예외(오탐·의도된 구성)로 분류합니다.`;
        if (!await confirmOpsAction({ button: node, target: `${cur.id} · ${cur.title}`, impact: opsTx(`${ttlDays}일 동안 이 문제의 알림을 보내지 않습니다. 탐지와 기록은 계속하고, 더 심각해지거나 다른 문제가 생기면 알립니다. 긴급하거나 운영 태그가 있는 리소스의 알림은 계속 보냅니다.`, `Alerts about this problem are not sent for ${ttlDays} days. Detection and records go on, and a worse or another problem is still told. Critical alerts and those about production are still sent.`), snapshot: () => JSON.stringify([cur.id, ttlDays]) })) return;
        await submitGovernedTriage({ action: "exempt_ttl", ttl_days: ttlDays, reason }, node, (answer) => incExceptionSaid(answer?.alerts));
      });
      on("incCreateHilBtn", async (node) => {
        const action = document.getElementById("incAskSelect")?.value || "";
        if (!OPS_ACTION_NAMES[action]) {
          showToast(opsTx("승인을 요청할 조치를 먼저 고르세요.", "Choose the action first."));
          document.getElementById("incAskSelect")?.focus();
          return;
        }
        const actionName = opsTx(...OPS_ACTION_NAMES[action]);
        const reason = `[${cur.id}] ${actionName}: ${cur.title}`.slice(0, 500);
        if (!await confirmOpsAction({ button: node, target: `${cur.id} · ${actionName}`, impact: opsTx("승인 요청함에 올립니다. 다른 담당자가 승인한 뒤에만 실행됩니다.", "Adds a request to the approval queue. It runs only after another person approves."), snapshot: () => JSON.stringify([cur.id, action]) })) return;
        node.disabled = true;
        try {
          const request = { correlation_id: cur.correlationId || cur.id, action_type: action, target_resource_ref: cur.rawResource, title: `${actionName} · ${cur.title}`.slice(0, 300), severity: cur.filterFacts?.severity || "high", rule_id: cur.ruleId || action, reason };
          const res = await post("hil-request", incActionBody(request));
          if (!res.ok || !res.data?.recorded || !res.data?.approval_id) { showToast(refused(res)); return; }
          incActionStored(request);
          opsPanelFetchedAt.delete("hil-queue");
          showToast(opsTx("승인 요청함에 올렸습니다.", "The request is in the approval queue."));
          await reload();
        } catch (_err) {
          showToast(opsTx("승인 요청을 만들었는지 확인하지 못했습니다. 승인 요청함에서 확인하세요.", "It is not known whether the request was made. Check the approval queue."));
        } finally {
          node.disabled = false;
        }
      });

      const incReasonEl = document.getElementById("incInterveneReason");
      const incInterveneBtn = document.getElementById("incInterveneBtn");
      setOpsActionHint(incInterveneBtn, "write", opsTx("메모를 기록으로 남깁니다. Azure 리소스는 바뀌지 않습니다.", "Keeps the note as a record. It does not touch any Azure resource."));
      const syncMemo = () => { incInterveneBtn.disabled = incReasonEl.value.trim().length < 5; };
      incReasonEl?.addEventListener("input", syncMemo);
      syncMemo();
      incInterveneBtn?.addEventListener("click", async () => {
        const reason = incReasonEl.value.trim();
        const action = document.getElementById("incInterveneAction")?.value || "guidance";
        const kind = opsTx(...INC_MEMO_KINDS[action]);
        if (action !== "guidance" && !await confirmOpsAction({ button: incInterveneBtn, target: `${cur.id} · ${kind}`, impact: opsTx("요청을 기록합니다. Azure 리소스는 바뀌지 않습니다.", "Records the request. It does not touch any Azure resource."), reason, snapshot: () => JSON.stringify([selectedIncId, incReasonEl.value.trim(), action]) })) return;
        await submitGovernedTriage({ action, reason }, incInterveneBtn, opsTx("메모를 기록했습니다.", "The note is recorded."));
      });
      window.fdaiTip?.enhance?.(bodyEl);
    }

    /** Opens the drawer of the chosen incident, for the Enter key. */
    function openSelectedIncident(trigger) {
      const cur = INCIDENTS.find((it) => it.id === selectedIncId);
      if (cur) openIncidentDrawer(cur, trigger);
    }
