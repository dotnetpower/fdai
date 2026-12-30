// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { afterEach, describe, expect, it, vi } from "vitest";
import { isValidElement, toChildArray, type ComponentChildren } from "preact";
import { isInitialCatalog, requestCatalog, type Action, type Catalog } from "./api";
import { Channels, confirmedReturnRoute, currentPromotionTransition, isConfirmationDisabled, quickCreateReturnRoute, releaseHubSource, releaseNavGroup } from "./app";

const validConfirmation = {
  action: "renew" as Action,
  busy: false,
  channel: "",
  channelConfirmation: "",
  confirmation: "renew 3",
  customChannel: false,
  reason: "Reviewed current eligibility",
  target: "renew 3",
};

const catalog = (): Catalog => ({
  revision: 4,
  updated_at: "2026-10-24T10:00:00Z",
  expires_at: "2026-10-25T10:00:00Z",
  expired: false,
  key_id: "development",
  mode: "local-development",
  releases: [],
  channels: {},
  events: [],
});

function renderedText(children: ComponentChildren): string {
  return toChildArray(children).map((child) =>
    isValidElement(child)
      ? renderedText(child.props.children)
      : String(child),
  ).join("");
}

function renderedLinks(children: ComponentChildren): string[] {
  return toChildArray(children).flatMap((child) =>
    isValidElement(child)
      ? child.type === "a" ? [renderedText(child.props.children)] : renderedLinks(child.props.children)
      : [],
  );
}

describe("channel member presentation", () => {
  const release = (id: string, stencil: boolean): Catalog["releases"][number] => ({
    id, label: id, digest: "a".repeat(64), signed_payload_sha256: "b".repeat(64),
    signature: "signed", signature_status: "development-key-verified",
    state: "published", channels: ["RELEASE"], published_at: "2026-10-24T10:00:00Z",
    recalled_at: null,
    manifest: JSON.stringify({
      schema_version: stencil ? "fdai.application-release.v2" : "fdai.application-release.v1",
      release_id: id,
      ...(stencil ? { stencil: {
        stencil_id: "lite-observe-alert", stencil_digest: "c".repeat(64),
        enabled_workloads: ["console"], enabled_panel_ids: ["overview"],
      } } : {}),
    }),
  });

  it.each([
    ["en", "Stencil metadata not provided", "Stencil information does not determine channel membership."],
    ["ko", "Stencil 정보 없음", "Stencil 정보 유무와 채널 소속은 별개입니다."],
  ] as const)("shows newest members and missing metadata honestly in %s", (locale, missing, explanation) => {
    const data: Catalog = {
      ...catalog(),
      releases: [release("0.5.2", true), release("0.5.4", false), release("0.5.12", false)],
      channels: { RELEASE: ["0.5.2", "0.5.4", "0.5.12"] },
    };
    const original = JSON.stringify(data);
    const view = Channels({ catalog: data, locale });
    const text = renderedText(view);
    expect(renderedLinks(view)).toEqual(["Release 0.5.12", "Release 0.5.4", "Release 0.5.2"]);
    expect(text.split(missing)).toHaveLength(3);
    expect(text).toContain(explanation);
    expect(text).toContain("lite-observe-alert");
    expect(JSON.stringify(data)).toBe(original);
  });

  it("keeps recalled members visible without selecting them as the channel head", () => {
    const data: Catalog = {
      ...catalog(),
      releases: [release("0.5.4", true), { ...release("0.5.12", true), state: "recalled" }],
      channels: { RELEASE: ["0.5.4", "0.5.12"] },
    };
    const view = Channels({ catalog: data });
    const text = renderedText(view);
    expect(renderedLinks(view)).toEqual(["Release 0.5.12", "Release 0.5.4"]);
    expect(text).toContain("Channel head: Release 0.5.4");
    expect(text).toMatch(/Release 0\.5\.12\s+\/ Recalled/);
    expect(text).not.toContain("Stencil metadata not provided");
  });
});

describe("Release Hub data source", () => {
  it("links a loopback Hub to the production Hub, and never the other way", () => {
    for (const local of ["http://127.0.0.1:8022", "http://localhost:5173", "http://[::1]:8022"]) {
      expect(releaseHubSource(local)).toEqual({ mode: "local", alternate: "https://hub.msfdai.com/" });
    }
    expect(releaseHubSource("https://hub.msfdai.com")).toEqual({ mode: "production", alternate: null });
  });

  it("keeps other installations on their own Hub", () => {
    for (const other of ["https://hub.msfdai.com.example.invalid", "http://hub.msfdai.com"]) {
      expect(releaseHubSource(other)).toEqual({ mode: "current", alternate: null });
    }
  });
});

