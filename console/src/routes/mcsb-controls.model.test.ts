// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { describe, expect, test } from "vitest";
import { fixtureFrameworkGuidance } from "./framework-guidance.fixture";
import {
  decodeMcsbControlDetail,
  decodeMcsbControlResponse,
  mcsbControlsHref,
  mcsbStateFromSearch,
} from "./mcsb-controls.model";

const CONTROL = {
  control_id: "DP-3",
  title: "Encrypt sensitive data in transit",
  domain: "DP",
  coverage: "partial",
  rule_count: 3,
  runtime_observation_count: 1,
  manual_evidence_count: 0,
} as const;

const BENCHMARK = {
  benchmark_version: "v1",
  title: "Microsoft Cloud Security Benchmark v1",
  status: "stable",
  control_import_status: "complete",
  control_count: 86,
  coverage_counts: { partial: 16, manual: 9, unmapped: 61 },
  policy_profiles: [{ profile_id: "mcsb-v1", policy_ref_count: 222 }],
} as const;

function response(controls: readonly unknown[] = [CONTROL]): unknown {
  return {
    benchmark: BENCHMARK,
    versions: [BENCHMARK],
    total: controls.length,
    filtered_total: controls.length,
    offset: 0,
    limit: 100,
    facets: { by_domain: { DP: controls.length }, by_coverage: { partial: controls.length } },
    controls,
    evaluation_source: "catalog_crosswalk",
  };
}

describe("MCSB controls contract", () => {
  test("binds the selected version and guide without deriving assessment from enablement", () => {
    const guidance = fixtureFrameworkGuidance("azure-mcsb", CONTROL.control_id);
    const raw = {
      ...CONTROL, benchmark_version: "v1", rule_ids: [], runtime_observation_ids: [], manual_evidence_refs: [],
      source: {}, evaluation_source: "catalog_crosswalk", guidance,
      guidance_source_revision: guidance.source_revision, guidance_source_digest: guidance.source_digest,
      enablement: { severity: "medium", default_enabled: true, enabled: false, source: "profile_override", mode: "shadow", execution_authority: false },
      severity_source: "fdai_default",
    };
    const detail = decodeMcsbControlDetail(raw, CONTROL.control_id, "v1");
    expect(detail.guidance).toEqual(guidance);
    expect(detail.severity_source).toBe("fdai_default");
    expect(detail.enablement?.enabled).toBe(false);
    expect(detail.assessment).toBeNull();
    expect(() => decodeMcsbControlDetail(raw, CONTROL.control_id, "v2-preview")).toThrow(/selected control or version/);
  });
  test("decodes coverage without inventing compliance status", () => {
    const decoded = decodeMcsbControlResponse(response());
    expect(decoded.controls[0]?.control_id).toBe("DP-3");
    expect(decoded.controls[0]?.coverage).toBe("partial");
    expect(decoded.evaluation_source).toBe("catalog_crosswalk");
  });

  test("rejects unknown coverage and duplicate ids", () => {
    expect(() => decodeMcsbControlResponse(response([{ ...CONTROL, coverage: "passed" }]))).toThrow(
      /unknown coverage/,
    );
    expect(() => decodeMcsbControlResponse(response([CONTROL, CONTROL]))).toThrow(/ids MUST be unique/);
  });

  test("decodes detail crosswalk references", () => {
    const detail = decodeMcsbControlDetail({
      ...CONTROL,
      benchmark_version: "v1",
      rule_ids: ["object-storage.https-only.required"],
      runtime_observation_ids: ["mysql-tls"],
      manual_evidence_refs: [],
      source: { source_url: "https://learn.microsoft.com/" },
      evaluation_source: "catalog_crosswalk",
    });
    expect(detail.rule_ids).toEqual(["object-storage.https-only.required"]);
  });
});

describe("MCSB shadow assessment contract", () => {
  const ASSESSMENT = {
    applicability: "applicable",
    evaluation_status: "evaluated",
    satisfaction: "failed",
    evaluated_at: "2026-10-08T00:00:00+00:00",
    evidence_complete: false,
    limitations: [],
  } as const;
  const SUMMARY = {
    status: "evaluated",
    framework_id: "azure-mcsb",
    last_evaluated_at: "2026-10-08T00:00:00+00:00",
    satisfaction_counts: { failed: 1 },
    execution_authority: false,
  } as const;

  test("decodes server-owned control state and treats an absent field as not connected", () => {
    const decoded = decodeMcsbControlResponse({
      ...(response([{ ...CONTROL, assessment: ASSESSMENT }]) as Record<string, unknown>),
      assessment_summary: SUMMARY,
    });
    expect(decoded.controls[0]?.assessment?.satisfaction).toBe("failed");
    expect(decoded.assessment_summary?.satisfaction_counts).toEqual({ failed: 1 });
    const legacy = decodeMcsbControlResponse(response());
    expect(legacy.controls[0]?.assessment).toBeNull();
    expect(legacy.assessment_summary).toBeNull();
  });

  test("rejects unknown satisfaction and authority-bearing summaries", () => {
    expect(() =>
      decodeMcsbControlResponse(response([{ ...CONTROL, assessment: { ...ASSESSMENT, satisfaction: "passed" } }])),
    ).toThrow(/unknown value passed/);
    expect(() =>
      decodeMcsbControlResponse({
        ...(response() as Record<string, unknown>),
        assessment_summary: { ...SUMMARY, execution_authority: true },
      }),
    ).toThrow(/no authority/);
  });

  test("decodes detail requirements with evidence roles", () => {
    const detail = decodeMcsbControlDetail({
      ...CONTROL,
      benchmark_version: "v1",
      rule_ids: [],
      runtime_observation_ids: [],
      manual_evidence_refs: [],
      source: {},
      evaluation_source: "catalog_crosswalk",
      assessment: {
        ...ASSESSMENT,
        requirements: [
          { kind: "artifact", ref: "mcsb-dp-3-control-evidence", evidence_role: "decisive", status: "unknown", limitations: [] },
          { kind: "rule", ref: "object-storage.https-only.required", evidence_role: "supporting_only", status: "failed", limitations: [] },
        ],
      },
      assessment_summary: SUMMARY,
    });
    expect(detail.assessment?.requirements.map((item) => item.evidence_role)).toEqual([
      "decisive",
      "supporting_only",
    ]);
    expect(() =>
      decodeMcsbControlDetail({
        ...CONTROL,
        benchmark_version: "v1",
        rule_ids: [],
        runtime_observation_ids: [],
        manual_evidence_refs: [],
        source: {},
        evaluation_source: "catalog_crosswalk",
        assessment: {
          ...ASSESSMENT,
          requirements: [{ kind: "rule", ref: "r", evidence_role: "advisory", status: "failed", limitations: [] }],
        },
      }),
    ).toThrow(/unknown value advisory/);
  });
});

describe("MCSB controls URL state", () => {
  test("round-trips version, filters, and selection", () => {
    const href = mcsbControlsHref(
      "v2-preview",
      { domain: "AI", coverage: "unmapped", q: "platform" },
      "AI-1",
    );
    const url = new URL(href, "https://console.example");
    expect(mcsbStateFromSearch(url.searchParams)).toEqual({
      version: "v2-preview",
      filters: { domain: "AI", coverage: "unmapped", q: "platform" },
      selected: "AI-1",
    });
  });
});
