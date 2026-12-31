---
title: 채널과 알림(Channels and Notifications)
translation_of: channels-and-notifications.md
translation_source_sha: 508f5b4103a9b7a71588c0c67b02c8ff03687beb
translation_revised: 2026-12-31
---

# 채널과 알림(Channels and Notifications)

이 문서는 FDAI가 화면 밖에서 사람에게 연락하는 방법을 설명합니다. 어떤 채널이 있고, 각 채널이 무엇을 전달할 수
있으며, 어떤 규칙을 지켜야 하는지 다룹니다.

> **현재 상태(2026-12-30 확인):** Core는 Slack, Microsoft Teams, Telegram, 일반 웹훅, 이메일로 알림을 보냅니다. Slack과
> Telegram에서 FDAI와 채팅할 수 있습니다. 승인은 Console에서만 합니다. Teams 봇, 메신저에서 하는 승인, 호출 서비스,
> SMS, Direct Line 채널, 보낸 사람 등록, 구성 파일로 정하는 라우팅은 구현되지 않았습니다. 제거된 Python 설계는
> [Rust 기준으로 고치기 전 버전](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/interfaces/channels-and-notifications-ko.md)에 있습니다.

> 이 문서의 채널 id, 그룹 이름, 주소는 모두 예시입니다. 실제 값은 배포 구성에서 정합니다
> ([generic-scope.instructions.md](../../../.github/instructions/generic-scope.instructions.md)).

관련 문서: [여러 채널 전달](multi-channel-notification-delivery-ko.md),
[Console 웹 알림](console-web-notifications-ko.md), [Console 대화](operator-console-ko.md)

## 1. 설계 원칙

1. **목적이 먼저입니다.** 메시지는 네 가지 카테고리 중 하나에 속하며, 카테고리가 보낼 수 있는 채널을 정합니다.
2. **신뢰.** 누구인지 증명할 수 없는 채널은 정보만 전달하고 결정은 전달하지 않습니다.
3. **안전한 쪽.** 동작하는 채널이 없어도 아무것도 저절로 실행되지 않습니다. 알림은 Console에 계속 보입니다.
4. **보내는 쪽이 민감한 값을 가립니다.** 비밀, 암호, 개인 정보, 고객 원문은 메시지에 담지 않습니다.

## 2. 아키텍처 상 채널의 위치

![2. 아키텍처 상 채널의 위치. 주요 단계는 risk-gate, channel-router, observability, digest-writer, 채널 인터페이스, teams 어댑터, slack 어댑터, email 어댑터, webhook 어댑터, pager 어댑터, fdai-api입니다.](../../diagrams/generated/fdai-channels-and-notifications-01.ko.svg)

그림은 설계를 보여줍니다. Rust 코드에는 다음 발신 코드가 있습니다.

| 발신 코드 | 파일 | 보내는 것 |
|-----------|------|-----------|
| 운영 알림 | `services_rs/core-control-plane/src/operational_alert_dispatcher.rs` | 관찰 프로그램의 알림을 Slack, Teams, Telegram, 웹훅, 이메일로 보냅니다. |
| 긴급 알림 | `services_rs/core-control-plane/src/realtime_admin_alert_bridge.rs` | 보안 알림을 구성된 주소로, Slack은 Operator 서비스를 거쳐 보냅니다. |
| Slack | `services_rs/operator-service/src/slack_bidirectional_gateway.rs` | Slack 봇으로 채팅 답과 알림을 보냅니다. |
| Telegram 질문 | `services_rs/operator-service/src/telegram_gateway.rs` | Telegram 봇에 온 메시지를 읽고, 연결한 개인 채팅에 답합니다. |
| 보고서 | `console_rs/` | 예약된 보고서 이메일을 보냅니다. |

메시지를 보냈다고 무언가를 바꿀 권한이 생기지 않습니다.

## 3. 카테고리 (A1-A4)

메시지의 종류를 나타내는 이름이며, 헌장의 자율성 단계와는 다릅니다.

| 카테고리 | 방향 | 예 | Rust 상태 |
|----------|------|----|-----------|
| **A1 - 사람의 승인** | 양방향 | 위험한 작업 승인 | Console만 |
| **A2 - 운영 알림** | 발신 | 장애, 위험한 변경, 백업 실패 | 구현됨 |
| **A3 - 채팅** | 양방향 | 리소스에 대한 질문 | Slack만, [Console 대화](operator-console-ko.md) 참고 |
| **A4 - 모아 보내기** | 발신 | 열린 알림을 모은 이메일, 예약된 보고서 | 이메일만 |

**카테고리 경계 (필수)**

- A2와 A4 메시지에는 승인 버튼도, 변경을 실행하는 링크도 없습니다. 링크는 Console 화면을 엽니다.
- 승인에는 확인된 사람과 정확한 요청 하나가 필요합니다. 메일의 링크로는 승인할 수 없습니다.
- 무언가를 바꾸는 채팅 요청은 바로 실행되지 않고 Console의 양식이 됩니다.

