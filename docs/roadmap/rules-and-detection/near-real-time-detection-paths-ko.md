---
title: Near-real-time detection paths
translation_of: near-real-time-detection-paths.md
translation_source_sha: aceabf28e58673c3610048854def256bcd3eb9d2
translation_revised: 2026-12-31
---

# 근실시간 감지 경로

이벤트로 도착하는 신호(KubeEvents, Activity Log 등)는 이미 서브초에
처리되지만, **샘플 메트릭 경로에서 지연이 살아있음**. 이 문서는 이 리포가
지원하는 모든 push / pull 경로를 열거해서 포크가 자기 비용·지연 예산에
맞는 조합을 고를 수 있게 합니다. 업스트림은 분석 작업을 선언하고 라우팅된 메트릭
프로바이더를 제공하지만, 루트 Terraform 스택에는 이 작업의 실행기가 없어
`analyzer_tick_cron_expression`은 빈 값만 허용합니다. 더 빠른 push 경로는 Terraform 및 조립 경계를 통해 계속 명시적으로 선택합니다.

> **상태 (2026-12-29):** Rust Core는 [현재 동작하는 경로](#현재-동작하는-경로)로 탐지합니다.
> `RoutedMetricProvider`, 진단 Event Hub 소비자(`FDAI_DIAGNOSTIC_*`), `detection.resource_availability`
> 정책, 분석 작업과 증적, `alert_rule_authoring_cli`, `/webhook/azure-monitor` 경로는 Rust에 아직
> 없습니다. 이 문서가 이것들을 설명하는 부분은 Python 버전이자 다시 만들 설계입니다.

## 현재 동작하는 경로

| 경로 | 주기 또는 속도 | 위치 |
|------|----------------|------|
| Azure Resource Graph 변경과 인벤토리 | 기본값은 변경 30초, 인벤토리 60초 (`FDAI_AZURE_FAST_OBSERVE_INTERVAL_SECS`, `FDAI_AZURE_INVENTORY_SYNC_INTERVAL_SECS`) | [`azure_inventory_observer`](../../../services_rs/core-control-plane/src/azure_inventory_observer/mod.rs) |
| 리소스의 실행 상태와 실패한 배포 | 기본값 15초 (`FDAI_AZURE_STATE_OBSERVE_INTERVAL_SECS`), 모든 구독을 질의 한 번으로 읽음. 상태가 바뀌는 중이면 최대 3분 동안 5초마다 읽음. 3분 동안 읽지 못한 상태는 콘솔에 수집 지연으로 표시 | [`state_watch.rs`](../../../services_rs/core-control-plane/src/azure_inventory_observer/state_watch.rs) |
| Activity Log와 Log Analytics 신호 | 기본값 60초 (`FDAI_LOG_OBSERVER_INTERVAL_SECS`)에 Azure의 게시 지연이 더해짐 | [`azure_log_observer.rs`](../../../services_rs/core-control-plane/src/azure_log_observer.rs) |
| 필수 보안 점검 | 세 가지 주기이며 가장 빠른 주기는 5분. Event Hub는 선택 사항 | [필수 보안 모니터링](mandatory-security-monitoring-ko.md) |
| Event Grid, 액션 그룹, 파이프라인, OTLP 메트릭의 push | 배포에서 보내는 쪽을 연결하면 도착 즉시 | [`realtime_event_ingress.rs`](../../../services_rs/core-control-plane/src/realtime_event_ingress.rs) |

Core는 변경 기록을 어디까지 읽고 저장했는지를 구독별로 기억합니다. 다음 조회는 그 시각보다 20분
앞에서 시작하므로, 수집 간격이 길거나 조회가 실패하거나 Core가 멈췄다 켜져도 빈 구간이 없습니다.
Azure는 이 기록을 14일 동안 보관하므로, 그보다 오래 멈추면 더 오래된 변경은 읽을 수 없습니다. 같은
변경은 처음 읽을 때만 알림을 만듭니다. 새 설치는 최근 20분부터 시작합니다. Activity Log도 같은
방식으로 30분씩 겹쳐 읽으며, Azure가 90일 동안 보관합니다. 필수 보안 점검은 Activity Log를 멈춘
시점부터 따로 읽습니다.

Activity Log를 20분 넘게 읽지 못한 뒤 보낼 알림이 세 건보다 많으면 모두 따로 보내지 않습니다.
위험이 가장 큰 알림은 작업 종류와 실행한 사람별로 최근 한 건씩, 열 건까지 따로 보냅니다. 나머지는
"FDAI가 멈춘 동안 생긴 일" 메시지 하나로 묶고, 하나하나는 콘솔의 실시간 모니터링에서 볼 수 있습니다.
이미 끝난 장애는 이 메시지에만 나옵니다. 아주 오래 멈췄으면 여러 번에 나누어 읽으므로, 읽은
구간마다 이 메시지를 하나씩 보냅니다.

이 상태가 없던 버전에서 업데이트한 뒤의 첫 읽기는 이전 버전이 이미 읽은 몇 분을 다시 읽습니다. 같은
사건의 알림이 남긴 모든 전달 기록에서 채널이 받은 것으로 확인되면 다시 보내지 않습니다. 이전 버전의
알림 기록에만 있는 알림은 실제로 도착했는지 알 수 없으므로, 이미 알렸을 수 있다고 적어 다시 보냅니다.
이런 알림이 세 건을 넘으면 메시지 하나로 묶습니다.

알림은 상황을 알릴 뿐이며 승인을 기다리지 않습니다. 사람의 승인을 기다리는 요청은 승인 요청 화면에
있고, 에이전트나 운영자가 하나씩 만듭니다. Core는 알림마다 `operator-state:realtime-alert:` 아래에 기록
하나를 두며, 30일 동안 최대 5,000건을 보관합니다. 이전 버전은 모든 알림을
`operator-state:inbox:realtime-alerts` 기록 하나에 모았습니다. Core는 이 기록을 읽기만 하고 더는 바꾸지
않습니다. 저장된 알림이 따로 없는 기록은
[Console 알림함](../interfaces/console-web-notifications-ko.md#console-알림함)에서 볼 수 있습니다.

Core는 다음 주소로 push를 받습니다. 모든 호출자는 Entra ID 토큰이 필요합니다. Contributor, Approver,
Owner이거나, Azure용 두 주소에서는 `FDAI_EVENTGRID_AAD_APP_ID` 또는 `FDAI_EVENTGRID_AAD_OBJECT_ID`에
지정한 ID여야 합니다.

- `/api/v1/ingress/azure-monitor-alert`는 Common Alert Schema를 받습니다. 경보 규칙과 그 규칙이 나누는
  차원마다, 경보가 지정한 리소스별로 알림이 따로 있습니다. Azure가 `Resolved`를 보내면 그 알림이
  끝납니다. 리소스가 없는 경보는 구독에 대한 알림이 됩니다.
- `/api/v1/ingress/azure-eventgrid`는 리소스 이벤트를 받습니다. 실패하거나 취소된 시도는 바꾼 것이 없어
  알림을 만들지 않지만, 에이전트는 계속 셉니다. 필수 보안 점검이 판정하는 변경은 여기서 두 번째 알림을
  만들지 않습니다.
- `/api/v1/ingress/events`와 `/api/v1/ingress/otlp-metrics`는 직접 만든 송신기의 이벤트와 메트릭을
  받습니다. 이벤트 256개나 메트릭 512개를 넘는 묶음은 HTTP 413으로 거부하며 아무것도 저장하지 않습니다.

같은 ID로 다시 도착한 이벤트는 한 번만 셉니다. 어떤 push도 작업 실행 권한을 주지 않습니다.
[`azure-eventgrid-50sub-onboarding.sh`](../../../deploy_rs/azure-eventgrid-50sub-onboarding.sh)로 구독을
연결하며, `--apply`를 지정할 때만 Azure를 바꿉니다. 실제 Azure에서의 전달은 아직 확인하지 않았습니다.

## 발견된 문제 수명 주기와 사용자 알림

리소스 가용성, 호스트 CPU, Kubernetes 수명 주기 및 상태 감지기는 근거에 기반한 읽기 전용
생산자로 유지합니다. 리소스 이름, 누락된 샘플, 오래된 스냅샷이나 운영자의 발화만으로 장애,
원인 또는 복구를 확정하지 않습니다. 기대 상태 정책, 점검 의도, 정확한 리소스 및 Pod 식별자,
원본 범위와 관측 시각을 명시적으로 유지합니다. 일상적인 정상 관측은 새 Finding이 아닙니다.
새 기능은 복구 작업 실행 권한을 부여하지 않습니다.

게시된 분석기 관측은 논리 리소스 종류, Resource 식별자와 시그널을 키로 파생된 현재 Finding
색인도 유지합니다. 버전을 비교한 원자적 갱신으로 오래되거나 상충하는 갱신을 차단합니다.
현재 Finding은 보존 한도가 있는 과거 증적 때문에 제거되지 않습니다. 알림 버전은 새 Finding,
재발, 중요도 상승이나 검증된 복구에서만 바뀝니다. 반복 관측은 새 알림 없이 최신성만 갱신합니다.
누락되거나 실패한 관측은 Finding을 닫지 않으며, 복구에는 이전 Finding과 연결된 새로운 정상
관측 근거가 필요합니다.

Operator는 기존 Reader 권한 경계로 페이지 단위의 인증된 읽기 전용 프로젝션을 제공합니다.
보존된 모든 행은 개수와 이어 읽기로 집계하며, 한도 때문에 활성 Finding을 조용히 누락하지
않습니다. Console은 이 프로젝션으로 전경 알림함과 일시적인 알림을 표시하고, 백그라운드에서는
선택하고 검증한 브라우저 수신기를 사용합니다. 브라우저 알림 본문은 일반 문구로 유지합니다.
클릭하면 감지 준비 상태에서 해당 Finding을 엽니다. 클라이언트 증적은 편의 채널의 근거이며
Core 전달 확인이나 실행 권한을 충족하지 않습니다.

| 경계 검토 | 필요한 보완 |
|-----------|-------------|
| ARG 변경을 장애로 오해할 수 있음 | 정확한 리소스의 최신 정보를 읽고 선언된 기대 상태를 평가하며, 알 수 없거나 계획된 상태를 구분함 |
| Pod 삭제나 카운터 초기화를 재시작으로 오해할 수 있음 | 불변 Pod UID, 소유자, 종료 및 상태, 보존 이력과 복구 근거를 연결함 |
| 반복 분석이나 재연결이 알림을 중복 생성할 수 있음 | 게시 시간 구간의 식별자와 별개로 안정적인 Finding 식별자와 알림 버전을 유지함 |
| 보존 한도나 불완전한 근거가 활성 장애를 지울 수 있음 | 현재 상태와 한도가 있는 이력을 분리하고 부재로 복구를 추론하지 않음 |
| 프런트엔드 전달이 Incident 또는 실행 권한을 뜻하는 것으로 보일 수 있음 | 읽기 전용 Finding 프로젝션과 닫힌 형식의 근거 링크를 사용하고 Incident 전환과 작업 실행을 바꾸지 않음 |

이는 구현 계약이지 실시간 지연을 보장하는 주장이 아닙니다. 집중 테스트 데이터와 로컬 브라우저
검사만으로 배포 환경의 Azure 또는 Kubernetes 관측 연결이 사용 가능하다고 판단하지 않습니다.

### 가용성 관측 구성

Runtime Settings에서 Owner가 관리하는 `detection.resource_availability` 정책을 사용합니다.
논리 Resource 식별자와 기대 상태를 선언하기 전까지 기본값은 비활성입니다. 예를 들면 다음과 같습니다.

```json
{
  "enabled": true,
  "resource_types": ["compute.vm"],
  "max_age_seconds": 300,
  "resources": {
    "resource:example": {
      "resource_type": "compute.vm",
      "reference": "policy:expected-running",
      "expected_state": "running",
      "planned_stops": []
    }
  }
}
```

예제 식별자를 설치 환경의 논리 Resource 식별자로 바꿉니다. ARM ID는 사용하지 않습니다.
계획된 중지에는 범위가 정해진 `since`/`until` 시각과 불투명한 점검 또는 변경 참조를 지정합니다.
Operator 경계와 Core가 동일한 순수 검증 함수를 사용하며, 기존 Owner 권한, 버전 비교와 감사
검사를 유지합니다. 기대 상태를 모르거나 인벤토리가 오래되거나 출처를 사용할 수 없으면 이를
명시적으로 표시하며 장애나 복구로 바꾸지 않습니다.

VM과 VMSS CPU를 기본 분석기 매핑에 포함합니다. VMSS CPU는 상위 리소스의 집계이며 개별
인스턴스 진단은 아닙니다. 임계치 정책을 선언했다고 특정 시간 동안 CPU가 계속 높았음을 보장하지는
않습니다. 같은 종류의 리소스를 분석하는 감지기들은 결과와 오류를 각각 유지합니다. CPU 출처가
없더라도 가용성을 직접 관측한 Finding은 사라지지 않습니다.

가용성만 감지하는 Web App, Function, Container App, Kubernetes 노드 풀은 활성 정책에
정확한 논리 리소스를 지정한 경우에만 자동 검색 대상에 포함합니다. 인벤토리의 식별자, 범위,
세대와 상태 근거에 대한 적합성 검사는 유지합니다. Metrics 또는 Logs 출처가 없으면 메트릭
감지기만 보류하고 인벤토리 기반 가용성 감지기는 실행합니다. 명시적으로 구성한 기존 메트릭
대상의 적합성 검사 동작은 유지합니다.

자동 복구 판정은 형식이 정해진 호스트 CPU, 리소스 가용성과 여섯 가지 Pod 상태 평가기에
연결합니다. AKS 노드 CPU와 MySQL CPU를 비롯한 기존 일반 임계치 Finding은 독립적으로 관측한
형식화된 복구 근거가 없으면 활성 상태로 유지합니다. 메트릭 응답이 비어 있다는 이유로 닫지 않습니다.

Pod 연결은 운영용 Inventory Job 구성, 인벤토리 읽기 DSN, 범위가 지정된 Kubernetes 인증,
관계 카탈로그와 수명 주기 이력을 재사용합니다. 한 분석 주기에서 Pod 대상들이 동일한 클러스터
및 세대의 불변 스냅샷과 이력 커서를 공유합니다. 정확한 UID의 Event 조회는 하나로 묶으며,
실패한 요청을 정상인 빈 관측으로 재시도하지 않습니다. 정식 `kubernetes.pod` 대상에는 ARM 메트릭
별칭이 필요하지 않습니다. 상태 Finding은 CrashLoopBackOff, 명시적인 OOM 종료, 비정상 종료,
프로브 실패, 실패 단계와 준비되지 않은 상태를 다룹니다. 종료 코드 137만으로 OOM을 확정하지
않으며, 완료된 롤아웃을 원인 불명의 장애로 간주하지 않습니다. 현재 인벤토리만으로 이미 사라진
Pod를 복원할 수 없으며, 필요한 독립 이력이 없으면 UID가 다른 Pod 교체와 완전한 복구는 부분
판정으로 유지합니다.

재시작이나 교체를 새로 관측했다면 이미 복구가 검증됐더라도 Finding으로 남깁니다. 일상적인
정상 샘플은 Finding을 만들지 않습니다. 복구에는 별도 게시 식별자를 사용하며 Incident 후보를
만들지 않습니다. 현재 상태를 바꾸기 전에 이전 Finding의 정확한 버전이 일치하는지 검사합니다.
ARG 변경은 최신성 힌트로 유지하며 평가 전에 현재 상태를 다시 읽습니다. 지연을 설명할 때는
공급자의 게시 지연, 분석 주기와 Console의 15초 조회 간격을 함께 고려합니다.

## 지연 요약

| 경로 | 종단 간 지연 | 배선 | 형태 |
|------|-----------------|------|------|
| Event-driven Kafka (KubeEvents, Activity Log, forwarded 진단) | **Kafka 수신 후 보통 서브초**; 출처 emission/forwarding 지연은 별도 | `FDAI_START_CONSUMER=1` 이면 소비자 on | push |
| AKS Managed Prometheus (`RoutedMetricProvider` 경로 #1) | **~15~60s** | `FDAI_PROMETHEUS_ENDPOINT` | pull (틱) |
| Diagnostic Setting -> Event 허브 -> Kafka | **~15~60s** | [`modules/observability/diagnostic-eventhub-route`](../../../infra/modules/observability/diagnostic-eventhub-route/main.tf) | **push (스트림)** |
| 메트릭 경보 Rule -> 액션 그룹 -> 웹훅 | **~30~90s** | [`modules/observability/metric-alert-rules`](../../../infra/modules/observability/metric-alert-rules/main.tf) | **push (웹훅)** |
| Azure Monitor Metrics REST API (`RoutedMetricProvider` 경로 #2) | **~1~3분** | `FDAI_MONITOR_WORKSPACE_ID` 세트되면 자동 | pull (틱) |
| Azure Monitor Logs KQL (`RoutedMetricProvider` 경로 #3) | **~2~5분** | `FDAI_MONITOR_WORKSPACE_ID` 세트되면 자동 | pull (틱) |

세 개의 `RoutedMetricProvider` 경로는 해당 env-var가 공급되면
[`wire_azure_container`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/services_rs/core-control-plane/src/migrated/fdai/composition/wire_azure.rs)가
자동으로 조립함 -
[`infra/README.md § Opt-in variables`](../../../infra/README.md#metric-analyzer-tick-and-prometheus)
참조. 두 push 경로는 포크가 리소스별로 인스턴스화하는 Terraform 모듈;
여러 경로가 하나의 공급자 중립 메트릭 이름을 공유하면 선택적 프로바이더 호환성 검사가
dispatch 전에 정확한 조회 대상을 수락하는 첫 경로를 선택합니다. Metrics API 경로는 이 경계를
사용해 VM `Percentage CPU`를 제공하며, 다른 리소스 유형을 지원하는 경로에서 같은 메트릭을
가져오지 않습니다. dispatch 이후 프로바이더 오류는 fallback을 시작하지 않습니다.
명시적으로 배선하지 않으면 업스트림에선 아무것도 안 돌아감.

## Push 경로 #1 - 메트릭 경보 Rule -> 웹훅 (~30~90s)

![Push 경로 #1 - 메트릭 경보 Rule -> 웹훅 (~30~90s). 주요 단계는 Azure Resource, Azure Monitor Metrics store, Metric Alert Rule, Action Group webhook receiver, FDAI /webhook/azure-monitor, normalize_common_alert_schema, ingest topic 의 Event, trust-router + risk-gate입니다.](../../diagrams/generated/fdai-roadmap-rules-and-detection-near-real-time-detection-paths-01.ko.svg)

**언제 고를까**: 포크가 소수의 잘 알려진 알람을 자율 액션에 1:1로
매핑하고 싶을 때 ("MySQL CPU 5분간 90% 초과 -> change-safety 인시던트
발화"). 룰 + 임계값은 Azure에 살고, 새 알람마다 Terraform 편집이
필요하지만 FDAI 쪽은 정적.

**Seams**

- [정규화기](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/crates/contracts/fdai-contracts/src/migrated/azure_monitor.rs) -
  Common Alert Schema -> `Event`. 서비스 간 공유 계약이며 fired /
  resolved / malformed 페이로드에 대한 단위 테스트.
- 웹훅 경로 (Python 버전이며, 지금은 Core가 `/api/v1/ingress/azure-monitor-alert`를 제공) -
  Starlette `POST /webhook/azure-monitor`. HMAC-SHA256 검증, 256 KiB 본문 상한,
  영속 제안 outbox 및 정규화된 Resource id를 키로 사용하는 유입 토픽 직접 게시를 제공합니다.
- [Terraform 모듈](../../../infra/modules/observability/metric-alert-rules/main.tf) -
  재사용 가능한 메트릭 경보 룰; 포크가 (리소스, 메트릭) 페어마다 하나씩 인스턴스화.

**배포 패턴**

```hcl
module "aks_cpu_alert" {
  source               = "../../modules/observability/metric-alert-rules"
  name                 = "alert-aks-cpu-over-80"
  resource_group_name  = var.resource_group_name
  scopes               = [module.aks.id]
  description          = "AKS node CPU sustained above 80 percent"
  severity             = 2
  metric_namespace     = "Microsoft.ContainerService/managedClusters"
  metric_name          = "node_cpu_usage_percentage"
  aggregation          = "Average"
  operator             = "GreaterThan"
  threshold            = 80
  action_group_ids     = [module.alert_action_group.id]
  tags                 = local.tags
}
```

Rust 주소를 쓰려면 액션 그룹의 웹훅 수신기에서 Entra ID 인증을 켜고, 그때 Azure가 사용하는 ID를
`FDAI_EVENTGRID_AAD_OBJECT_ID`에 지정합니다. 이 주소는 고정 토큰을 받지 않습니다.

## Push 경로 #2 - Diagnostic Setting -> Event 허브 -> Kafka (~15~60s)

![Push 경로 #2 - Diagnostic Setting -> Event 허브 -> Kafka (~15~60s). 주요 단계는 Azure Resource, Diagnostic Setting, Azure Event Hub, FDAI Kafka consumer, normalize_diagnostic_records, ingest topic 의 Event, trust-router + risk-gate입니다.](../../diagrams/generated/fdai-roadmap-rules-and-detection-near-real-time-detection-paths-02.ko.svg)

**언제 고를까**: 포크가 FDAI 안에서 중앙 집중식으로 임계값 권한을
가지고 싶고, 리소스당 여러 메트릭에 대해 낮은 지연을 원하며, 경로 #1의
per-alert-rule Terraform 반복 작업을 피하고 싶을 때. 리소스당 진단
설정 하나가 해당 리소스가 발행하는 모든 네이티브 메트릭을 커버;
포크의 `DiagnosticNormalizerOptions.metric_whitelist`가 어떤 것을 실제
이벤트로 전환할지 고름.

**Seams**

- [정규화기](../../../crates/adapters/fdai-adapter-cloud/src/) -
  진단 AllMetrics 배치 -> 튜플 of `Event`. Pure 함수,
  형태 mismatch에 실패 시 차단, whitelist miss는 조용히 건너뜀해서
  firehose가 틱을 저하시키지 않음.
- [Terraform 모듈](../../../infra/modules/observability/diagnostic-eventhub-route/main.tf) -
  대상 리소스에 Diagnostic Setting을 첨부하고 포크의 Event 허브로
  경로. 메트릭 / 로그 category는 명시적 선택.
- [런타임 브리지](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/services_rs/core-control-plane/src/migrated/fdai/delivery/azure/diagnostic_event_ingest.rs)는
  `FDAI_DIAGNOSTIC_KAFKA_BOOTSTRAP_SERVERS`, `FDAI_DIAGNOSTIC_TOPIC`,
  `FDAI_DIAGNOSTIC_METRIC_WHITELIST_JSON`을 함께 제공하면 earliest offset 전용 Kafka 전송을
  만듭니다. 형식이 잘못된 일치 기록은 원본 DLQ로 보내고, 허용 목록 밖의 메트릭은 무시하며,
  유효한 기록은 작업 권한 없이 일반 유입 토픽에 게시합니다.

## Pull 기준선 - 분석 작업 + `RoutedMetricProvider`

모든 포크가 사용할 수 있는 프로바이더 라우팅
([observability-and-detection-ko.md](observability-and-detection-ko.md)
참조).
[analyzer 틱 작업](../../../infra/modules/compute/container-apps/analyzer_tick_job.tf)은
Terraform에 선언되어 있지만 `python -m fdai.delivery.analyzer_tick_cli` 실행기가 제거되었고 FDAI
이미지에는 Python이 없으므로, 현재는 실행 가능한 기준선이 아닙니다. 관리되는 실제 지연 근거는 아직 남아 있습니다. `MetricProvider` 조립은
([Prom > Metrics API > Logs](../architecture/csp-neutrality-ko.md)) 사이를 계속 라우팅합니다.

`analyzer_tick_cron_expression`의 기본값은 빈 값이며 다른 값은 plan 단계에서 차단됩니다.
작업 설계에서는 배포가 변환 결과 데이터베이스를 연결한 경우 빈 대상 목록을 영속 인벤토리
변환 결과로 대체하고, 읽을 수 없는 변환 결과에는 틱을 실패시켜 관측 범위를 조용히 좁히지 않고
작업이 재시도하게 합니다.

각 점검 결과는 추적 상태에 범위가 제한된 증적도 기록합니다. 증적은 리소스, 관찰된 이벤트
시간, 현재 상태, 근거 완전성, 게시 결과, 복구 상태 및 불투명한 근거 참조를 서로 분리합니다.
`cause_claim_supported`와 `execution_authority`는 모두 `false`로 고정합니다. 인증된 Operator
API는 Console에 전달하기 전에 멱등성 키와 리소스별로 증적을 그룹화합니다. 따라서 브라우저는
수명 주기 간선을 추론하지 않고 서버가 작성한 현재 평가와 보존 이력을 표시합니다. 중복 전달은
억제된 게시 시도로 표시하며 불완전, 충돌 및 누락 근거를 서로 다른 상태로 유지합니다. 증적
신원은 변경할 수 없습니다. 다른 수명 주기 근거로 재생하면 이력을 덮어쓰지 않고 실패합니다.
한 틱보다 오래 지속되는 점검 결과는 같은 윈도 버킷 신원을 유지합니다. 따라서 같은 결과를 다시
기록하는 이후 틱은 멱등한 no-op이며 첫 관측을 보존합니다. 그 결과 감지 지연은 점검 결과의
경과 시간이 아니라 감지 측정값으로 남습니다.

### 리소스 감지 커버리지

모든 분석기 실행은 현재 제공되는 다섯 가지 리소스 유형의 범위가 제한된 읽기 전용 커버리지를
기록합니다. 대상은 API gateway, Kubernetes cluster, LLM endpoint, MySQL server 및
Application Gateway입니다. 대상 선택 단계부터 정규 온톨로지 `resource_type`을 분석기 종류와
함께 전달하므로 구현 이름에서 리소스 유형을 역추정하지 않습니다. 실행 증적은 다음을 구분합니다.

- 인벤토리 후보, 선택된 대상, 실제 평가를 마친 대상 및 보류된 후보
- 발견 사항 없이 평가를 마친 대상과 발견 사항이 있는 대상
- 분석기 오류와 지원되지 않는 대상, 발견 사항별 정확한 게시 결과
- 리소스 유형별 수치와 범위가 제한된 선택 대상별 행

후보는 선택과 보류의 합, 선택 수는 보존된 리소스 행 수와 같아야 하며 전체 수치는 리소스 유형별
및 리소스별 수치와 일치해야 합니다. 발견 사항 게시 상태는 게시됨, 중복 억제, 불확실, 조정 대기,
실패를 포함한 기존 상태를 그대로 유지합니다. 발견 사항이 없는 성공한 분석은
`evaluated_no_finding`만 의미합니다. 리소스 정상, 탐지기 준비, 복구 또는 실행 권한을 뜻하지
않습니다. 커버리지 섹션은 원인 주장과 실행 권한을 모두 `false`로 고정합니다.

보류된 각 리소스 유형은 오래되거나 사용할 수 없거나 검증되지 않은 상태 근거, 선택 한도, 중복
후보와 같이 선택하지 않은 이유도 기록합니다. 선택된 리소스 행은 프로바이더 예외 원문 대신 범위가
제한된 오류 코드를 사용합니다. 선택된 리소스와 연결할 수 없는 게시 및 증적 저장 실패는 귀속되지
않은 오류로 명시합니다. 인벤토리에 같은 ID가 여러 번 있어도 한 번만 선택합니다.

분석기 실행 증적 `1.3.0`은 커버리지 스키마 `1.1.0`을 포함합니다. Operator 경계는 커버리지
스키마 `1.0.0`도 허용하며 누락된 보류 및 오류 세부 정보를 `legacy_unspecified`로 표시합니다.
커버리지를 도입하기 전의 분석기 실행 증적은 불완전한 데이터에서 재구성하지 않고 해당 섹션만
사용 불가로 표시합니다. 최신 시도와 최근 성공한 분석기 실행은 시각과 수치를 별도로 유지합니다.
보존된 발견 사항 증적은 자체 불변 ID가 달리 증명하지 않는 한 여러 실행에 걸친 이력이므로 Console은
과거 발견 사항을 최신 실행에 귀속하지 않습니다.

### Kubernetes 준비도 확장

6차원 `DetectionReadinessSnapshot`은 Kubernetes 전용 권한 상한 확장으로 유지합니다. 차원은 발견,
수집기 구성, 최근 텔레메트리, 탐지기 연결, 이전 파이프라인 연속성 및 작업 거버넌스입니다.
Heimdall은 완전한 통과만 축약하고, Muninn은 가장 최신 스냅샷을 보존하며, Saga는 전환을 감사하고,
Forseti는 이후 권한을 낮출 수 있습니다. 누락되거나 오래되었거나 사용할 수 없거나 권한이 없는
근거는 준비 완료가 되지 않으며, 완전한 스냅샷도 처음에는 `shadow` 상한을 유지합니다.

현재 6개의 `detection.readiness.observed` 레코드를 게시할 운영 분석기 작업이 없습니다. 검토된
기계식 생산자가 연결되기 전까지 이 확장은 분석기 성공에서 추론하지 않고 실제 커버리지에서 사용
불가로 표시합니다. 기존 테스트는 축약기와 에이전트 흐름만 증명합니다. Kubernetes Pod 재시작,
교체 및 복구 이력은 또 다른 선택형 Kubernetes 세부 정보이며 범용 커버리지 및 준비도와 분리합니다.

## 조합 규칙

- **모든 push 정규화기는 별개의 `event_type`을 발행**해서 trust
  라우터 (와 다운스트림 대시보드)가 분명하게 필터 가능:
  `azure.metric_alert.fired`, `azure.metric_alert.resolved`,
  `azure.metric_sample`.
- **모든 발행 이벤트는 기본값이 `Mode.SHADOW`**. 첫 배선에서 실제 운영 push
  신호에 자동 실행되지 않고, `Mode.ENFORCE`로의 전환은 분리된
  검토를 거친 명시적 변경.
- **멱등성 키는 소스 이벤트마다 결정적**. 경보 정규화기는
  `alertId + monitorCondition + firedDateTime`으로 접기; 진단
  정규화기는 `resourceId + metricName + timeStamp`로 접기. 액션
  그룹 재전송이나 Event Hubs at-least-once 의미 규칙으로 인한 재-delivery도
  중복 처리 안 함.
- **상관관계 id는 series당 / 룰당 접기**. 한 경보 룰의 모든
  fire / resolved 쌍은 하나의 상관관계 id (`azure_alert:<alertId>`)를
  공유; `(resource, metric)` series의 모든 샘플도 하나의 상관관계
  id (`azure_metric_stream:<resource>:<metric>`)를 공유. trust 라우터는
  그룹화 키로 전달하고 인시던트 수명 주기 소비자가 상태 전이를 별도로 결정합니다.

## 포크 픽 가이드

| 포크 프로파일 | 권장 조합 |
|---------------|-----------|
| 첫 배포, 일반 AKS | Pull 기준선만 (Prom + Metrics API + Logs). Push 배선 없음. |
| 큐레이션된 경보 카탈로그를 가진 prod | Pull 기준선 + 포크가 신경 쓰는 경보들에 대해 push 경로 #1. |
| FDAI 안에 메트릭 권한이 무거운 prod | Pull 기준선 + 가장 중요한 리소스들에 push 경로 #2; push #1는 피함. |
| Event Hubs 비용 엄격 상한 | Push 경로 #1만 (범위가 제한된 양) + pull 기준선. |

어느 조합도 업스트림 코어 변경을 요구하지 않지만 포크의 Terraform/조립 연결이
필요하고 경로 #1은 인증 브리지도 필요합니다.
## 아직 배송 안 됨

- **맨 위 상태 설명에서 Rust에 아직 없다고 한 모든 항목.**

관리형 경보 규칙 작성 파이프라인은 Python 버전에서 push 전송과 별도로 제공했습니다. 배포는 검토된 정적
임계값 경보를
[`rule-catalog/metric-alerts/`](../../../rule-catalog/metric-alerts/README.md)에 나열하고,
`alert_rule_authoring_cli` 생성기는 이를 경로 #1 Terraform 모듈의 입력으로 만듭니다. 각
항목은 검토된 Azure Monitor Metrics API 템플릿 카탈로그의 CSP 중립 메트릭, 정적 비교, Azure가
지원하는 평가 구간과 주기를 지정합니다. 생성기는 전부 아니면 전무 방식으로 동작합니다. 알 수 없는
메트릭, 차원 필터나 배포 범위가 필요한 템플릿, 누락되거나 충돌하는 리소스 유형, 지원하지 않는
비교를 거부하며, 하나라도 거부되면 아무것도 쓰지 않습니다. 출력에는 콘텐츠 다이제스트가 있어
같은 카탈로그는 항상 같은 바이트를 만듭니다. 업스트림 카탈로그에는 항목이 없으며, 생성된 모든
경보는 탐지, 승인, 실행 권한 없이 shadow 모드 Event로만 FDAI에 도달합니다.

## 관련 문서

| 알아볼 내용 | 읽을 문서 |
|-------------|-----------|
| 구현 상태 및 남은 작업 | [구현 원장](../../roadmap-implementation/rules-and-detection/near-real-time-detection-paths.md) |
