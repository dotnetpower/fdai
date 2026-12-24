---
title: Lifecycle Hub Bootstrap
translation_of: lifecycle-hub-bootstrap.md
translation_source_sha: 158906aa056b420de7674310d20bb1d6beeb367f
translation_revised: 2026-12-24
---
# Lifecycle Hub Bootstrap

Lifecycle Hub의 로컬 Bootstrap 모드에서 웹 화면으로 FDAI의 최초 설치를 준비합니다.
별도의 고객 측 실행기가 기존 배포 CLI와 Terraform을 재사용합니다.
Hub 화면에는 Azure 토큰이나 Terraform 상태가 전달되지 않습니다.

> **범위:** 기존 설치 경로의 진입 화면이며 네 번째 배포 경로가 아닙니다.
> Lite 런타임을 만들거나 설치를 자동으로 등록하거나 Azure 배포를 검증 완료 상태로
> 인정하지 않습니다. 로컬 구현과 실제 환경에서의 설치 수락은 별개입니다.

## 설계 한눈에 보기

하나의 Python 명령이 Hub 설치 화면과 고객 측 실행기를 각각 로컬 프로세스로 시작합니다.
두 프로세스 모두 시작할 때 FDAI Runtime이나 Hub PostgreSQL이 필요하지 않습니다.
비공개 설치 기록은 Hub 데이터베이스, Terraform 상태 또는 설치 원장을 대체하지 않습니다.

| 구성 요소 | 담당 역할 |
|-----------|-----------|
| Hub Bootstrap 화면 | 설치 상태와 정확한 검토 내용을 표시하고 형식이 정해진 요청과 결정을 제출합니다. |
| 고객 측 실행기 | Azure 인증을 관리하고 기존 준비, 승인, 배포, 검증 절차를 실행합니다. |
| 기존 배포 엔진 | 아티팩트 신뢰, 대상 바인딩, Terraform 계획, 마이그레이션, 복구 통제를 유지합니다. |
| 관리형 Lifecycle Hub와 설치 에이전트 | 기존 등록, 소유권, 일정, 업데이트 권한을 유지합니다. |

실행기는 최초 설치를 준비하는 구성 요소이며 수명 주기를 계속 관리하는 별도 주체가 아닙니다.
설치가 완료됐다고 Lifecycle Agent가 자동으로 이를 인수하지 않습니다.
기존 소유권 수락과 상태 인계는 각각 정해진 통제 절차를 따릅니다.

## 로컬 화면 시작

Pure-Rust `fdai-hub` 단일 바이너리가 Python이나 Node.js 없이 로컬 Bootstrap 화면(`/setup`)과
API(`/setup/api/*`)를 직접 제공합니다. 단일 글로벌 Release Hub(`https://hub.msfdai.com`)에서
빠르게 테스트를 시작하려면 한 줄 명령으로 검증된 바이너리를 설치해 실행할 수 있습니다.

```bash
curl -fsSL https://hub.msfdai.com/install | sh -s -- --tool fdai-hub
fdai-hub start \
  --runtime aks \
  --database managed \
  --region <azure-region> \
  --release-hub https://hub.msfdai.com
```

설치 스크립트는 각 바이너리의 SHA-256 체크섬을 `X-FDAI-SHA256` 응답 헤더와
`/v1/downloads/manifest` 양쪽과 교차 검증한 뒤에만 `$HOME/.local/bin`에 설치합니다.
프로덕션 설치에서는 독립적으로 신뢰한 Ed25519 Release 공개 키를
`--hub-public-key /trusted/release-hub-public.pem`(또는 `FDAI_HUB_PUBLIC_KEY`)으로 전달해야
하며, 카탈로그 콘텐츠가 이 신뢰 루트를 대체할 수 없습니다.

시작 명령은 `--runtime aks|aca`, `--database managed|self-hosted`, `--region <region>`,
`--network-mode public|private-backends|full-private`, `--mode production|test` 옵션을 지원하며
컴퓨팅과 PostgreSQL을 같은 Azure 리전에 배치합니다.
`/setup` 화면에서도 계획 승인 전에 네트워크 격리 프로필을 선택할 수 있습니다:
`public`(기본 호환 모드), `private-backends`(ACR Premium·PostgreSQL·스토리지를 Private
Endpoint로 연결하고 `publicNetworkAccess`를 비활성화하며 VNet 내부 Job으로 DB 마이그레이션을 실행하되,
콘솔은 HTTPS + Entra Easy Auth 및 선택적 허용 CIDR 유지), `full-private`(백엔드 Private
Endpoint에 더해 ACA 내부 전용 환경 + Private DNS 또는 AKS Private Cluster로 구성, VPN·Bastion·VNet
접속 필요). 두 Private 프로필 모두 Private DNS 영역 자동 생성 또는 기존 중앙 Private DNS 리소스
그룹 재사용(`--private-dns-mode existing`)을 지원합니다.
원격 Hub 모드가 활성화되면 `/setup`과 `/setup/api/*`는 기본 차단(fail-closed) 상태를 유지합니다.

