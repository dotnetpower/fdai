// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { describe, expect, test } from "vitest";
import { buildMcsbV2Guidance, mcsbDisplayTitle, resolveMcsbAiTaxonomy } from "./mcsb-v2-guidance";
import { EMPTY_MSRC_CSAF_FILTERS, PINNED_MSRC_CSAF_CATALOG, filterMsrcCsafRows } from "./msrc-csaf-controls.model";
import {
  buildMsrcCsafGuidance,
  computeCvePriorityTier,
  msrcCsafDisplayTitle,
  parseCvssVector,
  summarizeAttackSurface,
} from "./msrc-csaf-guidance";
import { PACKAGED_REFERENCE_IMAGES, frameworkDisplayTitle, resolveControlReferenceImage, resolveMcsbControlAuthoredGuidance } from "./reference-images.catalog";
import { ACTIVE_RULE_GUIDANCE_SPECS, buildRuleGuidance, formatRuleResourceType, ruleDisplayTitle } from "./rule-catalog-guidance";
import type { RuleDetailDto } from "./rule-catalog-types";
import { formatGuidanceMarkdownBrief } from "./wara-guidance";
import { guidanceColumns } from "./wara-guidance-diagram";
import { guidanceMissingKoreanFields } from "./wara-guidance.model";

function sampleRuleDetail(overrides: Partial<RuleDetailDto> = {}): RuleDetailDto {
  return {
    id: "kubernetes-node-pool.multi-zone",
    title: "Require multi-zone kubernetes-node-pool",
    origin: "active",
    version: "1.0.0",
    source: "waf",
    severity: "high",
    category: "reliability",
    resource_type: "kubernetes-node-pool",
    check_logic: {
      kind: "rego",
      reference: "policies/kubernetes/multi_zone_node_pool.rego",
    },
    remediation: {
      template_ref: "remediation/kubernetes/multi_zone_node_pool.tftpl",
      cost_impact_monthly_usd: 0,
    },
    remediates: "remediate.enable-zone-redundancy",
    provenance: {
      source_url: "https://learn.microsoft.com/en-us/azure/aks/reliability-availability-zones-configure",
      source_version: "1.0.0",
      resolved_ref: "a".repeat(40),
      content_hash: `sha256:${"b".repeat(64)}`,
      license: "MIT",
      redistribution: "embeddable",
      retrieved_at: "2026-07-06T00:00:00Z",
      mapped_by: null,
    },
    schema_version: "2.0.0",
    alternatives: [],
    parameters: {},
    applies_to: { resource_types: ["kubernetes-node-pool"] },
    check_logic_body: "package fdai.kubernetes.multi_zone_node_pool",
    remediation_body: "resource \"azurerm_kubernetes_cluster_node_pool\" {}",
    explanation: {
      title: "Require multi-zone kubernetes-node-pool",
      description: "A kubernetes-node-pool MUST span at least two availability zones.",
      source: "rego_metadata",
      details: {
        evaluated_properties: "property.kubernetes-node-pool.availability_zones",
        trigger_signals: "resource.configuration.observed",
      },
    },
    ...overrides,
  };
}

