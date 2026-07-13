use alloy_primitives::{Address, B256, U256};

use crate::reconstruction::attribution::CallType;
use crate::reconstruction::movements::v4::V4_POOL_MANAGER;

use crate::reconstruction::trace_rpc::schema::RpcCallFrame;

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct NormalizedCallFrame {
    pub call_type: CallType,
    pub from: Address,
    pub to: Option<Address>,
    pub value: U256,
    pub sighash: Option<[u8; 4]>,
    /// Full calldata preserved only for V4 PoolManager swap calls (for currency resolution).
    /// `None` for all other calls to minimize memory.
    pub input: Option<Vec<u8>>,
    pub gas: U256,
    pub gas_used: U256,
    pub error: Option<String>,
    pub revert_reason: Option<String>,
    pub calls: Vec<NormalizedCallFrame>,
    pub logs: Vec<NormalizedCallFrameLog>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct NormalizedCallFrameLog {
    pub address: Address,
    pub topics: Vec<B256>,
    pub data: Vec<u8>,
    pub index: u32,
    pub position: u32,
}

pub fn normalize_call_frame(frame: RpcCallFrame) -> NormalizedCallFrame {
    normalize_call_frame_inner(frame, true)
}

fn normalize_call_frame_inner(frame: RpcCallFrame, is_root: bool) -> NormalizedCallFrame {
    let sighash = if frame.input.len() >= 4 {
        Some(
            frame.input[..4]
                .try_into()
                .expect("slice is exactly 4 bytes"),
        )
    } else {
        None
    };
    let call_type = if is_root {
        CallType::TopLevel
    } else {
        match frame.kind.as_str() {
            "CALL" => CallType::Call,
            "STATICCALL" => CallType::StaticCall,
            "DELEGATECALL" => CallType::DelegateCall,
            "CALLCODE" => CallType::CallCode,
            "CREATE" => CallType::Create,
            "CREATE2" => CallType::Create2,
            "SELFDESTRUCT" | "SUICIDE" => CallType::SelfDestruct,
            _ => CallType::Call,
        }
    };
    // Preserve full input only for protocols whose downstream decoders need
    // static calldata fields (V4 pool keys; reverted Morpho liquidations).
    let input = if frame.input.len() >= 4
        && (frame.to == Some(V4_POOL_MANAGER)
            || frame
                .to
                .is_some_and(|to| format!("{to:#x}") == crate::morpho::MORPHO_BLUE_ADDRESS))
    {
        Some(frame.input.clone())
    } else {
        None
    };

    NormalizedCallFrame {
        call_type,
        from: frame.from,
        to: frame.to,
        value: frame.value.unwrap_or(U256::ZERO),
        sighash,
        input,
        gas: frame.gas,
        gas_used: frame.gas_used,
        error: frame.error,
        revert_reason: frame.revert_reason,
        calls: frame
            .calls
            .into_iter()
            .map(|child| normalize_call_frame_inner(child, false))
            .collect(),
        logs: frame
            .logs
            .into_iter()
            .map(|log| NormalizedCallFrameLog {
                address: log.address,
                topics: log.topics,
                data: log.data.to_vec(),
                index: log.index,
                position: log.position,
            })
            .collect(),
    }
}
