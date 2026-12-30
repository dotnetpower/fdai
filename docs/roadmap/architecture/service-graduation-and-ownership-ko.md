---
translation_of: service-graduation-and-ownership.md
translation_source_sha: b99ab8a8b3da39de1e42c0b9248876ce6d33be0d
translation_revised: 2026-11-30
---
# 서비스 전환과 데이터 소유권

이 문서는 FDAI 패키지를 독립 배포 서비스로 전환할 수 있는 시점을 결정합니다. 또한 프로세스
분리가 숨은 권한 또는 두 번째 쓰기 담당을 만들지 않도록 프로세스 간 계약, 영속 데이터,
신원, 이행을 할당합니다.

> **결정 범위:** 패키지 경계가 서비스를 의미하지는 않습니다. 실제 적용 전환에는 측정된 forcing
> 트리거 하나와 아래의 모든 준비 상태 게이트가 필요합니다. 근거가 없으면 보류하고 권한,
> 소유권, 전송 계층 또는 롤백 위반이 있으면 거절합니다.
>
> **근거 범위:** Synthetic 테스트는 mechanics를 증명합니다. 운영 규모 증가는 실제 적용으로 전환할
> 정확한 이미지, 토폴로지, 신원, 스키마, 계약 버전의 현재 staging 또는 실제 운영 smoke
> 근거가 필요합니다.
>
> **프로그램 목표:** 현재 decomposition 프로그램은 5개 런타임 서비스로 완료합니다. Isolated
> 실행기는 필수 목표이지만 모든 binary 게이트를 통과한 후에만 효과 권한을 받습니다.
> 근거가 부족하면 안전하지 않은 전환을 허용하지 않고 프로그램 완료를 차단합니다.
>
> **상태(2026-12-27):** 아래 규칙은 그대로 유효하지만 근거 행은 2026-12-08에 제거한 Python 버전에서
> 나왔습니다. 서비스 경계는 [`services_rs/`](../../../services_rs)에서, 데이터베이스 역할과 권한은
> [`migrations/services/`](../../../migrations/services)에서 이어집니다. Rust 서비스가 소유권 표의 모든
> 테이블을 사용하지는 않습니다.

## 설계 개요

후보는 scaling, 권한 격리, 실패 격리 트리거 중 하나 이상을 충족하고 모든
계약, 내구성, observability, 비용, 롤백 게이트를 통과해야 **승인**됩니다. 트리거가 측정되지
않았거나 근거가 불완전하면 **보류**됩니다. Direct 에이전트 호출, shared 변경 가능한 coordination,
여러 쓰기 담당, 실행기 신원 확산, unversioned wire 계약 또는 테스트된 롤백 부재를
만들면 **거절**됩니다. 현재 배포에는 shadow 모드 Isolated 실행기를 포함한 5개 런타임
서비스가 있습니다. 추적되는 전환은 exact 실제 운영 근거를 닫은 후에만 Core의 변경 역할을
제거합니다.

## 구현 상태

### 구현 범위

