//! Feature tables, rebuilt from facts and decoded facts, one partition at a time.
//!
//! - `contract_activity`: per called or approved address, per partition.
//! - `address_activity`: per sending or funded address, per partition.
//! - `approved_pulls`: token transfers that moved an approver's tokens in a
//!   transaction the approver did not send, called on the approved spender.
//!   This is the footprint of a drainer, and also of relayed and
//!   meta-transaction flows, so it is a feature for jobs to weigh, not a verdict.
//!
//! All three are pure functions of one partition. Approvals given before the
//! partition starts are not visible to it, so pulls that rely on them are not
//! counted (this undercounts, it never invents a pull).

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use alloy_primitives::{Address, B256, U256};
use paralens_decode::{Approval, ApprovalKind, Standard, TokenTransfer};
use paralens_facts::store::{WriteMeta, WriteOutcome};
use paralens_facts::{
    BlockRange, Column, Contract, Dataset, FactError, FactStore, Kind, Row, RowReader, Trace,
    TraceKind, Transaction, Value,
};

/// Bump on any change to feature output.
pub const FEATURES_VERSION: &str = "1";

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ContractActivity {
    pub address: Address,
    pub first_block: u64,
    pub last_block: u64,
    /// Transactions sent directly to this address.
    pub calls_in: u64,
    pub unique_callers: u64,
    /// Granting approvals naming this address as spender.
    pub approvals_received: u64,
    pub approvers: u64,
    pub approved_pulls: u64,
    pub pulled_approvers: u64,
    pub pull_recipients: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AddressActivity {
    pub address: Address,
    pub first_block: u64,
    pub txs_sent: u64,
    pub contracts_deployed: u64,
    /// Sender of the first value transfer to this address in the partition.
    pub first_funder: Option<Address>,
    pub first_funding_tx: Option<B256>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApprovedPull {
    pub block_number: u64,
    pub tx_hash: B256,
    pub tx_index: u32,
    pub log_index: u32,
    pub batch_index: u32,
    /// The approved address the transaction called.
    pub spender: Address,
    pub token: Address,
    pub standard: Standard,
    /// The approver whose tokens moved.
    pub approver: Address,
    pub recipient: Address,
    /// Sender of the transaction (not the approver).
    pub caller: Address,
    pub amount: U256,
}

/// All features of one partition.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Features {
    pub contracts: Vec<ContractActivity>,
    pub addresses: Vec<AddressActivity>,
    pub pulls: Vec<ApprovedPull>,
}

/// Compute a partition's features.
#[must_use]
pub fn compute(
    transactions: &[Transaction],
    traces: &[Trace],
    contracts: &[Contract],
    transfers: &[TokenTransfer],
    approvals: &[Approval],
) -> Features {
    let txs: BTreeMap<(u64, u32), &Transaction> = transactions
        .iter()
        .map(|t| ((t.block_number, t.tx_index), t))
        .collect();

    // Approved pulls: replay approvals and transfers in log order.
    #[derive(Clone, Copy)]
    enum Ev<'a> {
        Approval(&'a Approval),
        Transfer(&'a TokenTransfer),
    }
    let mut events: Vec<((u64, u32, u32), Ev<'_>)> = approvals
        .iter()
        .map(|a| ((a.block_number, a.log_index, 0), Ev::Approval(a)))
        .chain(transfers.iter().map(|t| {
            (
                (t.block_number, t.log_index, t.batch_index),
                Ev::Transfer(t),
            )
        }))
        .collect();
    events.sort_by_key(|(k, _)| *k);
    let mut granted: BTreeSet<(Address, Address, Address)> = BTreeSet::new(); // (token, owner, spender)
    let mut pulls = Vec::new();
    for (_, ev) in events {
        match ev {
            Ev::Approval(a) => {
                let key = (a.token, a.owner, a.spender);
                if a.grants() {
                    granted.insert(key);
                } else if a.kind != ApprovalKind::Erc721 {
                    granted.remove(&key);
                }
            }
            Ev::Transfer(t) => {
                let Some(tx) = txs.get(&(t.block_number, t.tx_index)) else {
                    continue;
                };
                let Some(spender) = tx.to else { continue };
                if granted.contains(&(t.token, t.from, spender))
                    && tx.from != t.from
                    && t.to != t.from
                    && t.to != spender
                {
                    pulls.push(ApprovedPull {
                        block_number: t.block_number,
                        tx_hash: t.tx_hash,
                        tx_index: t.tx_index,
                        log_index: t.log_index,
                        batch_index: t.batch_index,
                        spender,
                        token: t.token,
                        standard: t.standard,
                        approver: t.from,
                        recipient: t.to,
                        caller: tx.from,
                        amount: t.amount,
                    });
                }
            }
        }
    }

    // Contract activity.
    #[derive(Default)]
    struct Acc {
        first: u64,
        last: u64,
        calls: u64,
        callers: BTreeSet<Address>,
        approvals: u64,
        approvers: BTreeSet<Address>,
        pulls: u64,
        pulled: BTreeSet<Address>,
        recipients: BTreeSet<Address>,
    }
    let mut acc: BTreeMap<Address, Acc> = BTreeMap::new();
    fn touch(acc: &mut BTreeMap<Address, Acc>, a: Address, block: u64) -> &mut Acc {
        let e = acc.entry(a).or_insert_with(|| Acc {
            first: block,
            last: block,
            ..Acc::default()
        });
        e.first = e.first.min(block);
        e.last = e.last.max(block);
        e
    }
    for tx in transactions {
        if let Some(to) = tx.to {
            let e = touch(&mut acc, to, tx.block_number);
            e.calls += 1;
            e.callers.insert(tx.from);
        }
    }
    for a in approvals.iter().filter(|a| a.grants()) {
        let e = touch(&mut acc, a.spender, a.block_number);
        e.approvals += 1;
        e.approvers.insert(a.owner);
    }
    for p in &pulls {
        let e = touch(&mut acc, p.spender, p.block_number);
        e.pulls += 1;
        e.pulled.insert(p.approver);
        e.recipients.insert(p.recipient);
    }
    let contracts_out = acc
        .into_iter()
        .map(|(address, a)| ContractActivity {
            address,
            first_block: a.first,
            last_block: a.last,
            calls_in: a.calls,
            unique_callers: a.callers.len() as u64,
            approvals_received: a.approvals,
            approvers: a.approvers.len() as u64,
            approved_pulls: a.pulls,
            pulled_approvers: a.pulled.len() as u64,
            pull_recipients: a.recipients.len() as u64,
        })
        .collect();

    // Address activity.
    let mut addr: BTreeMap<Address, AddressActivity> = BTreeMap::new();
    fn at(
        addr: &mut BTreeMap<Address, AddressActivity>,
        a: Address,
        block: u64,
    ) -> &mut AddressActivity {
        let e = addr.entry(a).or_insert_with(|| AddressActivity {
            address: a,
            first_block: block,
            ..AddressActivity::default()
        });
        e.first_block = e.first_block.min(block);
        e
    }
    let mut funding: Vec<(u64, u32, Vec<u32>, Address, Address, B256)> = Vec::new();
    for tx in transactions {
        at(&mut addr, tx.from, tx.block_number).txs_sent += 1;
        if let (Some(to), true) = (tx.to, tx.value > U256::ZERO && tx.status != Some(false)) {
            funding.push((
                tx.block_number,
                tx.tx_index,
                Vec::new(),
                tx.from,
                to,
                tx.tx_hash,
            ));
        }
    }
    for t in traces {
        // Internal value transfers (the root frame duplicates the transaction).
        if t.kind == TraceKind::Call
            && !t.trace_address.is_empty()
            && t.value > U256::ZERO
            && t.error.is_none()
        {
            if let (Some(from), Some(to), Some(i), Some(h)) = (t.from, t.to, t.tx_index, t.tx_hash)
            {
                funding.push((t.block_number, i, t.trace_address.clone(), from, to, h));
            }
        }
    }
    funding.sort();
    for (block, _, _, from, to, hash) in funding {
        let e = at(&mut addr, to, block);
        if e.first_funder.is_none() {
            e.first_funder = Some(from);
            e.first_funding_tx = Some(hash);
        }
    }
    for c in contracts {
        at(&mut addr, c.deployer, c.block_number).contracts_deployed += 1;
    }
    Features {
        contracts: contracts_out,
        addresses: addr.into_values().collect(),
        pulls,
    }
}

// ---- storage ------------------------------------------------------------------

use Column as C;
use Kind as K;

impl Row for ContractActivity {
    const TABLE: &'static str = "contract_activity";
    fn columns() -> &'static [Column] {
        const COLS: &[Column] = &[
            C::required("address", K::Address),
            C::required("first_block", K::U64),
            C::required("last_block", K::U64),
            C::required("calls_in", K::U64),
            C::required("unique_callers", K::U64),
            C::required("approvals_received", K::U64),
            C::required("approvers", K::U64),
            C::required("approved_pulls", K::U64),
            C::required("pulled_approvers", K::U64),
            C::required("pull_recipients", K::U64),
        ];
        COLS
    }
    fn values(&self) -> Vec<Value> {
        vec![
            self.address.into(),
            self.first_block.into(),
            self.last_block.into(),
            self.calls_in.into(),
            self.unique_callers.into(),
            self.approvals_received.into(),
            self.approvers.into(),
            self.approved_pulls.into(),
            self.pulled_approvers.into(),
            self.pull_recipients.into(),
        ]
    }
    fn read(r: &RowReader<'_>) -> Result<Self, FactError> {
        Ok(Self {
            address: r.address("address")?,
            first_block: r.u64("first_block")?,
            last_block: r.u64("last_block")?,
            calls_in: r.u64("calls_in")?,
            unique_callers: r.u64("unique_callers")?,
            approvals_received: r.u64("approvals_received")?,
            approvers: r.u64("approvers")?,
            approved_pulls: r.u64("approved_pulls")?,
            pulled_approvers: r.u64("pulled_approvers")?,
            pull_recipients: r.u64("pull_recipients")?,
        })
    }
    fn block_number(&self) -> u64 {
        self.first_block
    }
}

impl Row for AddressActivity {
    const TABLE: &'static str = "address_activity";
    fn columns() -> &'static [Column] {
        const COLS: &[Column] = &[
            C::required("address", K::Address),
            C::required("first_block", K::U64),
            C::required("txs_sent", K::U64),
            C::required("contracts_deployed", K::U64),
            C::optional("first_funder", K::Address),
            C::optional("first_funding_tx", K::Hash),
        ];
        COLS
    }
    fn values(&self) -> Vec<Value> {
        vec![
            self.address.into(),
            self.first_block.into(),
            self.txs_sent.into(),
            self.contracts_deployed.into(),
            self.first_funder.into(),
            self.first_funding_tx.into(),
        ]
    }
    fn read(r: &RowReader<'_>) -> Result<Self, FactError> {
        Ok(Self {
            address: r.address("address")?,
            first_block: r.u64("first_block")?,
            txs_sent: r.u64("txs_sent")?,
            contracts_deployed: r.u64("contracts_deployed")?,
            first_funder: r.opt_address("first_funder")?,
            first_funding_tx: r.opt_hash("first_funding_tx")?,
        })
    }
    fn block_number(&self) -> u64 {
        self.first_block
    }
}

impl Row for ApprovedPull {
    const TABLE: &'static str = "approved_pulls";
    fn columns() -> &'static [Column] {
        const COLS: &[Column] = &[
            C::required("block_number", K::U64),
            C::required("tx_hash", K::Hash),
            C::required("tx_index", K::U32),
            C::required("log_index", K::U32),
            C::required("batch_index", K::U32),
            C::required("spender", K::Address),
            C::required("token", K::Address),
            C::required("standard", K::Str),
            C::required("approver", K::Address),
            C::required("recipient", K::Address),
            C::required("caller", K::Address),
            C::required("amount", K::U256),
        ];
        COLS
    }
    fn values(&self) -> Vec<Value> {
        vec![
            self.block_number.into(),
            self.tx_hash.into(),
            self.tx_index.into(),
            self.log_index.into(),
            self.batch_index.into(),
            self.spender.into(),
            self.token.into(),
            self.standard.as_str().into(),
            self.approver.into(),
            self.recipient.into(),
            self.caller.into(),
            self.amount.into(),
        ]
    }
    fn read(r: &RowReader<'_>) -> Result<Self, FactError> {
        let standard = match r.str("standard")?.as_str() {
            "erc20" => Standard::Erc20,
            "erc721" => Standard::Erc721,
            "erc1155" => Standard::Erc1155,
            other => {
                return Err(FactError::Column {
                    column: "standard".into(),
                    reason: format!("unknown standard {other:?}"),
                })
            }
        };
        Ok(Self {
            block_number: r.u64("block_number")?,
            tx_hash: r.hash("tx_hash")?,
            tx_index: r.u32("tx_index")?,
            log_index: r.u32("log_index")?,
            batch_index: r.u32("batch_index")?,
            spender: r.address("spender")?,
            token: r.address("token")?,
            standard,
            approver: r.address("approver")?,
            recipient: r.address("recipient")?,
            caller: r.address("caller")?,
            amount: r.u256("amount")?,
        })
    }
    fn block_number(&self) -> u64 {
        self.block_number
    }
}

