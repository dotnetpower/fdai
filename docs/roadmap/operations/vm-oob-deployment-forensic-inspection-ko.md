---
title: VM 비승인 직접 배포 감지 및 포렌식 코드 검사
translation_of: vm-oob-deployment-forensic-inspection.md
translation_source_sha: 5727fd82dc8cc62be6ec75660793a7d680bc06eb
translation_revised: 2026-12-27
---

# VM 비승인 직접 배포 감지 및 포렌식 코드 검사

이 문서는 FDAI가 최소 권한 경계를 유지하면서 Azure 가상 머신(VM)에 배포된 코드의 취약점을
검증하는 방법을 정의합니다. 정상 IaC/CI-CD 배포 VM은 **무접속(Zero-Touch)** 상태를 유지하고,
개발자가 Git/IaC를 우회해 직접 배포한 VM은 세 개의 규칙 기반 계층으로 감지한 뒤, 소유자(Owner)
전용 **Dual-Lock Danger Zone** 설정이 활성화된 경우에 한해 조건부 포렌식 검사를 수행합니다.

> **범위:** 일반적인 소스 취약점 분석은 저장소 기반 스캔([코드 보안 스캔](code-security-scanning-ko.md))을
> 유지합니다. FDAI가 고객 VM에 SSH/WinRM으로 직접 로그인하거나 공용 SAS(`AllowAll`)로 디스크를
> 반출하는 행위는 영구적으로 금지됩니다.

## 2-모드 상태 머신

1. **`iac_verified_zero_touch` (정상 IaC 배포 — VM 무접속):**
   다음 3가지 조건을 모두 만족하는 VM은 VM 접속이나 디스크 스냅샷 없이 Git 커밋 스캔 결과만 신뢰합니다.
   - Azure Activity Log의 마지막 제어 평면 변경 주체가 승인된 `approved_iac_principals`(CI/CD OIDC
     또는 Terraform Runner 관리 ID)에 포함됨.
   - 서명된 배포 증명(Deployment Attestation: 커밋 SHA 및 트리 다이제스트)이 저장된 상태와 일치함.
   - 배포 이후 비승인 제어 평면 변경, SSH/Bastion/파일(FIM) 변경이 `0`건이며 AMA 하트비트(사설망 VM은
     AMPLS 포함)가 정상임.
2. **`out_of_band_*` / `unmanaged_missing_attestation` / `telemetry_blind_spot_suspected`:**
   3개 독립 감지 계층 중 하나라도 발동하면 실패-차단(Fail-Closed)으로 비승인 배포를 포착합니다.
   - **계층 1 (제어 평면 · Huginn, `FDAI Reader`):** Azure Activity Log 및 Resource Graph에서
     비승인 주체의 `virtualMachines/write`, `extensions/write`, `runCommand/action`,
     `runCommands/write`, `disks/write` 호출을 즉시 포착합니다. 사설망 VM에서도 동일하게 동작합니다.
   - **계층 2 (데이터 평면 · Heimdall, `FDAI Reader` + AMPLS):** 배포 이후 SSH, Bastion, Serial
     Console, RDP 접속 및 AMA 파일 무결성 모니터링(FIM) 변경 이벤트를 포착합니다.
   - **계층 3 (증명 부재 및 감시 회피 방지 · Heimdall):** 배포 증명 누락·불일치, 사설망 VM의 AMPLS
     경로 미구성, 또는 AMA 하트비트 중단(`telemetry_blind_spot_suspected`)을 즉시 감지합니다.

## Dual-Lock Danger Zone 및 사설망(Private Network) 전송 계약

**설정 > 사용자 · 권한 (IAM)**에서 Danger Zone을 켜는 것만으로는 Azure 실행 권한이 부여되지
않습니다(`execution_authority: false`, `direct_infra_mutation_blocked: true`).

