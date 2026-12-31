// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

/* English sentences with live values for the pages in 13 to 16. One entry is one whole sentence.
 * A rule that finds no English for a part returns the text as it was, so a later rule can try. */
(function () {
  "use strict";

  const tr = (s) => window.fdaiV1I18n.translate(String(s ?? "").trim());
  const korean = (s) => /[가-힣]/.test(s);
  const num = (n) => Number(String(n).replace(/,/g, ""));
  const count = (n, one, many) => `${n} ${num(n) === 1 ? one : many || `${one}s`}`;
  /** The sentence only when every part has English. */
  const whole = (parts, build) => {
    const en = parts.map(tr);
    return en.some(korean) ? "" : build(...en);
  };
  /** `1.8초` is seconds, `940ms` stays. */
  const span = (s) => s.replace(/초$/, " s").replace(/(\d)ms$/, "$1 ms");
  const list = (s) => s.split(" · ").map(tr).join(", ");
  const N = "([\\d,]+)";
  const P = "([\\d.,]+)";
  // fdai-ignore: fdai-ql/hot-causal-zero-shot-redos reason=the patterns are constants of this catalog
  const re = (src) => new RegExp(`^${src.replace(/#/g, N).replace(/~/g, P)}$`);
  const DAY = { 월: "Mon", 화: "Tue", 수: "Wed", 목: "Thu", 금: "Fri", 토: "Sat", 일: "Sun" };
  /** Yearly savings: the server sends `-` when it does not know them. */
  const yearly = (v) => (v === "-" ? "yearly savings not known" : `estimated ${v} a year`);
  const ONTOLOGY_GROUP = {
    "① 클라우드 인프라 · 리소스": "1. Cloud infrastructure and resources",
    "② 보안 · 취약점 · 접근 통제": "2. Security, vulnerabilities, access",
    "③ 거버넌스 · 정책 · 승인": "3. Governance, policy, approval",
    "④ 관측 · 알림 · 진단": "4. Observation, alerts, diagnosis",
    "⑤ 장애 · 원인분석 · 증거": "5. Incidents, root cause, evidence",
    "⑥ 자율 실행 · 조치 · 에이전트": "6. Automatic runs, actions, agents",
  };
  const CONTROL = {
    "시나리오 · 복구 검증 통과율": "Scenario and recovery checks passed",
    "독립 효과 · 결과 사후 검증": "Effects checked independently",
    "영향 범위 · 안전 심사 준수": "Blast radius and safety review met",
  };

  /** The record names the server writes for the sources of an answer (`source_label`). */
  const CHAT_RECORD = {
    "Azure 리소스": "Azure resources", "연결 관계": "links", "변경 이력": "changes", 지표: "metrics", "지표 추세": "metric trends", "로그 오류": "log errors",
    "상태 정보": "health records", 인시던트: "incidents", "규칙 위반": "rule violations", "승인 요청": "approval requests", "FDAI 활동 기록": "FDAI activity records",
    비용: "cost records", "에이전트 토론": "agent discussions", "에이전트 상태": "agent states", "올린 문서": "uploaded documents", "첨부 문서": "attached documents",
    "FDAI 사용 설명": "FDAI help texts", "로그인한 사람": "signed-in people", "FDAI가 할 수 있는 일": "things FDAI can do", "Azure 실시간 조회": "live Azure lookups", 기록: "records",
  };
  const CHAT_RECORDS = `(${Object.keys(CHAT_RECORD).join("|")}) #건`;
  const CHAT_CHECK = {
    "기록과 대조 통과": "checked against the records", "다시 써서 대조 통과": "rewritten and checked against the records",
    "답변이 기록과 달라 기록만 표시": "only the records are shown, because the answer differed", "양식만 준비함": "only the form is ready",
    "AI 답변 없이 기록만 표시": "only the records are shown", "일부 기록만 봄": "only a part of the records was read", "변경 요청이라 실행하지 않음": "a change request, so nothing ran", "기록과 대조하지 않음": "not checked against the records",
  };

  const RULES = [
    // AI chat answers
    [re(`(\\[\\d+\\] )?${CHAT_RECORDS}(?: · (.+))?`), (_, mark, what, n, rest) => {
      const more = rest ? list(rest) : "";
      return korean(more) ? "" : `${mark || ""}${n} ${CHAT_RECORD[what]}${more ? `, ${more}` : ""}`;
    }],
    [re("수집한 리소스: 전체 #건\\(#개 유형\\) · 실패 #건 · 중지/할당해제 #건 · 최근 24h 변경 #건"), (_, all, kinds, failed, stopped, changed) =>
      `Collected resources: ${all} of ${count(kinds, "type")}, ${failed} failed, ${stopped} stopped or deallocated, ${changed} changed in 24 hours`],
    [re("기록 #종 조회 · (.+)"), (_, n, check) => (CHAT_CHECK[check] ? `${count(n, "kind")} of records read, ${CHAT_CHECK[check]}` : "")],
    [re("(?:변경 #건|# changes) · 생성 # · 수정 # · 삭제 # \\(한국 시간\\)"), (_, a, b, made, changed, gone) => `${a || b} changes: ${made} created, ${changed} updated, ${gone} deleted (KST)`],
    // Overview
    [/^(.+) \((.+)\), (정상 관측|중지됨|상태 미수집|수집됨 \(상태 미제공\))$/, (_, name, group, state) => (korean(name + group) ? "" : `${name} (${group}), ${{
      "정상 관측": "seen, normal", 중지됨: "stopped", "상태 미수집": "state not collected", "수집됨 (상태 미제공)": "collected (has no state)" }[state]}`)],
    [/^(.+) 온톨로지 토폴로지 보기$/, (_, name) => `View the topology of ${name === "리소스" ? "the resource" : name}`],
    [re("~% · 활성 #건 · 추정 연 (\\S+)"), (_, p, n, v) => `${p}%, ${n} active, ${yearly(v)}`],
    [/^현재 (\d{1,2}:\d{2}(?::\d{2})?)$/, (_, t) => `Now ${t}`],
    [/^미래 예측 \(\+(\d+)m\)$/, (_, n) => `Forecast (+${n}m)`],
    [/^\+(\d+)분 \(미측정\)$/, (_, n) => `+${n} min (not measured)`],
    [re("관찰 모드 ~% · 실행 모드 ~% \\(운영 이력 #건 기준\\)"), (_, a, b, n) => `Observe mode ${a}%, execution mode ${b}% (from ${count(n, "record")} of the operations history)`],
    [/^(\d)\. (시나리오 · 복구 검증 통과율|독립 효과 · 결과 사후 검증|영향 범위 · 안전 심사 준수)(?::? (?:([\d.]+%)|(미측정)))?$/,
      (_, i, name, p, none) => `${i}. ${CONTROL[name]}${p ? ` ${p}` : none ? ", not measured" : ""}`],
    [re("FDAI가 평가하지 않는 수집 규칙 #건"), (_, n) => `${n} collected rules that FDAI does not evaluate`],
    [re("미충족·주의 #건"), (_, n) => `${n} not met or need attention`],
    [re("(\\S+) \\(로컬\\) · T1 #토큰 \\(#회\\) · T2 #토큰 \\(#회\\) · 비용 (\\S+)"), (_, t, a, ac, b, bc, cost) => `${t} (local), T1 ${count(a, "token")} (${count(ac, "call")}), T2 ${count(b, "token")} (${count(bc, "call")}), cost ${cost}`],
    [re("AI 호출 기록 #개 구간 표시 중 · 막대에 마우스를 올리면 상세 토큰·비용이 표시됩니다\\."), (_, n) => `Showing ${count(n, "period")} with AI calls. Point at a bar to see its tokens and cost.`],
    [/^(\S+): (.+) 사용 내역$/, (_, model, tier) => whole([tier], (t) => `Usage of ${model}: ${t}`)],
    [/^(서비스 복원력|변경 안전|비용 거버넌스|미귀속 \(별도 분리\)) 운영 성과 영역 상세$/, (_, area) => `Outcome details: ${{
      "서비스 복원력": "service resilience", "변경 안전": "change safety", "비용 거버넌스": "cost governance", "미귀속 (별도 분리)": "without an area (kept apart)" }[area]}`],
    [/^Advisor 5대 필러 점수 · What-If 시뮬레이터 \(종합 (?:([\d.]+%)|미측정) · 실측 앵커\)$/, (_, p) => `Advisor scores of the 5 pillars and What-If simulator (overall ${p || "not measured"}, from live data)`],
    [re("(.+) \\(비용 미측정 · 리소스 #개\\)"), (_, sub, n) => `${tr(sub)} (cost not measured, ${count(n, "resource")})`],
    [re("비용 수집기가 비활성 상태이므로 과금·예산·절감 금액을 0원으로 추정하지 않고 미측정으로 유지합니다\\. 현재 분석 실행 이력 #회와 관측 리소스 #개를 확인 중입니다\\."),
      (_, runs, n) => `The cost collector is off, so billing, budget and savings stay as not measured, never as 0. Now showing ${count(runs, "analysis run")} and ${count(n, "observed resource")}.`],
    [re("관측 리소스 그룹 분포 \\(#개 그룹 · #개 리소스\\)"), (_, g, n) => `Observed resource groups (${count(g, "group")}, ${count(n, "resource")})`],
    [re("#개 \\(#개 그룹\\)"), (_, n, g) => `${n} (${count(g, "group")})`],
    [re("AI #회 · (\\$\\S+)"), (_, n, cost) => `AI ${count(n, "call")}, ${cost}`],
    [re("Advisor 비용 · 탄소 최적화 권장사항 \\(#건 · 추정 연 (\\S+)(?: · ~ kgCO2e)?\\)"), (_, n, v, kg) => `Advisor advice on cost and carbon (${n}, ${yearly(v)}${kg ? `, ${kg} kgCO2e` : ""})`],
    [re("Advisor 비용 · 탄소 최적화 권장사항 \\(#건 · 절감액 미측정\\)"), (_, n) => `Advisor advice on cost and carbon (${n}, saving not measured)`],
    [re("분석 기간: #일"), (_, n) => `Analysis period: ${count(n, "day")}`],
    [re("#일 기준 · 실제 데이터 조회 중\\.\\.\\."), (_, n) => `Last ${count(n, "day")}, loading live data...`],

    // Copy buttons that name one item
    [/^추적 ID (\S+) 복사$/, (_, id) => `Copy the trace ID ${id}`],
    [/^(\S+) 요약 데이터 복사$/, (_, id) => (korean(id) ? "" : `Copy the summary data of ${id}`)],
    [/^(\S+) 요약 복사$/, (_, id) => (korean(id) ? "" : `Copy the summary of ${id}`)],
    [/^(\S+) 설정 형식 복사$/, (_, id) => (korean(id) ? "" : `Copy the settings format of ${id}`)],
    [/^(\S+) 스키마 JSON 복사$/, (_, id) => `Copy the schema JSON of ${id}`],
    [/^(\S+) Playground로 불러오기$/, (_, id) => `Load ${id} in the Playground`],
    [/^(\S+) A2A 스킬 노출 토글$/, (_, id) => `Offer the A2A skill ${id}, on or off`],

    // Operations
    [re("미연결 #노드 \\(미수집\\)"), (_, n) => `${count(n, "node")} not connected (not collected)`],
    [re("취약점 · 노출 위험 #건"), (_, n) => `Vulnerabilities and exposure ${n}`],
    [re("(실측 취약점|노출·연계|사전 신호|인터넷 노출 항목|기준선 위반|진행 장애|기준선 미확인|코드 점검|클라우드 점검) #건"), (_, what, n) => `${{
      "실측 취약점": "Confirmed vulnerabilities", "노출·연계": "Exposure and links", "사전 신호": "Early signals", "인터넷 노출 항목": "Exposed to the internet", "기준선 위반": "Baseline violations",
      "진행 장애": "Active incidents", "기준선 미확인": "Baseline not known", "코드 점검": "Code findings", "클라우드 점검": "Cloud findings" }[what]} ${n}`],
    [re("진행 장애 #건 · 코드 보안 #건"), (_, a, b) => `${count(a, "active incident")}, ${b} code security`],
    [re("공용망 리소스 #개 \\(연결 #건\\)"), (_, a, b) => `Public network resources ${a} (${b} linked)`],
    [re("태그 기준선 #건 별도 집계"), (_, n) => `Tag baseline ${n}, counted apart`],
    [re("표시 #–# / 필터 #건 \\(전체 #건\\) · 항목을 선택하면 우측에 영향 경로·판단 한계·권장 조치가 열립니다\\."), (_, a, b, f, all) => `Showing ${a}-${b} of ${f} filtered (${all} in total). Select an item to see its impact path, the limits of the judgment and the advice.`],
    [re("표시 # / 전체 #건 · 항목을 선택하면 우측에 영향 경로·판단 한계·권장 조치가 열립니다\\."), (_, a, all) => `Showing ${a} of ${all}. Select an item to see its impact path, the limits of the judgment and the advice.`],
    [re("OSV 오프라인 DB: #건 어드바이저리 · #개 생태계 · (?:#일 전 갱신 \\(최신\\)|(.+))"), (_, n, eco, days, stale) => `OSV offline DB: ${count(n, "advisory", "advisories")}, ${count(eco, "ecosystem")}, ${days ? `updated ${count(days, "day")} ago (current)` : tr(stale)}`],
    [/^실시간 응답 (\d+)ms$/, (_, n) => `Live, ${n} ms response`],
    [re("진행 중 #건"), (_, n) => `${n} in progress`],
    [re("승인 대기 #건"), (_, n) => `${n} waiting for approval`],
    [re("Advisor 보안 하드닝 권장사항 \\(#건 · 활성 #/#\\)"), (_, n, a, b) => `Advisor security hardening advice (${n}, ${a} of ${b} active)`],
    [/^보안 하위 보기 전환: (.+?)([\d,]+(?: CP)?)?$/, (_, view, n) => whole([view], (v) => `Security view: ${v}${n ? ` ${n}` : ""}`)],
    [/^대상 잠금: 확인 - (.+) 논리 잠금$/, (_, target) => `Target lock: verified, ${target} locked`],
    [/^2단계 감사: 확인 - 이력 #([\d,]+) 연결됨$/, (_, n) => `Two-phase audit: verified, linked to record #${n}`],
    [/^(사전 모의 검증|중지 조건|롤백 검증|영향 범위|대상 잠금|중복 실행 방지|2단계 감사): (확인|미확인) - (.+)$/, (_, what, ok, why) => whole([why], (w) => `${{
      "사전 모의 검증": "Dry run", "중지 조건": "Stop condition", "롤백 검증": "Rollback", "영향 범위": "Blast radius", "대상 잠금": "Target lock", "중복 실행 방지": "No double run", "2단계 감사": "Two-phase audit" }[what]}: ${ok === "확인" ? "verified" : "not verified"}, ${w}`)],
    [re("실측 실행 #건 \\(정상 #건\\)( · .+)?"), (_, n, ok, rest) => `${count(n, "measured run")} (${ok} healthy)${rest ? `, ${tr(rest.slice(3))}` : ""}`],
    [re("실측 소요\\(표본 #건\\): 중앙 (\\S+) · p95 (\\S+)"), (_, n, med, p95) => `duration (${count(n, "sample")}): median ${med}, p95 ${p95}`],
    [re("리소스 동기화 진행 이력(?: · #단계)?"), (_, n) => `Resource sync history${n ? `, ${count(n, "step")}` : ""}`],
    [/^최근 갱신: (\d{4})\. (\d+)\. (\d+)\. (\S+) KST · 주기 (\S+) · Zero-PII$/, (_, y, mo, d, t, every) => `Updated ${y}-${mo.padStart(2, "0")}-${d.padStart(2, "0")} ${t} KST, every ${every}, Zero-PII`],
    [re("로그인 # · 감사 #"), (_, a, b) => `${count(a, "sign-in")}, ${count(b, "audit")}`],
    [re("치명 # · 높음 #"), (_, a, b) => `${a} critical, ${b} high`],
    [re("긴급 # · 높음 #"), (_, a, b) => `${a} critical, ${b} high`],
    [re("역할 # · 시크릿 # · CA 정책 #"), (_, a, b, c) => `${count(a, "role")}, ${count(b, "secret")}, ${count(c, "CA policy", "CA policies")}`],
    [/^(\d)\/(\d) 원천 활성$/, (_, a, b) => `${a} of ${b} sources active`],
    [re("# \\(위험 # · 감사 #\\)"), (_, n, a, b) => `${n} (${a} risky, ${b} audit)`],
    [/^(디렉터리 감사|로그인 로그) · (.+)$/, (_, log, what) => whole([what], (w) => `${log === "로그인 로그" ? "Sign-in log" : "Directory audit"}: ${w}`)],
    [re("# 건"), (_, n) => n],
    [re("/ 전체 #건"), (_, n) => `/ of ${n}`],
    [re("/ of #건"), (_, n) => `/ of ${n}`],
    [/^페이지 번호 입력 \(1~([\d,]+)\)$/, (_, n) => `Enter a page number (1 to ${n})`],

    // Agents
    [re("표시 # / #명 · 미배정 #명 · 단독 #명 · 예외 #명"), (_, a, all, none, one, ex) => `Showing ${a} of ${all}: ${none} without an owner, ${one} with one owner only, ${count(ex, "exception")}`],
    [re("담당자 미배정 #/#명\\. 행의 '담당자 지정'을 눌러 변경안을 작성·복사한 뒤 운영 설정에 반영하세요\\."), (_, a, b) => `${a} of ${b} agents have no owner. Click 'Set the owner' in a row, copy the change and apply it to the operations settings.`],
    [/^([A-Z][a-z]+) 담당자 (수정|지정)$/, (_, who, what) => `${what === "수정" ? "Change" : "Set"} the owner of ${who}`],
    [re("읽기\\(A0\\) # · 승인 필요\\(A1\\x7eA3\\) # · 비가역·차단\\(A4\\) #"), (_, a, b, c) => `Read (A0) ${a}, needs approval (A1 to A3) ${b}, irreversible and blocked (A4) ${c}`],
    [re("누적 #건 \\(7일 #\\)"), (_, n, w) => `${n} in total (${w} in 7 days)`],
    [re("누적 관측 #건 · 동기화 (.+?) \\((\\S+ KST)(?: KST)?\\) · DB 응답 (\\S+)"), (_, n, ago, t, ms) => `${n} observed in total, synced ${tr(ago)} (${t}), DB response ${ms}`],
    [/^(\S+) · (VNet .+)$/, (_, tool, what) => whole([what], (w) => `${tool}: ${w}`)],
    [/^VNet ([\d,]+)건\(CIDR 겹침 ([\d,]+)쌍\) · NSG SSH\/RDP 인터넷 개방 ([\d,]+)건 · PE 실패 (\d+)\/연결끊김 (\d+)\/타구독 (\d+)$/,
      (_, v, o, open, f, d, x) => `${count(v, "VNet")} (${count(o, "CIDR overlap")}), ${count(open, "NSG")} with SSH/RDP open to the internet, PE: ${f} failed, ${d} disconnected, ${x} in another subscription`],

    [/^(.+) 기준 미준수 · 연결된 Azure 구독$/, (_, what) => whole([what], (w) => `Not met: ${w}. Connected Azure subscription`)],
    // Audit sentence: build_audit_event_sentence in console_rs/src/repos/chat
    [/^(?:(.+?) 대상에서 )?(?:'(.+?)' 규칙과 관련해 )?(?:'(.+?)' 제안을 포함한 )?(.+?) 작업이 (.+?)에 의해 기록되었습니다\.(?: \((.+)\))?$/, (_, target, rule, fix, what, who, tail) => {
      const by = /^([A-Z][a-z]+) \((.+)\)$/.exec(who);
      const severity = /심각도 ([^ ·]+)/.exec(tail || "");
      const mode = (tail || "").split(" · ").filter((part) => !part.startsWith("심각도")).join(" · ");
      return whole([what, by ? by[2] : who, rule || "", fix || "", severity ? severity[1] : "", mode], (w, r, ru, f, sev, m) => {
        const notes = [sev && `severity ${sev.toLowerCase()}`, m].filter(Boolean).join(", ");
        return `${by ? `${by[1]} (${r})` : r} recorded '${w}'${target ? ` for ${target}` : ""}${ru ? `, rule '${ru}'` : ""}${f ? `, with the proposal '${f}'` : ""}.${notes ? ` (${notes})` : ""}`;
      });
    }],
    [/^Defender 권장 사항 · (.+)$/, (_, what) => `Defender recommendation: ${what}`],
    [/^([\w .:/-]+) 조치$/, (_, what) => `Remediation: ${what}`],

    // Trust routing, ontology, architecture, blast radius
    [re("T0 정해진 규칙 즉시 처리 · ~% \\(#건 · LLM 미사용 · 비용 \\$0\\)"), (_, p, n) => `T0, handled by rules: ${p}% (${n}, no LLM, cost $0)`],
    [re("T1 정책·온톨로지 정밀 분류 · ~% \\(#건 · 정상 # · 승인요청 #\\)"), (_, p, n, ok, ask) => `T1, classified by policy and ontology: ${p}% (${n}, ${ok} normal, ${count(ask, "approval request")})`],
    [re("T2 잔여 모호성 AI 추론 · ~% \\(#건 · 안전 보류 #건\\)"), (_, p, n, held) => `T2, AI reasoning for unclear cases: ${p}% (${n}, ${held} held for safety)`],
    [re("(.+) · T0 규칙 즉시 ~% \\(#건 · AI 미사용\\)"), (_, what, p, n) => whole([what], (w) => `${w}: ${p}% by T0 rules (${n}, no AI)`)],
    [re("실제 운영 기준 · 관측 #건 · 스냅샷 #건"), (_, a, b) => `Live operations: ${count(a, "observation")}, ${count(b, "snapshot")}`],
    [re("전체 #개 통합 계통"), (_, n) => `Lineage of all ${n}`],
    [re("온톨로지 리소스 \\(#건\\)"), (_, n) => `Ontology resources (${n})`],
    [/^(?:· )?전체 ([\d,]+)건 \/ 관계 ([\d,]+)건 · 중심 1 \+ 직접 연결 ([\d,]+)건 (?:중 ([\d,]+)건 표시|전체 표시)( \(API 상한 150건\))?$/,
      (_, n, rel, links, shown, cap) => `· ${n} in total, ${count(rel, "relation")}. Showing the center and ${shown ? `${shown} of ` : "all "}${count(links, "direct link")}${cap ? " (API limit 150)" : ""}`],
    [/^(.+) \(([A-Z][A-Za-z]+)\) · ([①-⑥] .+)$/, (_, name, id, group) => {
      const g = ONTOLOGY_GROUP[group];
      const label = tr(name);
      return g ? `${korean(label) ? id.replace(/([a-z])([A-Z])/g, "$1 $2") : label} (${id}), ${g}` : "";
    }],
    [re("6대 도메인 클러스터 · 대상 유형 # \\(전체 #표시\\) · 관계 유형 # \\(연결선 #(?: \\+ 자기관계 #)?\\) \\(노드 클릭 시 연결 관계 강조\\)"),
      (_, t, shown, r, lines, self) => `6 domain clusters, ${count(t, "target type")} (${shown} shown), ${count(r, "link type")} (${count(lines, "line")}${self ? `, ${self} to itself` : ""}). Click a node to highlight its links.`],
    [re("#개 · #개 개념 도메인"), (_, n, d) => `${n}, ${count(d, "concept domain")}`],
    [re("⊞ #(항목|유형)"), (_, n, what) => `⊞ ${count(n, what === "항목" ? "item" : "type")}`],
    [re("전체 관계 보기 \\(#\\)"), (_, n) => `See all relations (${n})`],
    [/^(\S+) · (.+) \[(.+)\]$/, (_, name, kind, group) => (korean(name + group) ? "" : whole([kind], (k) => `${name}, ${k} [${group}]`))],
    [re("#단계 잔여 영향 리소스 #개 목록으로 이동"), (_, s, n) => `Go to the other ${count(n, "affected resource")} in step ${s}`],
    [/^(\d)\. ((?:담당자 명시적|격리 연결|독립 지표|영향 범위 · Rego).+?)(?: · |: )([a-z].+)$/, (_, i, step, detail) => whole([step], (s) => `${i}. ${s}: ${detail}`)],

    // Labs
    [re("변경 \\+#건 반영 · (.+) · 읽기 전용 격리"), (_, n, scope) => whole([scope], (s) => `${count(n, "change")} added, ${s}, read-only and isolated`)],
    [/^(새 관측 변경 감지|실시간 관측 연결됨) · 동기화 (.+?) · 응답 (\d+)ms$/, (_, what, t, ms) => `${what === "새 관측 변경 감지" ? "New observed change" : "Live observation connected"}, synced ${tr(t)}, ${ms} ms response`],
    [re("전체 항목 #건"), (_, n) => `${count(n, "item")} in total`],
    [re("# 잠금"), (_, n) => `${n} locked`],
    [re("리소스 # · 집계 #"), (_, a, b) => `${count(a, "resource")}, ${count(b, "total")}`],
    [re("최근 7일 #회"), (_, n) => `${count(n, "call")} in 7 days`],
    [re("7일 #회 · 누적 #회"), (_, a, b) => `${a} in 7 days, ${b} in total`],
    [re("최근 7일 호출 #회 \\(누적 #회: 임베딩 # · AI 응답 #\\) · 정식 평가 미수집"), (_, w, all, e, a) => `${count(w, "call")} in 7 days (${all} in total: ${count(e, "embedding")}, ${count(a, "AI answer")}). No formal evaluation yet`],
    [re("(.+) · 위변조 방지 운영 이력 #건 연결 확인"), (_, cat, n) => whole([cat], (c) => `${c}, ${count(n, "tamper-proof record")} linked`)],
    [re("누적 보안 탐지 #건 · 활성 점검 신호 #건 관측 중"), (_, a, b) => `${count(a, "security detection")} in total, ${count(b, "active signal")}`],
    [re("실시간 실측 동기화됨 \\(Azure #개\\)"), (_, n) => `Live data synced (Azure ${n})`],
    [re("실시간 대시보드 데이터 동기화 완료 \\(Azure #개\\)"), (_, n) => `Live dashboard data synced (Azure ${n})`],
    [re("Azure 리소스 #개 · 온톨로지 객체 #개"), (_, a, b) => `${count(a, "Azure resource")}, ${count(b, "ontology object")}`],
    [/^(?:(\d+\/\d+) ([월화수목금토일])|(오늘|어제))( \(\d+분\))? (\d{2}:\d{2}) 밀도 단계 (\d)$/, (_, d, w, rel, step, t, lv) => `${d ? `${DAY[w]} ${d}` : rel === "오늘" ? "Today" : "Yesterday"}${step ? step.replace("분", " min") : ""} ${t}, density level ${lv}`],
    [/^(.+) \(컴포넌트 표본 시안\)$/, (_, what) => whole([what], (w) => `${w} (component sample)`)],
    [/^사이드바 전환: (.+)$/, (_, what) => whole([what], (w) => `Sidebar changed to: ${w}`)],
    [/^개발 전용 실험실 \/ (.+)$/, (_, page) => whole([page], (p) => `Developer lab / ${p}`)],
    [re("#건 \\((운영 규칙 화면에서 상세 확인|보안 · 노출 위험 화면 연계)\\)"), (_, n, where) => `${n} (${where.startsWith("운영") ? "details in Rules" : "linked to Vulnerabilities"})`],
    [re("대상: (.+) 외 \\(#건\\)"), (_, names, n) => `Targets: ${names} and more (${n})`],
    [re("누적 요청 #건 · 자동 준수 #건"), (_, a, b) => `${count(a, "request")} in total, ${b} compliant automatically`],
    [re("(.+) 영역에서 '(.+)' 수준 장애가 '(.+)' 상태로 추적 중입니다 \\(기록 #건\\)\\."), (_, area, sev, st, n) => whole([area, sev, st], (a, s, t) => `${a} incident, severity '${s}', state '${t}' (${count(n, "record")}).`)],
    [/^(\d+px) \(뷰포트 (\d+px)\)$/, (_, w, v) => `${w} (viewport ${v})`],
    [re("검토 · 기권 \\(#\\)"), (_, n) => `Review or abstain (${n})`],
    [/^\[Tier (\d)\] (\S+) - (.+)$/, (_, tier, name, what) => whole([what], (w) => `[Tier ${tier}] ${name} - ${w}`)],

    // Settings
    [re("접속 # · 등록 # · 관측 #"), (_, a, b, c) => `${a} signed in, ${b} registered, ${c} observed`],
    [re("사용자 · 관측 주체 디렉터리 \\(접속 #명 · 등록 #명 · 관측 #개 · 담당자 접근 (.+)\\)"), (_, a, b, c, st) => `Users and observed identities (${a} signed in, ${b} registered, ${c} observed, owner access: ${tr(st)})`],
    [/^(.+) · 연결 키: (\S+)$/, (_, src, key) => whole([src], (s) => `${s}, variable: ${key}`)],
    [re("이미 단방향 알림 채널 #건이 연결되어 있습니다\\. 추가 채널이 필요할 때만 새 앱을 만들거나 웹훅을 등록하세요\\."), (_, n) => `${count(n, "one-way alert channel")} already connected. Make a new app or add a webhook only if you need another channel.`],
    [re("알림 채널 #건 연결됨"), (_, n) => `${count(n, "alert channel")} connected`],
    [re("Tier 1 도메인 #개 감시"), (_, n) => `Watching ${count(n, "Tier 1 domain")}`],
    [re("#개 도메인 활성 \\((\\S+)\\)"), (_, n, key) => `${count(n, "domain")} active (${key})`],
    [/^크기: (.+?)(?: \(([\d,]+)건\))?$/, (_, size, n) => `Size: ${size}${n ? ` (${count(n, "note")})` : ""}`],
    [/^(@\S+) 실시간 연결됨$/, (_, bot) => `${bot} connected live`],
    [/^(.+) · 승인 요청, @봇·스레드·DM 대화, 운영 경보 알림이 함께 동작 중입니다\.$/, (_, team) => `${team}: approval requests, chat (@bot, threads, DM) and operations alerts are all working.`],
    [/^이미 완료됨: (.+)$/, (_, chips) => {
      const out = list(chips);
      return korean(out) ? "" : `Already done: ${out}`;
    }],
    [/^✓ (봇 토큰|서명 검증키|승인자 매핑|실시간 수신 토큰|채널)(?:\((.+)\))?$/, (_, what, v) => {
      const people = /^(\d+)명$/.exec(v || "");
      const name = { "봇 토큰": "bot token", "서명 검증키": "signing key", "승인자 매핑": "approver mapping", "실시간 수신 토큰": "live receive token", 채널: "channel" }[what];
      return `✓ ${name}${v ? ` (${people ? count(people[1], "person", "people") : v})` : ""}`;
    }],
    [/^1\. Slack 채널\((.+)\)에서 @봇이름 <질문> 또는 봇 DM으로 운영 상태를 바로 물어보세요\.$/, (_, ch) => `1. Ask about operations in the Slack channel (${ch}) with @botname <question>, or in a DM to the bot.`],
    [/^(#\S+) 채널 열기$/, (_, ch) => `Open the channel ${ch}`],
    [/^✓ 실시간 수신 토큰 적용됨( \(.+?\))? · (.+)$/, (_, mask, note) => whole([note], (n) => `✓ Live receive token in use${mask || ""}, ${n}`)],
    [/^(#.+) · (자동 초대 가능|봇 참여 중|비공개\(수동 초대\))$/, (_, ch, st) => `${ch}, ${{ "자동 초대 가능": "bot can join by itself", "봇 참여 중": "bot is a member", "비공개(수동 초대)": "private (invite the bot yourself)" }[st]}`],
    [re("워크스페이스 채널 #건을 불러왔습니다\\. 선택 후 \\[채널 연결 · 봇 자동 초대\\]를 누르세요\\."), (_, n) => `Loaded ${count(n, "workspace channel")}. Choose one, then click [Connect channel, invite the bot].`],

    // Tooltips
    [re("반복 운영 이벤트는 T0 규칙 기반 처리\\(현재 (~%|미측정), 토큰 0\\)로 먼저 해결하고, 분류는 T1, 잔여 모호성만 T2 모델을 호출해 AI 비용을 최소화합니다\\."), (_, v) => `T0 rules handle repeated events first (now ${tr(v)}, 0 tokens). Only classification calls the T1 model and only unclear cases call T2, which keeps AI cost low.`],
    [re("(T\\d) 계층이 전체 AI 호출의 ~%를 차지합니다 \\((.+)\\)\\."), (_, t, p, period) => `${t} makes up ${p}% of all AI calls (${tr(period)}).`],
    [re("자동 점검 #건 · 상태 추적 #구간 · 운영 이력 #건 · 기준: ~% 이상"), (_, a, b, c, p) => `${count(a, "automatic check")}, ${count(b, "tracked state period")}, ${count(c, "record")} of the operations history. Target: ${p}% or higher`],
    [re("안전 기준 심사 #건 · 담당자 인계 #건 · 기준: ~%"), (_, a, b, p) => `${count(a, "safety review")}, ${count(b, "handover")} to an owner. Target: ${p}%`],
    [re("실시간 데이터 연결 정상 \\(#회 수신(?: · 응답 (.+?))?\\)"), (_, n, lat) => `Live data connected (${count(n, "update")} received${lat ? `, ${span(lat)} response` : ""})`],
    [/^실시간 응답 ([\d.]+)초$/, (_, n) => `Live, ${n} s response`],
    [/^상태 (정상|지연|오류|미측정|주의|중단)(?: · 응답 ([\d.,]+(?:ms|초)))? · 마지막 확인 (.+)$/, (_, st, lat, at) => `State ${tr(st)}${lat ? `, ${span(lat)} response` : ""}, last checked ${tr(at)}`],
    [/^(.+) (비용 최적화|성능|보안|안정성|운영 우수성) · (\d+)\/(\d+) \+([\d.]+)%p$/, (_, what, pillar, a, b, up) => whole([what, pillar], (w, p) => `${w}, ${p}: ${a} of ${b}, +${up} points`)],
    [/^전담 영역: (.+) · 클릭하여 우측 상세 열기$/, (_, areas) => {
      const out = areas.split(", ").map(tr).join(", ");
      return korean(out) ? "" : `Owns: ${out}. Click to open the details on the right`;
    }],
    [/^(.+) \(상위: (.+?)(?: \((.+)\))?\)$/, (_, work, boss, role) => whole([work, role || "", boss], (w, r, b) => (role === "없음" ? `${w} (${b})` : `${w} (reports to ${b}${r ? `, ${r}` : ""})`))],
    [re("누적 관측 #건 · (.+) · 관찰 전용"), (_, n, what) => whole([what], (w) => `${n} observed in total, ${w}, observe only`)],
    [/^Live event detected: (.+) \((.*[가-힣].*)\)$/, (_, what, who) => {
      const by = list(who);
      return korean(by) ? "" : `Live event detected: ${tr(what)} (${by})`;
    }],
    [/^(리소스와 연결 관계|인시던트와 승인|대화 전달과 AI 호출) · (.+)$/, (_, what, facts) => whole([what, facts], (w, f) => `${w}: ${f}`)],
    [/^(\d)-Hop 영향 범위 시뮬레이션 표시 중$/, (_, n) => `Showing the ${n}-hop blast radius simulation`],
    [re("#건 \\(취약점 #건 포함\\)"), (_, n, v) => `${n} (${count(v, "vulnerability", "vulnerabilities")} included)`],
    [re("◀ 마지막 기록 구간 보기 \\((\\S+) · #건\\)"), (_, at, n) => `◀ Show the last period with records (${at}, ${count(n, "record")})`],
    [/^(\S+ drift) 점검$/, (_, what) => `Check of ${what}`],
    [/^'(.+)'의 저장된 이력을 삭제합니다\. 확인 후 5초 동안 실행 취소할 수 있습니다\.$/, (_, title) => `Deletes the saved history of '${title}'. You can undo it for 5 seconds after you confirm.`],
    [/^(.+) 상세 화면 열기$/, (_, what) => whole([what], (w) => `Open the ${w} page`)],
    [re("전체 항목 #건 기준으로 실험실 데이터가 자동 동기화됩니다\\. 운영 환경과는 완전히 격리되어 있습니다\\."), (_, n) => `Lab data syncs automatically from ${count(n, "item")}. It is fully isolated from the live environment.`],
    [re("운영 이력 순번 \\x23# · 동기화 기준 \\x23# · 확인 \\x23#"), (_, a, b, c) => `Operations history #${a}, sync point #${b}, check #${c}`],
    [re("응답 #ms"), (_, n) => `Answered in ${n} ms`],
    [re("새 관측 변경 감지 · 동기화 (.+) · 응답 #ms"), (_, at, n) => `New change observed, synced ${at}, answered in ${n} ms`],
    [re("변경 \\+#건 반영 · 전체 항목 #건 · 읽기 전용 격리"), (_, n, all) => `${count(n, "change")} added, ${count(all, "item")} in total, read-only and isolated`],
    [re("✓ 임베딩 #건 \\(~%\\) → 규칙 #건 \\(~%\\)"), (_, a, ap, b, bp) => `✓ Embeddings ${a} (${ap}%) → rules ${b} (${bp}%)`],
    [re("✓ 리소스 관계 #건 보존"), (_, n) => `✓ ${count(n, "resource relation")} kept`],
    [re("✓ 판단 보류 #건 분리"), (_, n) => `✓ ${count(n, "undecided item")} kept apart`],
    [re("자동 점검 측정 총 #건"), (_, n) => `${count(n, "automatic check measurement")} in total`],
    [re("자동 점검 측정 #건 실측 집계"), (_, n) => `Measured from ${count(n, "automatic check")}`],
    [re("보정 기록 #건 확인"), (_, n) => `${count(n, "correction record")} found`],
    [re("관측 보정 기록 #건 · 리소스 관계 #건 실측"), (_, a, b) => `Measured from ${count(a, "correction record")} and ${count(b, "resource relation")}`],
    [/^(.+) · 근거 겹침률 (.+)$/, (_, name, what) => whole([name, what], (n, w) => `${n}, evidence overlap: ${w}`)],
    [re("근거 채택 #건"), (_, n) => `${count(n, "evidence record")} accepted`],
    [re("활성 신호 #건 · 측정 #건"), (_, a, b) => `${count(a, "active signal")}, ${count(b, "measurement")}`],
    [re("호출 #회 · 응답 평가 #건"), (_, a, b) => `${count(a, "call")}, ${count(b, "answer evaluation")}`],
    [re("대화 응답 평가 #건 · 누적 모델 호출 #회 · 평가 기록 #건"), (_, a, b, c) => `${count(a, "answer evaluation")}, ${count(b, "model call")} in total, ${count(c, "evaluation record")}`],
    [re("근거 채택 기록 #건 · 임베딩 #회 · AI 응답 #회"), (_, a, b, c) => `${count(a, "evidence record")} accepted, ${count(b, "embedding")}, ${count(c, "AI answer")}`],
    [/^카탈로그 v(\S+)$/, (_, v) => `Catalog v${v}`],
    [/^(기본 카탈로그|카탈로그 v\S+) · 이력 ([\d,]+)건$/, (_, what, n) => `${tr(what)}, ${count(n, "record")}`],
    [/^MCP·A2A 외부 연동\((.+)\)과 위변조 방지 운영 이력 ([\d,]+)건을 격리 환경에서 검증합니다\.$/, (_, what, n) => whole([what], (w) => `Checks the MCP and A2A connections (${w}) and ${count(n, "tamper-proof history record")} in isolation.`)],
    [re("- 평가 정책 규칙: #종 · 정책 수집 자료 #건"), (_, a, b) => `- Evaluation policy: ${count(a, "rule")}, ${count(b, "collected policy document")}`],
    [re("\\+ 코드 보안 이슈: #건 \\((.+)\\)"), (_, n, repo) => `+ Code security issues: ${n} (${repo})`],
    [re("\\+ 활성 점검 신호: #건 · 판단 보류: #건"), (_, a, b) => `+ Active check signals: ${a}, undecided: ${b}`],
    [re("\\+ 정책 위반 탐지: #건"), (_, n) => `+ Policy violations found: ${n}`],
    [/^대화 품질 평가 기록에 저장된 턴 \((.+)\)입니다\.$/, (_, state) => whole([state], (w) => `A turn saved in the conversation quality records (${w}).`)],
    [/^(.+) 구독 범위 권한 상승 차단 점검$/, (_, what) => whole([what], (w) => `Check that blocks privilege escalation across the subscription: ${w}`)],
    [re("#\\/#회"), (_, n, max) => `${n} of ${max}`],
    [/^(.+?)(?: 화면)?에서 보기$/, (_, where) => whole([where], (w) => `View in ${w}`)],
    [re("추가 전용 감사 원장 #건이 연속 해시 체인으로 기록되어 사후 변조 없이 검증 가능합니다\\."), (_, n) => `${count(n, "audit record is", "audit records are")} linked in a hash chain, so later changes can be detected.`],
    [/^([^가-힣]+) 직접 연결된 변경 기록이 없어 원인은 아직 정하지 않았습니다\.$/, (_, what) => `${what} No change is linked directly, so the cause is not decided yet.`],
    [re("관측 리소스 #개 \\(전체 항목 #건\\) 기준으로 실험실 데이터가 자동 동기화됩니다\\. 운영 환경과는 완전히 격리되어 있습니다\\."), (_, n, all) => `Lab data syncs automatically from ${count(n, "observed resource")} (${count(all, "item")} in total). It is fully isolated from the live environment.`],
    // A page with no data yet, or a request that failed
    [/^전체 누계: 감사 ([\d,]+)건 · 준수 ([\d,]+) · 승인 ([\d,]+) · 보류 ([\d,]+) · 정책 이탈 ([\d,]+)$/, (_, n, ok, yes, held, off) => `in total ${count(n, "audit record")}, ${ok} compliant, ${yes} approved, ${held} on hold, ${off} policy violations`],
    [/^실시간 (\w+) \(로컬 시각\): 이 구간 감사 기록 미측정 · (전체 누계: .+)$/, (_, period, all) => whole([all], (w) => `Live ${period} (local time): audit records in this period not measured, ${w}`)],
    [/^안전 관찰 ([\d.]+)% · 확인·승인 필요 미측정$/, (_, n) => `Observe only ${n}%, needs review or approval: not measured`],
    [/^(.+)에서 조건에 일치하는 규칙 점검이 없습니다$/, (_, where) => whole([where], (w) => `No rule check matches the conditions (${w})`)],
    [/^(\S+) 실측 데이터 다시 시도$/, (_, what) => `Load the live data again: ${what}`],
    [re("#건 · 최근 기록 없음"), (_, n) => `${n}, no recent records`],
    [/^(\S+) · 담당자 현황 미측정$/, (_, who) => `${who}, owners not measured`],
    [re("보완 필요 항목 #건 확인 · 백업 지정 필요"), (_, n) => `${count(n, "item needs", "items need")} attention, a backup owner is needed`],
    [/^입력하신 사건 추적 번호\((.+)\)에 연결된 워크플로 또는 감사 기록이 없습니다\. 최근 사건 목록으로 돌아가거나 다시 시도해 주세요\.$/, (_, id) => `No workflow or audit record is linked to trace ID ${id}. Go back to the recent events or try again.`],
    [/^현재 실시간 운영 이력에 연결할 수 없어 값을 표시하지 않습니다 \((.+)\)\.$/, (_, why) => whole([why], (w) => `The live operations history cannot be reached, so no values are shown (${w}).`)],
    [/^선택 대상\((.+)\)에서 관측된 직접·간접 파급 리소스가 없습니다\.$/, (_, what) => `No resource was observed to be affected by ${what}, directly or indirectly.`],
    [/^운영 이력에 기록된 제어 루프 라우팅 이벤트가 아직 없습니다 · 확인 (.+)$/, (_, at) => `No routing events of the control loop are recorded yet, checked ${at}`],
    [re("#종 URI"), (_, n) => count(n, "URI")],
    [/^연결 정상 · ([\d.]+ ?m?s) · (.+)$/, (_, took, at) => `Connected, ${took}, ${at}`],
    [/^확인 실패 (\d.+)$/, (_, at) => `The check failed at ${at}`],
    [/^마지막 기록 (\d.*) \((\d+)(초|분|시간|일) 전\)$/, (_, at, n, unit) => `last record ${at} (${n}${{ "초": "s", "분": "m", "시간": "h", "일": "d" }[unit]} ago)`],
    [/^운영 서비스 응답 일시 오류 \((\d+)\)( \(미측정\))?$/, (_, status, none) => `The operations service did not answer (${status})${none ? ", not measured" : ""}`],
    [/^실측 원장\((\w+)\): (.+)$/, (_, period, what) => whole([what], (w) => `Live ledger (${period}): ${w}`)],
    [/^현재 관측된 ([\d,]+)개 리소스\(([\d,]+)개 리소스 그룹(?:: (.+?))?(?: · 마지막 수집 (.+?))?\) 중 일치 항목이 없습니다\. 찾는 리소스가 보이지 않으면 관측 범위에서 구독·리소스 그룹 수집 여부를 확인하세요\.$/,
      (_, n, groups, names, at) => `No match among ${count(n, "observed resource")} (${count(groups, "resource group")}${names ? `: ${names}` : ""}${at ? `, last collected ${at}` : ""}). If a resource is missing, check in the observed scope whether its subscription and resource group are collected.`],
    [/^Advisor 평가 임계치 · Right-sizing 정책 \(저CPU ([\d.]+)% · (\w+)\)$/, (_, cpu, term) => `Advisor thresholds and right-sizing policy (low CPU ${cpu}%, ${term})`],
    [/^상태 모니터링 · ([A-Z][a-z]+): (.+)$/, (_, who, what) => whole([what], (w) => `State monitoring, ${who}: ${w}`)],
    [re("(.+): 온톨로지 리소스 그래프 반영 · 누적 #건 \\(관찰 전용\\)"), (_, name, n) => (korean(name) ? "" : `${name}: added to the ontology resource graph, ${n} in total (observe only)`)],
    [re("완료 · 사용 중 \\(# 리소스\\)"), (_, n) => `Done, in use (${count(n, "resource")})`],
    [/^주 담당: (.+) · 백업: (.+) · 클릭하여 계약 확인$/, (_, a, b) => whole([a, b], (x, y) => `Primary: ${x}. Backup: ${y}. Click to see the contract`)],
    [/^실시간 원장 동기화 정상 · 최근 대상: (.+?)(?: \((.+)\))? · DB 응답 (.+)$/, (_, target, what, lat) => whole([what || ""], (w) => `History is synced live. Latest target: ${target}${w ? ` (${w})` : ""}, DB response ${lat}`)],
    [/^실시간 원장 동기화 정상 · 관측 (.+) · DB 응답 (.+)$/, (_, seen, lat) => whole([seen], (s) => `History is synced live. Observed: ${s}, DB response ${lat}`)],
    [/^(.+) 기준 1~3단계 실측 \(([\d,]+)개\)( · 클릭하여 상세 보기)?$/, (_, name, n, click) => `${n} measured in steps 1 to 3 from ${name}${click ? ". Click to see details" : ""}`],
    [/^(.+) · 클릭하여 상세 보기$/, (_, name) => whole([name], (w) => `${w}. Click to see details`)],
    [/^(.+) · (.+) \((.+)\) · 클릭해 (이 리소스 중심 관계 탐색|상세 인스펙터 열기)$/, (_, name, kind, where, act) => (korean(name) ? "" : whole([kind, where], (k, w) => `${name}, ${k} (${w}). Click to ${act.startsWith("이") ? "see the relations around this resource" : "open the detail inspector"}`))],
    [/^(.+\([A-Z][A-Za-z]+\) · [①-⑥] .+?) · (?:([\d,]+)개 연결 · 클릭해 1-Hop 관계 포커스|유입 ([\d,]+) \/ 유출 ([\d,]+))$/, (_, node, n, a, b) => whole([node], (w) => (n ? `${w}, ${count(n, "link")}. Click to focus on its direct relations` : `${w}, ${a} in, ${b} out`))],
    [/^(.+) \(([A-Z][A-Za-z]+)\) 중심 1단계 관계( · 클릭하여 상세 보기)?$/, (_, name, id, click) => whole([name], (w) => `Direct relations of ${w} (${id})${click ? ". Click to see details" : ""}`)],
    [re("버전 v([\\d.]+) · 유입 # \\/ 유출 #"), (_, v, a, b) => `Version v${v}, ${a} in, ${b} out`],
    [/^(.+) · (자동·관측 처리|SRE 이상·보류|보안·위험 관문|담당자 승인)$/, (_, at, what) => `${tr(at)}, ${{ "자동·관측 처리": "automatic and observed", "SRE 이상·보류": "SRE anomalies and holds", "보안·위험 관문": "security and risk gate", "담당자 승인": "owner approval" }[what]}`],
    [re("구간 전체 #건 중 (.+) 항목"), (_, n, what) => `Out of ${count(n, "record")} in this period: ${{ "SRE·보류": "SRE and holds", "보안·위험 관문": "security and risk gate" }[what] || tr(what)}`],
    [re("구간 전체 #건 \\(자동 # · SRE # · 위험관문 # · 승인 #\\)"), (_, n, a, b, c, d) => `${count(n, "record")} in this period (${a} automatic, ${b} SRE, ${c} risk gate, ${d} approval)`],
    [re("(\\S+) · Total #건 · Risk #건 · Audit #건"), (_, at, a, b, c) => `${at}: ${a} in total, ${b} risky, ${c} audit`],
    [re("취약점 등급 필터 적용: #건 표시"), (_, n) => `Severity filter applied: ${n} shown`],
    [/^(\S+) 선택$/, (_, name) => (korean(name) ? "" : `Select ${name}`)],
    [/^(.+) \((.+)\) · 클릭해 (이 노드 중심으로 이동|상세 인스펙터 열기)$/, (_, name, id, act) => whole([name], (w) => `${w} (${id}). Click to ${act.startsWith("이") ? "center this node" : "open the detail inspector"}`)],
    [re("Private Endpoint #개 · VNet #개 · Subnet #개 · NSG #개 · 기준 (.+)"), (_, a, b, c, d, at) => `${count(a, "private endpoint")}, ${count(b, "VNet")}, ${count(c, "subnet")}, ${count(d, "NSG")}, as of ${tr(at)}`],
    [/^(\d)단계 파급 · (.+?) — (조회 전용.+)$/, (_, s, kind, note) => whole([kind, note], (k, n) => `Step ${s} effect, ${k}: ${n}`)],
    [/^변경 중심 대상 \((.+?)\) — (조회 전용.+)$/, (_, kind, note) => whole([kind, note], (k, n) => `Center of the change (${k}): ${n}`)],
    [/^(\d)단계 파급 · (.+)$/, (_, s, kind) => whole([kind], (k) => `Step ${s} effect, ${k}`)],
    [/^변경 중심 대상 \((.+)\)$/, (_, kind) => whole([kind], (k) => `Center of the change (${k})`)],
    [/^조회 전용 시뮬레이션입니다\. '(.+)' 경로의 '(.+)' 관계를 통해 (\d)단계 범위에서 영향을 받는 (.+) 리소스이며, 7대 안전장치 및 사전 승인 검증 대상입니다\.$/, (_, path, link, s, kind) => whole([link, kind], (l, k) => `This is a read-only simulation. The change reaches this resource (${k}) in step ${s}, through the '${l}' relation on the path '${path}'. It needs the 7 safeguards and an approval first.`)],
    [/^조회 전용 시뮬레이션입니다\. (.+) '(.+)' 변경 전 7대 안전장치\(중지 조건·검증된 롤백·영향 범위 한도·드라이런·잠금·멱등키·2단계 감사\) 및 담당자 승인 검증이 필수입니다\.$/, (_, kind, name) => whole([kind], (k) => `This is a read-only simulation. A change to '${name}' (${k}) needs the 7 safeguards (stop condition, tested rollback, blast radius limit, dry run, lock, idempotency key, two-phase audit) and the approval of an owner.`)],
    [re("1단계 # · 2단계 # · 3단계 #(?: · (A\\d))?"), (_, a, b, c, lv) => `Step 1: ${a}, step 2: ${b}, step 3: ${c}${lv ? `, ${lv}` : ""}`],
    [re("(.+) · (.+) · (A\\d) \\((1단계 .+)\\)"), (_, name, kind, lv, steps) => whole([kind, steps], (k, s) => `${name}, ${k}, ${lv} (${s})`)],
    [re("전체 #건 중 (.+) 비중입니다\\."), (_, n, what) => whole([what], (w) => `Share of '${w}' in all ${count(n, "record")}.`)],
    [/^(.+) 구성 비중입니다\.$/, (_, what) => whole([what], (w) => `Breakdown of ${w}.`)],
    [re("동일한 주기적 제어 루프 관측·평가 이벤트 #건\\(\\x23(\\d+) \\x7e \\x23(\\d+)\\)을 최신 1건으로 접어 표시했습니다\\. 상단 '반복 관측 접기'를 해제하면 전체 원장 행을 볼 수 있습니다\\."), (_, n, a, b) => `${n} repeated control loop events (#${a} to #${b}) are folded into the latest one. Turn off 'Fold repeated observations' above to see every row.`],
    [re("#건 묶음"), (_, n) => `Group of ${n}`],
    [/^클릭하면 (.+) 값을 클립보드에 복사합니다\.$/, (_, v) => `Click to copy ${tr(v)} to the clipboard.`],
    [re("연관 전이 #건 · 추측 금지(?: · 클릭 또는 Enter로 하단 근거 고정)?"), (all, n) => `${count(n, "related transition")}, no guessing${all.includes("Enter") ? ". Click or press Enter to pin the evidence below" : ""}`],
    [re("직접 상태 전이 없음 · 연관 전이 #건 · 추측 금지"), (_, n) => `No direct state transition, ${count(n, "related transition")}, no guessing`],
    [re("연관 전이 #건 · 가설 #건 대조"), (_, a, b) => `${count(a, "related transition")} compared with ${count(b, "hypothesis", "hypotheses")}`],
    [/^(.+) · 클릭하여 단계별 흐름 연동$/, (_, parts) => {
      const out = list(parts);
      return korean(out) ? "" : `${out}. Click to show it in the step flow`;
    }],
    [/^(\S+) 사건의 6단계 안전 실행 흐름 중 (\d)\. (.+) 상태입니다\.( 클릭하면 해당 단계로 이동합니다\.)?$/, (_, id, n, step, click) => whole([step], (s) => `Step ${n} of 6 in the safe run of ${id}: ${s}.${click ? " Click to go to this step." : ""}`)],
    [/^(?:Live )?실측 데이터 조회 중\.\.\. · 읽기 전용 격리 경계는 그대로 유지됩니다\.$/, () => "Loading live data... It stays read-only and isolated."],
    [re("전체 항목 #건 기준으로 실험실 데이터가 자동 동기화됩니다\\. 운영 환경과는 완전히 격리되어 있습니다\\."), (_, n) => `Lab data syncs automatically from ${count(n, "item")}. It is fully isolated from production.`],
    [/^연결 상태: (.+) · 격리 범위: 읽기 전용$/, (_, st) => whole([st], (s) => `Connection: ${s}. Isolation: read-only`)],
    [re("운영 이력 순번 \\x23(\\d+)(?: · 동기화 기준 \\x23(\\d+))?(?: · 확인 \\x23(\\d+))?"), (_, a, b, c) => `Operations history #${a}${b ? `, synced to #${b}` : ""}${c ? `, check #${c}` : ""}`],
    [re("실측 · 관측 리소스 · 집계: 리소스 # · 집계 # \\(읽기 전용 격리\\)"), (_, a, b) => `Live, observed resources and totals: ${count(a, "resource")}, ${count(b, "total")} (read-only, isolated)`],
    [re("실측 · 최근 7일 · 누적 호출: 7일 #회 · 누적 #회 \\(읽기 전용 격리\\)"), (_, a, b) => `Live, calls: ${a} in 7 days, ${b} in total (read-only, isolated)`],
    [re("실측 · 규칙·AI 참조 비교: 임베딩 # · AI 응답 # · 관계 # \\(읽기 전용 격리\\)"), (_, a, b, c) => `Live, rules and AI context compared: ${count(a, "embedding")}, ${count(b, "AI answer")}, ${count(c, "relation")} (read-only, isolated)`],
    [re("실측 · 연동 카탈로그 · 이력: (.+) · 이력 #건 \\(읽기 전용 격리\\)"), (_, cat, n) => whole([cat], (c) => `Live, integration catalog and history: ${c}, ${count(n, "record")} (read-only, isolated)`)],
    [re("실측 · 보안 탐지 · 활성 신호: 누적 탐지 # · 활성 # \\(읽기 전용 격리\\)"), (_, a, b) => `Live, security detections and signals: ${a} detected in total, ${b} active (read-only, isolated)`],
    [/^(보존 정책 · MCP 카탈로그 표 읽기 점검|운영 이력 표 읽기 점검) \((.+)\)$/, (_, what, st) => whole([what, st], (w, s) => `${w} (${s})`)],
    [re("현재 화면 \\((\\d+)px → (\\d+)px\\)"), (_, a, b) => `This screen (${a}px → ${b}px)`],
    [/^하루 (\S+) \((저장됨|기본값)\)$/, (_, amount, kind) => `${amount} a day (${kind === "저장됨" ? "saved" : "default"})`],
    [/^(\S+) · 연결 차수 (\d+)$/, (_, name, n) => `${name}, ${count(n, "link")}`],
    [/^실측 자료 기반 Bragi 답변 작성 중… \(([\d.]+)초\)$/, (_, n) => `Bragi is writing the answer from the records… (${n} s)`],
    [/^AI 모델에 요청이 많아 잠시 기다리는 중… \(([\d.]+)초\)$/, (_, n) => `The AI model is busy, waiting a moment… (${n} s)`],
    [/^실측 자료 확보 \(Azure 리소스 ([\d,]+)건 · 미해결 인시던트 ([\d,]+)건 · 감사 ([\d,]+)건\) · Bragi 답변 작성 중…$/,
      (_, a, b, c) => `Records read (${count(a, "Azure resource")}, ${count(b, "open incident")}, ${count(c, "audit record")}). Bragi is writing the answer…`],
  ];

  window.fdaiV1I18n.registerRules(RULES.map(([pattern, fn]) => [pattern, (...m) => fn(...m) || m[0]]), true);
})();
