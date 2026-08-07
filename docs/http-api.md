# ParaLens HTTP API

`paralens-server` is a stateless HTTP wrapper around the engine: it turns an
Ethereum transaction hash into a structured transaction-intelligence report.

The API reconstructs a transaction from trace data, classifies what happened, attributes the economic actor, summarizes value movement, and returns a frontend-friendly `TxReport` JSON object.

Run it yourself — there is no hosted instance you should depend on:

```bash
QUICKNODE_RPC_URL=https://<your-trace-node> API_KEY=<secret> cargo run --bin server
```

Base URL in every example below:

```text
http://localhost:8080
```

## What The API Does

`POST /analyze` runs the transaction engine for one transaction:

1. Fetches the transaction, execution trace, logs, and best-effort native balance diff from the configured trace RPC.
2. Reconstructs economic and non-economic movements.
3. Builds evidence, value-flow graph, structural scopes, motifs, and top-level intent.
4. Elects the most relevant economic actor.
5. Computes transaction-local economics, gas cost, valuation state, and warnings.
6. Returns a versioned `TxReport` designed for dashboards, agents, notebooks, and downstream apps.

The API is stateless. Every request is analyzed independently and no request uses the local `.paralens_data` cache.

## Current Limitations

- Ethereum mainnet only.
- Single-transaction analysis only.
- Wallet history, multi-transaction FIFO PnL, and cluster intelligence are not exposed by this HTTP service.
- Realized PnL is only supported for self-closing atomic flows where a deterministic single-transaction figure is possible.
- Valuation depends on available pricing data at the transaction block. Some assets may be unpriced.
- One chain per process: the provider is bound at startup (`PARALENS_CHAIN`, default Ethereum), so a request for a different chain is rejected as a client error.

## Authentication

`/analyze` is gated by a shared secret. Set `API_KEY` on the server and send it
on every request:

```http
x-api-key: <api-key>
```

If `API_KEY` is unset the server starts with `/analyze` **unauthenticated** and
prints a warning — acceptable for local development only. `/health` is always
open so load balancers can probe it.

## CORS

The current server uses permissive CORS, so browser clients can call the API directly.

For production apps, prefer a backend or Next.js proxy:

- Keeps the API origin out of client code.
- Allows future API-key forwarding without exposing secrets.
- Gives your app a place to add caching, rate limiting, logging, or request validation.

## Endpoints

### `GET /health`

Healthcheck endpoint for deployment platforms and uptime monitors.

Request:

```bash
curl http://localhost:8080/health
```

Response:

```text
ok
```

Status codes:

- `200 OK`: server process is running.

Notes:

- This does not perform an RPC check.
- Deployment platforms use this route as the service healthcheck.

### `POST /analyze`

Analyze one Ethereum transaction and return a `TxReport`.

Request:

```bash
curl -X POST http://localhost:8080/analyze \
  -H 'content-type: application/json' \
  -d '{
    "chain": "ethereum",
    "tx_hash": "0x48f1494c42c04e0f6243970b1dfab3a2b17b9d27ba65682e68e384c11752cf18"
  }'
```

Request body:

```json
{
  "chain": "ethereum",
  "tx_hash": "0x..."
}
```

Fields:

- `chain`: optional string. Defaults to `ethereum`. Accepted values are `ethereum`, `mainnet`, `eth`, and `1`.
- `tx_hash`: required string. A 32-byte Ethereum transaction hash with `0x` prefix.

Successful response:

- Status: `200 OK`
- Body: `TxReport`
- Content type: `application/json`

Error response:

```json
{
  "error": "invalid tx_hash `...`"
}
```

Status codes:

- `200 OK`: analysis completed and returned a report.
- `400 Bad Request`: invalid transaction hash or unsupported chain.
- `502 Bad Gateway`: provider initialization, RPC, trace, or engine analysis failed upstream.

## Response Overview

`POST /analyze` returns a versioned `TxReport`.

Top-level shape:

