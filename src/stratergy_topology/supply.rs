//! Layer 5 — Supply effect classification from Mint/Burn primitives only.

use crate::engine::{Primitive, PrimitiveKind};

use super::classification::SupplyEffect;

fn count_mint(primitives: &[Primitive]) -> usize {
    primitives
        .iter()
        .filter(|p| p.kind == PrimitiveKind::Mint)
        .count()
}

fn count_burn(primitives: &[Primitive]) -> usize {
    primitives
        .iter()
        .filter(|p| p.kind == PrimitiveKind::Burn)
        .count()
}

/// Flow primitives: Exchange, Inflow, Outflow, RoundTrip (spec: flow_count).
fn count_flow(primitives: &[Primitive]) -> usize {
    primitives
        .iter()
        .filter(|p| {
            matches!(
                p.kind,
                PrimitiveKind::Exchange
                    | PrimitiveKind::SingleAssetInflow
                    | PrimitiveKind::SingleAssetOutflow
                    | PrimitiveKind::MultiAssetInflow
                    | PrimitiveKind::MultiAssetOutflow
                    | PrimitiveKind::RoundTripSameAsset
            )
        })
        .count()
}

/// Classify supply effect from Mint/Burn/flow counts. Pure and deterministic.
pub fn detect_supply(primitives: &[Primitive]) -> SupplyEffect {
    let mint = count_mint(primitives);
    let burn = count_burn(primitives);
    let flow = count_flow(primitives);

    if mint > 0 && burn == 0 && flow == 0 {
        SupplyEffect::MintOnly
    } else if burn > 0 && mint == 0 && flow == 0 {
        SupplyEffect::BurnOnly
    } else if mint > 0 && flow > 0 {
        SupplyEffect::MintAndFlow
    } else if burn > 0 && flow > 0 {
        SupplyEffect::BurnAndFlow
    } else if mint > 0 && burn > 0 {
        SupplyEffect::MintAndBurn
    } else {
        SupplyEffect::None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::Primitive;

    fn prim(kind: PrimitiveKind) -> Primitive {
        Primitive::new(kind, vec![], vec![], vec![])
    }

    #[test]
    fn none() {
        assert_eq!(detect_supply(&[]), SupplyEffect::None);
        assert_eq!(
            detect_supply(&[prim(PrimitiveKind::Exchange)]),
            SupplyEffect::None
        );
    }

    #[test]
    fn mint_only() {
        assert_eq!(
            detect_supply(&[prim(PrimitiveKind::Mint)]),
            SupplyEffect::MintOnly
        );
    }

    #[test]
    fn burn_only() {
        assert_eq!(
            detect_supply(&[prim(PrimitiveKind::Burn)]),
            SupplyEffect::BurnOnly
        );
    }

    #[test]
    fn mint_and_flow() {
        assert_eq!(
            detect_supply(&[
                prim(PrimitiveKind::Mint),
                prim(PrimitiveKind::SingleAssetInflow)
            ]),
            SupplyEffect::MintAndFlow
        );
    }

    #[test]
    fn burn_and_flow() {
        assert_eq!(
            detect_supply(&[prim(PrimitiveKind::Burn), prim(PrimitiveKind::Exchange)]),
            SupplyEffect::BurnAndFlow
        );
    }

    #[test]
    fn both_mint_burn() {
        assert_eq!(
            detect_supply(&[prim(PrimitiveKind::Mint), prim(PrimitiveKind::Burn)]),
            SupplyEffect::MintAndBurn
        );
    }
}
