// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

"use strict";
// English mode on the console screens: whole sentences, never half of one, and Korean restored as it was.
const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");

const ROOT = path.join(__dirname, "..");
const HANGUL = /[가-힣]/;
const read = (root, file) => fs.readFileSync(path.join(root, file), "utf8")
  .replace(/^\s*(?:\/\*|<!--) @include: (\S+) (?:\*\/|-->)\s*$/gm, (_, part) => read(root, part));

const PAGE_CATALOG = {
  overview: "overview/scripts/00-overview-i18n.js",
  operations: "operations/scripts/00-i18n-operations.js",
  agents: "agents/scripts/00-i18n.js",
  evidence: "evidence/scripts/00-evidence-i18n.js",
  governance: "governance/scripts/00-i18n-catalog.js",
  settings: "settings/scripts/00-settings-i18n.js",
  labs: "labs/scripts/00-labs-i18n.js",
  chat: "chat/scripts/00-chat-i18n.js",
};

// `languages` is what the browser asks for. `ready` and `timers` collect the start-up callbacks, for a test to run.
function loadEngine(page, { catalog = true, languages = [], ready = [], timers = [] } = {}) {
  const window = {
    location: { search: "" }, navigator: { languages }, addEventListener() {}, setTimeout: (run) => timers.push(run), requestAnimationFrame() {}, dispatchEvent() {},
    localStorage: { getItem: () => null, setItem() {} },
    document: {
      documentElement: { lang: "ko", setAttribute() {} }, readyState: "loading",
      addEventListener: (name, run) => { if (name === "DOMContentLoaded") ready.push(run); },
    },
    URLSearchParams, WeakMap, Node: {}, Element: function Element() {}, CustomEvent: function CustomEvent() {}, Event: function Event() {}, console,
  };
  window.window = window;
  vm.createContext(window);
  vm.runInContext(read(path.join(ROOT, "templates"), PAGE_CATALOG[page]), window);
  vm.runInContext(read(path.join(ROOT, "assets"), "js/fdai-console-i18n.js"), window);
  if (catalog) vm.runInContext(read(path.join(ROOT, "assets"), "js/fdai-console-i18n-catalog.js"), window);
  return Object.assign(window.fdaiV1I18n, { run: (code) => vm.runInContext(code, window) });
}

