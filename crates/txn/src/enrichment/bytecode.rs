use std::collections::BTreeMap;

use alloy_primitives::Address;

use super::ProtocolKind;

pub trait BytecodeIndex: Send + Sync {
    fn lookup(&self, address: Address) -> Vec<(ProtocolKind, u16)>;
}

#[derive(Debug, Clone, Default)]
pub struct FixedBytecodeIndex {
    table: BTreeMap<Address, Vec<(ProtocolKind, u16)>>,
}

impl FixedBytecodeIndex {
    #[must_use]
    pub fn new(table: BTreeMap<Address, Vec<(ProtocolKind, u16)>>) -> Self {
        Self { table }
    }
}

impl BytecodeIndex for FixedBytecodeIndex {
    fn lookup(&self, address: Address) -> Vec<(ProtocolKind, u16)> {
        self.table.get(&address).cloned().unwrap_or_default()
    }
}
