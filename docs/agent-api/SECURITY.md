# Security

| Threat | Mitigation | Where |
| --- | --- | --- |
| Client claims it paid | The server never trusts the client: the facilitator verifies the signature and balance, and the body is released only after `/settle` succeeds | `x402::require_payment` |
| Paying less, or paying for a cheaper route | Amount, asset, payTo, network, `authorization.to` and `authorization.value` must equal this route's requirement | `x402::check_payload`, `select` |
| Replay of a settled authorization | `(network, from, nonce)` is claimed before verify and stays used after settle. Settled claims are reloaded from the ledger at startup until `validBefore`. The token's EIP-3009 nonce is the final on-chain guard | `Payments` |
| Concurrent double-use | A second request with an in-flight claim gets `payment_in_progress` | `Payments::claim` |
| Charging for failures | Non-2xx responses are never settled; the claim is released so the same authorization can be reused | `not_charged` |
| Ambiguous settle (timeout) | The authorization is kept marked used (it may have been broadcast) until it expires; the body is withheld | `settle` |
| Facilitator outage | `502 facilitator_unavailable`, nothing served or charged | |
| Key exposure | The server holds no private keys: `payTo` is an address only. RPC URLs (which embed keys) are removed from errors and logs (`without_url`, `scrub`) and live only in `/opt/paralens/.env` (root, 600) | `apps/cli/src/txn.rs` |
| Wrong-chain data (I10) | Every RPC, trace and HyperSync source must report the expected chain id at startup | `tx_analyzers`, `RpcLive::connect` |
| Resource exhaustion | Per-client limit (default 20/min on the VM), at most 2 concurrent traces, a 120 s analysis timeout, a 64 KB body limit (Caddy and middleware), at most 25 addresses per batch, a 400 MB container memory limit, and a fresh provider per request (no unbounded caches) | `lib.rs`, `transactions.rs`, `compose.yaml` |
| Spoofed client IP | `X-Forwarded-For` is honoured only when the TCP peer is loopback or private (the local Caddy), and Caddy overwrites it with the real peer | `client_ip`, `paralens.caddy` |
| Malicious input | Addresses and hashes are parsed into fixed-size types before use. Nothing reaches a shell or SQL. Unknown routes get a typed 404 | |
| Operational data leak | `/metrics` (revenue) is blocked at Caddy | `paralens.caddy` |
| Naming people | Curated attribution labels are stripped from transaction reports and the seal is recomputed. Contract findings never carry person fields (ADR 0002) | `txn::redact` |
| Supply chain | `cargo-deny` in CI, pinned toolchain, distroless non-root image, Actions pinned by SHA | `deny.toml`, `deploy/Dockerfile` |

## Open items

- Paid routes are free on the interim host until a `payTo` address is configured (`PARALENS_ALLOW_UNPAID=true`); the per-client limit and concurrency cap bound the cost.
- No WAF or global rate limit: a distributed client can still spend trace quota on free routes. HyperSync and Alchemy quotas are the backstop.
- The ledger is a single file on one disk; back it up (see OPERATIONS.md).
