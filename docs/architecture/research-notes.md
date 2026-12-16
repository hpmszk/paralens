# Research notes (2026-12-13)

The facts the architecture depends on, where each came from, and what is
still unconfirmed. Re-check anything marked *unconfirmed* before relying on it
in production.

## Verified live against the chain

| Fact | How it was checked |
| --- | --- |
| Base mainnet chain id is 8453 (`0x2105`) | `eth_chainId` on the Base endpoint |
| Base USDC `0x833589fCD6eDb6E08f4c7C32D4f71b54bdA02913`: `name()` = `USD Coin`, `version()` = `2`, `decimals()` = 6 | `eth_call` on Base mainnet. These are the EIP-712 domain values x402 `extra.name` / `extra.version` must carry |
| The project's Ethereum RPC serves `eth_getBlockReceipts` and the `finalized` block tag | Live calls. Finalized was 91 blocks behind latest at the time |
| The same endpoint rejects `trace_block` and `debug_traceBlockByNumber` (HTTP 400) | Live calls. Traces must come from HyperSync, BigQuery or a node we run |
| `TRACE_RPC_URL` and `QUICKNODE_RPC_URL` in `.env` do not resolve | Live calls. Treat both as dead |
| The Ethereum and Base endpoints answer `eth_getLogs` for one block but return HTTP 400 for ranges of 50+ blocks | Live calls. The RPC source therefore reads logs from block receipts, never from ranged `eth_getLogs` |
| HyperSync returns traces only from `eth-traces.hypersync.xyz` and `base-traces.hypersync.xyz`; `eth.hypersync.xyz` returned 0 traces for 1,430 transactions at block 20,000,000 | Live backfills 2026-12-13. Traced: 8,472 (Eth, block 20,000,000), 37,854 (Eth, 26,621,760), 3,273 (Base, 69,903,850) traces for 10 blocks each; every transaction had its root trace. Envio [chains page](https://envio.dev/chains): traces are a paid add-on |
| RPC and HyperSync produce byte-identical `blocks`, `transactions` and `logs` partitions | Same content ids for Ethereum `[26621760, 26621770)` from both sources |
| The project's Ethereum RPC rate-limits bursts (HTTP 429) | Concurrency 8 tripped it; the limit cleared within seconds |

## Data sources

**Google Blockchain Analytics** ([schema page](https://docs.cloud.google.com/blockchain-analytics/docs/schema), [supported datasets](https://docs.cloud.google.com/blockchain-analytics/docs/supported-datasets))

- Dataset `bigquery-public-data.goog_blockchain_ethereum_mainnet_us`. Tables: `accounts_state`, `blocks`, `decoded_events`, `logs`, `receipts`, `token_transfers`, `traces` (Parity-style), `transactions`.
- Materialized views clustered on address: `accounts` (`address`, `code`, `code_hash`, `is_contract`), `accounts_state_by_address`, `transactions_by_from_address`, `transactions_by_to_address`.
- Every table is partitioned **monthly on `block_timestamp`**. Filter on it, or a query scans all history.
- Addresses are stored lowercase.
- Base lives in a different project: `base-data-pdp.base_mainnet`. Its tables are not documented.
- *Unconfirmed:* per-column names and types. The docs only list them in the BigQuery console. The BigQuery source therefore reads `INFORMATION_SCHEMA.COLUMNS` and refuses to run if an expected column is missing (`crates/platform/extract/src/bigquery.rs`).

**cryo** ([README](https://github.com/paradigmxyz/cryo), dataset sources in `crates/freeze/src/datasets/`)

- Datasets: `blocks`, `transactions`, `logs`, `traces`, `contracts`, and the `*_diffs`. Defaults: 1000 blocks per file, Parquet, lz4.
- `traces`: `action_type` ∈ {call, create, reward, suicide}; `action_call_type` ∈ {none, call, call_code, delegate_call, static_call, auth_call}; `action_value` is a decimal **string**; `trace_address` is a `_`-joined **string**.
- `contracts`: `contract_address`, `deployer` (root caller), `factory` (create caller), `init_code`, `code`, plus hashes.
- **The source appears to swap `init_code_hash` and `code_hash`**, so ParaLens recomputes both from the bytes.
- `traces` and `contracts` need `trace_block`, so cryo needs our own node or a trace-enabled RPC.
- *Unconfirmed:* the output file naming pattern. The importer reads any `*.parquet` in a directory and uses the block numbers inside the files, not the file names.

**HyperSync** (via `hypersync-client` 1.4)

- Serves blocks, transactions, logs and Parity-style traces by block range.
- Trace fields include `type`, `call_type`, `action_address` and `address` (created contract), `code` (runtime code of a create), and `init`.
- This is the Phase 0 trace source, because the project RPC has none.

**Reth** ([pruning](https://reth.rs/run/storage/pruning), [storage](https://reth.rs/run/storage))

- Archive is the default when no pruning is configured.
- `--full` limits traces, receipts and logs to the last 10,064 blocks.
- Storage V2 is the default for new databases.
- `trace_block`, `trace_replayBlockTransactions` and `debug_traceBlockByNumber` are documented.
- *Unconfirmed:* `callTracer` options for `debug_traceBlockByNumber`, and `finalized`/`safe` tags on `eth_*` methods. The finalized tag was verified on a hosted endpoint, not on Reth.
- Reth needs a consensus client (for example Lighthouse) alongside it.

## Delivery protocols

**x402 v2** ([spec](https://github.com/coinbase/x402/blob/main/specs/x402-specification-v2.md), [HTTP transport](https://github.com/coinbase/x402/blob/main/specs/transports-v2/http.md), [exact EVM scheme](https://github.com/coinbase/x402/blob/main/specs/schemes/exact/scheme_exact_evm.md), [facilitators](https://docs.x402.org/dev-tools/facilitators))

Headers (each the base64 of JSON):

| Header | Direction | Carries |
| --- | --- | --- |
| `PAYMENT-REQUIRED` | server → client, on 402 | `PaymentRequired` |
| `PAYMENT-SIGNATURE` | client → server, on the paid retry | `PaymentPayload` |
| `PAYMENT-RESPONSE` | server → client | `SettlementResponse` |

Objects:
- `PaymentRequired`: `{x402Version: 2, error?, resource: {url, description?, mimeType?, …}, accepts: [PaymentRequirements], extensions?}`.
- `PaymentRequirements`: `{scheme: "exact", network: "eip155:8453", amount: "<atomic units>", asset, payTo, maxTimeoutSeconds, extra: {name, version}}`.
- `PaymentPayload`: `{x402Version, resource?, accepted, payload: {signature, authorization: {from, to, value, validAfter, validBefore, nonce}}, extensions?}`.

Facilitator endpoints:
- `POST /verify` and `POST /settle` take `{x402Version, paymentPayload, paymentRequirements}`.
  - Verify returns `{isValid, invalidReason?, payer?}`.
  - Settle returns `{success, errorReason?, payer?, transaction, network}`.
- `GET /supported` lists what the facilitator handles.

Status codes: 402 to require payment or when payment failed; 400 for a malformed payload.

Choosing a facilitator: the x402.org facilitator is testnet-only. Production facilitators listed for Base include Circle (API key), Mogami (free), Radius (no API key) and X Pay. *Unconfirmed:* their API base URLs and auth header names. Configure them explicitly.

**MCP 2026-07-28** ([transport](https://modelcontextprotocol.io/specification/2026-07-28/basic/transports/streamable-http), [changelog](https://modelcontextprotocol.io/specification/2026-07-28/changelog), [tools](https://modelcontextprotocol.io/specification/2026-07-28/server/tools))

- Stateless: there is no `initialize` and no sessions. Servers MUST implement `server/discover`.
- Every POST carries `MCP-Protocol-Version` and `Mcp-Method`; `tools/call` also carries `Mcp-Name`. A mismatch gets 400 with error `-32020`.
- An unsupported version gets 400 with `-32022` and `data.supported`.
- Unknown method: 404 with `-32601`. Notifications: 202. GET and DELETE: 405.
- Required `_meta` on requests: `io.modelcontextprotocol/protocolVersion` and `io.modelcontextprotocol/clientCapabilities`.
- `tools/list` and `server/discover` results carry `resultType`, `ttlMs` and `cacheScope`.
- The server MUST validate `Origin` and answer 403 if it is present and invalid.

## Detection signatures

Interface selectors are computed from their canonical signatures, never typed
as hex. Each family rule was run against 22 deployed contracts on Ethereum and
Base (`crates/contract/classify/tests/live_signatures.md`). That run found two scanner
bugs, now fixed:

- Selectors with a leading zero byte are pushed with `PUSH3`.
- The Safe 1.3.0 proxy pushes `masterCopy()` with `PUSH4`.

Drainers and honeypots have no stable bytecode signature. They are inferred
from behaviour (approvals and the pulls that follow them) and are measured by
the evaluation gate before any confidence is trusted.
