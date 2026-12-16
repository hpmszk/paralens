//! Raw fact rows (schema version [`crate::SCHEMA_VERSION`]).

use std::collections::BTreeSet;

use alloy_primitives::{Address, Bytes, B256, U256};
use serde::{Deserialize, Serialize};

use crate::columnar::{Column, Kind, Row, RowReader, Value};
use crate::{BlockRange, Coverage, FactError};

/// The raw fact tables.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Table {
    Blocks,
    Transactions,
    Logs,
    Traces,
    Contracts,
}

impl Table {
    pub const ALL: [Table; 5] = [
        Table::Blocks,
        Table::Transactions,
        Table::Logs,
        Table::Traces,
        Table::Contracts,
    ];

    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Table::Blocks => Block::TABLE,
            Table::Transactions => Transaction::TABLE,
            Table::Logs => Log::TABLE,
            Table::Traces => Trace::TABLE,
            Table::Contracts => Contract::TABLE,
        }
    }

    #[must_use]
    pub fn columns(self) -> &'static [Column] {
        match self {
            Table::Blocks => Block::columns(),
            Table::Transactions => Transaction::columns(),
            Table::Logs => Log::columns(),
            Table::Traces => Trace::columns(),
            Table::Contracts => Contract::columns(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Block {
    pub block_number: u64,
    pub block_hash: B256,
    pub parent_hash: B256,
    pub timestamp: u64,
    pub miner: Address,
    pub gas_used: u64,
    pub gas_limit: u64,
    pub base_fee_per_gas: Option<U256>,
    pub tx_count: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Transaction {
    pub block_number: u64,
    pub block_hash: B256,
    pub tx_index: u32,
    pub tx_hash: B256,
    pub from: Address,
    pub to: Option<Address>,
    pub value: U256,
    pub input: Bytes,
    pub nonce: u64,
    pub gas_limit: u64,
    /// Effective gas price from the receipt when known.
    pub gas_price: Option<U256>,
    pub tx_type: u32,
    /// `Some(true)` for success. `None` for pre-Byzantium receipts, which
    /// carry a state root instead of a status.
    pub status: Option<bool>,
    pub gas_used: Option<u64>,
    pub contract_address: Option<Address>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Log {
    pub block_number: u64,
    pub block_hash: B256,
    pub tx_index: u32,
    pub tx_hash: B256,
    /// Position within the block.
    pub log_index: u32,
    pub address: Address,
    pub topic0: Option<B256>,
    pub topic1: Option<B256>,
    pub topic2: Option<B256>,
    pub topic3: Option<B256>,
    pub data: Bytes,
}

impl Log {
    /// Non-empty topics, in order.
    #[must_use]
    pub fn topics(&self) -> Vec<B256> {
        [self.topic0, self.topic1, self.topic2, self.topic3]
            .into_iter()
            .map_while(|t| t)
            .collect()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TraceKind {
    Call,
    Create,
    Selfdestruct,
    Reward,
}

impl TraceKind {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            TraceKind::Call => "call",
            TraceKind::Create => "create",
            TraceKind::Selfdestruct => "selfdestruct",
            TraceKind::Reward => "reward",
        }
    }

    /// Parse Parity/OpenEthereum `type` values (`suicide` is the old name).
    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "call" => Some(TraceKind::Call),
            "create" => Some(TraceKind::Create),
            "suicide" | "selfdestruct" => Some(TraceKind::Selfdestruct),
            "reward" => Some(TraceKind::Reward),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CallType {
    Call,
    Delegatecall,
    Staticcall,
    Callcode,
    Create,
    Create2,
}

impl CallType {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            CallType::Call => "call",
            CallType::Delegatecall => "delegatecall",
            CallType::Staticcall => "staticcall",
            CallType::Callcode => "callcode",
            CallType::Create => "create",
            CallType::Create2 => "create2",
        }
    }

    /// Parse the spellings used by Parity traces, Geth and cryo.
    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        match s.to_ascii_lowercase().replace('_', "").as_str() {
            "call" => Some(CallType::Call),
            "delegatecall" => Some(CallType::Delegatecall),
            "staticcall" => Some(CallType::Staticcall),
            "callcode" => Some(CallType::Callcode),
            "create" => Some(CallType::Create),
            "create2" => Some(CallType::Create2),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Trace {
    pub block_number: u64,
    pub block_hash: B256,
    /// `None` for block rewards.
    pub tx_index: Option<u32>,
    pub tx_hash: Option<B256>,
    pub trace_address: Vec<u32>,
    pub subtraces: u32,
    pub kind: TraceKind,
    pub call_type: Option<CallType>,
    pub from: Option<Address>,
    /// Callee; the created contract for creates; the refund target for selfdestructs.
    pub to: Option<Address>,
    pub value: U256,
    /// Call data, or init code for creates.
    pub input: Option<Bytes>,
    /// Return data, or runtime code for creates.
    pub output: Option<Bytes>,
    pub gas_used: Option<u64>,
    pub error: Option<String>,
}

/// A contract creation that succeeded (the create and every enclosing call
/// completed without error).
///
/// Every column is one that all trace sources report identically, so the
/// same deployment encodes the same way whichever source wrote it. Whether a
/// contract came from `CREATE` or `CREATE2` is not stored: RPC traces report it
/// only sometimes (`creationMethod`), and HyperSync and BigQuery never do.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Contract {
    pub block_number: u64,
    pub block_hash: B256,
    pub tx_index: u32,
    pub tx_hash: B256,
    /// Empty for a top-level deployment transaction.
    pub trace_address: Vec<u32>,
    pub address: Address,
    /// The transaction's sender.
    pub deployer: Address,
    /// The account that executed the create (equals `deployer` for top-level deployments).
    pub factory: Address,
    /// Runtime code at the end of the creating transaction.
    pub code: Bytes,
    /// `keccak256(code)`, always recomputed, never copied from a source.
    pub code_hash: B256,
    pub init_code_hash: Option<B256>,
}

impl Contract {
    /// Build a contract row, computing `code_hash` from `code`.
    #[must_use]
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        block_number: u64,
        block_hash: B256,
        tx_index: u32,
        tx_hash: B256,
        trace_address: Vec<u32>,
        address: Address,
        deployer: Address,
        factory: Address,
        code: Bytes,
        init_code: Option<&[u8]>,
    ) -> Self {
        Self {
            block_number,
            block_hash,
            tx_index,
            tx_hash,
            trace_address,
            address,
            deployer,
            factory,
            code_hash: alloy_primitives::keccak256(&code),
            code,
            init_code_hash: init_code.map(alloy_primitives::keccak256),
        }
    }
}

// ---- Row implementations -------------------------------------------------

use Column as C;
use Kind as K;

impl Row for Block {
    const TABLE: &'static str = "blocks";
    fn columns() -> &'static [Column] {
        const COLS: &[Column] = &[
            C::required("block_number", K::U64),
            C::required("block_hash", K::Hash),
            C::required("parent_hash", K::Hash),
            C::required("timestamp", K::U64),
            C::required("miner", K::Address),
            C::required("gas_used", K::U64),
            C::required("gas_limit", K::U64),
            C::optional("base_fee_per_gas", K::U256),
            C::required("tx_count", K::U32),
        ];
        COLS
    }
    fn values(&self) -> Vec<Value> {
        vec![
            self.block_number.into(),
            self.block_hash.into(),
            self.parent_hash.into(),
            self.timestamp.into(),
            self.miner.into(),
            self.gas_used.into(),
            self.gas_limit.into(),
            self.base_fee_per_gas.into(),
            self.tx_count.into(),
        ]
    }
    fn read(r: &RowReader<'_>) -> Result<Self, FactError> {
        Ok(Self {
            block_number: r.u64("block_number")?,
            block_hash: r.hash("block_hash")?,
            parent_hash: r.hash("parent_hash")?,
            timestamp: r.u64("timestamp")?,
            miner: r.address("miner")?,
            gas_used: r.u64("gas_used")?,
            gas_limit: r.u64("gas_limit")?,
            base_fee_per_gas: r.opt_u256("base_fee_per_gas")?,
            tx_count: r.u32("tx_count")?,
        })
    }
    fn block_number(&self) -> u64 {
        self.block_number
    }
}

impl Row for Transaction {
    const TABLE: &'static str = "transactions";
    fn columns() -> &'static [Column] {
        const COLS: &[Column] = &[
            C::required("block_number", K::U64),
            C::required("block_hash", K::Hash),
            C::required("tx_index", K::U32),
            C::required("tx_hash", K::Hash),
            C::required("from", K::Address),
            C::optional("to", K::Address),
            C::required("value", K::U256),
            C::required("input", K::Bytes),
            C::required("nonce", K::U64),
            C::required("gas_limit", K::U64),
            C::optional("gas_price", K::U256),
            C::required("tx_type", K::U32),
            C::optional("status", K::Bool),
            C::optional("gas_used", K::U64),
            C::optional("contract_address", K::Address),
        ];
        COLS
    }
    fn values(&self) -> Vec<Value> {
        vec![
            self.block_number.into(),
            self.block_hash.into(),
            self.tx_index.into(),
            self.tx_hash.into(),
            self.from.into(),
            self.to.into(),
            self.value.into(),
            self.input.clone().into(),
            self.nonce.into(),
            self.gas_limit.into(),
            self.gas_price.into(),
            self.tx_type.into(),
            self.status.into(),
            self.gas_used.into(),
            self.contract_address.into(),
        ]
    }
    fn read(r: &RowReader<'_>) -> Result<Self, FactError> {
        Ok(Self {
            block_number: r.u64("block_number")?,
            block_hash: r.hash("block_hash")?,
            tx_index: r.u32("tx_index")?,
            tx_hash: r.hash("tx_hash")?,
            from: r.address("from")?,
            to: r.opt_address("to")?,
            value: r.u256("value")?,
            input: r.bytes("input")?,
            nonce: r.u64("nonce")?,
            gas_limit: r.u64("gas_limit")?,
            gas_price: r.opt_u256("gas_price")?,
            tx_type: r.u32("tx_type")?,
            status: r.opt_bool("status")?,
            gas_used: r.opt_u64("gas_used")?,
            contract_address: r.opt_address("contract_address")?,
        })
    }
    fn block_number(&self) -> u64 {
        self.block_number
    }
}

impl Row for Log {
    const TABLE: &'static str = "logs";
    fn columns() -> &'static [Column] {
        const COLS: &[Column] = &[
            C::required("block_number", K::U64),
            C::required("block_hash", K::Hash),
            C::required("tx_index", K::U32),
            C::required("tx_hash", K::Hash),
            C::required("log_index", K::U32),
            C::required("address", K::Address),
            C::optional("topic0", K::Hash),
            C::optional("topic1", K::Hash),
            C::optional("topic2", K::Hash),
            C::optional("topic3", K::Hash),
            C::required("data", K::Bytes),
        ];
        COLS
    }
    fn values(&self) -> Vec<Value> {
        vec![
            self.block_number.into(),
            self.block_hash.into(),
            self.tx_index.into(),
            self.tx_hash.into(),
            self.log_index.into(),
            self.address.into(),
            self.topic0.into(),
            self.topic1.into(),
            self.topic2.into(),
            self.topic3.into(),
            self.data.clone().into(),
        ]
    }
    fn read(r: &RowReader<'_>) -> Result<Self, FactError> {
        Ok(Self {
            block_number: r.u64("block_number")?,
            block_hash: r.hash("block_hash")?,
            tx_index: r.u32("tx_index")?,
            tx_hash: r.hash("tx_hash")?,
            log_index: r.u32("log_index")?,
            address: r.address("address")?,
            topic0: r.opt_hash("topic0")?,
            topic1: r.opt_hash("topic1")?,
            topic2: r.opt_hash("topic2")?,
            topic3: r.opt_hash("topic3")?,
            data: r.bytes("data")?,
        })
    }
    fn block_number(&self) -> u64 {
        self.block_number
    }
}

