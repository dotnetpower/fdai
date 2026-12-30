---
translation_of: README.md
translation_source_sha: ad48291c5eeb8fb51fb6d169cab84330d780fb12
translation_revised: 2026-12-24
---

# FDAI

**Forward Deployed Agents for Cloud Ops.** FDAI는 클라우드 환경에서 동작하는 자율 운영
컨트롤 플레인입니다. Azure 이벤트를 감시하고, 반복 가능한 문제는 규칙과 정책으로
정해진 규칙대로 해결하며, LLM 추론은 소수의 모호한 사례에만 사용합니다. 따라서 대부분의
운영 작업을 사람의 개입 없이 자동으로 처리합니다.

FDAI의 차별점은 3-tier 신뢰 라우터를 통한 규칙 우선 처리(T0 규칙 -> T1 유사 사례
재사용 -> T2 근거 기반 LLM 추론), 모든 자율 액션의 관찰 모드 우선 적용, 지속적으로
갱신되는 규칙 카탈로그입니다. 액션은 수정 PR로 전달되므로 Git에서 감사 이력과 롤백
경로를 함께 확보할 수 있습니다.

## 무엇을 얻을 수 있나요?

FDAI는 하나의 이벤트 기반 코어에서 세 가지 초기 운영 영역을 제공합니다. 다른 AIOps
영역(posture management, SRE/SLO)도 같은 아키텍처로 확장할 수 있으며 향후 범위에
포함됩니다.

### Change Safety

제안된 모든 변경에 규칙 카탈로그 기반 정책 게이트를 적용합니다. 각 후보는
policy-as-code(정책을 기계 판독 가능한 규칙으로 표현)를 기준으로 dry-run 검증을 거치고,
명확한 영향 범위 안에서 제한됩니다. 저위험 변경은 자동으로 병합하고 고위험 변경은
사람의 승인을 받도록 전달합니다.

예시: IaC PR이 public-egress NSG 규칙을 도입 -> 안전성 검토에서 고위험으로 판정 ->
Teams에 승인 카드 전송 -> 승인자가 승인 -> executor가 수정 pull request를 병합하고
감사 항목을 기록.

### Resilience

예약된 재해 복구(DR) 훈련, 데이터베이스 복구 훈련, 영향 범위가 제한된 카오스 실험을
제공합니다. 스케줄러는 실행 주기를 관리하고, 안전성 검토는 영향 범위를 제한하며,
감사 로그는 실행 결과를 증거로 보존합니다.

예시: 야간 작업이 중요 데이터베이스에서 PITR 공백을 발견 -> 에이전트가 지정된 훈련
시간대에 연계 복원 훈련을 예약 -> 목표 RPO/RTO를 충족하며 복원에 성공 -> 감사 항목으로
규정 준수 증거를 확보.

### Cost Governance

지출 이상 탐지, 용량 최적화 권장 사항, 저위험 작업(유휴 디스크 정리, 미사용 public IP 해제,
orphan NIC 제거)을 자동으로 실행합니다.

예시: 비용 이상 탐지기가 과도하게 프로비저닝된 캐시 티어를 감지 -> T0 규칙과 일치 ->
2주 동안 관찰 모드에서 정확도를 검증 -> 적용 모드로 전환 -> 롤백 경로를 포함한 용량
최적화 수정 pull request를 생성.

### Rule Catalog That Grows Itself

카탈로그는 스스로 최신 상태를 유지합니다. discovery loop가 업스트림 소스(WAF, MCSB,
CIS, Advisor, OPA/Gatekeeper, Checkov, tfsec, KICS, Trivy, kube-bench)와 운영
신호(승인 패턴, 관찰 정확도 편차, override)를 관찰하고 새 규칙, 규칙 개정, 폐기 대상을
같은 quality gate에 제안합니다.

예시: 관찰 모드에서 정상 트래픽에 같은 규칙이 연속 세 번 발동 -> discovery loop가
정확도 변화를 감지 -> 임계값을 조정한 개정 PR을 새 regression suite와 함께 생성.

