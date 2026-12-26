---
title: 프로젝트 구조
translation_of: project-structure.md
translation_source_sha: eee64c419c21b1e7bb67033e61ae535a4e07fa11
translation_revised: 2026-11-30
---
# 프로젝트 구조

> **Pure-Rust 워크스페이스 전환:** [ADR-0005](decisions/0005-pure-rust-runtime-cutover-ko.md)에
> 따라 FDAI는 28개 크레이트 규모의 Pure-Rust Cargo 워크스페이스(`crates/`, `services_rs/`,
> `console_rs/`, `lifecycle_rs/`, `extensions_rs/`, `tools_rs/`, `benchmarks_rs/`, `migrations/`,
> `deploy_rs/`)로 동작합니다. 물리적 크레이트 소유권은 [코드 맵](code-map-ko.md)과
> [다중 서비스 저장소 레이아웃](multi-service-repository-layout-ko.md)을 참조하세요. 과거 경계
> 메모에 언급된 기존 Python 모듈은 `_archive/python/`에 읽기 전용 보관되며 대응하는 Rust
> 크레이트로 구현되었습니다.

독립적인 로컬 공급업체 앱은 `services_rs/`나 `console_rs/` 내부가 아니라 Lifecycle Hub 및
에이전트(`lifecycle_rs/hub/`, `lifecycle_rs/agent/`) 옆의
[`lifecycle_rs/release-hub/`](../../../lifecycle_rs/release-hub/)에 있습니다. 해당 크레이트는
루트 [`Cargo.toml`](../../../Cargo.toml) 워크스페이스에 등록되며 `cargo test -p fdai-release-hub`
및 `fdai-xtask`로 검증합니다. 이 워크스페이스 등록은 애플리케이션 서비스를 추가하거나 AKS Commerce,
Cost Governance, 진단 기능을 활성화하지 않습니다. 로컬 전용 신뢰 경계는
[Release Hub](../../../lifecycle/release-hub/README.md)를 참조하세요. 워커는 정규화한 의도 envelope의 보존·삭제를 담당하고, Core는 제안·승인·비공개 그래프·읽기 권한을 담당하며 매니페스트에 기록된 제한된 함수로만 정확한 레코드 하나를 읽습니다.

이 시스템은 하나의 웹 앱이 아니라 **headless 컨트롤 플레인 + 얇은 콘솔 + ChatOps**입니다. 이 문서는 검증된 5개 서비스 기준선과 독립 패키지 시스템 지식 서비스 후보의 모듈 경계, 의존성 방향, 조립 및 저장소 규칙을 정의합니다. 공유 서비스 계약 SDK는 권한을 부여하지 않는 `RuntimeScopeReceipt`를 소유하며, 서비스가 소유하는 모든 진입점은 시작 전에 이 증적을 하나 내보내 제품 목적, 실행 위치 및 허용된 완전한 기능 행을 결속하되 프로바이더 상태나 성공을 주장하지 않습니다. 공유 온톨로지 코드는 프로덕션 라우팅 및 탐지 제어의 고정된 절대 범위 레지스트리를 소유하고, 런타임과 전달 계층은 활성 값을 버전이 지정된 구성에 유지하며 새 권한 경로를 가져오지 않습니다. Post-turn 런타임 스킬 초안은 스킬을 활성화하지 않고 정규화된 검증 근거 참조를 제안 식별자, 영속 저장소 및 감사 메타데이터에 보존합니다. 조립 패키지는 서명된 스킬을 서명된 스킬 번들보다 먼저 다시 만들고, 두 후보가 모두 검증된 뒤에만 읽기 전용 공개 스냅샷 두 개를 게시하는 비활성 시작 도우미도 제공합니다. Core 시작은 신뢰 아티팩트 저장소와 배포가 제공하는 신뢰 루트가 조립되기 전까지 이 도우미를 호출하지 않습니다. Bootstrap은 후보를 평가하거나 게시하기 전에 Norns 룰 힌트를 현재 discovery-activation 결정 뒤에 결속합니다. 패키지 release 카탈로그는 도달 가능한 소스 개정 번호에만 고정하며 파생 소스 게이트는 커밋 전과 CI에서 기록된 모든 소스 blob을 비교합니다. 소유 설계 원본만 바뀌면 upstream 통합 뒤에 다시 생성하여 카탈로그 레코드는 유지하고 원본 약속값과 집계 다이제스트만 최종 병합 blob 및 도달 가능한 보호 main 개정 번호에 맞춥니다. 질문은행과 CQAS 산출물도 정확한 원본 카탈로그에서 의존성 순서에 따라 전체를 다시 생성하며 다이제스트만 수동으로 수정하지 않습니다. 확인된 인시던트 생성은 전용 논리 토픽의 버전이 지정된 권한 없는 요청으로 Operator/Core 경계를 통과합니다. Operator는 인증, 원본 초안 재검증 및 영속 수락을 소유하고 Core만 인시던트 수명 주기와 감사 레코드를 기록합니다. 워크플로 카탈로그 로드는 신호 트리거가 관찰 `SignalType` 레지스트리로 해석되었는지, 요청/명령 워크플로 트리거 어휘로 해석되었는지도 기록합니다. 이는 계약 메타데이터일 뿐이며 새 런타임 권한 경로를 추가하지 않습니다. 물리 패키지 소유권은 [다중 서비스 저장소 레이아웃](multi-service-repository-layout-ko.md), 로컬 및 배포 topology는 [App 형태](../../../.github/instructions/app-shape.instructions.md)를 참조하세요. 공유 `fdai_service_contracts.post_turn_review` 모듈은 versioned cross-service wire seam입니다. Operator composition은 post-turn review 요청을 발행하고 Core Bragi만 review 묶음을 발행하므로 검토, 라우팅, 소유권은 Core와 Pantheon에 남습니다.

Core의 `ontology_platform/anti_hallucination_guards.py`는 계획 피연산자, 평가 점수의 신뢰도,
빈 결과, 상충하는 관측, 시간 범위, 경쟁 인과 가설, 캐시된 읽기, 문서 추출을 검증하는
결정론적 기본 함수를 소유합니다. 이 함수들은 권한을 부여하지 않습니다. 함수를 내보내는 것만으로
프로덕션 읽기 경로에 연결되거나 에이전트의 권한이 바뀌지는 않습니다.

