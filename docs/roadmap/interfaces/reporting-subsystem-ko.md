---
title: 리포팅 서브시스템
translation_of: reporting-subsystem.md
translation_source_sha: 763e751ee56ff664872a8f8e64d38177902ebce6
translation_revised: 2026-12-25
---
# 리포팅 서브시스템

포크가 FE 계약을 바꾸지 않고도 "어떤 형태의 리포트든" - 시계열
개요, 상위 N개 테이블, 비용 요약, SLO 소진 보드, 시그널 피드
롤업, 보안 사후 분석, 나중에 나올 FE 실험까지 - 만들 수 있게
해주는 선언적·확장 가능한 시각화 파이프라인입니다. 모든 것은 세
개의 레지스트리(보고 / 데이터 원본 / 위젯 / format)와 YAML 카탈로그
뒤에 있으며, 새 리포트 추가는 YAML 파일 하나, 새 데이터 소스
추가는 프로토콜 구현 하나로 끝납니다. 새 시각화 형태는 순수 백엔드 빌더와 검토된 SPA
렌더러가 모두 필요합니다.

워커 소유 문서 의도 envelope와 Core 비공개 그래프는 보고 데이터 원본이 아닙니다.
마이그레이션 소유권과 시작 구성 연결은 보고서, 위젯, 렌더러 또는 쓰기 route를 추가하지
않습니다.

Core가 수락한 비공개 설치 사용권 토큰과 수락 감사 기록은 보고 데이터 원본이 아닙니다.
[사용권 전달](../deployment/hub-managed-lifecycle-entitlement-ko.md)은 보고 경로나 두 테이블에
대한 Operator 접근 권한을 추가하지 않으며, 기존 사용권 알림이 표시 경계를 유지합니다.
수락 증적은 운영 결과가 아닙니다.

