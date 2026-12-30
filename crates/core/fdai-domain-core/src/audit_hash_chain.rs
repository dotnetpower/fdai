// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Links between audit records, checked by walking `previous_hash -> entry_hash` from the newest row.

use std::collections::{HashMap, HashSet};

/// Walks committed head-hash ancestry (`previous_hash -> entry_hash`) rather than requiring
/// contiguous PostgreSQL SERIAL sequence numbers, so rolled-back sequence gaps and preserved
/// detached histories do not trigger false `tampered` alerts while real missing/broken links
/// or cycles are still flagged immediately.
///
/// `rows` are `(seq, previous_hash, entry_hash)`, newest first. Returns
/// `(link gaps, rows checked, newest seq)`. Record content is not hashed again here.
#[must_use]
pub fn verify_hash_ancestry_window(
    rows: &[(i64, String, String)],
    max_links: usize,
) -> (usize, usize, Option<i64>) {
    let Some((head_seq, head_prev, head_entry)) = rows.first() else {
        return (0, 0, None);
    };
    let latest_seq = Some(*head_seq);
    let min_seq = rows.iter().map(|(s, _, _)| *s).min().unwrap_or(*head_seq);

    let mut by_hash: HashMap<&str, (i64, &str)> =
        HashMap::with_capacity(rows.len());
    for (seq, prev_h, entry_h) in rows {
        let eh = entry_h.trim();
        if !eh.is_empty() {
            by_hash
                .entry(eh)
                .and_modify(|existing| {
                    if *seq > existing.0 {
                        *existing = (*seq, prev_h.trim());
                    }
                })
                .or_insert((*seq, prev_h.trim()));
        }
    }

    let is_genesis = |h: &str| -> bool {
        h.is_empty()
            || h.eq_ignore_ascii_case("genesis")
            || h.bytes().all(|b| b == b'0')
    };

    let mut visited: HashSet<&str> = HashSet::new();
    let head_eh = head_entry.trim();
    if !head_eh.is_empty() {
        visited.insert(head_eh);
    }

    let mut link_gaps = 0_usize;
    let mut verified_rows = 1_usize;
    let mut cur_seq = *head_seq;
    let mut cur_prev = head_prev.trim();

    while verified_rows < max_links {
        if is_genesis(cur_prev) {
            break;
        }
        if let Some(&(parent_seq, parent_prev)) = by_hash.get(cur_prev) {
            if !visited.insert(cur_prev) || parent_seq >= cur_seq {
                link_gaps = link_gaps.saturating_add(1);
                break;
            }
            cur_seq = parent_seq;
            cur_prev = parent_prev;
            verified_rows = verified_rows.saturating_add(1);
        } else {
            if cur_seq > min_seq {
                link_gaps = link_gaps.saturating_add(1);
            }
            break;
        }
    }

    (link_gaps, verified_rows, latest_seq)
}

#[cfg(test)]
mod tests {
    use super::verify_hash_ancestry_window;

    #[test]
    fn hash_ancestry_accepts_rolled_back_seq_skip_and_detached_history() {
        let rows = vec![
            (104334, String::from("h333"), String::from("h334")),
            (104333, String::from("h331"), String::from("h333")),
            // Detached historical row with non-ancestral hash
            (104332, String::from("detached_prev"), String::from("detached_h")),
            // Rolled-back SERIAL seq gap (104330 skipped), hash link intact
            (104331, String::from("h329"), String::from("h331")),
            (104329, String::from("00000000"), String::from("h329")),
        ];
        let (gaps, verified, latest) = verify_hash_ancestry_window(&rows, 50);
        assert_eq!(gaps, 0);
        assert_eq!(verified, 4);
        assert_eq!(latest, Some(104334));
    }

    #[test]
    fn hash_ancestry_flags_broken_link_and_cycle() {
        let broken = vec![
            (10, String::from("h9_missing"), String::from("h10")),
            (9, String::from("h8"), String::from("h9_tampered")),
            (8, String::from("0000"), String::from("h8")),
        ];
        let (gaps, _, _) = verify_hash_ancestry_window(&broken, 10);
        assert_eq!(gaps, 1);

        let cyclic = vec![
            (5, String::from("h5"), String::from("h5")),
            (4, String::from("0000"), String::from("h4")),
        ];
        let (cycle_gaps, _, _) = verify_hash_ancestry_window(&cyclic, 10);
        assert_eq!(cycle_gaps, 1);
    }
}
