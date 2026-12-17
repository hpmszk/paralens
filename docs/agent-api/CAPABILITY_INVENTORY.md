# Agent API: capability and infrastructure inventory

Audit date: 2026-12-17. Branch `restructure/crates` (bb96362, pushed).
Purpose: establish what ParaLens can do today before building the agent-facing
API, x402 payments and the deployment at `api.paralens.ai`.

## 1. What is served over HTTP today (`crates/platform/api`, `paralens serve`)

| Route | Paid | What it does | State |
| --- | --- | --- | --- |
| `GET /v1/contracts/{chain}/{address}` | x402 | Explanation of a contract: stored findings plus a live bytecode read at the finalized block | Works locally; chains 1 and 8453 |
| `GET /v1/feed/{chain}/{date}` | free | Daily family feed of new deployments | Needs the extract → feed pipeline to have run |
| `GET /v1/eval` | free | Evaluation baseline | Baseline exists, but `eval/labels/` is empty, so it measures nothing |
| `POST /mcp` | free | MCP 2026-07-28, stateless Streamable HTTP; tools `explain_contract`, `get_feed` | Works locally, unit-tested |
| `/healthz`, `/metrics` | free | Liveness, Prometheus | Works |

x402 (`x402.rs`): v2, `exact` scheme, one network (Base mainnet or Base Sepolia),
USDC, one fixed price ($0.01 default) for the one paid route. Flow is correct in
order: local payload checks → facilitator `/verify` → handler → `/settle`; a
failed handler is not charged; a failed settle withholds the body.
Metrics for rejections and settlement outcomes exist.

Missing for production x402:
- No replay/idempotency store: the same signed payload can be presented twice
  before settlement lands (the facilitator's nonce check is the only guard).
- One network, one asset, one price; no per-route pricing table.
- No payment ledger (who paid, for what, tx hash), so no revenue reporting.
- No discovery metadata (Bazaar `extensions`, input/output schema in `resource`).
- Never exercised against a real facilitator on mainnet.

## 2. Engines in the repo that are NOT exposed

| Crate | Capability | Data it needs | Exposure fit |
| --- | --- | --- | --- |
| `paralens_txn` | Transaction analysis L0–L6: movements, value-flow graph, motifs (swap, liquidity, lending, liquidation), intent, tx-local economics | `debug_traceTransaction` (Chainnodes/QuickNode), receipt, optional prestate and prices | Good paid endpoint. Not wired into the CLI or API. Registry is Ethereum-heavy; Base registry is thin (6 entries at last audit) |
| `paralens_wallet` | Wallet history, archetypes, FIFO PnL, reconciliation | HyperSync wallet index + per-tx engine runs | Expensive (one engine run per tx). Async jobs only; PnL needs a pricing source and must be labelled an estimate |
| `paralens_incentives` | Merkl program economics | Merkl API, HyperSync | Product abandoned 2026-12-12; keep internal |
| `paralens_bytecode`, `classify` | Disassembly, selectors, proxy resolution, fingerprints, rules 0.5.0 | Bytecode only | Already behind `/v1/contracts` |

## 3. Chains

Data chains validated: Ethereum (1) and Base (8453) for contract explanations.
Arbitrum, Optimism, Polygon: nothing tested. Per the mission's own rule, they
may not be marked supported until retrieval, analysis and responses are tested.

## 4. Infrastructure found

- OCI tenancy, region `ap-hyderabad-1`, CLI configured.
- One instance: `vmae-micro`, `VM.Standard.E2.1.Micro` (1 OCPU, 1 GB RAM,
  ~0.5 GB available), 48 GB disk (37 GB free). Already runs Caddy on :80/:443,
  `infra-marketing-app` and `vmae-onechart`. Too small to build Rust or run
  ClickHouse; can run the prebuilt `paralens serve` binary behind the
  existing Caddy.
- DNS for `paralens.ai` is on Vercel DNS. `api.paralens.ai` is a CNAME to a
  Railway app that answers 404 on every path (dead incentives API).
- Provider credentials present in `.env`: Ethereum/Base RPC, trace RPC
  (Chainnodes), QuickNode, Envio HyperSync, Bitquery (billing inactive).
- No x402 facilitator credentials and no `payTo` address configured.

## 5. Proposed exposure (to be confirmed)

Paid: contract explanation (exists), transaction analysis (new, sync, Eth+Base),
batch contract explanation, wallet activity summary (async job).
Free: `/`, `/v1/capabilities`, `/v1/pricing`, `/openapi.json`, `/AGENTS.md`,
`/llms.txt`, MCP tool listing, `/v1/jobs/{id}` status.
Internal only: incentives, warehouse, extract/follow pipeline, eval.
