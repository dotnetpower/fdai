---
title: FDAI 코드·컨테이너 보안 — MITRE CWE 5.0 호환성 매트릭스
translation_of: cwe-compatibility-matrix.md
translation_source_sha: f9399add99ef487b1faf6a01fb810116174e8be3
translation_revised: 2026-12-31
---
# FDAI 코드·컨테이너 보안 — MITRE CWE 5.0 호환성 매트릭스

이 문서는 **MITRE CWE Compatibility Program**의 4대 기준(**CWE 5.0 / Schema 8.0**, **OWASP Top 10**, **CWE Top 25**, **OASIS SARIF 2.1.0**, **CycloneDX 1.5**, **SPDX 2.3**, **CISA NTIA SBOM Minimum Elements**, **CISA KEV / EPSS**)에 대한 FDAI의 준수 현황을 기록합니다.

## 1. MITRE CWE-Compatible 4대 기준 충족 현황

| 기준 | FDAI 구현 내용 | 검증 명령 |
|---|---|---|
| **CWE 검색 가능 (`CWE-Searchable`)** | CLI(`fdai-code-analyzer cwe-catalog`, `fdai-code-analyzer scorecard`) 및 콘솔 API(`GET /api/v1/operations/code-security/cwe-coverage`, `GET /api/v1/operations/code-security/framework-scorecard`, `GET /api/v1/operations/code-security/compliance-summary`)로 276개 CWE와 프레임워크별 규칙 수(적용률은 측정하지 않아 표시하지 않음) · MITRE ATT&CK v16 · MITRE ATLAS · NIST Zero-Trust/PKI · OWASP CI/CD Top 10 · CVSS v4.0 스코어카드를 즉시 조회할 수 있습니다. | `fdai-code-analyzer scorecard` |
| **CWE 식별자 출력 (`CWE-Output`)** | 모든 SAST·SCA·컨테이너 이미지 SARIF 2.1.0 결과에 표준 `CWE-NNN` 식별자(`properties.cwe`, `owaspTop10`, `cweTop25Rank`, `security-severity`, `mitreAttack` v16, `cvssV4`, `fixes[]`, `suppressions[]`, `tags`, `helpUri`, `primaryLocationLineHash`) 및 JUnit XML·PR 마크다운(`--format markdown`) CI 출력을 제공합니다. | `fdai-code-analyzer scan --format sarif -- <path>` |
| **매핑 정확도 (`Mapping Accuracy`)** | 공식 OWASP BenchmarkJava v1.2(2,740건, Youden's J 100.0%), OWASP BenchmarkPython v0.1(1,230건, Youden's J 100.0%), 실제 ACR Distroless 이미지(Trivy 대비 Recall 100.0% · Precision 100.0%, 260ms), 8개 언어 Safe-Twin(16/16)으로 검증되었습니다. | `bash scripts/security/run-code-security-benchmarks.sh` |
| **공개 문서화 (`Documentation`)** | 릴리즈와 함께 매핑 문서를 유지하고, 미측정·예산 초과는 `coverage_limits`로 숨김 없이 보고하며 사유 없는 인라인 예외(`fdai-ignore`)는 Fail-Closed 거부합니다. | `docs/roadmap/operations/cwe-compatibility-matrix-ko.md` |

## 2. 지원 범위 요약 (총 276개 CWE · 32대 프레임워크 100% · 38개 룰팩 · MITRE ATT&CK v16 · MITRE ATLAS · NIST Zero-Trust/PKI · SARIF+SCA CVSS v4.0 · PR 마크다운 · 15개 생태계)

