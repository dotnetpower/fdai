// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { describe, expect, it } from "vitest";
import { OperationsApiClient } from "./api-operations-client";
import type { OperatorApiTransport } from "./api-transport";

function clientFor(receipt: unknown): OperationsApiClient {
  return new OperationsApiClient({
    postJson: () => Promise.resolve(receipt),
  } as unknown as OperatorApiTransport);
}

const BODY = {
  correlation_id: "corr-1",
} as Parameters<OperationsApiClient["intervene"]>[0];

describe("incident intervention receipt", () => {
  const receipt = {
    request_id: "intervention-1",
    correlation_id: "corr-1",
    dispatch_status: "recorded",
    accepted_at: "2026-12-26T00:00:00Z",
    durably_queued: true,
  };

  it("accepts a stored request", async () => {
    await expect(clientFor(receipt).intervene(BODY, "key-1")).resolves.toMatchObject(receipt);
  });

  it("does not report a request that nothing handles as done", async () => {
    const unused = { ...receipt, dispatch_status: "no_consumer", durably_queued: false };
    await expect(clientFor(unused).intervene(BODY, "key-1")).rejects.toThrow("nothing handles it yet");
  });
});
