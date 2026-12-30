// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! ResNet-18 backbone (both native HuggingFace and timm-style weight naming) with FrozenBatchNorm.

use candle_core::{Result, Tensor};
use candle_nn::{Conv2d, Conv2dConfig, Module, VarBuilder};

struct FrozenBatchNorm {
    scale: Tensor,
    bias: Tensor,
}

impl FrozenBatchNorm {
    fn load(channels: usize, vb: VarBuilder<'_>) -> Result<Self> {
        let weight = vb.get(channels, "weight")?;
        let bias = vb.get(channels, "bias")?;
        let mean = vb.get(channels, "running_mean")?;
        let variance = vb.get(channels, "running_var")?;
        let scale = weight.div(&(variance + 1e-5)?.sqrt()?)?;
        let shifted_bias = bias.sub(&mean.mul(&scale)?)?;
        Ok(Self {
            scale: scale.reshape((1, channels, 1, 1))?,
            bias: shifted_bias.reshape((1, channels, 1, 1))?,
        })
    }

    fn forward(&self, input: &Tensor) -> Result<Tensor> {
        input.broadcast_mul(&self.scale)?.broadcast_add(&self.bias)
    }
}

struct ConvSpec {
    in_ch: usize,
    out_ch: usize,
    kernel: usize,
    stride: usize,
    padding: usize,
}

struct ConvNorm {
    convolution: Conv2d,
    normalization: FrozenBatchNorm,
}

impl ConvNorm {
    fn load(spec: ConvSpec, vb: VarBuilder<'_>) -> Result<Self> {
        Self::load_named(spec, vb, "convolution.weight", "normalization")
    }

    fn load_named(
        spec: ConvSpec,
        vb: VarBuilder<'_>,
        conv_name: &str,
        norm_name: &str,
    ) -> Result<Self> {
        let weight = vb.get(
            (spec.out_ch, spec.in_ch, spec.kernel, spec.kernel),
            conv_name,
        )?;
        let convolution = Conv2d::new(
            weight,
            None,
            Conv2dConfig {
                padding: spec.padding,
                stride: spec.stride,
                ..Default::default()
            },
        );
        Ok(Self {
            convolution,
            normalization: FrozenBatchNorm::load(spec.out_ch, vb.pp(norm_name))?,
        })
    }

    fn forward(&self, input: &Tensor) -> Result<Tensor> {
        self.normalization
            .forward(&self.convolution.forward(input)?)
    }
}

struct BasicBlock {
    first: ConvNorm,
    second: ConvNorm,
    shortcut: Option<ConvNorm>,
}

impl BasicBlock {
    fn load(in_ch: usize, out_ch: usize, stride: usize, vb: VarBuilder<'_>) -> Result<Self> {
        let shortcut = if stride != 1 || in_ch != out_ch {
            Some(ConvNorm::load(
                ConvSpec {
                    in_ch,
                    out_ch,
                    kernel: 1,
                    stride,
                    padding: 0,
                },
                vb.pp("shortcut"),
            )?)
        } else {
            None
        };
        Ok(Self {
            first: ConvNorm::load(
                ConvSpec {
                    in_ch,
                    out_ch,
                    kernel: 3,
                    stride,
                    padding: 1,
                },
                vb.pp("layer.0"),
            )?,
            second: ConvNorm::load(
                ConvSpec {
                    in_ch: out_ch,
                    out_ch,
                    kernel: 3,
                    stride: 1,
                    padding: 1,
                },
                vb.pp("layer.1"),
            )?,
            shortcut,
        })
    }

    fn load_timm(in_ch: usize, out_ch: usize, stride: usize, vb: VarBuilder<'_>) -> Result<Self> {
        let shortcut = if stride != 1 || in_ch != out_ch {
            Some(ConvNorm::load_named(
                ConvSpec {
                    in_ch,
                    out_ch,
                    kernel: 1,
                    stride,
                    padding: 0,
                },
                vb.pp("downsample"),
                "0.weight",
                "1",
            )?)
        } else {
            None
        };
        Ok(Self {
            first: ConvNorm::load_named(
                ConvSpec {
                    in_ch,
                    out_ch,
                    kernel: 3,
                    stride,
                    padding: 1,
                },
                vb.clone(),
                "conv1.weight",
                "bn1",
            )?,
            second: ConvNorm::load_named(
                ConvSpec {
                    in_ch: out_ch,
                    out_ch,
                    kernel: 3,
                    stride: 1,
                    padding: 1,
                },
                vb,
                "conv2.weight",
                "bn2",
            )?,
            shortcut,
        })
    }