/// The features dataset of one chain at the current version.
#[must_use]
pub fn dataset(root: &Path, chain_id: u64) -> Dataset {
    Dataset::new(
        root.join("features")
            .join(chain_id.to_string())
            .join(format!("v{FEATURES_VERSION}")),
    )
}

/// Build and write the features of one partition. Needs the partition's facts
/// and its decoded tables (`paralens decode`).
///
/// # Errors
/// Returns store errors, including a missing input partition.
pub fn build_partition(
    facts: &FactStore,
    root: &Path,
    range: BlockRange,
) -> Result<(Features, Vec<WriteOutcome>), FactError> {
    let decoded = paralens_decode::dataset(root, facts.chain_id());
    let transactions: Vec<Transaction> = facts.dataset().read(range)?;
    let contracts: Vec<Contract> = facts.dataset().read(range)?;
    let traces_manifest = facts.dataset().manifest("traces", range)?;
    let traces: Vec<Trace> = if traces_manifest.is_some() {
        facts.dataset().read(range)?
    } else {
        Vec::new()
    };
    let transfers: Vec<TokenTransfer> = decoded.read(range)?;
    let approvals: Vec<Approval> = decoded.read(range)?;
    let features = compute(&transactions, &traces, &contracts, &transfers, &approvals);

    let mut meta = WriteMeta {
        chain_id: facts.chain_id(),
        source: format!("features@{FEATURES_VERSION}"),
        coverage: traces_manifest.map(|m| m.coverage).unwrap_or_default(),
        ..WriteMeta::default()
    };
    for (name, ds) in [
        ("transactions", facts.dataset()),
        ("contracts", facts.dataset()),
    ] {
        if let Some(m) = ds.manifest(name, range)? {
            meta.inputs.insert(name.into(), m.content_id);
        }
    }
    if let Some(m) = facts.dataset().manifest("traces", range)? {
        meta.inputs.insert("traces".into(), m.content_id);
    }
    for name in ["token_transfers", "approvals"] {
        if let Some(m) = decoded.manifest(name, range)? {
            meta.inputs.insert(name.into(), m.content_id);
        }
    }
    let ds = dataset(root, facts.chain_id());
    let outcomes = vec![
        ds.write(range, &features.contracts, &meta)?,
        ds.write(range, &features.addresses, &meta)?,
        ds.write(range, &features.pulls, &meta)?,
    ];
    Ok((features, outcomes))
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloy_primitives::Bytes;

    fn tx(i: u32, from: u8, to: u8, value: u64) -> Transaction {
        Transaction {
            block_number: 1,
            block_hash: B256::ZERO,
            tx_index: i,
            tx_hash: B256::with_last_byte(u8::try_from(i).unwrap()),
            from: Address::repeat_byte(from),
            to: Some(Address::repeat_byte(to)),
            value: U256::from(value),
            input: Bytes::new(),
            nonce: 0,
            gas_limit: 0,
            gas_price: None,
            tx_type: 2,
            status: Some(true),
            gas_used: None,
            contract_address: None,
        }
    }

    fn approval(i: u32, log: u32, owner: u8, spender: u8, amount: u64) -> Approval {
        Approval {
            block_number: 1,
            tx_hash: B256::with_last_byte(u8::try_from(i).unwrap()),
            tx_index: i,
            log_index: log,
            kind: ApprovalKind::Erc20,
            token: Address::repeat_byte(0x70),
            owner: Address::repeat_byte(owner),
            spender: Address::repeat_byte(spender),
            amount: Some(U256::from(amount)),
            token_id: None,
            approved: None,
        }
    }

    fn transfer(i: u32, log: u32, from: u8, to: u8) -> TokenTransfer {
        TokenTransfer {
            block_number: 1,
            tx_hash: B256::with_last_byte(u8::try_from(i).unwrap()),
            tx_index: i,
            log_index: log,
            batch_index: 0,
            standard: Standard::Erc20,
            token: Address::repeat_byte(0x70),
            operator: None,
            from: Address::repeat_byte(from),
            to: Address::repeat_byte(to),
            token_id: None,
            amount: U256::from(10),
        }
    }

    #[test]
    fn pulls_need_an_approval_a_third_party_caller_and_a_new_recipient() {
        // 0xa1 approves spender 0x5c, then 0xee (not 0xa1) calls 0x5c, which
        // moves 0xa1's tokens to 0xd0: a pull.
        // 0xa2 approves 0x5c and then calls 0x5c itself (a swap): not a pull.
        // 0xa3 never approved: its transfer through 0x5c is not a pull.
        // 0xa4 approves then revokes before the transfer: not a pull.
        let txs = vec![
            tx(0, 0xa1, 0x70, 0),
            tx(1, 0xee, 0x5c, 0),
            tx(2, 0xa2, 0x70, 0),
            tx(3, 0xa2, 0x5c, 0),
            tx(4, 0xee, 0x5c, 0),
            tx(5, 0xa4, 0x70, 0),
            tx(6, 0xa4, 0x70, 0),
            tx(7, 0xee, 0x5c, 5),
        ];
        let approvals = vec![
            approval(0, 0, 0xa1, 0x5c, 100),
            approval(2, 2, 0xa2, 0x5c, 100),
            approval(5, 5, 0xa4, 0x5c, 100),
            approval(6, 6, 0xa4, 0x5c, 0),
        ];
        let transfers = vec![
            transfer(1, 1, 0xa1, 0xd0),
            transfer(3, 3, 0xa2, 0xd0),
            transfer(4, 4, 0xa3, 0xd0),
            transfer(7, 7, 0xa4, 0xd0),
        ];
        let f = compute(&txs, &[], &[], &transfers, &approvals);
        assert_eq!(f.pulls.len(), 1);
        assert_eq!(f.pulls[0].approver, Address::repeat_byte(0xa1));
        assert_eq!(f.pulls[0].caller, Address::repeat_byte(0xee));
        let spender = f
            .contracts
            .iter()
            .find(|c| c.address == Address::repeat_byte(0x5c))
            .unwrap();
        assert_eq!(spender.calls_in, 4);
        assert_eq!(spender.unique_callers, 2);
        assert_eq!(spender.approvals_received, 3, "a revocation is not a grant");
        assert_eq!(spender.approved_pulls, 1);
        assert_eq!(spender.pulled_approvers, 1);
        let funded = f
            .addresses
            .iter()
            .find(|a| a.address == Address::repeat_byte(0x5c))
            .unwrap();
        assert_eq!(funded.first_funder, Some(Address::repeat_byte(0xee)));
    }

    #[test]
    fn feature_rows_round_trip() {
        let f = compute(&[tx(0, 1, 2, 3)], &[], &[], &[], &[]);
        let bytes = paralens_facts::columnar::to_parquet(&f.addresses).unwrap();
        let back: Vec<AddressActivity> = paralens_facts::columnar::from_parquet(bytes).unwrap();
        assert_eq!(back, f.addresses);
    }
}
