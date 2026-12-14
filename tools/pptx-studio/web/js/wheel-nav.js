/**
 * Inertia-safe mouse wheel & trackpad slide navigation helper.
 * Prevents Mac/Windows smooth-scroll momentum from skipping multiple slides in one gesture.
 */
export function attachWheelSlideNav(
  element,
  { canNavigate, onStep, threshold = 40, cooldownMs = 360, decayMs = 150 } = {},
) {
  if (!element || typeof onStep !== "function") return () => {};

  let accumY = 0;
  let lastStepAt = 0;
  let decayTimer = null;

  const handler = (e) => {
    if (e.ctrlKey || e.metaKey) return;
    if (Math.abs(e.deltaX) > Math.abs(e.deltaY) && Math.abs(e.deltaX) > 6) return;
    if (typeof canNavigate === "function" && !canNavigate(e)) return;

    const now = Date.now();
    if (now - lastStepAt < cooldownMs) {
      e.preventDefault();
      accumY = 0;
      return;
    }

    const delta = e.deltaMode === 1 ? e.deltaY * 28 : e.deltaMode === 2 ? e.deltaY * 240 : e.deltaY;
    if (Math.abs(delta) < 1) return;

    e.preventDefault();
    accumY += delta;

    clearTimeout(decayTimer);
    decayTimer = setTimeout(() => {
      accumY = 0;
    }, decayMs);

    if (Math.abs(accumY) >= threshold) {
      const dir = accumY > 0 ? 1 : -1;
      accumY = 0;
      lastStepAt = now;
      onStep(dir);
    }
  };

  element.addEventListener("wheel", handler, { passive: false });
  return () => {
    clearTimeout(decayTimer);
    element.removeEventListener("wheel", handler);
  };
}
