---
title: 승인된 문서 의도 변환
translation_of: document-declared-intent-projection.md
translation_source_sha: 71505d5c140076b8d77962b4489fd8a417c14a06
translation_revised: 2026-10-24
---
# 승인된 문서 의도 변환

이 설계는 승인된 문서가 선언한 사실, 예를 들어 비즈니스 서비스의 중요도가 온톨로지에 들어가는 방법을 다룹니다.

> **현재 상태(2026-12-27 확인):** 설계 문서입니다. **Rust 버전에는 구현되지 않았습니다.** 선언된 의도를 읽거나,
> 승인을 요청하거나, 저장하는 Rust 코드가 없습니다. 이전 버전의 테이블은 데이터베이스에 남아 있지만 아무도 쓰지
> 않습니다. 이벤트 단계와 테이블을 포함한 제거된 Python 버전은
> [Rust 기준으로 고치기 전 버전](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/rules-and-detection/document-declared-intent-projection-ko.md)에서 설명합니다.
>
> **권한 경계:** 문서가 선언한 것은 측정값도 권한도 아닙니다.

## 설계 한눈에 보기

| 단계 | 에이전트 |
|------|----------|
| 문서가 준비되었음을 알아챔 | Huginn, Muninn |
| 변경을 제안하고 독립적으로 확인 | Norns, Mimir |
| 요청해도 되는지 판단 | Forseti |
| 정확한 차이를 사람에게 보여주고 결정을 기록 | Var |
| 변경 저장 | Muninn |
| 다시 읽어 승인된 차이와 비교 | Heimdall |
| 다르거나 문서가 철회되면 되돌리기 | Vidar |
| 충돌에 대한 결정 | Odin |
| 모든 단계 기록 | Saga |

## 허용되는 원본과 승인

- 첫 버전은 `BusinessService`를 적은 작은 JSON 블록만 받습니다. id, 이름, 중요도, 시작, 끝, 원본을 담습니다. 일반
  글은 선언으로 읽지 않습니다.
- 문서는 최신이어야 하고, 그 사람이 읽을 수 있어야 하며, 이 목적으로 승인되어야 합니다.
- 다른 사람이 정확한 차이를 승인합니다. 문서를 올렸거나 변경을 요청한 사람은 승인할 수 없습니다.
- 문서를 저장해도 된다는 승인은 이 승인을 대신하지 않습니다.

## 원자적 영속화, 재생, 복구

- 문서 버전, 승인, 대상을 한 트랜잭션에서 확인합니다. 하나라도 다르면 쓰지 않습니다.
- 같은 메시지가 두 번 와도 바뀌는 것이 없습니다.
- 되돌리면 이전 값이 새 개정으로 복원됩니다. 다른 사람이 바꾼 값은 그대로 두고 Odin이 결정합니다.
- 되돌려도 철회된 문서에 대한 접근 권한은 돌아오지 않습니다.

## 현재 권한을 확인하는 조회와 남은 연결

선언된 사실은 관찰한 리소스와 따로 보관합니다. 읽을 때마다 그 사람이 문서를 읽을 수 있는지 다시 확인합니다. 완전하지
않거나 너무 큰 목록은 말없이 자르지 않고 거부합니다.

Rust 버전에서는 올린 문서를 글로 검색할 수 있습니다. 문서가 리소스 온톨로지를 바꾸는 일은 없습니다.

## 관련 문서

| 알아볼 내용 | 읽을 문서 |
|-------------|-----------|
| 문서 승인과 구분되는 공유 Core 프로필 및 내구성 있는 안전 바인딩 | [운영자 거버넌스 프로필](../decisioning/operator-governance-profiles-ko.md) |
| 더 넓은 제안 수명 주기 | [문서 온톨로지 증류](document-ontology-distillation-ko.md) |
| 기존 원본 책임 | [문서 수집 에이전트 책임](../interfaces/document-ingestion-agent-ownership-ko.md) |
| 근거와 남은 작업 | [구현 원장](../../roadmap-implementation/rules-and-detection/document-declared-intent-projection.md) |
