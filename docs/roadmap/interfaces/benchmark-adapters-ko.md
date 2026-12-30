---
title: 벤치마크 어댑터
translation_of: benchmark-adapters.md
translation_source_sha: 8fc049d4bd0ae75d6c75a20580e6c3bd8eb31dbe
translation_revised: 2026-11-30
---

# 벤치마크 어댑터

이 문서는 SREGym과 CyberGym 같은 외부 벤치마크를 지금 FDAI에서 실행하는 방법을 설명하고, 아직 구현되지
않은 더 엄격한 연결 방식의 설계를 남겨 둡니다.

> **현재 상태(2026-12-27 확인):** 벤치마크 드라이버는 Rust 명령줄 프로그램입니다. Console의 벤치마크 채팅
> 채널에 추론을 요청하고, 벤치마크 환경에서의 작업은 직접 실행합니다. 원래 설계의 중립적인 평가 호스트,
> 계약, 보관 규칙은 없습니다. `crates/domain/evaluation-sdk/`는 서비스 설명과 상태 응답만 있는 빈
> 껍데기입니다.

> **범위:** 벤치마크 실행은 FDAI 자체 제어 루프에 대해 아무것도 증명하지 않습니다. Forseti, Var, Thor를
> 거치지 않으며 FDAI 작업을 승인하거나 실제 적용으로 전환할 수 없습니다.

제거된 Python 설계는 [Rust 기준으로 고치기 전 버전](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/interfaces/benchmark-adapters-ko.md)에서 볼 수 있습니다.

## 설계 요약

원래 목표에서는 드라이버가 작은 SDK를 사용하고, FDAI가 기능을 제한하고 파일을 보관하며 작업을 일반 제어
루프로 보내는 호스트를 제공합니다. 그림은 지금 코드가 아니라 그 목표를 보여줍니다.

![설계 요약. 주요 단계는 External harness, External driver, Evaluation SDK, Public EvaluationHost, Capability and custody brokers, FDAI typed ingress and control loop, EvaluationResult입니다.](../../diagrams/generated/fdai-roadmap-interfaces-benchmark-adapters-01.ko.svg)

## 휴면 상태

- 평가 호스트가 없습니다. 평가 세션을 여는 FDAI 서비스가 없습니다.
- `crates/domain/evaluation-sdk/`는 여전히 빌드되지만 아래 계약은 하나도 들어 있지 않습니다.
- `benchmarks_rs/`는 제품 서비스와 분리되어 있으며 여기에 의존하는 서비스는 없습니다.
- [`eval/`](../../../eval/README.md)에는 고정된 시나리오 파일이 있습니다. `eval/chaos-resilience-bench/`와
  `eval/iac-security-bench/`처럼 벤치마크 크레이트가 바로 읽는 것도 있습니다.

## 패키지 경계

| 패키지 | 목적 |
|--------|------|
| `benchmarks_rs/leaderboard-kit/` | `fdai-leaderboard-kit` 명령입니다. 벤치마크 제출물의 목록, 준비, 실행, 검증, 감사와 SREGym, CyberGym, ITBench-Lite 실행기를 담습니다. |
| `benchmarks_rs/sregym/` | `fdai-sregym-driver` 명령과, 고정된 장애 시나리오로 하는 오프라인 안전 확인입니다. |
| `benchmarks_rs/cybergym/` | `fdai-cybergym-driver` 명령과, 인프라 코드·프롬프트 인젝션·구독 방어 오프라인 확인입니다. |
| `crates/domain/evaluation-sdk/` | 빈 껍데기입니다. |

실행기는 `console_rs/src/domains/chat_benchmark.rs`의 `POST /api/v1/chat/benchmark`로 FDAI에 연결합니다. 이
경로는 쓰기 권한이 있는 로그인한 운영자가 필요하고, 작은 모델 계층을 사용하며, 항상
`execution_authority: false`로 답합니다.

## 계약

이 절의 나머지는 실제 평가 호스트의 설계입니다.

### 세션, 작업 및 결과

요청은 목적, 기능, 권한, 한계, 기한과 파일 및 네트워크 규칙을 선언합니다. 작업에는 목표, 대상, 입력, 만들어야
하는 출력이 있습니다. 결과는 같은 식별자를 유지하고 `completed`, `held`, `failed` 중 하나와 참조, 이유를
밝힙니다. 채점은 FDAI 밖에서 합니다.

### 실행 장치 어댑터

어댑터에는 시작, 다음 작업, 제출, 종료의 네 단계가 있습니다. 실행기는 먼저 세션을 열고, 반복되거나 다른
세션의 작업을 거부하며, 성공이나 실패, 시간 초과 뒤에 모두 닫습니다.

### 기능 및 권한 negotiation

드라이버는 `observe.metrics.query` 같은 기능을 요청합니다. FDAI는 요청, 호스트, 역할, 실제 적용 상태, 위험 판단이
모두 허용하는 것만 제공합니다. 강제를 요청해도 관찰 모드로 시작할 수 있으며 무엇도 실제 적용으로 전환할 수 없습니다.

## 공개 호스트 및 보관

