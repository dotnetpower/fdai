// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    // All detection rules: services on the left, a dense table with filters and page numbers on the right.
    const USE = [["all", ["전체", "All"]], ["on", ["켜짐", "On"]], ["bad", ["조치 필요", "To fix"]], ["off", ["꺼짐", "Off"]], ["ref", ["검사 안 함", "Not checked"]]];
    const sourceName = (x) => (x.src === "kube_bench" ? T("CIS 쿠버네티스", "CIS Kubernetes") : x.src === "aks_baseline" ? T("AKS 기준", "AKS baseline") : SOURCE[x.src] || x.src);
    const switchOf = (x, small) => (x?.can ? `<button type="button" role="switch" class="rx-sw${small ? " is-s" : ""}" data-sw="${esc(x.id)}" aria-checked="${x.on}" aria-label="${esc(ruleName(x))} ${T("사용", "in use")}"><i></i></button>` : `<span class="rx-by">${x?.by ? T("Azure 관리", "In Azure") : ""}</span>`);
    /** The rules that match the filters. `skip` leaves out one filter, to count what each service would show. */
    function matching(skip) {
      const f = st.rf, words = f.q.trim().toLowerCase().split(/\s+/).filter(Boolean);
      return st.ix.rows.filter((x) => (skip === "s" || f.s === "all" || x.s === f.s)
        && (f.use === "all" || (f.use === "on" ? x.can && x.on : x.st === f.use) || (st.keep?.has(x.id) && f.use !== "ref"))
        && (!f.sev || x.sev === f.sev) && (!f.p || x.p === f.p) && (!f.m || (x.can && x.m === f.m)) && (!f.src || sourceName(x) === f.src)
        && (!f.d || skip || f.s !== "k8s" || x.d?.includes(f.d)) && (f.dead || !x.dead || x.st !== "ref") && words.every((w) => x.hay.includes(w)));
    }
    function rulesTab() {
      if (st.log) return changesView();
      const title = T("탐지 규칙", "Detection rules");
      if (st.err.index && !st.ix) return hero(title) + failed();
      if (!st.ix) return waiting(title);
      const f = st.rf, wide = matching("s"), per = {}, order = { bad: 0, ok: 1, none: 2, off: 3, ref: 3 };
      wide.forEach((x) => { per[x.s] = (per[x.s] || 0) + 1; });
      const hit = matching().sort((a, b) => order[a.base] - order[b.base] || rank[a.sev] - rank[b.sev] || ruleName(a).localeCompare(ruleName(b), locale()));
      f.page = Math.min(f.page, Math.max(1, Math.ceil(hit.length / PAGE)));
      st.shown = hit.slice((f.page - 1) * PAGE, f.page * PAGE).map((x) => ({ id: x.id, kind: x.can ? "rule" : "cat", title: ruleName(x), x }));
      const pick = (k, label, options) => chooser("data-pick", k, label, options, f[k]);
      const side = (k, name, icon, n) => `<button type="button" data-svc="${k}" aria-pressed="${f.s === k}">${icon ? pic(`/azure-icons/${icon}.svg`) : ic(k === "proc" ? "book" : k === "all" ? "log" : "ops")}<span>${name}</span><em>${st.ix.whole ? num(n) : ""}</em></button>`;
      const services = [...SERVICES.map(([k, name, icon]) => [k, name, icon]), ["proc", SERVICE.proc], ["etc", SERVICE.etc]].filter(([k]) => per[k] || f.s === k);
      const line = (o) => {
        const x = o.x, detail = f.s === "proc" && o.title !== plainName(x.n) ? plainName(x.n).split(" - ").slice(1).join(" - ") : "";
        return `<div class="rx-line"><button type="button" class="rx-tr is-${x.st}" data-open="${esc(o.id)}" aria-expanded="${st.open === o.id}"><span class="rx-rn"><b title="${esc(x.n)}">${esc(o.title)}</b>${detail ? `<small>${esc(detail)}</small>` : ""}${x.dead ? `<u>${T("지원 종료", "Retired")}</u>` : ""}${x.v?.length > 1 ? `<u>${T(`버전 ${x.v.length}개`, many(x.v.length, "version"))}</u>` : ""}</span><span>${tx(TOPIC[x.p])}</span><span>${esc(sourceName(x))}</span><span class="rx-st">${tx(LIVE[x.st])}</span></button>${switchOf(x)}</div>`;
      };
      const empty = f.use === "off" ? T("꺼진 규칙이 없습니다.", "No rule is off.") : T("조건에 맞는 규칙이 없습니다.", "No rule matches these filters.");
      return hero(title, T("숫자는 규칙의 수입니다. 발견된 문제의 수가 아닙니다.", "The numbers count rules, not problems."), `<button type="button" class="rx-btn" data-log="1">${T("변경 기록", "Change log")}</button>${menu([['data-csv="rules"', T("CSV 받기", "Download CSV")], ['data-job="jsonl"', T("JSONL 받기", "Download JSONL")], ['data-job="brief"', T("요약 복사", "Copy summary")], ['data-job="print"', T("인쇄", "Print")]])}`)
        + `${bar(segment(T("사용 상태", "Use"), "data-use", USE.map(([k, t]) => [k, tx(t)]), f.use), search(T("규칙, 서비스, ID 검색", "Search rule, service, ID"), T("탐지 규칙 검색", "Search detection rules"), f.q), filterMenu(`${pick("sev", T("심각도", "Severity"), SEV.map(([k, t]) => [k, tx(t)]))}${pick("p", T("점검 내용", "Topic"), Object.entries(TOPIC).map(([k, t]) => [k, tx(t)]))}${pick("src", T("출처", "Source"), [...new Set(st.ix.rows.map(sourceName))].sort().map((v) => [v, v]))}${pick("m", T("동작 방식", "Action"), [["fix", T("조치까지 제안", "Suggests a fix")], ["see", T("알림만", "Alert only")]])}<label class="rx-check"><input type="checkbox" data-dead${f.dead ? " checked" : ""}>${T("지원 종료 포함", "Include retired")}</label>`, [f.sev, f.p, f.src, f.m, f.dead]))}
        <div class="rx-cat${st.open ? " is-open" : ""}"><div class="rx-side" role="group" aria-label="${T("서비스", "Service")}">${side("all", T("모든 서비스", "All services"), "", wide.length)}${services.map(([k, name, icon]) => side(k, tx(name), icon, per[k] || 0)).join("")}</div>
        <div>${f.s === "k8s" ? `<div class="rx-tools rx-dist">${[["", ["모든 배포판", "All distributions"]], ...DISTRO.filter(([d]) => st.ix.rows.some((x) => x.d?.includes(d)))].map(([k, t]) => `<button type="button" class="rx-chip" data-dist="${k}" aria-pressed="${f.d === k}">${tx(t)}</button>`).join("")}</div>` : ""}
        <div class="rx-list"><div class="rx-line is-head" aria-hidden="true"><div class="rx-th"><span>${T("규칙", "Rule")}</span><span>${T("점검 내용", "Topic")}</span><span>${T("출처", "Source")}</span><span>${T("결과", "Result")}</span></div><span>${T("사용", "On")}</span></div>${st.shown.map(line).join("") || `<div class="rx-empty">${empty}</div>`}</div>${pager(hit.length, f.page)}
        <p class="rx-foot">${st.err.reference ? T("참고용 규칙을 불러오지 못했습니다.", "The reference rules could not be loaded.") : st.ix.whole ? T("내용이 같고 버전만 다른 규칙은 한 줄로 합쳤습니다. '검사 안 함'은 FDAI에 검사 방법이 없는 참고용 규칙이라 켤 수 없습니다.", "Rules that differ only by version share one line. \"Not checked\" marks reference rules that FDAI has no check for, so they cannot be turned on.") : T("참고용 규칙을 불러오는 중입니다.", "Loading the reference rules.")}</p></div>${aside()}</div>`;
    }

    // ---- who switched what ----
    const onOff = (v) => (v ? T("켬", "On") : T("끔", "Off"));
    const changedRule = (e) => { const x = byId(e.rule_id); return x ? ruleName(x) : tx(NAME[e.rule_id]) || said(e.title_ko, e.title_en) || e.rule_id; };
    const person = (e) => e.actor_name || personName(e, "actor_id") || T("알 수 없음", "Unknown");
    async function loadChanges(more) {
      const log = st.log, run = (log.run = (log.run || 0) + 1);
      try {
        const d = await read(`${GOV}rules/changes?limit=100${more && log.cursor ? `&before=${encodeURIComponent(log.cursor)}` : ""}`);
        if (st.log !== log || run !== log.run) return;
        Object.assign(log, { rows: more ? log.rows.concat(d.changes) : d.changes, cursor: d.cursor, more: d.has_more, err: null });
      } catch (e) { log.err = e; }
      if (st.log === log) redraw("rules");
    }
    const shownChanges = () => { const q = (st.log.q || "").trim().toLowerCase(); return (st.log.rows || []).filter((e) => !q || [changedRule(e), e.rule_id, e.actor_name, e.actor_id].join(" ").toLowerCase().includes(q)); };
    function changesView() {
      const log = st.log, rows = shownChanges();
      const list = log.err && !log.rows ? failed() : !log.rows ? skel : `<div class="rx-list rx-logs">${rows.length ? `<div class="rx-lr is-head" aria-hidden="true"><span>${T("시각", "Time")}</span><span>${T("바꾼 사람", "Changed by")}</span><span>${T("규칙", "Rule")}</span><span>${T("변경", "Change")}</span></div>${rows.map((e) => `<div class="rx-lr"><span>${when(e.at_ms)}</span><span><b>${esc(person(e))}</b></span><button type="button" data-rule="${esc(e.rule_id)}">${esc(changedRule(e))}</button><span>${onOff(e.before)} → ${onOff(e.after)}</span></div>`).join("")}` : `<div class="rx-empty">${log.q ? nothing() : T("아직 변경이 없습니다.", "Nothing has been changed yet.")}</div>`}${log.more ? `<button type="button" class="rx-more" data-job="changes">${T("이전 기록 더 보기", "Show older changes")}</button>` : ""}</div>`;
      return `<button type="button" class="rx-back" data-log="">${ic("go")}${T("탐지 규칙", "Detection rules")}</button>${hero(T("변경 기록", "Change log"), T("규칙을 켜거나 끈 사람과 시각입니다. 이 화면에서 고치거나 지울 수 없습니다.", "Who turned a rule on or off, and when. Nothing here can be edited or deleted."), `<button type="button" class="rx-btn" data-csv="log"${rows.length ? "" : " disabled"}>${T("CSV 받기", "Download CSV")}</button>`)}
        <div class="rx-tools rx-reft">${search(T("규칙, 사람 검색", "Search rule, person"), T("변경 기록 검색", "Search the change log"), log.q)}</div>${list}`;
    }
