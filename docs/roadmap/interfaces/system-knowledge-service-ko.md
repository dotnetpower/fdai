---
title: 시스템 지식 서비스
translation_of: system-knowledge-service.md
translation_source_sha: 9e907302010da1cd536d4b560a912a776726f3c4
translation_revised: 2026-11-03
---
# 시스템 지식 서비스

이 문서는 FDAI 자체의 설계, 구현, 검증 상태 및 알려진 미비점에 관한 범위가 제한된 질문에
전용 Teams 멘션 endpoint로 답하는 독립 FDAI 마이크로서비스를 정의합니다. 배포는 Bot
Framework application 또는 `FDAI-bot`이라는 Team 범위 Teams Outgoing Webhook 중 하나를
선택합니다. 이 서비스는 읽기 전용 제품 지식 표면이며 운영 조회, 승인 또는 실행 경로가 되지
않습니다.

> **범위:** 이 서비스는 release에 고정된 FDAI 저장소 지식으로만 답합니다. 고객 문서, 실시간
> Azure 상태, Incident 근거, 사용자 대화 기록 및 관리 리소스 작업은 이 서비스 범위에 포함하지
> 않습니다.
>
> **배포 경계:** 이 서비스는 자체 이미지, 상태 확인 경계, Teams transport 구성 및 release
> 산출물을 갖는 독립 패키지 형태의 여섯 번째 서비스 후보입니다. Core, Operator Service 또는
> 기존 A3 채널 edge workload 안에서 실행하지 않습니다. 보호된 배포 요약 및 정리 단계는 보호된
> 원본 검증기가 성공한 후에만 실행합니다.
>
> **권한 경계:** 모든 응답은 `execution_authority=false`를 포함합니다. Teams 멘션, 검색한 레코드,
> 구현 상태 또는 인용한 소스는 FDAI 동작을 설명할 수 있지만 변경을 승인할 수 없습니다.

## 설계 개요

전용 Teams transport는 직접 멘션을 수신합니다. Bot Framework 경로는 service token과 구성된
application 신원을 검증합니다. Outgoing Webhook 경로는 Teams가 발급한 Team별 HMAC key로 원본
request body를 검증합니다. 두 경로 모두 tenant, team, channel, recipient, mention entity 및
sender mapping을 검증한 후 검증된 멘션만 제거합니다. 서비스는 추적되는 설계 문서와 범위가
제한된 소스 메타데이터로 컴파일한 변경 불가능한 카탈로그를 검색합니다. 설계, 구현, 제한 및
인용을 포함한 간결한 응답 하나를 렌더링하고 안전하게 다시 시도할 수 있는 메시지 claim을 기록한
후 동일한 Teams 대화에 답합니다.

```text
Teams @mention
  -> System Knowledge Service
  -> Bot service JWT or Outgoing Webhook HMAC verification
  -> tenant, team, channel, recipient, mention, and sender verification
  -> release-bound SystemKnowledgeCatalog
  -> deterministic exact and bilingual lexical retrieval
  -> design + implementation + limitations + citations
  -> durable message claim
  -> same-conversation Teams reply
```

Muninn은 release context index의 최종 책임을 유지합니다. Bragi는 결정적 대화 표현 프로필을
소유합니다. 서비스는 이 기존 책임을 위한 기계적 인프라이며 Pantheon agent를 추가하거나 이름을
바꾸지 않습니다.

## 초기 설계

첫 번째 선택지는 기존 Operator A3 채널 edge를 확장하고 Core 내부에서
`BehaviorKnowledgeIndex`를 복원하는 것이었습니다. Teams 요청은 `SemanticTurnBridge`를 계속
통과하고 Core가 저장소 동작 레코드를 검색한 뒤 일반 채널 렌더러가 결과를 반환합니다.

이 선택지는 가장 많은 코드를 재사용하고 Teams 유입 경로를 하나로 유지합니다.

## 설계 비평

초기 선택지는 서로 독립적이어야 하는 두 수명 주기를 결합합니다.

- **장애 격리:** 저장소 카탈로그 적재와 자체 지식 검색이 운영 대화 경로를 사용할 수 없게 만들 수
  있습니다.
- **Release 격리:** Core와 Operator 이미지에 문서 및 소스 개정에 따라 바뀌는 저장소 유래
  산출물이 필요해집니다.
