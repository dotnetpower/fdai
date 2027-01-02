// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    /* ---------------- RULE, REASON AND POSTURE NAMES SHARED BY THE OPERATIONS AND OVERVIEW SCREENS ---------------- */
    // <fdai-rule-text>
    /** `[ko, en]`. English is registered with the i18n engine below. */
    const OPS_RULE_TEXT = {
      "cache.zone-redundant": ["캐시 가용성 영역 이중화 기준", "Cache zone redundancy"],
      "compute.vm-scale-set.zone-redundancy": ["가상 머신 확장 집합(VMSS) 가용성 영역 이중화 기준", "VM scale set zone redundancy"],
      "compute.vm.environment-tag.required": ["가상 머신 필수 environment 태그 기준", "VM required environment tag"],
      "compute.vm.managed-identity.assigned": ["가상 머신 관리 ID 할당 기준", "VM managed identity"],
      "disk.snapshot-policy.required": ["디스크 스냅샷 정책 필수 기준", "Disk snapshot policy"],
      "kubernetes-cluster.diagnostic-settings-required": ["AKS 진단 설정 필수 기준", "AKS diagnostic settings"],
      "kubernetes-cluster.network-policy": ["AKS 네트워크 정책 기준", "AKS network policy"],
      "kubernetes-cluster.private-cluster": ["AKS 비공개 클러스터 구성 기준", "AKS private cluster"],
      "kubernetes-cluster.rbac-enabled": ["AKS RBAC 활성화 기준", "AKS RBAC enabled"],
      "kubernetes-node-pool.multi-zone": ["AKS 노드 풀 다중 영역 기준", "AKS node pool multi-zone"],
      "llm-endpoint.t2-proposer-unavailable": ["AI 모델 엔드포인트 가용성 기준", "AI model endpoint availability"],
      "managed-identity.role-assignment.no-privileged-subscription-scope": ["관리 ID 구독 단위 고권한 금지 기준", "No privileged subscription role for managed identities"],
      "managed-identity.role-assignment.no-wildcard-action": ["관리 ID 와일드카드 권한 금지 기준", "No wildcard actions for managed identities"],
      "network.nsg.no-inbound-any-rdp": ["NSG RDP 포트 전체 개방 금지 기준", "NSG: no RDP open to any source"],
      "network.nsg.no-inbound-any-ssh": ["NSG SSH 포트 전체 개방 금지 기준", "NSG: no SSH open to any source"],
      "network.nsg.no-internet-inbound-rdp": ["NSG 인터넷 RDP 접속 차단 기준", "NSG: no RDP from the internet"],
      "network.nsg.no-internet-inbound-ssh": ["NSG 인터넷 SSH 접속 차단 기준", "NSG: no SSH from the internet"],
      "network.vnet.ddos-plan.required": ["가상 네트워크 DDoS 보호 플랜 기준", "Virtual network DDoS plan"],
      "object-storage.cost-center-tag.required": ["스토리지 필수 비용부서(cost_center) 태그 기준", "Storage required cost center tag"],
      "object-storage.diagnostic-settings-required": ["스토리지 진단 설정 필수 기준", "Storage diagnostic settings"],
      "object-storage.encryption-at-rest.required": ["스토리지 이중 암호화(인프라 암호화) 기준", "Storage double encryption (infrastructure encryption)"],
      "object-storage.https-only.required": ["스토리지 HTTPS 전용 전송 기준", "Storage HTTPS-only transfer"],
      "object-storage.min-tls-version": ["스토리지 최소 TLS 버전 기준", "Storage minimum TLS version"],
      "object-storage.owner-tag.required": ["스토리지 필수 소유자(owner) 태그 기준", "Storage required owner tag"],
      "object-storage.private-endpoint.required": ["스토리지 프라이빗 엔드포인트 필수 기준", "Storage private endpoint"],
      "object-storage.public-access.deny": ["스토리지 공용 접근 차단 기준", "Storage public access denied"],
      "object-storage.shared-key-access.disabled": ["스토리지 공유 키 접근 차단 기준", "Storage shared key access disabled"],
      "object-storage.soft-delete-blob": ["스토리지 Blob 소프트 삭제 기준", "Storage blob soft delete"],
      "object-storage.versioning-enabled": ["스토리지 Blob 버전 관리 기준", "Storage blob versioning"],
      "ops.change-summary": ["운영 변경 요약 기준", "Operations change summary"],
      "postgresql-server.diagnostic-settings-required": ["PostgreSQL 진단 설정 필수 기준", "PostgreSQL diagnostic settings"],
      "postgresql-server.direct-query-tool-access": ["PostgreSQL 쿼리 도구 직접 접속 기준", "PostgreSQL direct query tool access"],
      "postgresql-server.encryption-at-rest": ["PostgreSQL 저장 데이터 암호화 기준", "PostgreSQL encryption at rest"],
      "postgresql-server.high-availability": ["PostgreSQL 고가용성(HA) 기준", "PostgreSQL high availability"],
      "postgresql-server.point-in-time-restore": ["PostgreSQL 특정 시점 복원 기준", "PostgreSQL point-in-time restore"],
      "postgresql-server.ssl-enforcement": ["PostgreSQL SSL 연결 강제 기준", "PostgreSQL SSL enforcement"],
      "resource-group.cost-center-tag.required": ["리소스 그룹 필수 비용부서(cost_center) 태그 기준", "Resource group required cost center tag"],
      "resource-group.environment-tag.required": ["리소스 그룹 필수 environment 태그 기준", "Resource group required environment tag"],
      "resource-group.owner-tag.required": ["리소스 그룹 필수 소유자(owner) 태그 기준", "Resource group required owner tag"],
      "resource-group.role-assignment.owner-count-within-limit": ["리소스 그룹 소유자 수 제한 기준", "Resource group owner count limit"],
      "secret-store.diagnostic-settings-required": ["Key Vault 진단 설정 기준", "Key Vault diagnostic settings"],
      "secret-store.public-network-access.disabled": ["Key Vault 공용 네트워크 접근 차단 기준", "Key Vault public network access disabled"],
      "secret-store.purge-protection.enabled": ["Key Vault 영구 삭제 보호 기준", "Key Vault purge protection"],
      "secret-store.rbac-authorization.enabled": ["Key Vault RBAC 권한 부여 기준", "Key Vault RBAC authorization"],
      "secret-store.rotation-overdue": ["Key Vault 비밀 교체 주기 기준", "Key Vault secret rotation"],
      "secret-store.soft-delete.enabled": ["Key Vault 소프트 삭제 기준", "Key Vault soft delete"],
      "sql-database.audit-enabled": ["SQL 데이터베이스 감사 활성화 기준", "SQL database auditing"],
      "sql-database.diagnostic-settings-required": ["SQL 데이터베이스 진단 설정 필수 기준", "SQL database diagnostic settings"],
      "sql-database.geo-redundant-backup": ["SQL 데이터베이스 지역 중복 백업 기준", "SQL database geo-redundant backup"],
      "sql-database.tde-required": ["SQL 데이터베이스 투명한 데이터 암호화(TDE) 기준", "SQL database transparent data encryption"],
      "sql-database.zone-redundant": ["SQL 데이터베이스 영역 이중화 기준", "SQL database zone redundancy"],
      "subscription.role-assignment.no-guest-privileged": ["구독 게스트 고권한 금지 기준", "No privileged subscription role for guests"],
      "subscription.role-assignment.no-standing-privileged-access": ["구독 상시 고권한 금지 기준", "No standing privileged subscription access"],
    };
    const OPS_REASON_TEXT = {
      reported_by_the_cloud_provider: ["Azure가 알려 준 문제", "Reported by Azure"],
      no_diagnostic_settings: ["진단 설정 없음", "No diagnostic settings"],
      no_private_endpoint: ["프라이빗 엔드포인트 없음", "No private endpoint"],
      https_only_disabled: ["HTTPS 전용 전송이 꺼져 있음", "HTTPS-only transfer is off"],
      public_access_enabled: ["공용 접근 허용됨", "Public access is allowed"],
      public_network_access_enabled: ["공용 네트워크 접근 허용됨", "Public network access is allowed"],
      shared_key_access_enabled: ["공유 키 접근 허용됨", "Shared key access is allowed"],
      purge_protection_disabled: ["영구 삭제 보호가 꺼져 있음", "Purge protection is off"],
      soft_delete_disabled: ["소프트 삭제가 꺼져 있음", "Soft delete is off"],
      blob_soft_delete_disabled: ["Blob 소프트 삭제가 꺼져 있음", "Blob soft delete is off"],
      blob_soft_delete_retention_too_short: ["삭제한 Blob의 보관 기간이 기준보다 짧음", "Deleted blobs are kept for fewer days than required"],
      blob_versioning_disabled: ["Blob 버전 관리가 꺼져 있음", "Blob versioning is off"],
      azure_rbac_disabled: ["Azure RBAC 권한 부여가 꺼져 있음", "Azure RBAC authorization is off"],
      rbac_authorization_disabled: ["RBAC 권한 부여가 꺼져 있음", "RBAC authorization is off"],
      ha_not_zone_redundant: ["영역 이중화 고가용성이 아님", "High availability is not zone-redundant"],
      cache_single_zone: ["단일 영역 캐시", "Cache is in a single zone"],
      single_zone_scale_set: ["단일 영역 확장 집합", "Scale set is in a single zone"],
      single_zone_node_pool: ["단일 영역 노드 풀", "Node pool is in a single zone"],
      sql_not_zone_redundant: ["영역 이중화가 아님", "Not zone-redundant"],
      geo_redundant_backup_disabled: ["지역 중복 백업이 꺼져 있음", "Geo-redundant backup is off"],
      backup_retention_below_min: ["백업 보존 기간이 최소 기준보다 짧음", "Backup retention is below the minimum"],
      encryption_at_rest_disabled: ["저장 데이터 암호화가 꺼져 있음", "Encryption at rest is off"],
      infrastructure_encryption_disabled: ["인프라 암호화가 꺼져 있음", "Infrastructure encryption is off"],
      tde_disabled: ["투명한 데이터 암호화(TDE)가 꺼져 있음", "Transparent data encryption is off"],
      ssl_enforcement_disabled: ["SSL 연결 강제가 꺼져 있음", "SSL enforcement is off"],
      postgresql_ha_disabled: ["PostgreSQL 고가용성(HA)이 꺼져 있음", "PostgreSQL high availability is off"],
      audit_disabled: ["감사가 꺼져 있음", "Auditing is off"],
      api_server_public: ["API 서버가 공용으로 열려 있음", "API server is public"],
      no_network_policy: ["네트워크 정책 없음", "No network policy"],
      no_managed_identity: ["관리 ID 없음", "No managed identity"],
      no_snapshot_policy: ["스냅샷 정책 없음", "No snapshot policy"],
      no_ddos_plan: ["DDoS 보호 플랜 없음", "No DDoS protection plan"],
      inbound_rdp_any: ["모든 출발지에 RDP 포트가 열려 있음", "RDP is open to any source"],
      inbound_ssh_any: ["모든 출발지에 SSH 포트가 열려 있음", "SSH is open to any source"],
      inbound_rdp_internet: ["인터넷에 RDP 포트가 열려 있음", "RDP is open to the internet"],
      inbound_ssh_internet: ["인터넷에 SSH 포트가 열려 있음", "SSH is open to the internet"],
      secret_age_over_threshold: ["비밀 교체 주기를 넘김", "Secret is past its rotation period"],
      standing_privileged_subscription_access: ["구독에 상시 고권한이 있음", "Standing privileged subscription access"],
      guest_principal_privileged_at_subscription_scope: ["게스트가 구독 고권한을 가짐", "A guest has a privileged subscription role"],
      resource_group_owner_count_exceeds_limit: ["소유자 수가 제한을 넘김", "Owner count exceeds the limit"],
      workload_identity_role_grants_wildcard_action: ["관리 ID에 와일드카드 권한이 있음", "The managed identity has wildcard actions"],
      workload_identity_privileged_at_subscription_scope: ["관리 ID가 구독 고권한을 가짐", "The managed identity is privileged at subscription scope"],
    };
    const AZURE_POLICY_DEF_KO = {
      "404c3081-a854-4457-ae30-26a93ef643f9": "스토리지 계정 보안 전송(HTTPS) 필수",
      "b2982f36-99f2-4db5-8eff-283140c09693": "스토리지 계정 공용 네트워크 접근 차단",
      "fc9b3da7-8347-4380-8e70-0a0361d8dedd": "Linux VM 컴퓨팅 보안 기준선 준수",
      "fc4d8e41-e223-45ea-9bf5-eada37891d87": "VM·VMSS 호스트 기반 암호화(EncryptionAtHost)",
      "fc5e4038-4584-4632-8c85-c0448d374b2c": "Azure Firewall 보호 구성",
      "013e242c-8828-4970-87b3-ab247555486d": "VM Azure Backup 백업 활성화",
      "090c7b07-b4ed-4561-ad20-e9075f3ccaff": "컨테이너 레지스트리(ACR) 취약점 평가",
      "13a6c84f-49a5-410a-b5df-5b880c3fe009": "Linux VM 신뢰할 수 있는 부팅(Trusted Boot)",
      "3ac7c827-eea2-4bde-acc7-9568cd320efa": "서버 시크릿 노출 점검",
      "501541f7-f7e7-4cd6-868c-4190fdad3ac9": "서버 취약점 평가 적용",
      "630c64f9-8b6b-4c64-b511-6544ceff6fd6": "Linux VM SSH 키 인증 강제",
      "6ba6d016-e7c3-4842-b8f2-4992ebc0d72d": "VM 내 SQL Server 취약점 평가 조치",
      "ae89ebca-1c92-4898-ac2c-9f63decb045c": "VM 게스트 구성(Guest Config) 확장 설치",
      "ca88aadc-6e2b-416c-9de2-5a0f01d1693f": "Linux 디스크 암호화 구성",
      "22730e10-96f6-4aac-ad84-9383d35b5917": "VM 관리 포트 차단",
      "672fe5a1-2fcd-42d7-b85d-902b6e28c6ff": "Linux VM 게스트 증명 확장 설치",
      "d0793b48-0edc-4296-a390-4c75d1bdfd71": "컨테이너 레지스트리(ACR) 네트워크 접근 제한",
      "e71308d3-144b-4262-b144-efdc3cc90517": "서브넷 NSG 연결",
      "e8eef0a8-67cf-4eb4-9386-14b0e78733d4": "컨테이너 레지스트리(ACR) Private Link 사용",
      "f85bf3e0-d513-442e-89c3-1784ad63382b": "VM 시스템 보안 업데이트 적용",
      "cf820ca0-f99e-4f3e-84fb-66e913812d21": "Key Vault 리소스 로그 사용",
      "98728c90-32c7-4049-8429-847dc0f4fe37": "Key Vault 비밀 만료일 설정",
      "0b60c0b2-2dc2-4e1c-b5c9-abbed971de53": "Key Vault 삭제 보호",
      "a6abeaec-4d90-4a02-805f-6b26c4d3fbe9": "Key Vault Private Link 사용",
      "34c877ad-507e-4c82-993e-3452a6e0ad3c": "스토리지 계정 네트워크 접근 제한",
      "2a1a9cdf-e04d-429a-8416-3bfb72a1b26f": "스토리지 계정 가상 네트워크 규칙 사용",
      "d6759c02-b87f-42b7-892e-71b3f471d782": "AI 서비스 Private Link 사용",
      "037eea7a-bd0a-46c5-9a66-03aea78705d3": "AI 서비스 네트워크 접근 제한",
      "bd352bd5-2853-4985-bf0d-73806b4a5744": "VM IP 전달 차단",
      "4f4f78b8-e367-4b10-a341-d9a4ad5cf1c7": "구독 보안 담당자 이메일 등록",
      "6e2593d9-add6-4083-9c9b-4b7d2188c899": "심각한 보안 경고 메일 알림",
      "0b15565f-aa9e-48ba-8619-45960f2c314d": "구독 소유자에게 심각한 보안 경고 메일 알림",
      "0a15ec92-a229-4763-bb14-0ea34a568f8d": "AKS Azure Policy 추가 기능 설치",
      "245fc9df-fa96-4414-9a0b-3738c2f7341c": "AKS 리소스 로그 사용",
      "2b9ad585-36bc-4615-b300-fd4435808332": "App Service 관리 ID 사용",
      "91a78b24-f231-4a8a-8da9-02c35b2b6510": "App Service 리소스 로그 사용",
      "6edd7eda-6dd8-40f7-810d-67160c639cd9": "스토리지 계정 Private Link 사용",
      "9daedab3-fb2d-461e-b861-71790eead4f6": "VM 네트워크 포트 제한",
      "b0f33259-77d7-4c9e-aac6-3aabcfae693c": "VM 관리 포트 JIT(적시) 접근 제어",
    };
    /** Recorded English sentence of a posture finding -> Korean headline. The first match wins. */
    const DEFENDER_TITLE_KO = [
      [/^Elevated container restart rate on monitored workload$/i, "컨테이너 재시작 급증"],
      [/^Configuration baseline drift reconciled after inventory sync$/i, "리소스 동기화 후 기준과 달라진 설정 자동 복구 완료"],
      [/^Authentication should be enabled on Azure Container Apps/i, "Container Apps 인증 비활성화"],
      [/^Azure Container Apps should not be exposed to the public internet/i, "Container Apps 인터넷 공개 노출 감지"],
      [/^Machines should be configured to periodically check for missing system updates/i, "VM 시스템 업데이트 주기 점검 미설정"],
      [/^Microsoft Defender for Storage plan should be enabled with Malware Scanning and Sensitive Data Threat Detection/i, "스토리지용 Defender 플랜(악성코드 검사·민감 데이터 위협 탐지) 비활성화"],
      [/^Microsoft Defender for Storage(?: plan)? should be enabled/i, "스토리지용 Microsoft Defender 보호 플랜 비활성화"],
      [/^Microsoft Defender for servers should be enabled/i, "서버용 Microsoft Defender 보호 플랜 비활성화"],
      [/^Microsoft Defender for open-source relational databases should be enabled/i, "오픈소스 관계형 DB용 Defender 보호 플랜 비활성화"],
      [/^Microsoft Defender for Key Vault should be enabled/i, "Key Vault용 Microsoft Defender 보호 플랜 비활성화"],
      [/^Microsoft Defender for Containers should be enabled/i, "컨테이너용 Microsoft Defender 보호 플랜 비활성화"],
      [/^Microsoft Defender for App Service should be enabled/i, "App Service용 Microsoft Defender 보호 플랜 비활성화"],
      [/^Microsoft Defender for Resource Manager should be enabled/i, "Resource Manager용 Microsoft Defender 보호 플랜 비활성화"],
      [/^Microsoft Defender CSPM should be enabled/i, "Microsoft Defender CSPM(클라우드 보안 태세 관리) 비활성화"],
      [/^Microsoft Defender for SQL should be enabled for unprotected PostgreSQL flexible servers/i, "PostgreSQL 유연한 서버용 SQL Defender 미적용"],
      [/^Microsoft Defender for SQL should be enabled/i, "SQL용 Microsoft Defender 보호 플랜 비활성화"],
      [/^Secure transfer to storage accounts should be enabled/i, "스토리지 계정 보안 전송(HTTPS) 비활성화"],
      [/^Key Vault secrets should have an expiration date/i, "Key Vault 비밀 만료일 미설정"],
      [/^Managed identity should be enabled on web apps/i, "웹 앱 관리 ID(Managed Identity) 비활성화"],
      [/^Linux virtual machines should enable Azure Disk Encryption or EncryptionAtHost\.?/i, "Linux VM 디스크 암호화(ADE·호스트 암호화) 미적용"],
      [/^Private endpoint should be configured for Azure Database for PostgreSQL/i, "PostgreSQL 서버 프라이빗 엔드포인트 미구성"],
      [/^Private endpoint should be configured for Key Vault/i, "Key Vault 프라이빗 엔드포인트 미구성"],
      [/^All network ports should be restricted/i, "VM 네트워크 포트 제한 없음"],
      [/^Authentication to Linux machines should require SSH keys/i, "Linux VM SSH 키 인증 미사용"],
      [/^Azure Backup should be enabled for Virtual Machines/i, "VM Azure Backup 백업 비활성화"],
      [/^Azure Policy Add-on for Kubernetes service/i, "AKS Azure Policy 추가 기능 미설치"],
      [/^Azure registry container images should have vulnerabilities resolved/i, "컨테이너 레지스트리 이미지 취약점 미조치"],
      [/^Container registries should not allow unrestricted network access/i, "컨테이너 레지스트리 네트워크 접근 제한 없음"],
      [/^Container registries should use private link/i, "컨테이너 레지스트리 Private Link 미사용"],
      [/^IP Forwarding on your virtual machine should be disabled/i, "VM IP 전달이 켜져 있음"],
      [/^Key vaults should have deletion protection enabled/i, "Key Vault 삭제 보호 비활성화"],
      [/^Linux machines should meet requirements for the Azure compute security baseline/i, "Linux VM 컴퓨팅 보안 기준선 미준수"],
      [/^Machines should have secret findings resolved/i, "서버에서 발견된 비밀 정보 미조치"],
      [/^Management ports of virtual machines should be protected with just-in-time/i, "VM 관리 포트 JIT(적시) 접근 제어 미적용"],
      [/^Management ports should be closed/i, "VM 관리 포트가 열려 있음"],
      [/^Resource logs in Azure Kubernetes Service should be enabled/i, "AKS 리소스 로그 비활성화"],
      [/^SQL servers on machines should have vulnerability findings resolved/i, "VM 내 SQL Server 취약점 미조치"],
      [/^Storage accounts should restrict network access/i, "스토리지 계정 네트워크 접근 제한 없음"],
      [/^Subnets should be associated with a Network Security Group/i, "서브넷 NSG 미연결"],
      [/^System updates should be installed/i, "VM 시스템 업데이트 미적용"],
      [/^Virtual machines and virtual machine scale sets should have encryption at host/i, "VM·VMSS 호스트 기반 암호화 비활성화"],
      [/^(?:\[Preview\]:\s*)?All Internet traffic should be routed via your deployed Azure Firewall/i, "인터넷 트래픽이 Azure Firewall을 거치지 않음"],
      [/^(?:\[Preview\]:\s*)?Azure PostgreSQL flexible server should have Microsoft Entra Only/i, "PostgreSQL 유연한 서버 Entra 전용 인증 미사용"],
      [/^(?:\[Preview\]:\s*)?Guest Attestation extension should be installed/i, "VM 게스트 증명 확장 미설치"],
      [/^(?:\[Preview\]:\s*)?Linux virtual machines should use only signed/i, "Linux VM 신뢰할 수 있는 부팅 미적용"],
      [/^postgresql-server\.high-availability\s*[\u2014-]\s*/i, "PostgreSQL 서버 고가용성(HA) 비활성화"],
      [/^secret-store\.diagnostic-settings-required\s*[\u2014-]\s*/i, "Key Vault 진단 로그 설정 누락"],
      [/^object-storage\.private-endpoint\.required\s*[\u2014-]\s*/i, "스토리지 계정 프라이빗 엔드포인트 미구성"],
      [/^object-storage\.https-only\.required\s*[\u2014-]\s*/i, "스토리지 계정 HTTPS 전용 전송 비활성화"],
      // What became of a change that FDAI proposed or made.
      [/^The inventory does not show that a change was undone/i, "변경을 되돌렸는지 인벤토리에서 확인되지 않음"],
      [/^A failed change was not rolled back, and its action/i, "실패한 변경을 되돌리지 못했고 조치를 관찰 전용으로 바꿈"],
      [/^An approved change failed, and its action/i, "승인한 변경이 실패해 조치를 관찰 전용으로 바꿈"],
      [/^A change did not work and was rolled back, and its action/i, "변경이 실패해 이전 상태로 되돌리고 조치를 관찰 전용으로 바꿈"],
      [/^A resource got worse after a change, and its action/i, "변경한 뒤 리소스 상태가 나빠져 조치를 관찰 전용으로 바꿈"],
      [/^A failed change was not rolled back/i, "실패한 변경을 되돌리지 못함"],
      [/^A change was not undone because somebody changed the resource again/i, "다른 변경이 있어 되돌리지 않음"],
      [/^A change took effect, but the health of its resource is not known/i, "변경은 적용됐지만 리소스 상태를 확인하지 못함"],
      [/^The effect of a change is unknown/i, "변경의 결과를 확인하지 못함"],
      [/^A proposed change did not meet its safeguards/i, "제안한 변경이 안전 조건을 통과하지 못함"],
      [/^An approved change failed/i, "승인한 변경이 실패함"],
      [/^A change did not work and was rolled back/i, "변경이 실패해 이전 상태로 되돌림"],
      [/^A proposed change waited too long for a safeguard/i, "제안한 변경이 안전 조건을 기다리다 끝남"],
      [/^Nobody decided on a proposed change/i, "제안한 변경에 아무도 결정하지 않음"],
      // Finding ids keep only the first part of a long sentence, so these stop where the id stops.
      [/^Container registries should not allow unrestricted netwo/i, "컨테이너 레지스트리 네트워크 접근 제한 없음"],
      [/^Azure Container Apps should not be exposed to the public/i, "Container Apps 인터넷 공개 노출 감지"],
      [/^Virtual networks should be protected by Azure Firewall/i, "가상 네트워크를 Azure Firewall이 보호하지 않음"],
      [/^Microsoft foundry resources should use Azure private lin/i, "AI 서비스 Private Link 미사용"],
      [/^Microsoft foundry resources should restrict network acce/i, "AI 서비스 네트워크 접근 제한 없음"],
      [/^Diagnostic logs in Key Vault should be enabled/i, "Key Vault 진단 로그 비활성화"],
      [/^Guest configuration extension should be installed on mac/i, "VM 게스트 구성 확장 미설치"],
      [/^Access to storage accounts with firewall and virtual net/i, "방화벽을 쓰는 스토리지 계정의 접근 설정 확인 필요"],
      [/^Storage account should use a private link connection/i, "스토리지 계정 Private Link 미사용"],
      [/^Linux virtual machines should enable Azure Disk Encrypti/i, "Linux VM 디스크 암호화(ADE·호스트 암호화) 미적용"],
      [/^Virtual machines and virtual machine scale sets should h(?!ave [^e])/i, "VM·VMSS 호스트 기반 암호화 비활성화"],
      [/^Email notification to subscription owner for high severi/i, "구독 소유자에게 심각한 보안 경고 메일이 가지 않음"],
      [/^Email notification for high severity alerts should be en/i, "심각한 보안 경고 메일 알림 비활성화"],
      [/^Subscriptions should have a contact email address for se/i, "구독에 보안 담당자 이메일 없음"],
      [/^Microsoft Defender for SQL should be enabled for unprote/i, "PostgreSQL 유연한 서버용 SQL Defender 미적용"],
      [/^Microsoft Defender for open[ -]source relational databases/i, "오픈소스 관계형 DB용 Defender 보호 플랜 비활성화"],
      [/^Microsoft Defender for Resource Manager should be enable/i, "Resource Manager용 Microsoft Defender 보호 플랜 비활성화"],
      [/^Microsoft Defender for Storage plan should be enabled wi/i, "스토리지용 Defender 플랜(악성코드 검사·민감 데이터 위협 탐지) 비활성화"],
      [/^Azure Database for PostgreSQL flexible server should hav/i, "PostgreSQL 유연한 서버 보안 설정 미적용"],
    ];

    const opsKo = (table, key) => (Object.prototype.hasOwnProperty.call(table, key) ? table[key][0] : "");

    /** Name of a catalog rule, or "" when the id is not a known rule. */
    function opsRuleNameKo(raw) {
      const id = String(raw || "").trim().toLowerCase().replace(/^(?:rule:|analyzer:)/, "");
      const cve = opsCveOfRule(id);
      return cve ? `${cve} 취약점` : opsKo(OPS_RULE_TEXT, id);
    }

    /** The English name of the same rule. */
    function opsRuleNameEn(raw) {
      const id = String(raw || "").trim().toLowerCase().replace(/^(?:rule:|analyzer:)/, "");
      const cve = opsCveOfRule(id);
      return cve ? `${cve} vulnerability` : (Object.prototype.hasOwnProperty.call(OPS_RULE_TEXT, id) && OPS_RULE_TEXT[id][1]) || "";
    }

    /** CVE number of a vulnerability that Defender for Cloud reported, or "" for a rule. */
    function opsCveOfRule(raw) {
      const cve = String(raw || "").trim().match(/^(?:rule:)?defender\.cve\.(cve-\d{4}-\d+)$/i);
      return cve ? cve[1].toUpperCase() : "";
    }

    /** What the check found, or "" when the stored code is unknown. */
    function opsReasonKo(raw) {
      const code = String(raw || "").trim();
      const tag = code.match(/^missing_required_tag:\s*(.+)$/i);
      if (tag) return `필수 태그 ${tag[1]} 없음`;
      const tls = code.match(/^min_tls_below:\s*(.+)$/i);
      if (tls) return `최소 TLS 버전이 ${tls[1]}보다 낮음`;
      return opsKo(OPS_REASON_TEXT, code.toLowerCase());
    }

    /** The measured share of errors in one kind of log, "log_error_rate_syslog", as `[Korean, English]`, or null. */
    function opsLogSignal(raw) {
      const log = String(raw || "").match(/^(?:resource_)?log_error_rate_(\w+)$/i)?.[1];
      return log ? [`${log} 로그의 오류 비율`, `Error rate in the log ${log}`] : null;
    }

    /**
     * A measured share of failed log lines such as "log_error_rate_x is 0.0015, usually 0.0", as
     * [Korean, English], or null. The share is 0 to 1 and reads as a percentage. Records from before
     * small shares were kept hold "0.0" for everything below 5%.
     */
    function opsLogReading(text) {
      const m = String(text || "").match(/^(\w+) is ([\d.]+), usually ([\d.]+)$/);
      const name = m && opsLogSignal(m[1]);
      if (!name) return null;
      if (Number(m[2]) === 0) return [`${name[0]}이 평소보다 높음 (5% 미만)`, `${name[1]} higher than usual (below 5%)`];
      const share = (value) => `${Number((Number(value) * 100).toPrecision(6))}%`;
      return [`${name[0]} ${share(m[2])}, 평소 ${share(m[3])}`, `${name[1]} ${share(m[2])}, usually ${share(m[3])}`];
    }

    /** Headline of a breached policy: "... 준수 미준수" would say both. A vulnerability is not a policy. */
    function opsUnmetPolicyKo(name) {
      if (/^CVE-[\d-]+ 취약점$/.test(String(name || ""))) return String(name);
      return `${String(name || "").replace(/\s*준수$/, "")} 미준수`;
    }

    /** Korean headline of a recorded posture sentence, or "" when the sentence is unknown. */
    function opsPostureTitleKo(raw) {
      const s = String(raw || "").trim().replace(/^Azure Policy NonCompliant:\s*/i, "");
      const known = DEFENDER_TITLE_KO.find(([rx]) => rx.test(s));
      if (known) return known[1];
      const plan = s.match(/^Microsoft Defender for ([^|(]+?)(?:\s+plan)?\s+should be enabled/i);
      return plan ? `${plan[1].trim()}용 Microsoft Defender 보호 플랜 비활성화` : "";
    }
    // </fdai-rule-text>

    (() => {
      const catalog = {
        "VM 관리 포트 차단": "VM management ports closed",
        "스토리지 계정 보안 전송(HTTPS) 필수": "Storage account requires secure transfer (HTTPS)",
        "스토리지 계정 공용 네트워크 접근 차단": "Storage account blocks public network access",
        "Linux VM 컴퓨팅 보안 기준선 준수": "Linux VM compute security baseline",
        "VM·VMSS 호스트 기반 암호화(EncryptionAtHost)": "Encryption at host for VMs and scale sets",
        "Azure Firewall 보호 구성": "Traffic protected by Azure Firewall",
        "VM Azure Backup 백업 활성화": "Azure Backup for the VM",
        "컨테이너 레지스트리(ACR) 취약점 평가": "Container registry (ACR) vulnerability assessment",
        "Linux VM 신뢰할 수 있는 부팅(Trusted Boot)": "Linux VM trusted boot",
        "서버 시크릿 노출 점검": "No exposed secrets on servers",
        "서버 취약점 평가 적용": "Vulnerability assessment for servers",
        "Linux VM SSH 키 인증 강제": "SSH keys required on Linux VM",
        "VM 내 SQL Server 취약점 평가 조치": "SQL Server on VM vulnerabilities resolved",
        "VM 게스트 구성(Guest Config) 확장 설치": "Guest Configuration extension installed on the VM",
        "Linux 디스크 암호화 구성": "Linux disk encryption",
        "VM 시스템 보안 업데이트 적용": "System security updates installed on the VM",
        "Linux VM 게스트 증명 확장 설치": "Linux VM Guest Attestation extension installed",
        "컨테이너 레지스트리(ACR) 네트워크 접근 제한": "Container registry (ACR) network access restricted",
        "서브넷 NSG 연결": "Subnet associated with an NSG",
        "Key Vault 리소스 로그 사용": "Key Vault resource logs enabled",
        "Key Vault 비밀 만료일 설정": "Expiration date on Key Vault secrets",
        "Key Vault 삭제 보호": "Key Vault deletion protection",
        "Key Vault Private Link 사용": "Private Link for Key Vault",
        "스토리지 계정 네트워크 접근 제한": "Storage account network access restricted",
        "스토리지 계정 가상 네트워크 규칙 사용": "Virtual network rules on the storage account",
        "AI 서비스 Private Link 사용": "Private Link for AI services",
        "AI 서비스 네트워크 접근 제한": "AI services network access restricted",
        "VM IP 전달 차단": "IP forwarding turned off on the VM",
        "구독 보안 담당자 이메일 등록": "Security contact email on the subscription",
        "심각한 보안 경고 메일 알림": "Email for high severity security alerts",
        "구독 소유자에게 심각한 보안 경고 메일 알림": "Email to the subscription owner for high severity alerts",
        "컨테이너 레지스트리(ACR) Private Link 사용": "Container registry (ACR) uses Private Link",
        "AKS Azure Policy 추가 기능 설치": "Azure Policy add-on installed on AKS",
        "AKS 리소스 로그 사용": "AKS resource logs enabled",
        "App Service 관리 ID 사용": "Managed identity for App Service",
        "App Service 리소스 로그 사용": "App Service resource logs enabled",
        "스토리지 계정 Private Link 사용": "Private Link for the storage account",
        "VM 네트워크 포트 제한": "VM network ports restricted",
        "VM 관리 포트 JIT(적시) 접근 제어": "Just-in-time access to VM management ports",
        "Container Apps 인증 비활성화": "Authentication is off for Container Apps",
        "Container Apps 인터넷 공개 노출 감지": "Container Apps is exposed to the public internet",
        "VM 시스템 업데이트 주기 점검 미설정": "Periodic system update checks are not set for the VM",
        "PostgreSQL 서버 프라이빗 엔드포인트 미구성": "Private endpoint is not set for the PostgreSQL server",
        "Key Vault 프라이빗 엔드포인트 미구성": "Private endpoint is not set for Key Vault",
        "VM 네트워크 포트 제한 없음": "VM network ports are not restricted",
        "Linux VM SSH 키 인증 미사용": "Linux VM does not require SSH keys",
        "VM Azure Backup 백업 비활성화": "Azure Backup is off for the VM",
        "AKS Azure Policy 추가 기능 미설치": "Azure Policy add-on is not installed on AKS",
        "컨테이너 레지스트리 이미지 취약점 미조치": "Container registry images have open vulnerabilities",
        "컨테이너 레지스트리 네트워크 접근 제한 없음": "Container registry network access is not restricted",
        "컨테이너 레지스트리 Private Link 미사용": "Container registry does not use Private Link",
        "VM IP 전달이 켜져 있음": "IP forwarding is on for the VM",
        "Key Vault 삭제 보호 비활성화": "Deletion protection is off for Key Vault",
        "Linux VM 컴퓨팅 보안 기준선 미준수": "Linux VM does not meet the compute security baseline",
        "서버에서 발견된 비밀 정보 미조치": "Secrets found on the server are not resolved",
        "VM 관리 포트 JIT(적시) 접근 제어 미적용": "VM management ports have no just-in-time access control",
        "VM 관리 포트가 열려 있음": "VM management ports are open",
        "AKS 리소스 로그 비활성화": "AKS resource logs are off",
        "VM 내 SQL Server 취약점 미조치": "SQL Server on the VM has open vulnerabilities",
        "스토리지 계정 네트워크 접근 제한 없음": "Storage account network access is not restricted",
        "서브넷 NSG 미연결": "Subnet has no network security group",
        "VM 시스템 업데이트 미적용": "System updates are not installed on the VM",
        "VM·VMSS 호스트 기반 암호화 비활성화": "Encryption at host is off for the VM or scale set",
        "인터넷 트래픽이 Azure Firewall을 거치지 않음": "Internet traffic does not go through Azure Firewall",
        "PostgreSQL 유연한 서버 Entra 전용 인증 미사용": "PostgreSQL flexible server does not use Entra-only authentication",
        "VM 게스트 증명 확장 미설치": "Guest Attestation extension is not installed on the VM",
        "Linux VM 신뢰할 수 있는 부팅 미적용": "Linux VM does not use only trusted boot components",
      };
      [OPS_RULE_TEXT, OPS_REASON_TEXT].forEach((table) => {
        Object.values(table).forEach(([ko, en]) => { catalog[ko] = en; });
      });
      Object.values(OPS_RULE_TEXT).forEach(([ko, en]) => { catalog[`${ko} 미준수`] = `${en} not met`; });
      Object.values(AZURE_POLICY_DEF_KO).forEach((ko) => { if (catalog[ko]) catalog[opsUnmetPolicyKo(ko)] ??= `${catalog[ko]} not met`; });
      const rules = [
        [/^필수 태그 (.+) 없음$/, (_, tag) => `Required tag ${tag} is missing`],
        [/^최소 TLS 버전이 (.+)보다 낮음$/, (_, ver) => `Minimum TLS version is below ${ver}`],
      ];
      if (typeof window.fdaiV1I18n?.registerCatalog === "function") window.fdaiV1I18n.registerCatalog(catalog);
      else (window.__FDAI_I18N_DOMAIN_CATALOGS__ = window.__FDAI_I18N_DOMAIN_CATALOGS__ || []).push(catalog);
      if (typeof window.fdaiV1I18n?.registerRules === "function") window.fdaiV1I18n.registerRules(rules);
      else (window.__FDAI_I18N_DOMAIN_RULES__ = window.__FDAI_I18N_DOMAIN_RULES__ || []).push(rules);
    })();
