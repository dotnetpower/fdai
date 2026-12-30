---
translation_of: package-assurance.md
translation_source_sha: 95787c9daacca57d6c4e53509eaaf536d46bd786
translation_revised: 2026-12-26
---

# 패키지 보증

> **배포 방식:** [헌법](fdai-constitution.md#article-1-purpose-and-scope)은 단일 명령 소스 배포, 서명된 오프라인 패키지, [Hub 관리형 수명 주기](../deployment/hub-managed-lifecycle-ko.md)라는 세 가지 설치 방식을 정의합니다. Hub 관리형 수명 주기는 설계만 되어 있고 아직 구현되지 않았습니다. 이 문서의 설치 관문 중 헌법에 없는 것은 대체되었으며 더 이상 적용되지 않습니다.

> **상태(2026-12-27):** 서명된 오프라인 패키지는 설계입니다. 패키지를 만들거나 설치하는 FDAI 프로그램이
> 없으며 `scripts/deployment/azure/fdai-up.sh`는 `--offline-kit`을 거부합니다. 이전의 서명된 Python
> wheel 패키지는 2026-12-08에 Python 코드와 함께 제거했습니다.

이 문서는 서명된 FDAI 오프라인 패키지의 최소 배포 계약을 정의합니다. 오프라인 패키지는 최소한의
로컬 도구로 설치할 수 있으며, 설치 전에 private key로 만든 detached Ed25519 signature 하나만
추가로 검증합니다.

> **범위:** 이 계약은 명령줄 도구의 릴리스 파일과 오프라인 배포 패키지를 다룹니다. Azure 신원,
> 데이터베이스 이행, 서비스 상태 및 배포 복구는 해당 배포 소유자가 관리합니다.
>
> **구현 원장:** 현재 제공 근거는
> [패키지 보증 구현 원장](../../roadmap-implementation/architecture/package-assurance.md)에서
> 추적합니다.

## 설계 개요

| 패키지 | 상태 | 무결성 |
|--------|------|--------|
| `fdaictl`과 `fdai-log` 바이너리 | [`cli-release.yml`](../../../.github/workflows/cli-release.yml)이 빌드하고 GitHub Release 자산으로 게시합니다 | 체크섬 목록 `SHA256SUMS.txt` 하나입니다. 이 목록에는 서명이 없습니다. |
| `fdai-log-win` 바이너리 | 같은 워크플로 | 체크섬 목록과 함께, 서명 단계가 성공하면 Windows Authenticode 서명이 붙습니다. 서명 여부는 릴리스 노트에 나옵니다. |
| 오프라인 배포 패키지 | 설계만 있음 | `SHA256SUMS`와 detached Ed25519 서명 `SHA256SUMS.sig` 하나 |

서명자는 운영자가 보관하는 Ed25519 private key로 `SHA256SUMS`에 한 번 서명합니다. 신뢰하는
public key는 별도로 제공합니다. 패키지는 신뢰 의식, 산출물 프로필, 중첩 서명, SBOM 요구 사항,
출처 문서, 호환성 행렬, 런타임 권한 또는 배포 증적을 포함하지 않습니다.

## 검증 및 설치

내려받은 명령줄 도구는 같은 릴리스의 체크섬 목록으로 확인합니다.

```bash
sha256sum --check --ignore-missing SHA256SUMS.txt
```

오프라인 패키지는 서명을 먼저 확인하고 체크섬을 그다음에 확인합니다. 표준 명령이므로 FDAI 프로그램이
필요하지 않습니다.

```bash
cd package
openssl pkeyutl -verify -pubin \
  -inkey /private/trusted-package-signer.pub \
  -rawin -in SHA256SUMS -sigfile SHA256SUMS.sig
sha256sum -c SHA256SUMS
```

## 단일 패키지 제약

FDAI 패키지 보증이 요구하는 항목은 checksum 목록에 대한 유효한 detached Ed25519 signature
하나뿐입니다. 파일 해시는 서명 대상 콘텐츠 목록이며 별도 승인 체계가 아닙니다.

Private key는 저장소와 패키지 외부에 보관합니다. 패키지 설치는 Azure 접근, 실행 권한, 기능 사용
설정 또는 승인을 부여하지 않습니다.

## 오프라인 배포 패키지

헌법의 오프라인 방식은 완전한 서명된 패키지 하나를 사용합니다. 이 버전에는 패키지를 만들거나
설치하는 프로그램이 없으며 `fdaictl`은 `--offline-kit`을 거부합니다. 설계에서
패키지에는 배포 명령과 함께 Terraform 구성, Terraform과 provider
mirror, kubectl과 kubelogin, 서비스 및 사이드카 이미지, Console, 마이그레이션 지원이 들어 있습니다.
인터넷에 연결되지 않은 Azure VM에는 다른 것이 필요하지 않습니다. key 하나로 서명하며 다른 패키지
관문은 적용되지 않습니다.

## 제거한 제약

패키지 계층은 다음 항목을 더 이상 정의하거나 요구하지 않습니다.

- 보증 등급 또는 경계 분류
- connected, offline, appliance 산출물 프로필
- signed root 또는 TUF 의식
- 별도 release 및 bundle 서명
- SBOM 또는 출처 문서
- 호환성 매니페스트 또는 N-1 정책
- 전송 아카이브의 정확한 바이트 일치
- 패키지 최신성 또는 운영 근거
- 패키지 이외의 의존성 미러
- 런타임 실제 적용 전환, 승인, 신원 또는 효과 검증

소유자는 배포 또는 release 용도로 이러한 산출물을 계속 만들 수 있습니다. 그러나 패키지 설치의
선행 조건이 아니며 전역 패키지 검사에서 확인하지 않습니다.

## 관련 문서

| 알아볼 내용 | 문서 |
|-------------|------|
| 설치 후 배포 동작 | [설치형 Deployment CLI](../deployment/installable-deployment-cli-ko.md) |
| 런타임 및 Azure 산출물 제공 | [연결이 끊긴 배포](../deployment/disconnected-deployment-ko.md) |
| 패키지 구현 근거 | [패키지 보증 구현 원장](../../roadmap-implementation/architecture/package-assurance.md) |
