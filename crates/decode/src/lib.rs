//! Decoded facts: token transfers, approvals and proxy upgrades, from logs.
//!
//! Pure functions of the `logs` table. Event topics are computed from their
//! canonical signatures. A log whose topic matches but whose shape does not
//! (wrong topic count, wrong data length, a non-address topic) is counted in
//! [`Decoded::skipped`] and never guessed at.

use std::collections::BTreeMap;
use std::path::Path;

use alloy_primitives::{keccak256, Address, B256, U256};
use paralens_facts::columnar::rows_content_id;
use paralens_facts::store::{WriteMeta, WriteOutcome};
use paralens_facts::{BlockRange, Column, Dataset, FactError, Kind, Log, Row, RowReader, Value};

/// Bump on any change to decoding output.
pub const DECODER_VERSION: &str = "1";

/// `keccak256` of an event signature.
#[must_use]
pub fn topic(signature: &str) -> B256 {
    keccak256(signature.as_bytes())
}

pub const TRANSFER: &str = "Transfer(address,address,uint256)";
pub const APPROVAL: &str = "Approval(address,address,uint256)";
pub const APPROVAL_FOR_ALL: &str = "ApprovalForAll(address,address,bool)";
pub const TRANSFER_SINGLE: &str = "TransferSingle(address,address,address,uint256,uint256)";
pub const TRANSFER_BATCH: &str = "TransferBatch(address,address,address,uint256[],uint256[])";
pub const UPGRADED: &str = "Upgraded(address)";
pub const BEACON_UPGRADED: &str = "BeaconUpgraded(address)";
pub const ADMIN_CHANGED: &str = "AdminChanged(address,address)";

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Standard {
    Erc20,
    Erc721,
    Erc1155,
}

