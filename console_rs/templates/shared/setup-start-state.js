// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

/* What is connected for a good start: subscriptions, logs, where alerts go, documents and a code repository.
 * The setup screen and the card on the dashboard read the same answers, so they never disagree.
 * A part that could not be read is "unknown" and never counts as missing. */
(function () {
  "use strict";

/* @include: shared/monitoring-setup.js */

  const API = "/api/v1";
  const LOGS = ["resources", "entra", "activity"];
  const t = (ko, en) => window.FdaiParts.tx(ko, en);
  const list = (v) => (Array.isArray(v) ? v : []);
  // With a signal the shell does not answer from its short store, so what was just turned on is seen.
  const read = (path) => window.FdaiParts.fetchJson(API + path, { signal: new AbortController().signal }).catch((error) => ({ failed: error || true }));
  const ok = (answer) => Boolean(answer && !answer.failed);
  // An edition without the screen of a part cannot connect it, so that part is neither read nor shown.
  const SCREENS = { docs: "documents", repo: "repositories" };
  const offered = (key) => !window.fdaiIsPanelDisabled?.(SCREENS[key]);
  const keys = () => ["sub", "logs", "alerts", "docs", "repo"].filter((key) => !SCREENS[key] || offered(key));

  async function load() {
    const names = ["scope", "ready", ...LOGS, "channels", "signIn", "graph", "documents", "knowledge"];
    const answers = await Promise.all([
      read("/settings/azure-scope"), read("/operations/mandatory-monitoring-readiness"), ...LOGS.map((id) => read(`/settings/logs/${id}`)),
      read("/settings/integrations"), read("/settings/integrations/mail-sign-in"), read("/settings/integrations/graph-mail"),
      offered("docs") ? read("/governance/documents") : null, offered("docs") || offered("repo") ? read("/governance/knowledge") : null,
    ]);
    return Object.fromEntries(names.map((name, i) => [name, answers[i]]));
  }

  /** One kind of log: on | waiting | part | off | unknown. */
  function logState(got, id) {
    if (!ok(got[id])) return "unknown";
    const made = setupLogsOn(got[id]);
    if (!ok(got.ready) || got.ready.snapshot_kind !== "live") return made ? "waiting" : "unknown";
    const causes = list(got.ready.console_summary?.causes).filter(setupOf(id).owns);
    if (!causes.length) return "on";
    if (made) return "waiting";
    return causes.every((c) => c.code === PART_SEEN) ? "part" : "off";
  }

  function channels(got) {
    if (!ok(got.channels)) return null;
    const { teams = {}, slack = {}, telegram = {} } = got.channels.a1_bidirectional || {};
    const found = [];
    if (teams.webhook_configured) found.push({ kind: "teams", name: "Teams", place: teams.channel_name || "", can_test: true });
    if (slack.bot_token_configured && slack.channel_id) found.push({ kind: "slack", name: "Slack", place: slack.channel_name || "" });
    if (telegram.ready) found.push({ kind: "telegram", name: "Telegram", place: telegram.chat_name || "", can_test: true });
    if (ok(got.signIn) && got.signIn.in_use) found.push({ kind: "mail", name: t("메일", "Mail"), place: got.signIn.account || "" });
    else if (ok(got.graph) && got.graph.in_use) found.push({ kind: "mail", name: t("메일", "Mail"), place: "" });
    return found;
  }

  const repositories = (got) => (ok(got.knowledge) && Array.isArray((got.knowledge.data || got.knowledge).repositories?.connections) ? (got.knowledge.data || got.knowledge).repositories.connections : null);
  const NAMES = { sub: ["Azure 구독", "Azure subscriptions"], logs: ["로그", "Logs"], alerts: ["알림 받을 곳", "Where alerts go"], docs: ["운영 문서", "Operations documents"], repo: ["코드 저장소", "Code repository"] };

  /** One entry for each of keys(): { sub, logs, alerts, docs, repo }, each { state: "on" | "part" | "off" | "unknown", line }. */
  function judge(got) {
    const out = {};
    const unread = { state: "unknown", line: t("지금 상태를 불러오지 못했습니다", "The current state could not be read") };
    const scopes = ok(got.scope) && Array.isArray(got.scope.scopes) ? got.scope.scopes.length : null;
    out.sub = scopes == null ? unread : scopes ? { state: "on", line: t(`구독 ${scopes}개를 지켜봅니다`, `Watching ${scopes} subscription${scopes === 1 ? "" : "s"}`) } : { state: "off", line: t("지켜볼 구독이 없습니다", "No subscription is watched") };

    const logs = Object.fromEntries(LOGS.map((id) => [id, logState(got, id)]));
    const states = Object.values(logs);
    const live = states.filter((s) => s === "on" || s === "waiting").length;
    const known = states.filter((s) => s !== "unknown").length;
    const gap = states.includes("off") || states.includes("part");
    out.logs = !known || (live < LOGS.length && !gap) ? { ...unread, logs } : {
      logs, state: live === LOGS.length ? "on" : live || states.includes("part") ? "part" : "off",
      line: live === LOGS.length ? (states.includes("waiting") ? t("모두 켰고 첫 기록을 기다립니다", "All are on, waiting for the first records") : t("세 가지 기록을 모두 받습니다", "All three kinds arrive")) : t(`세 가지 기록 중 ${live}가지를 받습니다`, `${live} of three kinds arrive`),
    };

    const places = channels(got);
    out.alerts = !places ? { ...unread, places: [] } : { places, state: places.length ? "on" : "off", line: places.length ? places.map((p) => (p.place ? `${p.name} (${p.place})` : p.name)).join(", ") : t("긴급한 일을 콘솔 밖에서도 바로 알려 줍니다", "Urgent matters reach you outside the console too") };

    const files = ok(got.documents) ? (got.documents.data || got.documents).user_documents_count : null;
    const repos = repositories(got);
    const inRepos = repos ? repos.reduce((sum, r) => sum + list(r.files).length, 0) : 0;
    const own = typeof files === "number" ? Math.max(0, files - inRepos) : null;
    out.docs = own == null ? unread : { state: own ? "on" : "off", line: own ? t(`올린 문서 ${own.toLocaleString()}건을 근거로 씁니다`, `${own.toLocaleString()} uploaded document${own === 1 ? " is" : "s are"} used as evidence`) : t("우리 회사의 대응 절차에 맞춰 답합니다", "Answers follow the procedures of your company") };
    const broken = repos ? repos.filter((r) => r.failure).length : 0;
    out.repo = !repos ? { ...unread, repos: [] } : { repos, state: !repos.length ? "off" : broken === repos.length ? "part" : "on", line: !repos.length ? t("저장소의 운영 절차 문서를 읽습니다. 소스 코드는 읽지 않습니다", "Reads the runbooks in a repository. Source code is not read") : t(`저장소 ${repos.length}개, 문서 ${inRepos}건`, `${repos.length} repositor${repos.length === 1 ? "y" : "ies"}, ${inRepos} documents`) + (broken ? t(` · ${broken}개는 읽지 못함`, ` · ${broken} could not be read`) : "") };
    return Object.fromEntries(keys().map((key) => [key, out[key]]));
  }

  const mayChange = (got) => LOGS.some((id) => ok(got[id]) && got[id].may_change === true);
  window.fdaiSetupStart = { load, judge, keys, mayChange, LOGS, name: (key) => t(...NAMES[key]), URL: "/settings/scope?tab=setup", CHANNEL: "fdai-log-setup" };
})();
