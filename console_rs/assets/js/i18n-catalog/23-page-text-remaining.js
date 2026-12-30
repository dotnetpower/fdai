// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

/* English text that was still missing: names for screen readers, page help, first paint of a screen,
 * and samples in the component gallery. One entry is one whole phrase. */
Object.assign(window.__FDAI_I18N_CATALOG__, {
  // Page help
  "FDAI와 담당자가 언제 무엇을 했는지 남긴 기록입니다": "A record of what FDAI and people did, and when",
  "운영 안정성, 보안과 변경 안전, 비용 관리의 점검 결과와 해결할 일": "Check results and open work for reliability, security and change safety, and cost",
  "이번 달 Azure 비용과 월말 예상, 평소보다 늘어난 서비스, 절약 후보": "Azure cost this month, the month-end forecast, services that cost more than usual, and possible savings",
  "지금 일어난 장애와 할 일을 심각한 것부터 보여 줍니다": "Shows current incidents and what to do, the most serious first",
  "리소스와 개념의 관계, 판단이 나온 과정을 그림으로 보는 화면": "Shows how resources and concepts relate, and how a decision was made",
  "FDAI가 답할 때 근거로 쓰는 문서와 저장소를 확인합니다": "Check the documents and repositories that FDAI uses for its answers",
  "규칙 위반, 승인 요청, 기준 충족률과 규칙별 점검 결과": "Rule violations, approval requests, how many checks pass, and results by rule",
  "AI 호출과 토큰, 추정 비용, 규칙만으로 처리한 이벤트": "AI calls and tokens, estimated cost, and events handled by rules alone",
  "GitHub, GitLab, Azure DevOps의 문서를 읽어 AI 채팅의 근거로 씁니다": "Reads documents from GitHub, GitLab and Azure DevOps for answers in the AI chat",
  "실제로 발견된 문제와 답변할 항목을 먼저 보고, 탐지 규칙을 켜거나 끕니다": "See the problems that were found and the items to answer first, and turn detection rules on or off",
  "화면 표시, 시간대, AI 답변 형식": "Display, time zone, and the form of AI answers",
  "FDAI가 변경할 때 지켜야 하는 안전 기준과 승인 대기, 실행 단계": "The safety rules FDAI must follow for a change, waiting approvals, and the steps of a run",
  "서비스별 아키텍처와 연결": "Architecture and connections of each service",
  "운영 규칙과 대응 절차 문서를 찾고, 새로 쓰거나 파일로 올립니다": "Find operating rules and response procedures, write a new one, or upload a file",
  "상태 점검, 서비스와 데이터베이스의 응답, 외부 연결, 동작 로그": "Health checks, responses of services and the database, outside connections, and logs",

  // Overview
  "할 일 종류": "Kinds of work",

  // Operations, before the values arrive
  "확인 안 됨": "Not checked",
  "긴급·높음": "Critical and high",
  "담당자 없음": "No owner",
  "먼저 고칠 이슈": "Issues to fix first",
  "비밀 값 의심": "Possible secrets",
  "고친 버전이 나온 이슈": "Issues with a fixed version",
  "공격에 쓰이는 취약점": "Vulnerabilities used in attacks",
  "외부 접근이 열린 곳": "Open to outside access",
  "노출 · 설정 위험": "Exposure and settings",
  "사전 점검 신호": "Early check signals",
  "노출 미확인": "Exposure not checked",
  "실제로 반영되는 요청": "Requests that make a real change",
  "연습 질문": "Practice questions",
  "승인해도 리소스는 그대로입니다": "Approval does not change a resource",
  "뒤에서 기다리는 질문": "Questions waiting in line",
  "가장 빠른 기한": "Earliest deadline",
  "정렬: 기한 빠른 순": "Sort: deadline",
  "실제로 반영": "Makes a real change",
  "처리한 알림": "Alerts handled",
  "반복된 알림 종류": "Kinds of repeated alerts",
  "분석기 신호": "Analyzer signals",
  "알림 품질 측정 결과를 읽지 못했습니다.": "The alert quality results could not be read.",
  "잦은 알림이 없다는 뜻이 아닙니다. 연결을 확인한 뒤 다시 시도하세요.": "This does not mean that there are no frequent alerts. Check the connection and try again.",
  "선택할 규칙 없음": "No rule to choose",
  "표에서 '제안에 반영'을 누르거나 규칙을 고르세요.": "Press 'Add to proposal' in the table, or choose a rule.",
  "저장된 자동화": "Saved automations",
  "실제 적용으로 설정": "Set to apply changes",
  "최근 24시간에 끝남": "Finished in the last 24 hours",
  "정상으로 도는 작업": "Jobs that run well",
  "확인이 필요한 작업": "Jobs to check",
  "취약점 목록 동기화": "Vulnerability list sync",
  "지금 진행 중": "In progress now",
  "최근 7일 토론": "Debates in the last 7 days",
  "실패한 작업": "Failed jobs",
  "모든 단계": "All stages",
  "진행 전": "Not started",
  "지금 · 예정": "Now and next",
  "지난 일정": "Past",
  "예: 15분 동안 5회 이상": "Example: 5 or more in 15 minutes",
  "찾은 이슈를 읽는 중": "Reading the issues",
  "위험 목록을 읽는 중": "Reading the risks",
  "점검 결과를 읽는 중": "Reading the check results",
  "승인 요청을 읽는 중": "Reading the approval requests",
  "알림을 읽는 중": "Reading the alerts",
  "알림 품질을 읽는 중": "Reading the alert quality",
  "수집기 상태를 읽는 중": "Reading the collector states",
  "측정 중인 GPU": "GPUs measured",
  "평균 메모리 사용": "Average memory use",
  "확인할 GPU": "GPUs to check",
  "취약한 드라이버": "Vulnerable drivers",

  // Agents
  "숫자: 최근 7일 작업 · 실선: 보고 관계 · 흐르는 선: 지금 함께 일하는 경로": "Number: work in the last 7 days · Solid line: reports to · Moving line: working together now",
  "승인(Var) ≠ 실행(Thor)": "Approval (Var) ≠ execution (Thor)",

  // Governance
  "지금 위치": "Current position",
  "관계 그림. 끌거나 휠로 옮기고, Ctrl 키를 누른 채 휠로 확대합니다.": "Relationship diagram. Drag or scroll to move, and hold Ctrl while scrolling to zoom.",
  "구독 보안 점검": "Subscription security check",
  "\"PostgreSQL 연결 풀 포화 시 7대 안전장치와 담당자 승인 하에 격리 조치를 준비하는 Shadow 워크플로입니다.\"": "\"Shadow workflow that prepares an isolated action when the PostgreSQL connection pool is full, under seven safeguards and owner approval.\"",
  "\"영향 범위 · Rego 정책 가드\"": "\"Blast radius, Rego policy guard\"",
  "\"담당자 명시적 승인 관문\"": "\"Explicit owner approval gate\"",
  "\"격리 연결 풀 증설 (Shadow)\"": "\"Isolated connection pool increase (Shadow)\"",
  "\"독립 지표 검증 · Saga 감사 봉인\"": "\"Independent metric check, sealed by Saga\"",
  "\"영향 범위가 미측정이거나 롤백 검증이 없는 변경은 자동 차단되며, 승인자 자가승인을 금지합니다.\"": "\"A change without a measured blast radius or a tested rollback is blocked, and nobody approves their own request.\"",

  // Labs
  "// 실제 리소스 미변경 · 승인 후 Thor 파이프라인 실행": "// No resource changes. Thor runs the pipeline after approval",
  "# 사전 검증 조회 명령": "# Read-only commands for the check in advance",
  "\"주문 서비스 5xx 급증 인시던트의 근본 원인과 담당자를 분석해줘\"": "\"Find the root cause and the owner of the order service 5xx incident\"",
  "\"prod-orders-api 배포 전 폭발 반경과 변경 안전성을 사전 심사해줘\"": "\"Review the blast radius and safety of the change before prod-orders-api is deployed\"",
  "\"현재 구독의 주요 공격 경로와 외부 MCP 보안 위험을 점검해줘\"": "\"Check the main attack paths of this subscription and the security risks of outside MCP servers\"",
  "\"신뢰성 제약을 유지하면서 비용 절감 및 은퇴 대응 우선순위를 분석해줘\"": "\"Rank savings and service retirements without lowering reliability\"",
  "\"최근 운영 이력과 관련 런북 기준으로 현재 서비스 복구 절차를 요약해줘\"": "\"Summarize how to restore this service from the recent history and its runbooks\"",

  // Settings
  "순서": "Order",
  "첫 응답": "First response",
  "전체 응답": "Full response",
  "측정": "Measured",
  "자동으로 고름": "Chosen automatically",
  "등급": "Level",
  "할 수 있는 일": "What it can do",
  "쓰는 에이전트": "Agents that use it",
  "Azure AI 계정 주소": "Azure AI account address",
  "본인이 요청한 재시작을 직접 승인": "Approve your own restart requests",
  "알림을 보내는 최소 비용 증가 (하루)": "Smallest daily cost increase that sends an alert",
  "담당자": "Owner",
  "연결할 메신저": "Messenger to connect",
  "Teams 안에서 채팅하기": "Chat inside Teams",
  "Telegram 연결 요약": "Telegram connection summary",
  "Telegram 봇 토큰": "Telegram bot token",
  "Telegram 채팅 ID": "Telegram chat ID",
  "로그 검색": "Search logs",
  "실행 환경 나누어 보기": "Views of the runtime environment",
});

(function () {
  "use strict";
  const tr = (s) => window.fdaiV1I18n.translate(s);
  window.fdaiV1I18n.registerRules([
    [/^(\d\. )(영향 범위 · Rego 정책 가드|독립 지표 검증 · Saga 감사 봉인)([^가-힣]*)$/, (_, n, name, rest) => `${n}${tr(name)}${rest}`],
    [/^최근 운영 이력 무결성 ([\d.]+%)$/, (_, p) => `Integrity of the latest history: ${p}`],
    [/^누적 보안 발견 항목 ([\d,]+)건 · 활성 점검 신호 ([\d,]+)건$/, (_, a, b) => `Security findings in total: ${a} · active check signals: ${b}`],
  ], true);
})();
