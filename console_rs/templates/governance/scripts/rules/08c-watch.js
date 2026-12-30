// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    // ---- mandatory monitoring: what was detected, what cannot be seen, and what runs without an alert ----
    const WATCH_GROUP = {
      account: ["계정과 권한", "Accounts and permissions"], secret: ["키와 비밀", "Keys and secrets"], app: ["앱과 서버", "Apps and servers"],
      net: ["네트워크와 데이터 반출", "Network and data export"], ai: ["AI와 비용", "AI and cost"], guard: ["로그, 백업, 보호 설정", "Logs, backups and protection"],
    };
    const watchTitle = (c) => said(c.title_ko, c.title_en) || c.id;
    const checkOf = (id) => st.live?.controls.find((x) => x.control_id === id);
    /** Whether the control can see something now, apart from what it has found. */
    const runOf = (check) => {
      const run = check?.operational_state || "";
      if (!check) return "";
      if (run === "needs_policy_configuration") return "set";
      if (run === "first_check") return "check";
      if (/silence|disabled/.test(run)) return "off";
      return /^active/.test(run) && /^(compliant|violated)$/.test(check.evaluation_status) ? "ok" : "none";
    };
    const RUN = { ok: ["감시 중", "Watching"], set: ["설정 필요", "Needs setup"], off: ["감시 안 됨", "Not watching"], check: ["확인 중", "Checking"], none: ["자료 부족", "Not enough data"], "": ["상태 모름", "Unknown"] };

    /** The alerts that nobody has checked, by control. The server says which controls an alert belongs to. */
    async function readWatchAlerts() {
      const OPS = "/api/v1/operations/";
      const [urgent, intake] = await Promise.all([read(`${OPS}alerts/urgent?at=${Date.now()}`), call(`${OPS}mandatory-monitoring-alert-intake`).catch(() => null)]);
      const found = {};
      for (const a of [...urgent.alerts, ...(urgent.watch_alerts || [])]) for (const id of a.controls || [a.category]) (found[id] ||= new Map()).set(a.alert_id, a);
      st.alerts = { found, more: urgent.more === true, direct: intake?.status?.activity_log_direct };
    }
    const alertsOf = (id) => [...(st.alerts?.found[id]?.values() || [])].sort((a, b) => Date.parse(b.detected_at) - Date.parse(a.detected_at));

    /** Which kind of normal work stops the alerts of a control. The Core decides it; the others cannot be registered. */
    const WORK_OF = { deploy: "al-01 al-09 al-10 al-14 al-23 al-25 al-26 al-28 pq-03", key_read: "al-02 al-03 al-04 al-19 al-21 al-29 ex-03", role_assignment: "al-06", disk_export: "al-22", high_cost_compute: "al-31" };
    const workOf = (id) => Object.keys(WORK_OF).find((k) => WORK_OF[k].split(" ").includes(id.replace("fdai.mon.", "")));

    /** What a control misses for each open cause: [title, what it means, what helps]. The setting names stay in the details. */
    const GAP = {
      empty_actor_ip_baseline: [["평소 접속 IP를 아직 모름", "Usual IP addresses not known yet"], ["처음 보는 IP에서 온 접근을 가려내지 못합니다.", "Access from a new IP address cannot be told apart."], ["Log Analytics에 기록이 14일 쌓이면 자동으로 가려냅니다.", "This starts by itself once Log Analytics holds 14 days of records."]],
      evaluation_abstained: [["판단할 기록이 부족함", "Too few records to judge"], ["마지막 점검에 쓸 기록이 모자라 이상이 있는지 알 수 없습니다.", "The last check had too few records to tell whether something is wrong."], ["기록이 더 들어오면 다시 판단합니다.", "It is judged again when more records arrive."]],
      no_evidence_yet: [["들어온 기록이 없음", "No records received"], ["아직 기록이 없어 이상이 있는지 알 수 없습니다.", "Without records nobody can tell whether something is wrong."], ["관제 범위에 해당 구독이 있는지 확인하세요.", "Check that the subscription is in the monitoring scope."]],
      empty_kv_caller_baseline: [["Key Vault를 평소 쓰는 계정을 아직 모름", "Usual Key Vault accounts not known yet"], ["처음 보는 계정의 조회는 가려내지 못합니다. 한꺼번에 많이 조회하는 것은 찾습니다.", "Reads by a new account cannot be told apart. Bulk reads are still found."], ["기록이 쌓이면 FDAI가 저절로 익힙니다.", "FDAI learns them by itself as records arrive."]],
      empty_aoai_caller_ip_baseline: [["Azure OpenAI를 평소 쓰는 위치를 아직 모름", "Usual Azure OpenAI callers not known yet"], ["새 IP나 새 계정의 사용은 가려내지 못합니다. 사용량 급증은 찾습니다.", "Use by a new IP address or account cannot be told apart. Surges are still found."], ["기록이 쌓이면 FDAI가 저절로 익힙니다.", "FDAI learns them by itself as records arrive."]],
      kudu_artifact_probe_disabled_by_policy: [["앱 안의 파일 점검이 꺼져 있음", "Check of files inside apps is off"], ["앱에 몰래 추가된 스크립트 파일이나 실행 중인 프로그램은 보지 못합니다.", "Script files and programs that were added to an app without notice are not seen."], ["선택 기능입니다. 필요하면 <a href=\"/settings/environment\">환경 설정</a>에서 켜세요.", "This is optional. Turn it on in the <a href=\"/settings/environment\">environment settings</a> if you need it."]],
    };
    const WORK_NOTE = /^(extended_controls_without_cicd_principals|empty_allowed_disk_export_callers|empty_approved_high_cost_compute_callers)$/;
    const canOpen = (id) => st.pane?.some((o) => o.id === id);
    const setupFor = (c) => (WORK_NOTE.test(c.code) ? "work" : SETUPS.find((s) => s.owns(c))?.id);
    /** What the control may miss or report too often, each with its fix. Several causes of one setting are said once. */
    function gapsOf(id) {
      const about = (k) => (st.live?.console_summary[k] || []).filter((x) => x.controls.includes(id));
      const open = [...about("causes"), ...about("notes").filter((x) => setupFor(x) || GAP[x.code])], done = new Set(), out = [];
      for (const c of open) {
        const key = setupFor(c);
        if (key ? done.has(key) : false) continue;
        done.add(key);
        if (key === "work") { if (!st.setup?.work?.registered.length) out.push([T("평소 작업을 아직 등록하지 않음", "Normal work is not registered yet"), T("평소 하던 작업도 이상으로 알립니다.", "Work you do every day is reported too."), key]); }
        else if (key && setupOf(key).group) { if (!settingsNow()?.reviewed[key]) out.push([tx(setupOf(key).gap), tx(setupOf(key).why), key]); }
        else if (key) { const s = setupOf(key), seen = c.code === PART_SEEN; out.push([seen ? T(`일부만 보임: ${s.title[0]}`, `Partly seen: ${s.title[1]}`) : T(`꺼져 있음: ${s.title[0]}`, `Off: ${s.title[1]}`), tx(typeof s.why === "function" ? s.why([c]) : s.why), key]); }
        else if (GAP[c.code]) out.push([tx(GAP[c.code][0]), `${tx(GAP[c.code][1])} ${tx(GAP[c.code][2])}`, "", c]);
        else out.push([esc(said(c.title_ko, c.title_en)), rich(`${said(c.summary_ko, c.summary_en)} ${said(c.remediation_ko, c.remediation_en)}`), "", c]);
      }
      return out;
    }
    const gapPart = (id) => {
      const list = gapsOf(id);
      return list.length ? `<h4>${T("더 정확히 보려면", "To see more")}</h4><ul class="rx-gap">${list.map(([title, text, setup]) => `<li><b>${title}</b><span>${text}</span>${setup && canOpen(`setup:${setup}`) ? `<button type="button" class="rx-btn" data-goset="setup:${setup}">${esc(tx(setupOf(setup).title))}</button>` : ""}</li>`).join("")}</ul>` : "";
    };

    const WATCH_TONE = { hit: "warn", bad: "warn", off: "blind", check: "blind", none: "blind", "": "blind", set: "ok", ok: "ok" };
    const TONES = ["now", "warn", "blind", "ok"];
    /** One check of the sheet. Several alerts of it are one thing with a number. */
    function watchItem(c) {
      const check = checkOf(c.id), run = runOf(check), list = alertsOf(c.id), n = list.length, k = n ? "hit" : check?.evaluation_status === "violated" ? "bad" : run;
      const names = [...new Set(list.map(targetOf))], critical = list.some((a) => a.severity === "critical");
      return {
        id: c.id, pane: "watch", raw: c, k, run, n, at: Date.parse(list[0]?.detected_at) || 0, names, tone: critical ? "now" : WATCH_TONE[k], title: watchTitle(c),
        why: n ? `${ago(Date.parse(list[0].detected_at))} · ${nameList(names, 1)}` : said(c.criteria_ko, c.criteria_en),
        state: n ? T(`알림 ${num(n)}건`, many(n, "alert")) : k === "bad" ? T("기준과 다름", "Differs from the standard") : k === "ok" ? T("알림 없음", "No alerts") : st.liveDone || check ? tx(RUN[run]) : T("확인 중", "Checking"),
      };
    }
    /** The three newest things, so that the eye has a place to start. */
    const newestPart = (list) => {
      const newest = list.filter((o) => o.at).sort((a, b) => b.at - a.at).slice(0, 3);
      return newest.length ? `<section class="sh-new"><h3>${T("최근 알림", "Newest alerts")}</h3><div>${newest.map((o) => `<button type="button" data-open="${esc(o.id)}"><time>${dot(o.tone)}${ago(o.at)}</time><b>${esc(o.title)}</b><span>${nameList(o.names, 1)}</span></button>`).join("")}</div></section>` : "";
    };
    /** The settings that make the checks better: what is open, then what is done. */
    function watchSettings() {
      const open = (st.live?.console_summary.causes || []).filter((c) => c.policy_key), setups = setupRows(open.concat((st.live?.console_summary.notes || []).filter((c) => c.code === PART_SEEN || SETUPS.some((s) => s.group && s.owns(c))).map((c) => (c.code === PART_SEEN ? c : { ...c, note: true }))));
      const causes = open.filter((c) => !SETUPS.some((s) => s.owns(c))).map((c) => ({ id: `cause:${c.code}`, pane: "cause", raw: c, title: tx(GAP[c.code]?.[0]) || said(c.title_ko, c.title_en) || c.code, why: tx(GAP[c.code]?.[1]), state: T(`관제 ${c.controls.length}개에 영향`, `Affects ${many(c.controls.length, "check")}`) }));
      return setups.todo.map((o) => ({ ...o, tone: "blind" })).concat(causes.map((o) => ({ ...o, tone: "blind" })), setups.extra.map((o) => ({ ...o, tone: "low" })), defenderRow(), setups.done.map((o) => ({ ...o, tone: "ok" })));
    }
    function watchTab() {
      const title = T("필수 관제", "Mandatory monitoring");
      if (st.err.watch) return hero(title) + failed();
      if (!st.w) return waiting(title);
      const f = st.f, q = (f.q || "").trim().toLowerCase(), all = st.w.map(watchItem), settings = watchSettings();
      const words = (o) => [o.title, o.why, said(o.raw.criteria_ko, o.raw.criteria_en), o.id, ...o.raw.azure_operations, ...o.raw.mitre_techniques].join(" ").toLowerCase();
      const list = all.filter((o) => (!f.pri || o.raw.priority === f.pri) && (!f.tier || o.raw.tier === f.tier)).map((o) => ({ ...o, dim: Boolean((f.s && o.tone !== f.s) || (q && !words(o).includes(q))), n: o.n || "" }));
      st.pane = settings.concat(all);
      const waits = new Set(Object.values(st.alerts?.found || {}).flatMap((m) => [...m.keys()])).size, seeing = all.filter((o) => ["ok", "set"].includes(o.run)).length, checking = all.filter((o) => o.run === "check").length, read_ = st.alerts?.direct?.last_success_ms;
      const text = [
        st.live ? T(`관제 ${all.length}개 중 ${seeing}개 감시 중`, `${seeing} of ${all.length} checks are watching`) : st.liveDone ? T("관제 서비스에 연결되지 않아 지금 지켜보는지 알 수 없음", "Unknown whether the checks run: the monitoring service did not answer") : T("관제 상태 확인 중", "Checking the state"),
        checking ? T(`관제 서비스가 방금 다시 시작해 ${checking}개 확인 중`, `the monitoring service has just started, ${checking} still being checked`) : "", read_ ? T(`활동 기록 ${ago(read_)} 확인`, `activity read ${ago(read_)}`) : "", st.err.alerts ? T("알림을 읽지 못함", "alerts could not be read") : "",
      ].filter(Boolean).join(" · ");
      const head = !st.alerts ? title : !waits ? T("확인할 알림 없음", "No alerts to check") : st.alerts.more ? T(`확인할 알림 <b>${num(waits)}</b>건 이상`, `More than <b>${num(waits)}</b> alerts to check`) : T(`확인할 알림 <b>${num(waits)}</b>건`, `<b>${num(waits)}</b> ${waits === 1 ? "alert" : "alerts"} to check`);
      const known = st.alerts || st.liveDone, names = { now: T("긴급", "Critical"), warn: T("높음", "High"), blind: T("확인 불가", "Cannot check"), ok: T("알림 없음", "No alerts") };
      const states = known ? legend(T("상태로 보기", "By state"), TONES.map((k) => [k, k, names[k], list.filter((o) => o.tone === k).length]), (k) => `data-fset="s=${k}"`, f.s) : "";
      const groups = Object.entries(WATCH_GROUP).map(([k, name]) => ({ key: k, name: tx(name), list: list.filter((o) => o.raw.group === k).sort((a, b) => TONES.indexOf(a.tone) - TONES.indexOf(b.tone) || b.n - a.n) }));
      const menu_ = filterMenu(pickFilter("tier", T("구분", "Group"), [["core", T("기본", "Core")], ["extended", T("확장", "Extended")]]) + pickFilter("pri", T("중요도", "Priority"), [["high", T("높음", "High")], ["medium", T("보통", "Medium")]]), [f.tier, f.pri]);
      const plain = !st.open && !f.s && !q && !f.tier && !f.pri;
      return hero(head, text, `<a class="rx-btn" href="/operations/detection-readiness">${T("탐지 준비 상태", "Detection readiness")}</a>`) + wholeEstate()
        + bar(states, nameSearch(T("필수 관제 검색", "Search mandatory monitoring"), f.q), menu_) + (plain ? newestPart(list) : "")
        + split((known ? sheet(groups) : skel) + (settings.length ? `<div class="sh-sheet is-set"><section><h3>${T("감시에 필요한 설정", "Settings that monitoring needs")}</h3><div>${settings.map((o) => cell({ ...o, n: o.state })).join("")}</div></section></div>` : ""));
    }

    const pair = (label, html) => `<dt>${label}</dt><dd>${html}</dd>`;
    /** Why a check may not see something now. Empty when it watches. */
    const unseen = (run) => ({
      set: T("설정이 비어 있어 일부를 놓치거나 정상 작업도 알릴 수 있습니다.", "A setting is empty, so it may miss something or report normal work."),
      off: T("필요한 기록이 들어오지 않아 지금은 지켜보지 못합니다. 이상이 없다는 뜻이 아닙니다.", "The needed records do not arrive, so it is not watching now. This does not mean that all is well."),
      check: T("관제 서비스가 방금 다시 시작해 아직 확인하고 있습니다. 보통 몇 분 안에 끝납니다.", "The monitoring service has just started and is still checking. This usually takes a few minutes."),
      none: T("기록이 부족해 이상이 있는지 판단하지 못합니다. 이상이 없다는 뜻이 아닙니다.", "There are too few records to judge. This does not mean that all is well."),
      "": st.liveDone ? T("관제 서비스에 연결되지 않아 지금 상태를 알 수 없습니다.", "The state is unknown, because the monitoring service did not answer.") : T("관제 상태를 확인하고 있습니다.", "Checking the state."),
    })[run] || "";
    BODY.watch = (o) => {
      const c = o.raw, alerts = alertsOf(c.id), needs = checkOf(c.id) || {}, direct = st.alerts?.direct;
      const state = [
        o.n ? "" : o.k === "bad" ? T("마지막 점검에서 기준과 다른 상태가 발견됐습니다.", "The last check found something that differs from the standard.")
          : st.err.alerts ? T("알림을 읽지 못했습니다.", "The alerts could not be read.") : !st.alerts ? T("알림을 확인하고 있습니다.", "Checking the alerts.") : o.run === "ok" ? T("지켜보고 있으며 확인할 알림이 없습니다.", "It is watching, and no alert waits.") : "",
        unseen(o.run),
      ].filter(Boolean).join(" ");
      const steps = [...new Set(alertGroups(alerts).map((g) => g.next).filter(Boolean))].slice(0, 3);
      const todo = steps.length ? `<h4>${T("지금 할 일", "What to do now")}</h4>${steps.length > 1 ? `<ul class="rx-steps">${steps.map((s) => `<li>${esc(s)}</li>`).join("")}</ul>` : `<p>${esc(steps[0])}</p>`}` : "";
      const calmer = workOf(c.id) ? `<p>${T("정상 작업인 계정을 등록하면 그 계정의 알림이 멈춥니다.", "Register an account that does normal work to stop its alerts.")}</p>${canOpen("setup:work") ? `<p><button type="button" class="rx-btn" data-goset="setup:work">${T("정상 작업 등록하기", "Register normal work")}</button></p>` : ""}`
        : o.n ? `<p>${T("이 관제는 특정 계정을 제외할 수 없습니다. 살펴본 알림은 확인 처리하면 목록에서 빠집니다.", "No account can be left out of this check. Alerts you have looked at leave the list when you mark them as checked.")}</p>` : "";
      const checked = c.section === "activity_log" && direct?.last_success_ms
        ? `${ago(direct.last_success_ms)}${direct.subscriptions_ok < direct.subscriptions_total ? T(`, 구독 ${direct.subscriptions_total}개 중 ${direct.subscriptions_ok}개만 읽음`, `, only ${direct.subscriptions_ok} of ${direct.subscriptions_total} subscriptions read`) : T(`, 구독 ${direct.subscriptions_total}개`, `, ${many(direct.subscriptions_total, "subscription")}`)}`
        : T("시각 기록 없음", "No time recorded");
      const sent = `${c.priority === "high" ? T("연결한 메신저로 긴급 알림을 보냅니다.", "Urgent alerts go to the connected messengers.") : T("연결한 메신저로 높음 알림을 보냅니다.", "Alerts of high severity go to the connected messengers.")} ${T("메일은 메일 설정을 따릅니다.", "Mail follows the mail settings.")} <a href="/settings/integrations">${T("알림 설정", "Alert settings")}</a>`;
      const about = `<dl class="rx-about">${pair(T("알리는 때", "When it alerts"), esc(said(c.criteria_ko, c.criteria_en)))}${pair(T("알림 받는 곳", "Where alerts go"), sent)}${calmer ? pair(T("알림 줄이기", "Fewer alerts"), calmer) : ""}${pair(T("마지막 확인", "Last check"), checked)}</dl>`;
      const technical = ["causes", "notes"].flatMap((k) => (st.live?.console_summary[k] || []).filter((x) => x.controls.includes(c.id))), prepared = (isEn() ? needs.external_prerequisites_en : needs.external_prerequisites_ko) || [];
      const explain = (x) => `<li><b>${esc(said(x.title_ko, x.title_en))}</b><span>${rich(`${said(x.summary_ko, x.summary_en)} ${said(x.remediation_ko, x.remediation_en)}`)}</span></li>`;
      const rules = (c.detections || []).map((x) => byId(x.rule_id)).filter(Boolean);
      const deep = (rules.length ? `<details data-keep="rules"><summary>${T("관련 탐지 규칙", "Related detection rules")}</summary><ul class="rx-res">${rules.map((x) => `<li><button type="button" class="rx-link" data-rule="${esc(x.id)}">${esc(ruleName(x))}</button></li>`).join("")}</ul></details>` : "")
        + (technical.length || prepared.length ? `<details data-keep="tech"><summary>${T("작동 조건", "How it is set up")}</summary><ul class="rx-gap">${prepared.map((p) => `<li><b>${T("미리 준비할 것", "What must be in place")}</b><span>${esc(p)}</span></li>`).join("")}${technical.map(explain).join("")}</ul></details>` : "")
        + facts([[T("중요도", "Priority"), sevName(c.priority)], [T("분야", "Subject"), tx(WATCH_GROUP[c.group])], [T("구분", "Group"), c.tier === "core" ? T("기본", "Core") : T("확장", "Extended")], [T("확인 방법", "How it checks"), tx(AREA[c.section])], [T("기존 탐지", "Earlier detections"), mono(c.existing_det_refs)], [T("동작 방식", "Action"), c.rollout_mode === "shadow" ? T("알림만 보냄", "Alert only") : T("정식 적용", "Fully in use")], [T("자료", "Data"), c.data_sources.map(esc).join("<br>")], [T("Azure 작업", "Azure operations"), mono(c.azure_operations)], [T("공격 기법", "Attack techniques"), techniques(c.mitre_techniques)], [T("관제 ID", "Check ID"), esc(c.id)]]);
      return `<p class="sh-lead">${esc(said(c.risk_ko, c.risk_en))}</p>${state ? `<p class="sh-state">${state}</p>` : ""}${todo}${c.id === "fdai.mon.ex-11" && canOpen("defender:plans") ? `<p><button type="button" class="rx-btn" data-goset="defender:plans">${T("요금제와 예상 비용 보기", "See the plans and their cost")}</button></p>` : ""}${alertPart(alerts, st.alerts?.more)}${gapPart(c.id)}${about}${deep}`;
    };
    /** The words and the color above the title of a check. */
    const watchBadge = (o) => (o.n ? [sevName(o.tone === "now" ? "critical" : "high"), o.tone === "now" ? "critical" : "high"] : [o.state, o.k === "ok" ? "ok" : ["bad", "off", "set"].includes(o.k) ? "high" : "medium"]);
