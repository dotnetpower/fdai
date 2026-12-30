---
title: 문서 인제스트와 Drop Zone
translation_of: document-ingestion.md
translation_source_sha: 6dc27774e3a92b1e9fc8249cfdb561ca69f09230
translation_revised: 2026-11-04
---
# 문서 인제스트와 투입 구역

이 문서는 운영자가 FDAI를 통해 문서를 업로드하고, 보호하고, 처리하고, 저장하고,
공유하고, 삭제하는 방법을 정의합니다. 웹 투입 구역과 비동기 인제스트 플레인을 함께
다루며, 콘솔에 실행기 신원을 부여하지 않고 Knowledge Base와 매뉴얼 증류에
문서를 공급합니다.

> **범위:** 업로드된 문서는 고객 데이터이며 다운스트림 포크의 거버넌스 적용 저장소에
> 유지합니다. 업스트림은 계약, 안전 기본값, 프로바이더 경계만 제공합니다. 고객의 원본
> 파일, 추출 텍스트, 썸네일, 임베딩, 레이블 또는 액세스 목록은 제공하지 않습니다.
>
> **안전 경계:** 문서 인제스트는 콘텐츠 쓰기이며 운영 작업이 아닙니다. 전용 인제스트
> 신원과 저장 경로를 사용합니다. 실행기를 호출하거나, 발견 사항을 승인하거나,
> Azure 워크로드를 변경할 수 없습니다.

## 설계 개요

운영 브라우저는 전용 인제스트 게이트웨이에 인증된 범위가 제한된 스트리밍 PUT을 보내고 게이트웨이가
전용 managed 신원으로 비공개 객체 저장소에 기록합니다. 브라우저에 저장소 자격 증명이나
실행기 신원을 주지 않습니다. 이후 이벤트 기반 파이프라인이 파일을 검사하고, 분류하고,
보호 상태를 확인하고, 추출하고, 청크로 나누고, 인덱싱합니다. 원본 바이트, 정규화된
콘텐츠, 메타데이터, 벡터에는 서로 다른 저장소와 보존 정책을 적용합니다. 모든 미리 보기,
검색 결과, 인용에서 문서 액세스 정책을 다시 적용하므로 제한된 문서가 인제스트로 인해
광범위하게 공개되는 텍스트로 바뀌지 않습니다.

로컬 전체 스택 준비는 인제스트 API, 문서 처리 워커, ClamAV 의존성을 항상 유지합니다.
별도의 저장소 코드 보안 워커는 `FDAI_LOCAL_CODE_SECURITY_WORKER=1`일 때만 시작합니다.
이를 비활성화하면 해당 이미지와 취약점 캐시 준비만 생략하며, 문서 악성코드 검사,
격리 또는 보호 검사를 생략하지 않습니다.

![설계 개요. 주요 단계는 Operator drop zone, Upload session, Authenticated ingestion gateway, Private quarantine storage, Malware and content safety, Protection and classification, Format extractor, Normalized document artifacts, Chunk and index, Knowledge retrieval, Manual distillation, Held for review입니다.](../../diagrams/generated/fdai-roadmap-interfaces-document-ingestion-01.ko.svg)

## 인제스트 파이프라인의 에이전트 소유

문서 인제스트는 독립적인 결정 서비스를 만들지 않고 에이전트 주도 제어 루프를 재사용합니다.
단계별 에이전트 맵, 타입이 지정된 객체, 실제 적용 전환 규율 및 필수 Saga 감사 경계는 [문서 인제스트 에이전트 소유권](document-ingestion-agent-ownership-ko.md)을 참조하세요.
클라우드 참조 패키지는 출처 날짜, 서명 반입, 같은 승인 조건과 어휘 전용 색인을 유지합니다([수명 주기](cloud-resource-knowledge-lifecycle-ko.md)). 원본을 제외한 v2가 기본값이며, 명시적으로 선택하는 [구조화된 v3 확장](cloud-resource-knowledge-structured-rag-ko.md)은 개발 중입니다.

## 투입 구역 제품 계약

투입 구역, ChatOps 첨부, 이메일 유입 및 connector는 동일한 `UploadSession`을 만들고
동일한 검사 및 분류 파이프라인으로 들어갑니다. Slack, Teams, web 채팅, 용도, 최종 waiting 및 OCR 계약은 [대화 첨부 파일](conversation-attachments-ko.md)을 참조하세요.

채널 어댑터는 검사이나 분류를 건너뛸 수 없습니다. 첨부 내용을 운영자 메시지 또는 도구 인자에 추가하지 않으며 최종 통제된 버전만 `doc:` 출처가 됩니다.

### 운영자가 파일을 선택하기 전

Console은 지식 > 문서의 `/documents`에서 거버넌스가 적용된 인제스트를 제공합니다.
컬렉션은 변경 가능한 브라우저 폴더가 아니라 서버 소유 논리적 이름 공간입니다. 새로
고치면 영속 목록을 복원하고 컬렉션을 바꾸면 다음 권한 적용 결과 전에 기존 행을 지웁니다.

업로드 전에 다음 정보를 표시합니다.

- **대상 컬렉션:** 문서를 소유할 작업 영역입니다.
- **볼 수 있는 사람:** 메타데이터와 콘텐츠를 읽을 역할 또는 그룹입니다. Console 접근만으로 문서 권한을 부여하지 않습니다.
- **사용 목적:** Knowledge Base 근거, 수동 정제 또는 둘 다입니다.
- **보존:** 승인된 원본 및 파생 산출물 보존 정책입니다.
- **지원 형식과 제한:** 서버에서 확인한 형식, 파일 크기, 배치, 보관 정책입니다.
- **보호 콘텐츠 처리:** 승인된 암호 해독 권한이 없을 때 보류하거나 수락하지 않습니다.

확인 문구는 명확하고 수집별로 구체적이어야 합니다.

> 이 업로드는 업로더 개인에게만 공개되는 파일이 아닙니다. FDAI에서 `<collection>`에
> 접근할 수 있는 사용자는 메타데이터와 콘텐츠를 볼 수 있습니다. 이 대상이 접근하면 안 되는 콘텐츠는 업로드하지 마세요.

컬렉션, 대상, 용도 또는 보존이 바뀌면 다시 확인합니다. 동의 기록에는 문서 텍스트 없이
정책 버전, 컬렉션, 행위자, 시각을 저장합니다.

### 업로드와 처리 중

업로드 진행률과 처리 진행률을 구분합니다.

1. **업로드 중:** 해시 계산과 범위가 제한된 PUT을 수행하며 바이트 진행 및 재개는 공급자 지원이 필요합니다.
2. **수신됨:** 원본 해시와 바이트 수가 수락되었습니다.
3. **안전성 검사:** 맬웨어, 보관, 시크릿, 개인 데이터, 보호 상태를 검사합니다.
4. **추출 중:** 추출기가 제공하는 페이지, 슬라이드, 시트, 이미지, 첨부 진행률을 표시합니다.
5. **인덱싱:** 조각과 임베딩을 커밋하고 있습니다.
6. **준비됨, 보류, 실패:** 민감한 미리 보기 없이 실행 가능한 최종 결과를 표시합니다.

`complete` 이후 브라우저를 닫아도 서버 처리는 취소되지 않습니다. 취소하면 새 작업을
중단하고 부분 산출물 삭제를 예약합니다. [형식 정책](document-ingestion-format-policy-ko.md)이
허용 형식, 파서, OCR, 타입이 지정된 실패를 소유하며 서버 검증이 최종 기준입니다.

### 처리 후

