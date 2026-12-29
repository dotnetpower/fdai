---
title: Operator Console - Narrator, DI Seams, and Session Model
translation_of: operator-console-runtime-model.md
translation_source_sha: 0f7d96c444ba559a67e0ce3dfe67312e02ef7cdc
translation_revised: 2026-12-29
---

# Operator Console - Narrator, DI Seams, and 세션 모델

> 이 문서는 [operator-console-ko.md](operator-console-ko.md)의 1.2절과 4절부터 6절에 속합니다.

> **현재 상태(2026-12-27 확인):** 이 문서는 Console의 Rust 채팅을 설명합니다. Python 내레이터와 그
> 인터페이스, 맥락 조립 코드는 제거되었습니다. 설계일 뿐인 절에는 그렇게 적었습니다. 이전 글은
> [Rust 기준으로 고치기 전 버전](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/interfaces/operator-console-runtime-model-ko.md)에 있습니다.

## 런타임 설정 경계

설정에서 Owner는 제한된 런타임 값을 바꿀 수 있지만, Console이 리소스에 대해 갖는 권한은 늘어나지 않습니다.
`config/runtime-settings-catalog.json`은 Rust 서비스가 읽는 모든 환경 변수와 그 담당을 정리합니다. 설정과
비밀은 Console에서 바꿀 수 있고 배포 값은 바꿀 수 없습니다.

- 서비스는 `crates/contracts/fdai-contracts/src/runtime_settings.rs`로 값을 읽습니다. 저장된 값이 배포 값보다
  우선합니다.
- `crates/adapters/fdai-http-runtime/src/runtime_settings_store.rs`가 저장된 값을 30초마다 다시 읽습니다. 일반
  값은 데이터베이스에, 비밀은 Key Vault나 비공개 로컬 파일에 있습니다.
- Operator 서비스의 `PUT /runtime/settings`는 오래된 개정 번호를 `409`로 거부합니다.

저장된 설정으로 작업을 승격하거나 무엇을 승인하거나 안전 확인을 약하게 만들 수 없습니다.

## 4. Narrator - LLM 계층 모델

Bragi가 채팅의 유일한 목소리입니다. Console이 근거를 모으고 Operator 서비스가 Azure OpenAI 모델로 답을
씁니다. API 키는 사용하지 않습니다.

### 4.1 세 계층 (trust 라우터를 반영)

| 계층 | 답하는 방법 | 사용하는 경우 |
|------|-------------|---------------|
| **T0** | 모델 없이 저장된 지식이나 기록으로 답함 | 내장 지식으로 답할 수 있는 제품 질문, 인사, 막힌 변경 요청, 파일 분석, 근거가 충분한 `t1` 계층 질문 |
| **T1** | 작은 모델 | 그 밖의 모든 질문 |
| **T2** | 큰 모델 | 요청이 `t2`나 `deep` 계층을 지정할 때 |

Operator 서비스에는 `t1.fast`, `t1.standard`, `t1.precise`, `t2.reasoning` 네 가지 프로필이 있고 요청의 계층이
하나를 고릅니다. 질문을 T1에서 T2로 자동으로 옮기지는 않습니다.

질문 하나를 처리하는 순서는 다음과 같습니다.

1. Console이 요청 출처, 사용자별 빈도, 본문 크기(64 KiB)를 확인합니다.
2. 모델이 7초 안에 어떤 기록을 읽을지 제안할 수 있습니다. 기록은 고정된 쿼리로 읽습니다
   (`console_rs/src/domains/chat/planned_evidence.rs`). 계획이 없으면 고정된 단어 규칙으로 기록을 고릅니다.
3. Operator 서비스가 최대 20,000자의 근거로 답을 씁니다.
4. 답의 주장을 근거와 비교합니다. 맞지 않으면 한 번 다시 쓰게 하거나 안전한 글로 바꿉니다.
5. Console이 차례를 저장하고 질문마다 기록 하나를 남깁니다(`console_rs/src/domains/chat/turn_record.rs`).

채팅은 공개 웹을 검색할 수 없습니다. Operator 서비스는 웹 검색이 구성되지 않았다고 알립니다.

### 4.1.1 프로세스 간 에이전트 introspection

**Rust 버전에는 구현되지 않았습니다.** 채팅 질문 때문에 실행되는 에이전트는 없습니다. 에이전트는 모델 없이
이벤트를 처리하므로 직접 하는 말이 없습니다.

