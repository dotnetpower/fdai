// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { beforeEach, describe, expect, it, vi } from "vitest";
import { authenticatedFetch } from "../../../hub/ui/src/auth";
import { readStatusCode, reportsFailure, statusesOf, unreadText } from "./installation-reports";
import {
  readDirectReports,
  readDirectStorageInstallations,
  readProductionReports,
  readStorageInstallations,
  StorageReadError,
} from "./storage-installations";

vi.mock("../../../hub/ui/src/auth", () => ({ authenticatedFetch: vi.fn() }));
const fetch = vi.mocked(authenticatedFetch);
const readback = {
  schema_version: "fdai.release.installation-storage.v1",
  source_origin: "https://hub.msfdai.com", storage_backend: "blob",
  revision: 4, etag: "example-etag", installations: [], has_more: false,
};
beforeEach(() => fetch.mockReset());

describe("production installation storage reads", () => {
  it("uses a local session capability for only the read API", async () => {
    fetch.mockResolvedValueOnce(Response.json({ session_token: "example-capability" }));
    fetch.mockResolvedValueOnce(Response.json(readback));
    await expect(readStorageInstallations(20)).resolves.toEqual(readback);
    expect(fetch).toHaveBeenLastCalledWith("/v1/customer-installations/storage?offset=20",
      expect.objectContaining({ headers: { Authorization: "Bearer example-capability" }, cache: "no-store" }));
    expect(fetch).toHaveBeenCalledTimes(2);
  });

  it("does not substitute an empty list after upstream failure", async () => {
    fetch.mockResolvedValueOnce(Response.json({ session_token: "example-capability" }));
    fetch.mockResolvedValueOnce(Response.json({ error: "upstream unavailable" }, { status: 503 }));
    await expect(readStorageInstallations(0)).rejects.toThrow("HTTP 503");
  });

  it.each([
    { ...readback, source_origin: "http://127.0.0.1:8022" },
    { ...readback, storage_backend: "file" },
    { ...readback, etag: "" },
    { ...readback, installations: [{ subscription_id: "example", status: "requested" }] },
  ])("rejects non-authoritative or malformed readback", async invalid => {
    fetch.mockResolvedValueOnce(Response.json({ session_token: "example-capability" }));
    fetch.mockResolvedValueOnce(Response.json(invalid));
    await expect(readStorageInstallations(0)).rejects.toThrow("Invalid production installation storage response.");
  });

  it("reads production storage directly with the active Entra session without local /session", async () => {
    fetch.mockResolvedValueOnce(Response.json(readback));
    await expect(readDirectStorageInstallations(0)).resolves.toEqual(readback);
    expect(fetch).toHaveBeenCalledExactlyOnceWith(
      "/v1/customer-installations/storage?offset=0",
      expect.objectContaining({ cache: "no-store" }),
    );

    fetch.mockResolvedValueOnce(Response.json({ error: "Authorization header missing" }, { status: 401 }));
    let caught: unknown;
    try {
      await readDirectStorageInstallations(0);
    } catch (err) {
      caught = err;
    }
    expect(caught).toBeInstanceOf(StorageReadError);
    expect((caught as StorageReadError).status).toBe(401);
  });
});

