//! The findings store: append-only JSONL partitions per job version, and the
//! read-side index of the versions listed in `serving.json`.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use alloy_primitives::Address;
use paralens_facts::store::own_inputs;
use paralens_facts::BlockRange;
use paralens_findings::Finding;
use serde::{Deserialize, Serialize};

use crate::{Job, JobError, RunOutcome};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FindingsManifest {
    pub job: String,
    pub version: String,
    pub chain_id: u64,
    pub start: u64,
    pub end: u64,
    pub findings: u64,
    pub content_id: String,
    #[serde(default)]
    pub inputs: BTreeMap<String, String>,
    pub written_at_unix: u64,
}

pub struct FindingsStore {
    root: PathBuf,
}

fn stem(range: BlockRange) -> String {
    format!("{:012}_{:012}", range.start, range.end)
}

fn io(path: &Path, e: std::io::Error) -> JobError {
    JobError::Store(format!("{}: {e}", path.display()))
}

fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), JobError> {
    let dir = path.parent().expect("findings paths have a parent");
    fs::create_dir_all(dir).map_err(|e| io(dir, e))?;
    let tmp = path.with_extension(format!("tmp-{}", std::process::id()));
    fs::write(&tmp, bytes).map_err(|e| io(&tmp, e))?;
    fs::rename(&tmp, path).map_err(|e| io(path, e))
}

/// Canonical JSONL: one canonical-JSON finding per line.
fn encode(findings: &[Finding]) -> Result<Vec<u8>, JobError> {
    let mut out = Vec::new();
    for f in findings {
        let line = paralens_verify::determinism::canonical_json(f)
            .map_err(|e| JobError::Store(e.to_string()))?;
        out.extend(line);
        out.push(b'\n');
    }
    Ok(out)
}

impl FindingsStore {
    #[must_use]
    pub fn new(root: &Path) -> Self {
        Self {
            root: root.join("findings"),
        }
    }

    fn dir(&self, job: &str, version: &str, chain_id: u64) -> PathBuf {
        self.root.join(job).join(version).join(chain_id.to_string())
    }

    /// Write one partition of a job's findings (sorted by the caller).
    ///
    /// # Errors
    /// Returns [`JobError::NonDeterministic`] if a different result is already stored.
    pub fn write(
        &self,
        job: &dyn Job,
        chain_id: u64,
        range: BlockRange,
        findings: &[Finding],
        mut inputs: BTreeMap<String, String>,
    ) -> Result<RunOutcome, JobError> {
        let bytes = encode(findings)?;
        let content_id = format!("blake3:{}", blake3::hash(&bytes).to_hex());
        let dir = self.dir(job.name(), job.version(), chain_id);
        let manifest_path = dir.join(format!("{}.manifest.json", stem(range)));
        if let Ok(existing) = fs::read(&manifest_path) {
            let m: FindingsManifest =
                serde_json::from_slice(&existing).map_err(|e| JobError::Store(e.to_string()))?;
            if m.content_id == content_id {
                return Ok(RunOutcome::AlreadyPresent {
                    findings: findings.len(),
                    content_id,
                });
            }
            // Different inputs (an upstream coverage upgrade): the stored run
            // is stale and is replaced. Same inputs, different output: a bug.
            if own_inputs(&m.inputs) == own_inputs(&inputs) {
                return Err(JobError::NonDeterministic {
                    job: job.name().into(),
                    version: job.version().into(),
                    range,
                    stored: m.content_id,
                    new: content_id,
                });
            }
            inputs.insert("supersedes".into(), m.content_id);
        }
        write_atomic(&dir.join(format!("{}.jsonl", stem(range))), &bytes)?;
        let manifest = FindingsManifest {
            job: job.name().into(),
            version: job.version().into(),
            chain_id,
            start: range.start,
            end: range.end,
            findings: findings.len() as u64,
            content_id: content_id.clone(),
            inputs,
            written_at_unix: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_secs()),
        };
        write_atomic(
            &manifest_path,
            &serde_json::to_vec_pretty(&manifest).map_err(|e| JobError::Store(e.to_string()))?,
        )?;
        Ok(RunOutcome::Written {
            findings: findings.len(),
            content_id,
        })
    }

    /// Every stored finding of one job version on one chain, in partition order.
    ///
    /// # Errors
    /// Returns read or parse errors.
    pub fn read_all(
        &self,
        job: &str,
        version: &str,
        chain_id: u64,
    ) -> Result<Vec<Finding>, JobError> {
        let dir = self.dir(job, version, chain_id);
        let mut files: Vec<PathBuf> = match fs::read_dir(&dir) {
            Ok(entries) => entries
                .filter_map(Result::ok)
                .map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|x| x == "jsonl"))
                .collect(),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(io(&dir, e)),
        };
        files.sort();
        let mut out = Vec::new();
        for path in files {
            // Only committed partitions (manifest present) are read.
            let committed = path.with_extension("manifest.json");
            if !committed.exists() {
                continue;
            }
            let text = fs::read_to_string(&path).map_err(|e| io(&path, e))?;
            for line in text.lines().filter(|l| !l.trim().is_empty()) {
                out.push(
                    serde_json::from_str(line)
                        .map_err(|e| JobError::Store(format!("{}: {e}", path.display())))?,
                );
            }
        }
        Ok(out)
    }
}