### 3.1 A3 명령 롤 게이팅

**구현되지 않았습니다.** 명령마다 역할을 정한 `/aw` 명령은 없습니다. Slack에는 질문하는 `/fdai` 명령 하나만
있습니다.

## 4. 신뢰 레벨(매트릭스)

| 채널 | 사람이나 보낸 쪽을 증명하는 방법 | 전달할 수 있는 것 | Rust 상태 |
|------|----------------------------------|-------------------|-----------|
| **Console** | Microsoft Entra 로그인과 역할 | A1, A2, A3 | 구현됨 |
| **Slack** | Slack 서명, Slack 사용자와 FDAI 사람을 잇는 구성 | A2, A3. A1은 설계만 있음 | A2와 A3 구현됨 |
| **Teams** | 같은 테넌트 로그인 | A2, A4. A1과 A3은 설계만 있음 | A2 구현됨 |
| **Telegram** | 설정 화면에서 여는 일회용 코드 링크 | A2, A3. A1은 절대 안 됨 | 구현됨 |
| **이메일** | 없음 | A2, A4. A1은 절대 안 됨 | 구현됨 |
| **일반 웹훅** | 없음 | A2 | 구현됨, 서명 없음 |
| **호출 서비스, SMS, Direct Line** | - | A2 | 구현되지 않음 |

승인을 보내는 채널이 실패해도 신뢰가 낮은 채널로 옮기지 않습니다.

### 4.1 발신자 pairing trust 초기화

**구현되지 않았습니다.** 코드로 새 사용자를 등록해 저장하는 것과 두 채널의 계정을 잇는 것은 Rust 코드에 없습니다.
배포에서 `FDAI_SLACK_PRINCIPAL_MAP_JSON`에 허용할 Slack 사용자를 적습니다. 모르는 사용자는 거부합니다.

### 4.2 Rich 스레드 및 전달 행동

Slack 답은 질문의 스레드를 쓰며, 답이 진행 메시지 하나를 대신합니다. Teams 알림은 Adaptive Card입니다.

공유 클라우드 어댑터의 `alert_mail/chat.rs`가 알림을 쉬운 말로 바꿉니다. 무슨 일인지, 도움이 되는 사실 몇
가지, 할 일, 추적 정보의 순서입니다. Telegram, Slack, Teams는 같은 내용을 각자의 모양으로 그립니다.

| 채널 | 알림 | 질문에 대한 답 |
|------|------|----------------|
| **Telegram** | 표가 있는 Rich 메시지 또는 기본 서식 | 제목, 목록, 표와 버튼 최대 두 개 |
| **Slack** | 항목과 버튼이 있는 블록 | 글, 첫 번째 표는 표 블록 |
| **Teams** | 사실, 버튼, 접는 추적 정보가 있는 Adaptive Card | 없음 |

- **채널이 모양을 거부하면** 같은 메시지를 더 단순한 모양으로 다시 보내며, 마지막은 서식 없는 글입니다.
- **Telegram 서식** (`FDAI_TELEGRAM_FORMAT`): `auto`는 일대일 채팅에 Rich 메시지를, 그룹에 기본 서식을
  보냅니다. 오래된 앱은 Rich 메시지를 보여 주지 못하는데 Telegram은 오류를 알리지 않기 때문입니다.
- **콘솔이 열리는 곳** (`FDAI_ALERT_CONSOLE_REACH`): `auto`는 설치의 네트워크 방식과 주소를 봅니다. 콘솔이
  사내망에서만 열리면 메시지에 자세한 내용을 함께 담습니다. 연결한 Telegram 일대일 채팅에서는 버튼을 누르면
  답장으로 보냅니다. 다른 사람이 열 수 있는 주소가 없으면 링크를 넣지 않고, 추적 정보에
  주소를 등록하는 곳을 적습니다.
- **구독**: 설치가 구독을 둘 이상 관찰하면 메시지에 구독 이름을 표시합니다.
- **한 메시지에 담은 여러 알림**: 같은 Azure 점검에서 함께 시작된 알림은 표 하나가 됩니다. 표에는 리소스와 그
  점검에서 중요한 값(예: 열린 포트)이 있습니다. 처음 다섯 건은 늘 보이고 나머지는 펼쳐서 봅니다. 리소스 그룹이
  모두 같으면 표 위에 한 번만, 다르면 각 이름 아래에 적습니다. Telegram 기본
  서식과 Slack은 목록으로 보여 줍니다. 들어가지 않는 항목은 건수로 알립니다.

### 4.3 영속 회신 전달 및 어댑터 컨트롤

