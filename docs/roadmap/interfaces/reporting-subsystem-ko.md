---
title: 리포팅 서브시스템
translation_of: reporting-subsystem.md
translation_source_sha: 1d9bdddd0cb57cc3f0ee3c63afa178565b776ffa
translation_revised: 2026-12-30
---
# 리포팅 서브시스템

리포트를 YAML로 선언하고 하나의 범용 렌더러로 그리는 설계입니다. 새 리포트는 YAML 파일 하나,
새 데이터 원본은 어댑터 하나로 추가합니다. 새로운 시각화 형태에는 데이터 빌더와 검토된 렌더러가
모두 필요합니다.

> **현재 상태(2026-12-30 확인):** 선언형 엔진은 Rust 버전에 구현되지 않았습니다.
> `rule-catalog/reports/*.yaml`을 읽는 Rust 코드가 없고, 네 가지 레지스트리도 없으며, Operator
> 서비스는 모든 `/reports` 경로에 `404`를 반환합니다. 실제로 동작하는 것은 Console의 고정된 리포트
> 모음입니다. [지금 Console이 보여주는 것](#지금-console이-보여주는-것)에서 확인할 수 있습니다.
> [Service Health 신호](#service-health-감지)도 동작합니다. 그 밖의 내용은 현재형으로 쓰여 있어도
> 설계입니다.

리포트는 계약상 읽기 전용입니다. 리포트는 아무것도 실행하지 않으며 실행자 신원을 갖지 않습니다
([app-shape.instructions.md § 계층 Boundaries](../../../.github/instructions/app-shape.instructions.md#layer-boundaries-security)).

서비스가 테이블을 소유한다고 해서 그 테이블이 리포트 원본이 되지는 않습니다. 라이선스, 작업 흐름
작성, 문서 의도, 인증 영수증, 대화 테이블은 소유 서비스의 비공개 저장소입니다. 접근 권한을 확인하고
데이터가 얼마나 최신인지 알리는 데이터 원본 어댑터가 따로 있을 때만 리포트가 이 테이블을 읽을 수
있습니다.

## 왜 존재하는가

공용 엔진이 없으면 새 화면(비용, 표류, 복구 훈련 이력)마다 핸들러, JSON 형태, 렌더러를 따로 만들어야
합니다. 지금 Console이 이 방식이며, 화면이 늘어날수록 부담이 커집니다.

이 설계에서는 새 리포트를 YAML 파일 하나로 추가하고, 필요할 때만 새 데이터 원본을 추가합니다. 화면
쪽은 위젯 `type`을 기준으로 그리는 범용 렌더러이므로 리포트가 늘어나도 바뀌지 않습니다.

## 아키텍처

![아키텍처. 주요 단계는 rule-catalog/reports/*.yaml, ReportCatalog, ReportEngine, WidgetRegistry, DataSourceRegistry, RenderedReport, FormatRegistry, GET /reports/id/render, Console SPA입니다.](../../diagrams/generated/fdai-roadmap-interfaces-reporting-subsystem-01.ko.svg)

레지스트리 네 개와 엔진 하나로 구성합니다(아직 Rust에는 이 타입이 없습니다).

- `ReportCatalog` - YAML에서 읽은 `id -> ReportSpec`.
- `DataSourceRegistry` - `name -> ReportDataSource`(비동기, 읽기 전용, 입출력 담당).
- `WidgetRegistry` - `type -> WidgetBuilder`(동기, CPU 전용, 부작용 없음).
- `FormatRegistry` - `name -> FormatEncoder`(JSON, Markdown, CSV 등).

엔진은 `ReportSpec`을 순서대로 읽으면서 각 위젯의 `QuerySpec`을 지정된 데이터 원본에 넘기고, 돌려받은
`DataSet`을 해당 빌더에 전달합니다. **오류는 그 위젯 안에만 머뭅니다.** 원본이나 빌더가 실패하면 그
위젯만 `error`를 채우고 `data`를 비운 채 그리며, 나머지 위젯은 정상으로 그립니다.

### 지금 Console이 보여주는 것

Console은 `/evidence/reports`에서 자체 리포트 화면을 제공합니다. 이 리포트는 YAML이 아니라 Rust 코드로
작성되어 있습니다.

| 현재 파일 | 하는 일 |
|-----------|---------|
| `console_rs/src/domains/evidence/part1_panel_ids.rs` | `GET /api/v1/evidence/reports`와 `/api/v1/evidence/reports/detailed`를 제공합니다. 먼저 Operator 서비스의 `/reports`에 묻지만 그 경로가 없으므로 Console이 직접 읽은 데이터베이스 결과로 답합니다. |
| `console_rs/src/repos/evidence/part3_browser_evidence.rs` | PostgreSQL에서 `security-posture-live`, `executive-brief-live`, `audit-governance-live`, `retention-policy-live` 리포트를 만듭니다. |
| `console_rs/src/domains/evidence/part2_evidence_reports_export_pdf.rs`와 `part3_evidence_reports_export_xlsx.rs` | `GET /api/v1/evidence/reports/export.pdf`와 `export.xlsx`를 제공합니다. |
| `console_rs/src/repos/evidence/report_schedules.rs` | 매일, 매주, 매월 PDF나 Excel 파일을 첨부해 리포트 메일을 보냅니다. 측정된 데이터가 없는 리포트는 보내지 않습니다. |
| `console_rs/src/operations_report.rs`와 `console_rs/src/domains/evidence/operations_report_api.rs` | 운영·보안 보고서 `operations-security-live`를 제공합니다. 미리보기와 같은 자료로 만든 Excel, PDF, PowerPoint 파일을 내려받을 수 있습니다. |
| `crates/adapters/fdai-report-studio` | Core의 조사 자료를 하나의 자료로 정리하고, 그 자료로 세 파일을 만듭니다. |

**운영·보안 보고서.** 조사 자료는 Core가 제공하며 Console이 따로 판단을 만들지 않습니다. 이 보고서는
다음 규칙을 따릅니다.

- **같은 숫자:** 세 파일은 같은 자료로 만듭니다. Console은 완성된 파일을 다시 읽어 숫자나 ID가 다르면
  어떤 파일도 내보내지 않습니다.
- **빈 항목 표시:** 자료가 없는 항목은 0으로 쓰지 않고 이유와 함께 보여줍니다.
- **입력:** Contributor 이상은 조치의 담당과 기한을 정하고 완료했다고 보고할 수 있습니다. Azure 기록으로
  확인된 조치만 완료로 셉니다.
- **이름 가림:** 외부 공유용은 계정, 리소스, 구독, 주소를 번호로 바꿉니다. 가려야 할 이름이 파일에
  남아 있으면 내보내지 않습니다.
- **저장하지 않음:** 만든 파일은 만든 사람만 쓸 수 있도록 20분 동안 메모리에만 둡니다.
- **정기 메일:** 일정에 세 파일을 첨부할 수 있습니다. 예약 작업에는 로그인한 사람이 없으므로
  Console은 설치마다 Key Vault에 이미 들어 있는 임의 값 `FDAI_OPERATOR_CONTROL_TOKEN`을 관리 ID로 읽어
  사용합니다. 사람이 없는 요청이면 Core는 `x-fdai-purpose: scheduled-report` 헤더가 함께 있을 때만 이 값으로
  사례 읽기를 허용합니다. Console의 전달 기능은 이 값을 붙이지만 이 헤더는 붙이지 않습니다. 사례의 상세 기록
  조회와 입력에는 여전히 사람의 로그인이 필요합니다. Core가 거절하면 이유와 함께 보내지 않음으로 기록합니다.
- **외부 수신자:** 수신자의 메일 도메인이 로그인한 사람과 다르면 등록 화면이 이름 가림을 권합니다. 등록을
  막지는 않습니다.
- **떠난 사람이 만든 일정:** 만든 사람의 계정이 삭제됐거나 꺼진 것을 디렉터리에서 확인하면 목록에 표시합니다.
  사람이 일시정지하거나 삭제할 때까지 메일은 계속 나갑니다.

`console/`의 예전 브라우저 앱에는 [`widget-capabilities.json`](../../../rule-catalog/reports/widget-capabilities.json)의
위젯 38종을 그리는 렌더러가 남아 있지만, 이 앱이 호출하는 `/reports` 경로에 답하는 서비스가 없습니다.

### 측정된 카오스 결과 원본

Rust 버전에는 구현되지 않았습니다. 설계에서는 통제된 장애 주입이 끝난 뒤 나온 제한된 리포트만 가져와
각 결과를 `report_signal` 행으로 보관하며, 이를 Incident, 감사 항목, 실제 적용 결정으로 바꾸지 않습니다.
이 읽기를 위한 데이터베이스 보기 `operator_chaos_report_signal`은
있지만(`migrations/services/0158_branches__operator-service__versions__20260921_operator_chaos_report_read.sql`),
카오스 결과를 쓰거나 이 보기로 읽는 Rust 코드는 없습니다.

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

## Datasource 카탈로그

설계에서 정한 데이터 원본입니다. Rust에는 아직 하나도 없습니다. 각 원본은 읽기 전용, 비동기로 동작하며
검토된 읽기 코드 하나를 감쌉니다.

| 이름 | 읽는 대상 | 결과 예시 |
|------|-----------|-----------|
| `audit` | 감사 원장 | 행, 액션 종류·모드·행위자·상관관계별 개수, 시간별·일별 시계열 |
| `report_feed` | `report_signal` 테이블 | 행, 심각도·분류·종류·리소스별 개수, 리소스별 최신 항목 |
| `security_assessment` | 같은 피드의 보안 신호 | 요약 값, 컨트롤 상태, 권장 사항, CVE, 출처, 공백, 근거 |
| `metric` | 메트릭 공급자 | `group_by` 시계열, 합계, 백분위 |
| `log_query` | 로그 조회 공급자 | 행, 심각도별 개수, 패턴 묶음, 시간별 시계열 |
| `ontology` | 온톨로지 인스턴스와 작업 흐름 프로세스 | 객체, 연결, 프로세스 결과 |
| `static`, `noop` | 메모리 | 고정되거나 빈 결과(테스트용) |
| `callable` | 포크가 제공하는 함수 | 함수가 선언한 결과 |
| `filesystem_manifest` | 파일 경로 | 행과 개수. 경로의 `..`는 거부 |

`ontology` 데이터 원본은 위젯에 넘기기 전에 모든 객체 속성을 선언된 `access_scope`와
`purpose_binding`으로 걸러야 합니다. 기본값은 용도가 없는 `reader` 역할이므로 호출자 정보가 빠지면 더
적게 보여줍니다. 리포트 YAML, 조회 매개변수, 리포트 변수로는 이 역할을 높이거나 용도를 추가할 수
없습니다. 가려진 값에는 공용 자리 표시자를 사용합니다.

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
  적용하며, 보안 공지와 장애는 `medium` 아래로 내려가지 않습니다.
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

인코더 설계이며 Rust에는 아직 하나도 없습니다. Console의 PDF와 Excel 내보내기는 이와 별개의 코드입니다
([지금 Console이 보여주는 것](#지금-console이-보여주는-것) 참고).

| 이름 | Content-Type | 참고 |
|------|--------------|------|
| `json` | `application/json` | 화면이 쓰는 기준 계약이며 UTF-8 압축 형태 |
| `markdown` | `text/markdown; charset=utf-8` | 노트북 형태이며 셀의 HTML은 이스케이프 |
| `csv` | `text/csv; charset=utf-8` | 수식 주입에 안전하며 표를 펼쳐서 출력 |
| `html` | `text/html; charset=utf-8` | 독립된 `<article>` 조각 |
| `text` | `text/plain; charset=utf-8` | 터미널용 요약 |
| `ndjson` | `application/x-ndjson` | 헤더 한 줄과 위젯별 한 줄 |
| `xlsx`, `pptx` | Office Open XML | 파일 전용. 오류와 알 수 없음을 모두 남기고 셀을 조용히 줄이지 않음 |
| `prometheus` | `text/plain; version=0.0.4` | 선택 사항이며 스칼라와 시계열 위젯만 지원 |
| `pdf` | `application/pdf` | 선택 사항이며 기록된 값만 배치하고 자체 분석은 하지 않음 |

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

로더는 다음과 같이 동작합니다(Rust 버전에는 아직 없습니다).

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

Rust 버전에는 구현되지 않았습니다. Operator 서비스는 이 경로에 `404`를 반환합니다. 설계에는 하나의
접두사 아래 `GET` 경로 여덟 개가 있습니다.

| 라우트 | 용도 |
|--------|------|
| `GET /reports` | 모든 리포트 목록(id, 이름, 설명, 버전, 태그, 위젯 수, 선언된 변수) |
| `GET /reports/registry` | 연결된 데이터 원본, 위젯 유형, 형식 이름 |
| `GET /reports/formats` | 인코더 이름과 콘텐츠 유형 |
| `GET /reports/widget-types` | 등록된 위젯 유형 이름 |
| `GET /reports/datasources` | 등록된 데이터 원본 이름 |
| `GET /reports/health` | 엔진 진단 요약(개수와 구성) |
| `GET /reports/{id}` | 리포트 정의 전체 |
| `GET /reports/{id}/render?format=<name>&<vars>` | 렌더링된 결과 |

모든 경로는 reader 역할을 확인하고, 데이터 원본을 조회하기 전에 형식 이름과 변수를 검증합니다. 없는
리포트에는 `404`, 알 수 없는 형식이나 변수에는 `400`을 반환합니다.

## 포크 확장 방법

포크는 네 지점에서 엔진을 확장합니다. 리포트용 YAML 파일을 추가하거나, `ReportDataSource`를
등록하거나, `WidgetBuilder`와 그에 맞는 렌더러를 등록하거나, `FormatEncoder`를 등록합니다. 아직 Rust에는
이런 등록 지점이 없습니다. 지금 새 리포트를 추가하려면
[지금 Console이 보여주는 것](#지금-console이-보여주는-것)에 나온 Console 파일을 바꿔야 합니다.

## 안전과 불변조건

구현할 때 다음 규칙을 지켜야 합니다.

- **읽기 전용.** 이 표면의 어떤 경로나 위젯 유형도 상태를 바꾸지 않습니다
  ([app-shape.instructions.md § Anti-Patterns](../../../.github/instructions/app-shape.instructions.md#anti-patterns-avoid)).
- **기본은 차단.** 선언되지 않았거나 허용 목록에 없는 변수는 데이터 원본을 조회하기 전에 거부합니다.
  알 수 없는 위젯 유형이나 데이터 원본을 쓴 YAML은 읽을 때 거부합니다.
- **실패한 위젯 하나는 위젯 하나로 끝납니다.** 나머지 리포트는 그대로 그립니다.
- **작업량 제한.** 위젯마다 시간 제한이 있고, 파일 크기, 파일과 위젯 수, 오류 메시지 길이에 상한을
  둡니다.
- **안전한 출력.** 수식 문자로 시작하는 CSV 셀에는 접두사를 붙이고, Markdown과 HTML 셀은 이스케이프하며,
  이미지는 HTTPS로 받는 래스터 형식만 허용하고, 리포트 id는 엄격한 패턴을 따릅니다.
- **유한한 숫자.** `NaN`이나 무한대 값은 JSON 출력, 차트 눈금, 정렬 순서에 들어가지 않습니다.
- **정확한 시간과 구조.** 시각은 UTC로 비교하고, epoch 숫자는 숫자로 정렬하며, flame graph의 순환은
  리포트 전체를 깨뜨리는 대신 제외합니다.

## 구현 상태

### 구현 범위

| 영역 | 상태 | 현재 파일 | 참고 |
|------|------|-----------|------|
| 리포트 카탈로그와 스키마 | in-progress | `rule-catalog/reports/`; `rule-catalog/reports/schema/report.schema.json` | YAML 리포트 6개가 들어 있습니다. 이를 읽는 Rust 코드는 없습니다. |
| 엔진, 레지스트리, 위젯, 데이터 원본, 형식 | not-started | 없음 | Rust 버전에는 구현되지 않았습니다. |
| Operator 리포트 경로 | not-started | 없음 | `/reports`는 `404`를 반환합니다. |
| Console 리포트, PDF와 Excel 내보내기, 리포트 메일 | implemented | [지금 Console이 보여주는 것](#지금-console이-보여주는-것)의 파일 | 고정된 리포트 4개가 PostgreSQL을 읽습니다. YAML 카탈로그는 쓰지 않습니다. |
| Azure Service Health 리포트 신호 | implemented | `services_rs/core-control-plane/src/service_health_report_signals.rs`와 테스트 | 기본값은 꺼짐입니다. 저장된 신호를 읽는 리포트가 없고 실제 Azure 확인 기록도 없습니다. |
| 측정된 카오스 결과, Incident RCA 문서, WARA Office 파일 | not-started | 없음 | Rust 버전에는 구현되지 않았습니다. |

### 구현 이력

제거된 Python 구현을 포함한 날짜별 이력은
[구현 원장](../../roadmap-implementation/interfaces/reporting-subsystem.md)에 있습니다.

### 남은 작업

- [ ] YAML 엔진이 여전히 필요한지 결정합니다. 필요하다면 로더, 레지스트리, 렌더링 경로를 만들고 Console
  리포트를 그 위로 옮깁니다. 필요 없다면 `rule-catalog/reports/`를 제거합니다.
- [ ] 배포된 환경에서 Service Health 신호(`FDAI_SERVICE_HEALTH_SIGNALS_ENABLED=1`)의 이벤트 신호, 하루 한 번
  재확인, `source_gap` 표시를 확인한 기록을 남기고, `service_health` 신호를 읽는 리포트를 추가합니다(이슈 3003).
- [ ] 측정된 카오스 결과를 가져오는 기능을 구현합니다. 열린 항목은
  [recovery-and-chaos-enforcement](../../roadmap-implementation/decisioning/recovery-and-chaos-enforcement.md#remaining-work)에
  있습니다.

## 관련 문서

- [operator-console-ko.md](operator-console-ko.md) - 이 리포트가 표시되는 읽기 표면입니다.
- [project-structure-ko.md](../architecture/project-structure-ko.md) - 크레이트와 의존 규칙입니다.