- **신원 범위:** 제품 지식 봇에는 운영 principal 범위, 프로바이더 읽기 자격 증명 또는 작업 기능이
  필요하지 않습니다.
- **배포 주기:** FDAI 설계와 구현 지식은 운영 컨트롤 플레인을 다시 배포하지 않고 갱신할 수
  있습니다. 컴파일러는 각 레코드를 최종 보호 main 원본 개정에 고정하므로, 검토된 검색 내용이
  바뀌지 않은 병합 시점 갱신은 원본 커밋과 전체 다이제스트만 변경합니다. 인용한 소유 문서를
  수정하면 검색 또는 권한을 바꾸지 않고 해당 레코드 다이제스트를 갱신합니다. 비공개 프레임워크와
  delivery 보조 로직 분리로 인용한 소유자 문구가 바뀌거나 인용한 Console 근거의 표현만 수정되는
  경우에도 같은 방식을 적용합니다. 패키지의 `source_revision`은 해당 컴파일에 사용한 도달 가능한
  보호 main 커밋으로 항상 전진하며, 인용한 아키텍처 표현을 교체한 경우도 포함합니다. 인용한 소유자
  문서를 수정하면 전달 전에 표준 컴파일러로 패키지 카탈로그를 다시 생성해야 하며 다이제스트 고정값을
  직접 수정하는 방식은 허용하지 않습니다.
- **채널 의도:** 전용 봇에서는 수락한 모든 멘션이 시스템 지식 조회입니다. 키워드 라우팅이
  필요하지 않고 일반 A3 봇은 운영 요청 해석을 계속 담당합니다.
- **롤백:** 지식 봇을 비활성화해도 Core, Operator Service 또는 기존 채널 전달을 롤백하면 안
  됩니다.

따라서 기존 A3 런타임을 공유하면 프로세스 수는 줄지만 장애, 신원 및 release 결합도가 높아집니다.

## 보강된 설계

보강된 설계는 `fdai-system-knowledge-service`를 별도 distribution으로 만듭니다.

- **별도 프로세스:** 서비스는 자체 패키지, entry point, 이미지, 상태 확인 및 범위가 제한된 구성을
  가집니다.
- **별도 Teams transport:** 배포는 정확히 하나의 transport를 선택합니다. `bot_framework`는
  승인된 표준 channel에만 설치하는 전용 application을 제공합니다. `outgoing_webhook`은 Team
  소유자가 만든 Team 범위 멘션 endpoint를 사용하며 Entra application 등록이나 Teams app
  package가 필요하지 않습니다. 두 경로 모두 모든 메시지를 읽는 RSC(resource-specific
  consent)를 요청하지 않습니다.
- **멘션 전용 유입:** 인증된 activity에 정확한 봇 recipient의 mention entity가 있을 때만 채널
  메시지를 수락합니다.
- **Release 고정 카탈로그:** build 명령은 추적되는 파일에서 구조화 레코드와 소스 인용을
  컴파일합니다. 런타임 이미지에는 카탈로그만 포함하며 저장소 소스나 Git 자격 증명을 넣지
  않습니다.
- **수정된 런타임 패키지:** 독립적으로 빌드하는 이미지는 공유 Alpine 런타임 패키지 revision
  고정 계약을 따르며, 게시 전에 같은 이미지 검사를 통과해야 합니다.
- **설명 전용 경계:** 다시 빌드한 카탈로그는 중복 Event 처리와 재시도, 검증된 Event 시각 구간,
  재시작에 안전한 재발 신원, 신뢰하는 수집 시각과 범위가 제한된 downstream 멱등성 키처럼
  개정된 에이전트 보장과 명시적인 미관측 discovery 상태 신호를 제공할 수 있습니다. 해당 신호를 정상
  근거로 취급하거나 보장을 집행하거나 Event 처리에 참여할 수 없습니다.
- **결정적 검색:** 정확한 alias를 먼저 정렬합니다. 정규화한 영어 token과 한국어 두 음절 token을
  사용해 범위가 제한된 lexical fallback을 제공합니다. 점수가 낮으면 명시적인 사용 불가 답변을
  반환합니다.
- **상태 분리:** 각 레코드는 `not_started`, `in_progress`, `implemented`, `validated`,
  `deferred`, `not_applicable`을 구분합니다.
