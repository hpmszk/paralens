# Delivery: REST, MCP, x402, daily feed

One service, `paralens serve` (`apps/cli` → `crates/platform/api`), with three front
doors onto the same read model. All three return the same explanation object,
so an agent paying over x402, an agent calling MCP, and a dashboard calling
REST all see the same claims and the same evidence.

## The explanation object

```json
{
  "subject": {"chain_id": 1, "address": "0x…"},
  "as_of_block": 21000000,
  "code": {"code_hash": "0x…", "size": 2186, "metadata_bytes": 43,
           "proxy": {"kind": "storage_slot", "slot": "zeppelin_os"},
           "interfaces": ["erc20"],
           "functions": [{"selector": "0xa9059cbb", "signature": "transfer(address,uint256)"},
                         {"selector": "0x8da5cb5b", "signature": null}]},
  "findings": [ /* Finding objects, exactly as stored (ADR 0002) */ ],
  "summary": "Upgradeable proxy: reads the EIP-1967 implementation slot and delegates every call.",
  "producers": [{"job": "classify.rules", "version": "0.5.0"}]
}
```

- **`summary`** is generated from findings and the code analysis, never written
  by hand and never by a language model. It says only what the findings say.
  When there are no findings it says the contract is unclassified and lists
  what was observed.
- **`signature: null`** means the selector is in the dispatcher but is not one
  ParaLens knows. ParaLens never guesses names from 4byte-style databases, where
  collisions are common.
- **Where it comes from:**
  1. Stored findings for the subject, from the job versions in `serving.json`.
  2. When no stored finding comes from `classify.rules`, a live read:
     `eth_getCode` at `finalized` from a chain-id-checked RPC, then
     `classify.rules`, without storing the result. A stored behaviour
     finding never hides the structural answer.
  - `code` is always read live at `finalized` when the chain has an RPC, so
    top-level `as_of_block` is the block of that read. Each finding carries
    its own `as_of_block` (for stored rules findings, the deployment block,
    or for a clone the partition's last block, where its implementation
    was read).
  - **Clones are explained through what they run.** When the code is an
    EIP-1167 clone or the 44-byte forwarder, the implementation's code is
    read at the same block and shown as `code.implementation`
    (`{address, code}`). The clone gets the implementation's family, citing
    both code hashes; when the implementation matches no rule, the clone
    stays a `minimal_proxy`. So does a clone its own implementation created
    (a contract that clones itself uses the clones as helpers: XEN batch
    minters, 30,115 on Ethereum on 2026-12-12). The creator is in the facts,
    so stored findings apply this; a live read cannot, and says the
    implementation's family. Proxies that read the implementation from
    storage are not followed yet: that needs a state read per block.
  - Each `producers` entry says `source: "stored"` or `source: "live"`.
  - With no RPC for the chain and no stored findings, the answer is 503
    `no_source`; if the live read fails it is 502 `chain_unavailable`.

## REST

| Method and path | Returns |
| --- | --- |
| `GET /v1/contracts/{chain_id}/{address}` | explanation object |
| `GET /v1/feed/{chain_id}/{yyyy-mm-dd}` | daily family feed (below) |
| `GET /v1/eval` | the current evaluation scorecard (public precision, ADR 0003) |
| `GET /healthz` | `ok` once the read model is loaded |
| `GET /metrics` | Prometheus text format |

Errors are JSON `{"error": {"code": "…", "message": "…"}}` with standard
status codes. Unknown chains get 404, and a malformed address gets 400.

## MCP (protocol 2026-07-28, stateless Streamable HTTP)

**Endpoint and methods.** `POST /mcp` handles:
- `server/discover`: returns `supportedVersions: ["2026-07-28"]`, `capabilities: {tools: {}}`, server info and instructions.
- `tools/list`.
- `tools/call`.

**Tools** (deterministic order):

| Tool | Input | Output |
| --- | --- | --- |
| `explain_contract` | `{chain_id: 1 \| 8453, address}` | the explanation object, in `structuredContent` and as text |
| `get_feed` | `{chain_id, date}` | the feed for that day |

