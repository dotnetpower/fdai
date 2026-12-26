---
title: AKS 역방향 커넥터
translation_of: aks-outbound-connector.md
translation_source_sha: 220938330965f3f2e05386ce63e1304a87c9a425
translation_revised: 2026-12-27
---
# AKS 역방향 커넥터

이 문서는 private 클러스터에서 연결을 시작하는 전송 방식을 AKS 진단 근거 계층에 추가합니다.
새로운 판단 에이전트나 Kubernetes API 터널을 만들지 않고 관측, 승인된 운영 작업,
선택적인 네트워크 분리를 구분합니다.

> **제공 범위:** 이 문서는 목표 설계입니다. 구현 및 검증 상태는 연결된 구현 원장에 기록합니다.
> 문서나 커넥터 등록 자체는 실환경 배포, 정책 적용, 관리 리소스 변경 권한을 부여하지 않습니다.

## 설계 개요

읽기 전용 Observer가 클러스터 내부에서 정확한 Kubernetes 근거를 수집합니다. 외부로 연결하는
HTTPS 통신으로 제한된 근거와 형식이 지정된 작업을 비권한 게이트웨이와 교환합니다.
기존 에이전트가 판단, 승인, 실행, 복구, 감사를 담당합니다. 별도 실행기는 기존 실행 계약을
사용하며, 선택적 네트워크 분리는 설치된 정책 엔진을 사용합니다.
집중 커넥터 테스트는 읽기 probe를 임시로 바꾸기 전에 실제 리소스 사전 점검 하위 클래스를 불러옵니다. 따라서 테스트 순서가 가짜 클러스터 신원 검사를 대체하거나 런타임 동작을 바꿀 수 없습니다.

![설계 개요. 주요 단계는 Cluster Observer, Connector Gateway, Cluster Executor, Existing event bus, Existing accountable agents, Kubernetes API, Existing network policy engine입니다.](../../diagrams/generated/fdai-roadmap-architecture-aks-outbound-connector-01.ko.svg)

그림은 실행 권한이 아니라 연결 시작 방향을 나타냅니다. 게이트웨이는 작업 생성, 승인,
실행기 사칭, 클러스터를 대신한 중앙 데이터베이스 접근을 수행하지 않습니다.
관측과 실행은 프로세스, ServiceAccount, 인증 주체, 메시지 범위를 분리합니다.

## 결정과 설계 비평

| 우려 사항 | 비평 후 결정 |
|-----------|--------------|
| 범용 역방향 프록시는 과도한 권한을 노출합니다. | 스키마 검증을 거친 유한한 작업과 근거만 교환합니다. 임의 경로, 셸, kubectl 문자열은 전달하지 않습니다. |
| 노드 에이전트가 기존 CNI 적용 기능과 중복됩니다. | 클러스터 Deployment부터 시작합니다. 기존 Container Network Interface(CNI)를 재사용하고 입증된 근거 공백에만 노드 수집기를 추가합니다. |
| 정상 heartbeat가 오래된 관측을 숨길 수 있습니다. | 연결, 근거의 최신성, 작업 진행, 정책 적용 상태를 별도로 추적합니다. |
| 정책 전달은 적용을 뜻하지 않습니다. | 수락, 전달, 반영, 독립 검증 결과를 구분합니다. |
| 관측한 통신에 악성 연결이 포함될 수 있습니다. | 통신 기록은 근거이며 자동 허용 규칙이나 실행 권한이 아닙니다. |
| 승인 후 라벨이 바뀔 수 있습니다. | 정확한 워크로드, 선택자 버전, 영향 대상 집합의 해시, 정책 버전을 고정하고 변경 시 실행을 보류합니다. |
| 전체 차단 정책과 넓은 허용 정책이 공존할 수 있습니다. | 격리 제안 전에 적용되는 전체 Kubernetes 정책의 합집합과 관리 주체 충돌을 평가합니다. |
| 단절로 이미 반영된 변경을 확인하지 못할 수 있습니다. | 결과를 알 수 없음으로 보존하고 재시도 전에 신뢰할 수 있는 상태를 재확인합니다. |
| 오프라인 정책 캐시가 새 권한을 부여할 수 있습니다. | 마지막 승인 기준 정책을 유지하며 필수 권한 의존성이 없으면 신규 변경을 거부합니다. |
| 네트워크 격리가 복구 경로를 차단할 수 있습니다. | 정확한 관리 의존성을 보호하고 적용 전에 독립적으로 접근 가능한 복구 위치를 확인합니다. |

Illumio의 PCE, Kubelink, C-VEN, 로컬 정책 캐시는 중앙 정책, 클러스터 메타데이터,
분산 적용의 분리에 참고했습니다. FDAI는 호스트 방화벽의 특권 관리를 복제하거나
Illumio의 설정 가능한 fail-open 동작을 그대로 사용하지 않습니다.

## 등록과 전송

등록 정보는 인증된 발급자와 주체를 하나의 배포, 클러스터, 커넥터 역할, namespace 허용 목록,
기능 집합, 등록 버전, 유효 기간에 연결합니다. 신뢰할 수 없는 본문이 테넌트나 클러스터를
선택할 수 없습니다. 정적 자격 증명보다 단기 워크로드 인증을 우선하며, 자격 증명 원문은
저장된 작업, 관측, 로그, 구성 기록에 포함하지 않습니다.

초기 전송은 연결을 재사용하는 제한된 HTTPS 요청이며 클러스터에 수신 포트를 열지 않습니다.
TLS 검증은 필수입니다. 리디렉션, 내장 자격 증명, 임의 콜백 URL, 다른 출처로의 토큰 전달은
지원하지 않습니다. 게이트웨이는 데이터를 수락하기 전에 인증하고 등록 범위별로 할당량,
저장소, 구독, 작업 점유를 분리합니다.

작업은 스키마 버전, 작업 ID, 상관관계 ID, 대상 UID와 버전, 작업 종류, 인자 해시,
만료, 승인과 안전장치 참조, 멱등성 키, 점유 세대를 고정합니다. 수신 확인은 실행 허가가
아닙니다. 폐기된 등록은 새 작업을 받거나 확인할 수 없습니다. 단절 중 권한 철회의 효과는
권한의 최신성 및 만료에 의해 제한되며 즉각적인 오프라인 철회를 보장하지 않습니다.

## 관측과 인벤토리

