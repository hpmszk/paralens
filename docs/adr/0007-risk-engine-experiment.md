# 0007. Test an independent liquidation-risk engine before choosing the next product

Status: Proposed
Date: 2026-12-26

## Context

ParaLens went on hold on 2026-12-14 (`docs/PLAN.md`). The proposed new
direction is risk intelligence: say how close a leveraged account is to
liquidation, and prove it. The verification kernel, the position accounting
and the lending decoders fit that work. Nothing in the repository computed a
maintenance margin or a liquidation price.

The direction rests on one technical claim that can be tested cheaply: that an
outsider can reproduce a venue's risk figures from public state.

## Decision

1. Add `crates/risk`, with Hyperliquid as the first venue, and measure it. The
   method and results are in `crates/risk/README.md`.
2. A venue's own risk figure is a `Claimed` value whose authority type has no
   values. It can be compared with ours and can never feed into ours.
3. Refuse what is not modelled (portfolio margin, unknown account modes,
   histories that do not reconcile). A refusal is counted and shown.
4. Captures join addresses to liquidation prices. They stay in `tmp/`, and
   nothing published from this crate names an address.
5. ADR 0005 stands. This record does not pick the next product; a demand test
   does.

## Consequences

- No spending: the public API is free and no archive node is needed (ADR 0004).
- Hyperliquid can change its rules without notice. A drop in agreement is the
  signal, so the check has to be rerun, not run once.
- The next venue is an EVM lending protocol, where the transaction engine can
  supply the evidence that Hyperliquid's API cannot.
