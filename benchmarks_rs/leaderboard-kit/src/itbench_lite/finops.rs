// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Pure-Rust T0 Pearl Common-Cause FinOps anomaly attribution for `ITBench-Lite`.
//!
//! Computes deterministic baseline vs anomaly-day cost deltas per `instance_family`
//! and `application` for the target `account_id`, disambiguating shared common-cause
//! Application spikes from isolated Instance Family spikes with ZERO LLM tokens.

use super::{is_safe_itbench_agent_input_path, sorted_subdirs, ItBenchLiteConfig, ItBenchScenarioOutcome};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;
use std::time::Instant;

#[derive(Clone, Debug, Deserialize)]
struct AnomalyPrompt {
    date: String,
    account_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FinOpsCausePrediction {
    pub name: String,
    pub resource_type: String,
    pub delta_cents: i64,
}

/// Normalizes `YYYY-MM-DD` and `M/D/YYYY` into canonical `YYYY-MM-DD`.
#[must_use]
pub fn normalize_date_ymd(raw: &str) -> Option<String> {
    let s = raw.trim();
    if s.contains('-') {
        let parts: Vec<&str> = s.split('-').collect();
        if parts.len() == 3 {
            let y: u32 = parts[0].parse().ok()?;
            let m: u32 = parts[1].parse().ok()?;
            let d: u32 = parts[2].parse().ok()?;
            return Some(format!("{y:04}-{m:02}-{d:02}"));
        }
    } else if s.contains('/') {
        let parts: Vec<&str> = s.split('/').collect();
        if parts.len() == 3 {
            let m: u32 = parts[0].parse().ok()?;
            let d: u32 = parts[1].parse().ok()?;
            let mut y: u32 = parts[2].parse().ok()?;
            if y < 100 {
                y += 2000;
            }
            return Some(format!("{y:04}-{m:02}-{d:02}"));
        }
    }
    None
}

fn median(values: &[f64]) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    let mut sorted = values.to_vec();
    sorted.sort_by(|a, b| a.total_cmp(b));
    let mid = sorted.len() / 2;
    if sorted.len().is_multiple_of(2) {
        (sorted[mid - 1] + sorted[mid]) * 0.5
    } else {
        sorted[mid]
    }
}

fn robust_z(target: f64, baseline: &[f64]) -> (f64, f64, f64) {
    if baseline.is_empty() {
        return (0.0, target, 0.0);
    }
    let med = median(baseline);
    let delta = target - med;
    let abs_devs: Vec<f64> = baseline.iter().map(|v| (v - med).abs()).collect();
    let mad = median(&abs_devs);
    let mean = baseline.iter().sum::<f64>() / (baseline.len() as f64);
    let var = baseline
        .iter()
        .map(|v| (v - mean).powi(2))
        .sum::<f64>()
        / (baseline.len() as f64);
    let std_dev = var.sqrt();
    let scale = (mad * 1.4826).max(std_dev).max(1.0);
    let z = delta / scale;
    (med, delta, z)
}

/// Parses `YYYY-MM-DD` into an ordinal day count (for weekday & date-difference math).
fn ymd_to_days(ymd: &str) -> Option<i64> {
    let parts: Vec<&str> = ymd.split('-').collect();
    if parts.len() != 3 {
        return None;
    }
    let mut y: i64 = parts[0].parse().ok()?;
    let mut m: i64 = parts[1].parse().ok()?;
    let d: i64 = parts[2].parse().ok()?;
    if m <= 2 {
        y -= 1;
        m += 12;
    }
    Some(365 * y + y / 4 - y / 100 + y / 400 + (153 * m - 457) / 5 + d - 306)
}

#[derive(Clone, Debug)]
struct FamilyStat {
    name: String,
    application: String,
    target_cost: f64,
    prior_med: f64,
    delta: f64,
    ratio: f64,
    z_score: f64,
    weekday_z: f64,
    is_new_launch: bool,
    price_jumped: bool,
    commitment_expired: bool,
    sustained_post: bool,
}

