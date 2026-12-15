---
title: EASM 탐지 항목 분류 체계 및 FDAI 커버리지 매트릭스
translation_of: easm-detection-taxonomy.md
translation_source_sha: e58342f2c090eb86fdeea46a9c7fa00ff50a3b73
translation_revised: 2026-12-15
---

# EASM 탐지 항목 분류 체계 및 FDAI 커버리지 매트릭스

이 문서는 주요 외부 공격표면 관리(EASM) 플랫폼(Microsoft Defender EASM, Censys ASM, Palo Alto
Cortex Xpanse, Criminal IP ASM)의 탐지 체계를 12개 대분류와 세부 점검 항목으로 정리합니다. 각
영역을 FDAI의 탐지 계층, 용어 기준, 현재 지원 수준, 단계적 도입 우선순위에 매핑합니다.

> **범위:** 이 분류 체계는 FDAI가 무엇을 탐지하고 점검 결과를 어떻게 분류할지 정의합니다. 공식
> Common Vulnerabilities and Exposures(CVE)와 CISA Known Exploited Vulnerabilities(KEV) 확정
> 항목을 노출 위험 및 사전 점검 신호와 엄격히 구분하며, 능동적 악용이나 미인가 제3자 스캔은
> 허용하지 않습니다.

> **상태:** 클라우드 설정 오류, Azure 데이터 퍼블릭 노출, 실시간 CISA KEV/MSRC 피드, Entra ID
> 로그인 공격에 대한 내부 관점(Inside-Out) 탐지는 구현되었습니다. 12개 영역의 외부 관점(Outside-In)
> EASM 탐지기는 단계적 구현 대상으로 정의되어 있습니다.
> [구현 원장](../../roadmap-implementation/operations/easm-detection-taxonomy.md)을 참조하세요.

## 설계 개요

상용 EASM 플랫폼은 수천 개의 CVE 시그니처와 함께 400~700개 이상의 노출 및 설정 오류 규칙을
운영합니다. 이를 12개의 독립된 영역으로 구조화하면 FDAI는 반복 가능한 점검을 Pure-Rust 규칙
기반 계층(T0: 결정론적 규칙, T1: 경량 유사 사례 재사용)으로 처리하고, T2(근거 기반 LLM 추론)는
모호한 화면이나 맥락 해석에만 제한할 수 있습니다. 또한 내부 클라우드 텔레메트리와 외부 스캔 사이의
중복 경보를 제거합니다.

예: 노출된 `staging-db.example.com:5432` 자산이 발견되면 영역 1(미관리 Shadow IT 스테이징 호스트)과
영역 3(PostgreSQL 외부 노출)이 동시에 감지됩니다. FDAI는 두 신호를 하나의 표준 `Finding`으로
통합해 `P0` 우선순위를 부여하고 `remediate.disable-public-access` 조치와 연결합니다.

## 12대 EASM 탐지 항목 전체 목록

### 1. 자산 발견, Shadow IT 및 공격표면 변화

- **미관리 외부 자산(Shadow IT):** 조직 시드와 연결되지만 등록된 클라우드 인벤토리에 없는
  서브도메인, 호스트, 공인 IP, IP 대역, ASN
- **미관리 클라우드 리소스:** 모니터링 대상 구독이나 CSPM 범위 밖의 Azure, AWS, GCP에 생성된
  공개 자산
- **일일 인벤토리 변화(Drift):** 새로 열린 호스트, 포트, 인증서와 삭제되거나 비활성화된 자산
- **비운영 환경 외부 노출:** 운영 환경보다 MFA, WAF, 패치 통제가 약한 `dev`, `stg`, `test`,
  `qa`, `uat`, `old`, `backup` 서브도메인
- **호스팅 및 공급망 분산:** 다수 클라우드/ASN 분산 현황과 공개 웹 페이지에 포함된 제3자
  JavaScript, CDN, SaaS 종속성

### 2. 원격접속, 로그인 및 관리자 인터페이스 노출

> 이 영역은 ARTEX 계열 AI 자동화 공격에서 공격자 투자 대비 수익률(ROI)이 가장 높은 최우선
> 표적입니다.

- **로그인 및 인증 포털:** 평문 HTTP 로그인 폼, 취약 SSL 로그인 페이지, SSO 위임 없는 자체 ID/PW
  입력 폼, CAPTCHA/봇 방어 부재, 계정 열거 위험이 있는 자체 회원가입 및 비밀번호 찾기 경로
- **SSL VPN 및 원격접속 게이트웨이:** FortiGate, Ivanti(Pulse), Palo Alto GlobalProtect, Citrix
  NetScaler, Cisco AnyConnect, SonicWall, Check Point, OpenVPN, WireGuard, RD Web/AVD
