---
title: 시계열 동역학 온톨로지 및 Hot/Warm/Cold 계층화 스토리지
translation_of: temporal-dynamical-ontology-and-tiered-storage.md
translation_source_sha: 354194e9f1024a83ceaaed011850d888bca111ff
translation_revised: 2026-12-27
---
# 시계열 동역학 온톨로지 및 Hot/Warm/Cold 계층화 스토리지

이 문서는 LLM의 환각 없이 시계열 데이터에 근거한 규칙 기반 인과 추론과 예측을 수행하기 위한 FDAI의 **2-Plane 통합 온톨로지 아키텍처**와, 장기 운영 시 데이터가 무한히 증가하지 않도록 보장하는 **Hot / Warm / Cold 계층화 스토리지 수명주기**를 정의합니다.

> **권한 경계:** Plane A와 Plane B 모두 실행 권한이나 승인 권한을 부여하지 않습니다. 규칙 기반 추론·예측·시뮬레이션·환각 루브릭 필터는 모두 근거에 연결된 판정(`execution_authority = false`)만 생성하며, 실제 변경 실행은 위험 게이트와 Thor를 통해서만 수행됩니다.

## 1. 2-Plane 통합 온톨로지 아키텍처

| 계층 | 책임 | 권위 구현 표면 |
|------|------|----------------|
| **Plane A — 거버넌스·식별 온톨로지** | 무엇이 존재하고 누가 어떤 RBAC `access_scope`·`purpose_binding`·안전 계약으로 조회/변경할 수 있는지 선언합니다(ObjectType 95종, LinkType 145종, Interface 7종, Function 6종, ActionType 58종). | `rule-catalog/vocabulary/`, `ontology_catalog.rs`, `ontology_object_type`, `ontology_link_type`, `ontology_release` |
| **Plane B — 시계열·동역학 인과 온톨로지** | 시계열 데이터와 바이템포럴 토폴로지 위에서 인과 추론, 비선형 포화, 시간 펼침 피드백, 반사실 시뮬레이션, Conformal 불확실성 구간, 무환각 가드를 실행합니다. | `time-series-specs.yaml`, `causal_ontology.rs`, `temporal_causal.rs`, `anti_hallucination.rs`, `assurance_twin_core.rs`, `ontology_storage_tier.rs`, `0002` + `0004` SQL 테이블 |

## 2. 1급 동역학 의미론

- **`TimeSeriesSpec`** (`contracts/ontology/time-series-spec.json`, `rule-catalog/vocabulary/time-series-specs.yaml`): 메트릭 개념 슬러그, 수집 주기(초), 집계 방식(`gauge`/`counter`/`histogram`/`quantile`), 정규 단위, 보간 금지(`allow_interpolation = false`), 지연 도착 워터마크, Hot/Warm/Cold 보존 기간을 1급 메타모델로 선언합니다.
- **`LinkType` 동역학 확장** (`contracts/ontology/link-type.json`): `causal_polarity`(`excitatory`/`inhibitory`/`homeostatic`), `mechanism_kind`(`linear`/`piecewise_saturation`/`queueing_kingman`/`threshold_breaker`), `propagation_lag_seconds`, `unless_guard_predicates` 선택 필드를 추가합니다.
- **준실험 등급 전환 브리지**: 카나리 배포·리전 격리·카오스 프로브·이중차분(DiD)/단절 시계열(ITS) 검증을 통과하면 Rung 1.5(`temporal_granger_supported`)를 `quasi_experimental` 또는 `interventional_verified`로 전환합니다.
- **비선형 포화 및 시간 펼침(Time-Unrolled) 피드백 솔버**: 재시도 폭풍·커넥션 풀 고갈 같은 순환 피드백 장애를 정적 사이클 오류로 중단하는 대신 유한 시간 펼침(`steps <= 32`, `0 < damping < 1`)과 비선형 포화/큐잉/임계치 함수로 예측합니다.
- **온라인 적응 학습 및 Conformal 불확실성 구간**: 64건 영구 동결을 제거하고 망각인자 RLS(`lambda in [0.85, 0.999]`, 롤링 잔차 `N <= 1000`)와 분위수 기반 Conformal 예측 구간(`90%`/`95%`)을 산출합니다.
- **인식론적 7범주 분리 & 에코챔버 차단**: 관측 사실·추론·TTL 만료 기본 가정을 분리하고 원천 계보 해시 중복 제거로 단일 스냅샷 파생 알림의 표본 부풀리기를 차단합니다.
- **빼기 전용 무환각 가드**: `anti_hallucination.rs`가 `min(aggregate_confidence, rubric_min_score)`, 동일 퍼블리셔 자기채점 금지, `as_of` 시간 스큐 차단, `verified_empty` vs `incomplete_unverified` 구분을 강제합니다.

## 3. Hot / Warm / Cold 계층화 스토리지 및 무한 성장 방지

모든 시계열 및 과거 토폴로지 데이터는 `pg_advisory_xact_lock`으로 직렬화된 3단계 계층 수명주기를 따릅니다.

| 계층 | 테이블 | 해상도 및 용도 | 기본 보존 기간 | 상한 및 압축 정책 |
|------|--------|----------------|----------------|-------------------|
| **Hot** | `azure_telemetry_series`, `ontology_topology_bitemporal`(활성 엣지) | 실시간 RCA·Granger 시차 탐색·변경 위험 예측을 위한 원시 고해상도 샘플 및 활성 토폴로지 | `7일`(시계열), `30일`(닫힌 토폴로지 엣지) | 스코프당 `max_hot_rows_per_scope = 250,000` 하드 상한; 초과 시 오래된 행부터 Warm으로 롤업 후 삭제. 한 시점은 한 번만 저장하고, 같은 시점을 다시 읽으면 값을 바꿈 |
| **Warm** | `azure_telemetry_rollup_hourly` | 시간별 통계 롤업(`sample_count`, `min`, `max`, `avg`, `p95`, `sum_sq`, 약 60×~360× 압축)으로 중기 기준선 및 DiD/ITS 검증 지원 | `90일` | `build_tiered_telemetry_window_sql`이 최근 구간은 Hot, 과거 구간은 Warm에서 동일 `as_of` 컷오프로 무결절 조회 |
| **Cold** | `ontology_cold_archive_manifest` | 장기 추세 검증 및 감사 재현을 위한 콘텐츠 주소 지정 요약 매니페스트(`payload_sha256`, 행 수, JSONB 통계 요약) | `365일` | `legal_hold = FALSE AND retention_until < NOW()` 만료 행 자동 파기 |

컴팩션은 `fdai-core-control-plane --compact-ontology-storage`, `POST /ontology/storage/compact`(`Approver`/`Owner`), 또는 백그라운드 타이머로 원자적으로 실행되며 `GET /ontology/storage/tiers`(`Reader+`)로 실시간 계층 현황을 조회합니다.
