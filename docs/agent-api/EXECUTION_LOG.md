# Execution log: agent API, 2026-12-17

## Inspected

- Repository (branch `restructure/crates`). The API crate already had x402 v2 on Base for one route and MCP 2026-07-28. The transaction (`paralens_txn`) and wallet engines were not exposed. See CAPABILITY_INVENTORY.md.
- OCI: one `VM.Standard.E2.1.Micro` (1 OCPU, 1 GB), region ap-hyderabad-1. The tenancy's DNS zone limit is **0**, so it cannot host DNS zones.
- DNS: `paralens.ai` registered at Namecheap with Vercel nameservers. The Vercel zone holds Zoho mail, Resend, SPF, DMARC, the site (apex and wildcard), and `api` as a CNAME to a Railway app that returns 404.
- Providers: QuickNode endpoints (`TRACE_RPC_URL*`) do not answer. Alchemy works but refuses `debug_traceTransaction` on the free tier. Envio HyperSync with traces works.
- x402 spec v2 and transports (HTTP, MCP), Bazaar, facilitators: summarized in X402.md.

## Changed infrastructure (approved by the owner)

- VM: removed `infra-marketing` (marketing.paralens.ai) and `vmae` onechart, with their volumes, no backup (owner's choice). Their Caddy sites were removed. Caddy (`infra-proxy`) is kept.
- `/opt/paralens/.env` installed (mode 600, root). It holds the chain RPCs, the HyperSync token and interim settings.

## Implemented (branch `feat/agent-api`)

- Transaction analysis route, engine adapter (geth traces or HyperSync with a block hint), redaction of curated labels with the seal recomputed.
- A pricing table; per-route and per-unit x402; multiple networks; replay claims; the payment ledger; revenue metrics; the Bazaar extension; `paralens x402 report`.
- Paid MCP tools via `_meta["x402/payment"]`; `analyze_transaction` tool.
- Discovery: `/`, `/v1/capabilities`, `/v1/pricing`, `/openapi.json`, `/.well-known/x402`, `/AGENTS.md`, `/llms.txt`, `/readyz`.
- Request ids, typed 404, per-client rate limit behind the proxy, SIGTERM, bounded concurrency, refusal to start unpaid without `--allow-unpaid`.
- Deployment: `deploy/api/`, `scripts/deploy-api.sh`, `deploy/site/`.
- Integrations: `integrations/skill/paralens/SKILL.md`, `integrations/mcp/server.json`, `integrations/examples/x402-client/`.

## Tests run

| Test | Result |
| --- | --- |
| `cargo test --workspace` | All pass (paralens-api: 29 tests, covering unpaid 402, mismatched amount, cross-route price, replay after settle, not charged on 4xx, settle failure withholds the body, batch per-unit price, discovery matches the charged price, paid MCP, per-client limit behind proxy) |
| `cargo clippy -D warnings` (txn, api, cli), rustdoc `-D warnings` (api) | Clean |
| Local server, real data, Ethereum Uniswap v4 swap `0x7824…a4db` | 200 in 4.3 s: "Swap … on Uniswap v4", fee $0.066, sealed |
| Local server, Base batch tx `0x8994…6d36` | 200 in 1.3 s, structural steps, limitations stated |
| Unknown tx | 404 `tx_not_found` |
| `paralens x402 check` with the x402.org facilitator, Base Sepolia | Supports `exact` v2; USDC domain read on chain: ("USDC", "2") |
| Official client `@x402/fetch` 2.34.0 + `@x402/evm`, local server, Base Sepolia, unfunded throwaway payer | Client parsed the 402, signed, server accepted the payload, **facilitator verified the signature** and rejected for `invalid_exact_evm_insufficient_balance`; ledger line written; nothing served |
| Memory with 58,932 findings loaded (local) | 107 MB RSS |
| **Production** `https://api.129-225-114-72.sslip.io` (VM, image `44f0fd5fcdb5`) | Let's Encrypt certificate (expires 2027-03-17); 58,919 findings served; 77 MB of the 400 MB limit; VM has 455 MB available |
| Production: Uniswap v4 swap on Ethereum | 200 in 3.7 s, "Swap", engine `paralens-txn 0.1.0 (hypersync)` |
| Production: contract explanation (Permit2), unsupported chain | 200; 404 `unsupported_chain` |
| Production: `/metrics` through Caddy | 404 (host only) |
| Production: per-client limit (20/min) | Requests 21 and 22 returned 429 |
| Production: process killed (SIGKILL from host) | Docker restarted it (restarts=1); healthy within 8 s. Docker is enabled at boot |

## Deployed

- `https://api.129-225-114-72.sslip.io`: the interim public host, until `api.paralens.ai` points at the VM. Payments are off (`PARALENS_ALLOW_UNPAID=true`) until a `payTo` address is configured; the per-client limit is 20/min and at most 2 analyses run at once.

## Not done yet

- A funded paid call: the throwaway payer needs Base Sepolia USDC (the Circle faucet needs a human).
- DNS (2026-12-18): Namecheap BasicDNS is live. Zone as code in deploy/dns/paralens.ai.json, applied by scripts/dns.py through the Namecheap API (called from the VM, the whitelisted IP). scripts/cutover.sh ran: https://api.paralens.ai (200, links use it), https://paralens.ai (200), www → 301. Mail records restored via `dns.py apply` once the owner added the API key; `verify` 48/48 (authoritative, 1.1.1.1, 8.8.8.8).
- Mainnet payments: need the owner's `payTo` address and CDP facilitator keys.
- Listings: none submitted (see DISTRIBUTION.md).
- Wallet intelligence endpoints, Arbitrum, Optimism, Polygon: not built or tested, and declared unsupported in `/v1/capabilities`.

## Cleanup (2026-12-18, owner-approved: "Delete all 11")

Kept: VM `vmae-micro` and `vmae-vcn`, the `paralens-api` and `infra-proxy` containers, paralens.ai on Namecheap.

- Vercel: projects `web` and `bee-boyz-louch-pad` deleted; domain `paralens.ai` removed. `poolstrade.dev` moved to Namecheap BasicDNS with no records through the API; then removed from Vercel. Vercel now holds no projects and no domains.
- OCI: API Gateway API `api`, bucket `apps-backups` (empty), networks `apps-vcn` and `lens-van` with their subnets and gateways deleted. Only the VM's own resources remain.
- VM: 9 unused images and `/opt/vmae`, `/opt/infra/projects`, `/opt/infra/backups` removed (disk 12 GB → 7.7 GB used).
- GitHub: environments `Preview`, `Production`, `stunning-presence / production` and `/ staging` deleted from hpmszk/paralens.
- Not reachable from here: the Railway project behind the old `api` record (no Railway CLI or token).
- Afterwards: `/healthz`, `/v1/capabilities`, the MCP `tools/list`, `https://paralens.ai` (200), `www` (301) and `dns.py verify` all pass.

## Analytics, mainnet readiness, distribution (2026-12-18)

- Found that CDP's facilitator needs a fresh EdDSA JWT per request; the server only sent a fixed header, so mainnet payments would have failed. Implemented `FacilitatorAuth::Cdp` (ring Ed25519, already in the tree), tested offline (signature verified against the public key, uri binding, bad secrets refused) and live (a well-formed unknown key reaches CDP and gets HTTP 401).
- Traffic analytics in the API: client family per request (fixed list), latency histograms, MCP tool/client labels, daily unique clients from per-day keyed hashes. Router test proves no address reaches the metrics.
- https://analytics.paralens.ai: Grafana 13.0.2 + VictoriaMetrics v1.158.0 + node-exporter v1.13.1 + cAdvisor v0.61.1, localhost-only behind Caddy, login required (anonymous request → 302 to login; API without credentials → 401). 2 dashboards, 54 panel queries all run; 6 alert rules load and evaluate healthy. 5/5 scrape targets up; VM memory available 447 MB with everything running.
- Fixed: the Caddy container had been reading a stale Caddyfile (single-file bind mount kept an old inode); recreated the proxy (a few seconds' blip), validated first. Fixed: Grafana redirect loop from `enforce_domain` behind the proxy.
- DNS via API: `analytics` A record and the MCP Registry TXT record; `dns.py verify` clean.
- MCP Registry: domain proof verified; publish waits for payments to be live.
- Site: robots.txt, sitemap.xml, llms.txt.
