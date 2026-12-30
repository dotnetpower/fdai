---
title: AI 자동화 공격 위협, 공격자 ROI 및 노출-신원 방어 전략
translation_of: ai-offensive-exposure-defense.md
translation_source_sha: a8292249785d853d418caa6f8aad59187dcf84cd
translation_revised: 2026-12-15
---

# AI 자동화 공격 위협, 공격자 ROI 및 노출-신원 방어 전략

이 문서는 최신 위협 행위자가 상시 인터넷 포트 감시, 에이전트형 AI 공격 프레임워크, 그리고 로그인
공격과 패스워드 스프레이 중심의 투자 대비 수익률(ROI) 계산을 결합해 수 분 만에 기업 인프라를
침해하는 방식을 분석합니다. 이러한 공격 전술을 FDAI의 기존 탐지기와 대조하고, 방어 효과가 가장 큰
4대 고도화 과제를 정의합니다.

> **범위:** 이 문서는 FDAI의 방어적 탐지, 격리, 효과 검증 통제를 설계합니다. 익스플로잇 페이로드,
> 공격 도구 실행 지침, 특정 고객사의 침해 사고 데이터는 포함하지 않습니다.

> **상태:** NAT 프록시 오탐 억제를 포함한 IP 기준 패스워드 스프레이 탐지, MFA 피로 공격 탐지,
> 차단 후 돌파(Post-Denial Breakout) 탐지, 실시간 Azure `resourcechanges` 델타 경보, Entra
> 앱/서비스 주체 탈취 공격 경로(`AP-17`, `AP-18`)는 구현되었습니다. 분산 IP 순환 패스워드 스프레이
> 탐지, 5분 이내 노출 차단 루프, 승인 기반 Entra 신원 격리 `ActionType`은 계획 단계입니다.
> [구현 원장](../../roadmap-implementation/operations/ai-offensive-exposure-defense.md)을 참조하세요.

## 설계 개요

공격자는 더 이상 수동 정찰에 의존하지 않습니다. 자동화 스캐너가 새로 열린 포트를 5~60분 안에
색인화하며, 에이전트형 공격 프레임워크는 정찰, 고 ROI 표적 선별, 크리덴셜 공격, 클라우드 지속성
확보를 기계 속도로 연쇄 실행합니다. 자동화된 ROI 중심 공격에 맞서려면 주기적인 수동 점검 대신,
규칙 우선(T0: 규칙 기반 판단, T1: 경량 유사 사례 재사용) 실시간 탐지와 승인 기반 즉시 격리
루프로 대응 시간을 맞춰야 합니다.

예: 운영자가 테스트 VM의 TCP `3389` 포트를 열거나 MFA가 없는 스테이징 로그인 포털을 외부에
노출합니다. FDAI는 주간 보고서를 기다리지 않고 Azure `resourcechanges` 델타를 실시간으로 감지한
뒤, 해당 진입점으로 유입되는 분산 `50126` 로그인 실패를 상관 분석해 수 분 안에 승인 대기 차단
계획을 생성합니다.

## 실시간 공격자 정찰과 노출 후 침해 소요 시간

위협 행위자, 초기 침투 브로커(IAB), 자동화 봇넷은 공인 인터넷을 상시 스캔하거나 상용 스캔 색인을
실시간으로 소비합니다. 공개 위협 인텔리전스 보고서(Unit 42, GreyNoise, Microsoft Digital Defense
Report 등)가 보여 주는 방어 허용 시간은 매우 짧습니다.

