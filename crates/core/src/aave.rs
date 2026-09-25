//! Aave V3 typed projection: reserve-attributed supply, withdraw, borrow, repay.
//!
//! Aave is the second half of the lending market and, until this module, the
//! engine could classify an Aave transaction correctly and still not say *how
//! much* moved. The reason is general rather than Aave-specific, and worth
//! stating because it is easy to assume the generic path covers it:
//!
//! > **L4 lending motifs usually carry no TVFG edges.** `LendingDeposit`,
//! > `Borrow`, `Repay` and `LendingWithdraw` are proven from the *event*, which
//! > commonly lands in a scope of its own while the value moves in sibling
//! > `LinearTransfer` motifs elsewhere. When that happens,
//! > [`attach_quantities`](crate::l6_economic::position_delta::attach_quantities)
//! > — which sums edges on motifs *in the delta's own scope* — has nothing to
//! > add, and the position comes out quantity-less.
//! >
//! > Measured on the corpus: the generic path contributes on **1 of 10** lending
//! > deltas (`lending/aave_v3_borrow`, where the borrow motif does carry its
//! > edges) and nothing on the other nine. It is correct where it fires, and it
//! > is not what makes lending quantities work. Morpho's quantities come from
//! > [`attach_morpho_quantities`](crate::l6_economic::position_delta::attach_morpho_quantities);
//! > this module is the same move for Aave.
//!
//! Unlike Morpho Blue, Aave is not a singleton: mainnet alone runs Core, Prime,
//! EtherFi and Horizon pools, and each chain has its own. The **emitting pool
//! address is therefore the venue**, which is strictly more informative than
//! Morpho's arrangement — a position in Core and a position in Prime are
//! different positions and must not collapse into one balance.
//!
//! Amounts come from the event's own data words rather than from edge matching.
//! That is deliberate: an ETH supply routed through the WETH gateway produces
//! edges for ETH *and* WETH *and* the aToken receipt, and picking among them is
//! a guess. The `Supply` event states the reserve and the amount Aave actually
//! credited, which is the quantity the position is denominated in.
//!
//! Everything here is deterministic and offline: topic0 constants are the
//! canonical event hashes (identical to `registry/ethereum_v1.yaml`), and
//! decoding reads only topics and data words.

use alloy_primitives::{Address, B256, U256};
use serde::{Deserialize, Serialize};

use crate::reconstruction::attribution::types::AttributedLog;

// topic0 constants — canonical Aave V3 `IPool` event hashes. Duplicated from
// the registry YAML as typed constants so this decoder is self-contained.
const SUPPLY: &str = "0x2b627736bca15cd5381dcf80b0bf11fd197d01a037c52b927a881a10fb73ba61";
const WITHDRAW: &str = "0x3115d1449a7b732c986cba18244e897a450f61e1bb8d589cd2e69e6c8924f9f7";
const BORROW: &str = "0xb3d084820fb1a9decffb176436bd02558d15fac9b0ddfed8c465bc7359d7dce0";
const REPAY: &str = "0xa534c8dbe71f871f9f3530e97a74601fea17b426cae02e1c5aee42c96c784051";
/// `LiquidationCall` — decoded for completeness and deliberately never given a
/// quantity, for the reason in [`AaveAction::moves_position`].
const LIQUIDATION_CALL: &str = "0xe413a321e8681d831f4dbccbca790d2952b56f977908e45be37335533e005286";

/// One Aave V3 pool action.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum AaveAction {
    Supply,
    Withdraw,
    Borrow,
    Repay,
    LiquidationCall,
}

impl AaveAction {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            AaveAction::Supply => "Supply",
            AaveAction::Withdraw => "Withdraw",
            AaveAction::Borrow => "Borrow",
            AaveAction::Repay => "Repay",
            AaveAction::LiquidationCall => "LiquidationCall",
        }
    }

    /// Whether this action moves the *named user's* position by the decoded
    /// amount.
    ///
    /// False for `LiquidationCall`: its actor is the liquidator while the
    /// position that moved belongs to the borrower, so crediting the amount to
    /// this transaction's subject would be precisely wrong. The same refusal
    /// `attach_quantities` and `attach_morpho_quantities` already make.
    #[must_use]
    pub fn moves_position(self) -> bool {
        !matches!(self, AaveAction::LiquidationCall)
    }
}

