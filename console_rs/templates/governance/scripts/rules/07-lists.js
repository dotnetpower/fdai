    // The tabs that are plain lists: answers, monitoring, standards, vulnerabilities, and Azure recommendations.
    const nameSearch = (label, value) => search(T("이름 검색", "Search name"), label, value);
    const pickFilter = (k, label, options) => chooser("data-fpick", k, label, options, st.f[k]);
    const box = (l, icon) => `<div class="rx-list">${l.map((o) => row(o, icon)).join("") || nothing()}</div>`;

    // ---- to answer ----
    const endsText = (i) => {
      const n = i.retirement_days_left, date = new Date(`${i.retirement_date}T00:00:00`).toLocaleDateString(locale(), { month: "long", day: "numeric" });
      if (n < 0) return T(`${date} 종료, ${-n}일 지남`, `Ended on ${date}, ${many(-n, "day")} ago`);
      return n ? T(`${date} 종료, ${n}일 남음`, `Ends on ${date}, ${many(n, "day")} left`) : T(`${date} 종료, 오늘`, `Ends today, ${date}`);
    };
    const advIcon = (i) => azIcon((i.resource_types || [])[0]);
    const targets = (i, n) => { const label = said(i.target_resource_label_ko, i.target_resource_label_en); return label && label.length <= 16 && !isEn() ? `${label} ${num(n)}개` : counted("res", n); };
    const askRow = (o) => {
      const use = o.use, a = o.ask;
      if (use) return { id: o.id, title: tx(RETIRE[use.id]?.[0]) || said(use.title_ko, use.title_en), why: endsText(use), state: T(`${targets(use, use.active_count)} 확인 필요`, `Check ${targets(use, use.active_count)}`), icon: advIcon(use), sev: "medium" };
      const lens = a.domain_kind === "unknown-vuln" && LENS[a.control_id];
      return { id: o.id, title: lens ? tx(lens) : said(a.title_ko, a.title_en) || a.control_id, why: "", state: tx(STANDARD[a.framework]) || a.framework, sev: o.wait ? "low" : "medium" };
    };
    function askTab() {
      const title = T("답변할 항목", "To answer");
      if (st.err.ask) return hero(title) + failed();
      if (!st.asks) return waiting(title);
      const you = st.asks.filter((a) => !a.wait), wait = st.asks.filter((a) => a.wait), shown = st.wait ? wait : wait.slice(0, 4);
      return hero(you.length ? title : T("답변할 항목 없음", "Nothing to answer"), T("자동으로 확인할 수 없는 항목입니다. 발견된 문제가 아닙니다.", "Things that cannot be checked automatically. They are not detected problems.")) + wholeEstate() + "<br>"
        + split(`<div class="rx-list">${you.map((o) => row(askRow(o), "ask")).join("") || `<div class="rx-empty">${T("답할 항목이 없습니다.", "There is nothing to answer.")}</div>`}</div>
        ${wait.length ? `<h3 class="rx-h">${T("자동 확인 대기", "Waiting for an automatic check")}</h3><div class="rx-list">${shown.map((o) => row(askRow(o), "ops")).join("")}${wait.length > shown.length ? `<button type="button" class="rx-more" data-wait>${T("모두 보기", "Show all")}</button>` : ""}</div>` : ""}
        <p class="rx-foot">${wait.length ? T("자료가 연결되면 자동으로 확인합니다.", "These are checked automatically once their data is connected.") : ""}${st.askTotal > st.asks.length ? T(` 전체 ${num(st.askTotal)}개 중 ${num(st.asks.length)}개를 표시합니다. 답하면 다음 항목이 나옵니다.`, ` Showing ${num(st.asks.length)} of ${num(st.askTotal)}. Answer some to see the next ones.`) : ""}</p>`);
    }

    // ---- mandatory monitoring ----
    const watchState = (id) => watchStateOf(st.live?.controls.find((x) => x.control_id === id));
    const watchTitle = (c) => said(c.title_ko, c.title_en) || c.id;
    function watchTab() {
      const title = T("필수 관제", "Mandatory monitoring");
      if (st.err.watch) return hero(title) + failed();
      if (!st.w) return waiting(title);
      const f = st.f, q = (f.q || "").trim().toLowerCase(), names = Object.fromEntries(WATCH), order = Object.fromEntries(WATCH.map(([k], i) => [k, i]));
      const all = st.w.map((c) => {
        const k = watchState(c.id);
        return { id: c.id, pane: "watch", raw: c, k, title: watchTitle(c), why: said(c.criteria_ko, c.criteria_en), state: st.liveDone || k ? tx(names[k]) : T("확인 중", "Checking"), tone: k };
      }).sort((a, b) => order[a.k] - order[b.k] || (a.raw.priority === "medium") - (b.raw.priority === "medium"));
      const n = (k) => all.filter((o) => o.k === k).length;
      const open = (st.live?.console_summary.causes || []).filter((c) => c.policy_key), setups = setupRows(open);
      const causes = open.filter((c) => !SETUPS.some((s) => s.owns(c))).map((c) => ({ id: `cause:${c.code}`, pane: "cause", raw: c, title: said(c.title_ko, c.title_en) || c.code, state: T(`관제 ${c.controls.length}개에 영향`, `Affects ${many(c.controls.length, "check")}`) }));
      const list = all.filter((o) => (!f.s || o.k === f.s) && (!f.area || o.raw.section === f.area) && (!f.pri || o.raw.priority === f.pri) && (!f.tier || o.raw.tier === f.tier) && (!q || [o.title, o.why, o.id, ...o.raw.azure_operations, ...o.raw.mitre_techniques].join(" ").toLowerCase().includes(q)));
      const first = setups.todo.concat(causes, setups.extra), lineOf = (o) => (o.setup ? setupRow(o) : row(o, "ops"));
      st.pane = first.concat(setups.done, all);
      const running = n("ok") + n("hit"), state = st.live ? T(`${running}가지가 작동하고 있습니다.`, `${running} of them ${running === 1 ? "is" : "are"} running.`) : st.liveDone ? T("관제 서비스에 연결되지 않아 지금 작동하는지 알 수 없습니다.", "The monitoring service did not answer, so it is unknown whether they run now.") : T("작동 상태를 확인하고 있습니다.", "Checking whether they run.");
      const states = [["", T("전체", "All")], ...WATCH.filter(([k]) => k && n(k)).map(([k, t]) => [k, tx(t)])];
      return hero(title, `${T(`위험한 작업과 침입 징후 ${all.length}가지를 항상 지켜봅니다.`, `Always watches ${all.length} risky actions and signs of intrusion.`)} ${state}`, `<a class="rx-btn" href="/operations/detection-readiness">${T("탐지 준비 상태", "Detection readiness")}</a>`) + wholeEstate()
        + split(`${first.length ? `<h3 class="rx-h">${T("먼저 설정할 것", "Set these up first")}</h3><div class="rx-list">${(f.more ? first : first.slice(0, 4)).map(lineOf).join("")}${first.length > 4 && !f.more ? `<button type="button" class="rx-more is-in" data-fset="more=1">${T(`${first.length - 4}개 더 보기`, `Show ${first.length - 4} more`)}</button>` : ""}</div>` : ""}${setups.done.length ? `<h3 class="rx-h">${T("설정한 것", "Set up")}</h3><div class="rx-list">${setups.done.map(lineOf).join("")}</div>` : ""}<h3 class="rx-h">${T("관제 목록", "What is watched")}</h3>
        <div class="rx-tools rx-reft">${st.live ? `<span class="rx-seg" role="group" aria-label="${T("작동 상태", "State")}">${states.map(([k, t]) => `<button type="button" data-fset="s=${k}" aria-pressed="${(f.s || "") === k}">${t}</button>`).join("")}</span>` : ""}${pickFilter("area", T("감시 영역", "Area"), Object.entries(AREA).map(([k, t]) => [k, tx(t)]))}${pickFilter("tier", T("구분", "Group"), [["core", T("기본", "Core")], ["extended", T("확장", "Extended")]])}${pickFilter("pri", T("중요도", "Priority"), [["high", T("높음", "High")], ["medium", T("보통", "Medium")]])}${nameSearch(T("필수 관제 검색", "Search mandatory monitoring"), f.q)}</div>${box(list, "log")}`);
    }

    // ---- standards, public CVEs, exemptions ----
    const standardName = (f) => tx(STANDARD[f.key]) || said(f.title_ko, f.title_en) || f.key;
    function standardsTab() {
      const title = T("표준 기준", "Standards");
      if (st.ref) return referenceView();
      if (st.err.std) return hero(title) + failed();
      if (!st.std) return waiting(title);
      const color = { ok: "var(--sig-live)", bad: "var(--sig-sre)", no: "var(--cs-hairline-strong)" };
      const line = (f) => {
        const met = f.auto_compliant + (f.interview_satisfied || 0), aside_ = f.interview_not_applicable || 0, open = Math.max(0, (f.operator_interviewed || 0) - (f.interview_satisfied || 0) - aside_), none = Math.max(0, f.total - met - f.auto_violated - f.not_in_scope - aside_);
        const rest = [[f.auto_violated, "개선", "to improve"], [f.interview_required, "답변", "to answer"], [open, "답변했지만 미충족", "answered, not met yet"], [f.awaiting_evidence, "자료 대기", "waiting"]].filter(([n]) => n).map(([n, ko, en]) => T(`${ko} ${num(n)}`, `${num(n)} ${en}`)).join(", ");
        const bar = [[met, color.ok], [f.auto_violated, color.bad]].filter(([n]) => n).map(([n, c]) => `<i style="flex:${n};background:${c}"></i>`).join("");
        return `<button type="button" class="rx-std" ${f.key === "msrc" ? 'data-tab="vuln"' : `data-ref="${esc(f.key)}"`}><span class="rx-t">${esc(standardName(f))}</span><span class="rx-meter" role="img" aria-label="${T(`충족 ${met}, 개선 필요 ${f.auto_violated}, 미확인 ${none}`, `Met ${met}, needs work ${f.auto_violated}, not checked ${none}`)}">${bar}<i style="flex:${none}"></i></span><span class="rx-n">${rest}</span>${ic("go")}</button>`;
      };
      const key = (c, t) => `<span><i style="background:${c}"></i>${t}</span>`;
      return hero(title, T("내 환경이 Microsoft와 업계 기준에 얼마나 맞는지 보여 줍니다.", "How well your environment meets the standards of Microsoft and the industry.")) + wholeEstate()
        + `<br><div class="rx-key">${key(color.ok, tx(RESULT.ok))}${key(color.bad, tx(RESULT.bad))}${key(color.no, tx(RESULT.none))}</div><div class="rx-list">${[...st.std].sort((a, b) => b.auto_violated - a.auto_violated || b.auto_compliant - a.auto_compliant).map(line).join("")}</div>`;
    }
    const areaOf = (c) => {
      const a = (isEn() ? c.area : c.area_ko) || c.area_ko || "";
      if (!a.startsWith("azure-resources.")) return a === "general" ? "" : said(a.replace(/\s*\([^)]*\)$/, ""), c.area);
      const t = a.toLowerCase();
      return tx(SERVICES.find(([, , , type]) => type.test(t))?.[1] || SERVICE.etc);
    };
    const RESULTS = ["bad", "ask", "wait", "ok", "none", "out"];
    const REF = {
      async cves(R, run) {
        const pick = ["severity", "exploit", "priority"].map((k) => (R[k] ? `&${k}=${encodeURIComponent(R[k])}` : "")).join("");
        const d = await read(`${GOV}security/cves?limit=${PAGE}&offset=${(R.page - 1) * PAGE}&q=${encodeURIComponent(st.rq.trim())}${R.all ? "" : "&runtime_only=1"}${pick}`);
        if (run !== refRun) return;
        R.rows = d.cves.map((c) => ({ id: c.cve_id, kind: "cve", raw: c, found: c.runtime_detected }));
        R.sync = d.live_feed_sync?.synced_at_unix * 1000;
        R.total = d.summary.filtered_total;
      },
      async exempt(R) {
        await Promise.all([exemptions(), needIndex()]);
        R.every = st.exempt.map((e) => ({ id: e.exemption_id, pane: "exempt", raw: e, state: e.status === "active" ? "on" : "over" }));
      },
      async standard(R, run) {
        let all = [], page;
        do {
          page = (await read(`${GOV}frameworks?framework=${encodeURIComponent(R.key)}&limit=120&offset=${all.length}`)).controls;
          all = all.concat(page);
        } while (page.length === 120 && all.length < 2400 && run === refRun);
        if (run === refRun) R.every = all.map((c) => ({ id: c.id, kind: "control", raw: c, fw: R.key, state: resultOf(c) })).sort((a, b) => RESULTS.indexOf(a.state) - RESULTS.indexOf(b.state));
      },
    };
    const controlTitle = (c) => said(c.title_ko, c.title || c.title_en) || c.control_id || c.id;
    const cveWhere = (c) => String(c.primary_product_name || "");
    const cveTitle = (c) => (c.runtime_detected && cveWhere(c) ? T(`${cveWhere(c).split(" · ").pop().replace(/(==|@)/, " ")} 취약점`, `Vulnerability in ${cveWhere(c).split(" · ").pop().replace(/(==|@)/, " ")}`) : said(c.title_ko, c.title_en || c.title) || c.cve_id);
    const refWords = (o) => {
      if (o.kind === "cve") {
        const c = o.raw;
        return { title: cveTitle(c), why: `${c.cve_id}${c.cisa_kev ? T(", 실제 악용 확인", ", used in real attacks") : ""}`, state: `${sevName(c.severity)}${c.cvss_base_score ? ` ${c.cvss_base_score}` : ""}${o.found ? T(`, ${dueText(dueDays(c))} 안에 조치`, `, fix within ${dueText(dueDays(c))}`) : ""}` };
      }
      if (o.pane === "exempt") return { title: nameOf(o.raw.rule_id), why: [lastPart(o.raw.target_node_id), o.raw.rationale || o.raw.reason_ko || o.raw.reason].filter(Boolean).join(", "), state: o.state === "on" ? T("적용 중", "In effect") : T("끝남", "Ended") };
      return { title: controlTitle(o.raw), why: "", state: tx(RESULT[o.state]) };
    };
    const lastPart = (id) => String(id || "").split("/").pop();
    let refRun = 0;
    /** Loads the open list and applies its filters. Only the public CVEs are filtered by the server. */
    async function loadRef() {
      const R = st.ref, run = ++refRun;
      if (!R) return;
      R.page ||= 1;
      try {
        if (!R.every || R.key === "cves") await (REF[R.key] || REF.standard)(R, run);
        if (run !== refRun) return;
        if (R.every) {
          const q = st.rq.trim().toLowerCase();
          const hit = R.every.filter((o) => (R.state ? o.state === R.state : !["out", "over"].includes(o.state)) && (!R.area || areaOf(o.raw) === R.area) && (!q || `${refWords(o).title} ${refWords(o).why} ${o.id}`.toLowerCase().includes(q)));
          R.total = hit.length;
          R.rows = hit.slice((R.page - 1) * PAGE, R.page * PAGE);
        }
        R.err = null;
      } catch (e) { if (run === refRun) R.err = e; }
      if (st.ref === R && run === refRun) draw();
    }
    const vulnSwitch = () => `<div class="rx-tools is-views">${segment(T("취약점 보기", "Vulnerability view"), "data-vv", [["", T("공개 취약점", "Public list")], ["lens", T("사전 점검", "Early check")], ["policy", T("처리 기준", "Handling rules")]], st.vv)}<span class="rx-links"><a href="/operations/code-security">${T("코드 보안", "Code security")}</a><a href="/operations/vulnerability-risk">${T("노출 위험", "Exposure risk")}</a></span></div>`;
    function referenceView() {
      const R = st.ref, cve = R.key === "cves", exempt = R.key === "exempt", names = Object.fromEntries((st.std || []).map((f) => [f.key, standardName(f)]));
      const title = cve ? T("취약점", "Vulnerabilities") : exempt ? T("예외", "Exemptions") : tx(STANDARD[R.key]) || names[R.key] || R.key;
      const text = cve ? (R.sync ? `${T("Microsoft, CISA, NVIDIA 공개 목록과 비교합니다. 목록 갱신", "Compared with the public lists of Microsoft, CISA, and NVIDIA. List updated")}: ${ago(R.sync)}` : "") : exempt ? T("조치하지 않기로 승인한 항목입니다. 기한이 지나면 다시 표시합니다.", "Approved to stay as they are. They come back when the time is over.") : "";
      const pick = (k, label, options) => (options.length > 1 ? chooser("data-rpick", k, label, options, R[k]) : "");
      const has = new Set(R.every?.map((o) => o.state)), areas = exempt ? [] : [...new Set((R.every || []).map((o) => areaOf(o.raw)).filter(Boolean))].sort((a, b) => a.localeCompare(b, locale()));
      const states = exempt ? [["", T("적용 중", "In effect")], ["over", T("끝남", "Ended")]] : [["", T("전체", "All")], ...["bad", "ask", "wait", "ok", "out"].filter((k) => has.has(k)).map((k) => [k, tx(RESULT[k])])];
      const filters = cve ? `<button type="button" class="rx-chip" data-all="0" aria-pressed="${!R.all}">${T("내 환경에서 탐지됨", "Found here")}</button><button type="button" class="rx-chip" data-all="1" aria-pressed="${!!R.all}">${T("전체", "All")}</button>${pick("severity", T("심각도", "Severity"), SEV.map(([k, t]) => [k, tx(t)]))}${pick("exploit", T("악용 여부", "Attacks"), [["exploited", T("실제 악용 확인", "Used in real attacks")], ["publicly_disclosed", T("수정 전에 공개됨", "Public before the fix")]])}${pick("priority", T("조치 기한", "Deadline"), [["P0", dueText(1)], ["P1", dueText(3)], ["P2", dueText(14)], ["P3", T("30일 이상", "30 days or more")]])}`
        : segment(T("상태", "State"), "data-state", states, R.state || "") + pick("area", T("분야", "Area"), areas.map((a) => [a, a]));
      const line = (o) => { const w = refWords(o); return `<button type="button" class="rx-row is-ref" data-open="${esc(o.id)}" aria-expanded="${st.open === o.id}"><span><span class="rx-t">${esc(w.title)}</span>${w.why ? `<span class="rx-s">${esc(w.why)}</span>` : ""}</span><span class="rx-n">${esc(w.state)}</span>${ic("go")}</button>`; };
      const empty = exempt ? `<div class="rx-empty">${R.state ? T("끝난 예외가 없습니다.", "No exemption has ended.") : T("적용 중인 예외가 없습니다.", "No exemption is in effect.")}</div>` : cve && !R.all && !st.rq ? `<div class="rx-empty">${T("내 환경에서 탐지된 취약점이 없습니다.", "No vulnerability was found in your environment.")}</div>` : nothing();
      const back = st.tab === "vuln" ? "" : `<button type="button" class="rx-back" data-back>${ic("go")}${R.from ? T("조치할 항목", "To fix") : T("표준 기준", "Standards")}</button>`;
      const sync = cve ? `<span class="rx-sync"><em class="rx-said" aria-live="polite">${esc(st.said || "")}</em><button type="button" class="rx-btn" data-job="sync">${T("지금 동기화", "Sync now")}</button></span>` : "";
      return `${back}${hero(esc(title), text, sync)}${wholeEstate()}${st.tab === "vuln" ? vulnSwitch() : ""}<div class="rx-tools rx-reft">${filters}${exempt ? "" : search(cve ? T("CVE, 제품 검색", "Search CVE, product") : T("이름 검색", "Search name"), `${title} ${T("검색", "search")}`, st.rq)}</div>
        ${R.err ? failed() : !R.rows ? skel : split(`<div class="rx-list">${R.rows.map(line).join("") || empty}</div>${pager(R.total, R.page)}`)}`;
    }

    // ---- vulnerabilities ----
    const signals = (n, none) => (n === null || n === undefined ? none : T(`검토할 신호 ${num(n)}개`, `${many(n, "signal")} to review`));
    function vulnTab() {
      if (!st.vv) return referenceView();
      const lens = st.vv === "lens", title = lens ? T("사전 점검", "Early check") : T("처리 기준", "Handling rules");
      const head = hero(title, lens ? T("내 코드에서 아직 CVE로 등록되지 않은 약점을 찾습니다. 발견된 문제의 수가 아닙니다.", "Looks in your code for weaknesses that have no CVE yet. The list does not count problems.") : T("취약점의 심각도와 조치 기한을 정하는 기준입니다.", "How the severity and the deadline of a vulnerability are set.")) + vulnSwitch();
      if (st.err.vuln) return head + failed();
      if (!st.lens) return head + skel;
      if (lens) {
        st.pane = st.lens.lenses.map((l) => ({ id: l.item_id, pane: "lens", raw: l, title: tx(LENS[l.id]) || said(l.title_ko, l.title_en) || l.id, why: tx(LENS_HELP[l.id]?.[0]).replace(/`/g, ""), state: signals(l.live_hypothesis_count, T("점검 전", "Not run yet")) }));
        const tools = (st.lens.analysis_components || []).map((c) => ({ id: `tool:${c.id}`, pane: "tool", raw: c, title: TOOL[c.id]?.[0] || c.id, why: tx(TOOL[c.id]?.[1]) || said(c.purpose_ko, c.purpose), state: c.status === "active" ? T("사용 중", "In use") : T("비교용", "Comparison only") }))
          .concat((st.lens.proof_harnesses || []).map((name) => ({ id: `tool:${name}`, pane: "tool", raw: { id: name }, title: name, why: T("찾은 약점을 격리된 환경에서 재현합니다.", "Reproduces a weakness in an isolated environment."), state: "" })));
        const checks = st.pane;
        st.pane = checks.concat(tools);
        return head + split(`${box(checks, "book")}${tools.length ? `<h3 class="rx-h">${T("분석 도구", "Analysis tools")}</h3>${box(tools, "ops")}` : ""}`);
      }
      const policies = st.lens.policy_docs.map((x) => ({ id: x.id, pane: "policy", raw: x, title: tx(POLICY[x.id]?.[0]) || said(x.title_ko) || x.id, why: tx(POLICY[x.id]?.[1]) || said(x.summary_ko), state: "" }));
      const stages = st.lens.confidence_ladder.stages.map((x) => ({ id: `stage:${x.stage}`, pane: "stage", raw: x, title: tx(STAGE[x.stage]?.[0]) || said(x.label_ko) || x.stage, state: x.count === null ? T("측정 전", "Not measured") : T(`${num(x.count)}개`, num(x.count)) }));
      st.pane = policies.concat(stages);
      return head + split(`${box(policies, "book")}<h3 class="rx-h">${T("취약점을 확정하는 단계", "How a vulnerability is confirmed")}</h3>${box(stages, "log")}`);
    }

    // ---- Azure recommendations ----
    const BUCKET = { active: ["처리 전", "Open"], completed: ["완료", "Done"], postponed: ["미룸", "Later"], dismissed: ["제외", "Left out"] };
    const advTitle = (i) => said(String(i.action_label_ko || "").replace(/ · /g, ", ").replace(/ PR( 생성)?$/, ""), i.action_label_en) || said(i.title_ko, i.title_en) || i.id;
    const advWhy = (i) => (said(String(i.title_ko || "").replace(/^\[은퇴\]\s*/, ""), i.title_en) || "").replace(/^\[Retirement\]\s*/i, "");
    const ADV_SORT = {
      n: (a, b) => b.active_count - a.active_count, up: (a, b) => b.potential_score_increase_pct - a.potential_score_increase_pct, low: (a, b) => a.completion_pct - b.completion_pct,
      usd: (a, b) => (b.total_yearly_savings_usd || 0) - (a.total_yearly_savings_usd || 0), "": (a, b) => rank[a.impact] - rank[b.impact] || b.potential_score_increase_pct - a.potential_score_increase_pct,
    };
    function adviceTab() {
      const title = T("Azure 권장 조치", "Azure recommendations");
      if (st.err.adv) return hero(title) + failed();
      if (!st.adv) return waiting(title);
      const f = st.f, q = (f.q || "").trim().toLowerCase(), ov = st.ov, bucket = f.done || "active";
      const events = (ov.service_health_events || []).map((e) => ({ id: `ev:${e.event_id}`, pane: "event", raw: e, title: e.title.replace(/^Active - /, ""), why: `${tx(EVENT[e.event_type]) || said(e.type_label_ko, e.event_type)}, ${T(`${dayOf(e.impact_start_time)}${Date.parse(e.impact_start_time) > Date.now() ? " 예정" : "부터"}`, `${Date.parse(e.impact_start_time) > Date.now() ? "planned for" : "since"} ${dayOf(e.impact_start_time)}`)}`, state: "" }));
      const all = st.adv.map((i) => ({ id: i.id, pane: "adv", adv: i, title: advTitle(i), why: advWhy(i), icon: advIcon(i), state: targets(i, i[`${bucket}_count`]) }));
      const list = all.filter((o) => o.adv[`${bucket}_count`] > 0 && (!f.save || o.adv.pillar === "cost" || o.adv.total_yearly_savings_usd) && (!f.p || o.adv.pillar === f.p) && (!f.i || o.adv.impact === f.i) && (!f.end || o.adv.retirement_date) && (!q || [o.title, o.why, o.state, o.id].join(" ").toLowerCase().includes(q)))
        .sort((a, b) => (ADV_SORT[f.sort || ""] || ADV_SORT[""])(a.adv, b.adv));
      st.pane = events.concat(all);
      const chip = (set, on, label) => `<button type="button" class="rx-chip" data-fset="${set}" aria-pressed="${!!on}">${label}</button>`;
      const pillars = [...ov.pillars].sort((a, b) => a.score_pct - b.score_pct).map((p) => `<button type="button" data-fset="p=${p.pillar}" aria-pressed="${f.p === p.pillar}"><span>${tx(PILLAR[p.pillar]) || esc(said(p.label_ko, p.label_en))}</span><b>${T(`${Math.round(p.score_pct)}점`, Math.round(p.score_pct))}</b><i><u style="width:${Number(p.score_pct)}%"></u></i><small>${T(`제안 ${p.active_recommendations}개`, many(p.active_recommendations, "suggestion"))}</small></button>`).join("");
      const export_ = ["xlsx", "csv", "json"].map((k) => [`href="${ADV}export?format=${k}${k === "xlsx" ? `&lang=${T("ko", "en")}` : ""}" download`, { xlsx: "Excel", csv: "CSV", json: "JSON" }[k] + T(" 받기", "")]);
      const evals = (st.evals || []).map((e) => `<li><b>${esc(e.workload ? `${e.name}, ${e.workload}` : e.name || e.assessment_name || e.id)}</b><span>${esc(EVALUATION[e.framework] ? tx(EVALUATION[e.framework]) : e.framework || "")}</span></li>`).join("");
      return hero(title, T(`꼭 고쳐야 하는 문제가 아니라 더 좋게 만드는 제안입니다. 전체 점수는 ${Math.round(ov.overall_score_pct)}점입니다.`, `Ways to improve, not problems that must be fixed. The overall score is ${Math.round(ov.overall_score_pct)} of 100.`), menu(export_)) + wholeEstate()
        + `<div class="rx-pill" role="group" aria-label="${T("분야별 점수", "Score by area")}">${pillars}</div>`
        + split(`${events.length ? `<h3 class="rx-h">${T("Azure 공지", "Azure notices")}</h3>${box(events, "log")}` : ""}<h3 class="rx-h">${T("제안 목록", "Suggestions")}</h3>
        <div class="rx-tools rx-reft"><span class="rx-seg" role="group" aria-label="${T("처리 상태", "State")}">${Object.entries(BUCKET).map(([k, t]) => [k === "active" ? "" : k, tx(t)]).map(([k, t]) => `<button type="button" data-fset="done=${k}" aria-pressed="${(f.done || "") === k}">${t}</button>`).join("")}</span>${pickFilter("i", T("효과", "Effect"), [["high", T("큼", "Large")], ["medium", T("보통", "Medium")], ["low", T("작음", "Small")]])}${pickFilter("sort", T("효과가 큰 순", "Largest effect first"), [["n", T("대상이 많은 순", "Most resources first")], ["up", T("점수가 많이 오르는 순", "Highest score gain first")], ["low", T("충족률이 낮은 순", "Lowest completion first")], ["usd", T("절감액이 큰 순", "Largest savings first")]])}${chip("save=1", f.save, T("비용 절감", "Saves money"))}${chip("end=1", f.end, T("지원 종료 예정", "Support ends"))}${nameSearch(T("권장 조치 검색", "Search the recommendations"), f.q)}</div>${box(list, "book")}
        <h3 class="rx-h">${T("워크로드 평가", "Workload assessments")}</h3>${evals ? `<ul class="rx-res is-box">${evals}</ul>` : `<div class="rx-list"><div class="rx-empty">${T("아직 평가한 워크로드가 없습니다.", "No workload has been assessed yet.")}</div></div>`}
        ${st.form === "eval" ? evalForm() : `<div class="rx-ask"><button type="button" class="rx-btn" data-form="eval">${T("평가 시작", "Start an assessment")}</button></div>`}`);
    }
    const EVALUATION = { "azure-wara": ["신뢰성", "Reliability"], "azure-waf": ["아키텍처", "Architecture"], "azure-mcsb": ["보안", "Security"], "azure-caf": ["클라우드 도입", "Cloud adoption"], finops: ["비용 관리", "Cost management"] };
    const evalForm = () => `<form class="rx-form is-box" data-send="assess"><label>${T("워크로드 이름", "Workload name")}<input name="workload" required maxlength="80" autocomplete="off"></label><label>${T("평가 기준", "Standard")}<select name="framework">${Object.entries(EVALUATION).map(([k, t]) => option(k, tx(t), "azure-wara")).join("")}</select></label><div class="rx-ask"><button type="submit" class="rx-btn is-main">${T("시작", "Start")}</button><button type="button" class="rx-btn" data-form="">${T("취소", "Cancel")}</button></div><p class="rx-said" aria-live="polite"></p></form>`;
