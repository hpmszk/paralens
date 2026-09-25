//! Where a recipient's position actually lives.
//!
//! Every Merkl reward row carries a `reason` string, and it is not a label — it
//! is a routing record. It names the venue, the market or vault, and, crucially,
//! **where the position sits relative to the address being rewarded**. Until
//! this module existed the engine read `reason` only to notice that rows repeat
//! per recipient, and threw the rest away.
//!
//! That discarded the answer to a question the data kept raising: why do some
//! rewarded addresses show no supply, no borrow, no position of any kind — only
//! claims? Because their position is somewhere the reader was not looking, and
//! the reason says exactly where:
//!
//! ```text
//!   MultiLogPerAdditionalParam_accountNumber_322401…_11014…
//!      -> a Dolomite sub-account, not the owner's account 0
//!   MorphoSupply_0x17f7…~10908…_MorphoVaultV2_ERC20_0xb576…
//!      -> the position is in a Morpho market held by a vault;
//!         the recipient holds that vault's ERC-20 shares
//!   UNISWAP_V4_0xcb60…_78214
//!      -> an LP position held as NFT #78214
//!   roundingError | clawback_0x… | no_recipient
//!      -> not a position at all
//! ```
//!
//! Measured across the archive: **2,997 of 4,168 Dolomite reward rows name a
//! non-zero sub-account**. A reader that only ever looked at account 0 was
//! looking in the wrong place for the majority of them, and reported the
//! resulting absence as "no position" — which is exactly what it looks like from
//! the outside, and exactly what it is not.
//!
//! ## What this does not decide
//!
//! A reason describes where a position lives. It says nothing about who may
//! *claim* the reward: Merkl's operator mode authorises one address to claim on
//! another's behalf, and that authorisation never changes the `recipient` field,
//! which is always the earner. A row's `claimed` and `pending` amounts track
//! claiming; `amount` tracks earning. This crate measures earners.

use std::fmt;

/// A row that corresponds to no position at all.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NonPosition {
    /// Dust left over when a distribution is apportioned.
    RoundingError,
    /// Rewards pulled back by the campaign creator.
    Clawback,
    /// A row Merkl could not attribute to anyone.
    NoRecipient,
    /// A settlement row written when a campaign closes.
    EndCampaign,
}

impl fmt::Display for NonPosition {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::RoundingError => "rounding error",
            Self::Clawback => "clawback",
            Self::NoRecipient => "unattributed",
            Self::EndCampaign => "campaign settlement",
        })
    }
}

/// Where the capital behind a reward sits.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PositionRoute {
    /// At the recipient's own address, in the campaign's venue. The reader can
    /// look it up directly.
    Direct,
    /// In a numbered sub-account the recipient owns (Dolomite). Reading the
    /// owner's default account finds nothing.
    SubAccount { account: String },
    /// Behind a vault: the recipient holds shares, the vault holds the position.
    /// The hop is marked by `~` in the reason.
    Forwarded { hops: usize },
    /// Held as an NFT (Uniswap V4 liquidity), identified by token id.
    TokenId { id: String },
    /// Not a position: dust, a clawback, or an unattributed row.
    NotAPosition { reason: NonPosition },
    /// A shape this parser does not recognise. Deliberately distinct from
    /// `Direct`: an unrecognised route must not be read as "look at the
    /// recipient's own address", which is a guess.
    Unrecognised,
}

impl PositionRoute {
    /// Whether this row represents capital at all.
    #[must_use]
    pub fn is_position(&self) -> bool {
        !matches!(self, Self::NotAPosition { .. })
    }

    /// The sub-account to read, when the route names one.
    #[must_use]
    pub fn sub_account(&self) -> Option<&str> {
        match self {
            Self::SubAccount { account } => Some(account),
            _ => None,
        }
    }

    /// The handle a reader needs to find this position, whatever kind it is.
    ///
    /// Venue-neutral on purpose: Dolomite needs a sub-account number and
    /// Uniswap needs an NFT id, but the derive layer should not have to know
    /// which venue it is routing for. A route that names no handle returns
    /// `None`, and the reader looks the position up by address as before.
    #[must_use]
    pub fn routing_key(&self) -> Option<&str> {
        match self {
            Self::SubAccount { account } => Some(account),
            Self::TokenId { id } => Some(id),
            _ => None,
        }
    }
}

