import { describe, expect, it } from "vitest";
import type { AzureDirectUpdateJob, AzureManualChange } from "../api";
import { readFileSync } from "node:fs";
import { changeText, failureCause, sortedChanges, updateWarnings, warningText } from "./azure-update-findings";

const change = (decision: string, code: string): AzureManualChange => ({
  decision,
  code,
  name: "ca-demo",
  subject: "",
  before: "",
  after: "",
  command: "",
});
const job = (over: Partial<AzureDirectUpdateJob>) =>
  ({ phase: "ready", dry_run: true, resource_group: "rg-demo", resolved_version: "1.2.3", message: "English", logs: [], ...over }) as AzureDirectUpdateJob;

describe("update findings", () => {
  it("shows what blocks the update first", () => {
    const sorted = sortedChanges([change("info", "no_baseline"), change("keep", "env_added"), change("stop", "route_missing"), change("restore", "app_stopped")]);
    expect(sorted.map((c) => c.decision)).toEqual(["stop", "restore", "keep", "info"]);
  });

  it("has a text in both languages for every kind that the script reports", () => {
    const script = readFileSync(new URL("../../../../../scripts/deployment/azure/lib/manual-changes.sh", import.meta.url), "utf8");
    const table = script.slice(script.indexOf("fdai_mc_text()"), script.indexOf("[.code]"));
    const codes = [...table.matchAll(/\b([a-z]+(?:_[a-z]+)+): "/g)].map((m) => m[1]!);
    expect(codes.length).toBeGreaterThan(20);
    for (const code of codes) {
      const [en, ko] = [changeText(change("keep", code), "en"), changeText(change("keep", code), "ko")];
      expect(en, code).not.toBe(code);
      expect(ko, code).toMatch(/[가-힣]/);
    }
  });

  it("names the cause of a failure without repeating that it failed", () => {
    const stopped = job({ phase: "failed", error_code: "update_guard_blocked", manual_changes: [change("stop", "route_missing")] });
    expect(failureCause(stopped, "ko")).toContain("직접 바꾼 항목 1건");
    expect(failureCause(stopped, "en")).toContain("1 change(s) made by hand");
    expect(failureCause(job({ phase: "failed", error_code: "update_rolled_back", message: "ERROR: x" }), "ko")).toBe("x");
    const slow = job({ phase: "failed", error_code: "update_timeout", message: "over 60 min" });
    expect(failureCause(slow, "ko")).toBe("제한 시간 안에 끝나지 않아 멈췄습니다. over 60 min");
    expect(failureCause(slow, "en")).toBe("over 60 min");
  });

  it("lists each warning once without the name of the script", () => {
    const line = (message: string) => ({ seq: 1, stream: "stderr", message });
    const warnings = updateWarnings(
      job({ auth_warnings: ["Ingress IP Rules: none"], logs: [line("[update-console-azure] WARNING: slow"), line("WARNING: slow"), line("fine")] }),
    );
    expect(warnings).toEqual(["Ingress IP Rules: none", "slow"]);
    expect(warningText("Ingress IP Rules: 1 rule", "ko")).toBe("Console에 접속할 수 있는 주소가 제한되어 있습니다: 1 rule");
    expect(warningText("self-hosted PostgreSQL 'ca-pg' has no Azure PITR; recorded pre-migration time 2026-01-02T03:04:05Z.", "ko"))
      .toBe("이 데이터베이스는 Azure 자동 백업으로 되돌릴 수 없습니다. 데이터베이스를 바꾸기 직전 시각: 2026-01-02T03:04:05Z.");
    expect(warningText("slow", "ko")).toBe("slow");
    expect(warningText("the sign-in app could not be changed, so x. An Entra administrator can run: az ad app show --id a", "ko"))
      .toMatch(/^로그인 앱을 바꿀 권한이 없어.*다음 명령을 한 번 실행하면 됩니다: az ad app show --id a$/);
    expect(warningText("AI model missing (quota): region x has no free quota", "ko")).toMatch(/할당량을 늘리거나.*상세: region x/);
    expect(warningText("AI model missing (create_failed): why", "ko")).toContain("모델을 만들지 못했습니다. 상세: why");
    expect(warningText("the database 'ca-pg' has no automatic backup. Make one before the update: az containerapp exec -n ca-pg", "ko")).toBe(
      "이 데이터베이스에는 자동 백업이 없습니다. 업데이트 전에 다음 명령으로 백업하세요: az containerapp exec -n ca-pg",
    );
  });
});
