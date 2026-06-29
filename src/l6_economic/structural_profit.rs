//! Token-native structural profit projection.

use alloy_primitives::{Address, U256};

use crate::l1_evidence::EvidenceRef;
use crate::l2_ledger::tvfg::{LaneId, TVFG};
use crate::l3_structure::{StructuralPrimitive, StructuralPrimitiveId, StructuralPrimitiveKind};
use crate::l4_meaning::{Motif, MotifId, MotifKind};

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct StructuralProfit {
    pub beneficiary: Address,
    pub asset: LaneId,
    pub amount: U256,
    pub primitive_id: StructuralPrimitiveId,
    pub motif_id: Option<MotifId>,
    pub evidence: Vec<EvidenceRef>,
}

pub trait StructuralProfitExtractor {
    fn extract_structural_profit(
        &self,
        tvfg: &TVFG,
        primitives: &[StructuralPrimitive],
        motifs: &[Motif],
    ) -> Vec<StructuralProfit>;
}

#[derive(Debug, Default, Clone, Copy)]
pub struct DefaultStructuralProfitExtractor;

impl StructuralProfitExtractor for DefaultStructuralProfitExtractor {
    fn extract_structural_profit(
        &self,
        tvfg: &TVFG,
        primitives: &[StructuralPrimitive],
        motifs: &[Motif],
    ) -> Vec<StructuralProfit> {
        extract_structural_profit(tvfg, primitives, motifs)
    }
}

#[must_use]
pub fn extract_structural_profit(
    tvfg: &TVFG,
    primitives: &[StructuralPrimitive],
    motifs: &[Motif],
) -> Vec<StructuralProfit> {
    let mut profits = Vec::new();

    for primitive in primitives
        .iter()
        .filter(|primitive| primitive.kind == StructuralPrimitiveKind::ProfitableClosedCycle)
    {
        let motif_id = motifs
            .iter()
            .find(|motif| {
                motif.kind == MotifKind::CyclicArbitrage
                    && motif.structural_primitives.contains(&primitive.id)
            })
            .map(|motif| motif.id);

        for (node_id, lane_deltas) in &primitive.net_deltas {
            let Some(node) = tvfg.nodes.get(node_id) else {
                continue;
            };
            for (asset, amount) in lane_deltas {
                if *amount <= alloy_primitives::I256::ZERO {
                    continue;
                }
                profits.push(StructuralProfit {
                    beneficiary: node.address,
                    asset: *asset,
                    amount: amount.unsigned_abs(),
                    primitive_id: primitive.id,
                    motif_id,
                    evidence: primitive.evidence.clone(),
                });
            }
        }
    }

    profits.sort_by_key(|profit| (profit.beneficiary, profit.asset, profit.primitive_id));
    profits
}
