//! Contract creations derived from call traces.

use std::collections::{BTreeMap, BTreeSet};

use alloy_primitives::Address;
use paralens_facts::{Contract, Trace, TraceKind, Transaction};

/// Successful contract creations in a batch's traces.
///
/// A create counts only if neither it nor any enclosing call errored: a
/// child's effects are reverted with its parent even though Parity-style
/// traces mark only the failing frame.
#[must_use]
pub fn contracts_from_traces(transactions: &[Transaction], traces: &[Trace]) -> Vec<Contract> {
    let senders: BTreeMap<(u64, u32), Address> = transactions
        .iter()
        .map(|t| ((t.block_number, t.tx_index), t.from))
        .collect();
    let mut failed: BTreeSet<(u64, u32, Vec<u32>)> = BTreeSet::new();
    for t in traces {
        if let (Some(i), Some(_)) = (t.tx_index, &t.error) {
            failed.insert((t.block_number, i, t.trace_address.clone()));
        }
    }
    let reverted = |t: &Trace, i: u32| {
        (0..=t.trace_address.len())
            .any(|n| failed.contains(&(t.block_number, i, t.trace_address[..n].to_vec())))
    };
    let mut out = Vec::new();
    for t in traces {
        if t.kind != TraceKind::Create {
            continue;
        }
        let (Some(tx_index), Some(tx_hash), Some(address), Some(factory)) =
            (t.tx_index, t.tx_hash, t.to, t.from)
        else {
            continue;
        };
        if reverted(t, tx_index) {
            continue;
        }
        let deployer = senders
            .get(&(t.block_number, tx_index))
            .copied()
            .unwrap_or(factory);
        out.push(Contract::new(
            t.block_number,
            t.block_hash,
            tx_index,
            tx_hash,
            t.trace_address.clone(),
            address,
            deployer,
            factory,
            t.output.clone().unwrap_or_default(),
            t.input.as_ref().map(|b| b.as_ref()),
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloy_primitives::{Bytes, B256, U256};
    use paralens_facts::CallType;

    fn trace(addr: Vec<u32>, kind: TraceKind, to: u8, error: bool) -> Trace {
        Trace {
            block_number: 5,
            block_hash: B256::repeat_byte(5),
            tx_index: Some(0),
            tx_hash: Some(B256::repeat_byte(1)),
            trace_address: addr,
            subtraces: 0,
            kind,
            call_type: Some(if kind == TraceKind::Create {
                CallType::Create
            } else {
                CallType::Call
            }),
            from: Some(Address::repeat_byte(0xfa)),
            to: Some(Address::repeat_byte(to)),
            value: U256::ZERO,
            input: Some(Bytes::from_static(&[1])),
            output: Some(Bytes::from_static(&[0x60, 0x00])),
            gas_used: None,
            error: error.then(|| "Reverted".to_string()),
        }
    }

    #[test]
    fn creates_under_a_reverted_call_do_not_count() {
        let tx = Transaction {
            block_number: 5,
            block_hash: B256::repeat_byte(5),
            tx_index: 0,
            tx_hash: B256::repeat_byte(1),
            from: Address::repeat_byte(0xee),
            to: Some(Address::repeat_byte(0xfa)),
            value: U256::ZERO,
            input: Bytes::new(),
            nonce: 0,
            gas_limit: 0,
            gas_price: None,
            tx_type: 2,
            status: Some(true),
            gas_used: None,
            contract_address: None,
        };
        let traces = vec![
            trace(vec![], TraceKind::Call, 0xfa, false),
            trace(vec![0], TraceKind::Create, 0xc1, false), // kept
            trace(vec![1], TraceKind::Call, 0xbb, true),    // reverted subtree
            trace(vec![1, 0], TraceKind::Create, 0xc2, false), // dropped: parent reverted
            trace(vec![2], TraceKind::Create, 0xc3, true),  // dropped: itself failed
        ];
        let out = contracts_from_traces(&[tx], &traces);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].address, Address::repeat_byte(0xc1));
        assert_eq!(
            out[0].deployer,
            Address::repeat_byte(0xee),
            "deployer is the tx sender"
        );
        assert_eq!(
            out[0].factory,
            Address::repeat_byte(0xfa),
            "factory is the creating account"
        );
        assert_eq!(out[0].code_hash, alloy_primitives::keccak256([0x60, 0x00]));
    }
}
