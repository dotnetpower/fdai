---
translation_of: continuous-operational-instance-graph.md
translation_source_sha: 4c3b95a47cb3f23c3e11daed141b6fe435f60ad2
translation_revised: 2026-11-03
---
# 지속형 운영 인스턴스 그래프

이 문서는 FDAI가 클라우드의 모습을 최신으로 유지하는 방법을 다룹니다. 어떤 리소스가 있는지, 서로 어떻게 연결되는지,
그 지식이 얼마나 오래되었는지를 다룹니다.

> **현재 상태(2026-12-27 확인):** Rust 버전은 PostgreSQL에 현재 그래프 하나를 두고 그 자리에서 고칩니다. 준비하고
> 봉인한 뒤 한 번에 바꾸는 세대, 보관소, 질문마다 하는 두 번째 실시간 읽기는 없습니다. 그 큰 설계는 Python 버전의
> 것이며 [Rust 기준으로 고치기 전 버전](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/architecture/continuous-operational-instance-graph-ko.md)에 있습니다.

## 설계 개요

Core의 관찰기는 긴 검사 사이에 쉬지 않고 Azure를 읽습니다. 빠른 리소스 목록, 관계를 포함한 깊은 읽기, 그 사이의
변경을 읽습니다. 인벤토리를 쓰는 것은 관찰기뿐입니다. Console과 에이전트는 저장된 그래프를 읽고 Azure에 묻지
않습니다.

## 변경할 수 없는 불변식

