// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { tr, type HubLocale } from "../locale";
import { EDITIONS, editionId, editionName, editionNote } from "../update-edition";

/** Which edition the installation has after the update. The first choice keeps the installed one. */
export function EditionChoice({ current, value, disabled, locale, onChange }: {
  /** Installed edition, when the search found it. */
  current: string | null | undefined;
  value: string;
  disabled: boolean;
  locale: HubLocale;
  onChange: (edition: string) => void;
}) {
  const installed = editionName(current, locale);
  const note = editionNote(current, value, locale);
  return (
    <div class="lu-edition">
      <label class="lc-field">
        <span>{tr(locale, "Edition", "에디션")}</span>
        <select class="input" value={value} disabled={disabled} onChange={(e) => onChange(e.currentTarget.value)}>
          <option value="">{installed ? tr(locale, `Keep ${installed}`, `지금 그대로 (${installed})`) : tr(locale, "Keep the installed one", "지금 그대로")}</option>
          {EDITIONS.filter((edition) => edition.id !== editionId(current)).map((edition) => (
            <option key={edition.id} value={edition.id}>{`${edition.name} · ${tr(locale, edition.en, edition.ko)}`}</option>
          ))}
        </select>
      </label>
      <p class="soft" role="status">{note}</p>
    </div>
  );
}
