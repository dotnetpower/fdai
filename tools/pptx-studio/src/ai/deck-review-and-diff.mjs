/** AI Visual Debugger, Storyline Reviewer, Presenter Script & Timing, Q&A/Appendix Generator, IR Diff & Selective Accept, @Mentions (Items 77-80, 82-83). */
import { AUDIENCE_PERSONAS } from "./deck-authoring.mjs";

/** Item 77: Visual debugger checking overflow risk, card density & bounds + proposing IR patches. */
export function diagnoseSlideVisuals(slide = {}, slideIndex = 0) {
  const issues = [];
  const patches = [];
  const titleText = typeof slide.title === "string" ? slide.title : "";
  if (titleText.length > 68) {
    issues.push({ code: "TITLE_OVERFLOW_RISK", severity: "warn", slideIndex, message: `Headline length (${titleText.length} chars) risks wrapping into 3+ lines.` });
    patches.push({ field: "title", before: titleText, after: `${titleText.slice(0, 60).trim()}…` });
  }
  const cards = Array.isArray(slide.cards) ? slide.cards : [];
  if (cards.length > 6) {
    issues.push({ code: "HIGH_CARD_DENSITY", severity: "warn", slideIndex, message: `${cards.length} cards exceed executive keynote density ceiling (6).` });
    patches.push({ field: "cards", action: "split_slide", keepCount: 4 });
  }
  const rawChars = JSON.stringify(slide).length;
  if (rawChars > 2800) {
    issues.push({ code: "TEXT_DENSITY_HIGH", severity: "info", slideIndex, message: "Slide carries high text volume; consider switching to report density or splitting." });
  }
  return { slideIndex, ok: issues.filter((i) => i.severity === "error").length === 0, issues, patches };
}

/** Item 78: Whole-deck storyline consistency, duplication, and logical flow review. */
export function reviewDeckStoryline(ir = {}) {
  const slides = ir?.slides ?? [];
  const findings = [];
  const seenTitles = new Map();
  slides.forEach((s, idx) => {
    const t = typeof s.title === "string" ? s.title.trim().toLowerCase() : "";
    if (t) {
      if (seenTitles.has(t)) {
        findings.push({ type: "duplicate-title", slideIndex: idx, message: `Duplicate slide title with slide #${seenTitles.get(t) + 1}.` });
      } else {
        seenTitles.set(t, idx);
      }
    }
    const diag = diagnoseSlideVisuals(s, idx);
    for (const iss of diag.issues) {
      findings.push({ type: iss.code.toLowerCase(), slideIndex: idx, message: iss.message });
    }
  });
  const hasOpening = slides[0]?.archetype === "cover";
  const hasClosing = slides[slides.length - 1]?.archetype === "closing";
  if (!hasOpening) findings.push({ type: "missing-opening", slideIndex: 0, message: "Deck does not begin with a cover slide." });
  if (!hasClosing && slides.length > 1) findings.push({ type: "missing-closing", slideIndex: slides.length - 1, message: "Deck does not end with a closing/CTA slide." });

  const score = Math.max(0, Math.min(100, 100 - findings.length * 8));
  return { slideCount: slides.length, score, findings };
}

/** Item 79: Generate audience & duration-tailored presenter scripts + per-slide timing allocation. */
export function generatePresenterScript(ir = {}, options = {}) {
  const slides = ir?.slides ?? [];
  const totalSec = Math.max(60, Math.round(Number(options.totalMinutes ?? 15) * 60));
  const persona = AUDIENCE_PERSONAS[options.persona] ?? AUDIENCE_PERSONAS.cio;
  const weights = slides.map((s) => (s.archetype === "cover" || s.archetype === "closing" || s.archetype === "chapter-morph" ? 0.5 : 1.0));
  const totalW = weights.reduce((a, b) => a + b, 0) || 1;

  return slides.map((s, idx) => {
    const sec = Math.max(15, Math.round((weights[idx] / totalW) * totalSec));
    const title = typeof s.title === "string" ? s.title : `Slide ${idx + 1}`;
    const script = s.speakerNotes?.trim()
      ? s.speakerNotes.trim()
      : `[${persona.label}] Walk through "${title}" emphasizing verifiable operational evidence and next decision.`;
    return { slideIndex: idx, slideId: s.id ?? `s-${idx + 1}`, speakingTimeSec: sec, script };
  });
}