/// Parse a reward row's `reason` into the route it describes.
///
/// An absent reason is [`PositionRoute::Direct`]: campaigns that predate the
/// field, and fixtures that omit it, mean "the obvious place".
#[must_use]
pub fn parse(reason: Option<&str>) -> PositionRoute {
    let Some(raw) = reason.map(str::trim).filter(|text| !text.is_empty()) else {
        return PositionRoute::Direct;
    };

    // Non-positions first: they are exact strings or a known prefix, and
    // misreading one as a holding would put dust into the recipient set.
    if raw.eq_ignore_ascii_case("roundingError") {
        return PositionRoute::NotAPosition {
            reason: NonPosition::RoundingError,
        };
    }
    if raw.eq_ignore_ascii_case("end_campaign") {
        return PositionRoute::NotAPosition {
            reason: NonPosition::EndCampaign,
        };
    }
    if raw.eq_ignore_ascii_case("no_recipient") {
        return PositionRoute::NotAPosition {
            reason: NonPosition::NoRecipient,
        };
    }
    if raw.to_ascii_lowercase().starts_with("clawback") {
        return PositionRoute::NotAPosition {
            reason: NonPosition::Clawback,
        };
    }

    // A `~` marks a forwarding hop: the reward passed through something that
    // holds the position on the recipient's behalf.
    let hops = raw.matches('~').count();
    if hops > 0 {
        return PositionRoute::Forwarded { hops };
    }

    // Dolomite: `MultiLogPerAdditionalParam_accountNumber_<account>_<marketId>`.
    if let Some(rest) = raw.strip_prefix("MultiLogPerAdditionalParam_accountNumber_") {
        // The account is the first run of digits; a market id follows it.
        let account: String = rest.chars().take_while(char::is_ascii_digit).collect();
        if !account.is_empty() {
            return PositionRoute::SubAccount { account };
        }
    }

    // Uniswap V4: `UNISWAP_V4_<poolId>_<tokenId>` (and the camel-case spelling).
    let upper = raw.to_ascii_uppercase();
    if upper.starts_with("UNISWAP_V4_") || upper.starts_with("UNISWAPV4_") {
        if let Some(id) = raw.rsplit('_').next() {
            // The trailing field is a token id only when it is numeric; some
            // rows carry a second address there instead.
            if !id.is_empty() && id.chars().all(|c| c.is_ascii_digit()) {
                return PositionRoute::TokenId { id: id.to_string() };
            }
        }
        return PositionRoute::Unrecognised;
    }

    // Shapes that name a venue and a market, held directly.
    const DIRECT_PREFIXES: [&str; 6] = [
        "ERC20_",
        "Aave_Supply_",
        "Aave_Borrow_",
        "MorphoSupply_",
        "MorphoCollateral_",
        "MorphoBorrow_",
    ];
    if DIRECT_PREFIXES.iter().any(|prefix| raw.starts_with(prefix))
        || upper.starts_with("EULER_")
        || upper.starts_with("MULTILOGPROCESSOR_")
    {
        return PositionRoute::Direct;
    }

    PositionRoute::Unrecognised
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dolomite_sub_account_is_extracted() {
        // The live shape, and the reason three top recipients of the USD1
        // campaign read as holding nothing: their capital is in this
        // sub-account, not in the owner's account 0.
        let route = parse(Some(
            "MultiLogPerAdditionalParam_accountNumber_322401503366645093140138821004582017944398780833744_11014578243494158677",
        ));
        assert_eq!(
            route.sub_account(),
            Some("322401503366645093140138821004582017944398780833744")
        );
        assert!(route.is_position());
    }

    #[test]
    fn account_zero_is_still_a_sub_account_not_a_direct_read() {
        // Account 0 happens to be what a naive reader guesses, but it is named
        // explicitly and must travel as such — otherwise "0 by luck" and
        // "0 because Merkl said so" are indistinguishable.
        assert_eq!(
            parse(Some(
                "MultiLogPerAdditionalParam_accountNumber_0_11014578243494158677"
            ))
            .sub_account(),
            Some("0")
        );
    }

    #[test]
    fn a_forwarding_hop_is_recognised_by_the_tilde() {
        // The recipient holds vault shares; the vault holds the Morpho
        // position. Reading the recipient's Morpho position returns zero.
        let route = parse(Some(
            "MorphoSupply_0x17f7ae1b52670010976b3fe41324cbb2b1eb7dd8~10908417975621137228_MorphoVaultV2_ERC20_0xb576765fB15505433aF24FEe2c0325895C559FB2",
        ));
        assert_eq!(route, PositionRoute::Forwarded { hops: 1 });
        assert!(route.is_position());
    }

    #[test]
    fn non_positions_are_separated_from_holdings() {
        // 78 rows across the archive. Counting them as participants would put
        // dust and refunds into the recipient set and the concentration figure.
        for (raw, want) in [
            ("roundingError", NonPosition::RoundingError),
            ("no_recipient", NonPosition::NoRecipient),
            ("end_campaign", NonPosition::EndCampaign),
            (
                "clawback_0x272C39C82CA9F10e5338A6eE75927cFe00C82e2c",
                NonPosition::Clawback,
            ),
        ] {
            let route = parse(Some(raw));
            assert_eq!(route, PositionRoute::NotAPosition { reason: want }, "{raw}");
            assert!(!route.is_position(), "{raw}");
            assert_eq!(route.sub_account(), None);
        }
    }

    #[test]
    fn every_route_that_names_a_handle_exposes_it_the_same_way() {
        // The derive layer routes without knowing the venue, so a sub-account
        // and an LP token id must both arrive through one accessor.
        assert_eq!(
            parse(Some("MultiLogPerAdditionalParam_accountNumber_7_1")).routing_key(),
            Some("7")
        );
        assert_eq!(
            parse(Some("UNISWAP_V4_0xaa_408011")).routing_key(),
            Some("408011")
        );
        assert_eq!(parse(Some("ERC20_0xabc")).routing_key(), None);
        assert_eq!(parse(Some("roundingError")).routing_key(), None);
    }

    #[test]
    fn a_uniswap_row_carries_its_lp_token_id() {
        assert_eq!(
            parse(Some(
                "UNISWAP_V4_0xcb60ed47bb1b496650f5506ec744f64e23185f49f86e1e5326754c366940be6b_78214"
            )),
            PositionRoute::TokenId {
                id: "78214".to_string()
            }
        );
    }

    #[test]
    fn a_uniswap_row_without_a_numeric_token_is_not_guessed_at() {
        // 39 live rows carry an address where the token id would be — most
        // likely the position's owner contract. Which address that is decides
        // where the liquidity sits, and guessing it wrong would attribute one
        // party's position to another, so the row stays unrecognised until the
        // shape is established rather than inferred.
        assert_eq!(
            parse(Some(
                "UNISWAP_V4_0xcb60ed47bb1b496650f5506ec744f64e23185f49f86e1e5326754c366940be6b_0xdAC17F958D2ee523a2206206994597C13D831ec7"
            )),
            PositionRoute::Unrecognised
        );
    }

    #[test]
    fn direct_venue_shapes_are_read_at_the_recipients_own_address() {
        for raw in [
            "ERC20_0x23f5E9c35820f4baB695Ac1F19c203cC3f8e1e11",
            "Aave_Supply_0x4F5923Fc5FD4a93352581b38B7cD26943012DECF",
            "MorphoCollateral_0x54cf9be57fdfa6457a660991907434ff9d295c465a603a50126ff647d50b7354",
            "MorphoBorrow_0xb8fef900b383db2dbbf4458c7f46acf5b140f26d603a6d1829963f241b82510e",
            "EULER_0x904788be730704b53b55E0654a9d659B3a9Ce0A6_LEND_0xa10BDC927D70325326D71Fa7971F7B0e4aFFf702",
            "MultiLogProcessor_5630830896950021544",
        ] {
            assert_eq!(parse(Some(raw)), PositionRoute::Direct, "{raw}");
        }
    }

    #[test]
    fn an_absent_reason_means_the_obvious_place() {
        assert_eq!(parse(None), PositionRoute::Direct);
        assert_eq!(parse(Some("   ")), PositionRoute::Direct);
    }

    #[test]
    fn an_unknown_shape_is_not_silently_treated_as_direct() {
        // The distinction that matters: "read the recipient's own address" is a
        // claim, and a parser that guessed it for anything it did not recognise
        // would manufacture absences it could not explain.
        assert_eq!(
            parse(Some("SomeFutureVenue_0xabc")),
            PositionRoute::Unrecognised
        );
        assert!(parse(Some("SomeFutureVenue_0xabc")).is_position());
    }
}
