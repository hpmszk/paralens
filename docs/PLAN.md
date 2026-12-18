# Build plan: the asset onboarding dossier

Status: **Not accepted. ParaLens is on hold (2026-12-14).** Kept as a record of
one option that was considered, not as a plan to follow. A review raised two
points against it: Heimdall-rs already covers much of the bytecode side, and
the dossier is too narrow to define the company.
Source: the market validation report (`tmp/reports/ParaLens market
validation.md`, sections 16–20). Read that for the evidence; this file says what
to build, in what order, and what would make us stop.

## What we are building, in one paragraph

A **dossier** for any token or contract on Ethereum and Base. It says what the
code is, what it can do, who controls it, and how it has changed, with evidence
for every line and a published error rate for every kind of claim. A **watcher**
then alerts when the reviewed contract changes: a new implementation, a new
admin or owner, a new role holder, a pause, or a newly reachable power. The
buyer is a team that must justify admitting an asset: listing at mid-tier
exchanges and custodians, collateral onboarding at lending protocols and vault
curators. The same classifications go to security and data vendors as a
licensed feed. Nothing here names a person (ADR 0002).

```
                    ┌──────────────────────── dossier ─────────────────────────┐
 address, chain ──▶ │ identity     family, implementation chain, code hash     │──▶ JSON / HTML / PDF
                    │ powers       capabilities + where in the code            │    sealed, content id
                    │ control      owner, admin, Safe m-of-n, timelock, roles  │
                    │ history      upgrades, admin/owner/role changes, pauses  │
                    │ lineage      contracts sharing its skeleton              │
                    │ accuracy     precision per claim type, from eval/        │
                    └───────────────────────────┬──────────────────────────────┘
                                                │ pinned at review
 new blocks ──▶ watcher: logs + state re-read ──┴─▶ diff ──▶ alert (webhook, email, Slack)
```

## Principles (unchanged, and binding)

- Every claim carries evidence and says whether it is observed or inferred.
- Precision is published per claim type, from human labels. No labels, no claim
  in front of a buyer.
- No archive node, no new chains, no new data-layer work until a buyer pays
  (ADR 0004 still holds).
- Customer tests run in parallel with the build and can stop it. Weeks 6 and 10
  are decision points, not milestones to slide.
- Tests run offline; RPC URLs are never printed; chain identity is checked (I10).

## Freeze list (stop work, keep the code)

| Area | State after this plan |
| --- | --- |
| `crates/platform/extract`, `crates/platform/facts` (backfill, tip follower) | Maintenance only. Used as a cache for per-address history. |
| `crates/platform/warehouse` | Maintenance only. |
| `crates/contract/feed` (all deployments) | Internal input for lineage and the vendor bake-off; not a product. |
| `classify.behaviour` (drainer) | Research only; not shown in dossiers. |
| x402 / MCP | Kept running at no extra cost; no new endpoints except the dossier. |
| Cross-chain, prediction, economic-intelligence work | Not started. |

---

## Step 0. Decide and check the two unknowns (week 0, 2–3 days)

| # | Task | Done when |
| --- | --- | --- |
| 0.1 | ADR 0007: "First product: onboarding dossier and change alerts", superseding ADR 0005's wedge; mark the freeze list. Update `docs/ROADMAP.md` to point here. | ADR merged |
| 0.2 | Check whether Arkham `/intelligence/contract`, Blockaid's response format and Dedaub's Contract Library already return this object (powers + controllers + change history for unverified code). Use trial accounts or docs only. | A one-page note in `docs/research/`: overlap per field. If one of them already ships the full dossier, go to the licensing path at once. |
| 0.3 | Merge PR #134 (after review) so `main` carries rules 0.5.0. | `main` green |

## Workstream A. Labels and measured accuracy (weeks 1–6, human work)

The differentiator does not exist until this is done. Labels are written by
people, with a note saying how they know (`eval/README.md`). Code may help pick
candidates and fetch bytecode; it never proposes the label.

