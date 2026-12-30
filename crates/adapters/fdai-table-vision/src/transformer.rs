// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Pre-norm 6-layer DETR Transformer Encoder and Decoder for Table Transformer.

use candle_core::{DType, Result, Tensor, D};
use candle_nn::{layer_norm, linear, ops, LayerNorm, Linear, Module, VarBuilder};

const DIM: usize = 256;
const HEADS: usize = 8;
const HEAD_DIM: usize = DIM / HEADS;
const FFN_DIM: usize = 2048;

struct Attention {
    key: Linear,
    value: Linear,
    query: Linear,
    output: Linear,
}

impl Attention {
    fn load(vb: VarBuilder<'_>) -> Result<Self> {
        Ok(Self {
            key: linear(DIM, DIM, vb.pp("k_proj"))?,
            value: linear(DIM, DIM, vb.pp("v_proj"))?,
            query: linear(DIM, DIM, vb.pp("q_proj"))?,
            output: linear(DIM, DIM, vb.pp("out_proj"))?,
        })
    }

    fn forward(
        &self,
        hidden: &Tensor,
        query_position: Option<&Tensor>,
        key_value: Option<&Tensor>,
        spatial_position: Option<&Tensor>,
    ) -> Result<Tensor> {
        let (batch, target_len, _) = hidden.dims3()?;
        let hidden_pos = match query_position {
            Some(pos) => (hidden + pos)?,
            None => hidden.clone(),
        };
        let source = key_value.unwrap_or(hidden);
        let source_pos = match (key_value, spatial_position) {
            (Some(_), Some(pos)) => (source + pos)?,
            (Some(_), None) => source.clone(),
            (None, _) => hidden_pos.clone(),
        };
        let query = self
            .query
            .forward(&hidden_pos)?
            .affine((HEAD_DIM as f64).powf(-0.5), 0.0)?;
        let key = self.key.forward(&source_pos)?;
        let value = self.value.forward(source)?;
        let source_len = key.dim(1)?;
        let query = query
            .reshape((batch, target_len, HEADS, HEAD_DIM))?
            .transpose(1, 2)?
            .contiguous()?;
        let key = key
            .reshape((batch, source_len, HEADS, HEAD_DIM))?
            .transpose(1, 2)?
            .contiguous()?;
        let value = value
            .reshape((batch, source_len, HEADS, HEAD_DIM))?
            .transpose(1, 2)?
            .contiguous()?;
        let weights = query.matmul(&key.transpose(2, 3)?.contiguous()?)?;
        let probs = ops::softmax(&weights, D::Minus1)?;
        let attended = probs
            .matmul(&value)?
            .transpose(1, 2)?
            .reshape((batch, target_len, DIM))?;
        self.output.forward(&attended)
    }
}

struct EncoderLayer {
    attention: Attention,
    attention_norm: LayerNorm,
    first: Linear,
    second: Linear,
    final_norm: LayerNorm,
}

impl EncoderLayer {
    fn load(vb: VarBuilder<'_>) -> Result<Self> {
        Ok(Self {
            attention: Attention::load(vb.pp("self_attn"))?,
            attention_norm: layer_norm(DIM, 1e-5, vb.pp("self_attn_layer_norm"))?,
            first: linear(DIM, FFN_DIM, vb.pp("fc1"))?,
            second: linear(FFN_DIM, DIM, vb.pp("fc2"))?,
            final_norm: layer_norm(DIM, 1e-5, vb.pp("final_layer_norm"))?,
        })
    }

    fn forward(&self, hidden: &Tensor, position: &Tensor) -> Result<Tensor> {
        let normalized = self.attention_norm.forward(hidden)?;
        let attended = self
            .attention
            .forward(&normalized, Some(position), None, None)?;
        let hidden = (hidden + attended)?;
        let normalized = self.final_norm.forward(&hidden)?;
        let ffn = self
            .second
            .forward(&self.first.forward(&normalized)?.relu()?)?;
        hidden + ffn
    }
}

pub struct Encoder {
    layers: Vec<EncoderLayer>,
    final_norm: LayerNorm,
}

impl Encoder {
    pub fn load(vb: VarBuilder<'_>) -> Result<Self> {
        let layers = (0..6)
            .map(|i| EncoderLayer::load(vb.pp(format!("layers.{i}"))))
            .collect::<Result<Vec<_>>>()?;
        Ok(Self {
            layers,
            final_norm: layer_norm(DIM, 1e-5, vb.pp("layernorm"))?,
        })
    }

    pub fn forward(&self, input: &Tensor, position: &Tensor) -> Result<Tensor> {
        let mut hidden = input.clone();
        for layer in &self.layers {
            hidden = layer.forward(&hidden, position)?;
        }
        self.final_norm.forward(&hidden)
    }
}

struct DecoderLayer {
    self_attention: Attention,
    self_norm: LayerNorm,
    encoder_attention: Attention,
    encoder_norm: LayerNorm,
    first: Linear,
    second: Linear,
    final_norm: LayerNorm,
}

impl DecoderLayer {
    fn load(vb: VarBuilder<'_>) -> Result<Self> {
        Ok(Self {
            self_attention: Attention::load(vb.pp("self_attn"))?,
            self_norm: layer_norm(DIM, 1e-5, vb.pp("self_attn_layer_norm"))?,
            encoder_attention: Attention::load(vb.pp("encoder_attn"))?,
            encoder_norm: layer_norm(DIM, 1e-5, vb.pp("encoder_attn_layer_norm"))?,
            first: linear(DIM, FFN_DIM, vb.pp("fc1"))?,
            second: linear(FFN_DIM, DIM, vb.pp("fc2"))?,
            final_norm: layer_norm(DIM, 1e-5, vb.pp("final_layer_norm"))?,
        })
    }

    fn forward(
        &self,
        hidden: &Tensor,
        query_position: &Tensor,
        encoder: &Tensor,
        spatial_position: &Tensor,
    ) -> Result<Tensor> {
        let normalized = self.self_norm.forward(hidden)?;
        let attended = self
            .self_attention
            .forward(&normalized, Some(query_position), None, None)?;
        let hidden = (hidden + attended)?;
        let normalized = self.encoder_norm.forward(&hidden)?;
        let attended = self.encoder_attention.forward(
            &normalized,
            Some(query_position),
            Some(encoder),
            Some(spatial_position),
        )?;
        let hidden = (hidden + attended)?;
        let normalized = self.final_norm.forward(&hidden)?;
        let ffn = self
            .second
            .forward(&self.first.forward(&normalized)?.relu()?)?;
        hidden + ffn
    }
}

pub struct Decoder {
    layers: Vec<DecoderLayer>,
    final_norm: LayerNorm,
}

impl Decoder {
    pub fn load(vb: VarBuilder<'_>) -> Result<Self> {
        let layers = (0..6)
            .map(|i| DecoderLayer::load(vb.pp(format!("layers.{i}"))))
            .collect::<Result<Vec<_>>>()?;
        Ok(Self {
            layers,
            final_norm: layer_norm(DIM, 1e-5, vb.pp("layernorm"))?,
        })
    }

    pub fn forward(
        &self,
        queries: usize,
        query_position: &Tensor,
        encoder: &Tensor,
        spatial_position: &Tensor,
    ) -> Result<Tensor> {
        let mut hidden = Tensor::zeros((1, queries, DIM), DType::F32, encoder.device())?;
        for layer in &self.layers {
            hidden = layer.forward(&hidden, query_position, encoder, spatial_position)?;
        }
        self.final_norm.forward(&hidden)
    }
}