**Transport rules enforced:**
- `MCP-Protocol-Version` header must be present (else -32020) and, when the request carries `_meta["io.modelcontextprotocol/protocolVersion"]`, equal it.
- `Mcp-Method` must equal the body's `method`, and `Mcp-Name` must equal `params.name` for `tools/call`. A mismatch returns 400 with error `-32020`.
- Unsupported version: 400 with `-32022` and `data: {supported, requested}`.
- Unknown method: 404 with `-32601`.
- Notifications: 202 with no body.
- `GET` and `DELETE`: 405.
- An `Origin` header outside `PARALENS_ALLOWED_ORIGINS`: 403.
- Unknown tool: JSON-RPC `-32602`. A tool failure (for example an RPC error): `isError: true` in the result.

MCP calls are free in Phase 2 and rate-limited per IP. Paid MCP would need
x402 inside MCP, which the 2026-07-28 spec does not define, so it is not built.

## x402 (v2, `exact` scheme, Base USDC)

When `PARALENS_X402_PAY_TO` is set, `GET /v1/contracts/…` requires payment.
`/v1/feed`, `/v1/eval`, `/healthz` and `/metrics` stay free.

```
client                         paralens                          facilitator
  │ GET /v1/contracts/1/0x…       │                                   │
  │──────────────────────────────▶│                                   │
  │ 402 + PAYMENT-REQUIRED        │                                   │
  │◀──────────────────────────────│                                   │
  │ GET … + PAYMENT-SIGNATURE     │                                   │
  │──────────────────────────────▶│ POST /verify                      │
  │                               │──────────────────────────────────▶│
  │                               │ {isValid: true, payer}            │
  │                               │◀──────────────────────────────────│
  │                               │ build the response                │
  │                               │ POST /settle                      │
  │                               │──────────────────────────────────▶│
  │                               │ {success: true, transaction}      │
  │                               │◀──────────────────────────────────│
  │ 200 + body + PAYMENT-RESPONSE │                                   │
  │◀──────────────────────────────│                                   │
```

**Requirements served:**
- `scheme: "exact"`, `network: "eip155:8453"`
- `asset`: USDC `0x833589fCD6eDb6E08f4c7C32D4f71b54bdA02913`
- `amount`: from `PARALENS_X402_PRICE_ATOMIC`, default `10000` (0.01 USDC; 6 decimals)
- `payTo`, `maxTimeoutSeconds: 60`
- `extra: {name: "USD Coin", version: "2"}`

The `extra` values were read from the token on chain (`research-notes.md`).

**Checks before verify:**
- The payload's `x402Version` is 2.
- `accepted` equals the requirements this server issues: scheme, network,
  asset, payTo and amount. Comparison is case-insensitive for addresses.
- `payload.authorization.to` equals `payTo`, and `value` equals `amount`.

The facilitator re-checks the signature and balance. A mismatch returns 402
with `error` set, and the facilitator is never called.

**Order and failure handling:**
- **Serve, then settle.** The response is built first. If it fails, the
  client gets the error and is not charged.
- If settle fails, the client gets 402 with the settle error and the body is
  withheld, as the spec requires.
- `settlement_pending` is retried once.

**Configuration:**
- `PARALENS_X402_FACILITATOR_URL` is required; there is no default.
- `PARALENS_X402_FACILITATOR_AUTH` is an optional `Authorization` header value.
- The x402.org facilitator serves testnets only. For mainnet, pick a facilitator
  that lists `eip155:8453` and check its `/supported` first.
  `paralens x402 check` does this.

**Testnet.** `PARALENS_X402_NETWORK=eip155:84532` switches to Base Sepolia
USDC `0x036CbD53842c5426634e7929541eC2318f3dCF7e`. Its EIP-712 domain was
*not* checked on chain, so `paralens x402 check` reads it before startup and
refuses to start on a mismatch.

## Daily family feed

```
paralens feed build --chain-id 8453 --date 2026-12-12
```

1. Take every contract deployed in the day's blocks (UTC) from the `contracts`
   fact table. Day boundaries come from block timestamps.
2. Group by **skeleton fingerprint** (opcodes with push data and metadata
   removed) and, for clones, by **implementation**: every clone has the same
   skeleton, so without it one group would hold every clone of every
   contract. Code that halts at its first instruction has one skeleton, so
   data stored as code is one group, not one group per blob.
3. For each group, report the count, the served finding families, the shared
   interfaces, the deployers and factories (addresses only, never names), and
   up to five example addresses with deployment transaction hashes as evidence.

Groups are sorted by size, and groups of one are kept: a lone new code shape
is often the interesting one. The feed is written to
`feeds/<chain>/<date>.json` and served by `/v1/feed`.