준비된 행은 권한 없는 사용자에게 콘텐츠를 노출하지 않으면서 원본, 형식, 크기, 컬렉션, 용도, 분류, 보호, 버전, 경고, 보존, 가능한 작업을 함께 표시합니다.
일반 거버넌스 적용 Console 업로드에서는 한 컬렉션 안의 정확한 원본 이름으로 교체 후보를 식별합니다. 서버는 해시 계산 후 생성 및 삭제 권한을 다시 확인합니다. 바이트와 거버넌스 입력이 모두 같으면 원본을 다시 쓰거나 수명 주기를 다시 실행하지 않고 기존 준비 완료 버전을 재사용합니다. 바이트 또는 거버넌스 입력이 달라지면 같은 `document_id`에 변경할 수 없는 새 버전을 만들고, `ready` 이후에만 활성 포인터를 이동합니다.

### 문서 보관함과 컬렉션 탐색

**초기 설계.** 변경 가능한 브라우저 폴더 트리와 직접 콘텐츠 작업을 사용합니다.

**비판.** 이 방식은 컬렉션 정책, 보존, 버전 계보, 원본 보호 밖에 별도 계층을 만듭니다.
하나의 배지로는 업로드, 안전성 검사, 추출, 인덱스 준비 상태도 구분하기 어렵습니다.

**수정된 설계.** 서버 소유 컬렉션을 이동하거나 이름을 바꿀 수 없는 최상위 폴더로 표시합니다. 검색 및 인덱스 필터를 적용한 뒤 정확히 같은 이름의 기록을 파일 행 하나로 묶습니다. 버전 이력을 열면 권한이 있고 삭제되지 않은 모든 불변 버전을 불러오며, 서버가 교체를 관리하기 전에 생성된 같은 이름의 기록도 포함하되 업로더와 액세스 구성원 세부 정보는 제외합니다. 행은 수명 주기와 검색 인덱스 상태를 구분합니다. `ready`와 `ready_with_warnings`는 **인덱싱됨**, 이전 상태는 **대기 중** 또는 **인덱싱 중**, 최종 보류와 실패는 **인덱싱되지 않음**으로 표시합니다.

각 콘텐츠 작업은 현재 메타데이터와 권한을 다시 확인합니다.

- **미리 보기:** 컬렉션 및 위임된 보호 권한 확인 후 선택한 사용 가능 버전의 범위가 제한된 추출 텍스트를 반환합니다.
- **다운로드:** 콘텐츠 없는 감사 요청 후 선택한 불변의 사용 가능한 원본을 반환합니다. 권한 관리 원본 바이트에는 아래의 목적별 공급자 증적도 필요하며 복호화하지 않습니다.
- **삭제:** 선택한 버전에 대한 두 단계 확인, 서버 권한 재검사, 보존 및 법적 보존 확인 후 워커 소유 삭제 Saga를 시작합니다. 활성 버전을 삭제해도 이전 버전을 자동으로 다시 활성화하지 않습니다.

### 목적별 원본 다운로드

**초기 설계.** 미리 보기의 위임 권한을 원본 다운로드에도 재사용합니다.
**비평.** 추출 텍스트를 표시할 권한이 원본 파일을 반출할 권한은 아닙니다. 변경된 ACL,
원본 개정, 보호 정책, 지연된 스트림에도 적용할 수 없습니다.
**수정된 설계.** 접근 가능한 권한 관리 원본에는 구성된 보호 공급자의 새로운
`governed_source_download` 결정이 필요합니다. 응답은 정확한 사용자 및 그룹 다이제스트,
문서 및 버전과 원본, 문서 개정, 접근 참조, 공급자 및 정책 연결, 서버가 생성한 요청
난수를 그대로 반환하며 최대 60초의 제한된 유효 기간을 지정합니다. 알 수 없음, 거부,
사용 불가, 잘못된 형식, 만료, 불일치 결정은 원본 바이트를 공개하지 않습니다.
암호로 암호화되었거나 지원되지 않는 보호, 접근 거부, 알 수 없는 보호는 계속 보류합니다.

API는 공급자 승인 후, 스트림 시작 시, 각 청크 공개 전에 현재 메타데이터 및 컬렉션
접근을 다시 검사합니다. 원본 바이트를 읽기 전에 콘텐츠 없는 정규화 증적과 다이제스트를
기존 영속 감사 발신함에 기록하고 만료, 철회, 시계 역행 시 공개를 중단합니다.
공급자 자격 증명 획득과 응답 읽기에 하나의 전체 기한을 적용하며 결정은 16 KiB로
제한하고 압축된 응답은 차단합니다. 불변 원본만 전송하며 레이블이나 보호를 제거하지 않습니다.
기존 `purview_rms` 공급자 연결이 별도 목적을 처리합니다. 연결이 없으면 권한 관리 원본
다운로드는 계속 사용할 수 없습니다. 로컬 테스트는 이 소프트웨어 경로를 검증하며
배포된 공급자의 적합성은 별도 기준으로 남습니다.
기존 보관함의 `download_available` 표시는 연결된 공급자와 버전의 보호 사전 조건을
반영합니다. 이 사용 가능 표시는 요청 시점의 공급자 결정을 대신하지 않습니다.

## 권한 부여와 공유 가시성

문서에는 자체 접근 서술자가 있습니다. 실제 읽기 담당 집합은 다음 항목의 교집합입니다.

1. 운영자의 FDAI 역할
2. 선택한 수집의 그룹
3. 사용 가능한 경우 출처 접근 컨트롤 및 rights-management 정책
4. 분류 및 민감도 정책
5. legal 보류, 인시던트 restriction 또는 다른 정책 오버레이

콘솔 액세스가 있다고 해서 업로드된 모든 문서에 자동으로 액세스할 수 있는 것은 아닙니다.
반대로 업로드는 개인 파일 보관함이 아닙니다. 선택한 수집이 공유되는 경우, 업로드 전
안내에 명시된 다른 승인된 구성원이 문서를 볼 수 있습니다.

권장 기능은 다음과 같습니다.

| 기능 | 기본값 대상 |
|------------|------------------|
| 생성 업로드 세션 | 수집 기여자 또는 Owner |
| 읽기 메타데이터 | effective 수집 읽기 담당 |
| 미리 보기 or download 출처 | effective 문서 읽기 담당과 출처 정책 |
| Search extracted 조각 | 조회 시간에 확인된 effective 문서 읽기 담당 |
| 변경 대상 or 보존 | 감사가 적용된 수집 Owner |
| 삭제 or replace | 정책이 허용하는 업로더 또는 수집 Owner |
| release a held 문서 | 업로더 단독이 아닌 지정된 security/데이터 검토자 |

파생 텍스트, 미리 보기 이미지, 요약, 임베딩, 정제 후보는 출처 `document_id`, 버전,
분류, 접근 서술자를 상속합니다. 검색은 의미 또는 어휘 순위를 계산하기 전에 접근 권한으로
필터링한 후보 관계 하나를 만들고, 두 순위 계산기 모두 이 관계만 사용합니다. API는 콘텐츠를
반환하기 전에 접근 권한을 다시 검사합니다. 이미 작성된 모델 답변을 나중에 필터링하는 방식은
너무 늦으므로 지원하지 않습니다.

## Rights-managed, labeled, encrypted 문서

"RMS-protected"는 Microsoft Purview Information Protection과 Azure 권리 관리 보호를
포함합니다. 암호화가 없는 민감도 라벨, password-encrypted 파일, 일반적인 저장소
encryption과는 다릅니다. 파이프라인은 이 상태를 별도로 기록합니다.

### 계층화된 감지

파일 이름과 MIME 타입은 참고 정보일 뿐입니다. 신뢰할 수 있는 감지는 다음을 결합합니다.

- OOXML, PDF 및 기타 지원 형식의 컨테이너 서명과 encryption 기록
- 승인된 파서 또는 Microsoft Purview Information Protection 어댑터가 제공하는
  sensitivity-label 메타데이터
