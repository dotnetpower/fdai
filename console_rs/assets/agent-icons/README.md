# Agent Pantheon icon set

Calm slate duotone icons for the 15 named FDAI agents (see
[agent-pantheon.md](../../../docs/roadmap/agents/agent-pantheon.md)) plus one collective mark.
Each glyph reduces the agent's Norse symbol to a geometric line emblem: one shared slate
skeleton and one small muted point. The console serves this directory at `/agent-icons/` and
shows the files through `<img>` and SVG `<image>` elements.

## Files

- `<name>.svg` - one icon per agent (`odin.svg`, `thor.svg`, ...), lower-cased agent name.
- `pantheon.svg` - one collective mark for diagrams and surfaces that represent all 15 agents.
- `manifest.json` - machine-readable index: version, design contract, slate stops, point
  mapping, name, role, org-chart group, accent, focal element, glyph note, file name, and the
  separate collective mark. Render the set programmatically from this.
- Preview: [`mocks/ui/agent-icons-v2.html`](../../../mocks/ui/agent-icons-v2.html) is a
  self-contained showcase with light and dark console surfaces, the 16 to 64 px optical scale,
  console context previews, group filters, and per-icon detail with SVG copy. It embeds the
  same SVG markup as these files. The earlier line-icon draft stays at
  [`mocks/ui/agent-icons.html`](../../../mocks/ui/agent-icons.html).

## Design contract (v2.1.0)

Version 2.1.0 replaces the v2.0.0 jewel set. It removes per-icon palettes, gradient gems,
highlights, and facet fills, and keeps one slate base with one restrained point per icon.

- **Grid**: `viewBox="0 0 24 24"` with a 2.5 px optical safe area. No painted pixel, including
  stroke width and round caps, leaves the 2.5 to 21.5 range.
- **Stroke**: every stroke is `stroke-width="1.5"` with round caps and joins, set once on the
  root element. There are no secondary or detail stroke weights.
- **Slate skeleton**: the skeleton of every icon uses the same brushed slate gradient,
  `#4b5b6b` to `#6e7f91`, as a diagonal `<linearGradient>` from (4,3) to (20,21) with
  `gradientUnits="userSpaceOnUse"`, so straight lines keep their gradient.
- **One point**: exactly one small focal element per icon carries a muted point color. The
  point takes 15 to 20 percent of the painted ink (stroke length times 1.5, plus solid fill
  area); the slate skeleton takes the remaining 80 to 85 percent.
- **Fills**: icons are pure line work with `fill="none"`. Solid fills are limited to small
  nodes and dots. A translucent shade face is allowed at most once per icon with
  `fill-opacity` of 0.08 or less; only `pantheon.svg` uses one, inside its core. No
  `fill-opacity` above 0.10 is allowed.
- **Gradient ids**: each id starts with `ag-<file-stem>-` (`ag-odin-slate`,
  `ag-pantheon-core`, ...). Ids are unique across the whole set, so several icons can be
  inlined in one document.
- **Surfaces**: colors are baked in. Do not apply a CSS `filter`, a mask, or `currentColor`
  tinting; the light card `#ffffff` and the dark card `#181f27` show the same file unchanged.
- **Self-contained**: no `<script>`, no external fonts, images, or URLs. `role="img"` and an
  `aria-label` are set on the root element.
- **Not allowed**: bright yellow, orange, neon green, vivid blue, rainbow gradients, thick
  cartoon outlines, character faces, highlights, and wide color faces.

## Point colors

| Point | Color | Agents |
|-------|-------|--------|
| Muted teal | `#1f7a72` | Huginn, Heimdall, Vidar, Bragi, Njord, Freyr |
| Muted slate-amethyst | `#6d5a94` | Forseti, Var, Saga, Mimir, Norns, Muninn, Agent Pantheon |
| Muted warm slate-bronze | `#967346` | Odin, Thor |
| Muted rose-slate | `#9e525d` | Loki only |

The collective mark is the one exception to the single flat point: its hexagonal core runs
from amethyst `#6d5a94` to teal `#1f7a72`.

## Icons

