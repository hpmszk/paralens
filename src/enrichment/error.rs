use thiserror::Error;

#[derive(Debug, Error)]
pub enum EnrichmentError {
    #[error("transfer {transfer_id} is missing Truth-path frame attribution")]
    MissingFrameAttribution { transfer_id: u64 },
    #[error("transfer {transfer_id} references out-of-bounds frame index {frame_index}")]
    FrameIndexOutOfBounds {
        transfer_id: u64,
        frame_index: usize,
    },
}
