//! Versioned jobs, their runner, and the findings store (ADR 0001,
//! `docs/architecture/derivation.md`).
//!
//! A job reads one partition's facts, decoded facts and features, and returns
//! findings. The runner owns every write. Rerunning a job version over a
//! partition must give byte-identical output: the runner compares content ids
//! and refuses a different result, which makes "change the logic, bump the
//! version" a checked property.

pub mod store;

use std::collections::BTreeMap;
use std::path::Path;

use alloy_primitives::{Address, Bytes};
use async_trait::async_trait;
use paralens_facts::{BlockRange, Contract, FactError, FactStore};
use paralens_features::{ApprovedPull, ContractActivity};
use paralens_findings::{Finding, Producer, Subject};

pub use store::{FindingsIndex, FindingsStore, ServedJob, Serving};

#[derive(Debug, thiserror::Error)]
pub enum JobError {
    #[error(transparent)]
    Facts(#[from] FactError),
    #[error("code source: {0}")]
    Code(String),
    #[error("{job}@{version} produced different findings for {range} than the stored run (stored {stored}, new {new}); bump the job version when its output changes")]
    NonDeterministic {
        job: String,
        version: String,
        range: BlockRange,
        stored: String,
        new: String,
    },
    #[error("findings store: {0}")]
    Store(String),
}

/// Runtime code at a finalized block. Code at a finalized block never
/// changes, so a job reading it stays a pure function of its inputs.
#[async_trait]
pub trait CodeSource: Send + Sync {
    /// # Errors
    /// Returns a description of the failure.
    async fn code_at(&self, address: Address, block: u64) -> Result<Bytes, String>;
}

/// A fixed map of code, for tests and offline runs.
#[derive(Debug, Default, Clone)]
pub struct StaticCode(pub BTreeMap<Address, Bytes>);

#[async_trait]
impl CodeSource for StaticCode {
    async fn code_at(&self, address: Address, _block: u64) -> Result<Bytes, String> {
        Ok(self.0.get(&address).cloned().unwrap_or_default())
    }
}

/// Everything a job may read for one partition.
#[derive(Debug, Clone)]
pub struct JobInput {
    pub chain_id: u64,
    pub range: BlockRange,
    pub contracts: Vec<Contract>,
    pub activity: Vec<ContractActivity>,
    pub pulls: Vec<ApprovedPull>,
    /// Code at `range.last()` for the addresses the job asked for.
    pub code: BTreeMap<Address, Bytes>,
}

/// A versioned job.
pub trait Job: Send + Sync {
    fn name(&self) -> &'static str;
    fn version(&self) -> &'static str;

    fn producer(&self) -> Producer {
        Producer {
            job: self.name().into(),
            version: self.version().into(),
        }
    }

    /// Addresses whose code (at the partition's last block) the job needs.
    fn code_needed(&self, _input: &JobInput) -> Vec<Address> {
        Vec::new()
    }

    /// Whether the job reads features (`activity`, `pulls`): the runner then
    /// refuses a partition whose features were not built.
    fn needs_features(&self) -> bool {
        false
    }

    /// Findings for this partition, in any order (the runner sorts them).
    fn run(&self, input: &JobInput) -> Vec<Finding>;
}

/// `classify.rules` over the contracts deployed in the partition, using
/// the code recorded at deployment. A clone is classified through its
/// implementation's code, read at the partition's last block.
#[derive(Debug, Default, Clone, Copy)]
pub struct RulesJob;

impl RulesJob {
    fn implementations(input: &JobInput) -> std::collections::BTreeSet<Address> {
        let mut seen = std::collections::BTreeSet::new();
        input
            .contracts
            .iter()
            .filter(|c| !c.code.is_empty() && seen.insert(c.code_hash))
            .filter_map(|c| {
                paralens_bytecode::proxy::detect(&c.code).and_then(|p| p.fixed_implementation())
            })
            .collect()
    }
}

impl Job for RulesJob {
    fn name(&self) -> &'static str {
        paralens_classify::rules::JOB
    }
    fn version(&self) -> &'static str {
        paralens_classify::rules::VERSION
    }
    fn code_needed(&self, input: &JobInput) -> Vec<Address> {
        Self::implementations(input).into_iter().collect()
    }
    fn run(&self, input: &JobInput) -> Vec<Finding> {
        let mut cache: BTreeMap<alloy_primitives::B256, paralens_bytecode::Analysis> =
            BTreeMap::new();
        let implementations: BTreeMap<Address, paralens_bytecode::Analysis> = input
            .code
            .iter()
            .filter(|(_, code)| !code.is_empty())
            .map(|(a, code)| (*a, paralens_bytecode::analyze(code)))
            .collect();
        input
            .contracts
            .iter()
            .filter_map(|c| {
                if c.code.is_empty() {
                    return None;
                }
                let analysis = cache
                    .entry(c.code_hash)
                    .or_insert_with(|| paralens_bytecode::analyze(&c.code));
                let subject = Subject {
                    chain_id: input.chain_id,
                    address: c.address,
                };
                match analysis
                    .proxy
                    .and_then(|p| p.fixed_implementation())
                    .and_then(|a| implementations.get(&a))
                {
                    // The implementation is read at the partition's last
                    // block, so that is the finding's block too.
                    Some(implementation) => paralens_classify::rules::classify_clone(
                        subject,
                        analysis,
                        implementation,
                        Some(c.factory),
                        input.range.last(),
                    ),
                    None => paralens_classify::rules::classify_analysis(
                        subject,
                        analysis,
                        c.block_number,
                    ),
                }
            })
            .collect()
    }
}

