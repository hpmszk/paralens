# Architecture decision records

One short file per decision that would be expensive to reverse. Number them in
order; never rewrite an accepted one. To change a decision, add a new record
that supersedes it and mark the old one `Superseded by NNNN`.

| # | Decision | Status |
| --- | --- | --- |
| [0001](0001-immutable-facts-versioned-jobs.md) | Facts are immutable; every label is a versioned, replayable job | Accepted |
| [0002](0002-findings-schema.md) | Findings state their basis, carry evidence, and never name people | Accepted |
| [0003](0003-evaluation-gate.md) | A classifier version ships only if it matches or beats the last | Accepted |
| [0004](0004-gated-spending.md) | No hardware before Gate 1 | Accepted |
| [0005](0005-first-wedge.md) | First product: evidence-backed explanations of unverified contracts | Accepted |
| [0006](0006-taxonomy-dimensions.md) | A finding answers what the code is, what it can do, and what it did | Accepted |
| [0007](0007-risk-engine-experiment.md) | Test an independent liquidation-risk engine before choosing the next product | Proposed |

Template:

```markdown
# NNNN. Title

Status: Proposed | Accepted | Superseded by NNNN
Date: YYYY-MM-DD

## Context
## Decision
## Consequences
```
