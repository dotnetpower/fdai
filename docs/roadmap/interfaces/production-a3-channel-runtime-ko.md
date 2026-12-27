---
title: 운영 A3 채널 런타임
translation_of: production-a3-channel-runtime.md
translation_source_sha: f8cf5a2db59baea316342c036c451c8265c172e3
translation_revised: 2026-11-04
---
# 운영 A3 채널 런타임

오퍼레이터가 Slack에서 FDAI와 대화하는 방법과 Teams에 아직 없는 것을 설명합니다. "A3"는 메시징 채널에서 하는 채팅의 설계
이름입니다.

> **현재 상태(2026-12-27 확인):** Slack 채팅은 Operator 서비스 안의 게이트웨이 하나로 작동합니다. 별도의 에지 컨테이너, 영구
> 전달 원장, Teams 채팅은 Python 버전의 일부였으며 Rust 코드에는 없습니다. 그 에지를 위한 Terraform 파일과 설정이 조금 남아
> 있지만 실행할 대상이 없습니다. 이전 설계, 배포 단계, 2026년 8월과 9월의 결과는
> [Rust 기준으로 고치기 전 버전](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/interfaces/production-a3-channel-runtime-ko.md)과
> [구현 원장](../../roadmap-implementation/interfaces/production-a3-channel-runtime.md)에 있습니다.

## 설계 개요

| 단계 | 하는 일 |
|------|---------|
| 1 | Slack이 이벤트, `/fdai` 명령, 버튼 클릭을 Operator 서비스로 보냅니다 |
| 2 | 게이트웨이가 서명을 확인하고 Slack 사용자에 해당하는 FDAI 사용자를 찾습니다 |
| 3 | 질문은 Console과 같은 채팅으로 갑니다 |
| 4 | 답변은 같은 스레드의 답글로 돌아옵니다 |

코드는 [`slack_bidirectional_gateway.rs`](../../../services_rs/operator-service/src/slack_bidirectional_gateway.rs)입니다.

## 유입 및 발행

### Slack

- **들어오는 방법 두 가지:** Slack이 Operator 서비스의 웹 주소를 호출하거나, 게이트웨이가 앱 토큰으로 Slack에 연결합니다(Socket
  Mode). Socket Mode에는 공개 주소가 필요 없습니다.
- **서명:** 요청에는 5분 이내의 올바른 Slack 서명이 필요합니다.
- **사용자:** `FDAI_SLACK_PRINCIPAL_MAP_JSON` 설정이 Slack 사용자와 FDAI 사용자를 연결합니다. 이 설정에 없는 사람은 거절
  메시지를 받습니다.
- **파일:** 게이트웨이는 메시지에 첨부한 파일을 읽지 않습니다.
- **승인:** 승인 버튼을 눌러도 아무것도 기록하지 않습니다. 답변은 Console에서 결정하라고 안내합니다.

### Teams

**구현되지 않았습니다.** Teams에서 온 채팅 메시지에 답하는 기능은 없습니다. FDAI가 Teams로 알림을 보낼 수는 있습니다.
[채널과 알림](channels-and-notifications-ko.md)을 참고해 주십시오.

### 제한

| 제한 | 값 |
|------|----|
| 요청 본문 | 512 KiB |
| 서명한 요청의 유효 시간 | 5분 |
| 기억하는 이벤트 ID | 최근 256개 |
| 동시에 처리하는 스레드 | 256개 |
| 답변 하나의 시간 | 90초 |
| Slack 호출 한 번 | 10초 |

## 장애 뒤의 전달

게이트웨이는 이벤트 ID와 스레드를 메모리에 둡니다. Slack은 같은 이벤트를 두 번 보내는 일이 많으며, 게이트웨이는 두 번째를
무시합니다. 재시작하면 메모리가 비므로, 반복된 이벤트에 두 번 답할 수 있습니다. 재시작 중에 작성하던 답변은 사라지므로 다시
물어야 합니다. 보내지 못한 답변을 저장하는 곳은 없습니다.

게이트웨이는 프로세스 하나에서 실행됩니다. Operator 서비스가 두 개이면 서로의 이벤트를 알지 못합니다.

## 안전

- Slack에서는 읽고 질문할 수 있습니다. 승인하거나, 설정을 바꾸거나, 액션을 시작할 수 없습니다.
- Slack 사용자 이름으로 역할을 정하지 않습니다. 역할은 설정에 연결된 FDAI 사용자에게 속합니다.
- 메시지의 텍스트는 데이터입니다. 채팅의 규칙을 바꿀 수 없습니다.

## 강화 점검

2026년 8월의 검토는 Python 에지를 대상으로 했습니다. Rust 게이트웨이에는 해당하지 않습니다. 더 넓게 쓰기 전에 다음을 Rust
코드로 확인하십시오.

1. 위조된 요청, 오래된 요청, 반복된 요청.
2. 연결 설정이 없는 Slack 사용자와, 스레드가 열린 동안 연결이 제거된 사용자.
3. Slack이 요청이 너무 많다고 답하거나 중단된 경우.
4. 답변 도중의 재시작.
5. Operator 서비스가 두 개인 경우.
6. 로그에 남는 비밀.

## 다음 단계

- Teams 채팅에 대한 결정.
- 답변이 사라지는 것을 받아들일 수 없다면 이벤트와 답변의 저장.
- 아무도 쓰지 않는다면 이전 에지의 Terraform과 설정 제거.

## 관련 문서

| 자세히 알아볼 내용 | 문서 |
|-------------------|------|
| Channel category, trust 및 rich rendering | [채널과 알림](channels-and-notifications-ko.md) |
| 영속 binding 및 전달 복구 | [영속 대화 전달](durable-conversation-delivery-ko.md) |
| Attachment 안전 및 private fetch | [대화 첨부](conversation-attachments-ko.md) |
| Service graduation 및 identity 소유권 | [Service graduation 및 데이터 소유권](../architecture/service-graduation-and-ownership-ko.md) |