impl Row for Trace {
    const TABLE: &'static str = "traces";
    fn columns() -> &'static [Column] {
        const COLS: &[Column] = &[
            C::required("block_number", K::U64),
            C::required("block_hash", K::Hash),
            C::optional("tx_index", K::U32),
            C::optional("tx_hash", K::Hash),
            C::required("trace_address", K::U32List),
            C::required("subtraces", K::U32),
            C::required("kind", K::Str),
            C::optional("call_type", K::Str),
            C::optional("from", K::Address),
            C::optional("to", K::Address),
            C::required("value", K::U256),
            C::optional("input", K::Bytes),
            C::optional("output", K::Bytes),
            C::optional("gas_used", K::U64),
            C::optional("error", K::Str),
        ];
        COLS
    }
    fn values(&self) -> Vec<Value> {
        vec![
            self.block_number.into(),
            self.block_hash.into(),
            self.tx_index.into(),
            self.tx_hash.into(),
            self.trace_address.clone().into(),
            self.subtraces.into(),
            self.kind.as_str().into(),
            self.call_type.map(CallType::as_str).into(),
            self.from.into(),
            self.to.into(),
            self.value.into(),
            self.input.clone().into(),
            self.output.clone().into(),
            self.gas_used.into(),
            self.error.clone().into(),
        ]
    }
    fn read(r: &RowReader<'_>) -> Result<Self, FactError> {
        let kind_text = r.str("kind")?;
        let kind = TraceKind::parse(&kind_text).ok_or_else(|| FactError::Column {
            column: "kind".into(),
            reason: format!("unknown trace kind {kind_text:?}"),
        })?;
        Ok(Self {
            block_number: r.u64("block_number")?,
            block_hash: r.hash("block_hash")?,
            tx_index: r.opt_u32("tx_index")?,
            tx_hash: r.opt_hash("tx_hash")?,
            trace_address: r.u32_list("trace_address")?,
            subtraces: r.u32("subtraces")?,
            kind,
            call_type: r.opt_str("call_type")?.as_deref().and_then(CallType::parse),
            from: r.opt_address("from")?,
            to: r.opt_address("to")?,
            value: r.u256("value")?,
            input: r.opt_bytes("input")?,
            output: r.opt_bytes("output")?,
            gas_used: r.opt_u64("gas_used")?,
            error: r.opt_str("error")?,
        })
    }
    fn block_number(&self) -> u64 {
        self.block_number
    }
}

