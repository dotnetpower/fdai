// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { describe, expect, it } from "vitest";
import type { Release } from "./api";
import { editionOverviewPath, editionReleasePath } from "./operational-edition";
import { editionStage } from "./release-map.model";

function release(id: string, state: Release["state"], channels: string[], label = ""): Release {
  return {
    id, state, channels, label, manifest: "{}",
    digest: "a".repeat(64), signed_payload_sha256: "b".repeat(64),
    signature: null, signature_status: "unsigned", published_at: null, recalled_at: null,
  };
}

describe("operational Edition catalog projection", () => {
  const releases = [
    release("0.5.1", "published", ["DEV", "RELEASE"], "Lite Observe"),
    release("0.5.3", "published", ["DEV", "RELEASE_CANDIDATE"], "Standard SRE"),
    release("0.5.2", "draft", [], "Standard SRE"),
    release("0.5.4", "recalled", [], "Full Enterprise"),
  ];
  it("labels channel eligibility, not deployment success, and distinguishes blocked releases", () => {
    expect(releases.map((item) => editionStage(item))).toEqual(["RELEASE", "RC", "DRAFT", "RECALLED"]);
    expect(editionStage(releases[0]!, true)).toBe("BLOCKED");
    expect(editionStage(release("0.5.5", "published", ["custom-pilot"]))).toBe("custom-pilot");
    expect(editionStage(release("0.5.6", "published", []))).toBe("UNASSIGNED");
  });

  it("links straight to full topology and preserves the version on return", () => {
    expect(editionReleasePath("0.5.1")).toBe("#/edition/releases/0.5.1");
    expect(editionOverviewPath("0.5.1")).toBe("#/edition/selected/0.5.1");
  });
});