첫 기능 집합은 기존의 민감한 내용을 제외한 객체 스냅샷과 Event 이력을 수집합니다.
메트릭과 로그 근거에는 별도의 공급자 수집 범위 조건을 유지합니다. Secret 값, ConfigMap 값,
환경 변수 값, 명령 출력, 원문 로그는 전송하지 않습니다.

근거 세대마다 정확한 클러스터 연결 정보, 생성기 버전, 단조 증가 스트림 순서, 관측 기준 시점,
기록 시각, 내용 해시, 완전성, 명시적 수집 공백을 보존합니다. 일부 페이지만 수집했거나
Event 커서가 만료됐거나 순서가 누락되거나 스키마를 지원하지 않으면 부재를 입증하거나
기존 리소스를 지울 수 없습니다. 영속 버퍼의 한도를 넘으면 조용히 버리지 않고 기록합니다.

중앙 인벤토리 기록기가 근거를 검증한 뒤 리소스와 관계를 반영합니다. 커넥터가 온톨로지 상태를
직접 쓰지 않습니다. 직접 수집과 역방향 수집은 클러스터별로 하나의 소스를 선택합니다.
전환에는 최신의 완전한 세대가 필요하며 두 번째 기록기를 만들지 않습니다. 미래 관측,
오래된 세대, 식별 불일치, 같은 키의 다른 내용은 거부합니다. 동일 재시도는 안전하게 처리하고
원래 관측 시각을 새로 갱신하지 않습니다.

Kubernetes Event 이력은 별도의 `lifecycle.events` capability입니다. 관찰자는 데이터베이스 접근도
cursor도 갖지 않습니다. 매 주기에 snapshot을 보낸 뒤 gateway에서 영속 cursor를 받고, 그 지점에서
제한된 watch 구간 하나를 수집해 내용 안전한 batch를 되돌려 보냅니다. Event 메시지는 전달하지
않습니다. Gateway는 클러스터당 단일 영속 writer로서 저장소의 lease를 얻고 관찰자가 기대한
sequence를 확인한 뒤 멱등한 관측 식별자로 batch를 원자적으로 추가합니다. 그래서 응답이 유실되어도
재시도가 안전하고 오래되었거나 중복된 batch는 거부됩니다. 만료된 cursor나 너무 큰 구간은 불완전
coverage 구간으로 기록되므로 공백이 부재로 읽히지 않습니다. 관찰자에는 Event에 대한 `list`와
`watch`만 필요하고, 등록 정보에 `lifecycle.events` capability가 있어야 합니다. 없으면 관찰자는
`not_enrolled`를 보고하고 snapshot 경로는 영향을 받지 않습니다. Event 실패는 주기 출력에 보고되지만
전달된 snapshot을 가리지 않습니다.

## 제약 기반 배포 제안

전체 제약 모델과 제안 계약은 [AKS 아웃바운드 커넥터 배포 제안](aks-outbound-connector-deployment-proposals-ko.md)을 참조하세요.
Observer 제안 발견은 기존 알림 라우터와 채널별 영속 전달 저장소를 통해 정보성 ChatOps
알림도 발행합니다. 알림 키는 채널별 outbox 기록 전에 제안 해시와 수신 principal을 함께
묶으므로, 변경되지 않은 해시는 principal과 채널 경계마다 한 번만 알리고 변경된 해시는 다시
정확히 한 번 알립니다. 메시지에는 승인 버튼, 실행기 신원, 적용 명령, Observer 설치 권한이
없습니다.
역할로 제한된 Console 변환 결과는 제안 출처를 사용할 수 없는 상태와 현재 제안이 0건인
상태를 구분합니다. 현재 제안이 없으면 관측 근거가 도착한 뒤에만 화면이 갱신되며 이 화면에서
Observer를 설치하거나 실행 권한을 부여할 수 없다고 설명합니다.
알림을 한 번도 시도하지 않은 제안은 영속 dispatch plan이 없습니다. 발견 단계는 이를 전달된 것이 없는
상태로 보고 첫 게시가 plan을 만들게 하며 inventory 서비스를 실패시키지 않습니다. plan이 있지만
불완전하면 여전히 안전하게 실패합니다. 제안 내용, 권한, 전달 보장은 바뀌지 않습니다.

지금까지 운영자가 단언하던 제약은 서명된 수집기 두 개가 다룹니다. 각 사실은 필요 조건만 관찰하므로
Azure 근거는 방법을 거부하거나 `unknown`으로 둘 수 있지만 방법을 허가하지는 못합니다.

- `collect-azure-preflight`는 읽기 전용 관리 리더로 AKS 리소스 하나를 읽고 `azure_policy`,
  `run_command_authorized`, `private_egress`, `public_egress`를 냅니다. `run_command_authorized`는
  ARM이 command invoke를 끄거나 배포 프로필이 허용하지 않으면 `denied`, 둘 다 켜져 있고 클러스터가
  실행 중일 때만 `allowed`, 그 밖에는 `unknown`입니다. `azure_policy`는 클러스터 범위에 적용되는
  할당을 나열하고, 정의와 정책 집합 구성원의 효과를 매개변수를 거쳐 해석하며, `DoNotEnforce` 할당과
  Kubernetes 데이터 평면(승인은 별도 사실입니다)은 제외합니다. 거부 가능한 클러스터 범위 정책,
  해석되지 않은 효과, 불완전한 나열은 `unknown`이 되어 검토자가 결정합니다. 경로 사실은 gateway
  주소를 분류합니다. 사설 주소는 `private_egress`를 허용하고 `public_egress`를 거부하며, 공인 주소는
  공용 아웃바운드 유형이 필요하고 사용자 정의 경로는 `unknown`입니다. 수집기가 이 네 이름을 소유하므로
  검토된 수신 증명이 같은 이름을 제공해서는 안 됩니다.
- `collect-ownership-preflight`는 관찰자 네임스페이스와 CronJob을 읽고, 둘 다 없거나 설치 프로그램
  소유 레이블이 있을 때만 `allowed`입니다. 레이블이 없거나 다른 소유자의 객체는 `denied`입니다.

두 사실도 다른 수집기와 같이 5분간 유효하며, 정확한 사실 이름과 출처를 나열한 배포 소유 grant로
서명됩니다.

## 스냅샷 실행 구성

