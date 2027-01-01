---
name: console-ui-ux
description: "Design, implement, review, or refine Console Web screens (console_rs, port 5290), the older Console SPA, and static UI mocks. Use for console UI, 콘솔웹 화면 개편, UI/UX 개선, detail drawers (상세 창), visual hierarchy, typography, navigation, cards, tables, responsive layout, dark theme, accessibility, screenshots, browser checks, overflow, or design mock parity."
argument-hint: "Describe the Console route, component, mock, or visual problem"
---

# FDAI Console UI/UX

Build quiet, precise operational interfaces for FDAI Console and its static design mocks. Premium
quality comes from reduction, alignment, and trustworthy state presentation rather than decoration.

## When to Use

Load this skill when work touches:

- Console Web screens: `console_rs/templates/**`, `console_rs/assets/**`. This is what the user means by
  "콘솔웹" or "the console" unless they name the SPA.
- Console routes, shells, navigation, cards, panels, tables, filters, drawers, or Command Deck UI.
- Static pages under `mocks/ui/` or the repository-root design mock index.
- Typography, spacing, hierarchy, responsive behavior, accessibility, or visual consistency.
- Browser screenshots, frontend critique, visual regression, overflow, clipping, or interaction polish.

Do not use this skill for backend-only behavior with no operator-facing presentation.

## Sources of Truth

Read the applicable repository instructions before editing. In particular:

- `.github/instructions/app-shape.instructions.md` owns Console topology and visual boundaries.
- **Console Web:** `console_rs/assets/css/fdai-console-parts.css` and
  `console_rs/assets/js/shell/04b-parts.js` own the shared look and the detail drawer. Every part is
  shown at `/labs/components-overview`.
- **Console SPA and mocks only:** `ui/calm-slate-tokens.css`, `ui/calm-slate-primitives.css`,
  `console/src/styles.css` and `mocks/ui/assets/calm-slate.css`. They do not style Console Web.
- [UI/UX quality rubric](../../../docs/reference/ui-ux-quality-rubric.md) owns the 50 evaluation
  criteria, scope selection, scoring, mandatory gates, and review-record template.

Existing product behavior and the active design system win over examples in this skill.

## Console Web Screens

This section comes first for `console_rs`. Where a later section names the SPA, `localhost:5273`,
`ui/calm-slate-*` or `npm --prefix console`, it does not apply to Console Web.

### What the Screen Is For

Decide this before anything else, from what the person comes to do and not from how the screen looks
today. Write the kind and the three to six main tasks into your opinion, for example "add an approval
before step 2". The kind chooses the layout:

| Kind | The person comes to | The page gives its best place to | Detail drawer |
|------|---------------------|----------------------------------|---------------|
| **See** (dashboard, list, history) | find what matters | what was detected, then the list | details of the clicked item |
| **Decide** (approvals, reviews) | choose, with enough facts | the request, its effect and the buttons | evidence and history |
| **Make** (editor, builder, settings form) | create and change something | the thing itself, editable in place | side information only, never the main editing |

A finished screen is a model only for screens of the same kind. The layout of a list with a drawer does
not fit an editor, even when both belong to the same menu.

**A "Make" screen also follows these rules:**

- **Editing is visible at once.** Without a click or a hint, the first view shows what can be changed
  and how: fields look like fields, and add, move and delete are at the item they act on.
- **Change it where you read it.** The parts of the thing open and change in their own place, so the
  neighbours stay in sight. No drawer, no separate page and no dialog for the ordinary change.
- **Insert at the right spot.** Adding is offered between two items as well as at the end. Order changes
  with one action, by pointer and by keyboard.
- **Start from an example without a dead end.** When the stored item is protected, the same view still
  shows its fields, and the first change (or one clear button next to them) makes an own copy and keeps
  the place. Never open an editor in a view that only reads.
- **Choices instead of codes.** Offer the real options with plain names, sensible defaults and only the
  fields that this item needs. The rest sits behind "세부 설정" in the same place.
- **Say what is wrong at the field**, while the person works, and offer the fix there.
- **Nothing gets lost.** Undo, an unsaved mark, a warning before leaving, and a save that keeps every
  field the screen does not show.

### What Every Screen Follows