## 설치 완료

1. **Azure 로그인**을 선택합니다. 실행기는 운영자의 로컬 `~/.azure` 캐시를 비공개 프로필로 동기화하고,
   선택적 테넌트 ID 또는 도메인 입력과 헤드리스 터미널용 디바이스 코드 로그인을 지원하며 테넌트 수준
   플레이스홀더 계정을 제외합니다. 인증은 Microsoft가 처리하며 토큰은 Hub에 전달되지 않습니다.
2. 현재 Azure CLI 기본 구독과 시작 명령에서 고정한 비용 한도, 서명 이미지 원본, 비파괴 연속 승인
   방식(브라우저에서 읽기 전용)을 검토합니다. 대상 **Azure 지역**은 시작 명령의 `--region` 값을
   기본값으로 하며, 검토된 Azure 퍼블릭 리전 목록에서 직접 선택할 수 있습니다(리소스 그룹 기본값,
   이름 미리보기, 동일 리전 DB 배치가 선택한 리전에 맞춰 자동 반영됩니다). 구독을 바꾸려면 Bootstrap을
   중지하고 Azure CLI에서 대상 구독을 선택한 후 다시 시작하세요. 그 외 시작 명령에서 고정한 값을 바꾸려면
   아직 적용하지 않은 설정을 초기화하고 검토한 옵션으로 다시 시작하세요.
3. **AKS** 또는 **Azure Container Apps(ACA)**와 동일 리전 PostgreSQL 호스팅 방식(**Managed
   PostgreSQL Flexible Server** `postgres-flex` 또는 **설치형 PostgreSQL 16**
   `postgres-aks`/`postgres-aca`)을 선택한 다음 **FDAI Console 배포**를 선택합니다. 서버는
   런타임과 맞지 않는 DB 조합(`aks` + `postgres-aca`, `container-apps` + `postgres-aks`)을
   차단하고, 15분 만료 기한이 적용된 다이제스트 기반 검토 계획을 생성하며, CSRF 토큰과 확인
   문구 검증을 거쳐야 승인을 수락합니다. 두 런타임 모두 서명된 Release Hub 이미지와 독립적으로
   제공한 Ed25519 공개 키를 사용합니다. 명시적 소스 설치는 기존 배포 CLI에서 계속 사용할 수
   있으며 브라우저 선택 항목은 아닙니다.
4. 15단계 수명 주기 목록과 진행률 표시줄이 고객 실행기의 실시간 체크포인트 및 하위 단계
   진행 상태를 표시합니다.
5. 필요한 승인 지점을 검토합니다. 기본 `continuous` 모드에서는 준비 작업 승인 이후 리소스 삭제·교체가 없는
   단계들이 자동으로 연속 실행되며, 삭제나 교체가 포함된 계획만 명시적 확인을 위해 일시 중지합니다.
   Azure 리소스가 변경되기 전에는 `설정 초기화`로 사전 설정 상태를 지우고 다른 리전이나 대상을 다시 선택할 수 있습니다.
6. 애플리케이션 초기화와 독립 검증을 기다립니다. 기존 엔진이 `deployment_ready=true`를 보고하고 게시 증적
   다이제스트가 일치할 때만 준비 완료로 표시하고 검증된 HTTPS Console 링크를 활성화합니다.

Azure CLI, 시작 명령에서 고정한 신뢰, 소스 도구, 권한, 용량, 아티팩트가 부족하면 차단 사유를
명확히 표시합니다.
화면이 구독 권한을 얻거나 권한 없이 Entra 애플리케이션을 만들거나 신뢰 검사를 약화하거나
알림 없이 소스 빌드로 전환하지 않습니다. 기존 서명된 오프라인 CLI 설치 경로는 그대로 유지하며
이 화면이 오프라인 초기 설정을 지원한다는 뜻은 아닙니다.
선택한 지원용 체크아웃에도 Bootstrap 승인 어댑터가 필요합니다. 해당 프로토콜이 없는 이전
Release는 호환성 문제로 명시적으로 차단하며 터미널 입력을 흉내 내어 진행하지 않습니다.
Hub 이미지 설치는 기존의 최소한의 자체 보고형 Release Hub 배포 요청을 유지합니다.
이 기록이 소유권, 등록 또는 설치 성공을 검증한 것은 아닙니다.

