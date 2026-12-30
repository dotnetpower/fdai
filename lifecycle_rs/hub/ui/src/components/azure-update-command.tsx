// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// A command that somebody runs elsewhere, with a button that copies it.
import { useEffect, useState } from "preact/hooks";
import { tr, type HubLocale } from "../locale";

export function CopyButton({ text, label, locale, primary = false }: { text: string; label: string; locale: HubLocale; primary?: boolean }) {
  const [state, setState] = useState<"" | "copied" | "failed">("");
  useEffect(() => {
    if (!state) return;
    const timer = window.setTimeout(() => setState(""), 1800);
    return () => window.clearTimeout(timer);
  }, [state]);
  return (
    <button
      type="button"
      class={`btn ${primary ? "primary" : ""}`}
      onClick={() => {
        void Promise.resolve()
          .then(() => navigator.clipboard.writeText(text))
          .then(() => setState("copied"), () => setState("failed"));
      }}
    >
      <span aria-live="polite">
        {state === "copied" ? tr(locale, "Copied ✓", "복사됨 ✓") : state === "failed" ? tr(locale, "Could not copy", "복사하지 못함") : label}
      </span>
    </button>
  );
}

export function CommandBlock({ command, label, locale }: {
  command: string;
  /** Where to run it. */
  label: string;
  locale: HubLocale;
}) {
  return (
    <div class="lu-command">
      <div class="lu-command-head">
        <span>{label}</span>
        <CopyButton text={command} label={tr(locale, "Copy", "복사")} locale={locale} />
      </div>
      <pre class="mono">{command}</pre>
    </div>
  );
}
