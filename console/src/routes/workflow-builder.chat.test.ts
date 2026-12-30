// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { describe, expect, it } from "vitest";
import type { ActionTypePaletteEntry } from "../workflow/validate";
import { KNOWN_SIGNAL_VALUES } from "./workflow-builder.model";
import { buildDraft } from "./workflow-builder.helpers";
import { addActionStep } from "./workflow-builder.chat.builders";
import {
  extractResourceHint,
  respondToChat,
  slugifyName,
  startChat,
  startFromWorkflow,
  type ChatSlots,
} from "./workflow-builder.chat";
import { setLocale } from "../i18n";

/** Minimal palette whose leaf names line up with the intent matcher's
 * synonym table so the deterministic parser can resolve them. */
function entry(
  name: string,
  category: string,
  description = name,
): ActionTypePaletteEntry {
  return {
    name,
    operation: "apply",
    category,
    rollback_contract: "pr_revert",
    irreversible: false,
    default_mode: "shadow",
    execution_path: "pr_native",
    env_scope: "any",
    hil_tiers: [],
    description,
  };
}

const PALETTE: readonly ActionTypePaletteEntry[] = [
  entry("remediate.right-size", "remediation", "Right-size an over-provisioned resource"),
  entry("notify.publish-change-summary", "tool", "Post a change summary"),
  entry("ops.scale-out", "ops", "Scale a workload out"),
  entry("remediate.restart-service", "ops", "Restart a service"),
  entry("governance.grant-exemption", "governance", "Grant an exemption"),
  entry("ops.drain-connection", "ops", "Drain a connection"),
];

function findValues(options: readonly { value: string }[]): string[] {
  return options.map((o) => o.value);
}

function realActionRefs(slots: ChatSlots): string[] {
  return slots.form.steps.map((step) => step.action_type_ref).filter((ref) => ref !== "");
}

