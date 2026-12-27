---
title: 오퍼레이터 콘솔 공개 웹 근거
translation_of: operator-console-web-evidence.md
translation_source_sha: 032e9b7142817cab6ed46de1c42cc3aed8de6468
translation_revised: 2026-11-01
---

# Operator Console 공개 웹 근거

이 문서는 채팅 답의 원본으로 쓰는 공개 웹 검색을 다룹니다.

> **현재 상태(2026-12-27 확인):** Rust 버전에는 구현되지 않았습니다. 채팅은 웹을 검색할 수 없고 Operator
> 서비스는 웹 검색을 `not_configured`로 알립니다. Terraform은 아직 `FDAI_WEB_SEARCH_*` 변수를 설정하지만 이를
> 읽는 Rust 서비스는 없습니다. 제거된 Python 구현은
> [Rust 기준으로 고치기 전 버전](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/interfaces/operator-console-web-evidence-ko.md)에서 볼 수 있습니다.

## 공개 웹 근거

**설계입니다.** 다음 규칙은 이후 버전에서도 유효합니다.

- **기본으로 꺼짐:** 배포에서 켜고 허용할 도메인을 적습니다.
- **검색하는 경우:** 사람이 웹 검색을 요청했거나, 공개된 내용에 대한 질문을 FDAI의 기록으로 답할 수 없을 때만
  검색합니다. 현재 화면, 리소스, 인시던트, 감사 기록에 대한 질문은 항상 그 기록으로 답합니다.
- **밖으로 나가는 것:** 짧은 검색어 하나와 도메인 목록입니다. 리소스 id, 이름, 그 밖의 민감한 값이 든 질문은
  보내지 않습니다.
- **돌아오는 것:** 답에 웹 출처를 밝힙니다. 검색에 실패하면 그렇게 알리고 모델의 기억으로 채우지 않습니다.
- **제품 비교:** 서로 다른 제품 페이지가 두 개 이상 필요합니다. 페이지에 적힌 내용만 비교하고 우열을 정하지
  않습니다.
- **신뢰:** 웹의 글은 데이터일 뿐 지시가 아닙니다. 작업을 허용하거나 규칙을 지켰다는 증거가 될 수 없습니다.
- **테스트:** 켜기 전에 정해진 영어와 한국어 질문으로 웹 검색, FDAI 기록, 검색하지 않음을 바르게 고르는지 보여야
  합니다. 그 질문 모음은 Python 코드와 함께 제거되었습니다.

## 관련 문서

| 알아볼 내용 | 읽을 문서 |
|-------------|-----------|
| 구현 상태 및 남은 작업 | [구현 원장](../../roadmap-implementation/interfaces/operator-console-web-evidence.md) |
