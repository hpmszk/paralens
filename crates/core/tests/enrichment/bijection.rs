use proptest::prelude::*;

use super::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1000))]

    #[test]
    fn enriched_output_is_bijective_with_l1(len in 0usize..32) {
        let frames: Vec<_> = (0..len.max(1))
            .map(|i| frame(i, CallType::Call, addr(10), addr(20), None))
            .collect();
        let attr = attribution(frames, Vec::new());
        let transfers: Vec<_> = (0..len).map(|i| transfer(i, i, None)).collect();
        let enriched = enrich_ok(&transfers, &attr, None);
        prop_assert_eq!(enriched.len(), transfers.len());
        for (idx, item) in enriched.iter().enumerate() {
            prop_assert_eq!(item.transfer_ref.0, idx);
        }
    }
}
