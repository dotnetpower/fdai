---
translation_of: azure-resource-discovery-commands.md
translation_source_sha: 7da0ae3e8fc37c99a1b7953d5e28c5d5eafc46fd
translation_revised: 2026-11-05
---

# Azure 리소스 검색 명령 커버리지

FDAI가 Azure 리소스를 찾는 방법, 읽기마다 적용하는 제한, 그리고 오퍼레이터에게 같은 결과를 내는 Azure 명령을 보여
주는 기능에 필요한 것을 설명합니다.

> **현재 상태(2026-12-27 확인):** 리소스 검색은 작동하며 명령을 쓰지 않습니다. Core가 Azure Resource Graph를 읽어
> 결과를 저장하고, Console은 저장된 인벤토리로 질문에 답합니다. 명령을 보여 주는 기능은 **구현되지 않았습니다.**
> 검색 의도, 조회 계획, 명령 설명을 다루는 Rust 코드가 없고, FDAI는 오퍼레이터에게 Azure CLI나 KQL 명령을 보여 주지
> 않습니다. 이 기능의 Python 버전은 제거되었습니다. 긴 설계 기록과 측정값은
> [Rust 기준으로 고치기 전 버전](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/interfaces/azure-resource-discovery-commands-ko.md)에 있습니다.

## 설계 요약

| 단계 | 현재 |
|------|------|
| 찾기 | [`azure_inventory_observer`](../../../services_rs/core-control-plane/src/azure_inventory_observer)가 읽기 전용 ID로 Azure Resource Graph를 읽습니다 |
| 이름 붙이기 | Azure 유형마다 카탈로그의 중립 유형을 붙이거나 Azure 이름을 그대로 둡니다 |
| 저장 | Core가 리소스와 연결을 PostgreSQL에 저장합니다 |
| 질문 | Console 채팅과 페이지는 Azure가 아니라 PostgreSQL을 읽습니다 |

## 옵서버가 읽는 것

- `ResourceContainers`의 구독과 리소스 그룹.
- `Resources`의 리소스. Azure가 가상 네트워크 안에 넣어 두는 서브넷도 포함합니다.
- `AuthorizationResources`의 역할 할당.
- 진단 설정과 관리 그룹에서 상속된 역할 할당처럼 Azure Resource Manager에서 직접 읽는 일부 설정.

Microsoft Entra의 사용자나 애플리케이션은 리소스로 나열하지 않습니다. Blob이나 비밀 값처럼 서비스 안에 있는 내용도
읽지 않습니다. Resource Graph가 색인하지 않는 Azure 유형도 있을 수 있습니다. 그런 리소스는 FDAI에 나타나지
않으며, FDAI는 빠졌다는 사실을 알지 못합니다.

## 읽기 한 번의 제한

- Resource Graph 한 페이지는 1,000행이고, 조회 하나는 최대 128페이지를 읽습니다.
- 요청 하나는 최대 1,000개 구독을 다룹니다.
- Azure가 결과가 잘렸다고 하면서 이어서 읽을 방법을 주지 않으면 읽기는 실패합니다. FDAI는 일부를 전체로 취급하지
  않습니다.
- 응답에는 크기 제한이 있습니다. 더 큰 응답은 오류입니다.
- "일치하는 항목 없음"은 읽기가 끝까지 완료되었을 때만 맞는 답입니다.

### 정규화 레코드의 메모리 할당 사전 검사

**설계대로 구현되지 않았습니다.** 설계에서는 메모리를 할당하기 전에 저장할 레코드의 크기를 계산하려고 했습니다.
Rust는 HTTP 응답의 크기와 페이지 수를 제한하며, 변환한 레코드에 대한 별도 검사는 없습니다.

### 영구 보존형 프로바이더 읽기 예산 설계 검토 (#2329)

