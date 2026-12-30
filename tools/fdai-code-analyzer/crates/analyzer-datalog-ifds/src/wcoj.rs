// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Worst-Case Optimal Join (Leapfrog Triejoin, WCOJ) over sorted `u32` columnar relations.
//!
//! Avoids binary-join intermediate Cartesian blowup by intersecting sorted variable domains
//! directly across all participating atoms simultaneously (AGM bound optimality).

#![forbid(unsafe_code)]
#![deny(clippy::all)]

use analyzer_edb::ColumnarRelation;

pub const MAX_LEAPFROG_OUTPUT: usize = 2_000_000;

/// Sorted slice iterator supporting Leapfrog `seek(target)` in O(log N) via `partition_point`.
#[derive(Clone, Debug)]
pub struct SortedCursor<'a> {
    data: &'a [u32],
    pos: usize,
}

impl<'a> SortedCursor<'a> {
    #[must_use]
    pub fn new(data: &'a [u32]) -> Self {
        Self { data, pos: 0 }
    }

    #[must_use]
    pub fn at_end(&self) -> bool {
        self.pos >= self.data.len()
    }

    #[must_use]
    pub fn key(&self) -> Option<u32> {
        self.data.get(self.pos).copied()
    }

    pub fn next(&mut self) {
        if self.pos < self.data.len() {
            self.pos += 1;
        }
    }

    /// Advances cursor to the first value `>= target`.
    pub fn seek(&mut self, target: u32) {
        if self.pos >= self.data.len() {
            return;
        }
        let rem = &self.data[self.pos..];
        let offset = rem.partition_point(|&v| v < target);
        self.pos += offset;
    }
}

/// Multi-way Leapfrog intersection of `k` sorted `u32` slices without allocating intermediate joins.
#[must_use]
pub fn leapfrog_intersect(lists: &[&[u32]], max_out: usize) -> Vec<u32> {
    if max_out == 0 || lists.is_empty() || lists.iter().any(|l| l.is_empty()) {
        return Vec::new();
    }
    // Defensive sorted invariant check (`CA-RT-13`): fall back to sorted copies if caller passes unsorted slices.
    if !lists.iter().all(|l| l.is_sorted()) {
        let owned: Vec<Vec<u32>> = lists
            .iter()
            .map(|&l| {
                let mut v = l.to_vec();
                v.sort_unstable();
                v.dedup();
                v
            })
            .collect();
        let refs: Vec<&[u32]> = owned.iter().map(Vec::as_slice).collect();
        return leapfrog_intersect(&refs, max_out);
    }
    let capped_max = max_out.min(MAX_LEAPFROG_OUTPUT);
    if lists.len() == 1 {
        let mut single: Vec<u32> = lists[0].to_vec();
        single.dedup();
        single.truncate(capped_max);
        return single;
    }

    let mut cursors: Vec<SortedCursor<'_>> = lists.iter().map(|&l| SortedCursor::new(l)).collect();
    cursors.sort_by_key(|c| c.key().unwrap_or(u32::MAX));

    let k = cursors.len();
    let mut p = 0_usize;
    let mut out = Vec::new();
    let mut max_key = cursors[k - 1].key().unwrap_or(u32::MAX);

    while out.len() < capped_max {
        let Some(min_key) = cursors[p].key() else {
            break;
        };
        if min_key == max_key {
            out.push(min_key);
            cursors[p].next();
            let Some(next_k) = cursors[p].key() else {
                break;
            };
            max_key = next_k;
            p = (p + 1) % k;
        } else {
            cursors[p].seek(max_key);
            let Some(after_seek) = cursors[p].key() else {
                break;
            };
            max_key = after_seek;
            p = (p + 1) % k;
        }
    }
    out
}

/// Extracts distinct sorted values at `col_idx` from rows matching already-bound column constraints.
#[must_use]
pub fn projected_column_domain(
    rel: &ColumnarRelation,
    bound_cols: &[(usize, u32)],
    target_col: usize,
) -> Vec<u32> {
    if target_col >= rel.arity || rel.is_empty() {
        return Vec::new();
    }

    // Fast path: if bound_cols form a contiguous prefix `[0..m]`, narrow with binary search.
    let mut prefix = Vec::new();
    for i in 0..rel.arity {
        if let Some(&(_, val)) = bound_cols.iter().find(|&&(c, _)| c == i) {
            prefix.push(val);
        } else {
            break;
        }
    }
    let slice = rel.prefix_slice(&prefix);

    let mut vals = Vec::new();
    for row in slice {
        let ok = bound_cols
            .iter()
            .all(|&(c, v)| row.get(c).copied() == Some(v));
        if ok {
            if let Some(&v) = row.get(target_col) {
                vals.push(v);
            }
        }
    }
    vals.sort_unstable();
    vals.dedup();
    vals
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leapfrog_single_list_dedups_and_bounds_output() {
        let dup = [1_u32, 1, 2, 2, 3, 5, 5];
        assert_eq!(leapfrog_intersect(&[&dup], 10), vec![1, 2, 3, 5]);
        assert_eq!(leapfrog_intersect(&[&dup], 2), vec![1, 2]);
        let unsorted = [9_u32, 3, 3, 1];
        assert_eq!(leapfrog_intersect(&[&unsorted, &[3, 9]], 10), vec![3, 9]);
    }
}