| 노출 수명 주기 단계 | 업계 관측 소요 시간 | FDAI 방어 설계 시사점 |
|---|---|---|
| **신규 오픈 포트 최초 프로브** | 공인 IP 또는 NSG 개방 후 5~60분 이내 | 일간/주간 정기 스캔은 초기 침투를 놓치므로 실시간 변경 델타 감지가 필수입니다 |
| **자동 취약점 및 로그인 프로브** | 발견 후 수 분~수 시간 이내 | 노출된 VPN, 개발 포털, RDP/SSH 엔드포인트에 즉각 크리덴셜 및 N-day 시도가 유입됩니다 |
| **허니팟 및 미강화 자산 침해** | 대다수가 24시간 이내 침해 완료 | 검증된 롤백을 갖춘 5분 이내~1시간 이내 차단 루프가 필요합니다 |

## 에이전트형 AI 공격 프레임워크 (ARTEX 계열 위협 모델)

2026년 공개된 보안 공지(Storm-0940, Storm-3358 등 위협 그룹이 악용한 오픈소스 Go 및 멀티-LLM
에이전트 공격 프레임워크 ARTEX에 대한 Microsoft Security 및 FBI IC3 보고서 포함)는 AI가 공격자의
운영 비용을 어떻게 붕괴시키는지 보여 줍니다.

- **자율 공격표면 탐색:** 멀티 에이전트 루프가 시드 도메인을 입력받아 공개 메타데이터를 조회하고,
  로그인 페이지, SSL VPN 게이트웨이, Default 페이지, 구형 앱을 사람 분석가 없이 자동 분류해
  우선순위를 매깁니다.
- **병렬 크리덴셜 및 취약점 공격:** 고 ROI 진입점이 정해지면 자동화 워커가 저속 또는 IP 순환
  패스워드 스프레이를 실행하고 알려진 경계 장비 CVE(CISA KEV)를 시도하며, 유효 계정을 얻는 즉시
  내부로 이동합니다.
- **클라우드 신원 지속성 확보:** 초기 침투 후 공격자는 Microsoft Entra ID 애플리케이션과 서비스
  주체를 노려 비인가 시크릿이나 인증서를 주입(`AP-18`)함으로써 사용자 비밀번호 변경 이후에도 Graph
  API 접근 권한을 은밀히 유지합니다.

## 공격자 ROI 경제학: 로그인 공격과 패스워드 스프레이가 지배적인 이유

위협 행위자는 침해 성공 1건당 투입 비용으로 전략을 선택합니다. 제로데이 익스플로잇 개발이나 구매는
비용이 높고 소모적인 반면, 노출된 로그인 표면과 취약한 신원 관리를 노리는 편이 ROI가 압도적으로
높습니다.

| 공격 벡터 | 공격자 비용 | 탐지 우회 및 규모 | 공격자가 최우선으로 선택하는 이유 |
|---|---|---|---|
| **패스워드 스프레이 (저속 / IP 순환)** | 매우 낮음 (프록시 및 주거용 봇넷 자동화) | 계정 잠금 임계치와 단일 IP 속도 제한 우회 | Microsoft 텔레메트리 기준 초당 7,000건 이상 비밀번호 공격 중 약 97%가 패스워드 스프레이이며, 침해 계정의 99.9% 이상이 강력한 MFA 미적용 상태입니다 |
| **크리덴셜 스터핑 및 스틸러 로그** | 낮음 (타 사이트 유출 비밀번호 재사용) | 정상 로그인 트래픽에 자연스럽게 혼재 | 정상 인증 절차를 통해 경계 방화벽을 즉시 통과합니다 |
| **MFA 피로 공격 (승인 폭탄)** | 낮음 | 반복 인증 거부(`500121`)를 통한 사용자 피로 악용 | 숫자 일치나 FIDO2가 없으면 유효 비밀번호를 완전한 세션으로 전환합니다 |
| **외곽 및 Shadow IT 포털** | 낮음 (EASM형 자동 탐색) | 사내 조건부 액세스(CA)와 WAF 적용 대상에서 누락 | 개발/스테이징/구형 VPN 포털은 단일 인증을 허용하거나 패치가 지연된 경우가 많습니다 |
| **제로데이 익스플로잇 개발** | 매우 높음 | 노출 시 자산 소진 위험 큼 | 신원 공격과 N-day 경로가 막힌 고가치 표적에만 제한적으로 사용합니다 |

