// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { readFileSync } from "node:fs";
import { describe, expect, test } from "vitest";
import {
  adjacentOversightView,
  groupCoverageFindings,
  oversightViewFromSegment,
  viewRequiresStewardship,
} from "./agent-oversight-views";
import { PANTHEON } from "./agents.model";
import { decodeStewardship } from "./handover";

function stewardshipPayload() {
  return {
    map: {
      version: 1,
      maintainers: ["maintainer-1"],
      maintainer_count: 1,
      hop_timeout_seconds: 900,
      over_assigned_max: 5,
      agents: PANTHEON.map(({ name }) => ({
        name,
        autonomous: false,
        accept_autonomous_reason: null,
        bus_factor: 1,
        stewards: [{ kind: "user", id: `${name}-steward`, responsibility: "accountable" }],
      })),
    },
    coverage: {
      is_clean: true,
      total_agents: 15,
      autonomous_agents: 0,
      maintainer_count: 1,
      findings: [] as Array<{
        code: string;
        severity: string;
        message: string;
        agent: string | null;
      }>,
    },
    identity_health: {
      status: "not_configured",
      checked_at: null,
    },
  };
}

function stewardshipV2Payload() {
  const payload = stewardshipPayload();
  payload.map.version = 2;
  payload.map.agents.forEach((agent) => {
    agent.stewards[0] = { ...agent.stewards[0]!, duty: "primary" } as never;
    agent.stewards.push({
      kind: "user",
      id: `${agent.name}-backup`,
      responsibility: "accountable",
      duty: "backup",
    } as never);
    agent.bus_factor = 2;
  });
  return payload;
}

function currentOwnershipPayload() {
  const payload = stewardshipV2Payload();
  return {
    ...payload,
    current_ownership: {
      schema_version: "1.0.0",
      authority: "read_only",
      source_revision: "sha256:source",
      deployment_readiness: "ready",
      directory: {
        source: "microsoft-graph",
        availability: "available",
        observed_at: "2026-09-04T00:00:00Z",
        detail: null,
      },
      assignment_projection: {
        availability: "available",
        total: 1,
        truncated: false,
      },
      maintainers: [{
        kind: "user",
        subject_id: "maintainer-1",
        responsibility: "accountable",
        duty: "escalation",
        display_name: "Example Maintainer",
        username: "maintainer@example.com",
        active: true,
        principal_type: "person",
        roles: ["Owner"],
        resolution: "resolved",
      }],
      agents: PANTHEON.map(({ name }) => ({
        name,
        autonomous: false,
        accept_autonomous_reason: null,
        scope: {
          scope_ref: null,
          status: "unscoped_declaration",
          effective_from: null,
          effective_until: null,
        },
        subjects: [{
          kind: "user",
          subject_id: `${name}-steward`,
          responsibility: "accountable",
          duty: "primary",
          display_name: `${name} Primary`,
          username: `${name.toLowerCase()}@example.com`,
          active: true,
          principal_type: "person",
          roles: [],
          resolution: "resolved",
        }, {
          kind: "user",
          subject_id: `${name}-backup`,
          responsibility: "accountable",
          duty: "backup",
          display_name: `${name} Backup`,
          username: `${name.toLowerCase()}-backup@example.com`,
          active: true,
          principal_type: "person",
          roles: [],
          resolution: "resolved",
        }],
        coverage: {
          primary_count: 1,
          backup_or_escalation_count: 1,
          status: "ready",
        },
        proposals: name === "Odin" ? [{
          case_id: "case-1",
          state: "pending_review",
          revision: 2,
          subject: {
            kind: "user",
            subject_id: "candidate-1",
            responsibility: "accountable",
            duty: null,
            display_name: "Candidate One",
            username: "candidate@example.com",
            active: true,
            principal_type: "person",
            roles: ["Reader"],
            resolution: "resolved",
          },
          requested_role: "Reader",
          duty: "backup",
          scope_ref: "scope:platform",
          goal_refs: ["goal:odin:v1"],
          effect_receipt_count: 0,
        }] : [],
      })),
      summary: {
        agent_count: 15,
        ready_agents: 15,
        coverage_gap_agents: 0,
        autonomous_agents: 0,
        pending_proposals: 1,
      },
    },
  };
}