사전 점검 설계 검토에서 매니페스트 생성 전에 수락 여부를 검증할 수 없다는 의존성 순환을
확인했습니다. 따라서 거부되지 않은 후보를 명시적으로 선택하면 부족한 근거를 유지한 채
점검용 초안을 생성할 수 있습니다. 이 초안은 추천이 아닙니다. 확정된 추천은 선택된 방식과
외부 통신 유형을 그대로 유지하며 거부된 후보는 렌더링하지 않습니다. 수락 점검은 관측용
읽기 전용 ServiceAccount가 아니라 별도로 제공한 배포 점검 자격 증명을 사용합니다.
고정된 구성에 `dryRun=All`과 엄격한 검증만 요청하고 전후 클러스터 신원을 확인합니다.
영속 요청으로 전환하거나 재시도하지 않습니다. CronJob 수락만으로 Pod 수락을 입증할 수 없어
Pod 템플릿도 별도로 dry-run합니다. 용량, 실제 마운트된 저장소, 외부 통신이나 설치 성공은 입증하지 않습니다.

설치 미리보기는 적용 명령이 아니라 고정된 관측 전용 워크로드 구성을 만듭니다. 변경 불가능한
이미지 참조, 중복 실행을 막고 시간이 제한된 CronJob, 명시적인 ServiceAccount 투영 토큰,
영속 버퍼와 실제 수집기에서 도출한 읽기 전용 클러스터 RBAC를 사용합니다. 실행기 쓰기 권한,
Secret 읽기, 호스트 네트워크나 특권 컨테이너는 만들지 않습니다. 설치 전에는 기존 GitOps
관리 주체와 정확한 계획 검토가 여전히 필요합니다.

Kubernetes Secret 투영 파일은 root 소유 심볼릭 링크일 수 있어 직접 마운트하면 워커의
개인 파일 계약을 위반할 수 있습니다. 비루트 초기화 단계가 볼륨 안의 단일 해석된 세대에서
지정된 파일 다섯 개만 읽어 소유자 전용 임시 디렉터리에 원자적으로 준비합니다. 볼륨 밖으로
나가는 링크, 쓰기 가능한 소스, 크기 초과와 기존 자료 변경은 거부합니다. 두 번째 초기화 단계는 시작할
때마다 스풀 디렉터리를 `0700`, 파일을 `0600`으로 되돌립니다. Kubernetes가 마운트할 때마다 Pod `fsGroup`을
볼륨에 적용해 디렉터리를 set-group-ID로, 기존 파일을 그룹 쓰기 가능으로 바꾸어 다음 실행이 실패하기
때문입니다. 관측 워커는 기존 `0600`/`0700` 검사를 그대로 사용합니다. 저장소에서 자격 증명을 생성하는 기능이 아니라
런타임 자료 처리이며 미리보기에는 참조만 포함합니다. 이미지 출처, 수락 정책, 저장소 지원,
외부 통신, 배포, 철회 또는 제거 준비 상태를 입증하지는 않습니다.

렌더러는 정확한 개인 자료 해시, 현재 유효한 단일 관측 등록, 대상, 관측 namespace,
TLS 키와 인증서의 연결, 고정 볼륨 경로와 API·게이트웨이 포트를 검증합니다. API 원본은
클러스터 내부 주소여야 하며 전체 읽기 프로필은 클러스터 범위 객체 전송을 요구합니다.
리소스 여섯 개를 출력하고 CronJob은 별도로 승인된 활성화 전까지 일시 중지합니다.
Namespace나 Secret은 생성하지 않습니다. 제한된 NetworkPolicy는 모든 수신을 막고 송신은 게이트웨이, API 서버,
DNS로만 허용합니다. 정책 엔진은 서비스 주소 변환 뒤에 송신을 평가하므로 주소 블록은 Pod와 일치하지 않습니다.
따라서 DNS는 `dns_cidrs` 외에 항상 `kube-system`의 `k8s-app=kube-dns` Pod를 선택하고, 클러스터 안의
게이트웨이는 주소 대신 `gateway_peer`(네임스페이스와 레이블, `gateway_port`는 Pod 포트)로 지정합니다.
클러스터 밖 게이트웨이는 계속 `gateway_cidrs`를 사용합니다. 다른 정책과 주소 변환은 독립적으로 확인해야 합니다.

```bash
python -m fdai.delivery.kubernetes_connector_installation \
  --inputs /private/installation.json --proposal /private/proposal.json \
  --material-directory /private/observer-material
```

입력에는 `target_ref`, `method`, `egress`, `namespace`, `name`, 해시로 고정한 `image`, `material_secret`,
`material_digest`, `storage_class`, `gateway_port`, `api_port`, 제한된 `gateway_cidrs` 또는
`gateway_peer`, `api_cidrs`, `dns_cidrs`를 명시합니다. 개인 파일 권한은 `0600`이며 자료 디렉터리에는
`config.json`, `registrations.json`, `ca.pem`, `client.pem`, `client.key`가 있습니다.
실행 경로는 `/private/material`, `/api-identity`, `/spool/snapshots`로 고정합니다.
미리보기는 입력·제안·매니페스트 해시를 연결하며 항상 `installation_ready=false`와
`execution_authority=false`를 반환합니다.

`python -m fdai.delivery.kubernetes_connector_proposal_cli collect-admission-preflight --config /private/admission.json`
명령으로 초안을 점검할 수 있습니다. 개인 구성은 읽기 사전 점검 필드에
`installation_inputs_path`, `proposal_path`, `material_directory`를 추가합니다.
`api_token_path`는 별도로 승인된 배포 점검 신원을 가리키며 관측 역할의 권한을 넓히지 않습니다.
등록된 검증기는 `kubernetes_api` 출처의 `admission`을 검증할 수 있어야 합니다.
클러스터 UID를 전후로 확인하며 고정된 생성 요청 일곱 개에 `dryRun=All`,
`fieldValidation=Strict`와 고정 필드 관리자를 사용합니다. 명시한 필드 변경, 목록 항목 추가,
Pod 수락 거부, 리다이렉트와 불완전 응답은 알 수 없음으로 남기고 실패 시 재시도하지 않습니다.
최대 5분 동안 유효한 서명 결과는 `admission`만 포함하며 기존 `retain-preflight`로 보존합니다.
응답 필드 일치와 실제 loopback TLS 테스트는 로컬 동작만 입증하며 실제 Kubernetes 스키마나
webhook 동작을 입증하지 않습니다. 실제 API 서버는 응답에서 false 플래그와 빈 컬렉션을 생략하며 이는 변경이 아니라
기본값입니다. dry-run 생성은 아무것도 저장하지 않으므로 전용 ServiceAccount는 설치 전에 존재할 수 없고, 서버는 그
이유만으로 Pod를 거부합니다. 그래서 Pod 프로브는 네임스페이스의 `default` ServiceAccount를 지정하되 정확한 Pod
형태는 그대로 검사합니다. 렌더러가 네임스페이스를 만들지 않으므로 이미 있는 네임스페이스에서 실행해야 합니다.
기존 리소스 갱신이나 설치 수명 주기 변경은 이 프로브가 지원하지 않습니다. `capacity`와 `persistent_storage`
preflight도 같은 신원을 쓰며 클러스터를 읽기만 합니다. Kubernetes 1.33 이상에서는 실행 중인 모든 Pod가
`status.resources`와 컨테이너별 `allocatedResources`를 보고합니다. 진행 중인 resize가 없으면 이 값은 선언한 요청과
같으므로, 회계는 각 값이 같은 컨테이너의 CPU·메모리 요청과 같을 때만 받아들이고 `spec.resources`, `status.resize`,
resize 조건, 그리고 모든 차이는 계속 거부합니다. 서버가 반환하는 typed list는 각 항목의 `apiVersion`과 `kind`를
생략하므로, 수집기는 목록 자체의 kind를 확인한 뒤 이를 채우고 다른 타입을 가리키는 항목은 거부합니다.

