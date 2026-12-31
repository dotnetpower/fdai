// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { describe, expect, it } from "vitest";
import type { AzureUpdateDatabase } from "./api";
import { backupText, changeText, databaseCause, databaseDecision, pauseLines, removalLines, sizeText, spaceText } from "./update-database";

const db = (over: Partial<AzureUpdateDatabase>): AzureUpdateDatabase => ({ mode: "check", result: "ok", ...over });

describe("database part of an update", () => {
  it("shows sizes that a person can compare", () => {
    expect([0, 12, 1536, 204800].map((mb) => sizeText(mb, "en"))).toEqual(["Less than 1 MB", "12 MB", "1.5 GB", "200 GB"]);
    expect(spaceText(db({ db_mb: 2048, free_mb: 500, disk_gb: 32, need_mb: 0 }), "ko")).toBe("데이터 2 GB, 남은 공간 500 MB, 디스크 32 GB");
  });

  it("says how many changes were really tried with the data", () => {
    expect(changeText(db({ pending: 0 }), "ko")).toBe("없음");
    expect(changeText(db({ pending: 4, tested: 4, trial: "passed" }), "ko")).toBe("4건, 모두 저장된 데이터로 시험함");
    expect(changeText(db({ pending: 4, tested: 1, trial: "partial" }), "en")).toMatch(/^4, 1 tried with your data\./);
    expect(changeText(db({ result: "updated", applied: 4 }), "ko")).toBe("4건 적용함");
  });

  it("names tables that pause and data that goes away", () => {
    const large = db({
      tables: [{ name: "events", mb: 3072, rows: 1200000, pauses: true }, { name: "notes", mb: 1, rows: 2, pauses: false }],
      removes: [{ table: "old_notes", how: "drop", rows: 3 }, { table: "notes", how: "dropcol" }],
    });
    expect(pauseLines(large, "ko")).toEqual(["events (3 GB, 1,200,000행)"]);
    expect(removalLines(large, "ko")).toEqual(["old_notes (표 전체, 3행)", "notes (일부 열)"]);
  });

  it("never promises a backup that was not made", () => {
    expect(backupText(db({ managed: false }), "en")).toBe("The update makes one before the change");
    expect(backupText(db({ mode: "update", result: "failed", managed: false }), "en")).toBe("");
    expect(backupText(db({ pending: 0, managed: false }), "ko")).toBe("바꿀 것이 없어 백업하지 않습니다");
    expect(backupText(db({ mode: "update", result: "updated", pending: 0 }), "en")).toBe("Not needed, nothing changes");
    expect(backupText(db({ result: "blocked", backup: "no_room" }), "ko")).toBe("공간이 부족해 만들지 못했습니다");
    expect(backupText(db({ result: "ok", backup: "no_room" }), "ko")).toBe("선택한 대로 백업 없이 진행합니다");
  });

  it("gives every reason of the script its own words in both languages", () => {
    const reasons = ["data_conflict", "structure_conflict", "disk", "read_only", "needs_consent", "no_backup", "busy", "running", "permission", "unreachable"];
    for (const locale of ["en", "ko"] as const) {
      const texts = reasons.map((reason) => databaseCause({ database: db({ result: "blocked", reason }) }, locale));
      expect(new Set([...texts, databaseCause({ database: db({ result: "failed" }) }, locale)]).size).toBe(reasons.length + 1);
    }
    expect(databaseCause({ database: db({}) }, "ko")).toBe("");
    expect(databaseCause({ database: db({ result: "blocked", reason: "data_conflict", table: "notes", rule: "notes_owner_key" }) }, "ko"))
      .toContain("(표 notes, 규칙 notes_owner_key)");
  });

  it("offers a decision only where a person can decide", () => {
    const blocked = (over: Partial<AzureUpdateDatabase>) => databaseDecision({ database: db({ result: "blocked", ...over }) }, "ko");
    expect(blocked({ reason: "needs_consent", removes: [{ table: "a", how: "drop" }] })?.change).toEqual({ accept_database_changes: true });
    expect(blocked({ reason: "disk", grow_to_gb: 128 })).toMatchObject({ label: "디스크를 128 GB로 늘려 드라이런 다시 실행", change: { grow_database_disk: 128 } });
    expect(blocked({ reason: "disk" })).toBeNull();
    expect(blocked({ reason: "no_backup", backup: "no_room" })?.change).toEqual({ without_database_backup: true });
    expect(blocked({ reason: "no_backup", backup: "no_room", removes: [{ table: "a", how: "drop" }] })).toBeNull();
    const noRoom = db({ result: "blocked", reason: "no_backup", backup: "no_room", backup_mb: 3000, need_mb: 1000, reserve_mb: 512, free_mb: 2464 });
    expect(databaseCause({ database: noRoom }, "en")).toContain("2 GB more is needed");
    expect(blocked({ reason: "data_conflict" })).toBeNull();
    expect(databaseDecision({ database: db({}) }, "ko")).toBeNull();
  });
});
