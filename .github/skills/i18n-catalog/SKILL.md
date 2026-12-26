---
name: i18n-catalog
description: |
  Author and validate FDAI's English/Korean localization mechanisms: paired
  developer docs, product message catalogs with English fallback, and Bragi
  locale rendering. Use when changing localized strings,
  `messages.{en,ko}.json`, bilingual doc pairs, or fixing catalog-parity or
  translation-sync gates. Use `translation-quality` for Korean prose quality.
version: 1.0.0
scope: repository
---

# i18n Catalog Workflow

The short-form contract is
[.github/instructions/language.instructions.md](../../instructions/language.instructions.md)
(always loaded). This skill is the runnable workflow that operationalizes
the four-layer policy across the code, docs, product catalogs, and CI
gates.

## The Layers (recap)

FDAI is **fully bilingual** - Korean is allowed anywhere in natural-language
text; there is no english-only gate. The layers below are **localization
mechanisms** (and a machine-record recommendation), not permission gates.

| Layer | Surface | Mechanism |
|-------|---------|-----------|
| **L0** | code, identifiers, logs, audit entries, event payloads, Rego, config keys | Korean is allowed, but machine records **SHOULD** stay English for replay / correlation. Identifiers / filenames / branch names MUST be ASCII. |
| **L1** | root `README.md` + `docs/**/*.md` | English `.md` + `-ko.md` sibling with a SHA-parity gate. |
| **L2** | operator console, CLI, chatops cards, notifications, docs site | Inline Korean, or English-source message catalogs + `ko` overlay with mandatory English fallback. |
| **L3** | Bragi narrator | Renders in operator locale. |

## L1: Doc Pair (`.md` + `-ko.md`)

Every user-facing markdown doc ships bilingual. Scope = root `README.md`
+ everything under `docs/**/*.md`. `.github/**` and `docs/internals/**`
are English canonical (no required `-ko.md` pair).

### File pair convention

- English is canonical: `foo.md`.
- Korean is a sibling: `foo-ko.md` (never Korean-only).
- The `-ko.md` file carries YAML front-matter:
  ```yaml
  ---
  translation_of: foo.md
  translation_source_sha: <git blob sha of foo.md at translation time>
  translation_revised: 2026-07-05
  ---
  ```
- Compute the SHA with `git hash-object foo.md`.

The SHA gate proves the pair is **in sync**; it does not judge whether the
Korean reads as Korean. For what stays English, the shared term standard, and
the defects bulk substitution introduces, load the
[translation-quality skill](../translation-quality/SKILL.md).

### Paired-update rule (MUST)

- **Any edit to `foo.md` MUST update `foo-ko.md` in the same PR**, and
  vice versa. Adding a new user-facing `foo.md` MUST add `foo-ko.md`.
- CI enforces this via [`scripts/quality/localization/check-translations.sh`](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/scripts/quality/localization/check-translations.sh):
  compares `git hash-object foo.md` against the `translation_source_sha`
  recorded in `foo-ko.md`.
- After updating and semantically reviewing each changed Korean translation against its source,
  run `python3 scripts/quality/localization/refresh-translation-sha.py <changed-reviewed-ko.md>`.
  Pass only those reviewed `*-ko.md` paths. A SHA refresh records review, not translation quality;
  never run a no-path sweep or stamp unrelated stale translations current.

### Content rules

- Same information, structure, headings. Translation, not rewrite.
- Preserve unchanged: code blocks, tables of technical values, links,
  filenames, domain vocabulary in backticks (`T0`, `T1`, `T2`, `HIL`,
  `trust-router`, `deterministic-engine`, `rule-catalog`, `risk-gate`,
  `remediation-pr`, `shadow-mode`).
- Cross-references point language-consistently: `foo-ko.md` links to
  `bar-ko.md` (not `bar.md`), unless the target is English-only
  (`.github/**`).

## L2: Message Catalogs

Every L2 surface exposes one catalog pair. English is the source of
truth; Korean MAY lag.

### Where they live

- CLI: [`cli/src/i18n/messages.{en,ko}.json`](../../../cli/src/i18n/)
- Console: [`console/src/i18n/messages.{en,ko}.json`](../../../console/src/i18n/)
- Notifications core:
  [`services_rs/core-control-plane/assets/fdai/core/notifications/messages.{en,ko}.json`](../../../services_rs/core-control-plane/assets/fdai/core/notifications/)
- Site (Astro Starlight): built-in `locales: { root: {lang: en},
  ko: {lang: ko} }` in `astro.config.mjs` - no separate JSON pair.

### Runtime contract

- **Bilingual source is allowed; catalogs are recommended.** A user-visible
  string MAY be authored in Korean (or English) inline anywhere, or as an
  English key in the catalog. Catalogs are **recommended** for reusable strings
  because they give a mandatory English fallback and keep `en` / `ko` in parity;
  inline Korean is permitted for surface-specific presentation text (there is no
  english-only gate).
- **English fallback is MANDATORY** for catalog strings. A missing or empty
  `ko` key MUST render the English source, never blank / key-name / error.
