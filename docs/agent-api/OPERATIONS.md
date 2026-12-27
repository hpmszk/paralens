# Operations runbook

## Topology

One OCI VM (`vmae`, `VM.Standard.E2.1.Micro`, 1 OCPU, 1 GB, ap-hyderabad-1).

```
internet :443 ── Caddy (infra-proxy, auto TLS)
                 ├─ api.paralens.ai       → 127.0.0.1:8080  paralens api (docker, 400 MB limit)
                 │                                          ├─ /opt/paralens/data (findings ro, payments/ledger.jsonl rw)
                 │                                          └─ /opt/paralens/.env (secrets, 600 root)
                 ├─ paralens.ai (www → 301) static site, /opt/infra/proxy/sites/paralens-site
                 └─ analytics.paralens.ai → 127.0.0.1:3000  Grafana (login required)
                                            VictoriaMetrics 127.0.0.1:8428 ← scrapes every 30 s:
                                            api :8080/metrics, Caddy :2019/metrics, node-exporter :9100, cAdvisor :8081
```

DNS is code: `deploy/dns/paralens.ai.json`, applied by `scripts/dns.py` (see DNS_NAMECHEAP.md).

The API reads chains from Alchemy (`ETH_RPC_URL`, `BASE_RPC_URL`) and traces from Envio HyperSync (`ENVIO_API_TOKEN`). If `TRACE_RPC_URL` / `TRACE_RPC_URL_BASE` are set, it uses a `debug_traceTransaction` endpoint instead, which also gives prestate balance diffs. Every source must report the expected `eth_chainId` or the server does not start (I10).

## Deploy

```bash
scripts/deploy-api.sh                                    # build linux/amd64, ship, restart, health-check
PARALENS_API_HOSTS="api.paralens.ai" scripts/deploy-api.sh
SKIP_BUILD=1 scripts/deploy-api.sh                       # reuse the image tagged with HEAD
scripts/deploy-api.sh env path/to/env                    # replace /opt/paralens/.env
```

The image tag is the git commit (`-dirty` if the deploy files differ from HEAD). The script keeps the three newest images.

## Roll back

```bash
ssh vmae 'sudo docker images paralens'          # pick a tag
ssh vmae 'cd /opt/paralens && sudo PARALENS_TAG=<tag> docker compose up -d'
```

## Observe

| Check | Command |
| --- | --- |
| Liveness | `curl https://<host>/healthz` |
| Readiness (chains, payments, free slots) | `curl https://<host>/readyz` |
| Logs (JSON, rotated 5 × 10 MB) | `ssh vmae 'sudo docker logs --tail 100 paralens-api-1'` |
| Metrics (host only, blocked at Caddy) | `ssh vmae 'curl -s 127.0.0.1:8080/metrics'` |
| Payments | `ssh vmae 'sudo cat /opt/paralens/data/payments/ledger.jsonl' > ledger.jsonl && paralens x402 report --ledger ledger.jsonl` |

## Analytics (https://analytics.paralens.ai)

Login `admin`; the password is `GRAFANA_ADMIN_PASSWORD` in your local `.env` (also in `/opt/analytics/.env`, mode 600). Sign-up and anonymous access are off.

| Dashboard | Shows |
| --- | --- |
| ParaLens — agent traffic & revenue (home) | Requests, unique clients/day, agent requests, 402 challenges, paid calls, revenue; requests by client family (Claude, OpenAI, Cursor, MCP clients, x402 clients, frameworks, runtimes); MCP tools by client; top routes; status classes; p50/p95 latency; x402 funnel, revenue by product, payment problems; Caddy requests per host |
| ParaLens — server & containers | Uptime, CPU, memory, swap, disk, load, network, disk I/O, pressure; per-container memory/CPU/limit; scrape health; API restarts |

Client family comes from the User-Agent, sorted into a fixed list (`crates/platform/api/src/analytics.rs`), so metric series stay bounded. Unique clients are counted from per-day keyed hashes of IPs; no address is stored or exported.

