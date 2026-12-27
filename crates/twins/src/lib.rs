//! Address poisoning, seen from the ledger alone.
//!
//! The attack: a wallet pays an address. Minutes later a forged transfer puts a
//! *twin* in the wallet's history: another address with the same first and last
//! characters, which is all most screens show. The attacker waits for the owner
//! to copy the wrong one.
//!
//! The detector keeps each wallet's recent stablecoin payments and reports a
//! [`Trap`] when a worthless transfer ties that wallet to a different address
//! with the same ends. It reads no names, labels or price feeds, and it makes no
//! claim about who is behind an address.
//!
//! Two addresses share [`PREFIX_NIBBLES`] + [`SUFFIX_NIBBLES`] hex characters by
//! chance once in 16^7, about 268 million. That is why matching ends, on a
//! worthless transfer, to a wallet that just paid the original, is evidence.

use std::collections::{HashMap, VecDeque};

use alloy_primitives::{address, Address, B256, U256};
use serde::Serialize;

/// Bump on any change to what counts as a payment, trap or loss.
pub const VERSION: &str = "0.1.0";
/// Leading hex characters that must match.
pub const PREFIX_NIBBLES: usize = 3;
/// Trailing hex characters that must match.
pub const SUFFIX_NIBBLES: usize = 4;
/// A stablecoin transfer of at least this much is a real payment; less is dust.
pub const MIN_PAYMENT_MICROS: u64 = 1_000_000;

pub const USDT: Address = address!("dac17f958d2ee523a2206206994597c13d831ec7");
pub const USDC: Address = address!("a0b86991c6218b36c1d19d4a2e9eb0ce3606eb48");

/// One ERC-20 `Transfer` event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Transfer {
    pub log_index: u32,
    pub tx: B256,
    pub token: Address,
    pub from: Address,
    pub to: Address,
    pub value: U256,
}

/// How the twin was planted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// A token other than USDT or USDC emitted the event.
    OtherToken,
    /// A zero-value transfer of the real token.
    ZeroValue,
    /// A transfer of the real token worth less than a dollar.
    Dust,
}

/// A real payment that a twin copies.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Payment {
    pub to: Address,
    pub tx: B256,
    /// Millionths of a dollar, at face value.
    pub micros: u64,
    pub block: u64,
    pub time: u64,
}

/// A twin of a paid address appearing in the payer's history.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Trap {
    pub wallet: Address,
    pub twin: Address,
    pub kind: Kind,
    pub token: Address,
    pub tx: B256,
    pub block: u64,
    pub time: u64,
    /// The payment to the original address.
    pub paid: Payment,
}

/// A real payment to an address that had already been planted as a twin.
///
/// This is what a successful poisoning looks like on-chain. It is inferred: the
/// ledger can't show why someone paid.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Loss {
    pub wallet: Address,
    pub twin: Address,
    pub original: Address,
    pub micros: u64,
    pub token: Address,
    pub tx: B256,
    pub block: u64,
    pub time: u64,
    pub planted_tx: B256,
    pub planted_time: u64,
}

/// What one block contained.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BlockReport {
    pub block: u64,
    pub time: u64,
    pub payments: u32,
    pub traps: Vec<Trap>,
    pub losses: Vec<Loss>,
}

type Ends = [u8; 4];

#[derive(Debug, Clone, Copy)]
struct Planted {
    original: Address,
    tx: B256,
    block: u64,
    time: u64,
}

/// Streaming detector over a sliding window of blocks.
#[derive(Debug, Default)]
pub struct Detector {
    window: u64,
    paid: HashMap<(Address, Ends), Payment>,
    planted: HashMap<(Address, Address), Planted>,
    queue: VecDeque<(u64, (Address, Ends))>,
    last_block: Option<u64>,
}

impl Detector {
    /// Payments and plants older than `window` blocks are forgotten.
    #[must_use]
    pub fn new(window: u64) -> Self {
        Self {
            window,
            ..Self::default()
        }
    }

    /// Wallet/payee pairs currently remembered.
    #[must_use]
    pub fn tracked_payments(&self) -> usize {
        self.paid.len()
    }

    /// Apply one block. Blocks must arrive in increasing order; a repeated or
    /// older block is ignored and yields an empty report.
    pub fn apply(&mut self, block: u64, time: u64, transfers: &mut [Transfer]) -> BlockReport {
        let mut report = BlockReport {
            block,
            time,
            ..BlockReport::default()
        };
        if self.last_block.is_some_and(|last| block <= last) {
            return report;
        }
        self.last_block = Some(block);
        self.expire(block);
        transfers.sort_by_key(|t| t.log_index);
        for t in transfers.iter() {
            if t.from == t.to || t.from.is_zero() || t.to.is_zero() {
                continue;
            }
            match payment_micros(t) {
                Some(micros) => {
                    report.payments += 1;
                    self.pay(t, micros, block, time, &mut report);
                }
                None => report.traps.extend(self.trap(t, block, time)),
            }
        }
        report
    }

