# Listing ParaLens where agents look

Checked 2026-12-18 against each directory's own pages. Steps marked **(you)** need
your account, a payment, or a wallet; everything else is scripted.

## 0. Before any listing: payments live

Every x402 directory probes the routes and expects a real `402`. Put
`PARALENS_X402_PAY_TO`, `CDP_API_KEY_ID` and `CDP_API_KEY_SECRET` in `.env`, then:

```bash
scripts/payments.sh on
scripts/payments.sh status   # must show: unpaid contract call: HTTP 402
```

## Copy-paste text

| Field | Value |
| --- | --- |
| Name | ParaLens |
| One line (≤100 chars) | Explain EVM contracts and transactions with evidence. Ethereum and Base. Paid per call via x402. |
| Description | ParaLens explains what an Ethereum or Base contract does, verified or not, and what a transaction did from its full call trace. Every finding states its basis (observed or inferred, with confidence) and carries evidence an agent can check on chain. Paid per call with x402 (USDC on Base): $0.01 per contract, $0.02 per transaction, $0.008 per address in batches of up to 25. Failed calls are never charged. |
| MCP endpoint | `https://api.paralens.ai/mcp` (streamable HTTP, no auth; paid tools take x402 in `_meta`) |
| API base | `https://api.paralens.ai` |
| OpenAPI | `https://api.paralens.ai/openapi.json` |
| Website / docs | `https://paralens.ai`, `https://api.paralens.ai/AGENTS.md` |
| Repository | `https://github.com/hpmszk/paralens` |
| Category | Blockchain (or Data / Finance where Blockchain is missing) |
| Paid endpoints | `GET /v1/contracts/{chain}/{address}` · `GET /v1/transactions/{chain}/{hash}` · `POST /v1/contracts/batch` |
| Example request (batch) | `{"chain_id": 1, "addresses": ["0xC02aaA39b223FE8D0A0e5C4F27eAD9083C756Cc2"]}` |

## 1. Official MCP Registry (scripted)

```bash
scripts/publish-mcp-registry.sh
```

Domain proof for `ai.paralens/*` is already in DNS and verified. The script refuses
to run while payments are off. Glama, PulseMCP and other aggregators import
from this registry, so do this first.

## 2. Coinbase Agentic Market / x402 Bazaar (automatic after one payment) (you)

Listing is automatic: "the first payment the CDP Facilitator settles for a route
triggers indexing", within about 15 minutes, after a content-policy screen of
the metadata. Our 402 responses already carry the `bazaar` extension.

1. Optional pre-check, no key needed: `POST https://api.cdp.coinbase.com/platform/v2/x402/validate`
   should return `valid: true`.
2. Fund a payer wallet with about $1 of USDC on Base. Claude does not move funds,
   so you run this:

   ```bash
   cd integrations/examples/x402-client && npm ci
   export PAYER_PRIVATE_KEY=0x...   # a wallet holding only these few cents
   node agent.mjs contract 1 0xC02aaA39b223FE8D0A0e5C4F27eAD9083C756Cc2   # $0.01
   node agent.mjs tx 1                                                    # $0.02 (a Uniswap v4 swap)
   node agent.mjs batch 1 0xC02aaA39b223FE8D0A0e5C4F27eAD9083C756Cc2      # $0.008
   ```

   One paid call per route: $0.038 in all. The payment goes to your own
   `PAY_TO` address. Check the result on https://analytics.paralens.ai (Paid calls, Revenue).
3. Check the listing: https://agentic.market. The read-only discovery MCP at
   `https://agentic.market/mcp` needs no auth.

## 3. x402scan (you: one form field)

x402scan reads `/openapi.json` (served with `x-payment-info` and `x-guidance`) and
probes each route for a correct `402`.

1. Test first, nothing is registered: the "Test your API" box at
   https://www.x402scan.com/discovery/spec with `https://api.paralens.ai`, or
   `npx -y @agentcash/discovery@latest discover https://api.paralens.ai`.
2. Register: https://www.x402scan.com/resources/register, enter `api.paralens.ai`, Add.
3. Optional: x402scan recommends `info.contact.email` in the OpenAPI to verify
   ownership and edit the merchant pages (tryponcho.com/m/api.paralens.ai). Tell
   Claude which address to publish there.

## 4. x402-list.com (you: form, free)

https://x402-list.com/submit, type **Service**. Fields: service name, base URL
`https://api.paralens.ai`, website `https://paralens.ai`, your email, category
(Blockchain), description, endpoint paths one per line:

```
GET /v1/contracts/{chain}/{address}
GET /v1/transactions/{chain}/{hash}
POST /v1/contracts/batch
```

Probed automatically, then reviewed by hand; one submission per email every 7 days.

## 5. Glama (you: account)

Glama lists remote servers as **Connectors** ("only approved connectors reachable
over streamable HTTP are listed") and also imports the Official MCP Registry, so
step 1 may already put ParaLens there. To add it directly: https://glama.ai/mcp/connectors
→ **Add Server**, sign in, URL `https://api.paralens.ai/mcp`, no authentication.
Glama's form itself was not visible without an account.

## 6. awesome-remote-mcp-servers (you: GitHub PR, after Glama)

Rules from its CONTRIBUTING.md: a Glama connector listing is required, your
website must link back to it, and you must star the repo. Once Glama gives the
`NAMESPACE/NAME`:

1. Tell Claude the Glama URL; it adds the link to paralens.ai.
2. Star https://github.com/punkpeye/awesome-remote-mcp-servers, fork, and add to
   the closest category (alphabetical):

   ```markdown
   - [ParaLens](https://paralens.ai) `https://api.paralens.ai/mcp`
     [![ParaLens MCP connector](https://glama.ai/mcp/connectors/NAMESPACE/NAME/badges/score.svg)](https://glama.ai/mcp/connectors/NAMESPACE/NAME)
     🔓 - Explains Ethereum and Base contracts and transactions with on-chain evidence; paid per call via x402.
   ```

3. In the PR description, put `https://paralens.ai` as the page that links to Glama.

## 7. mcp.so (you: paid)

https://mcp.so/submit?type=remote-server. It needs the public repository URL
(`https://github.com/hpmszk/paralens`) and reads the description from the README
(its "Use it (agents)" section). Listing is paid: $69 standard, $99 "Launch Boost".

## 8. x402.org

There is no ecosystem directory: `x402.org/ecosystem` returns 404, and the x402
Foundation's CONTRIBUTING.md sends project showcases to its Slack
(https://slack.x402.org). docs.x402.org lists SDKs and facilitators, not services.
The official discovery path for x402 services is Agentic Market (step 2). The
x402 README also names x402scan, x402-list.com, Pay.sh and app.ampersend.ai/discover
as community directories; the last two were not checked.

## Not worth doing

- Smithery: its MCP proxy shut down on 2026-10-31.
- PulseMCP: submissions paused; it ingests the Official MCP Registry (step 1).
- awesome-mcp-servers (non-remote list): only for servers with a public repo you
  install; remote servers belong in awesome-remote-mcp-servers.

## After listing

Traffic from each directory appears on https://analytics.paralens.ai, broken
down by client family (Claude, OpenAI, Cursor, MCP clients, x402 clients).