- `access_denied`, `password_required`, `encrypted`, `corrupt` 같은 파서 결과
- 인제스트 principal 또는 업로더 delegated 신원을 사용하는 제한된 읽기 탐색

Protection을 확인하기 전에는 parse 실패를 단순히 "corrupt"로 보고하지 않습니다. 정규화된
`ProtectionState`는 다음을 구분합니다.

- `none`
- `labeled_unencrypted`
- `rights_managed_accessible`
- `rights_managed_access_denied`
- `password_encrypted`
- `unsupported_protection`
- `unknown`

### FDAI는 보호를 제거하지 않고 준수합니다

FDAI는 password를 해독하거나, 라벨을 제거하거나, 권리를 낮추거나, 출처 정책 밖에서
decrypted copy를 재사용하지 않습니다. Rights-managed 파일의 경우 운영 배포는 출처
정책이 읽기 권리를 부여할 때만 수명이 짧은 delegated on-behalf-of 토큰 또는 승인된
워크로드 신원을 사용할 수 있습니다. 테넌트 전체에 적용되는 광범위한 decryption
권한은 기본값으로 적합하지 않습니다.

Policy는 다음 결과 중 하나를 선택합니다.

| 결과 | 행동 |
|---------|----------|
| 메타데이터 only | 파일 이름, 해시, 라벨, 상태만 유지하고 텍스트 또는 미리 보기를 만들지 않습니다. |
| 일시적인 추출 | 격리된 워커에서 decrypt하고 승인된 derived 내용을 인덱스한 후 plaintext working 파일을 폐기합니다. |
| 통제된 derivative | Policy가 허용할 때만 추출 콘텐츠를 저장하고 출처 라벨, ACL, 만료, 철회 계보를 상속합니다. |
| 보류 | 암호화된 출처를 격리 구역에 유지하고 데이터/security 검토를 요청합니다. |
| 거부 | Failure-retention 구간 후 격리 구역 출처를 삭제하고 업로더가 승인된 버전을 제공하는 방법을 안내합니다. |

출처 권리가 철회, expire 또는 변경되면 다음 액세스 검사에서 즉시 읽기를 차단합니다.
이후 조정 작업이 cached 미리 보기, 조각, 임베딩을 제거하거나 다시 보호합니다.
FDAI는 ingestion-time 권한 확인을 영구적으로 신뢰하지 않습니다.

Password-protected 문서는 기본적으로 보류합니다. Password는 채팅, 로그, 메타데이터, 업로드
양식에서 받지 않습니다. 포크가 password 입력을 지원하려면 별도의 일시적인 시크릿 채널과
문서화된 privacy/security 검토가 필요합니다.

## 형식 지원

형식 지원은 기능 기반입니다. 서비스는 사용 가능한 추출기와 제한을 게시하고 UI는
그 응답을 렌더링합니다. 포크는 인제스트 상태 머신을 변경하지 않고 추출기를 추가할
수 있습니다.

업스트림 기능은 `text`, `ooxml`, `image-metadata`, `pdf-text`를 게시합니다. 운영은 OCR
프로바이더가 연결된 경우에만 `pdf-ocr`을 추가합니다. 실제 지원 여부와 한도는 항상
`GET /ingestion/capabilities` 응답이 권위입니다.

| 계열 | Examples | Provider-enabled 처리 정책 |
|--------|----------|-------------------|
| Plain 텍스트 and 코드 | TXT, Markdown, RST, JSON, YAML, XML, CSV, Terraform, Rego | 선언되거나 감지된 인코딩으로 decode하고 줄 범위를 보존하며 텍스트로 위장한 binary를 수락하지 않습니다. |
| Portable documents | 텍스트 PDF, scanned PDF, PDF portfolios | Layout-aware 텍스트 추출을 사용하고 이미지 페이지에는 OCR을 적용하며 embedded 파일을 열거하고 페이지 인용을 보존합니다. |
| Office documents | DOCX, PPTX, XLSX, ODT, ODP, ODS | 지원되는 범위에서 heading, 표, slide, speaker note, sheet, cell, 객체 관계를 보존하며 매크로를 실행하지 않습니다. |
| Images | PNG, JPEG, TIFF, WebP, HEIC | OCR과 이미지 메타데이터를 사용하고 diagram에는 선택적으로 승인된 vision 추출을 적용합니다. |
| 이메일 and messages | EML, MSG, MBOX exports | 헤더/본문/첨부를 parse하고 모든 첨부를 inherited 접근이 적용된 하위 문서로 처리합니다. |
| Web and wiki 내보내기 | HTML, MHTML, Confluence/Notion 내보내기 packages | 활성 내용을 sanitize하고 링크를 텍스트로 유지하며 페이지 hierarchy를 보존합니다. |
| Archives | ZIP, TAR, GZIP | 기본적으로 비활성화하거나 엄격한 깊이, 개수, ratio, 바이트 예산 안에서 확장합니다. 각 구성원은 하위 문서가 됩니다. |
| 이전 방식 or proprietary binary | DOC, XLS, PPT, 벤더 formats | 포크가 승인한 경우 격리된 converter를 사용하고, 그렇지 않으면 `unsupported_format`을 반환합니다. |
| Audio and video | MP3, WAV, MP4, meeting recordings | 로케일, consent, 보존 정책이 적용된 선택적 transcription 어댑터를 사용합니다. Day-zero 기준선에는 포함하지 않습니다. |

Library가 일부 텍스트를 반환할 수 있다는 이유만으로 format을 "supported"로 간주하지 않습니다.
추출기 conformance 테스트는 structure, 인용, 표, protection 결과, malformed 입력,
리소스 예산을 다룹니다. Lossy 추출은 경고로 표시하며 metadata-only 저장소는
허용하면서 수동 정제는 차단할 수 있습니다.

## 대용량 문서와 배치 설계

파일 바이트는 읽기 전용 콘솔/Operator API 프로세스를 통과하지 않지만 전용 인제스트 게이트웨이를
통과합니다. 게이트웨이는 요청 전체를 기억에 올리지 않고 비공개 객체 저장소로 스트림하며
범위가 제한된 워커가 처리합니다.

### 업로드 경로

1. Console이 인제스트 게이트웨이에 수명이 짧은 업로드 세션을 요청합니다.
2. 게이트웨이가 수집과 정책을 authorize하고 할당량을 예약한 후 해당 세션의 인증된
  `/content` 대상과 만료를 반환합니다. Storage 자격 증명은 브라우저에 반환하지 않습니다.
3. 현재 Console은 파일을 순차적으로 게이트웨이에 한 번의 PUT으로 전송합니다. 게이트웨이는 ADLS로
  스트림하며 크기와 SHA-256 메타데이터를 봉인합니다.
4. 클라이언트가 `complete`를 호출하면 게이트웨이가 객체 속성, 예상 크기/해시를 확인합니다.
5. 게이트웨이가 세션을 닫은 후 `document.received`를 publish합니다.

현재 재시도는 같은 업로드 세션의 대상을 다시 얻을 수 있지만 내용 PUT은 처음부터 다시
전송합니다. 블록 체크포인트와 browser-restart 재개는 향후 object-store 프로바이더 기능입니다.
게이트웨이 신원은 예약된 opaque 객체 키에만 쓰고 다른 문서를 브라우저에 목록/읽기하지 않습니다.

### 처리 경로

- **스트리밍 first:** scanner와 추출기는 범위 또는 스트림을 소비합니다. Whole-file 읽기를
  피하고 엄격한 할당량이 적용된 encrypted scratch 저장소에 intermediate 데이터를 기록합니다.
- **자연스러운 경계로 샤드:** 페이지, slide, sheet, 보관 구성원, 매체 시간 범위를 독립적인
  작업 항목으로 만듭니다. 매니페스트가 순서와 parent-child 관계를 보존합니다.
