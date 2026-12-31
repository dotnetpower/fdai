---
title: 클러스터 내부 PostgreSQL 운영
translation_of: in-cluster-postgres-operations.md
translation_source_sha: 0ebf017b6e33c2618b6888b0fdc23b396fa1ccc3
translation_revised: 2026-12-31
---

# 클러스터 내부 PostgreSQL 운영

FDAI 데이터베이스가 AKS 클러스터 안에서 `fdai-postgres` StatefulSet으로 실행될 때 이 런북을
사용합니다. 데이터베이스를 백업하고 복원하는 방법과, 감사 기록 보존 및 암호 교체에 대해 FDAI가 하는
일과 하지 않는 일을 설명합니다.

> 관리형 PostgreSQL 서버는 다릅니다. Azure가 특정 시점 복원용 백업을 보관하며, 기간은 배포 스크립트의
> 프로덕션 설정에서 35일, 그 외에는 7일입니다. [심층 DB-DR 복원 훈련](db-dr-drill-ko.md)을 참조하세요.
> Azure Container Apps의 데이터베이스는
> [데이터베이스 백업과 복원](../user-guide/lifecycle-hub-get-started-ko.md#데이터베이스-백업과-복원)을
> 참조하세요.

## 현재 상태

| 항목 | FDAI가 하는 일 | 소유자가 해야 할 일 |
|------|----------------|---------------------|
| 백업 | 스스로 하는 것은 없음. 데이터베이스는 Pod 하나와 디스크 하나를 사용 | 일정에 따라 백업하고 클러스터 밖에 보관 |
| 감사 기록 보존 | `audit_log` 기록을 절대 삭제하지 않음. 테이블은 제한 없이 커짐 | 보존 정책 결정 |
| 암호 교체 | 이를 위한 명령이 없음 | 암호를 직접 바꾸지 않기. [암호 교체](#암호-교체) 참조 |

## 소유자와 보호 장치

- **소유자:** 클러스터 운영자. `--replace` 복원은 FDAI가 사용하는 데이터를 바꾸므로 FDAI를 책임지는 다른
  사람이 승인합니다.
- **범위:** 네임스페이스 하나의 데이터베이스 하나. 명령은 데이터베이스나 감사 기록을 삭제하지 않습니다.
- **중단 조건:** 스크립트가 오류, 손상된 백업, 차이 또는 열린 연결을 보고하면 중단하세요. 이 모든 경우에
  운영 중인 데이터베이스는 바뀌지 않습니다.
- **증적:** 스크립트 출력과 `SHA256SUMS` 파일을 변경 기록에 보관하세요. FDAI는 백업이나 복원에 대한 감사
  기록을 남기지 않습니다.

## 백업

### 사전 요구 사항

- 클러스터에 접근할 수 있고 `fdai-postgres-0` Pod에서 명령을 실행할 권한이 있는 `kubectl`.
- 내 컴퓨터에 공간이 충분한 폴더. 덤프는 압축됩니다.

### 단계

```bash
scripts/deployment/azure/aks-postgres-backup.sh backup --dir ./fdai-backup-2026-12-26
```

FDAI는 계속 실행됩니다. 새 폴더에는 덤프, 암호가 없는 데이터베이스 역할, 모든 테이블의 체크섬이 같은
시점의 내용으로 들어 있습니다.

**폴더를 클러스터 밖의 암호화된 저장소로 옮기세요.** 감사 기록을 포함한 모든 FDAI 데이터가 들어
있습니다. Key Vault의 값은 들어 있지 않습니다. 저장된 설정 중 일부는 Key Vault의 키로 암호화되므로 Key
Vault도 보호하세요.

## 복원

### 백업 확인

백업을 같은 서버의 새 데이터베이스에 복원하고 모든 테이블을 백업과 비교합니다. 운영 중인
데이터베이스는 그대로 유지됩니다. 데이터베이스 디스크에 두 번째 복사본을 위한 공간이 필요합니다.

```bash
scripts/deployment/azure/aks-postgres-backup.sh restore --dir ./fdai-backup-2026-12-26
```

정상 백업이면 `VERIFIED`가 표시됩니다. 새 데이터베이스 이름은 `fdai_restore_<time>`입니다. 스크립트는
이를 삭제하지 않으므로 더 이상 필요하지 않으면 직접 제거하세요.

보관한 사본과 복원 시험은 **설정 > 시스템 상태 진단 > 백업과 복원**에 기록하세요. 마지막 기록이 한 달보다 오래되면
Console이 새 사본을 만들도록 안내합니다.

### 백업을 운영 데이터베이스로 전환

FDAI가 백업 이후에 기록한 내용은 복원된 데이터베이스에 없습니다. 이전 데이터베이스는 서버에
`fdai_before_<time>`으로 남습니다.

1. 디스크를 잃었다면 배포 명령을 다시 실행해 빈 데이터베이스를 만듭니다.
2. 각 워크로드의 크기를 저장한 뒤 워크로드를 중지합니다.

   ```bash
   kubectl -n fdai get deployments \
     -o jsonpath='{range .items[*]}{.metadata.name}{" "}{.spec.replicas}{"\n"}{end}' > fdai-replicas.txt
   kubectl -n fdai scale deployment --all --replicas=0
   ```

3. 복원하고 전환합니다.

   ```bash
   scripts/deployment/azure/aks-postgres-backup.sh restore --dir ./fdai-backup-2026-12-26 --replace
   ```

   아직 클라이언트가 운영 중인 데이터베이스를 사용한다는 메시지가 나오면 해당 Pod가 중지될 때까지
   기다린 뒤 명령을 다시 실행하세요.
4. 워크로드를 다시 시작합니다.

   ```bash
   while read -r name replicas; do
     kubectl -n fdai scale deployment "$name" --replicas="$replicas" </dev/null
   done < fdai-replicas.txt
   ```

5. 백업이 이전 FDAI 버전에서 만들어졌다면 설치된 버전으로 배포 명령을 실행하세요. 누락된 데이터베이스
   마이그레이션을 적용합니다.

되돌리려면 워크로드를 중지하고 Pod에서 `ALTER DATABASE ... RENAME TO`로 두 데이터베이스의 이름을
바꿉니다.

## 감사 기록 보존

FDAI는 감사 기록을 스스로 삭제하지 않으며, 이를 삭제하는 FDAI 명령도 없습니다. 보존 기간도 설정되어
있지 않습니다. [운영 가이드](../roadmap/operations/operating-and-verification-ko.md)는 보존 기간을 아직
정하지 않은 결정으로 기록합니다. 결정할 때 다음 두 가지가 중요합니다.

- **증가:** 결정마다 기록이 추가되며, 클러스터 내부 데이터베이스의 디스크는 32 GiB로 고정되어 있습니다.
  디스크가 가득 차면 데이터베이스가 멈춥니다. 남은 공간을 확인하세요.

  ```bash
  kubectl -n fdai exec fdai-postgres-0 -c postgres -- df -h /var/lib/postgresql/data
  ```

- **보호:** 데이터베이스는 `audit_log`를 읽기 전용으로 만들지 않습니다. FDAI 서비스는 데이터베이스
  관리자로 로그인하므로 데이터베이스가 변경을 막지 않습니다. 해시 체인이 기록을 연결하지만, 내장 검사는
  최신 기록만 대상으로 하며 내용이 아니라 연결만 비교합니다.

설치본의 소유자는 다음을 결정해야 합니다.

1. 법률과 회사 정책에 따라 기록을 보관해야 하는 기간.
2. 오래된 기록을 옮길 위치. 행을 제거하기 전에 내보내고 검증합니다.
3. 제거를 승인할 사람과, 내보낸 부분의 마지막 해시를 기록하는 방법. 남은 기록의 체인은 그 뒤에서
   시작합니다.

그때까지 모든 기록을 유지하고 필요하면 디스크를 늘리세요.

## 암호 교체

FDAI에는 데이터베이스 암호를 교체하는 검증된 절차가 없습니다. 암호는 함께 바뀌어야 하는 세 곳에
있습니다. 데이터베이스 역할, Key Vault의 `pg-password` 보안 비밀, 서비스가 읽는 `fdai-database-url` 보안
비밀의 연결 문자열입니다.

> **보안 비밀만 바꾸지 마세요.** PostgreSQL은 빈 데이터베이스를 만들 때만 보안 비밀에서 암호를
> 읽습니다. 그 뒤에는 보안 비밀의 값을 바꿔도 데이터베이스의 암호가 바뀌지 않으며, 새 값을 사용하는
> 클라이언트는 로그인할 수 없습니다.

다른 사람이 암호를 알 가능성이 있으면 인시던트로 처리하고 FDAI 유지 관리자와 변경을 계획하세요.
데이터베이스의 네트워크 정책은 FDAI Pod의 연결만 허용하므로 그때까지 노출을 제한합니다.

## 검증 한계

백업과 복원은 전체 FDAI 스키마로 로컬 Kubernetes 클러스터(데이터 볼륨 손실 포함)와 로컬 컨테이너
(`scripts/deployment/azure/tests/test-aks-postgres-backup.sh`)에서 테스트했습니다. AKS나 큰 프로덕션
데이터베이스에서는 실행하지 않았습니다.

## 관련 문서

| 알아볼 내용 | 참조 문서 |
|------------|-----------|
| 관리형 서버 복원 | [심층 DB-DR 복원 훈련](db-dr-drill-ko.md) |
| 개발 환경의 데이터베이스 저장 공간 증가 | [데이터베이스 저장 공간 증가 진단](database-storage-efficiency-ko.md) |
| 배포 옵션 | [Azure에 FDAI 관리 콘솔 배포](../user-guide/azure-console-deployment-ko.md) |
