//! Columns, values and the Arrow/Parquet codec.
//!
//! Each row type lists its columns once ([`Row::columns`]). The Arrow schema,
//! the Parquet encoding, the content id and the ClickHouse DDL are all derived
//! from that list, so they cannot drift apart.

use std::sync::Arc;

use alloy_primitives::{Address, Bytes, B256, U256};
use arrow::array::{
    Array, ArrayRef, BooleanArray, BooleanBuilder, FixedSizeBinaryArray, FixedSizeBinaryBuilder,
    LargeBinaryArray, LargeBinaryBuilder, ListArray, ListBuilder, RecordBatch, StringArray,
    StringBuilder, UInt32Array, UInt32Builder, UInt64Array, UInt64Builder,
};
use arrow::datatypes::{DataType, Field, Schema, SchemaRef};
use parquet::arrow::arrow_reader::ParquetRecordBatchReaderBuilder;
use parquet::arrow::ArrowWriter;
use parquet::basic::{Compression, ZstdLevel};
use parquet::file::properties::WriterProperties;

use crate::FactError;

/// The storage kind of a column.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    U64,
    U32,
    Bool,
    /// 20 bytes.
    Address,
    /// 32 bytes.
    Hash,
    /// Arbitrary bytes (call data, code, log data).
    Bytes,
    Str,
    /// A 256-bit unsigned integer, stored as a decimal string: lossless and
    /// readable by ClickHouse (`toUInt256`), DuckDB and pandas alike.
    U256,
    /// A list of `u32` (trace addresses).
    U32List,
}

impl Kind {
    #[must_use]
    pub fn arrow_type(self) -> DataType {
        match self {
            Kind::U64 => DataType::UInt64,
            Kind::U32 => DataType::UInt32,
            Kind::Bool => DataType::Boolean,
            Kind::Address => DataType::FixedSizeBinary(20),
            Kind::Hash => DataType::FixedSizeBinary(32),
            Kind::Bytes => DataType::LargeBinary,
            Kind::Str | Kind::U256 => DataType::Utf8,
            Kind::U32List => DataType::List(Arc::new(Field::new("item", DataType::UInt32, true))),
        }
    }
}

/// One column of a table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Column {
    pub name: &'static str,
    pub kind: Kind,
    pub nullable: bool,
}

impl Column {
    #[must_use]
    pub const fn required(name: &'static str, kind: Kind) -> Self {
        Self {
            name,
            kind,
            nullable: false,
        }
    }

    #[must_use]
    pub const fn optional(name: &'static str, kind: Kind) -> Self {
        Self {
            name,
            kind,
            nullable: true,
        }
    }
}

/// One cell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Value {
    Null,
    U64(u64),
    U32(u32),
    Bool(bool),
    Address(Address),
    Hash(B256),
    Bytes(Bytes),
    Str(String),
    U256(U256),
    U32List(Vec<u32>),
}

impl From<u64> for Value {
    fn from(v: u64) -> Self {
        Value::U64(v)
    }
}
impl From<u32> for Value {
    fn from(v: u32) -> Self {
        Value::U32(v)
    }
}
impl From<bool> for Value {
    fn from(v: bool) -> Self {
        Value::Bool(v)
    }
}
impl From<Address> for Value {
    fn from(v: Address) -> Self {
        Value::Address(v)
    }
}
impl From<B256> for Value {
    fn from(v: B256) -> Self {
        Value::Hash(v)
    }
}
impl From<Bytes> for Value {
    fn from(v: Bytes) -> Self {
        Value::Bytes(v)
    }
}
impl From<String> for Value {
    fn from(v: String) -> Self {
        Value::Str(v)
    }
}
impl From<&str> for Value {
    fn from(v: &str) -> Self {
        Value::Str(v.to_string())
    }
}
impl From<U256> for Value {
    fn from(v: U256) -> Self {
        Value::U256(v)
    }
}
impl From<Vec<u32>> for Value {
    fn from(v: Vec<u32>) -> Self {
        Value::U32List(v)
    }
}
impl<T: Into<Value>> From<Option<T>> for Value {
    fn from(v: Option<T>) -> Self {
        v.map_or(Value::Null, Into::into)
    }
}

/// A row type stored as one table.
pub trait Row: Sized {
    /// Table name, used in paths, manifests and the warehouse.
    const TABLE: &'static str;

    fn columns() -> &'static [Column];

    /// Cells in [`Row::columns`] order.
    fn values(&self) -> Vec<Value>;

