// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Zero-unsafe Table Transformer FP32 model loader (`from_buffered_safetensors`) and forward pass.

use crate::config::VisionProfile;
use crate::errors::Result;
use crate::resnet::ResNet18;
use crate::transformer::{Decoder, Encoder};
use candle_core::{DType, Device, Tensor};
use candle_nn::{conv2d, linear, ops, Conv2d, Conv2dConfig, Linear, Module, VarBuilder};
use std::f32::consts::PI;
use std::fs;
use std::path::Path;

const DIM: usize = 256;
const POSITION_DIM: usize = DIM / 2;

pub struct TableTransformer {
    backbone: ResNet18,
    projection: Conv2d,
    query_positions: Tensor,
    encoder: Encoder,
    decoder: Decoder,
    classifier: Linear,
    bbox_layers: [Linear; 3],
    queries: usize,
}

impl TableTransformer {
    pub fn load(weights_path: &Path, device: &Device, profile: VisionProfile) -> Result<Self> {
        let raw_weights = fs::read(weights_path)?;
        let builder = VarBuilder::from_buffered_safetensors(raw_weights, DType::F32, device)?;
        let model = builder.pp("model");
        let queries = profile.num_queries();
        let classes = profile.labels().len() + 1;

        Ok(Self {
            backbone: match profile {
                VisionProfile::Structure => ResNet18::load(model.pp("backbone.conv_encoder.model"))?,
                VisionProfile::Detection => {
                    ResNet18::load_timm(model.pp("backbone.conv_encoder.model"))?
                }
            },
            projection: conv2d(
                512,
                DIM,
                1,
                Conv2dConfig::default(),
                model.pp("input_projection"),
            )?,
            query_positions: model
                .pp("query_position_embeddings")
                .get((queries, DIM), "weight")?
                .unsqueeze(0)?,
            encoder: Encoder::load(model.pp("encoder"))?,
            decoder: Decoder::load(model.pp("decoder"))?,
            classifier: linear(DIM, classes, builder.pp("class_labels_classifier"))?,
            bbox_layers: [
                linear(DIM, DIM, builder.pp("bbox_predictor.layers.0"))?,
                linear(DIM, DIM, builder.pp("bbox_predictor.layers.1"))?,
                linear(DIM, 4, builder.pp("bbox_predictor.layers.2"))?,
            ],
            queries,
        })
    }

    pub fn forward(&self, pixels: &Tensor) -> Result<(Tensor, Tensor)> {
        let feature_map = self.backbone.forward(pixels)?;
        let (_, _, height, width) = feature_map.dims4()?;
        let projected = self.projection.forward(&feature_map)?;
        let flattened = projected.flatten_from(2)?.transpose(1, 2)?;
        let pos_map = sine_position(height, width, pixels.device())?;
        let positions = pos_map.flatten_from(2)?.transpose(1, 2)?;
        let encoded = self.encoder.forward(&flattened, &positions)?;
        let decoded = self
            .decoder
            .forward(self.queries, &self.query_positions, &encoded, &positions)?;
        let logits = self.classifier.forward(&decoded)?;
        let mut boxes = decoded;
        for layer in &self.bbox_layers[..2] {
            boxes = layer.forward(&boxes)?.relu()?;
        }
        boxes = ops::sigmoid(&self.bbox_layers[2].forward(&boxes)?)?;
        Ok((logits, boxes))
    }
}

fn sine_position(height: usize, width: usize, device: &Device) -> candle_core::Result<Tensor> {
    let mut values = vec![0.0_f32; DIM * height * width];
    let scale = 2.0 * PI;
    let denominators: Vec<f32> = (0..POSITION_DIM)
        .map(|index| 10_000_f32.powf(2.0 * (index / 2) as f32 / POSITION_DIM as f32))
        .collect();
    for y in 0..height {
        let y_val = (y + 1) as f32 / height as f32 * scale;
        for x in 0..width {
            let x_val = (x + 1) as f32 / width as f32 * scale;
            let px = y * width + x;
            for idx in 0..POSITION_DIM {
                let yp = y_val / denominators[idx];
                let xp = x_val / denominators[idx];
                values[idx * height * width + px] = if idx.is_multiple_of(2) {
                    yp.sin()
                } else {
                    yp.cos()
                };
                values[(POSITION_DIM + idx) * height * width + px] = if idx.is_multiple_of(2) {
                    xp.sin()
                } else {
                    xp.cos()
                };
            }
        }
    }
    Tensor::from_vec(values, (1, DIM, height, width), device)
}
