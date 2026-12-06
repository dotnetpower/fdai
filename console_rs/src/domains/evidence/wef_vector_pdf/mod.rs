

use serde_json::{json, Value};
use std::fmt::Write as _;

mod part1_credititem;
#[allow(unused_imports)]
pub use part1_credititem::{CreditItem, PdfLang, PdfVariant, ComposedPdfDocument, sha256_hex, xml_esc, typst_esc, typst_cell, typst_str_lit, en_safe_label, sample_report_payload, svg_autonomy_horizon_ribbon, svg_risk_landscape, svg_asset_donut, svg_pantheon_control_flow, svg_isometric_architecture, svg_safeguards_framework, svg_operational_rules_breakdown, svg_trust_and_risk_classes};
#[allow(unused_imports)]
use part1_credititem::{fmt_num, fmt_iso_compact, has_hangul};
mod part2_compose_wef_report_typst;
pub use part2_compose_wef_report_typst::{compose_wef_report_typst};
