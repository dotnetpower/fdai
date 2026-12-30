---
title: 외부 공격표면 관리(EASM) 통합 아키텍처
translation_of: external-attack-surface-management.md
translation_source_sha: d031c7ed81eddaace56bb79c3ab1d75a3effa8af
translation_revised: 2026-12-24
---

# 외부 공격표면 관리(EASM) 통합 아키텍처

이 문서는 FDAI의 기존 내부 관점(Inside-Out) 클라우드 컨트롤 플레인에 외부 관점(Outside-In)의
외부 공격표면 관리(EASM) 기능을 통합하는 방법을 정의합니다. 고객 환경에 설치하는 탐지기와
전 세계 인터넷 전수 조사(Census) 플랫폼 사이의 아키텍처 경계를 명확히 구분하고, 2계층 하이브리드
탐지 모델과 통제된 컨트롤 루프 연계 방식을 제시합니다.

> **범위:** 외부 탐지는 공개 메타데이터를 읽고, 사전 인가 게이트를 통과한 대상에 대해서만
> 범위가 제한된 읽기 전용 관측을 수행합니다. 미인가 제3자 스캔, 취약점 악용, 계정 인증 시도,
> 전체 IPv4 전수 스캔은 지원하지 않습니다. 모든 예시는 `example.com` 같은 합성 도메인을 사용합니다.

> **상태:** 내부 관점 멀티구독 실시간 탐지, 실시간 CISA KEV 및 MSRC 피드 동기화, 3단계 노출 위험
> 분류, 승인 기반 조치 액션은 구현되었습니다. 외부 관점 시드(Seed) 기반 탐지 엔진, BYOK(Bring
> Your Own Key) 외부 EASM 어댑터, 내부/외부 인벤토리 자동 대조 엔진은 계획 단계입니다.
> [구현 원장](../../roadmap-implementation/operations/external-attack-surface-management.md)을 참조하세요.

> **권한 경계:** 외부 탐지는 Heimdall의 관측 경계 아래에서 실행 권한이 없는 `Finding` 레코드만
> 생성합니다. 점검 결과는 변경 권한을 부여하지 않으며, 모든 차단 및 조치 작업은 Forseti,
> 담당자 승인(human-in-the-loop, HIL), 격리된 실행기(Executor)와 독립적인 효과 검증을 거칩니다.

## 설계 개요

FDAI는 이미 Azure Resource Graph(ARG)와 변경 델타를 통해 50개 이상의 Azure 구독을 내부에서
실시간에 가깝게 관측합니다. 외부 EASM은 시드 도메인, IP 대역, 인증서, 선택적 외부 전수 조사 API를
통해 공격자가 외부에서 바라보는 시야를 더합니다. 두 시야를 대조하면 관리되지 않는 Shadow IT를
정확히 식별하고, 발견된 노출을 승인 기반 조치 루프와 바로 연결할 수 있습니다.

![설계 개요. 주요 단계는 인가된 시드 (도메인, IP 대역, ASN), 1계층: 내장 Pure-Rust 패시브 OSINT + 읽기 전용 프로브, 2계층: 선택적 BYOK EASM API (Defender EASM, Censys, Shodan, Criminal IP), 내부(Inside-Out) x 외부(Outside-In) 대조 엔진, Azure ARG 멀티구독 인벤토리 (내부 관점), 3단계 분류기 (확정 CVE/KEV vs 노출 및 연계 위험 vs 사전 점검 신호), FDAI 컨트롤 루프 (T0/T1/T2 -> 안전성 검토 -> 담당자 승인 -> 실행기 -> 재검증)입니다.](../../diagrams/generated/fdai-roadmap-operations-external-attack-surface-management-01.ko.svg)

예: 운영자가 `example.com`을 인가된 시드 도메인으로 등록합니다. 패시브 Certificate
Transparency(CT) 로그에서 Azure ARG 구독 목록에는 없는 공인 IP에 연결된
`legacy-vpn.example.com`이 발견됩니다. FDAI는 이를 미관리 Shadow IT로 분류하고, 배너 정보를
CISA KEV와 대조해 콘솔에 우선순위 점검 결과를 표시한 뒤, 승인된 네트워크 제한 작업을 격리된
실행기로 전달합니다.

## 내부 관점(Inside-Out)과 외부 관점(Outside-In)의 기능 경계

