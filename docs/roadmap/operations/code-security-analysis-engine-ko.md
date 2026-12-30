---
title: 코드 보안 분석 엔진
translation_of: code-security-analysis-engine.md
translation_source_sha: 0f87b63234c5999fd9d1854c12a37aed1ed24a37
translation_revised: 2026-10-15
---

# 코드 보안 분석 엔진

FDAI에는 자체 소스 코드 분석기가 있습니다. 값이 프로그램에 들어온 곳부터 해를 끼칠 수 있는 곳까지, 함수와 파일을 넘어서
따라갑니다. 이 문서는 분석기가 작동하는 방법과 결과의 의미를 설명합니다.

> **현재 상태(2026-12-27 확인):** 엔진은 Rust 프로그램 [`tools/fdai-code-analyzer`](../../../tools/fdai-code-analyzer)입니다. 이 문서가 여섯 패키지로
> 계획했던 Python 엔진을 대체했습니다. 그 엔진의 그래프 스키마, TypeScript, Java, C#용 컴파일러 도우미, shadow 증적은
> 없어졌습니다. 설계는 [Rust 기준으로 고치기 전 버전](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/operations/code-security-analysis-engine-ko.md)에 있습니다.
>
> **권한:** 분석기는 코드를 읽고 보고합니다. FDAI의 아무것도 바꾸지 않고, 아무것도 승인하지 않습니다.

## 설계 개요

| 단계 | 부분 | 하는 일 |
|------|------|---------|
| 1 | [`analyzer-frontends`](../../../tools/fdai-code-analyzer/crates/analyzer-frontends) | 소스를 읽고 호출, 대입 같은 사실을 뽑아냅니다 |
| 2 | [`analyzer-edb`](../../../tools/fdai-code-analyzer/crates/analyzer-edb) | 사실을 작은 형태로 저장하고 메모리 한도를 지켜봅니다 |
| 3 | [`analyzer-datalog-ifds`](../../../tools/fdai-code-analyzer/crates/analyzer-datalog-ifds) | 함수와 파일을 넘어 값을 따라갑니다 |
| 4 | [`analyzer-rules`](../../../tools/fdai-code-analyzer/crates/analyzer-rules) | 규칙이 있으며, 일어날 수 없는 경로를 제거합니다 |
| 5 | [`analyzer-sca`](../../../tools/fdai-code-analyzer/crates/analyzer-sca) | 라이브러리의 알려진 취약점과 라이선스를 확인합니다 |
| 6 | [`analyzer-image`](../../../tools/fdai-code-analyzer/crates/analyzer-image) | 컨테이너 이미지를 확인합니다 |
| 7 | [`analyzer-cli`](../../../tools/fdai-code-analyzer/crates/analyzer-cli) | 실행 프로그램입니다. SARIF 2.1.0을 출력합니다 |

별도의 작업 공간이므로 일반적인 FDAI 빌드에는 들어가지 않습니다. `make build-analyzer`로 빌드합니다.

## 현재 기준선과 미비점

| 기능 | 상태 |
|------|------|
| 함수와 파일을 넘는 값의 흐름 | 있음 |
| 라이브러리의 알려진 취약점, 라이선스, 구성 요소 목록 | 있음. OSV 데이터베이스의 로컬 사본을 사용합니다 |
| 컨테이너 이미지 | 있음 |
| Console에서 요청하거나 예약해서 사용 | 프로그램이 설치되어 있으면 가능 |
| CI의 풀 리퀘스트 검사 | 있음 |
| FDAI 컨테이너 이미지에 포함된 프로그램 | 없음. `deploy_rs/`의 Dockerfile이 복사하지 않으므로, 배포된 Console은 분석기 없이 스캔하고 스캔이 불완전하다고 표시합니다 |
| 다른 프로그램이 읽을 수 있는 저장된 그래프 | 없음 |

## 범위와 제외 사항

