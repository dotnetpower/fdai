---
title: Downstream Fork 가이드
translation_of: downstream-fork-guide.md
translation_source_sha: 8d1e0ec90c2ea8786527d0218999905fe3c63665
translation_revised: 2026-11-30
---

# 다운스트림 포크 가이드

> **Pure-Rust 워크스페이스 전환:** [ADR-0005](../architecture/decisions/0005-pure-rust-runtime-cutover-ko.md)에 따라 보호되는 프레임워크 표면(`scripts/lib/framework-surface.txt`)은 이제 Pure-Rust 크레이트(`crates/core/fdai-domain-core/`, `crates/contracts/fdai-contracts/`, `crates/ports/fdai-ports/`, `services_rs/core-control-plane/`, `services_rs/operator-service/`, `tools_rs/fdai-xtask/`, `console_rs/`)를 대상으로 합니다. 다운스트림 포크는 Rust 트레이트 구현(`crates/ports/fdai-ports`), 확장 크레이트(`extensions_rs/`), `rule-catalog/` 오버레이로 사용자 지정하고 `make check`(`cargo test --workspace` + `fdai-xtask`)로 검증합니다.

다운스트림 FDAI 분포를 만들고 동기화 상태를 유지하며 지원되는 경계를 통해 기능을
제한하거나 확장하는 방법입니다. **포크 유지관리자**를 위한 단일 진입점입니다. 포크는
customization 프로파일을 패키지하며 배포, 테넌트, 환경, 운영 상태가 아닙니다.

업스트림 저장소는 의도적으로 범용하고 customer-agnostic 합니다
([generic-scope.instructions.md](../../../.github/instructions/generic-scope.instructions.md)).
포크에는 범용으로 유지할 수 없는 다운스트림 어댑터 구현, 카탈로그 또는 표현
오버레이가 들어갑니다. 배포 값, 테넌트 신원, 시크릿, 환경, 승격 상태는
배포 구성 또는 시크릿 저장소에 남습니다. 아래 규칙은 포크가 충돌 없이
업스트림과 sync하고 업스트림 이력에 customer 값이 들어가지 않게 합니다.

