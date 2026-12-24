---
title: 온톨로지 기반 FinOps 패키지 아키텍처
translation_of: finops-package-architecture.md
translation_source_sha: 45ef2dbf5d259c5e76c8a3faa78e07a20bf39d59
translation_revised: 2026-11-30
---

# 온톨로지 기반 FinOps 패키지 아키텍처

Operator post-turn review 발행도 Cost Governance package 활성화, Njord 발행, cost data access, action authority의 범위 밖에 있습니다.

이 문서는 FDAI의 운영 온톨로지와 고정된 15개 에이전트의 자율 운영 책임을 유지하면서
독립적으로 빌드하는 `fdai-cost-governance` 배포판을 정의합니다. 패키징은 교체 가능한 도메인
코드와 자산의 소유권을 옮기며, 별도 컨트롤 플레인을 만들거나 Core 외부로 권한을 옮기지 않습니다.
ObjectType의 권한 및 최신성 메타데이터는 카탈로그에서 검증하며, Cost Governance 활성화,
관측, 권고, 게시, 액션 권한을 부여하지 않습니다.

> **범위:** 이 설계는 패키지 경계, 온톨로지 프로필, 에이전트 책임, 원자적 등록, 호환성 및
> 롤백을 소유합니다. 전달 wave와 수락 근거는 [FinOps 패키지 전달
> 계획](../fork-and-sequencing/finops-package-delivery-plan-ko.md)에 있습니다.
> 자세한 온톨로지 탐색, 15개 에이전트 전체의 책임 및 자율 복구는 [FinOps 자율
> 운영](finops-autonomous-operations-ko.md)에 있습니다.
> 구독 분석, 서비스 기능군별 크기 조정 프로필 및 비용 거버넌스 작업 영역은
> [FinOps 리소스 효율 및 SKU 결정](finops-resource-efficiency-ko.md)에서 다룹니다.
>
> **현재 상태:** FDAI에는 이제 독립적인 `fdai-cost-governance` wheel, source distribution,
> 이미지 프로파일, 정확한 온톨로지 프로파일, 원자적인 disabled-first 패키지 수명 주기,
> 패키지 소유 카탈로그 자산, gate가 적용된 Operator 및 Console 변환 결과와 로컬 W0-W7 검증
> 메커니즘이 있습니다. 중복 리소스 대상과 제한을 초과한 효과 또는
> 최신성 출처는 조합 전에 안전하게 거부합니다. 이 조합기는 Njord를 대신해 게시하거나 승인 또는
> 실행 권한을 부여할 수 없습니다. 활성화 개정으로 제한된 패키지 런타임이 권한 없는 후보를 정규
> 유입 지점으로 보내며, Njord만 영구 outbox를 통해 기존 Forseti/Odin 사례 및 중재 경로에
> 게시합니다. Freyr 용량 근거와 Var/Thor 승인 또는 실행은 계속 독립적으로 소유되는 입력입니다.
> 적격하지 않은 근거는 안전한 쪽으로
> 차단하고 모든 후보는 승인 또는 실행 권한을 갖지 않습니다. 패키지 결과 타입은 승인, 실행, 승격 또는 실행기 주체 필드를 포함하지 않습니다.
> 유효한 세분성 또는 신원 정책이 허용하지 않으면 Operator 공개 결과에서
> 리소스 권고를 제외할 수 있습니다. 제한된 변환 결과는 공개 권고 수가 원본 수와 일치할 것을
> 요구하지 않고 금액 및 권고 제한 사유를 기록합니다. 공용 Console 카탈로그 원본 검사기는 관련 없는 형식 지정 도우미가 아니라 가져온 `t` 바인딩을 확인합니다. 이 검사기와 패널 레지스트리 검사기는 저장소 검증만 담당하며, FinOps와 무관한 컴포넌트 또는 레이블 변경은
> Cost Governance 패키지, 활성화 상태 또는 권한에 포함되지 않습니다. Console 내비게이션을 `PanelHubTabs` 기반의 다섯 개 운영자 도메인 허브로 통합하고(영구 라우트 ID를 유지한 채 Knowledge를 Governance 아래로 이동) `navigation`, `incidents`, `onboarding` 번역 카탈로그를 `messages.{en,ko}.json`에서 분리하는 변경도 마찬가지로 Console 화면 표현 범위의 변경이며 Cost Governance 패키지, 활성화 상태, 데이터 접근 또는 실행 권한에 영향을 주지 않습니다. Shared Operator 조립은 관련 없는 이벤트 버스 worker를 감독할 수 있지만
> Cost Governance 자산을 활성화, 구성, 게시하거나 대화 fallback stream을 통해 바꿀 수 없습니다.
> 보낼 편지함 수명 주기 facade는 관련 없는 Incident 개입 작업자도 제공합니다. 해당 수명
> 주기와 준비 상태는 Cost Governance 패키지를 활성화하거나 Njord 소유 레코드를 게시할 수
> 없습니다.
> 공유 Pantheon 런타임은 최종 승인 재생을 위해 같은 영속 StateStore를 Var에, rollback 점유
> 재생을 위해 Vidar에, 대기 중인 인계 학습 작업의 범위가 제한된 시작 복구를 위해 Norns에
> 주입할 수 있습니다. 이 수명 주기 및 학습 레코드는 Cost Governance 패키지를
> 설치, 활성화, 구성 또는 게시할 수 없고 데이터 접근 권한도 부여할 수 없습니다.
> Enforce 조립은 Vidar와 Var의 영속 바인딩을 Thor 저장소와 별도로 지정합니다. 같은 프로바이더
> 인스턴스를 모든 정확한 매개변수로 제공해도 Cost Governance 패키지 활성화, 데이터, 게시 또는
> 실행 권한을 부여하지 않습니다.
> 에이전트가 아닌 런타임 관찰 소비자도 재생 및 상태 근거만 기록하며 Njord 소유권, 패키지 활성화
> 또는 작업 권한을 바꾸지 않습니다.
> 공유 Pantheon 조립은 검토된 테스트 맥락 조회와 파생 사례 보존도 연결합니다. 이 연결은
> Cost Governance를 활성화하거나 Njord 기록을 발행하거나 패키지 권한을 높일 수 없습니다.
> 별도 타입으로 구분하는 온톨로지 ContextIndex 경로는 Muninn 준비, Heimdall 검증,
> Saga 감사를 각 소유 토픽에서 처리합니다. 이 경로의 후보 변환 결과는 Cost Governance를
> 활성화하거나 Njord 기록을 게시하거나 패키지 데이터 접근 또는 실행 권한을 바꿀 수 없습니다.
> 공유 Forseti 팩터리의 정확한 신호별 이상 관측 조회와 원래 Action 준비도 패키지 권한을
> 부여하지 않습니다. 등록과 영속 사람 승인 재조회로 Cost Governance를 활성화하거나
> Njord의 게시 소유권을 바꾸거나 패키지 데이터 접근 권한을 얻을 수 없습니다.
> 전역 Terraform 루트는 자동 읽기 전용 검색을 위해 전용 인벤토리 신원에 구독 범위 AKS
> Cluster User 및 RBAC Reader 역할을 부여할 수 있습니다. 이 역할 할당과 일시적 클러스터
> 연결은 Cost Governance 패키지 입력이 아니며 패키지 런타임을 활성화하거나 비용 결정을
> 승인하거나 실행 권한을 부여할 수 없습니다. 같은 apply에서 만드는 관리 ID에 대한 다른 역할 할당과 마찬가지로
> 이 할당도 `principal_type = "ServicePrincipal"`을 선언하며, 부여하는 역할은 바뀌지 않습니다. 같은
> 경계는 독립 런타임 호출 근거 원본 플래그, 공유 공급자 엔드포인트 가용성 및 시작 프로브 RBAC 상태 주소도 FinOps 패키지 입력과 권한에서 제외합니다.
> 고정 대화 품질 보증 시나리오 사실도 공유 읽기 전용 Pantheon 숙의 경로의 진단 전용 입력으로 유지됩니다. 이 사실은 Cost Governance를 설치, 활성화, 구성 또는 게시할 수 없고 데이터 접근이나 작업 권한도 부여할 수 없습니다.
> 보호된 Terraform deployer 역할은 구성된 안정 실행기 UAMI principal을 사용하며 인증된
> principal이 다르면 계획을 중단합니다. 격리된 공개 개발 경로는 검증된 Azure CLI 사람을
> Terraform 관리 principal로만 사용할 수 있습니다. 어느 신원도 패키지 입력 또는 runtime
> executor가 아니며, 실행기 호스트를 교체해도 패키지 또는 관찰 권한은 바뀌지 않습니다.
> 실행기의 정확한 registry 범위 `AcrPush` 배정은 서명된 공유 런타임 이미지만 가져옵니다. 이
> 배정은 Cost Governance 패키지 입력이 아니며 패키지 설치, 활성화, 승격 또는 데이터 접근 권한
> 부여에 사용할 수 없습니다.
> Live-authoritative 수명 주기 증적은 검토된 casefold release의 revision 10과 11, revision 12의
> 안전 비활성화, revision 13의 보존된 N-1 롤백, revision 14의 복원 upgrade 및 revision 15의 최종
> 활성화를 포함합니다. 새로 만든 독립 소유 Core 및 Job 계획은 세 런타임을 각 exact digest로
> 수렴시켰습니다. 복원된 collector는 독립적으로 `complete`를 반환했고 영속 cursor를 revision
> 2로 전진시키면서 관찰 71개를 보존했습니다. 네 ActionType promotion row는 롤백 전 digest를
> 유지했고 package Workflow는 계속 `shadow`입니다. 이는 live dev 롤백과 수집 복구를 검증하지만
> 30일 campaign 또는 독립 promotion 검토를 검증하지는 않습니다. 패키지와 액션은 승격되지
> 않았습니다.
> 패키지 semantic profile과 parity corpus는 항상 active ontology release를 고정합니다.
> `AccessGrantRequest@2.0.0`을 포함한 가산 kernel 선언이 바뀌면 보류 평가 집단, 긍정 결과,
> 낮춘 결과를 유지하면서 profile, manifest, fixture identity 및 정확한 digest 회귀 기준을 함께 갱신합니다.
> 컨테이너 게시는 수동 디스패치 검증 코드를 실행하기 전에 보호된 워크플로 원본을 검증하고,
> 루트 디스패치 작업을 보호된 `main`으로 제한합니다. 따라서 검증되지 않은 워크플로 텍스트가
> 출처 확인 게이트보다 먼저 실행될 수 없습니다. 검증기는 실행 중인 워크플로 원본 참조가
> 보호된 `main`이 아니면 게시 워크플로 디스패치를 차단합니다.
> 빌드 입력을 변경하는 끌어오기 요청은 별도의 읽기 전용 이미지 빌드와 취약점 검사를
> 유지합니다. 전이 의존성의 취약점은 공유 `Cargo.lock`에서 수정된 버전으로 해결하며,
> 영향받는 코드에 도달할 수 없는 이유를 기한과 함께 검토한 예외가 없으면 `.trivyignore.yaml`은
> 비워 둡니다. Cost Governance 이미지의 Mako와 multidict 발견 항목에도 같은 규칙을 적용합니다. 알려진 서비스 소스, 테스트 및 문서 경로는 PR 트리거에서 제외하지만 패키징된
> 공유 보안 수정은 lock을 다시 만들기 전에 영향받는 모든 서비스 매니페스트의 최소 버전을
> 수정된 patch로 높입니다. 어느 이미지 profile도 이전 호환 범위를 유지할 수 없습니다.
> 자산과 알 수 없는 서비스 입력은 보수적으로 선택합니다. 루트 README만 바뀌면 문서 변경으로
> 처리하며 이미지 후보를 선택하지 않습니다. 레지스트리 게시, SBOM 및 증명에는 이미지 선택과 정확한 보호 소스 SHA를
> 포함한 명시적 후보 디스패치가 필요합니다. 일반 소스 push와 버전 태그는 이미지를
> 게시하지 않으며, 끌어오기 요청 조건으로 게시 권한을 상속할 수 없습니다. 후보 제목은 선택한
> 이미지 집합을 결속하고 Genesis는 동일한 보호 소스 개정의 정확한 성공 후보만 재사용합니다.

