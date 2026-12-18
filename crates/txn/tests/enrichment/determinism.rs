use proptest::prelude::*;

use super::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1000))]

    #[test]
    fn enrichment_is_deterministic(len in 0usize..32) {
        let frames: Vec<_> = (0..len.max(1))
            .map(|i| frame(i, CallType::Call, addr(10), addr(20), Some([1, 2, 3, i as u8])))
            .collect();
        let attr = attribution(frames, Vec::new());
        let transfers: Vec<_> = (0..len).map(|i| transfer(i, i, None)).collect();
        let first = enrich_ok(&transfers, &attr, None);
        let second = enrich_ok(&transfers, &attr, None);
        prop_assert_eq!(&first, &second);
        prop_assert_eq!(format!("{first:?}"), format!("{second:?}"));
    }
}