impl Standard {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Standard::Erc20 => "erc20",
            Standard::Erc721 => "erc721",
            Standard::Erc1155 => "erc1155",
        }
    }

    fn parse(s: &str) -> Result<Self, FactError> {
        match s {
            "erc20" => Ok(Standard::Erc20),
            "erc721" => Ok(Standard::Erc721),
            "erc1155" => Ok(Standard::Erc1155),
            _ => Err(FactError::Column {
                column: "standard".into(),
                reason: format!("unknown standard {s:?}"),
            }),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TokenTransfer {
    pub block_number: u64,
    pub tx_hash: B256,
    pub tx_index: u32,
    pub log_index: u32,
    /// Position within a `TransferBatch`; 0 otherwise.
    pub batch_index: u32,
    pub standard: Standard,
    pub token: Address,
    pub operator: Option<Address>,
    pub from: Address,
    pub to: Address,
    pub token_id: Option<U256>,
    /// Amount moved; 1 for ERC-721.
    pub amount: U256,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ApprovalKind {
    /// ERC-20 allowance (`amount`).
    Erc20,
    /// ERC-721 single-token approval (`token_id`).
    Erc721,
    /// `ApprovalForAll` (ERC-721 and ERC-1155), `approved` true or false.
    ForAll,
}

impl ApprovalKind {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            ApprovalKind::Erc20 => "erc20",
            ApprovalKind::Erc721 => "erc721",
            ApprovalKind::ForAll => "for_all",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Approval {
    pub block_number: u64,
    pub tx_hash: B256,
    pub tx_index: u32,
    pub log_index: u32,
    pub kind: ApprovalKind,
    pub token: Address,
    pub owner: Address,
    pub spender: Address,
    pub amount: Option<U256>,
    pub token_id: Option<U256>,
    pub approved: Option<bool>,
}

impl Approval {
    /// Does this approval grant the spender anything?
    #[must_use]
    pub fn grants(&self) -> bool {
        match self.kind {
            ApprovalKind::Erc20 => self.amount.is_some_and(|a| !a.is_zero()),
            ApprovalKind::Erc721 => self.spender != Address::ZERO,
            ApprovalKind::ForAll => self.approved == Some(true),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum UpgradeKind {
    Implementation,
    Beacon,
    Admin,
}

impl UpgradeKind {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            UpgradeKind::Implementation => "implementation",
            UpgradeKind::Beacon => "beacon",
            UpgradeKind::Admin => "admin",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProxyUpgrade {
    pub block_number: u64,
    pub tx_hash: B256,
    pub tx_index: u32,
    pub log_index: u32,
    pub proxy: Address,
    pub kind: UpgradeKind,
    pub new_target: Address,
}

/// Everything decoded from one set of logs.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Decoded {
    pub transfers: Vec<TokenTransfer>,
    pub approvals: Vec<Approval>,
    pub upgrades: Vec<ProxyUpgrade>,
    /// Logs whose topic matched an event but whose shape did not, by reason.
    pub skipped: BTreeMap<&'static str, u64>,
}

/// An address in a 32-byte word, which must be left-padded with zeros.
fn word_address(w: &[u8]) -> Option<Address> {
    (w.len() == 32 && w[..12].iter().all(|b| *b == 0)).then(|| Address::from_slice(&w[12..]))
}

fn word_u256(w: &[u8]) -> Option<U256> {
    (w.len() == 32).then(|| U256::from_be_slice(w))
}

fn word_bool(w: &[u8]) -> Option<bool> {
    let v = word_u256(w)?;
    if v == U256::ZERO {
        Some(false)
    } else if v == U256::from(1) {
        Some(true)
    } else {
        None
    }
}

/// Read a `uint256[]` at a head offset in ABI-encoded data.
fn abi_u256_array(data: &[u8], head: usize) -> Option<Vec<U256>> {
    let offset = usize::try_from(word_u256(data.get(head..head + 32)?)?).ok()?;
    let len = usize::try_from(word_u256(data.get(offset..offset.checked_add(32)?)?)?).ok()?;
    let start = offset + 32;
    let end = start.checked_add(len.checked_mul(32)?)?;
    let body = data.get(start..end)?;
    Some(body.chunks(32).map(U256::from_be_slice).collect())
}

/// Decode every recognised event in `logs`.
#[must_use]
pub fn decode_logs(logs: &[Log]) -> Decoded {
    let t_transfer = topic(TRANSFER);
    let t_approval = topic(APPROVAL);
    let t_for_all = topic(APPROVAL_FOR_ALL);
    let t_single = topic(TRANSFER_SINGLE);
    let t_batch = topic(TRANSFER_BATCH);
    let t_upgraded = topic(UPGRADED);
    let t_beacon = topic(BEACON_UPGRADED);
    let t_admin = topic(ADMIN_CHANGED);

    let mut out = Decoded::default();
    for log in logs {
        let Some(t0) = log.topic0 else { continue };
        let topics = log.topics();
        let data = log.data.as_ref();
        let addr_topic = |i: usize| topics.get(i).and_then(|t| word_address(t.as_slice()));
        let base = |log: &Log| (log.block_number, log.tx_hash, log.tx_index, log.log_index);
        let mut skip = |reason: &'static str| *out.skipped.entry(reason).or_default() += 1;

        if t0 == t_transfer {
            let (Some(from), Some(to)) = (addr_topic(1), addr_topic(2)) else {
                skip("transfer_shape");
                continue;
            };
            let (block_number, tx_hash, tx_index, log_index) = base(log);
            let (standard, token_id, amount) = match (topics.len(), data.len()) {
                (3, 32) => (Standard::Erc20, None, U256::from_be_slice(data)),
                (4, 0) => (
                    Standard::Erc721,
                    Some(U256::from_be_slice(topics[3].as_slice())),
                    U256::from(1),
                ),
                _ => {
                    skip("transfer_shape");
                    continue;
                }
            };
            out.transfers.push(TokenTransfer {
                block_number,
                tx_hash,
                tx_index,
                log_index,
                batch_index: 0,
                standard,
                token: log.address,
                operator: None,
                from,
                to,
                token_id,
                amount,
            });
        } else if t0 == t_approval {
            let (Some(owner), Some(spender)) = (addr_topic(1), addr_topic(2)) else {
                skip("approval_shape");
                continue;
            };
            let (block_number, tx_hash, tx_index, log_index) = base(log);
            let (kind, amount, token_id) = match (topics.len(), data.len()) {
                (3, 32) => (ApprovalKind::Erc20, Some(U256::from_be_slice(data)), None),
                (4, 0) => (
                    ApprovalKind::Erc721,
                    None,
                    Some(U256::from_be_slice(topics[3].as_slice())),
                ),
                _ => {
                    skip("approval_shape");
                    continue;
                }
            };
            out.approvals.push(Approval {
                block_number,
                tx_hash,
                tx_index,
                log_index,
                kind,
                token: log.address,
                owner,
                spender,
                amount,
                token_id,
                approved: None,
            });
        } else if t0 == t_for_all {
            let (Some(owner), Some(spender), Some(approved), 3) =
                (addr_topic(1), addr_topic(2), word_bool(data), topics.len())
            else {
                skip("approval_for_all_shape");
                continue;
            };
            let (block_number, tx_hash, tx_index, log_index) = base(log);
            out.approvals.push(Approval {
                block_number,
                tx_hash,
                tx_index,
                log_index,
                kind: ApprovalKind::ForAll,
                token: log.address,
                owner,
                spender,
                amount: None,
                token_id: None,
                approved: Some(approved),
            });
        } else if t0 == t_single || t0 == t_batch {
            let (Some(operator), Some(from), Some(to), 4) =
                (addr_topic(1), addr_topic(2), addr_topic(3), topics.len())
            else {
                skip("erc1155_shape");
                continue;
            };
            let pairs: Vec<(U256, U256)> = if t0 == t_single {
                match (data.len() == 64).then(|| (word_u256(&data[..32]), word_u256(&data[32..]))) {
                    Some((Some(id), Some(v))) => vec![(id, v)],
                    _ => {
                        skip("erc1155_shape");
                        continue;
                    }
                }
            } else {
                match (abi_u256_array(data, 0), abi_u256_array(data, 32)) {
                    (Some(ids), Some(values)) if ids.len() == values.len() => {
                        ids.into_iter().zip(values).collect()
                    }
                    _ => {
                        skip("erc1155_batch_shape");
                        continue;
                    }
                }
            };
            let (block_number, tx_hash, tx_index, log_index) = base(log);
            for (i, (id, amount)) in pairs.into_iter().enumerate() {
                out.transfers.push(TokenTransfer {
                    block_number,
                    tx_hash,
                    tx_index,
                    log_index,
                    batch_index: u32::try_from(i).unwrap_or(u32::MAX),
                    standard: Standard::Erc1155,
                    token: log.address,
                    operator: Some(operator),
                    from,
                    to,
                    token_id: Some(id),
                    amount,
                });
            }
        } else if t0 == t_upgraded || t0 == t_beacon {
            let (Some(target), 2) = (addr_topic(1), topics.len()) else {
                skip("upgrade_shape");
                continue;
            };
            let (block_number, tx_hash, tx_index, log_index) = base(log);
            out.upgrades.push(ProxyUpgrade {
                block_number,
                tx_hash,
                tx_index,
                log_index,
                proxy: log.address,
                kind: if t0 == t_upgraded {
                    UpgradeKind::Implementation
                } else {
                    UpgradeKind::Beacon
                },
                new_target: target,
            });
        } else if t0 == t_admin {
            let new_admin = (topics.len() == 1 && data.len() == 64)
                .then(|| word_address(&data[32..]))
                .flatten();
            let Some(new_admin) = new_admin else {
                skip("admin_changed_shape");
                continue;
            };
            let (block_number, tx_hash, tx_index, log_index) = base(log);
            out.upgrades.push(ProxyUpgrade {
                block_number,
                tx_hash,
                tx_index,
                log_index,
                proxy: log.address,
                kind: UpgradeKind::Admin,
                new_target: new_admin,
            });
        }
    }
    out
}

// ---- storage ------------------------------------------------------------------

use Column as C;
use Kind as K;

impl Row for TokenTransfer {
    const TABLE: &'static str = "token_transfers";
    fn columns() -> &'static [Column] {
        const COLS: &[Column] = &[
            C::required("block_number", K::U64),
            C::required("tx_hash", K::Hash),
            C::required("tx_index", K::U32),
            C::required("log_index", K::U32),
            C::required("batch_index", K::U32),
            C::required("standard", K::Str),
            C::required("token", K::Address),
            C::optional("operator", K::Address),
            C::required("from", K::Address),
            C::required("to", K::Address),
            C::optional("token_id", K::U256),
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
            self.standard.as_str().into(),
            self.token.into(),
            self.operator.into(),
            self.from.into(),
            self.to.into(),
            self.token_id.into(),
            self.amount.into(),
        ]
    }
    fn read(r: &RowReader<'_>) -> Result<Self, FactError> {
        Ok(Self {
            block_number: r.u64("block_number")?,
            tx_hash: r.hash("tx_hash")?,
            tx_index: r.u32("tx_index")?,
            log_index: r.u32("log_index")?,
            batch_index: r.u32("batch_index")?,
            standard: Standard::parse(&r.str("standard")?)?,
            token: r.address("token")?,
            operator: r.opt_address("operator")?,
            from: r.address("from")?,
            to: r.address("to")?,
            token_id: r.opt_u256("token_id")?,
            amount: r.u256("amount")?,
        })
    }
    fn block_number(&self) -> u64 {
        self.block_number
    }
}

impl Row for Approval {
    const TABLE: &'static str = "approvals";
    fn columns() -> &'static [Column] {
        const COLS: &[Column] = &[
            C::required("block_number", K::U64),
            C::required("tx_hash", K::Hash),
            C::required("tx_index", K::U32),
            C::required("log_index", K::U32),
            C::required("kind", K::Str),
            C::required("token", K::Address),
            C::required("owner", K::Address),
            C::required("spender", K::Address),
            C::optional("amount", K::U256),
            C::optional("token_id", K::U256),
            C::optional("approved", K::Bool),
        ];
        COLS
    }
    fn values(&self) -> Vec<Value> {
        vec![
            self.block_number.into(),
            self.tx_hash.into(),
            self.tx_index.into(),
            self.log_index.into(),
            self.kind.as_str().into(),
            self.token.into(),
            self.owner.into(),
            self.spender.into(),
            self.amount.into(),
            self.token_id.into(),
            self.approved.into(),
        ]
    }
    fn read(r: &RowReader<'_>) -> Result<Self, FactError> {
        let kind = match r.str("kind")?.as_str() {
            "erc20" => ApprovalKind::Erc20,
            "erc721" => ApprovalKind::Erc721,
            "for_all" => ApprovalKind::ForAll,
            other => {
                return Err(FactError::Column {
                    column: "kind".into(),
                    reason: format!("unknown approval kind {other:?}"),
                })
            }
        };
        Ok(Self {
            block_number: r.u64("block_number")?,
            tx_hash: r.hash("tx_hash")?,
            tx_index: r.u32("tx_index")?,
            log_index: r.u32("log_index")?,
            kind,
            token: r.address("token")?,
            owner: r.address("owner")?,
            spender: r.address("spender")?,
            amount: r.opt_u256("amount")?,
            token_id: r.opt_u256("token_id")?,
            approved: r.opt_bool("approved")?,
        })
    }
    fn block_number(&self) -> u64 {
        self.block_number
    }
}

impl Row for ProxyUpgrade {
    const TABLE: &'static str = "proxy_upgrades";
    fn columns() -> &'static [Column] {
        const COLS: &[Column] = &[
            C::required("block_number", K::U64),
            C::required("tx_hash", K::Hash),
            C::required("tx_index", K::U32),
            C::required("log_index", K::U32),
            C::required("proxy", K::Address),
            C::required("kind", K::Str),
            C::required("new_target", K::Address),
        ];
        COLS
    }
    fn values(&self) -> Vec<Value> {
        vec![
            self.block_number.into(),
            self.tx_hash.into(),
            self.tx_index.into(),
            self.log_index.into(),
            self.proxy.into(),
            self.kind.as_str().into(),
            self.new_target.into(),
        ]
    }
    fn read(r: &RowReader<'_>) -> Result<Self, FactError> {
        let kind = match r.str("kind")?.as_str() {
            "implementation" => UpgradeKind::Implementation,
            "beacon" => UpgradeKind::Beacon,
            "admin" => UpgradeKind::Admin,
            other => {
                return Err(FactError::Column {
                    column: "kind".into(),
                    reason: format!("unknown upgrade kind {other:?}"),
                })
            }
        };
        Ok(Self {
            block_number: r.u64("block_number")?,
            tx_hash: r.hash("tx_hash")?,
            tx_index: r.u32("tx_index")?,
            log_index: r.u32("log_index")?,
            proxy: r.address("proxy")?,
            kind,
            new_target: r.address("new_target")?,
        })
    }
    fn block_number(&self) -> u64 {
        self.block_number
    }
}

/// The decoded dataset of one chain at the current decoder version.
#[must_use]
pub fn dataset(root: &Path, chain_id: u64) -> Dataset {
    Dataset::new(
        root.join("decoded")
            .join(chain_id.to_string())
            .join(format!("v{DECODER_VERSION}")),
    )
}

/// Decode one committed `logs` partition and write the three decoded tables.
///
/// Rerunning on the same logs is a no-op; different output for the same
/// input (a change without a version bump) is refused by the store.
///
/// # Errors
/// Returns store errors.
pub fn decode_partition(
    facts: &paralens_facts::FactStore,
    root: &Path,
    range: BlockRange,
) -> Result<(Decoded, Vec<WriteOutcome>), FactError> {
    let logs: Vec<Log> = facts.dataset().read(range)?;
    let logs_manifest = facts
        .dataset()
        .manifest("logs", range)?
        .ok_or_else(|| FactError::Layout(format!("logs {range} is not committed")))?;
    let decoded = decode_logs(&logs);
    let mut meta = WriteMeta {
        chain_id: facts.chain_id(),
        source: format!("decode@{DECODER_VERSION}"),
        coverage: logs_manifest.coverage,
        ..WriteMeta::default()
    };
    meta.inputs.insert("logs".into(), logs_manifest.content_id);
    let ds = dataset(root, facts.chain_id());
    let outcomes = vec![
        ds.write(range, &decoded.transfers, &meta)?,
        ds.write(range, &decoded.approvals, &meta)?,
        ds.write(range, &decoded.upgrades, &meta)?,
    ];
    Ok((decoded, outcomes))
}

/// Content id of decoded output, for tests and lineage.
#[must_use]
pub fn content_ids(d: &Decoded) -> [String; 3] {
    [
        rows_content_id(&d.transfers),
        rows_content_id(&d.approvals),
        rows_content_id(&d.upgrades),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloy_primitives::Bytes;

    fn addr_word(a: Address) -> B256 {
        B256::left_padding_from(a.as_slice())
    }

    fn log(i: u32, address: Address, topics: Vec<B256>, data: Vec<u8>) -> Log {
        let t = |n: usize| topics.get(n).copied();
        Log {
            block_number: 1,
            block_hash: B256::repeat_byte(1),
            tx_index: 0,
            tx_hash: B256::repeat_byte(0xaa),
            log_index: i,
            address,
            topic0: t(0),
            topic1: t(1),
            topic2: t(2),
            topic3: t(3),
            data: Bytes::from(data),
        }
    }

    fn word(v: u64) -> Vec<u8> {
        U256::from(v).to_be_bytes::<32>().to_vec()
    }

    #[test]
    fn topics_match_published_values() {
        assert_eq!(
            topic(TRANSFER).to_string(),
            "0xddf252ad1be2c89b69c2b068fc378daa952ba7f163c4a11628f55a4df523b3ef"
        );
        assert_eq!(
            topic(APPROVAL).to_string(),
            "0x8c5be1e5ebec7d5bd14f71427d1e84f3dd0314c0f7b2291e5b200ac8c7c3b925"
        );
        assert_eq!(
            topic(UPGRADED).to_string(),
            "0xbc7cd75a20ee27fd9adebab32041f755214dbc6bffa90cc0225b39da2e5c2d3b"
        );
    }

    #[test]
    fn decodes_each_event_shape() {
        let token = Address::repeat_byte(0x70);
        let (a, b, op) = (
            Address::repeat_byte(0xa),
            Address::repeat_byte(0xb),
            Address::repeat_byte(0xc),
        );
        let mut batch_data = Vec::new();
        batch_data.extend(word(64)); // ids offset
        batch_data.extend(word(160)); // values offset
        batch_data.extend(word(2));
        batch_data.extend(word(7));
        batch_data.extend(word(8));
        batch_data.extend(word(2));
        batch_data.extend(word(70));
        batch_data.extend(word(80));
        let mut admin = word(0);
        admin.extend(addr_word(op).to_vec());
        let logs = vec![
            log(
                0,
                token,
                vec![topic(TRANSFER), addr_word(a), addr_word(b)],
                word(5),
            ),
            log(
                1,
                token,
                vec![
                    topic(TRANSFER),
                    addr_word(a),
                    addr_word(b),
                    B256::from(U256::from(9)),
                ],
                vec![],
            ),
            log(
                2,
                token,
                vec![topic(APPROVAL), addr_word(a), addr_word(op)],
                word(100),
            ),
            log(
                3,
                token,
                vec![topic(APPROVAL_FOR_ALL), addr_word(a), addr_word(op)],
                word(1),
            ),
            log(
                4,
                token,
                vec![
                    topic(TRANSFER_SINGLE),
                    addr_word(op),
                    addr_word(a),
                    addr_word(b),
                ],
                [word(3), word(4)].concat(),
            ),
            log(
                5,
                token,
                vec![
                    topic(TRANSFER_BATCH),
                    addr_word(op),
                    addr_word(a),
                    addr_word(b),
                ],
                batch_data,
            ),
            log(6, token, vec![topic(UPGRADED), addr_word(b)], vec![]),
            log(7, token, vec![topic(ADMIN_CHANGED)], admin),
            // Malformed: a Transfer with data of the wrong length.
            log(
                8,
                token,
                vec![topic(TRANSFER), addr_word(a), addr_word(b)],
                vec![1, 2, 3],
            ),
            // A topic that is not a padded address.
            log(
                9,
                token,
                vec![topic(TRANSFER), B256::repeat_byte(0xff), addr_word(b)],
                word(1),
            ),
        ];
        let d = decode_logs(&logs);
        let kinds: Vec<(Standard, u32, u32)> = d
            .transfers
            .iter()
            .map(|t| (t.standard, t.log_index, t.batch_index))
            .collect();
        assert_eq!(
            kinds,
            vec![
                (Standard::Erc20, 0, 0),
                (Standard::Erc721, 1, 0),
                (Standard::Erc1155, 4, 0),
                (Standard::Erc1155, 5, 0),
                (Standard::Erc1155, 5, 1),
            ]
        );
        assert_eq!(d.transfers[0].amount, U256::from(5));
        assert_eq!(d.transfers[1].token_id, Some(U256::from(9)));
        assert_eq!(d.transfers[4].token_id, Some(U256::from(8)));
        assert_eq!(d.transfers[4].amount, U256::from(80));
        assert_eq!(d.approvals.len(), 2);
        assert!(d.approvals.iter().all(Approval::grants));
        assert_eq!(d.upgrades.len(), 2);
        assert_eq!(d.upgrades[1].kind, UpgradeKind::Admin);
        assert_eq!(d.upgrades[1].new_target, op);
        assert_eq!(d.skipped.get("transfer_shape"), Some(&2));
    }

    #[test]
    fn decoded_rows_round_trip() {
        let token = Address::repeat_byte(0x70);
        let (a, b) = (Address::repeat_byte(0xa), Address::repeat_byte(0xb));
        let d = decode_logs(&[log(
            0,
            token,
            vec![topic(TRANSFER), addr_word(a), addr_word(b)],
            word(5),
        )]);
        let bytes = paralens_facts::columnar::to_parquet(&d.transfers).unwrap();
        let back: Vec<TokenTransfer> = paralens_facts::columnar::from_parquet(bytes).unwrap();
        assert_eq!(back, d.transfers);
    }
}
