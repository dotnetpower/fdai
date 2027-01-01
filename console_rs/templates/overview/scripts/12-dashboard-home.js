// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

      /* ---------------- DASHBOARD: WORK LIST AND BARS UNDER THE SCATTER ---------------- */
      // <ov-dash-home>
      const OV_SEVERITY_ORDER = ["critical", "high", "medium", "low"];

      /** Open incidents, the most severe first and the newest first inside one severity. */
      function ovOpenIncidents(observations) {
        const rank = (item) => {
          const at = OV_SEVERITY_ORDER.indexOf(String(item.raw_severity || "").toLowerCase());
          return at < 0 ? OV_SEVERITY_ORDER.length : at;
        };
        return (Array.isArray(observations) ? observations : [])
          .filter((o) => o && o.observation_class === "incident" && ["open", "in_progress"].includes(String(o.raw_status || "").toLowerCase()))
          .sort((a, b) => rank(a) - rank(b) || Date.parse(b.observed_at) - Date.parse(a.observed_at));
      }

      /** Requests waiting for a person, or null when the queue was not measured. */
      function ovPendingApprovals(sig) {
        if (typeof sig?.hil_pending === "number") return sig.hil_pending;
        return typeof sig?.hil_requested_total === "number" && sig.hil_requested_total > 0
          ? Math.max(0, sig.hil_requested_total - (Number(sig.hil_timeout_total) || 0)) : null;
      }

      /** Alerts of one kind and title become one piece of work, the group with the newest alert first. */
      function ovUrgentAlertGroups(alerts, titleOf) {
        const groups = new Map();
        (Array.isArray(alerts) ? alerts : []).forEach((alert) => {
          const title = titleOf(alert);
          const key = `${alert.category}|${title}`;
          const atMs = Date.parse(alert.detected_at || alert.updated_at) || 0;
          const group = groups.get(key) || { key: `alert:${key}`, title, alerts: [], atMs: 0 };
          group.alerts.push(alert);
          if (atMs >= group.atMs) Object.assign(group, { atMs, at: alert.detected_at || alert.updated_at || "" });
          groups.set(key, group);
        });
        return [...groups.values()].sort((a, b) => b.atMs - a.atMs || b.alerts.length - a.alerts.length);
      }

      /**
       * Requests that still wait for an answer, one entry for each day on which they end. `dayOf`
       * names the day of a time, so "today" is the day of the reader. `days` is null without an end.
       */
      function ovApprovalDays(items, nowMs, dayOf) {
        const days = new Map();
        const today = dayOf(nowMs);
        (Array.isArray(items) ? items : []).forEach((item) => {
          if (String(item.status || "").toLowerCase() !== "pending" || item.expired) return;
          const endMs = Date.parse(item.approval_context?.expires_at || "") || 0;
          if (endMs && endMs <= nowMs) return;
          const name = endMs ? dayOf(endMs) : "";
          const day = days.get(name) || { key: `approval:${name || "open"}`, today: name === today && Boolean(endMs), endMs, times: new Set(), items: [] };
          day.items.push(item);
          day.times.add(Math.floor(endMs / 60000));
          day.endMs = Math.min(day.endMs, endMs);
          days.set(name, day);
        });
        return [...days.values()].map(({ times, ...day }) => ({ ...day, oneTime: times.size === 1 }))
          .sort((a, b) => (a.endMs || Infinity) - (b.endMs || Infinity));
      }

      /** Critical problems of the operating rules, as its screen lists them: rules, reports of Azure, packages. */
      function ovUrgentRules(index, cves, exemptions, words) {
        const found = new Map();
        const free = new Set((exemptions || []).filter((e) => e.status === "active").map((e) => `${e.rule_id}|${String(e.target_node_id || "").toLowerCase()}`));
        const add = (id, unit, title, why, todo, n, raw) => {
          const old = found.get(id);
          found.set(id, { id, unit, title, why, todo, raw, n: Math.max(n, old?.n || 0) });
        };
        (index?.rules || []).forEach((rule) => {
          if (rule.severity !== "critical" || !rule.violated || rule.on === false) return;
          const hits = rule.exemption_allowed ? index.hits?.[rule.id] || [] : [];
          const n = rule.violated - hits.filter((h) => free.has(`${rule.id}|${String(h.id).toLowerCase()}`)).length;
          const [, unit, title, why, todo] = words.PROBLEM[rule.id] || [];
          if (n > 0) add(rule.id, unit || "res", title, why, todo, n, [rule.title_ko || rule.title_en || rule.id, rule.title_en || rule.id]);
        });
        (index?.findings || []).forEach((finding) => {
          if (finding.severity !== "critical") return;
          const known = words.REPORTED.find(([pattern]) => pattern.test(finding.title));
          const id = known ? known[1] : finding.id;
          const [, unit, title, why, todo] = words.PROBLEM[id] || known?.slice(1) || [];
          add(id, unit || "res", title, why, todo, Number(finding.count) || 1, [finding.title, finding.title]);
        });
        const places = new Map();
        (cves || []).forEach((cve) => {
          if (cve.severity !== "critical") return;
          const [where, ...rest] = String(cve.primary_product_name || "").split(" · ");
          const name = (rest.join(" · ") || where).split(/==|@/)[0];
          places.set(where, (places.get(where) || new Set()).add(name));
        });
        places.forEach((names, where) => {
          const top = [...names].slice(0, 2).join(", ");
          add(`pkg:${where}`, "pkg",
            where === "container-image" ? ["컨테이너 이미지의 취약한 패키지", "Vulnerable packages in container images"] : where === "running-service" ? ["실행 중인 서비스의 취약한 패키지", "Vulnerable packages in running services"] : [`${where} 저장소의 취약한 패키지`, `Vulnerable packages in the ${where} repository`],
            [`${top}부터 업데이트하세요`, `Update ${top} first`], null, names.size);
        });
        return [...found.values()];
      }

      /** The resources of one urgent rule, without the exempted ones. The list can be shorter than the count. */
      function ovRuleHits(index, rule, exemptions) {
        const free = new Set((exemptions || []).filter((e) => e.status === "active" && e.rule_id === rule.id).map((e) => String(e.target_node_id || "").toLowerCase()));
        return (index?.hits?.[rule.id] || []).filter((h) => h?.id && !free.has(String(h.id).toLowerCase()));
      }

      const OV_WORK_FIRST = { watch: 4, incident: 3, approval: 2, alert: 2, rule: 1, recommend: 2 };
      const OV_WORK_PAGE = 8;

      /**
       * The rows to draw. The short view keeps a place for every kind, so one noisy kind cannot fill
       * it, and leaves out what can wait: requests that end on a later day and the clean-up.
       */
      function ovWorkShown(work, tab, open) {
        const all = tab === "all" ? work : work.filter((w) => w.kind === tab);
        if (open) return all;
        if (tab !== "all") return all.slice(0, OV_WORK_PAGE);
        const seen = {};
        const first = all.filter((w) => !w.later && (seen[w.kind] = (seen[w.kind] || 0) + 1) <= (OV_WORK_FIRST[w.kind] || 0));
        // Without anything that is due, what can wait is all there is to show.
        return first.length ? first : all.slice(0, OV_WORK_PAGE);
      }

      /**
       * Recommended changes, one group for each kind of change, the most severe first. A group whose
       * rules are all in the list already (`listed`) is left out, because it is the same work.
       */
      function ovRecommendGroups(actions, listed) {
        const order = ["critical", "high", "medium", "low"];
        const rank = (severity) => (order.indexOf(severity) + 1 || 5);
        const groups = new Map();
        (Array.isArray(actions) ? actions : []).forEach((a) => {
          const group = groups.get(a.action_type) || { key: `recommend:${a.action_type}`, type: a.action_type, severity: a.severity, rules: new Map(), n: 0 };
          if (rank(a.severity) < rank(group.severity)) group.severity = a.severity;
          group.rules.set(a.rule_id, [...(group.rules.get(a.rule_id) || []), a]);
          group.n += 1;
          groups.set(a.action_type, group);
        });
        return [...groups.values()]
          .filter((g) => ![...g.rules.keys()].every((id) => listed.has(id)))
          .sort((a, b) => rank(a.severity) - rank(b.severity) || b.n - a.n);
      }

      /** The checks of mandatory monitoring by state. `stateOf` is the rule that the rules screen uses. */
      function ovWatchSummary(controls, live, stateOf) {
        const now = new Map((live.controls || []).map((c) => [c.control_id, c]));
        const list = controls.map((c) => ({ ...c, state: stateOf(now.get(c.id)), violated: now.get(c.id)?.evaluation_status === "violated" }));
        const of = (state) => list.filter((c) => c.state === state), watchOf = (c) => now.get(c.id)?.watch;
        // A check that sees nothing can still have an old alert. Both are said.
        const off = list.filter((c) => watchOf(c) === "gap");
        return {
          total: list.length,
          n: Object.fromEntries(["ok", "hit", "check", ""].map((state) => [state || "unknown", of(state).length]).concat([["off", off.length]])),
          detecting: list.filter((c) => ["on", "tune", "part"].includes(watchOf(c))).length,
          // A check with an open alert is counted there, also while it waits for its first check.
          checking: list.filter((c) => watchOf(c) === "check").length,
          hits: of("hit"),
          off,
          causes: live.console_summary?.causes || [],
          partSeen: (live.console_summary?.notes || []).some((note) => note.code === "activity_log_direct_read_scoped"),
        };
      }

      const OV_STRIP_SERIES = [
        { key: "auto", label: "자동 처리", color: "--sig-auto" },
        { key: "sre", label: "이상 징후", color: "--sig-sre" },
        { key: "sec", label: "보안 취약점", color: "--sig-sec" },
        { key: "human", label: "사람 알림", color: "--sig-human" },
        { key: "other", label: "기타 기록", color: "--cs-hairline-strong" },
      ];

      /**
       * Buckets of the visible time range. Records without a chart series count as "other", so the
       * bars add up to the number of records. `hidden` holds the series switched off in the legend.
       */
      function ovStripBuckets(buckets, startMs, endMs, hidden) {
        return (Array.isArray(buckets) ? buckets : []).map((b) => {
          const from = Date.parse(b.bucket_at);
          const known = ["auto", "sre", "sec", "human"].reduce((sum, key) => sum + (Number(b[key]) || 0), 0);
          const parts = OV_STRIP_SERIES
            .map(({ key }) => ({ key, count: hidden.has(key) ? 0 : key === "other" ? Math.max(0, (Number(b.total) || 0) - known) : Number(b[key]) || 0 }))
            .filter((p) => p.count > 0);
          return {
            label: String(b.label || ""),
            startMs: Math.max(startMs, from),
            endMs: Math.min(endMs, from + Number(b.bucket_seconds) * 1000),
            parts,
            total: parts.reduce((sum, p) => sum + p.count, 0),
          };
        }).filter((row) => row.endMs > row.startMs);
      }

      /** Time of the oldest drawn audit record when the server sent its 2,000-record limit, else 0. */
      function ovScatterCutMs(points) {
        const audit = (Array.isArray(points) ? points : []).filter((p) => p && p.source_table === "audit_log");
        return audit.length >= 2000 ? audit.reduce((min, p) => Math.min(min, Number(p.recorded_epoch_ms) || min), Infinity) : 0;
      }
      // </ov-dash-home>

      const OV_WORK_KINDS = [["all", "전체", "All"], ["watch", "필수 관제", "Monitoring"], ["incident", "장애", "Incidents"], ["approval", "승인", "Approvals"], ["alert", "긴급 알림", "Critical alerts"], ["rule", "긴급 규칙 위반", "Critical rule violations"], ["recommend", "권장 조치", "Recommended actions"]];
      const OV_WORK_WORD = { watch: ["필수 관제", "Monitoring"], incident: ["장애", "Incident"], approval: ["승인", "Approval"], alert: ["알림", "Alert"], rule: ["규칙", "Rule"], recommend: ["권장 조치", "Recommended"], clean: ["알림", "Alert"] };
      const OV_ACTION_WORD = {
        "remediate.enable-encryption": ["암호화 켜기", "Turn on encryption"],
        "remediate.enable-zone-redundancy": ["가용성 영역 이중화 켜기", "Turn on zone redundancy"],
        "ops.deallocate-vm": ["가상 머신 중지", "Deallocate a virtual machine"],
        "ops.delete-network-rule": ["네트워크 규칙 삭제", "Delete a network rule"],
        "ops.deploy-waf-gateway": ["WAF가 있는 Application Gateway 배포", "Deploy an application gateway with a firewall"],
        "ops.failover-primary": ["예비 서버로 전환", "Fail over to the standby"],
        "ops.restart-service": ["서비스 재시작", "Restart a service"],
        "ops.rollback-container-app": ["이전 리비전으로 되돌리기", "Return to an earlier revision"],
        "ops.scale-in": ["처리 용량 줄이기", "Scale in"],
        "ops.start-vm": ["가상 머신 시작", "Start a virtual machine"],
        "ops.upsert-network-rule": ["네트워크 규칙 추가 또는 변경", "Add or change a network rule"],
        "remediate.add-waf-rule": ["WAF에 취약점 차단 규칙 추가", "Add firewall rules against a vulnerability"],
        "remediate.remove-orphan-resource": ["쓰지 않는 리소스 삭제", "Delete an unused resource"],
        "remediate.set-tls-policy": ["HTTPS와 TLS 보안 연결만 허용", "Allow only secure HTTPS and TLS connections"],
        "remediate.restrict-network-access": ["네트워크 접근 제한", "Restrict network access"],
        "remediate.right-size-role": ["과도한 역할 권한 줄이기", "Reduce excessive role permissions"],
        "remediate.enable-backup-protection": ["백업 보호 켜기", "Turn on backup protection"],
        "remediate.enable-diagnostic-settings": ["진단 로그 켜기", "Turn on diagnostic logs"],
        "remediate.disable-public-access": ["공개 접근 끄기", "Turn off public access"],
        "remediate.tag-add": ["태그 추가", "Add a tag"],
        "remediate.enable-purge-protection": ["영구 삭제 방지 켜기", "Turn on purge protection"],
        "remediate.assign-identity": ["관리 ID 부여", "Assign a managed identity"],
        "remediate.enable-tde": ["데이터베이스 암호화 켜기", "Turn on database encryption"],
        "remediate.enable-rbac": ["역할 기반 접근 켜기", "Turn on role-based access"],
        "remediate.right-size": ["사용량에 맞게 크기 조정", "Resize to fit the load"],
        "ops.scale-out": ["처리 용량 늘리기", "Scale out"],
      };
      const OV_WORK_FRESH_MS = 30000;
      // null: not read yet. false: the read failed, which the list says instead of leaving it out unseen.
      const ovWork = { sub: "", at: 0, run: 0, watch: null, alerts: null, watchAlerts: [], approvals: null, rules: null, recommended: null, deleted: null, more: false, tab: "all", open: false, rows: new Map() };
      const ovTx = (ko, en) => window.FdaiParts.tx(ko, en);
      const ovSay = (pair) => (Array.isArray(pair) ? ovTx(pair[0], pair[1]) : String(pair || ""));
      const ovAmount = (n, one, many) => ovTx(`${n.toLocaleString()}건`, `${n.toLocaleString()} ${n === 1 ? one : many || `${one}s`}`);
      const ovZone = () => ({ timeZone: document.documentElement.dataset.fdaiTz || undefined });
      const ovDayOf = (ms) => new Date(ms).toLocaleDateString("en-CA", ovZone());

      function ovAlertTitle(alert) {
        const reading = opsReadAlert(alert);
        if (reading.title) return ovSay(reading.title);
        return String(alert.title || alert.observation || alert.alert_id).replace(/^\[shadow\]\s*/i, "");
      }
      /** The target of an alert. An account that has no name yet is not told by its number in a list. */
      const ovAlertPlace = (alert) => {
        const target = ovSay(opsReadAlert(alert).target);
        return /^[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$/i.test(target) ? ovTx("이름을 확인하지 못한 계정", "accounts without a known name") : target;
      };
      const ovWorkActionName = (item) => ovSay(OV_ACTION_WORD[item.action_type] || [item.action_type, item.action_type]);
      const ovLeaf = (ref) => String(ref || "").split("/").filter(Boolean).pop() || ovTx("대상 기록 없음", "No target recorded");
      const ovActionTarget = (a) => a.resource_name || ovLeaf(a.resource_ref);
      /** What a rule found and how to fix it, in the words of the rules screen. */
      function ovRuleProblem(id) {
        const known = PROBLEM[id] || (/tag/i.test(id) ? PROBLEM.tags : null);
        return known ? { title: ovSay(known[2]), why: ovSay(known[3]), todo: ovSay(known[4]) } : null;
      }
      const ovWatchTitle = (check) => ovTx(check.title_ko, check.title_en) || check.id;
      const ovNames = (names, kinds) => {
        const all = [...new Set(names.filter(Boolean))];
        const rest = all.length - 2;
        return all.slice(0, 2).join(", ") + (rest > 0 ? ovTx(kinds ? ` 외 ${rest}가지` : ` 외 ${rest}곳`, ` and ${rest} more`) : "");
      };

      /** The other lists behind the work list. Each one can fail alone. */
      async function readDashboardWork() {
        const run = (ovWork.run += 1);
        const sub = resState.sub || "all";
        Object.assign(ovWork, { sub, at: Date.now() });
        const read = async (path) => {
          const answer = await window.FdaiParts.fetchJson(path);
          const data = answer.data || answer;
          if (data.measurement_status === "not-measured") throw new Error("not_measured");
          return data;
        };
        const readWatch = async () => {
          const [list, live] = await Promise.all([
            read("/api/v1/governance/mandatory-controls"), read("/api/v1/operations/mandatory-monitoring-readiness"),
          ]);
          // Without an answer of the collector the states are not known.
          if (!live.console_summary || (live.live_observer_connected === false && !live.first_check_running)) throw new Error("not_connected");
          return ovWatchSummary(list.controls, live, watchStateOf);
        };
        const scope = sub === "all" ? "" : `?subscription=${encodeURIComponent(sub)}`;
        const rulesOff = ovPanelOff("rules");
        const [alerts, approvals, index, cves, exempt, recommended, watch] = await Promise.allSettled([
          ovPanelOff("alert-quality") ? { alerts: [] } : read("/api/v1/operations/alerts/urgent"),
          ovPanelOff("hil-queue") ? { items: [] } : read("/api/v1/operations/hil-queue"),
          rulesOff ? {} : read(`/api/v1/governance/rules/index${scope}`),
          rulesOff ? { cves: [] } : read("/api/v1/governance/security/cves?runtime_only=1&severity=critical&limit=300"),
          rulesOff ? {} : read("/api/v1/governance/exemptions"),
          read("/api/v1/operations/recommended-actions"),
          readWatch(),
        ]);
        if (run !== ovWork.run) return;
        const ok = (result) => result.status === "fulfilled";
        Object.assign(ovWork, {
          alerts: ok(alerts) ? alerts.value.alerts || [] : false,
          watchAlerts: ok(alerts) ? alerts.value.watch_alerts || [] : [],
          deleted: ok(alerts) ? alerts.value.deleted || null : null,
          more: ok(alerts) && Boolean(alerts.value.more),
          approvals: ok(approvals) ? approvals.value.items || [] : false,
          watch: ok(watch) ? watch.value : false,
          recommended: ok(recommended) ? recommended.value.actions || [] : false,
          rules: ok(index) && ok(cves) ? ovUrgentRules(index.value, cves.value.cves, ok(exempt) ? exempt.value.exemptions : [], { PROBLEM, REPORTED }) : false,
          ruleIndex: ok(index) ? index.value : null,
          ruleExemptions: ok(exempt) ? exempt.value.exemptions || [] : [],
        });
        if (liveDashData) renderDashboardTodo(liveDashData);
      }

      /** Everything that needs a person now, the most urgent first. */
      function ovWorkList(data) {
        const sub = resState.sub || "all";
        const chosen = (data.subscriptions || []).find((s) => s.id === sub || s.scope_id === sub);
        const inScope = (ref) => sub === "all" || [chosen?.id, chosen?.scope_id, sub].some((id) => id && String(ref || "").toLowerCase().includes(String(id).toLowerCase()));
        const incidents = ovOpenIncidents(data.recent_observations).map((o) => {
          const severity = String(o.raw_severity || "").toLowerCase();
          return {
            kind: "incident", key: `incident:${o.id || o.incident_number || o.deep_link_item}`, rank: severity === "critical" ? 0 : 2, incident: o,
            tone: severity === "critical" ? "critical" : "high",
            badge: OV_SEVERITY_WORD[severity] || "장애",
            title: ovFindingProblemKo(o) || "내용이 기록되지 않은 장애",
            place: [ovFindingTargetKo(o), o.incident_number].filter(Boolean).join(" · "),
            at: o.observed_at,
          };
        });
        const counted = data.signals?.active_incidents;
        if (!incidents.length && counted > 0) {
          incidents.push({ kind: "incident", key: "incident:more", rank: 0, tone: "high", badge: ovTx("확인", "Check"), title: ovTx(`열린 장애 ${counted.toLocaleString()}건`, `${counted.toLocaleString()} open incidents`), href: "/operations/incidents" });
        }
        const approvals = ovApprovalDays((ovWork.approvals || []).filter((i) => inScope(i.target_resource_ref)), Date.now(), ovDayOf).map((day) => {
          const n = day.items.length;
          const kinds = new Map();
          day.items.forEach((i) => kinds.set(ovWorkActionName(i), [...(kinds.get(ovWorkActionName(i)) || []), i]));
          const parts = [...kinds].sort((a, b) => b[1].length - a[1].length);
          const tomorrow = ovDayOf(day.endMs) === ovDayOf(Date.now() + 86400000);
          const date = new Date(day.endMs);
          const when = day.today ? ["오늘", "today"] : tomorrow ? ["내일", "tomorrow"]
            : [date.toLocaleDateString("ko-KR", { month: "long", day: "numeric", ...ovZone() }), `on ${date.toLocaleDateString("en-US", { month: "short", day: "numeric", ...ovZone() })}`];
          const clock = date.toLocaleTimeString("en-GB", { hour: "2-digit", minute: "2-digit", ...ovZone() });
          return {
            kind: "approval", key: day.key, rank: day.today ? 1 : 6, later: !day.today, day, parts,
            tone: "approval", badge: ovTx("승인", "Approval"), word: day.endMs ? ovTx(`${when[0]} 마감`, `Due ${when[1]}`) : ovTx("기한 없음", "No end"),
            title: day.endMs ? ovTx(`${when[0]} 끝나는 승인 요청 · ${n.toLocaleString()}건`, `${ovAmount(n, "approval request")} ending ${when[1]}`) : ovTx(`승인을 기다리는 요청 · ${n.toLocaleString()}건`, `${ovAmount(n, "approval request")} waiting`),
            place: parts.map(([name, list]) => ovTx(`${name} ${list.length}건`, `${name}: ${list.length}`)).join(", "),
            due: !day.endMs ? "" : day.oneTime ? ovTx(`${when[0]} ${clock}까지`, `by ${clock} ${when[1]}`) : ovTx(`${when[0]} ${clock}부터 마감`, `from ${clock} ${when[1]}`),
          };
        });
        const urgent = (ovWork.alerts || []).filter((a) => inScope(a.resource));
        const { hits = [], off = [], partSeen = false } = ovWork.watch || {};
        const watched = urgent.concat(ovWork.watchAlerts.filter((a) => inScope(a.resource)));
        const alertsOf = (check) => watched.filter((a) => (a.controls || [a.category]).includes(check.id));
        // A check that is here only for its alerts has no row when all of them are in another subscription.
        // The newest alert comes first, so what happens now is not below what waits for days.
        const newest = (check) => alertsOf(check).map((a) => a.detected_at || "").sort().pop() || "";
        const watch = hits.filter((check) => check.violated || alertsOf(check).length)
          .sort((a, b) => (a.priority === "medium") - (b.priority === "medium") || newest(b).localeCompare(newest(a))).map((check, i) => {
          const own = alertsOf(check);
          return {
            // More than three would hide the other work. The tab shows them all.
            kind: "watch", key: `watch:${check.id}`, rank: -2, later: i > 2, check, alerts: own,
            tone: check.violated || own.some((a) => urgent.includes(a)) ? "critical" : "high", badge: ovTx("발견", "Found"), title: ovWatchTitle(check),
            place: own.length ? `${ovTx(`확인하지 않은 알림 ${own.length.toLocaleString()}건`, ovAmount(own.length, "unchecked alert"))}${ovGoneNote(own)} · ${ovNames(own.map(ovAlertPlace))}` : ovSay(WATCH_WHY.hit),
            at: own.map((a) => a.detected_at).filter(Boolean).sort().pop(),
          };
        });
        if (off.length) {
          watch.push({
            kind: "watch", key: "watch:off", rank: -1, off, tone: "high", badge: ovTx("못 봄", "Unseen"),
            title: ovTx(`지금 탐지하지 못하는 관제 · ${off.length.toLocaleString()}가지`, `Checks that detect nothing now · ${off.length.toLocaleString()}`),
            place: ovNames(off.map(ovWatchTitle), true),
          });
        }
        if (partSeen) {
          watch.push({
            kind: "watch", key: "watch:part", rank: 9, later: true, part: true, tone: "low", badge: ovTx("일부만", "Partly"),
            title: ovTx("구독 전체의 작업은 아직 보지 못합니다", "Operations on the whole subscription are not seen yet"),
            place: ovTx("구독 활동 로그를 연결하면 보입니다. 추가 요금은 없습니다.", "Connect the activity log to see them. There is no extra cost."),
          });
        }
        // The alerts of a check that found something are in its row, so they are not listed twice.
        const found = new Set(hits.map((check) => check.id));
        const alerts = ovUrgentAlertGroups(urgent.filter((a) => !(a.controls || []).concat(a.category).some((id) => found.has(id))), ovAlertTitle).map((group) => ({
          kind: "alert", key: group.key, rank: 3, group, tone: "critical", badge: ovTx("긴급", "Critical"),
          title: group.alerts.length > 1 ? ovTx(`${group.title} · ${group.alerts.length.toLocaleString()}건`, `${group.title} · ${group.alerts.length.toLocaleString()}`) : group.title,
          place: ovNames(group.alerts.map(ovAlertPlace)) + ovGoneNote(group.alerts),
          at: group.at,
        }));
        const rules = (ovWork.rules || []).map((rule) => {
          const [ko, one, many] = rule.id.startsWith("pkg:") ? ["긴급 취약점이 있는 패키지", "package with a critical vulnerability", "packages with critical vulnerabilities"] : UNIT[rule.unit] || UNIT.res;
          return {
            kind: "rule", key: `rule:${rule.id}`, rank: 4, rule, tone: "critical", badge: ovTx("긴급", "Critical"),
            title: ovSay(rule.title || rule.raw),
            place: [ovSay(rule.why), ovTx(`${ko} ${rule.n.toLocaleString()}개`, `${rule.n.toLocaleString()} ${rule.n === 1 ? one : many || `${one}s`}`)].filter(Boolean).join(" · "),
          };
        });
        const listed = new Set((ovWork.rules || []).map((rule) => rule.id));
        const recommended = ovRecommendGroups((ovWork.recommended || []).filter((a) => inScope(a.resource_ref)), listed).map((group) => {
          const urgent = ["critical", "high"].includes(group.severity);
          return {
            kind: "recommend", key: group.key, rank: urgent ? 5 : 7, later: !urgent, group,
            tone: "recommend", badge: ovTx("권장", "Advice"),
            title: ovTx(`${ovWorkActionName({ action_type: group.type })} · ${group.n.toLocaleString()}곳`, `${ovWorkActionName({ action_type: group.type })} · ${group.n.toLocaleString()}`),
            place: ovNames([...group.rules.values()].flat().map(ovActionTarget)),
          };
        });
        const gone = sub === "all" && ovWork.deleted ? ovWork.deleted.closable + ovWork.deleted.security : 0;
        const clean = gone ? [{
          kind: "clean", key: "clean", rank: 9, later: true, tone: "clean", badge: ovTx("정리", "Clean up"),
          title: ovTx(`삭제된 리소스의 알림 · ${gone.toLocaleString()}건`, `Alerts of deleted resources · ${gone.toLocaleString()}`),
          place: ovTx(`한 번에 정리할 수 있는 알림 ${ovWork.deleted.closable.toLocaleString()}건, 따로 확인할 보안 알림 ${ovWork.deleted.security.toLocaleString()}건`, `${ovWork.deleted.closable.toLocaleString()} can be closed at once, ${ovWork.deleted.security.toLocaleString()} security alerts need a check`),
          href: "/operations/alert-quality?open=deleted",
        }] : [];
        return [...watch, ...incidents, ...approvals, ...alerts, ...rules, ...recommended, ...clean].sort((a, b) => a.rank - b.rank);
      }

      const ovAlertRow = (a) => ({
        name: ovAlertPlace(a) || ovTx("대상 기록 없음", "No target recorded"),
        ref: a.resource,
        sub: a.detected_at ? window.fdaiTime.short(a.detected_at) : "",
        href: `/operations/alert-quality?item=${encodeURIComponent(a.alert_id)}`,
      });

      /** Says how many alerts are about a resource that was deleted since. They still need a check. */
      function ovGoneNote(alerts) {
        const n = alerts.filter((a) => a.target_deleted).length;
        return n ? ovTx(` (대상이 삭제됨 ${n.toLocaleString()}건)`, ` (${n.toLocaleString()} with a deleted target)`) : "";
      }

      /** The alerts to check, those of deleted resources apart, each part with one button for all of it. */
      function ovAlertSections(alerts, title, limit = Infinity) {
        const part = (list, name, text) => {
          if (!list.length) return [];
          const rows = list.slice(0, limit).map(ovAlertRow);
          const rest = list.length - rows.length;
          if (rest > 0) rows.push({ name: ovTx(`나머지 ${rest.toLocaleString()}건은 알림 화면에서 보기`, `See the other ${rest.toLocaleString()} on the alert screen`), href: "/operations/alert-quality" });
          return [ovAckSection(list), { title: name, count: ovAmount(list.length, "alert"), text, list: rows }];
        };
        return [
          ...part(alerts.filter((a) => !a.target_deleted), title),
          ...part(alerts.filter((a) => a.target_deleted), ovTx("대상이 삭제됨", "Target deleted"),
            ovTx("리소스는 지워졌지만 그 전에 한 일은 아직 확인하지 않았습니다. 계획한 삭제였다면 한 번에 확인 처리하세요.", "The resource is gone, but nobody has checked what was done before. If the deletion was planned, acknowledge them at once.")),
        ];
      }

      function ovAckSection(alerts) {
        const n = alerts.length;
        const ack = createEl("button", "cs-btn cs-btn-accent", ovTx(`${n.toLocaleString()}건 확인 처리`, `Acknowledge ${n.toLocaleString()}`));
        ack.type = "button";
        ack.setAttribute("data-ov-ack", String(n));
        ack.addEventListener("click", () => sendOpsAlerts(AQ_ACK, alerts.map((a) => a.alert_id), ack, readDashboardWork));
        return {
          title: ovTx("확인했다면", "When you have checked"),
          text: ovTx("이미 알고 있는 일이면 한 번에 확인 처리하세요. 누가 언제 확인했는지 알림마다 기록됩니다.", "If you know about this, acknowledge it at once. Who did it and when is recorded for each alert."),
          node: ack,
        };
      }

      function openAlertWork(work, trigger) {
        const { group } = work;
        const n = group.alerts.length;
        const next = opsReadAlert(group.alerts[0]).next;
        const health = n === 1 ? opsHealthAffected(group.alerts[0], ovWhenKo) : null;
        return window.FdaiParts.drawer.open({
          title: group.title,
          badge: { text: ovTx("긴급", "Critical"), tone: "critical" },
          meta: ovAmount(n, "alert"),
          summary: n > 1
            ? ovTx(`같은 종류의 알림 ${n.toLocaleString()}건을 묶었습니다. 하나의 원인이 여러 번 알려졌을 수 있습니다.`, `These are ${n.toLocaleString()} alerts of one kind. One cause may have been reported many times.`)
            : ovSay(opsReadAlert(group.alerts[0]).summary),
          targets: health?.targets,
          sections: [...(health?.sections || []), ...ovAlertSections(group.alerts, ovTx("알림", "Alerts"))],
          next: { steps: [ovSay(next)].filter(Boolean), links: [{ label: ovTx("알림 화면 열기", "Open the alert screen"), href: "/operations/alert-quality" }] },
          context: { source_domain: "overview", source_panel: "dashboard", entity_kind: "metric", observed_at: group.at, raw_reason: group.alerts[0].category },
        }, trigger);
      }

      function openApprovalWork(work, trigger) {
        const n = work.day.items.length;
        return window.FdaiParts.drawer.open({
          title: work.title,
          badge: { text: work.word, tone: "human" },
          meta: work.due,
          summary: work.day.endMs ? ovTx("시간 안에 답하지 않은 요청은 자동으로 거절됩니다.", "A request without an answer in time is rejected automatically.") : ovTx("사람의 결정을 기다리고 있습니다.", "These wait for the decision of a person."),
          sections: work.parts.map(([name, items]) => ({
            title: name,
            count: ovAmount(items.length, "request"),
            list: items.map((i) => ({ name: ovLeaf(i.target_resource_ref), ref: i.target_resource_ref, href: `/operations/hil-queue?item=${encodeURIComponent(i.approval_id)}` })),
          })),
          next: { steps: [ovTx("대상을 열어 바뀌는 내용과 되돌리는 방법을 본 뒤 승인하거나 거절하세요.", "Open a target, read what changes and how to undo it, then approve or reject.")], links: [{ label: ovTx("승인 요청 화면 열기", "Open the approval screen"), href: "/operations/hil-queue" }] },
          context: { source_domain: "overview", source_panel: "dashboard", entity_kind: "metric", raw_reason: `pending_approvals:${n}` },
        }, trigger);
      }

      function openRuleWork(work, trigger) {
        const { rule } = work;
        const hits = ovRuleHits(ovWork.ruleIndex, rule, ovWork.ruleExemptions);
        const list = hits.slice(0, OV_RECOMMEND_ROWS).map((h) => ({ name: window.fdaiSubscriptionName?.(h.group ? "" : h.id) || h.name, ref: h.id }));
        const rest = rule.n - list.length;
        if (list.length && rest > 0) list.push({ name: ovTx(`나머지 ${rest.toLocaleString()}곳은 규칙 화면에서 보기`, `See the other ${rest.toLocaleString()} on the rules screen`), href: `/governance/rules?tab=todo&item=${encodeURIComponent(rule.id)}` });
        return window.FdaiParts.drawer.open({
          title: work.title,
          badge: { text: ovTx("긴급", "Critical"), tone: "critical" },
          meta: ovTx("규칙 위반", "Rule violation"),
          summary: work.place,
          sections: list.length ? [{ title: ovTx("문제가 있는 곳", "Where it is"), list }] : [],
          ...(hits.length ? { where: hits.map((h) => h.id) } : {}),
          next: {
            steps: [ovSay(rule.todo)].filter(Boolean),
            links: [{ label: ovTx("대상과 해결 방법 보기", "See the targets and how to fix it"), href: `/governance/rules?tab=todo&item=${encodeURIComponent(rule.id)}` }],
          },
          refs: [[ovTx("규칙 ID", "Rule ID"), rule.id]],
          context: { source_domain: "overview", source_panel: "dashboard", entity_kind: "metric", raw_reason: rule.id },
        }, trigger);
      }

      const OV_WATCH_ROWS = 5;

      function openWatchWork(work, trigger) {
        const link = (id) => `/governance/rules?tab=watch&item=${encodeURIComponent(id)}`;
        const all = { label: ovTx("필수 관제 화면 열기", "Open mandatory monitoring"), href: "/governance/rules?tab=watch" };
        const context = { source_domain: "overview", source_panel: "dashboard", entity_kind: "metric", observed_at: work.at, raw_reason: work.key };
        const why = (cause) => [ovTx(cause.summary_ko, cause.summary_en), ovTx(cause.remediation_ko, cause.remediation_en)].filter(Boolean).join(" ").replace(/`/g, "");
        const { causes } = ovWork.watch || { causes: [] };
        if (work.part) {
          return window.FdaiParts.drawer.open({
            title: work.title,
            badge: { text: work.badge, tone: "sre" },
            meta: ovTx("필수 관제", "Mandatory monitoring"),
            summary: ovTx("지금은 고른 리소스 그룹의 작업만 봅니다. 활동 로그를 연결하면 구독 전체에 준 역할과 정책 변경까지 봅니다. 추가 요금은 없습니다.", "Only the operations of the chosen resource groups are seen now. Connect the activity log to also see role grants and policy changes on the whole subscription. There is no extra cost."),
            sections: [],
            next: { steps: [], links: [{ label: ovTx("활동 로그 연결하기", "Connect the activity log"), href: link("setup:activity") }, all] },
            context,
          }, trigger);
        }
        if (work.off) {
          const names = new Map(work.off.map((check) => [check.id, ovWatchTitle(check)]));
          const blocked = causes.map((cause) => [cause, (cause.gaps || []).filter((id) => names.has(id))]).filter(([, ids]) => ids.length);
          const told = new Set(blocked.flatMap(([, ids]) => ids));
          const list = (ids) => ids.map((id) => ({ name: names.get(id), href: link(id) }));
          const rest = [...names.keys()].filter((id) => !told.has(id));
          return window.FdaiParts.drawer.open({
            title: work.title,
            badge: { text: work.badge, tone: "sre" },
            meta: ovTx("필수 관제", "Mandatory monitoring"),
            summary: ovTx("문제가 없는 것이 아니라 지켜보지 못하는 상태입니다. 이 동안 생긴 일은 알 수 없습니다.", "This does not mean that all is well. Nobody sees what happens in the meantime."),
            sections: [
              ...blocked.map(([cause, ids]) => ({ title: ovTx(cause.title_ko, cause.title_en), count: ovTx(`${ids.length}가지`, String(ids.length)), text: why(cause), list: list(ids) })),
              ...(rest.length ? [{ title: ovTx("이유를 확인할 관제", "Checks without a known reason"), count: ovTx(`${rest.length}가지`, String(rest.length)), list: list(rest) }] : []),
            ],
            next: { steps: [], links: [{ label: ovTx("부족한 설정 켜기", "Turn on what is missing"), href: "/operations/detection-readiness" }, all] },
            context,
          }, trigger);
        }
        const { check, alerts } = work;
        const sections = [
          { title: ovTx("알리는 경우", "It alerts when"), text: ovTx(check.criteria_ko, check.criteria_en) },
          ...causes.filter((cause) => cause.controls.includes(check.id)).map((cause) => ({ title: ovTx(cause.title_ko, cause.title_en), text: why(cause) })),
        ];
        sections.push(...ovAlertSections(alerts, ovTx("확인하지 않은 알림", "Unchecked alerts"), OV_WATCH_ROWS));
        return window.FdaiParts.drawer.open({
          title: work.title,
          badge: { text: work.badge, tone: work.tone === "high" ? "sre" : "critical" },
          meta: ovTx("필수 관제", "Mandatory monitoring"),
          summary: ovSay(WATCH_WHY.hit),
          sections,
          // The list is cut, the count per subscription is not.
          ...(alerts.length ? { where: alerts.map((a) => a.resource) } : {}),
          next: { steps: alerts.length ? [ovSay(opsReadAlert(alerts[0]).next)].filter(Boolean) : [], links: [{ label: ovTx("이 관제 자세히 보기", "See this check"), href: link(check.id) }, all] },
          refs: [[ovTx("관제 ID", "Check ID"), check.id]],
          context,
        }, trigger);
      }

      const OV_RECOMMEND_ROWS = 5;

      function openRecommendWork(work, trigger) {
        const { group } = work;
        const name = ovWorkActionName({ action_type: group.type });
        const link = (id) => `/governance/rules?item=${encodeURIComponent(id)}`;
        return window.FdaiParts.drawer.open({
          title: work.title,
          badge: { text: ovTx("권장", "Advice"), tone: "human" },
          meta: ovTx("권장 조치", "Recommended action"),
          summary: ovTx("에이전트가 찾은 문제와 고치는 방법입니다. FDAI가 직접 바꾸지는 않습니다.", "These are problems the agents found and how to fix them. FDAI does not change anything itself."),
          where: [...group.rules.values()].flat().map((a) => a.resource_ref),
          sections: [...group.rules].map(([id, targets]) => {
            const problem = ovRuleProblem(id);
            const rest = targets.length - OV_RECOMMEND_ROWS;
            const list = targets.slice(0, OV_RECOMMEND_ROWS).map((a) => ({ name: ovActionTarget(a), ref: a.resource_ref, href: link(id) }));
            if (rest > 0) list.push({ name: ovTx(`나머지 ${rest.toLocaleString()}곳은 규칙 화면에서 보기`, `See the other ${rest.toLocaleString()} on the rules screen`), href: link(id) });
            return { title: problem?.title || name, count: ovAmount(targets.length, "resource"), text: problem ? `${problem.why}. ${problem.todo}.`.replace(/\.\.$/, ".") : "", list };
          }),
          next: {
            steps: [ovTx("Azure에서 고치면 다음 점검에서 확인하고 이 목록에서 자동으로 뺍니다.", "Fix it in Azure. The next check sees that, and the item leaves this list by itself.")],
            links: [{ label: ovTx("운영 규칙 화면 열기", "Open the operating rules"), href: "/governance/rules" }],
          },
          context: { source_domain: "overview", source_panel: "dashboard", entity_kind: "metric", raw_reason: `recommended_actions:${group.type}:${group.n}` },
        }, trigger);
      }

      const OV_WORK_OPEN = { watch: openWatchWork, alert: openAlertWork, approval: openApprovalWork, rule: openRuleWork, recommend: openRecommendWork };

      function drWorkRow(work) {
        const row = createEl(work.href ? "a" : "button", "ov-todo-row");
        const text = createEl("span", "ov-todo-text");
        text.append(createEl("strong", "", work.title));
        if (work.place) text.append(createEl("small", "", work.place));
        const time = createEl("time", work.due && !work.later ? "is-due" : "", work.due || "");
        if (work.at) {
          time.dateTime = work.at;
          time.setAttribute("data-live-reltime", work.at);
        }
        const chevron = createEl("i");
        chevron.setAttribute("aria-hidden", "true");
        row.append(createEl("span", `ov-todo-badge is-${work.tone}`, work.badge), createEl("span", "ov-todo-kind", work.word || ovSay(OV_WORK_WORD[work.kind])), text, time, chevron);
        row.setAttribute("data-work-key", work.key);
        if (work.href) row.href = work.href;
        else {
          row.type = "button";
          if (work.incident) {
            row.ovIncident = work.incident;
            setDrawerAttrs(row, ovIncidentDrawerAttrs(work.incident));
          }
        }
        const item = createEl("li");
        item.append(row);
        return item;
      }

      function drawWorkTabs(work) {
        const tabs = document.getElementById("ovDashTodoTabs");
        const buttons = OV_WORK_KINDS.map(([kind, ko, en]) => {
          const n = kind === "all" ? work.length : work.filter((w) => w.kind === kind).length;
          if (!n && kind !== "all" && kind !== ovWork.tab) return null;
          const button = createEl("button", "fp-chip", ovTx(ko, en));
          button.type = "button";
          button.append(" ", createEl("span", "fp-count", n.toLocaleString()));
          button.setAttribute("aria-pressed", String(ovWork.tab === kind));
          button.setAttribute("data-work-tab", kind);
          button.classList.toggle("is-active", ovWork.tab === kind);
          return button;
        }).filter(Boolean);
        const focused = tabs.contains(document.activeElement) ? document.activeElement.dataset.workTab : "";
        if (tabs.childElementCount === buttons.length && buttons.every((b, i) => b.isEqualNode(tabs.children[i]))) return;
        tabs.replaceChildren(...buttons);
        if (focused) buttons.find((b) => b.dataset.workTab === focused)?.focus();
      }

      function startDashboardWork(card) {
        if (card.fdaiStarted) return;
        card.fdaiStarted = true;
        card.addEventListener("click", (ev) => {
          const tab = ev.target.closest("[data-work-tab]");
          const row = ev.target.closest("[data-work-key]");
          if (tab) Object.assign(ovWork, { tab: tab.dataset.workTab, open: false });
          else if (ev.target.closest("#ovDashTodoMore")) ovWork.open = !ovWork.open;
          else {
            const work = row && ovWork.rows.get(row.dataset.workKey);
            if (work && OV_WORK_OPEN[work.kind]) OV_WORK_OPEN[work.kind](work, row);
            return;
          }
          if (liveDashData) renderDashboardTodo(liveDashData);
        });
        window.addEventListener("fdai:locale-change", () => { if (liveDashData) renderDashboardTodo(liveDashData); });
      }

      /** The first figure: how many checks can find something now, and what waits. */
      function drawWatchTile(panel) {
        const tile = panel.querySelector('[data-ov-tile="watch"]');
        if (!tile) return;
        const { watch } = ovWork;
        const value = tile.querySelector(".kpi-val");
        const foot = tile.querySelector(".kpi-foot span");
        tile.classList.toggle("is-alert", Boolean(watch && (watch.n.hit || watch.n.off)));
        if (ovPanelOff("rules")) tile.removeAttribute("href");
        if (!watch) {
          value.textContent = watch === null ? "…" : ovTx("확인 못함", "Unknown");
          foot.textContent = watch === null ? ovTx("상태를 확인하고 있습니다", "Checking the state") : ovTx("관제 서비스가 답하지 않았습니다", "The monitoring service did not answer");
          return;
        }
        if (watch.checking && !watch.detecting) {
          value.textContent = ovTx("확인 중", "Checking");
          foot.textContent = ovTx(`관제 서비스가 방금 다시 시작해 ${watch.total}개 중 ${watch.checking}개를 확인하고 있습니다`, `The monitoring service has just started and is checking ${watch.checking} of ${watch.total}`);
          return;
        }
        value.replaceChildren(createEl("small", "", ovTx("탐지 중 ", "Detecting ")), String(watch.detecting), createEl("small", "", ` / ${watch.total}`));
        const parts = WATCH.filter(([state]) => state !== "ok" && watch.n[state || "unknown"]).map(([state, name]) => `${ovSay(name)} ${watch.n[state || "unknown"]}`.replace(/ /g, "\u00a0"));
        foot.textContent = parts.join(" · ") || ovTx("확인할 이상이 없습니다", "Nothing to check");
      }

      /** One list of what needs a person now: incidents, requests that end today, critical alerts and rules. */
      function renderDashboardTodo(data, reason) {
        const card = document.getElementById("ovDashTodo");
        const list = document.getElementById("ovDashTodoList");
        const count = document.getElementById("ovDashTodoCount");
        const more = document.getElementById("ovDashTodoMore");
        if (!card || !list || !count || !more) return;
        startDashboardWork(card);
        if (!data) {
          count.textContent = "";
          more.hidden = true;
          document.getElementById("ovDashTodoTabs").replaceChildren();
          list.replaceChildren(createEl("li", "ov-dash-note", reason));
          list.fdaiDrawn = null;
          return;
        }
        const sub = resState.sub || "all";
        if (ovWork.sub !== sub) Object.assign(ovWork, { alerts: null, approvals: null, rules: null, recommended: null, deleted: null, open: false });
        if (ovWork.sub !== sub || Date.now() - ovWork.at > OV_WORK_FRESH_MS) readDashboardWork();
        drawWatchTile(card.closest(".panel-view") || document);
        // The first answer comes within a second. Drawing half of the list first would move the rows.
        if (ovWork.alerts === null) return;

        const work = ovWorkList(data);
        ovWork.rows = new Map(work.map((w) => [w.key, w]));
        count.textContent = work.length ? ovTx(`급한 순서로 ${work.length.toLocaleString()}가지`, `${ovAmount(work.length, "item")}, most urgent first`) : "";
        drawWorkTabs(work);
        const shown = ovWorkShown(work, ovWork.tab, ovWork.open);
        const all = ovWork.tab === "all" ? work.length : work.filter((w) => w.kind === ovWork.tab).length;
        const rest = all - shown.length;
        more.hidden = !rest && !ovWork.open;
        more.textContent = ovWork.open ? ovTx("접기", "Show less") : ovTx(`나머지 ${rest.toLocaleString()}가지 보기`, `Show the other ${rest.toLocaleString()}`);
        more.setAttribute("aria-expanded", String(ovWork.open));

        const rows = shown.map(drWorkRow);
        const unread = [
          typeof data.signals?.active_incidents !== "number" ? ovTx("장애", "incidents") : "",
          ovWork.approvals === false ? ovTx("승인 요청", "approval requests") : "",
          ovWork.watch === false ? ovTx("필수 관제", "mandatory monitoring") : "",
          ovWork.alerts === false ? ovTx("알림", "alerts") : "",
          ovWork.rules === false ? ovTx("규칙 위반", "rule violations") : "",
          ovWork.recommended === false ? ovTx("권장 조치", "recommended actions") : "",
        ].filter(Boolean).join(", ");
        if (unread) rows.push(createEl("li", "ov-dash-note", ovTx(`지금 읽지 못해 목록에 없는 항목: ${unread}`, `Could not be read and is missing here: ${unread}`)));
        else if (!work.length) rows.push(createEl("li", "ov-dash-note", "지금 처리할 일이 없습니다."));
        else if (!shown.length) rows.push(createEl("li", "ov-dash-note", ovTx("이 종류의 할 일은 없습니다.", "Nothing of this kind.")));
        if (ovWork.more) rows.push(createEl("li", "ov-dash-note", ovTx("긴급 알림이 많아 최근 1,000건에서 골랐습니다.", "There are many critical alerts, so this list uses the latest 1,000.")));

        // The list stays as it is while its content is the same, so a refresh never takes a row away under a click.
        const before = list.fdaiDrawn;
        if (before?.length === rows.length && rows.every((item, i) => item.isEqualNode(before[i]))) {
          window.fdaiRefreshRelativeTimes?.();
          return;
        }
        list.fdaiDrawn = rows.map((item) => item.cloneNode(true));
        // Keep the focused row focused when a refresh redraws the list.
        const focused = list.contains(document.activeElement) ? document.activeElement.getAttribute("data-work-key") : null;
        list.replaceChildren(...rows);
        if (focused) [...list.querySelectorAll("[data-work-key]")].find((el) => el.getAttribute("data-work-key") === focused)?.focus();
        window.fdaiRefreshRelativeTimes?.();
      }

      const ovStripState = { buckets: null, key: "", rows: [] };

      /** Bars of all records per time slot, on the same time axis as the scatter above them. */
      function renderDashboardStrip(view) {
        const box = document.getElementById("ovDashStrip");
        const svg = box?.querySelector("svg");
        if (!svg || !box.offsetParent) return;
        const span = Math.max(1, view.endMs - view.startMs);
        const x = (ms) => view.xLeft + ((ms - view.startMs) / span) * (view.xRight - view.xLeft);
        placeScatterCut(view, x);

        const buckets = liveDashData?.time_buckets || null;
        const hidden = new Set(["auto", "sre", "sec", "human"].filter((key) => !view.series.has(key)));
        // The live axis moves all the time; redraw when the bars would move by about two pixels.
        const key = [view.width, view.xRight, Math.round(span / 1000), Math.round(view.startMs / (span / (view.xRight - view.xLeft)) / 2), [...hidden]].join();
        if (buckets === ovStripState.buckets && key === ovStripState.key) return;
        const rows = ovStripBuckets(buckets, view.startMs, view.endMs, hidden);
        Object.assign(ovStripState, { buckets, key, rows });

        const base = 74;
        const max = Math.max(1, ...rows.map((r) => r.total));
        const label = (y, text) => {
          const node = createSvgEl("text", { x: view.xLeft - 8, y, "text-anchor": "end" });
          node.textContent = text;
          return node;
        };
        const nodes = [
          createSvgEl("line", { x1: view.xLeft, x2: view.xRight, y1: base, y2: base, stroke: "var(--cs-hairline)" }),
          label(base, "0"),
        ];
        if (rows.some((r) => r.total)) nodes.push(label(14, max.toLocaleString()));
        rows.forEach((row, i) => {
          const left = x(row.startMs) + 1;
          const width = Math.max(1.5, x(row.endMs) - x(row.startMs) - 2);
          const g = createSvgEl("g", { "data-strip-row": i });
          g.append(createSvgEl("rect", { x: left, y: 0, width, height: base, fill: "transparent" }));
          let y = base;
          row.parts.forEach((part) => {
            const height = (part.count / max) * (base - 10);
            y -= height;
            const color = OV_STRIP_SERIES.find((s) => s.key === part.key).color;
            g.append(createSvgEl("rect", { x: left, y, width, height: Math.max(0.5, height - (height > 3 ? 1 : 0)), rx: 1, fill: `var(${color})` }));
          });
          nodes.push(g);
        });
        svg.setAttribute("viewBox", `0 0 ${view.width} 84`);
        svg.replaceChildren(...nodes);
        document.getElementById("ovDashStripTotal").textContent = buckets
          ? `합계 ${rows.reduce((sum, r) => sum + r.total, 0).toLocaleString()}건` : "미측정";
      }

      /** Marks the part of the scatter that has records but no points, because only the newest are drawn. */
      function placeScatterCut(view, x) {
        const cut = document.getElementById("ovGlCut");
        if (!cut) return;
        const cutMs = ovScatterCutMs(liveDashData?.scatter_points);
        const width = cutMs ? Math.min(view.xRight, x(cutMs)) - view.xLeft : 0;
        cut.hidden = width < 24;
        if (cut.hidden) return;
        Object.assign(cut.style, { left: `${view.xLeft}px`, width: `${width}px`, top: `${view.yTop}px`, height: `${view.yBot - view.yTop}px` });
        cut.firstElementChild.hidden = width < 170;
      }

      (() => {
        const svg = document.querySelector("#ovDashStrip svg");
        svg?.addEventListener("pointermove", (ev) => {
          const row = ovStripState.rows[ev.target.closest("[data-strip-row]")?.getAttribute("data-strip-row")];
          if (!row) {
            window.fdaiTip?.hide?.();
            return;
          }
          window.fdaiTip?.show?.({
            title: `${row.label}부터`,
            val: `${row.total.toLocaleString()}건`,
            body: "",
            rows: row.parts.map((p) => ({ k: OV_STRIP_SERIES.find((s) => s.key === p.key).label, v: p.count.toLocaleString() })),
          }, { x: ev.clientX, y: ev.clientY });
        });
        svg?.addEventListener("pointerleave", () => window.fdaiTip?.hide?.());
      })();
