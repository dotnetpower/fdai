---
title: 기능 번들 수명 주기
translation_of: capability-bundle-lifecycle.md
translation_source_sha: 1dd6441adeebcfb11a9b53a1f4c301b4f16b5099
translation_revised: 2026-11-30
---
# 기능 번들 수명 주기

이 문서는 포크가 FDAI에 기능을 추가하는 방법과 그 기능을 설치하고 켜고 끄고 없애는 방법을 다룹니다.

> **현재 상태(2026-12-27 확인):** 설계 문서입니다. **Rust 버전에는 구현되지 않았습니다.** 번들, 확장, 스킬을
> 설치하는 Rust 코드가 없으며 `trusted_artifact` 테이블을 읽는 것도 없습니다. 제거된 Python 버전은
> [Rust 기준으로 고치기 전 버전](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/architecture/capability-bundle-lifecycle-ko.md)에서 설명합니다.
>
> **권한 경계:** 번들은 설명과 검토한 읽기 함수만 추가합니다. 승인하거나 작업할 권한은 절대 주지 않습니다.

## 지금 있는 것

포크는 소스를 바꾸고 자체 이미지를 빌드합니다. 코드 없이 늘릴 수 있는 데이터는 `rule-catalog/` 아래의 규칙, 작업
유형, 워크플로, 어휘입니다. 새 작업 유형을 Thor가 실행하려면 `crates/core/fdai-agents/src/change.rs`에 코드도
필요합니다. [다운스트림 포크 가이드](../fork-and-sequencing/downstream-fork-guide-ko.md)를 참고하세요.

## 번들 등록 (설계)

번들은 기능의 설명, 연결 대상, 함께 가져오는 읽기 함수를 묶습니다. 이미 있는 읽기 함수, 작업 유형, 워크플로 가운데
하나에 연결합니다. 대상을 알 수 없거나, 같은 이름이 두 번 있거나, 함수를 제공하는 곳이 없으면 FDAI가 시작을
멈춥니다.

## 확장 수명 주기 (설계)

1. **설치:** 다이제스트, 게시자의 서명, FDAI 버전을 확인합니다. 확장은 꺼진 상태로 시작합니다.
2. **켜기:** 새 기능 목록을 먼저 만듭니다. 오류가 있으면 현재 목록이 그대로 남습니다.
3. **끈 다음**에만 **없앱니다**.

FDAI는 코드를 내려받아 실행하지 않습니다. 확장이 설명하는 코드는 포크가 빌드합니다.

### 수명 주기 근거

단계마다 누가 했고 무엇이 바뀌었는지 따로 기록합니다. 여러 번 실행한 기록은 같은 파일, 릴리스, 환경을 가리킬 때만
함께 인정합니다.

## 신뢰하는 산출물 (설계)

데이터베이스에 정확한 파일, 서명, 게시자, 상태를 보관합니다. 확장과 스킬은 서명 영역이 달라 한쪽의 서명을 다른 쪽에
쓸 수 없습니다. 개인 키는 저장하지 않습니다.

## 외부 스킬 원본

역시 구현되지 않은 [스킬 원본 관리](../interfaces/skill-source-management-ko.md)를 참고하세요.

## 관련 문서

| 알아볼 내용 | 읽을 문서 |
|-------------|-----------|
| 구현 상태 및 남은 작업 | [구현 원장](../../roadmap-implementation/architecture/capability-bundle-lifecycle.md) |
| 조립 루트와 주입 가능한 경계 | [프로젝트 구조](project-structure-ko.md#의존성-주입을-통한-커스터마이제이션) |
| 다운스트림 등록 절차 | [다운스트림 포크 가이드](../fork-and-sequencing/downstream-fork-guide-ko.md) |
| 영속 외부 스킬 출처 | [스킬 출처 관리](../interfaces/skill-source-management-ko.md) |
