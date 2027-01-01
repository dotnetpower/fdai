// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    /* ---------------- 3. INCIDENTS ---------------- */
    const INCIDENTS = [];
    let incFilter = "all";
    let incSevFilter = "all";
    let incSortMode = "open";
    let incQuery = "";
    let incTimelineFilter = "all";
    let incTimelineExpandAll = false;
    let incActionTab = "dryrun";
    const incBulkSelected = new Set();
    let selectedIncId = "";

    function isAzureSubUuid(v) {
      return /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i.test(String(v || "").trim());
    }

    function toAzureArmResourceId(rawResource, subId) {
      const s = String(rawResource || "").trim();
      if (!s) return "";
      if (/^\/subscriptions\//i.test(s)) return s;
      const m = s.match(/^scope-[^/]+\/resource-?groups?\/([^/]+)\/providers\/(.+)$/i);
      if (m) {
        return `/subscriptions/${subId}/resourceGroups/${m[1]}/providers/${m[2]}`;
      }
      const mShort = s.match(/^scope-[^/]+\/resource-?groups?\/([^/]+)\/storage-?accounts\/([^/]+)$/i);
      if (mShort) {
        return `/subscriptions/${subId}/resourceGroups/${mShort[1]}/providers/Microsoft.Storage/storageAccounts/${mShort[2]}`;
      }
      return /^scope-/i.test(s) ? "" : s;
    }

    async function copyTextWithFallback(txt) {
      const text = String(txt || "");
      if (!text) return false;
      try {
        if (navigator.clipboard && typeof navigator.clipboard.writeText === "function") {
          await navigator.clipboard.writeText(text);
          return true;
        }
      } catch (_e) {
        // Fall through to legacy textarea copy (works over non-HTTPS HTTP origins too)
      }
      try {
        const ta = document.createElement("textarea");
        ta.value = text;
        ta.setAttribute("readonly", "");
        ta.style.position = "fixed";
        ta.style.top = "-9999px";
        ta.style.left = "-9999px";
        document.body.appendChild(ta);
        ta.focus();
        ta.select();
        const ok = document.execCommand("copy");
        document.body.removeChild(ta);
        return Boolean(ok);
      } catch (_e2) {
        return false;
      }
    }

    function safeTfId(name) {
      const cleaned = String(name || "target").replace(/[^a-z0-9_]/gi, "_").replace(/^_+|_+$/g, "") || "target";
      return /^[0-9]/.test(cleaned) ? `r_${cleaned}` : cleaned;
    }

    function detectIncidentAdvisory(cur, allItems, curPlan) {
      const rawTitleLow = String(cur.rawTitle || "").toLowerCase();
      const ruleLow = String(cur.ruleId || "").toLowerCase();
      const rawResLow = String(cur.rawResource || "").toLowerCase();
      const resLeafLow = leafResourceName(rawResLow.replace(/^resource:/i, "")).toLowerCase();
      const related = [];

      const groupKeyFor = (it, plan) => {
        const t = String(it.rawTitle || "").toLowerCase();
        const r = String(it.ruleId || "").toLowerCase();
        const leaf = leafResourceName(String(it.rawResource || "").toLowerCase().replace(/^resource:/i, ""));
        if (/https-only|secure transfer to storage/.test(`${t} ${r}`)) return `https-only:${leaf}`;
        if (plan?.actionType === "security.defender.enable_opensourcerelationaldatabases") return `defender-oss-db:${it.rawSub || it.sub || ""}`;
        if (/encryptionathost|disk encryption|ca88aadc-6e2b|fc4d8e41-e223/.test(`${t} ${r}`)) return `vm-encryption:${it.rawSub || it.sub || ""}`;
        return "";
      };
      const myGroup = groupKeyFor(cur, curPlan);
      if (myGroup && Array.isArray(allItems)) {
        allItems.forEach((other) => {
          if (!other || other.id === cur.id || other.tone === "live") return;
          const op = buildIncidentRemediationPlan(other);
          if (groupKeyFor(other, op) === myGroup) {
            related.push({ id: other.id, title: other.title });
          }
        });
      }

      let caution = "";
      if (/https-only|secure transfer to storage/.test(`${rawTitleLow} ${ruleLow}`) && /nfs/i.test(resLeafLow)) {
        caution = "오탐 주의 (NFS FileStorage): Azure는 NFS 공유가 활성화된 FileStorage 계정에서 HTTPS 전용 강제(--https-only true)를 허용하지 않습니다. 네트워크 격리(VNet/PE)를 확인한 뒤 '상태, 담당자, 예외'에서 기한이 있는 예외로 두는 것을 권장합니다.";
      } else if (/private-endpoint/.test(`${rawTitleLow} ${ruleLow}`) && /\/resource-?groups?\/mcapsgovernance\//i.test(rawResLow)) {
        caution = "예외 검토 권장 (관리형 거버넌스 리소스): mcapsgovernance 리소스 그룹의 공용 접근 차단(PublicNetworkAccess=Disabled) 계정입니다. 조직 정책상 관리형 계정이면 '상태, 담당자, 예외'에서 기한이 있는 예외로 둘 수 있습니다.";
      }
      return { related, caution };
    }

    function isLiteOpsMode() {
      return typeof window._fdaiIsLiteOpsMode === "function" && window._fdaiIsLiteOpsMode();
    }

    function resolveFallbackSubUuid() {
      const sel = document.getElementById("opsSubSelect");
      if (sel && sel.options) {
        const uuids = Array.from(sel.options)
          .map((o) => String(o.value || "").trim())
          .filter((v) => isAzureSubUuid(v));
        if (uuids.length === 1) return uuids[0];
      }
      return "";
    }

    function resolveSubDisplayLabel(rawSub) {
      const s = String(rawSub || "").trim();
      if (!s) return "구독 미지정 · 워크로드";
      const sel = document.getElementById("opsSubSelect");
      if (sel && sel.options) {
        const match = Array.from(sel.options).find((o) => String(o.value || "").trim().toLowerCase() === s.toLowerCase());
        if (match && match.textContent) {
          const lbl = match.textContent.trim();
          if (lbl && !/^전체/.test(lbl)) return lbl;
        }
      }
      return hSub(s);
    }

    function buildIncidentRemediationPlan(cur) {
      const ruleLow = String(cur.ruleId || "").toLowerCase();
      const rawTitleLow = String(cur.rawTitle || "").toLowerCase();
      const raw = `${rawTitleLow} ${ruleLow} ${String(cur.title || "").toLowerCase()}`;
      const rawSubCandidate = String(cur.rawSub || cur.sub || "").trim();
      const fallbackSubUuid = !isAzureSubUuid(rawSubCandidate) ? resolveFallbackSubUuid() : "";
      const subId = isAzureSubUuid(rawSubCandidate)
        ? rawSubCandidate
        : (fallbackSubUuid || "<subscription-id>");
      const rawResStr = String(cur.rawResource || cur.resource || "");
      const resLeaf = leafResourceName(rawResStr.replace(/^resource:/i, "") || "target-resource");
      const rgMatch = rawResStr.match(/\/resource-?groups?\/([^/]+)/i);
      const rgName = rgMatch ? rgMatch[1] : "<resource-group>";
      const isAzureRes = /^\/subscriptions\//i.test(rawResStr) || /^scope-[^/]+\/resource-?groups?\//i.test(rawResStr);
      const armId = isAzureRes ? toAzureArmResourceId(rawResStr, subId) : "";
      const cnt = Number(cur.resourceCount) || 1;
      const blast = cnt > 1 ? `영향 리소스 ${cnt.toLocaleString()}건 (${cur.resource || subId})` : `단일 대상 (${opsIncidentTarget(cur).name || resLeaf})`;
      const affectedList = String(cur.affectedText || "")
        .split(",")
        .map((s) => s.trim())
        .filter((s) => s && !/^scope-/i.test(s));

      // 1) Azure Policy NonCompliant MUST match first so policy UUIDs (e.g. fc4d8e41, ca88aadc)
      //    are never hijacked by generic resource-keyword heuristics.
      //    Every known built-in policy definition emits a real, verified batch remediation script
      //    (not just read-only inspection) plus matching Terraform IaC and compliance rescan.
      if (ruleLow.startsWith("azure-policy.") || /azure policy noncompliant/.test(rawTitleLow)) {
        const pidMatch = [cur.policyDefinitionId, cur.ruleId, cur.rawTitle].join(" ").match(/[0-9a-f]{8}-[0-9a-f-]{27}/i);
        const pid = pidMatch ? pidMatch[0].toLowerCase() : "<policy-definition-id>";
        const policyKo = (window._fdaiAzurePolicyDefKo && window._fdaiAzurePolicyDefKo[pid]) || opsPolicyNameFromTitle(cur.rawTitle) || `정책 정의 ${pid.slice(0, 8)}…`;
        const POLICY_SPEC = {
          "fc9b3da7-8347-4380-8e70-0a0361d8dedd": {
            title: `Azure Policy · ${policyKo} 일괄 조치 (관리 ID · Guest Config · 기준선 할당)`,
            actionType: "governance.policy.batch_linux_security_baseline",
            riskClass: "A2 · 대량 보안 기준선 적용 (무중단 · 승인 권장)",
            rollback: "대상 VM의 AzureLinuxBaseline 게스트 구성 할당 및 ConfigurationforLinux 확장 제거",
            stopCondition: "확장 설치 실패율 5% 초과 시 일괄 루프 즉시 중단",
            before: [
              `- policyDefinitionName = ${pid} (${policyKo})`,
              `- complianceState = NonCompliant (${cnt} VMs · 주요 사유: GCExtensionIdentityMissing / GCExtensionMissing)`,
              `- 참고: AuditIfNotExists 할당이므로 az policy remediation create 대신 리소스 레벨 일괄 조치 수행`,
            ],
            after: [
              `+ 1) 비준수 Linux VM 전체에 시스템 할당 관리 ID(SystemAssigned) 활성화`,
              `+ 2) Microsoft.GuestConfiguration / ConfigurationforLinux 확장 일괄 설치`,
              `+ 3) AzureLinuxBaseline 게스트 구성 할당 후 정책 준수 재평가 트리거`,
            ],
            cliCmd: `set -euo pipefail
SUB_ID="${subId}"
LIMIT=0   # 0=전체 일괄 조치, 시범 1대만 먼저 검증하려면 LIMIT=1 로 변경

# 1) 비준수 Linux VM 목록 조회 (중복 제거)
mapfile -t VM_IDS < <(az policy state list --subscription "$SUB_ID" \\
  --filter "policyDefinitionName eq '${pid}' and complianceState eq 'NonCompliant'" \\
  --query "[].resourceId" -o tsv | sort -u)
TOTAL=\${#VM_IDS[@]}
echo "비준수 대상 Linux VM: \${TOTAL}대"
[ "$TOTAL" -eq 0 ] && exit 0

# 2) 시스템 관리 ID + Guest Configuration 확장 + AzureLinuxBaseline 기준선 일괄 적용
IDX=0
for VM_ID in "\${VM_IDS[@]}"; do
  IDX=$((IDX + 1))
  [ "$LIMIT" -gt 0 ] && [ "$IDX" -gt "$LIMIT" ] && break
  echo "[\${IDX}/\${TOTAL}] 조치 중: \${VM_ID}"
  az vm identity assign --ids "$VM_ID" --only-show-errors >/dev/null
  az vm extension set --ids "$VM_ID" \\
    --publisher Microsoft.GuestConfiguration \\
    --name ConfigurationforLinux \\
    --enable-auto-upgrade true --only-show-errors >/dev/null
  LOC=$(az vm show --ids "$VM_ID" --query "location" -o tsv)
  az rest --method PUT \\
    --uri "https://management.azure.com\${VM_ID}/providers/Microsoft.GuestConfiguration/guestConfigurationAssignments/AzureLinuxBaseline?api-version=2024-04-05" \\
    --body "{\\"location\\":\\"\${LOC}\\",\\"properties\\":{\\"guestConfiguration\\":{\\"name\\":\\"AzureLinuxBaseline\\",\\"version\\":\\"1.*\\",\\"assignmentType\\":\\"Audit\\"}}}" \\
    --only-show-errors >/dev/null
done

# 3) 정책 준수 상태 재평가 트리거
az policy state trigger-scan --subscription "$SUB_ID" --no-wait`,
            terraformHcl: `# 대상 Linux VM들에 Guest Configuration 확장 및 AzureLinuxBaseline 기준선 일괄 적용
resource "azurerm_virtual_machine_extension" "guest_config_linux" {
  for_each                   = toset(var.noncompliant_linux_vm_ids)
  name                       = "ConfigurationforLinux"
  virtual_machine_id         = each.value
  publisher                  = "Microsoft.GuestConfiguration"
  type                       = "ConfigurationforLinux"
  type_handler_version       = "1.26"
  auto_upgrade_minor_version = true
  automatic_upgrade_enabled  = true
}

resource "azurerm_policy_virtual_machine_configuration_assignment" "linux_baseline" {
  for_each           = toset(var.noncompliant_linux_vm_ids)
  name               = "AzureLinuxBaseline"
  location           = var.location
  virtual_machine_id = each.value
  configuration {
    assignment_type = "Audit"
    version         = "1.*"
  }
  depends_on = [azurerm_virtual_machine_extension.guest_config_linux]
}`,
          },
          "ae89ebca-1c92-4898-ac2c-9f63decb045c": {
            title: `Azure Policy · ${policyKo} 일괄 조치 (OS별 확장 · 관리 ID 자동 설치)`,
            actionType: "governance.policy.batch_guest_config_extension",
            riskClass: "A2 · 대량 에이전트 확장 설치 (무중단 · 승인 권장)",
            rollback: "대상 VM에서 ConfigurationforLinux / ConfigurationforWindows 확장 제거",
            stopCondition: "확장 프로비저닝 실패율 5% 초과 시 즉시 중단",
            before: [
              `- policyDefinitionName = ${pid} (${policyKo})`,
              `- complianceState = NonCompliant (${cnt} VMs · Guest Configuration 확장 미설치)`,
            ],
            after: [
              `+ 1) 비준수 VM 전체에 시스템 할당 관리 ID 활성화`,
              `+ 2) VM OS 유형(Linux/Windows) 자동 판별 후 Guest Configuration 확장 일괄 설치`,
              `+ 3) 설치 완료 후 정책 준수 재평가 트리거`,
            ],
            cliCmd: `set -euo pipefail
SUB_ID="${subId}"
LIMIT=0   # 0=전체 일괄 조치, 시범 1대만 먼저 검증하려면 LIMIT=1 로 변경

# 1) Guest Configuration 확장 미설치 VM 목록 조회
mapfile -t VM_IDS < <(az policy state list --subscription "$SUB_ID" \\
  --filter "policyDefinitionName eq '${pid}' and complianceState eq 'NonCompliant'" \\
  --query "[].resourceId" -o tsv | sort -u)
TOTAL=\${#VM_IDS[@]}
echo "비준수 대상 VM: \${TOTAL}대"
[ "$TOTAL" -eq 0 ] && exit 0

# 2) 관리 ID 부여 및 OS별 Guest Configuration 확장 일괄 설치
IDX=0
for VM_ID in "\${VM_IDS[@]}"; do
  IDX=$((IDX + 1))
  [ "$LIMIT" -gt 0 ] && [ "$IDX" -gt "$LIMIT" ] && break
  OS_TYPE=$(az vm show --ids "$VM_ID" --query "storageProfile.osDisk.osType" -o tsv)
  EXT_NAME="ConfigurationforLinux"
  [ "$OS_TYPE" = "Windows" ] && EXT_NAME="ConfigurationforWindows"
  echo "[\${IDX}/\${TOTAL}] \${EXT_NAME} 설치 중: \${VM_ID}"
  az vm identity assign --ids "$VM_ID" --only-show-errors >/dev/null
  az vm extension set --ids "$VM_ID" \\
    --publisher Microsoft.GuestConfiguration \\
    --name "$EXT_NAME" \\
    --enable-auto-upgrade true --only-show-errors >/dev/null
done

# 3) 정책 준수 상태 재평가 트리거
az policy state trigger-scan --subscription "$SUB_ID" --no-wait`,
            terraformHcl: `resource "azurerm_virtual_machine_extension" "guest_config" {
  for_each                   = toset(var.noncompliant_vm_ids)
  name                       = "ConfigurationforLinux"
  virtual_machine_id         = each.value
  publisher                  = "Microsoft.GuestConfiguration"
  type                       = "ConfigurationforLinux"
  type_handler_version       = "1.26"
  auto_upgrade_minor_version = true
  automatic_upgrade_enabled  = true
}`,
          },
          "630c64f9-8b6b-4c64-b511-6544ceff6fd6": {
            title: `Azure Policy · ${policyKo} 일괄 조치 (공개키 검증 가드 + sshd 강화)`,
            actionType: "governance.policy.batch_linux_ssh_key_only",
            riskClass: "A3 · 원격 접속 인증 변경 (승인 필수 · 잠김 방지 가드 포함)",
            rollback: "대상 VM에서 /etc/ssh/sshd_config.d/99-fdai-ssh-key-only.conf 삭제 후 sshd 재로드",
            stopCondition: "SSH 공개키 미등록 VM은 자동 건너뜀(Lockout 방지) · sshd 구문 오류 시 변경 중단",
            before: [
              `- policyDefinitionName = ${pid} (${policyKo})`,
              `- complianceState = NonCompliant (${cnt} Linux VMs · SSH 비밀번호 인증 허용 또는 Guest Config 미구성)`,
            ],
            after: [
              `+ 1) authorized_keys 존재 여부 사전 검증 후(잠김 방지) PasswordAuthentication no 일괄 적용`,
              `+ 2) Guest Configuration 확장 및 LinuxNoPasswordForSSH 기준선 할당`,
              `+ 3) 정책 준수 재평가 트리거`,
            ],
            cliCmd: `set -euo pipefail
SUB_ID="${subId}"
LIMIT=0   # 0=전체 일괄 조치, 시범 1대만 먼저 검증하려면 LIMIT=1 로 변경

# 1) 비준수 Linux VM 목록 조회
mapfile -t VM_IDS < <(az policy state list --subscription "$SUB_ID" \\
  --filter "policyDefinitionName eq '${pid}' and complianceState eq 'NonCompliant'" \\
  --query "[].resourceId" -o tsv | sort -u)
TOTAL=\${#VM_IDS[@]}
echo "비준수 대상 Linux VM: \${TOTAL}대"
[ "$TOTAL" -eq 0 ] && exit 0

# 2) 공개키 사전 검증(잠김 방지) 후 sshd 비밀번호 인증 비활성화 + Guest Config 할당
IDX=0
for VM_ID in "\${VM_IDS[@]}"; do
  IDX=$((IDX + 1))
  [ "$LIMIT" -gt 0 ] && [ "$IDX" -gt "$LIMIT" ] && break
  echo "[\${IDX}/\${TOTAL}] SSH 키 인증 강제 적용 중: \${VM_ID}"
  az vm identity assign --ids "$VM_ID" --only-show-errors >/dev/null
  az vm extension set --ids "$VM_ID" \\
    --publisher Microsoft.GuestConfiguration --name ConfigurationforLinux \\
    --enable-auto-upgrade true --only-show-errors >/dev/null
  az vm run-command invoke --ids "$VM_ID" --command-id RunShellScript --scripts '
    if ! find /home /root -maxdepth 3 -path "*/.ssh/authorized_keys" -size +0c 2>/dev/null | grep -q .; then
      echo "SKIP: authorized_keys 없음 (원격 잠김 방지를 위해 변경 건너뜀)"
      exit 0
    fi
    mkdir -p /etc/ssh/sshd_config.d
    printf "PasswordAuthentication no\nChallengeResponseAuthentication no\n" > /etc/ssh/sshd_config.d/99-fdai-ssh-key-only.conf
    sshd -t && (systemctl reload sshd || systemctl reload ssh)
    echo "APPLIED: PasswordAuthentication no"
  ' --query "value[0].message" -o tsv
  LOC=$(az vm show --ids "$VM_ID" --query "location" -o tsv)
  az rest --method PUT \\
    --uri "https://management.azure.com\${VM_ID}/providers/Microsoft.GuestConfiguration/guestConfigurationAssignments/LinuxNoPasswordForSSH?api-version=2024-04-05" \\
    --body "{\\"location\\":\\"\${LOC}\\",\\"properties\\":{\\"guestConfiguration\\":{\\"name\\":\\"LinuxNoPasswordForSSH\\",\\"version\\":\\"1.*\\",\\"assignmentType\\":\\"Audit\\"}}}" \\
    --only-show-errors >/dev/null
done

# 3) 정책 준수 상태 재평가 트리거
az policy state trigger-scan --subscription "$SUB_ID" --no-wait`,
            terraformHcl: `resource "azurerm_linux_virtual_machine" "ssh_key_enforced" {
  for_each                        = var.linux_vms
  name                            = each.key
  resource_group_name             = each.value.resource_group_name
  disable_password_authentication = true
}

resource "azurerm_policy_virtual_machine_configuration_assignment" "ssh_key_only" {
  for_each           = toset(var.noncompliant_linux_vm_ids)
  name               = "LinuxNoPasswordForSSH"
  location           = var.location
  virtual_machine_id = each.value
  configuration {
    assignment_type = "Audit"
    version         = "1.*"
  }
}`,
          },
          "fc4d8e41-e223-45ea-9bf5-eada37891d87": {
            title: `Azure Policy · ${policyKo} 일괄 조치 (구독 기능 등록 + VM 배치 재할당)`,
            actionType: "governance.policy.batch_encryption_at_host",
            riskClass: "A3 · 대량 VM 재할당 필요 (승인 필수 · 유지보수 창 권장)",
            rollback: "대상 VM 할당 해제 후 --set securityProfile.encryptionAtHost=false 적용 및 재시작",
            stopCondition: "VM 재시작 실패 또는 미지원 VM SKU 감지 시 해당 VM 중단 후 원인 확인",
            before: [
              `- policyDefinitionName = ${pid} (${policyKo})`,
              `- complianceState = NonCompliant (${cnt} VMs · securityProfile.encryptionAtHost != true)`,
            ],
            after: [
              `+ 1) 구독 Microsoft.Compute/EncryptionAtHost 기능 등록 확인`,
              `+ 2) 비준수 VM 순차 할당 해제 -> encryptionAtHost=true -> 재시작 일괄 적용`,
              `+ 3) 정책 준수 재평가 트리거`,
            ],
            cliCmd: `set -euo pipefail
SUB_ID="${subId}"
LIMIT=0   # 0=전체 일괄 조치, 시범 1대만 먼저 검증하려면 LIMIT=1 로 변경

# 1) 구독 EncryptionAtHost 기능 등록 확인 및 활성화
STATE=$(az feature show --subscription "$SUB_ID" --namespace Microsoft.Compute --name EncryptionAtHost --query "properties.state" -o tsv)
if [ "$STATE" != "Registered" ]; then
  az feature register --subscription "$SUB_ID" --namespace Microsoft.Compute --name EncryptionAtHost
  az provider register --subscription "$SUB_ID" --namespace Microsoft.Compute
  echo "EncryptionAtHost 기능 등록 진행 중(현재: \${STATE}). Registered 완료 후 2단계를 실행하세요."
  exit 0
fi

# 2) 비준수 VM 순차 일괄 조치 (유지보수 창 권장 · 할당 해제 -> 암호화 활성화 -> 재시작)
mapfile -t VM_IDS < <(az policy state list --subscription "$SUB_ID" \\
  --filter "policyDefinitionName eq '${pid}' and complianceState eq 'NonCompliant'" \\
  --query "[].resourceId" -o tsv | sort -u)
TOTAL=\${#VM_IDS[@]}
echo "비준수 대상 VM: \${TOTAL}대"
IDX=0
for VM_ID in "\${VM_IDS[@]}"; do
  IDX=$((IDX + 1))
  [ "$LIMIT" -gt 0 ] && [ "$IDX" -gt "$LIMIT" ] && break
  CUR=$(az vm show --ids "$VM_ID" --query "securityProfile.encryptionAtHost" -o tsv || true)
  [ "$CUR" = "true" ] && { echo "[\${IDX}/\${TOTAL}] 이미 적용됨: \${VM_ID}"; continue; }
  echo "[\${IDX}/\${TOTAL}] EncryptionAtHost 적용 중 (재할당 발생): \${VM_ID}"
  az vm deallocate --ids "$VM_ID"
  az vm update --ids "$VM_ID" --set securityProfile.encryptionAtHost=true --only-show-errors >/dev/null
  az vm start --ids "$VM_ID"
done

# 3) 정책 준수 상태 재평가 트리거
az policy state trigger-scan --subscription "$SUB_ID" --no-wait`,
            terraformHcl: `resource "azurerm_linux_virtual_machine" "encrypted_host" {
  for_each                   = var.noncompliant_vms
  name                       = each.key
  resource_group_name        = each.value.resource_group_name
  encryption_at_host_enabled = true
}`,
          },
          "ca88aadc-6e2b-416c-9de2-5a0f01d1693f": {
            title: `Azure Policy · ${policyKo} 일괄 조치 (EncryptionAtHost + Guest Config 검증)`,
            actionType: "governance.policy.batch_linux_disk_encryption",
            riskClass: "A3 · 대량 VM 재할당 필요 (승인 필수 · 유지보수 창 권장)",
            rollback: "대상 VM 할당 해제 후 securityProfile.encryptionAtHost=false 원복 및 재시작",
            stopCondition: "VM 재시작 실패 또는 미지원 SKU 발생 시 즉시 중단",
            before: [
              `- policyDefinitionName = ${pid} (${policyKo})`,
              `- complianceState = NonCompliant (${cnt} Linux VMs · 암호화 미적용 또는 Guest Config 확장 누락)`,
            ],
            after: [
              `+ 1) 비준수 Linux VM 순차 EncryptionAtHost 활성화`,
              `+ 2) 관리 ID + ConfigurationforLinux 확장 + AzureLinuxVMEncryptionCompliance 할당`,
              `+ 3) 정책 준수 재평가 트리거`,
            ],
            cliCmd: `set -euo pipefail
SUB_ID="${subId}"
LIMIT=0   # 0=전체 일괄 조치, 시범 1대만 먼저 검증하려면 LIMIT=1 로 변경

# 1) 구독 EncryptionAtHost 기능 등록 확인
STATE=$(az feature show --subscription "$SUB_ID" --namespace Microsoft.Compute --name EncryptionAtHost --query "properties.state" -o tsv)
if [ "$STATE" != "Registered" ]; then
  az feature register --subscription "$SUB_ID" --namespace Microsoft.Compute --name EncryptionAtHost
  az provider register --subscription "$SUB_ID" --namespace Microsoft.Compute
  echo "EncryptionAtHost 기능 등록 진행 중(현재: \${STATE}). Registered 완료 후 다시 실행하세요."
  exit 0
fi

# 2) 비준수 Linux VM 일괄 EncryptionAtHost 활성화 + Guest Config 암호화 준수 할당
mapfile -t VM_IDS < <(az policy state list --subscription "$SUB_ID" \\
  --filter "policyDefinitionName eq '${pid}' and complianceState eq 'NonCompliant'" \\
  --query "[].resourceId" -o tsv | sort -u)
TOTAL=\${#VM_IDS[@]}
echo "비준수 대상 Linux VM: \${TOTAL}대"
IDX=0
for VM_ID in "\${VM_IDS[@]}"; do
  IDX=$((IDX + 1))
  [ "$LIMIT" -gt 0 ] && [ "$IDX" -gt "$LIMIT" ] && break
  echo "[\${IDX}/\${TOTAL}] 조치 중: \${VM_ID}"
  CUR=$(az vm show --ids "$VM_ID" --query "securityProfile.encryptionAtHost" -o tsv || true)
  if [ "$CUR" != "true" ]; then
    az vm deallocate --ids "$VM_ID"
    az vm update --ids "$VM_ID" --set securityProfile.encryptionAtHost=true --only-show-errors >/dev/null
    az vm start --ids "$VM_ID"
  fi
  az vm identity assign --ids "$VM_ID" --only-show-errors >/dev/null
  az vm extension set --ids "$VM_ID" \\
    --publisher Microsoft.GuestConfiguration --name ConfigurationforLinux \\
    --enable-auto-upgrade true --only-show-errors >/dev/null
  LOC=$(az vm show --ids "$VM_ID" --query "location" -o tsv)
  az rest --method PUT \\
    --uri "https://management.azure.com\${VM_ID}/providers/Microsoft.GuestConfiguration/guestConfigurationAssignments/AzureLinuxVMEncryptionCompliance?api-version=2024-04-05" \\
    --body "{\\"location\\":\\"\${LOC}\\",\\"properties\\":{\\"guestConfiguration\\":{\\"name\\":\\"AzureLinuxVMEncryptionCompliance\\",\\"version\\":\\"1.*\\",\\"assignmentType\\":\\"Audit\\"}}}" \\
    --only-show-errors >/dev/null
done

# 3) 정책 준수 상태 재평가 트리거
az policy state trigger-scan --subscription "$SUB_ID" --no-wait`,
            terraformHcl: `resource "azurerm_linux_virtual_machine" "disk_encrypted" {
  for_each                   = var.noncompliant_linux_vms
  name                       = each.key
  resource_group_name        = each.value.resource_group_name
  encryption_at_host_enabled = true
}

resource "azurerm_policy_virtual_machine_configuration_assignment" "encryption_compliance" {
  for_each           = toset(var.noncompliant_linux_vm_ids)
  name               = "AzureLinuxVMEncryptionCompliance"
  location           = var.location
  virtual_machine_id = each.value
  configuration {
    assignment_type = "Audit"
    version         = "1.*"
  }
}`,
          },
          "013e242c-8828-4970-87b3-ab247555486d": {
            title: `Azure Policy · ${policyKo} 일괄 조치 (리전별 Vault 자동 확보 + 백업 등록)`,
            actionType: "governance.policy.batch_vm_backup",
            riskClass: "A2 · 백업 보호 일괄 등록 (무중단 · 과금 발생)",
            rollback: "az backup protection disable --backup-management-type AzureIaasVM --delete-backup-data false",
            stopCondition: "Vault 생성 실패 또는 백업 정책 연결 오류 시 즉시 중단",
            before: [
              `- policyDefinitionName = ${pid} (${policyKo})`,
              `- complianceState = NonCompliant (${cnt} VMs · Azure Backup 미등록)`,
            ],
            after: [
              `+ 1) 비준수 VM 리전별 기존 Recovery Services Vault 재사용 (미존재 시 리전 Vault 자동 생성)`,
              `+ 2) DefaultPolicy 백업 정책으로 대상 VM 일괄 보호 활성화`,
              `+ 3) 정책 준수 재평가 트리거`,
            ],
            cliCmd: `set -euo pipefail
SUB_ID="${subId}"
LIMIT=0   # 0=전체 일괄 조치, 시범 1대만 먼저 검증하려면 LIMIT=1 로 변경

# 1) 백업 미등록 VM 목록 조회
mapfile -t VM_IDS < <(az policy state list --subscription "$SUB_ID" \\
  --filter "policyDefinitionName eq '${pid}' and complianceState eq 'NonCompliant'" \\
  --query "[].resourceId" -o tsv | sort -u)
TOTAL=\${#VM_IDS[@]}
echo "백업 미등록 VM: \${TOTAL}대"
[ "$TOTAL" -eq 0 ] && exit 0

# 2) VM 리전별 Recovery Services Vault 확보 후 DefaultPolicy 백업 일괄 등록
IDX=0
for VM_ID in "\${VM_IDS[@]}"; do
  IDX=$((IDX + 1))
  [ "$LIMIT" -gt 0 ] && [ "$IDX" -gt "$LIMIT" ] && break
  LOC=$(az vm show --ids "$VM_ID" --query "location" -o tsv)
  VAULT_INFO=$(az backup vault list --subscription "$SUB_ID" --query "[?location=='\${LOC}'] | [0].[resourceGroup, name]" -o tsv || true)
  if [ -z "$VAULT_INFO" ]; then
    VAULT_RG="rg-fdai-backup-\${LOC}"
    VAULT_NAME="rsv-fdai-backup-\${LOC}"
    az group create --subscription "$SUB_ID" -n "$VAULT_RG" -l "$LOC" --only-show-errors >/dev/null
    az backup vault create --subscription "$SUB_ID" -g "$VAULT_RG" -n "$VAULT_NAME" -l "$LOC" --only-show-errors >/dev/null
  else
    read -r VAULT_RG VAULT_NAME <<< "$VAULT_INFO"
  fi
  echo "[\${IDX}/\${TOTAL}] 백업 등록 (\${VAULT_NAME}): \${VM_ID}"
  az backup protection enable-for-vm --subscription "$SUB_ID" \\
    -g "$VAULT_RG" -v "$VAULT_NAME" \\
    --vm "$VM_ID" --policy-name "DefaultPolicy" --only-show-errors >/dev/null
done

# 3) 정책 준수 상태 재평가 트리거
az policy state trigger-scan --subscription "$SUB_ID" --no-wait`,
            terraformHcl: `resource "azurerm_recovery_services_vault" "fdai_backup" {
  name                = "rsv-fdai-backup-\${var.location}"
  location            = var.location
  resource_group_name = var.backup_resource_group_name
  sku                 = "Standard"
}

resource "azurerm_backup_protected_vm" "vm_backup" {
  for_each            = toset(var.noncompliant_vm_ids)
  resource_group_name = azurerm_recovery_services_vault.fdai_backup.resource_group_name
  recovery_vault_name = azurerm_recovery_services_vault.fdai_backup.name
  source_vm_id        = each.value
  backup_policy_id    = "\${azurerm_recovery_services_vault.fdai_backup.id}/backupPolicies/DefaultPolicy"
}`,
          },
          "f85bf3e0-d513-442e-89c3-1784ad63382b": {
            title: `Azure Policy · ${policyKo} 일괄 조치 (Critical·Security 패치 일괄 설치)`,
            actionType: "governance.policy.batch_vm_security_patches",
            riskClass: "A3 · OS 보안 패치 및 조건부 재부팅 (승인 필수 · 유지보수 창 권장)",
            rollback: "패치 적용 직전 OS 디스크 스냅샷 복원 또는 패키지 버전 롤백",
            stopCondition: "실행 중이 아닌(Deallocated) VM은 자동 건너뜀 · 패치 실패율 5% 초과 시 중단",
            before: [
              `- policyDefinitionName = ${pid} (${policyKo})`,
              `- complianceState = NonCompliant (${cnt} VMs · 보안 업데이트 미적용)`,
            ],
            after: [
              `+ 1) 실행 중(VM running)인 비준수 VM에 Critical·Security 보안 패치 일괄 트리거`,
              `+ 2) 플랫폼 자동 패치 평가(AutomaticByPlatform) 활성화`,
              `+ 3) 정책 준수 재평가 트리거`,
            ],
            cliCmd: `set -euo pipefail
SUB_ID="${subId}"
LIMIT=0   # 0=전체 일괄 조치, 시범 1대만 먼저 검증하려면 LIMIT=1 로 변경

# 1) 보안 업데이트 미준수 VM 목록 조회
mapfile -t VM_IDS < <(az policy state list --subscription "$SUB_ID" \\
  --filter "policyDefinitionName eq '${pid}' and complianceState eq 'NonCompliant'" \\
  --query "[].resourceId" -o tsv | sort -u)
TOTAL=\${#VM_IDS[@]}
echo "보안 업데이트 대상 VM: \${TOTAL}대"
[ "$TOTAL" -eq 0 ] && exit 0

# 2) 실행 중인 VM에 Critical·Security 패치 일괄 설치 (--no-wait 비동기 트리거)
IDX=0
for VM_ID in "\${VM_IDS[@]}"; do
  IDX=$((IDX + 1))
  [ "$LIMIT" -gt 0 ] && [ "$IDX" -gt "$LIMIT" ] && break
  POWER=$(az vm show --ids "$VM_ID" -d --query "powerState" -o tsv || true)
  if [ "$POWER" != "VM running" ]; then
    echo "[\${IDX}/\${TOTAL}] 건너뜀(\${POWER:-unknown}): \${VM_ID}"
    continue
  fi
  echo "[\${IDX}/\${TOTAL}] Critical·Security 패치 설치 요청: \${VM_ID}"
  az vm install-patches --ids "$VM_ID" \\
    --classifications-to-include-linux Critical Security \\
    --maximum-duration PT2H \\
    --reboot-setting IfRequired --no-wait
done

# 3) 정책 준수 상태 재평가 트리거
az policy state trigger-scan --subscription "$SUB_ID" --no-wait`,
            terraformHcl: `resource "azurerm_linux_virtual_machine" "auto_patched" {
  for_each              = var.noncompliant_linux_vms
  name                  = each.key
  resource_group_name   = each.value.resource_group_name
  patch_assessment_mode = "AutomaticByPlatform"
  patch_mode            = "AutomaticByPlatform"
}`,
          },
          "501541f7-f7e7-4cd6-868c-4190fdad3ac9": {
            title: `Azure Policy · ${policyKo} 구독 일괄 조치 (Defender for Servers P2 + VA 활성화)`,
            actionType: "governance.policy.enable_vm_vulnerability_assessment",
            riskClass: "A2 · 구독 단위 보안 평가 일괄 활성화 (무중단 · 과금 발생)",
            rollback: `az security pricing create --subscription "${subId}" --name VirtualMachines --tier Free`,
            stopCondition: "구독 권한 부족 또는 Defender 과금 한도 초과 시 즉시 중단",
            before: [
              `- policyDefinitionName = ${pid} (${policyKo})`,
              `- complianceState = NonCompliant (${cnt} VMs · 사유: NotFound - 취약점 평가 솔루션 미활성화)`,
            ],
            after: [
              `+ 1) Defender for Servers P2 + AgentlessVmScanning + MdeDesignatedSubscription 구독 일괄 활성화`,
              `+ 2) 전 VM 자동 취약점 평가(MDVM) 개시 및 정책 재평가 트리거`,
            ],
            cliCmd: `set -euo pipefail
SUB_ID="${subId}"

# 1) 구독 단위 Defender for Servers P2 + 에이전트리스/MDE 취약점 평가 일괄 활성화 (대상 VM ${cnt}대 전체 적용)
az security pricing create --subscription "$SUB_ID" \\
  --name VirtualMachines --tier Standard --subplan P2 \\
  --extensions name=AgentlessVmScanning isEnabled=True \\
  --extensions name=MdeDesignatedSubscription isEnabled=True

# 2) 적용 상태 확인 및 정책 준수 재평가 트리거
az security pricing show --subscription "$SUB_ID" --name VirtualMachines \\
  --query "{name:name, tier:pricingTier, subPlan:subPlan, extensions:extensions}" -o json
az policy state trigger-scan --subscription "$SUB_ID" --no-wait`,
            terraformHcl: `resource "azurerm_security_center_subscription_pricing" "vm_va" {
  tier          = "Standard"
  resource_type = "VirtualMachines"
  subplan       = "P2"

  extension {
    name = "AgentlessVmScanning"
  }
  extension {
    name = "MdeDesignatedSubscription"
  }
}`,
          },
          "090c7b07-b4ed-4561-ad20-e9075f3ccaff": {
            title: `Azure Policy · ${policyKo} 구독 일괄 조치 (Defender for Containers + ACR 취약점 점검)`,
            actionType: "governance.policy.enable_acr_vulnerability_scanning",
            riskClass: "A2 · 구독 단위 ACR 이미지 스캔 활성화 (무중단 · 과금 발생)",
            rollback: `az security pricing create --subscription "${subId}" --name Containers --tier Free`,
            stopCondition: "구독 권한 부족 또는 과금 한도 초과 시 즉시 중단",
            before: [
              `- policyDefinitionName = ${pid} (${policyKo})`,
              `- complianceState = NonCompliant (${cnt} ACR · 사유: AssessmentNotFound - Defender 이미지 스캔 미활성화)`,
            ],
            after: [
              `+ 1) Defender for Containers 활성화로 구독 내 전체 ACR(${cnt}개) 취약점 자동 스캔 개시`,
              `+ 2) 탐지된 CVE 이미지 목록 확인 후 베이스 이미지 재빌드 및 정책 재평가`,
            ],
            cliCmd: `set -euo pipefail
SUB_ID="${subId}"

# 1) Defender for Containers 활성화 - 구독 내 비준수 ACR ${cnt}개 전체 취약점 평가 자동 개시
az security pricing create --subscription "$SUB_ID" \\
  --name Containers --tier Standard

# 2) 탐지된 ACR 컨테이너 이미지 취약점 세부 항목 확인 (CVE 패치·재빌드 대상)
az security sub-assessment list --subscription "$SUB_ID" \\
  --assessment-name "c0b7cfc6-3172-465a-b378-53c7ff2cc0d5" \\
  --query "[?status.code=='Unhealthy'].{title:displayName, severity:status.severity, resource:id}" -o table || true

# 3) 정책 준수 상태 재평가 트리거
az policy state trigger-scan --subscription "$SUB_ID" --no-wait`,
            terraformHcl: `resource "azurerm_security_center_subscription_pricing" "containers" {
  tier          = "Standard"
  resource_type = "Containers"
}`,
          },
          "3ac7c827-eea2-4bde-acc7-9568cd320efa": {
            title: `Azure Policy · ${policyKo} 구독 일괄 조치 (에이전트리스 시크릿 스캔 활성화 + 탐지 조회)`,
            actionType: "governance.policy.enable_vm_secret_scanning",
            riskClass: "A2 · 구독 단위 시크릿 스캔 일괄 활성화 (무중단 · 과금 발생)",
            rollback: `az security pricing create --subscription "${subId}" --name CloudPosture --tier Free`,
            stopCondition: "노출 시크릿 탐지 시 즉시 회전·Key Vault 이관 진행",
            before: [
              `- policyDefinitionName = ${pid} (${policyKo})`,
              `- complianceState = NonCompliant (${cnt} VMs · 사유: NotFound - 시크릿 스캔 미활성화)`,
            ],
            after: [
              `+ 1) Defender for Servers P2(AgentlessVmScanning) + Defender CSPM 활성화로 전체 VM 시크릿 스캔 개시`,
              `+ 2) 탐지된 평문 시크릿 목록 조회 후 Key Vault 이전·회전 및 정책 재평가`,
            ],
            cliCmd: `set -euo pipefail
SUB_ID="${subId}"

# 1) 구독 전체 VM 대상 에이전트리스 시크릿 스캔 일괄 활성화
az security pricing create --subscription "$SUB_ID" \\
  --name VirtualMachines --tier Standard --subplan P2 \\
  --extensions name=AgentlessVmScanning isEnabled=True
az security pricing create --subscription "$SUB_ID" \\
  --name CloudPosture --tier Standard

# 2) 탐지된 시크릿 노출 항목 확인 (발견 시 즉시 회전 후 Key Vault로 이전)
az security sub-assessment list --subscription "$SUB_ID" \\
  --assessment-name "17618b1a-ed14-49bb-b37f-9f8ba967be8b" \\
  --query "[?status.code=='Unhealthy'].{title:displayName, severity:status.severity, id:id}" -o table || true

# 3) 정책 준수 상태 재평가 트리거
az policy state trigger-scan --subscription "$SUB_ID" --no-wait`,
            terraformHcl: `resource "azurerm_security_center_subscription_pricing" "vm_secret_scan" {
  tier          = "Standard"
  resource_type = "VirtualMachines"
  subplan       = "P2"
  extension {
    name = "AgentlessVmScanning"
  }
}

resource "azurerm_security_center_subscription_pricing" "cspm_secret_scan" {
  tier          = "Standard"
  resource_type = "CloudPosture"
}`,
          },
          "6ba6d016-e7c3-4842-b8f2-4992ebc0d72d": {
            title: `Azure Policy · ${policyKo} 구독 일괄 조치 (Defender for SQL on Machines 활성화)`,
            actionType: "governance.policy.enable_sql_vm_vulnerability_assessment",
            riskClass: "A2 · 구독 단위 SQL VM 취약점 평가 일괄 활성화 (무중단 · 과금 발생)",
            rollback: `az security pricing create --subscription "${subId}" --name SqlServerVirtualMachines --tier Free`,
            stopCondition: "구독 권한 부족 또는 과금 한도 초과 시 즉시 중단",
            before: [
              `- policyDefinitionName = ${pid} (${policyKo})`,
              `- complianceState = NonCompliant (${cnt} VMs · 사유: NotFound - SqlServerVirtualMachines 플랜 미활성화)`,
            ],
            after: [
              `+ 1) Defender for SQL Servers on Machines(SqlServerVirtualMachines) 구독 일괄 활성화`,
              `+ 2) SQL 취약점 평가(VA) 탐지 결과 조회 및 정책 재평가 트리거`,
            ],
            cliCmd: `set -euo pipefail
SUB_ID="${subId}"

# 1) 구독 단위 Defender for SQL Servers on Machines 일괄 활성화 (VM 내 SQL Server 취약점 평가)
az security pricing create --subscription "$SUB_ID" \\
  --name SqlServerVirtualMachines --tier Standard

# 2) 탐지된 SQL Server 취약점 평가(VA) 세부 항목 조회
az security sub-assessment list --subscription "$SUB_ID" \\
  --assessment-name "f97aa83c-9b63-4f9a-99f6-b22c4398f936" \\
  --query "[?status.code=='Unhealthy'].{title:displayName, severity:status.severity, id:id}" -o table || true

# 3) 정책 준수 상태 재평가 트리거
az policy state trigger-scan --subscription "$SUB_ID" --no-wait`,
            terraformHcl: `resource "azurerm_security_center_subscription_pricing" "sql_on_machines" {
  tier          = "Standard"
  resource_type = "SqlServerVirtualMachines"
}`,
          },
          "13a6c84f-49a5-410a-b5df-5b880c3fe009": {
            title: `Azure Policy · ${policyKo} 일괄 조치 (Gen2 VM Trusted Launch 업그레이드)`,
            actionType: "governance.policy.batch_trusted_launch",
            riskClass: "A3 · VM 재할당 및 부팅 보안 전환 (승인 필수 · 유지보수 창 권장)",
            rollback: "Trusted Launch 전환은 보안 부팅/vTPM을 활성화하며 기존 OS 스냅샷으로 복원 가능",
            stopCondition: "Gen1 VM은 인플레이스 전환 불가하므로 자동 건너뜀 · 재시작 오류 시 즉시 중단",
            before: [
              `- policyDefinitionName = ${pid} (${policyKo})`,
              `- complianceState = NonCompliant (${cnt} Linux VMs · 서명된 신뢰 부팅 미검증/미구성)`,
            ],
            after: [
              `+ 1) Gen2(V2) 비준수 Linux VM 순차 Trusted Launch(Secure Boot + vTPM) 일괄 활성화`,
              `+ 2) Gen1(V1) VM은 안전하게 건너뛰고 재생성 필요 목록으로 리포트`,
              `+ 3) 정책 준수 재평가 트리거`,
            ],
            cliCmd: `set -euo pipefail
SUB_ID="${subId}"
LIMIT=0   # 0=전체 일괄 조치, 시범 1대만 먼저 검증하려면 LIMIT=1 로 변경

# 1) 비준수 Linux VM 목록 조회
mapfile -t VM_IDS < <(az policy state list --subscription "$SUB_ID" \\
  --filter "policyDefinitionName eq '${pid}' and complianceState eq 'NonCompliant'" \\
  --query "[].resourceId" -o tsv | sort -u)
TOTAL=\${#VM_IDS[@]}
echo "비준수 대상 VM: \${TOTAL}대"
[ "$TOTAL" -eq 0 ] && exit 0

# 2) Gen2 VM만 선별해 Trusted Launch (Secure Boot + vTPM) 일괄 전환 (Gen1은 인플레이스 미지원으로 건너뜀)
IDX=0
for VM_ID in "\${VM_IDS[@]}"; do
  IDX=$((IDX + 1))
  [ "$LIMIT" -gt 0 ] && [ "$IDX" -gt "$LIMIT" ] && break
  GEN=$(az vm show --ids "$VM_ID" -d --query "instanceView.hyperVGeneration" -o tsv || true)
  if [ "$GEN" != "V2" ]; then
    echo "[\${IDX}/\${TOTAL}] 건너뜀(Gen=\${GEN:-unknown}, Gen2 이미지로 재생성 필요): \${VM_ID}"
    continue
  fi
  echo "[\${IDX}/\${TOTAL}] Trusted Launch 활성화 중 (재할당 발생): \${VM_ID}"
  az vm deallocate --ids "$VM_ID"
  az vm update --ids "$VM_ID" --security-type TrustedLaunch --enable-secure-boot true --enable-vtpm true --only-show-errors >/dev/null
  az vm start --ids "$VM_ID"
done

# 3) 정책 준수 상태 재평가 트리거
az policy state trigger-scan --subscription "$SUB_ID" --no-wait`,
            terraformHcl: `resource "azurerm_linux_virtual_machine" "trusted_launch" {
  for_each            = var.noncompliant_gen2_vms
  name                = each.key
  resource_group_name = each.value.resource_group_name
  secure_boot_enabled = true
  vtpm_enabled        = true
}`,
          },
          "fc5e4038-4584-4632-8c85-c0448d374b2c": {
            title: `Azure Policy · ${policyKo} 일괄 조치 (비준수 VNet 서브넷 UDR 일괄 연결)`,
            actionType: "governance.policy.batch_firewall_udr",
            riskClass: "A3 · 네트워크 아웃바운드 라우팅 변경 (승인 필수 · 트래픽 단절 주의)",
            rollback: "az network vnet subnet update --ids <SUBNET_ID> --remove routeTable",
            stopCondition: "배포된 Azure Firewall이 없거나 예약 서브넷(AzureFirewallSubnet 등)인 경우 안전 중단/제외",
            before: [
              `- policyDefinitionName = ${pid} (${policyKo})`,
              `- complianceState = NonCompliant (${cnt} VNets · 인터넷 트래픽 Firewall 미경유)`,
            ],
            after: [
              `+ 1) 구독 내 배포된 Azure Firewall 프라이빗 IP 자동 조회 (미배포 시 안전 종료)`,
              `+ 2) 비준수 VNet별 Route Table(0.0.0.0/0 -> Firewall IP) 생성 및 워크로드 서브넷 일괄 연결`,
              `+ 3) 정책 준수 재평가 트리거`,
            ],
            cliCmd: `set -euo pipefail
SUB_ID="${subId}"
LIMIT=0   # 0=전체 일괄 조치, 시범 1개 VNet만 먼저 검증하려면 LIMIT=1 로 변경

# 1) 구독 내 배포된 Azure Firewall 프라이빗 IP 조회 (확장 설치 불필요)
FW_ID=$(az resource list --subscription "$SUB_ID" --resource-type "Microsoft.Network/azureFirewalls" --query "[0].id" -o tsv || true)
if [ -z "$FW_ID" ]; then
  echo "중단: 구독에 배포된 Azure Firewall이 없습니다. 먼저 허브 VNet에 Azure Firewall을 배포하거나, 개발/격리 VNet은 '상태, 담당자, 예외'로 예외 처리하세요."
  exit 1
fi
FW_IP=$(az resource show --ids "$FW_ID" --query "properties.ipConfigurations[0].properties.privateIPAddress" -o tsv)
echo "감지된 Azure Firewall IP: \${FW_IP}"

# 2) 비준수 VNet별 UDR(0.0.0.0/0 -> Firewall) 생성 및 워크로드 서브넷 일괄 연결
mapfile -t VNET_IDS < <(az policy state list --subscription "$SUB_ID" \\
  --filter "policyDefinitionName eq '${pid}' and complianceState eq 'NonCompliant'" \\
  --query "[].resourceId" -o tsv | sort -u)
IDX=0
for VNET_ID in "\${VNET_IDS[@]}"; do
  IDX=$((IDX + 1))
  [ "$LIMIT" -gt 0 ] && [ "$IDX" -gt "$LIMIT" ] && break
  read -r VNET_RG VNET_NAME VNET_LOC < <(az network vnet show --ids "$VNET_ID" --query "[resourceGroup, name, location]" -o tsv)
  RT_NAME="rt-fdai-fw-\${VNET_NAME}"
  echo "[\${IDX}/\${#VNET_IDS[@]}] UDR 적용 중: \${VNET_NAME} (\${VNET_RG})"
  RT_ID=$(az network route-table create --subscription "$SUB_ID" -g "$VNET_RG" -n "$RT_NAME" -l "$VNET_LOC" --query id -o tsv)
  az network route-table route create --subscription "$SUB_ID" -g "$VNET_RG" --route-table-name "$RT_NAME" \\
    -n "default-via-firewall" --address-prefix "0.0.0.0/0" --next-hop-type VirtualAppliance --next-hop-ip-address "$FW_IP" --only-show-errors >/dev/null
  mapfile -t SUBNET_IDS < <(az network vnet subnet list --subscription "$SUB_ID" -g "$VNET_RG" --vnet-name "$VNET_NAME" \\
    --query "[?name!='AzureFirewallSubnet' && name!='AzureFirewallManagementSubnet' && name!='GatewaySubnet' && name!='AzureBastionSubnet'].id" -o tsv)
  for SUBNET_ID in "\${SUBNET_IDS[@]}"; do
    az network vnet subnet update --ids "$SUBNET_ID" --route-table "$RT_ID" --only-show-errors >/dev/null
  done
done

# 3) 정책 준수 상태 재평가 트리거
az policy state trigger-scan --subscription "$SUB_ID" --no-wait`,
            terraformHcl: `resource "azurerm_route_table" "fw_udr" {
  name                = "rt-fdai-fw-\${var.vnet_name}"
  location            = var.location
  resource_group_name = var.resource_group_name

  route {
    name                   = "default-via-firewall"
    address_prefix         = "0.0.0.0/0"
    next_hop_type          = "VirtualAppliance"
    next_hop_ip_address    = var.azure_firewall_private_ip
  }
}

resource "azurerm_subnet_route_table_association" "workload_subnets" {
  for_each       = toset(var.noncompliant_subnet_ids)
  subnet_id      = each.value
  route_table_id = azurerm_route_table.fw_udr.id
}`,
          },
        };
        const spec = POLICY_SPEC[pid];
        if (spec) {
          return {
            title: spec.title,
            actionType: spec.actionType,
            riskClass: spec.riskClass,
            mode: "enforce",
            rollback: spec.rollback,
            stopCondition: spec.stopCondition,
            blastRadius: blast,
            before: spec.before,
            after: spec.after,
            cliCmd: spec.cliCmd,
            terraformHcl: spec.terraformHcl,
          };
        }
        return {
          title: `Azure Policy · ${policyKo} 비준수 대상 점검 및 재평가`,
          actionType: "governance.policy.inspect_and_remediate",
          inspectOnly: true,
          riskClass: "A3 · 대량 정책 점검·시정 (승인 필수)",
          mode: "enforce",
          rollback: "정책 할당은 Audit 기준 유지 · 리소스별 설정 변경 시 직전 구성 스냅샷 복원",
          stopCondition: "대상 리소스 점검 실패 또는 변경 오류율 5% 초과 시 즉시 중지",
          blastRadius: blast,
          before: [
            `- policyDefinitionName = ${pid} (${policyKo})`,
            `- complianceState = NonCompliant (${cnt} resources)`,
          ],
          after: [
            `+ 1) az policy state list로 실제 할당명(policyAssignmentName)·효과(effect)·비준수 리소스 목록 확인`,
            `+ 2) 비준수 리소스 구성 보정 후 az policy state trigger-scan으로 준수 재평가`,
          ],
          cliCmd: `# 1) 정책 정의(이름·기본 효과) 확인 - UUID는 policyDefinitionName\naz policy definition show --name "${pid}" \\\n  --query "{name:displayName, effect:parameters.effect.defaultValue, mode:mode}" -o table\n\n# 2) 현재 구독의 비준수 리소스 · 실제 정책 할당명(assignment) · 효과(effect) 조회\naz policy state list --subscription "${subId}" \\\n  --filter "policyDefinitionName eq '${pid}' and complianceState eq 'NonCompliant'" \\\n  --query "[].{resource:resourceId, assignment:policyAssignmentName, effect:policyDefinitionAction}" -o table\n\n# 3) 리소스 조치 완료 후 정책 준수 상태 재평가 트리거\naz policy state trigger-scan --subscription "${subId}" --no-wait`,
          terraformHcl: `# 정책 정의 ID: ${pid} (${policyKo})\n# Audit / AuditIfNotExists 정책은 대상 리소스 Terraform 구성을 준수 상태로 갱신한 뒤 재평가합니다.\nterraform plan -refresh-only`,
        };
      }

      // 2) Defender for Storage PLAN (match Microsoft Defender for Storage explicitly -
      //    do NOT match generic defender.assessment.* storage findings like secure-transfer/HTTPS!)
      const isDefenderPlanRule =
        ruleLow.startsWith("defender.assessment.microsoft-defender-") ||
        /microsoft defender (?:for|cspm)/i.test(rawTitleLow);
      if (isDefenderPlanRule && /storage/.test(rawTitleLow + " " + ruleLow)) {
        return {
          title: "스토리지용 Microsoft Defender 플랜 활성화 (V2 · 악성코드·민감정보 탐지)",
          actionType: "security.defender.enable_storage_plan",
          riskClass: "A2 · 표준 보안 강화 (승인 권장)",
          mode: "enforce",
          rollback: `az security pricing create --subscription "${subId}" --name StorageAccounts --tier Free (약 15초)`,
          stopCondition: "구독 정책 거부 또는 과금 한도 초과 시 즉시 중단",
          blastRadius: blast,
          before: ["- defender_pricing.StorageAccounts.tier = Free", "- malware_scanning = disabled", "- sensitive_data_discovery = disabled"],
          after: ["+ defender_pricing.StorageAccounts.tier = Standard (subplan = DefenderForStorageV2)", "+ OnUploadMalwareScanning = True", "+ SensitiveDataDiscovery = True"],
          cliCmd: `# 1) 현재 Defender for Storage 플랜 상태 확인 (읽기 전용)\naz security pricing show --subscription "${subId}" --name StorageAccounts --query "{name:name, tier:pricingTier, subPlan:subPlan, extensions:extensions}" -o json\n\n# 2) Defender for Storage V2 + 악성코드 검사·민감정보 탐지 확장 활성화\naz security pricing create --subscription "${subId}" \\\n  --name StorageAccounts --tier Standard --subplan DefenderForStorageV2 \\\n  --extensions name=OnUploadMalwareScanning isEnabled=True \\\n  --extensions name=SensitiveDataDiscovery isEnabled=True`,
          terraformHcl: `resource "azurerm_security_center_subscription_pricing" "storage" {\n  tier          = "Standard"\n  resource_type = "StorageAccounts"\n  subplan       = "DefenderForStorageV2"\n\n  extension {\n    name = "OnUploadMalwareScanning"\n  }\n  extension {\n    name = "SensitiveDataDiscovery"\n  }\n}`,
        };
      }

      // 3) Defender PLANS - IMPORTANT: only match actual Defender plan enablement rules
      //    (never generic defender.assessment.* like Key Vault secret expiration), and match
      //    open-source/relational/postgresql BEFORE generic /servers/ so PostgreSQL SQL Defender
      //    maps to OpenSourceRelationalDatabases instead of VirtualMachines.
      if (isDefenderPlanRule && /(open-source|relational|postgresql|\bsql\b|servers|key\s*vault|containers|app\s*service|resource\s*manager|cspm)/.test(rawTitleLow + " " + ruleLow)) {
        const svcMap = [
          [/open-source|relational|postgresql/, "OpenSourceRelationalDatabases", "오픈소스 관계형 DB용 Defender (OpenSourceRelationalDatabases)", ""],
          [/\bsql\b/, "SqlServers", "SQL용 Defender (SqlServers)", ""],
          [/key\s*vault/, "KeyVaults", "Key Vault용 Defender (KeyVaults)", ""],
          [/containers/, "Containers", "컨테이너용 Defender (Containers)", ""],
          [/app\s*service/, "AppServices", "App Service용 Defender (AppServices)", ""],
          [/resource\s*manager/, "Arm", "Resource Manager용 Defender (Arm)", ""],
          [/cspm/, "CloudPosture", "Defender CSPM (CloudPosture)", ""],
          [/servers/, "VirtualMachines", "서버용 Defender (VirtualMachines · P2)", "P2"],
        ];
        const hit = svcMap.find(([rx]) => rx.test(raw)) || [null, "CloudPosture", "Microsoft Defender 보호 플랜", ""];
        const planName = hit[1];
        const subplan = hit[3];
        const subplanFlag = subplan ? ` --subplan ${subplan}` : "";
        const extraPreCheck = /postgresql/.test(raw)
          ? `# 보호 대상 PostgreSQL 유연한 서버 확인 (읽기 전용)\naz postgres flexible-server list --subscription "${subId}" --query "[].{name:name, rg:resourceGroup, location:location, state:state}" -o table\n\n`
          : "";
        return {
          title: `${hit[2]} 활성화 (Standard)`,
          actionType: `security.defender.enable_${planName.toLowerCase()}`,
          riskClass: "A2 · 표준 보안 강화 (승인 권장)",
          mode: "enforce",
          rollback: `az security pricing create --subscription "${subId}" --name ${planName} --tier Free (약 15초)`,
          stopCondition: "구독 권한 부족 또는 정책 거부 시 즉시 중단",
          blastRadius: blast,
          before: [`- defender_pricing.${planName}.tier = Free`],
          after: [`+ defender_pricing.${planName}.tier = Standard${subplan ? ` (subplan = ${subplan})` : ""}`],
          cliCmd: `${extraPreCheck}# 1) 현재 플랜 상태 확인 (읽기 전용)\naz security pricing show --subscription "${subId}" --name ${planName} --query "{name:name, tier:pricingTier, subPlan:subPlan}" -o table\n\n# 2) Defender Standard 플랜 활성화\naz security pricing create --subscription "${subId}" --name ${planName} --tier Standard${subplanFlag}`,
          terraformHcl: `resource "azurerm_security_center_subscription_pricing" "${planName.toLowerCase()}" {\n  tier          = "Standard"\n  resource_type = "${planName}"${subplan ? `\n  subplan       = "${subplan}"` : ""}\n}`,
        };
      }

      // 4) Storage HTTPS-only - batch-remediate all non-NFS accounts while auto-skipping NFS FileStorage!
      if (/https-only|secure transfer to storage/.test(raw)) {
        const likelyNfs = /nfs/i.test(resLeaf);
        const isMulti = cnt > 1;
        const singleCmd = `set -euo pipefail
SUB_ID="${subId}"
# 1) 스토리지 유형(kind) 및 NFS 파일 공유 여부 확인 (NFS 계정은 자동 건너뜀)
KIND=$(az storage account show --subscription "$SUB_ID" -g "${rgName}" -n "${resLeaf}" --query "kind" -o tsv)
HAS_NFS=$(az storage share-rm list --subscription "$SUB_ID" -g "${rgName}" --storage-account "${resLeaf}" --query "[?enabledProtocols=='NFS'] | length(@)" -o tsv 2>/dev/null || echo 0)
if [ "$KIND" = "FileStorage" ] || [ "\${HAS_NFS:-0}" -gt 0 ]; then
  echo "SKIP: ${resLeaf} 는 NFS FileStorage 계정입니다. Azure 제약상 --https-only true 적용이 불가하므로 VNet/Private Endpoint 격리 + 기한부 예외로 관리하세요."
  exit 0
fi

# 2) 일반 스토리지 계정 HTTPS 전용 전송 및 TLS 1.2 적용
az storage account update --subscription "$SUB_ID" -g "${rgName}" -n "${resLeaf}" --https-only true --min-tls-version TLS1_2`;
        const batchCmd = `set -euo pipefail
SUB_ID="${subId}"

# 1) 구독 내 HTTPS 비활성화 스토리지 계정 일괄 조회 후, NFS(FileStorage)만 자동 제외하고 HTTPS 전용 일괄 적용
mapfile -t SA_ROWS < <(az storage account list --subscription "$SUB_ID" \\
  --query "[?enableHttpsTrafficOnly==\`false\`].[id, resourceGroup, name, kind]" -o tsv)
echo "HTTPS 비활성화 스토리지 계정: \${#SA_ROWS[@]}건"
for ROW in "\${SA_ROWS[@]}"; do
  read -r SA_ID SA_RG SA_NAME SA_KIND <<< "$ROW"
  HAS_NFS=$(az storage share-rm list --subscription "$SUB_ID" -g "$SA_RG" --storage-account "$SA_NAME" --query "[?enabledProtocols=='NFS'] | length(@)" -o tsv 2>/dev/null || echo 0)
  if [ "$SA_KIND" = "FileStorage" ] || [ "\${HAS_NFS:-0}" -gt 0 ]; then
    echo "SKIP (NFS FileStorage 보호): \${SA_NAME} - 프라이빗 네트워크 격리 + '상태, 담당자, 예외' 등록 권장"
    continue
  fi
  echo "APPLY (--https-only true): \${SA_NAME} (\${SA_RG})"
  az storage account update --ids "$SA_ID" --https-only true --min-tls-version TLS1_2 --only-show-errors >/dev/null
done`;
        return {
          title: isMulti
            ? `스토리지 계정(${cnt}건) NFS 자동 제외 후 HTTPS 전용 전송 일괄 활성화`
            : likelyNfs
              ? `스토리지 계정(${resLeaf}) NFS 공유 여부 확인 및 HTTPS/네트워크 격리 조치`
              : `스토리지 계정(${resLeaf}) HTTPS 전용 전송 활성화`,
          actionType: likelyNfs ? "storage.verify_nfs_or_enforce_https" : "storage.enforce_https_only",
          riskClass: (likelyNfs || isMulti) ? "A3 · NFS 호환성 자동 가드 포함 (승인 권장)" : "A2 · 보안 기준선 복구 (승인 권장)",
          mode: "enforce",
          rollback: `az storage account update --subscription "${subId}" -g "${rgName}" -n "${resLeaf}" --https-only false (약 10초)`,
          stopCondition: "NFS FileStorage 계정은 자동 건너뜀(마운트 보호 · 프라이빗 네트워크 격리 + 기한부 예외 적용)",
          blastRadius: blast,
          before: (likelyNfs || isMulti)
            ? [
                `- storage_account(${isMulti ? `${cnt}건` : resLeaf}).enable_https_traffic_only = false`,
                `- 주의: FileStorage(NFSv4.1) 공유 계정은 Azure 정책상 --https-only true 거부(SecureTransferRequiredNotAllowedWithNfs) -> 스크립트가 자동 판별해 안전 건너뜀`,
              ]
            : [`- storage_account(${resLeaf}).enable_https_traffic_only = false`],
          after: [
            `+ 1) 일반 Blob/SMB 스토리지 계정 전체에 --https-only true --min-tls-version TLS1_2 일괄 적용`,
            `+ 2) NFS FileStorage 계정은 자동 보호(건너뜀) 및 VNet/Private Endpoint 격리 + 기한부 예외 안내`,
          ],
          cliCmd: isMulti ? batchCmd : singleCmd,
          terraformHcl: `# 주의: kind == "FileStorage"이고 NFS 공유를 사용하는 경우 https_traffic_only_enabled = false 유지가 필수입니다(네트워크 격리 + 예외 적용).\nresource "azurerm_storage_account" "${safeTfId(resLeaf)}" {\n  name                       = "${resLeaf}"\n  resource_group_name        = "${rgName}"\n  https_traffic_only_enabled = true\n  min_tls_version            = "TLS1_2"\n}`,
        };
      }

      // 5) Storage Private Endpoint
      if (/private-endpoint/.test(raw)) {
        return {
          title: `스토리지 계정(${resLeaf}) 프라이빗 엔드포인트 연결 구성`,
          actionType: "network.storage.attach_private_endpoint",
          riskClass: "A3 · 네트워크 경계 변경 (승인 필수)",
          mode: "enforce",
          rollback: `az network private-endpoint delete --subscription "${subId}" -g "${rgName}" -n "pe-${resLeaf}-blob" (약 60초)`,
          stopCondition: "DNS 해석 실패 또는 앱 연결 오류 시 즉시 중단",
          blastRadius: blast,
          before: [`- storage_account(${resLeaf}).private_endpoints = []`],
          after: [`+ private_endpoint = pe-${resLeaf}-blob (VNet 서브넷 연결)`, `+ private_dns_zone = privatelink.blob.core.windows.net`],
          cliCmd: `set -euo pipefail
SUB_ID="${subId}"
SA_ID="${armId || `/subscriptions/${subId}/resourceGroups/${rgName}/providers/Microsoft.Storage/storageAccounts/${resLeaf}`}"

# 1) 스토리지 리전 자동 조회 및 동일 리전 VNet/서브넷 확인
LOC=$(az storage account show --ids "$SA_ID" --query "location" -o tsv)
echo "스토리지 리전: \${LOC} - 아래 VNet/서브넷 중 연결할 대상을 지정하세요:"
az network vnet list --subscription "$SUB_ID" --query "[?location=='\${LOC}'].{name:name, rg:resourceGroup, subnets:subnets[].name}" -o table

# 2) 프라이빗 엔드포인트 생성 (VNET_RG / VNET_NAME / PE_SUBNET 지정 후 실행)
VNET_NAME="<vnet-name>"
PE_SUBNET="<pe-subnet>"
az network private-endpoint create --subscription "$SUB_ID" -g "${rgName}" -l "$LOC" \\
  -n "pe-${resLeaf}-blob" --vnet-name "$VNET_NAME" --subnet "$PE_SUBNET" \\
  --private-connection-resource-id "$SA_ID" \\
  --group-id blob --connection-name "conn-${resLeaf}"`,
          terraformHcl: `resource "azurerm_private_endpoint" "pe_${safeTfId(resLeaf)}" {\n  name                = "pe-${resLeaf}-blob"\n  location            = var.location\n  resource_group_name = "${rgName}"\n  subnet_id           = var.private_endpoint_subnet_id\n  private_service_connection {\n    name                           = "conn-${resLeaf}"\n    private_connection_resource_id = "${armId || `/subscriptions/${subId}/resourceGroups/${rgName}/providers/Microsoft.Storage/storageAccounts/${resLeaf}`}"\n    subresource_names              = ["blob"]\n    is_manual_connection           = false\n  }\n}`,
        };
      }

      // 6) Key Vault Diagnostic Settings - auto-resolves Log Analytics Workspace ID
      if (/diagnostic-settings|secret-store/.test(raw)) {
        const kvArm = armId || `/subscriptions/${subId}/resourceGroups/${rgName}/providers/Microsoft.KeyVault/vaults/${resLeaf}`;
        return {
          title: `Key Vault(${resLeaf}) 진단 로그 설정 활성화`,
          actionType: "observability.keyvault.enable_diagnostics",
          riskClass: "A2 · 관측성 보강 (무중단)",
          mode: "enforce",
          rollback: `az monitor diagnostic-settings delete --subscription "${subId}" --name fdai-kv-audit --resource "${kvArm}" (약 10초)`,
          stopCondition: "Log Analytics 워크스페이스 미존재 시 안전 중단",
          blastRadius: blast,
          before: [`- key_vault(${resLeaf}).diagnostic_settings = []`],
          after: [`+ diagnostic_setting = "fdai-kv-audit" (AuditEvent + AllMetrics -> Log Analytics)`],
          cliCmd: `set -euo pipefail
SUB_ID="${subId}"

# 1) 구독 내 첫 번째 Log Analytics 워크스페이스 ID 자동 조회 (특정 워크스페이스 지정 시 LAW_ID 직접 입력)
LAW_ID=$(az monitor log-analytics workspace list --subscription "$SUB_ID" --query "[0].id" -o tsv)
if [ -z "$LAW_ID" ]; then
  echo "중단: 구독에 Log Analytics 워크스페이스가 없습니다. 먼저 워크스페이스를 생성하세요."
  exit 1
fi
echo "연결 워크스페이스: \${LAW_ID}"

# 2) Key Vault 진단 로그 설정(Audit + AllMetrics) 생성
az monitor diagnostic-settings create --subscription "$SUB_ID" \\
  --name "fdai-kv-audit" \\
  --resource "${kvArm}" \\
  --workspace "$LAW_ID" \\
  --logs '[{"categoryGroup":"audit","enabled":true}]' \\
  --metrics '[{"category":"AllMetrics","enabled":true}]'`,
          terraformHcl: `resource "azurerm_monitor_diagnostic_setting" "kv_audit" {\n  name                       = "fdai-kv-audit"\n  target_resource_id         = "${kvArm}"\n  log_analytics_workspace_id = var.log_analytics_workspace_id\n  enabled_log { category_group = "audit" }\n  metric { category = "AllMetrics" }\n}`,
        };
      }

      // 7) Key Vault Secret Expiration - batch-sets UTC expiration on all secrets missing expires
      if (/key-vault-secrets-should-have-an-expiration|key vault secrets should have an expiration|비밀 만료일/.test(raw)) {
        const kvArm = armId || `/subscriptions/${subId}/resourceGroups/${rgName}/providers/Microsoft.KeyVault/vaults/${resLeaf}`;
        return {
          title: `Key Vault(${resLeaf}) 미설정 비밀 만료일 일괄 설정 (+180일)`,
          actionType: "security.keyvault.set_secret_expiration",
          riskClass: "A2 · 자격증명 수명주기 일괄 관리 (무중단)",
          mode: "enforce",
          rollback: `az keyvault secret set-attributes --subscription "${subId}" --vault-name "${resLeaf}" --name "<secret-name>" --expires "2028-12-31T00:00:00Z"`,
          stopCondition: "PublicNetworkAccess=Disabled인 경우 승인된 VNet/Private Link 호스트에서 실행 필요",
          blastRadius: blast,
          before: [
            `- key_vault(${resLeaf}).secrets[*].attributes.expires = null`,
            `- 주의: PublicNetworkAccess=Disabled인 Key Vault는 승인된 VNet/Private Link(점프박스·Bastion) 내부에서 실행 필요`,
          ],
          after: [`+ key_vault(${resLeaf}).secrets[*].attributes.expires = +180일 UTC (만료일 누락 비밀 전체 일괄 적용)`],
          cliCmd: `set -euo pipefail
SUB_ID="${subId}"
VAULT="${resLeaf}"
EXPIRES_UTC=$(date -u -d "+180 days" +"%Y-%m-%dT00:00:00Z")

# 1) Key Vault 네트워크 접근 정책 확인 (관리 플레인)
az keyvault show --subscription "$SUB_ID" -g "${rgName}" -n "$VAULT" \\
  --query "{name:name, publicAccess:properties.publicNetworkAccess, rbac:properties.enableRbacAuthorization}" -o table

# 2) 만료일이 없는 모든 비밀을 조회해 UTC 만료일(+180일) 일괄 적용
# (주의: PublicNetworkAccess=Disabled인 경우 승인된 VNet/Private Endpoint 호스트에서 실행)
mapfile -t SECRETS < <(az keyvault secret list --subscription "$SUB_ID" --vault-name "$VAULT" \\
  --query "[?attributes.expires==null && attributes.enabled==\`true\`].name" -o tsv)
echo "만료일 미설정 활성 비밀: \${#SECRETS[@]}건 (적용 만료일: \${EXPIRES_UTC})"
for SECRET_NAME in "\${SECRETS[@]}"; do
  echo "만료일 설정 중: \${SECRET_NAME}"
  az keyvault secret set-attributes --subscription "$SUB_ID" --vault-name "$VAULT" \\
    --name "$SECRET_NAME" --expires "$EXPIRES_UTC" --only-show-errors >/dev/null
done`,
          terraformHcl: `resource "azurerm_key_vault_secret" "rotated_secret" {\n  name            = var.secret_name\n  value           = var.secret_value\n  key_vault_id    = "${kvArm}"\n  expiration_date = "2027-06-30T00:00:00Z"\n}`,
        };
      }

      // 8) Linux VM Disk Encryption / EncryptionAtHost (Defender assessment, batch across all noncompliant VMs)
      if (/azure disk encryption|encryptionathost|디스크 암호화/.test(raw)) {
        return {
          title: `Linux VM(${cnt > 1 ? `${resLeaf} 외 ${cnt - 1}대` : resLeaf}) 호스트 기반 암호화(EncryptionAtHost) 일괄 활성화`,
          actionType: "security.compute.enable_encryption_at_host",
          riskClass: "A3 · 대량 VM 재할당 필요 (승인 필수 · 유지보수 창 권장)",
          mode: "enforce",
          rollback: `az vm deallocate --ids "<VM_ID>" && az vm update --ids "<VM_ID>" --set securityProfile.encryptionAtHost=false && az vm start --ids "<VM_ID>"`,
          stopCondition: "VM 재시작 실패 또는 디스크 마운트 오류 시 즉시 중단",
          blastRadius: blast,
          before: [`- vm(${resLeaf}${cnt > 1 ? ` 등 ${cnt}대` : ""}).securityProfile.encryptionAtHost != true`],
          after: [`+ 구독 내 미적용 Linux VM 전체에 securityProfile.encryptionAtHost = true 일괄 배치 적용`],
          cliCmd: `set -euo pipefail
SUB_ID="${subId}"
LIMIT=0   # 0=전체 일괄 조치, 시범 1대만 먼저 검증하려면 LIMIT=1 로 변경

# 1) 구독 EncryptionAtHost 기능 등록 확인 및 활성화
STATE=$(az feature show --subscription "$SUB_ID" --namespace Microsoft.Compute --name EncryptionAtHost --query "properties.state" -o tsv)
if [ "$STATE" != "Registered" ]; then
  az feature register --subscription "$SUB_ID" --namespace Microsoft.Compute --name EncryptionAtHost
  az provider register --subscription "$SUB_ID" --namespace Microsoft.Compute
  echo "EncryptionAtHost 기능 등록 진행 중(현재: \${STATE}). Registered 완료 후 다시 실행하세요."
  exit 0
fi

# 2) EncryptionAtHost 미적용 Linux VM 순차 일괄 조치 (할당 해제 -> 활성화 -> 재시작)
mapfile -t VM_IDS < <(az vm list --subscription "$SUB_ID" \\
  --query "[?storageProfile.osDisk.osType=='Linux' && securityProfile.encryptionAtHost!=\`true\`].id" -o tsv)
TOTAL=\${#VM_IDS[@]}
echo "EncryptionAtHost 미적용 Linux VM: \${TOTAL}대"
IDX=0
for VM_ID in "\${VM_IDS[@]}"; do
  IDX=$((IDX + 1))
  [ "$LIMIT" -gt 0 ] && [ "$IDX" -gt "$LIMIT" ] && break
  echo "[\${IDX}/\${TOTAL}] EncryptionAtHost 적용 중 (재할당 발생): \${VM_ID}"
  az vm deallocate --ids "$VM_ID"
  az vm update --ids "$VM_ID" --set securityProfile.encryptionAtHost=true --only-show-errors >/dev/null
  az vm start --ids "$VM_ID"
done`,
          terraformHcl: `resource "azurerm_linux_virtual_machine" "${safeTfId(resLeaf)}" {\n  for_each                   = var.noncompliant_linux_vms\n  name                       = each.key\n  resource_group_name        = each.value.resource_group_name\n  encryption_at_host_enabled = true\n}`,
        };
      }

      // 9) PostgreSQL Flexible Server High Availability - batch across all non-Burstable HA=Disabled servers
      if (/high-availability|postgresql/.test(raw)) {
        return {
          title: `PostgreSQL 유연한 서버(${cnt > 1 ? `${resLeaf} 외 ${cnt - 1}대` : resLeaf}) 영역 중복 고가용성(HA) 일괄 활성화`,
          actionType: "database.postgres.enable_zone_redundant_ha",
          riskClass: "A3 · DB 가용성 변경 (승인 필수 · 유지보수 창 권장)",
          mode: "enforce",
          rollback: `az postgres flexible-server update --ids "<PG_ID>" --zonal-resiliency Disabled`,
          stopCondition: "Burstable SKU는 자동 건너뜀 · 복제 지연 > 30초 또는 연결 오류 발생 시 중단",
          blastRadius: blast,
          before: [`- postgres(${resLeaf}${cnt > 1 ? ` 등 ${cnt}대` : ""}).high_availability.mode = Disabled`],
          after: [`+ postgres[*].high_availability.mode = ZoneRedundant (--zonal-resiliency Enabled · GeneralPurpose/MemoryOptimized 전체 일괄 적용)`],
          cliCmd: `set -euo pipefail
SUB_ID="${subId}"

# 1) HA 비활성화 PostgreSQL 유연한 서버 전체 조회 후 GeneralPurpose/MemoryOptimized 서버에 일괄 HA 적용
mapfile -t PG_ROWS < <(az postgres flexible-server list --subscription "$SUB_ID" \\
  --query "[?highAvailability.mode=='Disabled'].[id, name, sku.tier, sku.name]" -o tsv)
echo "HA 비활성화 PostgreSQL 서버: \${#PG_ROWS[@]}대"
for ROW in "\${PG_ROWS[@]}"; do
  read -r PG_ID PG_NAME PG_TIER PG_SKU <<< "$ROW"
  if [ "$PG_TIER" = "Burstable" ]; then
    echo "SKIP (Burstable SKU는 HA 미지원 · GeneralPurpose로 스케일업 필요): \${PG_NAME} (\${PG_SKU})"
    continue
  fi
  echo "APPLY (--zonal-resiliency Enabled): \${PG_NAME} (\${PG_TIER}/\${PG_SKU})"
  az postgres flexible-server update --ids "$PG_ID" --zonal-resiliency Enabled --only-show-errors >/dev/null
done`,
          terraformHcl: `resource "azurerm_postgresql_flexible_server" "${safeTfId(resLeaf)}" {\n  for_each            = var.noncompliant_postgres_servers\n  name                = each.key\n  resource_group_name = each.value.resource_group_name\n  high_availability {\n    mode = "ZoneRedundant"\n  }\n}`,
        };
      }

      // 10) Web App Managed Identity - batch across ALL web apps with identity==null in ANY resource group
      if (/managed identity.*web apps/.test(raw)) {
        const apps = affectedList.length > 1 ? affectedList : [resLeaf];
        return {
          title: `웹 앱(${apps.length > 1 ? `${apps[0]} 외 ${apps.length - 1}건` : resLeaf}) 시스템 할당 관리 ID 일괄 활성화`,
          actionType: "identity.webapp.enable_managed_identity",
          riskClass: "A2 · 보안 기준선 복구 (무중단)",
          mode: "enforce",
          rollback: `az webapp identity remove --ids "<WEBAPP_ID>"`,
          stopCondition: "앱 재시작 오류 감지 시 즉시 중단",
          blastRadius: blast,
          before: [`- webapp(${apps.join(", ")}).identity.type = None`],
          after: [`+ 구독 내 관리 ID 미설정 웹 앱 전체에 identity.type = SystemAssigned 일괄 활성화 (리소스 그룹 자동 매칭)`],
          cliCmd: `set -euo pipefail
SUB_ID="${subId}"

# 1) 구독 내 관리 ID가 비활성화된 모든 웹 앱 ID 조회 (리소스 그룹 무관 자동 매칭)
mapfile -t APP_IDS < <(az webapp list --subscription "$SUB_ID" --query "[?identity==null].id" -o tsv)
echo "관리 ID 미설정 웹 앱: \${#APP_IDS[@]}건"
[ "\${#APP_IDS[@]}" -eq 0 ] && exit 0

# 2) 대상 웹 앱 전체에 시스템 할당 관리 ID 일괄 활성화
for APP_ID in "\${APP_IDS[@]}"; do
  echo "관리 ID 활성화 중: \${APP_ID}"
  az webapp identity assign --ids "$APP_ID" --only-show-errors >/dev/null
done`,
          terraformHcl: `resource "azurerm_linux_web_app" "${safeTfId(resLeaf)}" {\n  for_each            = var.noncompliant_web_apps\n  name                = each.key\n  resource_group_name = each.value.resource_group_name\n  identity { type = "SystemAssigned" }\n}`,
        };
      }

      // 11) Container restart / workload stability (non-Azure resource ref e.g. resource:compute/vm/gpu-validation)
      if (/container restart|컨테이너.*재시작/.test(raw)) {
        return {
          title: `${resLeaf} 워크로드 컨테이너 반복 재시작 원인 진단 및 안정화`,
          actionType: "sre.workload.diagnose_container_restarts",
          inspectOnly: true,
          riskClass: "A2 · 워크로드 진단·안정화 (승인 권장)",
          mode: "shadow",
          rollback: "직전 정상 리비전으로 롤아웃 복원 (kubectl rollout undo)",
          stopCondition: "재시작 빈도 증가 또는 CrashLoopBackOff 확산 시 즉시 중단",
          blastRadius: blast,
          before: [opsTx(`- ${resLeaf}: 컨테이너가 정해 둔 횟수보다 많이 재시작함 (${cur.status})`, `- ${resLeaf}: the containers restarted more often than allowed (${opsEnOf(cur.status)})`)],
          after: [`+ 원인(OOMKilled / Probe 실패 / 환경변수) 식별 후 리소스·프로브 기준선 안정화`],
          cliCmd: `set -euo pipefail
# 1) 비정상·재시작 누적 파드 및 최근 Warning 이벤트 확인
kubectl get pods -A --sort-by='.status.containerStatuses[0].restartCount' | tail -n 15
kubectl get events -A --sort-by='.lastTimestamp' --field-selector type=Warning | tail -n 20

# 2) 최다 재시작 파드 자동 선택 후 상세 상태·직전 종료 로그 점검
read -r NS POD < <(kubectl get pods -A --no-headers --sort-by='.status.containerStatuses[0].restartCount' | tail -n 1 | awk '{print $1, $2}')
if [ -n "\${NS:-}" ] && [ -n "\${POD:-}" ]; then
  echo "최다 재시작 파드: \${NS}/\${POD}"
  kubectl describe pod -n "$NS" "$POD"
  kubectl logs -n "$NS" "$POD" --previous --tail=100 || true
fi`,
          terraformHcl: `# 컨테이너 리소스 한도(requests/limits) 및 liveness/readiness 프로브 기준선 점검\n# kubectl rollout status deployment/<deployment-name> -n <namespace>\n# 문제 지속 시 직전 정상 버전으로 롤백:\n# kubectl rollout undo deployment/<deployment-name> -n <namespace>`,
        };
      }

      // 12) Reconciled / baseline drift or generic non-Azure incident
      if (/baseline drift|기준선 이탈|reconciled|정합화/.test(raw) || (cur.tone === "live" && !cur.isReclassified)) {
        const drift = /baseline drift|기준선 이탈|reconciled|정합화/.test(raw);
        return {
          title: drift ? `${resLeaf} 기준선 정합화 검증 및 재발 방지 점검` : `${resLeaf} 현재 상태 확인`,
          actionType: "governance.baseline.verify_reconciled",
          riskClass: "A1 · 사후 검증 (읽기 전용)",
          mode: "shadow",
          rollback: drift ? "변경 없음 (종결된 기준선 유지 상태)" : "해당 없음 (조회 명령만 제공)",
          stopCondition: drift ? "설정이 다시 달라지면 즉시 조사 재개" : "해당 없음 (조회 명령만 제공)",
          blastRadius: blast,
          before: [drift ? `- 대상(${resLeaf}): 기준과 달라진 설정 감지 이력` : opsTx(`- 대상(${resLeaf}): 장애 발생 이력`, `- Target (${resLeaf}): incident on record`)],
          after: [drift ? `+ 현재 상태: 기준선 정합화 완료 · 정기 설정 변경 감시 유지` : opsTx(`+ 기록된 상태: ${cur.status}`, `+ Recorded state: ${opsEnOf(cur.status)}`)],
          cliCmd: subId !== "<subscription-id>"
            ? `# 구독 정책 준수 요약 확인 (읽기 전용)\naz policy state summarize --subscription "${subId}" --query "results.{nonCompliantResources:nonCompliantResources, nonCompliantPolicies:nonCompliantPolicies}" -o table`
            : `# 운영 기준선 및 최신 인벤토리 정합 상태 확인 (읽기 전용)\naz account list --query "[].{name:name, id:id, state:state}" -o table`,
          terraformHcl: `# Terraform 상태와 실제 리소스의 차이를 다시 확인 (변경 없음)\nterraform plan -refresh-only`,
        };
      }

      // Fallback for any other Azure or non-Azure incident
      const around = opsSubscriptionChecks(cur, subId);
      return {
        title: `${cur.title} 권장 시정 조치 계획`,
        actionType: cur.ruleId ? `remediate.${String(cur.ruleId).replace(/[^a-z0-9._-]/gi, "_")}` : "operations.incident.remediate",
        inspectOnly: true,
        riskClass: "A3 · 승인 필수 변경 (격리 실행기 경유)",
        mode: "shadow",
        rollback: "직전 검증된 기준선 스냅샷으로 자동 복원",
        stopCondition: "오류율 상승 또는 헬스 체크 실패 시 즉시 중단",
        blastRadius: blast,
        before: [opsTx(`- ${opsIncidentTarget(cur).name || resLeaf}: ${cur.status}`, `- ${opsIncidentTarget(cur).name || resLeaf}: ${opsEnOf(cur.status)}`)],
        after: [`+ 목표 상태: 기준선 준수 및 독립 효과 검증 통과`],
        cliCmd: around
          ? around
          : armId
          ? `${opsTx("# 대상 리소스 상태 점검 (읽기 전용)", "# Show the resource (read only)")}\naz resource show --ids "${armId}" --output table`
          : isHashedResourceName(resLeaf)
          ? `${opsTx("# 저장된 대상 이름이 해시 값이라 리소스를 검색할 수 없습니다. 구독과 상태를 확인하세요 (읽기 전용)", "# The stored name is a hash, so the resource cannot be searched. Check the subscriptions (read only)")}\naz account list --query "[].{name:name, id:id, state:state}" -o table`
          : `${opsTx(`# 대상(${resLeaf}) 리소스 검색 (읽기 전용)`, `# Search the resource ${resLeaf} (read only)`)}\naz resource list${subId !== "<subscription-id>" ? ` --subscription "${subId}"` : ""} --query "[?contains(name, '${resLeaf}')].{name:name, type:type, rg:resourceGroup}" -o table`,
        terraformHcl: around ? "" : `${opsTx(`# 대상(${resLeaf}) 설정이 기준과 다른지 확인`, `# Check whether ${resLeaf} differs from the code`)}\nterraform plan -refresh-only`,
      };
    }

/* @include: operations/scripts/03b-incident-screen.js */

    /* Manual Incident Creation Modal (Human Operator Direct Registration) */
    const incCreateModal = document.getElementById("incCreateModal");
    const incCreateForm = document.getElementById("incCreateForm");
    const incCreateOfflineNotice = document.getElementById("incCreateOfflineNotice");
    let incCreateInFlight = false;
    let incCreateAttempt = null;
    // One key for one request. A retry after a lost answer sends the same key, so the request is
    // stored once; after a stored request the same words are a new request.
    const incActionKeys = new Map();
    function incActionBody(payload) {
      const request = JSON.stringify(payload);
      if (!incActionKeys.has(request)) incActionKeys.set(request, crypto.randomUUID());
      return JSON.stringify({ ...payload, idempotency_key: incActionKeys.get(request) });
    }
    function incActionStored(payload) {
      incActionKeys.delete(JSON.stringify(payload));
    }

    function openIncCreateModal() {
      if (!incCreateModal) return;
      if (incCreateOfflineNotice) incCreateOfflineNotice.hidden = true;
      const subSel = document.getElementById("incNewSub");
      if (subSel && currentSub !== "all") subSel.value = currentSub;
      incCreateModal.hidden = false;
      document.getElementById("incNewTitle")?.focus();
    }

    function closeIncCreateModal() {
      if (!incCreateModal) return;
      incCreateModal.hidden = true;
      if (incCreateOfflineNotice) incCreateOfflineNotice.hidden = true;
    }

    /** Shows the stored incident at once. The next answer of the server replaces it. */
    function appendCreatedIncident(data) {
      const now = new Date().toISOString();
      const item = {
        correlation_id: data.id, canonical_incident_id: data.id, canonical_incident_number: data.id, state: "open", severity: data.severity, vertical: data.vertical,
        subscription: data.subscription, resource: data.resource, title: data.title, summary: data.summary, opened_at: now, origin: "human-manual", lead_agent: "", history: [], history_count: 0,
      };
      incFilter = "all";
      incSevFilter = "all";
      incQuery = "";
      const input = document.getElementById("incSearchInput");
      if (input) input.value = "";
      selectedIncId = data.id;
      const list = opsLinkedIncident.list || {};
      hydrateIncidentsPanel({ ...list, items: [item, ...(list.items || [])] });
      closeIncCreateModal();
      incCreateForm?.reset();
      const cnt = document.getElementById("incNewSummaryCount");
      if (cnt) cnt.textContent = "0 / 2000";
    }

    document.getElementById("incCreateOpenBtn")?.addEventListener("click", openIncCreateModal);
    document.getElementById("incCreateCloseBtn")?.addEventListener("click", closeIncCreateModal);
    document.getElementById("incCreateCancelBtn")?.addEventListener("click", closeIncCreateModal);
    incCreateModal?.addEventListener("click", (ev) => {
      if (ev.target === ev.currentTarget) closeIncCreateModal();
    });
    document.addEventListener("keydown", (ev) => {
      if (ev.key === "Escape" && incCreateModal && !incCreateModal.hidden) closeIncCreateModal();
    });
    document.getElementById("incNewSummary")?.addEventListener("input", (e) => {
      const cnt = document.getElementById("incNewSummaryCount");
      if (cnt) cnt.textContent = `${(e.currentTarget.value || "").length} / 2000`;
    });
    incCreateForm?.addEventListener("submit", async (ev) => {
      ev.preventDefault();
      if (incCreateInFlight) return;
      const title = (document.getElementById("incNewTitle")?.value || "").trim();
      const severity = document.getElementById("incNewSeverity")?.value || "high";
      const vertical = document.getElementById("incNewVertical")?.value || "sre";
      const subscription = document.getElementById("incNewSub")?.value || "";
      const resource = (document.getElementById("incNewResource")?.value || "").trim();
      const summary = (document.getElementById("incNewSummary")?.value || "").trim();
      if (!subscription || title.length < 5 || resource.length < 2 || summary.length < 10) {
        showToast("제목(5자+), 대상 리소스(2자+), 초기 상황(10자+)을 모두 입력해 주세요.");
        return;
      }
      const payload = { title, severity, vertical, subscription, resource, summary };
      const submitBtn = document.getElementById("incCreateSubmitBtn");
      if (!await confirmOpsAction({
        button: submitBtn, target: `${subscription} · ${resource}`,
        impact: `새 인시던트 '${title}'를 운영 원장에 등록하고 조사를 시작합니다. 실제 리소스를 즉시 변경하지 않습니다.`,
        snapshot: () => JSON.stringify(Array.from(incCreateForm.querySelectorAll("input, select, textarea"), (input) => input.value)),
      })) return;
      const previousLabel = submitBtn?.textContent;
      incCreateInFlight = true;
      if (submitBtn) { submitBtn.disabled = true; submitBtn.textContent = "인시던트 등록 중..."; }
      try {
        const live = window.fdaiV1Live;
        if (typeof live.fetchJson !== "function") throw new Error("Live request client unavailable");
        const fingerprint = JSON.stringify(payload);
        if (incCreateAttempt?.fingerprint !== fingerprint) {
          incCreateAttempt = { fingerprint, key: crypto.randomUUID() };
        }
        const res = await live.fetchJson("/api/v1/operations/incidents", {
          method: "POST",
          headers: { "Content-Type": "application/json", Accept: "application/json" },
          body: JSON.stringify({ ...payload, idempotency_key: incCreateAttempt.key }),
        });
        if (res.ok && res.data?.recorded) {
          const upstreamId = res.data?.data?.id || res.data?.data?.incident_id || null;
          if (upstreamId) appendCreatedIncident(Object.assign({}, payload, { id: upstreamId }));
          else closeIncCreateModal();
          incCreateAttempt = null;
          showToast("새 인시던트가 운영 원장에 정식 등록되었습니다.");
          opsPanelFetchedAt.delete("incidents");
          probeActivePanelApi("incidents", { force: true });
          probeSummaryForBadges();
          return;
        }
        if (incCreateOfflineNotice) incCreateOfflineNotice.hidden = false;
        showToast("Live 모드: 운영 제어 서비스 미연결로 원장 등록이 차단되었습니다 (Fail-Closed).");
        return;
      } catch (_err) {
        showToast("인시던트 등록 결과를 확인하지 못했습니다. 원장에서 등록 여부를 확인해 주세요.");
      } finally {
        incCreateInFlight = false;
        if (submitBtn) { submitBtn.disabled = false; submitBtn.textContent = previousLabel; }
      }
    });

    // One path for the chips: the address holds the choice, so a reload or a shared link shows the same list.
    const setIncidentFilter = (change, say) => {
      writeOpsQueryFilters("incidents", change);
      window.fdaiAnnounce?.(say(filteredIncidents().length));
    };
    document.querySelectorAll("[data-inc-filter]").forEach((chip) => {
      chip.addEventListener("click", () => {
        const key = chip.getAttribute("data-inc-filter") || "all";
        setIncidentFilter({ filter: key, status: "" }, (n) => opsTx(`${INC_FILTERS[key][0]} ${n}건을 보여 줍니다`, `Showing ${n}: ${INC_FILTERS[key][1]}`));
      });
    });
    document.querySelectorAll("[data-inc-sev]").forEach((chip) => {
      chip.addEventListener("click", () => {
        setIncidentFilter({ severity: chip.getAttribute("data-inc-sev") || "all" }, (n) => opsTx(`심각도로 거른 장애 ${n}건을 보여 줍니다`, `Showing ${n} incidents of this severity`));
      });
    });
    // Texts are made in the language of the page, so a change of language makes them again.
    window.addEventListener("fdai:locale-change", () => { if (opsLinkedIncident.list) hydrateIncidentsPanel(opsLinkedIncident.list); });
    document.getElementById("incHandoverBtn")?.addEventListener("click", (ev) => {
      try {
        if (window.fdaiShiftHandover && typeof window.fdaiShiftHandover.download === "function") {
          window.fdaiShiftHandover.download();
        } else {
          const rows = filteredIncidents();
          const md = [
            `# FDAI Operations Shift Handover (${opsFormatTime(new Date().toISOString())})`,
            `Active Incidents: ${rows.filter((r) => r.tone !== "live").length} / Total: ${rows.length}`,
            "",
            ...rows.slice(0, 15).map((r) => `- **${r.id}** [${r.severity || "-"} · ${r.status || "-"}] ${r.title}: ${r.recommendedAction || r.aiSummary || ""}`),
          ].join("\n");
          const blob = new Blob([md + "\n"], { type: "text/markdown;charset=utf-8;" });
          const url = URL.createObjectURL(blob);
          const a = domEl("a", { attrs: { href: url, download: "fdai-shift-handover.md" } });
          document.body.appendChild(a);
          a.click();
          a.remove();
          setTimeout(() => URL.revokeObjectURL(url), 1000);
        }
        flashBtnFeedback(ev.currentTarget, "내려받기 ✓", 1600);
        opsPushActivity("shift_handover_download", "incidents");
      } catch (_e) {
        window.__fdaiReportDiag?.("operations", _e);
      }
    });
    document.getElementById("incSortSelect")?.addEventListener("change", (ev) => {
      incSortMode = ev.currentTarget.value || "recent";
      renderIncidents();
      window.fdaiAnnounce?.(`장애 목록 정렬 변경: ${ev.currentTarget.selectedOptions?.[0]?.textContent || incSortMode}`);
    });
    document.getElementById("incBulkAllChk")?.addEventListener("change", (ev) => {
      const rows = filteredIncidents();
      if (ev.currentTarget.checked) rows.forEach((r) => incBulkSelected.add(r.id));
      else incBulkSelected.clear();
      renderIncidents();
    });
    document.getElementById("incBulkClearBtn")?.addEventListener("click", () => {
      incBulkSelected.clear();
      renderIncidents();
    });
    const runBulkIncidentAction = async (kind, btn) => {
      const targets = filteredIncidents().filter((r) => incBulkSelected.has(r.id));
      if (!targets.length) return;
      let ownerName = "";
      if (kind === "assign") {
        ownerName = await window.fdaiPeoplePicker.ask({
          title: opsTx(`장애 ${targets.length}건의 담당자`, `Owner of ${targets.length} incidents`),
          action: opsTx("담당자 정하기", "Set the owner"),
        });
        if (ownerName.length < 2) return;
      }
      const labelMap = { exempt: "30일 예외", assign: `담당자(${ownerName}) 일괄 지정` };
      if (!await confirmOpsAction({
        button: btn,
        target: `선택한 장애 ${targets.length}건 (${targets.slice(0, 3).map((t) => t.id).join(", ")}${targets.length > 3 ? " 외" : ""})`,
        impact: kind === "exempt"
          ? opsTx("30일 동안 이 문제들의 알림을 보내지 않습니다. 탐지와 기록은 계속하고, 더 심각해지거나 다른 문제가 생기면 알립니다. 운영 태그가 있거나 꼭 알려야 하는 것은 계속 알립니다.", "Alerts about these problems are not sent for 30 days. Detection and records go on, and a worse or another problem is still told. Production and what must be told is still sent.")
          : `${labelMap[kind]} 작업을 각 장애의 운영 이력에 순차 기록합니다 (클라우드 리소스 직접 변경 없음).`,
        reason: `${targets.length}건 ${labelMap[kind]}`,
        snapshot: () => JSON.stringify([kind, targets.map((t) => t.id), ownerName]),
      })) return;
      const prevTxt = btn.textContent;
      btn.disabled = true;
      let okCnt = 0;
      let mutedCnt = 0;
      try {
        for (const it of targets) {
          btn.textContent = `${okCnt}/${targets.length}…`;
          const body = kind === "exempt"
            ? { correlation_id: it.correlationId || it.id, action: "exempt_ttl", ttl_days: 30, reason: `[일괄 예외 30일] ${it.id} 운영자 일괄 검토` }
            : { correlation_id: it.correlationId || it.id, action: "assign_owner", owner: ownerName, reason: `[일괄 담당 지정] ${it.id} -> ${ownerName}` };
          if (window.fdaiV1Live?.fetchJson) {
            const r = await window.fdaiV1Live.fetchJson("/api/v1/operations/incidents/intervention", {
              method: "POST",
              headers: { "Content-Type": "application/json", Accept: "application/json" },
              body: incActionBody(body),
            });
            if (r.ok && r.data?.recorded) {
              incActionStored(body);
              if (kind === "exempt") {
                const { muted, until, mute_id } = r.data.alerts || {};
                it.exemption = { ttl_days: 30, until, mute_id, alerts: muted ? "muted" : "told" };
                if (muted) mutedCnt += 1;
              }
              if (kind === "assign") it.owner = ownerName;
              okCnt += 1;
            }
          } else { okCnt += 1; }
        }
        incBulkSelected.clear();
        showToast(kind === "exempt"
          ? opsTx(`${okCnt}건을 예외로 기록했고, 그 가운데 ${mutedCnt}건의 알림을 껐습니다.`, `Recorded ${okCnt} as exceptions. Alerts are muted for ${mutedCnt} of them.`)
          : `${okCnt} / ${targets.length}건 ${labelMap[kind]} 완료.`);
        renderIncidents();
        opsPanelFetchedAt.delete("incidents");
        probeActivePanelApi("incidents", { force: true });
        probeSummaryForBadges();
      } finally {
        btn.disabled = false;
        btn.textContent = prevTxt;
      }
    };
    document.getElementById("incBulkExemptBtn")?.addEventListener("click", (e) => runBulkIncidentAction("exempt", e.currentTarget));
    document.getElementById("incBulkAssignBtn")?.addEventListener("click", (e) => runBulkIncidentAction("assign", e.currentTarget));
    document.getElementById("incExportJsonlBtn")?.addEventListener("click", (ev) => {
      const moreMenu = document.getElementById("incMoreMenu");
      if (moreMenu) moreMenu.open = false;
      opsExportJsonl(filteredIncidents(), "fdai-incidents.jsonl", ev.currentTarget);
    });
    document.getElementById("incBriefBtn")?.addEventListener("click", (ev) => {
      const moreMenu = document.getElementById("incMoreMenu");
      if (moreMenu) moreMenu.open = false;
      const rows = filteredIncidents();
      const unresolved = rows.filter((r) => r.tone !== "live");
      opsExportBrief(
        "FDAI 운영 장애 대응 브리핑",
        [
          `- 전체 표시: ${rows.length}건 (미해결 ${unresolved.length}건)`,
          ...rows.slice(0, 10).map((r) => `- **${r.id}** [${r.severity || "-"} / ${r.status || "-"}] ${r.title} (${r.resource || r.sub || "-"})`),
        ],
        ev.currentTarget
      );
    });
    const incSearch = document.getElementById("incSearchInput");
    const incClear = document.getElementById("incSearchClear");
    const incSearchDebounced = opsDebounce(() => renderIncidents(), 220);
    incSearch?.addEventListener("input", () => {
      incQuery = incSearch.value || "";
      if (incClear) incClear.hidden = !incQuery;
      incSearchDebounced();
    });
    incClear?.addEventListener("click", () => {
      if (incSearch) { incSearch.value = ""; incSearch.focus(); }
      incQuery = "";
      incClear.hidden = true;
      renderIncidents();
    });

    /* ---------------- 4. HIL-QUEUE 3-PANE WORKBENCH ---------------- */
    const HIL_ITEMS = [];
    let hilFilter = "all";
    let hilQuery = "";
    let selectedHilId = "";
    let hilTotalCountFromDb = null;
    const hilDecisions = {};

