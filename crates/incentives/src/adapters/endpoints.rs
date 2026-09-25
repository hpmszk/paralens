//! Which RPC endpoint serves which chain.
//!
//! A campaign states the chain it computes on, so nothing downstream should
//! need to be *told* which endpoint to dial — it should be able to look it up.
//! Before this existed, running a Base campaign meant repointing `ETH_RPC_URL`
//! by hand, and forgetting to is exactly how a Base campaign came to be
//! measured against Ethereum (invariant I10).
//!
//! Resolution is by chain id, with a generic form so a new chain is
//! configuration rather than a recompile:
//!
//! ```text
//!   PARALENS_RPC_URL_<chain_id>     generic, wins over everything
//!   ETH_RPC_URL  / QUICKNODE_RPC_URL           chain 1
//!   BASE_RPC_URL / QUICKNODE_RPC_URL_BASE      chain 8453
//! ```
//!
//! Finding a URL is not the same as it being correct: the named variables are a
//! convention and nothing stops `BASE_RPC_URL` holding a mainnet endpoint. The
//! value returned here is still subject to [`crate::adapters::rpc::RpcClient::verify_chain`],
//! which asks the node itself.

/// Environment variables consulted for a chain, in precedence order.
///
/// The generic `PARALENS_RPC_URL_<id>` form comes first everywhere, so a chain
/// with a legacy alias can always be overridden without touching the alias.
#[must_use]
pub fn env_vars_for_chain(chain_id: u64) -> Vec<String> {
    let mut names = vec![format!("PARALENS_RPC_URL_{chain_id}")];
    match chain_id {
        1 => names.extend(["ETH_RPC_URL".into(), "QUICKNODE_RPC_URL".into()]),
        8453 => names.extend(["BASE_RPC_URL".into(), "QUICKNODE_RPC_URL_BASE".into()]),
        42161 => names.push("ARBITRUM_RPC_URL".into()),
        10 => names.push("OPTIMISM_RPC_URL".into()),
        _ => {}
    }
    names
}

/// The configured endpoint for `chain_id`, if any.
///
/// Returns the first non-empty variable in precedence order. An empty value is
/// treated as unset so `ETH_RPC_URL=` disables chain reads without unsetting it.
#[must_use]
pub fn rpc_url_for_chain(chain_id: u64) -> Option<String> {
    env_vars_for_chain(chain_id).into_iter().find_map(|name| {
        std::env::var(&name)
            .ok()
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
    })
}

/// A human-readable list of what to set for a chain that has no endpoint.
///
/// Returned in an error rather than a bare "no RPC configured", because the
/// caller's next question is always "set what?".
#[must_use]
pub fn configuration_hint(chain_id: u64) -> String {
    let names = env_vars_for_chain(chain_id);
    format!(
        "set one of {} to an endpoint serving chain {chain_id}",
        names.join(", ")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Env is process-global; these tests set overlapping variables and must
    /// not interleave.
    static GUARD: std::sync::Mutex<()> = std::sync::Mutex::new(());

    struct EnvVar(&'static str);
    impl EnvVar {
        fn set(name: &'static str, value: &str) -> Self {
            std::env::set_var(name, value);
            Self(name)
        }
    }
    impl Drop for EnvVar {
        fn drop(&mut self) {
            std::env::remove_var(self.0);
        }
    }

    #[test]
    fn each_known_chain_has_its_own_variable() {
        // The point of the module: chain 1 and chain 8453 must never resolve to
        // the same endpoint by default.
        assert!(env_vars_for_chain(1).contains(&"ETH_RPC_URL".to_string()));
        assert!(env_vars_for_chain(8453).contains(&"BASE_RPC_URL".to_string()));
        assert!(!env_vars_for_chain(8453).contains(&"ETH_RPC_URL".to_string()));
        assert!(!env_vars_for_chain(1).contains(&"BASE_RPC_URL".to_string()));
    }

    #[test]
    fn an_unknown_chain_still_has_a_generic_variable() {
        // Adding a chain is configuration, not a recompile.
        assert_eq!(env_vars_for_chain(7777), vec!["PARALENS_RPC_URL_7777"]);
    }

    #[test]
    fn the_generic_form_outranks_the_named_alias() {
        let _guard = GUARD.lock().unwrap_or_else(|e| e.into_inner());
        let _named = EnvVar::set("ETH_RPC_URL", "https://named.example");
        let _generic = EnvVar::set("PARALENS_RPC_URL_1", "https://generic.example");
        assert_eq!(
            rpc_url_for_chain(1).as_deref(),
            Some("https://generic.example")
        );
    }

    #[test]
    fn an_empty_value_reads_as_unset() {
        // `ETH_RPC_URL=` is how a run is asked to skip chain reads entirely;
        // treating it as a URL would produce a transport error instead.
        let _guard = GUARD.lock().unwrap_or_else(|e| e.into_inner());
        let _empty = EnvVar::set("PARALENS_RPC_URL_4242", "   ");
        assert_eq!(rpc_url_for_chain(4242), None);
    }

    #[test]
    fn the_hint_names_every_variable_that_would_work() {
        let hint = configuration_hint(8453);
        assert!(hint.contains("BASE_RPC_URL"), "{hint}");
        assert!(hint.contains("PARALENS_RPC_URL_8453"), "{hint}");
        assert!(hint.contains("8453"), "{hint}");
    }
}
