// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// Invented answers of the health check and the diagnostic file.
const w = (ko, en) => ({ ko, en });
const AT = 1766970000;
const check = (id, state, code, name, reason, more = {}) => ({ id, state, code, name, reason, steps: [], facts: [], items: [], links: [], ...more });

const HEALTH = {
  checked_at: AT,
  version: "0.7.5",
  state: "problem",
  code: {
    text: "H1-0.7.5-2-N21.D13.C11-6G",
    parts: [
      { code: "2", meaning: w("전체 상태: 문제", "Overall state: problem") },
      { code: "N21", meaning: w("알림 전송 · 알림 채널이 멈춤", "Alert delivery · an alert channel stopped") },
      { code: "D13", meaning: w("데이터베이스 · 빠르게 커짐", "Database · growing fast") },
      { code: "C11", meaning: w("Azure 수집 · 일부 구독이 늦음", "Azure collection · some subscriptions are late") },
      { code: "0.7.5", meaning: w("FDAI 버전", "FDAI version") },
      { code: "H1", meaning: w("코드 형식", "Code format") },
      { code: "6G", meaning: w("잘못 옮겨 적었는지 확인하는 글자", "Letters that show a copying mistake") },
    ],
  },
  checks: [
    check("services", "ok", null, w("서비스", "Services"), w("필요한 서비스 2개가 모두 응답합니다", "All 2 needed services answer")),
    check("database", "attention", "D13", w("데이터베이스", "Database"), w("하루에 412 MB씩 커지고 있습니다", "It grows by 412 MB a day"), {
      facts: [[w("크기", "Size"), "3.5 GB"], [w("하루 증가량", "Growth a day"), "412 MB"], [w("연결", "Connections"), "20 / 100"], [w("응답 시간", "Response time"), "12 ms"], [w("5분 넘게 도는 조회", "Queries over 5 minutes"), w("없음", "None")]],
      items_title: w("저장 공간을 많이 쓰는 자료", "Data that takes the most storage"),
      items: [{ name: { ko: "Azure 지표", en: "Azure metrics" }, sub: "2.4 GB" }, { name: { ko: "리소스 관측 기록", en: "Resource observation records" }, sub: "454 MB" }, { name: { ko: "감사 기록", en: "Audit records" }, sub: "123 MB" }],
      steps: [w("Azure에서 데이터베이스 저장 공간의 여유를 확인하세요.", "Check in Azure how much storage of the database is left.")],
    }),
    check("backup", "ok", null, w("백업과 복원", "Backup and restore"), w("최근 7일 안의 어느 때로든 되돌릴 수 있습니다. 복원을 시험한 기록은 없습니다", "The data can go back to any time in the last 7 days, and no restore was tried yet"), {
      facts: [[w("보관 기간", "Kept for"), w("7일", "7 days")], [w("마지막 전체 백업", "Last complete backup"), { at: AT - 18000 }], [w("마지막 복원 훈련", "Last restore drill"), w("기록 없음", "No record")]],
    }),
    check("collection", "attention", "C11", w("Azure 수집", "Azure collection"), w("구독 24개 중 1개가 38분 동안 새로 읽히지 않았습니다", "1 of 24 subscriptions was not read for 38 minutes"), {
      items_title: w("늦은 구독", "Late subscriptions"),
      items: [{ name: "Example Payments", sub: w("마지막으로 읽은 때 38분 전", "Last read 38 minutes ago"), state: "attention" }],
      steps: [w("이 구독에 FDAI의 읽기 권한이 남아 있는지 확인하세요.", "Check that FDAI still has read access to this subscription.")],
      links: [{ label: w("관제 범위 보기", "Open the monitoring scope"), href: "/settings/scope" }],
    }),
    check("jobs", "ok", null, w("정기 작업", "Regular jobs"), w("18개가 제때 실행되고 있습니다", "All 18 run on time")),
    check("permissions", "ok", null, w("필요 권한", "Permissions"), w("필요한 권한이 모두 있습니다", "Every needed permission is there")),
    check("monitoring", "ok", null, w("필수 관제 자료", "Mandatory monitoring data"), w("50개 항목의 자료가 들어오고 있습니다", "Data arrives for all 50 items")),
    check("ai", "ok", null, w("AI 모델", "AI model"), w("마지막 사용 3분 전, 최근 하루 실패 없음", "Last used 3 minutes ago, no failure in the last day")),
    check("alerts", "problem", "N21", w("알림 전송", "Alert delivery"), w("Teams 채널이 멈춰 알림이 나가지 않습니다", "The Teams channel stopped, so alerts are not sent"), {
      facts: [[w("멈춘 때", "Stopped at"), { at: AT - 432000 }], [w("상대의 답", "Their answer"), "WorkflowTriggerIsNotEnabled (HTTP 400)"], [w("보내지 못한 알림", "Alerts not sent"), "258"]],
      steps: [w("Teams의 워크플로를 다시 켠 뒤 연동 화면에서 시험 알림을 보내세요.", "Turn the Teams workflow on again, then send a test alert from the integrations screen.")],
      links: [{ label: w("연동 보기", "Open the integrations"), href: "/settings/integrations" }],
    }),
    check("outside", "ok", null, w("외부 연결", "Outside connections"), w("주소 14곳에 모두 연결됩니다", "All 14 addresses can be reached")),
    check("version", "ok", null, w("버전과 데이터베이스 변경", "Version and database changes"), w("0.7.5, 데이터베이스 변경 172개가 모두 적용됐습니다", "0.7.5, all 172 database changes are applied")),
    check("events", "ok", null, w("에이전트 작업 줄", "Agent work queue"), w("밀린 일이 없습니다", "Nothing is waiting")),
    check("errors", "ok", null, w("서비스 오류", "Service errors"), w("최근 하루 오류 없음", "No error in the last day")),
  ],
};

