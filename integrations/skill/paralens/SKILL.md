---
name: paralens
description: Explain what an Ethereum or Base smart contract is and can do (unverified contracts included), what an on-chain transaction did (swaps, transfers, liquidity, lending, liquidations, fees), or whether an address about to be paid is a planted lookalike (address poisoning), with evidence. Use when a task needs to understand a contract address a transaction hash on chain 1 or 8453, or before sending a payment to an address. The address check is free; the rest is paid per request with x402 (USDC on Base). No API key.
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
| Is this recipient a fake (free, Ethereum) | `GET /v1/recipients/1/{wallet}/{recipient}` |
| Many contracts | `POST /v1/contracts/batch` with `{"chain_id": 1, "addresses": [...]}` (up to 25) |

Payment is x402 v2. The first call returns `402` with `accepts[]`. Use an x402 client to sign an EIP-3009 USDC authorization for one entry and retry with `PAYMENT-SIGNATURE`. The ParaLens clients do both steps inside a spending cap: `npm install https://paralens.ai/sdk/paralens-0.1.0.tgz` or `pip install "paralens[pay] @ https://paralens.ai/sdk/paralens-0.1.0-py3-none-any.whl"`. Any x402 v2 client, such as `@x402/fetch`, works too. Sign a new payment for every request: a payment that was already used is refused.

## Checking a recipient

Run the free check before any USDT or USDC payment on Ethereum. `planted_twin` or `lookalike`: stop and tell the user. `not_flagged` is not proof that the address is right. `503 stale_data` is not a clean result.

## Reading the result

- Contract `findings[]` each have a `basis`: `observed` means read from bytecode, `inferred` means from behaviour, with a `confidence`. Trust observed findings over inferred ones.
- For transactions, read `meta.basis` and `meta.limitations` before using `report.classification`. Intent labels such as Arbitrage or Liquidation are heuristic; check `confidence`.
- On Base, steps are structural: protocols are not named.

## Errors

The body is `{"error": {"code", "message"}}`. You are never charged for 4xx or 5xx responses. On `busy` (503) or `rate_limited` (429), wait and retry. On `unsupported_chain` or `tx_not_found` (404), do not retry. Full table: https://api.paralens.ai/AGENTS.md
