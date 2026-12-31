// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    /** The person in `field` of a record: the name that the server added, or what the account ID tells. */
    function personName(rec, field = "actor") {
      const raw = String(rec?.[field] || "").trim().replace(/^local-azure-cli:/, "");
      return rec?.[`${field}_name`] || window.fdaiV1Humanize?.account?.(raw) || raw;
    }
