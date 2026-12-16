use paralens_txn::l4_meaning::{MotifKind, MotifStatus};

use crate::common::{build_reverted, l3, tvfg};

#[test]
fn reverted_transaction_produces_transaction_reverted_motif() {
    let tvfg = tvfg(&[]);
    let l3 = l3(&tvfg, Vec::new());
    let l4 = build_reverted(&tvfg, &l3);

    assert_eq!(l4.motifs.len(), 1);
    assert_eq!(l4.motifs[0].kind, MotifKind::TransactionReverted);
    assert_eq!(l4.motifs[0].status, MotifStatus::StructurallyClosed);
    assert!(l4.motifs[0].input_edges.is_empty());
    assert!(l4.edge_coverage[&0].unclassified.is_empty());
}