로컬 스키마 검증은 고정된 선택적 검증기로 기존 설치 테스트를 실행합니다.
`uv run --no-sync --with kubernetes-validate==1.36.0 pytest -q --no-cov services_rs/core-control-plane/tests/delivery/test_kubernetes_connector_installation.py -k strict_kubernetes_schemas`를 사용합니다.
생성한 리소스 형태 일곱 개는 Kubernetes 1.30, 1.34, 1.36의 엄격한 스키마 검사를 통과하며
알 수 없는 필드를 넣은 대조 검사는 거부됩니다. 구조만 검증할 뿐 admission webhook,
실효 RBAC, 네트워크 적용이나 선택한 클러스터 버전을 검증하지 않습니다. 선택적 검사 세 개는
검증 환경이 없으면 명시적으로 건너뛰며 일반 실행 의존성과 lockfile은 바꾸지 않습니다.

초기 실행 가능한 관측 경로는 명시적으로 설정한 상호 TLS(mTLS)를 사용합니다.
양쪽 모두 인증서 체인을 검증합니다. 게이트웨이는 실제 TLS 클라이언트 인증서의 SHA-256
지문에서 주체를 식별하고 수락 시 보호된 등록 파일을 다시 읽습니다. 전달된 인증서 헤더나
bearer 토큰은 이 게이트웨이의 인증 수단이 아닙니다. 송신기는 워크로드 토큰을 가져올 수
있지만 대응하는 Entra 인증 수신 경로는 아직 없습니다. 직접 TLS 리스너를 사용하며,
신뢰할 수 없는 프록시에서 TLS를 종료하는 구성은 지원하지 않습니다.

기존 Core 배포 패키지에서 다음 진입점을 제공합니다.

```bash
python -m fdai.delivery.kubernetes_connector_cli observe-once --config /private/observer.json
python -m fdai.delivery.kubernetes_connector_cli serve --config /private/gateway.json
```

각 구성 파일은 소유자만 접근하는 `0600` 권한이어야 합니다. `role`, `registration_path`,
`tls_ca_path`, `tls_certificate_path`, `tls_key_path`를 지정합니다. 관측 구성에는
`gateway_origin`, `observer_principal_ref`, `stream_id`, `producer_revision`,
`spool_directory`, `api_server`, `api_ca_path`, `api_token_path`도 지정합니다.
주체 참조는 인증서 주체 표시 이름이 아니라 클라이언트 인증서 지문입니다. 등록 파일은
`cluster-connector-registration` 스키마를 따르는 제한된 JSON 배열입니다. 관측 등록에는
정확한 클러스터에서 수집하는 전체 namespace 집합을 적으며 클러스터 참조는 정식 중립
인벤토리 식별자입니다. 클러스터 범위 객체를 전송하려면 생성기와 수신기 모두
`allow_cluster_resources: true`를 명시해야 합니다. 알 수 없는 구성 필드는 거부합니다.

게이트웨이만 `FDAI_STATE_STORE_DSN`을 읽으며 관측 워커에는 중앙 DB 자격 증명을
전달하지 않습니다. `0700` 버퍼 디렉터리는 하나의 등록과 스트림에 연결되고, 검증된
스냅샷을 `0600` SQLite DB에 저장합니다. 정확한 수신 확인 후 가장 오래된 패킷만
제거합니다. 확인 응답이 유실되면 새 수집 전에 원래 바이트와 시각으로 재전송합니다.
용량 초과나 대기 근거 만료는 조용한 데이터 삭제가 아니라 작업 중단으로 처리합니다.
수락되지 않은 스트림이 만료됐다면 명시적으로 등록 버전을 바꾸고 새 버퍼 디렉터리를
사용해야 합니다. 아래 `recover` 작업은 이전 데이터베이스의 이름을 바꾸어 치웁니다. 자동 스트림 초기화와
수명 주기 공백 복구는 아직 구현하지 않았습니다.

Inventory Job은 `FDAI_KUBERNETES_CONNECTOR_REGISTRATION_PATH`와
`FDAI_KUBERNETES_CONNECTOR_PRINCIPAL_REF`로 이 소스를 선택합니다.
`FDAI_KUBERNETES_CONNECTOR_CLUSTER_RESOURCES`는 클러스터 범위 읽기를 별도로
허용합니다. 초기 연결은 직접 클러스터 연결 및 구독 자동 발견과 함께 사용할 수 없습니다.
리소스 및 검증된 관계 반영은 기존 인벤토리 기록기가 계속 담당합니다. 게이트웨이는 내용과
순번을 감사와 원자적으로 저장하지만 수신 확인 자체는 그래프 반영을 입증하지 않습니다.

이 경로는 민감한 내용을 제외한 완전한 스냅샷만 전송합니다. Event 이력, 영속 읽기 작업 전달,
Executor 작업, 네트워크 분리, 보호된 실환경 검증은 별도 구현 항목입니다.
스케줄러가 제한된 관측 작업을 호출할 수 있지만 시작 프로그램에서 자동으로 활성화하지는
않습니다. 로컬 TLS와 PostgreSQL 테스트는 합성 근거로 동작만 검증합니다.

## Core로 서명 전송

