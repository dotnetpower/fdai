// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { afterEach, describe, expect, it, vi } from "vitest";
import { getDefaultRequestTimeout, HUB_AUTH_REQUIRED_EVENT, request, setDefaultRequestTimeout } from "./api";

afterEach(() => {
  vi.unstubAllGlobals();
  setDefaultRequestTimeout(15_000);
});

describe("api request()", () => {
  it("bounds calls without their own signal by the configurable default timeout", async () => {
    const seen: (AbortSignal | null | undefined)[] = [];
    vi.stubGlobal("fetch", async (_path: string, init?: RequestInit) => {
      seen.push(init?.signal);
      return new Response(JSON.stringify({ ok: true }), { status: 200 });
    });
    setDefaultRequestTimeout(1234);
    expect(getDefaultRequestTimeout()).toBe(1234);
    await expect(request<{ ok: boolean }>("/v1/x")).resolves.toEqual({ ok: true });
    expect(seen[0]).toBeInstanceOf(AbortSignal);
  });

  it("raises one central auth-required event on 401/403", async () => {
    const events: unknown[] = [];
    const target = new EventTarget();
    target.addEventListener(HUB_AUTH_REQUIRED_EVENT, (event) => events.push((event as CustomEvent).detail));
    vi.stubGlobal("window", target);
    vi.stubGlobal("fetch", async () => new Response(JSON.stringify({ error: "token_expired" }), { status: 401 }));
    await expect(request("/v1/x")).rejects.toMatchObject({ status: 401, reasonCode: "token_expired" });
    expect(events).toEqual([{ status: 401, reasonCode: "token_expired" }]);
  });

  it("separates a denied operator from rejected evidence on 403", async () => {
    const events: unknown[] = [];
    const target = new EventTarget();
    target.addEventListener(HUB_AUTH_REQUIRED_EVENT, (event) => events.push((event as CustomEvent).detail));
    vi.stubGlobal("window", target);
    let error = "";
    vi.stubGlobal("fetch", async () => new Response(JSON.stringify({ error }), { status: 403 }));
    for (error of [
      "bundle_signature_invalid", "old_key_signature_required", "enrollment_proof_stale",
      "installation_public_key_missing", "dev_channel_requires_vendor_key",
    ]) await expect(request("/v1/x")).rejects.toMatchObject({ status: 403, reasonCode: error });
    expect(events).toEqual([]);
    for (error of ["untrusted_origin", "local_operator_identity_unverified", "remote_direct_update_disabled"]) {
      await expect(request("/v1/x")).rejects.toMatchObject({ status: 403, reasonCode: error });
    }
    expect(events).toHaveLength(3);
  });
});
