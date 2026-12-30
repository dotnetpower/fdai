---
title: 시계열 온톨로지 인과추론 및 Azure 변경 위험 예측 설계 스펙
status: active
scope: fdai-domain-core, fdai-ports, fdai-adapter-postgres, migrations
translation_of: temporal-causal-risk-prediction.md
translation_source_sha: a203458d1ee584efe3e365edd8b1a2561eb1cd9d
translation_revised: 2026-12-27
---

# 시계열 온톨로지 인과추론 및 Azure 변경 위험 예측 설계 스펙

## 1. 목적 및 권한 경계

이 문서는 FDAI가 PostgreSQL에 저장된 양시제(Bitemporal) 운영 온톨로지와 Azure 리소스 변경·메트릭 시계열을 결합하여 **원인-결과 검증(Rung 1.5), 사전 변경 파급 예측(Rung 2), 개입 반사실 평가(Rung 3), 2계층 근본 원인 분석(Two-Layer RCA), 동일 클래스 전역 수평 예방 갭 탐지**를 정해진 규칙대로 수행하는 아키텍처와 불변식을 정의한다.

> **권한 경계 (불변):** 인과추론과 위험 예측 결과는 `DecisionCase`, 변경 위험 등급, 리뷰 게이트의 **근거(Evidence)** 로만 제공된다. 실제 실행 허가와 변경 적용 권한은 기존 컨트롤 루프의 규칙 검증기, 안전성 검사, 승인 정책, 감사 원장에 유지된다.

---

## 2. 계층 구조 (Hexagonal Clean-Room Architecture)

| 계층 | 위치 | 책임 | 제약 |
|---|---|---|---|
| **Domain Core** | `crates/core/fdai-domain-core` | Zero-I/O 순수 Rust 인과 그래프(`causal_ontology.rs`), 시계열 인과·예측·2계층 RCA와 양시제 체인 커널(`temporal_causal.rs`) | `std` 전용, `#![forbid(unsafe_code)]`, `unwrap`/`expect`/`panic` 금지 |
| **Ports** | `crates/ports/fdai-ports` | 저장소 독립 트레이트 `TemporalCausalStorePort` | I/O 드라이버 의존 금지 |
| **Postgres Adapter** | `crates/adapters/fdai-adapter-postgres` | `as_of` 기준 양시제 토폴로지 조회, Azure 시계열 조회, 실측 실제 적용 전환 인과 간선 upsert SQL 빌더 및 `PgWireClient` 실행 | SQL 인젝션 차단, 유한 수치 및 식별자 정규화 강제 |
| **Database Schema** | `migrations/0002_temporal_causal_ontology.sql` | PostgreSQL 양시제 토폴로지, Azure 변경·메트릭 시계열, 인과 근거 원장, 예방 가드 갭 테이블 | `CHECK` 제약으로 오염·분산 0·비유한 값 차단 |

---

## 3. PostgreSQL 3계층 온톨로지 × 시계열 저장 모델

### 3.1 양시제 온톨로지 토폴로지 (`ontology_topology_bitemporal`)
- 각 관계 간선 `(source_ref, relation_type, target_ref)`은 유효 시각 구간 `[valid_from, valid_to)`와 기록 시각 `recorded_at`을 함께 보관한다.
- 모든 인과 조사와 변경 위험 예측은 고정된 근거 기준 시점 `evidence_cutoff (as_of)` 이전(`recorded_at <= as_of AND valid_from <= effective AND (valid_to IS NULL OR valid_to > effective)`)의 간선만 조회한다.
- 서로 다른 시점의 토폴로지 세대(`graph_generation`)를 혼합하지 않으며, 미래 시점 표본과 간선은 DB 쿼리와 도메인 커널 양쪽에서 이중 차단한다.