- **원격 관리 프로토콜 직접 노출:** 인터넷에 개방된 RDP(`3389`), SSH(`22`), Telnet(`23`),
  VNC(`5900`), WinRM(`5985/5986`), Rlogin/Rsh, X11
- **IT 및 인프라 관리자 콘솔:** 방화벽/라우터/스위치 웹 관리 UI, IPMI/iDRAC/iLO/BMC, VMware
  vCenter/ESXi, Kubernetes API/Dashboard, Docker Daemon(`2375`), Tomcat Manager, Webmin,
  cPanel/Plesk, phpMyAdmin, Grafana, Kibana, Prometheus, Zabbix, SIEM/EDR/IAM 관리 포털

### 3. 데이터베이스, 스토리지, 파일시스템 및 내부 프로토콜 노출

- **데이터베이스 엔진 직접 노출:** MySQL(`3306`), PostgreSQL(`5432`), MSSQL(`1433`),
  Oracle(`1521`), MongoDB(`27017`), Redis(`6379`), Elasticsearch(`9200`), Memcached(`11211`),
  Cassandra, CouchDB, InfluxDB, ClickHouse
- **퍼블릭 클라우드 스토리지:** 공개 읽기 또는 쓰기가 허용된 Azure Blob Storage 컨테이너, AWS S3
  버킷, GCP Cloud Storage 버킷, 익명 접근 Container Registry
- **파일 공유 및 전송 프로토콜:** SMB(`445`), NFS/RPCbind(`111/2049`), NetBIOS(`137-139`), 평문
  또는 익명 FTP(`21`), TFTP(`69`), Rsync(`873`), AFP
- **내부 디렉터리, 네트워크 및 메시징 프로토콜:** LDAP/LDAPS(`389/636`), Active Directory/Kerberos(`88`),
  SNMP v1/v2c(`161`), BGP, SIP, Kafka, RabbitMQ, ActiveMQ, MQTT(`1883`), ZooKeeper(`2181`)
- **DDoS 증폭 벡터:** 오픈 DNS 리졸버, NTP `monlist`, Memcached UDP, SSDP, Chargen, 개방 SNMP 응답기

### 4. 개발 도구, CI/CD, API 및 Default/방치 페이지 노출

- **DevOps 및 협업 도구 노출:** Jenkins, GitLab, GitHub Enterprise, Bitbucket, Jira, Confluence,
  SonarQube, Nexus/Artifactory, ArgoCD, Harbor, Airflow, Jupyter Notebook
- **Default 초기 설치 페이지:** 미설정 IIS, Apache, Nginx, Tomcat, JBoss/WildFly, Spring Boot
  Whitelabel 오류 페이지, "It works!" 같은 방치 서버 징후
- **디렉터리 리스팅 및 민감 파일:** `Index of /`, `.git/`, `.svn/`, `.env`, `.DS_Store`,
  `phpinfo.php`, `web.config`, `*.bak`, `*.sql`, 공개 백업 아카이브
- **API 문서 및 디버그 엔드포인트:** 공개 Swagger/OpenAPI UI, GraphQL Playground/Introspection,
  Spring Boot Actuator(`/env`, `/heapdump`, `/mappings`), `/metrics`, `/debug/pprof`

### 5. 소프트웨어 취약점, CVE, CISA KEV 및 지원종료(EOL) 기술

- **CISA KEV 일치:** 실제 현장에서 악용이 확인된 취약점과 일치하는 외부 소프트웨어 및 경계 장비
- **High/Critical 소프트웨어 CVE:** 원격코드실행(RCE), 권한상승, 인증우회, SQLi/XSS/SSRF, DoS,
  암호화 결함. 정확한 버전 근거가 있는 확정 취약점과 버전 숨김 또는 백포트 불확실로 인한
  `Potential` 사전 점검 신호를 엄격히 분리
- **CWE Top 25 및 OWASP Top 10 매핑:** MITRE CWE Top 25 약점과 OWASP Top 10 웹 보안 위험(접근제어
  깨짐, 암호화 실패, 인젝션, 안전하지 않은 설계, 보안 설정 오류, 구버전 컴포넌트, 인증 실패, 무결성
  실패, 로깅 미흡, SSRF) 연계
- **지원종료(EOL) 및 구버전 스택:** 지원 종료된 OS/웹서버, PHP/Java/.NET/OpenSSL 런타임, CMS
  플러그인(WordPress, Drupal, Joomla, jQuery), 취약 SSH 빌드(Terrapin 등)

### 6. 웹 보안 설정, HTTP 헤더, 쿠키 및 프라이버시(GDPR)

