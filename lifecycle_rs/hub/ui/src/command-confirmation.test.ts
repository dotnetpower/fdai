import { describe, expect, it } from "vitest";
import {
  clampCommandHours,
  commandConfirmationPhrase,
  commandSignature,
  commandWireConfirmation,
  decisionRequirement,
  reuseOrCreateCommandId,
} from "./command-confirmation";

describe("lifecycle command confirmations", () => {
  it("restates bypass scopes and duration in the break-glass phrase", () => {
    expect(
      commandConfirmationPhrase({
        mode: "break-glass",
        installationId: "prod-korea",
        scope: "installation",
        hours: 4,
        bypassScopes: ["maintenance-window", "version-range"],
      }),
    ).toBe("command break-glass prod-korea installation bypass maintenance-window,version-range for 4h");
    expect(
      commandConfirmationPhrase({ mode: "break-glass", installationId: "p", scope: "s", hours: 2, bypassScopes: [] }),
    ).toBe("command break-glass p s bypass none for 2h");
    expect(
      commandConfirmationPhrase({ mode: "suppress", installationId: "p", scope: "entity:core", hours: 3, bypassScopes: [] }),
    ).toBe("suppress p entity:core for 3h");
    expect(clampCommandHours("9999")).toBe(720);
    expect(clampCommandHours("")).toBe(2);
  });

  it("sends the Hub's wire confirmation (installation id), not the display phrase", () => {
    expect(commandWireConfirmation(" prod-korea ")).toBe("prod-korea");
  });

  it("reuses the command id when the same command is retried, and renews it when the command changes", () => {
    const sig = commandSignature({ mode: "break-glass", targetId: "p", hours: 2 });
    let n = 0;
    const create = () => `cmd-${++n}`;
    const first = reuseOrCreateCommandId(null, sig, create);
    const retry = reuseOrCreateCommandId(first, commandSignature({ hours: 2, targetId: "p", mode: "break-glass" }), create);
    expect(retry.commandId).toBe(first.commandId);
    const changed = reuseOrCreateCommandId(first, commandSignature({ mode: "break-glass", targetId: "p", hours: 3 }), create);
    expect(changed.commandId).not.toBe(first.commandId);
  });

  it("requires typing the installation id, without a fill shortcut, for destructive decisions", () => {
    const item = { installation_id: "prod-korea", plan_id: "plan-7" };
    expect(decisionRequirement("confirm", item)).toEqual({ typed: "prod-korea", allowFill: false });
    expect(decisionRequirement("hold", item)).toEqual({ typed: "hold prod-korea plan-7", allowFill: true });
  });
});