### 3.2 Azure 리소스 변경·메트릭 통합 시계열 버스 (`azure_telemetry_series`)
- **핵심 원칙:** Azure Activity Log / ARM / Terraform / AKS 변경 이벤트(`nsg_rule_change`, `rbac_assignment_change`, `keyvault_secret_expiry`, `vm_power_state_change`, `sku_downscale`, `diagnostic_settings_disabled` 등)와 관측 메트릭(`http_5xx_rate`, `p99_latency_ms`, `cpu_utilization`, `memory_pressure`, `connection_failures`)을 **동일한 스키마의 시계열 포인트**로 적재한다.
- 주요 컬럼: `(subscription_id, resource_id, resource_type, metric_or_change_concept, valid_at, ingested_at, value, status_tag, change_digest)`.
- **한 시점은 한 번만 저장한다:** 고유 키는 `(resource_id, metric_or_change_concept, valid_at, subscription_id, change_digest)`이다. 수집 구간이 겹쳐 같은 시점을 다시 읽으면 행을 추가하지 않고 값을 새 값으로 바꾼다. 같은 시각의 서로 다른 이벤트는 `change_digest`로 구분한다.
- **값의 종류:** 요청·오류·토큰처럼 세는 메트릭은 5분 합계, 사용률·연결 수처럼 수준을 재는 메트릭은 평균, 응답 시간은 밀리초로 저장한다.
- **스트레스 변환:** 오류·실패·스로틀 수와 사용률, 응답 시간만 임계값에 이를 수 있다. 단순한 처리량(요청, 토큰, 바이트)은 아무리 커도 임계값에 이르지 않는다.
- **Activity Log:** 관리(`Administrative`) 범주에서 성공한 쓰기·삭제와 설정을 바꾸는 작업(`restart`, `regenerateKey` 등)만 변경 이벤트로 저장한다. 읽기, 감사, 상태 알림, 정책 평가, 자동 확장 알림, 시작됐거나 실패한 요청은 저널에만 남긴다. 워커는 이전 버전이 저장한 행에도 같은 규칙을 적용한다.
- **로그 오류율:** 오류가 없는 리소스도 0으로 저장한다. 작업 영역마다 오류가 많은 순서로 100행까지 읽는다.

### 3.3 실측 실제 적용 전환 인과 간선 원장 (`causal_edge_evidence`)
- 워커는 매 주기 비교한 쌍의 결과를 등급과 함께 `(cause_concept, relation_type, effect_concept, evidence_grade, optimal_lag_seconds, granger_r2_gain, confounder_controlled, counterfactual_verified, evidence_cutoff, graph_digest)`로 저장한다. 읽는 쪽은 `temporal_granger_supported` 이상만 근거로 사용한다.
- 저장은 한 트랜잭션에서 지난 주기의 결과를 **교체**한다. 이번 주기에 확인되지 않은 관계는 근거로 남지 않는다. 텔레메트리를 읽지 못한 주기는 아무것도 바꾸지 않는다.
- 결론이 난 리소스 쌍은 `CausalHypothesis`와 측정값을 담은 `EvidenceArtifact`로 저장한다. 연결은 `EvidenceArtifact → evidence_supports_hypothesis / evidence_refutes_hypothesis → CausalHypothesis`, `EvidenceArtifact → evidence_concerns_resource → Resource`이다.
- 그래프로 계산한 반사실 결과는 관측이 아니므로 `association_only`보다 높은 등급으로 저장하지 않는다.

---

## 4. 핵심 추론 알고리즘 및 불변식

### 4.1 Pearl 백도어 교란변수 정밀 식별 (도구변수 오판 금지)
- `Z -> X -> Y` 체인에서 `Z`는 `X`의 도구변수(Instrument)이지 `X`와 `Y`의 교란변수(Confounder)가 아니다.
- 백도어 교란변수 집합은 `ancestors(X)`와 **`X` 경유를 차단한 `ancestors_excluding(Y, X)`** 의 교집합에서 `descendants(X)`를 제외하여 계산한다.
- 제3변수 `Z`의 d-separation 역할을 `Confounder`, `Mediator`, `Collider`, `Neutral`로 분류하여 매개변수(`X -> Z -> Y`) 과통제와 충돌변수(`X -> Z <- Y`) 편향을 원천 방지한다.