| # | Task | Done when |
| --- | --- | --- |
| A1 | **Candidate list** of value-bearing contracts, not random deployments: tokens listed in the last 12 months on 10 mid-tier exchanges, Aave v3 / Morpho / Spark collateral assets, top Base tokens, their proxies and implementations. Script `paralens eval candidates` writes addresses only. | ≥800 candidates with chain and source of the list |
| A2 | **Label format v2** (`crates/contract/eval/src/labels.rs`): optional `capabilities` (the ones the labeller confirmed present, and confirmed absent), optional `controller` kind (`eoa`, `safe`, `timelock`, `contract`, `none`). Old labels stay valid. | Format documented; parser and tests |
| A3 | **Scoring per claim type** (`crates/contract/eval/src/score.rs`): precision and recall per family and per capability; abstention counted separately. The gate fails if any published claim type loses precision. | `eval run` prints the per-claim table; CI gate covers it |
| A4 | **Label 300** of the candidates (family + capabilities + controller kind), each pinned with `paralens fetch-code`. | 300 labels, every miss explained in the commit that adds it |
| A5 | **Publish** `eval/ACCURACY.md`, generated by `eval run`: per-claim precision, sample sizes, confidence intervals, what we abstain on. | File regenerates in CI; numbers appear in every dossier |
| A6 | Continue to **500 labels across 10 families** (Gate 1). | Week 10 |

## Workstream B. The dossier engine (weeks 1–6)

### B1. Control reads: a new crate `crates/control`

Reads current state at a finalized block over RPC (no archive needed: the
latest blocks are on every node).

- Proxy slots: EIP-1967 implementation, admin, beacon; ZeppelinOS; Safe slot 0.
- Ownable: `owner()`, `pendingOwner()`.
- Safe: `getOwners()`, `getThreshold()`, `getModulesPaginated()`.
- Timelocks: `getMinDelay()` / `delay()`, and the timelock's own admin.
- AccessControl: role members are not readable from state. Take them from
  `RoleGranted` / `RoleRevoked` logs (B3).
- Pausable: `paused()`.
- Each controller is resolved one more level: classify its code with
  `classify.rules` (EOA, Safe m-of-n, timelock with delay d, EIP-7702 account,
  unknown contract), to a fixed depth of 3.

Output: `Control { subject, block, entries: [{role, holder, holder_kind, evidence}] }`.

**Schema change (ADR 0008):** a new evidence kind
`Evidence::State { block_number, read, value, detail }`, where `read` is a
storage slot or call. It is additive, so existing ids are unchanged (as in
ADR 0006). Producer `control.reads` 0.1.0.

Tests: offline, against a fixture `ChainProvider` (the pattern in `crates/kernel/chaindata`).

### B2. Configuration reads (narrow, buyer-driven)

Only the three configurations the report showed mattered, and only once a
pilot asks for them:

- Lending oracle for an asset: Aave v3 `getSourceOfAsset`, and the Morpho Blue
  market's oracle. Flag a constant price feed.
- LayerZero v2 OApp/OFT: DVN set and threshold from the endpoint's `getConfig`.
- ERC-4626 vault: `asset()` and whether the vault itself is upgradeable.

### B3. History for one address

History for one address only, not the chain.

- Decode more events (`crates/platform/decode`): `OwnershipTransferred`,
  `RoleGranted` / `RoleRevoked`, `Paused` / `Unpaused`, Safe
  `AddedOwner` / `RemovedOwner` / `ChangedThreshold`, timelock
  `MinDelayChange`. `Upgraded`, `AdminChanged` and `BeaconUpgraded` are already decoded.
- Fetch an address's full log history from HyperSync or `eth_getLogs`, in
  ranges, cached in the fact store under `history/<chain>/<address>/`.
