// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

/**
 * Approver-gated installation administration (key rotation, decommission).
 *
 * The operator types a phrase that restates the effect; the Hub wire contract is narrower:
 * key rotation carries `confirmation = <installation id>` and decommission carries
 * `confirmation = "decommission <installation id>"` (see `hub_installation_admin.rs`).
 */
import type { DecommissionInstallationRequest, RotateInstallationKeyRequest } from "./api";

export const DECOMMISSIONED_ENROLLMENT = "decommissioned";
/** Domain-separation prefix both keys sign (`KEY_ROTATION_SIGNING_DOMAIN`). */
export const KEY_ROTATION_SIGNING_DOMAIN = "fdai.hub.installation-key-rotation.v1";

export function isDecommissioned(enrollment: string | null | undefined): boolean {
  return enrollment === DECOMMISSIONED_ENROLLMENT;
}

export function rotateKeyConfirmationPhrase(installationId: string, breakGlass: boolean): string {
  const id = installationId.trim();
  return breakGlass ? `rotate key ${id} break-glass` : `rotate key ${id}`;
}

export function decommissionConfirmationPhrase(installationId: string): string {
  return `decommission ${installationId.trim()}`;
}

function base64ByteLength(raw: string): number | null {
  const value = raw.trim();
  if (!value || value.length % 4 !== 0 || !/^[A-Za-z0-9+/]+={0,2}$/.test(value)) return null;
  const padding = value.endsWith("==") ? 2 : value.endsWith("=") ? 1 : 0;
  return (value.length / 4) * 3 - padding;
}

/** Base64 of a raw 32-byte Ed25519 public key. */
export function isEd25519PublicKeyB64(raw: string): boolean {
  return base64ByteLength(raw) === 32;
}

/** Base64 of a raw 64-byte Ed25519 signature. */
export function isEd25519SignatureB64(raw: string): boolean {
  return base64ByteLength(raw) === 64;
}

export interface RotateKeyForm {
  newPublicKeyB64: string;
  newKeySignature: string;
  oldKeySignature: string;
  breakGlass: boolean;
  reason: string;
}

/** Client-side validation mirroring the Hub; returns Hub reason codes (empty when valid). */
export function rotateKeyProblems(form: RotateKeyForm): string[] {
  const problems: string[] = [];
  const reason = form.reason.trim();
  if (reason.length < 3 || reason.length > 512) problems.push("key_rotation_reason_required");
  if (form.breakGlass && reason.length < 10) problems.push("break_glass_reason_required");
  if (!isEd25519PublicKeyB64(form.newPublicKeyB64)) problems.push("installation_public_key_invalid");
  if (!isEd25519SignatureB64(form.newKeySignature)) problems.push("new_key_signature_invalid");
  if (!form.breakGlass && !isEd25519SignatureB64(form.oldKeySignature)) {
    problems.push("old_key_signature_required");
  }
  return problems;
}

export function buildRotateKeyRequest(installationId: string, form: RotateKeyForm): RotateInstallationKeyRequest {
  const body: RotateInstallationKeyRequest = {
    confirmation: installationId.trim(),
    reason: form.reason.trim(),
    new_public_key_b64: form.newPublicKeyB64.trim(),
    new_key_signature: form.newKeySignature.trim(),
  };
  if (form.breakGlass) body.break_glass = true;
  else body.old_key_signature = form.oldKeySignature.trim();
  return body;
}

export function decommissionReasonValid(reason: string): boolean {
  const value = reason.trim();
  return value.length >= 3 && value.length <= 512;
}

export function buildDecommissionRequest(installationId: string, reason: string): DecommissionInstallationRequest {
  return { confirmation: decommissionConfirmationPhrase(installationId), reason: reason.trim() };
}