Alert rules (Grafana → Alerting): API down, server errors, x402 facilitator errors, memory > 92 %, disk > 85 %, a scrape target down. **Notifications need a contact point** (SMTP or a webhook) configured in Grafana; until then alerts show in the UI only.

```bash
scripts/deploy-analytics.sh                # deploy/update the stack, Caddy site, dashboards, alert rules
python3 deploy/analytics/gen_dashboards.py # regenerate dashboards after editing the generator
```

Retention 400 days (VictoriaMetrics volume `paralens-analytics_vm-data`). Memory limits: VictoriaMetrics 160 MB, Grafana 220 MB, cAdvisor 100 MB, node-exporter 40 MB.

## Evil Twins (paralens.ai/twins)

The `twins` container follows Ethereum and rewrites static JSON once per block in `/opt/infra/proxy/sites/paralens-twins`; Caddy serves it at `/twins/data/`. Page traffic never reaches the process or the API.

- A restart replays 24 hours before it updates again. Until then the page shows the last files and says "Paused".
- It reads keyless public endpoints (`TWINS_RPC_URLS` in `deploy/api/compose.yaml`), so it can't use up the paid API's RPC quota.
- `losses.json` survives restarts. Everything else is rebuilt.
- Check: `curl -s https://paralens.ai/twins/data/live.json | head -c 200`, or `sudo docker logs --tail 20 paralens-twins-1`.

## Payments

```bash
scripts/payments.sh status   # what the live API advertises
scripts/payments.sh on       # copy PAY_TO + CDP key from .env, check the facilitator, require payment
scripts/payments.sh off      # serve unpaid again
```

## Restart behaviour

- Docker's `restart: unless-stopped` restarts the API on crash and on VM reboot (Docker is enabled under systemd).
- On SIGTERM the server stops accepting connections and finishes in-flight requests (20 s grace).
- Replay protection reloads from the ledger, so a settled payment stays refused after a restart.

## Backups

The only state that cannot be rebuilt is `payments/ledger.jsonl`. On-chain settlements are the source of truth for money; the ledger maps them to requests. Copy it off the VM regularly:

```bash
rsync -az --rsync-path="sudo rsync" vmae:/opt/paralens/data/payments/ backups/payments/
```

Findings are rebuilt by the pipeline and re-shipped by the deploy script.

## Failure modes

| Symptom | Likely cause | Action |
| --- | --- | --- |
| Startup: `... reports chain X, expected Y` | Wrong RPC URL for a chain | Fix `.env`; never bypass |
| `/readyz` `transaction_chains: []` | No trace source, or it did not answer within 10 s at startup (expired `ENVIO_API_TOKEN`, outage) | Set `ENVIO_API_TOKEN` (and chain RPC) or `TRACE_RPC_URL*`, then restart. The rest of the API keeps serving |
| Many `chain_unavailable` | Provider outage or quota | Check the provider; requests are not charged |
| Many `busy` | More concurrent analyses than `PARALENS_TX_CONCURRENCY` | Raise the limit only if memory allows (`docker stats`) |
| `facilitator_unavailable` | Facilitator down | Not charged; check `paralens x402 check` |

## DNS

`paralens.ai` is registered at Namecheap with Vercel nameservers (2026-12-17). `api.paralens.ai` must have an A record pointing at `129.225.114.72` before Caddy can obtain its certificate. Until then, the API is served at `https://api.129-225-114-72.sslip.io`.

## Transaction capacity

Traces come from HyperSync. The free token allows 15 requests per minute, and one
analysis uses several, so the API can analyze only a few transactions per minute.
Past that it returns `504 analysis_timeout` after 45 s with `Retry-After: 30` and
charges nothing. Before promoting the transaction API, upgrade the HyperSync plan
or set `TRACE_RPC_URL` and `TRACE_RPC_URL_BASE` to a node with `debug_traceTransaction`.

## Prove a real payment

`scripts/pay-test.sh` makes one $0.01 mainnet call with the operator's own wallet.
It asks before signing, never prints the key, and needs USDC on Base but no ETH.

## Client packages

`scripts/build-sdk.sh` writes `deploy/site/sdk/`, served at `paralens.ai/sdk/`.
A published version never changes: bump both package versions for every release.
