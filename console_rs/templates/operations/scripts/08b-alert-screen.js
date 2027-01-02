// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    /* ---------------- 7. ALERTS AND ALERT QUALITY ---------------- */
    const AQ_ALERTS = [];
    const AQ_ALERT_PAGE_SIZE = 10;
    const AQ_RULE_PAGE_SIZE = 8;
    const AQ_STATE_TEXT = {
      open: ["확인할 알림", "To check"],
      acknowledged: ["확인함", "Acknowledged"],
      resolved: ["해결됨", "Resolved"],
      all: ["전체", "All"],
    };
    const AQ_LIST_TEXT = { works: ["작업별", "By work"], alerts: ["알림 목록", "Alerts"], remaining: ["남은 문제", "Still open"], kinds: ["종류별 건수", "By kind"], muted: ["꺼 둔 알림", "Muted"], effect: ["바꾼 효과", "Effect"], oncall: ["당번", "On call"] };
    const AQ_VIEW_TEXT = {
      core: ["반복된 알림", "Repeated alerts"],
      signals: ["분석기 세부 신호", "Analyzer signals"],
      all: ["전체 보기", "Everything"],
    };
    let aqUnreadReason = "";
    let aqState = "open";
    const aqListLinked = new URLSearchParams(location.search).get("list");
    let aqListChosen = aqListLinked in AQ_LIST_TEXT;
    let aqListView = aqListChosen ? aqListLinked : "works";
    let aqAlertPage = 1;
    let aqRulePage = 1;
    let aqGrouped = true;
    let aqRuleSort = null;

    const aqReadAgain = () => opsReadAgain("alert-quality");
    const aqIsRead = () => hydratedPanels.has("alert-quality") && !aqUnreadReason && Boolean(opsAlertQualityData);
    const aqList = (v) => (Array.isArray(v) ? v : []);
    const aqItems = (n) => opsTx(`${Number(n).toLocaleString()}건`, Number(n).toLocaleString());
    const aqSeverity = (s) => ({ text: opsTx(...(OPS_SEVERITY_TEXT[s] || OPS_SEVERITY_TEXT.unknown)), tone: { critical: "critical", high: "sre" }[s] || "neutral" });
    const aqSevRank = (s) => ({ critical: 0, high: 1, medium: 2, low: 3 }[s] ?? 4);

    /** Name of an alert kind, also of a kind that no alert in the list has. */
    function aqKindName(category) {
      const raw = String(category || "").trim().toLowerCase();
      const known = OPS_ALERT_KIND_TEXT[raw] || opsReadAlert({ category: raw, title: "" }).title;
      if (known) return opsPair(known);
      return raw ? hRes(raw) : opsTx("종류 기록 없음", "No kind recorded");
    }

    /** One stored alert in the words of the page. */
    function aqReadAlertRow(al) {
      const reading = opsReadAlert(al);
      const id = String(al.alert_id || "");
      const raw = maskSubscriptionIds(al.title || al.observation || id);
      const ko = opsAlertTitleKo(al.title) || humanizeIncidentText(raw);
      const recorded = raw.replace(/^(?:\[shadow\]|Azure Policy NonCompliant:)\s*/i, "")
        .replace(/^Forseti T0 OPA Violation:\s*(\S+)$/i, (_, ref) => `Policy violation: ${OPS_RULE_TEXT[ref.toLowerCase()]?.[1] || ref}`);
      // A record that holds only the code of a rule or a policy is named by the words of that rule.
      const named = /\s/.test(recorded) ? "" : opsEnOf(ko);
      const en = named && !/[가-힣]/.test(named) ? named : recorded;
      const at = al.detected_at || al.updated_at || "";
      const ruleRef = String(al.observation || "").match(/^([a-z0-9-]+(?:\.[a-z0-9-]+)+) - \S+ \((\S+)\)$/i);
      const state = String(al.state || "open").toLowerCase();
      const severity = String(al.severity || "").toLowerCase();
      return {
        al, id, reading, raw, at, state, severity,
        atMs: Date.parse(at) || 0,
        title: reading.title ? opsPair(reading.title) : opsTx(ko, en),
        kind: String(al.category || ""),
        kindName: aqKindName(al.category),
        target: reading.target ? opsPair(reading.target) : "",
        reasonCode: ruleRef ? ruleRef[2] : "",
        rawTitle: raw,
        resource: String(al.resource || ""),
        filterFacts: {
          severity,
          scope: al.resource,
          // The status filter also offers rule results, which say nothing about an alert.
          get status() {
            const wanted = opsQueryFilters.get("alert-quality")?.status;
            return wanted && !AQ_STATE_TEXT[wanted] ? wanted : state;
          },
        },
      };
    }

    /** Unchecked alerts by kind. The server counts each severity on its own, so one kind can come twice. */
    function aqOpenKinds() {
      const kinds = new Map();
      aqList(opsAlertQualityData?.ack_summary?.open_by_category).forEach((k) => {
        const severity = String(k.severity || "").toLowerCase();
        const seen = kinds.get(k.category);
        if (!seen) kinds.set(k.category, { category: k.category, count: Number(k.count) || 0, severity });
        else {
          seen.count += Number(k.count) || 0;
          if (aqSevRank(severity) < aqSevRank(seen.severity)) seen.severity = severity;
        }
      });
      return Array.from(kinds.values()).sort((x, y) => aqSevRank(x.severity) - aqSevRank(y.severity) || y.count - x.count);
    }

    function aqAlertGroups(rows, grouped = aqGrouped) {
      if (!grouped) return rows.map((a) => ({ name: a.title, items: [a] }));
      const groups = new Map();
      rows.forEach((a) => {
        // Every agent has its own title for the same event.
        const key = [a.state, a.kind, a.kind === "agent_agent_health" ? "" : a.title].join("|");
        if (!groups.has(key)) groups.set(key, { items: [] });
        groups.get(key).items.push(a);
      });
      return Array.from(groups.values(), (g) => ({ ...g, name: g.items.every((a) => a.title === g.items[0].title) ? g.items[0].title : g.items[0].kindName }))
        .sort((x, y) => aqSevRank(x.items[0].severity) - aqSevRank(y.items[0].severity) || y.items.length - x.items.length);
    }

    function aqAckGroupButton(items) {
      const n = items.length;
      return domEl("button", {
        type: "button",
        className: "cs-btn cs-btn-accent",
        text: opsTx(`${n.toLocaleString()}건 모두 확인 처리`, `Acknowledge all ${n.toLocaleString()}`),
        attrs: { "data-aq-ack-group": String(n), "data-no-float-open": "true" },
        on: { click: (ev) => sendOpsAlerts(AQ_ACK, items.map((a) => a.id), ev.currentTarget, aqReadAgain) },
      });
    }

    function aqAckButton(id) {
      return domEl("button", {
        type: "button",
        className: "cs-btn cs-btn-sm",
        text: opsTx("확인 처리", "Acknowledge"),
        attrs: { "data-aq-ack-id": id, "data-no-float-open": "true" },
        on: { click: (ev) => { ev.stopPropagation(); sendOpsAlerts(AQ_ACK, [id], ev.currentTarget, aqReadAgain); } },
      });
    }

    function aqReopenButton(id) {
      return domEl("button", {
        type: "button",
        className: "cs-btn cs-btn-sm",
        text: opsTx("되돌리기", "Undo"),
        attrs: { "data-aq-reopen-id": id, "data-no-float-open": "true" },
        on: { click: (ev) => sendOpsAlerts(AQ_REOPEN, [id], ev.currentTarget, aqReadAgain) },
      });
    }

    /** Where else people handle this alert, as Core read it last. */
    function aqDeskSections(al) {
      const desks = aqList(al.desks);
      if (!desks.length) return [];
      const names = { pagerduty: "PagerDuty", servicenow: "ServiceNow", azure: "Azure Monitor" };
      const states = { open: [opsTx("아직 확인 안 함", "Not acknowledged"), "sre"], acknowledged: [opsTx("확인함", "Acknowledged"), "live"], resolved: [opsTx("끝남", "Ended"), "neutral"] };
      return [{
        title: opsTx("다른 도구에서의 처리", "In your other tools"),
        list: desks.map((d) => {
          const [text, tone] = d.problem ? [opsTx("보내지 못함", "Not sent"), "sec"] : states[d.state] || states.open;
          return { name: [names[d.place] || d.place, d.number].filter(Boolean).join(" "), sub: [d.who, d.note].filter(Boolean).join(" · "), badge: { text, tone }, ...(d.link ? { href: d.link } : {}) };
        }),
      }];
    }

    function openOpsAlert(a, trigger, named = false) {
      const { al } = a;
      if (al.finding) return openShieldFinding(a, trigger);
      const names = named ? null : opsNamesFor(al);
      if (names) { names.then(() => openOpsAlert(a, trigger, true)); return true; }
      const reading = opsReadAlert(al);
      const source = al.source ? opsAlertSourceKo(al.source) || hRes(al.source) : "";
      const reason = a.reasonCode ? opsReasonText(a.reasonCode) : "";
      const decided = { promoted: ["인시던트로 전환함", "Promoted to an incident"], expected_work: ["정상 작업으로 확인함", "Marked as planned work"] }[al.disposition];
      const tidied = a.state === "resolved" && !al.disposition && Boolean(al.disposition_reason);
      const auditQuery = leafResourceName(al.resource) || a.target;
      const nowhere = opsTx("대상 기록 없음", "no recorded target");
      const health = opsHealthAffected(al, formatEventClockWithDate);
      clearDeepLinkNotFound("alert-quality");
      return window.FdaiParts.drawer.open({
        id: a.id,
        title: a.title,
        badge: aqSeverity(a.severity),
        meta: opsTx(...(AQ_STATE_TEXT[a.state] || AQ_STATE_TEXT.open)),
        summary: reading.summary ? opsPair(reading.summary) : opsTx(`${a.target || nowhere}에서 확인된 문제: ${reason || a.title}.`, `Problem found on ${a.target || nowhere}: ${reason || a.title.replace(/[.]$/, "")}.`),
        targets: health ? health.targets : a.target ? [{ name: a.target, ref: al.resource, icon: iconForResourceType(al.resource) }] : [],
        facts: [
          [opsTx("발생 시각", "Detected"), a.atMs ? formatEventClockWithDate(a.at) : ""],
          source ? [opsTx("감지한 곳", "Detected by"), opsTx(source, opsEnOf(source))] : null,
          [opsTx("종류", "Kind"), a.kindName],
          ...opsWorkFacts(al.planned_work, opsTx("그때 진행 중이던 작업", "Work in progress then"), false),
          ...reading.facts.map(([label, value]) => [opsPair(label), opsPair(value)]),
          al.fdai_installed ? [opsTx("설치 기록 확인", "Installation record"), opsTx(`FDAI를 설치하면서 FDAI의 앱에 준 ${al.fdai_installed} 권한입니다. 활동 로그에서 확인했습니다.`, `FDAI gave this ${al.fdai_installed} role to its own app while it was installed. The activity log confirms it.`)] : null,
          opsEndedBecause(al.resolved_reason) ? [opsTx("끝난 이유", "Why it ended"), opsEndedBecause(al.resolved_reason)] : null,
          al.acknowledged_by ? [tidied ? opsTx("정리를 결정한 사람", "Closing decided by") : opsTx("확인한 사람", "Acknowledged by"), personName(al, "acknowledged_by")] : null,
          al.earlier_decision && a.state === "open" ? [opsTx("다시 열린 이유", "Why it is open again"), opsTx(
            `${al.earlier_decision.by ? `${personName(al.earlier_decision, "by")} 확인` : "해결"} 뒤에 새로운 내용이 더해졌습니다.`,
            `Something new was found after ${al.earlier_decision.by ? `${personName(al.earlier_decision, "by")} checked it` : "it was resolved"}.`)] : null,
          tidied ? [opsTx("일괄 정리", "Closed together"), al.disposition_reason] : null,
          decided ? [opsTx("사람의 판단", "Decision"), [opsPair(decided), al.disposition_reason].filter(Boolean).join(" · ")] : null,
        ].filter(Boolean),
        sections: [
          ...(health ? health.sections : []),
          ...opsOwnChangeSections(al),
          ...aqOtherSection(al),
          ...opsOtherInstallationSections(al),
          ...opsMissedAlertSections(al),
          ...aqDeskSections(al),
          // A decision with a reason stays; a plain acknowledgement can be taken back by the same person.
          a.state === "acknowledged" && !al.disposition && !al.incident_id ? { title: opsTx("확인 되돌리기", "Take the check back"), text: opsTx("잘못 눌렀다면 다시 확인할 알림으로 돌려놓을 수 있습니다. 확인한 사람만 되돌릴 수 있습니다.", "If this was a mistake, put the alert back to be checked. Only the person who checked it can do this."), node: aqReopenButton(a.id) } : null,
          a.state === "open" && !al.incident_is_open ? { title: opsTx("판단하기", "Decide"), node: mountAlertDecision(a.id, a.title, aqAckButton(a.id)) } : null,
        ].filter(Boolean),
        next: {
          ...(al.fdai_installed ? { text: opsTx("할 일이 없습니다. 읽었으면 확인 처리하세요.", "Nothing to do. Acknowledge it once you have read it.") } : a.state === "resolved" ? { text: opsTx("해결된 알림이라 할 일이 없습니다.", "This alert is resolved. Nothing needs to be done.") } : { steps: [opsFixStep(a.reasonCode) || opsPair(reading.next)] }),
          links: [
            a.kind === "unauthorized_change" && !window.fdaiIsPanelDisabled?.("change-calendar") ? { label: opsTx("변경 캘린더 열기", "Open the change calendar"), href: "/operations/change-calendar" } : null,
            al.incident_id ? { label: opsTx("연결된 인시던트 열기", "Open the linked incident"), href: buildPanelItemUrl("incidents", al.incident_id) } : null,
            health ? { label: opsTx("Azure 서비스 상태 열기", "Open Azure Service Health"), href: "https://portal.azure.com/#view/Microsoft_Azure_Health/AzureHealthBrowseBlade/~/serviceIssues" } : auditQuery ? { label: opsTx("관련 운영 이력 검색", "Search the related history"), href: buildAuditSearchUrl(auditQuery) } : null,
          ].filter(Boolean),
        },
        refs: [
          [opsTx("알림 ID", "Alert ID"), a.id],
          al.resource ? [opsTx("리소스 ID", "Resource ID"), maskSubscriptionIds(al.resource)] : null,
          reading.operation ? [opsTx("작업", "Operation"), reading.operation] : null,
          [opsTx("기록된 제목", "Recorded title"), a.raw],
          al.observation && al.observation !== al.title ? [opsTx("기록된 관측 내용", "Recorded observation"), maskSubscriptionIds(al.observation)] : null,
        ].filter(Boolean),
        context: { source_domain: "operations", source_panel: "alert-quality", entity_kind: al.resource ? "azure_resource" : "metric", observed_at: a.at, raw_reason: a.kind },
      }, trigger);
    }

    function openOpsAlertGroup(group, trigger) {
      const first = group.items[0];
      if (group.items.length === 1) return openOpsAlert(first, trigger);
      const n = group.items.length;
      const times = group.items.map((a) => a.atMs).filter(Boolean);
      const targets = new Set(group.items.map((a) => a.target).filter(Boolean)).size;
      const same = group.items.every((a) => a.title === first.title);
      return window.FdaiParts.drawer.open({
        title: group.name,
        badge: aqSeverity(first.severity),
        meta: aqItems(n),
        summary: [
          opsTx(`같은 알림이 ${n.toLocaleString()}건 있습니다.`, `There are ${n.toLocaleString()} alerts of this kind.`),
          n >= 10 ? opsTx("하나의 원인이 여러 번 알려졌을 수 있습니다. 최근 것부터 확인하세요.", "One cause may have been reported many times. Start with the newest.") : "",
        ].filter(Boolean),
        facts: [
          [opsTx("최근 발생", "Latest"), times.length ? formatEventClockWithDate(Math.max(...times)) : ""],
          [opsTx("처음 발생", "First"), times.length ? formatEventClockWithDate(Math.min(...times)) : ""],
          targets ? [opsTx("대상", "Targets"), opsTx(`${targets.toLocaleString()}곳`, targets.toLocaleString())] : null,
          [opsTx("종류", "Kind"), first.kindName],
        ].filter(Boolean),
        sections: [first.state === "open" && !first.al.finding ? {
          title: opsTx("한 번에 처리하기", "Handle together"),
          text: opsTx("이미 알고 있는 문제라면 이 묶음을 한 번에 확인 처리하세요. 누가 언제 확인했는지 알림마다 기록됩니다.", "If you know this problem, acknowledge the group at once. Who did it and when is recorded for each alert."),
          node: aqAckGroupButton(group.items),
        } : null, {
          title: opsTx("알림", "Alerts"),
          count: aqItems(n),
          list: group.items.slice().sort((x, y) => y.atMs - x.atMs).map((a) => ({
            name: same ? a.target || a.title : a.title,
            sub: a.atMs ? formatEventClockWithDate(a.at) : "",
            ref: a.al.resource,
            onOpen: () => openOpsAlert(a, true),
          })),
        }],
        next: first.state === "resolved" ? null : { steps: [opsFixStep(first.reasonCode) || opsPair(first.reading.next), first.state === "open" && !first.al.finding ? opsTx("바로 고쳐야 하는 알림은 아래에서 열어 인시던트로 전환하세요.", "Open an alert that needs a fix now and promote it to an incident.") : ""].filter(Boolean) },
        context: { source_domain: "operations", source_panel: "alert-quality", entity_kind: "metric", observed_at: first.at, raw_reason: first.kind },
        ask: opsTx(`'${group.name}' 알림이 ${n}건 있어. 공통 원인과 먼저 할 일을 알려 줘.`, `There are ${n} alerts "${group.name}". What is the common cause, and what should be done first?`),
      }, trigger);
    }

    function openAlertKind(kind, trigger) {
      const listed = AQ_ALERTS.filter((a) => a.kind === kind.category && a.state === "open");
      const total = Number(kind.count) || 0;
      return window.FdaiParts.drawer.open({
        title: aqKindName(kind.category),
        badge: aqSeverity(kind.severity),
        meta: aqItems(total),
        summary: [
          opsTx(`확인하지 않은 알림이 ${total.toLocaleString()}건 있습니다.`, `${total.toLocaleString()} alerts have not been checked.`),
          listed.length < total ? opsTx(`아래에는 최근에 받은 ${listed.length.toLocaleString()}건만 나옵니다.`, `Only the latest ${listed.length.toLocaleString()} are listed below.`) : "",
        ].filter(Boolean),
        sections: [{
          title: opsTx("최근 알림", "Latest alerts"),
          count: aqItems(listed.length),
          list: listed.map((a) => ({ name: a.title, sub: [a.target, a.atMs ? formatEventClockWithDate(a.at) : ""].filter(Boolean).join(" · "), ref: a.al.resource, onOpen: () => openOpsAlert(a, true) })),
          empty: opsTx("최근에 받은 목록에는 이 종류의 알림이 없습니다.", "The latest list has no alert of this kind."),
        }],
        next: { steps: [opsPair(opsReadAlert({ category: kind.category, title: "" }).next)] },
        refs: [[opsTx("종류 ID", "Kind ID"), kind.category]],
        context: { source_domain: "operations", source_panel: "alert-quality", entity_kind: "metric", raw_reason: kind.category },
      }, trigger);
    }

    /* Alerts whose Azure resource was deleted. Showing them changes nothing. */
    let aqDeleted = null;
    let aqDeletedAsked = 0;
    // The dashboard links here with ?open=deleted. The drawer opens once, so closing it is final.
    let aqDeletedLinked = new URLSearchParams(location.search).get("open") === "deleted";

    async function readDeletedAlerts() {
      const asked = ++aqDeletedAsked;
      let found = null;
      try {
        found = await window.FdaiParts.fetchJson("/api/v1/operations/alerts/deleted-resources");
      } catch (_err) {
        // The list is extra help: without it every alert is still in the table.
      }
      if (asked !== aqDeletedAsked) return;
      aqDeleted = found?.measurement_status === "measured"
        ? { closable: aqList(found.closable).map(aqReadAlertRow), security: aqList(found.security).map(aqReadAlertRow), readAt: found.inventory_read_at }
        : null;
      renderDeletedAlertsButton();
      if (!aqDeletedLinked || activePanelId() !== "alert-quality") return;
      aqDeletedLinked = false;
      openDeletedAlerts(document.getElementById("aqDeletedBtn"));
    }

    function renderDeletedAlertsButton() {
      const btn = document.getElementById("aqDeletedBtn");
      if (!btn) return;
      const n = aqDeleted ? aqDeleted.closable.length + aqDeleted.security.length : 0;
      btn.hidden = !n || ["kinds", "remaining"].includes(aqListView) || (aqListView === "alerts" && aqState !== "open");
      btn.replaceChildren(opsTx("삭제된 리소스의 알림", "Alerts of deleted resources"), " ", domEl("span", { className: "fp-count", text: n.toLocaleString() }));
      btn.onclick = () => openDeletedAlerts(btn);
    }

    function openDeletedAlerts(trigger) {
      if (!aqDeleted) return false;
      const { closable, security, readAt } = aqDeleted;
      const list = (rows) => aqAlertGroups(rows, true).map((g) => ({
        name: g.name,
        sub: [aqItems(g.items.length), Array.from(new Set(g.items.map((a) => a.target).filter(Boolean))).slice(0, 2).join(", ")].filter(Boolean).join(" · "),
        badge: aqSeverity(g.items[0].severity),
        ref: g.items.length === 1 ? g.items[0].al.resource : "",
        onOpen: () => openOpsAlertGroup(g, true),
      }));
      return window.FdaiParts.drawer.open({
        title: opsTx("삭제된 리소스의 알림", "Alerts of deleted resources"),
        meta: aqItems(closable.length + security.length),
        summary: [
          opsTx("알림이 가리키는 Azure 리소스가 이미 삭제되었습니다.", "The Azure resources of these alerts were deleted."),
          opsTx("Azure의 삭제 기록이 있고 지금 리소스 목록에도 없는 것만 모았습니다.", "Only alerts are listed whose resource has a deletion record in Azure and is not in the current inventory."),
        ],
        where: [...closable, ...security].map((a) => a.al.resource),
        facts: [[opsTx("리소스 목록 확인", "Inventory read"), readAt ? formatEventClockWithDate(readAt) : ""]],
        sections: [
          {
            title: opsTx("정리할 수 있는 알림", "Can be closed"),
            count: aqItems(closable.length),
            text: closable.length ? opsTx("버튼을 누르기 전에는 아무것도 바뀌지 않습니다. 정리한 알림은 해결됨으로 옮기고, 누가 정리했는지 기록합니다.", "Nothing changes until you press the button. Closed alerts move to Resolved, and who closed them is recorded.") : "",
            list: list(closable),
            node: closable.length ? domEl("button", {
              type: "button",
              className: "cs-btn cs-btn-accent",
              text: opsTx(`${closable.length.toLocaleString()}건 정리`, `Close ${closable.length.toLocaleString()}`),
              attrs: { "data-aq-close-deleted": String(closable.length), "data-no-float-open": "true" },
              on: { click: (ev) => sendOpsAlerts(AQ_CLOSE_DELETED, closable.map((a) => a.id), ev.currentTarget, aqReadAgain) },
            }) : null,
            empty: opsTx("정리할 수 있는 알림이 없습니다.", "There is nothing to close."),
          },
          {
            title: opsTx("따로 확인할 보안 알림", "Security alerts to check"),
            count: aqItems(security.length),
            text: security.length ? opsTx("리소스가 없어져도 누가 왜 바꾸거나 지웠는지는 확인해야 합니다. 그래서 정리 대상에서 뺐습니다. 종류를 열면 묶음째 확인 처리할 수 있습니다.", "Who changed or deleted a resource, and why, still matters after it is gone. These are not closed here. Open a kind to acknowledge it as a group.") : "",
            list: list(security),
            empty: opsTx("보안 알림은 없습니다.", "There are no security alerts."),
          },
        ],
        context: { source_domain: "operations", source_panel: "alert-quality", entity_kind: "metric", raw_reason: "deleted_resource" },
      }, trigger);
    }

    function aqAlertRow(group) {
      const a = group.items[0];
      const n = group.items.length;
      const newest = group.items.reduce((x, y) => (y.atMs > x.atMs ? y : x));
      const targets = Array.from(new Set(group.items.map((x) => x.target).filter(Boolean)));
      const where = targets.length > 2 ? opsTx(`${targets.slice(0, 2).join(", ")} 외 ${(targets.length - 2).toLocaleString()}곳`, `${targets.slice(0, 2).join(", ")} and ${(targets.length - 2).toLocaleString()} more`) : targets.join(", ") || opsTx("대상 기록 없음", "No target recorded");
      const label = (ko, en) => ({ attrs: { "data-label": opsTx(ko, en) } });
      const sev = aqSeverity(a.severity);
      const row = domEl("tr", { attrs: n > 1 ? { "data-alert-group": String(n) } : { "data-alert-id": a.id } },
        domEl("td", { className: "ops-cell-main" }, domEl("strong", { text: n > 1 ? `${group.name} · ${aqItems(n)}` : a.title }), domEl("small", { text: where })),
        domEl("td", label("심각도", "Severity"), window.FdaiParts.badge(sev.text, sev.tone)),
        domEl("td", { ...label("종류", "Kind"), text: a.kindName }),
        domEl("td", { ...label("최근 발생", "Latest"), className: "ops-cell-time", text: newest.atMs ? window.fdaiTime.short(newest.atMs) : opsTx("기록 없음", "Not recorded") }),
        domEl("td", label("할 일", "Action"), a.state !== "open"
          ? opsTx(...(AQ_STATE_TEXT[a.state] || AQ_STATE_TEXT.open))
          : n > 1 || a.al.finding ? domEl("span", { className: "ops-note", text: opsTx("열어서 확인", "Open to check") }) : aqAckButton(a.id)));
      return window.FdaiParts.drawer.bindRow(row, (node) => openOpsAlertGroup(group, node));
    }

    function renderOpsAlerts() {
      const tbody = document.getElementById("aqLiveAlertsTableBody");
      const state = document.getElementById("aqAlertState");
      const wrap = document.getElementById("aqAlertTableWrap");
      const kindsHost = document.getElementById("aqKindList");
      const sum = document.getElementById("aqLiveAlertsCountBadge");
      const pager = document.getElementById("aqAlertPager");
      if (!tbody || !state || !wrap || !kindsHost) return;
      const ready = aqIsRead();
      const ack = opsAlertQualityData?.ack_summary || null;
      const kinds = aqOpenKinds().filter((k) => matchesOpsQuery("alert-quality", { title: aqKindName(k.category), rawKey: k.category, filterFacts: { severity: k.severity, status: opsQueryFilters.get("alert-quality")?.status || "open", scope: opsQueryFilters.get("alert-quality")?.scope } }));
      const matching = AQ_ALERTS.filter((a) => matchesOpsQuery("alert-quality", a));
      const filtered = matching.length !== AQ_ALERTS.length;
      const count = (s) => (!filtered && ack && Number.isFinite(Number(ack[s === "all" ? "total" : s])) ? Number(ack[s === "all" ? "total" : s]) : matching.filter((a) => s === "all" || a.state === s).length);
      opsPaintChips("data-aq-state", aqState, AQ_STATE_TEXT, ready ? Object.fromEntries(Object.keys(AQ_STATE_TEXT).map((s) => [s, count(s)])) : null);
      opsPaintChips("data-aq-list", aqListView, AQ_LIST_TEXT, { muted: aqMutesOn()?.length || undefined });
      const byKind = aqListView === "kinds";
      const byWork = aqListView === "works";
      const muted = ["muted", "effect", "oncall"].includes(aqListView);
      const remains = aqListView === "remaining";
      renderDeletedAlertsButton();
      const workHost = document.getElementById("aqWorkList");
      const workBy = document.getElementById("aqWorkBy");
      workHost.hidden = workBy.hidden = !byWork;
      const muteHost = document.getElementById("aqMuteList");
      muteHost.hidden = !muted;
      document.getElementById("aqAlertTools")?.toggleAttribute("hidden", muted);
      ["aqStateTabs", "aqFilterCollapseHost"].forEach((id) => document.getElementById(id)?.toggleAttribute("hidden", byWork || remains));
      const groupBtn = document.getElementById("aqGroupBtn");
      if (groupBtn) {
        groupBtn.setAttribute("aria-pressed", String(aqGrouped));
        groupBtn.hidden = byKind || byWork;
      }
      const blank = (node) => {
        wrap.hidden = true;
        tbody.replaceChildren();
        pager?.replaceChildren();
        kindsHost.replaceChildren();
        state.replaceChildren(node);
        if (sum) sum.textContent = "";
      };
      if (muted) {
        blank("");
        if (aqListView !== "oncall") delete muteHost.dataset.shows;
        const said = aqListView === "oncall" ? renderOnCall(muteHost) : aqListView === "effect" ? renderAlertEffect(muteHost) : renderAlertMutes(muteHost);
        if (sum) sum.textContent = said;
        return;
      }
      if (remains) {
        const got = aqRemainRows();
        blank(got.blank || "");
        if (sum) sum.textContent = got.said || "";
        if (got.rows) paintAlertTable(got.rows);
        return;
      }
      if (aqUnreadReason) return blank(opsUnreadState("alert-quality", opsTx("알림을 불러오지 못했습니다", "The alerts could not be read")));
      if (!ready) return blank(window.FdaiParts.loading(10, opsTx("알림을 읽는 중", "Reading the alerts")));
      if (byWork) {
        blank("");
        const said = renderAlertWorks(workHost, workBy);
        if (sum) sum.textContent = said;
        return;
      }
      if (byKind) {
        blank(kinds.length ? "" : window.FdaiParts.state("empty", { title: aqOpenKinds().length ? opsTx("조건에 맞는 종류가 없습니다", "No kind matches") : opsTx("확인할 알림이 없습니다", "Nothing to check") }));
        if (sum) sum.textContent = opsTx(`확인할 알림 ${kinds.reduce((n, k) => n + k.count, 0).toLocaleString()}건 · ${kinds.length.toLocaleString()}가지`, `${kinds.reduce((n, k) => n + k.count, 0).toLocaleString()} to check · ${kinds.length.toLocaleString()} kinds`);
        if (!kinds.length) return;
        kindsHost.replaceChildren(window.FdaiParts.list(kinds.map((k) => {
          const sev = aqSeverity(k.severity);
          return { badge: window.FdaiParts.badge(sev.text, sev.tone), title: aqKindName(k.category), end: aqItems(k.count), onOpen: (node) => openAlertKind(k, node) };
        }), { page: 15 }));
        return;
      }
      const rows = matching.filter((a) => aqState === "all" || a.state === aqState);
      if (!rows.length) {
        const inTotal = !filtered && count(aqState) > 0;
        return blank(window.FdaiParts.state("empty", inTotal
          ? { title: opsTx("최근에 받은 목록에는 없습니다", "Not in the latest list"), text: opsTx(`전체 ${count(aqState).toLocaleString()}건은 오래된 알림이라 목록에 나오지 않습니다.`, `All ${count(aqState).toLocaleString()} are older alerts that the list does not include.`) }
          : filtered && AQ_ALERTS.length ? { title: opsTx("조건에 맞는 알림이 없습니다", "Nothing matches") }
          : { title: aqState === "open" ? opsTx("확인할 알림이 없습니다", "Nothing to check") : opsTx("해당하는 알림이 없습니다", "No such alert") }));
      }
      state.replaceChildren();
      kindsHost.replaceChildren();
      const groups = paintAlertTable(rows);
      const total = count(aqState);
      if (sum) {
        sum.textContent = [
          rows.length < total ? opsTx(`${total.toLocaleString()}건 중 최근 ${rows.length.toLocaleString()}건`, `Latest ${rows.length.toLocaleString()} of ${total.toLocaleString()}`) : aqItems(rows.length),
          groups.length < rows.length ? opsTx(`${groups.length.toLocaleString()}가지`, `${groups.length.toLocaleString()} kinds`) : "",
        ].filter(Boolean).join(" · ");
      }
    }

    /** One page of the table, with the same alerts in one row. Returns all rows. */
    function paintAlertTable(rows) {
      const groups = aqAlertGroups(rows);
      aqAlertPage = Math.min(Math.max(1, aqAlertPage), Math.ceil(groups.length / AQ_ALERT_PAGE_SIZE));
      const start = (aqAlertPage - 1) * AQ_ALERT_PAGE_SIZE;
      document.getElementById("aqAlertTableWrap").hidden = false;
      document.getElementById("aqLiveAlertsTableBody").replaceChildren(...groups.slice(start, start + AQ_ALERT_PAGE_SIZE).map(aqAlertRow));
      document.getElementById("aqAlertPager")?.replaceChildren(...(groups.length > AQ_ALERT_PAGE_SIZE ? [buildTablePager(groups.length, AQ_ALERT_PAGE_SIZE, aqAlertPage, (next) => { aqAlertPage = next; renderOpsAlerts(); })] : []));
      return groups;
    }

    /** The figures counted from the real alerts of the last days, or null when they could not be read. */
    const aqMeasurement = () => {
      const q = opsAlertQualityData?.measured_quality;
      return q?.total ? { days: Number(q.window_days) || 7, minutes: Number(q.short_minutes) || 10, total: q.total, kinds: aqList(q.kinds) } : null;
    };
    /** "1,416건 (64.4%)". A share without a basis stays "not measured", never 0%. */
    const aqPct = (n, pct) => (!Number.isFinite(pct) ? undefined : Number(n) > 0 && pct === 0 ? opsTx("0.1% 미만", "Under 0.1%") : `${pct}%`);
    const aqShare = (n, pct) => `${aqItems(Number(n) || 0)}${Number.isFinite(pct) ? ` (${aqPct(n, pct)})` : ""}`;

    const aqNotMeasuredText = () => opsTx("잦은 알림이 없다는 뜻이 아닙니다. 잠시 후 다시 시도해 주세요.", "This does not mean that no alert repeats. Check the connection and try again.");

    function aqShow(id, prepare) {
      prepare();
      document.getElementById(id)?.scrollIntoView({ block: "start", behavior: "smooth" });
    }

    function renderAlertFigures(core, signals) {
      const host = document.getElementById("aqFigures");
      if (!host) return;
      const ready = aqIsRead();
      const ack = opsAlertQualityData?.ack_summary || null;
      const m = aqMeasurement();
      const open = ack ? Number(ack.open || 0) : AQ_ALERTS.filter((a) => a.state === "open").length;
      const handled = ack ? Number(ack.handled || 0) : AQ_ALERTS.length - open;
      const total = ack ? Number(ack.total || 0) : AQ_ALERTS.length;
      const critical = ack?.open_by_severity ? Number(ack.open_by_severity.critical || 0) : AQ_ALERTS.filter((a) => a.state === "open" && a.severity === "critical").length;
      const kinds = aqOpenKinds().length;
      const noisy = core.length;
      const figure = (label, value, note, onOpen, alert, measured = true) => ({
        label,
        value: !ready && !aqUnreadReason ? "…" : ready && measured ? value : undefined,
        note: ready ? note : "",
        alert: ready && alert,
        onOpen: ready && measured && value ? onOpen : undefined,
      });
      const showState = (s) => aqShow("aqLiveAlertsCard", () => { aqState = s; aqListView = "alerts"; aqListChosen = true; aqAlertPage = 1; renderOpsAlerts(); });
      const showRules = (v) => aqShow("aqRulesCard", () => { aqViewMode = v; aqViewChosen = true; aqRulePage = 1; hydrateAlertQualityPanel(opsAlertQualityData); });
      host.replaceChildren(...window.FdaiParts.figures([
        figure(opsTx("확인할 알림", "Alerts to check"), open, open ? [critical ? opsTx(`긴급 ${critical.toLocaleString()}건`, `${critical.toLocaleString()} critical`) : "", kinds ? opsTx(`${kinds.toLocaleString()}가지 종류`, `${kinds.toLocaleString()} kinds`) : "", opsTx("보안 외 알림도 포함", "all topics, not only security")].filter(Boolean).join(" · ") : opsTx("모두 확인함", "All checked"), () => showState("open"), open > 0),
        figure(opsTx("처리한 알림", "Handled alerts"), handled, total ? opsTx(`전체 ${total.toLocaleString()}건의 ${((handled / total) * 100).toFixed(1)}%`, `${((handled / total) * 100).toFixed(1)}% of ${total.toLocaleString()}`) : opsTx("받은 알림 없음", "No alerts yet"), () => showState("all"), false),
        figure(opsTx("반복된 알림 종류", "Kinds with repeated alerts"), noisy, !m ? opsTx("측정 결과를 읽지 못함", "Measurement not read") : Number.isFinite(m.total.repeated_pct) ? opsTx(`최근 ${m.days}일 알림의 ${m.total.repeated_pct}%가 반복`, `${m.total.repeated_pct}% of alerts in ${m.days} days repeat`) : opsTx(`최근 ${m.days}일 동안 알림 없음`, `No alerts in ${m.days} days`), () => showRules("core"), false, Boolean(m)),
        figure(opsTx("분석기 신호", "Analyzer signals"), signals.length, signals.length ? opsTx("설정 점검에서 나온 신호", "From the configuration checks") : opsTx("찾은 것 없음", "None found"), () => showRules("signals"), false),
      ]).childNodes);
    }

    /** Two bars for each kind: the alerts it raised, and how many of them were different alerts. */
    function renderLiveAlertQualityChart(core) {
      const host = document.getElementById("aqChartHost");
      if (!host) return;
      const rows = core.slice(0, 5);
      const sig = JSON.stringify([document.documentElement.lang, rows.map((r) => [r.rule, r.figures.raised, r.figures.repeated])]);
      if (sig === lastAqChartSig && host.childElementCount) return;
      lastAqChartSig = sig;
      const max = Math.max(1, ...rows.map((r) => r.figures.raised));
      const bar = (tone, value, name) => domEl("span", { className: `aq-bar is-${tone}` },
        domEl("i", { style: `width:${Math.max(1, Math.round(((value || 0) / max) * 100))}%` }), domEl("b", { text: `${name} ${Number.isFinite(value) ? value.toLocaleString() : "-"}` }));
      host.replaceChildren(...rows.map((r) => domEl("button", {
        type: "button",
        className: "aq-bars",
        attrs: { "data-aq-bar-rule": r.rule, "data-no-float-open": "true" },
        on: { click: (ev) => openAlertRuleDetail(r, ev.currentTarget) },
      }, domEl("strong", { text: opsRuleText(r.rule) }), bar("sent", r.figures.raised, opsTx("받은 알림", "Alerts")), bar("events", r.figures.raised - r.figures.repeated, opsTx("서로 다른 알림", "Different alerts")))));
    }

    /** One alert kind that repeats, with what the figures say about it. */
    function aqKindRow(k) {
      const m = aqMeasurement();
      const most = (n) => Number(n) * 2 >= Number(k.raised);
      const short = most(k.ended_alone_shortly);
      const seldom = !(Number(k.repeated_pct) >= 10);
      return {
        kind: "core",
        rule: `alert:${k.category || ""}`,
        filterFacts: { severity: aqList(opsAlertQualityData?.ack_summary?.open_by_category).find((x) => x.category === k.category)?.severity },
        rawObservation: "",
        rawResourceRef: "",
        category: String(k.category || ""),
        figures: k,
        reason: short ? opsTx(`${m.minutes}분 안에 저절로 끝남`, `Ends by itself within ${m.minutes} minutes`)
          : seldom ? opsTx("가끔 반복", "Repeats now and then")
          : most(k.open_over_a_day) ? opsTx("반복되고 하루 넘게 확인하지 않음", "Repeats, and unchecked for over a day") : opsTx("같은 대상에서 반복", "Repeats on the same resource"),
        count: opsTx(`${Number(k.raised).toLocaleString()}건 중 ${Number(k.repeated).toLocaleString()}건 반복`, `${Number(k.repeated).toLocaleString()} of ${Number(k.raised).toLocaleString()} repeat`),
        countNum: Number(k.repeated) || 0,
        rec: short ? opsTx("조금 더 지켜본 뒤 알릴지 검토", "Consider waiting longer before alerting")
          : seldom ? opsTx("지금 조건을 유지해도 됨", "The current condition can stay") : opsTx("같은 알림을 하나로 묶을지 검토", "Consider merging the same alerts"),
        pick: `alert:${k.category || ""}|evaluation|`,
      };
    }

    /** Rows of the rule table: alert kinds that repeat first, then analyzer signals. */
    function aqRuleRows(d) {
      const rows = (aqMeasurement()?.kinds || []).filter((k) => Number(k.repeated) > 0).sort((x, y) => y.repeated - x.repeated).map(aqKindRow);
      aqList(d?.analyzer_findings).forEach((f) => {
        const code = (String(f.observation || "").match(/\(([a-z_]+(?::[\w-]+)?)\)\s*$/i) || [])[1] || "";
        const target = opsAlertTarget(f.resource_ref);
        rows.push({
          kind: "signal",
          rule: `analyzer:${f.signal || "signal"}`,
          filterFacts: { severity: f.severity, status: f.status || f.state, scope: f.subscription || f.scope_ref },
          scopeKey: f.subscription ? `scope:${f.subscription}` : "",
          target: target ? opsPair(target) : "",
          reasonCode: code,
          reason: code ? opsReasonText(code) : opsTx(humanizeIncidentText(String(f.observation || "")), String(f.observation || "")) || opsTx("이유 기록 없음", "No reason recorded"),
          rawObservation: String(f.observation || ""),
          rawResourceRef: String(f.resource_ref || ""),
          severity: String(f.severity || "").toLowerCase(),
          updatedAt: f.updated_at || "",
          count: "",
          countNum: 1,
          rec: opsFixStep(code) || opsTx("의도한 설정인지 확인", "Check that the setting is intended"),
          pick: `analyzer:${f.signal || "signal"}|evaluation|`,
        });
      });
      const seen = new Set();
      return rows.filter((r) => {
        const k = `${r.rule}|${r.rawObservation}|${r.rawResourceRef}`;
        return seen.has(k) ? false : Boolean(seen.add(k));
      });
    }

    function aqRuleEntries(rows) {
      const groups = new Map();
      rows.forEach((r) => {
        if (!groups.has(r.rule)) groups.set(r.rule, { items: [] });
        groups.get(r.rule).items.push(r);
      });
      const all = Array.from(groups.values());
      if (!aqRuleSort) return all.sort((x, y) => (x.items[0].kind === "core" ? 0 : 1) - (y.items[0].kind === "core" ? 0 : 1) || y.items[0].countNum - x.items[0].countNum || aqSevRank(x.items[0].severity) - aqSevRank(y.items[0].severity) || y.items.length - x.items.length);
      const of = (e) => ({ rule: opsRuleText(e.items[0].rule), reason: e.items[0].reason, rec: e.items[0].rec, count: e.items.reduce((n, r) => n + r.countNum, 0) }[aqRuleSort.key]);
      return all.sort((x, y) => (typeof of(x) === "number" ? of(x) - of(y) : String(of(x) || "").localeCompare(String(of(y) || ""), "ko")) * (aqRuleSort.dir === "descending" ? -1 : 1));
    }

    function openAlertRuleEntry(entry, trigger) {
      const r = entry.items[0];
      clearDeepLinkNotFound("alert-quality");
      if (r.kind === "core") return openAlertRuleDetail(r, trigger);
      return entry.items.length === 1 ? openAnalyzerSignalDetail(r, trigger) : openAnalyzerSignalGroup(entry.items, trigger);
    }

    function aqRuleRow(entry) {
      const r = entry.items[0];
      const n = entry.items.length;
      const names = Array.from(new Set(entry.items.map((x) => x.target).filter(Boolean)));
      const sub = r.kind === "core" ? "" : names.length > 2 ? opsTx(`${names.slice(0, 2).join(", ")} 외 ${names.length - 2}곳`, `${names.slice(0, 2).join(", ")} and ${names.length - 2} more`) : names.join(", ");
      const label = (ko, en) => ({ attrs: { "data-label": opsTx(ko, en) } });
      const row = domEl("tr", { attrs: { "data-aq-rule": r.rule } },
        domEl("td", { className: "ops-cell-main" }, domEl("strong", { text: opsRuleText(r.rule) }), sub ? domEl("small", { text: sub }) : null),
        domEl("td", { ...label("이유", "Reason"), text: r.reason }),
        domEl("td", { ...label("건수", "Count"), text: r.kind === "core" ? r.count : opsTx(`신호 ${n}건`, `${n} ${n === 1 ? "signal" : "signals"}`) }),
        domEl("td", { ...label("검토할 조건", "To review"), text: r.rec }),
        domEl("td", label("선택", "Choose"), domEl("button", { type: "button", className: "cs-btn cs-btn-sm", text: opsTx("초안에 넣기", "Use in draft"), attrs: { "data-aq-pick": r.pick, "data-no-float-open": "true" } })));
      return window.FdaiParts.drawer.bindRow(row, (node) => openAlertRuleEntry(entry, node));
    }

    const aqScopeChosen = () => (document.getElementById("aqScopeSelect")?.value || "all") !== "all";
    // The measurement covers every subscription together, so one subscription shows signals only.
    function aqInScope(r) {
      const scope = document.getElementById("aqScopeSelect")?.value || "all";
      return scope === "all" || r.rawResourceRef === scope || r.scopeKey === scope;
    }

    function syncAlertScopeSelect(d) {
      const select = document.getElementById("aqScopeSelect");
      if (!select) return;
      const scopes = new Set();
      aqList(d?.effective_scope?.monitoring?.entries).forEach((e) => scopes.add(e.subscription || e.address ? `scope:${e.subscription || e.address}` : ""));
      scopes.delete("");
      scopes.delete(undefined);
      const name = (scope) => hSub(String(scope).replace(/^scope:/i, ""));
      const chosen = select.value;
      setSelectOptions(select, [{ value: "all", label: opsTx("모든 평가 범위", "Every scope") }, ...Array.from(scopes, (s) => ({ value: s, label: name(s) }))]);
      if (scopes.has(chosen)) select.value = chosen;
    }

    function hydrateAlertQualityPanel(d) {
      if (!window.FdaiParts) {
        document.addEventListener("DOMContentLoaded", () => hydrateAlertQualityPanel(d), { once: true });
        return;
      }
      const fresh = d !== opsAlertQualityData || !AQ_ALERTS.length;
      // A link with a filter is about single alerts, which the list by work does not filter.
      if (!aqListChosen && Object.values(opsQueryFilters.get("alert-quality") || {}).some((v) => v && v !== "all")) aqListView = "alerts";
      if (fresh) aqWorksStale = true;
      if (aqWorksStale && aqListView === "works") readAlertWorks();
      if (fresh || !aqMutesRead) {
        readAlertMutes();
        readAlertEffect();
        if (aqListView === "oncall") readOnCall();
        if (aqListView === "remaining") readRemaining();
      }
      if (d) aqUnreadReason = "";
      opsAlertQualityData = d;
      syncLiveScopeSelects(d?.effective_scope);
      syncAlertScopeSelect(d);
      if (fresh) readDeletedAlerts();
      if (fresh) replaceArray(AQ_ALERTS, orderOperationalAlerts(aqList(d?.operational_alerts)).map(aqReadAlertRow));
      opsAlertQualityRows = aqRuleRows(d);
      syncOpsFilterControls("alert-quality");
      const inScope = opsAlertQualityRows.filter(aqInScope);
      const matched = inScope.filter((r) => matchesOpsQuery("alert-quality", r));
      const core = matched.filter((r) => r.kind === "core");
      const signals = matched.filter((r) => r.kind === "signal");
      // Open on a view that has rows; a view the reader picked stays, even when it is empty.
      if (!aqViewChosen && aqViewMode === "core" && !core.length && signals.length) aqViewMode = "all";
      renderAlertFigures(opsAlertQualityRows.filter((r) => r.kind === "core"), opsAlertQualityRows.filter((r) => r.kind === "signal"));
      renderOpsAlerts();
      syncAqViewChips(aqIsRead() ? core.length : undefined, signals.length, Boolean(aqMeasurement()) && !aqScopeChosen());
      renderAlertRules(matched, core, signals);
      syncAqRuleOptions(matched);
    }

    function renderAlertRules(matched, core, signals) {
      const tbody = document.getElementById("aqFindingsTableBody");
      const state = document.getElementById("aqRuleState");
      const wrap = document.getElementById("aqRuleTableWrap");
      const pager = document.getElementById("aqRulePager");
      const sum = document.getElementById("aqSuppressionBadge");
      const note = document.getElementById("aqAckBadge");
      if (!tbody || !state || !wrap) return;
      const ready = aqIsRead();
      const title = document.getElementById("aqChartTitle");
      if (title) title.textContent = aqViewMode === "signals" ? opsTx("분석기 신호", "Analyzer signals") : opsTx("알림 품질", "Alert quality");
      const chart = document.getElementById("aqChartHost");
      if (chart) chart.hidden = !ready || aqViewMode === "signals" || !core.length;
      renderLiveAlertQualityChart(ready ? core : []);
      const m = ready ? aqMeasurement() : null;
      if (note) {
        note.hidden = !ready || aqViewMode === "signals" || (!m && !opsAlertQualityRows.length);
        const t = m?.total;
        note.className = m ? "fp-figures" : "ops-note";
        note.replaceChildren(...(!m ? [
          domEl("strong", { text: opsTx("알림 품질 측정 결과를 불러오지 못했습니다. ", "The alert quality measurement could not be read. ") }),
          aqNotMeasuredText(),
        ] : window.FdaiParts.figures([
          { label: opsTx("반복된 알림", "Repeated alerts"), value: aqPct(t.repeated, t.repeated_pct), note: opsTx(`최근 ${m.days}일 ${Number(t.raised).toLocaleString()}건 중 ${Number(t.repeated).toLocaleString()}건`, `${Number(t.repeated).toLocaleString()} of ${Number(t.raised).toLocaleString()} in ${m.days} days`) },
          { label: opsTx("사람이 확인한 알림", "Checked by a person"), value: aqPct(t.answered, t.answered_pct), note: aqItems(t.answered) },
          ...(Number(t.closed_together) ? [{ label: opsTx("일괄 정리", "Closed together"), value: Number(t.closed_together).toLocaleString(), note: opsTx("하나씩 확인하지 않음", "Not checked one by one") }] : []),
          { label: opsTx("저절로 끝난 알림", "Ended by themselves"), value: Number(t.raised) ? Number(t.ended_alone).toLocaleString() : undefined, note: opsTx(`${m.minutes}분 안에 ${Number(t.ended_alone_shortly).toLocaleString()}건`, `${Number(t.ended_alone_shortly).toLocaleString()} within ${m.minutes} minutes`) },
          { label: opsTx("오탐 비율", "False alerts"), value: aqPct(t.judged_expected, t.expected_pct), note: Number(t.judged) ? opsTx(`판단한 ${Number(t.judged).toLocaleString()}건 중 정상 작업`, `Expected work, of ${Number(t.judged).toLocaleString()} judged`) : opsTx("판단한 알림이 아직 없음", "No alert judged yet") },
        ]).childNodes));
      }
      const blank = (node) => {
        wrap.hidden = true;
        tbody.replaceChildren();
        pager?.replaceChildren();
        state.replaceChildren(node);
        if (sum) sum.textContent = "";
      };
      if (aqUnreadReason) return blank(opsUnreadState("alert-quality", opsTx("알림 품질을 불러오지 못했습니다", "Alert quality could not be read")));
      if (!ready) return blank(window.FdaiParts.loading(3, opsTx("알림 품질을 읽는 중", "Reading alert quality")));
      const rows = aqViewMode === "core" ? core : aqViewMode === "signals" ? signals : matched;
      if (!rows.length) {
        const m0 = aqMeasurement();
        if (aqViewMode === "core" && !m0) return blank(window.FdaiParts.state("unavailable", { title: opsTx("알림 품질 측정 결과를 불러오지 못했습니다", "The alert quality measurement could not be read"), text: aqNotMeasuredText(), onRetry: () => opsReadAgain("alert-quality") }));
        if (aqViewMode === "core" && aqScopeChosen()) return blank(window.FdaiParts.state("empty", { title: opsTx("알림 품질은 전체 범위로만 측정합니다", "Alert quality is measured for every scope together"), text: opsTx("'모든 평가 범위'를 고르면 결과가 나옵니다.", "Choose \"Every scope\" to see the result.") }));
        return blank(window.FdaiParts.state("empty", { title: aqViewMode === "core" && !opsAlertQualityRows.some((r) => r.kind === "core") ? opsTx("반복된 알림이 없습니다", "No alert repeats") : opsTx("조건에 맞는 항목이 없습니다", "Nothing matches") }));
      }
      state.replaceChildren();
      wrap.hidden = false;
      const entries = aqRuleEntries(rows);
      aqRulePage = Math.min(Math.max(1, aqRulePage), Math.ceil(entries.length / AQ_RULE_PAGE_SIZE));
      const start = (aqRulePage - 1) * AQ_RULE_PAGE_SIZE;
      if (sum) sum.textContent = opsTx(`${entries.length.toLocaleString()}가지`, `${entries.length.toLocaleString()} kinds`);
      tbody.replaceChildren(...entries.slice(start, start + AQ_RULE_PAGE_SIZE).map(aqRuleRow));
      bindAqPickButtons(tbody);
      pager?.replaceChildren(...(entries.length > AQ_RULE_PAGE_SIZE ? [buildTablePager(entries.length, AQ_RULE_PAGE_SIZE, aqRulePage, (next) => { aqRulePage = next; hydrateAlertQualityPanel(opsAlertQualityData); })] : []));
    }

    /** What the draft form can change. */
    function syncAqRuleOptions(rows) {
      const select = document.getElementById("aqRuleSelect");
      if (!select) return;
      const byRule = new Map();
      rows.forEach((r) => { if (!byRule.has(r.rule)) byRule.set(r.rule, opsRuleText(r.rule)); });
      const twice = (label) => Array.from(byRule.values()).filter((x) => x === label).length > 1;
      const chosen = select.value;
      setSelectOptions(select, Array.from(byRule, ([value, label]) => ({ value, label: twice(label) ? opsTx(`${label} (${value.startsWith("analyzer:") ? "분석기 신호" : "알림 종류"})`, `${label} (${value.startsWith("analyzer:") ? "analyzer" : "alerts"})`) : label })), opsTx("선택할 규칙 없음", "No rule to choose"));
      if (byRule.has(chosen)) select.value = chosen;
      updateAqPreview();
    }

    document.querySelectorAll("[data-aq-state]").forEach((chip) => chip.addEventListener("click", () => {
      aqState = chip.getAttribute("data-aq-state") || "open";
      aqListView = "alerts";
      aqAlertPage = 1;
      renderOpsAlerts();
      window.fdaiAnnounce?.(document.getElementById("aqLiveAlertsCountBadge")?.textContent || "");
    }));
    document.querySelectorAll("[data-aq-list]").forEach((tab) => tab.addEventListener("click", () => {
      aqListView = tab.getAttribute("data-aq-list") || "alerts";
      aqListChosen = true;
      opsWriteUrl({ list: aqListView === "works" ? "" : aqListView });
      if (aqListView === "works" && aqWorksStale && aqIsRead()) readAlertWorks();
      if (aqListView === "muted") readAlertMutes();
      if (aqListView === "effect") readAlertEffect();
      if (aqListView === "oncall") readOnCall();
      if (aqListView === "remaining") readRemaining();
      aqAlertPage = 1;
      renderOpsAlerts();
    }));
    ["aqStateTabs", "aqListTabs"].forEach((id) => opsArrowTabs(document.getElementById(id)));
    ["aqLiveAlertsTableBody", "aqFindingsTableBody"].forEach((id) => opsArrowRows(document.getElementById(id)));
    document.getElementById("aqGroupBtn")?.addEventListener("click", () => { aqGrouped = !aqGrouped; aqAlertPage = 1; renderOpsAlerts(); });
    document.getElementById("aqScopeSelect")?.addEventListener("change", () => { aqRulePage = 1; if (opsAlertQualityData) hydrateAlertQualityPanel(opsAlertQualityData); });
    // The table shows one page, so a column sort has to order the whole list before paging.
    document.getElementById("aqFindingsTable")?.addEventListener("fdai:sort", (ev) => {
      ev.preventDefault();
      aqRuleSort = ev.detail;
      aqRulePage = 1;
      if (opsAlertQualityData) hydrateAlertQualityPanel(opsAlertQualityData);
    });
