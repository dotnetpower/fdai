// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    /* ---------------- PARTS SHARED BY THE FINDINGS SCREENS ---------------- */
    /** Reads a panel again from the server, also when it was read a moment ago. */
    function opsReadAgain(panelId) {
      opsPanelFetchedAt.delete(panelId);
      return probeActivePanelApi(panelId, { force: true });
    }

    /** Writes view and filter choices to the address; an empty value removes the name. */
    function opsWriteUrl(values) {
      if (typeof window.FdaiUrlState?.set === "function") window.FdaiUrlState.set(values);
      else window.fdaiOpsUrlSet?.(values);
    }

    const OPS_SEVERITY_TEXT = { ...INC_SEVERITY, unknown: ["미판정", "Not rated"] };

    /** Marks the chosen chip of a group and writes how many rows each choice has. */
    function opsPaintChips(attr, chosen, labels, counts) {
      document.querySelectorAll(`[${attr}]`).forEach((chip) => {
        const key = chip.getAttribute(attr) || "all";
        const on = key === chosen;
        chip.classList.toggle("is-active", on);
        chip.setAttribute(chip.getAttribute("role") === "tab" ? "aria-selected" : "aria-pressed", String(on));
        const name = labels[key] ? opsTx(...labels[key]) : "";
        if (!name) return;
        const n = counts?.[key];
        // A group that most installations never have shows up only when it holds something.
        if ("whenAny" in chip.dataset) chip.hidden = !n && !on;
        chip.replaceChildren(name, ...(Number.isFinite(n) ? [domEl("span", { text: n.toLocaleString() })] : []));
      });
    }

    /** Up and Down move between the rows of a table that opens its rows. */
    function opsArrowRows(tbody) {
      tbody?.addEventListener("keydown", (ev) => {
        if ((ev.key !== "ArrowDown" && ev.key !== "ArrowUp") || !(ev.target instanceof HTMLTableRowElement)) return;
        const rows = Array.from(tbody.querySelectorAll("tr[data-fp-open]"));
        const at = rows.indexOf(ev.target);
        if (at < 0) return;
        ev.preventDefault();
        ev.stopPropagation();
        rows[(at + (ev.key === "ArrowDown" ? 1 : -1) + rows.length) % rows.length].focus();
      });
    }

    /** Left, Right, Home and End move between the tabs of a tab list. */
    function opsArrowTabs(list) {
      list?.addEventListener("keydown", (ev) => {
        if (!["ArrowRight", "ArrowLeft", "Home", "End"].includes(ev.key)) return;
        const tabs = Array.from(list.querySelectorAll('[role="tab"]'));
        if (!tabs.length) return;
        ev.preventDefault();
        const at = Math.max(0, tabs.indexOf(document.activeElement));
        const next = { Home: 0, End: tabs.length - 1 }[ev.key] ?? (at + (ev.key === "ArrowRight" ? 1 : -1) + tabs.length) % tabs.length;
        tabs[next].focus();
        tabs[next].click();
      });
    }

    /** Table with every given row, for a CSV file of the whole list and not only of the page on screen. */
    function opsCsvTable(head, rows) {
      const line = (cells, tag) => domEl("tr", null, ...cells.map((c) => domEl(tag, { text: c == null ? "" : String(c) })));
      return domEl("table", null, domEl("thead", null, line(head, "th")), domEl("tbody", null, ...rows.map((r) => line(r, "td"))));
    }

    /** Copy and checklist buttons at the end of a drawer. */
    function opsDrawerTools(data, label, todo, meta) {
      const quiet = (text, surface, run) => domEl("button", {
        type: "button",
        className: "cs-btn",
        text,
        attrs: { "data-no-float-open": "true", "data-action-surface": surface },
        on: { click: (ev) => run(ev.currentTarget) },
      });
      return {
        title: opsTx("남기기", "Keep"),
        node: opsToolRow(
          quiet(opsTx("요약 데이터 복사", "Copy summary data"), "copy", (btn) => opsCopyJson(data, label, btn)),
          quiet(opsTx("체크리스트에 추가", "Add to checklist"), "none", (btn) => opsAddChecklist(todo, meta, btn))
        ),
      };
    }

    /** State of a list that could not be read. */
    function opsUnreadState(panelId, title) {
      return window.FdaiParts.state("unavailable", {
        title,
        text: opsTx("문제가 없다는 뜻이 아닙니다. 잠시 후 다시 시도해 주세요.", "This does not mean that nothing is wrong. Check the connection and try again."),
        onRetry: () => opsReadAgain(panelId),
      });
    }

    /* ---------------- 4. VULNERABILITIES AND EXPOSURE ---------------- */
    let VR_BACKEND_SUMMARY = null;
    let vrUnreadReason = "";
    let vrPage = 1;
    let vrKevOnly = false;
    let vrGrouped = true;
    let vrSort = null;
    let vrActiveView = "risk";
    const VR_PAGE_SIZE = 15;

    const VR_TIER_TEXT = {
      all: ["전체", "All"],
      confirmed: ["확인된 취약점", "Confirmed vulnerabilities"],
      latent: ["노출 · 설정 위험", "Exposure and settings"],
      predictive: ["사전 점검 신호", "Early signals"],
    };
    const VR_EXP_TEXT = {
      all: ["전체", "All"],
      exposed: ["외부 노출", "Exposed"],
      not_deployed: ["미배포", "Not deployed"],
      unknown: ["노출 미확인", "Not checked"],
    };
    const VR_CONF_TEXT = {
      all: ["전체 신뢰도", "Any confidence"],
      proven: ["실행 입증", "Proven by running"],
      verified: ["규칙 검증", "Confirmed by a rule"],
      corroborated: ["교차 확인", "Cross-checked"],
      reported: ["스캐너 보고", "Reported by a scanner"],
      hypothesis: ["상관 신호 (검토 필요)", "Assumed, needs a check"],
    };

    const vrIsKev = (it) => Boolean(it.knownExploited);
    const vrSevRank = (it) => ({ critical: 0, high: 1, medium: 2, low: 3 }[normalizeOpsFilter(it.filterFacts?.severity, "severity")] ?? 4);

    /** What to look at first: used by attackers, then open to the internet, then confirmed, then the rest. */
    function vrUrgency(it) {
      if (vrIsKev(it)) return 0;
      if (it.exposure === "exposed" && it.tier === "confirmed") return 1;
      if (it.exposure === "exposed") return 2;
      return { confirmed: 3, latent: 4 }[it.tier] || 5;
    }

    /** Rows that pass the filters; `skip` leaves one filter out so that its own choices can be counted. */
    function vrMatching(skip = {}) {
      const q = vrQuery.trim().toLowerCase();
      return VR_ITEMS.filter((it) => (skip.tier || vrTier === "all" || it.tier === vrTier)
        && (skip.exp || vrExp === "all" || it.exposure === vrExp)
        && (skip.conf || vrConf === "all" || it.conf === vrConf)
        && (!vrKevOnly || vrIsKev(it))
        && (!q || `${it.id} ${it.title} ${it.resource} ${it.tierLabel} ${it.confLabel}`.toLowerCase().includes(q))
        && matchesOpsQuery("vulnerability-risk", it));
    }

    function vrSorted(rows) {
      if (vrSort) return rows.sort((a, b) => compareVulnRiskRows(a, b, vrSort));
      return rows.sort((a, b) => vrUrgency(a) - vrUrgency(b) || vrSevRank(a) - vrSevRank(b));
    }

    /** Name of the problem without the resource that has it. */
    function vrProblemName(it) {
      const f = it.finding;
      if (f?.kind === "dependency" && f.pkg) {
        return f.unmaintained ? opsTx(`관리 중단된 패키지 ${f.pkg}`, `Unmaintained package ${f.pkg}`) : opsTx(`${f.pkg} 취약 패키지`, `Vulnerable package ${f.pkg}`);
      }
      return String(it.humanTitle || it.title || "").replace(/\s*\([^()]*\)\s*$/, "") || it.id;
    }

    /** Container images and running services share one entry each, and that entry is no repository. */
    const vrSource = (repo) => ({ "container-image": opsTx("컨테이너 이미지", "Container images"), "running-service": opsTx("실행 중인 서비스", "Running services") }[repo] || repo);

    /** One entry per problem, with every resource that has it. */
    function vrGroups(rows) {
      const groups = new Map();
      rows.forEach((it) => {
        const name = vrProblemName(it);
        const key = [it.tier, name, it.finding ? it.finding.repo : it.rawSignal].join("|");
        if (!groups.has(key)) groups.set(key, { key, name, items: [] });
        groups.get(key).items.push(it);
      });
      const all = Array.from(groups.values());
      if (vrSort) return all;
      return all.sort((a, b) => vrUrgency(a.items[0]) - vrUrgency(b.items[0]) || vrSevRank(a.items[0]) - vrSevRank(b.items[0]) || b.items.length - a.items.length);
    }

    /** No code scan ran here, so a zero would read as "no vulnerability". */
    const vrNoCodeScan = () => !CS_ISSUES.length && Boolean(window.fdaiIsPanelDisabled?.("code-security"));

    function vrTierCounts() {
      const tc = VR_BACKEND_SUMMARY?.tier_counts;
      const count = (key, rows) => (Number.isFinite(Number(tc?.[key])) && tc?.[key] !== null ? Number(tc[key]) : rows().length);
      return {
        confirmed: count("confirmed", () => VR_ITEMS.filter((x) => x.tier === "confirmed")),
        latent: count("latent", () => VR_ITEMS.filter((x) => x.tier === "latent")),
        predictive: count("predictive", () => VR_ITEMS.filter((x) => x.tier === "predictive")),
        all: count("total", () => VR_ITEMS),
      };
    }

    const vrIsRead = () => hydratedPanels.has("vulnerability-risk") && !vrUnreadReason;

    function syncVulnRiskCounts() {
      const ready = vrIsRead();
      const totals = vrTierCounts();
      const count = (rows, field, labels) => Object.fromEntries(Object.keys(labels).map((k) => [k, k === "all" ? rows.length : rows.filter((x) => x[field] === k).length]));
      opsPaintChips("data-vr-tier", vrTier, VR_TIER_TEXT, ready ? count(vrMatching({ tier: true }), "tier", VR_TIER_TEXT) : null);
      opsPaintChips("data-vr-exp", vrExp, VR_EXP_TEXT, ready ? count(vrMatching({ exp: true }), "exposure", VR_EXP_TEXT) : null);
      opsPaintChips("data-vr-conf", vrConf, VR_CONF_TEXT, ready ? count(vrMatching({ conf: true }), "conf", VR_CONF_TEXT) : null);
      const badge = document.getElementById("vrViewBadgeRisk");
      if (badge) badge.textContent = ready ? opsFormatNumber(totals.all) : "";
      if (hydratedPanels.has("vulnerability-risk") || hydratedPanels.has("code-security") || VR_ITEMS.length) {
        const risk = totals.confirmed + totals.latent;
        setHubBadge("hubBadgeSecurity", String(risk), `취약점 · 노출 위험 ${opsFormatNumber(risk)}건`);
      }
    }

    /** Addresses that an outside check really saw, one per host and port, the worst first.
        The server also turns settings findings into entries that name a disk or a network
        instead of an address. Those are in the list below already and nobody can connect to them. */
    function vrOutsideHosts() {
      const view = VR_BACKEND_SUMMARY?.easm_outside_in_projection;
      const rank = { critical: 0, high: 1, medium: 2, low: 3 };
      const byPlace = new Map();
      (Array.isArray(view?.easm_findings) ? view.easm_findings : [])
        .filter((f) => f.ip || /[a-z0-9]\.[a-z]{2,}$/i.test(f.host || ""))
        .sort((a, b) => (rank[a.severity] ?? 4) - (rank[b.severity] ?? 4))
        .forEach((f) => {
          const key = `${f.host || f.ip}:${f.port || ""}`;
          if (!byPlace.has(key)) byPlace.set(key, f);
        });
      const seen = Array.from(byPlace.values());
      return {
        measured: seen.length > 0,
        total: seen.length,
        tested: Number(view?.scope_counts?.allowed_for_probe) > 0,
        unknown: seen.filter((f) => f.reconciliation_state === "unmanaged_shadow_it").length,
        rows: seen,
        act: seen.filter((f) => f.tier !== "predictive"),
      };
    }

    function openVrOutside(trigger) {
      const view = vrOutsideHosts();
      const parts = window.FdaiParts;
      const line = (f) => ({
        name: f.host || f.ip || f.url || opsTx("이름 미확인", "Unknown name"),
        sub: [opsTx(f.rationale_ko, f.rationale_en) || "", f.port ? opsTx(`포트 ${f.port}`, `Port ${f.port}`) : ""].filter(Boolean).join(" · "),
        badge: { text: opsTx(...(OPS_SEVERITY_TEXT[f.severity] || OPS_SEVERITY_TEXT.unknown)), tone: { critical: "critical", high: "sre" }[f.severity] || "neutral" },
      });
      const calm = view.rows.filter((f) => f.tier === "predictive");
      parts.drawer.open({
        title: opsTx("인터넷에서 닿는 주소", "Addresses reachable from the internet"),
        badge: { text: opsTx(`막을지 정할 곳 ${view.act.length}개`, `${view.act.length} to decide on`), tone: view.act.length ? "sre" : "live" },
        summary: [
          view.act.length
            ? opsTx("데이터베이스나 관리 포트처럼 밖에 열어 둘 이유가 적은 주소가 있습니다.", "Some addresses, such as a database or a management port, rarely need to be open to the outside.")
            : opsTx("밖에서 보이는 주소 가운데 바로 막아야 할 곳은 찾지 못했습니다.", "None of the visible addresses has to be closed right away."),
          view.tested ? "" : opsTx("설정으로 판단한 결과이며, 실제로 접속해 보지는 않았습니다.", "This is judged from the settings. No connection was tried."),
        ],
        facts: [
          [opsTx("밖에서 보이는 주소", "Visible addresses"), opsTx(`${view.total.toLocaleString()}개`, view.total.toLocaleString())],
          [opsTx("관리 목록에 없는 주소", "Not in the inventory"), opsTx(`${view.unknown.toLocaleString()}개`, view.unknown.toLocaleString())],
        ],
        sections: [
          { title: opsTx("먼저 확인할 주소", "Check these first"), count: opsTx(`${view.act.length}개`, String(view.act.length)), list: view.act.map(line), empty: opsTx("없습니다.", "None.") },
          { title: opsTx("보이기만 하는 주소", "Only visible"), count: opsTx(`${calm.length}개`, String(calm.length)), list: calm.map(line) },
        ],
        next: view.act.length
          ? { text: opsTx("밖에서 쓸 필요가 없는 주소이면 네트워크 규칙에서 허용 IP를 줄이거나 공용 접근을 끄세요.", "If an address does not need outside access, narrow the allowed IPs in its network rules or turn public access off.") }
          : null,
        context: { entity_kind: "azure_resource", raw_reason: "Addresses reachable from the internet" },
        ask: opsTx("인터넷에서 닿는 주소 가운데 먼저 막아야 할 곳과 막는 방법을 알려 줘.", "Which addresses reachable from the internet should be closed first, and how?"),
      }, trigger);
    }

    /** Shows only the rows behind one figure. */
    function vrShowOnly({ tier = "all", exp = "all", kev = false }) {
      vrTier = tier;
      vrExp = exp;
      vrConf = "all";
      vrKevOnly = kev;
      vrPage = 1;
      opsWriteUrl({ tier: tier === "all" ? null : tier, exp: exp === "all" ? null : exp, conf: null });
      renderVulnRisk();
      document.getElementById("vrListCard")?.scrollIntoView({ block: "start", behavior: "smooth" });
      window.fdaiAnnounce?.(document.getElementById("vrResultSummary")?.textContent || "");
    }

    function renderVrFigures() {
      const host = document.getElementById("vrFigures");
      if (!host) return;
      const ready = vrIsRead();
      const scanned = !vrNoCodeScan();
      const totals = vrTierCounts();
      const kev = VR_ITEMS.filter(vrIsKev).length;
      const confirmed = VR_ITEMS.filter((it) => it.tier === "confirmed");
      const live = confirmed.filter((it) => it.exposure !== "not_deployed").length;
      const open = new Set(VR_ITEMS.filter((it) => it.exposure === "exposed").map((it) => it.rawTargetId || it.resource)).size;
      const kinds = vrGroups(VR_ITEMS.filter((it) => it.tier === "latent")).length;
      const outside = vrOutsideHosts();
      const noScan = opsTx("코드 점검이 없는 구성", "No code scan in this setup");
      const figure = (label, value, note, onOpen, alert, measured = true) => ({
        label,
        value: !ready && !vrUnreadReason ? "…" : ready && measured ? value : undefined,
        note: ready ? note : "",
        alert: ready && measured && alert,
        onOpen: ready && measured && value ? onOpen : undefined,
      });
      host.replaceChildren(...window.FdaiParts.figures([
        figure(opsTx("공격에 쓰이는 취약점", "Used in real attacks"), kev, scanned ? (kev ? opsTx("먼저 고치세요", "Fix these first") : opsTx("실제 공격에 쓰인 것 없음", "None used in real attacks")) : noScan, () => vrShowOnly({ kev: true }), kev > 0, scanned),
        ready && outside.measured ? figure(opsTx("인터넷에서 닿는 주소", "Reachable from the internet"), outside.act.length, opsTx(`밖에서 보이는 주소 ${outside.total.toLocaleString()}개 중`, `Of ${outside.total.toLocaleString()} visible addresses`), openVrOutside, outside.act.length > 0) : null,
        figure(opsTx("외부 접근이 열린 곳", "Places open to the outside"), open, open ? opsTx("공용 접근이 켜진 리소스나 배포된 코드", "Resources with public access, or deployed code") : opsTx("찾은 곳 없음", "None found"), () => vrShowOnly({ exp: "exposed" }), false),
        figure(opsTx("확인된 취약점", "Confirmed vulnerabilities"), totals.confirmed, scanned ? (live ? opsTx(`배포된 것 ${live.toLocaleString()}건`, `${live.toLocaleString()} deployed`) : totals.confirmed ? opsTx("모두 아직 배포되지 않은 코드", "All in code that is not deployed") : opsTx("찾은 것 없음", "None found")) : noScan, () => vrShowOnly({ tier: "confirmed" }), live > 0, scanned),
        figure(opsTx("노출 · 설정 위험", "Exposure and settings"), totals.latent, totals.latent ? opsTx(`같은 문제끼리 묶으면 ${kinds.toLocaleString()}가지`, `${kinds.toLocaleString()} kinds of problem`) : opsTx("찾은 것 없음", "None found"), () => vrShowOnly({ tier: "latent" }), false),
      ].filter(Boolean)).childNodes);
    }

    // The row holds the clock only, which says nothing about yesterday.
    const vrWhen = (it) => opsWhen(it.timeMs, it.time);

    function vrItemView(it) {
      const parts = window.FdaiParts;
      const reading = it.finding ? opsReadCodeFinding(it.finding) : null;
      const title = it.humanTitle || it.title;
      const checks = new Map(Array.isArray(it.verificationChecks) ? it.verificationChecks : []);
      const steps = reading ? reading.steps.map(opsPair) : (it.recommendedSteps || []);
      const use = OPS_PACKAGE_USE_TEXT[it.finding?.reach];
      const off = (id) => Boolean(window.fdaiIsPanelDisabled?.(id));
      const same = vrGroups(VR_ITEMS.filter((x) => x.tier === it.tier)).find((g) => g.items.includes(it))?.items.filter((x) => x !== it) || [];
      const link = it.nextAction && !off(it.nextAction)
        ? { label: String(it.nextLabel || opsTx("관련 화면 열기", "Open the related screen")).replace(/\s*→\s*$/, ""), href: buildPanelItemUrl(it.nextAction, it.nextAction === "code-security" ? it.rawTargetId || it.id : "") }
        : null;
      const early = it.tier === "predictive" ? opsTx("아직 확인된 취약점은 아닙니다.", "It is not a confirmed vulnerability yet.") : "";
      const said = reading ? reading.summary.map(opsPair) : [it.evidence, it.limitation];
      return {
        id: it.id,
        title,
        badge: { text: it.tierLabel, tone: it.tone },
        summary: [...said, early && !said.some((s) => /확인된 취약점은 아닙|not a confirmed vuln/i.test(s || "")) ? early : ""].filter(Boolean),
        targets: it.resource ? [{ name: it.resource, ref: it.rawTargetId, icon: it.icon, sub: it.typeLabel ? opsTx(it.typeLabel, opsEnOf(it.typeLabel)) : it.finding ? opsTx("코드 저장소", "Code repository") : "" }] : [],
        facts: [
          [opsTx("노출 상태", "Exposure"), it.expLabel],
          use ? [opsTx("패키지 사용", "Package use"), opsPair(use)] : null,
          it.finding?.version ? [opsTx("지금 버전", "Current version"), it.finding.version] : null,
          it.finding?.pkg ? [opsTx("고친 버전", "Fixed version"), it.finding.fixed, opsTx("고친 버전이 아직 알려지지 않았습니다", "No fixed version is known yet")] : null,
          [opsTx("찾은 곳", "Found by"), checks.get("탐지 출처")],
          [opsTx("확인 수준", "Confidence"), checks.get("확인 수준") || it.confLabel],
          [opsTx("확인 시각", "Checked"), vrWhen(it)],
        ].filter(Boolean),
        sections: [
          !reading && it.hops?.length ? { title: opsTx("연결된 리소스", "Linked resources"), list: it.hops.map((h) => ({ name: h })) } : null,
          same.length ? {
            title: opsTx("같은 문제가 있는 다른 곳", "Same problem elsewhere"),
            count: opsTx(`${same.length.toLocaleString()}곳`, same.length.toLocaleString()),
            list: same.map((x) => ({ name: x.finding ? x.humanTitle : x.resource, icon: x.icon, sub: x.finding ? x.resource : x.expLabel, ref: x.rawTargetId, onOpen: () => openVulnRiskItem(x, true) })),
          } : null,
          opsDrawerTools({
            id: it.id, tier: it.tier, tier_label: it.tierLabel, title, resource: it.resource, exposure: it.exposure, confidence: it.conf,
            hops: it.hops || [], evidence: it.evidence, recommended_steps: steps, limitation: it.limitation,
            time: it.timeMs ? new Date(it.timeMs).toISOString() : it.time,
          }, "영향 경로 요약", `[취약점 ${it.id}] ${title} (${it.resource})`, { panel: "vulnerability-risk", entityId: it.id, tier: it.tier }),
        ].filter(Boolean),
        next: { text: steps.length ? "" : opsTx("대상의 설정과 최근 변경을 확인하세요.", "Check the settings and recent changes of the target."), steps, links: [link].filter(Boolean) },
        refs: [[opsTx("CVE / 규칙 ID", "CVE or rule ID"), it.rawSignal || it.id], [opsTx("대상 리소스 ID", "Target resource ID"), it.rawTargetId || it.resource]],
        context: {
          source_domain: "operations", source_panel: "vulnerability-risk",
          entity_kind: it.finding ? "code_finding" : "azure_resource",
          observed_at: it.timeMs ? new Date(it.timeMs).toISOString() : "",
          raw_reason: it.rawObservation || it.evidence || "",
        },
        ask: opsTx(`${it.id} · ${title} 위험 항목의 근거와 안전한 대응 초안을 검토해 줘.`, `Review the evidence of ${it.id} · ${title} and draft a safe response.`),
      };
    }

    function openVulnRiskItem(it, trigger) {
      selectedVrId = it.id;
      clearDeepLinkNotFound("vulnerability-risk");
      return window.FdaiParts.drawer.open(vrItemView(it), trigger);
    }

    /** Drawer of one problem that several resources have. */
    function openVulnRiskGroup(group, trigger) {
      const first = group.items[0];
      if (group.items.length === 1) return openVulnRiskItem(first, trigger);
      // One upgrade has to solve every finding of the package, so the newest fixed version counts.
      const fixed = Array.from(new Set(group.items.map((x) => x.finding?.fixed).filter(Boolean))).sort((a, b) => b.localeCompare(a, undefined, { numeric: true }));
      const reading = first.finding ? opsReadCodeFinding({ ...first.finding, fixed: fixed[0] || "" }) : null;
      const open = group.items.filter((x) => x.exposure === "exposed").length;
      const n = group.items.length;
      const link = first.nextAction && !window.fdaiIsPanelDisabled?.(first.nextAction)
        ? { label: String(first.nextLabel || opsTx("관련 화면 열기", "Open the related screen")).replace(/\s*→\s*$/, ""), href: buildPanelItemUrl(first.nextAction, "") }
        : null;
      selectedVrId = first.id;
      return window.FdaiParts.drawer.open({
        title: group.name,
        badge: { text: first.tierLabel, tone: first.tone },
        meta: opsTx(`${n.toLocaleString()}건`, `${n.toLocaleString()} items`),
        summary: reading
          ? opsTx(`이 패키지나 코드에서 ${n.toLocaleString()}건을 찾았습니다. 한 번에 고칠 수 있는지 먼저 확인하세요.`, `${n.toLocaleString()} findings share this package or code. Check first whether one fix solves them all.`)
          : [first.evidence, opsTx(`같은 문제가 ${n.toLocaleString()}곳에 있습니다.`, `The same problem is in ${n.toLocaleString()} places.`)],
        facts: [
          [opsTx("외부 노출", "Exposed"), open ? opsTx(`${open.toLocaleString()}곳`, open.toLocaleString()) : group.items.every((x) => x.exposure === "unknown") ? opsTx("확인하지 않음", "Not checked") : opsTx("확인된 곳 없음", "None found")],
          first.finding?.repo ? [opsTx("찾은 곳", "Found in"), vrSource(first.finding.repo)] : null,
          fixed.length ? [opsTx("고친 버전", "Fixed version"), fixed[0]] : null,
          [opsTx("확인 수준", "Confidence"), first.confLabel],
          [opsTx("최근 확인", "Last checked"), vrWhen(group.items.reduce((a, b) => ((b.timeMs || 0) > (a.timeMs || 0) ? b : a)))],
        ].filter(Boolean),
        sections: [{
          title: reading ? opsTx("찾은 항목", "Findings") : opsTx("문제가 있는 곳", "Where it is"),
          count: opsTx(`${n.toLocaleString()}건`, n.toLocaleString()),
          list: group.items.map((x) => ({ name: x.finding ? x.humanTitle : x.resource, icon: x.icon, sub: x.finding ? x.resource : [x.typeLabel ? opsTx(x.typeLabel, opsEnOf(x.typeLabel)) : "", x.expLabel].filter(Boolean).join(" · "), ref: x.rawTargetId, onOpen: () => openVulnRiskItem(x, true) })),
        }, opsDrawerTools({
          title: group.name, tier: first.tier, tier_label: first.tierLabel, count: n,
          items: group.items.map((x) => ({ id: x.id, title: x.humanTitle || x.title, resource: x.resource, exposure: x.exposure, confidence: x.conf })),
        }, "영향 경로 요약", `[취약점] ${group.name} (${n}건)`, { panel: "vulnerability-risk", entityId: first.id, tier: first.tier })],
        next: { text: "", links: [link].filter(Boolean), steps: (reading ? reading.steps.map(opsPair) : first.recommendedSteps) || [] },
        context: { source_domain: "operations", source_panel: "vulnerability-risk", entity_kind: first.finding ? "code_finding" : "policy_evaluation", raw_reason: first.rawSignal || group.name },
        ask: opsTx(`'${group.name}' 문제가 ${n}곳에 있어. 무엇부터 어떻게 고치면 되는지 알려 줘.`, `The problem "${group.name}" is in ${n} places. What should be fixed first, and how?`),
      }, trigger);
    }

    function vrRow(entry) {
      const it = entry.items[0];
      const n = entry.items.length;
      const open = entry.items.filter((x) => x.exposure === "exposed").length;
      const many = n > 1;
      const code = String(it.id || "").replace(/#\d+$/, "");
      const title = many ? entry.name : /^(?:CVE-|GHSA-|CWE-)/i.test(code) && !String(it.humanTitle || it.title).includes(code) ? `${code} · ${it.humanTitle || it.title}` : it.humanTitle || it.title;
      const places = Array.from(new Set(entry.items.map((x) => (x.finding ? vrSource(x.finding.repo) || x.resource : x.resource))));
      const sub = many
        ? opsTx(`${n.toLocaleString()}건 · ${places.slice(0, 2).join(", ")}${places.length > 2 ? ` 외 ${(places.length - 2).toLocaleString()}곳` : ""}`, `${n.toLocaleString()} items · ${places.slice(0, 2).join(", ")}${places.length > 2 ? ` and ${(places.length - 2).toLocaleString()} more` : ""}`)
        : it.resource;
      const newest = entry.items.reduce((a, b) => ((b.timeMs || 0) > (a.timeMs || 0) ? b : a));
      const label = (ko, en) => ({ attrs: { "data-label": opsTx(ko, en) } });
      const row = domEl("tr", { attrs: { "data-vr-id": it.id, ...(many ? { "data-vr-group": String(n) } : {}) } },
        domEl("td", { className: "ops-cell-main" },
          domEl("div", { className: "ops-cell-res" }, mkIcon(it.icon, "ops-ico-sm"),
            domEl("div", null, domEl("strong", { text: title }), domEl("small", { text: it.limitation && /정책 이름은|policy name/.test(it.limitation) ? `${sub} · ${opsTx("정책 ID", "Policy ID")} ${it.rawSignal.split(".").pop().slice(0, 8)}` : sub })))),
        domEl("td", label("종류", "Kind"), window.FdaiParts.badge(it.tierLabel, it.tone)),
        domEl("td", label("노출", "Exposure"), mkStatusInline(open ? "sec" : "neutral", many && open && open < n ? opsTx(`외부 노출 ${open.toLocaleString()}곳`, `${open.toLocaleString()} exposed`) : it.expLabel, Boolean(open))),
        domEl("td", { ...label("신뢰도", "Confidence"), text: it.confLabel }),
        domEl("td", { ...label("확인", "Checked"), className: "ops-cell-time", text: newest.time })
      );
      return window.FdaiParts.drawer.bindRow(row, (node) => (many ? openVulnRiskGroup(entry, node) : openVulnRiskItem(it, node)));
    }

    function renderVulnRisk() {
      if (!window.FdaiParts) {
        document.addEventListener("DOMContentLoaded", renderVulnRisk, { once: true });
        return;
      }
      const tbody = document.getElementById("vrTableBody");
      const state = document.getElementById("vrState");
      const wrap = document.getElementById("vrTableWrap");
      const sum = document.getElementById("vrResultSummary");
      const pager = document.getElementById("vrTablePager");
      if (!tbody || !state || !wrap) return;
      syncVulnRiskCounts();
      renderVrFigures();
      const reset = document.getElementById("vrResetFiltersBtn");
      if (reset) reset.hidden = vrTier === "all" && vrExp === "all" && vrConf === "all" && !vrKevOnly && !vrQuery.trim();
      const kevBtn = document.getElementById("vrKevOnlyBtn");
      kevBtn?.setAttribute("aria-pressed", String(vrKevOnly));
      kevBtn?.setAttribute("data-vr-kev-only", String(vrKevOnly));
      document.getElementById("vrGroupBtn")?.setAttribute("aria-pressed", String(vrGrouped));
      document.getElementById("vrScopeFold").hidden = !vrIsRead();
      const blank = (node, text) => {
        wrap.hidden = true;
        tbody.replaceChildren();
        pager?.replaceChildren();
        state.replaceChildren(node);
        if (sum) sum.textContent = text;
      };
      if (vrUnreadReason) return blank(opsUnreadState("vulnerability-risk", opsTx("위험 목록을 불러오지 못했습니다", "The list could not be read")), "");
      if (!vrIsRead()) return blank(window.FdaiParts.loading(10, opsTx("위험 목록을 읽는 중", "Reading the list")), "");
      const rows = vrSorted(vrMatching());
      if (!rows.length) {
        return blank(VR_ITEMS.length
          ? window.FdaiParts.state("empty", { title: opsTx("조건에 맞는 항목이 없습니다", "Nothing matches") })
          : window.FdaiParts.state("empty", { title: opsTx("찾은 위험이 없습니다", "No risk was found"), text: vrNoCodeScan() ? opsTx("이 구성에는 코드 점검이 없어 클라우드 설정만 확인했습니다.", "This setup has no code scan, so only cloud settings were checked.") : "" }), "");
      }
      state.replaceChildren();
      wrap.hidden = false;
      const entries = vrGrouped ? vrGroups(rows) : rows.map((it) => ({ items: [it] }));
      vrPage = Math.min(Math.max(1, vrPage), Math.ceil(entries.length / VR_PAGE_SIZE));
      const start = (vrPage - 1) * VR_PAGE_SIZE;
      if (sum) {
        const found = rows.length === VR_ITEMS.length ? opsTx(`${rows.length.toLocaleString()}건`, `${rows.length.toLocaleString()} items`) : opsTx(`${VR_ITEMS.length.toLocaleString()}건 중 ${rows.length.toLocaleString()}건`, `${rows.length.toLocaleString()} of ${VR_ITEMS.length.toLocaleString()} items`);
        sum.textContent = [found, vrGrouped && entries.length < rows.length ? opsTx(`${entries.length.toLocaleString()}가지 문제`, `${entries.length.toLocaleString()} kinds`) : "", vrConf === "all" ? "" : opsTx(...VR_CONF_TEXT[vrConf])].filter(Boolean).join(" · ");
      }
      tbody.replaceChildren(...entries.slice(start, start + VR_PAGE_SIZE).map(vrRow));
      pager?.replaceChildren(...(entries.length > VR_PAGE_SIZE ? [buildTablePager(entries.length, VR_PAGE_SIZE, vrPage, (next) => { vrPage = next; renderVulnRisk(); })] : []));
    }

    function setVrActiveView(viewKey, opts = {}) {
      const next = ["risk", "entra", "shield", "advisor"].includes(String(viewKey || "")) ? String(viewKey) : "risk";
      const changed = next !== vrActiveView;
      vrActiveView = next;
      document.querySelectorAll("[data-vr-view]").forEach((btn) => {
        const on = btn.getAttribute("data-vr-view") === next;
        btn.classList.toggle("is-active", on);
        btn.setAttribute("aria-selected", String(on));
      });
      document.querySelectorAll("[data-vr-view-pane]").forEach((pane) => {
        pane.hidden = pane.getAttribute("data-vr-view-pane") !== next;
      });
      if (changed && !opts.keepDrawer) {
        window.fdaiCloseFloatingDrawer?.(false);
        if (window.FdaiParts?.drawer.isOpen()) window.FdaiParts.drawer.close();
      }
      if (!opts.skipUrl) opsWriteUrl({ view: next === "risk" ? null : next });
    }
    window.fdaiSetVrSubView = setVrActiveView;

    document.querySelectorAll("[data-vr-view]").forEach((btn) => btn.addEventListener("click", () => {
      setVrActiveView(btn.getAttribute("data-vr-view") || "risk");
      window.fdaiAnnounce?.(`보안 하위 보기 전환: ${btn.firstElementChild?.textContent?.trim() || ""}`);
    }));
    setVrActiveView(new URLSearchParams(location.search || "").get("view"), { skipUrl: true, keepDrawer: true });
    opsArrowTabs(document.getElementById("vrViewTabs"));
    opsArrowTabs(document.getElementById("vrTierTabs"));
    opsArrowRows(document.getElementById("vrTableBody"));

    // The table shows one page, so a column sort has to order the whole list before paging.
    document.getElementById("vrTable")?.addEventListener("fdai:sort", (ev) => {
      ev.preventDefault();
      vrSort = ev.detail;
      vrPage = 1;
      renderVulnRisk();
    });

    [["data-vr-tier", "tier", (v) => { vrTier = v; }], ["data-vr-exp", "exp", (v) => { vrExp = v; }], ["data-vr-conf", "conf", (v) => { vrConf = v; }]].forEach(([attr, name, set]) => {
      document.querySelectorAll(`[${attr}]`).forEach((chip) => chip.addEventListener("click", () => {
        const value = chip.getAttribute(attr) || "all";
        set(value);
        vrPage = 1;
        opsWriteUrl({ [name]: value === "all" ? null : value });
        renderVulnRisk();
        window.fdaiAnnounce?.(document.getElementById("vrResultSummary")?.textContent || "");
      }));
    });

    const vrSearch = document.getElementById("vrSearchInput");
    const vrClear = document.getElementById("vrSearchClear");
    const vrSearchDebounced = opsDebounce(() => renderVulnRisk(), 220);
    const vrClearSearch = () => {
      if (vrSearch) vrSearch.value = "";
      vrQuery = "";
      vrPage = 1;
      if (vrClear) vrClear.hidden = true;
      renderVulnRisk();
    };
    vrSearch?.addEventListener("input", () => { vrQuery = vrSearch.value || ""; vrPage = 1; if (vrClear) vrClear.hidden = !vrQuery; vrSearchDebounced(); });
    vrSearch?.addEventListener("keydown", (ev) => { if (ev.key === "Escape") { ev.preventDefault(); vrClearSearch(); } });
    vrClear?.addEventListener("click", vrClearSearch);
    document.getElementById("vrKevOnlyBtn")?.addEventListener("click", () => { vrKevOnly = !vrKevOnly; vrPage = 1; renderVulnRisk(); });
    document.getElementById("vrGroupBtn")?.addEventListener("click", () => { vrGrouped = !vrGrouped; vrPage = 1; renderVulnRisk(); });
    document.getElementById("vrResetFiltersBtn")?.addEventListener("click", () => {
      vrTier = "all"; vrExp = "all"; vrConf = "all"; vrKevOnly = false;
      opsWriteUrl({ tier: null, exp: null, conf: null, kev: null, q: null });
      vrClearSearch();
      showToast("취약점·노출 위험 필터를 초기화했습니다.");
    });
    document.getElementById("vrBriefBtn")?.addEventListener("click", (ev) => {
      const totals = vrTierCounts();
      opsExportBrief(
        "FDAI 취약점 · 노출 위험 브리핑",
        [
          `- 전체: ${opsFormatNumber(totals.all)}건 (확인됨 ${opsFormatNumber(totals.confirmed)} · 노출·설정 ${opsFormatNumber(totals.latent)} · 사전 점검 ${opsFormatNumber(totals.predictive)})`,
          ...vrSorted(VR_ITEMS.slice()).slice(0, 10).map((it) => `- **${it.id}** [${it.tierLabel}] ${it.humanTitle || it.title} (${it.resource})`),
        ],
        ev.currentTarget
      );
    });
    document.getElementById("vrExportCsvBtn")?.addEventListener("click", (ev) => {
      const head = Array.from(document.querySelectorAll("#vrTable thead th")).map((th) => th.textContent.trim());
      opsExportTableCsv(opsCsvTable(head, vrSorted(vrMatching()).map((it) => [`${it.humanTitle || it.title} · ${it.resource}`, it.tierLabel, it.expLabel, it.confLabel, it.time])), "fdai-vulnerability-risk.csv");
      flashBtnFeedback(ev.currentTarget, "내보냄 ✓", 1800);
      showToast("조건에 맞는 취약점·노출 위험 전체를 CSV로 내보냈습니다.");
    });
    document.getElementById("vrExportJsonlBtn")?.addEventListener("click", (ev) => opsExportJsonl(vrSorted(vrMatching()), "fdai-vulnerability-risk.jsonl", ev.currentTarget));

