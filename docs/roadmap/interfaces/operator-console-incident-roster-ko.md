---
title: Operator Console - Incident Roster and Fix History
translation_of: operator-console-incident-roster.md
translation_source_sha: 6a62e3fc6186edc26f32dc794436373d012f96a2
translation_revised: 2026-12-26
---

# Operator Console - 인시던트 명단 and Fix 이력

> 이 문서는 [operator-console-ko.md](operator-console-ko.md)의 13.5절에 속합니다.

> **현재 상태(2026-12-27 확인):** Rust Console은 인시던트 목록을 보여주고, 이력을 열고, 사람의 결정을
> 기록하고, 양식으로 인시던트를 만듭니다. 이 문서는 그것만 설명합니다. Python 버전에 있던 검색 커서, 결과
> 집계, 제목 출처, 단계별 이정표, RCA 보고서는 구현되지 않았습니다. 이전 글은
> [Rust 기준으로 고치기 전 버전](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/interfaces/operator-console-incident-roster-ko.md)에 있습니다.

### 13.5 인시던트 목록 및 교정 이력

Console의 운영 메뉴에 **인시던트** 화면이 있습니다. 식별자를 몰라도 인시던트를 찾아 열고 무슨 일이 있었는지 볼
수 있습니다. 감사, 추적, RCA 화면은 같은 기록을 더 자세히 보여줍니다.

| Console 경로 | 용도 |
|--------------|------|
| `GET /api/v1/operations/incidents` | 최대 500건의 목록. 검색어와 구독으로 좁힐 수 있습니다. |
| `POST /api/v1/operations/incidents` | 양식으로 인시던트를 만듭니다. |
| `POST /api/v1/operations/incidents/intervention` | 인시던트에 대한 사람의 결정을 저장합니다. |
| `POST /api/v1/operations/incidents/hil-request` | 다른 사람이 승인할 변경을 요청합니다. |
| `POST /api/v1/operations/incidents/reprobe` | 인시던트 하나의 현재 상태를 다시 읽습니다. |
| `POST /api/v1/operations/alerts/decision` | 열린 알림에 대해 결정합니다. |
| `GET /api/v1/evidence/audit`, `/trace`, `/rca` | 인시던트 하나의 근거 기록 |

Operator 서비스에도 `GET /incidents`가 있습니다. 최근 인시던트 100건, `limit`을 주면 최대 200건을 반환하며
상태, 심각도, 분야, 상관 ID, 검색어로 좁힐 수 있습니다.

**인시던트의 기준.** Core는 확인된 장애나 강한 보안 신호가 있을 때, 또는 사람이 알림을 실제 적용으로 전환했을 때 인시던트를
엽니다(`services_rs/core-control-plane/src/pantheon_control_loop/incident_promotion.rs`). 위반한 규칙은 인시던트가
아니라 발견 항목입니다. 예전에 규칙이 연 인시던트는 누군가 작업하지 않았다면 목록과 개수에서 빠집니다. 검색하면
여전히 찾을 수 있습니다.

**알림에 대한 결정.** `promote`는 알림을 인시던트로, `expected`는 계획된 작업으로 확인합니다. Core는 다음
차례에 실제 적용으로 전환된 알림을 읽고 인시던트 하나를 엽니다. 이미 열린 인시던트가 있는 알림에는 두 번째를 만들지
않습니다. 두 결정 모두 확인된 운영자, 이유, 열린 알림이 필요하고 리소스를 바꾸지 않습니다.

**인시던트 만들기.** 양식에는 제목, 심각도, 구독, 리소스, 분야, 요약이 필요합니다. 채팅이 양식을 채울 수 있지만
보내는 것은 사람입니다. Console은 먼저 Operator 서비스에 요청하고, 그 서비스에 해당 경로가 없으며 데이터베이스
쓰기가 허용될 때만 PostgreSQL에 직접 씁니다. 연결이 끊기는 등 결과가 분명하지 않으면 확인되지 않은 상태로 두고
두 번째로 쓰지 않습니다. 같은 사람이 같은 키로 보내면 처음 만든 인시던트를 반환하고, 키가 없는 요청은 항상 새
요청입니다. 인시던트를 만들어도 리소스는 바뀌지 않고 작업도 시작되지 않습니다.

**개입.** Operator 서비스의 개입 경로에는 `Idempotency-Key` 헤더가 필요합니다. 요청, 감사 기록, 그리고 변경
요청이라면 승인 요청까지 한 문장으로 함께 저장합니다. 같은 키로 다시 보내면 처음의 접수 내용을 반환합니다. 그
키로 다른 인시던트, 사람, 내용이 오면 `409`, 기록되지 않은 인시던트는 `404`, 알 수 없는 종류는 `422`,
데이터베이스가 없으면 `503`을 반환합니다. 이때는 아무것도 저장하지 않습니다.

| 요청 | `dispatch_status` | 효과 |
|------|-------------------|------|
| 종결, 상태 변경 | `applied` | 인시던트가 다시 열리거나 바뀔 때까지 모든 인시던트 목록에 새 상태가 표시됩니다. |
| 담당자 지정 | `applied` | Console에 담당자가 표시됩니다. |
| 지침, 기한부 예외, 에스컬레이션 | `recorded` | 인시던트 타임라인에 요청이 표시됩니다. 그 밖에는 아무것도 바뀌지 않습니다. |
| 변경 요청(`hil_request`) | `awaiting_approval` | 승인 대기열에서 24시간 기다립니다. 요청한 사람이 아닌 다른 사람이 승인한 뒤에만 에이전트가 넘겨받습니다. |
| 개발 예외 | `no_consumer` | 아직 읽는 기능이 없습니다. 그래서 `durably_queued`는 `false`이고, Console은 바뀌는 것이 없다고 알립니다. |

