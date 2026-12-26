---
title: Phase 3 - 통합 컨트롤 루프 (Resilience · Change Safety · Cost Governance)
translation_of: phase-3-integrated-loop.md
translation_source_sha: 34c9457ac8a7a1ff851c0ea438fd03434b5ae246
translation_revised: 2026-11-30
---

# 단계 3 - 통합 컨트롤 루프 (복원력 · 변경 안전성 · 비용 거버넌스)

**목표**: 세 초기 버티컬을 하나의 컨트롤 루프 아래 통합하고 자율-운영 MVP 딜리버리 - 복원력,
변경 안전성, 비용 거버넌스를 단일 리스크-게이팅 루프를 통해 종단으로 실행하는 첫 릴리스 -
스케줄된 DR/chaos 테스트와 비용 auto-actions 포함. 이 단계는 새 티어를 추가하지 않음;
P2에서 딜리버리된 T0/T1/T2 라우터, quality 게이트, 리스크 게이트
([phase-2-quality-and-t1-ko.md](phase-2-quality-and-t1-ko.md) 참조) 를 하나의 루프로
구성하고, [architecture.instructions.md](../../../.github/instructions/architecture.instructions.md)
에 정의된 안전 불변식과 컨트롤 루프 배선을 강제.

여기의 모든 RPO/RTO, 절감, lead-time 수치는 **명시된 목표에 대해 고정 시나리오 세트와 측정
윈도우에서 보고된 측정값** - 절대 추정치나 unbaselined 배수 아님
([goals-and-metrics-ko.md](../architecture/goals-and-metrics-ko.md) 참조).

## 산출물

각 산출물은 아래 섹션에 매핑. 모듈 참조는 [`services/core-control-plane/src/fdai/`](../architecture/project-structure-ko.md)에서
해당 산출물을 담고 있는 주요 Python 패키지를 가리킴.

