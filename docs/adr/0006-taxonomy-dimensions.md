# 0006. A finding answers what the code is, what it can do, and what it did

Status: Accepted
Date: 2026-12-14

## Context

ADR 0002 gave findings one closed `Family`. Running the full pipeline over a
day of Ethereum and an hour of Base (2026-12-12) showed where that falls short:

- The rules named a structure for most new contracts, but most of those
  answers were "a proxy". Following clones (rules 0.4.0) helped, yet many of
  the implementations behind them matched no family: 3,736 Base clones run the
  Zodiac Roles module, 834 Ethereum clones are custodial deposit forwarders,
  6,597 Ethereum contracts were data blobs.
- `drainer` and `honeypot` sit in the same enum as `erc20_token`, but they
  answer a different question (what a contract did, inferred from
  transactions) than the rest (what the code is, observed in bytes).
- A contract that matches no family got no finding at all, even when its code
  plainly has an owner who can pause or mint. That is the part a risk buyer
  wants most.

A proposal reviewed for this ADR suggested about fifty more families and five
dimensions: entity type, capabilities and behaviour, risk characteristics,
protocol affiliation, and evidence. It also suggested subjects other than
contracts, and relationships between entities.

## Decision

1. **Three questions, kept apart.**
   - *What the code is*: `Family` with `Dimension::Code`. Observed from bytecode.
   - *What it did*: `Family` with `Dimension::Behaviour` (`drainer`,
     `honeypot`). Inferred from transactions, with a confidence. They stay in
     `Family` so no stored finding or wire name changes; `Family::dimension()`
     says which question a family answers, and the API never lets a behaviour
     finding hide the structural one.
   - *What it can do*: a new `Capability` list on the finding (`has_owner`,
     `role_access`, `mint`, `pause`, `blocklist`, `upgrade`, `flash_loan`,
     `permit`, `self_destruct`, `deploys_contracts`). Each is an entry point in
     the dispatcher or an instruction in the code, cited by code hash. A
     capability says the mechanism exists, never who may use it.

2. **"Risk characteristics" are capabilities, not a fourth label.** "Privileged
   control" is `has_owner` plus `pause`, `mint`, `blocklist` or `upgrade`,
   each checkable in the bytes. A risk *judgement* ("dangerous", "malicious")
   would name intent, which ADR 0002 forbids.

3. **A family only with a detector and data behind it.** Ten families were
   added in rules 0.5.0. Each has an exact rule and was checked against public
   reference contracts (`crates/contract/classify/tests/live_signatures.md`):
   - Found in the 2026-12-12 data: `wallet_module`, `deposit_forwarder`,
     `escrow`, `data_store`, `delegated_account`.
   - Standard interfaces people ask about: `tokenized_vault` (ERC-4626),
     `timelock`, `governance`, `price_feed`, `entry_point`.

   ERC-4337 accounts map to the existing `smart_wallet`. The other proposed
   families (`staking`, `bridge`, `oracle` beyond price feeds, `vesting`,
   `nft_marketplace`, …) have no standard interface that proves them from
   bytecode. They wait until a rule can prove them, or until behaviour can.

4. **No family is not no finding.** Code that matches no family but shows
   capabilities gets an `unknown` finding carrying them. The eval gate already
   treats `unknown` as abstaining, so this cannot hide a regression.

5. **Fixed with it:** an implementation that can upgrade itself (UUPS) reads
   the EIP-1967 slot and uses `DELEGATECALL`, so it was called an
   `upgradeable_proxy`. A full interface match now wins; the
   `upgrade` capability records the rest. The Coinbase Smart Wallet
   implementation is now `smart_wallet`.

## Not done, and why

- **Subjects other than contracts** (EOAs, transactions, clusters, protocols).
  `Subject` stays `{chain_id, address}`. An EIP-7702 account fits it already
  (`delegated_account`). Transaction and cluster subjects need their own
  evidence rules and a wire change; they come with the jobs that produce them.
- **Protocol affiliation** ("this is Aave"). Code-hash matches against a
  curated list of deployments are a claim about who deployed what. That list
  is human work, like labels, and a lookalike shows why it must be careful: a
  homoglyph "USDT" was 7 contracts and 68,173 fake transfers in one day.
- **Relationships** as a first-class store. Findings already cite the
  implementation a clone runs and the creator that made a helper. A graph of
  "this owner controls 15 contracts" needs owner reads at a block and is the
  address-intelligence work in the roadmap.
- **Labels for both dimensions.** A subject has one label today. Scoring a
  behaviour job against code labels, or both against one subject, is open.

## Consequences

- Wire format: `capabilities` is omitted when empty, so findings without it
  keep their bytes and ids (`wire_format_is_pinned` unchanged). Findings with
  it are new ids under a new producer version, as any rules change is.
- `classify.rules` 0.5.0 and `classify.behaviour` 0.1.1. Behaviour's logic is
  the same, but it abstains on any recognised interface, and there are more.
- The labelling guide now labels a clone as what its implementation does,
  matching rules 0.4.0. Until now the guide and the classifier disagreed.
- ADR 0002's rule still holds and is still unmet for every family: label
  examples before a classifier may emit it. The label set is empty.
