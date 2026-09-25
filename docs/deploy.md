# Deploying paralens.ai

Three deployables, one repository, no deploy scripts. Each host builds from its
own Git integration (previews on pull requests, production on `main`), and
GitHub Actions is the gate in front of them.

| Deployable | Source | Host | Serves |
|---|---|---|---|
| web | `apps/web` | Vercel | `paralens.ai` (landing, `/txn`, `/products/*`, `/docs` proxy), `/incentives` (operator), `<slug>.paralens.ai` (program reports) |
| incentives-api | `apps/incentives-api` | Railway | read-only runs, cohorts, programs, for the web app only |
| server | `apps/server` | Railway | the transaction engine behind `/txn` |

```
browser ──► Vercel: apps/web ──(server-side, Bearer INCENTIVES_API_KEY)──► Railway: incentives-api ──► Postgres
                      │                                                                   ▲
                      └──(server-side)──► Railway: server (tx engine)          incentives CLI (operator)
```

The browser never talks to either API. Postgres is the only state: runs,
cohorts and programs are written by the `incentives` CLI from an operator's
machine and read by the API.

## CI (`.github/workflows/ci.yml`)

One workflow. A `changes` job detects which parts a push touched and runs only
those jobs:

- `rust · build + test`: build, the offline corpus, `cargo test --workspace`, and release builds of both services.
- `rust · fmt + clippy`.
- `web · lint + typecheck + build`.
- `docker · server` / `docker · incentives-api`: the images build (on changes under `deploy/`).

`ci-ok` always runs and fails if any job that ran failed. **Make `ci-ok` the one
required status check on `main`.** Skipped jobs never leave a PR waiting.

## Vercel — `apps/web`

One-time project settings:

1. Import the repository. **Root Directory: `apps/web`**, framework Next.js.
   `apps/web/vercel.json` sets `npm ci` and an ignored-build step that skips
   deploys when nothing under `apps/web` changed.
2. Environment variables (Production and Preview):

   | Variable | Value |
   |---|---|
   | `INCENTIVES_API_URL` | the Railway incentives-api URL, e.g. `https://incentives-api-production.up.railway.app` |
   | `INCENTIVES_API_KEY` | same value as on the API |
   | `INCENTIVES_ADMIN_KEY` | long random string; opens `/incentives?admin=<key>` |
   | `PARALENS_API_KEY`, `PARALENS_*_API_URL` | as before, for `/txn` |
   | `NEXT_PUBLIC_SUPABASE_URL`, `SUPABASE_SERVICE_ROLE_KEY`, `ADMIN_SECRET` | as before (waitlist, report requests) |

3. Domains: `paralens.ai` and `www.paralens.ai` as today, plus one of:
   - **Per program** (works with any DNS provider): add `ethena.paralens.ai`
     in the Vercel project and create `CNAME ethena → cname.vercel-dns.com`
     at your DNS provider. Repeat for each program you publish.
   - **Wildcard** `*.paralens.ai`: Vercel issues wildcard certificates only
     when the domain uses Vercel's nameservers. After that, every new program
     works without touching DNS.

   `src/proxy.ts` handles either. Reserved hosts (`www`, `api`, `docs`, `app`,
   `staging`, …) never route to a program.

Preview deployments live on `*.vercel.app`, where subdomains don't exist, so a
program is previewed by path: `https://<preview>.vercel.app/p/ethena?k=<key>`.

## Railway — the two Rust services

Railway deprecated **Config as Code** (the `railway.json`/`.toml` file a
service points at via *Settings → Config-as-code path*): existing services
that already enabled it keep working until 2026-12-01, but a service that has
never enabled it — which is every service in this project, since it's a
monorepo with two services being set up fresh — **cannot opt in anymore**.
`deploy/railway/*.json` below are kept as the documented intent (and in case
Railway's replacement, Infrastructure as Code, later reads a repo file
directly), but the dashboard is what actually wires each service today.

For each service, in **Settings**:

| Setting | incentives-api | server |
|---|---|---|
| Root Directory | *(leave empty — repo root; both Dockerfiles `COPY . .`)* | *(leave empty)* |
| Builder | Dockerfile | Dockerfile |
| Dockerfile Path (or the `RAILWAY_DOCKERFILE_PATH` service variable, if no path field is offered) | `deploy/docker/incentives-api.Dockerfile` | `deploy/docker/server.Dockerfile` |
| Healthcheck Path (Deploy tab) | `/health` | `/health` |
| Watch Paths (Build tab) | `crates/incentives/**`, `crates/core/**`, `apps/incentives-api/**`, `Cargo.toml`, `Cargo.lock`, `deploy/docker/incentives-api.Dockerfile` | `crates/core/**`, `apps/server/**`, `Cargo.toml`, `Cargo.lock`, `deploy/docker/server.Dockerfile` |
| Env | `DATABASE_URL`, `INCENTIVES_API_KEY` | `QUICKNODE_RPC_URL`, `API_KEY`, … (unchanged) |

> The existing staging `server` service previously built from a root-level
> `Dockerfile` that Railway auto-detected with no dashboard setting needed.
> That file moved to `deploy/docker/server.Dockerfile`, so its **next deploy
> breaks unless the Dockerfile Path / `RAILWAY_DOCKERFILE_PATH` above is set
> first** — auto-detection only finds a file literally named `Dockerfile` at
> the repo root.

Turn on **Wait for CI** on each service so a red `main` never deploys. The API
runs its Postgres migrations on boot (table `_sqlx_migrations_incentives`,
separate from the wallet layer's).

`DATABASE_URL` can be the existing Supabase Postgres. The incentives tables
(`incentive_runs`, `incentive_cohort_runs`, `incentive_programs`) don't
collide with the waitlist tables.

> **Use the Supabase connection pooler, not the direct host.** Supabase's
> direct-connection hostname (`db.<ref>.supabase.co:5432`) resolves to an
> **IPv6-only address** (no `A` record) on new projects, and Railway
> containers have no IPv6 egress — the connection fails at the socket layer
> with `Network is unreachable (os error 101)`, before TLS or auth.
>
> Use the pooler host from **Project Settings → Database → Connection
> Pooling**, in **session mode, port `5432`** (same host, not the
> transaction-mode `6543`): `aws-0-<region>.pooler.supabase.com:5432`,
> username `postgres.<ref>` (not plain `postgres`). Session mode dedicates
> one backend connection for the life of a client connection — identical to
> a direct connection, just IPv4-reachable. Transaction mode (`6543`)
> reassigns the backend connection per transaction, which is unsafe with
> `sqlx`'s default server-side prepared-statement caching (a statement
> prepared against one backend can be replayed against another); Supavisor
> partially emulates prepared statements there, but not reliably enough to
> use without also calling `.statement_cache_capacity(0)` on the connect
> options — which none of the `PgPool::connect(&url)` call sites here do.
> Session mode needs no code change. The same applies to `apps/server`'s
> wallet-layer `DATABASE_URL` if it ever points at Supabase directly.

## Mintlify — `apps/docs`

`paralens.ai/docs` is Mintlify, reached through the rewrites in
`apps/web/next.config.ts`. Its source moved from the old frontend repository's
`docs/` to `apps/docs/` here. In the Mintlify dashboard, point the GitHub
connection at this repository with **monorepo path `apps/docs`** before
archiving the old repository.

## Publishing a program report

From an operator machine with `.env` holding the **production** `DATABASE_URL`:

```bash
# once: copy the local file store (runs, cohorts, programs) into Postgres,
# keeping each run's recorded write time
cargo run --bin incentives -- push --to pg

# measure the campaigns you want in the report and in the benchmark field
cargo run --bin incentives -- report --campaign <campaign id>
cargo run --bin incentives -- cohort --campaign <campaign id>   # once a window has closed

# see what the store can already read, then create the program
cargo run --bin incentives -- program opportunities
cargo run --bin incentives -- program add ethena --name "Ethena" \
    --opportunity 11521673201667687989 --opportunity 15882969063492504801
```

`program add` prints `https://ethena.paralens.ai/?k=<key>` once. Only the
key's hash is stored. Opening the link moves the key into a cookie and
strips it from the address bar. To revoke a link, run `program rotate-key
ethena`, which prints a new one; `program set` changes a program's name or
opportunities.

What the link shows is decided by the API on every request: the program's
opportunities, the field anonymized to venues, nothing else. A wrong key, a
revoked key and an unknown program all return the same "not available" page.

## Local end to end

```bash
cargo run -p paralens-incentives-api --bin incentives_api        # :8090, file store
npm run dev --prefix apps/web                                     # :3000
cargo run --bin incentives -- program add demo --name Demo --opportunity <id>
# open http://demo.localhost:3000/?k=<key>
```