## 설계 개요

루트 개발 전용 Rich와 pyte 의존성은 독립 배포 CLI의 테스트 수집을 지원합니다. Cost
Governance 배포판에 포함되거나 설치, 활성화, 승격 상태를 바꾸지 않으며, 런타임 이미지는
계속 서비스 소유 의존성을 사용합니다.
루트 `dev` extra는 CI가 Core 기반 확장 테스트를 수집할 때 가져오는 서드파티 패키지도
반영하며 Core 영속 계층 가져오기에 필요한 `psycopg-pool`도 포함합니다. 이 테스트 환경 반영은
패키지 소유권을 이전하지 않습니다. 선택한 lock, cold import, 이미지 빌드 및 서비스 테스트가
개발 환경을 검증합니다. 따라서 [패키지 보증 정책](package-assurance-ko.md)은 별도의 미러
목록이나 버전 범위의 텍스트 일치 규칙을 유지하지 않습니다.

> **조립 격리:** 공유 Operator 경로 조립은 검증된 인수인계 바인딩으로 웹 대화 제안을 데코레이션할
> 수 있습니다. 이 데코레이터는 Cost Governance 경로를 래핑하거나 패키지 활성화를 변경하거나 비용
> 데이터 접근 권한을 부여하지 않습니다.
> 같은 조립은 배정 알림 워커와 고정 에이전트의 사례 검증도 연결합니다. 해당 SQL 증적,
> 준비 상태, 검토용 담당 체계 PR은 비용 거버넌스 패키지 밖의 기능입니다. 사람을 Njord
> 담당자로 배정해도 패키지가 활성화되거나 비용 데이터 접근 권한이 생기지 않습니다.
> 별도로 연결한 멤버십 실행기와 Vidar 원복은 각각 현재 사람 승인, 대상 잠금, 독립 효과 확인을
> 거칩니다. 이 경로의 준비 상태로 미연결 일반 Thor 실행기, Cost Governance 변경, 패키지 활성화나
> 패키지 데이터 접근을 허용할 수 없습니다.

공유 감사 경로도 측정 출처, 시간 구간과 순번 필터를 보존합니다. 승인된 운영 지출이나
실측군 비교를 읽어도 Cost Governance를 활성화하거나 수집기를 시작하지 않습니다.
예상 절감액을 지출로 해석하거나 패키지 데이터 접근 권한을 부여하지도 않습니다.