impl Row for Contract {
    const TABLE: &'static str = "contracts";
    fn columns() -> &'static [Column] {
        const COLS: &[Column] = &[
            C::required("block_number", K::U64),
            C::required("block_hash", K::Hash),
            C::required("tx_index", K::U32),
            C::required("tx_hash", K::Hash),
            C::required("trace_address", K::U32List),
            C::required("address", K::Address),
            C::required("deployer", K::Address),
            C::required("factory", K::Address),
            C::required("code", K::Bytes),
            C::required("code_hash", K::Hash),
            C::optional("init_code_hash", K::Hash),
        ];
        COLS
    }
    fn values(&self) -> Vec<Value> {
        vec![
            self.block_number.into(),
            self.block_hash.into(),
            self.tx_index.into(),
            self.tx_hash.into(),
            self.trace_address.clone().into(),
            self.address.into(),
            self.deployer.into(),
            self.factory.into(),
            self.code.clone().into(),
            self.code_hash.into(),
            self.init_code_hash.into(),
        ]
    }
    fn read(r: &RowReader<'_>) -> Result<Self, FactError> {
        Ok(Self {
            block_number: r.u64("block_number")?,
            block_hash: r.hash("block_hash")?,
            tx_index: r.u32("tx_index")?,
            tx_hash: r.hash("tx_hash")?,
            trace_address: r.u32_list("trace_address")?,
            address: r.address("address")?,
            deployer: r.address("deployer")?,
            factory: r.address("factory")?,
            code: r.bytes("code")?,
            code_hash: r.hash("code_hash")?,
            init_code_hash: r.opt_hash("init_code_hash")?,
        })
    }
    fn block_number(&self) -> u64 {
        self.block_number
    }
}

