# 0002. Findings state their basis, carry evidence, and never name people

Status: Accepted
Date: 2026-12-12

## Context

The main risk of this product is publishing a wrong accusation, not running
the infrastructure. Labels and risk scores sold today arrive without the
transactions that justify them; buyers who act on money need the why.

## Decision

A finding (`crates/contract/findings`) has:

- a **subject**: chain id and contract address;
- a **family** from a closed vocabulary that describes what code does
  (`erc20_token`, `minimal_proxy`, `drainer`, `honeypot`, … `unknown`);
- a **basis**: `observed` (checkable from the evidence by anyone) or
  `inferred` with a confidence in basis points;
- at least one piece of **evidence** (bytecode by code hash, or a transaction),
  each saying what it shows;
- the **producer** job and version, and the block it is **as of**.

There is no free-text label, no person or entity field, and no family that
names intent or guilt. Invalid findings cannot be built or deserialized.

## Consequences

- The API cannot return "criminal" because the schema cannot express it.
- Adding a family is a schema change: add it to `Family`, document it in
  `eval/README.md`, and label examples before any classifier emits it.
- The JSON wire format is pinned by `findings::tests::wire_format_is_pinned`.
  Changing it changes every finding's content id and needs a migration note.
