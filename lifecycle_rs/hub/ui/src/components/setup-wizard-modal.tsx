// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { useCallback, useEffect, useRef, useState } from "preact/hooks";
import { authenticatedFetch, isRemoteMsalSession } from "../auth";
import { tr, useHubLocale, type HubLocale } from "../locale";
import { navigate } from "../router";
import "./setup-wizard-modal.css";

export interface SetupWizardLaunchOptions {
  runtime?: string;
  database?: string;
  region?: string;
  edition?: string;
  channel?: string;
  release?: string;
  lang?: HubLocale;
  fresh?: boolean;
}

interface MountedSetupWizard {
  destroy(): void;
  setLocale(next: HubLocale): void;
  setTheme(next: "light" | "dark"): void;
  refresh(): void;
  openLogs(): void;
}

interface SetupWizardStatusSnapshot {
  phase?: string;
  deployment_ready?: boolean;
  message?: string;
  log_summary?: {
    count?: number;
    has_errors?: boolean;
    has_warnings?: boolean;
    has_exec_output?: boolean;
  } | null;
  execution?: {
    dry_run?: boolean;
    status?: string;
  } | null;
}

type SetupWizardMounter = (options: {
  root: HTMLElement;
  embedded: boolean;
  search: string;
  locale: HubLocale;
  fetchImpl?: (path: string, init?: RequestInit) => Promise<Response>;
  onNavigate?: (href: string) => void;
  onArchChange?: (archLabel: string) => void;
  onStatusChange?: (status: SetupWizardStatusSnapshot) => void;
}) => MountedSetupWizard;

declare global {
  interface Window {
    __fdaiMountSetupWizard?: SetupWizardMounter;
  }
}

export const OPEN_SETUP_WIZARD_EVENT = "fdai:open-setup-wizard";
export const SETUP_WIZARD_CLOSED_EVENT = "fdai:setup-wizard-closed";

export function buildSetupWizardSearch(opts?: SetupWizardLaunchOptions): string {
  if (!opts) return "";
  const qs = new URLSearchParams();
  if (opts.runtime) qs.set("runtime", opts.runtime);
  if (opts.database) qs.set("database", opts.database);
  if (opts.region) qs.set("region", opts.region);
  if (opts.edition) qs.set("edition", opts.edition);
  if (opts.lang) qs.set("lang", opts.lang);
  if (opts.channel) qs.set("channel", opts.channel);
  if (opts.release) qs.set("release", opts.release);
  if (opts.fresh) qs.set("fresh", "1");
  const str = qs.toString();
  return str ? `?${str}` : "";
}

export function buildSetupWizardHref(opts?: SetupWizardLaunchOptions): string {
  return `/setup${buildSetupWizardSearch(opts)}`;
}

export function openSetupWizardModal(opts?: SetupWizardLaunchOptions): void {
  window.dispatchEvent(
    new CustomEvent<SetupWizardLaunchOptions>(OPEN_SETUP_WIZARD_EVENT, {
      detail: opts ?? {},
    }),
  );
}

function isDryRunVerifiedStatus(status: SetupWizardStatusSnapshot | null | undefined): boolean {
  if (!status || status.phase !== "unverified") return false;
  if (status.execution?.dry_run === true && status.execution?.status === "succeeded") return true;
  return typeof status.message === "string" && status.message.startsWith("Dry-run plan verified");
}

function phaseBadgeLabel(phase: string, locale: HubLocale, dryRunVerified = false): string {
  if (dryRunVerified) {
    return tr(locale, "Dry-run verified", "드라이런 완료");
  }
  switch (phase) {
    case "working":
      return tr(locale, "Running in background", "배포 진행 중");
    case "review":
      return tr(locale, "Approval required", "승인 필요");
    case "ready":
      return tr(locale, "Verified ready", "설치 완료");
    case "failed":
    case "blocked":
    case "interrupted":
    case "unverified":
      return tr(locale, "Attention needed", "점검 필요");
    default:
      return "";
  }
}

function prefersReducedMotion(): boolean {
  try {
    return window.matchMedia("(prefers-reduced-motion: reduce)").matches;
  } catch {
    return false;
  }
}

let setupAssetsPromise: Promise<string> | null = null;

/**
 * Load the ~6k-line setup wizard (markup, styles, script) only when the modal first opens, so
 * it stays out of the operator app's initial bundle. The promise is cached for later opens.
 */
