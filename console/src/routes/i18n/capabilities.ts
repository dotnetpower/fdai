// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { getLocale } from "../../i18n";
import en from "./capabilities.en.json";
import ko from "./capabilities.ko.json";
import { t as governanceText } from "./governance";

type Catalog = Record<string, unknown>;

const CATALOGS: Record<"en" | "ko", Catalog> = { en, ko };

function lookup(catalog: Catalog, key: string): string | undefined {
  let cursor: unknown = catalog;
  for (const part of key.replace(/^governance\.capabilities\./, "").split(".")) {
    if (typeof cursor !== "object" || cursor === null) return undefined;
    cursor = (cursor as Record<string, unknown>)[part];
  }
  return typeof cursor === "string" && cursor.length > 0 ? cursor : undefined;
}

export function t(key: string, params?: Record<string, string | number>): string {
  const template = key.startsWith("governance.capabilities.")
    ? lookup(CATALOGS[getLocale()], key) ?? lookup(en, key)
    : undefined;
  if (template === undefined) return governanceText(key, params);
  if (params === undefined) return template;
  return template.replace(/\{(\w+)\}/g, (whole, name: string) =>
    name in params ? String(params[name]) : whole,
  );
}
