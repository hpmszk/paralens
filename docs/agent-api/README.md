# ParaLens agent API

The API is for autonomous agents. They discover it, read what it can do and what it costs, pay per request with x402, and get structured, evidence-backed JSON. They never create an account.

| Document | What it covers |
| --- | --- |
| [CAPABILITY_INVENTORY.md](CAPABILITY_INVENTORY.md) | What existed before this work, and what is exposed versus internal |
| [X402.md](X402.md) | The payment flow as implemented, configuration, ledger, failure handling |
| [OPERATIONS.md](OPERATIONS.md) | Runbook: deploy, configure, observe, roll back, recover |
| [SECURITY.md](SECURITY.md) | Threats considered and what stops each one |
| [DISTRIBUTION.md](DISTRIBUTION.md) | Where agents find paid APIs, and the status of each listing |
| [EXECUTION_LOG.md](EXECUTION_LOG.md) | What was inspected, built, tested and deployed, with results |
| [LISTING.md](LISTING.md) | How to list ParaLens in each agent directory, with copy-paste text |
| [DNS_NAMECHEAP.md](DNS_NAMECHEAP.md) | The exact records and order for moving DNS off Vercel |

Agent-facing text is served by the API itself from `crates/platform/api/agent/` (`/AGENTS.md`, `/llms.txt`). The installable skill is `integrations/skill/paralens/SKILL.md`.

## Layout

```
crates/platform/api/src/
  pricing.rs       one price table: middleware, /v1/pricing, OpenAPI, MCP all read it
  x402.rs          402 / verify / settle, replay claims, payment ledger, Bazaar metadata
  transactions.rs  TxAnalyzer seam + GET /v1/transactions (no engine dependency)
  discovery.rs     /, /v1/capabilities, /v1/pricing, /openapi.json, /.well-known/x402
  recipients.rs    free check_recipient, read from the Evil Twins follower's files
  mcp.rs           MCP 2025-03-26 to 2026-07-28; paid tools take x402 in _meta
integrations/js, integrations/python   clients, built by scripts/build-sdk.sh
apps/cli/src/txn.rs  the paralens_txn engine behind TxAnalyzer (geth traces or HyperSync)
deploy/api/          compose file, Caddy site, production serving list
scripts/deploy-api.sh
```
