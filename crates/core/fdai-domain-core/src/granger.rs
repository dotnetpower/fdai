// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Test whether the past of one series helps to predict another one (Granger, with controls).
//!
//! Series are values on a regular time grid, `None` where nothing was observed. A row of the
//! regression needs every value it uses, so a gap never joins two moments that are not neighbors.

/// Fewer degrees of freedom than this say too little about the noise.
const MIN_RESIDUAL_DF: usize = 16;
/// Past values of the effect itself that every model contains.
const EFFECT_LAGS: usize = 4;
/// Autocorrelation from which a series is judged by its changes instead of its level.
const UNIT_ROOT_AUTOCORR: f64 = 0.85;

pub(crate) type Series = Vec<Option<f64>>;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct LaggedEffect {
    /// Grid steps between the cause and the effect.
    pub(crate) lag: usize,
    /// Share of the unexplained variance that the past of the cause explains.
    pub(crate) gain: f64,
    /// Chance of a gain like this without any relation, corrected for the tested lags.
    pub(crate) p_value: f64,
    /// Whether the effect falls when the cause rises.
    pub(crate) opposite: bool,
}

fn present(series: &[Option<f64>]) -> Vec<f64> {
    series.iter().flatten().copied().collect()
}

/// Quantile of the standard normal distribution (Abramowitz and Stegun 26.2.22).
fn normal_quantile(p: f64) -> f64 {
    let t = (-2.0 * p.min(1.0 - p).ln()).sqrt();
    let z = t - (2.30753 + 0.27061 * t) / (1.0 + 0.99229 * t + 0.04481 * t * t);
    if p < 0.5 { -z } else { z }
}

/// Replaces values by the normal quantiles of their ranks, so that a few extreme values cannot make
/// two series look related. The result has mean 0 and variance 1; a constant series has none.
pub(crate) fn normal_scores(series: &[Option<f64>]) -> Option<Series> {
    let mut sorted = present(series);
    sorted.sort_by(f64::total_cmp);
    let n = sorted.len() as f64;
    let score = |value: f64| {
        let below = sorted.partition_point(|other| *other < value - 1e-9);
        let up_to = sorted.partition_point(|other| *other <= value + 1e-9);
        normal_quantile((below + up_to) as f64 / 2.0 / n)
    };
    standardize(&series.iter().map(|value| value.map(score)).collect::<Vec<_>>())
}

/// The number of values that differ from the usual one.
pub(crate) fn active_values(series: &[Option<f64>]) -> usize {
    let mut values = present(series);
    values.sort_by(f64::total_cmp);
    let usual = values.get(values.len() / 2).copied().unwrap_or_default();
    values.iter().filter(|value| (**value - usual).abs() > 1e-9).count()
}

pub(crate) fn difference(series: &[Option<f64>]) -> Series {
    series.windows(2).map(|w| Some(w[1]? - w[0]?)).collect()
}

fn standardize(series: &[Option<f64>]) -> Option<Series> {
    let values = present(series);
    let n = values.len() as f64;
    let mean = values.iter().sum::<f64>() / n;
    let deviation = (values.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / n).sqrt();
    (deviation > 1e-6).then(|| series.iter().map(|v| v.map(|v| (v - mean) / deviation)).collect())
}

/// Whether the series drifts, so that its level says little and only its changes can be compared.
pub(crate) fn wanders(series: &[Option<f64>]) -> bool {
    let Some(z) = normal_scores(series) else { return false };
    let pairs: Vec<f64> = z.windows(2).filter_map(|w| Some(w[0]? * w[1]?)).collect();
    !pairs.is_empty() && pairs.iter().sum::<f64>() / pairs.len() as f64 >= UNIT_ROOT_AUTOCORR
}

