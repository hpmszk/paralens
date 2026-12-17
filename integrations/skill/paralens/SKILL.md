---
name: paralens
description: Explain what an Ethereum or Base smart contract is and can do (unverified contracts included), or what an on-chain transaction did (swaps, transfers, liquidity, lending, liquidations, fees), with evidence. Use when a task needs to understand a contract address or a transaction hash on chain 1 or 8453. Paid per request with x402 (USDC); no API key.
---

# ParaLens

ParaLens is a paid HTTP API at `https://api.paralens.ai`. It returns structured JSON about EVM contracts and transactions. Every claim says how it is known.

## Before calling

1. `GET https://api.paralens.ai/v1/capabilities`. Confirm the operation's status on your chain is `supported` or `partial`.
2. `GET https://api.paralens.ai/v1/pricing`. The prices are $0.01 per contract, $0.02 per transaction, and $0.008 per address in a batch.

## Calling

| Need | Request |
| --- | --- |
| What a contract is / can do | `GET /v1/contracts/{chain}/{address}` |
| What a transaction did | `GET /v1/transactions/{chain}/{hash}` |
| Many contracts | `POST /v1/contracts/batch` with `{"chain_id": 1, "addresses": [...]}` (up to 25) |

Payment is x402 v2. The first call returns `402` with `accepts[]`. Use an x402 client to sign an EIP-3009 USDC authorization for one entry and retry with `PAYMENT-SIGNATURE`. In JavaScript, `@x402/fetch` does both steps. Sign a new payment for every request: a payment that was already used is refused.

## Reading the result

- Contract `findings[]` each have a `basis`: `observed` means read from bytecode, `inferred` means from behaviour, with a `confidence`. Trust observed findings over inferred ones.
- For transactions, read `meta.basis` and `meta.limitations` before using `report.classification`. Intent labels such as Arbitrage or Liquidation are heuristic; check `confidence`.
- On Base, steps are structural: protocols are not named.

## Errors

The body is `{"error": {"code", "message"}}`. You are never charged for 4xx or 5xx responses. On `busy` (503) or `rate_limited` (429), wait and retry. On `unsupported_chain` or `tx_not_found` (404), do not retry. Full table: https://api.paralens.ai/AGENTS.md
