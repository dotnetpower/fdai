// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import assert from "node:assert/strict";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";

import { remarkRewriteLinks, repositorySourceUrl } from "../src/plugins/rewrite-links.mjs";

test("repository source URLs follow existing file and directory targets", () => {
  const cases = [
    [
      "rule-catalog/workflows",
      "https://github.com/dotnetpower/fdai/tree/main/rule-catalog/workflows",
    ],
    [
      "services_rs/core-control-plane/src/azure_inventory_observer",
      "https://github.com/dotnetpower/fdai/tree/main/services_rs/core-control-plane/src/azure_inventory_observer",
    ],
    [
      "infra/envs/staging.tfvars.example",
      "https://github.com/dotnetpower/fdai/blob/main/infra/envs/staging.tfvars.example",
    ],
    [
      ".github/CODEOWNERS",
      "https://github.com/dotnetpower/fdai/blob/main/.github/CODEOWNERS",
    ],
  ];

  for (const [target, expected] of cases) {
    assert.equal(repositorySourceUrl(target), expected, target);
  }
});

test("repository source URLs preserve anchors and reject missing targets", () => {
  assert.equal(
    repositorySourceUrl(".github/CODEOWNERS", "approval-boundary"),
    "https://github.com/dotnetpower/fdai/blob/main/.github/CODEOWNERS#approval-boundary",
  );
  assert.equal(repositorySourceUrl("missing/source-without-extension"), null);
  assert.equal(repositorySourceUrl("../outside-repository"), null);
});

test("images beside a guide resolve to the canonical file from both locale mounts", () => {
  const siteRoot = fileURLToPath(new URL("../", import.meta.url));
  const image = "images/console-monitoring-scope/scope-overview.en.png";
  const canonical = path.resolve(siteRoot, "../docs/user-guide/guides", image);
  for (const prefix of ["", "ko/"]) {
    const page = path.join(siteRoot, `src/content/docs/${prefix}guides/set-monitoring-scope.md`);
    const known = { type: "image", url: image };
    const missing = { type: "image", url: "images/missing.png" };
    const remote = { type: "image", url: "https://example.com/a.png" };
    remarkRewriteLinks()({ type: "root", children: [known, missing, remote] }, { path: page });
    assert.equal(path.resolve(path.dirname(page), known.url), canonical);
    assert.equal(missing.url, "images/missing.png");
    assert.equal(remote.url, "https://example.com/a.png");
  }
});
