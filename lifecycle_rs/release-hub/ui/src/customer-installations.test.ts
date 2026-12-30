// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { beforeEach, describe, expect, it, vi } from "vitest";
import { authenticatedFetch } from "../../../hub/ui/src/auth";
import {
  CustomerInstallationsError,
  getCustomerEntitlementRecipient,
  listCustomerInstallations,
  stageCustomerEntitlement,
} from "./customer-installations";

vi.mock("../../../hub/ui/src/auth", () => ({ authenticatedFetch: vi.fn() }));
const fetch = vi.mocked(authenticatedFetch);
const recipient = {
  installation_binding: "a".repeat(64),
  deployment_binding: "b".repeat(64),
  recipient_fingerprint: "c".repeat(64),
  public_key: "A".repeat(42) + "Q",
};
const envelope = {
  ciphertext: "A".repeat(24),
  deployment_binding: recipient.deployment_binding,
  ephemeral_public_key: recipient.public_key,
  installation_binding: recipient.installation_binding,
  nonce: "A".repeat(16),
  purpose: "fdai.installation-entitlement.transport.v1",
  recipient_fingerprint: recipient.recipient_fingerprint,
  schema_version: "fdai.lifecycle.entitlement-carrier.v1",
};
const canonical = JSON.stringify(envelope);
const carrierFile = (text: string) => new File([text], "carrier.json", { type: "application/json" });

beforeEach(() => fetch.mockReset());

describe("customer entitlement delivery", () => {
  it("requests and returns only the public receipt for the selected installation", async () => {
    fetch.mockResolvedValue(Response.json({ ...recipient, extra: "do not display" }));
    await expect(getCustomerEntitlementRecipient("customer/example")).resolves.toEqual(recipient);
    expect(fetch).toHaveBeenCalledWith(
      "/v1/customer-installations/customer%2Fexample/entitlement-recipient",
      expect.objectContaining({ signal: expect.any(AbortSignal) }),
    );
  });

  it("does not use a malformed recipient receipt", async () => {
    fetch.mockResolvedValue(Response.json({ ...recipient, public_key: "invalid" }));
    await expect(getCustomerEntitlementRecipient("example")).rejects.toThrow("Invalid entitlement recipient response.");
  });

  it("sends the original canonical file as the sole carrier string", async () => {
    fetch.mockResolvedValue(Response.json({ staged_at: "2026-01-01T00:00:00Z" }));
    await stageCustomerEntitlement("customer/example", carrierFile(canonical), recipient);
    expect(fetch).toHaveBeenCalledExactlyOnceWith(
      "/v1/customer-installations/customer%2Fexample/entitlement-delivery",
      expect.objectContaining({
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ carrier: canonical }),
      }),
    );
  });

  it("binds a pending replacement to the displayed carrier digest", async () => {
    const staged_carrier_digest = "d".repeat(64);
    fetch.mockResolvedValueOnce(Response.json({ ...recipient, staged_carrier_digest, delivery_reserved: false }));
    fetch.mockResolvedValueOnce(Response.json({ staged_at: "2026-01-01T00:00:00Z" }));
    const snapshot = await getCustomerEntitlementRecipient("customer/example");
    await stageCustomerEntitlement("customer/example", carrierFile(canonical), snapshot);
    expect(fetch).toHaveBeenLastCalledWith(
      "/v1/customer-installations/customer%2Fexample/entitlement-delivery",
      expect.objectContaining({ body: JSON.stringify({ carrier: canonical, expected_carrier_digest: staged_carrier_digest }) }),
    );
  });

  it.each([
    ["plaintext", "synthetic.noncarrier.sample"],
    ["JSON with an unexpected plaintext field", JSON.stringify({ ...envelope, token: "not-a-carrier" })],
    ["valid JSON with a trailing newline", `${canonical}\n`],
    ["duplicate field", canonical.replace('{"ciphertext":', '{"ciphertext":"duplicate","ciphertext":')],
    ["different installation binding", JSON.stringify({ ...envelope, installation_binding: "d".repeat(64) })],
  ])("rejects %s without sending it", async (_label, payload) => {
    await expect(stageCustomerEntitlement("example", carrierFile(payload), recipient)).rejects.toThrow(
      "Use a canonical entitlement carrier for this installation.",
    );
    expect(fetch).not.toHaveBeenCalled();
  });

  it("rejects files exceeding 16,384 bytes before reading them", async () => {
    const file = carrierFile("é".repeat(8193));
    const read = vi.spyOn(file, "text");
    await expect(stageCustomerEntitlement("example", file, recipient)).rejects.toThrow();
    expect(read).not.toHaveBeenCalled();
    expect(fetch).not.toHaveBeenCalled();
  });

  it("preserves HTTP status and server error detail for list failures", async () => {
    fetch.mockResolvedValueOnce(Response.json({ error: "Authorization header missing" }, { status: 401 }));
    await expect(listCustomerInstallations(0)).rejects.toMatchObject({
      status: 401,
      detail: "Authorization header missing",
    });

    fetch.mockResolvedValueOnce(Response.json(
      { error: "Name the people who may issue installation serials in FDAI_CUSTOMER_REGISTRY_ISSUER_IDS." },
      { status: 503 },
    ));
    let caught: unknown;
    try {
      await listCustomerInstallations(0);
    } catch (err) {
      caught = err;
    }
    expect(caught).toBeInstanceOf(CustomerInstallationsError);
    expect((caught as CustomerInstallationsError).status).toBe(503);
    expect((caught as CustomerInstallationsError).detail).toBe("Name the people who may issue installation serials in FDAI_CUSTOMER_REGISTRY_ISSUER_IDS.");
  });

  it("accepts a list with the full serial and one from a Hub that keeps only its end", async () => {
    const row = {
      installation_id: "ins-1", customer_name: "Example", label: "Test", serial_suffix: "WXYZ", issued_at: "t", expires_at: null,
      claimed_at: null, revoked_at: null, tenant_id: null, subscription_id: null,
      release_version: null, image_digest: null, observed_at: null, received_at: null,
    };
    const rows = [{ ...row, serial: "ABCD-EFGH-JKLM-WXYZ" }, row];
    fetch.mockResolvedValueOnce(Response.json(rows));
    await expect(listCustomerInstallations(0)).resolves.toEqual(rows);
    fetch.mockResolvedValueOnce(Response.json([{ ...row, serial: 7 }]));
    await expect(listCustomerInstallations(0)).rejects.toThrow("Invalid customer installation response.");
  });
});