- **운영 권한 없음:** 서비스에는 Azure 프로바이더 reader, Event Hubs producer, action catalog,
  승인 callback 또는 executor 신원이 없습니다.

## 지식 계약

`SystemKnowledgeRecord`는 검색 단위입니다.

| 필드 | 목적 |
|------|------|
| `knowledge_id`, `subject_id` | 안정적인 신원과 비교 그룹 |
| `status`, `owner` | 현재 전달 상태와 책임 subsystem |
| `question_aliases` | 검토된 영어 및 한국어 질문 |
| `designed_behavior` | 권위 있는 설계가 요구하는 동작 |
| `implemented_behavior` | 현재 소스와 집중 검사가 입증한 동작 |
| `limitations` | 누락, 오래됨, 미검증 또는 의도적으로 제외된 동작 |
| `sources` | 저장소 상대 경로, symbol, line, blob SHA, kind 및 authority role |
| `generated_at` | 컴파일한 각 산출물의 생성 경계를 명시하도록 `catalog_digest` 계산에 포함하는 UTC 빌드 시각 |
| `source_revision`, `catalog_digest` | 정확한 release 및 전체 카탈로그 신원 |

`catalog_digest`는 스키마 버전, 소스 개정, 빌드 시각, 레코드 및 권한 플래그를 포함합니다. 따라서
같은 레코드를 다른 시각에 다시 빌드하면 별개의 패키지 산출물이 생성됩니다. 인용한 소스가
바뀌면 같은 변경 집합에서 패키징 전에 카탈로그를 다시 빌드해야 blob 고정값과 다이제스트가
release 트리와 일치합니다. 서식만 압축하거나 경로 맥락을 재배치하거나 Markdown 구조를 수정하면
동작 주장은 그대로지만 인용한 blob 신원은 바뀝니다. 이 기계적 갱신은 CI에서 검증한 Pantheon 귀속, 현지화되고 scope-safe이며 다이제스트로 검증된 시간 인식 근거, 역할 및 권한 경계, 기존 상태 용어를 보존하는 공용 역할 표현, 로케일 보존 집계를 포함한 규칙 기반 정본 도메인 라우팅, 추가 전용 동작, fail-closed 동작, translator-only 동작, 통제된 catalog 동작, 비활성 off-path 학습, 자문 동작, HIL-gated chaos 동작 및 프롬프트 비공개를 포함한 수정 원본 식별자를
전달할 뿐 운영, 승인 또는 실행 권한을 추가하지 않습니다. 배포 guard 원본 개정에도 같은
다시 빌드 규칙을 적용합니다.
Loki의 검증된 `object.resilience-score` 경로 및 Huginn 소유 event-time 경계를 포함한 Pantheon
producer 수정은 인용과 다이제스트만 갱신합니다. 카탈로그는 정규화 Event를 소비하거나 runtime
후보 또는 timestamp authority를 만들지 않습니다.