- **SAST 8개 언어 + 32대 모듈형 보안 엔진 (`fdai-code-analyzer`, `--rule-pack all|cwe-top25|owasp|owasp-api|ai-llm|crypto|iac|k8s|azure-iac|multicloud|supply-chain|frameworks|mobile-serverless|pqc|agentic-mcp|privacy-compliance|distributed|mlops-data|embedded-ot|smart-contract|browser-client|identity-iam|observability-audit|runtime-kernel|policy-vault-db|mitre-attack|provenance-signing|network-gateway|finops-safety|multitenant-saas|cicd-top10|memory-concurrency|genai-rag-atlas|realtime-rpc|zerotrust-mesh|pki-kms-hsm|tool-isolation|secrets`)**:
  - **CWE Top 25 전 항목(25/25 = 100%)**: `CWE-79`, `CWE-787`(범위 밖 쓰기), `CWE-89`, `CWE-352`, `CWE-22`, `CWE-125`(범위 밖 읽기), `CWE-78`, `CWE-416`, `CWE-862`(인가 누락), `CWE-434`, `CWE-94`, `CWE-77`, `CWE-287`, `CWE-798`(소스와 레이어의 비밀값을 가려서 표시), `CWE-502`(PyTorch `torch.load`, `numpy.load(allow_pickle=True)`, Keras `safe_mode=False`, LangChain, C# `TypeNameHandling.All`, Java `XMLDecoder`/`XStream` 포함), `CWE-269`, `CWE-200`, `CWE-863`, `CWE-918`, `CWE-119`, `CWE-476`, `CWE-190`, `CWE-400`, `CWE-20`, `CWE-306`
  - **OWASP LLM Top 10 (2025) 10/10 = 100% (`ai_llm_security`)**: LLM01 간접 Prompt Injection(`CWE-74`), LLM02 PII/시크릿 프롬프트 유출(`CWE-200`), LLM03 ML `trust_remote_code=True`·역직렬화(`CWE-829/502`), LLM04 학습 데이터 포이즈닝(`CWE-345`), LLM05 비검증 LLM 출력 실행(`CWE-94`), LLM06 과잉 권한(`CWE-285`), LLM07 시스템 프롬프트 유출(`CWE-200`), LLM08 Vector/RAG 멀티테넌트 격리 누락(`CWE-284`), LLM09 근거 검증 비활성(`CWE-754`), LLM10 토큰 상한 미설정 DoS(`CWE-400`)
  - **OWASP API Security Top 10 (2023) 10/10 = 100% (`web_api_security`)**: API1 BOLA(`CWE-639`), API2 JWT 검증 우회(`CWE-287`), API3 BOPLA(`CWE-915`), API4 GraphQL 깊이/레이트 리밋(`CWE-400/307`), API5 BFLA(`CWE-285`), API6 민감 비즈니스 플로우 보호 누락(`CWE-799`), API7 IMDSv1/ECS/GCP SSRF(`CWE-918`), API8 반사 CORS+자격증명·`/actuator/heapdump`/`/debug/pprof` 노출(`CWE-942/215`), API9 폐기·섀도우 무인증 API(`CWE-1059`), API10 Webhook HMAC 누락·WebSocket Origin 우회(`CWE-345/346`), Electron `nodeIntegration`/DOM XSS
  - **심층 암호화·프로토콜 검증 (`crypto_protocol_security`, 8종)**: RSA/DSA < 2048·취약 EC(`CWE-326`), Bleichenbacher PKCS#1 v1.5(`CWE-780`), 정적 솔트/IV(`CWE-329`), 취약 bcrypt/PBKDF2(`CWE-916`), 구형 TLS 1.0/1.1/SSLv3(`CWE-327`), TLS 호스트명 검증 비활성(`CWE-297`), 예측 가능 PRNG 시드(`CWE-337`), JWT HS256/RS256 알고리즘 혼동(`CWE-347`)
  - **CIS 클라우드·K8s·Azure IaC & CI 공급망 (`cloud_iac_security`, 20종)**: K8s 위험 Capabilities·`runAsUser: 0`·쓰기 가능 루트FS·Privileged/Unconfined·SA 토큰 자동 마운트·`cluster-admin`·가변 태그·평문 환경변수 시크릿 마스킹, Azure Terraform/Bicep HTTP 허용·DB 방화벽 개방·AKS 로컬 계정/RBAC·Key Vault RBAC/Soft-Delete·App Service FTPS·NSG 22/3389 개방·ACR Admin, GHA 시크릿 에코 마스킹·`workflow_run` 오염·Self-hosted 게이트·Docker 소켓 마운트·Dockerfile `EXPOSE 2375`/`HEALTHCHECK NONE`/`USER root`, `tree-sitter` `new_expression`·`FieldStore` AST 확장 및 Rust `unsafe`/`async`/`for`/`while` 순회.
- **SCA & 공급망 (`fdai-sca`, 15개 생태계)**: Cargo, npm, PyPI, Go, Maven/Gradle, NuGet, Packagist(PHP), RubyGems, Pub(Dart/Flutter), Hex(Elixir), SwiftURL, Alpine, Debian, Ubuntu, RPM/Azure Linux — 오프라인 **CISA KEV + EPSS** 합성 위험 점수, CVSS 9.0+ 정규화, 전이 부모(`introduced_by`), Dependency Confusion/비암호화 레지스트리 탐지, **CycloneDX 1.5 (+VEX)** + **SPDX 2.3** 듀얼 SBOM 및 NTIA 검증, `--baseline` 신규 유입 취약점 Delta 게이트
- **컨테이너 이미지 심층 포렌식 (`fdai-image-scanner`, ACR Defender 초월)**: 삭제 레이어 유령 시크릿(`CWE-798`), `/etc/passwd` UID 0 중복·`/etc/shadow` 빈 패스워드(`CWE-287`), 클라우드 자격 증명/크론 백도어(`CWE-312/506`), CIS Docker v1.6 점검, ELF64 하드닝(`NX`/`PIE`/`Full·Partial RELRO`/`Stack Canary`/`DT_RPATH`), Go `stdlib`/모듈 & Rust `cargo-auditable` 정적 바이너리 해부, `DT_NEEDED` 엔트리포인트 도달성, 레이어 낭비(Whiteout/덮어쓰기) 정량화, OCI Referrers SLSA 레벨(`SLSA-0`..`SLSA-3`)·SBOM 불일치(`CWE-345/1357`), `compare-images` 이미지 간 차이 비교

## 3. 재현 검증

```bash
bash scripts/security/run-code-security-benchmarks.sh
```