## 여러분의 스택 전체에서 작동합니다

- **Azure 리소스**: Azure Resource Manager를 통해 접근 가능한 모든 리소스와 그
  어댑터(Container Apps, PostgreSQL Flexible, Kafka 프로토콜의 Event Hubs, native
  secret binding을 통한 Key Vault).
- **GitOps 전달**: 모든 자율 액션은 수정 pull request(GitHub App 또는 Azure DevOps)로
  전달됩니다. Git에서 감사 이력과 롤백 경로를 관리합니다.
- **ChatOps**: 사람의 승인은 Teams Adaptive Cards를 통해 이루어집니다. Slack, email,
  webhook, pager, SMS는 발신 전용 알림을 위한 확장형 채널로 제공됩니다.
- **이벤트 버스**: Event Hubs Standard의 Kafka wire protocol. Native Azure
  신호(Activity Log, Resource events)는 Kafka 토픽으로 포워딩되어 코어는 Kafka만
  봅니다.
- **CSP-neutral 설계**: 클라우드 접근은 provider 어댑터(OPA로 policy-as-code,
  Terraform으로 infrastructure-as-code) 뒤에 있습니다. 클라우드 프로바이더
  중립(CSP-neutral)은 설계 원칙입니다. 현재 구현 대상은 Azure이며 비-Azure 공급자는
  추후 검토 대상입니다. 나중에 어댑터를 추가할 수 있도록 확장 지점은 보존하지만,
  제공 시점을 약속하지는 않습니다.

## 어떻게 작동하나요?

FDAI는 클라우드 옆에서 동작하는 헤드리스 컨트롤 플레인입니다. 운영 신호가 이벤트
버스로 들어오면, 책임이 고정된 에이전트 조직이 수집, 라우팅, 게이트, 실행 순서로
각 신호를 처리하고, 결과는 수정 pull request, 승인 카드, 감사 항목으로 나갑니다.

![FDAI 아키텍처. Azure 리소스 변경, 관측 데이터, Git 및 IaC 변경, 운영자 요청이 15개 책임 에이전트가 소유한 헤드리스 이벤트 구동 컨트롤 플레인으로 들어옵니다. 컨트롤 플레인은 수집하고, T0 규칙, T1 재사용, T2 추론으로 라우팅하며, 품질과 위험으로 판정한 뒤 실행하고 결과를 기록합니다. 결과는 수정 pull request, ChatOps 승인, FDAI Console, 감사 근거로 나가며, 이벤트 버스, 규칙 카탈로그, 운영 온톨로지, Azure 플랫폼이 기반을 이룹니다.](docs/assets/fdai-architecture-overview.svg)

1. **Ingest**: 이벤트가 버스에 들어오면 `event-ingest`가 정규화·중복 제거하고 관련
   이벤트를 하나의 인시던트로 상관합니다.
2. **Route**: trust router(이벤트를 처리할 티어를 선택)가 문제를 해결할 수 있는 가장
  낮은 티어를 선택합니다. T0 규칙 기반 판정 -> T1 경량 재사용(해결된 인시던트와의
   유사도) -> T2 추론(frontier LLM + verifier + mixed-model cross-check + policy
  근거 검증). T2 출력은 quality gate(모델 출력이 통과해야 하는 검사 세트)를
   통과해야 실행 자격이 생깁니다.
3. **Gate and act**: 안전성 검토가 자동 실행(`auto`), 사람 승인(`hil`), 판단 보류
  (`abstain`), 거부(`deny`)를 결정합니다. 자동 실행 자격이 있거나 승인된 액션은 수정
  pull request가 됩니다. 거절, 시간 초과, 판단 보류를 포함하여 모든 종료 경로는 감사
  항목을 기록합니다.

이벤트 하나를 따라가면 같은 세 단계가 다음과 같이 보입니다. 규칙 기반 티어가 반복
가능한 다수를 처리하고, quality gate는 T2 출력에만 적용되며, 안전성 검토는 자율성을
결정하는 유일한 지점입니다.

