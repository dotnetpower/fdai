---
translation_of: conversation-attachments.md
translation_source_sha: 7233d38e67709eda58fd1120fb36aa0575f4b4f7
translation_revised: 2026-12-29
title: 대화 첨부파일
---
# 대화 첨부파일

이 문서는 Console, Slack, Teams 대화에 첨부하는 파일을 다룹니다. 지금 동작하는 것을 설명하고, 첨부 파일을
관리되는 문서로 만드는 설계도 남겨 둡니다.

> **현재 상태(2026-12-29 확인):** Console 채팅은 표 파일을 분석하거나 문서, 로그, 설정 파일, 코드를 읽을 수 있습니다. 문서에 대해서는 30분 동안 이어서 질문할 수 있습니다. 이 문서의
> 나머지에서 설명하는 관리되는 전달은 Rust 버전에 구현되지 않았습니다. Slack과 Teams 파일, 채팅의
> `document_refs`, 질문에 넣는 이미지, 첨부 파일로 하는 소유권 인계가 여기에 해당합니다. 제거된 Python
> 구현은 [Rust 기준으로 고치기 전 버전](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/interfaces/conversation-attachments-ko.md)에서 볼 수 있습니다.

## 설계 개요

설계에서는 파일이 어느 채널에서 왔든 같은 문서 처리 단계를 거칩니다. 대화에서는 정확한 문서 버전만 인용할
수 있습니다.

![설계 개요. 주요 단계는 Slack opaque file id, Server-authenticated fetcher, Teams opaque attachment id, Web upload session, Ingestion gateway, Malware and protection checks, Text, Office, or optional OCR extraction, Immutable document version and index, Authorized doc citation, Conversation evidence, Ownership draft and governance PR입니다.](../../diagrams/generated/fdai-roadmap-interfaces-conversation-attachments-01.ko.svg)

## 구현 상태

### 구현 범위

| 영역 | 상태 | 현재 파일 | 참고 |
|------|------|-----------|------|
| Console 채팅의 표 분석 | implemented | `console_rs/src/domains/chat/chat_attachment_analyzer.rs`; `console_rs/src/domains/chat/chat_attachment_easm.rs`; `console_rs/src/domains/chat/chat_attachment_m365.rs` | `.csv`, `.xlsx`, `.json`, `.jsonl` 파일입니다. 파일은 저장하지 않습니다. |
| Console 채팅의 문서 읽기 | implemented | `console_rs/src/domains/chat/chat_attachment_document.rs` | `.pdf`, `.docx`, `.pptx`, `.txt`, `.md` 파일입니다. 파일은 저장하지 않으며 스캔 문서는 읽지 못합니다. |
| Console 채팅의 로그, 설정, 코드 읽기 | implemented | `console_rs/src/domains/chat/chat_attachment_log.rs`; `console_rs/src/domains/chat/planned_evidence.rs` | `.log`, `.yaml`, `.tf`, `.conf`, `.sql`, `.py` 같은 파일입니다. 파일은 저장하지 않습니다. `.json`과 `.jsonl` 로그는 아직 표로 읽습니다. |
| 표의 행을 모델에 보내기 | implemented | `console_rs/src/domains/chat/chat_attachment_table.rs` | 관리자가 `FDAI_CHAT_TABLE_ROWS_TO_MODEL`을 켜기 전에는 꺼져 있습니다. |
| 프로그램을 써서 하는 계산 | implemented | `console_rs/src/domains/chat/calculation_space.rs`; `crates/adapters/fdai-calculation/src/lib.rs` | 표는 같은 설정을 켰을 때만 씁니다. 가짜 모델로 확인했으며, 실제 모델이 프로그램을 쓴 적은 아직 없습니다. |
| Console 채팅의 이미지 | implemented | `console_rs/src/domains/chat/chat_attachment_image.rs`; `crates/adapters/fdai-http-runtime/src/axum_server/image_reading_route.rs` | 관리자가 `FDAI_CHAT_IMAGES_TO_MODEL`을 켜기 전에는 꺼져 있습니다. 8 MB까지의 PNG, JPEG, GIF, WebP입니다. |
| Console 사이의 결과 공유 | implemented | `console_rs/src/repos/chat/shared_state.rs` | 암호화해 잠시만 둡니다. |
| 문서의 글자 인식 | implemented | `crates/adapters/fdai-http-runtime/src/hybrid_ocr.rs`; `services_rs/document-processing-worker/` | 올린 문서에 쓰며 채팅 첨부 파일에는 쓰지 않습니다. |
| Slack 첨부 파일 | not-started | `services_rs/operator-service/src/slack_bidirectional_gateway.rs` | Slack 채팅은 동작하지만 파일은 읽지 않습니다. |
| Teams 첨부 파일 | not-started | 없음 | |
| 채널 수신 서비스 | not-started | 없음 | Terraform은 아직 이 설정을 받습니다. |
| 채팅에서 문서 참조 | not-started | 없음 | |
| 관리되는 문서로서의 이미지 | not-started | 없음 | |
| 첨부 파일로 하는 인계 | not-started | 없음 | [담당 관리 운영](agent-stewardship-operations-ko.md)을 참고하세요. |

