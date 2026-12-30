---
title: 거버넌스 적용 실행 백엔드
translation_of: execution-backends.md
translation_source_sha: 4b7d9d047f7236ac54ddc7fe2e40f9b1064182d7
translation_revised: 2026-11-30
---

# 거버넌스 적용 실행 백엔드

이 문서는 승인된 명령이나 작업을 로컬 샌드박스, 가상 머신, Azure Container Apps 작업처럼 격리된 여러 장소
중 한 곳에서 실행하는 설계입니다. 실행 장소는 작업을 실행하기만 하고, 실행해도 되는지는 결정하지
않습니다.

> **현재 상태(2026-12-27 확인):** Rust 버전에는 구현되지 않았습니다. 공통 백엔드 인터페이스, 프로필, 조정
> 구성요소가 없고 데이터베이스 테이블 두 개만 남아 있습니다. 승인된 변경은 다른 방식으로 실행합니다. Thor가
> 격리 실행기(`services_rs/isolated-executor/`)로 보내고, 실행기가 Azure Resource Manager를 직접 호출합니다.

제거된 Python 구현은 [Rust 기준으로 고치기 전 버전](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/interfaces/execution-backends-ko.md)에서 볼 수 있습니다.

## 한눈에 보는 설계

FDAI는 먼저 명령이나 작업을 검증하고, 서버가 소유한 고정 프로필로 한계를 좁힙니다. 백엔드는 좁혀진 요청만
받습니다.

![한눈에 보는 설계. 주요 단계는 Thor dispatch, 기존 sandbox validation, No-widening profile intersection, Durable submission claim, ExecutionBackend, Status, receipt, cleanup입니다.](../../diagrams/generated/fdai-roadmap-interfaces-execution-backends-01.ko.svg)

## 권한 경계

| 관심사 | 담당 | 백엔드가 할 수 있는 일 |
|--------|------|------------------------|
| 작업을 허용할지 여부 | Forseti와 위험 규칙 | 없음 |
| 사람의 승인 | Var | 이미 승인된 것만 실행 |
| 작업 보내기 | Thor | 누가 보냈는지 기록 |
| 잠금과 영향 범위 | 격리 실행기 | 없음 |
| 롤백 | Vidar와 작업의 롤백 계약 | 상태를 알릴 뿐 롤백을 고르지 않음 |
| 감사 | Saga와 감사 저장소 | 참조를 전달 |

백엔드는 기존 실행 경로 뒤에 있는 장소이며 새로운 경로가 아닙니다.

## 프로바이더 중립적인 프로토콜

백엔드는 `plan`, `submit`, `status`, `cancel`, `collect_receipt`, `cleanup`, `capabilities`, `health`를
제공합니다. 모든 요청에는 멱등성 키, 실행 대상의 다이제스트, 중지 조건, 감사 참조, 프로필과 버전, 지역, 범위가
있습니다. 자격 증명을 넣는 필드는 없습니다.

## 서버가 소유한 프로파일

프로필은 고정되어 있고 버전이 있습니다. 허용된 명령이나 작업, 작업 공간과 네트워크 방식, 자격 증명 참조, 시간,
출력, CPU, 메모리, 저장 공간, 동시 실행 한계를 담습니다. 프로필은 자신이 켜졌거나 실제 적용으로 전환되었다고 말하지 않으며
별도 설정으로 선택합니다. 알 수 없는 필드나 id가 있으면 시작을 멈춥니다.

## No-widening intersection

프로필은 검증에서 이미 허용한 범위의 일부여야 합니다. 모든 한계는 같거나 더 낮아야 합니다. 요청, 생성된 작업,
파일로 명령, 자격 증명, 네트워크 경로, 지역, 범위를 추가할 수 없습니다. 시도하면 무엇도 호출하기 전에
실패합니다.

## 영속 수명 주기 원장

`migrations/alembic/0051_20260721_0049_execution_backend.sql`이 `execution_submission`과
`execution_submission_attempt`를 만듭니다. 이 테이블을 읽거나 쓰는 Rust 코드는 없습니다. 의도한 규칙은 다음과
같습니다.

- 반복된 요청은 저장된 결과를 돌려주고 다시 실행하지 않습니다.
- 시작 요청의 답을 잃으면 상태는 `ambiguous`이며 무작정 반복하지 않습니다.
- 시간이 초과되면 취소를 요청합니다. 작업이 먼저 끝났다면 그 결과를 유지합니다.
- 정리는 최종 상태 뒤에만 실행합니다.

격리 실행기는 자신의 변경에 같은 규칙을 적용하며 자체 기록을 사용합니다
(`services_rs/isolated-executor/src/store.rs`).

## 어댑터 동작

아래 어댑터는 모두 Rust에 없습니다.

### Bubblewrap 로컬 읽기

로컬 컴퓨터에서 자격 증명 없이 오프라인, 읽기 전용 명령을 실행합니다.

### 통제된 VM 작업

동의한 가상 머신에서 검토된 작업을 실행합니다. 격리 실행기가 이미 Azure Run Command로 작업을
실행하지만(`services_rs/isolated-executor/src/provider.rs`) 이 인터페이스를 거치지는 않습니다.

### Azure Container Apps 작업

워크로드 신원으로 기존 작업을 시작합니다. 요청으로 이미지, 명령, 환경 변수를 고를 수 없습니다. 어댑터는 시작
전과 후에 이미지 다이제스트를 프로필과 비교합니다. 정확한 실행 id가 없는 시작은 불확실한 것으로 처리하고
반복하지 않습니다.

## 비용 및 실패 자세

모든 한계는 서버가 정하므로 요청으로 비용을 높일 수 없습니다. 불확실한 제출이나 상태는 최종이며 사람이
확인해야 합니다. 연결할 수 없는 백엔드는 정상이 아니라 사용할 수 없는 것으로 봅니다.

## Shadow 탐색 및 실제 적용 전환 잔여

켜지 않은 프로필에도 상태, 기능, 계획은 물어볼 수 있지만 작업을 제출하지는 않습니다. 실제 적용으로 전환하기 전에 Azure
백엔드는 신원, 연결, 이미지 다이제스트, 반복 시작, 시간 초과, 비용에 대한 실제 근거가 필요합니다.

## 코드 지도

| 책임 | 현재 파일 |
|------|-----------|
| 원장 테이블 | `migrations/alembic/0051_20260721_0049_execution_backend.sql` |
| 현재 실행 경로: 진행 관리 | `services_rs/core-control-plane/src/agent_runtime/agents/thor.rs` |
| 현재 실행 경로: 안전장치와 기록 | `services_rs/isolated-executor/src/executor_gateway.rs`; `services_rs/isolated-executor/src/store.rs` |
| 현재 실행 경로: Azure 호출 | `services_rs/isolated-executor/src/provider.rs` |
| 인터페이스, 프로필, 조정 구성요소, 어댑터 | 구현되지 않음 |

## 관련 문서

| 알아볼 내용 | 문서 |
|-------------|------|
| 구현 상태 및 남은 작업 | [구현 원장](../../roadmap-implementation/interfaces/execution-backends.md) |
| 충족 여부, risk, 실행기 경로 | [실행 모델](../decisioning/execution-model-ko.md) |
| 신원 및 롤백 소유권 | [Security 및 신원](../architecture/security-and-identity-ko.md) |
| 로컬 및 deployed 동등성 | [런타임 동등성](../deployment/dev-and-deploy-parity-ko.md) |
| 모듈 및 조립 경계 | [프로젝트 구조](../architecture/project-structure-ko.md) |
