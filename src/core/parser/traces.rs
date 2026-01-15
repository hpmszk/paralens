//! Parse internal call traces for native currency transfers.

use crate::core::types::{Address, Amount};

/// Raw trace from chain.
#[derive(Debug, Clone)]
pub struct RawTrace {
    pub from: Address,
    pub to: Address,
    pub value: Amount,
    pub trace_address: Vec<u32>,
    pub error: Option<String>,
}

/// Parsed native transfer from a trace.
#[derive(Debug, Clone)]
pub struct NativeTransfer {
    pub from: Address,
    pub to: Address,
    pub value: Amount,
    pub trace_address: Vec<u32>,
}

#[derive(Debug, Clone)]
pub struct TraceParser {
    /// Skip root call (tx.value is captured separately).
    pub skip_root: bool,
}

impl Default for TraceParser {
    fn default() -> Self {
        Self { skip_root: true }
    }
}

impl TraceParser {
    pub fn new(skip_root: bool) -> Self {
        Self { skip_root }
    }

    pub fn parse(&self, trace: &RawTrace) -> Option<NativeTransfer> {
        if self.skip_root && trace.trace_address.is_empty() {
            return None;
        }
        if trace.value.is_zero() {
            return None;
        }
        if trace.error.is_some() {
            return None;
        }
        Some(NativeTransfer {
            from: trace.from,
            to: trace.to,
            value: trace.value,
            trace_address: trace.trace_address.clone(),
        })
    }
}
