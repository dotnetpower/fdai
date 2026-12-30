// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import type { SetupSession } from "../setup-session";
import type { HubLocale } from "../locale";
import { SetupWizardLink } from "./setup-wizard-link";

/** The open wizard session, always above everything else on the first page. */
export function SetupSessionBanner({ session, locale }: { session: SetupSession; locale: HubLocale }) {
  return (
    <section class={`lc-session is-${session.kind}`} role="status">
      <div class="lc-session-copy">
        <strong>{session.title}</strong>
        <span>{session.detail}</span>
      </div>
      <SetupWizardLink locale={locale} class="btn primary">
        {session.action}
      </SetupWizardLink>
    </section>
  );
}