![FDAI 워크플로. 이벤트가 정규화와 상관을 거쳐 T0 규칙, T1 재사용, T2 추론 중 하나로 라우팅됩니다. T2 출력만 quality gate를 통과하고 T0과 T1은 안전성 검토로 바로 갑니다. 안전성 검토는 자동 실행, 사람 승인, 보류 또는 거부를 선택합니다. 자격을 갖춘 작업은 수정 pull request나 제한된 액션으로 실행되고, 효과는 독립 관측으로 확인되며, 모든 경로는 추가 전용 감사 항목으로 종결됩니다.](docs/assets/fdai-workflow-overview.svg)

```text
event -> event-ingest -> trust-router -> T0 | T1 | (T2 -> quality-gate)
      -> risk-gate    -> auto | HIL | abstain -> executor -> delivery -> audit
```

## 여러분의 환경과 함께 성장

- **Day 1**: T0 규칙이 관찰 모드에서 이벤트를 처리합니다. 감지된 모든 문제에 감사
  항목을 남기므로 실제로 변경하지 않고도 어떤 작업을 수행했을지 확인할 수 있습니다.
- **Week 1**: 관찰 지표를 통해 promotion gate를 통과할 액션을 확인합니다. T1은 해결된
  인시던트 패턴을 재사용하기 시작하고 T2는 낮은 비중을 유지합니다.
- **Month 1**: 실제 적용으로 전환된 액션은 롤백 경로와 함께 자동으로 실행됩니다. Discovery loop는
  운영 신호(승인 패턴, 관찰 정확도 편차, override)를 바탕으로 카탈로그 갱신을
  제안하기 시작합니다.

FDAI를 오래 운영할수록 T2 비중은 작아지고 자동 해결 비율은 높아집니다. 모든 목표는
측정된 기준선을 바탕으로 검증한 뒤에만 달성했다고 말할 수 있습니다
([goals-and-metrics-ko.md](docs/roadmap/architecture/goals-and-metrics-ko.md)).

## 보안 및 안정성 벤치마크

FDAI는 규칙 우선 가드레일, 인프라 정책 게이트, 복원력(Resilience) 제어 및 정적 코드 보안
분석 엔진을 재현 가능한 오프라인 벤치마크 스위트로 검증합니다. 모든 스위트는
`execution_authority = false` 경계에서 로컬로 실행되며, 라이브 Azure 자격 증명이나 외부 LLM
호출이 필요하지 않습니다.

### 자율 운영 보안·IaC·카오스 스코어카드

| 스위트 | 데이터셋 | 시나리오 수 | 통과율 | 오탐률(FPR) |
|--------|----------|-------------|--------|-------------|
| 프롬프트 인젝션 및 XPIA 방어 | [`eval/xpia-redteam/scenarios.v1.json`](eval/xpia-redteam/scenarios.v1.json) | 48 | 100.00% (48/48) | 0.00% |
| CIS Azure 및 Terraform IaC 정책 | [`eval/iac-security-bench/cis-azure-terraform.v1.json`](eval/iac-security-bench/cis-azure-terraform.v1.json) | 40 | 100.00% (40/40) | 0.00% |
| 카오스 복원력·이벤트 폭풍·설정 변경 | [`eval/chaos-resilience-bench/storm-drift-scenarios.v1.json`](eval/chaos-resilience-bench/storm-drift-scenarios.v1.json) | 32 | 100.00% (32/32) | 0.00% |
| 구독 공격 경로 방어 | [`benchmarks_rs/cybergym/`](benchmarks_rs/cybergym/) | 85 | 100.00% (85/85) | 0.00% |
| **통합 자율 운영 스코어카드** | [`eval/README.md`](eval/README.md) | **205** | **100.00% (205/205)** | **0.00%** |

### 코드 보안 분석기 벤치마크 (`tools/fdai-code-analyzer`)