| Icon | Role | Slate skeleton | Point element |
|------|------|----------------|---------------|
| `odin.svg` | Master Planner | Almond lens, outer aperture ring, three short bearing ticks | Bronze inner aperture ring |
| `thor.svg` | Responder | Rectilinear T-shaped anvil and Mjolnir silhouette | Bronze central axis line |
| `forseti.svg` | Judge | Beam, vertical axis, base, two level pans | Amethyst pivot ring |
| `huginn.svg` | Event Collector | Three-stroke outbound wing trajectory | Teal open receiving arc |
| `heimdall.svg` | Observer | Crescent V helm crest, outer watch arc | Teal inner watch arc |
| `var.svg` | Approver | Single circular oath ring | Amethyst approval check |
| `vidar.svg` | Recovery | Plain shield outline | Teal turning return arrow |
| `bragi.svg` | Narrator | Lyre frame, crossbar, two side strings | Teal center string |
| `saga.svg` | Auditor | Ledger scroll outline, two record lines | Amethyst seal dot |
| `mimir.svg` | Rule Steward | Open two-page rule book, small check | Amethyst center binding line |
| `norns.svg` | Learner | Three vertex nodes, three converging trajectories | Amethyst center node |
| `muninn.svg` | Memory | Three-stroke returning wing trajectory | Amethyst filled memory dot |
| `njord.svg` | Cost | Gauge coin ring, compass ticks, center pivot | Teal horizontal wave line |
| `freyr.svg` | Capacity | Three rising vertical bars on a baseline | Teal four-point star mark |
| `loki.svg` | Chaos | Single geometric flame outline | Rose diamond ember |
| `pantheon.svg` | 15-agent collective | Six outer vertices and six spokes | Amethyst-to-teal hexagonal core |

The ravens are a deliberate pair. Huginn and Muninn share one wing geometry, mirrored.
Huginn flies outward toward an open, unfilled arc (a signal still being received). Muninn
flies home toward a solid, filled dot (a memory that is stored).

## Contrast

These are WCAG contrast ratios computed from the color values, not measured from a rendering.

| Color | On `#ffffff` | On `#181f27` |
|-------|--------------|--------------|
| Slate start `#4b5b6b` | 6.98 | 2.38 |
| Slate end `#6e7f91` | 4.11 | 4.04 |
| Teal `#1f7a72` | 5.14 | 3.23 |
| Amethyst `#6d5a94` | 5.93 | 2.80 |
| Bronze `#967346` | 4.34 | 3.83 |
| Rose `#9e525d` | 5.50 | 3.02 |

The dark end of the slate gradient and the amethyst point sit below 3:1 on the dark card.
Pair an icon with its text label on dark surfaces; do not rely on the icon alone there.

## Usage

As an image. The file carries its own colors, so no tint or filter is needed in either theme:

```html
<img src="/agent-icons/thor.svg" alt="Thor" width="24" height="24" />
```

Inside an SVG diagram:

```html
<image href="/agent-icons/odin.svg" x="0" y="0" width="28" height="28" />
```

Inline, paste the SVG markup as is. Gradient ids are unique per file. When the same icon is
inlined more than once in one document, suffix the ids of each copy.

Data-driven from the manifest:

```ts
import manifest from "/agent-icons/manifest.json";
for (const a of manifest.agents) {
  // `/agent-icons/${a.file}`; use a.accent for nearby chips or legends, not for the icon
}
```

## Groups and accents

The accent of an agent is its point color. Use it for surrounding UI only.

| Group | Accent | Agents |
|-------|--------|--------|
| command | `#967346` | Odin |
| operations | `#1f7a72` | Thor `#967346`, Var `#6d5a94`, Vidar, Bragi |
| judgment | `#6d5a94` | Forseti |
| sensing | `#1f7a72` | Huginn, Heimdall |
| governance | `#6d5a94` | Saga, Mimir, Norns, Muninn |
| domain | `#1f7a72` | Njord, Freyr, Loki `#9e525d` |

## Notes

- The 15-agent pantheon is fixed upstream. If an agent is ever renamed in the ontology,
  rename its icon file and `manifest.json` entry in the same change so the set stays in sync.
- The collective mark is not a sixteenth agent. Its six outer vertices represent the role
  groups, and its core represents their coordinated runtime.
- Each file is independent. Refine a single glyph without touching the others, keep its
  `ag-<file-stem>-` id prefix, keep the point inside the 15 to 20 percent ink share, and
  update `manifest.json` and the showcase in the same change.
- Rendering quality at 16 to 64 px on both surfaces is confirmed in a browser, not from the
  source alone. Version 2.1.0 was checked statically only; recheck the showcase in a browser
  after any geometry or palette change.