FDAI의 현재 내부 관점 컨트롤 플레인을 전용 외부 EASM 플랫폼(Microsoft Defender EASM, Censys
ASM, Palo Alto Cortex Xpanse, Criminal IP ASM 등)과 비교하면, 각 방식의 강점과 두 시야를 결합해야
하는 이유가 분명해집니다.

| 기능 영역 | 전용 EASM (외부 관점) | 현재 FDAI (내부 관점) | 통합 후 FDAI 목표 |
|---|---|---|---|
| **탐지 기점** | 시드 도메인, IP 대역, ASN, WHOIS, CT 로그, 전역 크롤링 | 멀티구독 Azure ARG 및 `resourcechanges` 델타 | 시드 기반 외부 탐지와 Azure ARG의 상시 자동 대조 |
| **Shadow IT 가시성** | 방치 도메인, 자회사, 미등록 클라우드 자산 발견에 강함 | 등록된 구독과 연결된 코드 저장소로 범위 한정 | 외부 공개 자산과 등록 클라우드 인벤토리의 정확한 차분 식별 |
| **내부 맥락** | IAM 역할, RBAC, 사설 서브넷, Entra 조건부 액세스 미확인 | 전체 RBAC, NSG, Private Link, Entra 로그인 및 코드-클라우드 그래프 보유 | 외부 진입점과 내부 영향 범위(blast radius) 직접 연결 |
| **취약점 근거** | 배너 기반 CVE/KEV 추정(OS 백포트 오탐 가능성 존재) | 실시간 CISA KEV + MSRC SUG v2.0 + 코드/패키지/클라우드 확정 | 배너 기반 사전 점검 신호와 클라우드/패키지 확정 CVE 엄격 분리 |
| **조치 루프** | 경보, 대시보드, CSV 내보내기, 수동 티켓 발행 | 7대 안전장치와 효과 검증을 갖춘 통제된 `ActionType` 카탈로그 | 노출 탐지부터 승인 기반 차단, 차단 후 재검증까지 폐루프 완결 |

## 고객 설치형 FDAI에 전체 IPv4 전수 스캐너를 내장하지 않는 이유

전체 공인 IPv4 주소 공간(`1.0.0.0-255.255.255.255`, 라우팅 가능 주소 약 37억 개)을 직접 스캔해
전수 데이터를 구축하는 기능을 일반 보안 솔루션의 기본 기능으로 오해하기 쉽습니다. 실제로는 전역
스캐너 클러스터, 남용 대응(Abuse) 조직, 대용량 이력 데이터 레이크를 운영하는 소수의 중앙 집중형
SaaS 인텔리전스 벤더(Censys, Shodan, Microsoft Defender EASM, Cortex Xpanse, Criminal IP 등)만
이 방식을 수행합니다.

고객 환경에 배포되는 FDAI 내부에 전체 IPv4 전수 스캐너를 직접 넣는 방식은 다음 네 가지 이유로
허용되지 않습니다.

- **클라우드 이용 약관 및 법적 위험:** Azure VM이나 Container Apps에서 소유하지 않은 제3자 IP
  대역을 스캔하면 Azure 모의해킹 규칙(Penetration Testing Rules of Engagement) 위반으로 계정 차단
  및 정보통신망법 등 법적 분쟁을 유발합니다.
- **헌법적 권한 경계:** [FDAI 헌법](../architecture/fdai-constitution-ko.md)은 FDAI의 동작 범위를
  고객 소유이거나 명시적으로 인가된 스코프의 읽기 전용 관측과 통제된 작업으로 제한합니다. 경계가
  없는 인터넷 전역 스캔은 이 원칙을 벗어납니다.
- **인프라 비용과 운영 부담:** 37억 개 IP의 다중 포트를 상시 스캔하려면 전용 고대역폭 스캔 클러스터,
  페타바이트급 저장소, 남용 신고 대응 체계가 필요해 고객사 컨트롤 플레인 비용을 과도하게 키웁니다.
- **실무적 비효율:** 기업 운영팀에 필요한 것은 타사 IP가 아니라 *자사 자산과 변화*의 신속한 파악이며,
  이는 시드 기반 탐지와 선택적 외부 전수 조사 API 연동으로 훨씬 적은 비용에 달성할 수 있습니다.

## 2계층 하이브리드 탐지 아키텍처

