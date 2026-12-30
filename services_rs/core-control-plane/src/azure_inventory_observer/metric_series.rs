// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! One metric of Azure Monitor as a line that an operator and a model read the same way.

use super::azure_reads::{in_korea, round};
use super::*;

pub(super) fn seconds_of(step: &str) -> u64 {
    let amount: u64 = step.chars().filter(char::is_ascii_digit).collect::<String>().parse().unwrap_or(1);
    amount * if step.ends_with('D') { 86_400 } else if step.ends_with('H') { 3_600 } else { 60 }
}

fn span_of(step: &str) -> String {
    match seconds_of(step) / 60 {
        1 => String::from("the minute"),
        n if n % 60 == 0 && n > 60 => format!("the {} hours", n / 60),
        60 => String::from("the hour"),
        n => format!("the {n} minutes"),
    }
}

/// One metric of one resource over time.
#[derive(Default)]
pub(super) struct Series {
    pub(super) id: String,
    pub(super) step: String,
    /// The minute of the highest or lowest value, when Azure has it.
    pub(super) minute: Option<String>,
    pub(super) resource: String,
    pub(super) metric: String,
    pub(super) unit: String,
    pub(super) points: Vec<(String, f64)>,
}

impl Series {
    pub(super) fn of(resource: &str, metric: &Value, kind: &str, step: &str) -> Self {
        let field = kind.to_ascii_lowercase();
        let text = |value: &Value| value.as_str().unwrap_or("").to_string();
        let points = metric["timeseries"][0]["data"].as_array().into_iter().flatten();
        let unit = text(&metric["unit"]);
        // Nobody reads nine digits, and a model divides them wrongly.
        let (unit, part) = if unit == "Bytes" { (String::from("MiB"), 1_048_576.0) } else { (unit, 1.0) };
        let id = text(&metric["id"]);
        Self {
            id: id[..id.to_ascii_lowercase().find("/providers/microsoft.insights/").unwrap_or(0)].to_string(),
            step: step.to_string(),
            minute: None,
            resource: resource.to_string(),
            metric: text(&metric["name"]["value"]),
            unit,
            points: points.filter_map(|p| Some((p["timeStamp"].as_str()?.get(..16)?.to_string(), p[&field].as_f64()? / part))).collect(),
        }
    }

    fn sum(&self) -> f64 {
        self.points.iter().map(|p| p.1).sum()
    }

    fn mean(&self) -> f64 {
        self.sum() / self.points.len().max(1) as f64
    }

    pub(super) fn rank(&self, kind: &str) -> f64 {
        match kind {
            _ if self.points.is_empty() => f64::NEG_INFINITY,
            "Total" | "Count" => self.sum(),
            "Maximum" => self.points.iter().map(|p| p.1).fold(f64::NEG_INFINITY, f64::max),
            _ => self.mean(),
        }
    }

    /// The highest value, or the lowest one when that was asked.
    pub(super) fn peak(&self, kind: &str) -> Option<&(String, f64)> {
        let mut points = self.points.iter();
        let first = points.next()?;
        Some(points.fold(first, |best, one| {
            let is_better = if kind == "Minimum" { one.1 < best.1 } else { one.1 > best.1 };
            if is_better { one } else { best }
        }))
    }

    pub(super) fn line(&self, kind: &str, with_points: bool) -> String {
        let head = format!("{} | {} ({})", self.resource, self.metric, self.unit);
        let by_value = |a: &&(String, f64), b: &&(String, f64)| a.1.total_cmp(&b.1);
        let (Some(low), Some(high), Some(last)) =
            (self.points.iter().min_by(by_value), self.peak("Maximum"), self.points.last())
        else {
            return format!("{head} | no value in this period (switched off, not used or not measured)");
        };
        let whole = match kind {
            "Total" | "Count" => format!("sum {}", round(self.sum())),
            _ => format!("mean {}", round(self.mean())),
        };
        let when = |start: &str, asked: &str| match &self.minute {
            Some(at) if kind == asked => format!("at {at}Z (to the minute)"),
            _ => format!("within {} from {start}Z", span_of(&self.step)),
        };
        let mut line = format!(
            "{head} | {whole} | lowest {} {} | highest {} {} | latest {} at {}Z | {} points",
            round(low.1), when(&low.0, "Minimum"), round(high.1), when(&high.0, "Maximum"), round(last.1), last.0, self.points.len()
        );
        if with_points {
            let every = self.points.len().div_ceil(48).max(1);
            let some: Vec<String> = self.points.iter().step_by(every).map(|(at, value)| format!("{}={}", in_korea(at), round(*value))).collect();
            line.push_str(&format!(" | over time (Korean time{}): {}", if every > 1 { format!(", every {every}th") } else { String::new() }, some.join(" ")));
        }
        line
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_metric_is_computed_here_and_an_empty_one_is_no_zero() {
        let metric = |data: Value| json!({"name": {"value": "Percentage CPU"}, "unit": "Percent", "timeseries": [{"data": data}]});
        let series = Series::of("vm-a", &metric(json!([
            {"timeStamp": "2026-12-28T01:00:00Z", "average": 10.0}, {"timeStamp": "2026-12-28T02:00:00Z", "average": 30.0}, {"timeStamp": "2026-12-28T03:00:00Z"}
        ])), "Average", "PT1H");
        let line = series.line("Average", true);
        assert!(line.contains("mean 20 | lowest 10 within the hour from 2026-12-28T01:00Z | highest 30 within the hour from 2026-12-28T02:00Z | latest 30"), "{line}");
        assert!(line.ends_with("12-28 10:00=10 12-28 11:00=30"), "{line}");
        assert!(Series::of("vm-b", &metric(json!([])), "Average", "PT1H").line("Average", true).contains("no value in this period"));
    }

    #[test]
    fn a_peak_has_its_minute_only_when_azure_gave_it() {
        let mut one = Series::of("db", &json!({"id": "/subscriptions/s/x/db/providers/Microsoft.Insights/metrics/cpu", "name": {"value": "cpu"}, "unit": "Percent",
            "timeseries": [{"data": [{"timeStamp": "2026-12-28T16:24:00Z", "maximum": 51.0}, {"timeStamp": "2026-12-28T17:24:00Z", "maximum": 9.0}]}]}), "Maximum", "PT1H");
        assert_eq!((one.id.as_str(), seconds_of("P1D"), seconds_of("PT5M")), ("/subscriptions/s/x/db", 86_400, 300));
        assert!(one.line("Maximum", false).contains("highest 51 within the hour from 2026-12-28T16:24Z"), "{}", one.line("Maximum", false));
        one.minute = Some(String::from("2026-12-28T17:21"));
        assert!(one.line("Maximum", false).contains("lowest 9 within the hour from 2026-12-28T17:24Z | highest 51 at 2026-12-28T17:21Z (to the minute)"));
    }
}
