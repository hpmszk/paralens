# ParaLens Decision Survey — Questions & Answers

Route: `/survay` · ~11 questions · mostly taps

---

## Intro
**What decision gets better if the data were perfect?**

---

## Q1 — What's your role?
*Single choice*

| Value | Answer | Description |
|-------|--------|-------------|
| `risk` | Risk / parameters | I set or recommend LTVs, caps, listings |
| `curator` | Curator / vault manager | I allocate liquidity across markets |
| `founder` | Founder / core team | I own the protocol's direction |
| `growth` | Growth / BD | I bring in capital and integrations |
| `analyst` | Data / analyst | I build the dashboards and queries |
| `fund` | Fund / allocator | I deploy capital into these protocols |
| `other` | Something else | — |

---

## Q2 — Which protocols do you touch?
*Multi choice*

- `morpho` — Morpho
- `aave` — Aave
- `spark` — Spark
- `euler` — Euler
- `compound` — Compound
- `fluid` — Fluid
- `sky` — Maker / Sky
- `other` — Others

---

## Q3 — Which of these do you decide on regularly?
*Multi choice*

- `ltv` — Raise or lower LTV / LLTV
- `caps` — Adjust supply or borrow caps
- `list` — List or delist collateral
- `alloc` — Allocate liquidity between markets or vaults
- `pause` — Pause a market (emergency)
- `oracle` — Choose or switch oracles
- `incent` — Size incentives / rewards
- `pos` — Enter or exit a large position
- `none` — None of these regularly

---

## Q4 — Which one is most expensive to get wrong?
*Single choice · options filtered from Q3 picks (falls back to full list if &lt;2 picked)*

Same decision list as Q3 (without “None”).

---

## Q5 — How do you make that call today?
*Multi choice*

| Value | Answer | Description |
|-------|--------|-------------|
| `dune` | Dune / public dashboards | — |
| `sql` | Internal SQL or notebooks | — |
| `vendor` | Risk vendor reports | Gauntlet, Chaos, Block Analitica, LlamaRisk… |
| `sheets` | Spreadsheets | — |
| `forum` | Governance forum + judgment | — |
| `explorer` | Block-explorer spelunking | — |
| `gut` | Honestly — mostly instinct | — |

---

## Q6 — Gathering the evidence for one such decision takes…
*Single choice*

- `min` — Under 30 minutes
- `hours` — A few hours
- `days` — Days
- `fte` — It's someone's full-time job

---

## Q7 — What makes that decision hard?
*Multi choice*

| Value | Answer | Description |
|-------|--------|-------------|
| `overlap` | Borrower overlap | Are these borrowers actually independent — across markets and protocols? |
| `conc` | Concentration creep | Is supply or liquidity quietly concentrating into a few wallets? |
| `migrate` | Capital migration | Where did capital actually go after we changed a parameter? |
| `smart` | Smart money vs mercenary | Which depositors will stay through stress — and which will flee first? |
| `liqui` | Liquidation forensics | What exactly happened, wallet by wallet, in the last liquidation cascade? |
| `xproto` | Cross-protocol blindness | I can only see my own protocol — the same actors live everywhere else too. |
| `rawdata` | Raw data ≠ answers | The data exists somewhere, but turning it into a decision takes engineers. |

---

## Q8 — If ONE of these existed perfectly tomorrow, which changes a real decision?
*Single choice · options filtered from Q7 picks (falls back to full list if &lt;2 picked)*

Same pain list as Q7.

---

## Q9 — If a wrong call slips through, what's the realistic damage?
*Single choice*

- `s` — Under $100k
- `m` — $100k – $1M
- `l` — $1M – $10M
- `xl` — $10M+
- `rep` — Reputation more than money

---

## Q10 — If we built the thing you picked — what happens next?
*Single choice*

| Value | Answer | Description |
|-------|--------|-------------|
| `pilot` | Pilot it with us | We'll set it up on your markets, free |
| `demo` | Show me a demo first | — |
| `updates` | Keep me posted | — |
| `curious` | Just curious | — |

---

## Q11 — Where do we reach you?
*Optional free text — not required to submit*

- **Contact** — email or telegram (optional)
- **Notes** — what did we miss? (optional)

---

## Stored on submit (`survey_responses`)

| Column | Source |
|--------|--------|
| `answers` | Q1–Q10 values (jsonb) |
| `contact` | Q11 contact field |
| `notes` | Q11 notes field |
| `duration_s` | time to complete |
| `user_agent` / `referrer` | browser meta |
