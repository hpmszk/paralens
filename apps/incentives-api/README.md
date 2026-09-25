# incentives-api

Read-only HTTP API over stored incentive runs.

Separate from `paralens-server` on purpose: that binary is documented as the
stateless transaction engine over `core` only, and this one is store-backed and
depends on `paralens-incentives`.

## Run it

```bash
cargo run -p paralens-incentives-api --bin incentives_api
```

| Env | Default | Meaning |
|---|---|---|
| `PARALENS_DATA_DIR` | `.paralens_data` | run store root |
| `PARALENS_STORAGE_BACKEND` | `local` | `local` \| `s3` \| `r2` \| `supabase` |
| `DATABASE_URL` | — | optional Postgres run store; falls back to files |
| `INCENTIVES_API_PORT` | `8090` | listen port |
| `INCENTIVES_API_CORS` | any origin | comma-separated allowed origins |

## Endpoints

| Route | Returns |
|---|---|
| `GET /health` | liveness |
| `GET /api/overview` | cross-campaign rollup, split by measured vs refused |
| `GET /api/campaigns` | one entry per campaign, its latest run and run history |
| `GET /api/runs` | every run as a `RunSummary`; filter by `campaign`, `chain`, `kind` |
| `GET /api/runs/:run_id` | the full sealed report, plus an integrity block |

Run ids accept either spelling — `blake3:abc…` or the filesystem-safe
`blake3_abc…` the file store uses in its keys.

## Two things it does not do

**It never computes a metric.** Deriving one needs Merkl and chain state, and a
read API that quietly re-derived would be serving numbers whose pins nobody
recorded. Producing runs stays with the `incentives` CLI.

**It never emits a bare number.** A metric leaves as `{value, bound, lineage}`,
exactly as it was sealed. A caller that received only `0.386` could not tell
whether it was exact, a floor, or unbounded, and a missing metric is an explicit
refusal with a reason rather than a null.

`/api/runs/:run_id` recomputes the report hash on every read rather than
trusting the stored field, and reports the result in `integrity` — a run whose
bytes changed in the store would otherwise render exactly like an intact one.