의미 담당자 변환 결과 갱신은 정본 primary 및 secondary intent가 에이전트 담당자를 결정하고 요청
facet은 답변 형식 제약으로 남는다는 점을 기록합니다. 카탈로그는 검토된 이 경계를 설명할 뿐 턴을
라우팅하거나 에이전트 권한을 부여하지 않습니다.
인용한 읽기 담당 대화 권한 수정도 설명에만 사용됩니다. 읽기 담당은 자신에게 허용된 도구
범위에서 `chat.stream`을 사용할 수 있지만 백그라운드, 변경, 승인 및 실행 작업은 계속 역할로
제한됩니다.
이번 갱신은 Saga가 Huginn 정규화 이벤트를 감사하고 Forseti가 판단하지 않는, 검토된
인시던트 지침 경계도 전달합니다. 이 원본 고정값 갱신은 어떤 권한도 부여하지 않습니다.
완료 handoff 및 behavior-knowledge ledger 갱신도 이 규칙을 따릅니다. Source blob pin과
catalog digest만 바꾸며 검색 권한이나 메시지 전달 동작은 변경하지 않습니다.
첨부 경계 문서도 같은 원본 기반 갱신 규칙을 따릅니다. 해당 catalog 갱신은 보호된 채널 수집이
활성화되었거나 runtime 검증을 마쳤다는 주장이 아닙니다.
콘솔 복원력과 문서 버전 표현 원본 개정에도 같은 규칙을 적용합니다. 재시도, 로딩, 책임 분리
변경은 원본 blob 고정값과 카탈로그 다이제스트만 갱신하며 카탈로그 내용, 검색, 메시지 전달
또는 권한 범위를 넓히지 않습니다.
A3-E 원장 표 복구도 원본 고정값만 갱신합니다. 승인 검증기를 연결하거나 복귀를 호출하거나
운영 근거를 확립하지 않습니다.
임계값 동등성 원본 개정에도 같은 규칙을 적용합니다. 카탈로그는 검토된 절대 범위와 구성 분리를 기록하지만 활성 임계값을 선택하거나 정책을 실제 적용으로 전환하거나 런타임 권한을 부여하지 않습니다.
질문은행 원본 통합과 소유 문서 압축에도 같은 규칙을 적용합니다. 생성 다이제스트 갱신은 질문
400개를 유지하지만 의미 커버리지나 실제 운영 근거를 인증하지 않습니다.
격리된 AKS 지원에 대한 Action Ontology 원본 고정값 갱신도 조건부 런타임 지원만 기록하며 승인,
배포 또는 실행 권한을 부여하지 않습니다. 어댑터 테스트를 격리된 실행기 서비스 모음에 할당해도
수집 메타데이터만 바뀝니다.
적응형 Azure Monitor 조사 원본에도 같은 규칙을 적용합니다. 카탈로그는 원시 KQL을 노출하거나
조회 권한을 부여하지 않고 검토된 recipe 선택, 고정 KQL 실행 및 no-data 제한을 설명합니다.
문서 기준선 검증은 유한한 값이 아닌 입력과 계산된 비율을 거부합니다. 원본 고정값 갱신은
이 숫자 계약을 기록할 뿐, 문서 모음의 증적을 인증하거나 측정된 배포 용량을 입증하지 않습니다.
턴 종료 후 마이그레이션의 인용 근거는 공유 Operator 롤백 계약을 따릅니다. 서비스 버전을
내려도 legacy `20260912_0090`에서 상속한 근거는 보존됩니다. 이 인용 근거의 갱신은 검토된
설계를 기록할 뿐, 배포 환경의 롤백이나 중복 전달 증적을 제공하지 않습니다.
인용한 신원 소유 문서의 표현만 바뀐 경우에도 같은 규칙을 따릅니다. 컴파일러는 IAM 사실,
검색 동작 또는 운영 권한을 추가하지 않고 해당 원본 blob 고정값과 전체 다이제스트만 갱신합니다.
설계 소유 문서의 인라인 구현 상태가 대응하는 구현 원장으로 옮겨지면 검증 원본도 그 원장의
`Implementation status` 제목으로 옮깁니다. 이 갱신은 원본 고정값과 카탈로그 다이제스트만
바꾸며 새로운 구현이나 런타임 증적을 주장하지 않습니다.
또한 카탈로그는 7개의 검토된 보안·거버넌스 레코드(`console-web-security`, `code-security-review`,
`rules-and-framework-governance`, `msrc-csaf-and-ai-security`, `iam-rbac-and-jwt-boundary`,
`seven-safeguard-execution-boundary`, `audit-chain-and-tamper-evidence`, 총 21개 레코드)를
`execution_authority=false`로 포함합니다.

컴파일한 카탈로그는 중복 식별자, 중복 exact alias, 추적되지 않는 경로, 잘못된 소스 범위,
digest 불일치 및 소스 없는 레코드를 차단합니다. 소스 본문은 런타임 응답에 포함하지 않습니다.
`source_revision`은 현재 checkout과 보호된 `origin/main`의 merge-base이며 rebase 또는 squash
통합 후에도 보호된 main의 조상으로 유지합니다. 각 소스의 `blob_sha`는 현재 검토된 checkout을
별도로 고정하므로 카탈로그 내용이 갱신되어도 side branch 계보를 release 기준점으로 지정하지
않습니다. Upstream rebase 뒤에는 rebase 전 원본 고정값을 유지하지 않고 최종 병합 checkout에서
카탈로그를 다시 생성합니다.

## Teams 신뢰 경계

서비스는 검색 전에 다음 공통 값을 검증합니다.