- 복원력, 변경 안전성, 비용 거버넌스에 걸친 **통합 컨트롤 루프** - 하나의 `trust-router` →
  `risk-gate` → `executor` → `audit` 경로, 리소스별 순서/락과 크로스-버티컬 충돌 처리
  ([통합 컨트롤 루프](#통합-컨트롤-루프)).
  모듈: [core/control_loop.py](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/crates/core/fdai-domain-core/src/migrated/control_loop/orchestrator.rs),
  [core/risk_gate/precedence.py](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/crates/core/fdai-domain-core/src/migrated/risk_gate/precedence.rs).
- 윈도우-기반 테스트 장애 조치 / game 일, 딥 DB-DR 처리, 측정된 RPO/RTO 보고 있는 **DR/Chaos
  스케줄러** ([#dr--chaos--스케줄된-주기-테스트](#dr--chaos---스케줄된-주기-테스트)).
  모듈: [core/verticals/resilience.py](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/crates/core/fdai-domain-core/src/migrated/verticals/resilience/orchestrator.rs).
- 교정 PR로 딜리버리되는 리스크-게이팅 자율성 있는 **FinOps auto-actions**
  ([FinOps](#finops)).
  모듈: [core/verticals/finops.py](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/crates/core/fdai-domain-core/src/migrated/verticals/cost_governance/finops.rs).
- 저위험 auto-merge/조정, 고위험 HIL 로의 **통합 변경 안전성**
  ([변경 안전성](#변경-관리-통합)).
  모듈:
  [core/verticals/change_safety.py](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/crates/core/fdai-domain-core/src/migrated/verticals/change_safety/orchestrator.rs).
- **어슈어런스 트윈 (주변 + 시뮬레이션)** - 변경 이벤트에서의 선제적 변경별 리뷰,
  변경 안전성(영향 범위) · 복원력(RPO/RTO 재생) · 비용 거버넌스(비용 델타)가
  공유하는 그래프 전체 what-if, shadow remediation-PR 제안, 그리고 온디맨드
  `PostureAssessmentReport` 패널. 설계는 [assurance-twin-ko.md](../operations/assurance-twin-ko.md);
  각 시뮬레이션 발견 사항은 강제 적용 전에 shadow-first로 측정.

## 통합 컨트롤 루프

- **단일 경로**: 모든 도메인 이벤트는 `event-ingest` 에서 정규화되고 공유 `trust-router` 로
  라우팅되며 `executor` 가 액션하기 전에 같은 `risk-gate` 를 통과. 도메인은 규칙과 아이덴티티에서
  다름, 루프 구조가 아님.
- **버티컬별 아이덴티티**: 복원력, 변경 안전성, 비용 거버넌스는 각각 자체 액션 화이트리스트에
  범위된 **별개 user-assigned Managed Identity** 하에 실행, 영향 범위가 버티컬로 한계되고 어떤
  버티컬도 다른 버티컬의 아이덴티티를 assume할 수 없음 ([security-and-identity-ko.md](../architecture/security-and-identity-ko.md)).
- **순서와 락**: 같은 리소스를 변형하는 액션은 리소스별 키에 직렬화; `executor` 는 액션 윈도우
  전체에 대해 리소스별 락 보유. 한 리소스의 동시 변형은 도메인 간 상호 배제.
- **크로스-버티컬 충돌 처리**: 헌법 hard 제약이 먼저 부적격 선택지를 제거합니다. 남은
  soft-objective 액션이 같은 윈도우에 같은 리소스를 대상으로 하면 기본 우선순위는
  **복원력 안전성 보류 > 변경 안전성 > 비용 거버넌스**입니다. 낮은 선택지는 연기 및
  재평가되거나 HIL로 escalate되며 충돌은 racing으로 해결하지 않습니다.
- **타입이 지정된 후보 결합**: Loki, Heimdall, Njord는 기존 소유 토픽에 복원력, 변경
  안전성, 비용 거버넌스 후보를 게시합니다. Forseti는 같은 리소스, 상관관계, 기준 시점에
  대해 버티컬별 후보를 정확히 하나씩 결합한 뒤 Odin에 중재를 요청합니다. 동일한 재전달은
  no-op이며 충돌하는 중복, 동시 후보 세트, 제한된 시간 안에 완성되지 않은 세트는 액션 없이
  사람 승인으로 종결됩니다.
- **감사되는 처리 결과**: Odin은 모든 후보에 `win`, `defer`, `hil`을 기록합니다. Saga는
  중재 결정과 종결 판정을 보존하며 결과 `ActionRun`은 Thor만 게시할 수 있습니다. 선택된
  전문가의 아이덴티티는 시작 주체로 유지되며 실행기가 되지 않습니다.
- **멱등**: 모든 P3 액션은 안정 멱등성 키를 사용; 재전달된 이벤트와 재시도된 액션은 이미
  적용된 상태에서 no-op.
- **감사**: 모든 종단 결과 - auto-apply, HIL approve/거부/시간 초과, defer, abstain, 모든 스케줄
  DR 실행과 FinOps 액션 - 이 이벤트 id, 도메인, 티어, 결정, 아이덴티티, 모드(shadow/강제 적용),
  롤백 참조 있는 추가 전용 감사 엔트리를 씀.
- **Shadow first**: 각 새 P3 액션(DR 실험 타입, FinOps 액션, 크로스-도메인 규칙) 은 **shadow
  모드**(judge-and-log, 변형 없음) 로 출시되고 정책 위반 escape 0으로 측정된 검증 후에만
  액션별로 강제 적용으로 승격.

## DR / Chaos - 스케줄된 주기 테스트

- **윈도우-기반 스케줄러**: DR 장애 조치와 Chaos 실험을 승인된 유지 윈도우(테스트 장애 조치 /
  game 일) 안에서만 실행. 스케줄러는 **freeze/quiet 기간** 과 리소스별 **opt-out 태그** 존중,
  **동시 실험** 상한(blast-radius 한도), 각 실행 전후 운영자 알림.
- **실행 예약**: 하나의 스케줄러 프로세스는 시작 전에 용량을 원자적으로 예약하고
  `RUNNING` handle을 이후 polling을 위해 유지하며 최종 성공 또는 검증된 롤백 후에만
  용량을 해제합니다. Rollback 실패는 자리를 계속 점유합니다. 둘 이상의 스케줄러 프로세스를
  사용하는 배포는 강제 적용 전에 영속 프로세스 간 reservation을 연결해야 하며 호출자가
  제공한 개수만으로는 충분하지 않습니다.
- **시간 box**: 모든 실험은 finite 긍정 `max_duration_seconds`를 가집니다. 경과 시간이
  해당 한계에 도달하면 스케줄러는 polling을 중단하고 롤백을 호출합니다. Rollback 실패는
  reservation을 유지하며 복구가 검증될 때까지 replacement 실험을 차단합니다.
- **RPO/RTO 보고**: 각 실행에 대해 명시된 목표 대비 **측정된 RPO** (장애 조치 데이터 손실) 와
  **측정된 RTO** (복원된 서비스까지 wall-clock) 를 실행에 대한 median과 p90으로 고정 측정 윈도우에
  보고 ([goals-and-metrics-ko.md](../architecture/goals-and-metrics-ko.md)). RPO/RTO가 목표를 위반한 실행은
  조용히 평균되지 않고 플래그.

### DR 안전 불변식 (모든 실험)

각 실험 경로는 7개 안전조건을 모두 충족해야 함, 아니면 출시 안 됨
([architecture.instructions.md](../../../.github/instructions/architecture.instructions.md)):

- **Stop-condition**: 실험을 auto-halt하는 명시적 abort 트리거(헬스 프로브 실패, 에러율/지연
  임계, 실행 시간 박스 초과).
- **Blast-radius 한도**: 스코프, 배치 크기, 동시성 상한; 실험은 범위가 제한된 리소스 세트 대상,
  한 번에 전체 환경 아님.
- **Rollback**: stop 또는 실패 시 이전 상태 복원하는 테스트된 자동 롤백; 롤백은 강제 적용 전
  shadow에서 실행.
- **격리**: 프로덕션은 절대 chaos 대상 아님 - 실험은 non-prod 또는 격리된 복원 환경에 대해
  실행(Deep DB-DR 참조). 프로덕션 리소스의 chaos는 기본 거부, 불가피한 곳에서는 HIL 승인 +
  명시적 격리 필요.

### Deep DB-DR (stateful - 전용 설계)

Stateful 서비스는 stateless처럼 "kill and revive" 될 수 없으므로, DB-DR은 라이브 프로덕션 DB가
아니라 격리된 사본에서 실행.

- **Replication/백업**: point-in-time 복원 (PITR / continuous 복원), geo-replication
  (활성 geo-replication / 읽기 복제본), 주기 backup-restore 예행 연습.
- **테스트 방법** (모든 스텝 필요, 순서대로):
  1. **격리 환경으로 복원** - 복제본/스냅샷을 프로덕션으로 쓰기 경로 없는 네트워크-격리
     환경으로 복원; 테스트 후 환경 tear down.
  2. **결정론적으로 무결성 검증** - 검증기가 소스 스냅샷 대비 행/기록 카운트, 암호화 컨텐트
     체크섬, referential/제약 일관성 검사; 어떤 mismatch도 실행 실패.
  3. **앱-레벨 smoke 테스트** - 복원된 사본에 대해 대표 읽기와 쓰기 작업 실행하여 애플리케이션-
     레벨 복구 가능성 확인.
- **실행 경계**: `fdai.delivery.db_dr_drill_cli` 실행기는 제거되었고 루트 Terraform 스택에는
  DB-DR 훈련 작업이 없습니다(`dr_drill_enabled`는 `false` 유지). 훈련 설계는 Azure 특정 시점 복원, 범위가 제한된
  PostgreSQL 행 수와 체크섬 비교, 롤백되는 읽기/쓰기 smoke 검사, 영속 감사 및
  `DbDrVerifier.run`을 조립합니다. Azure와 PostgreSQL 가져오기는 전달 계층에만 있고 Core에는
  프로바이더 중립 검증기와 Protocol만 남습니다.
- **신원 경계**: 스케줄러와 DB-DR 작업 설계는 서로 다른 비실행기 신원을 사용합니다. 스케줄러는
  이미지 가져오기, 상태 저장소 비밀 읽기 및 Event Bus 전송 권한만 받습니다. DB-DR은 원본
  읽기, 이미지 가져오기, 상태 저장소 비밀 읽기 및 미리 만든 격리 대상 리소스 그룹 안의
  PostgreSQL 복원과 삭제 권한만 받습니다.
- **RPO 방법론**: replication lag를 지속 측정(p50/p95/max 보고), forced-failover 예행 연습에서
  장애 조치 시점의 **실제 데이터 손실** 측정; 둘 다 같은 윈도우에서 RPO 목표와 비교.
- **RTO 방법론**: **장애 조치 트리거부터 검증된 복원 서비스까지 wall-clock** 측정(복원 +
  장애 조치 + 무결성 통과 + smoke 통과); median과 p90 보고, RTO 목표와 비교. Large-DB
  복원 RTO는 가정이 아니라 측정.
- **승격 게이트**: DB-DR은 무결성 검증과 smoke 테스트가 시나리오 세트에서 무결성 mismatch 0으로
  통과할 때까지 shadow에 유지.

## FinOps

- **트리거**: 비용 이벤트 / 이상(네이티브 이상 감지가 후보를 루프에 표면화).
- **라우팅과 자율성**: 후보 액션(idle 종료, rightsizing, spot/autoscale) 은 공유
  `trust-router` 로 라우팅되고 `risk-gate` 게이팅 - **non-prod, 저위험 액션은 auto-execute;
  프로덕션-영향 액션은 HIL**.
- **딜리버리**: 액션은 **교정 PR** (GitOps) 로 딜리버리, 감사·리뷰·롤백이 git에서 옴 -
  out-of-band API 변형 아님.
- **가드레일** (모든 FinOps 액션에 필요):
  - **exclusion/opt-out 태그** 존중, 자동 scale-down이나 종료으로부터 **프로덕션** 리소스
    보호;
  - **최소-용량 하한** 와 **의존성 검사** 준수 - 종료가 의존 워크로드를 고아로 만들 수 없음;
  - **멱등** 이고 **가역** (shut-down된 리소스는 재시작 가능; rightsizing PR은 revert 가능);
  - **stop-condition**(예상치 못한 영향 시 abort) 과 **감사 엔트리** 운반.
- **결과**: 단위-비용 가시성 + 저위험 액션에 대한 자동 절감 루프; 보고된 절감은 **측정** 값,
  projected 아님.

## 변경 관리 (통합)

- 저위험 변경은 **auto-merge/조정**; 고위험은 **HIL** 로 이동, 사람이 승인·거부·요청 시간 초과
  (거부와 시간 초과는 여전히 감사하는 no-op). 승인과 실행은 별개 principal 유지
  ([security-and-identity-ko.md](../architecture/security-and-identity-ko.md)).
- **변경 lead 시간** 은 같은 시나리오 세트에서 P0 참조 에이전트 대비 **측정** 감소로 보고
  (median과 p90), [goals-and-metrics-ko.md](../architecture/goals-and-metrics-ko.md) 에 따라 - unbaselined
  "주 단위 → 시간 단위" 주장 없음.

## 테스트 가능성

- 각 도메인의 `risk-gate` 라우팅과 크로스-도메인 우선순위/연기 로직 단위 테스트; 불변식
  "high-risk는 절대 auto-execute 안 함", "shadow 모드는 절대 변형 안 함", "액션 재적용은 no-op",
  "한 리소스의 동시 액션은 직렬화" 속성 테스트.
- 모든 P3 액션 경로는 **shadow-mode 테스트**(변형 없이 판단·로그) 와 **롤백 테스트**(롤백이
  이전 상태 복원) 가짐; DB-DR은 픽스처 스냅샷에 **integrity-verification 회귀 테스트** 추가.
- DR 스케줄, FinOps 후보, 규칙 엔트리 픽스처는 시크릿과 고객 값이 없고 고정된
  키/식별자/경로는 ASCII/English를 유지합니다. Natural-language 값은 한국어와 영어를 모두 허용하며 정규화 규칙 스키마를 따름
  ([coding-conventions.instructions.md](../../../.github/instructions/coding-conventions.instructions.md)).

## Exit 기준

각 기준은 고정 시나리오 세트와 측정 윈도우에서 측정 가능
([goals-and-metrics-ko.md](../architecture/goals-and-metrics-ko.md)):

- 자율 MVP가 세 버티컬 모두에 걸쳐 7개 안전조건 강제와 **정책 위반 escape 0** 으로 운영.
- DR/Chaos가 승인된 윈도우 내 스케줄에 실행, 목표 대비 측정된 RPO/RTO(median과 p90) 보고, 자동
  롤백 검증됨.
- Deep DB-DR이 restore-into-isolated-env를 **무결성 mismatch 0** 과 앱-레벨 smoke 테스트 통과로
  완료; 프로덕션 DB는 절대 chaos 대상 아님.
- FinOps가 저위험 액션에 대해 측정된 절감으로 자동 절감 루프 폐쇄, 가드레일 강제, 프로덕션 리소스
  자동 수정 없음.
- 공유 리소스의 크로스-도메인 충돌이 우선순위/락으로 이중 변형 없이 해결, **가드 메트릭이 P0
  베이스라인 대비 회귀 안 함**.

## 열림 Questions (각각 소유자 필요)

- 안전 장애 조치 윈도우와 large-DB 복원 RTO 목표 - 소유자: DR/Chaos 리드.
- 초기 risk-classification 정책(auto vs HIL) 과 크로스-도메인 우선순위 튜닝 - 소유자: risk-gate/
  정책 소유자.
- Freeze/quiet-period 캘린더와 game-day opt-out 거버넌스 - 소유자: 운영 소유자.

## 의존성

- **P2가 검증되어야 함** ([phase-2-quality-and-t1-ko.md](phase-2-quality-and-t1-ko.md)): LLM
  quality 게이트 (T2 방어), T1 경량 티어, 지속적 규칙-업데이트 파이프라인이 shadow에서 실행되고
  측정되어야 함. P3는 이들을 하나의 루프로 구성하며 신뢰할 만해질 때까지 시작할 수 없음.
- P3 RPO/RTO, 절감, lead-time 수치가 참조 대비 비교되도록 P0 베이스라인 존재.
- **P4** ([phase-4-scale-ko.md](phase-4-scale-ko.md)) 로 공급: 통합 자율 MVP가 Azure 베이스라인
  에서 지속 측정, 패턴-라이브러리 성장, 모델 추적을 위한 P4의 시작점. **멀티 클라우드 확장은
  TBD**
  ([FDAI 핵심 원칙](../../../.github/copilot-instructions.md#fdai-core-principles-must)
  참조).

## 관련 문서

| 알아볼 내용 | 읽을 문서 |
|-------------|-----------|
| 구현 상태 및 남은 작업 | [구현 원장](../../roadmap-implementation/phases/phase-3-integrated-loop.md) |
