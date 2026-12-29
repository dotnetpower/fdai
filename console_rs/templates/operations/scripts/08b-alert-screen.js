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
    const AQ_LIST_TEXT = { alerts: ["알림 목록", "Alerts"], kinds: ["종류별 건수", "By kind"] };
    const AQ_VIEW_TEXT = {
      core: ["핵심 알림 규칙만", "Core alert rules"],
      signals: ["분석기 세부 신호", "Analyzer signals"],
      all: ["전체 보기", "Everything"],
    };
    let aqUnreadReason = "";
    let aqState = "open";
    let aqListView = "alerts";
    let aqAlertPage = 1;
    let aqRulePage = 1;
    let aqGrouped = true;
    let aqRuleSort = null;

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
      const en = raw.replace(/^(?:\[shadow\]|Azure Policy NonCompliant:)\s*/i, "")
        .replace(/^Forseti T0 OPA Violation:\s*(\S+)$/i, (_, ref) => `Policy violation: ${OPS_RULE_TEXT[ref.toLowerCase()]?.[1] || ref}`);
      const at = al.detected_at || al.updated_at || "";
      const ruleRef = String(al.observation || "").match(/^([a-z0-9-]+(?:\.[a-z0-9-]+)+) - \S+ \((\S+)\)$/i);
      const state = String(al.state || "open").toLowerCase();
      const severity = String(al.severity || "").toLowerCase();
      return {
        al, id, reading, raw, at, state, severity,
        atMs: Date.parse(at) || 0,
        title: reading.title ? opsPair(reading.title) : opsTx(opsAlertTitleKo(al.title) || humanizeIncidentText(raw), en),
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

    function aqAlertGroups(rows) {
      if (!aqGrouped) return rows.map((a) => ({ name: a.title, items: [a] }));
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

    async function acknowledgeOpsAlert(id, btn) {
      if (!btn || btn.disabled) return;
      const label = btn.textContent;
      btn.disabled = true;
      btn.textContent = opsTx("처리 중...", "Working...");
      let said = "";
      try {
        const resp = await fetch("/api/v1/operations/observability-closed-loop/ack", {
          method: "POST",
          headers: { "Content-Type": "application/json", Accept: "application/json" },
          body: JSON.stringify({ alert_id: id }),
        });
        const body = await resp.json().catch(() => ({}));
        if (resp.ok && body.acknowledged) {
          showToast(opsTx("알림을 확인 처리했습니다.", "The alert is acknowledged."));
          if (window.FdaiParts.drawer.isOpen()) window.FdaiParts.drawer.close();
          opsReadAgain("alert-quality");
          return;
        }
        said = body.error || body.status || String(resp.status);
      } catch (_err) {
        said = "network";
      }
      btn.disabled = false;
      btn.textContent = label;
      showToast(said === "db_writes_disabled"
        ? opsTx("이 콘솔은 읽기 전용이라 확인 처리하지 못했습니다. 관리자에게 쓰기 설정을 요청하세요.", "Not acknowledged, because this Console is read-only. Ask an administrator to allow writes.")
        : said === "network"
        ? opsTx("연결 문제로 확인 처리하지 못했습니다. 다시 시도하세요.", "Not acknowledged, because the connection failed. Try again.")
        : opsTx(`확인 처리하지 못했습니다: ${said}`, `Not acknowledged: ${said}`));
    }

    function aqAckButton(id) {
      return domEl("button", {
        type: "button",
        className: "cs-btn cs-btn-sm",
        text: opsTx("확인 처리", "Acknowledge"),
        attrs: { "data-aq-ack-id": id, "data-no-float-open": "true" },
        on: { click: (ev) => { ev.stopPropagation(); acknowledgeOpsAlert(id, ev.currentTarget); } },
      });
    }

    function openOpsAlert(a, trigger) {
      const { al, reading } = a;
      const source = al.source ? opsAlertSourceKo(al.source) || hRes(al.source) : "";
      const reason = a.reasonCode ? opsReasonText(a.reasonCode) : "";
      const decided = { promoted: ["인시던트로 승격함", "Promoted to an incident"], expected_work: ["정상 작업으로 확인함", "Marked as planned work"] }[al.disposition];
      const auditQuery = leafResourceName(al.resource) || a.target;
      const nowhere = opsTx("대상 기록 없음", "no recorded target");
      clearDeepLinkNotFound("alert-quality");
      return window.FdaiParts.drawer.open({
        id: a.id,
        title: a.title,
        badge: aqSeverity(a.severity),
        meta: opsTx(...(AQ_STATE_TEXT[a.state] || AQ_STATE_TEXT.open)),
        summary: reading.summary ? opsPair(reading.summary) : opsTx(`${a.target || nowhere}에서 확인된 문제: ${reason || a.title}.`, `Problem found on ${a.target || nowhere}: ${reason || a.title.replace(/[.]$/, "")}.`),
        targets: a.target ? [{ name: a.target, icon: iconForResourceType(al.resource) }] : [],
        facts: [
          [opsTx("발생 시각", "Detected"), a.atMs ? formatEventClockWithDate(a.at) : ""],
          source ? [opsTx("감지한 곳", "Detected by"), opsTx(source, opsEnOf(source))] : null,
          [opsTx("종류", "Kind"), a.kindName],
          ...reading.facts.map(([label, value]) => [opsPair(label), opsPair(value)]),
          al.acknowledged_by ? [opsTx("확인한 사람", "Acknowledged by"), al.acknowledged_by] : null,
          decided ? [opsTx("사람의 판단", "Decision"), [opsPair(decided), al.disposition_reason].filter(Boolean).join(" · ")] : null,
        ].filter(Boolean),
        sections: a.state === "open" && !al.incident_is_open ? [{ title: opsTx("판단하기", "Decide"), node: mountAlertDecision(a.id, a.title, aqAckButton(a.id)) }] : [],
        next: {
          ...(a.state === "resolved" ? { text: opsTx("해결된 알림이라 할 일이 없습니다.", "This alert is resolved. Nothing needs to be done.") } : { steps: [opsFixStep(a.reasonCode) || opsPair(reading.next)] }),
          links: [
            a.kind === "unauthorized_change" && !window.fdaiIsPanelDisabled?.("change-calendar") ? { label: opsTx("변경 캘린더 열기", "Open the change calendar"), href: "/operations/change-calendar" } : null,
            al.incident_id ? { label: opsTx("연결된 인시던트 열기", "Open the linked incident"), href: buildPanelItemUrl("incidents", al.incident_id) } : null,
            auditQuery ? { label: opsTx("관련 운영 이력 검색", "Search the related history"), href: buildAuditSearchUrl(auditQuery) } : null,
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
        sections: [{
          title: opsTx("알림", "Alerts"),
          count: aqItems(n),
          list: group.items.slice().sort((x, y) => y.atMs - x.atMs).map((a) => ({
            name: same ? a.target || a.title : a.title,
            sub: a.atMs ? formatEventClockWithDate(a.at) : "",
            onOpen: () => openOpsAlert(a, true),
          })),
        }],
        next: first.state === "resolved" ? null : { steps: [opsFixStep(first.reasonCode) || opsPair(first.reading.next), first.state === "open" ? opsTx("알림을 하나씩 열어 확인 처리하거나 인시던트로 승격하세요.", "Open each alert to acknowledge it or promote it to an incident.") : ""].filter(Boolean) },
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
          list: listed.map((a) => ({ name: a.title, sub: [a.target, a.atMs ? formatEventClockWithDate(a.at) : ""].filter(Boolean).join(" · "), onOpen: () => openOpsAlert(a, true) })),
          empty: opsTx("최근에 받은 목록에는 이 종류의 알림이 없습니다.", "The latest list has no alert of this kind."),
        }],
        next: { steps: [opsPair(opsReadAlert({ category: kind.category, title: "" }).next)] },
        refs: [[opsTx("종류 ID", "Kind ID"), kind.category]],
        context: { source_domain: "operations", source_panel: "alert-quality", entity_kind: "metric", raw_reason: kind.category },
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
        domEl("td", { ...label("최근 발생", "Latest"), className: "ops-cell-time", text: newest.atMs ? formatEventClockWithDate(newest.at) : opsTx("기록 없음", "Not recorded") }),
        domEl("td", label("할 일", "Action"), a.state !== "open"
          ? opsTx(...(AQ_STATE_TEXT[a.state] || AQ_STATE_TEXT.open))
          : n > 1 ? domEl("span", { className: "ops-note", text: opsTx("열어서 확인", "Open to check") }) : aqAckButton(a.id)));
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
      opsPaintChips("data-aq-list", aqListView, AQ_LIST_TEXT, null);
      const byKind = aqListView === "kinds";
      const groupBtn = document.getElementById("aqGroupBtn");
      if (groupBtn) {
        groupBtn.setAttribute("aria-pressed", String(aqGrouped));
        groupBtn.hidden = byKind;
      }
      const blank = (node) => {
        wrap.hidden = true;
        tbody.replaceChildren();
        pager?.replaceChildren();
        kindsHost.replaceChildren();
        state.replaceChildren(node);
        if (sum) sum.textContent = "";
      };
      if (aqUnreadReason) return blank(opsUnreadState("alert-quality", opsTx("알림을 읽지 못했습니다", "The alerts could not be read")));
      if (!ready) return blank(window.FdaiParts.loading(6, opsTx("알림을 읽는 중", "Reading the alerts")));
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
      wrap.hidden = false;
      const groups = aqAlertGroups(rows);
      aqAlertPage = Math.min(Math.max(1, aqAlertPage), Math.ceil(groups.length / AQ_ALERT_PAGE_SIZE));
      const start = (aqAlertPage - 1) * AQ_ALERT_PAGE_SIZE;
      const total = count(aqState);
      if (sum) {
        sum.textContent = [
          rows.length < total ? opsTx(`${total.toLocaleString()}건 중 최근 ${rows.length.toLocaleString()}건`, `Latest ${rows.length.toLocaleString()} of ${total.toLocaleString()}`) : aqItems(rows.length),
          groups.length < rows.length ? opsTx(`${groups.length.toLocaleString()}가지`, `${groups.length.toLocaleString()} kinds`) : "",
        ].filter(Boolean).join(" · ");
      }
      tbody.replaceChildren(...groups.slice(start, start + AQ_ALERT_PAGE_SIZE).map(aqAlertRow));
      pager?.replaceChildren(...(groups.length > AQ_ALERT_PAGE_SIZE ? [buildTablePager(groups.length, AQ_ALERT_PAGE_SIZE, aqAlertPage, (next) => { aqAlertPage = next; renderOpsAlerts(); })] : []));
    }

    /** When the rule measurement was made, and whether it is still valid. */
    function aqMeasurement() {
      const a = aqList(opsAlertQualityData?.reports)[0]?.payload?.assessment;
      if (!a) return null;
      const end = Date.parse(a.window_end || a.observed_at || "");
      const valid = Date.parse(a.valid_until || "");
      const day = (ms) => formatEventClockWithDate(ms).replace(/,?\s*\d{1,2}:\d{2}.*$/, "").replace(/[.,\s]+$/, "");
      return { a, day: end ? day(end) : "", old: Boolean(valid) && valid < Date.now() };
    }

    const aqNotMeasuredText = () => opsTx("잦은 알림이 없다는 뜻이 아닙니다. 되풀이된 실제 알림은 운영 알림 목록에서 묶어 볼 수 있습니다.", "This does not mean that no rule repeats alerts. The list of operational alerts groups the real alerts that repeat.");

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
      const noisy = core.filter((r) => !r.isProtected).length;
      const figure = (label, value, note, onOpen, alert, measured = true) => ({
        label,
        value: !ready && !aqUnreadReason ? "…" : ready && measured ? value : undefined,
        note: ready ? note : "",
        alert: ready && alert,
        onOpen: ready && measured && value ? onOpen : undefined,
      });
      const showState = (s) => aqShow("aqLiveAlertsCard", () => { aqState = s; aqListView = "alerts"; aqAlertPage = 1; renderOpsAlerts(); });
      const showRules = (v) => aqShow("aqRulesCard", () => { aqViewMode = v; aqViewChosen = true; aqRulePage = 1; hydrateAlertQualityPanel(opsAlertQualityData); });
      host.replaceChildren(...window.FdaiParts.figures([
        figure(opsTx("확인할 알림", "Alerts to check"), open, open ? [critical ? opsTx(`긴급 ${critical.toLocaleString()}건`, `${critical.toLocaleString()} critical`) : "", kinds ? opsTx(`${kinds.toLocaleString()}가지 종류`, `${kinds.toLocaleString()} kinds`) : ""].filter(Boolean).join(" · ") : opsTx("모두 확인함", "All checked"), () => showState("open"), open > 0),
        figure(opsTx("처리한 알림", "Handled alerts"), handled, total ? opsTx(`전체 ${total.toLocaleString()}건의 ${((handled / total) * 100).toFixed(1)}%`, `${((handled / total) * 100).toFixed(1)}% of ${total.toLocaleString()}`) : opsTx("받은 알림 없음", "No alerts yet"), () => showState("all"), false),
        figure(opsTx("같은 알림이 잦은 규칙", "Rules that repeat alerts"), noisy, m ? opsTx(`${m.day} 측정${m.old ? " · 오래된 결과" : ""}`, `Measured ${m.day}${m.old ? " · outdated" : ""}`) : opsTx("아직 측정하지 않음", "Not measured yet"), () => showRules("core"), false, Boolean(m)),
        figure(opsTx("분석기 신호", "Analyzer signals"), signals.length, signals.length ? opsTx("설정 점검에서 나온 신호", "From the configuration checks") : opsTx("찾은 것 없음", "None found"), () => showRules("signals"), false),
      ]).childNodes);
    }

    /** Two bars for each rule: the alerts it sent, and the events that caused them. */
    function renderLiveAlertQualityChart(core) {
      const host = document.getElementById("aqChartHost");
      if (!host) return;
      const rows = core.filter((r) => Number.isFinite(r.deliveries) || Number.isFinite(r.episodes));
      const sig = JSON.stringify([document.documentElement.lang, rows.map((r) => [r.rule, r.deliveries, r.episodes])]);
      if (sig === lastAqChartSig && host.childElementCount) return;
      lastAqChartSig = sig;
      const max = Math.max(1, ...rows.flatMap((r) => [r.deliveries || 0, r.episodes || 0]));
      const bar = (tone, value, name) => domEl("span", { className: `aq-bar is-${tone}` },
        domEl("i", { style: `width:${Math.max(1, Math.round(((value || 0) / max) * 100))}%` }), domEl("b", { text: `${name} ${Number.isFinite(value) ? value.toLocaleString() : "-"}` }));
      host.replaceChildren(...rows.slice(0, 8).map((r) => domEl("button", {
        type: "button",
        className: "aq-bars",
        attrs: { "data-aq-bar-rule": r.rule, "data-no-float-open": "true" },
        on: { click: (ev) => openAlertRuleDetail(r, ev.currentTarget) },
      }, domEl("strong", { text: opsRuleText(r.rule) }), bar("sent", r.deliveries, opsTx("보낸 알림", "Alerts sent")), bar("events", r.episodes, opsTx("실제 사건", "Actual events")))));
    }

    /** Rows of the rule table: measured alert rules first, then analyzer signals. */
    function aqRuleRows(d) {
      const plans = aqList(d?.plans).map((p) => p?.payload?.plan).filter(Boolean);
      const bare = (v) => String(v || "").toLowerCase().replace(/^rule:/, "");
      const rows = [];
      aqList(d?.reports).slice(0, 3).forEach((rep) => {
        const a = rep?.payload?.assessment;
        aqList(a?.findings).forEach((f) => {
          const plan = plans.find((p) => [p.target_rule_ref, p.rule_ref, p.rule_id, p.treatment?.rule_ref, p.treatment?.target_ref].some((v) => v && bare(v) === bare(f.rule_ref)));
          const ev = plan?.treatment?.evaluation || null;
          const threshold = ev && ev.threshold != null ? String(ev.threshold) : "";
          const minutes = ev?.window_seconds ? Math.round(ev.window_seconds / 60) : 0;
          const guard = Boolean(f.protected);
          const metric = ev ? hMetric(ev.metric_ref) : "";
          rows.push({
            kind: "core",
            rule: f.rule_ref || "rule:unknown",
            filterFacts: { severity: f.severity, status: f.status || f.reason, scope: a?.scope_ref },
            reason: guard ? opsTx("중요한 규칙이라 줄이지 않음", "Important rule, never reduced") : opsReasonText(f.reason || "flapping"),
            rawObservation: "",
            rawResourceRef: a?.scope_ref || "",
            deliveries: Number(f.observed_deliveries ?? NaN),
            episodes: Number(f.source_episodes ?? NaN),
            reasonCode: String(f.reason || ""),
            isProtected: guard,
            count: typeof f.observed_deliveries === "number" ? opsTx(`알림 ${f.observed_deliveries}건 · 사건 ${f.source_episodes ?? "-"}건`, `${f.observed_deliveries} alerts · ${f.source_episodes ?? "-"} events`) : opsTx("미측정", "Not measured"),
            countNum: Number(f.observed_deliveries) || 0,
            rec: guard ? opsTx("그대로 유지", "Keep as it is") : ev
              ? opsTx(`${metric} > ${threshold || "-"}${minutes ? ` (${minutes}분 동안)` : ""}`, `${opsEnOf(metric)} > ${threshold || "-"}${minutes ? ` (over ${minutes} min)` : ""}`)
              : opsTx("임계치와 평가 시간 검토", "Review the threshold and the window"),
            pick: `${f.rule_ref || "rule:unknown"}|${plan?.treatment?.kind || "evaluation"}|${threshold}`,
          });
        });
      });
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
        const key = r.kind === "core" ? `${r.rule}|${r.rawResourceRef}` : r.rule;
        if (!groups.has(key)) groups.set(key, { items: [] });
        groups.get(key).items.push(r);
      });
      const all = Array.from(groups.values());
      if (!aqRuleSort) return all.sort((x, y) => (x.items[0].kind === "core" ? 0 : 1) - (y.items[0].kind === "core" ? 0 : 1) || aqSevRank(x.items[0].severity) - aqSevRank(y.items[0].severity) || y.items.length - x.items.length);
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
        domEl("td", label("선택", "Choose"), r.isProtected ? null : domEl("button", { type: "button", className: "cs-btn cs-btn-sm", text: opsTx("제안에 반영", "Use in draft"), attrs: { "data-aq-pick": r.pick, "data-no-float-open": "true" } })));
      return window.FdaiParts.drawer.bindRow(row, (node) => openAlertRuleEntry(entry, node));
    }

    function aqInScope(r) {
      const scope = document.getElementById("aqScopeSelect")?.value || "all";
      return scope === "all" || r.rawResourceRef === scope || r.scopeKey === scope;
    }

    function syncAlertScopeSelect(d) {
      const select = document.getElementById("aqScopeSelect");
      if (!select) return;
      const scopes = new Set();
      aqList(d?.reports).forEach((r) => scopes.add(r?.payload?.assessment?.scope_ref));
      aqList(d?.plans).forEach((p) => scopes.add(p?.payload?.plan?.scope_ref));
      aqList(d?.effective_scope?.monitoring?.entries).forEach((e) => scopes.add(e.subscription || e.address ? `scope:${e.subscription || e.address}` : ""));
      scopes.delete("");
      scopes.delete(undefined);
      const name = (scope) => {
        const clean = String(scope).replace(/^scope:/i, "");
        return clean.toLowerCase() === "azure-monitor-default" ? opsTx("Azure Monitor 기본 범위", "Azure Monitor default scope") : hSub(clean);
      };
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
      if (d) aqUnreadReason = "";
      opsAlertQualityData = d;
      syncLiveScopeSelects(d?.effective_scope);
      syncAlertScopeSelect(d);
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
      syncAqViewChips(aqIsRead() ? core.length : undefined, signals.length);
      renderAlertRules(matched, core, signals);
      syncAqRuleOptions(matched, aqList(d?.plans)[0]?.payload?.plan);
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
      if (title) title.textContent = ready && !aqMeasurement() ? opsTx("알림 규칙과 분석기 신호", "Alert rules and analyzer signals") : opsTx("같은 알림이 잦은 규칙", "Rules that repeat alerts");
      const chart = document.getElementById("aqChartHost");
      if (chart) chart.hidden = !ready || aqViewMode === "signals" || !core.length;
      renderLiveAlertQualityChart(ready ? core : []);
      const m = ready ? aqMeasurement() : null;
      if (note) {
        const sent = Number(m?.a.confirmed_deliveries);
        const seen = Number(m?.a.acknowledgements);
        note.hidden = !ready || aqViewMode === "signals" || (!m && !opsAlertQualityRows.length);
        note.className = m?.old ? "ops-notice" : "ops-note";
        note.replaceChildren(...(!m ? [
          domEl("strong", { text: opsTx("알림 규칙은 아직 측정하지 않았습니다. ", "The alert rules have not been measured yet. ") }),
          aqNotMeasuredText(),
        ] : [
          m.old ? domEl("strong", { text: opsTx("오래된 측정 결과입니다. ", "This measurement is outdated. ") }) : "",
          opsTx(`${m.day}에 끝난 하루 동안의 기록입니다.`, `It covers the day that ended on ${m.day}.`),
          Number.isFinite(sent) && sent > 0 && Number.isFinite(seen) ? opsTx(` 보낸 알림 ${sent.toLocaleString()}건 중 ${seen.toLocaleString()}건(${((seen / sent) * 100).toFixed(1)}%)을 사람이 확인했습니다.`, ` People acknowledged ${seen.toLocaleString()} of ${sent.toLocaleString()} alerts (${((seen / sent) * 100).toFixed(1)}%).`) : "",
        ]));
      }
      const blank = (node) => {
        wrap.hidden = true;
        tbody.replaceChildren();
        pager?.replaceChildren();
        state.replaceChildren(node);
        if (sum) sum.textContent = "";
      };
      if (aqUnreadReason) return blank(opsUnreadState("alert-quality", opsTx("알림 규칙 측정 결과를 읽지 못했습니다", "The rule measurement could not be read")));
      if (!ready) return blank(window.FdaiParts.loading(3, opsTx("알림 규칙을 읽는 중", "Reading the alert rules")));
      const rows = aqViewMode === "core" ? core : aqViewMode === "signals" ? signals : matched;
      if (!rows.length) {
        return blank(window.FdaiParts.state("empty", !opsAlertQualityRows.length
          ? { title: opsTx("아직 측정한 결과가 없습니다", "Nothing has been measured yet"), text: aqNotMeasuredText() }
          : aqViewMode === "core" && signals.length ? { title: opsTx("측정한 알림 규칙이 없습니다", "No alert rule was measured"), text: opsTx(`분석기 신호 ${signals.length}건은 '분석기 세부 신호'에 있습니다.`, `${signals.length} analyzer signals are under "Analyzer signals".`) }
          : { title: opsTx("조건에 맞는 항목이 없습니다", "Nothing matches") }));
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

    /** Rules the draft form can change. The plan's value belongs to its own rule only. */
    function syncAqRuleOptions(rows, plan) {
      const select = document.getElementById("aqRuleSelect");
      if (!select) return;
      const byRule = new Map();
      rows.forEach((r) => { if (!r.isProtected && !byRule.has(r.rule)) byRule.set(r.rule, opsRuleText(r.rule)); });
      const twice = (label) => Array.from(byRule.values()).filter((x) => x === label).length > 1;
      const chosen = select.value;
      setSelectOptions(select, Array.from(byRule, ([value, label]) => ({ value, label: twice(label) ? opsTx(`${label} (${value.startsWith("analyzer:") ? "분석기 신호" : "알림 규칙"})`, `${label} (${value.startsWith("analyzer:") ? "analyzer" : "alert rule"})`) : label })), opsTx("선택할 규칙 없음", "No rule to choose"));
      if (byRule.has(chosen)) select.value = chosen;
      const input = document.getElementById("aqValueInput");
      const threshold = plan?.treatment?.evaluation?.threshold;
      if (input && !input.value && threshold != null && select.value === plan?.treatment?.target_ref) input.value = String(threshold);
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
