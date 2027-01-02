// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

#![forbid(unsafe_code)]
#![deny(clippy::all)]
#![recursion_limit = "512"]

//! The operations report as Excel, PDF and PowerPoint, made from one set of facts.
//!
//! The flow is always the same: a [`model::ReportBundle`] is checked by [`validate::validate`], names are
//! replaced by [`mask::mask`] when the report is shared, [`figures::Derived`] computes every number once,
//! and the three writers only place those numbers. [`consistency`] then reads the finished files back and
//! refuses them when a number or an ID differs. Nothing is written to disk and no service is called.

pub mod answer;
pub mod answer_pdf;
pub mod brand;
pub mod consistency;
pub mod docx;
pub mod figures;
pub mod investigation;
pub mod layout;
pub mod live;
pub mod mask;
pub mod model;
pub mod pdf;
pub mod pptx;
pub mod sample;
pub mod validate;
pub mod xlsx;

use std::fmt;

#[derive(Debug)]
pub enum StudioError {
    /// The facts contradict each other, so no report may be made from them.
    Facts(Vec<String>),
    Render(String),
    /// A finished file does not show the numbers it was made from.
    Mismatch(Vec<String>),
}

impl fmt::Display for StudioError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Facts(v) => write!(f, "the report facts are not consistent: {}", v.join("; ")),
            Self::Render(v) => write!(f, "the report could not be made: {v}"),
            Self::Mismatch(v) => write!(f, "the finished files differ: {}", v.join("; ")),
        }
    }
}

impl std::error::Error for StudioError {}

impl From<rust_xlsxwriter::XlsxError> for StudioError {
    fn from(e: rust_xlsxwriter::XlsxError) -> Self {
        Self::Render(e.to_string())
    }
}

impl From<zip::result::ZipError> for StudioError {
    fn from(e: zip::result::ZipError) -> Self {
        Self::Render(e.to_string())
    }
}

impl From<std::io::Error> for StudioError {
    fn from(e: std::io::Error) -> Self {
        Self::Render(e.to_string())
    }
}

impl From<serde_json::Error> for StudioError {
    fn from(e: serde_json::Error) -> Self {
        Self::Render(e.to_string())
    }
}
