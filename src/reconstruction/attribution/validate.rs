use crate::reconstruction::RawLog;

use super::error::AttributionError;
use super::types::{AttributedTransaction, CallType};

pub fn validate_attribution(
    receipt_logs: &[RawLog],
    attr: &AttributedTransaction,
) -> Result<(), AttributionError> {
    if attr.attributed_logs.len() != receipt_logs.len() {
        return Err(AttributionError::LogCountMismatch {
            attributed: attr.attributed_logs.len(),
            receipt: receipt_logs.len(),
        });
    }

    for (i, (attributed, receipt)) in attr.attributed_logs.iter().zip(receipt_logs).enumerate() {
        if attributed.address != receipt.address || attributed.log_index != receipt.log_index {
            return Err(AttributionError::LogMismatch { at: i });
        }
    }

    for attributed in &attr.attributed_logs {
        if attributed.frame_index >= attr.frames.len() {
            return Err(AttributionError::OrphanedLogFrame {
                frame_index: attributed.frame_index,
            });
        }
    }

    for attributed in &attr.attributed_logs {
        let frame = &attr.frames[attributed.frame_index];
        if frame.call_type == CallType::DelegateCall && attributed.address != frame.from {
            return Err(AttributionError::DelegatecallAddressMismatch {
                at: attributed.log_index,
            });
        }
    }

    for attributed in &attr.attributed_logs {
        let frame = &attr.frames[attributed.frame_index];
        if matches!(frame.call_type, CallType::Create | CallType::Create2)
            && Some(attributed.address) != frame.to
        {
            return Err(AttributionError::CreateAddressMismatch {
                at: attributed.log_index,
            });
        }
    }

    Ok(())
}
