use crate::enrichment::enriched_transfer::EnrichedTransfer;
use crate::execution_graph::GraphError;
use crate::reconstruction::attribution::AttributedTransaction;
use crate::reconstruction::Transfer;

#[derive(Debug, Clone, Copy)]
pub struct CallTrace<'a> {
    pub(crate) attribution: &'a AttributedTransaction,
    pub(crate) canonical: &'a [Transfer],
    pub(crate) enriched: &'a [EnrichedTransfer],
}

impl<'a> CallTrace<'a> {
    pub fn from_layers(
        canonical: &'a [Transfer],
        enriched: &'a [EnrichedTransfer],
        attribution: &'a AttributedTransaction,
    ) -> Result<Self, GraphError> {
        if canonical.len() != enriched.len() {
            return Err(GraphError::InvalidInput {
                reason: format!(
                    "canonical/enriched length mismatch: {} vs {}",
                    canonical.len(),
                    enriched.len()
                ),
            });
        }

        let frame_len = attribution.frames.len();
        for (idx, enriched_transfer) in enriched.iter().enumerate() {
            if enriched_transfer.transfer_ref.0 != idx {
                return Err(GraphError::InvalidInput {
                    reason: format!(
                        "enriched transfer_ref mismatch at {idx}: {}",
                        enriched_transfer.transfer_ref.0
                    ),
                });
            }
            if enriched_transfer.frame_index >= frame_len {
                return Err(GraphError::InvalidInput {
                    reason: format!(
                        "enriched frame_index out of bounds at {idx}: {} >= {}",
                        enriched_transfer.frame_index, frame_len
                    ),
                });
            }

            match canonical[idx].frame_index {
                Some(frame_index) if frame_index == enriched_transfer.frame_index => {}
                Some(frame_index) => {
                    return Err(GraphError::InvalidInput {
                        reason: format!(
                            "canonical/enriched frame_index mismatch at {idx}: {frame_index} vs {}",
                            enriched_transfer.frame_index
                        ),
                    });
                }
                None => {
                    return Err(GraphError::InvalidInput {
                        reason: format!("canonical transfer missing frame_index at {idx}"),
                    });
                }
            }
        }

        Ok(Self {
            attribution,
            canonical,
            enriched,
        })
    }

    pub fn frame_len(&self) -> usize {
        self.attribution.frames.len()
    }
}