엔진은 소스 코드, 라이브러리, 구성 파일, 컨테이너 이미지에서 보안 문제를 찾습니다. 컴파일러가 아니며, 모든 버그를 찾지 못하고,
"발견 없음"은 안전하다는 증거가 아닙니다. 읽는 코드를 실행하지도 않습니다. 유일한 예외는
[코드 보안 스캔](code-security-scanning-ko.md#입증-레인선택)의 입증 레인이며, 별도의 명령입니다.

## 엔진 아키텍처

### 수집과 빌드 맥락

분석기는 폴더를 받습니다. 빌드, 컴파일러, 네트워크가 필요 없습니다. `--context-root`를 쓰면 큰 저장소의 폴더 하나를 검사하면서
다른 폴더에서 유형과 호출자를 알아낼 수 있습니다.

### 언어 프런트엔드

| 소스 | 읽는 방법 |
|------|-----------|
| Rust | `syn` 파서 |
| Python, TypeScript와 JavaScript, Java, C#, Go, C와 C++ | Tree-sitter 문법. 빌드에서 각각 뺄 수 있습니다 |
| 인프라 파일과 GitHub 워크플로 | 자체 추출기 |
| 컴파일된 Java, .NET, LLVM, SCIP 색인 파일 | 선택적인 추가 사실 |

Tree-sitter 문법은 텍스트의 구조를 알려 주며, 컴파일러처럼 정확한 유형을 알려 주지는 않습니다. 그래서 대상을 알 수 없는 호출이
남을 수 있습니다.

### 공통 코드 그래프

사실은 메모리에 있는 숫자 테이블에 들어 있습니다. 공개된 스키마나 고정된 버전이 없고, 실행이 끝나면 버립니다. `--cache` 옵션은
실행 사이에 사실을 보관합니다. Console은 이 옵션을 쓰지 않습니다.

### 분석 코어

엔진은 먼저 어떤 입력도 도달할 수 없는 부분을 버립니다. 그다음 함수마다 요약을 만들어 값을 따라가므로, 호출자마다 함수를 다시
분석하지 않습니다. 마지막 단계는 참이 될 수 없는 분기를 제거합니다. 메모리나 시간이 부족하면 엔진이 멈추고, 어떤 한도에
걸렸는지 알리며, 결과를 불완전한 것으로 처리합니다.

## 버전이 지정된 내부 계약

다른 프로그램과의 계약은 값의 경로를 `codeFlows`로 담은 SARIF 2.1.0뿐입니다. `--mad` 옵션은 YAML 파일에서 라이브러리의 추가
모델을 불러옵니다. [`default-mad.yml`](../../../tools/fdai-code-analyzer/rules/default-mad.yml)을 참고해 주십시오. 이전 계획에 있던 코드 그래프, 규칙, 경로
근거의 스키마는 없습니다.

## 표준과 라이선스 경계

- 약점에는 CWE 번호를 씁니다.
- 구성 요소 목록은 CycloneDX 또는 SPDX를 씁니다.
- 취약점은 OSV에서 가져오고, 공격에 쓰이는 약점은 CISA 목록에서 가져옵니다.
- 엔진에는 CodeQL의 코드나 규칙이 없습니다. 모델 파일은 쉽게 작성할 수 있도록 비슷한 형식을 씁니다.

[`analysis-components.yaml`](../../../rule-catalog/code-security/analysis-components.yaml)에는 아직 Python 엔진의 구성 요소가
있습니다.

## LLM 검토와 검증된 수정

분석에는 언어 모델이 참여하지 않습니다. `fix` 명령은 일부 규칙에 대해 간단한 수정을 작성하며, 터미널에서 일하는 개발자를 위한
기능입니다. Console은 이 명령을 호출하지 않고, FDAI는 그 결과를 커밋하지 않습니다. 수정을 확인하는 방법은
[코드 보안 점검 결과](code-security-findings-ko.md#결과-가져오기와-검증)를 참고해 주십시오.

## 언어별 분석 깊이

분석 깊이는 언어마다 다릅니다. Rust, Python, TypeScript와 JavaScript, Java, C#, Go, C와 C++에는 파서가 있습니다. Ruby, PHP, Bash
같은 스크립트는 완전한 파서 없이 텍스트 규칙으로 검사합니다. 언어마다 얼마나 깊이 봤는지는 알려 주지 않으므로, 드문 언어의 빈
결과를 좋은 소식으로 읽지 마십시오.

## 제공 패키지

이전 계획의 여섯 패키지는 Python 엔진과 함께 끝났습니다. 각 목표가 어떻게 됐는지는 다음과 같습니다.

### 패키지 0: 계약, 라이선스, 벤치마크 기준선

스키마는 없어졌습니다. 벤치마크는 있습니다. [측정과 실제 적용 전환](#측정과-실제-적용-전환)을 참고해 주십시오.

### 패키지 1: Python SQL 삽입 수직 시나리오

구현되어 있습니다. Rust가 Python 코드에서 웹 입력을 쿼리까지 따라갑니다.

### 패키지 2: TypeScript 동등 기능

Tree-sitter 문법으로 구현되어 있습니다. TypeScript 컴파일러는 쓰지 않습니다.

### 패키지 3: 정밀도와 증분 분석

일어날 수 없는 경로의 제거는 있습니다. 캐시는 명령줄에 있으며, 캐시를 쓴 실행과 전체 실행을 자동으로 비교하는 기능은 없습니다.

### 패키지 4: 제품 통합과 검증된 수정

Console은 점검 결과를 경로와 함께 보여 줍니다. 자동 수정은 구현되지 않았습니다.

### 패키지 5: 추가 언어

Java와 C#은 Tree-sitter 문법으로 구현되어 있습니다. Java나 C# 컴파일러는 쓰지 않습니다.

## 측정과 실제 적용 전환

[README](../../../README-ko.md)에는 OWASP Benchmark와 NIST Juliet 같은 공개 시험 모음의 결과가 있습니다.
`bash scripts/security/run-code-security-benchmarks.sh`와 `bash scripts/security/run-official-leaderboards.sh`로 다시 실행할 수
있으며, 두 번째 명령에는 시험 모음의 로컬 사본이 필요합니다.

숫자는 주의해서 읽어야 합니다.

- 규칙을 만든 사람들이 이 시험 모음을 알고 있었습니다. 100%에 가까운 결과는 규칙이 시험 모음에 맞는다는 뜻입니다. 실제 문제를
  얼마나 놓치는지는 알려 주지 않습니다.
- "unseen"과 "holdout"이라는 이름의 시험 모음은 분석기에 포함되어 있습니다. 다른 사람이 고른 프로젝트로 하는 시험을 대신하지
  못합니다.
- 새 규칙을 시험 모드에 두는 관문이 없습니다. 규칙은 포함된 빌드부터 바로 적용됩니다.

## 보안과 운영 통제

| 통제 | Console에서 쓰는 값 |
|------|---------------------|
| 저장소 전체의 메모리와 시간 | 1GB, 분석 30초, 120초 뒤에 중지 |
| 전체가 너무 클 때 폴더 하나의 메모리와 시간 | 3GB, 분석 60초, 90초 뒤에 중지 |
| 동시에 분석하는 폴더 | 3개 |
| 점검 결과 | 500개 |

스캔하는 코드는 신뢰하지 않으며, 엔진은 안전한 Rust로만 작성되어 있습니다. Console은 엔진을 자신의 사용자로 일반 프로세스처럼
실행합니다. 별도의 샌드박스는 없습니다.

## 결정이 필요한 사항

- FDAI 컨테이너 이미지에 분석기를 넣어야 할까요?
- 만든 사람들이 모르는 실제 프로젝트 중 무엇으로 놓친 문제를 측정할까요?
- 언어마다 얼마나 깊이 봤는지를 결과에 표시해야 할까요?

## 관련 문서

| 알아볼 내용 | 읽을 문서 |
|-------------|-----------|
| 제공 상태와 관찰 가능한 남은 작업 | [구현 원장](../../roadmap-implementation/operations/code-security-analysis-engine.md) |
| 기존 스캐너 격리와 검증 | [코드 보안 스캔](code-security-scanning-ko.md) |
| 정본 점검 결과, 심각도, 조치 팩 | [코드 보안 점검 결과](code-security-findings-ko.md) |
| 카탈로그 출처와 라이선스 처리 | [Rule Catalog 수집](../rules-and-detection/rule-catalog-collection-ko.md) |
| 모델 신뢰 및 데이터 경계 | [LLM 전략](../architecture/llm-strategy-ko.md) |