### 4.2 Rung 1.5 시계열 인과 검증 (Azure 비정상성·이상치·교란 방어)
1. **미래 표본 차단 (`as_of` cutoff):** `valid_at_ms > evidence_cutoff_ms`인 모든 표본은 통계 계산 전 제거한다.
2. **일정한 시간 격자:** 두 시계열을 같은 간격(워커는 5분)의 평균으로 맞춘다. 값이 없는 구간은 비워 두며 앞뒤 값을 이어 붙이지 않는다. 변경 이벤트는 발생할 때만 기록되므로 기록이 없는 구간은 "변경 없음(0)"이다.
3. **추세 제거:** 1차 자기상관이 `0.85` 이상인 시계열이 있으면 두 시계열과 통제 변수를 모두 차분한다.
4. **순위 변환:** 값을 순위의 정규 점수로 바꿔, 극단값 몇 개가 관계처럼 보이지 않게 한다.
5. **지연 회귀 검정:** 결과의 과거 값, 통제 변수, 하루·반나절 주기를 넣은 회귀에 원인의 과거 값(1차·2차항)을 더했을 때 오차가 줄어든 정도로 p-값을 구한다. 시험한 시차 수만큼 p-값을 보정한다.
6. **다중 비교 보정:** 한 주기에 비교한 모든 쌍의 수를 p-값에 곱해 `0.01` 이하일 때만 유지한다. 쌍이 많으면 관계가 없어도 몇 개는 우연히 유의해 보이기 때문이다.
7. **`temporal_granger_supported` 조건:** 유의함, 이득 `0.05` 이상, 역방향보다 `0.05` 이상 우세, 실패 그래프에 원인에서 결과로 가는 경로가 있음, 그래프가 지목한 교란변수가 모두 측정되고 통제됨. 하나라도 빠지면 `association_only` 이하이다.
8. **`confounded` 조건:** 통제하지 않으면 유의하지만 통제하면 사라지는 경우에만 붙인다.
9. **표본 부족:** 평소 값과 다른 값이 두 시계열 모두 15개 이상이어야 한다. 부족하면 `insufficient_evidence`이다.

관계없는 난수 시계열 6종(백색 잡음, 느린 잡음, 랜덤 워크, 극단값, 이벤트, 같은 일일 주기)으로 각 3,000회 측정한 결과, 한 쌍을 원인으로 잘못 판정한 비율은 최대 1.9%, 관련이 있다고 잘못 본 비율은 최대 4.2%였다. 40쌍 단위 보정 후에는 40쌍 묶음의 약 2.7%에서만 잘못된 결과가 하나 나왔다. 회귀 테스트가 이 상한을 지킨다.

이 등급은 시간적 선행의 근거이며 원인의 증명이 아니다. 그래프가 모르는 공통 원인(예: 두 작업이 따르는 같은 일정)은 남을 수 있다.

### 4.2.1 워커가 비교하는 쌍
- 같은 리소스 안에서 실패 그래프에 경로가 있는 개념 쌍.
- 실행 중 의존 관계(`depends_on`, `routes_to`, `runtime_calls`, `workload_depends_on`, `workload_runs_on`, `kubernetes_backed_by`, `kubernetes_scheduled_on`)로 이어진 두 리소스. 의존 대상이 원인, 사용하는 쪽이 결과이다. 사용하는 쪽의 요청량과 둘이 함께 의존하는 리소스를 통제한다.
- 구독 전체의 개념 쌍 8개.
- 한 주기의 상한은 측정 시계열 800개, 변경 기록 시계열 10,000개, 쌍 1,000개이다. 둘의 상한이 따로여서 변경 기록이 많아도 측정값을 밀어내지 않는다. 넘친 수는 워커 상태의 `series_omitted`, `pairs_omitted`로 알린다.

### 4.3 Rung 2 사전 변경 위험 예측 (`do(Azure Change)` × `is_a` × 3값 `unless`)
- 상위 실패 메타-온톨로지 5대 클래스:
  - `ComputeLivenessFailure`: VM 중지, AKS 노드 다운, 헬스 프로브 실패, 네트워크 차단
  - `CapacityExhaustionFailure`: 디스크 고갈, OOM/메모리 압박, 커넥션 풀 고갈, SKU 축소
  - `CredentialOrCertExpiryFailure`: TLS 인증서 만료, KeyVault 시크릿/토큰 만료, 관리 ID 권한 만료
  - `ObservabilityBlindspot`: Diagnostic Settings 제거, Alert Rule 누락, 텔레메트리 지연/끊김
  - `ControlPlaneDriftFailure`: NSG/방화벽 설정 변경, RBAC 과권한 변경, 롤아웃 정체/재시작 루프