/// `classify.behaviour` over the partition's approved pulls.
#[derive(Debug, Default, Clone, Copy)]
pub struct BehaviourJob;

impl Job for BehaviourJob {
    fn name(&self) -> &'static str {
        paralens_classify::behaviour::JOB
    }
    fn version(&self) -> &'static str {
        paralens_classify::behaviour::VERSION
    }
    fn needs_features(&self) -> bool {
        true
    }
    fn code_needed(&self, input: &JobInput) -> Vec<Address> {
        input
            .activity
            .iter()
            .filter(|a| paralens_classify::behaviour::is_candidate(a))
            .map(|a| a.address)
            .collect()
    }
    fn run(&self, input: &JobInput) -> Vec<Finding> {
        let as_of = input.range.last();
        input
            .activity
            .iter()
            .filter(|a| paralens_classify::behaviour::is_candidate(a))
            .filter_map(|a| {
                let code = input.code.get(&a.address)?;
                paralens_classify::behaviour::assess(
                    Subject {
                        chain_id: input.chain_id,
                        address: a.address,
                    },
                    &paralens_bytecode::analyze(code),
                    a,
                    &input.pulls,
                    as_of,
                )
            })
            .collect()
    }
}

/// Look a job up by name.
#[must_use]
pub fn job_by_name(name: &str) -> Option<Box<dyn Job>> {
    match name {
        n if n == paralens_classify::rules::JOB => Some(Box::new(RulesJob)),
        n if n == paralens_classify::behaviour::JOB => Some(Box::new(BehaviourJob)),
        _ => None,
    }
}

/// Names of every job.
#[must_use]
pub fn all_jobs() -> Vec<Box<dyn Job>> {
    vec![Box::new(RulesJob), Box::new(BehaviourJob)]
}

/// Did a run write findings, or find the identical run already stored?
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunOutcome {
    Written { findings: usize, content_id: String },
    AlreadyPresent { findings: usize, content_id: String },
}

/// Run `job` over one partition and store its findings.
///
/// Needs the partition's `contracts` facts and, for jobs that read features,
/// its features (`paralens features build`).
///
/// # Errors
/// Returns missing-input, code-source and store errors, and
/// [`JobError::NonDeterministic`] when a stored run of the same version differs.
pub async fn run_partition(
    job: &dyn Job,
    facts: &FactStore,
    root: &Path,
    range: BlockRange,
    code: &dyn CodeSource,
) -> Result<RunOutcome, JobError> {
    let ds = facts.dataset();
    let contracts: Vec<Contract> = ds.read(range)?;
    let features = paralens_features::dataset(root, facts.chain_id());
    let (activity, pulls) = if features.manifest("contract_activity", range)?.is_some() {
        (features.read(range)?, features.read(range)?)
    } else {
        (Vec::new(), Vec::new())
    };
    let mut input = JobInput {
        chain_id: facts.chain_id(),
        range,
        contracts,
        activity,
        pulls,
        code: BTreeMap::new(),
    };
    let needed = job.code_needed(&input);
    if job.needs_features() && features.manifest("contract_activity", range)?.is_none() {
        return Err(JobError::Store(format!(
            "{} needs features for {range}; run `paralens features build` first",
            job.name()
        )));
    }
    for address in needed {
        let c = code
            .code_at(address, range.last())
            .await
            .map_err(JobError::Code)?;
        input.code.insert(address, c);
    }
    let mut findings = job.run(&input);
    for f in &findings {
        if f.producer() != &job.producer() {
            return Err(JobError::Store(format!(
                "{} returned a finding produced by {}@{}",
                job.name(),
                f.producer().job,
                f.producer().version
            )));
        }
    }
    findings.sort_by(|a, b| {
        (
            a.subject().chain_id,
            a.subject().address,
            a.family().as_str(),
            a.id().as_str().to_string(),
        )
            .cmp(&(
                b.subject().chain_id,
                b.subject().address,
                b.family().as_str(),
                b.id().as_str().to_string(),
            ))
    });
    let mut inputs = BTreeMap::new();
    if let Some(m) = ds.manifest("contracts", range)? {
        inputs.insert("contracts".to_string(), m.content_id);
    }
    if let Some(m) = features.manifest("approved_pulls", range)? {
        inputs.insert("approved_pulls".to_string(), m.content_id);
    }
    if !input.code.is_empty() {
        inputs.insert("code_block".to_string(), range.last().to_string());
    }
    FindingsStore::new(root).write(job, facts.chain_id(), range, &findings, inputs)
}

#[cfg(test)]
mod tests;
