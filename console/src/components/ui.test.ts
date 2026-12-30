// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { describe, expect, test } from "vitest";
import {
  dataTableHeaderClass,
  dataTableRowActionControls,
  dataTableMinWidth,
  kpiEvidenceLabel,
  kpiContentUpdateKey,
  mobileColumnLabel,
  safeExternalHref,
} from "./ui";

/**
 * ExternalLink is used to render URLs that originate on the Operator API wire
 * (rule provenance source_url, generated PR links, etc.). safeExternalHref
 * is the trust boundary: only absolute http(s) URLs pass; a javascript:,
 * data:, or vbscript: URI is dropped (DOM-based XSS, OWASP A03).
 */

describe("safeExternalHref", () => {
  test("passes absolute http(s) URLs through", () => {
    expect(safeExternalHref("https://example.com/x")).toBe("https://example.com/x");
    expect(safeExternalHref("http://localhost:8080/y")).toBe("http://localhost:8080/y");
  });

  test("rejects javascript: / data: / vbscript: URIs", () => {
    expect(safeExternalHref("javascript:alert(1)")).toBeNull();
    expect(safeExternalHref("JavaScript:alert(1)")).toBeNull();
    expect(safeExternalHref("data:text/html,<script>alert(1)</script>")).toBeNull();
    expect(safeExternalHref("vbscript:msgbox(1)")).toBeNull();
  });

  test("rejects unparseable, relative, and empty values", () => {
    expect(safeExternalHref("not a url")).toBeNull();
    expect(safeExternalHref("/relative/path")).toBeNull();
    expect(safeExternalHref("")).toBeNull();
  });
});

describe("responsive data-table labels", () => {
  test("prefers an explicit mobile label, then a text header, then the stable key", () => {
    expect(mobileColumnLabel({ key: "seq", header: "Sequence", mobileLabel: "Step", render: () => null }))
      .toBe("Step");
    expect(mobileColumnLabel({ key: "seq", header: "Sequence", render: () => null })).toBe("Sequence");
    expect(mobileColumnLabel({ key: "seq", header: null, render: () => null })).toBe("seq");
  });

  test("inherits numeric cell alignment in the header", () => {
    expect(dataTableHeaderClass({ key: "calls", header: "Calls", render: () => null, cellClass: "num" }))
      .toBe("num");
    expect(dataTableHeaderClass({
      key: "tokens",
      header: "Tokens",
      render: () => null,
      cellClass: "mono num",
      headerClass: "compact",
    })).toBe("compact num");
    expect(dataTableHeaderClass({ key: "name", header: "Name", render: () => null, cellClass: "mono" }))
      .toBeUndefined();
  });

  test("reserves readable constrained width for every visible column", () => {
    expect(dataTableMinWidth(1)).toBe("120px");
    expect(dataTableMinWidth(5)).toBe("600px");
    expect(dataTableMinWidth(8)).toBe("960px");
  });
});

describe("KPI evidence-state labels", () => {
  test("uses neutral shared copy for non-error evidence gaps", () => {
    expect(kpiEvidenceLabel("not-measured")).toBe("Not measured");
    expect(kpiEvidenceLabel("not-connected")).toBe("Source not connected");
    expect(kpiEvidenceLabel("insufficient-sample")).toBe("Insufficient sample");
    expect(kpiEvidenceLabel("not-applicable")).toBe("Not applicable");
  });
});

describe("KPI content update keys", () => {
  test("derives a stable semantic key from primitive visible content", () => {
    expect(kpiContentUpdateKey({
      evidenceState: "measured",
      value: "42%",
      hint: "Last 60 minutes",
      tone: "positive",
    })).toBe("measured|positive|42%|Last 60 minutes");
    expect(kpiContentUpdateKey({ value: 42 })).toBe("measured|default|42|");
  });

  test("requires an explicit update key for complex KPI content", () => {
    expect(kpiContentUpdateKey({ value: null })).toBeUndefined();
  });
});

describe("data-table row action controls", () => {
  test("references the detail region only from the active row", () => {
    expect(dataTableRowActionControls(true, "rule-detail-drawer")).toBe("rule-detail-drawer");
    expect(dataTableRowActionControls(false, "rule-detail-drawer")).toBeUndefined();
    expect(dataTableRowActionControls(true, undefined)).toBeUndefined();
  });
});