CI 러너 선택은 운영자가 별도로 결정합니다. 포크 표시만으로 탄력적 풀을 활성화하거나 게시
권한을 부여하거나 배포 대상을 선택하지 않습니다. 풀 플래그와 격리된 컨트롤러 자격증명은
소스 밖에서 구성하고, 기존 PR 승인과 프로덕션 소스 검증을 유지하며 활성화 전에 용량을
검증합니다. [CI 풀 설계](../deployment/deployment-resource-conventions-ko.md#명시적-ci-경로-전환과-독립-canary-검증)를 참조하세요.

전제 조건: DI 경계 카탈로그를 먼저
[project-structure.md § Customization via 의존성 주입](../architecture/project-structure-ko.md#customization-via-dependency-injection)에서
읽고, 이 가이드 전반에서 참조하는 T0/T1/T2 trust 라우터와 quality-
게이트 개념은
[architecture.instructions.md](../../../.github/instructions/architecture.instructions.md)를
읽으세요 (`.github/**`는 English-only). 독립적인 런타임 및 customization 축은
[ADR-0002](../architecture/decisions/0002-independent-runtime-axes-ko.md)를 읽으세요. 이 문서는
그 참조를 절차적 recipe로 바꿉니다.
[기존 구현 계획 호환성 기록](implementation-plan-ko.md)은 과거 제안 식별자만 보존합니다.
지원되는 포크 동작과 남은 작업은 이 가이드와 현재 담당 문서를 기준으로 확인하세요.

**목차**

1. [포크 모델 한눈에](#1-fork-모델-한눈에)
2. [Day-1 체크리스트](#2-day-1-체크리스트)
3. [유일한 강한 규칙](#3-유일한-강한-규칙)
4. [포크를 위한 저장소 레이아웃](#4-fork를-위한-저장소-레이아웃)
5. [경계 recipe](#5-seam-recipe)
   (LLM · OperatorMemoryStore · HilRejectMaterializer · WebSearch ·
   HilChannel · ScopeResolver · 비평자+Judge · Rule 카탈로그 · Rego
   오버레이 · 런타임 실패 모드 · 종단 간 테스트)
6. [업스트림 sync + 버전 pinning 전략](#6-upstream-sync-절차)
7. [Anti-pattern](#7-anti-pattern)
8. [다음 단계](#8-다음-단계)

**반복 용어.** "기본 비활성 가짜 (deny-by-default 가짜)" = 모든 호출에
대해 빈 / 거부를 반환하는 업스트림 in-memory 프로토콜 구현
(예: `NoOpWebSearchProvider`, `InMemoryHilChannel`) - 실제 어댑터
바인딩을 잊은 포크가 조용히 구멍을 열지 않고 안전하게 fail 하도록.
"Shadow-before-enforce" = 모든 새 ActionType은
`default_mode: shadow` (판단하고 로그만, 실행 없음)로 배포되고, 선언된
`promotion_gate`가 측정으로 green 확인된 뒤에만 `enforce`로 승격되는
불변식 -
[coding-conventions.instructions.md § 안전성](../../../.github/instructions/coding-conventions.instructions.md#safety)에
정의됨 (`.github/**`는 English-only).

포크가 추가한 모든 ActionType과 상태 변경 작업 흐름 단계는 헌법의 7개 안전조건을 모두
상속합니다. 프로바이더 연결, 카탈로그 항목, 환경 또는 포크 표시는 권한을 승격하거나
안전조건을 면제하거나 새 조합을 바로 강제 적용 모드로 바꾸지 않습니다.
업스트림의 예약 SLO burn 바인딩도 같은 경계를 따릅니다. 배포가 비어 있지 않은 카탈로그와
선택적 일정을 제공하며, telemetry가 없으면 재시도가 필요한 상태로 유지됩니다. 업스트림은
테넌트 일정, 범위, 자격 증명 또는 정상 결과 fallback을 제공하지 않습니다.
## 1. 포크 모델 한눈에

- **업스트림** = 이 저장소. 범용한 컨트롤 플레인 (코어 엔진, DI
  경계, 기본 비활성 가짜, 카탈로그 스키마) 배포.
- **포크** = 선택적인 다운스트림 분포. 지원되는 경계로 적용하는 구체적인 어댑터와
  기능, 카탈로그, 정책, 표현 오버레이를 포함합니다.
- **배포** = 업스트림 또는 포크의 running 인스턴스입니다. 테넌트 신원, 시크릿 참조,
  리소스 범위, 환경, 승격 상태를 출처 컨트롤 밖에서 제공합니다.
- **기여 방향**: 업스트림은 포크에서 절대 pull하지 않음. 포크가
  개선을 위해 업스트림 `main`에서 pull. 포크가 모든 고객에게 유용한
  변경을 만들면, 그 변경은 **고객 값이 제거**되고 독립적인 업스트림
  PR로 배포됩니다.

각 축은 독립 상태를 유지합니다.

| 축 | 예 | 포크가 선택하나요? |
|----|----|---------------------|
| 분포 | 업스트림, 다운스트림 포크 | 예, 출처/패키지 경계만 선택 |
| 선택적 버티컬 패키지 | 배포별 사용 가능 또는 사용 불가, 활성 또는 비활성 | 아니요 |
| 배포 환경 | dev, staging, 운영 | 아니요 |
| 근거 프로파일 | 권위 있는, 고정본 | 아니요 |
| 자율성 | 기능별 shadow, 강제 적용 | 아니요 |
| Human 및 실행기 신원 | Entra App 역할, Managed Identity | 아니요 |
| 설치 경로와 release channel | 소스, 오프라인 패키지, Hub 관리형; `DEV`, `RELEASE_CANDIDATE`, `RELEASE` | 아니요 |
| 승인 프로필 | 다중 운영자, 단독 운영자 프로덕션 | 아니요 |

하나의 포크는 배포가 없거나 서로 다른 환경에 여러 배포가 있을 수 있습니다.
업스트림도 직접 deploy할 수 있습니다. `.fdai-fork`, `FDAI_FORK`, `git config fdai.fork true`는
repository-integrity 검사만 활성화하며 런타임 코드는 이 값을 기준으로 분기하면 안 됩니다.

단일 명령 소스 배포와 그 무키 Trial은 업스트림과 포크에 동일하게 적용합니다. 포크 표시,
변경 없는 체크아웃, 산출물 서명은 사용권을 부여하거나 새 Trial을 시작하지 않습니다. 설치하는
작업 스테이션에 있는 업스트림 무결성 서명 키만
[설치 사용권](capability-licensing-ko.md#키-보유자-설치-사용권)을 선택하며, 모든 배포판은
패키지에 포함된 업스트림 무결성 공개 키로 사용권을 검증합니다. 설치 사용권은 문서에 담긴
배포판, 설치, 배포 digest와 정확히 일치하는 곳에서만 권한을 주므로, 포크는 다른 설치의 사용권을
재사용할 수 없습니다. Trial 검사,
[만료 워터마크](capability-licensing-ko.md#trial-만료-워터마크), 그 키는 프레임워크 표면에
속하므로 포크는 이를 수정하거나 숨기거나 바꾸면 안 됩니다. 업그레이드할 때 설치에 연결된
기록을 보존해야 합니다. 다른 설치에 바인딩된 기록을 제공하는 포크는 어떤 권한도 받지 못하며,
런타임 적용은
포크가 제공하는 검사가 아니라 공용 라이선스 사용권 판정기를 통해 이뤄집니다. 영속 Trial
저장소, 그 Core 구성, 고정 시각 활성화 작성자, AKS 소스 배포 연결, AKS 키 보유자 사용권 발급은
이미 있으며, Container Apps
런타임의 바인딩 입력은 [소스 배포](../deployment/source-deployment-ko.md)의 남은 과제입니다.

선택적 [사용권 수락 입력](capability-licensing-ko.md#선택적-전체-사용권-수락-입력)은 비공개 저장
어댑터를 바꿀 수 있지만 패키지의 발급자 신뢰, 정확한 결속, Trial 시계·기준 시점이나 워터마크를
바꾸지 않습니다. 기밀 전달 묶음은 전달 경로이지 포크의 사용권이나 권한이 아닙니다.

선택적 버티컬 패키지도 포크 경계와 독립적입니다. 예를 들어
[`fdai-cost-governance`](../architecture/finops-package-architecture-ko.md)는 검토된 업스트림
또는 다운스트림 이미지에 포함한 뒤 각 배포에서 활성화하거나 비활성화할 수 있습니다. 패키지
사용 가능 상태, 배포 활성화, principal 접근 권한, 작업별 shadow 또는 enforce 모드는 서로
독립적인 결정으로 유지합니다. 비용 거버넌스를 숨기기 위한 목적으로 고객 포크를 만들지 말고,
포크 감지를 데이터 수집, Console 탐색 또는 실행 자세를 선택하는 데 사용하지 않습니다. 기본
전용 프로필은 패키지 자산을 제외하고 호환성 또는 패키지 테스트는 활성화된 패키지를 명시적으로 구성합니다.
패키지의 그래프 구체화와 이벤트 게시는 별개입니다. 패키지는 버스 토픽을 등록하지 않고 검토된
그래프 수명 주기 객체를 구체화할 수 있습니다. `AgentSpec.owns`는 업스트림만 변경할 수 있으며
게시 가능한 단일 작성자 객체 타입만 나열합니다.

downstream 확장 패키지는 자체 팩터리, 리소스 로더, 준비 상태 형식, 검토된 어댑터를 위한
문서화된 권한 중립 facade 하나를 노출할 수 있습니다. 포크 구성 루트는 비공개 모듈에 직접
접근하지 않고 이 facade를 가져올 수 있습니다. Core는 계속 선택 패키지를 가져올 수 없으며
공개 export는 검색 가능성만 바꿉니다. 가용성, 활성화, 사용자 접근, 작업 모드, 승인,
promotion 또는 실행 권한을 선택할 수 없습니다.

## 2. Day-1 체크리스트

포크에서 첫 `git commit` 전에 이것들을 하세요.

1. **Fresh clone에서 기준선이 green인지 확인**: `uv sync` 후
  `scripts/verify.sh --all`을 실행합니다. 이 fresh-clone 경계는 명시적인 전체
  리포지토리 검사입니다. 손대지 않은 체크아웃에서 업스트림 테스트 스위트가
   fail하면 포크 코드 추가 전에 멈추고 진단 - 포크는 red 기준선을
   절대 상속하지 말 것.
2. **구별되는 기본 브랜치 이름으로 clone** (선택적이지만 권장):
  `fork/main` 또는 `distribution/main` - `git push`가 실수로 업스트림을
   대상으로 하지 않도록.
3. **`git remote -v` 확인**: `origin`이 `dotnetpower/fdai`이
   아니라 포크 저장소를 가리켜야 함. 한 번 실수하면 고객 커밋이
   업스트림으로 leak될 가능성이 있음.
4. **포크의 CI에서 시크릿 검사 활성화** - 업스트림의
   `scripts/quality/repository/check-punctuation.sh`,
   `scripts/quality/repository/check-guids.sh`, `scripts/quality/architecture/check-core-imports.sh`,
   `scripts/quality/localization/check-translations.sh` 재사용. **이것만으로는
   충분하지 않습니다.** `check-guids.sh`는 `8-4-4-4-12` hex 형식에만
   매치 - 고객 리소스 이름, 엔드포인트, bearer 토큰 접두사, 짧은 계정
   id는 catch 하지 못합니다. Fork-specific 정규식 패턴 (같은 스타일의
   `check-customer-tokens.sh`)을 추가: 고객이 사용하는 리소스 이름
   접두사 (`acme-prod-*`), hostname 접미사 (`*.customer.example`),
   API 토큰 접두사 (있다면: `sk-...`, `xoxb-...`, `Bearer eyJ`),
   짧은 계정 id (12자리 AWS, 6-hex GCP project 접두사). OSS
   시크릿 scanner (`gitleaks`, `trufflehog`)도 함께 실행.
5. Azure 테넌트 / 구독 id, 고객 리소스 이름, 엔드포인트, 또는
   시크릿을 **절대 커밋하지 마세요**. 런타임에 환경 또는 Key Vault에서
   로드. 모든 SDK-family 시크릿 (API 키, 연결 문자열, 패스워드
   포함 DSN)은
   `fdai.shared.providers.secret_provider.SecretProvider`를
   경유 - 프로토콜 계약이 값의 로그 기록 / 영속을 금지.
6. Fork-owned 모듈을 위한 **`fork/` 최상위 디렉터리 생성**. 여기가
  composition-root 재정의, 어댑터, 룰 추가가 사는
   곳. `core/`는 100% 업스트림 유지.
7. **`Cargo.toml`에 포크 패키지 등록**: `fork/` 디렉터리를
   `[tool.setuptools.packages.find]` (또는 사용 중인 빌드 백엔드의
   대응 설정)에 추가하고, 프로세스 진입점을 `[project.scripts]`에
   등록. 업스트림 `pyproject`가 동작하는 기준선을 배포; 포크 편집은
   최소한의 delta.
8. **조립 루트를 wire**: 업스트림 `default_container(...)`를
   가져오기하고 포크가 소유한 경계를 swap하기 위해 `dataclasses.replace`를
   적용하는 얇은 Python 모듈. 프로세스 진입점을 업스트림의 `__main__`
   대신 이 모듈에서 가져오기하도록 이름 변경.
9. **업스트림 sync 설정**: `git 원격 add 업스트림
   https://github.com/dotnetpower/fdai.git`. 첫 divergence 전에
   [업스트림 sync 절차](#upstream-sync-절차)를 한 번 예행 연습.

## 3. 유일한 강한 규칙

[`framework-surface.txt`](../../../scripts/lib/framework-surface.txt)에 나열된 경로는 편집하지
마세요. Core, composition, 공유 계약과 프로바이더, 에이전트, 기능 라이선싱 런타임 연결, 영속 Trial
저장소와 활성화 작성자, trust 패키지, Trial 만료 워터마크의 상태 게시자, Operator 표시, Console 워터마크, 스키마 및
저장소 지침의 definition은 업스트림이 소유합니다.
포크는 자체 패키지에서 경계를 통해 구현, 카탈로그 항목 및 overlay를 추가합니다.

[포크 커스터마이제이션 skill](../../../.github/skills/fork-customization/SKILL.md)을 결정 절차로
사용하세요. 경계가 없으면 업스트림 이슈를 열거나 포크 로컬 wrapper를 조립합니다. Definition을
patch하지 마세요. `check-protected-paths.sh`는 포크 모드에서 이 경계를 강제하고 서명된 무결성
manifest는 오프라인 framework-surface drift를 탐지합니다. 같은 업스트림 키가 라이선스에도
서명하므로, 검사기는 정확한 매니페스트 형태만 받아들이고 다른 서명 문서는 어느 모드에서든
거부합니다.

체크아웃을 언제든 오프라인으로 검증하세요:

```bash
scripts/integrity/check-integrity.sh        # 서명 + 콘텐츠, 완전 오프라인
```

`scripts/verify.sh`의 `framework-integrity` 게이트가 서명된 매니페스토가
존재하면 이를 자동으로 실행합니다.

Executable productization gate는 package 계약을 검증하고 휠을 빌드합니다. 별도 focused
integration test가 project 환경에서 deployment CLI를 실행합니다. Clean isolated wheel 설치는
release-batch 검사이며 두 로컬 결과만으로 입증되지 않습니다. 이 검사들은 double-build 비교를
통한 재현 가능한 signed 번들 구성도 입증하지 않습니다. 현재 automatic-version 작업 흐름은 버전
메타데이터와 태그만 게시합니다. 포크에서 이를 보호되는 release 배치, signed 번들 게시 또는 설치
게이트로 간주해서는 안 됩니다.

업스트림 서명자 체크아웃에서 추적되는 pre-commit wrapper는 품질 게이트가 스냅샷을 만들기 전에
준비 영역의 Git 인덱스를 해시하고 갱신한 매니페스트와 서명을 인덱스에 직접 기록합니다. 작업 트리
사본은 수정하지 않습니다. 따라서 일부만 준비한 프레임워크 파일은 준비한 내용만 증명하며, 관련 없는
작업 트리 무결성 변경은 해당 세션에서 계속 사용할 수 있습니다. Pre-push 검증은 게시 전에 커밋된
스냅샷을 계속 확인합니다. 인덱스 생성은 준비된 매니페스트의 기존 `generated_at` 값을 유지하므로
pre-commit을 반복 실행해도 바이트가 같은 결과를 만듭니다.

## 4. 포크를 위한 저장소 레이아웃

권장 형태:

```
customer-x-fork/
  fork/
    __init__.py
    composition_root.py    # upstream default_container() + replace() 호출
    entry.py               # 고객 프로세스 진입 (upstream의 __main__.py 대체)
    adapters/
      web_search.py        # 구체적 WebSearchProvider
      hil_channel.py       # 구체적 HilChannel (Teams / Slack)
      scope_resolver.py    # ARM-id -> OperatorScope 파서
    rules/
      customer.yaml        # 고객별 rule catalog 추가
    overlays/
      risk_gate.rego       # 고객별 risk ceiling overlay
  <upstream tree, 변경 없음>
```

`fork/` 아래 모든 것이 고객 소유. 업스트림 파일은 byte-identical 유지,
단 `Cargo.toml` 예외 (포크는 자체 패키지 + 진입점 추가 가능).

## 5. 경계 recipe

각 recipe는 동일한 형태: **언제 재정의할지**, **경계**, **바인딩
방법**, **테스트 방법**. 모든 스니펫은 Python 3.12+와 업스트림 패키지가
`fdai`로 가져오기 가능하다고 가정.

Per-seam 조리서는 별도 파일에 위치:
[downstream-fork-seam-recipes-ko.md](downstream-fork-seam-recipes-ko.md).
Recipe는 연결 순서로 정렬 (ObjectType이 이를 참조하는 Rule 전에,
ActionType이 이를 이름 지정하는 Rule 전에 landing):

[2026-07-06 standard-set 기록](implementation-plan-ko.md)은 과거 식별자와 테스트되는 M1.2
probe 집합만 보존합니다. 현재 포크 도입 순서가 아니므로 이 가이드와 각 recipe가 연결하는
focused owner 문서를 사용하세요.

| Recipe | 주제 |
|--------|------|
| [5.1](downstream-fork-seam-recipes-ko.md#51-azure-openai-어댑터-llmbindings) | Azure OpenAI 어댑터 (`LlmBindings`) |
| [5.2](downstream-fork-seam-recipes-ko.md#52-operatormemorystore-in-memory--postgres--custom) | `OperatorMemoryStore` (in-memory / Postgres / custom) |
| [5.3](downstream-fork-seam-recipes-ko.md#53-hilrejectmaterializer--second-approval-채널) | `HilRejectMaterializer` + second-approval 채널 |
| [5.4](downstream-fork-seam-recipes-ko.md#54-websearchprovider) | `WebSearchProvider` |
| [5.5](downstream-fork-seam-recipes-ko.md#55-hilchannel-teams--slack--custom) | `HilChannel` (Teams / Slack / custom) |
| [5.6](downstream-fork-seam-recipes-ko.md#56-scoperesolver-arm-id---operatorscope) | `ScopeResolver` (ARM id -> `OperatorScope`) |
| [5.7](downstream-fork-seam-recipes-ko.md#57-criticmodel--judgemodel-debate-활성화) | `CriticModel` + `JudgeModel` (토론 활성화) |
| [5.8](downstream-fork-seam-recipes-ko.md#58-rule-catalog-추가) | Rule 카탈로그 추가 |
| [5.8a](downstream-fork-seam-recipes-ko.md#58a-ontology-objecttype--linktype-추가) | 온톨로지 `ObjectType` / `LinkType` 추가 |
| [5.9](downstream-fork-seam-recipes-ko.md#59-risk-overlay-rego) | Risk 오버레이 (Rego) |
| [5.10](downstream-fork-seam-recipes-ko.md#510-런타임-실패-모드와-abstain-계약) | 런타임 실패 모드와 abstain 계약 |
| [5.11](downstream-fork-seam-recipes-ko.md#511-fork-end-to-end-테스트) | 포크 종단 간 테스트 |
| [5.12](downstream-fork-seam-recipes-ko.md#512-actiontype-카탈로그-추가) | `ActionType` 카탈로그 추가 |
| [5.13](downstream-fork-seam-recipes-ko.md#513-delivery-adapter-커스텀-publisher) | 전달, incident-platform, on-call 프로바이더 연결 |
| [5.14](downstream-fork-seam-recipes-ko.md#514-console-readpanel-추가) | Console `ReadPanel` 추가 |
| [5.15](downstream-fork-seam-recipes-ko.md#515-fork-진입점-entrypy) | 포크 진입점 (`entry.py`) |
| [5.16](downstream-fork-seam-recipes-ko.md#516-매뉴얼-증류-manualsource--manualclassifier--distiller) | 매뉴얼 증류 (`ManualSource` / `ManualClassifier` / `Distiller`) |
| [5.17](downstream-fork-seam-recipes-ko.md#517-capability-bundle-등록) | `CapabilityBundle` 등록과 시작 시 cross-validation |

**독립 업스트림 vertical 패키지**는 포크 overlay나 새 seam recipe가 아닙니다. 검토된
`fdai-cost-governance` 배포판은 테넌트 값, 배포 상태, 사용자 접근 또는 자율성을 선택하지 않고
하나의 exact 온톨로지 프로필(활성 release에 핀 고정)과 기존 고정 pantheon을 연결합니다. 해당 업스트림 수명 주기는 [FinOps
패키지 전달 계획](finops-package-delivery-plan-ko.md)을 참조하세요.
이 계획의 정적 다이어그램 사양과 생성된 자산은 업스트림 문서 산출물입니다. 포크는 이를 변경
없이 동기화하며, 이 산출물은 편집 가능한 경계를 추가하거나 포크 경계를 넓히지 않습니다.
보호된 Cost Governance 수명 주기, 관찰 및 독립 검토 workflow도 업스트림 전달 제어입니다.
포크는 지원되는 패키지, 프로바이더, 정책 데이터 및 배포 입력을 제공할 수 있지만 해당 workflow의
이름을 바꾸거나 로컬 근거를 실제 근거로 다시 표시하거나 검토 증적 정의를 교체하거나 원본 증적
재생 의미를 바꾸거나 독립 검토를 우회할 수 없습니다. 또한 관찰 workflow의 root
lockfile-frozen 검증 toolchain을 교체할 수 없습니다. 플랫폼 인증과 관측을 시작하기 전에 관측
workflow는 지정된 대상 커밋의 `required` CI 검사가 성공할 때까지 최대 20분 기다립니다. 제한
시간 안에 성공하지 않으면 실행을 차단합니다.

**새 비즈니스-오브젝트 버티컬 구축**: non-Resource ObjectType
수명 주기 (아키텍처-리뷰 제안, compliance-attestation 레코드,
incident-postmortem 작업 흐름)을 추가하는 포크에는
[downstream-fork-example-vertical-ko.md](downstream-fork-example-vertical-ko.md)
에 stitch된 walkthrough가 있음. 범용 `GovernanceProposal` 예시를
사용하고 위의 모든 recipe를 필요 순서로 cross-reference.

**Copy-ready shipped 예제**: 업스트림에 더 작은 종단 간 참조도
배포됨 - **`ops.change-summary`** on-demand `resource-group` 변경 요약
생성기. 6개 파일 (ObjectType `ChangeSummary`, LinkType `summarizes`,
ActionType `ops.publish-change-summary`, 룰 `ops.change-summary`, Rego,
Markdown 템플릿)과 1개 테스트 파일
([`services/core-control-plane/tests/verticals/test_change_summary_example.py`](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/services/core-control-plane/tests/verticals/test_change_summary_example.py))
이 최소 작동 scaffold를 구성. 포크는 6개 파일을 복사해 자기 비즈니스
오브젝트로 이름 변경 하면 수명 주기 추가 전에 이미 green 기준선. 위 walkthrough는
작업 흐름이 검토자와 multi-step 승인을 필요로 할 때 그 위에 무엇이 자라는지
보여줌.

**계약 모델 확장 (드물게)**: 일곱 개 도메인 계약 모듈은
[`services/core-control-plane/src/fdai/shared/contracts/models/`](../../../crates/contracts/fdai-contracts/src/migrated/workflow_catalog/models.rs)
아래에 있으며 (`event.py` / `action.py` / `rule.py` / `incident.py` /
`ontology.py` / `workflow.py` / `document.py`), 전부 패키지 파사드에서 re-export 됩니다.
포크가 정당하게 bespoke 계약을 필요로 한다면 `ContractBase` (내부
`_Base` 의 공개 별칭) 를 상속하세요. 네 가지 불변식 (`extra=forbid`,
`frozen`, `str_strip_whitespace`, `validate_default`) 를 `model_config`
재선언 없이 상속받습니다:

```python
from fdai.shared.contracts.models import ContractBase, SemVer

class ForkAuditNote(ContractBase):
    schema_version: SemVer
    note_text: str
```

업스트림 모델은 편집 **금지** ([`check-protected-paths.sh`](../../../scripts/integrity/check-protected-paths.sh))
로 가드되는 framework 표면). 포크는 자기 자신의 패키지 하위에 서브
모듈을 추가하세요.

## 6. 업스트림 sync 절차

포크는 업스트림 `main`을 스케줄로 pull하여 건강을 유지 (매주가 좋은
기본값). 포크가 `core/`를 절대 편집하지 않고 고객 값을 절대 커밋하지
않으므로, 병합은 일반적으로 clean.

### 6.1 버전 pinning 전략

"업스트림 `main`을 매주 track"은 aspirational; 실무에서 포크는
**known-good 업스트림 참조**에 pin하고 pin을 의도적으로 advance 해야
SHOULD. 수용 가능한 두 전략:

1. **Tag에 pin** (권장). 업스트림은 이정표 경계에서 semver-adjacent
   태그를 컷. 포크의 `Cargo.toml`이 업스트림 패키지에 의존한다면
   (또는 포크의 `git subtree` / submodule 포인터가) 그 태그를 참조.
   Pin advance는 리뷰된 PR: 업스트림 CHANGELOG 읽기, 포크 테스트 스위트
   실행, 그 다음 advance.
2. **`upstream/main`의 SHA에 pin** with stated cadence. 같은 아이디어,
   더 굵은 granularity. 업스트림이 pre-1.0인 동안 적합.

**Breaking 프로토콜 변경**. 경계 프로토콜의 메서드 시그니처를 바꾸는
업스트림 변경은 breaking으로 태그되지 않더라도 breaking 변경으로 다룸.
업스트림 정책은 한 release 동안 새 프로토콜을 old와 함께 배포한 뒤
old를 제거; 포크는 그 구간 안에 마이그레이션을 완료해야 함. 모든
sync에서 `crates/ports/fdai-ports/src/**` +
`services_rs/core-control-plane/src/composition/` 차이를 확인.

### 6.2 Sync 워크플로

```bash
# 일회성 설정
git remote add upstream https://github.com/dotnetpower/fdai.git

# 매 sync
git fetch upstream --tags
git checkout main
git merge upstream/main            # 또는 rebase - 팀 선택
# Conflict 해결 (fork 규칙 준수 시 일반적으로 zero)
./scripts/quality/repository/check-punctuation.sh     # sanity gate
./scripts/quality/localization/check-translations.sh
uv run pytest -q services_rs/core-control-plane/tests/ fork/services_rs/core-control-plane/tests/  # 전체 스위트
git push origin main
```

병합이 `core/` 내부에 충돌을 landing하면, 이는 포크가 강한 규칙을
조용히 위반했다는 신호. 포크 측 편집을 revert하고, 변경을 조립
루트 또는 어댑터로 이동, sync 재실행.

## 7. Anti-pattern

절대 하지 말 것. 이 중 어떤 것이든 merge-blocker:

- 포크 어디에든 **Azure 테넌트 id, 구독 id, 리소스 이름,
  엔드포인트, 시크릿을 커밋**. 환경 또는 Key Vault에서 `SecretProvider`로
  로드. 업스트림의 `check-guids.sh`는 `8-4-4-4-12` GUID 형식만 catch -
  고객 리소스 이름, hostname, bearer 토큰은 catch 하지 못합니다. 포크는
  자체 정규식 게이트 + OSS 시크릿 scanner를 계층 해야 함 (§2 항목 4 참조).
- **`crates/core/fdai-domain-core/src/**` 또는 `services_rs/core-control-plane/src/composition/` 파일을
  in-place 수정**. 포크는 이 모듈들에서 `import`해야 하지만 (그것이
  경계의 요점), 편집해서는 안 됩니다. 모든 커스터마이제이션은
  `default_container(...)`가 반환한 컨테이너에 `dataclasses.replace()`를
  거쳐 감. [유일한 강한 규칙](#3-유일한-강한-규칙) 참조.
- **`rule-catalog/schema/**` 편집**. 스키마를 넓히지 말고 포크 고유
  id 이름 공간 하에 새 카탈로그 항목 추가로 확장.
- **CI를 green으로 만들기 위해 업스트림 테스트 비활성화**. 업스트림
  테스트가 포크를 블록하면 업스트림 설계 변경이 필요하다는 신호 -
  issue 열기.
- **관찰 모드 없이 fork-added 액션을 자동 실행**. Shadow-before-
  강제 적용 불변식은 fork-added ActionType에도 업스트림 ActionType에
  적용되는 것과 정확히 동일하게 적용.
- **고객 신원을 담은 변경을 back-contribute**. 포크에서 업스트림으로
  가는 모든 PR은 고객 이름, id, 엔드포인트, 비공개 데이터셋 참조가
  반드시 scrub됨.
- 페어링된 English 소스의 `translation_source_sha`를 업데이트하지 않고
  **`-ko.md` 번역 커밋**. 업스트림의 `check-translations.sh` 게이트는
  fork-added 사용자가 보는 문서에도 적용됨.

## 8. 다음 단계

- [project-structure-ko.md § Customization via 의존성 주입](../architecture/project-structure-ko.md#customization-via-dependency-injection) -
  이 가이드가 operational 화하는 DI 경계 카탈로그.
- [architecture.instructions.md](../../../.github/instructions/architecture.instructions.md) -
  T0/T1/T2 trust 라우터, quality 게이트, risk 게이트, 포크의 룰이 흘러
  들어가는 living-rules 발견 루프 (`.github/**`는 English-only).
- [coding-conventions.instructions.md](../../../.github/instructions/coding-conventions.instructions.md) -
  안전성 불변식, shadow-mode 기본값, async-Protocol 계약, 포크가
  상속하는 docs-first + docs-after 규칙 (`.github/**`는 English-only).
- [deploy-and-onboard-ko.md](../deployment/deploy-and-onboard-ko.md) - 포크가
  프로비저닝하는 Azure 리소스 인벤토리 (Container Apps, Event Hubs,
  Postgres, Key Vault, ...).
- [prompt-composition-ko.md](../decisioning/prompt-composition-ko.md) - Evolving system
  프롬프트의 전체 설계 (Base + 작업 묶음 + 도구 매니페스트 + Operator
  Memory + 토론).
- [csp-neutrality-ko.md](../architecture/csp-neutrality-ko.md) - 포크가 Azure 리소스
  레이어를 대체 구현으로 교체하는 방법.
- [`docs/runbooks/`](../../runbooks) - 포크의 on-call이 실행하는 운영
  절차 (exemption 작업 흐름, HIL 에스컬레이션, 롤백, 인시던트 재생).
  Fork-specific 런북은 `fork/runbooks/` 아래 두고 업스트림 템플릿을
  참조.
- [capability-licensing-ko.md](capability-licensing-ko.md) - 이미지로 배포하는
  분포가 권한을 활성화하는 방법: 이미지 안의 공개 키,
  배포 설정의 서명된 토큰, available 축 전용 권한. License는 읽기 전용
  기능을 회수할 수 없으므로, 포크는 운영자가 무엇을 볼 수 있는지는
  전혀 막지 않으면서 무엇을 할 수 있는지만 통제할 수 있습니다. 토큰은 이미지 다이제스트나
  배포에 연결하십시오. 연결 없는 토큰은 그것을 읽을 수 있는 누구에게나 동작합니다. 포크는 조립 단계에서
  고정 예상 `distribution_id`만 제공하며, 검증은 항상 패키지에 포함된 업스트림 무결성 공개 키를
  사용하고 환경 값으로 토큰 이름을 바꿀 수 없습니다.
  Core와 `fdaictl`은 경과 UTC 시간 30일을 넘는 서명 기간을 거부하고 릴리스 발급과 점검은 각각 독립 Ed25519 검증
  경로를 사용합니다. 발급은 새 비공개 출력에만 쓰고 기존 토큰 파일을 교체하지 않습니다.
  release 키 입력은 크기가 제한된 비차단 일반 파일이며, 비공개 키는 현재 UID가 소유하고 mode
  `0600`이어야 합니다. 토큰 파일에는 앞뒤 공백이나 끝 줄 바꿈 없이 정확한 정본 토큰만
  기록합니다.
- [generic-scope.instructions.md](../../../.github/instructions/generic-scope.instructions.md) -
  모든 포크가 준수하는 customer-agnostic 스코프 계약.

## 업스트림 변경 사항

| 날짜 | 변경 | 포크에 대한 영향 |
|------|------|-----------------|
| 2026-09-01 | Framework와 FrameworkControl이 `interface-implementations/Identifiable.yaml`에 Identifiable로 등록 | 온톨로지 카탈로그를 상속하는 포크가 두 개의 권고 전용 객체 유형을 얻습니다. 포크 커스터마이즈 seam은 변경되지 않았습니다. |

## 관련 문서

| 알아볼 내용 | 읽을 문서 |
|-------------|-----------|
| 구현 상태 및 남은 작업 | [구현 원장](../../roadmap-implementation/fork-and-sequencing/downstream-fork-guide.md) |
