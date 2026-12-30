// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

/* FDAI Console v1 - Settings: draws deployment, monitoring scope, environment and diagnostics.
 *
 * 00d-setup-view.js decides what each row says. This file keeps the last answers, draws them with the
 * shared parts (window.FdaiParts) and opens the detail drawer. The scripts that read the APIs hand
 * their answers over through window.fdaiSetupPanels: set(name, answer) and fail(name, error, retry).
 */
(function () {
  "use strict";

  const byId = (id) => document.getElementById(id);
  const parts = () => window.FdaiParts;
  const view = () => window.fdaiSetupView;
  const t = (ko, en) => parts().tx(ko, en);
  const SEEN_KEY = "fdai-setup-seen";
  const PANELS = { "settings-provision": drawProvision, "settings-scope": drawScope, "settings-environment": drawEnvironment, "settings-diagnostics": drawDiagnostics };
  // Each source: { status: "loading" | "ready" | "failed", data, error, retry, at }
  const src = { provision: null, onboarding: null, readiness: null, scope: null, environment: null, diagnostics: null };
  const ui = { path: "hub", tab: "stages", unfinishedOnly: false, collectorsOpen: false };
  // What is on the screen now; the drawer, exports and checklists read the same rows.
  const shown = { provision: null, onboarding: null, readiness: null, collectors: null, services: null, components: null };
  let started = false;
  let markReady;
  const ready = new Promise((resolve) => { markReady = resolve; });

  const answered = (name) => Boolean(src[name] && src[name].status === "ready");
  const waiting = (name) => !src[name] || src[name].status === "loading";
  const failed = (name) => Boolean(src[name] && src[name].status === "failed");

  function el(tag, cls, ...kids) {
    const node = document.createElement(tag);
    if (cls) node.className = cls;
    node.append(...kids.filter((k) => k != null && k !== ""));
    return node;
  }

  /* ---------- Shared drawing ---------- */

  function figures(id, name, items) {
    const box = byId(id);
    if (!box) return;
    const node = parts().figures(items.map((f) => ({ ...f, label: f.label })));
    items.forEach((f, i) => {
      if (!f.loading) return;
      const value = node.children[i].querySelector(".fp-figure-value");
      value.classList.remove("is-unmeasured");
      value.replaceChildren(el("i", "cs-skeleton sl-figure-wait"));
      value.setAttribute("aria-label", t("확인하는 중", "Checking"));
    });
    box.replaceChildren(node);
  }

  function fail(name, box) {
    box.replaceChildren(parts().failure(src[name].error, src[name].retry));
  }

  function rowList(rows, decorate) {
    const ul = el("ul", "fp-list");
    rows.forEach((r) => {
      const node = parts().row({ badge: parts().badge(r.badge.text, r.badge.tone), title: r.title, sub: r.sub, end: r.end, onOpen: (trigger) => openRow(r, trigger) });
      node.setAttribute("data-setup-id", r.id);
      if (decorate) decorate(node, r);
      ul.append(el("li", "", node));
    });
    return ul;
  }

  const countText = (n, total) => `${n} / ${total}`;
  const checkText = (n) => t(`확인 필요 ${n}개`, `${n} to check`);

  /* ---------- Drawer ---------- */

  // The same id can stand for a list row and for a drawer link, so every source is searched.
  function allRows() {
    const p = shown.provision;
    return [].concat(
      p ? p.stages.concat(p.readiness, p.resources) : [],
      shown.onboarding ? shown.onboarding.rows : [],
      shown.readiness ? shown.readiness.rows : [],
      shown.collectors ? shown.collectors.rows : [],
      shown.services ? shown.services.rows : [],
      shown.components ? shown.components.rows : [],
    );
  }
  const PANEL_ROWS = {
    "settings-provision": () => (shown.provision ? shown.provision.stages.concat(shown.provision.readiness, shown.provision.resources) : []),
    "settings-scope": () => (shown.onboarding ? shown.onboarding.rows : []).concat(shown.readiness ? shown.readiness.rows : []),
    "settings-environment": () => (shown.collectors ? shown.collectors.rows : []),
    "settings-diagnostics": () => (shown.services ? shown.services.rows : []).concat(shown.components ? shown.components.rows : []),
  };
  const bare = (id) => String(id || "").trim().toLowerCase().replace(/^(collector|prov|onb|onboarding|scope|service|infra):/, "");
  function findRow(panelId, rawId) {
    const id = String(rawId || "").trim().toLowerCase();
    const rows = PANEL_ROWS[panelId] ? PANEL_ROWS[panelId]() : [];
    const exact = rows.find((r) => r.id.toLowerCase() === id);
    if (exact || !id) return exact || null;
    const same = rows.filter((r) => bare(r.id) === bare(id) || bare(r.id) === `onb-db-${bare(id)}`);
    return same.length === 1 ? same[0] : null;
  }

  function commandBlock(command) {
    const block = window.FdaiCodeBlock && window.FdaiCodeBlock.createBlock ? window.FdaiCodeBlock.createBlock(command, "bash", { title: "Azure CLI", copyable: true, wrap: true }) : null;
    return block || el("pre", "cell-mono", command);
  }

  function relatedLinks(id) {
    const names = id.startsWith("collector:") ? ["diagnostics", "scope"]
      : /^(service|infra):/.test(id) ? ["live", "environment"]
        : id.startsWith("onb:") ? ["iam", "provision", "environment"]
          : id.startsWith("scope:") ? ["environment", "iam"] : ["scope", "environment", "diagnostics"];
    return view().links(...names);
  }

  // What the chat is told about an item. "raw_reason" is the state and the explanation the reader sees.
  const chatContext = (id, d) => ({
    source_domain: "settings_labs",
    entity_kind: id.includes(":") ? id.split(":")[0] : "setting",
    raw_reason: [d.badge && d.badge.text].concat(d.summary).filter((part) => typeof part === "string" && part).join(" · "),
  });

  function openRow(row, trigger) {
    const d = row.drawer;
    const sections = (d.sections || []).map((s) => ({
      ...s,
      list: s.list && s.list.map((item) => {
        const target = item.open ? allRows().find((r) => r.id === item.open) : null;
        return target ? { ...item, onOpen: (node) => openRow(target, node) } : item;
      }),
    }));
    if (row.command) {
      sections.push({
        title: t("관리자에게 전달할 명령", "Command for an administrator"),
        text: t("꺾쇠괄호(< >) 안의 값을 바꾼 뒤 실행해야 합니다. FDAI가 대신 실행하지 않습니다.", "Replace the values in angle brackets (< >) before running it. FDAI does not run it for you."),
        node: commandBlock(row.command),
      });
    }
    // Every detail keeps the way to the screens that belong to it, also when nothing has to be done.
    let next = d.next || { text: t("할 일은 없습니다.", "Nothing needs to be done.") };
    if (!next.links || !next.links.length) next = { ...next, links: relatedLinks(row.id) };
    if (row.id.startsWith("onb:") && row.state !== "ok") {
      const seen = isSeen(row.id);
      next = {
        ...next,
        links: next.links.concat([{
          label: seen ? t("확인 표시 지우기", "Remove my mark") : t("내가 확인함으로 표시", "Mark as seen by me"),
          onClick: () => {
            setSeen(row.id, !seen);
            drawScope("onboarding");
            openRow(row);
          },
        }]),
      };
    }
    parts().drawer.open({ ...d, sections, next, context: chatContext(row.id, d), ask: t(`${panelTitle()} 화면의 "${d.title}" 상태(${d.badge.text})가 무슨 뜻인지, 내가 할 일이 있는지 알려 줘.`, `On the ${panelTitle()} screen, explain the state "${d.badge.text}" of "${d.title}" and whether I have to do something.`) }, trigger);
  }

  const panelTitle = () => (byId("activePanelTitle") ? byId("activePanelTitle").textContent.trim() : t("설정", "Settings"));

  function openById(panelId, id) {
    const subscription = panelId === "settings-scope" && /^subscription:(.+)$/i.exec(String(id || ""));
    if (subscription) return answered("scope") && window.fdaiSettingsAzureScope.openScope(subscription[1]);
    const own = panelId === "settings-diagnostics" ? window.fdaiSelfObservation?.openById(String(id || ""))
      : panelId === "settings-environment" ? window.fdaiVulnerabilityData?.openById(String(id || "")) : null;
    if (typeof own === "boolean") return own;
    const row = findRow(panelId, id);
    if (!row) return false;
    openRow(row);
    return true;
  }

  /* ---------- Personal mark on a setup item. It never changes what was measured. ---------- */

  function seenIds() {
    try { return new Set(JSON.parse(localStorage.getItem(SEEN_KEY) || "[]")); } catch (_e) { return new Set(); }
  }
  const isSeen = (id) => seenIds().has(id);
  function setSeen(id, on) {
    const ids = seenIds();
    if (on) ids.add(id);
    else ids.delete(id);
    try { localStorage.setItem(SEEN_KEY, JSON.stringify([...ids])); } catch (_e) { window.__fdaiReportDiag?.("settings", _e); }
  }

  /* ---------- Deployment and setup ---------- */

  function drawProvision() {
    const body = byId("slProvTabBody");
    if (!body || !parts()) return;
    drawPaths();
    const wait = waiting("provision");
    const p = answered("provision") ? view().provision(src.provision.data, ui.path) : null;
    shown.provision = p;
    const open = (id) => (trigger) => openRow(p.stages.find((s) => s.id === id), trigger);
    const recorded = p ? p.stages.length - p.confirmed - p.attention : 0;
    figures("slProvFigures", "provision", [
      { label: t("확인된 단계", "Confirmed steps"), loading: wait, value: p ? countText(p.confirmed, p.stages.length) : "", alert: Boolean(p && p.attention), note: !p ? "" : p.attention ? checkText(p.attention) : recorded ? t(`문제 없음 · ${recorded}개는 기록이 없음`, `No problem · ${recorded} without a record`) : t("모두 확인", "All confirmed") },
      { label: t("시작 점검", "Startup checks"), loading: wait, value: p && p.checks.total ? countText(p.checks.ok, p.checks.total) : "", alert: Boolean(p && p.checks.state === "check"), note: p ? p.checks.at : "", onOpen: p ? open("stage-4-db-migration") : undefined },
      { label: t("수집한 리소스", "Collected resources"), loading: wait, value: p && p.inventory ? p.inventory.count : "", alert: Boolean(p && p.inventory && p.inventory.state === "check"), note: p && p.inventory ? p.inventory.at : "", onOpen: p ? open("stage-5-inventory") : undefined },
      { label: t("라이선스", "License"), loading: wait, value: p ? p.license.text : "", alert: Boolean(p && p.license.state === "check"), onOpen: p ? open("stage-1-entitlement") : undefined },
    ]);
    const runId = byId("slProvRunId");
    if (runId) {
      runId.textContent = p && p.run ? p.run.id : "-";
      runId.hidden = !(p && p.run);
      byId("slProvRunIdCopyBtn").hidden = runId.hidden;
      const later = p && p.run && p.inventory && p.inventory.atMs - p.run.atMs > 3600000;
      byId("slProvRunNote").textContent = later ? t(`이 기록보다 뒤에 수집한 자료가 있습니다 (${p.inventory.at}).`, `Newer data was collected after this record (${p.inventory.at}).`) : "";
      byId("slProvRunText").textContent = wait ? t("확인하는 중입니다.", "Checking.") : !p ? t("불러오지 못했습니다.", "Could not load this.") : p.run ? [p.run.text, p.run.at].filter(Boolean).join(" · ") : t("실행 기록이 없습니다.", "No run was recorded.");
    }
    const count = byId("slProvStageStatus");
    count.textContent = "";
    if (failed("provision")) return fail("provision", body);
    if (!p) return body.replaceChildren(parts().loading(7));
    const rows = p[ui.tab] || p.stages;
    count.textContent = t(`${rows.length}개`, String(rows.length));
    if (!rows.length) {
      body.replaceChildren(parts().state("empty", ui.tab === "readiness"
        ? { title: t("시작 점검 기록이 없습니다", "No startup check was recorded"), text: t("핵심 제어 서비스가 시작하면 점검 결과를 남깁니다.", "The core control service records its checks when it starts.") }
        : { title: t("수집한 리소스 목록이 없습니다", "No resource list was collected"), text: t("관제 범위에서 구독을 연결하면 수집을 시작합니다.", "Collection starts after a subscription is connected on the monitoring scope screen.") }));
      return undefined;
    }
    const steps = ui.tab === "stages" || !p[ui.tab];
    const ul = rowList(rows, (node, r) => {
      node.setAttribute("data-prov-row-id", r.id);
      if (steps) node.querySelector("strong").prepend(el("span", "sl-step-no", String(rows.indexOf(r) + 1)));
    });
    if (steps) ul.classList.add("is-steps");
    body.replaceChildren(ul);
    return undefined;
  }

  function drawPaths() {
    const box = byId("slProvPathGrid");
    if (!box) return;
    box.setAttribute("aria-label", t("설치 방식", "Installation method"));
    const all = view().paths();
    const focused = box.contains(document.activeElement);
    box.replaceChildren(...all.map((p, i) => {
      const on = p.key === ui.path;
      const chip = el("button", `fp-chip sl-prov-path${on ? " is-selected" : ""}`, p.name, el("span", "", p.note));
      chip.type = "button";
      chip.setAttribute("role", "radio");
      chip.setAttribute("aria-checked", String(on));
      chip.setAttribute("aria-label", p.name);
      chip.setAttribute("data-prov-path", p.key);
      chip.tabIndex = on ? 0 : -1;
      const pick = (key) => {
        ui.path = key;
        drawProvision();
        box.querySelector('[aria-checked="true"]').focus();
      };
      chip.addEventListener("click", () => pick(p.key));
      chip.addEventListener("keydown", (ev) => {
        const step = { ArrowRight: 1, ArrowDown: 1, ArrowLeft: -1, ArrowUp: -1 }[ev.key];
        if (!step) return;
        ev.preventDefault();
        pick(all[(i + step + all.length) % all.length].key);
      });
      return chip;
    }));
    if (focused) box.querySelector('[aria-checked="true"]').focus();
    byId("slProvPathDesc").textContent = all.find((p) => p.key === ui.path).about;
  }

  /* ---------- Monitoring scope ---------- */

  // Three reads feed this screen. An answer draws only its own list, so a click on another list is never lost.
  function drawScope(only) {
    if (!byId("slOnbChecklist") || !parts()) return;
    const onb = answered("onboarding") ? view().onboarding(src.onboarding.data) : null;
    const ready = answered("readiness") ? view().readiness(src.readiness.data) : null;
    shown.onboarding = onb;
    shown.readiness = ready;
    const scope = answered("scope") ? src.scope.data : null;
    const subs = scope && scope.status === "ready" ? scope.scopes : null;
    const whole = subs ? subs.filter((s) => s.mode === "all").length : 0;
    const todo = onb ? onb.rows.filter((r) => r.state === "check").length : 0;
    const missing = onb && onb.missingResources != null && onb.missingRoles != null ? onb.missingResources + onb.missingRoles : null;
    figures("slScopeFigures", "scope", [
      { label: t("관제 구독", "Monitored subscriptions"), loading: waiting("scope") || Boolean(scope && scope.status === "loading"), value: subs ? subs.length : "", unit: t("개", ""), alert: Boolean(subs && !subs.length), note: !subs ? "" : !subs.length ? t("연결된 구독이 없습니다", "No subscription is connected") : whole === subs.length ? t("모두 구독 전체", "All as whole subscriptions") : t(`구독 전체 ${whole}개 · 일부만 ${subs.length - whole}개`, `${whole} whole · ${subs.length - whole} in part`) },
      { label: t("수집 준비", "Collection readiness"), loading: waiting("readiness"), value: ready && ready.total ? countText(ready.ok, ready.total) : "", alert: Boolean(ready && ready.check), note: ready && ready.check ? checkText(ready.check) : "" },
      { label: t("초기 설정", "Setup"), loading: waiting("onboarding"), value: onb ? countText(onb.done, onb.rows.length) : "", alert: todo > 0, note: !onb ? "" : todo ? checkText(todo) : onb.at },
      { label: t("빠진 리소스 · 역할", "Missing resources and roles"), loading: waiting("onboarding"), value: missing == null ? "" : missing, unit: t("개", ""), alert: missing > 0, note: onb && onb.present != null ? t(`확인됨: 리소스 ${onb.present}개 · 역할 ${onb.presentRoles ?? "미측정"}개`, `Found: ${onb.present} resources · ${onb.presentRoles ?? "unmeasured"} roles`) : "" },
    ]);

    if (!only || only === "readiness") drawReadiness(ready);
    if (!only || only === "onboarding") drawOnboarding(onb);
  }

  function drawReadiness(ready) {
    const grid = byId("slAzReadinessGrid");
    const badgeText = byId("slAzReadinessBadgeText");
    badgeText.textContent = ready ? t(`${ready.total}개`, String(ready.total)) : "";
    const banner = byId("slAzReadinessPrivateAksBanner");
    banner.hidden = !(ready && ready.privateAks);
    banner.textContent = banner.hidden ? "" : t(`밖에서 접속할 수 없는 AKS 클러스터가 ${ready.privateAks}개 있습니다. 배포 · 초기 설정의 비공개 클러스터 연결에서 수집 방식을 고르세요.`, `${ready.privateAks} AKS cluster(s) cannot be reached from outside. Choose how to collect from them on the deployment screen.`);
    if (failed("readiness")) fail("readiness", grid);
    else if (!ready) grid.replaceChildren(parts().loading(5));
    else if (!ready.total) grid.replaceChildren(parts().state("unavailable"));
    else grid.replaceChildren(rowList(ready.rows, (node, r) => node.setAttribute("data-readiness-domain", r.domain)));
  }

  function drawOnboarding(onb) {
    const box = byId("slOnbChecklist");
    const toggle = byId("slOnbIncompleteToggleBtn");
    toggle.setAttribute("aria-pressed", String(ui.unfinishedOnly));
    byId("slOnbStatusBadge").textContent = onb ? t(`${onb.rows.length}개`, String(onb.rows.length)) : "";
    if (failed("onboarding")) return fail("onboarding", box);
    if (!onb) return box.replaceChildren(parts().loading(5));
    const rows = onb.rows.map((r) => ({ ...r, end: r.state !== "ok" && isSeen(r.id) ? t("내가 확인함", "Seen by me") : "" })).filter((r) => !ui.unfinishedOnly || (r.state !== "ok" && !r.end));
    box.replaceChildren(rows.length ? rowList(rows) : parts().state("empty", { title: t("미완료 항목이 없습니다", "Nothing is unfinished") }));
    return undefined;
  }

  /* ---------- Environment and collectors ---------- */

  const FOLD = 6;
  const FILTER = { live: "ok", failed: "check", unmeasured: "unknown" };

  function matching() {
    const c = shown.collectors;
    if (!c) return [];
    const q = (byId("slCollectorSearch").value || "").trim().toLowerCase();
    const want = FILTER[byId("slCollectorFilter").value] || "";
    return c.rows.filter((r) => (!want || r.state === want) && (!q || r.search.includes(q)));
  }

  function mark(node, q) {
    if (!node || !q) return;
    const text = node.textContent;
    const at = text.toLowerCase().indexOf(q.toLowerCase());
    if (at < 0) return;
    node.replaceChildren(text.slice(0, at), el("mark", "", text.slice(at, at + q.length)), text.slice(at + q.length));
  }

  function drawCollectors() {
    const box = byId("slCollectorList");
    const c = shown.collectors;
    const more = byId("slCollectorMoreBtn");
    more.hidden = true;
    byId("slCollectorCount").textContent = c ? t(`${c.total}개`, String(c.total)) : "";
    const options = byId("slCollectorFilter").options;
    const label = (ko, en, n) => (c ? `${t(ko, en)} (${n})` : t(ko, en));
    [label("상태: 전체", "State: all", c && c.total), label("정상", "OK", c && c.ok), label("실패", "Failed", c && c.check), label("미수집", "Not collected", c && c.unknown)].forEach((text, i) => { options[i].textContent = text; });
    if (failed("environment")) return fail("environment", box);
    if (!c) return box.replaceChildren(parts().loading(5));
    if (!c.total) return box.replaceChildren(parts().state("empty", { title: t("수집기 기록이 없습니다", "No collector was recorded"), text: t("핵심 제어 서비스가 시작하면 점검 결과를 남깁니다.", "The core control service records its checks when it starts.") }));
    const q = (byId("slCollectorSearch").value || "").trim();
    const rows = matching();
    if (!rows.length) {
      const none = parts().state("empty", { title: t("조건에 맞는 수집기가 없습니다", "No collector matches") });
      none.append(parts().button({ label: t("필터 초기화", "Clear filters"), onClick: resetCollectors }));
      return box.replaceChildren(none);
    }
    const filtering = q || byId("slCollectorFilter").value !== "all";
    const fine = rows.filter((r) => r.state === "ok");
    const folded = !filtering && !ui.collectorsOpen ? fine.slice(FOLD) : [];
    const list = rowList(rows.filter((r) => !folded.includes(r)).map((r) => ({ ...r, sub: [r.raw.reason, r.raw.about].filter(Boolean).join(" "), end: r.raw.latency })), (node, r) => {
      node.setAttribute("data-collector-row", "");
      node.setAttribute("data-collector-status", r.state === "ok" ? "live" : r.state === "check" ? "failed" : "unmeasured");
      mark(node.querySelector("strong"), q);
      mark(node.querySelector("small"), q);
    });
    box.replaceChildren(list);
    if (!filtering && fine.length > FOLD) {
      more.hidden = false;
      more.textContent = ui.collectorsOpen ? t("정상 수집기 접기", "Fold the healthy collectors") : t(`정상 수집기 ${folded.length}개 더 보기`, `Show ${folded.length} more healthy collectors`);
    }
    return undefined;
  }

  function resetCollectors() {
    byId("slCollectorSearch").value = "";
    byId("slCollectorFilter").value = "all";
    byId("slCollectorFilter").dispatchEvent(new Event("change", { bubbles: true }));
  }

  function drawEnvironment() {
    if (!byId("slCollectorList") || !parts()) return;
    const wait = waiting("environment");
    const payload = answered("environment") ? src.environment.data : null;
    const d = payload ? payload.data || {} : {};
    const c = payload ? view().collectors(d) : null;
    shown.collectors = c;
    const size = payload && d.db_size ? window.fdaiSettingsFacts.sizeText(d.db_size) : "";
    figures("slEnvFigures", "environment", [
      { label: t("실행 환경", "Environment"), loading: wait, value: view().venue(d.venue) },
      { label: t("정상 수집기", "Healthy collectors"), loading: wait, value: c && c.total ? countText(c.ok, c.total) : "", alert: Boolean(c && c.check), note: !c || !c.total ? "" : [c.check ? t(`실패 ${c.check}개`, `${c.check} failed`) : "", c.unknown ? t(`미수집 ${c.unknown}개`, `${c.unknown} not collected`) : ""].filter(Boolean).join(" · ") || t("모두 정상", "All healthy") },
      { label: t("데이터베이스 용량", "Database size"), loading: wait, value: size, note: d.db_active_connections != null ? t(`연결 ${d.db_active_connections}개 사용 중`, `${d.db_active_connections} connections in use`) : "", href: "/settings/diagnostics?item=infra%3Apostgres" },
      { label: t("마지막 점검", "Last checked"), loading: wait, value: payload ? view().when(d.checked_at) : "" },
    ]);
    drawCollectors();
    const facts = byId("slEnvLifecycleBody");
    if (failed("environment")) facts.replaceChildren(el("div", "", el("dd", "", t("불러오지 못했습니다.", "Could not load this."))));
    else if (!payload) facts.replaceChildren(parts().loading(4));
    else {
      facts.replaceChildren(...view().installation(payload).map(([k, v, why]) => {
        const dd = el("dd", v ? "" : "is-missing", v || t("기록 없음", "Not recorded"));
        if (!v && why) dd.append(el("small", "", why));
        return el("div", "", el("dt", "", k), dd);
      }));
    }
  }

  /* ---------- Diagnostics ---------- */

  function drawDiagnostics() {
    const tbody = byId("slDiagServiceTbody");
    if (!tbody || !parts()) return;
    const wait = waiting("diagnostics");
    const data = answered("diagnostics") ? src.diagnostics.data : null;
    const at = data ? view().when(src.diagnostics.at) : "";
    const s = data ? view().services(data, at) : null;
    const c = data ? view().components(data, at) : null;
    shown.services = s;
    shown.components = c;
    const pg = c && c.rows.find((r) => r.component === "postgres");
    figures("slDiagFigures", "diagnostics", [
      { label: t("응답하는 서비스", "Services that answer"), loading: wait, value: s && s.expected ? countText(s.ok, s.expected) : "", alert: Boolean(s && s.bad.length), note: !s ? "" : s.bad.length ? checkText(s.bad.length) : s.outside ? t(`주소가 없는 ${s.outside}개는 제외`, `${s.outside} without an address left out`) : "" },
      { label: t("저장소와 설정", "Stores and settings"), loading: wait, value: c && c.total ? countText(c.ok, c.total) : "", alert: Boolean(c && c.check), note: c && c.check ? checkText(c.check) : "" },
      { label: t("데이터베이스 응답", "Database response"), loading: wait, value: pg ? pg.latency : "", alert: Boolean(pg && pg.state === "check"), note: pg ? pg.connections : "", onOpen: pg ? (trigger) => openRow(pg, trigger) : undefined },
      { label: t("마지막 진단", "Last checked"), loading: wait, value: at },
    ]);
    byId("slDiagServicesCount").textContent = s ? t(`${s.total}개`, String(s.total)) : "";
    byId("slDiagInfraCount").textContent = c && c.total ? t(`${c.total}개`, String(c.total)) : "";
    const grid = byId("slDiagInfraGrid");
    const whole = (node) => {
      const td = el("td", "", node);
      td.colSpan = 7;
      tbody.replaceChildren(el("tr", "", td));
    };
    if (failed("diagnostics")) {
      whole(parts().failure(src.diagnostics.error, src.diagnostics.retry));
      return grid.replaceChildren(parts().state("unavailable", { text: t("진단 결과를 불러오면 여기에 표시합니다.", "The result appears here once the check can be read.") }));
    }
    if (!s) {
      whole(parts().loading(4));
      return grid.replaceChildren(parts().loading(4));
    }
    if (!s.total) whole(parts().state("unavailable", { title: t("점검한 서비스가 없습니다", "No service was checked") }));
    else {
      // A sort that the reader chose survives a refresh.
      const sorted = byId("slDiagServiceTable").querySelector('th[aria-sort]:not([aria-sort="none"])');
      const before = sorted ? Array.from(tbody.rows, (tr) => tr.getAttribute("data-diag-service")) : [];
      const place = (r) => { const i = before.indexOf(r.service); return i < 0 ? before.length : i; };
      const rows = before.length ? s.rows.slice().sort((a, b) => place(a) - place(b)) : s.rows;
      tbody.replaceChildren(...rows.map((r) => {
        const cell = (cls, text) => el("td", `${cls}${text ? "" : " cell-muted"}`, text || "-");
        const cells = [cell("cell-strong", r.title), cell("cell-num", r.port), cell("", r.answer), cell("cell-num", r.latency), cell("cell-num", r.memory), cell("cell-num", r.uptime), el("td", "", parts().badge(r.badge.text, r.badge.tone))];
        // The row itself stays through a refresh, so a click or the keyboard focus is not lost.
        const kept = Array.from(tbody.rows).find((x) => x.getAttribute("data-diag-service") === r.service);
        if (kept) {
          kept.replaceChildren(...cells);
          return kept;
        }
        const tr = el("tr", "", ...cells);
        tr.setAttribute("data-diag-service", r.service);
        tr.setAttribute("data-setup-id", r.id);
        return parts().drawer.bindRow(tr, (node) => openRow(findRow("settings-diagnostics", r.id), node));
      }));
    }
    grid.replaceChildren(c.total ? rowList(c.rows, (node, r) => {
      node.setAttribute("data-infra-id", r.component);
      const img = el("img");
      img.src = r.icon;
      img.alt = "";
      node.querySelector("strong").prepend(img);
      node.querySelector("strong").classList.add("fp-res");
    }) : parts().state("unavailable"));
    return undefined;
  }

  /* ---------- What the other scripts use ---------- */

  function draw(name) {
    if (!started) return;
    // A refresh draws the rows again; the row that has the keyboard focus keeps it.
    const focused = document.activeElement?.closest?.(".sl-setup [data-setup-id]")?.getAttribute("data-setup-id");
    ({ provision: drawProvision, onboarding: drawScope, readiness: drawScope, scope: drawScope, environment: drawEnvironment, diagnostics: drawDiagnostics })[name](name);
    if (focused && !document.activeElement?.closest?.("[data-setup-id]")) document.querySelector(`.sl-setup [data-setup-id="${CSS.escape(focused)}"]`)?.focus({ preventScroll: true });
    parts().drawer.syncLink();
  }

  function set(name, data) {
    const same = answered(name) && JSON.stringify(src[name].data) === JSON.stringify(data);
    src[name] = { status: "ready", data, at: Date.now() };
    if (!same || name === "diagnostics") draw(name);
  }

  function setFailed(name, error, retry) {
    src[name] = { status: "failed", error, retry };
    draw(name);
  }

  // The short state of a screen, for the question to the chat.
  function promptFacts(panelId) {
    const p = shown.provision, o = shown.onboarding, r = shown.readiness, c = shown.collectors, s = shown.services, i = shown.components;
    const names = (rows) => rows.filter((x) => x.state === "check").map((x) => x.title).join(", ") || t("없음", "none");
    if (panelId === "settings-provision" && p) return [`${t("확인된 단계", "Confirmed steps")}=${countText(p.confirmed, p.stages.length)}`, `${t("확인 필요", "To check")}=${names(p.stages)}`];
    if (panelId === "settings-scope") return [r && `${t("수집 준비", "Collection readiness")}=${countText(r.ok, r.total)}`, r && `${t("수집이 막힌 항목", "Blocked collection")}=${names(r.rows)}`, o && `${t("초기 설정", "Setup")}=${countText(o.done, o.rows.length)}`, o && `${t("끝나지 않은 항목", "Unfinished")}=${names(o.rows)}`].filter(Boolean);
    if (panelId === "settings-environment" && c) return [`${t("정상 수집기", "Healthy collectors")}=${countText(c.ok, c.total)}`, `${t("실패", "Failed")}=${names(c.rows)}`, `${t("미수집", "Not collected")}=${c.unknown}`];
    if (panelId === "settings-diagnostics" && s) return [`${t("응답하는 서비스", "Services that answer")}=${countText(s.ok, s.expected)}`, `${t("확인 필요", "To check")}=${names(s.bad.concat(i ? i.rows : []))}`];
    return [];
  }

  function closeMenus(except) {
    document.querySelectorAll(".sl-tools[open]").forEach((m) => { if (m !== except) m.open = false; });
  }

  // Runs once, after the shared parts are there.
  function start() {
    if (started || !parts() || !view()) return;
    started = true;
    Object.values(PANELS).forEach((fn) => fn());
    Object.keys(PANELS).forEach((id) => parts().drawer.onLink(id, (item) => openById(id, item)));
    byId("slProvEvidenceTabs")?.addEventListener("click", (ev) => {
      const tab = ev.target.closest("[data-prov-tab]");
      if (!tab) return;
      ui.tab = tab.getAttribute("data-prov-tab");
      byId("slProvEvidenceTabs").querySelectorAll("[data-prov-tab]").forEach((b) => {
        b.classList.toggle("is-active", b === tab);
        b.setAttribute("aria-selected", String(b === tab));
      });
      drawProvision();
    });
    byId("slOnbIncompleteToggleBtn")?.addEventListener("click", () => {
      ui.unfinishedOnly = !ui.unfinishedOnly;
      drawScope("onboarding");
    });
    byId("slCollectorMoreBtn")?.addEventListener("click", () => {
      ui.collectorsOpen = !ui.collectorsOpen;
      drawCollectors();
    });
    byId("slCollectorToolbarResetBtn")?.addEventListener("click", resetCollectors);
    document.addEventListener("click", (ev) => closeMenus(ev.target.closest(".sl-tools-menu") ? null : ev.target.closest(".sl-tools")));
    document.addEventListener("keydown", (ev) => {
      const menu = ev.key === "Escape" ? ev.target.closest?.(".sl-tools[open]") : null;
      if (!menu) return;
      ev.preventDefault();
      ev.stopPropagation();
      menu.open = false;
      menu.querySelector("summary").focus();
    }, true);
    const redraw = () => Object.values(PANELS).forEach((fn) => fn());
    ["fdai:locale-change", "fdai:i18n-ready", "fdai:timezone-change"].forEach((name) => window.addEventListener(name, redraw));
    markReady();
  }

  window.fdaiSetupPanels = {
    ready, set, fail: setFailed, promptFacts, chatContext, drawCollectors,
    // True when this file opens the item itself, so the older settings drawer leaves it alone.
    owns: (panelId, id) => Boolean(PANELS[panelId] && (findRow(panelId, id) || (panelId === "settings-diagnostics" && /^(path|log|check):/.test(id)) || (panelId === "settings-scope" && /^subscription:/i.test(id)))),
    visibleCollectors: matching,
    state: () => ({ path: ui.path, tab: ui.tab, ...shown }),
    checkedAt: (name) => (answered(name) ? view().when(src[name].at) : ""),
  };

  if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", start, { once: true });
  else start();
})();