describe("workflow-builder chat engine", () => {
  it("keeps authored control steps when adding another action", () => {
    const started = startChat(PALETTE).slots.form;
    const wait = {
      ...started.steps[0]!,
      id: "wait_for_evidence",
      kind: "wait" as const,
      wait_for: "evidence.updated",
      timeout_seconds: "3600",
    };

    const next = addActionStep(
      { ...started, steps: [wait] },
      "remediate.restart-service",
    );

    expect(next.steps.map((step) => step.kind)).toEqual(["wait", "action"]);
    expect(next.steps[0]).toMatchObject({
      id: "wait_for_evidence",
      wait_for: "evidence.updated",
      timeout_seconds: "3600",
    });
  });

  it("opens with a welcome, explicit action choices, and no ready draft", () => {
    const turn = startChat(PALETTE);
    expect(turn.draftReady).toBe(false);
    expect(turn.text.toLowerCase()).toContain("design a workflow");
    expect(turn.options.length).toBeGreaterThanOrEqual(3);
    // Free text never selects an action, so the welcome offers no example
    // chips that would silently resolve to nothing.
    expect(turn.options.every((o) => o.value.startsWith("action:"))).toBe(true);
    expect(turn.slots.stage).toBe("welcome");
  });

  it("keeps a typed goal as the description and asks for an explicit action", () => {
    const start = startChat(PALETTE);
    const turn = respondToChat(start.slots, "When cost spikes, right-size the resource", PALETTE);
    expect(turn.slots.goalText).toBe("When cost spikes, right-size the resource");
    expect(realActionRefs(turn.slots)).toEqual([]);
    expect(turn.slots.stage).toBe("need_action");
    expect(turn.text).toContain("kept that as the workflow description");
  });

  it("renders the interview in Korean when the operator locale is Korean", () => {
    setLocale("ko");
    try {
      const turn = startChat(PALETTE);
      expect(turn.text).toContain("워크플로를 설계");
      const trigger = respondToChat(turn.slots, "action:remediate.restart-service", PALETTE);
      expect(trigger.text).toContain("언제 실행해야 하나요");
      expect(trigger.options.map((option) => option.label)).toContain("이상 감지");
    } finally {
      setLocale("en");
    }
  });

  it("starts a ready draft from an existing workflow without new authority", () => {
    const form = {
      ...startChat(PALETTE).slots.form,
      name: "release-review-copy",
      steps: [{ ...startChat(PALETTE).slots.form.steps[0]!, id: "restart", action_type_ref: "remediate.restart-service" }],
    };
    const turn = startFromWorkflow(form, "release-review");
    expect(turn.draftReady).toBe(true);
    expect(turn.slots.stage).toBe("ready");
    expect(turn.slots.planConfirmed && turn.slots.safetyConfirmed && turn.slots.nameConfirmed).toBe(true);
    expect(turn.text).toContain("release-review");
    expect(turn.text).toContain("release-review-copy");
    expect(findValues(turn.options)).toContain("restart");
    expect(buildDraft(turn.slots.form)["default_mode"]).toBe("shadow");
  });

  it("warns and offers nothing when the palette is empty", () => {
    const turn = startChat([]);
    expect(turn.options).toHaveLength(0);
    expect(turn.text).toContain("not wired");
  });

  it("collects a goal and requires explicit action, trigger, and plan confirmation", () => {
    const start = startChat(PALETTE);
    const goal = respondToChat(
      start.slots,
      "When cost spikes, right-size the resource and post a summary",
      PALETTE,
    );
    const action = respondToChat(
      goal.slots,
      "action:remediate.right-size",
      PALETTE,
    );
    const summary = respondToChat(
      action.slots,
      "action:notify.publish-change-summary",
      PALETTE,
    );
    const turn = respondToChat(summary.slots, "trigger:object.cost-anomaly", PALETTE);
    expect(turn.slots.triggerConfirmed).toBe(true);
    expect(turn.slots.actionsConfirmed).toBe(true);
    expect(turn.slots.form.signalType).toBe("object.cost-anomaly");
    const refs = turn.slots.form.steps.map((s) => s.action_type_ref);
    expect(refs).toContain("remediate.right-size");
    expect(refs).toContain("notify.publish-change-summary");
    expect(turn.slots.stage).toBe("confirm_plan");
    expect(findValues(turn.options)).toContain("plan:keep");
    const confirmed = respondToChat(turn.slots, "plan:keep", PALETTE);
    expect(confirmed.slots.stage).toBe("offer_extra");
    expect(findValues(confirmed.options)).toContain("done");
  });

  it("asks for a trigger after an explicit action pick", () => {
    const start = startChat(PALETTE);
    const turn = respondToChat(
      start.slots,
      "action:remediate.restart-service",
      PALETTE,
    );
    expect(turn.slots.actionsConfirmed).toBe(true);
    expect(turn.slots.triggerConfirmed).toBe(false);
    expect(turn.slots.stage).toBe("need_trigger");
    // Trigger chips include an anomaly option and a weekly schedule.
    const vals = findValues(turn.options);
    expect(vals).toContain("trigger:object.anomaly");
    expect(vals.some((v) => v.startsWith("trigger:cron:"))).toBe(true);
  });

  it("accepts an explicit trigger pick and advances", () => {
    const start = startChat(PALETTE);
    const t1 = respondToChat(
      start.slots,
      "action:remediate.restart-service",
      PALETTE,
    );
    expect(t1.slots.stage).toBe("need_trigger");
    const t2 = respondToChat(t1.slots, "trigger:object.anomaly", PALETTE);
    expect(t2.slots.triggerConfirmed).toBe(true);
    expect(t2.slots.form.signalType).toBe("object.anomaly");
    expect(t2.slots.stage).toBe("confirm_plan");
  });

  it("walks to a ready draft through done + keep-name", () => {
    const start = startChat(PALETTE);
    const goal = respondToChat(
      start.slots,
      "When cost spikes, right-size the resource",
      PALETTE,
    );
    const action = respondToChat(goal.slots, "action:remediate.right-size", PALETTE);
    const t1 = respondToChat(action.slots, "trigger:object.cost-anomaly", PALETTE);
    const t2 = respondToChat(t1.slots, "plan:keep", PALETTE);
    const t3 = respondToChat(t2.slots, "done", PALETTE);
    expect(t3.slots.stage).toBe("confirm_safety");
    const t4 = respondToChat(t3.slots, "safety:keep", PALETTE);
    expect(t4.slots.stage).toBe("confirm_name");
    const t5 = respondToChat(t4.slots, "name:keep", PALETTE);
    expect(t5.draftReady).toBe(true);
    expect(t5.slots.stage).toBe("ready");
    expect(t5.slots.form.name.length).toBeGreaterThan(0);
    expect(t5.slots.form.description.length).toBeGreaterThan(0);
    // Refine + restart options are offered at the ready stage.
    const vals = findValues(t5.options);
    expect(vals).toContain("refine:extra");
    expect(vals).toContain("refine:safety");
    expect(vals).toContain("restart");
  });

  it("adds an extra action step when one is picked in offer_extra", () => {
    const start = startChat(PALETTE);
    const action = respondToChat(start.slots, "action:remediate.right-size", PALETTE);
    const t1 = respondToChat(action.slots, "trigger:object.cost-anomaly", PALETTE);
    expect(t1.slots.stage).toBe("confirm_plan");
    const t2 = respondToChat(t1.slots, "plan:keep", PALETTE);
    expect(t2.slots.stage).toBe("offer_extra");
    const t3 = respondToChat(t2.slots, "action:notify.publish-change-summary", PALETTE);
    const refs = t3.slots.form.steps.map((s) => s.action_type_ref);
    expect(refs).toContain("remediate.right-size");
    expect(refs).toContain("notify.publish-change-summary");
    expect(t3.slots.extraOffered).toBe(true);
  });

  it("does not recommend unrelated mutations as extra steps", () => {
    const start = startChat(PALETTE);
    const action = respondToChat(
      start.slots,
      "action:remediate.right-size",
      PALETTE,
    );
    const planned = respondToChat(action.slots, "trigger:object.cost-anomaly", PALETTE);
    const extras = respondToChat(planned.slots, "plan:keep", PALETTE);

    expect(extras.slots.stage).toBe("offer_extra");
    expect(findValues(extras.options)).not.toContain("action:governance.grant-exemption");
    expect(findValues(extras.options)).not.toContain("action:ops.drain-connection");
    expect(findValues(extras.options)).toContain("done");
  });

  it("restart returns a fresh welcome turn", () => {
    const start = startChat(PALETTE);
    const t1 = respondToChat(start.slots, "restart the service", PALETTE);
    const reset = respondToChat(t1.slots as ChatSlots, "restart", PALETTE);
    expect(reset.slots.stage).toBe("welcome");
    expect(reset.slots.form.steps.every((s) => s.action_type_ref === "")).toBe(true);
  });

  it("does not duplicate an action already in the draft", () => {
    const start = startChat(PALETTE);
    const t1 = respondToChat(start.slots, "restart the service", PALETTE);
    const t2 = respondToChat(t1.slots, "trigger:object.anomaly", PALETTE);
    const before = t2.slots.form.steps.length;
    const t3 = respondToChat(t2.slots, "action:remediate.restart-service", PALETTE);
    const refs = t3.slots.form.steps.map((s) => s.action_type_ref);
    expect(refs.filter((r) => r === "remediate.restart-service")).toHaveLength(1);
    expect(t3.slots.form.steps.length).toBe(before);
  });

  it("offers only known signal values (single source with the model catalog)", () => {
    const start = startChat(PALETTE);
    // Reach the need_trigger stage: pick an action first, no trigger yet.
    const t1 = respondToChat(start.slots, "action:remediate.restart-service", PALETTE);
    expect(t1.slots.stage).toBe("need_trigger");
    const triggerChips = t1.options.filter((o) => o.value.startsWith("trigger:"));
    expect(triggerChips.length).toBeGreaterThanOrEqual(5);
    for (const chip of triggerChips) {
      const sig = chip.value.slice("trigger:".length);
      if (sig.startsWith("cron:")) {
        expect(sig.slice("cron:".length)).toMatch(/^[\d*/, -]+$/);
      } else {
        expect(KNOWN_SIGNAL_VALUES.has(sig)).toBe(true);
      }
      // Every chip carries a human label, never a raw machine value.
      expect(chip.label).not.toBe(sig);
    }
  });

  it("a schedule chip sets a cron trigger, not a signal", () => {
    const start = startChat(PALETTE);
    const t1 = respondToChat(start.slots, "action:remediate.restart-service", PALETTE);
    const sched = t1.options.find((o) => o.value.includes("cron:"));
    expect(sched).toBeDefined();
    const t2 = respondToChat(t1.slots, sched!.value, PALETTE);
    expect(t2.slots.form.triggerKind).toBe("schedule");
    expect(t2.slots.form.schedule).toBe("0 3 * * 0");
  });
});