## 현재 FDAI의 방어 기반

FDAI는 이미 이 공격 연쇄의 주요 단계를 직접 차단하는 내부 관점 탐지 기능을 갖추고 있습니다.

- **Entra ID 로그인 행위 탐지기 (`crates/core/fdai-domain-core/src/subscription_security_shield/entra_signin_detector.rs`):**
  `SigninLogs`와 `AADServicePrincipalSignInLogs`를 분석하는 Pure-Rust T0 엔진으로 다음을 탐지합니다.
  - 기업 NAT 프록시 오탐 억제 로직이 적용된 단일 IP 기준 패스워드 스프레이(IP당 실패 계정 5개 이상)
  - 계정별 무차별 대입(실패 15회 이상), MFA 피로 공격(30분 내 `500121` 3회 이상), 차단 후 돌파(15분
    내 5회 이상 실패 후 성공), 물리적 이동 불가능 로그인(Haversine 거리 및 속도), `verifiedThreatActorIP`
    일치
- **Entra 공격 경로 카탈로그 (`config/subscription-security-attack-paths.json`):**
  `AP-17`(Entra 인증 우회 및 토큰 잔존)과 `AP-18`(Entra 앱/서비스 주체 크리덴셜 및 소유권 탈취)을
  포함해 ARTEX 기반 침투에서 관측된 지속성 확보 전술에 직접 대응합니다.
- **실시간 노출 변화 감시 (`services_rs/core-control-plane/src/azure_inventory_observer/delta_changes.rs`):**
  50개 이상 구독의 Azure `resourcechanges` 델타를 스트리밍해 퍼블릭 액세스, NSG 규칙, 네트워크 경계
  변경 시 즉시 관리자에게 알립니다.
- **확인된 공개 노출 (`services_rs/core-control-plane/src/azure_inventory_observer/public_exposure.rs`):**
  변경 기록에는 새 리소스의 설정값이 없으므로 FDAI는 변경 기록만으로 노출이라고 판단하지 않습니다.
  리소스를 전체 조회할 때마다 현재 규칙으로 판단하고, 이전 조회 이후 새로 열린 경우에만 알립니다.
  처음부터 열린 채 만든 리소스, 나중에 추가한 규칙, 열린 네트워크에 연결한 공용 IP가 모두
  해당합니다. 알림에는 규칙 이름과 그 규칙의 포트만 적습니다. 판단할 수 없으면 알리지 않고 다음
  조회에서 다시 판단합니다. 구독을 처음 조회할 때는 이미 열린 항목을 기록만 합니다. SQL 서버나
  Azure Cache for Redis처럼 Azure Resource Graph가 방화벽 규칙을 돌려주지 않는 서비스는 여기서
  노출이라고 알리지 않으며, 이런 서비스의 변경은 계속 알립니다.
- **실시간 악용 취약점 피드 (`console_rs/src/repos/governance/live_cve_feed.rs`):**
  엄격한 HTTPS 허용 목록과 SSRF 가드 아래 `CISA KEV`와 `MSRC SUG v2.0` 피드를 동기화합니다.

## 4대 고 ROI 방어 고도화 과제

ARTEX 계열 자동화 공격에 대한 잔여 공백을 메우기 위해 FDAI의 규칙 우선 아키텍처와 7대 실행
안전장치에 맞춘 네 가지 고도화 과제를 정의합니다.

### 1. 분산 IP 순환 패스워드 스프레이 탐지

- **현재 한계:** 현재 탐지는 단일 소스 IP 기준 다수 계정 실패(5개 이상)에 초점을 둡니다. 봇넷과
  주거용 프록시 기반 스프레이는 시도마다 IP를 바꿔 단일 IP 임계치를 피합니다.