/// One decoded Aave V3 event, attributed to its pool and reserve.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AaveActionRef {
    pub log_index: u32,
    pub action: AaveAction,
    /// The emitting pool. Aave runs several per chain, so this is the venue.
    pub pool: Address,
    /// The reserve token the position is denominated in — the underlying, never
    /// the aToken or debt token.
    pub reserve: Address,
    /// The position owner: `onBehalfOf` for supply and borrow, `user` for
    /// withdraw and repay. This is the beneficiary, not necessarily the caller.
    pub on_behalf: Option<Address>,
    /// The address that initiated the action where the event distinguishes it
    /// from the owner — the supplier, the withdrawal's recipient, or the repayer.
    pub initiator: Option<Address>,
    /// Amount in the reserve's own base units.
    pub amount: U256,
}

impl AaveActionRef {
    /// The venue id for the position ledger: the pool address, left-padded.
    ///
    /// Distinct pools are distinct venues. Padding an address into a `B256`
    /// cannot collide with a Morpho market id, which is a keccak hash and so
    /// has non-zero bytes in the leading twelve with overwhelming probability.
    #[must_use]
    pub fn venue(&self) -> B256 {
        self.pool.into_word()
    }
}

fn topic(hex: &str) -> B256 {
    hex.parse().expect("valid topic0 constant")
}

fn topic_addr(log: &AttributedLog, index: usize) -> Option<Address> {
    log.topics
        .get(index)
        .map(|t| Address::from_slice(&t.as_slice()[12..]))
}

fn data_word(log: &AttributedLog, index: usize) -> Option<U256> {
    let start = index.checked_mul(32)?;
    let end = start.checked_add(32)?;
    log.data.get(start..end).map(U256::from_be_slice)
}

fn data_word_addr(log: &AttributedLog, index: usize) -> Option<Address> {
    let start = index.checked_mul(32)?;
    let end = start.checked_add(32)?;
    let word = log.data.get(start..end)?;
    Some(Address::from_slice(&word[12..32]))
}

/// Decode one Aave V3 log into a typed action, or `None` if it is not one.
///
/// Which parameters are indexed differs per event, so the offsets below are
/// load-bearing. Canonical layouts:
///
/// | event | topics | data words |
/// |---|---|---|
/// | `Supply(reserve, user, onBehalfOf, amount, referralCode)` | 1=reserve, 2=onBehalfOf, 3=referralCode | 0=user, 1=amount |
/// | `Withdraw(reserve, user, to, amount)` | 1=reserve, 2=user, 3=to | 0=amount |
/// | `Borrow(reserve, user, onBehalfOf, amount, rateMode, rate, referralCode)` | 1=reserve, 2=onBehalfOf, 3=referralCode | 0=user, 1=amount |
/// | `Repay(reserve, user, repayer, amount, useATokens)` | 1=reserve, 2=user, 3=repayer | 0=amount |
///
/// Note the asymmetry: `Supply` and `Borrow` index `onBehalfOf` and carry the
/// acting `user` in data, while `Withdraw` and `Repay` index the owning `user`
/// and carry the counterparty in a topic. Reading `topic 2` as "the owner"
/// happens to be right for all four, which is why `on_behalf` is populated from
/// it uniformly — but the *initiator* has to be read from different places.
#[must_use]
pub fn decode_aave_log(log: &AttributedLog) -> Option<AaveActionRef> {
    let topic0 = *log.topics.first()?;
    let reserve = topic_addr(log, 1)?;
    let owner = topic_addr(log, 2);

    let make = |action: AaveAction| AaveActionRef {
        log_index: log.log_index,
        action,
        pool: log.address,
        reserve,
        on_behalf: owner,
        initiator: None,
        amount: U256::ZERO,
    };

    let action = if topic0 == topic(SUPPLY) {
        let mut a = make(AaveAction::Supply);
        a.initiator = data_word_addr(log, 0);
        a.amount = data_word(log, 1)?;
        a
    } else if topic0 == topic(WITHDRAW) {
        let mut a = make(AaveAction::Withdraw);
        a.initiator = topic_addr(log, 3);
        a.amount = data_word(log, 0)?;
        a
    } else if topic0 == topic(BORROW) {
        let mut a = make(AaveAction::Borrow);
        a.initiator = data_word_addr(log, 0);
        a.amount = data_word(log, 1)?;
        a
    } else if topic0 == topic(REPAY) {
        let mut a = make(AaveAction::Repay);
        a.initiator = topic_addr(log, 3);
        a.amount = data_word(log, 0)?;
        a
    } else if topic0 == topic(LIQUIDATION_CALL) {
        // Decoded so a consumer can see the liquidation happened; `reserve`
        // here is the *collateral* asset and the amounts are not this subject's.
        let mut a = make(AaveAction::LiquidationCall);
        a.on_behalf = topic_addr(log, 3);
        a
    } else {
        return None;
    };

    Some(action)
}