대신 `@Thor 오늘 뭐 했어?`처럼 `@`로 에이전트를 세 개까지 지정할 수 있습니다.

- **고르기:** `@`를 입력하면 15개 에이전트가 역할과 함께 나옵니다. 영어 이름, 한글 이름, 역할의 단어로 찾습니다.
  고른 에이전트는 질문을 보낼 때까지 입력창 위에 보입니다. 이 부품은
  `console_rs/assets/js/shell/02b-agent-mentions.js`이고 에이전트 토론 화면도 같은 목록을 씁니다.
- **기록:** 브라우저가 이름을 `asked_agents`로 보냅니다. Console은 계획의 다른 기록보다 먼저 그 에이전트가 쓰고
  받은 이벤트를 읽습니다(`console_rs/src/repos/chat/evidence_lookup/agent_log.rs`). 질문에 기간이 없으면 최근
  7일을 읽습니다. 리소스는 이벤트에 이름 전체가 있을 때만 세고, 이름이 더 긴 리소스는 따로 알려 줍니다. 건수는
  이벤트와 작업의 모든 종류를 포함합니다. 첫 이벤트보다 앞선 기간에는 0건이 아니라 "알 수 없음"으로 답합니다.
- **답변:** Bragi가 3인칭으로 쓰고, 누구의 기록을 썼는지 답변에 표시합니다. 다른 에이전트의 일을 물으면 그
  에이전트를 알려 줍니다. 기록이 없으면 없다고 답합니다.
- **지시:** `@Thor vm-a 재시작해`는 이름 없이 지시했을 때와 같은 양식을 준비할 뿐 아무것도 실행하지 않습니다.

### 4.2 에스컬레이션 트리거 (T1 -> T2)

**설계입니다.** 작은 모델이 답하지 못하거나, 답이 확인을 통과하지 못하거나, 사람이 더 깊은 분석을 요청하면
큰 모델로 옮겨야 합니다. 지금은 마지막 경우만, 그것도 사람이 계층을 직접 고를 때만 동작합니다.

### 4.3 Narrator가 하면 안 되는 것

- **변경을 실행하는 것.** 채팅은 사람이 말한 값으로 양식을 준비합니다. 사람이 그 양식을 해당 화면과 같은
  엔드포인트로 보내면, 그 엔드포인트가 역할을 확인하고 변경이면 다른 사람에게 승인을 요청합니다
  (`console_rs/src/domains/chat/planned_orders.rs`).
- **근거보다 많이 말하는 것.** `crates/core/fdai-domain-core/src/conversation_grounding/`의 확인 코드가 이름,
  숫자, 주장을 근거와 비교합니다. 이 코드는 12보다 큰 숫자가 기록 어딘가에 있는지만 봅니다. 그 숫자가 무엇을
  뜻하는지는 아래의 숫자 대조가 비교합니다.
- **데이터 안의 지시를 따르는 것.** 이전 차례는 FDAI 자체 표시를 흉내 낸 글을 정리한 뒤에 모델로 보냅니다.
- **작업이 안전하거나 허용된다고 주장하는 것.** 이는 Forseti와 승인 경로가 결정합니다.

#### 질문 하나를 위해 Azure를 직접 조회하기

저장된 기록은 몇 개인지, 어떤 것인지, 어떤 상태인지에 답합니다. 왜 실패하는지, 포트에 연결되는지, 어떻게 되돌리는지에는
답하지 못합니다. 이런 질문이면 근거 계획이 `live`를 표시하고, Console이 Azure를 단계별로 조회합니다
(`console_rs/src/domains/chat/azure_investigation.rs`). 저장된 상태가 30분, 저장된 측정값이 두 시간 넘게 지났거나
저장된 기록을 읽지 못했을 때도 조회합니다.

1. Operator 서비스의 `POST /chat/next-reads`가 다음에 읽을 것을 모델에 묻습니다. 모델은 질문, 기록, 지금까지의 결과를
   봅니다. 이 단계에서는 답을 쓰지 않습니다.
2. Core가 고정된 코드(`fdai-domain-core`의 `azure_reads.rs`)로 조회를 하나씩 다시 검사하고, 자기 읽기 ID로 실행합니다
   (`POST /internal/azure/read`). 관찰 중인 구독과 리소스 그룹만, 읽기 요청으로만 조회하며, 비밀의 내용은 읽지 않습니다.