- **범위가 제한된 parallelism:** 문서별, 수집별, global 동시성 한도로 하나의 업로드가
  이벤트 처리 또는 다른 테넌트를 고갈시키지 않도록 합니다.
- **Fast and slow lanes:** native 텍스트와 텍스트 PDF는 fast 레인을 사용합니다. OCR, 보관, 매체,
  protected 파일은 별도로 metering되는 워커 풀을 사용합니다.
- **Checkpointing:** 완료된 샤드는 안전하게 재시도할 수 있고 워커 재시작 후 반복하지 않습니다.
- **부분 결과:** 승인된 페이지가 성공하고 실패한 항목이 식별되면 문서를
  `ready_with_warnings`로 만들 수 있습니다. 수동 정제에는 더 엄격한
  all-required-items 게이트를 적용할 수 있습니다.

파일 크기, expanded 바이트, 페이지 개수, 보관 깊이, 구성원 개수, OCR pixels, 매체 소요 시간,
처리 시간, extracted-character 개수에는 각각 독립적인 configurable 예산을 적용합니다.
예약된 저장소와 처리 예산에 맞을 때만 대용량 출처를 수락합니다. 압축 파일의 작은
업로드 크기로 expanded-content 한도를 우회할 수 없습니다.

로컬 참조 추출기는 입력, 출력, 파서 중첩, 컨테이너 expansion, XML 구성원, PDF 객체와
내용 스트림 및 OCR 출력에 hard 상한이 있는 변경할 수 없는 `DocumentParserPolicy`를 사용합니다.
배포는 파서 코드를 변경하지 않고 더 엄격한 정책을 inject할 수 있습니다. 예산/파서 실패는
출처 텍스트가 없는 정제된 category를 반환합니다. Retained `pypdf` library는 개별 decode 버퍼가 할당되기
전에 해당 decode를 중단할 수 없으므로 운영 PDF 추출은 isolated 워커에서도 실행하는 것이
좋습니다. Decode 전 raw-byte 검사와 직후 decoded-byte 검사는 defense in 깊이로 유지됩니다.

업스트림에는 하나의 hard-coded 최대를 두지 않습니다. 포크는 저장소 할당량, 추출기
기능, 워커 기억, 비용 정책, 측정된 처리량을 기반으로 한도를 게시합니다. 기존
lightweight 로더는 작은 로컬 텍스트 파일에 적합합니다. 운영 large-file 인제스트는 이
스트리밍 경로를 사용합니다.

## 성능과 용량

사용자가 체감하는 목표는 동기식 완료가 아니라 즉시 수락과 관찰 가능한 진행 상황입니다.
각 운영 배포는 측정된 기준선을 수립하고 다음 항목에 대한 p50/p95 목표를 설정합니다.

- upload-session creation 및 커밋 확인 응답
- 크기 band와 네트워크 조건별 transfer 처리량
- fast/slow 레인별 큐 delay
- 페이지 또는 MB당 검사, protection 검사, 추출, 인덱싱 소요 시간
- 시간 to first searchable 조각 및 시간 to fully 준비된
- 재시도, 보류, 실패, 취소 비율
- 저장소 growth, deduplication 절감, processed 단위당 비용

입력과 계산된 비율은 유한한 값이어야 합니다. 변환이나 처리량 계산이 표현 범위를 넘으면 보고서 게시 전에 증적을 거부합니다.

아키텍처는 범위가 제한된 게이트웨이 스트리밍, 동일 security 범위 안의 content-hash deduplication,
incremental 버전 처리, page-level parallelism, batched 임베딩, autoscaling event-driven
워커로 지연 시간을 줄입니다. Cross-collection 또는 cross-tenant deduplication은 제한된 문서의
존재를 노출할 수 있으므로 지원하지 않습니다.

빠른 UI가 느린 안전성 작업을 숨기면 안 됩니다. "Uploaded"는 바이트가 도착했다는 뜻입니다.
문서가 수집 또는 정제에 참여할 수 있는 상태는 `ready` 또는 정책이 허용한
`ready_with_warnings`뿐입니다.

## 저장소 모델

각 계층에 자체 접근 및 보존 정책을 적용할 수 있도록 목적별로 콘텐츠를 분리합니다.

| 저장소 | Contents | Recommended Azure 구현 |
|-------|----------|----------------------------------|
| 격리 구역 출처 | 신뢰되지 않은 uploaded 바이트와 업로드 매니페스트 | 공개 접근이 없고 짧은 수명 주기 보존을 적용한 비공개 ADLS Gen2 HNS `documents/quarantine/` |
| 통제된 출처 | managed-copy 모드를 선택했을 때 수락된 변경할 수 없는 출처 버전 | 격리 구역에서 atomic 이름 변경하는 비공개 ADLS Gen2 HNS `documents/governed/{collection_hash}/{document_id}/{version_id}/` |
| Derived artifacts | 정규화된 JSON/JSONL, 페이지 텍스트, thumbnail, OCR 출력, 추출 매니페스트 | 출처와 ACL로 연결되고 암호화된 별도 비공개 ADLS Gen2 HNS `derived` 파일 시스템 |
| 메타데이터 and 상태 | 문서/버전 기록, 상태 전이, 정책, effective 접근 참조 | PostgreSQL |
| Search 인덱스 | 조각, 임베딩, 출처/버전/접근 참조 | PostgreSQL with pgvector |
| 감사 | 행위자, 상태 전이, 정책 결정, 해시와 참조, 문서 본문 제외 | 추가 전용 감사 원장 |
| 워커 scratch | 임시 decrypted 또는 expanded 내용 | 격리된 encrypted 일시적인 양, 완료/실패 시 삭제 |

객체 이름에는 user 파일 이름 대신 opaque id를 사용합니다. 수집 디렉터리에는 수집
라벨 대신 non-reversible 해시 구간을 사용합니다. Original 파일 이름은 동일한 접근 정책으로
보호되는 메타데이터입니다. Azure 구현은 hierarchical 이름 공간(HNS), Shared Key
비활성화, TLS 1.2, soft 삭제, 수명 주기 정책, `blob`과 `dfs` 비공개 엔드포인트를 적용한 전용
StorageV2 계정을 사용합니다. HNS 계정에는 Blob versioning을 사용할 수 없으므로 출처
버전을 overwrite하지 않고 모든 `version_id`에 새로운 opaque 경로를 할당합니다. 선택적
변경할 수 없는 보존과 legal 보류는 수집 정책으로 유지합니다. Customer-managed 키는
업스트림에 하드코딩하는 값이 아니라 포크 정책 선택입니다.

격리 구역 실제 적용 전환 전에 ADLS 어댑터는 통제된 HNS 상위 디렉터리를 각각 멱등적하게
생성합니다. 이름 변경 응답이 유실된 경우 재시도는 통제된 대상이 존재하면 성공으로
처리합니다. 출처와 대상 어느 쪽으로도 실제 적용 전환을 완료할 수 없을 때만 누락된 출처를
보고합니다.

공개 콘솔은 인증된 게이트웨이를 통해 비공개 ADLS로 바이트를 스트림하고 SHA-256과 크기
메타데이터를 봉인한 뒤 `fdai.pantheon.objects`에 논리 `object.event`를 게시합니다. 영속 워커는
커밋되지 않은 실패를 재시도하고 같은 경계에 검사 수명 주기 이벤트를 게시하며,
`fdai.pipeline.stages`는 운영 활동에만 사용합니다. ClamAV를 통과한 문서만 추출, pgvector
인덱싱 및 격리 구역에서 통제된 영역으로의 원자적 이름 변경에 도달합니다.

### 운영 프로세스 역할

