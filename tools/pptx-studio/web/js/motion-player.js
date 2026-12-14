/**
 * Real PPTX Motion & Transition Player for Slideshow and Editor Canvas.
 * Mirrors compiled OOXML timingXml (fade-glide, fade, zoom-in) and transitions (fade, morph FLIP).
 */

const activeAnimsByRoot = new WeakMap();

const SPEED_DUR_MS = {
  fast: 240,
  med: 420,
  slow: 680,
};

function trackAnim(root, anim) {
  if (!root || !anim) return;
  let list = activeAnimsByRoot.get(root);
  if (!list) {
    list = [];
    activeAnimsByRoot.set(root, list);
  }
  list.push(anim);
}

export function stopSlideAnimations(root) {
  if (!root) return;
  const list = activeAnimsByRoot.get(root);
  if (list) {
    for (const anim of list) {
      try {
        anim.cancel();
      } catch {
        // ignore
      }
    }
    list.length = 0;
  }
}

/**
 * Snapshot bounding boxes (in logical 1536x864 px) of `!!`-prefixed Morph objects before slide change.
 */
export function captureMorphSnapshot(slideEl) {
  const map = new Map();
  if (!slideEl) return map;
  slideEl.querySelectorAll("[data-morph-key]").forEach((el) => {
    const key = el.dataset.morphKey;
    if (!key) return;
    map.set(key, {
      left: parseFloat(el.style.left) || 0,
      top: parseFloat(el.style.top) || 0,
      width: parseFloat(el.style.width) || 0,
      height: parseFloat(el.style.height) || 0,
    });
  });
  return map;
}

/**
 * Play PPTX transition (fade / morph FLIP) and element entrance animations on a mounted `.ps-slide`.
 * Returns the number of animated elements triggered.
 */
export function playSlideAnimations(
  slideEl,
  {
    transition = "fade",
    speed = "med",
    prevMorphSnapshot = null,
    playTransition = true,
    playElements = true,
  } = {},
) {
  if (!slideEl || typeof slideEl.animate !== "function") return 0;
  stopSlideAnimations(slideEl);

  const transDur = SPEED_DUR_MS[speed] ?? SPEED_DUR_MS.med;
  const morphedKeys = new Set();

  // 1) Slide Transition
  if (playTransition && transition !== "none") {
    if (transition === "morph" && prevMorphSnapshot && prevMorphSnapshot.size > 0) {
      slideEl.querySelectorAll("[data-morph-key]").forEach((el) => {
        const key = el.dataset.morphKey;
        const prev = prevMorphSnapshot.get(key);
        if (!prev) return;
        const curLeft = parseFloat(el.style.left) || 0;
        const curTop = parseFloat(el.style.top) || 0;
        const curW = parseFloat(el.style.width) || 1;
        const curH = parseFloat(el.style.height) || 1;
        const dx = prev.left - curLeft;
        const dy = prev.top - curTop;
        const sx = Math.max(0.2, Math.min(4, prev.width / curW));
        const sy = Math.max(0.2, Math.min(4, prev.height / curH));
        if (Math.abs(dx) < 0.5 && Math.abs(dy) < 0.5 && Math.abs(sx - 1) < 0.01 && Math.abs(sy - 1) < 0.01) {
          return;
        }
        morphedKeys.add(key);
        const morphAnim = el.animate(
          [
            {
              transformOrigin: "top left",
              transform: `translate(${dx}px, ${dy}px) scale(${sx}, ${sy})`,
              opacity: 0.78,
            },
            {
              transformOrigin: "top left",
              transform: "translate(0px, 0px) scale(1, 1)",
              opacity: 1,
            },
          ],
          {
            duration: Math.max(380, transDur + 140),
            easing: "cubic-bezier(0.22, 1, 0.36, 1)",
            fill: "backwards",
          },
        );
        trackAnim(slideEl, morphAnim);
      });
    } else if (transition === "fade" || transition === "morph") {
      const slideAnim = slideEl.animate(
        [
          { opacity: 0.18 },
          { opacity: 1 },
        ],
        {
          duration: transDur,
          easing: "cubic-bezier(0.2, 0.8, 0.2, 1)",
          fill: "backwards",
        },
      );
      trackAnim(slideEl, slideAnim);
    }
  }

  if (!playElements) return morphedKeys.size;

  // 2) Element Entrance Micro-Animations (exact OOXML timingXml parity)
  const animatedEls = [...slideEl.querySelectorAll("[data-anim-preset]")];
  let count = 0;

  for (const el of animatedEls) {
    const preset = el.dataset.animPreset;
    if (!preset || preset === "none") continue;
    if (el.dataset.morphKey && morphedKeys.has(el.dataset.morphKey)) continue;

    const delayMs = Math.max(0, Number(el.dataset.animDelay) || 0);
    const durMs = Math.max(150, Number(el.dataset.animDur) || 450);

    let keyframes;
    let easing = "cubic-bezier(0.16, 1, 0.3, 1)";
    let duration = durMs;

    if (preset === "fade-glide") {
      // Mirrors OOXML M 0 0.018 L 0 0 (~16px upward decelerated glide) + Fade
      keyframes = [
        { opacity: 0, transform: "translateY(18px)" },
        { opacity: 1, transform: "translateY(0px)" },
      ];
      duration = durMs + 140;
    } else if (preset === "zoom-in") {
      keyframes = [
        { opacity: 0, transform: "scale(0.94)" },
        { opacity: 1, transform: "scale(1)" },
      ];
      duration = durMs;
    } else {
      // "fade"
      keyframes = [
        { opacity: 0 },
        { opacity: 1 },
      ];
      easing = "ease-out";
      duration = durMs;
    }

    const anim = el.animate(keyframes, {
      delay: delayMs,
      duration,
      easing,
      fill: "backwards",
    });
    trackAnim(slideEl, anim);
    count += 1;
  }

  return count + morphedKeys.size;
}
