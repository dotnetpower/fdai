// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Keeps the Entra ID history of the running Core and completes the findings of each poll with it.
//!
//! The history lives in memory. After a start the first poll looks back over the last days, in Log
//! Analytics for sign-ins and changes and in Microsoft Graph for changes, so that a restart does not
//! forget which address is usual or which attack is going on.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::sync::{Mutex, MutexGuard, PoisonError};

use fdai_contracts::subscription_security::SecurityActivitySignal;
use fdai_domain_core::subscription_security_shield::{
    EntraSignInRecord, IdentityContext, IdentityHistory, M365AuditRecord,
};
use fdai_http_runtime::serde_json::Value;

const MINUTE: i64 = 60_000;
/// A finding is news as long as its last step became known within this time.
const FRESH_MS: i64 = 45 * MINUTE;
/// Microsoft may deliver an event hours late. A wider look every half hour picks those up.
const WIDE_EVERY_MS: i64 = 30 * MINUTE;
pub(super) const WIDE_HOURS: i64 = 6;
pub(super) const FIRST_LOOK_BACK_HOURS: i64 = 7 * 24;

#[derive(Default)]
pub(super) struct IdentityWatch {
    history: IdentityHistory,
    context: IdentityContext,
    wide_ms: Option<i64>,
    looked_back: std::collections::BTreeSet<String>,
}

static WATCH: Mutex<Option<IdentityWatch>> = Mutex::new(None);

/// What one poll read, besides the rows of its own window.
#[derive(Default)]
pub(super) struct LookBack {
    /// Read to know the past, as after a start. Old events in it are not reported.
    pub is_past: bool,
    pub signins: Vec<EntraSignInRecord>,
    pub audits: Vec<M365AuditRecord>,
}

impl IdentityWatch {
    /// How many hours Microsoft Graph has to be asked for in addition to the usual window, if any.
    pub(super) fn wide_hours(&self, now_ms: i64) -> Option<i64> {
        match self.wide_ms {
            None => Some(FIRST_LOOK_BACK_HOURS),
            Some(t) if now_ms - t >= WIDE_EVERY_MS => Some(WIDE_HOURS),
            Some(_) => None,
        }
    }

    pub(super) fn needs_look_back(&self, workspace: &str) -> bool {
        !self.looked_back.contains(workspace)
    }

    pub(super) fn looked_back(&mut self, workspace: &str) {
        self.looked_back.insert(workspace.to_string());
    }

    pub(super) fn looked_wide(&mut self, now_ms: i64) {
        self.wide_ms = Some(now_ms);
    }

    /// `None` keeps the last known rules: a failed read is no reason to forget a blocked address.
    pub(super) fn set_context(&mut self, named_locations: Option<&[Value]>, policies: Option<&[Value]>) {
        if let (Some(locations), Some(policies)) = (named_locations, policies) {
            self.context = IdentityContext::from_graph(locations, policies);
        }
    }

    pub(super) fn complete(
        &mut self,
        signals: &mut Vec<SecurityActivitySignal>,
        back: &[LookBack],
        signins: &[EntraSignInRecord],
        audits: &[M365AuditRecord],
        now_ms: i64,
    ) {
        // What was read to know the past goes first, so that its events are not taken for new ones.
        for b in back {
            self.history.ingest(&b.signins, &b.audits, (!b.is_past).then_some(now_ms), now_ms);
        }
        self.history.ingest(signins, audits, Some(now_ms), now_ms);
        self.history.refine(&self.context, signals, now_ms, FRESH_MS);
    }
}

fn lock() -> MutexGuard<'static, Option<IdentityWatch>> {
    WATCH.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Runs `f` with the history of this process. Tests with their own service get a history of their own.
pub(super) fn with_watch<T>(own: &mut Option<IdentityWatch>, f: impl FnOnce(&mut IdentityWatch) -> T) -> T {
    match own {
        Some(w) => f(w),
        None => f(lock().get_or_insert_with(IdentityWatch::default)),
    }
}
