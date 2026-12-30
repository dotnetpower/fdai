---
title: Downstream Fork 가이드
translation_of: downstream-fork-guide.md
translation_source_sha: 4fc682c0daf34d03fae0e5c95aea09e47d117b76
translation_revised: 2026-11-30
---

# 다운스트림 포크 가이드

> **상태(2026-12-27):** 이 가이드는 Rust 버전을 설명합니다. Python 버전에는 교체 가능한 프로바이더를 담은
> 컨테이너가 있었지만 Rust에는 없으므로, 포크는 설정, 카탈로그 파일, Terraform 입력, 자체 크레이트로
> 사용자 지정합니다. [`framework-surface.txt`](../../../scripts/lib/framework-surface.txt)의 보호 표면에는 Core와
> Operator 서비스, 공유 크레이트, `fdai-xtask`, Console, 카탈로그 스키마, 지침이 들어갑니다.
> [`extensions_rs/`](../../../extensions_rs)의 크레이트는 어떤 서비스도 불러오지 않는 자리 표시입니다.

다운스트림 FDAI 분포를 만들고 동기화 상태를 유지하며 지원되는 경계를 통해 기능을
제한하거나 확장하는 방법입니다. **포크 유지관리자**를 위한 단일 진입점입니다. 포크는
customization 프로파일을 패키지하며 배포, 테넌트, 환경, 운영 상태가 아닙니다.

업스트림 저장소는 의도적으로 범용하고 customer-agnostic 합니다
([generic-scope.instructions.md](../../../.github/instructions/generic-scope.instructions.md)).
포크에는 범용으로 유지할 수 없는 다운스트림 어댑터 구현, 카탈로그 또는 표현
오버레이가 들어갑니다. 배포 값, 테넌트 신원, 시크릿, 환경, 실제 적용 상태는
배포 구성 또는 시크릿 저장소에 남습니다. 아래 규칙은 포크가 충돌 없이
업스트림과 sync하고 업스트림 이력에 customer 값이 들어가지 않게 합니다.

