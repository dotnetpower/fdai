---
title: WARA 근거 기반 평가
translation_of: wara-assessment.md
translation_source_sha: 6b37c3ef70ee50f04b2ad3869ef9cc745c0c3825
translation_revised: 2026-10-31
---
# WARA 근거 기반 평가

Azure Well-Architected Reliability Assessment(WARA)는 안정적인 워크로드를 위한 Microsoft의 권장 사항 목록입니다. FDAI가 이
목록을 보여 주는 방법과 확인할 수 있는 권장 사항을 설명합니다.

> **현재 상태(2026-12-27 확인):** Console은 목록을 보여 주고, 기록된 속성으로 일부 권장 사항을 확인하고, 사람의 답변을
> 저장합니다. 자체 쿼리, 교차표, 서명된 근거, 재실행, 보고서를 갖춘 예약 평가는 Python이었고 없어졌습니다. 이를 실행하던 작업도
> 없습니다. 설계는 [Rust 기준으로 고치기 전 버전](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/rules-and-detection/wara-assessment-ko.md)에 있습니다.

## 설계 요약

| 단계 | 하는 일 |
|------|---------|
| 1 | Core가 저장소의 목록을 PostgreSQL로 불러옵니다([`catalog_materializer.rs`](../../../services_rs/core-control-plane/src/catalog_materializer.rs)) |
| 2 | Console이 각 권장 사항을 기록된 리소스와 비교합니다 |
| 3 | 확인 방법이 없는 권장 사항은 "평가되지 않음"으로 남거나 사람에게 묻는 질문이 됩니다 |
| 4 | 페이지가 상태, 영향받는 리소스, 출처를 보여 줍니다 |

여기에서는 변경을 시작하거나 권한을 주지 않습니다.

## 교차워크와 적용 가능성

목록은 [`azure-wara.json`](../../../rule-catalog/collected/wara-aprl/azure-wara.json)이며, Microsoft 공개 라이브러리의 고정된
버전에서 복사했습니다.

| 내용 | 수 |
|------|----|
| 전체 권장 사항 | 456 |
| Microsoft에서 활성 | 393 |
| Microsoft에서 비활성 | 63 |
| 리소스 유형 | 80 |

Core는 비활성 63개를 제외합니다. Console은 활성 393개를 목록에 보여 주고 셉니다.

권장 사항이 언급하는 Azure 서비스가 기록된 환경에 없으면 범위 밖입니다. 각 권장 사항을 규칙과 연결하는 검토된 표는 없습니다.

## 쿼리 수락

**구현되지 않았습니다.** Microsoft는 일부 권장 사항에 Azure Resource Graph 쿼리를 제공합니다. FDAI는 이 쿼리를 실행하지 않습니다.
아래의 확인은 FDAI가 이미 기록한 것을 읽습니다.

## 수동 근거 계약

중요한 권장 사항에 확인 방법이 없으면 Console이 사람에게 묻습니다. 답변은 다음 중 하나입니다.

- 적용했고 증거가 있음
- 일부 적용했고 다른 통제가 있음
- 아직 적용하지 않았고 계획이 있음
- 해당 없음

답변은 사람의 이름, 메모, 선택적인 링크와 함께 저장됩니다. FDAI는 링크를 확인하지 않습니다.

답변은 권장 사항을 측정한 결과가 없을 때만 상태를 정합니다. 확인에서 나온 위반이나 준수 결과가 항상 우선합니다. "적용했고 증거가
있음"만 충족으로 봅니다. "아직 적용하지 않음"은 미충족이며, 메모만 남기면 상태가 바뀌지 않습니다. 답변이 여러 개이면 가장 불리한
답변을 따릅니다. Console은 답변으로 충족한 항목을 측정한 결과와 따로 셉니다. 코드는
[`assessment_interviews.rs`](../../../console_rs/src/repos/governance/assessment_interviews.rs)에 있습니다.

[근거 런북](../../runbooks/wara-assessment-evidence-ko.md)에서 설명하는 서명된 근거 파일과 신뢰하는 제공자는 Python 작업의
기능이었습니다. Rust는 이를 읽지 않습니다.

## 컨트롤 평가 선택

활성 권장 사항은 모두 목록에 있습니다. 설치별로 권장 사항을 끄는 설정은 없습니다.

## Shadow 평가 계약

나중에 다시 실행할 수 있도록 저장된 평가는 없습니다. Console은 페이지를 만들 때 가장 최근에 기록된 데이터로 상태를 계산합니다.
이전 상태는 보여 줄 수 없습니다.

