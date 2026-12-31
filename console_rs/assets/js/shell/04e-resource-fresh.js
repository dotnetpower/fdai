// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

  // <fdai-fresh>
  // Tells a screen that the stored state of a resource changed (window.FdaiFresh), so that an open screen
  // and an open detail panel follow Azure without a refresh. The live pulse carries one version of all
  // resources. A change is never dropped: a screen that cannot draw now is asked again with every pulse.
  //
  //   FdaiFresh.on(async () => { ...read and draw...; return true; }, { every: 5000 });
  //
  // `false` or an error means "not yet". `every` is the shortest time between two reads.
  const FdaiFresh = (() => {
    const listeners = [];
    let version = "";
    let checked = 0;

    async function step(one) {
      if (one.busy || !version || one.seen === version || document.hidden || Date.now() - one.at < one.every) return;
      const now = version;
      one.busy = true;
      try {
        if ((await one.run()) !== false) {
          one.seen = now;
          one.at = Date.now();
        }
      } catch (err) {
        // The next pulse tries again, but not faster than usual.
        one.at = Date.now();
        window.__fdaiReportDiag?.("resource-fresh", err);
      } finally {
        one.busy = false;
      }
    }
    const all = () => listeners.forEach(step);

    window.addEventListener("fdai:live-pulse", (ev) => {
      const p = ev.detail || {};
      if (typeof p.states_checked_epoch_ms === "number") checked = p.states_checked_epoch_ms;
      if (typeof p.inventory_version === "string") version = p.inventory_version;
      all();
      showChecked();
    });
    document.addEventListener("visibilitychange", all);

    /** Every subscription was read at this time or later. 0 when nothing is recorded. */
    const checkedAt = () => checked;

    /** A time on the screen that follows the reads: <span data-state-checked="ISO time of the first drawing">. */
    function showChecked() {
      if (!checked || document.hidden) return;
      document.querySelectorAll("[data-state-checked]").forEach((node) => {
        const own = Date.parse(node.dataset.stateChecked) || 0;
        if (checked <= own) return;
        node.dataset.stateChecked = new Date(checked).toISOString();
        node.textContent = window.fdaiV1Humanize?.timestamp?.(node.dataset.stateChecked) || node.dataset.stateChecked;
      });
    }

    listeners.push({ run: () => FdaiParts.drawer.freshen(), every: 4000, seen: "", at: 0, busy: false });

    return {
      checkedAt,
      /** The version of the resources that the last pulse named. */
      version: () => version,
      /** The first pulse counts as a change too: the page may have been read just before it. */
      on(run, { every = 5000 } = {}) {
        const one = { run, every, seen: "", at: 0, busy: false };
        listeners.push(one);
        return one;
      },
    };
  })();
  window.FdaiFresh = FdaiFresh;
  // </fdai-fresh>