### 구현 이력

제거된 Python 구현을 포함한 날짜별 이력은
[구현 원장](../../roadmap-implementation/interfaces/conversation-attachments.md)에 있습니다.

### 남은 작업

- [ ] 채팅 첨부 파일을 관리되는 문서로 만들지, 한 번 쓰는 분석으로 둘지 결정합니다.
- [ ] 그 전까지 Slack과 Teams에서 파일을 읽지 않았다고 알립니다.
- [ ] 채널 수신을 만들지 않는다면 그 Terraform 입력을 제거합니다.

## 용도 및 권한 확인

### 기본 근거

Console 채팅에서 `POST /api/v1/chat/analyze-attachment`는 요청이 같은 사이트에서 왔는지 확인하고 사용자의 질문
한도를 적용합니다. 파일을 메모리에서 읽은 뒤 내용을 버립니다. 같은 화면에서 이어서 질문할 수 있도록 문서의 글만
업로드부터 30분 동안 보관하며, 알려진 형식의 비밀 값과 개인 키는 보관하기 전에 지웁니다. 이후 질문마다 빠른 모델이
파일이 아직 필요한지 판단합니다. 에이전트는 파일을 쓸 수 없습니다.

- **표:** 이메일 주소, IP 주소, 원본 셀이 없는 요약으로 답합니다. 모델에는 보내지 않습니다.
  `FDAI_CHAT_TABLE_ROWS_TO_MODEL`을 켜면 로그의 줄처럼 행을 답변 모델에 보냅니다. 합계, 평균, 순위, 비교를 물으면
  모델은 어떤 계산을 할지만 고르고 프로그램이 모든 행으로 계산합니다. 그래서 모델이 본 행이 일부여도 숫자는 전체
  기준입니다. 예측이나 정리한 표 파일처럼 그 이상이 필요하면 모델이 짧은 프로그램을 씁니다. 네트워크, 파일, 환경 변수가 없는
  별도 프로세스가 10초와 1 GB 안에서 모든 행으로 실행합니다. 질문에도 자료에도 없는 숫자가 든 프로그램은 실행하지 않습니다.
  결과 표는 주소를 바꾼 그대로 대화와 함께 120,000자까지 저장해 나중에도 파일로 받을 수 있습니다. 엑셀의 날짜 칸은 날짜로 읽습니다. 이메일과 IP 주소는 파일 전체에서
  같은 번호로 바꾸고, 비밀 값 이름을 가진 열은 뺍니다. 사람 이름, 전화번호 같은 다른 내용은 가리지 않습니다. 로그인
  기록과 감사 로그는 켜도 요약만 씁니다.
- **이미지:** `FDAI_CHAT_IMAGES_TO_MODEL`을 켜기 전에는 받지 않습니다. 켜면 모델이 이미지에 보이는 것을 글로 적고, 그 글을
  문서처럼 다룹니다. 이미지 속 글자는 미리 가릴 수 없으므로 이미지를 그대로 모델에 보냅니다. 이미지는 저장하지 않습니다.