Rust 런타임은 Core의 게이트웨이 경로로 데이터를 보냅니다. 관측기에는 Core용 Microsoft Entra 토큰이
없으므로 네 경로는 로그인 대신 관측기 자신의 서명을 받습니다. 네 경로는 `/v1/connector/probe`,
`/v1/connector/snapshots`, `/v1/connector/events/cursor`, `/v1/connector/events`입니다. 등록을 포함한 나머지
커넥터 경로에는 운영자 인증이 그대로 필요합니다.

**키.** 마스터 키 `FDAI_CONNECTOR_EDGE_HMAC_KEY`는 Core에만 있습니다. 설치 프로그램이 Key Vault에
`connector-edge-hmac-key`로 한 번 만들고 이후에는 바꾸지 않습니다. 등록할 때 마스터 키, 관측기 ID, 버전으로
관측기 하나만 쓰는 키를 만듭니다. Core는 이 키를 한 번만 돌려주고 저장하지 않습니다. 그래서 관측기 키 하나가
유출되어도 다른 클러스터의 서명을 만들 수 없습니다. 요청마다 시각, 메서드, 경로, 관측기 ID, 본문 해시에
서명합니다. 마스터 키가 없으면 네 경로는 `503`으로 응답합니다.

**등록.** 운영자는 Console의 **설정** > **배포 · 초기 설정**에 있는 비공개 클러스터 카드에서 관측기를
등록합니다. 등록 정보는 감사 기록과 함께 PostgreSQL에 저장되므로 재시작 후에도 유지되고 모든 Core 복제본에
적용됩니다. 클러스터마다 활성 관측기는 하나입니다. 새 키를 발급하면 버전이 올라가고 이전 키는 바로
차단됩니다. 등록을 해제하면 다음 요청부터 거부합니다. 데이터베이스가 없으면 등록은 `503`으로 응답합니다.

**Core까지의 경로.** Core에는 공개 주소가 없습니다. Console이 네 경로를 Core로 중계할 수 있습니다. 중계는
기본으로 꺼져 있으며 설치 옵션 `--observer-relay on`으로 켭니다. 중계는 본문 원본과 서명 헤더만 전달하고
쿠키, 베어러 토큰, 운영자 자격 증명은 전달하지 않습니다. Container Apps에서는 이 옵션이 네 경로만 로그인 없이
열며, Core가 모든 서명을 확인합니다. 사설 네트워크로 Core에 접속하는 관측기에는 중계가 필요하지 않습니다.
AKS에서는 이때 운영자가 Core 앞에 HTTPS 게이트웨이를 마련해야 합니다. 설치된 네트워크 정책은 Operator와
Console만 Core에 접속하도록 허용하므로, 게이트웨이 Pod가 8014 포트에 접속하도록 허용하는 정책도 추가해야 합니다.

**전송.** 관측기는 객체의 메타데이터만 조회하므로 Secret, ConfigMap, 주석, 환경 변수 값이 스냅샷에 들어가지
않습니다. 시작할 때 스냅샷을 보내고 이후 5분마다 보내며, 실패하면 1분 뒤 다시 시도합니다. 일부만 조회된
목록은 보내지 않습니다. Pod는 키, 관측기 ID, 선택 항목인 게이트웨이 인증서를 Secret
`<관측기 이름>-edge-key`에서 읽습니다. 이 Secret이 없어도 Pod는 시작하며, 생길 때까지 아무것도 보내지 않습니다.

**나가는 통신.** Pod는 Kubernetes API, 클러스터 DNS, 게이트웨이에만 접속할 수 있습니다. DNS 이름을 쓰는
규칙은 Cilium L7 정책이 켜진 클러스터에서만 동작하며, AKS에서는 Advanced Container Networking Services가
필요합니다. 이 기능이 없으면 AKS는 그런 규칙이 든 정책을 무효로 표시하고 전혀 적용하지 않습니다. 따라서
배포 계획은 클러스터의 지원이 확인될 때만 DNS 이름을 쓰고, 그렇지 않으면 `gateway_cidrs` 주소 범위를 씁니다.

**관측기 이미지.** Core 이미지에는 관측기 프로그램도 들어 있어 릴리스마다 별도의 관측기 이미지가 필요하지
않습니다. 설치 프로그램과 업데이트 프로그램은 설치된 Core 이미지의 주소를 다이제스트로 고정해
`FDAI_CORE_IMAGE`로 Console에 전달합니다. 배포 계획은 이 이미지를 제안하고 전용 명령으로 관측기를 시작합니다.
운영자는 `FDAI_AKS_OBSERVER_IMAGE`로 다른 이미지를 지정할 수 있습니다. 대상 클러스터의 kubelet ID에는
레지스트리의 `AcrPull` 권한이 필요하고, 노드가 레지스트리에 접속할 수 있어야 합니다. 고정된 이미지를 알 수
없으면 계획에 자리표시자가 표시되며, 승인된 설치는 이를 배포하지 않습니다.

**한계.** 요청 본문은 2 MiB까지이며 객체 약 10,000개에 해당합니다. 더 큰 클러스터에서는 일부만 담긴 스냅샷
대신 명확한 오류가 납니다. 관측기의 반복 실행은 아직 Kubernetes Event를 감시하지 않으며, `push-once`로 준비된
묶음 하나를 보낼 수 있습니다. Core는 클러스터마다 마지막으로 수락한 스냅샷을
보관합니다. 다음 상세 인벤토리 조사가 그 객체를 같은 이름의 AKS 클러스터 아래 `kubernetes.*` 리소스로 저장하고,
새 스냅샷에 없는 객체는 삭제합니다. 인벤토리에 그 이름의 클러스터가 없거나 둘 이상이면 저장하지 않습니다.
마지막 스냅샷이 24시간보다 오래되면 객체가 아직 있는지 확인할 수 없으므로 저장한 객체도 삭제합니다.
다음 스냅샷이 오면 다시 저장합니다.

## 승인된 설치

미리보기 렌더러는 클러스터를 변경하지 않습니다. 별도 명령이 같은 고정 recipe를 적용합니다.

```bash
python -m fdai.delivery.kubernetes_connector_apply_cli apply --inputs ... --proposal ... \
  --material-directory ... --cluster-uid <kube-system UID> --kubeconfig ... \
  --lock-directory ... --audit-file ... --approver <human>
```

승인 없이 실행하면 클러스터 신원 확인과 서버 측 dry-run만 수행하고, 승인할 안정적인
`recipe_digest`를 출력합니다. recipe digest는 제안 주석을 뺀 설치 문서를 대상으로 하므로, 제안이
갱신되어도(서명된 사실의 유효 시간은 5분입니다) 사람의 검토가 무효가 되지 않고, 설치되는 바이트가
바뀌면 값도 바뀝니다. 적용 지점은 여전히 현재의 차단 없는 제안으로 렌더링하며 그 digest를 감사
기록에 남깁니다. 적용, `activate`, `rollback`은 각각 대상, 네임스페이스, 이름, 입력, recipe digest에
묶인 짧은 승인(최대 30분)이 필요합니다.