/** Item 80: Auto-generate anticipated Q&A and Appendix slide drafts. */
export function generateQaAndAppendixSlides(ir = {}, options = {}) {
  const persona = AUDIENCE_PERSONAS[options.persona] ?? AUDIENCE_PERSONAS.cio;
  const topic = ir?.meta?.title ?? "Platform Architecture";
  const faqs = [
    { q: `How is ${topic} validated before production rollout?`, a: "Shadow-mode verification, dry-run checks, and explicit approval gates enforce safety before promotion." },
    { q: "What happens if telemetry is stale or incomplete?", a: "The control plane abstains or escalates to human review with an immutable audit record." },
    { q: "How does multi-subscription governance scale?", a: "Deterministic rule evaluation runs continuously across 50+ subscriptions without manual polling." },
    { q: "How are rollbacks tested?", a: "Every state-changing action requires a tested rollback plan and bounded blast-radius lock." },
  ];
  return [
    { id: `qa-${Date.now()}`, archetype: "faq-grid", eyebrow: "Q&A BRIEFING", title: `Anticipated Questions (${persona.label})`, faqs },
    {
      id: `appendix-${Date.now()}`,
      archetype: "comparison-table-native",
      eyebrow: "APPENDIX",
      title: "Verification & Audit Evidence Matrix",
      columns: [{ label: "Control", widthRatio: 1.5 }, { label: "Mechanism", widthRatio: 2 }, { label: "Status", align: "center" }],
      rows: [
        ["Approval Gate", "Explicit human or standing authorization", "Enforced"],
        ["Effect Verification", "Independent authoritative observation", "Enforced"],
        ["Two-Phase Audit", "Pre- and post-execution immutable ledger", "Enforced"],
      ],
    },
  ];
}

/** Item 82: Compute field-level IR diff and apply selectively accepted keys. */
export function computeIrPatchDiff(beforeSlide = {}, afterSlide = {}) {
  const keys = new Set([...Object.keys(beforeSlide), ...Object.keys(afterSlide)]);
  const entries = [];
  for (const key of keys) {
    const bVal = beforeSlide[key];
    const aVal = afterSlide[key];
    if (JSON.stringify(bVal) !== JSON.stringify(aVal)) {
      entries.push({ key, before: bVal, after: aVal });
    }
  }
  return entries;
}

export function applySelectiveIrDiff(beforeSlide = {}, diffEntries = [], acceptedKeys = []) {
  const allow = new Set(acceptedKeys);
  const next = JSON.parse(JSON.stringify(beforeSlide));
  for (const entry of diffEntries) {
    if (!allow.has(entry.key)) continue;
    if (entry.after === undefined) delete next[entry.key];
    else next[entry.key] = JSON.parse(JSON.stringify(entry.after));
  }
  return next;
}

/** Item 83: Resolve @slide-N, @facts, and @selection mentions into grounded prompt context. */
export function resolveMentionContext(prompt, { ir = null, facts = null, selection = null } = {}) {
  const text = String(prompt ?? "");
  const mentions = [];
  const context = {};

  for (const m of text.matchAll(/@slide-(\d+)/gi)) {
    const num = Number(m[1]);
    const slide = ir?.slides?.[num - 1] ?? null;
    if (slide) {
      mentions.push(`@slide-${num}`);
      context[`slide_${num}`] = slide;
    }
  }
  if (/@facts\b/i.test(text) && facts) {
    mentions.push("@facts");
    context.facts = facts;
  }
  if (/@selection\b/i.test(text) && selection) {
    mentions.push("@selection");
    context.selection = selection;
  }
  return { mentions, context };
}