The first eight come from the user's own requests.

1. **Detected first.** Open with what was really found. The size of a catalog must never read as a
   number of problems.
2. **No inflated severity.** A finding is not an incident. Red is for what is broken now.
3. **Short and plain.** Headings are short nouns ("요약", not "왜 문제인가요?"). No question headings and
   no sentences that explain the screen. No internal codes, agent names or policy numbers in prose.
   Take names from `config/plain-terms.json`; its check refuses words such as "드리프트" and "drift".
4. **Nothing twice.** Merge duplicate status displays and drop buttons that nobody uses.
5. **Pretty and easy, real data first.** Never show an example, a guess or a zero as if it was measured.
   Say "기록 없음" and why.
6. **Same look.** Build with the shared parts, not with classes of your own.
7. **Holds a lot.** Design for 50 or more subscriptions and the full catalog, with a way to see all of it.
8. **One click, always recorded.** Actions need no message, and the record says who changed what.
9. **Show progress.** Loading, empty and failed look different, and a long wait says what is happening.
10. **Keep what is alive.** Charts, tickers and resource icons stay when a screen gets smaller.

### Shared Parts

- Put `data-parts` on the `.panel-view` section. Build with `window.FdaiParts`: `card`, `figures`,
  `list`, `row`, `badge`, `severity`, `chips`, `resource`, `state`, `loading`, `failure`, `fetchJson`.
- A diagram to move and zoom is built on `FdaiParts.canvas` (`04c-canvas.js`). It owns the motion, pointing,
  and the drawer beside it, so all diagrams feel the same. The comment at its top shows the use.
- The shell script is deferred. Use `FdaiParts` from `DOMContentLoaded` on. `tUi` is not visible inside
  templates, so write texts as `FdaiParts.tx("한국어", "English")`.
- All scripts of one page share one scope. A function name that another script of the page uses
  breaks the whole page, so give yours a prefix.
- Read a finished screen of the same area before you start.
- Change the shared files only when every screen needs it, and then check several screens.

### One Look

Screens differ in what they show and not in how they show it. `fdai-console-standard.css` draws the look, and
two checks fail when a screen leaves it.

| Part | On every screen |
|------|-----------------|
| Page header | title left; then status badge, subscription, "새로고침", "이 화면 질문하기" (settings adds "닫기") |
| Page tabs | `.fp-tabs`: the parts of one screen, underlined. Chips filter a list; a segment (`.seg-group`) switches the drawing |
| Controls | buttons, fields and selects 32 px high, 13 px text; 28 px in a table row; 44 px on a phone |
| Corners | card 8, control 6, badge 4, floating window 12: `--cs-radius`, `--cs-radius-sm`, `--cs-radius-badge` |
| Text | only the six sizes `--fp-text-*`; never a literal size |
| Badge | a soft tint, without border and dot |
| Severity | 긴급, 높음, 보통, 낮음, also in chat, mail and Excel |
| Time | `window.fdaiTime`: `short` in lists, `exact` in drawers and tooltips, `ago` for ages. Lists have no seconds |
| Waiting | `<span data-wait>` for a value, `<span data-wait="rows">` for a list, `FdaiParts.loading` in scripts. No words |
| Failure | `window.fdaiPageProblem(panel, window.fdaiTrouble(res))` above the screen, or `FdaiParts.failure` in its place. No status codes and no part names of the server |
| Connection | `window.fdaiPageState(badge, state)`: 실시간, 연결 확인 중, 일부만 연결됨, 갱신 지연, 다시 연결 중, 연결 안 됨 |
| After an action | `window.fdaiToast("저장했습니다.")`, a full sentence. No own box |
| Tabs by keyboard | `role=tablist` with `role=tab`; `04h-tab-keys.js` does the keys, the focus and the single Tab stop |
| Drawer head | the same markup in each page: title, state below it, pin, link, close. `one_look.test.cjs` compares it |
| Buttons | "내보내기" makes a file of a list, "내려받기" gets an existing file, "열 고르기", "더 보기", "체크리스트에 추가" |

- The header refresh reads the visible screen again through `window.fdaiPageRefresh`. A screen has no second one.
- A text or button that must keep a size of its own (a drawing, a map) stands inside `[data-own-size]`. A raw
  value of a log or a file stands inside `[data-raw]`.
