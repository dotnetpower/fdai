---
title: Runtime Parity - Authoritative Local Development 및 Test Fixture
translation_of: dev-and-deploy-parity.md
translation_source_sha: e4a72766592127feaacacf334debfd47700532b2
translation_revised: 2026-11-30
---
# 런타임 동등성 - 권위 있는 로컬 개발 및 테스트 고정본

> **Pure-Rust 런타임 전환:** [ADR-0005](../architecture/decisions/0005-pure-rust-runtime-cutover-ko.md)에 따라 로컬과 배포 런타임 모두 Pure-Rust Axum 바이너리(`make console-v4-up`, `make release-hub-up`, `make lifecycle-hub-up`, `make rust-fullstack-up`, `deploy_rs/Dockerfile.distroless`), `migrations/` 순수 SQL 마이그레이션, `cargo test --workspace` 및 `fdai-xtask` 검증을 사용합니다.

명시적으로 선택하는 VS Code 작업 `lifecycle: serve example hub (8090)`과
`lifecycle: serve example release hub (8091)`은
`~/.local/state/fdai/lifecycle-preview`에 이미 준비된 로컬 Lifecycle Hub 및 Release Hub
상태를 미리 보여 줍니다. 두 CLI는 `127.0.0.1`에만 바인딩합니다.
각각 한 인스턴스만 허용하는 이 선택적 작업은 Console 전체 스택 시작에 포함되지 않으며,
서명 키를 초기화하거나 배포 대상을 선택하거나 실행 권한을 부여하지 않습니다.

[GitHub 지식 소스](../../runbooks/knowledge-github-sources-ko.md)는 로컬과 배포 환경에서 같은
Operator 경로, Owner 재검증, 버전 검사, 자격 증명 참조 및 제한된 Core 판독기를 사용합니다.
Operator는 GitHub 자격 증명이나 광범위한 지식 접근 권한 없이 기존 저장소 기록을 읽습니다.
익명 공개 접근은 구성된 토큰을 빌려 쓰지 않으며 비공개 접근에는 배포 GitHub App이
필요합니다. 필수 조건이 없으면 사용 불가 또는 대기 상태를 유지하고 고정본으로 연결을
대체하지 않습니다. 소스 검증은 콘텐츠를 색인하거나 스캔을 활성화하지 않습니다.
설치된 환경에서 인증된 수명 주기는 테스트 및 공개 공급자 근거와 구분합니다.

Local profile과 deployed profile 모두 Core Bragi가 Pantheon topic을 쓰기 전에 `operator.post-turn-review.requests`를 통해 Operator post-turn review를 라우팅합니다.