/// Decode every Aave V3 action in a transaction's attributed logs, ordered by
/// log index.
///
/// Recognition is by topic0 and shape rather than by a pool allowlist, because
/// Aave has no singleton address and new pools ship regularly. A contract that
/// emitted an identical event with an identical layout would be an Aave V3
/// fork, and treating its supply as a lending position is the right answer
/// anyway.
#[must_use]
pub fn extract_aave_actions(logs: &[AttributedLog]) -> Vec<AaveActionRef> {
    let mut actions: Vec<AaveActionRef> = logs.iter().filter_map(decode_aave_log).collect();
    actions.sort_by_key(|a| a.log_index);
    actions
}

#[cfg(test)]
mod tests {
    use super::*;

    fn word(bytes: &[u8]) -> [u8; 32] {
        let mut w = [0u8; 32];
        w[32 - bytes.len()..].copy_from_slice(bytes);
        w
    }

    fn addr_word(a: Address) -> [u8; 32] {
        let mut w = [0u8; 32];
        w[12..].copy_from_slice(a.as_slice());
        w
    }

    fn log(topic0: &str, topics: Vec<B256>, data: Vec<u8>) -> AttributedLog {
        let mut all = vec![topic(topic0)];
        all.extend(topics);
        AttributedLog {
            log_index: 7,
            frame_index: 0,
            address: Address::repeat_byte(0xaa),
            topics: all,
            data,
        }
    }

    fn reserve() -> Address {
        Address::repeat_byte(0xc0)
    }
    fn owner() -> Address {
        Address::repeat_byte(0x0b)
    }
    fn other() -> Address {
        Address::repeat_byte(0x0c)
    }

    #[test]
    fn supply_reads_amount_from_data_word_one_not_zero() {
        // Word 0 is the acting `user`; reading it as the amount would report an
        // address-sized number as a token quantity.
        let mut data = addr_word(other()).to_vec();
        data.extend_from_slice(&word(&1_000_000u64.to_be_bytes()));
        let decoded = decode_aave_log(&log(
            SUPPLY,
            vec![reserve().into_word(), owner().into_word(), B256::ZERO],
            data,
        ))
        .expect("supply decodes");

        assert_eq!(decoded.action, AaveAction::Supply);
        assert_eq!(decoded.reserve, reserve());
        assert_eq!(decoded.on_behalf, Some(owner()));
        assert_eq!(decoded.initiator, Some(other()));
        assert_eq!(decoded.amount, U256::from(1_000_000u64));
    }

    #[test]
    fn withdraw_reads_amount_from_data_word_zero() {
        // Withdraw indexes three addresses, so the amount is the only data word.
        let decoded = decode_aave_log(&log(
            WITHDRAW,
            vec![
                reserve().into_word(),
                owner().into_word(),
                other().into_word(),
            ],
            word(&500u64.to_be_bytes()).to_vec(),
        ))
        .expect("withdraw decodes");

        assert_eq!(decoded.action, AaveAction::Withdraw);
        assert_eq!(decoded.on_behalf, Some(owner()));
        assert_eq!(decoded.initiator, Some(other()), "the payout recipient");
        assert_eq!(decoded.amount, U256::from(500u64));
    }

