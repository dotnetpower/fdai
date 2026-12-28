import { beforeEach, describe, expect, it, vi } from "vitest";
import { authenticatedFetch } from "../../../hub/ui/src/auth";
import { reportsFailure } from "./installation-reports";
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
    reports: [report], total: 41,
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

  it.each([
    { ...page, schema_version: "fdai.release.installation-storage.v1" },
    { ...page, total: -1 },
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
