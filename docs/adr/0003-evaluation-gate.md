# 0003. A classifier version ships only if it matches or beats the last

Status: Accepted
Date: 2026-12-12

## Context

Without a labelled evaluation set, a risk score is an opinion. The gate is the
part of the architecture most likely to be skipped and the part that makes
findings sellable.

## Decision

- The hand-labelled set lives in the repository (`eval/`), with each labelled
  contract's bytecode stored and pinned to a block, so evaluation is offline
  and deterministic.
- `eval/baseline.json` stores the last approved version's *predictions*, not
  its score. The gate re-scores the baseline on today's labels, so adding
  labels never makes the comparison unfair.
- CI fails a pull request when the current classifier
  1. gets wrong, or abstains on, any labelled contract the baseline got right; or
  2. has lower precision than the baseline on the same labels.
- Approving a new baseline (`paralens eval bless`) is a reviewed change in the
  same pull request as the classifier change.
- Precision ranks ahead of coverage: abstaining is always allowed.

## Consequences

- The rules classifier abstains rather than guesses.
- Every PR shows precision, coverage, label count and every miss in its CI summary.
- Gate 1's accuracy condition (≥500 labels, ≥90% precision) is reported on
  every run but does not fail CI while the set is being built.