Post-turn review는 로컬과 semantic transport가 구성된 경우 모두 같은 logical `object.post-turn-review` 묶음을 사용합니다. Local mechanics 근거는 deployed restart 또는 transport receipt를 대체하지 않습니다.
**목표**: 자동화 테스트는 결정론적이고 시크릿 없이 실행하며, 기본 로컬 및 배포 런타임은 같은 헤드리스 관찰 우선 SRE Agent입니다. 읽기 전용 Console과 엔터프라이즈 신원 추가 기능을 명시적으로 선택한 경우에만 대화형 Console이 권위 있는 Azure 상태를 표시합니다. Azure 배포는 **배포자 권한과 리전 카탈로그로 프로비저닝할 리소스를 선택**합니다. 별도 `docs site: serve (4321)` 작업은 루프백에서 공개 문서만 미리 보여 주며 런타임 권한을 부여하지 않습니다. 세 명제가 동시에 참입니다:
- **자동화 테스트 truth**: pytest와 committed mock은 결정론적 가짜를 사용할 수 있습니다. 명시적 test-fixture 빌더를 사용하며 Azure 관측 상태로 표현하지 않습니다.
- **Full-stack 로컬 truth**: `Console Web: Full Stack`은 명시적 추가 기능 프로필이며 배포와 같은 App 역할 검사를 적용하는 브라우저 Entra sign-in을 사용합니다. 기본 헤드리스 프로필에는 테넌트 id, 브라우저 시크릿, Graph 권한, HIL 채널 또는 실행기 바인딩이 필요하지 않습니다. Azure CLI는 읽기 프로바이더 자격 증명만 제공합니다. 출처가 없으면 사용 불가 또는 명시적 빈으로 표시하며 생성 예제로 대체하지 않습니다.
- **Deploy truth**: `terraform apply` 가 CSP-neutral 컨트랙트의 Azure 측 실현체를 생성. **LLM 부분은 배포자-스코프**: 초기화 해석기가 배포자 아이덴티티를 대상 리전 카탈로그와 대조해 **배포자가 만들 권한이 있는 것만** 프로비저닝하고, resolved `{capability → deployment}` 매핑과 해석기 입력 출처 이력을 산출물에 기록합니다. 독립 배포 service는 inactive revision 2개를 보존하므로 보호된 apply가 apply 이전 current revision과 exact last-ready rollback baseline을 모두 유지할 수 있습니다. Core 안전조건 근거는 정확한 배포 소스 revision을 결속하고, Isolated 실행은 기본값이 꺼진 명시적 권한 전환 transition에서만 기존 결속되지 않은 명령을 허용하며, 복구 효과 수신은 타입이 지정된 agent relay 이후 구성된 Heimdall observer 신원만 허용합니다. 격리된 공개 `dev` 경로는 검증된 Azure CLI 사람을 Terraform 관리 principal로 결합할 수 있지만, 보호된 경로는 안정 deploy UAMI를 유지하고 runtime 실행은 별도 신원에 남습니다. VS Code 터미널은 사용자 소유 `~/.local/bin`을 PATH 앞에 추가하여 시스템 경로나 권한을 변경하지 않고 checksum으로 고정된 `azd` bootstrap을 찾습니다.
일회용 시나리오 정리도 같은 권한 분리를 유지합니다. `destroy-plan`은 `plan-only`
환경에서 실행되고 `terraform plan -destroy -refresh=false`로 정확한 삭제 주소를
표시하며 임시 배포 권한이나 네트워크 권한을 부여하지 않습니다. 별도로 검토한
`destroy` 요청만 정확한 확인값과 함께 범위가 제한된 권한을 얻고 삭제 계획을 적용할
수 있습니다. 계획 전용 결과는 변경 권한을 부여하지 않습니다.
컴퓨트 전용 장애 리허설을 위해 시나리오 랩은 기본 전체 프로필을 유지하면서
`data_services_enabled = false`, `runner_vnet = null`,
`SCENARIO_LAB_KUBELOGIN_LOGIN_MODE=azurecli` 설정으로 프라이빗 MySQL, Azure OpenAI,
러너 VNet 피어링 의존성을 생략하는 경량 구성을 지원합니다.
모든 프로파일은 **하나의 컨트롤 경로**를 공유하며 composition-root 어댑터와 자격 증명만 다릅니다([project-structure.md § Customization via 의존성 주입](../architecture/project-structure-ko.md#customization-via-dependency-injection)). 로컬과 배포 프로필은 LLM 라우팅 및 인시던트 탐지에 고정된 같은 의미 절대 범위를 불러옵니다. 활성 상태인 버전 지정 구성 값만 이 범위 안에서 달라질 수 있으며 어느 프로필도 선언에서 권한을 도출할 수 없습니다. 검토된 docstring은 기존 경계를 기록하며 별도 런타임을 만들거나 상태 소유권을 변경하거나 고정본을 허용하지 않습니다. 공유 인증기는 브라우저 Entra 및 로컬 Azure CLI 신원의 범위가 제한된 검증 사용자명을 IAM 표시 변환 결과로 전달합니다. 권한 부여는 계속 안정적인 `oid`와 검증된 App 역할만 사용합니다. 실제 Azure 클라이언트 추가는 fork-side 주입이며 `core/`를 편집하지 않습니다. Teams Workflows 엔드포인트 구성도 같은 동등성 규칙을 따릅니다. 로컬 Operator Service는 URL을 도메인이 분리된 키 자료로 암호화하고 루프백 데이터베이스에는 암호문만 저장하며, 배포 환경은 단일 시크릿으로 범위가 제한된 전용 Managed Identity를 통해 버전이 지정된 Key Vault 시크릿을 씁니다. 두 모드 모두 테스트 전에 저장된 버전을 확인하고 시크릿이 없는 메타데이터만 반환합니다. 저장은 로컬 또는 배포 A2/A4의 명시적 활성화와 분리됩니다. 표준 `console: prepare full stack` 작업은 `FDAI_LOCAL_TEAMS_NOTIFICATION_ACTIVATION=1`을 통해 로컬 프로필의 활성화 결정을 명시적으로 설정하며, 스크립트를 직접 실행하면 기본적으로 비활성 상태를 유지합니다. 런타임 환경 캐시는 이 값과 선택적 Kubernetes 수명 주기 플래그를 다이제스트에 결속하므로 두 입력 중 하나를 변경하면 항상 환경을 다시 생성합니다.
독립 운영 근거 검증기도 같은 동등성 규칙을 따릅니다. 로컬 실행은 루프백 전용으로 유지하고, 배포는 시작 전에 전용 비실행기 신원, 호출자 인증, 실행기 앵커 사전 점검, 자체 역할 재확인을 갖춘 별도 내부 워크로드를 렌더링합니다.
인벤토리 무효화는 두 프로필에서 같은 읽기 경로를 사용합니다. Core가 정규화된 관측을 커밋한 뒤 Operator 역할이 SELECT 전용 watermark를 읽습니다. 인증된 SSE에는 Resource 또는 프로바이더 payload가 없으며 Console은 같은 범위가 제한된 인스턴스 변환 결과를 다시 읽습니다. 로컬과 배포 프로필은 구성된 Azure 아이덴티티와 네트워크 경로만 다릅니다. 교차 출처 스트림 재현은 허용된 출처, 메서드 또는 자격 증명 범위를 넓히지 않고 인증된 `Authorization`과 범위가 제한된 `Last-Event-ID` 헤더를 허용합니다.
공유 Operator 데이터 출처 매니페스트도 두 프로필에서 Assurance Twin 읽기 경로 3개를 같은 서비스 로컬 변환 결과에 할당합니다. 이 소유권은 PostgreSQL이 구성되지 않았을 때 명시적인 사용 불가 이유를 보고하며 WARA, 비용 거버넌스 또는 다른 경로의 권한을 바꾸지 않습니다. 두 프로필 모두 전용 보낼 편지함 수명 주기 facade를 사용하며 PostgreSQL과 이벤트 버스가 구성된 경우에만 재시도 가능한 Incident 개입 작업자를 시작합니다. 같은 준비 상태 검사는 해당 작업자가 중지되면 서비스 준비를 차단하며 Console 또는 Operator API에 실행 권한을 부여하지 않습니다. 신뢰된 복구 observer 신원은 조건 없는 Core 서비스 binding이며 선택적 Teams 승인 구성에 의존하지 않습니다.
WAF 및 CAF 평가 소비자도 같은 동등성 규칙을 따릅니다. 로컬과 배포 Operator 프로필은 같은 논리 토픽을 사용하고 같은 변경 불가능한 스냅샷을 검증하며 같은 PostgreSQL 변환 결과를 씁니다. 배포 러너에는 평가 전송자 역할이 없으므로 보호된 실제 검증 워크플로는 의도적으로 감사 전용입니다. 해당 결과물은 Operator 변환 결과를 대신하지 않습니다. 두 프로필은 실행 위치 선택을 바꾸지 않고 자격 증명 생성에 기존 adapters 공개 모듈을 사용합니다.
AKS fleet 인벤토리는 두 프로필에서 같은 정확한 managed cluster ARM 신원과 Core 소유 수명 주기 범위 마이그레이션을 사용하며, 배포는 해당 managed cluster 리소스에만 읽기 신원 권한을 부여합니다. 검토 목록은 각 영속 키를 본문의 정확하고 불투명한 검토 신원과 대조합니다. 통제된 코호트 반입도 같은 동등성 규칙을 따릅니다. 테스트는 정규화한 합성 고정본을 사용하고 배포 환경은 묶음당 관측값을 1,000개로 제한하며 각 관측 다이제스트를 묶음과 exporter workflow에 연결한 뒤 private PostgreSQL에서 멱등 재생을 검증합니다. 산출물은 군, 리비전, 프로토콜, 출처, 승인 또는 권한을 선택할 수 없고, 빈 군별 allowlist는 exporter workflow와 정책 항목이 함께 추가될 때까지 어떤 출처도 신뢰하지 않습니다.
Cost Governance 공개 전달도 같은 동등성 규칙을 따릅니다. 두 프로필은 비용 데이터를 반환하기 전에 내용이 없는 승인 증적을 하나 영속화하고 감사 영속화가 실패하면 응답을 차단하며, 변경할 수 없는 증적에 같은 400일 보존, 30일 삭제 유예, 법적 보존 및 tombstone 계약을 적용합니다. 비용 분석도 하나의 예약 실행 계약을 사용합니다. 로컬 실행은 원본을 명시적으로 활성화한 뒤 운영자의 기존 Azure CLI 읽기 신원만 사용하고 배포는 전용 읽기 전용 관리 ID를 사용합니다. 두 프로필은 동일한 범위가 제한된 실행 증적과 분석 스냅샷을 영속합니다. 현재 partial tick 또는 현재 snapshot을 보존한 refresh 실패는 degraded 프로세스 준비 상태를 충족하지만 누락된 facet과 실패는 명시적으로 유지합니다. snapshot이 없거나 오래되면 준비되지 않은 상태로 남고 Sample 데이터를 선택하지 않습니다. 예약 작업은 `DecisionCase`, 승인 또는 실행 요청을 만들지 않습니다. 로컬 고정본은 실제 W7 근거가 되지 않습니다.
Console 관리형 담당 체계 후보는 로컬과 배포 환경에서 같은 영속 StateStore 레코드와 Saga 감사를 사용합니다. 선택적 GitOps 어댑터만 공급자 자격 증명이 필요합니다.

## 전수조사 - 로컬 동작 vs Azure 필요
테스트 맥락 명령은 로컬과 배포 프로필에서 같은 영속 발신함 facade와 준비 상태 의존성을 사용합니다. import를 모아도 테스트 고정본을 활성화하거나 실행 권한을 부여하지 않습니다.
로컬 준비는 의존성이나 프로바이더 작업 전에 OPA를 확인하며, VS Code 작업 터미널은 사용자 설치 도구를 찾도록 `~/.local/bin`을 포함합니다. 모델 파일을 선택하면 해당 파일의 정확한 `LLM_RESOLVED_MODELS_SHA256`을 Operator 환경에 전달하고, 시작 시 확인값이 없거나 파일이 변경되었으면 차단합니다. 로컬 Console 준비 과정은 Terraform 상태를 초기화하거나 읽지 않습니다. 활성 Azure CLI 구독에서 명시적인 `FDAI_LOCAL_RESOURCE_GROUP`을 검증하고, 프로세스 환경에 값이 없으면 Git에서 무시되는 `console/.env.local`에서 서버 소유 설정 하나만 읽을 수 있습니다. 키가 중복되면 안전하게 차단하며 범위를 환경 캐시 다이제스트에 포함합니다. 한 번 성공적으로 실행한 뒤에는 이전 소유자 전용 생성 범위를 재사용할 수 있습니다. PostgreSQL과 Redpanda는 로컬로 유지합니다. 범위 안에서 Function App이 정확히 하나일 때만 개발 운영 게이트웨이를 연결하고, audience는 로컬 Operator Service와 공유하는 검증된 비공개 `VITE_MSAL_API_SCOPE`에서 추출합니다. 로컬 Console에는 실행기 신원을 제공하지 않으며, Azure 변경에는 영속 승격 근거, 필요한 사람 승인, 안전조건 및 독립 효과 검증이 계속 필요합니다. HTTP 생존 확인과 `pantheon_ready`만으로 소비자 준비 상태나 대화 추론 성공을 입증할 수는 없습니다.

로컬 PostgreSQL 튜닝은 개발 전용 설정이며 배포 환경에 대응하는 설정이 없습니다. 런타임 컨테이너는 WAL을 zstd로 압축하고 WAL을 512 MB로 제한하며 256 MB `/dev/shm`을 사용합니다. Azure Database for PostgreSQL은 관리형 매개변수를 유지합니다. 자세한 내용은 저장소 runbook이 소유합니다.
2026-07-21 기준. "자동화 테스트"는 테스트 실행기가 실행하는 pytest 또는 committed mock을 뜻합니다. "Full-stack 로컬"은 운영자에 브라우저 Entra를 사용하고 서버 측 Azure 어댑터에 현재 Azure CLI 맥락을 사용하는 VS 코드 compound launch입니다. 테스트 고정본은 이 launch 프로파일에서 활성화되지 않습니다. [배포된 AKS 자격 증명](runtime-deployment-profiles-ko.md#신원-및-secret)은 명시적 연합 인증을 사용하고 Container Apps는 기존 MI를 유지합니다. Thor의 격리된 실행기는 [런타임 배포 프로파일](runtime-deployment-profiles-ko.md#연결된-신원으로-kubernetes-인증)이 소유하는 기본 비활성 상태의 정확한 Kubernetes API 및 공개 CA 계약으로만 연결할 수 있습니다. 이 연결은 역할을 부여하거나 로컬 권한을 바꿀 수 없습니다. 로컬 실행 위치 정책과 이벤트/역할/승인 경계는 바뀌지 않으며 모의 토큰 테스트는 실제 연합 인증이나 권한의 근거가 아닙니다.
### 자동화 테스트에서 완전 동작 (Azure 불필요)
| 서브시스템 | 로컬 백엔드 | 비고 |
|-----------|-------------|------|
| T0 결정론 엔진 | `opa` 바이너리 + Rego 정책 + 룰 카탈로그 | 100% 오프라인; CI 동등성 게이트가 증명 |
| Rule 카탈로그 로더 + shadow eval 파이프라인 | 파일시스템 YAML | 클라우드 콜 없음 |
| Risk 게이트 + 승격 레지스트리 | 인-메모리 `ActionPromotionRegistry` | 경계 스왑 가능 |
| 실행기 + 리소스 잠금 | 인-프로세스 | 고정본 전용이며 interactive 실행기가 아님 |
| 감사 + T2 복구 상태 | `InMemoryStateStore` (hash-chain 검증) | prod 백엔드 = Postgres이며 같은 증적/경로 키가 결정론적 채팅 읽기를 제공합니다 |
| Event ingest + trust 라우터 | 인-프로세스 | 버스 미배선 |
| Verticals (복원력 / FinOps / 변경 안전성) | 순수 결정 모듈 | 클라우드 없음 |
| Quality 게이트 | `StaticVerifier` + `MatchTypeCrossCheckModel` + `InMemoryGroundingSource` | [llm-strategy-ko.md § T2](../architecture/llm-strategy-ko.md#t2--reasoning-tier-quality-gate-required) 참조 |
| T1 유사도 | `DeterministicEmbeddingModel` + `InMemoryPatternLibrary` | 해시 기반, 실제 임베딩 없음 |
Operator 브라우저 E2E 테스트는 명시적인 dev-test 프로파일에서 실제 Vite SPA를 Playwright로
실행합니다. 경로 interception은 선언된 synthetic read-source 매니페스트, 인시던트, 에이전트 프레임 및
채팅 SSE 응답을 제공합니다. 이 고정본은 테스트 실행기 안에서만 존재하며 `Console Web: Full
Stack`에서는 활성화되지 않습니다. 백엔드 통합 테스트는 같은 요청과 범위가 제한된 최종
turn-timing 계약을 실제 Starlette 경로와 근거 해석기로 별도 검증합니다.
Command Deck 실행 기록은 처리 구간에 서버가 작성한 turn timing을 우선 사용하며, 최종 응답에
유효한 turn-timing envelope가 없을 때만 브라우저 대화 기록 시각을 사용합니다.
두 격리 Playwright 구성은 `*.spec.ts` 파일만 찾아 같은 위치의 단위 테스트가 호환되지 않는
테스트 런타임을 불러오지 않게 합니다. 고정본 실행기는 Vite를 즉시 시작하고 사용하지 않는
loopback URL 또는 dual-stack port를 probe하는 대신 stdout의 `ready in` 표시를 기다립니다. 각
프로세스는 slot 10개 중 하나를 원자적으로 임대합니다. frontend port `5274-5283`은 live
Operator API port `8020-8029`와 짝을 이룹니다. Playwright worker는 부모의 slot을 상속하고,
종료된 PID의 lock은 회수하며, trace, screenshot 및 video는 slot별 output directory를
사용합니다. repository root에서 `npm --prefix console run test:e2e:quick`은 desktop 범위를
실행하며 VS Code의 `console: Playwright quick (desktop)` 테스트 작업도 같은 경로를 제공합니다.
기존 `npm --prefix console run test:e2e` 명령은 전체 desktop 및 mobile 행렬을 계속 실행합니다.
Settings 시안 검증은 편집용 텍스트 영역의 최소 높이를 읽기 쉬운 128픽셀로 유지하고 터치
컨트롤의 44픽셀 대상을 유지하며 IAM 탭 4개와 세부 정보 접근을 모두 점검합니다.
이를 보완하는 `npm --prefix console run test:e2e:live` 모음은 경로 interception 없이 운영 데이터
어댑터와 테스트 전용 신원 검증을 사용하는 격리된 Operator Service를 시작합니다. 등록된 모든
Console 패널을 방문하고, 패널 경계가 안정될 때까지 기다리며, 브라우저 exception, 공유 error
상태 및 예상하지 않은 Operator API `4xx`/`5xx` 응답을 차단하고, 테스트 경로 인벤토리가 운영
레지스트리와 계속 일치하는지 검증합니다. 정확히 선언된 unavailable contract는 런타임 결함으로
취급하지 않으면서 화면에 그대로 표시합니다. 또한 실제 운영 Command Deck을 통해 결정론적 현재
시각 턴과 허용 목록에 포함된 Microsoft Learn 웹 검색을 제출하고, 검증된 또는 근거에 기반한 최종
근거를 요구합니다. 통제된 온톨로지 보증 아티팩트는 정확한 source revision, 정규 run configuration과 digest, workspace patch digest, authentication attestation 및 정확한 request와 projection id를 기록하며, runner는 malformed source 또는 workspace 출처 이력을 첫 요청 전에 거부합니다. 인증된 외부 증적은 표준 `http://localhost:5273` Console과 `http://127.0.0.1:8010` Operator API 원본만 허용합니다. 작업 영역 패치 다이제스트에는 무시 대상이 아닌 추적되지 않은 파일도 포함되므로, 커밋되지 않은 파일이 기록된 출처에서 누락되지 않습니다.
### dev-up.sh 필요 (여전히 로컬)
| 서브시스템 | 로컬 백엔드 | Prod 백엔드 |
|-----------|-------------|--------------|
| 런타임 상태 저장소 및 서비스 통합 | `pgvector/pgvector:pg16` on `:5432` | Azure PostgreSQL Flexible + pgvector |
| 파괴적 migration 검증 | 별도 `pgvector/pgvector:pg16` cluster on `:5433` | 격리된 CI 검증 데이터베이스 |
| Event 버스 (통합 테스트) | 매니페스트 다이제스트로 고정한 Redpanda v26.2.2 on `:19092`와 최소 두 partition (Kafka wire) | 최소 두 partition을 사용하는 Event Hubs Kafka on `:9093` |
### 고정 workspace 포트
커밋된 VS 코드 설정은 각 로컬 web 표면이 항상 같은 포트를 사용하게 합니다. Manual Studio는
`5474`에서 실행되며 인증된 Console full stack과 함께 시작됩니다. 따라서 별도 명령 없이 제품
내 도움말 라이브러리를 사용할 수 있습니다.
커밋된 frontend 실행 구성은 Vite에 `localhost`를 전달하고 준비가 끝나면 같은
`http://localhost:5273` 원점을 엽니다. 실행 명령에서 `127.0.0.1`로 바꾸지 않으므로
브라우저, MSAL 캐시 및 CORS 계약이 하나의 정본 원점을 유지합니다.

| 표면 | 기본 주소 | Workspace 항목 지점 |
|---------|-------------|-----------------------|
| Design mock | `http://127.0.0.1:5373` | `Design Mocks: Static Site` launch 또는 `design mocks: serve (5373)` 작업 |
| Console SPA | `http://localhost:5273` | `Console Web: Full Stack` (권장) 또는 `Console Web: Frontend` (SPA 전용) |
| Manual Studio | `http://127.0.0.1:5474` | `Console Web: Full Stack` 또는 `console: start full stack` 작업 |
| Operator API | `http://127.0.0.1:8010` | `Console Web: Operator API` |
| 문서 인제스트 API | `http://127.0.0.1:8011` | `Console Web: Document Ingestion API` |
| 문서 처리 워커 상태 | `http://127.0.0.1:8012` | `Console Web: Document Processing Worker` |
| 격리 실행기 상태 | `http://127.0.0.1:8013` | `Console Web: Isolated Executor` |

`design mocks: serve (5373)` 작업은 관리형 로컬 서비스 실행기를 통해
`start-design-mocks.sh`를 호출합니다. 시작 입력이 같고 같은 체크아웃의 프로세스 소유권을
확인한 경우 기존 서버를 재사용하며, 최초 시작 출력과 `event=reused`를 모두 준비 완료로
인식합니다. 관리하지 않는 프로세스가 포트를 사용하거나 시작 입력이 달라지면 기존
프로세스를 중지하지 않고 종료 코드 `75`를 반환합니다. 관리 프로세스를 중지하면 서버를
먼저 종료한 뒤 잠금을 해제합니다. 디자인 목은 명시적으로 실행하는 루프백 전용 미리
보기이며 Console 시작이나 배포 서비스 권한과 분리됩니다.

`Console Web: Full Stack` compound는 독립 패키지로 구성된 백엔드 서비스 5개, Console
SPA, Manual Studio를 시작합니다. 일반 Console 빌드는 모듈 진입점보다 먼저
`/fdai-config.js`를 불러오며
정확한 null 자리 표시자를 제공합니다. 배포 도구는 비공개 사전 빌드 사본에서만 이 파일을
스키마로 검증된 공개 HTTPS 및 Entra 연결로 바꿀 수 있으며, 알 수 없는 필드나 두 번째 테넌트
변경은 안전하게 차단됩니다. 로컬 launch는 계속 담당 서비스 분포만 가져오며 로컬 격리 실행기는
관리 리소스 신원이 없는 영속 shadow 소비자로 남습니다. Compound는 정적 design mock이나
테스트 고정본 애플리케이션을 시작하지 않습니다.

작업 기반 `console: start full stack` 감독기는 Manual Studio와 Core 배포판의 지속 인벤토리 조정 및 관찰 캠페인 모드를 추가로 시작합니다. 관리되는 준비 명령은 권위 있는 인벤토리 새로 고침을 해당 조정 프로세스에 맡기므로 인벤토리 수집이 진행되는 동안 frontend와 서비스 프로세스를 시작할 수 있습니다. 준비가 완료됐지만 복합 작업이 감독기를 연결하지 못한 경우 표시되는 `console: start local services` 작업이 준비를 반복하지 않고 동일한 서비스 집합을 시작합니다. 로컬 준비 상태와 10분 감시기는 세 프로세스와 활성 범위 인벤토리 커버리지 경계를 포함하므로 도움말 라이브러리나 인벤토리 생성기가 중지되거나 checkpoint가 활성 세대 및 정확한 범위 집합과 일치하지 않으면 스택을 사용할 수 없는 상태로 유지합니다. 이후 관측이 대기 중이면 답변 완전성은 낮아지지만 지속적으로 수집하는 프로세스를 준비되지 않은 상태로 만들지는 않습니다. 시작 감독기는 실패를 보고하고 하위 프로세스를 중지하기 전에 세대 복구와 그래프 변환 결과에 범위가 제한된 180초 준비 구간을 제공합니다. 독립 실행 준비는 동기 권위 인벤토리 단계를 유지하며 같은 checkpoint 검사가 통과할 때만 재사용하므로 변경되지 않은 파일이 오래된 데이터베이스 세대를 숨길 수 없습니다.

프로세스 실행기는 `RUNTIME_ENV`와 독립적으로 `FDAI_EXECUTION_VENUE=local`을 설정합니다.
로컬 상태는 `127.0.0.1:5432`의 Docker PostgreSQL과 담당 서비스 역할을 사용하며, 로컬
이벤트 전송은 `127.0.0.1:19092`의 Redpanda를 사용합니다. Console 준비 과정은 기본적으로
개발 데이터베이스의 2 GiB 상한을 검사합니다. `FDAI_LOCAL_DATABASE_RECREATE_MAX_BYTES`를
초과하면 조치 방법을 안내하며 준비를 차단하고, 기존 데이터베이스와 브로커는 보존합니다.
일반적인 시작이나 재시작은 삭제 권한을 부여하지 않습니다.
`dev-status.sh`는 크기, 가장 큰 테이블, 직전 보고 이후의 증가량을 보여 주고 상한의 75%에서
경고합니다. 저장 공간 보고서는 힙, 인덱스, TOAST, 삭제된 행의 추정 수, 인덱스 사용량도
구분합니다. `--details`는 저장된 본문을 반환하지 않고 바이너리 본문, 만료된 캐시 행,
기록된 보존 정책을 집계합니다.

`compact-local-database.py`는 서비스의 최근 N건 보존 한도를 기존 행에 적용하며
기본적으로 실행 계획만 보고합니다. 선택적인 바이트 예산에 필수 보존 구간을 담을 수 없으면
삭제를 차단합니다. 정리는 전체 제한 시간 안에서 범위가 제한된 배치별로 커밋하며 실패를
명시적으로 보고합니다. `--vacuum`은 테이블 소유자 역할로 일반 vacuum을 실행합니다.
별도 `--vacuum-full` 옵션으로 재작성을 명시적으로 요청할 수 있습니다.
증거 테이블, 감사 로그, 인벤토리 journal은 건드리지 않습니다.
측정 의미, 승인 범위, 마이그레이션 전제 조건은
[데이터베이스 저장 공간 진단](../../runbooks/database-storage-efficiency-ko.md)을 확인하세요.

정리 도구는 접속에 5초, SQL 실행에 30초, 잠금 대기에 1초 제한을 적용합니다. `--vacuum`은
로컬 `state_kv`와 TOAST의 자동 VACUUM 비율을 0.01, 기준 행 수를 1,000으로 설정해 더 이상
보이지 않는 이전 행 버전의 공간을 더 일찍 재사용하게 합니다. 이 테이블별 설정은 보존 기간을
바꾸거나 증거 삭제를 허용하지 않습니다. 테이블 재작성으로 빈 공간을 회수할 수 있지만,
후속 쓰기로 데이터베이스가 다시 커질 수 있습니다.

PostgreSQL 상태 어댑터는 저장된 JSONB와 새 값의 PostgreSQL 텍스트 표현이 완전히 같을 때만
기존 본문을 재사용합니다. 쓰기마다 `updated_at`은 계속 갱신하며, `1`과 `1.0` 같은 숫자
표현도 구분합니다. 쓰기를 생략하거나 보존 기간을 바꾸거나 관측을 버리지 않고 반복되는
TOAST 복사를 줄이는 방식입니다. PostgreSQL 16.14에서 `pglz`와 `lz4`, 세 가지 TOAST 기준을
제한된 표본으로 비교한 결과, 세 대형 테이블의 전체 공간을 줄이는 대안이 없어 현재 압축
기본값을 유지했습니다.

서비스를 중지하고 백업 및 이력 보존 요구 사항을 검토한 뒤 명시적으로
`prepare-console-state.sh --allow-recreate`를 요청한 경우에만 폐기 가능한 로컬 세대를
삭제할 수 있습니다. 이때 전체 데이터베이스와 전용 브로커 세대를 다시 만든 뒤 정본 legacy
및 서비스 마이그레이션을 적용합니다. 준비 과정은 Code Security 저장소 등록을 최대
200개까지 크기가 제한된 비공개 파일에 보존하고, 모든 마이그레이션이 성공한 뒤 새 해시 체인
감사 항목과 함께 복원합니다. 이 파일은 전체 데이터베이스 백업이 아닙니다. 명시적으로
초기화를 선택하면 Incident, 과거 감사 기록, 요청, 점유 상태, 그 밖의 운영 근거는 유지되지
않습니다. 별도 백업이 없다면 이 기록이 사라진 것은 복구 성공이 아니라 데이터 손실입니다.

복구 파일 충돌이나 손상, 부분 마이그레이션, 브로커 초기화 실패, 복원 실패가 발생하면
시작을 차단하고 비공개 복구 입력을 유지합니다. Redpanda는 모든 로컬 토픽에 24시간 및
파티션당 256 MiB 기본 보존을 적용합니다. 비활성 소비자 그룹의 오프셋도 같은 24시간 상한과
1분 정리 주기를 사용하며, 시작 검사 토픽에는 더 엄격한 상한을 유지합니다. 원격, 대체 포트,
대체 데이터베이스, 활성 연결, 활성 소비자, 외부 supervisor, 로컬이 아닌 Docker 대상은
차단합니다. 로컬 준비 검사는 측정된 기본 Core 지연이 1,000건을 초과해도 차단합니다.
명시적인 개발 세대 초기화는 감사 또는 관측 계열 하나만 따로 자르지 않으며, 배포된 근거에는
검증된 아카이브, 복원, 보존, 보류 및 삭제 정책을 계속 적용합니다.
첫 번째 `db-integration` 샤드도 같은 로컬 전용 데이터베이스 경계를 따릅니다. 작업 환경은
루프백 PostgreSQL 서비스 컨테이너를 대상으로 루트 DSN과 서비스 소유 DSN을 모두 선언합니다.
준비 단계는 `fdai_services`를 만든 뒤 남은 서비스 마이그레이션 및 데이터베이스 테스트의 기본
`FDAI_DATABASE_URL`로 해당 DSN을 게시합니다. 이후 단계는 편집기가 추론해야 하는 동적 환경
컨텍스트에 의존하지 않습니다.
준비 과정은 의미 physical topic을 배포된 Event Hubs와 같은 최소 두 partition으로 유지하고 `FDAI_OPERATING_MODEL_TOPIC=fdai.operating-model`을 설정합니다. 같은 논리 토픽 필터와 단조 프로바이더가 로컬 및 배포 환경에서 동작하며 게시자가 없으면 매핑을 사용할 수 없는 상태로 유지하고 sample 서비스 신원을 만들지 않습니다.
Azure에 배포된 프로세스는 `FDAI_EXECUTION_VENUE=deployed`와 서비스 소유 Azure Database for PostgreSQL DSN 및 Event Hubs Kafka endpoint를 사용합니다. Venue 선택은 근거 권한, 승격 상태, 사람 신원 또는 executor 권한을 변경하지 않습니다. 서비스가 소유하는 모든 프로세스 시작 경로는 시작 전에 버전이 지정되고 내용 주소를 사용하는 `RuntimeScopeReceipt`를 정확히 하나 기록합니다. 이 증적은 안정적인 서비스 ID, 클라우드 운영 제품 목적, 선택한 실행 위치, 완전한 기능 행, 허용되는 유일한 차이 종류인 자격 증명, 엔드포인트, 프로바이더 범위 및 규모를 결속합니다. 같은 모듈의 `serve("module:factory")` 위임은 팩터리에서 이 증적 하나를 기록하므로 Uvicorn 직접 로드와 서비스 소유 CLI 실행 모두 증적을 누락하거나 중복할 수 없습니다. 외부 상태 권한과 실행 권한은 모두 false이며, 이 증적은 시작 구성을 증명할 뿐 프로바이더 접근 가능성이나 운영 성공을 증명하지 않습니다. AST 실행 위치 게이트는 모든 진입점을 찾아내고 공유 계약 밖의 직접, 별칭 또는 계산된 원시 실행 위치 읽기를 거부합니다. Schema parity는 legacy 및 서비스 소유 migration 5개로 이동한 뒤 대상 Settings, catalog, ontology 및 inventory projection을 권위 있는 입력에서 다시 생성합니다. 로컬 `audit_log`, `state_kv`, 승인, idempotency record, lease 또는 executor receipt를 배포 환경에 복제하지 않습니다. 이러한 record는 출처 venue의 인과 관계와 권한을 유지합니다.

두 번째 `db-integration` 샤드는 격리된 검증 PostgreSQL 포트 `5433`과 Redpanda 호스트 포트
`19092`만 사용해 프로바이더 계약 Docker 매트릭스를 실행하며 Compose 클라이언트는
`redpanda:29092`를 사용합니다. 같은 단언 파일이 페이크 및 실제 어댑터를 실행하지만 실제 모드는
명시적으로 CI에서 선택합니다. 정확한 임시 데이터베이스 하나와 UUID 범위 토픽 및 소비자 그룹을
만든 뒤 해당 리소스만 삭제합니다. loopback 전용 소켓 가드는 클라우드 호출을 차단하며 Docker
서비스가 없으면 성공한 프로바이더 결과로 바꾸지 않고 실제 샤드를 실패시킵니다.

`database_host_binding` 배포 mode는 배포 service의 비밀이 아닌 `POSTGRES_HOST` 연결만 변경합니다. 모든 service root는 비어 있지 않은 host를 요구하고, Core는 검증된 `llm` object를 child module로 전달하며, 봉인된 guard는 다른 명령이나 환경 표류를 차단하고 exact apply는 plan의 mode와 digest를 그대로 반복해야 합니다. Core 모델 전환은 비밀 service tfvars 대신 저장소의 resolved-model 매니페스트와 웹 검색 정책에서 해당 `llm` object를 도출합니다. 구체화 도구는 매니페스트의 정규 digest가 이미지 attestation과 일치하도록 요구하고 HTTPS endpoint 출처를 정확히 하나만 허용하며, 산출물에 일치하는 후보가 있고 저장소 정책이 허용 목록을 제공할 때만 웹 검색을 활성화합니다. Legacy Core revision에 검토된 Event Bus topic, database host 및 model binding이 모두 없으면 Core 전용 전환 하나가 세 mode를 함께 봉인하고 모든 전용 guard를 같은 plan에 적용합니다. 네 번째 환경 변경은 계속 차단됩니다. 독립 배포된 Operator는 typed incident request와 read-investigation completion topic 및 consumer group을 렌더링하고 필수로 요구하므로 topic guard가 정확한 값을 검증합니다. 격리 Executor migration도 command, receipt 및 DLQ transport 값을 `FDAI_EXECUTION_VENUE=deployed`와 함께 고정하며 관련 없는 환경 변경은 계속 차단됩니다. Local composition은 loopback host를 계속 사용하므로 이 전환은 실행 venue를 바꾸거나 배포 DSN을 local에서 재사용하지 않습니다. Database venue도 측정 권한을 변경하지 않습니다. Core는 table `SELECT, INSERT`와 `llm_invocation_invocation_id_seq`의 `USAGE, SELECT` 권한으로 `llm_invocation`에 행을 추가하고 Operator는 table을 `SELECT`로 읽습니다. 권한 migration은 `PUBLIC` 접근을 revoke하고 어느 role에도 table update 또는 delete 권한을 주지 않으며 Core에는 sequence `UPDATE` 권한을 주지 않습니다. 두 venue 모두 JSON payload를 scan하지 않고 concurrently 생성한 동일한 partial `audit_log.action_kind` index를 통해 incident lifecycle history를 복구합니다.

작업 영역을 열어도 Console 구성을 시작하지 않습니다. 신뢰된 primary checkout에서 `console: start full stack`을 명시적으로 실행하면 준비 작업이 편집기 초기화와 경쟁하지 않습니다. 이 작업은 공유 Git 디렉터리 소유를 확인하고 `prepare-console-full-stack.sh --defer-authoritative-inventory`를 실행한 뒤 `start-console-services.sh`을 실행합니다. 준비 작업은 먼저 모든 서비스 migration branch와 쓰기 소유권을 검증합니다. 그다음 port `5432`의 런타임 PostgreSQL, port `5433`의 격리된 검증 PostgreSQL cluster, Redpanda 및 ClamAV를 복구한 뒤 Console 의존성, 로컬 migration, 런타임 환경, Settings 변환 결과, 카탈로그 변환 결과, 서비스 환경 및 Entra redirect로 구성된 7개 동기 단계 fingerprint를 평가합니다. 권위 있는 인벤토리는 관리되는 조정 프로세스에 맡겼다는 상태를 기록합니다. 이 프로세스는 인벤토리 스냅샷을 승격하고, 로컬 실행기가 `FDAI_INVENTORY_OPERATOR_GRAPH_PROJECTION=1`을 설정하므로 활성 스냅샷이나 그 신선도가 바뀔 때마다 활성 스냅샷에서 Console 인벤토리 그래프 투영을 다시 씁니다. 따라서 동기 새로 고침 없이도 Architecture 화면이 동작합니다. Defer 옵션이 없는 독립 실행 준비는 8개 단계를 모두 동기로 평가합니다. 추적 소스 fingerprint는 Git 인덱스 식별자와 현재 worktree 차이에서 도출하고, 무시되지 않은 추가 파일과 명시적으로 지정된 비공개 파일의 정확한 내용을 포함하며, 무시되는 생성 디렉터리는 제외합니다. 준비와 서비스 시작은 각 입력 digest 및 준비 단계에 대해 내용이 없는 `duration_ms` 이벤트를 내보냅니다. 각 단계는 이미 실행 중인 애플리케이션 스택을 요구하지 않고 정확한 입력과 필수 출력으로 재사용됩니다. 재사용에는 예상 인증 모드, 관리되는 소유권 및 현재 준비 상태도 필요하며, 변경된 fingerprint는 관리되는 전체 스택 재시작 경계를 우회하지 않습니다. 데이터베이스 기반 단계에는 로컬 PostgreSQL volume identity도 포함하므로 재생성된 volume이 오래된 파일 marker를 상속할 수 없습니다. 크기 한도 유지 관리는 volume을 그대로 둔 채 데이터베이스를 삭제하고 다시 만들므로, 변환 결과 행을 만드는 단계는 로컬 상태 준비 뒤에 기록한 각 데이터베이스의 현재 OID도 함께 바인딩합니다. 따라서 Settings와 카탈로그 변환 결과는 이미 사라진 행에 대한 marker를 재사용하지 않고 다시 실행됩니다. 의존성 단계가 없거나 변경되면 모든 Python workspace 패키지에 고정된 `uv sync`를 실행하고 lockfile 기반 `npm ci`도 실행합니다. 또한 독립 패키지인 워커와 실행기 진입점이 있어야 이 단계를 재사용합니다. 의존성 복구는 supervisor가 서비스 프로세스를 시작하기 전에 끝나므로 패키지 조정이 암시적인 애플리케이션 시작으로 이어지지 않습니다. 각 외부 명령은 출력을 전달하는 `run-bounded-command.py`를 통해 실행하며 전체 또는 무진행 기한을 한 번만 고정합니다. 실행기는 직접 자식이 먼저 종료되어도 전체 자식 process group에 계속 signal을 보내며 만료 시 `SIGTERM`을 보낸 뒤 선언된 유예 시간이 지나면 `SIGKILL`로 전환합니다. `--force`는 모든 동기 단계를 무효화합니다.

Supervisor는 허용된 각 `run-console-service.sh`을 자체 잠금, fingerprint, 로그 및 수명주기와 함께 병렬 시작합니다. 모든 launcher를 시작한 뒤 `started`를 내보내지만 VS Code 태스크는 supervisor가 terminal `ready` 또는 `failed` 중 하나를 정확히 한 번 내보낼 때까지 활성 상태를 유지합니다. 전체 readiness gate의 기본값은 60초이며 외부 process-group deadline은 65초입니다. Readiness 전의 모든 child exit, readiness 실패, signal 또는 managed-lock 실패는 `failed`를 내보내고 0이 아닌 값으로 종료합니다. 중복된 명시적 시작은 조용히 무시되지 않고 managed lock과 fingerprint 재사용 경로를 통해 동시에 실행됩니다. 활성 supervisor는 재시도에 안정적인 로컬 analyzer 실행 식별자 하나를 유지합니다. 중복 시작은 이 식별자를 재사용하고 새 supervisor 세대는 첫 번째 정상 tick을 준비 상태에 계속 요구하는 새 식별자를 만듭니다. 공유 준비 상태 검사를 통과하면 중복 시작은 성공으로 종료하고 세대 소유자만 장기 실행 child를 계속 감독합니다. 스키마에 맞는 `silent` 초과 정책은 instance 2개 상한에 도달한 뒤에만 적용되며 대화형 prompt를 열지 않습니다. `console: wait full stack ready`는 성공한 시작 뒤 사용하는 별도 10초 진단이며 두 번째 시작 단계가 아닙니다. 텍스트 모드는 반복 확인 전에 대기 예산을 내보내고 JSON 모드는 하나의 기계 판독 문서를 유지합니다. Core 실행기는 수정되었거나 추적되지 않는 활성 프롬프트 파일을 차단하여 로컬 답변이 체크인된 버전과 다른 프롬프트를 조용히 사용하지 못하게 합니다. 의도적인 프롬프트 개발 실행은 `FDAI_LOCAL_ALLOW_DIRTY_PROMPTS=1`로 허용할 수 있으며 표준 시작은 계속 차단 상태를 유지합니다. Core와 Operator 복구 작업은 이름이 지정된 동일한 서비스 준비 상태 검사를 적용하고 프로세스 시작을 준비 상태로 취급하지 않도록 terminal 표식을 내보냅니다. 변경되거나 다른 소유권은 관리 대상만 교체하거나 실패합니다. 준비 상태를 기다리는 launcher는 관리 대상 runner를 시작하기 전에 `INT`와 `TERM` 전달을 설정합니다. 종료 신호는 준비 상태 probe와 runner를 모두 중지하고 회수하므로 `run-local-service.sh`이 분리된 하위 process group을 닫으며 Analyzer 또는 Cost Analytics loop를 남기지 않습니다.

로컬 analyzer launcher는 인벤토리 DSN과 함께 서비스 소유 `FDAI_STATE_STORE_DSN`을 명시적으로
전달합니다. 이 binding은 대상 선택기가 사용하는 동일한 읽기 전용 결정 근거 admission provider를
연결합니다. 이 값이 누락되면 상태 사실이 있는 후보가 `unverified_state_fact`로 hold됩니다. 이
binding은 ActionType을 승격하거나 자율성을 높이거나 finding을 만들거나 실행 권한을 부여하지 않습니다.
독립 실행 순서형 준비 작업은 해당 단계 입력이 바뀐 경우에만 읽기 전용 Azure Resource Graph 인벤토리를 새로 읽고 정제된 모델, 런타임 Settings, Rule 및 Ontology 변환 결과를 구체화합니다. 관리되는 전체 스택 준비는 인벤토리 새로 고침만 지속 조정 프로세스에 맡깁니다. 이러한 선언은 발견된 문제, 관측된 인벤토리, 준비 상태 또는 실행 권한을 만들지 않습니다. 프로바이더를 사용할 수 없거나 권한이 없으면 고정본 데이터로 대체하지 않고 인벤토리를 명시적으로 사용할 수 없는 상태로 유지합니다. 전체 스택 시작에는 신뢰된 workspace와 커밋된 정책이 필요하며 권한을 약화하지 않습니다.
Loopback 소유권 확인에는 범위가 250ms로 제한된 IPv4 및 IPv6 소켓 검사를 사용하며 연결 중에는
서비스 잠금을 유지하지 않습니다. 종료는 10초 뒤 자식 process group을 중지합니다. Operator는 종료 신호를
받으면 열린 Console 스트림을 끝내므로 열린 브라우저가 이 유예 시간을 모두 쓰지 않습니다. wrapper가 사라지면
로컬 상태 캐시도 실제 legacy migration과 서비스 migration 5개의 head를 확인하므로 같은 volume 안에서 데이터베이스를 다시 만들면 오래된 파일 marker를 신뢰하지 않고 schema 준비를 다시 실행합니다. Wrapper가 사라지면 그 leader에 signal을 보냅니다. 개별 서비스 또는 debug launch 전에는
`console: prepare full stack`을 실행합니다.
Git에서 제외된 로컬 런타임 환경은 검증 cluster를 `FDAI_VALIDATION_DATABASE_URL`로 기록하고,
분리된 검증 queue는 선택된 통합 테스트에 이 값만 `FDAI_DATABASE_URL`로 매핑합니다. 활성 런타임
DSN은 전달하지 않습니다. Alembic role 변경은 cluster-global이므로 별도 cluster가 필요합니다.
같은 이행이 로컬 및 deployed PostgreSQL에 principal 범위 `conversation_image` 저장소를
만듭니다. 따라서 두 프로파일의 Command Deck 이력은 동일한 인증 Operator API 경로를 통해 전송된
이미지를 복원하며, 어느 프로파일도 inline base64를 턴 메타데이터 또는 브라우저 대화 기록 캐시에
저장하지 않습니다.
Compound는 하위 구성을 시작하기 전에 `console: prepare full stack`을 완료하므로 오래된 이행,
백엔드 환경, 변환 결과, 인벤토리 또는 Entra 단계만 실행됩니다. Core 런타임과 관리되는 로컬
작업은 `SET ROLE fdai_core`를 통해 공유 상태 저장소에 연결합니다. Core는 범위가 제한된 비동기
StateStore connection pool 하나를 재사용하고 순서가 정해진 종료 중에 이를 닫습니다. Operator 환경은 브라우저 API
범위에서 JWT 대상을 파생하고 브라우저와 Azure 테넌트 일치를 요구하며, 일치할 수 없는 로컬 자리로
raw-group 대체 경로를 비활성화하고 `SET ROLE fdai_operator`로 연결합니다. 독립 실행형 Core 런타임
또는 Operator API 디버그 실행에서는 이 준비 작업을 먼저 실행합니다.
준비 순서에서는 `http://localhost:5273`을 표준 Entra SPA redirect로 등록하고 `http://127.0.0.1:5273`은 호환 redirect로 유지합니다.
브라우저 OAuth 캐시, 대화 이력, 응답 환경 설정 및 화면 컨텍스트는 origin별로 분리되므로 실행기는 항상 표준 origin을 열고, 프런트엔드는 계속 IPv4 loopback에서만 수신합니다.
원격 VS Code 통합 브라우저는 전달된 원본을 `127.0.0.1`로 다시 쓸 수 있으므로 표준 인증 근거는 일반 호스트 브라우저의 `http://localhost:5273`을 사용합니다. 보조 로직은 기존 redirect를 보존하고 해당
loopback 호스트에만 HTTP를 허용하며, 활성 테넌트가 다르거나 운영자가
등록을 읽거나 업데이트할 수 없으면 서비스 시작 전에 중단합니다. 로컬 전송은 항상 루프백
Redpanda를 사용합니다. 배포된 Event Hubs 자격 증명과 갱신 동작은 배포 런타임 프로필이 계속
소유합니다.
Resolved-model 산출물이 있으면 같은 준비 단계에서 서술기 엔드포인트가 HTTPS 출처인지 검증하고
`FDAI_LLM_ENDPOINT`와 `LLM_RESOLVED_MODELS_PATH`를 비공개 로컬 런타임 환경에 기록합니다.
Narrator 엔드포인트가 없거나 올바르지 않으면 코어 런타임을 시작한 뒤 실패하게 두지 않고 Azure
프로바이더에 접근하기 전에 준비 단계를 중단합니다.
선택적인 로컬 configuration-baseline 대화는 ignored 산출물 세 개를 `FDAI_CONFIGURATION_BASELINE_JSON`, `FDAI_CONFIGURATION_BASELINE_DOCX`, `FDAI_CONFIGURATION_OBSERVATION_JSON`으로 연결합니다. Full-stack preparation 이후 Operator API launch에 세 값을 모두 제공합니다. Preparation이 생성된 `.fdai/local-runtime.env`를 교체하므로 해당 파일을 직접 수정하지 않는 것이 좋습니다.
일부 값만 구성하거나 기준선 무결성 또는 DOCX 다이제스트가 일치하지 않으면 Operator API 시작이 중단되며 호출자는 고정된 범위, 버전, 다이제스트 또는 문서를 바꿀 수 없습니다. 연결이 성공하면 로컬 조립은 같은 맥락을 결정론적 채팅과 GET-only 구성 기준선 패널에 등록합니다.
패널은 요청마다 관측 출처를 실행하고 연결 부재를 사용 불가로 보고하며 고정본나 cached Azure 상태를 대체 근거로 사용하지 않습니다. 가능한 경우 캠페인 상태를 PostgreSQL에 연결합니다.
캠페인 개정 번호와 감사 증적은 재시작 후에도 유지됩니다. 영속성이 없으면 검토는 not 구성된이고 in-memory 대체 경로를 사용하지 않으며, pinned 산출물만 활성 변경할 수 없는 레지스트리 항목이 되어 이력이 구성되지 않은 버전을 만들지 않습니다.
배포는 absolute mounted 기준선 JSON/DOCX 경로와 읽기 담당 허용 목록의 `FDAI_CONFIGURATION_BASELINE_RESOURCE_GROUP`을 함께 요구하고 해당 읽기 담당의 Managed Identity와 범위가 제한된 HTTP 클라이언트를 재사용합니다.
신원 누락, 범위 escape, malformed 파일 또는 무결성 mismatch는 시작을 차단하며 성공 시 읽기 근거, 영속 캠페인/보고 상태, independently 검토된 shadow 예약만 추가합니다.
시작 탐색 중 브라우저는 initial 골격을 유지하고 `GET /iam/self`의 fetch-level 네트워크 실패만 약 28초 동안 재시도합니다.
HTTP 응답, authentication 실패, malformed 페이로드 또는 소진된 예약은 기존 access-recovery 표면에 표시합니다.
IAM 초기화가 성공하면 대시보드는 `GET /kpi`를 필수 backbone으로 취급하고 해당 응답이
해석되는 즉시 경로 골격을 종료합니다. 선택 FinOps, promotion-gate 및 자율성 변환 결과는
독립적으로 합류하며 `404`, `501`, `503`이면 사용 불가로 표시하고 전체 대시보드를 실패시키지 않습니다.
모든 브라우저 Operator API 요청에도 구성 가능한 기본 30초 시간 초과를 적용합니다. 정지한 fetch는
abort되고 영구 골격을 남기지 않고 기존 경로 오류 표면으로 전환됩니다. 로컬과 배포 환경의 브라우저 근거는 동일한 Reader 전용 v2 작업 공간 경로와 PostgreSQL 뷰를 사용하고, 배포 버전 차이를 위해 v1을 유지하고, 커서 페이지를 변경을 고려하는 상태로 표시하고, 허용된 메타데이터와 식별정보가 없는 보류 개수를 분리하며 v2 경로가 없으면 사용 불가로 표시합니다. 어떤 환경도 테스트 고정본을 대입하거나 v1 묶음을 v2 근거로 취급하지 않습니다.
각 long-running Console 작업은 VS 코드 인스턴스 하나만 허용합니다. Core 작업과 debug launch는
`.fdai/core-runtime.lock`도 공유하므로 두 번째 프로세스는 Kafka 소비자 그룹에 참여하기 전에
실패합니다. 따라서 작업/debug overlap이 중복 Pantheon 소비자와 지속적인 rebalance를 만들지 않습니다.
Core 런타임, Operator API 및 프런트엔드 작업은 각각 별도의 dedicated 최종 그룹을 사용하며 재시작할 때 자신의 이전 출력만 지웁니다. Operator API 시작은 조용히 유지되며 editor focus를 가져가지 않습니다.
VS 코드는 Pantheon 브리지 시작, Uvicorn 애플리케이션 시작 완료 또는
Vite 로컬 주소 게시를 각각 확인한 뒤에만 background 작업을 준비된으로 표시합니다. 따라서 프로세스가
생성되기만 한 상태를 준비된 서비스로 표시하지 않습니다.
표준 로컬 Azure 프로파일은 `FDAI_RUNTIME_LOCK_FILE`이 설정되지 않아도 같은 잠금을 기본값으로 사용하므로, `python -m fdai`를 직접 실행해도 singleton 가드를 우회할 수 없습니다. 운영 런타임은 배포에서 명시적으로 구성한 경우에만 프로세스 잠금을 계속 사용합니다.
Core 런타임만 Pantheon을 소유하며 로컬 및 deployed interactive 읽기는 같은 execution-mode 정책을 사용하고 의도 ID, Heimdall 소유권 또는 계획 연결 표류 시 시작을 차단합니다. Embedded direct Pantheon 채팅 위임은 fixture-only입니다. Operator API는 `fdai.pantheon.objects`의 범위가 제한된 logical 토픽으로 Bragi에 도달하고 확인된 action draft를 영속 `ActionConfirmationBridge`를 통해 구성된 Core 이벤트 토픽으로 전달합니다.
시작 탐색으로 응답 및 action worker 준비를 확인한 후 트래픽을 받습니다. 클라이언트는 재시도 중 joining 소비자를 재사용하고 최초 Event Hubs 그룹 결합을 최대 20초 허용합니다.
`GET /chat/health`는 semantic bridge worker 준비 상태를 직접 읽으며 영속
`conversation/chat.health` projection row를 요구하지 않습니다. 관련 없는 projection 누락을 접근할 수
없는 모델로 잘못 표시하지 않도록 `starting` 또는 `event-bridge` mode와 함께 HTTP 200을 반환합니다. Semantic 및 local narrator fallback stream은 동일한 authoritative `ConversationAssuranceReader`를 사용합니다.
운영 복제본은 서버 소비자 그룹을 공유하므로 요청마다 복제본 하나만 응답합니다. Singleton 로컬 코어는 process-scoped 서버 그룹을 사용하므로 재시작할 때 이전 프로세스의 관련 없는 Pantheon 트래픽을 재생하지 않고 physical 토픽의 현재 오프셋에서 시작합니다.
요청은 raw 신원 대신 salted SHA-256 user/세션 참조를 전달하며, 시간 초과 또는 잘못된 응답은 전문가 답변을 꾸미지 않고 명시적인 agent-to-Bragi 인계로 표시합니다. 같은 지연 시간 프로파일은 같은 direct, streamed 또는 detached 모드를 선택하며 측정된 프로바이더 지연 시간과 구성된 근거 가용성만 모드를 바꿀 수 있습니다.
명시적 로컬 Azure CLI principal 대안은 `GET /local-auth/me`를 통해 초기화합니다. 표준 전체 스택 준비는 오래된 비공개 Vite 값과 관계없이 Browser Entra를 선택합니다. CLI principal 디버깅에는 `--auth-mode azure-cli`와 브라우저 및 API 확인 값 쌍이 필요합니다. 표준 VS Code 복합 실행은 브라우저와 디버거 소유 API를 로컬 Entra에 고정하며 작업 실행기는 모든 자식에 하나의 변경 불가능한 기대 모드를 전달합니다. 별도로 이름을 붙인 `console: start full stack (Azure CLI debug, Contributor)` 작업만 Azure CLI 모드를 전달하며 `tools.console`도 같은 API 확인 값 쌍을 설정합니다. 라이브 E2E는 두 플래그 쌍을 모두 해제하며 고정된 `Contributor` 모드로는 `Approver` 또는 `Owner` 승인 접근을 검증할 수 없습니다.
Operator 서비스는 시작할 때 활성 대화형 CLI 사용자를 확인하고 고정된 Contributor 상한을
적용하며, 브라우저에 안전한 프로파일과 프로세스별 세션 일회값을 반환합니다. 이 일회값은
loopback 클라이언트에서만 수락하고 브라우저 요청에는 정확히 구성된 origin도 요구합니다.
운영 composition은 채널 검증, 영속 HIL 전달 및 IAM 데이터베이스 조립을 `iam_composition.py`에 위임하고 로컬 identity factory는 기존 authentication 모듈에 유지합니다. 따라서 composition root는 검토된 fanout 상한 아래를 유지합니다. Azure Resource Manager 토큰은 API 프로세스 안에 유지합니다. Psycopg를 직접 사용하는 저장소는
연결 전에 SQLAlchemy 드라이버 표식을 정규화합니다. 보존 작업자는 `FOR UPDATE SKIP LOCKED`에
필요한 변경 불가능한 잠금 키에 대해서만 컬럼 수준 `UPDATE` 권한을 받으며 테이블 전체
`UPDATE`는 계속 사용할 수 없습니다.
장기 실행 코어 및 Operator API 작업의 최종 출력은 `.fdai/logs/core-runtime.log`와
`.fdai/logs/operator-api.log`에 보존됩니다. 캡처된 모든 child-output 줄은 millisecond와 로컬 표준 시간대
약어를 포함한 Python 로깅 style 시각으로 시작합니다. 예시는 `2026-07-28 15:25:53,717 KST`입니다.
각 로그는 서비스 시작 및 중지 시각과 하위 exit 코드도 기록하고 비공개 로컬 권한을
사용하며, 1 MiB에서 회전하여 이전 세대를 최대 3개 유지합니다. Git에서 제외된 이 진단 로그는 작업
최종이 닫혀도 유지됩니다. 범위가 제한된 터미널 큐는 느린 VS Code 터미널이 완전한 파일 캡처를
막지 않게 하며, 과대 레코드는 구성된 파일 상한에서 명시적 표식과 함께 잘립니다. 전체 스택
supervisor는 각 하위 프로세스의 대량 표준 출력을 별도 통합 로그에 다시 전달하지 않습니다.
수명 주기와 준비 상태 메시지, 시작 오류는 계속 표시하고 서비스 진단은 담당 회전 파일에
유지합니다. 서비스를 개별 작업으로 시작하면 터미널 스트림도 계속 제공합니다. 이 진단 로그는
구조화된 경고 및 오류 기록인 `warnings.jsonl`을 대체하지 않습니다.
Core 최종은 기계가 읽는 JSON 스트림을 유지하지만, 코어 파일은 Operator API 로그와 같은
`LEVEL: logger: message` 형식으로 기록을 렌더링합니다. 로컬 Operator API는 같은 구조화된 logger를
사용하고 기본값이 `INFO`인 `FDAI_LOG_LEVEL`을 적용합니다. Uvicorn 접근 로그는 비활성화하고,
`aiokafka`, `httpx`, `weasyprint`의 `WARNING` 미만 기록은 억제하지만 FDAI 수명 주기 및 결정
기록은 `INFO`로 유지합니다. Event Hubs 어댑터는 aiokafka의 맥락이 없는 소켓별 authentication
성공 메시지도 억제하고, logical 소비자마다 토픽, 소비자 그룹, 클라이언트 id 및 authentication
방식을 포함한 `event_bus_consumer_started` 기록 하나를 내보냅니다. 의존성 경고와
오류는 계속 표시됩니다. 같은 `WARNING` 이상 aiokafka 실패는 최초 레코드와 주기적
`suppressed_count` 요약을 보존하며 서로 다르게 렌더링된 실패는 분리합니다. 공통 로컬 경고 파일은
최근 24시간 중 최대 4 MiB만 보관합니다. 모든 추가 쓰기에서 프로세스 간 잠금 아래 바이트 상한을
검사합니다. 용량이 차면 최신 절반 구간과 `log_retention_truncated` 표식을 남기며, 백업 세대를
무제한 생성하거나 일반 쓰기마다 전체 파일을 다시 쓰지 않습니다. 최근에 공유 정리를 수행했더라도
시작 시 기존 초과 파일을 정리하고, 공유 5분 주기로 기간 보존을 적용합니다. 구조화 레코드는
64 KiB로 제한합니다. 이 진단 기록은 24시간 이전에도 일부 항목을 제거할 수 있으므로 완전한
감사 이력이 아닙니다. 보존 정책은 권위 있는 Event, Incident, 감사 행, 활동 변환 결과를
삭제하지 않습니다. 단기 준비 상태 소비자는 그룹 조정기와 소켓을 닫기 전에 fetch
I/O를 취소하고 배출하므로 의도적인 탐색 종료가 전송 계층 실패로 기록되지 않습니다. 시작
모델 지연 시간 탐색은 구성된 모든
reasoning 후보가 지원하는 Azure Responses API output-token 예산을 사용합니다. Core 준비 상태
샘플은 안정적인 `startup-readiness:<probe-id>` 상관관계 id를 사용하고 Operator API 지연 시간 샘플은
안정적인 `operator-api:*:latency-probe` 상관관계 id를 사용하므로 측정된 탐색 사용량이 uncorrelated
트래픽으로 기록되지 않습니다.
운영 경고 채널을 사용할 수 없을 때는 명시적인 로컬 실행 장소에서만 `INFO`로 기록하고 그 외에는
`WARNING`으로 기록합니다. 공유 실행 장소 확인기가 정본입니다. 각 관측 캠페인 실행은 실패한 경우를
포함해 종료 전에 활동 및 스냅샷 저장소를 닫습니다.
로컬 및 deployed 콘솔 모두 에이전트 카드의 Ask 액션에서 새 user-scoped 대화 키를
할당하고 제출 전에 선택한 에이전트를 대화 요약에 저장합니다. 브라우저는 고정된 per-agent
키를 사용해 이전 대화 기록을 묵시적으로 재개하지 않습니다.
Core, Operator API, debugger 및 로컬 작업은 담당 서비스와 shared 계약 SDK 출처 디렉터리를
Python 가져오기 경로의 첫 위치에 둡니다. 따라서 다른 워크트리의 editable-install 메타데이터가 오래된
출처를 시작하거나 independent-service 구현 경계를 넘을 수 없습니다.

### Workspace 맥락 정리

VS 코드 설정은 의존성, 캐시, 생성된 보고, 로컬 상태, 시크릿, Terraform 상태, 임시 출력 및 `.improve/`를 Explorer, 검색, 파일 watching에서 제외합니다.
이 설정은 editor 부하와 워크트리 copy로 인한 Problems 중복을 줄이며, 제외된 경로를 직접 열 수 있고 근거, 신원, 권한 또는 런타임 어댑터에는 영향을 주지 않습니다.
출처, 테스트 및 담당 design doc은 계속 검색할 수 있으며 Terraform 인덱싱은 tracked `.tf` 파일이 있는 모든 디렉터리를 보존합니다.

Workspace는 `terminal.integrated.showExitAlert`도 비활성화합니다. 0이 아닌 프로세스 종료는 터미널 출력과 작업 상태에서 계속 확인할 수 있지만, 사용자가 입력한 셸이 닫힌 뒤 VS Code가 두 번째 토스트를 표시하지 않습니다. 이 설정은 셸 통합, 종료 코드, 작업 실행 또는 백그라운드 서비스 준비 상태를 바꾸지 않습니다.

Pylance 분석은 서비스 소스 루트 5개, 공유 패키지, 독립 패키지로 제공되는 SDK와 벤치마크 소스 및
저장소 유지관리 스크립트를 대상으로 합니다. Workspace 백그라운드 인덱싱은 비활성화합니다. 열린
파일은 IntelliSense와 진단을 계속 제공하며 범위가 제한된 테스트는 테스트 실행기를 통해 사용할
수 있습니다. Pylance는 심볼릭 링크 폴더를 따라가지 않고 언어 서버 메시지는 경고 수준부터
기록합니다. 라이브러리 소스를 사용한 형식 추론을 비활성화해 `light` 모드 없이 분석 작업을
제한합니다. 프로파일 로컬 Node.js 힙 상한은 달성했다고 주장하지 않습니다. Remote WSL machine 설정은
server instance가 공유하며 clean process-command 검사에서 시도한 heap argument가 없었습니다. 구성된 workspace 분석, 열린 파일 진단, IntelliSense 및 탐색 기능은 계속
사용할 수 있습니다. 따라서 검증 워크트리와 연결된 로컬 산출물이 workspace 분석 집합에 중복으로 들어가거나 정보 수준 로그 부하를 추가하지 않습니다. Chat 맥락 사용량 표시기는 계속 활성화하므로 프롬프트 한도 전에 기록된 세션 인수인계를 사용해 긴 작업을 옮길 수 있습니다. Copilot은 선택한 모델의 맥락 창 80%에서 에이전트 대화 이력을 압축해 한도 보호를 유지하면서 고정된 조기 임계값을 피합니다. 다음 편집 제안은 계속 비활성화하며 Chat, 인라인 완성, 맥락 사용량 및 세션 기록은 그대로 사용할 수 있습니다.

Workspace는 정본 `.github/copilot-instructions.md` 진입점과 저장소의 `.github/hooks`
디렉터리를 사용합니다. FDAI에서는 중첩 `AGENTS.md` 탐색과 사용자 수준 Claude 또는 Copilot
hook 디렉터리를 비활성화하므로 같은 지침이나 도구 hook이 여러 탐색 경로를 통해 한 요청에
중복으로 들어가지 않습니다. 백그라운드 원격 동기화는 전용 `git: auto-pull` 작업이 소유하며,
이 workspace에서는 VS 코드 기본 autofetch를 비활성화합니다.

Workspace는 `.github/workflows/deploy-dev.yml`과 로컬 복합 액션 메타데이터를 plain YAML로 처리하고 로컬 `action.yml` 및 `action.yaml` 파일에 GitHub Action JSON 스키마를 적용합니다.
확장 진단 없이 편집기 자동 완성과 구조 검증을 사용할 수 있으며 원격 태그 검사, 저장소 워크플로 계약, GitHub Actions 런타임이 최종 근거입니다.

Workspace 설정에는 resource scope Pylance 제어만 둡니다. Shared Remote WSL server는 프로파일별로
격리할 수 없으므로 machine scope Node.js 설정은 두지 않습니다. 프로파일은
HashiCorp Terraform만 언어 서버로 유지하며 워크스테이션별 정리로 축소하지 않습니다. 현재 작업에
쓰지 않는 프로파일 외부 확장은 로컬에서 제거할 수 있습니다. WSL 초기화는 프로파일 sync가
전달하지 못하는 path-free 머신 설정을 적용합니다. 이러한 editor
설정은 신원, 근거, 런타임, 승격 또는 실행 권한을 선택하지 않습니다.

선택적 `dev-access: configure VPN on folder open` 작업은 workstation에 격리된 P2S 개발 접근
stack의 로컬 상태가 있을 때만 활성화됩니다. VPN이 연결되어 있으면 FDAI 런타임 리소스를
변경하지 않고 transient WSL 해석기 연결을 복구합니다. VPN 연결이 끊겨 있으면 Azure VPN
Client를 한 번 열고 범위가 제한된 7초 유예 시간 동안 mirrored WSL 경로를 8번 확인합니다. Direct
경로가 나타나면 DNS를 적용하고 성공하며, 계속 indirect이면 Problems 패널 오류를 보고합니다.
개발자는 Entra sign-in 및 MFA를 계속 완료합니다. 로컬 dev-access 상태가 없는 workstation에는
프롬프트나 네트워크 변경이 발생하지 않습니다.

### 로컬 개발의 Console 데이터

[Console 읽기 경계](console-read-boundary-ko.md)는 데이터 소스, 인증, 워크로드 근거 및
인벤토리 조회를 소유합니다. 실제 WARA 동등성은 정확한 범위를 ARG가 지원하는 `in~`로
렌더링하며, 이 문서는 아래의 나머지 로컬 및 배포 런타임 바인딩을 유지합니다.

런타임 policies는 배포와 로컬 PostgreSQL이 구성된 경우 동일한 StateStore 기록을
사용합니다. 영속 로컬 상태가 없으면 출처 매니페스트는 영속성을 주장하지 않고 settings
저장소를 사용 불가 또는 non-durable로 표시합니다. 읽기 담당은 정제된 환경, 영속 재정의 및
effective 값 변환 결과를 확인합니다. Owner는 optimistic 개정 번호 및 원자적 감사 검사를 통해
허용 목록만 업데이트할 수 있습니다. IRP 변경은 다음 조건을 충족한 경보에 적용되고 analyzer, 인벤토리 및
보존 cadence 변경은 다음 작업 또는 틱에 적용됩니다. 로깅 수준과 사례 보존/deletion 일
변경은 재시작 필수로 표시되며 headless 런타임이 시작될 때 로드됩니다. 어떤 설정도 로컬 읽기
API에 실행기 신원을 부여하거나 ActionType 및 작업 흐름 승격 상태를 변경하지 않습니다.

인시던트 auto-open 활성화, 최소 심각도, repeat 임계값 및 repeat 구간도 startup-bound입니다.
Headless 런타임은 영속 effective 값을 로드합니다. Embedded 로컬 Pantheon은 별도의 fixed 심각도나
구간 대신 동일하게 검증된 환경, 기본값 및 accepted-versus-held 인계 결과를 사용합니다.

감지 커버리지도 같은 경계를 사용합니다. 두 실행 환경은 PostgreSQL에서 분석기 실행, 보존된 발견
사항 및 선택형 Kubernetes 근거를 읽으며, 로컬은 해당 저장소가 연결된 경우에만 같은 커버리지
경로와 준비 상태 별칭을 제공합니다. 관리되는 로컬 loop는 배포 one-shot CLI, 논리 Resource 신원,
고정 간격, 게시 원장 및 `shadow` 상태를 재사용합니다. 공급자 신원은 메트릭 조회 범위에만 쓰며
누락되거나 충돌하면 틱을 중지합니다. 두 실행 환경은 5분 분석 구간과 1분 게시 신원을 분리하고
브로커 확인 뒤에만 재시도를 억제합니다. 준비 상태에는 현재 loop와 첫 정상 틱이 필요합니다.
일시적 출처 실패는 준비되지 않은 상태로 재시도하고 구성 및 프로그래밍 오류는 종료합니다.

Standard full-stack launch는 서술기 엔드포인트 조정을 유지합니다. 독립 Operator 서비스는 `RUNTIME_ENV=dev`에서만 local-only 서술기 어댑터를 연결하고 `LLM_RESOLVED_MODELS_PATH`와
수명이 짧은 Azure CLI 토큰을 사용하며 Core 가져오기 또는 실행기 권한 없이 Azure OpenAI 서술기를 시도합니다. Health는 엔드포인트를 민감정보 제거하고 모델 지식만 쓴 답변은 검증되지 않은으로 유지합니다. 시작 훅은 권한이
있을 때 현재 공개 IP를 허용 목록할 수 있습니다. Automated 테스트는 `FDAI_NARRATOR_AUTO_OPEN_AOAI=0`을 설정하며 모델이 미구성, 승인되지 않은 또는 unreachable이면 해당 턴만 결정론적 answerer로
안전하게 대체 경로합니다. Full-stack 준비는 명시적 재정의, 검증된 `.fdai/resolved-models-vision.json`, repository-local `resolved-models.json` 순서로
`LLM_MODE=azure`와 `LLM_RESOLVED_MODELS_PATH`를 만들고 metering을 read-model PostgreSQL에 연결합니다. Vision 산출물은 연결 가능한 T1 임베딩과 연결 가능한 기본/보조 T2 쌍 또는
명시적인 top-level `hil-only` 모드라는 코어 조립 하한도 충족할 때만 사용할 수 있습니다. 호환되지 않는 vision 산출물은 준비가 성공했다고 보고한 뒤 Core 런타임을 중지시키는 대신 정본 산출물로 대체 경로합니다. LLM 비용
패널과 `query_llm_usage` 채팅 기능은 로컬 및 deployed 프로파일에서 이 measured 읽기 담당을 공유합니다. 비용은 명시적 deployment-to-family 연결만 사용하며 누락된 계열은 unpriced 상태로 둡니다.
대화 Assurance는 배포와 같은 로컬 대화 및 평가 저장소를 사용하고 결정론적 최종 검사를 항상 실행합니다. 의미 검토는 서로 다른 resolved 모델 계열이 둘 이상일 때만 활성화되며 narrator-only 또는 `hil-only` 보조는
단일 모델 대신 inconclusive를 유지합니다. 기본 산출물이 없으면 전체 스택 준비 과정에서 선택한 구독과 리소스 그룹의 기존 배포를 조회해 생성합니다. 조회는 120초, 계정 8개, 계정별 배포 100개로 제한합니다. 레지스트리와 일치하는 서술기와 임베딩을 제공하는 계정이 정확히 하나여야 하며, 대상이 모호하거나 조회에 실패하면 준비를 중단합니다. Git에서 제외한 소유자 전용 파일을 원자적으로 만들고 실제 배포 이름을 연결합니다. 명시적 선택과 기존 파일은 덮어쓰지 않습니다. 초기 설정은 T1과 관측된 기본 추론기만 연결하고 `hil-only`를 유지하며, 리소스 생성, 권한 부여, 추론 호출을 수행하지 않습니다. 실제 모델 추론은 별도로 검증합니다. 커밋된 VS Code 작업은 운영자의 명시적 명령이 있을 때만 Pantheon 캠페인을 운영합니다.
Supervisor 작업은 표준 loopback Operator URL과 소유자 전용 token 파일 경로를 전달하지만 bearer 값 자체는 포함하지 않습니다. 로컬 Core는 같은 PostgreSQL 및 Operator 전송 경로에 연결하며 프로세스 시작 중에는 캠페인을 시작하지 않습니다. 배포 환경은 평가 동작을 바꾸지 않고 이 연결 값만 다르게 설정할 수 있습니다. PostgreSQL StateStore가 구성되면 두 프로파일은 ontology-owned failed-answer 귀속을 shadow 감사 기록이 있는 멱등적 hold-first adequacy 검토로
저장합니다. 영속 상태가 없는 interactive 로컬은 선택적 검토 싱크를 사용 불가로 유지합니다. 어느 프로파일도 이 intake 경로에서 재생을 수행하거나 제안을 만들거나 검토를 promote하지 않습니다.

`FDAI_MONITOR_WORKSPACE_ID`가 설정되면 명시적 Command Deck `query_log` 명령은 두 프로파일에서 같은 범위가 제한된 Azure Monitor Logs 프로바이더를 사용합니다. Interactive 로컬은 현재
Azure CLI 맥락에서 데이터 평면 토큰을 얻고 배포는 `FDAI_MI_CLIENT_ID`가 선택한 전용 Operator API managed 신원을 사용합니다. Workspace는 서버 구성으로 정하며 브라우저가 변경할 수 없습니다.
Workspace, 신원, 권한 또는 텔레메트리를 사용할 수 없으면 고정본나 모델 대체 경로 없이 사용 불가로 보류합니다. 배포된 런타임 호출 근거는 명시적인 배포 인벤토리 플래그가 있을 때만 같은 프로바이더를 사용합니다. Operator는 브로커 수락을 기록하고 Core는 소비자 수신을 기록하며, Azure Monitor는 두 정확한 replica를 결속하고 인벤토리 기록기는 권한이 없는 일치 쌍만 결합합니다. 저장소 변수 `ENABLE_RUNTIME_CALL_EVIDENCE`는 기존 Operator 모듈과 독립적으로 Inventory Job 플래그를 보존하고 플랫폼 `plan-runtime-*` 또는 `apply-runtime-*` 요청은 해당 작업만 대상으로 하며 작업 밖의 의존성 드리프트를 거부합니다. 서비스 계획은 별도 전환으로 두 정확한 Resource ID 바인딩을 추가하거나 제거하며, 헤드리스 및 로컬 프로필은 `runtime_call_graph`를 사용 불가로 유지합니다. 두 서비스 루트는 서로 다른 두 정식 비공백 Container App ARM ID를 요구합니다. 이행된 플랫폼 출력이 없으면 Core는 독립 peer state의 정확한 Operator 이름을 권한 모드 0600의 임시 파일로 읽고 Azure에서 두 ID를 해석한 뒤 정제된 매니페스트에 이름을 남기지 않고 파일을 제거합니다.
로컬 준비는 선택한 리소스 그룹 안의 Log Analytics workspace만 나열하고 정확히 하나가 있을 때만 customer GUID를 수락합니다.
Workspace가 0개이면 프로바이더를 사용 불가로 유지하고 여러 개이면 암시적으로 하나를 선택하지 않고 준비를 중지합니다. 재생성할 때 stale 로컬 workspace id는 제거합니다.
원격 Kubernetes 수명 주기 수집은 명시적인 로컬 실시간 데이터 선택 사항이며, 준비 과정은 기본적으로 상속된 `FDAI_KUBERNETES_*` 바인딩을 제거합니다.
기존 값이 `console/.env.local`에 모두 있거나 소유자 전용 fleet JSON 파일을 사용할 때만 `FDAI_LOCAL_KUBERNETES_LIFECYCLE=1`을 설정하세요. 기본 파일은 `.fdai/local-kubernetes-bindings.json`이며 다른 파일은 절대 경로인 `FDAI_LOCAL_KUBERNETES_BINDINGS_PATH`로 선택합니다.
캐시는 선택한 경로와 바이트를 결합하며, 일부 구성, 그룹 읽기 가능, 잘못된 형식, 상대 경로 또는 혼합 입력은 프로바이더 접근 전에 중단됩니다.
파일에는 엔드포인트, CA, 신원 및 token 경로 메타데이터만 있고 token 값은 없습니다. 로컬 수집은 클러스터를 검색하거나 읽기 신원을 암묵적으로 바꾸지 않으며, 비활성 상태에서는 중지된 클러스터를 조회하지 않습니다.
로컬 런타임 환경 생성기는 활성 Azure CLI 구독과 명시적으로 선택한 리소스 그룹을 범위가 제한된 Azure 읽기 조사 어댑터에 제공합니다. 해당 범위에서만 개발 운영 게이트웨이 후보를 검색하고 정확히 하나의 URL이 확인될 때만 연결합니다. Audience는 배포와 같은 Operator API audience를 제공하는 검증된 비공개 `VITE_MSAL_API_SCOPE`에서 추출합니다. 후보가 없으면 래퍼를 비활성화하고 여러 후보가 있으면 준비를 중단하며, 구성된 게이트웨이가 실패하면 direct ARM 대체 경로 없이 사용 불가를 보고합니다. 게이트웨이는 읽기 담당/실행기 Managed Identity를 분리하며 로컬 Operator
API에 실행 신원을 제공하지 않습니다. 변경은 target-scoped Blob 임차 기간과 영속 멱등성 점유를 사용하며 업스트림 Terraform은 구성된 실행기 principal에 development-only 변경 연산을 활성화하고 게이트웨이
URL과 대상은 headless 코어 Container App에만 전달합니다. 해당 런타임은 `AzureGatewayDirectApiExecutor`를 연결하며 Operator API는 읽기 전용 게이트웨이 전송 계층을 유지하고 강제 적용 기능을 받지
않습니다. 실행기는 정확한 등록된 연산, arguments, 멱등성, 감사, stop-condition, 롤백 및 영향 근거에 대해 server-issued 예행 실행 증적을 먼저 요청해야 합니다. 게이트웨이는 범위가 제한된
reader-identity ARM GET으로 대상을 확인하고 해당 증적을 비공개 Blob 저장소에 5분 동안 저장한 다음 target-scoped 리소스 임차 기간을 획득하여 ARM을 호출하기 전에 ETag compare-and-swap으로 한 번만
소비합니다. 호출자가 주장한 증적, 변경된 페이로드, 만료되거나 재생된 증적은 변경 전에 실패합니다. ARM long-running 연산은 `submitted` 상태로 유지되며 실행기만 원래 멱등성 키를 통해 서버가 소유한 상태 URL을 조회할 수
있습니다. Stale pending 점유는 계속 차단된 상태로 남지 않고 범위가 제한된 시간 초과 이후 ETag compare-and-swap으로 복구됩니다. 동일한 계획을 반복하면 소비되지 않은 같은 증적을 반환합니다. 소비되거나 만료된 계획은 새
멱등성 키가 필요합니다. ARM throttling은 최대 3회까지 범위가 제한된 `Retry-After`를 따르며 변경 `5xx` 응답은 결과가 모호한할 수 있으므로 자동으로 반복하지 않습니다.

배포 Key Vault binding이 없을 때 로컬 준비는 Core와 Operator용 mode-0600 local-only
operator-request receipt signing seed도 만듭니다. 생성 값은 `.fdai/` 아래에 머무르며 docs나
manifest에 복사하지 않습니다. 배포된 producer 분리를 미러링하지만 어느 service에도 다른
service의 signing identity를 부여하지 않습니다.

동일한 read-investigation 배선이 범위가 제한된 Azure subscription-health 프로바이더를 구성합니다. 기본값은 resource-group 허용 목록이며, interactive 로컬은 권위 있는 인벤토리가 전체 구독을 이미 읽으므로 서버가 소유한 `subscription` 모드와 1,000개 리소스 상한을 선택하고 배포는 적절한 범위의 읽기 담당 신원으로 의도적으로 연결하지 않으면 `resource_groups`를 유지합니다.
브라우저와 모델 입력은 모드를 변경할 수 없습니다. 로컬 factory는 read-investigation 배선이 있을 때만
프로바이더를 주입하여 읽기 전용 data-plane 경계를 유지합니다.

Direct Command Deck 읽기도 두 프로파일에서 동일한 owner-scoped run-ledger 실행기를 사용합니다.
Interactive 로컬은 구성된 로컬 PostgreSQL 데이터베이스에 연결하고 배포는 Azure PostgreSQL에
연결합니다. 두 프로파일 모두 정본 요청 다이제스트, 임차 기간, 사용량 및 최종 결과를 저장하므로
completed 재시도는 프로바이더를 다시 호출하지 않고 재생됩니다. 브라우저 입력은 원장 소유자를
선택하거나 Azure 범위를 넓히거나 서버가 소유한 읽기 담당 자격 증명을 바꿀 수 없습니다.

두 프로파일은 범위가 제한된 PostgreSQL 타입 지도와 `InventoryQuery` 검증기를 공유합니다. Interactive 로컬은
Azure CLI 그래프와 읽기 담당 토큰으로 현재 상태 및 범위가 제한된 Activity Log를 읽고 배포는
promoted PostgreSQL 인벤토리와 전용 읽기 담당 managed 신원을 사용합니다. 두 프로파일 모두 조립에서
구독/resource-group 범위를 고정하고 후속 조치 선택자를 다시 해석하며 동일한 30일 활동
로그 규칙을 적용합니다. 브라우저/모델 입력은 범위를 넓힐 수 없고 이력 근거가 없거나 일치하지
않으면 스냅샷 inference로 대체 경로하지 않고 사용 불가 상태를 유지합니다.

로컬 factory는 15개 에이전트를 기본으로 모두 시작합니다. `FDAI_START_PANTHEON`은 disable-only
컨트롤입니다. 값이 없으면 활성화하고 `0`, `false`, `no`, `off`만 런타임을 비활성화합니다.
Event Hubs가 설정되면 에이전트는 전용 로컬 소비자 그룹으로 Azure 전송 계층을 사용합니다.
설정되지 않으면 로컬 프로세스 내 EventBus가 실제 Pantheon 메시지를 전달하고 에이전트 SSE 스냅샷을
제공합니다. 이 어댑터는 Azure 근거, 영속 상태 또는 실행 권한을 만들지 않습니다.
Kafka가 구성된 토픽을 시작 중 거부하면 Event Hubs 어댑터는 오류를 전달하기 전에 실패한 소비자를 닫습니다.

예측 learning은 두 프로파일에서 동일한 PostgreSQL 에피소드 저장소와 Heimdall 핸들러를
사용합니다. `FDAI_FORECAST_TARGETS_JSON`이 설정된 경우에만 활성화됩니다. 배포는 명시적 선택
Container Apps 작업으로 raw 틱을 제공하고 로컬 개발은 synthetic 메트릭을 만들거나
콘솔에 쓰기 경로를 주지 않고 동일한 기계적 틱 CLI를 호출할 수 있습니다.

로컬 런타임 환경 생성기는 배포 상태를 읽지 않고 루프백 Redpanda의 정본 논리 및 물리 토픽 이름을 기록합니다. 환경 파일을 만들기 전에 활성 Azure CLI 구독에서 선택한 리소스 그룹을 검증합니다. 두 프로파일은 명시적으로 타입이 지정된 동일한 semantic JSONB claim 및 변환 결과 statement를 실행합니다.
또한 로컬 user와 호스트에서 식별 정보를 노출하지 않는 소비자 인스턴스 해시를 파생하므로 동시에
실행하는 개발자가 같은 Event Hubs Kafka 소비자 그룹에 참여하지 않습니다. 자동화에서
명시적으로 안정된 이름이 필요하면 `FDAI_LOCAL_CONSUMER_INSTANCE`에 최대 20자의 lowercase
alphanumeric 및 hyphen 식별자를 설정할 수 있습니다. 생성된 코어, Pantheon 및 Operator 요청
그룹은 이 인스턴스를 사용하고 deployed Operator 요청 그룹은 런타임 hostname을 사용합니다.
Live 및 Agent 관찰에는 서로 다른 프로세스 내부 재생 규칙이 적용됩니다. Live 단계 hub는 허용된 프레임을 최대 256개까지 60초 동안 유지하고 새 구독자에게 관찰된 순서로 재생합니다. Agent hub는
agent별로 검증된 최신 `agent.state` 이벤트 하나를 보존하고 새 구독자를 같은 잠금 안에서 등록하면서
이 값들을 초기값으로 제공합니다. 범위가 제한된 이 프로세스 내부 스냅샷은 polling 없이 새로 고침을
초기화하지만 영속 이력 재생은 아니며 Operator 프로세스가 다시 시작되면 사라집니다. 각 hub가 전체
`fdai.pipeline.stages` 스트림을 consume하려면
독립적으로 실행되는 Operator 프로세스 또는 복제본마다 `FDAI_LIVE_STAGE_CONSUMER_GROUP_ID`가
계속 고유해야 합니다. 기본값은 단일 프로세스 호환성만 유지합니다. 격리된 E2E launcher는 상속된
값을 항상 UUID 범위 그룹으로 교체하며 브라우저에 서비스를 제공하는 Operator가 사용하는 그룹에
참여하지 않습니다.

작업 흐름 정의는 배포 강제 적용 허용 목록을 사용하며 ActionType은 승격 및 risk 게이트를 유지합니다.
강제 적용에는 Azure 이벤트 전송 계층과 작업 흐름 승인 근거를 공유하는 영속 데이터베이스가 필요합니다.
두 프로파일은 영속 프로세스 상태에서 본문 없는 재개, safe 취소, effect-free 재시도를 제공합니다.
App 역할 및 허용 목록을 다시 검사하고 시도 상한을 공유하며 unsafe 재시도 또는 취소를 차단합니다.
Thor는 developer 자격 증명을 받지 않으며 실행은 deployed Managed Identity 런타임에 남습니다.
시나리오 재생, recording 실행기, VM-task 가짜, synthetic 데이터 및 범위 고정본은 pytest 전용입니다.
명시적 pytest 고정본 빌더는 synthetic 인벤토리 그래프를 연결하고 Azure 인벤토리 예열 또는
종료 수명 주기를 등록하지 않습니다. Interactive 로컬 조립은 항상 실제 운영 Azure 프로바이더를 유지합니다.

FDAI Azure PostgreSQL, Event Hubs, 런타임, 실행기 리소스가 없으면 해당 표면은 런타임
점유 없이 사용 불가 또는 빈으로 표시됩니다. 저장소 카탈로그와 스키마는 관찰된 런타임
근거가 아니라 configuration-as-code이므로 계속 표시합니다.
로컬 및 deployed Operator API factory는 룰의 `Controls` 참조 화면을 위해 동일한 검증된
Best Practice 정의를 로드합니다. 이 동등성은 런타임 점유를 만들지 않습니다. 권위 있는
근거 프로바이더가 없으면 두 factory 모두 모든 컨트롤과 요구사항을 `Unknown`, 출처는
`not_connected`로 노출합니다.
두 factory는 같은 온톨로지 release에 읽기 전용 카탈로그 조회 함수도 등록하므로 로컬 및 deployed
Command Deck 턴은 동일한 타입이 지정된, 범위가 제한된, non-mutating 근거 계약을 사용합니다.

로컬 API는 `GET /system/data-sources`를 제공합니다. 표준 전체 스택에서는 운영 PostgreSQL 읽기 모델 어댑터가 로컬 pgvector를 사용합니다.
로컬 Operator API는 트래픽을 받기 전에 범위가 제한된 `SELECT 1`을 실행합니다. 실패하면 시작을 중단하고 성공하면 PostgreSQL 기반 항목이 `available` 및 `reachable=true`를 보고합니다.
구성된 원격 및 Azure 요청 시점 출처는 자체 근거 계약이 검증할 때까지 `unknown`을 유지합니다.
`FDAI_DATABASE_URL`과 `FDAI_AUTHORITATIVE_OPERATOR_API_BASE_URL`은 상호 배타적인 출처 프로파일이며, 둘을 함께 구성하면 프로바이더를 만들기 전에 시작을 중단합니다.
따라서 매니페스트가 로컬 PostgreSQL을 설명하면서 원격 API가 허용 목록 요청을 처리하는 상태는 허용하지 않습니다.
원격 전달은 디코딩된 정식 허용 목록 경로만 일치시키며 정규화, 인코딩, 중복 구분자, 제어 문자 변형은 로컬에 유지합니다.
업스트림 캐시 지시문을 폐기하고 모든 프록시 응답에 `Cache-Control: no-store`를 보내므로 인증된 운영 근거가 브라우저나 공유 캐시에 저장되지 않습니다.
응답 헤더 전 원격 실패는 범위가 제한된 JSON `503`으로 변환하고, 헤더 이후 실패는 두 번째 ASGI 응답 시작 없이 본문을 닫습니다.
어느 실행 위치에서든 Operator PostgreSQL 저장소가 구성된 경우에만 매니페스트가 `/provision/stream`을 권위 있는 영속 재생 소스로 선언합니다.
저장소가 없으면 등록된 경로를 명시적으로 사용 불가 상태로 두므로 Console은 근거 없이 스트림을 요청하거나 Sample 상태로 대체하지 않습니다.

런타임 스킬 점검도 같은 규칙을 따릅니다. 운영은 트래픽을 받기 전에 signed
PostgreSQL trusted-artifact 기록에서 활성화된 카탈로그를 재구성합니다. Interactive 로컬은 영속
검증된 저장소가 명시적으로 compose되지 않으면 빈 실패 시 차단 스냅샷으로 같은 Reader-gated
`/skills` 계약과 서술기 동사를 노출하며 installed 스킬이나 부하 결과를 만들지 않습니다.

에이전트 활동은 실제 운영 런타임 프레임과 영속 원본 변환 결과를 분리합니다. 로컬 및 배포
프로파일은 모두 `/agents/stream`을 적용하기 전에 `GET /agents/activity`를 불러오며 검사 또는 읽기
이력을 액션 감사 체인에 복사하지 않습니다. 관찰된 에이전트를 선택하면 감사 이벤트를 추론하지 않고
실제 운영 상태, 현재 작업, 런타임 연결, 상태 시각, 스트림 출처 이력 및 인시던트 맥락을 표시합니다.
Headless Pantheon은 control-loop 진행 상황을 전달하는 동일한 `fdai.pipeline.stages` 전송 계층에 실제
상태에서 파생한 `agent.runtime-state` 프레임을 발행합니다. Operator API는 runtime-state 프레임과 단계
프레임을 구분하고 소비자가 실제 운영이며 상태 탐색이 오류가 아닌 에이전트만 전달합니다. Interactive
로컬과 배포는 같은 프로세스 간 경로를 사용하며 로컬 프로파일은 에이전트 activation이나 스트림
의미가 아니라 PostgreSQL 연결만 바꿉니다.
브라우저는 해당 탭이 열려 있는 동안 최근 100개 SSE 프레임도 보존하고 별도 실제 운영 저널로
표시합니다. 런타임 하트비트는 연결을 증명하지만 작업으로 계산하지 않습니다. Collecting,
analyzing, deciding, executing, approving, auditing, 인시던트 및 인계 프레임은 작업으로 계산합니다.
이 저널은 범위가 제한된 및 non-durable이며 reload 시 초기화되고 각 프레임에 기록된 출처를
보존합니다. 추가 전용 감사 로그를 대체하지 않습니다. 두 실행 장소 모두 새로 추가된 재생 이외의
행에 동일한 3초 중립 배경 페이드를 적용하며 최초 이력과 재생 이력에는 이 표시를 적용하지
않습니다. 모션 감소 모드에서는 제한된 시간 동안 정적 배경색을 유지하고, 공유 타이포그래피로
모든 로그 레이블과 주석을 캡션 크기 하한 이상으로 표시합니다. 두 실행 장소 모두 최신순 가상화 활동 목록, 밀리초 시각, 250 ms 갱신 묶음, 출처별 보존 상한, 과거 기록을 읽는 동안 고정되는 읽기 스냅샷을 동일하게 사용합니다. 항상 표시되는 따라가기 버튼은 새 이벤트가 있을 때만 나타나는 이동 버튼으로 대체합니다. 영어와 한국어에 같은 컨트롤을 적용하며 출처의 권위, 영속 보존 및 Waterfall 순서는 바꾸지 않습니다. 정확한 상한과 상호작용 규칙은 [활동 표시 계약](../interfaces/console-evidence-and-resilience-ko.md)에서 정의합니다.

완료된 대화 검토도 같은 분리를 따릅니다. Interactive 로컬 전송 계층은 범위가 제한된 Bragi
`object.turn` 묶음을 발행할 수 있지만 검토자나 영속 제안 저장소를 만들어 내지
않습니다. Deployed headless 런타임은 결정론적 ineligible/지원하지 않는 사유를 기록하고 서로 다른
두 모델 계열이 해석된 경우에만 Azure 검토자를 사용합니다. PostgreSQL은 restart-safe 검토
및 초안 상태를 보관하며 운영 Operator API는 프로세스 기억을 공유하거나 승인 엔드포인트를
추가하지 않고 해당 행을 변환 결과합니다.

로컬 semantic-turn 준비는 정식 checkout 루트에서 안정적인 outbox namespace를 파생합니다.
따라서 여러 worktree가 같은 loopback PostgreSQL을 공유해도 서로의 Operator outbox 행을
claim하거나 재생할 수 없습니다. 배포는 보호된 구성을 통해 서비스 소유 namespace를 계속
제공합니다.

Approval 결정 전달도 재시작 전후에 같은 형태를 유지합니다. 운영은 서명된 A1
결정을 게시하기 전에 PostgreSQL에 기록하고 전달 시도를 체크포인트하며 시작 및 주기적
루프에서 적격한 미전달 증적을 배출합니다. 최종 delivered 또는 abandoned 증적은 이전
상태로 돌아가지 않으며 종료는 이벤트 전송 계층을 닫기 전에 복구를 중지합니다. 배포는
`FDAI_HIL_DECISION_RECOVERY_INTERVAL_SECONDS`,
`FDAI_HIL_DECISION_PUBLISH_TIMEOUT_SECONDS`,
`FDAI_HIL_DECISION_MAX_DELIVERY_ATTEMPTS`로 간격, publish 시간 초과, 전체 시도 상한을
조정할 수 있습니다. 테스트는 in-memory 저장소 및 발행기와 같은 레지스트리 계약을 사용합니다.
Interactive 로컬은 승인자를 만들어 내거나 signed 콜백 auth를 우회하지 않습니다.

Headless Bragi 의미 라우팅은 T1과 같은 한계 임베딩 기능을 사용합니다. 배포는
`FDAI_AGENT_SEMANTIC_COSINE_THRESHOLD`, `FDAI_AGENT_SEMANTIC_MARGIN_THRESHOLD`를 설정할 수 있으며
잘못된 값은 시작을 실패시킵니다. 임베딩 연결이 없으면 명시적, read-intent, 도메인
라우팅을 결정론적하게 유지합니다. 임베딩은 conversational 대체 경로이며 타입이 지정된 액션
트래픽에 들어가지 않습니다.

의미 질의 계획은 모든 실행 장소에서 같은 tier 계약을 따릅니다. Core는 해석된 narrator 또는
`t1.judge` 후보를 최초 frame 및 plan 제안에 사용합니다. T1 제안을 사용할 수 없거나 결정론적
검증을 통과하지 못한 경우에만 별도로 해석된 T2 reasoner로 실패한 단계를 한 번 다시 시도할 수
있습니다. 유효한 명확화, 범위 거부 또는 근거 보류는 모델 tier를 바꾸지 않습니다. T1 용량이
없으면 의미 계획을 사용할 수 없으며 T2부터 시작하지 않습니다.

### Azure-backed 통합

| 서브시스템 | 상태 | 갭 |
|-----------|------|-----|
| 권한 인식 Azure 관측 | 로컬과 배포는 같은 등록 출처 카탈로그, 실행 조건 게이트, 범위가 제한된 프로바이더 probe, PostgreSQL 결과 상태 및 Agent Activity 계약을 사용합니다. | 같은 카탈로그 digest와 출처 결과를 입증하는 통제된 로컬 및 배포 실행 전까지 런타임 검증은 열려 있습니다. |
| OHL 독립 효과 관측 | 배포는 VM Scale Set 및 VM 시작 수집기를 Key Vault 기반 Ed25519 seed에 연결하고, 각각 FinOps와 Resilience 실행 자격 증명 계보를 결속하며, observer, source, verifier 계보를 서로 분리합니다. Core 워크로드는 독립 관측 출처 용도로만 인벤토리 읽기 Managed Identity를 받으며, 연결을 비활성화하면 해당 추가 신원만 제거합니다. | 로컬 interactive는 연결하지 않습니다. 고정본 테스트는 결정론적 키를 주입할 수 있으며 통제된 배포 mailbox 근거는 열려 있습니다. |
| Azure Monitor Logs KQL | 운영과 로컬 어댑터가 `AzureLogAnalyticsQueryProvider`를 공유합니다. | 서버가 소유한 `FDAI_MONITOR_WORKSPACE_ID`가 필요하며 명시적 `query_log`는 사용 불가일 때 실패 시 차단합니다. |
| Managed Identity 토큰 (`WorkloadIdentity`) | Deployed 어댑터 존재 | interactive 로컬은 deployed 실행기로 publish하며 고정본 테스트만 로컬 발급자 사용 |
| 통제된 실행 백엔드 | 프로바이더 중립적인 프로토콜, 프로파일 레지스트리, 영속 PostgreSQL 원장, bubblewrap/VM 어댑터, Azure Container Apps 작업 어댑터가 존재합니다. | 프로파일은 기본적으로 비활성화된이고 로컬 interactive에는 실행기 연결이 없으며 승격 전에 실제 운영 Azure 작업 근거가 필요합니다. |
| 브라우저 근거 | 프로바이더 중립적인 계약, 선택적 Playwright 어댑터, PostgreSQL 산출물, GET-only 점검이 존재합니다. | 기본 unbound이며 interactive 로컬에는 실행기 신원이 없습니다. Isolated restricted-egress 브라우저 런타임과 exact 출처 정책을 구성하기 전에는 사용 불가로 표시합니다. |
| Key Vault 시크릿 프로바이더 (`SecretProvider`) | 배포가 Key Vault 참조 주입 | interactive 어댑터는 환경 참조 사용, 고정본 값은 테스트 전용 |
| GitOps PR 발행기 및 Workflow 도구 | 실제 GitHub 어댑터가 있으며 보호된 Core 구성은 활성 stewardship GitOps 연결 내부에서만 기본 비활성 `workflow_tools_enforce` 입력을 노출합니다. | interactive 실행은 구성된 어댑터를 사용하고 recording 발행기는 테스트 전용입니다. 이 입력을 설정해도 ActionType을 승격하거나 효과 권한을 부여하지 않습니다. |
[권한 인식 관측 캠페인](../operations/observation-campaign-ko.md)은 인벤토리, Activity Log,
Resource 및 Service Health, 메트릭, Log Analytics, 게스트 로그, 네트워크, 비용 및 복구 출처의
주기 커버리지 검사를 조정합니다. 권위 있는 인벤토리 CLI가 전체 조정을 소유합니다. Full-stack
로컬과 배포는 같은 출처 카탈로그와 실행 조건을 확인하는 CLI를 실행합니다. 로컬 PostgreSQL과
승인된 로컬 읽기 자격 증명은 managed 배포 연결을 대체하지만 예약, 커서, 정규화 또는 근거
의미론을 바꾸지 않습니다. Operator API는 승격된 PostgreSQL 상태를 읽으며 프로세스 내부
인벤토리 또는 로그 새로 고침을 소유하지 않습니다.
로컬 그래프 기본값은 500개 리소스와 synthetic 구독 루트입니다. 더 큰 인벤토리는 완전한
커버리지를 조용히 주장하지 않고 `truncated=true`를 설정합니다.
로컬 변환 결과는 링크 타입이 등록되어 있고 두 엔드포인트 id가 모두 선택되며 엔드포인트 타입이 리소스
기록과 일치할 때만 discovered 관계를 보존합니다. 이미 변환 결과된 관계와 엔드포인트
타입까지 정확히 같은 중복은 멱등적 no-op으로 처리합니다. 알 수 없음, mismatched, dangling, self,
conflicting 중복 및 over-limit 링크는 count-only 경고와 함께 폐기합니다. 완전한 리소스
스냅샷은 유지되고 `truncated=true`를 보고합니다.
Resource Graph CLI 확장 또는 ARG 요청을 사용할 수 없으면 로컬 발견은 코어
`az resource list`로 대체 경로합니다. 이 대체 경로는 등록된 리소스 커버리지를 보존하지만 해당
명령이 모든 타입의 관계 속성을 반환하지 않으므로 부분 그래프를 보고할 수 있습니다.

## 동등성 컨트랙트 (MUST)

out-of-process 의존을 건드리는 모든 경계는 다음을 갖춰야:

1. **`shared/providers/` 의 프로토콜** - 중립 wire 계약. `core/` 는 프로토콜만 가져오기.
   `EventBus`, `StateStore`, `SecretProvider`, `WorkloadIdentity`, `Inventory` 및 LLM 경계
   (`EmbeddingModel`, `CrossCheckModel`, `VerifierPolicy`, `GroundingSource`) 이미 준수.
2. **테스트 가짜 구현** - 결정론적, 프로세스 내, secret-free입니다. 자동화 테스트 또는
  committed mock/예시 앱이 명시적 고정본 빌더로만 선택하며 interactive 로컬
  Console은 사용하지 않습니다.
3. **런타임 어댑터** - interactive 프로파일은 전송 계층 및 SSE에 범위가 제한된 로컬 어댑터를 사용할
  수 있습니다. Azure 어댑터는 `delivery/azure/` 하위에 두며 `core/`에는 두지 않습니다.
  어댑터 선택은 Pantheon을 활성화하거나 비활성화하지 않습니다.
4. **Mismatch 시 fail-fast 또는 사용 불가** - interactive/deployed 런타임은 테스트 가짜로
  대체 경로하지 않습니다. 필수 시작 출처는 시작을 실패시키고 선택적 읽기 패널은
  사용 불가로 표시합니다. 조용한 대체 경로는 **금지**
   ([llm-strategy.md § 초기화 Provisioner](../architecture/llm-strategy-ko.md#bootstrap-provisioner) 의
   "no HIL-silent 대체 경로" 룰과 일치).

파이프라인을 exercise하는 모든 테스트는 (1)+(2) 모드로 실행 → CI 동등성 게이트가 Azure 토큰
필요 없음.

자동화 액션 테스트는 에이전트 실행이 예상 최종 상태에 도달할 때까지 기다립니다. 관측된
`verdicted` 같은 intermediate 상태를 완료로 취급하지 않습니다. CI는 서술기 엔드포인트
auto-open도 비활성화하므로 결정론적 동등성 테스트가 Azure CLI를 호출하거나 firewall 룰을
변경하지 않습니다.

실행 백엔드 동등성도 같은 규칙을 따릅니다. 자동화 테스트는 in-memory 원장과 mock HTTP
전송 계층을 연결할 수 있습니다. Interactive 로컬은 비활성화된 프로파일을 shadow 상태 또는 계획
탐색으로 inspect할 수 있지만 작업을 제출하거나 Thor 신원을 받지 않습니다. 배포는 같은
프로바이더 중립적인 조정기를 PostgreSQL 및 injected 실행기 `WorkloadIdentity`에 연결하며 Azure
어댑터는 `delivery/azure/` 아래에 유지합니다.
[거버넌스 적용 실행 백엔드](../interfaces/execution-backends-ko.md)를 참조하세요.

의미 인증 영수증 참조도 같은 동등성 규칙을 따릅니다. Operator는 `FDAI_SEMANTIC_AUTHENTICATION_RECEIPT_REF_ENABLED`가 켜진 경우에만 `operator-core-request` 1.9.0에 콘텐츠가 없는 선택적 `authentication_receipt_ref`를 보냅니다. 이 설정의 기본값은 꺼짐이며, 꺼져 있으면 모든 envelope는 이전 버전과 바이트를 그대로 유지합니다. 1.9.0을 받는 Core를 먼저 배포한 뒤에만 켜십시오. 이 참조 자체는 권한을 부여하지 않습니다. 설정을 켜면 Operator API와 채널 edge는 참조를 보내기 전에 의미 요청마다 콘텐츠가 없는 영수증을 보존하고, 검증기는 바로 그 요청에 보존된 영수증으로 `case-history-read`를 확인합니다. 설정이 꺼져 있으면 Pattern 읽기는 계속 실패 시 차단됩니다.

Trial 만료 워터마크도 같은 규칙을 따릅니다. 로컬과 배포된 Core는 모두 해석한 안내 값을
각자의 `licensing_entitlement_state` 행에 게시하고, 모든 Operator는 인증된 응답에 같은 방식으로
이 값을 표시합니다. 검증된 로컬 발급자 워크스테이션은 `none`을 게시하며, 그 밖의 로컬
체크아웃은 사용권이 없는 배포와 같은 워터마크를 표시합니다. 어떤 실행 장소, 테스트 대역,
설정도 워터마크를 숨기지 않습니다.

개발용 [Hub 관리형 수명 주기](hub-managed-lifecycle-ko.md)도 같은 규칙을 따릅니다. 설치 경로는
독립 축입니다. Hub 관리형 설치는 source 설치나 오프라인 패키지 설치와 같은 권위 있는 소스,
계약, 런타임 범위 증적을 바인딩하며, Lifecycle Agent는 컨트롤 플레인 동작을 바꾸지 않습니다.
독립 `infra/lifecycle-agent` 루트는 Agent 신원과 federation, 정확한 API 역할, 영구 상태,
워크로드 네임스페이스에 한정된 권한만 만듭니다. Azure 관리 리소스 역할은 부여하지 않으며,
설치본의 등록, 소유권, 서명된 입력과 Plan이 독립적으로 완료될 때까지 Agent를 시작하지 않습니다.

코드 보안 검토와 팩 화면은 로컬과 배포 환경에서 같은 `state_kv` 행을 읽으며, `/code-security/reviews`와
`/code-security/packs`는 지속형 operational-state 출처로 선언됩니다. 실행 위치에 따른 차이는 LLM
렌즈 호출의 신원 하나입니다. 배포 환경은 Managed Identity를, 로컬 실행은 `--lens-identity azure-cli`를
사용합니다. 저장소 등록과 Console 스캔 요청도 `state_kv` 행이며, 두 실행 위치 모두
`/code-security/repositories`와 `/code-security/scan-requests`로 제공되고, 이슈 요약은
`/code-security/issues`로 제공됩니다. 요청 작업자와 예약 작업자는 두 위치에서 같은 범위가 제한된
배치입니다. 로컬 전체 스택 감독자와 배포된 스캐너 작업자 워크로드는 스캔 실행 이미지에서 같은
`serve-workers` 명령을 실행합니다. 기본적으로 5초마다 대기 요청을, 5분마다 활성 저장소 리비전을
확인하고 공유 heartbeat를 기록하며 각 배치를 직렬화합니다. 등록할 때 처음 스캔을 한 번 수행하고,
이후 예약 주기는 정확한 리비전이 바뀐 경우에만 스캔합니다. 실행 위치별 조립은 데이터베이스 역할,
스캐너 캐시, GitHub 읽기 신원, 작업 루트, 이벤트 전송만 제공합니다. 어느 위치도 요청, 검토, 권한
계약을 바꾸지 않습니다.

## 배포자-스코프 LLM 프로비저닝

Cognitive deployment를 변경할 수 있는 보호된 전체 계획은 해석기를 실행하고 적용할 정확한 매니페스트를 봉인합니다. Terraform은 해당 publisher의 기능이 해석될 때만 각 provider 계정을 만들므로 파트너 전용 결과는 Foundry를 유지하고 Azure OpenAI 계정 할당량을 요청하지 않습니다. 개발 게이트웨이 대상 계획도 기존 종속성을 보존하도록 현재 기능 맵을 해석합니다. 대상 집합에 cognitive deployment가 없으므로 완결성 결과는 차단하지 않습니다.

![배포자-스코프 LLM 프로비저닝. 주요 단계는 [terraform apply\], az account show / + 배포자 principal 해결, Bootstrap audit entry: / deployer_object_id, sub, region, rule-catalog/llm-registry.yaml 읽기, Azure 카탈로그 조회: / var.region 에서 / 사용가능한 Foundry / AOAI SKU, 배포자가 / Cognitive Services Contributor / 대상 subscription에 있음?, 경고 emit: / LLM 프로비저닝 스킵 / T2 capability = HIL-only, preferred family 사용가능 / AND 배포자 sub 쿼터 있음?, 이 capability HIL-only 마킹 / 나머지는 계속, deployment 프로비저닝 / cap_tpm 은 registry에서, mixed-model 불변식: / primary.publisher != secondary.publisher?, 명확한 에러로 abort / (fork가 preference 확장)입니다.](../../diagrams/generated/fdai-roadmap-deployment-dev-and-deploy-parity-01.ko.svg)

**배포자 권한 게이트** (해석기가 카탈로그 건드리기 전 확인):

| 체크 | 실패 모드 | 후속조치 |
|------|---------|--------|
| `az account show` 가 로그인된 principal 반환 | abort - 배포자가 `az login` 필요 | 한 줄 진단 |
| principal이 대상 구독에 `Cognitive Services Contributor` (또는 `Owner`) 보유 | LLM 프로비저닝 스킵, 모든 `t2.*` 및 `t1.judge` 기능을 `hil-only` 로, 경고 발행 | 포크가 역할 부여 후 재실행 |
| 리전이 각 기능 선호 설정 중 최소 하나 계열 노출 | 해당 기능만 `hil-only` 마킹, 경고 | 포크가 `llm-registry.yaml` 선호 설정 확장 후 재실행 |
| 배포자 구독이 요청한 `capacity_tpm` 쿼터 보유 | 요청의 ≥ 20% 이상 큰 최대 사용가능 용량으로 축소; 미만이면 거부 | 포크가 쿼터 증가 요청 |
| Mixed-model 불변식 (`t2.reasoner.primary.publisher != t2.reasoner.secondary.publisher`) 해석 후 만족 | **abort** - quality 게이트 통과 못하는 T2 계층 부분 배포 안 함 | 포크가 선호 설정 조정 |

해석기 결과 산출물은 배포자 `object_id`, 구독, 리전, resolved 기능 지도와 사유를 포함합니다. 동일 레지스트리 + 카탈로그 + 권한 + 할당량 입력은 동일 JSON을 산출합니다.
감사 저장소 덧붙이기는 해석기 호출자가 소유합니다.

## 작업 계획 (phased, 가산)

전체 단계별 계획은 [개발 및 배포 동등성 작업 계획](dev-and-deploy-parity-work-plan-ko.md)을 참조하세요.

## 포크 측 재정의

[배포 포크 재정의 참조](../../reference/deployment-fork-overrides-ko.md)를 사용해 테넌트 값과
프로바이더별 바인딩을 업스트림 저장소 밖에 유지합니다.

## 검증 게이트

각 작업 항목은 CI에서 증명 가능해야:

- 명시적 고정본 프로파일은 `delivery.azure.*` 모듈을 가져오기하지 않습니다. Interactive 로컬은
  권위 있는 프로파일이 선택한 Azure 어댑터를 사용합니다.
- 동일한 입력, App 역할, 승격 상태, risk 구성은 로컬 및 deployed에서 같은 판정과
  프로세스 전이를 만듭니다.
- full-authority 개발 프로필 선택은 로컬 또는 배포 실행 장소와 독립적입니다. 두 장소 모두
  동일한 변경 불가능 프로필, 최신 권위 있는 바인딩 소스, Owner 검사, 구분된 실행기, 정확한
  작업 확인을 요구합니다. 바인딩되지 않은 로컬 도우미는 합성 범위나 안전장치 증적을 대신
  만들지 않습니다. 바인딩되지 않은 배포는 기존 다중 운영자 경로를 유지하며, 프로필을
  명시적으로 선택한 상태라면 안전하게 차단합니다.
- 단독 운영자 프로덕션 승인 프로필도 실행 장소와 독립적입니다. 로컬과 배포 실행은 같은 Core 결정
  규칙을 적용하며, 어느 장소도 운영자를 지정한 승인 정책 개정 없이 이 프로필을 선택할 수 없습니다.
- Interactive 로컬은 15개 에이전트를 기본 시작합니다. Event Hubs가 있으면 Azure 전송 계층을,
  없으면 범위가 제한된 프로세스 내 EventBus/SSE를 사용하며 recording/in-memory 실행기는 연결하지 않습니다.
- `Reader` 롤만 있는 fresh 구독에서 `enable_llm=false` 로 Terraform 계획 성공 →
  LLM 모듈이 정말 명시적 선택 임을 증명.
- 모든 `infra/services/*` 루트가 CI에 고정된 Terraform으로 오프라인 초기화와 `terraform validate`를
  통과합니다. 이 루트들은 `service-deploy.yml`이 배포하고 모든 offline 키트에 포함되므로, 구성
  오류가 배포 중이 아니라 CI에서 실패합니다.
- 하나의 offline 배포 키트에 포함되는 모든 Terraform 루트는 같은 AzureRM 및 Random provider
  버전을 선택합니다. 각 루트는 검토된 자체 lock과 해시 집합을 유지하며 mirror는 공유 provider
  archive를 한 번만 저장합니다.
- 녹화된 리전 카탈로그에 대한 해석기 예행 실행이 고정된 `resolved-models.json` 해시 →
  멱등성 증명.

## 관련 문서

| 알아볼 내용 | 읽을 문서 |
|-------------|-----------|
| 구현 상태 및 남은 작업 | [구현 원장](../../roadmap-implementation/deployment/dev-and-deploy-parity.md) |
| 로컬 및 배포된 Operator API가 쓰는 공유 Workflow 검증 컨텍스트 | [프로세스 자동화](../decisioning/process-automation-ko.md#71-공유-검증-소유자-설계) |
