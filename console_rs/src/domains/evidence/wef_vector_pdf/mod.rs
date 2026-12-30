// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use serde_json::{json, Value};
use std::fmt::Write as _;

mod part1_credititem;
#[allow(unused_imports)]
pub use part1_credititem::{
    en_risk_summary, en_safe_label, sha256_hex, svg_asset_donut, svg_autonomy_horizon_ribbon,
    svg_isometric_architecture, svg_operational_rules_breakdown, svg_pantheon_control_flow,
    svg_risk_landscape, svg_safeguards_framework, svg_trust_and_risk_classes, typst_cell,
    typst_esc, typst_str_lit, xml_esc, ComposedPdfDocument, CreditItem, PdfLang, PdfVariant,
};
#[cfg(test)]
pub use part1_credititem::sample_report_payload;
#[allow(unused_imports)]
use part1_credititem::{fmt_iso_compact, fmt_num, has_hangul};
mod part2_compose_wef_report_typst;
pub use part2_compose_wef_report_typst::compose_wef_report_typst;
pub mod security_report_typst;
pub use security_report_typst::compose_security_report_typst_with_captures;
