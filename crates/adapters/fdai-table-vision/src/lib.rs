// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Pure-Rust Candle FP32 visual table detection and structure recognition adapter.
//!
//! Uses only local pre-provisioned SafeTensors weights (`detection` and
//! `structure-recognition-v1.1-all`) with zero network calls and zero unsafe code.

pub mod config;
pub mod errors;
mod model;
pub mod postprocess;
pub mod preprocess;
mod resnet;
mod transformer;

use candle_core::Device;
use config::{discover_local_model_dir, ModelFiles, VisionProfile};
use errors::{Result, TableVisionError};
use model::TableTransformer;
use postprocess::{postprocess, VisionDetection};
use preprocess::preprocess_rgb;
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::OnceLock;

pub struct TableVisionRuntime {
    profile: VisionProfile,
    device: Device,
    model: TableTransformer,
}

impl TableVisionRuntime {
    pub fn load(model_dir: impl AsRef<Path>, profile: VisionProfile) -> Result<Self> {
        let files = ModelFiles::load(model_dir, profile)?;
        let device = Device::Cpu;
        let model = TableTransformer::load(&files.weights, &device, profile)?;
        Ok(Self {
            profile,
            device,
            model,
        })
    }

    pub fn predict_rgb(
        &self,
        rgb: &[u8],
        width: usize,
        height: usize,
        threshold: f32,
    ) -> Result<Vec<VisionDetection>> {
        let prep = preprocess_rgb(rgb, width, height, self.profile.resize_policy())?;
        let tensor = prep.to_tensor(&self.device)?;
        let (logits_t, boxes_t) = self.model.forward(&tensor)?;
        let logits = logits_t.flatten_all()?.to_vec1::<f32>()?;
        let boxes = boxes_t.flatten_all()?.to_vec1::<f32>()?;
        postprocess(&logits, &boxes, self.profile, width, height, threshold)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TableVisionReadiness {
    pub detection_available: bool,
    pub structure_available: bool,
    pub runtime: String,
    pub device: String,
}

/// Probe whether local Table Transformer model weights are available on disk (zero secrets/paths leaked).
#[must_use]
pub fn probe_table_vision_readiness() -> TableVisionReadiness {
    TableVisionReadiness {
        detection_available: discover_local_model_dir(VisionProfile::Detection).is_some(),
        structure_available: discover_local_model_dir(VisionProfile::Structure).is_some(),
        runtime: String::from("pure-rust-candle-fp32"),
        device: String::from("cpu"),
    }
}

static DETECTION_RUNTIME: OnceLock<Option<TableVisionRuntime>> = OnceLock::new();
static STRUCTURE_RUNTIME: OnceLock<Option<TableVisionRuntime>> = OnceLock::new();

fn cached_detection_runtime() -> Option<&'static TableVisionRuntime> {
    DETECTION_RUNTIME
        .get_or_init(|| {
            let dir = discover_local_model_dir(VisionProfile::Detection)?;
            TableVisionRuntime::load(dir, VisionProfile::Detection).ok()
        })
        .as_ref()
}

fn cached_structure_runtime() -> Option<&'static TableVisionRuntime> {
    STRUCTURE_RUNTIME
        .get_or_init(|| {
            let dir = discover_local_model_dir(VisionProfile::Structure)?;
            TableVisionRuntime::load(dir, VisionProfile::Structure).ok()
        })
        .as_ref()
}

/// Run Table Transformer table detection on an RGB page image using cached local weights.
pub fn detect_tables_rgb(
    rgb: &[u8],
    width: usize,
    height: usize,
    threshold: f32,
) -> Result<Vec<VisionDetection>> {
    let Some(rt) = cached_detection_runtime() else {
        return Err(TableVisionError::ModelDirectory);
    };
    rt.predict_rgb(rgb, width, height, threshold)
}

/// Run Table Transformer structure recognition (columns, rows, headers, spanning cells) on a cropped RGB table.
pub fn recognize_table_structure_rgb(
    rgb: &[u8],
    width: usize,
    height: usize,
    threshold: f32,
) -> Result<Vec<VisionDetection>> {
    let Some(rt) = cached_structure_runtime() else {
        return Err(TableVisionError::ModelDirectory);
    };
    rt.predict_rgb(rgb, width, height, threshold)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn postprocess_validates_contract_and_scales_boxes() {
        let out = postprocess(
            &[3.0, 1.0, -2.0, 0.0, 0.0, 5.0, -1.0, -1.0, 4.0]
                .into_iter()
                .chain(std::iter::repeat_n(-5.0_f32, 12 * 3))
                .collect::<Vec<_>>(),
            &[0.5, 0.5, 0.4, 0.2]
                .into_iter()
                .chain(std::iter::repeat_n(0.5_f32, 14 * 4))
                .collect::<Vec<_>>(),
            VisionProfile::Detection,
            200,
            100,
            0.5,
        );
        assert!(out.is_ok(), "postprocess failed: {out:?}");
        if let Ok(dets) = out {
            assert_eq!(dets.len(), 1);
            assert_eq!(dets[0].label, "table");
            assert!((dets[0].box_xyxy[0] - 60.0).abs() < 0.01);
            assert!((dets[0].box_xyxy[2] - 140.0).abs() < 0.01);
        }
    }

    #[test]
    fn readiness_probe_reports_runtime_metadata() {
        let r = probe_table_vision_readiness();
        assert_eq!(r.runtime, "pure-rust-candle-fp32");
        assert_eq!(r.device, "cpu");
    }
}