승인은 두 종류입니다. 등록된 승인자 키(`ObserverApproverGrant`: 승인자, 키, 대상, 작업 집합, 유효
기간, 철회)가 `sign-approval`로 서명한 승인은 사용할 실행자를 지정하며, 실행자는 승인자와 다른
신원이어야 합니다. 단일 운영자 개발 프로필은 검토한 digest와 함께 `--development-self-approval`을
쓸 수 있고, 결과의 `approval_mode`가 `signed` 또는 `development_self_issued`로 표시됩니다.
`install` 작업은 이 단일 운영자 흐름을 명령 하나로 실행합니다. 검토한 `--approve-recipe-digest`로
적용, 활성화, smoke 검증을 순서대로 수행하며 단계마다 짧은 승인, claim, 감사 기록을 따로 둡니다.
smoke 실행이 실패하거나 검증되지 않으면 검증되지 않은 설치를 활성 상태로 두지 않고 관찰자를 다시
중지하며 명령은 0이 아닌 코드로 종료합니다.
적용과 `activate`는 첫 변경 호출 전에 배타적 claim을 기록하므로 승인은 한 번만 쓸 수 있습니다. 결과 없는
claim은 결과를 알 수 없다는 뜻이며, 운영자는 `verify`로 확인하고 새 승인을 받아야 하고 같은 승인을
다시 쓰지 않습니다. 관찰자 네임스페이스가 있으면 작업은 그 안의 Kubernetes `Lease`(10분, 만료되었을
때만 인수)도 잡아 두 호스트가 한 대상을 동시에 다루지 못합니다. 네임스페이스가 생기기 전에는 호스트
잠금만 적용되며 감사 기록에 `lock_scope`가 남습니다. 전송 방식은 제안에 고정된 방법을 따르며 대체하지 않습니다. `existing_host`와
`managed_host`는 kubeconfig로 `kubectl`을 실행하고, `run_command`는 `az aks command invoke`를
사용합니다(Azure RBAC만 필요하고 네트워크 경로는 필요 없습니다. Azure Policy가 command invoke를
막을 수 있습니다). `gitops`는 `export`로 자격 증명 없는 검토용 문서를 만듭니다.

효과가 생기기 전에 명령은 문서가 observer 전용 recipe(읽기 전용 `list`/`get` 동사와 Event 한정
`watch`, Secret 읽기 없음,
비특권, 호스트 네임스페이스 없음, 고정 이미지, 중지된 CronJob)와 같은지, `kube-system` UID가 맞는지,
네임스페이스를 이 설치 도구가 소유하는지 다시 확인합니다. 그다음 고정 field manager와 강제 충돌 없이
server-side apply로 적용하므로 다른 소유자는 보존됩니다. 네임스페이스가 없으면 restricted Pod Security
수준으로 먼저 만들고, 나머지는 dry-run을 거친 뒤 적용합니다. 자격 증명 Secret은 digest를 확인한 비공개
파일에서 메모리로 만들고 명령 출력은 기록하지 않습니다. 읽기 결과는 승인된 계획과 같아야 하며, 모호한
실패는 재시도하지 않고 알 수 없음 결과로 기록합니다. 2단계 감사 기록, 대상별 소유자 전용 잠금, 안정적인
멱등성 키가 적용을 보호합니다.

`verify`는 실제 설치가 승인된 계획과 같은지 확인한 뒤 설치된 CronJob을 smoke Job으로 한 번 실행하고
Job을 지웁니다. observer가 수락 또는 중복 전달을 기록했을 때만 `delivered`로 보고하며, 그렇지 않으면
`image_pull_failed`(클러스터에 이미지 레지스트리 pull 권한 부여), `job_failed`(observer 오류 유형 포함),
`completed_without_delivery`, `not_finished`로 구분합니다. 전달은 observer 자신의 보고이며 관측이 아니므로
독립 확인은 계속 `wait-observed`가 맡습니다. `recover`는 observer를 중지하고 Job을 지운 뒤 짧은 Pod로 스풀
데이터베이스 이름을 `*.retired-<시각>`으로 바꾸어, 게이트웨이 초기화나 등록 버전 변경 뒤에도 증거를 지우지
않고 새 스트림을 시작하게 합니다. 먼저 게이트웨이에서 등록과 스트림을 바꾼 다음 `recover`, 일치하는 자료로
`apply`, `activate`, `verify` 순서로 실행합니다.

적용 후 CronJob은 중지된 상태로 남습니다. `activate`는 실제 설치가 승인된 계획과 같을 때만 재개합니다.
`activate`와 `deactivate`는 별도 field manager로 `spec.suspend`만 바꾸고 그 한 필드만 강제하므로, 중지가
다른 소유자를 기다리지 않고 부분 적용이 설치 manager의 필드를 지우지도 않습니다. `deactivate`는 중지 조건이며
대상에 묶인 승인만 필요합니다. 활성화된 상태에서 다시 적용하면 `deactivate`를 실행할 때까지 필드 충돌로 거부됩니다.
이어서 `wait-observed`가 기존 인증된 스냅샷 수신함을 읽으며, 게이트웨이가 새 스냅샷을 승인한 뒤에만
운영 성공으로 판단합니다. `rollback`은 이 observer의 레이블이 붙은 리소스만 역순으로 삭제하고
네임스페이스는 유지합니다. `uninstall`은 별도로 승인하는 작업으로, 같은 삭제를 한 뒤 이 설치 도구가 레이블을 붙인
네임스페이스이고 종료 중인 객체, 기본 `default` ServiceAccount, `kube-root-ca.crt` 외에 아무것도 남지 않았을 때만
네임스페이스를 삭제합니다. 그렇지 않으면 네임스페이스를 유지하고 막는 대상을 알려 줍니다. 네임스페이스를 지우면
볼륨 클레임과, reclaim 정책이 `Delete`일 때 볼륨도 함께 삭제됩니다. 활성화된 observer에 변경되었거나 반복된 계획을
적용하는 것은 `deactivate`를 실행할 때까지 거부되므로 업그레이드는 `deactivate`, 새 계획 `apply`, 읽기 확인,
`verify` 순서입니다. 로컬 잠금은 한 호스트 안에서만 직렬화하며, 다른 호스트의 동시 작업은
server-side 충돌에 의존합니다.

