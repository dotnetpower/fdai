import { beforeEach, describe, expect, it, vi } from "vitest";
import { authenticatedFetch } from "../../../hub/ui/src/auth";
import {
  readDirectStorageInstallations,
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
