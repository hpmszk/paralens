//! The explanation object (`docs/architecture/delivery.md`): the one answer
//! REST, MCP and x402 all return.

use alloy_primitives::{Address, Bytes, B256};
use async_trait::async_trait;
use paralens_bytecode::{Analysis, Interface, Proxy};
use paralens_extract::rpc::JsonRpc;
use paralens_findings::{Basis, Capability, Family, Finding, Subject};
use serde::Serialize;

/// Chains ParaLens covers.
pub const CHAINS: [u64; 2] = [1, 8453];

/// Runtime code at the chain's finalized block, from a chain-id-checked endpoint.
#[async_trait]
pub trait LiveCode: Send + Sync {
    /// # Errors
    /// Returns a description without URLs.
    async fn finalized_code(&self, address: Address) -> Result<(u64, Bytes), String>;

    /// Runtime code at `block` (for a clone's implementation, read at the
    /// same block as the clone).
    ///
    /// # Errors
    /// Returns a description without URLs.
    async fn code_at(&self, address: Address, block: u64) -> Result<Bytes, String>;
}

/// [`LiveCode`] over JSON-RPC. Construct with [`RpcLive::connect`], which
/// refuses an endpoint that reports another chain (I10).
pub struct RpcLive {
    rpc: JsonRpc,
}

impl RpcLive {
    /// # Errors
    /// Fails when the endpoint is unreachable or reports another chain id.
    pub async fn connect(url: &str, chain_id: u64) -> Result<Self, String> {
        let rpc = JsonRpc::new(url);
        let reported = rpc.chain_id().await.map_err(|e| e.to_string())?;
        if reported != chain_id {
            return Err(format!(
                "endpoint reports chain {reported}, expected {chain_id}"
            ));
        }
        Ok(Self { rpc })
    }
}

#[async_trait]
impl LiveCode for RpcLive {
    async fn finalized_code(&self, address: Address) -> Result<(u64, Bytes), String> {
        let heads = self.rpc.heads().await.map_err(|e| e.to_string())?;
        let code = self
            .rpc
            .code_at(address, heads.finalized)
            .await
            .map_err(|e| e.to_string())?;
        Ok((heads.finalized, code))
    }

