// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { describe, expect, it } from "vitest";
import {
  buildDecommissionRequest,
  buildRotateKeyRequest,
  decommissionConfirmationPhrase,
  decommissionReasonValid,
  isDecommissioned,
  isEd25519PublicKeyB64,
  isEd25519SignatureB64,
  rotateKeyConfirmationPhrase,
  rotateKeyProblems,
} from "./installation-admin";

const PK = btoa(String.fromCharCode(...new Uint8Array(32).fill(7)));
const SIG = btoa(String.fromCharCode(...new Uint8Array(64).fill(9)));

describe("installation key rotation and decommission", () => {
  it("uses the Hub wire confirmations and restating typed phrases", () => {
    expect(decommissionConfirmationPhrase(" inst-1 ")).toBe("decommission inst-1");
    expect(buildDecommissionRequest("inst-1", " retired ")).toEqual({
      confirmation: "decommission inst-1",
      reason: "retired",
    });
    expect(rotateKeyConfirmationPhrase("inst-1", false)).toBe("rotate key inst-1");
    expect(rotateKeyConfirmationPhrase("inst-1", true)).toBe("rotate key inst-1 break-glass");
    expect(isDecommissioned("decommissioned")).toBe(true);
    expect(isDecommissioned("approved")).toBe(false);
  });

  it("validates Ed25519 base64 sizes", () => {
    expect(isEd25519PublicKeyB64(PK)).toBe(true);
    expect(isEd25519PublicKeyB64(SIG)).toBe(false);
    expect(isEd25519PublicKeyB64("not base64!")).toBe(false);
    expect(isEd25519SignatureB64(SIG)).toBe(true);
    expect(isEd25519SignatureB64(PK)).toBe(false);
  });

  it("mirrors Hub validation and builds old-key or break-glass bodies", () => {
    const base = { newPublicKeyB64: PK, newKeySignature: SIG, oldKeySignature: SIG, breakGlass: false, reason: "scheduled" };
    expect(rotateKeyProblems(base)).toEqual([]);
    expect(buildRotateKeyRequest("inst-1", base)).toEqual({
      confirmation: "inst-1",
      reason: "scheduled",
      new_public_key_b64: PK,
      new_key_signature: SIG,
      old_key_signature: SIG,
    });
    expect(rotateKeyProblems({ ...base, oldKeySignature: "" })).toEqual(["old_key_signature_required"]);
    const glass = { ...base, oldKeySignature: "", breakGlass: true };
    expect(rotateKeyProblems(glass)).toEqual(["break_glass_reason_required"]);
    const glassOk = { ...glass, reason: "lost the agent disk" };
    expect(rotateKeyProblems(glassOk)).toEqual([]);
    expect(buildRotateKeyRequest("inst-1", glassOk)).toEqual({
      confirmation: "inst-1",
      reason: "lost the agent disk",
      new_public_key_b64: PK,
      new_key_signature: SIG,
      break_glass: true,
    });
    expect(rotateKeyProblems({ ...base, reason: "x" })).toContain("key_rotation_reason_required");
    expect(decommissionReasonValid("ab")).toBe(false);
    expect(decommissionReasonValid("retired")).toBe(true);
  });
});