- 운영 알림을 보낼 때마다 `accepted` 또는 `failed` 상태의 전달 기록이 남습니다. `accepted`는 서비스가 메시지를
  받았다는 뜻이지 사람이 읽었다는 뜻이 아닙니다.
- 밖으로 나가지 못한 보안 알림이나 즉시 보내는 이메일은 보관했다가 다시 시도합니다. 그 밖의 실패는 반복하지
  않습니다.
- 채팅의 영속 회신은 [영속 대화 전달](durable-conversation-delivery-ko.md)에서 다룹니다.

### 4.4 브라우저 system 알림

[Console 웹 알림](console-web-notifications-ko.md)이 담당합니다.

## 5. 채널 인터페이스 (계약)

채널이 함께 쓰는 인터페이스는 없습니다. 운영 알림 코드는 대상 목록을 만들어 각각 보내며 다음 규칙을 지킵니다.

- `https` 주소만 받고, 내부 네트워크 주소는 거부합니다.
- 같은 알림은 심각도가 오르지 않는 한 5분 안에 다시 보내지 않습니다.
- 1분에 같은 종류는 3건, 전체는 6건까지만 보냅니다. 심각도가 치명적인 알림은 같은 크기의 한도를 따로 쓰므로 덜
  급한 알림 때문에 기다리지 않습니다.
- 기다리는 메시지가 여럿이면 가장 급한 것부터 보냅니다.
- 계속 실패하는 채널은 몇 분 동안 멈춥니다.
- Slack, Teams, Telegram, 웹훅은 심각도가 높음 또는 치명적인 알림만 받습니다. 이메일은 이메일 설정이 정합니다.

### 5.1 오디언스 파생 (channel-as-audience)

채널이 곧 받는 사람들입니다. FDAI는 채널별 사람 목록을 두지 않습니다. 구성원은 Teams 팀이나 메일 그룹처럼 채널이
있는 곳에서 관리합니다.

**구현되지 않은 것.** 항목 담당자를 언급하는 것과 어떤 역할을 가진 모든 사람에게 직접 보내는 것입니다.

### 5.2 능동적 이해관계자 브리핑 (A4 종합)

별도 브리핑은 **구현되지 않았습니다.** Console에는 보고서 다섯 가지가 있고 일정에 맞춰 보낼 수 있습니다.
[보고](reporting-subsystem-ko.md)를 참고하세요.

## 6. 라우팅 정책 (config-driven)

**설계입니다.** [`config/notifications-matrix.yaml`](../../../config/notifications-matrix.yaml)은 메시지 종류마다
신뢰 수준, 채널, 모두 실패했을 때 할 일을 적습니다. 이 파일을 읽는 Rust 서비스는 없습니다. 구독 점검 코드에는 경로
이름이 직접 적혀 있습니다(`services_rs/core-control-plane/src/subscription_shield_gateway/models_and_ledger.rs`).
이 코드는 아무것도 보내지 않으면서 해당 채널에 전달했다고 기록하므로, 그 기록은 전달의 증거가 아닙니다.

Rust에서는 주소를 구성하면 채널이 켜집니다.