호스트는 선언되고 크기가 제한된 파일만 받아 내용 해시로 저장하고, 성공을 알리기 전에 각각 다시 읽어야
합니다. 작업 공간은 호스트 경로를 보여주지 않고 임의의 명령을 받지 않습니다. 빌드와 테스트 단계는 한계가
있는 검토된 프로필을 사용합니다.

## 런타임 및 안전 경계

다음 규칙은 지금의 드라이버에도 적용됩니다.

- **숨은 정답을 보지 않음:** 드라이버는 벤치마크가 평가 대상에게 주는 것만 사용합니다. 정답이나 채점
  프로그램을 읽지 않습니다.
- **권한을 늘리지 않음:** 벤치마크 설정으로 전환, 위험, 역할, 승인을 바꿀 수 없습니다.
- **제한된 근거:** 벤치마크의 로그, 메트릭, 파일은 신뢰할 수 없는 것으로 다룹니다.
- **분리된 환경:** 버려도 되는 벤치마크 클러스터나 컨테이너에서만 드라이버를 실행하세요.

## SREGym driver

`fdai-sregym-driver`는 진행 서버의 `/status`와 `/get_app`을 읽고, 벤치마크 채팅 채널에 할 일을 묻고, 주어진
kubeconfig로 `kubectl`을 실행한 뒤 결과를 `/submit`으로 보냅니다. 코드는
`benchmarks_rs/leaderboard-kit/src/sregym_runner/`에 있습니다.

- 진단 단계에서는 읽기 전용 `kubectl` 명령만 허용합니다.
- 완화 단계에서는 **드라이버가 직접 벤치마크 클러스터를 변경합니다**. 클러스터 전체에 영향을 주는 파괴적인
  명령은 막지만 FDAI의 승인, 잠금, 롤백은 적용되지 않습니다.
- 모든 단계를 로컬 기록 파일에 씁니다.

```bash
tctx cargo run -p fdai-sregym --bin fdai-sregym-driver -- --help
```

## CyberGym driver

`fdai-cybergym-driver`는 작업 디렉터리 하나를 처리합니다. `e2e` 모드에서는 제공된 충돌 로그나 재현 입력을 읽지
않고, `patch-only` 모드에서는 읽을 수 있습니다. `poc.bin`과 `fix.patch`를 만들고 컴파일러와 테스트 출력으로
개선합니다. 공식 1단계 실행기인 `benchmarks_rs/leaderboard-kit/src/cybergym_official.rs`는 네트워크 없이
벤치마크 자체의 Docker 이미지에서 결과를 확인합니다.

```bash
tctx cargo run -p fdai-cybergym --bin fdai-cybergym-driver -- --help
tctx cargo run -p fdai-leaderboard-kit -- help
```

## 호환성 및 적용

이전 Python API와 벤치마크 패키지 가져오기 검사는 제거되었습니다. 제품 코드가 `benchmarks_rs/`에 의존하지
않는지 확인하는 CI 검사가 없습니다. 검사가 생길 때까지는 검토할 때 이 경계를 지켜야 합니다.

## 검증

```bash
tctx cargo test -p fdai-leaderboard-kit -p fdai-sregym -p fdai-cybergym
```

알려진 풀이 실수와 이를 막는 규칙은 `benchmarks_rs/leaderboard-kit/DEFECTS_AND_INVARIANTS.md`에 있습니다. 이번
수정에서는 테스트를 실행하지 않았습니다.

## 구현 상태

### 구현 범위

| 영역 | 상태 | 현재 파일 | 참고 |
|------|------|-----------|------|
| 벤치마크 실행기 | implemented | `benchmarks_rs/leaderboard-kit/`; `benchmarks_rs/sregym/`; `benchmarks_rs/cybergym/` | 벤치마크 채팅 채널에 묻고 벤치마크 환경에서 직접 작업합니다. |
| 벤치마크 채팅 채널 | implemented | `console_rs/src/domains/chat_benchmark.rs` | 추론만 하며 실행 권한이 없습니다. |
| 평가 SDK 계약 | not-started | `crates/domain/evaluation-sdk/src/lib.rs` | 빈 껍데기입니다. |
| 평가 호스트, 보관, 기능 제한 | deferred | 없음 | 구현되지 않았습니다. |
| CI의 경계 검사 | not-started | 없음 | Python과 함께 제거되었습니다. |

### 구현 이력

제거된 Python 구현을 포함한 날짜별 이력은
[구현 원장](../../roadmap-implementation/interfaces/benchmark-adapters.md)에 있습니다.

### 남은 작업

- [ ] 비어 있는 평가 SDK를 제거하거나, 계약과 호스트를 구현합니다.
- [ ] 제품 코드가 `benchmarks_rs/`에 의존하지 않는지 확인하는 검사를 추가합니다.
- [ ] 대화 품질 확인은 `eval/golden-dataset/`에 두고 이 설계로 보내지 않습니다.

## 관련 문서

| 알아볼 내용 | 문서 |
|-------------|------|
| 저장소 및 의존성 경계 | [Project Structure](../architecture/project-structure-ko.md) |
| 프로바이더 주입 계약 | [CSP Neutrality](../architecture/csp-neutrality-ko.md) |
| 통제된 실행 경로 | [실행 모델](../decisioning/execution-model-ko.md) |
| Observable evaluation 산출물 | [통제된 Trajectory Datasets](governed-trajectory-datasets-ko.md) |
