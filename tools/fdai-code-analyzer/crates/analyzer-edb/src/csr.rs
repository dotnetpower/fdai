// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Compressed Sparse Row (CSR) directed multigraph and sorted Columnar `u32` Relation store.
//!
//! Eliminates `HashMap<String, Vec<String>>` heap bloat and provides contiguous cache-friendly
//! sorted slices for Worst-Case Optimal Join (Leapfrog Triejoin) and IFDS graph traversal.

use serde::{Deserialize, Serialize};

/// Contiguous CSR adjacency storage for directed typed edges (`u32 -> (u32, u16)`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CsrGraph {
    pub num_nodes: usize,
    pub offsets: Vec<u32>,
    pub targets: Vec<u32>,
    pub edge_kinds: Vec<u16>,
    pub edge_indices: Vec<u32>,
}

impl CsrGraph {
    /// Builds a deterministic CSR graph from `(src, dst, kind, original_edge_idx)` tuples.
    #[must_use]
    pub fn from_edges(num_nodes: usize, edges: &[(u32, u32, u16, u32)]) -> Self {
        let mut counts = vec![0_u32; num_nodes];
        for &(src, _, _, _) in edges {
            if let Some(c) = counts.get_mut(src as usize) {
                *c = c.saturating_add(1);
            }
        }

        let mut offsets = Vec::with_capacity(num_nodes + 1);
        let mut running = 0_u32;
        for &c in &counts {
            offsets.push(running);
            running = running.saturating_add(c);
        }
        offsets.push(running);

        let total = running as usize;
        let mut targets = vec![0_u32; total];
        let mut edge_kinds = vec![0_u16; total];
        let mut edge_indices = vec![0_u32; total];
        let mut cursors = offsets[..num_nodes].to_vec();

        for &(src, dst, kind, orig_idx) in edges {
            if let Some(pos) = cursors.get_mut(src as usize) {
                let idx = *pos as usize;
                if idx < total {
                    targets[idx] = dst;
                    edge_kinds[idx] = kind;
                    edge_indices[idx] = orig_idx;
                    *pos = pos.saturating_add(1);
                }
            }
        }

        // Deterministic ordering inside each adjacency bucket.
        for u in 0..num_nodes {
            let start = offsets[u] as usize;
            let end = offsets[u + 1] as usize;
            if end.saturating_sub(start) > 1 {
                let mut bucket: Vec<(u32, u16, u32)> = (start..end)
                    .map(|i| (targets[i], edge_kinds[i], edge_indices[i]))
                    .collect();
                bucket.sort_unstable();
                for (offset, (t, k, e)) in bucket.into_iter().enumerate() {
                    targets[start + offset] = t;
                    edge_kinds[start + offset] = k;
                    edge_indices[start + offset] = e;
                }
            }
        }

        Self {
            num_nodes,
            offsets,
            targets,
            edge_kinds,
            edge_indices,
        }
    }

    #[must_use]
    pub fn neighbors(&self, node: u32) -> &[u32] {
        let u = node as usize;
        if u + 1 >= self.offsets.len() {
            return &[];
        }
        let s = self.offsets[u] as usize;
        let e = self.offsets[u + 1] as usize;
        self.targets.get(s..e).unwrap_or(&[])
    }

    #[must_use]
    pub fn neighbor_kinds(&self, node: u32) -> &[u16] {
        let u = node as usize;
        if u + 1 >= self.offsets.len() {
            return &[];
        }
        let s = self.offsets[u] as usize;
        let e = self.offsets[u + 1] as usize;
        self.edge_kinds.get(s..e).unwrap_or(&[])
    }

    #[must_use]
    pub fn neighbor_edge_indices(&self, node: u32) -> &[u32] {
        let u = node as usize;
        if u + 1 >= self.offsets.len() {
            return &[];
        }
        let s = self.offsets[u] as usize;
        let e = self.offsets[u + 1] as usize;
        self.edge_indices.get(s..e).unwrap_or(&[])
    }

    #[must_use]
    pub fn edge_count(&self) -> usize {
        self.targets.len()
    }

    #[must_use]
    pub fn estimated_bytes(&self) -> usize {
        self.offsets.capacity() * 4
            + self.targets.capacity() * 4
            + self.edge_kinds.capacity() * 2
            + self.edge_indices.capacity() * 4
    }
}

/// Sorted flat N-ary `u32` tuple relation backing Stratified Datalog & Leapfrog Triejoin (WCOJ).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ColumnarRelation {
    pub name: String,
    pub arity: usize,
    /// Lexicographically sorted, deduplicated tuples of length `arity`.
    pub rows: Vec<Vec<u32>>,
}

impl ColumnarRelation {
    #[must_use]
    pub fn new(name: impl Into<String>, arity: usize) -> Self {
        Self {
            name: name.into(),
            arity,
            rows: Vec::new(),
        }
    }

    pub fn push_unchecked(&mut self, row: Vec<u32>) -> bool {
        if row.len() != self.arity {
            return false;
        }
        self.rows.push(row);
        true
    }

    /// Sorts and deduplicates tuples deterministically.
    pub fn canonicalize(&mut self) {
        self.rows.sort_unstable();
        self.rows.dedup();
    }

    /// Inserts a sorted batch of tuples, returning only the newly added delta rows.
    pub fn merge_sorted_delta(&mut self, mut batch: Vec<Vec<u32>>, max_total_facts: usize) -> (Vec<Vec<u32>>, bool) {
        batch.retain(|r| r.len() == self.arity);
        batch.sort_unstable();
        batch.dedup();

        let mut delta = Vec::new();
        let mut hit_cap = false;
        for row in batch {
            if self.rows.binary_search(&row).is_err() {
                if self.rows.len() + delta.len() >= max_total_facts {
                    hit_cap = true;
                    break;
                }
                delta.push(row);
            }
        }
        if !delta.is_empty() {
            self.rows.extend(delta.iter().cloned());
            self.rows.sort_unstable();
        }
        (delta, hit_cap)
    }

    #[must_use]
    pub fn contains(&self, row: &[u32]) -> bool {
        self.rows.binary_search_by(|r| r.as_slice().cmp(row)).is_ok()
    }

    /// Range of rows matching `prefix` on leading columns `[0..prefix.len()]`.
    #[must_use]
    pub fn prefix_slice(&self, prefix: &[u32]) -> &[Vec<u32>] {
        if prefix.is_empty() {
            return &self.rows;
        }
        let start = self.rows.partition_point(|r| {
            r.get(..prefix.len()).is_some_and(|s| s < prefix)
        });
        let end = self.rows.partition_point(|r| {
            r.get(..prefix.len()).is_some_and(|s| s <= prefix)
        });
        self.rows.get(start..end).unwrap_or(&[])
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.rows.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    #[must_use]
    pub fn estimated_bytes(&self) -> usize {
        self.rows.capacity() * (24 + self.arity * 4)
    }
}