- `node --test console_rs/tests/look_scale.test.cjs console_rs/tests/screen_words.test.cjs
  console_rs/tests/one_look.test.cjs` reads the files.
  `node console_rs/tests/look_scale.cjs --fix` and `node console_rs/tests/screen_words.cjs --fix` correct sizes and
  names by themselves, also after a merge.
- `node console_rs/tests/screen_standard_browser.check.cjs` opens every screen, with answers and without, and
  measures the rest. `check_screen.cjs` runs it for one screen.

### Detail Drawer

A drawer explains one item of a list. It is not the place for the main work of a "Make" screen.

Open it with `FdaiParts.drawer.open(options, trigger)`; `drawer.bindRow` makes a row clickable by mouse
and keyboard, and `drawer.onLink` reopens the item from a shared address. The parts draw this order:

1. **Title:** what it is, in plain words.
2. **요약 (`summary`):** one or two sentences, including whether it still is a problem.
3. **대상 (`targets`):** give each resource its Azure resource ID as `ref`, also in lists. The drawer then
   shows the **subscription name** and the resource group by itself. Never print the ID in the text.
4. **지금 할 일 (`next`):** one sentence and a direct button, or `null` when nothing has to be done.
   It stands out as a tinted block. Name the button after what it does ("승인 요청 열기"), and link to the exact
   item, not to the top of another screen. With several targets it comes before them.
5. **내용 (`facts`):** the six most useful first, equal to the clicked row. A missing one says why.
6. **처리 과정 (`flow`):** only steps with a record. A step that did not happen is not "완료".
7. **추적 정보 (`refs`):** folded, for rule IDs and raw values.

The comment above `const drawer` in `04b-parts.js` lists every option, including `load` for details that
come later and `foot` for the buttons of a decision.

### Order of Work

1. Look at the screen with real data (read only) and list what is wrong. Wrong values come first.
2. Name the kind of screen and its main tasks (see above), and say your opinion.
3. Build a **clickable mockup with real data** in which every main task can really be done. Changes stay
   in the browser and saving is only acted out, and the mockup says so. Real data stays on this computer:
   never commit or publish that mockup.
4. **Do every main task yourself in the mockup** with a browser, starting from the address the user will
   open. Click like a first-time visitor: no script calls, no hidden state. Look at the first picture and
   ask what a stranger would try first. For each task write down whether it worked, how many clicks it
   took, and where you had to search. A task that fails, needs a hint, or takes more than about three clicks
   goes back to step 3. Report this list with the mockup, then wait for the user's word.
5. List what the screen can do today (`console_rs/tests/lite_features.json` or
   `round_two_features.json`). Ask before you remove a function, and write where each moved one went.
6. Build it in Korean and English. Do the main tasks again on the built screen,
   then run the check below and look at its pictures.
7. Commit locally. Putting it on 5290 (`local-services-update` skill) and a pull request each need
   the user's word.

### One Check Before You Report

```bash
node console_rs/tests/check_screen.cjs <screen> --data http://127.0.0.1:5290
```

It takes one or two minutes and covers lost functions, detail drawers in both languages and at phone
width, drawers with real data, and both themes with a picture of each view. Without 5290, leave out
`--data` and report real data as unchecked. Exit code 2 means a check could not run, which is not a pass.
Do not run it beside a Rust build. Then check by hand what it names as unchecked: saving actions, roles
and the chat, on a port of your own, never on 5290.

`console_rs/tests/screens_without_parts.json` lists the screens that still wait for this treatment.
Remove a screen from it when it is done; the test fails otherwise.

## Product Direction

FDAI Console is a work-focused operational surface, not a marketing site. Optimize for repeated
scanning, comparison, evidence review, and bounded action. The interface should feel calm even when
the underlying system is busy.

Use these principles:

1. **Reduce simultaneous signals.** One element should own the primary message in each region.
2. **Keep authority visible.** Separate measured, unavailable, pending, failed, and synthetic state.
3. **Prefer hierarchy over containers.** Spacing, alignment, type, and rules should organize most
   pages. Cards are for repeated items or genuinely bounded tools.