**읽기 실패.** PostgreSQL이 응답하지 않으면 빈 목록 대신 `503`이나 `not-measured`를 반환합니다.

`correlation_id`는 한 조사에 속한 기록을 묶습니다. 인시던트가 있다는 증거는 아닙니다. 이 화면 자체는 리소스를
바꾸지 않습니다.

#### Azure SRE Agent 선택적 차용

Azure SRE Agent에서는 인시던트를 보여주는 생각만 가져왔고 작업을 실행하는 방식은 가져오지 않았습니다. Rust의
상태는 다음과 같습니다.

| 생각 | 상태 |
|------|------|
| [자세한 인시던트 카드](https://learn.microsoft.com/azure/sre-agent/incident-platforms#rich-incident-cards) | 일부 구현: 제목, 요약, 심각도, 상태, 리소스, 에이전트. 원본 플랫폼과 대응 계획은 비어 있습니다. |
| [조사 과정과 정리](https://learn.microsoft.com/azure/sre-agent/review-agent-insights) | 이정표로는 구현되지 않았습니다. 이력은 감사 기록을 보여줍니다. |
| [대응 계획](https://learn.microsoft.com/azure/sre-agent/response-plan) | 구현되지 않았습니다. |
| [인시던트 가치 측정](https://learn.microsoft.com/azure/sre-agent/track-incident-value) | 구현되지 않았습니다. Operator 응답에 필드가 있지만 해결된 인시던트를 모두 에이전트가 해결한 것으로 세므로 쓰지 마세요. |

> FDAI는 자유로운 Azure CLI 쓰기, 기본으로 실행하는 자동 대응 계획, 권한을 승인으로 보는 방식을 받아들이지
> 않습니다. 일곱 가지 안전장치와 판단, 승인, 실행, 관찰, 감사 역할의 분리는 그대로 유지합니다.

#### 13.5.1 RCA 뷰 (근본 원인 분석)

`GET /api/v1/evidence/rca`는 `correlation_id`나 `case_id`를 받습니다. 인시던트, 그 무렵의 상태 변화, 최근 감사
기록을 보여줍니다(`console_rs/src/repos/evidence/part3_browser_evidence.rs`). 시간상 관련이 원인은 아니라는 점을
항상 밝힙니다.

`rca.hypothesis` 감사 기록도 보여주게 되어 있지만 이를 쓰는 Rust 코드가 없어서 새 인시던트에는 기록된 가설이
없습니다. Core는 리소스 사이의 추정 원인을 온톨로지에 저장하며
(`services_rs/core-control-plane/src/temporal_causal_hypothesis_links.rs`), 이는 별도의 저장소입니다.

`rule-catalog/reports/incident-rca-dossier.yaml`은 인시던트 하나에 대한 보고서를 정의합니다. 이 파일을 읽는
코드는 없습니다. [보고 하위 시스템](reporting-subsystem-ko.md)을 참고하세요. RCA 결과는 이유를 설명할 뿐 작업을
허용하지 않습니다.

## 구현 상태

### 구현 범위

| 영역 | 상태 | 현재 파일 | 참고 |
|------|------|-----------|------|
| 인시던트 목록, 만들기, 개입 | implemented | `console_rs/src/domains/operations/part1_panel_ids.rs`; `console_rs/src/domains/operations/part2_operations_incident_interven.rs`; `console_rs/src/repos/operations/part1_parse_json_cell.rs` | |
| 근거로 열고 닫기 | implemented | `services_rs/core-control-plane/src/pantheon_control_loop/incident_promotion.rs`; `services_rs/core-control-plane/src/pantheon_control_loop/incident_recovery.rs` | |
| Operator 인시던트 목록 | in-progress | `crates/adapters/fdai-http-runtime/src/live_infra/incidents_query.rs` | 최대 200건, 필터 있음. 누가 해결했는지 남은 기록이 없어, 해결된 인시던트는 `integrity_excluded`로 셉니다. |
| RCA 화면 | in-progress | `console_rs/src/repos/evidence/part3_browser_evidence.rs` | 찾는 가설을 쓰는 코드가 없습니다. |
| 페이지 나누기, 이정표, 제목 출처, 대응 계획 | not-started | 없음 | |
| 인시던트 RCA 보고서 | not-started | `rule-catalog/reports/incident-rca-dossier.yaml` | 정의만 있습니다. |

### 구현 이력

제거된 Python 구현을 포함한 날짜별 이력은
[구현 원장](../../roadmap-implementation/interfaces/operator-console-incident-roster.md)에 있습니다.

### 남은 작업

- [ ] 누가 또는 무엇이 인시던트를 해결했는지 기록해 Operator 목록이 셀 수 있게 합니다.
- [ ] 추정 근본 원인을 어디에 둘지 정하고 RCA 화면이 그 저장소를 읽게 합니다.
- [ ] 500건이 넘는 목록에 페이지 나누기가 필요한지 결정합니다.