    async fn code_at(&self, address: Address, block: u64) -> Result<Bytes, String> {
        self.rpc
            .code_at(address, block)
            .await
            .map_err(|e| e.to_string())
    }
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Function {
    pub selector: String,
    /// `null` when ParaLens does not know the selector; never guessed.
    pub signature: Option<&'static str>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct CodeView {
    pub code_hash: B256,
    pub size: usize,
    pub metadata_bytes: Option<usize>,
    pub proxy: Option<Proxy>,
    pub interfaces: Vec<Interface>,
    pub functions: Vec<Function>,
    pub skeleton: String,
    /// For a clone: the implementation it runs, read at the same block.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub implementation: Option<ImplementationView>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct ImplementationView {
    pub address: Address,
    pub code: Box<CodeView>,
}

impl CodeView {
    #[must_use]
    pub fn of(a: &Analysis) -> Self {
        Self {
            code_hash: a.code_hash,
            size: a.size,
            metadata_bytes: a.metadata_len,
            proxy: a.proxy,
            interfaces: a.interfaces.clone(),
            functions: a
                .selectors
                .iter()
                .map(|s| Function {
                    selector: s.to_string(),
                    signature: paralens_bytecode::interfaces::known_signature(*s),
                })
                .collect(),
            skeleton: a.fingerprint.skeleton.as_str().to_string(),
            implementation: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ProducerSource {
    /// Read from the findings store (a served job version).
    Stored,
    /// Computed for this request from code at `as_of_block`, not stored.
    Live,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct ProducerView {
    pub job: String,
    pub version: String,
    pub source: ProducerSource,
}

#[derive(Debug, Clone, Serialize)]
pub struct Explanation {
    pub subject: Subject,
    /// The block the code was read at; `null` when no live read was made.
    /// Each finding carries its own `as_of_block`.
    pub as_of_block: Option<u64>,
    pub code: Option<CodeView>,
    pub findings: Vec<Finding>,
    pub summary: String,
    pub producers: Vec<ProducerView>,
}

fn family_phrase(f: Family) -> &'static str {
    match f {
        Family::Erc20Token => "ERC-20 token",
        Family::Erc721Collection => "ERC-721 collection",
        Family::Erc1155Collection => "ERC-1155 collection",
        Family::MinimalProxy => "EIP-1167 minimal proxy",
        Family::UpgradeableProxy => "upgradeable proxy",
        Family::DexPool => "DEX pool",
        Family::DexRouter => "DEX router",
        Family::LendingMarket => "lending market",
        Family::ZkPrivacyPool => "zero-knowledge privacy pool",
        Family::SmartWallet => "smart contract wallet",
        Family::Drainer => "possible drainer",
        Family::Honeypot => "possible honeypot",
        Family::Unknown => "unclassified contract",
        Family::TokenizedVault => "ERC-4626 tokenized vault",
        Family::Timelock => "timelock",
        Family::Governance => "on-chain governor",
        Family::PriceFeed => "price feed",
        Family::EntryPoint => "ERC-4337 entry point",
        Family::WalletModule => "smart-wallet module",
        Family::DepositForwarder => "deposit forwarder",
        Family::Escrow => "hashed-timelock escrow",
        Family::DataStore => "data store (code that is data, not a program)",
        Family::DelegatedAccount => "EIP-7702 delegated account",
    }
}

fn capability_phrase(c: Capability) -> &'static str {
    match c {
        Capability::HasOwner => "has a single owner",
        Capability::RoleAccess => "grants roles",
        Capability::Mint => "can mint new supply",
        Capability::Pause => "can be paused",
        Capability::Blocklist => "can blocklist addresses",
        Capability::Upgrade => "can replace its code",
        Capability::FlashLoan => "offers flash loans",
        Capability::Permit => "accepts approvals by signature",
        Capability::SelfDestruct => "contains SELFDESTRUCT",
        Capability::DeploysContracts => "can deploy contracts",
    }
}

/// A summary built only from the findings and the code analysis.
#[must_use]
pub fn summarize(
    findings: &[Finding],
    code: Option<&CodeView>,
    as_of_block: Option<u64>,
) -> String {
    let mut parts = Vec::new();
    for f in findings {
        let basis = match f.basis() {
            Basis::Observed => "observed in the bytecode".to_string(),
            Basis::Inferred { confidence } => format!(
                "inferred from on-chain behaviour, confidence {}% (uncalibrated unless the job says otherwise)",
                confidence.bp() / 100
            ),
        };
        parts.push(format!(
            "{} ({basis}; {}@{}, as of block {}).",
            capitalize(family_phrase(f.family())),
            f.producer().job,
            f.producer().version,
            f.as_of_block()
        ));
        if !f.capabilities().is_empty() {
            let caps: Vec<&str> = f
                .capabilities()
                .iter()
                .map(|c| capability_phrase(*c))
                .collect();
            parts.push(format!(
                "Its code {} (entry points in the code; who may call them is not checked).",
                caps.join(", ")
            ));
        }
    }
    match code {
        Some(c) if c.size == 0 => parts.push(format!(
            "No code at this address at block {}: an externally owned account, an undeployed address, or a contract that self-destructed.",
            as_of_block.unwrap_or_default()
        )),
        Some(c) if c.implementation.is_some() && !findings.is_empty() => {
            if let Some(i) = &c.implementation {
                parts.push(format!(
                    "The code is a clone: every call runs {}{}.",
                    i.address,
                    if i.code.size == 0 { ", which has no code at this block" } else { "" }
                ));
            }
        }
        Some(c) if findings.is_empty() => {
            let known = c.functions.iter().filter(|f| f.signature.is_some()).count();
            parts.push(format!(
                "Unclassified: no rule matched. Observed {} bytes of code with {} dispatcher selectors ({known} with known signatures){}.",
                c.size,
                c.functions.len(),
                if c.proxy.is_some() { ", and a proxy pattern" } else { "" }
            ));
        }
        None if findings.is_empty() => parts.push("No findings, and no code read was possible for this chain.".into()),
        _ => {}
    }
    parts.join(" ")
}

fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    c.next()
        .map(|f| f.to_uppercase().collect::<String>() + c.as_str())
        .unwrap_or_default()
}

/// Build the explanation. `stored` are the served findings for the subject.
///
/// # Errors
/// Returns the live-read error when there are no stored findings to fall back on.
pub async fn explain(
    subject: Subject,
    stored: &[Finding],
    live: Option<&dyn LiveCode>,
) -> Result<Explanation, String> {
    let mut code = None;
    let mut as_of_block = None;
    let mut analysis = None;
    let mut implementation = None;
    if let Some(live) = live {
        match live.finalized_code(subject.address).await {
            Ok((block, bytes)) => {
                let a = paralens_bytecode::analyze(&bytes);
                let mut view = CodeView::of(&a);
                // A clone runs its implementation: read that at the same block.
                if let Some(address) = a.proxy.and_then(|p| p.fixed_implementation()) {
                    if let Ok(impl_code) = live.code_at(address, block).await {
                        let ia = paralens_bytecode::analyze(&impl_code);
                        view.implementation = Some(ImplementationView {
                            address,
                            code: Box::new(CodeView::of(&ia)),
                        });
                        implementation = Some(ia);
                    }
                }
                code = Some(view);
                as_of_block = Some(block);
                analysis = Some(a);
            }
            Err(e) if stored.is_empty() => return Err(e),
            Err(_) => {}
        }
    }
    let mut producers: Vec<ProducerView> = Vec::new();
    let mut findings: Vec<Finding> = stored.to_vec();
    for f in stored {
        let p = ProducerView {
            job: f.producer().job.clone(),
            version: f.producer().version.clone(),
            source: ProducerSource::Stored,
        };
        if !producers.contains(&p) {
            producers.push(p);
        }
    }
    // The structural rules always answer: live from the code when no stored
    // rules finding covers this contract (say, one deployed before the store
    // begins, or one only the behaviour job has flagged).
    let rules_stored = stored
        .iter()
        .any(|f| f.producer().job == paralens_classify::rules::JOB);
    if !rules_stored {
        if let (Some(a), Some(block)) = (&analysis, as_of_block) {
            producers.push(ProducerView {
                job: paralens_classify::rules::JOB.into(),
                version: paralens_classify::rules::VERSION.into(),
                source: ProducerSource::Live,
            });
            if a.size > 0 {
                let live_finding = match &implementation {
                    Some(ia) => {
                        // The creator is not known from code alone (it is in
                        // the facts, which a live read does not consult).
                        paralens_classify::rules::classify_clone(subject, a, ia, None, block)
                    }
                    None => paralens_classify::rules::classify_analysis(subject, a, block),
                };
                findings.splice(0..0, live_finding);
            }
        }
    }
    Ok(Explanation {
        subject,
        as_of_block,
        summary: summarize(&findings, code.as_ref(), as_of_block),
        code,
        findings,
        producers,
    })
}