```json
{
  "schema_version": 1,
  "chain": {},
  "tx": {},
  "execution": {},
  "classification": {},
  "economics": {},
  "inventory_deltas": [],
  "position_effects": [],
  "motifs": [],
  "attribution": {},
  "pipeline_stats": {}
}
```

The response is curated-summary-first:

- `classification` answers “what happened?”
- `economics` answers “what was the money story?”
- `inventory_deltas`, `motifs`, and `position_effects` provide drill-down evidence.
- `attribution` explains who signed versus who economically acted.
- `pipeline_stats` exposes reconstruction depth for advanced users.

## `schema_version`

Current value:

```json
1
```

Use this to gate client compatibility. A breaking response-shape change should bump the schema version.

## `chain`

Information about the chain used for analysis.

Example:

```json
{
  "id": 1,
  "name": "ethereum"
}
```

Fields:

- `id`: numeric chain ID. Ethereum mainnet is `1`.
- `name`: normalized chain name.

## `tx`

Basic transaction identity and explorer link.

Example:

```json
{
  "hash": "0x48f1494c42c04e0f6243970b1dfab3a2b17b9d27ba65682e68e384c11752cf18",
  "block_number": 25256812,
  "signer": "0x5b43453fce04b92e190f391a83136bfbecedefd1",
  "to": "0xbdb3ba9ffe392549e1f8658dd2630c141fdf47b6",
  "etherscan_url": "https://etherscan.io/tx/0x48f1494c42c04e0f6243970b1dfab3a2b17b9d27ba65682e68e384c11752cf18"
}
```

Fields:

- `hash`: transaction hash.
- `block_number`: block containing the transaction.
- `signer`: transaction signer, equivalent to Ethereum `tx.from`.
- `to`: transaction recipient when present. This can be absent for contract-creation transactions.
- `etherscan_url`: transaction page on Etherscan.

Use cases:

- Build shareable transaction pages.
- Link to Etherscan for raw explorer fallback.
- Display signer and recipient separately from the classified economic actor.

## `execution`

Execution outcome and gas information.

Example:

```json
{
  "outcome": "Success",
  "reverted": false,
  "gas_used": "1317109",
  "base_fee_per_gas": "159949202",
  "priority_fee_per_gas": "1348272754",
  "gas_cost_native": "1986492712245204",
  "gas_cost_usd": {
    "text": "$3.13571847",
    "available": true
  }
}
```

Fields:

- `outcome`: `"Success"` or `"Reverted"`.
- `reverted`: boolean version of `outcome`.
- `gas_used`: gas units used, encoded as a string for lossless display.
- `base_fee_per_gas`: base fee in wei when available.
- `priority_fee_per_gas`: priority fee in wei.
- `gas_cost_native`: total gas cost in native wei.
- `gas_cost_usd`: display-safe USD gas cost.

Use cases:

- Highlight reverted transactions.
- Show gas spend as part of net outcome.
- Hide unavailable USD values when `gas_cost_usd.available` is false.

## `classification`

Curated headline classification: what ParaLens believes the transaction did.

Example:

```json
{
  "intent_kind": "AggregatedSwap",
  "intent_label": "Swap (via aggregator)",
  "status": "Proven",
  "confidence": "High",
  "actor": "0xbdb3ba9ffe392549e1f8658dd2630c141fdf47b6",
  "actor_matches_signer": false,
  "matched_rule": "aggregated_swap_with_transfers",
  "rule_version": 1,
  "structural_proof": true,
  "fragments": [
    {
      "kind": "AggregatedSwap",
      "status": "Proven",
      "confidence": "High"
    }
  ]
}
```

Fields:

- `intent_kind`: raw machine-readable top-level intent enum name.
- `intent_label`: user-facing label suitable for UI headings.
- `status`: proof status for the projected intent.
- `confidence`: confidence level.
- `actor`: elected economic actor, when known.
- `actor_matches_signer`: `true` when the economic actor equals `tx.signer`.
- `matched_rule`: classifier rule that matched, when rule provenance exists.
- `rule_version`: version of the matched rule.
- `structural_proof`: `true` when structural evidence supports the classification.
- `fragments`: smaller intent fragments that composed into the projected top-level intent.