export function loadSetupWizardAssets(): Promise<string> {
  if (!setupAssetsPromise) {
    setupAssetsPromise = Promise.all([
      import("../../../assets/fdai_lifecycle_hub/setup_ui/index.html?raw"),
      import("../../../assets/fdai_lifecycle_hub/setup_ui/setup.css"),
      import("../../../assets/fdai_lifecycle_hub/setup_ui/setup.js"),
      import("../../../assets/fdai_lifecycle_hub/setup_ui/network-diagram.js"),
      import("../../../assets/fdai_lifecycle_hub/setup_ui/install-document.js"),
    ]).then(([html]) => html.default).catch((error: unknown) => {
      setupAssetsPromise = null;
      throw error;
    });
  }
  return setupAssetsPromise;
}

function mountWizardMarkup(container: HTMLElement, setupIndexHtml: string): void {
  container.replaceChildren();
  const doc = new DOMParser().parseFromString(setupIndexHtml, "text/html");
  const mainEl = doc.body.querySelector("main.wizard");
  if (mainEl) {
    // Convert <main> to <div> when embedded so the host page keeps a single <main> landmark.
    const wrapper = document.createElement("div");
    wrapper.className = mainEl.className;
    for (const child of Array.from(mainEl.childNodes)) {
      wrapper.appendChild(document.importNode(child, true));
    }
    container.appendChild(wrapper);
  }
}