const CASES = {
  chat: [
    ["표 복사", "Copy table"],
    ["3행 · 헤더 클릭 정렬", "3 rows · Click header to sort"],
    ["알림 1,231건", "1,231 alerts"],
    ["Azure 리소스 실측 (580건 · 대표 pep-a.nic.1)", "Live Azure resources (580, such as pep-a.nic.1)"],
    ["보안 규칙 · 통제 실측 (규칙 53개 · 통제 530개)", "Live security rules and controls (53 rules, 530 controls)"],
    ["온톨로지 리소스 · 스냅샷 검색", "Ontology resources, snapshot search"],
    ["이 답변은 기록을 조회하지 않아 출처가 없습니다.", "This answer read no records, so it has no sources."],
  ],
  labs: [
    ["누적 보안 발견 항목 1,354건 · 활성 점검 신호 40건", "Security findings in total: 1,354 · active check signals: 40"],
    ["관측 리소스 759개 (전체 항목 34,934건) 기준으로 실험실 데이터가 자동 동기화됩니다. 운영 환경과는 완전히 격리되어 있습니다.", /^Lab data syncs automatically from 759 observed resources /],
    ["확인 실패 12/27/2026, 16:41:01 KST", "The check failed at 12/27/2026, 16:41:01 KST"],
    ["연결 정상 · 2.33s · 12/27/2026, 16:41:10 KST", "Connected, 2.33s, 12/27/2026, 16:41:10 KST"],
    ["✓ 임베딩 57건 (57.6%) → 규칙 42건 (42.4%)", "✓ Embeddings 57 (57.6%) → rules 42 (42.4%)"],
    ["자동 점검 규칙 우선 (T0) · 근거 겹침률 자동 점검 측정 총 99건", "Rules first (T0), evidence overlap: 99 automatic check measurements in total"],
    ["운영 이력 순번 #12 · 동기화 기준 #34 · 확인 #5", "Operations history #12, sync point #34, check #5"],
    ["test-pool-01 선택", "Select test-pool-01"],
    ["기준 스냅샷 #222 (리소스 757개 · 전체 항목 22,841건)과 정책 규칙 52종으로 변경 영향을 사전 점검합니다.", /^Checks the impact of a change in advance with baseline snapshot #222 /],
    ["누적 모델 호출 61회 (임베딩 59 · AI 응답 2) · 정식 평가 미수집", "61 model calls in total (59 embeddings, 2 AI answers) · No formal evaluation yet"],
  ],
  overview: [
    ["캐시 적중률 (모든 모델 합계)", "Cache hit rate (all models together)"],
    ["gpt-x: 등급 미지정", "gpt-x: No tier set"],
    ["16:35:00 (로컬) · T1 0토큰 (0회) · T2 0토큰 (0회) · 등급 미지정 379,411토큰 (110회) · 비용 $0.00", "16:35:00 (local), T1 0 tokens (0 calls), T2 0 tokens (0 calls), no tier set 379,411 tokens (110 calls), estimated cost $0.00"],
    ["운영 서비스 응답 일시 오류 (503) (미측정)", "The operations service did not answer (503), not measured"],
    ["현재 관측된 0개 리소스(0개 리소스 그룹 · 마지막 수집 Dec 27 16:40:33) 중 일치 항목이 없습니다. 찾는 리소스가 보이지 않으면 관측 범위에서 구독·리소스 그룹 수집 여부를 확인하세요.", /^No match among 0 observed resources \(0 resource groups, last collected Dec 27 16:40:33\)\./],
    ["750건 (취약점 1건 포함)", "750 (1 vulnerability included)"],
    ["◀ 마지막 기록 구간 보기 (16:35:00 · 6건)", "◀ Show the last period with records (16:35:00, 6 records)"],
    ["구간 전체 20건 (자동 8 · SRE 6 · 위험관문 4 · 승인 2)", "20 records in this period (8 automatic, 6 SRE, 4 risk gate, 2 approval)"],
    ["Live event detected: agent.drift (상태 모니터링 · Heimdall)", /^Live event detected: agent\.drift \(State monitoring, Heimdall\)$/],
    ["리소스와 연결 관계 · 12 Azure resources", "Resources and links: 12 Azure resources"],
    ["정상 준수 · 안전 관찰 현황 (30일)", /^Compliant and observe-only status \(30 days\)$/],
    ["시나리오 검증 119 / 427건 통과 (미통과 항목은 실제 적용 차단)", "119 of 427 scenario checks passed (items that did not pass cannot be promoted)"],
    ["35.3% · 활성 33건 · 추정 연 $32,059", "35.3%, 33 active, estimated $32,059 a year"],
    ["11/25, 점검 1건, 담당자 승인 요청 12건", "11/25, 1 check, 12 approval requests"],
    ["확인·승인 0건", "0 for review or approval"],
    ["장애 2건 · 승인 3건 (전체 범위)", "Incidents 2 · approvals 3 (all scopes)"],
    ["장애 미측정 · 승인 미측정", "Incidents not measured · approvals not measured"],
    ["12/28 13:00부터", "From 12/28 13:00"],
    ["로그 오류가 평소보다 급증함: 확인 필요로 판정", "Log errors rose far above normal: judged as needing review"],
    ["승인 요청: 1시간 동안 설정이 12번 바뀜", "Approval requested: Settings changed 12 times in one hour"],
    ["장애 해결: Azure 쪽 문제로 리소스 중단", "Incident resolved: Resource down, reported by Azure"],
    ["사람에게 알림 · 심각도 높음", "Sent to a person · Severity high"],
    ["약 1시간 뒤 메모리 사용률 90% 도달 예상", "Memory usage may reach 90% in about 1 hour"],
    ["Bragi 에이전트 상태가 바뀜", "Status of agent Bragi changed"],
    ["보안 · 대상 1개", "Security, 1 target"],
    ["구독 11111111-222… (비활성 · 실행 1회)", /^Subscription 11111111-222… \((?:Inactive|Disabled) · 1 run\)$/],
    ["구독 11111111… · 대화 #2", "Subscription 11111111… · Conversation #2"],
    ["연결 구독 11111111… (실측)", "Connected subscription 11111111… (Live)"],
  ],
  operations: [
    ["기준선 미확인 12건 · 코드 점검 미수집 (이 에디션에 코드 보안 없음) · 클라우드 점검 19건 · 공용망 리소스 0개 (연결 27건) · 외부 노출(EASM) 관측 미수집", /^Baseline not known 12 · Code not checked .* · External Exposure \(EASM\) not collected$/],
    ["취약점 등급 필터 적용: 3건 표시", "Severity filter applied: 3 shown"],
    ["대상 구독 11111111 · 발생 12/25/2026, 11:30:21 KST", "Target Subscription 11111111 · At 12/25/2026, 11:30:21 KST"],
    ["CVE-2026-1 · pillow (12.2.0) 취약 패키지", "CVE-2026-1 · Vulnerable package pillow (12.2.0)"],
    ["12/18 금 01:00–01:30 (KST) · 총 24건 (자동 점검 22 · 승인 2 · 차단 0)", "Fri 12/18 01:00-01:30 (KST), 24 items (22 automatic, 2 for approval, 0 blocked)"],
    ["workers (서브넷)에서 'Secure transfer 미준수' 항목이 탐지되었습니다. (영향 대상 13건 · Azure Policy 정책 점검 (e71308d3…))", "Found on workers (subnet): 'Secure transfer not met' (13 affected targets, Azure Policy check (e71308d3…))"],
    ["+ 컨테이너 반복 재시작 급증 기준 → 5 (관찰 전용 검토 초안)", /^\+ .+ → 5 \(draft to review, observe only\)$/],
    ["사유: 기록 없음", "Reason: No records"],
    ["kv-a(키 자격 증명 모음 (Key Vault))의 'Key Vault baseline' 설정 기준 평가 결과는 '보안 기준 이탈'입니다 (사유: 기록 없음). 조회 전용이며 자동 덮어쓰기를 수행하지 않습니다.", /^kv-a \(Key Vault\): the baseline .+ Read-only, nothing is overwritten\.$/],
  ],
  agents: [
    ["agents 실측 데이터 다시 시도", "Load the live data again: agents"],
    ["0건 · 최근 기록 없음", "0, no recent records"],
    ["보완 필요 항목 1건 확인 · 백업 지정 필요", "1 item needs attention, a backup owner is needed"],
    ["네트워크 구성 정기 점검 완료 (상태: partial · 수집: 부분 수집)", "Regular check completed: network configuration (state: partial, collection: partly collected)"],
    ["게스트 로그 정기 점검", "Regular check: guest logs"],
    ["정기 점검 일괄 완료 (운영 로그 · 활동 기록 외 2종)", /^Regular checks completed \(.+ and 2 more\)$/],
    ["Forseti 에이전트 아이콘", "Forseti agent icon"],
    ["관찰 전용 (리소스 미변경) · 상관 작업 40단계", "Observe only (no resource changed), 40 linked steps"],
  ],
  evidence: [
    ["최근 운영 이력 무결성 100%", "Integrity of the latest history: 100%"],
    ["인과 경로 없음 · 클릭하여 상세 확인", "No causal path · Click for details"],
    ["원인에서 제외", "Ruled out as a cause"],
    ["무관한 관측 전이 5건 원인에서 분리", "5 unrelated state changes were ruled out"],
    ["다중 가설 비교 (채택 · 판단 보류 (정보 부족) · 반증 기각)", "Competing Hypotheses (Adopted · Held · Refuted)"],
    ["Resource reported Unavailable (cause: unplanned) 직접 연결된 변경 기록이 없어 원인은 아직 정하지 않았습니다.", "Resource reported Unavailable (cause: unplanned) No change is linked directly, so the cause is not decided yet."],
    ["실시간 모니터링에서 보기", /^View in /],
    ["입력하신 사건 추적 번호(signal-1)에 연결된 워크플로 또는 감사 기록이 없습니다. 최근 사건 목록으로 돌아가거나 다시 시도해 주세요.", /^No workflow or audit record is linked to trace ID signal-1\./],
    ["signal drift 점검", "Check of signal drift"],
    ["6단계 운영 이력 변경 불가 운영 이력 기록 (Saga)", "Step 6 Operations history: tamper-proof record (Saga)"],
    ["운영 이력 #12 → #11 체인 연결 일치 · 누락 0건", "History #12 → #11: chain link matches, 0 missing"],
    ["정책·위험 평가 기록 1건이 규칙 기반으로 점검되었습니다.", "1 policy or risk record was checked by rules."],
    ["대상 리소스 미지정 상태의 '워크로드 재시작' 이벤트가 무결성 체인에 봉인되었습니다.", /^No target resource given\. .+ was added to the hash chain\.$/],
    ["표시 3 / 로드 50건 · 행 클릭 시 상세 근거", "Showing 3 of 50 loaded, click a row for the evidence"],
    ["표시 5 / 5종", "Showing 5 / 5 reports"],
    ["보안 · Entra 로그인·감사 로그 종합 분석 보고서", "Security · Entra Sign-in and Audit Log Report"],
    ["최근 7일 동안 Entra 로그인·디렉터리 감사 총 3,335건을 평가해 고위험 이상 신호 99건과 특권 역할·앱 시크릿·CA 정책 변경 82건을 탐지했습니다.", /^Last 7 days: checked 3,335 Entra .+ found 99 high-risk signals and 82 changes /],
    ["심각도 높음 · 담당자 승인 대기열에 11건 대기 중 · 대상 리소스 11개 (전체 범위 기준)", "Severity High · 11 waiting for approval · 11 target resources (All scopes)"],
    ["주의 항목 694건 (중요·높음 61건) · 진행 중 장애 1건", "694 items need attention (61 critical or high) · 1 active incident"],
    ["수집 완료 · 602 / 917개 · 미해결 점검 694건", /^Collected · 602 \/ 917.* · 694 open findings$/],
    ["전체 연결 범위 (917개 리소스) (917 / 전체 917개)", "All Connected Scopes (917 resources) (917 of 917)"],
    ["실제 보안 · Entra 로그 데이터 (읽기 전용 · Zero-PII · 선택 범위(구독 ddcc51…973d)의 리소스·장애·승인·점검 결과 집계 · 감사 이력과 코드 보안은 전체 범위)", /^Live security and Entra log data \(read-only .+cover all scopes\)$/],
    ["식별된 사이트 로그인 화면 캡처 · 정상/문제 점검", "Login screens of discovered sites · Health check"],
    ["정기 발송 일정 등록", "Save schedule"],
  ],
  governance: [
    ["5. 독립 지표 검증 · Saga 감사 봉인 (Vidar·Saga): Verify & Audit (Vidar·Saga)", "5. Independent metric check, sealed by Saga (Vidar·Saga): Verify & Audit (Vidar·Saga)"],
    ["위반이 탐지된 규칙", "Rules with violations"],
    ["Defender for Cloud가 보고한 CVE 중 53건은 대상 리소스가 현재 인벤토리에 없어 탐지에서 제외했습니다. 삭제된 리소스의 기록일 수 있습니다.", "53 CVEs that Defender for Cloud reports are left out, because the resource is not in the current inventory. It may have been deleted."],
    ["Defender for Cloud가 Azure 리소스 20개에서 이 취약점을 보고하고 있습니다.", "Defender for Cloud reports this vulnerability on 20 Azure resources."],
    ["acr01 외 19개에서 Defender for Cloud가 탐지한 높음 (CVSS 미측정) 보안 취약점(CVE-2026-1)입니다.", "Defender for Cloud found CVE-2026-1 on acr01 and 19 more. Severity: High (CVSS not measured)."],
    ["코드 저장소 또는 컨테이너 이미지에서 탐지 (연결된 Azure 리소스 없음)", "Found in a code repository or container image (no linked Azure resource)"],
    ["탐지 규칙 카탈로그 · 탐지된 규칙 (26건)", "Rules with violations (26)"],
    ["평가 결과가 있는 규칙 64건에서 위반이 탐지되지 않았습니다.", "No violation was found by the 64 rules that have a result."],
    ["내 환경에서 탐지된 CVE (279건)", "CVEs found in my environment (279)"],
    ["내 환경에서 탐지된 CVE (미측정)", "CVEs found in my environment (not measured)"],
    ["참고용", "Reference only"],
    ["FDAI가 평가하지 않는 수집 규칙 8,518건", "8,518 collected rules that FDAI does not evaluate"],
    ["Azure Policy 정의에서 수집한 기준입니다. Azure Policy에 할당해야 준수 여부를 확인할 수 있습니다.", "These come from Azure Policy definitions. Assign the policy in Azure Policy to check them."],
    // A person approves every change, so the English never calls it automatic.
    ["관찰 전용 → 승인 후 실제 적용 전환 필수", "Observe only → applied after approval, needs promotion"],
    ["선택 대상(test-sub)에서 관측된 직접·간접 파급 리소스가 없습니다.", "No resource was observed to be affected by test-sub, directly or indirectly."],
    ["Test Item (TestItem) 중심 1단계 관계 · 클릭하여 상세 보기", "Direct relations of Test Item (TestItem). Click to see details"],
    ["버전 v1.2.0 · 유입 3 / 유출 4", "Version v1.2.0, 3 in, 4 out"],
    ["2-Hop 영향 범위 시뮬레이션 표시 중", "Showing the 2-hop blast radius simulation"],
    ["보호 설정을 끌 수 있는 권한을 아직 계산하지 않아 판정할 수 없습니다.", /^Not judged: /],
    ["위험 높음 (A3) · 총 306개 영향 · 조회 전용", "Risk: high (A3), 306 resources affected, read-only"],
    ["1단계 이내 표시 · 누적 70개", "Within 1 step, 70 in total"],
    ["직접 영향 1건", "1 direct effect"],
    ["컨테이너 앱 · 직접 영향 3", "Container App, 3 direct effects"],
    ["표시 25개 · 2단계 누적 1,070개", "Showing 25 of 1,070 within 2 steps"],
    ["규칙 기반 99.8%", "Rules 99.8%"],
    ["내 환경 1건", "1 in my environment"],
    ["WARA 규칙 비활성(OFF) 1건", "1 WARA rule off"],
  ],
  settings: [
    ["사람에게 승인 요청", "Asked a person for approval"],
    ["가상 머신 (VM) × 8", /^virtual machine \(VM\) × 8$/i],
    ["Azure 역할 부여: Contributor (승인 목록에 없는 사용자) [role=Contributor]", "Azure role assigned: Contributor (the caller is not on the approved list) [role=Contributor]"],
    ["링크 복사: /overview", "Copied the link: /overview"],
    ["연결할 메신저", "Messenger to connect"],
    ["Telegram 연결 요약", "Telegram connection summary"],
    ["0/8회", "0 of 8"],
    ["미측정 (2개 서비스 미연결)", "not measured (2 services not connected)"],
    ["마지막 검증: 확인 중", "Last checked: checking"],
    ["조회에 실패했습니다 · Monitoring Reader", "The query failed, Monitoring Reader"],
  ],
};

for (const [page, cases] of Object.entries(CASES)) {
  test(`${page}: sentences with values are translated as a whole`, () => {
    const i18n = loadEngine(page);
    for (const [ko, en] of cases) {
      const out = i18n.translate(ko);
      if (en instanceof RegExp) assert.match(out, en);
      else assert.equal(out, en);
      assert.doesNotMatch(out, HANGUL);
    }
  });
}

test("the incident and chart point drawer has no Korean left in English mode", () => {
  const i18n = loadEngine("overview");
  i18n.run(read(path.join(ROOT, "templates"), "shared/rule-text.js"));
  i18n.run(read(path.join(ROOT, "templates"), "overview/scripts/10-finding-drawer.js"));
  for (const ko of [
    "AKS 비공개 클러스터 구성 기준 미준수 · aks-lab",
    "서브넷 NSG 연결 미준수 · 리소스 13개",
    "서브넷 NSG 연결 미준수 · workers 외 12개",
    "workers 외 12개에서 확인된 문제: 서브넷 NSG 연결 미준수.",
    "Azure Policy (00000000) 미준수 · vm-a",
    "Key Vault용 Microsoft Defender 보호 플랜 비활성화 · Azure 구독 전체",
    "내용이 기록되지 않은 장애 · gpu-validation",
    "높음 · 미해결",
    "높음 · 규칙 위반",
    "12월 24일 22:39 감지 · 변경 안전",
    "INC-71290 · 12월 24일 22:39 감지",
    "상세 내용 · INC-71290",
    "최근 감지 · AKS 비공개 클러스터 구성 기준 미준수 · aks-lab",
    "이미 고쳐졌는지 먼저 확인",
    "심각도 높음 장애가 등록되었지만, 위반 규칙과 대상이 기록되지 않았습니다.",
    "gpu-validation에 심각도 높음 장애가 등록되었지만, 위반 내용이 기록되지 않았습니다.",
    "aks-lab에서 확인된 문제: 서브넷 NSG 연결 미준수.",
    "같은 규칙을 위반한 다른 리소스 (전체 위반 9개 중 일부)",
    "차트 구간에서 4번 감지됨 (11:03:22, 10:03:20, 09:03:19 …)",
    "이 규칙으로 평가한 리소스 2개",
    "관찰 전용: FDAI가 설정을 직접 바꾸지 않습니다.",
  ]) assert.doesNotMatch(i18n.translate(ko), HANGUL, `${ko} => ${i18n.translate(ko)}`);
  assert.equal(i18n.translate("최근 감지 · AKS 비공개 클러스터 구성 기준 미준수 · aks-lab"), "Latest: AKS private cluster not met · aks-lab");
});

test("a value that was not measured never becomes a number or a certain statement", () => {
  const i18n = loadEngine("agents");
  const out = i18n.translate("월 12/21 00시 구간 (KST): 운영 이력 미측정 (수집된 데이터 없음 · 0건 대체 금지)");
  assert.match(out, /not measured/);
  assert.match(out, /no data collected/);
});

test("live states with values are whole English sentences", () => {
  const i18n = loadEngine("operations");
  for (const [ko, en] of [
    ["정책·보안 일괄 점검 · 1개 리소스 (위반 1 · 신규 +1/해소 -0)", "Policy and security batch check, 1 resource (1 violation, +1 new, -0 resolved)"],
    ["정기 정책 점검 · 5개 리소스 점검 결과: 준수 0건 · 위반 1건 (신규 +1, 해소 -0) · 추가 확인 필요 4건",
      "Regular policy check, 5 resources checked: 0 compliant, 1 violation (+1 new, -0 resolved), 4 need more checks"],
    ["PostgreSQL 유연한 서버(db-a 외 2대) 영역 중복 고가용성(HA) 일괄 활성화", "PostgreSQL flexible server (db-a and 2 more): turn on zone-redundant high availability (HA)"],
    ["A3 · DB 가용성 변경 (유지보수 창 권장)", "A3, change DB availability (maintenance window recommended)"],
    ["- complianceState = NonCompliant (3 VMs · Azure Backup 미등록)", "- complianceState = NonCompliant (3 VMs, not in Azure Backup)"],
    ["규칙 위반(1개 대상 (db-a) · Key Vault baseline)이 확인되었으며 Dry-Run · az CLI · Terraform 실행 가이드가 준비되었습니다. 조치 후 '상태 다시 확인'으로 해소를 확인하세요.",
      "Rule violation confirmed (1 target: db-a, Key Vault baseline). The dry run, az CLI and Terraform fix is ready. Apply it. Then press 'Check the state again'."],
    ["정상·억제율 미측정", "Normal or suppressed: not measured"],
    ["복원력 높음 장애", "Resilience incident, high"],
  ]) assert.equal(i18n.translate(ko), en);
});

test("before the English catalog has loaded, a script gets the Korean sentence and not half of it", () => {
  const ko = "35.3% · 활성 33건 · 추정 연 $32,059";
  assert.equal(loadEngine("overview", { catalog: false }).translate(ko), ko);
});

test("Korean chosen right after an English start is not switched back by the later start-up passes", () => {
  for (const chosen of ["ko", "en"]) {
    const ready = [];
    const timers = [];
    const engine = loadEngine("settings", { languages: ["en-US"], ready, timers });
    ready.forEach((run) => run());
    assert.equal(engine.getLang(), "en");
    assert.ok(timers.length >= 2, "the start in English schedules later passes");
    engine.setLang(chosen);
    timers.forEach((run) => run());
    assert.equal(engine.getLang(), chosen);
  }
});

test("rules registered first win over the broad page rules", () => {
  const i18n = loadEngine("overview");
  i18n.run('fdaiV1I18n.registerRules([[/^시험 문장 (.+)$/, () => "broad"]])');
  i18n.run('fdaiV1I18n.registerRules([[/^시험 문장 (\\d+)건$/, (_, n) => `whole ${n}`]], true)');
  assert.equal(i18n.translate("시험 문장 3건"), "whole 3");
  assert.equal(i18n.translate("시험 문장 셋"), "broad");
});

test("text a screen painted in Korean gets the same English the screen would write itself", () => {
  const i18n = loadEngine("settings");
  assert.equal(i18n.translate("시험용 문구 가나다"), "시험용 문구 가나다");
  assert.equal(i18n.t("시험용 문구 가나다", "Text for a test"), "시험용 문구 가나다");
  assert.equal(i18n.translate("시험용 문구 가나다"), "Text for a test");
  // The catalogs stay first, so a script cannot change the wording of a shared label.
  assert.equal(i18n.translate("준비됨"), "Ready");
  i18n.t("준비됨", "Something else");
  assert.equal(i18n.translate("준비됨"), "Ready");
});

test("a long text without an English version does not keep the translator busy", () => {
  const engine = loadEngine("governance");
  const step = (i) => `id: s${i} title: "없는 문장 ${i} · 모르는 말 (${i})" next: a → b / c`;
  const start = Date.now();
  engine.translate(Array.from({ length: 12 }, (_, i) => step(i)).join(" "));
  assert.ok(Date.now() - start < 2000, `it took ${Date.now() - start} ms`);
});

test("the screen catalogs hold English only, in ASCII punctuation, with no key twice", () => {
  for (const name of ["05-screen-text-overview-agents-evidence", "06-screen-text-ops-governance-settings", "07-screen-text-integrations", "09-screen-text-other-states", "10-screen-text-settings-states",
    "11-screen-text-labels-and-server-text",
    "13-page-text-overview-to-chat", "14-page-text-governance", "15-page-text-settings-labs", "16-page-text-components",
    "19-page-text-empty-and-error-states", "20-page-text-ai-chat", "20-page-text-resource-screens"]) {
    const source = fs.readFileSync(path.join(ROOT, `assets/js/i18n-catalog/${name}.js`), "utf8");
    const window = { __FDAI_I18N_CATALOG__: {} };
    vm.runInNewContext(source, { window, Object });
    const entries = Object.entries(window.__FDAI_I18N_CATALOG__);
    assert.ok(entries.length > 100, name);
    for (const [ko, en] of entries) {
      assert.match(ko, HANGUL);
      assert.doesNotMatch(en, /[가-힣\u2013\u2014\u2018\u2019\u201c\u201d\u2026]/, `${name}: ${ko}`);
    }
    const keys = [...source.matchAll(/^  ("(?:[^"\\]|\\.)*"):/gm)].map((m) => m[1]);
    assert.equal(new Set(keys).size, keys.length, `${name} has a repeated key`);
  }
});

// A small DOM, enough for the observer: text nodes, attributes and a queue of mutation records.
function loadWithDom() {
  const frames = [];
  let observer = null;
  class FakeNode {
    constructor(type) { this.nodeType = type; this.parentElement = null; }
    contains(other) { for (let n = other; n; n = n.parentElement) if (n === this) return true; return false; }
  }
  class FakeText extends FakeNode {
    constructor(value) { super(3); this.nodeValue = value; }
  }
  class FakeElement extends FakeNode {
    constructor(...children) { super(1); this.tagName = "DIV"; this.attrs = new Map(); this.kids = []; children.forEach((c) => this.append(c)); }
    get children() { return this.kids.filter((c) => c.nodeType === 1); }
    get childElementCount() { return this.children.length; }
    matches(list) { return list.split(", ").includes(`.${this.className}`); }
    append(child) { child.parentElement = this; this.kids.push(child); observer?.records.push({ type: "childList", addedNodes: [child] }); }
    getAttribute(name) { return this.attrs.get(name) ?? null; }
    hasAttribute(name) { return this.attrs.has(name); }
    setAttribute(name, value) { this.attrs.set(name, value); }
    closest(selector) { for (let n = this; n; n = n.parentElement) if (selector === `.${n.className}`) return n; return null; }
  }
  const body = new FakeElement();
  const flat = (n) => [n, ...(n.kids || []).flatMap(flat)];
  const document = {
    body, title: "", readyState: "complete", addEventListener() {}, contains: (n) => body.contains(n),
    documentElement: { lang: "ko", setAttribute() {} }, head: { appendChild() {} }, createElement: () => ({}),
    createTreeWalker: (root, show) => { const all = flat(root).filter((n, i) => i === 0 || show !== 4 || n.nodeType === 3); let i = 0; return { currentNode: root, nextNode: () => all[++i] || null }; },
  };
  const window = {
    document, location: { search: "" }, addEventListener() {}, setTimeout() {}, dispatchEvent() {}, console, URLSearchParams,
    requestAnimationFrame: (fn) => frames.push(fn), localStorage: { getItem: () => null, setItem() {} },
    Node: { TEXT_NODE: 3, ELEMENT_NODE: 1 }, NodeFilter: { SHOW_ELEMENT: 1, SHOW_TEXT: 4 }, Element: FakeElement,
    CustomEvent: function CustomEvent() {}, Event: function Event() {},
    MutationObserver: class { constructor(cb) { this.cb = cb; this.records = []; observer = this; } observe() {} disconnect() {} takeRecords() { return this.records.splice(0); } },
  };
  window.window = window;
  vm.createContext(window);
  vm.runInContext(read(path.join(ROOT, "assets"), "js/fdai-console-i18n.js"), window);
  return { i18n: window.fdaiV1I18n, window, body, FakeText, FakeElement, frame: () => frames.splice(0).forEach((fn) => fn()) };
}

test("a sentence left half translated is finished later, and Korean comes back as it was", () => {
  const { i18n, window, body, FakeText } = loadWithDom();
  const ko = "시험 하나 · 시험 둘";
  const node = new FakeText(ko);
  body.append(node);
  i18n.registerCatalog({ "시험 하나": "Test one" });
  i18n.apply("en");
  // The big catalog is still loading, so the sentence stays whole.
  assert.equal(node.nodeValue, ko);
  window.__FDAI_I18N_CATALOG__ = {};
  i18n.apply("en");
  assert.equal(node.nodeValue, "Test one · 시험 둘");
  i18n.registerCatalog({ "시험 둘": "Test two" });
  i18n.apply("en");
  assert.equal(node.nodeValue, "Test one · Test two");
  i18n.apply("ko");
  assert.equal(node.nodeValue, ko);
});

test("a tooltip that repeats the text of its element follows the parts of that text", () => {
  const { i18n, window, body, FakeText, FakeElement } = loadWithDom();
  window.__FDAI_I18N_CATALOG__ = {};
  i18n.registerCatalog({ "시험 하나": "Test one", "시험 둘": "Test two" });
  const button = () => new FakeElement(new FakeElement(new FakeText("시험 하나")), new FakeElement(new FakeText("시험 둘")));
  // Copied in Korean, copied half translated by a script that says so, and a text of its own.
  const [copied, half, other] = [button(), button(), button()];
  copied.setAttribute("title", "시험 하나시험 둘");
  half.setAttribute("title", "Test one시험 둘");
  half.setAttribute("data-own-text", "data-ut-title title");
  other.setAttribute("title", "시험 둘");
  [copied, half, other].forEach((el) => body.append(el));
  i18n.apply("en");
  assert.equal(copied.getAttribute("title"), "Test one Test two");
  assert.equal(half.getAttribute("title"), "Test one Test two");
  assert.equal(other.getAttribute("title"), "Test two");
  i18n.apply("ko");
  assert.equal(copied.getAttribute("title"), "시험 하나시험 둘");
});

test("the English of a template is used after the console adds an icon, but not over other parts", () => {
  const { i18n, window, body, FakeText, FakeElement } = loadWithDom();
  window.__FDAI_I18N_CATALOG__ = {};
  const make = (className) => {
    const el = new FakeElement(new FakeText("시험 버튼"), new FakeElement());
    el.children[0].className = className;
    el.setAttribute("data-i18n-en", "Test button");
    el.setAttribute("data-own-text", "title");
    el.setAttribute("title", "시험 버튼");
    body.append(el);
    return el;
  };
  const [icon, part] = [make("cs-act-ico"), make("other")];
  i18n.apply("en");
  assert.equal(icon.kids[0].nodeValue, "Test button");
  assert.equal(icon.getAttribute("title"), "Test button");
  assert.equal(part.kids[0].nodeValue, "시험 버튼");
  i18n.apply("ko");
  assert.equal(icon.kids[0].nodeValue, "시험 버튼");
});

test("scripts that copy the text of an element into its tooltip name the tooltip", () => {
  for (const file of ["assets/js/shell/10-tail.js", "assets/js/live/02-humanizers-and-ticker.js", "templates/labs/scripts/01-lab-ids.js",
    "templates/agents/scripts/01-panel-fresh-ttl-ms.js", "templates/chat/scripts/01-chat-api_parts/part01.js"]) {
    assert.match(fs.readFileSync(path.join(ROOT, file), "utf8"), /setAttribute\("data-own-text"/, file);
  }
});

test("a release build embeds every part of the English catalog, in the same order", () => {
  const parts = (file) => [...fs.readFileSync(path.join(ROOT, file), "utf8").matchAll(/i18n-catalog\/([\w-]+\.js)/g)].map((m) => m[1]);
  const files = fs.readdirSync(path.join(ROOT, "assets/js/i18n-catalog")).sort();
  assert.deepEqual(parts("assets/js/fdai-console-i18n-catalog.js"), files);
  assert.deepEqual(parts("src/assets.rs"), files);
});

test("security finding sentences keep their evidence and lose their Korean", () => {
  const i18n = loadEngine("governance");
  const source = fs.readFileSync(path.join(ROOT, "assets/js/i18n-catalog/18-security-finding-sentences.js"), "utf8");
  const templates = [...source.matchAll(/^\s*\[?"((?:[^"\\]|\\.)*[가-힣](?:[^"\\]|\\.)*)"/gm)].map((m) => JSON.parse(`"${m[1]}"`));
  assert.ok(templates.length > 80);
  for (const ko of templates) {
    const out = i18n.translate(ko.replace(/\{\}/g, "7"));
    assert.doesNotMatch(out, HANGUL, ko);
  }
});

test("text rendered just before a translation pass is not lost", () => {
  const { i18n, body, FakeText, FakeElement, frame } = loadWithDom();
  i18n.registerCatalog({ "시험 하나": "Test one" });
  i18n.apply("en");
  const late = new FakeText("시험 하나");
  body.append(new FakeElement(late));
  // A page script asks for a pass on another part before the observer has run.
  i18n.apply("en", new FakeElement());
  frame();
  assert.equal(late.nodeValue, "Test one");
});

test("sentences that only live data produces are fully English, before and after the server rewrites a term", () => {
  const { translate } = loadEngine("settings");
  const cases = {
    "변경 불가 운영 이력 1,451건이 연속 해시 체인으로 기록되어 사후 변조 없이 검증 가능합니다.":
      "1,451 records in the immutable operations history are linked in a hash chain, so later changes can be detected.",
    "감사 원장 1,451건을 모두 확인했고, 안전 정책 위반은 0건입니다.":
      "All 1,451 audit records were checked. There are no safety policy violations.",
    "운영 이력 1,451건을 모두 확인했고, 안전 정책 위반은 0건입니다.":
      "All 1,451 audit records were checked. There are no safety policy violations.",
    "활성 운영 규칙 53개가 상시 평가 중이며, 위험 관문 평가 0건이 기록되었습니다.":
      "53 active rules are always evaluated, and 0 risk gate evaluations are recorded.",
    "(상위 500)": "(top 500)",
    "이벤트 읽기와 쓰기 정상 통과 · 응답 10.2 ms": "Event log read and write passed, 10.2 ms response",
    "○ 2단계 · 배포 환경 사전 점검": "○ Step 2: Deployment environment pre-check",
    "○ 1단계 · 라이선스 · 사용 권한 검증": "○ Step 1: check the license and access",
    "○ 6단계 · 제어 평면 · 관측 수집기 연결": "○ Step 6: connect the control plane and the collectors",
    "+ cost_center tag → (값 입력 필요) (관찰 전용 검토 초안)": "+ cost_center tag → (value required) (shadow-only review draft)",
  };
  for (const [ko, en] of Object.entries(cases)) assert.equal(translate(ko), en);
  for (const ko of [
    "최근 운영 이력 200건의 해시 연결 정상 통과",
    "현재 활성 T1 모델: t1-model · 서버 설정으로 지정됨 (속도 점검의 선택과 다름) · 배포된 후보 1개",
    "HTTPS 콜백 주소(https://console.example.com/x)가 자동 적용됩니다. Slack 앱의 Client ID만 입력하고 Client Secret은 환경변수(FDAI_SLACK_OAUTH_CLIENT_SECRET)에 보관하세요.",
  ]) assert.doesNotMatch(translate(ko), /[가-힣]/, ko);
});

test("what a new installation shows has an English text", () => {
  for (const [page, ko, en] of [
    ["labs", "- 온톨로지 기준선: 리비전 3 (규칙 53종)", "- Ontology baseline: revision 3 (53 rules)"],
    ["labs", "+ 운영 차단 여부: 없음 (읽기 전용 격리 · 운영 변경 없음)", "+ Blocks operations: no (read-only and isolated, no change to operations)"],
    ["governance", "안전 보류 12건 원인 질의", "Ask about 12 abstentions"],
    ["governance", "관리 리소스", "Managed resources"],
    ["governance", "실시간 연결 · 리소스 1,321개 · 81ms", "Live · 1,321 resources · 81ms"],
    ["overview", "21:33, 점검 5건, 담당자 승인 요청 2건", "21:33, 5 checked, 2 approval requests"],
    ["operations", "코드 점검 미수집 (이 에디션에 코드 보안 없음)", "Code not checked (this edition has no code security)"],
    ["operations", "스토리지 계정 보안 전송(HTTPS) 필수", "Secure transfer (HTTPS) on storage accounts"],
    ["operations", "위험 경로/탈출 심볼릭 링크 탐지 (usr/lib/a -> ../../usr/bin/b)", "Unsafe path or symbolic link that leaves the image (usr/lib/a -> ../../usr/bin/b)"],
    ["operations", "위험 경로/탈출 심볼릭 링크 탐지 (usr/lib/a -> ../../usr/bi", "Unsafe path or symbolic link that leaves the image (usr/lib/a -> ../../usr/bi"],
    ["operations", "컨테이너 이미지 기본 실행 사용자가 root(UID 0)로 설정됨", "The container image runs as root (UID 0) by default"],
    ["evidence", "대상 리소스 미지정 상태의 'enable diagnostic settings 조치' 조치를 관찰 전용으로 기록했습니다. 실제로 실행하지 않았습니다.",
      "Recorded 'enable diagnostic settings' in observe-only mode (target resource unspecified). Nothing was executed."],
  ]) assert.equal(loadEngine(page).translate(ko), en);
});

test("every Azure Policy name on the operations screens has an English text", () => {
  const i18n = loadEngine("operations");
  const names = read(path.join(ROOT, "templates"), "shared/rule-text.js").split("const AZURE_POLICY_DEF_KO = {")[1].split("};")[0];
  const left = [...names.matchAll(/: "([^"]+)"/g)].map((m) => m[1]).filter((ko) => HANGUL.test(i18n.translate(ko)));
  assert.deepEqual(left, []);
});

test("every fixed sentence of the dashboard and of a chart point has an English text", () => {
  const i18n = loadEngine("overview");
  const scripts = ["11-point-drawer.js", "12-dashboard-home.js"].map((file) => fs.readFileSync(path.join(ROOT, "templates/overview/scripts", file), "utf8"))
    .join("\n").replace(/^\s*(?:\/\/|\*|\/\*).*$/gm, "")
    // A text written next to its English text needs no catalog entry.
    .replace(/"(?:[^"\\\n]|\\.)*", "[^"\n가-힣]+"/g, (pair) => (/^"[^"]*[가-힣]/.test(pair) ? '""' : pair));
  const panel = fs.readFileSync(path.join(ROOT, "templates/overview/panels/dashboard.html"), "utf8");
  const texts = [...[...scripts.matchAll(/"((?:[^"\\\n]|\\.)*)"/g)].map((m) => m[1]), ...[...panel.replace(/<span[^>]*data-i18n-skip>[^<]*/g, "").matchAll(/>([^<>]+)</g)].map((m) => m[1].trim())]
    .filter((text) => HANGUL.test(text) && !/^\s/.test(text) && text !== "승인 미측정" && text !== "해결");
  assert.ok(texts.length > 150);
  assert.deepEqual([...new Set(texts)].filter((text) => HANGUL.test(i18n.translate(text))), []);
});

test("the list screens of the overview write each Korean text next to its English text", () => {
  for (const file of ["13-paged-table.js", "14-llm-cost.js", "15-operating-outcomes.js"]) {
    const source = fs.readFileSync(path.join(ROOT, "templates/overview/scripts", file), "utf8").replace(/^\s*(?:\/\/|\*|\/\*).*$/gm, "");
    // A text ends where its quote closes; a template may hold ${...} with quotes of its own.
    const literal = /"(?:[^"\\\n]|\\.)*"|`(?:[^`\\$]|\\.|\$(?!\{)|\$\{(?:[^{}`]|`[^`]*`|\{[^{}]*\})*\})*`/g;
    const all = [...source.matchAll(literal)];
    const alone = all.filter((m, i) => {
      // A template that calls a helper holds its own pairs, and `isEn ? "..." : "..."` names the English one first.
      if (!HANGUL.test(m[0]) || /(?:Tx|Count)\(/.test(m[0]) || /isEn \? "[^"]*" : $/.test(source.slice(0, m.index))) return false;
      const next = all[i + 1];
      const between = next ? source.slice(m.index + m[0].length, next.index) : "";
      return !next || HANGUL.test(next[0]) || !/^\s*(?:,|:|, en:)\s*$/.test(between);
    });
    assert.deepEqual(alone.map((m) => m[0]), [], file);
  }
});

test("the lab screens have no Korean left in English", () => {
  const i18n = loadEngine("labs");
  i18n.run(read(path.join(ROOT, "templates"), "labs/scripts/00b-labs-i18n-screens.js"));
  const dir = path.join(ROOT, "templates/labs/panels");
  const left = new Set();
  for (const file of fs.readdirSync(dir).filter((name) => !name.startsWith("components"))) {
    const html = fs.readFileSync(path.join(dir, file), "utf8").replace(/<!--[\s\S]*?-->|<(script|style)[\s\S]*?<\/\1>/g, "");
    const words = [...html.matchAll(/>([^<>]+)</g), ...html.matchAll(/\b(?:aria-label|title|placeholder|data-tip)="([^"]+)"/g)];
    words.map((m) => m[1].replace(/\s+/g, " ").trim()).filter((ko) => HANGUL.test(ko) && HANGUL.test(i18n.translate(ko))).forEach((ko) => left.add(`${file}: ${ko}`));
  }
  assert.deepEqual([...left], []);
});

test("every collection state of the detection screen has an English word", () => {
  const i18n = loadEngine("operations");
  const source = fs.readFileSync(path.join(ROOT, "templates/operations/scripts/05d-detection-screen.js"), "utf8");
  const own = vm.runInNewContext(`(${/const DET_WORD_EN = (\{.*?\});/.exec(source)[1]})`);
  const states = vm.runInNewContext(`(${/const detStateKo = [\s\S]*?const m = (\{[\s\S]*?\});/.exec(source)[1]})`);
  assert.ok(Object.keys(states).length > 5);
  assert.deepEqual(Object.values(states).filter((ko) => HANGUL.test(own[ko] || i18n.translate(ko))), []);
});

test("a conversation without a screen names the chat as its start", () => {
  const source = fs.readFileSync(path.join(ROOT, "templates/evidence/scripts/records/01-conversations.js"), "utf8");
  const start = (en) => vm.runInNewContext(`${/function cvStart\(raw\) \{[\s\S]*?\n    \}/.exec(source)[0]}; cvStart`, { gcTx: (ko, english) => (en ? english : ko) });
  for (const raw of ["온톨로지 · 활성 스코프", "Ontology · 활성 스코프"]) {
    assert.equal(start(true)(raw), "AI Chat");
    assert.equal(start(false)(raw), "AI 채팅");
  }
  assert.equal(start(false)("운영 / GPU 현황 (item=vm-a) · [focus::vm-a]"), "운영 / GPU 현황");
});
