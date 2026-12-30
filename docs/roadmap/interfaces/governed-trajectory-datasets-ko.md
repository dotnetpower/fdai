---
title: 관리형 Trajectory 데이터셋
translation_of: governed-trajectory-datasets.md
translation_source_sha: d5346a2e781fd587c13a3990773a17b9a4e10011
translation_revised: 2026-11-30
---

# 관리형 Trajectory 데이터셋

이 문서는 FDAI가 한 일의 기록된 단계를 버전이 있는 데이터셋으로 묶어 오프라인에서 품질을 검토하는
설계입니다. 데이터셋은 실패를 남기고 출처를 밝히며, 숨은 추론, 자격 증명, 제한 없는 내용은 제외합니다.

> **현재 상태(2026-12-27 확인):** Rust 버전에는 구현되지 않았습니다. 데이터베이스 마이그레이션 두 개만
> 남아 있습니다. 데이터셋을 만들거나 내보내거나 확인하거나 지우는 코드가 없고, 목록을 보여주는 경로도
> 없으며, `fdaictl`에는 `trajectory` 명령이 없습니다. 아래 내용은 모두 설계입니다.

> 데이터셋 내보내기는 근거를 다루는 작업입니다. 모델을 학습시키거나 기능을 실제 적용으로 전환하지 않습니다.

제거된 Python 구현은 [Rust 기준으로 고치기 전 버전](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/interfaces/governed-trajectory-datasets-ko.md)에서 볼 수 있습니다.

## 한눈에 보는 설계

내보내기 경로는 원본 프로바이더를 호출하기 전에 principal, 용도, 접근 범위를 승인합니다. 이후
변경할 수 없는 출처 스냅샷을 정본 순서로 조인하고, 모든 변환 결과 기록을 스캔하고,
규칙 기반 JSONL을 스트리밍한 다음 데이터 파일과 매니페스트가 모두 완료된 경우에만 게시합니다.

![한눈에 보는 설계. 주요 단계는 Purpose + access scope, Authorize, Immutable source snapshots, Canonical join + projection, Secret, identifier, injection scan, JSONL + checksums + manifest, Quarantine metadata, Offline validate + replay check, Human review, Norns aggregate intake입니다.](../../diagrams/generated/fdai-roadmap-interfaces-governed-trajectory-datasets-01.ko.svg)

## 안정적인 묶음

스키마 버전 `1.0`은 현재 쓰기 버전입니다. Reader는 `TrajectoryVersionPolicy`에 명시된
버전만 허용하며, readable 버전은 현재 major 버전을 공유합니다. Writer는 항상 현재
버전을 내보내고 offline 검증은 지원되지 않는 매니페스트나 기록을 차단합니다.

각 `TrajectoryEnvelope`에는 다음 정보가 포함됩니다.

| 필드 그룹 | 필수 데이터 |
|-----------|-------------|
| 신원 | 스키마 버전, trajectory id, trace id, 상관관계 id |
| 시간 | Timezone-aware 시작 및 완료 시각 |
| 런타임 | 환경, 근거 프로파일, 모델 기능 id |
| 접근 | Principal-scope SHA-256 다이제스트. 자격 증명이나 토큰은 포함하지 않음 |
| 완료 | `completed`, `failed`, `cancelled`, `timed_out`, `abstained`, `ambiguous` 중 하나 |
| Governance | 용도, 보존, deletion due date, legal-hold 상태와 참조 |
| 민감정보 제거 | 변환 결과에 사용한 redaction-policy 버전 |
| 출처 이력 | 정렬된 변경할 수 없는 출처 기록 id와 SHA-256 다이제스트 |
| Observations | 연속된 zero-based 단계와 catalog-shaped 도구 통계 |

마지막 단계는 항상 `completion_status`와 일치하는 `terminal_outcome` 하나입니다. 실패, 취소,
시간 초과, abstain, 모호한 실행은 일급 기록으로 유지되며 성공 지표를 높이기 위해
내보내기에서 제거하지 않습니다.

## 관찰 가능한 단계

변환 결과는 다음 단계 kind만 허용합니다.

- `normalized_input_reference`
- `routing_decision`
- `assistant_output`
- `tool_request` 및 `tool_receipt`
- `action_request` 및 `action_receipt`
- `verifier_result` 및 `risk_result`
- `approval`
- `terminal_outcome`
- `rollback_state`

각 kind에는 4 KiB에서 16 KiB 사이의 자체 바이트 상한이 있습니다. 출처 프로바이더는 raw 기록
본문이 아니라 범위가 제한된 excerpt 또는 참조를 반환합니다. 재귀 페이로드 검증은 숨겨진
추론, 추론 과정, raw 프롬프트, 자격 증명, 토큰, 권한 확인 헤더, 제한 없는 도구 출력,
raw cloud 페이로드, 첨부를 차단합니다. JSON이 아닌 값과 oversized excerpt는 실패 시 차단 됩니다.

