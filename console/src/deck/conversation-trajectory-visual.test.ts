// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { describe, expect, test } from "vitest";

const styles = readFileSync(fileURLToPath(new URL("../styles.css", import.meta.url)), "utf8");
const sharedStyles = readFileSync(
  fileURLToPath(new URL("../../../ui/calm-slate-primitives.css", import.meta.url)),
  "utf8",
);
const source = readFileSync(
  fileURLToPath(new URL("./conversation-trajectory-view.tsx", import.meta.url)),
  "utf8",
);
const reply = readFileSync(
  fileURLToPath(new URL("./grounded-reply.tsx", import.meta.url)),
  "utf8",
);

describe("observed trajectory typography", () => {
  test("keeps primary detail text readable and subordinate to the transcript", () => {
    expect(styles).toMatch(
      /\.deck-transcript\s*\{[^}]*overflow-y:\s*auto;[^}]*overflow-anchor:\s*none;[^}]*padding:\s*0;[^}]*font-size:\s*15px;/,
    );
    expect(styles).toMatch(
      /\.deck-transcript-inner\s*\{[^}]*width:\s*min\(100%, 900px\);[^}]*display:\s*flex;[^}]*flex-direction:\s*column;[^}]*gap:\s*20px;/,
    );
    expect(styles).toContain("--deck-font-heading: 13px;");
    expect(styles).toContain("--deck-font-body: 12px;");
    // Run record sections without a layer role keep readable 12px small and label text.
    expect(styles).toContain("--deck-font-small: 12px;");
    expect(styles).toContain("--deck-font-label: 12px;");
    expect(styles).toContain("font-size: 15px;\n  line-height: 1.62;");
  });

  test("hides the operator prompt until the run record is expanded", () => {
    expect(source).toContain("const [open, setOpen] = useState(false);");
    expect(source).toContain('class="deck-trajectory-question"');
    expect(source).toContain("{open ? (");
    expect(source).toContain("{trajectory.question.text}");
    expect(styles).toContain(".deck-trajectory-question { grid-column: 1 / -1;");
    expect(styles).toContain("text-overflow: ellipsis; white-space: nowrap;");
  });

  test("uses the shared run-record geometry contract", () => {
    expect(source).toContain('class="deck-trajectory cs-run-record"');
    expect(source).toContain('class="deck-trajectory-summary cs-run-record-summary"');
    expect(source).toContain('class="deck-trajectory-body cs-run-record-body"');
    expect(source).toContain("deck-trajectory-phase-strip cs-run-phase-strip");
    expect(sharedStyles).toContain(".cs-run-record-summary");
    expect(sharedStyles).toContain("grid-template-columns: repeat(6, minmax(0, 1fr));");
    expect(source).toContain('data-phase={phase} data-state={phaseStates[phase]}');
  });

  test("keeps read and evidence status in the run record, not the reply footer", () => {
    expect(source).toContain('class="deck-trajectory-phase-strip cs-run-phase-strip"');
    expect(source).not.toContain('class="deck-trajectory-results"');
    expect(reply).not.toContain('class="deck-trajectory-status-trigger"');
    expect(reply).not.toContain('class="deck-trajectory-flyout"');
    expect(reply).toContain('class="deck-gr-pill cs-deck-pill"');
    expect(reply).not.toContain('class="deck-gr-source-status"');
    expect(reply).not.toContain('class="deck-gr-review-status"');
    expect(reply).not.toContain("conversation-trajectory-results.css");
  });

  test("shows content-free Pantheon prompt profiles only inside the run record", () => {
    expect(source).toContain("answer.pantheonPromptProfiles");
    expect(source).toContain("participant.system_text_sha256");
    expect(source).toContain("profile.profile_digest");
    expect(source).not.toContain("system_text:");
    expect(styles).toContain(".deck-pantheon-prompt-profiles");
  });

  test("presents verified goals as instructions while retaining capability evidence", () => {
    expect(source).toContain("intentGoalInstruction(goal.intent)");
    expect(source).toContain("goal.capability ?? t(\"deck.trajectory.contextGoal\")");
  });

  test("exposes the exact semantic receipt in verification technical details", () => {
    expect(source).toContain('data-testid="semantic-projection-receipt"');
    expect(source).toContain('data-testid="semantic-projection-id"');
    expect(source).toContain('data-testid="semantic-request-id"');
    expect(source).toContain('data-testid="semantic-ontology-release-digest"');
    expect(source).toContain('data-testid="semantic-principal-manifest-digest"');
    expect(source).toContain('data-testid="semantic-plan-digest"');
    expect(source).toContain('data-testid="semantic-execution-receipt-digest"');
    expect(source).toContain('data-testid="semantic-execution-authority"');
  });
});