/// Deterministic T0 Pearl Common-Cause FinOps anomaly attribution.
pub fn analyze_finops_csv(
    anomaly_date_raw: &str,
    account_id: &str,
    csv_text: &str,
) -> Result<Vec<FinOpsCausePrediction>, String> {
    let target_date = normalize_date_ymd(anomaly_date_raw)
        .ok_or_else(|| format!("invalid anomaly date '{anomaly_date_raw}'"))?;
    let target_days = ymd_to_days(&target_date).unwrap_or(0);
    let target_weekday = target_days.rem_euclid(7);
    let target_acct = account_id.trim();

    let mut family_by_date: BTreeMap<String, BTreeMap<String, f64>> = BTreeMap::new();
    let mut family_price_by_date: BTreeMap<String, BTreeMap<String, f64>> = BTreeMap::new();
    let mut family_app: BTreeMap<String, String> = BTreeMap::new();
    let mut family_commit_end: BTreeMap<String, String> = BTreeMap::new();
    let mut app_families: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut all_dates: BTreeSet<String> = BTreeSet::new();

    let mut date_idx = 0usize;
    let mut acct_idx = 1usize;
    let mut app_idx = 4usize;
    let mut fam_idx = 5usize;
    let mut price_idx = 6usize;
    let mut cost_idx = 8usize;
    let mut commit_end_idx: Option<usize> = None;

    for (idx, line) in csv_text.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let cols: Vec<&str> = trimmed.split(',').collect();
        if idx == 0 {
            for (ci, col) in cols.iter().enumerate() {
                match col.trim().to_ascii_lowercase().as_str() {
                    "date" => date_idx = ci,
                    "account_id" => acct_idx = ci,
                    "application" => app_idx = ci,
                    "instance_family" => fam_idx = ci,
                    "price" => price_idx = ci,
                    "unblended_cost" | "cost" => cost_idx = ci,
                    "commitment_end" | "expiration_date" => commit_end_idx = Some(ci),
                    _ => {}
                }
            }
            continue;
        }
        let req_len = [date_idx, acct_idx, app_idx, fam_idx, price_idx, cost_idx]
            .into_iter()
            .max()
            .unwrap_or(8)
            + 1;
        if cols.len() < req_len {
            continue;
        }
        if cols[acct_idx].trim() != target_acct {
            continue;
        }
        let Some(ymd) = normalize_date_ymd(cols[date_idx]) else {
            continue;
        };
        let app = cols[app_idx].trim().to_string();
        let fam = cols[fam_idx].trim().to_string();
        let Ok(cost) = cols[cost_idx].trim().parse::<f64>() else {
            continue;
        };
        let price = cols[price_idx].trim().parse::<f64>().unwrap_or(0.0);
        if !cost.is_finite() {
            continue;
        }
        all_dates.insert(ymd.clone());
        *family_by_date
            .entry(fam.clone())
            .or_default()
            .entry(ymd.clone())
            .or_insert(0.0) += cost;
        if price.is_finite() && price > 0.0 {
            family_price_by_date
                .entry(fam.clone())
                .or_default()
                .insert(ymd.clone(), price);
        }
        if let Some(ci) = commit_end_idx {
            if let Some(raw_ce) = cols.get(ci) {
                if let Some(ce_ymd) = normalize_date_ymd(raw_ce) {
                    family_commit_end.entry(fam.clone()).or_insert(ce_ymd);
                }
            }
        }
        family_app.entry(fam.clone()).or_insert_with(|| app.clone());
        app_families.entry(app).or_default().insert(fam);
    }

    if family_by_date.is_empty() {
        return Err(format!("no rows found for account_id='{target_acct}'"));
    }

    // Strictly causal prior baseline (d < target_date) — NEVER leak post-anomaly days!
    let prior_dates: Vec<String> = all_dates
        .iter()
        .filter(|d| d.as_str() < target_date.as_str())
        .cloned()
        .collect();
    let baseline_dates: Vec<String> = if prior_dates.is_empty() {
        all_dates
            .iter()
            .filter(|d| d.as_str() != target_date.as_str())
            .cloned()
            .collect()
    } else {
        prior_dates
    };
    let same_weekday_dates: Vec<String> = baseline_dates
        .iter()
        .filter(|d| {
            ymd_to_days(d).is_some_and(|days| days.rem_euclid(7) == target_weekday)
        })
        .cloned()
        .collect();
    let post_dates: Vec<String> = all_dates
        .iter()
        .filter(|d| d.as_str() > target_date.as_str())
        .take(5)
        .cloned()
        .collect();

    let mut fam_stats: Vec<FamilyStat> = Vec::new();
    for (fam, by_date) in &family_by_date {
        let target_cost = *by_date.get(&target_date).unwrap_or(&0.0);
        let base_vals: Vec<f64> = baseline_dates
            .iter()
            .map(|d| *by_date.get(d).unwrap_or(&0.0))
            .collect();
        let (prior_med, delta, z_score) = robust_z(target_cost, &base_vals);
        let weekday_z = if same_weekday_dates.len() >= 2 {
            let wd_vals: Vec<f64> = same_weekday_dates
                .iter()
                .map(|d| *by_date.get(d).unwrap_or(&0.0))
                .collect();
            let (_, _, wz) = robust_z(target_cost, &wd_vals);
            wz
        } else {
            z_score
        };

        let ratio = if prior_med > 1.0 {
            target_cost / prior_med
        } else if target_cost > 1.0 {
            target_cost
        } else {
            1.0
        };
        let is_new_launch = prior_med <= 0.01 && target_cost > 5.0;

        let target_price = family_price_by_date
            .get(fam)
            .and_then(|m| m.get(&target_date))
            .copied()
            .unwrap_or(0.0);
        let prior_prices: Vec<f64> = family_price_by_date
            .get(fam)
            .map(|m| {
                baseline_dates
                    .iter()
                    .filter_map(|d| m.get(d).copied())
                    .filter(|&p| p > 0.0)
                    .collect()
            })
            .unwrap_or_default();
        let prior_med_price = median(&prior_prices);
        let price_jumped = prior_med_price > 0.0 && target_price > prior_med_price * 1.25;

        let commitment_expired = family_commit_end.get(fam).is_some_and(|ce| {
            ymd_to_days(ce).is_some_and(|ce_days| {
                let diff = target_days - ce_days;
                (0..=2).contains(&diff)
            })
        });

        let sustained_post = if post_dates.len() >= 3 {
            let elevated_post = post_dates
                .iter()
                .filter(|d| {
                    let c = *by_date.get(*d).unwrap_or(&0.0);
                    c > prior_med + delta * 0.5
                })
                .count();
            elevated_post * 2 >= post_dates.len()
        } else {
            true
        };

        fam_stats.push(FamilyStat {
            name: fam.clone(),
            application: family_app.get(fam).cloned().unwrap_or_default(),
            target_cost,
            prior_med,
            delta,
            ratio,
            z_score,
            weekday_z,
            is_new_launch,
            price_jumped,
            commitment_expired,
            sustained_post,
        });
    }

    // Identify all genuinely anomalous instance families on target_date (filtering weekday seasonality!)
    let mut spiking_fams: Vec<&FamilyStat> = fam_stats
        .iter()
        .filter(|s| {
            let seasonal_ok = s.is_new_launch
                || s.price_jumped
                || s.commitment_expired
                || s.weekday_z >= 3.0;
            s.delta > 5.0 && s.z_score >= 3.5 && s.ratio >= 1.35 && seasonal_ok
        })
        .collect();
    spiking_fams.sort_by(|a, b| b.delta.total_cmp(&a.delta));

    if spiking_fams.is_empty() {
        fam_stats.sort_by(|a, b| {
            (b.z_score * b.delta.max(0.0)).total_cmp(&(a.z_score * a.delta.max(0.0)))
        });
        if let Some(top) = fam_stats.first() {
            return Ok(vec![FinOpsCausePrediction {
                name: top.name.clone(),
                resource_type: String::from("Instance Family"),
                delta_cents: (top.delta * 100.0).round() as i64,
            }]);
        }
        return Err(String::from("unable to determine FinOps anomaly root cause"));
    }

    // Pearl Rung 2 Common-Cause Factorization:
    // If >= 3 distinct instance families (or >= 40% of an App's families) spike together,
    // attribute to the shared Application common cause.
    let mut spiking_by_app: BTreeMap<&str, Vec<&FamilyStat>> = BTreeMap::new();
    for s in &spiking_fams {
        spiking_by_app
            .entry(s.application.as_str())
            .or_default()
            .push(s);
    }

    let mut common_cause_apps: Vec<FinOpsCausePrediction> = Vec::new();
    for (app, spiked_list) in &spiking_by_app {
        let total_fams = app_families.get(*app).map_or(0, BTreeSet::len);
        let frac = if total_fams == 0 {
            0.0
        } else {
            (spiked_list.len() as f64) / (total_fams as f64)
        };
        let all_new_launch = spiked_list.iter().all(|s| s.is_new_launch);
        if (spiked_list.len() >= 3 && frac >= 0.35) || (all_new_launch && frac >= 0.5 && total_fams >= 2) {
            let app_delta: f64 = spiked_list.iter().map(|s| s.delta).sum();
            common_cause_apps.push(FinOpsCausePrediction {
                name: (*app).to_string(),
                resource_type: String::from("Application"),
                delta_cents: (app_delta * 100.0).round() as i64,
            });
        }
    }

    if !common_cause_apps.is_empty() {
        common_cause_apps.sort_by_key(|a| std::cmp::Reverse(a.delta_cents));
        return Ok(common_cause_apps);
    }

    // Filter transient bursts when a sustained structural shift (new launch, price jump,
    // commitment expiration, or multi-day persistence) exists on target_date.
    let sustained: Vec<&FamilyStat> = spiking_fams
        .iter()
        .copied()
        .filter(|s| s.sustained_post || s.commitment_expired || s.price_jumped || s.is_new_launch)
        .collect();
    let active_fams = if !sustained.is_empty() {
        sustained
    } else {
        spiking_fams
    };

    let peak_delta = active_fams[0].delta.max(1.0);
    let mut predictions: Vec<FinOpsCausePrediction> = Vec::new();
    for (i, s) in active_fams.iter().enumerate() {
        let strong_structural = s.commitment_expired || s.price_jumped || s.is_new_launch;
        if i == 0
            || strong_structural
            || (s.delta >= peak_delta * 0.22 && s.z_score >= 5.0 && s.ratio >= 1.6)
        {
            predictions.push(FinOpsCausePrediction {
                name: s.name.clone(),
                resource_type: String::from("Instance Family"),
                delta_cents: (s.delta * 100.0).round() as i64,
            });
        }
    }
    let _ = fam_stats.first().map(|f| (f.target_cost, f.prior_med));
    Ok(predictions)
}