### Console에서 설치

Owner가 Console에서 계획을 승인하고 Console이 관찰자를 설치하게 할 수도 있습니다. 이때 Console은 자신의 Azure 로그인으로
Azure를 바꿉니다. 이 경로는 Thor와 [격리 실행기](../agents/agent-pantheon-ko.md)를 **거치지 않으며**, 옵션을 고른 사람이 직접
승인할 수 있습니다. 격리 실행기에는 이 작업에 필요한 도구(`az`, `terraform`)가 없습니다. 다음 규칙을 적용합니다.

- 시작하기 전에 Console이 계획과 승인을 저장합니다. 저장하지 못하면 아무것도 시작하지 않습니다.
- 무언가를 바꿀 수 있는 단계는 네 가지입니다. 클러스터가 이미지를 받게 하는 역할 할당, 중지된 클러스터 시작, 지원 Azure 리소스,
  클러스터 안의 관찰자입니다. Console은 단계마다 먼저 긴급 정지와 읽기 전용 런타임 정책을 확인합니다. 읽지 못하면 아무것도
  바꾸지 않습니다.
- Console은 이런 단계마다 시작 전에 기록을 저장하고, 끝난 뒤에 완성합니다(`aks-observer-change:v1:`로 시작하는 `state_kv` 키).
  상태가 `started`인 기록은 결과를 아무도 모른다는 뜻입니다.

이 경로에는 자동 되돌리기가 없습니다.

## Gateway 배포

Gateway는 승인된 관찰자 recipe가 아니라 일반적인 제한 워크로드입니다. Kubernetes API 권한이
필요 없으므로 recipe에 RBAC 객체가 없습니다. 토큰이 없는 ServiceAccount, 읽기 전용 루트 파일
시스템을 쓰는 non-root Deployment, Service, NetworkPolicy로 구성됩니다.
`render_gateway_installation`은 클러스터를 건드리지 않고 이를 렌더링합니다. 관찰자와 같은
digest 고정 material 번들을 쓰며, 서버 인증서와 키는 번들의 `client.pem`과 `client.key`입니다.
상태 저장소 DSN은 값이 아니라 Secret 참조이고, gateway는 배포 venue가 아니면 loopback 데이터베이스만
허용하므로 컨테이너가 deployed venue를 설정합니다.

노출 방식은 관측된 네트워크 토폴로지를 따르며 공개 주소를 열지 않습니다. 두 방식 모두 내부 로드
밸런서 주소를 씁니다.

| 관측된 토폴로지 | 노출 방식 | 사유 |
|----------------|-----------|------|
| 관찰자와 gateway가 같은 네트워크 | 내부 로드 밸런서 | `same_network` |
| 네트워크가 피어링됨(`Connected`) | 내부 로드 밸런서 | `peered` |
| 주소 공간이 겹치지 않고 아직 피어링 전 | 내부 로드 밸런서, 피어링 필요 | `peering_possible` |
| 주소 공간이 겹침 | Private Link 서비스 | `address_overlap` |
| 관찰자 네트워크를 읽을 수 없음 | Private Link 서비스 | `observer_network_unreadable` |

Private Link는 네트워크 사이의 경로가 필요 없으므로 피어링이 불가능하거나 관찰자 네트워크를 읽을 수
없을 때(예: 다른 테넌트) 답이 됩니다. 잘못되었거나 알 수 없는 접두사는 서로 겹치지 않는다고 보지 않고
겹치는 것으로 취급합니다. 렌더러는 결정과 다른 노출 방식을 거부하며, Private Link 서비스에는 NAT
서브넷과 자동 승인할 구독이 필요합니다.

인그레스는 원격 네트워크에는 주소 블록을, 같은 클러스터의 관찰자에는 네임스페이스와 레이블 피어를
허용합니다. 정책 엔진은 Pod 주소를 주소 블록으로 매칭하지 않기 때문입니다. 관찰자의 origin, 송신
규칙, gateway가 일치하도록 Service 포트는 Pod 포트와 같습니다. 클러스터 안의 상태 저장소도 같은
방식으로 선택합니다. 이 recipe는 네임스페이스, Secret, 데이터베이스, 스키마를 만들지 않습니다.

## 승인된 운영 작업

읽기 작업과 관리 리소스 변경은 스키마와 대기열을 분리합니다. 읽기 작업에도 범위, 기한,
감사, 민감 정보 제거를 적용합니다. 변경에는 중단 조건, 검증된 복구, 영향 범위, 성공한 dry-run,
논리 대상 잠금, 안정적인 멱등성 키, 실행 전후 감사라는 기존 7개 안전장치를 유지합니다.
성공을 보고하려면 독립 관측이 필요합니다.

클러스터 실행기는 Thor가 담당하는 전달 어댑터이며 별도 권한 부여자가 아닙니다.
실행 직전에 신뢰할 수 있는 실행 묶음을 조회하고 재검증합니다. 승인 누락, 철회된 신원,
만료된 작업, 오래된 대상 버전, 감사 또는 복구 부재, 잠금 연속성 불명은 실행을 차단합니다.
새 기능은 별도 승격 전까지 변경을 적용하지 않는 shadow 상태로 유지합니다.

최소 한 번 전달은 부수 효과가 정확히 한 번 발생한다는 보장이 아닙니다. 영속적인 작업 점유로
동시 실행을 방지하고, 진행 중 점유가 만료되면 결과를 알 수 없음으로 기록해 상태를 재확인합니다.
공급자 성공 후 수신 확인이 유실되어도 무조건 재실행하지 않습니다. 로컬 기록만으로 Saga의
공식 감사나 현재 유효한 승인을 대체하지 않습니다.

## 선택적 네트워크 분리

네트워크 분리는 별도로 등록하는 변경 기능이며 private 클러스터 관측의 전제 조건이 아닙니다.
어댑터를 선택하기 전에 기존 CNI, OS, 정책 API 지원, GitOps 관리 주체, 버전 제약을 확인합니다.
Illumio를 이미 사용한다면 기존 정책 관리 주체를 유지하고 같은 호스트 방화벽 규칙을 중복 관리하지 않습니다.

