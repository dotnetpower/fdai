// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Deterministic bilinear RGB preprocessing and ImageNet normalization.

use crate::config::ResizePolicy;
use crate::errors::{Result, TableVisionError};
use candle_core::{Device, Tensor};

const MEAN: [f32; 3] = [0.485, 0.456, 0.406];
const STD: [f32; 3] = [0.229, 0.224, 0.225];
const MAX_PIXELS: usize = 32_000_000;

#[derive(Debug)]
pub struct Preprocessed {
    pub width: usize,
    pub height: usize,
    pub values: Vec<f32>,
}

impl Preprocessed {
    pub fn to_tensor(&self, device: &Device) -> Result<Tensor> {
        Ok(Tensor::from_vec(
            self.values.clone(),
            (1, 3, self.height, self.width),
            device,
        )?)
    }
}

pub fn resized_dimensions(width: usize, height: usize, policy: ResizePolicy) -> Result<(usize, usize)> {
    if width == 0 || height == 0 {
        return Err(TableVisionError::InvalidInput(String::from(
            "image dimensions must be positive",
        )));
    }
    let short = width.min(height) as f64;
    let long = width.max(height) as f64;
    let mut scale = policy.shortest_edge as f64 / short;
    if long * scale > policy.longest_edge as f64 {
        scale = policy.longest_edge as f64 / long;
    }
    let tw = ((width as f64 * scale).round() as usize).max(1);
    let th = ((height as f64 * scale).round() as usize).max(1);
    Ok((tw, th))
}

pub fn preprocess_rgb(
    rgb: &[u8],
    width: usize,
    height: usize,
    policy: ResizePolicy,
) -> Result<Preprocessed> {
    let pixels = width
        .checked_mul(height)
        .ok_or_else(|| TableVisionError::InvalidInput(String::from("dimensions overflow")))?;
    if pixels == 0 || pixels > MAX_PIXELS {
        return Err(TableVisionError::InvalidInput(String::from(
            "pixel count out of bounds",
        )));
    }
    let expected = pixels
        .checked_mul(3)
        .ok_or_else(|| TableVisionError::InvalidInput(String::from("RGB length overflow")))?;
    if rgb.len() != expected {
        return Err(TableVisionError::InvalidInput(format!(
            "expected {expected} RGB bytes, got {}",
            rgb.len()
        )));
    }

    let (tw, th) = resized_dimensions(width, height, policy)?;
    let resized = if (tw, th) == (width, height) {
        rgb.to_vec()
    } else {
        resize_rgb_bilinear(rgb, width, height, tw, th)
    };
    let plane = tw
        .checked_mul(th)
        .ok_or_else(|| TableVisionError::InvalidInput(String::from("resized overflow")))?;
    let mut values = vec![0.0_f32; plane * 3];
    for (idx, px) in resized.as_chunks::<3>().0.iter().enumerate() {
        for ch in 0..3 {
            values[ch * plane + idx] = (f32::from(px[ch]) / 255.0 - MEAN[ch]) / STD[ch];
        }
    }
    Ok(Preprocessed {
        width: tw,
        height: th,
        values,
    })
}

fn resize_rgb_bilinear(
    rgb: &[u8],
    src_w: usize,
    src_h: usize,
    dst_w: usize,
    dst_h: usize,
) -> Vec<u8> {
    let mut out = vec![0u8; dst_w * dst_h * 3];
    let sx = src_w as f64 / dst_w as f64;
    let sy = src_h as f64 / dst_h as f64;
    for y in 0..dst_h {
        let fy = ((y as f64 + 0.5) * sy - 0.5).clamp(0.0, (src_h.saturating_sub(1)) as f64);
        let y0 = fy.floor() as usize;
        let y1 = (y0 + 1).min(src_h - 1);
        let wy = fy - y0 as f64;
        for x in 0..dst_w {
            let fx = ((x as f64 + 0.5) * sx - 0.5).clamp(0.0, (src_w.saturating_sub(1)) as f64);
            let x0 = fx.floor() as usize;
            let x1 = (x0 + 1).min(src_w - 1);
            let wx = fx - x0 as f64;
            let dst_off = (y * dst_w + x) * 3;
            let i00 = (y0 * src_w + x0) * 3;
            let i10 = (y0 * src_w + x1) * 3;
            let i01 = (y1 * src_w + x0) * 3;
            let i11 = (y1 * src_w + x1) * 3;
            for ch in 0..3 {
                let v00 = f64::from(rgb[i00 + ch]);
                let v10 = f64::from(rgb[i10 + ch]);
                let v01 = f64::from(rgb[i01 + ch]);
                let v11 = f64::from(rgb[i11 + ch]);
                let top = v00 * (1.0 - wx) + v10 * wx;
                let bot = v01 * (1.0 - wx) + v11 * wx;
                let val = (top * (1.0 - wy) + bot * wy).round().clamp(0.0, 255.0);
                out[dst_off + ch] = val as u8;
            }
        }
    }
    out
}