describe("rule, MCSB v2-preview, and MSRC CSAF illustrated guidance", () => {
  test("covers all 52 shipped active detection rules with complete Korean titles and diagrams", () => {
    expect(Object.keys(ACTIVE_RULE_GUIDANCE_SPECS).length).toBeGreaterThanOrEqual(52);
    const detail = sampleRuleDetail();
    expect(ruleDisplayTitle(detail, "en")).toBe("Require multi-zone kubernetes-node-pool");
    expect(ruleDisplayTitle(detail, "ko")).toContain("노드 풀");
    const guidance = buildRuleGuidance(detail);
    expect(guidanceMissingKoreanFields(guidance)).toBe(0);
    expect(guidance.diagram.nodes).toHaveLength(5);
    expect(guidance.diagram.edges).toHaveLength(5);
    expect(guidance.reference_image).toBeUndefined();
  });

  test("synthesizes bilingual titles and diagrams for collected kube_bench and azure_policy rules", () => {
    const kubeRule = sampleRuleDetail({
      id: "kube-bench.ack-1.0.1-1-10.ensure-that-the-container-network-interface-file-ownership-is-set-to-root-root-m",
      title: "CIS ack-1.0 1.1.10: Ensure that the container network interface file ownership is set to root:root",
      origin: "collected",
      source: "kube_bench",
      resource_type: "kubernetes-cluster.control-plane",
      explanation: {
        title: "CIS ack-1.0 1.1.10: Ensure that the container network interface file ownership is set to root:root",
        description: null,
        source: "kube_bench",
        details: {},
      },
    });
    expect(ruleDisplayTitle(kubeRule, "ko")).toContain("CIS");
    const kubeGuidance = buildRuleGuidance(kubeRule);
    expect(guidanceMissingKoreanFields(kubeGuidance)).toBe(0);
    expect(kubeGuidance.diagram.nodes).toHaveLength(5);
  });

  test("builds complete bilingual guidance and AI security diagrams for MCSB v2-preview controls", () => {
    const aiControl = {
      control_id: "AI-1",
      title: "Ensure use of approved models",
      domain: "AI",
      coverage: "unmapped" as const,
      rule_count: 0,
      runtime_observation_count: 0,
      manual_evidence_count: 0,
      benchmark_version: "v2-preview" as const,
      rule_ids: [],
      runtime_observation_ids: [],
      manual_evidence_refs: [],
      source: {
        source_url: "https://learn.microsoft.com/en-us/security/benchmark/azure/mcsb-v2-artificial-intelligence-security",
        resolved_ref: "c64089dd41fe72aedea1044686c89fa1668c501d",
      },
      evaluation_source: "catalog-crosswalk",
      assessment: null,
      assessment_summary: null,
    };
    expect(mcsbDisplayTitle("v2-preview", aiControl, "ko")).toContain("승인된 AI 모델");
    const guidance = buildMcsbV2Guidance(aiControl);
    expect(guidanceMissingKoreanFields(guidance)).toBe(0);
    expect(guidance.diagram.kind).toBe("mcsb-v2-ai-security");
    expect(guidance.diagram.nodes).toHaveLength(5);
    expect(guidance.reference_image).toBeUndefined();
    const authored = resolveMcsbControlAuthoredGuidance("IM-3")!;
    const identityGuidance = buildMcsbV2Guidance({
      ...aiControl, control_id: "IM-3", domain: "IM", title: "Manage application identities",
      rule_ids: ["identity.managed-identity"],
    });
    expect(identityGuidance.rationale.en).toContain(authored.mechanism.en);
    expect(identityGuidance.rationale.ko).toContain(authored.mechanism.ko);
    expect(identityGuidance.configuration.before[0]).toEqual(authored.before);
    expect(identityGuidance.configuration.after[0]).toEqual(authored.after);
    expect(identityGuidance.verification_steps[0]).toEqual(authored.verify);
    expect(identityGuidance.configuration.after[1]!.en).toContain("identity.managed-identity");
    expect(identityGuidance.reference_image).toBeUndefined();
  });

  test("builds MSRC CSAF 2.0 bilingual titles, CVSS vector breakdowns, and Pantheon defense diagrams", () => {
    const row = PINNED_MSRC_CSAF_CATALOG.rows[0]!;
    const titleKo = msrcCsafDisplayTitle(row, "ko");
    expect(titleKo).not.toBe(row.title);
    const cvss = parseCvssVector(row.cvss_vector);
    expect(cvss.length).toBeGreaterThanOrEqual(6);
    const guidance = buildMsrcCsafGuidance(row, PINNED_MSRC_CSAF_CATALOG.source_revision);
    expect(guidanceMissingKoreanFields(guidance)).toBe(0);
    expect(guidance.diagram.kind).toBe("msrc-csaf-defense-flow");
    expect(guidance.diagram.nodes).toHaveLength(5);
    expect(guidance.reference_image).toBeUndefined();
  });

  test("limits packaged reference images to WARA and preserves synthetic test titles", () => {
    const image = PACKAGED_REFERENCE_IMAGES["vmbackup-architecture"]!;
    expect(resolveControlReferenceImage("azure-wara", "vmbackup-architecture")).toBe(image);
    expect(resolveControlReferenceImage("azure-wara", image.asset_id)).toBe(image);
    expect(resolveControlReferenceImage("azure-wara", "unreviewed-image")).toBeUndefined();
    for (const scope of ["azure-waf", "azure-caf", "azure-mcsb", "mcsb-v2-preview", "msrc-csaf", "rule"] as const) {
      expect(resolveControlReferenceImage(scope, "vmbackup-architecture"), scope).toBeUndefined();
    }
    expect(resolveControlReferenceImage("azure-waf", "RE:09")).toBeUndefined();
    expect(resolveControlReferenceImage("azure-caf", "landing-zone.network-connectivity")).toBeUndefined();
    expect(resolveControlReferenceImage("azure-mcsb", "NS-6")).toBeUndefined();
    expect(
      frameworkDisplayTitle("azure-waf", { control_id: "RE:01", title: "Source control title" }, "ko"),
    ).toBe("Source control title");
    expect(
      ruleDisplayTitle(
        {
          id: "azure-builtin.apimanagement.vnet",
          title: "API Management services should use a virtual network",
        },
        "ko",
      ),
    ).toContain("가상 네트워크(VNet) 통합 필요");
    expect(
      ruleDisplayTitle(
        {
          id: "kube-bench.aks-1.0.1-2-1.ensure-that-the-anonymous-auth-argument-is-set-to-false-a",
          title: "CIS aks-1.0 1.2.1: Ensure that the --anonymous-auth argument is set to false",
        },
        "ko",
      ),
    ).toContain("익명 인증 비활성화");
  });

  test("computes CISA KEV / exploitability priority tiers, attack surface summaries, OWASP LLM mappings, and markdown briefs", () => {
    const row = PINNED_MSRC_CSAF_CATALOG.rows[0]!;
    expect(["P0", "P1", "P2", "P3"]).toContain(computeCvePriorityTier(row));
    const surface = summarizeAttackSurface("CVSS:3.1/AV:N/AC:L/PR:N/UI:N/S:C/C:H/I:H/A:H");
    expect(surface.tone).toBe("danger");
    expect(surface.summary.ko).toContain("원격 네트워크");
    expect(filterMsrcCsafRows(PINNED_MSRC_CSAF_CATALOG.rows.slice(0, 50), { ...EMPTY_MSRC_CSAF_FILTERS, q: "P0" }).length).toBeGreaterThan(0);

    for (const id of ["AI-1", "AI-2", "AI-3", "AI-4", "AI-5", "AI-6", "AI-7"]) {
      const taxonomy = resolveMcsbAiTaxonomy(id);
      expect(taxonomy?.owaspLlmRef).toContain("OWASP LLM");
      expect(taxonomy?.mitreAtlasRef).toContain("AML.T");
    }

    const detail = sampleRuleDetail({
      parameters: { kube_bench_audit: "ps -ef | grep kube-apiserver" },
    });
    const guidance = buildRuleGuidance(detail);
    const brief = formatGuidanceMarkdownBrief(detail.id, guidance, "ko");
    expect(brief).toContain(`# [${detail.id}]`);
    expect(brief).toContain("ps -ef | grep kube-apiserver");

    expect(
      ruleDisplayTitle(
        {
          id: "azure-builtin.deprecated.vm",
          title: "[Deprecated]: Audit virtual machines",
        },
        "ko",
      ),
    ).toContain("[사용 중단됨(Deprecated)]");
    expect(
      ruleDisplayTitle(
        {
          id: "azure-builtin.preview.ai",
          title: "[Preview]: Azure AI services should disable public network access",
        },
        "ko",
      ),
    ).toContain("[미리 보기(Preview)]");
    expect(formatRuleResourceType("-current--resourcetype---")).toBe("azure.resource");
    expect(formatRuleResourceType("compute.vm-scale-set")).toBe("compute.vm-scale-set");
    expect(guidanceColumns(guidance.diagram).map((col) => col.map((n) => n.id))).toEqual([
      ["subject"],
      ["configuration", "remediation"],
      ["evidence"],
      ["outcome"],
    ]);
    for (const ruleId of Object.keys(ACTIVE_RULE_GUIDANCE_SPECS)) {
      const resourceType = ruleId.split(".")[0]!;
      expect(resolveControlReferenceImage("rule", ruleId, resourceType), ruleId).toBeUndefined();
    }
    expect(msrcCsafDisplayTitle({ title: "AKS Node Image Elevation of Privilege" }, "ko")).toBe(
      "AKS 노드 이미지 권한 상승(EoP) 취약점",
    );
  });
});
