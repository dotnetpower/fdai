// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Stage-1 Roaring-style SparseBitset Bidirectional Reachability Pruner.
//!
//! Computes `ForwardReach(sources) ∩ BackwardReach(sinks)` over the contiguous CSR dataflow
//! graph before any context-sensitive or field-sensitive work runs, typically eliminating
//! 98-99% of irrelevant nodes in milliseconds.

use std::collections::VecDeque;
use std::time::Instant;

use analyzer_edb::{BudgetGuard, BudgetViolation, CodeEdb, CsrGraph, SparseBitset};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Stage1PruneStats {
    pub total_nodes: usize,
    pub forward_reached: usize,
    pub backward_reached: usize,
    pub surviving_nodes: usize,
    pub pruned_pct: f64,
    pub elapsed_ms: f64,
}

#[derive(Clone, Debug)]
pub struct Stage1PruneResult {
    pub surviving: SparseBitset,
    pub stats: Stage1PruneStats,
    pub violation: Option<BudgetViolation>,
}

fn bfs_reach(
    csr: &CsrGraph,
    seeds: &[u32],
    guard: &mut BudgetGuard,
) -> (SparseBitset, Option<BudgetViolation>) {
    let mut visited = SparseBitset::new();
    let mut queue = VecDeque::with_capacity(seeds.len().min(4096));
    for &s in seeds {
        if (s as usize) < csr.num_nodes && visited.insert(s) {
            queue.push_back(s);
        }
    }

    let mut visited_count = queue.len();
    let mut step_counter = 0_usize;
    while let Some(u) = queue.pop_front() {
        step_counter = step_counter.saturating_add(1);
        if (step_counter & 0xFFF) == 0 {
            if let Err(v) = guard.check(visited_count, step_counter >> 12) {
                return (visited, Some(v));
            }
        }
        for &v in csr.neighbors(u) {
            if visited.insert(v) {
                visited_count = visited_count.saturating_add(1);
                queue.push_back(v);
            }
        }
    }
    (visited, None)
}

/// Precomputes `ForwardReach(sources)` ONCE across all rules sharing the same source set.
pub fn compute_forward_reach(
    edb: &CodeEdb,
    sources: &[u32],
    guard: &mut BudgetGuard,
) -> (SparseBitset, Option<BudgetViolation>) {
    bfs_reach(&edb.dfg_fwd_csr, sources, guard)
}

/// Runs backward CSR reachability from `sinks` and intersects with a precomputed `fwd` bitset.
pub fn prune_with_precomputed_forward(
    edb: &CodeEdb,
    fwd: &SparseBitset,
    sinks: &[u32],
    guard: &mut BudgetGuard,
) -> Stage1PruneResult {
    let t0 = Instant::now();
    let (bwd, v2) = bfs_reach(&edb.dfg_rev_csr, sinks, guard);
    let surviving = fwd.intersect(&bwd);
    let total_nodes = edb.nodes.len();
    let surviving_nodes = surviving.len();
    let pruned_pct = if total_nodes == 0 {
        0.0
    } else {
        ((total_nodes.saturating_sub(surviving_nodes)) as f64 / total_nodes as f64) * 100.0
    };

    Stage1PruneResult {
        surviving,
        stats: Stage1PruneStats {
            total_nodes,
            forward_reached: fwd.len(),
            backward_reached: bwd.len(),
            surviving_nodes,
            pruned_pct,
            elapsed_ms: t0.elapsed().as_secs_f64() * 1000.0,
        },
        violation: v2,
    }
}

/// Runs bidirectional CSR reachability pruning using `SparseBitset`.
pub fn prune_forward_backward(
    edb: &CodeEdb,
    sources: &[u32],
    sinks: &[u32],
    guard: &mut BudgetGuard,
) -> Stage1PruneResult {
    let t0 = Instant::now();
    let (fwd, v1) = bfs_reach(&edb.dfg_fwd_csr, sources, guard);
    if let Some(v) = v1 {
        let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
        return Stage1PruneResult {
            surviving: SparseBitset::new(),
            stats: Stage1PruneStats {
                total_nodes: edb.nodes.len(),
                forward_reached: fwd.len(),
                backward_reached: 0,
                surviving_nodes: 0,
                pruned_pct: 0.0,
                elapsed_ms,
            },
            violation: Some(v),
        };
    }

    let (bwd, v2) = bfs_reach(&edb.dfg_rev_csr, sinks, guard);
    let surviving = fwd.intersect(&bwd);
    let total_nodes = edb.nodes.len();
    let surviving_nodes = surviving.len();
    let pruned_pct = if total_nodes == 0 {
        0.0
    } else {
        ((total_nodes.saturating_sub(surviving_nodes)) as f64 / total_nodes as f64) * 100.0
    };

    Stage1PruneResult {
        surviving,
        stats: Stage1PruneStats {
            total_nodes,
            forward_reached: fwd.len(),
            backward_reached: bwd.len(),
            surviving_nodes,
            pruned_pct,
            elapsed_ms: t0.elapsed().as_secs_f64() * 1000.0,
        },
        violation: v2,
    }
}
