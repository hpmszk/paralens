use crate::core::classifier::evidence::Evidence;
use crate::core::graph::analysis::FlowAnalysis;
use crate::core::metadata::registry::MetadataRegistry;
use crate::core::types::TransactionContext;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Classification {
    pub pattern: String,
    pub name: String,
    pub confidence: f64,
    pub evidence: Vec<Evidence>,
    pub summary: String,
}

impl Classification {
    pub fn new(
        pattern: impl Into<String>,
        name: impl Into<String>,
        summary: impl Into<String>,
    ) -> Self {
        Self {
            pattern: pattern.into(),
            name: name.into(),
            confidence: 1.0,
            evidence: Vec::new(),
            summary: summary.into(),
        }
    }

    pub fn with_confidence(mut self, confidence: f64) -> Self {
        self.confidence = confidence.clamp(0.0, 1.0);
        self
    }

    pub fn with_evidence(mut self, evidence: Evidence) -> Self {
        self.evidence.push(evidence);
        self
    }

    pub fn add_evidence(&mut self, evidence: Evidence) {
        self.evidence.push(evidence);
    }
}

pub trait PatternMatcher: Send + Sync {
    fn id(&self) -> &str;
    fn name(&self) -> &str;
    fn priority(&self) -> u32 {
        100
    }
    fn matches(
        &self,
        ctx: &TransactionContext,
        registry: &MetadataRegistry,
        analysis: &FlowAnalysis,
    ) -> Option<Classification>;
}