- **HTTP 보안 헤더 누락 및 오설정:** `Strict-Transport-Security`(HSTS),
  `Content-Security-Policy`(CSP), `X-Frame-Options`, `X-Content-Type-Options`, `Referrer-Policy`,
  과도한 `CORS`(`*`)
- **쿠키 보안 및 프라이버시 기준:** `Secure`, `HttpOnly`, `SameSite` 속성 누락, GDPR 기준 동의 없는
  퍼스트/서드파티 추적 쿠키 발급
- **PII 입력 폼 전송 보안:** 개인정보(PII)를 수집하는 폼의 평문 HTTP 전송 또는 취약 SSL 인증서 사용
- **HTTP 위생 및 가용성 이상:** HTTP-to-HTTPS 자동 리다이렉트 누락, 위험 메서드(`PUT`, `DELETE`,
  `TRACE`) 허용, 과도한 `Server`/`X-Powered-By` 배너 노출, HTTP `451` 법적 차단, `5xx` 오류,
  브라우저 인증서 경고 페이지

### 7. SSL/TLS 인증서 및 암호화 설정

- **만료 수명 주기:** 이미 만료된 인증서와 만료 임박 인증서(30일, 60일, 90일 구간)
- **신뢰성 및 검증 오류:** 자체 서명(Self-signed) 인증서, 신뢰 불가 CA, CN/SAN 호스트명 불일치,
  불완전 인증서 체인, 폐지(Revoked) 인증서
- **취약 알고리즘 및 구형 프로토콜:** MD5/SHA-1 서명, 1024비트 이하 RSA 키, 지원 중단
  프로토콜(SSLv2, SSLv3, TLS 1.0, TLS 1.1), 취약 암호 스위트(RC4, 3DES, NULL, EXPORT,
  POODLE/BEAST/SWEET32/Heartbleed/ROBOT)
- **인증서 및 SSH 거버넌스:** 과도한 와일드카드 인증서(`*.example.com`), 조직명(`O`/`OU`) 불일치,
  SSHv1, 취약 SSH KEX/암호/MAC 알고리즘

### 8. 도메인 관리, DNS 및 이메일 인증 보안

- **도메인 수명 주기 및 관리 분산:** 만료 임박 도메인, 다수 등록기관(Registrar)/소유자 분산에 따른
  도메인 탈취 및 섀도잉 위험
- **EPP 도메인 잠금 코드 누락:** `clientTransferProhibited`, `clientUpdateProhibited`,
  `clientDeleteProhibited` 미설정
- **Dangling DNS 및 서브도메인 탈취:** 폐기된 클라우드 엔드포인트(Azure App Service, Traffic
  Manager, AWS S3, GitHub Pages, Heroku)를 여전히 가리키는 CNAME 또는 A 레코드
- **DNS 구성 오류:** Zone Transfer(`AXFR`) 허용, DNSSEC 미적용, Lame Delegation, 단일 네임서버 장애점,
  오픈 리졸버
- **이메일 스푸핑 방어 미흡:** SPF 누락 또는 `+all` 허용, DMARC 누락 또는 `p=none`, DKIM 누락,
  MTA-STS/BIMI 미적용, 오픈 SMTP 릴레이, 평문 메일 프로토콜
- **브랜드 사칭:** Typosquatting 및 유사 피싱 도메인

### 9. 정보 유출, 시크릿 및 크리덴셜 노출

- **API 키 및 클라우드 시크릿 노출:** 공개 웹 페이지, JavaScript 번들, 오설정 엔드포인트에 노출된
  클라우드 키/토큰(Azure Client/Tenant ID, GitLab/GitHub, Cloudflare, Terraform Cloud, PagerDuty,
  Stripe 키 등)
- **검색엔진 OSINT 인덱싱:** 공개 검색엔진에 색인된 내부 문서, 관리자 경로, 설정 파일
- **내부 정보 노출:** RFC1918 사설 IP, 내부 호스트명, 스택 트레이스, SQL 오류, 소스코드 주석
- **외부 크리덴셜 유출(2계층 위협 인텔리전스 피드):** 공개 침해 데이터나 스틸러 로그 피드에 등장한
  기업 도메인 계정

### 10. 클라우드 보안 설정 오류 (외부 및 하이브리드 관점)

- **과도한 네트워크 규칙:** 관리 포트나 데이터 포트에 대한 `0.0.0.0/0` 인바운드 허용
- **익명 클라우드 인터페이스:** 비인증 호출이 가능한 서버리스 함수, API 게이트웨이, 스토리지, PaaS
  관리 평면
