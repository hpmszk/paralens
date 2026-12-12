## What and why

<!-- One or two sentences. Link the roadmap item or hypothesis (H1–H5) this moves. -->

## Checklist

- [ ] `scripts/ci-local.sh` passes
- [ ] Classifier output changed? The rules `VERSION` is bumped and `eval/baseline.json` re-blessed in this PR
- [ ] Findings wire format changed? ADR 0002 updated and a migration note added
- [ ] New family? Added to `Family`, described in `eval/README.md`, with labelled examples
- [ ] A decision that is expensive to reverse? New ADR in `docs/adr/`