    /// Rebuild a row from a stored batch.
    ///
    /// # Errors
    /// Returns an error when a column is missing or holds the wrong type.
    fn read(r: &RowReader<'_>) -> Result<Self, FactError>;

    /// The block this row belongs to; partitions are split on it.
    fn block_number(&self) -> u64;
}

/// The Arrow schema of a row type.
#[must_use]
pub fn schema<R: Row>() -> SchemaRef {
    Arc::new(Schema::new(
        R::columns()
            .iter()
            .map(|c| Field::new(c.name, c.kind.arrow_type(), c.nullable))
            .collect::<Vec<_>>(),
    ))
}

fn type_error(column: &Column, value: &Value) -> FactError {
    FactError::Column {
        column: column.name.to_string(),
        reason: format!("expected {:?}, got {value:?}", column.kind),
    }
}

/// Build one Arrow batch from rows.
///
/// # Errors
/// Returns an error when a row's cells do not match its columns.
pub fn to_record_batch<R: Row>(rows: &[R]) -> Result<RecordBatch, FactError> {
    let columns = R::columns();
    let cells: Vec<Vec<Value>> = rows.iter().map(Row::values).collect();
    let mut arrays: Vec<ArrayRef> = Vec::with_capacity(columns.len());
    for (i, column) in columns.iter().enumerate() {
        let get = |row: &Vec<Value>| -> Result<Value, FactError> {
            let value = row.get(i).cloned().ok_or_else(|| FactError::Column {
                column: column.name.into(),
                reason: "row has too few cells".into(),
            })?;
            if value == Value::Null && !column.nullable {
                return Err(FactError::Column {
                    column: column.name.into(),
                    reason: "null in a required column".into(),
                });
            }
            Ok(value)
        };
        let array: ArrayRef = match column.kind {
            Kind::U64 => {
                let mut b = UInt64Builder::with_capacity(rows.len());
                for row in &cells {
                    match get(row)? {
                        Value::U64(v) => b.append_value(v),
                        Value::Null => b.append_null(),
                        v => return Err(type_error(column, &v)),
                    }
                }
                Arc::new(b.finish())
            }
            Kind::U32 => {
                let mut b = UInt32Builder::with_capacity(rows.len());
                for row in &cells {
                    match get(row)? {
                        Value::U32(v) => b.append_value(v),
                        Value::Null => b.append_null(),
                        v => return Err(type_error(column, &v)),
                    }
                }
                Arc::new(b.finish())
            }
            Kind::Bool => {
                let mut b = BooleanBuilder::with_capacity(rows.len());
                for row in &cells {
                    match get(row)? {
                        Value::Bool(v) => b.append_value(v),
                        Value::Null => b.append_null(),
                        v => return Err(type_error(column, &v)),
                    }
                }
                Arc::new(b.finish())
            }
            Kind::Address | Kind::Hash => {
                let width = if column.kind == Kind::Address { 20 } else { 32 };
                let mut b = FixedSizeBinaryBuilder::with_capacity(rows.len(), width);
                for row in &cells {
                    let res = match get(row)? {
                        Value::Address(a) if width == 20 => b.append_value(a.as_slice()),
                        Value::Hash(h) if width == 32 => b.append_value(h.as_slice()),
                        Value::Null => {
                            b.append_null();
                            Ok(())
                        }
                        v => return Err(type_error(column, &v)),
                    };
                    res.map_err(|e| FactError::Arrow(e.to_string()))?;
                }
                Arc::new(b.finish())
            }
            Kind::Bytes => {
                let mut b = LargeBinaryBuilder::new();
                for row in &cells {
                    match get(row)? {
                        Value::Bytes(v) => b.append_value(v.as_ref()),
                        Value::Null => b.append_null(),
                        v => return Err(type_error(column, &v)),
                    }
                }
                Arc::new(b.finish())
            }
            Kind::Str | Kind::U256 => {
                let mut b = StringBuilder::new();
                for row in &cells {
                    match get(row)? {
                        Value::Str(v) if column.kind == Kind::Str => b.append_value(v),
                        Value::U256(v) if column.kind == Kind::U256 => {
                            b.append_value(v.to_string());
                        }
                        Value::Null => b.append_null(),
                        v => return Err(type_error(column, &v)),
                    }
                }
                Arc::new(b.finish())
            }
            Kind::U32List => {
                let mut b = ListBuilder::new(UInt32Builder::new());
                for row in &cells {
                    match get(row)? {
                        Value::U32List(v) => {
                            for x in v {
                                b.values().append_value(x);
                            }
                            b.append(true);
                        }
                        Value::Null => b.append(false),
                        v => return Err(type_error(column, &v)),
                    }
                }
                Arc::new(b.finish())
            }
        };
        arrays.push(array);
    }
    RecordBatch::try_new(schema::<R>(), arrays).map_err(|e| FactError::Arrow(e.to_string()))
}

/// Read access to one row of a stored batch, by column name.
pub struct RowReader<'a> {
    batch: &'a RecordBatch,
    row: usize,
}

