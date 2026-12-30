// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Softmax + cxcywh-to-xyxy object-detection postprocessing.

use crate::config::VisionProfile;
use crate::errors::{Result, TableVisionError};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct VisionDetection {
    pub label_id: usize,
    pub label: String,
    pub score: f32,
    pub box_xyxy: [f32; 4],
}

pub fn postprocess(
    logits: &[f32],
    boxes: &[f32],
    profile: VisionProfile,
    target_width: usize,
    target_height: usize,
    threshold: f32,
) -> Result<Vec<VisionDetection>> {
    let queries = profile.num_queries();
    let labels = profile.labels();
    let classes_with_no_object = labels.len() + 1;

    if queries == 0
        || logits.len() != queries * classes_with_no_object
        || boxes.len() != queries * 4
        || target_width == 0
        || target_height == 0
        || !threshold.is_finite()
        || !(0.0..=1.0).contains(&threshold)
        || !logits.iter().chain(boxes).all(|v| v.is_finite())
    {
        return Err(TableVisionError::InvalidOutput(String::from(
            "logits, boxes, target dimensions, or threshold violate contract",
        )));
    }

    let mut out = Vec::new();
    for q in 0..queries {
        let row = &logits[q * classes_with_no_object..(q + 1) * classes_with_no_object];
        let max_v = row.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        let denom: f32 = row.iter().map(|v| (*v - max_v).exp()).sum();
        if !denom.is_finite() || denom <= 0.0 {
            return Err(TableVisionError::InvalidOutput(String::from(
                "invalid softmax denominator",
            )));
        }
        let (label_id, score) = row[..classes_with_no_object - 1]
            .iter()
            .enumerate()
            .map(|(lid, v)| (lid, (*v - max_v).exp() / denom))
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .ok_or_else(|| TableVisionError::InvalidOutput(String::from("empty class logits")))?;
        if score <= threshold {
            continue;
        }
        let b = &boxes[q * 4..q * 4 + 4];
        let (cx, cy, w, h) = (b[0], b[1], b[2], b[3]);
        let x0 = ((cx - w * 0.5) * target_width as f32).clamp(0.0, target_width as f32);
        let y0 = ((cy - h * 0.5) * target_height as f32).clamp(0.0, target_height as f32);
        let x1 = ((cx + w * 0.5) * target_width as f32).clamp(x0, target_width as f32);
        let y1 = ((cy + h * 0.5) * target_height as f32).clamp(y0, target_height as f32);
        if x1 > x0 + 1.0 && y1 > y0 + 1.0 {
            let label = labels
                .get(label_id)
                .copied()
                .unwrap_or("unknown")
                .to_string();
            out.push(VisionDetection {
                label_id,
                label,
                score,
                box_xyxy: [x0, y0, x1, y1],
            });
        }
    }
    Ok(out)
}