- 변경 적용 전 `do(change_concept)` 그래프 수술을 수행하며, 각 간선의 억제 가드(`unless_inhibitors`)는 `Allow`, `Inhibit`, `Unknown` 3값으로 평가한다. `Unknown` 가드는 무효화하지 않고 `uncertain_edges`로 분리 보고하여 운영자가 과신하지 않게 한다.

### 4.4 2계층 인시던트 RCA & Azure 전역 수평 예방 갭 추론
- **Layer 1 (물리/변경 원인):** 지금 이어지고 있는 가장 큰 증상 하나를 고르고, 같은 리소스에서 `temporal_granger_supported`인 후보만 원인으로 채택한다. 그런 후보가 없으면 추측하지 않고 `abstain_insufficient_causal_evidence`로 정직하게 기권한다.
- **Layer 2 (관측 사각지대 RCA):** `MTTD = t_detect - t_fail`이 SLA 예산을 초과하거나 해당 `AzureFailureClass`의 필수 예방 가드가 꺼져 있는 것이 **확인되면** `blindspot_detected = true`와 누락 가드 명세를 산출한다. 가드 설정을 읽지 못한 경우는 누락이 아니라 `preventive_guard_not_measured`이다.
- **원인과 증상의 방향:** 모든 시계열은 스트레스를 나타내므로, 후보가 오를 때 증상이 줄어들면 원인으로 채택하지 않는다(`effect_falls_when_cause_rises`).
- **가드는 자기 설정으로만 증명한다:** 용량 가드는 자동 확장, 상태 프로브 가드는 프로브나 상태 확인 경로, 관측 가드는 진단 설정으로 확인한다. 저장소 자동 증가, 영역 중복, 제거 보호, 백업 보존 기간은 다른 가드의 근거가 아니다. 인증서 만료 알림과 정책 변경 게이트는 리소스 설정으로 알 수 없으므로 항상 미확인이다.
- **알림과 예측 티켓을 만들지 않는다:** 결과는 통계적 단서이므로 화면에만 표시한다. 증상이 끝나면 저장된 분석도 지운다.
- **전역 수평 예방 갭 추론:** 장애 또는 고위험 변경이 감지된 상위 클래스(`is_a`)를 공유하는 전체 Azure 리소스 인벤토리를 순회해, 동일 필수 가드가 꺼져 있는 것이 확인된 미발생 리소스를 선제 위험 목록으로 추출한다. 가드를 읽지 못한 리소스는 갭이 아니다.

---

## 5. 필수 회귀 검증 기준 (불변식 시나리오)

구현된 도메인 커널은 다음 불변식 테스트를 전부 통과해야 한다.

1. 순방향 지연 인과 (`X_{t-1} -> Y_t`) 정탐
2. 역인과 (`Y -> X`가 진짜일 때 `X -> Y` 기각)
3. 공통 교란변수(`Z -> X, Z -> Y`) 다변량 편상관 차단
4. 매개변수(`X -> M -> Y`) 과통제 방지 및 역할 분류
5. 충돌변수(`X -> C <- Y`) 역할 분류 및 편향 차단
6. Pearl 백도어 `Z -> X -> Y` 도구변수 비오판
7. 비정상 단위근 공통 추세(Spurious Trend) 1차 차분 차단
8. 극단 단발 이상치 순위 변환 방어
9. 상수/분산 0 시계열 정직 기권
10. 미래 표본(`valid_at > as_of`) 엄격 차단
11. 비선형(`Y_t = X_{t-1}^2`) 지연 인과 탐지
12. `do(Azure Change)` + 3값 `unless` (`Allow`/`Inhibit`/`Unknown`) 분리 판정
13. 2계층 RCA 물리 원인 + 관측 사각지대 동시 판정
14. 근거 부족 인시던트 2계층 RCA 정직 기권
15. 동일 상위 클래스(`is_a`) Azure 리소스 전역 수평 예방 갭 추론
16. 오염 식별자(URL/파일경로/로그라인/제어문자) 거부
17. 자연실험·복구 반전 증거 등급 전환(`TemporalGrangerSupported -> QuasiExperimental -> InterventionalVerified`) 및 동일 출처 에코챔버 중복 제거
18. 역순 도착(Late-Arriving) 과거 이벤트로부터 최신 `valid_at` 헤드 보호(`BitemporalEntityChain`)
19. 관계없는 시계열의 오탐 상한(쌍 단위, 40쌍 묶음 단위)과 측정 공백 처리