## 실패, 재시작, 복구

브라우저를 닫아도 요청이 다시 제출되거나 실행기가 중단되지 않습니다. 설치 중에는 시작 명령을
실행한 장비를 켜 두세요. 커널 잠금으로 중복 실행을 차단하고 실행기는 작업을 순차 처리하며
현재 프로세스의 하트비트를 게시합니다.

검토 만료, 실행기 종료, 비공개 상태 누락, 검증 실패, 불확실한 외부 변경 결과는 성공이 아닙니다.
재시작하면 요청과 원래 엔진 기록을 보존하되 외부 변경을 자동으로 반복하지 않습니다.
명시적 재개는 저장된 구성과 기존 재조회 및 복구 경로를 사용하며 설치 대상이나 아티팩트 공급원을
바꿀 수 없습니다. 계획이 바뀌면 현재 계획에 대한 결정이 필요합니다.

실패를 지우기 위해 상태 디렉터리를 삭제하지 마세요. 설치 증적과 실행기 전용 인증 자료가
들어 있습니다. 소스 관리 대상에서 제외하고 소유자만 읽을 수 있도록 유지하는 것이 좋습니다.
HTTP API로 원시 Terraform 상태, 자격 증명, 로그를 공개하지 않습니다.
애플리케이션 버전 롤백, 인프라 복구, 데이터베이스 복원은 각각 별개 작업입니다.

검증이 끝나면 Bootstrap을 종료해도 Azure의 FDAI는 계속 실행됩니다. 정기 관리형 업데이트에는
기존 등록, 소유권 수락, 설치 Agent 사전 조건이 여전히 필요합니다.
Bootstrap은 사전 권한이 있는 수명 주기에 버전별 필수 업데이트 버튼을 추가하지 않습니다.

## 설계 비평과 수정

초기 방안은 Hub 서버에 Azure 실행을 포함하고 설치 클릭을 일괄 승인으로 취급했습니다.
또한 설치하려면 무거운 배포 포털부터 준비해야 했습니다. 수정안은 프로세스를 분리하고,
명시적 확인 입력 경로로 기존의 정확한 결정 검증기를 재사용하며, 비공개 상태와 하트비트를
유지하고 런타임 데이터베이스 없이 시작합니다. Release에 고정된 지원 소스 확보와 소스 이미지
빌드는 별개이며 카탈로그 옆에서 내려받은 신뢰 키를 신뢰의 근거로 삼지 않습니다.

로컬 화면은 정확한 루프백 Host/Origin 바인딩, 크기가 제한된 JSON, 인증된 세션, 사이트 간
요청 위조 방지를 사용합니다. 알 수 없는 자산과 요청 필드는 차단합니다.
범위가 제한된 설치 메타데이터만 화면에 전달하며 진단과 자격 증명은 고객 측 실행기에 남습니다.
미니멀 위자드 화면은 인증된 운영자 계정, 단계별 펼침이 가능한 필수 Azure 권한 검증 상태,
런타임 플랫폼(`aks` 또는 `container-apps`) 및 데이터베이스 배치(`postgres-flex` 또는
`postgres-aks`) 선택, 실행 및 완료 단계에서의 연결·대상 요약 카드, 그리고 15개 각 단계의
시작·완료·소요 시간 텔레메트리를 표시합니다. 로컬 설치만으로 네이티브 소유권이나 등록을
추정하지 않습니다.

## 관련 문서

| 알아볼 내용 | 참고 문서 |
|-------------|-----------|
| 기존 수명 주기 권한 | [Hub 관리형 수명 주기](hub-managed-lifecycle-ko.md) |
| 서명된 이미지 초기 설치 | [Release Hub 이미지 배포](hub-image-deployment-ko.md) |
| 명시적 소스 설치 | [소스 배포](source-deployment-ko.md) |
| 구현 증적과 한계 | [Bootstrap 구현 원장](../../roadmap-implementation/deployment/lifecycle-hub-bootstrap.md) |