    fn forward(&self, input: &Tensor) -> Result<Tensor> {
        let hidden = self.first.forward(input)?.relu()?;
        let hidden = self.second.forward(&hidden)?;
        let residual = match &self.shortcut {
            Some(s) => s.forward(input)?,
            None => input.clone(),
        };
        (hidden + residual)?.relu()
    }
}

struct Stage {
    blocks: Vec<BasicBlock>,
}

impl Stage {
    fn load(stage: usize, in_ch: usize, out_ch: usize, vb: VarBuilder<'_>) -> Result<Self> {
        let stride = if stage == 0 { 1 } else { 2 };
        Ok(Self {
            blocks: vec![
                BasicBlock::load(in_ch, out_ch, stride, vb.pp("layers.0"))?,
                BasicBlock::load(out_ch, out_ch, 1, vb.pp("layers.1"))?,
            ],
        })
    }

    fn load_timm(stage: usize, in_ch: usize, out_ch: usize, vb: VarBuilder<'_>) -> Result<Self> {
        let stride = if stage == 0 { 1 } else { 2 };
        Ok(Self {
            blocks: vec![
                BasicBlock::load_timm(in_ch, out_ch, stride, vb.pp("0"))?,
                BasicBlock::load_timm(out_ch, out_ch, 1, vb.pp("1"))?,
            ],
        })
    }

    fn forward(&self, input: &Tensor) -> Result<Tensor> {
        let mut hidden = input.clone();
        for b in &self.blocks {
            hidden = b.forward(&hidden)?;
        }
        Ok(hidden)
    }
}

pub struct ResNet18 {
    stem: ConvNorm,
    stages: Vec<Stage>,
}

impl ResNet18 {
    pub fn load(vb: VarBuilder<'_>) -> Result<Self> {
        let channels = [64, 128, 256, 512];
        let mut stages = Vec::with_capacity(channels.len());
        let mut in_ch = 64;
        for (stage, out_ch) in channels.into_iter().enumerate() {
            stages.push(Stage::load(
                stage,
                in_ch,
                out_ch,
                vb.pp(format!("encoder.stages.{stage}")),
            )?);
            in_ch = out_ch;
        }
        Ok(Self {
            stem: ConvNorm::load(
                ConvSpec {
                    in_ch: 3,
                    out_ch: 64,
                    kernel: 7,
                    stride: 2,
                    padding: 3,
                },
                vb.pp("embedder.embedder"),
            )?,
            stages,
        })
    }

    pub fn load_timm(vb: VarBuilder<'_>) -> Result<Self> {
        let channels = [64, 128, 256, 512];
        let mut stages = Vec::with_capacity(channels.len());
        let mut in_ch = 64;
        for (stage, out_ch) in channels.into_iter().enumerate() {
            stages.push(Stage::load_timm(
                stage,
                in_ch,
                out_ch,
                vb.pp(format!("layer{}", stage + 1)),
            )?);
            in_ch = out_ch;
        }
        Ok(Self {
            stem: ConvNorm::load_named(
                ConvSpec {
                    in_ch: 3,
                    out_ch: 64,
                    kernel: 7,
                    stride: 2,
                    padding: 3,
                },
                vb,
                "conv1.weight",
                "bn1",
            )?,
            stages,
        })
    }

    pub fn forward(&self, input: &Tensor) -> Result<Tensor> {
        let mut hidden = self.stem.forward(input)?.relu()?;
        hidden = hidden
            .pad_with_zeros(2, 1, 1)?
            .pad_with_zeros(3, 1, 1)?
            .max_pool2d_with_stride(3, 2)?;
        for stage in &self.stages {
            hidden = stage.forward(&hidden)?;
        }
        Ok(hidden)
    }
}
