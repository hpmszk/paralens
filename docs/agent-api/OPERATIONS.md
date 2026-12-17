# Operations runbook

## Topology

One OCI VM (`vmae`, `VM.Standard.E2.1.Micro`, 1 OCPU, 1 GB, ap-hyderabad-1).

```
internet :443 ── Caddy (infra-proxy, auto TLS) ── 127.0.0.1:8080 ── paralens api (docker, 400 MB limit)
                                                                    ├─ /opt/paralens/data (findings ro, payments/ledger.jsonl rw)
                                                                    └─ /opt/paralens/.env (secrets, 600 root)
```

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
| `/readyz` `transaction_chains: []` | No trace source | Set `ENVIO_API_TOKEN` (and chain RPC) or `TRACE_RPC_URL*` |
| Many `chain_unavailable` | Provider outage or quota | Check the provider; requests are not charged |
| Many `busy` | More concurrent analyses than `PARALENS_TX_CONCURRENCY` | Raise the limit only if memory allows (`docker stats`) |
| `facilitator_unavailable` | Facilitator down | Not charged; check `paralens x402 check` |

## DNS

`paralens.ai` is registered at Namecheap with Vercel nameservers (2026-12-17). `api.paralens.ai` must have an A record pointing at `129.225.114.72` before Caddy can obtain its certificate. Until then, the API is served at `https://api.129-225-114-72.sslip.io`.