**구현되지 않았습니다.** 설계에서는 모든 프로세스가 데이터베이스에 저장된 Azure 읽기 예산 하나를 함께 쓰게 하여,
재시작하거나 두 번째 프로세스가 생겨도 예산을 넘지 않게 하려고 했습니다.

#### 제한된 수정: 구성된 인증 선택자의 연속성

설계에서는 예약한 읽기를 계획 시점에 설정된 ID에 묶었습니다. 읽기를 예약하는 Rust 코드가 없으므로 이 규칙을 쓰는
곳도 없습니다.

#### 공유 허용과 대기 시간

지금은 프로세스마다 Azure의 요구를 따로 따릅니다. Azure가 429 상태로 답하면 옵서버는 Azure가 요청한 시간만큼
기다렸다가 정해진 횟수까지 다시 시도합니다. 다른 프로세스는 이 대기를 알지 못합니다.

## 온톨로지와 공급자 매핑

FDAI는 리소스마다 두 가지 사실을 저장합니다. 규칙이 쓰는 `compute.vm` 같은 중립 유형과 실제로 본 Azure 유형입니다.
중립 유형의 목록은 [`resource-types.yaml`](../../../rule-catalog/vocabulary/resource-types.yaml)입니다.

목록에 없는 Azure 유형도 사라지지 않습니다. 리소스는 소문자로 된 Azure 유형을 그대로 유형으로 씁니다. 누군가 그
유형을 목록에 추가할 때까지 중립 유형용 규칙은 적용되지 않습니다.

## 명령 기능을 만든다면

다음 규칙은 나중에 구현할 때도 유효합니다.

- **사람이나 모델이 명령을 직접 넣지 않습니다.** 질문은 결과 종류, 범위, 필터가 있는 타입 지정 요청이 됩니다. 검토를
  거친 코드가 이를 KQL, REST 경로, 명령 인수로 바꿉니다.
- **보여 주는 명령은 설명입니다.** FDAI가 그 명령을 실행했다는 증거가 아닙니다. FDAI가 다른 방법으로 읽었다면 그렇게
  밝힙니다.
- **보여 주는 명령에는 비밀이 없습니다.** `<subscription-id>` 같은 자리표시자를 쓰고, 토큰, 테넌트 ID, Azure의 오류
  내용은 보여 주지 않습니다.
- **모든 답변은 한계를 밝힙니다.** 읽은 범위, 건너뛴 범위, 그 이유를 적습니다.
- **변화가 FDAI를 저절로 바꾸지 않습니다.** 새 명령 버전이나 새 Azure 유형은 사람이 검토할 제안이 됩니다.

예를 들어 오퍼레이터가 이름에 `fdai`가 들어간 리소스 그룹을 묻습니다. 지금은 채팅이 저장된 인벤토리를 읽어 목록을
보여 줍니다. 명령 기능이 있다면 같은 목록을 내는 Resource Graph 조회를 함께 보여 줄 수 있습니다.

## 결정

- **질문에는 인벤토리가 답합니다.** 채팅 질문이 Azure 읽기를 시작하지 않습니다.
- **Azure 유형과 중립 유형은 별개입니다.** 유형을 연결하기 전에도 리소스를 찾을 수 있습니다.
- **자유 조회는 없습니다.** 오퍼레이터는 FDAI를 통해 KQL, URL, 명령을 보낼 수 없습니다.

## 관련 문서

| 알아볼 내용 | 문서 |
|-------------|------|
| 구현 상태 및 남은 작업 | [구현 원장](../../roadmap-implementation/interfaces/azure-resource-discovery-commands.md) |
| 읽기 조사 실행과 근거 | [Azure 읽기 Investigations](azure-read-investigations-ko.md) |
| ChatOps 도구와 서술기 경계 | [Operator Console](operator-console-ko.md) |
| 공유 semantic 리소스 의미 | [Operating 온톨로지](../architecture/operating-ontology-ko.md) |
| 읽기 담당과 실행기 신원 분리 | [Security and 신원](../architecture/security-and-identity-ko.md) |