CI 러너 선택은 운영자가 별도로 결정합니다. 포크 표시만으로 탄력적 풀을 활성화하거나 게시
권한을 부여하거나 배포 대상을 선택하지 않습니다. 풀 플래그와 격리된 컨트롤러 자격증명은
소스 밖에서 구성하고, 기존 PR 승인과 프로덕션 소스 검증을 유지하며 활성화 전에 용량을
검증합니다. [CI 풀 설계](../deployment/deployment-resource-conventions-ko.md#명시적-ci-경로-전환과-독립-canary-검증)를 참조하세요.

전제 조건: 경계 카탈로그인
[프로젝트 구조: 의존성 주입](../architecture/project-structure-dependency-injection-ko.md#주입-가능한-seams)을
먼저 읽고, 이 가이드 전반에서 참조하는 T0/T1/T2 trust 라우터와 quality-
게이트 개념은
[architecture.instructions.md](../../../.github/instructions/architecture.instructions.md)를
읽으세요 (`.github/**`는 English-only). 독립적인 런타임 및 customization 축은
[ADR-0002](../architecture/decisions/0002-independent-runtime-axes-ko.md)를 읽으세요. 이 문서는
그 참조를 절차적 recipe로 바꿉니다.
[기존 구현 계획 호환성 기록](implementation-plan-ko.md)은 과거 제안 식별자만 보존합니다.
지원되는 포크 동작과 남은 작업은 이 가이드와 현재 담당 문서를 기준으로 확인하세요.

**목차**

1. [포크 모델 한눈에](#1-포크-모델-한눈에)
2. [Day-1 체크리스트](#2-day-1-체크리스트)
3. [유일한 강한 규칙](#3-유일한-강한-규칙)
4. [포크를 위한 저장소 레이아웃](#4-포크를-위한-저장소-레이아웃)
5. [경계 recipe](#5-경계-recipe)
   (LLM · OperatorMemoryStore · HilRejectMaterializer · WebSearch ·
   HilChannel · ScopeResolver · 비평자+Judge · Rule 카탈로그 · Rego
   오버레이 · 런타임 실패 모드 · 종단 간 테스트)
6. [업스트림 sync + 버전 pinning 전략](#6-업스트림-sync-절차)
7. [Anti-pattern](#7-anti-pattern)
8. [다음 단계](#8-다음-단계)

**반복 용어.** "Shadow-before-enforce" = 모든 새 ActionType은
`default_mode: shadow` (판단하고 로그만, 실행 없음)로 배포되고, 선언된
`promotion_gate`가 측정으로 green 확인된 뒤에만 `enforce`로 전환되는
불변식 -
[coding-conventions.instructions.md § 안전성](../../../.github/instructions/coding-conventions.instructions.md#safety)에
정의됨 (`.github/**`는 English-only).

포크가 추가한 모든 ActionType과 상태 변경 작업 흐름 단계는 헌법의 7개 안전조건을 모두
상속합니다. 프로바이더 연결, 카탈로그 항목, 환경 또는 포크 표시는 권한을 실제 적용으로 전환하거나
안전조건을 면제하거나 새 조합을 바로 강제 적용 모드로 바꾸지 않습니다.

## 1. 포크 모델 한눈에

- **업스트림** = 이 저장소. 범용한 컨트롤 플레인 (코어 엔진, 서비스, Console, 카탈로그 스키마) 배포.
- **포크** = 선택적인 다운스트림 분포. 지원되는 경계로 적용하는 자체 크레이트와
  기능, 카탈로그, 정책, 표현 오버레이를 포함합니다.
- **배포** = 업스트림 또는 포크의 running 인스턴스입니다. 테넌트 신원, 시크릿 참조,
  리소스 범위, 환경, 실제 적용 상태를 출처 컨트롤 밖에서 제공합니다.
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
기록을 보존해야 합니다. 다른 설치에 연결된 기록을 제공하는 포크는 어떤 권한도 받지 못하며,
런타임 적용은
포크가 제공하는 검사가 아니라 공용 라이선스 사용권 판정기를 통해 이뤄집니다. 소스 설치는 새 Container
Apps 또는 AKS 배포를 Trial이나 사용권에 연결합니다. [소스 배포](../deployment/source-deployment-ko.md)를
참조하세요.

선택적 [사용권 수락 입력](capability-licensing-ko.md#선택적-전체-사용권-수락-입력)은 비공개 저장
어댑터를 바꿀 수 있지만 패키지의 발급자 신뢰, 정확한 결속, Trial 시계·기준 시점이나 워터마크를
바꾸지 않습니다. 기밀 전달 묶음은 전달 경로이지 포크의 사용권이나 권한이 아닙니다.

선택적 버티컬 패키지도 포크 경계와 독립적입니다. 패키지 사용 가능 상태, 배포 활성화, principal 접근 권한,
작업별 shadow 또는 enforce 모드는 서로 독립적인 결정으로 유지합니다. Rust에는 아직 이런 패키지가 없으며,
[FinOps 패키지](../architecture/finops-package-architecture-ko.md)는 설계입니다. 기능을 숨기기 위한 목적으로 고객
포크를 만들지 말고, 포크 감지를 데이터 수집, Console 탐색 또는 실행 자세를 선택하는 데 사용하지 않습니다.
어떤 에이전트가 토픽에 게시할 수 있는지는 업스트림만 바꿀 수 있습니다
([`spec.rs`](../../../crates/core/fdai-agents/src/spec.rs)).



## 2. Day-1 체크리스트

포크에서 첫 `git commit` 전에 이것들을 하세요.

1. **Fresh clone에서 기준선이 green인지 확인**: 게이트, 워크스페이스 빌드 검사, 전체 테스트를 실행하는
   `make check`를 실행합니다. 손대지 않은 체크아웃에서 검사가 실패하면 포크 코드 추가 전에 멈추고
   진단하세요. 포크는 red 기준선을 절대 상속하지 않아야 합니다.
2. **구별되는 기본 브랜치 이름으로 clone** (선택적이지만 권장):
  `fork/main` 또는 `distribution/main` - `git push`가 실수로 업스트림을
   대상으로 하지 않도록.
3. **`git remote -v` 확인**: `origin`이 `dotnetpower/fdai`이
   아니라 포크 저장소를 가리켜야 함. 한 번 실수하면 고객 커밋이
   업스트림으로 leak될 가능성이 있음.
4. **포크의 CI에서 시크릿 검사를 활성화**하세요. 공개 파일에서 실제 구독, 테넌트, 객체 id를 거부하는
   업스트림의 `cargo run -p fdai-xtask -- check-public-ids`를 재사용합니다. 이 검사는 고객에 대해 아무것도
   모르므로 **이것만으로는 충분하지 않습니다.** 고객이 사용하는 리소스 이름 접두사 (`acme-prod-*`),
   hostname 접미사 (`*.customer.example`), API 토큰 접두사 (`sk-...`, `xoxb-...`, `Bearer eyJ`)를 찾는
   포크 전용 패턴을 추가하세요. OSS 시크릿 scanner (`gitleaks`, `trufflehog`)도 함께 실행합니다.
5. Azure 테넌트 / 구독 id, 고객 리소스 이름, 엔드포인트, 또는
   시크릿을 **절대 커밋하지 마세요**. 런타임에 환경 또는 Key Vault에서
   로드하고, 시크릿을 로그에 쓰지 않습니다.
6. 포크가 소유한 크레이트, 서비스, 런북을 위한 **`fork/` 최상위 디렉터리를 만듭니다**. 프레임워크 표면은
   100% 업스트림으로 유지합니다.
7. **`Cargo.toml`에 자체 크레이트 등록**: `fork/` 아래의 각 크레이트를 워크스페이스 `members`에 추가합니다.
   포크 편집은 최소한의 차이로 유지합니다.
8. **자체 코드에 자체 진입점을 두세요**: 자체 `main.rs`가 있는 크레이트를 만들어 FDAI 서비스 옆에
   배포합니다. 업스트림 서비스의 `main.rs`는 편집하지 마세요.
9. **업스트림 sync 설정**: `git remote add upstream
   https://github.com/dotnetpower/fdai.git`. 첫 divergence 전에
   [업스트림 sync 절차](#6-업스트림-sync-절차)를 한 번 예행 연습.

## 3. 유일한 강한 규칙

[`framework-surface.txt`](../../../scripts/lib/framework-surface.txt)에 나열된 경로는 편집하지
마세요. Trial과 사용권 검사, 그 워터마크를 포함해 이 파일들은 업스트림이 소유합니다. 포크는 대신 카탈로그
항목, 설정, 자체 크레이트를 추가합니다.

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

CI와 pre-push 훅이 이 검사를 실행합니다. 훅은
[`check-protected-paths.sh`](../../../scripts/integrity/check-protected-paths.sh)도 실행하며, 이 검사는 업스트림
저장소에서는 경고하고 포크에서는 차단합니다. `scripts/verify.sh`는 둘 다 실행하지 않습니다.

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
    crates/                        # 자체 Rust 크레이트와 서비스
    runbooks/                      # 고객별 런북
  rule-catalog/
    catalog/<prefix>.*.yaml        # 업스트림 룰 옆에 두는 자체 룰
    action-types/<prefix>.*.yaml   # 자체 액션 타입
  policies/<prefix>/               # 자체 룰의 Rego 정책
  <upstream tree, 변경 없음>
```

`fork/` 아래의 모든 것과 자체 접두사가 붙은 모든 파일은 고객이 소유합니다. 업스트림 파일은 `Cargo.toml`과
`Cargo.lock`을 제외하고 byte-identical로 유지합니다 (포크는 자체 크레이트를 추가할 수 있음). `-custom`과
`-overrides` 디렉터리는 아무것도 읽지 않으므로 룰과 정책은 업스트림 파일 옆에 둡니다.

## 5. 경계 recipe

각 recipe는 한 부분을 지금 어떻게 바꾸는지, 또는 아직 바꿀 수 없는지를 설명합니다.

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
| [5.7](downstream-fork-seam-recipes-ko.md#57-criticmodel--judgemodel-토론-활성화) | `CriticModel` + `JudgeModel` (토론 활성화) |
| [5.8](downstream-fork-seam-recipes-ko.md#58-rule-카탈로그-추가) | Rule 카탈로그 추가 |
| [5.8a](downstream-fork-seam-recipes-ko.md#58a-온톨로지-objecttype--linktype-추가) | 온톨로지 `ObjectType` / `LinkType` 추가 |
| [5.9](downstream-fork-seam-recipes-ko.md#59-risk-오버레이-rego) | Risk 오버레이 (Rego) |
| [5.10](downstream-fork-seam-recipes-ko.md#510-런타임-실패-모드와-판단-보류-계약) | 런타임 실패 모드와 abstain 계약 |
| [5.11](downstream-fork-seam-recipes-ko.md#511-포크-종단-간-테스트) | 포크 종단 간 테스트 |
| [5.12](downstream-fork-seam-recipes-ko.md#512-actiontype-카탈로그-추가) | `ActionType` 카탈로그 추가 |
| [5.13](downstream-fork-seam-recipes-ko.md#513-전달-어댑터-커스텀-발행기) | 전달, incident-platform, on-call 프로바이더 연결 |
| [5.14](downstream-fork-seam-recipes-ko.md#514-console-readpanel-추가) | Console `ReadPanel` 추가 |
| [5.15](downstream-fork-seam-recipes-ko.md#515-포크-진입점-entrypy) | 포크 진입점 (entry.py) |
| [5.16](downstream-fork-seam-recipes-ko.md#516-매뉴얼-증류-manualsource--manualclassifier--distiller) | 매뉴얼 증류 (`ManualSource` / `ManualClassifier` / `Distiller`) |
| [5.17](downstream-fork-seam-recipes-ko.md#517-기능-번들-등록) | `CapabilityBundle` 등록과 시작 시 cross-validation |

**독립 업스트림 vertical 패키지**는 포크 overlay나 새 seam recipe가 아닙니다. 업스트림이 이를 제공하는
방법은 [FinOps 패키지 제공 계획](finops-package-delivery-plan-ko.md)이 설명합니다. 그 문서의 정적 다이어그램
사양과 생성 자산은 업스트림 문서 산출물입니다. 포크는 이를 변경 없이 동기화하며, 이 자산은 편집 가능한
경계를 추가하거나 포크 범위를 넓히지 않습니다.

**새 비즈니스-오브젝트 버티컬 구축**: non-Resource ObjectType
수명 주기 (아키텍처-리뷰 제안, compliance-attestation 레코드,
incident-postmortem 작업 흐름)을 추가하는 포크에는
[downstream-fork-example-vertical-ko.md](downstream-fork-example-vertical-ko.md)
에 stitch된 walkthrough가 있음. 범용 `GovernanceProposal` 예시를
사용하고 위의 모든 recipe를 필요 순서로 cross-reference.

**Copy-ready shipped 예제**: 업스트림에는 더 작은 참조인 **`ops.change-summary`** on-demand
`resource-group` 변경 요약 생성기도 있습니다. 6개 파일 (ObjectType `ChangeSummary`, LinkType `summarizes`,
ActionType `ops.publish-change-summary`, 룰 `ops.change-summary`, Rego, Markdown 템플릿)이 선언의 형태를
보여 줍니다. Rust에서는 룰이 판단하는 요청을 기록하는 수집기가 없어서 이 룰이 결정을 내리지 않습니다
([`rule.rs`](../../../crates/core/fdai-agents/src/rule.rs)). 위 walkthrough는 작업 흐름에 검토자와 multi-step
승인이 필요할 때 그 위에 무엇이 자라는지 보여 줍니다.

**계약 확장 (드물게)**: 공유 계약은
[`check-protected-paths.sh`](../../../scripts/integrity/check-protected-paths.sh)가 보호하는 프레임워크 표면의
[`fdai-contracts`](../../../crates/contracts/fdai-contracts/src)에 있습니다. 이를 편집하지 말고 자체 크레이트에
자체 타입을 정의하세요.

## 6. 업스트림 sync 절차

포크는 업스트림 `main`을 스케줄로 pull하여 건강을 유지 (매주가 좋은
기본값). 포크가 `core/`를 절대 편집하지 않고 고객 값을 절대 커밋하지
않으므로, 병합은 일반적으로 clean.

### 6.1 버전 pinning 전략

"업스트림 `main`을 매주 track"은 aspirational; 실무에서 포크는
**known-good 업스트림 참조**에 pin하고 pin을 의도적으로 advance 해야
SHOULD. 수용 가능한 두 전략:

1. **Tag에 pin** (권장). 업스트림은 이정표 경계에서 semver-adjacent
   태그를 컷. Pin advance는 리뷰된 PR: 차이를 읽고, 포크 테스트 스위트를 실행하고, 그 다음 advance.
2. **`upstream/main`의 SHA에 pin** with stated cadence. 같은 아이디어,
   더 굵은 granularity. 업스트림이 pre-1.0인 동안 적합.

**Breaking 변경**. 두 버전 사이에 HTTP API나 이벤트 형식이 그대로라고 약속하지 않습니다. 모든 sync에서
`migrations/`, `crates/contracts/fdai-contracts/`, `config/runtime-settings-catalog.json`의 차이를 읽고 자체
서비스를 그 변경에 맞춰 테스트하세요.

### 6.2 Sync 워크플로

```bash
# 일회성 설정
git remote add upstream https://github.com/dotnetpower/fdai.git

# 매 sync
git fetch upstream --tags
git checkout main
git merge upstream/main            # 또는 rebase - 팀 선택
# Conflict 해결 (fork 규칙 준수 시 일반적으로 zero)
make check                         # 게이트, 빌드 검사, 전체 테스트
cargo run -q -p fdai-xtask -- check-translations
git push origin main
```

병합이 `core/` 내부에 충돌을 landing하면, 이는 포크가 강한 규칙을
조용히 위반했다는 신호. 포크 측 편집을 revert하고, 변경을 설정, 카탈로그 파일
또는 자체 크레이트로 이동, sync 재실행.

## 7. Anti-pattern

절대 하지 말 것. 이 중 어떤 것이든 merge-blocker:

- 포크 어디에든 **Azure 테넌트 id, 구독 id, 리소스 이름,
  엔드포인트, 시크릿을 커밋**. 환경 또는 Key Vault에서 로드하세요. 업스트림의
  `check-public-ids`는 구독, 테넌트, 객체 id만 잡으며, 고객 리소스 이름, hostname, bearer 토큰은
  잡지 못합니다. 포크는 자체 정규식 게이트 + OSS 시크릿 scanner를 더해야 합니다 (§2 항목 4 참조).
- `crates/core/fdai-domain-core/`나 `services_rs/core-control-plane/` 같은 **프레임워크 표면의 파일을
  in-place 수정**. [유일한 강한 규칙](#3-유일한-강한-규칙) 참조.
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
  **`-ko.md` 번역 커밋**. 업스트림의 `fdai-xtask check-translations` 게이트는
  fork-added 사용자가 보는 문서에도 적용됨.

## 8. 다음 단계

- [프로젝트 구조: 의존성 주입](../architecture/project-structure-dependency-injection-ko.md) -
  이 가이드가 절차로 옮기는 경계 카탈로그.
- [architecture.instructions.md](../../../.github/instructions/architecture.instructions.md) -
  T0/T1/T2 trust 라우터, quality 게이트, risk 게이트, 포크의 룰이 흘러
  들어가는 living-rules 발견 루프 (`.github/**`는 English-only).
- [coding-conventions.instructions.md](../../../.github/instructions/coding-conventions.instructions.md) -
  안전성 불변식, shadow-mode 기본값, 포크가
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
- [capability-licensing-ko.md](capability-licensing-ko.md) - 설치가 Trial이나 사용권을 얻는 방법과, 어느
  쪽도 읽기 전용 기능을 숨길 수 없는 이유. 검증은 항상 패키지에 포함된 업스트림 무결성 공개 키를
  사용하므로 포크가 직접 사용권을 발급할 수 없습니다.
- [generic-scope.instructions.md](../../../.github/instructions/generic-scope.instructions.md) -
  모든 포크가 준수하는 customer-agnostic 스코프 계약.

## 업스트림 변경 사항

| 날짜 | 변경 | 포크에 대한 영향 |
|------|------|-----------------|
| 2026-09-01 | Framework와 FrameworkControl이 `interface-implementations/Identifiable.yaml`에 Identifiable로 등록 | 온톨로지 카탈로그를 상속하는 포크가 두 개의 권장만 표시 객체 유형을 얻습니다. 포크 커스터마이즈 seam은 변경되지 않았습니다. |

## 관련 문서

| 알아볼 내용 | 읽을 문서 |
|-------------|-----------|
| 구현 상태 및 남은 작업 | [구현 원장](../../roadmap-implementation/fork-and-sequencing/downstream-fork-guide.md) |