- **고도화 방향:** `entra_signin_detector.rs`에 테넌트 전체 및 애플리케이션별 `50126`/`50053` 실패
  속도 기준선, ASN/User-Agent/장치 지문 클러스터링, 다중 IP 저속 상관 분석 구간을 추가합니다.

### 2. 5분 이내 노출 탐지-격리 폐루프

- **현재 한계:** 실시간 `resourcechanges` 델타가 경보를 띄우더라도 새로 열린 고위험 포트(`22`,
  `3389`, `1433`, `5432`, `6379`, `9200`)와 의도치 않은 퍼블릭 개방의 차단은 수동 분류를 거칩니다.
- **고도화 방향:** 확인된 공개 노출을 기존 통제 액션(`remediate.disable-public-access`,
  `remediate.restrict-network-access`, `ops.upsert-network-rule`)의 T0 차단 제안으로 직접 연결합니다.
  관찰 모드에서 시작하며, 명시적 사전 승인 권한 또는 신속한 담당자 승인(human-in-the-loop, HIL)과
  자동 사후 효과 검증을 지원합니다.

### 3. 통제된 Entra 신원 격리 `ActionType` 추가

- **현재 한계:** `AP-17`과 `AP-18`은 현재 `tool.file-security-followup` 후속 티켓으로만 연결됩니다.
- **고도화 방향:** FDAI 안전성 검토와 7대 안전장치(승인자/실행기 신원 분리, 논리 대상 잠금, 멱등성
  키, 드라이런, 중단 조건, 롤백, 2단계 감사) 아래 롤백 가능한 Entra 격리 `ActionType` 3종을
  등록합니다.
  - `remediate.revoke-entra-sessions`: 차단 후 돌파나 고위험 침해가 확인된 계정의 활성 리프레시 토큰
    즉시 철회
  - `remediate.remove-rogue-app-credential`: 비인가 신규 주입된 앱/서비스 주체 키 크리덴셜 제거(`AP-18`)
  - `remediate.block-ca-named-location`: 검증된 악성 스프레이 IP/CIDR 클러스터를 자동 만료 TTL이
    적용된 조건부 액세스 명명된 위치 차단 목록에 등록

### 4. 외곽 및 Shadow IT 포털과 신원 텔레메트리 상관 연결

- **현재 한계:** Azure ARG나 Entra 조건부 액세스 범위 밖의 독립 로그인/VPN 포털은 내부 로그인
  가시성에서 빠집니다.
- **고도화 방향:** [external-attack-surface-management-ko.md](external-attack-surface-management-ko.md)와
  [easm-visual-probe-and-reporting-ko.md](easm-visual-probe-and-reporting-ko.md)에서 발견된 외부
  로그인/VPN 포털을 Entra 조건부 액세스 적용 점검 및 패스워드 스프레이 탐지기와 직접 연결해 모든
  외부 포털의 SSO/MFA 적용 여부를 감사합니다.

## 관련 문서

| 자세히 알아볼 내용 | 문서 |
|---|---|
| 2계층 EASM 하이브리드 아키텍처와 자산 대조 | [external-attack-surface-management-ko.md](external-attack-surface-management-ko.md) |
| 12대 EASM 탐지 항목 전체 분류 | [easm-detection-taxonomy-ko.md](easm-detection-taxonomy-ko.md) |
| 격리 화면 캡처, 로그인/VPN 프로브 및 보고서 자동화 | [easm-visual-probe-and-reporting-ko.md](easm-visual-probe-and-reporting-ko.md) |
| 구현 현황 및 남은 작업 원장 | [ai-offensive-exposure-defense.md (원장)](../../roadmap-implementation/operations/ai-offensive-exposure-defense.md) |
| 관측, 이벤트 상관 분석 및 규칙 우선 탐지 | [observability-and-detection-ko.md](../rules-and-detection/observability-and-detection-ko.md) |
| 보안 경계 및 신원 분리 원칙 | [security-and-identity-ko.md](../architecture/security-and-identity-ko.md) |
