---
title: 공유 계약 런타임
translation_of: shared-contract-runtime.md
translation_source_sha: c1e6d796f3c7d8c4b0f3a9f0f5733cd8f4a9231d
translation_revised: 2026-11-30
---

# 공유 계약 런타임

이 참조는 Rust 서비스가 함께 쓰는 계약과 이전 Python 버전이 남긴 계약 파일을 설명합니다.

> **현재 상태(2026-12-27 확인):** 공유 코드는 Rust 패키지 `crates/contracts/fdai-contracts`입니다. 의미 턴 메시지,
> 문맥 선택, 논리 토픽, 버전 표를 담은 Python 패키지 `fdai_service_contracts`는 제거되었습니다. 그 설명은
> [Rust 기준으로 고치기 전 버전](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/reference/shared-contract-runtime-ko.md)에 있습니다.

## Rust 서비스가 함께 쓰는 것

| 계약 | 파일 |
|------|------|
| 다이제스트와 표준 JSON | `crates/contracts/fdai-contracts/src/digest.rs` |
| 운영자가 저장할 수 있는 설정과 비밀로 다룰 값 | `crates/contracts/fdai-contracts/src/runtime_settings.rs` |
| Kubernetes 관찰기 메시지 | `crates/contracts/fdai-contracts/src/aks_outbound_connector.rs` |
| 변경 요청, 변경 기간, 템플릿 | `crates/contracts/fdai-contracts/src/change_management.rs` |
| 보안 컨트롤과 신호 | `crates/contracts/fdai-contracts/src/subscription_security.rs` |
| Azure 리소스의 이름과 신원 | `crates/contracts/fdai-contracts/src/azure_naming.rs`, `crates/contracts/fdai-contracts/src/azure_identity_manifest.rs` |
| Console 메뉴 | `crates/contracts/fdai-contracts/src/console_menu_catalog.rs` |

모든 서비스를 한 작업 공간에서 빌드하므로 계약이 바뀌면 컴파일할 때 확인됩니다. 에이전트 15개는 한 프로세스에서
실행되며, 공유 브로커 토픽이 아니라 PostgreSQL로 이벤트를 주고받습니다
(`services_rs/core-control-plane/src/agent_runtime/store.rs`).

## 실행 위치

`FDAI_EXECUTION_VENUE`는 서비스가 실행되는 곳을 알립니다. `deployed`이면 저장된 설정에 배포 환경의 규칙을 적용하고,
`local`이면 개발 머신용 간편 동작을 허용합니다. 서비스마다 이 변수를 직접 읽습니다. 실행 위치별 기능을 모은 공용
표는 없습니다.

## Python 버전이 남긴 파일

`crates/contracts/fdai-contracts/assets/` 아래의 JSON 스키마는 Python 패키지에서 왔습니다. 이를 읽는 Rust 서비스는
없으며, Rust 서비스가 주고받는 메시지를 보장하지도 않습니다.

**Rust 버전에 구현되지 않은 것:** 의미 턴 요청과 결과, 서버가 발급하는 선택 토큰, 알림 전달 증적, 공유 평가 토픽,
한 릴리스를 바로 앞 릴리스와 비교하는 검사입니다.

## 관련 문서

| 알아볼 내용 | 문서 |
|-------------|------|
| 저장소 소유권 | [코드 맵](../roadmap/architecture/code-map-ko.md) |
| 공유 패키지 원본 | [서비스 계약](../../crates/contracts/fdai-contracts/src/) |
