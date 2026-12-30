// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { describe, expect, test } from "vitest";
import { decodeWaraResponse, waraDisplayTitle, waraHref, waraStateFromSearch } from "./wara-controls.model";

const CONTROL = {
  id: "00000000-0000-0000-0000-000000000001",
  title: "Use availability zones",
  recommendation_control: "HighAvailability",
  impact: "High",
  resource_type: "Microsoft.Compute/virtualMachines",
  lifecycle: "active",
  product_group_verified: true,
  automation_available: false,
  mapping_disposition: "manual_evidence",
  mapping_state: "unmapped",
  applicability: "unknown",
  evaluation_status: "not_evaluated",
  satisfaction: "unknown",
  evaluation_scope: null,
  evaluated_at: null,
  evidence_complete: false,
  evidence_refs: [],
  evidence_digests: [],
  source_url: "https://example.test/aprl/recommendations.yaml",
  source_revision: "1".repeat(40),
  source_version: "2026-08-24",
  retrieved_at: "2026-08-31T00:00:00Z",
  source_path: "azure-resources/example/recommendations.yaml",
  source_digest: `sha256:${"a".repeat(64)}`,
  source_license: "MIT",
  learn_more_name: "Reliability guidance",
  learn_more_url: "https://learn.microsoft.com/azure/reliability",
  query_digest: null,
  evaluator_ref: null,
  manual_evidence: {
    kind: "expert_assessment",
    authoritative_producer: "workload-evidence-owner",
    scope_contract: "exact-workload-and-resource-scope",
    freshness_ceiling_seconds: 2_592_000,
    accountable_owner_slot: "workload-reliability-owner",
    blocked_reason: null,
  },
  workload_tags: [],
  limitations: ["manual_evidence_required"],
  execution_authority: false,
} as const;

function response(controls: readonly unknown[] = [CONTROL]): unknown {
  return {
    total: controls.length,
    filtered_total: controls.length,
    offset: 0,
    limit: 100,
    facets: {
      by_resource_type: { [CONTROL.resource_type]: controls.length },
      by_lifecycle: { active: controls.length },
      by_automation_available: { false: controls.length },
      by_satisfaction: { unknown: controls.length },
    },
    controls,
    inventory: {
      active_recommendations: controls.length,
      disabled_recommendations: 0,
      resource_types: 1,
      automated_recommendations: 0,
      manual_recommendations: controls.length,
    },
    evaluation_source: "not_connected",
    source_revision: "1".repeat(40),
    crosswalk_digest: `sha256:${"b".repeat(64)}`,
  };
}

describe("WARA control contract", () => {
  test("shows the server-attached Korean title only in Korean and falls back to the source title", () => {
    const withTitle = decodeWaraResponse(response([{ ...CONTROL, title_ko: "가용성 영역 사용" }])).controls[0]!;
    expect(withTitle.title_ko).toBe("가용성 영역 사용");
    expect(waraDisplayTitle(withTitle, "ko")).toBe("가용성 영역 사용");
    expect(waraDisplayTitle(withTitle, "en")).toBe("Use availability zones");
    const without = decodeWaraResponse(response()).controls[0]!;
    expect(without.title_ko).toBeNull();
    expect(waraDisplayTitle(without, "ko")).toBe("Use availability zones");
    expect(() => decodeWaraResponse(response([{ ...CONTROL, title_ko: 7 }]))).toThrow();
  });

  test("keeps catalog, mapping, evaluation, and satisfaction independent", () => {
    const decoded = decodeWaraResponse(response());
    expect(decoded.controls[0]?.lifecycle).toBe("active");
    expect(decoded.controls[0]?.mapping_disposition).toBe("manual_evidence");
    expect(decoded.controls[0]?.evaluation_status).toBe("not_evaluated");
    expect(decoded.controls[0]?.satisfaction).toBe("unknown");
    expect(decoded.controls[0]?.source_url).toContain("/aprl/");
    expect(decoded.controls[0]?.manual_evidence?.kind).toBe("expert_assessment");
    expect(decoded.controls[0]?.manual_evidence?.role).toBe("required");
    expect(decoded.inventory.active_recommendations).toBe(1);
  });

  test("preserves optional manual fallback without changing automation or satisfaction", () => {
    const decoded = decodeWaraResponse(response([{
      ...CONTROL,
      automation_available: true,
      manual_evidence: { ...CONTROL.manual_evidence, role: "fallback" },
    }]));
    expect(decoded.controls[0]?.manual_evidence?.role).toBe("fallback");
    expect(decoded.controls[0]?.automation_available).toBe(true);
    expect(decoded.controls[0]?.satisfaction).toBe("unknown");
    expect(() => decodeWaraResponse(response([{
      ...CONTROL,
      manual_evidence: { ...CONTROL.manual_evidence, role: "execute" },
    }]))).toThrow(/manual_evidence.role/);
  });

  test("rejects any execution authority", () => {
    expect(() => decodeWaraResponse(response([{ ...CONTROL, execution_authority: true }]))).toThrow(
      /cannot grant execution authority/,
    );
  });

  test("rejects duplicate recommendation ids", () => {
    expect(() => decodeWaraResponse(response([CONTROL, CONTROL]))).toThrow(/ids MUST be unique/);
  });

  test("rejects large guidance on list rows instead of silently carrying detail payloads", () => {
    expect(() => decodeWaraResponse(response([{ ...CONTROL, guidance: {} }]))).toThrow(/detail only/);
    expect(decodeWaraResponse(response([{ ...CONTROL, guidance: null }])).controls[0]).not.toHaveProperty("guidance");
  });

  test("rejects malformed manual evidence", () => {
    expect(() => decodeWaraResponse(response([{
      ...CONTROL,
      manual_evidence: { ...CONTROL.manual_evidence, freshness_ceiling_seconds: -1 },
    }]))).toThrow(/freshness_ceiling_seconds MUST be a non-negative integer/);
  });
});

describe("WARA URL state", () => {
  test("round-trips the complete filter state", () => {
    const filters = {
      resource_type: "Microsoft.Compute/virtualMachines",
      recommendation_control: "HighAvailability",
      impact: "High",
      lifecycle: "active",
      product_group_verified: "true",
      automation_available: "false",
      mapping_disposition: "manual_evidence",
      applicability: "unknown",
      evaluation_status: "not_evaluated",
      satisfaction: "unknown",
      q: "zones",
    };
    const href = waraHref(filters, CONTROL.id, 50);
    const url = new URL(href, "https://console.example");
    expect(waraStateFromSearch(url.searchParams)).toEqual({
      filters,
      selected: CONTROL.id,
      offset: 50,
    });
  });
});
