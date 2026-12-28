    // Words of the operating rules screen, always as [Korean, English].
    const THEMES = [
      ["all", ["전체", "All"]], ["door", ["접근 권한과 노출", "Access"]], ["data", ["데이터 보호", "Data protection"]],
      ["pkg", ["취약한 패키지", "Packages"]], ["log", ["로그", "Logs"]], ["ops", ["안정성과 관리", "Reliability"]],
    ];
    const UNIT = {
      sub: ["구독", "subscription"], kv: ["Key Vault", "key vault"], st: ["스토리지", "storage account"], log: ["로그 저장소", "log workspace"],
      wl: ["워크로드", "workload"], db: ["데이터 서비스", "data service"], srv: ["서버", "server"], mi: ["관리 ID", "managed identity", "managed identities"],
      vnet: ["가상 네트워크", "virtual network"], disk: ["디스크", "disk"], vm: ["VM", "VM"], res: ["리소스", "resource"], app: ["컨테이너 앱", "container app"],
      subnet: ["서브넷", "subnet"], reg: ["레지스트리", "registry", "registries"], ai: ["AI 서비스", "AI service"], la: ["Logic App", "logic app"],
      rg: ["리소스 그룹", "resource group"], pkg: ["패키지", "package"],
    };
    const counted = (unit, n) => { const u = UNIT[unit] || UNIT.res; return T(`${u[0]} ${num(n)}개`, many(n, u[1], u[2])); };
    // [theme, unit, problem, why it matters, what to do, caution]
    const PROBLEM = {
      "sub-shield.ap-01": ["door", "sub", ["인터넷에서 핵심 자산까지 접근 경로 있음", "Critical assets can be reached from the internet"], ["외부에서 중요한 데이터에 닿을 수 있습니다", "Someone outside can get to important data"], ["외부 접근을 끄세요. 공개가 필요한 서비스는 Front Door 방화벽과 Private Link로 연결하세요.", "Turn off public access. Put services that must be public behind Front Door with a firewall and Private Link."], ["외부에서 접속하는 서비스가 끊길 수 있습니다.", "Services that are called from outside can lose their connection."]],
      "sub-shield.ap-02": ["data", "kv", ["핵심 자산 삭제 방지 없음", "Critical assets can be deleted"], ["지워지면 복구하지 못할 수 있습니다", "A deleted asset may be lost for good"], ["삭제 잠금을 걸고 Key Vault의 영구 삭제 방지를 켜세요.", "Add delete locks and turn on purge protection in Key Vault."], ["영구 삭제 방지는 한번 켜면 끌 수 없습니다.", "Purge protection cannot be turned off again."]],
      "sub-shield.ap-03": ["door", "sub", ["권한 상승 경로 있음", "Permissions can be escalated"], ["한 계정이 뚫리면 관리자 권한까지 얻을 수 있습니다", "One stolen account can become an administrator"], ["권한을 바꿀 수 있는 역할을 줄이고 PIM으로 필요할 때만 켜세요.", "Reduce the roles that can change permissions and activate them only when needed with PIM."], ["현재 쓰는 작업을 먼저 확인하세요.", "Check which tasks use these roles first."]],
      "object-storage.https-only.required": ["data", "st", ["스토리지 HTTP 접속 허용", "Storage accepts plain HTTP"], ["전송 중인 데이터가 노출될 수 있습니다", "Data can be read while it is sent"], ["스토리지 계정에서 HTTPS만 허용하세요.", "Allow only HTTPS on the storage account."], ["HTTP로 접속하는 앱은 먼저 바꿔야 합니다.", "Change apps that still use HTTP first."]],
      "object-storage.encryption-at-rest.required": ["data", "st", ["스토리지 이중 암호화 꺼짐", "Storage has no double encryption"], ["기본 암호화는 켜져 있어 필요할 때만 조치하면 됩니다", "Default encryption is on, so act only if you need the second layer"], ["이중 암호화가 필요하면 새 계정을 만들어 데이터를 옮기세요. 필요 없으면 규칙을 끄세요.", "If you need double encryption, create a new account and move the data. If not, turn the rule off."], ["기존 계정에서는 켤 수 없습니다.", "It cannot be turned on for an existing account."]],
      "sub-shield.ap-08": ["log", "log", ["보안 로그 하루 수집량 제한", "Security logs have a daily limit"], ["상한에 닿으면 로그가 남지 않습니다", "Nothing is recorded after the limit is reached"], ["하루 상한을 없애거나 보안 로그를 전용 저장소로 나누세요.", "Remove the daily cap or move security logs to a workspace of their own."], ["수집량이 늘면 비용도 늘어납니다.", "More data costs more."]],
      "secret-store.diagnostic-settings-required": ["log", "kv", ["Key Vault 접근 기록 없음", "Key Vault access is not recorded"], ["비밀값이 유출되어도 추적하기 어렵습니다", "A leaked secret is hard to trace"], ["진단 설정에서 감사 로그를 Log Analytics로 보내세요.", "Send the audit logs to Log Analytics in the diagnostic settings."], ["로그 저장 비용이 발생합니다.", "Storing logs costs money."]],
      "secret-store.purge-protection.enabled": ["data", "kv", ["Key Vault 영구 삭제 방지 꺼짐", "Key Vault purge protection is off"], ["지운 비밀값과 키를 복구하지 못할 수 있습니다", "Deleted secrets and keys may be lost for good"], ["Key Vault의 영구 삭제 방지를 켜세요.", "Turn on purge protection in Key Vault."], ["한번 켜면 끌 수 없습니다.", "It cannot be turned off again."]],
      "sub-shield.ap-05": ["door", "wl", ["한 워크로드에 관리 ID 여러 개", "One workload has several managed identities"], ["침해되면 여러 권한이 함께 노출됩니다", "An intruder would get all of their permissions at once"], ["워크로드마다 관리 ID를 하나만 연결하고 필요한 권한만 주세요.", "Attach one managed identity to each workload with only the permissions it needs."]],
      "object-storage.soft-delete-blob": ["data", "st", ["스토리지 삭제 복구 꺼짐", "Deleted files cannot be restored"], ["지운 파일을 되돌릴 수 없습니다", "Soft delete for blobs is off"], ["Blob 일시 삭제를 켜고 보존 기간을 정하세요.", "Turn on blob soft delete and choose how long to keep files."], ["보존 기간 동안 저장 비용이 발생합니다.", "Kept files cost storage."]],
      "sub-shield.ap-07": ["door", "db", ["암호와 공유 키 접속 허용", "Passwords and shared keys are accepted"], ["키가 유출되면 데이터에 접근할 수 있습니다", "A leaked key opens the data"], ["Entra ID 인증으로 바꾼 뒤 암호와 공유 키 접속을 끄세요.", "Move to Entra ID sign-in, then turn off passwords and shared keys."], ["키를 쓰는 앱이 있는지 먼저 확인하세요.", "Check first whether an app still uses a key."]],
      "object-storage.private-endpoint.required": ["door", "st", ["스토리지 전용 네트워크 미설정", "Storage has no private network"], ["공용 인터넷에서 접근할 수 있습니다", "It can be reached from the public internet"], ["프라이빗 엔드포인트를 연결한 뒤 공용 접근을 끄세요.", "Connect a private endpoint, then turn off public access."], ["외부에서 접속하는 앱이 있는지 먼저 확인하세요.", "Check first whether an app connects from outside."]],
      "postgresql-server.high-availability": ["ops", "srv", ["PostgreSQL 고가용성 꺼짐", "PostgreSQL high availability is off"], ["장애가 나면 서비스가 멈출 수 있습니다", "A failure can stop the service"], ["고가용성을 영역 중복으로 설정하세요.", "Set high availability to zone redundant."], ["예비 서버 비용이 추가됩니다.", "The standby server costs extra."]],
      "subscription.role-assignment.no-standing-privileged-access": ["door", "sub", ["상시 관리자 권한 있음", "Permanent administrator access"], ["필요할 때만 켜는 방식이 안전합니다", "Access that is switched on only when needed is safer"], ["PIM에서 필요할 때만 활성화하는 권한으로 바꾸세요.", "Change it in PIM to access that is activated only when needed."], ["비상용 관리자 계정은 남겨 두세요.", "Keep the emergency administrator accounts."]],
      "managed-identity.role-assignment.no-wildcard-action": ["door", "mi", ["관리 ID에 모든 작업 허용", "A managed identity may do anything"], ["필요한 권한만 남겨야 합니다", "Only the needed permissions should remain"], ["필요한 작업만 담은 역할로 바꾸세요.", "Use a role that contains only the needed actions."], ["현재 쓰는 작업을 먼저 확인하세요.", "Check which actions are in use first."]],
      "network.vnet.ddos-plan.required": ["door", "vnet", ["가상 네트워크 DDoS 보호 없음", "Virtual network has no DDoS protection"], ["외부에 공개된 네트워크부터 확인하세요", "Start with networks that are open to the internet"], ["외부에 공개된 네트워크에 DDoS 보호 계획을 연결하세요.", "Attach a DDoS protection plan to networks that are open to the internet."], ["월 고정 비용이 발생합니다.", "It has a fixed monthly price."]],
      "object-storage.diagnostic-settings-required": ["log", "st", ["스토리지 접근 기록 없음", "Storage access is not recorded"], ["누가 읽거나 지웠는지 알 수 없습니다", "Nobody can tell who read or deleted a file"], ["진단 설정에서 읽기, 쓰기, 삭제 로그를 Log Analytics로 보내세요.", "Send the read, write, and delete logs to Log Analytics in the diagnostic settings."], ["로그 저장 비용이 발생합니다.", "Storing logs costs money."]],
      "disk.snapshot-policy.required": ["ops", "disk", ["디스크 자동 백업 없음", "Disks have no automatic backup"], ["손상되면 복구할 시점이 없습니다", "A damaged disk has nothing to go back to"], ["디스크를 자동 스냅샷이나 백업 정책에 등록하세요.", "Add the disks to a snapshot or backup policy."], ["스냅샷 저장 비용이 발생합니다.", "Snapshots cost storage."]],
      "compute.vm.managed-identity.assigned": ["door", "vm", ["VM 관리 ID 없음", "VM has no managed identity"], ["앱이 비밀키를 직접 보관할 수 있습니다", "Apps may keep secret keys themselves"], ["VM에 관리 ID를 연결하고 앱의 비밀키를 대체하세요.", "Attach a managed identity and use it instead of secret keys."]],
      "object-storage.versioning-enabled": ["data", "st", ["스토리지 버전 관리 꺼짐", "Storage keeps no older versions"], ["덮어쓴 파일을 되돌릴 수 없습니다", "An overwritten file cannot be restored"], ["Blob 버전 관리를 켜세요.", "Turn on blob versioning."], ["이전 버전의 저장 비용이 발생합니다.", "Older versions cost storage."]],
      "postgresql-server.diagnostic-settings-required": ["log", "srv", ["PostgreSQL 로그 수집 안 됨", "PostgreSQL logs are not collected"], ["장애 원인을 찾기 어렵습니다", "The cause of a failure is hard to find"], ["진단 설정에서 로그를 Log Analytics로 보내세요.", "Send the logs to Log Analytics in the diagnostic settings."], ["로그 저장 비용이 발생합니다.", "Storing logs costs money."]],
      tags: ["ops", "rg", ["필수 태그 없음", "Required tags are missing"], ["비용 센터, 환경, 소유자를 구분할 수 없습니다", "Cost center, environment, and owner are unknown"], ["리소스 그룹부터 비용 센터, 환경, 소유자 태그를 추가하세요.", "Add cost center, environment, and owner tags, starting with the resource groups."]],
    };
    // Optional hardening goes last in its group.
    const LAST = new Set(["object-storage.encryption-at-rest.required"]);
    // Azure Policy and Defender name one problem in several ways. [pattern on the name, item to join, ...as in PROBLEM]
    const REPORTED = [
      [/secure transfer to storage/i, "object-storage.https-only.required"],
      [/logs in key vault/i, "secret-store.diagnostic-settings-required"],
      [/key vaults should have deletion protection/i, "secret-store.purge-protection.enabled"],
      [/storage accounts? should use (a )?private link/i, "object-storage.private-endpoint.required"],
      [/postgresql flexible server should have microsoft entra/i, "sub-shield.ap-07"],
      [/authentication should be enabled on azure container apps/i, "az:ca-auth", "door", "app", ["컨테이너 앱 인증 없음", "Container app has no sign-in"], ["주소를 아는 누구나 접속할 수 있습니다", "Anyone who knows the address can open it"], ["컨테이너 앱의 인증을 켜세요.", "Turn on authentication for the container app."], ["로그인 없이 호출하는 시스템이 있는지 먼저 확인하세요.", "Check first whether a system calls it without signing in."]],
      [/container apps should not be exposed/i, "az:ca-public", "door", "app", ["컨테이너 앱이 인터넷에 공개됨", "Container app is open to the internet"], ["외부 접속이 필요 없다면 막는 편이 안전합니다", "Close it if nobody outside needs it"], ["외부 접속을 끄고 내부 접속만 허용하세요.", "Turn off external access and allow only internal access."], ["외부 사용자가 쓰는 앱인지 먼저 확인하세요.", "Check first whether people outside use the app."]],
      [/subnets should be associated/i, "az:nsg", "door", "subnet", ["서브넷에 접근 규칙 없음", "Subnet has no access rules"], ["원하지 않는 접속을 막지 못합니다", "Unwanted connections are not blocked"], ["서브넷에 네트워크 보안 그룹(NSG)을 연결하세요.", "Attach a network security group (NSG) to the subnet."], ["필요한 포트를 먼저 허용하세요.", "Allow the needed ports first."]],
      [/internet traffic should be routed|protected by azure firewall/i, "az:fw", "door", "vnet", ["방화벽 없이 인터넷 연결", "Internet traffic without a firewall"], ["나가는 트래픽을 검사하지 못합니다", "Outgoing traffic is not inspected"], ["Azure Firewall을 거치도록 경로를 바꾸세요.", "Route the traffic through Azure Firewall."], ["방화벽 비용이 추가됩니다.", "The firewall costs extra."]],
      [/ssh keys/i, "az:ssh", "door", "vm", ["Linux VM 암호 로그인 허용", "Linux VM accepts passwords"], ["암호가 유출되면 접속할 수 있습니다", "A leaked password opens the VM"], ["SSH 키로 로그인하고 암호 로그인을 끄세요.", "Sign in with SSH keys and turn off passwords."], ["키로 접속되는지 먼저 확인하세요.", "Check first that the key works."]],
      [/ip forwarding/i, "az:ipf", "door", "vm", ["VM IP 전달 켜짐", "VM forwards IP traffic"], ["다른 곳의 트래픽을 중계할 수 있습니다", "It can relay traffic of others"], ["필요하지 않으면 IP 전달을 끄세요.", "Turn off IP forwarding if it is not needed."], ["방화벽이나 라우터로 쓰는 VM은 제외하세요.", "Leave out VMs that work as a firewall or router."]],
      [/registries should use private link|registries should not allow unrestricted/i, "az:acr-net", "door", "reg", ["컨테이너 레지스트리 공용 접속 허용", "Container registry is open to the internet"], ["외부에서 이미지 저장소에 접근할 수 있습니다", "The image store can be reached from outside"], ["프라이빗 엔드포인트를 연결하고 공용 접속을 제한하세요.", "Connect a private endpoint and limit public access."], ["빌드 서버의 접속 경로를 먼저 확인하세요.", "Check first how build servers connect."]],
      [/storage accounts? (should restrict|with firewall)|storage accounts with firewall/i, "az:st-net", "door", "st", ["스토리지 네트워크 제한 없음", "Storage has no network limits"], ["모든 네트워크에서 접근할 수 있습니다", "It can be reached from every network"], ["허용할 네트워크만 지정하세요.", "Allow only the networks you name."], ["사용 중인 앱의 네트워크를 먼저 추가하세요.", "Add the networks of the apps in use first."]],
      [/(ai services|foundry) resources should/i, "az:ai-net", "door", "ai", ["AI 서비스 공용 접속 허용", "AI service is open to the internet"], ["외부에서 모델 주소에 접근할 수 있습니다", "The model address can be reached from outside"], ["프라이빗 링크를 연결하고 네트워크를 제한하세요.", "Connect a private link and limit the networks."], ["호출하는 앱의 연결을 먼저 확인하세요.", "Check first how the calling apps connect."]],
      [/guest accounts|blocked accounts/i, "az:accounts", "door", "sub", ["정리할 외부 계정이나 차단된 계정 있음", "Guest or blocked accounts still have access"], ["쓰지 않는 계정에 권한이 남아 있습니다", "Unused accounts keep their permissions"], ["필요 없는 계정의 권한을 제거하세요.", "Remove the permissions of accounts nobody needs."], ["아직 쓰는 외부 협력 계정인지 확인하세요.", "Check whether a partner still uses the account."]],
      [/secrets should have an expiration/i, "az:kv-exp", "data", "kv", ["Key Vault 비밀값에 만료일 없음", "Key Vault secrets never expire"], ["유출된 비밀값이 계속 쓰일 수 있습니다", "A leaked secret keeps working"], ["비밀값에 만료일을 정하세요.", "Set an expiry date on the secrets."], ["만료 전에 교체할 방법을 준비하세요.", "Prepare how to replace them before they expire."]],
      [/disk encryption|encryption at host/i, "az:vm-enc", "data", "vm", ["VM 디스크 암호화 부족", "VM disks are not fully encrypted"], ["임시 디스크와 캐시는 암호화되지 않습니다", "Temporary disks and caches are not encrypted"], ["호스트 암호화를 켜세요.", "Turn on encryption at host."], ["VM을 중지한 뒤 바꿔야 합니다.", "The VM must be stopped to change it."]],
      [/postgresqlflexibleserver_(ssl|tls)/i, "az:pg-tls", "data", "srv", ["PostgreSQL 암호화 연결 설정 미흡", "PostgreSQL encryption settings are weak"], ["연결이 암호화되지 않을 수 있습니다", "Connections may not be encrypted"], ["TLS 연결을 필수로 설정하세요.", "Require TLS connections."], ["TLS를 지원하지 않는 앱이 있는지 확인하세요.", "Check whether an app does not support TLS."]],
      [/backup should be enabled/i, "az:vm-backup", "ops", "vm", ["VM 백업 없음", "VM has no backup"], ["장애가 나면 되돌릴 수 없습니다", "There is nothing to restore after a failure"], ["Azure Backup을 켜세요.", "Turn on Azure Backup."], ["백업 저장 비용이 추가됩니다.", "Backups cost storage."]],
      [/registry container images/i, "az:acr-cve", "pkg", "reg", ["레지스트리 이미지에 취약점 있음", "Images in the registry have vulnerabilities"], ["최신 기본 이미지로 다시 빌드하세요", "Rebuild them on a current base image"], ["취약점이 있는 이미지를 다시 빌드하세요.", "Rebuild the images that have vulnerabilities."], ["수정 버전이 아직 없을 수 있습니다.", "A fixed version may not exist yet."]],
      [/system updates|vulnerability assessment|vulnerability findings|secret findings/i, "az:vm-vuln", "pkg", "vm", ["VM 취약점 점검과 업데이트 필요", "VM needs updates or a vulnerability check"], ["설치하지 않은 업데이트나 점검 결과가 있습니다", "Updates or findings are waiting"], ["업데이트를 설치하고 점검 결과를 확인하세요.", "Install the updates and read the findings."], ["업데이트 뒤 다시 시작해야 할 수 있습니다.", "The VM may need a restart."]],
      [/guest (configuration|attestation)|trusted boot|security baseline/i, "az:vm-guest", "ops", "vm", ["VM 보안 점검 도구 없음", "VM has no security check inside"], ["VM 내부 설정을 확인하지 못합니다", "Settings inside the VM cannot be checked"], ["게스트 구성과 증명 확장을 설치하세요.", "Install the guest configuration and attestation extensions."], ["지원하는 운영체제인지 확인하세요.", "Check whether the operating system is supported."]],
      [/email notification|contact email/i, "az:contact", "ops", "sub", ["보안 알림 받을 연락처 없음", "Nobody receives the security alerts"], ["심각한 경고를 놓칠 수 있습니다", "A serious alert can go unread"], ["구독에 보안 연락처와 메일 알림을 설정하세요.", "Set a security contact and email alerts for the subscription."]],
      [/defender|cspm/i, "az:defender", "ops", "sub", ["Microsoft Defender 보호 꺼짐", "Microsoft Defender protection is off"], ["위협을 자동으로 찾지 못합니다", "Threats are not found automatically"], ["필요한 서비스의 Defender 보호를 켜세요.", "Turn on Defender for the services that need it."], ["서비스마다 비용이 추가됩니다.", "Each service costs extra."]],
      [/diagnosticsetting/i, "az:diag", "log", "la", ["Logic App 로그 수집 안 됨", "Logic app logs are not collected"], ["실패 원인을 찾기 어렵습니다", "The cause of a failure is hard to find"], ["진단 설정에서 로그를 Log Analytics로 보내세요.", "Send the logs to Log Analytics in the diagnostic settings."], ["로그 저장 비용이 추가됩니다.", "Storing logs costs money."]],
    ];
    const KIND_UNIT = { "resource-group": "rg", "object-storage": "st", "compute.vm": "vm" };

    // ---- the other tabs ----
    const STANDARD = {
      msrc: ["Microsoft 긴급 보안 권고 (MSRC)", "Microsoft security updates (MSRC)"], mcsb: ["Microsoft 보안 기준 (MCSB)", "Microsoft cloud security benchmark (MCSB)"],
      caf: ["클라우드 도입 (CAF)", "Cloud Adoption Framework (CAF)"], waf: ["아키텍처 모범 사례 (WAF)", "Well-Architected Framework (WAF)"], wara: ["신뢰성 (WARA)", "Reliability assessment (WARA)"],
      casa: ["보안 성숙도 (CASA)", "Security maturity (CASA)"], golive: ["운영 전환 준비 (Go-Live)", "Go-live readiness"], "alz-review": ["랜딩 존 (ALZ)", "Azure landing zone (ALZ)"],
      "mission-critical": ["중요 업무 시스템", "Mission-critical workloads"], "waf-maturity": ["아키텍처 성숙도 (WAF)", "Architecture maturity (WAF)"], finops: ["비용 관리 (FinOps)", "Cost management (FinOps)"], devops: ["DevOps 역량", "DevOps capability"],
      "unknown-vuln": ["취약점 사전 점검", "Early vulnerability check"],
    };
    const ANSWER = {
      implemented_verified: ["적용 완료, 증적 있음", "Done, with evidence"], partial_with_mitigation: ["일부 적용", "Partly done"], planned_remediation: ["미적용", "Not done"], not_applicable_scope: ["해당 없음", "Does not apply"],
      patched_verified: ["수정 버전 적용 완료", "Fixed version installed"], mitigation_applied: ["다른 방법으로 막아 둠", "Blocked in another way"], not_affected_component: ["쓰지 않음", "Not used here"], remediation_scheduled: ["영향 있음, 수정 예정", "Affected, fix planned"],
      reviewed_false_positive: ["문제 아님", "Not a problem"], mitigation_in_place: ["이미 막아 둠", "Already blocked"], needs_dynamic_proof: ["검증과 수정 필요", "Needs a check and a fix"],
    };
    const COMMON_ANSWERS = ["implemented_verified", "partial_with_mitigation", "planned_remediation", "not_applicable_scope"];
    const RESULT = {
      bad: ["개선 필요", "Needs work"], ask: ["답변 필요", "Needs an answer"], wait: ["자료 대기", "Waiting for data"], ok: ["충족", "Met"], out: ["대상 없음", "Does not apply"], none: ["미확인", "Not checked"],
    };
    const RESULT_OF = { auto_compliant: "ok", auto_violated: "bad", not_in_scope: "out", interview_required: "ask", awaiting_evidence: "wait" };
    /** An answer counts as met only when it says so. An answer that names a gap is still something to improve. */
    const ANSWERED = { satisfied: "ok", violated: "bad", mitigated: "bad", unverified: "bad", not_applicable: "out" };
    const resultOf = (c) => (c.assessment_state === "operator_interviewed" ? ANSWERED[c.satisfaction] : RESULT_OF[c.assessment_state]) || "none";
    const RETIRE = {
      "adv.ret.keyvault-api-2026": [["Key Vault 이전 API를 쓰나요?", "Do you still use the old Key Vault API?"], ["API 버전을 2026-02-01 이상으로 올리세요.", "Move to API version 2026-02-01 or later."]],
      "adv.ret.logs-ingestion-api": [["로그 수집 이전 API를 쓰나요?", "Do you still use the old log ingestion API?"], ["새 수집 방식(데이터 수집 규칙)으로 옮기세요.", "Move to the new way of ingestion (data collection rules)."]],
    };
    const DOWNTIME = { zero_downtime: ["중단 없음", "No interruption"], low_risk_network_cutover: ["연결이 잠깐 끊길 수 있음", "Connections can drop for a moment"], restart_required: ["다시 시작 필요", "Needs a restart"], redeploy_required: ["다시 배포 필요", "Needs a redeployment"] };
    const COST = { no_cost_impact: ["추가 비용 없음", "No extra cost"], low_cost_impact: ["조금 늘어남", "A little more"], low: ["조금 늘어남", "A little more"], medium: ["늘어남", "More"] };
    const PILLAR = { security: ["보안", "Security"], reliability: ["신뢰성", "Reliability"], cost: ["비용", "Cost"], performance: ["성능", "Performance"], operational_excellence: ["운영", "Operations"] };
    const EVENT = { ServiceIssue: ["Azure 장애", "Azure outage"], PlannedMaintenance: ["예정된 점검", "Planned maintenance"], HealthAdvisory: ["변경 안내", "Health advisory"], SecurityAdvisory: ["보안 안내", "Security advisory"] };
    const EVENT_TODO = {
      HealthAdvisory: ["원문을 읽고 기한 전에 바꾸세요.", "Read the notice and make the change before the date."],
      PlannedMaintenance: ["점검 시간에 연결이 끊겨도 되는지 확인하세요.", "Check whether a lost connection is acceptable at that time."],
      SecurityAdvisory: ["원문을 읽고 영향이 있는지 확인하세요.", "Read the notice and check whether you are affected."],
      ServiceIssue: ["Azure가 복구할 때까지 다른 지역이나 크기를 쓰세요.", "Use another region or size until Azure has fixed it."],
    };
    const WATCH = [["hit", ["이상 발견", "Problem found"]], ["set", ["설정 필요", "Needs setup"]], ["off", ["작동 안 함", "Not running"]], ["none", ["자료 부족", "Not enough data"]], ["ok", ["정상", "Running"]], ["", ["상태 모름", "Unknown"]]];
    const WATCH_WHY = {
      ok: ["정상적으로 지켜보고 있습니다.", "It is watching as it should."], hit: ["기준에 맞지 않는 상태가 발견됐습니다.", "Something was found that breaks the rule."],
      set: ["필요한 설정이 비어 있습니다. 정상 작업도 알리거나 일부를 놓칠 수 있습니다.", "A needed setting is empty. It may report normal work or miss something."],
      off: ["지금은 지켜보지 못합니다.", "It is not watching right now."], none: ["아직 자료가 부족해 판단하지 못합니다.", "There is not enough data to judge yet."], "": ["관제 서비스에 연결되지 않아 알 수 없습니다.", "Unknown, because the monitoring service did not answer."],
    };
    // The names of MITRE ATT&CK are the same in every language.
    const MITRE = {
      "T1041": "Exfiltration Over C2 Channel", "T1048": "Exfiltration Over Alternative Protocol", "T1053": "Scheduled Task/Job",
      "T1059": "Command and Scripting Interpreter", "T1070": "Indicator Removal", "T1071": "Application Layer Protocol", "T1078": "Valid Accounts",
      "T1078.004": "Cloud Accounts", "T1098": "Account Manipulation", "T1098.001": "Additional Cloud Credentials",
      "T1098.003": "Additional Cloud Roles", "T1110": "Brute Force", "T1190": "Exploit Public-Facing Application", "T1199": "Trusted Relationship",
      "T1484.002": "Trust Modification", "T1485": "Data Destruction", "T1490": "Inhibit System Recovery", "T1496": "Resource Hijacking",
      "T1505.003": "Web Shell", "T1530": "Data from Cloud Storage", "T1537": "Transfer Data to Cloud Account",
      "T1550.001": "Application Access Token", "T1552": "Unsecured Credentials", "T1552.001": "Credentials In Files", "T1552.007": "Container API",
      "T1556": "Modify Authentication Process", "T1556.006": "Multi-Factor Authentication", "T1562": "Impair Defenses",
      "T1562.001": "Disable or Modify Tools", "T1562.004": "Disable or Modify System Firewall", "T1562.007": "Disable or Modify Cloud Firewall",
      "T1562.008": "Disable or Modify Cloud Logs", "T1578": "Modify Cloud Compute Infrastructure", "T1578.002": "Create Cloud Instance",
      "T1609": "Container Administration Command",
    };
    const AREA = { activity_log: ["활동 로그", "Activity log"], periodic_query: ["주기 점검", "Periodic check"], extended: ["ID, 네트워크, 비용, Defender", "Identity, network, cost, Defender"] };
    const LENS = {
      "missing-authorization": ["권한 확인 누락", "Missing permission check"], "authentication-bypass": ["로그인 우회", "Sign-in bypass"], "sql-injection": ["SQL 삽입", "SQL injection"], "command-injection": ["운영체제 명령 삽입", "Command injection"],
      "path-traversal": ["허용하지 않은 파일 접근", "Access to files outside the allowed folder"], "server-side-request-forgery": ["서버를 통한 내부 접속 (SSRF)", "Internal access through the server (SSRF)"], "unsafe-deserialization": ["위험한 데이터 변환", "Unsafe deserialization"],
      "memory-safety": ["메모리 오류", "Memory errors"], "xml-external-entity": ["XML 외부 파일 읽기", "XML external files (XXE)"], "weak-cryptography": ["약한 암호화", "Weak encryption"],
    };
    // What each weakness makes possible, and how to fix it.
    const LENS_HELP = {
      "missing-authorization": [["요청의 ID만 바꿔서 다른 사용자의 데이터를 볼 수 있습니다.", "Someone can read the data of another user by changing the id in a request."], ["조회와 변경마다 그 대상에 권한이 있는지 서버에서 확인하세요.", "Check on the server, for every read and change, that the caller may use that item."]],
      "authentication-bypass": [["로그인하지 않고 관리자 기능을 쓸 수 있습니다.", "Admin functions can be used without signing in."], ["모든 비공개 주소에 로그인을 요구하고, 역할은 서버가 검증한 토큰에서만 읽으세요.", "Require a sign-in on every private address, and read the role only from a token that the server has verified."]],
      "sql-injection": [["입력값으로 데이터베이스 내용을 빼내거나 바꿀 수 있습니다.", "Input can be used to read or change the database."], ["SQL에 값을 이어 붙이지 말고 매개 변수로 넘기세요.", "Pass values as parameters. Do not join them into the SQL text."]],
      "command-injection": [["입력값으로 서버에서 명령을 실행할 수 있습니다.", "Input can run commands on the server."], ["셸을 거치지 말고 명령과 인수를 따로 넘기세요.", "Do not use a shell. Pass the command and its arguments separately."]],
      "path-traversal": [["`../`를 넣어 비밀 값이 든 파일을 읽을 수 있습니다.", "Files that hold secrets can be read with `../`."], ["실제 경로를 구한 다음 허용한 폴더 안인지 확인하세요.", "Resolve the real path, then check that it is inside the allowed folder."]],
      "server-side-request-forgery": [["서버가 대신 접속하게 만들어 Azure 인증 토큰을 빼낼 수 있습니다.", "The server can be made to connect elsewhere and give away an Azure sign-in token."], ["접속할 주소를 허용 목록으로 제한하고 내부 주소는 막으세요.", "Allow only listed addresses, and block internal ones."]],
      "unsafe-deserialization": [["조작한 데이터로 서버에서 코드를 실행할 수 있습니다.", "Crafted data can run code on the server."], ["JSON처럼 데이터만 담는 형식을 쓰고 구조를 검사하세요.", "Use a format that holds only data, such as JSON, and check its structure."]],
      "memory-safety": [["너무 긴 입력으로 메모리를 망가뜨리거나 내용을 읽을 수 있습니다.", "Input that is too long can damage the memory or reveal it."], ["길이와 위치를 확인한 뒤 읽고 쓰세요. 안전하지 않은 코드는 줄이세요.", "Check length and position before reading or writing. Keep unsafe code small."]],
      "xml-external-entity": [["XML 파일을 올려 서버의 파일을 읽을 수 있습니다.", "An uploaded XML file can read files of the server."], ["XML을 읽을 때 DTD와 외부 파일 읽기를 끄세요.", "Turn off DTDs and external files when reading XML."]],
      "weak-cryptography": [["토큰을 추측하거나 비밀번호를 풀 수 있습니다.", "Tokens can be guessed and passwords recovered."], ["암호화는 AES-GCM, 서명은 SHA-256 이상, 비밀번호는 Argon2id를 쓰세요.", "Use AES-GCM to encrypt, SHA-256 or stronger to sign, and Argon2id for passwords."]],
    };
    const TOOL = {
      "python-stdlib-ast": ["Python AST", ["Python 코드의 구조를 읽습니다.", "Reads the structure of Python code."]], "tree-sitter": ["Tree-sitter", ["Java 코드의 구조를 읽습니다.", "Reads the structure of Java code."]],
      "tree-sitter-java": ["Tree-sitter Java", ["Java 문법을 제공합니다.", "Holds the grammar of Java."]], typescript: ["TypeScript", ["TypeScript 코드의 타입과 이름을 확인합니다.", "Resolves types and names of TypeScript code."]],
      "openjdk-javac": ["OpenJDK javac", ["Java 코드의 타입과 이름을 확인합니다.", "Resolves types and names of Java code."]], roslyn: ["Roslyn", ["C# 코드의 타입과 데이터 흐름을 확인합니다.", "Resolves types and data flow of C# code."]],
      joern: ["Joern", ["연구와 비교에만 씁니다.", "Used only for research and comparison."]], "codeql-cli": ["CodeQL", ["비교에만 씁니다. 제품에는 들어 있지 않습니다.", "Used only for comparison. It is not part of the product."]],
    };
    const POLICY = {
      "fdai.code-security.severity": [["심각도 기준", "How severity is set"], ["영향, 공격 방법, 필요한 권한을 보고 심각도를 정합니다.", "Severity follows the impact, the way of attack, and the permissions it needs."]],
      "fdai.code-security.priority": [["조치 기한 기준", "How the deadline is set"], ["실제 악용 여부와 외부 노출을 보고 조치 기한을 정합니다.", "The deadline follows real attacks and exposure to the internet."]],
      "fdai.code-security.weakness-classes": [["약점 분류", "Kinds of weakness"], ["약점마다 무엇으로 확인하고 증명하는지 정합니다.", "Says how each weakness is checked and proven."]],
      "fdai.code-security.remediation": [["자동 수정 범위", "What an automatic fix may change"], ["자동 수정이 바꿀 수 없는 파일과 꼭 통과할 테스트를 정합니다.", "Names the files a fix may not change and the tests it must pass."]],
    };
    const STAGE = {
      hypothesis: [["AI가 찾은 신호", "Signal found by AI"], ["AI 모델 여러 개가 함께 검토합니다. 확인된 취약점이 아닙니다.", "Several AI models review it. It is not a confirmed vulnerability."]],
      reported: [["스캐너가 찾음", "Found by a scanner"], ["Trivy, OSV-Scanner, Gitleaks가 찾은 결과입니다.", "Results of Trivy, OSV-Scanner, and Gitleaks."]],
      corroborated: [["여러 도구가 함께 찾음", "Found by several tools"], ["둘 이상의 도구가 같은 결과를 냈습니다.", "Two or more tools gave the same result."]],
      verified: [["코드에서 확인", "Checked in the code"], ["데이터가 실제로 위험한 코드까지 가는지 확인합니다.", "Checks whether data really reaches the dangerous code."]],
      proven: [["재현 성공", "Reproduced"], ["격리된 환경에서 실제로 재현합니다.", "Really reproduced in an isolated environment."]],
    };
    const TOPIC = { log: ["로그", "Logs"], net: ["네트워크", "Network"], enc: ["암호화와 키", "Encryption and keys"], id: ["인증과 권한", "Sign-in and access"], ha: ["백업과 가용성", "Backup and availability"], threat: ["취약점과 위협", "Vulnerabilities and threats"], tag: ["태그와 비용", "Tags and cost"], cfg: ["기본 설정", "Basic settings"] };
    const SOURCE = { azure_policy: "Azure Policy", kube_bench: "CIS Kubernetes", defender: "Defender", "subscription-shield": "FDAI", fdai: "FDAI", custom: "FDAI", mcsb: "MCSB", waf: "WAF", cis: "CIS Azure", aks_baseline: "AKS baseline" };
    const LIVE = { bad: ["조치 필요", "To fix"], ok: ["문제 없음", "No problem"], none: ["미확인", "Not checked"], off: ["꺼짐", "Off"], ref: ["검사 안 함", "Not checked by FDAI"] };