/// A job version the API serves.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ServedJob {
    pub job: String,
    pub version: String,
}

/// `serving.json`: which job versions the read side serves. Changed only in
/// a pull request, after the evaluation gate passes for the new version.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Serving {
    pub jobs: Vec<ServedJob>,
}

impl Serving {
    /// The current version of every job.
    #[must_use]
    pub fn current() -> Self {
        Self {
            jobs: crate::all_jobs()
                .iter()
                .map(|j| ServedJob {
                    job: j.name().into(),
                    version: j.version().into(),
                })
                .collect(),
        }
    }

    /// Read `serving.json`, or the current versions when there is none.
    ///
    /// # Errors
    /// Returns parse errors.
    pub fn load(path: &Path) -> Result<Self, JobError> {
        match fs::read(path) {
            Ok(bytes) => serde_json::from_slice(&bytes)
                .map_err(|e| JobError::Store(format!("{}: {e}", path.display()))),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::current()),
            Err(e) => Err(io(path, e)),
        }
    }
}

/// Served findings indexed by subject.
#[derive(Debug, Clone, Default)]
pub struct FindingsIndex {
    by_subject: BTreeMap<(u64, Address), Vec<Finding>>,
    pub served: Vec<ServedJob>,
}

impl FindingsIndex {
    /// Load every served job version for `chains`.
    ///
    /// # Errors
    /// Returns store errors.
    pub fn load(root: &Path, serving: &Serving, chains: &[u64]) -> Result<Self, JobError> {
        let store = FindingsStore::new(root);
        let mut index = Self {
            served: serving.jobs.clone(),
            ..Self::default()
        };
        for served in &serving.jobs {
            for chain in chains {
                for f in store.read_all(&served.job, &served.version, *chain)? {
                    index.insert(f);
                }
            }
        }
        Ok(index)
    }

    pub fn insert(&mut self, f: Finding) {
        let s = f.subject();
        let list = self.by_subject.entry((s.chain_id, s.address)).or_default();
        if !list.iter().any(|x| x.id() == f.id()) {
            list.push(f);
        }
    }

    /// Findings about one subject, from every served job. Disagreeing jobs
    /// are returned side by side, never merged.
    #[must_use]
    pub fn get(&self, chain_id: u64, address: Address) -> &[Finding] {
        self.by_subject
            .get(&(chain_id, address))
            .map_or(&[], Vec::as_slice)
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.by_subject.values().map(Vec::len).sum()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.by_subject.is_empty()
    }
}
