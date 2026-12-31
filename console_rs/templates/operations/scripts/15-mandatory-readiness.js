// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    /* ---------------- STATE OF THE MANDATORY MONITORING: what detects, what cannot be seen, and turning it on ---------------- */
    // The alerts that came are on the rules screen. This screen starts the settings that exist already and never copies them.
    (() => {
      const mm = window.fdaiMandatoryMonitoring;
      const { el, tr, pick } = mm;
      const $ = (id) => document.getElementById(id);
      const parts = () => window.FdaiParts;
      const LOGS = ["entra", "resources", "flow", "activity", "budget", "policy"];
      const ORDER = ["gap", "check", "tune", "part", "on"];
      let current = null;
      let names = new Map();
      let setup = {};
      let filter = "all";
      let tier = "all";
      let requestSeq = 0;
      const openFromHash = mm.linkedCard("mandatoryReadinessCard");

      const panelHref = (id) => `/governance/rules?tab=watch&item=${encodeURIComponent(id)}`;
      const nameOf = (id) => pick(names.get(id), "title") || mm.shortId(id);
      const nameList = (ids) => ids.slice(0, 4).map(nameOf).join(", ") + (ids.length > 4 ? tr(` 외 ${ids.length - 4}개`, ` and ${ids.length - 4} more`) : "");
      const countOf = (n, one, many) => `${n.toLocaleString()} ${n === 1 ? one : many}`;
      const summary = (key) => current?.data?.console_summary?.[key] || [];

      function openSetup(id) {
        const url = `/setup/logs?item=${id}&lang=${mm.isEn() ? "en" : "ko"}`;
        if (!window.open(url, "fdai-log-setup", "popup,width=740,height=880")) location.assign(url);
      }
      /** The button of one setting. Who may not change it, or has no place for the logs yet, sees how to get there. */
      function setupButtons(id, main) {
        const { button } = parts();
        const kind = main ? "main" : "normal";
        if (setupOf(id)?.group || id === "work") return [button({ label: offered(id) ? tr("고르기", "Choose") : tr("설정하기", "Set up"), kind, href: panelHref(`setup:${id}`) })];
        if (!setup.read) return [button({ label: tr("확인 중", "Checking"), disabled: true })];
        const plan = setup[id];
        const about = button({ label: tr("비용 · 권한 보기", "Cost and roles"), kind: "quiet", href: panelHref(`setup:${id}`) });
        const ready = plan?.may_change && (["budget", "policy"].includes(id) || plan.workspaces?.length);
        if (!ready) return [button({ label: tr("켜는 방법", "How to turn it on"), kind, href: panelHref(`setup:${id}`) })];
        const label = setupLogsOn(plan) ? tr("상태 확인", "Check the state") : id === "budget" ? tr("예산 정하기", "Set a budget") : id === "policy" ? tr("찾을 것 고르기", "Choose what to find") : tr("켜기", "Turn on");
        return [about, button({ label, kind: setupLogsOn(plan) ? "normal" : kind, onClick: () => openSetup(id) })];
      }
      const item = (title, badge, lines, buttons) => el("li", { cls: "dw-item" },
        el("div", { cls: "dw-text" }, el("h4", null, title, badge), lines.filter(Boolean).map((line) => (typeof line === "string" ? el("p", { text: line }) : line))),
        el("div", { cls: "dw-act" }, buttons));

      /** What keeps controls blind. Several causes of one setting are one row. */
      function gapGroups() {
        const groups = new Map();
        for (const cause of summary("causes").filter((c) => c.gaps?.length)) {
          const own = SETUPS.find((s) => s.owns(cause));
          const key = own ? `setup:${own.id}` : cause.code;
          const seen = groups.get(key) || { own, cause, ids: new Set() };
          cause.gaps.forEach((id) => seen.ids.add(id));
          groups.set(key, seen);
        }
        return [...groups.values()].map((g) => ({ ...g, ids: [...g.ids] })).sort((a, b) => b.ids.length - a.ids.length);
      }
      const isLocal = () => [...summary("causes"), ...summary("notes")].some((c) => c.code === "alert_intake_not_applicable_local");

      function gapRow({ own, cause, ids }) {
        const missed = el("p", null, tr("못 보는 것: ", "Not seen: "), el("b", { text: nameList(ids) }));
        if (own) {
          const on = setupLogsOn(setup[own.id]);
          const why = on ? tr("켰습니다. 첫 기록이 들어오면 저절로 탐지를 시작합니다.", "It is on. Detection starts by itself when the first records arrive.") : pick({ w_ko: pickWhy(own, cause)[0], w_en: pickWhy(own, cause)[1] }, "w");
          return item(tr(...own.title), on ? parts().badge(tr("첫 기록 대기", "Waiting for records"), "neutral") : null, [missed, why, !on && own.cost ? tr(...own.cost) : ""], setupButtons(own.id, true));
        }
        const buttons = [];
        const lines = [missed, pick(cause, "summary")];
        if (cause.code === "no_budget_alert_yet") {
          if (isLocal()) lines.push(tr("이 컴퓨터에서 실행 중인 FDAI는 Azure 경보를 받을 수 없습니다. Azure에 설치한 FDAI에서 연결하세요. 여기서는 메일로 받는 예산 알림만 정할 수 있습니다.", "FDAI on this computer cannot receive alerts from Azure. Connect them on an FDAI that is installed in Azure. Only budget e-mails can be set here."));
          else buttons.push(parts().button({ label: tr("Azure 경보 연결", "Connect Azure alerts"), kind: "main", href: cause.fix?.href }));
          buttons.unshift(...setupButtons("budget", false).slice(-1));
        } else if (cause.fix?.kind === "link") buttons.push(parts().button({ label: pick(cause.fix, "label"), kind: "main", href: cause.fix.href }));
        else lines.push(mm.fixNode(cause.fix));
        return item(pick(cause, "title"), null, lines, buttons);
      }
      const pickWhy = (own, cause) => (typeof own.why === "function" ? own.why([cause]) : own.why);

      function drawGaps() {
        const { controls = [], live_observer_connected: connected } = current.data;
        const body = $("mandatoryReadinessBody");
        const gaps = controls.filter((c) => c.watch === "gap");
        const checking = controls.filter((c) => c.watch === "check").length;
        $("mandatoryReadinessCount").textContent = gaps.length ? tr(`${gaps.length}개`, String(gaps.length)) : "";
        const groups = gapGroups();
        body.replaceChildren(...[
          checking ? el("p", { cls: "dw-lead", role: "status", text: tr(`관제 서비스가 방금 다시 시작해 ${checking}개를 아직 확인하고 있습니다. 보통 몇 분 안에 끝납니다.`, `The monitoring service has just started and is still checking ${countOf(checking, "control", "controls")}. This usually takes a few minutes.`) }) : null,
          connected || checking ? null : el("p", { cls: "dw-lead", text: tr("관제 서비스는 응답했지만 로그 수집기가 연결되지 않았습니다.", "The monitoring service answered, but its log collector is not connected.") }),
          groups.length ? el("ul", { cls: "dw-list" }, groups.map(gapRow)) : null,
          !groups.length && !checking ? parts().state("empty", { title: tr("켤 것이 없습니다", "Nothing to turn on"), text: tr("필수 관제가 모두 탐지하고 있습니다.", "All mandatory controls are detecting.") }) : null,
        ].filter(Boolean));
      }

      /** How many entries wait to be picked for a setting, from what the alerts showed. */
      function offered(id) {
        const n = id === "work" ? setup.work?.suggestions?.length : (setup.settings?.candidates || []).filter((c) => setupOf(id)?.kinds?.includes(c.kind)).length;
        return n ? tr(`고를 항목 ${n}개`, countOf(n, "suggestion", "suggestions")) : "";
      }
      function drawSettings() {
        const blind = new Set(gapGroups().map((g) => g.own?.id).filter(Boolean));
        const causes = summary("causes").concat(summary("notes").filter((c) => SETUPS.some((s) => s.owns(c))).map((c) => (c.code === PART_SEEN ? c : { ...c, note: true })));
        const { todo, extra, done } = monitoringSetupRows(causes, setup, tr);
        const row = (o, badge, main) => item(o.title, badge, [o.why, o.why && setupOf(o.setup)?.cost && !o.made ? tr(...setupOf(o.setup).cost) : ""], setupButtons(o.setup, main));
        const partly = extra.filter((o) => o.setup === "activity");
        const better = [...todo, ...partly].filter((o) => !blind.has(o.setup));
        const learning = current.data.controls.filter((c) => c.watch === "part").map((c) => c.control_id);
        $("detExactCard").hidden = !better.length && !learning.length;
        $("detExactBody").replaceChildren(...[
          better.length ? el("ul", { cls: "dw-list" }, better.map((o) => row(o, offered(o.setup) ? parts().badge(offered(o.setup), "neutral") : null, false))) : null,
          learning.length ? el("details", { cls: "dw-more" },
            el("summary", { text: tr(`기록이 더 쌓이면 저절로 정확해지는 관제 ${learning.length}개`, `${countOf(learning.length, "control gets", "controls get")} more exact as records arrive`) }),
            el("ul", null, learning.map((id) => el("li", { text: nameOf(id) })))) : null,
        ].filter(Boolean));

        // The row of the cost control offers the budget already.
        if (summary("causes").some((c) => c.code === "no_budget_alert_yet" && c.gaps?.length)) blind.add("budget");
        const choices = extra.filter((o) => !partly.includes(o) && !blind.has(o.setup));
        const plans = (setup.plans?.report?.plans || []).filter((p) => p.needed);
        const off = new Set(plans.flatMap((p) => p.subscriptions.filter((s) => !s.on).map((s) => s.id))).size;
        const defender = plans.length ? item(tr("Defender 요금제", "Defender plans"), parts().badge(off ? tr(`구독 ${off}개에서 일부 꺼짐`, `Partly off in ${countOf(off, "subscription", "subscriptions")}`) : tr("모두 켜짐", "All on"), off ? "neutral" : "live"),
          [tr("필수 관제에 도움이 되는 요금제와 한 달 비용을 보고 켭니다.", "See the plans that help mandatory monitoring and their cost a month, and turn them on.")], [parts().button({ label: tr("요금제 보기", "See the plans"), href: panelHref("defender:plans") })]) : null;
        const made = done.filter((o) => !blind.has(o.setup));
        $("detChoiceCard").hidden = !choices.length && !defender && !made.length;
        $("detChoiceBody").replaceChildren(el("ul", { cls: "dw-list" }, [
          ...made.map((o) => row(o, parts().badge(o.state, "live"), false)), ...choices.map((o) => row(o, null, false)), defender,
        ].filter(Boolean)));
      }

      const reasonOf = (c) => {
        const own = [...summary("causes"), ...summary("notes")].filter((x) => x.controls.includes(c.control_id)).map((x) => SETUPS.find((s) => s.owns(x))).find(Boolean);
        if (c.watch === "gap" || c.watch === "tune") return own ? (c.watch === "gap" ? tr(`필요한 설정: ${own.title[0]}`, `Needs: ${own.title[1]}`) : tr(`설정하면 더 정확함: ${own.title[0]}`, `More exact with: ${own.title[1]}`)) : c.watch === "gap" ? tr("필요한 기록이 들어오지 않음", "The needed records do not arrive") : tr("설정이 비어 있음", "A setting is empty");
        if (c.watch === "part") return tr("일부 기록은 아직 판단하지 못함", "Some records cannot be judged yet");
        return "";
      };
      function drawControls() {
        const all = current.data.controls || [];
        const inTier = all.filter((c) => tier === "all" || (tier === "extended") === (c.tier === "extended"));
        const tests = { all: () => true, gap: (c) => c.watch === "gap", exact: mm.canImprove, detects: mm.detects, check: (c) => c.watch === "check" };
        const labels = { all: tr("전체", "All"), gap: tr("탐지 못 함", "Detects nothing"), exact: tr("더 정확하게", "Can be more exact"), detects: tr("탐지 중", "Detecting"), check: tr("확인 중", "Checking") };
        const rows = inTier.filter(tests[filter]).sort((a, b) => ORDER.indexOf(mm.watchOf(a)) - ORDER.indexOf(mm.watchOf(b)));
        $("detControlsCard").hidden = !all.length;
        $("detControlsCount").textContent = tr(`${all.length}개`, String(all.length));
        const select = el("select", { cls: "cs-select is-end", id: "detControlsTier", "aria-label": tr("구분", "Group"), on: { change: (ev) => { tier = ev.target.value; drawControls(); $("detControlsTier").focus(); } } },
          [["all", tr("기본과 확장", "Core and extended")], ["core", mm.tierLabel("core")], ["extended", mm.tierLabel("extended")]].map(([value, text]) => el("option", { value, text, selected: value === tier })));
        const chips = parts().chips({ label: tr("관제 상태", "State of the controls"), active: filter, items: Object.keys(tests).filter((k) => k !== "check" || all.some(tests.check)).map((key) => ({ key, label: labels[key], count: inTier.filter(tests[key]).length })), onChange: (key) => { filter = key; drawControls(); [...$("detControlsTools").querySelectorAll(".fp-chip")].find((c) => c.getAttribute("aria-pressed") === "true")?.focus(); } });
        $("detControlsTools").replaceChildren(chips, select);
        $("detControlsBody").replaceChildren(parts().list(rows.map((c) => {
          const [tone, ko, en] = mm.WATCH_WORD[mm.watchOf(c)];
          const alerts = (Number(c.open_critical_alerts) || 0) + (Number(c.open_high_alerts) || 0);
          return { badge: parts().badge(tr(ko, en), tone), title: nameOf(c.control_id), sub: reasonOf(c), end: !alerts ? "" : c.watch === "gap" ? tr(`전에 나온 알림 ${alerts}건`, countOf(alerts, "earlier alert", "earlier alerts")) : tr(`확인할 알림 ${alerts}건`, countOf(alerts, "alert to check", "alerts to check")), href: panelHref(c.control_id) };
        }), { page: 10, empty: tr("해당하는 관제가 없습니다", "No matching control") }));
      }

      function tellOthers() {
        const controls = current?.live ? current.data.controls || [] : [];
        detWatch = !current ? null : !current.live ? { live: false } : {
          live: true, all: controls.length, detects: controls.filter(mm.detects).length, gap: controls.filter((c) => c.watch === "gap").length,
          exact: controls.filter(mm.canImprove).length, checking: controls.filter((c) => c.watch === "check").length,
          state: new Map(controls.map((c) => [c.control_id, mm.watchOf(c)])), nameOf, filter: (key) => { filter = key; tier = "all"; drawControls(); },
        };
        renderDetectionFigures();
        window.dispatchEvent(new CustomEvent("fdai:monitoring-state"));
      }

      function render() {
        if (!parts()) return;
        for (const [id, ko, en] of [["mandatoryReadinessTitle", "켜야 보이는 관제", "Turn on to detect"], ["mandatoryReadinessRefresh", "새로고침", "Refresh"], ["detExactTitle", "더 정확하게", "More exact"], ["detChoiceTitle", "필요할 때 켜는 것", "Turn on when you need it"], ["detControlsTitle", "전체 관제", "All controls"]]) $(id).textContent = tr(ko, en);
        const retryHadFocus = document.activeElement?.hasAttribute?.("data-mm-retry");
        tellOthers();
        if (current?.live) {
          drawGaps();
          drawSettings();
          drawControls();
        } else {
          for (const id of ["detExactCard", "detChoiceCard", "detControlsCard"]) $(id).hidden = true;
          $("mandatoryReadinessCount").textContent = "";
          $("mandatoryReadinessBody").replaceChildren(current
            ? mm.notice(tr("지금 상태를 알 수 없습니다", "The state is unknown now"), mm.unavailableText(current.reason), hydrate)
            : parts().loading(3, tr("관제 상태를 읽는 중", "Reading the state of the monitoring")));
        }
        if (retryHadFocus) ($("mandatoryReadinessBody").querySelector("[data-mm-retry]") || $("mandatoryReadinessRefresh")).focus();
      }

      async function readSetup() {
        // The state right after a change must be new, so no answer is reused.
        const now = `?at=${Date.now()}`;
        const get = (url) => mm.getJson(url + now).catch(() => null);
        const [plans, work, settings, ...logs] = await Promise.all([
          get("/api/v1/settings/defender-plans"), get("/api/v1/governance/normal-work"), get("/api/v1/governance/monitoring-settings"), ...LOGS.map((id) => get(`/api/v1/settings/logs/${id}`)),
        ]);
        return { read: true, live: true, plans, work: work?.data, settings: settings?.data, ...Object.fromEntries(LOGS.map((id, i) => [id, logs[i]])) };
      }

      async function hydrate() {
        const seq = (requestSeq += 1);
        const card = $("mandatoryReadinessCard");
        card.setAttribute("aria-busy", "true");
        const later = readSetup();
        const [next, words] = await Promise.all([mm.loadReadiness(), names.size ? null : mm.getJson("/api/v1/governance/mandatory-controls").catch(() => null)]);
        if (seq !== requestSeq) return;
        if (words?.controls) names = new Map(words.controls.map((c) => [c.id, c]));
        current = next;
        render();
        const plans = await later;
        if (seq !== requestSeq) return;
        setup = plans;
        card.removeAttribute("aria-busy");
        if (current.live) render();
      }

      mm.onReady(() => {
        if (!$("mandatoryReadinessCard")) return;
        $("mandatoryReadinessRefresh").addEventListener("click", hydrate);
        window.addEventListener("fdai:locale-change", render);
        window.addEventListener("fdai:panelchange", (ev) => {
          if (ev?.detail?.panelId === "detection-readiness") hydrate().then(openFromHash);
        });
        window.addEventListener("hashchange", openFromHash);
        // The window that turns logs on says when it is done. The page keeps the channel, or a browser may drop it.
        if (window.BroadcastChannel) {
          window.fdaiMonitoringChannel = new BroadcastChannel("fdai-log-setup");
          window.fdaiMonitoringChannel.onmessage = hydrate;
        }
        render();
        hydrate().then(openFromHash);
      });
    })();