- Classify each past implementation's code (it still exists at the head
  block), so the timeline says "implementation A (ERC-20, mint) → B (ERC-20,
  mint, blocklist)".

### B4. "Claims versus does" checks for tokens

The live run's most distinctive output becomes a dossier section:

- Interface present but `balanceOf` or `totalSupply` reverts.
- Transfer events without matching balance changes (sampled).
- Name or symbol that imitates a known asset: a homoglyph check against a
  fixed list of the top 200 symbols.

Basis `observed` for the first two, with transaction evidence. The third is a
fact about the string, not about intent, and is worded so.

### B5. The dossier object and its seal: a new crate `crates/dossier`

- `Dossier { subject, as_of_block, identity, powers, control, config, history,
  lineage, claims_precision, abstentions }`.
- Every section cites findings or state evidence.
- `claims_precision` is copied from `eval/ACCURACY.md` at build time.
- The dossier is sealed with `paralens_verify::seal` and gets a content id, so
  "the dossier we approved" is a fixed, re-checkable object. That is what the
  watcher diffs against.
- Renderers:
  - JSON: the API wire format, pinned by a test.
  - Self-contained HTML that prints to PDF, for a compliance file.
- Wording rules (tested): no person or entity names; capability lines always
  say that access is not checked unless B1 checked it.

### B6. Interfaces

- CLI: `paralens dossier <address> --chain-id N [--html out.html]`.
- API: `GET /v1/dossiers/{chain}/{address}`, plus
  `GET /v1/dossiers/{chain}/{address}/{content_id}` for a pinned copy.
  The existing explanation endpoint stays.
- MCP tool `get_dossier`, exposed through the existing server.

**B done when:** dossiers for 50 labelled assets build offline from fixtures in
CI. A live run on 20 assets matches the labels at the published precision. A
person who has never seen ParaLens can read one and say what the token can do
and who can do it.

## Workstream C. Change watcher (weeks 5–9)

| # | Task | Done when |
| --- | --- | --- |
| C1 | **Watchlists** in a new crate `crates/watch`: per customer, a list of `(chain, address, pinned dossier id)`. Stored as JSON files first, Postgres only when there is more than one customer. | Add, remove and list from the CLI and the API (with API keys) |
| C2 | **Poller:** for watched addresses, fetch new logs since the last block (decoded as in B3) and re-read control state every N minutes. Latency target: minutes, not seconds. | One process handles 1,000 watched addresses on the existing box |
| C3 | **Diff:** new dossier against the pinned one, by section. Emit `Change { section, before, after, evidence (tx, block) }`. Re-classify a new implementation immediately. | Unit tests per change type, using recorded fixtures of real upgrades |
| C4 | **Alerts:** signed webhook (HMAC), email, Slack incoming webhook. Each alert links to the before and after dossiers. | Delivered in a pilot customer's channel |
| C5 | **Lineage alert:** input an exploited address, get the watched assets that share its skeleton or implementation. Manual trigger, not a monitor. | Works on a Balancer-fork replay |
| C6 | **Retrospective report:** "changed since your review date" for a list of assets, from B3 history. This is the main sales demo for test 2. | Generated for 5 real recently listed tokens |

## Workstream D. Customer discovery (founders, from week 1, runs alongside)

The tests and kill criteria come from report section 20. Builders do not wait
for D, and D can stop A–C.

| # | Test | Who | When | Pass | Kill |
| --- | --- | --- | --- | --- | --- |
| D1 | Listing dossier pilot | 10–15 listing or onboarding leads (mid-tier CEX, custodians, lending protocols, curators) | Contacts in weeks 1–3; dossiers plus C6 retro on 5 tokens they reviewed, weeks 5–8 | ≥2 paid pilots or signed LOIs at a price they name | In-house review is "enough", or they only want a score |
| D2 | Feed bake-off | 3–5 security or data vendors | Weeks 4–9; 30 days of first-seen classifications from the existing feed | Measurable time-to-label lead; a paid evaluation | No coverage they lack |
| D3 | Explanation vs verdict | One wallet, agent platform or analyst team | Weeks 6–9 | Behaviour or resolution time differs with evidence | No difference |
| D4 | Time-to-label | Internal script over the feed vs public labels and scam lists | Weeks 2–5 | Hours-to-days lead on a meaningful share | Labels appear as fast |
| D5 | Retrospective dependency | 5 curators or allocators | After B2, weeks 8–10 | Paid follow-up interest | Interest without budget |

