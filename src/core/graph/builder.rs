//! Build TransactionContext from raw transaction (logs + traces + tx value).

use crate::core::error::Result;
use crate::core::graph::deduplication::TransferDeduplicator;
use crate::core::parser::{
    Erc1155Decoder, Erc20Decoder, Erc721Decoder, EventDecoder, RawLog, TraceParser, TransferEvent,
};
use crate::core::parser::traces::RawTrace;
use crate::core::types::{
    Address, Amount, Asset, BlockNumber, Hash, Transfer, TransferSource, TransactionContext,
};

/// Raw transaction as fetched from chain (before graph build).
#[derive(Debug, Clone)]
pub struct RawTransaction {
    pub hash: Hash,
    pub block_number: BlockNumber,
    pub timestamp: u64,
    pub from: Address,
    pub to: Option<Address>,
    pub value: Amount,
    pub logs: Vec<RawLog>,
    pub traces: Vec<RawTrace>,
    pub gas_used: Option<u64>,
    pub status: Option<u8>,
}

/// Builds transaction context from raw data with deduplication.
pub struct GraphBuilder {
    event_decoders: Vec<Box<dyn EventDecoder>>,
    trace_parser: TraceParser,
    deduplicator: TransferDeduplicator,
    native_symbol: String,
}

impl Default for GraphBuilder {
    fn default() -> Self {
        Self::new("ETH")
    }
}

impl GraphBuilder {
    pub fn new(native_symbol: impl Into<String>) -> Self {
        Self {
            event_decoders: vec![
                Box::new(Erc20Decoder),
                Box::new(Erc721Decoder),
                Box::new(Erc1155Decoder),
            ],
            trace_parser: TraceParser::default(),
            deduplicator: TransferDeduplicator::new(),
            native_symbol: native_symbol.into(),
        }
    }

    pub fn build(&mut self, raw: RawTransaction) -> Result<TransactionContext> {
        self.deduplicator.reset();
        let mut transfers = Vec::new();
        let mut index = 0usize;

        if raw.value > Amount::ZERO {
            let t = Transfer {
                index,
                from: raw.from,
                to: raw.to.unwrap_or(Address::ZERO),
                asset: Asset::native(&self.native_symbol),
                amount: raw.value,
                source: TransferSource::TxValue,
                timestamp: raw.timestamp,
            };
            if self.deduplicator.should_include(&t) {
                transfers.push(t);
                index += 1;
            }
        }

        for trace in &raw.traces {
            if let Some(native) = self.trace_parser.parse(trace) {
                let t = Transfer {
                    index,
                    from: native.from,
                    to: native.to,
                    asset: Asset::native(&self.native_symbol),
                    amount: native.value,
                    source: TransferSource::Trace {
                        trace_address: native.trace_address,
                    },
                    timestamp: raw.timestamp,
                };
                if self.deduplicator.should_include(&t) {
                    transfers.push(t);
                    index += 1;
                }
            }
        }

        for (log_idx, log) in raw.logs.iter().enumerate() {
            for decoder in &self.event_decoders {
                if let Some(event) = decoder.decode(log)? {
                    let batch = self.event_to_transfers(
                        event,
                        log_idx as u32,
                        &mut index,
                        raw.timestamp,
                    );
                    for t in batch {
                        if self.deduplicator.should_include(&t) {
                            transfers.push(t);
                        }
                    }
                }
            }
        }

        Ok(TransactionContext {
            hash: raw.hash,
            block: raw.block_number,
            timestamp: raw.timestamp,
            initiator: raw.from,
            subject: raw.from,
            transfers,
            gas_used: raw.gas_used,
            success: raw.status == Some(1),
        })
    }

    fn event_to_transfers(
        &self,
        event: TransferEvent,
        log_index: u32,
        index: &mut usize,
        timestamp: u64,
    ) -> Vec<Transfer> {
        let source = TransferSource::Log { log_index };

        match event {
            TransferEvent::Erc20 {
                contract,
                from,
                to,
                amount,
            } => {
                let idx = *index;
                *index += 1;
                vec![Transfer {
                    index: idx,
                    from,
                    to,
                    asset: Asset::erc20(contract, "UNKNOWN", 18),
                    amount,
                    source,
                    timestamp,
                }]
            }
            TransferEvent::Erc721 {
                contract,
                from,
                to,
                token_id,
            } => {
                let idx = *index;
                *index += 1;
                vec![Transfer {
                    index: idx,
                    from,
                    to,
                    asset: Asset::erc721(contract, token_id, "UNKNOWN"),
                    amount: Amount::new(1),
                    source,
                    timestamp,
                }]
            }
            TransferEvent::Erc1155Single {
                contract,
                from,
                to,
                token_id,
                amount,
                ..
            } => {
                let idx = *index;
                *index += 1;
                vec![Transfer {
                    index: idx,
                    from,
                    to,
                    asset: Asset::erc1155(contract, token_id, "UNKNOWN"),
                    amount,
                    source,
                    timestamp,
                }]
            }
            TransferEvent::Erc1155Batch {
                contract,
                from,
                to,
                token_ids,
                amounts,
                ..
            } => {
                let mut out = Vec::with_capacity(token_ids.len());
                for (token_id, amount) in token_ids.into_iter().zip(amounts) {
                    let idx = *index;
                    *index += 1;
                    out.push(Transfer {
                        index: idx,
                        from,
                        to,
                        asset: Asset::erc1155(contract, token_id, "UNKNOWN"),
                        amount,
                        source: source.clone(),
                        timestamp,
                    });
                }
                out
            }
        }
    }

    /// Set subject address on an already-built context.
    pub fn with_subject(ctx: TransactionContext, subject: Address) -> TransactionContext {
        TransactionContext {
            subject,
            ..ctx
        }
    }
}