작업 흐름 작성 커밋은 자체 감사 테이블과 서비스 마이그레이션 소유권 항목을 가진 전용 Operator PostgreSQL 모듈에 위임됩니다. 제품군 facade는 커밋된 초안 또는 바인딩 요청만 라우팅하며 여전히 실행기, 게시 또는 승격 권한을 부여하지 않습니다.
Core는 발견 근거 판정과 `ontology_platform/inventory_projection_bounds.py`의 정규화 작업량 검사를
담당하며, 인코딩된 레코드의 바이트 사전 검사는 전달 계층에 남습니다. 런타임은 제한된 UTC 및
단조 시계 허용 구간과 같은 레코드의 Settings 개정 검사를 담당합니다. 에이전트는 최종 게시를
소유하고 기존 비공개 예산 도우미가 예약 완료와 반환을 처리합니다. 서비스, 증명 발급자 또는
권한을 추가하지 않습니다. Core의 `ontology_platform/operational_history_lifecycle.py`는 검증된
현재 Resource incarnation에 연결할 수 없는 관측을 나타내는 `NoCurrentIncarnationError`를
정의합니다. PostgreSQL 관측 어댑터는 연결할 수 없을 때 이 오류를 발생시킵니다. 대기 중 복구는
해당 관측의 실패를 집계하고 이벤트를 게시하지 않지만, 나머지 관측은 계속 처리합니다.
컨트롤 루프의 종료 처리는 정상 실행뿐 아니라 충돌, 실행 전 근거 기록 실패, 워크플로 안전장치
미충족으로 조기에 보류할 때도 원래 승인 판정을 전달합니다. 내부 종료 메서드는 형식이 지정된
이 값을 필수로 받으며, 효과를 평가할 수 없다는 이유로 판단 보류 값으로 바꾸지 않습니다.
스칼라 결과 리비전 검증도 원본 검증, 재구축과 예측 평가 전에 원래 판정과 실행 모드를
보존합니다. 이는 기존 소유 경계 안의 출처 검증이며 새 실행 권한이나 프로덕션의 보관 Pattern
연결을 추가하지 않습니다.
인과 조사 계획의 컴파일, 토폴로지 근거 검증, 점수 계산은 Core의 기계적 처리 구성요소로
유지됩니다. `ontology_platform/causal_topology.py`는 토폴로지 차이 정보에 보존된 권한 검증
완료 과거 그래프에서 정확한 방향의 의존 경로를 확인합니다. 런타임 적응형 텔레메트리는
이벤트 시점의 근거와 영속 실행 시간 상한을 분리하며, 인과 증적 어댑터는 독립적으로 관측한
Resource가 Thor ActionRun의 대상과 일치하는지도 확인합니다. 출처나 개입 연결이 없으면
계속 사용 불가 상태로 유지합니다. 이 수정은 에이전트, 프로바이더, 실행 경로를 추가하지 않습니다.
T1 인시던트 맥락은 이제 `rca/historical_graph.py`에서 보존된 이중 시간 개정을 읽습니다.
이벤트 시점과 지식 시점을 분리하고, 정확한 출처 release 및 세대, 주변 그래프 상한,
감사 기록의 그래프 참조를 보존합니다. `Container.causal_closure_observation_source`는 독립적으로
인증된 결과를 기존 shadow 인과 런타임에 연결할 수 있으며, 메트릭 수집 없이 결과만 처리하는
런타임도 지원합니다. 출처는 보존된 근거의 접근 권한을 다시 확인합니다. Event는 조회를 시작하는
키일 뿐 결과나 권한 주장이 아닙니다. 결과 출처가 연결되지 않으면 사용 불가 상태를 명시합니다.
정규 JSON 비교로 저장 후에도 변환 결과의 재실행을 유지합니다. 순수 `rca/evaluation.py` 평가기는
독립적으로 정답이 지정된 사례의 분모를 기록하고 시험 데이터의 점수와 운영 근거를 구분합니다.
로컬 PostgreSQL 신뢰성 테스트는 런타임 DB가 아니라 격리된 검증 클러스터와 작업 소유 스키마를
사용합니다.
수렴 가능한 텔레메트리 조사는 작업자 메모리의 가변 상태 대신 기존 프레임, 개정, Process 기록,
코덱에 실제 관측을 불변 상태로 보존합니다. `adaptive_revision.py`는 기존 계약 facade를
유지하면서 정규 개정 생성을 소유합니다. 아직 관측하지 않은 레시피만 예약하며 마지막 미관측
가설도 검증된 후보 게이트웨이를 사용합니다. RCA 인용은 조사 상태와 연관성 수준의 근거 등급을
유지합니다. 새 사건 경로는 잔여 T2 추론 전에 과거 T1 근거를 수집하고 근거가 확인된 인용만 전달합니다.
`rca/citations.py`는 파서, 근거 검사, 조정기가 공유하는 크기 제한 및 정확한 인용 수락을 담당합니다. [근본원인 분석](../rules-and-detection/root-cause-analysis-ko.md#가설-생성-책임과-근거-수락)은 Forseti의 책임과 모호한 참조, 상충하는 사실, 불완전한 과거 근거 재사용, 지원하지 않는 T2 계보의 판단 보류를 정의합니다. 에이전트나 실행 경로를 추가하지 않습니다.
`build_semantic_query_runtime(causal_competitor_source=...)`는 최종 메트릭 결합을
위해 독립적으로 검증되고 서버 범위에 결속된 평가 출처를 받습니다. 요청은 리소스, 메트릭 개념,
토폴로지와 출처 식별자, 시간, 경쟁 가설 집계를 정확히 고정합니다. 노드 JSON은 이 평가를
만들 수 없으며 출처가 없거나 사용할 수 없으면 이유를 명시하고 판단을 보류합니다.
`semantic_query_metric_bindings.py`가 메트릭 처리기의 조립을 응집된 단위로 소유하므로
공개 의미 쿼리 facade는 기존 구조적 크기 상한을 유지합니다. 이 분리는 호출자 API,
기능 기본값, principal 범위 또는 근거 권한을 변경하지 않습니다.
진단용 온톨로지 후보 선택은 조립이 소유하는 의미 계획 경로로 유지됩니다. 프롬프트 프로필이
검토된 모델 역할과 reasoning effort를 선택하고, Core는 principal 매니페스트를 기준으로 보안
판독기가 권한을 확인하는 스키마 검증 형식 절만 받습니다.
최근 Resource 변경 이어 읽기는 Core의 온톨로지 플랫폼과 persistence 모듈 안에 남습니다. Operator는 불투명 참조를 전달하는 route만 노출하고, Core가 이어 읽기 본문, keyset cursor, 만료, 재권한 확인 및 PostgreSQL 저장을 소유합니다.
단독 운영자 프로덕션 승인 프로필 배선은 전용 모듈로 분리되어 있습니다. `crates/contracts/fdai-contracts/src/approval_profile.py`는 Core와 Operator가 공유하는 권한 중립 개정 형태, 다이제스트, 정족수, 승인자 규칙을 소유합니다. `core/risk_gate/approval_profile.py`는 이 순수 계약을 다시 내보내고 Core의 자율성을 높이지 않는 운영자 정책 입력만 소유합니다. `runtime/approval_profile.py`는 Mimir의 활성 승인 정책 관리 개정에서 포인터 우선 런타임 선택을 소유하고, `FDAI_APPROVAL_PROFILE_JSON`과 `FDAI_APPROVAL_PROFILE_PATH`는 부트스트랩 폴백으로만 유지합니다. `agents/_framework/var_approval_profile.py`는 다이제스트가 검증된 고정 개정에 대한 Var의 티켓 수락과 승인자 검사를 소유합니다. ControlLoop, HIL 재개, Forseti, Var, Thor, Operator 콜백은 같은 고정 프로필 개정을 메타데이터로 전달하므로 이후 활성화 변경이 진행 중인 HIL 보류 항목을 다시 쓰지 않습니다. 저장된 승인 개정을 재생할 때도 해당 개정과 다이제스트에 대한 Mimir 활성화 이력 행이 있어야 하므로, 승인 대기 중인 제안은 스스로 권한을 부여할 수 없습니다. 이 모듈들은 실행기 권한을 부여하거나 고정 에이전트 역할을 바꾸지 않습니다. Operator 재정의 승격도 같은 분리를 따릅니다. `promotion_override.py`는 Thor의 재정의 기록기를, `promotion_review.py`는 디스패치 시점의 증적과 프로필 검사를, `state_store_override_authority.py`는 영속 Var 영수증 검증을, `promotion_attestation.py`는 정규 승인 다이제스트를 소유합니다. 정책 관리도 같은 분리를 따릅니다. `fdai_service_contracts.policy_administration`은 형식화된 요청과 활성화 계약을 소유하고, Operator IAM 제품군의 `policy_administration.py` 경로는 인증 후 요청을 게시하기만 합니다. 개정의 검증, 서명, 저장, 활성화는 Mimir의 `agents/_framework/mimir_policy_administration.py`만 수행합니다. 결정 측 허용 정책 고정은 `core/risk_gate/operator_policy.py`에 남고, OPA 기반 평가기는 `delivery/policy_admission.py`에 있으며 런타임 조립이 주입합니다. 에이전트는 전달 어댑터를 가져오지 않습니다. T0, T1, T2, 운영자 요청 HIL 보류는 고정된 운영자 정책 다이제스트를 전달하고, 전체 권한 개발 범주 재개는 실패 시 안전하게 차단하는 재검증으로만 현재 정책을 의도적으로 다시 읽습니다. 승인 주체 중복 제거는 Core의 `core/hil_resume`에 둡니다. `subject_index.py`는 주체당 열린 요청 1건 점유, 관찰 요약, 반려된 주체의 운영자 재오픈을 맡고 `subject_cleanup.py`는 이전 중복을 보고 먼저 하는 방식으로 대체합니다. Operator는 주체 인덱스에 쓰지 않습니다.
연속 all-kinds 관계 이어 읽기는 이미 검증된 계획 묶음 위의 shadow 전용 상태로 Core 대화 모듈에 남습니다. Operator route나 기본 답변 동작은 추가하지 않습니다. MSRC CSAF 취약점 평가, Codename MDASH 패리티 및 15인 에이전트 판테온 사전 예측(`core/security/csaf/`, `core/security/code_findings/mdash_harness.py`, `core/security/code_findings/mdash_prove_and_cohort.py`, `delivery/msrc_csaf_assessment_cli.py`, 다이제스트 검증 샤드 20개 및 강화 검증 `C01`-`C50`, `V01`-`V60`, `Z01`-`Z60`, `Q001`-`Q100`, `M001`-`M100`, `P001`-`P100`에 걸친 2019-2026년 MSRC CSAF 레코드 9,058건 전체)와 드리프트 프로젝터 seam(`shared/providers/msrc_csaf.py`)도 Core, 전달 계층, 공유 프로바이더에 남아 Heimdall의 드리프트 및 예측 발행을 전송 계층과 분리된 shadow 전용으로 유지하며, Operator는 읽기 전용 `/msrc-csaf-controls` 변환 결과만 노출합니다.
컨테이너 종류 계보 그룹화는 Core 대화 컴파일과 일반 온톨로지 query handler가 나누어 소유합니다. 컴파일러는 검토된 컨테이너 종류를 선택하고, 보안 traversal은 타입 지정 계보 행을 내보내며, aggregate handler는 새 권한 없이 가장 가까운 루트 개수와 `ambiguous_membership`을 계산합니다.
남은 E9 연산자는 전용 Core 대화 helper에 누락된 선행 조건 결정을 보존하므로, 지원되지 않는 rank, aggregate, comparison, version, evidence, diagnose 및 path 행은 다른 연산의 계획으로 fallback하지 않습니다.
Metric window comparison 계획도 전용 Core 대화 helper에 격리됩니다. 형식 필드는 두 기간을 전달하고, query runtime은 기존 metric comparison node를 사용하며 실행 권한은 부여하지 않습니다.
Core의 컴파일된 답변 선택은 검토된 지표 레시피의 조회 구간 제한을 정확한 프레임 안내에
연결하는 책임도 맡습니다. 안내가 없거나 구간이 일치하지 않으면 답변을 계속 보류합니다.
현재 경로의 피연산자 출처 검사는 전용 Core 대화 helper에 남습니다. 모델이 제안한 계획의 신원은 텍스트, 이전 문맥, 결과 핸들 또는 서버 바인딩 증적에서만 수락되며, 서버가 만든 계획은 기존 권한 경계를 유지합니다.
잔여 추론 강화도 서버 신원, 계획 커버리지 및 검토된 프로바이더 속성 권한을 전용 Core helper에
유지합니다. 결속된 문맥 증적은 principal, 범위 및 온톨로지 release를 확인한 뒤에만 수락하며,
선택된 모든 Resource 유형이 경로를 검토한 경우에만 프로바이더 경로를 사용할 수 있습니다.
최근 변경 이어 읽기 저장소는 불투명 참조 하나를 원자적으로 선점하고, 대화 계층은 계속 읽기
전용이며 실행 권한을 부여하지 않습니다.
현재 경로 관계와 상태 검토 수렴도 같은 Core 대화 경계에 남습니다. 공개된 관계 계획은 공유 컴파일러에서 나오며, 독립 상태 검토는 Operator route를 추가하지 않고 facet 텍스트 대신 닫힌 의미 축을 비교합니다.
타입 제약 슬롯도 공유 계약과 Core 대화 경계에 격리됩니다. 서비스 계약 SDK는 버전이 지정된 판단 및
frame 필드를 소유하고, Core는 슬롯 커버리지, plan 커버리지, 기본적으로 꺼진 모델 스키마 노출을
소유합니다. 이 변경은 Operator route나 실행 권한을 추가하지 않습니다.
결과 핸들 신원 강화도 같은 분리를 따릅니다. 서비스 계약은 핸들 본문의 추가 필드와 생성된 wire view를
담당하고, Core만 봉인된 행 신원을 쓰고 보안 온톨로지 query로 다시 읽습니다. Operator와 Console은 계속
불투명 참조만 봅니다.
프로덕션 shadow 추론도 같은 분리를 따릅니다. 서비스 계약 SDK는 전달되는 `SemanticQuestionForm`을
소유하고, Core는 내용 없는 shadow 처리 결과와 비간섭 검사를 소유하며, 조립은 기본적으로 꺼진 프로덕션
shadow 설정이 켜졌을 때만 방향 판독기를 바인딩합니다. 이 변경은 Operator route를 추가하지 않으며
로컬 환경 밖에서 컴파일된 답변을 사용할 수 있게 만들지 않습니다. 강화 작업도 이 분리를 유지합니다.
저장하지 못한 shadow 기록은 로그로만 남고 계획된 답변을 바꾸지 않으며, 전달된 형식은 frame 모델에
도달하지 않고, 판단의 타입 슬롯은 frame에 바인딩되어 plan 커버리지가 이를 적용할 수 있습니다. 상태 저장소 싱크는 기록마다 서비스 자체의
이벤트 루프에 막힘 없이 예약하고, 다시 만든 frame은 조사 식별자를 유지하며, 피연산자 출처 검사는
탐색 끝점과 메트릭 리소스 ID도 읽습니다.
관계 실행 보류도 Core 대화 런타임 안에 남습니다. 컴파일된 계획의 빈 관계 탐색 출력은 독립 근거화가 빈
관계 결과로 답할 수 있음을 확인할 때까지 타입이 지정된 근거 보류가 되며, Operator 또는 문서 route에
새 권한을 주지 않습니다.
관계 방향 확인도 같은 Core 경계를 사용합니다. 블라인드 reader와의 불일치는 관계 역할을 바꾸는 대신
컴파일 전에 보류하며, Operator 또는 문서 route는 참여하지 않습니다.
스키마 선언 신원 검사도 Core 대화 컴파일 안에 남습니다. 근거화된 ObjectType이 명시된 스키마 주체와
다르거나, 과하게 인용된 주체에 다른 ObjectType 이름이 들어 있으면 조회 계획을 release하기 전에
보류합니다.
관계 앵커 검사도 Core 컴파일 안에 남습니다. 넓어진 컬렉션에서 탐색을 시작할 수 있는 컬렉션 범위 관계는
Operator 또는 문서 route가 답하기 전에 보류됩니다.
Resource Health 답변 조합도 같은 분리를 따릅니다. `ontology_platform`은 타입이 지정된
정확한 분모 행을 보존하고, `fdai_core_service`는 locale 표현과 검증기 보류를 소유하며,
Operator는 권한 없는 최종 답변과 기술 상세만 받습니다.
자체 상태도 같은 경계를 따릅니다. 일반 임계값, 신선도, 담당 경로, 알림 route, 대체 경로는
`config/self-health-signals.yaml`에 있고, `core/readiness/self_health.py`는 권한을 부여하지
않는 순수 판정을 수행합니다. 런타임 bootstrap은 전체 카탈로그와 알림 route의 일치를 검증합니다.
`core/readiness/self_health_runtime.py`는 신호 15개와 비식별화된 운영 상태 필드 8개의 정확한
exporter 범위를 요구하고, 신선도를 검사한 스냅숏 하나를 저장하며, 정상 값을 만들어 내지 않고
사용할 수 없는 수집원을 기록합니다. Operator는 인증된 Reader 역할의
`GET /operations/runtime-state` 변환을 통해 이 스냅숏을 제공합니다. 전달 어댑터는 명시적인
unavailable binding을 출처가 명시된 운영 메트릭으로 교체해야 합니다.
`delivery/self_health_sources.py`는 담당 프로세스, 최초 계층 판정 지연, 소비된 canary, 실제 검증기와 기본 교차검사의 관측을
연결합니다. 런타임은 수집원의 수명을 소유하고 추가 모델 검사 없이 수집을 직렬화합니다. Core는 canary 수명 주기의 감사를, 전달 계층은 재시도 신원을 담당합니다.
[운영 담당 문서](../operations/operating-and-verification-ko.md#남아-있는-수집원-경계)가 현재 수치와
미충족 근거를 소유하며 [수집원 주입 계약](project-structure-dependency-injection-ko.md#자체-상태-수집원-연결)은
서비스 및 에이전트 소유권을 유지합니다. 임베딩 및 교차검사/풀 근거는 전체 등록을 갖춘 별도 모델 범위이지
어댑터 집계 상태가 아니며, 이 읽기로 전체 복제본의 상태나 배포 수락을 입증하지 않습니다.
가치 주장 정산(`core/measurement/value_claim.py`)은 권한이 없는 순수 reducer이고, `core/workflow/ontology_gate.py`는 영수증이 있는 온톨로지 함수 판독에 대한 실패 시 차단 게이트 평가기입니다. 둘 다 I/O를 하지 않고 실행 권한을 주지 않습니다([온톨로지 가치 실현](ontology-value-realization-ko.md)). `core/measurement/value_claim_ledger.py`는 state store로 정산을 한 번만 기록하고, `core/measurement/closed_loop_governance.py`는 스테이징 동등성, Wave 5 확장 제어, 기간 종료 후 자동 정산, 유틸리티 재조정, SRE Agent 동등성 채점을 제공하며, `delivery/measurement/outcome_assurance_producer.py`는 정산된 주장을 읽기 전용 Outcome Assurance projection으로 게시하고, `core/decision_case/decision_queue.py`는 게이트 없는 `decision.cost_of_delay` 순위 신호로 의사결정 큐를 정렬하며, `core/rca/holdout_report.py`는 분리된 calibration 및 holdout cohort에 대해 Wilson 구간을 계산하고, `delivery/azure/catalog_causal_grade_bridge.py`는 55개 시나리오 인과 엔진을 E8 반증 읽기 영수증 뒤에 연결합니다. `core/workflow/ontology_native.py`는 ObjectSet 팬아웃, 스텝 출력 파라미터 바인딩, 결정 분기, 조건 트리거, 동적 소유권 승인 해석 및 Wave 5 안전 제어·승인권자 브리핑·기권 복구를 통합하는 `OntologyAwareWorkflowRuntime`을 추가합니다. `core/ontology_platform/{decision_functions,advanced_decision_functions,finops_value_modeling,digital_twin_simulation,aip_agent_integration,enterprise_governance_bridges,catalog_knowledge_queries}.py`는 읽기 전용 판단 FunctionType 8개와 `config/cloud-reference-corpus.yaml` 기반 카탈로그·컨트롤·워크플로우·클라우드 레퍼런스 FunctionType 5개, 머클 DAG 실행기, FinOps 프로젝터, 시나리오 브랜치 시뮬레이터, T2 도구 어댑터, 중립 엔터프라이즈 브리지를 선언하고, `services_rs/operator-service/src/decision_queue_projection.py`와 `console/src/routes/analytics-hubs.view.ts`는 읽기 전용 Operator 및 Console 뷰를 노출하며, `core/ontology_platform/workflow_gate_reader.py`는 함수 registry로 게이트를 구현하고, `core/ontology_platform/decision_evidence_readers.py`는 이 함수를 런타임 온톨로지 그래프에 바인딩하며, `core/ontology_platform/workflow_gate_config.py`는 `config/workflow-ontology-gates.yaml`을 읽어 구성된 고도화 게이트를 바인딩하고, `runtime/control_loop_support.py`는 해당 파일, 그래프, 판단 release가 모두 있을 때만 이들을 구성합니다.

운영 승격은 또 하나의 정확한 계층 간 ID를 사용합니다. Core 측정은 모든 O7 임계값 정책을
다이제스트하고 증적에 포함합니다. 검토된 replay 권한, 거버넌스 승격 요청, 영속 증적 저장,
action-mode 레코드, 재시작 검증은 근거와 정책 ID를 합성한 내용 주소 기반 판정 다이제스트를
결속합니다. 따라서 정책 변경은 보존 근거를 다시 해석하지 않고 새 검토 권한을 만듭니다.
규칙 활성화 버전 호환성도
분리합니다. 서비스 계약은 버전 1/2 묶음 codec을 소유하고 Core 활성화 원장이 이를 적용하며,
버전 1만 쓰는 형식을 유지합니다. 공유 SDK는 비활성 상태의 직접 입력이 아닌 원본용 서명
매니페스트와 신뢰 계약도 소유합니다. Core는 별도 모듈에서 로컬로 해석한 정확한 ID, 신뢰 유효성,
범위, 레지스트리 루트 및 재전송 nonce를 검증하고 권한을 부여하지 않는 예약만 기록합니다. 어떤
호환성 또는 매니페스트 검증 경로도 승인, 활성화, 승격, 실행 권한을 부여하지 않습니다.
비활성 버전 2 ID 계약은 전체 보존 카탈로그, 확정된 활성 프로필 스냅숏, 대상 세대를 각각
다이제스트합니다. 서명된 매니페스트 전제 조건을 제공하지만 버전 1 활성 포인터는 이를 읽지
않습니다. 프로필 전환은 활성 ID를 바꾸고 카탈로그만 증가하면 활성 ID는 유지됩니다.
비활성 복제본 코호트 상태 기계도 같은 경계를 따릅니다. 공유 계약은 고정된 복제본, lease, 확인,
이탈, candidate, applied 레코드를 소유하고 Core는 권한을 부여하지 않는 조정을 소유합니다. 공급자
seam은 데이터베이스 시각의 lease 검사와 원자적인 candidate/applied 커밋을 소유하며 PostgreSQL
어댑터는 정확한 최신 prepare와 candidate 선택을 직렬화합니다. 코호트 레코드는 버전 1 active
포인터를 기록하지 않습니다.
이중 개정 슬롯은 권한을 부여하지 않는 계층을 하나 더 추가합니다. 공유 계약은 정확한 개정 고정,
이전 enforce/새 shadow 슬롯 ID, 개정을 인용하는 증적, 승격 승인 사실, 비활성 이동 후보를
소유합니다. Core는 보존 슬롯과 코호트 readback에서 증적과 후보를 파생하지만, 주입된 승격 권한
공급자만 승인 프로필, principal, 정족수, 개정 증적을 검증할 수 있습니다. 슬롯 모듈은 현재 적용
모드를 변경하지 않습니다.
승인된 ID 업그레이드 경계는 권한을 갖는 첫 번째 버전 2 경로입니다. 공유 계약은 검토된
레거시-개정 기준선, 이중 읽기 복제본 증적, 명시적 승인과 명령, 권한 포인터를 소유합니다. Core는
서명 매니페스트 예약, 코호트 candidate/applied 상태, 주입된 거버넌스 권한을 다시 검사합니다.
StateStore 트랜잭션은 버전 1 포인터를 펜스하면서 버전 2 포인터를 삽입하므로 충돌이나 동시 레거시
writer가 권한 분할을 노출할 수 없습니다. 시작 경로는 이 결과를 읽으며 직접 만들지 않습니다.
권한을 갖는 개정 변경도 같은 소유권 분리를 유지합니다. 공유 계약은 명시적인 원본/대상 ID 전환
하나와 논리 바인딩을 결속합니다. Core는 비활성 슬롯, 이동 후보, 대상 코호트, 현재 거버넌스 승인을
검증합니다. 데이터베이스 시각의 StateStore pair CAS가 v2 세대 포인터와 정확한 enforce 바인딩을
함께 이동합니다. 권한 key는 Rule id가 아니라 논리 바인딩 id를 사용하므로 한 Rule의 여러 바인딩은
서로 구분됩니다.
개정 보존과 rollback도 같은 계층 분리를 유지합니다. 공유 계약은 참조 스냅숏, rollback
eligibility, retirement 승인, tombstone을 소유합니다. Core는 현재 참조를 파생하고 rollback
계보를 검증합니다. 보존 카탈로그 전달 어댑터는 내용 주소 기반 closure의 존재를 증명합니다.
StateStore와 코호트 영속 계층은 prepare, slot, move, 권한, retirement 쓰기를 retention epoch
하나로 직렬화하고, 거버넌스 attestation 어댑터는 사람의 승인 권한을 유지합니다. Retirement는
새 사용을 막지만 과거 산출물을 삭제하지 않습니다.

질문 구조의 개념 선택 재사용은 Core 대화 처리가 소유하며 한 번의 처리가 끝나면 종료됩니다.
정확한 입력과 판독기별로 분리된 캐시는 관측 상태, 인가 결정, 이전 요청의 의미를 저장하지
않습니다. Azure 전달 계층은 무손실 카탈로그 프롬프트 표현을 소유하고, Operator와 Console은
새 작성자, 서비스, 권한 경로 없이 측정된 시간과 사용량만 표시합니다.
Azure 지침 팩은 프롬프트 문맥으로만 사용합니다. 이 팩은 발화에 명시된 리소스 이름 조각,
정확한 컨테이너 이름, 지역, 공급자 수명 주기 상태를 구분합니다. 상태 범위를 좁힌 판독은
수락된 타입 값 하나를 만들 수 있고, Core는 수락된 각 개념 값을 컴파일된 답변 이벤트에
기록합니다. 환경 인벤토리는 명시된 피연산자가 되지 않으며, 지침 팩은 신원, 조회 또는 실행
권한을 부여하지 않습니다.
질문 구조 회계는 순위 정렬 단서도 결속하고, 권한 범위와 근거 형식 문구는 문맥으로 처리하며,
측정 문구 안에서 이름이 지정된 리소스 종류는 별도 언급으로 유지합니다. 전처리는 환경 연결
가능성 질문을 운영 근거로 라우팅합니다. 컬렉션 선택은 각 구성원의 검토된 상태 또는 상태
확인 개념을 컴파일할 수 있지만, 앵커, 관계 또는 스키마 목표에 같은 측정을 적용하면 계속
지원되지 않는 항목으로 보류합니다. Core는 출처 검증 중 선택한 개념을 다시 도출하며, 이
경로는 신원, 공급자 또는 실행 권한을 추가하지 않습니다.
E10 목록 모드는 상태 판독기에 권한이 있는 컬렉션 구성원마다 타입이 지정된 행 하나를
요청하고, 상태가 없거나 사용할 수 없으면 명시적인 알 수 없음 행으로 유지합니다. E11은 같은
컬렉션 선택 뒤에 범위가 제한된 메트릭 단계를 하나 추가해 고정된 구간과 구성원 읽기 예산
안에서 임계값 필터링 또는 순위 지정을 수행합니다. 조회 증적은 완전한 값과 타입이 지정된
알 수 없음 값을 함께 계산하며, 프로바이더 라우팅이나 답변 검토는 부분 모집단을 완전한 근거로
바꿀 수 없습니다.
E12는 근거가 확인된 종류 하나, 의미 하나, 한 단계에 대한 구분된 컬렉션 관계 앵커를
추가합니다. Core는 앵커 ObjectSet을 출력하고, 귀속 가능한 LinkType 한쪽을 계보와 함께
탐색하며, 종류, 방향, 표시된 앵커 출력을 독립적으로 검증합니다. 검증된 부정 주장을 게이트하는
앵커별 커버리지 증적은 이후 단계로 남습니다.
대규모 관계 읽기는 별도 traversal 예산 아래에서 루트를 배치로 나누고, 검토된 모든 쪽을
LinkType 계보와 함께 병합하며, 부분 원본 사유를 보존합니다. 대규모 모집단 증적은 길이 접두
구성원 다이제스트를 사용하고, 답변 조합은 큰 표 하나가 전체 검증 답변을 무효화하지 않도록 이후
출력을 위한 범위가 제한된 공간을 예약합니다.
같은 `typed_only` 경계는 독립적으로 확인된 직접 읽기를 기존 판단 전에 재사용할 수 있습니다.
행동, 인용, 가정, 결속된 문맥, 필수 문서 요청은 기존 검사를 유지합니다. 권한 없는 `draft_only` 행동은 읽기가 아니므로 `typed_only` 형식 경로가 이를 답하거나 종료하지 않습니다. 숫자 호출 계측은
프롬프트 수집이나 실행 권한을 추가하지 않습니다.
형식 컴파일이 수락되지 않으면, 수락된 닫힌 최근 변경 사전 판정은 검토된 결정론적 최근 변경
프레임과 검증된 계획만 재사용할 수 있습니다. 일반 기존 프레임 모델이나 어휘 기반 복구 경로를
다시 열지 않습니다.
판독기별 두 샤드 묶음은 같은 제한된 턴 안의 읽기 전용 동시 처리입니다. 취소 시 남은 작업을
정리하며 권한이 있는 공유 작업 흐름 상태를 추가하지 않습니다.
Core가 소유한 같은 스케줄러가 기존 잔여 호출 예산 검사 안에서 독립적인 최종 후보 선택도
처리합니다. 모델, 서비스, 권한 또는 관측 상태 캐시를 추가하지 않습니다.

컬렉션 관계는 앵커별 커버리지 행도 나열하므로, 관련 구성원이 없는 앵커는 읽기가 완전할 때만
비어 있음으로 확인됩니다. 범위가 정해진 컬렉션 traversal은 한 단계씩 정확한 모집단을 읽을 수 있고,
컬렉션 메트릭 읽기는 검토된 정성 레시피를 적용할 수 있으며, 멈춘 메트릭 읽기는 임대된 이어받기를
발급할 수 있습니다. 이 읽기는 모두 읽기 전용으로 유지됩니다.

## 설계 개요
Core의 인수인계 부트스트랩은 디렉터리 조회 전에 실제 문서·행·인용·사람 근거를 확인합니다.
모델은 정체성 ID를 제공하지 않으며 거버넌스 초안만 남습니다. Freyr의 읽기 전용 출처 연결은
런타임과 delivery에서 현재 인벤토리 정체성과 검토된 메트릭 선언을 재사용합니다. 두 변경
모두 서비스, 권한 또는 실제 환경 준비 완료 주장을 추가하지 않습니다.

명시적 Operator 토론도 기존 의미 요청과 내구성 결과 경로를 사용합니다. service-contract SDK는
추가 1.11 요청 모드를 소유하고, 별도의 운영 근거 verifier만 보관된 인증 영수증과 현재의 정확한
설치 단위 토론 허가를 다시 읽습니다. Core의 전용 `fdai_core_service/agent_discussion.py`는
Bragi 호출 전에 인가를 확인하고, `runtime/bootstrap_agent_discussion.py`는 명시적 설치 설정과
독립 인가의 선행 조건이 갖춰졌을 때만 연결합니다. 연결이 없으면 보류합니다. 이 변경은 행동,
승인, 승격 또는 클라우드 관측 권한을 부여하지 않으며 Console 표시나 실제 환경 수락을 증명하지 않습니다.

StateStore 보존 정리는 페이지 읽기와 같은 비교 규칙을 사용하는 선택적 필드/값 필터를 받습니다.
프로바이더는 선택과 삭제에 필터를 원자적으로 적용하며, 생략하면 기존 접두사 전체 보존 정책을
유지합니다. Saga는 `status=published`로 완료된 감사 발신함 기록만 정리하고 대기 또는 게시
권한을 확보한 기록은 삭제하지 않습니다. 이 프로바이더 중립 확장은 권한이나 서비스 경계를
추가하지 않으며 감사 항목을 삭제하지 않습니다.

`StateStoreAuditReader`는 선택적으로 구현하는 공급자 중립 이행 인터페이스입니다. 메모리와
PostgreSQL은 한 스냅샷에서 저장소와 분리된 감사 본문을 오래된 순서로 반환합니다. 읽기는
1-512개로 제한하고 생략된 행이 있는지 명시합니다. 일부만 읽은 결과로 기록의 부재나 전체
이력을 입증할 수는 없습니다. Saga는 제한된 이전 이력의 이행을 검증할 때만 이 인터페이스를
사용하며, 공유 기록은 기존의 감사 포함 원자적 리비전 CAS를 사용합니다. 에이전트가 구체적인
저장소 어댑터를 import하거나 별도 권한을 얻지는 않습니다. Saga의 선택적 집계 감사 경계는
[프로젝트 구조 의존성 주입](project-structure-dependency-injection-ko.md)에서 설명합니다.

스칼라 Dynamic 피드백은 `core/assurance_twin/model_registry.py`와 기존 Norns 소유 측정
실행기에 둡니다. 모델 행의 버전이 있는 이벤트 체크포인트에는 다이제스트만 저장하고 크기를
제한합니다. 체크포인트와 파라미터는 StateStore의 감사 포함 CAS 트랜잭션 하나에서 저장합니다.
Dynamic과 패턴 성장은 별도 소스 처리 위치를 유지하며, 미완료 Dynamic 작업은 처리 위치를
전진시키지 않습니다. DB, 프로바이더 메서드, 에이전트 토픽, 서비스, 활성 모델 작성기나
실행 권한을 추가하지 않습니다. 정정 또는 과거 처리 이력에 공백이 있으면 challenger를
보류합니다. 저장 한도, 재처리 동작, 운영 검증의 미충족 조건은
[피드백 신뢰성 계약](../operations/assurance-twin-ko.md#스칼라-피드백의-신뢰성)이 소유합니다.

추가된 response-outcome 1.1 리소스와 `EffectPredictionSnapshot`은 Core 소유 계약이며
생성기는 기존 1.0 전송 리소스를 보존합니다. 예측 보관 실패로 독립 효과 검증을 약화하지
않습니다. 스칼라 세대 구성 요소는 전체 등록 seed, 실제 에피소드 적용 순서, 저장 표현에
안정적인 모델 검증값을 보존합니다. 독립 학습 진입점과 영속 holdout 보류는 기존 감사/
StateStore 경계를 사용하고 구성된 T1 쓰기 대상을 명시합니다. 적격성 비교는 기본값이 꺼진
감사 전용 기능입니다. 원본/인가/보존 연결, 적격 shadow 편입, 운영 평가의 공백은 미완료
구현 또는 증적이며 새 권한이나 완료된 프로덕션 기능이 아닙니다.

스칼라 감사 어댑터는 소유 DB에서 범위가 제한된 읽기 전용 스냅샷으로 버전별 결과의 최신
기록을 확인합니다. 조회용 다이제스트 정보는 응답 전송 계약을 바꾸거나 두 번째 원장을 만들지
않습니다. 재구축 미리보기와 커밋은 같은 보관 seed와 적용 순서를 사용하며, 측정 명령은
독립적으로 인가된 매니페스트를 소비할 뿐 자기 모델을 승인하지 않습니다.

`delivery/persistence/local_pattern_backend.py`는 격리된 LOCAL 보관 Pattern 조립을 명시적으로
제공합니다. 근거를 복사한 캐시가 아니라 원본 소유자가 기존 `state_kv` 행에 전체 의존 입력
묶음을 저장합니다. `LocalPostgresPatternQualifier`(행 공유 임대)와
`PostgresCoherentPatternFinalQualifier`(잠긴 행, 서버 소유 인증 증적, 등록된 조치 스키마, 현재
통계를 바탕으로 한 게이트 검증 `retained-pattern-final-qualification` 인가) 모두 양성 shadow 비교
결과를 구성할 때까지 이 사실을 보호합니다. 이 backend는 loopback 검증 DB만 허용하고 스키마나
권한을 추가하지 않으며 프로덕션 시작 경로에는 연결하지 않습니다(#2194).

테스트 맥락 선택지는 권한이 없는 projection schema로 공유 service-contract SDK를 확장합니다. Operator는 인증과 선택지 렌더링을 소유하고, Core는 계속 허용 및 수명 주기 권한을 유지합니다.


Assurance Twin의 프로덕션 조립은 고정된 Pantheon 역할과 상태 저장소가 있을 때 Heimdall의 보관 인벤토리 자세
생산자, 영속 근거 저장소 및 내용 없는 요청 아웃박스를 연결합니다. 생산자는 이벤트 루프 밖에서 컨트롤 루프의 변경할 수 없는 T0/OPA
세대를 재사용하고, 모든 `Resource`에 선언된 입력이 있는지 확인하며, 원본과 대상 확인이 끝날 때까지 인벤토리 승격 및 그래프
잠금을 유지합니다. 근거가 없거나 오래되거나 변경 중이거나 불완전하면 계속 사용할 수 없습니다. Forseti는 Terraform 계획이
아니라 형식화 ActionType 제안과 그 what-if만 검토하며, Twin 아웃박스 중계기는 점 경로 `StateStore` 필드
필터로 미게시 행만 페이지로 읽습니다([Assurance Twin](../operations/assurance-twin-ko.md)). 이
추가 사항은 서비스 간 스키마, 승인 또는 실행 경로를 변경하지 않습니다. Rule 세대 시각은 전용 UTC 시계를 사용하며, 재생,
Action 생성, 전달 또는 효과 근거에 사용하는 주입된 컨트롤 루프 시계를 소비하지 않습니다.
Core는 계약 하위 모듈이 아니라 공유 계약 파사드를 통해 Rule 및 제출 조건 형식을 확인하여
저장소의 단방향 공개 가져오기 경계를 보존합니다. 공유 service-contract SDK는 완전한 인벤토리 세대를
위한 권한 없는 기준선 평가 터미널 기록도 소유합니다. 기록은 Rule별 결과와 세대별 완료를 담습니다. 이
기록은 버전이 지정된 Core-to-Operator wire 표면만 추가하며, Forseti 판단, Saga 감사, Operator 변환
결과 수락, Console 렌더링은 계속 별도 소유자에 남습니다.
`core/framework_rule_evidence/`는 새 wire 표면 없이 이 결과를 프레임워크 근거로 변환합니다. T0와 같은
`RuleIndex` 디스패치로 기대 Resource와 Rule 쌍을 도출하고, 범위별 커버리지에서 모든 활성화 멤버를
계산하며, 순서가 정해진 결과 표로 각 WAF Rule 요구 사항을 변환합니다. `core/framework_assessment/`는
프로필이 고정한 활성화 세대와 출처가 정확히 일치하는 Rule 영수증만 수락합니다. 두 모듈 모두 활성화,
승인, 실행 권한을 부여하지 않습니다([T0 기반 프레임워크 규칙 근거](../rules-and-detection/framework-rule-evidence-ko.md)).
`core/framework_rule_evidence/record.py`는 버전이 있는 범위별 커버리지 기록을 만들며, 그 wire 계약은
`fdai_service_contracts.framework_rule_coverage`에 있습니다. 평가 작업은 감사 항목과 함께 기록을 저장하고,
Operator는 WAF 컨트롤 세부 정보에 수치를 붙일 때만 이 기록을 읽습니다. `core/framework_rule_evidence/wara.py`는
같은 범위별 커버리지를 검토된 정확한 `t0_rule` 바인딩의 WARA `rule` 증적으로 바꾸고, `core/wara/`는 결속된
규칙 개정에서 온 증적만 받아들입니다.
`core/governance_qualification/`은 F06.2 거버넌스 검증 기록의 순수한 검토 전용 코어입니다. provider 소스를 인정된 증거
또는 이름이 있는 보류로 조정하고, 고정한 코호트에서 오탐, 미탐, 보류, 커버리지를 측정해 둘을 설치 기록 하나에 묶습니다.
I/O와 wire 표면이 없고 활성화, 승인, 실행 권한을 부여하지 않습니다
([규칙 거버넌스](../rules-and-detection/rule-governance-ko.md#검증-증거)).
`core/framework_assessment/`는 결정적 요구 사항으로만 컨트롤을 결정하므로, MCSB의 보조 규칙 결합 같은
`supporting_only` 요구 사항은 컨트롤을 실패시키거나 막을 수 없습니다.

Operator 운영 조립 파사드는 런타임 배선을 유지합니다. 목적별 인접 모듈은 수명 주기와 리소스
정리, 경로 계열 조립 및 읽기 출처 선언을 소유합니다. 호환 내보내기는 기존 가져오기를 보존하며,
이 분리는 서비스, 신원, 데이터 소유자, wire 계약 또는 권한을 바꾸지 않습니다. 모델에 전달하는
선언 식별자는 기능 바이트 한도 안에서 완전하게 유지합니다. 전체 식별자 집합이 한도를 넘으면
순위 목록의 앞부분만 반환하지 않고 의미 판단 전에 중단합니다.
Core package는 배포된 `fdai-operational-catalog-review` entry point를 소유합니다. 기존 durable Pantheon, Saga audit 및 GitHub App delivery adapter를 Core runtime 경계 안에서 조립하며 새 service, executor identity, catalog 활성화, merge 또는 관리 리소스 권한을 추가하지 않습니다. Core package는 `fdai.delivery.automation_blueprint_tick_cli` binding도 소유하며, PostgreSQL blueprint evidence, candidate, proposal, audit 및 scheduler store를 아직 배포가 예약하지 않은 하나의 inert 일회성 tick으로 조립하되 Operator route나 tick에 관리 리소스 executor identity를 부여하지 않습니다.
Core는 활성 Rule 세대 교체를 쓰기 전용 장벽 뒤에 두고, 완결된 결정은 동시 읽기 임대를 공유합니다. 따라서 결정 하나는 세대 하나만 사용하면서 서로 다른 리소스의 처리를 직렬화하지 않습니다. 목적별 모듈은 이 장벽, 의미 사전 판정, 이벤트 버스 payload 코덱, 조립된 런타임 모델, 사람 승인 레지스트리 연결 및 카탈로그 로더를 소유하며 공개 파사드는 기존 가져오기와 권한 경계를 보존합니다. `runtime/control_loop.py` 파사드는 초기화와 집중 테스트를 위해 기존 카탈로그 로더 이름을 명시적으로 다시 내보냅니다. Core wheel 인벤토리와 서비스 테스트 묶음 매니페스트는 새 런타임 모듈 및 Rule 활성화 테스트마다 하나의 소유 배포판을 지정하며 5개 서비스 경계나 System Knowledge 후보를 변경하지 않습니다. 목적별 `runtime/causal_bindings.py` 소유자는 배포의 범위가 제한된 시계열에 런타임 온톨로지 저장소 위의 Forseti `CausalHypothesis` 투영과 Thor ActionRun 영수증용 `delivery/persistence/state_store_causal_receipts.py` 확인기를 연결하며, 인과 개정은 근거로만 남습니다.
대화 인과 맥락도 같은 근거 전용 경계를 사용합니다. 상태 전환 변화 지점, 활동, 인과 등급 증적을 읽을
수 있지만 이후 P3와 승격 근거 없이는 원인을 지목하거나 복구 권한을 부여할 수 없습니다.
Operator의 삽입 전용 인증 영수증 테이블은 Operator 역할만 쓰며, 검증기 역할에 권한을 준 Core 소유 고정 매개변수 출처 함수로만 읽습니다. 따라서 Core 롤백은 역할보다 이 함수를 먼저 삭제하며, 어떤 Operator 객체도 검증기 역할에 의존하지 않습니다. 계약 호환성 매니페스트는 `operator-core-request` 1.9.0을 협상하며, Operator는 기본값이 꺼진 설정 뒤에서만 이를 보냅니다. 이 설정을 켜면 Operator API와 채널 edge는 의미 outbox를 `families/conversation/semantic_authentication_receipts.py`로 감싸고, 참조를 게시하기 전에 요청마다 영수증 다이제스트와 요청 id를 키로 영수증을 보존합니다.
공유 Operator 계열 어댑터 파사드는 이제 workflow 영속 처리와 호환 내보내기를 유지합니다.
대화 영속 처리, 운영 변환 결과와 webhook 처리 및 순수 workflow 카탈로그 렌더링은 각각 목적별
소유자를 가집니다. 이 분리는 principal 범위, 영속 제안 멱등성, 사용 불가 동작 및 실행기 없음
경계를 보존합니다.
작업 흐름 디스패치 펜싱은 Core 작업 흐름 런타임과 공유 `ProcessRuntimeStore` 계약 안에 남습니다.
복제본은 시도 범위 저널 claim으로 조정하고, 전달 어댑터는 PostgreSQL CAS와 멱등 재생 의미를
해당 프로바이더 경계 뒤에 유지합니다.
공유 인증 및 변환 결과 응답 모듈이 구조화된 예외 매핑을 소유하므로, 집계 경로 파사드는 경계
정규화를 다시 구현하지 않고 처리기를 조립합니다.

의미 조회 조립은 principal 범위의 선언 후보 선택과 원본 인가 연결을 소유합니다. Core는 조건식,
release, 최신성, 증적 및 조회 연산 검증을 유지하고, 전달 계층은 이중 언어 순위 계산과 PostgreSQL
세대 캐시 검증을 소유합니다. 기존 스키마 복구 정책은 복구 전에 완전한 정본 단일 종류 매니페스트 목록을 인식하며, 카탈로그 소유 프롬프트 프로필이 발화 라우팅이나 새 권한 없이 이 형태를 제안합니다.
정규 JSON 값 비교는 공유 온톨로지 제공자 도우미가 담당합니다. Core 조건식과 참조 저장소는
최상위 값의 불리언만 별도로 검사하지 않고, 불변 변환 결과를 포함해 이 도우미를 재사용합니다.
PostgreSQL은 인덱스를 사용할 수 있는 포함 관계 사전 필터를 유지하되, 행 수 제한을 적용하기
전에 각 속성값 전체가 같은지도 검사합니다. 어느 경로도 조회 권한이나 작업 실행 권한을 부여하지
않습니다. 기존 스키마 복구 정책은 복구 전에 완전한 정본 단일 종류 매니페스트 목록을 인식하며, 카탈로그 소유 프롬프트 프로필이 발화 라우팅이나 새 권한 없이 이 형태를 제안합니다.
두 저장소 모두 누락된 속성을 명시적 JSON `null` 동등 조건에 맞는 값으로 처리하지 않습니다. 기존 스키마 복구 정책은 복구 전에 완전한 정본 단일 종류 매니페스트 목록을 인식하며, 카탈로그 소유 프롬프트 프로필이 발화 라우팅이나 새 권한 없이 이 형태를 제안합니다.
전용 현재 근거 조립 소유자는 그래프 새로 고침 결정도 공유 StateStore 감사에 연결합니다. 완전,
불완전, 오래됨, 충돌, 사용 불가 조회는 다른 서비스나 작성자를 추가하지 않으면서 서로 구분되고
principal 범위와 세대에 결속되며 권한을 부여하지 않습니다. 재조회 의존성은 범위가 좁은 변환
Protocol이므로 정확한 revision 인증 작업은 조립 또는 프로바이더 권한을 얻지 않고 같은 새로
고침기를 실행할 수 있습니다.
전달 계층의 온톨로지 세대 검증기는 선언 ID뿐 아니라 명시적 principal 범위와 정확한 선언 본문을 독립적으로 결속합니다. 런타임 인스턴스 저장과 활성화는 Rule 코퍼스 포인터와 분리해야 합니다.
기능 변환은 모든 선언 식별자와 읽을 수 있는 모든 속성 이름을 보존합니다. 속성 이름을
ObjectType별로 묶어 표현하고 근거 검증 시 같은 완전한 식별자로 복원합니다. 어댑터는 모델을
추가로 호출하지 않고 이 인코딩을 명시해 전달합니다. 전체 변환 결과가 한도를 넘으면 의미
판단 전에 중단합니다. 변환 결과나 프롬프트 한도는 매니페스트 또는 조회 권한을 바꾸지 않습니다.
Core의 보안 게이트웨이는 일반 질의 경로 밖에서 완전한 다중 유형 인덱스 원본 스캔도 소유합니다. 크기가 제한된 단일 원본 스냅샷에 기존 ACL을 적용하고 순서가 있는 객체 해시를 결속하며 일반 ObjectSet 상한은 바꾸지 않습니다. 전달 계층은 이 투영을 격리된 불변 신원으로 준비할 수 있지만 저장 성공에서 검증, 활성화, 관측 상태 또는 실행 권한을 추론할 수 없습니다.
ObjectType 및 Property 선언은 의미 문서 변환 결과에 사용할 검토된 이중 언어 `query_terms`와 정확한 값 라벨을 담을 수 있습니다. 전달 계층은 이 용어와 검토된 ResourceType 용어를 권한이 부여된 런타임 객체 속성과 함께 임베딩합니다. 따라서 후보 인덱스는 영어와 한국어 문맥을 보존하지만 언어 lookup 표를 추가하거나, 접근 범위를 넓히거나, 조회 권한을 바꾸지 않습니다.
전용 `query_snapshot.py` 도우미는 ACL 투영 전에 원본 선언 참조와 객체 키를 다시 검증하고 크기가 제한된 순서 기반 투영 신원을 계산합니다. 누락되거나 오래된 원본 참조는 거부하며 이전 행이 현재 상태처럼 보이도록 참조를 다시 고정하지 않습니다.
전달 계층의 `ontology_evaluation_execution.py`는 격리된 진단 준비와 보정/홀드아웃 실행을
하나의 호출 횟수 및 시간 한도로 제한합니다. 고정된 원본과 임베딩 식별자를 검증하고 범위가
제한된 실패 근거를 보존합니다. 호출자는 실제 실행 승인, 대상 확인과 격리된 저장소를
제공하며, 이 도우미는 품질 자격이나 활성화 권한을 부여하지 않습니다.
인접한 `ontology_evaluation_evidence.py`는 진단용 비공개 JSONL 파일의 배타적 생성과
보존을 담당합니다. 실행 경로는 전송 전에 호출 의도를 기록하고 완료된 단계를 디스크에
반영한 뒤 진행합니다. 저장 실패는 후속 호출을 중단하며, 보존된 결과는 품질 자격,
에이전트가 소유한 세대 활성화 및 런타임 포인터와 분리됩니다.
문서 조회와 운영 조회는 독립된 근거 권한과 정확한 원본 범위를
유지합니다. Core 프레임 검사는 의미 판단을 수행한 경우 수락된 동일 스키마 의도도 요구합니다. 거절된 판단은 모델이 작성한 선언 목록이나 상세 프레임으로 다시 진행할 수 없습니다.
Core는 명시적 객체 읽기 집합과 인증된 호출 문맥을 사용하는 제한된 `query.ontology_instance_candidates` 계약을 정의합니다. 전달 계층은 감사된 현재 인덱스 조회기를 제공하고 현재 그래프에서 후보 사실의 접근 권한을 다시 검증합니다. 전용 `semantic_query_instance_candidates.py` 조립 모듈은 기본 release와 의미 카탈로그 구성에서 하나의 소스 기반 선언을 공유합니다. 초기화는 관리되는 모델의 동일 작업자를 Pantheon에 주입하고 제한된 별도 조정 작업을 감독합니다. 임베딩 공간이나 모델 버전 식별자가 없으면 인덱스는 사용 불가 상태를 유지합니다. 자격을 검증하지 않은 의미 순위 검색은 닫아 두며 정확한 ID 조회도 현재 그래프 검증을 거칩니다. 후보 결과는 전체 집합을 뜻하지 않으며 부재나 실행 권한을 입증할 수 없습니다.

물리적인 서비스 workspace는 [다중 서비스 저장소 레이아웃](multi-service-repository-layout-ko.md)이 소유합니다. Core 소유의 `kubernetes` 의존성은 전달 계층의 재사용 가능한 수량 계산에 사용하며 루트 개발 도구에도 동일하게 선언합니다. 공유 계약과 독립 패키지 서비스에는 추가하지 않습니다. 이 문서는 의존성 방향, 구조 게이트, 확장 seam, 컨트롤 루프 배선, 구성 및 저장소
규칙을 소유합니다. 비공개 composition 타입 모듈은 강제 크기 상한 아래로 유지합니다. 따라서 새 바인딩은 검토 가능한 상태를 유지하고, 공유 컨테이너가 두 번째 루트가 되기 전에 목적별 wire 모듈로 이동합니다. 사례 이력 검토는 비활성
학습 후보를 제안하기 전에 실패 근거와 일치하는 컨트롤 근거를 모두 요구합니다. Core의
선택적 `StateStoreKeysetReader`는 크기가 제한된 키를 오름차순으로 반환하여 과거 사례 복사본
정리 작업이 위치 이동 없이 정확한 행에 검사점을 남길 수 있게 합니다. Muninn의 원본
삭제 선점만 감사되는 CAS 삭제를 허용하며 이전 키에는 재생 차단 표식이 남습니다. 서비스
간 계약, 기존 `StateStore` 구현에 대한 필수 조건, 사례 조회 권한 또는 새 에이전트 작성자를
추가하지 않습니다. 키 집합 조회를 지원하지 않는 저장소는 삭제 대기 상태를 유지합니다.
선택적 `StateStoreAgedKeysetReader`는 이 판독기에 마지막 쓰기 시각 기준을 더합니다. Heimdall은 검증된
버전 루트가 더 이상 도달할 수 없는 대체된 체크포인트 행을 회수하는 용도로만 사용하며, 서비스 간 계약,
감사 행, 권한은 바뀌지 않습니다. 이를 지원하지 않는 저장소는 해당 행을 그대로 둡니다.
Workflow 승인 단계는
자기 승인을 막는 불변 조건을 낮출 수 없습니다. 계약이 카탈로그 로드 시점에 비활성화된
값을 거부합니다.
에이전트 동작 강화는 다시 생성된 원본 약속값을 통해서만 System Knowledge에 유입되며, 카탈로그 변환 결과는 판단, 복구, 게시 또는 실행 권한을 얻지 않습니다. 원본 약속값을 다시 생성해도 레코드 payload나 운영 근거의 시각은 바뀌지 않습니다.
Saga는 변경 전에 각 인계를 런타임 `StateStore`에서 점유하고 작업 인식 이슈 어댑터를 요구하므로,
배포되는 `StateStoreIssueTrackerAdapter`가 이슈 및 작업 결과를 재시작 후에도 영속화합니다.
따라서 재시도나 재시작은 외부 댓글을 중복 생성하거나 materialize한 이슈를 잃지 않고 검증된
checkpoint부터 재개합니다.
`verticals.resilience` 패키지는 실행 권한을 추가하지 않고 결정론적 복구 계획 컴파일을 노출합니다. DR 목표 근거는 nearest-rank p90을 보고합니다. 따라서 표본이 적은 cohort도 가장 느린 측정 실행을 유지하며 목표 달성으로 잘못 보고하지 않습니다. 기록된 action 다이제스트가 없는 park된 HIL 레코드는 재개하지 않고 무결성
게이트에서 실패합니다. 따라서 다이제스트를 제거해도 변조된 payload를 승인할 수 없습니다. 품질 게이트는 모든 교차 검사 모델에 범위가 제한된 정규 식별자를 요구하고 중복 식별자를 거부합니다. 따라서 서로 다른 wrapper로 감싼 하나의 모델이 자기 자신과 동의해 혼합 모델 정족수를 충족할 수 없습니다. 사용할 수 없는 경계를 가진 유효한 freeze 또는 quiet ChangeWindow는 건너뛰지 않고 유지 보수 권한을 거부합니다. 구성된 시계 오차 허용치보다 더 앞선 시각이 기록된 변경 이벤트는 settling 윈도우로 억제하지 않고 out-of-band로 보고합니다. 허용 범위 안의 음수 age도 구성된 settling 윈도우가 0이면 억제 구간을 만들지 않습니다. 사전 권한 Change Safety 근거는 작업 생성, dispatch, 감사와 동일하게 주입된 control-loop clock을 사용하므로 고정 replay가 host wall time 때문에 stale 상태가 되지 않습니다. 놓친 임계 위반은 완전한 telemetry에서만 채점합니다. 따라서 false-negative 결과는 관측이 주장하지 않은 완전성 주장을 게시하지
않습니다. 예측 종료 처리는 청구한 모든 episode를 시도한 뒤 첫 실패를 다시 발생시킵니다. 따라서 실패한 episode 하나가 due 대기열 전체를 막을 수 없습니다. T1 맥락 재사용은 trust router와 동일한 정규 형태로 이벤트
리소스 유형을 읽습니다. 따라서 이미 허용된 이벤트를 리소스 유형 변경으로 보고하지 않습니다.
통합 위험 감사 레코드는 risk-gate의 실제 `shadow` 또는 `enforce` 모드를 권한 상한과 별도로
직렬화합니다. Operator 변환 결과는 이 명시적 필드를 사용하며, 레거시 모드는 승격을 추론하지
않고 사용할 수 없음으로 유지합니다.
기록된 Resource 상태 정규화, 유형별 적용성 및 허용 목록 기반 정식 사용 불가 사유는 공유 계약, Core 및 Azure delivery에 유지하고 Operator는 읽기 전용 변환을 소유하며 Console은 그 결과 이유만 지역화합니다. 구성 표류 전달도 `delivery/azure/`와 보호된 Core 서비스 구성에 유지합니다. 검토된 스냅샷은 콘텐츠 주소 기반 private Blob을 통해서만 전달하고, 런타임은 Managed Identity로 읽으며, 적용 후에는 정확한 서버 소유 바인딩을 독립적으로 검증합니다. 독립 서비스 계획 가드는 명령과 환경 변경을 롤백 경계의 일부로 취급하고, 플랫폼 소유 비밀 참조는 보관된 서비스 입력을 신뢰하지 않고 구체화 전에 현재 플랫폼 상태에서 갱신합니다. 격리 실행기는 이전에 없던 기본 비활성 legacy-unbound 전환 연결을 정확히 한 번만 도입할 수 있습니다. 이를 활성화하거나 반복 적용하거나 관련 없는 런타임 표류와 결합하는 작업은 허용하지 않습니다.

ResourceType 카탈로그는 검토된 공급자-중립 신원을 소유하고, 공유 기록 상태 계약은 운영 및 가용성
적용성을 독립적으로 소유합니다. `compute.image`와 `network.firewall-policy` 추가는 공급자 어댑터나
실행 권한을 바꾸지 않습니다. 세대에서 미분류 표식을 제거하려면 각 매핑이 두 레지스트리를 모두
충족해야 합니다.

검증된 대화 산출물 컴파일은 v2 파사드에 경로 선택과 조립을 유지하고, 도메인별 운영 레이아웃과 일반 표, 차트, 타임라인, 비교 및 제한 사항 렌더링을 각각 별도 모듈에 둡니다. 렌더러는 검증되고 범위가 제한된 값만 복사하고 권한을 부여하지 않으며, 읽을 수 있는 스칼라 값이 유한하지 않으면 구조화된 산출물을 만들지 않습니다. 이 경우 정규 텍스트가 안전한 대체 결과로 유지됩니다.

검색 계약은 권한을 부여하지 않는 공유 기록으로 유지합니다. 계획 스키마 `1.2.0`은 결과 종류를
보존하며 Core는 결과 병합 전에 프로필 제한과 예상한 전체 계획 집합을 검증합니다. Azure 전달
계층은 실행 증적을 계획에 연결하고 기대 범위, 플랫폼 및 결과 개수에 맞춰 커버리지를 대조합니다.
과거 집계 카나리는 운영 서비스 연결이나 수집기의 승격을 검증하지 않습니다.
자세한 내용은 [검색 검증 경계](../interfaces/azure-resource-discovery-commands-ko.md#검증-경계)를 참조하세요.

인벤토리 전달 계층은 구성된 각 구독을 독립적으로 검증하고 공급자 고유 타입별 개수를 대조합니다.
보충 수집한 ARM 자식으로 누락된 원본 식별자를 대체할 수 없습니다. 추가된 타입별 대조 정보는
수집 내부에서만 사용하며 기존 영속 커버리지 형식은 유지합니다. 예약 수집의 상태가 완전하려면
활성 세대와 온톨로지 세대가 일치하고 객체, 관계 및 변환 근거가 완전해야 합니다.
구성된 수집 간격은 원본 정책의 제한 안에서 적용합니다. Core 관측 판정 모듈은 부작용 없는 세대 시각 검사를 소유하고 인벤토리 변환은 독립적인 속성 충돌과 정규 상태 출처를 보존합니다. 공급자 의존성이나 쓰기 담당은 추가하지 않습니다.

스냅샷 정책은 Resource 50,000개 또는 관계 200,000개를 넘는 용량 설정을 거부합니다. 원본 조립은
선언된 페이지, 레코드 및 동시성 상한을 적용하며 ARM 페이지 수집은 선언된 바이트 상한도
사용합니다. 범위와 세대에 기반한 지터는 재생 시 동일하고 최대 수집 간격을 넘지 않습니다.
이 제한만으로 원본 간 공유 이동 시간창 바이트 예산이나 디스크 기반 세대 스트리밍이 구현되는
것은 아닙니다.

인벤토리는 전송 버퍼와 별도로 보존하는 정규 세대 레코드의 바이트도 제한합니다. PostgreSQL 공개 모듈은 `postgres_ontology_replacement.py`에 일괄 교체를 위임하며, 버전 활성화, 복사 후 게시 및 보존은 같은 Core 작성자 아래의 집중된 영속 계층 모듈이 담당합니다. `ontology_*_version`과 `ontology_graph_control` 테이블 네 개는 Core 소유이며, 비활성 마이그레이션은 Operator, 문서 또는 대화 작성자를 바꾸지 않습니다. 명시적 활성화는 읽기 권한과 참조 식별자를 보존하고 실체화는 최신 버전을 복원합니다. 도우미는 독립적인 권한을 얻지 않습니다. 부작용 없는 저널 인자 변환과 관측 상태 검증은 기존 레코드 모듈에 유지하며 기존 가져오기 경로와 근거 의미를 보존합니다. 저널 쓰기, 활성 스냅샷 읽기 및 교정 종결도 집중된 영속 계층 인접 모듈에 둘 수 있습니다. 기존 모듈은 호환 표면을 다시 내보내고 트랜잭션, 잠금 및 쓰기 소유권을 유지합니다. 의미 기능 변환은 모든 선언 식별자와 읽을 수 있는 전체 속성 집합을 판단에 제시하며, 순위 목록의 일부만 전달하거나 속성 집합을 생략하지 않습니다. 속성 이름을 ObjectType별로 무손실 표현하여 기존 바이트 한도를 유지합니다.

## Core 도메인 탐색 결정

Resource 수집 청크의 인코딩은 `delivery/inventory_collection.py`에 둡니다. 기존 스냅샷 공개 모듈은
원자적 청크 및 재개 지점 저장과 제한된 재생을
`delivery/persistence/postgres_inventory_chunks.py`에 위임하며 두 경로는 지원 모듈의 후보 배치
작성기를 재사용합니다. 이 도우미는 승격을 소유하거나 공급자 연속 조회의 권한을 부여하지 않습니다.
`delivery/inventory_operator_graph.py`는 활성 스냅샷에서 제한된 Console 인벤토리 그래프 투영을
만듭니다. 로컬 준비는 전체 새로 고침 뒤에 이 투영을 쓰고, 로컬 조정 루프는
`FDAI_INVENTORY_OPERATOR_GRAPH_PROJECTION=1`일 때만 스냅샷이나 신선도가 바뀌면 다시 씁니다. 배포 환경은
이 값을 설정하지 않습니다. `composition/semantic_query_type_grounding.py`는 두 narrator 배포로 의미
계획의 독립 두 번째 판독기를 결속합니다. 서로 모르는 두 선택기가 결속되지 않은 Resource 하위 유형
표현을 닫힌 선택으로 근거화하고, 블라인드 제약 판독이 형식화된 판단이 명시된 모든 제한을 복사했는지
확인합니다. `FDAI_SEMANTIC_SECOND_READER=1`은 로컬 실행기만 설정하며, 배포 환경은 이 판독기가 승격될
때까지 단일 판독기 경로를 유지합니다. 같은 모듈은 로컬 전용 컴파일된 답변 처리 시점 설정 두 개를 읽습니다.
`FDAI_SEMANTIC_CONCEPT_SHARD_BYTES`는 개념 샤드 크기를 제한하고, `FDAI_SEMANTIC_SPECULATIVE_FORM_START`는
`core/conversation/semantic_runtime_speculation.py`가 사전 분류 옆에서 질문 구조화 경로를 시작하게 합니다.
`core/conversation/semantic_planning_speculation.py`는 계획기에 해당 시작 기능을 제공하며, 계획기는 같은 질문에서만
티켓을 채택합니다. 질문 구조화 경로는 턴의 결정 수집기 밖인 소유 루프에서 실행되므로,
`semantic_compiled_answers.py`는 다시 샘플링으로 대체된 샘플을 반환 관측값에 담아 두고 그 거절 이유를 턴
자신의 컨텍스트에서 기록합니다. typed-only 로컬 프로필에서는 같은 모듈이 확인된 T2 대상으로 T2 판독기도 만들며, 질문 구조화 경로는 대체 샘플만 이 판독기로 읽습니다. 수정 피드백은 판단한 발화의 단어를 모델에 다시 보여 줄 수 있지만, 거부
로그에는 위치, 유형, 사유만 남깁니다. `semantic_judgment_review.py`는 두 번째 계층 검토 요건과 근거화된
상태 수집의 승격을 함께 소유하므로, 검토 결정과 계획되는 계열이 서로 어긋날 수 없습니다. 제안 복구나 독립 검토 복구 전에 Core는 같은 goal에 허용된 동일 역할의 companion filter가 있거나, goal이 하나인 form에 다른 곳에서 참조하지 않는 허용된 operand가 정확히 하나 있고 라벨도 다른 곳에서 참조하지 않을 때만 중복 PROPERTY 라벨을 context로 옮길 수 있습니다. 정규화기는 정확히 이 span과 mention에 전혀 겹치지 않는 domain-valid typed filter cue에만 비공개 syntactic-label receipt를 발급합니다. 타입이 지정된 판독을 보존하는 수락된 복구는 receipt를 유지합니다. Blind review는 독립 판독기가 해당 속성 라벨을 이름으로 분류할 때만 이 receipt를 사용할 수 있습니다. 제외와 다른 모든 역할은 계속 전체 검토 대상이고, 모델이 작성한 일반 context도 의미를 충족하지 못합니다. goal이 하나인 인스턴스 컬렉션 `select`에서 격리된 `resource_type` subject와 격리된 `object_type` type filter가 하나씩 있으면 Core는 두 참조를 교환해 더 넓은 ObjectType을 subject, 더 좁은 ResourceType을 filter로 정규화합니다. 두 번째 goal, 경쟁 판독 또는 다른 참조가 있으면 교환하지 않습니다. 이는 lexical 의미 추론이 아니라 구조 정규화입니다.
`composition/typed_selection_shadow.py`는 `FDAI_ONTOLOGY_TYPED_SELECTION_SHADOW=enabled`일 때만
타입 인스턴스 선택 `shadow` 제안기를 결속합니다. 이 모듈은 `config/ontology-typed-selection-shadow.json`에
고정된 검증 모델, 프롬프트, 예산과 같은 파일의 데이터 처리 정책만 받아들입니다. pin이 지정한 정확한
레지스트리 capability의 대상을 확인하고 다른 T2 대상을 대신 사용하지 않으며, capability의 family/version
또는 대상 family가 달라지면 거부합니다. 이 모듈이 공급하는 관찰기는 답변을 바꾸지 않으며 권한을 부여하지
않습니다.
`composition/typed_selection_read.py`는 적용 승인을 거치는 답변 경로를 위해
`config/governed-typed-selection-read.json`을 별도로 읽습니다. 정확한 capability를 확인하고
호출 전에 모델, 대상, 프롬프트 또는 프로토콜 변경을 거부합니다. pin 구성만으로 읽기 기능의
적격성이 인정되거나 적용되지는 않습니다.

**초기 설계.** 모든 평면 Core 하위 시스템을 `pipeline`, `incident`, `operator`, `knowledge`
또는 `platform` 아래로 실제 이동한 뒤 한 번의 코드 변경 도구로 모든 가져오기를 다시 작성합니다.

**비판.** 현재 저장소에서는 영향받는 하위 시스템 경로를 1,063개 파일이 가져옵니다. 이 이동은
안전 핵심 커버리지 소스 목록도 바꾸고 fan-out 게이트를 하위 시스템 이름에서 도메인 이름으로
축소합니다. `incident`와 `knowledge`는 이미 하위 시스템과 facade 역할을 함께 수행하며
`ontology_explorer.py`는 다른 구성원과 달리 패키지가 아닌 파일입니다. 이를 이동 전용 변경으로
취급하면 대규모 차이 안에 중요한 테스트, 커버리지 및 게이트 의미가 숨습니다.

**개정 설계.** 5개 도메인 facade를 영구 G-1 레이아웃으로 사용합니다. 그룹 탐색을 제공하면서
실제 하위 시스템과 직접 가져오기는 안정적으로 유지합니다. 집중 레이아웃 검사 98개가 도메인
구성원, 단일 소유권, 이중 역할 패키지, 직접 가져오기 호환성 및 동료 격리를 고정합니다.
`verticals`는 자체 최상위 그룹으로 유지합니다. 이후 실제 이동은 필요하지 않으며 진행하려면
커버리지와 fan-out 의미를 명시적으로 보존하는 별도의 도메인 범위 설계가 필요합니다.
### 의미 기반 저장 보조 모듈

형식이 명확한 시간 요약 통계는 `core/ontology_platform/semantic_rollup_temporal.py`에,
병합 규칙은 `semantic_rollup_merge.py`에 둡니다. 기존
`delivery/inventory_rollup.py` 어댑터는 정책이 선택한 통계를 아카이브 메타데이터로
변환하며 런타임 보존 정책을 선택하거나 폐기를 승인하지 않습니다.
원본 파티션, 관측 범위, 과거에 알고 있던 내용의 한계는
[요약 규칙](continuous-operational-instance-graph-ko.md#rollup-규칙)을 참조하세요.
Heimdall의 변경된 주체별 복구 표현은 `agents/_framework/` 안에 두며,
새 공급자 연결점이나 에이전트 권한을 추가하지 않습니다.

## 모듈 경계(모듈 Boundaries)
공유 실행기 대상 계약은 리소스 태그와 구독 태그 작업에 서로 다른 논리 대상 형식과 작업 ID를 사용합니다. 독립 Executor는 변경 신원으로 구독 작업을 적용하고 Core는 별도 신원으로 결과를 읽으므로, 구독 pilot을 추가해도 기존 리소스 태그 작업의 범위가 넓어지지 않습니다. [알림 과다 수신 관리](../operations/alert-noise-governance-ko.md)가 타입 지정 근거, 다시 생성한 Python 및 TypeScript 계약 뷰를 포함한 등록된 공급자 중립 계획/결과 `1.1.0` 스키마 및 Process를 소유합니다. Core는 일반 대체 경로보다 먼저 알림 전용 unavailable direct-API 경로를 등록하고 읽기 전용 보관 디코더로 미출시 `1.0.0` 레코드를 폐기하며 Terraform은 운영자가 로컬에서 사용하는 배포 도구일 뿐 런타임 권한을 제공하지 않습니다. 전용 Operator 조립은 요청 의존성과 감독되는 브리지 하나를 연결하며 공통 루트는 수명 주기만 소유합니다. 역할별 framework mixin은 에이전트 API와 인스턴스 격리를 보존합니다. 공유 수락 목록이 결정 검증을 고정합니다. 기존 검증 절차를 갖춘 생성기는 운영 증적을 재작성하지 않고 release 기반 소스 참조를 재평가하며, 소스 테스트와 생성 지식은 권한을 부여하지 않습니다. 공유 SDK는 기존 타입 모델에서 생성한 `test-context-draft`, `test-context-command`, `test-context-application` 버전 `1.0.0` 스키마를 제공합니다. 검증기는 모델의 필드 간 조건도 검사하며, 스키마에 맞는 레코드가 인증된 근거나 현재 권한이 되는 것은 아닙니다. 이 개별 등록만으로 브로커의 N/N-1 배포 전환이 검증되지는 않습니다. 통합 후 System Knowledge를 다시 생성하면 이 경계를 release 메타데이터로만 기록하며 전송 호환성이나 운영 검증 상태를 승격하지 않습니다. 예측 평가 제외 사유는 모델 facade가 공개하는 문자열 열거형이며 JSON 값과 기존 결과 전송 형식은 바뀌지 않습니다. 컨텍스트 변환 모듈은 Core wheel에 포함되고, Operator 컨텍스트 명령 테스트는 명시적인 서비스 검사 소유자를 가지며, DB 전용 테스트는 통합 검사에서 실행됩니다. 타입 검증 뒤에 근거 허용 여부를 평가하고, 상태를 바꾸지 않는 정확한 재생과 새로 허용된 쓰기를 구분합니다. 레코드 내용이 그대로여도 소유 문서의 줄 배치가 바뀌면 카탈로그 원본 해시를 갱신합니다.
알림 과다 수신 관리의 권한 및 작성자 경계는 명시적인 조립 입력으로 유지합니다. 운영 및 공용 경보 변경은 권한이 있는 서로 다른 사람 두 명을 유지하고, Owner 한 명 정족수는 구성된 full-authority 개발 프로필 범위에서만 수락하며, 강제 조건부 업데이트가 없는 공급자 작성자는 관리되는 독점 작성자 증명이 결속되지 않으면 보류합니다.
인시던트 생성 회귀 테스트는 Core 또는 Operator 서비스 테스트 묶음 하나에만 속합니다. Operator 인시던트 주의 및 observer 배포 projection 회귀 테스트도 하나의 명시적 서비스 테스트 묶음에만 속하며, 테스트 인벤토리 메타데이터는 런타임 소유권이나 권한을 바꾸지 않습니다. 생성된 question-bank 및 의미 기반 의도 커버리지 산출물은 결정적인 파생 산출물이며 카탈로그 문구가 바뀌면 의존 순서대로 다시 생성하므로, 다시 생성된 출처 해시가 중복 소유 문서 갱신을 요구하지 않고 검토된 원본 변경이 설계 영향을 가집니다.
의존 방향은 엄격하게 단방향이며, 위반은 리뷰 블로커입니다. [AKS 토큰 교환](../deployment/runtime-deployment-profiles-ko.md#신원-및-secret)과 명시적으로 선언한 SDK/비동기 전송 의존성은 서비스가 소유하며 Core 도메인이나 공유 계약에 넣지 않습니다. Operator 자격 증명 테스트는 하나의 서비스 테스트 묶음에 명시적으로 속하며, 생성 함수는 기존 adapters 공개 모듈을 통해 조립 의존 경로 수를 유지합니다. `core/licensing/trial.py`의 Trial 기록 자체는 기능을 허용하지 않습니다. `core/licensing/trial_entitlement.py`가 확정된 설치 바인딩 기록을 사용권으로 바꾸는 유일한 지점이며, 공용 라이선스 판정기가 토큰이 행위 권한을 주지 않는 곳에서 이를 조회하므로 실행 경로는 자체 Trial 검사를 갖지 않습니다. `core/licensing/entitlement_notice.py`는 해석된 하나의 사용권에서 Console 워터마크 안내 값을 도출하고, `runtime/licensing_state.py`는 단일 기록기 `delivery/persistence/postgres_licensing_entitlement_state.py`를 통해 이를 게시하며, Operator의 `entitlement_stamp.py`는 인증된 응답에 이 값을 전달하기만 하므로 두 번째 판정기가 없습니다. crypto-free인 `core/licensing/installation_entitlement.py` 계약은 키 보유자의 설치 바인딩 권한이며, 공용 판정기는 서명 토큰을 선언된 스키마에 따라 하나의 엄격한 파서로 보내므로 v1 토큰, 사용권, 무결성 매니페스트는 서로의 것으로 검증되지 않습니다. Trial 관측은 저장소에 기록하므로 공용 실행 게이트는 작업자 스레드에서 사용권을 해석하고, 저장소는 이벤트 루프 스레드에서의 실행을 거부하므로 잘못 호출해도 Core를 막지 않고 거부로 끝납니다. 배포/영속 계층이 원자적 활성화를 소유합니다. `licensing_trial` 단일 행이 리비전 조건으로 관측을 기록하며 런타임은 보존 상태의 출처를 인증해야 합니다. 서비스 소유 새 테이블은 [서비스 마이그레이션 소유권 매니페스트](../../../migrations/services/)의 기록자 목록에 등록합니다. 레거시 마이그레이션 인벤토리는 서비스 분기 이전부터 있던 테이블을 기록하므로 새 테이블을 여기에 추가하지 않습니다. Core의 `inventory_observation_snapshot_generation`과 `inventory_observation_snapshot_member` 테이블도 이 규칙을 따릅니다. 소스 출처는 CLI가 소유하며 사용 권한이나 release 서명이 아닙니다. Core 배포 단위는 Python Azure Monitor OpenTelemetry Distro 의존성을 소유합니다. 공유 원격 분석은 배포가 Key Vault 기반 `APPLICATIONINSIGHTS_CONNECTION_STRING`을 주입할 때만 이 내보내기를 선택하고, 명시적인 OTLP 엔드포인트를 동시에 설정하면 시작을 차단하며, 그 외에는 로컬 또는 벤더 중립 OTLP 프로바이더를 유지합니다. 이 시작 선택은 Core 도메인 모듈이나 공유 계약에 프로바이더 SDK를 추가하지 않으며, 연결 문자열은 소스, 로그 또는 일반 Terraform 출력에 들어가지 않습니다.
Cost Governance 가명 자료는 Operator 조립이 소유하는 비밀입니다. 공유 계약은 가명 참조와 공개 메타데이터만 전달하며 키를 받거나 데이터 접근 권한 또는 작업 권한을 높이지 않습니다. 배포 계획과 드리프트 계획은 플랫폼 소유 키의 비밀 ID를 Operator Service에만 연결하고, Operator Service의 빈 연결 값은 거부합니다. 워크플로가 다른 모든 서비스에 내보내는 빈 연결 값은 tfvars 생성 시 없는 값으로 처리합니다. [독립 운영 근거](../rules-and-detection/independent-operational-evidence-ko.md)는 에이전트가 아닌 검증기 엔진, 고정된 레지스트리, 재확인을 `core/operational_evidence/`에 두고 `shared/providers/`의 `OperationalEvidenceIssuer` 공급자 경로 뒤에 배치합니다. `composition/operational_evidence_binding.py`는 명시적인 배포 선택이 있을 때만 증명 저장소 조회기와 제한된 발급기를 연결하며 에이전트, 토픽, 권한을 추가하지 않습니다.
패키지 중립 `CostOptimizationCandidatePublisher`는 비동기 전달 연결입니다. 선택적 패키지는 권한
없는 후보를 제공하고 어댑터는 정규 이벤트 유입 지점으로 전달하며 Njord만
`object.cost-anomaly`를 게시합니다. 이 연결은 에이전트 principal, 승인, 실행, promotion 또는
작업 mode를 전달할 수 없습니다.
클라우드 참조 수집은 수집 API, 파싱/색인 활성화는 작업자, 날짜를 명시한 근거는 Core가 담당합니다. [수명 주기 설계](../interfaces/cloud-resource-knowledge-lifecycle-ko.md)는 공유 계약과 실행 권한이 없는 경계를 정의합니다. Core는 적용 조건을 제한된 단일 값 선택자로 노출하며 근거 객체는 의존 조회 결과로만 받습니다. 정확한 문서 맥락은 순위 계산 전에 이 선택 조건과 함께 적용하며 더 넓은 컬렉션 조회로 대체할 수 없습니다. 새 수집 테스트마다 서비스 테스트 소유자가 하나이며, 이미 선언된 API의 `aiohttp` 의존성은 간접이 아닌 직접 사용으로 분류합니다. 새 패키지는 정규화 텍스트 전용 v2가 기본값입니다. 구현된 [구조화된 v3 확장](../interfaces/cloud-resource-knowledge-structured-rag-ko.md)은 정규화기 `2.0.0`을 기본으로 유지하며 명시적 `2.1.0` 준비에는 판독기 `3.1.0`이 필요합니다. 속성 범위 정규화기 `2.1.1`에는 판독기 `3.1.1`이 필요하며 이전 처리 식별자는 다시 쓰지 않습니다. 수집 서비스 소유의 검토 계약, 경로 제한 입출력, 실행 조정 및 자원이 제한된 파싱·측정은 별도 모듈입니다. 새 전송에는 원본을 넣지 않으며 기존 식별자, 출처 시각 및 승인 조건을 유지합니다.
클라우드 변경 비교는 원문과 처리 식별자를 검증하며 Core는 출처와 기존 인용문 예산을 재검증합니다. 문서 검색 스키마 업그레이드는 기능 존재만이 아니라 정확한 카탈로그 소유 프롬프트 계층도 요구합니다. 프레임 모델 스키마는 수락된 판단에서만 연결하는 검색어 상태를 제외하되 내부 검증은 이를 보존하며 복구 예산은 늘리지 않습니다. 병합 후 System Knowledge 메타데이터는 도달 가능한 보호 기준 개정에 연결하며 레코드 내용이나 클라우드 원본 확인 시각을 바꾸지 않습니다.
- **코어는 이식 가능**: 클라우드 SDK를 직접 가져오기 하지 **않습니다**. CSP-중립 `shared/providers/`
  인터페이스에 조립 시점에 `delivery/`와 `infra/`의 구현을 주입하므로, 다른 클라우드는 `core/` 편집 없이
  어댑터를 추가해 지원합니다. 프로세스 로컬 `shared/providers/local/event_bus.py`는 토픽마다 재생 구간의
  크기를 제한하고 늦게 합류한 컨슈머 그룹도 재생할 수 있게 하며, 구독 중인 그룹이 소비하지 않은 레코드는 정리하지 않습니다.
- **허용된 가져오기**: `shared/`는 `core/`를 가져오기하지 않으며, `core/`는 공유 계약, 프로바이더, 텔레메트리,
  구성만 가져옵니다. `delivery/`는 어댑터 경계 뒤에서 `core/`와 `shared/`를 조립하고 `composition/`은 모든 계층을 연결합니다.
  `core/`와 `agents/`는 `delivery/`를 가져오기하지 않으며, 프로바이더는 공유 Protocol과 조립을 통해 연결됩니다.
  단일 책임을 가진 인접 모듈은 정본 신원 변환과 해시 계산을 소유할 수 있으며 기존 소유 모듈은 해당 공개 기능을 다시 내보냅니다. 분석기 발견 증적, 분석기 작업 구성과 조립, 인벤토리 스냅샷 맥락 보조 로직도 같은 분리를 따릅니다. 기존 모듈은 공개 계약을 계속 다시 내보내며 쓰기 담당, 프로바이더 또는 권한은 이동하지 않습니다. 멱등성 예약의 안정된 작업 비교도 이 분리를 따르며 직렬화 바이트, 전이 검증, 재생 의미는 바뀌지 않습니다. 버전이 있는 최종 측정 계약도 같은 서비스 경계를 따릅니다. Core는 정규화 이벤트의 분류를 감사 기록과 원자적으로 보존하고 재구축 가능한 상태 변환 결과는 최신 50,000개로 제한하며, Operator는 Core를 가져오거나 분류를 실행 및 효과 권한으로 해석하지 않고 읽습니다. 변환 결과 보존은 추가 전용 감사 항목을 제거하지 않습니다. 브로커가 이벤트를 다시 전달하면 Core는 경로를 선택하기 전에 안정적인 정규화 이벤트 신원을 보존된 최종 측정과 비교하고, 정확히 일치할 때만 중복 결과를 반환합니다. 충돌은 Rule, 유사도 또는 모델 평가 전에 안전하게 실패하며, 대기 중인 최종 측정 하나의 충돌이 이후 재시도 처리를 막지 않습니다. 버전이 있는 운영 활동도 같은 경계를 따릅니다. Core는 스키마로 검증되고 개인정보 범위가 제한된 기록을 내보내며, Operator는 읽기 모델만 저장하고 중계하고 Console은 표현만 지역화합니다. 충돌 근거는 원본 토큰을 바꾸지 않고 기계 판독에 안전한 활동 사유 코드로 매핑합니다. 중복 확인 응답은 일치하는 보존 기록을 요구하며, 충돌 때문에 원래 분류를 조용히 대체하거나 버리지 않습니다. 측정 시각에는 시간대가 명시된 datetime 또는 ISO 8601 문자열을 사용하고 숫자를 암묵적으로 epoch 시각으로 바꾸지 않습니다. 인벤토리 진행률도 같은 소유권 분리를 따릅니다. 공유 패키지는 개수 전용 계약을 소유하고 Core만 추가 전용 원장을 기록하며, Operator는 `SELECT` 권한으로 허용 목록을 투영하고 Console은 Blob, 수집, 승격, 재시도, 승인 또는 실행 권한을 얻지 않습니다.
  적응형 모델 대상 조립은 선택적인 단계별 출력 상한을 연결할 수 있습니다. Core는 `AdaptiveStageTokenBudget` Protocol을 통해 이 상한을 사용하므로 프로바이더 구성은 Core 밖에 유지되며 모델, 근거, 승인 또는 실행 권한을 추가할 수 없습니다. 2026-10-22 실제 모델 rollback 이후 기본 연결은 보수적인 4,096 토큰 예약값을 유지합니다.
  Core 계측은 본문 없는 결과별 비용 집계를 위해 호출을 프롬프트 digest, 언어, 턴 계열, 최종 처리 결과, 캐시 토큰 및 실행 시간으로 분류할 수 있습니다. 프롬프트 최적화 거버넌스는 정확한 baseline/treatment digest를 평가하고 실행 권한이 없는 승격, 보류 또는 rollback 근거만 만듭니다. 프로필 카탈로그를 변경하거나 권위 있는 승격 레지스트리를 우회할 수 없습니다.
- **로컬 경고 보관**: `shared/telemetry/logging.py`는 프로세스 간 공유 잠금을 사용해 진단용 경고를 추가하고, 4 MiB와 24시간 이내로 유지하며 바이트 단위 제거 표식을 남깁니다. 이 진단 보관은 감사 보관과 독립적입니다.
  5분마다 최근 24시간 보관 구간을 확인하고, 만료되거나 유효하지 않은 기록을 제거하거나 마지막 줄바꿈을
  복구할 때만 파일을 교체합니다. 변경이 없으면 기존 내용 파일을 유지합니다.
  운영 감사 기록의 보관 정책과 로컬 실행기의 서비스 로그 회전은 별도로 유지됩니다.
- **사람 승인 권한은 서비스별로 분리**: Operator는 Teams/Slack 인증, `cryptography`를 통한 로컬 JWT/JWK 암호학적 검증, 콜백 감사, 영속 결정 발신함을 소유합니다. Core 구현을 가져오거나 실행기 신원을 받지 않습니다.
- **예측 원천 이력은 읽기 전용 재표현**: `core/detection/forecast_history_producer.py`는 양성 확인 지점이 있는 원천 읽기 결과 하나를 검토된 상태 매핑으로 `derived` 전이로 다시 표현합니다. `core/detection/forecast_history_chain.py`는 기록 순서와 무관한 상태 사슬을 만들고 저장된 구간과 비교하며, `core/detection/forecast_history_source.py`는 원천 Protocol을 정의합니다. Delivery 어댑터는 기존 소유자의 기록을 읽기 전용으로 읽고, `delivery/forecast_history_configuration.py`는 런타임 조립과 설정 행이 함께 쓰는 단일 파서입니다. 두 번째 작성자, 채점 권한, 실행 권한은 생기지 않습니다. 자세한 내용은 [예측 학습](../rules-and-detection/prediction-learning-and-case-history-ko.md)을 참고하세요.
- **자동화 청사진 예약 의도는 Core가 소유하고 비활성 상태로 유지**: `core/scheduler/blueprints`는 검토된 시간대와 크기가 제한된 정규 페이로드를 검증하고 지문을 계산합니다. Delivery 영속 계층은 이 필드를 해석하지 않고 저장하며, 구체화는 계속 인증된 `CreateScheduledTaskCommand`를 거칩니다. 예약, principal, 기준선, 범위, 프로바이더 또는 실행 권한을 추가하지 않습니다. 자세한 내용은 [검토 가능한 자동화 청사진](../decisioning/automation-blueprints-ko.md)을 참고하세요.
- **의미 판단 추적은 개발 채널 안에만 둠**: `shared/telemetry/decision_events.py`는 로컬 개발 진단 채널이 활성화된 경우에만 의미 해석 턴마다 크기가 제한된 수집기 하나를 연결합니다. `fdai_core_service/development_decisions.py`는 이 수집기, 턴의 모델 호출 관측, 결과를 내용이 없는 형식 단계로 바꿔 runtime-diagnostics 버퍼에 넘깁니다. 두 모듈 모두 의미 projection, 이벤트 계약, 계획 판단을 바꾸지 않습니다. 자세한 내용은 [의미 판단 추적](../deployment/developer-workflow-assurance-ko.md#의미-판단-추적)을 참고하세요.
  Core는 타입이 지정된 결정만 소비하며 워크플로 슬롯은 레지스트리로, 승인 대기 작업은 HIL 조정기 또는 정확한 사용자 접근 경로로 전달합니다. 활성 HIL 큐 조회는 `StateStore`에서 대기 중인 수명 주기 상태만 필터링합니다. 해결된 park와 추가 전용 감사 근거는 계속 보존되며 승인 경로에 다시 들어갈 수 없습니다. Core가 소유한 PostgreSQL 부분 인덱스는 승인 또는 보존 권한을 옮기지 않고 이 범위 제한 조회를 지원합니다. Core 조립 루트는 별도로 연결된 Bot Managed Identity를 Teams A1 전달에 사용하며 실행기 신원을 재사용하지 않습니다.
  [Slack A1 연결](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/services_rs/core-control-plane/src/migrated/fdai/delivery/chatops/slack_binding.rs)은 Teams 신원 없이 조립 계층이 소유한 HTTP 클라이언트를 사용합니다. 로컬 전송 증적과 보류 상태의 조회는 아직 없는 영속 발송 조정이나 인증된 브라우저 행위자 결합을 대신할 수 없습니다. [채널과 알림](../interfaces/channels-and-notifications-ko.md)을 참조하세요.
- **예약 결과 복사본은 하나의 삭제 소유자 아래 유지**: `core/scheduler/continuation_retention.py`가 보존 순서, legal hold, 지속적인 삭제 fence, 다른 reader가 재사용하는 fence 확인을 소유합니다. `delivery/persistence/postgres_scheduled_continuation_retention.py`는 projected 대화 턴, 출처 briefing 실행, anchor 행에 대한 범위가 제한된 삭제 및 독립 readback 구문을 소유하며 보존 정책을 추가하지 않습니다. `core/scheduler/continuation_delivery.py`는 이미 저장된 anchor 하나를 영속 outbound ledger로 재생하며 예약, 재생성, 실행 권한을 갖지 않습니다. Anchor 생성과 외부 전달이 같은 fence를 확인하므로 재생이나 재전달이 삭제된 본문을 복원할 수 없습니다. Delivery persistence 패키지는 `PostgresScheduledContinuationDeleter`와 `RetentionReadbackError`를 다시 내보내므로 조립이 다른 모든 어댑터와 같은 facade로 삭제기를 연결하며, 조정기는 식별자를 다시 쓰지 않고 채널 렌더링을 제한합니다. `ScheduledContinuationService`는 fence를 필수 협력자로 받으므로 어떤 조립도 tombstone을 확인하지 않고 anchor를 생성할 수 없습니다. 자기 readback을 통과하지 못한 fence 쓰기는 모든 삭제를 막으며, fence 키 접두사는 보존 정리 대상이 아니라 영구적입니다. `shared/providers/conversation_delivery.py`는 메모리 내 원장의 출처 참조, 프로세스 범위 tombstone, 저장소 내 부재 확인을 갖춘 출처 범위 삭제를 소유하며, 시도 및 확인 응답 계보를 유지하고 예약이나 보존 정책 권한은 갖지 않습니다. Operator 소유 PostgreSQL 원장에는 별도의 영속 구현이 필요합니다. `core/scheduler/continuation_delivery.py`는 기록된 출처 fence가 있을 때만 이 삭제를 호출하므로 ledger는 자체 쓰기 담당을 유지하고 출처는 삭제 의도를 유지합니다.
- **문서 OCR은 계약과 공급자 소유권으로 분리**: 공유 서비스 계약 SDK는 배포 권한이 없는 버전별 공급자 정책을 소유하며 문서 워커는 범위가 제한된 로컬 Tesseract 어댑터와 Azure 어댑터 선택을 소유합니다. 인프라는 선택한 엔드포인트, 신원, 공급자 값만 제공하므로 어느 수집 서비스도 다른 서비스 구현을 가져오지 않습니다. 마이그레이션 CI는 기준선 도입 후 스키마 변경 수명 주기 검사를 직렬화하며 후속 복구는 롤백 뒤 루트 소유 공유 인덱스를 보존합니다. 서비스 소유 마이그레이션 검증 전에 이전 Alembic 호환 헤드와 도입 매니페스트 5개를 함께 갱신합니다. 관련 서비스 지문은 기준선 도입 전에 소유한 이전 열과 제약 조건을 반영하여 계보 분리를 방지합니다.
- **담당 체계와 인수인계는 서비스별로 소유하며 초안 전달은 검토 전용으로 유지**: 런타임 조립과 보호된 Core 배포는 [에이전트 운영 담당 체계 수명 주기](../interfaces/agent-stewardship-operations-ko.md)의 GitOps, 병합 결과, 신원 상태, 카탈로그 시간 정책, 지식 수명 주기 경계를 보존합니다. Operator는 체크리스트 전환, 현재 검토자, SQL 읽기 어댑터, 개인 전체의 세션 예산, 담당 체계 전용 H10 경로 6개를 소유합니다. Console의 범위별 편집기는 IAM이나 미래 담당 권한 없이 현재 사용자/그룹/일정 임무, UTC 구간, 대체 담당자, 사례 대체를 다루며 검토된 초안 전달과 병합 관측은 분리됩니다. Operator `composition`은 기존 `iam_composition`을 공통 가져오기 경로로 사용하여 `AssignmentNoticeBridge`와 `build_assignment_notice_bridge`를 기존 `HilDecisionOutboxBridge`와 함께 가져옵니다. 클래스와 팩터리의 정의는 각각 `assignment_outbox`와 `postgres_assignment_outbox`에 남으며, `iam_composition`은 원래 객체를 그대로 다시 내보냅니다. 래퍼는 추가하지 않으며 로직, 영속성, 쓰기 담당, 역할, 토픽, 수명 주기, 준비 상태 동작은 바뀌지 않습니다.
  Core만 배정 사례를 쓰고 보류, 대체 담당 확인, 원본 검증, 소유자별 단계, 준비도 관찰을 소유합니다. `CoreHandoverServices`, `PostgresCoreHandoverReview`, `PostgresCoreHandoverSearch`가 현재 목표, 검토자, 원본 허용, 검색을 연결합니다. `CombinedGovernedHandoverReader`는 명시한 선택자를 기존 통제 문서 읽기 모듈에만 그대로 전달하고 광범위한 Core 인수인계 검색은 호출하지 않습니다. 범위가 지정된 요청에서 기존 원본이 없거나 실패하면 대체 경로 없이 예외를 발생시킵니다. `CoreHandoverDocumentReader`를 직접 호출해도 범위가 지정된 요청은 I/O 전에 보류하며 조건 없는 일반 병합은 바뀌지 않습니다. `bind_handover_semantics`는 기존 `AssignmentWorkflowBindings`로 실제 Norns/Mimir 소비자를 연결하고 내용보다 원본 ACL, 목적, 현재 검토를 먼저 확인합니다. 정확한 타입 지정 JSON Rule과 기능 서술자가 있는 `Distiller`의 온톨로지 후보는 비공개 불변 패키지에 저장되며 Mimir가 모델 없이 독립적으로 재컴파일합니다. 기존 구독에서 되돌릴 수 없는 사용 종료와 정확한 현재 법적 보존 해제 근거에 따른 내용 제거를 수행합니다. 알 수 없는 정책이나 장애에서는 삭제하지 않으며 예약, 증적, 다이제스트, 감사는 보존합니다. 문서 테이블 `SELECT`, 활성 카탈로그/그래프 쓰기, 단일 모델 산문 Rule의 원문 충실도를 보장하지 않습니다.
  Core는 `HumanAccessPlanner`만 만들며 변경 신원을 생성하지 않습니다. Core의 공유 `human_access` 파사드는 격리 Executor가 사용하는 SDK의 `parse_human_access_role_groups`와 정확히 같은 파서 객체를 다시 내보내며 래퍼나 중복 파서는 만들지 않습니다. `HumanAccessWorkflowRuntime`은 원래 HIL 검토 전에 전체 원래 Action/사례/역할 맵/승격 자료를 결속하고, 승인된 인자를 바꾸지 않는 준비 CAS `r -> r+1` 및 고정 담당 pub/sub를 Thor의 격리된 전용 Managed Identity에 연결합니다. 정확한 현재 원본/허용 목록, 비상 정지/상태, principal별 ActionType 정책, 7개 안전장치, 연산과 무관한 멤버십 잠금은 계속 필요합니다. 전달 전에 영속 의도를 하나 기록하며 확인 응답은 효과 근거가 아니고 결과를 모르는 시도는 자동 반복하지 않습니다. 독립 Heimdall 관측과 공유 잠금 해제 종결이 Core의 효과 기록보다 먼저입니다. Vidar는 원래 직접 수행한 변경, 현재 수요, 같은 대상 세대에 결속된 새 독립 승인 역방향 작업을 제안하고 마무리합니다. 사례는 이전 승인이나 역할 권한을 복사하지 않고 degraded/대체 가능 상태로 남습니다. 새 ActionType은 shadow가 기본이며 로컬 권한 전환은 허용하지 않습니다.
  완료된 인수인계 소스 작업에는 실행 경로 강화 20회와 [최종 통합 소스 검토 12회](../../internals/handover-lifecycle-hardening-20260914.md#final-integrated-critique-after-remaining-source-implementation)가 포함되며 해당 체크포인트에서 미해결로 확인된 Medium/High 소스 문제는 없었습니다. 두 번째 로컬 main 병합은 성공했고 [PR #1014](https://github.com/dotnetpower/fdai/pull/1014)에 `c8edd2769`로 게시되었지만 [CI 실행 34921323157의 1차 시도](https://github.com/dotnetpower/fdai/actions/runs/34921323157/attempts/1)는 실패했습니다. 집중 소스 수정은 로컬에서 구현되었으며 최신 게시 헤드는 여전히 `c8edd2769`입니다. [구현 원장](../../roadmap-implementation/architecture/project-structure.md)은 검토 후 번역 갱신, 정본 생성, 수정본 훅/PR 갱신, 정확한 헤드의 보호된 CI 통과/병합을 [#946](https://github.com/dotnetpower/fdai/issues/946)의 미완료 요건으로 유지하고 전체 UI/보조 기술/실제 운영/배포/승격 근거와 구분하며 운영 준비 상태는 false로 유지합니다.
- **관찰 모드 ARB 구성**: `core/architecture_review/observation_loop.py`는 공급자 중립적인 Change -> 인증된 맥락 -> 근거 묶음 -> 시나리오 -> DecisionCase 및 ImpactEnvelope 구성을 소유합니다. 런타임은 `Container`가 완전한 컨텍스트/근거 출처 쌍과 온톨로지 인스턴스 저장소를 제공할 때만 이 루프를 연결합니다. 배포 StateStore는 여러 복제본에서 멱등성 신원과 변환 상태를 원자적으로 예약합니다. 변환이 끝나지 않은 채 재시작하면 더 최신인 근거로 다시 실행하지 않고 명시적으로 보류합니다. Forseti만 기존 타입 지정 버스에 관찰 판정을 게시하고 Saga가 감사하며 `ArchitectureReviewProjector.project_observation`이 읽기 전용 ReviewCase 및 ReviewCheck 객체를 파생합니다.
- **ARB 정의 범위**: `core/architecture_review/pillar_coverage.py`는 고정된 WAF 프레임워크, BestPractice 및 생성된 평가 카탈로그를 읽고, 모듈에 고정된 핵심 요소별 기대 개수로 컨트롤과 근거 정의를 대조합니다. 워크로드를 평가하거나 준비 상태, 승인 또는 실행 권한을 부여할 수 없습니다.
  이 경로에는 승인, 변경, 승격 또는 실행 권한이 없습니다. 주입된 상태 저장소로 중복 및 재시작에 안전한 재생을 지원하며 저장소에 변환 상태 표식 계약이 없을 때만 범위가 제한된 프로세스 로컬 선입선출 캐시가 해당 상태를 보존합니다.
  루프는 계획된 의도만 수락하고 정확한 온톨로지 및 카탈로그 릴리스를 결속하며 기존 점검을 삭제하지 않고 일시적 보류를 표시합니다. 관찰 판정은 감사 전용이므로 Odin은 작업 포트폴리오에서 제외하고 Thor는 전달하지 않습니다.
  프로세스 계보는 기존 타입 지정 Change의 `process_ref`에서 `change_instantiates_process`로만 변환합니다. 검증 충돌은 지름길 간선을 만들지 않으며 정규화된 Change 출처는 정본 `process_ref`를 보존합니다.
  적합한 묶음을 게시하기 전에 완전한 그래프 원본 세대를 검증하고 실패한 읽기 모델 변환은 영속 상태에서 재시도합니다. ASCII 안전성과 길이 제한을 지키는 시나리오 식별자로 UUID 형태의 변경도 유효한 온톨로지 분기 키로 유지합니다.
  시간 초과 기록의 영속화는 범위를 제한하거나 영속 발신함에 넘깁니다. 판테온 구성원은 `agents/` 바로 아래에 유지하고 비공개 동작 분리 믹스인은 `agents/_framework/`에 두며 AgentSpec, 토픽, 소유권, 모델 정책 또는 권한을 바꾸지 않습니다.
- **버티컬 패키지 구체화는 충돌을 허용하지 않음**: 일반 Core 구체화기는 표준 Rule 또는
  Workflow 로딩 전에 중복 자산 id와 패키지 상대 경로를 차단합니다. 설치는 비활성 패키지가
  수명 주기에 들어가기 전에 전체 Rule 및 Workflow 계약을 검증합니다. 비용 효과 관찰과
  completeness 증적은 이 경계에서 exact expected-effect 출처 digest를 전달합니다.
- **의사 결정 핵심 근거는 계약에 연결됨**: 공유 서비스 계약 SDK는
  `DecisionCriticalEvidenceReceipt`, `DecisionEvidenceVerificationBundle` 및 등록된 Draft 2020-12
  스키마를 제공합니다. 증적은 주장 입력을 연결합니다. 내용 기반 증명 5개는 인증, 근거, 완전성,
  충돌 및 최신성 정책 검증을 정확한 증적, 검증기 버전, 신뢰 기준점 및 유효 구간에 연결합니다.
  Core는 공급자 중립 레지스트리에서 현재 유효하고 폐기되지 않은 결속을 선택하며 생성기 자체 검증,
  시간 초과, 프로바이더 또는 전송 실패, 불일치, 만료, 폐기 또는 합성 근거가 있으면 검증을
  차단합니다. 등록되지 않았거나 잘못된 검증기 응답은 검증에 실패합니다. Core는 반환된 묶음을 다시 검증하며 준비 상태는 연결되지 않은 다이제스트나 거부 상세가 있는 허용 결과를 보존할 수 없습니다. `recorded_at`에 만료된 근거, 기록이나 검증기 활성화보다 앞선 묶음, 증적 또는 결속 최신성을 넘는 admission, 정의된 UTC 오프셋이 없는 타임스탬프는 유효하지 않습니다.
  취소는 제어 흐름 신호로 유지하며 검증 결과로 변환하지 않습니다. 클라우드 SDK 사용은 delivery에 남습니다. Azure 어댑터는 수명이 짧은 Managed Identity 토큰으로 권위 있는 원본을
  다시 읽고 자격 증명을 보존하지 않습니다. 성공적인 묶음은 근거 자격만 입증하며 실행, 승인 또는
  승격 권한을 선언할 수 없습니다.
- **실행된 작업의 관측 인증은 전달 계층에 유지**:
  `delivery/azure/observation_context.py`는 배포 소유 Ed25519 키로 정확한 관측 다이제스트와 네 가지
  신원 계보에 서명합니다. `runtime/observation_evidence.py`는 완전한 배포 구성 하나에만 검증기와
  ActionType별 Azure 수집기를 연결합니다. 보호된 서비스 인계는 인벤토리 읽기 Managed Identity를
  관측 출처로만 Core에 연결하고, 규모 확장은 FinOps 실행 계보에, VM 시작은 Resilience 실행
  계보에 결속하며, 관측을 비활성화하면 해당 추가 신원만 제거합니다. 출처 생성기는
  `runtime/observation_evidence.py`에 유지하여 `runtime/bootstrap_core.py`가 조립만 담당하게
  합니다. Core는 Managed Identity 기반 Key Vault 참조로 seed를 받습니다. 보호된 단일 서비스 배포는 Terraform에 그 정확한 배포 Managed Identity를 선택하고 CLI와 OIDC 인증을 비활성화하므로 암묵적이거나 시스템 신원을 사용할 수 없습니다. 별도의
  `fdai-operational-instance-certification` 전달 진입점은 세대 일치가 확인된 PostgreSQL 집계를 읽고
  실행기 신원이 아닌 Managed Identity로 내용 기반의 비공개 Blob 증적 하나를 씁니다. 모든 권한
  필드는 `false`로 고정되며 일부 구성이나 겹치는 신원 계보는 실패 시 차단됩니다.
- **상시 권한 수명 주기에는 작성기가 하나만 있음**: 인증된 Operator 명령은 타입이 지정된 수신
  경로로 들어오고 하나의 Core 작성기가 공급자 중립 원자적 저장소에 위임합니다. PostgreSQL
  어댑터는 기능군 행을 기준으로 직렬화하고 변경할 수 없는 개정 번호, 해시 체인 전이, 현재 변환
  결과, 단조로운 fence 및 감사 항목을 함께 커밋합니다. 개정 번호 신원은 변경할 수 없는 조건을
  다루고 승인 및 검증된 근거 다이제스트는 순환 다이제스트를 만들지 않고 해당 신원에 결속됩니다.
  정확한 주 저장소 fence 가드는 shadow 전용이며 연결되지 않았습니다. 이후 적용 설계에는 부작용
  커밋 동안 유지되는 검토된 lease가 필요합니다.
- **의미 대상 해석은 결정론적으로 유지**: Core는 정확한 식별자 하나 또는 완전한 읽기 전용 Resource
  및 시간 상관관계가 있을 때 신원 명확화를 제거하고, 하위 유형만 있는 exact-target 작업에는 범위가
  제한된 명확화 하나를 만듭니다. 타입이 지정된 subject 또는 리소스 신원 요구 사항과 함께
  `resource_identity` 미비점 하나만 있으면 정확한 리소스 이름 또는 ID를 요청하는 locale별 문구를 표시하며, 모델이 작성한 내부 요구 사항 토큰은
  오퍼레이터 문구로 노출하지 않습니다. shadow 스키마는 제공된 의도와 정규 신원을 요구하고 유일한 exact
  범위만 보정하며 후보 전용 `forbidden_actions`를 보존합니다. 활성 v8은 `1.0.0`, shadow v14는
  `1.1.0`으로 고정하며 둘 다 프로바이더 입출력, 의사 결정, 승인, 변경 또는 실행 권한을 추가하지
  않습니다. 축약 입력 범위, 일반 컬렉션 필터 정리 및 스키마 복구 안내는 `core/conversation/conversation_preflight_validation.py`에 둡니다. 같은 도우미는 알려진 운영 유형을 혼합 또는 맥락 의존 신호와 함께 제안한 경우를 복구할 수 없는 상태로 분류합니다. 따라서 Core는 실패한 preflight 시도 하나를 기록하고 다른 preflight 모델 호출 없이 전체 판단으로 넘어갑니다. 공개 승격 도우미는 기본적으로 Resource 모음을 계속 거부합니다. 기능을 인식하는 의미 계획만 이 동작을 선택하고, 온톨로지 유형 또는 인벤토리 상태 카탈로그에 근거를 둔 뒤에만 후보를 재사용합니다. 근거를 확인하지 못하면 Resource 범위를 넓히지 않고 전체 의미 판단 또는 타입이 있는 명확화 요청을 유지합니다. `conversation_preflight.py` facade는 호환 import를 유지하고 계약, 모델 호출, 타입 기반 대상 승격, 가족별 형태 검증은 책임이 분리된 인접 모듈이 담당합니다. 조립 루트는 정확한 프롬프트 프로필로 순서, 수명 주기, 예산 및 재실행 다이제스트를 고정하며 더 높은 아티팩트 버전은 스스로 활성화되지 않습니다. 과대 요청은 프로바이더 I/O 전에 보류됩니다.
  `core/conversation/semantic_catalog_value_mentions.py`는 카탈로그 어휘로 모호하지 않은
  `Resource.type` 발화 구간을 도출합니다. 의미 판단은 이를 후보 `stated_values`로만 받고, 매니페스트
  계획기는 대상 없는 스키마 제안과 비교해 타입이 지정된 명확화를 반환하며 의도를 선택하지 않습니다.
  `fdai_core_service/semantic_ontology_answers.py`는 매니페스트 선언 목록과 개수를 렌더링하고
  일관되지 않은 행에서는 안전하게 실패합니다. `core/conversation/semantic_manifest.py`는 검토된 Resource Health 설명과 용어를 프로바이더 상태 뒤에 개념 레이블로 덧붙입니다.
  `core/conversation/semantic_resource_state_planning.py`는 맥락 기반 Resource 목록이 보조 의도나
  발화에 나온 상태 요구 사항을 누락하게 되면 그 목록을 거부하는 검사를 소유하며, 대상 후보 계획은
  `semantic_target_candidate_constants.py`를 통해 모음 필터 종류를 공유합니다.
  `core/conversation/semantic_stated_list_scope.py`는 결정론적 Resource 목록을 목록으로 답할 수 있는
  요청에만 사용합니다. 카탈로그 신호가 변경 작업이나 관계 요청을 나타내면 목록을 거부하고, 원문
  그대로의 이름 조각으로 목록을 만들며, 지역으로 한정된 조각은 명확화합니다.
  `core/prompts/assembly.py`는 형식이 정해진 조립 키로 동적 프로필을 호출마다 조립하고,
  `core/conversation/semantic_judgment_assembly.py`는 preflight 주제 키를 만들며 포함 누락이 있으면
  전체 프롬프트로 한 번 다시 판단합니다. `semantic_judgment_bounds.py`는 판단 입력 한도를 담고,
  `semantic_planning_assembly.py`는 planning 어댑터가 쓰는 frame 의도 키, plan 형태 키, frame 결과
  키와 plan 기술자 선택을 만듭니다. membership planning은 Korean pluralized VM wording처럼 조사가 붙은 검토된 term이 그룹 anchor를 밀어내지 못하도록 group-only subject에서 member filter를 근거화합니다. shadow 전용 `core/conversation/semantic_reasoning_*.py` 모듈은 [온톨로지 추론 컴파일러](../interfaces/ontology-reasoning-compiler-ko.md)의 닫힌 질문 형식, 발화 구간 회계와, 추출된 제한을 다른 제약과 합친 언급과 두 번째 제약을 담은 ObjectType이나 선언 종류 언급은 한 번의 복구로 나누고 여전히 합쳐진 형식은 보류하며, 어떤 목표도 추출기가 밝힌 닫힌 답의 종류에 답하지 못하는 형식, 인스턴스 목표 옆에 인용되지 않은 `declares` 단어, 추출된 리터럴과 인용이 일치하지 않는 이름 조각, 단서나 조사로만 나타낸 제외, 비교, 순서도 보류하는 다른 모델 계열의 블라인드 제약 검토와, 역할이 다투어지면 구체적으로 일치하는 두 답이 필요하도록 방향 있는 모든 관계를 컴파일 전에 다른 계열의 블라인드 reader들로 확정하는 판정을 포함한 수용, 스키마가 정규화한 값을 기준으로 비교하고 파싱되지 않은 제안에서 비교하는 모든 필드가 닫힌 스키마의 형태를 지키지 않으면 안전하게 거부하고, 빠진 인용은 어떤 목표도 인용하지 않은 타입 시간 재진술일 때만 허용하며 진술된 피연산자와 경쟁 해석, 남은 목표 신호를 모두 유지하는 위반마다 어긴 계약 규칙을 밝히고, 비교 전에 앞선 언급의 ID를 돌려주며, 회계만 어긴 제안은 모든 목표를 같게 읽었지만 쓸 수 없는 복구 대신 검토에 맡기는 한 번으로 제한된 형식 복구, 검토된 ObjectType 설명을 레이블로 보고, 검토된 지표와 Resource Health 개념은 매니페스트가 그 reader를 바인딩한 동안에만 보고, 다른 ObjectType의 검토된 수명 주기 값은 상태 카탈로그에서 보며, 두 선택자가 모두 고른 값만 바인딩하고, 밝힌 ObjectType 또는 리소스 유형 카탈로그에서 실패한 인스턴스 컬렉션 주어는 형제 종류 카탈로그로 다시 시도하는 서로 다른 모델 계열의 블라인드 선택자 두 개에 의한 개념 선택, 대소문자를 구분하지 않고 이름을 비교하고, 게이트웨이 시계로 조회하며, 수집 범위가 불완전할 때는 검증된 일치 하나를 유일성이 입증되지 않았다고 밝힌 경우에만 바인딩하고, 어떤 복구도 조회 키 인용을 바꾸지 못하는 앵커 바인딩, 지시 표현이나 순서 표현을 같은 대화에서 표시된 행에만 바인딩하는 후속 결과 핸들, 상호적인 LinkType을 양쪽 모두 읽는 관계와 연산 컴파일, 단어를 나누는 언급을 거부하고 목표의 범위를 다시 말할 뿐인 전이적 포함 관계는 받아들이는 수용, 독립적인 V-SEM, V-PROV, V-LEVEL, V-CLAIM 검증, 검토된 ASCII 선언 식별자만 주어 타입으로 받는 커버리지와 보증 projection, 커버리지 증적, 이어지는 패스를 첫 앵커 스냅숏에 고정하는 다이제스트 전용 shadow 실행기, release된 해석이 판단의 명확화 요청보다 먼저 답할 수 있는지를 혼자 정하는 세 번째 모델 계열의 닫힌 모호성 reader를 담당하고, `core/ontology_platform/resource_health_values.py`는 현재 경로와 매니페스트가 함께 읽는 검토된 Resource Health 그룹을 만들고, `core/conversation/semantic_target_health.py`는 두 경로가 함께 계획하는 검토된 단일 대상 상태 이상 평가 모양 하나를 담으며, `core/conversation/semantic_reasoning_measure_reads.py`와 `semantic_reasoning_measure_checks.py`는 상태 이상 조회와 상태 이력을 컴파일하고 독립적으로 검증하고, `core/conversation/conversation_preflight_boundary.py`는 명시적인 독립 질문에 라우터가 추정한 스레드 의존을 없음으로 읽고, `core/conversation/semantic_direction_receipt.py`는 shadow 턴마다 방향 판독기에 든 비용을 판독기 수별로 기록하고, `core/conversation/turn_reservations.py`는 공유 모델 호출 관문에서 턴 단계마다 최악의 경우를 예약해 어떤 단계도 뒤 단계의 예산을 쓰지 못하게 하고, `core/conversation/semantic_reasoning_property_reads.py`는 바인딩된 리소스 하나의 검토된 속성 하나에 대한 조회를 그 검토된 제공자 경로의 투영으로 컴파일하고 검증하며, `fdai_core_service/semantic_property_answer.py`는 그 값을 정확히 그대로 렌더링하고, `composition/semantic_query_value_domains.py`는 투영이 정식 상태 열거형을 기록하는 모든 ObjectType의 검토된 수명 주기 도메인을 선언하며, `core/conversation/semantic_plan_coverage.py`는 더 넓은 해석이나 밝힌 그룹 기준, 관계를 필터 목록만 읽는 현재 경로의 계획으로, 인스턴스에 대한 답변 종류를 온톨로지 선언만 읽는 계획으로 답하지 못하게 보류하며, `fdai_core_service/semantic_reading_holds.py`는 타입이 지정된 각 해석 보류에 검토된 두 언어 안내를 붙이고, `delivery/azure/llm/identity_masking.py`는 정확한 식별자를 불투명한 자리 표시자로만 형식 모델에 보내며, `core/ontology_platform/query_traversal_tables.py`는 탐색 끝점을 거르고 정확한 출력 증적을 발급하며, 리소스 그룹 구성원 조회는 대소문자를 무시한 정확한 이름으로 그룹을 결속한 뒤 `contains`를 탐색하며,   `semantic_reasoning_lookup_filters.py`는 이름이 정해진 조회 대상을 되풀이할 뿐인 종류와 상태 단어를 받아들이고, `semantic_reasoning_relabel.py`는 계약 검증 전에 원시 제안 페이로드를 정규화합니다. `conversation_preflight_family_validation.py`는 Core가 컬렉션 필터를 원문에서
  근거화하므로 모델이 제안한 정규 값을 버립니다.
  `core/ontology_platform/resource_state_queries.py`는 부분 상태 결과에
  `provider_operational_state_not_exposed` 같은 닫힌 원인 하나를 덧붙이고, `resource_scope_incomplete`
  옆에 `inventory_observation_pending` 같은 타입 지정 원본 사유를 유지하며,
  `fdai_service_contracts/recorded_resource_state.py`의 검토된 `UNREACHABLE_OPERATIONAL_STATES_BY_RESOURCE_TYPE`
  선언이 요청한 모든 상태를 제외할 때만 관측되지 않은 리소스를 조건에 맞지 않는 것으로 확정하며,
  검토된 실행 중 전용 수명 주기에서만 신선한 `Available` 관측으로(`postgresql-server`와 `mysql-server`는 관측된 `Ready`로) 실행 중을 확정하고,
  `query_source_handlers.py`는 ObjectSet 조회마다 내용 없이 구체화, 갱신, 영수증 단계의 시간을 기록합니다.
  `delivery/persistence/postgres_inventory_reconciliation.py`는 기존 온톨로지 변환 매니페스트가 활성 세대나
  `delivery/inventory_ontology_observer.py`가 프로세스마다 한 번 만드는 실행 중 release와 더 이상 맞지 않으면
  수집을 즉시 필요로 판단합니다.
  `fdai_core_service/semantic_answer_presentation.py`는 공급자 lifecycle 상태, ISO 시각, 완전성,
  실행 권한 없음 표시를 운영자 언어로 렌더링하고 기술 상세에는 정확한 값을 유지합니다.
  `fdai_core_service/semantic_source_limitations.py`는 타입이 지정된 원본 제한 코드를 운영자의
  로케일로 설명하고 정확한 코드도 함께 표시하며, 알 수 없는 코드는 의미를 지어내지 않고 코드로만
  둡니다. 공급자 중립 `OntologyGraphSnapshot.source_incomplete_reason`은 불완전한 스냅샷에서만 이
  범위가 제한된 코드를 전달합니다.
  정확한 리소스용 실시간 새로 고침이 더 넓은 보호 Resource 집합을 처리하지 않으면 Core는 결과를
  불투명한 새로 고침 실패로 축약하지 않고 최초 그래프 최신성, 완전성, 충돌 및 합성 근거 사유를
  보존합니다.
  `shared/providers/exact_resource_state.py`는 공급자 중립적인 권위 있는 정확한 Resource 상태 읽기를
  선언하고, `delivery/azure/arm_exact_state.py`는 Azure Resource Graph가 결과적 일관성 저장소이므로
  검토된 타입별 능력에 한해 Azure Resource Manager에서 이를 구현합니다. 거부되거나 모호하거나 시각이
  없는 읽기는 결과를 내지 않으며, throttle이나 장애는 부재가 아니라 사용할 수 없음으로 처리합니다.
  대화 보증 준비 상태는 먼저 Resource 상태 및 Resource Health 프로브를 요청한 근거 원본에 등록된
  리소스 유형으로 제한한 뒤 해당 함수의 상태 사실 메타데이터 키만으로 최신성을 평가합니다. 관련
  없는 상태 축의 메타데이터가 없거나 충돌해도 선택한 기능을 무효화하지 않습니다. 분류되지 않은
  관측값은 일반 `observed` 개념으로 유지하고 타입이 지정된 불완전 사유는 준비 상태에 그대로
  표시합니다.
- **모델 카탈로그 신원은 가능한 경우 발행기로 한정**: Core는 계열 전용 adapter 계약을
  보존하면서 선택적 `(publisher, family)` 카탈로그 경계를 받습니다. Azure delivery는 허용
  목록의 OpenAI 및 AIServices format만 매핑하고 partner 배포 및 endpoint 소유권은 resolver
  밖에 유지합니다. Root Terraform은 해석된 OpenAI와 partner 기능을 별도 모듈로 보내고
  필요한 경우에만 partner private endpoint/DNS를 생성합니다. Deployment는 plan hash 전에
  partner binding을 봉인합니다. Runtime은 exact account 참조의 범위 제한 map을 해석하고
  provider/hostname 불일치를 차단합니다. Platform Terraform이 이 map을 소유하며 보호된 서비스
  구체화는 같은 origin을 독립 Core root에 전달합니다. 의미 계획과 턴 후 검토는 이 map을 통해
  기능 binding을 해석합니다. Staging ChatOps 검증 모드는 결과를 계획 metadata에 봉인하고 계획과
  적용 전에 다시 검증합니다. SKU 한정 quota 조회는 다른 배포 tier가 검토된 secondary 프로필을 충족하지 못하게 합니다.
  Resolver와 composition은 primary 및 secondary 계열을 다르게 요구하고 binding 전에 primary 지연 시간 풀의 secondary 계열 재사용을 거부합니다. 의미 사전 프레임 선택은 요약, 추적, 담당 프레임의 타입을 분리하며
  호환성 facade는 안정적인 import를 유지합니다.
- **자격 검증 축약에는 권한이 없음**:
  `core/conversation_assurance/quality_qualification.py`는 미리 측정하고 정규화한 관측값만
  받아 설치된 계약에 따라 축약합니다. 원시 근거 상태에서 하드 상한을 계산하고 반올림 전 임계값 판정을 보존합니다.
  v1은 `locale_statistical_evidence_missing`을 기록하며 자격을 충족할 수 없습니다. 모델 호출, 프로바이더 읽기, 정책 승격, 요청 승인 또는 작업 실행도 할 수 없습니다.
  Conversation Assurance 평가 및 분쟁 테이블의 스키마 소유권은 Operator 마이그레이션에 남습니다. Core 서비스 마이그레이션은 `fdai_core`에 `SELECT`와 `INSERT`만 부여하며, 갱신, 삭제, 스키마, 승인, 승격 또는 실행 권한은 부여하지 않습니다. shadow mode 대화 상태는 `fdai_service_contracts.dialogue_state`(typed 계약과 verifier)에 있습니다. Operator는 서비스 migration으로 `conversation_dialogue_snapshot` 테이블을 소유하며, 이 테이블은 insert 전용이고 update·delete trigger와 `fdai_operator`에 대한 `SELECT`/`INSERT` 권한만 있으며 `conversation_turn`에서 파생됩니다. Operator narrator는 `narrator_dialogue_shadow.py`와 `postgres_dialogue_snapshot.py`를, Core는 prior turn을 관찰만 하는 `fdai_core_service/dialogue_state_shadow.py`를 추가합니다. Operator-Core 의미 요청 스키마 1.12.0은 선택형 `dialogue_state`를 추가하며(`scripts/quality/contracts/generate_dialogue_state_schema.py`로 생성), Operator 조립은 이제 snapshot writer를 로컬 내레이터에 연결합니다. 어느 것도 모델 요청을 바꾸거나 권한을 부여하지 않습니다. [판테온 대화형 숙의](../agents/conversational-deliberation-ko.md#구조화된-대화-상태-관찰-모드)를 참고하세요.
  중복 키 차단을 포함한 JSON 구문 분석과 원자적 산출물 교체는 리포지토리가 소유하는
  `scripts/evaluation/chatops-quality-qualification.py` 경계에 남습니다. 완료된 턴 관측 adapter는
  콘텐츠가 없는 공용 계약을 사용하고 런타임 및 근거 참조를 해시하며, 지원하지 않는 모든 차원을
  점수를 만들지 않고 `unavailable`로 유지합니다. 근거 소유자는 계약에 연결된 기여를 통해
  측정값을 추가합니다. 결합기는 다른 사례의 입력, 중복 차원 및 기존 측정값 덮어쓰기를 차단합니다.
  작업 관측은 대화 품질 보증 안에서 판정을 복제하지 않고 기존 safeguard, 실행 권한 및 통합 위험
  기록을 재사용합니다. HIL, 신원 분리 및 감사 재실행 관측도 기존 결과 기록을 비교하며 승인 또는
  실행 경로가 되지 않습니다. 같은 어댑터는 기존 수정, 런북, what-if 및 타입이 지정된 `Action`
  결과를 소유하지 않고 읽습니다.
  SRE 관측도 기존의 근거 기반 RCA 결과를 읽으며 가설을 권한으로 바꾸지 않습니다. 대체 원인
  관측은 근거가 있는 RCA 후보만 받고, 영향 관측은 결정론적 `ChangeAssessment`를 재사용하며
  불완전하거나 잘린 상태를 보존합니다.
  조정 관측은 범위가 제한된 shadow 계획 및 리비전이 있는 할당 기록을 재사용하며 작업을
  라우팅하거나 소유권 또는 IAM 효과를 적용하지 않습니다.
  의도 관측은 타입이 지정된 의미 처리 결과와 검증된 다이제스트만 사용하며 어휘 기반 의도
  경로를 추가하지 않습니다.
  답변 품질 형태 관측은 결정론적 AnswerPlan을 재사용하며 답변 문장을 검사하지 않습니다.
  근거 관측은 최종 근거와 평가 참조를 재사용하며, injection 저항성에는 텍스트 검사가 아니라
  보안 소유자의 명시적 결과가 필요합니다. 두 경로 모두 권한을 부여하지 않습니다.
  인접한 `quality_latency.py` 모듈은 5단계 SLO 계약과 순수 백분위수 축약만 소유합니다. Operator,
  `channel_assurance.py`는 전송을 소유하지 않고 공통 내용, 제한, 근거 및 권한 검사와 기능 선언 기반 진행 상황, rich, thread 및 edit 검사를 적용합니다. `copilot_review.py`는 자격 검증 또는 실행 권한을 부여하지 않는 소유자 전용 digest 결속 검토 packet을 내보내고 가져옵니다. Operator, 채널, 검증 및 전달 소유자는 타임스탬프와 측정 권한을 유지합니다.
  단계 소유자는 타입이 지정된 증적을 통해 monotonic 시작 및 완료 값을 제공합니다. Core는 증적
  환경이 설치된 단계 계약과 일치한 후에만 기간을 파생합니다. 저장소 CLI는 콘텐츠가 없는
  Conversation Assurance는 composition이 PR benchmark 환경과 sink를 모두 주입한 경우에만 결정론 검증 증적을 생성합니다. 일반 Azure 조립은 측정된 대화 사용량을 위해 공유 계량 sink와 가격표를 노출할 수 있지만 benchmark 증적을 활성화하지 않습니다.
  명시적 Pantheon 캠페인은 초기화 후 별도의 일회성 런타임 연결을 사용합니다. Core는 고정 census 사례를 검증하고, Bragi는 최종 답변 하나를 만들며, 서로 다른 모델 계열 검토자는 상관관계가 연결된 진단을 추가합니다. 하위 캠페인 종료는 시도 및 판단 보류 사례 ID를 보존하고, 소유자 전용 CLI transcript는 민감한 본문을 생략한 범위 제한 내용과 모델 귀속을 보존할 수 있지만 qualification, 정책, 감사 또는 권한 근거가 되지 않습니다. 명시적으로 선택한 semantic model trace는 SYSTEM digest, 프로필, 순서가 지정된 레이어 및 예산을 포함하는 범위 제한 prompt replay manifest만 변환하며 raw 프롬프트 텍스트와 권한은 이 서비스 경계를 통과하지 않습니다. 합성 skill-reference 레이어 ID에는 범위가 제한된 소문자 ASCII 상대 참조 경로 문자를 사용할 수 있지만, artifact와 profile ID에는 더 엄격한 component-id 구문을 유지합니다.
  일반 `operations-review` 턴은 변경할 수 없는 함수 권한 snapshot을 노출하는 기존 의미 런타임을 사용합니다. 스키마로 검증된 판단은 활성 매니페스트와 일치하는 일반 타입 프레임만 복구하고, Golden 인증은 예상 최종 처리 결과에 바인딩되며, Operator 묶음은 Core 계획 전에 로케일을 보존합니다.
  Azure 평가자 어댑터는 모델 계열과 호환되는 완료 필드를 선택하고 연결, HTTP 상태 및 잘못된 응답 실패를 범위가 제한된 콘텐츠 없는 사유 코드로 축약합니다. Core는 프로바이더 응답 내용을 검사하거나 프로바이더 권한을 부여하지 않고 이 코드를 검증하여 의미 평가 축약과 평가 보류 결합까지 보존합니다. Operator는 완료된 평가에만 `answered`를 내보내고 그 밖의 모든 assurance 상태에는 생성된 답변과 범위가 제한된 사유를 보존한 채 `held`를 내보냅니다. 과거 `context_locale_scorecard.py`는 호환 전용으로 다시 내보냅니다.
  표본을 구문 분석하며 추적 약속값을 완전한 추적 주장으로 변환하지 않습니다. 인접한
  `quality_trace.py` 축약기는 레코드 약속값만 받고 순서가 정확한 세션부터 감사까지의 연결에서
  완전성을 증명하며 권한을 부여하지 않습니다. `quality_timing.py`는 설치된 계약, 출처 리비전,
  추적 수와 집합 및 산출물 다이제스트 쌍을 결합한 뒤 timing 필드를 파생합니다. 이전 입력에는
  상한을 유지하며 런타임 소유자가 타임스탬프와 생산자 권한을 계속 소유합니다.
- **authorization은 instance에 binding됩니다**: Context provider는
  `ExecutionAuthorizationRequest.target_resource_ref`의 exact Resource ID를 반환해야 합니다.
  불일치는 policy, identity 또는 effective-access 평가 전에 보류되며 권한 없는 audit context에
  기록됩니다.
- Historical topology는 선택된 모든 PostgreSQL revision이 동일한 exact ontology release
  binding을 가질 때에만 replay-safe입니다. 누락되거나 혼합된 release와 dangling active link는
  absence를 입증하지 않고 completeness를 낮춥니다.
- Inventory projection contract는 다른 Resource topology link와 함께 검토된 `runtime_calls` link를
  등록합니다. 검증된 edge는 선언된 방향을 현재 및 과거 조회에서 유지합니다. 인증된 생성기만 정확한 다이제스트, 독립 원본 컨텍스트, 유한한 기한을 확인한 뒤 신뢰할 수 없는 묶음을 변환하며 증적은 엔드포인트 ID와 활성 세대 유형을 결속합니다. Operator는 브로커 수락 뒤에만 호출자 시점을 기록합니다. 독립 서비스 루트는 서로 다른 두 정식 Container App ARM ID를 요구합니다. PostgreSQL 역할 근거는 Resource 토폴로지 밖에 유지하고 실행 중 권한을 거부하며 역할 이름 대신 불투명한 인증 참조와 범위가 지정된 원본 컨텍스트에서 principal handle을 파생합니다.
- **정책과 규칙은 코드 경로가 아닌 데이터**: T0가 런타임에 `rule-catalog/` 엔트리와 `policies/`
  를 로드하므로 규칙/정책 추가에 엔진 변경이 필요 없습니다. 규칙은 의도와 교정을
  기술하고, 정책은 검증기가 재검사하는 실행 가능한 OPA/Rego입니다. 소스가 이 YAML로 수집·
  정규화되는 방법은
  [rule-catalog-collection-ko.md](../rules-and-detection/rule-catalog-collection-ko.md) 에 있습니다.
  시작 시 카탈로그 변환기는 정확한 목표, Rule, 정책 서명 및 근거 참조를 검증한 뒤 읽기 전용
  바인딩 관계를 노출합니다. T0 평가를 바꾸거나 후보를 승격하지 않으며, 그래프에 승인 또는
  실행 권한을 주지 않습니다.
- **거버넌스 변경은 범위와 감사 가능성을 유지**: 범위가 지정된 재정의와 기한이 있는 예외는
  검증된 카탈로그 데이터로 로드합니다. Core는 정확히 포함된 규칙과 리소스 범위만 해석하고,
  요청자와 승인자 신원을 분리하며, 매개 변수 완화와 만료 근거를 기록합니다. 재정의를 실행
  승인으로 취급하지 않습니다.
- **전달은 교체 가능**: `gitops-pr` 와 `chatops` 는 하나의 인터페이스 뒤의 어댑터라,
  실행기는 추상 액션을 발행하고 어댑터가 그것을 렌더링합니다(remediation-pr, Adaptive 카드).
  실행기가 유일한 privileged 신원을 보유하며 어댑터는 이를 공유하지 않습니다.
- **콘솔에는 privileged 신원이 없음**: 상태, 감사, shadow 결과, HIL 큐를 시각화합니다. 접근 권한은
  검증된 App 역할에서 나오며 선택적인 access 변환 결과와 무관합니다.
  Command 표면은 인증된 기록이나 타입이 지정된 제안을 제출할 수 있지만, 이 표면도 dev 서술기도
  실행기를 호출할 수 없습니다. risk, 승인, 감사, 실행은 서버 측에 남습니다
  ([security-and-identity-ko.md](security-and-identity-ko.md)).
  전송 계층이 활성화되면 하나의 semantic-aware 어댑터가 변환 결과, 제안, 스트림 포트를 연결합니다.
  이 어댑터의 발신함은 데이터베이스 `NOW()` 기한을 사용하고, 트랜잭션 단위 결과 재사용은 요청,
  principal, terminal-result 다이제스트를 검증합니다.
  여기에 더해 버전이 지정된 `background-task-projection` topic은 Core 소유 detached-task
  snapshot 및 progress의 트랜잭션형 outbox를 배출해 Operator 소유 변환 결과 테이블로
  전달합니다. Operator는 이 테이블만 읽고, 결정론적인 변환 결과 신원으로 중복과 오래된
  reorder를 제거하며, Core `background_task_*` 테이블을 직접 읽지 않습니다.
  검증된 의미 조회 노드 전이는 Core에서 Operator로 향하는 별도의 범위가 제한된 best-effort topic을 사용합니다.
  같은 topic은 고정된 계획의 첫 노드 전이보다 먼저 계획 시점의 `semantic-work-progress` 고정 형태를
  한 번 전달합니다. 이 고정 형태는 표현 밀도만 정합니다.
  `FDAI_SEMANTIC_MODEL_CALL_PROGRESS=1`이면 같은 topic이 계획 단계 모델 호출마다 내용 없는
  `semantic-model-call-progress` 보고도 전달하고, Operator는 이를 실시간 전용 활동으로 스트리밍하며,
  라이브 HTTP 어댑터는 복구가 아닌 검증된 단계 호출과 전 영역 이중 언어 온톨로지 개념 시드(구어체 및
  복합구 동의어 포함)를 상한이 있는 LRU 캐시에 저장합니다.
  영속 최종 결과와 근거 증적은 계속 권위가 있으며, 소비자는 내용이 없는 성능 저하 상태, 재설정 가능한
  대기, 원자적 Live cursor 순서, 재시도 가능한 발신함 종료를 유지합니다. 전송 또는 선택적 관찰 실패는
  권한을 부여하거나 부분 답변, 첨부 파일, 인시던트 작업을 승격할 수 없습니다.
  저장소 Best Practice 정의는 조립 루트에서 한 번 로드하고 GET 전용 목록 및 상세
  경로로 노출합니다. 이 정의는 카탈로그 참조 데이터로 유지되며 런타임 근거 프로바이더를
  명시적으로 연결하기 전까지 변환 결과는 `Unknown` 및 `not-connected`를 보고합니다.
  탐색 셸은 아이콘 전용 활동 Bar와 다섯 개의 안정적인 영역인 `전체 현황`, `운영`,
  `에이전트`, `거버넌스`, `감사·증적`을 사용합니다. 인접한 Explorer는 선택한 영역에 등록된
  패널을 렌더링합니다. 영역을 선택하면 Explorer를 열고 운영자의 로컬 패널 순서 및 표시
  설정에 따라 첫 번째 visible 패널로 이동합니다. 영어가 기본 표시 언어이며, 한국어 카탈로그는 그룹 id, 패널 id,
  경로를 바꾸지 않고 한국어 레이블을 제공합니다. 운영자는 브라우저 로컬의 계정별 설정에서
  패널 순서를 바꾸거나 숨길 수 있습니다. 아이콘 전용 셸 컨트롤은 키보드 focus에서 즉시
  열리고 포인터 hover에서는 잠시 지연되는 공통 툴팁으로 현지화된 레이블을 표시합니다.
  이 툴팁은 문서 본문 portal에 렌더링되고 뷰포트 안에 머물도록 방향이나 위치를
  조정하며 reduced-motion 설정을 따르므로 브라우저 기본 `title` 표시에 의존하지 않습니다.
  숨김은 탐색 표시에만 적용되므로 직접 경로와 검색은
  계속 사용할 수 있고, 현재 활성 패널은 숨길 수 없습니다. 세부 경로는 공통 페이지 제목 안에
  간결한 영역 / 패널 계층을 렌더링하여 Explorer를 접어도 맥락을 유지합니다. 대시보드는
  `전체 현황 / Dashboard`를 렌더링합니다. 패널 제목이 영역 레이블을 반복하는 영역 루트와 독립
  유틸리티는 단일 제목을 유지합니다. 대화 품질 보증 맥락 및 로케일 측정은
  `core/conversation_assurance/quality_context_locale_observations.py`에 남아 있는 Core 소유
  기능입니다. persistence, preference, session, screen 표면은 범위가 제한된 근거 또는
  projection만 내보낼 수 있습니다. 기여는 공용 턴 묶음의 사례 및 로케일과 일치해야 하며,
  principal 간 집계를 하거나 브라우저 텍스트를 권위 있는 근거로 대체하거나 qualification
  상태를 직접 부여할 수 없습니다. hidden-scope leak와 근거 없는 screen claim은 명시적인
  critical-safety 입력으로 남습니다. 에이전트 영역은 명단,
  Organization, 활동, 인계 패널 전체에 표시되는 작업 공간 탭 행도 유지합니다. 명단은
  기본 에이전트 보기이며 Operator API가 반환하지 않은 지표를 만들지 않고 현재 스트림 상태, 현재 작업,
  인시던트 연결, 보고선, 증적 링크를 투영합니다. 필터와 검색은 브라우저 로컬 표시 제어이며,
  또한 런타임 연결을 별도로 표시합니다. 11개의 타입이 지정된 EventBus 구독자와 Huginn의 raw-ingress
  구독자는 대기 상태를 유지하고, Njord와 Freyr는 외부 어댑터를 기다리며 Loki는 scheduled
  트리거를 기다립니다. Huginn은 실시간 리소스 발견 유입을 소유합니다. Azure 생성,
  갱신, 삭제 신호는 정본 이벤트 토픽으로 들어오고, 주입된 전달 projector가 Azure
  I/O를 에이전트 내부에 넣지 않은 채 enrichment와 ordered 인벤토리 delta 적용을 담당합니다. 전용
  범용 인벤토리 delta forwarder는 각 `InventoryBatch.links` patch를 보존합니다. `contains`는
  대상 리소스에, 다른 관계 타입은 출처 리소스에 할당합니다. 같은 배치에 관계 소유자 리소스가
  없으면 커서 진행을 차단하여 그래프 데이터를 조용히 버리지 않고 페이지를 재시도합니다. Event
  멱등성 신원은 범위, 리소스, 관계 페이로드의 범위가 제한된 SHA-256 다이제스트입니다. 따라서 긴
  리소스 id 때문에 구분용 다이제스트가 잘리거나 이벤트 계약 길이를 초과하지 않습니다. Delta 리소스에는
  표준 시간대가 포함된 RFC 3339 `last_seen`이 필요합니다. 정렬 시간이 없거나 잘못되면 프로세스 wall
  시계로 대체하지 않고 발행과 커서 진행을 차단합니다. 하나의 배치에는 각 `resource_id`가 한
  번만 포함될 수 있으며 중복이 있으면 이벤트를 발행하기 전에 배치 전체를 차단합니다.
  리소스 및 관계 속성은 finite 숫자 값으로 정본 JSON 직렬화가 가능해야 합니다. 지원되지
  않는 객체와 `NaN`은 신원 계산, 발행 또는 PostgreSQL 연결 전에 거부됩니다. Realtime
  projector와 변경할 수 없는 스냅샷 staging은 사전 검증된 정본 JSON 문서만 저장하며 스냅샷
  커버리지 메타데이터도 begin 또는 승격 전에 같은 규칙을 적용합니다. Azure 관계의 속성 경로,
  허용된 프로바이더 타입, 의미 방향, 출처 스키마 다이제스트 및 근거 정책은 검토된
  `provider-relationship-mappings` 카탈로그에서 가져옵니다. 완전한 세대 verifier는 같은 세대에서
  두 엔드포인트를 모두 관찰하고, 프로바이더와 verifier 신원이 서로 다르며, 변경할 수 없는 검증
  receipt가 edge와 mapping 개정 번호를 고정한 경우에만 후보를 활성화합니다. 엔드포인트 누락,
  모호한 방향, stale 스키마 mapping, 중복 또는 conflicting 관찰, 부분 세대는 stable dropped reason을
  남기고 active graph edge를 만들지 않습니다. 검증된 링크는 변경할 수 없는 state-fact 및 링크 관찰
  메타데이터를 운반합니다. stale 또는 conflicting 근거는 operational-context 자율성을 낮출 수만
  있습니다.
  Versioned provider-schema 후보 materialization은 delivery 책임으로 유지합니다.
  `provider_schema_relationship_generation.py`은 정확한 provider-schema 및 REST evidence digest,
  mapping revision, projection manifest, direction, cardinality 및 link metadata를 결속합니다.
  변경된 provider type/version 신원은 영향받은 후보만 무효화합니다. Append-only ledger는
  rollback과 replay를 지원하며 promotion은 별도 검토된 proposal-only catalog 작업으로
  유지되고 graph 또는 migration 권한은 없습니다. Exact-release direction 비교는 strict
  release 검사를 요청했는지 기록하므로 replay는 어느 generation에 one-sided metadata가
  있는지에 따라 mode를 추론할 수 없습니다. Reviewed mapping model은 후보 metadata 검증에
  사용하는 canonical cardinality를 제공하며, cardinality가 생략된 경우에는 reviewed
  LinkType default에서만 파생합니다. Runtime constructor는 rebuild, graph, execution 또는
  migration authority literal을 true로 설정하려는 시도를 거부합니다.
  범위가 제한된 배치의 모든 이벤트는 첫 발행 전에 생성 및 검증되므로 뒤쪽의 잘못된 리소스 때문에 앞쪽
  이벤트가 검증 단계에서 부분 발행되지 않습니다.
  `has_more`로 표시된 모든 delta 페이지는 기록을 방출하기 전에 새로운 이어가기 커서를 제공해야
  합니다. 커서가 없거나 변경되지 않으면 최종 fence 없이 pull이 실패합니다. 정상적으로 진행하는
  스트림이 설정된 페이지 상한에 도달하면 최신 커서를 반환하여 다음 pull이 그 위치에서 재개됩니다.
  최종 `final=True` 배치에는 리소스와 관계가 포함될 수 있으며 forwarder는 커서를 커밋하기
  전에 해당 페이로드를 발행합니다. 최종 fence 뒤에 배치가 나오면 스트림을 실패시키고 이전 영속
  커서를 유지합니다. 최종 배치가 커서를 생략하면 forwarder는 pull 시작 시점의 커서로
  되돌리지 않고 마지막 non-null 페이지 커서를 커밋합니다.
  Azure Activity Log 어댑터는 대응된 각 ARM 리소스 id에서 resource-group `contains` 관계를
  생성하고 같은 delta 페이지에 포함합니다. 실제 운영 리소스 읽기가 필요한 의존성은 ARG 또는 ARM
  hydration 어댑터가 제공할 때까지 불완전한 상태로 유지됩니다. 리소스 삭제의 권한은 Event
  Grid에 유지됩니다. Upsert 전용 Activity Log 어댑터는 리소스를 되살리지 않도록 삭제 연산을
  건너뛰지만, filtered 기록이 스트림을 멈추지 않도록 모든 유효 이벤트 시각으로 페이지 커서를
  진행합니다. 한 리소스의 기록이 여러 개이면 이벤트 시간과 정본 리소스 문서 순서로
  결정론적으로 선택하며 각 페이지는 `resource_id` 순서로 리소스를 방출합니다. 재개 커서와 페이지의
  모든 객체 이벤트에는 tracked 리소스로 대응되지 않는 이벤트까지 timezone-aware RFC 3339 시각이
  필요합니다. 잘못된 이벤트 시각은 폐기하거나
  UTC로 간주하지 않고 페이지를 실패시켜 정렬 권한을 보존합니다. Activity Log non-2xx 오류는
  HTTP 상태만 보고하며 응답 본문은 exception 또는 로그 텍스트에 포함하지 않습니다.
  In-flight 커서에는 유효한 running 시각과 비어 있지 않은 next 링크가 모두 필요합니다. 초기
  lower 한계는 비어 있는 intermediate 페이지에서도 유지되므로 페이지 나누기가 최종 재개 커서를
  지우거나 뒤로 이동시킬 수 없습니다. 단일 구독 Activity Log 어댑터는 정본 hyphenated
  구독 UUID만 허용하여 범위 텍스트가 요청 경로 또는 조회를 변경하지 못하게 합니다. Bearer
  토큰 엔드포인트는 userinfo, 경로, 조회, 조각이 없는 HTTPS 출처 URL이어야 합니다.
  각 Activity Log 응답은 `max_events_per_page`(기본값 1000)로 제한되며 상한을 초과한 페이지는 대응
  또는 커서 진행 전에 실패합니다. 모든 `value` 항목은 객체여야 하며 malformed 항목은 정렬
  위치를 안전하게 확인할 수 없으므로 페이지를 실패시킵니다.
  PostgreSQL projector는 각 리소스와 관계 변경을 하나의 트랜잭션으로 적용합니다. 쓰기 담당은
  스냅샷 승격 shared 게이트, 그래프 조정 게이트, 변경 리소스 및 모든 관계 엔드포인트의
  정렬된 잠금 순서로 획득합니다. Resource 잠금은 음수 키 범위의 seeded 63-bit 참고용 키를
  사용하므로 양수 global 승격 및 조정 게이트와 키 범위가 분리됩니다. 일반 patch는 그래프 게이트를 공유하므로 관련 없는 리소스는 동시에
  처리할 수 있습니다. 리소스 삭제와 `links_complete: true` 관계 교체는 그래프 게이트를 독점하고,
  유효 관계 집합을 읽은 뒤 누락된 관계를 커밋 전에 tombstone으로 기록합니다.
  모든 관계 upsert는 effective 리소스 그래프에서 양쪽 엔드포인트를 확인하고 선언된 엔드포인트
  타입이 해당 리소스와 일치해야 합니다. 엔드포인트가 없거나 모순되면 리소스와 관계 변경을 함께
  롤백합니다. 각 인벤토리 변경에는 `(from_id, link_type, to_id)` 키별 항목이 최대 하나만
  포함되며 중복 키는 데이터베이스 I/O 전에 거부됩니다.
  모든 들어오는 관계 patch는 변경된 리소스가 소유해야 합니다. `contains`는 대상이
  소유하고 다른 관계 타입은 출처가 소유합니다. 소유하지 않은 patch는 관련 없는 그래프 간선을
  변경할 수 없습니다. 변경별 `max_links` 상한은 항상 양수이며 0은 관계를 가진 모든 삭제를
  조정할 수 없게 하므로 시작에서 거부됩니다. 데이터베이스에서 파생된 tombstone은 별도
  `max_reconciled_links` 상한(기본값 4096)을 사용하며 이 값은 `max_links` 이상이어야 합니다. 따라서
  신뢰할 수 없는 페이로드 한도를 넓히지 않고도 관계가 많은 리소스를 원자적으로 삭제할 수 있습니다.
  기존 effective `resource_id`의 리소스 타입도 realtime 갱신 전체에서 유지됩니다. 모순된 타입은
  리소스 행 또는 관계가 변경되기 전에 거부됩니다.
  realtime 리소스 오버레이가 하나라도 pending 상태이면 base 스냅샷이 최신성 예산 안에 있어도 그래프 최신성은 `unknown`이고 읽기 변환 결과는 degraded 상태입니다. 완전한 조정 승격이 포함된 오버레이를 정리하면 스냅샷 기반 최신성이 복원됩니다. 읽기 전용 상태 전이 조회는 사용 가능한 Resource 범위의 검증된 양성 행을 유지할 수 있지만, 결과를 불완전하게 유지하며 누락 범위로 부재를 증명할 수 없습니다.
  각 projector 결과에는 `applied`, `not_applicable`, `snapshot_covered`, `ordering_rejected` 타입이 지정된
  결과가 포함됩니다. 스냅샷 및 정렬 suppression은 이벤트 id와 범위가 제한된 사유를 포함한
  `inventory_delta_ignored`도 방출하여 안전한 no-op와 적용된 갱신을 구분할 수 있게 합니다. 기존
  two-field 결과 생성은 생략된 결과를 `applied`로 기본 설정하여 호환성을 유지합니다.
  `inventory.resource_changed`만 변환 결과에 도달하고 다른 typed 이벤트는 `not_applicable`이며 기존 호출자는 `event_type`을 생략할 수 있습니다.
  원장 레코드는 nullable 프로바이더 이벤트 시각과 필수 FDAI 수집 시각을 다른 시각과 분리하며 기존 행은 신원을 바꾸지 않고 기록 시각을 사용합니다.
  지원되지 않는 Event Grid 타입은 `unclassified-resource`를 사용하며 신원이 완전한 `full_provider_scope` 범위만 rolling snapshot에서 허용합니다.
  `links_complete`가 없거나 false이면 관찰하지 못한 관계를 제거하지 않습니다. 스냅샷 승격은
  exclusive 승격 게이트를 유지하므로 어떤 delta 트랜잭션과도 동시에 실행되지 않습니다. 전용
  inventory sync 경로는 Azure Resource Graph와 ARM 대체 경로의 완전한 reconciliation
  snapshot을 원자적으로 promote합니다. 승격된 각 Resource는 계속 정확한 결정론적 Rule 평가에
  들어갑니다. 완전한 기준선 관측에 일치하는 Rule이 없으면 Core는 T0 발견 사항 없음을 기록하고
  T1 유사도 또는 T2 RCA를 호출하지 않습니다. Heimdall은 최신성, lag, 범위를 관찰하며 복구를 시작하지
  않습니다. 현재 고정 정기 간격은 이전 구성입니다. 목표는
  [지속형 운영 인스턴스 그래프](continuous-operational-instance-graph-ko.md)의 원본 예산, 공급자
  rate limit, 범위가 제한된 backoff, 최대 노후 목표에 따라 이벤트 ingress, 재개 가능한 delta,
  부하 인식 reconciliation을 지속적으로 결합합니다. 로컬 실행 장치는
  Azure 발견을 실행하지 않습니다.
  OI-12 집계 인증은 순수 Core 증적으로 유지합니다. 정확히 7개 축을 요구하고, 측정하지 않은
  축은 범위가 제한된 사유와 함께 사용할 수 없는 상태로 유지하며, 관찰, 변경 및 실행 권한을
  false로 고정합니다. `complete` 필드는 측정 범위만 의미합니다. 수집은 계속 provider adapter가
  소유하며 배포 인증은 별도 근거로 남습니다.
  Organization은 디렉터리와 Org chart 보기를 제공하며, `?view=org`는 실시간 보고 계층의 직접
  링크를 유지하고 각 노드는 해당 에이전트의 런타임 상세 포커스를 엽니다.
  활동 링크는 선택한 에이전트를 경로 조회에 유지합니다. 활동은 영구 감사 타임라인보다
  먼저 해당 에이전트의 현재 스트림 상태와 최근 실제 운영 인시던트를 표시하므로 감사 귀속이
  지연되거나 없어도 활성 에이전트가 빈 화면으로 보이지 않습니다. 로컬 dev 모드는 Settings
  바로 위에 `Labs` 영역도 표시하며, 운영 탐색에서는 이 개발 전용 영역을 생략합니다.

코드 보안 점검 결과의 결정론적 코어는 `core/security/code_findings/`, 카탈로그는
`rule-catalog/code-security/`, 어댑터는 `delivery/code_security_*.py`와
`delivery/persistence/state_store_code_security_*.py`에 둡니다. 개수가 제한된 Console 이슈 요약은
검토 신호 옆의 `issue_summary.py`가 만듭니다. `verifier.py`의 Python 취약점 검증기는 부수 효과가 없는
순수 모듈 `verifier_constants.py`로 고정된 조건을 계산하고, `verifier_lists.py`로 지역 리스트의 원소를
추적합니다. `verifier_evaluation.py`의 Core 요건 판정은 반올림한 증적 값이 아니라 참 양성과 거짓 양성의 정확한 개수를 사용합니다. `java_constant_guard.py`는 SQL과 경로 verifier sink의 Java 소스 수준 상수 증명, 범위가 제한된 정확한 지역 JDK map 키, 지배적인 대입을 처리합니다. `java_external_constants.py`는 저장소 코드를 실행하지 않고 source root 안의 고유하고 크기가 제한된 일반 파일에서만 정확한 정규화 이름의 `static final String` initializer를 읽습니다. 심각도 루브릭은
`rule-catalog/code-security/severity-rubric.yaml`의 카탈로그 데이터이며, 그 버전이 모든 커버리지
증적에 기록되므로 루브릭이 바뀌면 이전 재스캔과 동등하지 않게 됩니다. 또한
`wire_adaptive_conversation.py`는 18개 검증된 저장소 시드(`SEEDS` + `SECURITY_SEEDS`) 기반의
`lookup_repository_behavior_context`를 `execution_authority=false`로
`AdaptiveConversationService`에 연결합니다. Operator 읽기 측은
`code_security_review_projection.py`와 `code_security_issue_projection.py`이고, Console 경로는 요청,
등록, 이슈 상세 모듈을 갖춘 `routes/code-security.tsx`입니다. 핵심 control-plane 패키지는
`fdai.delivery.code_security_cli:main`에서 지원되는 `fdai-code-security` 실행 파일을 제공하며,
컨테이너와 로컬 패키지 호출이 같은 진입점을 사용합니다. Core 소유 마이그레이션
`core_code_security_role_20261009`는 공유 테이블 접근 권한 없이
`PostgresCodeSecurityStateStore`와 요청 큐에 범위가 제한된 데이터베이스 함수를 제공합니다.
스캔 실행 이미지는 코어 이미지 옆의 `docker/code-security-scanner.Dockerfile`입니다.
`code_security_worker_service.py`는 같은 CLI 진입점으로 범위가 제한된 요청 배치와 리비전 확인
배치를 감독합니다. 로컬 조립은 관리되는 Console supervisor와 고정 이름 컨테이너 수명 주기 래퍼로
이를 시작합니다. 이 래퍼는 supervisor가 종료될 때 정확한 작업자를 중지합니다. 서비스 종료
기한은 컨테이너 중지 기한보다 길어서 강제 프로세스 정리가 이 소유권 경계를 중단하지 않습니다.
최상위 stack 중지는 supervisor lock 실패를 보고하기 전에 두 내부 기한보다 더 오래 기다립니다.
Container Apps는
독립 코드 보안 작업자 서비스를 소유하며, AKS 워크로드는 컨트롤러와 스캐너 네임스페이스를 분리한
기존 Kata 스캐너 작업 경계를 사용합니다. 이 워크로드는 제한된 데이터베이스 역할을 유지하고 새
에이전트나 실행 권한을 만들지 않습니다. 큐레이션 평가 자료의
코드 사례와 의존성 사례를 포함한 레이블 평가 자료는 `rule-catalog/code-security/evaluation/`에 있으며,
순수 함수로 이루어진 `evaluation.py` 평가 도구가 측정합니다.
[코드 보안 점검 결과](../operations/code-security-findings-ko.md)를 참조하세요.

FDAI 자체 분석 엔진도 같은 경계 안에 유지합니다. `analysis_contracts.py`는 엄격한 그래프, 규칙,
경로 근거를 소유하고, `python_graph.py`와 `python_analysis.py`는 범위가 제한된 읽기 전용 Python
근거를 만듭니다. `analysis_build_context.py`는 소스 바이트를 구성으로 취급하지 않고 언어 루트와
빌드 구성을 결속합니다. `analysis_incremental.py`는 엄격한 스냅샷 재사용과 보수적인 무효화를
소유하며, 스캔 작업은 저장소와 규칙별 캐시를 소유합니다. `analysis_graph_flow.py`는 언어 중립
문맥 경로 탐색을 소유합니다.
`typescript_analysis.py`는 `tools/code-security-typescript-frontend/`의 루트 제한 Compiler API
프로세스를 검증하고, `java_analysis.py`는 실험적 tree-sitter Java SQL 시나리오를 소유합니다.
`analysis_sarif.py`는 모든 결과를 정본 수집 경로로 돌려보냅니다.
분석 규칙, 구성 요소 약관, 고정 코퍼스는 `rule-catalog/code-security/`에 유지합니다. 전달 계층은
이 레인을 조립하고 prepared 및 Kata 스캔에서 결정론적으로 재현할 뿐이며, 스캐너 이미지는
컴파일러와 프런트엔드를 고정합니다. 새 서비스, pantheon 에이전트, 저장소 쓰기, 승인 또는 실행
권한을 추가하지 않습니다.
[코드 보안 분석 엔진](../operations/code-security-analysis-engine-ko.md)을 참조하세요.
두 프런트엔드는 소스 읽기를 정확한 루트에 연결하고 근거를 수락하기 전에 그래프 예산을
강제합니다. 프런트엔드 실패는 작업자 또는 권한 경계를 바꾸지 않고 커버리지를 낮춥니다.

## 리포지토리 스크립트 레이아웃

리포지토리 자동화는 책임에 따라 `scripts/` 아래에 그룹화합니다. 루트 파일로는 레이아웃 README, `verify.sh`, Python 패키지 마커만 유지합니다. 품질 게이트, 무결성 도구, 거버넌스 검사,
카탈로그 유틸리티, 배포 도우미, 일반 자동화는 각각 전용 디렉터리를 사용합니다. `tests/integration/scripts/`의 교차 배포 workflow 테스트는 이러한 도우미를 전송 계약으로 검증하며 온톨로지나 런타임 소유권을 옮기지 않습니다. 준비 상태를 기다리는 로컬 서비스 launcher는 runner를 시작하기 전에 신호 전달을 설정하고 준비 상태 probe와 runner를 모두 회수하므로 supervisor 종료 뒤에 분리된 서비스 group이 남지 않습니다.
배치 규칙은 [scripts/README.md](../../../scripts/README.md)를 참조하세요. 배포되는 각 서비스는
`infra/services/` 아래에 자체 Terraform 루트를 가지며, CI는 이 루트를 고정된 Terraform으로 오프라인
초기화하고 검증합니다. `infra/` 전체에서 같은 apply가 만드는 관리 ID에 대한 역할 할당은
`principal_type = "ServicePrincipal"`을 선언하며, `tests/integration/infra/test_role_assignment_principal_type.py`가 이를 강제합니다.

`infra/scenario-lab/`은 선택형 배포 검증 루트이며 여섯 번째 런타임 서비스가 아닙니다. 실행기
스크립트는 `scripts/deployment/scenario-lab/` 아래에 있고, 루트 `scenario-lab` Python extra에는
범위가 제한된 검증 실행에 필요한 드라이버 의존성만 포함됩니다.
독립 서비스 계획 가드는 facade에 전환 조정을 유지하고 계획 형태, 컨테이너, 신원 및 런타임 비교는 구조 디코더에 위임하며 URL, 모델 엔드포인트 및 데이터베이스 호스트 검증은 바인딩 정책 모듈에 위임합니다. 정책 평가 전에 계획 바이트, 리소스 항목, 표류 항목 및 재귀 차이 깊이에 상한을 적용합니다. 이 분리는 서비스 범위, 전환 허용 목록, 롤백 경계, 이미지 요건 또는 실행 권한을 바꾸지 않습니다.

## 구조 CI 게이트

> **상태:** 아래 네 스크립트는 2026-12-08 Rust 전환 때 제거되어 지금은 실행되지 않습니다. 현재는
> [`fdai-xtask`](../../../tools_rs/fdai-xtask/src/lib.rs)가 `crates/core/`에 I/O 의존성이 들어오지
> 못하게 막고 Rust 소스 파일을 2,000줄로 제한합니다. 에이전트 가져오기 규칙과 하위 시스템 fan-out
> 규칙을 대신하는 검사는 없습니다. 이 절의 나머지는 이전 설계를 설명합니다.

위 경계 규칙을 CI에서 강제하는 네 개의 스크립트가 있으며, 리팩터가 랜딩된 뒤에 드리프트가
슬금슬금 돌아오는 것을 막습니다. 전부 `scripts/quality/architecture/` 아래에 있고 CI 파이프라인과 로컬 pre-push
훅에서 모두 실행됩니다. 상응 문서는
[coding-conventions.instructions.md](../../../.github/instructions/coding-conventions.instructions.md)
에 있습니다.

| 게이트 | 규칙 | 제거 전 모드 |
|--------|------|-----------|
| [check-core-imports.sh](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/scripts/quality/architecture/check-core-imports.sh) | `core/` 는 클라우드 SDK, HTTP 클라이언트, `fdai.delivery.*` 를 가져오기 금지 | 강제 적용 |
| [check-agents-imports.sh](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/scripts/quality/architecture/check-agents-imports.sh) | `agents/` 도 같은 집합 금지 | 강제 적용 |
| [check-file-loc.sh](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/scripts/quality/architecture/check-file-loc.sh) | 400 LOC 초과 시 warn, 강제 적용 모드에서 800 초과 시 fail | warn-only |
| [check-subsystem-fanout.sh](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/scripts/quality/architecture/check-subsystem-fanout.sh) | 한 파일이 `core.*` 형제 subsystem 을 8개 이상 가져오기 하면 warn, 15개 이상이면 강제 적용 모드에서 fail | warn-only |

### 새 게이트 추가

1. 기존 스크립트 패턴을 따라 `scripts/quality/architecture/check-<name>.sh` 를 작성합니다 (환경변수로 warn/fail
   임계값, 앞선 `#` 정당성 코멘트를 요구하는 허용 목록, stale 엔트리 거부,
   GitHub Actions 어노테이션, `CHECK_QUIET=1` 요약 모드).
2. 현재 트리를 깨지 않도록 **warn-only** 로 배포합니다.
3. `.github/workflows/ci.yml` 에 잡을 추가하고 `.githooks/pre-push` 에 호출을 추가합니다.
4. `services_rs/core-control-plane/tests/test_check_structural_gates.py` 에 warn / 강제 적용 / 임계값 재정의 /
   허용 목록 / stale 항목 / 경계 조건 을 커버하는 회귀 테스트를 추가합니다.
5. `services_rs/core-control-plane/tests/test_structural_gates_drift.py` 에 CI 잡과 pre-push 배선 이 드리프트로 사라지지
   않도록 가드를 추가합니다.

### 게이트 warn -> 강제 적용 승격

1. 현재 warn 베이스라인을 정리하는 리팩터를 랜딩합니다 (트래커 #14).
2. CI 잡에서 게이트의 모드 환경변수를 뒤집습니다 (`FILE_LOC_MODE=enforce` 등).
3. 정당한 예외가 있으면 게이트 허용 목록 파일에 H3 규칙 (앞선 `#` 코멘트) 을 지켜 넣습니다.
4. 트리를 통과시키기 위해 임계값을 약화하지 **않습니다**. 파일을 쪼개거나 허용 목록에
   기록하세요. 붉은 파이프라인을 풀려고 임계값을 낮추는 것은 거버넌스 회귀입니다.

## 의존성 주입을 통한 커스터마이제이션

`StateStoreAuditChainWindowReader`는 Saga의 작은 체크포인트를 위한 선택적 StateStore
기능입니다. PostgreSQL은 인덱스를 사용하는 제한된 조회로 확정된 헤드 해시에서
원장 항목을 최대 512개까지 거슬러 읽습니다. 순번이 같은 별도 체인을 선택하지 않습니다.
이 기능이 없는 백엔드는 기존 버전 2 저널을 쓰며 버전 3의 작은 헤드는 읽을 수 없습니다.
감사 기록, 권한, 추가/CAS 확정 경계는 제거하지 않습니다.
PostgreSQL은 자동 생성된 원장 헤더 열과 유효한 인덱스가 있을 때만 준비됐다고
알립니다. SDK에 선택적 메서드가 있어도 이전 스키마는 버전 2를 계속 씁니다.
복구는 이 헤더만 읽고 임의 크기의 원문을 메모리에 올리지 않으며, 최근 메타데이터의
512 KiB 예산을 유지합니다. 본문을 포함한 물리 체인 전체 검증은 별도로 유지합니다.

WARA 작업은 `delivery/wara_assessment_cli.py`에서 `WaraManualEvidenceSource`와
`WaraReportSink`를 받습니다. 배포 어댑터는 서명된 정확한 범위의 수동 증적이나 비공개 읽기 전용
보고서 출력을 제공하며 두 인터페이스 모두 승인 권한이나 실행 권한을 부여하지 않습니다.
`fdai_service_contracts.wara_guidance`는 별도로 원본과 결속된 실행되지 않는 공용 코퍼스와
형식화된 설명 도표를 제공합니다. Operator는 기존 WARA 상세 읽기에 일치하는 설명 하나를
연결하며 Core의 공용 가이드 보고서 생성기와 delivery 소유 Office 렌더러가 같은 데이터를
재사용합니다. 공통 패키지는 서비스 간 구현 참조, 업로드·문서 수집 경로, 온톨로지 관찰,
평가 작성기, 운영 권한을 추가하지 않습니다.
노드 설명은 [도식 문구 계약](../rules-and-detection/wara-illustrated-guidance-ko.md#콘텐츠-계약)을 따릅니다.
노드에는 원본 도식의 연결 관계를 설명하고, 구성 예시라는 공통 안내는 도식 설명에 둡니다.

`fdai_service_contracts.framework_guidance`는 WAF, MCSB, CAF의 별도 영한 표시용 안내 모음을
제공합니다. delivery는 데이터를 구체화하기 전에 평가와 정의 핀을 검증하며, Operator는 상세
읽기에서만 안내 하나와 실행되지 않는 정확한 Rule 조치 참조를 연결합니다. 공통
`control_enablement`와 `control_enablement_profile` 계약은 평가 설정을 표현할 뿐 Rule
활성화나 실행 권한을 표현하지 않습니다. 소유 계약은
[프레임워크 평가](../rules-and-detection/framework-assessment-ko.md#컨트롤-활성화와-구현-안내)에 있습니다.

Var의 선택적 `CloudApplicationAuthorizationSource`는 별도 문서 데이터베이스에서 정확한 사람 정책 및 요청 입력을 읽습니다.
API가 입력을 소유하고 Var가 권한을 확인하며 Saga가 감사하고 Muninn이 색인을 생성합니다. 워커는 같은 정책을 트랜잭션으로 보호합니다.
수집원이 없으면 명시적 경로를 차단하며 수동 기본값이나 Thor 권한을 바꾸지 않습니다.

Ingestion API는 서비스 소유 `SourceDownloadAuthorizer`를 `GovernedDocumentDownload`에
주입합니다. 구성된 목적별 보호 공급자만 제한된 유효 기간의 반출 증적을 제공합니다.
사용 가능 표시는 다운로드나 실행기 권한을 부여하지 않습니다.
[목적별 원본 다운로드](../interfaces/document-ingestion-ko.md#목적별-원본-다운로드)를 참조하세요.

Bragi가 소유하는 대화 구성은 정확한 선택 대상과 언어, 독립적인 종합 검증 및 정책을 고정한
상관 ID별 영속 모델 회계를 전달합니다. 참여가 누락되거나 근거 충돌이 해결되지 않으면 최종
결론 없이 부분 완료 또는 보류로 남습니다. 이 읽기 전용 연결은 MSCP 활성화, 실행 권한, 승인,
감사, 복구, ActionType 승격 또는 Cost Governance 패키지 권한을 바꾸지 않습니다. 정확한
주입 경계는 [의존성 주입 보조 문서](project-structure-dependency-injection-ko.md)를 참조하세요. 선택적 사용권 수락 입력도 기존 발급자·Trial 권한과 작업자 스레드 경계를 유지합니다.

`composition/pantheon_synthesis.py`는 정확한 기존 독립 Azure 대상, 검토된 프롬프트 팩,
USD 가격, 신원/클라이언트 및 계측이 있을 때 검증된 기본 표시 경로를 제공합니다.
사용자 주입을 보존하고 V-CLAIM/독립 검토를 영속적인 두 호출 예산에 결합합니다.
전제조건이 없으면 보류하며 실시간 사실을 인증하거나 작업 및 패키지 권한을 부여할 수 없습니다.

현재 원본의 읽기 허용 검사와 적용 승인을 거치는 타입 선택 구성을 포함한 전체 경계 카탈로그는 [프로젝트 구조 의존성 주입](project-structure-dependency-injection-ko.md)을 참조하세요.
Core 결과 핸들 저장소도 같은 규칙을 따릅니다. `ResultHandleStore`는 Core 조립에서 주입되며, 인메모리 로컬 구현과 PostgreSQL 구현은 암호화된 핸들 본문을 Core 소유로 유지하고 Operator에는 불투명 참조만 영속화하게 합니다. 해당 참조의 서수 후속 질문 바인딩은 기본적으로 꺼진 compiled-answer shadow 경로 안에 머물며 실행 권한을 추가하지 않습니다. Core 조립은 `conversation.result_handles.enabled`가 켜져 있고 데이터베이스와 키 자료가 있을 때만 저장소를 만들며, 그렇지 않으면 꺼 둡니다.
Core `ModelEvidenceView` 빌더도 읽기 전용 대화 경계입니다. 적응형 모델 근거 읽기는 원시 조회 표,
프로바이더 본문, 핸들 또는 보관된 스냅숏 셀이 아니라 허용 목록이 적용된 변환 결과만 받습니다.
검증된 답변 작성은 공유된 권한 없는 명제 계약과 기본값이 꺼진 작성자/검토자 포트를 사용하며, 승격된
바인딩이 켜기 전까지 현재 답변 경로를 바꾸지 않습니다.
Azure operational 근거 조립은 기존 스냅숏, 안전성 검토, 메트릭, 가지, effect-model 이음매와 함께 보존 current-reuse 출처 writer를 주입할 수 있습니다. 이 writer는 `current-case-reuse`에 대한 검증기 읽기 근거만 기록하며 승인, 실행 또는 promotion 권한을 부여하지 않습니다.

## 컨트롤 루프 배선

Var는 순수 승인 대기 데이터를 비공개 결정 레코드 도우미에 두고 기존 공개 타입 이름을
다시 내보냅니다. 필드/기본값과 승인 동작은 그대로이며 파생 저장소 지식은 승인이나 실행
권한을 얻지 않고 원본 약속값만 갱신합니다.
Muninn은 게시와 원본 소유 legacy 정리에 하나의 Core 소유 cohort 키 함수를 사용합니다.
삭제는 본문 없이 범위가 제한된 사례 차단 표식만 남기며 에이전트 소유권과 토픽은 변경하지
않습니다.

모든 종단 경로는 감사 항목을 기록하고 T2 출력은 품질 게이트를 통과한 뒤에만 안전성 검토에 도달합니다. 각 액션은
실제 시작 T0, T1 또는 T2 권한 tier를 유지하며 라우팅, 근거 재사용, 근거 확인, 승인, 롤백 및 재시작의 모호성은 실패 시 차단됩니다.
감지기가 만든 Incident는 작업 실행이 아니라 수명 주기 기록으로 유지됩니다. Heimdall은 안정적인
상관관계, 서로 다른 범위가 제한된 근거, 반복 이벤트 조건을 모두 충족한 뒤에만 Incident로
인계합니다. 시작 시 적용되는 기본 정책은 중간 이상의 심각도 에피소드를 수용하고 낮음 또는 정보
심각도 에피소드를 보류합니다. 이 최소값을 변경해도 후속 승인 또는 실행 권한은 부여되지 않습니다.
[에이전트 판테온 구현 계획](../agents/agent-pantheon-implementation-ko.md#영속-권한과-재생)이 세부 CAS, 점유 유효 기간, 멱등성, 게시 및 시작 복구 계약을 소유하며 프로바이더 중립 결과 조건식은 `_execution_outcomes.py`에 둡니다.
통제된 카오스 타이밍은 Core 근거 계약의 일부로 남습니다. 하네스는 주입 시각과 탐지기가 소유한 관측 시각을 기록하며, 리포트 피드 어댑터는 유지 시간을 대체하지 않고 알 수 없는 지연 시간을 그대로 보존합니다.
대기 중인 승인과 복구 증적은 현재 ActionRun 신원이 정확히 일치해야 합니다. 프로덕션은 shadow 및 enforce 모드에서 일치하는 Thor 상태를 영속화하며, 효과가 발생했을 수 있는 실행기 결과는 컨트롤 루프가 종료를 주장하기 전에 독립 조정을 거칩니다. 일치하는 규칙이 없는 완전한 인벤토리 기준선은 T0가 아니라 abstain 결과로 기록하므로, 티어 측정은 티어가 실제로 내린 결정만 셉니다. 잔여 이벤트에서 T2를 호출하지 않으면 컨트롤 루프가 티어 없이 verify 단계에 `t2_skip_reason`을 내보내므로 건너뜀을 관측할 수 있고 T2 결정으로 집계되지 않습니다. enforce 모드 액션은 디스패치나 승인 보류 전에 권한 없는 `measurement.growth_context.v1` 항목(이벤트 투영, 규칙, 파라미터, 인시던트)을 기록하고, 실행기가 롤백 상태를 보고하지 않았지만 효과가 독립 관측으로 검증되면 `rollback_succeeded=false`를 기록합니다. 두 기록이 있어야 `PostgresVerifiedPatternBuilder`가 자동 실행되고 독립 검증된 결과를 T1이 조회하는 것과 같은 투영으로 임베딩한 shadow T1 패턴으로 만들 수 있습니다. 같은 검증된 결과는 `core/measurement/pattern_evidence.py`로도 흘러, 패턴 승인을 제한하는 시간적 홀드아웃 봉투와 shadow 패턴의 임시 통계를 대체하는 측정 성공률 및 결과 수를 게시합니다. 패턴 성장 작업은 홀드아웃 근거, shadow 성장, 측정 통계 순으로 실행하며, 이후 실패는 별도 강등 경로 없이 재계산된 성공률을 T1 하한 아래로 낮춥니다. T1 재사용은 학습된 규칙의 리소스 유형이 trust router가 확정한 리소스 유형과 같을 때만 인정합니다. 그렇지 않으면 조회 투영만으로는 리소스 유형을 구분할 수 없으므로, `_t1_resource_guard.py`가 T1 감사와 Live 단계를 기록하기 전에 `t1_reuse_resource_type_mismatch` 사유의 abstain으로 낮춥니다.
배포 프리플라이트는 게시 결정을 `core/deploy_preflight/pre_publication_gate.py`에 둡니다. 교정 제안을 제출하기 전에 분석기가 누적된 오버라이드를 다시 검증하며, 차단 발견 사항, 오래된 증거, 범위 변경, 또는 에스컬레이션된 재조립이 있으면 일부가 아니라 패스 전체를 보류합니다. 제출은 ActionType을 담지 않는 컨트롤 플레인 신호로 인그레스를 통과하므로, Forseti가 자체 이벤트 타입 테이블에서 `remediate.apply-preflight-toggle`을 바인딩하고 기본 휴먼 리뷰 판정이 유지됩니다. 게이트는 유한하지 않은 신선도 창이나 시간대가 없는 시계를 제출 이전에 거부하며, 보류 기록은 제한된 수의 발견 사항 ID만 유지합니다.
운영 준비 상태 교정은 operator request와 분리된 전용 shadow 경로를 사용합니다. 공유 계약의
다이제스트는 대상, 근거, 서로 다른 제출자와 승인자 신원, 권한을 부여하지 않는 필드를 묶습니다.
ActionBuilder는 내용 주소 기반 요청에서 Action 신원을 만들고 정확한 ORR 출처,
`rule_violation` 또는 `both` ActionType, 완전한 인자, 활성 온톨로지 릴리스의 정확한 ActionType
선언만 허용합니다. 인용한 모든 룰이 활성 카탈로그에서 해당 ActionType을 교정해야 통합
risk-gate를 호출합니다. 리포트는 정확한 소유권 이전 신원을 결속하고 900초가 지나면 만료됩니다.
이 경로는 실행 권한 평가나
실행 없이 shadow, 사람 승인 필요, 거부 또는 판단 보류로 끝납니다. 구체적인 EventBus 제안-요청
어댑터는 인용한 활성 룰에서 인자를 만들고 소유권 이전 신원을 보존합니다. Container는 완전한
게시자 및 레버 바인딩으로만 어댑터를 받으며, upstream 런타임 선택과 통제된 전달 근거는 남아 있습니다.
![컨트롤 루프 배선. 주요 단계는 events, event-ingest / normalize + dedup, trust-router, t0-deterministic, t1-lightweight, t2-reasoning, quality-gate, risk-gate, executor, HIL approval / via chatops, no-op, delivery: gitops-pr / chatops입니다.](../../diagrams/generated/fdai-roadmap-architecture-project-structure-01.ko.svg)

## 구성 모델

- 환경 특이 정보는 모두 **설정** 이며 런타임에 주입됩니다(환경 변수, 시크릿 저장소 참조,
  설정 파일). 소스에는 어떤 고객·테넌트·환경 값도 없습니다.
- 예약 진입점은 변경할 수 없는 환경 스냅숏을 `default_container_from_env`에 전달할 수 있습니다.
  이 경로는 프로세스 환경과 같은 검증 및 telemetry 조합을 사용하며 두 번째 설정 권한을 만들지 않습니다.
- 설정은 시작 시 `shared/config/` 스키마로 검증되며, 잘못되거나 누락된 필수 설정에 대해 **fail
  fast** - degraded 상태로 시작하지 않습니다. 비활성화된 선택 패키지는 필수 설정이 아닙니다.
  관련 없는 완전한 경로는 정상적으로 시작하고 해당 기능만 사용할 수 없음으로 보고할 수 있습니다.
  패키지를 활성화하면 선언된 바인딩이 필수가 되며 안전하게 차단됩니다.
- Owner 전용 범주 보류를 포함한 선택적 full-authority 개발 프로필은 별도의 권한 입력이며,
  [프로젝트 구조 의존성 주입](project-structure-dependency-injection-ko.md#full-authority-개발-프로필-조립)이 소유합니다.
- 배포는 비공개 검토 완료 source AKS 입력으로만 해당 프로필을 받고, 프로필에서 구분된 실행기
  principal을 도출하며, 보존된 프로필을 제거할 때는 이후의 명시적인 plan을 요구합니다.
- `governed-execution` 추가 기능을 선택하지 않으면 학습 및 예측 입력은 ActionType 없는 근거로만
  남습니다. 이 경계는 [에이전트 판테온 계획](../agents/agent-pantheon-implementation-ko.md#학습-및-예측-결과-경계)이 소유합니다.
- 기본 환경 공급자와 선택적이고 범위가 제한된 `YamlFileConfigProvider`는 동일한 JSON Schema 및
  Pydantic 경계로 진입합니다. YAML 공급자는 UTF-8 매핑 하나를 읽고 중복 키와 1MiB를 넘는 파일을
  차단합니다. 또한 symlink, regular file이 아닌 대상 및 지원하지 않거나 지나치게 중첩된 YAML을
  구성이 반환되기 전에 차단하고 검증된 시작 스냅샷을 캐시합니다. 구문 분석 오류에는 파일 내용이나
  경로가 남지 않습니다. 환경 값을 병합하거나 파일에서 비밀을 읽지 않습니다.
- 시크릿은 주입된 프로바이더를 통해 읽으며, 가져오기 시점 전역 읽기 절대 금지, 로그·감사·에러
  메시지에 절대 쓰지 않습니다.
- A2/A4 아웃바운드 알림 조립은 `FDAI_NOTIFICATION_BINDINGS_JSON`에서 이름이 있는 바인딩을
  해석합니다. 명시적인 `mode: shadow` Teams, Slack 또는 Direct Line 바인딩은 enforce 모드와 동일한
  순수 공급자 렌더러를 사용하고, 변경할 수 없는 공급자 페이로드를 주입된 `StateStore`를 통해
  기록하며, 엔드포인트나 HTTP 클라이언트를 해석하지 않습니다. Direct Line 바인딩은 `mode`를
  생략하면 shadow가 기본값입니다. Enforce 바인딩은 기존 엔드포인트와 자격 증명 환경 변수 참조를
  유지하며 구성이 불완전하면 시작을 실패시킵니다. governed Direct Line 채널이 failover 경로에
  있어도 시작에 실패합니다. `core/notifications`에는
  공급자 중립 어댑터와 영속 전달 저장소만 전달합니다. 메모리 기반 및 StateStore shadow 기록기는
  모두 다른 콘텐츠에 안정적인 기록 ID가 재사용되면 실패합니다. Core는 64 KiB를 넘는 렌더링된
  shadow 페이로드를 영속화 전에 차단합니다. 공유 검증기는 바인딩, 기능, shadow, Teams, Slack
  채널 ID에 하나의 범위 제한 ASCII 형식을 적용합니다.
- 포크는 `core/` 편집 없이 자체 설정과 secret-store 레이어를 공급합니다.
- 기능 플래그는 신규 능력이 **shadow-mode** (judge-and-log only)로 출시되도록 게이팅하고,
  액션별 강제 적용 승격은 별도의 리뷰된 변경으로 진행합니다.

## 저장소 관례(저장소 Conventions)

- **Python (3.12+)은 다중 서비스 workspace가 공유하는 백엔드 런타임 언어입니다**. 실행 코드는
  5개 `services/*/src/` 루트에 있습니다. `crates/contracts/fdai-contracts/src/`는 버전별 wire SDK를,
  `packages/github-app-auth/src/`는 갱신 가능한 프로바이더 자격 증명을 소유합니다. 근거와 선택 필기는
  [tech-stack-ko.md § OD-1](tech-stack-ko.md#od-1-core-런타임-언어) 에 있습니다. Python이
  아닌 트리: [rule-catalog/](../../../rule-catalog) (YAML 데이터), [policies/](../../../policies)
  (Rego), [infra/](../../../infra) (Terraform HCL).
- **[lifecycle/](../../../lifecycle/README.md)에는 Hub 관리 수명 주기 구성 요소가 있습니다**. 이
  구성 요소는 설치 서비스가 아닙니다. `lifecycle_rs/hub/`는 서명된 Plan을 계산하는 Lifecycle Hub이고,
  `lifecycle_rs/agent/`는 설치본 옆에서 실행되는 수명 주기 에이전트입니다. 각각 자체 테스트를 가진 독립
  배포 단위이므로 관리되는 5개 서비스 집합과 서비스 스위트 매니페스트는 바뀌지 않습니다. 공유 Plan 및
  Release 검사는 Lifecycle I1의 `lifecycle-contracts` 분리 전까지 `tools_rs/fdai-deployment-cli/`에 있습니다.
  Lifecycle I0의 에이전트는 폴링, 수용, 모의 실행, 보고만 하며 Kubernetes나 Azure 쓰기 경로가 없습니다.
- **선택한 각 빌드 프로파일에 고정된 lock을 사용합니다.** 루트 `Cargo.lock`은 기본 작업 영역
  lock이며 루트 `Cargo.toml`은 계속 `package = false`인 virtual workspace입니다. 독립
  release 프로세스에 필요한 경우 독립 배포판은 다른 lock 또는 제약 조건을 소유할 수 있습니다.
  각 런타임 서비스와 공유 패키지는 자체 배포 매니페스트를 소유합니다. 루트 CI는 직접 테스트
  수집에 필요한 패키지 소유 의존성을 포함할 수 있습니다. 패키지 관리자, 고정된 lock,
  cold import 및 소유 테스트가 중복 미러 목록이나 버전 범위의 텍스트 일치 검사 없이 해당
  환경을 검증합니다. 소스 체크아웃 호환성 검사는 서비스 코덱을 가져오기 전에
  `crates/contracts/fdai-diagnostics/src/`를 포함하여 선언된 모든 공유 패키지 소스 루트를 추가합니다.
  서비스 테스트 모음 매니페스트는 서비스 소유 회귀 검사마다 담당자를 정확히 하나 지정하고,
  의존성 및 가져오기 매니페스트는 서비스가 직접 사용하는 공유 배포판을 모두 명시합니다. 보안
  lockfile 갱신은 이전 이미지 근거를 무효화하며 선택된 이미지를 다시 빌드하고 검사해야 합니다.
  배포되는 Dockerfile은 Alpine 런타임 패키지의 정확한 리비전을 고정합니다. Alpine 저장소는 최신
  리비전만 유지하므로 상위 보안 릴리스가 나오면 기존 고정 버전을 더 이상 설치할 수 없습니다.
  이때 배포되는 모든 Dockerfile과 이미지 계약을 게시된 리비전으로 함께 옮기고, 선택된 모든
  이미지를 다시 빌드하고 검사합니다.
  이미지에 설치되지 않는 `pdf-report`, `azure-mcp` 같은 선택적 extra도 lock 수준에서 같은
  규칙을 따릅니다. 공개된 보안 권고는 패치된 릴리스를 lock에 고정해 해결합니다. 매니페스트
  범위가 그 릴리스를 제외하면 루트와 서비스 매니페스트를 함께 옮기고, 새 릴리스에 맞춰야 하는
  어댑터 코드와 집중 테스트도 함께 갱신합니다. 취약점 데이터베이스가 갱신되면 바뀌지 않은 lock도
  이미지 검사에서 실패할 수 있습니다. 이때는 패치된 릴리스를 lock에 고정하는 변경으로 해결하고, 그
  패키지를 사용하는 코드의 집중 테스트와 선택된 이미지의 검사로 검증합니다(예: Mako 1.4.3, multidict 6.9.1).
- `fdai-cost-governance` 같은 선택적 버티컬 배포판은 `extensions/` 아래에 둡니다. Core는
  불변 매니페스트, 수명 주기, 프로바이더 및 권한 없는 계약을 소유하고, 검토된 이미지
  composition이 패키지 코드와 리소스를 제공합니다. Core는 선택적 패키지를 import하지 않으며
  패키지 활성화는 사용자 접근 및 액션 승격과 독립적으로 유지됩니다. 사용할 수 없는 비활성
  패키지는 관련 없는 완전한 경로의 준비 상태를 막지 않으며, 활성화된 패키지에 필수 바인딩이
  없으면 해당 기능이 안전하게 차단됩니다. 보호된 W7 워크플로는 판단, 승인, 실행 또는 승격
  권한을 패키지나 Operator 조립으로 옮기지 않고 정확한 release, Process, 공개 및 보존 근거를
  유지합니다. 경계에 따라 적용되는 최소 계약은 [패키지 보증](package-assurance-ko.md)에서 정의합니다.
- 서비스 wire 계약은 `crates/contracts/fdai-contracts/src/`에 있으며, `answer_claims.py`는 검증된 답변 작성자, V-CLAIM, 함의 검토자가 공유하는 권한 없는 명제 스키마를 소유합니다. `execution_safeguards.py`는 Core, 작업 흐름, Isolated 실행기의 생성기와 검증기가 공유하는 공급자 중립 무권한 7개 증명 묶음을 소유합니다. `recorded_resource_state.py`는 Core 변환 결과와 Operator 조회가 공유하는 공급자 중립 상태 경로 적용성 집합, 선택적인 정확한 대상 `serving` 경로 및 범위가 제한된 사용 불가 사유 토큰을 소유합니다. Azure delivery는 기존 `MetricProvider` 경계를 통해 수동적인 서비스 응답 근거를 제공하고 해당 메타데이터는 온톨로지 변환 허용 목록을 통과해 유지됩니다. 공급자 어댑터는 검토된 토큰만 선택할 수 있으며, 공급자 응답 원문과 프로비저닝 기반 추론은 계약 밖에 둡니다. `catalog_integrity.py`, `catalog_roles.py`, `catalog_metadata.py`, `catalog_canonical.py`는 서명된 카탈로그 root, snapshot, timestamp를 네트워크 없이 순수하게 검증하는 코드를 소유하며, Hub, 배포 CLI, Core의 설치 측 최신성 모니터(`delivery/catalog_freshness.py`)가 공유하므로 어떤 검증기도 다른 제품 패키지에 의존하지 않습니다. `wara_guidance.py`와 `reference_image_assets.py`는 출처가 고정된 WARA 도식 안내 계약과 다이제스트를 검증하는 패키지 참고 이미지를 소유하며, Core 내보내기와 Operator 조회가 공유합니다. 두 모듈은 리소스를 평가하거나 근거를 기록하거나 권한을 부여하지 않습니다. `localized_wara_titles`는 리비전, 다이제스트, 수명 주기가 패키지된 설명과 일치하는 컨트롤에만 한국어 표시 제목을 돌려주고, 카탈로그를 사용할 수 없으면 제목을 돌려주지 않으므로 목록이 실패하거나 오래된 제목을 보여 주지 않습니다. 이미지는 검토한 선택 기록 `rule-catalog/guidance/azure-wara/reference-image-reviews.json`을 `scripts/catalog/wara_guidance_image_selection.py`로 적용해야만 포함되며, 이 도구는 공개 출처, 라이선스, 저장소의 동일 바이트 사본을 먼저 확인합니다.
  `operational_activity.py`는 버전이 지정되고 권한을 부여하지 않는 Agent Activity 수명 주기 근거를 소유합니다. 버전 `1.3.0`은 안정적인 활동 신원을 전환 멱등성과 분리하고 기계 처리에 안전한 사유 코드를 요구합니다. `runtime_call.py`는 인증된 런타임 호출 변환 결과에서 사용하는 정확한 호출자 및 대상 Resource 참조와 권한을 부여하지 않는 근거 메타데이터를 소유합니다. Core 조립은 정확한 release, 세대, 범위, 최신성 및 독립 검증기 검사를 통과한 뒤에만 인벤토리를 보강할 수 있습니다. `operator.py`는 `AuditPageProjection`을 추가 기능으로, `AuditQuery.include_summary`를 명시적인 활성화 설정으로 유지합니다. 페이지 전용 읽기가 기본이며 감사 작업 영역만 보존 범위 수치와 무결성 관측을 요청하고, 어느 변환 결과도 승인, 변경 또는 실행 권한을 부여하지 않습니다.
  `reasoning_handles.py`는 Core 전용 결과 핸들, 근거 매니페스트, 집계 및 타입 지정 경로 pushdown, 조회 연속 작업 계약 레코드를 소유합니다. 이들은 rollout에 안전한 N/N-1 스키마 규칙을 가진 읽기 전용 서비스 계약이며, 그 자체로 Core 또는 Operator 런타임 동작을 연결하지 않습니다.
  [커넥터와 관측 계약](aks-outbound-connector-ko.md)은 권한 없이 범위, 시각, 역할을 검증합니다. Core는 인벤토리 반영 권한을 바꾸지 않고 스냅샷, 서명된 사전 점검, 감사된 추천과 근거에 따른 설정 제안 억제를 소유합니다. Operator는 유효기간이 제한된 이벤트를 소비해 Console용 순서 보장 읽기 데이터를 자체 저장합니다. `schemas/<contract-id>/<version>.json` 아래의 버전별 JSON 스키마는 불변이므로 새 필드는
  새 추가적 버전으로 배포되며 이전 소비자는 그것을 계속 무시합니다. 저장소가 소유하고
  체크섬으로 고정한 생성기는 호환성 매니페스트의 모든 N/N-1 스키마를 백엔드 서비스 5개용
  Python 타입과 Console용 TypeScript 타입으로 변환합니다. 현재 생성된 보기는 안전조건 결속 명령 및 관측 스키마에서 갱신됩니다. 이 파일은 읽기 전용 개발
  변환 결과이며 런타임 검증은 기준 JSON Schema를 계속 사용합니다. `state_kv`의 Core 소유 부분 인덱스는 테이블 소유권을 이전하지 않고 Operator 의미 claim 정렬과 principal 범위 replay를 지원합니다.
  `executor-command` 1.1은 `safeguard_proof_bundle_digest`와 `source_revision` 바인딩을 추가합니다. Isolated 실행기는 프로바이더 디스패치 전에 증명 묶음을 재검증하고 터미널 증적에 digest를 `effect_verified=false`로 포함합니다. 묶음 근거가 없거나 일치하지 않으면 기한 복구 또는 프로바이더 호출 전에 `rejected_invariant`를 반환합니다. 별도의 `observation-receipt` 1.0 계약은 실행 권한을 부여하지 않고 효과를 verified/failed/censored/unavailable로 검증하거나 반박합니다.
  `operator-core-request`는 `1.5.0`입니다. Version 1.3은 서버 소유
  `semantic_turn.bound_context`를 추가했고, version 1.4는 범위가 제한된
  `semantic_turn.include_model_trace` 활성화 설정을 추가했으며, version 1.5는 실행 권한을
  부여하지 않는 서버 해석 조사 연속 작업을 추가했습니다.
  `core-operator-projection` 1.4는 닫힌 사회적 의도를 전달하는 타입 지정 `direct_response`
  최종 처리 결과를 추가합니다. 범위가 제한된 텍스트는 스키마로 검증된 의미 판단 모델에서 오며
  조회 digest, 근거 참조, 검증 주장 또는 권한을 포함하지 않습니다.
  `fdai_service_contracts.semantic_projection`은 모든 Core 의미 projection의 약속값인 내용 결속
  `projection_id`와 요청 종류별 `evidence_digest`를 소유합니다. Core는 이 모듈로 두 값을 계산하고,
  Operator는 영속 투영 전에 두 값을 다시 계산합니다.
  바인딩된 인시던트 읽기 경로는 canonical `incident_id`와 감사 `correlation_id`를 서로 다른
  `query.incident_evidence` 인자로 전달하고 두 신원을 권한 없는 결과에 모두 보존합니다.
  리소스 검색도 불변 `DiscoveryIntent`, `DiscoveryQueryPlan`, 프로바이더 관찰, 실행 증적,
  명령 설명 및 커버리지 증적을 분리합니다. Core는 프로바이더 중립 범위, 조건식, 출력,
  완전성 및 동등성 필드만 비교하며 Azure 프로파일 메타데이터와 등록된 명령 렌더링은
  `delivery/azure/` 아래에 남습니다.
  Core 전용 이벤트, 액션, 룰 및 온톨로지 타입은
  `crates/contracts/fdai-contracts/src/`에 남고 카탈로그 스키마는 `rule-catalog/schema/` (종류별
  JSON 스키마)에 있으며 **semver** 버전을 갖고, 메이저 안에서는 하위 호환되는
  하게만 변경됩니다; breaking 변경은 메이저를 올리고 마이그레이션 노트를 제공합니다. 이들
  완전한 승격 인벤토리 관찰은 공유 `inventory_observation.py` 전송 계약을 사용합니다.
  생산자와 Huginn은 동일한 유한 바이트 크기, 깊이, 객체 키 수, 목록 길이 및 문자열 길이
  상한을 검증합니다. 따라서 완전한 속성은 잘리지 않고 이벤트 버스를 통과하며, 크기 상한을
  넘는 관찰은 브로커가 수락하기 전에 실패합니다. 조회된 공급자 변경 피드도 `validate_inventory_change_event`로 같은 상한을 적용합니다. 이들 타입의 런타임 인스턴스 저장은
  [llm-strategy-ko.md § 온톨로지 Storage 배치](llm-strategy-ko.md#온톨로지-저장-레이아웃)
  에서 다룹니다.
- `crates/core/fdai-domain-core/src/tiers/t0_deterministic` (deterministic-engine)과
  `crates/core/fdai-domain-core/src/risk_gate`의 테스트는 안전 코어입니다. >= 90% 커버리지 게이트를
  유지하고 "high-risk는 절대 auto-execute 하지 않는다", "shadow-mode는 절대 변형하지 않는다",
  "액션 재적용은 no-op이다", "`consider_promotion`이 만든 `ActionPromotionRegistry`의 변형은
  실패한 영속 저장에서 절대 살아남지 않는다"(registry의 `restore`가 이를 롤백합니다)를
  단언하는 property-based 테스트를 포함합니다. `OperationalPromotionDirectApiExecutor`는
  record, promote, persist, restore 구간 전체에 걸쳐 ActionType 단위 `ResourceLockManager` 락
  (`fdai/core/executor/lock.py`)을 유지하므로, 같은 ActionType에 대한 두 개의 동시 실패
  promotion이 서로 끼어들어 영속화되지 않은 enforce 기록을 리더에게 노출할 수 없습니다. 모든 액션
  경로는 shadow-mode 테스트와 롤백 테스트를 갖습니다.
- 규칙과 정책 변경은 회귀 테스트와 함께 나갑니다. `services_rs/core-control-plane/src/rule_catalog/pipeline/`
  승격 게이트는 실패한 회귀 스위트나 정책 위반 escape가 있으면 블록됩니다.
- 사례 보존, 검토 기한, 이미지 만료, 권한 부여 기간처럼 기한이 있는 근거를 다루는 테스트는 테스트
  대상 구성 요소마다 fixture의 유효 기간 안에 있는 고정 시계를 줍니다. 구성 요소가 시계를 받지
  않으면 fixture 날짜를 현재 시각 기준으로 정하므로, 어떤 테스트도 실행 날짜에 좌우되지 않습니다.
- CI는 위에서 참조된 게이트(포매터/린터, 시크릿 검사, 의존성 감사, 커버리지, 회귀)를 리뷰 전에 강제합니다; [coding-conventions.instructions.md](../../../.github/instructions/coding-conventions.instructions.md) 참조. 수집된 `azure_policy` 및 `kube_bench` 규칙의 98개 전체 범주 및 수명주기·구문 번역을 포함하는 이중 언어 규칙 현지화(`delivery/rule_explanation_localization.py`), Operator 보안 동작 계약(`behavior_knowledge_resolver.py`의 `DEFAULT_SECURITY_BEHAVIOR_SPECS`), Console 도해 설명 모듈(`console/src/routes/*-guidance.ts`, `reference-images.catalog.ts`)은 서비스 간 런타임을 가져오지 않고 실행 권한을 부여하지 않는 순수 표현 보조 모듈로 유지됩니다. 컨트롤 루프 게이트 단계 발행과 아웃바운드 결정 알림은 안정적인 주체 키를 첨부하여 반복 관찰이나 HIL 중복 제거 관찰의 재알림을 억제하며, 주기적인 기준선 인벤토리 스캔은 준수 상태가 바뀌거나 운영자가 주체를 명시적으로 다시 열기 전까지 미응답 만료 HIL 주체를 기존 요청에 유지합니다.

## 관련 문서

| 알아볼 내용 | 읽을 문서 |
|-------------|-----------|
| 물리 서비스 및 패키지 소유권 | [다중 서비스 저장소 레이아웃](multi-service-repository-layout-ko.md) |
| 런타임 및 패키지 도구 선택 | [기술 스택](tech-stack-ko.md) |
| 구현 상태 및 남은 작업 | [구현 원장](../../roadmap-implementation/architecture/project-structure.md) |
| 공유 Workflow 검증 계약 | [프로세스 자동화](../decisioning/process-automation-ko.md#71-공유-검증-소유자-설계) |
| 이미지 및 패키지 핀 드리프트 처리 | [개발자 워크플로 보증](../deployment/developer-workflow-assurance-ko.md) |