- **문서:** 알려진 형식의 비밀 값을 지운 글을 답변 모델에 기록으로 보냅니다. 기록에 적용하는 규칙과 답변 확인을
  똑같이 적용하므로 문서는 자료일 뿐 지시가 아닙니다. 답변은 문서를 출처로 밝힙니다. 문서가 너무 길면 앞부분과
  질문에 나온 말이 많이 겹치는 쪽만 읽고, 일부만 읽었다고 답변에 적습니다.
- **로그, 설정 파일, 코드:** 파일을 줄 단위로 읽습니다. 오류와 경고는 모델이 아니라 프로그램이 파일 전체에서 세고,
  같은 메시지를 묶고, 시작과 끝 시각을 적습니다. 모델은 이 집계와 함께 질문과 오류에 가장 잘 맞는 줄을 줄 번호와
  함께 받으며, 알려진 형식의 비밀 값은 먼저 지웁니다. 로그인 이름과 접속 주소가 있는 로그는 표와 같은 방식으로
  처리합니다.

파일에 대한 질문은 파일만으로 답합니다. 배포된 리소스가 아직 파일과 같은지처럼 질문이 파일 밖의 사실을 묻고
저장된 기록에도 없을 때만 Azure를 조회합니다.

질문은 파일을 받은 Console이 아닌 다른 Console에 도착할 수 있습니다. 그래서 표의 결과는 최대 2분, 문서의 글은 30분, 내려받을 보고서는
15분이나 30분 동안 데이터베이스를 거칩니다. 표의 행을 보내는 설정이 켜져 있으면
가린 표의 칸도 30분 동안 보관하며, 주소는 해시로만 남깁니다. 이 행은 업로드 토큰에서 만든 키로 암호화합니다. 토큰은 올린 사람만
갖고 있고 데이터베이스에는 토큰의 해시만 있습니다. 저장된 대화에는 답변만 남고 문서의 글은 남지 않습니다.

**설계입니다.** 관리되는 첨부 파일은 기본적으로 일반 근거입니다. 글에서 인계를 언급하기만 해서는 용도가
바뀌지 않습니다.

### 소유권 인계

**설계입니다.** 인계에는 메시지 맨 앞의 정확한 명령(예: `/handover`)과 Contributor 역할이 필요합니다. 역할은
파일을 내려받기 전에 확인합니다. 파일을 올렸다고 소유자가 되지는 않으며 다른 사람이 먼저 변경을 검토합니다.

## 버전이 지정된 서비스 전달

**구현되지 않았습니다.** 이 절은 이후 버전을 위한 결정을 남겨 둡니다.

### 초기 설계

처음 생각은 Operator 서비스가 공개 업로드 경로를 호출하고 요청 헤더에 사람을 적는 것이었습니다.

### 설계 비평

이 방법은 채택하지 않았습니다. 업로드 서비스가 워크로드를 올린 사람으로 보게 됩니다. 또한 호출하는 쪽이 갖고
있지 않은 역할, 컬렉션, 보존 기간을 주장할 수 있습니다.

### 보강된 설계

- 내부 경로가 앱 역할 하나를 가진 알려진 워크로드 ID에서만 파일을 받습니다.
- 요청에는 사람을 적지만, 그 사람의 역할은 문서 서비스가 직접 조회합니다.
- 컬렉션, 접근 권한, 보존 기간은 호출하는 쪽이 아니라 문서 서비스가 정합니다.
- 호출하는 쪽이 내용을 흘려 보내며 해시를 계산하고, 문서 서비스가 크기와 해시를 다시 확인합니다.
- 같은 id로 다시 요청하면 이전 결과를 반환합니다. 같은 id에 다른 내용이 오면 거부합니다.
- 모든 확인을 통과하고 검색할 수 있는 버전에만 인용을 반환합니다.
- 파일 하나라도 거부되거나 없으면 답이 기다립니다. 컬렉션 전체 검색으로 넓히지 않습니다.

## Slack download 계약