- **이중 잠금(Dual-Lock):** 소유자(Owner)의 UI 옵트인(와일드카드 `*` 및 구독 전체가 차단된 명시적
  RG/VM `scope_allowlist`, `ttl_hours` 1..720시간 제한, 위험 인지 확인 필수)과 별도 Opt-in
  Terraform 모듈(`infra/modules/vm-forensic-snapshot-rbac`)을 통한 대상 스코프 Azure RBAC 부여가
  모두 충족되어야 실행됩니다.
- **1순위 — Agentless OS 디스크 스냅샷(`agentless_disk_snapshot`):**
  VM 로그인, VNet 피어링, 공용 IP, VM 전원 상태와 무관하게 임시 읽기 전용 스냅샷을 생성하고,
  사설망 VM에서는 `networkAccessPolicy = AllowPrivate` + `Microsoft.Compute/diskAccesses`
  Private Endpoint(또는 격리 스캐너 노드 임시 읽기 전용 데이터 디스크 Attach) 경로로 Kata 격리
  스캐너에 마운트합니다. 원문 소스·비밀값은 저장하지 않고 변경 확인용 해시와 정규 SARIF 2.1.0 요약만
  기록한 뒤 스냅샷을 즉시 삭제합니다. CMK 암호화 디스크는 스캐너 `DiskEncryptionSet` 복호화 권한이
  확인되지 않으면 `block_cmk_access_denied`로 안전하게 중단합니다.
- **2순위 — 서명된 읽기 전용 Managed Run Command(`snapshot_plus_signed_run_command`):**
  SSH나 임의 셸 명령 없이 Azure Wireserver(`168.63.129.16`) 경로로 서명된 읽기 전용 프로세스·매니페스트
  수집기를 실행합니다. 소유자의 시간 한정 담당자 승인(승인자 != 요청자 != 실행기), 64자리 hex
  `signed_collector_sha256` 핀닝, `vm_agent_ready == true`가 필수이며 중지(Deallocated) VM에서는
  디스크 스냅샷 경로로 돌아갑니다.

## 실패-차단(Fail-Closed) 코드 및 API 계약

| 엔드포인트 | 역할 |
|---|---|
| `GET /api/v1/settings/iam/vm-forensic-danger-zone` | 기본 OFF 정책, 사설망/공용/미확인 VM 정직 집계, Opt-in `.tfvars` 미리보기 조회 |
| `PATCH /api/v1/settings/iam/vm-forensic-danger-zone` | Owner 전용(`403`) 정책 검증(`422`: 미등록 키, SSH, 공용 SAS, 와일드카드, HCL 주입 차단) 및 운영 이력 저장 |
| `POST /api/v1/settings/iam/vm-forensic-danger-zone/evaluate` | 규칙 기반 시뮬레이션 및 Heimdall `object.drift` 이벤트 미리보기(`grants_authority: false`) |

`evaluate_vm_forensic_trigger_gate`가 강제하는 주요 차단 코드:
- `block_danger_zone_grant_expired` (TTL 만료 또는 `expires_at_epoch_s` 누락)
- `block_out_of_allowlist` (허용 목록 외 VM, 비정상 ARM ID, 또는 `resource_group_mismatch` 스푸핑)
- `block_missing_dual_lock_rbac` (Opt-in Azure 역할 미확인)
- `block_snapshot_concurrency_cap_exceeded` (동시 스냅샷 상한 `max_concurrent_snapshots` 초과)
- `block_self_approval_violation` (승인자·요청자·실행기 동일 주체 위반)
- `block_unsigned_collector_script` (64자리 hex `signed_collector_sha256` 미충족)
- `block_cmk_access_denied` (CMK 암호화 디스크 복호화 권한 미충족)
- `block_cross_region_disk_attach_unsupported` (`vm_region != scanner_region` 교차 리전 디스크 연결 불가)
- `block_private_disk_access_not_ready` (`AllowPrivate` 스냅샷용 `DiskAccess` Private Endpoint 미준비)

