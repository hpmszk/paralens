//! Ordered L5 rule groups.
//!
//! Only `control::early_rules()` is wired into `default_rule_set()`; the rest of
//! the ordered rule set is declared inline in `registry.rs`. The former
//! `bridge`/`nft`/`defi`/`transfer`/`utility` group builders were unreachable
//! and were removed in the TIE strip (Phase A6).

pub(crate) mod control;