| 영역 | 상태 | 근거 | 참고 |
|------|------|------|------|
| Pod 수명 주기 탐지 축약과 프로젝션 분리 | Rust에 없음 | Python 모듈은 제거했습니다 | 설계에서는 Core가 축약과 `runtime:detection-lifecycle:` 단일 기록자를 소유하고, Operator 서비스는 저장된 프로젝션을 검증하고 집계해 기존 인증된 `/detection-readiness` 계열에 제공하며 이를 위해 어떤 `fdai.*` 모듈도 가져오지 않습니다. 저장된 행에 결함이 있으면 판독기가 재해석하지 않고 명시된 사유와 함께 해당 구획을 사용 불가로 만듭니다. |
| 5개 서비스 전환 결정과 권한 전환 | validated | `config/independent-services.json`; [서비스 분해 근거 로그](service-decomposition-execution-plan-ko.md#근거-로그) | 필수 및 승인된 서비스 후보는 정확한 토폴로지, 신원, 상태, 롤백 및 원격 전이 근거를 완료했습니다. |
| 시스템 지식 서비스 후보 | in-progress | [`services_rs/system-knowledge-service/`](../../../services_rs/system-knowledge-service) | 검증된 5개 서비스 기준선을 바꾸지 않고 상호 배타적인 Bot Framework 및 Team 범위 Outgoing Webhook transport를 지원하는 독립 읽기 전용 패키지와 이미지를 구현했습니다. 운영 전환 근거는 남아 있습니다. |
| 단일 쓰기 담당 데이터 소유권과 서비스 migration 가지 | validated | [`migrations/services/`](../../../migrations/services); 실행 계획의 독립 서비스 도입 및 peer-isolation 근거 | 5개 migration 가지와 서비스 역할은 보호된 N/N-1/N 전이 전체에서 겹치지 않는 쓰기 담당 소유권을 유지합니다. |
| 버전이 지정된 프로세스 간 계약과 격리된 신원 | validated | [`services_rs/`](../../../services_rs); [`infra/services/`](../../../infra/services); IS-03, IS-05, IS-07 및 IS-09 근거 | 서비스 분포는 다른 서비스 구현을 가져오지 않고 공유 계약 SDK를 소비하며 Isolated 실행기만 효과 권한을 보유할 수 있습니다. |
| 보류 및 거절된 향후 후보 | deferred | [후보 결정](#후보-결정) | Operator 애플리케이션, 읽기, SSE 분리 및 background 읽기 작업은 측정된 강제 트리거와 완전한 게이트 근거가 생길 때까지 보류됩니다. A3 channel edge는 별도 구현 gate가 있는 non-distribution adapter workload로 승인했습니다. Ad hoc 제어 루프 서비스 분리는 계속 거절됩니다. |
| 경계 docstring 강제 적용 | 제거함 | SD-09 근거 | Python 게이트를 대체하는 Rust 검사는 없습니다. |
| Temporal 인시던트 roster projection | implemented | `core_incident_projection_20260819`, `operator_incident_projection_read_20260819`, 집중 migration 및 Operator 검사 | 마이그레이션의 trigger가 추가 전용 감사 transaction 안에서 temporal version을 파생합니다. Core와 Executor 역할에는 projection 직접 쓰기 권한을 주지 않고 Operator 역할에는 SELECT만 부여합니다. |
| 읽기 조사 요청 전송 | 구현됨 | `fdai-service-contracts`의 `read-investigation-request` `1.0.0`, Operator CAS 발신함, Core consumer 및 선택적 coordinator, 집중 교차 프로세스 테스트 | Operator는 영속 제안 수락과 발행을 소유합니다. Core는 요청 소비와 background-task 상태를 소유합니다. 조정기는 여섯 번째 서비스가 아니라 선택적 Core 런타임 구성 요소로 유지합니다. |
| 읽기 조사 완료 전송 | 진행 중 | `fdai-service-contracts`의 `read-investigation-completion` `1.0.0`, Core 완료 발신함 publisher, Operator inbox, Web 대화 writer, Slack/Teams outbound enqueue, `operator_read_investigation_completion_20260826`, `operator_a3_channel_delivery_20260819`, `operator_completion_retention_20260829` 및 loopback service-migrated PostgreSQL enqueue 테스트(`1 passed`) | 5개 서비스 토폴로지는 바뀌지 않습니다. Core는 Operator 대화 또는 전달 테이블을 쓰지 않습니다. Operator는 inbox와 멱등적인 Web assistant turn 또는 Slack/Teams outbound delivery enqueue를 원자적으로 소유한 뒤 기한이 지난 inbox 행만 제한된 배치로 정리합니다. Matrix의 채널 outbound enqueue 주장은 로컬에서 구현됐고, 통제된 배포 및 rollback 근거는 열린 상태입니다. |
| 기록 상태 읽기 변환 결과 | validated | Core 및 Azure 인벤토리 변환 결과, Operator 기록 상태 변환 결과, Console 디코더 및 이유 기반 표시, 집중 검사와 실제 근거 | Operator는 활성 인벤토리 세대를 읽기 전용으로 변환합니다. Console은 Azure를 조회하거나 정상 여부를 추론하거나 변경 권한을 얻지 않습니다. |
| 서비스 소유 테스트 범위 | implemented | `tests/integration/service-suites.json`, 서비스 스위트 소유권 게이트, 집중 Operator 측정 테스트 | 각 서비스 테스트 파일에는 정확히 하나의 소유 서비스 스위트가 있습니다. Dashboard 집계 및 출처 projection 테스트는 Operator 단위 테스트 그룹에 유지되며 새 서비스 경계를 의미하지 않습니다. |
### 구현 이력

인수인계 전달 상태와 로컬 UI 근거 정정에 따른 파생 카탈로그 갱신은 [영문 구현 이력](service-graduation-and-ownership.md#implementation-history)에 기록합니다. 서비스, 쓰기 담당, 전송 경로나 권한은 바뀌지 않으며 실제 보조 기술, 공급자 및 배포 근거는 별도로 유지합니다.
CI `34928980843`이 통과한 보호된 main `91ff893cb` 병합 후의 카탈로그 재생성도 같은 영문 이력에 기록합니다. Console 입력과 upstream 작업 워커 예산 수정은 그대로 보존합니다.

| 날짜 | 상태 | 변경 | 근거 | 남은 작업 |
|------|------|------|------|-----------|
| 2026-09-15 | implemented | 금지된 Operator 또는 격리 실행기 가져오기 경계는 유지하면서 알림 런타임 구성·중계 모듈 10개를 정확한 Core wheel 목록에 등록했습니다. | `current change`; [Core 패키징 테스트](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/tests/integration/services/test_core_service_package.py). | wheel은 소스 패키징이며 런타임 실제 적용 전환이나 배포 근거가 아닙니다. |
| 2026-09-15 | implemented | Operator 소유의 알림 PostgreSQL 통합 테스트를 추가하고 실제 드라이버에 맞게 발신함 네임스페이스를 매개변수화했습니다. | `current change`; [PostgreSQL 알림 검사](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/services/operator-service/tests/test_alert_quality_postgres.py) 4개를 일회용 로컬 데이터베이스의 `fdai_operator` 역할로 실행하여 건너뛴 검사 없이 통과했습니다. | 최소 상태 저장 연산을 검증했으며 전체 서비스 마이그레이션이나 배포 신원은 검증하지 않았습니다. |
| 2026-09-15 | implemented | 서명된 알림 결과의 선확정과 재생 테스트를 Operator 통합 테스트 그룹에 등록했습니다. 최종 수신함과 범위별 조회 결과의 작성자는 Operator 하나로 유지합니다. | `current change`; [브리지 테스트](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/services/operator-service/tests/test_alert_quality_bridge.py) 3개 통과. | 데이터베이스 동시성과 운영 근거는 알림 조정 원장의 남은 작업이며 서비스나 권한은 변경하지 않았습니다. |
| 2026-09-14 | implemented | 검토된 신원 안내를 최신 보호 출처 리비전에 rebase한 뒤 System Knowledge 카탈로그를 다시 생성했습니다. | `current change`, 생성된 카탈로그, 번역 동등성 및 파생 출처 게이트. | 서비스 경계, 쓰기 담당 또는 권한은 변경되지 않았습니다. |
| 2026-09-14 | implemented | 검토된 사람 신원 안내가 변경되어 파생된 System Knowledge 카탈로그를 새로 고쳤습니다. | `current change`, 생성된 카탈로그와 파생 출처 게이트. | 서비스 경계, 쓰기 담당 또는 권한은 변경되지 않았습니다. |
| 2026-09-13 | implemented | 자율성 측정 변환 결과 테스트를 Operator 단위 테스트 모음에 등록하고, 보존된 가용성 상태 회귀 검사를 검토된 공급자 기능 분류와 일치시켰습니다. | `current change`, `tests/integration/service-suites.json`, 집중 서비스 모음 및 기록 상태 검사 통과 | 서비스 경계, 쓰기 담당 또는 권한은 변경되지 않았습니다. |
| 2026-09-12 | implemented | 새 Operator Dashboard 집계 및 출처 테스트를 소유 서비스 스위트에 등록했습니다. | `current change`, 서비스 스위트 소유권 테스트 통과. | 이 테스트 등록에는 서비스 전환 또는 권한 변경 잔여 작업이 없습니다. |
| 2026-09-11 | implemented | 복구 결정 및 semantic coverage 레코드 변경 뒤 파생 System Knowledge catalog를 갱신했습니다. | `current change`; 파생 소스 gate. | 서비스 권한 변경은 없습니다. |
| 2026-09-11 | implemented | 최종 upstream rebase 뒤 파생 System Knowledge catalog를 갱신하고 Core runtime module 2개를 wheel inventory에 등록했습니다. | `current change`; 집중 catalog 및 Core package 테스트 11개 통과. | 안전조건 runtime module의 package 잔여 작업은 없습니다. |
| 2026-09-11 | implemented | payload 신원을 신뢰하지 않고 Core 복구 관측 수신을 명시적인 배포 구성 신뢰 observer 신원에 결속했습니다. | `current change`; Core 서비스 Terraform, observer ingress, 운영 writer 테스트. | 배포 신원의 통제된 런타임 근거를 보존합니다. |
| 2026-09-11 | implemented | Core의 정확한 안전조건 묶음에 대한 Isolated 실행기 읽기 전용 접근을 추가하고 명시적 Core 이행 의존성과 일치하는 JSONB 인덱스를 결속했습니다. 기본 효과 서비스는 기존 결속되지 않은 명령을 차단하며, 권한 전환 중에만 사용할 수 있는 제한된 업그레이드 또는 rollback 전환 플래그는 기본값이 꺼짐입니다. | `current change`; Isolated 묶음 resolver, 이행, 소유권 매니페스트, 서비스 Terraform, 런타임 구성, 집중 rollout 테스트. | 최종 revision에서 전환을 끈 상태의 통제된 서비스 간 rollout 근거를 보존합니다. |
| 2026-09-11 | implemented | 서비스 소유 테스트 모음 매니페스트에서 Isolated 실행기 기한 helper 테스트를 unit 범위로, 안전조건 묶음 재검증 테스트를 contract 범위로 등록했습니다. | `current change`; `tests/integration/service-suites.json`; 집중 서비스 모음 소유권 테스트 29개 통과. | 모든 새 서비스 테스트를 정확히 하나의 서비스 소유 그룹에 할당합니다. |
| 2026-09-11 | implemented | 안전조건 결속 실행기 명령 및 관측 스키마 변경 뒤 저장소 소유 Python 및 Console TypeScript 서비스 계약 변환 결과를 다시 생성했습니다. 5개 서비스 토폴로지와 권한 할당은 바뀌지 않았습니다. | `current change`; [`generate_service_contracts.py`](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/scripts/quality/contracts/generate_service_contracts.py); 집중 생성 drift 테스트. | 새 명령을 운영에서 활성화하기 전에 통제된 서비스 간 근거를 보존합니다. |
| 2026-09-11 | implemented | Isolated 실행기 기한 검사를 timezone-aware 단일 경계로 통합하고 정확한 기한 시각에는 새 프로바이더 호출 전에 만료되도록 했습니다. | `current change`; [`effect_safety.py`](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/services/isolated-executor/src/fdai_executor_service/effect_safety.py); Isolated 실행기 효과 안전성 테스트. | 실제 적용으로 전환된 서비스 revision에서 통제된 기한 및 프로바이더 상태 조정 근거를 보존합니다. |
| 2026-09-11 | implemented | 브로커 역압 시 범위가 제한된 각 outbox claim이 전체 테이블 스캔으로 바뀌지 않도록 미발행 증적 전용 Isolated 실행기 소유 부분 인덱스를 추가했습니다. 이행은 서비스 가지의 최신 revision을 따르며 명시적인 rollback을 제공합니다. | `current change`; `executor_outbox_pending_index_20260911`; 집중 서비스 이행 inventory 검사. | 정확히 배포된 이행 revision에서 통제된 런타임 큐 깊이와 claim 지연 시간 근거를 보존합니다. |
| 2026-09-09 | in-progress | 저장소 지식을 Core, Operator Service 또는 A3 edge에 합치지 않고 시스템 지식 서비스를 여섯 번째 읽기 전용 후보로 승인하고 구현했습니다. | `current change`, 패키지, 계약, 카탈로그, Teams 멘션, 원장, 이미지 및 집중 검사 경로입니다. | 운영 전환 전에 persistent volume, 신원, 비용, 프로바이더 canary, 비활성화 및 15분 이내 롤백 근거를 기록합니다. |
| 2026-09-06 | validated | 서비스, 작성자 또는 서비스 간 구현 가져오기를 추가하지 않고 기존 Core, delivery, Operator 및 Console 소유권에 이유 기반 기록 Resource 상태를 추가했습니다. | `current change`, 집중 경계 검사, 로컬 PostgreSQL로 실제 ARG 수집 및 인증된 표준 포트 브라우저 검증이 통과했습니다. | 범위가 제한된 이 읽기 경로에는 서비스 전환 작업이 남아 있지 않습니다. |
| 2026-09-06 | validated | 서비스 또는 작성자 소유권을 바꾸지 않고 새로 병합된 `llm-model-deployment` 유형을 기존 Operator 읽기 변환 결과에 분류했습니다. | `current change`, 병합된 main 스냅샷에서 정확한 카탈로그 일치와 집중 backend 검사 268개가 통과했습니다. | 이후 ResourceType을 추가할 때는 같은 읽기 계약을 갱신해야 합니다. |
| 2026-09-06 | implemented | Application Insights와 Log Analytics에서 연결되지 않은 Azure Resource Health 출처를 일반적인 공급자 사용 불가와 구분했습니다. | `current change`, 공급자 호출, 영속성 또는 권한을 추가하지 않고 기존 Operator 읽기 변환 결과와 Console 지역화를 변경했습니다. | 가용성 값을 표시하기 전에 별도로 검토한 출처 연결로 Resource Health 관측을 영속화해야 합니다. |
| 2026-08-31 | implemented | Pod 수명 주기 탐지 축약을 Core에 두고 Operator 서비스에는 `runtime:detection-lifecycle:`에 대한 검증 프로젝션만 남겼습니다. 그 결과 이슈 #291을 위해 추가한 보고 표면은 서비스 경계를 넘지 않았고 공유 모듈도 추가하지 않았습니다. | `current change`, `check-independent-services` OK(services=5, service_forbidden=0), `check-operator-api-boundaries` OK, 집중 Python 테스트 122건 통과. 여기에는 하나의 리비전에 고정된 서비스 간 증명 8건이 포함됩니다. | 실제 Pod 수명 주기 근거는 여전히 `FDAI_POD_LIFECYCLE_EVIDENCE_JSON` 구성 이음새로만 Core에 도달합니다. |
| 2026-08-14 | validated | 원장 도입 이전의 설계 이력을 재구성하지 않고 완료된 5개 서비스 근거와 보류된 향후 후보를 분리해 기록했습니다. | `current change`; 구현 범위 표에 인용한 머신 매니페스트, 서비스 migration 가지, 공유 계약 및 보존된 전이 근거입니다. | 관찰 가능한 강제 트리거와 완전한 점수표 근거가 생긴 보류 후보만 다시 평가합니다. |
| 2026-08-15 | validated | Norns가 소유하는 객체 이름을 `PatternObservation`에서 `Pattern`으로 변경해 에이전트 스펙, 등록된 토픽, FDAI 에이전트 표, Console 에이전트 계약이 하나의 기록을 가리키게 했습니다. | `current change`, `PANTHEON_SPECS`, [`topics.py`](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/services/core-control-plane/src/fdai/agents/_framework/topics.py), `console/src/routes/agents.model.ts`, 집중 FDAI 에이전트 레이아웃, 문서 파리티, 카탈로그 테스트 통과 | 아직 어느 것도 이 기록을 생산하지 않으며, 발행 또는 폐기는 prediction-learning 원장에서 추적합니다. |
| 2026-08-19 | implemented | Operator writer 또는 새 서비스를 만들지 않고 재구성 가능한 temporal 인시던트 roster projection을 추가했습니다. Database trigger는 Saga 감사 append transaction 안에서 이전 correlation version을 닫고 다음 as-of version을 삽입하며, Operator branch는 Core schema prerequisite가 존재한 뒤 읽기 권한만 부여합니다. | `current change`, [이슈 #169](https://github.com/dotnetpower/fdai/issues/169), local PostgreSQL migration, trigger, temporal cursor, platform 제외, role grant 검사 통과, 집중 Operator 및 service-migration suite 117개 통과 | 보호된 migration과 service rollout 뒤 deployed latency 근거를 보존합니다. |
| 2026-08-19 | 진행 중 | 승인된 A3 edge를 Core package 및 migration 소유권에서 이미 conversation writer와 semantic EventBus bridge를 소유한 Operator distribution의 별도 workload로 교정했습니다. | `current change`, `operator_a3_channel_delivery_20260819`, [운영 A3 채널 런타임](../interfaces/production-a3-channel-runtime-ko.md), service-migration 검사 47개 통과 | 여섯 번째 distribution을 추가하지 않고 A3 구현, hardening 및 통제된 runtime 근거를 완료합니다. |
| 2026-08-20 | 구현됨 | Five-service inventory 또는 executor 권한을 바꾸지 않고 Operator distribution 안에서 non-distribution A3 edge 구현과 10개 round hardening 캠페인을 완료했습니다. | `current change`, [운영 A3 채널 런타임](../interfaces/production-a3-channel-runtime-ko.md), 집중 edge 검사 81개, Ruff 및 strict mypy 통과 | Edge runtime을 validated로 분류하기 전에 통제된 provider 및 보호된 배포 근거를 보존합니다. |
| 2026-08-20 | 구현됨 | A3 rollout에서 드러난 distribution 및 Console catalog parity를 닫았습니다. Operator는 직접 `azure-core` 의존성을 선언하고, visible release heading을 allowlist하며, 모든 canonical resource type에 명시적 architecture layer, color 및 abbreviation을 제공합니다. | `current change`, 집중 service-distribution 및 Console catalog 검사, Console typecheck, frozen lock 검사 | 보호된 A3 배포 근거는 열린 상태입니다. |
| 2026-08-20 | 구현됨 | Service ownership을 바꾸지 않고 강제 module size 경계를 복원했습니다. Vertical identity 구성은 기존 bootstrap binding 소유자로 이동했고, 순수 inventory row 및 graph projection helper는 PostgreSQL snapshot provider 옆으로 이동했습니다. | `current change`, 집중 bootstrap 검사 54개, loopback inventory 검사 28개, strict mypy, Ruff 및 전체 file-size gate 통과 | 이 refactor에 남은 runtime 동작 또는 권한 변경은 없습니다. |
| 2026-08-20 | 구현됨 | 테스트된 private vertical-identity seam을 보존하도록 bootstrap size refactor를 교정하고 logical topic registry만 focused runtime module로 이동했습니다. | `current change`, 집중 bootstrap 및 identity-seam 검사 55개, Ruff 및 formatting 통과, bootstrap 792줄 | 이 교정에 남은 runtime 동작 또는 권한 변경은 없습니다. |
| 2026-08-20 | 구현됨 | 추출한 topic module을 Core wheel 계약에 등록하고 검토된 unclassified resource type에 unknown type 전용 fallback과 구분되는 명시적 abbreviation을 부여했습니다. | `current change`, 집중 Core wheel 및 Console architecture 검사 | 이 교정에 남은 package 또는 Console catalog parity 작업은 없습니다. |
| 2026-08-23 | 진행 중 | Operator 소유 영속 발신함에서 Core 소유 background-task 조정기로 이어지는 권한 없는 버전 지정 `read-investigation-request` 전송을 정의했습니다. 조정기를 별도 서비스로 전환하지 않습니다. | `current change`, 이 소유 문서와 [Azure 읽기 조사](../interfaces/azure-read-investigations-ko.md) | 실행 가능한 경로를 주장하기 전에 N/N-1 코덱, 발신함 발행, Core 소비, 중복/재시작 검사 및 운영 조합을 구현합니다. |
| 2026-08-23 | 구현됨 | 정확한 `1.0.0` 요청 및 취소 codec, Operator CAS publish, Core wake 전 영속 소비, 중복 및 poison 처리, 선택적 coordinator 조합 및 로컬/deployed 논리 토픽 구성을 5개 서비스 토폴로지를 바꾸지 않고 구현했습니다. | `current change`; 집중 교차 프로세스, background-task, PostgreSQL, Operator, 토픽 및 로컬 환경 게이트 152개가 skip 또는 warning 없이 통과했습니다. | 버전이 지정된 최종 완료 전송을 정의하고 관리되는 재시작, 배포 및 롤백 근거를 보존합니다. |
| 2026-08-23 | 구현됨 | 서로 독립적이던 시작 및 취소 partition key를 소유자 범위의 정본 background-task 수명 주기 identity로 교체했습니다. 이제 한 작업의 시작 및 취소 기록이 같은 partition을 사용하며 Core는 영속화 또는 취소 전에 같은 identity를 다시 검증합니다. | `current change`; 시작/취소 partition 동등성 검사를 포함한 집중 계약 및 전송 검사 22개가 통과했고 작업 범위 Ruff 및 strict mypy가 통과했습니다. | Core에 Operator 대화 writer를 추가하지 않고 역방향 최종 완료 계약을 정의합니다. |
| 2026-08-26 | 진행 중 | 역방향 완료 계약을 Core 발신함과 Operator 소유 writer에 연결했습니다. Operator migration은 대화 쓰기와 inbox sequence 사용을 부여하고 하나의 transaction이 서비스 토폴로지 또는 Core 권한을 바꾸지 않으면서 제안, Web assistant turn 및 inbox 행을 dedupe합니다. | `current change`; 집중 Operator readiness, 완료 저장소 및 migration 권한 검사가 통과했습니다. | 채널 outbound enqueue, 보존 정리 및 통제된 배포/rollback 근거를 추가합니다. |
| 2026-08-29 | 구현됨 | Operator 소유 완료 inbox 보존 worker와 해당 inbox에만 삭제 권한을 부여하는 후속 migration을 추가했습니다. 정리는 계약 기한, 제한된 배치, 기한 순서 및 `SKIP LOCKED`를 사용합니다. 정리에 실패하면 완료 수신은 차단하지 않지만 Operator 준비 상태는 닫힌 상태를 유지합니다. | `current change`, [`postgres_read_investigation_completion.py`](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/services/operator-service/src/fdai_operator_service/postgres_read_investigation_completion.py), [`read_investigation_completion_runtime.py`](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/services/operator-service/src/fdai_operator_service/read_investigation_completion_runtime.py), `operator_completion_retention_20260829`, 집중 완료, 조립, migration 및 서비스 inventory 검사 | 검증된 채널 outbound enqueue를 추가한 뒤 통제된 재시작, 배포 및 rollback 근거를 보존합니다. |
| 2026-10-04 | 진행 중 | 5개 서비스 토폴로지를 바꾸거나 Core에 Operator writer를 부여하지 않고, 읽기 조사 완료를 위한 service matrix의 채널 outbound enqueue 주장을 완료했습니다. Slack 및 Teams 완료 출처는 정확히 하나의 활성 검증 principal binding을 해석하고, 검증되지 않았거나 취소됐거나 모호하거나 충돌하는 binding을 타입이 지정된 이유로 거절하며, provider I/O 없이 멱등적인 Operator 소유 전달 행 하나를 enqueue합니다. | `current change`; [완료 저장소](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/services/operator-service/src/fdai_operator_service/postgres_read_investigation_completion.py); 집중 Python 테스트(18개 통과, 1개 건너뜀)와 일회용 PostgreSQL 데이터베이스 테스트 1개. | 같은 Operator 소유 완료 enqueue 경로에 대한 통제된 배포 및 rollback 근거를 보존합니다. |
| 2026-09-05 | implemented | 새로운 handover, document 및 protection suite의 정확한 service-test 소유권을 복원하고 5개 서비스 토폴로지를 변경하지 않은 채 Operator aggregate manifest를 등록된 경로 188개와 일치시켰습니다. | `current change`, service-suite 소유권 및 Operator full-composition 검사 통과 | 각 소유 capability에서 이미 추적하는 통제된 runtime 근거를 보존합니다. |
| 2026-09-13 | implemented | 격리 Executor의 automation-hold fence suite에 대한 정확한 service-test 소유권을 복원했습니다. 새 fence 테스트에 소유 그룹이 없어 suite runner가 단일 소유자를 확정하지 못했고 모든 coverage, 순서, 인자 검사가 fail-closed로 실패했습니다. 이제 형제인 effect-safety fence 테스트와 같은 isolated-executor `unit` 그룹에 속하며 5개 서비스 토폴로지, source root, 그룹 의미는 변경되지 않았습니다. | `current change`, `tests/integration/service-suites.json`, service-suite 소유권 및 models-facade 검사 30건 통과 | 소유 capability 설계에서 통제된 Executor runtime 근거를 보존합니다. |
### 남은 작업

- [ ] 정확한 이미지의 Teams, Blob claim, 신원, 비용, 비활성화 및 롤백 근거가 적용 가능한
  모든 scorecard 행을 충족한 후에만 시스템 지식 서비스를 실제 적용으로 전환합니다.
- [x] 승인된 5개 서비스 토폴로지에 남은 작업이 없습니다. 실제 적용 전환, 쓰기 담당 소유권, 신원 격리, 롤백 및 원격 전이 근거는 분해 프로그램에 보존돼 있습니다.
- [ ] Operator 애플리케이션, 읽기 변환 결과 및 SSE 후보 중 하나가 고정된 개정 번호에서 점수표 강제 트리거와 모든 binary 게이트 근거를 기록한 뒤에만 다시 평가합니다.
- [ ] 구현된 non-distribution A3 edge의 통제된 provider 및 보호된 배포 근거를 소유 설계에
  보존합니다. Background 읽기 작업 실행기만 독립 전송 계층, 신원, 영속성, 비용 또는 실패
  근거, 배포 smoke 및 롤백을 갖춘 뒤 향후 서비스 후보로 다시 평가합니다.
- [x] Core publisher, Operator inbox 및 멱등적인 Web 대화 writer를 통해 프로세스 간 계약 매트릭스의 버전 지정 최종 읽기 조사 완료 행을 구현합니다.
- [x] Operator 소유의 제한된 보존 worker로 기한이 지난 완료 inbox 행만 정리하고 잘못된 제한, 시간대 없는 시계, migration 소유권 및 정리 실패 시 준비 상태를 검사합니다.
- [x] [영속 대화 전달](../interfaces/durable-conversation-delivery-ko.md)의 검증된 Slack 및
  Teams 읽기 조사 완료에 대한 채널 outbound enqueue 주장을 완료합니다.
- [ ] Operator 소유 읽기 조사 완료 채널 enqueue 경로에 대해 exact image 및 topology 증적과
  수락된 inbox 및 outbound delivery 행을 보존하는 rollback 증명을 포함한 통제된 배포 및
  rollback 근거를 보존합니다.

## 실제 적용 전환 점수표

모든 측정 행에 동일한 관측 구간과 후보 개정 번호를 사용합니다. Binary 권한
요구사항으로 기다리는 것이 안전하지 않은 경우를 제외하고 최소 구간은 연속 30일입니다. Raw
근거 링크, 조회 버전, 출처 최신성, 구간 시작/end, 측정 기준 시점, 후보
개정 번호, 검토자, 다이제스트, 승인 시간, 만료를
[ARB 근거 및 권한](architecture-review/evidence-and-authority-ko.md#근거-연결)의 연결 형식에
기록합니다.

| 게이트 | 승인 임계값 | 근거 출처 |
|------|----------------|-----------------|
| Scaling 트리거 | 2주 동안 주 3개의 별도 30분 구간에서 p95 CPU >= 70% 또는 p95 기억 >= 75%, 또는 3개 구간에서 queue-delay p95가 SLO 초과 | Container Apps / OpenTelemetry 리소스 메트릭과 큐 대시보드 |
| 권한 트리거 | 분리가 상위 프로세스에서 cloud 역할 배정, 시크릿, 데이터베이스 쓰기 권한 부여 또는 공개 유입 권한을 하나 이상 제거 | Terraform 계획, 신원 그래프, 데이터베이스 권한 조회 |
| 실패 트리거 | 후보가 90일 동안 독립 검토된 인시던트 2개 이상 또는 상위 서비스 error-budget burn의 10% 이상 유발 | 인시던트 원장, SLO burn 보고, post-incident 검토 |
| 타입이 지정된 전송 계층 | 모든 프로세스 간 메시지에 소유자, versioned 스키마, 생산자, 소비자, 고정된 파티션 키, 가산 호환성 정책, 재시도/DLQ, 멱등성 룰, 보존 존재 | 계약 레지스트리, 호환성 테스트, event-bus 구성 |
| 내구성 | 프로세스 loss, 중복, reorder, 확장, 축소 테스트에서 중복 최종 효과 0건이며 권한 게이트를 건너뛰지 않음 | 영속 저장소/CAS 테스트와 재시작 smoke |
| Observability | 독립 생존/준비 상태와 지연 시간, 큐/lag, 오류, 재시도, DLQ, ownership-conflict 신호가 있고 필수 alert가 책임 소유자에게 경로 | Health 탐색, 텔레메트리 카탈로그, alert 룰, 런북 |
| 비용 | 월별 incremental 비용을 측정하고 승인된 환경 예산 안에 유지. 상위 서비스 비용의 20%를 넘는 delta는 FinOps 승인 필요 | Terraform 비용 추정치와 측정된 청구 기준선 |
| Rollback | Staging 예행 연습에서 오프셋 reset, 데이터 loss, 중복 최종 효과, 권한 변경 없이 15분 안에 이전 토폴로지 복원 | Timed 롤백 증적과 post-rollback smoke |
| 신원 상한 | 권한이 다르면 새 역할에 전용 신원을 사용하고 non-executor 역할은 Thor 신원 또는 실행기 역할을 획득할 수 없음 | Terraform 신원/RBAC assertion과 effective-access 탐색 |

두 graduated 서비스는 각자의 schema, producer identity, logical topic, hash 기반 consumer group,
준비 상태, offset 소유권 및 DLQ routing을 유지할 때 하나의 physical Event Hub에서 versioned logical
channel을 multiplex할 수 있습니다. Broker entity를 공유해도 서비스 소유권이나 상태는 병합되지 않으며,
그 자체로 graduation gate를 충족하지 않습니다.

실패한 binary 게이트를 weighted 점수로 보상할 수 없습니다. 승인된 분리는 exact 근거 기준 시점을
기록하며 90일 안에 배포가 시작되지 않으면 만료되어 다시 평가합니다.

## 후보 결정

다음 결정은 현재 Operator API 인벤토리와 deployed 앱 형태의 패키지/프로세스 후보에
점수표를 적용한 결과입니다.

| 후보 | 현재 결정 | 이유와 다음 근거 |
|-----------|-----------|----------------------|
| Isolated 실행기 | 필수 프로그램 목표, 전환은 게이트 적용 | 권한 격리가 forcing 트리거입니다. 효과 권한을 Core에서 이동하기 전에 versioned 명령/증적 전송 계층, 영속 중복/reorder/재시작 행동, 독립적인 텔레메트리, 비용, effective 접근, exact-topology smoke, timed 롤백을 통과해야 합니다. |
| Operator API `application` 서비스 | 보류 | 타입이 지정된 프로세스 내 경계가 있지만 독립 규모, 권한, 실패 트리거가 측정되지 않았습니다. |
| Operator API 읽기 변환 결과 | 보류 | 읽기 전용 패키지 소유권은 명확하지만 규모 트리거 또는 독립 저장소가 정당화되지 않았습니다. |
| Operator API SSE 스트리밍 | 보류 | Versioned 중계/재생 계약과 측정된 연결 격리 benefit이 필요합니다. |
| 문서 인제스트 API | 승인 | 권한과 scaling 격리, 타입이 지정된 전송 계층, role-scoped 데이터베이스 접근, 탐색, co-host 롤백이 구현됐습니다. |
| 문서 인제스트 워커 | 승인 | 영속 임차 기간/CAS 점유, 재시작/reorder/DLQ 테스트, 내부 상태, dedicated 신원, 규모 게이트가 구현됐습니다. |
| 대화 채널 런타임 | 여섯 번째 distribution이 아닌 edge adapter workload로 승인 | 공개 프로바이더 인증 유입과 channel-secret 격리가 forcing trigger입니다. Operator distribution, conversation writer, migration branch 및 semantic EventBus bridge를 사용하고 executor 권한이 없는 전용 신원을 받으며 [운영 A3 채널 런타임](../interfaces/production-a3-channel-runtime-ko.md)의 gate를 통과해야 합니다. |
| 시스템 지식 서비스 | 독립 구현 승인, 운영 전환 보류 | 전용 봇은 저장소 기반 release 산출물, Teams 신원 및 검색 장애를 Core, Operator Service 및 운영 A3 edge 밖에 둡니다. 패키지, Managed Identity Blob CAS 및 Terraform을 구현했지만 운영 활성화에는 [시스템 지식 서비스](../interfaces/system-knowledge-service-ko.md)의 정확한 이미지 canary, 비용, 신원 및 15분 이내 롤백 근거가 필요합니다. |
| Background read-task 실행기 | 별도 서비스로는 보류 | 영속 시도는 있습니다. 첫 운영 연결은 버전 지정 전송을 사용하는 선택적 Core 조정기로 실행합니다. 독립 서비스 전환에는 측정된 비용/실패 트리거와 완전한 점수표가 계속 필요합니다. |
| 스케줄러, 인벤토리, 측정, canary 작업 | 작업으로 승인 | 범위가 제한된 run-to-completion 계약과 dedicated 신원이 out-of-band Container Apps 작업을 이미 정당화합니다. |
| 권위 있는 control-loop 단계 | Ad hoc 서비스로 거절 | 에이전트 single-writer 소유권, 필수 의존성, 타입이 지정된 pub/sub, 완전한 실행 safeguard를 보존하지 않으면 단계를 분리할 수 없습니다. |

서비스가 소유하는 Operator parity 매니페스트에는 인증된 읽기 전용 `/agents/activity`
변환 결과가 포함됩니다. 이 소유권은 보류된 서비스 전환 결정을 변경하지 않으며 해당 경로에 결정,
승인 또는 실행 권한을 부여하지 않습니다.

Console 라우트 전용 카탈로그는 표현 계층이 소유하는 자산으로 유지됩니다. 공유 정적 키 검증에
영어 원본 카탈로그를 등록해도 서비스 또는 데이터 소유권은 바뀌지 않으며 결정, 승인 또는 실행
권한을 부여하지 않습니다.

## 데이터 소유권 매트릭스

Logical 기록 또는 수명 주기 전이 하나에는 쓰기 담당 하나만 존재합니다. 매트릭스가 겹치지 않는
전이 또는 열을 이름으로 지정하고 데이터베이스 권한 부여와 개정 번호/CAS 검사가 분리를 강제할
때만 physical 표 공유를 허용합니다. 읽기 담당은 배포 proximity로 쓰기 담당이 되지 않습니다.

| 데이터 또는 표 | Single 쓰기 소유자 | 허용된 변환 결과 읽기 담당 | 이행 소유자 |
|-----------------|--------------------|--------------------------|-----------------|
| `audit_log` | 추가 전용 감사 저장소를 통한 Saga | Operator API 감사 변환 결과, Norns 검토된 intake, 검증 작업 | SQL 마이그레이션 |
| Operator API 읽기 변환 결과 | 영속 쓰기 없음. Pure 변환 결과 코드는 request-local 값만 소유 | 이름이 지정된 권위 있는 저장소를 사용하는 인증된 경로 | 해당 없음 |
| `operator_incident_projection` | 각 Saga/Executor 감사 insert에서 파생 transition을 만드는 Core 소유 database trigger. Runtime 역할에는 직접 쓰기 권한이 없음 | 인증된 Operator 인시던트 roster 및 attention projection | Core service migration, Operator service 읽기 grant |
| Operator API SSE 스트리밍 | 영속 쓰기 없음. Connection-local 커서/backpressure 상태만 소유 | Authorized 단계/활동 스트림과 영속 재생 변환 결과 | 해당 없음 |
| `conversation_record`, `conversation_turn`, `conversation_policy` ([이행 0019](../../../migrations/alembic/)) | Owning principal의 user-context/대화 애플리케이션 서비스 | Operator API 대화/이력 변환 결과 | SQL 마이그레이션 |
| `conversation_image` | principal 범위로 한정된 Operator API 이미지 저장소 | 인증된 owning-principal 이력 경로 | SQL 마이그레이션 |
| `conversation_outbound_delivery*`, `conversation_adapter_breaker`, `conversation_channel_message_claim` | Operator 영속 conversation-delivery 조정기 | Operator API 전달 상태와 claimed 작업의 Operator edge adapter | Operator service migration branch |
| `background_task_attempt`, `background_task_progress`, `background_task_completion`, `background_task_projection_outbox` ([이행 0040/0051/0088](../../../migrations/alembic/)) | Background-task 조정기/저장소 | Owner-scoped Operator API 변환 결과와 완료 전달 | SQL 마이그레이션 |
| `read_investigation_run`, `read_investigation_run_progress`, `read_investigation_run_completion` | Core 대화형 읽기 조사 조정기/저장소 | 소유자 범위 Operator API 재생 및 완료 전달 | Core 서비스 migration, Operator 서비스 읽기 권한 |
| `scheduled_task`, `schedule_dispatch_run`, `scheduled_conversation_anchor` | 정의와 CAS-claimed 전달 실행의 스케줄러 서비스/저장소 | Operator API 스케줄러/실행 변환 결과와 이어가기 전달 | SQL 마이그레이션 |
| `inventory_snapshot*`, `inventory_active` | Full-snapshot 실제 적용 전환의 인벤토리 synchronization 작업 | Core 인벤토리 프로바이더와 authorized Operator API 인벤토리 변환 결과 | SQL 마이그레이션 |
| `inventory_realtime_resource`, `inventory_realtime_link` | 정규화된 프로바이더 이벤트의 realtime 인벤토리 projector | 인벤토리 materializer와 authorized 그래프 변환 결과 | SQL 마이그레이션 |
| `measurement.*` 추가 전용 감사/상태 이름 공간 | 추가 전용 감사와 namespaced StateStore 프로바이더를 통한 측정 실행기 | 실제 적용 검토, KPI, Operator API 측정 변환 결과 | Shared StateStore와 SQL 마이그레이션 |
| Canary 브로커 이벤트와 resulting 최종 감사 | Canary 작업이 synthetic 이벤트를 쓰고 normal 에이전트 파이프라인과 Saga가 resulting 상태/감사를 소유 | 시작/배포 검증과 상태 변환 결과 | Event 스키마 소유자. Canary 표 없음 |
| `document_upload_session`, `document_version` - 생성/업로드/received/취소 전이 | 문서 인제스트 API 서비스 | 인제스트 API 상태/검색 권한 확인과 워커 처리 | SQL 마이그레이션 |
| `document_upload_session`, `document_version` - quarantined부터 최종 처리 전이 | 문서 인제스트 워커 | 인제스트 API 상태/검색 변환 결과 | SQL 마이그레이션 |
| `document_worker_claim` | 인제스트 워커 역할 아래 문서 메타데이터 점유 CAS | 조정과 operational 진단 | SQL 마이그레이션 |
| 통제된 문서의 `knowledge_chunk` | 문서 인제스트 워커/인덱스 어댑터 | Authorized Operator API 검색 변환 결과 | SQL 마이그레이션 |
| `document_api_outbox` | API 소유 수명 주기 및 deletion-request 이벤트의 문서 인제스트 API | API 발신함 drainer | 문서 인제스트 API 이행 가지 |
| `document_worker_outbox` | 워커 소유 수명 주기 이벤트의 문서 처리 워커 | 워커 발신함 drainer | 문서 처리 워커 이행 가지 |
| `executor_receipt_outbox` | 최종 증적 전달의 Isolated 실행기 | 실행기 증적 drainer | Isolated 실행기 이행 가지 |
| `operator_assignment_receipt` | Operator가 인증된 명령과 발신 제안을 원자적으로 추가하며 런타임 수정·삭제는 금지 | Core의 정확한 참조 읽기 | Core의 `core_assignment_receipts_20260914`와 이에 의존하는 Operator 추가·읽기 권한 |
| `licensing_trial` | Core가 단일 행을 한 번 활성화하고 리비전 조건으로 관측을 진행하며, 트리거가 활성화 시각·연결·시계 거부를 불변으로 유지하고 어떤 역할도 DELETE를 받지 않음 | 없음. 사용권 해석기가 Core를 통해 읽음 | Core의 `core_licensing_trial_20260929` |
| `licensing_entitlement_state` | Core가 단일 행의 안내 값과 관측 시각을 기록하며 그 시각을 과거로 되돌리지 않고, 어떤 역할도 DELETE를 받지 않음 | Console 워터마크용으로 인증된 응답에 표시하기 위한 Operator의 `SELECT`만 허용 | Core의 `core_licensing_entitlement_state_20261001`, Operator 읽기 권한 `operator_entitlement_state_read_20261001` |
| `state_kv` `human_assignment:` | Core의 감사된 배정 수명 주기이며 데이터베이스가 Operator 쓰기를 거부 | Operator의 정확한 사례 효과 조회와 발신함 리비전 확인 | Core가 공유 테이블과 추가 방어를 소유하며 증적이 남아 있으면 파괴적 롤백은 차단 |
| `state_kv` namespaced 기록 | 각 키 이름 공간이 이름으로 지정한 subsystem | 해당 subsystem 프로바이더 계약이 명시한 변환 결과 | SQL 마이그레이션 |
| `state_kv` `runtime:detection-lifecycle:` 기록 | Pod 수명 주기 기록기를 통한 Core analyzer tick | 인증된 Operator API `/detection-readiness` 수명 주기 프로젝션, 읽기 전용 | SQL 마이그레이션 |
| Agent-owned control-loop 객체와 토픽 | 각 객체 타입에 선언된 single pantheon 에이전트 | 등록된 타입이 지정된 구독자와 cited 읽기 변환 결과 | Shared 계약/카탈로그 소유자. Service-local 이행 없음 |

새 후보는 구현 전에 데이터 행을 추가합니다. 쓰기 담당이 겹치는 행, 소유자가 "shared 서비스"인
행, 이름이 없는 이행 경로는 실제 적용 전환을 차단합니다.

Direct 및 streamed 읽기 실행은 기존 Core distribution 안에 유지됩니다. Core만 프로바이더 I/O
전에 모드를 선택하고 실행, 진행 상황, 취소 및 완료 발신함 전이를 씁니다. Operator는 제안과 취소
명령을 인증하고 SELECT 전용 권한 아래에서 소유자 조건으로 해당 테이블을 읽으며, 버전이 지정된
완료 인계 뒤 대화 또는 채널 구체화를 소유합니다. 전송 연결 해제는 재생 구독자만 분리하며 상태
전이 권한을 부여하지 않습니다.
## 프로세스 간 계약 매트릭스

| 계약 | 스키마 소유자 | 생산자 | 소비자 | 파티션 키 | 호환성 | 재시도, DLQ, 멱등성, 보존 |
|----------|--------------|----------|----------|---------------|---------------|------------------------------------|
| 문서 Saga 감사 이벤트 `1.0.0` | [문서 감사 스키마](../../../crates/contracts/fdai-contracts/src/) | Saga | 인제스트 audit-gated 워커 | `upload_id` | 가산 필드, old/new producer-consumer 테스트 | At-least-once, 잘못된 기록은 형제 DLQ, [단계 점유](../../../migrations/alembic/)이 멱등성 fence, 이벤트 1일/DLQ 7일 |
| 문서 Muninn 인덱스 명령 `1.0.0` | [문서 인덱스 스키마](../../../crates/contracts/fdai-contracts/src/) | Muninn | 인제스트 인덱스 워커 | `upload_id` | 가산 필드, 지원하지 않는 버전은 실패 시 차단 | At-least-once, 잘못된 기록은 형제 DLQ, completed 인덱스 점유는 최종 dedupe, 이벤트 1일/DLQ 7일 |
| 문서 deletion 요청 `1.0.0` | `fdai-service-contracts` packaged JSON 스키마 | 문서 인제스트 API | 문서 처리 워커 | `document_id` | 가산 필드, 지원하지 않는 버전은 실패 시 차단 | Transactional API 발신함, exact 업로드/버전 개정 번호 fence, 워커 stage-claim dedupe, 잘못된 기록은 형제 DLQ |
| 문서 수명 주기 활동 | [문서 서비스 계약](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/crates/contracts/fdai-contracts/src/migrated/document.rs) | Owned 전이의 인제스트 API 또는 워커 | 감사/진행 상황 소비자와 Huginn 유입 브리지 | `document_id` | 내용이 없는 가산 이벤트 묶음 | 고정된 액션/버전 멱등성, 조정이 저장된 사실 재발행, 이벤트 1일/DLQ 7일 |
| 배정 요청과 수신 결과 `1.0.0` | `fdai-service-contracts`의 형식화된 배정 기록 | Operator의 불변 제안 발신함, Core 수신 결과와 Saga가 봉인한 사례 관찰 | Huginn/Forseti/Var/Saga/Muninn, 검토용 문서 전달, 정본 효과를 읽는 Operator | 불변 Operator 사례 ID | 첫 버전만 지원하며 알 수 없는 버전은 차단 | 임대 점유로 제한한 최소 한 번 전달, 원본 유효 시간 5분, 사례 CAS에 전체 명령 증적 보존, 내용을 제거한 오류 격리, 일반/DLQ 보존 1일/7일, 보존된 감사 증적은 현재 승인이 아님 |
| Operator 명령/제안 이벤트 | [Event](../../../crates/contracts/fdai-contracts/src/)와 [액션](../../../crates/contracts/fdai-contracts/src/) 계약 | Operator API 명령 신원 | Huginn/Forseti 타입이 지정된 파이프라인 | 정규화된 `resource_id` | 레지스트리 semver와 가산 호환성 | At-least-once, 카탈로그 멱등성 키, normal 이벤트/DLQ 보존 1일/7일 |
| Operator 의미 턴 `1.2.0` | `fdai-service-contracts` 의미 요청 및 변환 결과 codec | Operator API 영속 발신함 / Core 의미 런타임 | Core 의미 소비자 / Operator 변환 결과 소비자 | `request_id` | N은 `1.0.0`, `1.1.0`, `1.2.0`을 수락하며 `1.2.0` 페이로드를 downgrade하지 않음 | At-least-once, 멱등적 생산자, 변환 결과 영속성 이후 수동 커밋, malformed JSON은 형제 DLQ, 영속 요청/변환 결과 dedupe |
| 읽기 조사 요청 `1.0.0` | `fdai-service-contracts` 요청 코덱 | Operator API 영속 제안 발신함 | Core 읽기 조사 소비자와 Core 소유 background-task 조정기 | 소유자와 생성 멱등성 키에서 파생한 정본 `task_id` | 정확한 `1.0.0`, 지원하지 않는 버전은 실패 시 차단, 가산 후속 버전은 N/N-1 코덱 검사 필요 | At-least-once, 한 작업의 시작 및 취소가 같은 partition을 사용, Operator CAS 점유는 브로커 수락 뒤에만 닫힘, malformed 기록은 형제 DLQ로 이동, Core는 partition identity를 다시 검증하고 소유자와 멱등성 키로 중복 제거하며 영속 작업 또는 최종 실행 원장을 저장한 뒤에만 전송을 커밋, 일반/DLQ 보존 1일/7일 |
| 읽기 조사 완료 `1.0.0` | `fdai-service-contracts` 완료 codec | Core 소유 background-task 완료 발신함 | Operator 완료 consumer, inbox, conversation writer 및 영속 outbound delivery | 정본 `task_id` | 정확한 `1.0.0`, 가산 후속 버전은 N/N-1 decoder를 유지하며 새 payload를 downgrade하지 않음 | At-least-once, Core는 broker 수락 뒤에만 완료를 닫음, malformed 기록은 sibling DLQ로 이동, 일치하지 않는 기록은 범위가 제한된 retry 뒤 quarantine, 하나의 Operator transaction이 inbox, turn 및 outbound enqueue를 dedupe, 일반/DLQ 보존 1일/7일 및 영속 purge는 계약 기한을 따름, rollback은 양쪽 발신함과 수락된 모든 Operator 기록을 보존 |
| 에이전트 introspection 요청/회신 | [Agent-introspection 전송 계층](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/services_rs/core-control-plane/src/migrated/fdai/delivery/agent_introspection_bus.rs) | Bragi/Operator API 브리지 | Addressed 에이전트와 범위가 제한된 회신 소비자 | 상관관계 id | 프로세스 분리 전 versioned 요청/회신 묶음 | 범위가 제한된 시간 초과/재시도, 권한 없음, content-redacted 실패, 브로커 보존 1일 |
| 실행기 명령 `1.0.0` 및 증적 `1.0.0` / `1.1.0` | [실행기 전송 계층](../../../crates/contracts/fdai-contracts/src/) | Core Thor 실행 포트 | Isolated 실행기와 Core 증적 클라이언트 | exact 대상 리소스 참조 | `1.0.0` 증적은 효과가 없고 가산 `1.1.0`은 전달을 보고하지만 독립적인 검증을 주장할 수 없음 | At-least-once, poison DLQ, 고정된 Core 소비자 그룹, 프로바이더와 실행기 멱등성, normal/DLQ 보존 1일/7일 |

계약 보존은 감사 보존이 아닙니다. Event Hubs는 현재 normal 개체를 1일, 형제
DLQ를 [Event Hubs 모듈](../../../infra/modules/event-bus/event-hubs-kafka/main.tf)에서 7일 보존합니다. 영속 상태와 감사는 각각의 통제된 보존 정책을 따릅니다.

마이그레이터는 적용한 모든 파일을 데이터베이스에 기록합니다. 아직 기록되지 않은 파일만
[`0000_execution_order.json`](../../../migrations/0000_execution_order.json)의 순서로 적용합니다. Python
버전의 스키마 지문 검사, 서비스 기준선 도입, 롤백 증적은 Rust에 대체 구현이 없습니다.

## 신원과 배포 매트릭스

| 배포 역할 | 신원과 권한 | 실행기 권한 | Ingress / 형태 |
|-----------------|-----------------------|--------------------|-----------------|
| Core 컨트롤 플레인 | 결정, audit-intent, 복구, event-transport 역할. 현재 배포는 전환 전까지 실행기 UAMI를 임시로 보유 | 전환 후 없음 | 내부 headless Container App |
| Isolated 실행기 | 실행기 UAMI와 등록된 action-specific 역할 | 전환 후 유일한 보유자 | 내부 event-driven Container App |
| Operator API 읽기 역할 | 읽기 UAMI, 변환 결과 저장소, 명령 전송 계층 없음 | 없음 | 인증된 공개 API |
| Operator API 명령 역할 | 통제된 요청의 event-transport 전송/수신만 허용 | 없음, 요청은 타입이 지정된 게이트로 재진입 | Operator API 조립에 연결된 |
| 인제스트 API | 업로드/검색 DB 역할, ADLS 업로드/삭제, Event Hubs 전송 | 없음 | 공개 HTTPS Container App |
| 인제스트 워커 | 워커 DB 역할, ADLS 처리, Event Hubs 전송/수신, 임베딩/OCR | 없음 | ClamAV를 포함한 내부 Container App |
| 인제스트 이행 | `alembic upgrade head`용 administrator DSN 읽기와 ACR pull. 신원은 run-to-completion 작업에만 첨부 | 없음 | 수동 Container Apps 작업 |
| Operator 채널 edge workload | Operator conversation role, 채널 secret 및 범위가 제한된 메시지 전송만 허용 | 없음 | Operator distribution의 별도 public ingress process |
| Scheduled 작업 | Job-specific 신원과 최소 data-plane 역할 | 타입이 지정된 액션이 Thor로 돌아가는 경우 외에는 없음 | Run-to-completion Container Apps 작업 |

런타임, 환경, 근거 프로파일, 포크 상태는 non-executor 신원을 실행기 권한으로
변환할 수 없습니다.

## 경계 docstring 계약

AST 검사기는 exact 검토된 architectural 모듈에만 적용합니다. 의미 truth를 추론하지 않으며
생성된 코드, 고정본, trivial 보조 로직, architectural responsibility가 없는 패키지 표시를 검사하지
않습니다. 범위에 포함된 모듈 docstring은 다음 비어 있지 않은 섹션을 사용합니다.

- **Responsibility:** 경계가 존재하는 한 가지 이유입니다.
- **경계:** 입력/출력과 외부에 남겨야 하는 행동입니다.
- **권한 and 상태:** 수행할 수 있는 결정/쓰기, 보유할 수 없는 권한, 영속 상태 소유자입니다.
- **의존성:** 의존할 수 있는 계약 또는 조립 입력입니다.
- **배포:** 프로세스 또는 패키지 역할과 네트워크 경계 생성 여부입니다.

범위 구성은 `report` 또는 `enforce`를 선택합니다. 보고 발견 사항은 표시되지만 차단하지
않습니다. Accountable 소유자가 가져오기, 상태 쓰기, 신원, 프로세스 배선과 대조해 다섯 섹션을
확인하고 exclusion이 남지 않은 범위만 강제 적용으로 이동합니다. Exact justification이 있는 exclusion은 기존
공백을 suppress할 수 있습니다. 누락된 파일, 범위 밖 exclusion, compliance 후 남은 exclusion은
stale로 처리되어 검사기가 실패합니다. AST 검사기 통과는 structure와 비어 있지 않은 텍스트만
증명합니다. 의미 accuracy는 아키텍처 검토와 executable 테스트가 계속 담당합니다.

## 관련 문서

| 알아볼 내용 | 문서 |
|-------------|------|
| 5개 서비스 작업 패키지와 진행 상태 | [서비스 분해 실행 계획](service-decomposition-execution-plan-ko.md) |
| 저장소 패키지와 의존성 경계 | [프로젝트 구조](project-structure-ko.md) |
| Azure 프로세스 형태와 롤백 | [배포 및 온보딩](../deployment/deploy-and-onboard-ko.md) |
| Operator API 기준선 인벤토리 | [Operator Console 모듈 지도](../interfaces/operator-console-module-map-ko.md) |
| 에이전트 single-writer 권한 | [에이전트 Pantheon](../agents/agent-pantheon-ko.md) |