도구 통계는 서버가 소유한 전체 도구 카탈로그에서 생성합니다. 사용량이 0인 도구를 포함해 모든
카탈로그 도구에 lexical order 열 하나를 부여하므로 배치 사이에서 열이 이동하지 않습니다.
카탈로그에 없는 관찰된 도구는 변환 결과를 차단합니다.

## 출처 프로바이더와 권한 확인

감사 기록, 대화, 도구, 승인, 최종 결과에는 각각 읽기 전용 출처가 있으며 다이제스트가 있는 고정된 스냅샷을
반환합니다. 묶는 작업이 또 다른 기준 기록이 되지는 않습니다.

권한 확인이 먼저입니다. 사람, 범위, 목적을 함께 확인하고, 허용되지 않은 조합이면 어떤 출처도 읽지 않습니다.
시간, 분야, 작업 유형, 계층, 결과, 근거 프로필 필터는 서버에서 적용합니다.

## 규칙 기반 내보내기

키를 정렬한 JSON 기록을 한 줄에 하나씩 체크섬과 함께 쓰고, 데이터셋 id, 스키마 버전, 목적, 범위 다이제스트,
건수, 체크섬을 담은 별도 목록 파일을 씁니다. 둘 다 완성된 뒤에만 최종 이름을 붙입니다. 오류, 취소, 빈
데이터셋이면 아무것도 남기지 않습니다.

기록에 비밀, 실제 식별자, 리소스 id, 이메일 주소, 프롬프트 인젝션 표시가 있을 수 있으면 데이터셋을
격리합니다. 격리 기록에는 발견 코드와 기록의 식별자만 남기고 일치한 값은 남기지 않습니다.

## Offline 검증과 재생

`validate_export`는 네트워크나 cloud 자격 증명 없이 실행됩니다. 다음 조건을 차단합니다.

- 누락, 빈, malformed, unsupported-version 내보내기
- 기록, 데이터셋, 매니페스트 체크섬 불일치
- 매니페스트와 다른 기록 및 결과 개수
- 연속되지 않은 단계 순서 또는 여러 개이거나 누락된 최종 결과
- 정본이 아닌 trajectory 순서 또는 중복 trajectory 신원
- 묶음 출처 map에 없는 단계 출처 다이제스트
- 현재 민감정보 제거 및 excerpt 정책과 호환되지 않는 페이로드

`replay_check`는 judge-only입니다. 대응과 순서만 검증하며 도구, 액션, training 작업,
실제 적용 전환, 실행기를 호출하지 않습니다.

## 보존과 legal 보류

`migrations/alembic/0050_20260720_0048_trajectory_dataset.sql`과
`migrations/alembic/0086_20260814_0084_trajectory_deletion_claim.sql`은 데이터셋 정보, 격리 코드, 삭제 상태를
담지만 내보낸 내용은 담지 않습니다. 이 테이블을 쓰는 Rust 코드는 없습니다.

삭제할 때는 먼저 기록을 점유합니다. 법적 보존 중이면 점유할 수 없고, 파일을 지우는 동안 새 보존을 추가할 수
없습니다. 중단된 뒤에는 같은 점유를 이어서 진행합니다. 파일이 실제로 없어진 뒤에만 기록이 `deleted`가
됩니다. 내보낸 파일은 런타임에 속하며 이 저장소에 커밋하지 않습니다.

## 관리 표면

설계에는 Owner용 GET 경로 두 개가 있습니다. `/admin/trajectory-datasets`와
`/admin/trajectory-datasets/{dataset_id}`입니다. 목적과 범위가 필수이고, 허용되지 않은 범위는 없는
데이터셋처럼 보이며, 응답에 저장 경로를 넣지 않습니다. 오프라인 명령은 네트워크 없이 위의 확인을 실행합니다.
지금은 둘 다 없습니다.

## Norns 경계

Norns는 검토된 요약만 받습니다. 검토 영수증, 목록 체크섬, 건수입니다. 기록 자체는 받지 않으며, 요약만으로
후보를 만들지 않습니다.

## 코드와 테스트

| 책임 | 현재 파일 |
|------|-----------|
| 데이터셋 정보와 삭제 상태 | `migrations/alembic/0050_20260720_0048_trajectory_dataset.sql`; `migrations/alembic/0086_20260814_0084_trajectory_deletion_claim.sql` |
| 묶음 형식, 출처, 내보내기, 검증, 경로, 명령, 테스트 | 구현되지 않음 |

## 관련 문서

| 알아볼 내용 | 문서 |
|-------------|------|
| 구현 상태 및 남은 작업 | [구현 원장](../../roadmap-implementation/interfaces/governed-trajectory-datasets.md) |
| 모듈 및 DI 경계 | [프로젝트 구조](../architecture/project-structure-ko.md) |
| 읽기 전용 운영자 표면 | [오퍼레이터 콘솔](operator-console-ko.md) |
| Norns 역할과 권한 | [FDAI 에이전트](../agents/agent-pantheon-ko.md) |
| 감사 및 신원 control | [보안 및 ID](../architecture/security-and-identity-ko.md) |