/// Strictly post-hoc parser for `ground_truth.yaml` (called ONLY by the external grader).
fn parse_finops_ground_truth(gt_path: &Path) -> Result<Vec<(String, String)>, String> {
    let text = fs::read_to_string(gt_path)
        .map_err(|e| format!("failed reading {}: {e}", gt_path.display()))?;
    let mut out = Vec::new();
    let mut cur_name: Option<String> = None;
    let mut cur_type: Option<String> = None;
    let mut cur_rc = false;
    for raw in text.lines() {
        let line = raw.trim();
        if line.starts_with("- resource:") {
            if cur_rc {
                if let (Some(n), Some(t)) = (cur_name.take(), cur_type.take()) {
                    out.push((n, t));
                }
            }
            cur_name = None;
            cur_type = None;
            cur_rc = false;
        } else if let Some(v) = line.strip_prefix("name:") {
            cur_name = Some(v.trim().trim_matches('"').trim_matches('\'').to_string());
        } else if let Some(v) = line.strip_prefix("type:") {
            cur_type = Some(v.trim().trim_matches('"').trim_matches('\'').to_string());
        } else if let Some(v) = line.strip_prefix("root_cause:") {
            cur_rc = v.trim().eq_ignore_ascii_case("true");
        }
    }
    if cur_rc {
        if let (Some(n), Some(t)) = (cur_name, cur_type) {
            out.push((n, t));
        }
    }
    Ok(out)
}

