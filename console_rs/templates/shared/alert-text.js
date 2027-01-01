// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    /* ---------------- WHAT AN ALERT MEANS, SHARED BY THE OPERATIONS AND OVERVIEW SCREENS ---------------- */
    // <fdai-alert-text>
    /**
     * What a recorded operation did and what to check next, as facts only: the threat name stored
     * with the alert is a guess about the intent. `[pattern, title, next step]`, each text `[ko, en]`.
     */
    const OPS_ALERT_OPERATION_TEXT = [
      [/federatedIdentityCredentials\/write/i,
        ["관리 ID에 외부 연동 자격 증명 추가", "Federated credential added to a managed identity"],
        ["추가한 사람과 발급자(issuer)를 확인하고, 의도한 연동이 아니면 자격 증명을 삭제하세요.", "Check who added it and which issuer it trusts. Delete the credential if the trust is not intended."]],
      [/roleAssignments\/write/i,
        ["역할 할당 추가 또는 변경", "Role assignment added or changed"],
        ["할당된 역할과 주체가 의도한 것인지 확인하고, 필요 없는 권한이면 할당을 제거하세요.", "Check that the role and the principal are intended. Remove the assignment if the access is not needed."]],
      [/roleDefinitions\/write/i,
        ["사용자 지정 역할 생성 또는 변경", "Custom role created or changed"],
        ["추가된 권한이 필요한 만큼인지 확인하고, 넓은 권한은 줄이세요.", "Check that the added permissions are needed, and narrow the ones that are too broad."]],
      [/policyAssignments\/delete|policyExemptions\/write/i,
        ["정책 할당 삭제 또는 예외 추가", "Policy assignment deleted or exemption added"],
        ["승인된 변경인지 확인하고, 아니면 정책 할당을 되돌리세요.", "Check that the change was approved. Restore the policy assignment if it was not."]],
      [/storageAccounts\/(?:listAccountSas|listServiceSas|listKeys|regenerateKey)/i,
        ["스토리지 계정 키 또는 SAS 조회", "Storage account key or SAS listed"],
        ["조회한 주체가 허용된 자동화인지 확인하고, 모르는 주체이면 계정 키를 교체하세요.", "Check that the caller is an approved automation. Rotate the account keys if you do not know the caller."]],
      [/(?:virtualMachines|virtualMachineScaleSets|machines)\/extensions\//i,
        ["가상 머신 확장 설치 또는 변경", "VM extension installed or changed"],
        ["설치한 사람과 확장 종류를 확인하고, 계획된 작업이 아니면 확장을 제거하세요.", "Check who installed it and which extension it is. Remove it if the work was not planned."]],
      [/(?:virtualMachines|virtualMachineScaleSets|machines)\/runCommands?\//i,
        ["가상 머신에서 원격 명령 실행", "Remote command run on a virtual machine"],
        ["실행한 사람과 명령 내용을 확인하고, 계획된 작업이 아니면 가상 머신의 변경 내역을 조사하세요.", "Check who ran it and which command it was. Investigate the virtual machine if the work was not planned."]],
      [/(?:vaults|managedHSMs)\/(?:delete|purge)/i,
        ["Key Vault 또는 관리형 HSM 삭제", "Key Vault or managed HSM deleted"],
        ["계획된 삭제인지 확인하고, 아니면 소프트 삭제 보존 기간 안에 복구하세요.", "Check that the deletion was planned. If not, recover it within the soft-delete retention period."]],
      [/operationalInsights\/workspaces\/delete|dataCollectionRules\/delete/i,
        ["로그 저장소 또는 데이터 수집 규칙 삭제", "Log store or data collection rule deleted"],
        ["계획된 삭제인지 확인하고, 아니면 작업 영역을 복구해 로그 수집을 이어 가세요.", "Check that the deletion was planned. If not, recover the workspace so that logs are collected again."]],
      [/publicIPAddresses\/write/i,
        ["공용 IP 생성 또는 변경", "Public IP address created or changed"],
        ["이 공용 IP가 필요한지 확인하고, 아니면 연결을 해제하고 삭제하세요.", "Check that this public IP is needed. If not, detach and delete it."]],
      [/virtualNetworkPeerings\/write/i,
        ["가상 네트워크 피어링 추가 또는 변경", "Virtual network peering added or changed"],
        ["연결된 상대 네트워크가 의도한 대상인지 확인하세요.", "Check that the peered network is the intended one."]],
      [/raiPolicies\/write/i,
        ["AI 콘텐츠 필터 정책 변경", "AI content filter policy changed"],
        ["바뀐 콘텐츠 필터 정책이 승인된 설정인지 확인하세요.", "Check that the changed content filter policy is an approved setting."]],
      [/defenderForAISettings\/(?:delete|write)/i,
        ["AI 서비스의 Defender 보호 설정 변경", "Defender protection of an AI service changed"],
        ["이 AI 서비스의 Defender 보호가 켜져 있는지 확인하고, 꺼졌으면 다시 켜세요.", "Check that Defender still protects this AI service. Turn it on again if it is off."]],
      [/cognitiveServices\/accounts\/deployments\/write/i,
        ["AI 모델 배포 추가 또는 변경", "AI model deployment added or changed"],
        ["승인된 모델 배포인지 확인하세요.", "Check that the model deployment is approved."]],
      [/diagnosticSettings\/(?:delete|write)/i,
        ["진단 설정 변경 또는 삭제", "Diagnostic setting changed or deleted"],
        ["로그가 계속 수집되는지 확인하고, 끊겼으면 진단 설정을 되돌리세요.", "Check that logs are still collected. Restore the diagnostic setting if they are not."]],
      [/networkSecurityGroups|azureFirewalls|firewallPolicies/i,
        ["네트워크 보안 규칙 변경", "Network security rule changed"],
        ["인터넷에 열린 포트가 없는지 규칙을 확인하세요.", "Check the rules for ports that are open to the internet."]],
      [/locks\/delete/i,
        ["리소스 잠금 삭제", "Resource lock deleted"],
        ["계획된 작업인지 확인하고, 작업이 끝났으면 잠금을 다시 설정하세요.", "Check that the work was planned, and set the lock again when it is done."]],
      [/disks\/beginGetAccess|snapshots\/beginGetAccess|retrieveSasUris/i,
        ["디스크·스냅샷 내보내기 링크 발급", "Disk or snapshot export link issued"],
        ["발급한 주체가 백업 같은 정해진 작업인지 확인하고, 아니면 링크를 회수하세요.", "Check that the caller is a known job such as a backup. If not, revoke the link."]],
      [/elevateAccess\/action/i,
        ["구독 전체 관리 권한으로 상승", "Access elevated to all subscriptions"],
        ["상승한 사람과 이유를 확인하고, 작업이 끝났으면 상승된 권한을 제거하세요.", "Check who elevated and why. Remove the elevated access when the work is finished."]],
      [/listClusterAdminCredential|accessProfiles\/listCredential/i,
        ["AKS 관리자 자격 증명 조회", "AKS admin credential read"],
        ["조회한 주체를 확인하고, 모르는 주체이면 클러스터 인증서를 교체하세요.", "Check the caller. Rotate the cluster certificates if you do not know the caller."]],
      [/managedClusters\/runCommand|containers\/exec\/action/i,
        ["컨테이너에서 원격 명령 실행", "Remote command run in a container"],
        ["실행한 사람과 명령이 계획된 작업인지 확인하세요.", "Check that the person and the command belong to planned work."]],
      [/listKeys|regenerateKey|listCredentials|publishxml|listPublishingCredentials|sites\/(?:slots\/)?config\/(?:appsettings\/)?list/i,
        ["키 또는 자격 증명 조회·재발급", "Keys or credentials read or regenerated"],
        ["작업한 주체를 확인하고, 모르는 주체이면 키를 교체하세요.", "Check the caller. Rotate the keys if you do not know the caller."]],
      [/basicPublishingCredentialsPolicies\/write/i,
        ["App Service 기본 인증 설정 변경", "App Service basic authentication setting changed"],
        ["기본 인증이 켜졌는지 확인하고, 필요 없으면 끄세요.", "Check whether basic authentication was turned on, and turn it off if it is not needed."]],
      [/sites\/(?:slots\/)?start\/action/i,
        ["App Service 앱 시작", "App Service app started"],
        ["의도한 시작인지 확인하고, 아니면 앱을 다시 중지하세요.", "Check that the start was intended. If not, stop the app again."]],
      [/protectedItems\/delete|backupInstances\/delete/i,
        ["백업 항목 삭제", "Backup item deleted"],
        ["계획된 삭제인지 확인하고, 아니면 일시 삭제 보존 기간 안에 복구하세요.", "Check that the deletion was planned. If not, restore it within the soft-delete period."]],
      [/backupConfig\/write|recoveryServices\/vaults\/write|backupVaults\/write/i,
        ["백업 보관소 설정 변경", "Backup vault setting changed"],
        ["일시 삭제와 변경 불가 설정이 약해지지 않았는지 확인하세요.", "Check that soft delete and immutability were not weakened."]],
      [/accessPolicies\/write/i,
        ["Key Vault 접근 정책 변경", "Key Vault access policy changed"],
        ["추가된 주체와 권한이 필요한 것인지 확인하세요.", "Check that the added principal and permissions are needed."]],
      [/registrationAssignments\/write|registrationDefinitions\/write/i,
        ["외부 테넌트에 관리 권한 위임", "Management access delegated to another tenant"],
        ["위임받는 테넌트가 승인된 곳인지 확인하고, 아니면 위임을 삭제하세요.", "Check that the other tenant is approved. If not, delete the delegation."]],
      [/automationAccounts\/|deploymentScripts\/write/i,
        ["자동화 스크립트 생성 또는 변경", "Automation script created or changed"],
        ["스크립트 내용과 실행 권한이 의도한 것인지 확인하세요.", "Check that the script and the identity it runs as are intended."]],
      [/activityLogAlerts\/|scheduledQueryRules\/|actionGroups\//i,
        ["경보 규칙 또는 수신 대상 변경", "Alert rule or its recipients changed"],
        ["경보가 계속 켜져 있고 수신 대상이 맞는지 확인하세요.", "Check that the alert is still on and its recipients are correct."]],
      [/workspaces\/purge\/action/i,
        ["로그 데이터 영구 삭제 요청", "Permanent deletion of log data requested"],
        ["요청한 사람과 이유를 확인하세요. 삭제된 로그는 복구할 수 없습니다.", "Check who requested it and why. Deleted logs cannot be restored."]],
      [/dataCollectionRuleAssociations\/delete/i,
        ["데이터 수집 규칙 연결 해제", "Data collection rule association deleted"],
        ["해당 리소스의 로그가 계속 수집되는지 확인하세요.", "Check that logs from the resource are still collected."]],
      [/operationalInsights\/workspaces\/(?:tables\/)?write/i,
        ["로그 작업 영역 설정 변경", "Log workspace setting changed"],
        ["보존 기간과 하루 수집 한도가 줄지 않았는지 확인하세요.", "Check that the retention and the daily cap were not lowered."]],
      [/virtualNetworks\/(?:subnets\/)?write/i,
        ["가상 네트워크 설정 변경", "Virtual network setting changed"],
        ["서브넷의 네트워크 보안 그룹과 경로가 그대로인지 확인하세요.", "Check that the network security group and routes of the subnet are unchanged."]],
      [/virtualMachines\/write|virtualMachineScaleSets\/write|agentPools\/write/i,
        ["가상 머신 또는 노드 풀 생성·변경", "Virtual machine or node pool created or changed"],
        ["만든 사람과 크기, 용도가 계획과 맞는지 확인하세요.", "Check that the creator, the size and the purpose match the plan."]],
      [/(?:accounts|sites|slots|storageAccounts|vaults|databaseAccounts|servers|flexibleServers)\/write/i,
        ["리소스 설정 변경", "Resource setting changed"],
        ["공용 네트워크 접근과 인증 설정이 의도한 값인지 확인하세요.", "Check that the public network access and authentication settings are intended."]],
    ];
    /** Checks of the mandatory monitoring that do not record an operation, by category. */
    const OPS_MONITOR_CHECK_TEXT = {
      "ex-03": [
        ["짧은 시간에 반복된 키 조회", "Keys listed repeatedly in a short time"],
        ["조회한 주체를 활동 로그에서 확인하고, 모르는 주체이면 키를 교체하세요.", "Find the caller in the activity log. Rotate the keys if you do not know the caller."],
      ],
      "ex-11": [
        ["필수 Defender for Cloud 플랜 미활성화", "Required Defender for Cloud plans are off"],
        ["비용을 확인한 뒤 필요한 플랜을 켜거나, 쓰지 않는 이유를 예외로 기록하세요.", "Check the cost, then turn on the plans you need or record why they are not used."],
      ],
      "ex-12": [
        ["짧은 시간에 많은 리소스 삭제", "Many resources deleted in a short time"],
        ["계획된 정리 작업인지 확인하고, 아니면 해당 계정의 접근을 먼저 막으세요.", "Check that this was a planned cleanup. If not, block the account first."],
      ],
      "al-17": [
        ["Defender for Cloud 요금제 변경", "Defender for Cloud plan changed"],
        ["Azure Portal에서 현재 요금제를 확인하고, 의도하지 않은 변경이면 되돌리세요.", "Check the current plan in the Azure portal, and restore it if the change was not intended."],
      ],
      "al-08": [
        ["승인되지 않은 구독·리전에 AI 서비스 계정 생성·변경", "AI service account created or changed in an unapproved subscription or region"],
        ["계획된 작업인지 확인하고, 맞으면 그 구독과 리전을 승인 목록에 추가하세요.", "Check that the work was planned. If so, add the subscription and region to the approved list."],
      ],
      "al-20": [
        ["승인되지 않은 AI 모델·용량 배포", "AI model or capacity deployed without approval"],
        ["승인된 모델과 용량인지 확인하고, 아니면 배포를 삭제하세요.", "Check that the model and the capacity are approved. If not, delete the deployment."],
      ],
      "pq-02": [
        ["공용 IP 신규 생성", "New public IP address"],
        ["이 공용 IP가 필요한지 확인하고, 아니면 연결을 해제하고 삭제하세요.", "Check that this public IP is needed. If not, detach and delete it."],
      ],
      "pq-03": [
        ["App Service 설정 이탈", "Changed App Service setting"],
        ["앱 설정 WEBSITE_RUN_FROM_PACKAGE와 SCM 기본 인증 값을 기준과 비교하세요.", "Compare the WEBSITE_RUN_FROM_PACKAGE setting and SCM basic authentication with the standard."],
      ],
      activity_log_coverage_gap: [
        ["활동 로그 수집 범위 누락", "Activity log coverage gap"],
        ["읽을 수 없는 구독의 작업 영역 권한과 활동 로그 내보내기 설정을 확인하세요.", "Check workspace access and the activity log export for the subscriptions that cannot be read."],
      ],
    };
    /** Names of the other required checks, for alerts that recorded no operation. */
    const OPS_MONITOR_NAME_TEXT = {
      "al-01": ["게시 프로필 내려받기", "Publish profile download"],
      "al-02": ["게시 자격 증명 조회", "Publishing credentials listed"],
      "al-03": ["앱 설정 조회", "App settings listed"],
      "al-04": ["Function 호스트 키 조회", "Function host keys listed"],
      "al-05": ["앱 시작", "App started"],
      "al-06": ["역할 할당 추가 또는 변경", "Role assignment added or changed"],
      "al-07": ["VM 원격 명령 실행", "Remote command on a VM"],
      "al-09": ["App Service 또는 배포 슬롯 생성", "App Service or deployment slot created"],
      "al-10": ["네트워크 노출 변경", "Network exposure change"],
      "al-11": ["VM 원격 명령 리소스 생성", "Remote command resource created on a VM"],
      "al-12": ["최상위 권한 상승", "Elevated to the highest access"],
      "al-13": ["사용자 지정 역할 변경", "Custom role definition change"],
      "al-14": ["진단 설정 변경 또는 삭제", "Diagnostic setting changed or deleted"],
      "al-15": ["정책 할당 변경 또는 삭제", "Policy assignment changed or deleted"],
      "al-16": ["리소스 잠금 삭제", "Resource lock deletion"],
      "al-18": ["App Service 기본 인증 켜짐", "App Service basic authentication on"],
      "al-19": ["Azure OpenAI 키 조회 또는 재발급", "Azure OpenAI keys listed or regenerated"],
      "al-21": ["스토리지 계정 키 조회", "Storage account keys listed"],
      "pq-01": ["중지된 앱의 트래픽 또는 심야 급증", "Traffic on a stopped app, or a night-time spike"],
      "ex-01": ["로그인 이상", "Unusual sign-in"],
      "ex-02": ["MFA 없는 로그인", "Sign-in without MFA"],
      "ex-04": ["인터넷으로 나가는 통신 이상", "Unusual traffic to the internet"],
      "ex-05": ["고위험 작업", "High-risk operation"],
      "ex-06": ["짧은 시간의 비용 급증", "Cost spike in a short time"],
      "ex-07": ["앱 자격 증명 변경", "App credential changed"],
      "ex-08": ["앱 로그인 이상", "Unusual app sign-in"],
      "ex-09": ["Key Vault 비밀 조회 이상", "Unusual Key Vault secret access"],
      "ex-10": ["Azure OpenAI 사용량 이상", "Unusual Azure OpenAI use"],
      "al-22": ["디스크·스냅샷 외부 반출 링크 발급", "Disk or snapshot export link issued"],
      "al-23": ["AKS 관리자 자격 증명 조회·원격 명령 실행", "AKS admin credential or remote container command"],
      "al-24": ["백업 삭제·백업 보호 약화", "Backup deleted or backup protection weakened"],
      "al-25": ["Key Vault 접근 정책 변경·삭제·영구 삭제", "Key Vault access policy change, delete, or purge"],
      "al-26": ["관리 ID에 외부 연동 자격 증명 추가", "Federated credential added to a managed identity"],
      "al-27": ["외부 테넌트에 구독 관리 위임", "Subscription management delegated to another tenant (Lighthouse)"],
      "al-28": ["Automation 런북·웹훅·배포 스크립트 변경", "Automation runbook, webhook, or deployment script change"],
      "al-29": ["데이터·메시징·레지스트리·VPN·IoT 키 조회", "Data store, messaging, registry, VPN, or IoT key lookup"],
      "al-30": ["WAF·방화벽 정책 약화·삭제", "WAF or firewall policy weakened or deleted"],
      "al-31": ["미승인 GPU·고비용 VM 생성", "Unapproved GPU or high-cost compute"],
      "al-32": ["로그 저장소 삭제 또는 보존 기간 축소", "Log store deleted or its retention shortened"],
      "ex-13": ["Entra 관리자 역할 부여", "Entra privileged directory role assigned"],
      "ex-14": ["관리자에 의한 MFA 수단·임시 액세스 패스 등록", "MFA method or Temporary Access Pass registered by an admin"],
      "ex-15": ["페더레이션·테넌트 간 신뢰 변경", "Domain federation or cross-tenant trust changed"],
    };
    const OPS_ALERT_NEXT_TEXT = {
      resource_health_unavailable: ["Azure Portal의 리소스 상태에서 원인을 확인하고, 직접 중지한 리소스이면 이 알림을 확인 처리하세요.", "Check the cause under Resource health in the Azure portal. If you stopped the resource, acknowledge this alert."],
      resource_health_degraded: ["Azure Portal의 리소스 상태에서 원인을 확인하고, 이 리소스를 쓰는 업무가 느려졌는지 살펴보세요.", "Check the cause under Resource health in the Azure portal, and whether the work that uses the resource got slower."],
      backup_job_failure: ["Azure Portal의 백업 작업에서 실패 원인을 확인하고, 고친 뒤 작업을 다시 실행하세요.", "Check why it failed under Backup jobs in the Azure portal, fix that, and run the job again."],
      capacity_running_out: ["할당량이면 Azure Portal의 할당량에서 늘려 달라고 요청하세요. 서브넷이면 쓰지 않는 네트워크 연결을 지우거나 새 서브넷을 만드세요. 연결이 실패하면 NAT 게이트웨이에 공용 IP를 더하세요. App Service이면 앱이 연결을 다시 쓰게 고치거나 NAT 게이트웨이를 연결하세요. AI 모델이면 Foundry 포털에서 그 배포의 분당 토큰 한도를 올리세요.", "For a quota, ask for more under Quotas in the Azure portal. For a subnet, delete unused network interfaces or add a subnet. For failing connections, add a public IP to a NAT gateway. For App Service, let the app reuse its connections or connect a NAT gateway. For an AI model, raise the tokens per minute of the deployment in the Foundry portal."],
      credential_expiring: ["새로 만들어 바꾼 뒤, 이것을 쓰는 앱이 새 것을 읽는지 확인하세요. 자동 갱신을 켜 두었다면 왜 갱신되지 않았는지 확인하세요. 쓰지 않는 것이면 삭제하세요.", "Renew it, then check that the apps that use it read the new one. If it renews itself, check why that did not happen. Delete it if nobody uses it."],
      backup_vault_failed: ["Azure Portal에서 이 저장소의 상태와 최근 변경을 확인하세요. 이 저장소를 쓰는 백업도 함께 확인하세요.", "Check the state and the last change of this vault in the Azure portal, and the backups that use it."],
      nsg_risky_port: ["Azure Portal에서 이 규칙의 원본을 꼭 필요한 주소로 제한하고, 쓰지 않는 규칙이면 삭제하세요.", "In the Azure portal, limit the source of this rule to the addresses that need it. Delete the rule if nobody uses it."],
      resource_state_degraded: ["의도한 중지인지 확인하고, 아니면 리소스를 다시 시작하세요.", "Check that the stop was intended. If not, start the resource again."],
      metric_stress_critical: ["같은 시간대의 지표 추이를 확인하고, 계속 높으면 용량이나 호출량을 점검하세요.", "Check the metric trend for the same period. If it stays high, review capacity and call volume."],
      service_health_outage: ["영향받는 구독과 리소스를 확인하세요. 복구 안내는 Azure 서비스 상태에 있습니다.", "Check the affected subscriptions and resources. Azure Service Health shows the progress of the recovery."],
      cloud_security_posture_drift: ["의도한 설정인지 먼저 확인하고, 아니면 권장 설정에 맞게 바꾸세요.", "First check that the setting is intended. If not, change it to the recommended setting."],
      forseti_opa_violation: ["의도한 설정인지 먼저 확인하고, 아니면 기준에 맞게 바꾸세요.", "First check that the setting is intended. If not, change it to meet the rule."],
    };
    /** `[title, what was seen, next step]` of the alerts that carry evidence, not only a threshold. */
    const OPS_ALERT_EVIDENCE_TEXT = {
      resource_health_outage: [
        ["Azure가 확인한 리소스 장애", "Resource outage confirmed by Azure"],
        ["Azure가 계획되지 않은 장애로 보고했습니다.", "Azure reported an unplanned outage."],
        ["Azure Portal의 리소스 상태에서 원인과 복구 안내를 확인하세요.", "Check the cause and the recovery notice under Resource health in the Azure portal."],
      ],
      defender_security_alert: [
        ["Defender 보안 경고 (높음 이상)", "Defender security alert (High or above)"],
        ["Defender for Cloud가 공격 경고를 보냈습니다.", "Defender for Cloud raised an attack alert."],
        ["Defender for Cloud에서 공격 내용을 확인하고 대상 리소스를 격리할지 결정하세요.", "Review the attack in Defender for Cloud and decide whether to isolate the resource."],
      ],
      defender_security_signal: [
        ["Defender 보안 신호 (보통 이하)", "Defender security signal (Medium or below)"],
        ["Defender for Cloud가 의심스러운 활동을 알렸지만 침해는 확인되지 않았습니다.", "Defender for Cloud reported suspicious activity, but no compromise is confirmed."],
        ["예정된 작업이었는지 확인하고, 아니면 인시던트로 전환하세요.", "Check whether the activity was planned. If not, promote it to an incident."],
      ],
      honeytoken_touched: [
        ["미끼 자격 증명 사용", "Decoy credential used"],
        ["정상 작업에서는 쓰지 않는 미끼 자격 증명이나 주소가 사용되었습니다.", "A decoy credential or address that no normal work uses was used."],
        ["사용한 주체의 접근을 차단하고 같은 주체의 다른 활동을 확인하세요.", "Block the caller and check what else it did."],
      ],
      attack_stage_chain: [
        ["같은 주체의 공격 단계 연속 실행", "Attack stages by one actor"],
        ["한 주체가 1시간 안에 권한을 얻고, 로그를 지우고, 키를 조회했습니다.", "One actor gained privilege, removed logs, and read keys within one hour."],
        ["해당 주체의 접근을 차단하고 조회된 키를 교체하세요.", "Block the actor and replace the keys that were read."],
      ],
      log_volume_growth: [
        ["로그 양 급증", "Log volume growth"],
        ["하루에 요금이 나오는 로그의 양이 평소의 두 배를 넘었습니다.", "The billed logs of a day are more than twice the usual volume."],
        ["많이 늘어난 표를 보내는 리소스와 최근에 켠 로그를 확인하세요. 탐지에 쓰는 로그는 끄기 전에 필수 관제 화면을 확인하세요.", "Check which resources send the tables that grew and which logs were turned on recently. Look at the monitoring screen before you turn off a log that detection uses."],
      ],
      cost_anomaly_spike: [
        ["비용 급증", "Cost spike"],
        ["하루 비용이 평소보다 크게 늘었습니다.", "The cost of a day is far beyond the usual cost."],
        ["많이 늘어난 서비스에서 최근에 만들거나 크기를 바꾼 리소스를 확인하세요.", "Check the resources that were created or resized lately in the services that grew most."],
      ],
      log_error_burst: [
        ["로그 오류 급증", "Log error burst"],
        ["짧은 시간에 로그 오류가 크게 늘었습니다.", "Log errors rose sharply in a short time."],
        ["같은 시간대의 오류 로그와 최근 배포를 확인하세요.", "Check the error logs and the recent deployments of the same period."],
      ],
      two_layer_rca: [
        ["함께 나타난 이상 신호", "Related abnormal signals"],
        ["서로 관련된 이상 신호가 함께 나타났습니다. 원인으로 확인된 것은 아닙니다.", "Related abnormal signals appeared together. This is not a confirmed cause."],
        ["대상 리소스의 최근 변경과 지표를 확인하세요.", "Check the recent changes and metrics of the target resource."],
      ],
    };
    /** Evidence texts of an incident that was opened from an alert, or null. */
    function opsAlertEvidence(ruleId) {
      const kind = String(ruleId || "").replace(/^fdai\.alert\./, "");
      return Object.prototype.hasOwnProperty.call(OPS_ALERT_EVIDENCE_TEXT, kind) ? OPS_ALERT_EVIDENCE_TEXT[kind] : null;
    }
    const OPS_ALERT_NEXT_DEFAULT = ["대상 리소스의 최근 변경과 상태를 확인하세요.", "Check the recent changes and the state of the target resource."];
    /** What the metric means, because the platform name alone does not say it. */
    const OPS_ALERT_METRIC_TEXT = {
      serviceapihit: ["서비스 API 호출 수", "Service API calls"],
      serviceapilatency: ["서비스 API 지연 시간", "Service API latency"],
      "percentage cpu": ["CPU 사용률", "CPU usage"],
      cpu_percent: ["CPU 사용률", "CPU usage"],
      memory_percent: ["메모리 사용률", "Memory usage"],
      storage_percent: ["저장 공간 사용률", "Storage usage"],
    };

    /**
     * Name of the resource a person can look for: `[ko, en]`, or null when no target was recorded.
     * An assignment id or a hashed scope is not a name, so its parent or the subscription is used.
     */
    function opsAlertTarget(ref) {
      const raw = String(ref || "").trim().replace(/^resource:/i, "").replace(/\/+$/, "");
      if (!raw) return null;
      if (/^service-health:/i.test(raw)) return ["Azure 플랫폼", "Azure platform"];
      if (/activity-log-coverage$/i.test(raw)) return ["활동 로그 수집 범위", "Activity log collection"];
      const path = raw.replace(/\/providers\/microsoft\.authorization\/(?:roleassignments|roledefinitions|locks)\/[^/]+$/i, "");
      const sub = path.match(/^(?:scope-[0-9a-f]+\/)?\/?subscriptions\/([0-9a-f]{8})[^/]*$/i);
      if (sub) return [`구독 ${sub[1]}`, `subscription ${sub[1]}`];
      if (/^scope-[0-9a-f]+$/i.test(path)) return ["Azure 구독 전체", "the whole Azure subscription"];
      const group = path.match(/\/resource-?groups?\/([^/]+)$/i);
      if (group) return [`리소스 그룹 ${group[1]}`, `Resource group ${group[1]}`];
      const provider = path.match(/\/providers\/[^/]+\/((?:[^/]+\/[^/]+\/?)+)$/i);
      if (!provider) {
        const leaf = path.split("/").filter(Boolean).pop() || "";
        return leaf ? [leaf, leaf] : null;
      }
      const names = provider[1].replace(/^locations\/[^/]+\/(?=[^/]+\/)/i, "").split("/").filter((_, i) => i % 2 === 1);
      const last = names[names.length - 1];
      if (/^[0-9a-f]{8}-[0-9a-f-]{27}$/i.test(last)) {
        const rg = path.match(/\/resource-?groups?\/([^/]+)/i);
        const short = `${last.slice(0, 8)}...`;
        return rg ? [`${short} (리소스 그룹 ${rg[1]})`, `${short} (resource group ${rg[1]})`] : [short, short];
      }
      const text = names.length > 1 ? `${names[0]} / ${last}` : last;
      return [text, text];
    }

    /** `[name, what happened, next step]` of each kind of Azure Service Health event. */
    const OPS_HEALTH_TEXT = {
      serviceissue: {
        name: ["Azure 서비스 장애", "Azure service outage"],
        tell: ["Azure가 서비스 장애를 알렸습니다. 아직 끝나지 않았으며 복구는 Azure가 진행합니다.", "Azure reports a service outage. It is not over, and Azure works on the recovery."],
        next: ["영향받는 구독에서 이 서비스를 쓰는 업무가 정상인지 확인하고, 급하면 다른 지역으로 옮기세요. 복구 안내는 Azure 서비스 상태에 있습니다.", "Check that the work that uses this service in the affected subscriptions is fine, and move it to another region if it is urgent. Azure Service Health shows the progress of the recovery."],
      },
      plannedmaintenance: {
        name: ["Azure 예정 점검", "Azure planned maintenance"],
        tell: ["Azure가 예정된 점검을 알렸습니다. 점검 중에는 연결이 잠시 끊길 수 있습니다.", "Azure announced maintenance. Connections can drop for a moment while it runs."],
        next: ["점검 시간에 연결이 잠시 끊겨도 되는지 확인하고, 안 되면 Azure에서 점검 시간을 바꾸세요.", "Check that a short break is acceptable at that time. If not, change the maintenance time in Azure."],
      },
      healthadvisory: {
        name: ["Azure 서비스 공지", "Azure service advisory"],
        tell: ["Azure가 바뀌는 기능이나 지원 종료를 알렸습니다. 지금 장애가 난 것은 아닙니다.", "Azure announced a change or the end of support. Nothing is broken now."],
        next: ["Azure 서비스 상태에서 기한과 바꿀 내용을 확인하고 변경을 계획하세요.", "Check the deadline and what to change in Azure Service Health, and plan the change."],
      },
      securityadvisory: {
        name: ["Azure 보안 공지", "Azure security advisory"],
        tell: ["Azure가 이 구독과 관련된 보안 공지를 알렸습니다.", "Azure sent a security advisory for these subscriptions."],
        next: ["Azure 서비스 상태에서 권장 사항 내용을 읽고 필요한 조치를 하세요.", "Read the advisory in Azure Service Health and do what it asks."],
      },
      billing: {
        name: ["Azure 청구 안내", "Azure billing notice"],
        tell: ["Azure가 청구와 관련된 안내를 보냈습니다.", "Azure sent a notice about billing."],
        next: ["Azure 서비스 상태에서 안내 내용을 확인하세요.", "Read the notice in Azure Service Health."],
      },
      other: {
        name: ["Azure 서비스 알림", "Azure service notice"],
        tell: ["Azure가 이 구독에 관한 알림을 보냈습니다.", "Azure sent a notice for these subscriptions."],
        next: ["Azure 서비스 상태에서 안내 내용을 확인하세요.", "Read the notice in Azure Service Health."],
      },
    };

    Object.assign(OPS_ALERT_NEXT_TEXT, {
      service_health_planned_maintenance: OPS_HEALTH_TEXT.plannedmaintenance.next,
      service_health_advisory: OPS_HEALTH_TEXT.healthadvisory.next,
      service_health_security_advisory: OPS_HEALTH_TEXT.securityadvisory.next,
    });

    function opsHealthNotice(title) {
      const m = String(title || "").match(/^Azure Service Health (Active Outage|\w+):\s*(?:Active - )?(.+)$/i);
      if (!m) return null;
      // Every kind of notice was once recorded as an outage. A request for a change is none.
      const old = /outage/i.test(m[1]);
      return { type: !old ? m[1].toLowerCase() : /^Action required:/i.test(m[2]) ? "healthadvisory" : "serviceissue", notice: m[2] };
    }

    /** The lines that FDAI wrote below the first one of the alert text, each `[ko, en]`. */
    function opsHealthSaid(observation) {
      const line = (label) => {
        const m = String(observation || "").match(new RegExp(`^${label}: (.+)$`, "m"));
        return m ? [m[1].replace(/ and (\d+) more$/, " 외 $1개"), m[1]] : null;
      };
      return { subscriptions: line("Subscriptions"), services: line("Services"), regions: line("Regions") };
    }

    /** What an Azure Service Health alert affects, for a detail drawer: `{ targets, sections }`. */
    function opsHealthAffected(alert, when) {
      const it = alert?.affected;
      if (!it || !Array.isArray(it.subscriptions)) return null;
      const tx = window.FdaiParts.tx;
      const count = (n) => tx(`${n}개`, String(n));
      const place = (ref) => ({ name: tx(...(opsAlertTarget(ref) || [ref, ref])), ref });
      const many = it.subscriptions.length > 5;
      const time = (item) => {
        if (item.done) return tx("Azure 작업이 끝남", "Azure is done with it");
        if (!item.start || !/^plannedmaintenance$/i.test(it.event_type || "")) return "";
        const ahead = Date.parse(item.start) > Date.now();
        const span = item.end ? `${when(item.start)} ~ ${when(item.end)}` : when(item.start);
        return ahead ? tx(`예정: ${span}`, `Planned: ${span}`) : tx(`점검 시간: ${span}`, `Maintenance: ${span}`);
      };
      const items = (it.resources || []).map((item) => ({ ...place(item.ref), sub: time(item) }));
      const hidden = Math.max(0, Number(it.resource_count || 0) - items.length);
      const outside = Number(it.outside_count) || 0;
      const missing = {
        none: tx("Azure가 영향받는 리소스를 알려 주지 않았습니다. 위의 서비스와 지역을 쓰는 리소스가 있는지 직접 확인하세요.", "Azure did not say which resources are affected. Check whether your resources use the services and regions above."),
        restricted: tx("Azure가 영향받는 리소스를 보여 주지 않았습니다. 보안 공지의 리소스 목록은 별도 권한이 있어야 볼 수 있습니다.", "Azure did not show the affected resources. The list of a security advisory needs an extra Azure role."),
        unread: tx("영향받는 리소스 목록을 불러오지 못했습니다. 다음 점검에서 다시 읽습니다.", "The list of affected resources could not be read. The next check tries again."),
      }[it.resource_state];
      const note = [
        items.length || outside ? "" : missing,
        hidden ? tx(`이 밖에 ${hidden}개가 더 있습니다.`, `There are ${hidden} more.`) : "",
        outside ? tx(`FDAI가 보지 않도록 정한 리소스 그룹에도 ${outside}개가 있습니다.`, `Another ${outside} are in resource groups that FDAI does not watch.`) : "",
      ].filter(Boolean).join(" ");
      return {
        targets: many ? [] : it.subscriptions.map(place),
        sections: [
          many ? { title: tx("영향받는 구독", "Affected subscriptions"), count: count(it.subscriptions.length), list: it.subscriptions.map(place) } : null,
          { title: tx("영향받는 리소스", "Affected resources"), count: items.length ? count(Number(it.resource_count)) : "", text: note, list: items },
          it.ended_subscriptions?.length ? { title: tx("더 이상 영향이 없는 구독", "Subscriptions that are fine again"), count: count(it.ended_subscriptions.length), list: it.ended_subscriptions.map(place) } : null,
        ].filter(Boolean),
      };
    }

    /** Alerts that stand for many changes that FDAI provably made to its own resources. */
    const OPS_OWN_CHANGES = {
      fdai_installation_changes: {
        name: ["FDAI 설치가 만들거나 바꾼 리소스", "Resources made or changed by the FDAI installation"],
        tell: ["FDAI를 설치하면서 FDAI의 리소스 그룹에 생긴 변경을 하나로 묶었습니다. 설치한 계정이 한 일인지 활동 로그에서 하나씩 확인했습니다.", "These are the changes in the resource group of FDAI while it was installed. Each one was checked against the activity log and was made by the account that installed FDAI."],
      },
      fdai_installation_update: {
        name: ["FDAI 업데이트로 바뀐 리소스", "Resources changed by an FDAI update"],
        tell: ["FDAI를 업데이트하거나 업데이트할 수 있는지 점검하면서 생긴 변경을 하나로 묶었습니다. 설치한 계정이 한 일인지 활동 로그에서 확인했고, 새 이미지의 FDAI 서명도 확인했습니다.", "These are the changes of an FDAI update or of the check before it. The activity log shows that the account that installed FDAI made them, and each new image has the signature of FDAI."],
      },
      fdai_installation_downgrade: {
        name: ["FDAI를 예전 버전으로 되돌렸습니다", "FDAI was returned to an older version"],
        tell: ["예전 버전에는 이미 고친 문제가 다시 있을 수 있습니다. 활동 로그에서 FDAI를 설치한 계정이 한 일로 확인했고, 이미지의 FDAI 서명도 확인했습니다.", "An older version can have problems again that were fixed since. The activity log shows that the account that installed FDAI did this, and each image has the signature of FDAI."],
      },
    };

    /** The changed resources of such an alert: `[{ ref, name, acts: ["create", …] }]`. */
    function opsOwnChanges(alert) {
      if (!OPS_OWN_CHANGES[String(alert?.category || "").toLowerCase()]) return [];
      const listed = String(alert.observation || "").match(/\[items=([^\]]*)\]/);
      const found = new Map();
      (listed ? listed[1] : "").split(",").forEach((item) => {
        const [, act, path] = item.match(/^(create|update|delete):([^:]+)$/) || [];
        if (!path) return;
        const one = found.get(path) || { ref: `${alert.resource}/providers/${path}`, name: path.split("/").pop(), acts: [] };
        one.acts.push(act);
        found.set(path, one);
      });
      return [...found.values()];
    }

    /** The changes behind such an alert, for a detail drawer. */
    function opsOwnChangeSections(alert) {
      const all = opsOwnChanges(alert);
      if (!all.length) return [];
      const tx = window.FdaiParts.tx;
      const names = { create: tx("생성", "Created"), update: tx("변경", "Changed"), delete: tx("삭제", "Deleted") };
      const list = all.map((one) => ({ name: one.name, ref: one.ref, sub: ["create", "update", "delete"].filter((act) => one.acts.includes(act)).map((act) => names[act]).join(" · ") }));
      return [{ title: tx("묶인 변경", "Changes in this alert"), count: tx(`리소스 ${all.length}개`, `${all.length} resources`), list }];
    }

    /** What an alert about another FDAI in a watched subscription recorded, or null for any other alert. */
    function opsOtherInstallation(alert) {
      if (String(alert?.category || "").toLowerCase() !== "fdai_other_installation") return null;
      const [, id, confirmed, roles, acts] = String(alert.observation || "").match(/; installation=([0-9a-f]{24}); confirmed=(yes|no); roles=([^;\]]*); acts=([^;\]]*)\]$/) || [];
      if (!id) return null;
      const counted = (text) => text.split(",").map((one) => one.split(":")).filter(([name, n]) => name && Number(n) > 0).map(([name, n]) => ({ name, n: Number(n) }));
      return { id, isOurs: confirmed === "yes", roles: counted(roles), acts: counted(acts) };
    }

    const OPS_INSTALLATION_ACTS = { "ai-account": ["AI 계정 생성", "AI account created"], "ai-model": ["AI 모델 배포", "AI model deployed"], "log-key": ["로그 저장소 키 읽기", "Key of the log workspace read"], peering: ["네트워크 연결", "Network connected"], "strong-role": ["AI 모델 관리 권한 부여", "Role to manage AI models given"],
      "key-vault": ["Key Vault 생성·설정", "Key Vault set up"], storage: ["저장소 생성·설정", "Storage account set up"], "network-rules": ["네트워크 보안 그룹 생성·설정", "Network security group set up"], database: ["데이터베이스 생성·설정", "Database set up"], "app-secrets": ["FDAI 앱의 비밀 값 조회", "Secrets of the FDAI apps read"]
    };

    /** The rights and the other acts behind such an alert, for a detail drawer. */
    function opsOtherInstallationSections(alert) {
      const seen = opsOtherInstallation(alert);
      if (!seen) return [];
      const tx = window.FdaiParts.tx;
      const sum = (list) => list.reduce((n, one) => n + one.n, 0);
      const count = (n) => tx(`${n}개`, String(n));
      const role = (name) => tx(window.FdaiRights?.roleKo({ role: name }) || name, name);
      return [
        seen.roles.length ? { title: tx("부여한 권한", "Rights given"), count: count(sum(seen.roles)), facts: seen.roles.map((one) => [role(one.name), count(one.n)]) } : null,
        seen.acts.length ? { title: tx("그 밖의 설치 작업", "Other acts of the installation"), count: tx(`${sum(seen.acts)}건`, String(sum(seen.acts))), facts: seen.acts.map((one) => [tx(...(OPS_INSTALLATION_ACTS[one.name] || [one.name, one.name])), tx(`${one.n}건`, String(one.n))]) } : null,
      ].filter(Boolean);
    }

    /** What an alert about acts that an earlier version of FDAI did not report recorded, or null for any other alert. */
    function opsMissedAlerts(alert) {
      if (String(alert?.category || "").toLowerCase() !== "fdai_missed_alerts") return null;
      const [, n, from, to, checks, items] = String(alert.observation || "").match(/\[missed=(\d+); from_ms=(\d+); to_ms=(\d+); checks=([^;\]]*); items=([^\]]*)\]$/) || [];
      if (!n) return null;
      const name = (id) => OPS_MONITOR_NAME_TEXT[id] || OPS_MONITOR_CHECK_TEXT[id]?.[0] || [id, id];
      return {
        count: Number(n), fromMs: Number(from), toMs: Number(to),
        checks: checks.split(",").map((one) => one.split(":")).filter(([id, times]) => id && Number(times) > 0).map(([id, times]) => ({ name: name(id), n: Number(times) })),
        items: items.split(",").map((one) => one.split("|")).filter((one) => one.length === 4 && one[3]).map(([id, at, actor, path]) => ({ name: name(id), atMs: Number(at), actor, path })),
      };
    }

    /** The kinds of acts and the gravest of them behind such an alert, for a detail drawer. */
    function opsMissedAlertSections(alert) {
      const seen = opsMissedAlerts(alert);
      if (!seen) return [];
      const tx = window.FdaiParts.tx;
      const rest = seen.count - seen.items.length;
      const who = (id) => (id ? tx(...[opsPrincipal(id)].flat().concat(id).slice(0, 2)) : tx("실행한 계정 기록 없음", "No account recorded"));
      return [
        { title: tx("종류별 건수", "By kind"), count: tx(`${seen.count}건`, String(seen.count)), facts: seen.checks.map((one) => [tx(...one.name), tx(`${one.n}건`, String(one.n))]) },
        seen.items.length ? {
          title: rest > 0 ? tx("먼저 확인할 작업", "Check these first") : tx("작업", "Acts"),
          count: tx(`${seen.items.length}건`, String(seen.items.length)),
          text: rest > 0 ? tx(`나머지 ${rest}건은 변경 기록과 Azure 활동 로그에서 같은 기간으로 찾을 수 있습니다.`, `The other ${rest} are in the change history and in the Azure activity log of the same time.`) : "",
          list: seen.items.map((one) => ({ name: one.path.split("/").pop(), ref: one.path, sub: [tx(...one.name), who(one.actor), formatEventClockWithDate(new Date(one.atMs).toISOString())].join(" · ") })),
        } : null,
      ].filter(Boolean);
    }

    /**
     * `[ko, en]` for who did something. An app or a managed identity is recorded with its ID only; its name is
     * known when it holds a right on a resource (window.FdaiRights). The names are read once and then used.
     */
    function opsPrincipal(id) {
      if (!OPS_PRINCIPAL_ID.test(id || "")) return id;
      const rights = window.FdaiRights;
      if (rights && !rights.isReady() && !opsPrincipal.asked) { opsPrincipal.asked = true; rights.load().catch(() => null); }
      const name = rights?.nameOf(id);
      return name ? [name, name] : [`앱 또는 관리 ID (${id.slice(0, 8)}...)`, `App or managed identity (${id.slice(0, 8)}...)`];
    }
    const OPS_PRINCIPAL_ID = /^[0-9a-f]{8}-[0-9a-f-]{27}$/i;

    /** Waits a moment for the names that a detail drawer of this alert needs, or null when it needs none. */
    function opsNamesFor(alert) {
      const rights = window.FdaiRights;
      if (!rights || rights.isReady() || !/(?:actor|caller|principal|changed_by)=[0-9a-f]{8}-[0-9a-f-]{27}/i.test(alert?.observation || "")) return null;
      return Promise.race([rights.load().catch(() => null), new Promise((done) => setTimeout(done, 1200))]);
    }

    /** An alert about an objective that an owner set: its name, what was measured, and what to do. */
    function opsMissedObjective(title, observation, at) {
      const n = (pattern) => String(observation || "").match(pattern);
      if (title === "The newest backup is older than the objective") {
        const age = n(/is (\d+) hours old.*loss of ([\d.]+) hours/);
        const none = n(/no recovery point.*loss of ([\d.]+) hours/);
        return [
          ["백업이 목표보다 오래됨", "Backup older than the objective"],
          age ? [`${at[0]}의 가장 최근 백업이 ${age[1]}시간 전 것입니다. 정한 목표는 최대 ${age[2]}시간입니다.`, `The newest backup of ${at[1]} is ${age[1]} hours old. The objective is at most ${age[2]} hours.`]
            : none ? [`${at[0]}에 복구 지점이 없습니다. 정한 목표는 최대 ${none[1]}시간입니다.`, `${at[1]} has no recovery point. The objective is at most ${none[1]} hours.`] : null,
          ["Azure Backup에서 마지막 백업 작업이 실패했는지 확인하세요. 새 백업이 생기면 이 알림은 저절로 끝납니다.", "Check in Azure Backup whether the last backup job failed. This alert ends by itself with a new backup."],
        ];
      }
      if (title === "An incident lasts longer than its objective") {
        const long = n(/has lasted ([\d.]+) hours.*accepts ([\d.]+) hours/);
        return [
          ["복구가 목표보다 늦어짐", "Recovery takes longer than the objective"],
          long ? [`${at[0]}의 인시던트가 알릴 때 ${long[1]}시간째 이어지고 있었습니다. 정한 목표는 ${long[2]}시간 안의 복구입니다.`, `An incident of ${at[1]} had lasted ${long[1]} hours when you were told. The objective is a recovery within ${long[2]} hours.`] : null,
          ["인시던트 화면에서 원인과 담당자를 확인하세요. 복구되면 이 알림은 저절로 끝납니다.", "Check the cause and the person in charge on the incidents screen. This alert ends by itself with the recovery."],
        ];
      }
      const periods = { hour: ["1시간", "hour"], "six hours": ["6시간", "six hours"], "28 days": ["28일", "28 days"] };
      if (title === "A service answers slower than its objective") {
        const slow = n(/slower than ([\d.]+) ms in (\d+)% of the measurements of the last (hour|six hours|28 days)/);
        return [
          ["응답이 목표보다 느림", "Slower than the objective"],
          slow ? [`${at[0]}의 응답이 최근 ${periods[slow[3]][0]} 동안 측정값의 ${slow[2]}%에서 ${slow[1]} ms보다 느렸습니다. 5%까지만 허용됩니다.`, `${at[1]} was slower than ${slow[1]} ms in ${slow[2]}% of the measurements of the last ${periods[slow[3]][1]}. At most 5% is allowed.`] : null,
          ["느려진 시각의 변경과 CPU, 메모리, 데이터베이스 응답을 확인하세요. 다시 빨라지면 이 알림은 저절로 끝납니다.", "Check the changes at that time, and the CPU, memory and database response. This alert ends by itself when the service is fast again."],
        ];
      }
      if (title === "A service has more errors than its objective allows") {
        const fast = n(/last (hour|six hours) used the error budget (\d+) times faster than the objective of ([\d.]+)%/);
        const used = n(/objective of ([\d.]+)% is used up/);
        return [
          ["오류가 목표보다 많음", "More errors than the objective allows"],
          fast ? [`${at[0]}에서 최근 ${periods[fast[1]][0]} 동안 오류가 정상 응답 목표 ${fast[3]}%의 허용량보다 ${fast[2]}배 빠르게 쌓였습니다.`, `In the last ${periods[fast[1]][1]}, errors on ${at[1]} came ${fast[2]} times faster than the objective of ${fast[3]}% good responses allows.`]
            : used ? [`${at[0]}에서 정상 응답 목표 ${used[1]}%로 28일 동안 허용한 오류를 다 썼습니다.`, `${at[1]} used up the errors that the objective of ${used[1]}% good responses allows in 28 days.`] : null,
          ["오류가 늘어난 시각의 배포와 로그를 확인하세요. 목표 안으로 돌아오면 이 알림은 저절로 끝납니다.", "Check the deployments and logs of that time. This alert ends by itself when the service is within the objective again."],
        ];
      }
      return null;
    }

    /**
     * What the agents say about a signal that they could not judge or act on. Core writes the rule after the
     * colon of the title, and the measurement as one English sentence. An unknown sentence is not shown
     * here; it stays in the reference list.
     */
    function opsAgentSignal(title, observation, at) {
      const asked = title.match(/^(?:The agents need help|Security events by (.+)): (\S+)$/i);
      if (!asked) return null;
      const signal = asked[2].toLowerCase();
      const n = (pattern) => String(observation || "").match(pattern);
      const metric = (raw) => OPS_ALERT_METRIC_TEXT[String(raw).toLowerCase()] || [raw, raw];
      const unsure = ["에이전트가 할 수 있는 조치가 없어 사람의 판단이 필요합니다.", "The agents have no action for it, so a person has to decide."];
      const say = (ko, en) => [`${ko} ${unsure[0]}`, `${en} ${unsure[1]}`];
      if (signal === "signal.detection-not-ready") {
        const late = n(/last resource check was (\d+) minutes ago/);
        return [
          ["리소스 확인이 멈춤", "Resource check stopped"],
          late ? [`FDAI가 리소스 상태를 마지막으로 확인한 지 ${late[1]}분이 지났습니다. 그동안 생긴 문제를 늦게 알 수 있습니다.`, `FDAI last checked the state of the resources ${late[1]} minutes before this alert. It may learn of new problems late.`]
            : ["FDAI가 리소스 상태를 아직 확인하지 못했습니다. 그동안 생긴 문제를 늦게 알 수 있습니다.", "FDAI has not checked the state of the resources yet. It may learn of new problems late."],
          ["시스템 상태 진단에서 Core와 Azure 연결이 정상인지 확인하세요. 정상인데도 계속되면 Core를 다시 시작하세요.", "Check Core and the connection to Azure on the system diagnostics screen. If both are fine and this goes on, restart Core."],
        ];
      }
      if (signal === "signal.cost-anomaly") {
        const cost = n(/^(.+) cost ([\d.]+) (\S+), usually ([\d.]+)/);
        return [
          cost ? [`비용이 평소와 다름: ${cost[1]}`, `Unusual cost: ${cost[1]}`] : ["비용이 평소와 다름", "Unusual cost"],
          cost ? [`${at[0]}에서 ${cost[1]}의 하루 비용이 ${cost[2]} ${cost[3]}입니다. 평소에는 ${cost[4]} ${cost[3]}입니다.`, `In ${at[1]}, ${cost[1]} cost ${cost[2]} ${cost[3]} in one day. It is usually ${cost[4]} ${cost[3]}.`]
            : say(`${at[0]}의 비용이 평소와 다릅니다.`, `The cost of ${at[1]} is unusual.`),
          ["그날 새로 만들거나 키운 리소스가 있는지 확인하세요. 계획한 비용이면 이 알림을 닫으세요.", "Check whether a resource was created or enlarged that day. Close this alert if the cost was planned."],
        ];
      }
      if (signal === "signal.budget") {
        const over = n(/cost of (\S+) is (\d+) (\S+), over the budget of (\d+)/);
        const soon = n(/this rate, (\S+) costs (\d+) (\S+), over the budget of (\d+)/);
        return [
          soon ? ["예산을 넘을 것으로 예상됨", "The budget will be exceeded"] : ["예산을 넘음", "Over the budget"],
          over ? [`${at[0]}의 ${over[1]} 비용이 ${over[2]} ${over[3]}로, 예산 ${over[4]} ${over[3]}를 넘었습니다.`, `The cost of ${at[1]} in ${over[1]} is ${over[2]} ${over[3]}, over the budget of ${over[4]} ${over[3]}.`]
            : soon ? [`지금 속도라면 ${at[0]}의 ${soon[1]} 비용이 ${soon[2]} ${soon[3]}가 되어, 예산 ${soon[4]} ${soon[3]}를 넘습니다.`, `At this rate, ${at[1]} costs ${soon[2]} ${soon[3]} in ${soon[1]}, over the budget of ${soon[4]} ${soon[3]}.`] : null,
          ["비용이 많이 늘어난 서비스를 확인하고, 필요한 비용이면 예산을 올리세요.", "Check which service costs more. Raise the budget if the cost is needed."],
        ];
      }
      if (signal === "signal.drift") {
        const many = n(/^(\d+) configuration changes within one hour/);
        return [
          ["짧은 시간에 반복된 변경", "Repeated changes in a short time"],
          many ? [`${at[0]}의 설정이 한 시간 안에 ${many[1]}번 바뀌었습니다.`, `The settings of ${at[1]} changed ${many[1]} times within one hour.`] : null,
          ["변경 기록에서 누가 바꿨는지 확인하세요. 계획한 작업이면 이 알림을 닫으세요.", "Check on the change history who changed it. Close this alert if it was planned."],
        ];
      }
      const usual = n(/^(\S+) is (.+), usually (.+)$/);
      if (usual) {
        const name = metric(usual[1]);
        return [
          [`평소와 다른 측정값: ${name[0]}`, `Unusual measurement: ${name[1]}`],
          say(`${at[0]}의 ${name[0]} 값이 ${usual[2]}입니다. 평소에는 ${usual[3]}입니다.`, `${name[1]} of ${at[1]} is ${usual[2]}, usually ${usual[3]}.`),
          OPS_ALERT_NEXT_DEFAULT,
        ];
      }
      const full = n(/^(\S+) reaches (\d+)% in (\d+) hours/);
      const grows = n(/^(\S+) doubles in about (\d+) hours/);
      if (full || grows) {
        const [, raw] = full || grows, name = metric(raw);
        return [
          full ? [`곧 가득 참: ${name[0]}`, `Soon full: ${name[1]}`] : [`계속 늘어남: ${name[0]}`, `Keeps growing: ${name[1]}`],
          full ? [`지금 추세라면 ${at[0]}의 ${name[0]} 값이 ${full[3]}시간 안에 ${full[2]}%에 닿습니다.`, `At this rate, ${name[1]} of ${at[1]} reaches ${full[2]}% in ${full[3]} hours.`]
            : [`지금 추세라면 ${at[0]}의 ${name[0]} 값이 약 ${grows[2]}시간 안에 두 배가 됩니다.`, `At this rate, ${name[1]} of ${at[1]} doubles in about ${grows[2]} hours.`],
          ["늘어난 원인을 확인하고, 필요하면 용량을 늘리세요.", "Find out why it grows, and add capacity if it is needed."],
        ];
      }
      if (asked[1] || signal.startsWith("signal.security")) {
        const who = asked[1] ? opsPrincipal(asked[1]) || asked[1] : null;
        const name = Array.isArray(who) ? who : [who, who];
        return [
          who ? [`한 계정의 보안 이벤트: ${name[0]}`, `Security events by one account: ${name[1]}`] : ["판단이 필요한 보안 이벤트", "Security event that needs a decision"],
          say(`${at[0]}에서 보안 이벤트가 기록되었습니다.`, `A security event was recorded on ${at[1]}.`),
          ["본인이 한 작업인지 확인하고, 아니면 계정을 막고 대상 리소스를 점검하세요.", "Check that the person did it. If not, block the account and check the resource."],
        ];
      }
      return [
        ["평소와 다른 신호", "Unusual signal"],
        say(`${at[0]}에서 평소와 다른 신호가 있습니다.`, `There is an unusual signal on ${at[1]}.`),
        OPS_ALERT_NEXT_DEFAULT,
      ];
    }

    /**
     * Reads one stored alert: title, summary, facts and next step, each text `[ko, en]`.
     * Only the recorded values are used; the raw sentences go to the collapsed reference list.
     */
    function opsReadAlert(alert) {
      const title = String(alert?.title || "").replace(/^\[shadow\]\s*/i, "").trim();
      const observation = String(alert?.observation || "").trim();
      const kind = String(alert?.category || "").trim().toLowerCase();
      const fields = {};
      const tail = observation.match(/\[([^[\]]*=[^[\]]*)\]\s*$/);
      if (tail) tail[1].split(/;\s*/).forEach((pair) => {
        const at = pair.indexOf("=");
        if (at > 0) fields[pair.slice(0, at).trim()] = pair.slice(at + 1).trim();
      });
      // The mandatory rules record who did it as `actor`; `unknown-caller` names nobody.
      if (!fields.caller && fields.actor && !/^unknown/i.test(fields.actor)) fields.caller = fields.actor;
      const threat = observation.match(/^(\S+) on (\S+)(?: \(([A-Z][\w.]*) - (.+?)\))?(?: \[.*\])?$/);
      const quoted = title.match(/`([^`]+)`/);
      const operation = fields.op || (kind === "activity_threat_hit" && threat ? threat[1] : "") || (quoted && quoted[1].includes("/") ? quoted[1] : "");
      const target = opsAlertTarget(alert?.resource);
      const at = target || ["대상 기록 없음", "No target recorded"];
      const facts = [];
      const add = (label, value) => { if (value) facts.push([label, Array.isArray(value) ? value : [value, value]]); };
      const caller = opsPrincipal(fields.caller);
      add(["실행한 주체", "Caller"], caller);
      // A changed right says whose it is and what it allows. The ID of the assignment tells a reader nothing.
      if (/\/roleassignments\//i.test(alert?.resource || "") && (fields.role || fields.target_principal)) {
        const right = { role: fields.role || "" };
        add(["권한을 받은 주체", "Right given to"], opsPrincipal(fields.target_principal));
        if (right.role) add(["역할", "Role"], [window.FdaiRights?.roleKo(right) || right.role, right.role]);
      }
      if (Number(fields.suppressed_duplicates) > 0) {
        add(["묶인 중복 알림", "Grouped duplicates"], [`${fields.suppressed_duplicates}건`, fields.suppressed_duplicates]);
      }
      const also = String(fields.also_controls || "").split(",").map((id) => id.trim())
        .map((id) => (id === "pq-02" ? ["네트워크 노출 설정 변경", "Network exposure setting changed"] : OPS_MONITOR_NAME_TEXT[id] || OPS_MONITOR_CHECK_TEXT[id]?.[0]))
        .filter(Boolean);
      if (also.length) add(["같은 작업에서 함께 확인됨", "Also found in the same operation"], [also.map((n) => n[0]).join(", "), also.map((n) => n[1]).join(", ")]);
      add(["함께 열린 보안 규칙", "Security rules opened together"], String(fields.rules || "").split(",").filter(Boolean).join(", "));
      if (fields.also_changed_by) {
        add(["바로 전에 같은 설정을 바꾼 주체", "Changed the same setting just before"], opsPrincipal(fields.also_changed_by));
      }
      add(["운영 환경으로 표시된 리소스 그룹", "Resource groups marked as production"], String(fields.production_groups || "").split(",").filter(Boolean).join(", "));
      add(["이어서 삭제한 리소스 그룹", "Went on deleting in"], String(fields.also_deleted_in || "").split(",").filter(Boolean).join(", "));
      if (Number(fields.most_deletes_10m) > 0) add(["10분 동안 가장 많이 삭제한 수", "Most deletions in 10 minutes"], [`${fields.most_deletes_10m}개`, fields.most_deletes_10m]);
      if (Number(fields.total_deletes) > 0) add(["이어진 삭제를 모두 합한 수", "Deletions in all"], [`${fields.total_deletes}개`, fields.total_deletes]);
      const helpers = String(fields.also_deleted_by || "").split(",").filter(Boolean).length;
      if (helpers) {
        add(["함께 삭제한 서비스 계정", "Service accounts that deleted along"],
          [`${helpers}개. 이 사람의 삭제에 딸린 부분을 Azure 서비스가 지웠습니다.`, `${helpers}. Azure services removed the parts that belong to this deletion.`]);
      }
      add(["이어서 시도한 리소스", "Went on trying on"], String(fields.also_attempted_on || "").split(",").filter(Boolean).join(", "));
      if (Number(fields.most_calls_10m) > 0) add(["10분 동안 가장 많이 호출한 수", "Most calls in 10 minutes"], [`${fields.most_calls_10m}회`, fields.most_calls_10m]);
      if (Number(fields.total_calls) > 0) add(["이어진 호출을 모두 합한 수", "Calls in all"], [`${fields.total_calls}회`, fields.total_calls]);
      const done = (head, summary, next) => ({ title: head, summary, next, facts, target, operation, caller: fields.caller || "", recordedTitle: title });

      const known = operation ? OPS_ALERT_OPERATION_TEXT.find(([re]) => re.test(operation)) : null;
      const repeated = title.match(/^Repeated Failed\/Denied .*\((\d+)x in (\d+)m\)$/i);
      if (repeated) {
        const what = known ? known[1] : ["고위험 작업", "High-risk operation"];
        return done(
          [`${what[0]} 시도 반복 실패`, `${what[1]}: repeated failed attempts`],
          [`${at[0]}에서 '${what[0]}' 작업이 ${repeated[2]}분 안에 ${repeated[1]}번 실패하거나 거부되었습니다.`,
            `"${what[1]}" on ${at[1]} failed or was denied ${repeated[1]} times in ${repeated[2]} minutes.`],
          ["시도한 주체를 활동 로그에서 확인하고, 자동화이면 필요한 권한과 설정을 점검하세요.", "Find the caller in the activity log. If it is an automation, check its permissions and settings."]
        );
      }
      if (kind === "unauthorized_change") {
        const next = ["변경 캘린더에서 바뀐 리소스를 열어, 바꾼 사람에게 의도한 변경인지 확인하세요.", "Open the changed resources in the change calendar and ask who changed them whether it was meant."];
        const many = title.match(/^(\d+) changes? without an approved change request$/i);
        if (many) {
          const muted = alert?.notification === "muted";
          const part = observation.match(/^(\d+) new: (.+?)(?: and (\d+) more)?$/);
          if (part) add(["마지막으로 더해진 변경", "Added last"], [`${part[1]}건 · ${part[2]}${part[3] ? ` 외 ${part[3]}개` : ""}`, `${part[1]} · ${part[2]}${part[3] ? ` and ${part[3]} more` : ""}`]);
          add(["알림", "Messages"], muted ? ["꺼짐 · 기록만 합니다", "Off · only recorded"] : ["한 건으로 묶어 보냄", "Sent together as one"]);
          return { ...done(
            [`요청 없이 바뀐 리소스 ${many[1]}건${muted ? " (알림 꺼짐)" : ""}`, `${many[1]} changes without a request${muted ? " (messages off)" : ""}`],
            [`승인된 변경 요청 없이 바뀐 것이 ${many[1]}건 있습니다. 여러 건을 하나로 묶은 알림입니다.`, `${many[1]} changes had no approved change request. This alert stands for all of them.`],
            next
          ), target: ["여러 리소스", "Several resources"] };
        }
        const gone = /delete/i.test(title);
        return done(
          gone ? ["요청 없이 삭제된 리소스", "Deleted without a request"] : ["요청 없이 바뀐 리소스", "Changed without a request"],
          gone ? [`${at[0]}이(가) 승인된 변경 요청 없이 삭제되었습니다.`, `${at[1]} was deleted without an approved change request.`] : [`${at[0]}이(가) 승인된 변경 요청 없이 바뀌었습니다.`, `${at[1]} changed without an approved change request.`],
          next
        );
      }
      if (kind === "fdai_installation_roles") {
        const n = Number(fields.roles_given) || 0;
        const given = String(fields.roles || "").split(",").map((one) => one.split(":")).filter(([name, times]) => name && Number(times) > 0);
        given.forEach(([name, times]) => add([name, name], [`${Number(times)}개`, `${Number(times)}`]));
        return done(
          [`FDAI 설치가 부여한 권한 ${n}개`, `${n} roles given by the FDAI installation`],
          ["FDAI를 설치한 계정이 FDAI의 앱에 필요한 권한을 준 기록입니다. 하나씩 활동 로그의 요청 내용과 비교해 확인했습니다.", "The account that installed FDAI gave the FDAI apps the roles they need. Each one was checked against its request in the activity log."],
          ["할 일이 없습니다. 읽었으면 확인 처리하세요.", "Nothing to do. Acknowledge it once you have read it."]
        );
      }
      if (kind === "fdai_installation_acts") {
        const names = OPS_INSTALLATION_ACTS;
        const acts = String(fields.acts || "").split(",").map((one) => one.split(":")).filter(([name, times]) => names[name] && Number(times) > 0);
        acts.forEach(([name, times]) => add(names[name], [`${Number(times)}건`, `${Number(times)}`]));
        if (acts.length && acts.every(([name]) => name === "app-secrets")) return done(
          ["FDAI 설치·업데이트 중 앱의 비밀 값 조회", "App secrets read during an FDAI installation or update"],
          ["FDAI를 설치한 계정이 설치나 업데이트를 하면서 FDAI 앱의 설정을 읽은 기록입니다. 계정, 접속 주소, 시각을 활동 로그와 하나씩 비교해 확인했습니다.", "The account that installed FDAI read the settings of the FDAI apps during an installation or update. Its account, address and time were checked against the activity log one by one."],
          ["할 일이 없습니다. 읽었으면 확인 처리하세요.", "Nothing to do. Acknowledge it once you have read it."]
        );
        return done(
          ["FDAI 설치가 만든 리소스와 연결", "Resources set up by the FDAI installation"],
          ["FDAI를 설치하면서 한 작업입니다. 계정, 대상, 시각을 활동 로그와 하나씩 비교해 확인했습니다.", "These acts belong to the installation of FDAI. Their account, target and time were checked against the activity log one by one."],
          ["할 일이 없습니다. 읽었으면 확인 처리하세요.", "Nothing to do. Acknowledge it once you have read it."]
        );
      }
      if (kind === "fdai_other_installation") {
        const seen = opsOtherInstallation(alert);
        const n = (seen?.roles || []).reduce((sum, one) => sum + one.n, 0);
        const where = [`${at[0]}에 새로 만든 FDAI의 앱에 권한 ${n}개를 주었습니다.`, `It gave ${n} rights to the apps of a new FDAI in ${at[1]}.`];
        return seen?.isOurs
          ? done(["우리가 설치한 다른 FDAI", "Another FDAI that your organization installed"], [`소유자가 우리가 한 설치로 확인했습니다. ${where[0]}`, `An Owner confirmed it. ${where[1]}`], ["할 일이 없습니다. 읽었으면 확인 처리하세요.", "Nothing to do. Acknowledge it once you have read it."])
          : done(["이 구독에 다른 FDAI가 설치되고 있습니다", "Another FDAI is being installed in this subscription"],
            [`${where[0]} 우리 조직이 한 설치인지는 아직 확인되지 않았습니다.`, `${where[1]} Nobody confirmed yet that your organization installs it.`],
            ["우리가 한 설치면 소유자가 알림 화면의 '설치 확인'에서 확인하세요. 모르는 설치면 실행한 계정의 사용을 막고 리소스 그룹을 점검하세요.", "If your organization installs it, an Owner confirms it under 'Confirm the installation' on the alert screen. If you do not know it, block the account and check the resource group."]);
      }
      const missed = opsMissedAlerts(alert);
      if (missed) {
        const day = (ms) => formatEventClockWithDate(new Date(ms).toISOString());
        add(["작업이 있었던 기간", "Time of the acts"], `${day(missed.fromMs)} ~ ${day(missed.toMs)}`);
        return done(
          [`이전 버전이 알리지 못한 작업 ${missed.count}건`, `${missed.count} acts that an earlier version did not report`],
          ["활동 로그가 몰린 시간에 이전 버전의 FDAI가 알림 일부를 보내지 못했습니다. 업데이트 뒤 최근 7일을 한 번 다시 확인해, 알리지 않은 작업만 하나로 묶었습니다.", "An earlier version of FDAI lost some alerts while the activity log was crowded. After the update, the last seven days were checked once more. This alert holds only what was not reported."],
          ["계획된 작업인지 확인하세요. 모르는 작업이면 실행한 계정과 대상 리소스를 점검하세요.", "Check whether these acts were planned. If you do not know one, check its account and its resource."]
        );
      }
      if (OPS_OWN_CHANGES[kind]) {
        const n = opsOwnChanges(alert).length;
        const own = OPS_OWN_CHANGES[kind];
        if (kind === "fdai_installation_downgrade") {
          const [, from, to] = observation.match(/^FDAI went back from version ([\d.]+) to ([\d.]+)\. /) || [];
          add(["되돌리기 전 버전", "Version before"], from);
          add(["되돌린 버전", "Version now"], to);
          return done(own.name, own.tell, ["직접 되돌렸거나 업데이트가 실패해서 되돌아갔다면 확인 처리하세요. 모르는 일이면 FDAI를 설치한 계정의 사용을 막고 다시 업데이트하세요.", "If you did this yourself, or an update failed and went back, acknowledge it. If not, block the account that installed FDAI and update again."]);
        }
        return done(
          [`${own.name[0]} ${n}개`, `${own.name[1]}: ${n}`],
          own.tell,
          ["할 일이 없습니다. 읽었으면 확인 처리하세요.", "Nothing to do. Acknowledge it once you have read it."]
        );
      }
      const checkId = kind.startsWith("fdai.mon.") ? kind.slice(9) : "";
      const checkName = /^pq-02$/.test(checkId) && !/public ip/i.test(title)
        ? (/publicNetworkAccess/i.test(title) ? ["공용 네트워크 접근 켜짐", "Public network access turned on"] : ["네트워크 노출 설정 변경", "Network exposure setting changed"])
        : OPS_MONITOR_NAME_TEXT[checkId];
      const check = checkName ? [checkName, ["의도한 작업인지 확인하고, 모르는 작업이면 되돌리세요.", "Check that this was intended. If you do not know it, undo it."]] : OPS_MONITOR_CHECK_TEXT[checkId];
      if (known) {
        add(["보안 분류", "Security category"], threat && threat[3] ? `${threat[3]} (${threat[4]})` : "");
        return done(
          known[1],
          caller
            ? [`활동 로그에 기록된 작업입니다. 대상은 ${at[0]}입니다.`, `This operation is in the activity log. Its target is ${at[1]}.`]
            : [`활동 로그에 기록된 작업입니다. 대상은 ${at[0]}이며, 실행한 주체는 이 알림에 기록되지 않았습니다.`, `This operation is in the activity log. Its target is ${at[1]}. The alert does not record who ran it.`],
          known[2]
        );
      }
      if (check) {
        const many = title.match(/deleted (\d+) distinct resources within (\d+) minutes/i);
        const missing = title.match(/plans missing:\s*(.+)$/i);
        const gap = title.match(/(\d+) unreadable, (\d+) unrouted/i);
        let summary = [`${at[0]}에서 '${check[0][0]}' 항목이 감지되었습니다.`, `"${check[0][1]}" was detected on ${at[1]}.`];
        if (/pq-02$/.test(kind) && !checkName) summary = [`공용 IP가 새로 만들어졌습니다. 대상은 ${at[0]}입니다.`, `A new public IP address was created. The target is ${at[1]}.`];
        const sentTo = title.match(/\bdest=`([^`]+)`/);
        if (sentTo) summary = [`${at[0]}에서 ${sentTo[1]}(으)로 나가는 통신이 감지되었습니다.`, `Traffic from ${at[1]} to ${sentTo[1]} was detected.`];
        if (/pq-03$/.test(kind)) summary = [`${at[0]}의 앱 설정이 기준과 다릅니다.`, `The app settings of ${at[1]} differ from the standard.`];
        if (many) summary = [`한 계정이 ${many[2]}분 안에 서로 다른 리소스 ${many[1]}개를 삭제했습니다.`, `One account deleted ${many[1]} different resources within ${many[2]} minutes.`];
        if (missing) {
          summary = [`${at[0]}에서 필수 Defender for Cloud 플랜 ${missing[1].split(",").length}개가 꺼져 있습니다.`, `${missing[1].split(",").length} required Defender for Cloud plans are off for ${at[1]}.`];
          add(["꺼져 있는 플랜", "Plans that are off"], missing[1]);
        }
        if (gap) summary = [`활동 로그를 읽을 수 없는 구독이 ${gap[1]}개, Log Analytics로 보내지 않는 구독이 ${gap[2]}개 있습니다.`, `${gap[1]} subscriptions cannot be read and ${gap[2]} do not send their activity log to Log Analytics.`];
        if (fields.count_10m) summary = [`${at[0]}의 키가 10분 안에 ${fields.count_10m}번 조회되었습니다.`, `The keys of ${at[1]} were listed ${fields.count_10m} times within 10 minutes.`];
        if ("pricing_tier" in fields) {
          summary = fields.pricing_tier
            ? [`Defender for Cloud 요금제가 바뀌었습니다: ${fields.pricing_tier}.`, `The Defender for Cloud plan changed to ${fields.pricing_tier}.`]
            : ["Defender for Cloud 요금제가 바뀌었지만, 바뀐 요금제 값은 기록되지 않았습니다.", "The Defender for Cloud plan changed, but the new plan was not recorded."];
        }
        if ("WEBSITE_RUN_FROM_PACKAGE" in fields) {
          add(["WEBSITE_RUN_FROM_PACKAGE", "WEBSITE_RUN_FROM_PACKAGE"], fields.WEBSITE_RUN_FROM_PACKAGE || ["설정되지 않음", "Not set"]);
          add(["SCM 기본 인증", "SCM basic authentication"], fields.scm_basic_auth === "true" ? ["켜짐", "On"] : ["꺼짐", "Off"]);
        }
        return done(check[0], summary, check[1]);
      }

      const altered = title.match(/^Audit entry (\d+) was changed after it was written$/i);
      if (altered) {
        const missing = /before_it/.test(observation);
        return done(
          [`감사 기록 ${altered[1]}번의 무결성 확인 실패`, `Audit entry ${altered[1]} failed its integrity check`],
          missing
            ? ["바로 앞의 감사 기록이 없거나 저장된 뒤 바뀌었습니다.", "The audit entry before it is missing or was changed after it was stored."]
            : ["기록의 내용이 저장할 때 남긴 확인값과 다릅니다.", "The content of the entry does not match the check value stored with it."],
          ["누가 데이터베이스를 직접 바꿨는지 확인하고, 해당 기록을 백업과 비교하세요.", "Find out who changed the database directly, and compare the entry with a backup."]
        );
      }
      const removed = title.match(/^Audit entry (\d+) was removed after it was written$/i);
      if (removed) {
        return done(
          [`감사 기록 ${removed[1]}번이 지워짐`, `Audit entry ${removed[1]} was removed`],
          ["지난 점검 때 가장 최근이던 감사 기록이 지금은 없습니다. 그 뒤의 기록도 함께 지워졌을 수 있습니다.", "The entry that was the newest one at the last check is gone. Later entries may be gone too."],
          ["누가 데이터베이스에서 기록을 지웠는지 확인하고, 백업에서 빠진 기록을 찾으세요.", "Find out who removed entries from the database, and look for the missing entries in a backup."]
        );
      }
      if (title === "The oldest audit entries were removed after they were written") {
        return done(
          ["가장 오래된 감사 기록이 지워짐", "The oldest audit entries were removed"],
          ["지난 점검 때 있던 오래된 감사 기록의 일부나 전부가 지금은 없습니다.", "Some or all of the old audit entries of the last check are gone."],
          ["누가 데이터베이스에서 기록을 지웠는지 확인하고, 백업에서 빠진 기록을 찾으세요. 일부러 정리했다면 이 알림을 닫으세요.", "Find out who removed entries from the database, and look for the missing entries in a backup. Close this alert if you removed them on purpose."]
        );
      }
      const metric = title.match(/^Critical (?:Azure Monitor|OTLP metric) stress on (.+)$/i);
      if (metric) {
        const label = OPS_ALERT_METRIC_TEXT[metric[1].toLowerCase()];
        const name = label ? [`${label[0]} (${metric[1]})`, `${label[1]} (${metric[1]})`] : [metric[1], metric[1]];
        return done(
          [`지표 임계 초과: ${name[0]}`, `Metric over its threshold: ${name[1]}`],
          [`${at[0]}의 ${name[0]} 지표가 임계치를 넘었습니다.`, `${name[1]} of ${at[1]} went over its threshold.`],
          OPS_ALERT_NEXT_TEXT.metric_stress_critical
        );
      }
      if (kind === "resource_health_unavailable") {
        return done(
          ["리소스 사용 불가", "Resource unavailable"],
          [`Azure가 ${at[0]} 리소스를 사용할 수 없는 상태로 보고했습니다.`, `Azure reported ${at[1]} as unavailable.`],
          OPS_ALERT_NEXT_TEXT[kind]
        );
      }
      if (kind === "resource_health_degraded") {
        return done(
          ["리소스 성능 저하", "Resource degraded"],
          [`Azure가 ${at[0]} 리소스의 성능이 떨어졌다고 보고했습니다. 멈춘 것은 아닙니다.`, `Azure reported that ${at[1]} runs with reduced performance. It has not stopped.`],
          OPS_ALERT_NEXT_TEXT[kind]
        );
      }
      const backup = title.match(/^Azure Backup job failed: (.+)$/i);
      if (backup) {
        const job = observation.match(/^Last failed job of .+?(?: \(([^()]+)\))?: (.+), started (\S+)\.$/) || [];
        const restore = /restore/i.test(job[2] || "");
        const unnamed = backup[1] === "an item without a name";
        const item = unnamed ? ["이름 없는 항목", "an item without a name"] : [backup[1], backup[1]];
        if (job[1]) add(["항목 위치", "Where the item is"], [job[1], job[1]]);
        return done(
          restore ? [`복원 실패: ${item[0]}`, `Restore failed: ${item[1]}`] : [`백업 실패: ${item[0]}`, `Backup failed: ${item[1]}`],
          restore
            ? [`${item[0]} 항목의 마지막 복원 작업이 실패했습니다.`, `The last restore of ${item[1]} failed.`]
            : [`${item[0]} 항목의 마지막 백업 작업이 실패했습니다. 다음 작업이 성공하면 이 알림은 저절로 끝납니다.`, `The last backup job of ${item[1]} failed. This alert ends by itself when the next one succeeds.`],
          OPS_ALERT_NEXT_TEXT.backup_job_failure
        );
      }
      const full = kind === "capacity_running_out" && observation.match(/^(.+) \(([^()]+)\): (quota|subnet|NAT gateway|load balancer|firewall|App Service|AI model|AI model of FDAI), (?:(\S+) of (\S+)(?: (tokens|requests) a minute)? used \((\S+%)\)|(\S+%) used|(\S+) failed in an hour|(\S+) of (\S+) refused in an hour)\.$/);
      if (full) {
        const [, name, place, what, used, limit, unit, share, percent, failed, refused, asked] = full;
        const isModel = what.startsWith("AI model"), isOwn = what === "AI model of FDAI";
        const kinds = {
          quota: ["할당량", "Quota"], subnet: ["서브넷 주소", "Subnet addresses"], "NAT gateway": ["NAT 게이트웨이", "NAT gateway"],
          "load balancer": ["부하 분산기의 연결 포트", "Outbound ports of a load balancer"], firewall: ["방화벽의 연결 포트", "Outbound ports of a firewall"],
          "App Service": ["App Service 앱의 연결 포트", "Outbound ports of an App Service app"],
          "AI model": ["AI 모델", "AI model"], "AI model of FDAI": ["FDAI가 쓰는 AI 모델", "AI model of FDAI"],
        };
        const effect = {
          quota: ["다 쓰면 이 지역에 새로 만들 수 없습니다. 지금 있는 것은 계속 실행됩니다.", "When it is used up, nothing more can be created in this region. What exists keeps running."],
          subnet: ["다 쓰면 이 서브넷에 새 리소스가 들어가지 못해 인스턴스를 늘리거나 업데이트할 수 없습니다.", "When it is full, nothing new fits into this subnet, so adding instances and updates fail."],
          "AI model": ["다 쓰면 이 모델을 쓰는 앱의 요청이 거절됩니다.", "When it is used up, requests of the apps that use this model are refused."],
          "AI model of FDAI": ["다 쓰면 FDAI의 채팅과 판단이 멈춥니다.", "When it is used up, the chat and the judgement of FDAI stop."],
        }[what] || ["다 쓰면 밖으로 나가는 새 연결이 실패합니다.", "When they are used up, new outbound connections fail."];
        add(["종류", "Kind"], kinds[what]);
        add(what === "quota" ? ["지역", "Region"] : what === "subnet" ? ["가상 네트워크", "Virtual network"] : isModel ? ["AI 계정", "AI account"] : ["리소스 그룹", "Resource group"], [place, place]);
        const units = { tokens: ["분당 토큰 ", " tokens a minute"], requests: ["분당 요청 ", " requests a minute"] }[unit] || ["", ""];
        if (refused) {
          add(["거절된 요청", "Refused requests"], [`한 시간에 ${asked}번 중 ${refused}번`, `${refused} of ${asked} in an hour`]);
          return done(
            [`AI 모델이 요청을 거절함: ${name}`, `An AI model refuses requests: ${name}`],
            [`${name} 모델이 한도를 넘은 요청을 거절하고 있습니다. ${isOwn ? "FDAI의 채팅과 판단이 멈출 수 있습니다." : "이 모델을 쓰는 앱이 답을 받지 못합니다."} 거절이 멈추면 이 알림은 저절로 끝납니다.`,
              `The model ${name} refuses requests over its limit. ${isOwn ? "The chat and the judgement of FDAI can stop." : "Apps that use this model get no answer."} This alert ends by itself when it stops.`],
            OPS_ALERT_NEXT_TEXT[kind]
          );
        }
        add(failed ? ["실패한 연결", "Failed connections"] : ["사용량", "In use"], failed ? [`한 시간에 ${failed}번`, `${failed} in an hour`] : used ? [`${units[0]}${limit} 중 ${used} (${share})`, `${used} of ${limit}${units[1]} (${share})`] : [percent, percent]);
        return done(
          failed ? [`밖으로 나가는 연결 실패: ${name}`, `Outbound connections fail: ${name}`] : [`거의 다 씀: ${name}`, `Almost used up: ${name}`],
          failed
            ? [`${name}을(를) 지나 밖으로 나가는 연결이 실패하고 있습니다. 연결 포트가 모자랄 때 이렇게 됩니다. 실패가 멈추면 이 알림은 저절로 끝납니다.`, `Connections that leave through ${name} fail. This happens when outbound ports are used up. This alert ends by itself when it stops.`]
            : [`${effect[0]} 75% 아래로 내려가면 이 알림은 저절로 끝납니다.`, `${effect[1]} This alert ends by itself below 75%.`],
          OPS_ALERT_NEXT_TEXT[kind]
        );
      }
      const ends = kind === "credential_expiring" && observation.match(/^The (certificate|secret|key) (.+) \(([^()]+)\) (ended|ends) at (\S+)\.$/);
      if (ends) {
        const [, what, name, place, verb, at] = ends;
        const ko = { certificate: "인증서", secret: "비밀", key: "키" }[what];
        const over = verb === "ended", time = globalThis.fdaiTimezone?.format?.(at) || at;
        add(["만료 대상", "What ends"], [ko, what[0].toUpperCase() + what.slice(1)]);
        add(["보관 위치", "Where it is"], [place, place]);
        add(over ? ["끝난 시각", "Ended"] : ["끝나는 시각", "Ends"], [time, time]);
        return done(
          over ? [`${ko} 만료됨: ${name}`, `The ${what} has ended: ${name}`] : [`${ko} 만료 예정: ${name}`, `The ${what} ends soon: ${name}`],
          over
            ? [`${place}에 있는 ${ko} ${name}의 사용 기간이 끝났습니다. 이것을 쓰는 접속이나 로그인이 막힐 수 있습니다. 새로 바꾸면 이 알림은 저절로 끝납니다.`, `The ${what} ${name} in ${place} has ended. Connections and sign-ins that use it can fail. This alert ends by itself when it is renewed.`]
            : [`${place}에 있는 ${ko} ${name}의 사용 기간이 곧 끝납니다. 새로 바꾸면 이 알림은 저절로 끝납니다.`, `The ${what} ${name} in ${place} ends soon. This alert ends by itself when it is renewed.`],
          OPS_ALERT_NEXT_TEXT[kind]
        );
      }
      if (kind === "backup_vault_failed") {
        return done(
          ["백업 저장소 오류", "Backup vault problem"],
          [`Azure가 ${at[0]} 백업 저장소를 오류 상태로 보고했습니다.`, `Azure reported the backup vault ${at[1]} as failed.`],
          OPS_ALERT_NEXT_TEXT[kind]
        );
      }
      const open = title.match(/^Risky port open to the internet: rule (.+)$/i);
      if (open) {
        const seen = observation.match(/\(priority (\d+)\) lets any internet address reach (every port|port [\d, ]+) over (TCP|UDP|any protocol)\.$/) || [];
        const services = { 22: "SSH", 1433: "SQL Server", 3389: "RDP", 5432: "PostgreSQL", 6379: "Redis" };
        const ports = (seen[2] || "").match(/\d+/g)?.map((port) => (services[port] ? `${port} (${services[port]})` : port)).join(", ");
        const reach = ports ? [`${ports} 포트`, `port ${ports}`] : seen[2] ? ["모든 포트", "every port"] : ["위험 포트", "a risky port"];
        const rule = open[1] === "without a name" ? ["이름 없는 규칙", "a rule without a name"] : [`${open[1]} 규칙`, `the rule ${open[1]}`];
        add(["보안 규칙", "Security rule"], open[1] === "without a name" ? ["이름 없음", "No name"] : [open[1], open[1]]);
        if (seen[2]) add(["열린 포트", "Open ports"], ports ? [ports, ports] : ["모든 포트", "Every port"]);
        if (seen[3]) add(["프로토콜", "Protocol"], /any/.test(seen[3]) ? ["모두", "Any"] : [seen[3], seen[3]]);
        if (seen[1]) add(["우선순위", "Priority"], [seen[1], seen[1]]);
        return done(
          [`위험 포트 인터넷 개방: ${open[1] === "without a name" ? rule[0] : open[1]}`, `Risky port open to the internet: ${open[1] === "without a name" ? rule[1] : open[1]}`],
          [`${at[0]}의 ${rule[0]}이 인터넷의 모든 주소에 ${reach[0]}를 열어 두었습니다. 규칙을 고치면 이 알림은 저절로 끝납니다.`, `On ${at[1]}, ${rule[1]} opens ${reach[1]} to every internet address. This alert ends by itself when the rule is fixed.`],
          OPS_ALERT_NEXT_TEXT.nsg_risky_port
        );
      }
      const state = title.match(/^Resource .+ entered '(.+)' state$/i);
      if (state) {
        const stopped = /^(?:stopped|deallocated)$/i.test(state[1]);
        return done(
          stopped ? ["리소스 중지됨", "Resource stopped"] : [`리소스 상태 저하: ${state[1]}`, `Resource state: ${state[1]}`],
          stopped
            ? [`${at[0]} 리소스가 중지된 상태로 확인되었습니다.`, `${at[1]} was found stopped.`]
            : [`${at[0]} 리소스의 상태가 저하되었습니다: ${state[1]}.`, `The state of ${at[1]} is ${state[1]}.`],
          OPS_ALERT_NEXT_TEXT.resource_state_degraded
        );
      }
      const health = opsHealthNotice(title);
      if (health) {
        const words = OPS_HEALTH_TEXT[health.type] || OPS_HEALTH_TEXT.other;
        const said = opsHealthSaid(observation);
        const subs = said.subscriptions;
        if (said.services) add(["영향받는 서비스", "Affected services"], said.services);
        if (said.regions) add(["영향받는 지역", "Affected regions"], said.regions);
        const asked = health.type === "healthadvisory" ? health.notice.match(/^Action required:\s*(.+)$/i) : null;
        const name = asked ? ["Azure 조치 요청", "Azure action required"] : words.name;
        const read = done(name.map((text) => `${text}: ${asked ? asked[1] : health.notice}`), words.tell, words.next);
        return { ...read, target: subs || target, ...(asked ? { category: "Azure 변경 예고" } : {}) };
      }
      const agent = kind === "agent_agent_health" ? title.match(/^Agent (.+) is (\w+)$/i) : null;
      if (agent) {
        const stopped = /^stopped$/i.test(agent[2]);
        return done(
          stopped ? [`에이전트 중지: ${agent[1]}`, `Agent stopped: ${agent[1]}`] : [`에이전트 상태 이상: ${agent[1]}`, `Agent problem: ${agent[1]}`],
          stopped
            ? [`${agent[1]} 에이전트의 상태 신호가 끊겨 중지로 기록되었습니다.`, `The agent ${agent[1]} sent no status signal and was recorded as stopped.`]
            : [`${agent[1]} 에이전트의 상태가 ${agent[2]}(으)로 기록되었습니다.`, `The state of the agent ${agent[1]} was recorded as ${agent[2]}.`],
          ["에이전트 화면에서 지금 동작 중인지 확인하고, 계속 중지 상태이면 FDAI Core를 다시 시작하세요.", "Check on the agent screen whether it runs now. If it is still stopped, restart FDAI Core."]
        );
      }
      const objective = kind === "agent_verdict" ? opsMissedObjective(title, observation, at) || opsAgentSignal(title, observation, at) : null;
      if (objective) return done(...objective);
      const evidence = OPS_ALERT_EVIDENCE_TEXT[kind];
      if (evidence) {
        if (/^defender_/.test(kind)) add(["Defender 경고 이름", "Defender alert name"], title);
        return done(evidence[0], [`${at[0]}: ${evidence[1][0]}`, `${at[1]}: ${evidence[1][1]}`], evidence[2]);
      }
      // A threat rule matched an operation that has no plain name yet. The operation stays in the reference list.
      if (kind === "activity_threat_hit" && !/[가-힣]/.test(title)) {
        return done(
          ["공격에 쓰이는 방법과 비슷한 작업", "Action that resembles an attack"],
          [`활동 로그에 기록된 작업이 알려진 공격 방법과 비슷합니다. 대상은 ${at[0]}입니다.`, `An operation in the activity log resembles a known attack method. Its target is ${at[1]}.`],
          ["계획된 작업인지 확인하고, 아니면 작업한 계정을 막고 대상 리소스를 점검하세요.", "Check that it was planned. If not, block the account and check the resource."]
        );
      }
      const tool = { azure_policy: "Azure Policy", defender_for_cloud: "Defender for Cloud" }[String(alert?.source || "").toLowerCase()];
      const summary = kind === "cloud_security_posture_drift" && tool
        ? [`${tool} 점검에서 ${at[0]}의 설정이 권장 기준과 다른 것으로 확인되었습니다.`, `${tool} found a setting on ${at[1]} that differs from the recommendation.`]
        : null;
      return done(null, summary, OPS_ALERT_NEXT_TEXT[kind] || OPS_ALERT_NEXT_DEFAULT);
    }
    // </fdai-alert-text>