impl<'a> RowReader<'a> {
    #[must_use]
    pub fn new(batch: &'a RecordBatch, row: usize) -> Self {
        Self { batch, row }
    }

    fn column(&self, name: &str) -> Result<&'a ArrayRef, FactError> {
        let index = self
            .batch
            .schema()
            .index_of(name)
            .map_err(|_| FactError::Column {
                column: name.into(),
                reason: "missing".into(),
            })?;
        Ok(self.batch.column(index))
    }

    fn typed<T: 'static>(&self, name: &str) -> Result<Option<&'a T>, FactError> {
        let col = self.column(name)?;
        if col.is_null(self.row) {
            return Ok(None);
        }
        col.as_any()
            .downcast_ref::<T>()
            .map(Some)
            .ok_or_else(|| FactError::Column {
                column: name.into(),
                reason: format!("unexpected type {}", col.data_type()),
            })
    }

    fn required<T>(name: &str, v: Option<T>) -> Result<T, FactError> {
        v.ok_or_else(|| FactError::Column {
            column: name.into(),
            reason: "null in a required column".into(),
        })
    }

    pub fn opt_u64(&self, name: &str) -> Result<Option<u64>, FactError> {
        Ok(self.typed::<UInt64Array>(name)?.map(|a| a.value(self.row)))
    }
    pub fn u64(&self, name: &str) -> Result<u64, FactError> {
        Self::required(name, self.opt_u64(name)?)
    }
    pub fn opt_u32(&self, name: &str) -> Result<Option<u32>, FactError> {
        Ok(self.typed::<UInt32Array>(name)?.map(|a| a.value(self.row)))
    }
    pub fn u32(&self, name: &str) -> Result<u32, FactError> {
        Self::required(name, self.opt_u32(name)?)
    }
    pub fn opt_bool(&self, name: &str) -> Result<Option<bool>, FactError> {
        Ok(self.typed::<BooleanArray>(name)?.map(|a| a.value(self.row)))
    }
    pub fn bool(&self, name: &str) -> Result<bool, FactError> {
        Self::required(name, self.opt_bool(name)?)
    }
    pub fn opt_address(&self, name: &str) -> Result<Option<Address>, FactError> {
        self.typed::<FixedSizeBinaryArray>(name)?
            .map(|a| {
                let v = a.value(self.row);
                if v.len() == 20 {
                    Ok(Address::from_slice(v))
                } else {
                    Err(FactError::Column {
                        column: name.into(),
                        reason: format!("address of {} bytes", v.len()),
                    })
                }
            })
            .transpose()
    }
    pub fn address(&self, name: &str) -> Result<Address, FactError> {
        Self::required(name, self.opt_address(name)?)
    }
    pub fn opt_hash(&self, name: &str) -> Result<Option<B256>, FactError> {
        self.typed::<FixedSizeBinaryArray>(name)?
            .map(|a| {
                let v = a.value(self.row);
                if v.len() == 32 {
                    Ok(B256::from_slice(v))
                } else {
                    Err(FactError::Column {
                        column: name.into(),
                        reason: format!("hash of {} bytes", v.len()),
                    })
                }
            })
            .transpose()
    }
    pub fn hash(&self, name: &str) -> Result<B256, FactError> {
        Self::required(name, self.opt_hash(name)?)
    }
    pub fn opt_bytes(&self, name: &str) -> Result<Option<Bytes>, FactError> {
        Ok(self
            .typed::<LargeBinaryArray>(name)?
            .map(|a| Bytes::copy_from_slice(a.value(self.row))))
    }
    pub fn bytes(&self, name: &str) -> Result<Bytes, FactError> {
        Self::required(name, self.opt_bytes(name)?)
    }
    pub fn opt_str(&self, name: &str) -> Result<Option<String>, FactError> {
        Ok(self
            .typed::<StringArray>(name)?
            .map(|a| a.value(self.row).to_string()))
    }
    pub fn str(&self, name: &str) -> Result<String, FactError> {
        Self::required(name, self.opt_str(name)?)
    }
    pub fn opt_u256(&self, name: &str) -> Result<Option<U256>, FactError> {
        self.opt_str(name)?
            .map(|s| {
                s.parse::<U256>().map_err(|e| FactError::Column {
                    column: name.into(),
                    reason: format!("not a decimal u256: {e}"),
                })
            })
            .transpose()
    }
    pub fn u256(&self, name: &str) -> Result<U256, FactError> {
        Self::required(name, self.opt_u256(name)?)
    }
    pub fn opt_u32_list(&self, name: &str) -> Result<Option<Vec<u32>>, FactError> {
        let Some(list) = self.typed::<ListArray>(name)? else {
            return Ok(None);
        };
        let inner = list.value(self.row);
        let values = inner
            .as_any()
            .downcast_ref::<UInt32Array>()
            .ok_or_else(|| FactError::Column {
                column: name.into(),
                reason: "list of non-u32".into(),
            })?;
        Ok(Some(values.iter().map(|v| v.unwrap_or(0)).collect()))
    }
    pub fn u32_list(&self, name: &str) -> Result<Vec<u32>, FactError> {
        Self::required(name, self.opt_u32_list(name)?)
    }
}

