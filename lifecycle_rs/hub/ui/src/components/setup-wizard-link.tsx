// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import type { ComponentChildren } from "preact";
import type { HubLocale } from "../locale";
import { buildSetupWizardHref, openSetupWizardModal } from "./setup-wizard-modal";

/** Opens the wizard over the page; a modified click still opens it in its own tab. */
export function SetupWizardLink({
  locale,
  fresh = false,
  class: className,
  children,
}: {
  locale: HubLocale;
  fresh?: boolean;
  class: string;
  children: ComponentChildren;
}) {
  const launch = fresh ? { lang: locale, fresh: true } : { lang: locale };
  return (
    <a
      href={buildSetupWizardHref(launch)}
      class={className}
      onClick={(event) => {
        if (event.metaKey || event.ctrlKey || event.shiftKey || event.altKey || event.button !== 0) return;
        event.preventDefault();
        openSetupWizardModal(launch);
      }}
    >
      {children}
    </a>
  );
}