const lines = [
  "2026-12-29T01:12:04Z core-control-plane error alert-delivery teams delivery failed code=WorkflowTriggerIsNotEnabled http=400 (x12)",
  "2026-12-29T00:58:31Z core-control-plane warning azure-inventory scope=sub#1a2b3c4d group=group#77e0b1c2 read timed out after 30s",
  "2026-12-29T00:41:10Z operator-service error request GET /api/v1/panel answered 502 in 20 ms from ip#90ab12cd",
];
const TEXT = JSON.stringify({
  format: "fdai.diagnostic-file.v1",
  made_at: "2026-12-29T01:20:00Z",
  hours: 24,
  status_code: HEALTH.code.text,
  version: "0.7.5",
  problems: ["N21 alerts", "D13 database", "C11 collection sub#1a2b3c4d"],
  log: lines,
}, null, 2);
const FILE = {
  hours: 24,
  file_name: "fdai-diagnostics-20261229-0120.json",
  text: TEXT,
  bytes: Buffer.byteLength(TEXT),
  sha256: "0".repeat(64),
  contents: [
    { name: w("상태 점검", "Health check"), value: w("12개 항목", "12 items") },
    { name: w("오류와 주의 기록", "Errors and warnings"), value: w("3종류, 14번", "3 kinds, 14 times") },
    { name: w("최근 변경", "Recent changes"), value: w("설정 1건", "1 setting") },
  ],
  masked: [
    { name: w("구독", "Subscriptions"), how: w("같은 구독은 같은 가명으로 바꿉니다", "The same subscription gets the same alias"), count: 1 },
    { name: w("리소스와 리소스 그룹", "Resources and resource groups"), how: w("가명으로 바꿉니다", "Replaced with an alias"), count: 1 },
    { name: w("IP 주소", "IP addresses"), how: w("가명으로 바꿉니다", "Replaced with an alias"), count: 1 },
  ],
};
module.exports = { HEALTH, FILE };
