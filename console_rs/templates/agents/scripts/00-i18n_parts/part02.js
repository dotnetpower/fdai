// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

  function translateOwnsList(raw) {
    let s = String(raw || "").trim();
    let suffix = "";
    const moreMatch = s.match(/^(.*?)\s+외\s+(\d+)(?:종|개)$/);
    if (moreMatch) {
      s = moreMatch[1].trim();
      suffix = ` +${moreMatch[2]} more`;
    }
    const items = s
      .split(/\s*,\s*/)
      .filter(Boolean)
      .map((part) => tr(part));
    return items.join(", ") + suffix;
  }

  const AGENTS_RULES = [
    // Side panels
    [/^([A-Z][a-z]+) · ([^()]+) \((.+)\)$/, (_, a, role, who) => `${a} · ${tr(role)} (${tr(who)})`],
    [/^([\d,]+)(?:건|개)? \(전체 기록의 ([\d.]+)%\)$/, (_, n, p) => `${n} (${p}% of all records)`],
    [/^허용 에이전트 \((\d+)\) · 누르면 목록을 걸러 봅니다$/, (_, n) => `Allowed agents (${n}) · select one to filter the list`],
    [/^참여 에이전트 \((\d+)\) · 관련 도구$/, (_, n) => `Participating agents (${n}) · related tools`],
    [/^포함 실행 작업 \((\d+)\)$/, (_, n) => `Included actions (${n})`],
    [/^연계 워크플로 \((\d+)\)$/, (_, n) => `Linked workflows (${n})`],
    [/^최근 7일 ([\d,]+)건$/, (_, n) => `${n} in the last 7 days`],
    [/^누적 ([\d,]+)건$/, (_, n) => `${n} in total`],
    [/^누적 기록 ([\d,]+)건 · (.+)$/, (_, n, rest) => `${n} records in total · ${tr(rest)}`],
    [/^([\d,]+)건 확인 필요$/, (_, n) => `${n} to check`],
    [/^([^\s]+) 점검에서 규칙 위반을 찾았습니다\. 어긴 규칙: (.+)\.$/, (_, t, r) => `The check of ${tr(t)} found a rule violation. Rule broken: ${tr(r)}.`],
    [/^(.+) 에이전트가 (.+) 대상으로 '(.+)' 작업을 처리했습니다 \((.+)\)\.$/, (_, a, t, act, res) => `${a} handled "${tr(act)}" on ${tr(t)} (${tr(res)}).`],
    [/^감사 해시: (.+)$/, (_, h) => `Audit hash: ${h}`],
    [/^([A-Za-z]+)\((.+?)\) · (.+) 소속\. (.+)$/, (_, a, role, br, desc) => `${a} (${tr(role)}) · ${tr(br)}. ${tr(desc)}`],
    [/^(.+) → (.+) → 플랫폼 관리자 \((.+)\)$/, (_, a, b, sla) => `${tr(a)} → ${tr(b)} → Platform admin (${tr(sla)})`],
    [/^· (.+)$/, (_, rest) => `· ${tr(rest)}`],
    [/^(\d+)\. ([A-Za-z]+) 주 · 백업 담당자 배정 확인$/, (_, n, a) => `${n}. Check the main and backup owners of ${a}`],
    [/^([A-Za-z]+) 담당 체계 양호$/, (_, a) => `${a} ownership is in good order`],
    [/^([A-Za-z]+) 담당 체계 보완 권장 \((\d+)건\)$/, (_, a, n) => `${a} ownership needs work (${n})`],

    // Rust API (src/repos/agents.rs & src/domains/agents.rs)
    [/^최근 7일 활동 (\d[\d,]*)건$/, (_, n) => `${n} events in last 7d`],
    [/^Azure 인벤토리 고속 동기화 완료 \(([^,]+), 관측 (\d[\d,]*)건 \/ 누적 (\d[\d,]*)건\)$/,
      (_, lane, obs, tot) => `Azure inventory fast sync completed (${tr(lane)}, observed ${obs} / total ${tot})`],
    [/^OPA 규칙 전수 평가 완료 \(리소스 (\d[\d,]*)건 스캔 · 탐지 (\d[\d,]*)건\)$/,
      (_, scanned, open) => `Full OPA rule evaluation completed (${scanned} resources scanned · ${open} findings)`],
    [/^Azure Monitor 메트릭 관측 완료 \(대상 (\d[\d,]*)\/(\d[\d,]*)건 응답\)$/,
      (_, ok, probed) => `Azure Monitor metrics observed (${ok}/${probed} targets responded)`],
    [/^Azure 활동 로그 수집 완료 \((\d[\d,]*)건\)$/,
      (_, evs) => `Azure activity logs collected (${evs} events)`],
    [/^인벤토리 관측 캠페인 동기화 완료 \((\d[\d,]*)건\)$/,
      (_, obs) => `Inventory observation campaign synced (${obs} resources)`],
    [/^(.+) 관측 캠페인 완료 \(상태: ([^,]+), 커버리지: ([^)]+)\)$/,
      (_, dom, st, cov) => `${tr(dom)} observation campaign completed (status: ${tr(st)}, coverage: ${tr(cov)})`],
    [/^관측 캠페인 \(([^)]+)\)$/, (_, dom) => `Observation campaign (${tr(dom)})`],

    // Counts, pills, headers, badges
    [/^(\d[\d,]*) \/ (\d[\d,]*) 표시$/, (_, a, b) => `Showing ${a} / ${b}`],
    [/^(\d[\d,]*) \/ (\d[\d,]*)건 표시$/, (_, a, b) => `Showing ${a} / ${b}`],
    [/^(\d[\d,]*) \/ (\d[\d,]*)개 표시$/, (_, a, b) => `Showing ${a} / ${b}`],
    [/^(\d[\d,]*) \/ (\d[\d,]*)개 표시 \(전체 (\d[\d,]*)개\)$/, (_, a, b, c) => `Showing ${a} / ${b} (${c} total)`],
    [/^(\d[\d,]*) \/ (\d[\d,]*)건 표시 \(전체 (\d[\d,]*)건\)$/, (_, a, b, c) => `Showing ${a} / ${b} (${c} total)`],
    [/^FDAI 에이전트 \((\d[\d,]*)\)$/, (_, n) => `Pantheon (${n})`],
    [/^임시 변경 (\d[\d,]*)건$/, (_, n) => `${n} draft change${n === "1" ? "" : "s"}`],
    [/^수정 미리보기 (\d[\d,]*)건$/, (_, n) => `${n} draft edit${n === "1" ? "" : "s"}`],
    [/^(\d[\d,]*) \/ (\d[\d,]*) 완료$/, (_, a, b) => `${a} / ${b} done`],
    [/^리비전 #(\d+)$/, (_, n) => `Revision #${n}`],
    [/^버전 (\d+)$/, (_, n) => `Version ${n}`],
    [/^로컬 확인 (.+)$/, (_, r) => `Local check ${r}`],
    [/^마지막 기록: (.+) \((.+)\)$/, (_, t, r) => `Last saved: ${tr(t)} (${tr(r)})`],
    [/^마지막 기록: (.+)$/, (_, t) => `Last saved: ${tr(t)}`],
    [/^작업 묶음: 전체 \((\d[\d,]*)\)$/, (_, n) => `Trajectories: All (${n})`],
    [/^카테고리: 전체 \((\d[\d,]*)\)$/, (_, n) => `Category: All (${n})`],
    [/^에이전트: 전체 \(15명\)$/, () => "Agent: All (15)"],
    [/^활성 에이전트 · 작업 중 \/ 감시 중 \((\d+)\)$/, (_, n) => `Active Agents · Working / Watching (${n})`],
    [/^대기 · 미확인 에이전트 \((\d+)\)$/, (_, n) => `Idle / Unconfirmed Agents (${n})`],
    [/^펼치기 \((\d+)\)$/, (_, n) => `Expand (${n})`],
    [/^필터 (\d+)개 해제 ×$/, (_, n) => `Clear ${n} filter${n === "1" ? "" : "s"} ×`],
    [/^(.+) 필터 해제 ×$/, (_, lbl) => `Clear ${tr(lbl)} filter ×`],
    [/^더 보기 \(\+(\d+)개 묶음 · 남은 (\d+)개\)$/, (_, step, rem) => `Show more (+${step} groups · ${rem} left)`],
    [/^더 보기 \(\+(\d+)건 · 남은 (\d+)건\)$/, (_, step, rem) => `Show more (+${step} · ${rem} left)`],
    [/^나머지 (\d+)건 펼치기$/, (_, n) => `Expand remaining ${n}`],
    [/^외 (\d+)건$/, (_, n) => `+${n} more`],
    [/^\s*외 (\d+)종$/, (_, n) => ` +${n} more`],
    [/^\s*외 (\d+)개$/, (_, n) => ` +${n} more`],
    [/^세부 구조 \((\d+)건\)$/, (_, n) => `Structure (${n} items)`],
    [/^기록된 원장 필드 \((\d+)개 항목\)$/, (_, n) => `Recorded Ledger Fields (${n} items)`],
    [/^단일 소유 리소스 유형 \((\d+) \/ 38종\)$/, (_, n) => `Sole-Owned Resource Types (${n} / 38)`],
    [/^담당 리소스 유형 \((\d+)\)$/, (_, n) => `Owned Resource Types (${n})`],
    [/^전담 영역 (\d+)종$/, (_, n) => `${n} owned types`],
    [/^허용 에이전트 \((\d+) · 클릭 시 필터\)$/, (_, n) => `Allowed Agents (${n} · click to filter)`],
    [/^허용 에이전트 \((\d+)명\): (.+)$/, (_, n, list) => `Allowed Agents (${n}): ${list}`],
    [/^허용: (.+) · 권한 상승: 해당 없음$/, (_, list) => `Allowed: ${list} · Promotion: N/A`],
    [/^참여 에이전트 \((\d+) · 클릭 시 이동\)$/, (_, n) => `Participating Agents (${n} · click to open)`],
    [/^참여 에이전트 (\d+)명$/, (_, n) => `${n} participating agent${n === "1" ? "" : "s"}`],
    [/^참여 에이전트 (.+) · (\d+)개 관측 원천 동기화$/,
      (_, ags, n) => `Agents ${ags} · ${n} observation source${n === "1" ? "" : "s"} synced`],
    [/^최근 실측 사건 \(Top (\d+)\)$/, (_, n) => `Recent Live Events (Top ${n})`],
    [/^동일 유형 실행 이력 \((\d+)건\)$/, (_, n) => `Same-type runs (${n})`],
    [/^(\d+)건 통합$/, (_, n) => `${n} grouped`],
    [/^(\d+)개 묶음 · (\d+)건$/, (_, g, c) => `${g} groups · ${c} runs`],
    [/^\s*\(유형별 (\d+)개 묶음\)$/, (_, n) => ` (${n} grouped by type)`],
    [/^\s*· 단독 관측 (\d+)건 포함$/, (_, n) => ` · incl. ${n} standalone`],
    [/^\s*· 리소스 (\d+)개$/, (_, n) => ` · ${n} resources`],
    [/^\s*· DB 응답 (\d+)ms$/, (_, n) => ` · DB ${n}ms`],
    [/^\s*· 새 기록 \+([\d,]+)건$/, (_, n) => ` · +${n} new`],
    [/^\s*· 부분 관측\((\d+)\/(\d+)명 확인\)$/, (_, a, b) => ` · partial (${a}/${b} observed)`],
    [/^\s*\[구독 범위: ([^\]]+)\]$/, (_, s) => ` [Subscription: ${s}]`],
    [/^\[구독: ([^\]]+)\] (.+)$/, (_, v, rest) => `[Sub: ${v}] ${tr(rest)}`],

    // Live / SSE / Sync status lines
    [/^Live · 미측정 \((.+)\)$/, (_, d) => `Live · Not measured (${tr(d)})`],
    [/^Live · (.+) · 권한 상승: 해당 없음$/, (_, d) => `Live · ${tr(d)} · Promotion: N/A`],
    [/^Live · (.+) · 실행 권한 부여: 0건$/, (_, d) => `Live · ${tr(d)} · Execution grants: 0`],
    [/^Live · (.+)$/, (_, d) => `Live · ${tr(d)}`],
    [/^미측정 \((.+)\)$/, (_, r) => `Not measured (${tr(r)})`],
    [/^실측 연결됨 \(누적 ([\d,]+)건\)$/, (_, n) => `Live connected (${n} total)`],
    [/^실측 연결 · 워크플로 (\d+) · 실행 작업 (\d+)$/, (_, w, a) => `Live connected · ${w} workflows · ${a} action types`],
    [/^실측 연결됨 · 선언 (\d+)건 · 변경 수반 (\d+)건 · 실행 권한 부여: 0건$/,
      (_, c, m) => `Live connected · ${c} declared · ${m} mutating · Execution grants: 0`],
    [/^실측 ([\d,]+)건$/, (_, n) => `${n} live records`],
    [/^최근 활성 에이전트 없음\(전체 대기([^)]*)\) · 노드를 클릭해 역할과 최근 기록을 확인하세요\.$/,
      (_, partial) => `No recently active agents (all idle${tr(partial)}) · Click a node to inspect role and recent history.`],
    [/^(.+) · 누적 ([\d,]+)건 \((.+)\)$/, (_, h, n, m) => `${tr(h)} · ${n} total (${tr(m)})`],
    [/^누적 관측 ([\d,]+)건 · (.+) · (.+)$/, (_, n, act, mode) => `${n} observed · ${tr(act)} · ${tr(mode)}`],
    [/^누적 관측 ([\d,]+)건$/, (_, n) => `${n} observed total`],
    [/^직접 ([\d,]+)건 · 귀속 ([\d,]+)건$/, (_, d, a) => `${d} direct · ${a} attributed`],
    [/^최근 관측 ([\d,]+)건 · (.+)$/, (_, n, lbl) => `${n} recent · ${tr(lbl)}`],
    [/^최근 관측: (.+)$/, (_, s) => `Last observed: ${tr(s)}`],
    [/^최근\s+(\d{4})년\s+(\d{1,2})월\s+(\d{1,2})일(?:\s+([0-9:]+))?$/,
      (_, y, m, d, t) => `Last ${fmtEnMonthDay(m, d)}, ${y}${t ? ` ${t}` : ""}`],
    [/^최근\s+(\d{1,2})월\s+(\d{1,2})일\s+([0-9:]+)$/,
      (_, m, d, t) => `Last ${fmtEnMonthDay(m, d)} ${t}`],
    [/^최근\s+(\d{1,2})월\s+(\d{1,2})일$/, (_, m, d) => `Last ${fmtEnMonthDay(m, d)}`],
    [/^최근 (.+) · (.+)$/, (_, rel, clk) => `Last ${tr(rel)} · ${tr(clk)}`],
    [/^최근 ([0-9:.-]+)$/, (_, clk) => `Last ${clk}`],
    [/^(\d{4})년\s+(\d{1,2})월\s+(\d{1,2})일(?:\s+([0-9:]+))?(.*)$/,
      (_, y, m, d, t, rest) => `${fmtEnMonthDay(m, d)}, ${y}${t ? ` ${t}` : ""}${rest ? tr(rest) : ""}`],
    [/^(\d{1,2})월\s+(\d{1,2})일(?:\s+([0-9:]+))?(.*)$/,
      (_, m, d, t, rest) => `${fmtEnMonthDay(m, d)}${t ? ` ${t}` : ""}${rest ? tr(rest) : ""}`],
    [/^SSE 재연결 시도 중 \((\d+)\/3\)$/, (_, n) => `SSE reconnecting (${n}/3)`],
    [/^재연결 시도 중 \((\d+)\/3\)$/, (_, n) => `Reconnecting (${n}/3)`],
    [/^지연 \((.+)\)$/, (_, a) => `Delayed (${tr(a)})`],
    [/^실시간 감시 중 · (.+)$/, (_, rest) => `Live watching · ${tr(rest)}`],
    [/^실시간 동기화 중 · (.+)$/, (_, rest) => `Live syncing · ${tr(rest)}`],
    [/^최근 스캔 (\d+)회$/, (_, n) => `${n} recent scans`],
    [/^연속 감시 #([\d,]+)$/, (_, n) => `Continuous Watch #${n}`],
    [/^변경 \+?(\d+)건 \(([^)]+)\)$/, (_, n, d) => `${n} change${n === "1" ? "" : "s"} (${d})`],
    [/^변경 \+?(\d+)건$/, (_, n) => `${n} change${n === "1" ? "" : "s"}`],
    [/^리소스 ([\d,]+)건 스캔 · (.+)$/, (_, n, rest) => `${n} resources scanned · ${tr(rest)}`],
    [/^구독 (\d+)개 · 리소스 ([\d,]+)건 관측 · (.+)$/, (_, s, r, rest) => `${s} sub${s === "1" ? "" : "s"} · ${r} resources observed · ${tr(rest)}`],
    [/^(.+) · ([\d,]+)건 · (변화 0|변경 \+\d+건)(?: · (.+))?$/,
      (_, age, cnt, delta, dur) => `${tr(age)} · ${cnt} res · ${tr(delta)}${dur ? ` · ${dur}` : ""}`],
    [/^(ARG 심층|ARM 고속) #([^\s]+) · ([0-9:]+) · 관측 ([\d,]+)건 · (변화 0|변경 \d+건)(.*)$/,
      (_, lane, seq, clk, cnt, delta, dur) => `${tr(lane)} #${seq} · ${clk} · ${cnt} observed · ${tr(delta)}${dur}`],
    [/^(.+) · 동기화 (.+) \(([^)]+)\)(.*)$/,
      (_, tot, age, clk, lat) => `${tr(tot)} · Synced ${tr(age)} (${clk})${tr(lat)}`],
    [/^보기: (.+) · 동기화 (.+)$/, (_, v, ts) => `View: ${tr(v)} · Synced ${ts}`],
    [/^(.+) 보기를 표시합니다\.$/, (_, v) => `Switched to ${tr(v)} view.`],
    [/^백엔드 API 응답 오류\(([^)]+)\)로 실측을 불러오지 못했습니다\.$/,
      (_, code) => `Failed to load live data due to backend API error (${code}).`],

    // Lead summaries & Pantheon invariant bar
    [/^\(작업 (\d+) · 감시 (\d+)\) · 최다 활동\s*$/, (_, w, wa) => `(Working ${w} · Watching ${wa}) · Most active `],
    [/^\(작업 (\d+) · 감시 (\d+)\)(.*) · 노드를 클릭해 상세 확인$/,
      (_, w, wa, partial) => `(Working ${w} · Watching ${wa})${tr(partial)} · Click a node for details`],
    [/^최근 활성 에이전트 없음\(전체 대기([^)]*)\) · 노드를 클릭해 역할과 최근 기록을 확인하세요\.$/,
      (_, partial) => `No recently active agents (all idle${tr(partial)}) · Click a node to inspect role and recent history.`],
    [/^최근 7일 동안 이벤트 ([\d,]+)건을 확인했고, 기록할 조치는 없었습니다\.$/,
      (_, n) => `Handled ${n} events in the last 7 days. None needed a recorded action.`],
    [/^승인\(Var\) ≠ 실행\(Thor\) · 38종 전담 · 24h 활성 (\d+)명(?: · 최신 (.+))?$/,
      (_, w, rel) => `Approver (Var) ≠ Executor (Thor) · 38 types · ${w} active (24h)${rel ? ` · Latest ${tr(rel)}` : ""}`],
    [/^검색 일치: (.+) \((\d+)명\)$/, (_, names, n) => `Matched: ${names} (${n})`],
    [/^"([^"]+)"와 일치하는 담당 영역·에이전트가 없습니다\.?\s*$/,
      (_, q) => `No owned resource types or agents match "${q}". `],

    // Agent cards, roster, drawers, tooltips
    [/^([A-Za-z]+) \(([^)]+)\) 담당자 인라인 수정 미리보기$/,
      (_, name, role) => `${name} (${tr(role)}) inline stewardship edit preview`],
    [/^([A-Za-z]+) · ([^(]+) \(주: ([^)]+)\)$/,
      (_, name, role, prim) => `${name} · ${tr(role.trim())} (Primary: ${tr(prim)})`],
    [/^([A-Za-z]+) · (.+) 상세 보기$/, (_, name, role) => `View ${name} · ${tr(role)} details`],
    [/^([A-Za-z]+) · (.+) \(([^)]+)\)$/, (_, name, role, st) => `${name} · ${tr(role)} (${tr(st)})`],
    [/^([A-Za-z]+) \(([^)]+)\) 단계로 이동$/, (_, name, role) => `Jump to ${name} (${tr(role)}) step`],
    [/^([A-Za-z]+) \(([^)]+)\)$/, (_, name, role) => `${name} (${tr(role)})`],
    [/^([A-Za-z]+) 고유 링크$/, (_, name) => `${name} deep link`],
    [/^([A-Za-z]+) 역할 구조 링크$/, (_, name) => `${name} hierarchy link`],
    [/^([A-Za-z]+) 작업 이력 보기 →$/, (_, name) => `View ${name} activity →`],
    [/^([A-Za-z]+) 작업 이력 보기$/, (_, name) => `View ${name} activity`],
    [/^([A-Za-z]+) 에이전트 현황 보기$/, (_, name) => `View ${name} status`],
    [/^([A-Za-z]+) 활동 비중$/, (_, name) => `${name} activity share`],
    [/^([A-Za-z]+) 허용 도구만 표시합니다\.$/, (_, name) => `Showing tools allowed for ${name}.`],
    [/^([A-Za-z]+) 담당자 변경안을 이 브라우저에 저장했습니다\. 서버 설정과 실행 권한은 변경하지 않았습니다\.$/,
      (_, name) => `Saved ${name} stewardship draft in this browser. Server config and execution authority were not changed.`],
    [/^([A-Za-z]+) 담당자 편집 폼을 닫았습니다\.$/, (_, name) => `Closed ${name} stewardship editor.`],
    [/^([A-Za-z]+) 담당자 편집 폼을 열었습니다 \(권한 변경 없음\)\.$/,
      (_, name) => `Opened ${name} stewardship editor (no authority changes).`],
    [/^([A-Za-z]+) 책임 연결 전용 · 담당자 변경은 실행 권한을 부여하지 않으며 거버넌스 변경 제안 미리보기로 기록됩니다\.$/,
      (_, name) => `${name} accountability mapping only · Steward edits grant no execution authority and are recorded as governance proposal previews.`],
    [/^([A-Za-z]+) 교대 확인을 이 브라우저에 저장했습니다\. 서버 운영 이력과 실행 권한은 변경하지 않았습니다\.$/,
      (_, name) => `Saved ${name} handover check in this browser. Server logs and execution authority were not changed.`],
    [/^([A-Za-z]+) 담당 체계 보완 권장 \((\d+)건\)$/,
      (_, name, n) => `${name} stewardship coverage advisory (${n})`],
    [/^([A-Za-z]+) 담당자 현황 확인 대기$/, (_, name) => `${name} stewardship status pending`],
    [/^([A-Za-z]+) 커버리지 양호$/, (_, name) => `${name} coverage healthy`],
    [/^([A-Za-z]+) · 프로젝션 미측정$/, (_, name) => `${name} · Projection not measured`],
    [/^([A-Za-z]+) · (.+) · (인계 준비 완료|검토 진행 중)$/,
      (_, name, rev, st) => `${name} · ${tr(rev)} · ${st === "인계 준비 완료" ? "Ready for handover" : "Review in progress"}`],
    [/^1\. ([A-Za-z]+) 담당자 매핑 확인$/, (_, name) => `1. Verify ${name} steward mapping`],
    [/^전체 FDAI 에이전트 활동 대비 ([A-Za-z]+) 처리 비중 \((.+)\)$/,
      (_, name, val) => `${name} share of total Pantheon activity (${tr(val)})`],
    [/^전체 FDAI 에이전트 활동의 ([0-9.]+)% \(([0-9,]+) \/ ([0-9,]+)건\)를 처리 중입니다\.\s*(.*)$/,
      (_, pct, ev, tot, rest) =>
        `Handling ${pct}% of total Pantheon activity (${ev} / ${tot} events).${rest ? ` ${tr(rest)}` : ""}`],
    [/^보고 상위: (.+)$/, (_, r) => `Reports to: ${tr(r)}`],
    [/^주 담당: (.+) · 백업: (.+)$/, (_, p, b) => `Primary: ${tr(p)} · Backup: ${tr(b)}`],
    [/^([A-Za-z]+) 관할 · 전담 (\d+)종$/, (_, mgr, n) => `${mgr} Jurisdiction · ${n} owned types`],
    [/^([0-9,]+)건 · 최근 (.+) · (\d{1,2})월 (\d{1,2})일 ([0-9:]+)$/,
      (_, cnt, rel, m, d, t) => `${cnt} · Last ${tr(rel)} · ${fmtEnMonthDay(m, d)} ${t}`],
    [/^전담:\s*(.+)$/, (_, owns) => `Owns: ${translateOwnsList(owns)}`],
    [/^(.+) · 전담 (\d+)종$/, (_, br, n) => `${tr(br)} · ${n} owned types`],
    [/^(.+) · 전담: (.+)$/, (_, w, owns) => `${tr(w)} · Owns: ${translateOwnsList(owns)}`],
    [/^Owns:\s*(.+)$/, (_, owns) => `Owns: ${translateOwnsList(owns)}`],
    [/^Target:\s*(.+?)\s+외\s+(\d+)개$/, (_, t, n) => `Target: ${tr(t)} +${n} more`],
    [/^(.+?)\s+\(상위:\s*(.+)\)$/, (_, body, parent) => `${tr(body)} (Reports to: ${tr(parent)})`],
    [/^(.+) · 원본 유형: (.+)$/, (_, ko, raw) => `${tr(ko)} · Raw type: ${raw}`],
    [/^(.+) · 권한 분리\(실행 권한 미부여\) 유지$/, (_, sla) => `${tr(sla)} · Authority separation preserved (no execution grant)`],
    [/^커버리지 경고 (\d+)건 확인 · 백업 지정 필요$/, (_, n) => `${n} coverage warning${n === "1" ? "" : "s"} · Assign backup steward`],

    // Handover filter & CSV toast
    [/^전체 (\d+)개 FDAI 에이전트 담당자 매핑을 표시합니다\.$/,
      (_, n) => `Showing stewardship mappings for all ${n} Pantheon agents.`],
    [/^단독 담당 위험 필터: (\d+) \/ (\d+)명 \(Loki 자율 예외 제외\)$/,
      (_, a, b) => `Single-point risk filter: ${a} / ${b} (excluding Loki autonomous exception)`],
    [/^단독 담당 위험\(Bus-Factor\) (\d+)개 에이전트만 표시합니다 \(Loki 자율 예외 제외\)\.$/,
      (_, n) => `Showing ${n} single-point risk (Bus-Factor) agents (excluding Loki autonomous exception).`],
    [/^백업 완비\(2인 이상\): (\d+) \/ (\d+)명$/, (_, a, b) => `Backup complete (2+): ${a} / ${b}`],
    [/^변경 제안 대기: (\d+) \/ (\d+)명$/, (_, a, b) => `Pending proposals: ${a} / ${b}`],
    [/^표시 (\d+) \/ (\d+)명 · 단독 위험 (\d+)명 · Loki 자율 예외 1명$/,
      (_, a, b, r) => `Showing ${a} / ${b} · ${r} single-point risk · 1 Loki autonomous exception`],
    [/^담당자 매핑 (\d[\d,]*)건을 CSV로 내보냈습니다\.$/, (_, n) => `Exported ${n} stewardship mappings to CSV.`],
    [/^에이전트 작업 로그 (\d[\d,]*)건을 CSV로 내보냈습니다\.$/, (_, n) => `Exported ${n} agent activity logs to CSV.`],
    [/^브라우저에 저장됨 · ([0-9:]+) \((\d+)자\)$/, (_, clk, n) => `Saved in browser · ${clk} (${n} chars)`],
    [/^(\d+)분 내 2차 호출$/, (_, n) => `Secondary escalation within ${n}m`],

    // Activity panel: trajectories, batches, phases, steps, heatmap
    [/^(\d+)단계 · (.+) · (.+) \((.+)\)$/,
      (_, idx, ag, res, act) => `Step ${idx} · ${ag} · ${tr(res)} (${tr(act)})`],
    [/^(\d+)단계 · (.+) · (.+)$/, (_, idx, ag, res) => `Step ${idx} · ${ag} · ${tr(res)}`],
    [/^(\d+)단계 · (.+)$/, (_, n, dur) => `${n} step${n === "1" ? "" : "s"} · ${tr(dur)}`],
    [/^→ ([A-Za-z]+)에서 ([A-Za-z]+)로 인계 · 다음 단계: (.+)$/,
      (_, a, b, next) => `→ Handed off from ${a} to ${b} · Next: ${tr(next)}`],
    [/^([A-Za-z]+)에서 '([^']+)' 작업을 처리했습니다\.$/,
      (_, ag, act) => `${ag} processed '${tr(act)}'.`],
    [/^(.+)에서 (.+) 대상으로 '([^']+)' 작업을 처리했습니다\.(?:\s*현재 실행 모드는 (.+)입니다\.)?$/,
      (_, actor, target, act, mode) =>
        `${tr(actor)} processed '${tr(act)}' on ${tr(target)}.${mode ? ` Current mode: ${tr(mode)}.` : ""}`],
    [/^(.+)가 (.+)에서 '([^']+)' 규칙을 평가해 '([^']+)' 조치를 제안했습니다\.(?:\s*현재 모드는 (.+?)입니다\.)?(?:\s*\((.+)\))?$/,
      (_, ag, tgt, rule, rem, mode, reason) =>
        `${tr(ag)} evaluated rule '${tr(rule)}' on ${tr(tgt)} and proposed '${tr(rem)}'.${mode ? ` Current mode: ${tr(mode)}.` : ""}${reason ? ` (${tr(reason)})` : ""}`],
    [/^(.+?)[이가] (.+) 대상으로 '([^']+)' 규칙을 점검했습니다\.(?:\s*현재 모드는 (.+?)입니다\.)?(?:\s*\((.+)\))?$/,
      (_, ag, tgt, rule, mode, reason) =>
        `${tr(ag)} checked rule '${tr(rule)}' on ${tr(tgt)}.${mode ? ` Current mode: ${tr(mode)}.` : ""}${reason ? ` (${tr(reason)})` : ""}`],
    [/^(.+?)[이가] (.+) 대상으로 '([^']+)' 조치를 준비했습니다\.(?:\s*현재 모드는 (.+?)입니다\.)?(?:\s*\((.+)\))?$/,
      (_, ag, tgt, rem, mode, reason) =>
        `${tr(ag)} prepared '${tr(rem)}' on ${tr(tgt)}.${mode ? ` Current mode: ${tr(mode)}.` : ""}${reason ? ` (${tr(reason)})` : ""}`],
    [/^(.+?)[이가] (.+) 대상으로 '([^']+)' 작업을 처리했습니다\.(?:\s*현재 모드는 (.+?)입니다\.)?(?:\s*\((.+)\))?$/,
      (_, ag, tgt, act, mode, reason) =>
        `${tr(ag)} processed '${tr(act)}' on ${tr(tgt)}.${mode ? ` Current mode: ${tr(mode)}.` : ""}${reason ? ` (${tr(reason)})` : ""}`],
    [/^(.+?)[이가] '([^']+)' 규칙을 평가했습니다 \(특정 리소스 미지정\)\.(?:\s*현재 모드는 (.+?)입니다\.)?(?:\s*\((.+)\))?$/,
      (_, ag, rule, mode, reason) =>
        `${tr(ag)} evaluated rule '${tr(rule)}' (no specific resource).${mode ? ` Current mode: ${tr(mode)}.` : ""}${reason ? ` (${tr(reason)})` : ""}`],
    [/^(.+?)[이가] '([^']+)' 작업을 처리했습니다 \(특정 리소스 미지정\)\.(?:\s*현재 모드는 (.+?)입니다\.)?(?:\s*\((.+)\))?$/,
      (_, ag, act, mode, reason) =>
        `${tr(ag)} processed '${tr(act)}' (no specific resource).${mode ? ` Current mode: ${tr(mode)}.` : ""}${reason ? ` (${tr(reason)})` : ""}`],
    [/^(.+) 협업 경로 · (\d+)단계 감사 기록$/,
      (_, path, n) => `${path} collaboration path · ${n}-step audit trail`],
    [/^출처: 운영 이력 (\d+)건 · 경로 (.+)$/, (_, n, p) => `Source: ${n} audit records · Path ${p}`],
    [/^일괄 평가 · 수집 요약 \((\d+)개 유형 · (\d+)건\)$/, (_, g, t) => `Batch Evaluation & Collection Summary (${g} types · ${t} events)`],
    [/^유형 (\d+)종 · 리소스 (\d+)개$/, (_, g, r) => `${g} types · ${r} resources`],
    [/^총 (\d[\d,]*)건 기록$/, (_, n) => `${n} total records`],
    [/^영향 리소스 (\d+)개 · 심각도 높은 순 정렬$/, (_, n) => `${n} affected resources · Sorted by severity`],
    [/^대상 리소스 (\d+)개 · 작업 유형 (\d+)종$/, (_, r, g) => `${r} target resources · ${g} action types`],
    [/^심각도 분포: (.+) · 영향 리소스 (\d+)개 · 규칙 행을 클릭해 해당 리소스만 필터링하세요\.$/,
      (_, sev, n) => `Severity: ${tr(sev)} · ${n} affected resources · Click a rule row to filter.`],
    [/^영향 리소스 (\d+)개 · 규칙 행을 클릭해 해당 리소스만 필터링하세요\.$/,
      (_, n) => `${n} affected resources · Click a rule row to filter.`],
    [/^심각도: (.+) · 대상 리소스 (\d+)개$/, (_, sev, n) => `Severity: ${tr(sev)} · ${n} target resources`],
    [/^대상 리소스 (\d+)개$/, (_, n) => `${n} target resources`],
    [/^T0 정책 일괄 평가 · (\d+)개 규칙 \/ (\d+)건 탐지$/,
      (_, g, c) => `T0 Policy Batch Evaluation · ${g} rules / ${c} findings`],
    [/^Muninn 온톨로지 일괄 갱신 · 대상 리소스 (\d+)개$/,
      (_, n) => `Muninn Ontology Batch Refresh · ${n} target resources`],
    [/^온톨로지 리소스 그래프 반영 · (\d+)건$/, (_, n) => `Ontology Resource Graph Projection · ${n} records`],
    [/^Azure 관측·수집 일괄 배치 · (\d+)종 \/ (\d+)건$/,
      (_, g, c) => `Azure Observation & Collection Batch · ${g} types / ${c} events`],
    [/^콘솔 설정 변경 감사 이력 · (\d+)건$/, (_, n) => `Console Settings Audit History · ${n} records`],
    [/^관측 캠페인 일괄 완료 \((.+)\)$/, (_, d) => `Observation Campaigns Completed (${tr(d)})`],
    [/^(.+) 일괄 작업 · (\d+)종 \/ (\d+)건$/, (_, ag, g, c) => `${tr(ag)} Batch Work · ${g} types / ${c} events`],
    [/^(.+) \(동일 탐지 ×(\d+)\)$/, (_, s, n) => `${tr(s)} (same finding ×${n})`],
    [/^(.+) \((\d+)단계\)$/, (_, h, n) => `${tr(h)} (${n} steps)`],
    [/^(.+) · 클릭하여 아래 단계 근거 펼치기$/, (_, act) => `${tr(act)} · Click to expand step evidence below`],
    [/^규칙: (.+)$/, (_, r) => `Rule: ${tr(r)}`],
    [/^대상: (.+)$/, (_, t) => `Target: ${tr(t)}`],
    [/^모드: (.+)$/, (_, m) => `Mode: ${tr(m)}`],
    [/^작업 묶음 · (.+)$/, (_, w) => `Trajectory · ${tr(w)}`],
    [/^단일 기록 · (.+)$/, (_, w) => `Single record · ${tr(w)}`],
    [/^동일 시각 기록 \(([^)]+)\)$/, (_, tz) => `Same timestamp (${tz})`],
    [/^([0-9:]+) · 단일 시점$/, (_, clk) => `${clk} · Single point`],
    [/^· 처리 (.+)$/, (_, d) => `· Duration ${tr(d)}`],
    [/^([A-Z0-9]+) 판단$/, (_, tier) => `${tier} evaluation`],
    [/^현재 확인이 필요한 항목이 포함된 작업 (\d+)건이 있으며, 관찰 전용 모드라 실제 리소스는 자동 변경되지 않습니다\.$/,
      (_, n) => `${n} task${n === "1" ? "" : "s"} need attention; Shadow mode is active so real resources are never auto-modified.`],
    [/^현재 확인이 필요한 항목이 포함된 작업 (\d+)건이 있습니다\. 우측에서 단계별 근거를 확인하세요\.$/,
      (_, n) => `${n} task${n === "1" ? "" : "s"} need attention. Inspect step-by-step evidence on the right.`],
    [/^현재 고위험 항목 없이 안정적으로 (\d+)건의 작업이 기록되었으며, 관찰 전용 모드라 실제 리소스는 자동 변경되지 않습니다\.$/,
      (_, n) => `${n} task${n === "1" ? "" : "s"} recorded smoothly with no high-risk items; Shadow mode never auto-modifies real resources.`],
    [/^현재 Sample 표본 시나리오 (\d+)건을 표시 중입니다\. 상단 칩으로 확인이 필요한 작업만 빠르게 추려 볼 수 있습니다\.$/,
      (_, n) => `Showing ${n} Sample scenarios. Use the quick chips to focus on tasks needing attention.`],
    [/^긴급 (\d+)건$/, (_, n) => `${n} critical`],
    [/^높음 (\d+)건$/, (_, n) => `${n} high`],
    [/^높음 위험 (\d+)건 · 승인 대기$/, (_, n) => `${n} high-risk · Approval pending`],
    [/^높음 위험 (\d+)건 포함$/, (_, n) => `Includes ${n} high-risk`],
    [/^높음 (\d+)건 · (.+)$/, (_, n, st) => `${n} high · ${tr(st)}`],
    [/^검토 필요 \((\d+)\)$/, (_, n) => `Needs review (${n})`],
    [/^(\d+)건 관측$/, (_, n) => `${n} observed`],
    [/^(\d+)건 색인$/, (_, n) => `${n} indexed`],
    [/^(\d+)건 판정$/, (_, n) => `${n} judged`],
    [/^(\d+)건 적용$/, (_, n) => `${n} executed`],
    [/^(\d+)건 봉인$/, (_, n) => `${n} sealed`],
    [/^로그 (\d[\d,]*)건$/, (_, n) => `${n} log entries`],
    [/^긴급 (\d+)$/, (_, n) => `Critical ${n}`],
    [/^높음 (\d+)$/, (_, n) => `High ${n}`],
    [/^보통 (\d+)$/, (_, n) => `Medium ${n}`],
    [/^낮음 (\d+)$/, (_, n) => `Low ${n}`],
    [/^필수 태그\(([^)]+)\) 누락$/, (_, tag) => `Missing required tag (${tag})`],
    [/^(.*)선택 조건에 일치하는 작업 이력이 없습니다\.$/, (_, pre) => `${tr(pre)}No activity history matches the current filter.`],
    [/^(.*)수집된 활동 이력 없음 \(대기\)$/, (_, pre) => `${tr(pre)}No collected activity history (idle)`],
    [/^(.*)활동 원장 미측정$/, (_, pre) => `${tr(pre)}Activity ledger not measured`],

    // Heatmap & Weekday rules
    [/^([월화수목금토일])요일$/, (_, d) => dayEn(d)],
    [/^([월화수목금토일](?: (?:오늘|어제))? \d+\/\d+)$/, (_, d) => dayEn(d)],
    [/^([월화수목금토일](?: (?:오늘|어제))?(?: \d+\/\d+)?) ([0-9]{2}시) 구간 \(([^)]+)\): (아직 오지 않은 시간대라 데이터가 없습니다\.|첫 운영 기록 이전이라 데이터가 없습니다\.)$/,
      (_, d, s, tz, why) => `${dayEn(d)} ${tr(s)} (${tz}): ${tr(why)}`],
    [/^최신 ([\d,]+)건 \/ 전체 ([\d,]+)건$/, (_, a, b) => `newest ${a} of ${b}`],
    [/^로그 최신 ([\d,]+)건 \/ 전체 ([\d,]+)건$/, (_, a, b) => `Log: newest ${a} of ${b}`],
    [/^이전 기록 더 불러오기 \(최신 ([\d,]+)건 \/ 전체 ([\d,]+)건\)$/, (_, a, b) => `Load older records (newest ${a} of ${b})`],
    [/^한 번에 최신 ([\d,]+)건까지 표시합니다\. 더 오래된 기록은 히트맵에서 시간대를 선택하거나 감사 로그에서 확인하세요\.$/,
      (_, n) => `Up to the newest ${n} records are shown at once. For older records, pick a time slot on the heatmap or use the audit log.`],
    [/^전담 영역 \((\d+)종\)$/, (_, n) => `Owned objects (${n})`],
    [/^([월화수목금토일](?: (?:오늘|어제))?(?: \d+\/\d+)?) ([0-9]{2}:[0-9]{2}|[0-9]{2}시) 에이전트 활동$/,
      (_, d, s) => `${dayEn(d)} ${tr(s)} agent activity`],
    [/^([월화수목금토일](?: (?:오늘|어제))?(?: \d+\/\d+)?) ([0-9]{2}:[0-9]{2}|[0-9]{2}시) 구간 작업으로 필터링했습니다\.$/,
      (_, d, s) => `Filtered activity to ${dayEn(d)} ${tr(s)} window.`],
    [/^([월화수목금토일](?: (?:오늘|어제))?(?: \d+\/\d+)?) ([0-9]{2}:[0-9]{2}|[0-9]{2}시) 구간 \(([^)]+)\): 실측 0건 \(해당 2시간 구간에 기록된 에이전트 이벤트 없음\)$/,
      (_, d, s, tz) => `${dayEn(d)} ${tr(s)} (${tz}): 0 measured events (no agent events recorded in this 2h window)`],
    [/^([월화수목금토일](?: (?:오늘|어제))?(?: \d+\/\d+)?) ([0-9]{2}:[0-9]{2}|[0-9]{2}시) 구간 \(([^)]+)\): 운영 이력 실측 (.+) · 클릭 시 해당 시간대 작업·로그 필터$/,
      (_, d, s, tz, cnt) => `${dayEn(d)} ${tr(s)} (${tz}): ${tr(cnt)} measured · Click to filter activity & logs`],
    [/^([월화수목금토일](?: (?:오늘|어제))?(?: \d+\/\d+)?) ([0-9]{2}:[0-9]{2}|[0-9]{2}시) 구간 \(([^)]+)\): 활동 원장 미측정 \(수집된 데이터 없음 · 0건 대체 금지\)$/,
      (_, d, s, tz) => `${dayEn(d)} ${tr(s)} (${tz}): Activity ledger not measured (no data · never substitute 0)`],
    [/^([월화수목금토일](?: (?:오늘|어제))?(?: \d+\/\d+)?) ([0-9]{2}:[0-9]{2}|[0-9]{2}시) 구간 \(Sample\): 데이터 없음 \(미수집 · 예정 구간\)$/,
      (_, d, s) => `${dayEn(d)} ${tr(s)} (Sample): No data (uncollected · scheduled window)`],
    [/^([월화수목금토일](?: (?:오늘|어제))?(?: \d+\/\d+)?) ([0-9]{2}:[0-9]{2}|[0-9]{2}시) 구간 \(Sample\): 표본 0건 \(활동 없음\)$/,
      (_, d, s) => `${dayEn(d)} ${tr(s)} (Sample): 0 sample events (no activity)`],
    [/^([월화수목금토일](?: (?:오늘|어제))?(?: \d+\/\d+)?) ([0-9]{2}:[0-9]{2}|[0-9]{2}시) 구간 \(Sample\): 이벤트 (.+) 처리 · 주요 활성 에이전트: (.+)$/,
      (_, d, s, cnt, ags) => `${dayEn(d)} ${tr(s)} (Sample): ${tr(cnt)} processed · Primary active: ${ags}`],
    [/^운영 이력 실측 \(([^)]+)\): 활성 시간대 (\d+) \/ 84 슬롯 · 총 ([\d,]+)건: 셀을 클릭해 시간대 상세를 확인하세요\.$/,
      (_, tz, slots, sum) => `Live Audit (${tz}): ${slots} / 84 active slots · ${sum} total events: click a cell to inspect.`],
    [/^운영 이력 실측 완료 \(([^)]+)\) · 활동 0건$/, (_, tz) => `Live Audit (${tz}) · 0 events`],
    [/^운영 이력 실측 집계 \(([^)]+)\)$/, (_, tz) => `Live Audit Aggregation (${tz})`],
    [/^(\d+) \/ 84 활성 슬롯$/, (_, n) => `${n} / 84 active slots`],

    // Skills & Capabilities dynamic rules
    [/^(.+) · 5단계 준비 점검$/, (_, name) => `${tr(name)} · 5-Stage Readiness Check`],
    [/^(.+) · 기본 모드: (.+) \(클릭하여 상세 보기\)$/,
      (_, cat, mode) => `${tr(cat)} · Default mode: ${tr(mode)} (click for details)`],
    [/^(.+) 영역의 등록된 운영 실행 작업입니다\.$/,
      (_, cat) => `Registered operational action in ${tr(cat)}.`],
    [/^자동화 워크플로 · (.+)$/, (_, name) => `Automated Workflow · ${name}`],
    [/^등록된 자동화 워크플로입니다 \((.+) · 별도 승인 없이 자동 실행되지 않음\)\.$/,
      (_, mode) => `Registered automated workflow (${tr(mode)} · never auto-executes without approval).`],
    [/^(.+) \((.+) · 실행 권한 분리\)$/, (_, desc, mode) => `${tr(desc)} (${tr(mode)} · execution authority separated)`],
    [/^등록: (.+)$/, (_, l) => `Declared: ${tr(l)}`],
    [/^동작: (.+)$/, (_, l) => `Runtime: ${tr(l)}`],
    [/^연결: (.+)$/, (_, l) => `Binding: ${tr(l)}`],
    [/^권한: (.+)$/, (_, l) => `Role: ${tr(l)}`],
    [/^실행: (.+)$/, (_, l) => `Execution: ${tr(l)}`],
    [/^(\d+)건 확인 필요$/, (_, n) => `${n} missing`],
    [/^(.+) 필요$/, (_, role) => `${tr(role)} required`],
    [/^(.+) 현재 모드는 (.+)입니다\.$/, (_, s, m) => `${tr(s)} Current mode: ${tr(m)}.`],
    [/^(.+) 코드 복사$/, (_, title) => `Copy ${tr(title)} code`],

    // Chat prompts
    [/^([A-Za-z]+)\(([^)]+)\) 에이전트 현황을 분석해 줘\.(\s*\[[^\]]+\])? 현재 상태: ([^(]+)\(([^)]+)\), 최근 사건: "([^"]*)", 전담 영역: ([^,]+), 권한 경계: ([^.]+)\. 다음 확인 사항과 안전 절차를 알려 줘\.$/,
      (_, name, role, scope, st, ev, work, owns, auth) =>
        `Analyze ${name} (${tr(role)}) agent status.${scope ? tr(scope) : ""} Current status: ${tr(st)} (${tr(ev)}), recent event: "${tr(work)}", owned scope: ${tr(owns)}, authority boundary: ${tr(auth)}. What are the next checks and safety procedures?`],
    [/^([A-Za-z]+) 에이전트의 '([^']+)'\(([^)]+)\) 판단 근거와 다음 안전 절차를 설명해 줘\.$/,
      (_, ag, act, tgt) => `Explain ${ag}'s reasoning for '${tr(act)}' (${tr(tgt)}) and the next safety procedures.`],
    [/^작업 흐름 '([^']+)'\(([^,]+), (\d+)단계, 상태: ([^)]+)\)의 판단 근거와 다음 안전 절차를 설명해 줘\.$/,
      (_, title, ags, steps, st) => `Explain the reasoning and next safety procedures for trajectory '${tr(title)}' (${ags}, ${steps} steps, status: ${tr(st)}).`],

    // Generic units, relative time, duration, dates
    [/^오늘 (.+)$/, (_, md) => `Today ${md}`],
    [/^어제 (.+)$/, (_, md) => `Yesterday ${md}`],
    [/^(\d+)분 (\d+)초$/, (_, m, s) => `${m}m ${s}s`],
    [/^(\d+)분$/, (_, m) => `${m}m`],
    [/^([0-9.]+)초$/, (_, s) => `${s}s`],
    [/^(\d+)초 전$/, (_, s) => `${s}s ago`],
    [/^(\d+)분 전$/, (_, m) => `${m}m ago`],
    [/^(\d+)시간 전$/, (_, h) => `${h}h ago`],
    [/^(\d+)일 전$/, (_, d) => `${d}d ago`],
    [/^([\d,]+)건 \((.+)\)$/, (_, n, rest) => `${n} (${tr(rest)})`],
    [/^([\d,]+)건 · (.+)$/, (_, n, rest) => `${n} · ${tr(rest)}`],
    [/^(.+) · ([\d,]+)건$/, (_, lbl, n) => `${tr(lbl)} · ${n}`],
    [/^(.+) · (\d+)단계$/, (_, lbl, n) => `${tr(lbl)} · ${n} steps`],
    [/^(.+) (\d[\d,]*)건$/, (_, lbl, n) => `${tr(lbl)} ${n}`],
    [/^([\d,]+)건$/, (_, n) => `${n}`],
    [/^(\d+)명$/, (_, n) => `${n}`],
    [/^(\d+)종$/, (_, n) => `${n}`],
    [/^(\d+)개$/, (_, n) => `${n}`],
    [/^(\d+)회$/, (_, n) => `${n}`],
    [/^(\d+)단계$/, (_, n) => `${n} steps`],
    [/^·\s+(.+)$/, (full, body) => {
      if (!KO_RE.test(body)) return full;
      const tb = tr(body);
      return tb === body ? full : `· ${tb}`;
    }],
    [/^(.+?)\s+\u2014\s+(.+)$/, (full, left, right) => {
      if (!KO_RE.test(left) && !KO_RE.test(right)) return full;
      const tl = tr(left);
      const trr = tr(right);
      if (tl === left && trr === right) return full;
      return `${tl} : ${trr}`;
    }],
    [/^(.+?)\s*\((관찰 전용|승인 후 적용|사전 검증|권장만 표시|미측정|표본|실측)\)$/, (full, head, mode) => {
      const th = tr(head);
      const tm = tr(mode);
      if (th === head && tm === mode) return full;
      return `${th} (${tm})`;
    }],
    [/^(.+): (.+)$/, (full, k, v) => {
      if (!KO_RE.test(k) && !KO_RE.test(v)) return full;
      const tk = tr(k);
      const tv = tr(v);
      if (tk === k && tv === v) return full;
      return `${tk}: ${tv}`;
    }],
    [/^(.+ · .+)$/, (full) => {
      if (!KO_RE.test(full)) return full;
      const parts = full.split(" · ");
      if (parts.length < 2) return full;
      let changed = false;
      const mapped = parts.map((p) => {
        if (!KO_RE.test(p)) return p;
        const tp = tr(p);
        if (tp !== p) changed = true;
        return tp;
      });
      return changed ? mapped.join(" · ") : full;
    }],
  ];

  if (window.fdaiV1I18n && typeof window.fdaiV1I18n.registerCatalog === "function") {
    window.fdaiV1I18n.registerCatalog(AGENTS_CATALOG);
    window.fdaiV1I18n.registerRules(AGENTS_RULES);
  } else {
    (window.__FDAI_I18N_DOMAIN_CATALOGS__ = window.__FDAI_I18N_DOMAIN_CATALOGS__ || []).push(AGENTS_CATALOG);
    (window.__FDAI_I18N_DOMAIN_RULES__ = window.__FDAI_I18N_DOMAIN_RULES__ || []).push(AGENTS_RULES);
  }
})();
