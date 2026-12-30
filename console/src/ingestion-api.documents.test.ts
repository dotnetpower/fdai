// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { afterEach, describe, expect, test, vi } from "vitest";
import type { OperatorApiClient } from "./api";
import type { ConsoleConfig } from "./config";
import { IngestionApiClient } from "./ingestion-api";

const config = {
  ingestionApiBaseUrl: "https://ingestion.example.com",
} as ConsoleConfig;

describe("IngestionApiClient document catalog", () => {
  afterEach(() => vi.unstubAllGlobals());

  test("lists one encoded collection through the authenticated API boundary", async () => {
    const items = [{
      document_id: "document-1",
      version_id: "version-1",
      source_name: "guide.txt",
      size_bytes: 7,
      media_type: "text/plain",
      state: "ready",
      classification: "unclassified",
      purposes: ["knowledge_base"],
      created_at: "2026-09-05T03:00:00Z",
      updated_at: "2026-09-05T03:01:00Z",
      active: true,
      available: true,
      warnings: [],
    }];
    const fetch = vi.fn().mockResolvedValue(Response.json({ items }));
    vi.stubGlobal("fetch", fetch);
    const client = new IngestionApiClient(config, {
      authorizationHeader: vi.fn().mockResolvedValue("Bearer test-token"),
    } as unknown as OperatorApiClient);

    await expect(client.listDocuments("shared knowledge", 25)).resolves.toEqual(items);

    expect(String(fetch.mock.calls[0]![0])).toBe(
      "https://ingestion.example.com/documents?collection_id=shared+knowledge&limit=25",
    );
    expect(new Headers(fetch.mock.calls[0]![1].headers).has("authorization")).toBe(true);
  });

  test("uses governed version endpoints for preview, download, and deletion", async () => {
    const fetch = vi.fn()
      .mockResolvedValueOnce(Response.json({
        document_id: "document-1",
        version_id: "version-1",
        units: [],
        warnings: [],
      }))
      .mockResolvedValueOnce(new Response("source", { status: 200 }))
      .mockResolvedValueOnce(Response.json({ state: "deleting" }, { status: 202 }))
      .mockResolvedValueOnce(Response.json({
        upload_id: "promoted-upload",
        document_id: "promoted-document",
        version_id: "promoted-version",
        source_name: "guide.txt",
        state: "uploading",
        collection_id: "shared-knowledge",
      }, { status: 202 }));
    vi.stubGlobal("fetch", fetch);
    const client = new IngestionApiClient(config, {
      authorizationHeader: vi.fn().mockResolvedValue("******"),
    } as unknown as OperatorApiClient);

    await client.previewDocument("document-1", "version-1");
    await expect(client.downloadDocument("document-1", "version-1"))
      .resolves.toBeInstanceOf(Blob);
    await client.deleteDocument("document-1", "version-1");
    await client.promoteDocument("document-1", "version-1", "shared-knowledge");

    expect(fetch.mock.calls.map(([url, init]) => [String(url), init.method])).toEqual([
      ["https://ingestion.example.com/documents/document-1/versions/version-1/preview", "GET"],
      ["https://ingestion.example.com/documents/document-1/versions/version-1/download", "GET"],
      ["https://ingestion.example.com/documents/document-1/versions/version-1", "DELETE"],
      ["https://ingestion.example.com/documents/document-1/versions/version-1/promote", "POST"],
    ]);
  });

  test("loads one authorized document version history", async () => {
    const items = [{
      document_id: "document-1",
      version_id: "version-1",
      source_name: "guide.txt",
    }];
    const fetch = vi.fn().mockResolvedValue(Response.json({ items }));
    vi.stubGlobal("fetch", fetch);
    const client = new IngestionApiClient(config, {
      authorizationHeader: vi.fn().mockResolvedValue("******"),
    } as unknown as OperatorApiClient);

    await expect(client.listDocumentVersions("document/1")).resolves.toEqual(items);

    expect(String(fetch.mock.calls[0]![0])).toBe(
      "https://ingestion.example.com/documents/document%2F1/versions",
    );
  });
});