- **텔레메트리 사각지대:** 퍼블릭 인바운드가 열려 있으나 클라우드 감사/플로우 로깅이 비활성화된 구성

### 11. 물리 장비, IoT 및 OT/ICS 노출

- **네트워크 경계 장비:** 인터넷에 노출된 라우터, 스위치, 방화벽, 로드밸런서, 무선 AP 관리 화면
- **사무 및 물리 장비:** 프린터, IP 카메라/CCTV/DVR, VoIP 단말, NAS 스토리지
- **OT/ICS 및 빌딩 제어:** 노출된 Modbus, BACnet, SCADA/HMI, PLC, Siemens S7, DNP3

### 12. IP 평판 및 침해 흔적(EoC)

- **IP/도메인 평판 악화:** 보유 IP가 DDoS, 봇넷, 스팸, 악성코드 유포, 피싱 블랙리스트에 등재된 상태
- **침해 흔적 지표:** 외부에서 관측되는 웹쉘, 암호화폐 채굴 스크립트, 웹사이트 변조, 결제 스키머
  (Magecart형 악성 JS), 오픈 프록시, C2 인프라 연계

## FDAI 커버리지 및 단계적 도입 우선순위 매트릭스

| 영역 | FDAI 3단계 분류 | 탐지 계층 | 현재 FDAI 상태 | 도입 우선순위 |
|---|---|---|---|---|
| 1. 자산 발견 및 Shadow IT | 노출 및 연계 위험 | T0/T1 | 내부 관점 구현; 외부 관점 계획 | **P0** |
| 2. 원격접속, 로그인 및 VPN | 노출 위험 + 사전 점검 신호 | T0/T1 + 선택적 T2 시각 | Entra 로그인 및 NSG 구현; 외부 프로브 계획 | **P0** |
| 3. DB, 스토리지 및 내부 프로토콜 | 노출 및 연계 위험 | T0 | Azure DB/Storage 점검 구현; 외부 포트 프로브 계획 | **P0** |
| 4. DevOps, API 및 Default 페이지 | 노출 위험 + 사전 점검 신호 | T0/T1 + 선택적 T2 시각 | 계획 | **P0** |
| 5. 소프트웨어 CVE, KEV 및 EOL | 확정(정확 일치) / 사전 점검(배너) | T0 | 실시간 CISA KEV + MSRC SUG v2.0 구현; 외부 배너 매칭 계획 | **P0** |
| 6. 웹 헤더, 쿠키 및 GDPR | 노출 위험 / 컴플라이언스 | T0 | 계획 | **P1** |
| 7. SSL/TLS 및 암호화 설정 | 노출 및 연계 위험 | T0 | Azure TLS 정책 점검 구현; 외부 액티브 TLS 프로브 계획 | **P1** |
| 8. 도메인, DNS 및 이메일 보안 | 노출 및 연계 위험 | T0 | 계획 | **P1** |
| 9. 시크릿 및 OSINT 유출 | 노출 위험 / 사전 점검 신호 | T0 + 2계층 API | 코드 저장소 시크릿 스캔 구현; 외부 웹/JS 프로브 계획 | **P1** |
| 10. 클라우드 설정 오류 | 노출 및 연계 위험 | T0 | 멀티구독 ARG 및 30개 공격 경로(`AP-01`..`AP-30`) 구현 | **P0 (운영 중)** |
| 11. 물리 장비, IoT 및 OT/ICS | 노출 및 연계 위험 | T0 + 2계층 API | 2계층 BYOK 전수 조사 커넥터로 계획 | **P2** |
| 12. IP 평판 및 침해 흔적 | 사전 점검 신호 / 확정 IoC | T0 + 2계층 API | Entra `verifiedThreatActorIP` 구현; 외부 평판 계획 | **P2** |

## 관련 문서

| 자세히 알아볼 내용 | 문서 |
|---|---|
| 2계층 EASM 하이브리드 아키텍처와 헌법적 경계 | [external-attack-surface-management-ko.md](external-attack-surface-management-ko.md) |
| AI 자동화 공격 위협, 공격자 ROI 및 방어 우선순위 | [ai-offensive-exposure-defense-ko.md](ai-offensive-exposure-defense-ko.md) |
| 격리 화면 캡처, 로그인/VPN 프로브 및 보고서 자동화 | [easm-visual-probe-and-reporting-ko.md](easm-visual-probe-and-reporting-ko.md) |
| 구현 현황 및 남은 작업 원장 | [easm-detection-taxonomy.md (원장)](../../roadmap-implementation/operations/easm-detection-taxonomy.md) |
| 코드 보안 점검 결과와 표준 심각도 모델 | [code-security-findings-ko.md](code-security-findings-ko.md) |