describe("reports of installed environments", () => {
  const report = {
    installation_key: "a".repeat(64), subscription_id: "11111111-2222-3333-4444-555555555555",
    release_version: "0.6.102", region: "koreacentral", operation: "update",
    first_reported_at: "2026-12-01T00:00:00Z", last_reported_at: "2026-12-28T00:00:00Z",
  };
  const page = {
    schema_version: "fdai.release.installation-reports.v1", source_origin: "https://hub.msfdai.com",
    reports: [report], total: 41, cause_meanings: { N21: ["알림 전송: 알림 채널이 멈춤", "Alert delivery: an alert channel stopped"] as [string, string] },
  };
  const { schema_version: _, ...parsed } = page;

  it("reads them with the Entra session, or with the local capability on a loopback Hub", async () => {
    fetch.mockResolvedValueOnce(Response.json(page));
    await expect(readDirectReports(20)).resolves.toEqual(parsed);
    expect(fetch).toHaveBeenCalledExactlyOnceWith("/v1/installation-reports?offset=20",
      expect.not.objectContaining({ headers: expect.anything() }));

    fetch.mockResolvedValueOnce(Response.json({ session_token: "example-capability" }));
    fetch.mockResolvedValueOnce(Response.json(page));
    await expect(readProductionReports(0)).resolves.toEqual(parsed);
    expect(fetch).toHaveBeenLastCalledWith("/v1/installation-reports?offset=0",
      expect.objectContaining({ headers: { Authorization: "Bearer example-capability" } }));
  });

  it("explains the status code of an installation", () => {
    const read = (code: string) => readStatusCode(code, page.cause_meanings, "ko");
    expect(read("H1-0.7.5-2-N21.X29.+3.U1-MX")).toEqual({
      level: 2, causes: ["알림 전송: 알림 채널이 멈춤", "X29", "그 밖에 3가지", "확인하지 못한 점검 1개"],
    });
    expect(read("H1-0.7.5-0-OK-7K")).toEqual({ level: 0, causes: [] });
    expect(read("something else")).toBeNull();
  });

  it("tells the state after an update from the one before it", () => {
    const at = (time: string) => ({ code: "H1-0.7.13-0-OK-7K", code_at: time, unread_at: "" });
    const row = { ...report, operation: "update" as const, last_reported_at: "2026-12-30T04:29:40Z" };
    const early = at("2026-12-30T04:21:35Z"), late = at("2026-12-30T04:31:30Z");
    expect(statusesOf({ ...row, status: early })).toEqual({ before: early });
    expect(statusesOf({ ...row, status: late, status_before: early })).toEqual({ now: late, before: early });
    expect(statusesOf({ ...row, operation: "install", status: early })).toEqual({ now: early });
    expect(statusesOf(row)).toEqual({});
    const unread = { code: "", code_at: "", unread_at: "2026-12-30T04:21:35Z", release_version: "0.7.1" };
    expect(["unsupported", "stopped", ""].map(unread_reason => unreadText({ ...unread, unread_reason }, "ko")))
      .toEqual(["이 버전(0.7.1)은 상태를 알리지 않음", "앱이 꺼져 있었음", "읽지 못함"]);
  });

  it("reads a page of a Hub that keeps no status yet", async () => {
    const { cause_meanings: _none, ...earlier } = page;
    fetch.mockResolvedValueOnce(Response.json(earlier));
    await expect(readDirectReports(0)).resolves.toEqual({ ...parsed, cause_meanings: {} });
  });

  it.each([
    { ...page, schema_version: "fdai.release.installation-storage.v1" },
    { ...page, total: -1 },
    { ...page, reports: [{ ...report, status: { code: 5, code_at: "", unread_at: "" } }] },
    { ...page, reports: [{ ...report, installation_key: "<script>" }] },
    { ...page, reports: [{ ...report, operation: "delete" }] },
    { ...page, reports: [{ ...report, last_reported_at: "yesterday" }] },
  ])("rejects a malformed answer", async invalid => {
    fetch.mockResolvedValueOnce(Response.json(invalid));
    await expect(readDirectReports(0)).rejects.toThrow("Invalid installation reports response.");
  });

  it("leaves sign-in problems to the page and tells an old Hub from a failure", async () => {
    const outcome = async (status: number) => {
      fetch.mockResolvedValueOnce(Response.json({}, { status }));
      return readDirectReports(0).then(() => "read", reportsFailure);
    };
    expect([await outcome(401), await outcome(403), await outcome(404), await outcome(503)])
      .toEqual(["hidden", "hidden", "unsupported", "failed"]);
    expect(reportsFailure(new TypeError("offline"))).toBe("failed");
  });
});
