// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Error taxonomy for the Pure-Rust Table Transformer visual runtime.

use thiserror::Error;

#[derive(Debug, Error)]
pub enum TableVisionError {
    #[error("model directory is missing or is not a directory")]
    ModelDirectory,
    #[error("required model file is missing: {0}")]
    MissingFile(&'static str),
    #[error("model configuration is invalid: {0}")]
    InvalidConfig(String),
    #[error("unsupported Table Transformer profile: {0}")]
    UnsupportedProfile(String),
    #[error("RGB input is invalid: {0}")]
    InvalidInput(String),
    #[error("inference output is invalid: {0}")]
    InvalidOutput(String),
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    #[error(transparent)]
    Candle(#[from] candle_core::Error),
}

pub type Result<T> = std::result::Result<T, TableVisionError>;