계약상 읽기 전용입니다. 모든 라우트는 `GET`이며, 어떤 위젯도
아무것도 실행하지 않습니다. 이 서브시스템은 실행자 신원을 절대로
보유하지 않는 콘솔의 pull 절반입니다
([app-shape.instructions.md § 계층 Boundaries](../../../.github/instructions/app-shape.instructions.md#layer-boundaries-security)).

업계 참고 자료 조사는
[docs/internals/datadog-visualization-surface.md](../../internals/datadog-visualization-surface.md)를
보완하며, 여기서 실제로 shipping되는 카탈로그는 제품 관련성을
가진 유한 부분집합입니다.

서비스 테이블 소유권은 Operator 소유의 `operator_workflow_authoring_audit` 원장도 선언합니다. 이 원장은 Workflow 초안과 바인딩 커밋을 기록하며 보고서 원천이 아니고 보고 변환을 추가하지 않습니다.

Core 소유의 `document_intent_projection`, `document_intent_transition`,
`document_intent_resource`도 비공개 의도와 계보 저장소이며, 등록된 보고서 데이터 원본이나
운영 결과가 아닙니다. [의도 SDK](../rules-and-detection/document-declared-intent-projection-ko.md)는
보고서, 위젯, 형식, 라우트를 추가하지 않습니다. 향후 보고서에서 사용하려면 현재 원본 접근
검사와 근거 적격성 확인을 포함한 명시적 데이터 원본 연결이 필요하며, 테이블 소유권만으로
이를 충족하지 않습니다.

API 소유 참조 콘텐츠 정책, 요청, 정책 감사 테이블은 보고서 원천이 아닙니다.
Var, Saga, Muninn의 권한 확인 및 색인 경로는 보고서 라우트나 변경 권한을 추가하지 않습니다.
보고서는 정책을 승인하거나 참조 세대를 적용할 수 없습니다.

삽입 전용 Operator 의미 인증 영수증 테이블도 보고서 원천이 아닙니다. Operator 라우트 조립은 `FDAI_SEMANTIC_AUTHENTICATION_RECEIPT_REF_ENABLED`가 켜진 경우에만 의미 outbox를 영수증 보존으로 감싸며, 이 테이블은 보고 변환, 위젯, 라우트를 추가하지 않습니다.

삽입 전용 Operator `conversation_dialogue_snapshot` 테이블은 파생된 대화 맥락이므로 보고서 원천이 아니며, 보고 변환, 위젯, 라우트를 추가하지 않습니다. 선택형 1.12.0 요청 필드와 선택형 T1 proposer도 마찬가지입니다.
Outcome Assurance 읽기 패널도 리포팅 서브시스템 밖에 있습니다. 이 패널은 분석 경로에서 렌더링하는
인증된 `/kpi/outcome-assurance` 변환 결과이며, 보고 데이터 원본, 위젯, format 또는 카탈로그
항목이 아닙니다.

## 왜 존재하는가

콘솔 pull 표면은 항상 일회성 `ReadPanel` 핸들러들(KPI 대시보드,
감사 로그, HIL 큐, [operator-console.md](operator-console.md))만
제공해왔습니다. 포크가 원하는 새 "보드"(비용, 표류, DR-drill
이력)가 생길 때마다 새 Python 핸들러, 손으로 짠 새 JSON, 새 FE
렌더러가 필요했습니다. 이는 확장되지 않습니다.

리포팅 서브시스템은 "새 리포트"를 선언적 YAML + (필요할 때만)
새 데이터소스로 바꿉니다. FE는 위젯 `type`을 키로 하는 범용
렌더러입니다 - 새 데이터소스를 wire하고 YAML을 드롭한 포크는
곧바로 라이브 보드를 얻고, **FE는 바뀌지 않습니다**.

## 아키텍처

![아키텍처. 주요 단계는 rule-catalog/reports/*.yaml, ReportCatalog, ReportEngine, WidgetRegistry, DataSourceRegistry, RenderedReport, FormatRegistry, GET /reports/id/render, Console SPA입니다.](../../diagrams/generated/fdai-roadmap-interfaces-reporting-subsystem-01.ko.svg)

네 개의 레지스트리, 하나의 엔진:

- `ReportCatalog` - `id -> ReportSpec`, YAML에서 로드.
- `DataSourceRegistry` - `name -> ReportDataSource` (비동기, 읽기 전용,
  I/O-bound).
- `WidgetRegistry` - `type -> WidgetBuilder` (sync, CPU-only, pure).
- `FormatRegistry` - `name -> FormatEncoder` (JSON / Markdown / CSV /
  ...).

엔진은 `ReportSpec`을 선언 순서대로 순회하고, 각 위젯의
`QuerySpec`을 명명된 데이터 원본에 넘기고, 반환된 `DataSet`을
매칭되는 빌더에 통과시킵니다. **위젯별 오류 격리**: 하나의 broken
출처나 문제 있는 빌더는 그 위젯을 `error` 설정 + 빈 `data`로
렌더하며, 다른 모든 위젯은 정상 렌더됩니다.

코드 지도 ([project-structure.md](../architecture/project-structure.md) 참조):

- `crates/core/fdai-domain-core/src/reporting/` - 엔진 전체 (framework-neutral).
- `crates/core/fdai-domain-core/src/reporting/composition.py` - 포크 조립
  루트용 `default_reporting_engine` factory.
- `services_rs/operator-service/src/` - 여덟 개의 `GET` 라우트.
- `rule-catalog/reports/` - YAML 카탈로그 + JSON 스키마.

### Console SPA 구현 상태

Console SPA는 이제 `/reports`의 **이력 > 리포트**와
`/reports/<report-id>` 정본 상세 경로를 제공합니다. 카탈로그와
런타임 레지스트리를 읽고, 선언된 변수를 제한된 컨트롤로 렌더링하며,
`GET /reports/<id>/render` 요청만 전송합니다. 공유 위젯 렌더러는
[`widget-capabilities.json`](../../../rule-catalog/reports/widget-capabilities.json)을
통해 업스트림 38개 타입을 모두 accounting합니다. 37개는 검토된 의미 HTML,
SVG 또는 CSS 기본 요소로 렌더링하고, `iframe`은 생성된 작업 흐름 표면에서
의도적으로 차단합니다. 기능 카탈로그는 SPA가 사용하며 테스트에서 백엔드
레지스트리와 exact-match하므로 새 업스트림 빌더가 사용 불가 작업 흐름 UI로 조용히
퇴화할 수 없습니다.

이 지원 타입으로 작성된 리포트는 FE 코드 변경 없이 표시됩니다. 새로 만든
visualization 타입에는 검토된 SPA 렌더러가 여전히 필요합니다. 레지스트리 경로는
실행 가능한 UI 코드 전달 경로가 아니라 기능 진단입니다. 렌더러가
제공되기 전 SPA는 raw JSON을 노출하거나 표시를 추정하지 않고 명시적
사용 불가 상태를 보여줍니다.

### 측정된 카오스 결과 원본

Chaos Enforce Results 리포트는 완료된 장애 주입 결과를 측정된 읽기 전용 근거로
제공합니다. 시나리오 실행기는 정확한 필드, 형식, 타임스탬프, 크기 및 중복 키
검증을 통과한 범위가 제한된 리포트만 가져옵니다. Core는 각 결과를
`report_signal`로 보존합니다. 이 가져오기는 Incident, 감사 항목, 추적, 승격 결정
또는 자동 해결 주장을 만들지 않습니다. 통제된 카탈로그 실행기와 탐지 지연 드라이버는 `GovernedChaosExecutionAdapter`가
측정된 실험을 반환한 뒤에만 이 레코드를 만듭니다. 거부되었거나 재생되었거나
시간이 기록되지 않은 실행은 합성 지연 시간 근거를 만들지 않습니다.

독립 Operator Service는 `operator_chaos_report_signal` 보안 장벽 보기를 통해 이
레코드를 읽습니다. 서비스 역할은 Core의 `report_signal` 테이블이 아니라 보기에
대한 `SELECT` 권한만 받습니다. 리포트 카탈로그는 이 판독기가 연결된 경우에만
원본을 표시하며, 명시적인 `synthetic: false` 출처와 변경 권한이 없는 1일, 7일
또는 30일 구간을 렌더링합니다. Live, Incident, Audit 및 Trace 화면은 이 관측 근거를
복사하지 않고 각 화면의 권위 있는 계약을 유지합니다.

이 권한 방식은 테이블마다 기록 소유자 하나를 지정하는 공용 소유권 manifest에
기록합니다. 이 하위 시스템이 기록하지도 투영하지도 않는 테이블, 예를 들어 Core가
소유한 `licensing_trial` 단일 행도 거기에 나타나지만 리포트 원본이 되지는 않습니다.
manifest는 소유권을 정의할 뿐 리포트 노출을 정의하지 않습니다.

## 위젯 카탈로그

기본으로 제공되는 9개 계열의 빌더 36개와 engine-special `group`, `tabs`
컨테이너를 합쳐 38개 타입을 제공합니다. 각 빌더는 FE가 `type`을 키로
렌더링하는 Datadog-inspired `data` 페이로드를 방출합니다.

| 계열 | `type` | 페이로드 highlights |
|--------|--------|--------------------|
| graphs | `timeseries` | `series: [{label, labels, points: [[epoch_seconds, value]]}]` |
|        | `bar_chart` | `bars: [{label, value}]` |
|        | `pie_chart` | `slices: [{label, value, percent}], total` |
|        | `query_value` | `value, unit?, precision?` |
|        | `change` | `current, previous, delta_absolute, delta_ratio` |
|        | `distribution` | `buckets: [{le, count}]` |
|        | `heatmap` | `timeseries`와 동일 형태 (FE가 밴드로 그림) |
|        | `scatter_plot` | `points: [{x, y, group?}]` |
|        | `sparkline` | `series: [{label, values, min, max, last}]` |
|        | `gauge` | `value, min, max, ratio, unit?` |
|        | `progress_bar` | `current, target, ratio, unit?` |
| lists  | `table` | `columns, rows, total_rows` |
|        | `top_list` | `columns, rows, ranked_by, order, total_rows` |
|        | `list_stream` | `items, total_rows` newest-first |
|        | `event_stream` | 심각도 태그 포함 `items + counts_by_severity` |
| flows  | `funnel` | `stages: [{label, value, conversion_ratio}]` |
|        | `sankey` | `nodes, links: [{source, target, value}]` |
|        | `treemap` | `tiles: [{label, value, group?}]` sorted desc |
|        | `retention` | 코호트 grid `{periods, rows: [{cohort, values}]}` |
| reliability | `slo_summary` | `objective, attainment, target, error_budget, ...` |
|             | `alert_status` | `active, counts_by_severity, total` |
|             | `check_status` | `checks, summary: {ok, warn, fail, unknown}` |
|             | `service_summary` | `service, red: {rps, err, p50, p99}, health` |
|             | `flame_graph` | `roots: [{name, value, children}]` |
| 아키텍처 | `hostmap` | `tiles: [{host, value, group?}]` |
|              | `topology_map` | `nodes, edges: [{source, target, value?}]` |
|              | `geomap` | `points, areas` (mixed projections) |
| 비용   | `cost_summary` | `currency, total, rows: [{group, amount}]` |
|        | `budget_summary` | `budget, actual, variance, utilization` |
| 작업 흐름 | `process_steps` | 순서가 있는 `steps`, completed/합계, 진행 상황 ratio, 잘림 근거 |
|          | `comparison` | 필드별 `before`, `after`, `changed`, changed/합계 개수 |
| annotations | `free_text` | `body` (markdown) |
|             | `note` | `body, severity (info|warning|critical|ok)` |
|             | `image` | `src, alt, caption?`; non-https / non-raster 거부 |
|             | `iframe` | `src, height?, sandbox?`; https-only |
| composite | `group` | 재귀 children; 엔진 특별 처리 |
|           | `tabs` | 재귀 children; 엔진 특별 처리 |
|           | `split_graph` | `panels` (데이터셋.series에서 동시 확산) |

범용 렌더러는 specialized SDK가 불필요한 런타임 코드를 추가하는 경우 범위가 제한된
대체 경로를 사용합니다. `geomap`은 원격 지도 스크립트 없이 coordinate 및 지역 표를
렌더링하고, Sankey는 감사 가능한 weighted 간선 목록을 표시하며, flame 그래프는 깊이와
프레임 개수를 제한합니다. Raster `image` 출처는 브라우저에서 다시 검증하고 SVG,
자격 증명이 포함된 URL 및 non-HTTPS 체계를 거부합니다. `iframe`은 non-workflow
소비자를 위한 백엔드 빌더로 남지만 생성된 WorkflowApp 표면에서는 렌더링하지
않습니다.

포크는 `WidgetBuilder`를 구현하고 조립 시점에
`WidgetRegistry.register`를 호출해 새 백엔드 타입을 추가합니다.
`GET /reports/registry`를 통해 SPA는 해당 타입의 로컬 렌더러 지원 여부를
보고할 수 있습니다. 이미 지원되는 타입으로 만든 리포트는 FE 변경이 필요
없으며, 새 visualization 형태에는 SPA가 표시하기 전 작은 렌더러가 필요합니다.

## 데이터소스 카탈로그

제공되는 데이터 원본 어댑터는 기존 경계 또는 명시적인 로컬 출처를 감쌉니다. 기본 조립은
`audit`, `report_feed`, `security_assessment`, `metric`, `log_query`, `ontology`를 등록하고 프로바이더가
없으면 같은 이름의 `noop` 연결을 사용합니다. `static`, `callable`, `filesystem_manifest`는
테스트 또는 명시적 포크 등록에 사용할 수 있습니다.

각각 기존 경계를 감싸므로 리포팅
서브시스템은 새 I/O 기본 요소를 도입하지 않습니다:

| 이름 | Wraps | 샘플 projections |
|------|-------|--------------------|
| `audit` | duck-typed `AuditReader` (`ConsoleReadModel` 매치) | `rows`, `count_by_action_kind`, `count_by_mode`, `count_by_actor`, `count_by_correlation`, `series_hourly`, `series_daily`, `count_total` |
| `report_feed` | `core.report_feed.ReportFeed` | `rows`, `count_by_severity`, `count_by_category`, `count_by_kind`, `count_by_resource`, `latest_per_resource`, `count_total` |
| `security_assessment` | security category `ReportFeed` 신호 -> 결정론적 `SecurityAssessment` | `summary_value`, 심각도/category/리소스 개수, 컨트롤 상태/행, 권고, CVE, 출처, 긍정 컨트롤, 공백, 리소스, compliance, 근거 |
| `metric` | `shared.providers.metric.MetricProvider` | `series` (with `group_by`), `scalar_sum`, `percentiles` |
| `log_query` | `shared.providers.log_query.LogQueryProvider` | `rows`, `count_by_severity`, `pattern_group`, `series_hourly`, `count_total` |
| `ontology` | `OntologyInstanceStore` + `ProcessRuntimeStore` | 온톨로지 객체/링크/프로세스 변환 결과 |
| `static` / `noop` | 인메모리 | 고정 / 빈 결과; 테스트 시드 |
| `callable` | 임의의 sync/비동기 `(spec, since, until, variables) -> DataSet` 함수 | 콜러블이 선언 |
| `filesystem_manifest` | 파일시스템 `Path` | `rows`, `count_total`; `..` 탐색 거부 |

모든 데이터 원본은 **읽기 전용, 비동기**입니다. `core/`는
`delivery/`를 가져오기하지 않으며, `audit` 어댑터는 좁은 duck-typed
프로토콜을 받아 wire-up을 한 방향으로 유지합니다.

`ontology` 데이터 원본은 위젯에 전달하기 전에 모든 ObjectType 속성을 선언된
`access_scope`와 `purpose_binding`으로 변환 결과해야 합니다. 조립 루트가 신뢰된
ObjectType 레지스트리와 변환 결과 요청을 제공하며, 기본값은 용도가 없는 `reader`이므로
호출자 맥락 누락은 실패 시 차단입니다. 보고 YAML, 조회 매개변수, 보고 variable은 이 역할을
높이거나 용도를 추가할 수 없습니다. 민감정보가 제거된 값은 공유 자리 표시자와 범위가 제한된
`__redactions__` 메타데이터를 사용하며, 키 속성 자체가 민감정보가 제거된되면 raw 객체 키를 토폴로지
간선으로 내보내지 않습니다.

포크는 `ReportDataSource`를 구현하고
`DataSourceRegistry.register`를 호출해 새 출처(비용 관리,
클러스터 인벤토리, 커스텀 Postgres 화면 등)를 추가합니다.

### Security 평가 리포트

`rule-catalog/reports/security-assessment.yaml`은
`/reports/security-assessment`에서 읽기 전용 심층 평가를 제공합니다.
데이터 원본은 `SignalKind.SECURITY_ASSESSMENT` 기록을 정규화된 컨트롤 관측으로
변환하고 다른 security category 신호는 발견 사항으로 변환합니다. 한 렌더링 구간의
평가를 데이터 원본 내부에서 캐시하므로 20개 이상의 위젯이 underlying 피드를
위젯마다 반복 조회하지 않고 한 번만 조회합니다. 캐시에는 5초 TTL이 있어 동일 보고
구간이 stale 데이터를 무기한 유지하지 않습니다. 보고 구간 안에서는 각
`(control_id, resource_ref)` 쌍의 최신 관측만 현재 자세에 반영합니다. 이전
관측은 이력을 위해 영속 피드에 남지만 현재 평가에 중복 집계되지 않습니다.

출처 최신성은 구성 가능한 최신성 TTL을 기준으로 파생합니다. 프로바이더 오류는
보고에 도달하기 전에 범위가 제한된 exception 등급으로 축약되며 raw 프로바이더 응답 텍스트는
렌더링하지 않습니다.

페이지에는 executive 판정과 완전성 메트릭, 통과/근거/출처 커버리지,
컨트롤 상태, 심각도/category/리소스 분포를 표시합니다. 탭 테이블은 구성과
patch 컨트롤, 우선순위별 교정, CVE 적용 가능성, 데이터 출처 커버리지, 검증된
긍정 컨트롤, 알 수 없음 및 근거 공백, 리소스 rollup, compliance 대응, 근거
인용을 제공합니다. 사용할 수 없는 출처는 공백으로 렌더링되고 완전성을
낮추며 암묵적인 passing 컨트롤로 바뀌지 않습니다.

#### Service Health 감지

`FDAI_SERVICE_HEALTH_SIGNALS_ENABLED=1`이면 Core는 관측 campaign이 이미 수행하는 Service Health
조회 결과에서 `service_health` 리포트 신호를 기록합니다. 이 스위치는 기본적으로 꺼져
있습니다(Terraform `service_health_signals_enabled`). Azure reader나 polling loop를 추가하지
않으며 실행 권한을 부여하지 않습니다. 꺼져 있으면 Core는 이 용도로 `report_signal`을 조회하거나
기록하지 않습니다.

- **이벤트**: 시작된 활성 이벤트만 기록합니다. `SecurityAdvisory`는 `security` 신호가 되고,
  `ServiceIssue`, `HealthAdvisory`, `PlannedMaintenance`는 `workload` 신호가 됩니다. 프로바이더
  문구는 제목에만 들어갑니다.
- **심각도**: 프로바이더 level로 정합니다. 알 수 없는 level은 유형별 기본값 중 더 심각한 쪽을
  적용하며, 보안 권고와 장애는 `medium` 아래로 내려가지 않습니다.
- **범위와 반복**: 신호는 `scope-<digest>`를 가리키며 subscription id는 담지 않습니다. 신호 id에
  범위와 UTC 날짜가 들어가므로 활성 이벤트는 하루에 한 번 다시 확인됩니다.
- **불완전한 조회**: 실패했거나, 잘렸거나, 일부를 해석하지 못한 조회는 기록하는 이벤트를
  `collection_complete=false`로 표시합니다. 기록할 이벤트가 없으면 범위, 사유, 날짜마다
  `service-health.source_gap` 신호를 하나 기록합니다. 따라서 빈 피드를 문제없는 subscription으로
  읽지 않습니다.
- **검토되지 않은 유형**: `Billing` 같은 다른 유형의 활성 이벤트는 이벤트 신호를 만들지
  않습니다. `unreviewed_event_type` 사유의 불완전한 수집으로 처리합니다.
- **기록 실패**: 서버 메시지를 담지 않는 제한된 사유와 함께 `service-health` 원본을 degraded로
  표시합니다. 경보 처리에는 영향이 없습니다.

리포트 피드는 해소 여부를 추적하지 않습니다. 활성 목록에서 빠진 이벤트는 신호 생성이 멈추고
리포트 기간이 지나면 사라집니다. Operator role은 `report_signal`을 읽을 수 없고 제공되는 view는
카오스 결과로 제한되므로, 아직 어떤 Operator 리포트도 이 신호를 읽지 않습니다. 이 경로의 실제
Azure 수신 증거는 없습니다.

## Format 카탈로그

| 이름 | Content-Type | Notes |
|------|--------------|-------|
| `json` | `application/json` | 정본 FE 계약; UTF-8, 간결한 |
| `markdown` | `text/markdown; charset=utf-8` | Notebook 스타일; 행 cell HTML escape |
| `csv` | `text/csv; charset=utf-8` | Formula-injection 안전; 테이블 flatten |
| `html` | `text/html; charset=utf-8` | 독립 `<article>` 조각 |
| `text` | `text/plain; charset=utf-8` | stdout 친화 요약 |
| `ndjson` | `application/x-ndjson` | 헤더 라인 + 위젯별 한 라인 |
| `xlsx` **(WARA 파일 저장)** | `application/vnd.openxmlformats-officedocument.spreadsheetml.sheet` | 텍스트 전용 셀, 전체 메타데이터와 위젯 오류 시트 |
| `pptx` **(WARA 파일 저장)** | `application/vnd.openxmlformats-officedocument.presentationml.presentation` | 오류와 알 수 없음을 포함한 전체 내용의 페이지 분할 |
| `prometheus` **(명시적 선택)** | `text/plain; version=0.0.4` | scalar / timeseries만; 기본 등록 X |
| `pdf` **(대상 명시적 선택)** | `application/pdf` | 독립 Operator Service 어댑터이며 `pdf-report` extra가 설치되고 등록된 경우에만 표시 |

포크는 `FormatEncoder`를 구현하고 `FormatRegistry.register`를
호출해 다른 형식을 추가합니다.

정기 WARA 파일 저장 경로는 JSON 및 CSV와 같은 `RenderedReport`를 사용하는 delivery 소유
Office 인코더를 등록합니다. Core 기본 형식은 바뀌지 않습니다. Excel 셀 상한을 넘으면 내용을
줄이지 않고 명시적인 오류를 반환합니다. 독립 Operator 대상은 지원하는 HTTP 형식을 별도로 등록합니다.

검토된 대상 어댑터는 다른 서비스 구현을 가져오지 않고 `core/` 밖의
`services_rs/operator-service/src/reporting/pdf_format.py`에 위치합니다.
Operator 경로는 JSON presentation과 같은 materialized report 묶음을 읽고, 어댑터는 기록된 값만
배치합니다. 모든 값을 escape하고 정본 source-envelope 다이제스트를 연결하며 사용 불가 및 오류
섹션을 보존하고 새로운 RCA 또는 권장 사항 분석을 수행하지 않습니다. 조립은 `pdf-report` package
extra를 가져오고 encoder가 등록된 경우에만 `pdf`를 표시합니다. 그렇지 않으면 명시적
`format=pdf` 요청은 projection에 접근하기 전에 실패합니다. 등록 전에 focused 페이지 나누기,
rendering, 다이제스트, 사용 불가 섹션 및 분석 부재 검사가 필요합니다.

선택적으로 기록된 감사 필드(`rca_impact`, `rca_contributing_factors`,
`rca_alternative_hypotheses`, `rca_recovery_validation`, `rca_control_gaps`,
`rca_recommendations`, `rca_limitations`)가 분석 chapter를 채웁니다. 각 필드는
`core/reporting/datasources/audit_rca.py`가 투영하는 범위가 제한된 대응 목록입니다.
향후 PDF 계층은 이러한 서버 소유 사실만 배치할 수 있으며 자체 분석을 수행하면 안 됩니다.

## FE JSON 계약

`GET /reports/{id}/render`는 반환합니다:

```json
{
  "id": "shadow-mode-daily",
  "version": "1.0.0",
  "name": "Shadow-Mode Daily Rollup",
  "description": "...",
  "generated_at": "2026-07-10T12:00:00+00:00",
  "provenance": {
    "availability": "available",
    "synthetic": false,
    "sources": [
      {
        "datasource": "audit",
        "source": "audit",
        "availability": "available",
        "synthetic": false,
        "as_of": "2026-07-10T11:59:30+00:00"
      }
    ]
  },
  "time_range": {
    "since": "2026-07-09T12:00:00+00:00",
    "until": "2026-07-10T12:00:00+00:00"
  },
  "variables": {"env": "prod"},
  "widgets": [
    {
      "id": "total-shadow",
      "type": "query_value",
      "title": "Shadow-mode entries (24h)",
      "data": {"value": 1200, "unit": "entries"},
      "options": {"unit": "entries"}
    },
    {
      "id": "broken",
      "type": "table",
      "title": "Broken",
      "data": {},
      "options": {},
      "error": "datasource error: RuntimeError: boom"
    }
  ],
  "tags": ["control-loop", "shadow-mode"]
}
```

`generated_at`은 근거 관찰 시각이 아니라 보고 렌더링 시각입니다.
`provenance.sources[].as_of`는 조립 루트가 제공할 수 있을 때 근거 최신성을
전달합니다. 데이터 원본 등록의 기본값은 `unknown`이며, 명시적 Noop 연결은
`availability=unavailable`로 보고합니다. 조립 루트는 데이터 원본의 일부만 신뢰할 수 있으면
`availability=partial`을 사용할 수 있고, 로컬 static 출처는 `synthetic=true`로 보고합니다.
Console은 이 상태를 라벨로 표시하며 최신 렌더링 시각을 최신 근거로 표현하지 않습니다.
Annotation-only 보고는 `availability=not_applicable`을 사용합니다.

카탈로그 요약은 각 보고가 재귀하게 선언한 데이터 원본 id를 포함합니다. URL에
명시적 보고 id가 없으면 콘솔은 데이터 원본이 명시적으로 사용 불가인 보고를 제외한
뒤 render-ready 기본값을 선택합니다. 알 수 없음 이전 방식 서술자는 후보로 유지하며 명시적
보고 id는 항상 보존하므로 사용 불가 근거가 다른 보고로 조용히 대체되지 않습니다.

FE는 `type`과 [위젯 카탈로그](#위젯-카탈로그)의 per-type `data`
스키마만 알면 됩니다. 새 리포트나 새 데이터 원본은 이 묶음을
바꾸지 않습니다.

## YAML 리포트 정의

전체 스키마: [`rule-catalog/reports/schema/report.schema.json`](../../../rule-catalog/reports/schema/report.schema.json).

```yaml
id: shadow-mode-daily
version: 1.0.0
name: Shadow-Mode Daily Rollup
description: |
  Yesterday's shadow-mode activity.
tags:
  - control-loop
  - shadow-mode
time_range:
  last: 1d          # relative_duration의 별칭; since/until 쌍도 가능
variables:
  - name: env
    default: prod
    values: [prod, staging]
widgets:
  - id: total-shadow
    type: query_value
    title: Shadow-mode entries (24h)
    query:
      datasource: audit
      parameters:
        projection: count_total
    options:
      unit: entries
  - id: by-mode
    type: bar_chart
    title: Enforce vs shadow
    query:
      datasource: audit
      parameters:
        projection: count_by_mode
```

로더 ([`core.reporting.catalog.load_report_catalog`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/crates/core/fdai-domain-core/src/migrated/reporting/catalog.rs)):

- 모든 파일을 JSON 스키마에 대해 validate
  (모든 레벨에서 `additionalProperties: false` - 오타는 첫 렌더가
  아닌 로드 시점에 실패);
- `allowed_widget_types` / `allowed_datasources`가 넘겨지면
  (조립 보조 로직이 항상 넘김), wire되지 않은 이름을 참조하는
  YAML은 로드-시점 오류;
- 파일 간 중복 리포트 id 거부;
- 다중 문서 YAML 거부.

현재 카탈로그에 제공되는 리포트 여섯 개:

- [`shadow-mode-daily.yaml`](../../../rule-catalog/reports/shadow-mode-daily.yaml) - 감사 KPI + top lists.
- [`signal-feed-overview.yaml`](../../../rule-catalog/reports/signal-feed-overview.yaml) - `category` 변수가 있는 report-feed 롤업.
- [`metric-explorer.yaml`](../../../rule-catalog/reports/metric-explorer.yaml) - 일반 파라미터화 메트릭 explorer.
- [`architecture-review-process.yaml`](../../../rule-catalog/reports/architecture-review-process.yaml) - 아키텍처 검토 프로세스 근거.
- [`incident-rca-dossier.yaml`](../../../rule-catalog/reports/incident-rca-dossier.yaml) - correlation-scoped RCA dossier.
- [`security-assessment.yaml`](../../../rule-catalog/reports/security-assessment.yaml) - security 컨트롤 평가.

## Operator API 라우트

여덟 개의 GET을 설정 가능한 접두사(기본 `/reports`) 아래에서
[`build_reporting_routes`](../../../services_rs/operator-service/src/)가
마운트:

| 경로 | 용도 |
|-------|---------|
| `GET /reports` | 모든 리포트 목록 (id, 이름, description, 버전, tags, 위젯 개수, declared variables) |
| `GET /reports/registry` | Wire된 데이터 원본 / widget-type / format 이름 |
| `GET /reports/formats` | encoder 카탈로그 (`name` + `content_type`) |
| `GET /reports/widget-types` | 등록된 위젯 타입 이름 |
| `GET /reports/datasources` | 등록된 데이터 원본 이름 |
| `GET /reports/health` | 엔진 진단 스냅샷 (counts + 구성) |
| `GET /reports/{id}` | 리포트 정의 전체 (로드된 `ReportSpec`의 변환 결과) |
| `GET /reports/{id}/render?format=json\|markdown\|csv\|html\|text\|ndjson\|pdf&<vars>` | 렌더된 페이로드이며 `pdf`는 Operator `pdf-report` extra가 있을 때만 제공됩니다. |

라우트는 `OperatorApiConfig.reporting`을 통해 기존 Operator API에
연결됩니다:

```python
from fdai.core.reporting.composition import default_reporting_engine
from fdai.delivery.operator_api.routes.reporting import ReportingConfig
from fdai.delivery.operator_api.main import OperatorApiConfig, build_app

engine, formats = default_reporting_engine(
    reports_root=Path("rule-catalog/reports"),
    audit_reader=console_read_model,
    report_feed=my_feed,
    metric_provider=container.metric_provider,
    log_query_provider=container.log_query_provider,
)
config = OperatorApiConfig(
    dev_mode=False,
    reporting=ReportingConfig(engine=engine, formats=formats),
)
app = build_app(authenticator=..., read_model=console_read_model, config=config)
```

모든 라우트는:

- 공통 reader-role 게이트를 통과;
- 데이터 원본 쿼리가 실행되기 전에 format 이름과 (엔진을 통해)
  변수 재정의를 validate;
- 알 수 없는 리포트에 404, 알 수 없는 format / 변수에 400, GET이
  아닌 메소드에 405 (Starlette 기본).

## 포크 확장 레시피

### 1. 리포트 추가

`rule-catalog/reports/` 아래 (또는 조립 루트가 함께
로드하는 fork-local 디렉토리에) YAML을 드롭. Python 변경 없음.

### 2. 데이터 원본 추가

```python
class CostManagementDataSource:
    name = "cost_management"

    async def query(self, spec, *, since, until, variables):
        ...
        return DataSet(rows=(...), columns=(...))

engine.datasource_registry().register(CostManagementDataSource(...))
```

`query.datasource: cost_management`를 사용하는 어떤 리포트 YAML도
이제 렌더됩니다.

### 3. 위젯 타입 추가

```python
class KpiTileBuilder:
    type_name = "kpi_tile"

    def build(self, *, spec, data):
        return {"value": data.scalar, "delta": spec.options.get("delta")}

engine.widget_registry().register(KpiTileBuilder())
```

`type: kpi_tile`을 사용하는 어떤 YAML도 이제 렌더되며;
`GET /reports/registry`가 새 타입을 광고합니다.

### 4. Format encoder 추가

```python
class PdfFormatEncoder:
    name = "pdf"
    content_type = "application/pdf"

    def encode(self, report):
        return _render_pdf(report.to_dict())

formats.register(PdfFormatEncoder())
```

해당 encoder를 등록하면 `GET /reports/{id}/render?format=pdf`가 동작할 수 있습니다.

### 5. 경로 접두사 변경

조립 시점에 `ReportingConfig(prefix="/dashboards")` 설정.
Factory가 접두사가 코어 또는 패널 라우트와 충돌하지 않는지
validate합니다.

## 안전과 불변

- **읽기 전용**. 이 표면에는 게시 / PUT / 삭제 / PATCH 라우트가
  존재하지 않으며; 상태를 변경하는 위젯 타입도 존재하지 않습니다
  ([app-shape.instructions.md § Anti-Patterns](../../../.github/instructions/app-shape.instructions.md#anti-patterns-avoid)).
- **경계에서 실패 시 차단**. 선언되지 않았거나 허용 목록 밖의 변수
  재정의는 데이터 원본이 건드려지기 전에 거부됩니다. 알 수 없는
  위젯 타입 또는 wire되지 않은 데이터 원본이 있는 YAML은
  catalog-load 시점에 거부됩니다.
- **위젯별 오류 격리**. 하나의 broken 출처가 전체 리포트를 실패
  시키지 않으며; 해당 위젯이 `error`가 설정된 상태로 렌더됩니다.
  `ReportFeed` 패턴을 미러링.
- **명시적 I/O 경계**. 기본 provider-backed 데이터 원본은 승인된 경계
  (`AuditReader`, `MetricProvider`, `LogQueryProvider`, `ReportFeed`, 온톨로지/프로세스 저장소)을
  감쌉니다. 로컬 `filesystem_manifest`와 `callable` 어댑터는 명시적 선택, 범위가 제한된, 읽기 전용
  등록입니다.
  마이그레이션 소유권 매니페스트에는 `licensing_entitlement_state`처럼 기본 제공 데이터 원본이
  감싸지 않는 Core 소유 테이블도 등록되므로, 기본 제공 리포트는 이 테이블을 읽지 않습니다.
- **`core/`는 절대로 `delivery/`를 가져오기하지 않음**. 감사
  어댑터는 좁은 duck-typed 프로토콜을 받아 조립 wire-up을
  한 방향으로 유지합니다
  (2026-12-08까지 [`scripts/quality/architecture/check-core-imports.sh`](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/scripts/quality/architecture/check-core-imports.sh)가
  강제했으며, 이 스크립트는 Rust 전환 때 제거되었습니다).
- **ASCII-only markdown / 감사 표면**. Markdown encoder는 smart
  quotes / em-dash / NBSP를 방출하지 않으며;
  [`scripts/quality/repository/check-punctuation.sh`](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/scripts/quality/repository/check-punctuation.sh)가 강제.

### 강화 (batch-5 비평 기반 통과)

shipped된 서브시스템을 OWASP + `app-shape` 관점에서 체계적으로
비평해 10개의 안전장치를 추가했습니다. 각 항목은
[`services/core-control-plane/tests/core/reporting/`](https://github.com/dotnetpower/fdai/tree/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/services/core-control-plane/tests/core/reporting)의
전용 테스트로 커버됩니다:

1. **CSV formula 주입** - `=` / `+` / `-` / `@` / 탭 / CR로
   시작하는 셀 앞에 `'` 접두사 (OWASP CSV 주입).
2. **Markdown HTML escape** - 행 셀은 `&` / `<` / `>` / `|` 이스케이프
   → 관대한 markdown viewer에서 인라인 HTML이 렌더되지 않음.
3. **이미지 확장자 허용 목록** - `png` / `jpg` / `jpeg` / `gif` /
   `webp` / `avif`만; `svg`는 스크립트 실행 가능성으로 거부.
4. **Per-widget 시간 초과** - `ReportEngineConfig.per_widget_timeout_seconds`
   가 각 데이터 원본 호출을 `asyncio.wait_for`로 감쌈; hang은 hang이
   아니라 오류 위젯이 됨.
5. **`$var` / `${var}` 치환** in `QuerySpec.parameters` (순수 함수
   `substitute`). 미선언 변수는 데이터 원본이 건드려지기 전
   `VariableRejectedError`.
6. **카탈로그 로더 크기 가드** - `max_file_size_bytes` / `max_files`
   / `max_widgets_per_report`가 악성 YAML의 기억 소비를 상한;
   로드 시점에 fail.
7. **보고 id / format 정규식 검증** at the Operator API 간선 → 경로
   탐색 시도가 카탈로그 조회에 도달하지 않음.
8. **Rendered 오류 길이 상한** - `ReportEngineConfig.max_error_message_chars`
   (기본값 512) 긴 스택 추적을 `...truncated` 마커와 함께 자름.
9. **감사 데이터 원본 tz-aware datetime** - `since` / `until`을
   UTC 강제 변환 (tz-naive 입력은 UTC로 취급) → naive 필터가
   정상 행을 조용히 제외하지 못함.
10. **Rendered widget-count 상한** - `ReportEngineConfig.max_widgets_per_report`
    (기본값 200) 초과 렌더를 sentinel 위젯 하나로 대체 → 응답 폭발
    방지.

### 강화 (batch-6 위젯 빌더 통과)

두 번째 비평은 확장된 위젯 빌더 카탈로그를 겨냥했다: 빌더는 신뢰할 수
없는 데이터소스 값을 변환하므로, 악의적/버그성 값이 직렬화를 깨거나 차트
순서를 뒤엎어서는 안 된다. 각 항목은
[`services/core-control-plane/tests/core/reporting/test_widgets_hardening.py`](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/services/core-control-plane/tests/core/reporting/test_widgets_hardening.py)
가 커버한다:

1. **JSON 비유한 안전성** - `JsonFormatEncoder`가 `NaN` / `+-Inf`를
   재귀적으로 `null`로 바꾸고 `allow_nan=False` 설정 → 데이터소스 값이
   엄격한 JSON 파서가 거부하는 본문(RFC 8259엔 `NaN` / `Infinity` 토큰
   없음)를 절대 못 만든다.
2. **Flame-graph 순환 방지** - 순환/self-parent 행을 버려 항상 forest를
   방출; 순환은 `json.dumps` 시점에 `ValueError: Circular reference`를
   내며 이는 위젯별 격리 *밖*이라 리포트 전체를 실패시킨다.
3. **Graph 수치 강제** - `graphs._as_number`가 비유한 float를 거부 →
   gauge / 진행 상황 / pie / scatter / 변경이 `NaN`을 방출하지 않는다.
4. **비용 수치 강제** - `cost._numeric`가 비유한(`"nan"` / `"inf"` 문자열
   포함)을 거부 → 비용 합계는 항상 유한.
5. **흐름 수치 강제** - `flows._numeric_or_none`가 비유한을 거부 → funnel
   ratio / treemap 정렬이 well-defined.
6. **목록 정렬키 안전성** - `lists._numeric`가 비유한을 `-inf`로 매핑 →
   `NaN` 랭크가 `top_list` 순서를 스크램블하지 못한다.
7. **Sparkline 유한 안전 요약** - `min` / `max` / `last`를 유한 지점만으로
   계산; `None`/비수치 지점이 더는 `TypeError`를 내지 않는다.
8. **스트림 타임스탬프 정렬** - `list_stream` / `event_stream`이 수치 인식
   정렬키 사용 → 에포크 정수 타임스탬프가 올바르게 정렬(`str()` 정렬은
   `9`를 `100` 뒤에 놓았다).
9. **Pie 크기 기반 percent** - 슬라이스 percent를 크기(magnitude) 합에서
   도출 → 음수/혼합 부호 데이터가 percent `> 1`이나 부호합 나눗셈
   산출물을 못 만든다.
10. **`__all__` 배치** - 늦게 정의된 `EventStreamBuilder` /
    `RetentionBuilder`를 클래스 정의 뒤에서 내보내기 → `import *`와 정적
    분석이 일관.

## 구현 상태

### 구현 범위

| 영역 | 상태 | 근거 | 참고 |
|------|------|------|------|
| WARA delivery Office 인코더와 전체 파일 내보내기 | implemented | `delivery/wara_office_formats.py`; `core/wara/report.py`; `delivery/wara_report.py`; Office 및 내보내기 집중 테스트 16개 통과 | MIT 라이선스인 openpyxl과 python-pptx로 Office 자동화 없이 실제 XLSX/PPTX를 생성합니다. 명시된 상한 안에서 WARA 결과 393개, 메타데이터, 오류, 사용 불가 원본을 보존합니다. Core 기본 형식과 독립 Operator HTTP 형식 등록은 바뀌지 않습니다. |
| Core 계약, 레지스트리, engine, widget 및 기본 format | implemented | `services/core-control-plane/src/fdai/core/reporting/`; `services/core-control-plane/tests/core/reporting/` | Focused 테스트는 카탈로그 로딩, 한도, 치환, widget별 격리, 데이터 원본 계약, widget, format 및 hardening safeguard를 다룹니다. |
| 선언형 report 카탈로그 및 스키마 | implemented | `rule-catalog/reports/`; `rule-catalog/reports/schema/report.schema.json`; reporting 카탈로그 테스트 | 검토된 YAML report와 기능 메타데이터가 범위가 제한된 스키마를 통해 로드됩니다. |
| Operator API 읽기 경로 및 Console Reports 보기 | validated | `fdai_operator_service/reporting/incident_rca_projection.py`; `docs/baselines/incident-rca-report-assurance-2026-08-15.json`; focused Operator 및 Console 테스트 | 인증된 GET-only inventory, registry, audit-backed Incident RCA rendering 및 Console presentation이 변경 권한 없이 통과했습니다. |
| Operator route-family 조립 경계 | implemented | `fdai_operator_service/composition_routes.py`; focused Operator route-count 및 family 테스트 | 현재 route-family count에는 reporting 밖의 service-owned route가 포함됩니다. 이 route는 reporting widget, 데이터 원본, report format 또는 쓰기 권한을 만들지 않습니다. |
| 측정된 카오스 적용 결과 | implemented | `fdai/delivery/chaos/enforce_report.py`; `fdai_operator_service/reporting/chaos_results_projection.py`; `20260921_operator_chaos_report_read.py`; 가져오기, 변환 결과 및 마이그레이션 focused 테스트 | 엄격한 가져오기는 관측용 `report_signal` 레코드를 보존하고 Operator 역할은 필터링된 보안 장벽 보기만 읽습니다. 컨트롤 루프 권한 레코드는 만들지 않습니다. |
| Azure Service Health 리포트 신호 | implemented | `services_rs/core-control-plane/src/service_health_report_signals.rs`와 해당 테스트 | 선택 사용이며 기본적으로 꺼져 있습니다. 저장된 신호를 읽는 Operator 리포트가 없고 실제 Azure 수신 증거도 없습니다. |
| 권위 있는 데이터 원본 연결 및 운영 최신성 | in-progress | Reporting 데이터 원본 어댑터 및 출처 묶음, `test_models.py` | 어댑터와 명시적인 available, partial, unavailable, unknown 원본 상태가 구현되어 있습니다. 각 배포 환경은 권위 있는 프로바이더를 연결하고 최신성, 사용 불가, 시간 초과 및 부분 widget 근거를 보존해야 합니다. |
| 선택적 PDF format 및 RCA dossier delivery | validated | `fdai_operator_service/reporting/pdf_format.py`; Operator operations 경로; `console/src/routes/reports.tsx`; `docs/baselines/incident-rca-report-assurance-2026-08-15.json`; focused Operator 및 Console 테스트 | 인증된 Browser Entra가 catalog와 registry 일치, redacted 묶음 및 38809-byte PDF를 검증하면서 공백을 보존하고 새 분석을 추가하지 않았습니다. |

### 구현 이력

| 날짜 | 상태 | 변경 | 근거 | 남은 작업 |
|------|------|------|------|-----------|
| 2026-11-01 | implemented | 보고 레지스트리 밖의 `operations-panel` 경로로 `/scheduler-runs`를 `REFERENCE_PANEL_ROUTES`(`composition_routes.py`)에 추가했으며 보고 데이터 원본, 위젯, 형식은 추가하지 않았습니다. | `current change`; `test_operator_service_full_composition.py` (`7 passed`). | 권위 있는 데이터 원본 및 최신성 검증 결과는 아래 열린 항목으로 유지합니다. |
| 2026-10-30 | implemented | JSON/CSV와 같은 읽기 전용 보고서를 사용하는 delivery 소유 XLSX/PPTX 인코더와 비공개 WARA 저장 경로를 추가했습니다. | `current change`; Office 재읽기, 수식 안전성, 셀/8 MiB/슬라이드 1,000개 상한, 393행 내보내기, 파일 권한을 집중 테스트 16개로 확인했습니다. strict mypy와 Ruff도 통과했습니다. | 해당 대상에서 Office HTTP 형식을 제공하기 전에 독립 대상 어댑터를 등록하고 인증된 HTTP 검증 결과를 보존합니다. |
| 2026-10-21 | not-applicable | Core 비공개 설치 사용권 수락 저장소를 보고 데이터 원본 및 Operator 접근 권한과 구분했습니다. 보고 기능은 바뀌지 않습니다. | 현재의 영문 및 한국어 담당 문서; #2352; 사용권 소스 커밋 `4975461319283d8a2d82565f6bf775eaf6fd484b`; 사용권/PG/런타임/CLI 집중 테스트 443개와 마이그레이션 재고 검사 74개 통과. | 기존 보고 종료 조건은 유지됩니다. 로컬 수락은 운영 결과를 제공하지 않습니다. |
| 2026-09-28 | implemented | Core 소유 삽입 전용 운영 근거 증명 테이블 다섯 개를 공유 service migration inventory에 등록했으며 reporting source, widget, 경로 또는 쓰기 권한에는 추가하지 않았습니다. | `current change`; `tests/integration/services/test_service_migration_inventory.py` 73개 통과, 루프백 PostgreSQL 역할 테스트에서 검증기 역할만 증명 기록을 삽입함을 확인했습니다. | reporting 동작이나 datasource 근거는 바뀌지 않았습니다. |
| 2026-09-22 | implemented | Core 소유 Rule 활성화 receipt table을 공유 service migration inventory에 등록했으며 reporting source, widget, 경로 또는 쓰기 권한에는 추가하지 않았습니다. | `current change`; service migration inventory 73개 통과, 실제 PostgreSQL role 테스트에서 Operator에 receipt table 직접 접근이 없음을 확인. | Reporting 동작이나 data source 근거는 변경되지 않았습니다. |
| 2026-08-14 | in-progress | 구현 ledger를 도입하고 선택적 PDF 구현 주장을 수정했으며 이전 출처 이력은 재구성하지 않았습니다. | `current change`; 구현 범위 표에 나열된 현재 reporting core, 카탈로그, Operator, Console 및 focused 검사입니다. | 권위 있는 데이터 원본 근거를 보존하고 PDF를 표시하기 전에 선택적 delivery를 구현해야 합니다. |
| 2026-08-14 | implemented | 독립 Operator Service에 opt-in PDF delivery를 추가하고 catalog와 runtime registry가 일치할 때만 Console 다운로드 컨트롤을 노출했습니다. | `current change`; service-local encoder, operations 경로 negotiation, package extra, Console 컨트롤, focused PDF, 경로, composition 및 Console 테스트입니다. | 인증된 inventory, render, 사용 불가, 오류 격리 및 읽기 전용 runtime 증적을 보존해야 합니다. |
| 2026-08-14 | implemented | Materialize되지 않은 generic operations row를 요구하는 대신 built-in Incident RCA dossier를 authoritative Operator audit reader에 연결했습니다. | `current change`; `incident_rca_projection.py`, composition binding, focused reader 테스트 3개 및 Operator family/composition 테스트 65개입니다. | 인증된 roster-to-RCA-to-report/PDF receipt를 보존해야 합니다. |
| 2026-08-15 | validated | Built-in Incident dossier에 대한 인증된 inventory, registry, audit-backed render, Console, PDF 및 no-RCA 사용 불가 근거를 보존했습니다. | `current change`; `docs/baselines/incident-rca-report-assurance-2026-08-15.json`; source `014974045e70e35c26e489fa238345cf70bc3ca3`에 중앙 receipt가 있습니다. | 더 넓은 프로덕션 데이터 원본 캠페인은 아래 열린 항목으로 유지합니다. |
| 2026-08-15 | implemented | format 모듈이 정확히 하나의 `FormatEncoder`를 제공하고, 내보내진 뒤 등록되거나 opt-in으로 문서화되며, `core/reporting`과 공유 계약 밖의 어떤 것도 import하지 않도록 `check-report-format-boundary` 게이트를 추가했습니다. | `current change`; `scripts/quality/architecture/check-report-format-boundary.py`; `pytest tests/integration/scripts/test_report_format_boundary.py` (5 passed); pre-commit, `verify.sh`, CI 연결. | 프로덕션 데이터 원본 및 인증된 표면 증적은 계속 열려 있습니다. |
| 2026-10-15 | implemented | 조립 루트가 데이터 원본의 일부 성공 상태를 unknown 또는 unavailable로 축소하지 않고 보존하도록 Core 출처 계약을 Console 계약과 일치시켰습니다. | `current change`; `services/core-control-plane/src/fdai/core/reporting/models.py`; 집중 보고 모델 테스트 9개 통과. | 배포별 최신성, 시간 초과, 부분 원본 및 인증된 화면 증적을 보존해야 합니다. |
| 2026-09-21 | implemented | 엄격한 카오스 적용 리포트 가져오기, SELECT-only Operator 변환 결과 및 제한된 구간의 측정된 Console 리포트를 추가했습니다. | `current change`; 가져오기, report-feed, Operator 변환 결과 및 마이그레이션 경로; focused pytest, Ruff 및 strict mypy 검사입니다. | 아래 데이터 원본 근거 항목에 따라 관리되는 프로덕션 렌더링 증적을 보존해야 합니다. |
| 2026-09-28 | implemented | 카오스 적용 리포트를 만들던 기존 참조 sweep 드라이버는 통제된 카오스 어댑터 위로 이관될 때까지 모든 실제 실행을 거부합니다. 가져오기, Operator 변환 결과, Console 리포트는 바뀌지 않았지만 그동안 새 측정 결과는 들어오지 않습니다. | `current change`: `scripts/catalog/run-enforce-scenarios.py`, `tests/integration/infra/test_scenario_lab.py`입니다. 집중 scenario-lab 계약 테스트를 통과했습니다. | Sweep이 `GovernedChaosExecutionAdapter` 위로 이관된 뒤에만 통제된 실행에서 측정된 카오스 결과를 다시 받습니다([#94](https://github.com/dotnetpower/fdai/issues/94)). |
| 2026-09-28 | implemented | 측정 결과 공급원을 통제된 경로 위에 복구했습니다. `scripts/catalog/run-catalog-scenario.py`는 이제 리포트 피드가 읽는 것과 같은 가져오기 계약으로 `enforce-report.json`을 기록하며, 이 기록은 계약을 검증하는 모듈의 `enforce_report_record`가 만듭니다. 남아 있던 원시 sweep 드라이버는 삭제했습니다. 실험을 실제로 수행한 실행만 기록을 남기므로 거부되었거나 재생되었거나 오류로 끝난 실행은 아무것도 추가하지 않습니다. 가져오기, Operator 변환 결과, Console 리포트는 바뀌지 않았습니다. | `current change`: `services/core-control-plane/src/fdai/delivery/chaos/enforce_report.py`, `services/core-control-plane/src/fdai/delivery/chaos/governed_outcome.py`, `scripts/catalog/run-catalog-scenario.py`, 연결된 테스트입니다. 측정 리포트의 존재와 부재를 포함해 집중 enforce-report, report-feed, 카탈로그 실행기, scenario-lab 테스트를 통과했습니다. | 승인된 실제 통제 실행에서 측정된 리포트를 보존합니다. 통제된 실제 실행, 승격, Azure 작업은 수행하지 않았습니다. |
| 2026-09-28 | implemented | 배포의 근거 변환 단계가 읽는 위치에 측정 리포트를 고정했습니다. `run-catalog-scenario.py --measured-report <path>`는 같은 가져오기 기록을 정확한 경로에 쓰고, scenario-lab sweep은 보호된 워크플로가 이미 변환하고 이후 파쇄하는 경로인 `$FDAI_ENFORCE_REPORT_ROOT/report.json`을 전달합니다. 측정된 실행만 파일을 만들므로, 거부된 sweep은 빈 성공 대신 변환할 대상이 없는 상태로 남습니다. | `current change`: `scripts/catalog/run-catalog-scenario.py`, `scripts/deployment/scenario-lab/run-reference-sweep.sh`, 연결된 테스트입니다. 고정 리포트의 존재, 거부된 실행에서의 부재, 워크플로의 변환 및 결과 게이트 계약을 포함해 집중 카탈로그 실행기와 scenario-lab 테스트를 통과했습니다. | `db`, `llm_endpoint`, `lb` 대상에 정규 식별자가 없는 동안에는 `all` sweep이 워크플로의 10건 결과 게이트를 아직 충족할 수 없습니다. 통제된 실제 실행이나 Azure 작업은 수행하지 않았습니다. |
| 2026-09-28 | implemented | 측정 결과를 만들 수 있는 시나리오 범위를 넓혔습니다. 카탈로그 실행기는 이제 scenario lab이 이미 게시하던 선택적 MySQL 및 모델 기반을 바인딩하고, 승인 대상은 injector 참조에서 도출합니다. 따라서 데이터베이스, 모델 엔드포인트, 복제본 조정, 롤아웃 시나리오가 `refused_target_type`으로 거부되어 아무것도 남기지 못하는 대신 어댑터에 도달합니다. 리포트 스키마, 가져오기, Operator 변환 결과, Console 리포트는 바뀌지 않았습니다. | `current change`: `scripts/catalog/run-catalog-scenario.py`, `services/core-control-plane/src/fdai/delivery/chaos/substrate_bindings.py`, `services/core-control-plane/src/fdai/delivery/chaos/mutation_scope.py`입니다. 집중 chaos, mutation-scope, substrate-binding, 카탈로그 실행기, scenario-lab suite가 테스트 487개를 통과했습니다. | 측정 리포트는 여전히 승인된 실제 통제 실행이 있어야 하며, 이번에는 수행하지 않았습니다. |
| 2026-12-25 | implemented | 기존 관측 campaign 조회 결과를 사용하는 선택형 Azure Service Health 리포트 신호를 Rust Core에 복구하고, 검토된 이벤트 유형, 리포트 신호 종류, inventory query 어휘에 `security_advisory`를 추가했습니다. | `current change`; `service_health_report_signals.rs`; 집중 Core 및 `fdai-domain-core` 테스트와 일회용 서버의 PostgreSQL 테스트가 통과했습니다. | 실제 배포 수신 증거를 보존하고 Operator reader를 추가해야 합니다. 둘 다 주장하지 않습니다. |

### 남은 작업

- [ ] 이벤트 신호, 하루 한 번의 재확인, `source_gap` 상태를 보여 주는 배포 환경의 Service Health 신호 수신 증거(`FDAI_SERVICE_HEALTH_SIGNALS_ENABLED=1`)를 보존하고 `service_health` 신호를 읽는 Operator 리포트 reader를 추가합니다(issue 3003).
- [ ] 통제된 실행에서 측정된 카오스 적용 결과를 다시 받습니다. Sweep은 이미 이관되었고 가져오기
  가능한 리포트를 기록하므로, 남은 것은 그 리포트를 만들어 낼 실행입니다. 배포가
  `fdai.governed_chaos` 프로바이더를 설치하고 시나리오가 승격되어야 하며, 그렇지 않으면 모든
  실행이 기반에 닿기 전에 거부됩니다. 두 항목은
  [recovery-and-chaos-enforcement](../../roadmap-implementation/decisioning/recovery-and-chaos-enforcement.md#remaining-work)의
  남은 작업으로 추적합니다.
- [ ] 각 프로덕션 데이터 원본에 대해 source 신원, cutoff, 최신성, 사용 불가 및 시간 초과 동작, 부분 widget 격리 및 synthetic-to-live 대체 부재를 보여주는 관리되는 render 증적을 보존합니다.
- [ ] Report inventory, 명시적 사용 불가 report 선택, variable 차단, 알 수 없는 format, render 오류 격리 및 읽기 전용 method 적용에 대한 인증된 Operator API 및 Console 증적을 보존합니다.
- [x] `pdf`를 표시하기 전에 선택적 PDF delivery 모듈, registry 연결, package extra, 인증된 GET-only 컨트롤 및 focused escape, 다이제스트, 페이지 나누기, 사용 불가 섹션, 분석 부재, no-network 테스트를 구현합니다.
- [x] Downstream format 추가는 `FormatEncoder`와 조립 등록 뒤에 유지됩니다. `scripts/quality/architecture/check-report-format-boundary.py`는 각 format 모듈을 파싱해, 인코더를 정확히 하나 제공하지 않거나, 패키지가 실제로 import하거나 내보내지 않거나, `defaults.py`에 등록되지도 검토된 opt-in 목록에 있지도 않거나, 상대 import를 사용하거나, `core/reporting`과 공유 계약 밖의 의존성을 지정하는 모듈을 거부합니다. 패키지는 평면 구조를 유지하고 기반 모듈은 인코더를 정의할 수 없으므로, 하위 디렉터리나 `defaults.py` 자체가 검사되지 않은 인코더를 담을 수 없습니다. pre-commit, `verify.sh`, CI에서 실행됩니다.

## 관련 문서

- [operator-console.md](operator-console-ko.md) - 이 리포트들이
  렌더되는 pull 표면.
- [project-structure.md](../architecture/project-structure-ko.md#의존성-주입을-통한-커스터마이제이션) -
  모든 포크가 wire하는 DI 경계 카탈로그.
- [docs/internals/datadog-visualization-surface.md](../../internals/datadog-visualization-surface.md) -
  이 서브시스템이 참조하는 산업 참고 viz 카탈로그.
