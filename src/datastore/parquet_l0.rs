//! Parquet codec for raw HyperSync L0 chunks.
//!
//! The first production version prioritizes lossless round-tripping of the
//! provider structs the engine already understands. Each entity file is a
//! compact Parquet table of `(batch_index, row_json)`. This gives us Parquet
//! storage/object-store economics now, while leaving room for a later flattened
//! analytics projection without risking L0 fidelity.

use std::sync::Arc;

use arrow::array::{Array, ArrayRef, Int32Array, StringArray};
use arrow::datatypes::{DataType, Field, Schema, SchemaRef};
use arrow::record_batch::RecordBatch;
use bytes::Bytes;
use hypersync_client::simple_types::{Block, Log, Trace, Transaction};
use parquet::arrow::arrow_reader::ParquetRecordBatchReaderBuilder;
use parquet::arrow::ArrowWriter;
use serde::de::DeserializeOwned;
use serde::Serialize;

use super::hypersync::StoredHyperSyncChunk;
use super::SCHEMA_VERSION;

const BATCH_INDEX: &str = "batch_index";
const ROW_JSON: &str = "row_json";

#[derive(Debug, Clone)]
pub struct ParquetChunk {
    pub blocks: Vec<u8>,
    pub transactions: Vec<u8>,
    pub logs: Vec<u8>,
    pub traces: Vec<u8>,
}

#[derive(Debug, Clone)]
pub struct ChunkMeta {
    pub archive_height: Option<u64>,
    pub next_block: u64,
    pub total_execution_time: u64,
}

pub fn encode_chunk(chunk: &StoredHyperSyncChunk) -> std::io::Result<ParquetChunk> {
    Ok(ParquetChunk {
        blocks: encode_entity(&chunk.blocks)?,
        transactions: encode_entity(&chunk.transactions)?,
        logs: encode_entity(&chunk.logs)?,
        traces: encode_entity(&chunk.traces)?,
    })
}

pub fn decode_chunk(
    meta: ChunkMeta,
    parquet: ParquetChunk,
) -> std::io::Result<StoredHyperSyncChunk> {
    Ok(StoredHyperSyncChunk {
        schema_version: SCHEMA_VERSION,
        archive_height: meta.archive_height,
        next_block: meta.next_block,
        total_execution_time: meta.total_execution_time,
        blocks: decode_entity::<Block>(&parquet.blocks)?,
        transactions: decode_entity::<Transaction>(&parquet.transactions)?,
        logs: decode_entity::<Log>(&parquet.logs)?,
        traces: decode_entity::<Trace>(&parquet.traces)?,
    })
}

fn schema() -> SchemaRef {
    Arc::new(Schema::new(vec![
        Field::new(BATCH_INDEX, DataType::Int32, false),
        // Null row_json is an empty-batch sentinel, preserving HyperSync's
        // Vec<Vec<_>> batch shape even when a batch has no rows.
        Field::new(ROW_JSON, DataType::Utf8, true),
    ]))
}

fn encode_entity<T: Serialize>(batches: &[Vec<T>]) -> std::io::Result<Vec<u8>> {
    let mut batch_indices = Vec::new();
    let mut rows = Vec::new();
    for (batch_index, batch) in batches.iter().enumerate() {
        let batch_index = i32::try_from(batch_index).map_err(invalid_data)?;
        if batch.is_empty() {
            batch_indices.push(batch_index);
            rows.push(None);
            continue;
        }
        for row in batch {
            batch_indices.push(batch_index);
            rows.push(Some(serde_json::to_string(row).map_err(invalid_data)?));
        }
    }

    let batch = RecordBatch::try_new(
        schema(),
        vec![
            Arc::new(Int32Array::from(batch_indices)) as ArrayRef,
            Arc::new(StringArray::from(rows)) as ArrayRef,
        ],
    )
    .map_err(invalid_data)?;

    let mut writer =
        ArrowWriter::try_new(Vec::new(), batch.schema(), None).map_err(invalid_data)?;
    writer.write(&batch).map_err(invalid_data)?;
    writer.into_inner().map_err(invalid_data)
}

fn decode_entity<T: DeserializeOwned>(bytes: &[u8]) -> std::io::Result<Vec<Vec<T>>> {
    let reader = ParquetRecordBatchReaderBuilder::try_new(Bytes::copy_from_slice(bytes))
        .map_err(invalid_data)?
        .build()
        .map_err(invalid_data)?;

    let mut out: Vec<Vec<T>> = Vec::new();
    for batch in reader {
        let batch = batch.map_err(invalid_data)?;
        let batch_indices = batch
            .column(0)
            .as_any()
            .downcast_ref::<Int32Array>()
            .ok_or_else(|| invalid_data("batch_index column is not Int32"))?;
        let rows = batch
            .column(1)
            .as_any()
            .downcast_ref::<StringArray>()
            .ok_or_else(|| invalid_data("row_json column is not Utf8"))?;

        for row_index in 0..batch.num_rows() {
            if batch_indices.is_null(row_index) {
                return Err(invalid_data(
                    "null batch_index is not valid in L0 parquet rows",
                ));
            }
            let batch_index =
                usize::try_from(batch_indices.value(row_index)).map_err(invalid_data)?;
            if out.len() <= batch_index {
                out.resize_with(batch_index + 1, Vec::new);
            }
            if rows.is_null(row_index) {
                continue;
            }
            let entity = serde_json::from_str(rows.value(row_index)).map_err(invalid_data)?;
            out[batch_index].push(entity);
        }
    }
    Ok(out)
}

fn invalid_data(error: impl std::fmt::Display) -> std::io::Error {
    std::io::Error::new(std::io::ErrorKind::InvalidData, error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_chunk_round_trips() {
        let chunk = StoredHyperSyncChunk {
            schema_version: SCHEMA_VERSION,
            archive_height: Some(123),
            next_block: 456,
            total_execution_time: 789,
            blocks: vec![Vec::new()],
            transactions: vec![Vec::new()],
            logs: vec![Vec::new()],
            traces: vec![Vec::new()],
        };

        let encoded = encode_chunk(&chunk).expect("encode");
        let decoded = decode_chunk(
            ChunkMeta {
                archive_height: chunk.archive_height,
                next_block: chunk.next_block,
                total_execution_time: chunk.total_execution_time,
            },
            encoded,
        )
        .expect("decode");

        assert_eq!(decoded, chunk);
    }
}
