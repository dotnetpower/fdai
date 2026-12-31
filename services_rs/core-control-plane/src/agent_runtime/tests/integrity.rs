// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Which audit entries count as changed.

use super::*;
use fdai_contracts::digest::sha256_prefixed_hex;

impl Lab {
    /// Appends an entry with the hash that deliberations wrote until 2026-12-26.
    async fn older_entry(&self, tokens: u32, written: &Value) -> String {
        let entry = json!({"cadence": "morning", "total_tokens": tokens});
        let kind = "pantheon.deliberation.sealed";
        let hash = sha256_prefixed_hex(format!("session-{tokens}|{kind}|{written}").as_bytes());
        self.db.scalar(&format!(
            "INSERT INTO audit_log (event_id, correlation_id, actor, action_kind, mode, entry, previous_hash, entry_hash) \
             VALUES (gen_random_uuid(), 'session-{tokens}', 'fdai.pantheon.saga', '{kind}', 'shadow', '{entry}', \
               COALESCE((SELECT entry_hash FROM audit_log ORDER BY seq DESC LIMIT 1), repeat('0', 64)), '{}') RETURNING seq",
            hash.trim_start_matches("sha256:")
        )).await
    }
}

agent_tests! {
    an_older_entry_is_intact_until_somebody_changes_it(lab) {
        lab.finding("vm-1", "medium").await;
        lab.settle().await;
        let written = json!({"cadence": "morning", "total_tokens": 0});
        let intact = lab.older_entry(0, &written).await;
        let changed = lab.older_entry(5, &written).await;
        // An earlier check did not know the older format and reported the intact entry.
        for (seq, id) in [(&intact, "false"), (&changed, "true")] {
            let alert = json!({"alert_id": id, "category": "agent_issue", "state": "open",
                "vector": format!("Audit entry {seq} was changed after it was written"),
                "observation": "its_content_does_not_match_its_hash"});
            lab.db.query(&format!("INSERT INTO state_kv (key, value) \
                VALUES ('runtime:operational-alert:{id}', '{alert}')")).await;
        }
        lab.db.query("DELETE FROM agent_state WHERE key = 'chain-checked'").await;
        lab.settle().await;
        let reported = lab.db.query("SELECT payload->>'issue_id' FROM agent_event WHERE topic = 'object.issue'").await;
        assert_eq!(reported, [[format!("audit-chain:{changed}")]]);
        let states = lab.db.query("SELECT value->>'state' FROM state_kv \
            WHERE key IN ('runtime:operational-alert:false', 'runtime:operational-alert:true') ORDER BY key").await;
        assert_eq!(states, [["resolved"], ["open"]]);
    }

    newest_entries_that_are_removed_are_reported_once(lab) {
        let again = "UPDATE agent_state SET value = value || '{\"at_s\": 0}' WHERE key = 'chain-checked'";
        let removed = "SELECT payload->>'issue_id' FROM agent_event \
            WHERE topic = 'object.issue' AND payload->>'title' LIKE '% was removed after it was written'";
        lab.finding("vm-1", "medium").await;
        lab.settle().await;
        // The walk of the first round ended before Saga wrote the entries of that round.
        for _ in 0..2 {
            lab.db.query(again).await;
            lab.settle().await;
        }
        assert!(lab.db.query(removed).await.is_empty(), "nothing is missing");
        let last = lab.db.scalar("SELECT value->>'last_seq' FROM agent_state WHERE key = 'chain-checked'").await;
        assert_ne!(last, "0");
        lab.db.query(&format!("DELETE FROM audit_log WHERE seq >= {last}")).await;
        for _ in 0..2 {
            lab.db.query(again).await;
            lab.settle().await;
        }
        assert_eq!(lab.db.query(removed).await, [[format!("audit-chain:removed:{last}")]]);
    }

    oldest_entries_that_are_removed_are_reported_once(lab) {
        let again = "UPDATE agent_state SET value = value || '{\"at_s\": 0}' WHERE key = 'chain-checked'";
        let removed = "SELECT count(*) FROM agent_event \
            WHERE topic = 'object.issue' AND payload->>'title' = 'The oldest audit entries were removed after they were written'";
        // Entries of older versions come before the first one that the walk compares.
        for tokens in 0..3 {
            lab.older_entry(tokens, &json!({"cadence": "morning", "total_tokens": tokens})).await;
        }
        for (index, id) in ["vm-1", "vm-2", "vm-3"].into_iter().enumerate() {
            lab.finding(id, "medium").await;
            for _ in 0..2 {
                lab.settle().await;
                lab.db.query(again).await;
            }
            assert_eq!(lab.db.scalar(removed).await, "0", "round {index}: new entries at the end change nothing");
        }
        let first = "(SELECT min(seq) FROM audit_log WHERE entry->>'audit_writer' = 'Saga')";
        let removals = [
            // One in the middle of the older entries, then the oldest one, then the start of the walk.
            format!("DELETE FROM audit_log WHERE seq = (SELECT seq FROM audit_log WHERE seq < {first} ORDER BY seq OFFSET 1 LIMIT 1)"),
            String::from("DELETE FROM audit_log WHERE seq = (SELECT min(seq) FROM audit_log)"),
            format!("DELETE FROM audit_log WHERE seq <= {first}"),
        ];
        for (index, removal) in removals.iter().enumerate() {
            lab.db.query(removal).await;
            for _ in 0..3 {
                lab.db.query(again).await;
                lab.settle().await;
            }
            assert_eq!(lab.db.scalar(removed).await, (index + 1).to_string(), "{removal}");
        }
    }
}
