//! Which margin schedule applies to a position.

use std::collections::BTreeMap;

use crate::hyperliquid::wire::Meta;
use crate::margin::{MarginTable, Tier};

/// Table ids below this are not listed by the API: each stands for one tier
/// with a maximum leverage equal to the id.
const FIRST_LISTED_TABLE: u32 = 50;

#[derive(Debug, Clone)]
struct MarketRules {
    max_leverage: u32,
    table: MarginTable,
    collateral_token: u32,
}

/// Margin schedules by market name, across every exchange in a capture.
#[derive(Debug, Clone, Default)]
pub struct Markets {
    by_coin: BTreeMap<String, MarketRules>,
}

impl Markets {
    /// Markets whose schedule is missing or malformed are left out, so a
    /// position in one is refused rather than computed on a guess.
    #[must_use]
    pub fn new<'a>(exchanges: impl IntoIterator<Item = &'a Meta>) -> Self {
        let mut by_coin = BTreeMap::new();
        for meta in exchanges {
            let tables: BTreeMap<u32, _> =
                meta.margin_tables.iter().map(|(k, v)| (*k, v)).collect();
            for market in &meta.universe {
                let id = market.margin_table_id.unwrap_or(market.max_leverage);
                let table = match tables.get(&id) {
                    Some(listed) => {
                        let tiers: Vec<Tier> = listed
                            .margin_tiers
                            .iter()
                            .map(|tier| Tier {
                                lower_bound: tier.lower_bound,
                                max_leverage: tier.max_leverage,
                            })
                            .collect();
                        MarginTable::new(&tiers)
                    }
                    None if id < FIRST_LISTED_TABLE => MarginTable::flat(id),
                    None => continue,
                };
                if let Ok(table) = table {
                    by_coin.insert(
                        market.name.clone(),
                        MarketRules {
                            max_leverage: market.max_leverage,
                            table,
                            collateral_token: meta.collateral_token,
                        },
                    );
                }
            }
        }
        Self { by_coin }
    }

    /// The market's current schedule and the token that margins it.
    #[must_use]
    pub fn current(&self, coin: &str) -> Option<(&MarginTable, u32)> {
        let rules = self.by_coin.get(coin)?;
        Some((&rules.table, rules.collateral_token))
    }

    /// The schedule for one position, given the maximum leverage recorded on it.
    ///
    /// This is usually the market's current schedule. When the two maximum
    /// leverages differ, the position's own wins and applies at every size.
    /// Hyperliquid does not document this; it was found by measurement. It
    /// happens when a market's limit was cut while the position was open, and
    /// for the HLP vaults, whose positions all carry 50x.
    #[must_use]
    pub fn for_position(&self, coin: &str, position_max_leverage: u32) -> Option<MarginTable> {
        let rules = self.by_coin.get(coin)?;
        if rules.max_leverage == position_max_leverage {
            return Some(rules.table.clone());
        }
        MarginTable::flat(position_max_leverage).ok()
    }
}