    #[test]
    fn borrow_reads_amount_before_the_rate_words() {
        let mut data = addr_word(other()).to_vec();
        data.extend_from_slice(&word(&777u64.to_be_bytes()));
        data.extend_from_slice(&word(&[2])); // interestRateMode
        data.extend_from_slice(&word(&42u64.to_be_bytes())); // borrowRate
        let decoded = decode_aave_log(&log(
            BORROW,
            vec![reserve().into_word(), owner().into_word(), B256::ZERO],
            data,
        ))
        .expect("borrow decodes");

        assert_eq!(decoded.action, AaveAction::Borrow);
        assert_eq!(decoded.amount, U256::from(777u64), "not the rate");
        assert_eq!(decoded.on_behalf, Some(owner()));
    }

    #[test]
    fn repay_reads_the_owner_from_a_topic_and_the_repayer_from_topic_three() {
        let mut data = word(&250u64.to_be_bytes()).to_vec();
        data.extend_from_slice(&word(&[1])); // useATokens
        let decoded = decode_aave_log(&log(
            REPAY,
            vec![
                reserve().into_word(),
                owner().into_word(),
                other().into_word(),
            ],
            data,
        ))
        .expect("repay decodes");

        assert_eq!(decoded.action, AaveAction::Repay);
        assert_eq!(decoded.amount, U256::from(250u64));
        assert_eq!(decoded.on_behalf, Some(owner()), "the debtor");
        assert_eq!(decoded.initiator, Some(other()), "the repayer");
    }

    #[test]
    fn a_liquidation_decodes_but_claims_no_position_movement() {
        let decoded = decode_aave_log(&log(
            LIQUIDATION_CALL,
            vec![
                reserve().into_word(),
                other().into_word(),
                owner().into_word(),
            ],
            Vec::new(),
        ))
        .expect("liquidation decodes");

        assert_eq!(decoded.action, AaveAction::LiquidationCall);
        assert!(
            !decoded.action.moves_position(),
            "the liquidator's edges must never be credited to the borrower's position"
        );
    }

    #[test]
    fn a_truncated_event_refuses_rather_than_reading_zero() {
        // A short data field must not decode as amount 0 — that is a real
        // quantity and would silently understate a position.
        let decoded = decode_aave_log(&log(
            SUPPLY,
            vec![reserve().into_word(), owner().into_word(), B256::ZERO],
            addr_word(other()).to_vec(), // word 0 only; amount missing
        ));
        assert!(decoded.is_none());
    }

    #[test]
    fn an_unrelated_log_is_not_an_aave_action() {
        assert!(decode_aave_log(&log(
            "0x1111111111111111111111111111111111111111111111111111111111111111",
            vec![reserve().into_word(), owner().into_word()],
            Vec::new(),
        ))
        .is_none());
    }

    #[test]
    fn the_venue_is_the_emitting_pool_so_two_pools_do_not_collapse() {
        let mut core = log(
            SUPPLY,
            vec![reserve().into_word(), owner().into_word(), B256::ZERO],
            {
                let mut d = addr_word(other()).to_vec();
                d.extend_from_slice(&word(&1u64.to_be_bytes()));
                d
            },
        );
        core.address = Address::repeat_byte(0x11);
        let mut prime = core.clone();
        prime.address = Address::repeat_byte(0x22);

        let a = decode_aave_log(&core).expect("core");
        let b = decode_aave_log(&prime).expect("prime");
        assert_ne!(a.venue(), b.venue());
        assert_eq!(a.venue(), Address::repeat_byte(0x11).into_word());
    }

    #[test]
    fn extraction_orders_by_log_index() {
        let mk = |idx: u32| {
            let mut l = log(
                SUPPLY,
                vec![reserve().into_word(), owner().into_word(), B256::ZERO],
                {
                    let mut d = addr_word(other()).to_vec();
                    d.extend_from_slice(&word(&1u64.to_be_bytes()));
                    d
                },
            );
            l.log_index = idx;
            l
        };
        let actions = extract_aave_actions(&[mk(9), mk(2), mk(5)]);
        assert_eq!(
            actions.iter().map(|a| a.log_index).collect::<Vec<_>>(),
            vec![2, 5, 9]
        );
    }
}
