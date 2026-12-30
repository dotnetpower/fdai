// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! OWASP Smart Contract Top 10 & Cryptographic Ledger Integrity Module (`ledger_smart_contract_security`).
//! Zero-CVE Pure-Rust, `#![forbid(unsafe_code)]`, `#![deny(clippy::all)]`, zero unwrap/expect/panic.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use analyzer_edb::{EdbNode, NodeKind};

/// A single Smart Contract / Ledger Integrity security finding emitted by `ledger_smart_contract_security`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LedgerSmartContractHit {
    pub rule_id: String,
    pub cwe_id: String,
    pub swc_or_sc_id: String,
    pub title: String,
    pub severity: String,
    pub requires_redaction: bool,
}

impl LedgerSmartContractHit {
    fn new(
        rule_id: &str,
        cwe_id: &str,
        swc_or_sc_id: &str,
        title: &str,
        severity: &str,
        requires_redaction: bool,
    ) -> Self {
        Self {
            rule_id: rule_id.to_owned(),
            cwe_id: cwe_id.to_owned(),
            swc_or_sc_id: swc_or_sc_id.to_owned(),
            title: title.to_owned(),
            severity: severity.to_owned(),
            requires_redaction,
        }
    }
}

/// Whether the text reads `tx.origin` itself, and not a longer name such as `ctx.origin`.
fn names_tx_origin(lower: &str) -> bool {
    let part = |c: char| c.is_alphanumeric() || matches!(c, '_' | '$' | '.');
    lower.match_indices("tx.origin").any(|(at, found)| {
        let before = lower.get(..at).and_then(|text| text.chars().next_back());
        let after = lower.get(at + found.len()..).and_then(|text| text.chars().next());
        !before.is_some_and(part)
            && !after.is_some_and(|c| c.is_alphanumeric() || matches!(c, '_' | '$'))
    })
}

