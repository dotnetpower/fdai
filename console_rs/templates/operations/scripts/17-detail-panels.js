    /* ---------------- DETAIL PANELS: SHARED SECTIONS AND WHAT AN ALERT MEANS ---------------- */
    // <fdai-ops-detail-text>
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
      "pq-02": [
        ["공용 IP 신규 생성", "New public IP address"],
        ["이 공용 IP가 필요한지 확인하고, 아니면 연결을 해제하고 삭제하세요.", "Check that this public IP is needed. If not, detach and delete it."],
      ],
      "pq-03": [
        ["App Service 설정 이탈", "App Service setting drift"],
        ["앱 설정 WEBSITE_RUN_FROM_PACKAGE와 SCM 기본 인증 값을 기준과 비교하세요.", "Compare the WEBSITE_RUN_FROM_PACKAGE setting and SCM basic authentication with the standard."],
      ],
      activity_log_coverage_gap: [
        ["활동 로그 수집 범위 누락", "Activity log coverage gap"],
        ["읽을 수 없는 구독의 작업 영역 권한과 활동 로그 내보내기 설정을 확인하세요.", "Check workspace access and the activity log export for the subscriptions that cannot be read."],
      ],
    };
    const OPS_ALERT_NEXT_TEXT = {
      resource_health_unavailable: ["Azure Portal의 리소스 상태에서 원인을 확인하고, 직접 중지한 리소스이면 이 알림을 확인 처리하세요.", "Check the cause under Resource health in the Azure portal. If you stopped the resource, acknowledge this alert."],
      resource_state_degraded: ["의도한 중지인지 확인하고, 아니면 리소스를 다시 시작하세요.", "Check that the stop was intended. If not, start the resource again."],
      metric_stress_critical: ["같은 시간대의 지표 추이를 확인하고, 계속 높으면 용량이나 호출량을 점검하세요.", "Check the metric trend for the same period. If it stays high, review capacity and call volume."],
      service_health_outage: ["Azure 서비스 상태에서 영향 지역과 복구 안내를 확인하세요.", "Check the affected region and the recovery notice in Azure Service Health."],
      cloud_security_posture_drift: ["의도한 설정인지 먼저 확인하고, 아니면 권장 설정에 맞게 바꾸세요.", "First check that the setting is intended. If not, change it to the recommended setting."],
      forseti_opa_violation: ["의도한 설정인지 먼저 확인하고, 아니면 기준에 맞게 바꾸세요.", "First check that the setting is intended. If not, change it to meet the rule."],
    };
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
      const threat = observation.match(/^(\S+) on (\S+)(?: \(([A-Z][\w.]*) - (.+)\))?$/);
      const quoted = title.match(/`([^`]+)`/);
      const operation = fields.op || (kind === "activity_threat_hit" && threat ? threat[1] : "") || (quoted && quoted[1].includes("/") ? quoted[1] : "");
      const target = opsAlertTarget(alert?.resource);
      const at = target || ["대상 기록 없음", "No target recorded"];
      const facts = [];
      const add = (label, value) => { if (value) facts.push([label, Array.isArray(value) ? value : [value, value]]); };
      const caller = /^[0-9a-f]{8}-[0-9a-f-]{27}$/i.test(fields.caller || "")
        ? [`앱 또는 관리 ID (${fields.caller.slice(0, 8)}...)`, `App or managed identity (${fields.caller.slice(0, 8)}...)`]
        : fields.caller;
      add(["실행한 주체", "Caller"], caller);
      if (Number(fields.suppressed_duplicates) > 0) {
        add(["묶인 중복 알림", "Grouped duplicates"], [`${fields.suppressed_duplicates}건`, fields.suppressed_duplicates]);
      }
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
      const check = OPS_MONITOR_CHECK_TEXT[kind.replace(/^fdai\.mon\./, "")];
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
        if (/pq-02$/.test(kind)) summary = [`공용 IP가 새로 만들어졌습니다. 대상은 ${at[0]}입니다.`, `A new public IP address was created. The target is ${at[1]}.`];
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
      const outage = title.match(/^Azure Service Health Active Outage:\s*(?:Active - )?(.+)$/i);
      if (outage) {
        const notice = outage[1].match(/^Action required:\s*(.+)$/i);
        if (notice) {
          return {
            ...done(
              [`Azure 조치 요청: ${notice[1]}`, `Azure action required: ${notice[1]}`],
              [`Azure가 조치가 필요한 변경을 알렸습니다: ${notice[1]}.`, `Azure announced a change that needs action: ${notice[1]}.`],
              ["Azure 서비스 상태에서 대상 리소스와 기한을 확인하고 변경을 계획하세요.", "Check the affected resources and the deadline in Azure Service Health, and plan the change."]
            ),
            category: "Azure 변경 예고",
          };
        }
        return done(
          [`Azure 서비스 장애: ${outage[1]}`, `Azure service outage: ${outage[1]}`],
          [`Azure가 서비스 장애를 알렸습니다: ${outage[1]}.`, `Azure reported a service outage: ${outage[1]}.`],
          OPS_ALERT_NEXT_TEXT.service_health_outage
        );
      }
      const tool = { azure_policy: "Azure Policy", defender_for_cloud: "Defender for Cloud" }[String(alert?.source || "").toLowerCase()];
      const summary = kind === "cloud_security_posture_drift" && tool
        ? [`${tool} 점검에서 ${at[0]}의 설정이 권장 기준과 다른 것으로 확인되었습니다.`, `${tool} found a setting on ${at[1]} that differs from the recommendation.`]
        : null;
      return done(null, summary, OPS_ALERT_NEXT_TEXT[kind] || OPS_ALERT_NEXT_DEFAULT);
    }

    /** How the code uses a vulnerable package. */
    const OPS_PACKAGE_USE_TEXT = {
      reachable: ["코드에서 직접 사용", "Used directly by the code"],
      direct_unused: ["직접 설치했지만 코드에서 사용한 곳을 찾지 못함", "Installed directly, but no use was found in the code"],
      transitive_only: ["다른 패키지가 함께 설치함", "Installed through another package"],
    };

    /**
     * Summary and next steps of one scanner finding. `finding`: kind, repo, place, pkg, version,
     * fixed, cvss, exploited, weakness ([ko, en]), here (the code is shown in the same panel).
     * Texts are `[ko, en]`.
     */
    function opsReadCodeFinding(finding) {
      const f = finding || {};
      const repo = f.repo || "";
      const [atKo, atEn] = repo ? [`${repo} 저장소의 `, ` in the ${repo} repository`] : ["", ""];
      const rescan = ["고친 뒤 다시 스캔해서 항목이 사라졌는지 확인하세요.", "Scan again after the fix and check that the finding is gone."];
      if (f.kind === "dependency") {
        const name = f.pkg ? `${f.pkg}${f.version ? ` ${f.version}` : ""}` : "";
        const score = typeof f.cvss === "number" ? ` (CVSS ${f.cvss.toFixed(1)})` : "";
        const summary = name
          ? [`${atKo}${name} 패키지에 알려진 취약점이 있습니다${score}.`, `The ${name} package${atEn} has a known vulnerability${score}.`]
          : [`${atKo}의존성에 알려진 취약점이 있습니다${score}.`, `A dependency${atEn} has a known vulnerability${score}.`];
        const fix = f.fixed
          ? [`${f.pkg || "이 패키지"} 버전을 ${f.fixed} 이상으로 올리세요.`, `Upgrade ${f.pkg || "the package"} to ${f.fixed} or later.`]
          : ["고친 버전이 수집되지 않았습니다. 취약점 공지에서 고친 버전을 확인하세요.", "No fixed version was collected. Check the advisory for one."];
        return {
          summary: [
            [atKo && !name ? summary[0].replace("의 의존성", "에서 쓰는 의존성") : summary[0], summary[1]],
            f.exploited ? ["실제 공격에 쓰인 기록이 있는 취약점입니다.", "This vulnerability is known to be used in attacks."] : null,
          ].filter(Boolean),
          steps: [fix, rescan],
        };
      }
      if (f.kind === "secret") {
        return {
          summary: [[`${atKo}${f.place}에서 비밀 값으로 보이는 문자열을 찾았습니다. 실제 값은 가려서 보여 줍니다.`, `Text that looks like a secret was found at ${f.place}${atEn}. The value itself is masked.`]],
          steps: [
            ["실제로 쓰는 키라면 폐기하고 새 키를 발급하세요.", "If the key is in use, revoke it and issue a new one."],
            ["코드에서 값을 지우고 Key Vault 같은 비밀 저장소에서 읽도록 바꾸세요.", "Remove the value from the code and read it from a secret store such as Key Vault."],
            rescan,
          ],
        };
      }
      const weak = f.weakness || ["보안 약점", "a security weakness"];
      return f.kind === "config"
        ? {
            summary: [[`${atKo}${f.place}에 보안 권장값과 다른 설정이 있습니다.`, `A setting at ${f.place}${atEn} differs from the security recommendation.`]],
            steps: [f.here ? ["아래 코드에서 해당 설정과 권장값을 확인하고 고치세요.", "In the code below, compare the setting with the recommended value and fix it."] : ["코드 보안 화면에서 해당 설정과 권장값을 확인하고 고치세요.", "Open Code security, compare the setting with the recommended value and fix it."], rescan],
          }
        : {
            summary: [[`${atKo}${f.place} 코드에서 '${weak[0]}' 유형의 약점을 찾았습니다.`, `A weakness of the type "${weak[1]}" was found in the code at ${f.place}${atEn}.`]],
            steps: [f.here ? ["아래 코드를 보고, 실제로 악용될 수 있는지 확인한 뒤 고치세요.", "Read the code below, check whether it can be exploited, and fix it."] : ["코드 보안 화면에서 해당 코드를 보고, 실제로 악용될 수 있는지 확인한 뒤 고치세요.", "Open Code security, read the code, check whether it can be exploited, and fix it."], rescan],
          };
    }
    // </fdai-ops-detail-text>

    /** One text in the language of the page. In Korean the pair is kept for a later language change. */
    function opsTx(ko, en) {
      const i18n = window.fdaiV1I18n;
      return i18n && typeof i18n.t === "function" ? i18n.t(ko, en) : ko;
    }

    /** English of a Korean label that is already in the catalog, for use inside an English sentence. */
    function opsEnOf(ko) {
      const i18n = window.fdaiV1I18n;
      return i18n && typeof i18n.translate === "function" ? i18n.translate(String(ko || "")) : String(ko || "");
    }

    /** Titled block of an inspector, or null when it has nothing to show. */
    function opsSection(title, ...children) {
      const kids = children.flat().filter(Boolean);
      if (!kids.length) return null;
      return domEl("div", { className: "insp-card" }, domEl("div", { className: "insp-title", text: title }), ...kids);
    }

    function opsPara(text, cls = "") {
      return text ? domEl("p", { className: `ov-dr-text${cls ? ` ${cls}` : ""}`, text }) : null;
    }

    function opsSummarySection(...lines) {
      return opsSection(opsTx("요약", "Summary"), ...lines.filter(Boolean).map((line, i) => opsPara(line, i ? "is-soft" : "")));
    }

    /** "지금 할 일" with one line per step, and an optional row of links or buttons. */
    function opsNextSection(steps, ...actions) {
      const list = (steps || []).filter(Boolean);
      const row = actions.flat().filter(Boolean);
      if (!list.length && !row.length) return null;
      return opsSection(
        list.length ? opsTx("지금 할 일", "What to do now") : opsTx("관련 화면", "Related screens"),
        list.length ? domEl("ul", { className: "ov-dr-steps" }, ...list.map((text) => domEl("li", { text }))) : null,
        row.length ? domEl("div", { className: "toolbar-inline" }, ...row) : null
      );
    }

    /** Copy and checklist buttons: they support the reading, so they stay below it. */
    function opsToolRow(...buttons) {
      const row = buttons.flat().filter(Boolean);
      return row.length ? domEl("div", { className: "toolbar-inline ops-detail-tools" }, ...row) : null;
    }

    /** Title block of an inspector: icon, name, badges and one line under them. */
    function opsDetailHead(icon, title, badges, sub) {
      return domEl(
        "div",
        { className: "insp-card" },
        domEl(
          "div",
          { style: "display:flex;gap:8px;align-items:center;flex-wrap:wrap" },
          icon ? mkIcon(icon) : null,
          domEl("strong", { style: "font-size:14px;flex:1;min-width:0;overflow-wrap:anywhere", text: title }),
          ...[badges].flat().filter(Boolean)
        ),
        sub ? domEl("div", { className: "ops-muted", style: "font-size:12px", text: sub }) : null
      );
    }

    /** Next step for a baseline or a rule finding, by what is wrong. */
    const OPS_FIX_STEP_TEXT = {
      no_private_endpoint: ["프라이빗 엔드포인트를 만들고 공용 접근을 막으세요.", "Create a private endpoint and block public access."],
      https_only_disabled: ["스토리지 계정의 '보안 전송 필요' 설정을 켜세요.", "Turn on \"Secure transfer required\" on the storage account."],
      no_diagnostic_settings: ["진단 설정을 만들어 로그를 Log Analytics로 보내세요.", "Create a diagnostic setting that sends logs to Log Analytics."],
      no_managed_identity: ["가상 머신에 관리 ID를 할당하세요.", "Assign a managed identity to the virtual machine."],
      postgresql_ha_disabled: ["운영용이면 고가용성을 켜세요. 추가 비용이 듭니다.", "For production, turn on high availability. This costs extra."],
      ha_not_zone_redundant: ["운영용이면 영역 중복 고가용성을 켜세요. 추가 비용이 듭니다.", "For production, turn on zone-redundant high availability. This costs extra."],
      api_server_public: ["API 서버를 비공개로 바꾸거나 허용 IP 범위를 지정하세요.", "Make the API server private or set authorized IP ranges."],
      public_access_enabled: ["공용 접근을 끄고 필요한 네트워크만 허용하세요.", "Turn off public access and allow only the networks you need."],
      public_network_access_enabled: ["공용 네트워크 접근을 끄고 필요한 네트워크만 허용하세요.", "Turn off public network access and allow only the networks you need."],
      shared_key_access_enabled: ["공유 키 접근을 끄고 Microsoft Entra 인증을 쓰세요.", "Turn off shared key access and use Microsoft Entra authentication."],
      purge_protection_disabled: ["Key Vault의 영구 삭제 보호를 켜세요. 켠 뒤에는 끌 수 없습니다.", "Turn on purge protection for the Key Vault. It cannot be turned off later."],
      soft_delete_disabled: ["소프트 삭제를 켜서 실수로 지운 데이터를 복구할 수 있게 하세요.", "Turn on soft delete so that deleted data can be recovered."],
      blob_soft_delete_disabled: ["Blob 소프트 삭제를 켜서 실수로 지운 데이터를 복구할 수 있게 하세요.", "Turn on blob soft delete so that deleted data can be recovered."],
      blob_versioning_disabled: ["Blob 버전 관리를 켜세요.", "Turn on blob versioning."],
    };

    function opsFixStep(reasonCode) {
      const code = String(reasonCode || "").trim().toLowerCase();
      const tag = code.match(/^missing_required_tag:([\w-]+)$/);
      if (tag) return opsTx(`리소스에 ${tag[1]} 태그를 추가하세요.`, `Add the ${tag[1]} tag to the resource.`);
      const known = OPS_FIX_STEP_TEXT[code];
      return known ? opsTx(known[0], known[1]) : "";
    }

    /** What is wrong, in the page language, or "" when no reason was recorded. */
    function opsReasonText(reasonCode) {
      const code = String(reasonCode || "").trim();
      if (!code) return "";
      const tag = code.match(/^missing_required_tag:([\w-]+)$/i);
      if (tag) return opsTx(`필수 태그 ${tag[1]} 없음`, `Required tag ${tag[1]} is missing`);
      const ko = opsReasonKo(code) || hRes(code);
      return opsTx(ko, opsEnOf(ko));
    }

    /** Name of a rule in the page language. */
    function opsRuleText(ruleRef) {
      const ko = hRule(ruleRef);
      return opsTx(ko, opsEnOf(ko));
    }

    const OPS_CHECK_FIRST = ["의도한 설정인지 먼저 확인하세요.", "First check that the setting is intended."];

    /** Drawer of one alert rule: how many alerts it sent, for how many events, and what to adjust. */
    function openAlertRuleDetail(row) {
      const name = opsRuleText(row.rule);
      const sent = row.deliveries;
      const events = row.episodes;
      const measured = Number.isFinite(sent) && Number.isFinite(events);
      const guard = row.isProtected === true;
      openDetailDrawer(
        name,
        opsTx("알림 규칙 품질 점검", "Alert rule quality check"),
        [
          measured ? [opsTx("보낸 알림", "Alerts sent"), opsTx(`${sent}건`, String(sent))] : null,
          measured ? [opsTx("원인 사건", "Source events"), opsTx(`${events}건`, String(events))] : null,
          !guard && row.reasonCode ? [opsTx("알림이 많은 이유", "Why there are many alerts"), opsReasonText(row.reasonCode)] : null,
          !guard && row.rec ? [opsTx("검토할 조건", "Condition to review"), opsTx(row.rec, opsEnOf(row.rec))] : null,
          [opsTx("지금 할 일", "What to do now"), guard
            ? opsTx("보호 규칙이므로 알림을 줄이지 말고 그대로 유지하세요.", "This rule is protected. Keep it as it is and do not reduce its alerts.")
            : opsTx("'알림 개선 초안 만들기'에서 임계치나 평가 시간을 조정한 초안을 검토하세요.", "Review a draft with a different threshold or evaluation window under the alert improvement draft.")],
        ].filter(Boolean),
        measured
          ? opsTx(`사건 ${events}건에 알림 ${sent}건이 전달되었습니다.`, `${sent} alerts were delivered for ${events} events.`)
          : opsTx("이 규칙의 알림 전달 건수는 측정되지 않았습니다.", "The number of alerts from this rule was not measured."),
        {
          itemId: row.rule,
          badgeText: guard ? opsTx("보호 규칙", "Protected rule") : opsTx("조정 검토", "Review"),
          badgeTone: guard ? "live" : "sre",
          techFacts: [["규칙 ID", row.rule], row.rawResourceRef ? ["평가 범위 ID", row.rawResourceRef] : null].filter(Boolean),
          footerLinks: [
            { label: "운영 규칙 상세 보기 →", href: buildPanelItemUrl("rules", row.rule) },
            { label: "관련 운영 이력 검색 →", href: buildAuditSearchUrl(row.rule) },
          ],
          focusContext: { source_domain: "operations", source_panel: "alert-quality", entity_id: row.rule, display_title: name },
        }
      );
    }

    /** Drawer of one analyzer signal: which resource does not meet which rule. */
    function openAnalyzerSignalDetail(row) {
      const name = opsRuleText(row.rule);
      const target = opsAlertTarget(row.rawResourceRef);
      const at = target ? opsTx(target[0], target[1]) : opsTx("대상 기록 없음", "No target recorded");
      const code = (String(row.rawObservation || "").match(/\(([a-z_]+(?::[\w-]+)?)\)\s*$/i) || [])[1] || "";
      const found = code ? opsReasonText(code) : (window.fdaiV1I18n?.isEn?.() ? row.rawObservation : humanizeIncidentText(row.rawObservation)).replace(/[.]$/, "");
      const sev = String(row.severity || "").toLowerCase();
      openDetailDrawer(
        name,
        [opsTx("분석기 신호", "Analyzer signal"), row.updatedAt ? formatEventClockWithDate(row.updatedAt) : ""].filter(Boolean).join(" · "),
        [
          [opsTx("대상 리소스", "Target resource"), at],
          [opsTx("지금 할 일", "What to do now"), opsFixStep(code) || opsTx(...(code ? OPS_CHECK_FIRST : OPS_ALERT_NEXT_DEFAULT))],
        ],
        found ? opsTx(`${at}에서 확인된 문제: ${found}.`, `Problem found on ${at}: ${found}.`) : opsTx("관측 내용이 기록되지 않았습니다.", "No observation was recorded."),
        {
          itemId: row.rule,
          badgeText: hSev(sev || "high"),
          badgeTone: { critical: "sec", high: "sre" }[sev] || "neutral",
          techFacts: [
            ["규칙 ID", String(row.rule).replace(/^analyzer:/, "")],
            row.rawResourceRef ? ["대상 리소스 ID", maskSubscriptionIds(row.rawResourceRef)] : null,
            row.rawObservation ? ["기록된 관측 내용", row.rawObservation] : null,
          ].filter(Boolean),
          footerLinks: [
            { label: "운영 규칙 상세 보기 →", href: buildPanelItemUrl("rules", String(row.rule).replace(/^analyzer:/, "")) },
            buildSafeAuditLink("", leafResourceName(row.rawResourceRef)),
          ],
        }
      );
    }

    /** Text pair -> page language; anything else is returned as it is. */
    function opsPair(pair) {
      return Array.isArray(pair) ? opsTx(pair[0], pair[1]) : (pair || "");
    }

    /** Date and time when the exact moment is known, else the recorded clock text. */
    function opsWhen(ms, clock) {
      return ms ? formatEventClockWithDate(ms) : opsFormatTime(clock);
    }

    /** Body of the baseline inspector: one resource against one rule, or one rule over all resources. */
    function opsBaselineBody(cur, tools) {
      const outcome = cur.outcome || (cur.tone === "live" ? "compliant" : "violated");
      const rule = cur.rawRuleRef ? opsRuleText(cur.rawRuleRef) : (cur.ruleLabel || cur.humanTitle || cur.id);
      const ruleQuoted = `'${rule}'${/기준$/.test(rule) ? "" : " 기준"}`;
      const place = cur.resourceLeaf || cur.humanTitle || cur.id;
      const tagged = /^missing_required_tag:/i.test(cur.rawReasonCode || "");
      const reason = cur.rawReasonCode && outcome !== "compliant" ? opsReasonText(cur.rawReasonCode) : "";
      const icon = domEl("span", { className: "ops-inline-flex" }, mkIcon(cur.icon, "ops-ico-sm", "/azure-icons/key-vault.svg"));
      const badge = mkBadge(cur.tone, cur.label, false);
      const auditLink = domEl("a", {
        className: "cs-btn",
        href: buildPanelItemUrl("incidents", cur.resourceLeaf || cur.id),
        attrs: { "data-action-surface": "navigate" },
        text: opsTx("관련 장애 찾기", "Find related incidents"),
      });
      const heading = (title, sub) => {
        const head = opsDetailHead(null, title, badge, sub);
        head.firstElementChild?.prepend(icon);
        return head;
      };
      if (cur.isRuleGroup) {
        const members = Array.isArray(cur.members) ? cur.members : [];
        const of = (m) => m.outcome || (m.tone === "live" ? "compliant" : "violated");
        const bad = members.filter((m) => of(m) === "violated");
        const ok = members.filter((m) => of(m) === "compliant").length;
        const rest = members.length - bad.length - ok;
        const step = opsFixStep(bad[0]?.rawReasonCode);
        // Resources of the same name in several subscriptions show as one line.
        const names = new Map();
        bad.forEach((m) => names.set(m.resourceLeaf || m.id, (names.get(m.resourceLeaf || m.id) || 0) + 1));
        const shown = [...names].slice(0, 20);
        return [
          heading(rule),
          opsSummarySection(
            bad.length
              ? opsTx(`판정한 리소스 ${bad.length + ok}개 중 ${bad.length}개가 이 기준을 지키지 않습니다.`, `${bad.length} of ${bad.length + ok} judged resources do not meet this rule.`)
              : ok
              ? opsTx(`판정한 리소스 ${ok}개에서 위반이 없습니다.`, `None of the ${ok} judged resources violates this rule.`)
              : opsTx("이 기준으로 판정한 리소스가 아직 없습니다.", "No resource has been judged by this rule yet."),
            rest ? opsTx(`${rest}개는 평가에 필요한 정보가 없어 판정을 보류했습니다.`, `${rest} could not be judged because information was missing.`) : ""
          ),
          mkKvGrid([
            [opsTx("위반", "Violations"), opsTx(`${bad.length}개`, String(bad.length))],
            [opsTx("준수", "Compliant"), opsTx(`${ok}개`, String(ok))],
            [opsTx("판정 보류", "Not judged"), opsTx(`${rest}개`, String(rest))],
            ["확인 시각", opsWhen(cur.timeMs, cur.time)],
          ]),
          shown.length
            ? opsSection(
                opsTx("위반한 리소스", "Resources that violate it"),
                domEl("ul", { className: "ov-dr-steps" }, ...shown.map(([name, n]) => domEl("li", { text: n > 1 ? opsTx(`${name} (${n}개)`, `${name} (${n} resources)`) : name }))),
                names.size > shown.length ? opsPara(opsTx(`외 이름 ${names.size - shown.length}개`, `${names.size - shown.length} more names`), "is-soft") : null
              )
            : null,
          bad.length ? opsNextSection([step || opsPair(OPS_CHECK_FIRST), opsTx("리소스별 내용은 '설정 변경 감지' 탭에서 확인하세요.", `See the "${opsEnOf("설정 변경 감지")}" tab for each resource.`)]) : null,
          opsToolRow(...tools),
          mkTechDetails(cur.rawRuleRef ? [["규칙 ID", cur.rawRuleRef]] : []),
        ];
      }
      const summary = outcome === "violated"
        ? opsTx(`${place} 리소스가 ${ruleQuoted}을 지키지 않습니다.`, `The resource ${place} does not meet the rule "${rule}".`)
        : outcome === "compliant"
        ? opsTx(`${place} 리소스가 ${ruleQuoted}을 지키고 있습니다.`, `The resource ${place} meets the rule "${rule}".`)
        : opsTx(`${place} 리소스를 ${ruleQuoted}으로 평가하지 못했습니다.`, `The resource ${place} could not be judged against the rule "${rule}".`);
      const severity = { critical: ["치명", "Critical"], high: ["높음", "High"], medium: ["보통", "Medium"], low: ["낮음", "Low"] }[String(cur.filterFacts?.severity || "").toLowerCase()];
      const type = cur.rawResourceRef ? hRes(cur.rawResourceRef) : "";
      const steps = outcome === "violated"
        ? [tagged ? "" : opsPair(OPS_CHECK_FIRST), opsFixStep(cur.rawReasonCode), opsTx("고친 뒤 다음 평가에서 판정이 바뀌는지 확인하세요.", "After the fix, check that the next evaluation changes the result.")]
        : outcome === "compliant"
        ? []
        : [opsTx("이 리소스의 설정이 수집되고 있는지 확인하세요. 판정이 없다는 것은 문제가 없다는 뜻이 아닙니다.", "Check that the settings of this resource are collected. No result does not mean that nothing is wrong.")];
      return [
        heading(rule),
        opsSummarySection(summary, outcome === "violated" && cur.valuesCollected === false
          ? opsTx("설정 값 자체는 수집하지 않으므로 판정과 이유만 보여 줍니다.", "The setting values are not collected, so only the result and the reason are shown.")
          : ""),
        mkKvGrid([
          reason ? [opsTx("위반 내용", "What is wrong"), reason] : null,
          [opsTx("영향 대상", "Affected"), type && !place.includes(type) ? `${place} · ${opsTx(type, opsEnOf(type))}` : place, cur.rawResourceRef],
          severity ? [opsTx("심각도", "Severity"), opsPair(severity)] : null,
          cur.ver && cur.ver !== "미수집" ? ["기준 버전", cur.ver] : null,
          ["확인 시각", opsWhen(cur.timeMs, cur.time)],
        ].filter(Boolean)),
        opsNextSection(steps, outcome === "violated" ? auditLink : null),
        cur.valuesCollected === false ? null : domEl("div", { className: "insp-card" }, createOpsCodeBlock(cur.before, "yaml", opsTx("기준 설정", "Expected setting"), { prose: true })),
        cur.valuesCollected === false ? null : domEl("div", { className: "insp-card" }, createOpsCodeBlock(cur.after, "yaml", opsTx("현재 상태", "Current state"), { prose: true })),
        opsToolRow(...tools),
        mkTechDetails([
          cur.rawRuleRef ? ["규칙 ID", cur.rawRuleRef] : null,
          cur.rawResourceRef ? ["대상 리소스 ID", cur.rawResourceRef] : null,
        ].filter(Boolean)),
      ];
    }

    /**
     * What a posture finding on a cloud resource means: `[pattern, texts]`. `why` is the effect of
     * the setting, `steps` come after the fix step of the reason code.
     */
    const OPS_CLOUD_FINDING_TEXT = [
      [/private-endpoint/, {
        tierLabel: ["노출 · 공용망", "Exposure · Public network"], tone: "sre", exposed: true,
        why: ["프라이빗 엔드포인트가 없어 이 스토리지는 공용 네트워크 주소로 접근합니다. 접근 키나 SAS 토큰이 유출되면 외부에서 데이터를 읽을 수 있습니다.", "Without a private endpoint, this storage account is reached at its public network address. If an access key or a SAS token leaks, the data can be read from outside."],
      }],
      [/private-cluster/, {
        tierLabel: ["노출 · 공용망", "Exposure · Public network"], tone: "sre", exposed: true,
        why: ["Kubernetes API 서버가 공용 네트워크에 열려 있습니다. 인증 정보가 유출되면 외부에서 클러스터를 조작할 수 있습니다.", "The Kubernetes API server is open to the public network. If credentials leak, the cluster can be controlled from outside."],
      }],
      [/purge-protection/, {
        tierLabel: ["노출 · 비밀 보호", "Exposure · Secret protection"], tone: "sre",
        why: ["영구 삭제 보호가 꺼져 있어, 삭제한 키와 비밀을 보존 기간이 끝나기 전에 완전히 지울 수 있습니다.", "Purge protection is off, so deleted keys and secrets can be removed for good before the retention period ends."],
      }],
      [/diagnostic-settings/, {
        tierLabel: ["점검 · 감사 공백", "Check · Missing logs"], tone: "human", next: "detection-readiness",
        why: ["접근 기록이 Log Analytics로 수집되지 않습니다. 문제가 생겨도 언제 누가 접근했는지 추적하기 어렵습니다.", "Access records are not sent to Log Analytics. If something goes wrong, it is hard to trace who accessed it and when."],
      }],
      [/managed-identity/, {
        tierLabel: ["노출 · 자격증명", "Exposure · Credentials"], tone: "sre",
        why: ["관리 ID가 없으면 암호나 키를 코드나 환경 변수에 저장하게 되기 쉽습니다. 실제로 저장된 키가 있는지는 확인하지 않았습니다.", "Without a managed identity, passwords or keys tend to end up in code or environment variables. Whether such keys exist was not checked."],
      }],
      [/high-availability/, {
        tierLabel: ["점검 · 가용성", "Check · Availability"], tone: "neutral",
        why: ["가용 영역에 장애가 나면 데이터베이스가 다른 영역으로 자동 전환되지 않아 서비스가 멈출 수 있습니다.", "If an availability zone fails, the database does not fail over to another zone, so the service can stop."],
      }],
      [/https-only/, {
        tierLabel: ["점검 · 전송 암호화", "Check · Encryption in transit"], tone: "sre",
        why: ["암호화하지 않은 HTTP 연결도 받아들입니다.", "Unencrypted HTTP connections are accepted."],
      }],
      [/environment-tag/, {
        tierLabel: ["점검 · 자산 분류", "Check · Asset classification"], tone: "neutral",
        why: ["운영용인지 개발용인지 구분할 수 없어, 운영 환경에만 적용하는 정책에서 빠질 수 있습니다.", "It is not known whether this is a production or a development resource, so policies that apply only to production can miss it."],
      }],
      [/cost-center-tag/, {
        tierLabel: ["점검 · 자산 분류", "Check · Asset classification"], tone: "neutral",
        why: ["이 리소스의 비용을 어느 부서에 배정할지 알 수 없습니다.", "It is not known which department pays for this resource."],
      }],
      [/-tag\b/, {
        tierLabel: ["점검 · 자산 분류", "Check · Asset classification"], tone: "neutral",
        why: ["필수 태그가 없어 담당자와 용도를 확인하기 어렵습니다.", "A required tag is missing, so the owner and the purpose are hard to find."],
      }],
    ];

    /** Row texts of one posture finding, in the page language. */
    function opsReadCloudFinding(f) {
      const signal = String(f?.signal || "").trim();
      const sig = signal.toLowerCase();
      const ref = String(f?.resource_ref || "");
      const wholeSub = /^(?:scope-[0-9a-f]+|\/?subscriptions\/[^/]+)\/?$/i.test(ref);
      const place = wholeSub ? opsTx("Azure 구독 전체", "whole Azure subscription") : (ref.split("/").pop() || opsTx("대상 미확인", "unknown target"));
      const known = OPS_CLOUD_FINDING_TEXT.find(([rx]) => rx.test(sig))?.[1];
      const base = (o) => ({
        place, tierLabel: ["점검 · 사전 신호", "Check · Early signal"], tone: "sre", exposure: "internal", expLabel: opsTx("노출 여부 미확인", "Exposure not checked"),
        nextAction: "configuration-baselines", nextLabel: opsTx("설정 기준 이탈 보기", "Open configuration baselines"), limitation: "", ...o,
      });
      if (known) {
        const code = String(f.observation || "").match(/\(([\w:.-]+)\)\s*$/)?.[1] || "";
        const name = opsReasonText(code) || opsRuleText(signal);
        const tagged = /^missing_required_tag:/i.test(code);
        return base({
          tier: /private-|purge-|managed-identity/.test(sig) ? "latent" : "predictive",
          tierLabel: known.tierLabel,
          tone: known.tone,
          ...(known.exposed ? { exposure: "exposed", expLabel: "외부 노출" } : {}),
          humanTitle: `${name} (${place})`,
          listHint: opsPair(known.why),
          evidence: opsPair(known.why),
          recommendedSteps: [
            tagged ? "" : opsPair(OPS_CHECK_FIRST),
            opsFixStep(code),
            opsTx("고친 뒤 다음 평가에서 항목이 사라지는지 확인하세요.", "After the fix, check that the next evaluation no longer lists this item."),
          ].filter(Boolean),
          ...(known.next === "detection-readiness"
            ? { nextAction: "detection-readiness", nextLabel: opsTx("탐지 수집 상태 보기", "Open detection readiness") }
            : {}),
        });
      }
      const policy = sig.match(/^azure-policy\.(.+)$/);
      const defender = sig.match(/^defender\.assessment\.(.+)$/);
      if (policy || defender) {
        const source = policy ? "Azure Policy" : "Defender for Cloud";
        let name;
        if (policy) {
          const ko = AZURE_POLICY_DEF_KO[policy[1]];
          name = ko
            ? opsTx(opsUnmetPolicyKo(ko), `${opsEnOf(ko)} not met`)
            : opsTx("Azure Policy 정책 미준수", "Azure Policy not met");
        } else {
          const slug = defender[1];
          const sentence = (slug.charAt(0).toUpperCase() + slug.slice(1).replace(/-/g, " "))
            .replace(/\bmicrosoft\b/gi, "Microsoft").replace(/\bdefender\b/gi, "Defender").replace(/\bazure\b/gi, "Azure").replace(/\bsql\b/gi, "SQL")
            .replace(/\bcspm\b/gi, "CSPM").replace(/\blinux\b/gi, "Linux").replace(/\bpostgresql\b/gi, "PostgreSQL").replace(/\bkey vault\b/gi, "Key Vault");
          const full = slug.length < 55 ? sentence : `${sentence}...`;
          name = opsTx(opsPostureTitleKo(sentence) || opsPostureTitleKo(`${sentence} be enabled`) || full, full);
        }
        const named = policy ? Boolean(AZURE_POLICY_DEF_KO[policy[1]]) : true;
        return base({
          tier: "latent",
          tierLabel: ["노출 · 보안 권장 미준수", "Exposure · Security recommendation"],
          humanTitle: `${name} (${place})`,
          listHint: opsTx(`${source}가 권장 설정과 다르다고 판정했습니다.`, `${source} reports a setting that differs from the recommendation.`),
          evidence: opsTx(`${source}가 이 대상의 설정이 권장 기준과 다르다고 판정했습니다.`, `${source} reports that a setting of this target differs from the recommendation.`),
          limitation: named ? "" : opsTx("정책 이름은 수집되지 않았습니다. 정책 ID는 추적 참조 ID에서 확인할 수 있습니다.", "The policy name was not collected. The policy ID is under Reference IDs."),
          recommendedSteps: [
            policy
              ? opsTx("Azure Portal의 Policy 규정 준수 화면에서 이 정책과 비준수 이유를 확인하세요.", "In the Azure portal, open Policy compliance and read why this policy is not met.")
              : opsTx("Azure Portal의 Defender for Cloud 권장 사항에서 해결 방법을 확인하세요.", "In the Azure portal, open the Defender for Cloud recommendation and read the remediation."),
            opsTx("의도한 설정이면 예외로 등록하고, 아니면 권장대로 바꾸세요.", "If the setting is intended, add an exemption. If not, change it as recommended."),
          ],
          nextAction: "alert-quality",
          nextLabel: opsTx("경보 신뢰도 보기", "Open alert quality"),
        });
      }
      const runtime = /restart|anomaly|spike/.test(sig);
      const nameKo = hRes(signal || "이상 감지 신호");
      const name = opsTx(nameKo, opsEnOf(nameKo));
      return base({
        tier: "predictive",
        tierLabel: runtime ? ["점검 · 런타임 이상", "Check · Runtime"] : ["점검 · 사전 신호", "Check · Early signal"],
        tone: "human",
        humanTitle: `${name} (${place})`,
        listHint: opsTx("평소와 다른 동작이 관측되었습니다. 확인된 취약점은 아닙니다.", "Unusual behaviour was observed. It is not a confirmed vulnerability."),
        evidence: opsTx(`${place}에서 '${name}' 신호가 관측되었습니다.`, `The signal "${name}" was observed on the ${place}.`),
        limitation: opsTx("확인된 취약점은 아니며, 장애나 리소스 한계 때문일 수도 있습니다.", "It is not a confirmed vulnerability. A failure or a resource limit can also cause it."),
        recommendedSteps: runtime
          ? [
              opsTx("재시작한 워크로드의 로그와 최근 변경 내역을 확인하세요.", "Check the logs and recent changes of the workload that restarted."),
              opsTx("메모리 부족, 설정 오류, 요청 급증 중 무엇이 원인인지 구분하세요.", "Find out whether low memory, a configuration error or a request spike is the cause."),
            ]
          : [opsTx("대상의 현재 설정과 최근 변경 내역을 확인하세요.", "Check the current settings and recent changes of the target.")],
        nextAction: "incidents",
        nextLabel: opsTx("관련 장애 보기", "Open related incidents"),
      });
    }

    /** Names of the resources linked to a finding, read from "a --[link]--> b" records. */
    function opsLinkedResources(topologyHops, place) {
      const names = (Array.isArray(topologyHops) ? topologyHops : [])
        .flatMap((h) => String(h).split(/\s*--\[[^\]]*\]-->\s*/))
        .map((n) => n.trim())
        .filter((n) => n && n !== place && !/^scope-[0-9a-f]+$/i.test(n) && !/^[0-9a-f]{8}-[0-9a-f-]{27}$/i.test(n));
      return [...new Set(names)];
    }

    /** Link button of an inspector or of its next-step row. */
    function opsNavLink(label, href, accent = false) {
      return domEl("a", { className: `cs-btn${accent ? " cs-btn-accent" : ""}`, href, attrs: { "data-action-surface": "navigate" }, text: label });
    }
    function opsAskAiButton(prompt, panel, id) {
      return domEl("button", {
        type: "button",
        className: "cs-btn cs-btn-sm cs-btn-accent",
        attrs: { "data-action-surface": "chat" },
        text: opsTx("AI에게 물어보기", "Ask AI"),
        on: { click: () => openChatWithPrompt(prompt, { source_domain: "operations", source_panel: panel, entity_id: id }) },
      });
    }
    /** "20초 전" style age of a reading. */
    function opsAgeText(seconds) {
      const n = Number(seconds);
      if (!Number.isFinite(n) || n < 0) return "";
      if (n < 60) return opsTx(`${Math.round(n)}초 전`, `${Math.round(n)} s ago`);
      if (n < 3600) return opsTx(`${Math.round(n / 60)}분 전`, `${Math.round(n / 60)} min ago`);
      if (n < 86400) return opsTx(`${Math.round(n / 3600)}시간 전`, `${Math.round(n / 3600)} h ago`);
      return opsTx(`${Math.round(n / 86400)}일 전`, `${Math.round(n / 86400)} d ago`);
    }

    /** Body of the detection-readiness inspector: one collector, or one group of recorded events. */
    function opsDetectionBody(cur) {
      const r = cur.raw || {};
      const id = cur.rawId || cur.type;
      const name = opsTx(cur.name || cur.type, opsEnOf(cur.name || cur.type));
      const collector = opsTx(`${name.replace(/\s*수집기$/, "")} 수집기`, `${name.replace(/\s+collector$/i, "")} collector`);
      const reasons = (r.reason_codes || []).map((code) => opsTx(opsReasonKo(code) || hRes(code), OPS_REASON_TEXT[code]?.[1] || opsEnOf(hRes(code))));
      let summary;
      let rows;
      let steps = [];
      if (cur.kind === "group") {
        const total = Number(r.total) || 0;
        const done = Number(r.complete) || 0;
        const missing = total - done;
        summary = [
          total === 0
            ? opsTx(`${name}에서 수집한 기록이 아직 없습니다.`, `No record was collected from ${name} yet.`)
            : missing === 0
            ? opsTx(`${name}에서 수집한 기록 ${total.toLocaleString()}건에 필요한 정보가 모두 있습니다.`, `All ${total.toLocaleString()} records from ${name} hold the information that detection needs.`)
            : opsTx(`${name}에서 수집한 기록 ${total.toLocaleString()}건 중 ${missing.toLocaleString()}건에 빠진 정보가 있습니다.`, `${missing.toLocaleString()} of ${total.toLocaleString()} records from ${name} lack information.`),
          missing > 0 ? opsTx("정보가 빠진 기록에서는 이상을 놓칠 수 있습니다.", "A problem in those records can be missed.") : "",
        ];
        rows = [
          [opsTx("기록 종류", "Record type"), cur.stateType],
          [opsTx("정보가 모두 있는 기록", "Complete records"), total ? opsTx(`${done.toLocaleString()} / ${total.toLocaleString()}건 (${cur.pct}%)`, `${done.toLocaleString()} of ${total.toLocaleString()} (${cur.pct}%)`) : "-"],
          [opsTx("최근 기록", "Latest record"), opsWhen(Date.parse(r.last_recorded_at || "") || 0, r.last_recorded_at)],
          r.limitation ? [opsTx("확인된 제한", "Known limitation"), cur.limitationLabel] : null,
        ];
        if (missing > 0 || total === 0) steps = [opsTx("이 원천의 수집 권한과 진단 설정을 확인하세요.", "Check the collection permission and the diagnostic settings of this source.")];
      } else {
        const freshness = String(r.freshness_state || r.freshness || "").toLowerCase();
        const coverage = String(r.coverage || "").toLowerCase();
        const late = freshness === "stale" || freshness === "expired";
        const partial = coverage.startsWith("partial");
        const healthy = cur.stateTone === "live" && !late;
        summary = [
          !healthy
            ? opsTx(`${collector}에 문제가 있습니다 (${cur.stateLabel}).`, `The ${collector} has a problem (${opsEnOf(cur.stateLabel)}).`)
            : partial
            ? opsTx(`${collector}는 정상으로 동작하지만, 대상의 일부만 관측합니다.`, `The ${collector} works, but it observes only part of its targets.`)
            : opsTx(`${collector}가 정상으로 동작하며 최신 상태입니다.`, `The ${collector} works and is up to date.`),
          !healthy || partial ? opsTx("관측하지 못한 부분에서 생긴 문제는 탐지되지 않습니다.", "A problem in the part that is not observed is not detected.") : "",
        ];
        rows = [
          [opsTx("관측 범위", "Coverage"), { ready: opsTx("전체 관측", "Full"), complete: opsTx("전체 관측", "Full") }[coverage] || opsTx(cur.coverageLabel, opsEnOf(cur.coverageLabel))],
          [opsTx("최근 갱신", "Last update"), r.updated_at ? opsWhen(Date.parse(r.updated_at) || 0, r.updated_at) : opsTx("기록 없음", "No record")],
          r.updated_at && Number.isFinite(r.age_seconds) ? [opsTx("화면을 열었을 때", "When this page loaded"), opsAgeText(r.age_seconds)] : null,
          typeof r.duration_ms === "number" && r.duration_ms > 0 ? [opsTx("수집에 걸린 시간", "Collection time"), opsFormatDurationMs(r.duration_ms)] : null,
          [opsTx("담당", "Owner"), r.owner_agent ? hActor(r.owner_agent) : opsTx("기록 없음", "No record")],
          reasons.length ? [opsTx("이유", "Reason"), reasons.join(", ")] : null,
        ];
        if (!healthy) steps = [opsTx("수집 권한과 대상 연결 상태를 확인하세요.", "Check the collection permission and the connection to the target."), opsTx("고친 뒤 최근 갱신 시각이 바뀌는지 확인하세요.", "After the fix, check that the last update time changes.")];
        else if (partial) steps = [opsTx("수집 범위 설정에서 빠진 대상이 있는지 확인하세요.", "Check the collection scope for targets that are left out.")];
      }
      return [
        opsDetailHead(cur.icon, name, [mkBadge(cur.stateTone || "neutral", cur.badgeLabel || cur.stateLabel, true), mkCopyLinkBtn("detection-readiness", id)], cur.kind === "group" ? opsTx("수집 기록", "Collected records") : opsTx("데이터 수집기", "Data collector")),
        opsSummarySection(...summary),
        mkKvGrid(rows.filter(Boolean)),
        opsNextSection(steps, steps.length ? opsNavLink(opsTx("수집 범위와 권한 보기", "Open collection scope"), "/settings/scope", true) : null),
        opsToolRow(
          opsAskAiButton(
            steps.length
              ? opsTx(`데이터 수집기 '${name}'의 상태(${cur.stateLabel}, ${cur.coverageLabel || cur.count})를 설명하고 보완할 방법을 알려 줘.`, `Explain the state of the data source "${name}" (${opsEnOf(cur.stateLabel)}) and how to improve it.`)
              : opsTx(`데이터 수집기 '${name}'가 어떤 탐지에 쓰이는지 설명해 줘.`, `Explain which detections use the data source "${name}".`),
            "detection-readiness",
            id
          )
        ),
        mkTechDetails([[opsTx("원천 ID", "Source ID"), cur.rawId], r.reason_codes?.length ? [opsTx("이유 코드", "Reason codes"), r.reason_codes.join(", ")] : null].filter((x) => x && x[1])),
      ];
    }

    /** Body of the process inspector. */
    function opsProcessBody(p, id, selStep, stepText) {
      const r = p.raw || {};
      const name = opsTx(p.workflowName || p.title, opsEnOf(p.workflowName || p.title));
      const st = String(r.status || "").toLowerCase();
      const waiting = st === "waiting";
      const done = st === "succeeded" || st === "completed";
      const failed = st === "failed" || st === "timed_out" || st === "aborted";
      const step = opsTx(p.queries, opsEnOf(p.queries));
      const target = String(r.target_resource_id || "").split("/").pop() || "";
      const type = r.target_resource_id ? hRes(r.target_resource_id) : "";
      const waitDays = waiting && r.updated_at ? Math.floor((Date.now() - Date.parse(r.updated_at)) / 86400000) : 0;
      const quorum = (p.events || []).some((e) => e.payload?.reason === "waiting_for_quorum");
      return [
        opsDetailHead("/azure-icons/logic-apps.svg", target ? `${name} (${target})` : name, [mkBadge(p.tone, done ? "완료" : p.status, true), mkCopyLinkBtn("processes", id)]),
        opsSummarySection(
          waiting
            ? opsTx(`${name} 작업이 '${step}' 단계에서 승인을 기다리고 있습니다.`, `The ${name} process waits for an approval at the step "${step}".`)
            : done
            ? opsTx(`${name} 작업이 '${step}' 단계까지 모두 끝났습니다.`, `The ${name} process is complete. Its last step was "${step}".`)
            : failed
            ? opsTx(`${name} 작업이 '${step}' 단계에서 끝나지 못했습니다.`, `The ${name} process stopped at the step "${step}".`)
            : opsTx(`${name} 작업이 '${step}' 단계를 진행하고 있습니다.`, `The ${name} process is at the step "${step}".`),
          quorum && waiting ? opsTx("필요한 승인 인원이 아직 채워지지 않았습니다.", "The required number of approvals has not been reached.") : "",
          waitDays > 0 ? opsTx(`${waitDays}일 동안 진행되지 않았습니다.`, `It has not moved for ${waitDays} days.`) : ""
        ),
        mkKvGrid([
          target ? [opsTx("대상", "Target"), type && type !== target ? `${target} · ${opsTx(type, opsEnOf(type))}` : target] : null,
          selStep ? [opsTx("선택한 단계", "Selected step"), stepText] : null,
          [opsTx("시작 시각", "Started at"), opsWhen(Date.parse(r.started_at || "") || 0, r.started_at)],
          [opsTx("마지막 변경", "Last change"), opsWhen(Date.parse(r.updated_at || "") || 0, r.updated_at)],
          p.shadow ? [opsTx("실행 방식", "Mode"), opsTx("모의 실행 (실제로 바꾸지 않음)", "Simulated (nothing is changed)")] : null,
        ].filter(Boolean)),
        (p.events || []).length
          ? opsSection(
              opsTx("진행 기록", "History"),
              domEl("ul", { className: "ov-dr-steps" }, ...p.events.map((e) => domEl("li", {
                text: [opsWhen(Date.parse(e.recorded_at || "") || 0, e.recorded_at), e.stepLabel ? opsTx(e.stepLabel, opsEnOf(e.stepLabel)) : "", opsTx(e.kindLabel, opsEnOf(e.kindLabel))].filter(Boolean).join(" · "),
              })))
            )
          : null,
        opsNextSection(
          waiting
            ? [opsTx("승인 담당자에게 결정을 요청하세요. 더 필요하지 않은 작업이면 거절로 끝낼 수 있습니다.", "Ask the approver for a decision. If the process is no longer needed, it can end with a rejection.")]
            : failed
            ? [opsTx("실행 추적에서 멈춘 단계의 오류를 확인하세요.", "Read the error of the stopped step in the trace.")]
            : [],
          opsNavLink(opsTx("실행 추적 보기", "Open trace"), buildPanelItemUrl("trace", p.correlationId || id), failed),
          waiting ? opsNavLink(opsTx("승인 대기 보기", "Open approvals"), "/operations/hil-queue", true) : null
        ),
        opsToolRow(
          opsAskAiButton(
            opsTx(`프로세스 '${name}' (${p.status}, 단계: ${step})의 진행 상황과 다음에 할 일을 설명해 줘.`, `Explain the progress of the process "${name}" (step: ${step}) and what to do next.`),
            "processes",
            id
          ),
          p.tools
        ),
        mkTechDetails([["프로세스 ID", id], p.correlationId ? ["상관 ID", p.correlationId] : null, p.rawWorkflow ? [opsTx("워크플로", "Workflow"), p.rawWorkflow] : null, r.target_resource_id ? ["대상 리소스 ID", r.target_resource_id] : null].filter(Boolean)),
      ];
    }

    /** Plain reading of a scheduled run other than the CVE feed sync. */
    function opsReadScheduledRun(task, slot) {
      const r = slot.raw || {};
      const status = String(r.status || "").toLowerCase();
      const start = Date.parse(r.started_at || r.scheduled_for || "") || 0;
      const end = Date.parse(r.completed_at || r.finished_at || "") || 0;
      const rows = [
        [opsTx("시작 시각", "Started at"), start ? formatEventClockWithDate(start) : opsFormatTime(slot.rawTime || slot.t)],
        end && start && end > start ? [opsTx("걸린 시간", "Time taken"), opsFormatDurationMs(end - start)] : null,
      ];
      const error = r.failure_code || r.failure_reason || r.error_kind || "";
      const old = start ? Math.floor((Date.now() - start) / 86400000) : 0;
      let summary;
      let steps = [];
      if (task === "inventory-snapshot") {
        const running = status === "collecting" || status === "running" || status === "pending";
        if (!running) rows.push([opsTx("찾은 리소스", "Resources found"), opsTx(`${Number(r.resource_count || 0).toLocaleString()}개`, Number(r.resource_count || 0).toLocaleString())]);
        if (!running && r.link_count) rows.push([opsTx("찾은 연결 관계", "Links found"), opsTx(`${Number(r.link_count).toLocaleString()}개`, Number(r.link_count).toLocaleString())]);
        summary = status === "failed"
          ? [opsTx("리소스 목록을 수집하지 못했습니다.", "The resource list could not be collected.")]
          : running
          ? [opsTx("리소스 목록을 수집하고 있습니다. 아직 끝나지 않았습니다.", "The resource list is being collected. It has not finished yet.")]
          : status === "superseded"
          ? [opsTx("리소스 목록 수집을 마쳤습니다. 지금은 더 새로운 목록을 사용합니다.", "The resource list was collected. A newer list is in use now.")]
          : status === "active"
          ? [opsTx("리소스 목록 수집을 마쳤으며, 지금 이 목록을 사용하고 있습니다.", "The resource list was collected and is the one in use now.")]
          : [opsTx("이 수집의 결과가 기록되지 않았습니다.", "The result of this collection was not recorded.")];
        if (status === "failed") steps = [opsTx("수집 권한과 대상 구독 연결을 확인하세요.", "Check the collection permission and the connection to the subscription.")];
        else if (status === "active" && old >= 2) {
          summary.push(opsTx(`${old}일 전 목록이므로 그 뒤에 바뀐 리소스는 들어 있지 않습니다.`, `The list is ${old} days old and does not include later changes.`));
          steps = [opsTx("정기 수집이 예정대로 실행되고 있는지 확인하세요.", "Check that the regular collection still runs on schedule.")];
        }
      } else if (task === "cost-governance-analytics") {
        rows.push([opsTx("분석한 비용 기록", "Cost records analysed"), opsTx(`${Number(r.observation_count || 0).toLocaleString()}건`, Number(r.observation_count || 0).toLocaleString())]);
        summary = status === "disabled"
          ? [opsTx("비용 분석 기능이 꺼져 있어 분석하지 않았습니다. 오류는 아닙니다.", "Cost analysis is turned off, so nothing was analysed. This is not an error.")]
          : status === "failed"
          ? [opsTx("비용 분석이 실패했습니다.", "The cost analysis failed.")]
          : status === "partial"
          ? [opsTx("비용 기록 일부만 분석했습니다. 합계가 실제보다 작을 수 있습니다.", "Only part of the cost records was analysed. The totals can be too low.")]
          : status === "running" || status === "pending"
          ? [opsTx("비용을 분석하고 있습니다. 아직 끝나지 않았습니다.", "The cost analysis is running. It has not finished yet.")]
          : /^(?:complete|completed|succeeded)$/.test(status)
          ? [opsTx("비용 분석을 마쳤습니다.", "The cost analysis is complete.")]
          : [opsTx("이 분석의 결과가 기록되지 않았습니다.", "The result of this analysis was not recorded.")];
        if (status === "disabled") steps = [opsTx("비용 분석이 필요하면 이 기능을 켜세요.", "Turn the feature on if you need cost analysis.")];
      } else {
        if (r.attempt) rows.push([opsTx("시도 횟수", "Attempts"), opsTx(`${r.attempt}회`, String(r.attempt))]);
        summary = [error || status === "failed"
          ? opsTx("예약 작업이 실패했습니다.", "The scheduled run failed.")
          : status === "lost"
          ? opsTx("예약 작업을 시작했지만 결과를 받지 못했습니다.", "The scheduled run was started, but no result came back.")
          : status === "claimed" || status === "pending"
          ? opsTx("예약 작업을 시작하려고 준비하고 있습니다.", "The scheduled run is being prepared.")
          : status === "running"
          ? opsTx("예약 작업을 실행하고 있습니다. 아직 끝나지 않았습니다.", "The scheduled run is in progress. It has not finished yet.")
          : /^(?:succeeded|completed)$/.test(status)
          ? opsTx("예약 작업을 마쳤습니다.", "The scheduled run is complete.")
          : /^(?:published|dispatched)$/.test(status)
          ? opsTx("예약 작업의 실행을 요청했습니다. 작업이 끝났는지는 여기에 기록되지 않습니다.", "The scheduled run was requested. Whether it finished is not recorded here.")
          : opsTx("이 예약 작업의 결과가 기록되지 않았습니다.", "The result of this scheduled run was not recorded.")];
        if (status === "lost") steps = [opsTx("실행 추적에서 작업이 실제로 끝났는지 확인하세요.", "Check in the trace whether the work really finished.")];
      }
      if (error) rows.push([opsTx("오류", "Error"), opsTx(opsReasonKo(error) || error, OPS_REASON_TEXT[error]?.[1] || error)]);
      return { summary, steps, rows: rows.filter(Boolean) };
    }
    const OPS_RUN_STATUS_KO = { active: "완료 · 사용 중", superseded: "완료", succeeded: "완료", completed: "완료", failed: "실패", disabled: "기능 꺼짐", complete: "완료", partial: "일부만 완료", collecting: "수집 중", running: "실행 중", claimed: "준비 중", published: "실행 요청됨", lost: "결과 없음", dispatched: "실행 요청됨", pending: "대기", observed: "기록됨" };

    /** Drawer text of a workflow definition. */
    function opsWorkflowText(c) {
      const name = opsTx(c.title, opsEnOf(c.title));
      const lc = String(c.lifecycle || "").toLowerCase();
      if (!lc) return c.desc;
      return lc === "shadow"
        ? opsTx(`'${name}' 워크플로입니다. 지금은 감시 전용이라 결과만 계산하고 실제로 바꾸지는 않습니다.`, `The workflow "${name}". It only calculates results now and changes nothing.`)
        : c.mode === "enforce"
        ? opsTx(`'${name}' 워크플로입니다. 조건이 맞으면 실제로 실행됩니다.`, `The workflow "${name}". It runs for real when its conditions are met.`)
        : opsTx(`'${name}' 워크플로입니다.`, `The workflow "${name}".`);
    }

    /** Body of the approval inspector: what was asked, what happens now, and what the decision covers. */
    function opsApprovalBody(cur, tools) {
      const r = cur.raw || {};
      const ctx = r.approval_context || {};
      const blast = r.blast_radius || {};
      const action = opsTx(cur.action, opsEnOf(cur.action));
      const cluster = blast.cluster ? String(blast.cluster) : "";
      const place = String(r.target_resource_ref || "").split("/").pop() || cluster || cur.targetHuman || "-";
      const type = cluster ? opsTx("AKS 클러스터", "AKS cluster") : (r.target_resource_ref ? opsTx(hRes(r.target_resource_ref), opsEnOf(hRes(r.target_resource_ref))) : "");
      const status = String(r.status || "").toLowerCase();
      const ready = status === "approved_ready_to_execute";
      const approved = ready || status === "approve" || status === "approved";
      const closed = ["resolved", "completed", "closed", "cancelled"].includes(status);
      const shadow = String(r.mode || "").toLowerCase() === "shadow";
      const until = cur.expiresAt ? formatEventClockWithDate(cur.expiresAt) : "";
      const rule = r.rule_id && !cluster ? opsRuleText(r.rule_id) : "";
      const resources = Array.isArray(ctx.supporting_resources) ? ctx.supporting_resources : [];
      const summary = [
        cur.pending
          ? opsTx(`${place}에 '${action}' 조치를 해도 되는지 결정이 필요합니다.`, `A decision is needed on the action "${action}" for ${place}.`)
          : cur.expired
          ? opsTx(`${place}에 대한 '${action}' 승인 요청이 기한 안에 결정되지 않아 자동으로 거부되었습니다.`, `The request to run "${action}" on ${place} was rejected automatically, because nobody decided in time.`)
          : approved
          ? opsTx(`${place}에 대한 '${action}' 요청이 승인되었습니다.`, `The request to run "${action}" on ${place} was approved.`)
          : closed
          ? opsTx(`${place}에 대한 '${action}' 요청은 승인이나 거절 없이 종료되었습니다.`, `The request to run "${action}" on ${place} was closed without an approval or a rejection.`)
          : opsTx(`${place}에 대한 '${action}' 요청이 거절되었습니다.`, `The request to run "${action}" on ${place} was rejected.`),
        cur.pending
          ? opsTx("승인하기 전에는 아무것도 바뀌지 않습니다.", "Nothing changes before the approval.")
          : ready
          ? opsTx("아직 실행하지 않았습니다.", "It has not been run yet.")
          : approved
          ? ""
          : opsTx("이 요청으로 바뀐 리소스는 없습니다.", "This request did not change any resource."),
      ];
      const steps = cur.pending
        ? [opsTx("가운데 화면에서 변경 내용을 확인하고 승인 또는 거절을 선택하세요.", "Read the change in the middle column, then approve or reject it.")]
        : cur.expired
        ? [rule
            ? opsTx("위반이 계속되면 다음 평가에서 새 승인 요청이 만들어지는지 확인하세요.", "If the violation is still there, check that the next evaluation creates a new request.")
            : opsTx("여전히 필요한 조치이면 새로 요청하세요.", "If the action is still needed, request it again.")]
        : ready
        ? [
            resources.length ? opsTx(`필요한 리소스 ${resources.length}개의 Terraform 계획을 검토하고 적용하세요.`, `Review and apply the Terraform plan for the ${resources.length} required resources.`) : "",
            (ctx.pending_binding_fields || []).length ? opsTx("적용 결과 값을 배포 묶음에 넣은 뒤 클러스터에 배포하세요.", "Add the resulting values to the deployment bundle, then deploy it to the cluster.") : "",
          ]
        : [];
      const quorum = Number(r.quorum_required) || 0;
      return [
        opsDetailHead(cur.icon, `${action} (${place})`, mkBadge(cur.tone, cur.expired ? opsTx("기한 만료", "Expired") : cur.status, true)),
        opsSummarySection(...summary),
        mkKvGrid([
          [opsTx("대상", "Target"), type && type !== place ? `${place} · ${type}` : place, r.target_resource_ref || place],
          rule ? [opsTx("요청한 이유", "Reason"), rule] : null,
          [opsTx("심각도", "Severity"), r.severity ? opsTx(hCleanParens(hSev(r.severity)), opsEnOf(hCleanParens(hSev(r.severity)))) : opsTx("기록 없음", "Not recorded")],
          [opsTx("바뀌는 범위", "Scope of the change"), cluster
            ? opsTx(`클러스터 1개와 추가 리소스 ${blast.supporting_resource_count ?? resources.length}개`, `1 cluster and ${blast.supporting_resource_count ?? resources.length} more resources`)
            : blast.scope === "resource" ? (blast.count == null ? opsTx("리소스 단위 (개수 기록 없음)", "Single resources (count not recorded)") : opsTx(`리소스 ${blast.count}개`, `${blast.count} ${Number(blast.count) === 1 ? "resource" : "resources"}`)) : opsTx(cur.safeguards?.[2]?.[1] || "-", opsEnOf(cur.safeguards?.[2]?.[1] || "-"))],
          [opsTx("되돌리는 방법", "Way back"), r.rollback_ref || (ctx.rollback_steps || []).length ? opsTx("준비됨", "Ready") : opsTx("기록 없음", "Not recorded")],
          r.parked_at || r.updated_at ? [opsTx("요청 시각", "Requested at"), opsWhen(Date.parse(r.parked_at || r.updated_at) || 0, r.parked_at || r.updated_at)] : null,
          until ? [cur.expired ? opsTx("만료 시각", "Expired at") : opsTx("결정 기한", "Decide by"), until] : null,
          cur.pending ? [opsTx("필요한 승인", "Approvals needed"), quorum ? opsTx(`${quorum}명`, String(quorum)) : opsTx("기록 없음", "Not recorded")] : null,
          shadow ? [opsTx("실행 방식", "Mode"), opsTx("모의 실행 (실제로 바꾸지 않음)", "Simulated (nothing is changed)")] : null,
        ].filter(Boolean)),
        resources.length
          ? opsSection(opsTx("함께 만드는 리소스", "Resources it creates"), domEl("ul", { className: "ov-dr-steps" }, ...resources.map((x) => domEl("li", { text: `${x.resource_id} · ${x.resource_kind}` }))))
          : null,
        opsNextSection(steps, cur.expired && rule ? opsNavLink(opsTx("현재 위반 상태 보기", "Open the current violation"), "/operations/configuration-baselines", true) : null),
        opsToolRow(...tools),
        mkTechDetails([
          [opsTx("승인 요청 ID", "Approval ID"), cur.id],
          r.audit_seq ? ["이력 번호", `#${r.audit_seq}`] : null,
          r.rule_id ? ["규칙 ID", r.rule_id] : null,
          r.correlation_id ? ["상관 ID", r.correlation_id] : null,
        ].filter(Boolean)),
      ];
    }

    /** Result of comparing the driver of a GPU node with the published NVIDIA vulnerabilities. */
    function opsGpuDriverText(cur) {
      const assess = cur.cveAssessment || {};
      const prov = cur.driverProvenance || assess.driver_provenance || {};
      const list = Array.isArray(assess.vulnerable_cves) ? assess.vulnerable_cves : [];
      const conflicts = (Array.isArray(prov.conflicting_sources) ? prov.conflicting_sources : [])
        .map((s) => `${s.source_provider || s.source_tier}: ${s.driver_version || "?"}`).join(", ");
      switch (String(assess.assessment_status || "")) {
        case "vulnerable_driver_branch":
          return opsTx(`이 드라이버에는 알려진 취약점 ${list.length}건이 있습니다.`, `This driver has ${list.length} known vulnerabilities.`);
        case "patched_driver_branch":
          return opsTx(`확인한 취약점 ${Number(assess.patched_checked_count || 0)}건은 이 드라이버에서 이미 고쳐졌습니다.`, `The ${Number(assess.patched_checked_count || 0)} checked vulnerabilities are already fixed in this driver.`);
        case "conflicting_evidence":
          return opsTx(`출처마다 드라이버 버전이 달라 판단하지 않았습니다${conflicts ? ` (${conflicts})` : ""}.`, `The sources report different driver versions, so no result is given${conflicts ? ` (${conflicts})` : ""}.`);
        case "stale_driver_evidence":
          return opsTx("드라이버 정보가 24시간 넘게 갱신되지 않아 판단하지 않았습니다.", "The driver data is more than 24 hours old, so no result is given.");
        default:
          return cur.driverVersion
            ? opsTx("드라이버 버전을 취약점 목록과 아직 비교하지 않았습니다.", "The driver version has not been compared with the vulnerability list yet.")
            : opsTx("드라이버 버전이 수집되지 않아 취약점이 있는지 알 수 없습니다.", "The driver version was not collected, so it is unknown whether it has vulnerabilities.");
      }
    }

    /** Body of the GPU node inspector. Values that were not measured are named once, not listed as empty rows. */
    function opsGpuBody(cur, { guideBtn, probeBtn, tools }) {
      const name = opsTx(cur.displayName || cur.id, opsEnOf(cur.displayName || cur.id));
      const problem = cur.findingLabel ? opsTx(cur.findingLabel, opsEnOf(cur.findingLabel)) : "";
      const isNvidia = `${cur.gpuVendor} ${cur.model}`.toLowerCase().includes("nvidia");
      const summary = cur.isStopped
        ? [opsTx("가상 머신이 꺼져 있어 지금은 GPU를 사용하지 않습니다.", "The virtual machine is off, so the GPU is not in use."), opsTx("사용률과 온도는 켜져 있을 때만 측정됩니다.", "Utilization and temperature are measured only while it is on.")]
        : cur.isStale
        ? [opsTx("24시간 넘게 새 측정값이 없어 지금 상태를 알 수 없습니다.", "There is no new measurement for more than 24 hours, so the current state is unknown.")]
        : !cur.connected
        ? [opsTx("GPU 지표 수집기가 연결되지 않아 지금 상태를 알 수 없습니다.", "The GPU metric collector is not connected, so the current state is unknown.")]
        : problem
        ? [opsTx(`확인된 문제: ${problem}.`, `Problem found: ${problem}.`)]
        : [opsTx("이상 징후 없이 측정되고 있습니다.", "It is measured, and no problem was found.")];
      const steps = cur.isStopped
        ? [
            opsTx("GPU가 필요하면 가상 머신을 켠 뒤 측정값이 들어오는지 확인하세요.", "If you need the GPU, start the virtual machine and check that measurements arrive."),
            opsTx("더 쓰지 않으면 삭제를 검토하세요. 꺼져 있어도 디스크 요금은 나갑니다.", "If it is no longer needed, consider deleting it. Its disks are billed even while it is off."),
          ]
        : cur.isStale
        ? [opsTx("이 장비가 켜져 있고 지표 수집기가 실행 중인지 확인하세요.", "Check that this machine is on and that its metric collector is running.")]
        : !cur.connected
        ? [opsTx("지표 수집기(dcgm-exporter)를 연결하세요.", "Connect the metric collector (dcgm-exporter).")]
        : problem
        ? [opsTx("이 노드에서 실행 중인 작업과 최근 추세를 확인하세요.", "Check the workloads running on this node and its recent trend.")]
        : [];
      const num = (v) => typeof v === "number";
      const cves = window.__opsNvidiaCveSummary || null;
      const total = Number(cves?.total_cves || 0);
      const top = Array.isArray(cves?.top_cves) ? cves.top_cves.slice(0, 3) : [];
      return [
        opsDetailHead(cur.isLocal ? "/azure-icons/virtual-machine.svg" : iconForResourceType("virtualMachines", cur.id), name, mkBadge(safeTone(cur.tone), cur.status, true)),
        opsSummarySection(...summary),
        mkKvGrid([
          ["GPU", String(cur.model || "-").replace(` (${cur.vmSize})`, "")],
          cur.vmSize ? [opsTx("VM 크기", "VM size"), `${cur.vmSize}${cur.osType ? ` (${cur.osType})` : ""}`] : null,
          [opsTx("위치", "Location"), opsTx(cur.hostLabel || hRes(cur.sub), opsEnOf(cur.hostLabel || hRes(cur.sub)))],
          [cur.isStopped ? opsTx("마지막 확인", "Last checked") : opsTx("마지막 측정", "Last measured"), opsWhen(cur.observedMs, "")],
          num(cur.vram) ? [opsTx("메모리 사용량", "Memory used"), `${cur.vram}% (${cur.vramGiB})`] : null,
          num(cur.util) ? [opsTx("GPU 사용률", "GPU utilization"), `${cur.util}%`] : null,
          num(cur.temp) ? [opsTx("온도", "Temperature"), `${cur.temp}°C`] : null,
          num(cur.power) ? [opsTx("전력", "Power"), cur.powerMax ? `${cur.power} W / ${cur.powerMax} W` : `${cur.power} W`] : null,
          num(cur.queue) ? [opsTx("대기 중인 추론 요청", "Queued inference requests"), String(cur.queue)] : null,
        ].filter(Boolean)),
        opsNextSection(steps, cur.connected ? null : guideBtn),
        isNvidia
          ? opsSection(
              opsTx("GPU 드라이버 취약점", "GPU driver vulnerabilities"),
              opsPara(opsGpuDriverText(cur)),
              cur.driverVersion ? mkKv(opsTx("드라이버 버전", "Driver version"), `${cur.driverVersion}${cur.cudaVersion ? ` · CUDA ${cur.cudaVersion}` : ""}`) : null,
              total ? opsPara(opsTx(`수집된 NVIDIA 취약점 공지 ${total.toLocaleString("ko-KR")}건 중 치명 ${Number(cves.critical_count || 0)}건, 높음 ${Number(cves.high_count || 0)}건`, `${total.toLocaleString("en-US")} NVIDIA advisories collected: ${Number(cves.critical_count || 0)} critical, ${Number(cves.high_count || 0)} high`), "is-soft") : null,
              ...top.map((c) => mkKv(c.cve_id || "CVE", `${Number(c.cvss_base_score) ? `CVSS ${Number(c.cvss_base_score).toFixed(1)}` : opsTx("CVSS 점수 없음", "No CVSS score")} · ${c.primary_product_name || "NVIDIA GPU Driver"}`)),
              domEl("div", { className: "toolbar-inline" }, opsNavLink(opsTx("NVIDIA 취약점 목록", "NVIDIA vulnerability list"), cves?.governance_cve_url || "/governance/rules?view=security&search=NVIDIA"), probeBtn)
            )
          : null,
        opsToolRow(...tools),
        mkTechDetails([[opsTx("GPU ID", "GPU ID"), cur.id], cur.rawResourceRef ? ["대상 리소스 ID", cur.rawResourceRef] : null].filter(Boolean)),
      ];
    }

    /** Reason code written in the title of a rule incident, such as "(purge_protection_disabled)". */
    function opsIncidentReason(rawTitle) {
      return String(rawTitle || "").match(/\(([a-z]+(?:_[a-z]+)+(?::[\w-]+)?)\)/)?.[1] || "";
    }

    /** Body of the incident inspector: summary, violation and affected resources, next step, links, IDs. */
    function opsIncidentBody(cur, { plan, approvalBtn, links, tools }) {
      const resolved = cur.tone === "live";
      const count = Number(cur.resourceCount) || 1;
      const title = opsTx(cur.title, opsEnOf(cur.title));
      const reasonCode = opsIncidentReason(cur.rawTitle);
      const isPolicy = /^azure-policy\./i.test(cur.ruleId || "") || /^Azure Policy NonCompliant/i.test(cur.rawTitle || "");
      const isDefender = /^defender\.assessment\./i.test(cur.ruleId || "") || /^Microsoft Defender for/i.test(cur.rawTitle || "");
      const isRule = isPolicy || isDefender || cur.isRuleConfirmed || Boolean(reasonCode);
      const listed = String(cur.affectedText || "");
      const names = (listed.match(/\(([^()]*)\)\s*$/)?.[1] ?? listed).split(",").map((s) => s.trim())
        .filter((s) => s && !/^scope-/i.test(s) && !/[가-힣\s]/.test(s));
      const place = count > 1 ? "" : (names[0] || leafResourceName(String(cur.rawResource || "").replace(/^resource:/i, "")) || "");
      const wholeSub = count === 1 && !names.length && /^scope-[0-9a-f]+$/i.test(String(cur.rawResource || ""));
      const known = place && !/^(?:inc-corr-|corr-|scope-)/i.test(place) ? place : "";
      const type = known && /\/providers\//i.test(cur.rawResource || "") ? hRes(cur.rawResource) : "";
      const target = count > 1 ? opsTx(`리소스 ${count.toLocaleString("ko-KR")}개`, `${count.toLocaleString("en-US")} resources`) : wholeSub ? opsTx("Azure 구독 전체", "the whole Azure subscription") : known;
      const ruleName = hRule(cur.ruleId || "") || cur.title;
      const source = isPolicy ? ["Azure Policy 기준", "Azure Policy"] : isDefender ? ["Defender for Cloud 보안 권장 사항", "the Defender for Cloud security recommendation"] : [/기준$/.test(ruleName) ? `'${ruleName}'` : `'${ruleName}' 기준`, `the rule "${opsEnOf(ruleName)}"`];
      const summary = resolved
        ? [opsTx("이 장애는 해결되어 종료되었습니다.", "This incident is resolved and closed."), !isRule && cur.summary && cur.summary !== cur.title ? opsTx(cur.summary, opsEnOf(cur.summary)) : ""]
        : isRule
        ? [
            wholeSub
              ? opsTx(`Azure 구독이 ${source[0]}을 지키지 않습니다.`, `The Azure subscription does not meet ${source[1]}.`)
              : target
              ? opsTx(`${target}${count > 1 ? "가" : " 리소스가"} ${source[0]}을 지키지 않습니다.`, `${count > 1 ? target : `The resource ${target}`} ${count > 1 ? "do" : "does"} not meet ${source[1]}.`)
              : opsTx(`${source[0]}을 지키지 않는 리소스가 있습니다.`, `A resource does not meet ${source[1]}.`),
          ]
        : [opsTx(cur.summary || cur.title, opsEnOf(cur.summary || cur.title))];
      const fix = opsFixStep(reasonCode);
      const steps = resolved
        ? []
        : [
            isRule && !/^missing_required_tag:/.test(reasonCode) ? opsPair(OPS_CHECK_FIRST) : "",
            fix || (plan?.inspectOnly
              ? opsTx("가운데 화면의 조회 명령으로 현재 상태를 확인하세요.", "Run the read-only command in the middle column to check the current state.")
              : opsTx("가운데 화면의 조치 계획을 검토한 뒤 적용하세요.", "Review the action plan in the middle column, then apply it.")),
            opsTx("고친 뒤 '상태 재검증'으로 해결되었는지 확인하세요.", `After the fix, use "${opsEnOf("상태 재검증")}" to check that it is resolved.`),
          ];
      const cause = cur.causeAnalyzed && cur.hypothesis && cur.hypothesis !== cur.summary ? opsTx(cur.hypothesis, opsEnOf(cur.hypothesis)) : "";
      const text = (ko) => opsTx(ko, opsEnOf(ko));
      return [
        opsDetailHead(cur.rawResource && type ? iconForResourceType(cur.rawResource) : cur.icon, title, [
          resolved ? null : mkBadge(cur.severity === "치명" ? "sec" : cur.severity === "낮음" ? "neutral" : "sre", cur.severity, true),
          mkBadge(resolved ? "live" : "neutral", cur.status, true),
        ]),
        opsSummarySection(...summary),
        mkKvGrid([
          reasonCode ? [opsTx("위반 내용", "What is wrong"), opsReasonText(reasonCode)] : null,
          [opsTx("영향 대상", "Affected"), count > 1
            ? (names.length ? `${target}: ${names.slice(0, 5).join(", ")}${count > Math.min(5, names.length) ? opsTx(` 외 ${(count - Math.min(5, names.length)).toLocaleString("ko-KR")}개`, ` and ${(count - Math.min(5, names.length)).toLocaleString("en-US")} more`) : ""}` : target)
            : wholeSub ? opsTx("Azure 구독 전체", "Whole Azure subscription") : known ? (type && type !== known ? opsTx(`${known} · ${type}`, `${known} · ${opsEnOf(type)}`) : known) : opsTx("기록되지 않음", "Not recorded"), cur.rawResource || ""],
          [opsTx("발생 시각", "Opened"), opsWhen(cur.openedMs, cur.time)],
          cur.origin ? [opsTx("등록 방식", "Registered by"), text(cur.origin)] : null,
          cur.agents?.length ? [opsTx("담당 에이전트", "Agent in charge"), cur.agents.map(hActor).join(", ")] : null,
        ].filter(Boolean)),
        cause ? opsSection(opsTx("원인", "Cause"), opsPara(cause)) : null,
        opsNextSection(steps, approvalBtn),
        opsNextSection([], ...links),
        opsToolRow(...tools),
        mkTechDetails([
          [opsTx("장애 번호", "Incident number"), cur.id],
          cur.correlationId ? ["상관 ID", cur.correlationId] : null,
          cur.ruleId ? ["규칙 ID", cur.ruleId] : null,
          cur.rawResource && cur.rawResource !== cur.correlationId ? ["대상 리소스 ID", cur.rawResource] : null,
        ].filter(Boolean)),
      ];
    }

    /** Title, facts and summary of a live tile: what happened, to which resource, and what to do. */
    function opsLiveTileDetail(t, kind) {
      const raw = t.raw || {};
      const time = t.eventAt
        ? ["확인 시각", `${formatEventClockWithDate(t.eventAt)} (${formatEventFreshnessKo(t.eventAt)})`]
        : null;
      const sub = t.sub && t.sub !== "-" && t.sub !== "미지정" ? ["구독 범위", hSub(t.sub)] : null;
      if (kind === "incident") {
        const name = String(t.humanTitle || "").replace(/^INC-\d+ · /, "");
        const step = opsFixStep(opsIncidentReason(raw.title));
        const wholeSub = /^scope-[0-9a-f]+$/i.test(String(raw.resource || ""));
        const place = wholeSub ? opsTx("Azure 구독 전체", "Whole Azure subscription") : opsTx(t.targetHuman, opsEnOf(t.targetHuman));
        const done = t.stage === 5;
        return {
          title: name,
          facts: [["영향 대상", place], ["심각도", raw.severity ? hSev(raw.severity) : opsTx("기록 없음", "Not recorded")], t.eventAt ? ["발생 시각", time[1]] : null,
            !done && step ? ["지금 할 일", step] : null],
          summary: done
            ? opsTx("이 장애는 해결되어 종료되었습니다.", "This incident is resolved and closed.")
            : opsTx("아직 해결되지 않은 장애입니다. 장애 대응 화면에서 원인과 조치를 확인하세요.", "This incident is still open. See its cause and fix on the Incidents screen."),
        };
      }
      const opa = String(raw.reason || "").match(/t0_opa_eval:resources=(\d+),open=(\d+),\+(\d+),-(\d+),compliant=(\d+),abstained=(\d+)/i);
      if (opa) {
        const [checked, open, added, solved, ok, unsure] = opa.slice(1).map(Number);
        const cnt = (n) => opsTx(`${n.toLocaleString("ko-KR")}건`, n.toLocaleString("en-US"));
        return {
          title: opsTx("정기 정책 점검", "Scheduled policy check"),
          badge: !checked ? opsTx("대상 없음", "Nothing to check") : open ? opsTx(`위반 ${open}건`, `${open} ${open === 1 ? "violation" : "violations"}`) : opsTx("위반 없음", "No violations"),
          facts: checked
            ? [["점검한 리소스", opsTx(`${checked}개`, String(checked))], ["기준 위반", cnt(open)],
              added || solved ? ["지난 점검과 비교", opsTx(`새 위반 ${added}건, 해결 ${solved}건`, `${added} new, ${solved} resolved`)] : null,
              ["기준 충족", cnt(ok)], unsure ? ["정보가 부족해 판단하지 못함", cnt(unsure)] : null, time]
            : [time],
          summary: !checked
            ? opsTx("이번 점검에는 확인할 리소스가 없었습니다.", "There were no resources to check this time.")
            : open
              ? opsTx(`리소스 ${checked}개를 점검해 기준 위반 ${open}건을 확인했습니다.`, `Checked ${checked} ${checked === 1 ? "resource" : "resources"} and found ${open} ${open === 1 ? "violation" : "violations"}.`)
              : opsTx(`리소스 ${checked}개를 점검했고 위반은 없습니다.`, `Checked ${checked} ${checked === 1 ? "resource" : "resources"} and found no violations.`),
        };
      }
      if (kind === "azure_resource" || kind === "deleted_resource" || kind === "observer_source") {
        if (raw.resource_id) {
          const pair = opsAlertTarget(raw.resource_id);
          const leaf = t.target;
          const typeEn = opsEnOf(t.targetHuman);
          const gone = kind === "deleted_resource";
          const source = kind === "observer_source";
          const isGuid = /^[0-9a-f]{8}(?:-|…|\.)/i.test(leaf);
          return {
            title: isGuid ? opsTx(t.targetHuman, typeEn) : opsTx(`${leaf} · ${t.targetHuman}`, `${leaf} · ${typeEn}`),
            facts: [[source ? "데이터 원본" : "대상 리소스", isGuid ? opsTx(t.targetHuman, typeEn) : pair ? opsTx(pair[0], pair[1]) : leaf], sub, time],
            summary: gone
              ? opsTx("이 리소스가 Azure에서 삭제된 것을 확인했습니다. 의도한 삭제인지 확인하세요.", "This resource was deleted from Azure. Check that the deletion was intended.")
              : source
                ? opsTx("이 데이터 원본에서 최신 상태를 가져왔습니다.", "The latest data was collected from this source.")
                : opsTx("이 리소스의 최신 상태를 Azure에서 가져와 목록에 반영했습니다. 지금 할 일은 없습니다.", "The latest state of this resource was read from Azure and saved to the inventory. Nothing to do now."),
          };
        }
      }
      if (kind === "audit_event" && raw.rule_id && raw.resource_name && /t0_evaluate/.test(raw.action_kind || "")) {
        const rule = hRule(raw.rule_id);
        const ruleKo = /기준$/.test(rule) ? `'${rule}'` : `'${rule}' 기준`;
        const reason = opsReasonText(raw.reason);
        const step = opsFixStep(raw.reason);
        return {
          title: opsTx(t.humanTitle, `${raw.resource_name} · ${opsEnOf(rule)}`),
          facts: [reason ? ["위반 내용", reason] : null, ["대상 리소스", raw.resource_type ? opsTx(`${raw.resource_name} · ${hRes(raw.resource_type)}`, `${raw.resource_name} · ${opsEnOf(hRes(raw.resource_type))}`) : raw.resource_name],
            raw.severity ? ["심각도", hSev(raw.severity)] : null, time, step ? ["지금 할 일", step] : null],
          summary: opsTx(`${raw.resource_name} 리소스가 ${ruleKo}을 지키지 않습니다.`, `The resource ${raw.resource_name} does not meet the rule "${opsEnOf(rule)}".`),
        };
      }
      return {
        title: t.humanTitle || t.title,
        facts: [["대상 리소스", t.targetHuman || t.target], sub, time],
        summary: t.reason || "",
      };
    }