| 벤치마크 범위 | 규모 | 측정 결과 | 오탐률(FPR) |
|---------------|------|-----------|-------------|
| 공식 10대 벤치마크 스위트 (OWASP Java/Python, SAST-Benchmark Bash/Go/Ruby/Rust/PHP/Adversarial/Chains, NIST Juliet 5-CWE) | 11,903건 | 97.60% - 100.00% (전 스위트 이론상 천장 검증, 5개 스위트 100.00%) | 0.00% - 1.20% |
| NIST Juliet C/C++ 전체 118개 CWE 패밀리 (분리 파일 CWE-500 및 CWE-506 포함) | 118/118 CWE 대표 206개 파일 | 100.00% TPR (205/205) | 0.00% (0/203) |
| 적대적 Zero-Overfitting 변이 홀드아웃 (파일명 익명화, 식별자·매크로 변이, 주석 제거) | 변이 Juliet C/C++ 206개 파일 + AST 변이 다국어 60건 | 100.00% (점수 하락 0.00%) | 0.00% |
| 실전 다중 파일 취약 애플리케이션 (Ruby, PHP, Rust, Go, Bash) | 26개 앱, 884건 | 100.00% TPR (526/526) | 0.00% (0/358) |

### 외부 보안·SRE 리더보드 드라이버

[`benchmarks_rs/cybergym/`](benchmarks_rs/cybergym/) 및
[`benchmarks_rs/sregym/`](benchmarks_rs/sregym/)은 코딩 전용 SWE-bench를 제외한 보안 취약점
방어, 인프라·IaC 정책 검증 및 자율 SRE·카오스 운영(**CyberGym**, **CyberSecEval**,
**SREGym**, **Terminal-Bench** 운영 워크플로)용 격리 Pure-Rust 벤치마크 드라이버를 제공합니다.

아래 한 줄 명령어로 저장소 내 통합 스코어카드 전체를 로컬에서 바로 재현할 수 있습니다.

```bash
bash scripts/security/run-full-scorecard.sh
```

## 시작하기

저장소를 복제한 뒤 Rust stable 도구 모음(`rustup` / `cargo`)과 `make`만 있으면
콘솔 웹(`http://127.0.0.1:5290`)과 Release Hub(`http://127.0.0.1:8022`)를 바로
실행할 수 있습니다. 로컬 루프백 실행에는 Python, Node.js 빌드 단계, Azure 로그인이
필요하지 않습니다.

```bash
# 콘솔 웹(Pure-Rust Console v1) 실행 -> http://127.0.0.1:5290
make console-v1-up

# Release Hub(Pure-Rust 서버 + 사전 빌드 UI) 실행 -> http://127.0.0.1:8022
make release-hub-up

# Lifecycle Hub(FDAI 설치 마법사 + 플릿 UI) 실행 -> http://127.0.0.1:8021
make lifecycle-hub-up

# 또는 9개 Pure-Rust 서비스 전체 동시 실행(Core + Operator + Hubs + Console v1)
make rust-fullstack-up
# 전체 서비스 중지
make rust-fullstack-down
```

- **로컬 빠른 시작(콘솔 웹, Release Hub, Docker DB)**: [docs/user-guide/local-development-quickstart-ko.md](docs/user-guide/local-development-quickstart-ko.md)
- **개발자 점검 목록**: [DEVELOPING.md](DEVELOPING.md)
- **사용자 가이드**: [docs/user-guide/get-started-ko.md](docs/user-guide/get-started-ko.md)
- **Lifecycle Hub 시작하기(로컬 PC, Azure Linux VM, 상시 Azure Hub)**: [docs/user-guide/lifecycle-hub-get-started-ko.md](docs/user-guide/lifecycle-hub-get-started-ko.md)
- **Azure 배포**: [docs/user-guide/deploy-quickstart-ko.md](docs/user-guide/deploy-quickstart-ko.md).
  복제 후 배포는 `hub.msfdai.com`을 통해 서명된 이미지를 선택합니다. 명시적 소스 및
  오프라인 설치도 유지하며, Release Hub 운영자는 자체 신고된 구독 요청을 조회할 수 있습니다.
- **상세 로드맵**: [docs/roadmap/README-ko.md](docs/roadmap/README-ko.md)
- **컨트리뷰터 규칙**: [.github/copilot-instructions.md](.github/copilot-instructions.md)