describe("grouped navigation with retained legacy routes", () => {
  it("maps existing bookmarks and Edition detail routes to three navigation groups", () => {
    for (const route of ["/edition", "/edition/new", "/edition/releases/0.5.2", "/edition/selected/0.5.2", "/stencils", "/releases", "/releases/0.5.2"]) {
      expect(releaseNavGroup(route)).toBe("/edition");
    }
    expect(releaseNavGroup("/channels")).toBe("/channels");
    expect(releaseNavGroup("/deployment-requests")).toBe("/channels");
    expect(releaseNavGroup("/customer-installations")).toBe("/channels");
    expect(releaseNavGroup("/trust")).toBe("/trust");
    expect(releaseNavGroup("/activity")).toBe("/trust");
    expect(releaseNavGroup("/unknown")).toBeNull();
  });

  describe("one-click promotion freshness", () => {
    const release: Catalog["releases"][number] = {
      id: "1.0.0", label: "Candidate", manifest: "{}", digest: "a".repeat(64),
      signed_payload_sha256: "b".repeat(64), signature: "signed",
      signature_status: "development-key-verified", state: "published",
      channels: ["DEV"], published_at: "2026-10-24T10:00:00Z", recalled_at: null,
    };

    it("uses the current stage only when it matches the stage shown to the operator", () => {
      expect(currentPromotionTransition(release, { ...catalog(), releases: [release] })).toEqual({
        sourceChannel: "DEV", targetChannel: "RELEASE_CANDIDATE",
      });
    });

    it("rejects a changed, recalled, or missing release rather than promoting the next stage", () => {
      for (const releases of [
        [{ ...release, channels: ["DEV", "RELEASE_CANDIDATE"] }],
        [{ ...release, state: "recalled" as const }],
        [],
      ]) {
        expect(() => currentPromotionTransition(release, { ...catalog(), releases })).toThrow(/Release stage changed/);
      }
    });
  });

  it("returns successful create and confirmed changes to their originating workflow", () => {
    expect(quickCreateReturnRoute("/edition/new", "0.5.3")).toBe("/edition/selected/0.5.3");
    expect(quickCreateReturnRoute("/stencils", "0.5.3")).toBe("/releases");
    expect(confirmedReturnRoute("/edition/new", "0.5.3", "register")).toBe("/edition/releases/0.5.3");
    expect(confirmedReturnRoute("/edition/releases/0.5.2", "0.5.2", "promote")).toBe("/edition/releases/0.5.2");
    expect(confirmedReturnRoute("/releases/0.5.2", "0.5.2", "publish")).toBe("/releases/0.5.2");
    expect(confirmedReturnRoute("/trust", "", "renew")).toBe("/trust");
  });
});

afterEach(() => {
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

describe("initial catalog evidence", () => {
  const initial = (): Catalog => ({ ...catalog(), revision: 0, expired: true });

  it("distinguishes an untouched empty store without changing its expiry", () => {
    const data = initial();
    expect(isInitialCatalog(data)).toBe(true);
    expect(data.expired).toBe(true);
    expect(data.expires_at).toBe("2026-10-25T10:00:00Z");
  });

  it("never hides expiry after renewal, registration, publication, or recall", () => {
    expect(isInitialCatalog({ ...initial(), revision: 1 })).toBe(false);
    expect(isInitialCatalog({ ...initial(), events: [{
      revision: 1, release_id: "catalog", action: "renew", reason: "Reviewed",
      channel: null, occurred_at: "2026-10-24T11:00:00Z",
    }] })).toBe(false);
    expect(isInitialCatalog({ ...initial(), releases: [{
      id: "1.0.0", label: "Registered", manifest: "{}", digest: "a".repeat(64),
      signed_payload_sha256: "b".repeat(64), signature: null, signature_status: "unsigned",
      state: "draft", channels: [], published_at: null, recalled_at: null,
    }] })).toBe(false);
    expect(isInitialCatalog({ ...initial(), channels: { DEV: ["1.0.0"] } })).toBe(false);
  });
});

describe("confirmation retry state", () => {
  it("requires a fresh reason and confirmation for a retained registration target", () => {
    const state = { ...validConfirmation, action: "register" as Action, target: "2.0.0", reason: "", confirmation: "" };
    expect(isConfirmationDisabled(state)).toBe(true);
    expect(isConfirmationDisabled({ ...state, reason: "Reviewed after readback" })).toBe(true);
    expect(isConfirmationDisabled({ ...state, confirmation: "2.0.0" })).toBe(true);
    expect(isConfirmationDisabled({ ...state, reason: "Reviewed after readback", confirmation: "2.0.0" })).toBe(false);
  });

  it("keeps in-flight and validation failures disabled", () => {
    expect(isConfirmationDisabled({ ...validConfirmation, busy: true })).toBe(true);
    expect(isConfirmationDisabled({ ...validConfirmation, confirmation: "renew 2" })).toBe(true);
    expect(isConfirmationDisabled({ ...validConfirmation, target: "" })).toBe(true);
    expect(isConfirmationDisabled({ ...validConfirmation, reason: "  " })).toBe(true);
    expect(isConfirmationDisabled({
      ...validConfirmation,
      action: "contribute",
      channel: "custom-pilot",
      channelConfirmation: "custom-other",
      customChannel: true,
    })).toBe(true);
  });

  it("allows a failed request to be retried successfully", async () => {
    const fetch = vi.fn()
      .mockResolvedValueOnce({
        ok: false,
        status: 409,
        json: async () => ({ error: "Catalog changed." }),
      })
      .mockResolvedValueOnce({ ok: true, status: 200, json: async () => catalog() });
    vi.stubGlobal("fetch", fetch);

    let error = "";
    try {
      await requestCatalog("/v1/catalog/renew", {
        revision: 3,
        confirmation: "renew 3",
        reason: validConfirmation.reason,
      });
    } catch (failure) {
      error = failure instanceof Error ? failure.message : "Request failed.";
    }

    expect(error).toBe("Catalog changed.");
    expect(isConfirmationDisabled(validConfirmation)).toBe(false);
    await expect(requestCatalog("/v1/catalog/renew", {
      revision: 3,
      confirmation: "renew 3",
      reason: validConfirmation.reason,
    })).resolves.toEqual(catalog());
    expect(fetch).toHaveBeenCalledTimes(2);
  });
});
