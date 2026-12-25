/** Deterministic presentation copy guard: checks terminology, overstatements, and context qualifiers. */

function collectSlideStrings(slide) {
  const fields = [];
  const walk = (node, path) => {
    if (node === null || node === undefined) return;
    if (typeof node === "string") {
      if (node.trim().length > 0) {
        fields.push({ path, text: node });
      }
      return;
    }
    if (Array.isArray(node)) {
      node.forEach((item, idx) => walk(item, `${path}[${idx}]`));
      return;
    }
    if (typeof node === "object") {
      for (const [key, val] of Object.entries(node)) {
        if (
          key === "id" ||
          key === "archetype" ||
          key === "transition" ||
          key === "svgKey" ||
          key === "pngKey" ||
          key === "imageKey" ||
          key === "diagramSvgKey" ||
          key === "diagramPngKey" ||
          key === "accentHex" ||
          key === "factRefs" ||
          key === "theme"
        ) {
          continue;
        }
        walk(val, path ? `${path}.${key}` : key);
      }
    }
  };

  walk(slide, "");
  return fields;
}

/**
 * Evaluate a Slide IR document against an editorial policy JSON.
 * Errors fail the gate; warnings are reported for operator review.
 * @param {object} ir
 * @param {object} policy
 */
export function runCopyGuard(ir, policy) {
  const findings = [];
  const termRules = policy?.termReplacements ?? [];
  const overstatementRules = policy?.overstatementPatterns ?? [];
  const qualifierRules = policy?.contextQualifiers ?? [];

  for (let i = 0; i < (ir?.slides ?? []).length; i += 1) {
    const slide = ir.slides[i];
    const slideNumber = i + 1;
    const fields = collectSlideStrings(slide);
    const fullSlideText = fields.map((f) => f.text).join("\n");

    for (const field of fields) {
      for (const rule of termRules) {
        if (!rule.avoid) continue;
        if (field.text.includes(rule.avoid)) {
          findings.push({
            slideNumber,
            slideId: slide.id,
            field: field.path,
            ruleId: rule.id ?? rule.avoid,
            kind: "terminology",
            severity: rule.severity ?? "error",
            matched: rule.avoid,
            prefer: rule.prefer ?? "",
            detail: `Slide ${slideNumber} (${field.path}): avoid "${rule.avoid}" -> prefer "${rule.prefer ?? ""}" (${rule.reason ?? "editorial policy"})`,
          });
        }
      }

      for (const rule of overstatementRules) {
        if (!rule.pattern) continue;
        // fdai-ignore: fdai-ql/hot-causal-zero-shot-redos reason=the pattern comes from the policy file of the person who runs the tool
        const rx = new RegExp(rule.pattern, "gu");
        let match;
        while ((match = rx.exec(field.text)) !== null) {
          findings.push({
            slideNumber,
            slideId: slide.id,
            field: field.path,
            ruleId: rule.id ?? rule.pattern,
            kind: "overstatement",
            severity: rule.severity ?? "error",
            matched: match[0],
            prefer: rule.suggestion ?? "",
            detail: `Slide ${slideNumber} (${field.path}): overstatement "${match[0]}" -> ${rule.suggestion ?? "use neutral grounded phrasing"}`,
          });
        }
      }
    }

    for (const rule of qualifierRules) {
      if (!rule.pattern) continue;
      // fdai-ignore: fdai-ql/hot-causal-zero-shot-redos reason=the pattern comes from the policy file of the person who runs the tool
      const rx = new RegExp(rule.pattern, "u");
      const m = fullSlideText.match(rx);
      if (m) {
        const required = rule.requireOneOf ?? [];
        const hasQualifier = required.some((tok) => fullSlideText.includes(tok));
        if (!hasQualifier) {
          findings.push({
            slideNumber,
            slideId: slide.id,
            field: "slide",
            ruleId: rule.id ?? rule.pattern,
            kind: "missing-qualifier",
            severity: rule.severity ?? "warn",
            matched: m[0],
            prefer: rule.suggestion ?? "",
            detail: `Slide ${slideNumber}: "${m[0]}" lacks context qualifier (${required.join(", ")}) -> ${rule.suggestion ?? ""}`,
          });
        }
      }
    }
  }

  const errorCount = findings.filter((f) => f.severity === "error").length;
  const warningCount = findings.filter((f) => f.severity === "warn").length;

  return {
    passed: errorCount === 0,
    errorCount,
    warningCount,
    slidesChecked: (ir?.slides ?? []).length,
    findings,
  };
}

/**
 * Format the editorial policy into a concise prompt block for LLM slide generation.
 * @param {object} policy
 * @param {string} [audience]
 */
export function formatPolicyPromptBlock(policy, audience = "executive") {
  const lines = [
    `# Editorial Policy: ${policy?.name ?? "Presentation Policy"}`,
    "## Tone Principles",
    ...(policy?.tonePrinciples ?? []).map((p) => `- ${p}`),
    "## Preferred Terminology",
    ...(policy?.termReplacements ?? []).map(
      (r) => `- Avoid "${r.avoid}" -> Use "${r.prefer}" (${r.reason ?? r.severity})`,
    ),
    "## Prohibited Overstatements",
    ...(policy?.overstatementPatterns ?? []).map(
      (r) => `- Avoid /${r.pattern}/ -> ${r.suggestion}`,
    ),
  ];
  const preset = policy?.audiencePresets?.[audience];
  if (preset) {
    lines.push(
      `## Audience Preset (${preset.label})`,
      `- Target density: <= ${preset.maxWordsPerSlide} words per slide`,
      `- Guidance: ${preset.guidance}`,
    );
  }
  return lines.join("\n");
}