운영은 같은 이미지를 독립적으로 개정 번호되는 두 Container App으로 실행합니다. 공개 API는
업로드, 상태, 검색, 통제된 deletion을 처리하지만 점검, 추출, 조정,
인덱싱 루프를 시작하지 않습니다. 내부 워커는 `/live`와 `/ready`만 노출하고 세 영속
소비자/조정 루프를 소유하며 ClamAV를 replica-local로 유지합니다.

API, 워커, 이행 작업은 서로 다른 managed 신원과 PostgreSQL 역할을 사용합니다. 워커만
Event Hubs 수신과 OCR 권한을 받고 이행만 administrator DSN을 읽습니다. 두 런타임 역할은
수명 주기 기록을 publish할 수 있으며 필요한 문서 표에만 접근합니다. API와 워커의 CPU,
기억, 복제본 범위는 독립적이며 `SELECT current_user`가 role-scoped DSN을 확인한 뒤에만 준비된이
됩니다. 워커 기본값은 복제본 하나입니다. 두 manifest는 수정된 aiohttp 보안 하한을 공유하며 공유 이미지 scan 수정 뒤 이전 호환 범위를 유지할 수 없습니다. 운영 확장 전에는
재시작, 재전달, DLQ, durable-claim smoke 근거를 기록합니다. 제거된 co-host는 rollback 표면이
아닙니다. 변경할 수 없는 이전 서비스 이미지와 독립 서비스 배포 상태를 사용해 shared 프로세스
소유권을 복원하지 않고 rollback합니다.

### 지연된 non-Azure 저장소 권장 사항

Azure만 구현 대상입니다. 다음 항목은 future 단계를 위한 문서상 권장 사항이며 이 roadmap에서
AWS 또는 GCP 어댑터 구현을 허용하지 않습니다.

| Future 대상 | Recommended 저장소 | FDAI 계약 대응 |
|---------------|---------------------|-----------------------|
| AWS (TBD) | 블록 공개 접근, 버킷 소유자 enforced, SSE-KMS, 정책에 따른 versioning/객체 잠금, 수명 주기 룰, 게이트웨이 VPC 엔드포인트, IAM 역할 자격 증명을 적용한 Amazon S3 | `DocumentObjectStore`가 opaque 키를 S3 객체에 대응하며 accepted 버전은 변경할 수 없는 접두사와 multipart 업로드를 사용합니다. |
| GCP (TBD) | Uniform bucket-level 접근, 공개 접근 prevention, 정책에 따른 CMEK와 객체 Versioning/보존 정책, 수명 주기 룰, 비공개 Google 접근/PSC, 워크로드 신원 Federation을 적용한 Cloud Storage | `DocumentObjectStore`가 opaque 키를 Cloud Storage 객체에 대응하며 accepted 버전은 변경할 수 없는 접두사와 resumable 업로드를 사용합니다. |

두 future 대응은 기존 프로바이더 경계 뒤에서 PostgreSQL 메타데이터와 vector-index 어댑터를
유지합니다. Azure 구현에는 AWS/GCP SDK, Terraform 모듈, 런타임 가지 또는 배포
commitment가 포함되지 않습니다.

### 출처 저장 모드

수집은 출처별로 다음 모드 중 하나를 선택합니다.

- **Managed copy:** FDAI가 변경할 수 없는 출처 버전을 유지하고 수명 주기 적용을
  담당합니다. Direct 업로드와 안정적인 근거에 적합합니다.
- **Linked 출처:** FDAI가 connector 참조, 버전 토큰, ACL 스냅샷, derived 인덱스를
  저장합니다. 읽기 및 주기적 조정에는 출처 system의 현재 권한 확인을
  사용합니다. SharePoint, Confluence, Notion에 적합합니다.
- **일시적인 처리:** 승인된 추출 후 raw 출처를 유지하지 않습니다. Derived
  산출물에는 명시적인 더 짧은 정책과 출처 해시/출처 이력을 적용합니다. Raw 보존이
  허용되지 않을 때 적합하지만 reprocessing 및 근거 옵션이 줄어듭니다.
- **메타데이터 only:** Raw 또는 extracted 내용 없이 신원, protection/분류, 해시,
  상태만 저장합니다.

업로드 전에 모드를 표시합니다. 모드 변경은 통제된 연산이며 기존 버전을 조용히
이행하지 않습니다.

### 정본 문서 표현

모든 추출기는 pgvector에 직접 기록하지 않고 versioned `DocumentEnvelope`를 생성합니다.

- 고정된 `document_id`와 변경할 수 없는 `version_id`
- 출처 해시, 매체 타입, 관찰된 format, 크기, 상위/하위 링크
- 업로더/출처 신원, 수집, 용도, 출처 이력
- 분류, 민감도 라벨, `ProtectionState`, 접근 서술자 참조
- 줄, DOCX paragraph/heading-context/table-cell, PPTX slide/형태/paragraph/table-cell/speaker-note,
  XLSX cell-address 및 PDF 페이지/블록/OCR 위치 지정자가 있는 ordered structural 단위. 명시적으로 선언된
  Office 표 역할은 선택적 `table_cell_role` 필드를 사용합니다.
- inline binary 객체가 아닌 extracted 텍스트와 asset 참조
- 추출기 이름/버전, 경고, loss indicator, 처리 메트릭
- 보존, legal 보류, deletion 계보, superseded-version 참조

Knowledge 인덱싱과 수동 정제는 이 묶음을 소비합니다. 온톨로지 출처 이력 브리지는
비어 있지 않은 단위를 정규화된 줄 하나로 대응하고 단위 id와 위치 지정자를 점유/제안 근거에
전달하며 raw 업로드를 다시 parse하지 않습니다.

일반 문서 인덱스는 각 structural 단위를 독립적으로 분할합니다. 기본값은 조각당 `1200`자와
`150`자 overlap이며 paragraph, 줄, sentence, word 경계 순서로 경계를 우선합니다. 모든
조각은 단위 위치 지정자, 출처 해시, 수집, 접근 서술자, 용도, 변경할 수 없는
문서/버전 신원을 유지합니다. 안정적인 버전 범위 조각 id로 재시도를 멱등적하게
처리합니다.

로컬 API와 워커는 같은 규칙 기반 로컬 embedding 알고리즘과 Docker PostgreSQL pgvector
인덱스를 사용합니다. pgvector 어댑터는 데이터베이스 트랜잭션을 열기 전에 모든 임베딩을 계산하고, 하나의 문서
버전을 원자적으로 교체하며 문서/버전 신원으로 삭제합니다. 수집에는 수집과
명시적으로 허용된 접근 서술자 참조 집합이 모두 필요합니다. 같은 권한 적용 관계에서 범위가
제한된 의미 및 어휘 후보 집합의 순위를 계산하고, reciprocal-rank fusion으로 결합하며, 모든
동점은 안정적인 조각 ID로 결정합니다. 반환되는 `score`는 `0.0`부터 `1.0`까지로 정규화된
결합 점수이며 원시 코사인 유사도가 아닙니다. 통제된 조각에는 표시를 추가하며 범위가 지정되지
않은 자유 형식 Knowledge 출처 조회 경로에서는 제외합니다.
RCA는 별도의 관리되는 문서 어댑터를 통해서만 해당 조각을 사용할 수 있습니다. 이 어댑터는
컬렉션 및 문서 권한을 다시 확인하고 현재 문서 개정 번호, 목적, 범위, 기준 시각, 가림 상태 및
인용 매니페스트를 `OperationalEvidenceBundle`에 결속합니다. 수락되지 않으면 분석을 보류하며
범위가 지정되지 않은 인덱스로 대체하지 않습니다.

## 보안과 content-safety 파이프라인

인증된 업로더가 제공해도 uploaded 바이트는 신뢰하지 않습니다. 콘텐츠를 읽거나 모델에
전달하기 전에 다음 단계를 적용합니다.

