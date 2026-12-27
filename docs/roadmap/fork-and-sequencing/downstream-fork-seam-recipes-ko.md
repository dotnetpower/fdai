---
title: Fork Seam Recipe 조리서
translation_of: downstream-fork-seam-recipes.md
translation_source_sha: 31c1b3256d802d01122815aa112512b941828fae
translation_revised: 2026-11-30
---

# Fork Seam Recipe 조리서

다운스트림 포크가 바꾸고 싶어 할 만한 FDAI의 각 부분에 대해, 지금 어떻게 바꾸는지 또는 아직 바꿀 수
없는지를 설명합니다. 먼저 [다운스트림 포크 가이드](downstream-fork-guide-ko.md)를 읽으세요. 포크 모델, 유일한
강한 규칙, 업스트림 동기화는 그 문서가 다룹니다.

> **상태(2026-12-27):** 이 recipe는 교체 가능한 프로바이더를 담은 컨테이너가 있던 Python 버전용으로
> 작성되었습니다. 그 코드는 삭제되었고, Rust에는 컨테이너, 플러그인 로더, 포크 조립 루트가
> 없습니다. 아래 절은 Rust 버전을 설명하며, 제목은 기존 링크가 동작하도록 옛 이름을 유지합니다. Python
> recipe는 [Git 이력](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/docs/roadmap/fork-and-sequencing/downstream-fork-seam-recipes-ko.md)에
> 있습니다.

포크가 FDAI를 바꾸는 지원 방법은 네 가지입니다.

| 방법 | 용도 |
|------|------|
| 설정 | [`runtime-settings-catalog.json`](../../../config/runtime-settings-catalog.json)의 엔드포인트, 채널, 한도 |
| 카탈로그 또는 정책 파일 | [`rule-catalog/`](../../../rule-catalog)와 [`policies/`](../../../policies) 아래의 룰, 액션 타입, 온톨로지 선언 |
| Terraform 입력 | [`infra/variables.tf`](../../../infra/variables.tf)의 컴퓨팅, 데이터베이스, 네트워크, 이벤트 버스 선택 |
| 자체 크레이트 또는 서비스 | FDAI의 HTTP API나 이벤트 토픽을 호출하는 코드 |

서비스는 [프레임워크 표면](../../../scripts/lib/framework-surface.txt)에 속하므로 그 밖의 변경은 업스트림에서
해야 합니다. 모든 경계와 현재 한계는
[프로젝트 구조: 의존성 주입](../architecture/project-structure-dependency-injection-ko.md)에 있습니다.

### 5.1 Azure OpenAI 어댑터 (LlmBindings)

Azure OpenAI 배포는 Console 설정에서 선택합니다. Console은 확정된 모델을 저장하며, `LLM_RESOLVED_MODELS_PATH`로
다른 파일을 지정할 수 있습니다. 이 파일에는 배포 이름과 엔드포인트가 있으므로 절대 커밋하지 마세요. Azure
OpenAI가 아닌 프로바이더를 쓰려면 업스트림 변경이 필요합니다.

### 5.2 OperatorMemoryStore (in-memory / Postgres / custom)

교체할 수 있는 저장소가 없습니다. Console은 PostgreSQL의 `operator_memory` 테이블을 읽으며, 이 테이블에 쓰는 Rust
코드는 없습니다.

### 5.3 HilRejectMaterializer + second-approval 채널

교체할 수 있는 부분이 없습니다. Var는 승인 요청을
[`people.rs`](../../../services_rs/core-control-plane/src/agent_runtime/agents/people.rs)에서 관리합니다. Norns는 룰별
거절 횟수를 [`learn.rs`](../../../crates/core/fdai-agents/src/learn.rs)에서 세고, 사람이 제안 대부분을 거절하면 그
룰의 제안을 멈추자고 건의합니다.

### 5.4 WebSearchProvider

아직 만들지 않았습니다. 웹을 검색하는 서비스가 없습니다.

### 5.5 HilChannel (Teams / Slack / custom)

사람은 Console에서 승인 요청에 답합니다. 알림은 설정에 저장한 웹훅, Slack, Teams, 이메일 대상으로 전송됩니다.
[`operational_alert_dispatcher.rs`](../../../services_rs/core-control-plane/src/operational_alert_dispatcher.rs)를
참조하세요. 다른 시스템을 연결하려면 자체 서비스에서 일반 웹훅을 받으세요.

### 5.6 ScopeResolver (ARM id -> OperatorScope)

아직 만들지 않았습니다. 역할은 설치 전체에 적용되므로 포크에서 운영자를 일부 리소스로 제한할 수 없습니다.

### 5.7 CriticModel + JudgeModel (토론 활성화)

아직 만들지 않았습니다. Rust에는 비평 모델이나 판정 모델이 없습니다.

### 5.8 Rule 카탈로그 추가

1. [`rule-catalog/catalog/`](../../../rule-catalog/catalog) 아래에 룰을 YAML 파일로 추가하고, 업스트림이 쓰지 않는
   id 접두사를 사용합니다.
2. [`policies/`](../../../policies) 아래에 Rego 정책과 정책 테스트를 추가합니다.
3. [룰 작성 가이드](../../../rule-catalog/RULE_AUTHORING_GUIDE.md)를 따르고 `opa test policies/`를 실행합니다.