describe("chat engine full-flow integration", () => {
  function toReady(
    goal: string,
    action = "remediate.restart-service",
  ): ReturnType<typeof respondToChat> {
    const start = startChat(PALETTE);
    const t1 = respondToChat(start.slots, goal, PALETTE);
    // Walk whatever stage remains until ready, always taking the safe path.
    let turn = t1;
    for (let i = 0; i < 10 && !turn.draftReady; i += 1) {
      const stage = turn.slots.stage;
      if (stage === "need_action") {
        turn = respondToChat(turn.slots, `action:${action}`, PALETTE);
      } else if (stage === "need_trigger") {
        turn = respondToChat(turn.slots, "trigger:object.anomaly", PALETTE);
      } else if (stage === "confirm_plan") {
        turn = respondToChat(turn.slots, "plan:keep", PALETTE);
      } else if (stage === "offer_extra") {
        turn = respondToChat(turn.slots, "done", PALETTE);
      } else if (stage === "confirm_safety") {
        turn = respondToChat(turn.slots, "safety:keep", PALETTE);
      } else if (stage === "confirm_name") {
        turn = respondToChat(turn.slots, "name:keep", PALETTE);
      } else {
        break;
      }
    }
    return turn;
  }

  it("reaches a ready draft with a name, description, and steps", () => {
    const ready = toReady(
      "When cost spikes, right-size the resource",
      "remediate.right-size",
    );
    expect(ready.draftReady).toBe(true);
    expect(ready.slots.stage).toBe("ready");
    expect(ready.slots.form.name.length).toBeGreaterThan(0);
    expect(/^[a-z][a-z0-9_.-]{0,79}$/.test(ready.slots.form.name)).toBe(true);
    expect(ready.slots.form.description.length).toBeGreaterThan(0);
    expect(ready.slots.form.steps.some((s) => s.action_type_ref === "remediate.right-size")).toBe(
      true,
    );
  });

  it("injects a resource hint into the description", () => {
    const ready = toReady("When a pod on aks-cluster-01 runs hot, restart the service");
    expect(ready.draftReady).toBe(true);
    expect(ready.slots.form.description).toContain("aks-cluster-01");
  });

  it("confirm_name accepts a custom typed name and slugifies it", () => {
    const start = startChat(PALETTE);
    let turn = respondToChat(start.slots, "When cost spikes, right-size the resource", PALETTE);
    // advance to confirm_name
    for (let i = 0; i < 8 && turn.slots.stage !== "confirm_name"; i += 1) {
      if (turn.slots.stage === "need_action")
        turn = respondToChat(turn.slots, "action:remediate.right-size", PALETTE);
      else if (turn.slots.stage === "offer_extra")
        turn = respondToChat(turn.slots, "done", PALETTE);
      else if (turn.slots.stage === "need_trigger")
        turn = respondToChat(turn.slots, "trigger:object.anomaly", PALETTE);
      else if (turn.slots.stage === "confirm_plan")
        turn = respondToChat(turn.slots, "plan:keep", PALETTE);
      else if (turn.slots.stage === "confirm_safety")
        turn = respondToChat(turn.slots, "safety:keep", PALETTE);
      else break;
    }
    expect(turn.slots.stage).toBe("confirm_name");
    const named = respondToChat(turn.slots, "My Cool Flow!", PALETTE);
    expect(named.slots.form.name).toBe("my-cool-flow");
    expect(named.draftReady).toBe(true);
  });

  it("refine:extra from ready reopens the offer_extra stage", () => {
    const ready = toReady("When cost spikes, right-size the resource");
    const refined = respondToChat(ready.slots, "refine:extra", PALETTE);
    expect(refined.slots.stage).toBe("offer_extra");
    expect(refined.draftReady).toBe(false);
  });

  it("refine:trigger from ready reopens the need_trigger stage", () => {
    const ready = toReady("When cost spikes, right-size the resource");
    const refined = respondToChat(ready.slots, "refine:trigger", PALETTE);
    expect(refined.slots.stage).toBe("need_trigger");
    expect(refined.slots.triggerConfirmed).toBe(false);
  });

  it("a weekly schedule is phrased as 'every week' in the recap", () => {
    const start = startChat(PALETTE);
    const t1 = respondToChat(start.slots, "action:remediate.restart-service", PALETTE);
    const sched = t1.options.find((o) => o.value.includes("cron:"))!;
    const t2 = respondToChat(t1.slots, sched.value, PALETTE);
    expect(t2.text.toLowerCase()).toContain("every week");
  });

  it("does not throw when the palette is empty and the operator keeps talking", () => {
    const start = startChat([]);
    expect(() => respondToChat(start.slots, "right-size everything", [])).not.toThrow();
  });

  it("never reaches a ready draft when the palette is empty (no building blocks)", () => {
    let turn = startChat([]);
    // Try hard to advance: a run of plausible answers must never fabricate a draft.
    for (const msg of ["right-size the resource", "trigger:object.anomaly", "done", "name:keep"]) {
      turn = respondToChat(turn.slots, msg, []);
      expect(turn.draftReady).toBe(false);
    }
  });

  it("acknowledges when a follow-up answer resolves to no action", () => {
    const start = startChat(PALETTE);
    // First unrecognized goal -> lands at need_action (first ask, no apology).
    const t1 = respondToChat(start.slots, "do something vague", PALETTE);
    expect(t1.slots.stage).toBe("need_action");
    // Second unrecognized answer at need_action -> explicit no-match note.
    const t2 = respondToChat(t1.slots, "xyzzy nonsense", PALETTE);
    expect(t2.slots.stage).toBe("need_action");
    expect(t2.text.toLowerCase()).toContain("couldn't map that");
  });

  it("acknowledges when a follow-up answer resolves to no trigger", () => {
    const start = startChat(PALETTE);
    const t1 = respondToChat(start.slots, "action:remediate.restart-service", PALETTE);
    expect(t1.slots.stage).toBe("need_trigger");
    // Free text that carries no trigger keyword -> re-ask with acknowledgment.
    const t2 = respondToChat(t1.slots, "hmm not sure", PALETTE);
    expect(t2.slots.stage).toBe("need_trigger");
    expect(t2.text.toLowerCase()).toContain("couldn't read a trigger");
  });
});