Pricing is asked for, not set: every pilot conversation ends with "what would
this replace, and what does that cost you?"

## Workstream E. Vendor feed packaging (weeks 4–6, small)

- A daily file per chain of first-seen classifications (family, capabilities,
  implementation, evidence), with the precision table attached. Uses the
  existing feed and `jobs` output.
- Delivered by signed URL or S3. Format versioned like the findings wire format.
- Only what D2 needs: no SLA, no streaming.

## Workstream F. Production (only after week 10, and only if D1 or D2 passes)

- One small API host. Backups of findings, dossiers and watchlists.
- API keys per customer, rate limits (the existing `--rate-limit`), an audit
  log of every dossier served.
- Invoices by hand (no billing system) for the first three customers.
- Security questionnaire answers: where data comes from, what we store, who
  can see watchlists. This is the SOC 2-lite customers ask for.
- An uptime check and alerts on the watcher's lag.

## Timeline and decision points

```
week   0   1   2   3   4   5   6   7   8   9   10  11  12
0      ██                                                     decide, check overlap, merge #134
A      ░░  ██  ██  ██  ██  ██  ██  ░░  ░░  ░░  ██             labels → ACCURACY.md → 500 labels
B          ██  ██  ██  ██  ██  ██                             control, config, history, dossier
C                          ██  ██  ██  ██  ██                 watchlists, diff, alerts, retro
D          ██  ██  ██  ██  ██  ██  ██  ██  ██  ██             pilots, bake-off, tests
E                      ██  ██  ██                             feed package
F                                              ██  ██  ██     only if a test passed
                               ▲ week 6                ▲ week 10
```

- **Week 6 checkpoint.**
  - Is precision on value-bearing contracts defensible (≥90% per published claim type)? If not, narrow the claims, do not ship them.
  - Do at least 5 listing teams agree to see their dossiers? If fewer than 3, re-target D1 before building C.
- **Week 10 decision.**
  - D1 or D2 passed: build F and sell.
  - Both failed: stop product work and take the licensing path.
  - The licensing path means offering the classifier, code-history engine and labelled corpus to security, data or compliance vendors, as a licence or an acqui-hire. The report says this is the common outcome in this market, and it is an honest one.

## Definition of done for "version 1"

1. `paralens dossier` and `/v1/dossiers` return a sealed dossier for any
   Ethereum or Base contract. It has identity, powers, control, history and
   lineage, and evidence on every line.
2. `eval/ACCURACY.md` publishes precision per claim type from ≥500 human
   labels, and the CI gate protects it.
3. The watcher alerts within minutes on implementation, admin, owner, role,
   threshold and pause changes for watched assets.
4. At least one customer pays, or the week-10 decision is recorded in an ADR.

## What each person does

- **Builders:**
  - Step 0.3, A2, A3, A5.
  - B1–B6, C1–C6, E, then F.
  - ADRs 0007 and 0008.
- **Founders:**
  - Step 0.1 decision, 0.2 overlap check.
  - A1 candidate sources, A4/A6 labelling (or hiring labellers, who must not see classifier output while labelling).
  - All of D, pricing conversations.
- **Needs from you before week 1:**
  - an RPC plan that allows `eth_getLogs` over long ranges on both chains (or HyperSync with the trace add-on);
  - a decision on who labels;
  - a list of the first 15 people to contact for D1.