- **관찰한 사실만:** 질문, 모델의 답, 변경 성공은 리소스를 만들지 않습니다. 관찰만 만듭니다.
- **쓰는 쪽은 하나:** 관찰기가 인벤토리를 씁니다. Core가 여러 개여도 한 번에 한 주기만 실행됩니다.
- **실수로 없어지지 않음:** 불완전한 읽기는 리소스를 지우지 않습니다.
  [실패 및 최신성 정책](azure-inventory-network-paths-ko.md#실패-및-최신성-정책)을 참고하세요.
- **읽기는 변경이 아님:** 관찰기는 읽기만 합니다. 변경은 승인과 격리된 Executor를 거칩니다.
- **시각이 보임:** 저장된 리소스에는 관찰한 시각이 있습니다. 그래프가 너무 오래되었으면 Thor가 기다립니다.

## 지속형 수집 계약

### 원본 전략

| 원본 | 주는 것 |
|------|---------|
| Azure Resource Manager 목록 | 기본 30초마다 하는 빠른 확인. 관계는 대부분 없습니다. |
| Azure Resource Graph | 구독, 리소스 그룹, 리소스, 역할 할당, 관계의 근거가 되는 설정 |
| Resource Graph의 리소스 변경 | 생성, 변경, 삭제된 것과 그 시각 |
| 활동 로그, Log Analytics, 메트릭 | 이벤트와 측정값(`azure_log_observer.rs`, `telemetry_series_collector.rs`) |
| AKS 클러스터 안의 관찰기 | Core가 닿지 못하는 클러스터의 Kubernetes 객체 |
| Azure Resource Manager 추가 읽기 | 진단 설정, 시크릿의 나이, Front Door의 원본처럼 Resource Graph에 없는 설정 |

리소스의 속성이 다른 리소스를 가리키고, 카탈로그의 검토된 매핑이 그 속성을 알 때만 관계를 저장합니다
(`mapped_links.rs`). 그래서 연결이 없다고 해서 두 리소스가 이어져 있지 않다는 증거는 아닙니다.

### 비공개 네트워크 변경 가속

Core가 직접 변경을 물어보므로 공개 주소가 필요 없습니다. 변경마다 `Change` 기록이 되고 Huginn에게 가며, Huginn이
다른 에이전트에게 전합니다. Resource Graph는 몇 분 늦게 답하므로 변경이 바로 보이지는 않습니다.

### 저장 처리 한도

Core는 리소스마다 저장된 것과 비교해 다른 것만 씁니다. 리소스에 더 이상 보이지 않는 연결도 같은 비교로 없앱니다.
Resource Graph 쿼리는 기본으로 1,000행짜리 128페이지에서 멈추며(`FDAI_ARG_MAX_PAGES`), 그때의 읽기는 불완전한
것으로 봅니다.

### 준비와 게시를 분리하는 후속 계약

**구현되지 않았습니다.** 활성 그래프 옆에 완전한 새 그래프를 준비해 한 번에 바꾸는 설계였습니다. Rust에서는 한
주기의 변경을 데이터베이스 트랜잭션 하나로 쓰므로, 읽는 쪽은 주기 전이나 후의 상태를 봅니다.

### 부하 인식 일정 관리

관찰기는 운영자가 정할 수 있는 고정 간격을 쓰며 가장 짧은 값과 긴 값에 한도가 있습니다. Azure가 요청이 너무 많다고
답하면 Azure가 알려준 시간만큼 기다립니다. 부하와 비용을 함께 따지는 일정 관리는 구현되지 않았습니다.

### 수렴과 삭제

완전한 읽기에 더 이상 없는 리소스는 없앱니다. 실수를 막는 장치가 두 가지 있습니다.

- 갑자기 크게 줄면 권한을 다시 확인할 때까지 아무것도 지우지 않습니다(`tombstone_guard.rs`).
- 삭제를 기억하므로 늦게 온 Resource Graph의 답이 리소스를 되살리지 않습니다(`deletions.rs`).

## 보존, rollup, archive

### 저장 계층

다음 기본 한도는 측정값과 끝난 연결에 적용됩니다(`telemetry_series_collector.rs`).

| 계층 | 내용 | 보관 기간 |
|------|------|-----------|
| Hot | 모든 측정값 | 7일 |
| Warm | 시간마다 한 행 | 90일 |
| Cold | 더 오래된 요약 | 365일 |

끝난 연결은 Hot 계층에 30일 동안 남습니다.

### 범위가 제한된 관측 이력

`inventory_observation_journal`에는 새 리소스, 바뀐 리소스, 활동 로그 이벤트마다 한 행이 생깁니다. Console이 실시간
화면에 씁니다. 오래된 행을 없애는 Rust 코드는 없습니다.

### 스냅샷 멤버십과 저널 기록량 제한

**구현되지 않았습니다.** 그래프 전체의 스냅샷을 저장하지 않으므로 과거 어느 날의 모습을 보여줄 수 없습니다. 연결에만
이력이 있습니다(`ontology_topology_bitemporal`).

### 보존 정책과 partition 수명 주기

**구현되지 않았습니다.** 테이블에 시간별 파티션이 없고 보존 규칙을 모은 곳도 없습니다.

### 용량과 실패 동작

측정값 압축만 증가를 제한합니다. Core는 PostgreSQL이 얼마나 찼는지 재지 않습니다.

### 운영 완료 gate

**구현되지 않았습니다.** 다시 계산해도 같은 그래프가 나오고 증가량이 한도 안에 있음을 보여주려는 것이었습니다.

### Rollup 규칙

Warm 행은 한 시간, 한 리소스, 한 측정값의 개수와 합계를 가집니다. 빠진 시간은 빠진 채로 두고 0으로 바꾸지 않습니다.

### Archive와 purge

보관소는 없습니다. 압축은 요약을 쓰는 같은 단계에서 자세한 행을 지웁니다.

## 그래프 우선 조회와 실시간 보강

언제나 그래프를 먼저 씁니다. 빠지거나 오래된 것이 있으면 답이 그 사실을 알립니다. 다섯 가지 결과(`use_graph`,
`refresh_then_query` 등)를 나누는 설계는 구현되지 않았습니다.

### 같은 타입의 대기 중인 변경(구현, 로컬 선택 활성화)

**Rust에는 구현되지 않았습니다.** Python 버전은 질문에 답하면서 바뀐 리소스 몇 개의 현재 상태를 읽을 수 있었습니다.

#### skew 범위 안의 재실체화(수정안)

**Rust에는 구현되지 않았습니다.** 같은 기능의 일부였습니다.

#### 구현된 경계

Rust에는 없습니다. `FDAI_SEMANTIC_PENDING_STATE_LIVE_READ` 설정은 효과가 없습니다.

## 원본부터 저장소까지 구현 감사

Python 버전의 기록은
[지속형 운영 인스턴스 그래프 근거](continuous-operational-instance-graph-evidence-ko.md)에 있습니다.

## 관련 문서

| 알아볼 내용 | 읽을 문서 |
|-------------|-----------|
| 구현 상태 및 남은 작업 | [구현 원장](../../roadmap-implementation/architecture/continuous-operational-instance-graph.md) |
| 온톨로지 권한과 상태 lane | [FDAI 운영 온톨로지](operating-ontology-ko.md) |
| 런타임 topology와 서비스 경계 | [프로젝트 구조](project-structure-ko.md) |
| Semantic query planning | [온톨로지 쿼리 범위 구현 계획](../interfaces/ontology-query-coverage-implementation-plan-ko.md) |
| 지속형 semantic 검증 | [지속형 의미 보증](../interfaces/continuous-semantic-assurance-ko.md) |
| 관측 및 감지 전달 | [관찰 가능성 및 감지](../rules-and-detection/observability-and-detection-ko.md) |
