//! Transaction classifier core: types, parser, graph, metadata, classifier.
//!
//! Self-contained pipeline: raw data → graph → enrichment → classification.

pub mod classifier;
pub mod error;
pub mod graph;
pub mod metadata;
pub mod parser;
pub mod types;

pub use classifier::{Classification, ClassificationEngine, ClassificationResult, Evidence};
pub use error::{Error, Result};
pub use graph::FlowAnalysis;
pub use metadata::{ChainConfig, MetadataLoader, MetadataRegistry, TransactionEnricher};
pub use types::{
    Address, Amount, Asset, AssetId, BlockNumber, Hash, Transfer, TransactionContext,
    TransferSource,
};

// Re-export raw and builder types for pipeline usage
pub use graph::builder::{GraphBuilder, RawTransaction};
pub use parser::events::{RawLog, TransferEvent};
pub use parser::traces::{NativeTransfer, RawTrace};