정책 분석은 양방향 Kubernetes NetworkPolicy의 허용 규칙 합집합 의미를 보존합니다.
알 수 없는 선택자, namespace 메타데이터 누락, 호스트 네트워크, NAT 불확실성, 미지원 포트,
불완전한 정책 인벤토리, 오래된 통신 자료는 알 수 없음으로 처리합니다. 관측된 연결이나
사용자가 변경할 수 있는 라벨로 정책 후보의 권한을 넓힐 수 없습니다.

미리 보기는 분석만 수행합니다. 서버 측 dry-run은 승인 처리를 확인하며 실제 연결을 검증하지 않습니다.
정책 적용에는 고정된 영향 대상, 승인된 기능, 기존 관리 주체, 검증된 복구 계획, 독립 Observer의
허용 및 차단 검사가 필요합니다. 정책 수신, Kubernetes 수락, 대상별 적용, 실제 연결은 별도 기록입니다.
DNS, 인증, API, 게이트웨이, 감사, 복구 의존성은 명시적인 허용 목록이며 포트 443 전체 예외가 아닙니다.
초기 적용은 선택된 namespace 하나로 제한합니다.

shadow로 시작하는 `remediate.kubernetes-network-policy` ActionType은 이 계약을 `snapshot_restore`
롤백 계획(`SegmentationRollbackPlan`)에 연결합니다. 새 `NetworkPolicy`를 만들 때는
`delete_created_policy`를, 기존 `fdai-segmentation` 소유 정책을 수정할 때는 `restore_prior_policy`를
사용하며 외부 소유 정책은 거부합니다. `inspect_aks_policy_engine`은 클러스터의 ARM `networkProfile`을
평가해 `PolicyEngineCapabilityFact`를 생성하며, Azure CNI에 정책 엔진이 없으면 `NetworkPolicy`가
무효이므로 클러스터를 거부(`policy_engine_missing`)합니다. `ManagementDependencyAllowlist`와
`render_segmentation_network_policy`는 관찰자의 DNS(`kube-dns`와 `dns_cidrs`), Kubernetes
API(`api_cidrs`), 커넥터 게이트웨이(`gateway_cidrs` 또는 `gateway_peer`) 송신 규칙을 항상 포함하고
검증해 자기 잠금을 막습니다. `render_executor_installation`과 `verify_executor_documents`는 단일 대상
네임스페이스에 네임스페이스 한정 `Role`과 `RoleBinding`(`networkpolicies`와 `leases`만 허용하고
`ClusterRole`이나 `Secret`/`ConfigMap` 읽기는 없음)을 가진 클러스터 실행기를 렌더링하며 `shadow`
모드에서는 `replicas: 0`을 유지합니다. `render_segmentation_probe_job`은 셸 문자열이나 토큰 없이 제한된
TCP probe `Job`을 렌더링하고, `evaluate_segmentation_scenario`는 `assess_policy_flow` 예측과 독립적인
양성·음성 probe 관측을 비교해 `agreement_rate == 1.0`과 정책 우회 0건을 요구합니다.

## 장애와 수명 주기

게이트웨이 연결이 끊기면 저장 한도 내에서 관측을 계속할 수 있지만 신규 변경은 중단합니다.
기존 승인 네트워크 정책은 유지합니다. 정책 만료를 삭제나 전체 통신 허용으로 해석하지 않습니다.
재연결 시 실행 전에 등록과 대기 작업을 재검증하며 만료된 권한으로 작업하지 않습니다.
중단과 복구는 승인된 작업 계약을 따릅니다.

클러스터 전체가 중단되면 내부 관측과 실행도 중단됩니다. Azure 관리 계층 상태, 클러스터 기동,
접근 가능한 외부 복구 위치는 커넥터 밖에 유지합니다. 외부 연결, DNS, 인증 엔드포인트,
이미지 배포, 최초 설치에는 승인된 네트워크 및 배포 경로가 필요합니다.
이 설계가 private 연결의 필요성을 완전히 없애지는 않습니다.

설치와 제거도 통제된 작업입니다. 이미지는 해시로 고정하고 가능한 경우 비루트로 실행하며
최소 Kubernetes RBAC를 사용합니다. 게이트웨이와 워커는 지원 계약 버전을 확인합니다.
순차 업데이트, 중복 복제본, 재시작 복구, 철회, 제거를 집중 검증하며 제거 작업이 애플리케이션의
보호 정책을 묵시적으로 삭제하지 않습니다.

## 구현과 완료 기준

| 단계 | 필수 근거 |
|------|-----------|
| C1 계약 | 범위, 최신성, 재전송, 개인정보 보호, 무권한 검증. |
| C2 관측 | 영속 역방향 수집, 인증된 수신, 인벤토리 반영, 단절 복구. |
| C3 운영 | 기존 안전장치 실행기 연동, 권한 거부, 중복 실행, 결과 불명 검증. |
| C4 정책 분석 | 유효 정책 합집합, 선택자 변경, 기존 관리자 충돌, 미지원 소스 검증. |
| C5 제한 적용 | 등록된 shadow ActionType, 복구, 독립 허용/차단 검사, 승격 근거. |
| C6 운영 준비 | 설치, 갱신, 철회, 복구, 제거, 정확한 private 클러스터 재확인. |

구현 후 최소 10회의 비평을 기록합니다. 각 회차는 범위, 실제 발견 사항, 처리 결과, 집중 검증을
기록하며 문제가 없었던 회차도 사실대로 남깁니다. Medium 이상 미해결 문제는 완료를 차단합니다.
비평 후 직접 검증하고, 결함이 발견되면 수정한 뒤 다시 최소 10회를 수행하고 직접 검증을 반복합니다.
단위 테스트나 합성 근거는 private 클러스터 준비 상태를 대신하지 않습니다.

## 관련 문서

| 알아볼 내용 | 문서 |
|-------------|------|
| 구현과 남은 작업 | [구현 원장](../../roadmap-implementation/architecture/aks-outbound-connector.md) |
| 기존 근거 계약 | [AKS 진단 근거 계층](aks-diagnostic-evidence-plane-ko.md) |
| 권한과 효과 검증 | [FDAI 헌법](fdai-constitution-ko.md) |
| 컨테이너 정책 구조 | [Illumio 컨테이너 가이드](https://product-docs-repo.illumio.com/Tech-Docs/Containers/PDF/Illumio_Core_for_Kubernetes.pdf) |
| 기본 정책 의미 | [Kubernetes NetworkPolicy](https://kubernetes.io/docs/concepts/services-networking/network-policies/) |
| AKS 정책 지원 | [Azure CNI powered by Cilium](https://learn.microsoft.com/en-us/azure/aks/azure-cni-powered-by-cilium) |