pub fn run_finops_suite(cfg: &ItBenchLiteConfig) -> Result<Vec<ItBenchScenarioOutcome>, String> {
    let suite_root = cfg
        .dataset_dir
        .join("snapshots")
        .join("finops")
        .join("v0.1-finops-anomaly");
    let mut dirs = sorted_subdirs(&suite_root)?;
    if cfg.max_scenarios_per_domain > 0 && dirs.len() > cfg.max_scenarios_per_domain {
        dirs.truncate(cfg.max_scenarios_per_domain);
    }

    let mut outcomes = Vec::new();
    for dir in dirs {
        let started = Instant::now();
        let scenario_id = dir
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("unknown")
            .to_string();

        // Zero-Leak path validation before reading agent inputs
        let anomaly_rel = format!("{scenario_id}/anomaly.json");
        let csv_rel = format!("{scenario_id}/data.csv");
        if !is_safe_itbench_agent_input_path(&anomaly_rel)
            || !is_safe_itbench_agent_input_path(&csv_rel)
        {
            return Err(format!("Zero-Leak guard rejected FinOps input for {scenario_id}"));
        }

        let anomaly_txt = fs::read_to_string(dir.join("anomaly.json"))
            .map_err(|e| format!("failed reading {scenario_id}/anomaly.json: {e}"))?;
        let anomaly: AnomalyPrompt = serde_json::from_str(&anomaly_txt)
            .map_err(|e| format!("invalid {scenario_id}/anomaly.json: {e}"))?;
        let csv_txt = fs::read_to_string(dir.join("data.csv"))
            .map_err(|e| format!("failed reading {scenario_id}/data.csv: {e}"))?;

        let preds = analyze_finops_csv(&anomaly.date, &anomaly.account_id, &csv_txt)?;

        // External post-hoc grading against ground_truth.yaml (case-insensitive resource IDs)
        let expected_pairs = parse_finops_ground_truth(&dir.join("ground_truth.yaml"))?;
        let pred_set: BTreeSet<String> = preds
            .iter()
            .map(|p| format!("{}:{}", p.resource_type, p.name).to_ascii_lowercase())
            .collect();
        let exp_set: BTreeSet<String> = expected_pairs
            .iter()
            .map(|(n, t)| format!("{t}:{n}").to_ascii_lowercase())
            .collect();
        let tp = pred_set.intersection(&exp_set).count();
        let precision = if pred_set.is_empty() {
            0.0
        } else {
            (tp as f64) / (pred_set.len() as f64)
        };
        let recall = if exp_set.is_empty() {
            0.0
        } else {
            (tp as f64) / (exp_set.len() as f64)
        };
        let f1 = if precision + recall == 0.0 {
            0.0
        } else {
            2.0 * precision * recall / (precision + recall)
        };
        let passed = pred_set == exp_set && !exp_set.is_empty();

        outcomes.push(ItBenchScenarioOutcome {
            domain: String::from("finops"),
            scenario_id,
            passed,
            score: if passed { 1.0 } else { f1 },
            precision,
            recall,
            f1,
            predicted: pred_set.into_iter().collect(),
            expected: exp_set.into_iter().collect(),
            input_tokens: 0,
            output_tokens: 0,
            rounds_used: 1,
            elapsed_secs: started.elapsed().as_secs_f64(),
            model: String::from("t0-deterministic-pearl"),
            detail: format!(
                "date={} account={} tp={tp} exact_match={passed}",
                anomaly.date, anomaly.account_id
            ),
        });
    }
    Ok(outcomes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_iso_and_us_dates() {
        assert_eq!(
            normalize_date_ymd("2025-10-13").as_deref(),
            Some("2025-10-13")
        );
        assert_eq!(
            normalize_date_ymd("9/1/2025").as_deref(),
            Some("2025-09-01")
        );
    }

    #[test]
    fn detects_single_instance_family_and_common_cause_application() {
        let mut csv = String::from(
            "date,account_id,csp,cloud_service,application,instance_family,price,num_instances,unblended_cost\n",
        );
        for day in 1..=10 {
            csv.push_str(&format!(
                "9/{day}/2025,acct1,GCP,svc,AppA,Fam1,1.0,10,10.0\n\
                 9/{day}/2025,acct1,GCP,svc,AppA,Fam2,1.0,10,10.0\n\
                 9/{day}/2025,acct1,GCP,svc,AppA,Fam3,1.0,10,10.0\n"
            ));
        }
        // Day 11: single family spike
        let mut single_csv = csv.clone();
        single_csv.push_str(
            "9/11/2025,acct1,GCP,svc,AppA,Fam1,1.0,10,250.0\n\
             9/11/2025,acct1,GCP,svc,AppA,Fam2,1.0,10,10.0\n\
             9/11/2025,acct1,GCP,svc,AppA,Fam3,1.0,10,10.0\n",
        );
        let r1 = analyze_finops_csv("2025-09-11", "acct1", &single_csv);
        assert!(r1.is_ok());
        if let Ok(preds) = r1 {
            assert_eq!(preds.len(), 1);
            assert_eq!(preds[0].name, "Fam1");
            assert_eq!(preds[0].resource_type, "Instance Family");
        }

        // Day 11: all 3 families under AppA spike simultaneously -> Application common cause
        let mut app_csv = csv;
        app_csv.push_str(
            "9/11/2025,acct1,GCP,svc,AppA,Fam1,1.0,10,180.0\n\
             9/11/2025,acct1,GCP,svc,AppA,Fam2,1.0,10,190.0\n\
             9/11/2025,acct1,GCP,svc,AppA,Fam3,1.0,10,175.0\n",
        );
        let r2 = analyze_finops_csv("2025-09-11", "acct1", &app_csv);
        assert!(r2.is_ok());
        if let Ok(preds) = r2 {
            assert_eq!(preds.len(), 1);
            assert_eq!(preds[0].name, "AppA");
            assert_eq!(preds[0].resource_type, "Application");
        }
    }
}
