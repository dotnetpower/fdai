// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

(() => {
  "use strict";

  const t = (ko, en) => (window.fdaiV1I18n?.t ? window.fdaiV1I18n.t(ko, en) : ko);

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
      return t("소유자만 바꿀 수 있습니다.", "Only an Owner can change this.");
    }
    if (msg.includes("direct_ssh_forbidden")) {
      return t("VM에 직접 접속하는 방법은 쓸 수 없습니다.", "Signing in to the VM directly is not possible.");
    }
    if (msg.includes("invalid_private_network_mode")) {
      return t("공개 주소로는 읽을 수 없습니다. 사설 디스크 액세스나 격리된 검사용 서버를 고르세요.", "A public address cannot be used. Choose private disk access or an isolated scanner.");
    }
    if (msg.includes("forbidden_broad_scope") || msg.includes("scope_allowlist_required")) {
      return t("구독 전체나 * 는 쓸 수 없습니다. 리소스 그룹이나 VM을 쓰세요.", "A whole subscription or * is not allowed. Enter resource groups or VMs.");
    }
    if (msg.includes("approved_iac_principals_required_when_enabled")) {
      return t("정상 배포로 인정할 계정을 하나 이상 쓰세요.", "Enter at least one account that may deploy.");
    }
    if (msg.includes("owner_risk_acknowledgment_required")) {
      return t("디스크 복사본 검사에 동의해야 켤 수 있습니다.", "Agree to the disk copy check before turning it on.");
    }
    if (msg.includes("unsafe or HCL-injectable")) {
      return t("쓸 수 없는 문자가 들어 있습니다.", "The entry has characters that are not allowed.");
    }
    return msg || t("저장하지 못했습니다. 입력한 값을 확인하세요.", "Not saved. Check the values.");
  }

  function formatActionLabelKo(action) {
    const map = {
      skip_iac_verified: t("정상 절차로 배포한 VM이므로 검사하지 않습니다.", "Deployed through the process, so it is not checked."),
      alert_only_danger_zone_off: t("검사가 꺼져 있어 알림과 승인 요청만 만듭니다.", "The check is off, so only an alert and an approval request are made."),
      trigger_agentless_disk_snapshot: t("디스크 복사본을 만들어 검사하고 바로 지웁니다.", "Checks a copy of the disk and deletes it at once."),
      trigger_signed_readonly_run_command: t("VM에서 읽기 전용 명령을 실행해 확인합니다.", "Runs a read-only command on the VM."),
      block_danger_zone_grant_expired: t("검사하지 않습니다. 허용한 시간이 지났습니다.", "Not checked: the permission has expired."),
      block_missing_dual_lock_rbac: t("검사하지 않습니다. Azure 권한을 따로 주지 않았습니다.", "Not checked: the Azure permissions were not granted."),
      block_out_of_allowlist: t("검사하지 않습니다. 지정한 리소스 그룹이나 VM이 아닙니다.", "Not checked: it is not one of the chosen resource groups or VMs."),
      block_cmk_access_denied: t("검사하지 않습니다. 암호화된 디스크를 읽을 권한이 없습니다.", "Not checked: the encrypted disk cannot be read."),
      block_private_disk_access_not_ready: t("검사하지 않습니다. 사설 디스크 액세스가 준비되지 않았습니다.", "Not checked: private disk access is not ready."),
      block_snapshot_concurrency_cap_exceeded: t("검사하지 않습니다. 동시에 검사할 수 있는 수를 넘었습니다.", "Not checked: too many checks at once."),
      block_self_approval_violation: t("검사하지 않습니다. 요청한 사람이 스스로 승인할 수 없습니다.", "Not checked: nobody can approve their own request."),
      block_unsigned_collector_script: t("검사하지 않습니다. 명령의 서명을 확인하지 못했습니다.", "Not checked: the signature of the command was not confirmed."),
      block_cross_region_disk_attach_unsupported: t("검사하지 않습니다. 디스크와 검사용 서버의 리전이 다릅니다.", "Not checked: the disk and the scanner are in different regions."),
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

  function setStatusText(el, text) {
    if (!el) return;
    el.textContent = text;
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
      setStatusText(badge, t(
          "켜짐 (Azure 권한 별도 필요)",
          "On (needs Azure permissions)"
        )
      );
    } else {
      setStatusText(badge, t("꺼짐", "Off")
      );
    }

    const invMeta = document.getElementById("slVmDzInvMeta");
    if (invMeta && inv) {
      if (inv.measurement_status === "measured" && typeof inv.vm_total === "number") {
        invMeta.textContent = t(
          `관제 중인 VM은 ${inv.vm_total}대이고, 그중 ${inv.private_network_vm_total ?? 0}대가 사설망에 있습니다.`,
          `FDAI watches ${inv.vm_total} VMs; ${inv.private_network_vm_total ?? 0} of them are in a private network.`
        );
      } else {
        invMeta.textContent = t(
          "관제 중인 VM 수를 아직 읽지 못했습니다.",
          "The number of watched VMs was not read yet."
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
    btn.textContent = t("저장하는 중", "Saving");
    try {
      const body = buildPolicyPayload();
      const clientErr = validateClientDraft(body);
      if (clientErr) {
        if (st) st.textContent = t("저장 안 됨", "Not saved");
        if (fb) {
          fb.classList.add("sl-hint-err");
          fb.textContent = formatErrorMessageKo(clientErr);
        }
        return;
      }
      const actorPrincipal = String(window.fdaiPeoplePanels?.data("iam")?.data?.self?.principal?.username || "console-owner").trim();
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
          ? t("저장됨", "Saved")
          : t("읽기 전용", "Read only");
        if (fb) {
          fb.classList.remove("sl-hint-err");
          fb.textContent = data.persisted
            ? t("저장했습니다. Azure 권한을 따로 주어야 검사가 시작됩니다.", "Saved. The check starts once the Azure permissions are granted.")
            : t("입력은 올바르지만 읽기 전용이라 저장하지 않았습니다.", "The entry is valid, but this Console is read-only and nothing was saved.");
        }
      } else {
        if (st) st.textContent = t("저장 안 됨", "Not saved");
        if (fb) {
          fb.classList.add("sl-hint-err");
          fb.textContent = formatErrorMessageKo(data.message || data.error);
        }
      }
    } catch (_e) {
      if (fb) {
        fb.classList.add("sl-hint-err");
        fb.textContent = t("서버에 연결하지 못했습니다. 다시 시도하세요.", "The server could not be reached. Try again.");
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
    btn.textContent = t("확인하는 중", "Checking");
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
        out.textContent = label;
      } else {
        out.textContent = formatErrorMessageKo(data.message || data.error);
      }
    } catch (_e) {
      out.textContent = t("서버에 연결하지 못했습니다. 다시 시도하세요.", "The server could not be reached. Try again.");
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
        fb.textContent = t("초안을 복사했습니다.", "Copied the draft.");
      }
    } catch (_e) {
      if (fb) fb.textContent = t("복사하지 못했습니다. 위 내용을 직접 선택해 복사하세요.", "Could not copy. Select the text above instead.");
    }
  });

  window.fdaiSettingsVmForensic = { hydrate, saveDraft, runDryRunScenario };
})();
