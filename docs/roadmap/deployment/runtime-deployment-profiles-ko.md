---
translation_of: runtime-deployment-profiles.md
translation_source_sha: cd2a2914b91f5329217944a08047c018fbaa1b42
translation_revised: 2026-12-26
---
# 런타임 배포 프로파일

> **배포 방식:** [헌법](../architecture/fdai-constitution.md#article-1-purpose-and-scope)은 단일 명령 소스 배포, 서명된 오프라인 패키지, [Hub 관리형 수명 주기](hub-managed-lifecycle-ko.md)라는 세 가지 설치 방식을 정의합니다. Hub 관리형 수명 주기는 설계만 되어 있고 아직 구현되지 않았습니다. 이 문서의 설치 관문 중 헌법에 없는 것은 대체되었으며 더 이상 적용되지 않습니다.

이 문서는 애플리케이션 동작이나 배포 권한을 바꾸지 않으면서 신규 FDAI 설치의 기본 런타임을
Azure Kubernetes Service(AKS)로 정의합니다. Azure Container Apps(ACA)도 신규 안내형 Console
설치에서 지원하며 기존 설치를 위한 호환 프로파일로 계속 사용할 수 있습니다. 이 선택은 서명된
`fdaictl` 프로비저닝 프로파일과 모든 정확한 Terraform 플랜에 포함됩니다. 최초 계층 판정 지연은
모든 실행 위치에서 같은 Core 단계와 상태 구성을 사용해 하나의 프로세스를 측정하며 배포, 제품
프로필이나 권한 상한을 바꾸지 않습니다.

> **범위:** 이 계약은 신규 설치를 다룹니다. 기존 설치를 다른 런타임 플랫폼으로 옮기려면
> 별도의 마이그레이션 설계가 필요하며 프로파일 업데이트만으로 자동 전환되지 않습니다. 문서 의도 ingress에는 워커 마이그레이션, Core PostgreSQL 그래프, 현재 신원 읽기 경로, Pantheon, 이벤트 버스, 정확한 Var 승인이 계속 필요합니다.
> **Azure 범위:** 지원되는 두 런타임 플랫폼은 같은 Azure 공급자 어댑터, 서명된 OCI 이미지,
> Event Hubs Kafka 엔드포인트, Key Vault, 워크로드 신원, PostgreSQL 스키마를 사용합니다.
>
> **Hub 관리형 경로:** Hub 관리형 수명 주기는 AKS만 지원하며 클러스터 안에 수명 주기 에이전트를
> 추가합니다. 개발용 Agent는 기본적으로 dry-run과 보고를 수행합니다. 명시적으로 선택한
> 유한 적용에서는 기존 HTTP·이전 호환 프로필과 독립적으로 고정한
> [비공개 실행 묶음 확장](lifecycle-runtime-bundles-ko.md)을 지원하며, 여기에는 범위가 제한된
> HorizontalPodAutoscaler가 포함됩니다. Agent 역할에는 이를 위한 `autoscaling` 동사와, `fdai-lifecycle-agent
> enroll`이 승인 대기 등록을 읽기 전용으로 도출하도록 Deployment와 CronJob에 대한 네임스페이스
> 범위 `list`만 추가합니다. Secret이나 쓰기 동사는 추가하지 않습니다.
> 기반 시설·신원 생성이나 FDAI 전체 설치 완료를 제공하지는 않습니다.
> 내부 standalone host 체크포인트는 완료된 객체별 인수 증적이 있을 때만 Hub 워크로드 소유권을
> 기록할 수 있습니다. 정확한 removed/import 블록 생성과 계획 검증은 Hub 인계 안에만 있으며,
> 런타임 프로파일을 선택하거나 소스·오프라인 동작을 바꾸지 않습니다.
> 네임스페이스 권한, 동일 스키마 사전 준비와 운영 검증은 별도로 유지합니다.
> Hub 관리형 AKS 선행 조건 계획은 문서 인제스트 인프라를 활성화한 채
> `enable_document_ingestion_workloads=false`를 설정할 수 있습니다. Container Apps 워크로드만
> 생략하며 선택한 AKS 프로파일이나 Lifecycle Agent 소유권 경계는 바꾸지 않습니다.

담당 체계 거버넌스는 런타임 프로필과 무관합니다. `FDAI_STEWARDSHIP_GOVERNANCE_ENABLED=true`이고 GitHub 자격 증명이 없으면 AKS와 Container Apps 모두 Console 관리형 후보 게시기와 병합 효과 워커를 조립하며, Terraform은 웹후크 시크릿, GitHub 시크릿 참조, Git 호스트 바인딩을 만들지 않습니다. GitOps 대상을 선택하면 이 항목이 추가됩니다. 어느 선택도 병합, IAM, 승인 또는 실행 권한을 부여하지 않습니다. Console 모드에서는 Owner가 Operator API와 Core 거버넌스 워커를 통해 후보를 활성화하며, 두 프로필 모두 추가 런타임 바인딩이 필요하지 않습니다. 이 모드에서 ChatOps는 선택 사항입니다. 수집 게이트웨이는 ChatOps 참조가 있을 때만 웹후크를 바인딩하며, GitOps 대상을 선택하면 계속 필요합니다. 소스 AKS 설치에서는 명시적 선택을 따릅니다. Console, 엔터프라이즈 ID 바인딩, 문서 인제스트를 모두 선택하면 AKS 호스트 값이 Core에 `FDAI_STEWARDSHIP_GOVERNANCE_ENABLED`, `FDAI_MAINTAINERS`, 담당자 바인딩을 설정합니다.

Core와 Cost Governance 이미지는 두 런타임 프로필에서 같은 고정 Go 툴체인과 `github.com/klauspost/compress@v1.18.7` 모듈 재정의로 OPA를 빌드합니다. AKS나 Container Apps를 선택해도 이 툴체인, 빌더 digest, 풀 리퀘스트를 막는 이미지 스캔은 바뀌지 않습니다.

> **현재 상태(2026-12-26):** Rust 명령은 이 설계를 구현하지 않습니다. `fdai-up.sh`와
> `fdaictl provision azure`는 서명된 Release Hub 이미지 또는 체크아웃에서 빌드한 이미지로
> `deploy-console-azure.sh`를 실행합니다. 오프라인 키트를 만들거나 검증하거나 설치하는 기능은 없으며
> `--offline-kit`은 거부됩니다. 지금 FDAI를 설치하려면
> [배포 빠른 시작](../../user-guide/deploy-quickstart-ko.md)을 사용하세요.

## 설계 개요

일반적인 복제 후 배포는 `https://hub.msfdai.com`을 통한
[Hub 이미지 초기 설치](hub-image-deployment-ko.md)를 사용합니다.
안내형 Bootstrap은 AKS 또는 ACA를 선택하고 기존 Foundation 및 애플리케이션 조정기를
재사용합니다. 기본값은 AKS입니다. ACA는 PostgreSQL Flexible Server, 검증된 Microsoft.App 및
PostgreSQL 지역 가용성, 명시적인 부분 비용 기록이 필요합니다. 사용량 비용은 추정하지 않습니다.
조정기는 검증한 정확한 카탈로그 선택을 Managed Host로 전달하고, 서명된 일곱 구성 요소의 이미지
다이제스트(`v2` 매니페스트가 검증된 `stencil` 블루프린트와 fail-closed `feature_flags`를 내장한
경우에는 해당 Stencil 구성 요소 부분집합)를 설치본 레지스트리로 가져온 뒤 워크로드 적용 전에
검증합니다. 저장소에서 제공하는 인프라, 마이그레이션과 Console의 출처는 별도로 기록합니다.
Console 바이트를 게시하기 전에 조정기는 같은 검증된 Stencil `feature_flags`를 설치 런타임
구성에 복사하고 게시 증적에 해당 다이제스트를 기록합니다. 먼저 Operator API가
`/system/stencil-feature-flags`에서 같은 활성 패널 목록을 제공해야 합니다. Stencil 메타데이터나
이 경로가 없거나 런타임 목록이 다르면 게시를 중단합니다. Hub 선택이 없는 명시적 소스 배포는
기존의 범위 제한이 없는 Console 동작을 유지합니다. Console 런타임 파일은 workload, 예약 Job,
추가 기능, 다이제스트, `runtime_env` 필드를 포함한 검증된 Release 플래그 문서 전체를 보존합니다.
브라우저 탐색에는 계속 패널 축을 사용합니다. 조정기는 선택한 변경 불가능한 Release ID가
정규 SemVer인지도 검증하고 게시 증적에 기록합니다. 생성된 `fdai-config.js`는 이 값을 화면
표시에만 사용합니다. 브라우저 제목에 버전을 추가하고 Console 워드마크 옆에 눈에 띄지 않는
레이블로 표시합니다. 이 버전은 권한을 부여하지 않으며 브라우저에서 Release를 선택하는 데
사용되지 않습니다. Hub를 선택하지 않은 명시적 소스 배포는 기존의 버전 없는 제목을 유지합니다.

Hub 이미지 선택은 런타임 프로필 기본값, 제품 추가 기능, 실행기 신원, 승인, 라이선싱,
상태 및 무변경 계획 검증을 바꾸지 않습니다. 명시적 소스 모드는 Hub에 의존하지 않는
빌드 입력을 유지하며, 오프라인 모드는 로컬 서명 산출물을 유지합니다.
Hub 실패 시 다른 산출물 모드로 전환하지 않습니다. 이 초기 설치는 전체 관리형 수명 주기
실행이 아니며 기존 설치본의 채널 업그레이드, Hub 해체나 Container Apps 이행을 구현하지 않습니다.

소스 AKS의 최초 인벤토리 Job은 Pod 재시도를 사용하지 않습니다. 관리 호스트가 이미
서로 구분되고 보존되는 시도를 세 번까지 관리하기 때문입니다. 기존 인벤토리 쓰기 잠금을
유지한 상태에서 별도 관찰자가 정확한 세대의 완료 검증 증적을 보존한 뒤 예약 수집의 승격을
허용합니다. 호스트에서 재개하면 성공한 Job을 다시 실행하지 않고 과거 증적을 재생할 수 있지만,
검증하지 않은 이전 세대를 인증하거나 현재 그래프의 최신성을 주장하지 않습니다.
Container Apps와 일반 예약 Job의 재시도 계약은 바뀌지 않습니다.

[로컬 Release Hub](../../../lifecycle/release-hub/README.md)는 별도의 루프백 전용 공급업체 개발
도구이며, 어느 프로파일에서도 설치되는 런타임 구성 요소가 아닙니다. 저장소 검사를 위한 소스
루트 등록은 런타임 플랫폼을 선택하거나 Cost Governance를 활성화하지 않습니다. 메타데이터 발행과
고정 다이제스트 기반 내보내기 파일 검증 테스트는 Azure 배포, 프로덕션 카탈로그 신뢰, 아티팩트
가용성 또는 FDAI 워크로드 설치 완료의 근거가 아닙니다. 검증된 Hub 서명 Stencil 릴리스(`lite-observe-alert`)가 선택적 `document-ingestion-api`, `document-processing-worker`, `clamav` 또는 `isolated-executor` 이미지를 생략한 경우 `standalone_host.py`의 AKS 애플리케이션 준비 단계는 생략된 문서 수집기나 실행기 신원을 요구하지 않고 Stencil에 포함된 워크로드(`core-control-plane` 및 `operator-service`)만 렌더링합니다.

두 프로필은 독립 verifier 설정, 현재 허가 레지스트리 pin, 설치 참조와 정확한 설치 단위 읽기
범위가 있을 때만 명시적 Operator 토론을 연결합니다. 선행 조건이 없으면 Owner, 허가나 실제
모델 호출을 만들지 않고 보류합니다. Console 모드 선택은 런타임 프로필, 실행기 신원 또는
운영 준비 상태를 바꾸지 않습니다.


두 런타임 프로파일 모두 대화 표시를 실행 및 패키지 활성화와 분리합니다. 표준 Core 구성은
독립적인 종합 검증기를 전달하고 상관 ID별 영속 예산 원장을 연결합니다. 대상과 언어의 전송,
검증 보류 및 재시작 회계는 모든 실행 위치에서 같은 계약을 따릅니다. 이 연결은 Cost Governance를
활성화하거나 운영 및 인수인계 준비 완료를 입증하지 않습니다.
[비공개 의도 SDK](../rules-and-detection/document-declared-intent-projection-ko.md)도 프로필과
독립적입니다. 명시적인 `PantheonRuntime.build(document_intent=...)` 호출은 로컬에서
테스트했지만 일반 `bootstrap_pantheon`은 이를 주입하지 않습니다. AKS, Container Apps,
Cost Governance 선택이나 스키마 및 테이블 설치만으로 SDK 바인딩, 원본 principal, 정확한
승인을 제공하지 않습니다. 패키지 활성화, 정상 업로드/조회 연결, 대상별 배포 검증은
별도 조건으로 남습니다.

두 프로파일은 배포 환경에서 검토한 선택적 Pantheon 근거 파일을 동일하게 마운트할 수 있습니다.
Core는 Mimir 유지 작업, Loki 비활성 시나리오, Forseti 과거 재생, Bragi 비활성 학습 기능별로
절대 경로와 정확한 SHA-256 환경 변수 쌍이 모두 있고 파일이 `FDAI_SOURCE_REVISION`과 일치할
때만 연결합니다. 설정된 Bragi 배치는 시작할 때 한 번 실행되며 계속 shadow 전용입니다. 다른
어댑터는 소유 경로에 명시적으로 전달되는 읽기 전용 입력입니다. 설정이 없으면 미연결 상태를
유지하고, 설정 일부가 없거나 내용이 바뀌었거나 오래되었거나 잘못되었으면 시작에 실패합니다.
런타임 플랫폼 선택은 근거 파일, 검토, 의미 정확성 주장, 승인, 승격, 작업 권한 또는 운영 수락을
제공하지 않습니다.

Saga 이슈 전달도 런타임 프로파일과 독립적입니다. `FDAI_SAGA_GITHUB_ISSUES_ENABLED`는
StateStore 어댑터를 기본값으로 유지하며, `FDAI_SAGA_GITHUB_OWNER`,
`FDAI_SAGA_GITHUB_REPO`, 완전한 갱신형 GitHub App 자격 증명 집합, 정확한 설치·저장소
readback이 있을 때만 원격 전달을 선택합니다. App 토큰은 `issues: write`와 `metadata: read`로
제한하며 이 경로는 정적 토큰을 허용하지 않습니다. AKS와 Container Apps는 같은 작업 기록,
공유 지문 점유, 원격 표식과 readback 계약을 사용합니다. 런타임 플랫폼 선택은 이 어댑터를
활성화하거나 네트워크, App 설치, 복제본 재시작, 이슈 소유권 또는 전달 수락을 입증하지 않습니다.

[GitHub 지식 연결기](../../runbooks/knowledge-github-sources-ko.md)는 두 런타임 프로파일에서
같은 제한된 저장소, 정확한 커밋 및 README 검증을 사용합니다. 익명 공개 접근에는 토큰이
필요하지 않으며 비공개 접근에는 배포가 관리하는 읽기 전용 GitHub App 참조를 사용합니다.
자격 증명이 없거나 공급자 검증이 실패하면 검증된 소스로 표시하지 않습니다. 지식은 자격
증명 값이나 스캔 권한을 제공하지 않습니다. 새 연결은 별도의 Owner 활성화 요청 전까지
스캔 비활성 상태를 유지하며 런타임 선택도 바꾸지 않습니다.
코드 보안 자동화도 런타임 동등성을 유지합니다. Container Apps는 제한된 전용 작업자 서비스
하나를 실행합니다. AKS는 컨트롤러 replica 하나를 실행하고 기존 Kata 런타임, 분리된 제한
네임스페이스, 불변 스캐너 이미지, 소스와 캐시 PVC 바인딩을 통해 스캐너 작업을 시작합니다. 두
프로필은 요청, heartbeat, 리비전 기준점, 검토 계약을 공유하며, 런타임 선택은 신원, 저장소,
네트워크, 샌드박스 어댑터만 바꿉니다.
스캐너 이미지 빌드 컨텍스트는 저장소 전체 `tools/` 트리를 제외하고 분석 런타임에 필요한 자체
TypeScript, Java, C# 프런트엔드 소스만 명시적으로 허용합니다. 이미지는 고정된 TypeScript, JDK,
.NET/Roslyn 도구 체인을 바인딩하고, 런타임 패키지를 수락하기 전에 컨테이너 안에서 신뢰하는 각
도우미를 빌드하거나 불러와야 합니다. Java는 annotation processing을 끄고 C#은 대상 assembly를
만들지 않으며 두 도우미 모두 저장소 코드를 실행하지 않습니다. 이 패키징 규칙은 런타임 프로필이나
권한을 바꾸지 않습니다.

Core의 `bootstrap_readiness`와 Operator의 `runtime_model_scope_projection`은 런타임 프로필과 무관하게 자체 상태를 조립합니다. 수집원 범위, 가용성, 타입 지정 모델 하위 관측은 [운영 계약](../operations/operating-and-verification-ko.md#로컬-수집원-연결)을 따르며 모델 하위 관측은 전체 어댑터 Healthy를 입증하지 않습니다. 내부 모듈 소유권이나 런타임 선택은 누락된 수집원, 신원, 준비 상태, 승인 또는 실행 권한을 제공하지 않습니다. 로컬 검사는 배포 환경의 경보 및 훈련 수락이 아닙니다.

Core와 카나리를 선택하면 AKS는 `FDAI_CANARY_OBSERVER_NAMESPACE`와 `FDAI_CANARY_OBSERVER_CRONJOB`을 정확한 네임스페이스와 `canary` CronJob에 연결하며 값이 충돌하면 계획을 중단합니다. 네임스페이스 내부 Role은 지정한 CronJob의 `get`과 Job의 `list`만 허용하고 Secret 조회나 변경은 허용하지 않습니다. 명시적인 `Etc/UTC`는 보호된 카나리 템플릿 다이제스트에 포함하며 다른 Job은 바꾸지 않습니다. 독립적인 Kubernetes 1.32 이상 메타데이터와 완전한 정본 순서는 [수집원 및 검토 계약](../operations/operating-and-verification-ko.md#독립적으로-관측한-aks-결과)을 따릅니다. 검증하지 못한 관측은 이전 성공을 재사용하지 못하며 구성하지 않은 수집원과 검증하지 못한 Container Apps 관측은 사용 불가로 유지합니다. 진단 그래프 사실, 작업 권한이나 설치 수락을 만들지 않습니다.

두 프로파일은 인증된 인스턴스 인덱스 접수와 제한된 Core 조정 작업도 동일하게 사용합니다. 관리되는 임베딩 식별자가 있어야 어댑터를 구성하며 캐시 후보는 현재 그래프의 인가 검증을 대체하지 않습니다. 자격을 검증하지 않은 의미 순위 검색은 계속 닫아 둡니다. 정확한 ID를 조회할 수 있다는 사실만으로 AKS 진단 근거, 프로바이더 상태 또는 배포 준비를 입증할 수 없습니다.
두 프로파일 모두 정적 Key Vault 시크릿 이름과 버전 없는 증적 서명 시크릿 참조를 선언된 리소스 이름에서 파생합니다. 프로바이더 계산 속성은 계속 리소스 소유권의 권위 근거이지만, 변경 없는 새로 고침 계획이 적용 시점의 알 수 없는 값에 의존하게 만들지는 않습니다.
준비와 퇴역 세대 정리는 기존 배포 전체 ResourceLock 프로바이더와 principal 범위의 변환 키를 공유합니다. 잠금 대기도 최초 준비 기한에 포함하며 두 프로파일 모두 공유 저장소 쓰기에 복제본별 독립 잠금을 대신 사용할 수 없습니다.
인증된 인덱스 접수는 서비스 소유의 5분 유효 증적을 영속화하므로 다른 작업자 복제본도 동일한 principal, 역할, 그룹 및 목적을 확인할 수 있습니다. 원본을 읽을 때마다 범위를 다시 계산하고 증적 유효기간을 검증하며 만료 증적은 작업을 허용하지 않습니다. 활성 로컬 접수는 프로세스당 8개로 제한하고 2초 접수 잠금에 영속화를 포함하되 증적 유효기간을 연장하지 않습니다. Operator 감사 조회는 두 플랫폼 모두 같은 읽기 전용 Graph 디렉터리 계약(로컬은 Azure CLI, 배포는 관리 ID)으로 사람 subject id의 표시 이름을 조회 시점에 덧붙이며, 디렉터리가 없거나 실패하면 기록된 subject id를 그대로 둡니다. Core는 같은 알림 구성에서 두 플랫폼 모두 권한 없는 `console-inbox` A2 알림 채널을 바인딩하며(`FDAI_CONSOLE_INBOX=0`으로 제거), Operator는 그 레코드를 `GET /notifications/inbox`로 제공합니다.
원본이 변경됐을 때 보존된 롤백 세대가 8개이면 조정기는 현재 세대 무효화 전에 가장 오래된 비활성 세대의 감사된 퇴역을 요청합니다. 보존 상한을 늘리거나 활성 세대를 직접 삭제하지 않습니다. 과거 AKS 조정은 컨테이너 환경 변수를 Terraform 리스트 순서가 아니라 이름과 바인딩으로 비교하며, 어떤 값이 다른 변수를 보간하면 순서를 유효한 차이로 유지합니다. 시크릿 참조의 명시적 거짓 `optional`은 미설정과 동일하게 취급하며, 쿠버네티스도 같습니다. 워크로드 SecretProviderClass도 같은 이유로 바인딩 기준으로 비교합니다. 이 비교는 실효 object를 사용하므로 기록된 manifest가 클러스터를 따라잡아도 제거되는 것이 없고, object를 알 수 없으면 안전하게 차단합니다.

공유 Operator 발신함 구성은 두 플랫폼에서 같은 테스트 맥락 작업을 사용합니다.
facade로 import를 모아도 AKS 관측, Cost Governance 활성화, 배포 권한은 생기지 않습니다. 두 런타임 모두 기존 인벤토리 조정기에서 같은 [제한된 변환 복구](../interfaces/recorded-resource-state-ko.md#제한된-자동-복구)를 사용합니다. 복구는 공급자 범위나 인프라를 바꾸지 않으며, 릴리스 불일치는 자동 배포나 접근 제한 우회가 아니라 배포 검토로 처리합니다. 검토 후에도 운영자가 명시적으로 요청한 전체 조정만 재현할 수 없는 pending generation을 보존하고 현재 release에서 새로운 근거를 수집할 수 있으며 반복 복구는 계속 차단됩니다.
구독 발견이 Observer 배포 제안을 만들면 Inventory Job은 다른 운영 알림과 같은 런타임 알림
라우터 및 채널별 영속 전달 저장소를 사용합니다. 이 알림은 정보 제공 전용이며 런타임의
ChatOps 바인딩을 그대로 사용합니다. 런타임 선택을 바꾸거나 Observer를 배포하거나 계획을
승인하거나 실행 권한을 부여하지 않습니다.

호스트의 읽기 전용 `verify-source-runtime`은 고정된 소스·런타임 내용만 확인하며 런타임·DB 배치,
노드 크기·비용·호스트 신원·정확한 계획 승인은 검증하지 않습니다. 이 근거는 프로파일에 연결된
계획을 대신할 수 없습니다. 지원 자료 설치에는 검증된 경로를 명시적으로 전달하며 소스 자료가
없다고 kit를 자동 선택하지 않습니다. [소스 경계](installable-deployment-cli-ko.md#명시적-소스-복구)를 참고하세요.
단일 명령 소스 배포는 두 AKS 데이터베이스 배치인 `postgres-flex`와 `postgres-aks`를 모두 받아들이고
Container Apps는 거부합니다. 이 배포가 standalone 애플리케이션 순서에 도달해도 런타임 프로파일은 바뀌지
않습니다. managed host는 서명된 키트 아카이브 대신 검증된 소스 전송 아카이브를 받고, 그
스냅샷에서 `fdaictl`을 설치하며, 스냅샷의 Terraform 루트와 마이그레이션 지원을 사용합니다.
공급자는 커밋된 lock 파일 기준으로 공개 레지스트리에서 직접 해석합니다. 이미지 참조는 배포
레지스트리 빌드 단계가 끝난 뒤 다시 읽은 다이제스트로만 런타임 프로파일에 들어갑니다.
관찰 우선 프로파일은 외부 Operator와 문서 수집 Service를 만들지 않으므로 브라우저 gateway를
비활성화합니다. Console add-on을 선택하면 이 두 브라우저 대상 워크로드와 함께 gateway를
활성화합니다.
archive 컨테이너 형식은 불변 소스 스냅샷의 수신기를 따릅니다. 현재 수신기는 gzip을 사용하고,
보존된 이전 수신기는 기존 tar 형식을 유지합니다. 런타임 선택, 호스트 상태 또는 재시도 시점이
이 형식을 암묵적으로 바꿀 수 없습니다.
AKS 초기 인벤토리는 실패한 content-addressed Job checkpoint를 보존합니다. 이후 invocation은
같은 보호된 template과 identity binding으로 재시도를 정확히 한 번 실행할 수 있습니다. 두 번째
실패 또는 모호한 최종 증적이 있으면 추가 자동 시도 없이 중단합니다.
초기 경로는 수집, 승격, 독립 closure가 끝날 때까지 인벤토리 advisory lock을 유지합니다. 조정기에
진입할 때 이 lock을 이미 보유했다고 표시하므로 `.retry1`은 같은 lock을 다시 획득하거나 두 번째
세대를 시작하지 않고 정확한 미완료 수집을 재개할 수 있습니다.
Foundation에 정확한 복구가 필요했다면 검증된 상태 인계가 같은 순서로 들어갑니다. 복구 checkout은
현재 복구 코드만 제공하며, 런타임 산출물은 원래 소스 스냅샷에 계속 고정되고 복구는 선택된
런타임 프로파일을 바꿀 수 없습니다.
호스트 준비는 호스트 하위 명령을 정확히 하나만 실행합니다. 서명된 키트에는 `prepare --kit`,
소스 스냅샷에는 `prepare-source`를 사용합니다. 거부된 명령은 호스트가 이유를 기록하기 전에
실패하므로, 집중 테스트가 두 모드 모두에서 조정기가 보내는 명령을 호스트 자체 파서로 해석합니다.
두 프로파일 모두 읽기 측 리소스 계산을 위해 Core의 잠긴 Kubernetes 수량 도구를 패키징합니다. 이 의존성은 런타임을 선택하거나 Kubernetes 접근을 허용하거나 노드 적합성을 입증하거나 Cost Governance를 활성화하지 않습니다. 독립 배포 CLI는 별도 의존성 집합을 유지합니다. 런타임 Dockerfile의 Alpine 패키지 고정값 갱신은 패키지 유지보수일 뿐이며 런타임 프로파일, 배포 권한, 프로바이더 접근 또는 제품 추가 기능 선택을 바꾸지 않습니다.
소스에서 빌드하는 세 OPA binary는 Go의 실험적 JSON v2 encoder도 비활성화합니다. 검토된 OPA
AST JSON 계약은 v1 encoder에 의존합니다. JSON v2를 활성화하면 AST 객체가 정리된 소스 문자열로
바뀌어 카탈로그 변환을 차단합니다. 이 빌드 설정은 Rego 의미나 런타임 권한을 바꾸지 않습니다.

배포 CLI에는 향후 Hub 관리형 Lifecycle Plan을 위한 순수 shadow 전용 검사가 포함됩니다. 이
검사는 이미 해석된 입력에 대해 로컬 Plan 접수와 차단 제약을 평가하지만, Hub를 폴링하거나
매니페스트를 렌더링하거나 Terraform을 적용하거나 증적을 서명하거나 수명 주기 권한을 부여하지
않습니다.

> **현재 Rust 런타임(2026-12-27):** 승인 프로필을 읽는 서비스가 없으며 Terraform이 이 값을 거부합니다.
> 다음 문단은 목표 설계입니다.

단독 운영자 프로덕션 승인은 런타임 플랫폼 프로필이 아니라 배포가 선택하는 승인 프로필입니다.
Core는 `FDAI_APPROVAL_PROFILE_JSON` 또는 `FDAI_APPROVAL_PROFILE_PATH`에서 불변
`ApprovalProfileRevision` 하나를 로드할 수 있습니다. 같은 개정은 ControlLoop, HIL 재개,
Pantheon 조립이 공유합니다. 이 프로필은 전권 개발 프로필과 함께 사용할 수 없으며, 형식이
잘못됐거나 아직 유효하지 않거나 콘텐츠 주소 지정 다이제스트가 맞지 않으면 안전하게 차단됩니다.
이 프로필은 지정된 운영자의 승인 정족수만 줄이며 런타임 선택, 위험 등급, A4 차단, 실행 신원,
효과 검증은 바꾸지 않습니다.

선택된 제품 프로필은 또 다른 런타임 독립 축입니다. 로컬, AKS, Container Apps 프로필은 모두 같은
canonical 제품 프로필 JSON을 사용합니다. Terraform 루트는 그 `product_profile_json`을 변경 없이
Core와 Operator 모두에 전달합니다. Core 전용 편의 입력은 Operator 시작 전에 그 JSON으로 먼저
해결해야 합니다. `policy-administration` 선택은 Operator 정책 경로와 Mimir 정책 관리 구독만
바인딩하며 런타임 플랫폼, Cost Governance 패키지 활성화 또는 실행 신원을 바꾸지 않습니다. Terraform이
내보낼 수 없는 정책 서명 Key Vault 키, 그 crypto 역할 부여, Core 서명 환경도 프로비저닝하기
전까지 `product_profile_json` 검증은 `policy-administration` 추가 기능을 거부합니다.

전역 kill switch도 런타임과 독립적입니다. 로컬, AKS 및 호환되는 Container Apps 조합은 같은
서명된 Operator 요청 계약을 사용하며, Core가 공유 영속 StateStore에서 Operator 증적을 검증할
수 있을 때만 Var의 `operator.kill-switch.requests` consumer를 조건부로 바인딩합니다. 런타임
선택은 kill-switch 역할, 실행 신원 또는 효과 주장을 부여하지 않습니다. HTTP `202`와 broker
전달은 권위 있는 상태 재조회 결과를 대신할 수 없습니다.

운영자는 런타임 플랫폼과 데이터베이스 배치를 하나씩 선택합니다. `fdaictl`은 조합을 검증하고,
용량과 비용을 추정하며, 플랫폼별 프로비저닝 그래프를 컴파일하고, 각 정확한 플랜에 대한 승인을
요청합니다. 재시도는 불확실한 효과를 검증할 수 있지만 선택을 바꾸거나 불명확한 적용을 반복할 수는
없습니다. 검증 전용 복구는 apply claim에 대한 첫 번째이자 유일한 암묵적 대응입니다. 새
zero-change plan과 권위 있는 재조회가 원 claim을 종결합니다. 갱신된 exact plan이 제한된 잔여
변경을 입증하면 조정기는 원 claim을 보존하고 원 claim, 현재 state, target, source, runtime
profile, 잔여 이진 plan에 연결된 별도 residual review를 만듭니다. 한 번의 효과 전에 새 exact
`<stage>-residual-apply` 승인과 새 residual claim이 필요하며 파괴적 잔여 변경에는 두 번째 확인을
유지합니다. 새 AKS runtime은 receipt를 받기 전까지 `runtime-cluster`로 claim되므로, 그 residual review와
apply는 일반 `runtime` 기록이 아니라 보존된 `runtime-cluster` review와 claim을 읽습니다. Residual apply가 모호하면 검증을 먼저 수행하고 저장된 plan을 반복하지 않습니다.
집중 비공개 접근 단계가 수렴한 뒤 권위 있는 재계획에서 create 작업만 남았음이 입증되면 조정기는
새 residual-successor plan을 한 번만 만들 수 있습니다. 또 다른 exact 승인과 별도 successor
claim이 필요합니다. update, replace, delete, 접근 증적 누락, 모호한 successor 효과 또는 무변경이
아닌 successor 검증 결과는 자동 복구를 영구 차단합니다. 완료에는 계속 권위 있는 효과 재조회와
zero-change plan이 필요합니다. 존재하거나 symbolic link인 claim 경로는 검증된 복구 전까지 일반
재계획을 차단하며, 잘못된 보존 claim은 닫힌 상태로 실패합니다.
substrate residual 계획이 한 번뿐인 복구 기회를 사용하기 전에 managed host는 자신의 배포 신원으로
선택된 비공개 Key Vault와 문서 Data Lake를 모두 읽습니다. 제한된 기한 안에서 DNS, private-link
경로, 데이터 플레인 RBAC 전파를 기다립니다. 실패하면 residual plan이나 claim을 만들지 않으므로
이후 호출은 읽기 전용 probe만 반복할 수 있습니다.

runtime plan, apply, residual review 또는 residual apply를 진행하기 전에 Managed Host는 배포
Managed Identity로 AKS agent pool을 다시 조회합니다. `runtime` 사용자 풀이 Azure에는 이미
있지만 Terraform state에 `azurerm_kubernetes_cluster_node_pool.user` 주소가 없으면 실행은 어떤
효과도 내기 전에 `aks_node_pool_exists_outside_state`로 멈춥니다. 메시지는 해당 풀 이름을
표시하고, 제거에는 명시적인 Owner 확인이 필요하다고 설명합니다. 조정기는 그 풀을 자동으로
삭제하거나 import하지 않습니다.
애플리케이션 준비는 AKS와 substrate 효과 이후 backend network security group도 다시 조회합니다.
모호한 애플리케이션 apply가 빈 `backend_nsg_id`를 보존했고 권위 있는 재조회에서 그 값 하나만
새로 확인되면 managed host는 로컬 Terraform 변수를 바꾸기 전에 별도 입력 재결속 claim과 증적을
기록합니다. 원래 claim과 residual claim은 불변으로 유지됩니다. 새 residual successor만
재결속된 입력을 사용할 수 있습니다. 새 exact destructive 확인이 successor plan을
승인하면 같은 애플리케이션 Deployment 교체 하나는 유지할 수 있습니다. 그 밖의 교체와 필드
변경은 계속 차단됩니다.
부분 완료된 개발 baseline은 원래 claim, residual, successor, NSG 재결속 근거가 하나의 정확한
체인을 이루고 successor가 검토된 Core 교체와 범위가 제한된 HPA 및 gateway rule 생성만 포함할
때에만 Core 소스 업데이트를 허용할 수 있습니다. peer 서비스, 더 넓은 애플리케이션 계획, 다른
모든 서비스 업데이트에는 여전히 적용 또는 채택이 완료된 애플리케이션 증적이 필요합니다.
이 Core 전용 업데이트는 계획할 때 같은 부분 복구 허용을 다시 검증한 경우에만 교체 plan 하나를
사용할 수 있습니다. 선택된 Core Deployment만 변경 가능한 주소이며 peer Deployment, Service,
HPA, namespace와 그 밖의 모든 리소스는 범위 밖으로 유지됩니다.
그 exact Core 전용 업데이트가 claim된 뒤 수렴하지 않으면 repair 하나가 새 source commit과 image
digest로 이를 대체할 수 있습니다. repair 기록은 실패한 update digest를 결속하고 선택된
Deployment의 새 plan과 승인을 요구하며, repair 자체는 다시 대체할 수 없습니다. peer 서비스와 더
넓은 애플리케이션 복구는 계속 차단됩니다.
소스 이미지 import는 같은 이미지에 대해 기존 고정 claim을 유지합니다. 해당 import에 증적이
생긴 뒤 다른 source commit과 image digest에는 digest-qualified claim과 증적을 부여합니다. 따라서
완료된 Core 업데이트가 이후 exact repair를 차단하거나 그 권한으로 잘못 해석되지 않습니다.

| 축 | 지원 값 | 기본값 | 의미 |
|----|---------|--------|------|
| 런타임 플랫폼 | `aks`, `container-apps` | `aks` | FDAI 서비스와 예약 작업을 호스팅합니다. Container Apps는 신규 계획에서 호환 용도로만 사용합니다. |
| 데이터베이스 배치 | `postgres-flex`, `postgres-aks` | `postgres-flex` | Azure Database for PostgreSQL Flexible Server 또는 AKS 내부 PostgreSQL 클러스터를 사용합니다. |
| 제품 표면 | `observation-first`와 명시적으로 선택한 추가 기능 | `observation-first` | 헤드리스 인벤토리, 텔레메트리, 학습, 예측, 재생, 드리프트 및 자문 근거를 시작합니다. |
| 선택적 추가 기능 | `read-only-console`, `notifications`, `governed-execution`, `enterprise-identity-governance`, `policy-administration`(`read-only-console`과 `enterprise-identity-governance` 필요) | 없음 | 선택은 사용 가능성, 활성화, 인가 또는 실행 권한을 의미하지 않습니다. |

`postgres-aks`는 `runtime_platform=aks`일 때만 사용할 수 있습니다. 클러스터 내부 프로파일이
영역 손실, 백업, 특정 시점 복구, 업그레이드에 대한 독립 근거를 확보할 때까지 프로덕션에서는
`postgres-flex`를 사용합니다.

배포가 범위가 제한된 시계열을 연결하면 모든 제품 표면은 같은 인과 근거 경로를 사용합니다.
이 경로는 런타임 온톨로지 저장소 위의 Forseti `CausalHypothesis` 투영과 Thor ActionRun 영수증
확인기로 구성됩니다. 인과 개정은 자문 근거로만 남으며 추가 기능을 선택하거나 승인을 충족하거나
자율성을 높이지 않습니다.

런타임, 데이터베이스, 환경, 포크 상태 및 패키지 존재 여부는 제품 추가 기능을 선택하지 않습니다. 공유 불변 프로필은 명시적 선택과 `authority_granted: false`만 포함합니다. 제품 프로필 이전에 만든 런타임 기록은 원래 추가 기능 네 개를 명시적으로 선택한 레거시 선택과만 일치하므로, 이후 추가된 기능이 이 일치 여부를 바꾸지 않습니다.
기본값은 Graph, 승인, enforce 승격, 롤백 또는 권한 있는 실행기 바인딩을 조립하지 않으며, 선택했지만 불완전한 추가 기능은 안전하게 차단됩니다. `read-only-console`과 `governed-execution`은 `enterprise-identity-governance`를 요구하고, 모든 런타임은 컴파일된 프로필을 자신의 워크로드까지 전달하므로 조립이 선택과 어긋나지 않습니다. Console 관리형 담당 체계는 `enterprise-identity-governance`에 속하므로 `governed-execution` 없이 시작하며, GitOps 게시는 계속 `governed-execution`을 요구합니다. full-authority 개발 프로필은 정확한 폐기 가능 범위를 위한 별도의 선택적 권한 입력이며 이 제품 축에서 상속되지 않습니다. 선택적 dev operations gateway는 인증을 사용하므로 명시적인 Operator API audience가 필요하며 없으면 계획을 거부합니다. 구독 태그 pilot은 독립 Executor의 변경 신원으로 실행하고 별도 Core reader로 효과를 관찰합니다. 이 작업은 항상 shadow로 시작하며 승인 전에 프로필의 정확한 구독 범위를 요구합니다. `governed-execution`을 선택하면 Core는 `FDAI_CATALOG_FRESHNESS_METADATA_URL`과 고정된 `FDAI_CATALOG_FRESHNESS_ROOT_KEY_IDS`로 설치 측 카탈로그 최신성도 선택할 수 있습니다. 그러면 Core가 Release Hub의 공개 서명 메타데이터를 직접 검증하고, 그 메타데이터가 만료되었거나 검증되지 않은 동안 운영자 재정의 승격을 `shadow` 모드로 되돌립니다. 이 기능은 권한을 낮추기만 하고 추가 기능을 선택하지 않으며, 설정하지 않으면 Core는 바뀌지 않습니다. [Lifecycle Release와 채널](lifecycle-releases-and-channels-ko.md#카탈로그-무결성)을 참조하세요.
source AKS와 Container Apps 배포는 검토된 동일 개발 프로필과 프로필에서 도출한 실행기
principal을 Core에 전달합니다. 두 값은 함께 선택하거나 모두 선택하지 않습니다. 배포는 plan
전에 대상과 source 개정을 검증하고, 런타임 시작 시 현재 유효기간과 정확한 실행기 일치를
다시 검증합니다.
Azure 관찰의 필수 역할은 범위가 제한된 `Reader` 하나뿐입니다. Azure Monitor, Log Analytics, Cost Management, AKS 또는 근거 저장소 출처를 명시적으로 선택하면 각 출처의 최소 읽기 역할을 파생합니다.
역할을 직접 선택하거나 묶어서 부여할 수 없으며 접근이 없으면 지원되지 않음으로 보고합니다. 기본 프로필은 Azure Policy 할당을 요구하지 않고 `Reader`로 볼 수 있는 리소스 메타데이터만 평가하며
쓰기, `User Access Administrator` 또는 Microsoft Graph 권한을 부여하지 않습니다. 인벤토리/관찰 실제 근거는 #341이 2026-09-28에 not planned로 닫힌 뒤에도 Phase 1 ledger의 남은 작업으로 유지되며, GitOps 쓰기 근거는 선택 사항입니다.

## 운영자 계약

공개 명령은 소스 설치와 서명된 산출물 offline 설치를 지원합니다. 신규 설치에서 런타임을
생략하면 AKS를 선택합니다.

```bash
fdaictl provision azure --source /path/to/fdai \
  --runtime aks \
  --database postgres-flex

fdaictl provision azure \
  --offline-kit /media/fdai/fdai-deployment-kit.tar.gz \
  --runtime aks \
  --database postgres-aks \
  --system-nodes 3 \
  --user-nodes 4
```

명령은 변경을 일으키는 각 플랜 경계에서 대화형 승인을 유지합니다. 런타임 또는 데이터베이스 선택은 작업 권한을 부여하거나 선택된 환경을
바꾸거나 적용 모드를 활성화하지 않습니다. 설치 후 Console은 환경 준비 상태와 읽기 전용 배포 실행 근거를 설정 > 환경 및 배포에서 함께
제공합니다. 준비 상태 보기가 기본이며 배포 근거는 별도 탭에서 확인합니다. 두 보기 모두 `fdaictl`을 시작하거나 재시도하지 않고 Terraform을
실행하거나 배포 권한을 획득하지 않습니다. 기존 `/onboarding`과 `/provisioning` 경로는 호환 진입점으로 유지합니다.

### AKS 브라우저 접근

기본 AKS 프로파일은 다음 브라우저 경로를 사용합니다.

```text
브라우저 -> Static Web Apps -> API Management -> AKS LoadBalancer Service -> Pod
```

Static Web Apps는 미리 빌드된 Console을 호스팅합니다. API Management(APIM)는 공용 HTTPS API
경계를 제공합니다. Operator API는 APIM origin root에서 라우팅하고 Document Ingestion은
`/ingestion`에서 라우팅합니다. Console은 수집 API를 절대 경로로 호출하므로 게이트웨이는 준비 상태
프로브를 제외한 모든 수집 경로에서 `/ingestion` 접두사를 유지하고, 루트 수준 `/documents` 경로를 수집
백엔드로 보냅니다. 회귀 테스트가 게이트웨이를 수집 서비스의 경로와 비교합니다. API Management는 같은 서비스에 대한 쓰기가 겹치면 `412`로 응답하므로 두 정책은 API와 오퍼레이션 뒤에 하나씩 순서대로 기록합니다. Kubernetes Service는 포트 80에서 요청을 받고 기존 컨테이너
포트로 전달합니다. 워크로드 상태는 Service backend 주소를 사용하므로 APIM도 소유합니다. 공유
기반은 이 경로에 Azure Front Door를 만들지 않습니다.
APIM 태그는 안정적인 워크로드 레이블에서 Azure에 안전한 이름으로 파생됩니다. 예를 들어 Azure 태그
이름은 `/`를 허용하지 않으므로 `fdai.io/source-commit`은 `fdai:source-commit`이 됩니다.

별도 `infra/development-console-gateway` 루트는 기존 HTTPS 개발 백엔드의 상태를 가져오지 않고
같은 Static Web App 및 APIM 모듈에 연결할 수 있습니다. 전용 backend key에서 이 두 브라우저 경계
리소스만 소유하고 게시, 상태 확인, 인증되지 않은 요청 확인에 사용할 정확한 URL을 출력합니다.
Console 바이트를 게시하거나 Entra 등록을 갱신하지 않으며, 두 백엔드를 소유하거나 실행기 ID를 받지
않습니다.

APIM은 Microsoft Entra 인증을 대체하지 않습니다. APIM 정책은 CORS를 정확한 Static Web App
origin으로 제한하고, preflight와 상태 확인을 제외한 모든 요청의 tenant 및 API 클라이언트 audience를
검증합니다. API도 token issuer, audience, lifetime 및 App Role을 독립적으로 계속 검증합니다.
audience는 v2 액세스 토큰에 담기는 `fdai-api` 애플리케이션(클라이언트) ID이며, 모든 Terraform
루트는 `api://` App ID URI 형식을 거부합니다. 이 이전 형식으로 기록된 Entra
영수증은 나머지가 현재 readback과 일치할 때만 업그레이드되며, 서비스 배포와 live 복구는 저장된
`api://<client-id>` 서비스 audience를 클라이언트 ID로 정규화합니다. 공유 네트워크 모듈은
기반(substrate) 단계에서 Terraform이 관리하는 네트워크 보안
그룹(`nsg-aks`)을 생성해 `snet-aks`에 연결하므로, 설치가 끝난 뒤 테넌트 정책 자동화가 규칙이 비어 있는
비관리형 NSG를 새로 연결하지 않으며, 워크로드 단계는 브라우저 게이트웨이를 활성화할 때 연결된 서브넷
NSG를 필수로 요구합니다. `AllowBrowserGatewayBackends` 규칙은 인바운드 TCP 포트 80의 출발지를
`Internet` 대신 `AzureCloud` 서비스 태그로 제한하고 목적지를 두 공용 Service 프런트엔드 주소로만
한정합니다. 보안상 절충점: APIM Consumption은 VNet 통합, 고정 송신 IP, `ApiManagement` 서비스
태그를 지원하지 않으므로 비 Azure 인터넷 출발지를 차단하면서 게이트웨이 경로를 수용할 수 있는 가장 좁은
범위가 `AzureCloud` 서비스 태그이며, 백엔드 API는 인증되지 않은 요청을 `401`로 거부하고 Microsoft
Entra JWT, App Role, 정확한 origin CORS를 계속 강제합니다. 검증 단계에서는 관리형 호스트가
Console을 게시하기 전에 실제 AKS 서브넷 NSG가 브라우저 게이트웨이 바인딩과 일치하는지 확인합니다.

승인된 애플리케이션 플랜이 수렴하면 `fdaictl provision azure`는 각 Terraform 상태에서 SWA와
APIM 연결을 읽고, 기존 Entra SPA 등록에 정확한 SWA redirect를 추가한 뒤, 서명된 키트의 미리
빌드된 Console을 게시합니다. 테넌트 프로비저닝에서는 npm build를 실행하지 않습니다. 완료로
판단하려면 원격 산출물 hash, SPA route fallback, 두 API 상태 확인, 정확한 origin의 authorization
preflight, `/audit`의 인증되지 않은 요청에 대한 `401`, 구성한 Console origin으로 돌아오는 Entra
redirect를 모두 확인해야 합니다. Static Web Apps는 배포 직후 잠시 이전 바이트나 `404`를 반환할 수 있으므로, 게시한 각 파일은 최대 60회 시도 또는 5분인 하나의 제한된 재조회 창 안에서 정확한 로컬 digest에 도달해야 합니다. 실패하면 게시 스크립트의 고정 사유만 보고하며, 가변적인 endpoint 진단은 보고하지 않습니다.
구성하거나 게시하기 전에 조정기는 남아 있는 `console-publish` 추출 디렉터리를 제거하고,
방금 digest를 검증한 아카이브를 새로 추출합니다. 해당 경로가 심볼릭 링크이거나 디렉터리가 아니거나
다른 사용자가 소유한 디렉터리이면 링크를 따라가지 않고 게시를 중단합니다.
기존 개발 Container Apps 설치는 `fdaictl provision console-update`를 통해 정적 Console만
갱신할 수 있습니다. 산출물 생성은 보호된 소스를 사용하는 별도 단계로 유지합니다. 갱신 계획은
후보 하나, 별도의 롤백 산출물 하나, 기존 Static Web App 대상 및 20분 만료를 함께 결속합니다.
apply 실행 자체가 명시적 코딩 세션 승인이고 두 번째 질문 없이 정확한 계획 digest를 내부적으로 결속한 뒤 게시 전에 실행 전 기록을 씁니다. 기록된 실행은 만료 후에도 현재 검증된 게시기로 결과와 롤백을 먼저 확인하고 필요한 경우에만 롤백을 게시합니다.
기존 실행 전 기록이 있으면 결과만 확인하고, 게시 또는 결과 확인이 실패하면 검증된 롤백을
복원합니다. 이 호환성 경로는 런타임 선택, 서비스 이미지, Terraform 상태, 데이터베이스 상태 또는
배포 준비 상태를 변경하지 않습니다.
정적 readback은 Static Web Apps가 공개하는 파일만 hash로 확인하며, 호스트가 소비하는 구성은
필수 로컬 입력으로 유지합니다. 새로 미리 빌드한 후보는 허용 목록에 있는 Manual Studio 콘텐츠를
포함하고 공유 메타데이터를 Console과 같은 출처의 정확한 `/manuals` 경로에 결속합니다. Manual
Studio를 포함하지 않은 기존 롤백 산출물도 계속 읽을 수 있습니다. 롤백 종료는 해당 정적 byte를 API 상태와 독립적으로 검증하고,
생략한 서비스 검사를 확인하지 못한 것으로 기록하며, 검증된 비공개 시도 디렉터리만 재사용합니다.
후보 성공은 위의 전체 산출물, API, 권한 부여 및 Entra 검사를 계속 요구합니다.

### 기본값 및 검증

| 설정 | 검증 | 권장 값 |
|------|------|---------|
| AKS 시스템 노드 | 최소 2개입니다. 프로덕션은 최소 3개입니다. | 3 |
| AKS 사용자 노드 | 최소 3개입니다. | `postgres-flex` 사용 시 3 |
| `postgres-aks` 사용 시 AKS 사용자 노드 | 최소 4개입니다. | 비프로덕션 소형 구성에서 4 |
| 시스템 노드 SKU | 최소 4 vCPU와 4 GB 메모리이며 선택한 지역과 구독에서 사용 가능해야 합니다. | `Standard_D4ds_v4` |
| 사용자 노드 SKU | 지역과 구독에서 사용 가능해야 합니다. | `Standard_D4ds_v4` |
| PostgreSQL Flexible Server SKU(`--database-sku`) | `postgres-flex`에서만 사용합니다. `B_Standard_B1ms`, `B_Standard_B2s`, `B_Standard_B2ms`, `GP_Standard_D2ds_v5`, `GP_Standard_D4ds_v5`, `GP_Standard_D4ads_v5` 중 하나여야 합니다. | 지정하지 않으면 지역 카탈로그의 General Purpose 기본값인 `GP_Standard_D4ads_v5`를 유지합니다. |
| 가용성 영역 | 요청한 각 영역을 두 SKU에서 모두 사용할 수 있어야 합니다. | 프로덕션에서 3개 영역 |

데이터베이스 크기는 선택한 경우에만 런타임 프로파일에 들어갑니다. 따라서 지정하지 않으면 기존
프로파일 매핑, 다이제스트, 초기 서버가 그대로 유지됩니다. Burstable 서버는 CPU 크레딧을 모두 쓰면
vCore 하나의 일부 성능으로만 동작합니다. 모든 기본 서비스와 매분 실행되는 inventory 및 analyzer
Job을 갖춘 개발용 AKS 설치는 `B_Standard_B1ms` 서버의 크레딧을 약 한 시간 만에 소진했고, 이후 모든
서비스가 PostgreSQL 시간 초과로 실패했습니다. 컴퓨팅 비용 검토는 여전히 데이터베이스를 제외하므로,
더 큰 크기는 운영자가 명시적으로 내리는 비용 선택입니다.

노드 수 하한은 프로파일의 구조적 지원 여부만 증명합니다. 프로덕션 플랜은 AKS 예약 용량과
노드별 DaemonSet 요청량을 반영한 워크로드 용량도 평가합니다.

$$
(N - 1) \times C_{allocatable}
\ge 1.2 \times (C_{services} + C_{jobs} + C_{database}) + C_{daemonsets}
$$

메모리에도 같은 부등식을 적용합니다. 어느 한쪽이라도 충족하지 못하면 Terraform 플랜 전에
프로파일이 차단됩니다. 오류에는 테넌트 데이터를 노출하지 않고 요청량과 할당 가능량을 표시합니다.

## 상태 소유권

초기 수집과 반복 수집은 모두 원본 정책의 페이지 및 동시성 제한을 적용합니다. 스냅샷 정책은
현재 변환 용량과 일치하도록 Resource 50,000개 또는 관계 200,000개를 넘을 수 없습니다.
ARM 페이지 수집은 정책의 레코드 및 누적 응답 바이트 제한도 적용합니다.

초기 인벤토리 실행과 반복 실행에는 같은 변환 한도를 적용합니다. 한도를 넘은 후보는 이전 활성 세대를 유지하며, 불완전한 관측으로는 리소스 삭제를 확정할 수 없습니다. 두 경로 모두 영속 청크 쓰기를 전달하고 기존 실행 잠금 아래에서 정확한 문맥의 미완료 후보를 복구합니다. 복구는 연속 토큰을 신뢰하지 않고 공급자 전체 읽기를 반복하며, 원래 관측 시각을 보존하고 봉인과 승격 전에 새 관계 및 최종 커버리지 검증을 요구합니다. 보존된 식별자가 바뀌거나 누락되면 해당 후보를 차단합니다. 원본 누적과 보강 결과는 각각 정규 레코드 16 MiB 상한을 유지합니다. 전용 Linux 진입점은 수집, 보강 및 게시 전체에 OS 주소 공간 2048 MiB 한도를 적용합니다. `FDAI_INVENTORY_MEMORY_LIMIT_MIB`는 256-4096 MiB를 허용하지만 더 낮은 기존 한도를 높일 수 없으며, 시작 시 여유 공간이 부족하면 수집 전에 차단합니다. DB 메모리와 임베드된 호출은 별도 소유 범위이며 읽기, 배포 또는 실행 권한은 바뀌지 않습니다. 로컬 실행기만 `FDAI_INVENTORY_OPERATOR_GRAPH_PROJECTION`을 켜므로, 활성 스냅샷이나 그 신선도가 바뀔 때 반복 루프가 Console 인벤토리 그래프 투영을 다시 씁니다. 연결된 배포는 이 값을 설정하지 않으므로 Architecture 화면은 그래프가 연결되지 않았다고 보고합니다.

`FDAI_ONTOLOGY_TYPED_SELECTION_SHADOW=enabled`를 설정하면 Core가 합의 게이트를 거친 타입 인스턴스 선택을 `shadow` 모드로 관찰합니다. 이 설정은 `config/ontology-typed-selection-shadow.json`에 고정된 검증 제안기만 결속하고, 지속형 시간당 할당량 안에서 관찰하는 후보 질의마다 모델 호출을 최대 두 번 추가하며, 답변을 바꾸지 않습니다. 운영자가 범위가 제한된 관찰 구간을 위해 직접 켜기 전까지 배포는 이 값을 설정하지 않습니다. 관련 프로토콜은 [온톨로지 조회 커버리지 설계](../interfaces/ontology-query-coverage-implementation-plan-ko.md#런타임-타입-인스턴스-선택)가 소유합니다.
전체 기한에는 보강, 승격, 알림도 포함합니다. 취소 정리에도 기한을 두어 후보가 무기한 수집 상태로 남지 않도록 합니다.
두 프로파일 모두 그래프 커밋 전에 관측 내용에 결속된 전달 표식을 저장하고, 그래프 완료 워터마크와 독립적으로 대기 중인 Resource Event를 복구합니다. 전달은 실행 권한을 부여하지 않습니다.

두 런타임 프로파일의 연결된 배포는 정확한 Azure Marketplace Ubuntu 버전으로 Managed Host를
부팅하고 Foundation 단계에서 체크섬으로 고정된 도구 체인을 설치합니다. 전용 Managed Host
이미지를 만들거나 요구하지 않습니다. 초기 구성 산출물을 내려받을 수 없는 아티팩트 오프라인 배포는 별도로 검증된 사전 준비 호스트 이미지를 선택할 수 있습니다.
완전 키트 생성은 Managed Host 인터프리터와 일치하는 CPython 3.12를 대상으로 하며, wheel ABI 일치는 계속 정확해야 하고 glibc 호환성은 키트에 기록된 최소값부터 같은 glibc 계열의 새 버전 방향으로만 허용합니다.
Managed Host는 인덱스 접근을 비활성화하고 정확한 해시를 요구한 상태에서 키트의 서명된 통합 requirements lock으로 마이그레이션 및 인벤토리 지원 패키지를 설치하며, 검증된 로컬 wheel 디렉터리만 검색 위치로 노출하고 중복 wheel 복사본을 별도의 직접 요구 사항으로 전달하지 않습니다.
완료하려면 의존성 검사, 소유 패키지 버전 재조회, 키트 매니페스트·인벤토리·requirements·전체 패키지 재조회에 연결된 영수증이 필요하며, 해당 영수증이 없는 부분 환경은 재개 가능한 성공이 아닙니다.
전용 `runtime_support_installation.py` 소유자가 이 계약을 적용하며, standalone host 조정은 이미 허용된 산출물 루트와 서명된 키트 매니페스트 바인딩만 전달합니다.
Managed Host는 Azure CLI 작업을 위해 선택된 user-assigned Managed Identity를 Azure CLI로 검증하지만, Terraform backend와 provider 인증은 `ARM_USE_MSI=true`와 정확한 client ID를 사용해 해당 identity를 직접 사용합니다. Host는 이 바인딩을 설정하기 전에 상속된 CLI, OIDC, client secret, 인증서, 사용자 이름/암호, workload identity 및 사용자 지정 MSI endpoint 선택자를 제거합니다. 주변 환경의 인증 방식은 handoff에 연결된 실행 identity를 대체할 수 없습니다. 각 Terraform 이진 plan은 link를 따라가지 않고 열어 실행자 소유의 비어 있지 않은 단일 link 파일인지 검증하고, projection·digest binding·승인·apply 전에 mode `0600`으로 봉인합니다.
등록과 모든 후속 애플리케이션 전송은 VM에 연결된 같은 `fdai-genesis-*` SSH host-key alias와 검증된 known-hosts 파일을 재사용합니다. 런타임 선택은 두 번째 alias나 최초 접촉 신뢰를 허용하지 않습니다.
런타임 프로필 검증은 애플리케이션 단계 결과 11개보다 먼저 이 공유 alias를 실행하므로
전송 협력자 변경이 단계별 실패 계약을 우회할 수 없습니다.
또한 전송 기한 결과 4개를 실행해 성공, 예산 만료 및 모호한 전송 경로에서 같은 alias 계약을 유지합니다. Managed Identity 환경 회귀는 뒤이은 패키징 검사 전에 프로세스 `PATH`와 인증 선택자를 복원하므로 테스트 순서가 신뢰된 `uv` 도구를 제거하거나 한 사례의 identity 모드를 다른 사례로 유출할 수 없습니다.
애플리케이션 수렴 후 Managed Host는 명시적인 `--initial` 모드로 Core 인벤토리 진입점을 호출해
반복 실행의 예정 시각 게이트만 우회합니다. 이미 인증된 배포 신원으로 전체 구독 ARG/ARM 읽기와
변경 불가 진행률 기록을 수행한 뒤 별도의 읽기 전용 종결 프로세스를 시작합니다. 반복 런타임
일정과 워크로드 신원은 바뀌지 않으며 부트스트랩 경로는 인벤토리 워크로드에 지속적인 배포
권한을 부여하지 않습니다. 표현 및 통합 계약은 이 단계를 16번째 단계로, `provisioning-events`를
세 번째 비공개 Foundation 컨테이너로 반영합니다. 이전 추가 필드 방식의 증적 테스트 대역에
`inventory_ready`가 없어도 준비 상태로 해석하지 않습니다. 초기 또는 반복 검사가 완전한 승격 세대를 온톨로지에 반영하면 범위가 제한된 delivery 모듈 `inventory_ontology_observer.py`가 Resource마다 재시도에 안정적인 관측 Event 하나를 기존 컨트롤 루프 토픽에 게시하고 CLI는 조립만 담당합니다. 규칙 판단은 계속 Forseti가 소유하고 감사는 Saga가 소유합니다. 불완전한 변환 결과나 게시 실패로는 인벤토리 종결 조건을 충족하거나 실행 권한을 만들 수 없습니다.
각 반복 인벤토리 실행은 반환하기 전에 커넥터 스냅샷 상태를 명시적으로 닫고, 각 분석기
실행은 증적 및 수명 주기 저장소를 닫습니다. 런타임 완료 시 이러한 비동기 StateStore
리소스 해제를 가비지 컬렉션에 의존하지 않습니다.

AKS에서 Managed Host는 정확히 배포된 inventory CronJob에서 내용 주소 방식 Job 하나를
파생하고 `inventory-job` ServiceAccount와 digest-pinned Core 이미지를 보존하며 초기 실행
진행률 identity만 전달합니다. 성공하려면 별도의 PostgreSQL 종결 읽기가 완전한 공급자
커버리지, 최종 fence, 닫힌 overlay, 완전한 자식 출처 및 정확한 active generation을
증명해야 합니다. Job 또는 종결이 없는 보존된 실행 전 기록은 다른 Job을 시작하지 않습니다.
`provisioning-events` 컨테이너는 Managed Host 전용이므로 Job은 진행률을 PostgreSQL에만 기록합니다.
배포 identity로 실행되는 호스트 측 종결 프로세스가 그 컨테이너의 진행률 체인을 완료합니다.
실제 CronJob은 보호된 템플릿 다이제스트와 일치해야 합니다. 비교 전에 API 서버나 공급자가 명시적으로
기록할 수 있는 Kubernetes 기본값 다섯 가지를 기본값일 때만 제외합니다. 대상은
`privileged: false`, `readOnlyRootFilesystem: false`, 키 참조의 `optional: false`,
`mountPropagation: None`, 빈 CSI `fsType`, `valueFrom`이 없는 빈 환경 변수 `value`입니다. 다른 값은
여전히 검토된 템플릿과 다른 것으로
판단합니다. 격리된 정확한 revision 인벤토리 네트워크 인증은 배포 인벤토리 실행이 아닙니다. 이 인증은 비공개 변환 결과, 대체 원본 전환 중 기존 세대 유지, 원본 복구를 검증하기 위해 요청한 리소스 유형의 스냅샷을 작업 소유 샌드박스 저장소에만 승격할 수 있습니다. 초기 및 반복 런타임 인벤토리는 계속 완전한 공급자 범위를 요구하며 샌드박스 증적은 관측, 배포 또는 실행 권한을 부여하지 않습니다.

선택적인 검토된 catalog-review 프로필은 중지된 AKS CronJob 하나와 inventory 이후
checkpoint를 추가합니다. 조정기는 비공개 GitHub App 프로필과 PEM만 전달하고 App의 단일
비공개 저장소와 축소된 권한을 검증하며 durable Kafka와 PostgreSQL에서 실제 Huginn,
Muninn, Norns, Mimir 및 Saga 이벤트 경로를 실행합니다. 성공하려면 정확한 head commit,
review document, base, label과 merge 또는 auto-merge가 없음을 독립적으로 읽은 열린 draft가 필요합니다. 증적은
catalog 활성화, merge, 승격 또는 관리 리소스 변경 권한을 부여하지 않습니다.
표시는 selected 또는 skipped checkpoint를 17번째 단계로 기록하며 모든 application 증적은 catalog-review digest와 state를 전달합니다.
저장소 테스트는 비밀이 아닌 PEM 경계 marker를 런타임에 조립합니다. 비밀 검사는 제거된 marker의 정확한 과거 fingerprint 하나만 무시하며 앞으로 key 형태의 source를 허용하지 않습니다.

테넌트 프로비저닝은 새 설치, 전체 프로파일 수렴, staging, production, 의존성 및 release에서 미리
빌드된 서비스와 의존성 이미지를 사용합니다. Core, Operator 및 Cost Governance 프로파일은 배포판에서 가져오는 타입 정보가 있는 공유 런타임 진단 wheel을 설치하며, 실행 위치 가드는 명시적인 로컬 개발 환경 밖에서 해당 소켓을 사용할 수 없게 유지합니다. 완전한 release에는 ClamAV와 pgvector가 포함되며
프로비저닝 도구는 Docker, Buildx, ACR Tasks, 원격 빌더 또는 VM 이미지 캡처 없이 서명, 출처,
소스 버전, 플랫폼 및 digest를 검증합니다. 복구된 Foundation이 release보다 이전 버전이면 로컬
조정기는 완전한 근거 연결을 보존하고, 관리 호스트는 기존 인계 다이제스트를 서로 다른 현재 키트
및 런타임 다이제스트에 독립적으로 결속합니다. 이 결속은 선택적 카탈로그 검토 체크포인트를 선택하거나 건너뛰거나 승인하지 않습니다. 최초 Host context는 정확한 Foundation adoption receipt digest를 영속화하고 retained-context retry마다 이를 재검증하므로, context가 자체 retry에 필요한 binding을 누락할 수 없습니다. AKS public baseline은 기본값으로 유지합니다. 권위 있는 재조회에서 정확한 기존 애플리케이션 Key Vault 또는 document storage account가 public-disabled 상태이고 Managed Host의 사용 가능한 경로가 없음을 확인하면 preparation은 대응하는 `enable_aks_key_vault_private_access` 또는 `enable_aks_document_storage_private_access` 복구 축만 선택합니다. 두 축은 검증된 runner VNet 좌표와 공유 애플리케이션-러너 peering을 요구하고 선택된 Key Vault 또는 document Blob/DFS endpoint와 DNS link만 만들며 private AKS, private PostgreSQL 또는 다른 서비스 private endpoint는 선택하지 않습니다. Residual Terraform plan은 계속 정확한 승인을 요구합니다. 선택기는 제한된 management-list JSON에서 provider가 평탄화한 값 또는 중첩 `properties.publicNetworkAccess`를 검증하고 리소스가 없으면 기본 경로를 유지하며 중복 또는 알 수 없는 shape는 닫힌 상태로 실패합니다. Blob과 DFS endpoint module은 document storage의 암묵적 dependency가 아니라 dependent이므로 명시적 substrate target입니다. 두 focused 축 중 하나라도 선택되면 별도로 승인한 `access` plan이 선택된 endpoint, DNS link, peering 및 deployer data role만 먼저 수렴합니다. 읽기 전용 Key Vault와 ADLS probe가 성공해야 일반 substrate plan이 secret, filesystem 또는 path를 만들 수 있습니다. 부분 substrate 재조회가 비공개 상태를 증명하면 retained context는 selector를 `false`에서 `true`로만 강화할 수 있고, `true`에서 `false`로 완화하는 변경은 거부됩니다. 모호한 access apply에는 다른 stage와 같은 verification-first 및 제한된 residual 규칙을 적용합니다. 범위가 제한된 예외 하나는 적격 호스트가 기존의 정상
AKS에서 `notifications` add-on은 Azure Communication Services Email 리소스, 관리형 발신 도메인, 알림 신원, 그 발신 역할에 같은 대상 지정 substrate 단계를 적용합니다. 그러면 Core는 `FDAI_EMAIL_ENDPOINT`, `FDAI_EMAIL_SENDER_ADDRESS`, `FDAI_EMAIL_RECIPIENT_ADDRESSES_JSON`, `FDAI_NOTIFICATION_MI_CLIENT_ID`를 받고, 서비스 계정은 추가 신원으로 알림 신원에 연합됩니다. 새 비밀은 만들지 않고, 전달은 정보 제공용이며, 이 add-on은 승인, 승격, 실행 권한을 주지 않습니다. 수신자 목록이 없거나 바인딩이 불완전하면 application plan이 fail closed합니다.
`dev` AKS 설치에서 서비스 하나에 `fdaictl provision source-service-update`를 실행하도록
허용합니다. 소스에서 빌드한 이미지는 release 신뢰가 아니라 운영자가 선택한 근거로 유지됩니다.
현재 사람 승인이 Managed Identity 반입과 Deployment 전용 exact 계획을 통제하며, digest와 상태
다시 읽기, 변경되지 않은 다른 서비스 및 대상별 zero change를 계속 확인해야 합니다.
계획을 만들기 전에 상태 확인 계약은 실제 관측값이 아니라 검증된 비공개 workload 변수에서
secret 기반 환경 이름을 새로 읽습니다.
검증 전용 복구는 보존된 권한 근거를 다시 쓰지 않고 같은 변수에서 메모리의 상태 확인 계약을
파생하며, finalization 전에 선택한 operation을 증적에 결속합니다.
Core에 한해서는 같은 단일 Deployment update로 검토된 개발 권한 프로필을 선택하거나 제거할 수
있습니다. 프로필 다이제스트와 source 개정을 update 신원에 결속하며, 다른 workload, 인프라 또는
제품 프로필 변경은 허용하지 않습니다. active 표시는 완전한 증적 재검증 후에만 제거합니다.

Foundation의 선택 입력 `application_workload`는 AKS 프로파일을 바꾸지 않고 새 애플리케이션
그룹 이름을 운영 리소스 이름과 분리합니다. 기존 그룹의 소유권을 부여하지는 않으며, 부분 상태
복구는 [애플리케이션 그룹 충돌 계약](installable-deployment-cli-ko.md#애플리케이션-그룹-충돌-복구)을 따릅니다.
애플리케이션 단계는 정확한 Foundation 인계 리소스 그룹 이름에서 공유 Terraform 워크로드
토큰을 가져오며, 환경, 리전 또는 워크로드 문법이 다르면 계획 전에 차단합니다.
별도 입력 `operations_public_ip_tags`는 관측된 정확한 Foundation Bastion/NAT 정책 태그만
유지하며, AKS 노드 설정을 바꾸거나 수명주기 차이를 무시하는 예외를 부여하지 않습니다.

읽기 전용 용량 사전 점검은 음수가 아닌 정수 할당량과 Azure CLI가 반환하는 정규 십진 정수
문자열을 허용합니다. 불리언, 소수, 부호나 공백이 붙은 값, 크기 한도를 넘은 표현은 계속
차단합니다. 할당량이 남아 있어도 SKU 제한, 가용 영역 누락, 지원하지 않는 아키텍처 또는
호스트 암호화 미지원 조건을 무시하지 않습니다. 대상이 바뀌면 새 검토가 필요합니다.
재개하는 설치는 자신의 AKS 풀이 이미 사용 중인 vCPU를 새 수요로 세지 않습니다. 사전 점검은 보존된
리소스 그룹에서 해당 vCPU를 되돌려 계산하며, 읽을 수 없는 그룹에는 크레딧을 주지 않습니다.

소스 실행은 초기 설정 확인 이후, Foundation 계획 이전에 [Azure Retail Prices API](https://learn.microsoft.com/en-us/rest/api/cost-management/retail-prices/azure-retail-prices)를 별도로
조회합니다. 선택한 VM SKU와 리전별로 기본 USD 시간 단위 Linux 종량제 계량기 하나만
선택합니다. Windows, Spot, Low Priority, 예약, 다른 서비스, 미래 적용일, 구간별 가격은
대신 사용할 수 없습니다. 최대 네 페이지가 하나의 제한 시간을 공유하고 응답 크기도 제한하며,
리다이렉트나 조회 실패 시 자동 재시도하지 않습니다. 컴퓨트 부분 추정치는 시스템 노드와 사용자
자동 확장 최대 노드를 월 730시간 사용하는 경우를 계산합니다. 이 부분만으로 월 한도를 넘으면
계획을 차단합니다. 그렇지 않아도 결과는 `partial`이며 Foundation, 컨트롤 플레인, 디스크,
DB, 네트워크, 레지스트리, 저장소, 모니터링, 메시지, 모델, 세금, 추가 노드 및 구축 비용은
명시적으로 제외합니다. 전체 설치 견적, 구축 비용 검증, 실제 청구 상한이나 실행 승인이 아닙니다.

런타임 선택은 같은 상태에서 한 리소스 유형을 다른 유형으로 교체하지 않습니다. 각 소유자는
별도의 backend key를 사용하므로 신규 설치는 선택한 플랫폼만 만들고, 기존 설치는 변수 하나를
바꾸는 방식으로 플랫폼을 전환할 수 없습니다.

| 소유자 | Backend key 패턴 |
|--------|------------------|
| 공유 Azure 플랫폼 및 Container Apps 기본값 | `fdai-<environment>.tfstate` |
| AKS 기반 | `fdai-<environment>-aks-cluster.tfstate` |
| AKS 워크로드 및 예약 작업 | `fdai-<environment>-aks-workloads.tfstate` |
| 클러스터 내부 PostgreSQL | `fdai-<environment>-aks-database.tfstate` |

공유 플랫폼은 Event Hubs, Key Vault, Azure Container Registry, 모니터링, 워크로드 신원, case-history 저장소 및 `postgres-flex`를 계속 소유합니다. 로컬 Bootstrap 위자드 역시 `runtime_platform`(`aks` 또는 `container-apps`)과 `database_placement`(`postgres-flex` 또는 `postgres-aks`) 선택을 제공하며 계획 수립 전에 동일한 호환성 제약을 검증합니다. 실시간 사전 점검, 리소스 공급자 조회, Bastion SSH 다중화, 소스 패키징, ACR 이미지 빌드·검증, Terraform 출력 재조회는 승인·다이제스트·효과 검증 게이트를 완화하지 않고 독립적인 읽기 및 전송 작업을 병렬화합니다.
Foundation은 구독 역할 할당을 Reader, Monitoring Reader, Cost Management Reader 역할과 서비스 주체로만 제한해 위임하며, 일치하는 Terraform 역할 할당은
`principal_type = "ServicePrincipal"`을 선언해 위임한 역할 집합을 넓히지 않고 공급자 요청이 해당 조건을 충족하게 합니다. 같은 apply에서 만드는 관리 ID에 대한 역할 할당도 모두 `principal_type = "ServicePrincipal"`을 선언하므로, Entra ID가 새 ID를 아직 복제하는 중에도 Azure가 할당을 받아들입니다. 공개 개발 경로에서는 사용자가 배포 주체가 되므로 배포 주체의 할당에는 유형을 지정하지 않으며, `test_role_assignment_principal_type.py`가 이 규칙을 강제합니다. Case-history 콘텐츠의 활성, 삭제 예정,
이전 버전 및 변경 피드 기간 기본값은 30일이며 운영 이력과 의사 결정 근거 메타데이터는 별도 일정을 유지합니다. AKS 기반 상태는 클러스터, 노드 풀, 클러스터 신원,
네트워크 연결 및 클러스터 범위 Azure 역할 할당만 소유합니다.
AKS는 공유 루트의 Key Vault 출력을 사용하고 substrate 재조회는 Terraform 상태가 소유한 `container_registry_id`가 가리키는 레지스트리를 선택하고, 이미지 참조에 사용한 workload 기반 레지스트리와 다르면 실패합니다. 대상 지정 적용이 기록하지 않은 루트 출력은 새로 고침 없는 비대상 계획에서 계획 값이 확정된 경우에만 읽으며, 확정되지 않은 값은 실패로 처리합니다. AKS substrate는 AKS 워크로드가 읽는 Console과 비용 가명 비밀도 적용하며, 선택 사항인 운영 이력 보관소는 상세 사설 네트워킹 이후에 제공합니다. 공개 AKS API 서버는 관리형 호스트의 운영 NAT 게이트웨이 주소만 허용합니다. 관리형 호스트 checkpoint는 세션 기본값과 관계없이 소유자 전용 umask로 상태를 만듭니다. 이미지 가져오기는 검증된 각 OCI 레이아웃을 대상 레지스트리 자격 증명 파일로만 복사합니다. 이름이 너무 긴 후보는
별도의 런타임 명명 규칙을 만들지 않고 결정론적 `kv-aip-<8hex>` 대체 이름을 사용합니다.
AKS를 선택하면 상세 비공개 네트워킹이 꺼져 있어도 애플리케이션 VNet, 노드 서브넷 및 API 서버
서브넷을 만듭니다. 별도의 비공개 네트워킹 입력은 AKS 서브넷 선행 조건이 아니라 서비스 비공개
엔드포인트, 허브 피어링 및 비공개 DNS를 제어합니다.
집중 문서 복구는 Foundation 소유 운영 Blob 영역 링크를 하나로 유지하고 문서 엔드포인트 A
레코드를 해당 영역에 씁니다. 애플리케이션 VNet은 애플리케이션 영역 링크를 유지하며 DFS 영역은
필요한 두 VNet에 독립적으로 연결됩니다. 문서 저장소의 Defender `StorageDataScanner` 프라이빗 링크
접근 규칙은 `local.document_storage_private_access`를 따르므로 집중 비공개 접근 경로에서도 두 번째
Terraform 플랜이 변경 없음 상태를 유지합니다.
기본적으로 비활성화되는 개발 환경 알림 과다 수신 파일럿은 어느 런타임을 선택하더라도 운영자가
로컬에서 수행하는 배포 선행 조건으로 유지됩니다. 기존 FDAI Core Container App을 읽기 전용 `Replicas` 메트릭 범위로 고정하고 전용 Action Group 하나와 메트릭 경보 하나만 만듭니다. Core 앱을 변경하지 않으며
애플리케이션 데이터, 자격 증명, 연결 문자열 또는 Key Vault 내용을 읽지 않습니다. 런타임 선택은
파일럿 승인, 알림 발송 권한 또는 승격을 부여하지 않습니다. Terraform 계획과 적용 증적은 로컬
배포 기록이며 FDAI 런타임 권한이나 효과 근거가 아닙니다.
독립적인 Azure 컨트롤 플레인 확인에서 클러스터가 `Succeeded` 상태이고 API Server VNet
Integration이 활성화되어 있으며 검토한 관리 경로로 접근할 수 있음을 증명한 뒤 Kubernetes
리소스를 적용합니다. 기본 배포는 외부 조정기가 기본 구성을 완료할 수 있도록 인증된 공개 API
접근을 처음에 유지합니다. 워크로드 상태는 승인된 클러스터의 OIDC 발급자를 읽고 배포 호스트의
소유자 전용 kubeconfig를 사용합니다.
이 공개 기본 구성에 대한 Terraform 스캐너 예외들은 해당 리소스에만 적용하며, 명시적 CIDR 허용
목록, Microsoft Entra RBAC, 비활성화된 로컬 계정 및 VNet Integration 통제를 함께 명시합니다.
다른 AKS 발견 사항을 숨기거나 이후 비공개 전환을 인증하지 않습니다. APIM Consumption 예외는
VNet 통합 미지원, 독립적인 API 인증과 정확한 origin CORS, 포트 80 규칙의 정확한 LoadBalancer
대상 주소 2개도 함께 명시합니다.
DB 및 애플리케이션 준비는 모두 소유자 전용 kubeconfig를 [`kubelogin` 관리 ID 인증](https://learn.microsoft.com/en-us/azure/aks/kubelogin-authentication)으로 변환하며
`--login msi`와 정확한 관리 호스트 client ID를 지정합니다. 자격 증명 조회는 구독을 고정하고
관리자 자격 증명을 요청하지 않습니다. 로컬 `kubectl config view --minify` 재조회는 exec만
사용하는 사용자 하나, `kubelogin get-token`, 일치하는 client 하나와 MSI 로그인 옵션 하나를
확인하며 환경 변수 재정의를 허용하지 않습니다. 변환 실패나 재조회 불일치 시 Kubernetes
작업 전에 중단합니다. 브라우저/디바이스 코드 로그인이나 기본/노드 신원으로 대체하지 않습니다.
이후의 모든 관리 호스트 Kubernetes 체크포인트는 봉인된 `kit_bin` 디렉터리의 검증된 `kubectl`
바이너리를 실행하고, 함께 검증된 `kubelogin` exec 플러그인을 위해 이 디렉터리를 `PATH` 앞에
추가합니다. 서비스 업데이트와 복구 재조회는 SSH 사용자의 주변 도구에 의존하지 않습니다.
런타임 토폴로지 인벤토리는 정확한 AKS ARM ID를 권한 연결로 유지한 다음, Kubernetes 객체와
관계를 구성하기 전에 공급자 중립 Resource 신원으로 변환합니다. 이 신원 변환은 배포 범위를
넓히거나 관측 권한을 부여하지 않습니다.
공용 계획 검토기는 기존 `substrate`, `runtime`, `database`, `application` 단계에 같은
정확한 digest·만료·파괴적 변경 확인 조건을 적용합니다. AKS 단계를 허용한다고 승인하거나
선행 단계를 생략할 권한을 부여하지는 않습니다.

배포 순서: Operator는 `FDAI_SEMANTIC_AUTHENTICATION_RECEIPT_REF_ENABLED`가 켜진 경우에만 `operator-core-request` 1.9.0에 콘텐츠가 없는 선택적 `authentication_receipt_ref`를 보냅니다. 이 설정의 기본값은 꺼짐이며, 꺼져 있으면 모든 envelope는 이전 버전과 바이트를 그대로 유지합니다. 1.9.0을 받는 Core를 먼저 배포한 뒤에만 켜십시오. 이 참조 자체는 권한을 부여하지 않습니다. 설정을 켜면 Operator API와 채널 edge는 참조를 보내기 전에 의미 요청마다 콘텐츠가 없는 영수증을 보존하고, 검증기는 바로 그 요청에 보존된 영수증으로 `case-history-read`를 확인합니다. 설정이 꺼져 있으면 Pattern 읽기는 계속 실패 시 차단됩니다.

## 런타임 렌더링

선택적인 [역방향 스냅샷 커넥터](../architecture/aks-outbound-connector-ko.md)는 기존 Core
배포 패키지에서 실행하며 런타임 선택이나 배포 권한을 바꾸지 않습니다.
shadow 전용 `remediate.kubernetes-network-policy` ActionType은 런타임 프로필 기본값이나 실행기
신원을 바꾸지 않고 릴리스 파생 카탈로그 고정값만 갱신합니다. 인벤토리 조립은 직접
Kubernetes 연결 또는 구독 자동 발견 대신 인증서로 인증된 저장 소스를 명시적으로 선택할 수
있지만 두 경로를 함께 사용할 수는 없습니다. 관측 워커에는 중앙 DB 신원을 부여하지 않고
전용 게이트웨이가 Core 소유 저장소를 사용합니다. 기본 렌더러는 아직 이 워크로드를 설치하거나
활성화하지 않으며 로컬 TLS/DB 검증은 배포 준비 상태를 뜻하지 않습니다.
인벤토리 Job의 구독 자동 발견은 기존 상태 저장소를 통해 이전 AKS 연결 정보를 재사용하므로,
실행마다 새로 시작하는 Job 프로세스도 변경되지 않은 클러스터에 대해서는 자격 증명 호출을 건너뜁니다.
캐시에는 API 서버, ARM etag, 다이제스트로 검증한 공개 클러스터 CA만 저장하며, 자격 증명은 연결할 때
Job의 워크로드 신원에서 계속 가져옵니다.

FDAI 서비스는 하나의 런타임 중립 워크로드 명세를 유지합니다. 이 명세에는 digest로 고정된 이미지,
명령, 인자, 환경 변수 이름, 리소스 요청량과 제한량, 시작, 활성, 준비 프로브, 수신 의도, 서비스
포트, sidecar, secret 참조, 워크로드 신원, 확장 범위가 포함됩니다.
두 런타임 모두에서 Operator는 Uvicorn이 연결 종료를 기다리기 전에 열린 서버 전송 이벤트 스트림에 종료
신호를 알립니다. 따라서 replica를 교체할 때 유휴 스트림이 즉시 정리되고, 클라이언트는 종료 유예 시간
안에 마지막 이벤트 ID부터 다시 이어 받습니다.
출시되는 모든 Alpine 런타임 이미지에서는 보안에 민감한 런타임 패키지 revision도 모든 서비스
Dockerfile에 걸쳐 고정합니다. 수정된 패키지 revision이 공개되면 공유 고정값과 저장소 계약을
함께 갱신하고, 이미지를 게시하기 전에 이미지 검사가 빌드 결과를 확인합니다.
다섯 개의 기본 서비스 이미지는 애플리케이션 소스를 복사하기 전에 고정된 서드파티 의존성을
설치합니다. 런타임 단계는 안정적인 환경과 서비스 wheel 계층을 분리합니다. 따라서 소스만
변경된 재빌드는 패키지 버전, 진입점, 상태 검사, 신원 또는 권한을 바꾸지 않고 의존성 blob을
재사용하고 변경된 애플리케이션 계층만 게시할 수 있습니다.

Core의 Alpine ARM64 빌더는 잠금 파일에 고정된 `tree-sitter-java` 0.23.5를 소스에서 빌드할 때 빠진 `tree_sitter/parser.h`를 해당 버전의 업스트림 커밋에서 가져오고 SHA-256으로 고정합니다. 이 헤더는 빌더에만 두며 런타임 의존성, 워크로드 명세, 신원, 권한을 바꾸지 않습니다. 네이티브 컴파일과 구문 분석 근거는 전체 이미지 빌드나 배포를 입증하지 않습니다. 내려받은 파일은 `ADD --checksum`이 아니라 일반 `RUN`에서 검증하며 다이제스트가 다르면 실패합니다. 소스 설치는 레지스트리 빌드 서비스로 이미지를 빌드하는데 그 클래식 빌더가 BuildKit 전용 문법을 거부하기 때문이며, 테스트가 모든 서비스 Dockerfile에서 그 문법을 막습니다.

Core, Cost Governance 프로필, SRE 벤치마크는 OPA 1.18.2를 유지하되 다이제스트로 고정한
Go 1.27.2와 `golang.org/x/net` 0.60.0으로 빌드합니다. 이 모듈이 요구하는
`golang.org/x/crypto` 0.57.0과 `golang.org/x/text` 0.42.0도 함께 고정합니다.
빌더는 도구 체인 자동 다운로드를 거부하고
실제 컴파일러와 포함된 모듈 버전을 검사합니다. 이는 정책 의미를 바꾸거나 발견 사항을 무시하거나
게시 전 이미지 검사를 완화하지 않고 관측된 표준 라이브러리와 HTTP/2 모듈 문제를 수정합니다.

Container Apps 렌더러는 명세를 Container Apps와 Container Apps Jobs로 변환합니다. AKS 렌더러는
명세를 typed Kubernetes `Deployment`, `Service`, `ServiceAccount`, `HorizontalPodAutoscaler`,
`PodDisruptionBudget`, `NetworkPolicy`, `CronJob` 리소스로 변환합니다. 첫 AKS 구현은 장기 실행
서비스마다 두 개의 replica를 유지하며 Knative 또는 KEDA를 요구하지 않습니다. Console 게시는 선택한 Terraform 프로필에 브라우저 gateway 기준 URL 출력이 있으면 해당 URL을
사용합니다. 출력이 없으면 기존 Container Apps 서비스 FQDN 조회를 유지합니다. 게시기는 선택한
HTTPS 기준 URL을 동일한 Console 빌드 계약에 전달합니다. 런타임 선택으로 브라우저 경로를 다시
작성하거나 Operator API 경로를 변경하지 않습니다.
루트 Terraform 스택의 Core tick 작업에는 현재 실행기가 없으므로
`automation_blueprint_cron_expression`을 포함한 해당 cron 변수는 observation-first 기본값을 포함한
모든 프로필에서 빈 값만 허용합니다.

두 렌더러 모두 `FDAI_OPERATING_MODEL_TOPIC`을 통해 Core를 `fdai.operating-model` 논리 토픽에
연결합니다. 이 토픽은 기존 의미 physical Event Hub와 Managed Identity 전송을 공유하며 별도
Event Hub 엔터티나 권한 채널이 아닙니다. AKS standalone 렌더러는 정확한 substrate 출력에서
값을 가져오고 독립 및 legacy Container Apps 렌더러는 같은 typed 배포 입력을 받습니다.
격리된 보조 전송이 구성되어 있어도 Core는 이 토픽을 소비하고 읽기 전용 조사 단계 활동을 게시할
때 기본 전송을 사용합니다. 보조 운영 네임스페이스는 원시 인벤토리, 카나리, 시작 프로브, 실행기
트래픽만 전달하며 두 토픽 모두에 해당하는 엔터티가 없습니다.

AKS standalone 렌더러는 Core semantic 요청, 변환 결과, physical, 읽기 전용 조사 토픽을 항상
연결하므로 모델이 비활성화되어도 요청을 대기시키지 않고 typed hold를 반환합니다. 모델 지원이
활성화되면 Azure 모드, 이미지의 resolved-model 경로, 정확한 산출물 digest, 기본 endpoint,
endpoint map이 하나의 계약을 이루며 잘못된 출력은 준비를 중단합니다. `enable_llm`은 JSON boolean이어야 하며 다른 타입도 애플리케이션 준비를 중단합니다. 이 검증은 구조만 확인하고 자연어 의도를 분류하지 않습니다.
공유 Terraform 모델 경계는 OpenAI 기능을 Azure OpenAI 계정으로 보내고 Anthropic, Cohere 또는
MistralAI 기능을 배포가 소유하는 Foundry partner 계정으로 보냅니다. 두 런타임 프로파일은 같은
봉인된 endpoint map을 사용하므로 AKS 또는 Container Apps 선택으로 secondary 발행기, 모델 또는
용량이 바뀌지 않습니다.

Operator의 배정 알림과 사람 승인(HIL) 전송에 필요한 가져오기는 같은 Operator Service
패키지와 런타임 안의 기존 `iam_composition` 모듈에 모읍니다. 원래 어댑터와 팩터리 객체를
래퍼 없이 다시 내보낼 뿐이며 어느 렌더러에서도 토폴로지, 워크로드 신원, 준비 상태 동작,
정확한 배포 플랜의 승인 요건은 바뀌지 않습니다.

장기 실행 서비스 컨테이너는 `image_pull_policy=Always`, 읽기 전용 루트 파일시스템, 크기가
`1Gi`로 제한된 전용 `/tmp` 임시 볼륨을 사용합니다. 워크로드 검증은 플랜 생성 전에 변경 가능한
태그와 형식이 잘못된 이미지 digest를 거부합니다. 다른 경로에 쓰기가 필요하면 명시적인 워크로드
계약을 추가해야 합니다. 호환성을 이유로 전체 루트 파일시스템에 쓰기를 허용하지 않습니다.

5개 서비스 AKS 기본 구성은 embedding 배포를 요구하지 않는 lexical 문서 검색을 활성화합니다.
Document API와 Worker는 서로 다른 워크로드 신원, 역할 범위 데이터베이스 DSN, 공유 ADLS 계정 및
`fdai.pipeline.stages` 엔터티를 사용합니다. Worker Pod는 기존 digest 고정 ClamAV 이미지를
replica-local TCP sidecar로 포함하며, 이미지 entrypoint가 데이터베이스 소유자를 바꾸려다 root 권한
없이 종료되므로 sidecar는 `clamd`를 직접 시작합니다. 루트는 읽기 전용으로 유지하고 선언된
데이터베이스, 로그, 실행 및 임시 경로에만 크기가 제한된 `emptyDir` 볼륨을 제공합니다. restricted
namespace에서는 워크로드, init container, sidecar, 예약 작업의 Pod와 container 범위 모두에
`runAsNonRoot`가 필요합니다. Pod 범위 설정만으로는 admission을 통과하지 못합니다. Core는 공유
root의 Event Hubs 시작 시간 설정을 받고, Core와 Operator는 substrate 단계가 만드는 secret 단위
`Key Vault Secrets User` 권한으로 `operator_request` 영수증 seed를 읽습니다. 렌더러는 공유 루트가 출력하는 버전 없는 Key Vault 참조에서 각 seed의 비밀 이름을 가져옵니다. 공유 루트는 현재 계획에 안정적인 버전 없는 HTTPS secret URL을 출력합니다. 렌더러는 보존된 설치를 위해 이전 버전 없는 ARM 리소스 ID 형식도 허용하지만 각 참조가 Core 또는 Operator의 정확한 고정 seed 이름을 지정할 때만 허용합니다. 버전이 지정된 참조와 임의 secret 이름은 계속 차단됩니다. 구조 테스트는
AKS 렌더러가 지정하는 모든 Key Vault secret이 substrate 대상 리소스, `postgres-aks` 데이터베이스
root 또는 호스트가 작성하는 라이선스 secret 중 하나에서 오는지 확인합니다.

선택적인 운영 근거 검증기는 배포 소유 고정값, 앵커, 호출자 토큰 검증, 작성자 정책, 역할 재확인 범위가
있을 때만 자체 user-assigned Managed Identity를 쓰는 별도 내부 워크로드로 렌더링됩니다. 기본 5개 서비스
준비 상태 집합에 포함되지 않고 실행기 신원을 받지 않으며, 루트는 이미지 pull과 정확한 DSN 시크릿 읽기만
부여합니다. `operational-test-observation`이 구성된 경우 같은 전용 신원은 배포 resource group에 대한
`Monitoring Reader`도 받아 Azure Monitor 읽기가 검증기 신원으로 실행되게 합니다. 시작은 여전히 호출자 인증기, 실행기 계열 앵커 사전 점검, 증명 저장소 작성자 재확인, Azure 자체 역할 재확인이 모두 통과한 뒤에만 진행됩니다.

예약 작업은 `concurrencyPolicy=Forbid`, 완료 수 1, 병렬 작업자 1, 제한된 active deadline, 재시도
한도, 제한된 이력을 사용합니다. 수동 작업은 별도로 승인된 요청으로만 만들며 영구 desired-state
리소스로 두지 않습니다.
AKS 기본 구성은 analyzer, canary, inventory, observation campaign, operational-history lifecycle
CronJob을 렌더링합니다. 이력 작업은 읽기 전용 inventory 신원, 서비스 소유 상태 DSN, 비공개
archive URL을 고정 `shadow` 모드로 사용합니다. Non-shadow lifecycle은 별도의 보호된 전환과
정확히 저장된 인증 증적을 요구하며 런타임 선택은 어느 권한도 부여하지 않습니다.
Core와 canary CronJob은 동일한 고정 canary topic을 받습니다. Core는 보조 전송을 통해 이
topic을 사용하고 신뢰할 수 있는 canary를 `shadow` no-op으로 기록합니다. 따라서 consumer가
연결되지 않은 상태에서 publisher Job만 성공한 결과를 end-to-end canary 성공으로 오인하지
않습니다.
AKS 작업 조립과 환경 렌더링은 순수 CLI 도우미(`aks_workload_jobs.py`, `aks_job_environment.py`)가 담당하고 Managed Host는 오케스트레이션만 담당합니다. canary 재시도와 검증 규칙은 [운영 담당 문서](../operations/operating-and-verification-ko.md)에서 정의합니다.
분석기 작업은 결과가 불확실한 발행을 대조할 때 기존 인벤토리 신원으로 정확한 수집 Event Hub만
읽습니다. 새 토픽 범위 수신자 역할에는 쓰기, 배포 또는 실행 권한이 없으며, 역할 선언만으로
실제 배포 접근 권한을 입증할 수 없습니다.
애플리케이션 준비는 인벤토리 CronJob을 클러스터 내부 ServiceAccount 엔드포인트, CA 및 token
경로를 통해 정확한 자체 AKS 클러스터에도 연결합니다. 전용 ClusterRole은 범위가 제한된 인벤토리
및 Event 수집기가 사용하는 읽기 동작과 리소스 종류만 허용하며, ClusterRoleBinding은
`inventory-job`만 지정합니다. 이 자동 자체 관측은 다른 클러스터를 검색하거나 권한을 부여하지
않습니다.

인벤토리 명령은 읽기 전용 실패 경계를 유지하며 Activity Log 복구 실패는 변경분 커서를 진행하거나
재조정을 중단할 수 없습니다. 수동 모델 서비스 근거는 추론 없이 인벤토리 신원과 Azure Monitor를
재사용하며 실패하면 해당 범위만 낮춥니다. 재조정 범위가 조회 구간, 최신성, 데이터 지점 및 제한
시간을 결정합니다. 독립 실행형 기반 대상 집합에는 기존 구독, 작업 영역, 정확한 클러스터, 비용 및
파이프라인 단계 역할이 포함됩니다. 이러한 할당이 없는 인벤토리 신원은 공급자 범위, 메트릭, 로그,
비용 또는 게시 준비 상태를 입증할 수 없습니다.
각 일회성 인벤토리 프로세스는 provider client와 event transport를 닫는 동일한 비동기 수명 주기에서
runtime-settings, ontology-status, collection-health, change-accelerator 및 private-cluster
proposal database pool을 닫습니다.

관리 호스트는 선택한 Deployment 이름, 이미지 참조, 복제본 수 범위를 기록합니다. 상태 재조회는
점검 지점 조정기는 서술자에 안전한 비공개 상태, 잠금, 다이제스트 및 원자적 JSON 교체를 하나의
상태 모듈에 위임하며, 별도의 순수 모듈이 계획 요약과 Foundation 파생 값을 검증합니다. 이 분리는
대상, 계획, 승인, 신원, 적용 또는 독립 재조회 계약을 바꾸지 않습니다. JSON 게시 실패 시 임의로
생성한 비공개 임시 파일을 제거합니다.
해당 목록 전체, 현재 관측 세대, 준비된 복제본, 같은 소스 버전에서 실행 중인 Pod 이미지 digest를
요구합니다. 비어 있거나 중복되거나 오래되거나 형식이 잘못됐거나 일부만 정상인 응답은 성공이
아니라 사용 불가로 처리합니다. 기대 목록에는 다섯 기본 서비스가 모두 있어야 하며, 생성기가
하나를 누락했다고 해서 부분 롤아웃을 완료된 것으로 판단해서는 안 됩니다.
이 완전한 집합 규칙은 초기 설치와 전체 프로파일 수렴에만 적용합니다. 일상적인 업데이트는 Core
하나 또는 다른 명시적 서비스를 선택할 수 있습니다. 각 워크로드는 자체 소스 버전을 보유하며
계획은 해당 Deployment의 제자리 업데이트만 허용합니다.
소스 버전 label은 Deployment metadata와 Pod template에만 둡니다. Service, HPA, PDB,
NetworkPolicy의 안정적인 워크로드 label은 버전 변경으로 해당 리소스가 선택 서비스 계획에
포함되는 것을 방지합니다. 상태 재조회는 선택한 세대, 복제본, digest 및 상태를 확인하고 다른
서비스의 UID, 세대, 이미지 및 버전이 바뀌지 않았음을 입증한 뒤
대상 범위의 변경 없음 계획을 요구합니다. 선택하지 않은 이미지는 다시 빌드하거나 배포하지 않습니다.
보존된 워크로드 상태가 standalone 애플리케이션 증적보다 먼저 만들어졌다면 선택 서비스 업데이트는
먼저 비공개 5개 항목 근거 집합에서 해당 상태를 채택할 수 있습니다. 채택 단계는 보존된 상태, 목표
변수, 과거 실제 스냅샷, 과거 exact plan을 서로 대조합니다. 그런 다음 Managed Identity로 원격 상태와
현재 Deployment를 읽고 새롭고 완전한 전체 범위 변경 없음 계획을 요구합니다. 생성된 채택 증적은
적용 권한을 부여하지 않으며 선택 서비스의 현재 exact-plan 승인을 대신할 수 없습니다.
Deployment 관측은 typed Apps v1 collection endpoint를 직접 읽고, 선택 서비스에는 인코딩된
`labelSelector`를 사용합니다. 따라서 엄격한 검증기는 클라이언트가 합성한 일반 `List`가 아니라
서버가 작성한 `DeploymentList`를 받습니다.
identity-bridge 호환성은 일반 `List` 허용을 다시 도입하지 않습니다.
이 전체 계획에서 알려진 기존 identity-bridge 기준선이 발견되더라도 채택은 계속 중단됩니다. 별도
조정 계약은 일치하는 Terraform 상태와 typed 실제 근거에서 Operator command identity와 Document
Worker ClamAV 정의, 정확한 identity bridge를 복원할 수 있습니다. 이 계약은 inventory 읽기 역할 생성,
identity-bridge 상태 주소 이행, 기존 Job, Deployment, Service의 공급자 정규화만 허용합니다. 계획은
모든 워크로드 이미지와 소스 버전, command federated identity, bridge script, ClamAV digest, 초기화,
UID, GID, 쓰기 가능 volume, Pod group을 보존해야 합니다. 다른 주소나 계약 차이는 모두 거부합니다. 같은 wrapper로 실행하는 예약 Job은 `identity_bridge_enabled`를 설정하며, 이 설정은 해당 ConfigMap을 `/opt/fdai-compat`에 읽기 전용으로 마운트합니다. 조정은 bridge를 쓰는 모든 Job에 이 플래그를 설정하고, bridge 계약 없이 플래그만 설정하면 사전 조건이 거부합니다.
조정에는 별도 exact approval, 효과 재조회, 완전한 전체 범위 변경 없음 계획이 필요하며, 이 근거가
있어야 과거 상태 채택을 다시 시도할 수 있습니다. 검증기는 공급자 관점에서 동일한 생략, null, 빈
`sub_path`와 `sub_path_expr` 값만 정규화합니다. 비어 있지 않은 subpath는 계약 변경으로 계속 거부합니다.
소스 서비스 조정기가 이 별도 조정 수명 주기를 소유합니다. 엄격하고 런타임 프로파일에 연결된 검토를
반환하고, 새 효과 전에 검증 전용 복구를 확인하며, 실행 전 기록이 없을 때 현재의 정확한 승인을
요구합니다. 보존된 이진 계획을 다시 검증하고 Managed Identity로 한 번 적용하기 전에 실행 전 기록을
씁니다. 증적에 연결된 새 상태, typed Deployment 재조회, 정상 워크로드, 완전한 전체 범위 변경 없음
계획이 모두 있어야 과거 상태 채택을 재개합니다.

정확히 일치하는 5개 서비스 wrapper를 계속 사용하는
이미지는 관리되는 ConfigMap을 `/opt/fdai-compat`에, 크기가 제한된 runtime-state volume을
`/app/.fdai`에 유지하면서 container 범위 `runAsNonRoot`도 보존합니다. 각 영향 이미지가 AKS federated
identity로 직접 시작할 수 있음을 독립적으로 입증하기 전에는 bridge 삭제나 image entrypoint 기본값으로의
command 교체를 거부합니다. ConfigMap이 현재 상태 외부에 존재하면 별도 claim과 권위 있는 UID 및
content hash 재조회로 정확히 그 객체만 채택해야 하며, 객체를 암묵적으로 다시 만들거나 덮어쓰지 않습니다.
이 워크로드 재조회만으로 Kafka 왕복, 예약 작업 성공, Console 인증 또는 전체 배포 준비가
검증되지는 않습니다. 별도의 브라우저 게시 게이트가 워크로드 수렴 뒤 Console과 API 경계를
검증합니다. 워크로드 생성기는 Core, Operator, 격리된 Executor, 문서 API,
문서 Worker에 각각 `fdai_core`, `fdai_operator`, `fdai_executor`, `fdai_ingestion_api`,
`fdai_ingestion_worker` 역할을 `FDAI_DATABASE_ROLE`과 일치하는 `PGOPTIONS`로 설정합니다.
선택한 서비스의 업데이트를 계획하기 전에 조정기는 현재 workload renderer에서 해당 서비스의
정확한 데이터베이스 역할을 다시 적용합니다. 따라서 peer를 변경하거나 데이터베이스 guard를
약화하지 않고 역할 binding을 복구하며, 그 밖의 일반 환경값은 기존 값을 유지합니다.
호출자의 환경은 변경하지 않습니다. 생성되는 모든 서비스는 배포된 실행 위치를 명시적으로
선택합니다. 역할 선택은 데이터베이스 역할의 구성원 자격이나 서비스별 DSN을 제공하지 않으며,
Executor 실행 권한 전환을 활성화하지 않습니다.

## 신원 및 secret

각 FDAI 워크로드는 현재 user-assigned Managed Identity를 유지합니다. AKS에서는 namespace에 속한
Kubernetes ServiceAccount가 federated identity credential을 받습니다. 권한이 높은 Executor 신원은
Console, Operator Service, 작업 또는 다른 워크로드와 공유하지 않습니다. 선택적 dev operations gateway는 reader와 executor identity를 분리합니다. 태그 수정 canary는 FDAI 애플리케이션 리소스 그룹의 `Tag Contributor`만 사용하며 reader 접근은 사전 점검, 쓰기 후 확인 및 rollback 확인을 담당합니다. ActionType 버전을 변경하면 두 convergence 테스트의 기대값을 포함한 정확한 ontology 및 Cost Governance 프로파일 pin을 다시 생성하지만 package를 활성화하지는 않습니다. 이 역할은 `remediate.tag-add`를 승격하지 않으며 배포와 ActionType 승격에는 각각 별도 승인이 필요합니다. Kubernetes 효과 경로를 구성하면 namespace Role 하나를 격리된 실행기 ServiceAccount에만 연결하고 Pod `get` 및 `delete`, Deployment `get` 및 `patch`, Deployment scale `get` 및 `update`만 허용합니다. 클러스터 전체 변경, 리소스 생성, secret 접근 또는 읽기 전용 인벤토리 작업 권한은 부여하지 않습니다. 런타임 구성은 자격 증명을 포함하지 않고 클러스터 내부 API 원점, 투영된 자격 증명 경로, 정확한 AKS 리소스 ID 및 `fdai-runtime` namespace 허용 목록을 연결합니다. 루트는 결과 핸들 자료용 무작위 256비트 Key Vault 시크릿 하나도 만들고 그 참조를 `result_handle_binding`으로 노출합니다. Core 신원만 이를 읽으며, Core 서비스 모듈은 `result_handles.key_secret_id`가 설정된 경우에만 `FDAI_RESULT_HANDLE_MATERIAL`로 연결하므로 컴파일된 답변 경로가 증거와 함께 승격되기 전까지 이 바인딩은 비활성입니다.

gateway 파사드는 인가, dry-run 결속, 멱등성 및 리소스 임대를 조정합니다. 목적별 모듈은 구성과
신원 계약, 범위가 제한된 ARM 전송 및 범위가 지정된 Azure 리소스 읽기와 변경을 소유합니다.
이 분리는 세 vertical 실행기 신원, 리소스 하나의 영향 범위, 효과 재확인, rollback 및 기본 권한
없음 동작을 보존합니다.

### Hub 경로의 Executor 역할

워크로드 루트는 `hub_managed`(기본 `false`)를 받습니다. `true`이면 Lifecycle Agent가 런타임
네임스페이스의 워크로드를 소유하므로, 루트는 그 네임스페이스에 Executor Kubernetes 효과 Role과
RoleBinding을 만들지 않습니다. 따라서 Executor는 Hub가 관리하는 Deployment나 Pod를 patch하거나
삭제할 수 없습니다. 계획 단계에서는 Hub 관리 네임스페이스가 Executor direct-API 허용 목록에 있는 경우도
거부합니다. 다른 네임스페이스의 확장 대상은 런타임 네임스페이스 역할에 더 이상 의존하지 않으므로
아래 설명대로 그대로 연결됩니다. 기본값 `false`는 Terraform 관리 동작을 바꾸지 않습니다.

### 외부 Deployment의 정확한 확장 대상

워크로드 루트는 기존 네임스페이스와 비어 있지 않은 정확한 Deployment 이름 집합을 연결하는
선택적 `executor_external_scale_targets` 입력을 받습니다. 기본값은 빈 목록입니다. 각 항목은
해당 네임스페이스에 Role과 RoleBinding을 하나씩 생성하며, FDAI 런타임 네임스페이스의 기존
격리 실행기 ServiceAccount에만 연결합니다. 이는 다른 에이전트가 아니라 Thor의 실행
런타임입니다. Role은 이름이 지정된 Deployment의 `get`과 `deployments/scale`의 `get`,
`update`만 허용합니다. Pod, Secret, ConfigMap, 생성, 삭제, 와일드카드 또는 클러스터 전체
권한은 추가하지 않습니다.

계획 단계에서는 시스템, 기본 및 런타임 네임스페이스, 비어 있거나 너무 큰 대상 집합,
배포된 실행기의 명시적인 Direct API 허용 목록에 없는 네임스페이스를 거부합니다. 대상
네임스페이스와 워크로드는 이미 존재해야 하며, 이 입력으로 생성하거나 관리 대상으로
가져오지 않습니다. RBAC 권한은 합산되므로 최소 권한이라고 주장하기 전에 적용 가능한
다른 권한 연결도 모두 확인해야 합니다. 현재 대상 UID와 리소스 버전, 승인된 복제본 수,
대상 잠금, 승격, 사람 승인, 롤백 및 독립적인 효과 관찰은 계속 런타임 요구 사항입니다.

이 입력은 정확히 검토된 워크로드 계획에 속합니다. 로컬 런타임 권한을 바꾸거나 실행기 허용
목록을 자동으로 넓히거나 클러스터를 선택하거나 자격 증명을 제공하거나 스스로 권한을 적용하지
않습니다. 소스 실행 호출부 연결과 대상이 확정된 통제된 적용은 별도의 배포 작업입니다. 권한
부여에는 검토된 수명 주기와 회수 절차가 필요합니다. Kubernetes RBAC에는 기본 만료 기능이
없으므로 이 모듈만으로 시간 제한이 있는 권한 부여를 증명하지는 않습니다.

### 연결된 신원으로 Kubernetes 인증

**초기 설계:** Thor에 이미 연결된 Managed Identity를 재사용하여 Container Apps 실행기에서
Kubernetes 요청을 인증합니다. 사람의 kubeconfig를 복사하거나 실행 권한의 소유자를 바꾸지 않습니다.

**검토:** 토큰 파일만 읽는 어댑터는 이 신원을 사용할 수 없습니다. 주변 환경의 자격 증명으로
대체하면 다른 주체를 선택할 수 있고, ServiceAccount RoleBinding만으로 Entra 권한을 증명할 수 없습니다.

**수정 설계:** 격리된 실행기는 `FDAI_KUBERNETES_DIRECT_API_JSON`에서 자격 증명 원본을
하나만 받습니다. 기존 `token_path` 또는 토큰 경로 없는 명시적 `audience`입니다. 두 방식 모두
정확한 HTTPS `api_server`, `cluster_ref`, `allowed_namespaces`와 절대 경로 `ca_path`
또는 공개 `ca_pem` 중 정확히 하나가
필요합니다. 대상이 지정된 방식은 명령의 `executor_identity_ref`를 기존에 등록된 Thor 영역별
신원에서만 찾습니다. 각 요청은 서비스가 소유한 신원 어댑터를 통해 시간과 크기가 제한되고,
만료되지 않았으며, 대상이 일치하는 토큰을 얻습니다. CLI, 사람, 기본 신원 또는 다른 자격 증명으로
대체하지 않습니다. 동시 명령이 변경 가능한 신원 선택 상태를 공유해서는 안 됩니다. TLS 검증과
리디렉션 거부는 계속 필수입니다.

Container Apps 실행기 루트는 `api_server`, `cluster_ref`, `audience`, `ca_pem`,
`allowed_namespaces`를 담은 선택적 `kubernetes_direct_api` 객체를 받습니다. 기본값은
`null`입니다. 이 명시적 연결만 `FDAI_KUBERNETES_DIRECT_API_JSON`으로 직렬화하고 기존에
연결된 신원을 재사용합니다. 실행 권한 전환을 켜거나 역할을 부여하지는 않습니다. 런타임은
구성을 받기 전에 공개 CA를 파싱하고 개인 키, 잘못된 PEM 및 중복 CA 원본을 거부합니다.
파일을 쓰지 않고도 인증서와 호스트 이름 검증을 유지합니다. 정확한 배포 계획에서 공급자를
통해 확인한 CA를 제공하고 경로, 신원 권한 및 롤백을 별도로 구성해야 합니다. 이 모듈이
클러스터를 선택하거나 검색하지는 않습니다.

이 변경은 인증 기능만 추가하며 권한 부여, 승격 또는 배포된 연결을 의미하지 않습니다. 정확한
계획에서 사설 네트워크 연결, CA 출처, 선택한 신원의 실제 Kubernetes 권한, 대상 밖 작업 거부,
권한 회수 및 모든 런타임 안전장치를 별도로 증명해야 합니다. Azure RBAC와 기본 Kubernetes
RBAC에는 각각 실제 접근 근거가 필요하며, 토큰 획득 성공만으로 이를 추론하지 않습니다.

다섯 기본 서비스는 `AZURE_FEDERATED_TOKEN_FILE`이 선언되면 Azure Identity SDK의 워크로드
자격 증명을 선택합니다. 투영된 토큰 경로는 절대 경로여야 하고 tenant와 client 식별자는
유효해야 하며, 연합 client는 서비스에 명시적으로 선택한 신원과 일치해야 합니다. 연합 설정이
불완전하거나 충돌하면 시작 또는 토큰 획득을 차단합니다. 노드 신원, Azure CLI 또는 다른
서비스로 대체하지 않습니다. 연합 선언이 없으면 기존에 연결된 Managed Identity 경로를 유지합니다.

Operator는 의미 처리 및 실시간 Kafka 어댑터에 `FDAI_COMMAND_MI_CLIENT_ID`를 명시적으로
선택할 수 있으며 `AZURE_CLIENT_ID`는 기본 워크로드 신원으로 유지합니다. 각 신원에는 동일한
ServiceAccount 주체를 위한 별도의 연합 자격 증명과 범위가 제한된 역할이 필요합니다. 기본
client 또는 선언된 명령 client만 선택할 수 있습니다. 선택을 생략하면 기본 client를 유지하고,
잘못되거나 관련 없는 client는 토큰 교환 전에 거부합니다. 역할을 부여하거나 교환 실패 뒤에
다른 신원으로 대체하지 않습니다. Core의 Kafka 시작 왕복 확인은 `FDAI_AUXILIARY_KAFKA_BOOTSTRAP_SERVERS`로 선택한 운영 네임스페이스의 `runtime.startup.probe` topic을 사용하며, 제어 루프가 모든 합성 probe를 거부하게 되므로 구성 단계에서 `FDAI_STARTUP_KAFKA_PROBE_TOPIC`이 관리되는 이벤트 수집 topic과 같으면 거부합니다.

Core와 격리된 Executor는 대상별 캐시와 동시 요청 통합을 유지하고, 각 연합 토큰 교환 시간을
제한하며, SDK 세션을 닫고 민감한 진단을 제외한 획득 실패를 보고합니다. 각 서비스는 자체 배포
패키지에 `azure-core`, `azure-identity`, SDK의 `aiohttp` 전송 의존성을 선언합니다. 의존성 검사는
직접 가져오는 SDK와 SDK 내부에서 사용하는 전송 의존성을 구분합니다. Operator와 문서 서비스는 기존 어댑터에 SDK의
공통 비동기 자격 증명 계약을 전달합니다. 이 로컬 통합 검사만으로 배포된 연합 인증, Event Hubs
접근 또는 서비스 준비 상태가 입증되지는 않습니다.

Container Apps 프로필에서 보호된 플랫폼과 Core 사이의 인계는 관측 컨텍스트와 함께 정확한
인벤토리 읽기 신원의 리소스 ID 및 client ID를 전달합니다. 서비스 구체화 도구는 이 읽기 전용
신원을 한 번만 연결하고, 관측을 비활성화하면 해당 신원만 제거하며, 일치하지 않는 결속을
거부합니다. 서명된 규모 확장 근거는 FinOps 실행 자격 증명 계보를 기록하고, VM 시작 근거는
Resilience 실행 자격 증명 계보를 기록합니다. 어떤 신원 선택도 실행 권한을 부여하지 않으며
로컬 interactive는 이 결속을 받지 않습니다.

AKS managed Key Vault CSI 공급자는 각 워크로드의 federated identity를 사용해 고정된 Key Vault 참조를 namespace의 Kubernetes Secrets로 동기화합니다. 애플리케이션은 계속 환경 변수를 읽으며 Key Vault를 직접 호출하지 않습니다. Terraform 플랜에는 secret 값이 아니라 secret 이름과 버전 없는 참조가 포함됩니다.
Teams 엔드포인트의 초기 자리 표시자는 플랫폼이 소유하지만, 저장된 값, content type, 목적 및
요청 태그는 Console의 전용 바인딩 작성자가 소유합니다. 이후 Terraform 활성화는 이 필드를
보존하므로 바인딩 표식을 지우거나 운영자가 테스트한 엔드포인트를 덮어쓰지 않습니다.
Operator Cost Governance 가명 키도 같은 서비스 소유 비밀 경계를 따릅니다. Container Apps와 AKS 프로필은 Key Vault에 엔트로피가 높은 값 하나를 보존하고 `FDAI_COST_PSEUDONYM_KEY`로만 주입합니다. root는 비밀 참조를 Operator에만 전달하며 격리된 Executor에는 전달하지 않습니다. 보호된 독립 서비스 플랜은 보관된 서비스 입력 스냅샷에 의존하지 않고 현재 플랫폼 Terraform 출력에서 해당 참조를 주입합니다. 플랜, 출력, 로그, 계약 및 브라우저 응답에는 키가 포함되지 않습니다. 로컬 준비는 gitignored 기존 값을 보존하거나 같은 최소 강도의 값을 생성합니다. 이 키는 신원 공개 방식만 바꾸며 비용 데이터 접근 권한이나 작업 권한을 부여하지 않습니다.

managed CSI 공급자는 클러스터와 함께 활성화되며 FDAI 워크로드 롤아웃과 분리됩니다. 배포 키트에는
Kubernetes 공급자와 서명된 `kubectl`, `kubelogin` 바이너리가 포함됩니다. 배포는 키트 검증 이후
공용 출처에서 공급자, 도구, 워크로드 이미지를 다운로드하지 않습니다.

### 클러스터 보안 기준

공유 플랫폼은 AKS 워크로드 및 API 서버 전용 서브넷을 제공합니다. 기본 배포는 클러스터 생성 때
API Server VNet Integration을 활성화하고, 나중에 클러스터를 교체하지 않고 비공개 클러스터
모드를 활성화할 수 있도록 최소 `/28`의 위임된 API 서버 서브넷을 예약합니다. 클러스터 상태는
명시적인 Standard NAT Gateway, 고정 Standard 송신 공용 IP와 두 연결을 소유하고 AKS를 만들기
전에 연결을 완료합니다. 송신 유형은 AKS 관리형 VNet 전용 `managedNATGateway`가 아니라
`userAssignedNATGateway`입니다. 송신 공용 IP의 Azure Policy 소유 `ip_tags`는 Terraform 수명 주기 조정 대상에서 제외하지만 일반
`tags`는 Terraform이 계속 소유합니다. 이 경계는 정책 메타데이터 때문에 공용 IP 및 NAT 연결이
교체되는 것을 막을 뿐이며 클러스터, 노드 풀 또는 DCR 변경에는 예외를 부여하지 않습니다.

기본 프로파일은 인증된 공개 API 접근을 유지하고 검토된 접근 제한을 적용합니다. API 서버와 노드
사이 트래픽은 통합된 비공개 경로를 사용합니다. 이는 연결된 기본 구성일 뿐 비공개 클러스터,
네트워크 격리, 영역 중복 NAT 또는 방화벽/UDR 호환성을 의미하지 않습니다. 구독 정책이 첫 효과부터
비공개 접근을 요구하면 공개 기본 구성을 차단하고, 정책을 약화하는 대신 적합한 내부 실행 호스트와
정확한 비공개 계획을 선택합니다.

Managed Host 준비는 첫 substrate 리소스 변경 전에 검증된 Foundation 애플리케이션 리소스 그룹
이름을 보존합니다. Azure Policy가 claim된 substrate 적용 중에 Key Vault 또는 문서 스토리지
네트워크를 강화하면 같은 호출이 그 정확한 그룹을 다시 읽고 별도로 승인된 잔여 계획을 만들기
전에 접근 selector를 갱신할 수 있습니다. Foundation 바인딩이 없으면 실패한 substrate 출력에서
소유권을 유도하지 않고 복구를 차단합니다.
이후의 각 런타임 승인은 활성화된 인증 계정에서 동일한 정확한 tenant/subscription 바인딩을
확인하며 워크스테이션 Azure CLI의 변경 가능한 기본 subscription과 독립적입니다.
AKS 워크로드 계획은 읽기 전용 Console add-on을 선택한 경우에만 브라우저용 APIM gateway를
활성화합니다. 기본 observation-first 프로필은 외부 Operator 또는 문서 수집 Service를 만들어
내지 않고 Core를 배포하므로 Console을 선택하지 않으면 검증된 gateway 구조를
`enabled=false`로 유지합니다.

클러스터는 Azure Policy, patch 채널 Kubernetes 업그레이드, NodeImage OS 업그레이드를 활성화합니다.
두 노드 풀 모두 호스트 암호화를 활성화하고 노드당 Pod 50개를 허용합니다. 배포 전에 선택한
구독과 SKU가 호스트 암호화를 지원하는지 확인해야 합니다. 읽기 전용 사전 검증은 지역
카탈로그를 한 번 조회하고 정확한 이름의 Azure CLI projection을 사용하여 서로 다른 선택 SKU만
직렬화한 다음 지역 제한, 필요한 세 개 영역, 아키텍처, 호스트 암호화, 제품군별 quota 및 전체
quota를 확인합니다. 다른 노드 풀 SKU를 위해 두 번째 카탈로그 요청을 보내거나 실패한
프로바이더 읽기를 재시도하지 않습니다. `postgres-flex` 프로파일은 지역 PostgreSQL Flexible Server
카탈로그도 한 번 읽고, PostgreSQL 16을 제공하지 않으면 차단합니다. 새 subscription의
애플리케이션 사전 점검은 런타임 계획 전에 AKS용 `Microsoft.ContainerService`와 기본 스마트
감지 규칙용 `Microsoft.AlertsManagement`도 등록합니다. 해당 지역에서 프로비저닝이
제한된 구독은 오류 대신 빈 버전 목록을 받으므로 사전 검증은 `postgres_flex_region_restricted`를
보고합니다. 증거가 없거나 형식이 잘못된 경우에도 차단합니다. 서명된 offline 패키지는 새 AKS
설치의 첫 Azure 변경 전에 이 사전 검증을 실행합니다. 재개한 설치는 이 검증을 건너뛰므로 설치가
이미 사용하는 노드가 자체 quota 판단에 포함되지 않습니다. 이 사전 검증에 앞서 Console을 선택한 소스 설치는 활성 사람 대상을 한 번 읽어 테넌트 로컬 Console SPA 이름 검사에 쓸 대상 바인딩을 도출합니다. 준비 영수증에는 바인딩이 없으며, 이 조회는 용량, quota, 카탈로그를 읽지 않습니다. 지원하지 않는 대상에서 암호화를 비활성화하지 않습니다.
할당 가능한 워크로드 범위 검증은 구현 원장에 미완료 항목으로 남아 있습니다. Container Insights는 Managed Identity를 사용하는 `oms_agent` 추가 기능과 Terraform이 소유하는 데이터 수집 규칙(DCR) 및 클러스터 연결을 함께 사용합니다. 이 연결은 관리되는 클러스터 리소스에 의존하지 않고 인증된 구독 및 검토된 배포 입력에서 정확한 클러스터 Resource ID를 재구성하므로, 모니터링 전용 플랜이 관련 없는 클러스터 변경을 포함할 수 없습니다. 이 규칙은 `Microsoft-ContainerInsights-Group-Default` 스트림을 1분마다 선택한 Log Analytics workspace로 보내고 `ContainerLogV2`를 활성화합니다. 실행 중인 agent Pod에 이 연결이 없으면 모니터링 준비 상태가 아닙니다. DCR이 존재하고 workspace 테이블에 현재 레코드가 수집될 때까지 메트릭 및 로그 소스는 사용 불가 상태로 유지됩니다. 애플리케이션 원격 분석에는 Core의 Python Azure Monitor OpenTelemetry Distro를 사용합니다. 공유 기반 구성은 workspace 기반 Application Insights 연결 문자열을 Key Vault 비밀로 저장하고, Core 워크로드 신원에만 이 비밀의 읽기 권한을 부여하며, 별도 상태를 사용하는 AKS 렌더러에는 비밀 이름만 전달합니다. Key Vault CSI는 값을 `APPLICATIONINSIGHTS_CONNECTION_STRING`으로 주입합니다. Core는 비밀이 있을 때만 이 내보내기를 선택하며, `OTEL_EXPORTER_OTLP_ENDPOINT`를 동시에 설정하면 원격 분석을 중복 전송하지 않고 시작을 차단합니다. Application Insights 비밀이 없으면 로컬 프로파일과 명시적인 벤더 중립 OTLP 프로파일은 기존 내보내기를 유지합니다. AKS 워크로드 재확인은 배포된 각 컨테이너가 보존된 워크로드 계약이 요구하는 비밀 기반 환경 바인딩을 정확히 선언하는지 검증합니다. 따라서 `APPLICATIONINSIGHTS_CONNECTION_STRING`을 포함해 바인딩을 외부에서 제거하거나 추가하면 정상 롤아웃으로 보고하지 않고 차단합니다. 이 재확인은 `kubectl get --raw`가 반환하는 형식화된 컬렉션과 `kubectl get --output json`이 반환하는 일반 `v1.List`를 모두 읽되, 일반 형태는 모든 항목이 기대하는 단수 kind를 선언할 때만 허용합니다. 실행 중인 컨테이너의 이미지 신원은 정확한 `imageID` digest로 증명합니다. 컨테이너 런타임이 `image` 필드에 로컬 config digest를 보고할 수 있기 때문입니다. 저장소 전체 CI는 루트 테스트 수집이 Core 소유 원격 분석 어댑터를 가져올 수 있도록 `azure-monitor-opentelemetry`를 루트 `dev` 추가 의존성에만 미러링합니다. 런타임 의존성 소유자는 계속 Core 서비스 매니페스트이며 저장소 루트는 설치할 수 없는 상태를 유지합니다.

독립 운영 근거 검증기는 AKS 전용 선택적 내부 워크로드입니다. 런타임 렌더러는 독립 실행형
배포 입력이 전용 신원을 사용 설정하고 검토된 레지스트리 고정값, 배포 앵커, 호출자 토큰 검증
데이터, 작성자 멤버십, 역할 재확인 범위, 실행기 principal을 이미 제공한 경우에만 이를
받습니다. AKS 기반 대상 집합은 이미지 pull 및 상태 저장소 DSN 시크릿과 함께 검증기의
`Monitoring Reader` 할당을 포함하며, 검증기 입력 없이 시작한 보존 호스트 컨텍스트는 재개 시 새로
선택한 입력을 바인딩하되 한 번 바인딩된 뒤의 누락이나 digest 변경은 거부합니다. 이 입력은 런타임
프로파일 선택이나 실행 권한을 바꾸지 않습니다.

로컬 디스크가 없는 기본 SKU는 임시 저장소 대신 플랫폼에서 암호화하는 Managed OS 디스크를
유지합니다. Checkov 예외는 해당 리소스에만 둡니다. 고정된 검사기 버전은 AzureRM의 이전 업그레이드
및 암호화 속성명을 읽고, 검증된 이미지 맵 항목을 해석하지 못합니다. 해당 보안 설정은 범위를
좁힌 구성 및 플랜 테스트로 검증합니다. 전역 예외 기준이나 검사기 버전 하향은 사용하지 않습니다.

### 상세 비공개 네트워크 프로비저닝

인증된 Console과 모든 기본 서비스가 정상 상태가 되면 `/provisioning`에서 네트워크 강화 요청을
만들 수 있습니다. 요청은 기존 VNet 또는 허브 피어링, 경로 및 방화벽 연결, 비공개 DNS 영역과
링크, 비공개 엔드포인트, AKS 비공개 클러스터 모드, 레지스트리 캐시 또는 Private Link 변경,
공개 접근 제거를 선택할 수 있습니다. Console은 정제된 의도, 계획 메타데이터, 승인 상태 및 효과
근거만 저장합니다. Terraform과 Azure 변경은 보호된 배포 실행기가 담당합니다.

정확한 계획은 접근 경로를 잃지 않도록 다음 순서로 변경합니다.

1. 선택한 모든 주소 범위를 검증하고 피어, 서비스, Pod, Kubernetes 서비스 범위가 겹치지 않음을
  증명합니다.
2. 피어링, 경로, DNS를 구성한 뒤 실행 호스트에서 AKS API와 선택한 모든 서비스 엔드포인트를
  확인하고 연결할 수 있는지 검증합니다.
3. 비공개 엔드포인트와 레지스트리 경로를 만들고 워크로드 및 배포 신원을 검증한 뒤 새 경로를
  통해 기본 상태 검사를 실행합니다.
4. 비공개 관측이 통과한 뒤에만 AKS 비공개 클러스터 또는 네트워크 격리 설정을 활성화하고 공개
  경로를 비활성화합니다.
5. rollback과 독립적으로 관측한 최종 증적을 보존합니다. 효과가 불명확하면 검증만 수행하며 같은
  적용을 다시 실행하지 않습니다.

동일 구독 운영자 VNet에는 `operator_access_vnets`로 직접 비전이 피어링을 구성하고,
`operator_private_dns_zones`로 DNS 연결을 제한하며, `operator_inventory_principal_ids`로 선택한
Managed Identity에 구독 `Reader`만 부여합니다. 데이터 플레인 역할은 부여하지 않습니다.
배포별 값은 소스 제어 외부에 유지합니다. 정확한 대상, 신원, 경로, DNS, TLS, 백엔드, 플랜, 승인 및
효과 확인은 계속 필요하므로 피어링 자체는 접근 근거가 아닙니다.

## PostgreSQL 프로파일

`postgres-flex`는 두 런타임 플랫폼의 기본값입니다. 프로덕션은 프로덕션 강화 계약에 따라 비공개
네트워크, 영역 중복 고가용성, 35일 백업 보존, 지역 중복 백업을 사용합니다.

`postgres-aks`는 초기 비프로덕션 소형 프로파일입니다. digest로 고정된 PostgreSQL 16 pgvector
이미지, 하나의 typed `StatefulSet`, managed Premium SSD 볼륨, 마이그레이션 호스트가 사용하는
비공개 내부 load balancer를 사용합니다. 생성된 DSN은 Key Vault에 저장되고 워크로드는 managed
CSI를 통해 읽습니다. 클라이언트 트래픽에는 상태가 소유하는 인증서를 사용한 TLS가 필요합니다.
사용자 노드 최소 4개는 이 프로파일의 스케줄 가능성을 위한 값이며,
데이터베이스 고가용성, 백업 또는 특정 시점 복구를 의미하지 않습니다.
Azure 리소스 태그는 Azure 리소스에만 유지하며 Kubernetes label로 재사용하지 않습니다.
PostgreSQL `StatefulSet`은 명시된 `app.kubernetes.io/*`와 `fdai.io/*` label만 사용합니다.
Pod와 PostgreSQL 컨테이너는 UID/GID 999와 `runAsNonRoot=true`를 명시적으로 요구하며,
컨테이너는 모든 capability를 제거하고 권한 상승을 비활성화합니다.

클러스터 내부 데이터베이스 단계는 공유 상태 저장소 DSN과 AKS 문서 수집이 읽는 역할 범위
`fdai-ingestion-api-dsn`, `fdai-ingestion-worker-dsn` 비밀을 기록합니다. 각 수집 비밀은 일치하는
SQLAlchemy와 직접 psycopg consumer가 같은 비밀을 사용할 수 있도록 표준 `postgresql://`
scheme을 저장합니다. SQLAlchemy는 자체 경계에서 driver 선택을 추가합니다.
워크로드 신원에만, 그리고 선택한 제품 프로파일이 그 신원을 만들 때만 `Key Vault Secrets User`를
부여합니다. 공유 DSN은 Core, 인벤토리, 그리고 프로파일이 만드는 Operator와 실행기 신원에 부여하므로,
관찰 우선 설치는 이 신원들 없이도 데이터베이스를 준비합니다. `postgres-aks`를 선택하면 기반 구성
플랜은 여전히 Flexible Server 기반 수집 DSN 비밀과 그 읽기 역할을 제외합니다. Terraform
`-target`은 count가 0인 대상이라도 구성 의존성을 모두 유지하므로, 루트 비밀이 포함되면
`module.state_store`를 통해 Flexible Server가 플랜에 들어가기 때문입니다.

데이터베이스 루트는 Azure 소유권 태그를 Key Vault 비밀에만 적용하고, Kubernetes
metadata에는 DNS 규칙을 만족하는 라벨 키만 사용합니다. 공유 및 역할 범위 DSN은 URL로
인코딩한 자격 증명과 표준 `postgresql://` scheme을 사용합니다. 따라서 psycopg를 직접
호출하는 마이그레이션 및 카탈로그 도구와 SQLAlchemy 클라이언트가 같은 비밀을 사용할 수
있습니다.

Key Vault DSN에는 별도의 고정 만료일을 두지 않습니다. 자격 증명을 교체하려면 데이터베이스와
워크로드를 함께 갱신해야 합니다. 비밀 값만 만료시키면 데이터베이스 자격 증명은 바뀌지 않은 채
접근이 중단됩니다. 이 리소스 단위 예외가 자동 교체 검증 근거를 의미하지는 않습니다.

클러스터 내부 프로덕션 프로파일은 데이터베이스 instance 3개, 동기 복제, 영역 및 호스트
anti-affinity, disruption budget, 백업 불변성, 특정 시점 복구, 노드 업그레이드, 영역 손실,
독립적인 효과 검증을 증명할 때까지 사용할 수 없습니다. 측정된 용량이 공유 풀 사용 가능성을
증명하지 않는 한 전용 taint 데이터베이스 노드 풀을 사용하는 것이 좋습니다.

## 프로비저닝 그래프

선택된 프로파일은 유한한 의존성 그래프로 컴파일됩니다.

![서명된 키트 검증에서 런타임과 데이터베이스 선택, 서비스 배포 및 준비 상태 확인까지의 프로비저닝 흐름입니다.](../../diagrams/generated/fdai-roadmap-deployment-runtime-deployment-profiles-01.ko.svg)

변경을 일으키는 각 노드는 자체 정확한 플랜, 현재 사람 승인, 효과 전 claim, timeout, rollback 또는
복구 참조, 권위 있는 observer를 가집니다. `deployment_ready=true`가 되려면 선택된 모든 서비스가
정상이어야 하고, 워크로드 신원이 유효해야 하며, Kafka 왕복이 완료되어야 합니다. 또한 데이터베이스
기존 및 서비스 소유 마이그레이션이 최신이고 canary 작업 하나가 성공해야 하며 선택된 모든 상태 root의 두 번째 플랜에서
변경이 없어야 합니다. 각 Operator replica는 하나의 2초 polling 구간 안에서 동시 SSE 구독자의 동일한
인시던트 주의 읽기를 합칩니다. 이 cache는 프로세스 로컬이며 영속 근거나 권한을 가지지 않고 replica
사이를 조정하지 않습니다. 혼합 개정 서비스 배포는 감사 API의 페이지 전용 기본값을 유지합니다. 최신
Console이 추가적인 `summary=true`를 보내더라도 이전 Operator는 기존 페이지 묶음을 반환하며, 새
Operator는 이 활성화 설정이 있을 때만 원장 전체 요약을 계산하므로 Incident, Agent Activity, Trace 및
선택적 비용 패키지 경로가 이 조회 비용을 이어받지 않습니다.

AKS에서는 substrate 단계가 대상으로 지정하는 `terraform_data.installation` 고정점이 입력 변경을
무시하는 계획 시각을 사용하고 설치 식별자와 최초 적용 시각을 Terraform 상태에 보관합니다. 따라서
재실행이나 업그레이드로 값이 바뀌지 않으면서 이후 계획에서는 완전히 알려진 값으로 남습니다. 런타임 단계는
`azurerm_kubernetes_cluster.runtime`이 상태에 생긴 뒤에만 Container Insights 연결을 적용합니다.
새 클러스터의 첫 검토는 이 연결을 제외한 모든 런타임 리소스를 대상으로 지정하고, 이어지는 두 번째
일반 전체 루트 런타임 검토가 그 연결을 만듭니다. 일반 검토마다 관리 호스트의 `operation`을 기록합니다. 여기서는 `runtime-cluster` 또는 `runtime`이고, 그 밖에는 단계 이름이나 바인딩된 서비스 업데이트입니다. 컨트롤러는 이 값이 검토 단계와 일치할 때만 검토를 승인합니다. Terraform 구성은 여전히 클러스터 리소스에
의존하지 않고 연결 대상 ID를 다시 구성합니다. 모니터링 전용 대상 지정 계획이 관리형 클러스터
drift를 범위 안으로 끌어오지 않아야 하기 때문입니다. 애플리케이션 단계는 Core에
`FDAI_INSTALLATION_BINDING`과 `FDAI_LICENSE_DEPLOYMENT_BINDING`을 제공합니다. 애플리케이션 적용 후
초기 인벤토리 전에, 관리 호스트의 `activate-trial` 단계는 Key Vault 상태 저장소 DSN으로 Core Trial
작성자를 한 번 실행하고 digest로 묶인 영수증을 기록합니다. 작성자는 기존 기간을 그대로 유지하므로,
키 없는 설치는 최초 적용 시점에 시작된 30일 기간을 계속 유지합니다
([기능 라이선싱](../fork-and-sequencing/capability-licensing-ko.md#영속적인-무키-trial-목표)).
배포 영수증은 다시 읽은 기간이 신뢰할 수 있는 시계 기준으로 열려 있을 때만
`license_mode=trial`을 보고합니다.

초기 인벤토리 one-shot은 content-addressed attempt를 사용합니다. `retry-1` 및 `retry-2` 후속 Job이
모두 실패해 종료된 경우를 포함한 최종 실패는 변경하지 않고 보존하며 같은 호출 안에서는 다시 실행하지
않습니다. 이후 명시적인 소스 호출만 다음 attempt로 진행할 수 있고, attempt는 최대 3회로 제한됩니다.
진행 중이거나 결과가 불명확한 attempt는 같은 식별자를 유지한 채 검증 전용 복구를 수행합니다.

독립 closure가 one-shot Job 종료 후 예약된 재조정이 더 새로운 세대를 승격했다는 이유로만
(`active_generation`) 실패하면, Job 자체의 세대는 정상이지만 더 이상 활성 세대가 아니므로
묶을 수 없습니다. 그 attempt는 실패로 기록하고 다음 호출이 새 attempt를 시작합니다. closure는
완화하지 않습니다. 그 밖의 검증 조건 실패는 attempt를 유지한 채 이름만 보고하며, 고정된 검증
조건 집합에 속한 이름만 출력합니다.

배포 운영자가 업스트림 무결성 서명 키를 보유하면 배포 바인딩 단계가 설치 바인딩도 함께
반환합니다. 그러면 기능 단계는 30일 토큰 대신, 해당 설치와 배포에 묶인 만료 없는 설치
자격을 발급합니다. 관리 호스트는 이 자격을 검증하고, 고정된 `fdai-capability-license` Key
Vault 비밀에 기록한 뒤 다시 읽어 확인합니다. AKS Core는 이 값을 CSI로 마운트된
`FDAI_LICENSE_TOKEN` 비밀 환경 변수로 받습니다. Core ID는 이미 해당 볼트를 읽을 수 있으므로
새 역할이 필요하지 않습니다. Container Apps의 키 보유자는 이미지에 묶인 30일 토큰을 계속
사용합니다.

모든 런타임 프로필에서 Core는 상태 저장소 DSN을 통해 [워터마크 안내 값](../fork-and-sequencing/capability-licensing-ko.md#사용권-상태-전달)을
Core가 소유한 `licensing_entitlement_state` 행에 게시합니다. Core 마이그레이션 브랜치가 이 행을
만들고, Operator 브랜치가 Operator 역할에 이 행의 `SELECT` 권한을 부여하며, Operator는 인증된
응답에 이 안내 값을 표시합니다.

## 배포 페이로드

설치된 Python 패키지는 런타임 페이로드를 포함하지 않습니다. 선택한 배포에서 해당 런타임
프로파일에 필요한 입력을 제공합니다.

- **Terraform:** 모든 Terraform root와 lock 파일을 포함합니다.
- **공급자:** AzureRM, Kubernetes, Random, TLS 공급자 mirror를 포함합니다.
- **도구:** Terraform, OPA, `kubectl`, `kubelogin`, 범위가 제한된 배포 helper를 포함합니다.
- **이미지:** 테넌트 프로비저닝에서 다시 빌드하지 않는 FDAI 및 의존성 OCI archive를 포함합니다.
- **클러스터 통합:** managed AKS CSI 통합과 federated identity 입력을 포함합니다.
- **지원 자료:** 마이그레이션 지원과 Console 자산을 포함합니다.

배포 소유자는 이러한 페이로드를 검증하고 전달하는 방법을 선택합니다. Python 패키지 내용이나
패키지 완료 근거가 아닙니다. Managed Host는 주변 Terraform 공급자, Helm 저장소, 변경 가능한
이미지 태그 또는 운영자 kubeconfig를 사용하지 않습니다.

코드 보안 스캔 실행 이미지는 아직 어떤 배포 프로필에도 포함되지 않습니다. bubblewrap을 위해
비특권 사용자 네임스페이스를 허용하는 런타임과 별도의 오프라인 데이터베이스 갱신이 필요하므로,
프로필이 명시적으로 선택해야 합니다. Console 스캔 요청 작업자(`fdai-scan-runner process-requests`)도
마찬가지이며, 저장소마다 범위를 좁힌 읽기 전용 GitHub App 토큰도 필요합니다. 제안된 AKS 설계는
스캐너를 자격 증명이 없는 Kata pod에서 Pod Sandboxing으로 실행하고, 확보와 기록은 별도의 `runc`
단계로 둡니다. [코드 보안 스캔](../operations/code-security-scanning-ko.md#배포-스캔-런타임제안)을
참조하세요.

기본 제공 알림 매트릭스에는 코드 보안 A2 경고 경로와 A4 다이제스트 경로가 들어 있습니다. 따라서
알림 전달을 구성하는 모든 프로필에서 코드 보안 검토를 전달할 수 있습니다. 매트릭스에 두 경로 중
하나라도 없는 프로필은 알림 공백을 기록하며, 승인 경로로 대체 전달하지 않습니다.

## 완료 근거

런타임 구현 완료를 판단하려면 집중 로컬 검사와 선택한 배포 경로의 검토 가능한 근거가 필요합니다.

1. 기존 Container Apps 설치 테스트가 변경 없이 통과합니다.
2. AKS와 `postgres-flex` 조합이 준비 상태에 도달합니다.
3. AKS와 `postgres-aks` 조합이 비프로덕션 준비 상태에 도달합니다.
4. 선택된 모든 root의 두 번째 플랜에서 변경이 없습니다.
5. 같은 프로파일 재사용은 안전하게 재시도되며 다른 리소스를 만들지 않습니다.
6. 런타임 또는 데이터베이스 배치를 바꾸면 마이그레이션 필요 결과와 함께 중지됩니다.
7. 서비스 롤아웃 실패 시 이전 정상 워크로드를 복구하고 배포 실패를 계속 보고합니다.
8. 선택된 각 데이터베이스 배치에서 백업 및 특정 시점 복구가 성공합니다.
9. 별도로 승인된 Console 발신 네트워크 계획이 클러스터를 교체하거나 마지막으로 검증된 관리
  경로를 잃거나 브라우저가 Azure를 직접 변경하지 않고 비공개 접근을 활성화합니다.

source와 공급자 테스트는 구현을 증명합니다. AKS 경로를 검증 완료로 분류하거나 프로덕션 준비 상태로
안내하려면 실제 운영 증적이 필요합니다.

대화 상태는 기본값이 꺼진 선택형 Operator 설정 두 가지로 제어합니다. `FDAI_SEMANTIC_DIALOGUE_STATE_ENABLED`는 모든 Core 소비자가 1.12.0을 받아들인 뒤에만 스키마 1.12.0 `dialogue_state` 필드를 내보내고, `FDAI_NARRATOR_DIALOGUE_STATE_T1_ENABLED`는 개발용 로컬 내레이터가 T1 proposer를 실행하게 합니다. 어느 쪽도 배포 프로필, 역할, `conversation_dialogue_snapshot`에 대한 `SELECT`와 `INSERT`를 넘는 권한, 실행 권한을 추가하지 않습니다. Release v2 매니페스트 또는 독립 AKS 배포가 검증된 `stencil` 청사진(`hub_image_trust.py`, `standalone_host_values.py`, `console_config.py`, `runtime_bundle_generator.py`)을 제공하면 렌더링된 런타임 ConfigMap과 `fdai-config.js`는 워크로드 신원이나 실행 권한을 바꾸지 않고 fail-closed `FDAI_STENCIL_*` 및 `__FDAI_STENCIL_FEATURE_FLAGS__` 설정을 전달합니다.

## 관련 문서

| 알아볼 내용 | 문서 |
|-------------|------|
| 구현 진행 상태 | [런타임 배포 프로파일 구현](../../roadmap-implementation/deployment/runtime-deployment-profiles.md) |
| 독립 실행 명령과 웹 설치 안내 | [설치 가능한 배포 CLI](installable-deployment-cli-ko.md), [Lifecycle Hub Bootstrap](lifecycle-hub-bootstrap-ko.md) |
| 구체적인 Azure 인벤토리 | [배포 및 온보딩](deploy-and-onboard-ko.md) |
| 프로덕션 게이트 | [프로덕션 배포 강화](production-deployment-hardening-ko.md) |
| 런타임 이식성 | [CSP 중립 계약](../architecture/csp-neutrality-ko.md) |