FDAI는 비밀정보 미보관 원칙, 고객 비종속 패키징, 클라우드 공급자 중립(CSP-neutral) 계약을
유지하면서 외부 관점의 공백을 2계층 Pure-Rust 아키텍처로 해결합니다.

### 1계층: 내장 Pure-Rust 시드 기반 탐지 (기본 제공, 별도 외부 라이선스 불필요)

1계층은 인가된 조직 시드(루트 도메인, 검증된 IP CIDR, ASN)만을 사용해 FDAI의 읽기 전용 관측
평면에서 동작합니다.

1. **패시브 OSINT 수집 (대상 서버로 패킷을 전송하지 않음):**
   - Certificate Transparency(CT) 로그 조회를 통한 서브도메인 및 SAN 탐색
   - RDAP/WHOIS 등록 메타데이터, 만료 일정, EPP 도메인 잠금 상태코드 수집
   - BGP/ASN 프리픽스 조회 및 패시브 DNS 레코드 분석(`A`, `AAAA`, `CNAME`, `MX`, `TXT`, `NS`)
   - 미해결 CNAME 대상을 겨냥한 Dangling DNS 및 서브도메인 탈취 지문 확인
2. **소유권 검증 기반 읽기 전용 액티브 프로브:**
   - 대상이 인가 스코프 게이트(등록된 Azure 공인 IP / DNS Zone 일치, DNS TXT 소유권 검증, 또는
     운영자 승인 스코프 매니페스트 등록)를 통과한 경우에만 실행합니다.
   - 호스트별 엄격한 속도 제한 아래 TLS 핸드셰이크 검사(만료일, 인증서 체인, SAN, 프로토콜 버전,
     암호 스위트)와 읽기 전용 HTTP `HEAD`/`GET` 메타데이터 수집(상태코드, 리다이렉트, 보안 헤더,
     서버 배너, 파비콘 해시)을 수행합니다.

### 2계층: 선택적 BYOK 외부 EASM 커넥터 (전역 전수 조사 데이터 레이크 연계)

과거 글로벌 IPv4 전수 이력, 다크웹/OSINT 상관 분석, 대규모 자회사 그래프가 필요한 조직은 배포 비밀
저장소에 API 키를 설정해 기존 EASM 구독을 읽기 전용 어댑터로 연결합니다.

- **Microsoft Defender EASM** (Azure REST API, Log Analytics, CSV 내보내기 수집)
- **Censys ASM / Search API** (전역 호스트, 인증서, 위험 유형 피드)
- **Shodan API** (오픈 포트, 배너, ICS/IoT 메타데이터)
- **Criminal IP ASM / Asset API** (도메인, IP 평판, OSINT 노출 피드)

모든 커넥터는 동일한 FDAI 표준 온톨로지 레코드로 정규화되므로, 후속 위험 분류, 공격 경로 분석,
콘솔 화면 표시는 특정 벤더에 종속되지 않습니다.

## 대조, 용어 기준 및 콘솔 통합

### 내부 관점과 외부 관점의 자산 대조

외부에서 발견된 모든 호스트, IP, 인증서, 엔드포인트는 FDAI의 Azure 표준 인벤토리(`Public IP`,
`Application Gateway`, `Azure Front Door`, `App Service`, `Container Apps`, `DNS Zone`,
`Entra App Proxy`)와 대조해 네 가지 소유 상태 중 하나로 분류합니다.

| 소유 상태 | 정의 | 운영 처리 방식 |
|---|---|---|
| `managed_confirmed` | 외부 자산이 등록된 클라우드 리소스 및 소유자와 일치함 | 외부 노출과 내부 RBAC, NSG, 로그인 로그를 결합해 전체 맥락 제공 |
| `managed_drift` | 등록된 클라우드 리소스에 예상치 못한 포트, TLS 정책, 엔드포인트가 노출됨 | 즉시 설정 변경 점검 결과를 생성하고 통제된 네트워크/TLS 조치와 연결 |
| `unmanaged_shadow_it` | 인가된 시드 도메인이나 IP 대역에 속하지만 클라우드 인벤토리에 없음 | 높은 우선순위의 Shadow IT 점검 결과로 분류해 소유자 식별 및 차단 검토 요청 |
| `external_third_party` | 시드와 연결된 CNAME이나 SaaS 엔드포인트가 제3자 인프라에 호스팅됨 | Dangling CNAME 탈취, TLS 만료, 공급망 위험 모니터링만 수행 |

