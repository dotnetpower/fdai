(() => {
  "use strict";

  const t = (ko, en) => (window.fdaiV1I18n?.t ? window.fdaiV1I18n.t(ko, en) : ko);
  const isLive = () => {
    const mode = document.body?.getAttribute("data-console-mode") || window.fdaiConsoleMode || "live";
    return String(mode).toLowerCase() !== "sample";
  };

  function splitCsv(raw) {
    return String(raw || "")
      .split(",")
      .map((s) => s.trim())
      .filter((s) => s.length > 0);
  }

  function sanitizeHclString(raw) {
    return String(raw || "")
      .trim()
      .replace(/[^A-Za-z0-9._:/@-]/g, "");
  }

  function formatErrorMessageKo(rawMsg) {
    const msg = String(rawMsg || "");
    if (msg.includes("owner_role_required") || msg.includes("owner_actor_identity_required")) {
      return t("소유자(Owner) 인증 주체만 Danger Zone 정책을 변경할 수 있습니다.", "Only a verified Owner can modify Danger Zone policy.");
    }
    if (msg.includes("direct_ssh_forbidden")) {
      return t("직접 SSH 접속은 헌법 보안 경계에 의해 영구 차단됩니다.", "Direct SSH access is permanently prohibited.");
    }
    if (msg.includes("invalid_private_network_mode")) {
      return t("공용 SAS(AllowAll)는 차단됩니다. AllowPrivate 또는 격리 스캐너 디스크 Attach를 선택하세요.", "Public SAS is blocked. Select AllowPrivate or isolated disk attach.");
    }
    if (msg.includes("forbidden_broad_scope") || msg.includes("scope_allowlist_required")) {
      return t("와일드카드(*) 및 구독 전체 범위는 금지됩니다. 특정 리소스 그룹 또는 VM ARM ID를 입력하세요.", "Wildcards and subscription-wide scopes are blocked. Specify exact RG or VM ARM IDs.");
    }
    if (msg.includes("approved_iac_principals_required_when_enabled")) {
      return t("정상 IaC VM을 무접속으로 유지하려면 승인된 IaC 배포 주체를 1개 이상 입력하세요.", "Configure at least one approved IaC principal before enabling.");
    }
    if (msg.includes("owner_risk_acknowledgment_required")) {
      return t("활성화 전에 Owner 위험 인지 확인에 체크해야 합니다.", "Owner risk acknowledgment is required before enabling.");
    }
    if (msg.includes("unsafe or HCL-injectable")) {
      return t("허용되지 않은 특수문자 또는 HCL 보간 구문이 포함되어 차단되었습니다.", "Blocked unsafe or HCL-injectable characters.");
    }
    return msg || t("안전 정책 검증에 실패했습니다.", "Policy validation failed.");
  }

  function formatActionLabelKo(action) {
    const map = {
      skip_iac_verified: t("정상 IaC 검증 완료 · VM 무접속 생략", "IaC verified · zero-touch skip"),
      alert_only_danger_zone_off: t("Danger Zone 비활성 · 담당자 승인 경보만 생성", "Danger Zone OFF · alert only"),
      trigger_agentless_disk_snapshot: t("1순위 Agentless OS 디스크 스냅샷 스캔 트리거 (즉시 파기)", "Trigger Agentless OS Disk Snapshot (immediate cleanup)"),
      trigger_signed_readonly_run_command: t("2순위 서명 Read-Only Run Command 트리거", "Trigger signed Read-Only Run Command"),
      block_danger_zone_grant_expired: t("차단 · Danger Zone TTL 만료", "Blocked · Danger Zone TTL expired"),
      block_missing_dual_lock_rbac: t("차단 · Dual-Lock Azure RBAC 미부여", "Blocked · Dual-Lock RBAC missing"),
      block_out_of_allowlist: t("차단 · 허용 목록 외 VM 또는 RG 불일치", "Blocked · target outside allowlist or RG mismatch"),
      block_cmk_access_denied: t("차단 · CMK 디스크 복호화 권한 미충족", "Blocked · CMK decrypt unauthorized"),
      block_private_disk_access_not_ready: t("차단 · 사설망 DiskAccess Private Endpoint 미준비", "Blocked · DiskAccess PE not ready"),
      block_snapshot_concurrency_cap_exceeded: t("차단 · 동시 스냅샷 상한 초과", "Blocked · snapshot concurrency cap exceeded"),
      block_self_approval_violation: t("차단 · 승인자·요청자·실행기 자가 승인 위반", "Blocked · self-approval violation"),
      block_unsigned_collector_script: t("차단 · 서명 수집기 SHA-256 미검증", "Blocked · unsigned collector script"),
      block_cross_region_disk_attach_unsupported: t("차단 · 교차 리전 디스크 Attach 불가", "Blocked · cross-region disk attach unsupported"),
    };
    return map[action] || String(action || "");
  }

  function validateClientDraft(body) {
    if (body.enabled) {
      if (!body.owner_risk_acknowledged) return "owner_risk_acknowledgment_required";
      if (!body.scope_allowlist.length) return "scope_allowlist_required";
      if (!body.approved_iac_principals.length) return "approved_iac_principals_required_when_enabled";
    }
    for (const s of body.scope_allowlist) {
      if (s.includes("*") || s.includes("${") || s.includes("%{") || s.includes("..")) {
        return "forbidden_broad_scope";
      }
    }
    return null;
  }

  function setStatusTone(el, tone, text) {
    if (!el) return;
    el.className = `cs-status-inline tone-${tone}`;
    el.textContent = "";
    const dot = document.createElement("span");
    dot.className = "cs-dot";
    el.appendChild(dot);
    el.appendChild(document.createTextNode(text));
  }

  function buildPolicyPayload() {
    const mode = document.getElementById("slVmDzMode")?.value || "off";
    const enabled = mode !== "off";
    return {
      enabled,
      mode,
      private_network_mode: document.getElementById("slVmDzPrivateNet")?.value || "allow_private_disk_access",
      direct_ssh_allowed: false,
      retain_raw_source: false,
      owner_risk_acknowledged: Boolean(document.getElementById("slVmDzAck")?.checked),
      ttl_hours: Number(document.getElementById("slVmDzTtlHours")?.value || 24),
      max_heartbeat_staleness_seconds: Number(document.getElementById("slVmDzHeartbeatSec")?.value || 600),
      approved_iac_principals: splitCsv(document.getElementById("slVmDzIacPrincipals")?.value),
      scope_allowlist: splitCsv(document.getElementById("slVmDzScopeAllowlist")?.value),
      disk_access_resource_id: (document.getElementById("slVmDzDiskAccessId")?.value || "").trim(),
    };
  }

  function updateTfPreviewLocal() {
    const pre = document.getElementById("slVmDzTfPreview");
    if (!pre) return;
    const p = buildPolicyPayload();
    const scopes = p.scope_allowlist.map((s) => `"${sanitizeHclString(s)}"`).filter((s) => s !== '""').join(", ");
    const da = sanitizeHclString(p.disk_access_resource_id);
    const lines = [
      "# Opt-in Dual-Lock module: infra/modules/vm-forensic-snapshot-rbac",
      `enable_vm_forensic_danger_zone       = ${p.enabled}`,
      `vm_forensic_inspection_mode          = "${sanitizeHclString(p.mode)}"`,
      `vm_forensic_private_net_mode         = "${sanitizeHclString(p.private_network_mode)}"`,
      `vm_forensic_grant_ttl_hours          = ${Math.min(720, Math.max(1, Number(p.ttl_hours) || 24))}`,
      `vm_forensic_scope_allowlist          = [${scopes}]`,
      "allow_private_only                   = true # constitutional invariant",
      "vm_forensic_direct_ssh_allowed       = false # constitutional invariant",
      "vm_forensic_retain_raw_source        = false # constitutional invariant",
      da
        ? `disk_access_resource_id              = "${da}"`
        : '# disk_access_resource_id            = "/subscriptions/<sub>/resourceGroups/<rg>/providers/Microsoft.Compute/diskAccesses/<name>"',
    ];
    pre.textContent = lines.join("\n");
    const codeApi = window.FdaiCodeBlock || window.fdaiCodeHighlight;
    if (codeApi?.highlightElement) {
      codeApi.highlightElement(pre, "hcl", { inline: Boolean(pre.closest(".cs-code-block")), title: "vm-forensic-optin.tfvars", preId: "slVmDzTfPreview", copyable: true });
    }
  }

  function applyPolicyToDom(policy, tfvarsPreview, inv) {
    if (!policy) return;
    const setVal = (id, v) => {
      const el = document.getElementById(id);
      if (el && v != null) el.value = String(v);
    };
    setVal("slVmDzMode", policy.enabled ? (policy.mode || "agentless_disk_snapshot") : "off");
    setVal("slVmDzPrivateNet", policy.private_network_mode || "allow_private_disk_access");
    setVal("slVmDzTtlHours", policy.ttl_hours ?? 24);
    setVal("slVmDzHeartbeatSec", policy.max_heartbeat_staleness_seconds ?? 600);
    setVal("slVmDzIacPrincipals", Array.isArray(policy.approved_iac_principals) ? policy.approved_iac_principals.join(", ") : "");
    setVal("slVmDzScopeAllowlist", Array.isArray(policy.scope_allowlist) ? policy.scope_allowlist.join(", ") : "");
    setVal("slVmDzDiskAccessId", policy.disk_access_resource_id || "");
    const ack = document.getElementById("slVmDzAck");
    if (ack) ack.checked = Boolean(policy.owner_risk_acknowledged);

    const badge = document.getElementById("slVmDzStatusBadge");
    if (policy.enabled) {
      setStatusTone(
        badge,
        "human",
        t(
          `옵트인 활성 (${policy.mode === "snapshot_plus_signed_run_command" ? "스냅샷+서명RunCmd" : "Agentless 스냅샷"}) · Dual-Lock 필요`,
          `Opt-In Active (${policy.mode}) · Dual-Lock Required`
        )
      );
    } else {
      setStatusTone(
        badge,
        "neutral",
        t("기본 비활성 (OFF · IaC 무접속 / 직접 배포 경보 전용)", "Disabled by Default (OFF · IaC Zero-Touch / Alert Only)")
      );
    }

    const invMeta = document.getElementById("slVmDzInvMeta");
    if (invMeta && inv) {
      if (inv.measurement_status === "measured" && typeof inv.vm_total === "number") {
        invMeta.textContent = t(
          `관측된 VM ${inv.vm_total}대 (사설망 ${inv.private_network_vm_total ?? 0}대) · 직접 SSH 영구 차단`,
          `Observed VMs: ${inv.vm_total} (Private network: ${inv.private_network_vm_total ?? 0}) · Direct SSH blocked`
        );
      } else {
        invMeta.textContent = t(
          "VM 인벤토리 미측정 · 직접 SSH 및 공용 SAS 영구 차단",
          "VM inventory not measured · Direct SSH and public SAS permanently blocked"
        );
      }
    }

    const pre = document.getElementById("slVmDzTfPreview");
    if (pre && tfvarsPreview) {
      pre.textContent = String(tfvarsPreview);
      const codeApi = window.FdaiCodeBlock || window.fdaiCodeHighlight;
      if (codeApi?.highlightElement) {
        codeApi.highlightElement(pre, "hcl", { inline: Boolean(pre.closest(".cs-code-block")), title: "vm-forensic-optin.tfvars", preId: "slVmDzTfPreview", copyable: true });
      }
    } else {
      updateTfPreviewLocal();
    }
  }

  async function hydrate({ signal } = {}) {
    if (!isLive()) {
      updateTfPreviewLocal();
      return null;
    }
    try {
      const resp = await fetch("/api/v1/settings/iam/vm-forensic-danger-zone", {
        method: "GET",
        headers: { Accept: "application/json" },
        signal,
      });
      if (!resp.ok) return null;
      const data = await resp.json();
      applyPolicyToDom(data.policy, data.tfvars_preview, data.observed_vm_inventory);
      return data;
    } catch (_e) {
      return null;
    }
  }

  async function saveDraft() {
    const btn = document.getElementById("slVmDzSaveBtn");
    const fb = document.getElementById("slVmDzFeedback");
    const st = document.getElementById("slVmDzDraftState");
    if (!btn) return;
    const orig = btn.textContent;
    btn.disabled = true;
    btn.textContent = t("검사·저장 중...", "Validating...");
    try {
      const body = buildPolicyPayload();
      const clientErr = validateClientDraft(body);
      if (clientErr) {
        if (st) st.textContent = t("안전 규칙 차단", "Blocked by safety rule");
        if (fb) {
          fb.classList.add("sl-hint-err");
          fb.textContent = formatErrorMessageKo(clientErr);
        }
        return;
      }
      if (!isLive()) {
        updateTfPreviewLocal();
        if (fb) {
          fb.classList.remove("sl-hint-err");
          fb.textContent = t("Sample 모드: 로컬 정책 초안만 미리보기합니다.", "Sample mode: preview only.");
        }
        return;
      }
      const actorPrincipal = (document.getElementById("slIamSelfPrincipal")?.textContent || "console-owner").trim();
      const idemKey = `vm-dz-${Date.now()}-${crypto.getRandomValues(new Uint32Array(2)).join("-")}`;
      const resp = await fetch("/api/v1/settings/iam/vm-forensic-danger-zone", {
        method: "PATCH",
        headers: {
          "Content-Type": "application/json",
          Accept: "application/json",
          "Idempotency-Key": idemKey,
          "X-FDAI-Actor-Role": "Owner",
          "X-FDAI-Actor-Id": actorPrincipal,
        },
        body: JSON.stringify(body),
      });
      const data = await resp.json().catch(() => ({}));
      if (resp.ok && data.validated) {
        applyPolicyToDom(data.policy, data.tfvars_preview, null);
        if (st) st.textContent = data.persisted
          ? t("초안 저장 완료 · Azure 직접 변경 없음", "Draft saved · zero direct Azure mutation")
          : t("검증 통과 · 읽기 전용 초안", "Validated · read-only draft");
        if (fb) {
          fb.classList.remove("sl-hint-err");
          const digest = data.policy?.policy_digest ? ` (${data.policy.policy_digest})` : "";
          fb.textContent = data.persisted
            ? t(`Danger Zone 포렌식 정책이 운영 이력과 함께 저장되었습니다${digest}. 별도 Opt-in Azure RBAC 부여 전에는 실행되지 않습니다.`, `Danger Zone forensic policy saved with audit trail${digest}. Requires Dual-Lock Azure RBAC before execution.`)
            : t(`안전 규칙 검사를 통과했습니다${digest} (읽기 전용 모드).`, `Passed safety validation${digest} (read-only mode).`);
        }
      } else {
        if (st) st.textContent = t("안전 규칙 차단", "Blocked by safety rule");
        if (fb) {
          fb.classList.add("sl-hint-err");
          fb.textContent = formatErrorMessageKo(data.message || data.error);
        }
      }
    } catch (_e) {
      if (fb) {
        fb.classList.add("sl-hint-err");
        fb.textContent = t("서버 통신 중 오류가 발생했습니다.", "Request failed.");
      }
    } finally {
      btn.disabled = false;
      btn.textContent = orig;
    }
  }

  async function runDryRunScenario() {
    const btn = document.getElementById("slVmDzEvalBtn");
    const out = document.getElementById("slVmDzEvalResult");
    const scenario = document.getElementById("slVmDzEvalScenario")?.value || "oob_private_fim";
    if (!btn || !out) return;
    const orig = btn.textContent;
    btn.disabled = true;
    btn.textContent = t("판정 중...", "Evaluating...");
    try {
      const policy = buildPolicyPayload();
      const firstScope = policy.scope_allowlist[0] || "rg-prod-app";
      const firstIac = policy.approved_iac_principals[0] || "spn-github-actions-oidc";
      const presets = {
        iac_verified: {
          signal: {
            approved_iac_principals: [firstIac],
            last_control_plane_caller: firstIac,
            non_iac_control_plane_ops: [],
            attestation_present: true,
            attestation_digest_matches: true,
            ssh_or_bastion_sessions_after_attestation: 0,
            fim_change_events_after_attestation: 0,
            ama_heartbeat_age_seconds: 45,
            max_heartbeat_staleness_seconds: policy.max_heartbeat_staleness_seconds,
            is_private_network: true,
            ampls_connected: true,
          },
          vm_meta: {
            vm_resource_id: `/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/${firstScope}/providers/Microsoft.Compute/virtualMachines/vm-iac-01`,
            resource_group: firstScope,
            dual_lock_rbac_verified: true,
            is_private_network: true,
            disk_access_private_endpoint_ready: true,
          },
        },
        oob_private_fim: {
          signal: {
            approved_iac_principals: [firstIac],
            last_control_plane_caller: firstIac,
            non_iac_control_plane_ops: [],
            attestation_present: true,
            attestation_digest_matches: true,
            ssh_or_bastion_sessions_after_attestation: 1,
            fim_change_events_after_attestation: 2,
            ama_heartbeat_age_seconds: 30,
            max_heartbeat_staleness_seconds: policy.max_heartbeat_staleness_seconds,
            is_private_network: true,
            ampls_connected: true,
          },
          vm_meta: {
            vm_resource_id: `/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/${firstScope}/providers/Microsoft.Compute/virtualMachines/vm-priv-01`,
            resource_group: firstScope,
            dual_lock_rbac_verified: true,
            is_private_network: true,
            vm_deallocated: false,
            cmk_encrypted: false,
            disk_access_private_endpoint_ready: true,
          },
        },
        blind_spot_no_ampls: {
          signal: {
            approved_iac_principals: [firstIac],
            last_control_plane_caller: firstIac,
            non_iac_control_plane_ops: [],
            attestation_present: true,
            attestation_digest_matches: true,
            ssh_or_bastion_sessions_after_attestation: 0,
            fim_change_events_after_attestation: 0,
            ama_heartbeat_age_seconds: 1800,
            max_heartbeat_staleness_seconds: policy.max_heartbeat_staleness_seconds,
            is_private_network: true,
            ampls_connected: false,
          },
          vm_meta: {
            vm_resource_id: `/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/${firstScope}/providers/Microsoft.Compute/virtualMachines/vm-airgap-01`,
            resource_group: firstScope,
            dual_lock_rbac_verified: true,
            is_private_network: true,
            vm_deallocated: true,
            cmk_encrypted: false,
            disk_access_private_endpoint_ready: true,
          },
        },
      };
      const chosen = presets[scenario] || presets.oob_private_fim;
      const resp = await fetch("/api/v1/settings/iam/vm-forensic-danger-zone/evaluate", {
        method: "POST",
        headers: { "Content-Type": "application/json", Accept: "application/json" },
        body: JSON.stringify({
          signal: chosen.signal,
          vm_meta: chosen.vm_meta,
          policy_override: policy.enabled && policy.owner_risk_acknowledged && policy.scope_allowlist.length > 0 ? policy : undefined,
        }),
      });
      const data = await resp.json().catch(() => ({}));
      if (resp.ok && data.posture && data.gate) {
        const label = formatActionLabelKo(data.gate.action);
        out.textContent = `${label} [${data.posture.disposition} -> ${data.gate.action} · ${data.gate.private_network_transport}]`;
      } else {
        out.textContent = formatErrorMessageKo(data.message || data.error);
      }
    } catch (_e) {
      out.textContent = t("시뮬레이션 요청 오류", "Evaluation request error");
    } finally {
      btn.disabled = false;
      btn.textContent = orig;
    }
  }

  ["slVmDzMode", "slVmDzPrivateNet", "slVmDzTtlHours", "slVmDzScopeAllowlist", "slVmDzDiskAccessId"].forEach((id) => {
    document.getElementById(id)?.addEventListener("change", updateTfPreviewLocal);
    document.getElementById(id)?.addEventListener("input", updateTfPreviewLocal);
  });
  document.getElementById("slVmDzSaveBtn")?.addEventListener("click", saveDraft);
  document.getElementById("slVmDzEvalBtn")?.addEventListener("click", runDryRunScenario);
  document.getElementById("slVmDzCopyTfBtn")?.addEventListener("click", async () => {
    const pre = document.getElementById("slVmDzTfPreview");
    const fb = document.getElementById("slVmDzFeedback");
    if (!pre) return;
    try {
      await navigator.clipboard?.writeText(pre.textContent || "");
      if (fb) {
        fb.classList.remove("sl-hint-err");
        fb.textContent = t("Opt-in Terraform 초안을 클립보드에 복사했습니다 (Azure 권한 변경 없음).", "Copied Opt-in Terraform draft to clipboard.");
      }
    } catch (_e) {
      if (fb) fb.textContent = t("클립보드 복사가 차단되었습니다. 미리보기 블록에서 직접 복사하세요.", "Clipboard write blocked.");
    }
  });

  window.fdaiSettingsVmForensic = { hydrate, saveDraft, runDryRunScenario };
})();