    fn pay(&mut self, t: &Transfer, micros: u64, block: u64, time: u64, report: &mut BlockReport) {
        if let Some(planted) = self.planted.get(&(t.from, t.to)) {
            report.losses.push(Loss {
                wallet: t.from,
                twin: t.to,
                original: planted.original,
                micros,
                token: t.token,
                tx: t.tx,
                block,
                time,
                planted_tx: planted.tx,
                planted_time: planted.time,
            });
            return;
        }
        let key = (t.from, ends(&t.to));
        let payment = Payment {
            to: t.to,
            tx: t.tx,
            micros,
            block,
            time,
        };
        match self.paid.get_mut(&key) {
            // Two genuine payees with the same ends: keep the first.
            Some(known) if known.to != t.to => {}
            Some(known) => {
                *known = payment;
                self.queue.push_back((block, key));
            }
            None => {
                self.paid.insert(key, payment);
                self.queue.push_back((block, key));
            }
        }
    }

    fn trap(&mut self, t: &Transfer, block: u64, time: u64) -> Option<Trap> {
        // A forged event can show the wallet as sender or as receiver.
        let (wallet, twin, paid) =
            [(t.from, t.to), (t.to, t.from)]
                .into_iter()
                .find_map(|(wallet, other)| {
                    let paid = self.paid.get(&(wallet, ends(&other)))?;
                    (paid.to != other).then_some((wallet, other, *paid))
                })?;
        self.planted.entry((wallet, twin)).or_insert(Planted {
            original: paid.to,
            tx: t.tx,
            block,
            time,
        });
        let kind = if !is_stablecoin(&t.token) {
            Kind::OtherToken
        } else if t.value.is_zero() {
            Kind::ZeroValue
        } else {
            Kind::Dust
        };
        Some(Trap {
            wallet,
            twin,
            kind,
            token: t.token,
            tx: t.tx,
            block,
            time,
            paid,
        })
    }

    fn expire(&mut self, block: u64) {
        let cutoff = block.saturating_sub(self.window);
        while let Some((seen, key)) = self.queue.front().copied() {
            if seen >= cutoff {
                break;
            }
            self.queue.pop_front();
            // A later payment to the same address refreshed this entry.
            if self.paid.get(&key).is_some_and(|p| p.block < cutoff) {
                self.paid.remove(&key);
            }
        }
        if block.is_multiple_of(300) {
            self.planted.retain(|_, p| p.block >= cutoff);
        }
    }
}

fn is_stablecoin(token: &Address) -> bool {
    *token == USDT || *token == USDC
}

/// The dollar value of a real payment, or `None` for anything worthless.
fn payment_micros(t: &Transfer) -> Option<u64> {
    if !is_stablecoin(&t.token) {
        return None;
    }
    let micros = u64::try_from(t.value).unwrap_or(u64::MAX);
    (micros >= MIN_PAYMENT_MICROS).then_some(micros)
}

/// The characters a truncated display shows: 3 leading and 4 trailing nibbles.
fn ends(a: &Address) -> Ends {
    [a[0], a[1] >> 4, a[18], a[19]]
}

