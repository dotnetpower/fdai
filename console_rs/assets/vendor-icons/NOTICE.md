# Icons of products from other companies

The console shows these pictures only to say which product a resource is. They do not mean that the
companies support, sponsor or approve FDAI. All names and logos belong to their owners. Checked on
2026-12-30; `icons.lock.json` holds the source and the hash of each file.

## Logos that are shown

| Product | File | Source | What the source says |
|---------|------|--------|----------------------|
| New Relic | `new-relic.svg` | [New Relic media assets](https://newrelic.com/about/media-assets) | The authorized logos may be used, unchanged |
| Azure Managed Grafana, Oracle Database | `/azure-icons/` | [Azure architecture icons](https://learn.microsoft.com/azure/architecture/icons/) | May be used in architecture diagrams, unchanged |

## Products with a plain picture

The files `kind-*.svg` were drawn for FDAI. The console shows them with the name of the product when
the owner does not allow the logo or when a permission was not found.

| Product | Reason |
|---------|--------|
| Grafana | The [trademark policy](https://grafana.com/trademark-policy/) asks for written permission. The icon of the Azure service is shown |
| Palo Alto Networks, Confluent, Check Point | Written permission or approval is needed |
| Cisco, Dynatrace, Splunk | The logo is not covered by the general permission |
| Elastic, MongoDB | Conditions that this use does not clearly meet |
| Datadog | A press kit with rules, but no permission for this use |
| Fortinet | The [icon library](https://www.fortinet.com/resources/icon-library.html) is public, but no written permission was found |
| F5 | The logo guideline could not be read |
| All others in the catalog | Terms not checked yet |

## Add a logo after a permission

1. Put the unchanged official SVG file here, without scripts or links, and add it to `icons.lock.json`.
2. Set `"icon": "/vendor-icons/<file>.svg"` for the product in
   `console_rs/assets/js/shell/04a-icon-catalog.js`.
3. Move the product to the first table, with the source of the permission.