describe("chat ready draft -> buildDraft shape", () => {
  function readyForm(goal: string) {
    const start = startChat(PALETTE);
    let turn = respondToChat(start.slots, goal, PALETTE);
    for (let i = 0; i < 10 && !turn.draftReady; i += 1) {
      const stage = turn.slots.stage;
      if (stage === "need_action")
        turn = respondToChat(turn.slots, "action:remediate.restart-service", PALETTE);
      else if (stage === "need_trigger")
        turn = respondToChat(turn.slots, "trigger:object.anomaly", PALETTE);
      else if (stage === "confirm_plan")
        turn = respondToChat(turn.slots, "plan:keep", PALETTE);
      else if (stage === "offer_extra") turn = respondToChat(turn.slots, "done", PALETTE);
      else if (stage === "confirm_safety")
        turn = respondToChat(turn.slots, "safety:keep", PALETTE);
      else if (stage === "confirm_name") turn = respondToChat(turn.slots, "name:keep", PALETTE);
      else break;
    }
    return turn.slots.form;
  }

  it("emits a signal trigger with numeric promotion-gate values and shadow mode", () => {
    const draft = buildDraft(readyForm("When cost spikes, right-size the resource")) as Record<
      string,
      unknown
    >;
    expect(draft["schema_version"]).toBe("1.0.0");
    expect(draft["default_mode"]).toBe("shadow");
    const trigger = draft["trigger"] as Record<string, unknown>;
    expect(trigger["kind"]).toBe("signal");
    expect(typeof trigger["signal_type"]).toBe("string");
    // A signal trigger must not also carry a schedule key.
    expect("schedule" in trigger).toBe(false);
    const gate = draft["promotion_gate"] as Record<string, unknown>;
    for (const k of ["min_shadow_days", "min_samples", "min_accuracy", "max_policy_escapes"]) {
      expect(typeof gate[k]).toBe("number");
      expect(Number.isNaN(gate[k])).toBe(false);
    }
  });

  it("emits steps that all carry a non-empty id + action_type_ref (no blank rows)", () => {
    const draft = buildDraft(readyForm("When cost spikes, right-size the resource")) as Record<
      string,
      unknown
    >;
    const steps = draft["steps"] as Array<Record<string, unknown>>;
    expect(steps.length).toBeGreaterThan(0);
    for (const step of steps) {
      expect(String(step["id"]).length).toBeGreaterThan(0);
      expect(String(step["action_type_ref"]).length).toBeGreaterThan(0);
    }
  });

  it("a scheduled workflow emits a schedule trigger, not a signal_type", () => {
    const start = startChat(PALETTE);
    const t1 = respondToChat(start.slots, "action:remediate.restart-service", PALETTE);
    const sched = t1.options.find((o) => o.value.includes("cron:"))!;
    let turn = respondToChat(t1.slots, sched.value, PALETTE);
    for (let i = 0; i < 8 && !turn.draftReady; i += 1) {
      if (turn.slots.stage === "confirm_plan")
        turn = respondToChat(turn.slots, "plan:keep", PALETTE);
      if (turn.slots.stage === "offer_extra") turn = respondToChat(turn.slots, "done", PALETTE);
      else if (turn.slots.stage === "confirm_safety")
        turn = respondToChat(turn.slots, "safety:keep", PALETTE);
      else if (turn.slots.stage === "confirm_name")
        turn = respondToChat(turn.slots, "name:keep", PALETTE);
      else break;
    }
    const trigger = (buildDraft(turn.slots.form) as Record<string, unknown>)["trigger"] as Record<
      string,
      unknown
    >;
    expect(trigger["kind"]).toBe("schedule");
    expect(trigger["schedule"]).toBe("0 3 * * 0");
    expect("signal_type" in trigger).toBe(false);
  });
});