/// Matching leading and trailing hex characters of two addresses.
#[must_use]
pub fn matching_ends(a: &Address, b: &Address) -> (usize, usize) {
    let nibble = |x: &Address, i: usize| (x[i / 2] >> (4 * (1 - i % 2))) & 0xf;
    let same = |i: &usize| nibble(a, *i) == nibble(b, *i);
    (
        (0..40).take_while(same).count(),
        (0..40).rev().take_while(same).count(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const WALLET: Address = address!("45f329ff834a84fccea2319f91e1993540b22a2a");
    const PAYEE: Address = address!("0a9100ff165d3dab0c6172a7a2ad06b2e7ca09a0");
    const TWIN: Address = address!("0a9f90c94ce3359eba23d7f441dad6e250ca09a0");
    const OTHER: Address = address!("1a89d64b4a00f12b468399a2282b491d7a618ef7");

    fn transfer(i: u32, token: Address, from: Address, to: Address, value: u64) -> Transfer {
        Transfer {
            log_index: i,
            tx: B256::with_last_byte(i as u8),
            token,
            from,
            to,
            value: U256::from(value),
        }
    }

    fn paid(window: u64) -> Detector {
        let mut d = Detector::new(window);
        let r = d.apply(
            100,
            1200,
            &mut [transfer(1, USDT, WALLET, PAYEE, 3_750_983_110_000)],
        );
        assert_eq!((r.payments, r.traps.len(), r.losses.len()), (1, 0, 0));
        d
    }

    #[test]
    fn dust_from_a_twin_is_a_trap() {
        // The shape of mainnet tx 0x1f0d5e3d…a4ca: the wallet moved $3.75M,
        // and 8 blocks later its history held a twin of the payee.
        let r = paid(7200).apply(108, 1296, &mut [transfer(1, USDT, TWIN, WALLET, 3490)]);
        assert_eq!(r.traps.len(), 1);
        let trap = &r.traps[0];
        assert_eq!(
            (trap.wallet, trap.twin, trap.paid.to),
            (WALLET, TWIN, PAYEE)
        );
        assert_eq!((trap.kind, trap.time - trap.paid.time), (Kind::Dust, 96));
        assert_eq!(matching_ends(&TWIN, &PAYEE), (3, 6));
    }

    #[test]
    fn forged_events_name_the_wallet_as_sender() {
        for (token, value, kind) in [
            (OTHER, 1_000_742_550_973, Kind::OtherToken),
            (USDC, 0, Kind::ZeroValue),
        ] {
            let r = paid(7200).apply(101, 1212, &mut [transfer(1, token, WALLET, TWIN, value)]);
            assert_eq!(r.traps.iter().map(|t| t.kind).collect::<Vec<_>>(), [kind]);
        }
    }

    #[test]
    fn dust_to_the_original_is_not_a_trap() {
        let r = paid(7200).apply(101, 1212, &mut [transfer(1, USDT, PAYEE, WALLET, 10)]);
        assert!(r.traps.is_empty());
    }

    #[test]
    fn a_stranger_with_the_same_ends_needs_a_payment_first() {
        let r = Detector::new(7200).apply(101, 1212, &mut [transfer(1, OTHER, WALLET, TWIN, 5)]);
        assert!(r.traps.is_empty());
    }

    #[test]
    fn paying_a_planted_twin_is_a_loss() {
        let mut d = paid(7200);
        d.apply(101, 1212, &mut [transfer(1, OTHER, WALLET, TWIN, 5)]);
        let r = d.apply(
            200,
            2400,
            &mut [transfer(2, USDT, WALLET, TWIN, 50_000_000)],
        );
        assert_eq!(r.losses.len(), 1);
        assert_eq!(
            (r.losses[0].original, r.losses[0].micros),
            (PAYEE, 50_000_000)
        );
        assert_eq!(r.losses[0].planted_time, 1212);
        // The twin never replaces the original as a known payee.
        let r = d.apply(201, 2412, &mut [transfer(3, OTHER, WALLET, TWIN, 5)]);
        assert_eq!(r.traps[0].paid.to, PAYEE);
    }

    #[test]
    fn two_genuine_payees_are_never_a_loss() {
        let mut d = paid(7200);
        let r = d.apply(101, 1212, &mut [transfer(1, USDT, WALLET, TWIN, 9_000_000)]);
        assert!(r.losses.is_empty() && r.traps.is_empty());
    }

    #[test]
    fn order_within_a_block_is_the_log_order() {
        let mut d = Detector::new(7200);
        let r = d.apply(
            100,
            1200,
            &mut [
                transfer(9, OTHER, WALLET, TWIN, 5),
                transfer(2, USDT, WALLET, PAYEE, 5_000_000),
            ],
        );
        assert_eq!(r.traps.len(), 1);
    }

    #[test]
    fn payments_expire_but_a_repeat_refreshes_them() {
        let bait = |d: &mut Detector, block| {
            d.apply(
                block,
                block * 12,
                &mut [transfer(1, OTHER, WALLET, TWIN, 5)],
            )
            .traps
            .len()
        };
        assert_eq!(bait(&mut paid(10), 111), 0);
        let mut d = paid(10);
        d.apply(
            105,
            1260,
            &mut [transfer(1, USDT, WALLET, PAYEE, 5_000_000)],
        );
        assert_eq!(bait(&mut d, 111), 1);
        assert_eq!(bait(&mut d, 116), 0);
        assert_eq!(d.tracked_payments(), 0);
    }

    #[test]
    fn replayed_blocks_are_ignored() {
        let mut d = paid(7200);
        let again = d.apply(100, 1200, &mut [transfer(1, OTHER, WALLET, TWIN, 5)]);
        assert!(again.traps.is_empty());
    }
}
