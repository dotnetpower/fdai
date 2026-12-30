// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { afterEach, describe, expect, it, vi } from "vitest";
import {
  connectionChange,
  hasCatalogTrustSource,
  provisionFromReleaseHub,
  releaseHubConfirmation,
} from "./routes/release-connection";
import { signingKeyApprovalPayload, signingKeyConfirmation } from "./routes/catalog";

afterEach(() => vi.unstubAllGlobals());

describe("Release Hub connection approval", () => {
  it("binds the exact endpoint and revision", () => {
    expect(connectionChange("http://localhost:8091/", 3, "Reviewed source")).toEqual({
      endpoint: "http://localhost:8091",
      revision: 3,
      reason: "Reviewed source",
      confirmation: "connect release hub http://localhost:8091 3",
    });
    expect(releaseHubConfirmation("http://localhost:8099", 3))
      .not.toBe(releaseHubConfirmation("http://localhost:8091", 3));
    expect(releaseHubConfirmation("http://localhost:8091", 2))
      .not.toBe(releaseHubConfirmation("http://localhost:8091", 3));
  });

  it("resets explicitly instead of substituting an endpoint on failure", () => {
    expect(connectionChange(null, 4, "Restore local default")).toEqual({
      endpoint: null, revision: 4, reason: "Restore local default",
      confirmation: "connect release hub local-default 4",
    });
  });

  it("does not turn a saved or default endpoint into catalog trust", () => {
    const connection = {
      endpoint: "http://127.0.0.1:8091", configured_endpoint: null, revision: 0,
      source: "local-default" as const, editable: true, requires_migration: false,
    };
    expect(hasCatalogTrustSource(connection)).toBe(false);
    expect(hasCatalogTrustSource({ ...connection, source: "saved" })).toBe(false);
    expect(hasCatalogTrustSource({ ...connection, source: "environment" })).toBe(false);
    expect(hasCatalogTrustSource({ ...connection, source: "deployment" })).toBe(true);
  });

  it("requests a Plan without claiming that the installation applied it", async () => {
    const fetcher = vi.fn().mockResolvedValue(new Response(JSON.stringify({
      installation_id: "installation-alpha",
      release_id: "0.5.2",
      plan_id: "plan-1",
      outcome: "issued",
      endpoint: "https://hub.example",
      stencil_id: "lite-observe-alert",
      enabled_workloads: ["core-control-plane", "operator-service"],
      enabled_panel_count: 16,
      component_digests: {},
      digest_verified: true,
      plan_issued_at: "2026-11-10T00:00:00Z",
      apply_required: true,
      effect_verified: false,
    })));
    vi.stubGlobal("fetch", fetcher);

    await provisionFromReleaseHub("installation-alpha", "0.5.2");

    expect(fetcher).toHaveBeenCalledOnce();
    const [path, init] = fetcher.mock.calls[0] as [string, RequestInit];
    expect(path).toBe("/v1/release-hub/provision");
    expect(init.method).toBe("POST");
    expect(JSON.parse(String(init.body))).toEqual({
      installation_id: "installation-alpha",
      release_id: "0.5.2",
      apply_state: false,
    });
  });

  it("forwards an explicitly selected channel when provisioning from Release Hub", async () => {
    const fetcher = vi.fn().mockResolvedValue(new Response(JSON.stringify({
      installation_id: "installation-alpha",
      release_id: "0.5.2",
      plan_id: "plan-2",
      outcome: "issued",
      endpoint: "https://hub.example",
      stencil_id: "lite-observe-alert",
      enabled_workloads: ["core-control-plane"],
      enabled_panel_count: 16,
      component_digests: {},
      digest_verified: true,
      plan_issued_at: "2026-11-10T00:00:00Z",
      apply_required: true,
      effect_verified: false,
    })));
    vi.stubGlobal("fetch", fetcher);

    await provisionFromReleaseHub("installation-alpha", "0.5.2", "RELEASE");

    const [, init] = fetcher.mock.calls[0] as [string, RequestInit];
    expect(JSON.parse(String(init.body))).toEqual({
      installation_id: "installation-alpha",
      release_id: "0.5.2",
      apply_state: false,
      channel: "RELEASE",
    });
  });

  it.each([
    "https://user:password@example.com", "https://example.com/catalog",
    "https://example.com?token=value", "https://example.com#fragment", "not a URL",
  ])("does not silently remove unsafe endpoint input: %s", (endpoint) => {
    expect(() => connectionChange(endpoint, 0, "Reviewed source")).toThrow();
  });

  it("builds signing public key approval and rotation payloads explicitly", () => {
    expect(signingKeyConfirmation(" f5628e0ef8b19d29 ")).toBe("approve-key f5628e0ef8b19d29");
    expect(signingKeyApprovalPayload({
      keyId: " f5628e0ef8b19d29 ",
      publicKeyB64: " jT2wdTLfB1nXCKVoythUVr0vk1hga6iGmS/3sfMX5YU= ",
      reason: " Verified on Release Hub Trust page ",
      confirmation: " approve-key f5628e0ef8b19d29 ",
    })).toEqual({
      key_id: "f5628e0ef8b19d29",
      public_key_b64: "jT2wdTLfB1nXCKVoythUVr0vk1hga6iGmS/3sfMX5YU=",
      reason: "Verified on Release Hub Trust page",
      confirmation: "approve-key f5628e0ef8b19d29",
    });

    expect(signingKeyApprovalPayload({
      keyId: "1111222233334444",
      publicKeyB64: "new-public-key-b64",
      reason: "Scheduled rotation",
      confirmation: "approve-key 1111222233334444",
      existingKeyId: "f5628e0ef8b19d29",
      existingPublicKeyB64: "old-public-key-b64",
    })).toEqual({
      key_id: "1111222233334444",
      public_key_b64: "new-public-key-b64",
      reason: "Scheduled rotation",
      confirmation: "approve-key 1111222233334444",
      replace_existing: true,
      previous_key_id: "f5628e0ef8b19d29",
    });
  });
});