1. Activity `type=message`, `channelId=msteams` 및 channel conversation type.
2. 구성된 tenant, team 및 표준 channel.
3. 사용 가능한 지식 principal 하나에 매핑된 sender `aadObjectId`.
4. 범위가 제한된 recipient 및 `mentioned.id`가 해당 recipient와 같은 mention entity.

서비스는 정확한 mention entity text를 제거해 질문을 만듭니다. `<at>` markup만으로 mention 신원을
추론하지 않습니다. 지원하지 않는 activity, 크기 초과 body 및 알 수 없는 mapping은 검색 전에
차단됩니다. 첫 release에서는 private 및 shared channel을 지원하지 않으므로 배포 구성의 team 및
channel allowlist에서 제외해야 합니다.

Bot Framework transport는 service JWT 서명, 고정 algorithm, issuer, audience, 시간,
`serviceurl`, 허용된 service URL 및 구성된 bot application과 같은 recipient도 검증합니다.
Outgoing Webhook transport는 SHA-256과 constant-time 비교를 사용해 변경되지 않은 원본 request
body에 대한 `Authorization: HMAC <value>`를 검증합니다. HMAC key는 Team webhook 하나에
고유하며 request data로 받지 않고 배포 secret store에서만 읽습니다. 서명된 activity timestamp는
수신 시점에서 5분 이내여야 하며 Outgoing Webhook profile 하나는 정확히 하나의 Team을 선택합니다.

### Outgoing Webhook bootstrap

Teams는 Team 소유자가 접근 가능한 callback URL을 제공한 뒤에만 HMAC key를 발급합니다. 보호된
배포는 다음 두 transition을 분리합니다.

1. `bootstrap`은 HMAC 결속 없이 독립 서비스 endpoint를 만듭니다. 상태 확인은 계속 가능하지만
   Outgoing Webhook 경로는 `503 outgoing_webhook_unconfigured`을 반환합니다.
2. Team 소유자는 정확한 callback URL로 `FDAI-bot` Outgoing Webhook을 만들고 표시된 key를
   보호된 배포 secret으로 직접 저장합니다.
3. `enable`은 비공개 Key Vault 경계 안에서 key를 쓰고 다시 읽어 검증한 뒤 versionless secret
   reference를 새 Container App 개정에 결속해 HMAC 검증을 활성화합니다.

Workflow는 HMAC key를 Terraform 값, plan 산출물, 명령 인자 또는 log에 넣지 않습니다. Bot
Framework 배포는 `bootstrap` transition을 사용하지 않습니다.

## 전달 및 실패 동작

| 실패 | 안전한 동작 |
|------|-------------|
| 잘못된 service token | `401`을 반환하고 검색하거나 보내지 않음 |
| 누락되거나 잘못된 Outgoing Webhook HMAC | `401` 또는 `503`을 반환하고 검색하거나 답하지 않음 |
| 알 수 없는 tenant, team, channel, sender 또는 recipient | `403`을 반환하고 검색하거나 보내지 않음 |
| 직접 봇 멘션 누락 | `202`를 반환하고 조회를 기록하거나 보내지 않음 |
| 멘션 제거 후 질문이 비어 있음 | 범위가 제한된 사용 안내 전송 |
| Outgoing Webhook 처리가 4초를 초과함 | Teams 5초 기한 전에 `503`을 반환함 |
| 카탈로그 개정 불일치 | 준비 상태를 사용 불가로 유지하고 답변을 보내지 않음 |
| 관련 레코드 없음 | 검증된 시스템 지식 레코드가 일치하지 않았음을 표시 |
| 증적 전 프로바이더 차단 | 다시 시도할 수 있는 claim 해제 |
| 증적 중단 | 모호한 terminal claim을 보존하고 다시 보내지 않음 |
| 프로세스 재시작 | 프로바이더 전송 전에 실행 장소별 영속 claim store 재사용 |