1. **객체 검증:** 실제 파일 서명, 매체 타입, length, 해시, upload-session 일치를
   확인합니다.
2. **보관 defense:** expanded-byte, 중첩, member-count, 경로 탐색, symlink,
   compression-ratio 한도를 적용합니다.
3. **Malware 검사:** 승인된 antimalware 서비스를 사용합니다. 감염된 콘텐츠는 사용할 수 없는
   상태로 유지하고 구성된 근거/deletion 정책을 따릅니다.
4. **Active-content neutralization:** 매크로, 스크립트, 외부 관계, formula, 원격 fetch를
   실행하지 않습니다. HTML과 미리 보기를 sanitize합니다.
5. **Protection and 라벨 검사:** 추출 전에 RMS/Purview, PDF encryption, password
   encryption, 알 수 없음 protection을 분류합니다.
6. **시크릿 and personal-data 검사:** 발견 사항은 정책 보류, 민감정보 제거 또는 거절로
   경로합니다. Raw 값은 감사 또는 operator-visible 오류에 포함하지 않습니다.
7. **Prompt-injection marking:** 추출된 instruction은 신뢰할 수 없는 knowledge입니다. 수집은
   이를 근거로 감싸며 문서 텍스트가 system instruction 또는 도구 권한을 다시
   정의하도록 허용하지 않습니다.
8. **파서 샌드박스:** Converter는 실행기 신원 없이, 일반 아웃바운드 네트워크 없이,
   읽기 전용 출처 접근, CPU/기억/시간 한도, 일시적인 writable 양으로 실행합니다.

Held 또는 실패한 출처는 특별히 승인된 검토 작업 흐름을 제외하면 검색, 미리 보기, download,
모델 전송을 할 수 없습니다. 업로더가 malware, 권리, 민감도 보류를 스스로 해제할 수
없습니다.

## 수명 주기, 보존, deletion

버전 상태 머신은 명시적이며 감사에 추가 전용으로 기록합니다.

```text
created -> uploading -> received -> quarantined -> scanning -> protection_check
        -> extracting -> indexing -> ready | ready_with_warnings
        -> held | failed
ready | ready_with_warnings | held | failed -> deleting -> deleted
```

재시도는 동일한 멱등성 키 아래 state-transition 시도를 만듭니다. 출처 바이트가 다르지
않으면 두 번째 버전을 만들지 않습니다.

Deletion은 계보를 인식합니다.

1. 삭제 권한과 legal 보류를 확인합니다.
2. 미리 보기, 검색, 수집, 정제에서 버전을 사용할 수 없게 합니다.
3. 조각과 임베딩을 삭제하거나 tombstone 처리합니다.
4. 정규화된 산출물과 cached 미리 보기를 삭제합니다.
5. Policy가 허용하면 managed 출처를 삭제합니다.
6. 복제본, 인덱스, 승인된 모델/vector 캐시로 삭제를 전파합니다.
7. 내용을 유지하지 않고 완료 근거를 기록합니다.

백업 만료, 변경할 수 없는 보존, legal 보류로 인해 physical deletion이 지연될 수 있습니다.
UI는 즉시 삭제되었다고 주장하지 않고 `deletion_pending`과 governing 사유를 표시합니다.
Linked-source 제거와 ACL 변경 이벤트에도 동일한 조정 및 계보 경로를 사용합니다.

## API와 이벤트 계약

문서 인제스트는 Operator API 또는 실행기 프로세스가 아닌 전용 인제스트 게이트웨이가
제공합니다. 초기 HTTP 표면은 다음과 같습니다.

로컬 콘솔 개발에서는 전체 독립 토폴로지를 시작합니다.

```bash
# Run and Debug -> Console Web: Full Stack
```

Compound는 `127.0.0.1:8011`의 독립 문서 인제스트 API와 `127.0.0.1:8012`의 문서 처리 워커
readiness 서버를 시작합니다. 두 서비스 모두 Docker PostgreSQL의 역할 범위 DSN을 사용합니다.
출처 바이트와 derived envelope는 `.fdai/document-store`에 영속되고, lifecycle 이벤트는 Docker
Redpanda를 사용하며, malware 검사는 Docker ClamAV를 사용하고, 검색/인덱스 vector는 같은
규칙 기반 로컬 embedding 알고리즘을 사용합니다. 브라우저 인증은 계속 Entra를 사용합니다. 로컬
launcher는 `FDAI_EXECUTION_VENUE=local`로 이러한 adapter를 선택합니다. Azure 배포는
`FDAI_EXECUTION_VENUE=deployed`를 사용해 ADLS, Azure Database for PostgreSQL, Event Hubs,
Azure embedding 및 managed identity를 선택합니다.

운영 워커는 `handover_bootstrap`과 `report_line_bootstrap` 소비자를 영속
`PostgresStateStore` 변환 결과에 연결합니다. 워커 managed 신원으로 담당 체계용 정확한
Microsoft Graph 사용자나 그룹을 해석하고, 보고선용 정확한 활성 사용자와 현재 관리자 근거를
확인합니다. 신원에는 최소 권한 Graph 애플리케이션 역할인 `User.Read.All`과 `Group.Read.All`이
필요합니다. 일치 항목이 없거나 모호하거나 충돌하거나 사용할 수 없으면 검토 전용으로
보류합니다. 근거에 기반한 mixed-model `HandoverInterpreter`가 없으면 판단을 보류하면서
규칙 기반 추출을 계속합니다. Report-line 소비자는 명시적 행과 지원되는 Office 표 셀을
허용하며 지원하지 않는 시각적 관계는 보류하고 API는 edge를 활성화하지 않습니다.
Azure 구독 테넌트와 Microsoft 365 테넌트가 다르면 FDAI-native SharePoint 커넥터를
사용합니다. Power Platform 커넥터는 제품 설계 참고 모델일 뿐이며 FDAI는 Power Platform
Custom Connector를 가져오거나 호출하지 않습니다. 인제스트 UAMI는 Azure 테넌트에서
federated assertion을 얻고 Microsoft 365 테넌트 애플리케이션이 발급하는 Microsoft Graph
토큰으로 교환합니다. 이 애플리케이션에는 승인된 사이트 권한만 부여합니다. 커넥터
레지스트리가 사이트, 드라이브, 컬렉션, 접근, 용도, 보존 정책을 고정합니다. Graph delta
페이지를 펜스로 고정한 뒤 허용된 SharePoint redirect를 통해 변경 파일을 내려받아 일반
managed-copy 수명 주기로 보냅니다. 삭제 이벤트는 영속 원본 항목 binding을 사용하고 legal hold가 적용되는 동안 대기 상태를 유지합니다.
대체되었거나 compare-and-swap에서 밀린 업로드는 멱등적인 취소 테이블에 들어가며 운영 조정기가 제한된 페이지로 수렴시킵니다. 결속 트랜잭션은
`source_revision`과 `source_sequence`가 여전히 해당 항목을 소유하는지 먼저 확인한 다음 대체된 `bound_source_revision`을 취소 대기열에 넣습니다.
따라서 뒤처진 복제본은 더 새로운 최종 버전을 취소 대상으로 등록할 수 없습니다. Native ordering epoch는 delta 순서를 폐기된 push connector 이름 공간과 분리합니다.
Graph가 delta 토큰을 만료시키면 커넥터는 잘못된 연속 URL을 반복하지 않고 reset을 revision
펜스로 기록한 뒤 다음 주기에 전체 delta를 다시 시작합니다. 마지막 페이지는 새 resync
epoch에서 확인되지 않은 영속 항목을 철회한 후에만 새 커서를 커밋합니다.
| 메서드 and 경로 | 용도 |
|-----------------|---------|
| `GET /healthz` | 배포 검증용 인증되지 않은 프로세스 생존, `{"status":"ok"}`만 반환 |
| `GET /ingestion/capabilities` | format, 크기/배치/보관 한도, 저장소 모드, 정책 버전 |
| `POST /ingestion/uploads` | 대상을 authorize하고 `UploadSession` 생성 |
| `POST /ingestion/uploads/{upload_id}/resume` | 권한과 세션 상태를 재검사하고 현재 업로드 대상과 영속된 바이트 범위 반환 |
| `PUT /ingestion/uploads/{upload_id}/content` | 인증된 범위가 제한된 출처 스트림을 ADLS 격리 구역에 기록 |
| `POST /ingestion/uploads/{upload_id}/complete` | 수신한 객체를 verify하고 커밋 |
| `GET /ingestion/uploads/{upload_id}` | 권한이 적용된 upload-session과 처리 상태 |
| `GET /ingestion/uploads/{upload_id}/handover-draft` | `handover_bootstrap` 용도의 권한 적용 근거에 기반한 steward-map 초안 |
| `GET /ingestion/uploads/{upload_id}/report-line-draft` | `report_line_bootstrap` 용도의 권한 적용 근거에 기반한 사람-관리자 초안 |
| `POST /ingestion/uploads/{upload_id}/cancel` | 권한 부여를 철회하고 부분 데이터 정리 |
| `GET /documents?collection_id=...&limit=...` | 컬렉션의 최신 문서 버전을 권한에 따라 범위가 제한된 개수로 반환 |
| `GET /documents/search?q=...&collection_id=...` | 인증과 수집 범위가 적용된 인용 포함 하이브리드 검색 |
| `GET /documents/{document_id}/versions` | 권한이 적용된 메타데이터와 상태 이력 |
| `GET /documents/{document_id}/versions/{version_id}/preview` | 컬렉션 권한과 위임된 보호 권한 확인을 모두 통과한 범위가 제한된 추출 결과 미리 보기 |
| `GET /documents/{document_id}/versions/{version_id}/download` | 감사를 기록하는 불변 원본 스트림. 권한 관리 원본에는 현재 유효한 목적별 공급자 증적이 필요합니다 |
| `DELETE /documents/{document_id}/versions/{version_id}` | 통제된 deletion 요청 |
출처 바이트는 클라이언트에서 전용 게이트웨이를 거쳐 객체 저장소로 스트리밍됩니다. Authentication 토큰은 헤더로 전달하며 저장소 자격 증명이나 권한 부여를 조회 문자열로 브라우저에 노출하지 않습니다.
객체가 수락된 후 `complete`를 다시 호출하면 현재 세션을 `202`로 반환하고 `document.received` 이벤트를 다시 publish하지 않습니다. 따라서 HTTP 응답이 유실되어도 안전하게 재시도할 수 있습니다.