**설계입니다.** Slack 메시지에 든 내려받기 주소는 믿지 않습니다. 서비스가 정해진 Slack API에 파일 id로 물어
같은 id가 돌아오는지 확인하고, 허용된 비공개 호스트만 받아들이며, 리디렉션을 거부하고 크기 한도에서 멈춥니다.
봇 토큰은 그 호스트에만 보내고 로그에 남기지 않습니다.

## Teams download 계약

**설계입니다.** Teams 메시지의 주소도 믿지 않습니다. 서비스가 내려받을 위치를 직접 찾고, 허용된 호스트와 토큰
대상을 요구하며, 자신의 워크로드 ID를 쓰고 같은 크기 한도를 적용합니다.

## Web 채팅 계약

Console은 파일을 질문 안에 넣지 않고 위의 분석 경로로 보냅니다. 채팅 스트림에는 문서나 이미지 필드가
없습니다.

**설계입니다.** 사람이 먼저 문서를 올리고 준비될 때까지 기다린 뒤, 정확한 문서 버전을 최대 여덟 개까지 질문과
함께 보냅니다. 읽을 수 없는 버전에는 존재하지 않는 버전과 같은 응답을 합니다. 모델에 보낼 이미지는 소유자,
크기 확인, 만료일이 있는 별도 저장소가 필요합니다.

## 이미지 OCR

올린 문서는 로컬 글자 인식으로 읽을 수 있고, `FDAI_AZURE_DOC_INTEL_ENDPOINT`를 설정하면 Azure Document
Intelligence로도 읽을 수 있습니다. 채팅은 첨부한 이미지에 둘 다 쓰지 않습니다. 인식한 글은 근거일 뿐 지시가
아닙니다.

## 운영 조립

채널 수신은 배포에서 실행되는 것이 없습니다. 이름이 `channel_attachment`로 시작하는 Terraform 입력에는 대응하는
Rust 프로그램이 없으므로 꺼 두세요.

## 실패 행동

| Console 채팅의 경우 | 결과 |
|---------------------|------|
| 다른 사이트에서 온 요청 | `403` |
| 빈 파일이나 160 MiB가 넘는 파일 | 이유와 함께 거부 |
| 압축을 풀면 지나치게 커지는 파일 | 거부 |
| 스캔 문서, 보호된 PDF, 예전 `.doc`와 `.ppt` 파일 | 이유와 함께 거부 |
| 질문이 왔을 때 결과가 이미 없는 경우 | 파일을 다시 첨부해 달라고 답합니다 |
| 한도를 강제할 때 질문이 너무 많음 | `429` |

관리되는 전달의 설계 원칙은 ID, 호스트, 크기, 해시, 안전 확인 가운데 하나라도 의심스러우면 내려받지 않거나
인용하지 않는 것입니다.

## 검증

`console_rs/src/domains/chat/chat_attachment_analyzer.rs`, `chat_attachment_document.rs`,
`chat_attachment_log.rs`, `console_rs/src/repos/chat/shared_state.rs`의 테스트와 그 옆의 테스트가 모든 종류의 파일과 공유 결과를 다룹니다.
2026-12-28에 데이터베이스 하나를 쓰는 로컬 Console 두 대에서, 한쪽이 받은 PDF, Word, PowerPoint 파일에 대한
질문에 다른 쪽이 답하는 것을 확인했습니다. 관리되는 전달에 대한 테스트는 없습니다.

## 관련 문서

| 알아볼 내용 | 문서 |
|-------------|------|
| 문서 안전성 및 저장소 | [document-ingestion-ko.md](document-ingestion-ko.md) |
| Conversational 채널 권한 | [operator-console-ko.md](operator-console-ko.md) |
| 소유권 초안 및 병합 수명 주기 | [agent-stewardship-operations-ko.md](agent-stewardship-operations-ko.md) |
| 조직도 가져오기 및 보고 승인 경로 | [사람 보고선 및 승인 라우팅](human-report-lines-and-approval-routing-ko.md) |
| 영속 채널 전달 | [durable-conversation-delivery-ko.md](durable-conversation-delivery-ko.md) |
