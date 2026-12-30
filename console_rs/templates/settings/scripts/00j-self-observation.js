// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// System diagnostics: the tabs, the outside connections and the operation log of the services.
(() => {
  const byId = (id) => document.getElementById(id);
  const PANEL = "settings-diagnostics";
  const VIEWS = ["health", "status", "outbound", "log"];
  const parts = () => window.FdaiParts;
  const paths = () => window.fdaiOutboundPaths;
  const t = (ko, en) => parts().tx(ko, en);
  const words = (pair) => (pair ? t(pair.ko, pair.en) : "");
  const log = { status: "idle", lines: [], counts: [], services: [], more: false, stored: true, days: 7, error: null, run: 0 };
  const pick = { service: "", level: "", hours: 24, q: "" };
  let view = "health";

  /* ---------- Tabs ---------- */

  const onPanel = () => { const p = document.querySelector(`.panel-view[data-panel-id="${PANEL}"]`); return Boolean(p && !p.hidden); };

  function show(next, push) {
    view = VIEWS.includes(next) ? next : "health";
    document.querySelectorAll("#slDiagSubtabs [data-diag-view]").forEach((b) => {
      const on = b.getAttribute("data-diag-view") === view;
      b.classList.toggle("is-active", on);
      b.setAttribute("aria-selected", String(on));
      b.tabIndex = on ? 0 : -1;
    });
    document.querySelectorAll("[data-diag-panel]").forEach((p) => { p.hidden = p.getAttribute("data-diag-panel") !== view; });
    if (push) window.FdaiUrlState?.set({ view: view === "health" ? "" : view, item: "" }, { push: true });
    if (view === "health" && onPanel()) window.fdaiSelfHealth?.show();
    if (view === "outbound") drawPaths();
    if (view === "log" && log.status === "idle") loadLog();
  }

  function readUrl() {
    if (!onPanel()) return;
    const item = String(window.FdaiUrlState?.getParam("item") || "");
    const asked = window.FdaiUrlState?.getParam("view") || ({ path: "outbound", log: "log", service: "status", infra: "status" }[item.split(":")[0]] || "");
    if ((asked || "health") !== view) show(asked, false);
    else if (view === "health") window.fdaiSelfHealth?.show();
  }

  /* ---------- Outside connections ---------- */

  const RANK = { blocked: 0, checking: 1, remote_problem: 2, unknown: 3, open: 4 };

  function drawPaths() {
    const box = byId("slPathsList");
    if (!box || !paths()) return;
    const { data, failure } = paths().state();
    const items = data ? data.items.slice().sort((a, b) => RANK[a.state] - RANK[b.state]) : [];
    const blocked = items.filter((p) => p.state === "blocked").length;
    byId("slPathsCount").textContent = items.length ? t(`${items.length}개`, String(items.length)) : "";
    const tab = byId("slDiagPathsBadge");
    tab.hidden = !blocked;
    tab.textContent = String(blocked);
    if (failure && !data) return box.replaceChildren(parts().failure(failure, paths().refresh));
    if (!data) return box.replaceChildren(parts().loading(6));
    if (!items.length) return box.replaceChildren(parts().state("unavailable", { title: t("아직 확인한 주소가 없습니다", "No address was checked yet"), text: t("서비스가 시작한 뒤 곧 확인합니다.", "The first check runs soon after the services start.") }));
    const focused = box.querySelector(":focus")?.dataset.pathId;
    const ul = document.createElement("ul");
    ul.className = "fp-list";
    items.forEach((p) => {
      const mark = paths().badgeOf(p);
      const bad = p.state === "blocked" || p.state === "checking";
      const row = parts().row({
        badge: parts().badge(mark.text, mark.tone),
        title: words(p.name),
        sub: bad ? `${paths().address(p)} · ${words(p.effect)}` : paths().address(p),
        end: bad ? t(`${paths().when(p.failing_since)}부터`, `since ${paths().when(p.failing_since)}`) : paths().when(p.checked_at),
        onOpen: (trigger) => paths().openPath(p, trigger),
      });
      row.dataset.pathId = p.id;
      const li = document.createElement("li");
      li.append(row);
      ul.append(li);
    });
    const kids = [ul];
    if (!data.core_reported) kids.push(parts().state("unavailable", { title: t("핵심 제어 서비스의 확인 결과가 없습니다", "The core control plane sent no result"), text: t("Azure 자원 수집과 알림 전송의 주소는 핵심 제어 서비스가 확인합니다.", "The core control plane checks the addresses for Azure resources and alerts.") }));
    box.replaceChildren(...kids);
    if (focused) box.querySelector(`[data-path-id="${CSS.escape(focused)}"]`)?.focus({ preventScroll: true });
    return parts().drawer.syncLink();
  }

  /* ---------- Operation log ---------- */

  const LEVELS = {
    error: ["오류", "Error", "sec"],
    warning: ["주의", "Warning", "sre"],
    info: ["정보", "Info", "neutral"],
  };
  const levelText = (level) => (LEVELS[level] ? t(LEVELS[level][0], LEVELS[level][1]) : level);
  const serviceName = (id) => words(log.services.find((s) => s.id === id)?.name) || id;

  async function loadLog({ next = false } = {}) {
    const run = ++log.run;
    const end = next ? log.lines[log.lines.length - 1] : null;
    if (!next) {
      if (log.status !== "ready") log.status = "loading";
      drawLog();
    }
    const query = new URLSearchParams({ hours: String(pick.hours) });
    ["service", "level", "q"].forEach((k) => { if (pick[k]) query.set(k, pick[k]); });
    if (end) { query.set("before_ms", String(end.at_ms)); query.set("before_id", String(end.id)); }
    try {
      const data = await parts().fetchJson(`/api/v1/settings/service-log?${query}`, { signal: new AbortController().signal });
      if (run !== log.run) return;
      Object.assign(log, { status: "ready", counts: data.counts, services: data.services, more: data.more, stored: data.stored, days: data.retention_days, error: null });
      log.lines = next ? log.lines.concat(data.lines) : data.lines;
    } catch (err) {
      if (run !== log.run) return;
      if (next) throw err;
      Object.assign(log, { status: "failed", error: err, lines: [] });
    }
    drawLog();
  }

  const total = (level) => log.counts.filter((c) => c.level === level && (!pick.service || c.service === pick.service)).reduce((sum, c) => sum + (c.count || 0), 0);

  function drawFilters() {
    const items = [{ key: "", label: t("전체", "All") }].concat(["error", "warning", "info"].map((level) => ({ key: level, label: levelText(level), count: log.stored && log.status === "ready" ? total(level) : undefined })));
    const chips = parts().chips({ label: t("수준으로 거르기", "Filter by level"), items, active: pick.level, onChange: (key) => { pick.level = key; loadLog(); } });
    const box = byId("slLogLevels");
    const at = Array.from(box.querySelectorAll(".fp-chip")).indexOf(document.activeElement);
    box.replaceChildren(chips);
    if (at >= 0) chips.children[at]?.focus({ preventScroll: true });
    const select = byId("slLogService");
    const known = log.services.map((s) => s.id).concat(log.counts.map((c) => c.service).filter((id) => !log.services.some((s) => s.id === id)));
    select.replaceChildren(new Option(t("모든 서비스", "All services"), ""), ...[...new Set(known)].map((id) => new Option(serviceName(id), id)));
    select.value = pick.service;
    byId("slLogHours").replaceChildren(...[[1, t("최근 1시간", "Last hour")], [24, t("최근 24시간", "Last 24 hours")], [168, t("최근 7일", "Last 7 days")]].map(([h, label]) => new Option(label, String(h))));
    byId("slLogHours").value = String(pick.hours);
    byId("slLogSearch").placeholder = t("로그 검색", "Search the log");
  }

  // The same line many times in a row is one row with its count.
  function folded(lines) {
    const out = [];
    lines.forEach((line) => {
      const before = out[out.length - 1];
      if (before && before.message === line.message && before.level === line.level && before.service === line.service && before.area_code === line.area_code) {
        before.times += line.times;
        before.first_ms = line.at_ms;
      } else out.push({ ...line, first_ms: line.at_ms });
    });
    return out;
  }

  function drawLog() {
    const box = byId("slLogList");
    if (!box) return;
    drawFilters();
    byId("slLogNote").textContent = log.status === "ready" && !log.stored
      ? t("로그를 저장할 표가 아직 없어 콘솔 웹의 최근 기록만 보입니다. 데이터베이스를 업데이트하면 모든 서비스의 기록이 남습니다.", "The table for the log does not exist yet, so only recent lines of Console Web are shown. Update the database to keep the lines of every service.")
      : "";
    byId("slLogNote").hidden = !byId("slLogNote").textContent;
    if (log.status === "failed") return box.replaceChildren(log.error?.status === 403
      ? parts().state("error", { title: t("소유자만 볼 수 있습니다", "Only an owner can see this"), text: t("동작 로그에는 설치 전체의 자원 이름과 오류가 들어 있습니다.", "The operation log names resources and errors of the whole installation.") })
      : parts().failure(log.error, () => loadLog()));
    if (log.status !== "ready") return box.replaceChildren(parts().loading(8));
    if (!log.lines.length) return box.replaceChildren(parts().state("empty", { title: t("조건에 맞는 기록이 없습니다", "No line matches") }));
    const focused = box.querySelector(":focus")?.dataset.logId;
    const ul = document.createElement("ul");
    ul.className = "fp-list";
    folded(log.lines).forEach((line) => {
      const row = parts().row({
        badge: parts().badge(levelText(line.level), LEVELS[line.level]?.[2]),
        title: `${words(line.title) || line.message}${line.times > 1 ? t(` (${line.times}번)`, ` (${line.times} times)`) : ""}`,
        sub: [serviceName(line.service), words(line.area) || line.area_code, pathAddress(line)].filter(Boolean).join(" · "),
        end: paths().when(line.at_ms / 1000, true),
        onOpen: (trigger) => openLine(line, trigger),
      });
      row.dataset.logId = line.id;
      const li = document.createElement("li");
      li.append(row);
      ul.append(li);
    });
    box.replaceChildren(ul);
    if (log.more) box.append(parts().button({ label: t("이전 기록 더 보기", "Show older lines"), kind: "quiet", onClick: () => loadLog({ next: true }) }));
    if (focused) box.querySelector(`[data-log-id="${CSS.escape(focused)}"]`)?.focus({ preventScroll: true });
    return parts().drawer.syncLink();
  }

  // The words for these lines name no address, so the row does.
  const pathAddress = (line) => ({ "outbound-path": /\baddress=(\S+)/, request: /^\w+ (\/\S*)/ }[line.area_code]?.exec(line.message)?.[1]);

  function openLine(line, trigger) {
    const raw = document.createElement("pre");
    raw.className = "fp-copy-text";
    raw.textContent = line.message;
    const path = line.area_code === "outbound-path" ? /\bid=([\w-]+)/.exec(line.message) : null;
    return parts().drawer.open({
      id: `log:${line.id}`,
      title: words(line.title) || t("동작 기록", "Log line"),
      badge: { text: levelText(line.level), tone: LEVELS[line.level]?.[2] },
      facts: [
        [t("시각", "Time"), paths().when(line.at_ms / 1000, true)],
        line.times > 1 && line.first_ms !== line.at_ms && [t("처음 나온 때", "First seen"), paths().when(line.first_ms / 1000, true)],
        line.times > 1 && [t("반복", "Repeated"), t(`${line.times}번`, `${line.times} times`)],
        [t("서비스", "Service"), serviceName(line.service)],
        [t("부분", "Part"), words(line.area) || line.area_code, t("이 기록에는 부분 이름이 없습니다", "The line names no part")],
        pathAddress(line) && [t("주소", "Address"), pathAddress(line)],
      ].filter(Boolean),
      sections: [{ title: t("서비스가 남긴 원문", "What the service wrote"), node: raw }],
      next: path ? { text: "", links: [{ label: t("이 외부 연결 보기", "Show this connection"), onClick: () => { show("outbound", true); paths().open(`path:${path[1]}`, byId("slDiagSubtabs")); } }] } : undefined,
      context: { entity_kind: "service_log", raw_reason: `${serviceName(line.service)} · ${line.message}` },
    }, trigger);
  }

  // The settings drawer asks here for ids that this file owns.
  function openById(id, trigger) {
    if (id.startsWith("check:")) return Boolean(window.fdaiSelfHealth?.openById(id, trigger));
    if (id.startsWith("path:")) return Boolean(paths()?.open(id));
    if (!id.startsWith("log:")) return null;
    const line = folded(log.lines).find((l) => `log:${l.id}` === id);
    if (line) return openLine(line) !== false;
    return false;
  }

  /* ---------- Start ---------- */

  function start() {
    if (!byId("slDiagSubtabs") || !parts() || !paths()) return;
    const tabs = Array.from(document.querySelectorAll("#slDiagSubtabs [data-diag-view]"));
    tabs.forEach((b, i) => {
      b.addEventListener("click", () => show(b.getAttribute("data-diag-view"), true));
      b.addEventListener("keydown", (ev) => {
        const step = { ArrowRight: 1, ArrowLeft: -1 }[ev.key];
        if (!step) return;
        ev.preventDefault();
        const next = tabs[(i + step + tabs.length) % tabs.length];
        next.click();
        next.focus();
      });
    });
    byId("slLogService").addEventListener("change", (ev) => { pick.service = ev.target.value; loadLog(); });
    byId("slLogHours").addEventListener("change", (ev) => { pick.hours = Number(ev.target.value) || 24; loadLog(); });
    let typing = 0;
    byId("slLogSearch").addEventListener("input", (ev) => {
      window.clearTimeout(typing);
      typing = window.setTimeout(() => { pick.q = ev.target.value.trim(); loadLog(); }, 300);
    });
    byId("slLogReload").addEventListener("click", () => loadLog());
    byId("slPathsReload").addEventListener("click", () => paths().refresh());
    paths().onChange(() => { if (onPanel()) drawPaths(); });
    ["popstate", "fdai:panelchange", "fdai:urlstatechange"].forEach((name) => window.addEventListener(name, readUrl));
    ["fdai:locale-change", "fdai:i18n-ready", "fdai:timezone-change"].forEach((name) => window.addEventListener(name, () => { drawPaths(); drawLog(); }));
    drawPaths();
    readUrl();
  }

  window.fdaiSelfObservation = { openById };
  if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", start, { once: true });
  else start();
})();