describe("chat engine pure utilities", () => {
  it("extractResourceHint pulls a resource-like token", () => {
    expect(extractResourceHint("a pod on aks-cluster-01 runs hot")).toBe("aks-cluster-01");
    expect(extractResourceHint("restart vm-1 now")).toBe("vm-1");
    expect(extractResourceHint("nothing here")).toBe("");
  });

  it("slugifyName produces a schema-legal name", () => {
    expect(slugifyName("Cost Aware Remediation!")).toBe("cost-aware-remediation");
    expect(slugifyName("  123 leading digits ")).toBe("leading-digits");
    expect(slugifyName("")).toBe("workflow");
  });

  it("slugifyName strips a trailing hyphen introduced by 80-char truncation", () => {
    // 79 legal chars then a separator: slice(0, 80) lands a hyphen on the last
    // char; result must not end in '-' (NAME_PATTERN).
    const long = "a".repeat(79) + " tail";
    const slug = slugifyName(long);
    expect(slug.length).toBeLessThanOrEqual(80);
    expect(slug.endsWith("-")).toBe(false);
    expect(/^[a-z][a-z0-9_.-]{0,79}$/.test(slug)).toBe(true);
  });

  it("extractResourceHint ignores model-family names", () => {
    expect(extractResourceHint("gpt-4 costs spiked")).toBe("");
    expect(extractResourceHint("claude-opus-4 is expensive")).toBe("");
    // a real resource in the same sentence still wins when it appears first
    expect(extractResourceHint("vm-2 running gpt-4")).toBe("vm-2");
  });
});