로컬 구현은 서비스 소유 SQLite claim store를 사용합니다. 배포 구현은 기존 비공개 storage
account의 Managed Identity Blob CAS(compare-and-swap) 원장을 사용합니다. Storage key,
connection string 또는 file share를 만들지 않습니다. 시작할 때 container를 탐색하고 중단된
`processing` claim을 제거하며 중단된 `sending` claim을 terminal `ambiguous`로 전환합니다.
`SystemKnowledgeRuntime`과 `OutgoingWebhookKnowledgeRuntime` 모두 정확한 개정 재시작 이후에도
`delivered`(`duplicate`)와 `ambiguous` terminal 상태를 보존하고 Outgoing Webhook HTTP 응답 헤더
(`X-FDAI-Claim-State`)로 claim 상태를 노출합니다. 첫
배포는 replica 하나를 유지합니다. 더 많은 replica는 동시성, 비용 및 롤백 근거로 서비스 분리
scorecard를 닫을 때까지 차단됩니다.

독립 Terraform root는 항상 전용 UAMI(user-assigned managed identity), 비공개 claim
container, `AcrPull`, `Storage Blob Data Contributor`, `Key Vault Secrets User` 및 replica
하나의 Container App을 소유합니다. `bot_framework` 배포는 F0 Azure Bot 하나와 Teams channel도
소유합니다. `outgoing_webhook` 배포는 Bot 또는 Graph resource를 소유하지 않고 bootstrap 후 Key
Vault HMAC secret 하나를 선택적으로 결속합니다. 배포 준비 단계는 digest로 고정된 GHCR 또는 플랫폼과
일치하는 ACR 이미지를 허용하고 승인된 개발 예산 및 부모 서비스 20% 상한 안에서 월간 증분 비용
추정치를 기록하며 명시적인 `bootstrap`, `enable` 및 15분 이내 `disable` transition을 보호합니다.

### 카탈로그 출처 갱신

인용된 Pantheon 역할 또는 구독이 변경되면 패키지 카탈로그를 재생성합니다. 이 갱신은 소스 blob과
설명 레코드만 갱신합니다. 런타임, Console, AKS, 신원, 승인, 카탈로그 실제 적용 전환 또는 실행 권한을
부여하지 않습니다.

## 출시 순서

저장소 검사와 배포 증적은 서로 다른 범위를 확인합니다. 서비스와 계약에 대한 집중 테스트,
Terraform 검증, 워크플로 및 CI 계약 검사, 정적 분석, 정적 타입 검사와 문서 검사는 검증 대상
커밋의 소스 수준 동작을 확인합니다. 이러한 검사는 게시된 이미지, 보호된 적용, 실제 Teams 응답,
재시작 후 복구, 비용, 비활성화 또는 롤백을 입증하지 않습니다. 정확한 배포 개정의 필수 증적이
보존될 때까지 서비스는 후보 상태로 유지됩니다.

1. 카탈로그, 결정적 검색, 멘션 검증 및 응답 렌더러를 build하고 검사합니다.
2. 저장소 소스 없이 서비스와 이미지를 패키징합니다.
3. 합성 signed activity로 로컬 Activity Protocol 또는 Outgoing Webhook canary를 실행합니다.
4. Bot Framework는 보호된 Terraform plan을 적용하고 결정적 Teams package를 build한 뒤 필요한
   Microsoft Graph app catalog 권한을 가진 tenant 관리자가 설치합니다.
5. Outgoing Webhook은 `bootstrap`을 적용하고 Team 범위 `FDAI-bot` webhook을 만든 뒤 HMAC key를
   저장하고 새로운 보호된 `enable` plan을 적용합니다.
6. 운영 준비를 선언하기 전에 mention-only 수신, 동일 대화 응답, 재시작 중복 제거, 비활성화 및
   롤백을 검증합니다.

## 관련 문서

| 알아볼 내용 | 문서 |
|-------------|------|
| 현재 구현 상태 | [시스템 지식 서비스 구현 원장](../../roadmap-implementation/interfaces/system-knowledge-service.md) |
| 전용 Teams 봇 배포 및 설치 | [시스템 지식 Teams 온보딩](../../runbooks/system-knowledge-teams-onboarding-ko.md) |
| 일반 운영 Teams 대화 | [운영 A3 채널 런타임](production-a3-channel-runtime-ko.md) |
| 사람 신원 및 역할 경계 | [사용자 RBAC 및 Entra 신원](user-rbac-and-identity-ko.md) |
| 서비스 분리 수락 gate | [서비스 분리 및 데이터 소유권](../architecture/service-graduation-and-ownership-ko.md) |
| 기존 구조화 동작 설계 | [동작 지식](behavior-knowledge-ko.md) |