/// All facts a source returned for one block range.
///
/// `tables` lists the tables the source filled. A table not listed is not
/// written, so a source that only knows deployments (BigQuery) never writes
/// an empty `blocks` partition that would look complete.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct FactBatch {
    pub range: Option<BlockRange>,
    pub tables: BTreeSet<Table>,
    pub coverage: Coverage,
    pub blocks: Vec<Block>,
    pub transactions: Vec<Transaction>,
    pub logs: Vec<Log>,
    pub traces: Vec<Trace>,
    pub contracts: Vec<Contract>,
}

impl FactBatch {
    /// An empty batch for `range` that will fill `tables`.
    #[must_use]
    pub fn new(range: BlockRange, tables: &[Table], coverage: Coverage) -> Self {
        Self {
            range: Some(range),
            tables: tables.iter().copied().collect(),
            coverage,
            ..Self::default()
        }
    }

    /// Sort every table by its key, so equal facts always encode identically.
    pub fn normalize(&mut self) {
        self.blocks.sort_by_key(|b| b.block_number);
        self.transactions
            .sort_by_key(|t| (t.block_number, t.tx_index));
        self.logs.sort_by_key(|l| (l.block_number, l.log_index));
        self.traces.sort_by(|a, b| {
            (a.block_number, a.tx_index, &a.trace_address).cmp(&(
                b.block_number,
                b.tx_index,
                &b.trace_address,
            ))
        });
        self.contracts.sort_by(|a, b| {
            (a.block_number, a.tx_index, &a.trace_address).cmp(&(
                b.block_number,
                b.tx_index,
                &b.trace_address,
            ))
        });
    }

