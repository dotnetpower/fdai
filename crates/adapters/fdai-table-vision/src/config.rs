// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Strict profile allowlist and local model directory discovery (zero network downloads).

use crate::errors::{Result, TableVisionError};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

pub const CONFIG_FILE: &str = "config.json";
pub const PREPROCESSOR_FILE: &str = "preprocessor_config.json";
pub const WEIGHTS_FILE: &str = "model.safetensors";

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VisionProfile {
    Detection,
    Structure,
}

impl VisionProfile {
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Detection => "detection",
            Self::Structure => "structure-recognition-v1.1-all",
        }
    }

    #[must_use]
    pub fn num_queries(self) -> usize {
        match self {
            Self::Detection => 15,
            Self::Structure => 125,
        }
    }

    #[must_use]
    pub fn labels(self) -> &'static [&'static str] {
        match self {
            Self::Detection => &["table", "table rotated"],
            Self::Structure => &[
                "table",
                "table column",
                "table row",
                "table column header",
                "table projected row header",
                "table spanning cell",
            ],
        }
    }

    #[must_use]
    pub fn resize_policy(self) -> ResizePolicy {
        ResizePolicy {
            shortest_edge: 800,
            longest_edge: 1333,
        }
    }

    fn env_var(self) -> &'static str {
        match self {
            Self::Detection => "FDAI_TABLE_VISION_DETECTION_DIR",
            Self::Structure => "FDAI_TABLE_VISION_STRUCTURE_DIR",
        }
    }

    fn hf_cache_dir_name(self) -> &'static str {
        match self {
            Self::Detection => "models--microsoft--table-transformer-detection",
            Self::Structure => "models--microsoft--table-transformer-structure-recognition-v1.1-all",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ResizePolicy {
    pub shortest_edge: usize,
    pub longest_edge: usize,
}

#[derive(Debug)]
pub struct ModelFiles {
    pub root: PathBuf,
    pub profile: VisionProfile,
    pub weights: PathBuf,
}

#[derive(Deserialize)]
struct ArchitectureConfig {
    model_type: String,
    d_model: usize,
    encoder_layers: usize,
    decoder_layers: usize,
    num_queries: usize,
    id2label: BTreeMap<String, String>,
}

impl ModelFiles {
    pub fn load(root: impl AsRef<Path>, profile: VisionProfile) -> Result<Self> {
        let root = root.as_ref();
        if !root.is_dir() {
            return Err(TableVisionError::ModelDirectory);
        }
        let cfg = root.join(CONFIG_FILE);
        let prep = root.join(PREPROCESSOR_FILE);
        let weights = root.join(WEIGHTS_FILE);
        for (p, name) in [
            (&cfg, CONFIG_FILE),
            (&prep, PREPROCESSOR_FILE),
            (&weights, WEIGHTS_FILE),
        ] {
            if !p.is_file() {
                return Err(TableVisionError::MissingFile(name));
            }
        }
        let parsed: ArchitectureConfig = serde_json::from_str(&fs::read_to_string(&cfg)?)?;
        if parsed.model_type != "table-transformer"
            || parsed.d_model != 256
            || parsed.encoder_layers != 6
            || parsed.decoder_layers != 6
            || parsed.num_queries != profile.num_queries()
            || parsed.id2label.len() != profile.labels().len()
        {
            return Err(TableVisionError::InvalidConfig(format!(
                "profile {} architecture mismatch",
                profile.name()
            )));
        }
        Ok(Self {
            root: root.to_path_buf(),
            profile,
            weights,
        })
    }
}

/// Discover a locally cached model directory via explicit env var or standard local cache.
/// Never triggers network requests.
#[must_use]
pub fn discover_local_model_dir(profile: VisionProfile) -> Option<PathBuf> {
    if let Ok(explicit) = std::env::var(profile.env_var()) {
        let p = PathBuf::from(explicit.trim());
        if p.join(WEIGHTS_FILE).is_file() && p.join(CONFIG_FILE).is_file() {
            return Some(p);
        }
    }
    let home = std::env::var("HOME").ok()?;
    let snapshots = PathBuf::from(home)
        .join(".cache/huggingface/hub")
        .join(profile.hf_cache_dir_name())
        .join("snapshots");
    let entries = fs::read_dir(snapshots).ok()?;
    let mut dirs: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.join(WEIGHTS_FILE).is_file() && p.join(CONFIG_FILE).is_file())
        .collect();
    dirs.sort();
    dirs.pop()
}