FDAI는 비용 거버넌스를 하나의 exact-release vertical 프로필로 패키징합니다. 이 프로필은
검토된 코드, 선언적 자산, 온톨로지 참조, 범위가 제한된 쿼리 프로필 및 이미지에 설치되는
프로바이더 요구 사항으로 구성됩니다. 프로필을 사용하면 에이전트가 같은 리소스 식별자, 서비스
토폴로지, 목표, 근거 기준 시점, 후보 대안, 예상 효과 및 결과 정산을 공유할 수 있습니다. 새로운
`VerticalPackageBundle`은 완전한 프로필을 검증한 뒤 변경할 수 없는 런타임 후보를 반환합니다.

온톨로지는 의미를 제한하지만 권한을 부여하지 않습니다. 15개 에이전트는 계속 활성 컨트롤
플레인 역할을 하며 모든 상태 전이는 스키마로 검사하는 이벤트 토픽에서 이루어집니다. 대부분의
사례는 결정론적 근거 복구, 대안 필터링, 실행, 독립 관측 및 학습을 통해 자율적으로 종료하는 것이
좋습니다. 정책상 필수인 작업, 되돌릴 수 없는 효과, 해결되지 않은 모호성 또는 상시 권한 범위를
벗어나는 위험에는 사람 승인을 유지합니다.

## 현재 기준선

| 영역 | 현재 근거 | 패키징 시사점 |
|------|-----------|---------------|
| FinOps 가드레일 | `core/verticals/cost_governance/finops.py`와 11개 집중 테스트 | 순수 도메인 로직은 컨트롤 루프나 에이전트를 가져오지 않고 이동할 수 있습니다. |
| 공유 이미지 입력 | 루트 `Cargo.lock`, 서비스 소유 및 벤치마크 Dockerfile, 집중 서비스 이미지와 OPA 핀 정합성 검사 | 검토된 provider-schema 카탈로그를 포함해 두 Core 이미지 프로필에 모두 복사되는 일반 근거 자산은 `fdai-cost-governance`에 의존성, 활성화 경로 또는 소유권을 추가하지 않으면서 PR 패키징 검사에서 두 프로필을 모두 선택합니다. 공유 lock 변경은 영향받는 모든 이미지를 선택하며, 후보 게시에서는 명시적으로 선택한 이미지만 빌드합니다. 정합성 검사는 검토된 OPA 전이 모듈 재정의를 이미지 프로필 전체에서 동일하게 유지합니다. 검토된 `golang.org/x/crypto` 재정의는 `v0.57.0`이며 각 Docker 빌드는 게시 전에 해당 모듈 버전을 정확히 확인합니다. Core 부트스트랩 가져오기 검증은 런타임 이미지에 필요한 구성과 rule-catalog 자산을 복사한 뒤에만 실행합니다. 지원되는 Core 이미지 프로필 두 개는 모두 provider-schema 근거 Job에 필요한 Git 클라이언트와 검토된 부트스트랩 카탈로그를 고정하고 확인합니다. 이러한 런타임 선행 조건은 Core 소유로 유지되며 Cost Governance 패키지 입력이 되지 않습니다. |
| 비용 추정 | `shared/providers/cost_estimator.py`와 컨트롤 루프의 `_resolve_cost_override` 경로 | Protocol은 Core에 남고 패키지는 구체 추정기를 제공할 수 있습니다. |
| 오퍼레이터 비용 거버넌스 변환 결과 | `fdai_operator_service/postgres_cost_governance.py`는 직접 psycopg 연결을 통해 서비스 소유 JSON 범위 맵을 읽습니다. | 오퍼레이터 호스트는 드라이버 경계에서 SQLAlchemy 형식 psycopg DSN을 정규화하고, 접근 권한을 선택적 패키지로 옮기지 않으면서 정확한 범위 포함 여부를 평가합니다. |
| 비용 이상 조언 | `agents/njord.py`는 비용 샘플을 수집하고 이동 기준선 이상을 감지해 `object.cost-anomaly`를 발행합니다. | Njord는 `CostAnomaly`만 소유하며 `Budget`은 소유하지 않습니다. 고정 역할은 Core에 남고 교체 가능한 탐지 로직은 타입이 지정된 연결 뒤로 이동합니다. |
| 용량 전환 조언 | Freyr는 버전이 지정된 프로바이더 중립 정책으로 완전한 용량 근거와 현재 Njord 비용 근거를 결합합니다. | 전환은 Forseti가 판단하는 shadow 권고로 유지됩니다. 별도로 검토된 ActionType 없이는 토폴로지 변경을 전달할 수 없습니다. |
| 운영 온톨로지 | `CostObjective`, 서비스와 워크로드 토폴로지, 결정 계보 및 exact-release 쿼리 인프라 | 패키지는 별도 FinOps 모델을 만들지 않고 기존 커널 선언과 패키지 소유 프로필을 하나의 온톨로지 release에 연결해야 합니다. |
| 에이전트 조직 | `PANTHEON_SPECS`는 15개 식별자, 소유 객체 및 토픽을 모두 고정합니다. | 패키지는 기존 소유자에게 동작을 제공하며 에이전트를 추가하거나 소유권을 바꾸거나 직접 호출을 만들 수 없습니다. |
| 카탈로그 자산 | `rule-catalog/catalog/`의 비용 범주 규칙과 `cost-aware-remediation.yaml` | 마이그레이션은 안정적인 id를 보존하고 각 일반 자산을 기본 카탈로그에 둘지 패키지로 이동할지 결정해야 합니다. CI는 스키마를 변경하는 수명 주기 검사를 직렬화하고 forward service 마이그레이션이 root 소유 T2 lookup index를 복원합니다. `network.nsg.*` 노출 규칙 같은 비용 외 규칙은 기본 카탈로그에 남으며 패키지 자산이 아닙니다. |
| Vertical 등록 | `VerticalRegistry`는 비활성 shadow-first 서술자를 검증합니다. | 등록은 유용한 선행 조건이지만 패키지 로더나 런타임 조정기는 아닙니다. |
| 확장 수명 주기 | `CapabilityBundle`, `ExtensionPackage` 및 `ExtensionManager`는 비활성 우선 기능 활성화를 지원합니다. | 신뢰와 다이제스트 검사는 재사용할 수 있지만 기능 계약은 완전한 운영 vertical을 담기에는 의도적으로 좁습니다. |

## 아키텍처 결정

### 온톨로지 프로필을 패키지 계약으로 취급

패키지는 두 번째 비용 객체 모델을 도입하지 않습니다. 의미 프로필은 활성 온톨로지 release를
참조하고 기존 운영 뼈대를 사용합니다.

- `BusinessService -> Workload -> Resource`는 검토된 링크를 통해 영향 범위를 식별합니다.
- `service_has_cost_objective`, `service_has_service_objective`,
  `service_has_recovery_objective` 및 `service_has_architecture_constraint`는 결정 기준 시점에
  유효한 의도를 대상에 연결합니다.
- `DecisionCase -> ActionOption -> ExpectedEffect -> ActionRun -> ObservedOutcome`은 검토한
  대안, 예측 효과, 선택된 실행 및 독립적으로 관측한 결과를 보존합니다.
- 타입이 지정된 상태 사실은 관측, 파생, 희망 및 실행 lane을 구분합니다. 유효 시간, 최신성,
  완전성, 충돌, 출처 및 출처 권한은 계속 replay 입력으로 사용합니다.

