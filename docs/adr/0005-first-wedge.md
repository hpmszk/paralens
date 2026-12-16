# 0005. First product: evidence-backed explanations of unverified contracts

Status: Accepted
Date: 2026-12-12

## Context

More than 99% of Ethereum contracts are not open source. Incumbents label
known entities; few explain what an unknown bytecode does, and none found in
the research does so with transaction evidence. Mixer analysis and attribution
to real people are weak first targets: mixers are a small share of illicit
flows, and attribution needs off-chain data the incumbents own.

## Decision

- Sell one thing first: an API that answers "what does this address do, and
  how do you know?", plus a daily feed of newly deployed contract families
  from the same engine.
- Buyers: agent frameworks, wallet security teams, auditors, DeFi integrators.
- Scope: Ethereum and Base.
- Mixer and laundering analysis is published research, not product.
- Do not compete on address attribution.

## Consequences

- Contract intelligence (`crates/contract/bytecode`, `crates/contract/classify`) comes before
  address profiling and flow tracing.
- Pricing follows the market: x402 pay-per-call for agents, a monthly plan for teams.
