---
title: VM Out-of-Band Deployment Detection and Forensic Inspection
---

# VM Out-of-Band Deployment Detection and Forensic Inspection

This document defines how FDAI verifies code deployed on Azure Virtual Machines without weakening
least-privilege boundaries: normal IaC/CI-CD deployments stay **Zero-Touch** (zero VM access), while
out-of-band (direct developer) VM deployments are caught across three deterministic detection layers
and optionally inspected through an Owner-only **Dual-Lock Danger Zone** workflow.

> **Scope:** Normal source vulnerability scanning remains repository-based
> ([Code Security Scanning](code-security-scanning.md)). Direct SSH/WinRM logins from FDAI into
> customer VMs and public SAS disk exports (`AllowAll`) are permanently prohibited.

## Two-Mode State Machine

1. **`iac_verified_zero_touch` (Normal IaC Deployment):**
   A VM requires zero forensic access when all three invariants hold:
   - The last Azure Control Plane caller belongs to `approved_iac_principals` (CI/CD OIDC or
     Terraform Runner Managed Identity).
   - A signed Deployment Attestation (commit SHA and tree digest) matches persisted state.
   - Zero non-IaC Control Plane ops, zero post-attestation SSH/Bastion/FIM drift events, and a fresh
     AMA heartbeat (plus AMPLS for private-network VMs) are observed.
2. **`out_of_band_*` / `unmanaged_missing_attestation` / `telemetry_blind_spot_suspected`:**
   Triggered fail-closed across three independent layers:
   - **Layer 1 (Control Plane — Huginn, `FDAI Reader`):** Non-IaC principal mutations
     (`virtualMachines/write`, `extensions/write`, `runCommand/action`, `runCommands/write`,
     `disks/write`) in Azure Activity Log and Resource Graph. Works identically for private VMs.
   - **Layer 2 (Data Plane — Heimdall, `FDAI Reader` + AMPLS):** Post-attestation SSH, Bastion,
     Serial Console, or RDP sessions and AMA File Integrity Monitoring (FIM) drift events.
   - **Layer 3 (Attestation & Tampering Guard — Heimdall):** Missing or mismatched Deployment
     Attestation, missing AMPLS telemetry path on a private VM, or stale/stopped AMA heartbeat
     (`telemetry_blind_spot_suspected`).

## Dual-Lock Danger Zone and Private Network Transport

Enabling Danger Zone in **Settings > User & Permissions (IAM)** never grants Azure authority by
itself (`execution_authority: false`, `direct_infra_mutation_blocked: true`):

- **Dual-Lock:** Both Owner UI opt-in (with explicit RG/VM `scope_allowlist`, never `*` or
  subscription root, bounded `ttl_hours` 1..720, and risk acknowledgment) AND an opt-in custom role
  assignment via `infra/modules/vm-forensic-snapshot-rbac` are required.
- **Priority 1 — Agentless OS Disk Snapshot (`agentless_disk_snapshot`):**
  Creates a temporary read-only snapshot via Azure Compute control plane (no VM login, no VNet
  peering, works on stopped/deallocated and IP-overlapping Private VMs), mounts read-only inside an
  isolated Kata scanner using `networkAccessPolicy = AllowPrivate` with
  `Microsoft.Compute/diskAccesses` Private Endpoint (or isolated scanner temporary Data Disk
  Attach), emits drift hashes and bounded SARIF 2.1.0 summaries without retaining raw source or
  secrets, and immediately deletes the temporary snapshot. CMK-encrypted disks fail closed
  (`block_cmk_access_denied`) unless scanner `DiskEncryptionSet` access is explicitly verified.
- **Priority 2 — Signed Read-Only Managed Run Command (`snapshot_plus_signed_run_command`):**
  Optional live process/manifest collector over Azure Wireserver (`168.63.129.16`) without SSH or
  arbitrary shell input; requires explicit Owner JIT human approval (enforcing Approver != Requester
  != Executor), a pinned 64-hex `signed_collector_sha256`, and `vm_agent_ready == true`, falling
  back to snapshot on deallocated VMs.

## Fail-Closed Gate Codes and API Contract

| Endpoint | Purpose |
|---|---|
| `GET /api/v4/settings/iam/vm-forensic-danger-zone` | Read fail-closed policy, honest private/public/unknown VM inventory counts, and `.tfvars` preview |
| `PATCH /api/v4/settings/iam/vm-forensic-danger-zone` | Owner-only (`403` otherwise) policy validation (`422` on unknown fields, SSH, public SAS, wildcard, HCL injection) and audited KV persistence |
| `POST /api/v4/settings/iam/vm-forensic-danger-zone/evaluate` | Deterministic dry-run posture + gate evaluation with Heimdall `object.drift` preview (`grants_authority: false`) |

Fail-closed block actions enforced by `evaluate_vm_forensic_trigger_gate`:
- `block_danger_zone_grant_expired` (TTL grant expired or missing `expires_at_epoch_s`)
- `block_out_of_allowlist` (VM outside allowlist, invalid ARM VM ID, or spoofed `resource_group_mismatch`)
- `block_missing_dual_lock_rbac` (opt-in Azure custom role not verified)
- `block_snapshot_concurrency_cap_exceeded` (active snapshots reached `max_concurrent_snapshots`)
- `block_self_approval_violation` (Approver equals Requester or Executor)
- `block_unsigned_collector_script` (missing or invalid 64-hex `signed_collector_sha256`)
- `block_cmk_access_denied` (CMK-encrypted disk lacks scanner `DiskEncryptionSet` access)
- `block_cross_region_disk_attach_unsupported` (`vm_region != scanner_region` in disk attach mode)
- `block_private_disk_access_not_ready` (`AllowPrivate` snapshot missing `DiskAccess` Private Endpoint)

