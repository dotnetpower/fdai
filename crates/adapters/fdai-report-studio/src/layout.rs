// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Places the boxes of the impact picture once, so that PDF and PowerPoint draw the same picture.

use crate::model::Incident;

/// A box in shares of the drawing area: 0.0 is left or top, 1.0 is right or bottom.
#[derive(Clone, Debug, PartialEq)]
pub struct Placed {
    pub id: String,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// Columns from left to right in the order of the incident, boxes spread evenly inside each column.
#[must_use]
pub fn place(i: &Incident) -> Vec<Placed> {
    let mut columns: Vec<u8> = i.nodes.iter().map(|n| n.column).collect();
    columns.sort_unstable();
    columns.dedup();
    let count = columns.len().max(1) as f64;
    let most = columns
        .iter()
        .map(|c| i.nodes.iter().filter(|n| n.column == *c).count())
        .max()
        .unwrap_or(1) as f64;
    // A gap between the columns leaves room for the word on each line.
    let gap = 0.085;
    let w = (1.0 - gap * (count - 1.0)) / count;
    let slot = 1.0 / most;
    let h = (slot * 0.76).min(0.3);
    let center = |id: &str, out: &[Placed]| out.iter().find(|p| p.id == id).map(|p| p.y + p.h / 2.0);
    let mut out: Vec<Placed> = Vec::with_capacity(i.nodes.len());
    for (ci, c) in columns.iter().enumerate() {
        let nodes: Vec<_> = i.nodes.iter().filter(|n| n.column == *c).collect();
        let n = nodes.len() as f64;
        let full = nodes.len() as f64 >= most;
        let mut floor = 0.0_f64;
        for (ri, node) in nodes.iter().enumerate() {
            let even = if full { slot * (ri as f64 + 0.5) } else { (ri as f64 + 0.5) / n };
            // A box beside the one it comes from keeps its line straight.
            let from = i.edges.iter().find(|e| e.to == node.id).and_then(|e| center(&e.from, &out));
            let mid = if full || ci == 0 { even } else { from.unwrap_or(even) };
            let y = (mid - h / 2.0).max(floor).min(1.0 - h);
            floor = y + slot;
            out.push(Placed { id: node.id.clone(), x: ci as f64 * (w + gap), y, w, h });
        }
    }
    out
}
