// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The look that all three files share: the FDAI logo, one set of colours, and the cover pictures.
//!
//! The navy and the blue come from the logo. Priorities are steps of that same blue, so that a page stays
//! calm; the wine red is kept for the few places where a date has passed or a record is missing.

/// Text and dark surfaces.
pub const INK: &str = "0F1B33";
/// Text that explains.
pub const MUTED: &str = "5A6780";
/// Thin lines between rows.
pub const LINE: &str = "E1E6EF";
/// The line below a table head.
pub const RULE: &str = "9AA8C0";
/// Quiet surfaces.
pub const SOFT: &str = "F5F8FD";
/// The blue of the logo, for IDs and links.
pub const ACCENT: &str = "2458E6";
/// Past a due date, or a record is missing.
pub const ALARM: &str = "A63446";
/// Detection in the order of events.
pub const DETECTION: &str = "B7791F";
/// Response, and completion that a record shows.
pub const DONE: &str = "1F7A5C";
/// Something that was closed or refused.
pub const CLOSED: &str = "E9EDF4";
/// Ways that were possible but not seen in use.
pub const POSSIBLE: &str = "8795AE";
pub const WHITE: &str = "FFFFFF";

/// The logo with its name, 665 x 167 pixels.
pub const LOCKUP: &[u8] = include_bytes!("../assets/lockup.png");
/// Width of the logo picture for a height of 1.
pub const LOCKUP_RATIO: f64 = 665.0 / 167.0;
/// The right part of the first slide, 2:3.
pub const PANEL_TALL: &[u8] = include_bytes!("../assets/panel-tall.jpg");
/// The lower part of the first page.
pub const PANEL_WIDE: &[u8] = include_bytes!("../assets/panel-wide.jpg");