산출물 쓰기, 인덱스 커밋, 용도별 소비자 전달에는 각각 범위가 제한된 기한을 적용합니다. `FDAI_DOCUMENT_INDEXING_STAGE_TIMEOUT_SECONDS`를 양의 초 단위 값으로 설정하세요. Azure 배포의 기본값은 90입니다.
시간 초과가 발생하면 `indexing_failed`를 기록하고 수락된 출처를 격리 구역에 유지하며 부분 derived/인덱스 데이터를 제거합니다. 구조화된 단계 로그에는 업로드 id와 단계 이름만 기록하고 문서 내용나 프로바이더 오류 텍스트는 기록하지 않습니다.

상태 전이는 `document.received`, `document.held`, `document.ready`, `document.superseded`, `document.access_changed`, `document.deleted` 같은 타입이 지정된 이벤트를 publish합니다. 소비자는 멱등적하게 동작합니다.
Knowledge 인덱싱과 수동 정제는 버전의 선언된 용도에 자신이 포함된 경우에만 `document.ready`를 구독합니다. 용도별 처리는 `DocumentReadyConsumer`를 연결할 수도 있습니다. 워커는 안전성 검사를 통과한 `DocumentEnvelope`만 전달합니다.
제공되는 소비자는 `handover_bootstrap` 및 `report_line_bootstrap` 묶음을 근거가 있고 검토 전용인 steward-map 또는 사람-관리자 초안으로 변환하며 직접 적용하지 않습니다. 영속 조정기는 업로드 또는 메타데이터 cycle 예외의 타입을 로그에 기록하고 프로세스 내 deduplication 자리를 해제한 뒤, 작업을 종료하지 않고 다음 범위가 제한된 간격에 계속 실행합니다.

## 실패 동작

| 실패 | Safe 행동 |
|---------|---------------|
| 브라우저 또는 네트워크 연결 끊김 | 마지막으로 플러시된 ADLS 접두부를 보존하고 재시도 때 바이트 단위로 검증한 후 누락된 접미부만 추가합니다. 만료된 부분 객체는 제한된 수만 정리합니다. |
| Storage 커밋 mismatch | 객체를 보류하고 완료를 수락하지 않으며 내용 없이 예상/관찰된 메타데이터를 감사합니다. |
| Scanner 사용 불가 | 격리 구역에 유지하고 재시도하며 검사를 건너뛰지 않습니다. |
| RMS 접근 거부된 | Policy에 따라 metadata-only로 기록하거나 보류하며 protection을 제거하지 않습니다. |
| 파서 비정상 종료 또는 시간 초과 | 예산 안에서 새 샌드박스로 재시도한 후 fail하거나 승인된 부분 출력을 반환합니다. |
| 산출물/인덱스/임베딩 시간 초과 | 수락된 출처를 격리 구역에 유지하고 부분 derived/인덱스 데이터를 제거하며 `indexing_failed`와 범위가 제한된 단계 진단을 기록합니다. |
| ACL 출처 사용 불가 | 권한 확인을 다시 확인할 때까지 읽기와 수집을 실패 시 차단합니다. |
| 인덱스 deletion 실패 | 문서를 사용 불가 상태로 유지하고 deletion을 재시도하며 `deletion_pending`을 보고합니다. |
| 대체된 버전 정리 실패 | 원본 리비전마다 멱등적인 취소 행 하나를 유지합니다. 리비전 키에는 512자 원본 제한을 그대로 적용합니다. 각 커넥터 요청은 범위가 제한된 페이지를 처리하고, 새 원본 이벤트가 없어도 API 백그라운드 조정기가 범위가 제한된 원본 항목 페이지를 재시도합니다. |
| 큐 overload | Admission 컨트롤과 수집별 fairness를 적용하고 operational 이벤트 처리에 우선순위를 둡니다. |

## Observability와 감사

메트릭에는 바이트, pages, 큐 delay, 단계 지연 시간, 추출기 결과, protection 상태, 보류
category, 재시도 개수, 인덱스 개수, deletion lag, 등급별 저장소를 포함합니다. 라벨은 범위가 제한된
enum을 사용합니다. 파일 이름, 문서 텍스트, 출처 URL, customer 식별자는 포함하지 않습니다.

감사 항목에는 행위자, 수집, 문서/버전 id, 출처 해시, 액션, 상태 전이,
정책 버전, 분류 결정, effective-access 서술자 참조, 처리 용도,
추출기 버전, 결과를 기록합니다. Security 검토 접근과 모든 출처 download를 감사합니다.

Operational 경보는 격리 구역 적체, scanner 성능 저하, 반복적인 파서 샌드박스 실패,
rights-reconciliation lag, orphaned 부분 업로드, 인덱싱 lag, deletion lag, 저장소 할당량을
다룹니다.

## 구현 경계와 롤아웃