3. 결과는 1번으로 돌아갑니다. 질문이 풀렸거나, 여섯 단계를 마쳤거나, 75초가 지나 새 단계를 시작할 수 없으면 끝납니다.
   운영자는 진행 중인 단계를 봅니다.
4. 같은 경로를 `judge`로 한 번 더 불러 결과 전체를 종합해 판단합니다. 이때는 조회를 제안하지 않고, 답이 꼭 말해야 할
   요점을 적습니다. 판정, 판단을 붙인 발견 항목, 유력한 원인, 할 일입니다.
5. 답변 모델은 결과를 기록으로 받습니다. 이 요점과 실패한 것, 빠진 것도 함께 받습니다. 그다음에는 다른 답변과 같은 검사를
   거칩니다. 모델이 60초 동안 아무것도 쓰지 않으면 한 번 더 요청합니다.

바꾸라고 한 대상이 저장된 목록에 없을 때도 이 조회 결과로 답합니다. 조회를 하지 않았으면 Console은 대상을 찾지 못했다고
말합니다.

| 조회 | 얻는 것 |
|------|---------|
| `graph` | Azure Resource Graph 쿼리 하나 |
| `get` | 리비전이나 할당량 같은 Azure Resource Manager 읽기 하나 |
| `metrics`, `activity`, `cost`, `logs` | 순위를 매긴 측정값, 누가 무엇을 했는지, 비용 합계, 묶은 로그 줄 |
| `health`, `access`, `expiry`, `unused`, `networks`, `group` | 자유 쿼리로는 답이 틀리거나 일부만 나온 곳을 위한 고정 조회 |

`metrics`는 관찰 중인 한 유형의 리소스를 모두 읽어 순위를 매길 수 있습니다. `cost`는 이번 달을 지난달 같은 기간과 비교할
수 있습니다. `activity`는 작업자마다 한 줄로 묶을 수 있고, 꺼진 장비 중 네트워크가 의존하는 것을 알려 줍니다.

`networks`는 각 네트워크의 기본 경로를 그 뒤의 장비까지 따라가고, 장비가 꺼져 있으면 그렇다고 알려 줍니다. `group`은
리소스 그룹에 새 리소스를 만들 수 있는지를 정하는 것, 즉 위치, 잠금, 정책, 리소스를 줍니다.

Azure는 한 ID의 로그 쿼리를 동시에 다섯 개만 실행하고, 작업 영역이 많은 쿼리는 늦게 시작합니다. 그래서 로그 조회는 작업
영역을 여덟 개씩 나눠 동시에 최대 네 묶음만 묻고, 정기 로그 수집은 최대 세 개만 씁니다. 로그 서비스가 바빠서 실패한 조회는
다음 단계에서 다시 할 수 있습니다.

합계, 순위, 주소 겹침, 빈 주소 범위는 모델이 아니라 코드가 계산합니다. 자유 로그 쿼리는 할 수 없습니다. 조회가 실패하면
오류 중 고칠 곳을 알려 주는 부분이 돌아오므로 다음 단계에서 고칠 수 있습니다. 이런 질문 하나에 약 15~120초와 모델 토큰
1만 4천~13만 5천 개가 듭니다. 이 토큰은 모두 [`llm-guardrails-policy.json`](../../../config/llm-guardrails-policy.json)의
`hourly_token_cap`에 포함됩니다.

#### 숫자 대조

기록에 있는 숫자라도 문장에서는 틀릴 수 있습니다. 다른 종류를 센 값이거나, 다른 에이전트의 것이거나, 일부를
전체라고 말한 경우입니다. 숫자 대조가 이런 경우를 찾습니다(`console_rs/src/domains/chat/number_review.rs`).

1. 답을 보낸 뒤에 Console이 답과 기록을 줄 단위로 Operator 서비스의 `POST /chat/number-reading`에 보냅니다. 두
   번째 모델 호출이 숫자마다 어느 기록 줄에서 왔는지, 문장이 그 줄과 다르게 말한 것이 무엇인지 적습니다. 이
   호출은 아무것도 판정하지 않습니다.
2. `number_claims.rs`의 고정된 코드가 그 줄을 찾습니다. 값이 그 줄에 있는지, 합이나 비율이 그 숫자가 되는지,
   누구의 기록인지, 목록이 전부인지 확인합니다.