| 설정 | 채널 |
|------|------|
| `FDAI_SLACK_OPS_WEBHOOK_URL`, `FDAI_SLACK_WEBHOOK_URL` | Slack |
| `FDAI_TEAMS_OPS_ENDPOINT`, `FDAI_TEAMS_WEBHOOK_URL` | Teams |
| `FDAI_TELEGRAM_BOT_TOKEN`과 `FDAI_TELEGRAM_CHAT_ID`(둘 다 필요) | Telegram |
| `FDAI_ALERT_WEBHOOK_URL` | 일반 웹훅 |
| [7.2](#72-보고서와-알림-이메일은-microsoft-365로-발송합니다) 참고 | 이메일 |

Owner는 Console의 설정 > 연동에서 Slack, Teams, Telegram 연결을 정할 수 있습니다. 구성된 채널이 모두 알림을 받으며, 우선
채널이나 대체 채널은 없습니다.

**연결 방식 고르기.** Console은 단방향과 양방향으로 할 수 있는 일을 먼저 보여 주고, 그다음에 단계를 안내합니다.

| 채널 | 단방향(알림만) | 양방향(질문도 가능) |
|------|----------------|---------------------|
| **Teams** | 채널의 Workflows 주소 | Teams 앱으로 여는 Console 채팅([7.1.1](#711-teams-안에서-여는-console-채팅)). 채널 안에서는 FDAI에 질문할 수 없습니다. |
| **Slack** | 수신 웹훅 | Socket Mode로 밖으로만 연결하는 봇 |
| **Telegram** | 그룹에 넣은 봇 | 한 사람의 개인 채팅에 연결한 봇 |

- **네트워크.** 고른 방식에 필요한 주소만 방향별로 보여 주며, 네트워크 담당자에게 보낼 내용을 복사할 수 있습니다. 정확한
  주소는 Console이 직접 점검합니다. `*.api.powerplatform.com` 같은 패턴은 입력한 주소의 서버가 그 패턴에 속할 때만
  그 서버를 점검합니다.
- **테스트.** Teams 주소를 저장하면 테스트 카드를 보냅니다. Teams는 워크플로를 실행하기 전에 응답하므로 Console은 카드가
  보이는지 묻습니다. 실패한 테스트는 막힌 서버, 잘못된 주소, 꺼진 워크플로 같은 원인과 함께 기록합니다.
- **나중에 생긴 실패.** 구성한 채널의 알림이 실패하면 그 채널의 설정에 원인과 할 일을 표시합니다.

**승인 요청.** 실제 변경이 사람의 승인을 기다리기 시작하면, 설정된 알림 채널로 요청 링크가 든 메시지를 한 번
보냅니다. 남은 시간이 4분의 1이 되도록 아무도 결정하지 않으면 한 번 더 보냅니다. 섀도 모드의 연습 질문은 보내지
않으며, 답이 없으면 여전히 아무것도 바꾸지 않습니다. 코드는
[`approval_notices.rs`](../../../services_rs/core-control-plane/src/operational_alert_dispatcher/approval_notices.rs)에
있습니다.

**답이 없는 심각 알림.** 심각 알림에 한 시간 동안 아무도 답하지 않으면 채널로 다시 알립니다. 기다리는 알림을 모두
메시지 하나에 담고, 다시 알리는 간격은 적어도 6시간입니다. 같은 알림은 한 시간 뒤와 그로부터 8시간 뒤, 두 번까지만
다시 알립니다. 확인 표시, 처리 결정, 알림 끄기, 알림의 종료를 답으로 봅니다. 이 기능이 들어온 업데이트 전의
알림은 다시 알리지 않습니다. 코드는
[`unanswered_alerts.rs`](../../../services_rs/core-control-plane/src/operational_alert_dispatcher/unanswered_alerts.rs)에
있습니다.

**당번.** 승인자나 소유자가 Console의 알림 품질 > 당번에서 지금 누가 알림을 맡는지 정할 수 있습니다. 사람의 순서, 하루
또는 일주일마다의 교대, 일정 기간 대신 맡는 사람을 정합니다. 그러면 위의 다시 알림이 모든 채널에서 지금 당번의
이름을 말하고, 알림 메일을 꺼 두었더라도 당번에게 메일로도 갑니다. 메일이 연결되어 있지 않으면 채널에서 이름만
말합니다. 당번표가 없으면 아무것도 달라지지 않습니다. 교대는 정확히 1일 또는 7일마다 하므로 서머타임이 있는
시간대에서는 교대 시각이 한 시간 움직입니다. 당번표는 권한을 주지 않습니다. 규칙은
[`on_call.rs`](../../../crates/core/fdai-domain-core/src/on_call.rs)에 있습니다.

**구현되지 않은 것.** 승인 부하 계획, 방해 금지 시간, 묶어 보내기, 경로마다 채널이 있는지 시작할 때 확인하는
기능입니다.

## 7. 채널 특이 노트

> **현재 Rust 런타임(2026-12-27):** 사람은 FDAI Console에서만 승인합니다. Slack과 Teams는 결정을 기록하지
> 않습니다. Slack의 승인 버튼을 서명된 클릭으로 누르면 "콘솔에서 결정하세요"라는 답을 받습니다.

| 채널 | 참고 |
|------|------|
| **Teams** | Teams Workflows 주소로 보내기만 합니다. |
| **Telegram** | `api.telegram.org`의 Bot API를 씁니다. Operator가 새 메시지를 가져오므로 밖에서 들어오는 주소가 필요 없습니다. 연결한 개인 채팅에만 답하고, 답은 데이터를 읽기만 합니다. 그룹은 누구나 들어올 수 있어 알림만 보냅니다. Telegram은 봇마다 읽는 프로그램을 하나만 허용하므로, Operator 복제본이 둘이면 하나가 읽는 동안 다른 하나는 기다립니다. 봇 토큰이 요청 주소에 들어가므로 이 주소는 로그, 기록, 메시지에 남기지 않습니다. 개발용 컴퓨터에 저장한 토큰은 질문에 답하고 테스트 메시지를 보내지만 알림은 보내지 않습니다. |
| **Slack** | 웹훅이나 봇으로 알림을 보냅니다. 구성에 있는 사용자는 버튼으로 알림을 확인하거나 미룰 수 있습니다. |
| **이메일** | Microsoft 365나 HTTPS 중계 주소로 보내기만 합니다([7.2](#72-보고서와-알림-이메일은-microsoft-365로-발송합니다)). 승인 링크는 넣지 않습니다. |
| **일반 웹훅** | 알림과 심각도, Console 링크가 든 JSON입니다. 서명이 없으므로 받는 쪽은 누가 보냈는지 확인할 수 없습니다. |

### 7.1 Teams 준비 상태는 카테고리별로 보고합니다

> **현재 Rust 런타임:** Teams는 단방향입니다. Rust Console은 알림용 Workflows 웹훅을 연결하고 Core가 그 주소로
> 보냅니다. Operator 서비스에는 Teams 봇이 없어 채널에서 FDAI에 말을 걸 수 없습니다. Console은 Azure Bot을 만들지
> 않으며, Teams의 승인을 준비된 상태로 보고하지 않습니다. Console의 채팅은 Teams 안에서 열 수
> 있습니다([7.1.1](#711-teams-안에서-여는-console-채팅)).

**설계입니다.** Teams의 승인과 채팅은 준비 상태를 따로 보여야 합니다. 절반만 구성된 승인 경로는 약한 경로가 아니라
사용할 수 없는 경로로 봅니다.

#### 7.1.1 Teams 안에서 여는 Console 채팅

개인용 탭이 Console의 채팅 화면을 Teams 안에 그대로 보여 주므로 표와 차트가 똑같이 보입니다. 스위치
`FDAI_CONSOLE_TEAMS_TAB`은 기본으로 꺼져 있습니다. 소유자(Owner)가 **설정 > 외부 연동 > Teams**에서 켭니다.

- **프레임.** 스위치가 켜져 있는 동안 `/teams`와 `/chat`만 `frame-ancestors`에 `teams.microsoft.com`,
  `*.teams.microsoft.com`, `*.cloud.microsoft`를 적습니다. 다른 화면과 다른 사이트는 계속 막혀 있습니다.
- **로그인.** `/teams`는 로그인 전에 열리며 데이터를 담지 않습니다. Microsoft 로그인 화면은 프레임 안에서 열리지 않으므로
  Console의 평소 로그인을 새 창으로 엽니다. 새 앱 등록이나 권한, 동의는 필요 없습니다. 역할은 브라우저와 똑같이 확인합니다.
- **링크.** 다른 Console 화면으로 가는 링크는 새 창으로 엽니다. 승인은 계속 Console에서 합니다.
- **앱 파일.** Console이 자기 주소를 넣은 앱 패키지를 만듭니다. 앱 ID는 주소로만 정해지므로 나중에 다시 올리면 같은 앱이
  업데이트됩니다.

**관리자가 할 단계입니다.**

1. 스위치를 켜고 앱 파일을 받습니다. Console에는 신뢰할 수 있는 인증서를 쓰는 `https` 주소가 필요합니다.
2. Teams 관리 센터의 **Teams 앱 > 앱 관리**에서 **새 앱 업로드**를 누르고 파일을 고릅니다.
3. 모두의 메뉴에 FDAI를 두려면 **설정 정책**의 고정된 앱에 추가합니다.

**사설 주소를 쓰는 Console입니다.** 사용자는 사내망이나 VPN에 연결해야 합니다. 브라우저로 여는 Teams는 공개 페이지이고,
Edge와 Chrome은 공개 페이지가 프레임 안에서 사설 주소를 여는 것을 막습니다. Edge 146 이상에서는 관리자가
`LocalNetworkAccessPermissionsPolicyDefaultEnabled`를 켜고 `LocalNetworkAccessAllowedForUrls`에
`https://teams.microsoft.com`과 `https://teams.cloud.microsoft`를
넣습니다([Microsoft Edge 안내](https://learn.microsoft.com/deployedge/ms-edge-local-network-access)). 정책이 없으면 탭 위의
**브라우저에서 열기**로 채팅을 새 창에서 엽니다. Teams 데스크톱 앱에는 이 정책이 필요하지 않을 것으로 봅니다. 공개 주소와 사설
주소 모두 실제 Teams 테넌트에서는 아직 시험하지 않았습니다.

이 기능보다 먼저 설치한 Console은 다음 업데이트 때 `/teams` 경로가 열립니다.

### 7.2 보고서와 알림 이메일은 Microsoft 365로 발송합니다

Azure Communication Services(ACS) 이메일은 2028-09-30에 종료되며 2026-10-23부터 신규 사용이
제한되었습니다. 따라서 Console의 예약된 보고서 이메일과 Core의 운영 알림 이메일은 하나의 Microsoft 365
사서함으로 발송합니다. Owner가 Settings > Integrations에서 두 방법 중 하나를 고릅니다.

| 방법 | 설정 | 의존하는 것 |
|------|------|-------------|
| 발신 계정으로 로그인 | 메일 카드에서 한 번 로그인. Azure Logic App으로 발송 | 그 계정의 로그인 |
| Microsoft Graph 앱(고급) | 관리자 승인과 Exchange 명령 | 앱과 사서함 권한 |

한 번에 한 방법만 사용합니다. 확인한 발신 계정이 Microsoft Graph보다 우선하며, Graph 연결을 저장하면
발신 계정 사용이 끝납니다. 사용 중인 방법이 실패하면 메일 발송도 실패하며, FDAI가 다른 방법으로 대신
보내지 않습니다.

- **보고서 순서**: 사용 중인 방법, 기존 ACS 리소스, SMTP 순입니다. 설정이 있지만 올바르지 않으면
  다른 전송 경로로 넘기지 않고 발송을 실패로 처리합니다.
- **ACS**: Console은 기존 ACS 이메일 리소스를 연결할 수 있지만 더 이상 새로 만들지 않습니다.
- **Graph 설정**: Settings > Integrations는 발신 주소, Microsoft 365 테넌트 ID, 애플리케이션 ID를
  `state_kv`에 저장합니다. Owner만 저장하거나 삭제할 수 있습니다. 저장된 값이 없으면
  `FDAI_GRAPH_MAIL_SENDER`, `FDAI_GRAPH_MAIL_TENANT_ID`, `FDAI_GRAPH_MAIL_CLIENT_ID`를 사용합니다.
- **같은 테넌트의 Graph**: 테넌트 ID와 애플리케이션 ID를 비워 둡니다. Console의 관리 ID가 Graph를 직접
  호출합니다.
- **다른 테넌트의 Graph**: 관리 ID는 다른 테넌트의 토큰을 받을 수 없습니다. Console의 사용자 할당 관리 ID가
  다중 테넌트 앱으로 로그인합니다. 이 앱은 페더레이션 ID 자격 증명과 함께 Azure 테넌트에 등록하고
  Microsoft 365 테넌트에 추가합니다. 클라이언트 시크릿이나 인증서는 없습니다. 아래
  [설정 단계](#다른-테넌트의-microsoft-graph-설정)를 따르세요.
- **Graph 권한**: Exchange 역할 기반 액세스 제어(RBAC)로 `Application Mail.Send`를 부여하고 범위를 발신
  사서함으로 제한합니다. Entra ID에서 `Mail.Send`를 함께 부여하지 마세요. 그 권한은 테넌트의 모든
  사서함에 적용됩니다.

#### 발신 계정으로 로그인

설치 스크립트와 업데이트 스크립트가 리소스 그룹에 `logic-fdai-mail`이라는 리소스 두 개를 만듭니다.
Outlook 연결과, 그 연결로 메일을 보내는 Logic App입니다.

- **로그인**: **Microsoft에서 로그인**은 이 연결에 로그인하는 Microsoft 화면을 엽니다. 로그인 정보는
  Azure가 보관하고 FDAI에는 전달되지 않습니다. 발신 계정에는 Exchange Online 사서함이 필요하지만
  관리자 역할은 필요 없습니다. 로그인한 뒤 Owner가 카드에 표시된 계정을 확인합니다. 아무도 확인하지 않은
  계정은 사용하지 않습니다.
- **빨간 경고**: 발신 계정이 Azure와 다른 조직에 있으면 Microsoft가 마지막 단계 전에 빨간 경고를
  표시합니다. 카드가 로그인 전에 이 경고를 설명합니다. 카드에서 직접 시작한 로그인일 때만 허용하세요.
- **Logic App을 호출할 수 있는 대상**: Console과 Core의 관리 ID뿐입니다. 공유 액세스 키는 꺼져 있습니다.
  Console은 이 연결 하나만 관리할 수 있고(연결 범위의 `Logic App Contributor`), Core에는 관련 Azure
  역할이 없습니다.
- **반복 없음, 내용 숨김**: 발송은 한 번만 시도하며 실행 기록에서 메일 내용을 숨깁니다.
- **네트워크**: Logic App은 소비 플랜을 사용하고 `logic.azure.com` 아래의 공용 주소를 가집니다. 아웃바운드
  트래픽을 제한하는 환경에서는 `*.logic.azure.com`을 허용해야 합니다.
- **제한**: 계정이 변경되거나 차단된 경우, 또는 조건부 액세스 정책에 따라 로그인이 끝날 수 있습니다.
  그러면 카드가 다시 로그인하라고 알려 줍니다. 연결은 60초에 300번까지 호출할 수 있습니다.
- **설정**: Console은 `FDAI_MAIL_LOGIC_APP_URL`과 `FDAI_MAIL_CONNECTION_ID`를, Core는
  `FDAI_MAIL_LOGIC_APP_URL`을 받습니다. 이 주소에는 키가 없습니다.
- **만들지 않으려면**: 설치 스크립트에 `--no-mail-logic-app`을, 업데이트 스크립트에
  `--skip-mail-logic-app`을 지정합니다. 업데이트는 기존 연결을 다시 쓰지 않으므로 로그인이 유지됩니다.

이 방법은 공용 Azure 클라우드에서만 사용할 수 있습니다.

#### 다른 테넌트의 Microsoft Graph 설정

Microsoft Graph 앱을 고르면 메일 카드는 세 단계와 각 단계의 상태를 표시합니다. Console은 관리자 로그인 정보를 보관하지 않습니다.

1. **앱**: 설치 스크립트와 업데이트 스크립트가 앱 등록을 만들고, Console과 Core의 관리 ID를 신뢰하도록
   설정한 뒤 앱 ID를 `FDAI_GRAPH_MAIL_APP_ID`로 Console에 전달합니다. 앱은 권한 없이 시작합니다.
   업데이트는 이 작업을 계획에 표시합니다. 앱을 등록할 권한이 없는 계정이면 실행은 계속되고 카드가 명령을
   보여 줍니다. 앱을 만들지 않으려면 설치 스크립트에 `--no-m365-mail-app`을, 업데이트 스크립트에
   `--skip-m365-mail-app`을 지정합니다.
2. **관리자 승인**: **관리자 승인 받기**는 발신 주소가 속한 테넌트의 Microsoft 관리자 동의 화면을 엽니다.
   Microsoft는 `/setup/mail-approval`로 돌아옵니다. 이 주소는 Console 로그인 없이 열리고, 아무것도
   표시하지 않으며, 결과와 테넌트 ID, `state` 값만 카드로 넘깁니다. Microsoft는 주소에 `scope`도
   붙이는데, Container Apps의 Easy Auth가 이 값을 새 Console 로그인에 그대로 써서 로그인이 실패합니다.
   그래서 설치 스크립트와 업데이트 스크립트는 이 경로 하나만 Easy Auth에서 제외합니다. 카드에는 여전히
   로그인이 필요하며, 같은 브라우저 탭에서 보낸 요청과 `state` 값이 일치할 때만 결과를 사용합니다.
   Microsoft는 요청할 권한이 하나 이상 필요하므로
   위임된 권한 `User.Read`를 요청합니다. 이 권한으로 FDAI가 메일에 접근할 수는 없습니다. 테넌트 ID는
   입력란을 채우는 데만 쓰며, 연결 여부는 로그인 점검으로 확인합니다.
3. **사서함 권한**: 로그인이 확인되면 카드는 모든 ID가 채워진 Exchange Online PowerShell 명령을
   보여 줍니다. Exchange 관리자가 한 번 실행합니다. Exchange 역할 할당용 Microsoft Graph API는
   베타이고, Exchange에 먼저 필요한 서비스 주체를 문서에서 다루지 않으므로 FDAI는 사용하지 않습니다.

시험 메일이 접수될 때까지 단계가 계속 표시됩니다.

#### Core의 알림 이메일

Core의 알림 이메일은 다음 규칙을 따릅니다.

- **중계 주소 우선**: Core 배포에 `FDAI_EMAIL_WEBHOOK_URL`이 설정되어 있으면 Core는 계속 그 중계
  주소로 보냅니다. 알림 이메일을 Microsoft 365로 옮기려면 이 변수를 제거합니다.
- **받는 사람**: `FDAI_ALERT_EMAIL_TO`를 사용하고, 없으면 Settings > Integrations의 사용자 지정 알림
  이메일을 사용합니다. 받는 사람이 없으면 Core는 이메일을 보내지 않습니다.
- **심각도별 설정**: 운영자는 Settings > Integrations에서 심각도마다 알림을 바로 보낼지, 모아서 보낼지, 보내지
  않을지 고릅니다. 고르기 전에는 심각 알림을 바로 보내고, 높음 알림을 1시간마다 모아서 보냅니다. 중간과 낮음
  알림은 Console에서만 보입니다. 이 설정은 이메일에만 적용됩니다.
- **모음 메일**: 지난 모음 메일 뒤에 발견한 열린 알림을 1시간, 4시간 또는 하루마다 한 통으로 보냅니다. 여러
  리소스에서 발견한 같은 문제는 한 항목으로 묶습니다. 알림이 계속 발견되면 하루 뒤에 다시 넣고, 심각도가
  바뀌면 그 전에도 넣습니다. 새 알림이 없으면 보내지 않습니다. Core 복제본이 여러 개여도 한 통만 보내며,
  Core를 떠나지 못한 모음 메일은 다시 보냅니다.
- **Console과 같은 방법**: Core는 메일 카드에서 사용 중인 방법을 그대로 사용합니다.
- **Graph의 관리 ID**: Core는 자체 관리 ID로 로그인합니다. Console의 관리 ID와 다르면 앱에 두 번째 페더레이션
  ID 자격 증명을 추가합니다. 같은 테넌트 구성에서는 Core의 관리 ID에도 Exchange 권한을 부여합니다.
- **재시도**: 대기열의 보안 알림은 일시적인 로그인 실패처럼 Core를 떠나지 않은 경우나 Microsoft가 429로
  응답한 경우에만 다시 보냅니다. 응답을 받지 못한 요청은 모호한 상태로 기록하고 반복하지 않습니다.
- **설정 저장소 장애**: 설정 저장소가 응답하지 않으면 Core는 마지막으로 읽은 설정을 사용합니다.
- **하나의 템플릿**: 공유 클라우드 어댑터의 `alert_mail.rs`가 Core의 메일과 Settings > Integrations의
  미리보기를 함께 만듭니다. 외부에서 아무것도 불러오지 않고 모든 값을 이스케이프합니다. 메일은
  문제를 보고한 검사와 버튼이 여는 호스트를 보여 주고, FDAI가 메일로 비밀번호나 승인을 요청하지 않는다고
  알립니다. 중계 주소는 같은
  메일을 `body_text`와 함께 `body_html`로 받습니다.
- **언어**: 운영자가 미리보기 위에서 한국어나 영어를 고릅니다. 시각은 한국어 메일에서 한국 시간으로, 영어
  메일에서 UTC로 표시합니다.
- **Console 링크**: Core는 `FDAI_CONSOLE_PUBLIC_URL`, `FDAI_CONSOLE_ORIGIN`, 운영자가 알림 이메일 설정을
  마지막으로 저장할 때의 Console 주소 순서로 사용합니다. 모두 없으면 메일에 버튼이 없고, 미리보기에서 주소를
  저장할 수 있습니다.

#### 점검, 저장, 시험 발송

**점검하고 저장**은 입력한 값으로 Console과 Core에서 각각 한 번 로그인하며 메일은 보내지 않습니다. Console이
로그인할 수 있을 때만 연결을 저장합니다. 점검이 실패하면 원인을 표시하고, Owner는 그 결과와 관계없이
저장할 수 있습니다. 저장한 연결은 **다시 점검**으로 확인합니다. Console은 운영자의 역할을 먼저 확인한 뒤
공유 제어 토큰(`FDAI_OPERATOR_CONTROL_TOKEN`)으로 Core를 호출합니다. Exchange RBAC 권한은 토큰에 나타나지
않으므로 점검은 사서함 권한을 확인되지 않은 상태로 표시합니다. **시험 메일 보내기**는 저장된 설정으로 Console에서
실제 메일 한 통을 보내고 결과를 기록합니다. 카드는 현재 설정으로 보낸 마지막 시험 메일이 접수된 동안에만
"연결됨"을 표시합니다. 접수는 도착의 증거가 아닙니다.

워크스테이션에서 실행하는 Console에는 관리 ID가 없으므로 점검이 실패하고 그 이유를 알려 줍니다.
첨부 파일의 합계가 3 MB를 넘으면 보내기 전에 거부합니다.

## 8. 대체 경로와 비상 정지 상호작용

- 비상 정지는 자동 실행을 멈춥니다. 알림은 멈추지 않습니다.
- 모든 채널이 실패해도 알림은 데이터베이스에 남고 Console에서 볼 수 있습니다.

**구현되지 않은 것.** 동작하지 않는 채널을 다른 채널로 알리는 기능입니다.

## 9. 포크 vs 상류 분리

| 항목 | 이 저장소에 있음 | 배포에서 정함 |
|------|------------------|---------------|
| Slack, Teams, Telegram, 웹훅, 이메일 발신 코드 | 예 | 주소와 자격 증명 |
| Slack 채팅 | 예 | Slack 앱과 사용자 구성 |
| Telegram 채팅 | 예 | 봇 토큰과 연결한 채팅 |
| Console 승인 | 예 | 승인자 역할을 가진 사람 |
| Microsoft 365나 중계 주소로 보내는 이메일([7.2](#72-보고서와-알림-이메일은-microsoft-365로-발송합니다)) | 예 | 사서함과 받는 사람 |
| 호출 서비스, SMS, Direct Line, Slack이나 Teams의 승인 | 아니요 | - |

## 10. 열림 Decisions

- [ ] 라우팅 파일을 Core가 읽게 할지, 없앨지 정합니다.
- [ ] 일반 웹훅에 서명이 필요한지 정합니다.
- [ ] Teams나 Slack에서 승인하는 기능이 여전히 필요한지, 사람의 신원을 어떻게 증명할지 정합니다.

## 11. Localization (L2)

- 알림 이메일의 언어는 Console에서 한국어나 영어로 고릅니다.
- Slack, Teams, Telegram 알림은 알림 이메일의 언어를 따릅니다. 영어 글만 있는 점검은 한국어 틀 안에 영어 글을
  그대로 보여 줍니다.
- id, 심각도, 리소스 이름은 언어와 관계없이 같습니다.

## 관련 문서

| 알아볼 내용 | 읽을 문서 |
|-------------|-----------|
| 구현 상태 및 남은 작업 | [구현 원장](../../roadmap-implementation/interfaces/channels-and-notifications.md) |
