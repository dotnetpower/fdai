// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! SRP submodule `part3_srp_domain_automaton` split from `srp_dispatch`.

#[allow(unused_imports)]
use super::*;


/// Returns the compiled singleton 44-domain Aho-Corasick automaton (built once in ~2ms).
#[must_use]
pub fn srp_domain_automaton() -> &'static DomainAutomaton {
    static AC: OnceLock<DomainAutomaton> = OnceLock::new();
    AC.get_or_init(|| {
        let mut all = Vec::with_capacity(SRP_TRIGGERS_A.len() + SRP_TRIGGERS_B.len());
        all.extend_from_slice(SRP_TRIGGERS_A);
        all.extend_from_slice(SRP_TRIGGERS_B);
        DomainAutomaton::build(&all)
    })
}