    /// Append another batch (adjacent range, same tables and coverage).
    ///
    /// # Panics
    /// Panics if the ranges are not adjacent or the tables differ.
    pub fn extend(&mut self, other: FactBatch) {
        assert_eq!(
            self.tables, other.tables,
            "merging batches of different tables"
        );
        self.range = match (self.range, other.range) {
            (Some(a), Some(b)) => {
                assert_eq!(a.end, b.start, "merging non-adjacent batches");
                Some(BlockRange::new(a.start, b.end))
            }
            (a, b) => a.or(b),
        };
        self.coverage.traces &= other.coverage.traces;
        self.blocks.extend(other.blocks);
        self.transactions.extend(other.transactions);
        self.logs.extend(other.logs);
        self.traces.extend(other.traces);
        self.contracts.extend(other.contracts);
    }

    /// The rows of this batch inside `range`.
    #[must_use]
    pub fn slice(&self, range: BlockRange) -> FactBatch {
        let keep = |n: u64| range.contains(n);
        FactBatch {
            range: Some(range),
            tables: self.tables.clone(),
            coverage: self.coverage,
            blocks: self
                .blocks
                .iter()
                .filter(|r| keep(r.block_number))
                .cloned()
                .collect(),
            transactions: self
                .transactions
                .iter()
                .filter(|r| keep(r.block_number))
                .cloned()
                .collect(),
            logs: self
                .logs
                .iter()
                .filter(|r| keep(r.block_number))
                .cloned()
                .collect(),
            traces: self
                .traces
                .iter()
                .filter(|r| keep(r.block_number))
                .cloned()
                .collect(),
            contracts: self
                .contracts
                .iter()
                .filter(|r| keep(r.block_number))
                .cloned()
                .collect(),
        }
    }
}
