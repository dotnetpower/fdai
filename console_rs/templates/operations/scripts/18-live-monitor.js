    /* ---------------- LIVE: rules and shared state of the live monitoring screen ---------------- */
    // <fdai-ops-live-logic>
    const LIVE_RETRY_SECONDS = [2, 5, 10, 20, 30];
    const LIVE_AGENTS = ["odin", "thor", "forseti", "huginn", "heimdall", "var", "vidar", "bragi", "saga", "mimir", "muninn", "norns", "njord", "freyr", "loki"];

    /** Collector names by source id, as `[Korean, English, icon]`. */
    const LIVE_SOURCES = {
      "activity-log": ["활동 로그", "Activity log", "resource-graph"],
      cost: ["비용 데이터", "Cost data", "subscriptions"],
      "guest-logs": ["게스트 로그", "Guest logs", "virtual-machine"],
      inventory: ["리소스 목록", "Resource inventory", "resource-groups"],
      logs: ["진단 로그", "Diagnostic logs", "data-collection-rules"],
      metrics: ["성능 지표", "Performance metrics", "monitor"],
      rules: ["운영 정책 규칙", "Operating rules", "waf-policy"],
      "network-config": ["네트워크 구성", "Network configuration", "virtual-network"],
      "pg-direct-access": ["운영 데이터 저장소", "Operational data store", "postgresql"],
      recovery: ["복구 검증", "Recovery checks", "disk-snapshots"],
      "resource-health": ["리소스 상태", "Resource health", "alerts"],
      "ai-agent-telemetry-delta": ["AI 에이전트 원격 측정", "AI agent telemetry", "ai-foundry"],
      "service-health": ["서비스 상태", "Service health", "event-grid-topics"],
    };

    /** What an agent recorded, by action kind: `[Korean, English, tone]`. */
    const LIVE_AGENT_RECORDS = {
      "agent.event": ["이상 신호 수신", "Signal received", "sre"],
      "agent.anomaly": ["이상 징후 감지", "Anomaly found", "sre"],
      "agent.cost-anomaly": ["비용 이상 감지", "Unusual cost found", "sre"],
      "agent.drift": ["변경 감지", "Change found", "sre"],
      "agent.issue": ["문제 등록", "Issue recorded", "sre"],
      "agent.handoff-escalation": ["담당자에게 전달", "Handed to a person", "sre"],
      "agent.action_run.planned": ["조치 계획", "Change planned", "live"],
      "agent.action_run.recorded": ["조치 결과 기록", "Change result recorded", "live"],
      "agent.action_run.superseded": ["새 요청으로 대체", "Replaced by a newer request", "live"],
      "agent.rollback": ["되돌리기 준비", "Rollback prepared", "live"],
      "agent.prospective-lineage": ["변경 영향 예측", "Effect of a change estimated", "live"],
      "agent.agent-health": ["에이전트 상태 점검", "Agent health checked", "live"],
      "agent.context-index": ["처리 과정 정리", "Steps of a case indexed", "live"],
      "agent.state-snapshot": ["상태 기록", "State recorded", "live"],
      "agent.chaos-experiment": ["복원력 실험", "Resilience experiment", "live"],
      "agent.resilience-score": ["복원력 점수 갱신", "Resilience score updated", "live"],
      "agent.retrieval-validation": ["검색 근거 확인", "Search evidence checked", "live"],
      "agent.policy": ["정책 갱신", "Policy updated", "live"],
      "agent.rule-candidate": ["새 규칙 후보", "New rule candidate", "live"],
      "agent.verdict": ["판정 기록", "Verdict recorded", "live"],
      "agent.capacity-forecast": ["용량 예측", "Capacity forecast", "live"],
    };

    /** Text for a record of an agent, or null when the record is of another kind. */
    function liveAgentRecord(actionKind, resourceType) {
      const kind = String(actionKind || "").trim().toLowerCase();
      const burst = String(resourceType || "").trim().toLowerCase() === "observability.log-error-burst";
      if (burst && (kind === "agent.event" || kind === "agent.anomaly")) {
        return {
          badge: ["로그 오류 급증", "Log error burst"],
          tone: "sre",
          detail: ["짧은 시간에 오류 로그가 평소보다 많이 기록되었습니다. 이 리소스의 로그를 확인하세요.", "This resource wrote far more error logs than usual in a short time. Check its logs."],
        };
      }
      const hit = LIVE_AGENT_RECORDS[kind];
      return hit ? { badge: [hit[0], hit[1]], tone: hit[2], detail: null } : null;
    }

    /** Reason that an agent wrote into a record, as `[Korean, English]`, or null when it has no known form. */
    function liveSignalReason(reason) {
      const s = String(reason || "").trim();
      const forms = [
        [/^(\d+) configuration changes within one hour$/, (m) => `1시간 안에 설정이 ${m[1]}번 바뀜`],
        [/^delay is ([\d.]+) s, usually ([\d.]+) s$/, (m) => `지연 시간 ${m[1]}초, 평소 ${m[2]}초`],
        [/^(.+) cost ([\d.]+) USD, usually ([\d.]+)$/, (m) => `${m[1]} 비용 ${m[2]} USD, 평소 ${m[3]} USD`],
        [/^(\S+) is ([\d.]+), usually ([\d.]+)$/, (m) => `${m[1]} ${m[2]}, 평소 ${m[3]}`],
      ];
      if (/^anomaly on \S+$/.test(s)) return ["평소와 다른 신호가 발생함", "An unusual signal was found"];
      if (s === "its_content_does_not_match_its_hash") return ["기록 내용이 저장된 확인 값과 다름", "The record does not match its stored check value"];
      const hit = forms.find(([re]) => re.test(s));
      return hit ? [hit[1](s.match(hit[0])), s] : null;
    }

    /** Name of a rule that judges a signal of an agent, as `[Korean, English]`, or null for other rules. */
    function liveSignalRule(ruleId) {
      const id = String(ruleId || "").trim().toLowerCase();
      if (!id.startsWith("signal.")) return null;
      if (id === "signal.drift") return ["짧은 시간에 반복된 변경", "Repeated changes in a short time"];
      if (id.startsWith("signal.cost-anomaly")) return ["비용 이상", "Unusual cost"];
      if (id.startsWith("signal.resilience")) return ["복원력 저하", "Lower resilience"];
      return id.startsWith("signal.anomaly") ? ["이상 징후", "Anomaly"] : ["에이전트 신호", "Agent signal"];
    }

    /** Azure resource type inside a resource reference, or "". */
    function liveRefType(ref) {
      return String(ref || "").match(/\/providers\/([^/]+\/[^/]+)\//i)?.[1] || "";
    }

    /** Seconds until the next connection attempt after `failures` failed ones in a row. */
    function liveRetrySeconds(failures) {
      const at = Math.min(Math.max(1, Number(failures) || 1), LIVE_RETRY_SECONDS.length) - 1;
      return LIVE_RETRY_SECONDS[at];
    }

    /** Id of the agent that acted, or "" when the actor is not an agent. */
    function liveAgentId(actor) {
      const words = String(actor || "").toLowerCase().split(/[^a-z0-9]+/);
      return LIVE_AGENTS.find((name) => words.includes(name)) || "";
    }

    /** Subscription part of a resource reference: its scope hash or subscription id, or "". */
    function liveScopeKey(ref) {
      const s = String(ref || "").trim().toLowerCase().replace(/^resource:/, "");
      return s.match(/^scope-[0-9a-f]+(?=\/|$)/)?.[0]
        || s.match(/^(?:\/?subscriptions\/)?([0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12})(?=\/|$)/)?.[1]
        || "";
    }

    /** Connected subscription that owns a resource reference, or "" when it cannot be told. */
    function liveSubOf(ref, scopeSubs) {
      const key = liveScopeKey(ref);
      if (!key) return "";
      const known = scopeSubs || {};
      if (known[key]) return known[key];
      if (key.startsWith("scope-")) return "";
      return Object.values(known).find((id) => String(id).toLowerCase() === key) || key;
    }

    /** Activity slots of one subscription, or all of them for "all". */
    function liveScopedBuckets(buckets, sub, scopeSubs) {
      const list = Array.isArray(buckets) ? buckets : [];
      if (sub === "all") return list;
      return list.map((b) => {
        const sums = [0, 0, 0, 0];
        Object.entries(b.by_scope || {}).forEach(([key, counts]) => {
          if (liveSubOf(key, scopeSubs) === sub) sums.forEach((_, i) => { sums[i] += Number(counts[i]) || 0; });
        });
        return { slot_utc: b.slot_utc, total: sums[0], hil: sums[1], deny: sums[2], collected: sums[3] };
      });
    }

    /** Resources, waiting approvals and open incidents of one subscription, or null when not measured. */
    function liveScopeTotals(counts, sub, scopeSubs) {
      if (!counts || typeof counts !== "object") return null;
      const totals = { resources: 0, hil_pending: 0, open_incidents: 0 };
      Object.entries(counts).forEach(([key, row]) => {
        if (sub !== "all" && liveSubOf(key, scopeSubs) !== sub) return;
        Object.keys(totals).forEach((name) => { totals[name] += Number(row?.[name]) || 0; });
      });
      return totals;
    }

    /**
     * Replaces the slots that a live update covers. The update holds whole five-minute slots from a
     * full hour on, so a sum over `stepMs` is the whole count of that slot too.
     */
    function liveMergeBuckets(base, recent, stepMs) {
      const bySlot = new Map((Array.isArray(base) ? base : []).map((b) => [b.slot_utc, b]));
      const fresh = new Map();
      (Array.isArray(recent) ? recent : []).forEach((b) => {
        const ms = Date.parse(String(b?.slot_utc || ""));
        if (!Number.isFinite(ms)) return;
        const slot = new Date(Math.floor(ms / stepMs) * stepMs).toISOString().replace(".000Z", "Z");
        const sum = fresh.get(slot) || { slot_utc: slot, total: 0, shadow: 0, hil: 0, deny: 0, collected: 0, by_scope: {} };
        ["total", "shadow", "hil", "deny", "collected"].forEach((name) => { sum[name] += Number(b[name]) || 0; });
        Object.entries(b.by_scope || {}).forEach(([key, counts]) => {
          const prev = sum.by_scope[key] || [0, 0, 0, 0];
          sum.by_scope[key] = prev.map((n, i) => n + (Number(counts[i]) || 0));
        });
        fresh.set(slot, sum);
      });
      let changed = false;
      fresh.forEach((sum, slot) => {
        const prev = bySlot.get(slot);
        if (prev && ["total", "hil", "deny", "collected"].every((name) => (Number(prev[name]) || 0) === sum[name])) return;
        bySlot.set(slot, sum);
        changed = true;
      });
      return { buckets: Array.from(bySlot.values()), changed };
    }

    /** Upper limits of the first three heat levels: a quarter of the active slots falls in each level. */
    function liveHeatCuts(totals) {
      const active = totals.filter((n) => n > 0).sort((a, b) => a - b);
      if (!active.length) return null;
      return [0.25, 0.5, 0.75].map((part) => active[Math.min(active.length - 1, Math.ceil(active.length * part) - 1)]);
    }

    function liveHeatLevel(total, cuts) {
      if (!(total > 0) || !cuts) return 0;
      if (cuts[0] === cuts[2] && total === cuts[0]) return 2;
      const at = cuts.findIndex((limit) => total <= limit);
      return at < 0 ? 4 : at + 1;
    }

    /** Fills the lists that an update could not read with the last known ones, and remembers the rest. */
    function liveFillFrame(payload, last) {
      const full = { ...payload };
      ["incidents", "hil_queue", "latest_audit_events", "realtime_resources", "scope_counts"].forEach((name) => {
        if (payload[name] == null) full[name] = last[name];
        else last[name] = payload[name];
      });
      return full;
    }

    /** Counts that rose since the last look: `[["incidents", from, to], ...]`. The first look reports none. */
    function liveRises(prev, next) {
      if (!prev) return [];
      return ["incidents", "approvals"].filter((name) => next[name] > prev[name]).map((name) => [name, prev[name], next[name]]);
    }

    function isOpenLiveIncident(inc) {
      const st = String(inc?.state || inc?.projected_state || inc?.lifecycle_state || inc?.status || "").toLowerCase();
      return st !== "resolved" && st !== "closed";
    }

    /** Age of the latest record as `[Korean, English]`. */
    function liveAge(minutes) {
      if (minutes < 60) return [`${minutes}분`, `${minutes} min`];
      if (minutes < 2880) return [`${Math.floor(minutes / 60)}시간`, `${Math.floor(minutes / 60)} h`];
      return [`${Math.floor(minutes / 1440)}일`, `${Math.floor(minutes / 1440)} days`];
    }

    /**
     * The one status of the live connection, as `[tone, Korean, English]`: whether updates arrive,
     * when the shown data arrived, and how old the latest record is once that is unusual.
     */
    function liveConnectionText({ state, wait = 0, clock = "", quietMinutes = null }) {
      if (state === "interrupted") {
        return ["sre",
          `실시간 연결 끊김 · ${wait}초 뒤 다시 연결${clock ? ` · ${clock}까지 받은 내용` : ""}`,
          `Live connection lost, trying again in ${wait} s${clock ? `, data as of ${clock}` : ""}`];
      }
      if (state === "waiting") return ["neutral", "실시간 연결됨 · 데이터 대기 중", "Live, waiting for data"];
      if (state !== "measured" && state !== "partial") return ["neutral", "실시간 연결 준비 중", "Preparing live connection"];
      const ko = ["실시간 연결됨"];
      const en = ["Live"];
      if (state === "partial") {
        ko.push("일부 데이터는 이전 값");
        en.push("some data is not current");
      }
      const quiet = quietMinutes == null || quietMinutes > 5;
      if (quietMinutes == null) {
        ko.push("활동 기록 없음");
        en.push("no activity recorded");
      } else if (quiet) {
        const [ageKo, ageEn] = liveAge(quietMinutes);
        ko.push(`마지막 활동 ${ageKo} 전`);
        en.push(`last activity ${ageEn} ago`);
      }
      if (clock) {
        ko.push(`${clock} 갱신`);
        en.push(`updated ${clock}`);
      }
      return [state === "partial" || quiet ? "sre" : "live", ko.join(" · "), en.join(", ")];
    }
    // </fdai-ops-live-logic>

    let liveScopeSubs = {};
    const liveLastFrame = {};
    const liveTotals = { resources: null, links: null, approvals: null };
    let liveNoticeBase = null;
    let liveStreamDown = false;
    let liveRetryTimer = null;
    let liveConnection = { state: "not-measured", wait: 0 };

    function setLiveBadge(id, tone, text) {
      const badge = document.getElementById(id);
      if (!badge || (badge.textContent === text && badge.classList.contains(`tone-${tone}`))) return;
      badge.className = `cs-badge tone-${tone}`;
      badge.replaceChildren(domEl("span", { className: "cs-dot" }), document.createTextNode(text));
    }

    /** Draws the connection status. Counts cover every subscription, so a filtered screen leaves them out. */
    function renderLiveConnection(next) {
      if (next) liveConnection = next;
      const badge = document.getElementById("liveStreamStatusBadge");
      if (!badge) return;
      const { latestEventAt, events1h, events24h } = liveLastDataFreshness;
      const eventMs = Date.parse(latestEventAt);
      const [tone, ko, en] = liveConnectionText({
        ...liveConnection,
        clock: liveClock(liveDataAtMs),
        quietMinutes: Number.isFinite(eventMs) ? Math.max(0, Math.floor((Date.now() - eventMs) / 60000)) : null,
      });
      setLiveBadge("liveStreamStatusBadge", tone, opsTx(ko, en));
      badge.setAttribute("data-measurement-state", liveConnection.state);
      const facts = [];
      if (liveConnection.state === "partial") facts.push(["운영 서비스가 일부 요청에 답하지 않아 기록된 값을 표시합니다.", "The operator service did not answer every request, so recorded values are shown."]);
      if (Number.isFinite(eventMs)) facts.push([`마지막 활동 ${formatEventClockWithDate(eventMs)}`, `Last activity ${formatEventClockWithDate(eventMs)}`]);
      if (currentSub === "all" && typeof events1h === "number") facts.push([`최근 1시간 활동 ${events1h.toLocaleString()}건`, `${events1h.toLocaleString()} records in the last hour`]);
      if (currentSub === "all" && typeof events24h === "number") facts.push([`최근 24시간 활동 ${events24h.toLocaleString()}건`, `${events24h.toLocaleString()} records in the last 24 hours`]);
      if (typeof lastLiveSseLatencyMs === "number") facts.push([`응답 시간 ${Math.round(lastLiveSseLatencyMs)}ms`, `Response time ${Math.round(lastLiveSseLatencyMs)} ms`]);
      badge.title = facts.map((fact) => opsTx(...fact)).join("\n");
    }

    /** Clock time in the time zone that the operator chose, or "". */
    function liveClock(ms) {
      if (!(ms > 0)) return "";
      const iso = new Date(ms).toISOString();
      return window.fdaiTimezone?.format?.(iso, { timeOnly: true })
        || (window.fdaiV1Humanize?.localClock ? `${window.fdaiV1Humanize.localClock(iso)} KST` : iso.slice(11, 19) + " UTC");
    }

    /** Resources, waiting approvals and open incidents for the subscription that the page shows. */
    function liveFigures(sub = currentSub) {
      const scoped = liveScopeTotals(liveLastFrame.scope_counts, sub, liveScopeSubs);
      const listed = normalizeLiveIncidents(liveLastFrame.incidents).filter(isOpenLiveIncident)
        .filter((inc) => sub === "all" || liveSubOf(inc.resource || inc.target_ref, liveScopeSubs) === sub).length;
      return {
        resources: scoped?.resources || (sub === "all" ? liveTotals.resources : null),
        links: sub === "all" ? liveTotals.links : null,
        approvals: sub === "all" ? (liveTotals.approvals ?? scoped?.hil_pending ?? null) : (scoped?.hil_pending ?? null),
        incidents: Math.max(listed, scoped?.open_incidents || 0),
      };
    }

    function renderLiveCoverage() {
      const now = liveFigures();
      const obsEl = document.getElementById("liveObservedCount");
      if (obsEl) {
        obsEl.textContent = typeof now.resources !== "number"
          ? "미수집"
          : typeof now.links === "number"
            ? `${now.resources.toLocaleString()}개 (연결 관계 ${now.links.toLocaleString()}건)`
            : `${now.resources.toLocaleString()}개`;
      }
      const label = document.getElementById("liveActiveRulesLabel");
      if (label) label.textContent = "승인 대기";
      const countEl = document.getElementById("liveActiveRulesCount");
      if (countEl) {
        countEl.textContent = typeof now.approvals === "number" ? `${now.approvals.toLocaleString()}건` : "미수집";
        const item = countEl.closest(".ops-coverage-item");
        if (item) item.style.display = isLiteOpsMode() && !now.approvals ? "none" : "";
      }
    }

    /** Tells the operator about new incidents and approvals, once for each rise of the real count. */
    function notifyLiveRises() {
      const all = liveFigures("all");
      const next = { incidents: all.incidents, approvals: all.approvals || 0 };
      const rises = liveRises(liveNoticeBase, next);
      liveNoticeBase = next;
      rises.forEach(([name, from, to]) => {
        const incident = name === "incidents";
        opsNotify(
          `live-${name}:${from}:${to}:${Date.now()}`,
          incident ? "critical" : "warning",
          incident ? opsTx("진행 중인 장애가 늘었습니다", "More incidents are open") : opsTx("승인 대기가 늘었습니다", "More approvals are waiting"),
          incident
            ? opsTx(`진행 중인 장애가 ${from}건에서 ${to}건으로 늘었습니다.`, `Open incidents rose from ${from} to ${to}.`)
            : opsTx(`승인을 기다리는 요청이 ${from}건에서 ${to}건으로 늘었습니다.`, `Requests waiting for approval rose from ${from} to ${to}.`),
          incident ? "/operations/incidents" : "/operations/hil-queue"
        );
      });
    }

    /** Draws the parts of the screen that follow the subscription filter. */
    function renderLiveScope() {
      renderLiveCoverage();
      if (liveHeatmapState.isLive) redrawLiveHeatmap();
      renderLiveConnection();
      syncLiveTileFilterLabels();
      renderLiveTiles();
      const note = document.getElementById("liveSourceScopeNote");
      if (note) note.hidden = currentSub === "all";
    }

    /** Shows that the page no longer receives data, and what it still displays. */
    function showLiveStreamDown(waitSeconds) {
      setStreamingVisual(false);
      renderLiveConnection({ state: "interrupted", wait: waitSeconds });
      updateLiveTileSyncNotice();
      const dropEl = document.getElementById("liveDroppedFrames");
      if (dropEl) dropEl.textContent = opsTx(`다시 연결 중 (끊김 ${liveSseDroppedCount}회)`, `Reconnecting (lost ${liveSseDroppedCount} ${liveSseDroppedCount === 1 ? "time" : "times"})`);
      if (hydratedPanels.has("live")) {
        updateLiveMeasurementBar(
          "interrupted",
          PANEL_API_MAP.live,
          opsTx("서버와 연결이 끊겨 마지막으로 받은 내용을 표시합니다. 자동으로 다시 연결합니다.", "The connection to the server was lost. The page shows the last data it received and reconnects on its own."),
          "sre",
          "",
          "live"
        );
      }
    }