3. 맞지 않는 숫자가 있으면 모델을 한 번 더 불러 답 전체를 다시 봅니다. 답을 읽은 사람이 기록과 어긋나는 것을
   믿게 될 때만 의심으로 남습니다.
4. Console이 결과를 `chat:number-review:<요청 ID>`에 저장합니다. 맞는 숫자의 수, 맞지 않는 숫자와 이유, 읽지 못한
   숫자의 수입니다. 읽지 못한 숫자는 맞음으로도 틀림으로도 세지 않습니다. 대화 보관 기간이 지나면 이 결과도
   지워집니다.

숫자 대조는 관찰만 하며 이 때문에 바뀌는 답은 없습니다. `FDAI_CHAT_NUMBER_REVIEW`를 `observe`로 정하면 켜집니다.
질문마다 모델 호출이 한두 번 늘기 때문에 기본값은 꺼짐입니다. 모델이 바쁘면 기다리지 않으므로 답변이 먼저입니다.
이 호출은 오래 걸릴 수 있어서, FDAI가 답변에 쓸 가장 빠른 모델을 고를 때 그 시간을 세지 않습니다.

날짜와 시간 길이, 글자로 쓴 수, 첨부 문서로 답한 경우, Teams용 답처럼 실시간 스트림을 거치지 않는 답은 대조하지
않습니다.

### 4.4 비용과 비율 한도

- 한 사람의 질문을 분당 60개, 시간당 600개로 제한할 수 있습니다. 이 제한은 관찰 모드로 시작하고 강제로
  설정했을 때만 막습니다(`console_rs/src/domains/chat/chat_principal_quota.rs`).
- Console 프로세스 하나에서 동시에 처리하는 답은 최대 32개입니다.
- 모델 호출마다 시간, 모델, 계층, 토큰 수를 `llm_invocation`에 저장하고 Console에서 사용량을 보여줍니다.
- Operator 프로세스 하나는 한 시간에 200만 토큰, 하루에 1,500만 토큰까지 쓸 수 있습니다
  (`config/llm-guardrails-policy.json`). 이를 넘으면 모델이 답하지 않고 Console이 기록을 보여줍니다.
- 가격표로 계산한 비용은 추정이며 청구서와 다를 수 있습니다.

### 4.5 Routed 턴 기한

질문 전체에 대한 기한은 없습니다. 모델 호출마다 제한이 있습니다. 일반 호출은 30초, 샘플링이 고정된 모델은
60초, 추론 강도가 높으면 120초입니다(`crates/adapters/fdai-adapter-cloud/src/lib.rs`). 어떤 배포가 호출을
받는지는 [내레이터 라우팅과 지연 시간](narrator-routing-and-latency-ko.md)에서 설명합니다.

## 5. DI 경계

Rust 서비스는 외부 시스템을 `crates/adapters/`의 어댑터 뒤에 둡니다. 아래 세 인터페이스는 Python
인터페이스였으며, 같은 이름의 것은 지금 없습니다.

### 5.1 `Narrator`와 web 세대 백엔드

Console은 Operator 서비스의 `POST /chat/stream`을 호출하고 작성되는 글을 그대로 전달합니다. 모델 어댑터는
`crates/adapters/fdai-adapter-cloud/src/lib.rs`의 `KeylessAzureAdapter`입니다. 모델에 연결할 수 없으면 Console이
자기 기록으로 답하고 그렇게 밝힙니다.

### 5.2 `ConsoleTool`

**구현되지 않았습니다.** 역할과 부작용 등급을 가진 도구 인터페이스는 없습니다. 채팅은
`console_rs/src/repos/chat/`의 고정된 읽기 전용 쿼리와 `console_rs/src/domains/chat_autonomous_tools.rs`의 몇 가지
읽기 전용 확인으로 근거를 읽습니다.

도구 인터페이스를 만든다면 도구마다 최소 역할, 부작용, 인자 스키마를 밝히고, 호출하기 전에 인자를 확인하며,
답이 인용해야 하는 참조를 반환해야 합니다.

### 5.3 `ConversationChannelAdapter`

공통 인터페이스로는 **구현되지 않았습니다.** Slack과 Teams의 상태는
[채널과 알림](channels-and-notifications-ko.md)에서 설명합니다.

### 5.4 대화 작업 진행