/// Sum of squared errors and coefficients of the least squares fit of `targets` on `rows`.
fn least_squares(rows: &[Vec<f64>], targets: &[f64]) -> Option<(f64, Vec<f64>)> {
    let p = rows.first()?.len();
    // Normal equations with the targets as the last column.
    let mut a = vec![vec![0.0_f64; p + 1]; p];
    for (row, target) in rows.iter().zip(targets) {
        for j in 0..p {
            for k in j..p {
                a[j][k] += row[j] * row[k];
            }
            a[j][p] += row[j] * target;
        }
    }
    for j in 0..p {
        for k in 0..j {
            a[j][k] = a[k][j];
        }
        // Keeps columns that repeat each other solvable.
        a[j][j] += 1e-8 * rows.len() as f64;
    }
    for i in 0..p {
        let pivot = (i..p).max_by(|&r, &s| a[r][i].abs().total_cmp(&a[s][i].abs()))?;
        a.swap(i, pivot);
        if a[i][i].abs() < 1e-12 {
            return None;
        }
        for r in i + 1..p {
            let factor = a[r][i] / a[i][i];
            for c in i..=p {
                a[r][c] -= factor * a[i][c];
            }
        }
    }
    let mut beta = vec![0.0_f64; p];
    for i in (0..p).rev() {
        let known: f64 = (i + 1..p).map(|c| a[i][c] * beta[c]).sum();
        beta[i] = (a[i][p] - known) / a[i][i];
    }
    let error: f64 = rows
        .iter()
        .zip(targets)
        .map(|(row, target)| (target - row.iter().zip(&beta).map(|(x, b)| x * b).sum::<f64>()).powi(2))
        .sum();
    error.is_finite().then_some((error, beta))
}

/// The most significant lag at which `cause` helps to predict `effect` beyond the past of `effect`
/// and the `controls`. `cycle` is the length of a day in grid steps, whose rhythm most load metrics
/// share without influencing each other. A common cause may reach `cause` one step late, so controls
/// go back one step further than the tested lags.
pub(crate) fn lagged_effect(
    cause: &[Option<f64>],
    effect: &[Option<f64>],
    controls: &[Series],
    max_lag: usize,
    cycle: f64,
) -> Option<LaggedEffect> {
    let max_lag = max_lag.clamp(1, 6);
    let control_lags = max_lag + 1;
    let first = control_lags.max(EFFECT_LAGS);
    let mut base = Vec::new();
    let mut causes = Vec::new();
    let mut targets = Vec::new();
    for t in first..effect.len().min(cause.len()) {
        let row = || {
            let mut row = vec![1.0];
            for lag in 1..=EFFECT_LAGS {
                row.push(effect[t - lag]?);
            }
            for control in controls {
                for lag in 0..=control_lags {
                    row.push((*control.get(t - lag)?)?);
                }
            }
            let past: Option<Vec<f64>> = (1..=max_lag).map(|lag| cause[t - lag]).collect();
            Some((row, past?, effect[t]?))
        };
        if let Some((mut row, past, target)) = row() {
            let day = t as f64 * std::f64::consts::TAU / cycle;
            row.extend([day.sin(), day.cos(), (2.0 * day).sin(), (2.0 * day).cos()]);
            base.push(row);
            causes.push(past);
            targets.push(target);
        }
    }
    let rows = targets.len();
    let df = rows.checked_sub(base.first()?.len() + 2).filter(|df| *df >= MIN_RESIDUAL_DF)?;
    let (without, _) = least_squares(&base, &targets)?;
    if without <= 1e-9 * rows as f64 {
        return None;
    }
    (0..max_lag)
        .filter_map(|index| {
            // The square finds effects that do not depend on the sign, such as a deviation.
            let full: Vec<Vec<f64>> = base
                .iter()
                .zip(&causes)
                .map(|(row, past)| [row.as_slice(), &[past[index], past[index] * past[index]]].concat())
                .collect();
            let (with, beta) = least_squares(&full, &targets)?;
            let ratio = (with / without).clamp(0.0, 1.0);
            // With two added terms, the tail of the F distribution has this closed form.
            let p_value = (ratio.powf(df as f64 / 2.0) * max_lag as f64).min(1.0);
            let opposite = beta[beta.len() - 2] < 0.0;
            Some(LaggedEffect { lag: index + 1, gain: 1.0 - ratio, p_value, opposite })
        })
        .min_by(|a, b| a.p_value.total_cmp(&b.p_value).then(b.gain.total_cmp(&a.gain)))
}