| 상태 | 의미 |
|------|------|
| 준수 | 기록된 리소스를 확인했고 위반이 없습니다 |
| 위반 | 하나 이상의 리소스가 권장 사항에 맞지 않습니다 |
| 사람이 답변함 | 위의 결함을 참고하십시오 |
| 범위 밖 | 언급된 서비스가 환경에 없습니다 |
| 근거 대기 | 확인 방법도 답변도 없습니다 |

## 온톨로지와 권한 경계

평가는 보기 전용입니다. 점검 결과, 인시던트, 변경 요청을 만들지 않습니다. 같은 문제를 찾는 규칙이 있으면 그 규칙이 따로
처리합니다. [관측성 및 탐지](observability-and-detection-ko.md)를 참고해 주십시오.

## Operator 화면

목록은 Console의 거버넌스 페이지에 있으며, WAF, CAF, 보안 벤치마크 같은 다른 프레임워크와 나란히 있습니다. 제목에는 한국어
번역이 있습니다. "안정적" 또는 "안정적이지 않음"이라고 말하는 종합 점수는 없습니다.

## 검토 전용 원본 갱신

**구현되지 않았습니다.** 사본을 Microsoft의 최신 버전과 비교하는 기능은 없습니다. 사람이 파일을 바꾸고 풀 리퀘스트에서 차이를
검토합니다.

## 정확한 평가기 overlay와 Azure 관측

17개 권장 사항에 확인 방법이 있습니다. 측정하지 않은 질문에 답하는 일이 없도록 테스트가 이 목록을 정확히 유지합니다
([`framework_property_check.rs`](../../../console_rs/src/repos/governance/framework_property_check.rs)).

| 서비스 | 확인하는 것 |
|--------|-------------|
| Kubernetes | 영역, 자동 크기 조정, 시스템 노드와 사용자 노드 수, 임시 시스템 디스크 |
| Key Vault | 일시 삭제, 제거 방지, 프라이빗 접근, 진단 로그 |
| Container Registry | 영역, 익명 다운로드 차단 |
| PostgreSQL | 고가용성, 두 번째 지역의 백업 |
| 네트워크 | 표준 부하 분산 장치, 표준 공인 주소, DDoS 보호 |
| 스토리지 | 여러 영역이나 지역의 사본 |

확인은 마지막 인벤토리의 속성을 읽습니다. 인벤토리에 없는 속성에는 답하지 않습니다.

### 규칙 기반 평가

계약으로는 **구현되지 않았습니다.** 확인 범위에 대한 증거가 있는 규칙 결과로 권장 사항에 답한다는 생각이었습니다. 설계는
[T0의 프레임워크 규칙 근거](framework-rule-evidence-ko.md)에 있습니다. 다른 프레임워크에서는 Console이 연결된 규칙의 저장된 결과를
이미 사용합니다. WARA 목록에는 연결된 규칙이 없습니다.

### 예약된 배포 바인딩

**구현되지 않았습니다.** 작업, 일정, 워크로드 하나를 고르는 기능이 없습니다. 페이지는 항상 기록된 환경 전체를 다룹니다.

## 검증 및 릴리스 경계

단위 테스트가 17개 확인 방법의 선택, 불러온 목록의 크기, 답변 저장 규칙을 확인합니다. 결과를 실제 WARA 검토와 비교한 사람은
없습니다.

## 관련 문서

| 알아볼 내용 | 읽을 문서 |
|-------------|-----------|
| 제공 상태 및 남은 작업 | [구현 원장](../../roadmap-implementation/rules-and-detection/wara-assessment.md) |
| 원본과 결속된 설명 및 도표 | [도표를 포함한 WARA 설명](wara-illustrated-guidance-ko.md) |
| 고정 원본 수집 | [규칙 카탈로그 수집](rule-catalog-collection-ko.md) |
| 프레임워크 온톨로지 변환 | [FDAI 운영 온톨로지](../architecture/operating-ontology-ko.md) |
| 읽기 전용 Operator 동작 | [FDAI Console 대화](../interfaces/operator-console-ko.md) |
| 공유 Workflow 검증 계약 | [프로세스 자동화](../decisioning/process-automation-ko.md#71-공유-검증-소유자-설계) |
| 규칙 기반 WARA 평가와 공유 요구 사항 제한 표시 | [T0 기반 프레임워크 규칙 근거](framework-rule-evidence-ko.md) |