export function SetupWizardModal({
  open,
  launchOptions,
  theme,
  remoteMode = false,
  onClose,
}: {
  open: boolean;
  launchOptions: SetupWizardLaunchOptions;
  theme: "light" | "dark";
  remoteMode?: boolean;
  onClose: () => void;
}) {
  const [locale] = useHubLocale();
  const dialogRef = useRef<HTMLDialogElement>(null);
  const hostRef = useRef<HTMLDivElement>(null);
  const wizardRef = useRef<MountedSetupWizard | null>(null);
  const closeTimerRef = useRef<number | null>(null);
  const [closing, setClosing] = useState(false);
  const [archTag, setArchTag] = useState("ACA · Self-hosted PG");
  const [wizardPhase, setWizardPhase] = useState<string>("");
  const [dryRunVerified, setDryRunVerified] = useState(false);
  const [logTone, setLogTone] = useState<"none" | "warn" | "error">("none");
  const [assetsLoading, setAssetsLoading] = useState(false);
  const [loadFailed, setLoadFailed] = useState(false);

  const finishClose = useCallback(() => {
    if (closeTimerRef.current !== null) {
      window.clearTimeout(closeTimerRef.current);
      closeTimerRef.current = null;
    }
    wizardRef.current?.destroy();
    wizardRef.current = null;
    hostRef.current?.replaceChildren();
    const dialog = dialogRef.current;
    if (dialog?.open) dialog.close();
    document.body.classList.remove("lc-setup-modal-open");
    setClosing(false);
    onClose();
  }, [onClose]);

  const requestClose = useCallback(() => {
    if (closing) return;
    if (prefersReducedMotion()) {
      finishClose();
      return;
    }
    setClosing(true);
    closeTimerRef.current = window.setTimeout(finishClose, 195);
  }, [closing, finishClose]);

  useEffect(() => {
    const dialog = dialogRef.current;
    const host = hostRef.current;
    if (!dialog || !host) return;

    if (!open) {
      if (closeTimerRef.current !== null) {
        window.clearTimeout(closeTimerRef.current);
        closeTimerRef.current = null;
      }
      wizardRef.current?.destroy();
      wizardRef.current = null;
      host.replaceChildren();
      if (dialog.open) dialog.close();
      document.body.classList.remove("lc-setup-modal-open");
      setClosing(false);
      return;
    }

    setClosing(false);
    setWizardPhase("");
    setDryRunVerified(false);
    setLogTone("none");
    setLoadFailed(false);
    host.dataset.theme = theme;
    host.lang = launchOptions.lang ?? locale;

    if (dialog.isConnected && !dialog.open) {
      dialog.showModal();
    }
    dialog.focus({ preventScroll: true });
    document.body.classList.add("lc-setup-modal-open");

    let cancelled = false;
    setAssetsLoading(true);
    void loadSetupWizardAssets().then(
      (setupIndexHtml) => {
        if (cancelled) return;
        setAssetsLoading(false);
        mountWizardMarkup(host, setupIndexHtml);
        const mounter = window.__fdaiMountSetupWizard;
        if (typeof mounter !== "function") return;
        wizardRef.current = mounter({
          root: host,
          embedded: true,
          search: buildSetupWizardSearch({ ...launchOptions, lang: launchOptions.lang ?? locale }),
          locale: launchOptions.lang ?? locale,
          fetchImpl: authenticatedFetch,
          onNavigate: (href: string) => {
            finishClose();
            navigate(href);
          },
          onArchChange: (nextArch: string) => {
            setArchTag(nextArch);
          },
          onStatusChange: (nextStatus: SetupWizardStatusSnapshot) => {
            setWizardPhase(nextStatus?.phase ?? "");
            setDryRunVerified(isDryRunVerifiedStatus(nextStatus));
            const ls = nextStatus?.log_summary;
            if (ls?.has_errors) setLogTone("error");
            else if (ls?.has_warnings) setLogTone("warn");
            else setLogTone("none");
          },
        });
      },
      () => {
        if (cancelled) return;
        setAssetsLoading(false);
        setLoadFailed(true);
      },
    );

    return () => {
      cancelled = true;
      if (closeTimerRef.current !== null) {
        window.clearTimeout(closeTimerRef.current);
        closeTimerRef.current = null;
      }
      wizardRef.current?.destroy();
      wizardRef.current = null;
      host.replaceChildren();
      if (dialog.open) dialog.close();
      document.body.classList.remove("lc-setup-modal-open");
    };
  }, [open, launchOptions]);

  const handleEscape = useCallback((): boolean => {
    const host = hostRef.current;
    if (host) {
      const consumedAt = Number(host.dataset.fdaiEscConsumedAt || "0");
      if (consumedAt > 0 && Date.now() - consumedAt < 120) {
        delete host.dataset.fdaiEscConsumedAt;
        return true;
      }
      const openSupportLog = host.querySelector<HTMLElement>("#support-log-drawer:not([hidden])");
      if (openSupportLog) {
        openSupportLog.hidden = true;
        return true;
      }
      const openPerm = host.querySelector<HTMLElement>("#perm-drawer:not([hidden])");
      const openRollback = host.querySelector<HTMLElement>("#rollback-plan-drawer:not([hidden])");
      const openAbort = host.querySelector<HTMLElement>("#abort-confirm-panel:not([hidden])");
      if (openPerm || openRollback || openAbort) {
        if (openRollback) openRollback.hidden = true;
        if (openPerm) {
          openPerm.hidden = true;
          const btn = host.querySelector<HTMLButtonElement>("#toggle-perm-btn");
          if (btn) {
            btn.setAttribute("aria-expanded", "false");
            btn.dataset.i18n = "showPermDetails";
            btn.textContent = tr(locale, "Permission details", "권한 상세 보기");
          }
        }
        if (openAbort) {
          openAbort.hidden = true;
          const inp = host.querySelector<HTMLInputElement>("#abort-confirm-input");
          const sub = host.querySelector<HTMLButtonElement>("#abort-confirm-submit");
          if (inp) inp.value = "";
          if (sub) sub.disabled = true;
        }
        return true;
      }
    }
    requestClose();
    return true;
  }, [locale, requestClose]);

  useEffect(() => {
    if (!open) return;
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key !== "Escape") return;
      event.preventDefault();
      handleEscape();
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [open, handleEscape]);

  useEffect(() => {
    if (!open) return;
    wizardRef.current?.setLocale(locale);
  }, [open, locale]);

  useEffect(() => {
    if (!open) return;
    if (hostRef.current) hostRef.current.dataset.theme = theme;
    wizardRef.current?.setTheme(theme);
  }, [open, theme]);

  const { fresh: _discardFresh, ...standaloneLaunchOptions } = launchOptions;
  const standaloneHref = buildSetupWizardHref({ ...standaloneLaunchOptions, lang: locale });
  const phaseLabel = phaseBadgeLabel(wizardPhase, locale, dryRunVerified);
  const pillPhase = dryRunVerified ? "ready" : wizardPhase;

  return (
    <dialog
      ref={dialogRef}
      tabIndex={-1}
      class={`lc-setup-modal${closing ? " is-closing" : ""}`}
      aria-labelledby="lc-setup-modal-title"
      onCancel={(event) => {
        event.preventDefault();
        handleEscape();
      }}
      onClick={(event) => {
        if (event.target === dialogRef.current) {
          requestClose();
        }
      }}
    >
      <header class="lc-setup-modal-header">
        <div class="lc-setup-modal-title-group">
          <img
            src="/brand/fdai-logo.png"
            alt=""
            class="lc-setup-modal-brand-img"
            width="24"
            height="24"
            aria-hidden="true"
          />
          <div class="lc-setup-modal-title-wrap">
            <h2 id="lc-setup-modal-title" class="lc-setup-modal-title">
              {tr(locale, "FDAI Setup Wizard", "FDAI 설치 마법사")}
            </h2>
            <span class="lc-setup-modal-arch-pill">{archTag}</span>
            {phaseLabel && (
              <span class="lc-setup-modal-phase-pill" data-phase={pillPhase}>
                <span class="lc-setup-modal-phase-dot" aria-hidden="true" />
                {phaseLabel}
              </span>
            )}
          </div>
        </div>
        <div class="lc-setup-modal-actions">
          <button
            type="button"
            class="lc-setup-modal-logs"
            data-log-tone={logTone}
            onClick={() => wizardRef.current?.openLogs()}
            title={tr(locale, "View & copy masked install logs", "마스킹된 설치 로그 보기 및 복사")}
            aria-label={tr(locale, "View & copy masked install logs", "마스킹된 설치 로그 보기 및 복사")}
          >
            <svg width="13" height="13" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
              <path d="M3 3.5h10M3 7.5h10M3 11.5h6.5" />
            </svg>
            <span>{tr(locale, "View logs", "로그 보기")}</span>
            {logTone !== "none" && <span class="lc-setup-modal-log-dot" aria-hidden="true" />}
          </button>
          <button
            type="button"
            class="lc-setup-modal-refresh"
            onClick={() => wizardRef.current?.refresh()}
            title={tr(locale, "Refresh setup status", "설치 상태 새로 고침")}
            aria-label={tr(locale, "Refresh setup status", "설치 상태 새로 고침")}
          >
            <svg width="13" height="13" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
              <path d="M13.5 8a5.5 5.5 0 1 1-1.4-3.7" />
              <path d="M13.5 2.5v3h-3" />
            </svg>
            <span>{tr(locale, "Refresh", "새로 고침")}</span>
          </button>
          {!remoteMode && !isRemoteMsalSession() && (
            <a
              href={standaloneHref}
              target="_blank"
              rel="noopener noreferrer"
              class="lc-setup-modal-popout"
              title={tr(locale, "Open full-page wizard in a new tab", "별도 탭으로 전체 화면 열기")}
            >
              <svg width="13" height="13" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                <path d="M9.5 2.5h4v4" />
                <path d="M13.5 2.5 7 9" />
                <path d="M12 9v3.5a1 1 0 0 1-1 1H3.5a1 1 0 0 1-1-1V5a1 1 0 0 1 1-1H7" />
              </svg>
              <span>{tr(locale, "Full page", "새 탭으로 열기")}</span>
            </a>
          )}
          <button
            type="button"
            class="lc-setup-modal-close"
            onClick={requestClose}
            aria-label={tr(locale, "Close setup wizard", "설치 마법사 닫기")}
          >
            <svg width="13" height="13" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" aria-hidden="true">
              <path d="M3.5 3.5 12.5 12.5" />
              <path d="M12.5 3.5 3.5 12.5" />
            </svg>
            <kbd>ESC</kbd>
          </button>
        </div>
      </header>
      <div class="lc-setup-modal-body">
        <div
          ref={hostRef}
          class="setup-wizard-root setup-wizard-embedded lc-setup-modal-host"
          data-theme={theme}
        />
        {assetsLoading && (
          <p class="note" role="status" aria-busy="true">
            {tr(locale, "Loading the setup wizard...", "설치 마법사를 불러오는 중...")}
          </p>
        )}
        {loadFailed && (
          <p class="banner fail" role="alert">
            {tr(
              locale,
              "The setup wizard could not be loaded. Close this dialog and try again.",
              "설치 마법사를 불러오지 못했습니다. 이 창을 닫고 다시 시도하세요.",
            )}
          </p>
        )}
      </div>
    </dialog>
  );
}