### 3단계 위험 분류와 용어 원칙

오탐 피로를 줄이고 감사 정확성을 유지하기 위해 외부 관측 결과는
`console_rs/src/repos/operations/vulnerability_risk.rs`의 기존 3단계 분류 모델에 매핑합니다.

- **확정 취약점 (`confirmed`):** 패키지, 클라우드, 정확한 버전 근거로 확인된 공식 CVE 또는 CISA
  KEV 일치 항목에만 엄격히 사용합니다.
- **노출 및 연계 위험 (`latent`):** 설정 오류, 관리자/VPN/DB 노출, 만료 인증서, Dangling DNS,
  Shadow IT처럼 영향 범위를 키우는 비-CVE 위험 항목을 담습니다.
- **사전 점검 신호 (`predictive`):** OS 백포트 여부를 확정할 수 없는 배너 기반 버전 의심이나
  추가 확인이 필요한 T2 시각/맥락 가설을 분리해 표기합니다.

### 콘솔 정보 구조(IA) 통합

외부 공격표면 기능은 최상위 좌측 메뉴를 새로 늘리지 않고 기존 FDAI 콘솔 도메인에 통합합니다.

- **운영 -> 취약점 및 노출 위험:** 내부/외부 통합 점검 결과, Shadow IT 태그, CISA KEV 우선순위 필터를
  표시합니다.
- **증적 -> 브라우저 증적 및 보고서:** 민감정보가 제거된 시각 프로브 수집 자료를 보관하고 HTML,
  Typst 벡터 PDF, XLSX 보고서를 내보냅니다.
- **운영 -> 승인 대기함 / 작업:** 공용 액세스 비활성화나 NSG 규칙 변경 같은 차단 작업을 2단계 감사와
  독립 재검증 아래 통제합니다.

## 거버넌스, 안전장치 및 단계적 도입

모든 외부 탐지 기능은 관찰 모드(shadow mode, 변경을 적용하지 않고 기록만 수행하는 모드)에서
시작하며 다음 세 가지 필수 가드레일을 적용합니다.

1. **인가 스코프 게이트:** 검증되지 않은 호스트에는 어떠한 액티브 HTTP, TLS, 브라우저 프로브도
   실행하지 않습니다. 인가 시드 등록과 예외 처리는 모두 변경 불가 운영 이력에 남깁니다.
2. **무자격증명 네트워크 격리:** 외부 프로브는 클라우드 Managed Identity 토큰 없이 실행되며,
   IMDS(`169.254.169.254`), 루프백(`127.0.0.0/8`), RFC1918 사설 대역, 로컬 파일 스킴 접근을
   차단합니다.
3. **규칙 우선 분리:** T0(규칙 기반 판단)과 T1(경량 유사 사례 재사용)이 파싱, 분류, KEV 매칭,
   자산 대조를 담당합니다. T2(근거 기반 LLM 추론)는 맥락 요약만 보조하며 미검증 신호를 확정 CVE로
   실제 적용으로 전환하거나 조치를 직접 실행하지 않습니다.

## 관련 문서

| 자세히 알아볼 내용 | 문서 |
|---|---|
| 12대 EASM 탐지 항목 전체 분류와 우선순위 매트릭스 | [easm-detection-taxonomy-ko.md](easm-detection-taxonomy-ko.md) |
| AI 자동화 공격 위협, 공격자 ROI 및 신원/노출 방어 전략 | [ai-offensive-exposure-defense-ko.md](ai-offensive-exposure-defense-ko.md) |
| 격리 화면 캡처, 로그인/VPN 프로브 및 보고서 자동화 | [easm-visual-probe-and-reporting-ko.md](easm-visual-probe-and-reporting-ko.md) |
| 구현 현황 및 남은 작업 원장 | [external-attack-surface-management.md (원장)](../../roadmap-implementation/operations/external-attack-surface-management.md) |
| 보안 경계, 신원 격리 및 안전 불변조건 | [security-and-identity-ko.md](../architecture/security-and-identity-ko.md) |
| FDAI 헌법 및 권한 경계 | [fdai-constitution-ko.md](../architecture/fdai-constitution-ko.md) |