Common `intent_kind` values include:

- `Swap`
- `AggregatedSwap`
- `Arbitrage`
- `AtomicArbitrage`
- `FlashFundedArbitrage`
- `MevBundle`
- `Liquidation`
- `LiquidityProvision`
- `LiquidityRemoval`
- `LendingDeposit`
- `LendingWithdraw`
- `Borrow`
- `Repay`
- `SimpleTransfer`
- `BatchTransfer`
- `BridgeDeposit`
- `BridgeOutLocal`
- `BridgeInLocal`
- `ApprovalOnly`
- `ApprovalAndAction`
- `ContractDeployment`
- `ContractInteraction`
- `TreasurySweep`
- `TransactionReverted`
- `UnknownComplexFlow`

Use cases:

- Select a dashboard layout based on `intent_kind`.
- Show `intent_label` as the primary title.
- Warn users when `actor_matches_signer` is false.
- Use `confidence` and `status` for badges.

## `economics`

Curated economic summary for the elected subject.

Example:

```json
{
  "subject": "0xbdb3ba9ffe392549e1f8658dd2630c141fdf47b6",
  "fee_usd": {
    "text": "$3.13571847",
    "available": true
  },
  "inflow_usd": {
    "text": "$18533.92647003",
    "available": true
  },
  "net_usd_before_gas": {
    "text": "$-77.82580095",
    "available": true
  },
  "net_usd_after_gas": {
    "text": "—",
    "available": false,
    "reason": "gas price unavailable"
  },
  "token_in": "248.358547 DAI, 6789.606592 USDT, 11044.505802 USDC",
  "token_out": "8.238920 WETH",
  "structural_profit_usd": {
    "text": "$0",
    "available": true
  },
  "realized_pnl": {
    "supported": false,
    "reason": "requires_multi_transaction_state",
    "entries": []
  },
  "valuation": {
    "snapshot_id": "4863694e2a7ff2d3cc7eb6ebbbdaf715357133b37547277f3965bbdfc63a7e59",
    "priced_assets": 10,
    "total_assets": 10,
    "unpriced_assets": [],
    "refusals": []
  },
  "warnings": [
    "IntentActorDiffersFromSigner"
  ]
}
```

Fields:

- `subject`: address whose economics are summarized.
- `fee_usd`: transaction gas fee in USD.
- `inflow_usd`: gross USD value of priced inflows to the subject. This is not profit.
- `net_usd_before_gas`: subject’s net economic change before gas.
- `net_usd_after_gas`: net economic change after gas when deterministic.
- `token_in`: human-readable assets received by the subject.
- `token_out`: human-readable assets sent by the subject.
- `structural_profit_usd`: structural profit identified inside the transaction.
- `realized_pnl`: realized PnL report when supported.
- `valuation`: pricing coverage state.
- `warnings`: economic warnings.

Important distinction:

- `inflow_usd` is gross received value.
- `net_usd_before_gas` is the subject’s transaction-local net change.
- `net_usd_after_gas` additionally subtracts gas when the required data is available.

For example, a user may swap `$10,000` USDC into `$9,998` WETH. `inflow_usd` can be near `$9,998`, while `net_usd_before_gas` is near `-$2`.

Use cases:

- Show a “money story” card.
- Build profit/loss summaries.
- Detect unavailable valuation and explain why.
- Separate token flow display from net economic result.

## `DisplayMoney`

Many USD fields use this shape:

```json
{
  "text": "$3.13571847",
  "available": true
}
```

Unavailable example:

```json
{
  "text": "—",
  "available": false,
  "reason": "gas price unavailable"
}
```

Fields:

- `text`: display-ready string.
- `available`: whether the value is safe to use.
- `reason`: explanation when unavailable.

Client guidance:

- Always check `available` before parsing.
- Use `text` directly for display.
- If unavailable, show `reason` in a tooltip or secondary note.

## `realized_pnl`

Single-transaction realized PnL support.

Example unsupported response:

```json
{
  "supported": false,
  "reason": "requires_multi_transaction_state",
  "entries": []
}
```

Example supported shape:

```json
{
  "supported": true,
  "basis": "self_closing_atomic_flow",
  "gross_usd": {
    "text": "$120.50",
    "available": true
  },
  "net_usd": {
    "text": "$116.20",
    "available": true
  },
  "entries": [
    {
      "beneficiary": "0x...",
      "asset_lane": "0x...",
      "asset_label": "WETH",
      "gross_amount": "0.05"
    }
  ]
}
```

Fields:

- `supported`: whether deterministic single-transaction realized PnL is available.
- `basis`: methodology, when supported.
- `gross_usd`: gross realized value.
- `net_usd`: net realized value after relevant costs.
- `reason`: why PnL is not supported.
- `entries`: beneficiary-level PnL entries.

Use cases:

- Show realized PnL for atomic arbitrage.
- Avoid misleading PnL for normal swaps, deposits, withdrawals, and long-lived wallet state.

## `valuation`

Pricing coverage for the transaction.

Example:

```json
{
  "snapshot_id": "4863694e2a7ff2d3cc7eb6ebbbdaf715357133b37547277f3965bbdfc63a7e59",
  "priced_assets": 10,
  "total_assets": 10,
  "unpriced_assets": [],
  "refusals": []
}
```

Fields:

- `snapshot_id`: identifier for the block-aligned valuation snapshot.
- `priced_assets`: count of assets with prices.
- `total_assets`: total assets considered.
- `unpriced_assets`: assets that could not be priced.
- `price_warning`: optional pricing warning.
- `refusals`: valuation refusal reasons.

Use cases:

- Display pricing coverage like “10/10 assets priced”.
- Hide precise net USD when key values are unavailable.
- Warn that a transaction includes obscure or unpriced assets.

## `inventory_deltas`

Per-subject, per-asset value changes.

Example:

```json
{
  "subject": "0xbdb3ba9ffe392549e1f8658dd2630c141fdf47b6",
  "asset_lane": "0x3387b868a29a814a23cde0f9b7899d37165b16ad8d7552ba4e005bd7074c7fec",
  "asset_label": "USDC",
  "direction": "Inflow",
  "quantity": "11044.505802",
  "signed_quantity": "11044505802",
  "usd": {
    "text": "$11044.50",
    "available": true
  },
  "price_source": "coingecko",
  "price_confidence": "High"
}
```

Fields:

- `subject`: address whose balance changed.
- `asset_lane`: internal lane identifier for the asset.
- `asset_label`: display label, such as `USDC`, `WETH`, or a fallback token label.
- `direction`: `Inflow` or `Outflow`.
- `quantity`: human-formatted token/native quantity.
- `signed_quantity`: raw signed quantity in the engine’s normalized units.
- `usd`: USD value for that row when priced.
- `price_source`: optional price source.
- `price_confidence`: optional price confidence.

Client guidance:

- Prefer `direction` plus `quantity` for user display.
- Use `+` for `Inflow` and `-` for `Outflow`.
- Treat `asset_lane` as an opaque stable identifier unless your app has asset-lane parsing logic.
- Avoid overwhelming users with `price_source` and `price_confidence` unless the UI is an analyst/debug tool.

Use cases:

- Build token-flow diagrams.
- Show sortable inflow/outflow tables.
- Group deltas by `subject`, `asset_label`, or `direction`.
- Detect when multiple subjects participated in the same transaction.

## `position_effects`

High-level DeFi position changes.

Example:

```json
{
  "subject": "0x...",
  "effect": "IncreaseCollateral",
  "kind": "LendingPosition"
}
```

Fields:

- `subject`: address associated with the position effect, when known.
- `effect`: what changed.
- `kind`: category of position effect.

Use cases:

- Highlight borrow, repay, lending, liquidity, collateral, or liquidation activity.
- Build DeFi-specific layouts instead of generic token tables.

## `motifs`

L4 structural motifs discovered inside the transaction.

Example:

```json
{
  "id": 7,
  "kind": "ProtocolSwap",
  "status": "Proven",
  "confidence": "High",
  "scope_id": 12,
  "actor": "0xbdb3ba9ffe392549e1f8658dd2630c141fdf47b6"
}
```

Fields:

- `id`: motif identifier within the report.
- `kind`: motif type.
- `status`: proof status.
- `confidence`: confidence level.
- `scope_id`: structural scope where the motif was found.
- `actor`: motif-level actor when available.

Common motif kinds include:

- `ProtocolSwap`
- `ProtocolMultiHopExchange`
- `LinearTransfer`
- `ClosedValueFlow`
- `IdentityWrap`
- `IdentityUnwrap`
- `ContractDeployment`
- `ProtocolLending`
- `ProtocolLiquidity`

Use cases:

- Show why the transaction was classified.
- Group by `scope_id` to build route or scope visualizations.
- Collapse duplicate motif kinds for dense transactions.
- Surface structural proof to analysts.

## `attribution`

Addresses involved in transaction authority and operation.

Example:

```json
{
  "tx_signer": "0x5b43453fce04b92e190f391a83136bfbecedefd1",
  "authority_subject": "0x5b43453fce04b92e190f391a83136bfbecedefd1",
  "operating_subject": "0xbdb3ba9ffe392549e1f8658dd2630c141fdf47b6"
}
```

Fields:

- `tx_signer`: transaction signer, equivalent to `tx.from`.
- `authority_subject`: subject that authorized the action, when inferred.
- `operating_subject`: subject that operated or economically acted, when inferred.

Use cases:

- Explain smart-wallet, router, aggregator, or bot flows where signer and actor differ.
- Warn that `tx.from` is not always the best economic actor.
- Link addresses to Etherscan or internal entity pages.

## `pipeline_stats`

Counts from the internal analysis pipeline.

Example:

```json
{
  "economic_movements": 61,
  "non_economic_movements": 0,
  "frames": 150,
  "logs": 57,
  "tvfg_nodes": 21,
  "tvfg_edges": 61,
  "scopes": 58,
  "primitives": 24
}
```

Fields:

- `economic_movements`: normalized value movements.
- `non_economic_movements`: non-value actions.
- `frames`: trace call frames inspected.
- `logs`: logs inspected.
- `tvfg_nodes`: token-value-flow graph nodes.
- `tvfg_edges`: token-value-flow graph edges.
- `scopes`: structural scopes discovered.
- `primitives`: structural primitives discovered.

Use cases:

- Debug analysis complexity.
- Show advanced users how much structure was reconstructed.
- Flag unusually dense transactions for deeper review.

## Error Model

All error responses use:

```json
{
  "error": "message"
}
```

Examples:

Invalid hash:

```json
{
  "error": "invalid tx_hash `abc`"
}
```

Unsupported chain:

```json
{
  "error": "unsupported chain `polygon` (only `ethereum` is supported)"
}
```

Upstream analysis failure:

```json
{
  "error": "analysis failed: ..."
}
```

Client guidance:

- Treat `400` as user-correctable input.
- Treat `502` as retryable or operational.
- Display the `error` field directly for developer tools; use friendlier copy in consumer UIs.

## Frontend Integration

Recommended browser flow:

```mermaid
flowchart LR
  user[User] --> app[Your frontend]
  app --> proxy[Your backend or Next.js API route]
  proxy --> api[ParaLens /analyze]
  api --> proxy
  proxy --> app
```

Example Next.js proxy:

```ts
export async function POST(request: Request) {
  const body = await request.json();

  const response = await fetch(`${process.env.PARALENS_API_URL}/analyze`, {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify(body),
    cache: "no-store",
  });

  return Response.json(await response.json(), { status: response.status });
}
```

Example client request:

```ts
async function analyze(txHash: string) {
  const response = await fetch("/api/analyze", {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({ chain: "ethereum", tx_hash: txHash }),
  });

  if (!response.ok) {
    const error = await response.json();
    throw new Error(error.error ?? "Analysis failed");
  }

  return response.json();
}
```

## Dashboard Layout Recommendations

