use paralens::l4_meaning::flashloan_detector::{upgrade_to_flash_loan, MotifKind, MotifStatus};
use paralens::registry::RegistryResolverImpl;

use crate::common::{addr, b256, log, round_trip_tvfg, sample_snapshot};

#[test]
fn upgrades_round_trip_to_flash_loan_with_registry_evidence() {
    let resolver = RegistryResolverImpl::new(sample_snapshot());
    let (tvfg, round_trip) = round_trip_tvfg();
    let logs = vec![log(addr(0xba), b256(0x0d))];

    let motif = upgrade_to_flash_loan(&round_trip, &tvfg, &logs, &resolver, 1, 50)
        .expect("round trip upgrades to flash loan");

    assert_eq!(motif.kind, MotifKind::FlashLoan);
    assert_eq!(motif.status, MotifStatus::Proven);
    assert_eq!(motif.provider, addr(0xba));
    assert_eq!(motif.borrower, Some(addr(0x22)));
    assert_eq!(motif.input_edges, vec![0, 1]);
    assert!(!motif.registry_evidence.is_empty());
}