describe("Handover projection contract", () => {
  test("exposes explicit stale-data recovery without discarding ready data", () => {
    const source = readFileSync(new URL("./handover.tsx", import.meta.url), "utf8");
    expect(source).toContain('class="ownership-refresh"');
    expect(source).toContain('current.status === "ready" ? current : { status: "loading" }');
    expect(source).toContain("[client, refreshRevision]");
  });

  test("keeps mobile ownership records labeled without a wide table", () => {
    const viewSource = readFileSync(new URL("./agent-oversight-views.tsx", import.meta.url), "utf8");
    const styles = readFileSync(new URL("../styles.css", import.meta.url), "utf8");
    expect(viewSource).toContain('data-label={ownershipText("primaryOwner")}');
    expect(viewSource).toContain('data-label={ownershipText("scopeAndChanges")}');
    expect(viewSource).toContain("assignmentProposalStateLabel(proposal.state)");
    expect(viewSource).toContain('class="ownership-source-revision"');
    expect(styles).toContain(
      ".current-ownership-workspace .agent-oversight-ownership-table .cs-table",
    );
    expect(styles).toContain("content: attr(data-label);");
  });

  test("accepts only the six Agent oversight views", () => {
    expect(oversightViewFromSegment(undefined)).toBe("overview");
    expect(oversightViewFromSegment("human-dependencies")).toBe("human-dependencies");
    expect(oversightViewFromSegment("knowledge-handover")).toBe("knowledge-handover");
    expect(oversightViewFromSegment("approval-routes")).toBe("approval-routes");
    expect(oversightViewFromSegment("mapping-reviews")).toBe("mapping-reviews");
    expect(oversightViewFromSegment("reporting-lines")).toBe("reporting-lines");
    expect(oversightViewFromSegment("unknown")).toBeNull();
    expect(viewRequiresStewardship("overview")).toBe(true);
    expect(viewRequiresStewardship("human-dependencies")).toBe(true);
    expect(viewRequiresStewardship("knowledge-handover")).toBe(false);
    expect(viewRequiresStewardship("approval-routes")).toBe(false);
    expect(viewRequiresStewardship("mapping-reviews")).toBe(false);
    expect(viewRequiresStewardship("reporting-lines")).toBe(false);
    expect(adjacentOversightView("overview", "previous")).toBe("approval-routes");
    expect(adjacentOversightView("approval-routes", "next")).toBe("overview");
    expect(adjacentOversightView("approval-routes", "first")).toBe("overview");
    expect(adjacentOversightView("overview", "last")).toBe("approval-routes");
  });

  test("groups repetitive findings while preserving affected agents", () => {
    expect(groupCoverageFindings([
      { code: "backup_missing", severity: "warn", message: "first", agent: "Thor" },
      { code: "backup_missing", severity: "warn", message: "second", agent: "Odin" },
      { code: "over_assigned", severity: "warn", message: "third", agent: null },
    ])).toEqual([
      {
        code: "backup_missing",
        severity: "warn",
        count: 2,
        agents: ["Odin", "Thor"],
      },
      {
        code: "over_assigned",
        severity: "warn",
        count: 1,
        agents: [],
      },
    ]);
  });

  test("accepts a count-consistent fixed pantheon map", () => {
    expect(decodeStewardship(stewardshipPayload()).map.agents).toHaveLength(15);
  });

  test("decodes the joined current ownership projection", () => {
    const decoded = decodeStewardship(currentOwnershipPayload());
    expect(decoded.current_ownership?.deployment_readiness).toBe("ready");
    expect(decoded.current_ownership?.maintainers[0]?.display_name).toBe("Example Maintainer");
    expect(decoded.current_ownership?.agents).toHaveLength(15);
    expect(decoded.current_ownership?.agents[0]?.proposals[0]?.scope_ref).toBe("scope:platform");
  });

  test("rejects joined ownership drift from the validated map", () => {
    const nameDrift = currentOwnershipPayload();
    nameDrift.current_ownership.agents[0]!.name = "Thor";
    expect(() => decodeStewardship(nameDrift)).toThrow(/agents MUST match/);

    const subjectDrift = currentOwnershipPayload();
    subjectDrift.current_ownership.agents[0]!.subjects[0]!.subject_id = "different";
    expect(() => decodeStewardship(subjectDrift)).toThrow(/subjects MUST match/);

    const summaryDrift = currentOwnershipPayload();
    summaryDrift.current_ownership.summary.ready_agents = 14;
    expect(() => decodeStewardship(summaryDrift)).toThrow(/summary MUST match/);
  });

  test("rejects duplicate agent names and maintainer count drift", () => {
    const duplicate = stewardshipPayload();
    duplicate.map.agents[1] = { ...duplicate.map.agents[1]!, name: "Odin" };
    expect(() => decodeStewardship(duplicate)).toThrow(/fixed 15-agent pantheon/);

    const maintainerDrift = stewardshipPayload();
    maintainerDrift.map.maintainer_count = 2;
    expect(() => decodeStewardship(maintainerDrift)).toThrow(/distinct maintainer floor/);
  });

  test("requires non-empty exact subjects and the maintainer floor", () => {
    const noMaintainer = stewardshipPayload();
    noMaintainer.map.maintainers = [];
    noMaintainer.map.maintainer_count = 0;
    noMaintainer.coverage.maintainer_count = 0;
    expect(() => decodeStewardship(noMaintainer)).toThrow(/maintainer floor/);

    const blankMaintainer = stewardshipPayload();
    blankMaintainer.map.maintainers[0] = "   ";
    expect(() => decodeStewardship(blankMaintainer)).toThrow(/distinct maintainer floor/);

    const blankSteward = stewardshipPayload();
    blankSteward.map.agents[0]!.stewards[0]!.id = "";
    expect(() => decodeStewardship(blankSteward)).toThrow(/steward.id MUST NOT be empty/);

    const blankReason = stewardshipPayload();
    blankReason.map.agents[0]!.stewards = [];
    blankReason.map.agents[0]!.bus_factor = 0;
    blankReason.map.agents[0]!.autonomous = true;
    blankReason.map.agents[0]!.accept_autonomous_reason = " " as never;
    blankReason.coverage.autonomous_agents = 1;
    expect(() => decodeStewardship(blankReason)).toThrow(/autonomy.*alternative/);
  });

  test("rejects duplicate real maintainers and steward subjects", () => {
    const duplicateMaintainer = stewardshipPayload();
    duplicateMaintainer.map.maintainers = ["maintainer-1", "maintainer-1"];
    duplicateMaintainer.map.maintainer_count = 2;
    duplicateMaintainer.coverage.maintainer_count = 2;
    expect(() => decodeStewardship(duplicateMaintainer)).toThrow(/distinct maintainer floor/);

    const duplicateSteward = stewardshipPayload();
    duplicateSteward.map.agents[0]!.stewards.push({
      ...duplicateSteward.map.agents[0]!.stewards[0]!,
    });
    expect(() => decodeStewardship(duplicateSteward)).toThrow(/distinct exact subjects/);
  });

  test("rejects coverage counts that disagree with the map", () => {
    const drift = stewardshipPayload();
    drift.coverage.autonomous_agents = 1;
    expect(() => decodeStewardship(drift)).toThrow(/coverage counts MUST match/);
  });

  test("rejects fractional, negative, and unsupported stewardship metrics", () => {
    const fractionalTimeout = stewardshipPayload();
    fractionalTimeout.map.hop_timeout_seconds = 1.5;
    expect(() => decodeStewardship(fractionalTimeout)).toThrow(/non-negative integer/);

    const negativeBusFactor = stewardshipPayload();
    negativeBusFactor.map.agents[0]!.bus_factor = -1;
    expect(() => decodeStewardship(negativeBusFactor)).toThrow(/non-negative integer/);

    const unsupportedVersion = stewardshipPayload();
    unsupportedVersion.map.version = 3;
    expect(() => decodeStewardship(unsupportedVersion)).toThrow(/supported positive integers/);
  });

  test("rejects bus factor that disagrees with distinct accountable subjects", () => {
    const drift = stewardshipPayload();
    drift.map.agents[0]!.bus_factor = 2;
    expect(() => decodeStewardship(drift)).toThrow(/bus_factor.*distinct accountable subjects/);
  });

  test("rejects autonomous mode layered over accountable ownership", () => {
    const contradictory = stewardshipPayload();
    contradictory.map.agents[0]!.autonomous = true;
    contradictory.map.agents[0]!.accept_autonomous_reason = "Ownership is intentionally absent." as never;
    contradictory.coverage.autonomous_agents = 1;
    expect(() => decodeStewardship(contradictory)).toThrow(/autonomy.*accountable-ownership alternative/);
  });

  test("rejects unknown steward and finding enum values", () => {
    const invalidKind = stewardshipPayload();
    invalidKind.map.agents[0]!.stewards[0]!.kind = "service";
    expect(() => decodeStewardship(invalidKind)).toThrow(/kind MUST be one of user, group/);

    const invalidResponsibility = stewardshipPayload();
    invalidResponsibility.map.agents[0]!.stewards[0]!.responsibility = "owner";
    expect(() => decodeStewardship(invalidResponsibility))
      .toThrow(/responsibility MUST be one of accountable, informed/);

    const invalidSeverity = stewardshipPayload();
    invalidSeverity.coverage.findings.push({
      code: "maintainer_single",
      severity: "critical",
      message: "unexpected severity",
      agent: null,
    });
    expect(() => decodeStewardship(invalidSeverity)).toThrow(/severity MUST be one of warn, info/);

    const invalidCode = stewardshipPayload();
    invalidCode.coverage.findings.push({
      code: "unexpected",
      severity: "warn",
      message: "unexpected code",
      agent: null,
    });
    invalidCode.coverage.is_clean = false;
    expect(() => decodeStewardship(invalidCode)).toThrow(/code MUST be one of/);
  });

  test("derives coverage cleanliness from valid Pantheon findings", () => {
    const unknownAgent = stewardshipPayload();
    unknownAgent.coverage.findings.push({
      code: "backup_missing",
      severity: "warn",
      message: "unknown agent",
      agent: "Unknown",
    });
    unknownAgent.coverage.is_clean = false;
    expect(() => decodeStewardship(unknownAgent)).toThrow(/Pantheon references/);

    const cleanDrift = stewardshipPayload();
    cleanDrift.coverage.findings.push({
      code: "bus_factor_one",
      severity: "warn",
      message: "warning",
      agent: "Odin",
    });
    expect(() => decodeStewardship(cleanDrift)).toThrow(/clean state/);
  });

  test("enforces canonical finding severity and scope", () => {
    const severityDrift = stewardshipPayload();
    severityDrift.coverage.findings.push({
      code: "autonomous_no_steward",
      severity: "warn",
      message: "wrong severity",
      agent: "Odin",
    });
    severityDrift.coverage.is_clean = false;
    expect(() => decodeStewardship(severityDrift)).toThrow(/canonical severity/);

    const missingAgent = stewardshipPayload();
    missingAgent.coverage.findings.push({
      code: "backup_missing",
      severity: "warn",
      message: "missing agent",
      agent: null,
    });
    missingAgent.coverage.is_clean = false;
    expect(() => decodeStewardship(missingAgent)).toThrow(/canonical severity, scope/);

    const globalWithAgent = stewardshipPayload();
    globalWithAgent.coverage.findings.push({
      code: "over_assigned",
      severity: "warn",
      message: "global finding",
      agent: "Odin",
    });
    globalWithAgent.coverage.is_clean = false;
    expect(() => decodeStewardship(globalWithAgent)).toThrow(/canonical severity, scope/);
  });

  test("enforces v2 duty semantics while preserving v1 compatibility", () => {
    const missingDuty = stewardshipPayload();
    missingDuty.map.version = 2;
    expect(() => decodeStewardship(missingDuty)).toThrow(/v2 accountable.*declare duty/);

    const informedDuty = stewardshipPayload();
    informedDuty.map.agents[0]!.stewards[0] = {
      kind: "user",
      id: "informed-user",
      responsibility: "informed",
      duty: "backup",
    } as never;
    informedDuty.map.agents[0]!.bus_factor = 0;
    informedDuty.map.agents[0]!.autonomous = true;
    informedDuty.map.agents[0]!.accept_autonomous_reason = "Ownership is intentionally absent." as never;
    informedDuty.coverage.autonomous_agents = 1;
    expect(() => decodeStewardship(informedDuty)).toThrow(/informed.*MUST NOT declare duty/);
  });

  test("requires complete v2 Primary and Backup or Escalation coverage", () => {
    const missingPrimary = stewardshipV2Payload();
    missingPrimary.map.agents[0]!.stewards[0] = {
      ...missingPrimary.map.agents[0]!.stewards[0]!,
      duty: "backup",
    } as never;
    expect(() => decodeStewardship(missingPrimary)).toThrow(/Primary and distinct Backup/);

    const missingFallback = stewardshipV2Payload();
    missingFallback.map.agents[0]!.stewards = [missingFallback.map.agents[0]!.stewards[0]!];
    missingFallback.map.agents[0]!.bus_factor = 1;
    expect(() => decodeStewardship(missingFallback)).toThrow(/Primary and distinct Backup/);
  });

  test("rejects identity health that is not backed by completed check evidence", () => {
    const invalidTimestamp = stewardshipPayload();
    invalidTimestamp.identity_health = {
      status: "clean",
      checked_at: "not-a-timestamp",
      finding_count: 0,
    } as never;
    expect(() => decodeStewardship(invalidTimestamp)).toThrow(/identity_health.*completed check evidence/);

    const mismatchedCount = stewardshipPayload();
    mismatchedCount.identity_health = {
      status: "warn",
      checked_at: "2026-08-05T00:00:00Z",
      finding_count: 1,
    } as never;
    expect(() => decodeStewardship(mismatchedCount)).toThrow(/identity_health.*completed check evidence/);
  });
});
