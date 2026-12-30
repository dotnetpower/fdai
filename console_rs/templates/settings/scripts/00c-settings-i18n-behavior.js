// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

/* FDAI Console v1 - English texts of the settings that change what the services do (ko -> en) */
(function () {
  "use strict";

  const CATALOG = {
    "Azure Resource Health가 장애를 보고하면 긴급 알림을 보냅니다.": "Sends an urgent alert when Azure Resource Health reports an outage.",
    "Azure Resource Health가 장애를 보고하면 긴급 알림을 보냅니다. 끄면 이 장애 알림을 받지 못합니다.": "Sends an urgent alert when Azure Resource Health reports an outage. If you turn it off, you do not get these alerts.",
    "꺼짐 · 장애 알림을 받지 못합니다": "Off · no outage alerts",
    "꺼짐": "Off",
    "켜짐": "On",
    "설정됨": "Set",
    "항상 켜짐": "Always on",
    "단일 운영자 (승인 절차는 다중 운영자와 같음)": "Single operator (same approval steps as multi-operator)",
    "동시에 진행할 수 있는 에이전트 토론 수입니다 (허용 1~4).": "How many agent deliberations can run at the same time (1-4).",
    "리소스 장애 알림": "Resource outage alerts",
    "리소스 장애 알림 (고영향 변경)": "Resource outage alerts (high-impact change)",
    "미설정 (실행 환경에서 저장)": "Not set (save it under Runtime environment)",
    "부분 구성 · Client Secret 필요": "Partly set up · Client Secret needed",
    "승인 절차는 다중 운영자 프로필과 같습니다. A4 비승인 차단, 승인자≠실행자 분리, 7대 안전장치도 그대로 유지됩니다.": "The approval steps are the same as in the multi-operator profile. A4 blocking, approver and executor separation, and the seven safeguards stay in place.",
    "승인한 조치도 실행하지 않습니다. 관측·분석·제안 기능만 동작합니다.": "Even approved actions do not run. Only observation, analysis, and proposals work.",
    "신규 자동화는 제안만 기록하며, 실제 변경은 승인자 한 명의 승인과 7대 안전장치를 거쳐야 실행합니다.": "New automation only records proposals. A real change runs only after one approver approves it and it passes the seven safeguards.",
    "에이전트 토론 동시 실행 상한": "Concurrent agent deliberations",
    "에이전트 토론 한 차례의 최대 시간 (초)": "Time limit of one deliberation turn (seconds)",
    "에이전트 토론 정책에서 정하는 아침 토론 시각": "Morning deliberation time, set in the deliberation policy",
    "장애 알림을 다른 도구로 받을 때만 끄세요.": "Turn it off only if another tool sends you outage alerts.",
    "저장하지 않으면 1 · 한도를 넘는 토론은 시작하지 않습니다 (1~4)": "1 if not saved · a deliberation above the limit does not start (1-4)",
    "저장하지 않으면 72시간 · 이 시간이 지난 요청은 승인할 수 없습니다.": "72 hours if not saved · older requests cannot be approved.",
    "저장하지 않으면 일반 모델 22초, 심층 추론 모델 35초 · 허용 범위 10~300초": "If not saved, 22 seconds for standard models and 35 seconds for reasoning models · allowed range 10-300 seconds",
    "저장하지 않음 · 1건": "Not saved · 1",
    "토론 동시 실행 상한은 1~4 사이 정수여야 저장할 수 있습니다.": "Concurrent deliberations must be a whole number from 1 to 4.",
    "토론 한 차례의 최대 시간은 10~300 사이 정수여야 저장할 수 있습니다.": "The turn time limit must be a whole number from 10 to 300.",
    "Client Secret 저장하러 가기": "Go to save the Client Secret",
    "규칙으로 풀 수 있는 문제는 AI 호출 없이 바로 처리하고, 판단이 모호한 사례만 심층 추론(T2)으로 보냅니다. FDAI의 기본 원칙이라 끌 수 없습니다.": "Problems that rules can solve are handled without an AI call. Only unclear cases go to deep reasoning (T2). This is a core FDAI principle, so it cannot be turned off.",
    "내부망 우회 차단 · 비밀값 저장소 보관": "Private network blocked · kept in the secret store",
    "로컬 HTTP 환경이거나 Incoming Webhook URL을 직접 발급한 경우 붙여넣으면 Teams/Slack을 자동 판별해 등록합니다. 주소는 비밀값 저장소에만 보관하고, 같은 종류의 기존 채널 주소를 대신합니다.": "On local HTTP, or if you issued an Incoming Webhook URL yourself, paste it here. FDAI detects Teams or Slack and registers it. The address is kept only in the secret store and replaces the current address of the same kind.",
    "로컬·배포 실행 환경 경계, 수집기 준비 상태 및 설치 버전 이력을 확인하고, 서비스 환경변수를 바꿉니다.": "Check the runtime environment, collector readiness, and installed versions, and change the service environment variables.",
    "알림 메일은 메일 연결이나 전달 주소(FDAI_EMAIL_WEBHOOK_URL)가 있어야 발송됩니다.": "Alert email is sent only if a mail connection or a relay address (FDAI_EMAIL_WEBHOOK_URL) is set.",
    "실행 환경에서 저장": "Save it under Runtime environment",
    "새로 업로드하는 런북·PDF 문서의 글자를 읽는 엔진입니다. 외부로 보내는 엔진은 보호 계획 승인 후에만 쓰입니다.": "The engine that reads text in newly uploaded runbooks and PDFs. An engine that sends data outside is used only after its protection plan is approved.",
    "선택은 전환 요청으로만 저장됩니다. 보호 계획을 승인할 때까지 문서는 계속 Rust OCR로 읽습니다.": "Your choice is saved only as a request. Documents are still read with Rust OCR until the protection plan is approved.",
    "아침 에이전트 토론 시각": "Morning agent deliberation time",
    "토론 정책 열기": "Open the deliberation policy",
    "하루 운영 점검 토론을 시작할 시각은 에이전트 토론 화면의 토론 정책에서 정합니다.": "Set the start time of the daily review in the deliberation policy on the agent deliberation screen.",
    "엄격 조회 전용을 고르면 승인한 조치도 실행하지 않습니다. 나머지 두 프로필은 모두 승인자 한 명의 승인을 받아야 실행합니다.": "With strict read-only, even approved actions do not run. With either of the other profiles, an action runs after one approver approves it.",
    "저장 안 함 · 기본값 72시간": "Not saved · 72 hours by default",
    "클라이언트 시크릿": "Client Secret",
  };

  if (window.fdaiV1I18n && typeof window.fdaiV1I18n.registerCatalog === "function") {
    window.fdaiV1I18n.registerCatalog(CATALOG);
  } else {
    (window.__FDAI_I18N_DOMAIN_CATALOGS__ = window.__FDAI_I18N_DOMAIN_CATALOGS__ || []).push(CATALOG);
  }
})();
