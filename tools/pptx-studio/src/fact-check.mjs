/** Deterministic numeric fact-check gate comparing deck figures against grounded source facts. */

function extractTextFromRichRuns(value) {
  if (typeof value === "string") return value;
  if (Array.isArray(value)) {
    return value.map((item) => (typeof item === "string" ? item : item?.text ?? "")).join("");
  }
  return "";
}

function collectSlideTexts(slide) {
  const chunks = [];
  const push = (v) => {
    const t = extractTextFromRichRuns(v).trim();
    if (t) chunks.push(t);
  };
  push(slide.eyebrow);
  push(slide.title);
  push(slide.brandSubtitle);
  push(slide.subtitle);
  push(slide.coverNote);
  push(slide.statement);
  push(slide.footer);
  for (const card of slide.cards ?? []) {
    push(card.kicker);
    push(card.metric);
    push(card.title);
    push(card.body);
  }
  for (const item of slide.bullets ?? []) {
    push(item.label);
    push(item.detail);
  }
  for (const badge of slide.callouts ?? []) {
    push(badge.label);
    push(badge.value);
  }
  for (const strip of slide.strips ?? []) {
    push(strip.title);
    push(strip.detail);
  }
  for (const tile of slide.tiles ?? []) {
    push(tile.name);
    push(tile.role);
  }
  for (const lane of slide.lanes ?? []) {
    push(lane.step);
    push(lane.stage);
    push(lane.caption);
    push(lane.title);
    push(lane.detail);
    for (const card of lane.cards ?? []) {
      push(card.badge);
      push(card.title);
      push(card.detail);
    }
  }
  return chunks.join(" ");
}

/**
 * Extract numeric tokens (excluding non-metric tier/version/aspect markers like T0, T1, T2, 16:9).
 */
export function extractNumericTokens(text) {
  const cleaned = String(text ?? "")
    .replace(/\b(?:T[0-2]|L\d{3}|v\d+(?:\.\d+)?|16:9|2x|3x)\b/gi, " ");
  const matches = cleaned.match(/\d+(?:[.,]\d+)?%?/g) ?? [];
  return matches.map((m) => m.replace(/,/g, ""));
}

/**
 * Verify that every metric number appearing on slides is grounded in source facts.
 * @param {object} ir
 * @param {{ facts: Array<{ id: string, value: string | number, aliases?: string[], source: string }> }} factsDoc
 */
export function runFactCheck(ir, factsDoc) {
  const allowedTokens = new Set();
  const factById = new Map();

  for (const fact of factsDoc?.facts ?? []) {
    factById.set(fact.id, fact);
    for (const token of extractNumericTokens(String(fact.value))) {
      allowedTokens.add(token);
    }
    for (const alias of fact.aliases ?? []) {
      for (const token of extractNumericTokens(String(alias))) {
        allowedTokens.add(token);
      }
    }
  }

  for (let i = 1; i <= (ir.slides?.length ?? 0); i += 1) {
    allowedTokens.add(String(i));
    allowedTokens.add(String(i).padStart(2, "0"));
  }

  const findings = [];
  const checkedSlides = [];

  for (let idx = 0; idx < (ir.slides ?? []).length; idx += 1) {
    const slide = ir.slides[idx];
    const slideNumber = idx + 1;

    for (const refId of slide.factRefs ?? []) {
      if (!factById.has(refId)) {
        findings.push({
          slide: slideNumber,
          kind: "missing-fact-ref",
          detail: `Slide ${slideNumber} references unknown fact id '${refId}'.`,
        });
      }
    }

    const bodyText = collectSlideTexts(slide);
    const numbers = extractNumericTokens(bodyText);
    const ungrounded = numbers.filter((tok) => !allowedTokens.has(tok));
    if (ungrounded.length > 0) {
      findings.push({
        slide: slideNumber,
        kind: "ungrounded-number",
        tokens: ungrounded,
        detail: `Slide ${slideNumber} contains numeric tokens not found in source facts: ${ungrounded.join(", ")}`,
      });
    }

    const wordCount = bodyText.split(/\s+/).filter(Boolean).length;
    const notesWordCount = String(slide.speakerNotes ?? "").split(/\s+/).filter(Boolean).length;
    checkedSlides.push({
      slide: slideNumber,
      id: slide.id,
      archetype: slide.archetype,
      numbersChecked: numbers.length,
      wordCount,
      notesWordCount,
    });
  }

  return {
    passed: findings.length === 0,
    findings,
    slides: checkedSlides,
  };
}
