# Roadmap

From the [design doc](https://claude.ai/artifact/LijRQru557vsP6P7BVtXr6). The
principle: **nothing above query costs is spent until a buyer and an accuracy
number exist.** Phase timings are planning targets for one person.

## Phase 0: prove it (weeks 1–4, query costs only)

No node. BigQuery plus RPC.

- [x] Findings schema, bytecode analysis, rules classifier v0, evaluation gate in CI
- [ ] Label 500 contracts across 10 families (`eval/`)
- [ ] Classify every contract deployed on Ethereum and Base in the last 90 days
- [ ] Hand-write 20 contract explainers for unverified contracts
- [ ] Extract one month of traces with cryo; measure size and reprocess time
- [ ] Upgrade `hypersync-client` to 2.x and drop the RUSTSEC-2025-0143 exception in `deny.toml`

**Gate 1, before buying hardware:** one buyer commits to pay, and ≥90% precision on the evaluation set.

## Phase 1: own the data (months 2–4, about €612/month)

Reth archive on a Hetzner AX162; cryo backfill to Parquet; ClickHouse fact
tables; tip follower with reorg handling; pre-merge era copied once into own storage.

**Gate 2:** full-history reprocess under 24 hours; tip lag under 1 minute.

## Phase 2: ship (months 4–8, +€257/month API box)

Explainer API with MCP; x402 pay-per-call; daily new-deployment family feed;
public evaluation scores; one published investigation a month.

**Gate 3:** revenue covers infrastructure cost; buyers renew a second month.

## Phase 3: expand (month 8 onward)

Base archive; Arbitrum and others; streaming alerts; case-level mixer linkage as research only.

## Hypotheses to test before spending money

| # | Hypothesis | Pass condition | Status |
| --- | --- | --- | --- |
| H1 | Demand | 20 hand-written explainers sent to 15 named teams: ≥3 ask for more, 1 commits to pay | Not started |
| H2 | Accuracy | 500 hand labels across 10 families: 90% precision on family labels, every miss explained | Harness ready, 0 labels |
| H3 | Novelty | Last 90 days of deployments on Ethereum and Base: ≥1 harmful family GoPlus and Etherscan do not flag | Not started |
| H4 | Data cost | One month of traces via cryo: full reprocess under 24 h on one AX162 | Not started |
| H5 | Agent pull | Explainer behind x402 for 30 days with no sales: organic paid calls from agents not contacted | Not started |

Buy the archive server only after H1 and H2 pass.

## Not doing

- Address attribution to real people or entities (needs off-chain data the incumbents own).
- Mixer linkage as a product (research and credibility only).
- Any label that calls an address criminal.