Core는 시작할 때 `FDAI_REPO_ROOT`의 트리에서 카탈로그를 동기화합니다. `-custom`과 `-overrides` 디렉터리는 읽지
않으므로, 새 파일은 업스트림 파일 옆에 두고 업스트림 파일은 바꾸지 마세요.

### 5.8a 온톨로지 ObjectType / LinkType 추가

선언을 참조하는 룰보다 먼저 [`rule-catalog/vocabulary/`](../../../rule-catalog/vocabulary) 아래에 추가합니다.
`FDAI_RULE_CATALOG_DIR`로 다른 카탈로그를 지정할 수 있습니다. Core는 잘못된 카탈로그를 통째로 거부합니다. 새
타입은 그 타입의 객체를 쓰는 코드가 있을 때까지 비어 있습니다. Azure 인벤토리 관찰기는 자체 매핑에 있는 타입만
기록합니다.

### 5.9 Risk 오버레이 (Rego)

지원하지 않습니다. 위험 표는 [`risk-classification.yaml`](../../../rule-catalog/risk-classification.yaml)이며 Core에
함께 컴파일됩니다. 포크는 프레임워크 표면을 바꾸지 않고는 이 표를 바꿀 수 없습니다. Owner는 Console에서
액션 타입마다 모드를 설정할 수 있습니다.

### 5.10 런타임 실패 모드와 판단 보류 계약

자체 코드도 서비스와 같은 방식으로 동작해야 합니다.

- 없거나 오래된 원본은 `unavailable`로 표시합니다. 정상이거나 빈 결과로 바꾸지 않습니다.
- 근거가 없으면 판단이 더 엄격해집니다. 근거가 없다고 변경을 허용하지 않습니다.
- 격리 실행기 호출이 실패하면 실행은 끝나지 않은 상태로 남고 화면에 보입니다.
- 요청을 보낸 뒤 시간이 초과되면 결과를 모르는 상태입니다. 다시 시도하기 전에 리소스를 읽으세요.

### 5.11 포크 종단 간 테스트

```bash
make gates      # 아키텍처, 위생, 마이그레이션 검사
make check      # 같은 게이트, 워크스페이스 빌드 검사, 전체 테스트
opa test policies/
```

Rust 테스트는 대상 코드 옆에 있습니다. 자체 크레이트의 테스트는 그 크레이트에 두고 업스트림 테스트를 끄지 마세요.

### 5.12 ActionType 카탈로그 추가

[`rule-catalog/action-types/`](../../../rule-catalog/action-types) 아래에 YAML 파일을 추가합니다. 새 액션 타입은
shadow에서 시작합니다. FDAI는 이를 판단하고 사람에게 물을 수 있지만,
[격리 실행기](../../../services_rs/isolated-executor/src/provider.rs)에 해당 코드가 생기기 전에는 아무것도 바꾸지
않습니다. 그 코드는 업스트림 변경입니다.

### 5.13 전달 어댑터 (커스텀 발행기)

아직 만들지 않았습니다. Rust에는 풀 리퀘스트 발행기도, 교체할 수 있는 전달 어댑터도 없습니다.
[`change_bridges.rs`](../../../crates/ports/fdai-ports/src/change_bridges.rs)의 트레이트는 배포 게이트와 ITSM 연결을
정의하지만 이를 구현한 코드는 없습니다.

### 5.14 Console ReadPanel 추가

패널 레지스트리가 없습니다. Console은 프레임워크 표면에 속하는 [`console_rs/`](../../../console_rs)에서 페이지를
만듭니다. 자체 데이터는 자체 웹 앱에서 보여 주거나 업스트림에 페이지를 제안하세요.

### 5.15 포크 진입점 (entry.py)

필요하지 않습니다. 각 서비스에는 자체 `main.rs`가 있고 설정으로 동작을 선택합니다. 자체 코드는 자체 크레이트와
자체 `main.rs`에 두고 FDAI 서비스 옆에 배포하세요. [`extensions_rs/`](../../../extensions_rs)의 크레이트는 어떤
서비스도 불러오지 않는 자리 표시입니다.

### 5.16 매뉴얼 증류 (`ManualSource` / `ManualClassifier` / `Distiller`)

아직 만들지 않았습니다. 운영 매뉴얼을 룰 후보로 바꾸는 Rust 코드는 없으며, 업로드한 문서는 온톨로지에 지식을
더할 뿐입니다. [5.8](#58-rule-카탈로그-추가)처럼 룰을
직접 작성하세요. 매뉴얼과 매뉴얼에서 만든 룰은 업스트림에 올리지 마세요.

### 5.17 기능 번들 등록

아직 만들지 않았습니다. 번들을 불러오거나 검사하거나 활성화하는 코드가 없습니다. 설계는
[기능 번들 수명 주기](../architecture/capability-bundle-lifecycle-ko.md) 문서가 소유합니다.

## 관련 문서

| 알아볼 내용 | 읽을 문서 |
|-------------|-----------|
| 포크 모델과 동기화 절차 | [다운스트림 포크 가이드](downstream-fork-guide-ko.md) |
| 설계 예시 | [포크 예시 버티컬](downstream-fork-example-vertical-ko.md) |
| 구현 상태 및 남은 작업 | [구현 원장](../../roadmap-implementation/fork-and-sequencing/downstream-fork-seam-recipes.md) |