업스트림 구현은 이제 계약, 실패 시 차단 수명 주기, 전용 ASGI 게이트웨이, 콘솔 투입 구역,
스트리밍 브라우저 해시, 로컬 direct-upload 어댑터, 안전한 텍스트, 구조화된 Office, 범위가 제한된
strict-pypdf 텍스트 추출기, 보호 서명 감지, 구조를 고려한 조각화, 블록 재개를 지원하는
ADLS Gen2 출처/산출물 저장소, Microsoft Graph/SharePoint 델타 동기화, PostgreSQL
메타데이터, 통제된 pgvector 인덱스, Azure OpenAI 임베딩, Event Hubs Kafka 처리, ClamAV
검사, 테스트 어댑터, 삭제 계보를 제공합니다. 배포는
`FDAI_DOCUMENT_PROTECTION_PROVIDER=purview_rms`로 Purview/RMS 호환 보호 프로바이더를
선택할 수 있습니다. 프로바이더 엔드포인트와 Managed Identity 대상은 배포가 소유합니다.

| 구획 | 업스트림 상태 |
|-------|---------------|
| 계약 and 메타데이터 | 제공됨: `DocumentEnvelope`, 상태 머신, 기능 발견, 접근 프로바이더, 메타데이터/활동 경계, 콘솔 가시성 notice |
| Safe 텍스트 | 일반 구현 제공됨: 게이트웨이 스트리밍 업로드, 격리 구역 수명 주기, 실패 시 차단 scanner 경계, UTF-8/OOXML 추출, 구조를 고려한 중첩 조각, 로컬 하이브리드 검색, 원자적 pgvector 버전 교체/삭제, 접근 권한으로 필터링한 하이브리드 검색, 삭제. 업스트림 scanner는 운영 프로바이더를 연결할 때까지 판단을 보류합니다. |
| 배치 | 일반 구현 제공됨: DOCX paragraph/heading/표 cell, PPTX slide/형태/표 cell/speaker note 및 strict `pypdf` native PDF 페이지 블록. PDF 파싱은 encryption을 거부하고 바이트, 페이지, 객체, 단위 및 extracted-character 상한을 독립적으로 적용합니다. 파서 실패는 문서 내용 없이 정제된 오류 하나만 노출합니다. Scanned PDF는 OCR 경계가 연결된 경우에만 사용합니다. 미리 보기는 프로바이더 후속 작업입니다. |
| 채널 근거 | 일반 구현 제공됨: 범위가 제한된 opaque Slack/Teams 메타데이터, credential-fetcher 경계, 바이트/해시 검증, 전체 protected 인제스트, reject-before-tool gating, citation-only `doc:` 참조. PNG/JPEG/GIF/WebP 서명은 metadata-only 묶음을 만들며 OCR 및 벤더 자격 증명 조립은 프로바이더 연결로 남습니다. |
| 보호 | 일반 구현 제공됨: PDF/Office/컨테이너 암호화 감지, 다이제스트가 결합된 Purview/RMS 호환 검사, 영속 임대 기반 철회 확인, 원자적인 버전/조각 사용 중지, 재시도 가능한 산출물 정리, 위임된 독자 권한 확인, 범위가 제한된 추출 결과 미리 보기를 제공합니다. 프로바이더 엔드포인트 연결과 실제 철회 조정 근거는 배포 작업으로 남습니다. |
| 커넥터와 규모 | 일부 제공됨: ADLS는 플러시된 업로드 접두부를 보존하고, 다시 전송된 바이트를 검증한 후 추가하며, 콘텐츠 다이제스트를 봉인하고, 영속 범위를 보고하고, 만료된 부분 객체를 제한된 수만 정리합니다. FDAI-native 교차 테넌트 SharePoint 커넥터는 비밀 없는 workload identity federation, 펜스가 적용된 Graph delta, 허용된 콘텐츠 redirect, 규칙 기반 업로드 식별자, 통제된 버전 binding, legal hold를 인식하는 삭제를 사용합니다. 측정된 용량 근거는 남아 있습니다. |

롤아웃 순서는 다음과 같습니다.

1. **계약 and 메타데이터 구획:** `DocumentEnvelope`, 상태 머신, 기능 발견, 접근
   서술자, 감사, metadata-only UI
2. **Safe 텍스트 구획:** 게이트웨이 스트리밍 업로드, 격리 구역, malware 검사, plain-text 추출기,
   managed-copy 저장소, deletion 계보, Knowledge Base 인덱싱
3. **배치 구획:** PDF와 modern Office 추출기, 페이지 인용, OCR slow 레인, 미리 보기,
   추출 conformance 테스트
4. **Protection 구획:** Purview/RMS 어댑터, delegated 권한 확인, 라벨/ACL inheritance,
   철회 조정, 통제된 derivative
5. **Connector and 규모 구획:** linked-source 모드, delta sync, large-batch admission 컨트롤,
   측정된 용량 대상, manual-distillation consumption

각 구획은 모델 실행 없이 시작하며 승인된 메타데이터 외에는 문서 가시성을
제공하지 않습니다. 접근 filtering, deletion propagation, adversarial-file 테스트가 shadow에서
통과한 후에만 수집과 정제를 활성화합니다.

## 결정과 미해결 질문

이 설계에서 확정하는 결정은 다음과 같습니다.

- 운영 브라우저는 scoped 세션의 인증된 게이트웨이 대상으로 업로드하며 게이트웨이가
  비공개 객체 저장소로 스트림합니다. Direct-to-storage 권한 부여는 future 프로바이더 기능입니다.
- Console은 실행기 신원을 받지 않습니다.
- 출처, derived 산출물, 메타데이터, vector, 감사, scratch에는 별도 저장소 등급을 사용합니다.
- 수집 전에 접근을 적용하고 모든 derivative가 접근을 상속합니다.
- 권리 관리를 제거하지 않고 보존합니다.
- 현재 범위가 제한된 업로드는 스트리밍 방식이며 ADLS는 바이트 단위로 일치하는 플러시된
  접두부만 재개합니다. 분할된 대용량 문서 처리는 향후 프로바이더 기능으로 남습니다.
- 업로드 완료와 처리 준비 상태는 서로 다른 상태입니다.
- 업스트림의 고정 크기 한도 또는 보존 기간을 UI 코드에 포함하지 않습니다.

승인된 근거가 필요한 포크 결정은 다음과 같습니다.

- 수집 대상, 분류 대응, residency, 보존, 백업, legal 보류
- 지원할 추출기/converter와 license
- Malware, OCR, Purview/RMS, 임베딩, transcription 프로바이더
- Protected 내용에 일시적인 추출 또는 통제된 derivative를 허용할지 여부
- Format별 리소스 예산, 서비스 대상, 할당량, 비용 한도
- 보관, 이전 방식 format, audio/video, 출처 download 활성화 여부
## 다음 단계

| 알아볼 내용 | 참고 자료 |
|-------------|-----------|
| 매뉴얼을 규칙 기반 산출물로 컴파일 | [매뉴얼 증류](../rules-and-detection/manual-distillation-ko.md) |
| Root-cause analysis의 knowledge 근거 | [관찰 가능성과 탐지](../rules-and-detection/observability-and-detection-ko.md) |
| 데이터 분류, 보존, privacy 근거 | [데이터 거버넌스 and Privacy 근거](../architecture/data-governance-ko.md) |
| Human 역할과 Entra 권한 확인 | [User RBAC and Entra 신원](user-rbac-and-identity-ko.md) |
| Console 권한 경계 | [Operator Console](operator-console-ko.md) |
| Storage와 security threat 모델 | [Security and 신원](../architecture/security-and-identity-ko.md) |

## 관련 문서

| 알아볼 내용 | 읽을 문서 |
|-------------|-----------|
| 구현 상태 및 남은 작업 | [구현 원장](../../roadmap-implementation/interfaces/document-ingestion.md) |
| 임시 업로드, 실제 적용 전환, 산출물, 검증된 삭제 | [문서 수명 주기 거버넌스](document-lifecycle-governance-ko.md) |
