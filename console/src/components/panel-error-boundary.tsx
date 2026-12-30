// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { Component, type ComponentChildren } from "preact";
import { t } from "../i18n";

interface Props {
  readonly children: ComponentChildren;
}

interface State {
  readonly error: Error | null;
}

export class PanelErrorBoundary extends Component<Props, State> {
  override state: State = { error: null };

  static override getDerivedStateFromError(error: unknown): State {
    return { error: error instanceof Error ? error : new Error(String(error)) };
  }

  render() {
    if (this.state.error) {
      return (
        <div class="state-block state-error" role="alert">
          <span class="state-icon" aria-hidden="true">!</span>
          <div>
            <strong>{t("shared.panelFailed")}</strong>
            <p class="muted small">{this.state.error.message}</p>
            <button type="button" class="btn" onClick={() => window.location.reload()}>
              {t("shared.reloadConsole")}
            </button>
          </div>
        </div>
      );
    }
    return this.props.children;
  }
}