/// Evaluates an EDB node against 10 OWASP Smart Contract Top 10 / Ledger Integrity rules.
#[must_use]
pub fn evaluate_ledger_smart_contract_node(
    node: &EdbNode,
    raw_snip: &str,
    lower: &str,
    compact_low: &str,
) -> Vec<LedgerSmartContractHit> {
    let mut hits = Vec::new();
    if !matches!(
        node.kind,
        NodeKind::CallSite
            | NodeKind::AllocSite
            | NodeKind::FieldAccess
            | NodeKind::Var
            | NodeKind::Expr
            | NodeKind::Return
    ) {
        return hits;
    }

    // 1. SC01 — Reentrancy (External Value Call Without Reentrancy Guard, CWE-841)
    if (lower.contains(".call{value:") || lower.contains("external_transfer("))
        && !lower.contains("nonreentrant")
        && !lower.contains("reentrancy_guard")
    {
        hits.push(LedgerSmartContractHit::new(
            "fdai-ql/sc-reentrancy-external-call",
            "CWE-841",
            "SC01-SWC107",
            "External value transfer call lacks reentrancy guard / Checks-Effects-Interactions protection",
            "error",
            false,
        ));
    }

    // 2. SC02 — Authorization via `tx.origin` Phishing Bypass (CWE-287)
    if names_tx_origin(lower) && (lower.contains("==") || lower.contains("require(")) {
        hits.push(LedgerSmartContractHit::new(
            "fdai-ql/sc-tx-origin-auth",
            "CWE-287",
            "SC02-SWC115",
            "Contract authorizes caller using tx.origin instead of msg.sender (phishing takeover)",
            "error",
            false,
        ));
    }

    // 3. SC03 — Untrusted `delegatecall` Context Hijack (CWE-829)
    if lower.contains(".delegatecall(") && !lower.contains("verified_impl") {
        hits.push(LedgerSmartContractHit::new(
            "fdai-ql/sc-delegatecall-untrusted",
            "CWE-829",
            "SC03-SWC112",
            "delegatecall() executes external contract code inside caller storage context",
            "error",
            false,
        ));
    }

    // 4. SC04 — Unchecked Low-Level Return / Deprecated `selfdestruct` (CWE-252)
    if lower.contains("selfdestruct(") || lower.contains("suicide(") {
        hits.push(LedgerSmartContractHit::new(
            "fdai-ql/sc-selfdestruct-or-unchecked-call",
            "CWE-252",
            "SC04-SWC106",
            "Destructive selfdestruct()/suicide() primitive exposes contract funds/state to permanent loss",
            "error",
            false,
        ));
    }

    // 5. SC05 — Weak On-Chain Randomness (`block.timestamp` / `blockhash`, CWE-330)
    if (lower.contains("random") || lower.contains("winner") || lower.contains("lottery"))
        && (lower.contains("block.timestamp") || lower.contains("blockhash("))
        && !lower.contains("vrf")
    {
        hits.push(LedgerSmartContractHit::new(
            "fdai-ql/sc-weak-onchain-randomness",
            "CWE-330",
            "SC05-SWC120",
            "Predictable block.timestamp/blockhash used for on-chain randomness; use verifiable VRF",
            "warning",
            false,
        ));
    }

    // 6. SC06 — Solana / Anchor Missing Signer Verification (CWE-862)
    if compact_low.contains("skip_signer_check=true")
        || compact_low.contains("skip_signer_check:true")
        || (lower.contains("accountinfo") && lower.contains("unchecked_authority"))
    {
        hits.push(LedgerSmartContractHit::new(
            "fdai-ql/sc-solana-missing-signer-check",
            "CWE-862",
            "SC06-ACCESS",
            "Ledger/Solana privileged account mutation skips cryptographic is_signer verification",
            "error",
            false,
        ));
    }

    // 7. SC07 — Signature Malleability / Missing Zero-Address `ecrecover` Check (CWE-347)
    if lower.contains("ecrecover(")
        && !lower.contains("address(0)")
        && !lower.contains("ecdsa.recover")
    {
        hits.push(LedgerSmartContractHit::new(
            "fdai-ql/sc-ecrecover-malleability",
            "CWE-347",
            "SC07-SWC117",
            "Raw ecrecover() omits zero-address and signature malleability checks; use OpenZeppelin ECDSA.recover",
            "error",
            false,
        ));
    }

    // 8. SC08 — Spot Price Oracle Manipulation (No TWAP / Staleness Check, CWE-840)
    if (lower.contains("getreserves(") && (lower.contains("price") || lower.contains("collateral")))
        || compact_low.contains("skip_twap=true")
        || compact_low.contains("skip_staleness_check=true")
    {
        hits.push(LedgerSmartContractHit::new(
            "fdai-ql/sc-price-oracle-spot-manipulation",
            "CWE-840",
            "SC08-ORACLE",
            "Spot AMM reserve used as price oracle without TWAP or staleness check (flash-loan attack)",
            "error",
            false,
        ));
    }

    // 9. SC09 — Unchecked Wrapping Arithmetic on Ledger Balances (CWE-190)
    if (lower.contains("balance") || lower.contains("supply") || lower.contains("vault_amount"))
        && (lower.contains("wrapping_add(") || lower.contains("wrapping_sub(") || lower.contains("unchecked_add("))
    {
        hits.push(LedgerSmartContractHit::new(
            "fdai-ql/sc-unchecked-ledger-arithmetic",
            "CWE-190",
            "SC09-SWC101",
            "Wrapping/unchecked arithmetic used on ledger balance/supply; use checked_add/checked_sub",
            "error",
            false,
        ));
    }

    // 10. SC10 — Hardcoded Wallet Private Key / BIP-39 Mnemonic Literal (Strictly Redacted!, CWE-798)
    let has_mnemonic = (lower.contains("mnemonic") || lower.contains("seed_phrase"))
        && raw_snip.split_whitespace().count() >= 12
        && !lower.contains("example")
        && (!lower.contains("redacted") && !lower.contains("contains("))
        && !lower.contains("fdai-ql/");
    let has_hex_privkey = (lower.contains("private_key") || lower.contains("wallet_key"))
        && raw_snip.contains("0x")
        && raw_snip
            .split("0x")
            .nth(1)
            .is_some_and(|r| r.len() >= 64 && r.as_bytes().iter().take(64).all(u8::is_ascii_hexdigit))
        && !lower.contains("example")
        && (!lower.contains("redacted") && !lower.contains("contains("));
    if has_mnemonic || has_hex_privkey {
        hits.push(LedgerSmartContractHit::new(
            "fdai-ql/sc-private-key-mnemonic-literal",
            "CWE-798",
            "SC10-KEY-MGMT",
            "Hardcoded wallet 256-bit private key or BIP-39 mnemonic phrase detected (redacted)",
            "error",
            true,
        ));
    }

    hits
}