/// Rows of a batch.
///
/// # Errors
/// Returns an error when the batch does not hold this row type.
pub fn from_record_batch<R: Row>(batch: &RecordBatch) -> Result<Vec<R>, FactError> {
    (0..batch.num_rows())
        .map(|row| R::read(&RowReader::new(batch, row)))
        .collect()
}

/// Encode rows as a Parquet file (zstd).
///
/// # Errors
/// Returns an error when encoding fails.
pub fn to_parquet<R: Row>(rows: &[R]) -> Result<Vec<u8>, FactError> {
    let batch = to_record_batch(rows)?;
    let props = WriterProperties::builder()
        .set_compression(Compression::ZSTD(
            ZstdLevel::try_new(3).expect("valid level"),
        ))
        .set_max_row_group_row_count(Some(64 * 1024))
        .build();
    let mut out = Vec::new();
    let mut writer = ArrowWriter::try_new(&mut out, batch.schema(), Some(props))
        .map_err(|e| FactError::Parquet(e.to_string()))?;
    writer
        .write(&batch)
        .map_err(|e| FactError::Parquet(e.to_string()))?;
    writer
        .close()
        .map_err(|e| FactError::Parquet(e.to_string()))?;
    Ok(out)
}

/// Read every record batch of a Parquet file.
///
/// # Errors
/// Returns an error when the bytes are not a readable Parquet file.
pub fn read_parquet_batches(bytes: Vec<u8>) -> Result<Vec<RecordBatch>, FactError> {
    let reader = ParquetRecordBatchReaderBuilder::try_new(bytes::Bytes::from(bytes))
        .map_err(|e| FactError::Parquet(e.to_string()))?
        .build()
        .map_err(|e| FactError::Parquet(e.to_string()))?;
    reader
        .map(|b| b.map_err(|e| FactError::Arrow(e.to_string())))
        .collect()
}

/// Decode rows from a Parquet file written by [`to_parquet`].
///
/// # Errors
/// Returns an error when the file cannot be read or holds another table.
pub fn from_parquet<R: Row>(bytes: Vec<u8>) -> Result<Vec<R>, FactError> {
    let mut rows = Vec::new();
    for batch in read_parquet_batches(bytes)? {
        rows.extend(from_record_batch::<R>(&batch)?);
    }
    Ok(rows)
}

/// Content id of rows: blake3 over a length-prefixed encoding of every cell.
///
/// Independent of the Parquet encoder, so upgrading the Parquet library never
/// makes an unchanged partition look different.
#[must_use]
pub fn rows_content_id<R: Row>(rows: &[R]) -> String {
    let mut h = blake3::Hasher::new();
    h.update(R::TABLE.as_bytes());
    for c in R::columns() {
        h.update(c.name.as_bytes());
        h.update(&[c.kind as u8, u8::from(c.nullable)]);
    }
    h.update(&(rows.len() as u64).to_be_bytes());
    for row in rows {
        for v in row.values() {
            hash_value(&mut h, &v);
        }
    }
    format!("blake3:{}", h.finalize().to_hex())
}

fn hash_value(h: &mut blake3::Hasher, v: &Value) {
    let mut put = |tag: u8, bytes: &[u8]| {
        h.update(&[tag]);
        h.update(&(bytes.len() as u64).to_be_bytes());
        h.update(bytes);
    };
    match v {
        Value::Null => put(0, &[]),
        Value::U64(x) => put(1, &x.to_be_bytes()),
        Value::U32(x) => put(2, &x.to_be_bytes()),
        Value::Bool(x) => put(3, &[u8::from(*x)]),
        Value::Address(x) => put(4, x.as_slice()),
        Value::Hash(x) => put(5, x.as_slice()),
        Value::Bytes(x) => put(6, x),
        Value::Str(x) => put(7, x.as_bytes()),
        Value::U256(x) => put(8, &x.to_be_bytes::<32>()),
        Value::U32List(x) => {
            let flat: Vec<u8> = x.iter().flat_map(|n| n.to_be_bytes()).collect();
            put(9, &flat);
        }
    }
}
