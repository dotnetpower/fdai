---
title: 시작과 라이프사이클(Startup and Lifecycle)
translation_of: startup-and-lifecycle.md
translation_source_sha: ebf1744430721b0a6b08ab4f23e04b529b85bcac
translation_revised: 2026-11-30
---

# 시작과 라이프사이클(시작 and 수명 주기)

FDAI가 새로 프로비저닝된 Azure 구독에서 **콜드로 시작해 정상 상태에 도달** 하는 방법.
답변: 시스템은 언제 "시작"하는가? 첫날 카탈로그에 무엇이 있는가? 자율 발견 루프는 언제
시작하는가? shadow → 강제 적용 라이프사이클은 어떻게 시퀀싱되는가?

[deploy-and-onboard-ko.md](../deployment/deploy-and-onboard-ko.md) (프로비저닝 처리) 와
[operating-and-verification-ko.md](operating-and-verification-ko.md) (지속 관측 처리) 보완.
설계 불변식은
[architecture.instructions.md](../../../.github/instructions/architecture.instructions.md) 에서.

Azure 초점: 비-Azure 프로바이더는 TBD
([FDAI 핵심 원칙](../../../.github/copilot-instructions.md#fdai-core-principles-must)).
아래 타임라인 제안은 방향성이지 하드 규칙 아님; **게이트는 하드**.

> **상태(2026-12-27):** Rust에는 일부만 있고 이 설계보다 단순합니다. [Rust 준비 상태 검사](#제공되는-런타임-경계)는
> 네 가지를 측정해 Console에 보여 주지만 이벤트 처리를 열거나 닫지는 않습니다. 룰을 수집하거나 모델 변경을
> 제안하는 예약 작업이 없고, 발견 스위치와 Teams 승인 콜백은 만들지 않았으며, 보호된 배포 작업 흐름은
> 삭제되었습니다. [구현 원장](../../roadmap-implementation/operations/startup-and-lifecycle.md)에 Python 버전의
> 이력이 있습니다.

## 콜드 스타트 (scale-to-zero 세부사항)

현재 코어 엔진은 **Core용 컨테이너 하나**로 실행되며, 격리 실행기와 Operator API는 별도 서비스입니다. Terraform
기본값은 복제본을 최소 하나 유지하며 이벤트 지연에 따른 규모 룰은 없습니다. 포크가 lag 기반 규모 룰을 추가한
뒤에만 `min_replicas`를 0으로 낮춰 scale-to-zero를 사용할 수 있습니다. 현재 "시작"은 다음과 같습니다:

1. Container App 개정 번호가 Core 복제본을 시작하고 최소 한 복제본을 유지합니다.
2. Core가 구성을 불러오고, 룰 카탈로그를 동기화하고, PostgreSQL에 연결합니다.
3. 에이전트가 PostgreSQL 이벤트 로그를 읽어 이벤트마다 판단하고 Saga가 감사 로그를 씁니다.

향후 scale-to-zero를 활성화한 배포의 콜드 스타트에는 다음 규칙이 적용됩니다:

- **콜드-스타트 메트릭**: 콜드 경로의 첫 이벤트는 복제본이 warm 되는 동안 T0 지연 예산을
  초과할 수 있음. 이 지연은 T0 warm 지연 백분위가 오염되지 않도록 별도 **콜드-스타트 메트릭**
  으로 기록되어야 함. 콜드 vs warm은 KPI 대시보드에 나란히 보고
  ([goals-and-metrics-ko.md](../architecture/goals-and-metrics-ko.md)).
- **콜드-스타트 데드라인**: 설정된 데드라인 초과는 이벤트를 HIL로 강등, 게이트 없는 auto-action
  이 되지 않음
  ([architecture.instructions.md](../../../.github/instructions/architecture.instructions.md)).
- **콜드-스타트 순서**: 콜드 시작된 복제본은 리소스별 순서 / 멱등성 보장을 존중해야 함;
  올라오는 복제본이 "같은 이벤트 두 번 = 하나의 효과" 불변식을 위반할 수 없음.
- **향후 sidecar 준비 상태 게이팅**: Sidecar 토폴로지를 실제로 추가하는 경우 주 컨테이너는
   모든 sidecar의 준비 상태가 green일 때까지 이벤트를 받지 않는 것이 좋습니다. 현재 단일
   컨테이너 토폴로지에는 적용되지 않습니다.

**TBD**: 구체적 콜드-스타트 데드라인과 정확한 콜드-스타트-메트릭 이름/정의.

## 시작 환경 Preflight

`/ready`가 열리기 전에 런타임은 의존성별 시작 preflight를 평가하는 것이 좋습니다. 이는
프로비저닝 중심 배포 preflight 및 활성 post-deploy smoke 테스트와 구분됩니다.

> **상태:** 아래의 단계, 탐색 인벤토리, 모델 샘플, 권한 규칙은 목표입니다. Rust가 검사하는 내용은
> [이 절의 마지막 부분](#제공되는-런타임-경계)이 설명합니다.

### 단계와 결정

| 단계 | 검사 | 변경 정책 |
|------|------|-----------|
| Static 부하 | release 매니페스트, 구성 해시, 카탈로그 버전, 모델 연결, 이행 expectation | 네트워크와 변경 없음 |
| 필수 도달 가능성 | 신원 토큰, 비공개 DNS, TLS, PostgreSQL, Kafka, 카탈로그와 정책 엔진 | 범위가 제한된 읽기 전용 |
| 기능 예열 | 활성화된 각 모델, 임베딩, 검색, 알림 및 텔레메트리 어댑터 | 명시적 비용 한도가 있는 최소 요청 |
| 활성 smoke | Kafka 탐색 토픽 왕복, 데이터베이스 탐색 트랜잭션, canary, 사람 승인 dry 실행 | 전용 synthetic 범위만 사용 |

Kafka 왕복은 operational Event Hubs 이름 공간의 전용 `runtime.startup.probe` 개체를
사용합니다. Core 신원은 해당 개체에만 topic-scoped 데이터 Owner 권한을 가지며, 런타임
조립은 준비 상태를 operational 버스로 전달합니다. 따라서 탐색 트래픽은 가득 찬 기본
이름 공간의 용량을 사용하거나 통제된 이벤트 토픽과 섞이지 않습니다.

보고는 세 가지 결정을 사용합니다. `blocked`는 `/ready`를 닫습니다. `degraded`는 관찰 또는 읽기 전용
작업을 열 수 있지만 사용 불가 기능의 권한을 낮춥니다. `ready`는 낮은 권한 상한 없이 필수
검사가 통과했음을 뜻합니다. 결과는 검사 id, 의존성 또는 기능, 필수/선택적 분류,
결정, 지연 시간, 근거 시간, 정제된 실패 등급 및 다음 재시도를 기록합니다.

### 필수 탐색 인벤토리

| 영역 | 시작 근거 |
|------|------------------|
| release와 구성 | 이미지 다이제스트, release 버전, 구성 해시, 카탈로그 버전, `resolved-models.json` 스키마와 최신성 |
| 호스트 trust | 설정된 토큰/TLS 허용 범위 이내의 시계 skew, certificate 체인과 만료, proxy와 custom CA 구성 |
| 신원과 시크릿 | audience-scoped 토큰 획득, 필수 역할 관찰, native 시크릿/참조 주입 |
| 상태와 정책 | PostgreSQL 연결 및 상태 읽기, 감사 추가, 전체 감사 hash-chain 검증, 비상 정지 읽기, 카탈로그 부하, OPA compile |
| Event 경로 | Kafka DNS/TCP/TLS/auth, 필수 토픽, 소비자 그룹, DLQ 및 Diagnostic Settings forwarder 상태 |
| 모델 기능 | 배포 준비 상태, auth, 할당량 headroom, feature 플래그, mixed-publisher 불변식, 검증기와 grounding 가용성 |
| 선택적 어댑터 | 웹 검색, 알림, 사람 승인 채널, OTLP 내보내기 및 포크가 등록한 프로바이더 |

단일 `internet_available` 결정은 사용하지 않습니다. 활성화된 각 대상을 DNS, TCP, TLS,
authentication 및 하나의 범위가 제한된 프로토콜 연산으로 검사합니다. 패키지와 이미지 레지스트리는
build-time 근거로 유지합니다. 비공개 엔드포인트는 런타임 서브넷에서 검사합니다.

### 모델 지연 시간과 복구

각 모델 후보는 시작 증명을 실제로 수집할 때 최소 두 개의 범위가 제한된 샘플을 받습니다. T2
교차 검사 후보가 성공하면 같은 런타임 프로세스의 이후 준비 상태 새로 고침은 해당 구조화된 출력
증명을 재사용하고, 추가 모델 요청 없이 보고서 타임스탬프를 새로 발급합니다. 실패하거나 일부만
완료된 T2 증명은 캐시하지 않으며 계속 재시도할 수 있습니다. 스트리밍은 첫 토큰까지의 시간
(TTFT), 총 지연 시간, 출력 토큰 비율, 샘플 수 및 정제된 실패 분류를 기록합니다. 임베딩은 지연
시간과 벡터 형태를 증명하고, 구조화된 출력 및 도구 호출 후보는 해당 기능을 증명합니다. 탐색은
최소 프롬프트와 제한된 출력을 사용하고 관련 없는 도구 비용과 오류 텍스트 저장을 피합니다.

Narrator 대상은 TTFT p95 2.5초 이내로 유지합니다
([operator-console-view-snapshot-ko.md](../interfaces/operator-console-view-snapshot-ko.md)). 시작
샘플은 최소 샘플 개수 전에는 percentile을 주장하지 않습니다. 대상 miss는 `degraded`,
기한 전 valid first 토큰 부재는 사용 불가입니다. T2는 계속 mixed-model과 검증기 게이트를
요구하며 기한 miss는 사례를 사람 승인으로 낮춥니다.

근거 수명은 최소 5분이며, 그보다 길면 최대 전체 실행 시간과 탐색 시간 제한 하나를 더한 값의 두
배입니다. 새로 고침은 같은 전체 실행 및 탐색 예산만큼 가장 이른 만료 전에 시작하여 최대 실행 뒤에도
탐색 시간 제한 하나만큼 최신성을 남깁니다. 이미 기한이 지난 작업은 hot loop를 막기 위해 최소 1초를
기다리기 전에 처리를 닫고, 일시적 실패는 15초 이내에 재시도합니다. 기존 만료 시점에는 완전한
보고서가 근거를 교체할 때까지 만료된 탐색 id만 포함하는 정제된 경고 하나를 내보냅니다. 성공한 T2 교차 검사,
감사 내구성 및 전체 체인 증명은 작업을 반복하지 않고 새 근거 시각을 받습니다. 완료되지 않은 전체
체인 증명은 PostgreSQL 포화를 피하도록 다음 스캔 전에 5분 동안 기다립니다. 확인된 불일치는 계속
차단되며 복구는 배포 권한을 높이지 않습니다.

### 실패와 권한 규칙

- **Process-critical**: 잘못된 구성, 토큰/시크릿 실패, PostgreSQL 상태 접근 실패, 감사 추가 실패, 확인된 감사 hash-chain 불일치, 정책 compile 실패 또는 필수 Kafka 실패는 `/ready`를 닫습니다.
- **Authority-critical**: 완료되지 않은 전체 감사 hash-chain 검증, 읽을 수 없는 비상 정지, 누락된 T2 검증 또는 사용 불가 승인은 shadow나 사람 승인을 강제합니다. Core는 관찰과 복구를 위해 계속 사용할 수 있지만 검증되지 않은 자동 액션을 활성화하지 않습니다.
- **선택적 기능**: 서술기, 검색, 알림 또는 텔레메트리 실패는 규칙 기반 대체 경로 또는 비활성화된 상태와 함께 `degraded`로 보고하며 healthy로 가장하지 않습니다.
- **탐색 안전성**: 검사는 범위가 제한된, safe to 재시도, 정제된이며 전용 synthetic 리소스 외에는 읽기 전용입니다. 부분 필수 탐색은 `ready`가 아니라 `blocked`가 됩니다.

### 제공되는 런타임 경계

[`startup_readiness.rs`](../../../services_rs/core-control-plane/src/startup_readiness.rs)는 Core가 시작할 때와 60초마다
네 가지를 검사합니다.

| 검사 | 증명하는 것 |
|------|-------------|
| `agent-events.store` | 에이전트가 함께 쓰는 이벤트 로그를 읽고 쓸 수 있음 |
| `catalog.load` | 런타임 테이블 두 개를 읽을 수 있음 |
| `identity.token` | 로그인 구성이 올바름 |
| `audit.chain` | 최신 감사 기록 200개가 서로 연결됨. 내용의 해시는 다시 계산하지 않음 |

결과는 `ready`, `partial`, `degraded` 중 하나입니다. Core는 이를 `runtime:startup-readiness:latest`에 저장하고
Console이 보여 줍니다. 이 결과는 이벤트 처리를 멈추거나 에이전트의 권한을 낮추지 않습니다. 모델 검사, Kafka 왕복,
비용 한도, Terraform이 아직 전달하는 `FDAI_STARTUP_*` 설정을 쓰는 Rust 코드는 없습니다.

### 지속적인 monitored-target 준비 상태

루트 Terraform 스택에는 현재 analyzer Container Apps 작업의 실행기가 없으므로 예약된 analyzer는
실행되지 않으며 `analyzer_tick_cron_expression`은 빈 값만 허용합니다. 준비 상태 설계에서 틱은
명시적 대상이 있으면 이를 사용하고, 그렇지 않으면 영속 인벤토리에서 지원 리소스를 읽습니다. 각 AKS 대상에
대해 정제된 6개 `detection.readiness.observed` 기록을 일반 raw 이벤트 토픽으로 발행합니다.
이후 Huginn, Heimdall, Muninn, Forseti, Saga가 각각 정규화, 축약, 영속 스냅샷, 권한 상한,
감사를 담당합니다. 콘솔은 Muninn 스냅샷을 읽으며 Azure를 탐색하거나 판정을 다시 계산하지
않습니다.

텔레메트리
또는 이전 파이프라인 스냅샷이 누락되면 `ready`가 아니라 `partial`이 됩니다. 완전한 스냅샷도
준비 상태 작업 흐름의 초기 `shadow` 상한 아래에 유지되며 액션을 실제 적용으로 전환할 수 없습니다.

### 실제 운영 검증 근거

두 검사 모두 Python 버전에서 수행했습니다. 2026-09-12의 모델 시작 증명 검사는
[구현 원장](../../roadmap-implementation/operations/startup-and-lifecycle.md)에 있습니다.

2026-07-23에 VNet-integrated 자체 호스팅 실행기가 기존 개발 의존성에 범위가 제한된 검사를
실행했습니다. Terraform은 데이터 리소스를 교체하지 않고 두 Event Hubs 샤드와 기존 public-mode
PostgreSQL 서버에 비공개 엔드포인트 및 linked 비공개 DNS를 추가했으며 Event Hubs 공개 접근을
비활성화했습니다. 마지막 exact 대상 계획은 변경 사항이 없다고 보고했습니다. 실행기 VNet에서
PostgreSQL, Event Hubs 및 구성된 모델 엔드포인트는 모두 비공개 주소로만 해석되었고 TCP를
수락했습니다. Event Hubs와 모델 엔드포인트는 일반 TLS를 완료했으며 PostgreSQL은 protocol-aware TLS
handshake를 완료했습니다. 최소 managed-identity 모델 연산은 `401`을 반환했으므로 탐색은
healthy 기능 근거를 기록하지 않고 모델 경로를 degraded로 분류했습니다. 통제된 refused
대상은 정제된 `ConnectionRefusedError` 등급과 함께 `blocked`로 축소되었습니다. 검증 후
임시 접근을 제거하고 실행기 산출물을 삭제했으며 데이터베이스와 실행기를 이전
stopped/deallocated 상태로 되돌렸습니다.

## 초기 규칙 카탈로그 상태

상류 리포는 **고객 특이 규칙 없음**. 포크 배포의 첫날 카탈로그는 두 소스에서 채워짐 - 순서:

1. **부트스트랩 시드 세트** (포크 책임) - `content_hash` 와 버전으로 고정된 초기 카탈로그
   스냅샷, 포크가 자체 catalog-as-code 리포에 커밋.
2. **자율 컬렉터** (상류) - 첫 성공 컬렉터 실행 후, 상류 소스가
   [rule-catalog-collection-ko.md](../rules-and-detection/rule-catalog-collection-ko.md) 에 따라 설정된 주기로 수집.

현재 업스트림은 `rule-catalog/catalog/`, 범용 profiles, 출처 매니페스트 및
`tools/seed_p1_manifest.yaml`을 함께 제공합니다. 포크는 이를 고객별 값 없이 그대로 사용하거나
포크 소유 오버레이/시드를 추가할 수 있습니다. 루트 Terraform 변수
`rule_watcher_cron_expression`은 현재 실행기가 없어 빈 값만 허용하므로 루트 스택은 수집기를
예약하지 않습니다. 수집기 계약에서 작업은 검증과 함께 감시기를 실행하고 파서/스키마 검증 및 정확한 출처
검증을 통과한 뒤에만 영속 성공 증적을 기록합니다. 증적에는 확인된 개정 번호, 내용 해시,
라이선스, 재배포 방식, 검증된 규칙 수 및 검증 시각이 포함됩니다. 이 증적이 없는 가져온
스냅샷은 성공한 수집이 아니며 다시 시도할 대상으로 남습니다.

첫날 카탈로그에 적용되는 규칙:

- 모든 규칙은 심각도와 무관하게 **`effect: audit` (shadow)** 기본이어야 함. 강제 적용으로 시작하는
  규칙을 출시할 방법 없음; 첫날에 강제 적용으로 랜딩할 규칙은 실제 적용 조건 실패
  ([rule-governance-ko.md](../rules-and-detection/rule-governance-ko.md)).
- 모든 규칙은 시드 규칙 포함해서 근거에 기반한 **`provenance`** (출처 URL + resolved 개정 번호 +
  내용 해시 + license + `redistribution` 플래그) 를 운반해야 함. 출처 이력 없는 규칙은
  스키마 검증 실패.
- **LLM-생성 후보** 는 자율 발견 루프가 활성화되고 그 quality 게이트가 사용 가능해지기 전에는
  카탈로그에 진입하지 않음.

**TBD**: 첫날 시드 세트에 어떤 소스가 실리고 정확한 규칙 id - 단계 1의 "소스별 초기 대상 세트
열거"와 동일한 열림 항목
([phase-1-rule-catalog-t0-ko.md](../phases/phase-1-rule-catalog-t0-ko.md)).

## 이벤트 소스 부트스트랩

이벤트가 판단되기 전에 유입은 Azure 신호에 부착되어야 합니다. Rust에서는 Core가 Azure에서 Activity Log, 메트릭,
로그를 직접 읽으므로 아래의 전달 없이도 동작하며, 이 전달은 목표로 남아 있습니다.

1. **Diagnostic Settings** - 대상 구독과 각 in-scope 리소스 그룹에서, Activity Log(과 리소스별
   로그)을 **Event Hubs Kafka 토픽** 으로 forward 하는 Diagnostic Settings 활성화 - 이것이
   CSP-중립 이벤트 버스 계약
   ([csp-neutrality-ko.md § 이벤트버스 계약](../architecture/csp-neutrality-ko.md#1-이벤트버스-계약---kafka-와이어-프로토콜)).
2. **Kafka 토픽 + 컨슈머 그룹** - Event Hubs 네임스페이스에 첫날 토픽들을 생성
   (`fdai.change.events`, `fdai.dr.events`, `fdai.finops.events`, 그리고 그들의 `<topic>.dlq`
   형제) 하고 `event-ingest` 를 위한 컨슈머 그룹 등록.
3. **멱등성 prime** - event-ingest 레이어가 처음 수신 시 모든 들어오는 이벤트에
   **멱등성 키** 를 스탬프하여 리플레이가 종단 no-op.
4. **DLQ 도달 가능성 검증** - dead-letter 목적지 (Kafka `<topic>.dlq`) 가 어디에서든
   강제 적용이 활성화되기 전에 실행됨 (poison-pill 프로브).

구체적 이벤트 타입과 필터 표현식은 **TBD** 이며
[deploy-and-onboard-ko.md#event-source-subscription](../deployment/deploy-and-onboard-ko.md#이벤트-소스-구독)
에 캡처.

## 모델 프로비저닝 부트스트랩

T2가 실행되기 전에 기능→배포 매핑을 해결해야 합니다. 운영자가 Console 설정에서 이를 수행하며, Console은 배포를
만들고 `resolved-models.json`을 저장합니다. 서비스는 `LLM_RESOLVED_MODELS_PATH`의 경로에서 이 파일을 읽습니다.
배포 중에 모델을 해석하는 작업 흐름은 없습니다. 아래 단계는 목표입니다.

1. **해석기가 `rule-catalog/llm-registry.yaml` 에서 실행** - 기능별 선호를 읽고,
   대상 리전의 Azure OpenAI / Foundry 카탈로그를 쿼리, `capacity_tpm` 상한과 함께 기능당
   하나의 배포 프로비저닝.
2. **Mixed-model 불변식 검증** - `t2.reasoner.primary.publisher` 는 `t2.reasoner.보조.
   발행기` 와 달라야 함, 아니면 부트스트랩 중단 (조용한 same-vendor 대체 경로 없음). 포크의
   `llm.mixed_model_mode` (`azure-foundry` / `external` / `hil-only`) 가 전략 선택.
3. **`resolved-models.json`을 protected 배포 산출물로 제공** - 기능 →
   `{deployment, family, version, publisher}`를 기록합니다. 현재 Terraform은 이 매니페스트를 Key
   Vault 시크릿으로 저장하지 않으며 설정한 경로가 배포 경계입니다.
4. **주간 조정기는 후속 increment로 연기** -
   [dev-and-deploy-parity-ko.md](../deployment/dev-and-deploy-parity-ko.md)의 W-I가 완료되기
   전에는 명시적인 레지스트리 PR로 모델 변경을 검토합니다. 조정기는 새 계열과 폐기
   공지를 감시하고 초안 PR을 열지만 실제 운영 대응을 자동 교체하지 않습니다.

전체 설계: [llm-strategy-ko.md § 모델 프로비저닝 and 수명 주기](../architecture/llm-strategy-ko.md#모델-프로비저닝과-라이프사이클).

## Shadow-First 롤아웃 레시피

모든 새 배포는 전체 footprint에 대해 **shadow-only 모드** 로 랜딩. 실제 적용 전환은 액션별, 규칙별,
도메인별 - 절대 글로벌 flip 아님. 제안된 마일스톤 (모든 타임라인은 **방향성** ; 게이트는 하드):

| 마일스톤 | 초점 | 진행 게이트 |
|----------|------|-------------|
| **D+0 → D+7** | 루프가 shadow에서 종단 실행 검증: 이벤트 랜딩 → 티어 결정 → 감사 기록 | 조용한 드롭 0, 미인증 액션 0, canary green |
| **D+7 → D+14** | 규칙별 shadow 정확도 + false-positive 비율 측정; 저위험 실제 적용 후보 식별 | [goals-and-metrics-ko.md](../architecture/goals-and-metrics-ko.md) 에 따른 shadow 표본 크기와 정확도 임계 |
| **D+14 → D+30** | 소수의 첫 저위험 규칙 배치를 `remediate` (PR-only) 로 전환, 모호한 것은 HIL | shadow 윈도우 내 정책 위반 escape 0 |
| **D+30 →** | 지속적 실제 적용 전환 사이클, 한 번에 한 규칙, 각각 enforce-promotion 승인 게이트에 따라 | 회귀 스위트 green, 측정된 정확도 안정 |

전 구간 적용되는 규칙:

- 어떤 회귀는 실제 적용으로 전환된 규칙을 **자동으로 shadow로 강등** - 강등은 실제 적용 승인자를 절대 필요로 하지
  않아 안전 방향 저하는 항상 빠름
  ([rule-governance-ko.md](../rules-and-detection/rule-governance-ko.md#effects-모드)).
- 강제 적용 전환은 제안한 운영자와 **별도 승인** 필요
  ([security-and-identity-ko.md](../architecture/security-and-identity-ko.md)).
- 비상 정지는 D+7 종료 전에 도달 가능성 검증.

## 사람 승인 담당자 부트스트랩

> **현재 경계**: 사람은 Console에서 승인합니다. Python 버전의 Teams 콜백은 만들지 않았습니다. Operator 경로
> `/hil/teams-activity`는 있지만 고정된 응답만 반환하고 아무것도 기록하지 않습니다.

어떤 enforce-mode 규칙도 실제 적용으로 전환되기 전에 승인자 그룹이 프로비저닝되어야 함. 승인자가 없으면
고위험 발견 사항은 대체 경로 채널을 통해 큐잉되고 알림; **절대 auto-execute 안 함**. Entra 그룹
모델은 [user-rbac-and-identity-ko.md](../interfaces/user-rbac-and-identity-ko.md) 에 정의.

단계 (포크 책임):

1. HIL A1 트래픽과 다이제스트를 위해 `aw-approvers` 로 백업된 Teams **그룹-연결 팀** 생성;
   멤버십은 이후 Entra 그룹을 자동 추종
   ([channels-and-notifications-ko.md#51-audience-derivation-channel-as-audience](../interfaces/channels-and-notifications-ko.md#51-오디언스-파생-channel-as-audience)).
2. 5개 Entra 보안 그룹 (`aw-readers`, `aw-contributors`, `aw-approvers`, `aw-owners`,
   `aw-break-glass`) 프로비저닝, 구성 자리에 objectId 주입
   ([user-rbac-and-identity-ko.md#42-security-groups-slots](../interfaces/user-rbac-and-identity-ko.md#42-보안-그룹-slots)).
3. `aw-approvers`/`aw-owners` 에 Conditional 접근 적용: phishing-resistant MFA 필수,
   이전 방식 auth 블록; `aw-owners` 에 compliant-device 추가
   ([user-rbac-and-identity-ko.md#43-conditional-access](../interfaces/user-rbac-and-identity-ko.md#43-conditional-접근)).
4. 강제 적용 전환, 예외, 재정의에 **quorum-2** 규칙을 유지하는 데 필요한 최소 멤버 수로
   `aw-approvers` 채움
   ([user-rbac-and-identity-ko.md#51-codeowners-single-approver-group-path-based-reviewer-count](../interfaces/user-rbac-and-identity-ko.md#51-목표-codeowners-단일-승인자-그룹-경로-기반-리뷰어-카운트)).
5. Teams에서 승인하려면(목표) Core와 Operator에 같은 팀 id와 채널 id를 제공합니다. 5개 Entra 그룹 id는 역할
   슬롯에만 사용합니다. Teams는 구성된 봇에 발급되고, 콜백 행위자에 매핑되며, 해당 팀/채널 대상에 연결된 API
   대상 OBO 토큰만 수락해야 합니다.
6. **Slack 워크스페이스 프로비저닝** (P1 A1 채널): FDAI Slack 앱 설치, `chat:write`
   부여, 필수 Slack userId ↔ Entra OID 매핑 저장소 채움; 매핑이 비어 있지 않을 때까지 Slack
   어댑터는 A1 트래픽 거부
   ([channels-and-notifications-ko.md#7-channel-specific-notes](../interfaces/channels-and-notifications-ko.md#7-채널-특이-노트)).
7. 첫 액션을 실제 적용으로 전환하기 전에 시험용 이벤트로 승인을 한 번 예행 연습합니다. 이전의 로컬 예행 스크립트는
   Python이었고 이제 없습니다.

## 자율 발견 루프 시동

[자율 규칙 발견 루프](../rules-and-detection/rule-catalog-collection-ko.md#자율-규칙-발견자율-rule-발견)는
Rust에서 **사람이 결정하기 전까지 동작하지 않습니다**. Norns는 종료된 사례의 근거로만 룰 초안을 만들고, 초안은
사람이 검사와 액션을 작성할 때까지 기다립니다
([`learning.rs`](../../../services_rs/core-control-plane/src/agent_runtime/agents/learning.rs)). 여기서 설명하는 스위치는
만들지 않았습니다. 목표에서 `discovery.enabled`는 기본값이 `false`인 감사 가능한 런타임 정책 설정이며, 다음의 최신
근거가 모두 있을 때까지 루프는 비활성 상태로 유지됩니다.

1. 실행 중인 FDAI 에이전트가 최소 **`N` shadow 결정**을 관측하여 관찰 단계에 실제 기준선을
   제공합니다. `N`은 설정할 수 있으며, 권장값은 아직 결정되지 않았지만 수천 단위가
   적절합니다. 프로세스를 다시 시작하면 이 보수적인 카운터가 초기화되므로 임계값을 다시
   관측할 때까지 게이트가 닫힙니다.
2. 최소 하나의 컬렉터가 성공 실행(배선 + 출처 이력 증명).
3. Mixed-model 교차 검사 대상과 규칙 기반 검증기가 건강.
4. Post-deploy smoke 테스트가 green
   ([operating-and-verification-ko.md](operating-and-verification-ko.md#post-deploy-smoke-테스트-계약)).

집약기는 결정, 구성된 임계값, 근거 시각 및 정제된 사유 코드를 포함하는 바이트 안정 보고서 하나를
기록합니다. 누락되거나 만료되거나 실패한 근거는 구체적인 사유 코드를 만들며 루프를 일부만
활성화할 수 없습니다. 런타임은 최신 보고서를 로컬에 유지하고, 조정기는 결정, 사유 집합 또는
구성된 임계값이 바뀌는 의미 있는 전이만 저장하고 감사합니다. 따라서 재생과 재시작에서 활성화
기록이 중복되지 않습니다.

런타임은 이 결정을 Norns의 `RuleCandidate` 게시 경계에만 주입합니다. Norns는 비활성 상태에서도
범위가 제한된 오프패스 패턴을 계속 축적할 수 있지만, 게이트가 활성화되기 전에는 후보를 Mimir에
게시할 수 없습니다. 게시 후에도 후보는 기존 품질, 승인, 회귀 및 shadow 우선 실제 적용 조건이
수락할 때까지 비활성 상태입니다. 활성화와 정책 비활성화 모두 카탈로그 항목을 편집하거나
실제 적용으로 전환하거나 제거하지 않습니다.

루프 비활성화는 코드 변경이 아니라 **정책 토글**입니다. 다음 평가가 게시 게이트를 닫고,
반복되는 재정의 신호는 이후 활성화를 위해 계속 축적됩니다.

## 라이프사이클 상태

모든 아티팩트는 정의된, 감사 가능한 상태를 진행. 전이가 유일한 이동 방법; 각 전이는 버전되고
감사됨.

- **Rule / rule-set** - `draft → audit(shadow) ⇄ enforce(deny/remediate) → deprecated`,
  `disabled` 은 어떤 활성 상태에서도 도달 가능
  ([rule-governance-ko.md#lifecycle-and-versioning](../rules-and-detection/rule-governance-ko.md#라이프사이클과-버전-관리)).
- **배정** - 스코프, `effect`, `enforcement` 플래그에 연결. Effects는 실제 적용 조건 하에
  전이; 회귀는 자동 강등.
- **Exemption** - `active → expired` (time-boxed; auto-renew 없음)
  ([rule-governance-ko.md#exemptions](../rules-and-detection/rule-governance-ko.md#exemption)).
- **재정의** - `active → removed`; 수명이 긴 가능(강제 만료 없음), 스코프는 resource-group-
  equivalent 이하이어야 함
  ([rule-governance-ko.md#overrides](../rules-and-detection/rule-governance-ko.md#재정의)).
- **액션** - `proposed → risk-gated → executed | rejected → rolled-back (해당 시)`. 모든
  상태가 멱등성 키를 운반하여 리플레이는 no-op.

## 열림 Decisions

- [ ] 콜드-스타트 데드라인 값과 정확한 콜드-스타트-메트릭 이름.
- [ ] 첫날 시드 규칙 세트(어떤 소스, 어떤 규칙 id) - 단계 1과 교차 링크.
- [ ] Discovery-루프 시동 임계 `N` (shadow-decision 카운트) 과 그 회귀-안전 근거.
- [ ] Kafka 토픽 레이아웃 + Diagnostic-Settings 포워더 필터 형상과 소스별 속도 상한.
- [ ] 부트스트랩 런북: 포크가 D+0에 도달하기 위한 정확한 명령 시퀀스 (
      [operating-and-verification-ko.md](operating-and-verification-ko.md#런북-세트) 소유).
- [ ] 예행 실행 HIL 절차. 이전 스크립트는 Python이었고 이제 없습니다.
