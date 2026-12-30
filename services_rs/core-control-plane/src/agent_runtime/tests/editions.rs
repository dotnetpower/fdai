// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! What the agents do in an edition that has no approval screen, and when a resource is gone.

use super::*;
use fdai_http_runtime::approval_queue_state_sql;

const RECOMMENDED: &str = "payload->>'state' = 'recommended'";

impl Lab {
    /// Does what the operator service does when it starts in an edition.
    async fn approval_screen(&self, available: bool) {
        self.db.query(&approval_queue_state_sql(available)).await;
    }
}

agent_tests! {
    without_an_approval_screen_a_proposed_change_stays_a_recommendation(lab) {
        lab.approval_screen(false).await;
        let id = lab.finding("vm-1", "medium").await;
        lab.settle().await;
        assert_eq!(lab.run_state("vm-1").await, "recommended");
        assert_eq!(lab.questions().await.len(), 0, "nobody could answer");
        assert_eq!(lab.count(topic::ACTION_RUN, RECOMMENDED).await, 1, "it is said once");
        assert_eq!(lab.executor.called("/execute"), 0);

        // Somebody repairs it by hand, so the recommendation ends by itself.
        lab.resolve(&id, "vm-1").await;
        lab.settle().await;
        assert_eq!(lab.run_state("vm-1").await, "superseded");
    }

    a_recommendation_becomes_a_question_and_back_when_the_edition_changes(lab) {
        lab.approval_screen(false).await;
        lab.finding("vm-1", "medium").await;
        lab.settle().await;
        lab.approval_screen(true).await;
        lab.settle().await;
        assert_eq!(lab.run_state("vm-1").await, "awaiting_approval");
        assert_eq!(lab.questions().await.len(), 1);

        lab.approval_screen(false).await;
        lab.settle().await;
        assert_eq!(lab.run_state("vm-1").await, "recommended");
        assert_eq!(lab.questions().await.len(), 0, "the open question is withdrawn");

        lab.approval_screen(true).await;
        lab.settle().await;
        assert_eq!(lab.run_state("vm-1").await, "awaiting_approval");
        assert_eq!(lab.questions().await.len(), 1, "it is asked again");
    }

    a_change_ends_when_its_resource_is_deleted(lab) {
        lab.finding("vm-1", "medium").await;
        lab.finding("vm-2", "medium").await;
        lab.settle().await;
        assert_eq!(lab.questions().await.len(), 2);
        // The inventory does this when Azure no longer has the resource.
        lab.db.query("DELETE FROM ontology_finding WHERE resource_ref = 'vm-1'").await;
        lab.settle().await;
        assert_eq!(lab.run_state("vm-1").await, "superseded");
        assert_eq!(lab.run_state("vm-2").await, "awaiting_approval");
        assert_eq!(lab.questions().await.len(), 1, "nobody is asked about a deleted resource");
    }
}