패키지 소유 쿼리 프로필은 범위가 제한된 `ObjectSet`과 근거 함수를 선택합니다. 이 프로필은
exact release, 프로필 버전, principal, 목적 및 기준 시점에 고정된 변경할 수 없는 컨텍스트
스냅샷을 반환합니다. 서비스 매핑 누락, 오래된 토폴로지, 충돌하는 목표, 불완전한 근거 또는
검증되지 않은 링크는 자율성만 낮출 수 있습니다. 그래프는 조정 저장소, 정책 엔진, 승인 기록
또는 실행 표면이 되지 않습니다.

검토된 온톨로지 release가 바뀌면 [release 참조 생성기](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/scripts/catalog/refresh-release-derived-pins.py)를
[기본 검사와 검토 자격에 따른 쓰기 절차](../rules-and-detection/rule-semantic-retrieval-ko.md#소스-전용-release-갱신)에 따라 사용합니다.
검토된 선언 집합은 보존하면서 semantic profile의 모든 선언을 정확한 active 참조에 다시
결속합니다. 정확한 release와 정본 프로필 다이제스트, 패키지에 포함된 프로필 바이트의
SHA-256, 자산 매니페스트 참조, W6 소스 목록의 `package_manifest_sha256`을 F1-F8 고정본
16개의 참조와 함께 갱신합니다. 양성 8개와 음성 8개의 예상 결과는 바꾸지 않고 다시 평가하며, F6의 release 혼합
음성 사례에는 의도적으로 다른 release를 유지합니다. 이 소스 전용 갱신은 W7 실제 근거의
적격성을 입증하지 않으며 활성화, 데이터 접근, 모드 또는 승격을 변경하지 않습니다.
이전 실제 증적은 원래 release에 계속 연결됩니다. 알림 ActionType 또는 `governance.promote-typed-selection-read`를 추가하거나 알림 작업을 공급자 중립 버전 `1.1.0`으로 변경해도 같은 소스 전용 갱신 절차를 따르며 Cost Governance를 활성화할 수 없습니다. `routes_to@2.0.0` LinkType 카디널리티 변경도 같은 절차를 따르며 패키지 권한을 부여하지 않습니다. `sizing_recommendation_targets_resource`의 `evidence` 특성처럼 검토된 LinkType 의미 특성을 추가하거나 `Resource.location`처럼 읽을 수 있는 ObjectType 속성을 새로 추가하는 경우도 마찬가지입니다. 이런 변경은 active release 다이제스트를 바꾸지만 패키지의 선언 집합이나 F1-F8의 예상 결과는 바꾸지 않습니다.

### 에이전트를 활성 상태로 유지하고 소유권 고정

패키지 동작은 기존 타입 지정 choreography에 들어갈 때만 유효합니다. 패키지는 탐지기, 가드,
추정기, 쿼리 프로필 및 카탈로그 자산을 제공할 수 있지만 책임을 맡은 pantheon 에이전트가 모든
소유 이벤트를 만듭니다. 에이전트는 직접 호출이나 공유 변경 가능 Workflow 상태가 아니라 이벤트
버스와 변경할 수 없는 컨텍스트로 통신합니다.

자율 처리는 사람 검토를 요청하기 전에 제한된 복구 순서를 따릅니다. 새로운 온톨로지 컨텍스트를
다시 획득하고, 독립 근거 출처를 확인하고, 안전하지 않은 대안을 제거하고, 대상이나 영향 범위를
줄이고, 안전하게 재시도할 수 있는 결정론적 단계를 재시도하고, 작업을 수행하지 않거나 롤백을
시작합니다. 어떤 단계도 권한 상한을 높일 수 없습니다. 이 경로로 사례를 해결할 수 없거나 정책이
승인을 요구할 때만 Var가 참여합니다.

### 독립적인 이미지 전달 배포판 사용

대상 배포판은 `fdai-cost-governance`, 가져오기 네임스페이스는
`fdai_cost_governance`, 워크스페이스 경로는 `extensions_rs/cost-governance/`입니다.
`fdai-code-assurance`와 같이 자체 wheel과 source distribution으로 빌드합니다.
이미지 대상은 `service="core-control-plane"`을 유지합니다. 따라서 등록된 다른 서비스 후보와
관계없이 독립 런타임 서비스가 아니라 distribution 프로필만 추가합니다.

wheel은 검토된 이미지 빌드나 downstream 조립을 통해 포함합니다. 런타임 활성화는 업로드한
보관 파일에서 임의 코드를 다운로드하거나 가져오지 않습니다. trusted-artifact 기록은 해당
이미지에서 이미 승인된 코드에 출처, 버전, 호환성 및 다이제스트를 연결합니다.

Platform 루트는 선택적 collector 및 analyzer Job을 공유 compute module 안에 두지 않고 직접
소유합니다. 이 배포는 기존 Container Apps environment와 inventory identity를 읽기 전용 data
source로 해석합니다. 따라서 패키지 전용 Terraform target이 관련 없는 scheduler, network,
database 또는 runtime dependency를 상속하지 않습니다.
provider-schema Job도 같은 루트 소유 격리 패턴을 따르며 Cost Governance 대상과 활성화
상태 밖의 Core 근거 Job으로 유지됩니다. 보호된 요청은 독립적으로 배포된 Core가 현재 사용하는
지원 이미지 프로필을 명시적으로 결속합니다. 따라서 Job과 Core는 하나의 증명된 이미지를
사용하지만 공유 선행 조건이 패키지 소유로 바뀌지는 않습니다.
독립적으로 소유되는 Core 서비스는
일반 service plan 및 apply 경계를 통해 같은 배포 이미지를 받으며, 어느 배포도 패키지를
활성화하지 않습니다.

### CapabilityBundle을 좁게 유지

`CapabilityBundle`은 운영자용 메타데이터, reasoning 도구 및 기존 `ActionType` 또는
`Workflow` 대상 참조를 계속 등록합니다. FinOps 결정론적 가드는 T2 reasoning 도구가 아니며
`CostEstimator` 같은 프로바이더 연결은 도구 프로바이더가 아닙니다.

이런 객체를 `CapabilityBundle`에 담으면 탐색과 도메인 조립이 섞이고 기능 활성화가 새 실행
경로처럼 보이게 됩니다. 따라서 vertical 패키지는 별도 계약을 사용하며 일반
`CapabilityBundle` 하나를 자식으로 포함할 수 있습니다.

### Core에 권한 유지

패키지는 근거, 후보, 결정론적 가드 결정 및 비용 추정을 생성합니다. 승인, 발송, 실행, 자체 효과
검증, 자체 promotion 또는 최종 감사를 수행할 수 없습니다. 고정 pantheon은 [FinOps 자율
운영](finops-autonomous-operations-ko.md)에 설명된 모든 전이를 계속 소유합니다. 패키지
활성화는 `AgentSpec`, 토픽 소유자 또는 작업 수명 주기 연결을 바꿀 수 없습니다.

### 하나의 원자적 vertical 후보 등록

조립 루트는 활성 런타임을 바꾸기 전에 완전한 `VerticalPackageBundle`을 검증합니다. 검증
대상은 식별자, 중복 id, 자산 다이제스트, 교차 참조, 프로바이더 요구 사항, 호스트 호환성 및
shadow-first 모드입니다. 실패하면 기존의 변경할 수 없는 런타임을 반환하고 범위가 제한된 시작
또는 활성화 진단을 제공합니다.

부분 상태는 표시되지 않습니다. FDAI는 참조하는 `ActionType` 없이 규칙을 활성화하거나, 대상
없이 기능을 노출하거나, 패키지 서술자 없이 비용 추정기를 연결하지 않습니다.

### 가용성, 활성화 및 권한 분리

비용 거버넌지는 세 개의 독립된 축을 사용합니다.

| 축 | 의미 | 초기 상태 |
|----|------|-----------|
| `available` | 검토된 wheel, 호환되는 매니페스트, 자산 및 필수 프로바이더 연결이 있습니다. | 시작 시 파생합니다. |
| `enabled` | 운영자가 이 배포에서 패키지를 선택했습니다. | 설치 뒤 `false`입니다. |
| `mode` | 개별 규칙과 작업이 관찰 전용인지 적용 후보인지 나타냅니다. | 새 작업은 모두 `shadow`입니다. |

패키지를 활성화해도 작업이 promotion되지 않습니다. promotion은 authoritative promotion
레지스트리를 통해 `ActionType`별로 근거를 기반으로 수행하며 되돌릴 수 있어야 합니다.
공용 Operator promotion-gate 변환 결과는 표시를 위해 각 카탈로그 행을 해당 레지스트리와
결합합니다. 영속 행이 없으면 `shadow`로 표시하며 패키지 가용성이나 활성화 상태를 바꾸지 않습니다.

## 대상 패키지 레이아웃

| 경로 | 책임 |
|------|------|
| `extensions_rs/cost-governance/pyproject.toml` | 독립 `fdai-cost-governance` 배포판과 Core 의존성입니다. |
| `src/fdai_cost_governance/` | 번들 빌더, 후보, 가드, 이상 로직, 의미 프로필 및 프로바이더 어댑터입니다. |
| `src/fdai_cost_governance/resources/` | 다이제스트에 연결된 매니페스트, 쿼리 프로필, 규칙, ActionType, Workflow 및 정책입니다. |
| `tests/` | 자산, 번들, 온톨로지 호환성, 가드, 후보 및 추정기 계약입니다. |

`resources/manifest.json`은 안정적인 id, 패키지 상대 경로, 콘텐츠 다이제스트 및 스키마
버전을 기록합니다. 패키지 코드는 저장소 상대 경로 대신 패키지 리소스 API를 통해 리소스를
로드하므로 wheel과 소스 checkout이 같은 방식으로 동작합니다.
의미 프로필은 활성 온톨로지 release 다이제스트를 고정합니다. 따라서
`governance.override-promote-action-type` 같은 Core ActionType을 추가하면 공식 생성기가 이
다이제스트, 매니페스트 항목, F1-F8 fixture 식별자를 갱신하며 패키지 자산은 바꾸지 않습니다.

## 소유권 경계

| Core에 유지 | 패키지로 이동 | 배포에서 소유 |
|--------------|---------------|---------------|
| 고정 에이전트 역할과 이벤트 소유권 | FinOps 후보와 가드 모델 | 패키지 활성 상태 |
| `VerticalRegistry`와 패키지 계약 | 이동 기준선 비용 이상 구현 | 프로바이더 자격 증명과 엔드포인트 |
| `CostEstimator`와 다른 프로바이더 Protocol | 구체 가격 추정기 어댑터 | 테넌트 범위와 리소스 매핑 |
| Rule, Policy, ActionType 및 Workflow 스키마 | 패키지 소유 일반 카탈로그 자산 | 예산 값과 조직 정책 |
| 컨트롤 루프, risk 게이트, 승인, 실행기, 복구, 감사 | 자산 로더와 번들 빌더 | 작업별 promotion 상태 |
| trusted artifact 검증 | 읽기 전용 비용 거버넌스 변환 결과 | 네트워크와 신원 연결 |

선택적 패키지 없이도 유용한 일반 규칙은 기본 카탈로그에 남을 수 있습니다. 패키지 코드나
프로바이더 연결이 필요한 자산은 wheel로 이동합니다. 전달 계획에서는 모든 기존 비용 자산의
명시적 목록과 단일 소유자를 요구합니다. 중복 소유는 허용되지 않습니다.

## 의존성 방향

![의존성 방향. 주요 단계는 Deployment composition, fdai-cost-governance, fdai-core-control-plane, fdai-service-contracts, Event bus, Isolated Executor입니다.](../../diagrams/generated/fdai-roadmap-architecture-finops-package-architecture-01.ko.svg)

Core는 `fdai_cost_governance`를 가져오지 않습니다. 설치된 배포판이 패키지 중립
`fdai.cost_advisory_providers` 진입점 그룹을 통해 결정론적 권고 factory를 등록합니다. 시작
과정에서는 타입이 지정된 권고 포트를 구현하는 호출 가능한 항목이 정확히 하나인지 확인합니다.
이 방향은 선택적 패키지가 없어도 기본 FDAI 이미지를 사용할 수 있게 합니다.

공유 서비스 계약 export, Operator 조립 루트 및 Console 메시지 카탈로그는 여러 기능이 사용하는
호스트 연결부로 유지됩니다. 이 연결부에 Azure Monitor 수집이나 백그라운드 작업 변환 결과 같은
독립 기능을 추가해도 비용 거버넌스 동작으로 등록되지는 않습니다. 비용 거버넌스는 검토된 패키지 매니페스트, 정확한 번들,
프로바이더 요구 사항 및 배포 gate를 통해서만 활성화됩니다.
[알림 과다 수신 관리](../operations/alert-noise-governance-ko.md)도 이 호스트에서 범위가 분리된
요청, 선호 설정 계약 및 서명된 결과 중계를 사용합니다. shadow 우선 연결은 Cost Governance 활성화,
비용 데이터 접근 권한 부여, Njord 소유 기록 발행 또는 패키지 승격을 수행할 수 없습니다.
공유 정적 카탈로그 검사가 다른 라우트 전용 영어 카탈로그를 등록해도 비용 거버넌스 동작을
추가하거나 선택적 패키지를 활성화하지 않습니다.
브라우저 근거 v2 읽기 경로와 경로 전용 카탈로그도 마찬가지로 호스트가 소유합니다. 패키지
프로바이더를 가져오거나 비용 거버넌스 경로, 데이터, 활성화 또는 권한을 변경하지 않습니다.
같은 호스트 인증기가 범위가 제한된 검증 사용자명을 IAM 표시 변환 결과에 전달할 수 있습니다.
이 표시 전용 값은 비용 거버넌스 신원, 활성화, 공개 범위 또는 패키지 권한에 들어가지 않습니다.
통합 Operator 라우트 조립은 담당 체계 읽기에 담당자 ID 근거를 보강할 수 있습니다. 모든 비용
거버넌스 작업은 이 데코레이터를 변경 없이 통과합니다.
담당 체계 전용 카탈로그 레이블과 셸 스크롤 복구는 비용 거버넌스 경로, 활성화, 공개 범위 또는
패키지 권한을 변경하지 않습니다.
Operator 의미 스트림의 대체 경로도 호스트 연결부로 유지됩니다. 원시 PostgreSQL 어댑터 앞에서
`ConversationAssuranceReader`를 보존하며 비용 거버넌스 가용성, 활성화 또는 패키지 소유권은
변경하지 않습니다.
공유 온톨로지 무효화 스트림도 인증된 읽기 재현에만 `Last-Event-ID`를 허용합니다. Cost
Governance 경로를 등록하거나 패키지 데이터 접근 범위를 넓히지 않습니다.
공유 분석기 커버리지, 운영 활동 스냅샷 및 영향 범위 관계 근거 연결도 호스트 기능입니다. 해당
경로, 재현 커서 및 출처 상태 판독기는 선택형 패키지를 활성화하지 않으며 패키지의 데이터, 검토,
승격 또는 실행 권한에 들어가지 않습니다.
서비스가 소유하는 인시던트 이메일 미리 보기도 공유 Operator 호스트 연결부로 유지됩니다. 이
기능은 패키지에 포함된 합성 알림 HTML만 읽습니다. 비용 거버넌스 경로를 등록하거나 선택적
패키지를 활성화하지 않으며 패키지 데이터나 권한을 공개하지 않습니다.
초기 PostgreSQL 자격 증명 구성도 플랫폼이 소유하며, 패키지는 해당 자격 증명을 생성하거나
읽거나 공개하거나 교체할 수 없습니다.
Core Pantheon 시작 과정은 패키지 중립 저장소를 통해 보존된 패키지 활성화 상태를 읽습니다. 검토된
배포 패키지가 설치되고 활성화되면 기존 이벤트 버스 구독을 시작하기 전에 조립 과정이 결정론적
권고 프로바이더를 Njord에 연결합니다. 또한 활성 온톨로지 release에 속하는 보존된 완전한 USD
관찰을 시간순으로 최대 1,000개 복원합니다. 이 재시작 hydration은 과거 finding을 다시 게시하지
않고 프로바이더 기준선과 Njord의 대화 근거를 재구성합니다. 패키지 누락, 비활성 상태 또는
프로바이더 불일치는 연결을 비활성 상태로 유지하거나 일관되지 않은 시작을 차단합니다. 에이전트를
직접 호출하거나 작업 권한을 변경하지 않습니다.
공유 Pantheon 대화 진입점은 검증된 운영자 로캘을 Njord의 턴별 프롬프트 조립에 전달합니다.
로캘은 표현에만 영향을 주며 패키지를 활성화하거나 권고 사실 또는 작업 권한을 바꿀 수 없습니다.
넓은 범위의 Njord 응답은 scope 개수만 공개합니다. 인증된 질문이 정확한 scope를 명시한
경우에만 facts 또는 설명에 해당 scope 식별자를 포함합니다.
넓은 범위의 Freyr 응답도 resource 개수만 공개합니다. 인증된 질문이 정확한 resource를
명시한 경우에만 facts 또는 설명에 해당 resource 식별자를 포함합니다.
권위 있는 USD 관찰만 `amount_usd` 전문가 ingress로 들어갑니다. 다른 원본 통화는 공개 제어가
적용된 analytics에서 계속 사용할 수 있지만, 권위 있는 환산 없이는 Njord 권고 기준선에
포함되지 않습니다.
루트 테스트 실행기는 독립 배포 CLI를 소스 경로에서 가져올 수 있지만, CLI는 uv workspace 밖에
유지되며 비용 거버넌스 패키지 조립의 일부가 되지 않습니다.

## 대상 패키지 계약

아래 계약은 승인된 설계 목표이며 아직 소스에 존재하지 않습니다. 전달 계획의 W2가 구현과 집중
검증을 소유합니다. `VerticalDescriptor`는 작은 식별자 및 활성화 기록으로 유지하고 온톨로지와
자산 필드는 별도 패키지 매니페스트에만 둡니다.

### VerticalPackageManifest

매니페스트는 실행 정책을 중복하지 않고 기존 trusted extension 식별자를 확장합니다.

| 필드 | 계약 |
|------|------|
| `extension` | 패키지 id, 버전, 보관 다이제스트, 출처 및 호스트 범위를 포함한 기존 `ExtensionManifest`입니다. |
| `vertical_id` | `VerticalDescriptor`와 일치하는 안정적인 `cost-governance` 식별자입니다. |
| `asset_manifest_sha256` | 정규 패키지 리소스 매니페스트의 다이제스트입니다. |
| `ontology_release_range` | 호환 가능한 호스트 온톨로지 release 범위입니다. 활성화는 하나의 exact release 다이제스트를 확인합니다. |
| `semantic_profile_sha256` | 패키지가 사용하는 쿼리 프로필과 exact 선언 또는 함수 참조의 다이제스트입니다. |
| `required_provider_bindings` | 활성화 전에 제공해야 하는 안정적인 Protocol 연결 이름입니다. |
| `capability_ids` | 중첩된 `CapabilityBundle`의 exact id이며 extension 매니페스트와 일치해야 합니다. |

### VerticalPackageBundle

변경할 수 없는 번들에는 검토되고 시작할 때 검증할 수 있는 객체만 포함합니다.

- shadow-first `VerticalDescriptor` 하나
- `VerticalPackageManifest` 하나
- exact 활성 온톨로지 release에 대해 확인된 의미 프로필 하나
- 파싱하고 스키마를 검증한 Rule, Policy, `ActionType` 기록 및 Workflow
- 결정론적 후보와 가드 프로바이더 등록
- 자격 증명이 아닌 선언된 프로바이더 요구 사항
- 탐색과 기존 대상 참조를 위한 선택적 중첩 `CapabilityBundle`

번들에는 실행기, 승인 구현, 역할 재매핑, 변경 가능한 상태 또는 실제 비밀이 포함되지 않습니다.

### 활성화 파이프라인

1. 이미지 조립이 검토된 패키지 코드를 가져옵니다.
2. trusted-artifact 설치기가 발행자 신뢰, 보관 다이제스트 및 호스트 호환성을 검증합니다.
3. 패키지 로더가 리소스 매니페스트를 검증하고 모든 선언적 자산을 파싱합니다.
4. vertical 런타임이 id, 스키마, 교차 참조, 중복 소유권 및 필수 프로바이더 연결을 검증합니다.
5. 확장은 비활성 상태로 기록됩니다.
6. 권한이 있는 활성화 요청이 변경할 수 없는 base와 활성화된 패키지에서 런타임 후보를 다시 만듭니다.
7. 모든 검증이 성공한 경우에만 후보 런타임을 원자적으로 게시합니다.
8. 규칙과 작업은 별도 promotion 근거가 통과할 때까지 shadow 모드로 유지됩니다.

설정에서는 작업 영역이 비활성 상태여도 설치된 패키지의 가용성, 활성화 상태, 버전 및 범위가
제한된 실패 이유를 표시합니다. 소유자는 정확한 revision을 사용하는 데이터베이스 함수를 통해
`enabled`만 변경할 수 있습니다. 이 함수는 manager에서 파생된 활성화 행을 갱신하고 보존되는
수명 주기 영수증을 하나의 트랜잭션으로 추가합니다. 설치되지 않은 패키지를 설치하거나, 사용할 수
없는 패키지를 사용할 수 있게 만들거나, 비용 데이터 접근 권한을 부여하거나, 작업을 승격할 수는
없습니다.
인증과 비용 데이터 접근에 성공하면 패키지를 사용할 수 없는 경우에도
`GET /cost-governance/availability`는 타입이 지정된 가용성 및 활성화 상태와 함께 HTTP 200을
반환합니다. 데이터를 제공하는 Cost Governance 화면은 패키지 활성화가 유효해질 때까지 HTTP 404를
유지합니다.
공유 Console 전송 계층은 명시적으로 분류된 source-gate 실패만 사용할 수 없는 변환 결과로
처리합니다. 일반 `503`은 운영 오류로 유지하며 비용 거버넌스가 단순히 구성되지 않은 것처럼
표시하는 데 사용할 수 없습니다.
클라이언트는 동시에 발생한 매니페스트 읽기를 하나로 합치고 성공 결과를 최대 15초 동안만
재사용합니다. 다음 source-gate 읽기는 기한이 지난 출처 정보를 재검증하므로 Operator Service가
다시 시작되거나 구성이 복구된 뒤에도 Cost Governance가 이전의 사용할 수 없음 상태에 고정되지
않습니다.
경로가 소유한 디코더는 해당 읽기가 시작된 뒤에만 로드되므로 관련 없는 감사, 에이전트 활동,
분석 및 보고 디코더가 초기 Cost Governance Console 경로에 포함되지 않습니다.
Cost Governance 디코더는 버전이 지정된 `CostReadinessReason` 전체 어휘를 수락하고 알려진
각 사유를 영어와 한국어 카탈로그로 표시합니다. 알 수 없는 사유는 저하된 근거를 숨기지 않고
확인할 수 있는 계약 오류로 유지합니다.
집계 공개 정책에서는 리소스 후보 근거 수가 0보다 커도 후보 화면을 사용할 수 없는 상태로
유지할 수 있습니다. Console은 후보 행이나 프로바이더 식별자를 표시하지 않고 서비스 요약
모드와 형식화된 사유를 보여 줘야 합니다.
패키지는 로컬 coordinator와 배포된 예약 작업에 범위가 제한된 분석 명령 하나를 제공합니다.
느린 Usage Details 목록 API 대신 검증된 Cost Management Query 경로를 재사용합니다.
하나의 UTC clock이 자격 증명 수락, 모든 프로바이더 요청 기한, 기록된 수집 시각을 함께
제어합니다. 프로덕션은 현재 UTC를 사용하며 결정적인 테스트와 재생은 기한을 바꾸지 않고
고정 clock을 주입할 수 있습니다.
영속 실행 증적과 읽기 변환 결과는 최신성과 원본별 준비 상태를 보고하므로 일부 실행은 전체 정상
상태를 주장하지 않고 사용 가능한 facet만 표시할 수 있습니다. 현재 partial 실행 또는 현재
snapshot을 보존한 refresh 실패는 degraded-ready loop 이벤트를 내보내되 사용할 수 없는 facet과
실패 시도를 명시적으로 유지합니다. snapshot이 없거나 오래되면 준비되지 않은 상태로 남깁니다.
Operator HTTP surface 선택은 정확한 canonical enum 값만 비교하며 자연어를
해석하지 않습니다. 두 경로 모두 패키지를 활성화하거나
사례를 만들거나 승인, 실행 또는 승격 권한을 부여하지 않습니다.
명시적인 Sample 경로는 비용, `optimization_case`, `outcome` 화면마다 서로 다른
`synthetic-preview` 레코드를 선택합니다. 이 레코드는 화면 표현만 검증하며 효과 정산을
입증하거나 패키지 활성화, 비용 데이터 접근 또는 Live 출처 상태를 변경하지 않습니다. Console은
완전한 `effect_verified` Sample 금액을 합산하고 Sample 추천 절감액과 비교할 수 있지만 중간 정산,
SLO 회귀 및 단위 경제 값은 사용 불가 상태로 유지합니다. 보존된 비용 관찰만 포함한 Live 변환
결과는 이후 단계 화면에 공개 가능한 비용 기준과 레코드 건수를 표시할 수 있지만, 이 값은 관찰
근거로 남으며 사례, 추천, 절감액 또는 정산으로 바뀔 수 없습니다.
진입 번들 측정값은 정확한 Console 및 upstream revision에 결속됩니다. 해당 입력을 바꾸는 rebase
또는 통합이 있으면 크기 근거를 재사용하기 전에 다시 측정합니다.

설치, 업그레이드 및 롤백은 비공개 배포 실행기의 별도 보호 워크플로를 사용합니다. 워크플로는
수명 주기 함수를 호출하기 전에 보호된 `main`, 필수 CI, 정확한 release 소스, 서명된 이미지
다이제스트 및 배포된 Cost Governance 작업을 검증합니다. 고정된 패키지 도구 체계의 lockfile
고정 모드에서 정확한 release wheel을 다시 빌드합니다. 지원되지 않는 빌드 호출, lock 표류 또는
여러 개로 해석될 수 있는 wheel 출력은 Azure 인증이나 수명 주기 상태 변경 전에 실패합니다.
성공한 모든 증적에는 모든 요청 입력의
정규 다이제스트가 포함됩니다. 같은 요청 ID를 다른 작업, 아티팩트, 소스 개정, 런타임 구성,
행위자, 원하는 활성화 상태 또는 예상 개정에 재사용하면 멱등성 충돌로 처리됩니다. 입력이 정확히
같은 재시도는 현재 활성화 상태를 다시 표시하지 않고 원래 증적을 반환합니다.

예약된 관측 내보내기는 개발 플랫폼 데이터베이스를 읽는데, 구독 거버넌스가 업무 시간 외에 이
데이터베이스를 중지합니다. 내보내기는 활성 pin을 확인하기 전에 drift 감지와 같은 제한된 데이터베이스
전원 창을 엽니다. Stopped 서버에 대한 클레임을 먼저 기록하고 시작해 Ready가 될 때까지 기다리며, 자체
클레임에 이 실행이 시작했다고 기록된 경우에만 서버를 다시 중지합니다. 공유 동시성 그룹이 drift 감지와
내보내기가 서로 사용 중인 서버를 중지하지 않도록 합니다.

내보내기는 활성 release의 적용 시각 이후로 잘린 제한 창 안에 보존 중이고 삭제되지 않은 비용 공개 감사
범위와, 위험 결정·intent·terminal 감사·outcome으로 이어지는 완전한 shadow 작업 계보가 하나 이상 있을
때만 원본 배치를 보존합니다. 그렇지 않으면 완전한 관측이 없다고 보고하고 원본 attestation, 업로드,
가져오기를 건너뛰지만, 대상이 계속 차단된 검토 전용 결과는 여전히 attest합니다. 에피소드를 합성하지
않으므로 빈 창은 표본 수를 늘릴 수 없습니다.

독립 promotion 검토는 별도의 Core 소유 append-only 저장소와 보호된 workflow를 사용합니다.
workflow는 최종 attested campaign 결과를 검증하고 exact 활성 package release로 준비 상태를 다시
계산하며, 하나의 대상을 기록하기 전에 활성 pin을 다시 읽습니다. 각 검토는 모든 대상에 공통인
campaign artifact digest, 대상별 report digest, 인증된 검토자 신원, 결정, 근거 설명, 근거 참조 및
검토 시각을 연결합니다. 기록은 승인, 실행 및 promotion 권한을 `false`로 고정하며 package
enablement나 `ActionType` 또는 `Workflow` mode를 변경할 수 없습니다.
인증된 검토자는 대소문자를 구분하지 않고 attested campaign workflow의 최초 행위자 및 재실행
행위자 모두와 달라야 합니다. 동일 요청 재생은 저장된 payload와 모든 정규화 열이 같은 동안에만
멱등성을 인정합니다. 서버가 생성한 검토 및 보존 시각은 요청 입력이 아닙니다. 보존 기간이 같은
재생은 원래 시각을 담은 증적을 반환합니다.

## 자율 런타임 인계

패키지는 기존 에이전트 choreography에 타입이 지정된 입력만 내보냅니다. 패키지 가드의 허용은
후보가 다음 단계로 진행할 수 있다는 뜻이며 권한이 부여되었다는 뜻이 아닙니다. 규칙에 정적 비용이
선언되어 있으면 이를 우선 사용합니다. 추정기 실패, 오래된 데이터 또는 근거가 없는 SKU는 비용을
알 수 없는 상태로 만들며 권한을 높일 수 없습니다. 전체 온톨로지 탐색, 에이전트 순서, 제한된 복구
순서, 효과 정산 및 학습 루프는 [FinOps 자율 운영](finops-autonomous-operations-ko.md)에
정의되어 있습니다. 공유 `ResponseOutcome` 계약은 원래 실행 허용 결정과 효과 검증을 구분합니다. 실행 허용을 알 수 없는 W0 픽스처는 `abstain`을 명시하며 검증되지 않은 효과만으로 실행 허용이나 기술적 실패 학습 라벨을 만들어 내지 않습니다.

비용 및 용량 전문가는 Huginn이 검증한 시각과 신원만 소비합니다. `occurred_at`을 먼저 사용하고
그다음 신뢰된 `ingested_at`을 사용하며, 이벤트 묶음의 `resource_id`를 권위 있는 값으로 봅니다.
속성 사본은 묶음 값과 같을 때만 수락합니다. 리소스 신원이 충돌하면 보이는 동작 근거와 함께
거부합니다. Njord는 활성화 판독기가 연결되지 않으면 안전하게 닫히고, Freyr는 Njord 비용 근거가
최신이며 graduation 범위와 상관관계가 있을 때만 용량 권고에 첨부합니다. 각 전문가는 health에
유입 상태와 거부 카운터를 보고합니다.

## 호환성과 롤백

마이그레이션은 일괄적인 import 변경 대신 중첩 기간을 사용합니다.

- 패키지 소비자가 `fdai_cost_governance`로 이동하는 동안 Core는 기존
  `fdai.core.verticals.cost_governance` facade를 유지합니다.
- 동등성 테스트는 같은 고정 후보를 두 구현에서 평가하고 전환 전에 같은 결정과 이유를 요구합니다.
- Rule, Workflow, Event 및 `ActionType`의 안정적인 id는 파일이 이동해도 바뀌지 않습니다.
- 패키지를 비활성화하면 변경할 수 없는 base 런타임에서 다시 빌드해 패키지 등록을 제거합니다.
- 호환되지 않는 패키지는 설치된 비활성 상태로 유지하며 두 번째 구현을 활성 fallback으로 사용하지 않습니다.
- 롤백은 이전 검토된 패키지 버전을 선택해 런타임을 다시 빌드합니다. 이전 작업을 replay하지 않습니다.

모든 운영 조립이 새 네임스페이스를 사용하고, N-1 호환성 검사가 통과하며, 이전 패키지 버전을
감사나 이벤트 계약 변경 없이 복원할 수 있다는 롤백 근거가 있어야 Core 호환 facade를 제거할 수
있습니다.

Rule 카탈로그 스냅샷 저장소와 초안 검토 전달은 공유 Core platform 서비스로 유지합니다. 선택적
저장소 계정과 rule-watcher 설정은 비용 거버넌스 패키지 매니페스트, 활성화 상태, 프로바이더
연결 또는 승격 권한에 포함되지 않습니다.

## 실패 동작

| 실패 | 필요한 결과 |
|------|-------------|
| wheel 부재 또는 비호환 | 패키지는 unavailable이며 기본 FDAI는 비용 거버넌스 등록 없이 시작합니다. |
| 자산 다이제스트 또는 스키마 불일치 | 활성화를 차단하고 현재 런타임을 바꾸지 않습니다. |
| 필수 프로바이더 연결 누락 | 범위가 제한된 이유와 함께 패키지를 unavailable로 유지하고 일부 규칙만 로드하지 않습니다. |
| 온톨로지 release 또는 의미 프로필 불일치 | 활성화를 차단하고 쿼리 프로필이나 자산을 게시하지 않습니다. |
| Rule, Action, Workflow, Capability 또는 vertical id 중복 | 게시 전에 활성화를 차단합니다. |
| 수명 주기 release guard를 평가할 수 없음 | transaction을 롤백하고 활성화 revision과 현재 pin을 바꾸지 않으며 성공 증적을 만들지 않습니다. |
| Azure Cost Management가 `429`를 반환함 | 프로바이더가 유효한 재시도 대기 시간을 제공하고 그 시간이 요청 기한 안에 있을 때만 읽기를 한 번 재시도합니다. 그렇지 않으면 관측을 저장하기 전에 실패로 종료합니다. |
| 비용 행에 숫자 0이 포함됨 | 0을 유효한 측정 사실로 보존합니다. 필수 field가 없거나 `null` 또는 빈 문자열일 때만 누락으로 판단합니다. |
| 프로바이더 서비스 레이블의 대소문자가 배포 허용 목록과 다름 | 프로바이더 레이블의 앞뒤 공백을 제거하고 case-fold 처리한 뒤 정규 허용 목록과 비교합니다. 실제로 알 수 없는 서비스는 cursor를 쓰기 전에 계속 실패합니다. |
| 오래되거나 불완전한 비용 관측 | 탐지기는 결과를 보류하거나 알 수 없음 근거를 명시적으로 내보냅니다. |
| 추정기 시간 초과 또는 지원되지 않는 SKU | 비용을 알 수 없는 상태로 유지하며 권한을 높이지 않습니다. |
| 작업 중 패키지 비활성화 | 새 후보는 중단하고 수락된 작업은 기존의 safe-to-retry 수명 주기를 따라 최종 감사에 도달합니다. |
| 효과를 독립적으로 관측할 수 없음 | 운영 성공은 검증되지 않은 상태로 남고 기존 보류 또는 복구 경로를 따릅니다. |

## 비목표

- 에이전트 추가, 제거 또는 이름 변경
- Forseti, Var, Thor, Heimdall, Vidar, Saga 또는 Odin을 패키지가 대체하도록 허용
- 런타임에 임의 wheel 코드를 다운로드하고 실행
- 테넌트 예산, 자격 증명, 엔드포인트 또는 promotion 상태를 소스 제어로 이동
- 패키지 활성화를 작업 적용 권한으로 취급
- 별도 승인된 범위가 생기기 전에 비 Azure 프로바이더 어댑터 구현

## 관련 문서

| 자세히 알아볼 내용 | 문서 |
|--------------------|------|
| 구독 분석 및 리소스 효율 패키지 동작 | [FinOps 리소스 효율 및 SKU 결정](finops-resource-efficiency-ko.md) |
| 전달 순서와 종료 근거 | [FinOps 패키지 전달 계획](../fork-and-sequencing/finops-package-delivery-plan-ko.md) |
| 온톨로지와 15개 에이전트 자율 운영 | [FinOps 자율 운영](finops-autonomous-operations-ko.md) |
| 이 설계의 구현 상태 | [FinOps Package Architecture implementation ledger](../../roadmap-implementation/architecture/finops-package-architecture.md) |
| 기존 확장 trust와 기능 수명 주기 | [기능 번들 수명 주기](capability-bundle-lifecycle-ko.md) |
| 현재 vertical 온보딩 연결부 | [범위 확장](../fork-and-sequencing/scope-expansion-ko.md#38-vertical-registry-new-domain-onboarding-seam) |
| 비용 권한 입력 | [실행 모델](../decisioning/execution-model-ko.md) |
| 고정 에이전트 소유권 | [에이전트 Pantheon](../agents/agent-pantheon-ko.md) |
| 비용 이미지 및 패키지 핀 드리프트 처리 | [개발자 워크플로 보증](../deployment/developer-workflow-assurance-ko.md) |