4. **Use color locally.** Color belongs on the status datum, not the container edge or every menu row.
5. **Make the actual viewport the design surface.** Validate the Console route or mock shell users
   really open, including nested iframe width where applicable.

## Workflow

### 0. Complete Desktop First

Before editing, read the rubric and select its core checks, applicable gates, and change-specific
criteria. Record the route, data mode, navigation state, default and expanded states, viewport,
language, and evidence inputs. Don't turn untested states into `N/A` or broaden a focused change
into 50 new test commands. Reuse valid evidence under the testing contract.

Select the touched routes, states, interactions, and viewport behavior first. Isolated nonvisual
changes need owning component/contract tests, not an automatic browser matrix. Visual or
interaction changes require evidence on the actual surface; shared layout/tokens widen scope to
their consumers. Use [Testing](../../instructions/coding-conventions.instructions.md#testing) for
logical batches and input-based evidence reuse.

For the selected visual scope, desktop and responsive checks are sequential:

1. Establish or reuse the desktop baseline at `1440x900`, or the collaborator's actual viewport.
2. Finish desktop functionality, hierarchy, geometry, pointer hit targets, overflow, and clipping
  before opening a constrained desktop or mobile viewport. A known desktop defect blocks
  responsive validation.
3. Run the narrowest focused check and record desktop measurements. The desktop gate passes
  only when touched data states and interactions on the actual route are correct.
4. If layout, wrapping, breakpoints, or shared visual primitives changed, validate the affected
  constrained desktop behavior at about `993x641`, then applicable mobile behavior at `390x844`.
  Recheck desktop geometry only when responsive changes invalidate that baseline.

Do not inspect or tune mobile in parallel with an unresolved desktop layout. The only exception is
an explicitly mobile-only request when the desktop baseline is already known to pass.

### 1. Locate the Actual Surface

- Identify the real route, shell, and owning stylesheet before changing pixels.
- For Console Web, read `http://127.0.0.1:5290` and test your own build on another port.
- For the Console SPA, reuse the standard `http://localhost:5273` full-stack page.
- For static mocks, distinguish the repository-root `http://127.0.0.1:5373/` master index from
  `mocks/ui/index.html` and direct mock pages. They are separate navigation surfaces.
- For visual work, record before measurements of viewport, container width, overflow, and active
  state; capture a screenshot when useful or required by the request.

### 2. State a Falsifiable Visual Hypothesis

Name one local cause and one cheap check. Examples:

- "Always-expanded groups create navigation noise; collapsing inactive groups should reduce the
  sidebar scroll height while preserving the active route."
- "The specimen remains two-column inside a narrow iframe; an earlier container-driven breakpoint
  should remove crowding without changing semantic type metrics."

Make the smallest edit that lets the check discriminate, then validate before widening scope.

### 3. Establish Hierarchy

Order visual emphasis as follows unless the route has a stronger domain need:

1. Page identity and current operational state.
2. Primary measured value, decision, or work item.
3. Supporting evidence and comparison.
4. Metadata, provenance, and technical annotation.

Do not give headings, badges, borders, code chips, and helper copy equal contrast. When everything
speaks loudly, the page reads as unfinished.

### 4. Implement with Shared Roles

- Reuse semantic typography roles before adding a literal `font-size`.
- Reuse existing components and tokens before creating a local variant.
- Keep data contracts and machine values unchanged while improving presentation.
- Preserve narrowest drill-down destinations for data-bearing cards.
- Keep loading skeletons, unavailable states, errors, and empty states visually distinct.

### 5. Validate in the Browser

For the visual scope selected in step 0, run missing focused tests, then inspect the actual surface
in this order. Reuse passing evidence for unchanged inputs; do not expand an isolated change into
every route, state, or viewport:

1. Desktop: `1440x900` or the collaborator's actual desktop viewport. Complete this gate before
  continuing.
2. Constrained desktop: about `993x641` when the change affects constrained layout.
3. Mobile: `390x844` when narrow-screen behavior is affected.

Check computed styles and geometry, not only screenshots. A screenshot can hide overflow or an
inactive control outside the crop.

Classify an explicit UI scenario as exactly one of:

- `passed`: every declared assertion was exercised and supported by evidence.
- `failed`: at least one exercised assertion did not hold.
- `needs-human`: the remaining step requires a human action that automation must not perform.
- `needs-infrastructure`: the harness cannot exercise the assertion with the available local setup.

Skipped or unexercised steps never count as `passed`. Record the local evidence location and whether
it was checked for sensitive or customer-identifying content. Screenshots, traces, and videos remain
optional unless the request or owning test contract requires them.

## Navigation

- Keep a single dominant active cue: quiet surface tint plus a complete border or outline.
- Avoid decorative status dots on every item. Show a color marker only when it carries meaning.
- Collapse inactive groups when a rail contains more content than one viewport. Keep native button
  semantics and `aria-expanded` on group controls.
- Prefer a rail near `240-248px` for a dense desktop tool unless the established Console shell owns
  another tested width.
- Expose one dominant content scroll. Secondary rails may scroll, but their scrollbar should not
  compete visually when idle.
- Keep file paths, diagnostics, and implementation labels out of the primary header. Move them to
  technical details, a tooltip, or a copy action.
- Use the real FDAI brand asset. Do not invent placeholder initials when a committed logo exists.

## Typography

Console Web uses the six sizes `--fp-text-*` of the shared parts. The SPA and mocks use the shared semantic
roles in `ui/calm-slate-tokens.css`:

| Role | Intended use |
|------|--------------|
| Page title | Route or bounded workspace identity |
| Page subtitle | One-sentence route purpose |
| Lead | Deliberately prominent explanatory copy |
| Section title | Major content section |
| Panel title | Bounded panel or repeated item title |
| Body | Default readable prose and evidence explanation |
| Compact | Dense operational facts and row summaries |
| Label | Controls, keys, and short uppercase metadata |
| Caption | Chart axes and secondary technical annotation only |

Rules:

- Do not introduce arbitrary half-step sizes when a semantic role fits.
- Keep body text at a readable measure, usually `68-76ch`.
- Use caption text sparingly. Primary operational information should not be 11px.
- Test English, Korean, timestamps, and long machine identifiers together.
- Letter spacing stays `0` except an established compact label pattern that requires otherwise.

### Plain Operator Terminology and Punctuation

Apply one consistent plain-Korean terminology standard across every Console domain, report, PDF
export, chat surface, shared shell, and backend humanizer (never only on one screen). Preserve
machine keys, API contracts, and safety boundaries while keeping operator-facing prose clear:

| Avoid in operator-facing UI | Prefer in operator-facing UI | Notes |
|-----------------------------|------------------------------|-------|
| `HIL`, `(HIL)`, `사람 승인` | `담당자 승인`, `승인 대기함` | Keep raw `hil.*` keys in machine payloads only. |
| `감사 원장`, `추가 전용 감사 원장` | `운영 이력`, `변경 불가 운영 이력` | Use `기록 위변조 점검` for integrity checks. |
| `조회 전용 투영`, `실측 투영` | `조회 전용`, `실제 운영 데이터` | Keep `execution_authority: false` read-only meaning explicit. |
| Generic `근거` (`근거 성격`, `근거 기준 시각`, `근거 원천`, `근거 및 영향`) | `데이터 출처 구분`, `확인 시각`, `관련 화면`, `사유 및 영향`, `확인 결과` | Reserve `근거` only when explaining a specific causal judgment. |
| `관측 사각지대` | `아직 수집되지 않은 항목` | Keep the honest no-zero-substitution rule explicit. |
| `상태 전이`, `결정론적` | `상태 변경 이력`, `규칙 기반` | Keep technical names inside collapsible technical details only. |
| `권고`, `승격`, `바인딩`, `정족수` | `권장 사항`, `실제 적용으로 전환`, `연결`, `필요한 승인 수` | A security advisory is a `보안 공지`; a privilege elevation is a `권한 상승`. |
| Keep as they are | `증적`, `원장`, `멱등 키`, `드라이런`, `토폴로지`, `프로비저닝`, `아티팩트`, `봉인` | Established terms of operators. Do not replace them. |
| Em-dash (`U+2014`) in titles, prose, or blank cells | `:`, `·`, parentheses, or `없음` / `-` for empty cells | Matches `language.instructions.md` ASCII punctuation policy. |

- Route shared UI text through the common Console humanizer (`window.fdaiV1Humanize.plainKo` in
  `console_rs/assets/js/fdai-console-live.js` and `crate::shell::plain_korean_ui_text` in
  `console_rs/src/shell.rs`) so new panels inherit the same vocabulary automatically.

## Layout and Spacing

- Use an 8px spacing rhythm. Common section gaps are `44-56px`; common content gaps are `8-24px`.
- Align titles, descriptions, controls, and data to a small set of shared vertical lines.
- Give dense rows stable grid tracks so dynamic content cannot resize the layout unexpectedly.
- Increase spacing before adding a border, card, badge, or background.
- Do not nest cards. Do not turn full page sections into floating cards.
- Keep card radius at 8px or less unless an existing component contract says otherwise.
- Avoid colored top or left rails, decorative gradients, orbs, bokeh, and ornamental status bars.

## Color and Surfaces

- Start with neutral text, surface, and hairline tokens.
- Use one accent family for selection and links. Semantic colors are reserved for actual state.
- Reduce the number of colored elements before reducing saturation further.
- Use shadows only when elevation communicates interaction or stacking. Flat report sections should
  usually use spacing and hairlines.
- Never use color as the only status or selection cue.

## Responsive Behavior

- Choose breakpoints from container pressure, not device labels. An iframe may be narrow on a wide
  desktop.
- Switch a two-column specimen or form to one column before text becomes cramped.
- Long Korean copy and opaque identifiers must wrap without expanding the page.
- Controls must not overlap, clip labels, or shift layout when values change.
- Mobile interactive targets should be at least 44px where touch interaction is expected.

## Accessibility and Interaction

- Prefer native links, buttons, tables, headings, details, inputs, and lists.
- Every icon-only command needs an accessible name and a tooltip when its meaning is not obvious.
- Keep visible `:focus-visible` treatment on every interactive element.
- Disclosure controls expose `aria-expanded`; current navigation exposes `aria-current` or an
  equivalent active contract.
- Respect `prefers-reduced-motion`. Motion may confirm a change but must not encode status alone.
- Prevent nested interactive elements and whole-card links containing independent controls.

## Validation Checklist

Before reporting completion, record which checks apply to the touched behavior and why. A full
visual deliverable covers its declared routes, state matrix, and supported viewports; isolated
nonvisual changes do not inherit that matrix. Reuse valid evidence rather than repeating checks:

- [ ] Visual/interaction checks used the actual Console or master mock URL, not a substitute shell.
- [ ] Applicable desktop checks passed before constrained or mobile validation began.
- [ ] Responsive edits preserved the accepted desktop baseline where their inputs overlap.
- [ ] Focused component or contract tests pass.
- [ ] Every main task of the screen was done by hand in a browser, with its number of clicks.
- [ ] Console Web screens pass `node console_rs/tests/check_screen.cjs <screen>` and its pictures were seen.
- [ ] Console SPA TypeScript changes pass `npm --prefix console run typecheck`.
- [ ] Console SPA build/asset pipeline changes pass `npm --prefix console run build`.
- [ ] Affected viewports have measured evidence; required or captured screenshots were reviewed.
- [ ] Touched layout satisfies `scrollWidth <= clientWidth` for the document and primary content.
- [ ] Touched navigation, disclosure, loading, unavailable, error, and empty states remain clear.
- [ ] Changed text/layout fits representative English, Korean, timestamp, and identifier samples.
- [ ] Touched motion and interaction preserve reduced-motion and keyboard focus behavior.
- [ ] Shared tokens or docs were updated when the visual contract changed.
- [ ] Explicit scenarios report `passed`, `failed`, `needs-human`, or `needs-infrastructure`.

Complete the rubric record before reporting UI work done: selected and inapplicable IDs,
per-item evidence and ratings, coverage, gate results, and remaining refinements. Report a score
only under the rubric's complete-evidence rule. Missing human or infrastructure evidence remains
explicit; a high average cannot compensate for a failed gate or an unreviewed expanded state.

Report measured outcomes. Do not claim runtime or visual validation from source inspection alone.