- Locale resolution order:
  `UserPreference.locale` -> `Accept-Language` -> default `en`.
- Helper contract (mirrors `cli/src/i18n/index.ts`):
  `t(key, locale="en", params?)` with `{name}` interpolation and
  dot-path lookup.

### Catalog-parity gate

- CI runs [`scripts/quality/localization/check-catalog-parity.sh`](../../../scripts/quality/localization/check-catalog-parity.sh):
  every key in `<name>.ko.json` MUST exist in `<name>.en.json`. Orphan
  `ko` keys are blocked; `en` is the source of truth. `ko` MAY be a
  subset (fallback covers it).

### Language gates (there is no english-only gate)

Korean is allowed anywhere in natural-language text; **no CI check blocks it**
(`scripts/check-english-only.sh` has been retired). The language-adjacent gates
that remain are about tooling and structure, not about which language you write:

- **`check-punctuation.sh`** - ASCII punctuation only (no em-dash / en-dash /
  smart quotes / ellipsis char / no-break space), everywhere including `-ko.md`
  and `.ko.json`.
- **`check-readable-hangul.py`** - readable NFC UTF-8 Korean in source. Hangul
  escapes require an exact rationale-bearing semantic exception.
- **`check-translations.sh`** - `foo.md` <-> `foo-ko.md` SHA parity for the L1
  doc-pair convention.
- **`check-catalog-parity.sh`** - `ko` keys are a subset of `en` keys.

Two conventions to keep in mind (not gated): identifiers / filenames / branch
names MUST be ASCII, and an L0 machine record (audit entry, event payload, log
key, config key, identifier, serialized verdict) SHOULD stay English for replay
and cross-fork search - localize the labels around it, not the record itself.

## L3: Bragi Narrator

- Bragi renders the final natural-language answer in
  `UserPreference.locale`. Everything beneath the answer (intent,
  tool calls, verdict, audit entry) stays English (L0).
- A localized phrasing MUST NOT change what the typed pipeline
  decides. The narrator is a presentation translator, never a judge.

## Punctuation and Formats

- **ASCII punctuation only** (blocked by
  [`scripts/quality/repository/check-punctuation.sh`](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/scripts/quality/repository/check-punctuation.sh)):
  `-`, `"`, `'`, `...`. No em-dash / en-dash / smart quotes /
  ellipsis character / no-break space. This applies inside `-ko.md`
  and inside `.ko.json` too.
- Auto-fix: `python3 scripts/quality/localization/normalize-punctuation.py <changed-files>` (fence-aware
  for `.md`; add `--whole-file` for source files whose content is
  entirely code).
- Timestamps: ISO 8601 / RFC 3339. Decimal separator `.`; no digit
  grouping in machine values.

## Common Failure Modes

- **Catalog-parity failure**: a `ko` key without an `en` peer. Fix by
  adding the English source key first, then translating (or removing
  the orphan `ko` key). Never invent `ko` keys the `en` catalog
  doesn't have.
- **Translation-pair failure**: `git hash-object foo.md` does not
  match the `translation_source_sha` in `foo-ko.md`. Update the
  Korean file to reflect the English edit, then follow the scoped refresh in the paired-update rule.
- **Readable-Hangul failure**: Korean prose was encoded as opaque Hangul
  escapes. Use literal NFC UTF-8 Korean, or add a narrow rationale-bearing
  allowlist entry only when the code explicitly tests code points, character
  ranges, malformed text, or normalization behavior.
- **Punctuation failure**: an em-dash or smart quote snuck in via
  copy-paste. Run `normalize-punctuation.py <changed-files>`.
- **Translation-quality failure**: the Korean left ordinary vocabulary in
  English, split a product name, collapsed markdown indentation, translated a
  fixed domain term such as `shadow`, or spliced an adjective onto a verb
  ending. See the [translation-quality skill](../translation-quality/SKILL.md).

## Verify

For a completed L1 or L2 change, select applicable checks below. Reuse passing evidence under
[Testing](../../instructions/coding-conventions.instructions.md#testing); a commit is not itself a
reason to repeat checks. Replace placeholders with task-owned paths, not another session's changes:

```bash
bash scripts/quality/repository/check-punctuation.sh <changed-files>
python3 scripts/quality/localization/check-readable-hangul.py <changed-files>
bash scripts/quality/localization/check-translations.sh <changed-doc-paths>
```

For catalog edits only, the parity checker currently has no path selector:

```bash
bash scripts/quality/localization/check-catalog-parity.sh
```

For changed `-ko.md` files, also use the translation-quality skill. Do not broaden a prose-only
edit into runtime tests, builds, or unrelated catalog checks.

## Related

- Language contract:
  [.github/instructions/language.instructions.md](../../instructions/language.instructions.md).
- Repo-scoped implementation notes:
  [`/memories/repo/i18n.md`](../../../.github/copilot-instructions.md) (memory listing).
- Runnable prompt:
  [.github/prompts/verify.prompt.md](../../prompts/verify.prompt.md).
