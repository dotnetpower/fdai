---
title: 상용 수준 변경 관리(Change Management) 통합 계획
description: FDAI 헌법, FDAI 에이전트 15종, 8대 콘솔 메뉴 원칙을 준수하는 Phase 0~4 Pure-Rust 변경 관리 아키텍처 및 구현 원장입니다.
translation_of: commercial-change-management-integration.md
translation_source_sha: 43d1a4cfeabd19f747cd0b27a066941f7affcc50
translation_revised: 2026-12-27
---

# 상용 수준 변경 관리(Change Management) 통합 계획

이 문서는 상용 ITSM 솔루션(ServiceNow Change Management, Jira Service Management, BMC Helix ITSM)과 CloudOps/SRE 검증 플랫폼(Harness Continuous Verification, Datadog Change Tracking, PagerDuty Change Intelligence, Azure Resource Graph Change Analysis)의 핵심 변경 관리 역량을 FDAI 헌법, FDAI 에이전트 15종 권한 경계, 그리고 8대 콘솔 도메인 정보구조를 훼손하지 않고 통합하는 설계와 구현 현황을 정의합니다.

## 헌법 및 안전 원칙 정합성

- **단일 리스크 판단 엔진**: 모든 변경 모델(`standard`, `normal`, `emergency`, `unauthorized`)은 `rule-catalog/risk-classification.yaml`(`A0`..`A4`) 및 6축 RiskGate 상한에 단일 매핑됩니다. `A4` 리스크 등급은 긴급 변경이나 외부 ITSM 승인이 있더라도 항상 거부(Fail-Closed)됩니다.
- **변경 전 5대 규칙 기반 게이트**: 모든 변경은 승인 또는 실행 전에 `policy_what_if`, `baseline_drift`, `ontology_blast_radius`, `calendar_freeze_conflict`, `active_incident_hold` 5대 게이트를 정해진 규칙대로 평가합니다.
- **Shadow → Enforce 전환 원칙**: 모든 표준 변경 템플릿(`rule-catalog/standard-changes.yaml`)은 `shadow` 모드로 시작하며, 정책 위반 0건과 Change Success Score 기준을 충족해 `enforce`로 전환된 경우에만 자동 승인 자격을 얻습니다.
- **닫힌 루프(Closed-Loop) 검증 및 롤백**: 실행 후 Heimdall이 Continuous Verification(`evaluate_continuous_verification`)을 수행하고, SLO 저하·오류 급증·설정 변경 탐지 시 Vidar 자동 롤백을 트리거하며, Saga가 불변 PIR(`PostImplementationReviewContract`)을 생성합니다.

## Console v1 정보구조(8대 최상위 메뉴 유지)

FDAI Console v1는 기존 8대 최상위 도메인 메뉴(`overview`, `operations`, `agents`, `governance`, `evidence`, `settings`, `labs`, `chat`)를 유지하며 9번째 레일 메뉴를 추가하지 않습니다. `/components` 카탈로그에 6대 공용 컴포넌트를 선행 등록한 뒤 최소 3개 서브패널만 추가합니다(`65 -> 68`패널).

1. `/operations/change-requests` (`배포 관리` 허브 하위): 변경 요청 보드, 5대 게이트 Dry-Run 평가, CV 검증 및 롤백 연계
2. `/operations/change-calendar` (`배포 관리` 허브 하위): Maintenance/Freeze/Blackout 창, 온톨로지 충돌 경고 및 미승인 외부 변경 탐지
3. `/governance/change-policies` (`변경 영향 분석` 허브 하위): Standard Change 카탈로그, Freeze 및 Active Incident Hold 정책, CI/CD 게이팅 및 ServiceNow/JSM 브리지 정책

## 구현 범위 및 원장

| 단계 | 범위 | 상태 | 주요 산출물 |
| :--- | :--- | :--- | :--- |
| Phase 0 | Serde 데이터 계약, PostgreSQL 스키마, Standard Change 카탈로그 | 구현 완료 | `crates/contracts/fdai-contracts/src/change_management.rs`, `migrations/0003_change_management.sql`, `migrations/0000_execution_order.json`, `rule-catalog/standard-changes.yaml` |
| Phase 1 | 변경 상태 머신, 5대 규칙 기반 게이트, Freeze/충돌 탐지, Active Incident Hold, Change Success Score | 구현 완료 | `crates/core/fdai-domain-core/src/change_management.rs` |
| Phase 2 | Component-First 6종 공용 컴포넌트 등록, `/api/v1/changes/*` Pure-Rust API, 최소 3개 서브패널(`68`패널) | 구현 완료 | `console_rs/templates/components.html`, `console_rs/src/repos/changes.rs`, `console_rs/src/domains/changes.rs`, `console_rs/templates/operations.html`, `console_rs/templates/governance.html` |
| Phase 3 | Heimdall Continuous Verification, Vidar 자동 롤백 트리거, 미승인 변경 탐지, Saga 자동 PIR | 구현 완료 | `crates/core/fdai-domain-core/src/change_verification.rs` |
| Phase 4 | 채널 중립 CI/CD Deployment Gating 포트 및 ServiceNow/JSM 양방향 ITSM 브리지 포트 | 구현 완료 | `crates/ports/fdai-ports/src/change_bridges.rs` |

## 계획된 작업과 FDAI의 변경

Core와 Console이 함께 쓰는 규칙은 [`change_freeze.rs`](../../../crates/core/fdai-domain-core/src/change_freeze.rs)에 있습니다.

- **진행 중인 작업**: 예정 시간이 된 승인된 변경 요청과 담당자가 시작을 기록한 변경 요청입니다. 시작한 뒤 끝을 기록하지 않은 작업은 예정된 끝에서 하루가 지날 때까지 진행 중으로 봅니다.
- **FDAI의 변경**: 그 리소스에 동결 기간, 금지 기간, 진행 중인 작업이 있으면 Thor는 Owner의 승인을 기다립니다. 승인을 받은 뒤에 시작되었으면 다시 묻습니다. 되돌리기와 연습 실행은 기다리지 않습니다.
- **알림과 장애**: 알림과 알림 메시지, 원인을 모르는 장애에는 그 리소스가 속한 점검 기간이나 작업을 표시합니다. 서버 하나의 작업은 구독 전체에 대한 알림에 표시하지 않습니다. 알림을 막지 않으며, 작업이 원인이라고 단정하지도 않습니다.

## 남은 작업

- 운영자 설정 자격 증명 뒤에서 동작하는 ServiceNow Table API, Jira Service Management Change API, GitHub/Azure DevOps/GitLab 웹훅 아웃바운드 HTTP 어댑터 연결
- `services_rs/core-control-plane` 이벤트 버스 컨슈머에서 Azure Resource Graph 변경 이벤트를 `unauthorized_change_finding` 및 `change_verification_run` 테이블로 실시간 영속화
- 통합 배포 환경 검증 시 로컬 실행 스택 대상 PostgreSQL 마이그레이션 적용 및 Playwright 시각 회귀 점검 실행