/// Returns the OWASP Smart Contract Top 10 (SC01..SC10) coverage list (10/10).
#[must_use]
pub fn ledger_smart_contract_coverage() -> &'static [&'static str] {
    &[
        "SC01-REENTRANCY",
        "SC02-TX-ORIGIN",
        "SC03-DELEGATECALL",
        "SC04-SELFDESTRUCT",
        "SC05-RANDOMNESS",
        "SC06-SIGNER-ACCESS",
        "SC07-ECRECOVER",
        "SC08-ORACLE-TWAP",
        "SC09-ARITHMETIC",
        "SC10-KEY-CUSTODY",
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use analyzer_edb::{Language, SourceSpan, SymId};

    fn sc_node() -> EdbNode {
        EdbNode {
            id: 1,
            kind: NodeKind::CallSite,
            language: Language::Rust,
            name: SymId(0),
            qual_name: SymId(0),
            type_name: SymId(0),
            enclosing_fn: 0,
            span: SourceSpan {
                file_id: SymId(0),
                start_line: 1,
                start_col: 1,
                end_line: 1,
                end_col: 10,
            },
            code_snippet: SymId(0),
            active_guards: Vec::new(),
            sanitizer_domains: Vec::new(),
            field_key: SymId(0),
            is_route_entry: false,
            is_constant_literal: false,
            int_range: None,
            const_str: None,
        }
    }

    #[test]
    fn covers_all_10_smart_contract_ledger_rules_with_redaction_and_zero_fp_safe_twins() {
        assert_eq!(ledger_smart_contract_coverage().len(), 10);
        let fake_eth_key = concat!(
            "let wallet_key = \"0x",
            "111122223333444455556666777788889999aaaabbbbccccddddeeeeffff0000",
            "\";"
        );
        let cases = [
            ("recipient.call{value: amount}(\"\")", "fdai-ql/sc-reentrancy-external-call", false),
            ("require(tx.origin == owner)", "fdai-ql/sc-tx-origin-auth", false),
            ("target.delegatecall(payload)", "fdai-ql/sc-delegatecall-untrusted", false),
            ("selfdestruct(payable(owner))", "fdai-ql/sc-selfdestruct-or-unchecked-call", false),
            ("let winner = block.timestamp % players;", "fdai-ql/sc-weak-onchain-randomness", false),
            ("process_withdraw(ctx, skip_signer_check=true)", "fdai-ql/sc-solana-missing-signer-check", false),
            ("let signer = ecrecover(hash, v, r, s);", "fdai-ql/sc-ecrecover-malleability", false),
            ("let price = pair.getReserves();", "fdai-ql/sc-price-oracle-spot-manipulation", false),
            ("let new_balance = balance.wrapping_add(delta);", "fdai-ql/sc-unchecked-ledger-arithmetic", false),
            (fake_eth_key, "fdai-ql/sc-private-key-mnemonic-literal", true),
        ];
        for (code, expected, expect_redact) in cases {
            let n = sc_node();
            let low = code.to_ascii_lowercase();
            let compact = low.replace(' ', "");
            let hits = evaluate_ledger_smart_contract_node(&n, code, &low, &compact);
            let m = hits.iter().find(|h| h.rule_id == expected);
            assert!(m.is_some(), "expected {expected} for: {code}");
            assert_eq!(m.map(|h| h.requires_redaction), Some(expect_redact));
        }

        let safe_twins = [
            "let new_balance = balance.checked_add(delta);",
            "require(msg.sender == owner)",
            "let signer = ECDSA.recover(hash, sig);",
            "let winner = chainlink_vrf.request_random(seed);",
        ];
        for safe in safe_twins {
            let n = sc_node();
            let low = safe.to_ascii_lowercase();
            let compact = low.replace(' ', "");
            let hits = evaluate_ledger_smart_contract_node(&n, safe, &low, &compact);
            assert!(hits.is_empty(), "Safe-Twin produced FP for `{safe}`: {hits:?}");
        }
    }

    #[test]
    fn a_longer_name_that_ends_in_tx_is_not_the_transaction_origin() {
        assert!(names_tx_origin("require(tx.origin == owner)"));
        assert!(names_tx_origin("if (owner!=tx.origin)"));
        assert!(!names_tx_origin("if (ctx.origin === \"incident\")"));
        assert!(!names_tx_origin("if (request.tx.origin == x)"));
        assert!(!names_tx_origin("if (tx.original == x)"));
    }
}
