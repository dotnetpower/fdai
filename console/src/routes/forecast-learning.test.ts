// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { describe, expect, it } from "vitest";
import {
  buildForecastLearningViewSnapshot,
  decodeForecastLearning,
} from "./forecast-learning";

describe("decodeForecastLearning", () => {
  it("preserves pipeline miss and debt evidence", () => {
    const value = decodeForecastLearning({
      source: "postgres",
      durable: true,
      episodes: {
        total: 10,
        closed: 4,
        open: 6,
        overdue: 1,
        abstained: 2,
        closure_completeness: 0.8,
      },
      outcomes: [{ label: "false_negative", miss_origin: "pipeline", count: 1 }],
      publication: {
        pending: 2,
        dead_lettered: 1,
        oldest_pending_at: "2026-07-23T15:00:00Z",
      },
      retention: { pending: 1, overdue: 1 },
    });
    expect(value.outcomes[0]?.miss_origin).toBe("pipeline");
    expect(value.episodes.closure_completeness).toBe(0.8);
    expect(value.publication.dead_lettered).toBe(1);
    expect(value.retention.overdue).toBe(1);

    const snapshot = buildForecastLearningViewSnapshot(value);
    expect(snapshot).toMatchObject({
      routeId: "forecast-learning",
      routeLabel: "Forecast learning",
      facts: expect.arrayContaining([
        expect.objectContaining({ key: "closure_completeness", value: 0.8 }),
        expect.objectContaining({ key: "overdue_episodes", value: 1 }),
        expect.objectContaining({ key: "publication_debt", value: 2 }),
      ]),
      records: {
        outcomes: [
          { label: "false_negative", miss_origin: "pipeline", count: 1 },
        ],
      },
    });
  });

  it("rejects unreconciled episode totals, impossible debt counts, and duplicate outcomes", () => {
    const base = {
      source: "postgres",
      durable: true,
      episodes: {
        total: 10,
        closed: 4,
        open: 6,
        overdue: 1,
        abstained: 2,
        closure_completeness: 0.9,
      },
      outcomes: [{ label: "false_negative", miss_origin: "pipeline", count: 1 }],
      publication: { pending: 0, dead_lettered: 0, oldest_pending_at: null },
      retention: { pending: 2, overdue: 1 },
    };
    expect(() =>
      decodeForecastLearning({
        ...base,
        episodes: { ...base.episodes, closed: 9, open: 2 },
      }),
    ).toThrow(/totals do not reconcile/);
    expect(() =>
      decodeForecastLearning({
        ...base,
        episodes: { ...base.episodes, overdue: 7 },
      }),
    ).toThrow(/totals do not reconcile/);
    expect(() =>
      decodeForecastLearning({
        ...base,
        episodes: { ...base.episodes, abstained: 11 },
      }),
    ).toThrow(/totals do not reconcile/);
    expect(() =>
      decodeForecastLearning({
        ...base,
        retention: { pending: 1, overdue: 2 },
      }),
    ).toThrow(/retention overdue MUST NOT exceed pending/);
    expect(() =>
      decodeForecastLearning({
        ...base,
        outcomes: [base.outcomes[0]!, base.outcomes[0]!],
      }),
    ).toThrow(/outcome keys MUST be unique/);
  });
});