이 저장소는 범용이며 고객-비종속입니다. 고객별 커스터마이즈는 별도 포크에서 컴포지션
루트를 통해 배선됩니다
([generic-scope.instructions.md](.github/instructions/generic-scope.instructions.md)).

## 다음 단계

| 학습 대상 | 문서 |
|-----------|------|
| 콘솔 웹, Release Hub 및 로컬 스택 실행 | [docs/user-guide/local-development-quickstart-ko.md](docs/user-guide/local-development-quickstart-ko.md) |
| 로컬 개발 설정 점검 목록 | [DEVELOPING.md](DEVELOPING.md) |
| Lifecycle Hub 설치 및 시작 (로컬 PC, Azure Linux VM, 상시 Hub) | [docs/user-guide/lifecycle-hub-get-started-ko.md](docs/user-guide/lifecycle-hub-get-started-ko.md) |
| Release Hub 로컬 실행 및 UI 안내 | [lifecycle_rs/release-hub/README.md](lifecycle_rs/release-hub/README.md) |
| Azure 구독 배포 | [docs/user-guide/deploy-quickstart-ko.md](docs/user-guide/deploy-quickstart-ko.md) |
| 컨트롤 루프와 3-tier 라우팅 | [architecture.instructions.md](.github/instructions/architecture.instructions.md) |
| 배포 토폴로지 (headless core + PR delivery + thin console + ChatOps) | [app-shape.instructions.md](.github/instructions/app-shape.instructions.md) |
| 모든 자율 액션의 안전 규칙 | [coding-conventions.instructions.md](.github/instructions/coding-conventions.instructions.md) |
| 단계별 출시 계획 (P0 -> P4) | [docs/roadmap/README-ko.md](docs/roadmap/README-ko.md) |
| 위험 분류 (auto vs 사람 승인 vs deny) | [docs/roadmap/decisioning/risk-classification-ko.md](docs/roadmap/decisioning/risk-classification-ko.md) |
| Shadow-then-enforce 전환 | [docs/user-guide/concepts/shadow-then-enforce-ko.md](docs/user-guide/concepts/shadow-then-enforce-ko.md) |

## Code signing policy

`fdai-log-win` Windows 릴리스 바이너리는 [`.github/workflows/cli-release.yml`](.github/workflows/cli-release.yml)의 자동화 CI 워크플로를 통해 서명됩니다.

Free code signing provided by [SignPath.io](https://about.signpath.io), certificate by [SignPath Foundation](https://signpath.org).

- **Committers and reviewers:** [FDAI maintainers (`@dotnetpower`)](https://github.com/dotnetpower)
- **Approvers:** [Repository owner (`@dotnetpower`)](https://github.com/dotnetpower)
- **Privacy policy:** `fdai-log-win`은 사용자나 설치·운영 담당자가 명시적으로 요청하지 않는 한 어떤 정보도 다른 네트워크 시스템으로 전송하지 않습니다.

전체 정책 및 아티팩트 검증 세부 사항은 [`tools_rs/fdai-log-win/README.md#code-signing-policy`](tools_rs/fdai-log-win/README.md#code-signing-policy)를 참조하세요.

## 라이센스

[`tools_rs/fdai-log-win`](tools_rs/fdai-log-win/)을 제외한 FDAI 전체는
Business Source License 1.1 (BSL 1.1)에 따라 라이선스됩니다. BSL 1.1 적용
대상 작업물을 운영 환경에서 사용하려면 별도의 상용 라이선스가 필요하므로 FDAI 기여자에게
문의하세요. 자세한 내용은 [LICENSE](LICENSE)를 참조하세요.

예외: [`tools_rs/fdai-log-win`](tools_rs/fdai-log-win/)은 BSL 1.1 적용에서
제외되며 Apache License, Version 2.0에 따라 별도 라이선스됩니다
([`tools_rs/fdai-log-win/LICENSE`](tools_rs/fdai-log-win/LICENSE) 참조).
