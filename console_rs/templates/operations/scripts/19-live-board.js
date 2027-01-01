// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    /* ---------------- LIVE: the four cards of the live monitoring screen ---------------- */
    // <fdai-ops-live-board-logic>
    const LIVE_HOUR_MS = 3600000;
    const LIVE_DAY_MS = 24 * LIVE_HOUR_MS;
    const LIVE_BAR_MS = 900000;
    const LIVE_FEED_LIMIT = 12;

    /** Resource types that Azure names with a path, by the last part of the path, as `[Korean, English]`. */
    const LIVE_TYPES = {
      a: ["DNS 레코드", "DNS record"],
      "action-group": ["경고 작업 그룹", "Alert action group"],
      agents: ["Azure SRE 에이전트", "Azure SRE Agent"],
      "anomaly-alert-rule": ["이상 감지 경고 규칙", "Anomaly alert rule"],
      "application-insights": ["Application Insights", "Application Insights"],
      backendaddresspools: ["로드 밸런서 백 엔드", "Load balancer backend"],
      "container-app-environment": ["컨테이너 앱 환경", "Container Apps environment"],
      denyassignments: ["거부 할당", "Deny assignment"],
      components: ["Application Insights", "Application Insights"],
      deployments: ["배포 기록", "Deployment record"],
      diagnosticsettings: ["진단 설정", "Diagnostic setting"],
      "llm-endpoint": ["AI 모델 엔드포인트", "AI model endpoint"],
      "managed-sre-agent": ["Azure SRE 에이전트", "Azure SRE Agent"],
      managedenvironments: ["컨테이너 앱 환경", "Container Apps environment"],
      operationstatuses: ["배포 기록", "Deployment record"],
      privatednszonegroups: ["프라이빗 DNS 연결", "Private DNS link"],
      privateendpointconnectionproxies: ["프라이빗 엔드포인트 연결", "Private endpoint connection"],
      privateendpoints: ["프라이빗 엔드포인트", "Private endpoint"],
      resourcegroups: ["리소스 그룹", "Resource group"],
      serviceassociationlinks: ["서브넷 연결", "Subnet link"],
      smartdetectoralertrules: ["스마트 감지 경고 규칙", "Smart detector alert rule"],
      tags: ["태그", "Tag"],
      userassignedidentities: ["관리 ID", "Managed identity"],
      virtualnetworklinks: ["프라이빗 DNS 연결", "Private DNS link"],
      workflows: ["Logic App 워크플로", "Logic App workflow"],
    };

    /** Plain name of a path-like resource type, or null when the type has no entry. */
    function liveTypeText(type) {
      const last = String(type || "").toLowerCase().split(/[/.]/).pop();
      return Object.hasOwn(LIVE_TYPES, last) ? LIVE_TYPES[last] : null;
    }

    /** Resource group in a resource reference, or "". */
    function liveGroupOf(ref) {
      return (/\/resource-?groups?\/([^/]+)/i.exec(String(ref || "")) || [])[1] || "";
    }

    /** Kind of a feed item: a problem or request, a signal, a resource change or a routine check. */
    function liveKindOf(tile) {
      if (tile.id.startsWith("inc:") || tile.filter === "hil" || tile.filter === "deny") return "alert";
      if (tile.id.startsWith("rt:")) return "change";
      return /^observability\./.test(tile.raw?.resource_type || "") ? "signal" : "check";
    }

    /**
     * What happened in the last 24 hours, newest first. An incident appears once: when it opened, or,
     * once it is resolved, when it ended. The record that opened it does not get a second line.
     */
    function liveFeedItems(tiles, incidents, now) {
      const recent = (ms) => ms > 0 && now - ms < LIVE_DAY_MS;
      const items = [];
      incidents.forEach((inc) => {
        const number = String(inc.incident_number || inc.correlation_id || inc.incident_id || "INC");
        const open = isOpenLiveIncident(inc);
        const openedAt = Date.parse(inc.opened_at) || 0;
        const at = open ? openedAt : (Date.parse(inc.last_updated_at) || 0);
        if (recent(at)) items.push({ id: `${open ? "open" : "end"}:${number}`, key: `inc:${number}`, kind: "alert", what: open ? "opened" : "resolved", at, openedAt, number, inc, tile: tiles.find((t) => t.id === `inc:${number}`) || null });
      });
      tiles.forEach((tile) => {
        const at = tile.eventMs || 0;
        if (tile.id.startsWith("inc:") || !recent(at) || /^incident\./.test(tile.raw?.action_kind || "")) return;
        const kind = liveKindOf(tile);
        // An agent record without a target says only that the agent worked, so such records share one line.
        const routine = kind === "check" && !tile.target;
        const key = kind === "change"
          ? `change:${Math.floor(at / 600000)}:${tile.status}`
          : routine ? "routine" : `${kind}:${tile.title}:${tile.target}`;
        items.push({ id: tile.id, key, kind, what: tile.id.startsWith("hil:") ? "request" : tile.filter === "deny" ? "blocked" : routine ? "routine" : kind, at, group: liveGroupOf(tile.rawTarget), tile });
      });
      return items.sort((a, b) => b.at - a.at);
    }

    /**
     * An update names only the newest records. The older ones of the last 24 hours stay in the feed.
     * Incidents and requests always come as a whole list, so a missing one is really gone.
     */
    function liveKeepTiles(next, prev, now) {
      const ids = new Set(next.map((t) => t.id));
      const old = prev.filter((t) => !ids.has(t.id) && !/^(inc|hil):/.test(t.id) && now - (t.eventMs || 0) < LIVE_DAY_MS);
      return [...next, ...old.slice(0, 200)];
    }

    /** One line per thing that repeats, with its newest item first. */
    function liveFeedGroups(items) {
      const groups = new Map();
      items.forEach((item) => {
        if (!groups.has(item.key)) groups.set(item.key, { ...item, items: [] });
        groups.get(item.key).items.push(item);
      });
      return [...groups.values()];
    }

    /** Heading over the items of one period, as `[Korean, English]`. `dayOf` names the calendar day of a time. */
    function livePeriod(at, now, dayOf) {
      if (now - at < 600000) return ["최근 10분", "Last 10 minutes"];
      if (now - at < LIVE_HOUR_MS) return ["최근 1시간", "Last hour"];
      return dayOf(at) === dayOf(now) ? ["오늘", "Today"] : ["어제", "Yesterday"];
    }

    /** The last 24 hours in 15-minute bars, oldest first; the last bar is the current one. */
    function liveDayBars(buckets, now) {
      const end = Math.floor(now / LIVE_BAR_MS) * LIVE_BAR_MS + LIVE_BAR_MS;
      const bars = Array.from({ length: LIVE_DAY_MS / LIVE_BAR_MS }, (_, i) => ({ at: end - LIVE_DAY_MS + i * LIVE_BAR_MS, total: 0, collected: 0, hil: 0, deny: 0 }));
      buckets.forEach((b) => {
        const bar = bars[Math.floor((Date.parse(b?.slot_utc) - bars[0].at) / LIVE_BAR_MS)];
        if (bar) ["total", "collected", "hil", "deny"].forEach((name) => { bar[name] += Number(b[name]) || 0; });
      });
      return bars;
    }

    /** Seven calendar days of 48 half hours. `partsOf` gives the day and the minute of the day of a time. */
    function liveWeekRows(buckets, now, partsOf) {
      const rows = Array.from({ length: 7 }, (_, i) => ({ at: now - (6 - i) * LIVE_DAY_MS, slots: Array(48).fill(0), total: 0 }));
      const byDay = new Map(rows.map((row) => [partsOf(row.at).day, row]));
      buckets.forEach((b) => {
        const ms = Date.parse(b?.slot_utc);
        const parts = Number.isFinite(ms) ? partsOf(ms) : null;
        const row = parts && byDay.get(parts.day);
        if (!row) return;
        row.slots[Math.floor(parts.minute / 30)] += Number(b.total) || 0;
        row.total += Number(b.total) || 0;
      });
      return { rows, nowSlot: Math.floor(partsOf(now).minute / 30) };
    }

    /** Round top of the scale for a highest value. */
    function liveAxisTop(max) {
      const unit = 10 ** Math.floor(Math.log10(Math.max(1, max)));
      return [1, 2, 4, 6, 10].map((n) => n * unit).find((n) => n >= max) || 1;
    }

    /** What is wrong with a collector, as `[Korean, English]`. */
    function liveSourceProblem(source) {
      const fresh = String(source?.freshness_state || "").toLowerCase();
      const coverage = String(source?.coverage || "").toLowerCase();
      if (coverage === "unreachable") return ["연결 안 됨", "Not reachable"];
      if (fresh === "unavailable" || coverage === "unmeasured" || coverage === "unavailable") return ["아직 수집 안 됨", "Nothing collected yet"];
      if (fresh === "expired") return ["오래 갱신 안 됨", "Not updated for long"];
      if (fresh === "stale") return ["늦어지고 있음", "Late"];
      if (coverage === "partial" || String(source?.status || "").toLowerCase() === "partial") return ["일부만 수집됨", "Partly collected"];
      return ["확인 필요", "Needs a check"];
    }

    /** Short name of a resource type. The dictionary knows the full name, so the part in brackets goes last. */
    function liveTypeName(full, say) {
      return say(String(full || "")).replace(/\s*\([^)]*\)/g, "");
    }
    // </fdai-ops-live-board-logic>

    const LIVE_TILES = [];
    let currentSub = "all";
    let liveHeatmapState = { isLive: false, weekBuckets: [], dayBuckets: [] };
    let liveSources = null;
    let liveEmptyText = "";
    const liveBoard = { range: "day", kind: "all", query: "", open: new Set(), all: false, allSources: false, seen: null, drawn: {}, at: 0 };
    const LIVE_SEVERITY = { critical: ["긴급", "Critical", "sec is-strong"], high: ["높음", "High", "sre"], medium: ["보통", "Medium", "neutral"], low: ["낮음", "Low", "neutral"] };

    // The language engine loads after this script and reads the texts from this list.
    (window.__FDAI_I18N_DOMAIN_CATALOGS__ = window.__FDAI_I18N_DOMAIN_CATALOGS__ || []).push(Object.fromEntries(Object.values(LIVE_TYPES)));

    const liveCount = (n) => Number(n || 0).toLocaleString(window.fdaiV1I18n?.isEn?.() ? "en-US" : "ko-KR");
    const liveTr = (pair) => opsTx(pair[0], pair[1]);
    /** A Korean label of a feed item in the language of the page. */
    const liveSay = (ko) => opsTx(String(ko || ""), opsEnOf(ko));
    const liveAgo = (ms) => (ms > 0 ? window.fdaiTime.ago(ms) : opsTx("시각 기록 없음", "No time recorded"));

    /** Date parts of a time in the time zone that the operator chose. */
    let liveDateFormat = null;
    function liveParts(ms) {
      const zone = window.fdaiTimezone?.get?.() || "Asia/Seoul";
      if (liveDateFormat?.zone !== zone) {
        liveDateFormat = { zone, f: new Intl.DateTimeFormat("en-US", { timeZone: zone, hourCycle: "h23", weekday: "short", month: "numeric", day: "numeric", hour: "2-digit", minute: "2-digit" }) };
      }
      const p = Object.fromEntries(liveDateFormat.f.formatToParts(ms).map((x) => [x.type, x.value]));
      return { day: `${p.month}/${p.day}`, weekday: p.weekday, clock: `${p.hour}:${p.minute}`, minute: Number(p.hour) * 60 + Number(p.minute) };
    }
    const LIVE_WEEKDAYS = { Mon: "월", Tue: "화", Wed: "수", Thu: "목", Fri: "금", Sat: "토", Sun: "일" };

    /** Draws a card only when its content changed, so that focus and hover survive an update. */
    function liveOnce(card, content, draw) {
      const sig = JSON.stringify([content, document.documentElement.lang, window.fdaiTimezone?.get?.()]);
      if (liveBoard.drawn[card] === sig) return;
      liveBoard.drawn[card] = sig;
      draw();
    }

    function liveNote(text) {
      const line = domEl("div", { className: "live-note", text: text === OPS_LOADING_REASON ? "" : text });
      if (text === OPS_LOADING_REASON) line.appendChild(domEl("span")).setAttribute("data-wait", "rows");
      return line;
    }

    /** Draws the cards again from the data that is already here. */
    function renderLiveBoard() {
      if (!document.getElementById("liveBoard")) return;
      liveBoard.at = Date.now();
      const incidents = normalizeLiveIncidents(liveLastFrame.incidents)
        .filter((inc) => currentSub === "all" || liveSubOf(inc.resource || inc.target_ref || inc.subscription, liveScopeSubs) === currentSub);
      renderLiveTodo(incidents);
      renderLiveFlow(incidents);
      renderLiveFeed(incidents);
      renderLiveSources();
    }

    function liveIncidentPlace(inc, tile) {
      const ref = String(inc.resource || "").replace(/^resource:/i, "");
      if (ref && liveScopeKey(ref) === ref.toLowerCase().replace(/^\/?subscriptions\/|\/$/g, "")) return window.FdaiParts.where.wholeName(ref);
      const place = tile?.targetHuman ? liveSay(tile.targetHuman) : leafResourceName(ref);
      const name = /^[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$/i.test(place) ? `${place.slice(0, 8)}…` : place;
      return opsNameAndMore(name, Number(inc.affected_resource_count) || 1);
    }

    /** Open incidents and waiting approvals: what a person has to act on. */
    function renderLiveTodo(incidents) {
      const box = document.getElementById("liveTodoList");
      if (!box || !liveHeatmapState.isLive) return;
      const figures = liveFigures();
      const open = incidents.filter(isOpenLiveIncident).map((inc) => {
        const number = String(inc.incident_number || inc.correlation_id || inc.incident_id || "INC");
        const tile = LIVE_TILES.find((t) => t.id === `inc:${number}`);
        return { number, tile, severity: String(inc.severity || "").toLowerCase(), at: Date.parse(inc.opened_at) || 0, title: humanizeIncidentText(inc.title || "") || opsTx("장애", "Incident"), place: liveIncidentPlace(inc, tile) };
      }).sort((a, b) => Number(b.severity === "critical") - Number(a.severity === "critical") || b.at - a.at);
      const total = Math.max(open.length, figures.incidents || 0);
      const waiting = isLiteOpsMode() ? 0 : figures.approvals || 0;
      const first = LIVE_TILES.find((t) => t.id.startsWith("hil:") && matchesSub(t.sub));
      liveOnce("todo", [open.map((o) => [o.number, o.title, o.place, liveAgo(o.at), Boolean(o.tile)]), total, waiting, first?.id, liveEmptyText], () => {
        const head = document.getElementById("liveTodoCount");
        const parts = [total ? opsTx(`장애 ${liveCount(total)}건`, `${liveCount(total)} ${total === 1 ? "incident" : "incidents"}`) : "", waiting ? opsTx(`승인 ${liveCount(waiting)}건`, `${liveCount(waiting)} ${waiting === 1 ? "approval" : "approvals"}`) : ""];
        if (head) head.textContent = parts.filter(Boolean).join(" · ");
        const row = (tag, tone, label, title, meta, opts) => domEl(tag, { className: "live-row", ...opts },
          domEl("span", { className: `live-tag tone-${tone}`, text: label }),
          domEl("span", { className: "live-text" }, domEl("strong", { text: title }), meta ? domEl("span", { className: "live-meta" }, meta) : null),
          domEl("i", { className: "live-chev", attrs: { "aria-hidden": "true" } }));
        const rows = open.map((o) => {
          const [ko, en, tone] = LIVE_SEVERITY[o.severity] || ["확인", "Check", "neutral"];
          const meta = [domEl("span", { className: Date.now() - o.at < LIVE_HOUR_MS ? "is-new" : "", text: liveAgo(o.at) }), ` · ${[o.place, o.number].filter(Boolean).join(" · ")}`];
          return o.tile
            ? row("button", tone, opsTx(ko, en), liveSay(o.title), meta, { type: "button", attrs: { "data-live-open": o.tile.id } })
            : row("a", tone, opsTx(ko, en), liveSay(o.title), meta, { href: buildPanelItemUrl("incidents", o.number) });
        });
        if (total > open.length) rows.push(row("a", "sec", opsTx("장애", "Incident"), opsTx(`다른 장애 ${liveCount(total - open.length)}건`, `${liveCount(total - open.length)} more`), null, { href: "/operations/incidents" }));
        if (!total) rows.unshift(liveNote(liveEmptyText ? liveSay(liveEmptyText) : waiting || isLiteOpsMode() ? opsTx("진행 중인 장애가 없습니다.", "No open incidents.") : opsTx("처리할 장애나 승인 요청이 없습니다.", "No incidents or approvals to handle.")));
        if (waiting) {
          rows.push(row("a", "human", opsTx("승인", "Approval"), opsTx(`승인을 기다리는 요청 ${liveCount(waiting)}건`, `${liveCount(waiting)} ${waiting === 1 ? "request waits" : "requests wait"} for approval`),
            first ? (waiting > 1 ? opsTx(`${first.target} 등`, `${first.target} and others`) : first.target) : null, { href: "/operations/hil-queue" }));
        }
        box.replaceChildren(...rows);
      });
    }

    const LIVE_SVG = "http://www.w3.org/2000/svg";
    function liveSvg(tag, attrs, text) {
      const node = document.createElementNS(LIVE_SVG, tag);
      Object.entries(attrs).forEach(([k, v]) => node.setAttribute(k, String(v)));
      if (text != null) node.textContent = text;
      return node;
    }

    /** Activity over time: the last 24 hours as bars, or seven days as a grid of half hours. */
    function renderLiveFlow(incidents) {
      const box = document.getElementById("liveFlowPlot");
      const width = box?.clientWidth || 0;
      if (!width || !liveHeatmapState.isLive) return;
      const day = liveBoard.range === "day";
      const now = Date.now();
      const buckets = liveScopedBuckets((day ? liveHeatmapState.dayBuckets : liveHeatmapState.weekBuckets) || [], currentSub, liveScopeSubs) || [];
      const sum = buckets.reduce((n, b) => n + (Number(b?.total) || 0), 0);
      document.querySelectorAll("[data-hm-range]").forEach((btn) => {
        const on = btn.getAttribute("data-hm-range") === liveBoard.range;
        btn.classList.toggle("is-active", on);
        btn.setAttribute("aria-pressed", String(on));
      });
      liveOnce("flow", [day, width, Math.floor(now / 60000), buckets.length, sum, incidents.map((inc) => inc.opened_at), liveEmptyText], () => {
        window.fdaiTip?.hide?.();
        // Without an answer from the server there is no number to show, not even zero.
        if (liveEmptyText && !buckets.length) {
          liveFlowFacts();
          box.replaceChildren(liveNote(liveSay(liveEmptyText)));
        } else if (day) drawLiveBars(box, width, buckets, incidents, now);
        else drawLiveWeek(box, buckets, now);
      });
    }

    function liveFlowFacts(...pairs) {
      document.getElementById("liveFlowFacts")?.replaceChildren(...pairs.map(([label, value]) => domEl("span", null, label, " ", domEl("strong", { text: value }))));
    }

    const liveTipRows = (rows) => rows.map(([name, value]) => `${name}|${value}`).join(";");

    /** Sets the hover text of a bar or cell, and shows the same text under the chart for keyboard use. */
    function liveMark(node, title, rows) {
      node.setAttribute("data-ut-title", title);
      node.setAttribute("data-ut-rows", liveTipRows(rows));
      node.setAttribute("data-live-mark", `${title}: ${rows.map(([k, v]) => `${k} ${v}`).join(", ")}`);
    }

    function drawLiveBars(box, width, buckets, incidents, now) {
      const bars = liveDayBars(buckets, now);
      const total = bars.reduce((n, b) => n + b.total, 0);
      const lastHour = buckets.reduce((n, b) => n + (Date.parse(b?.slot_utc) >= now - LIVE_HOUR_MS ? Number(b.total) || 0 : 0), 0);
      liveFlowFacts([opsTx("최근 1시간", "Last hour"), liveCount(lastHour)], [opsTx("최근 24시간", "Last 24 hours"), liveCount(total)]);
      const [height, left, top, base] = [150, 46, 16, 124];
      const start = bars[0].at;
      const scale = liveAxisTop(Math.max(...bars.map((b) => b.total)));
      const x = (ms) => left + ((ms - start) / LIVE_DAY_MS) * (width - left - 2);
      const y = (n) => base - (n / scale) * (base - top);
      const step = (width - left - 2) / bars.length;
      const barWidth = Math.max(1.5, step - 2);
      const svg = liveSvg("svg", { viewBox: `0 0 ${width} ${height}`, width, height, role: "img", tabindex: 0, "data-ut-own": "1", "aria-label": opsTx(`최근 24시간 활동 ${liveCount(total)}건. 막대 하나가 15분입니다. 좌우 화살표 키로 살펴볼 수 있습니다.`, `${liveCount(total)} records in the last 24 hours, one bar for 15 minutes. Use the left and right arrow keys to read them.`) });
      [0, scale / 2, scale].filter(Number.isInteger).forEach((n) => svg.append(
        liveSvg("line", { x1: left, x2: width, y1: y(n), y2: y(n), class: n ? "live-grid" : "live-base" }),
        liveSvg("text", { x: left - 8, y: y(n) + 4, "text-anchor": "end" }, liveCount(n))
      ));
      const every = width < 520 ? 6 : 3;
      for (let ms = Math.ceil(start / LIVE_HOUR_MS) * LIVE_HOUR_MS; ms < now; ms += LIVE_HOUR_MS) {
        const p = liveParts(ms);
        if ((p.minute / 60) % every || x(ms) > width - 20 || x(ms) < left + 12) continue;
        svg.append(liveSvg("text", { x: x(ms), y: height - 6, "text-anchor": "middle" }, p.minute ? p.clock : p.day));
      }
      let marks = 0;
      bars.forEach((bar, i) => {
        const g = liveSvg("g", { class: `live-bar${i === bars.length - 1 ? " is-now" : ""}` });
        const h = bar.total ? Math.max(2, base - y(bar.total)) : 0;
        const at = x(bar.at) + 1;
        const r = Math.min(2.5, barWidth / 2, h);
        if (h) g.append(liveSvg("path", { d: `M${at},${base}v${-(h - r)}q0,${-r} ${r},${-r}h${barWidth - 2 * r}q${r},0 ${r},${r}v${h - r}z` }));
        const opened = incidents.filter((inc) => { const ms = Date.parse(inc.opened_at); return ms >= bar.at && ms < bar.at + LIVE_BAR_MS; });
        if (opened.length) {
          marks += 1;
          g.append(liveSvg("path", { class: "live-incident", d: `M${at + barWidth / 2},${Math.max(8, base - h - 9) - 6}l6,6l-6,6l-6,-6z` }));
        }
        g.append(liveSvg("rect", { class: "live-hit", x: x(bar.at), y: top - 10, width: step, height: base - top + 10 }));
        liveMark(g, `${liveParts(bar.at).clock}–${liveParts(bar.at + LIVE_BAR_MS).clock}`, [
          [opsTx("전체", "Total"), liveCount(bar.total)],
          [opsTx("자동 점검", "Automatic checks"), liveCount(Math.max(0, bar.total - bar.collected - bar.hil - bar.deny))],
          [opsTx("리소스 수집", "Resource data"), liveCount(bar.collected)],
          ...(bar.hil ? [[opsTx("승인 요청", "Approval requests"), liveCount(bar.hil)]] : []),
          ...(bar.deny ? [[opsTx("정책 차단", "Blocked by policy"), liveCount(bar.deny)]] : []),
          ...opened.map((inc) => [opsTx("장애 발생", "Incident opened"), inc.incident_number || ""]),
        ]);
        svg.append(g);
      });
      box.replaceChildren(svg, liveFlowKey(
        opsTx("막대 하나가 15분입니다.", "One bar is 15 minutes."),
        marks ? domEl("span", { className: "live-key-mark" }, domEl("i", { className: "live-diamond", attrs: { "aria-hidden": "true" } }), opsTx("장애 발생", "Incident opened")) : null
      ));
    }

    function drawLiveWeek(box, buckets, now) {
      const { rows, nowSlot } = liveWeekRows(buckets, now, liveParts);
      const total = rows.reduce((n, row) => n + row.total, 0);
      const cuts = liveHeatCuts(rows.flatMap((row) => row.slots));
      const most = Math.max(1, ...rows.map((row) => row.total));
      liveFlowFacts([opsTx("최근 7일", "Last 7 days"), liveCount(total)], [opsTx("하루 평균", "Daily average"), liveCount(Math.round(total / 7))]);
      const grid = domEl("div", { className: "live-week", attrs: { role: "img", tabindex: 0, "aria-label": opsTx(`최근 7일 활동 ${liveCount(total)}건. 한 칸이 30분입니다. 화살표 키로 살펴볼 수 있습니다.`, `${liveCount(total)} records in the last 7 days, one cell for 30 minutes. Use the arrow keys to read them.`) } },
        domEl("span"),
        domEl("div", { className: "live-week-hours" }, ...["00:00", "06:00", "12:00", "18:00"].map((text) => domEl("span", { text }))),
        domEl("span", { className: "live-week-head", text: opsTx("하루 합계", "Per day") }));
      rows.forEach((row, i) => {
        const today = i === 6;
        const p = liveParts(row.at);
        const name = `${p.day} ${opsTx(LIVE_WEEKDAYS[p.weekday], p.weekday)}`;
        const cells = row.slots.map((n, slot) => {
          if (today && slot > nowSlot) return domEl("i", { className: "is-future" });
          const cell = domEl("i", { className: `live-lv-${liveHeatLevel(n, cuts)}${today && slot === nowSlot ? " is-now" : ""}` });
          const clock = (s) => `${String(Math.floor(s / 2) % 24).padStart(2, "0")}:${s % 2 ? "30" : "00"}`;
          liveMark(cell, `${name} ${clock(slot)}–${clock(slot + 1)}`, [[opsTx("활동", "Records"), liveCount(n)]]);
          return cell;
        });
        grid.append(
          domEl("span", { className: today ? "live-week-day is-today" : "live-week-day", text: today ? opsTx("오늘", "Today") : name }),
          domEl("div", { className: "live-week-cells" }, ...cells),
          domEl("span", { className: "live-week-total" }, domEl("span", { className: "live-week-bar" }, domEl("i", { style: `width:${row.total ? Math.max(2, (row.total / most) * 100) : 0}%` })), domEl("strong", { text: liveCount(row.total) }))
        );
      });
      box.replaceChildren(grid, liveFlowKey(
        opsTx("한 칸이 30분입니다.", "One cell is 30 minutes."),
        domEl("span", { className: "live-key-mark", attrs: { "aria-hidden": "true" } }, opsTx("적음", "Few"), ...[0, 1, 2, 3, 4].map((n) => domEl("i", { className: `live-scale live-lv-${n}` })), opsTx("많음", "Many"))
      ));
    }

    function liveFlowKey(text, legend) {
      return domEl("div", { className: "live-key" }, domEl("span", { attrs: { "data-live-readout": text, "aria-live": "polite" }, text }), legend);
    }

    /** Arrow keys move over the bars or cells and read each one under the chart. */
    function moveLiveMark(ev) {
      const step = { ArrowLeft: -1, ArrowRight: 1, ArrowUp: -48, ArrowDown: 48 }[ev.key];
      const chart = ev.target instanceof Element ? ev.target.closest("svg, .live-week") : null;
      if (!step || !chart || (Math.abs(step) > 1 && chart.tagName === "svg")) return;
      ev.preventDefault();
      const marks = [...chart.querySelectorAll("[data-live-mark]")];
      const from = marks.findIndex((node) => node.classList.contains("is-active"));
      const next = marks[Math.min(marks.length - 1, Math.max(0, (from < 0 ? marks.length - (step > 0 ? 1 : 0) : from) + step))];
      marks[from]?.classList.remove("is-active");
      next?.classList.add("is-active");
      const readout = document.querySelector("#liveFlowPlot [data-live-readout]");
      if (readout && next) readout.textContent = next.getAttribute("data-live-mark");
    }

    function liveNames(names) {
      const own = [...new Set(names.filter(Boolean))];
      const rest = own.length - 2;
      const head = own.slice(0, 2).join(", ");
      return rest > 0 ? opsTx(`${head} 외 ${rest}종류`, `${head} and ${rest} more`) : head;
    }

    /** Title, second line, tag and icon of a line of the feed. */
    function liveFeedText(g) {
      const n = g.items.length;
      const tile = g.tile;
      const since = n > 1 ? liveParts(g.items[n - 1].at).clock : "";
      const typeName = (item) => liveTypeName(item.tile.targetHuman, liveSay);
      if (g.what === "opened" || g.what === "resolved") {
        const place = liveIncidentPlace(g.inc, tile);
        const [ko, en] = liveAge(Math.max(1, Math.round((g.at - g.openedAt) / 60000)));
        const icon = iconForResourceType(liveRefType(g.inc.resource) || "monitor");
        return g.what === "opened"
          ? { icon, title: opsTx(`장애 발생: ${humanizeIncidentText(g.inc.title || "")}`, `Incident opened: ${opsEnOf(humanizeIncidentText(g.inc.title || ""))}`), meta: [place, g.number], tag: ["sec", opsTx("장애", "Incident")] }
          : { icon, title: opsTx(`장애 해결: ${place || g.number}`, `Incident resolved: ${place || g.number}`), meta: [g.openedAt > 0 ? opsTx(`${liveParts(g.openedAt).clock} 발생, ${ko} 만에 복구`, `Opened ${liveParts(g.openedAt).clock}, recovered in ${en}`) : "", g.number], tag: ["live", opsTx("해결", "Resolved")] };
      }
      if (g.kind === "change") {
        const did = String(tile.status || "").replace(/^리소스 /, "");
        const groups = [...new Set(g.items.map((item) => item.group).filter(Boolean))];
        const names = n > 1 ? liveNames(g.items.map(typeName)) : typeName(g);
        const more = groups.length - 1;
        return {
          icon: n > 1 ? "/azure-icons/resource-graph.svg" : tile.icon,
          title: opsTx(`리소스 ${did}: ${names}`, `${opsEnOf(`리소스 ${did}`)}: ${names}`),
          meta: [n === 1 ? tile.target : groups.length ? (more > 0 ? opsTx(`${groups[0]} 외 리소스 그룹 ${more}개`, `${groups[0]} and ${more} more resource ${more === 1 ? "group" : "groups"}`) : groups[0]) : tile.target],
          count: opsTx(`${n}개`, `${n} items`),
        };
      }
      if (g.what === "request") return { icon: tile.icon, title: liveSay("승인 요청"), meta: [liveSay(tile.title)], tag: ["human", opsTx("승인", "Approval")] };
      if (g.what === "routine") return { icon: tile.agentIcon, title: liveNames(g.items.map((item) => liveSay(item.tile.title))), meta: [opsTx("에이전트 작업 기록", "Agent records"), since ? opsTx(`${since}부터`, `since ${since}`) : ""], count: opsTx(`${n}회`, `${n} times`) };
      const target = String(tile.target || "");
      const name = target ? String(tile.title).replace(` · ${target}`, "").replace(`${target} · `, "") : tile.title;
      return {
        icon: tile.icon,
        title: liveSay(name),
        meta: [target && target !== name ? liveSay(target) : liveSay(tile.status), since ? opsTx(`${since}부터 반복`, `repeated since ${since}`) : ""],
        count: opsTx(`${n}회`, `${n} times`),
        tag: g.kind === "signal" ? ["sre", opsTx("이상 신호", "Signal")] : g.what === "blocked" ? ["sec", opsTx("차단", "Blocked")]
          : tile.rawAction === "control_loop.compliant" && tile.raw?.rule_id ? ["live", opsTx("해소됨", "Fixed")] : null,
      };
    }

    function renderLiveFeed(incidents) {
      const list = document.getElementById("liveFeedList");
      if (!list || !liveHeatmapState.isLive) return;
      const now = Date.now();
      const items = liveFeedItems(LIVE_TILES.filter((t) => matchesSub(t.sub)), incidents, now);
      const isNew = new Set(liveBoard.seen ? items.filter((item) => !liveBoard.seen.has(`${item.id}@${item.at}`)).map((item) => item.key) : []);
      liveBoard.seen = new Set(items.map((item) => `${item.id}@${item.at}`));
      const groups = liveFeedGroups(items);
      document.querySelectorAll("[data-live-filter]").forEach((btn) => {
        const kind = btn.getAttribute("data-live-filter");
        const on = kind === liveBoard.kind;
        btn.classList.toggle("is-active", on);
        btn.setAttribute("aria-pressed", String(on));
        if (kind === "alert" && isLiteOpsMode()) btn.querySelector("span").textContent = opsTx("장애", "Incidents");
        const count = btn.querySelector("em");
        if (count) count.textContent = liveEmptyText && !groups.length ? "" : liveCount(groups.filter((g) => kind === "all" || g.kind === kind).length);
      });
      const q = liveBoard.query.trim().toLowerCase();
      const lines = groups.filter((g) => liveBoard.kind === "all" || g.kind === liveBoard.kind)
        .map((g) => ({ g, text: liveFeedText(g) }))
        .filter(({ g, text }) => !q || [text.title, ...text.meta, ...g.items.flatMap((item) => [item.tile?.target, item.tile?.targetHuman, item.group])].join(" ").toLowerCase().includes(q));
      const shown = liveBoard.all ? lines : lines.slice(0, LIVE_FEED_LIMIT);
      liveOnce("feed", [liveBoard.kind, q, liveBoard.all, [...liveBoard.open], liveEmptyText, lines.length, shown.map(({ g, text }) => [g.key, g.at, g.items.length, text.title, text.meta, livePeriod(g.at, now, (ms) => liveParts(ms).day)])], () => {
        const focused = list.contains(document.activeElement) ? document.activeElement.getAttribute("data-live-line") : null;
        if (!lines.length) {
          list.replaceChildren(q || liveBoard.kind !== "all"
            ? domEl("div", { className: "live-note" }, opsTx("조건에 맞는 활동이 없습니다.", "No activity matches."), domEl("button", { type: "button", className: "cs-btn cs-btn-sm", id: "liveFeedReset", text: opsTx("조건 지우기", "Clear filters"), attrs: { "data-no-float-open": "true" } }))
            : liveNote(liveEmptyText ? liveSay(liveEmptyText) : opsTx("최근 24시간 동안 새 활동이 없습니다.", "No new activity in the last 24 hours.")));
          return;
        }
        const nodes = [];
        let period = "";
        shown.forEach(({ g, text }) => {
          const name = liveTr(livePeriod(g.at, now, (ms) => liveParts(ms).day));
          if (name !== period) {
            period = name;
            nodes.push(domEl("h4", { className: "live-period", text: name }));
          }
          const many = g.items.length > 1;
          const open = many && liveBoard.open.has(g.key);
          const line = domEl(g.tile ? "button" : "a", {
            className: `live-line${isNew.has(g.key) ? " is-new" : ""}`,
            type: g.tile ? "button" : undefined,
            href: g.tile ? undefined : buildPanelItemUrl("incidents", g.number),
            attrs: { "data-live-line": g.key, "data-live-open": many || !g.tile ? null : g.tile.id, "data-fdai-nav-row": "1", "aria-expanded": many ? open : null },
          },
            domEl("time", { text: liveParts(g.at).clock, attrs: { datetime: new Date(g.at).toISOString() } }),
            mkIcon(text.icon, "ops-ico"),
            domEl("span", { className: "live-text" }, domEl("strong", { text: text.title }), domEl("span", { className: "live-meta", text: text.meta.filter(Boolean).join(" · ") })),
            domEl("span", { className: "live-many", text: many ? text.count : "" }),
            domEl("span", { className: "live-tag-cell" }, text.tag ? domEl("span", { className: `live-tag tone-${text.tag[0]}`, text: text.tag[1] }) : null),
            domEl("i", { className: `live-chev${many ? (open ? " is-up" : " is-down") : ""}`, attrs: { "aria-hidden": "true" } }));
          nodes.push(line);
          if (open) nodes.push(domEl("div", { className: "live-sub" }, ...g.items.map((item) => domEl("button", { type: "button", attrs: { "data-live-open": item.tile.id } },
            domEl("time", { text: liveParts(item.at).clock }),
            domEl("span", { text: item.what === "routine" ? liveSay(item.tile.title) : liveSay(item.tile.target || item.tile.title) }),
            item.kind === "change" ? domEl("small", { text: liveSay(item.tile.targetHuman) }) : null))));
        });
        if (lines.length > LIVE_FEED_LIMIT) nodes.push(domEl("button", { type: "button", className: "cs-btn cs-btn-sm live-more", id: "liveFeedMore", text: liveBoard.all ? opsTx("접기", "Show less") : opsTx(`${lines.length - LIVE_FEED_LIMIT}개 더 보기`, `Show ${lines.length - LIVE_FEED_LIMIT} more`), attrs: { "data-no-float-open": "true" } }));
        list.replaceChildren(...nodes);
        if (focused) list.querySelector(`[data-live-line="${CSS.escape(focused)}"]`)?.focus({ preventScroll: true });
      });
    }

    /** Collectors: the ones with a problem by name, the others behind one button. */
    function renderLiveSources() {
      const box = document.getElementById("liveSourceList");
      if (!box || !liveSources) return;
      const list = liveSources.map((source) => {
        const id = String(source.source_id || source.domain || "").toLowerCase().replace(/[\s_]+/g, "-");
        const known = Object.hasOwn(LIVE_SOURCES, id) ? LIVE_SOURCES[id] : null;
        const ko = known ? known[0] : hRes(source.source_id || source.domain || "데이터 수집기");
        const took = Number(source.duration_ms);
        return {
          id, ok: isLiveSourceHealthy(source), at: Date.parse(source.observed_at || source.updated_at) || 0,
          name: opsTx(ko, known ? known[1] : opsEnOf(ko)), icon: known ? `/azure-icons/${known[2]}.svg` : iconForResourceType(source.domain),
          problem: liveTr(liveSourceProblem(source)), agent: source.owner_agent || "Heimdall",
          took: source.duration_ms != null && Number.isFinite(took) ? (took >= 1000 ? opsTx(`${(took / 1000).toFixed(1)}초`, `${(took / 1000).toFixed(1)} s`) : `${Math.round(took)} ms`) : "",
        };
      }).sort((a, b) => Number(a.ok) - Number(b.ok) || b.at - a.at || a.id.localeCompare(b.id));
      const bad = list.filter((s) => !s.ok);
      const good = list.filter((s) => s.ok);
      const { resources } = liveFigures();
      liveOnce("sources", [list.map((s) => [s.id, s.ok, s.problem, liveAgo(s.at)]), liveBoard.allSources, resources, currentSub, liveEmptyText], () => {
        const facts = document.getElementById("liveSourceFacts");
        if (facts) {
          facts.textContent = !list.length ? "" : bad.length
            ? opsTx(`${list.length}개 중 ${bad.length}개 확인 필요`, `${bad.length} of ${list.length} ${bad.length === 1 ? "needs" : "need"} a check`)
            : opsTx(`${list.length}개 모두 정상`, `All ${list.length} work`);
        }
        const watched = document.getElementById("liveWatchedCount");
        if (watched) watched.textContent = typeof resources === "number" ? opsTx(`${liveCount(resources)}개`, liveCount(resources)) : opsTx("확인 안 됨", "Not known");
        const note = document.getElementById("liveSourceScopeNote");
        if (note) note.hidden = currentSub === "all";
        if (!list.length) {
          box.replaceChildren(liveNote(liveEmptyText ? liveSay(liveEmptyText) : opsTx("수집기 점검 기록이 아직 없습니다.", "No collector has reported yet.")));
          return;
        }
        const focused = document.activeElement?.id === "liveSourceMore";
        const row = (s) => domEl("div", { className: "live-source", attrs: {
          "data-src-key": s.id, "data-ut-title": s.name,
          "data-ut-rows": liveTipRows([[opsTx("상태", "Status"), s.ok ? opsTx("정상", "OK") : s.problem], [opsTx("마지막 확인", "Last check"), s.at ? formatEventClockWithDate(s.at) : liveAgo(0)], ...(s.took ? [[opsTx("걸린 시간", "Time taken"), s.took]] : []), [opsTx("담당", "Agent"), s.agent]]),
        } }, mkIcon(s.icon), domEl("span", { className: "live-source-name", text: s.name }), s.ok ? null : domEl("strong", { text: s.problem }), domEl("time", { text: liveAgo(s.at) }));
        box.replaceChildren(
          domEl("div", { className: "live-strip", attrs: { "aria-hidden": "true" } }, ...bad.map(() => domEl("i", { className: "is-bad" })), ...good.map(() => domEl("i"))),
          ...bad.map(row), ...(liveBoard.allSources ? good.map(row) : []),
          good.length ? domEl("button", { type: "button", className: "cs-btn cs-btn-sm live-more", id: "liveSourceMore", attrs: { "aria-expanded": liveBoard.allSources, "data-no-float-open": "true" }, text: liveBoard.allSources ? opsTx("정상 수집기 접기", "Hide working collectors") : opsTx(`정상 수집기 ${good.length}개 보기`, `Show ${good.length} working ${good.length === 1 ? "collector" : "collectors"}`) }) : ""
        );
        if (focused) document.getElementById("liveSourceMore")?.focus({ preventScroll: true });
      });
    }

    /** Opens the detail panel of an item of the feed. */
    function openLiveTile(id) {
      const t = LIVE_TILES.find((x) => x.id === id);
      if (!t) return false;
      const incident = t.id.startsWith("inc:");
      const kind = t.entityKind || (incident ? "incident" : "audit_event");
      clearDeepLinkNotFound("live");
      const detail = opsLiveTileDetail(t, kind);
      const audit = buildSafeAuditLink(t.rawId || t.id, t.target || t.title || t.id);
      const links = t.filter === "hil"
        ? [{ label: opsTx("승인 요청 열기", "Open the approval request"), href: buildPanelItemUrl("hil-queue", t.rawId || t.id) }]
        : kind === "policy_evaluation"
          ? [{ label: opsTx("운영 규칙 열기", "Open the operating rules"), href: buildPanelItemUrl("rules", "") }, audit]
          : incident ? [{ label: opsTx("이 장애 대응하기", "Work on this incident"), href: buildPanelItemUrl("incidents", t.rawId || t.id) }] : [audit];
      const ask = kind === "policy_evaluation"
        ? `${t.title} 결과에서 어떤 기준을 어겼는지와 권장 조치를 쉽게 설명해 줘.`
        : kind === "deleted_resource"
          ? `${t.title} 삭제 감지 이력과 직전 리소스 구성·영향 범위를 쉽게 설명해 줘.`
          : `${t.title} 항목의 현재 상태와 권장 조치를 쉽게 설명해 줘.`;
      const seq = Number.isFinite(t.auditSeq) ? t.auditSeq : null;
      const ids = [
        seq != null ? ["이력 번호", `#${seq}`] : null,
        incident ? ["추적 ID", t.rawTarget] : t.rawTarget && t.rawTarget !== (t.targetHuman || t.target) ? ["리소스 ID", t.rawTarget] : (t.rawId && t.rawId !== t.id ? ["추적 ID", t.rawId] : null),
      ].filter(Boolean);
      const raw = t.raw || {};
      const ref = String((incident ? raw.resource : raw.target || raw.resource_id) || "");
      const placed = /^(?:scope-[0-9a-f]+|\/subscriptions\/[^/]+)(?:\/|$)/i.test(ref);
      const isPlace = /^(?:대상 리소스|영향 대상|Resource|Affected)$/;
      const name = detail.facts.find((f) => f && isPlace.test(f[0]))?.[1];
      const load = liveDetailLoader(t, kind);
      const start = liveFields(incident ? liveIncidentStart(raw) : []);
      const page = (link) => ({ label: link.label.replace(/ →$/, ""), href: link.href });
      window.FdaiParts.drawer.open({
        id: t.id,
        title: detail.title,
        badge: { text: detail.badge || t.status, tone: safeTone(t.tone) },
        meta: [...new Set([t.tier, hCleanParens(t.mode)].filter(Boolean))].map((x) => liveSay(x)).join(" · "),
        summary: detail.summary,
        // The place shows its subscription and its group, so the facts leave them out.
        targets: placed && name ? [{ name: liveSay(name), ref, icon: iconForResourceType(ref) }] : [],
        facts: [...detail.facts.filter((f) => f && !(placed && name && (isPlace.test(f[0]) || f[0] === "구독"))).map(([label, value]) => [liveSay(label), liveSay(value)]), ...(start.facts || [])],
        sections: start.sections || [],
        flow: [],
        // The step of an open incident or a request is on its own page, so that page is the button.
        next: links.length > 1 ? { links: [page(links[0])] } : incident && start.next ? { ...start.next, links: [page(links[0]), ...(start.next.links || [])] } : start.next,
        refs: kind === "observer_source" ? [] : ids.map(([label, value]) => [liveSay(label), value]),
        jump: incident && start.next ? undefined : page(links.at(-1)),
        ask,
        context: {
          source_domain: "operations", source_panel: "live", entity_kind: kind, entity_id: String(t.rawTarget || t.rawId || t.id || ""), audit_seq: seq,
          event_type: String(t.eventType || t.rawAction || ""), actor: String(t.agent || ""), display_title: t.title, observed_at: String(t.eventAt || ""), raw_reason: String(t.rawReason || ""),
        },
        load: load || undefined,
      }, document.activeElement);
      return true;
    }

    document.getElementById("liveBoard")?.addEventListener("click", (ev) => {
      const target = ev.target instanceof Element ? ev.target : null;
      if (!target) return;
      const pick = (selector, name) => target.closest(selector)?.getAttribute(name);
      const range = pick("[data-hm-range]", "data-hm-range");
      const kind = pick("[data-live-filter]", "data-live-filter");
      const open = pick("[data-live-open]", "data-live-open");
      const line = target.closest("[data-live-line][aria-expanded]")?.getAttribute("data-live-line");
      if (range) liveBoard.range = range === "week" ? "week" : "day";
      else if (kind) Object.assign(liveBoard, { kind, all: false });
      else if (open) { openLiveTile(open); return; }
      else if (line) { if (!liveBoard.open.delete(line)) liveBoard.open.add(line); }
      else if (target.closest("#liveFeedMore")) liveBoard.all = !liveBoard.all;
      else if (target.closest("#liveSourceMore")) liveBoard.allSources = !liveBoard.allSources;
      else if (target.closest("#liveFeedReset")) {
        Object.assign(liveBoard, { kind: "all", query: "", all: false });
        const search = document.getElementById("liveTileSearchInput");
        if (search) search.value = "";
        opsUrlSet({ filter: null });
      } else return;
      renderLiveBoard();
    });
    document.getElementById("liveFlowPlot")?.addEventListener("keydown", moveLiveMark);
    document.getElementById("liveTileSearchInput")?.addEventListener("input", opsDebounce(() => {
      liveBoard.query = document.getElementById("liveTileSearchInput")?.value || "";
      liveBoard.all = false;
      renderLiveBoard();
    }, 180));
    window.addEventListener("fdai:locale-change", () => { if (liveHeatmapState.isLive) renderLiveBoard(); });
    window.addEventListener("fdai:timezone-change", () => { if (liveHeatmapState.isLive) renderLiveBoard(); });
    if (typeof ResizeObserver === "function" && document.getElementById("liveFlowPlot")) {
      new ResizeObserver(() => { if (liveHeatmapState.isLive) renderLiveBoard(); }).observe(document.getElementById("liveFlowPlot"));
    }