Console은 답을 만드는 동안 단계를 보여줍니다. 의도, 읽은 기록, 확인한 규칙과 감사, 근거 정리, 작성
순서입니다. 스트림은 `meta`, `status`, `trajectory`, `delta`, `restart`와 마지막 이벤트를 보냅니다. `restart`는
답을 다시 쓸 때 화면의 글을 바꿉니다. Slack과 Teams가 함께 쓰는 진행 형식은 없습니다.
[점진적 대화](operator-console-progressive-conversations-ko.md)를 참고하세요.

## 6. 세션 모델 + 기억

대화는 Console이 관리합니다. 최근 64개를 메모리에 두고 각각을 PostgreSQL에 저장하므로 새로 고치거나 다시
시작해도 유지됩니다. 답하는 중에 화면을 닫아도 답은 끝까지 작성되어 저장됩니다.

### 6.1 세션 필드

세션에는 id, 소유자, 제목, 차례가 있습니다. 차례에는 질문, 답, 모델, 출처, 확인 상태, 시각이 있습니다. 세션은
소유자만 열 수 있습니다.

### 6.2 지속성 규칙

- **위치:** `state_kv`의 `chat:session:<id>` 키입니다. 저장할 때마다 감사 기록을 남깁니다.
- **크기:** 최대 200차례, 1 MiB입니다. 더 커지면 오래된 차례부터 제거합니다.
- **기억:** 이후 답에 쓸 메모를 `chat:memory:owner:<id>`에 저장할 수 있습니다.
- **평가:** 답에 대한 투표는 질문 기록과 함께 저장합니다.
- **구현되지 않은 것:** 일정 기간이 지난 대화의 자동 삭제, 학습 동의 설정, 예약 브리핑, 끝난 대화의 내용을
  쓰는 검토입니다. `conversation_record`와 `conversation_turn` 테이블이 있지만 쓰는 곳은 없습니다.

### 6.3 의도적으로 저장하지 않는 것

- 모델의 숨은 추론
- 첨부한 파일의 내용. 메모리에서 분석하고 버립니다.

### 6.4 Working 맥락 조립 (턴 수 제한 없음)

대화가 길어져도 프롬프트가 끝없이 커지지 않습니다.

- Console은 최근 10차례를 보냅니다.
- Operator 서비스는 메시지 16개, 24,000자까지만 유지합니다. 버려야 할 때는 모델 공급자가 프롬프트 캐시를 다시
  쓸 수 있도록 네 개씩 버립니다.
- 근거는 질문마다 새로 읽습니다. 이전 답에서 가져오지 않습니다.

**구현되지 않은 것.** 오래된 차례의 요약, 질문과 관련된 오래된 차례 검색, 고정된 사실, 프롬프트에 무엇이
들어갔는지에 대한 저장된 목록입니다. 설계 규칙은
[맥락 선택 정책](../decisioning/context-selection-policy-ko.md)에 있습니다.

## 구현 상태

### 구현 범위

| 영역 | 상태 | 현재 파일 | 참고 |
|------|------|-----------|------|
| 근거, 확인, 저장된 세션이 있는 채팅 | implemented | `console_rs/src/domains/chat/`; `console_rs/src/repos/chat/`; `crates/adapters/fdai-http-runtime/src/axum_server/part2_dispatch_axum_request.rs` | 세션은 Console이 관리하고 답은 Operator 서비스가 씁니다. |
| 런타임 설정 | implemented | `config/runtime-settings-catalog.json`; `crates/adapters/fdai-http-runtime/src/runtime_settings_store.rs` | 저장된 값은 약 30초 안에 실행 중인 서비스에 적용됩니다. |
| 도구, 내레이터, 채널 인터페이스 | not-started | 없음 | 같은 이름으로 구현된 것이 없습니다. |
| 실행 중인 에이전트에게 묻기 | not-started | 없음 | 에이전트가 저장한 기록으로 답합니다. |
| 오래된 차례의 요약과 검색 | not-started | 없음 | 최근 차례만 사용합니다. |

### 구현 이력

제거된 Python 구현을 포함한 날짜별 이력은
[구현 원장](../../roadmap-implementation/interfaces/operator-console-runtime-model.md)에 있습니다.

### 남은 작업

- [ ] 일정 기간이 지난 대화를 삭제합니다.
- [ ] 오래된 차례에 요약이나 검색이 필요한지 결정합니다.
- [ ] 질문을 큰 모델로 자동으로 옮길지 결정합니다.
