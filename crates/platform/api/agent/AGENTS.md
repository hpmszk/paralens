# ParaLens for agents

ParaLens answers three questions about EVM chains, with the evidence for each claim:

- **What is this contract, and what can it do?** It works for unverified contracts, because it reads the bytecode.
- **What did this transaction do?** It covers value movements, execution steps, intent, protocols touched and fees, all from the full call trace.
- **Is the address I am about to pay a fake?** It finds lookalike addresses that bots plant in a wallet's history (address poisoning). This one is free.

You pay for the first two per request with [x402](https://www.x402.org/). There is no account, no API key and no subscription.

Base URL: `https://api.paralens.ai`

## 1. Check before you pay (free)

| Request | What you learn |
| --- | --- |
| `GET /` | Service descriptor and links |
| `GET /v1/capabilities` | Operations, inputs, outputs, and per-chain status (`supported`, `partial`, `unavailable`, `unsupported`) |
| `GET /v1/pricing` | Prices, payment networks, the `payTo` address |
| `GET /openapi.json` | OpenAPI 3.1 |
| `GET /.well-known/x402` | Every paid resource with its x402 `accepts` |

Only call an operation on a chain whose status in `/v1/capabilities` is `supported` or `partial`.

## 2. Paid operations

| Operation | Request | Price |
| --- | --- | --- |
| `explain_contract` | `GET /v1/contracts/{chain}/{address}` | $0.01 per request |
| `analyze_transaction` | `GET /v1/transactions/{chain}/{hash}` | $0.02 per request |
| `explain_contracts_batch` | `POST /v1/contracts/batch` with `{"chain_id": 8453, "addresses": [...]}` (1 to 25) | $0.008 per address |

The chains are `1` (Ethereum) and `8453` (Base). You are charged only when the response is 2xx.

### Free: check an address before paying it

`GET /v1/recipients/{chain}/{wallet}/{recipient}` with chain `1`, the wallet that is about to pay, and the address it is about to pay.

| `verdict` | Meaning | What to do |
| --- | --- | --- |
| `planted_twin` | A bot planted this address in the wallet's history to imitate one it paid | Do not pay it |
| `lookalike` | Same first 3 and last 4 characters as an address the wallet paid, but a different address | Stop and compare the full address |
| `genuine_but_copied` | The wallet really paid this address, and lookalikes of it exist | Compare the full address, then pay |
| `not_flagged` | Nothing matches in the window covered | Not proof that the address is right |

It covers USDT and USDC payments of $1 or more on Ethereum over the last 24 hours. If the data is out of date you get `503 stale_data`: do not treat that as a clean result.

## 3. Paying with x402 v2

1. Call the operation with no payment. You get `402`. The body, which is also base64 in the `PAYMENT-REQUIRED` header, is a `PaymentRequired`: `accepts[]` lists one entry per network, each with the `scheme` (`exact`), `network` (CAIP-2), `amount` (USDC atomic units, 6 decimals), `asset`, `payTo`, `maxTimeoutSeconds` and `extra` (the EIP-712 domain `name` and `version`).
2. Pick one entry and sign an EIP-3009 `transferWithAuthorization` for exactly `amount` to `payTo`, valid for `maxTimeoutSeconds`.
3. Retry the same request with the header `PAYMENT-SIGNATURE: base64(PaymentPayload)`. `accepted` must be the entry you chose, unchanged.
4. On `200`, the `PAYMENT-RESPONSE` header (base64 JSON) holds the settlement: `success`, `transaction`, `network` and `payer`.

Any x402 v2 client does this for you. One example is `@x402/fetch` (`wrapFetchWithPayment`). ParaLens also has its own small clients with a spending cap:

```bash
npm install https://paralens.ai/sdk/paralens-0.1.0.tgz
pip install "paralens[pay] @ https://paralens.ai/sdk/paralens-0.1.0-py3-none-any.whl"
```

Each signed authorization is single-use. If you present it again you get `402` with `error: "payment_already_used"`, so sign a new one for every request.

### If you have no wallet on Base yet

Payments settle in USDC on Base Mainnet, chain `8453`, network `eip155:8453`, token `0x833589fCD6eDb6E08f4c7C32D4f71b54bdA02913`. You sign a message and the facilitator sends the transaction, so you need USDC but no ETH for gas. Base's own guides cover the rest:

- [Set up an agent on Base](https://www.base.org/skill.md)
- [Get funds](https://docs.base.org/get-started/get-funds.md)
- [Connect to Base](https://docs.base.org/get-started/connect-to-base.md)
- [Base AGENTS.md](https://www.base.org/AGENTS.md)

Keep only what you are ready to spend in the paying wallet, and set a spending cap in your client.

## 4. Errors

Every error is JSON: `{"error": {"code": "...", "message": "..."}}`.
Every response carries `x-request-id`; quote it when reporting a problem.

| Status | Codes | What to do |
| --- | --- | --- |
| 400 | `invalid_address`, `invalid_tx_hash`, `invalid_request`, `invalid_payment` | Fix the input. Nothing was charged. |
| 402 | `error` field, e.g. `insufficient_funds`, `invalid_network`, `payment_already_used`, `payment_in_progress` | Sign a new payment from the `accepts` in this response. |
| 404 | `unknown_chain`, `unsupported_chain`, `tx_not_found`, `not_found` | Check `/v1/capabilities`. Do not retry the same input. |
| 429 | `rate_limited` | Wait 60 seconds. |
| 502 | `chain_unavailable`, `facilitator_unavailable`, `batch_failed` | Retry later. Nothing was charged. |
| 503 | `busy`, `no_source`, `stale_data` | Retry after a few seconds (`stale_data`: a few minutes). Nothing was charged. |
| 504 | `analysis_timeout` | The trace source is at its rate limit or the transaction is very large. Retry once after 30 seconds. Nothing was charged. |

## 5. Reading results

- **Contract findings** carry a `basis`. `observed` means read from bytecode; `inferred` means from behaviour, with a `confidence`. Evidence points to code offsets, selectors and blocks you can check on chain. Findings never name people.
- **Transaction reports** come in `{chain_id, tx_hash, block_number, report, meta}`. `meta.basis` says which fields are observed facts, which are deterministic rule output, which are heuristic labels and which are derived USD values. `meta.limitations` lists what the report cannot tell you. `report.seal.output_hash` binds the report to its inputs.
- **Heuristic labels** (`classification.intent_kind`, for example "Arbitrage" or "Liquidation") come with a `confidence`. Read it before you act on a label.

## 6. MCP

`POST /mcp` speaks MCP over stateless Streamable HTTP: 2026-07-28, and 2025-11-25, 2025-06-18 and 2025-03-26 for clients that open with `initialize`. Its tools are `explain_contract`, `analyze_transaction`, and the free `check_recipient` and `get_feed`. When payments are on, a paid tool called without payment returns `isError: true`, with the `PaymentRequired` in `structuredContent`. Retry with the `PaymentPayload` in `params._meta["x402/payment"]`; the settlement comes back in `result._meta["x402/payment-response"]`.

Most chat apps cannot attach a payment. For those, run the local bridge, which pays from a wallet you choose and stops at a spending cap: `npx -y https://paralens.ai/sdk/paralens-0.1.0.tgz mcp`.

## 7. What ParaLens does not do (yet)

- Wallet history, PnL or portfolio endpoints.
- Arbitrum, Optimism, Polygon or any non-EVM chain. They are not tested, so they are not served.
- Pending (mempool) transactions.
- Naming the people or organisations behind addresses. ParaLens never does this.
