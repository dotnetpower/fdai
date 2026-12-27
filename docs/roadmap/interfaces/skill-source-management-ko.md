---
title: 스킬 소스 관리
translation_of: skill-source-management.md
translation_source_sha: 4e4eff1aa0961071c3046383d7c706c5189635c6
translation_revised: 2026-11-30
---
# 스킬 소스 관리

이 문서는 FDAI가 승인된 GitHub 저장소에서 가져올 스킬의 설계를 남겨 둡니다. 스킬은 모델이 읽을 수 있는 지침
글입니다.

> **현재 상태(2026-12-27 확인):** Rust 버전에는 구현되지 않았습니다. PostgreSQL 테이블만 있습니다. 소스를
> 등록하거나, 스킬을 가져와 검사하거나, 프롬프트에 넣는 Rust 코드는 없습니다. 제거된 Python 구현은
> [Rust 기준으로 고치기 전 버전](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/interfaces/skill-source-management-ko.md)에서 볼 수 있습니다.

> 범위: 소스는 FDAI가 경로 하나를 가져오도록 허용할 뿐입니다. 도구, 역할, ID, 실행 권한은 주지 않습니다.

## 설계 요약

활성화된 소스는 저장소 경로 하나를 가리킵니다. FDAI는 정확한 커밋을 찾아 선언된 파일을 가져오고 격리해
둡니다. 검사와 서명 확인을 통과한 파일은 비활성 후보가 됩니다. Approver가 후보를 비활성 상태로 설치할 수
있습니다. Owner가 소스를 철회하면 거기서 온 것도 함께 비활성화됩니다. 출처 기록은 삭제하지 않습니다.

![설계 요약. 주요 단계는 승인된 source, ETag로 commit resolve, Exact file quarantine, Deterministic scan, Publisher verification, Disabled candidate, Approver command, Trusted artifact disabled, Owner revocation, Source와 artifact disable, Quarantine과 provenance 유지입니다.](../../diagrams/generated/fdai-roadmap-interfaces-skill-source-management-01.ko.svg)

## 출처 계약

**설계입니다.** 소스는 등록한 뒤 바꿀 수 없습니다. 값이 달라지면 새 소스가 필요합니다.

| 필드 | 의미 |
|------|------|
| `source_id` | 바뀌지 않는 소문자 이름 |
| `kind` | `github_repository` |
| `location` | `owner/repository`. 자격 증명이 든 주소는 쓰지 않습니다. |
| `allowed_path` | `SKILL.md`와 서명이 있는 폴더 |
| `authentication_audience_ref` | 비밀의 이름. 비밀 자체는 저장하거나 로그에 남기지 않습니다. |
| `refresh_policy` | `manual` 또는 `scheduled` |

## 격리 구역과 후보

**설계입니다.** `SKILL.md`, 그 서명, 선언된 참조만 가져옵니다. 리디렉션, 심볼릭 링크, 잘못된 경로, 일부만 받은
파일, 너무 큰 파일, 인증 실패는 후보를 만들지 않습니다. 격리 구역에는 정확한 내용과 다이제스트, 커밋, 서명,
검사 결과를 둡니다. 후보는 항상 비활성 상태입니다.

## PostgreSQL 소유권

`migrations/alembic/0047_20260720_0045_skill_source_quarantine.sql`이 테이블 다섯 개를 만듭니다. 이 테이블을
읽거나 쓰는 Rust 코드는 없습니다.

| 테이블 | 계획한 내용 |
|--------|-------------|
| `skill_source` | 등록한 소스 |
| `skill_quarantine` | 가져온 내용과 검사 결과 |
| `skill_update_candidate` | 비활성 후보 |
| `skill_revocation` | 추가만 하는 철회 기록 |
| `skill_source_refresh_state` | 마지막 커밋, 다음 새로 고침, 오류 |

## Refresh 예약

**설계입니다.** 기한이 된 새로 고침은 복제본 하나가 맡으므로 같은 소스를 둘이 동시에 가져오지 않습니다. 바뀌지
않은 소스는 다시 내려받지 않습니다. GitHub가 요청 속도를 제한하면 GitHub가 알려 준 시각까지, 또는 5분부터
최대 6시간까지 기다립니다.

## HTTP 표면

스킬 소스를 위한 경로는 없습니다. Console의 에이전트 스킬 화면은 `GET /api/v1/agents/skills`를 읽습니다. 이
화면은 저장소의 스킬이 아니라 FDAI의 워크플로와 작업 유형을 보여줍니다
(`console_rs/src/repos/agents/part2_actor_summary.rs`).

**설계입니다.** Reader는 소스 목록과 내용을 볼 수 있습니다. 후보 승인은 Approver가, 소스 철회는 Owner가 합니다.
Operator 서비스에는 Azure를 바꿀 수 있는 ID가 없습니다.

## 승인과 철회

**설계입니다.** 설치하기 전에 소스가 활성 상태인지, 후보가 격리된 내용과 여전히 같은지, 다이제스트가 철회되지
않았는지, 서명이 유효한지 다시 확인합니다. 설치한 스킬은 비활성 상태로 남습니다. 철회는 소스와 거기서 온 모든
것을 한 트랜잭션에서 비활성화하고 근거는 남깁니다.

## 검증

아직 테스트할 것이 없습니다. 첫 버전을 켜기 전에, 실패한 검사, 잘못된 서명, 철회된 소스가 프롬프트에 글을 넣지
못한다는 것을 테스트로 보여야 합니다.

## 관련 문서

| 알아볼 내용 | 읽을 문서 |
|-------------|-----------|
| 구현 상태 및 남은 작업 | [구현 원장](../../roadmap-implementation/interfaces/skill-source-management.md) |
| 런타임 skill 프롬프트 충족 여부 | [../decisioning/prompt-composition-ko.md](../decisioning/prompt-composition-ko.md) |
| Console 신원 경계 | [operator-console-ko.md](operator-console-ko.md) |
| 영속 trusted 산출물 | [../architecture/project-structure-ko.md](../architecture/project-structure-ko.md) |
| 출처, 테스트, 소유자 map | [../architecture/code-map-ko.md](../architecture/code-map-ko.md) |