Use `classification.intent_kind` to select the primary visualization:

- Swaps, arbitrage, and MEV: token-flow graph from `inventory_deltas`.
- Lending, liquidity, borrow, repay, and liquidation: position effects first.
- Simple transfers, bridge flows, and treasury sweeps: movement lanes.
- Approvals: approval-first safety view.
- Contract deployments: deployment card with execution and pipeline stats.
- Reverted transactions: execution failure card, gas spend, and warnings.
- Unknown or complex flows: motif constellation grouped by `scope_id`.

Show these fields prominently:

- `classification.intent_label`
- `classification.status`
- `classification.confidence`
- `economics.token_in`
- `economics.token_out`
- `economics.net_usd_before_gas`
- `execution.gas_cost_usd`
- `attribution.tx_signer`
- `classification.actor`

Hide or collapse these fields in consumer UIs:

- `pipeline_stats`
- raw JSON
- `price_source`
- `price_confidence`
- dense motif lists

## Common Use Cases

### Transaction visualizer

Input a tx hash and render:

- Intent label.
- Actor and signer.
- Token inflows/outflows.
- Gas and net USD.
- Motifs as proof.
- Etherscan links.

### Wallet or compliance triage

Run the API against suspicious transactions and review:

- `intent_kind`
- `actor_matches_signer`
- warnings
- large `inventory_deltas`
- `motifs`

### MEV and bot analysis

Use:

- `intent_kind`: `Arbitrage`, `AtomicArbitrage`, `FlashFundedArbitrage`, `MevBundle`
- `motifs`: swap and closed-flow evidence
- `realized_pnl`
- `pipeline_stats`

### DeFi UX enrichment

For a wallet app or portfolio UI, turn opaque hashes into:

- “Swap via aggregator”
- “Lending deposit”
- “Liquidity removal”
- “Liquidation”
- “Bridge out”
- “Approval only”

### AI agent tooling

Feed `TxReport` into an LLM or rules engine:

- `classification` gives the headline.
- `economics` gives summarized numbers.
- `inventory_deltas` gives assets and subjects.
- `motifs` gives proof.
- `pipeline_stats` gives complexity.

## Operational Notes

Server binary:

```bash
cargo run --bin server
```

Required environment:

```bash
QUICKNODE_RPC_URL=https://your-trace-node
```

Alternative trace configuration:

```bash
TRACE_RPC_URL=https://your-trace-node
CHAINNODES_API_KEY=...
```

Authentication (required before exposing the server publicly):

```bash
API_KEY=<shared-secret>
```

Optional valuation RPC:

```bash
ETH_RPC_URL=https://your-mainnet-rpc
```

Optional precomputed-report cache — `/analyze` serves hits from here and writes
back on a miss, skipping all RPC:

```bash
TX_REPORT_CACHE_DIR=/var/cache/paralens
```

Port:

```bash
PORT=8080
```

Deploy files:

- `Dockerfile`
- `railway.json`

## Versioning Guidance

Clients should:

- Check `schema_version`.
- Treat unknown fields as additive.
- Treat missing optional fields as normal.
- Avoid hard failing on new `intent_kind`, `motif.kind`, or warning values.
- Prefer graceful fallback layouts for unknown transaction types.

Breaking changes should:

- Bump `TX_REPORT_SCHEMA_VERSION`.
- Update this document.
- Update dashboard TypeScript types in `dashboard/lib/types/tx-report.ts`.

## Minimal End-To-End Example

```bash
curl -X POST http://localhost:8080/analyze \
  -H 'content-type: application/json' \
  -d '{"chain":"ethereum","tx_hash":"0x48f1494c42c04e0f6243970b1dfab3a2b17b9d27ba65682e68e384c11752cf18"}'
```

Expected high-level interpretation for this sample:

- `intent_kind`: `AggregatedSwap`
- `intent_label`: `Swap (via aggregator)`
- `status`: `Proven`
- `confidence`: `High`
- `actor_matches_signer`: `false`
- dense `inventory_deltas` and many swap-related motifs

